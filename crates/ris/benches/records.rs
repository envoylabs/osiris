//! What the window's records cost (I-454): on a log the size of a
//! project that has run for a while, the time and the bytes of JSON of
//! the answer for one record (`ris::render::record`), which is what the
//! window gives the page for a click, and beside them those of every
//! record the log holds answered in turn, which is what a document of
//! all of them would cost to build and to send each time the page
//! follows it.
//!
//! The log is one open phase with `ITEMS` items, each claimed, `MESSAGES`
//! messages and `DECISIONS` decisions about them, the counts a log of
//! this repository held at twenty-three phases. Its texts are of the
//! lengths `TEXT` gives, near those of that log's goals and messages.
//! A real item carries more events than one claim (runs of checks, a
//! hand-over, a merge), so its record is longer: the numbers here are
//! below what such a log gives, and not above it.
//!
//! `cargo bench -p ris --bench records` prints one line for each.

use std::hint::black_box;
use std::time::{Duration, Instant};

use ris::project::Project;
use ris_core::command::{Command, Rework, Tag};
use ris_core::ids::{Actor, AgentName, ItemId};
use ris_core::primitives::{DecisionClass, MessageKind};

const ITEMS: u32 = 750;
const MESSAGES: u32 = 540;
const DECISIONS: u32 = 380;
/// Characters in each goal, message and question.
const TEXT: usize = 600;
const RUNS: u32 = 5;

#[path = "../src/tests/scratch.rs"]
mod scratch;

fn main() {
    let p = Project::init(
        &scratch::dir("bench-records"),
        false,
        &ris::starter_check::Starter::NoProjectFile,
    )
    .expect("the project is made");
    write_log(&p);
    let l = p.load().expect("the log loads");
    let reader = Actor::Person;

    let answer = |id: &str| {
        let a = ris::render::record(&l, &reader, &[], id);
        serde_json::to_string(&a).expect("the answer serialises")
    };
    let ids = ids(&l);
    let (all, bytes) = timed(|| ids.iter().map(|id| answer(id).len()).sum::<usize>());
    println!(
        "every record: {} answered in turn in {:?} (median of {RUNS}), {bytes} bytes of JSON",
        ids.len(),
        all
    );
    let (one, json) = timed(|| answer("I-375"));
    println!(
        "one record: I-375 answered in {:?} (median of {RUNS}), {} bytes of JSON",
        one,
        json.len()
    );
}

/// Every id `ris show` takes from the log `l`.
fn ids(l: &ris::project::Loaded) -> Vec<String> {
    let s = &l.state;
    s.items
        .keys()
        .map(ToString::to_string)
        .chain(s.decisions.keys().map(ToString::to_string))
        .chain(s.actions.keys().map(ToString::to_string))
        .chain(s.phases.keys().map(ToString::to_string))
        .chain(s.messages.iter().map(|m| m.id.to_string()))
        .collect()
}

/// The median time of `RUNS` runs of `f`, and what the last gave.
fn timed<T>(f: impl Fn() -> T) -> (Duration, T) {
    let runs: Vec<(Duration, T)> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            let out = black_box(f());
            (start.elapsed(), out)
        })
        .collect();
    let median = {
        let times: Vec<Duration> = itertools::sorted(runs.iter().map(|(d, _)| *d)).collect();
        times[times.len() / 2]
    };
    let last = runs.into_iter().last().expect("at least one run").1;
    (median, last)
}

/// A text of `TEXT` characters that passes the scan.
fn words(p: &Project, field: &str, n: u32) -> ris_core::text::Text {
    let s: String = format!("The {n}th of them, as written. ")
        .chars()
        .cycle()
        .take(TEXT)
        .collect();
    p.text(field, &s).expect("the text passes the scan")
}

fn run(p: &Project, c: &Command) {
    p.run(c).expect("the command applies");
}

fn write_log(p: &Project) {
    let seat = AgentName("builder".into());
    run(
        p,
        &Command::PhaseOpen {
            goal: words(p, "goal", 0),
            move_on: false,
            branch: None,
        },
    );
    (1..=ITEMS).for_each(|n| {
        run(
            p,
            &Command::ItemAdd {
                tag: Tag::Open,
                goal: words(p, "goal", n),
                checks: vec![],
                depends_on: vec![],
                carries: vec![],
                reworks: Rework::Unstated,
                further: false,
                by: ris_core::ids::Actor::Person,
            },
        );
        run(
            p,
            &Command::Claim {
                item: ItemId(n),
                agent: seat.clone(),
            },
        );
    });
    (1..=MESSAGES).for_each(|n| {
        run(
            p,
            &Command::MessageSend {
                from: Actor::Agent(seat.clone()),
                to: AgentName("auditor".into()),
                kind: MessageKind::Finding,
                about: Some(ItemId(1 + n % ITEMS)),
                body: words(p, "body", n),
            },
        );
    });
    (1..=DECISIONS).for_each(|n| {
        run(
            p,
            &Command::DecisionRaise {
                by: Actor::Agent(seat.clone()),
                about: Some(ItemId(1 + n % ITEMS)),
                class: DecisionClass::Mechanical,
                question: words(p, "question", n),
                options: vec![words(p, "option", n), words(p, "option", n + 1)],
                recommended: 0,
                rationale: words(p, "rationale", n),
            },
        );
    });
}
