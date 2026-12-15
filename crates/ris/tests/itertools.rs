//! itertools is how the code sorts, groups into a map and keeps each
//! once without a mutable binding (D-217, and the rule on mutation in
//! docs/project-rules.md). These are the three the code reaches for
//! most, each from an iterator to a value, checked for what it gives.

use std::collections::HashMap;

use itertools::Itertools;

#[test]
fn sorted_by_key_gives_a_new_list_in_the_key_s_order() {
    let seats = ["wren", "rook", "heron"];
    let by_length: Vec<&str> = seats.iter().copied().sorted_by_key(|s| s.len()).collect();
    assert_eq!(by_length, ["wren", "rook", "heron"]);
    let by_name: Vec<&str> = seats.iter().copied().sorted_by_key(|s| *s).collect();
    assert_eq!(by_name, ["heron", "rook", "wren"]);
    // The list it was made from is as it was.
    assert_eq!(seats, ["wren", "rook", "heron"]);
}

#[test]
fn into_group_map_groups_values_by_key_in_the_order_met() {
    let claims = [("rook", "I-1"), ("wren", "I-2"), ("rook", "I-3")];
    let by_seat: HashMap<&str, Vec<&str>> = claims.iter().copied().into_group_map();
    assert_eq!(
        by_seat,
        HashMap::from([("rook", vec!["I-1", "I-3"]), ("wren", vec!["I-2"])])
    );
}

#[test]
fn unique_keeps_the_first_of_each_in_the_order_met() {
    let named = ["I-3", "I-1", "I-3", "I-2", "I-1"];
    let once: Vec<&str> = named.iter().copied().unique().collect();
    assert_eq!(once, ["I-3", "I-1", "I-2"]);
}
