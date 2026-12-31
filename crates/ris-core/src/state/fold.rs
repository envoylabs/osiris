//! The fold: each event makes a new state from the one before it, and
//! changes none in place (D-316).

use std::hash::Hash as StdHash;
use std::iter::once;

use itertools::Itertools;

use super::FoldError;
use super::{Index, KindReview, Map, OnMain, PhaseCheck, Pushed, Review, Set, State};
use crate::event::{Event, LineMove, Structure};
use crate::ids::{DecisionId, ItemId, PhaseId};
use crate::primitives::{
    Blocker, CheckRun, Decision, DecisionState, FollowUp, Item, ItemState, Message, Phase,
    PhaseState, RetireRequest,
};

impl State {
    /// This state with the event `e` folded after it, as a new state.
    /// Reads `e.structure`, `e.seq` and `e.hash` only.
    pub fn after_event(self, e: &Event) -> Result<Self, FoldError> {
        let folded = self.with_structure(e.seq, &e.structure)?;
        Ok(Self {
            len: e.seq,
            head: e.hash,
            merging: in_line_after(&folded.merging, &e.structure),
            ..folded
        })
    }

    /// This state with what the event at `seq` records folded after it.
    fn with_structure(self, seq: u64, structure: &Structure) -> Result<Self, FoldError> {
        Ok(match structure {
            Structure::PhaseOpened { phase } => Self {
                phases: self.phases.insert(
                    *phase,
                    Phase {
                        id: *phase,
                        at: seq,
                        state: PhaseState::Open,
                    },
                ),
                ..self
            },
            Structure::PhaseClosed { phase, report } => {
                let p = self
                    .phases
                    .get(phase)
                    .ok_or(FoldError::UnknownPhase { seq, phase: *phase })?;
                Self {
                    phases: self.phases.insert(
                        *phase,
                        Phase {
                            state: PhaseState::Closed { report: *report },
                            ..p.clone()
                        },
                    ),
                    last_report: *report,
                    ..self
                }
            }
            Structure::ItemAdded {
                item,
                phase,
                checks,
                depends_on,
                reworks,
                by,
                findings,
                further: _,
            } => self.item_added(Item {
                id: *item,
                phase: *phase,
                added_in: *phase,
                at: seq,
                checks: checks.clone(),
                depends_on: depends_on.clone(),
                check_runs: Vec::new(),
                author: None,
                audited_by: Vec::new(),
                state: ItemState::Ready,
                carries: Vec::new(),
                reworks: *reworks,
                added_by: by.clone(),
                findings: findings.clone(),
                retire_request: None,
            }),
            // The phase may be one not opened yet: a tag is a plan.
            Structure::ItemDependencyAdded {
                item, depends_on, ..
            } => self.item_depends(seq, *item, depends_on)?,
            Structure::ItemScoped { item, phase, .. } => self.with_item(seq, *item, |i| Item {
                phase: *phase,
                ..i.clone()
            })?,
            Structure::ItemClaimed { item, agent } => self.with_item(seq, *item, |i| Item {
                author: Some(agent.clone()),
                state: ItemState::Claimed {
                    agent: agent.clone(),
                },
                ..i.clone()
            })?,
            Structure::ItemAudited { item, by } => self.with_item(seq, *item, |i| Item {
                audited_by: pushed(&i.audited_by, by.clone()),
                ..i.clone()
            })?,
            Structure::ItemBlocked { item, on } => {
                self.with_item_state(seq, *item, ItemState::Blocked { on: on.clone() })?
            }
            Structure::ItemReady { item, .. } => {
                let ready = self.with_item_state(seq, *item, ItemState::Ready)?;
                // Ready, the item is held by no seat, and what was
                // handed over of it is no one's to wait for. A claim is
                // made only of a ready item (`crate::transitions::ITEM`),
                // so no claim finds a hand-over standing.
                Self {
                    handed_over: ready.handed_over.remove(item),
                    refused: ready.refused.remove(item),
                    ..ready
                }
            }
            Structure::ItemDone { item, evidence } => self.with_item_state(
                seq,
                *item,
                ItemState::Done {
                    evidence: evidence.clone(),
                },
            )?,
            Structure::ItemMerged { item, commit, .. } => self.item_merged(seq, *item, commit)?,
            Structure::ActionRaised {
                action,
                by,
                blocks,
                informs,
            } => self.action_raised(seq, *action, by, blocks, informs),
            Structure::ActionCheckSet { action } => {
                self.with_action(seq, *action, |a| crate::primitives::Action {
                    check: Some(seq),
                    ..a.clone()
                })?
            }
            Structure::ActionDone { action, evidence } => {
                self.action_done(seq, *action, evidence)?
            }
            // A new run is the person's retry after fixing the setup:
            // what the last run reported is cleared.
            Structure::RunStarted { seat, .. } => Self {
                running: self.running.insert(seat.clone(), seq),
                faults: self.faults.remove(seat),
                brought_up: self.brought_up.remove(seat),
                ..self
            },
            // A start that failed before its run is recorded as a fault:
            // the seat is not started again until the person brings it up
            // again. A fault a seat reports about an item it holds stays
            // listed here; `ris`'s supervisor treats it as over once that
            // item merges.
            Structure::SetupFault { seat, .. } => Self {
                faults: appended(&self.faults, seat.clone(), seq),
                brought_up: self.brought_up.remove(seat),
                ..self
            },
            Structure::RiskJudged { phase, .. } => Self {
                risks: appended(&self.risks, *phase, seq),
                ..self
            },
            Structure::SpotPicked { phase, .. } => Self {
                spot_picks: appended(&self.spot_picks, *phase, seq),
                ..self
            },
            Structure::SpotFinding { .. } => self,
            Structure::LeapDrawn { phase, .. } => Self {
                leaps: appended(&self.leaps, *phase, seq),
                ..self
            },
            Structure::LeapFinding { .. } | Structure::LeapNothingWrong { .. } => self,
            Structure::KindReviewed {
                phase,
                kind,
                seat,
                tip,
                raised,
            } => Self {
                kind_reviews: appended(
                    &self.kind_reviews,
                    *phase,
                    KindReview {
                        at: seq,
                        kind: *kind,
                        seat: seat.clone(),
                        tip: tip.clone(),
                        raised: raised.clone(),
                        merged_since: 0,
                    },
                ),
                ..self
            },
            Structure::PhaseCheckRan {
                phase,
                check,
                commit,
                passed,
                evidence,
                since,
            } => Self {
                phase_checks: appended(
                    &self.phase_checks,
                    *phase,
                    PhaseCheck {
                        at: seq,
                        check: check.clone(),
                        commit: commit.clone(),
                        passed: *passed,
                        evidence: *evidence,
                        since: since.clone(),
                    },
                ),
                ..self
            },
            Structure::ReviewSkipped { phase, kind } => Self {
                skipped_reviews: appended(&self.skipped_reviews, *phase, *kind),
                ..self
            },
            Structure::ReviewsAsked { phase, kinds } => Self {
                asked_reviews: self.asked_reviews.insert(*phase, kinds.clone()),
                ..self
            },
            Structure::PhaseReviewed { phase, tip } => Self {
                reviews: self.reviews.insert(
                    *phase,
                    Review {
                        at: seq,
                        tip: tip.clone(),
                    },
                ),
                ..self
            },
            Structure::PhaseMerged { phase, first, last } => {
                self.phase_known(seq, *phase)?;
                Self {
                    on_main: self.on_main.insert(
                        *phase,
                        OnMain {
                            first: first.clone(),
                            last: last.clone(),
                        },
                    ),
                    ..self
                }
            }
            Structure::PhasePushed {
                phase,
                pushed_at,
                source,
            } => {
                self.phase_known(seq, *phase)?;
                Self {
                    pushed: self.pushed.insert(
                        *phase,
                        Pushed {
                            at: *pushed_at,
                            source: *source,
                        },
                    ),
                    ..self
                }
            }
            Structure::RunStopped { seat, .. } => self.run_stopped(seat),
            Structure::HoldBegan { seat, .. } => Self {
                holding_back: self.holding_back.insert(seat.clone(), seq),
                ..self
            },
            Structure::HoldEnded { seat } => Self {
                holding_back: self.holding_back.remove(seat),
                ..self
            },
            // A record of what a run used, read from the log by the run it
            // cites; nothing in the state depends on it.
            Structure::RunUsed { .. }
            | Structure::MergeChecked { .. }
            | Structure::MergeRebasing { .. } => self,
            // A refused merge is otherwise read from the log by what
            // tells its seat; the state keeps only that the item's commit
            // is to change (`refused`).
            Structure::MergeRefused { item, .. } => Self {
                refused: self.refused.insert(*item),
                ..self
            },
            // Which items are in the line of merges is folded for every
            // record (`in_line_after`); its order is read from the log by
            // what makes the merges.
            Structure::MergeAsked { .. }
            | Structure::MergeLeft { .. }
            | Structure::SupervisorStarted
            | Structure::SupervisorEnded { .. } => self,
            // A worker's process is read from the log by what stops it;
            // nothing in the state depends on it.
            Structure::WorkBegun { .. } => self,
            // What a brief showed is counted from the log; nothing in the
            // state depends on it.
            Structure::CitedChangeShown { .. } => self,
            // A checkpoint is read from the log by what shows it; nothing
            // in the state depends on it.
            Structure::CheckpointMade { .. }
            | Structure::CheckpointRefused { .. }
            | Structure::CheckpointTaken { .. } => self,
            // The item's return to ready is the `ItemReady` that follows;
            // what it was passed on with is read from the log by what
            // shows it.
            Structure::ItemPassedOn { .. } => self,
            // A check's start is read from the log by what says which
            // check is running; the state keeps the run once it ends.
            Structure::CheckStarted { .. } => self,
            // A record for counting the person's steps; the configuration
            // it records is not in the state.
            Structure::ConfigChanged { .. } => self,
            Structure::SeatPaused { seat, at } => self.seat_paused(seat, *at),
            Structure::ItemHandedOver { item, .. } => Self {
                handed_over: self.handed_over.insert(*item, seq),
                refused: self.refused.remove(item),
                ..self
            },
            Structure::SeatResumed { seat } => Self {
                paused: self.paused.remove(seat),
                stops_at: self.stops_at.remove(seat),
                ..self
            },
            Structure::SeatUp { seat, finish } => self.seat_up(seat, *finish),
            // Superseding an item closes any request to retire it, which
            // neither the retire nor its refusal could answer after.
            Structure::ItemSuperseded { item, by } => {
                let superseded = self.with_item(seq, *item, |i| Item {
                    state: ItemState::Superseded { by: *by },
                    retire_request: None,
                    ..i.clone()
                })?;
                Self {
                    index: Index {
                        // In id order, as a scan of the items gives it.
                        replaced: sorted_in(&superseded.index.replaced, *by, *item),
                        ..superseded.index
                    },
                    ..superseded
                }
            }
            // Retiring an item closes any request to retire it.
            Structure::ItemsRetired { items, .. } => items.iter().try_fold(self, |s, item| {
                s.with_item(seq, *item, |i| Item {
                    state: ItemState::Retired { at: seq },
                    retire_request: None,
                    ..i.clone()
                })
            })?,
            Structure::RetireRequested { item, by, kind } => {
                self.with_item(seq, *item, |i| Item {
                    retire_request: Some(RetireRequest {
                        by: by.clone(),
                        at: seq,
                        kind: *kind,
                    }),
                    ..i.clone()
                })?
            }
            // The move back to Ready, where nothing else holds the item,
            // is its own event, emitted by apply.
            Structure::RetireRefused { item, .. } => self.with_item(seq, *item, |i| Item {
                state: match &i.state {
                    ItemState::Blocked { on } => ItemState::Blocked {
                        on: on
                            .iter()
                            .filter(|b| **b != Blocker::RetireRequest)
                            .cloned()
                            .collect(),
                    },
                    other => other.clone(),
                },
                retire_request: None,
                ..i.clone()
            })?,
            Structure::DecisionRaised {
                decision,
                class,
                by,
                about,
                options,
                recommended,
            } => self.decision_raised(Decision {
                id: *decision,
                class: *class,
                by: by.clone(),
                at: seq,
                worded: seq,
                options: *options,
                recommended: *recommended,
                about: *about,
                state: DecisionState::Open,
                explained: None,
                follow_up: FollowUp::Unrecorded,
                read: None,
            }),
            Structure::DecisionExplained {
                decision,
                by,
                pros,
                cons,
                facts,
                no_facts,
            } => self.with_decision(seq, *decision, |d| Decision {
                explained: Some(crate::primitives::Explanation {
                    at: seq,
                    by: by.clone(),
                    pros: pros.clone(),
                    cons: cons.clone(),
                    facts: facts.clone(),
                    no_facts: *no_facts,
                }),
                ..d.clone()
            })?,
            Structure::DecisionRead {
                decision,
                by,
                failed,
                finding,
            } => self.with_decision(seq, *decision, |d| Decision {
                read: Some(crate::primitives::Reading {
                    at: seq,
                    by: by.clone(),
                    failed: failed.clone(),
                    finding: *finding,
                }),
                ..d.clone()
            })?,
            // A refusal raised nothing: it is in the log to be counted.
            Structure::DecisionRefused { .. } => self,
            Structure::DecisionTaken {
                decision,
                by,
                chosen,
            } => self.decision_taken(seq, *decision, by, *chosen)?,
            Structure::DecisionSentBack { decision, by } => {
                self.with_decision(seq, *decision, |d| Decision {
                    state: DecisionState::SentBack {
                        by: by.clone(),
                        at: seq,
                    },
                    ..d.clone()
                })?
            }
            Structure::DecisionRewritten {
                decision,
                options,
                recommended,
                ..
            } => self.with_decision(seq, *decision, |d| Decision {
                worded: seq,
                options: *options,
                recommended: *recommended,
                // The case it had was for the wording it replaces; the
                // `DecisionExplained` written with it gives the new one.
                explained: None,
                state: DecisionState::Open,
                ..d.clone()
            })?,
            Structure::ItemCarries { item, decisions } => {
                decisions.iter().try_fold(self, |s, d| {
                    s.decision(seq, *d)?;
                    s.carry(seq, *item, *d)
                })?
            }
            Structure::FollowUpQueued { decision }
            | Structure::FollowUpReturned { decision, .. } => {
                self.with_follow_up(seq, *decision, FollowUp::Queued)?
            }
            Structure::FollowUpTaken { decision, by } => self.with_follow_up(
                seq,
                *decision,
                FollowUp::Held {
                    by: by.clone(),
                    at: seq,
                },
            )?,
            Structure::FollowedUp {
                decision,
                by,
                items,
            } => {
                let followed = self.with_follow_up(
                    seq,
                    *decision,
                    FollowUp::Done {
                        by: by.clone(),
                        items: items.clone(),
                        at: seq,
                    },
                )?;
                items
                    .iter()
                    .try_fold(followed, |s, i| s.carry(seq, *i, *decision))?
            }
            Structure::CheckRan {
                item,
                check,
                passed,
                evidence,
            } => self.with_item(seq, *item, |i| Item {
                check_runs: pushed(
                    &i.check_runs,
                    CheckRun {
                        check: check.clone(),
                        passed: *passed,
                        evidence: *evidence,
                        at: seq,
                    },
                ),
                ..i.clone()
            })?,
            Structure::MessageSent {
                message,
                from,
                to,
                kind,
                about,
            } => Self {
                messages: self.messages.push_back(Message {
                    id: *message,
                    from: from.clone(),
                    to: to.clone(),
                    kind: *kind,
                    about: *about,
                    at: seq,
                }),
                ..self
            },
        })
    }

