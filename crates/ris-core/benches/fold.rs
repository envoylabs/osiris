//! What the fold costs (D-316): the fold of a log as the core does it,
//! making a new state for every event from persistent maps, and, on the
//! state that fold leaves, one update of its map of items made three
//! ways: as the core makes it, and on the standard library's map in
//! place and as a new map, which are the forms it was chosen over.
//!
//! The log is a phase and `ITEMS` items added to it. The state's other
//! maps are smaller than its map of items, so an update of the items is
//! the dearest the fold makes for one event.
//!
//! The per-update lines are the comparison between the two folds. The
//! fold of the whole log on the standard maps updated in place is not
//! measured here, because the core no longer has it: a copy kept in
//! this file would be a second statement of how every kind of event
//! folds, which would drift from the core's and time a fold no command
//! runs. The update of a map is one thing the two folds do differently
//! for each event, and the one this benchmark times: the update on the
//! persistent map, beside the update in place and the update as a new
//! map on the standard one, each timed alone and with no copy of the
//! map around it. Whether it is all they do differently is not shown
//! here: the whole-log fold in place was last measured at commit
//! cc62984, before the core took the persistent maps, and D-316 quotes
//! that measurement, taken on another day than the lines below. The
//! numbers of runs of this benchmark are recorded in decisions about
//! I-609 and I-611.
//!
//! `cargo bench -p ris-core --bench fold` prints one line for each.

use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

use ris_core::command::{Rework, Tag};
use ris_core::primitives::Item;
use ris_core::{Command, ItemId, Policy, Salt, State, Text, apply, seal};

// The command tests' inputs, so the log timed here is sealed with the
// same salts and texts as theirs.
#[path = "../src/tests/command_inputs.rs"]
mod command_inputs;
use command_inputs::{salt_at, t};

/// About the number of items this repository's own log holds.
const ITEMS: u32 = 400;

/// How many times each measured thing is done; the mean is printed.
const ROUNDS: u32 = 2_000;

/// The log of a phase with `ITEMS` items in it, sealed through the core.
fn log() -> Vec<ris_core::Event> {
    let commands = std::iter::once(Command::PhaseOpen {
        goal: t("a phase"),
        move_on: false,
        branch: None,
    })
    .chain((0..ITEMS).map(|n| Command::ItemAdd {
        tag: Tag::Open,
        goal: t(&format!("item number {n}")),
        checks: vec![],
        depends_on: vec![],
        carries: vec![],
        reworks: Rework::Unstated,
        further: false,
        by: ris_core::ids::Actor::Person,
    }));
    commands
        .fold((Vec::new(), State::default()), |(log, state), c| {
            let effects = apply(&state, &c).expect("the command applies");
            let events = seal(&state, effects, 1, salt_at);
            let state = state.after(&events).expect("the events fold");
            ([log, events].concat(), state)
        })
        .0
}

/// The mean time of `ROUNDS` runs of `f`.
fn mean(f: impl Fn()) -> Duration {
    let start = Instant::now();
    (0..ROUNDS).for_each(|_| f());
    start.elapsed() / ROUNDS
}

/// The mean time of `ROUNDS` updates in place of `item` to `changed`, on one
/// standard map carried from each round to the next. Every round inserts a
/// key the map already holds, so the map keeps its size and shape, and no
/// round pays for a copy of it.
fn updated_in_place(items: BTreeMap<ItemId, Item>, item: ItemId, changed: &Item) -> Duration {
    let start = Instant::now();
    black_box((0..ROUNDS).fold(
        items,
        // Mutable for speed: `crates/ris-core/benches/fold.rs` is this
        // benchmark, and this is the in-place form it measures.
        |mut items, _| {
            black_box(items.insert(item, changed.clone()));
            items
        },
    ));
    start.elapsed() / ROUNDS
}

/// The map of items with `item` changed to `changed`, made as a new map from
/// the old one, on the standard library's map. Making a new map copies every
/// item into it, so this form's copy is its own cost.
fn rebuilt(items: &BTreeMap<ItemId, Item>, item: ItemId, changed: &Item) -> BTreeMap<ItemId, Item> {
    items
        .iter()
        .map(|(id, i)| {
            if *id == item {
                (*id, changed.clone())
            } else {
                (*id, i.clone())
            }
        })
        .collect()
}

fn main() {
    let log = log();
    let state = State::fold(&log).expect("the log folds");
    let item = ItemId(ITEMS / 2);
    let changed = state.items[&item].clone();
    let std_items: BTreeMap<ItemId, Item> =
        state.items.iter().map(|(id, i)| (*id, i.clone())).collect();

    let fold = mean(|| {
        black_box(State::fold(black_box(&log)).expect("the log folds"));
    });
    let persistent = mean(|| {
        black_box(black_box(&state.items).insert(item, changed.clone()));
    });
    let in_place = updated_in_place(std_items.clone(), item, &changed);
    let as_new = mean(|| {
        black_box(rebuilt(black_box(&std_items), item, &changed));
    });

    println!("events in the log: {}", log.len());
    println!("fold of the log, a new state for each event as the core does it: {fold:?}");
    println!("one update of {ITEMS} items, persistent as the core does it: {persistent:?}");
    println!("one update of {ITEMS} items, standard map in place: {in_place:?}");
    println!("one update of {ITEMS} items, standard map made new: {as_new:?}");
}
