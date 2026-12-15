---
name: osiris-simplify
description: Go over a change set for code that could be simpler - code that repeats what the project already has, can be said more simply, does needless work or sits at the wrong level - and report each with what to do instead. Use when asked to simplify or clean up a change, on your own change before it is finished, or when your seat's rules send you here.
---

# A simplify pass over a change set

A simplify pass finds code that works and should be written another
way. It looks only at what the change set added or altered, and it
never changes what the code does. A defect, where the change does the
wrong thing, is the review's (`ris skill osiris-review`), not a finding
here.

## 1. Name the change set

The change set is a range of commits, read with git. Whoever asked for
the pass names it. Where they did not:

- Your own change, before it is committed, is `git status` and
  `git diff HEAD`; once committed, `git show HEAD`.
- A phase's whole change is its branch against the main line:
  `git diff <main line>...phase/P-n`. `ris summary` names the open
  phase.

List its files with `git diff --stat <base>...<tip>`, and read the
project's standing rules before the code: the rules file you were given
when you started. `ris rules` prints the part osiris gives every
project; the project's own part follows it in that file. What the
rules say of the shape of code is what the change is held to.

## 2. Read each changed file

Read the diff of one file at a time (`git diff <base>...<tip> -- <path>`),
then enough around it to judge it: the file it is in, and the modules
beside it. Look for four things.

- **It repeats what the project has.** Search the project for a
  function, a type or a constant that already does what the new code
  does, and for the same few lines written a second time in the change
  itself. What to do instead: call the one there is, or make one of the
  two.
- **It can be said more simply.** A function that does several jobs; a
  branch that cannot be taken; a parameter, a field or a flag nothing
  uses; a wrapper that adds nothing; a comment that says what the code
  says, or tells how the code came to be; a name that says less than
  the thing does. What to do instead: the shorter form, written out.
- **It does needless work.** The same thing read, parsed or computed
  more than once; a whole collection built to use one element; work
  inside a loop that belongs outside it; something fetched and not
  used. What to do instead: where the work is done once.
- **It sits at the wrong level.** A decision mixed into the code that
  acts on the outside, where the project keeps the two apart; a detail
  of one module known in another; a special case written at the call
  where the thing called should hold it; a general helper in a file for
  one use, or the other way round. What to do instead: where it
  belongs, by name.

Hold the change to the standing rules as you go, and name the rule
where one is broken. Hold it above all to the rule that code is
simple, not easy: easy is
what is near to hand (the pattern already in the file, one more flag or
configuration key, one more loop on a timer), and simple is
un-interwoven, each part doing one stated job that can be understood,
changed and tested without the parts around it. That the change works
is a low bar, and not the one it is held to. Where it takes the easy
design and does not say why, that is a finding, with the simple design
written out.

## 3. Check each before you report it

A finding is a change you can describe exactly and that leaves
behaviour as it is. For each:

- Read every caller of what you would change. A simpler form that
  changes what one caller gets is a defect, not a simplification.
- Something the project already has is named by its file and its
  name, after you have read that it does the same.
- Code the change set did not touch is not a finding of this pass. If
  it is worth doing, it is an item of its own (`ris item add`).
- A form you prefer that is no shorter, no clearer and asked for by no
  rule is not a finding.

## 4. Report, or make the change

Each finding holds:

- where it is: the file, the line, the function;
- which of the four it is, or the rule it breaks;
- what to do instead, exactly enough to do without asking;
- what it leaves unchanged: the callers and the tests you read.

What happens next is as your rules say. A writing seat going over its
own change makes each change itself, runs the project's checks again,
and only then runs `ris done`: tests that passed before pass unchanged
after. A seat that does not write, such as an auditor, sends each
finding to the author of the item it is about
(`ris send <author> --kind finding --about I-n "..."`). In a person's
own session, the report is your answer to them, and you change the
code only where they asked you to. With nothing found, say what you
read and that you found nothing.
