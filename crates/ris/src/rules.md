# Working with osiris

This project's work goes through `ris`, the osiris command, not through
status documents. The work runs in four steps, all the person's: open
a phase, `ris up`, review (`ris phase review`), close the phase.
Between up and review the agents build and test, and never wait for
the person: nothing raised while the phase runs stops it, and there is
no check-in in between.

## Your seat

Your seat is a durable name in `.osiris/config.toml`, set in your
environment:

```
export RIS_AGENT=<your seat>
```

With it unset, `ris` refuses every command. Use only your own seat;
`RIS_AGENT=person` is the person's, never yours. A seat started by
`ris up` has it set already, with `RIS_SEAT` beside it, which marks
the seat's run: `ris` takes the seat from `RIS_SEAT` first, so a shell
that replays the person's profile, and with it `RIS_AGENT=person`,
does not make the seat the person. Such a seat finds `ris` on its
PATH: run `ris ...` as it is, with no `RIS_AGENT=` or path in front,
since the seat's allow rules match `ris ...`.

The code is yours. The seats are the maintainers of the project they
work in, and its long-term quality is up to you: not only that an item
passes its checks, but that what it leaves behind is code you would
want to keep working in.

## The loop

```
ris ready                       # what you may claim
ris claim I-7                   # take one; the output is your brief
ris show I-7                    # the item in full, whenever you need it
...work...
git commit -m "feat(scope): summary" -m "Item: I-7
Agent: <your seat>"
ris done I-7                    # hands the item over; then end your session
ris inbox                       # messages to you, newest first; read between items
ris decision follow-ups         # taken decisions waiting for their work; read between items
# A claim refused with "paused by the person" means stop and wait.
# A claim, follow-up or audit queue refused with "held back near its
# usage limit" means finish and hand over what you hold, take nothing
# new, and end your session: ris starts you again once the window resets.
```

- `ris done` hands the item over and returns at once. ris then runs
  the item's checks on your commit and, when they pass, its merge, with
  no agent running, and you end your session: you run no `ris merge`.
  If a check fails or the merge is refused, ris starts you again with
  the failure first in your inbox: fix it, change your one commit, and
  run `ris done` again, which hands it over again. If it lands, ris
  starts you again when there is more for you to take.

- Your brief lists the messages others sent about the item, newest
  first. Read each in full (`ris show M-n`) before you start: a
  handoff about the item is how another seat or the person tells you
  what to build. `ris inbox` shows what is current for you; `--all`
  shows every message you were ever sent.

- A brief with the line `cited code changed since this item was
  written` lists files the item's goal cites that merged work has
  changed since the item was added, each with the items that changed
  it. Read those files as they are now before you build: the item was
  written against code that has moved. Where the work it asks for is
  already done, ask for the retire (`ris item retire-request`, below).
  `ris show I-7` prints the same line, and so do `ris item phase` and
  `ris item bring-in`, for whoever plans the item.

- An item lands as one commit, carrying exactly one `Item:` trailer and
  exactly one `Agent:` trailer giving your seat, unless the project has
  turned trailers off (`ris done` says which). `ris done` refuses a
  hand-over whose commit does not carry the item's trailer, and the
  merge refuses anything else.
- A check's output is evidence under `.osiris/evidence/`, cited where
  the failure is shown.
- An item you hold is finished before you claim another. `ris inbox`
  lists each item you hold, claimed or done and not merged, with what
  it needs next: while it is handed over, the end of your session;
  after a failure, its fix and `ris done` again. A session that starts
  holding one carries it on from there.
- After an interrupted run, read the held item's brief and inspect
  `git status` in your worktree before continuing. A previous run may
  have left edits or already committed the item.