    /// The state with `added`, a new item, in it and in the indexes of
    /// what waits on an item and what reworks one.
    fn item_added(self, added: Item) -> Self {
        let item = added.id;
        let dependents = added
            .depends_on
            .iter()
            .fold(self.index.dependents.clone(), |m, d| appended(&m, *d, item));
        let reworked_by = match added.reworks {
            Some(r) => appended(&self.index.reworked_by, r, item),
            None => self.index.reworked_by.clone(),
        };
        Self {
            items: self.items.insert(item, added),
            index: Index {
                dependents,
                reworked_by,
                ..self.index
            },
            ..self
        }
    }

    /// `item` waits on `depends_on` beside what it waited on before.
    fn item_depends(
        self,
        seq: u64,
        item: ItemId,
        depends_on: &[ItemId],
    ) -> Result<Self, FoldError> {
        let depending = self.with_item(seq, item, |i| Item {
            depends_on: i.depends_on.iter().chain(depends_on).copied().collect(),
            ..i.clone()
        })?;
        // In id order, as a scan of the items gives it.
        let dependents = depends_on
            .iter()
            .fold(depending.index.dependents.clone(), |m, d| {
                sorted_in(&m, *d, item)
            });
        Ok(Self {
            index: Index {
                dependents,
                ..depending.index
            },
            ..depending
        })
    }

