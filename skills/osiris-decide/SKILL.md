---
name: osiris-decide
description: Write a decision that is put to the person - check the facts it rests on, then write its question, its options and its case so that someone who has not followed the work can take it. Use before `ris decision raise --substantive`, `ris decision explain` or `ris decision rewrite`, when `ris` refuses a decision as not written as one is, or when your seat's rules send you here.
---

# Writing a decision for the person

A substantive decision is read by the person at review, without having
followed the work, and the decisions are their part of a phase. A
decision they cannot read stops the one thing asked of them. This is
how one is written: a procedure, a checklist, and three decisions each
shown as first raised and as rewritten.

A decision is three commands. `ris decision raise --substantive` gives
the question and the options, `ris decision explain D-4` attaches the
case, and `ris eli5 D-4` shows the whole as the person will read it. A
decision the person sent back as unclear is written again whole, with
`ris decision rewrite D-4`.

## 1. Check the facts first

A decision puts a judgement to the person, never a fact to find out.
Before writing anything:

- List each fact the case will state: what a command does today, what
  an item asked for, what a change already merged altered, what an
  earlier decision chose.
- Check each one where it is recorded. What a command does: read its
  code, and note the file and the line. What an item or a decision
  says: `ris show I-7`, `ris eli5 D-4`. What a merged change altered:
  its diff.
- A fact you cannot check is not written as a fact. Where what would
  check it is out of your reach, that is a setup fault
  (`ris seat fault`), not a decision; build nothing on it.
- Give each fact to `ris decision explain` (or `ris decision rewrite`)
  with how you checked it: `--fact "the fact | check"`, once for each,
  the check a line of the code as `path:line`, an event of the log as
  `event <n>`, an id (`I-7`, `D-4`, `M-12`, or `E-` and at least eight
  characters of its hash) or `ran <command>` for a command you ran.
  `ris` looks up what each check cites, a line on the branch merges
  land on, and refuses the case where it is not there. A fact the case
  needs that you could not check goes in as `--unchecked "the fact |
  why not"`, and `ris eli5` marks it for the person. A case that rests
  on no fact says why, with `--no-facts "why"`. A case with none of the
  three is refused.
- Ask one thing. Where you find two questions, they are two decisions,
  each raised by itself.

## 2. Write the question

One sentence that says what the person is asked to choose, as what
`ris` or the project will then do, in the words the person would use
for it.

- It gives a command or a flag as it is typed: ris down, ris status.
- It cites no key, function, file, event, id, or part of an item.
  Those go in the case, with file and line.
- A change that is already merged and needed the person's say is put
  as that, by itself: what was changed, who is touched by it, and
  whether it stays.

## 3. Write each option

One sentence that says what happens if it is chosen, from the person's
side.

- It says so where it is what happens today.
- An option that adds or changes a command gives the command or the
  flag as the person would type it, and says whether a command that
  exists behaves differently afterwards. A name the person has to read
  to judge the option is chosen now, and not left to whoever builds
  it.
- No general word stands in for the thing itself: not a form, a
  mechanism, a shape, a path or a mode, but the command, the flag, the
  file or the step.
- Recommend one, and offer every option you would accept being chosen.

## 4. Write the case

The case is the summary, a point for or against each option, and why
the recommendation is the recommendation. The summary is read first
and has four parts, in this order:

1. What happened and what is asked, in the plain words of the
   question, before any detail.
2. What happens today, step by step, starting from what the person or
   a seat types. Begin it "Today," so that it can be found.
3. What happens under each option, step by step in the same way: what
   is typed, what `ris` then does, what the person sees. Say where an
   option changes what a command that exists does.
4. What is not part of this decision, where the reader might think it
   is.

Give each command, flag, file and setting as it would be typed. The
case is where the key, the function and the id go, each with its file
and line or its number, after the plain account and not in place of
it.

In the question, the options and the case alike, the verb "name" is
kept for giving a thing its name. For the rest, use the word that
fits: "state" or "say" for giving a fact, "specify" or "give" for
supplying a value, "cite" or "reference" for pointing at an id, a file
or a line, "list" for several, and "call" for the name a thing goes
by.

Each point for or against is one thing the person would weigh, said
from their side: what they wait for, what they have to do, what stops
being true. "Simpler to build" is a point only where it says what the
person gets for it.

## 5. Read it as the person will

Run `ris eli5 D-4` and read what it prints as someone who has not seen
the code. Then go down the checklist.

## The checklist

`ris` refuses a decision a seat writes for the person that fails one of
these, and says which:

- the question is one sentence
- the question has one question mark at most
- the question and the options cite no item and no decision by its id
- the question and the options hold no path of a file
- the question and the options hold no name from the code
- the summary of the case says what happens today, in that word
- every option has a point for it or a point against it

A name from the code is a word joined with an underscore, or one that
holds `::` or `()`. A question's sentences are counted by the full
stops and question marks with more text after them, so write it with
no abbreviation that ends in a full stop.

These pass a program and still fail the person; only a reader checks
them:

- Every fact in the case was checked, and the case says where: each is
  in the list of facts under the summary, with a check that bears it
  out, and none is marked not checked that its raiser could have
  checked.
- The question can be answered by someone who has read nothing else.
- Each option says what the person will see happen, and which one is
  what happens today.
- Every command and flag an option adds or changes is given as typed,
  and no word like form, mechanism or shape stands for it.
- The summary opens with what happened and what is asked, and walks
  through today and then each option from what is typed.
- It asks one thing.

## Three decisions, each written both ways

