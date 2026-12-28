use ris_core::event::{Structure, TextPart, key};
use ris_core::ids::{AgentName, CommitHash, Hash, ItemId, PhaseId};
use ris_core::primitives::{ModelTokens, RunUsage};
use serde_json::json;

use super::super::tests::{added, claimed, loaded, loaded_with_text};
use super::super::{phase, phase_metrics};
use crate::prices::{KindPrices, Price};
use crate::project::Loaded;
use crate::schema::metrics::Measure;
use crate::written::priced;

fn seat(name: &str) -> AgentName {
    AgentName(name.into())
}

/// The start of a run of `name` on Claude Code, whose counts of each
/// kind of token are apart.
fn started(name: &str) -> (Structure, TextPart) {
    started_on(name, "claude")
}

/// The start of a run of `name` by the adapter `runner`, as the event's
/// text records it.
fn started_on(name: &str, runner: &str) -> (Structure, TextPart) {
    let start = Structure::RunStarted {
        seat: seat(name),
        by: None,
        holding: vec![],
        process: None,
        at_reset: false,
    };
    let text = [("runner".to_owned(), crate::written::text(runner))]
        .into_iter()
        .collect();
    (start, text)
}

/// The stop of a run of `name`, recording whether it ended on a usage
/// limit as `usage_limit` and when its limit resets as `resets_at`.
fn stopped(name: &str, usage_limit: Option<bool>, resets_at: Option<u64>) -> (Structure, TextPart) {
    let stop = Structure::RunStopped {
        seat: seat(name),
        status: Some(0),
        resets_at,
        ended_at: None,
        held_back_until: None,
        unreachable: false,
        usage_limit,
    };
    (stop, TextPart::new())
}