    fn item_merged(
        self,
        seq: u64,
        item: ItemId,
        commit: &crate::ids::CommitHash,
    ) -> Result<Self, FoldError> {
        let i = self.item(seq, item)?;
        let evidence = match &i.state {
            ItemState::Done { evidence } => evidence.clone(),
            _ => Vec::new(),
        };
        let merged = Item {
            state: ItemState::Merged {
                evidence,
                commit: commit.clone(),
            },
            ..i.clone()
        };
        // The phase's work moved on: a review before this no longer
        // covers it. A review of a kind stays, and counts what merged
        // after it.
        let (reviews, kind_reviews) = match merged.phase {
            Some(phase) => (
                self.reviews.remove(&phase),
                self.kind_reviews.insert(
                    phase,
                    listed(&self.kind_reviews, &phase)
                        .iter()
                        .map(|r| KindReview {
                            merged_since: r.merged_since + 1,
                            ..r.clone()
                        })
                        .collect(),
                ),
            ),
            None => (self.reviews.clone(), self.kind_reviews.clone()),
        };
        Ok(Self {
            items: self.items.insert(item, merged),
            refused: self.refused.remove(&item),
            reviews,
            kind_reviews,
            ..self
        })
    }

    fn action_raised(
        self,
        seq: u64,
        action: crate::ids::ActionId,
        by: &crate::ids::Actor,
        blocks: &[ItemId],
        informs: &[ItemId],
    ) -> Self {
        let raised = crate::primitives::Action {
            id: action,
            by: by.clone(),
            at: seq,
            blocks: blocks.to_vec(),
            informs: informs.to_vec(),
            check: None,
            state: crate::primitives::ActionState::Open,
        };
        let actions_about = blocks
            .iter()
            .chain(informs)
            .fold(self.index.actions_about.clone(), |m, i| {
                appended(&m, *i, action)
            });
        Self {
            actions: self.actions.insert(action, raised),
            index: Index {
                actions_about,
                ..self.index
            },
            ..self
        }
    }

