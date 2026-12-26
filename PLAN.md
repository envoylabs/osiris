# Osiris: a harness for parallel agent work

**Status:** draft, 2026-11-03; amended 2026-11-05, 2026-11-11,
2026-11-12, 2026-11-13, 2026-11-16, 2026-11-17, 2026-11-22,
2026-12-02, 2026-12-15, 2026-12-18, 2026-12-19, 2026-12-20, 2026-12-22,
2026-12-24 and 2026-12-26.
This document is the design. What is built and what is left is in the
harness's own log (`ris ready`, `ris report`), not here.

## Goal

Let one person direct 1–5 coding agents working in parallel on a
codebase, with the person deciding and the agents building and testing.
The person's attention goes to decisions and to phase-end review, not to
running tests, approving edits one at a time, or keeping status
documents in step.

The harness is portable and does not depend on any one agent vendor.
On a new machine the steps are: `git pull` the harness, let an agent set
it up, start work. It drives a working method rather than fitting
itself to the workflow of any one project; each codebase brings its own
assumptions through a manifest.

## Principles

1. **A decision-making harness as much as a coordination harness.** The
   aim is to amortise the cost of governance, deciding and with it
   coordinating, so the human's cost per phase stays close to constant
   rather than growing linearly with the number of items or agents. The
   mechanisms:
   - decisions are batched to phase boundaries rather than taken one by
     one as work hits them;
   - a recorded decision is memoized reasoning: decided once, reused by
     every item it touches, never re-derived or re-argued;
   - mechanical decisions never reach the human (the decision rule
     below);
   - review is one report per phase, not one approval per change.

2. **Centaur, not reverse centaur.** Each side does what it is best at.
   The human does design and decisions; the automation does the
   mechanical steps: running checks, sequencing, integrating, recording
   state, assembling reports. A human doing a mechanical step is a
   defect in the harness, not a working arrangement. The usual cause is
   an environment where the agents cannot run the real checks
   themselves; isolated per-agent environments are how the harness
   removes it.

3. **Verify, don't trust; settled facts are final.** Facts are reified
   in the harness as evidenced things. Trust in the moment is what lets
   work run uninterrupted: an agent acts on a mechanical decision, or
   on another agent's report, without waiting. But once something is
   settled (code written and integrated, a decision confirmed at
   review, a design record written), it becomes **final**: a fact the
   harness holds with its provenance, which can be
   - **looked up and introspected:** what was settled, when, by whom,
     on what evidence, and what depends on it; and
   - **verified or falsified at any time:** every final claim carries
     the check that would show it false, and re-running that check
     against the current tree either confirms it or reopens it.
   Final facts change only by an explicit new decision that supersedes
   them, never by being edited in place.

4. **An interruption is an ordinary event, and ris comes back from one
   by itself.** A person working with seats closes the machine's lid at
   the end of a day or for a meeting, and loses the network while
   travelling, while seats are in the middle of runs, builds and
   merges. Any process ris starts or is run by can be cut at any
   moment: the agent tool, a check, a command of ris, the process that
   started a run. After a cut:
   - nothing finished is lost;
   - `ris status` tells the truth about every seat with nothing done by
     the person first: a run whose process is gone is not running, and
     where no supervisor is left to start a seat again, it says so;
   - a seat started again reads what it has in hand and what comes
     next; and
   - the command that was cut, run again, comes to the same end.

   Nothing that records the end of a process is trusted to run, since a
   cut process records nothing: what reads a seat's state asks the
   operating system whether the process holding the run is still there,
   and the supervisor records the stop of a run, or the leaving of a
   merge, whose process is gone. `crates/ris/tests/cut.rs` cuts a seat's
   work at each point it passes and holds the four statements there; a
   point where one does not yet hold is listed in it with the item that
   fixes it, and the list only shrinks.

## The cost model

The model is an anchoring design's: one commitment per window covers
any number of transactions, so cost is a function of windows, not of
participants or volume.

| anchoring design | harness |
|---|---|
| transactions submitted in a window | agent output: mechanical decisions, check results, asserted claims |
| the window | the phase, as long as the person chooses |
| closing the window's set | closing a phase: asserted claims become final |
| one anchoring per window, whatever the volume | one human review per phase, whatever the number of agents |
| one slot per key per window, last write wins | the human reviews an item's final state, not its churn |
| verifier cost proportional to windows crossed | catch-up and introspection cost proportional to phases crossed; finality means mostly only the head is needed |
| a hash chain with no gaps | each phase report carries the previous one's hash, so nothing is settled outside a phase |

**Claim:** the human's cost is proportional to the number of phases, that
is to elapsed time, not to agents × items. Adding an agent adds work
inside a window, not reviews.

Three conditions make it hold:

1. **The report grows sublinearly with the phase's work.** Substantive
   decisions and exceptions (failed checks, reclassified decisions,
   falsified claims) are read in full; mechanical work appears as counts
   with drill-down on request.
2. **A decision budget per phase.** The number of substantive decisions a
   phase may queue is capped to the human's attention at a review.
   Similar questions are merged; anything over budget waits for the next
   phase, and agents keep working on what it does not block. More
   agents mean more surface and more genuine questions, so without the
   cap the cost per window grows with the agent count.
3. **The window is chosen by the budget, not by habit.** Longer phases
   mean fewer reviews but larger reports, later finality and more
   provisional work at risk when a decision is overturned; shorter
   phases mean more reviews. Pick the longest window whose decisions fit
   the budget and whose blast radius on an overturned decision is
   acceptable.

## What it fixes

These costs come from a long multi-phase project (a Rust workspace of
about a dozen crates, built over several months by one person directing
one agent at a time):

1. **The human was in the inner loop.** The agent's environment could not
   run the real test suite (no Docker, no port binding), so the person
   ran almost every gate, and every failure cost a round trip.
2. **Decisions arrived mid-implementation.** Each one stopped work,
   waited for the person and resumed with context rebuilt.
3. **State was recorded several times.** One placement decision meant
   edits to an item entry, a step table and a decisions list; resuming
   work relied on a growing free-text pick-up note.
4. **Ordering was serialised and kept being renegotiated,** because
   every item queued on the same human-run gate.
5. **Standing rules lived in three places** (global agent instructions,
   agent memory, a code-practice ADR), each phrased for a different
   reader.
6. **One shared backlog file** (about 4,800 lines) was the source of
   truth for status, so it was expensive to load and would conflict
   under parallel edits.

## Working model

### Phases

A phase runs in four steps, each the person's: open the phase, bring
the seats up, review, close the phase. There is no check-in in between.
Between up and review the agents never wait for the person: a
substantive decision sets its item aside and the agent takes another,
so nothing raised while the phase runs stops it, and every queued
decision is put to the person once, at review. The review is one
command, `ris phase review`: the phase's state, a walk of the queued
decisions, and the change set ranked by risk, recorded as reviewed at
the tip of the phase's work. The close refuses a tip that has not been
reviewed, so whatever reaches the phase's branch after the review, by
a merge or by hand, is read before the phase closes; the person may
close unreviewed by saying so. The close also refuses while one of the
three reviews an auditor does over the phase's whole change set (the
code review, the simplify pass, the security review) has not been
recorded, unless a flag on the close skips that kind; a skip is
recorded with the close, and leaves the checks and the person's own
review as they are. An item's phase is a
tag: the open phase, a later phase by number, or none, which is the
backlog. Seats work only the open phase's items. Planning lives in the
harness between phases: an item is added and tagged with no phase open,
opening a phase brings in every item tagged for it (or moves their tags
on by one), and closing a phase merges what is merged and clears the
tag of each item left unmerged, which waits in the backlog until the
person tags it again. How long a phase
runs is the person's choice, and nothing sets a default length or a
schedule for it (Check-ins on demand).

1. **Plan.** From a goal, an agent drafts the items and the decisions
   they need. The person answers the decision batch in one sitting.
2. **Build.** Agents claim items and work in parallel, each in its own
   worktree and environment.
3. **Done means evidence.** An item is done when its checks pass and the
   evidence (test output, benchmark files, logs) is attached.
4. **Merge.** A finished item merges onto the phase's one branch as soon as
   it is done, not at the end of the window: it is rebased onto the
   head, and the full checks run again on the result (Commits).
5. **Review.** At phase end the person reads one generated report:
   decisions taken, diffs, evidence, deviations from the rules. Anything
   the person overturns becomes a new item. `ris phase review` is that
   step, and the close waits for it.

### Check-ins on demand

