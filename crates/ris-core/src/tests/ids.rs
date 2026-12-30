use super::*;

#[test]
fn ids_round_trip_through_their_display_form() {
    let id = ItemId(7);
    assert_eq!(id.to_string(), "I-7");
    assert_eq!("I-7".parse::<ItemId>(), Ok(id));
    assert_eq!("D-7".parse::<DecisionId>(), Ok(DecisionId(7)));
}

/// A start of a hash cites evidence where it is hex of at least the
/// shortest start's length, and comes back in lower case; one digit
/// fewer, or a digit that is not hex, cites none.
#[test]
fn a_start_cites_evidence_only_where_it_is_long_enough_and_hex() {
    let shortest = "a".repeat(EvidenceId::SHORTEST_START);
    assert_eq!(EvidenceId::start(&shortest), Some(shortest.clone()));
    assert_eq!(
        EvidenceId::start(&format!("{shortest}F")),
        Some(format!("{shortest}f"))
    );
    assert_eq!(EvidenceId::start(&shortest[1..]), None);
    assert_eq!(EvidenceId::start(&format!("{}g", &shortest[1..])), None);
    assert_eq!(EvidenceId::start(""), None);
}

#[test]
fn ids_of_the_wrong_kind_are_refused() {
    assert_eq!(
        "D-7".parse::<ItemId>(),
        Err(IdParseError::WrongPrefix { expected: "I" })
    );
    assert_eq!("I-x".parse::<ItemId>(), Err(IdParseError::NotANumber));
    assert_eq!(
        "D7".parse::<ItemId>(),
        Err(IdParseError::WrongPrefix { expected: "I" })
    );
    for bad in ["I", "I-", "I--7", "I 7", "I-7x", "7", "I+7", "I-+7", "x7"] {
        assert!(bad.parse::<ItemId>().is_err(), "{bad:?}");
    }
}

#[test]
fn the_hyphen_is_optional_on_input_and_always_shown() {
    assert_eq!("I7".parse::<ItemId>(), Ok(ItemId(7)));
    assert_eq!("D5".parse::<DecisionId>(), Ok(DecisionId(5)));
    assert_eq!("P12".parse::<PhaseId>(), Ok(PhaseId(12)));
    assert_eq!("M3".parse::<MessageId>(), Ok(MessageId(3)));
    assert_eq!("a-4".parse::<ActionId>().unwrap().to_string(), "A-4");
    assert_eq!("D5".parse::<DecisionId>().unwrap().to_string(), "D-5");
    assert_eq!("d5".parse::<DecisionId>(), Ok(DecisionId(5)));
    assert_eq!("i-7".parse::<ItemId>(), Ok(ItemId(7)));
    assert_eq!("i1".parse::<ItemId>(), Ok(ItemId(1)));
    assert_eq!("a1".parse::<ActionId>().unwrap().to_string(), "A-1");
    assert_eq!("d5".parse::<DecisionId>().unwrap().to_string(), "D-5");
    assert_eq!("p-1".parse::<PhaseId>(), Ok(PhaseId(1)));
    assert_eq!("P1".parse::<PhaseId>().unwrap().to_string(), "P-1");
}

#[test]
fn a_text_names_the_ids_written_in_their_display_form_as_words() {
    let named: Vec<MessageId> =
        named_in("Fix (M-381): from M-12's finding; see M-381, I-4 and M-7.").collect();
    assert_eq!(
        named,
        [MessageId(381), MessageId(12), MessageId(381), MessageId(7)]
    );
    // Not the input forms, not a longer word, not another kind.
    for text in [
        "m3 and M3",
        "M-03",
        "XM-3",
        "M-3x",
        "M-3-1",
        "I-3",
        "M-",
        "",
    ] {
        assert_eq!(named_in::<MessageId>(text).count(), 0, "{text:?}");
    }
}

#[test]
fn hashes_display_as_lowercase_hex() {
    let bytes: [u8; 32] = std::array::from_fn(|i| match i {
        0 => 0xab,
        31 => 0x01,
        _ => 0,
    });
    let hex = Hash(bytes).to_hex();
    assert_eq!(hex.len(), 64);
    assert!(hex.starts_with("ab00"));
    assert!(hex.ends_with("01"));
}
