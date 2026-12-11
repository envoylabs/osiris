use super::*;

/// The head of a brief whose item's goal is `goal`.
fn head(goal: &str) -> String {
    format!(
        "rules:   `ris rules` (b7df2ca35b9b); no rules file in this project\n\
         project: P-1 the phase goal\n         you are builder\n\
         item:    I-2 {goal}\n  checks: test\n"
    )
}

const MESSAGES: &str = "  messages, newest first; `ris show M-n` gives one in full:\n  \
                        M-1 Handoff from agent wren: the keys the reader needs, with their source…\n";

/// `n` decision lines of about 250 bytes each, newest first.
fn decisions(n: usize) -> Vec<String> {
    (1..=n)
        .rev()
        .map(|d| {
            format!(
                "  D-{d} {} → a (because a)\n",
                "a question about how the item is built ".repeat(6)
            )
        })
        .collect()
}

fn parts<'a>(
    head: &'a str,
    deps_whole: &'a str,
    deps_start: &'a str,
    decisions: &'a [String],
) -> Parts<'a> {
    Parts {
        item: ItemId(2),
        head,
        deps_whole,
        deps_start,
        actions: "",
        messages: MESSAGES,
        decisions,
    }
}

const DEP_START: &str =
    "  depends on I-1 (merged): The adapter starts a seat. (in full: ris show I-1)\n";

#[test]
fn a_brief_within_the_cap_is_every_part_whole() {
    let head = head("a short goal");
    let whole = "  depends on I-1 (merged): The adapter starts a seat. Then more.\n";
    let lines = decisions(2);
    let (text, kept) = fit(&parts(&head, whole, DEP_START, &lines));
    assert_eq!(kept, 2);
    assert_eq!(
        text,
        format!(
            "{head}{whole}{MESSAGES}  decisions:\n{}{}",
            lines[0], lines[1]
        )
    );
}

/// An item whose own goal and its dependency's goal come near the cap
/// keeps its messages and the pointer to its decisions: the
/// dependency's goal is cut to its start, then the oldest decisions.
#[test]
fn long_goals_leave_the_messages_and_the_decisions_pointer_in_place() {
    let head = head(&"word ".repeat(560));
    let whole = format!("  depends on I-1 (merged): {}\n", "dep ".repeat(500));
    let lines = decisions(6);
    let (text, kept) = fit(&parts(&head, &whole, DEP_START, &lines));
    assert!(text.len() <= BRIEF_MAX, "{} bytes", text.len());
    assert!(text.contains(MESSAGES), "{text}");
    assert!(text.contains(DEP_START), "{text}");
    assert!(!text.contains("dep dep"), "{text}");
    assert!(kept > 0 && kept < 6, "{kept}");
    // Newest first: the newest is kept, and the rest are counted.
    assert!(text.contains(&lines[0]), "{text}");
    assert!(
        text.ends_with(&format!(
            "  and {} older decision(s): ris show I-2\n",
            6 - kept
        )),
        "{text}"
    );
}

/// An item's own goal long enough to fill the cap alone is cut at its
/// end, and the messages and the pointer to the decisions still follow.
#[test]
fn a_goal_that_fills_the_cap_alone_is_cut_before_the_messages() {
    let head = head(&"word ".repeat(900));
    let lines = decisions(3);
    let (text, kept) = fit(&parts(&head, DEP_START, DEP_START, &lines));
    assert!(text.len() <= BRIEF_MAX, "{} bytes", text.len());
    assert_eq!(kept, 0);
    assert!(
        text.ends_with(&format!(
            "...\n{MESSAGES}  decisions:\n  and 3 older decision(s): ris show I-2\n"
        )),
        "{text}"
    );
    assert!(text.starts_with("rules:"), "{text}");
}

/// The cut falls on a character boundary, whatever the text before it.
#[test]
fn the_cut_never_splits_a_character() {
    for pad in 0..4 {
        let head = head(&format!("{}{}", "x".repeat(pad), "é".repeat(2400)));
        let (text, _) = fit(&parts(&head, "", "", &[]));
        assert!(text.len() <= BRIEF_MAX, "{} bytes", text.len());
        assert!(text.ends_with(&format!("...\n{MESSAGES}")), "{pad}");
    }
}