The person checks in when they choose, and there is no schedule. The
phase's four steps (open, up, review, close) are the only points at
which the person acts, so they have taken the place of a schedule of
check-ins: no default number a day, no boundaries, no close-out, and no
`[windows]` table in the configuration. A timer that issues check-ins
is not built, and none is planned.

Time still enters the core only as a command: the pure core never reads
the clock, the person's command is what moves a phase on, and the log
records when each step happened. How long a phase should run is judged
from the phases themselves, as the cost model's third condition asks:
the budget filling, or agents running out of unblocked work, long
before the person reviews says the phase ran too long; a review with
little to decide says it was too short.

### The decision rule

- **Mechanical decisions: the agent goes ahead and logs it.** Blockers
  found during an item, adjacent things discovered along the way, and
  the way an implementation unfolds while working an issue.
- **Substantive decisions: queued for the person.** The test is the cost
  of reversing, not whether reversal is possible: a decision can be
  reversible and still expensive to reverse. Substantive if it removes
  or renames something in a contract (an API, a data or wire format, a
  public interface) or changes what an existing part means, adds or
  swaps a dependency, changes the phase's scope or the order of other
  agents' items, or sets a design direction other work will build on.
  The agent records it with options and a recommendation, sets that item
  aside and takes another.
- **Adding to a contract is mechanical.** A new event type, a new JSON
  key or a new optional field breaks no reader that ignores what it
  does not know, so it is cheap to reverse while nothing depends on it
  yet; the agent logs it and the review reads it. Removing,
  renaming or changing the meaning of what is already there stays
  substantive.
- **Misclassification is caught at review.** The phase report lists the
  mechanical decisions too, one line each, so one that should have been
  substantive is seen at the phase's review.

### Checks, not gates

A check is a command and its pass condition, declared per project. For
most projects it is "the tests are green". A phase pauses when its items
are done or blocked and its substantive decisions are waiting; usually
nothing needs running at that point, only the decision queue draining.

A seat commits its item and runs `ris done`, which hands it over
(D-247): it records `item_handed_over`, starts the item's work in a
process of ris's own, apart from the command (D-229), and returns at
once, and the seat's session ends. The work runs the item's checks on
the commit and, when they pass, its merge when its turn comes, with no
agent running; a check that passed on the commit is not run again where
the tree that lands is the same. A seat runs no `ris merge`; `ris merge`
stays for the person and puts the merge in the line, returning at once
(D-242). A failed check and a refused merge are recorded in the log, and
the supervisor starts the seat for them, with what the work printed
first in its inbox (`hand::Wake::Failed`, `Wake::Refused`). Since any
seat may write `.osiris/work/`, the inbox shows what a work printed
only where the log records a failure of the item since its hand-over,
and only where it passes the text checks; else it says the text was
left out (`hand::not_landed`). A merge that
lands starts it where it has more to take (`Wake::Merged`). No seat is
started while its work runs. `ris done` run again for an item whose work
runs starts no second copy, and once a merge has landed `ris merge`
gives the merge the log records. Each piece of work is found by its item under `.osiris/work/`, where a
lock its process holds for its life tells work that runs from work
whose process died. Plain `ris down` lets a seat's work run to its end
(D-240); `ris down --now` has the supervisor stop it with the seat's
agent, and `ris status` shows the seat waiting on it. Item checks have
no deadline of ris's own (D-232); a check that hangs is stopped by
`ris down --now`.

### Commits

The item is the unit of change in git, as it is in the harness. Each
phase has one branch, and every item of the phase merges onto it.

- **One branch per phase.** It starts from the main line when the phase
  opens, and is checked out nowhere: every writer, the lead included,
  works in a worktree of its own, and a merge moves the phase branch by
  a compare-and-swap ref update, which needs only the git directory, so
  a sandboxed seat can merge without writing the person's checkout. The
  main checkout is the person's and stays on the main line. Nothing is reconciled at the end of the window: reconciling
  happens at each merge. Provided nothing else writes to the main
  line during the phase, the closing merge has no conflicts.
- **Merging is a command, and the daemon takes one at a time.**
  Merges therefore have a total order, the order of the log. To merge,
  an item is rebased onto the branch's head and the full checks run on
  the result. Those include the checks of every item merged before it,
  so the later one builds on the earlier: undoing an earlier change
  fails that change's falsifier. A merge that conflicts or fails the
  checks is refused and the item returns to its author, who has
  meanwhile taken another.
- **A change is protected by its falsifier, not by its branch.** At
  phase close `verify all` re-runs every claim asserted in the phase
  against the final tree. The protection is as strong as the checks: a
  change with weak checks can be undone unnoticed by a later rebase.
  Whether its lines are still present is no test, since later items
  rightly rewrite them.
- **Only finished items merge.** Half-done work on the shared branch
  would leave other agents building on a tree whose failures are not
  theirs.
- **Each writer has a working ref.** A writer's worktree is on a branch
  of its own, on which it commits, amends and rebases as it likes, one
  item at a time; the claim keeps other writers off. Only with phase
  branches off does a single writer commit straight onto the main line
  in the main checkout.
- **One commit per item.** A finished item merges as a single commit
  with the item's id in its message, so `why <file>` can go from a line
  to its commit, its item, the decisions that touched it and its
  evidence. A commit is as large as its item, so small commits come
  from decomposition at planning time. Inside an item, the logged
  mechanical decisions are the breakdown.
- **Fix forward once merged.** Other agents may have built on the
  phase's branch, so it is not rewritten: an accepted finding, or a
  decision overturned at review, merges as a further commit against the
  same item or a new one.
- **Nothing is pushed before the phase boundary.** The phase's branch
  is pushed at phase close, after the review, when state is exported
  too. Inside the window everything is local, so a confidentiality leak
  caught there can still be removed by rewriting local history. That is
  the one exception to fixing forward.
- **One merge commit per phase.** The phase's branch merges into the
  main line without fast-forward. `git log --first-parent` then shows
  one commit per phase, and the full log shows the items.
- **A phase closes when its work is on the main line.** The closing
  merge made here puts it there. Where the merge is left to a git
  server (`merge_on_close = false`), the person pushes the branch, the
  server merges it, the person pulls, and `ris phase close` looks for
  the work on the local main line: the branch's tip in its history (a
  merge commit or a fast-forward), a commit making the same change for
  each of the branch's (a rebase), or one commit making the branch's
  whole change (a squash), compared by git's patch id. Until it is
  found the close is refused and the phase stays open, so what the
  server's build or review asks for is still work of that phase. The
  close records the first and last commits of the work on the main
  line as a `phase_merged` event, which is what the closed phase's map
  reads; a merge resolved by hand makes a different change, and the
  person names its commit (`--merged-at`). `ris` fetches and pushes
  nothing.
- **A phase's branch is named once, when the phase opens.** It is
  `phase/P-n`, or the name `ris phase open --branch <name>` gives where
  a project's convention needs another. A given name is kept as the
  `branch` text of the phase's opening event, beside its goal, and is
  read back in one place, so merges, `ris up`, `ris status`, `ris map`
  and the closing merge cannot disagree about which branch the phase's
  work is on. It is text, not structure: it is scanned as it goes in
  and can be removed like any other, and a phase whose name was removed
  is read as having the default.
- **Commits carry the git identity configured on the machine.** That is
  the user's to set, and the harness does not override it for agents'
  commits. Which agent wrote an item is in the log, under the agent's
  name.
- **Commit messages are agent-written free text,** and pass the
  confidentiality scan with the diff. They follow the conventional
  style, `type(scope): summary`, so a log scans at a glance, with the
  item's id as a trailer.
- **Co-authorship is recorded by alias.** Each commit carries an
  `Agent: <name>` trailer naming the seat that did the item, and merge
  refuses one that does not match the item's claimant. The alias is
  what a reader needs; the model behind a seat is in the seat's logged
  binding. Trailers that carry an email address are not used, so the
  message scan needs no exceptions: a commit message is free text, and
  any rule that skips lines by their prefix would let anything through
  under that prefix.

### Arrangements: width and audit

A setup has two independent properties. The number of agents follows
from them; it does not define them.

- **Width:** how many items are being written at once. Each builder is
  a writer, with its own worktree and environment. Width above one
  needs items that do not collide, a working tree per builder and
  per-agent environments.
