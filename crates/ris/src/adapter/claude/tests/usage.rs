use std::collections::BTreeMap;

use serde_json::json;

use super::*;

/// One line of a model message as Claude Code writes it: the message's
/// id, model and usage, which every line of the message repeats, and
/// one content block: a shell command where `command` is given, under
/// the tool use id `{id}-use`, and some text otherwise.
fn message_line(id: &str, model: &str, usage: [u64; 4], command: Option<&str>) -> String {
    let [input, output, read, write] = usage;
    let content = match command {
        Some(command) => json!([{"type": "tool_use", "id": format!("{id}-use"),
                                 "name": "Bash", "input": {"command": command}}]),
        None => json!([{"type": "text", "text": "thinking it over"}]),
    };
    json!({
        "type": "assistant",
        "message": {
            "id": id,
            "model": model,
            "content": content,
            "usage": {
                "input_tokens": input,
                "output_tokens": output,
                "cache_read_input_tokens": read,
                "cache_creation_input_tokens": write
            }
        }
    })
    .to_string()
}

/// The result of the command in message `id`, an error where `failed`,
/// that printed nothing.
fn tool_result(id: &str, failed: bool) -> String {
    printed_result(id, failed, "")
}

/// The result of the command in message `id`, an error where `failed`,
/// that printed `printed`.
fn printed_result(id: &str, failed: bool, printed: &str) -> String {
    json!({
        "type": "user",
        "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": format!("{id}-use"),
             "content": printed, "is_error": failed}
        ]}
    })
    .to_string()
}

/// A result line closing a stretch of a run: its own turns, and the
/// session's use so far for one model.
fn result_line(turns: u64, model: &str, usage: [u64; 4], cost: f64) -> String {
    let [input, output, read, write] = usage;
    json!({
        "type": "result",
        "subtype": "success",
        "is_error": false,
        "num_turns": turns,
        "total_cost_usd": cost,
        "modelUsage": {model: {
            "inputTokens": input,
            "outputTokens": output,
            "cacheReadInputTokens": read,
            "cacheCreationInputTokens": write,
            "costUSD": cost
        }}
    })
    .to_string()
}

/// Tokens with every count given.
fn tokens(input: u64, output: u64, read: u64, write: u64, spend: u64) -> ModelTokens {
    ModelTokens {
        input,
        output: Some(output),
        cache_read: read,
        cache_write: write,
        reasoning_output: None,
        spend_nano_usd: Some(spend),
    }
}

/// What a run whose seat held nothing as it started used.
fn holding_nothing(text: &str) -> Option<Used> {
    run_usage(text, &BTreeSet::new())
}

/// The shares of a run whose seat held nothing as it started, by who
/// they go to.
fn shares_of(run: &[String]) -> BTreeMap<ShareTo, Vec<ModelTokens>> {
    shares_holding(run, &[])
}

/// The shares of a run whose seat held `holding` as it started, by who
/// they go to.
fn shares_holding(run: &[String], holding: &[u32]) -> BTreeMap<ShareTo, Vec<ModelTokens>> {
    let holding = holding.iter().map(|n| ItemId(*n)).collect();
    run_usage(&run.join("\n"), &holding)
        .unwrap()
        .usage
        .shares
        .into_iter()
        .map(|s| (s.to, s.models))
        .collect()
}

/// The shares added up, a count of each kind, for one model.
fn summed(shares: &BTreeMap<ShareTo, Vec<ModelTokens>>) -> ModelTokens {
    shares
        .values()
        .map(|models| &models[0])
        .fold(tokens(0, 0, 0, 0, 0), |a, t| {
            tokens(
                a.input + t.input,
                a.output.unwrap() + t.output.unwrap(),
                a.cache_read + t.cache_read,
                a.cache_write + t.cache_write,
                a.spend_nano_usd.unwrap() + t.spend_nano_usd.unwrap(),
            )
        })
}