/// What one model used: its name, its spend in whole dollars where it
/// reported one, and its input, output, cache read and cache write
/// tokens, the output where it has a closing count.
type Used = (&'static str, Option<u64>, [u64; 2], Option<u64>, u64);

/// The usage report of `name`'s run started at event `run`, for the
/// models `used`, each given in the event's text.
fn used(name: &str, run: u64, used: &[Used]) -> (Structure, TextPart) {
    let models = used
        .iter()
        .map(
            |(_, usd, [input, cache_write], output, cache_read)| ModelTokens {
                input: *input,
                output: *output,
                cache_read: *cache_read,
                cache_write: *cache_write,
                reasoning_output: None,
                spend_nano_usd: usd.map(|usd| usd * 1_000_000_000),
            },
        )
        .collect();
    let text = used
        .iter()
        .enumerate()
        .map(|(n, (model, ..))| (key::model(n), crate::written::text(model)))
        .collect();
    let report = Structure::RunUsed {
        seat: seat(name),
        run,
        left_out: vec![],
        usage: RunUsage {
            models,
            ..Default::default()
        },
    };
    (report, text)
}

/// The merge of `item`, recording the lines it added and removed where
/// `lines` gives them.
fn merged(item: u32, lines: Option<(u64, u64)>) -> (Structure, TextPart) {
    let merge = Structure::ItemMerged {
        item: ItemId(item),
        commit: CommitHash("abc".into()),
        lines_added: lines.map(|(added, _)| added),
        lines_removed: lines.map(|(_, removed)| removed),
    };
    (merge, TextPart::new())
}

/// Two phases, each event at its sequence number times 100 ms. P-1,
/// closed: finch's one run, on the model alpha, spends 4 dollars and
/// merges I-1, which changes 400 lines. P-2, open: finch's run, on alpha
/// and beta, spends 6 and 2 dollars and ends on its usage limit; rook's,
/// on beta, spends 2 and ends at a stop that records only when its limit
/// resets; I-2 merges, changing 2000 lines, and I-3 merges with no count
/// of its lines; and a second run of rook's reports no spend and no
/// closing count of its output, and its stop does not record how it
/// ended.
fn two_phases() -> Loaded {
    let plain = |s: Structure| (s, TextPart::new());
    loaded_with_text(vec![
        plain(Structure::PhaseOpened { phase: PhaseId(1) }),
        plain(added(1, 1, None)),
        // 3: finch's run in P-1, 300 ms long.
        started("finch"),
        plain(claimed(1, "finch")),
        used("finch", 3, &[("alpha", Some(4), [10, 0], Some(10), 80)]),
        stopped("finch", Some(false), None),
        merged(1, Some((300, 100))),
        plain(Structure::PhaseClosed {
            phase: PhaseId(1),
            report: Hash::ZERO,
        }),
        plain(Structure::PhaseOpened { phase: PhaseId(2) }),
        plain(added(2, 2, None)),
        plain(added(3, 2, None)),
        // 12 to 17: finch's run, 500 ms long.
        started("finch"),
        plain(claimed(2, "finch")),
        // 14 to 19: rook's first run, 500 ms long.
        started("rook"),
        plain(claimed(3, "rook")),
        used(
            "finch",
            12,
            &[
                ("alpha", Some(6), [100, 100], Some(100), 700),
                ("beta", Some(2), [0, 0], Some(0), 0),
            ],
        ),
        stopped("finch", Some(true), None),
        used("rook", 14, &[("beta", Some(2), [50, 0], Some(50), 900)]),
        stopped("rook", None, Some(5_000)),
        merged(2, Some((1500, 500))),
        merged(3, None),
        // 22 to 24: rook's second run, 200 ms long.
        started("rook"),
        used("rook", 22, &[("alpha", None, [5, 0], None, 0)]),
        stopped("rook", None, None),
    ])
}

/// A phase with two models and two seats opens with each line, the phase
/// before beside it: a figure some runs do not record is given for the
/// rest, with how many it leaves out.
#[test]
fn a_phase_opens_with_what_it_cost_and_the_phase_before_beside_it() {
    let shown = phase(&two_phases(), PhaseId(2));
    let opening = [
        "what P-2 cost, with P-1 beside it:",
        "  spend: $10.00, over 2 run(s), and 1 more reported no spend; P-1: $4.00, over 1 run(s)",
        "  spend for each merged item: $5.00; P-1: $4.00",
        "  spend for each thousand lines merged: $5.00, 2000 line(s) over 1 merge(s), and 1 more \
         recorded no count of its lines; P-1: $10.00, 400 line(s) over 1 merge(s)",
        "  runs for each merged item: 1.50; P-1: 1.00",
        "  agent time of the writing seats for each merged item: 0.00 h; P-1: 0.00 h",
        "  spend by model: alpha 60%, beta 40%; P-1: alpha 100%",
        "  spend by seat: finch 80%, rook 20%; P-1: finch 100%",
        "  tokens that are cache reads: 80.0%, over 2 run(s), and 1 more reported no count of \
         every kind; P-1: 80.0%, over 1 run(s)",
        "  cost of the tokens by kind: not known (the configuration gives no price under \
         [prices]), over 2 run(s), and 1 more reported no count of every kind; P-1: not known \
         (the configuration gives no price under [prices]), over 1 run(s)",
        "  runs ended on a usage limit: 2 (finch 1, rook 1), over 2 stop(s), and 1 more did not \
         record how its run ended; P-1: 0, over 1 stop(s)",
    ];
    assert_eq!(shown.json["opening"], json!(opening));
    // The text opens with those lines, and does not give them again
    // among its fields, nor the phase before's figures.
    let lines: Vec<&str> = shown.text.lines().collect();
    assert_eq!(lines[..opening.len()], opening);
    assert!(!shown.text.contains("\nopening"));
    assert!(!shown.text.contains("\ncost before"));
    assert!(shown.text.contains("\ncost\n"));
}

/// The figures behind the lines: the spend and what it is over, the
/// figures for each merge, the shares, and the stops on a usage limit.
#[test]
fn a_phase_s_cost_is_counted_from_its_runs_reports_and_stops() {
    let l = two_phases();
    let shown = phase(&l, PhaseId(2)).json;
    assert_eq!(
        shown["cost"],
        json!({
            "merged": 2,
            "spend_nano_usd": 10_000_000_000u64,
            "spend_runs": {"runs": 2, "left_out": 1},
            "spend_per_merged_nano_usd": 5_000_000_000u64,
            "runs_per_merged": 1.5,
            // The seats' runs went on for 500, 500 and 200 ms.
            "agent_ms_per_merged": 600,
            "spend_by_model": [
                {"model": "alpha", "share": 0.6},
                {"model": "beta", "share": 0.4},
            ],
            "spend_by_seat": {"finch": 0.8, "rook": 0.2},
            "cache_read_share": 0.8,
            "token_runs": {"runs": 2, "left_out": 1},
            "token_runs_not_apart": 0,
            "ended_on_limit": {"finch": 1, "rook": 1},
            "stops": {"runs": 2, "left_out": 1},
            // I-2's 1500 added and 500 removed; I-3 records none.
            "lines_merged": 2000,
            "line_merges": {"merges": 1, "left_out": 1},
            "spend_per_thousand_lines_nano_usd": 5_000_000_000u64,
            // The log is loaded with no prices, as a configuration with
            // no table gives it.
            "spend_by_kind": {"unknown": "the configuration gives no price under [prices]"},
        })
    );
    // The phase before is the one with the next lower number, and its
    // cost is what its own measurements give.
    assert_eq!(shown["cost_before"]["phase"], "P-1");
    assert_eq!(
        shown["cost_before"]["cost"],
        phase(&l, PhaseId(1)).json["cost"]
    );
}

/// The first phase has no phase before it, and says so.
#[test]
fn the_first_phase_opens_with_its_own_cost_alone() {
    let shown = phase(&two_phases(), PhaseId(1)).json;
    assert_eq!(shown["cost_before"], json!(null));
    assert_eq!(
        shown["opening"][0],
        "what P-1 cost; no phase came before it:"
    );
    assert_eq!(shown["opening"][1], "  spend: $4.00, over 1 run(s)");
}

/// A phase whose one run reported no spend, and in which nothing merged,
/// says of each figure that it is not known and why, never nought.
#[test]
fn a_phase_whose_run_reported_no_spend_says_its_spend_is_not_known() {
    let plain = |s: Structure| (s, TextPart::new());
    let l = loaded_with_text(vec![
        plain(Structure::PhaseOpened { phase: PhaseId(1) }),
        started("finch"),
        used("finch", 2, &[("alpha", None, [5, 0], Some(1), 0)]),
    ]);
    let cost = phase_metrics(&l, PhaseId(1)).cost;
    let none = Measure::unknown("no run of the phase reported a spend");
    assert_eq!(cost.spend_nano_usd, none);
    assert_eq!(cost.spend_per_merged_nano_usd, none);
    assert_eq!(
        cost.runs_per_merged,
        Measure::unknown("nothing merged while the phase was open")
    );
    assert!(cost.spend_by_model.is_empty());
    assert!(cost.spend_by_seat.is_empty());
    assert_eq!(cost.cache_read_share, Measure::Known(0.0));
    let opening = phase(&l, PhaseId(1)).json["opening"].clone();
    assert_eq!(
        opening[1],
        "  spend: not known (no run of the phase reported a spend), over 0 run(s), and 1 more \
         reported no spend"
    );
    assert_eq!(
        opening[6],
        "  spend by model: not known (no spend is known)"
    );
    assert_eq!(cost.lines_merged, Measure::unknown(super::NONE_MERGED));
    assert_eq!(
        opening[3],
        "  spend for each thousand lines merged: not known (no run of the phase reported a \
         spend), over 0 merge(s)"
    );
}

/// A phase whose merges record no count of their lines, as merges made
/// before they recorded one do, says that its lines and its spend for
/// each thousand of them are not known, and how many merges it leaves
/// out.
#[test]
fn a_phase_whose_merges_record_no_lines_says_its_spend_for_each_thousand_is_not_known() {
    let plain = |s: Structure| (s, TextPart::new());
    let l = loaded_with_text(vec![
        plain(Structure::PhaseOpened { phase: PhaseId(1) }),
        plain(added(1, 1, None)),
        plain(added(2, 1, None)),
        started("finch"),
        used("finch", 4, &[("alpha", Some(3), [5, 0], Some(1), 0)]),
        merged(1, None),
        merged(2, None),
    ]);
    let cost = phase_metrics(&l, PhaseId(1)).cost;
    let none = Measure::unknown("no merge of the phase recorded the lines it changed");
    assert_eq!(cost.lines_merged, none);
    assert_eq!(cost.spend_per_thousand_lines_nano_usd, none);
    assert_eq!(
        serde_json::to_value(cost.line_merges).unwrap(),
        json!({"merges": 0, "left_out": 2})
    );
    assert_eq!(
        phase(&l, PhaseId(1)).json["opening"][3],
        "  spend for each thousand lines merged: not known (no merge of the phase recorded the \
         lines it changed), over 0 merge(s), and 2 more recorded no count of its lines"
    );
}

/// Merges that record their lines, every one, give the spend for each
/// thousand over all of them; merges that changed no line give no such
/// figure, rather than one divided by nothing.
#[test]
fn a_phase_whose_merges_all_record_their_lines_is_counted_over_every_merge() {
    let plain = |s: Structure| (s, TextPart::new());
    let phase_with = |lines: [(u64, u64); 2]| {
        loaded_with_text(vec![
            plain(Structure::PhaseOpened { phase: PhaseId(1) }),
            plain(added(1, 1, None)),
            plain(added(2, 1, None)),
            started("finch"),
            used("finch", 4, &[("alpha", Some(3), [5, 0], Some(1), 0)]),
            merged(1, Some(lines[0])),
            merged(2, Some(lines[1])),
        ])
    };
    let cost = phase_metrics(&phase_with([(1000, 200), (250, 50)]), PhaseId(1)).cost;
    assert_eq!(cost.lines_merged, Measure::Known(1500));
    assert_eq!(
        serde_json::to_value(cost.line_merges).unwrap(),
        json!({"merges": 2, "left_out": 0})
    );
    // $3 over 1500 lines is $2 for each thousand.
    assert_eq!(
        cost.spend_per_thousand_lines_nano_usd,
        Measure::Known(2_000_000_000)
    );
    let unchanged = phase_metrics(&phase_with([(0, 0), (0, 0)]), PhaseId(1)).cost;
    assert_eq!(unchanged.lines_merged, Measure::Known(0));
    assert_eq!(
        unchanged.spend_per_thousand_lines_nano_usd,
        Measure::unknown("the merges changed no line")
    );
}

/// A phase with no run at all has nothing to give a share of.
#[test]
fn a_phase_with_no_run_says_its_cache_reads_are_not_known() {
    let l = loaded(vec![Structure::PhaseOpened { phase: PhaseId(1) }]);
    assert_eq!(
        phase_metrics(&l, PhaseId(1)).cost.cache_read_share,
        Measure::unknown("no run of the phase reported its tokens of every kind")
    );
}

/// A run on a tool whose counts of each kind of token are not known to
/// be apart (Codex, whose cached input may be part of its input) is left
/// out of the share of cache reads and of the cost by kind, and the
/// figures say how many such runs they leave out; a phase with only such
/// runs, or a run whose start names no tool, gives no share, and says
/// why.
#[test]
fn a_run_whose_tool_s_counts_may_overlap_is_left_out_of_the_cache_read_share() {
    let plain = |s: Structure| (s, TextPart::new());
    // Codex's one quoted run: input 2,213,638 and cached 2,176,512.
    let codex: Used = ("gamma", None, [2_213_638, 0], Some(0), 2_176_512);
    let l = loaded_with_text(vec![
        plain(Structure::PhaseOpened { phase: PhaseId(1) }),
        started("finch"),
        used("finch", 2, &[("alpha", None, [10, 0], Some(10), 80)]),
        started_on("rook", "codex"),
        used("rook", 4, &[codex]),
    ]);
    let cost = phase_metrics(&l, PhaseId(1)).cost;
    // Over finch's run alone: 80 of 100, not 2,176,592 of 4,390,240.
    assert_eq!(cost.cache_read_share, Measure::Known(0.8));
    assert_eq!(
        serde_json::to_value(cost.token_runs).unwrap(),
        json!({"runs": 1, "left_out": 1})
    );
    assert_eq!(cost.token_runs_not_apart, 1);
    let opening = phase(&l, PhaseId(1)).json["opening"].clone();
    assert_eq!(
        opening[8],
        "  tokens that are cache reads: 80.0%, over 1 run(s), and 1 more on a tool whose counts \
         of each kind are not known to be apart"
    );
    assert_eq!(
        opening[9],
        "  cost of the tokens by kind: not known (the configuration gives no price under \
         [prices]), over 1 run(s), and 1 more on a tool whose counts of each kind are not known \
         to be apart"
    );

    let not_apart = "no run of the phase on a tool whose counts of each kind are known to be \
                     apart reported its tokens of every kind";
    let alone = loaded_with_text(vec![
        plain(Structure::PhaseOpened { phase: PhaseId(1) }),
        started_on("rook", "codex"),
        used("rook", 2, &[codex]),
        // A start whose text names no tool.
        plain(Structure::RunStarted {
            seat: seat("wren"),
            by: None,
            holding: vec![],
            process: None,
            at_reset: false,
        }),
        used("wren", 4, &[("alpha", None, [10, 0], Some(10), 80)]),
    ]);
    let cost = phase_metrics(&alone, PhaseId(1)).cost;
    assert_eq!(cost.cache_read_share, Measure::unknown(not_apart));
    assert_eq!(cost.spend_by_kind, Measure::unknown(not_apart));
    assert_eq!(
        serde_json::to_value(cost.token_runs).unwrap(),
        json!({"runs": 0, "left_out": 2})
    );
    assert_eq!(cost.token_runs_not_apart, 2);
}

/// The prices of one model: a million tokens of input, output, cache
/// read and cache write, in whole dollars.
fn prices_of(
    model: &str,
    [input, output, cache_read, cache_write]: [u32; 4],
) -> (String, KindPrices) {
    let price = |usd: u32| Price::try_from(f64::from(usd)).unwrap();
    let prices = KindPrices {
        input: price(input),
        output: price(output),
        cache_read: price(cache_read),
        cache_write: price(cache_write),
    };
    (model.to_owned(), prices)
}

/// One phase whose run used two models, a million tokens at a time. On
/// alpha: 1 of input, 2 of output, 10 of cache read and 1 of cache
/// write. On beta: 2 of input, 1 of output and none of the cache. A
/// second run, on gamma, has no closing count of its output and is left
/// out.
fn two_models() -> Loaded {
    const M: u64 = 1_000_000;
    let plain = |s: Structure| (s, TextPart::new());
    loaded_with_text(vec![
        plain(Structure::PhaseOpened { phase: PhaseId(1) }),
        started("finch"),
        used(
            "finch",
            2,
            &[
                ("alpha", Some(1), [M, M], Some(2 * M), 10 * M),
                ("beta", Some(1), [2 * M, 0], Some(M), 0),
            ],
        ),
        started("rook"),
        used("rook", 4, &[("gamma", None, [M, 0], None, 0)]),
    ])
}

/// With a price for each kind on both models, the phase gives each
/// kind's share of what its tokens cost at those prices, and says that
/// the cost is the priced one and not the spend reported, which here is
/// 2 dollars against 26 priced.
#[test]
fn a_phase_with_every_model_priced_splits_its_tokens_cost_by_kind() {
    // alpha: input 1 x $1, output 2 x $5, cache read 10 x $1, cache
    // write 1 x $2. beta: input 2 x $1, output 1 x $1, and its cache
    // prices meet no token.
    let l = priced(
        two_models(),
        [
            prices_of("alpha", [1, 5, 1, 2]),
            prices_of("beta", [1, 1, 9, 9]),
        ]
        .into(),
    );
    // Input 1 + 2 = 3, output 10 + 1 = 11, cache read 10, cache write 2:
    // 26 dollars.
    let cost = phase_metrics(&l, PhaseId(1)).cost;
    assert_eq!(
        serde_json::to_value(&cost.spend_by_kind).unwrap(),
        json!({
            "priced_nano_usd": 26_000_000_000u64,
            "input": 0.115,
            "output": 0.423,
            "cache_read": 0.385,
            "cache_write": 0.077,
        })
    );
    assert_eq!(cost.spend_nano_usd, Measure::Known(2_000_000_000));
    assert_eq!(
        phase(&l, PhaseId(1)).json["opening"][9],
        "  cost of the tokens by kind: input 11.5%, output 42.3%, cache read 38.5%, cache write \
         7.7% of $26.00 priced by [prices], not of the spend reported, over 1 run(s), and 1 more \
         reported no count of every kind"
    );
}

/// A model that used tokens and has no price makes the split not known,
/// and the reason lists each such model once; the model of a run left
/// out for want of a count is not among them.
#[test]
fn a_phase_with_a_model_that_has_no_price_says_which_model_lacks_one() {
    let l = priced(two_models(), [prices_of("alpha", [1, 5, 1, 2])].into());
    let unknown = "[prices] in the configuration gives no price for beta";
    assert_eq!(
        phase_metrics(&l, PhaseId(1)).cost.spend_by_kind,
        Measure::unknown(unknown)
    );
    assert_eq!(
        phase(&l, PhaseId(1)).json["opening"][9],
        format!(
            "  cost of the tokens by kind: not known ({unknown}), over 1 run(s), and 1 more \
             reported no count of every kind"
        )
    );
}

/// A configuration with no table of prices gives no split and says so,
/// and a phase with no run says that first.
#[test]
fn a_configuration_with_no_prices_says_the_split_is_not_known() {
    assert_eq!(
        phase_metrics(&two_models(), PhaseId(1)).cost.spend_by_kind,
        Measure::unknown("the configuration gives no price under [prices]")
    );
    let no_run = priced(
        loaded(vec![Structure::PhaseOpened { phase: PhaseId(1) }]),
        [prices_of("alpha", [1, 5, 1, 2])].into(),
    );
    assert_eq!(
        phase_metrics(&no_run, PhaseId(1)).cost.spend_by_kind,
        Measure::unknown("no run of the phase reported its tokens of every kind")
    );
}

/// A model that used no token needs no price, and tokens that cost
/// nothing at the prices given have no shares.
#[test]
fn a_model_that_used_nothing_needs_no_price_and_a_cost_of_nothing_has_no_shares() {
    let plain = |s: Structure| (s, TextPart::new());
    let l = loaded_with_text(vec![
        plain(Structure::PhaseOpened { phase: PhaseId(1) }),
        started("finch"),
        used(
            "finch",
            2,
            &[
                ("alpha", Some(1), [100, 0], Some(100), 0),
                ("beta", Some(0), [0, 0], Some(0), 0),
            ],
        ),
    ]);
    let paid = priced(l, [prices_of("alpha", [3, 1, 0, 0])].into());
    assert_eq!(
        serde_json::to_value(&phase_metrics(&paid, PhaseId(1)).cost.spend_by_kind).unwrap(),
        json!({
            "priced_nano_usd": 400_000,
            "input": 0.75,
            "output": 0.25,
            "cache_read": 0.0,
            "cache_write": 0.0,
        })
    );
    let free = priced(paid, [prices_of("alpha", [0, 0, 0, 0])].into());
    assert_eq!(
        phase_metrics(&free, PhaseId(1)).cost.spend_by_kind,
        Measure::unknown("the tokens cost nothing at the prices under [prices]")
    );
}

/// A spend is written to the cent, and one under a cent to two
/// significant digits, so that a measured spend never reads as nothing.
#[test]
fn a_spend_under_a_cent_is_written_to_two_significant_digits() {
    assert_eq!(super::usd(0), "$0.00");
    assert_eq!(super::usd(12_340_000_000), "$12.34");
    assert_eq!(super::usd(10_000_000), "$0.01");
    assert_eq!(super::usd(1_234_000), "$0.0012");
    assert_eq!(super::usd(5_000), "$0.000005");
}