- **Audit:** whether an agent other than an item's author examines the
  item before review. The auditor never writes to the tree. The checks'
  output is already evidence; the auditor judges what a check cannot:
  whether the diff does what the item asked, whether the evidence
  supports the claim that it is done, whether the rules were kept, and
  whether any decision logged as mechanical should have been
  substantive. The auditor reviews the open phase's items: `ris audit`
  is that queue, and `ris audit --all` adds earlier phases' unreviewed
  items, so audit cost is bounded by the phase rather than by history.
  Beside the items, the auditor does three reviews once in a phase,
  each over the phase's whole change set and each following a skill
  osiris ships: the code review, the simplify pass and the security
  review. They are due when every item of the phase has merged, while
  there is still room in the phase to fix what they find: a finding
  goes into the open phase as an item naming the item it corrects, and
  an item that merges after a kind was recorded does not ask for that
  kind again. `ris audit --review <kind>` records one with the tip it
  read, and `ris phase close` asks for each kind or its skip flag.
  The phase also requires a completed spot check unless its scope is off
  or the person skips it at close.

| arrangement | width | audit | needs beyond the core |
|---|---|---|---|
| solo | 1 | off | nothing |
| pair: a lead and an auditor | 1 | on | messages |
| parallel | 2 to 5 | on or off | decomposition, a working tree per builder, per-agent environments, a runner |

A pair is not parallel operation with two agents. Two builders are two
writers: they need items that do not collide and a working tree each,
and what they buy is throughput. A lead and an auditor are one writer:
there is nothing to merge and no second environment, and what they buy
is independent verification, the claim that an item is done examined by
an agent that did not write it. The windows, the decision rule, the
budget and the review are the same in every arrangement, and audit can
be added at any width.

What audit adds to the harness:

- **Author and auditor differ.** An agent cannot audit an item it
  wrote; the core refuses it. Where two runners are available the
  auditor runs on a different model from the author, so the two are
  less likely to share a blind spot.
- **The author does not wait.** It marks the item done on its checks
  and takes the next. A finding the author accepts reopens the item. A
  finding the author disputes is queued for the person as a decision,
  inside the budget. Audit therefore costs agent time, and the person's
  only through disputed findings, which the budget caps.
- **A finding is evidence, not a falsifier.** It is a judgement and
  cannot be re-run, so finality still rests on checks. A finding worth
  keeping is turned into a check.
- **The report shows audit by exception:** counts of items audited and
  findings accepted, and disputed findings in full.

**The arrangement to start with is the pair.** It exercises claims,
decisions, messages, evidence and the report with two agents and none
of the machinery that width needs, and it puts a second reader on every
item while the checks are still few. Width follows once decomposition,
per-builder working trees and per-agent environments exist.

### Agent names

Each agent seat has a durable name, set in configuration, so that its
record can be followed across sessions:
whose items reopen, whose findings are upheld, whose mechanical
decisions are reclassified at review.

```toml
[agents.heron]
role   = "lead"       # lead, builder or auditor
runner = "runner-a"   # the runner adapter, and through it the model

[agents.wren]
role   = "auditor"
runner = "runner-b"
```

- **A name is a seat, not a session.** Every session started in a seat
  acts under its name, and the log records the name.
- **A name is a pseudonym.** It appears in state and in exports, so it
  passes the confidentiality scan and is never a real person's name.
- **What is behind a name is on the record.** The binding of a name to
  its role, runner and model is logged when the name is first used and
  whenever it changes. Without that, a name would imply a continuity
  that is not there: a comparison over time has to be able to see that
  the model in a seat changed.
- **A retired name is not given to another seat.**

## Primitives

The harness's concepts are types, and illegal transitions are
unrepresentable in them.

- **Phase:** a set of items with an exit review.
- **Item:** goal, checks, dependencies, a claim (agent, and later a
  lease), at width above one a working ref, and, for an item that
  corrects merged work, the item whose work it corrects (which holds
  nothing back, so rework can be counted).
- **Decision:** question, options, a recommendation, class (mechanical
  or substantive), state, rationale, who decided.
- **Evidence:** an artefact attached to an item or decision, stored by
  content hash.
- **Check:** a command and its pass condition.
- **Rule:** standing practice in three layers: personal (in the harness
  repo), project (in the project repo), environment (for example "this
  client forbids X"). Above them sits one ground rule that no layer can
  relax (Confidentiality). A project's constraints (whether agents may
  work on its code, where the code may be hosted, processed or sent,
  how the work must flow, what may be committed) are asked about when
  it is onboarded, before any of its code is read, and the person's
  answer is written into the project's own part of the rules, so every
  seat reads it on every run. The answer informs the seats; it changes
  no setting of the harness by itself.
- **Actor:** who did something: the person, or an agent under its
  configured name (Agent names). Never a real person's name or an
  address.
- **Message:** a typed, targeted note between agents (below).
- **Claim:** a statement the harness holds as true, with its provenance
  (the decision, item and commit it came from), its evidence and its
  falsifier (a check). An item being done, a confirmed decision, a
  statement in a design record, a measured figure: each is a claim.
  A claim is **asserted** (trusted in the moment) until phase review
  makes it **final** with evidence attached and its falsifier passing.
  A final claim is reopened only by its falsifier failing or by a
  decision that supersedes it.

Sketch, as built (`crates/ris-core/src/primitives.rs`,
`crates/ris-core/src/event.rs`):

```rust
enum DecisionClass { Mechanical, Substantive }   // substantive = expensive to reverse
enum DecisionState {
    Open,
    Taken { by: Actor, chosen: usize, at: u64 },
    SentBack { by: Actor, at: u64 },          // the person found it unclear; its raiser writes it again
    Superseded(DecisionId),
}

enum ItemState {
    Ready,
    Claimed { agent: AgentName },             // no lease yet: leases come with the daemon
    Blocked { on: Vec<Blocker> },             // a decision, another item, a person action
    Done { evidence: Vec<EvidenceId> },       // checks passed
    Merged { evidence: Vec<EvidenceId>, commit: CommitHash },
    Superseded { by: ItemId },                // replaced before it started; final
}

enum ClaimState {                             // the type exists; no events yet
    Asserted,
    Final { evidence: Vec<EvidenceId>, at: CommitHash },
    Falsified { by: EvidenceId },
    Superseded(DecisionId),
}

enum Structure {                              // an event's structural part
    PhaseOpened { phase }, PhaseClosed { phase, report: Hash },
    PhaseMerged { phase, first, last },       // a phase merged by a git server, found on the main line
    PhaseReviewed { phase, tip? },            // the person's review, at the phase branch's tip
    ItemAdded { item, phase?, checks, depends_on, reworks? }, // no phase: the backlog; reworks: the merged item it corrects
    ItemClaimed { item, agent },
    ItemScoped { item, phase?, by? },         // an item's phase tag changed: open, later, or none
    ItemBlocked { item, on }, ItemReady { item, by? }, ItemDone { item, evidence },
    ItemMerged { item, commit }, ItemAudited { item, by }, ItemSuperseded { item, by },
    ItemsRetired { items },                   // out of the work for good, with nothing to replace them
    ActionRaised { action, by, blocks, informs }, ActionCheckSet { action },
    ActionDone { action, evidence },
    RunStarted { seat, by?, holding, process?, at_reset? }, // at_reset: started because its limit's reset had come
    RunStopped { seat, status, resets_at?, ended_at?, held_back_until?, unreachable? },
    HoldBegan { seat, until }, HoldEnded { seat }, // a seat began, or ended, holding back near its usage limit
    CheckpointMade { item, seat, commit, left_unmerged, keeps }, // ris kept a limit-stopped seat's unfinished work on a branch
    CheckpointRefused { item, seat },         // no checkpoint was made, with why
    ItemPassedOn { item, seat, resets_at? },  // ris took the item from a limit-stopped seat; an ItemReady follows
    RunUsed { seat, run, usage },             // what a run used, and its tokens given to the items it worked
    SetupFault { seat },                      // a seat's sandbox or permissions lack something
    ConfigChanged { command },                // a command of the person's changed the configuration
    RiskJudged { phase, seat, level },        // an auditor's judgement of one changed file, for the map
    SeatPaused { seat }, SeatResumed { seat }, SeatUp { seat },
    DecisionRaised { decision, class, by, about, options, recommended },
    DecisionTaken { decision, by, chosen },
    DecisionSentBack { decision, by },        // back to its raiser as unclear, with why
    DecisionRewritten { decision, by, options, recommended }, // written again, with its case again
    ItemCarries { item, decisions },          // an item names the decisions it carries out
    FollowUpQueued { decision },              // taken, with nothing in the work carrying it
    FollowUpTaken { decision, by }, FollowUpReturned { decision, by },
    FollowedUp { decision, by, items },       // the items that carry it, or none, with why
    DecisionExplained { decision, by, pros, cons },
    DecisionRead { decision, by, failed, finding? },  // an auditor's reading of it with its case; no point failed is a pass; finding is the message a failed one sent
    DecisionRefused { by, points },           // a substantive decision refused as raised, for how it was written
    CheckStarted { item, check, stage },      // of ris done or of a merge; its CheckRan follows
    CheckRan { item, check, passed, evidence },
    MergeChecked { item, commit },            // a merge passed the commit, before the branch moves
    MergeRebasing { item, commit, onto },     // a merge is about to rebase the seat's commit onto the phase tip
    MessageSent { message, from, to, kind, about },
}
```