    fn action_done(
        self,
        seq: u64,
        action: crate::ids::ActionId,
        evidence: &[crate::ids::EvidenceId],
    ) -> Result<Self, FoldError> {
        let done = self.with_action(seq, action, |a| crate::primitives::Action {
            state: crate::primitives::ActionState::Done {
                at: seq,
                evidence: evidence.to_vec(),
            },
            ..a.clone()
        })?;
        // The move back to Ready is its own event, emitted by apply.
        Ok(done.clear_blocker(&Blocker::Action(action)))
    }

    fn decision_raised(self, decision: Decision) -> Self {
        let decisions_about = match decision.about {
            Some(a) => appended(&self.index.decisions_about, a, decision.id),
            None => self.index.decisions_about.clone(),
        };
        Self {
            decisions: self.decisions.insert(decision.id, decision),
            index: Index {
                decisions_about,
                ..self.index
            },
            ..self
        }
    }

    fn decision_taken(
        self,
        seq: u64,
        decision: DecisionId,
        by: &crate::ids::Actor,
        chosen: usize,
    ) -> Result<Self, FoldError> {
        let taken = self.with_decision(seq, decision, |d| Decision {
            state: DecisionState::Taken {
                by: by.clone(),
                chosen,
                at: seq,
            },
            ..d.clone()
        })?;
        // The move back to Ready is its own event, emitted by apply.
        Ok(taken.clear_blocker(&Blocker::Decision(decision)))
    }

