//! `ris summary`: one picture of the open phase, and the phase's state
//! in a line.

use ris_core::ids::{Actor, AgentName, DecisionId, ItemId};
use ris_core::primitives::{Decision, DecisionClass, DecisionState, Item, ItemState};

use super::report::report_in;
use super::{
    Output, Scope, branch_line, inbox_in, item_line, next_phase, next_phase_json, ready_in,
    state_counts, with_checks,
};
use crate::project::Loaded;
use crate::schema;
use crate::style::Styling;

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
    let counted: Vec<&Item> = l
        .state
        .items
        .values()
        .filter(|i| scope.item(i))
        .filter(|i| {
            !matches!(
                i.state,
                ItemState::Superseded { .. } | ItemState::Retired { .. }
            )
        })
        .collect();
    let items = counted.len();
    let merged = counted
        .iter()
        .filter(|i| matches!(i.state, ItemState::Merged { .. }))
        .count();
    let not_started = counted
        .iter()
        .filter(|i| matches!(i.state, ItemState::Ready))
        .count();
    let in_progress: Vec<schema::InProgress> = counted
        .iter()
        .filter_map(|i| match &i.state {
            ItemState::Claimed { agent } => Some(schema::InProgress {
                item: i.id,
                seat: Some(agent.clone()),
            }),
            ItemState::Done { .. } => Some(schema::InProgress {
                item: i.id,
                seat: i.author.clone(),
            }),
            _ => None,
        })
        .collect();
    let set_aside: Vec<ItemId> = counted
        .iter()
        .filter(|i| matches!(i.state, ItemState::Blocked { .. }))
        .map(|i| i.id)
        .collect();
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

    let progress: Vec<String> = if items == 0 {
        vec!["no items yet: add one with `ris item add \"<goal>\"`".to_owned()]
    } else if ready_to_close && !undone.is_empty() {
        vec![format!(
            "all {items} items merged: the auditor's {} of the phase not done yet, \
             and `ris phase close` asks for each or its skip flag",
            undone.join(", ")
        )]
    } else if ready_to_close && !unpassed.is_empty() {
        vec![format!(
            "all {items} items merged: {} not passed on the phase's last commit yet, \
             and `ris phase close` waits for it",
            unpassed.join(", ")
        )]
    } else if ready_to_close && reviewed {
        vec![format!(
            "all {items} items merged and reviewed: ready to close with `ris phase close`"
        )]
    } else if ready_to_close {
        vec![format!(
            "all {items} items merged: ready to review with `ris phase review`"
        )]
    } else {
        let working = (!in_progress.is_empty()).then(|| {
            format!(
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
            )
        });
        let aside = (!set_aside.is_empty()).then(|| format!("{} set aside", set_aside.len()));
        [
            Some(format!("{merged} of {items} items merged")),
            working,
            aside,
            Some(format!("{not_started} not started")),
        ]
        .into_iter()
        .flatten()
        .collect()
    };
    let waiting = (!open_decisions.is_empty()).then(|| {
        format!(
            "{} open decision(s) wait on you: `ris decide`",
            open_decisions.len()
        )
    });
    let rewritten = (!sent_back.is_empty()).then(|| {
        format!(
            "{} decision(s) you sent back are being written again, and do not wait on you ({})",
            sent_back.len(),
            sent_back
                .iter()
                .map(|d| format!("{} with {}", d.id, d.by))
                .collect::<Vec<_>>()
                .join(", ")
        )
    });
    // With no seat running, the line ends by saying so and how to start
    // them, which says who takes the follow-ups up as well.
    let idle = items > 0 && !ready_to_close && running.is_empty();
    let follow_ups = l.state.follow_ups().len();
    let following = (follow_ups > 0).then(|| {
        let taker = if idle {
            String::new()
        } else {
            format!(": {}", super::follow_up_taker(follower, "them"))
        };
        format!(
            "{follow_ups} taken decision(s) wait for a follow-up \
             (`ris decision follow-ups`){taker}"
        )
    });
    let parts: Vec<String> = progress
        .into_iter()
        .chain(waiting)
        .chain(rewritten)
        .chain(following)
        .chain(faults.iter().map(|seat| {
            format!(
                "a setup fault on {seat} waits on you: `ris status` says what, then `ris up {seat}`"
            )
        }))
        .chain(idle.then(|| "no seat is running: start them with `ris up`".to_owned()))
        .collect();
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
    styling: Styling,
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
    let (queue_text, queue) = inbox_in(l, actor, scope, all, None, &Default::default(), styling);
    let (rep_text, rep) = report_in(l, scope, styling);
    let (rdy_text, rdy) = ready_in(l, scope, styling);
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
            styling.header("== decisions =="),
            queue_text,
            styling.header("== what waits on what =="),
            graph.draw(l),
            styling.header("== report =="),
            rep_text,
            styling.header("== ready =="),
            rdy_text
        )
    } else if let Some(phase) = l.state.open_phase() {
        let counts = state_counts(l, l.state.items.values().filter(|i| scope.item(i)));
        let state_line = state
            .as_ref()
            .map(|state| format!("{}\n", state.line))
            .unwrap_or_default();
        let spot_line = crate::spot::totals(l, phase.id)
            .map(|(places, items)| {
                format!("spot check: {places} place(s), {items} finding item(s)\n")
            })
            .unwrap_or_default();
        // The seats, under the first line: whether to wait, look into
        // one, or run `ris up` again is read from here.
        let seat_lines: String = seats
            .iter()
            .map(|seat| format!("  {}\n", crate::status::summary_line(seat)))
            .collect();
        // Said only where it matters: no seat will be started.
        let supervisor_line = if !supervisor.alive && supervisor.due {
            format!("{}\n", crate::status::supervisor_line(&supervisor))
        } else {
            String::new()
        };
        let goal_line = format!("{} open: {}\n", phase.id, l.text(phase.at, "goal"));
        let counts_line = if counts.is_empty() {
            String::new()
        } else {
            format!("items: {counts}\n")
        };
        let standing = state
            .as_ref()
            .map(|state| {
                format!(
                    "{}\n{}\n{}",
                    crate::reviews::line(&state.reviews),
                    state.spot_check.line(),
                    super::after_merge::lines(&state.after_merge)
                        .iter()
                        .map(|line| format!("{line}\n"))
                        .collect::<String>()
                )
            })
            .unwrap_or_default();
        let open = l
            .state
            .open_decisions()
            .filter(|d| d.class == DecisionClass::Substantive)
            .count();
        let open_line = if open > 0 {
            format!(
                "{open} open decision(s) in all, for the person\n  next: `ris decide` walks them; answer each with one of its options or with your own\n"
            )
        } else {
            String::new()
        };
        let foot = format!(
            "--\n{open_line}{carried}the report, decisions taken and failed checks: `ris report`"
        );
        [
            state_line,
            spot_line,
            seat_lines,
            supervisor_line,
            goal_line,
            branch_line(l, phase),
            counts_line,
            standing,
            format!("\n{}\n", graph.draw(l)),
            styling.dim(&foot),
        ]
        .concat()
    } else {
        let tagged = match &next {
            Some((phase, items)) if items.is_empty() => format!(
                "nothing is tagged for {phase}\n  next: plan it with `ris item add --phase {phase} \"<goal>\"` or `ris item phase <item> {phase}`\n"
            ),
            Some((phase, items)) => format!(
                "{} item(s) tagged for {phase}, which has them when it opens:\n{}",
                items.len(),
                items
                    .iter()
                    .map(|i| format!("  {}\n", item_line(l, i, styling)))
                    .collect::<String>()
            ),
            None => String::new(),
        };
        format!(
            "no phase is open\n  next: open one with `ris phase open \"<goal>\"`\n{tagged}{carried}"
        )
        .trim_end()
        .to_owned()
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