Free text (a goal, a question, a rationale) is never in the structural
part: it sits in the event's text part, which enters the chain by salted
hash (Confidentiality), and the fold never reads it. Records point at
the event that carries their text (`at`).

- **Event format 3:** the stored form is the shown form, snake_case
  event names, ids as `I-1`, hashes as hex, actors as
  `{"kind": "agent", "seat": "heron"}`, with a timestamp per event.
  Events are versioned from the first release; older logs are verified
  from their stored bytes and upgraded in place.
- **The report hash:** a phase report's hash is
  `H(previous report hash, log head at close)`, so the reports form a
  chain of their own over the log, and removing text later does not
  change it.

## Architecture

Functional core, imperative shell; hexagonal between components.

```text
 agent ─┐                                   ┌──────────── daemon ─────────────┐
 agent ─┼─ CLI / MCP ── local socket ──────▶│ commands → pure core → events   │
 human ─┘                                   │                 │               │
                                            │            Store trait          │
                                            │        ┌────────┴────────┐      │
                                            │     RocksDB          SQLite     │
                                            └─────────────────────────────────┘
```

- **Core (pure):** a command plus the current typed state gives events
  or a refusal. State is a fold over the event log.
- **Daemon (shell):** the only process that opens the store. It
  serialises commands, which is where atomicity comes from, appends
  events, updates materialised views (items by state, open decisions) in
  the same write, runs lease timers and routes messages. In the first
  slice there is no daemon: the CLI hosts the core and opens the store
  itself, one transaction per command, which SQLite serialises across
  processes. The daemon arrives with leases, timers and the MCP
  adapter. A view the daemon keeps instead of refolding (the reverse
  index of dependents, decisions about each item and replacements is
  the first) records the log head it was built at: when that differs
  from the store's head it is rebuilt from the log, and at phase close
  it is rebuilt and compared, the rebuilt copy winning and any
  difference reported. Until then the index is part of the fold,
  checked against a full scan by a property test, after every fold in
  debug builds, and by `ris verify` and `ris phase close`. Either way every command passes through the core, which is
  where refusals, the confidentiality scan and atomicity live, so the
  agent sees the same commands and the same answers in both.
- **The same split, inside each side.** The core's `apply`
  (`crates/ris-core/src/command.rs`) and its fold
  (`State::apply_event`, `crates/ris-core/src/state.rs`) are each one
  match, and an arm past a trivial length is a function named for the
  command or event it handles. In the CLI, `crates/ris/src/main.rs`
  holds the argument types and the dispatch only; what a command does
  is a function named for it, in a module by area under
  `crates/ris/src/cmd/`. A long function that acts on the outside
  (git, a file, a process) works out what to do in a function with no
  effect, which a test calls directly, and then does it as a short
  sequence of effects. What a command prints, as text and as JSON, is built under
  `crates/ris/src/render/` by functions from loaded state to output
  that read nothing, write nothing and decide nothing about what the
  command does. A test reads this repository's own source as the map
  does and fails when a function there has an effect of its own or
  calls one that has.
- **`Store` trait:** the port that hides the engine. Swapping engines
  changes an adapter, not the core.
- **CLI first.** Every agent tool can run a shell command, and so can
  the person. The project is osiris and its store and configuration
  live in `.osiris/`; only the binary (the CLI, and later the daemon)
  is `ris`, three letters that fall under the fingers on a plain
  keyboard: `ris decide`, `ris claim`,
  `ris done --evidence …`, `ris inbox`, `ris report`, plus
  `why <claim | file | decision>` (provenance and dependants) and
  `verify [claim | all]` (re-run falsifiers against the current tree).
  The CLI is the contract. Agents read its output, so it is short and
  stable: plain text by default, `--json` on request, and a refusal
  says what to do next. The `--json` form has a JSON Schema, generated
  from the types that produce the output and committed
  (`docs/json.schema.json`), so a client validates against it and
  generates its types from it; a command cannot print data that has
  no type, and tests validate every command's real output against the
  committed file.
- **Tamper-evident log (cheap option):** each event carries the hash of
  the one before, so a final fact cannot be rewritten silently. Settled
  facts are then checkable against the log's head hash, as entries are
  against a chain's. An event's free text enters the chain by hash
  rather than directly, so it can be removed (Confidentiality).
- **MCP server:** a thin adapter over the same commands, for clients
  that prefer tools.