    /// A run of `seat` stopped. A seat brought up to finish what it held
    /// is down once its run has stopped.
    fn run_stopped(self, seat: &crate::ids::AgentName) -> Self {
        let paused = if self.finishing.contains(seat) {
            self.paused.insert(seat.clone())
        } else {
            self.paused.clone()
        };
        Self {
            running: self.running.remove(seat),
            finishing: self.finishing.remove(seat),
            paused,
            ..self
        }
    }

    /// The person paused `seat`, to stop `at` a point. A pause takes back
    /// the person's bringing it up: it is started again only by `ris up`.
    fn seat_paused(self, seat: &crate::ids::AgentName, at: crate::primitives::StopAt) -> Self {
        let stops_at = if at.is_claim() {
            self.stops_at.remove(seat)
        } else {
            self.stops_at.insert(seat.clone(), at)
        };
        Self {
            paused: self.paused.insert(seat.clone()),
            stops_at,
            brought_up: self.brought_up.remove(seat),
            finishing: self.finishing.remove(seat),
            ..self
        }
    }

    /// The person brought `seat` up, to finish what it holds where
    /// `finish` is set.
    fn seat_up(self, seat: &crate::ids::AgentName, finish: bool) -> Self {
        let brought_up = self.brought_up.insert(seat.clone());
        if finish {
            // Not paused, so that its run may start; it takes nothing
            // new (`takes_nothing_new`) instead.
            Self {
                brought_up,
                paused: self.paused.remove(seat),
                stops_at: self.stops_at.remove(seat),
                finishing: self.finishing.insert(seat.clone()),
                ..self
            }
        } else {
            Self {
                brought_up,
                finishing: self.finishing.remove(seat),
                ..self
            }
        }
    }

