---
name: osiris-onboard
description: Load an existing project into osiris (the ris harness) so a lead and an auditor can start work - read the project, draft its backlog and standing decisions as an import file, check it, get the person's approval, and import it. Use when the person asks to set up, onboard or load a project into osiris or ris.
---

# Onboard a project into osiris

You are setting up `ris` on a repository that is usually not yours. Two
rules hold throughout:

- **No residue.** Nothing tracked in the repository changes. Every file
  you write goes inside `.osiris/`, which is excluded from git.
- **Confidentiality first.** Nothing secret, and nothing that identifies
  a person, client or machine, goes into an item, a decision or a
  commit. `ris` scans every text field and refuses on a hit.

## 1. Preconditions

1. `ris --version` works. If not, stop: the person installs it from the
   osiris repository with `cargo install --locked --path crates/ris`.
2. In the repository root, if there is no `.osiris/`, run
   `ris init --local`. Then `git status --porcelain` must print
   nothing; if it prints anything, stop and tell the person. Show them
   the editable project source given in the first line of
   `.osiris/OSIRIS.md` when present. A new local setup starts with
   rules in `.osiris/project-rules.md`. They can add, edit or cut rules
   and render the file again with the command in that first line.
   Reviews and spot checks use the rules the project keeps.
3. Ask the person to fill the denylist in `.osiris/config.toml`: their
   name, the client's name, product and codenames, their home
   directory. Do not suggest the terms yourself and do not repeat them
   back. Then ask them to open a phase: `ris phase open "<goal>"`. That
   command refuses while the denylist is empty, which is the check that
   it was done.
4. Before you read any of the project's code, ask the person what
   constraints the project works under, from a client, an employer or
   anyone else: whether agents may work on the code at all; where the
   code may be hosted, processed or sent; how the work must flow
   (branches, reviews, who merges); what may be committed; and any
   other constraint. They may need to put the question to whoever can
   answer it: wait for the answer, and never take the lack of one for
   there being no constraint. An answer of none is recorded too.
   - If agents may not work on the code, stop here and say so.
   - Draft the answer in the person's words, leaving out anything the
     denylist would refuse, under a heading of its own (`## Constraints
     on this project`), and show it to them. Once they approve, it goes
     into the project's own part of the rules, so every seat has it with
     its rules on every run: append it to the source given on the first
     line of the rules file the seats read (`.osiris/project-rules.md`
     for a project set up with `--local`, the file `ris rules --render`
     reads, such as `docs/project-rules.md`, for one that commits its
     rules file). The person then renders the rules file again with the
     command on that first line, and commits it where it is tracked.
     Never write the rendered file itself: its next render drops
     whatever was written there.
   - The answer does not change what `ris` does by itself. Where a
     constraint needs a setting (a host the seats must not reach, a path
     they must not write), state the setting in `.osiris/config.toml` for
     the person to make, and make none yourself.