#[test]
fn a_run_with_two_results_gives_the_last_ones_totals_and_the_turns_summed() {
    let run = [
        message_line("m1", "opus", [2, 1, 100, 50], Some("ris inbox")),
        message_line("m1", "opus", [2, 1, 100, 50], Some("ris ready")),
        message_line("m1", "opus", [2, 1, 100, 50], None),
        result_line(3, "opus", [2, 40, 100, 50], 0.25),
        message_line("m2", "opus", [3, 1, 300, 10], Some("ris report")),
        result_line(2, "opus", [5, 90, 400, 60], 0.369_678_6),
    ]
    .join("\n");
    let used = holding_nothing(&run).unwrap();
    let opus = tokens(5, 90, 400, 60, 369_678_600);
    assert_eq!(used.models().collect::<Vec<_>>(), [(Some("opus"), &opus)]);
    let u = used.usage();
    assert!(!u.partial);
    assert_eq!(u.models, [opus]);
    assert_eq!(u.turns, Some(5));
    // m1 is on three lines and counted once.
    assert_eq!(u.messages, 2);
    assert_eq!(u.tool_calls, 3);
    // m2: 3 + 300 + 10, against m1's 2 + 100 + 50.
    assert_eq!(u.largest_prompt, Some(313));
}

#[test]
fn a_run_with_no_result_is_partial_with_no_output_tokens() {
    let run = [
        message_line("m1", "opus", [2, 1, 100, 50], Some("ris inbox")),
        message_line("m1", "opus", [2, 1, 100, 50], None),
        message_line("m2", "haiku", [1, 1, 10, 5], None),
        message_line("m3", "opus", [3, 7, 200, 0], None),
    ]
    .join("\n");
    let used = holding_nothing(&run).unwrap();
    let partial = |input, read, write| ModelTokens {
        input,
        output: None,
        cache_read: read,
        cache_write: write,
        reasoning_output: None,
        spend_nano_usd: None,
    };
    // Each model's name is beside its own tokens.
    assert_eq!(
        used.models().collect::<Vec<_>>(),
        [
            (Some("opus"), &partial(5, 300, 50)),
            (Some("haiku"), &partial(1, 10, 5))
        ]
    );
    let u = used.usage();
    assert!(u.partial);
    assert_eq!(u.models, [partial(5, 300, 50), partial(1, 10, 5)]);
    assert_eq!(u.turns, None);
    assert_eq!(u.messages, 3);
    assert_eq!(u.largest_prompt, Some(203));
    // With no claim, all of it is overhead, and its output is not known.
    assert_eq!(u.shares.len(), 1);
    assert_eq!(u.shares[0].to, ShareTo::Overhead);
    assert_eq!(u.shares[0].models, u.models);
}

#[test]
fn a_run_with_no_usage_at_all_records_none() {
    let run = [
        json!({"type": "system", "subtype": "init", "model": "opus"}).to_string(),
        "not json".to_owned(),
    ]
    .join("\n");
    assert_eq!(holding_nothing(&run), None);
    assert_eq!(holding_nothing(""), None);
    // A message and a result that carry no use are not a use of zero.
    let said = [
        json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "hi"}]}})
            .to_string(),
        json!({"type": "result", "subtype": "success", "is_error": false}).to_string(),
    ]
    .join("\n");
    assert_eq!(holding_nothing(&said), None);
}

/// A run that reads its inbox, claims and merges I-1, then claims and
/// merges I-2, each item's work closed by a result of its own; the
/// session's totals run on from one result to the next.
fn two_items() -> Vec<String> {
    vec![
        message_line("a", "opus", [1, 1, 10, 0], Some("ris inbox")),
        tool_result("a", false),
        message_line("b", "opus", [1, 1, 20, 0], Some("ris claim I-1")),
        tool_result("b", false),
        message_line("c", "opus", [2, 1, 30, 5], None),
        result_line(1, "opus", [4, 30, 60, 5], 0.1),
        message_line("d", "opus", [2, 1, 40, 0], Some("ris merge I-1")),
        tool_result("d", false),
        message_line("e", "opus", [1, 1, 50, 0], Some("ris claim I-2")),
        tool_result("e", false),
        message_line("f", "opus", [3, 1, 60, 7], None),
        result_line(1, "opus", [10, 70, 210, 12], 0.25),
        message_line("g", "opus", [1, 1, 70, 0], Some("ris merge I-2")),
        tool_result("g", false),
        result_line(1, "opus", [11, 75, 280, 12], 0.3),
    ]
}