Each of these was raised in the project osiris is built in, and each
is shown as it was first raised and then as it is written by this
procedure. The first form of each fails the checklist; the second
passes it.

### A question that cites keys and items, and asks two things

As first raised:

```
question: I-362 (merged) widened existing contract keys and left part Five unmet. The seat inbox's holding, and status/summary claim, now include a done item not merged; a run that finishes normally holding a claimed item stops as the new holding, not ended, and so waits. A waiting seat is not started for an item it already held when its run ended, since I-361 starts a seat only for work new to its queue. Keep these meanings, and how should part Five stand?
option: keep the widened meanings, and narrow part Five: an item in hand does not start a waiting seat alone; new work starts it and its inbox puts the held item first, ris up starts it at once
option: keep the widened meanings, and build part Five: a seat that stopped as holding is started once when the log next moves, and not again until it has run and stopped holding something else
option: revert the meaning changes: holding and claim name claimed items only, add separate keys for a done item in hand, and a run that finishes holding a claimed item stops as ended again
```

The question is five sentences, cites two items by their ids and a
numbered part of one, and speaks of keys the person has never typed.
It asks two things: whether a change already merged may stand, and
what to build next. Each option answers both at once, so the person
cannot allow the change without also choosing what is built.

Rewritten, the change already merged is a decision by itself:

```
question: Does a seat stay shown as holding an item it has finished and not yet merged, in ris inbox and ris status, as a change already merged made it?
option: It stays: a seat is shown holding an item from ris claim until its merge
option: It goes back to how it was: a seat is shown holding an item only until ris done
summary: A change already merged altered what ris inbox and ris status say, and a change to what a command says is yours to allow. Before it, a seat that had run ris done was shown holding nothing, although its item was not yet merged. Today, with the change merged, a seat runs ris claim, works and runs ris done, and ris inbox and ris status go on listing the item under that seat until its merge lands. If it stays, nothing more changes. If it goes back, the seat is shown holding nothing from ris done on.
```

What to build next is a second decision, raised by itself, with a
question of its own: whether a seat that stopped while holding a
finished item is started again by `ris` once, or only when new work
arrives for it or the person runs ris up.

### An option that leaves a command's name to the builder

As first raised:

```
question: When you run ris down while a seat's merge is running, should that merge be left to finish, or be stopped?
option: Left to finish: the seat stops after its merge lands, and only the new form of ris down that stops at once (I-388) ends a merge that is running
option: Stopped, as happens today: the item stays finished and not merged, and its seat merges it at its next start
```

The question is plain. The first option is not: "the new form of ris
down" may be a flag or a change to what ris down does, the person
cannot tell which, and the id beside it sends them to an item to find
out. It does not say that ris down itself would behave differently
from today.

Rewritten:

```
question: When you run ris down while a seat's merge is running, is that merge left to finish or stopped?
option: Left to finish: ris down no longer stops a running merge, so the item lands and the seat stops at its next claim, and a new flag, ris down --now, is what stops a merge at once
option: Stopped, as happens today: ris down ends the running merge, the item stays finished and not merged, and its seat merges it at its next start
summary: You type ris down while a seat's ris merge is half way through its checks, and the question is what happens to that merge. Today ris down marks each seat as paused and ends no agent: an agent goes on with the item it holds and stops when its next ris claim is refused. The one thing ris down ends is a ris done or a ris merge that is running at that moment; an agent still in its session is then told to run the merge again, so every check runs a second time and the item lands anyway. Under the first option ris down changes in one way: it no longer ends a running ris done or ris merge, and a new flag, ris down --now, ends the agents and their checks or merge at once. Under the second ris down stays as it is today.
```

### A question only its writer could read

As first raised:

```
question: I-458 says a process that has appended is never handed over on a later unknown kind. I-443 (merged) relies on the opposite for one case: a merge that appended its check_ran and merge_checked events and then moved the phase branch is handed over, and the installed ris records the merge without running any check again (tests/newer_log.rs a_merge_handed_over_after_the_phase_branch_moved_is_recorded_by_the_installed_program). Which rule does I-458 build?
option: the rule as written, for every command: after any append, no hand-over; the merge that moved the phase branch stops and says to run ris merge again with a newer ris, which records it (I-443's re-run path), and I-443's test changes to expect that
option: no hand-over after an append, except where the command has said a re-run appends nothing it already appended: a merge says so once it has moved the phase branch, so I-443's hand-over stays; a merge interrupted during its checks, before the move, is not handed over
```

The question is written in the words of the code: two items by their
ids, two events, a test and its file. It says what two items say and
never what the person would see happen.

Rewritten:

```
question: When a ris merge that has already moved the phase branch meets a log entry written by a newer ris, does it stop and ask to be run again, or is it finished by the newer ris without the seat?
option: It stops, as every other command that has written to the log will: it says to run ris merge again with the newer ris, which then records the merge
option: It is finished by the newer ris without the seat, as happens today, with no check run again: the one exception to the rule that a command which has written to the log stops
summary: In a project that builds ris itself, a newer ris can be installed while a seat's command is running, so that command can meet a log entry it cannot read. Today such a command is handed to the installed ris, which starts it again from the beginning. For ris done that runs every check a second time and records each twice, so work in hand makes a command that has already written to the log stop where it is. One case is asked about here: a ris merge that has already moved the phase branch. Today it is handed over and the newer ris records the merge with no check run again, and the seat does nothing. Under the first option it stops like the rest, and the seat reads the message and runs ris merge again. Under the second it goes on being handed over, as the only command that is.
```