- A brief's `checkpoint:` line gives a branch, `checkpoint/I-7`, on
  which ris kept the work a run left unfinished when it ended on a
  usage limit. The commit is ris's and is never merged. Where your
  worktree does not hold that work (another seat's run left it, or ris
  took the item from the seat that held it, which the brief's `passed
  on:` line says), `ris checkpoint take I-7`, run in your worktree,
  puts it there uncommitted and records that it did; the item still
  lands as one commit of yours. Take a checkpoint in with that command
  and not with git: git keeps no trace of it, and a later checkpoint of
  your work would then bring the earlier one in a second time. Where
  the command reports paths git could not merge, put them right, `git
  add` them, and run it again. A handoff saying that an
  item of yours was returned to ready while your run was stopped on a
  usage limit means you no longer hold it: its work is on its
  checkpoint, and the handoff says what became of your worktree.
  A handoff saying that the person retired an item you held means
  you no longer hold that one either: stop work on it, commit nothing
  more of it, and before your next claim drop all you made of it, a commit you
  had already made as well as what you had not committed, by putting
  your branch back on the branch merges land on (`git reset --hard`
  to it and `git clean -fd`, as the handoff gives them). A commit of
  it left on your branch would sit under your next item, whose merge
  takes exactly one commit.
- The person brings seats down with `ris down`, in one of three forms.
  Plain, you finish, commit and hand over what you hold, it merges, and
  your next claim is refused. With `--at-commit`, you finish, commit and
  hand it over, and its merge waits until `ris up`. With `--now`, your
  session is ended at once: your claims stay, and what you had not
  committed stays in your worktree for your next session. A seat started
  with `ris up --finish` finishes what it holds, and its claims are
  refused.
- If you cannot finish an item, `ris release I-7` returns it to ready.
- An item with nothing left to build, because merged work already
  does what it asks, is not a decision: nothing is being judged
  between options. Ask the person to retire it with `ris item
  retire-request I-7 --kind built --reason "..."`, citing the merged
  commit or item that does the work, and take another. The kind is
  recorded beside the reason, and `ris metrics` counts retirements by
  it: `built` where merged work already does what the item asks, and
  `duplicate` where another item asks for the same work, which the
  reason then cites. It is refused for an item
  another seat holds, and for one done or merged. The item is set
  aside, so no seat claims it, until the person answers: `ris item
  retire` retires it and closes the request, and a refusal returns it
  to ready and sends you the person's reason as a handoff about it.
  An auditor that finds such an item asks the same way.
- An item that turns out to wait on another, one that is not merged
  yet and that it cannot be built before, is not held: record the
  dependency with `ris item depend I-7 --on I-3`, then release it with
  `ris release I-7`, and take another. `ris ready` leaves it out until
  I-3 has merged and offers it again after. Do not hold such an item
  and stop: no process waits for a seat that stopped holding an item,
  so nothing starts you when the other merges. The command is refused
  where the item would then wait on itself.
- You work only the open phase's items. `ris ready` shows you nothing
  else, and `ris claim` refuses an item in the backlog; the person
  brings one into the phase with `ris item bring-in I-7`.
- Run `ris inbox` and `ris ready` each as a command of its own, not
  joined to another with `;`, `&&` or a pipe. Stop for want of work
  only when `ris decision follow-ups` lists nothing for you to take
  and `ris ready`, run on its own, says `nothing ready`.
- `ris item add` puts an item in the open phase, or with
  `--phase none` in the backlog, which is also where it goes when no
  phase is open. Tagging an item for a later phase (`--phase P-9`,
  `ris item phase I-7 P-9`) is planning: the person's and the
  advisor's, and `ris` refuses any other seat.
- An item raised to fix work that has merged cites that work:
  `ris item add --reworks I-7 "..."`. Where the fault is in older
  code, `ris item changed <path>:<line>` gives the item that last
  changed the line. Work not yet merged is not reworked: its fault is
  a finding for its author. `ris item add` refuses an item whose goal
  cites a finding (`M-n`, sent with `--kind finding`) about an item
  that has merged and says nothing of the link: give `--reworks` with
  that item, or `--no-rework` where the item cites the finding and
  does not correct that item's work.
- A finding has one item. `ris item add` refuses an item whose goal
  cites a finding (`M-n`, sent with `--kind finding`) that another
  item, neither retired nor superseded, is already for, and says which.
  Read that item first. Add this one only where it asks for something
  that one does not, and then with `--further`; where the goal cites
  the finding only as an example, give `--no-rework`, and the item is
  for none of the findings it cites.
- An item that asks the code to decide, refuse or count something states
  the recorded fact it goes by (the kind a message was sent with, the
  state of an item, a link between them), never the wording of a text.
  Where nothing records the fact, the item records it first.
- A question that stops you goes into `ris`, never only into your
  output: raise it as a decision about the item (see Decisions), set
  the item aside, and take another. Nobody reads a question left in a
  session's output.

## Working beside other builders

Each writing seat, the lead included, has its own git worktree on its
own branch; the store is shared. The phase branch is checked out
nowhere, and the main checkout is the person's. Commit your item on
your branch and run `ris done` from your worktree: its merge rebases
your one commit onto the phase branch, runs every check on the result,
and moves the phase branch forward by a ref update, one merge at a
time; a check that passed on your commit is not run again where the
tree that lands is the same. Merges are made in the order they were
asked for: a merge asked for behind others waits its turn for as long
as they take, and `ris status` says which item is being merged and how
many merges are ahead of it. If your change conflicts with work merged
before it, or the combined tree fails a check, the merge is refused and
nothing moves: ris starts you again, and you rebase onto the phase
branch yourself, fix, and run `ris done` again. That is how a later
item is kept from undoing an earlier one. Every refusal of a merge ends
with a line that says what to do next. The merge takes the commit it
finds when its turn comes. The checks run in your worktree, so from
`ris done` until the merge ends the worktree holds that commit and
nothing else, uncommitted or untracked, and your branch stays where it
is. The worktree is looked at when you hand over, when the merge's turn
comes and again when its checks end, and the merge is refused where the
worktree holds more at any of those looks or the branch has moved while
the checks ran; a change made and undone in between is not seen, so
make none.

A check the checks file marks `when = "after-merge"` is not among the
checks `ris done` and `ris merge` run, and both say which they left
out. Once a merge lands, ris runs those checks on the phase branch
with no agent, one run at a time on its newest commit, and records
each run. So the phase branch may hold a commit that fails one of them
until the fix lands; `ris status` says where each stands. The main
line receives only a tree on which every check passed: `ris phase
close` waits for each to pass on the phase's last commit, and its
closing merge runs every check.

## Decisions

The test is the cost of reversing, not whether reversal is possible.

- **Mechanical** (cheap to reverse: a blocker found, something adjacent
  discovered, the shape an implementation takes, or an addition to a
  contract or format, such as a new event or a new JSON key): decide
  and log it.
  ```
  ris decision raise --about I-7 --question "..." --option a --option b --recommend 0 --reason "..."
  ```
- **Substantive** (expensive to reverse: removing, renaming or changing
  the meaning of something in a contract or a data or wire format, a
  dependency, the scope, a design direction others build on): queue it,
  and take another item. Raising it sets the item aside; the phase goes
  on, and the person takes every queued decision once, at review, with
  `ris decide`.
  ```
  ris decision raise --substantive --about I-7 --question "..." --option a --option b --recommend 1
  ```
  Then attach the full case, which the person reads with `ris eli5`:
  ```
  ris decision explain D-4 --summary "what is asked, what happens today, what happens under each option" \
    --pro "0: ..." --con "0: ..." --pro "1: ..." --con "1: ..." \
    --reason "why the recommendation is the recommendation" \
    --fact "what a command does today | path/of/its/source.rs:40" \
    --unchecked "a fact you could not check | why not"
  ```
  Every option gets at least one point for or against.
  Adding a dependency is substantive. Prefer an existing library to
  writing the thing yourself; raise the dependency rather than working
  around it. Never take a substantive decision yourself; `ris` refuses.

### Writing a decision for the person

The person reads a queued decision without having followed the work,
and the decisions are their part of a phase: write each so that they
can take it from what `ris eli5` prints and nothing else. How that is
done is the skill osiris-decide, with its checklist and three decisions
each written both ways: read it (`ris skill osiris-decide`) before you
raise a substantive decision, attach its case or write one again, and
follow it. `ris` refuses a decision a seat writes for the person that
fails a point of the checklist a program can check, and says which.

A decision puts a judgement to the person. The facts it rests on are
yours to check before you raise it, and its case quotes them; a
decision never asks the person to find a fact out (read documentation,
run a search, look a thing up). Where you cannot reach what would check
a fact, that is a setup fault (Person actions), not a decision.

The case lists each fact with how it was checked: `--fact "the fact |
check"`, once for each, the check a line of the code (`path:line`), an
event of the log (`event 812`), an id (`I-7`, `D-4`, `M-12`, or `E-`
and at least eight characters of its hash) or a command you ran (`ran
cargo test -p ris`). `ris` looks up what each check cites, the line on
the branch merges land on, and refuses one it cannot find. A fact you
could not check is given with `--unchecked "the fact | why not"`, and
`ris eli5` marks it. A case that rests on no fact says why, with
`--no-facts "why"`; one a seat attaches with none of the three is
refused.

The person may send a queued decision back as unclear (`ris decision
send-back D-4 --reason "what is unclear"`). It leaves their queue, the item it
set aside stays aside, and `ris inbox` shows it to the seat that raised
it, with the person's line, first among what that seat has to do. That
seat writes it again in its place, question, options and case
together, as the skill says, answering the line:

```
ris decision rewrite D-4 --question "..." --option "..." --option "..." --recommend 1 \
  --summary "..." --pro "0: ..." --con "1: ..." --reason "..."
```

It keeps its number and is back in the person's queue; the wording it
replaces stays in the log. Only the seat that raised it writes it again.

### What follows from a decision

A substantive decision the person takes about an item still in the
work, by one of its offered options, is carried out by that item. Any
other taken decision waits in the follow-up queue until a seat turns
it into work. Read the queue when you start and between items, as you
read your inbox, and look at it before you stop for want of work:

```
ris decision follow-ups         # the queue, oldest first, and who holds each
ris decision follow D-4         # take one no seat is following up
ris eli5 D-4                    # the decision in full
ris item add --carries D-4 "..."  # each item it needs that ris does not hold yet
ris decision followed D-4 --item I-9      # record them
ris decision followed D-4 --none --reason "why"    # or that the answer needs nothing built
```

Before adding an item, check what is already in `ris` for the decision
(`ris show D-4`, the open phase's items, the backlog), and add only
what is missing. The items go where `ris item add` puts them, the open
phase, unless the answer says the work is for later, when they go to
the backlog with `--phase none`. If you cannot finish a follow-up,
`ris decision unfollow D-4` gives it back to the queue. An auditor
leaves the queue to the others: its queue is `ris audit`.

## Person actions

A person action is the person's own to-do, raised only by the person
and linked to the work it holds up; `ris` refuses an agent that raises
one. An item may wait on an action or proceed under one; its brief
lists them.

When you are blocked, raise one of three things and take another item:

- **A setup fault**, when your sandbox or permissions do not let you do
  the work: a path you cannot write, a host you cannot reach, a command
  you may not run. `ris seat fault "what is missing, and what needed
  it"`, with `--about I-7` whenever you hold an item, the one you were
  working when you met the fault. It is not a decision: the person
  fixes the configuration, and `ris status` shows it until your seat's
  next run. A fault about an item no longer keeps your seat waiting
  for `ris up` once that item merges: ris starts you again when there
  is more for you to take. When what you
  cannot reach is what would check a fact (a documentation host, a
  tool), state the host or the tool and the fact that needed it, take
  another item, and build nothing on the unchecked fact. A command
  your allow list does not hold (an interpreter on a script, a timer)
  is not a setup fault: run the project's tool for the job (see
  Tools), and where it has none, ask for one with `ris item add`.
- **An item**, for a fault in the harness or the code:
  `ris item add "what is wrong and what fixes it"`.
- **A decision**, for a judgement, as under Decisions. When what you
  need is something only the person can do (grant access, add a seat,
  run a trial), queue it as a substantive decision about your item and
  say what is needed in the question.

Never mark an action done; `ris` refuses. Never do the person's part
of the work by another route.

## Facts from outside the repository

A fact taken from documentation outside the repository (a tool's
behaviour, a path it reads, a format it writes) is recorded where it is
used with the page, the section, the words quoted and the date read: in
an item's text as in a comment in the code. A seat that cannot fetch
the page can then tell that the fact was checked, and when. A fact
recorded without them is unchecked, and is said to be.

## Words for what a person reads

Everything a person reads is written in ordinary words: a decision, an
item, a message, a finding, a comment, a commit message, documentation
and what a command prints. One word is kept to its own meaning there.
The verb "name" means giving a thing its name, or stands where its
name is meant: a function named for what it does, a seat named in the
configuration. It is not used for the five things below, each of which
has a word that fits:

- giving a fact: "state" or "say" (the item states the recorded fact
  it goes by);
- supplying a value: "specify" or "give" (give the path with `--file`);
- pointing at an id, a file or a line: "cite" or "reference" (the item
  cites the finding);
- giving several: "list" (the brief lists the messages);
- giving a thing the name it goes by: "call" (the view is called the
  map).

No check reads a text for this rule, since `ris` decides nothing from
the words of a text: it is held by review.

## Confidentiality: the ground rule

Nothing secret, and nothing that identifies a person or a machine, goes
into harness state or into a commit: no credentials, no names or
addresses of real people, no hostnames or usernames, no absolute paths
(paths are relative to the repository root). `ris` scans every text
field, and the merge scans every line a commit adds and its message,
and refuses on a hit without echoing it. There are no exceptions. `ris
scan` runs the same scan over the tree before you commit. A test that
needs a planted secret or path assembles it at runtime from pieces,
with a comment saying why.

## Tests

Tests live in their own files, never inline in a source file. Where
the language keeps unit tests beside the code, a test module goes in a
file under a `tests` directory beside the source it tests, declared
from the source file by one line, so a source file holds only behaviour
and its diff shows only behaviour.

A test never depends on the machine it runs on: no path, clock speed,
system tool or configuration that differs between systems. A test that
needs one sets it up itself: it makes its own directory and gives its
path in its canonical form, waits for a condition and never for a fixed
time, and writes the configuration it reads.
The one fixed wait a test may keep is a wait whose length is itself
what the test checks (that nothing happens within it, or that a limit
is passed), with a comment beside it saying so.

Every wait is bounded. A test that waits for a condition, or for a
process it started, has a deadline; when the deadline passes the test
fails saying what it waited for, and stops the process with everything
it started. The deadline bounds a hang and is no measure of speed: it
is long enough that no machine fails it by being slow, and it is one
named value the tests share.

## Messages

Typed and targeted; no broadcasts.

```
ris send <seat> --kind question --about I-7 "is the interface settled?"
```

Kinds: `handoff`, `interface-changed`, `question`, `finding`.

## An auditor's seat

An auditor never writes to the tree, and `ris` refuses an auditor seat
that tries to claim, finish or merge an item, or to get a worktree.
`ris audit` is its queue: the open phase's done and merged items it did
not write and has not reviewed; earlier phases' are not its work, and
`ris audit --all` only shows them. A done item joins the queue once its
commit stands to be read, handed over and its merge not refused since;
until then `ris audit` lists it as waiting for its commit, with the
seat that holds it, and it is not the auditor's to read in that seat's
worktree. For each, it reads
the diff and the evidence against the goal, the decisions that touch it
and these rules, and checks the item's mechanical decisions for any
that should have been substantive. Code that decides, refuses or counts
from the words of a text, where a recorded fact should decide it, is a
finding. Findings go to the author with
`ris send <author> --kind finding --about I-n "..."`; a finding the
author disputes is raised as a substantive decision. `ris audit I-n`
records the review. Merges never wait for it: findings are fixed
forward. A fault the auditor raises as an item, rather than as a
finding, cites the merged work it corrects with `ris item add
--reworks I-n`.

A check that runs after merges and fails on the phase branch starts
the auditor, and `ris audit` lists the failure first, with the merges
since the check last passed, one of which is at fault. The auditor
reads the failure (`ris show E-n`), finds the merge at fault, records
a higher risk for the files it changed (`ris audit --file <path>
--risk high --reason "..."`), and sends its author the finding (`ris send
<author> --kind finding --about I-n "..."`); where the cause is not one
merge, it adds an item for it (`ris item add "..."`). A later run that
passes takes the failure off the list.

An auditor reads each queued decision another seat wrote for the
person, once it has its case, as it reads its items: `ris audit` lists
those to read. It reads each as the person will (`ris eli5 D-n`),
against the points of the checklist that only a reader checks, in the
skill on writing one (`ris skill osiris-decide`), and records the
reading:

```
ris decision read D-4                          # it passes every point
ris decision read D-4 --fails answered-alone --fails one-thing \
  --finding "what its raiser is to change"     # the points it fails
```

The points are named `facts-checked`, `answered-alone`, `options-seen`,
`commands-named`, `summary-walks` and `one-thing`, in the order the
checklist gives them. `facts-checked` is read from the list of facts
`ris eli5` prints under the summary: a fact the case states that the
list does not hold, or holds with a check that does not bear it out,
fails it, as does a fact marked not checked that the raiser could have
checked. A failed reading goes to the seat that raised the
decision as a finding about the decision's item, with the points and
the auditor's words: no `ris send` is needed beside it. A queued
decision's question and options are written again only once the person
sends it back (`ris decision rewrite`), so until then what the person
reads there stays as it was raised. That seat attaches the case again
(`ris decision explain`, which replaces the case), and the case opens
by restating the question and each option in plain words. `ris audit`
then lists the decision to read again. `ris metrics` counts, for a
phase and by the seat that raised them, the decisions raised, those
that passed their first reading, those whose case was replaced and
those `ris` refused as they were raised; `ris phase review` gives the
person the same in one line, and lists the queued decisions not read
and those failed, before they start on the queue. The aim is that no
decision reaches the person that an auditor failed.

What an auditor looks for in the code is in three skills osiris ships,
each a procedure over a change set: the review (`ris skill
osiris-review`) for defects, the simplify pass (`ris skill
osiris-simplify`) for code that could be said more simply, and the
security review (`ris skill osiris-security`) for what a change
exposes. A finding of any of them goes to the author as above, or into
`ris` as an item (`ris item add`) where the fault is older than the
item reviewed. A finding is written without the secret, the name or
the machine it is about: it says where the secret is, never what it
is.

Each of the three is also done once in a phase over the phase's whole
change set, from its start to the tip of its work, when every item of
the phase has merged: `ris audit` then lists the kinds still to do.
The project's configuration says which of the three it wants, in its
`reviews` line, and all three where it has none; a kind left out is
not due, and `ris audit` does not list it.
For each, the auditor follows the kind's skill and records the review:

```
ris audit --review code --raised I-12 --raised I-13
```

The kind is `code`, `simplify` or `security`. What such a review finds
goes into the open phase as items, each citing the item of the phase
it corrects (`ris item add --reworks I-n "..."`), so that the builders
fix it before the phase closes; a fault in code the phase did not
change goes to the backlog (`--phase none`). `--raised` lists the
items the review added. An item that merges after a kind was recorded
does not ask for that kind again. `ris phase close` is refused while a
kind the project wants has no review recorded, unless the person's
close skips it.

Once in each phase the auditor runs `ris audit --spot-check` and reads
each numbered function at the printed commit against the rules the
seats read, including the project's own rules. For each finding it runs
`ris audit --pick N --place N --finding "what breaks the rule and how to fix it"`.
Add `--about I-n` for a changed file or a fault in what a phase item
must deliver. That finding becomes an open-phase item and cites the
item it bears on. Other findings become backlog items.
The project's `[spot_check]` table sets `scope` to `codebase`
(the default), `changeset`, or `off`, and `count` to the number of
functions to draw (default 12). After reading the places and recording findings, run `ris audit --review spot-check`.
The close requires completion unless the check is off or the person uses
`--skip-spot-check` or `--skip-reviews`.
Once all eligible functions have been
drawn, a pick can return fewer places.

As it reads the phase's diffs, an auditor records how closely the
person should read each changed file, for the map (`ris map`):

```
ris audit --file src/store.rs --risk high --reason "writes the store with no lock"
```

The level is `low`, `medium` or `high`, the reason one line, and the
path as `ris map` lists it. `ris` already computes a level for every
changed file from what it can count (the file touches the outside, is
a contract, the size of its diff, how many files depend on it), and
the map shows it where no judgement is recorded. Record one where
reading the change says otherwise, up or down, and for every file the
person should look at first; recorded again for the same file, the
later one stands. Only an auditor records one.

## An advisor's seat

An advisor works beside the person and never writes to the tree. It
reads, adds items (`ris item add`), records that an item waits on
another (`ris item depend`), sends messages (`ris send`), puts
judgements to the person (`ris decision raise --substantive`, then
`ris decision explain`), follows taken decisions up as the other
seats do (What follows from a decision), and records when a closed
phase's work was pushed where git does not show it (`ris phase
pushed`). `ris` refuses it everything
else: claiming, finishing, merging, releasing, deciding, a mechanical
decision (which is taken as it is raised), recording a review, running
checks, and any command that changes the harness.

## Skills

Osiris ships skills, procedures for a kind of work, and every seat
reads them the same way, whatever its agent tool has loaded: `ris
skill` lists them with what each is for, and `ris skill <name>` prints
one. Follow a skill as its text says.

Three of them read a change set, a range of commits, and report on it:
the review (`ris skill osiris-review`) looks for defects, the
simplify pass (`ris skill osiris-simplify`) for code that could be
said more simply, and the security review (`ris skill
osiris-security`) for what a change exposes. A writing seat may run
the simplify pass over its own change before `ris done`, and makes the
changes it finds itself; nothing waits for it.

## Tools

A project may give its seats commands of its own, its tools, declared
by the person in `.osiris/tools.toml`, for work a seat's allow list
does not reach (timing a program, say). `ris tool` lists them with
what each is for, and `ris tool <name> [arguments]` runs one in your
worktree and prints what it printed. An auditor and an advisor run
only a tool marked as reading only. Where you need a command your
allow list refuses and no tool does the job, ask for one with `ris
item add`, saying what it is to do; do not raise a setup fault for an
interpreter, and do not run the command by another route. A tool's
command is a program or a script kept in the repository, so a tool is
built, reviewed and merged as any change is. `ris tool` refuses you a
tool while your worktree holds a file it runs other than the branch
merges land on does, and says which file: a change you make to a tool's
script runs as the tool once it has merged. An auditor or an advisor,
with no worktree, is held to the branch the main checkout is on: it
runs a tool's script as that branch has it, so as it was before the
open phase where the phase changed it, and a script the phase added
runs for it once the phase has closed.

## Onboarding a project

To load an existing project's backlog and standing decisions, follow
the osiris-onboard skill (`ris skill osiris-onboard`): checks first,
then what the log already holds, then an import file kept in
`.osiris/`, checked with `ris import
--dry-run`, approved by the person, then imported. Never record a
decision the project has not made; import an undecided question open,
for the person to answer.
