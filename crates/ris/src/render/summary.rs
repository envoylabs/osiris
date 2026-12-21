//! `ris summary`: one picture of the open phase, and the phase's state
//! in a line.

use ris_core::ids::{Actor, AgentName, DecisionId};
use ris_core::primitives::{Decision, DecisionClass, DecisionState, ItemState};

use super::report::report_in;
use super::{
    Output, Scope, branch_line, inbox_in, item_line, next_phase, next_phase_json, ready_in,
    state_counts, with_checks,
};
use crate::project::Loaded;
use crate::schema;
use crate::style;

/// The open phase's state, counted, and said in one line: what
/// `ris summary` opens with. `running` is the seats whose agent is
/// running now, and `follower` whether one of them follows decisions up
/// ([`super::follower_running`]); `reviewed`, whether the person's
/// review stands at the tip of the phase's work now
/// ([`crate::review::stands`]); `after_merge`, where each check that
/// runs after merges stands on that tip (`crate::status::after_merge`).
/// `None` with no phase open.
///
/// Every item of the phase that is neither superseded nor retired is in
/// exactly one of
/// `merged`, `in_progress` (claimed, or done and not yet merged),
/// `set_aside` (blocked) and `not_started`, so the four add up to
/// `items` and can be checked against the item list.
pub fn phase_state(
    l: &Loaded,
    running: &[AgentName],
    follower: bool,
    reviewed: bool,
    after_merge: &[schema::AfterMergeCheck],
) -> Option<schema::PhaseState> {
    let phase = l.state.open_phase()?.id;
    let scope = Scope::Open(Some(phase));
    let (mut items, mut merged, mut not_started) = (0, 0, 0);
    let (mut in_progress, mut set_aside) = (Vec::new(), Vec::new());
    for i in l.state.items.values().filter(|i| scope.item(i)) {
        match &i.state {
            ItemState::Superseded { .. } | ItemState::Retired { .. } => continue,
            ItemState::Merged { .. } => merged += 1,
            ItemState::Ready => not_started += 1,
            ItemState::Claimed { agent } => in_progress.push(schema::InProgress {
                item: i.id,
                seat: Some(agent.clone()),
            }),
            ItemState::Done { .. } => in_progress.push(schema::InProgress {
                item: i.id,
                seat: i.author.clone(),
            }),
            ItemState::Blocked { .. } => set_aside.push(i.id),
        }
        items += 1;
    }
    let open_decisions: Vec<DecisionId> = l
        .state
        .open_decisions()
        .filter(|d| d.class == DecisionClass::Substantive && scope.decision(l, d))
        .map(|d| d.id)
        .collect();
    let sent_back: Vec<&Decision> = l
        .state
        .decisions
        .values()
        .filter(|d| matches!(d.state, DecisionState::SentBack { .. }) && scope.decision(l, d))
        .collect();
    let faults: Vec<AgentName> = l
        .state
        .faults
        .iter()
        .filter(|(_, f)| !f.is_empty())
        .map(|(seat, _)| seat.clone())
        .collect();
    let ready_to_close = items > 0 && merged == items;
    let reviews = crate::reviews::standing(l, phase);
    let spot_check = crate::spot::standing(l, phase);
    let undone: Vec<&str> = reviews
        .iter()
        .filter(|r| !r.done)
        .map(|r| crate::reviews::said(r.kind))
        .chain((spot_check == crate::spot::Standing::Missing).then_some("spot check"))
        .collect();
    let unpassed: Vec<&str> = crate::after_merge::unpassed(after_merge)
        .into_iter()
        .map(|s| s.check.as_str())
        .collect();

    let mut parts = Vec::new();
    if items == 0 {
        parts.push("no items yet: add one with `ris item add \"<goal>\"`".to_owned());
    } else if ready_to_close && !undone.is_empty() {
        parts.push(format!(
            "all {items} items merged: the auditor's {} of the phase not done yet, \
             and `ris phase close` asks for each or its skip flag",
            undone.join(", ")
        ));
    } else if ready_to_close && !unpassed.is_empty() {
        parts.push(format!(
            "all {items} items merged: {} not passed on the phase's last commit yet, \
             and `ris phase close` waits for it",
            unpassed.join(", ")
        ));
    } else if ready_to_close && reviewed {
        parts.push(format!(
            "all {items} items merged and reviewed: ready to close with `ris phase close`"
        ));
    } else if ready_to_close {
        parts.push(format!(
            "all {items} items merged: ready to review with `ris phase review`"
        ));
    } else {
        parts.push(format!("{merged} of {items} items merged"));
        if !in_progress.is_empty() {
            parts.push(format!(
                "{} in progress ({})",
                in_progress.len(),
                in_progress
                    .iter()
                    .map(|p| match &p.seat {
                        Some(seat) => format!("{seat} on {}", p.item),
                        None => p.item.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !set_aside.is_empty() {
            parts.push(format!("{} set aside", set_aside.len()));
        }
        parts.push(format!("{not_started} not started"));
    }
    if !open_decisions.is_empty() {
        parts.push(format!(
            "{} open decision(s) wait on you: `ris decide`",
            open_decisions.len()
        ));
    }
    if !sent_back.is_empty() {
        parts.push(format!(
            "{} decision(s) you sent back are being written again, and do not wait on you ({})",
            sent_back.len(),
            sent_back
                .iter()
                .map(|d| format!("{} with {}", d.id, d.by))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    // With no seat running, the line ends by saying so and how to start
    // them, which says who takes the follow-ups up as well.
    let idle = items > 0 && !ready_to_close && running.is_empty();
    let follow_ups = l.state.follow_ups().len();
    if follow_ups > 0 {
        let taker = if idle {
            String::new()
        } else {
            format!(": {}", super::follow_up_taker(follower, "them"))
        };
        parts.push(format!(
            "{follow_ups} taken decision(s) wait for a follow-up \
             (`ris decision follow-ups`){taker}"
        ));
    }
    for seat in &faults {
        parts.push(format!(
            "a setup fault on {seat} waits on you: `ris status` says what, then `ris up {seat}`"
        ));
    }
    if idle {
        parts.push("no seat is running: start them with `ris up`".to_owned());
    }
    Some(schema::PhaseState {
        phase,
        line: parts.join("; "),
        items,
        merged,
        in_progress,
        set_aside,
        not_started,
        open_decisions,
        sent_back: sent_back.iter().map(|d| d.id).collect(),
        follow_ups,
        faults,
        running: running.to_vec(),
        ready_to_close,
        reviewed,
        spot_check,
        reviews,
        after_merge: after_merge.to_vec(),
    })
}

/// `ris summary`: the review view, one picture of the open phase. Its
/// goal, its items counted by state, and the graph: the phase's items with their
/// states, what they wait on, and the open decisions attached to any of
/// those. What is left out is counted in a footer that names the
/// command showing it. With no phase open it says so and how to open
/// one.
///
/// `all` is the long view of every phase instead: the decision queue,
/// the graph of all work in motion, the report and what is ready, each
/// section the same as its own command.
///
/// The JSON carries the same keys either way; by default `inbox`,
/// `report` and `ready` cover the open phase alone. `checks` is what
/// running the person's action checks did before this.
pub fn summary(
    l: &Loaded,
    actor: &Actor,
    all: bool,
    checks: Vec<String>,
    reads: crate::status::Reads,
) -> Output {
    use crate::graph::Node;
    let crate::status::Reads {
        running,
        seats,
        reviewed,
        supervisor,
        after_merge,
    } = reads;
    let scope = Scope::of(l, all);
    let state = phase_state(
        l,
        &running,
        super::follower_running(&seats),
        reviewed,
        &after_merge,
    );
    // The summary reads no git: a seat's done item is shown with its
    // commit as not known, which `ris inbox` reads.
    let (queue_text, queue) = inbox_in(l, actor, scope, all, &Default::default());
    let (rep_text, rep) = report_in(l, scope);
    let (rdy_text, rdy) = ready_in(l, scope);
    let graph = crate::graph::Graph::of_scope(l, scope);
    // Unsettled work left out: items not merged, superseded or retired
    // and decisions open or sent back that are outside the scope and not
    // drawn in the graph.
    let carried_items = l
        .state
        .items
        .values()
        .filter(|i| {
            !scope.item(i)
                && !graph.nodes.contains(&Node::Item(i.id))
                && !matches!(
                    i.state,
                    ItemState::Merged { .. }
                        | ItemState::Superseded { .. }
                        | ItemState::Retired { .. }
                )
        })
        .count();
    let (carried_open, carried_sent_back): (Vec<&Decision>, Vec<&Decision>) = l
        .state
        .pending_decisions()
        .filter(|d| !scope.decision(l, d) && !graph.nodes.contains(&Node::Decision(d.id)))
        .partition(|d| matches!(d.state, DecisionState::Open));
    // With no phase open, what the next one starts with: the items
    // tagged for it, which the text lists and the count below leaves
    // out.
    let next = next_phase(l);
    let listed = next
        .as_ref()
        .map_or(0, |(_, items)| if all { 0 } else { items.len() });
    let carried = if carried_items - listed + carried_open.len() + carried_sent_back.len() > 0 {
        let sent_back = match carried_sent_back.len() {
            0 => String::new(),
            n => format!(", {n} decision(s) sent back"),
        };
        format!(
            "{} item(s){sent_back} and {} open decision(s) outside {} are not shown\n  \
             next: `ris summary --all` shows them; the person tags one for a phase with `ris item phase <item> <P-n>`\n",
            carried_items - listed,
            carried_open.len(),
            if next.is_some() {
                "the next phase"
            } else {
                "the open phase"
            }
        )
    } else {
        String::new()
    };
    let text = if all {
        format!(
            "{}\n{}\n\n{}\n{}\n\n{}\n{}\n\n{}\n{}",
            style::header("== decisions =="),
            queue_text,
            style::header("== what waits on what =="),
            graph.draw(l),
            style::header("== report =="),
            rep_text,
            style::header("== ready =="),
            rdy_text
        )
    } else if let Some(phase) = l.state.open_phase() {
        let counts = state_counts(l, l.state.items.values().filter(|i| scope.item(i)));
        let mut s = String::new();
        let spot = crate::spot::totals(l, phase.id);
        if let Some(state) = &state {
            s.push_str(&format!("{}\n", state.line));
        }
        if let Some((places, items)) = spot {
            s.push_str(&format!(
                "spot check: {places} place(s), {items} finding item(s)\n"
            ));
        }
        // The seats, under the first line: whether to wait, look into
        // one, or run `ris up` again is read from here.
        for seat in &seats {
            s.push_str(&format!("  {}\n", crate::status::summary_line(seat)));
        }
        // Said only where it matters: no seat will be started.
        if !supervisor.alive && supervisor.due {
            s.push_str(&format!(
                "{}\n",
                crate::status::supervisor_line(&supervisor)
            ));
        }
        s.push_str(&format!(
            "{} open: {}\n",
            phase.id,
            l.text(phase.at, "goal")
        ));
        s.push_str(&branch_line(l, phase));
        if !counts.is_empty() {
            s.push_str(&format!("items: {counts}\n"));
        }
        if let Some(state) = &state {
            s.push_str(&format!(
                "{}\n{}\n",
                crate::reviews::line(&state.reviews),
                state.spot_check.line()
            ));
            for line in super::after_merge::lines(&state.after_merge) {
                s.push_str(&format!("{line}\n"));
            }
        }
        s.push_str(&format!("\n{}\n", graph.draw(l)));
        let open = l
            .state
            .open_decisions()
            .filter(|d| d.class == DecisionClass::Substantive)
            .count();
        let mut foot = String::from("--\n");
        if open > 0 {
            foot.push_str(&format!(
                "{open} open decision(s) in all, for the person\n  next: `ris decide` walks them; answer each with one of its options or with your own\n"
            ));
        }
        foot.push_str(&carried);
        foot.push_str("the report, decisions taken and failed checks: `ris report`");
        s.push_str(&style::dim(&foot));
        s
    } else {
        let mut s =
            String::from("no phase is open\n  next: open one with `ris phase open \"<goal>\"`\n");
        if let Some((phase, items)) = &next {
            if items.is_empty() {
                s.push_str(&format!(
                    "nothing is tagged for {phase}\n  next: plan it with `ris item add --phase {phase} \"<goal>\"` or `ris item phase <item> {phase}`\n"
                ));
            } else {
                s.push_str(&format!(
                    "{} item(s) tagged for {phase}, which has them when it opens:\n",
                    items.len()
                ));
                for i in items {
                    s.push_str(&format!("  {}\n", item_line(l, i)));
                }
            }
        }
        s.push_str(&carried);
        s.trim_end().to_owned()
    };
    Output::of(
        with_checks(text, &checks),
        &schema::Summary {
            inbox: queue,
            graph: graph.json(l),
            report: rep,
            ready: rdy,
            all,
            phase_state: state,
            seats,
            supervisor,
            next_phase: next.map(|(phase, items)| next_phase_json(l, phase, &items)),
            carried_over: schema::CarriedOver {
                items: carried_items,
                decisions: carried_open.len(),
                sent_back: carried_sent_back.len(),
            },
            checks,
        },
    )
}