    /// Record that `item` carries out `decision`, once, keeping both
    /// lists in id order as a scan of the items gives them.
    fn carry(self, seq: u64, item: ItemId, decision: DecisionId) -> Result<Self, FoldError> {
        if self.item(seq, item)?.carries.contains(&decision) {
            return Ok(self);
        }
        let carrying = self.with_item(seq, item, |i| Item {
            carries: i
                .carries
                .iter()
                .copied()
                .chain(once(decision))
                .sorted()
                .collect(),
            ..i.clone()
        })?;
        Ok(Self {
            index: Index {
                carried_by: sorted_in(&carrying.index.carried_by, decision, item),
                ..carrying.index
            },
            ..carrying
        })
    }

    /// This state with `blocker` cleared from every item blocked on it.
    fn clear_blocker(self, blocker: &Blocker) -> Self {
        let items = self
            .items
            .values()
            .filter_map(|i| match &i.state {
                ItemState::Blocked { on } if on.contains(blocker) => Some(Item {
                    state: ItemState::Blocked {
                        on: on.iter().filter(|b| *b != blocker).cloned().collect(),
                    },
                    ..i.clone()
                }),
                _ => None,
            })
            .fold(self.items.clone(), |m, i| m.insert(i.id, i));
        Self { items, ..self }
    }

    /// The phase `phase`, which an event at `seq` cites, is in the log.
    fn phase_known(&self, seq: u64, phase: PhaseId) -> Result<(), FoldError> {
        if self.phases.contains_key(&phase) {
            Ok(())
        } else {
            Err(FoldError::UnknownPhase { seq, phase })
        }
    }