#[test]
fn each_item_gets_its_messages_input_and_cache_tokens_and_the_rest_is_overhead() {
    let shares = shares_of(&two_items());
    // The message that claims an item began before the claim: overhead.
    // The message that merges it is the item's.
    let i1 = &shares[&ShareTo::Item(ItemId(1))][0];
    let i2 = &shares[&ShareTo::Item(ItemId(2))][0];
    let overhead = &shares[&ShareTo::Overhead][0];
    assert_eq!((i1.input, i1.cache_read, i1.cache_write), (4, 70, 5));
    assert_eq!((i2.input, i2.cache_read, i2.cache_write), (4, 130, 7));
    assert_eq!(
        (overhead.input, overhead.cache_read, overhead.cache_write),
        (3, 80, 0)
    );
}

#[test]
fn output_and_spend_go_to_an_item_only_for_a_stretch_wholly_its_own() {
    let shares = shares_of(&two_items());
    // Every stretch here mixes overhead with an item's work, or one
    // item's with another's, so no output is any item's.
    let i1 = &shares[&ShareTo::Item(ItemId(1))][0];
    assert_eq!((i1.output, i1.spend_nano_usd), (Some(0), Some(0)));
    // The first stretch: overhead (a, b) and I-1 (c).
    let first = &shares[&ShareTo::Shared(vec![ItemId(1)])][0];
    assert_eq!(
        (first.output, first.spend_nano_usd),
        (Some(30), Some(100_000_000))
    );
    // The second: I-1 (d), overhead (e) and I-2 (f).
    let second = &shares[&ShareTo::Shared(vec![ItemId(1), ItemId(2)])][0];
    assert_eq!(
        (second.output, second.spend_nano_usd),
        (Some(40), Some(150_000_000))
    );
    // The third, g, is I-2's alone.
    let i2 = &shares[&ShareTo::Item(ItemId(2))][0];
    assert_eq!((i2.output, i2.spend_nano_usd), (Some(5), Some(50_000_000)));
}

#[test]
fn the_shares_add_up_to_the_runs_totals_where_the_messages_show_all_its_use() {
    let run = two_items();
    let used = holding_nothing(&run.join("\n")).unwrap();
    assert_eq!(summed(&shares_of(&run)), used.usage.models[0]);
}

/// The totals are the closing report's and the shares the messages':
/// where the report counts use no message shows, the shares fall short
/// of the totals, and the totals are not changed to agree.
#[test]
fn the_shares_are_the_messages_use_where_the_closing_report_counts_more() {
    let run = [
        message_line("a", "opus", [1, 1, 10, 0], Some("ris claim I-1")),
        tool_result("a", false),
        message_line("b", "opus", [2, 1, 20, 0], None),
        // The report counts 100 input tokens; the messages show 3.
        result_line(1, "opus", [100, 5, 30, 0], 0.1),
    ];
    let used = holding_nothing(&run.join("\n")).unwrap();
    assert_eq!(used.usage.models[0].input, 100);
    assert_eq!(summed(&shares_of(&run)).input, 3);
    assert_eq!(
        summed(&shares_of(&run)).output,
        Some(5),
        "output by stretch"
    );
}

#[test]
fn a_refused_claim_starts_no_items_work() {
    let run = [
        message_line("a", "opus", [1, 1, 10, 0], Some("ris claim I-9")),
        tool_result("a", true),
        message_line("b", "opus", [2, 1, 20, 0], None),
        result_line(1, "opus", [3, 2, 30, 0], 0.1),
    ];
    let shares = shares_of(&run);
    assert_eq!(
        shares.keys().collect::<Vec<_>>(),
        [&ShareTo::Overhead],
        "{shares:?}"
    );
}