- **Agent runners:** one adapter per agent tool. Start an agent on an
  item with a worktree, an environment and the applicable rules; stream
  its output; report done or failed. Vendor independence lives here:
  the runner works out what is the same for every tool (the prompt,
  where a seat may and may never write, starting the program and
  keeping its output), and an adapter, picked by the seat's `runner`
  field, puts it into its tool's terms: the program, the command line
  with permissions and sandbox in the tool's syntax, the rules files
  the tool loads, and how its output is read back. Two adapters are
  built: Claude Code's, and the OpenAI agent CLI's (`runner = "codex"`
  on a seat). The second tool has no list of allowed commands, so its
  seats are held by its sandbox (D-146) and, on top of it, by a hook
  osiris supplies: the tool runs `ris seat hook` before each tool call,
  and the hook refuses a command outside the role's list, the same list
  the first adapter renders. The hook is a guardrail that fails open
  and the sandbox is the boundary;
  `ris up` and `ris status` say so of each; its output is not yet read
  back, and is shown as the tool prints it.
  A seat's binding names its runner, its model and its reasoning level
  (medium where it names none), and whether its tool loads the person's
  own setup for that tool (D-187): by default it does, on every tool,
  so a seat has the settings, plugins, hooks, MCP servers and skills
  the person has already chosen, and a hook or plugin of theirs acts on
  the seat's session. `person_setup = false`, in a binding or in
  `[runner]` for every seat whose binding says nothing, leaves it out
  (D-190 for Claude Code's flags). What osiris sets for a seat holds
  over the person's setup either way; where something there would undo
  it (a `sandbox_mode` in the OpenAI agent CLI's `config.toml` turns the
  seat's permissions profile off), the seat is refused before it starts
  (D-191). `ris logs` names at the top of a run the model it used and
  the plugins and MCP servers it loaded, where the tool's output says.
  What a seat may use is its role's built-in list and what the allow
  lists add: `[runner.allow]` `read` for every seat and `write` for
  every writing seat, a role's list, and a seat's own `allow_read` and
  `allow_write` (`write` refused on a seat that never writes). Nothing
  is built in beyond the role's list (D-185): a seat on the OpenAI agent
  CLI, which reads files with shell commands, is not started by `ris up`
  until a command to read with is listed for it, and is named with the
  command that lists them. The lists are a guardrail; a listed command
  runs with any arguments, and the sandbox is the boundary.
  `ris status` reads how a seat's last run ended and says why it
  stopped: nothing left to claim, work ready for it (a run that
  finished holding nothing while the open phase had items it could
  claim, which it names), finished with an item in hand (one it
  claimed, or one it finished that has not merged), paused by the
  person, a setup fault, or the agent tool's usage limit with the time
  it resets when the tool supplies one. A usage-limit stop leaves the
  claim and worktree with their seat. Where the tool gives the reset
  as a time that names one instant, the stop records it in the log
  (`run_stopped`'s `resets_at`), and the supervisor starts the same
  seat again once that time comes, where `[runner] wait_for_work` is
  on; `ris status` says when. Where it gives none, a manual restart is
  needed, and `ris summary` gives the command to run after the reset.
  A run that ended because its agent tool could not reach its service
  is told apart from an error of another kind: the adapter reads it
  from the run's result (for Claude Code, an error result whose
  `api_error` is `connection_failed`; what the OpenAI CLI prints for
  it has not been seen, so such a run of it is read as an error), and
  the stop records it (`run_stopped`'s `unreachable`). Only the agent
  tool knows where its service is, so the attempt to reach it again is
  a run of the seat: the supervisor starts the seat again a minute
  after the stop, where `[runner] wait_for_work` is on, and after each
  further run in a row that ends the same way waits twice as long, to
  thirty minutes at most. After 25 such runs in a row (ten hours of
  waits) nothing starts it but `ris up`, which gives it its attempts
  anew. The seat keeps its claim and its worktree throughout, and
  `ris status` says when the next start is.
  A run that ends on the limit while its seat has an item in hand of
  which no commit stands to be read (one it claimed, or one it
  finished whose merge was refused; `checkpoint::due`, from the log and
  never from the worktree)
  leaves a checkpoint: the process that ran it (`ris seat start`)
  commits what the seat had committed and its worktree's changed and
  new files to the branch `checkpoint/I-n`, with git and with no
  agent, through an index of its own, so the seat's branch, worktree
  and index stay as they are. The commit carries no `Item:` trailer,
  so no merge takes it, and it passes the scan a merge runs on a
  commit or is not made. With a rebase unfinished or unmerged paths
  in the worktree, no unmerged path is committed: the checkpoint
  holds what the seat's branch held and says so. The log records it
  (`checkpoint_made`, or `checkpoint_refused` with why); the latest
  for an item stands, the item's brief, `ris show` and `ris status`
  name it, and the branch is removed when the item merges.
  A seat's binding may set `hold_back`, a share of each usage window
  its tool reports at which the seat holds back (`crate::hold_back`):
  the commands by which it takes new work are refused, what it holds it
  finishes, a run that stops while it holds back records when the
  windows reset (`run_stopped`'s `held_back_until`), and the supervisor
  starts no seat that holds back until then, and that one at that time.
  The log records each hold once, as it begins and as it ends
  (`hold_began`, `hold_ended`, written with the run's start or stop
  that changes it), and `ris metrics` counts them by seat with their
  length. A seat with an item in hand is still started while it holds
  back, to finish it (`hold_back::finishes`).
  The windows are the tool's, under the tool's own names, and ris
  holds no list of them (`crate::usage_windows`). The process that
  follows a run keeps each seat's latest report, and that one alone,
  in a file under `.osiris/usage/`; the log records none, since a long
  run reports hundreds of times. Claude Code writes its windows in the
  run's output. The OpenAI agent CLI's output gives none, so the same
  process asks that tool's app server (`codex app-server`, JSON-RPC
  over stdio; `crate::usage_ask`), outside the seat's sandbox: as the
  run starts and each time the log has the seat put an item down, on
  the moves of the log and by no timer. A command by which such a seat
  takes new work waits, within a bound, for the asking that follows
  the item it put down. Where the tool gives no report, the one before
  is removed, nothing holds the seat back, and `ris status` gives the
  tool's words.
  Where `[runner] pass_on_after` gives a length (`30m`, `2h`; off
  unless set), and the limit resets further off than it or at a time
  not known, the same process then passes the item on
  (`crate::pass_on`): it records `item_passed_on`, with the files the
  checkpoint changes and the last of the seat's own words, and the
  item returns to ready for any seat of its role to claim, its brief
  naming the checkpoint and giving that note with the item's check
  runs. The seat that claims it takes the checkpoint's work into its
  worktree with `ris checkpoint take I-n`, a squash, and the log
  records it (`checkpoint_taken`): git keeps no trace of a squash, and
  two trees cannot tell work taken in and then changed from work
  written apart, so the log is what says a worktree holds a
  checkpoint's work (`checkpoint::held`: ris made the checkpoint of
  that worktree, or the seat took it in, and the item was not passed
  on from the seat since). A checkpoint made of a worktree that holds
  the standing one has that work in its tree and one parent. One made
  of a worktree that does not, while the standing one is not in its
  branch's history, keeps that one as its second parent and records it
  (`checkpoint_made`'s `keeps`), and the command takes the kept one in
  after the standing one. The seat's worktree is put back on the phase branch, and a
  handoff tells it so at its next start. Only where nothing is lost:
  every item the seat holds is claimed and its checkpoint at this stop
  holds the whole worktree, and phase branches are on.
- **The supervisor:** one process for a project, `ris supervise`, is
  the only thing that starts a seat's run (D-238). `ris up` writes to
  the log which seats the person brought up (`seat_up`) and starts the
  supervisor where none is alive. `ris down` pauses seats, and its
  `seat_paused` events say how far each goes: at its next claim, at its
  commit (`--at-commit`, its hand-over's merge waiting until `ris up`), or at
  once (`--now`), in which case the seat's run and any checks or merge
  of its end themselves: each follows the log from its start and kills
  its own process group when it sees the stop (`process::end_on_stop`),
  so that no process is ever signalled by a number read from the log or
  a file a seat may write (D-285, amended 2026-12-19). `ris up --finish` writes
  `seat_up` with `finish`: the seat is started to finish what it holds,
  takes nothing new, and is paused again once its run stops.
  The supervisor is not an agent and nothing is sent to it: it reads
  the events every command already writes, woken by a write as any
  process that waits for the log is, and applies fixed rules
  (`supervise::plan`), a function with no effect from the log, and what
  the operating system says of the processes holding the seats' runs,
  to what to do. Each rule has a name and is tested by itself:
  *gone run* records the stop of a run whose process is gone, looked
  for again every few seconds while a run is in the log, since a
  process's end writes nothing; *brought up* starts a seat the person
  brought up, until its run starts or its start fails, which is
  recorded as a setup fault; *new work* starts again a seat whose run
  finished normally once the role's queue, which for a writing seat
  begins with the items it has in hand, holds something that was not
  in it when the run ended (work the seat stopped beside and could not
  take, an item in hand among it, is no reason), while the phase it
  stopped in is open and `[runner] wait_for_work` is on; and, under the
  same conditions, *hand* starts again a seat whose items at its stop
  wait for something that has come since (a finished item's merge
  refused, the decision or the item one set aside waits on taken or
  merged, a message about one or to the seat), or that stopped with an
  item in hand its run did not start with, once (`crate::hand`).
  *Limit reset* starts again a seat whose latest stop records when its
  usage limit, or the windows that held it back, reset, once that time
  has come; and *reach* starts again, after a wait that lengthens, a
  seat whose latest stop records that its tool could not reach its
  service. Both hold where `[runner] wait_for_work` is on, the phase
  open now was open at that stop, and no pause or failed start of the
  seat is recorded since; until the time comes the supervisor looks
  again at it, and at least once a minute, and does not end. A start
  by *limit reset* is recorded on the run (`run_started`'s
  `at_reset`), so that `ris metrics` counts the starts at a usage
  limit's reset from the log. *Gone merge* records that a merge whose process
  is gone left the line of merges, so that those behind it are made;
  and *check failed* starts an auditor where a check that runs after
  merges failed on the phase's work. A seat that holds back near its
  usage limit is started by any rule while it has an item in hand, and
  by none until its hold ends where it has nothing. No rule starts
  a paused or running seat, and a pause ends a seat's wait and takes
  back its bringing up, so that once resumed it is started again by
  `ris up` and not by the resume. A start that fails before its run is
  recorded as a setup fault, which likewise takes back the seat's
  bringing up and ends its wait, and keeps an auditor from being started
  for a failed check, until `ris up`. `ris status` says such a seat is waiting
  and for what. A start is a `ris seat start`, one run in a process of
  its own that holds the run's lock, records the run's start and stop
  and outlives the supervisor. The supervisor keeps nothing the log does
  not hold: killed and started again, it records the stop of a run that
  ended while none lived and starts what fell due. It ends when it has
  no action to take, no seat is due, the merge queue is empty and no
  after-merge checks are running. A seat is due while the log records
  it as running, it is idle after being brought up, it is waiting for
  work, or ris is still running its work. After `ris done`, ris runs
  the item's checks and merge without an agent, so this work can keep
  the supervisor up after the seat's session ends. The last merge can
  make an after-merge check due and put the phase reviews in the
  auditor's queue. Each process that does the work with nobody at the
  machine (a seat's run, the worker of an item handed over, a run of
  the after-merge checks) holds the system's guard against idle sleep
  for as long as it lives (`awake`): a port with one adapter for each
  system, `caffeinate` on macOS, started with the process's id and
  ending after it, so nothing stops or records it. `[runner]
  keep_awake = false` turns it off, and `ris up` says where the machine
  is not kept awake. A sleep begun for another cause, a closed lid
  among them, is outside it. When the
  supervisor meets an event of a kind it does not know, it hands itself
  over to the installed ris (`newer`), which carries on from the log. `ris
  status` and `ris summary` say whether it is alive, and where it is not
  while a seat is due to run, that nothing will be started and that
  `ris up` brings it back. It is not the daemon below: it decides when
  seats start and does not own the store; each command still opens the
  store itself. A process waits for the log through one port
  (`log_wait`), which blocks until the log's head has moved past a
  given point or a deadline passes.
- **Rules, rendered per tool:** one source, rendered into whatever each
  agent tool reads (`CLAUDE.md`, `AGENTS.md`, and so on).
- **Human interface:** the CLI's `inbox` and `report` first, or a local
  web page served by the CLI. A native app comes later, only if the
  terminal is the bottleneck: the person works across machines, and a
  native app would tie the interface to one platform. Whatever draws,
  the document is the contract and the picture only a renderer of it:
  `ris map` gives the phase's change set as a graph document (the
  source files, the lines the phase changed in each and their diffs,
  how the code connects (Rust's modules and paths, TypeScript's
  relative imports, Go's imports of the repository's own packages,
  Clojure's required namespaces), which files touch the outside, and a risk
  level for each changed file: one computed from those signals, and an
  auditor's judgement beside it where one is recorded, with the order
  to read the files in), and `ris map --html`
  writes one self-contained page that embeds that document and draws
  nothing else, so a later interface draws the same map from the same
  JSON. Given a git range instead of a phase (`ris map A..B`), it maps
  the change between two commits of any repository, a project or not.
  The person's `ris map` at a terminal writes that page inside
  `.osiris` and opens it: in a native window of its own where `ris` is
  built with its `window` feature, in the browser where not. The window
  holds the system's web view (wry with tao, in the crate `ris-window`,
  which the command line builds without) and is held by `ris` run again
  as a process of its own, which serves the page to it under a scheme
  of its own, with no port and no server, and stays until the window is
  closed, so `ris map` returns as soon as the page is shown. That page
  is for a map that is fixed: a git range's, or an earlier phase's. The
  open phase's map changes, so where `ris` has a window `ris map` shows
  it in the window on the work (`ris ui`, below), on its Map view,
  which keeps it current. A seat's
  never opens anything,
  and `ris map --list` prints the files ranked with their reasons. The
  page has three views of the one document: the ranked list, which it
  opens on; the graph of files; and one changed function laid out as
  execution flows, its callers, its callees and the effects reached.
  Inside Rust, TypeScript, Go and Clojure files the map reads functions
  and calls from a syntax tree (tree-sitter, one grammar per language):
  the lines that touch a database, the filesystem, the network or a
  process, by a list of names per language that a project extends; the
  functions the phase changed, each with a level of its own; and calls
  resolved across the repository, so a changed function one call from
  an effect (it triggers one, or feeds one) is marked. A call is
  resolved only where the text says which function it means: by its
  path, by its own file, or for a method by the type written for the
  value it is called on; a method on any other value is left
  unresolved, since its name alone means every method so named. A
  function most of the repository calls or is called by is said once
  for a file and adds nothing to a function's level. The list gives
  the direct marks first and the one-step marks as a count. A file of
  another language stays at file level. Separately from that reading,
  the code the page draws (a diff's lines, a function's lines) is
  coloured by its syntax: the colours are worked out when the map is
  built, from the whole file on each side of the diff, by a highlighter
  with definitions for many more languages (syntect, with the
  definitions two-face adds), and travel in the document, so the page
  stays self-contained.
  The progress of the work is a second document and a second page of
  the same kind: one function builds, from the log and the seats'
  runs, the open phase and its state, its items, each seat, the
  decisions waiting, failed checks and the latest events, with the
  types `ris summary --json` uses; `ris ui`, the person's, opens its
  page in a window and keeps it current. A page that changes asks for
  what is new: the window serves, beside the page and under the same
  scheme, the document as it is at each request, and the page fetches
  it on a timer, so still no port is opened. The window's process keeps
  that document current on a thread that only reads the store, woken
  when the log moves and at least on a slow timer behind that: every
  wait in ris for another process's write goes through one port
  (`crates/ris/src/wake.rs`), with the operating system's file notice
  behind it through the notify crate (D-212; kqueue on macOS, since an
  FSEvents stream cannot start inside a seat's sandbox). A process that
  appends to the log puts a small file in place in the store's
  directory, and waits follow that directory, never the store's own
  files, whose descriptors SQLite's locks depend on (D-227). The
  page has a second view, the map of the open phase, drawn by the map
  page's own script from a document of its own, served at its own path
  and built again only when a merge moves the phase's branch or a risk
  judgement is recorded; a third, the items outside the open phase
  with the command that brings each in, built from the log alone by the
  summary's own tree; a fourth, the decisions waiting for the person
  and every decision taken, each with its case, built from the log
  alone by the code `ris eli5` prints one with; and a fifth, what each phase's work cost and how it
  went, by phase and by item, built from the log alone by the code
  `ris metrics` prints with. Beside the map is a sixth, the person's
  latest leap in the open phase (`ris leap`), one place at a time with
  its code drawn by the map's own rows: read back from the log and the
  repository at the commit the leap was drawn at, and again only when a
  leap is drawn, a phase opens or closes, a risk judgement is recorded
  or a spot check draws places. The person answers the place shown
  there, with a line of what is wrong or that nothing is, and the
  window's process records it by the functions of `ris leap --answer`
  and `ris leap --nothing-wrong`. A decision waiting is taken in the
  Decisions view the same way, by one of its options or an answer
  outside them, with a reason, by the function of `ris decide`. These
  are the whole of what a page can change (D-219): a fixed set of acts
  (`crates/ris/src/act.rs`), each a command of `ris` done by the
  command's own function and answered with what the command says or
  its refusal. A page asks for one by a request to the window's own
  process, under the scheme it reads its documents from, so no port is
  opened for it; the request says what is asked and never who asks,
  since the process acts as the actor of the command that opened the
  window, which is the person or the window is refused. So that no
  text from the log runs as code in a page that can act, the page is
  served with a content security policy that runs only the script
  elements carrying a nonce drawn from the operating system's random
  source for each showing (D-371), and a test reads every page's
  source and fails on anything that makes code or markup of text. No
  test opens a window, so what is tested is that the policy is sent
  and what it says; that the system's web view keeps to it is not. The
  window of `ris map`, which serves no act, has no such policy.
  `ris ui` starts the window as a process of its
  own and gives the prompt back; the window stays until it is closed,
  across `ris up` and `ris down` and from one phase to the next, since
  what it shows is followed from the store. The window's process takes
  the project's lock on `.osiris/ui.lock` and writes its process ID
  there. While it holds the lock, a second `ris ui` says a window is
  open. The operating system releases the lock when the process ends.
  A failure to take the lock due to an I/O error is reported as such.
- **Language:** Rust for the core, daemon and CLI.

## Runtime and environments

Guaranteed on every machine: git and Docker. Laptops may be locked down;
the CLI on a dev machine is usually unrestricted.

- **Native first.** The first slice runs the core inside the CLI as one
  native Rust binary on the dev machine, with agents in their usual
  tools. Containers come in when isolation or cross-machine portability
  is needed, not before.
- **Then Docker as the runtime for agents.** The daemon and each agent
  run in containers, with the agent CLIs installed in the image. Setting
  up is `git pull` plus `docker compose up`; nothing installs on the
  host beyond what Docker allows. An agent's sandbox is its container,
  not a vendor's built-in one, and switching agent tools means switching
  an image. Costs to handle at that point:
  - a project whose checks need Docker needs Docker inside the agent's
    container: mounting the host socket is easy but gives the container
    root-equivalent access to the host, which defeats the isolation; a
    Docker-in-Docker sidecar keeps it, at more weight;
  - credentials (the model API key, git push rights) are injected per
    container;
  - repos bind-mounted into containers on macOS are slower than native
    file access;
  - interactive approvals are awkward from inside a container.
- **Project manifest:** how to build, how to test, the checks, and what
  the environment needs (Docker, ports, services). For a new project the
  setup agent reads it and provisions a disposable environment per
  agent where the full checks run. If an agent cannot run the real
  checks, setup says so before work starts.
- **Preflight and setup faults.** Until there is a manifest, the same
  promise is kept from the configuration: before any seat starts,
  `ris up` checks that the writing seats could run the project's checks
  (each check's program is on the path, and the build tools it names
  may write their caches and reach their registries), names what is
  missing with the configuration line that allows it, and starts
  nothing until it is fixed. It reads the configuration and does not
  run the build. A seat that still meets a missing permission while it
  works reports a setup fault, which is the person's to fix in the
  configuration and is never a decision.
- **Per-agent environments** are separate compose projects with their own
  name and network, so agents run full suites in parallel without
  fighting over ports.
- **Network:** the containers need to pull images and reach the model
  provider's API. This is the one dependency to confirm per client.

## Storage

### Alternatives considered

- **Bare filesystem** (one file per item, claims by atomic `mv` or
  `mkdir`). No dependencies, readable and diffable, and it suits agents'
  native tools. Against: no transactions across files, no leases, the
  ready queue is a hand-written scan, and atomic claims depend on agents
  following a convention rather than on enforcement. A good fallback,
  not the design.
- **beads** (a graph issue tracker for agents, MIT, Go, on Dolt). It has
  atomic claims, a ready queue, dependencies, messages and integrations
  for several agent tools. Against: embedded mode is single-writer, so
  parallel agents need `dolt sql-server`; there is no decision, evidence
  or phase primitive; the source of truth is a database rather than
  readable files; and it is young and changes quickly. Dolt's
  distinctive feature, branching and merging data edited offline on
  many machines, is for many writers without a coordinator, which this
  design does not have.
- **A Raft ledger as the substrate.** It would give signed per-agent
  attribution and a total order. Against: replication protects against
  hardware failure, which buys nothing on one machine; a ledger that
  holds one slot per submitter per block, with last write wins, loses
  concurrent claims through one node; sealing latency (minutes in a
  typical configuration) is far too slow for claims; and there is no
  state machine to query. Possible later as a soak test of a ledger,
  not as the store.
- **RocksDB** behind the daemon. The single-process lock does not matter
  when the daemon is the only writer. The log is a column family keyed
  by sequence number, with views in other column families updated in
  the same `WriteBatch`. Against: queries are hand-written code over
  views, and there is no built-in text search.
- **SQLite (WAL mode)** behind the daemon. The same role, plus ad-hoc
  SQL and built-in full-text search (FTS5), which the context features
  below want.

### Decision

The event log is the source of truth, behind the `Store` trait, opened
only by whichever shell hosts the core. Speed does not choose the
engine: five agents at their busiest produce a few events per second,
and either engine has orders of magnitude to spare. The first slice
uses SQLite: it needs no install, the `sqlite3` tool on a dev machine
can inspect the store, and FTS5 is there when search arrives. RocksDB
remains a possible second adapter, judged by the bench of the append
path if SQLite ever falls short.

### Sync across machines

A supported configuration, off by default; with it off, the store's
directory is ignored by git. The design assumes it may be on: state is
always written as if it will be committed (Confidentiality), so turning
export on later exposes nothing in the history that the ground rule
would have kept out.

With it on, what is exported is the event log, at phase close, as
append-only JSONL, one file per phase. That gives diffable history,
lets another machine pull and replay, and is the same whatever engine
sits behind the `Store` trait. A closed phase's file never changes, so
git has nothing to merge inside one. A dump of the database is not
exported: git cannot usefully diff or merge a binary one, and a dump of
either kind carries the materialised views, which are derivable, and
ties the history to one engine. Evidence blobs are not exported either
(Confidentiality): the other machine gets their hashes, and confirms a
claim by re-running its falsifier.

Exported state lives in the project's own repository, and is
self-contained to it: an export may go only where the project's code
may go, and the project's repository meets that with nothing new to
create or secure. A project may still leave the exported files out of
git with its ignore file even where export is configured, which keeps a
client's history free of them.

- **Nothing is exported before the phase closes.** Phase close is the
  person's review, and the export passes the confidentiality scan
  first; the report shows the scan's result.
- **One writer at a time.** Another machine pulls, replays and
  continues from the head. Two machines extending the same head make a
  fork; the hash chain shows it, and the import is refused rather than
  merged. How a fork is resolved is open.

### Evidence

Large blobs (test logs, benchmark output, diffs) live on disk,
addressed by content hash; the store holds only the hashes. A check's
evidence opens with the check's name, its command, its exit status and
how long it ran (`took: 184.3s`), and then holds what it printed, so a
slow check is read from one line.

## Coordination and context

The model reasons only over what is in its context, so the harness
spends its effort on loading less, and only what is relevant.

- **Coordinate through state first.** Claims, blockers, dependencies and
  decisions are visible to every agent without anyone sending anything.
  An agent finds an item is taken because its claim fails.
- **Targeted, typed messages second.** When an item changes something
  another depends on, the daemon notifies only the agents on dependent
  items, using the dependency graph. Messages are short: a handoff, "the
  interface you use changed (here is the diff)", a question to an item's
  owner. No broadcasts and no free chat. Agents read their inbox at
  natural points (before starting an item, after a check runs), not
  mid-task. The inbox shows what is current, newest first: messages
  about an item not yet merged, retired or superseded, and those sent
  since the open phase opened; the rest are counted, and `--all` shows
  them. An item's brief, as `ris claim` and `ris show` print it, lists
  the messages about the item that the reader did not send, so a
  handoff is read where the work starts.
- **Answers instead of raw material.** `ris ready` returns a few lines;
  the agent never loads a status document to work out what is next.
- **Decisions are memoized reasoning.** A recorded decision with its
  rationale is not re-derived or re-argued. When an item is claimed, the
  daemon attaches only the decisions that touch it.
- **A brief at claim time:** goal, checks, relevant decisions, files
  involved, applicable rules, assembled by the daemon within a fixed
  size.
- **Finality bounds the working set.** What an agent carries is what is
  in motion: open items, open decisions, claims still asserted this
  phase. Final claims leave the working set and are held as one line
  and an id, loaded in full through `why` on demand; a superseded chain
  loads only its head. The brief selects the final claims that touch
  the item's files, contracts or dependencies. Selection can miss a
  constraint, and the falsifiers are the safety net: a violated final
  claim fails a check rather than passing silently, so checks stand in
  for loading every settled fact as a precaution. Finality does not
  shrink reading the code itself; cached summaries do that.
- **Summaries cached by content hash.** A cheaper model summarises a
  module or document once, keyed by the hash of its content at a commit;
  every agent reuses it until the hash changes. Each summary cites its
  sources (file and line, commit) so an agent can go to the original.
- **Search instead of preloading,** over decisions, rules, design records
  and summaries. Full-text search first; embeddings only if it falls
  short.
- **Tool results cached** by (command, tree hash), so a check result or
  a call graph at a commit is reused rather than recomputed.
- **Prompt order for provider-side caching:** rules first, then the
  project brief, then the item brief, so the unchanging prefix is
  cached. This cuts cost and latency, not context size.

## Confidentiality

Harness state is written by agents, may be exported and committed, and
is append-only. Something written into it is hard to take back, and
once pushed it cannot be taken back at all. So one rule ships with the
harness, sits above the three rule layers, and cannot be relaxed by any
of them:

**Ground rule: nothing secret, and nothing that identifies a person or
a machine, goes into harness state or into a commit.**

It covers:

- **secrets:** credentials, tokens, keys and connection strings, in any
  field and in any evidence;
- **personal data:** the names, addresses and account handles of real
  people;
- **machine identifiers:** hostnames, usernames and absolute paths (a
  home directory carries a username). Paths in state are relative to
  the repository root;
- **whatever a layer adds:** a project or environment layer can extend
  the list (a client's name, a codename). Layers add to it and never
  remove from it.

What follows for the design:

- **Actors are roles and pseudonyms.** Who decided is "the person" or
  an agent's configured name (Agent names). A commit's author fields
  belong to whoever configured git on that machine, and the harness
  does not set them.
- **State travels no further than the code it describes.** Each project
  has its own store in its own directory, and an export goes only where
  that project's code may go. The harness's own repository holds no
  other project's state.
- **Evidence blobs are never exported.** Test logs and command output
  are the likeliest carrier: environment dumps, absolute paths, a token
  echoed by a failing command. They stay on the local disk, and an
  export carries their hashes only.
- **Enforced in the command path, not left to the agent.** The rule is
  rendered first into every agent's rules, but an instruction lowers
  the rate of leaks and cannot guarantee none; a convention agents are
  trusted to follow is the weakness the bare-filesystem store was
  rejected for. Every command goes through the core, whichever shell
  hosts it, so every free-text field (a rationale, a question, a
  claim's statement, a message) passes one point. There it is scanned for secret patterns and against a local
  denylist: the person's name and addresses, client names, the home
  directory. A hit is a typed refusal that names the field and does not
  echo the match. The denylist is itself sensitive: it is local
  configuration and is never exported.
- **Scanned again at the two exits:** the export of state, and each
  item's diff and commit message, by a check that is on by default in
  every project. The first version scans with patterns built into the
  harness and the denylist; an off-the-shelf secret scanner can be
  added to the diff check later.
- **The auditor reads for what patterns miss,** where an audit is
  running.
- **Free text is removable without breaking the log.** Scanning is
  best effort: text that identifies someone without matching a pattern
  will get through sooner or later. So each event has two parts. The
  structural part (ids, states, the option chosen) enters the hash
  chain directly. The free text (a rationale, a question, a statement,
  a message) enters it by salted hash, as evidence enters by hash:

  ```text
  text_hash(n) = H(salt(n), text(n))
  h(n)         = H(h(n-1), structure(n), text_hash(n))
  ```

  Deleting an event's text and its salt leaves the chain verifiable,
  and the salt stops a short text being recovered from its hash by
  guessing. Three things follow:

  - the fold reads only the structural part, so state never depends on
    text that might be removed;
  - a phase report's hash is taken over the log's head at close, not
    over the rendered report, so removing text does not break the chain
    of reports;
  - the split is the scan's own: the fields classed as free text are
    the fields scanned.

  An event that is wrong is superseded, never removed. Only toxic text
  needs removing, so no event is ever cut out of the log with the rest
  re-applied. The format is in from the first version, because adding
  it later means rehashing the log. The `redact` command (the person's
  only, and leaving its own event, so that text missing without one is
  detectable) and the rebuild of views and the search index after it
  are built when first needed. Removal repairs the store and later
  exports, not history already pushed: that is treated as disclosed,
  and a secret is rotated.

## Risks

- **Unattended agents with full environments.** Disposable environments,
  scoped credentials, no production secrets.
- **A secret or a personal detail written into state or a commit.** The
  ground rule, enforced in the command path and at both exits; evidence kept
  local; free text removable from the log without breaking its chain
  (see Confidentiality).
- **Errors accumulate between reviews.** Checks run on every item.
  Seats queue substantive decisions for phase review. When an auditor
  finds a fault in merged work, builders fix it in a later item.
- **Provisional work built on a decision later overturned.** The report
  shows which items depend on which decisions, so overturning one shows
  its blast radius.
- **Merge conflicts between parallel agents.** Decomposition quality
  matters: items carry file-ownership hints, and a merge that
  conflicts is refused and returns to its author.
- **Merges queue behind slow checks.** Merging is serialised and runs
  the full checks, so its rate is bounded by the suite's run time. The
  time items spend waiting to merge is recorded per phase; if it grows,
  merges are batched.
- **Event format changes over time.** Versioned events with an upgrade
  step, from the first release.
- **The daemon is a single point of failure** for coordination. Fine on
  one machine; it is one container.
- **Building and maintaining the harness** replaces ready-made
  integrations. Keep the core small, and build the harness with itself
  from the second week.
- **Runner adapters need upkeep** as agent tools change.

## First slice

The aim is something minimal in the dev flow as soon as possible, then
to dogfood it from there.

1. The primitives as types, the pure core, and the event log behind the
   `Store` trait with one engine. Events have the two-part format from
   the start (Confidentiality); the `redact` command waits.
2. The CLI, native, hosting the core with no daemon yet: `phase open`
   and `phase close`, `item add`, `claim`, `decision raise` and
   `decide`, `done`, `merge`, `inbox`, `report`. The confidentiality
   scan is in from the first version. Check-ins are on demand, and no
   timer is built (Check-ins on demand).
3. Use it at once to build the rest of the harness, as a pair: a lead
   and an auditor.
4. Then drive the next phases of an existing project with it: import
   that project's backlog and standing decisions as items and
   decisions, and work from the harness rather than from status
   documents. The import doubles as the first measurement of the
   context savings (see Falsifiers).
5. One runner adapter, and one project manifest with an environment
   where the full checks run, once parallel agents are in use.
6. Later, point it at a second codebase with different assumptions to
   test portability.

**Not yet: coordinating with other committers.** One harness
coordinates the agents inside it. Anyone else writing to the same
repository (a harness on another machine, an agent outside the harness,
a person) works on a branch of their own and meets the others at the
main line, as with any shared repository. When the main line has moved
during a phase, the closing merge runs as an item's merge does: the full
checks run on the merged result before it goes in. Passing messages
between harnesses, so that their agents coordinate, is not designed.

**Not yet: project namespacing.** When a second project arrives, it gets
its own store in its own directory, so namespacing needs no project
field in the events. If it ever does, events are versioned.

## Falsifiers

Each claim above, and the test that would show it false:

- **Governance cost near constant (principle 1, the cost model):**
  across phases, the human's time per phase (check-in minutes,
  decisions answered) against the number of items and agents in the
  phase. If it grows roughly in proportion, decisions are not being
  amortised. The report's size against the phase's work should grow
  sublinearly, and the queued substantive decisions should never exceed
  the budget.
- **Centaur (principle 2):** every human action in a phase is logged and
  classified as design/decision or mechanical. The mechanical count per
  phase should be zero; each one found is an item to automate. The
  person's steps are counted from the log by kind
  (`crates/ris/src/steps.rs`): the process and decisions, which the
  working model asks of the person, and corrections to the plan and
  unsticking, the mechanical count, one step a command. Pausing seats
  that stay paused across a phase's close, and resuming them after it,
  is how a phase closes and is not counted.
- **Finality (principle 3):** every final claim has a falsifier, and
  `verify all` on the current tree either passes or names the claims it
  falsified. A final claim with no runnable falsifier is refused at
  review. Editing a final claim in place is impossible through the core
  (a test of the transition table), and, with the hash-chained log,
  detectable outside it.

- **Atomic claims:** N agents claim one item concurrently; exactly one
  succeeds, and the rest get a typed refusal.
- **Illegal transitions are unrepresentable:** a table-driven test over
  the core, covering every state and command, including the refusals.
- **State is a fold of the log:** replaying the log from empty gives the
  same views as the live daemon.
- **Storage headroom:** a bench of the append path on each engine shows
  at least 100 times the peak event rate of five agents.
- **Leases:** an agent killed mid-item has its claim expire and the item
  return to ready.
- **Context savings:** tokens for a claim-time brief against tokens for
  the raw material it replaces, measured on a real project.
- **The working set stays bounded:** brief size in tokens, plotted
  against the number of final claims as a project's history grows,
  stays roughly flat. Growth in proportion to history means relevance
  selection is loading the past rather than the present.
- **The safety net holds:** a seeded change that violates a final claim
  left out of the agent's brief is caught by that claim's falsifier at
  the item's checks.
- **Portability:** a fresh machine with only git and Docker reaches a
  first claimed item from `git pull` and setup alone.
- **Vendor independence:** the same phase runs with two different agent
  runners.
- **Decision rule:** across a phase, the count of mechanical decisions
  the person reclassified at review; if it is high, the rule's wording
  is wrong.
- **Phase length:** a project's phases are too long if, over a run of
  them, the budget fills or agents run out of unblocked work well before
  the review, and too short if reviews arrive with little to decide.
- **Audit earns its place:** the share of findings upheld, by the author
  or by the person, out of findings raised; and a seeded defect (a
  weakened check, a contract change logged as mechanical) is found by
  the auditor. A low upheld share, or seeded defects passing, means the
  audit is noise. An agent auditing its own item is refused (the
  transition table).
- **Confidentiality:** canaries (a fake token, a denylisted name, an
  absolute path) are planted where an agent will meet them during an
  item: in a file, in a command's output, in the environment. After the
  phase none appears in the event log, in an export or in a diff, and
  each attempted write shows as a refusal. A test over the event types
  shows that no free-text field reaches the log without passing the
  scan.
- **The fold ignores text:** folding the log with every text part
  removed gives the same structural state as folding it whole.
- **Removed text leaves the chain intact:** with one event's text and
  salt deleted, the chain verifies, and verification names that event
  as missing its text.
- **Commits map to items:** every commit on a phase's branch names
  exactly one item, and every done item has at least one commit there.
- **Later merges cannot undo earlier ones:** a seeded item that
  reverts an earlier item's behaviour is refused at merge, by the
  earlier item's check. Two merges submitted at once merge in one
  order, and the second is checked against a tree that contains the
  first.
- **The closing merge is clean:** a phase's branch merges into the main
  line without conflict when nothing else has written to it during the
  phase.
- **Export round trip:** a second machine that pulls an export and
  replays it reaches the same state and the same head hash. A log that
  does not extend the local head is refused.
- **Agent names are durable:** two sessions in one seat appear under
  one name in the log, and a change of the runner or model behind a
  name appears as an event.

## Open questions

- Exported state: how a fork between two machines is resolved.