5. Draft the harness in `.osiris/config.toml` for the person to
   approve: an `[agents.<name>]` table per seat (pseudonyms, never a
   real name; one lead and one auditor at least, builders as wanted;
   `role`, `runner` (`claude` or `codex`, the agent tool that runs the
   seat), and `model` if they give one), and the `[runner]` lines the
   project needs (`write` for the build tool's cache, `[runner.allow]`
   for its build and test commands, by role or as `write` for every
   writing seat). A seat on `codex` reads files with shell commands and
   has none built in: list the ones it reads with under `[runner.allow]`
   `read` (every seat) or the seat's own `allow_read`, for example
   `Bash(cat *)`, `Bash(ls *)`, `Bash(head *)`, `Bash(tail *)`,
   `Bash(wc *)`, `Bash(nl *)`, `Bash(sed -n *)`, `Bash(rg *)` and
   `Bash(grep *)`, or `ris up` will not start it; say that a listed
   command runs with any arguments, so the lists are a guardrail and the
   sandbox the boundary. Tell them that a seat loads their
   own setup for its tool by default (their settings, plugins, hooks,
   MCP servers and skills, or the OpenAI agent CLI's `config.toml`), so
   a hook or plugin of theirs acts on every seat's session, and that
   `person_setup = false` in a seat's table, or in `[runner]` for every
   seat, leaves it out; ask which they want. Show the draft; write it
   once they approve. The file is theirs: they change it, and `ris up`
   applies it.

## 2. Checks

Read how the project builds and tests: `Makefile`, `package.json`
scripts, `Cargo.toml`, `pyproject.toml`, CI configuration, the README.
Propose `.osiris/checks.toml` with the commands that are the project's
real gates, and show it to the person before writing it. Then run
`ris check`. If a check cannot run on this machine (no Docker, no
service, no network), say so plainly: an agent that cannot run the real
checks puts the person back in the loop.

## 3. Read the project

Read, in this order, and note file and line for everything you take:

- the README and anything under `docs/`;
- contribution guides, architecture or decision records;
- `TODO`, `FIXME` and backlog files, and any backlog the person points
  you at (an issue export, a planning document);
- `git log --oneline -50` for the current direction.

## 4. Read what is already recorded

On a project that already uses `ris`, the log holds items and decisions
from earlier phases. Read them before drafting, so nothing is recorded
twice:

- `ris --json report`: every decision ever recorded, and the current
  phase's items plus every item not yet merged;
- `ris show P-n` for each earlier phase: the items merged in it.

Leave out any item or decision already there, however it is worded. If
a recorded decision looks stale, do not record it again: draft an open
question that cites it (`Revisit D-2: ...`) and let the person decide.
`ris import` refuses an item goal or decision question that matches
one in the log exactly, but a reworded duplicate gets past it; reading
the log is the real check.

## 5. Draft the import file

Write `.osiris/import.toml`:

```toml
[[item]]
key = "short-name"            # optional; for depends
goal = "One sentence, the outcome, in the project's own terms"
checks = ["test"]             # optional: absent means every check in
                              # .osiris/checks.toml; [] means none
                              # (done on attached evidence)
depends = ["I-3"]             # earlier keys in this file, or existing ids
reworks = "I-2"               # optional: the merged item whose work it
                              # corrects; or: no_rework = true, where its
                              # goal cites a finding (M-n) about merged
                              # work and it corrects none

[[decision]]
question = "The question as it was decided"
options = ["what was chosen", "the main alternative"]
answer = 0                    # or: other = "..."
rationale = "Why, citing the document: docs/adr/0003.md"

[[decision]]                  # no answer: an open question
question = "A question the documents leave open"
options = ["one way", "another"]
recommend = 0                 # your recommendation, required
rationale = "Why it is open and why you recommend that option, citing the document"
```

- Items: work the documents say is outstanding, one outcome each,
  small enough for one commit. Prefer fewer, clearer items.
- Decisions: only ones the project has actually made and written down,
  or the person tells you. Never invent a standing decision; a guess
  recorded as decided is worse than none.
- Open questions: a question the documents give as open, or that you
  find undecided and that blocks or shapes outstanding work, goes in
  without an answer. It is raised as a substantive decision and waits
  for the person. When unsure whether something was decided, import it
  open.
- Paths are relative to the repository root. No names of people, no
  client or product names the denylist would refuse, no URLs to
  private systems.

## 6. Check, show, import

1. `ris import --dry-run .osiris/import.toml`. Fix every problem it
   lists; it never echoes the text that tripped the scan, so look at
   the field it gives.
2. Show the person a summary: the items with their checks and
   dependencies, and each decision with its source. Wait for approval;
   change what they ask.
3. Run `ris import .osiris/import.toml` with `RIS_AGENT=person`: the
   decisions are recorded as the person's, which their approval makes
   true.
4. `ris summary` to show the result.

## 7. Hand over

`ris up` brings the harness up: a worktree for each writing seat, the
lead's included, then every seat's agent started unattended within its
role. The main checkout is the person's and stays on the main line; the
phase branch is checked out nowhere and moves only by merges. The
auditor reads merged work from the phase branch and never writes. Tell the person that `ris summary` is where they check in
and `ris down` stops the seats.

The skills osiris ships, this one among them, are compiled into `ris`:
a seat reads one with `ris skill <name>`, whatever its agent tool has
loaded. For the person's own sessions, and a seat that loads their
setup, `ris skill --install` writes them into the user skills folder of
each agent tool on PATH; `ris up` says when that folder is behind.

Each standing decision imported with an answer is a taken decision
about no item, so it waits in the follow-up queue (`ris decision
follow-ups`), and `ris summary` counts it there. The seats work that
queue as the rules say: for each, one records the items already in
the import that carry it out, adds any that are missing with `ris item
add --carries D-n`, or, where the code already follows the decision,
records that none is needed and why. The lead and builders do this in
any project, and an advisor seat too where there is one, so a project
with no advisor needs nothing more. Tell the person the queue will
empty as the seats start.
