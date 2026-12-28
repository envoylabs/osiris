---
name: osiris-security
description: Review a change set for what it exposes - follow what comes from outside the program to where the change uses it, and look at what the change does with secrets, what it newly lets a caller do, what it sends out of the machine and each dependency it adds; report each finding with where it is, the input that reaches it and what follows. Use when asked for a security review of a change, a commit or a phase, or when your seat's rules send you here.
---

# A security review of a change set

A security review finds what a change exposes: a way for something
from outside the program to make it do what its owner did not intend,
or for something that should stay inside to get out. It reads and
reports, and changes nothing. A defect that needs no hostile or
careless input is the review's (`ris skill osiris-review`), not a
finding here.

## 1. Find the change set

The change set is a range of commits, read with git. Whoever asked for
the review gives it. Where they did not:

- A phase's whole change is its branch against the main line:
  `git diff <main line>...phase/P-n`. `ris summary` gives the open
  phase.
- Your own change, before it is committed, is `git status` and
  `git diff HEAD`; once committed, `git show HEAD`.

List its files with `git diff --stat <base>...<tip>`, and read them in
the order `ris map --list <base>...<tip>` gives, which puts first the
files that touch the outside. Read the project's standing rules before
the code, the rules file you were given when you started: what they
say of secrets and of what may leave the machine is what the change is
held to.

## 2. Follow what comes from outside

Read the diff of one file at a time (`git diff <base>...<tip> -- <path>`).
For each place the change reads something the program does not
control, follow the value through the code to every place the change
uses it. What comes from outside:

- arguments and standard input;
- files, their names as well as their contents;
- the environment;
- the network, a request or a reply;
- another process's output.

Where it does harm:

- **A command or a query built from it.** Text joined into a shell
  command, a query, a pattern or a template, where the value can add
  words of its own.
- **A path opened.** A name from outside joined to a directory, which
  can climb out of it, follow a link, or point at a file the program
  trusts.
- **Data parsed or deserialised.** A size, a depth or a count the
  value sets with no limit; a type the value chooses; a field trusted
  without being checked.
- **Memory indexed.** An index, a length or an offset from outside
  used with no bound, and arithmetic on one that can wrap.

A value is safe at a use only where you have read the check between
the source and the use, and the check holds for every path to it.

## 3. Read four more things

- **Secrets.** Where the change reads a credential, a key or a token,
  where it holds it, and whether it reaches a log, an error message, a
  file, a command line or the network. A secret written into the code
  or a test is a finding whatever it is for.
- **What a caller can newly do.** A check removed or passed by, a
  permission widened, a default made looser, a refusal turned into a
  warning, a new command or route with no check of who calls it.
  Compare what the code refused before the change with what it refuses
  after.
- **What leaves the machine.** Each new request, upload, message or
  report: where it goes, what it carries, and whether whoever runs the
  program was told.
- **Each dependency added.** Read the diff of the project's manifest
  and lock files. For each new one: what it is for, whether what the
  project already has would do, what it runs at build or install time,
  and whether its version is pinned.

## 4. Check each before you report it

A finding is an exposure you can show: an input or a state that
reaches the place, and what follows. For each:

- State the source and the path from it to the use. Code that only
  looks risky, with no input that reaches it, is not a finding.
- Say who can supply the input: anyone, a signed-in user, another
  program on the machine, or only whoever runs the program already.
  What only the owner can do to themselves is not a finding.
- What you could not follow to its end is reported as a question, and
  says that it is unchecked.
- An exposure older than the change set is not a finding about the
  change. It is an item of its own (`ris item add`).

## 5. Report

Each finding holds:

- where it is: the file, the line, the function;
- the input or state that reaches it, and who can supply it;
- what follows for whoever relies on the code;
- how sure you are: shown by running it, shown by reading, or
  unchecked.

Put first what anyone can reach and what loses the most. With nothing
found, say what you read and that you found nothing.

A finding is written without the secret, the name or the machine it is
about: say where the secret is, never what it is. That holds for a
message, an item and a reply alike.

Where the report goes is as your rules say. An auditor sends each
finding to the author of the item it is about
(`ris send <author> --kind finding --about I-n "..."`). A writing seat
that reviewed its own change fixes what it found before `ris done`. In
a person's own session, the report is your answer to them.