#[test]
fn a_refused_merge_leaves_the_item_in_the_work_until_one_succeeds() {
    let run = [
        message_line("a", "opus", [1, 1, 10, 0], Some("ris claim I-3")),
        tool_result("a", false),
        message_line("b", "opus", [1, 1, 10, 0], Some("ris merge I-3")),
        tool_result("b", true),
        message_line("c", "opus", [1, 1, 10, 0], Some("ris merge I-3")),
        tool_result("c", false),
        message_line("d", "opus", [1, 1, 10, 0], None),
        result_line(1, "opus", [4, 4, 40, 0], 0.1),
    ];
    let shares = shares_of(&run);
    assert_eq!(shares[&ShareTo::Item(ItemId(3))][0].input, 2);
    assert_eq!(shares[&ShareTo::Overhead][0].input, 2);
}

/// A merge piped into tail is flagged as no error whatever ris did, as
/// in a run file of this project: what ris printed keeps the item in
/// the work, so the fix after it is the item's and not overhead.
#[test]
fn a_refused_merge_piped_into_another_command_leaves_the_item_in_the_work() {
    let run = [
        message_line("a", "opus", [1, 1, 10, 0], Some("ris claim I-265")),
        printed_result("a", false, "claimed I-265\nrules: ..."),
        message_line(
            "b",
            "opus",
            [1, 1, 10, 0],
            Some("ris merge I-265 | tail -3"),
        ),
        printed_result(
            "b",
            false,
            "I-265: check test failed (E-1)\nI-265 not merged: 1 check(s) failed\n  next: fix",
        ),
        message_line("c", "opus", [1, 1, 10, 0], None),
        message_line(
            "d",
            "opus",
            [1, 1, 10, 0],
            Some("ris merge I-265 | tail -3"),
        ),
        printed_result(
            "d",
            false,
            "I-265: check test passed (E-2)\nI-265 merged at abc",
        ),
        message_line("e", "opus", [1, 1, 10, 0], None),
        result_line(1, "opus", [5, 5, 50, 0], 0.1),
    ];
    let shares = shares_of(&run);
    assert_eq!(
        shares[&ShareTo::Item(ItemId(265))][0].input,
        3,
        "b, c and d"
    );
    assert_eq!(shares[&ShareTo::Overhead][0].input, 2, "a and e");
}

/// A merge and the next claim in one command line: the merge ends one
/// item's work and the claim starts the next.
#[test]
fn a_merge_and_a_claim_in_one_command_line_are_both_taken() {
    let run = [
        message_line("a", "opus", [1, 1, 10, 0], Some("ris claim I-1")),
        tool_result("a", false),
        message_line(
            "b",
            "opus",
            [1, 1, 10, 0],
            Some("ris merge I-1 && ris claim I-2"),
        ),
        printed_result("b", false, "I-1 merged at abc\nclaimed I-2\nrules: ..."),
        message_line("c", "opus", [1, 1, 10, 0], None),
        result_line(1, "opus", [3, 3, 30, 0], 0.1),
    ];
    let shares = shares_of(&run);
    assert_eq!(shares[&ShareTo::Item(ItemId(1))][0].input, 1, "b");
    assert_eq!(shares[&ShareTo::Item(ItemId(2))][0].input, 1, "c");
}

/// A tool use id that two `assistant` lines make: each result takes the
/// calls of the last line that made the id before it, so the claim
/// applies at the first result and the release at the second.
#[test]
fn a_result_takes_the_calls_of_the_last_line_before_it_that_made_its_use() {
    let release_by_the_same_use = json!({
        "type": "assistant",
        "message": {
            "id": "y",
            "model": "opus",
            "content": [{"type": "tool_use", "id": "x-use", "name": "Bash",
                         "input": {"command": "ris release I-1"}}],
            "usage": {"input_tokens": 1, "output_tokens": 1,
                      "cache_read_input_tokens": 10, "cache_creation_input_tokens": 0}
        }
    })
    .to_string();
    let run = [
        message_line("x", "opus", [1, 1, 10, 0], Some("ris claim I-1")),
        tool_result("x", false),
        message_line("b", "opus", [1, 1, 10, 0], None),
        release_by_the_same_use,
        tool_result("x", false),
        message_line("c", "opus", [1, 1, 10, 0], None),
        result_line(1, "opus", [4, 4, 40, 0], 0.1),
    ];
    let shares = shares_of(&run);
    assert_eq!(shares[&ShareTo::Item(ItemId(1))][0].input, 2, "b and y");
    assert_eq!(shares[&ShareTo::Overhead][0].input, 2, "x and c");
}

