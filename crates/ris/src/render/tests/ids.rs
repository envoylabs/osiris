use super::*;

/// Where each kind's form and word stand in `text`, in the list's order;
/// fails naming the kind `text` leaves out.
fn places(text: &str) -> Vec<usize> {
    kinds()
        .iter()
        .map(|(form, word)| {
            let at = text
                .find(form.as_str())
                .unwrap_or_else(|| panic!("{form} is not in: {text}"));
            assert!(
                text[at..].starts_with(&format!("{form} {word}"))
                    || text[at..].starts_with(&format!("{form} ({word})")),
                "{form} is not followed by {word} in: {text}"
            );
            at
        })
        .collect()
}

/// The help, the person's inbox and the refusal of a text that is no id
/// each name every kind of id, with its word, in one order: a kind added
/// to the list, or left out of one text, fails here.
#[test]
fn each_text_names_every_kind_of_id_in_the_list_s_order() {
    let texts = [help_line(), footer_line(), not_an_id("banana")];
    texts.iter().for_each(|text| {
        let at = places(text);
        assert!(at.is_sorted(), "out of order: {text}");
    });
}

/// The refusal names an action's id, which `ris show` takes, and keeps
/// its words around the list.
#[test]
fn the_refusal_of_a_text_that_is_no_id_names_every_kind() {
    assert_eq!(
        not_an_id("banana"),
        "`banana` is not an id; use I-n (item), D-n (decision), A-n (action), P-n (phase), \
         M-n (message) or E-<hash> (evidence); the hyphen is optional"
    );
}

/// Each form, with its `n` or `<hash>` filled in, is read as an id of
/// its kind, so the list's prefixes are the ones `ris show` parses.
#[test]
fn each_form_filled_in_is_an_id_of_its_kind() {
    let hash = "0".repeat(64);
    let [item, decision, action, phase, message, evidence] =
        kinds().map(|(form, _)| form.replace("<hash>", &hash).replace('n', "1"));
    assert!(item.parse::<ItemId>().is_ok(), "{item}");
    assert!(decision.parse::<DecisionId>().is_ok(), "{decision}");
    assert!(action.parse::<ActionId>().is_ok(), "{action}");
    assert!(phase.parse::<PhaseId>().is_ok(), "{phase}");
    assert!(message.parse::<MessageId>().is_ok(), "{message}");
    assert!(evidence.parse::<EvidenceId>().is_ok(), "{evidence}");
}