    fn item(&self, seq: u64, item: ItemId) -> Result<&Item, FoldError> {
        self.items
            .get(&item)
            .ok_or(FoldError::UnknownItem { seq, item })
    }

    fn decision(&self, seq: u64, decision: DecisionId) -> Result<&Decision, FoldError> {
        self.decisions
            .get(&decision)
            .ok_or(FoldError::UnknownDecision { seq, decision })
    }

    /// This state with `item` made anew by `change` from what it is.
    fn with_item(
        self,
        seq: u64,
        item: ItemId,
        change: impl FnOnce(&Item) -> Item,
    ) -> Result<Self, FoldError> {
        let changed = change(self.item(seq, item)?);
        Ok(Self {
            items: self.items.insert(item, changed),
            ..self
        })
    }

    /// This state with `item` in `state`.
    fn with_item_state(self, seq: u64, item: ItemId, state: ItemState) -> Result<Self, FoldError> {
        self.with_item(seq, item, |i| Item { state, ..i.clone() })
    }

    /// This state with `decision` made anew by `change` from what it is.
    fn with_decision(
        self,
        seq: u64,
        decision: DecisionId,
        change: impl FnOnce(&Decision) -> Decision,
    ) -> Result<Self, FoldError> {
        let changed = change(self.decision(seq, decision)?);
        Ok(Self {
            decisions: self.decisions.insert(decision, changed),
            ..self
        })
    }

    /// This state with `decision`'s follow-up at `follow_up`.
    fn with_follow_up(
        self,
        seq: u64,
        decision: DecisionId,
        follow_up: FollowUp,
    ) -> Result<Self, FoldError> {
        self.with_decision(seq, decision, |d| Decision {
            follow_up,
            ..d.clone()
        })
    }

    /// This state with `action` made anew by `change` from what it is.
    fn with_action(
        self,
        seq: u64,
        action: crate::ids::ActionId,
        change: impl FnOnce(&crate::primitives::Action) -> crate::primitives::Action,
    ) -> Result<Self, FoldError> {
        let changed = change(
            self.actions
                .get(&action)
                .ok_or(FoldError::UnknownAction { seq, action })?,
        );
        Ok(Self {
            actions: self.actions.insert(action, changed),
            ..self
        })
    }
}

/// The items in the line of merges, `merging`, once `structure` is
/// recorded.
fn in_line_after(merging: &Set<ItemId>, structure: &Structure) -> Set<ItemId> {
    match structure.line_move() {
        Some(LineMove::Join { item, .. }) => merging.insert(item),
        Some(LineMove::Leave(item)) => merging.remove(&item),
        None => merging.clone(),
    }
}

/// `list` with `value` after its last.
fn pushed<T: Clone>(list: &[T], value: T) -> Vec<T> {
    list.iter().cloned().chain(once(value)).collect()
}

/// The list `map` holds for `key`, empty where it holds none.
pub(super) fn listed<'a, K: Ord, T>(map: &'a Map<K, Vec<T>>, key: &K) -> &'a [T] {
    map.get(key).map_or(&[], Vec::as_slice)
}

/// `map` with `value` after the last of the list it holds for `key`.
fn appended<K: Ord + Clone, T: Clone>(map: &Map<K, Vec<T>>, key: K, value: T) -> Map<K, Vec<T>> {
    let list = pushed(listed(map, &key), value);
    map.insert(key, list)
}

/// `map` with `value` in the list it holds for `key`, kept in order.
fn sorted_in<K: Ord + Clone, T: Ord + Clone>(
    map: &Map<K, Vec<T>>,
    key: K,
    value: T,
) -> Map<K, Vec<T>> {
    let list = listed(map, &key)
        .iter()
        .cloned()
        .chain(once(value))
        .sorted()
        .collect();
    map.insert(key, list)
}

/// The pairs grouped by their first, each group's seconds in the order
/// the pairs came.
pub(super) fn grouped<K: Ord + StdHash + Clone, V>(
    pairs: impl Iterator<Item = (K, V)>,
) -> Map<K, Vec<V>> {
    pairs.into_group_map().into_iter().collect()
}
