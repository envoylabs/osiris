---
name: osiris-review
description: Review a change set for defects - read a range of commits (a phase's whole change, or one commit) for code that does the wrong thing, and report each defect with where it is and the input or state that shows it. Use when asked to review a change, a commit or a phase, or when your seat's rules send you here.
---

# Review a change set

A review finds defects: places where the change does the wrong thing
for some input or state. It reads and reports, and changes nothing.
Code that works and could be said more simply is the simplify pass's
(`ris skill osiris-simplify`), not a finding here.

## 1. Name the change set

The change set is a range of commits, read with git. Whoever asked for
the review names it. Where they did not:

- A phase's whole change is its branch against the main line:
  `git diff <main line>...phase/P-n`. `ris summary` names the open
  phase.
- Your own change, before it is committed, is `git status` and
  `git diff HEAD`; once committed, `git show HEAD`.

List what it holds before reading any of it:

```
git log --oneline <base>..<tip>     # its commits
git diff --stat <base>...<tip>      # its files
ris map --list <base>...<tip>       # the files ranked by risk, highest first
```

Read the files in the order the last gives.

## 2. Read what the change is for

A defect is measured against what the change was meant to do.

- Each commit's message, and the item it names in its `Item:` trailer:
  `ris show I-n` gives the item's goal, the decisions that touch it and
  its evidence.
- The project's standing rules: the rules file you were given when you
  started. `ris rules` prints the part osiris gives every project; the
  project's own part follows it in that file.

## 3. Read each changed file

Read the diff of one file at a time (`git diff <base>...<tip> -- <path>`),
then the code around it: the whole of each function changed, what calls
it, and what produces its inputs. A name or a comment is not evidence
of what code does. Look for:

- **A wrong result.** A condition the wrong way round, a count off by
  one, the wrong variable, a case not handled: empty, absent, zero, the
  largest, a repeat, things out of order.
- **A failure mishandled.** An error ignored, swallowed or reported as
  success; half of an effect left behind when the other half fails.
- **State that can disagree.** Two things that must change together
  where one can change alone; effects in an order that matters; two
  processes at once.
- **A contract changed.** The meaning of something others read (a
  format, a command's output, a public function) changed, and what
  reads it not changed with it.
- **A test that proves nothing.** One that cannot fail, or passes for
  another reason; changed behaviour with no test; a test that depends
  on the machine it runs on.
- **The goal not met.** Something the item says the change delivers
  that the change does not.
- **Easy where simple was due.** Code is simple, not easy: simple is
  un-interwoven, each part doing one stated job, and easy is what is
  near to hand. The finding is a change woven into what was near to
  hand (a wait or a mode slipped into an existing command behind a
  default, one more flag or configuration key, a part that reaches into
  another's) where a part of its own was the simple design, and the
  change does not say why it was not taken. That it works is a low bar,
  and not the one a change is held to. Say what the weaving breaks or
  puts at risk, and the simple design.
- **A standing rule broken.** Name the rule.

## 4. Check each before you report it

A finding is a defect you can show: an input or a state, what the code
does with it, and what it should do. Follow it through the code, and
run it where your role lets you. Then:

- Code that only looks wrong, with no input or state that reaches it,
  is not a finding.
- What you could not check is reported as a question, and says that it
  is unchecked.
- A fault older than the change set is not a finding about the change.
  It is an item of its own (`ris item add`).
- A preference of yours that no rule states is not a finding.

## 5. Report

Each finding holds:

- where it is: the file, the line, the function;
- the input or state that shows it;
- what happens, and what should;
- the rule or the goal it breaks, where it breaks one;
- how sure you are: shown by running it, shown by reading, or
  unchecked.

Put the most serious first. With nothing found, say what you read and
that you found nothing; do not make a finding up to have one.

Where the report goes is as your rules say. An auditor sends each
finding to the author of the item it is about
(`ris send <author> --kind finding --about I-n "..."`). A writing seat
that reviewed its own change fixes what it found before `ris done`. In
a person's own session, the report is your answer to them. A finding
is written without any secret, name or path it is about: say where it
is, never what it holds.