#[test]
fn work_on_two_items_at_once_is_shared_between_them() {
    let run = [
        message_line("a", "opus", [1, 1, 10, 0], Some("ris claim I-1")),
        tool_result("a", false),
        message_line("b", "opus", [1, 1, 10, 0], Some("ris claim I-2")),
        tool_result("b", false),
        message_line("c", "opus", [5, 1, 10, 0], None),
        result_line(1, "opus", [7, 3, 30, 0], 0.1),
    ];
    let shares = shares_of(&run);
    assert_eq!(
        shares[&ShareTo::Shared(vec![ItemId(1), ItemId(2)])][0].input,
        5
    );
    assert_eq!(shares[&ShareTo::Item(ItemId(1))][0].input, 1);
}

#[test]
fn messages_after_the_last_result_are_in_no_share() {
    let run = [
        two_items(),
        vec![message_line("h", "opus", [9, 9, 90, 9], None)],
    ]
    .concat();
    let used = holding_nothing(&run.join("\n")).unwrap();
    assert_eq!(summed(&shares_of(&run)), used.usage.models[0]);
}

/// A run that carries on with work and claims nothing: it reads its
/// inbox, works, and commits, in one stretch.
fn carrying_on() -> Vec<String> {
    vec![
        message_line("a", "opus", [1, 1, 10, 0], Some("ris inbox")),
        tool_result("a", false),
        message_line("b", "opus", [2, 3, 20, 4], None),
        message_line("c", "opus", [1, 1, 30, 0], Some("git commit -m x")),
        tool_result("c", false),
        result_line(1, "opus", [4, 9, 60, 4], 0.1),
    ]
}

#[test]
fn a_run_started_holding_an_item_gives_it_every_token_and_none_to_overhead() {
    let shares = shares_holding(&carrying_on(), &[5]);
    assert_eq!(
        shares.keys().collect::<Vec<_>>(),
        [&ShareTo::Item(ItemId(5))]
    );
    let i5 = &shares[&ShareTo::Item(ItemId(5))][0];
    assert_eq!(
        (i5.input, i5.cache_read, i5.cache_write, i5.output),
        (4, 60, 4, Some(9))
    );
    assert_eq!(i5.spend_nano_usd, Some(100_000_000));
}

#[test]
fn a_run_started_holding_nothing_splits_as_a_run_with_no_holding() {
    let shares = shares_holding(&carrying_on(), &[]);
    assert_eq!(shares.keys().collect::<Vec<_>>(), [&ShareTo::Overhead]);
    assert_eq!(shares, shares_of(&carrying_on()));
}

#[test]
fn a_run_started_holding_an_item_it_merges_halfway_gives_it_the_tokens_up_to_the_merge() {
    let run = [
        message_line("a", "opus", [1, 1, 10, 0], None),
        message_line("b", "opus", [2, 1, 20, 0], Some("ris merge I-5")),
        printed_result("b", false, "I-5 merged at abc"),
        result_line(1, "opus", [3, 4, 30, 0], 0.1),
        message_line("c", "opus", [4, 1, 40, 0], Some("ris inbox")),
        tool_result("c", false),
        result_line(1, "opus", [7, 9, 70, 0], 0.2),
    ];
    let shares = shares_holding(&run, &[5]);
    // a and b began while I-5 was held; c after its merge.
    let i5 = &shares[&ShareTo::Item(ItemId(5))][0];
    assert_eq!((i5.input, i5.cache_read), (3, 30));
    assert_eq!((i5.output, i5.spend_nano_usd), (Some(4), Some(100_000_000)));
    let overhead = &shares[&ShareTo::Overhead][0];
    assert_eq!((overhead.input, overhead.cache_read), (4, 40));
    assert_eq!(
        (overhead.output, overhead.spend_nano_usd),
        (Some(5), Some(100_000_000))
    );
}
