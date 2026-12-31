# Guide: working a phase with a lead, a builder and an auditor

`docs/quickstart.md` gets a first phase running, and this guide holds
the rest, by topic: what each command of a phase does, and what the
configuration changes in it. Every key of `.osiris/config.toml`, with
its default, is in `docs/configuration.md`; the `--json` contract is in
`docs/json.md`.

You declare the harness in one file and bring it up with one command,
as with docker compose. The starter sets up three agent seats on an
existing git repository:

| seat  | role      | works in                    |
|-------|-----------|-----------------------------|
| heron | `lead`    | its own worktree            |
| rook  | `builder` | its own worktree            |
| wren  | `auditor` | the main checkout, read-only |

## The main checkout and the phase's branch

The main checkout is yours and stays on the main line. Each phase's
work goes onto its branch, `phase/P-n`, which is checked out nowhere:
the merge `ris` makes of an item a seat hands over with `ris done`
moves it by a ref update, which needs only the git directory, so the
merge is made without writing your checkout. `git log phase/P-1` and
`git diff main...phase/P-1` show the phase's work; `ris phase close`
merges it into the main line. Where your project's convention needs
another name, `ris phase open "<goal>" --branch <name>` creates the
phase's branch under it: the name is recorded with the phase's
opening, so merges, `ris up`, `ris status`, `ris map` and the closing
merge all use it, and `ris summary` and `ris report` show it. The open
is refused, with nothing created, when the name is not a valid branch
name, is the main line or is a branch that already exists, and when
`phase_branches` is off.

## Who is acting: `RIS_AGENT`

The person runs `ris` with `RIS_AGENT=person`. `ris` refuses every
command when `RIS_AGENT` is unset, so an agent that loses its seat's
name is stopped rather than taken for the person. Set it once in your
shell profile:

```sh
export RIS_AGENT=person
```

A seat started by `ris up` runs with `RIS_AGENT` set to its name and
with `RIS_SEAT`, which marks the seat's run. Some agent tools run each
command in a shell that replays your profile, which sets
`RIS_AGENT=person` again; `ris` takes the seat from `RIS_SEAT` first,
in the project the run was started in, so the seat's commands stay the
seat's. Never set `RIS_SEAT` in your profile.

## Installing and initialising

```sh
cargo install --locked --path crates/ris   # from the osiris repository
                                           # --features window: `ris ui` and `ris map` in a native window
cd your-repo
ris init --local
```

Binaries of `ris` for macOS and Linux, on arm64 and x86_64, are
attached to each release. One of them can be used in place of the
first line, and needs no Rust toolchain.

`--locked` builds with the dependency versions in the repository's
`Cargo.lock`, the ones its checks ran on. Without it `cargo install`
leaves the lock file aside and takes the newest version of each
dependency that the manifests allow.

`--local` leaves nothing tracked: `.osiris/` and `CLAUDE.local.md` are
listed in `.git/info/exclude`, which git never commits, and the rules
the agents read go in `.osiris/OSIRIS.md`. `git status` is unchanged.

## The rules file

Init renders the general rules together with the project's own part.
It reuses an existing source or creates a starter at
`.osiris/project-rules.md` locally and `docs/project-rules.md` in a
tracked setup. Edit, add or remove rules there. Reviews and spot checks
hold the code to the rules your project keeps. For local edits, render
the source into the seat file before the next run:

```sh
ris rules --render .osiris/project-rules.md --to .osiris/OSIRIS.md
```

In a project set up with an older version, you can install the starter
with `ris rules --starter .osiris/project-rules.md` (or
`ris rules --starter docs/project-rules.md` for tracked rules), then
render it to the file your seats read. The starter command preserves
an existing source, including an empty one.

A repository that commits its agents' rules file, with rules of its own
beside those `ris` gives every project, keeps its own part in a file
and renders the rules file from the two:

```sh
ris rules --render docs/project-rules.md --to AGENTS.md
```

The file is the rules `ris rules` prints, then the project's part as
written, under a first line giving the command. Only you run it, since
a seat never writes its own rules, and you run it once: after that the
file is kept current for you. A seat merges a change to the project's
part (or, in the osiris repository, to the rules themselves) and
leaves the rules file alone, and `ris phase close` renders the file
again into the closing merge when it is no longer what the two render,
and says so in a line of its own. It finds the file by that first
line, so nothing is configured, and it renders only where it makes the
merge: with `merge_on_close = false`, or with the phase's work already
on the main line, you render and commit the file yourself.

Until the phase closes, the phase branch may hold a rules file that is
behind its sources: no check a seat runs reads it, so a change to the
rules never waits for you. To hold the main line to it, run the check
there:

```sh
ris rules --render docs/project-rules.md --to AGENTS.md --check
```

It writes nothing, anyone may run it, and it exits 3 with the first
line that differs when the file is not what the command would render.
The osiris repository's own `AGENTS.md` is kept this way, and its CI
runs the check on the main line.

## The configuration

`.osiris/config.toml` is the one file you write. It stays on this
machine and is never exported. `ris init` starts it with the three
seats above, each with only its role and `runner = "claude"`, and with
an empty `denylist`, which you fill before the first phase opens.
`docs/configuration.md` gives every key the file takes, with its
default and what it decides; the sections below say what the keys
change in the work.

## A seat's model, reasoning level and agent tool

`model` is passed to the agent tool as it is. Write a full name such as
`claude-opus-5-5` rather than an alias such as `opus`: the log records
what is written, and an alias moves to a newer model when one ships, so
runs on different days would not be comparable. Two seats may specify the
same model.

`reasoning` is the level the agent tool reasons at, in that tool's own
naming. Where a binding gives none, `medium` is passed: every run is
given a level chosen in the project, never the tool's own default or
your own settings for the tool, so a seat that ran at another level
before runs at medium until its binding gives one. For Claude Code the
levels are those of its `--effort` (`low`, `medium`, `high`, `xhigh`,
`max`), and a binding giving another is refused when the configuration
is read. For the OpenAI agent CLI the levels depend on the model, and
the level is passed as written, as its `model_reasoning_effort`. Each
run's start in the log records the level it was given, beside its
runner and model.

`runner` gives a seat's agent tool. `runner = "claude"` is Claude Code,
and a seat with no `runner` line is read the same way. One other is
built: `runner = "codex"` starts the seat on the OpenAI agent CLI, the
program `codex`, which `ris up` looks for on PATH before it starts
anything, as it does every seat's tool unless `[runner] preflight =
false` turns that look off. `model` is then a name that tool takes. `[runner] program` is
Claude Code's and is not read for such a seat; `[runner] write` and
`network` are, and so are the allow lists, which the hook that holds
such a seat reads (What holds a seat says how).

## What a seat may use: the allow lists

What a seat may use is its role's built-in list (reading, `ris`, and
for a writing seat edits, `git` and the project's checks) and what the
allow lists add, each entry in Claude Code's syntax: `Bash(command *)`
for a command, a tool's name alone for a tool. `[runner.allow]` `read`
is for every seat, `write` for every writing seat, and a role's name
for the seats of that role; a seat's own `allow_read` and `allow_write`
are for that seat alone, and `allow_write` on a seat that never writes
(an auditor or an advisor) is refused when the configuration is read.
Nothing is allowed that no list gives. A seat on the OpenAI agent CLI
reads files with shell commands, since that tool has no reading tools
of its own, and none is built in: until a command is listed for it
under read, `ris up` does not start it, says which it is, and gives the command
that lists the usual ones (`cat`, `ls`, `head`, `tail`, `wc`, `nl`,
`sed -n`, `rg`, `grep`), and the other seats start. A listed command is
allowed with any arguments, one that runs a program included (`rg
--pre`): the lists are a guardrail, and the sandbox is the boundary.

## Holding a seat back near its usage limit

A seat can be held back near its usage limit, so that the limit does
not fall in the middle of an item. Its binding's `hold_back` lists
usage windows, each by its agent tool's name for it, with a share
written as a percentage:

```sh
ris seat set rook --hold-back five_hour=90% --hold-back seven_day=40%
ris seat set rook --clear-hold-back seven_day
```

Once a window the seat's tool last reported is at its share or past it,
the seat finishes what it holds and takes nothing new: `ris claim`,
`ris decision follow` and an auditor's `ris audit` queue are refused to
it, giving the window, the share used, the threshold and the reset, and
done, merge, release, reviews, messages and decisions go on. It ends
its session, and the supervisor starts it again once the window resets;
`ris up` brings it up but does not start it before then, and says so.
A seat that holds back with an item in hand, claimed or finished and
not merged, is still started to finish it: when its merge is refused
or a check of it fails, as when nothing holds it back.
ris knows nothing of how large an item is, so past its threshold the
seat takes no item at all. Nothing holds a seat back unless it is set:
with no `hold_back` it claims until its tool stops it. The windows are
called what the tool calls them, and differ by tool and by model, so a
threshold is a seat's own: `ris status` shows the windows each seat's
tool last reported, with the names a threshold takes, and says of a
threshold whose window the report does not give that it has nothing to
be compared with. A value that is not a whole percentage from 0% to
100% is refused when the configuration is read.

Where the report comes from differs by tool. Claude Code writes its
windows in a run's output (`five_hour` and `seven_day` among them), and
ris keeps the latest as the run goes. The OpenAI agent CLI's output
gives none, so ris asks that tool's app server (`codex app-server`) for
them, from the process that follows the seat's run and outside the
seat's sandbox: as the run starts, and each time the seat hands an item
over, releases it or has it set aside. Its windows are `primary` and
`secondary`, each with its length. A command by which such a seat takes
new work waits up to 25 seconds for the answer that follows the item it
put down, so that it is held to that answer and not to the one before;
where none comes, the command goes through. Where the tool gives no
report (an error, or a version with no app server), the report before
is dropped, nothing holds the seat back, and `ris status` says that its
usage could not be read, with the tool's words. Only the latest report
of each seat is kept, under `.osiris/usage/`, and the log holds none.

## Letting seats read a documentation host

A seat checks for itself any fact it takes from documentation outside
the repository, and a seat on Claude Code reads a web page only from a
host a list gives. To let seats read one documentation host, add a read
entry in Claude Code's form for one host, `WebFetch(domain:HOST)`
(Claude Code's permissions documentation, code.claude.com/docs/en/permissions,
read 2026-12-15: "WebFetch rules use a domain: prefix and match against
the hostname of the requested URL"):

```sh
ris seat allow --add-read 'WebFetch(domain:docs.example.com)'
```

The entry is yours to add; a seat that cannot reach a host it needs
raises a setup fault saying which.

## Your own setup for the agent tool

`person_setup` says whether a seat's agent tool loads your own setup
for that tool. By default it does, on every tool: a seat on Claude Code
starts with your settings, plugins, hooks, MCP servers and skills, and
a seat on the OpenAI agent CLI with your `config.toml`. So a seat works
with what you have already chosen for the tool, and a hook or plugin of
yours acts on the seat's session too: one that rewrites a command's
output can hide work from it. `person_setup = false`, in a seat's
binding or in `[runner]` for every seat whose binding says nothing,
leaves your setup out. On Claude Code that is `--setting-sources
project,local`, `--strict-mcp-config` and `--disable-slash-commands`:
the login, the rules (`CLAUDE.md`) and osiris's own settings are still
read, and a project's own MCP servers and skills are left out with
yours. On the OpenAI agent CLI it is `--ignore-user-config`. What osiris
sets for a seat holds over your setup either way, since it is given on
the command line; but a `sandbox_mode` in that tool's `config.toml`
turns off the permissions profile that holds the seat, so `ris seat
start` refuses such a seat, gives the key, and says to set
`person_setup = false` for it or take the key out. `ris logs` lists at
the top of a Claude Code run the plugins and MCP servers it loaded; the
OpenAI agent CLI's output lists neither, and `ris logs` says so.

## Changing a seat's binding

A seat's binding is set without editing the file by hand, and each of
these leaves the rest of the file as it is, comments included:

```sh
ris seat add finch --role builder --runner codex --model gpt-5.5 --reasoning high
ris seat set finch --runner claude --model claude-opus-5-5
ris seat set finch --reasoning xhigh
ris seat set finch --person-setup false
ris seat set finch --default-model     # take the model out: the tool's default
ris seat set finch --add-read 'Bash(cat *)' --add-read 'Bash(rg *)'
ris seat set finch --remove-read 'Bash(rg *)'
ris seat allow --add-read 'Bash(ls *)' # for every seat, in [runner.allow]
ris seat name-runners                  # write runner = "claude" where a seat gives none
```

`ris seat add` writes a `runner` line on every seat it adds, `claude`
where no `--runner` is given. `ris seat set` changes one seat's lines,
from its next run, and `ris seat allow` the project-wide lists, adding
a `[runner.allow]` table where the file has none. `ris seat add`, `ris
seat set` and `ris seat allow` say so when a seat on the OpenAI agent
CLI still has nothing to read with. A seat written in another form than
its own `[agents.<name>]` table, one key a line, is refused with the key
to change by hand. A seat name is a pseudonym, never a real person's
name, and `person` is reserved.

A seat you run yourself, interactively beside the unattended ones, is
marked `start = false`. `ris up` gives it a worktree if it has none and
otherwise leaves it alone: it is not fast-forwarded, resumed or started,
and `ris down` does not pause it.

## Merging through a git server

For a repository merged through a git server's web interface, set
`merge_on_close = false` and, if the project's commit convention has no
room for them, `trailers = false`. The closing merge is then the
server's, and the phase stays open until it is made, so a failed build
or a reviewer's change there still has an open phase to take the fix:

```sh
ris phase review                       # gives the branch to push
git push origin phase/P-1              # yours to run: ris pushes and fetches nothing
# ...the pull or merge request is merged on the server...
git pull                               # on the main line
ris phase close                        # closes once the phase's work is on the main line
```

`ris phase close` reads only your local repository. It finds the
phase's work on the main line whether the server made a merge commit
or moved the main line forward (the branch's tip is in the main line's
history), rebased the commits (each has a commit there making the same
change) or squashed them (one commit there makes the branch's whole
change). Found, it closes the phase, records the commits on the main
line where the work starts and ends, and deletes the local branch.
Not found, it refuses, the phase stays open, and it says what to do
next. A merge it cannot recognise, such as a squash resolved by hand
on the server, you specify: `ris phase close --merged-at <commit>`, which
is refused for a commit that is not on the main line. `ris map P-n`
for a phase closed this way reads the recorded commits, so it does not
depend on the branch or on what the server called its merge.

To have `ris metrics` run to the push, set `record = "reflog"` under
`[push]` (it is `off` unless set). ris still reaches no
network: it reads git's own record of the main line's remote-tracking
branch, its upstream unless `remote` and `branch` under `[push]` give
another. When you next open a phase, it records once, for each closed
phase whose closing commit is on that branch, when the branch's reflog
shows the commit arrived, by a push from this checkout or a fetch, and
says so in a line. Where the reflog no longer shows when it arrived,
as for a phase closed long before you turn the key on, nothing is
recorded and `ris metrics` gives that phase no push, rather than a
time ris made up. A project whose pushes git does not show, or that
wants an older phase measured, records one by hand:

```sh
ris phase pushed P-1 --at 2026-12-17T10:00:00Z   # or now, without --at
```

After a squash or a rebase on the server, a seat's branch still holds
the closed phase's own commits, which are in the main line's history
nowhere. `ris up` for the next phase moves such a seat to the new
phase's branch when every commit of its own is a merged item of a phase
closed this way, since their changes are on the main line; its line
says so. A seat holding an item, uncommitted files, a running agent or
a commit that no closed phase carries is left alone, as before.

## Where worktrees go

Each builder's worktree goes where `worktrees` says: a path template,
relative to the main checkout unless absolute, in which `{repo}` is the
checkout's directory name and `{seat}` the seat's name. The default,
`"../{repo}-{seat}"`, puts it beside the repository. The template must
contain `{seat}`. A worktree placed inside the main checkout, such as
`".seats/{seat}"`, is added to git's local exclude file so the main
checkout stays clean.

## Checks

`.osiris/checks.toml` declares the project's checks, each a command that
passes on exit status zero:

```toml
[checks.test]
command = "cargo test --workspace"

[checks.lint]
command = "cargo clippy --workspace --all-targets -- -D warnings"

[checks.e2e]
command = "cargo test --workspace --test '*'"
when = "after-merge"
```

`ris init` starts the file from the project file it finds in the
directory it runs in, and says in what it prints which check it wrote
and from which file:

| project file   | the check `test` it writes |
| -------------- | -------------------------- |
| `Cargo.toml`   | `cargo test --workspace`   |
| `package.json` | `npm test`, which needs a `test` script under `scripts` in package.json |
| `go.mod`       | `go test ./...`            |
| `deps.edn`     | `clj -X:test`, which needs a `:test` alias in deps.edn that runs a test runner, as the Clojure CLI's guide sets one up |
| `project.clj`  | `lein test`                |

Where none of these files is there, or more than one is, it writes no
check, says so, and leaves a commented example in the file: nothing
says which tool such a project is built with, and ris does not choose.
An item takes its checks when it is added, so with no check declared
an item is held to none and is done only on attached evidence (`ris
done --evidence <file>`): add the project's own before the first item
is added. The check written is a starting point. To change it, edit
the `command` line in `.osiris/checks.toml`, or add a
`[checks.<name>]` table with a `command` for each further check.

`ris done` and `ris merge` run every check with no `when` line, as a
checks file that sets none has them all run. A check with `when =
"after-merge"` is left out of both, which say so in their output, and
is run by ris after a merge lands: the supervisor runs `ris after-merge`
on the head of the phase's branch, in a worktree of its own under
`.osiris/after-merge`, with no agent. Its checks run with `CARGO_HOME`
set to a cargo home of their own, `.osiris/after-merge-cargo`, which no
seat may write: the run is outside any sandbox, and cargo builds the
dependency sources it has unpacked in its home, which in the home the
seats share as a build cache a seat could have changed. The first run
downloads what the build needs into it. The closing checks of `ris
phase close`, which you run outside any sandbox as well, build with the
same home, as does the `[install]` build of your `ris`; `ris check` keeps the environment of whoever runs it. One
run of the checks after merges goes at a time, on the
newest commit, so the merges that land while one runs share the next.
Each run is recorded with the commit it ran on, and `ris status`, `ris
summary` and `ris phase review` say where each such check stands. Put
there the checks that are slow and that a merge seldom breaks, such as
the tests that run the program as a process; keep with the item the
ones a merge must pass.

So the phase's branch may hold a commit that fails such a check, until
the fix lands. A run that fails is recorded with the merges since the
check last passed, one of which is at fault, and the auditor is
started for it: it finds the merge, records a higher risk for its files
and sends its author the finding, or adds an item where no one merge
is the cause. `ris phase close` is refused while such a check has not
passed on the phase's last commit, saying which check, on which commit
it last passed, and that `ris after-merge` runs it now. The supervisor
does not run a check again on a commit where it failed, since nothing
has changed there; your `ris after-merge` does, so a failure that was
not the code's (a test that timed out under load, a checkout that
failed) is cleared on the same commit. And the closing
merge runs every check, these with the rest, so the main line receives
only a tree on which every check passed.

## Tools

`.osiris/tools.toml` declares the project's tools: commands a seat runs
by name through `ris`, for the work its allow list does not reach, such
as timing a program. A seat's allow list holds `ris` and little more,
and allowing it an interpreter on any script would let it run anything;
a tool is one named command instead, which you declare. Each is a name,
a `command`, a line `about` saying what it is for, and, for a tool that
changes no file at all, `reads_only = true`. A tool that builds is not
one: a build writes its target directory and runs the tree's build
scripts. A tool whose command runs a file of the repository (a script)
gives it in `runs`, as a path from the repository's root. This
repository's `test-starts` builds the test programs, so its declaration
has no `reads_only` line, and it runs a script:

```toml
[tools.test-starts]
command = "bash tools/test-starts.sh"
about = "times each test program's first and second start; arguments go to cargo test --no-run"
runs = ["tools/test-starts.sh"]
```

`ris tool` lists them, and `ris tool <name> [arguments]` runs one in
the caller's worktree, with the arguments after the command, each as one
word the shell does not read, and prints what it printed; a tool that
exits other than zero fails with what it printed. It runs as a child of
the `ris` the seat ran, so inside the seat's sandbox. Every role may
list the tools; a lead and a builder may run any, and an auditor and an
advisor only one marked `reads_only`. Nothing is built in: a project
with no tools file has no tools. `ris init` writes the file with a
comment on what a tool is and one example entry, commented out, so a
new project declares none until you take the comment marks off an
entry. Keep the command a program or a script
in the repository, so that it is reviewed and merged like any other
change. The command runs the worktree's copy of what it runs, so `ris`
refuses a seat the tool while a file listed in `runs` differs in its
worktree, committed or not, from the branch merges land on (the
phase's branch), giving the file: a change to a tool's script runs
through `ris tool` once it has merged. An auditor and an advisor have
no worktree: they run in the main checkout, which stays on the main
line until the phase closes, and cannot bring it forward. So `ris`
holds such a seat to the branch the main checkout is on, and not to
the phase's branch: it runs a script as that branch has it committed,
which is the copy from before the open phase where the phase changed
it, and is refused the tool only while the file there is changed and
not committed, or missing, as a script the open phase added is until
the phase closes. The refusal tells it to go on without the tool, since
it cannot change the file. Run in another seat's worktree, such a seat
is held to the same branch, the main checkout's, and not to the one
that worktree is on: a script committed there and not merged is
refused it, and the refusal tells it to run the tool in the main
checkout. `ris` does not read the command
to find the files it runs, so a file `runs` does not list is not
checked. You, running `ris tool` yourself, run the worktree's copy. A seat may not write `.osiris/tools.toml`, as it may not write
the checks file: a seat that could declare a tool could run anything
as one. A seat that lacks a tool asks for one with `ris item add`.

## The four steps

Once the harness is declared, the work runs in four steps, each yours:

1. **Open a phase**: `ris phase open`, and load its items.
2. **Bring it up**: `ris up`; the seats work until nothing is left.
3. **Review**: `ris phase review`. It shows the phase's state as `ris
   summary` does, walks every decision queued while the phase ran as
   `ris decide` does, then lists the change set ranked by risk, as
   `ris map --list` does, and records the review at the tip of the
   phase's work. It may be run at any point while the phase is open,
   on what has merged so far.
4. **Close the phase**: `ris phase close`. It refuses a phase whose
   work has moved since it was reviewed (an item merged, or a commit
   landed on its branch), and cites the review; `ris phase close
   --unreviewed` closes without one. It also refuses while a review of
   the phase that the configuration's reviews line asks for has not
   been done by an auditor (The reviews a close asks for),
   unless the close skips it, and while a check that runs after merges
   has not passed on the phase's last commit. Once closed, the phase's change set
   stays readable with `ris map P-n`.

There is no check-in in between. A seat that needs a judgement only you
can make queues it as a substantive decision: its item is set aside and
the seat takes another, so nothing raised while the phase runs stops
it. Every queued decision is put to you once, at review.

The commands of a first phase, from the init to the close, in order:

```sh
cd your-repo && ris init --local         # nothing tracked changes
# .osiris/config.toml: the denylist, the seats (a lead, a builder and an auditor to start), what agents may do
ris phase open "the goal"               # 1. branches phase/P-1 from main; --branch names it
ris item add "a task"                    #    or: ris import backlog.toml
ris up                                   # 2. worktrees, then every seat's agent
ris ui                                   #    one window on the work, left open: its progress, the phase's map, your latest leap, the backlog, the decisions waiting (taken there by a key) and taken, and the metrics, kept current
ris phase review                         # 3. review: the phase, each queued decision, its changes ranked by risk
ris map                                  #    and what the phase did to the code: the window's Map view, or a page in the browser
ris map main..feature                    #    or any git range, in any repository: Rust, TypeScript, Go, Clojure
ris leap                                 #    your own spot check: places in the code drawn at random, to read and answer
ris down && ris phase close              # 4. merges the phase; the rest carries over
```

## Your steps, counted

What you do in a phase is counted from the log by kind
(`crates/ris/src/steps.rs` holds the one table), each step in the phase
open when it was taken:

| Kind | Your steps |
| --- | --- |
| Process | opening the phase, a seat's first start in it, the review, the close |
| Decisions | each decision you take |
| Corrections to the plan | `ris item supersede`, `ris item retire`, refusing a seat's request to retire an item, `ris item bring-in`, `ris item phase`, `ris item depend` |
| Unsticking | a seat started again in a phase it has already run in, `ris seat pause` and `resume`, releasing an item a seat holds, `ris seat add`, `set`, `allow` and `name-runners`, `ris action done` |

The first two kinds are what the four steps ask of you; the last two are
work the harness or the plan left to you, the numbers to bring down. A
tag, a dependency or a release by a seat or the advisor is not counted
as yours. Nor
is pausing seats before a close (`ris down`, then `ris phase close`)
when they stay paused across it, or resuming them in the next phase
(`ris up`): that is how a phase closes, and no seat was stuck. Each
decision you take is counted, too, by how you answered it: the
recommended option, another option offered, or an answer of your own,
which says how often the options put to you missed what you wanted.

## Opening a phase and loading the work

```sh
ris phase open "the goal"              # creates phase/P-1, and a docs item for it
ris item add "a task"                  # held to every check; --check gives some
ris item add "a review" --no-checks    # done on attached evidence instead
ris import backlog.toml --dry-run      # a backlog file: validate,
ris import backlog.toml                # then import
ris item bring-in I-7                  # an unstarted item from the backlog, into this phase
ris item add "later" --phase P-2       # planned for a phase not open yet
ris item phase I-7 P-2                 # the same for an item there already; `none` untags it
ris item add "next" --depends I-7      # not offered to a seat until I-7 has merged
ris item depend I-9 --on I-7           # the same for an item there already
ris item retire I-7 I-8 --reason "..." # out of the work for good, with nothing to replace them
```

Every phase gets an item to bring the docs up to date, and `ris phase
close` waits for it (turn it off with `docs_item = false`). The
osiris-onboard skill (`ris skill osiris-onboard` prints it) drafts the
import file from an existing project's backlog. Before it reads any of
the project's code, it asks you what constraints the project works
under (whether agents may work on the code at all, where the code may
be hosted, processed or sent, how the work must flow, what may be
committed), and stops if agents may not work on it. It drafts your
answer, none included, under a heading of its own, and once you approve
it goes into the project's own part of the rules, so every seat reads
it on every run: appended to the source the rules file is rendered
from (`.osiris/project-rules.md` for a project set up with `--local`,
or the file `ris rules --render` reads where the rules file is
committed), never to the rendered file, and you render the rules file
again with the command on its first line. It changes
no setting itself; where a constraint needs one, it gives the setting
in `.osiris/config.toml` for you to make.

## Skills

The skills osiris ships are compiled into `ris`, so a seat on any agent
tool reads one the same way, whatever its tool has loaded: `ris skill`
lists them with what each is for, and `ris skill <name>` prints one.
The command reads no state, works outside a project, and every role
may run it.

For your own sessions, and a seat whose binding loads your setup, `ris
skill --install` writes the skills into the user skills folder of each
agent tool it finds on PATH (`~/.claude/skills` for Claude Code,
`~/.agents/skills` for the OpenAI agent CLI), replacing the folders of
their names and leaving every other alone; `--check` added says what
it would write and writes nothing. For a tool it does not find it
writes nothing and says so. Unlike listing and printing, it runs
in a project, since the project's configuration gives each tool's
program. Where a skill's name in a tool's folder is held by something
that is not a folder, such as a file of your own, the install leaves it
alone, writes the rest for every tool, and fails saying which, for you to
move aside. Run it again when the skills change: `ris up` says, in a
line, when a tool's folder is behind.

Three of the skills go over a change set, a range of commits read with
git: a phase's whole change (`git diff main...phase/P-1`), or one
commit. The review (`ris skill osiris-review`) looks for defects, and
reports each with where it is and the input or state that shows it.
The simplify pass (`ris skill osiris-simplify`) looks for code that
repeats what the project already has, can be said more simply, does
needless work or sits at the wrong level, and reports each with what
to do instead. The security review (`ris skill osiris-security`)
follows what comes from outside the program to where the change uses
it, and looks at what the change does with secrets, what it newly lets
a caller do, what it sends out of the machine and each dependency it
adds; a finding says where it is, the input that reaches it and what
follows, and never holds the secret it is about. All three hold the
change to the project's rules file, cite no tool of one agent tool,
and cite only commands a writing seat and an auditor may run, so
either follows them on any agent tool. They are what an auditor looks
for in the code; a writing seat may run the simplify pass over its own
change before `ris done`.

One skill is about what reaches you. A seat writes a decision it puts
to you as `ris skill osiris-decide` says: it checks the facts first,
asks one thing in one sentence, says for each option what you will see
happen, and opens the case with what is asked and what happens today.
`ris` holds a seat to the part of that a program can check. A
substantive decision is refused as it is raised (`ris decision raise
--substantive`), and as it is written again (`ris decision rewrite`),
where its question is more than one sentence or has more than one
question mark, or where the question or an option holds the id of an
item or a decision, the path of a file, or a name from the code (a
word joined with an underscore, or one holding `::` or `()`). A case
is refused as it is attached (`ris decision explain`) where its
summary does not say what happens today, in that word, or an option
has no point for or against. The refusal lists each point failed with
the field that fails it, and the skill. A decision you raise yourself
and a mechanical decision are not held to it, and nor is a decision
loaded by `ris import`.

## Items and phases

Seats work only the open phase's items. An item's phase is a tag: the
open phase, a later one by its number, or none, which is the backlog.
An item added while a phase is open is that phase's unless `--phase`
says otherwise; one added with no phase open has none; and one left
unmerged when its phase closes loses its tag. A seat's `ris ready`
shows the open phase's items and nothing else, and `ris claim` refuses
any other, giving the command that brings it in. Your own `ris ready`
lists the open phase's items first and the rest after them.

Planning needs no open phase. `ris item add --phase P-n` and `ris item
phase I-n <P-n|none>` tag an item nobody has started, and `ris
summary` with no phase open lists what is tagged for the next one.
`ris phase open` opens with those items in it and lists them; with
`--move-on` it moves their tags to the phase after instead. Tagging
for a later phase is yours and an advisor seat's; a lead, builder or
auditor adds only to the open phase or to the backlog, and moving an
item into or out of the open phase (`ris item bring-in`, or `ris item
phase`) is yours alone. The item keeps the phase it was added in for
that phase's report, so a phase's tally counts the items added while
it was open and does not change when one of them is tagged elsewhere.

## Bringing the seats up

```sh
ris up                                 # make it so; safe to run again
ris status                             # where each seat is, what it holds, what it last did
ris logs rook --follow                 # what rook is doing
ris logs -f                            # every seat at once, each line prefixed with its seat
```

Before it starts any seat, `ris up` checks that the writing seats can
run the project's checks: each check's program is on your PATH, which
the seats inherit, and the build tools a check references (cargo, npm, pip,
uv, go) may write their caches and reach their registries under
`[runner] write` and `network`. Anything missing is listed with the line
that allows it, and no seat starts until it is fixed. `ris phase open`
says the same, so you can fix it first. The check reads the
configuration and does not run the build; a tool it does not know is
not checked, and `preflight = false` turns it off for a build that
needs none of it (vendored dependencies, say).

The same look covers the agent tool each seat it is about to start runs
on. A seat whose tool's program is not found (a bare name on your PATH,
a path where it says) is listed with what to do, by tool. For Claude
Code: install it, or give its path as `program` under `[runner]`. For
the OpenAI agent CLI, which is looked for on PATH as `codex` and for
which `[runner] program` is not read: install it so that `codex` is on
PATH, or take the `runner` line off the seat. Claude Code, run as the
program `claude`, is also asked whether it is signed in, with `claude
auth status`, once for all its seats and with no session started; where
it answers that it is signed out, each seat on it is listed with the
command that signs in, `claude auth login`. A tool that cannot be run,
or gives no answer within ten seconds, is not listed, and the seat's own
start shows what is wrong. Nothing is asked of a program given as
`[runner] program` under another name, which stands in the tool's
place, nor of the OpenAI agent CLI: no command that reports its sign-in
is confirmed for it, so a signed-out `codex` is found when its seat
fails to start. `preflight = false` turns this off with the rest.

A seat that meets a missing permission while it works reports it with
`ris seat fault "..."`, and takes another item. That is a fault in the
setup, not a decision: `ris status` shows it under the seat until its
next run, and you fix the configuration and run `ris up <seat>`. A
seat gives the item it was working with `--about I-n`; once that item
merges, the fault no longer holds the seat back, and the supervisor
starts it again when there is more for it, as for a fault that passed
by itself (a check that failed once and passed on the next try).

`ris up` compares the file with what exists and does only the
difference: a worktree for each builder that has none, each idle
worktree behind the phase branch fast-forwarded to it, paused seats
resumed, and each seat whose agent is not running started in the
background. Run it again after any change to the file; with nothing to
do, it says so.

## What `ris status` shows of a seat

For each running seat, `ris status` shows what its agent last ran or
said and how long ago its output last changed. A seat quiet for longer
than `[runner] quiet_after_seconds` is marked possibly stuck; `ris logs
<seat>` shows where it stopped. While the work of a seat's `ris done`
or `ris merge` runs, its agent waits on the command and says nothing,
so the seat is not marked from its quiet. `ris status` shows the check
that work is running instead: for `ris done` or for the merge, how long
it has run, how long it usually takes (the median of that check's
passing runs of the same kind in the open phase, and how many runs that
is), and the other seats running the same check at once, which slow
each other. The seat is marked possibly stuck once that check has run
longer than `[runner] check_stuck_multiple` times its usual length
(3 unless set), and never where the check has no passing run in the
phase to go by. The window `ris ui` opens says the same on the seat's
row. For a seat that has run and is not
running, it says why it stopped, beside the seat: nothing left to
claim, work ready for it (its run finished holding nothing while the
open phase has items it could claim, which it lists, with `ris logs
<seat>` to see why and `ris up <seat>` to start it again), finished
with an item in hand, paused by the person, a setup fault, the agent
tool's usage limit (with the time it resets, when the tool says), cut
off before the agent tool reported a result (killed, or the tool did
not start), a service its agent tool could not reach, or another error
the agent tool reported, read from how its last run ended. Beneath that it shows the last line of the run: the start of
what the seat last said, in quotes, or what it last did. It says too
whether anything starts the seat again: a seat that waits for more
starts again by itself while `ris up`'s supervisor runs; any other
stopped seat is started again by nothing but the command it gives.

## A seat stopped on a usage limit or an unreachable service

If a builder hits a usage limit, the claim and uncommitted edits stay
with the builder. Where its agent tool says when the limit resets as a
time that specifies one instant (Claude Code does; a reset given as a
clock time with no date or no zone does not), the supervisor starts
the seat again once that time comes, while `[runner] wait_for_work` is
on and the phase it stopped in is open, and `ris status` and `ris
summary` say when, in UTC. A pause, or a start of the seat that failed,
since the stop leaves it to `ris up`. Otherwise
they say to start it after the reset: run `ris up <seat>` then. On
restart it reads `ris inbox` and continues from its worktree.

If a seat's run ends because its agent tool could not reach its
service (the network was down, or the machine woke without one), the
claim and uncommitted edits stay with the seat as well, and `ris
status` shows that end. While `[runner] wait_for_work` is on, the
supervisor starts the seat again a minute later. ris does not test the
network itself: the new run is the attempt, since only the agent tool
knows how its service is reached. A run that cannot reach it ends the
same way, and the next start waits twice as long, up to thirty minutes
between starts. After 25 such runs in a row, which is ten hours of
waiting, nothing starts the seat by itself; `ris up <seat>` starts it,
and its attempts begin again. `ris status` and `ris summary` say when
the next start is, in UTC. Claude Code's runs are read this way; a run
of the OpenAI CLI that could not reach its service is shown as an
error, and is started again with `ris up <seat>`.

The edits it had not committed are also kept where another seat can
reach them. When the run ends on the limit with an item claimed, or
with one the builder finished whose merge was refused, which it was
rebasing or putting right, ris
commits what the builder had committed and its worktree's changed and
new files to a branch named for the item, `checkpoint/I-n`, and leaves
the builder's own branch and worktree as they were. `ris status` shows
the branch under the seat, and so do `ris show I-n` and the brief of a
seat that claims the item after a release (`ris release I-n`), which
takes the work from it with `ris checkpoint take I-n`, run in its
worktree: the work is put there uncommitted, and the log records that
the worktree holds it. The
commit is ris's and no item's, so it is never merged; the next
checkpoint of the item replaces it, and the branch is removed when the
item merges, is retired or is superseded. An item handed over with no merge refused since has no
checkpoint: its commit stands on the builder's branch. A checkpoint is
not made where its commit would fail the
scan a merge runs, and `ris status` then says why. Where the limit fell
in the middle of a rebase, the checkpoint holds the builder's branch as
it was and says that the unfinished rebase is left in the worktree.

By default the item waits for its builder, however long the limit
takes to reset. To have another seat take it instead, set a length in
`.osiris/config.toml`:

```toml
[runner]
pass_on_after = "2h"   # or "30m"; "off", the default, never passes an item on
```

With a length set, when a builder's run ends on its usage limit and the
limit resets further off than that, or its tool gave no time, ris
returns the item to ready. Any seat of the item's role can then claim
it, as it claims any item; a seat that was waiting for work is started
again by the supervisor. Since a limit belongs to an account with a
tool and not to a seat, the seat that takes it is in practice one on
another tool. Its brief cites the checkpoint and gives a note of where
the work stood, made by ris and by no agent: the check runs recorded
for the item, the files the checkpoint changes, and the last of the
builder's own words in its run. It says to start from the checkpoint
with `ris checkpoint take I-n`, which squashes the checkpoint's work
into the seat's worktree, so the item still lands as one commit, and
records that the seat took it in. A checkpoint ris later makes of that
worktree then holds the earlier work in its own tree; one made of a
worktree that never took the earlier checkpoint in keeps it as a
second parent instead, and the command takes that one in as well. The
builder the item was taken from has its worktree put
back on the phase branch, its unfinished work being in the checkpoint,
and finds a handoff in its inbox at its next start saying so. ris
passes an item on only where it can do all of that without loss: where
the checkpoint at this stop holds the whole worktree (not one left with
an unfinished rebase), where every item the builder holds is a claimed
item that can go (not one done and waiting to merge, whose commit is
on the builder's branch), and with phase branches on. Otherwise the
item stays with the builder, as with the key off.

## A seat's loop and the hand-over

A seat has in hand the items it claimed and the items it finished that
have not merged. `ris status` shows a seat on a done item as holding
it, `done, not merged`, and the seat's `ris inbox` shows the item with
what it needs next. A seat finishes what it has in hand before it claims
another.

A seat's loop is: claim, work, commit once with the item's trailers,
then `ris done`. `ris done` hands the item over and returns at once,
and the seat ends its session; it runs no `ris merge`. ris then runs the
item's checks on that commit and, when they pass, its merge when its
turn comes, with no agent running; a check that passed on the commit is
not run again where the tree that lands is the same. `ris status` shows
a handed-over item with where it stands: its checks running, its merge
in the line, or merging. If a check fails or the merge is refused, the
supervisor starts the seat again with the failure first in its inbox;
the seat fixes it, changes its one commit and runs `ris done` again. If
the merge lands, the seat is started again when there is more for it
to take. A seat is not started while its hand-over's work runs. `ris
merge I-n` stays for you, and for an item done before this loop: it
puts the merge in the line and returns at once.

## The supervisor, and what starts a seat

The seats are started by the supervisor, one process for the project
that `ris up` starts in the background where none is running. It is
not an agent: it follows the log and starts seats by fixed rules, and
it is the only thing that starts them. `ris up` records which seats you
brought up and the supervisor starts each; a start that fails before
its run is recorded as a setup fault of the seat, which `ris status`
shows, and is not tried again until you run `ris up` again. Where a
seat's run ends with its process gone (killed, or the machine
restarted), the supervisor records the stop.

A seat whose run finishes normally does not wait for you to start it
again. While the phase is open, `ris status` says the seat is
waiting and for what: an item to claim or a decision to follow up for
the lead and the builders, a decision to follow up for an advisor, an
item to review for an auditor. Once there is such work that was not
there when the run ended, the supervisor starts the seat again in a
fresh session; work the seat stopped beside, which it could not take,
does not start it, so it is never started in a loop. A seat started
again for new work while it holds an item reads in `ris inbox` that it
finishes that one first; `ris up <seat>` starts it at once.

A seat that stopped with an item is also started again when what that
item waits for comes: for an item it finished, its merge refused; for
an item set aside on a decision, the decision taken; for one set aside
on another item, that item merged; and for any of them, a message about
it or to the seat. `ris status` lists these beside the seat. A seat
that stops with an item in hand its run did not start with is started
again at once for it, once: the run started for it holds the item from
its start, so stopping with it again does not start the seat again
until one of those comes. The wait ends when the phase closes,
when the seat is paused, when a start of it fails before its run (a
setup fault, which `ris status` shows), or with `ris down`, and only
`ris up` starts the seat again; a run that ends on a usage
limit, a setup fault or a pause is not followed by this wait for work
(what starts a seat again after a usage limit, or after a service it
could not reach, is under A seat stopped on a usage limit or an
unreachable service). Set
`[runner] wait_for_work = false` for one run per `ris up`. `ris seat
start` is one run, in the foreground.

## Keeping the machine awake

A machine left alone sleeps for want of input, and a sleep cuts the
work in the middle. So while a seat's run goes, and while ris runs the
checks and the merge of an item handed over or the checks after a
merge, ris holds the system's own guard against idle sleep: on macOS
the `caffeinate` tool, started for the process doing the work and
ending with it. `ris up` says that it does, and on a system ris has no
guard for it says that the machine is not kept awake; `[runner]
keep_awake_with` gives a program to run as the guard there, with the
arguments `caffeinate` takes (`-i -w` and a process id). Set `[runner]
keep_awake = false` to leave the machine to sleep. The guard is against
idle sleep and nothing else: a sleep the system begins for another
cause, a closed lid among them (the system's power log calls it
Clamshell Sleep), is outside it. Seats stopped that way are started
again with `ris up`.

Closing the lid or losing the network while the seats work loses
nothing finished. `ris status` shows at once which seats no longer run,
and says so where nothing is left to start them again; `ris up` starts
them again, each with what it had in hand, and a cut hand-over is
asked for again with `ris done`. A hand-over cut in the rebase before
its merge leaves that rebase unfinished in the seat's worktree, and
`ris done` run again aborts it first.

## When the supervisor runs and stops

The supervisor keeps nothing of its own: killed and started again with
`ris up`, it carries on from the log. It exits when it has no action
to take, no seat is due, the merge queue is empty and no after-merge
checks are running. A seat still needs the supervisor if the log shows
a running session, the seat is idle after being brought up, it is
waiting for more work, or ris is still running its work. When the last
builder stops after `ris done`, look in `ris status` for the item's
checks and merge. These run without an agent and keep the supervisor up.
Once the merge lands, check the after-merge results and the auditor's
phase reviews there. `ris status` says whether the supervisor is
running, and `ris summary` says so where it
is not while a seat is due to run, since nothing is started then; `ris
up` brings it back. What the supervisor prints is kept from one start
to the next in `.osiris/runs/supervisor.out`, cut to its newest 256 KiB
when it is started, so that one which ended without recording its end
can still be read: `ris status` then says that it ended with no record
and shows the last ten lines it printed. When a newer ris is installed
while it runs, it hands itself over to that one on meeting an event
that holds what only the newer one knows.

## A run's model and what it used

Beneath each seat, `ris status` shows the agent tool that runs it,
whether with your own setup for that tool, the reasoning level its next
run is given, and the model its binding in `.osiris/config.toml` asks
for. A seat whose
binding gives no model runs on the tool's own default. Claude Code
gives the model in its output, and `ris logs <seat>` shows it at the
top of the run, beside what the binding asked for where they differ.
The OpenAI agent CLI's output gives no model, so for a seat on that
tool with no model in its binding the model is recorded nowhere: give
one in the binding to know it.

When a seat's run stops, `ris` records what it used, as its agent tool
reported it: the tokens by model (input, output, cache read and cache
write), the spend where the tool gives one, and the run's turns,
messages, tool calls and largest prompt. `ris logs <seat>` shows it
at the top of a stopped run, and `ris status --json` gives the latest
run's as `last_run`. A count the tool does not report is shown as not
known, never as zero: the OpenAI agent CLI reports no spend, and a run
that ended with no closing report has no output tokens. The run's
tokens are also given to the items it worked, from each claim that
succeeded to the merge or release that ended it, and `ris show I-n`
lists an item's by seat and model: those exactly its own, and those
used across its work and other work, which are given to no item. A
run's recorded use never holds its stop back: a model name `ris` may
not record is left out, and its numbers kept.

## The window on the work: `ris ui`

`ris ui` shows the work while the seats do it, in a window that keeps
itself current. The window is yours alone. It needs a `ris`
built with its `window` feature (The map says how); one built
without says so, and `ris summary` and `ris status` show the same in
the terminal. Nothing listens on a port: the page asks the window for
its data, and the window answers from the store, which it only reads.

`ris ui` starts the window and gives you the prompt back;
the window stays until you close it, across `ris up` and `ris down`
and from one phase to the next. A project has one: `ris ui` while it
is open says so and opens no second, and one that was killed leaves
nothing to clear. The window writes its process ID to `.osiris/ui.lock`.
The file can remain after the window closes. A new window can start
as soon as the operating system releases the lock.

The window opens on its Progress view (`--view map`, `--view leap`,
`--view backlog`, `--view decisions` or `--view metrics` opens it on
another): the phase
and its state in one line, its items as
the summary draws them (click one, or press Enter on it, for what it
waits on, its failed checks and its events), each seat running or
stopped and why, the decisions waiting for you, failed checks, and the
latest events. What changed while you looked away (an item's state,
seat, what it waits on or who audited it, and new events) is marked
when you come back. Each redraw keeps your place: where you scrolled
to, the items you opened, and the row the keyboard is on. The header
says when what you see was built; if a look at the work fails it says
why, and if nothing newer arrives for a minute it marks the page stale,
since the window has stopped following: close it and run `ris ui`
again.

The same window has a second view, Map: the map of the open phase, as
`ris map` draws it, kept current. `ris map` at a terminal, for the
open phase, opens this window on that view, or says it is open; the
map of a git range or an earlier phase is fixed, and still opens as a
page of its own. The bar at the top moves between
the views (click one, or press the left or right arrow, wherever you
are on the page but in a field or in a box the arrow scrolls sideways,
such as a diff with a long line), and the page's address keeps which is
shown. Beside the views, on every one of them, the bar marks where the
supervisor stands, which is what starts the seats: a filled circle in
the colour of a running seat while it is up; an open circle, in the
quiet colour, while it is down and nothing waits for it; and a
triangle, in the colour of a stopped seat, while it is down and a seat
is due or has work in its queue, or it ended with no record or with an
error. Rest the pointer on the mark for the line `ris status` prints of
the supervisor, with `ris up` as the next step where it is down. The
Decisions tab carries, on every view, how many things wait on you: the
decisions queued for you and the open requests to retire an item,
counted together, in the colour of the triangle. Rest the pointer on
the tab for how many of each; where nothing waits it carries no count.
The map is drawn again when a merge moves the phase's branch or an auditor
records a risk judgement, and for nothing else; a redraw keeps your
place where the new map still has it: the file picked and where its
diff is scrolled to, the rows you expanded, and which of the list, the
graph and the calls you were on. A line at its top says what is drawn:
the commit, the item whose merge put the branch there and when, and
when a judgement was last taken in. If a look at the work fails, or
nothing has looked for a minute, the line says the view is not current
and why. With no phase open the view says so.

The third view, Leap, shows your latest leap in the open phase. `ris
leap` draws places in the code at random, as the auditor's spot check
draws them, and at a terminal opens this window on that view, or says
it is open; `ris leap --list` prints the same places and opens
nothing. The view shows one place at a time: where it is, what last
changed it, its file's risk and whether a spot check drew it, in the
words the printed leap has, beside its code, coloured as the Map
colours a diff. `n` and `p`, or the two controls, step through the
places, and the page's address keeps the one shown. You answer the
place shown in the view: `k`, or its control, says nothing is wrong
there, and a line typed, which `w` goes to and Enter sends, says what
is, with the phase item it bears on beside it where the phase changed
the place. The window's process records the answer as `ris leap
--nothing-wrong` and `ris leap --answer` do, as whoever opened the
window: that nothing is wrong is recorded for the place, and a line
adds an item. The view then shows the next place, and says what was
recorded with what a spot check found at the place answered, which is
not shown before. Each place also shows the two commands, for a
terminal. With no leap drawn in the open phase the view says so.

The fourth view, Backlog, lists the items outside the open phase: those
tagged for a later phase, under that phase, then those in no phase,
each drawn as the summary draws its tree, with whether it is ready or
what it waits on. A line at its top counts them. Click one, or press
Enter on it, for its whole goal, what it depends on and the command
that brings it into the open phase (`ris item bring-in`); the window
changes nothing itself. It is kept current from the log, and a redraw
keeps the items you opened, where you scrolled to and the row the
keyboard is on. With no phase open, the items tagged for the next one
are listed here as well as under Progress.

The fifth view, Decisions, has two lists: the decisions waiting for
you to take, the oldest first, and, for reading back over what was
decided and why, every decision taken, in every phase, the newest
first. A line at the top counts each list. Each list is under a
heading for the phase that was open when a decision was raised (those
waiting) or taken. The view opens on the waiting list when a decision
waits, and otherwise on the decisions taken; a control above the lists
shows either, with how many each has, and `l` goes to the other list
and back to the decision you left there. Three filters narrow the
decisions taken
together: the kind (mechanical, substantive or both), the phase (one
phase, the decisions taken with no phase open, or all) and who took it
(you, one seat, or anyone); beside them, how many are listed out of how
many there are. Press `f` to reach the filters, and Tab between them.
Beside the list it shows one in full, in the same form in either list:
whether it was mechanical or substantive, the item it is about, the
question, who raised it, the options with the recommended one marked,
and the case
attached with `ris decision explain`, as `ris eli5` gives it. A
decision taken has the option chosen marked (or the answer given
outside them), who took it and when, and the rationale. A decision
waiting has when it was raised and the commands that answer it in a
terminal (`ris decide D-n --choose`, `ris decide D-n --other`), and
you can take it in the view: a digit, or its control, picks the option
of that number, and `o` an answer of your own. Nothing is recorded by
the pick. The view then shows the answer picked in full, with a field
for your own answer where you picked that, and a field for the reason:
Enter in the reason takes the decision, with no reason where the field
is empty, and Escape leaves it. The window's process records it as
`ris decide D-n --choose` and `ris decide D-n --other` do, as whoever
opened the window, and the view says what the command says, or its
refusal, which keeps what you picked and typed. Once taken, the view
moves to the next decision waiting, so a run of them is answered from
the keyboard, and the decision moves to the decisions taken. A
decision you sent back to be written again is listed in the view as sent back, with what you found unclear, and not as
waiting. A text
removed from the log reads `[text removed]`. Click a decision in the
list, or press `n` and `p` for the next and the previous one listed
(the bar lists the keys while the view is shown); when a filter leaves
out the decision shown, the first listed is shown. The page's address
keeps the filters and the decision shown, and with it the list, so the
page opens as you left
it, and a redraw keeps them and where you scrolled to. There is no
search: the list is read through.

The sixth view, Metrics, shows what the work cost and how it went, as
`ris metrics` gives it. Across its top, a table reads one phase
against another: for every phase, the open one first and marked, how
many items it opened with, how many were added to it, how many merged,
how many are still in the work, the merges for each item it opened
with, the reworks for each item merged and the longest chain of
reworks. Below it, it lists every phase, the newest first, and
opens on the open phase, or on the last closed one where none is open.
Click a phase in the list, or press `n` and `p` for the next and the
previous one, to show it. For the phase shown it opens, as `ris metrics
P-n` does in the terminal, with what the phase cost, each figure with
that of the phase before beside it: its spend, the spend, the runs and
the writing seats' agent time for each merged item (the runs count
every seat's, the agent time only the lead's and the builders'), the
spend for each thousand lines merged, whose spend it was by model and
by seat, the share of its tokens that were cache reads, how the cost of
its tokens divides between the kinds of token at the prices you give
(Prices for the cost by kind of token), and how many of its runs ended
on a usage limit, by seat. A
figure that some runs or merges do not record is given for the rest,
with how many it leaves out; a merge made before `ris` recorded the
lines a merge changed records none; a run that ended before `ris`
recorded whether a run ended on its usage limit is left out of that
count unless its stop recorded when the limit resets. Then it gives its
sums: tokens and spend by model and by seat, the runs and their sizes,
the times to ship summed over its items, failed checks, refused merges
and findings, rework within the phase and after it, decisions raised
and taken by class, your steps by kind, and the reviews done and
skipped. Then it gives a row for each of its items with that item's own
numbers. Time to done runs from adding an item to the latest time its
checks passed and ris recorded it done. Time to merge runs from adding
it to its merge. Two items worked in parallel can cover the same hours,
so their times can add up to more than the duration of the phase. Each
number has its unit beside it: a time in hours, minutes and seconds, a
spend in dollars, and the exact number in the cell's tooltip. What
`ris` cannot measure reads "not known", with why. The page's address
keeps the phase shown, and a redraw keeps it and where you scrolled to.

## Prices for the cost by kind of token

One of the opening figures of `ris metrics` needs prices from you: how the cost of the
phase's tokens divides between the kinds of token (input, output, cache
read and cache write). A run's usage report gives its tokens of each
kind and one spend for each model, so the log holds no price for a
kind, and ris has none of its own. Give them in `.osiris/config.toml`,
one table for each model, by the model as `spend by model` lists it, in
US dollars for a million tokens, all four kinds:

```toml
[prices."model-name"]
input = 1.00
output = 5.00
cache_read = 0.10
cache_write = 1.25
```

The numbers above are an example and no model's prices; put in what
your provider charges. With prices given, the line has the form `cost
of the tokens by kind: input A%, output B%, cache read C%, cache write
D% of $X priced by [prices], not of the spend reported, over N
run(s)`, with a figure in place of each letter: the shares are of `$X`,
what the phase's tokens cost at your prices, which need not be the
spend the tool reported, and `N` is how many of the phase's runs
reported a count of every kind of token. A run that did not is left out
of the shares and of `$X`, and the line then goes on `, and M more
reported no count of every kind`. A run on a tool whose counts of each
kind are not known to be apart, so that adding them might count a token
twice, is left out too, and the line goes on `, and K more on a tool
whose counts of each kind are not known to be apart`: Claude Code's are
apart, and Codex's are not known to be, since whether its cached input
is part of its input is not known. The line `tokens that are cache
reads` is over the same runs. With no table, or where a model that
used tokens has no table, the line says that the figure is not known
and which model lacks a price, and ends with the runs in the same way;
a table that leaves a kind out is refused as the configuration is read.
A provider may charge a cache write by how long it is kept,
and the usage report gives one count of cache writes, so one price
stands for all of them. For Anthropic's models, the prompt caching
reference bundled with the agent tool (cached 2026-11-03, section
Economics, read 2026-12-21, not checked against the live page) says
"Cache reads cost ~0.1x base input price" and gives a cache write as
"~1.25x", with the one-hour duration at 2x.

## Reading the metrics: how many seats, usage limits, where time went

How many seats to run is read from two tables of the metrics, which `ris metrics
P-n` gives as `by seats running` and `waiting to merge`. The first has a
row for each number of writing seats (the lead and the builders) that
had a run going at once: the time the phase spent at that number, the
items that merged in it, and so the items merged an hour. Read down it:
the number of seats past which items merged an hour stops rising is the
number to run, since a seat more than that added runs and spend and no
merges. The second has, for each seat, the time it ran and the share of
it spent with its item done and waiting to merge: a seat with a large
share was waiting for the merge and not building. `ris` gives the
figures and no advice. Three things to know when reading them: a row
needs hours behind it before its rate means much; a merge is counted at
the number of seats running at the moment it landed, and `ris` merges a
handed-over item after its seat's session has ended, so some merges land
in the row of a lower number, or of 0, than the seats that built them;
and a seat counts as a writing seat once it has claimed an item.

`ris metrics P-n` gives two more parts. The first is in the terminal
and the JSON alone, and the window does not draw it; the second the
window draws too. `usage limits` counts what the agent
tools' limits came to while the phase was open: the seats started again
at a limit's reset (`restarts`), the checkpoints made and refused, the
items passed on, for each item a seat held when its run ended on a
limit how long it was held and what ended that (`held`), and by seat
how often and for how long it held back near its limit (`held back`).
`where time went` gives where the time of the phase's items went
between adding and merge: the median and the total from adding to the
first claim, from a claim or a failure to the hand-over, from the
hand-over to the checks passed, from a merge asked for to its turn and
over the turn; each check's median by stage; and how much of the
building time the line of merges was busy. `docs/json.md` says how each
is counted.

## Bringing a worktree up to the phase's branch

A worktree is brought up to the phase branch only when that loses
nothing: its branch has no commits of its own, its seat holds no claimed
item, and it has no uncommitted or untracked files. A worktree behind
that fails one of these is left where it is, and `ris up` shows it and
says which.

One case is rebased instead. A seat can never write a rules file
(`AGENTS.md`, `CLAUDE.md`), so when the phase branch changes one, a seat
whose branch already holds a commit cannot rebase over the change: its
`ris merge` is refused before its worktree is touched, and gives `ris
up <seat>`. That `ris up` rebases the seat's branch onto the phase
branch, keeping its commits, provided its worktree is clean and its
agent has stopped; otherwise it says what is in the way. When the
seat's commits conflict with the phase branch outside the rules files,
`ris up` does the part only it can: it keeps the commits on a branch
named `<seat>-kept-<commit>`, moves the seat's worktree to the phase
branch, and sends the seat a handoff giving the `git cherry-pick` that
brings the commits back, so the seat resolves the conflict in its own
worktree. A conflict in a rules file itself is left for the person.

## What holds a seat

An unattended agent may do only what its role allows: reading and
`ris`; for a writing seat, edits, `git` and the project's check
commands; for an auditor, reading history. Anything else is refused
rather than asked, and the agent tool's sandbox keeps it to its own
directory and the shared store, with no network beyond `[runner]`.
It can never write the files that set its limits: the configuration,
the checks and the rules. Nor can it write what cargo reads as
configuration or runs, whatever `[runner] write` grants: in cargo's
home (`CARGO_HOME`, or `~/.cargo`) the files `config.toml`, `config`,
`credentials.toml` and `credentials` and the `bin` directory, and
`.osiris/.cargo`, since the checks you run outside any sandbox would
read them; nor, in cargo's home, the shell scripts rustup's installer
writes there for your shell's profile to source (`env`, `env.fish`,
`env.nu`, `env.tcsh`, `env.ps1` and `env.xsh`), since your next shell
would run them. The rest of cargo's home stays a build cache a seat may be
given to write. Each run's output is kept under
`.osiris/runs/`, and its start and stop are in the log.

A seat on the OpenAI agent CLI is held differently, because that tool
has no list of allowed commands: a command inside its sandbox runs
unasked. Such a seat is held by the sandbox, and on top of it by a
hook osiris gives the tool: before each tool call the tool runs
`ris seat hook`, which refuses a command outside the seat's list, a
command that is more than one plain command (a pipe, a redirection, a
substitution, a variable set in front, such as `RIS_AGENT`), and an
edit to a file that sets a seat's limits. The list is the one a seat
on Claude Code is held to: its role's, with what the allow lists add
for it. Of the allow lists, which are written in
Claude Code's syntax, the hook reads `Bash(command)`,
`Bash(command *)` and a tool's name alone; an entry of any other form
allows nothing for such a seat, and a refusal cites it. The hook is a
guardrail and not the boundary: by the tool's documentation a hook
that fails is reported and the tool call goes on, and some tool paths
skip hooks. The sandbox is the boundary. The seat
writes its own directory, the store and what git needs to commit; the
files that set its limits are read-only; and it reaches no host beyond
`[runner] network`. The read-only files rest on a feature that tool
marks beta, and the list of hosts on one it marks experimental, which
limits the commands the seat runs and not the tool's own web search.
`ris up` says this when it starts such a seat and `ris status` beneath
each one. The adapter is built to the tool's documentation and has not
been run against the tool: its source lists what is not established.
Until the tool's output is read, `ris logs` shows such a seat's run as
the tool printed it, and `ris status` says of a stopped one only that
its run ended.

## An advisor, and a seat you run yourself

A fourth role, `advisor` (`ris seat add kite --role advisor`), is for
an assistant working beside you: it reads, adds items, sends messages,
raises decisions for you and follows up the ones you have taken (What
follows from a decision), and `ris` refuses it everything else.

To run an agent yourself instead, start it in its seat's directory with
its name set: `cd ../your-repo-rook && RIS_AGENT=rook claude`.

## A project that builds `ris`: `[install]`

In a project that builds `ris` itself, `[install]` in the configuration
keeps your `ris` at the last build that passed every check. A merge
records its commit; your next command (or `ris install`) builds that
commit in a checkout outside the repository and installs it where `to`
says, so you never run a seat's work in progress. That build runs
outside any sandbox, so it too is given `.osiris/after-merge-cargo` as
its `CARGO_HOME`, the cargo home no seat may write, and not the home
your shell has; its first build downloads what it needs into it. While the checks or
the merge of a seat's `ris done` or `ris merge` run (they run in the
installed program, apart from the command that asked for them), your
commands install nothing: each says in one line that a newer build
waits, listing the items whose work runs, and your first command after
that work ends installs it. Work that starts while the build runs holds
it back in the same way: running work is looked for again right before
the new program replaces the old one, and the build is left unused. `ris install` installs at once whatever
runs, and lists the work that goes on in the build that started it. A
build that fails is reported once and leaves the last good program in
place; `ris install` tries it again. A phase is closed by that build
and no older one: a close while the build waits for running work is
refused, and when
`ris phase close` is itself the command that installs it, the close is
refused with nothing touched and asks to be run again, since the
closing merge carries what `ris` renders (the rules file). For the
same reason a close run by any other `ris` than the one at `to` (an
older one earlier on your `PATH`, one built by hand) is refused, and
gives the installed one.

A `ris` that is still running when a newer one writes an event holding
what it does not know (a kind of event, or a field or a value on a kind
it knows), be it a merge waiting its turn, a seat's process or the
work of `ris done` or `ris merge`, hands what it was doing over to the
installed program, which runs it in its place: the one at `to`, or
without `[install]` the program at its own path, which installing a
newer build replaces. A seat's process whose run had ended carries on
from that run: the newer program records the run's stop and waits as
the seat would have. Where the program it is handed to does not know
the event either, the command says so in plain words and gives the
command to run again once a newer `ris` is installed. A command that
has already appended events of its own when it meets the newer event is
not handed over, since the installed program would run it from the
start and record them twice. Where it had nothing left to record, it
reports what it did, says the state after could not be read by this
build, and exits as it would have. Where it had more to do (`ris done`
with a check still to record, `ris merge` at any point after its first
check), it stops, lists the events it recorded, and gives the command
to run again with a newer `ris` to finish: a merge that had already
moved the phase branch is then recorded with no check run again. A
seat's process is the one exception, since it carries on from its run
and is not run from the start.

## Review: taking the decisions

```sh
ris summary                            # the phase in one picture: its state, each seat, its items and what they wait on
ris decide                             # each queued decision's case, then pick with one key, or o for your own answer
ris map                                # the phase's change set drawn over the source files, as one page in a window or the browser
ris leap                               # your own spot check: places in the code drawn at random, to read and answer
ris eli5 D-3                           # one decision's full case
ris decide D-3 --choose 1 --reason "..."
ris decision send-back D-3 --reason "what is unclear"   # back to the seat that raised it, to be written again
ris action done A-2 --reason "what happened"
```

Review comes once the seats have run out of work, or whenever you
choose to look; the seats never wait for it. `ris decide` walks every
queued decision in turn. The options offered are never the only
answers: on every screen `o` asks for your own answer as text and
records it as `ris decide D-n --other "..."` does. Taking one returns the items it alone set
aside to ready: a seat still running takes them, and `ris up` starts
the seats that have stopped.

A decision you cannot answer because it is unclear (its question cites
code you would have to read, or its options do not say what each would
do) goes back to the seat that raised it: `ris decision send-back D-n
--reason "what is unclear"`. It leaves your queue, the item it set aside stays
aside, and the seat finds it first in its `ris inbox` with your line; a
seat waiting for work is started for it. The seat writes it again, the
question, the options and the case together (`ris decision rewrite`),
and it comes back to your queue under the same number. The wording it
replaced stays in the log. Until then `ris summary` shows it as being
written again and not as waiting on you, and `ris decide` refuses it.

## How well decisions are written

How well the queue is written is measured. An auditor reads each
decision a seat wrote for you, once it has its case, against the
points of the skill on writing one that only a reader can check, and
records the reading (`ris decision read D-n`, with `--fails <point>
--finding "..."` for the points it fails); a failed one goes to the
seat that raised it, which attaches the case again, and the auditor
reads it again. `ris phase review` opens with the phase's figures in
one line, before it walks the queue: the decisions seats raised, those
that passed the auditor's reading at the first attempt, those whose
case was replaced, and those `ris` refused as they were raised. Under
it are the queued decisions no auditor has read as they stand and
those an auditor failed, so you know which to read with more care.
`ris metrics P-n` gives the same figures by the seat that raised the
decisions, under `decisions written`. The aim is that no decision
reaches you that the auditor failed.

## What follows from a decision

Your answer to a decision then has to become work, and `ris decide` says how it
will. A decision about an item still in the work, answered by one of
its offered options, is carried out by that item, and `ris decide`
says `carried out by I-n`. Any other (one about no item, or answered
in your own words) waits in the follow-up queue, `ris decision
follow-ups`, and `ris decide` says who takes it up: a seat already
running at its next item, or, with none running, the seats `ris up`
starts. The seats read the queue as they read their inbox: one takes
a decision's follow-up, reads it in full, adds the items it needs that
`ris` does not hold yet, each citing the decision (`ris item add
--carries D-n`), and records them, or records that nothing needs
building and why. A builder or the lead does this in any project; an
advisor seat, where there is one, does too, so a project with no
advisor needs nothing more. The summary and `ris status` count the
decisions still waiting, and the report shows under each substantive
decision what follows from it.

## The summary

The summary, `ris summary`, opens with the phase's state in one line, for a glance:
that all of its items are merged and it is ready to review with `ris
phase review`, then once reviewed that it is ready to close with `ris
phase close`, or how many of the phase's items are merged, how many are in progress and
with which seats, how many are set aside and how many not started,
then whatever waits on you with the command for it (open decisions:
`ris decide`; a seat's setup fault: `ris status`, then `ris up
<seat>`), how many taken decisions wait for a seat to follow them up,
and, when items remain and no seat is running, that `ris up`
starts them. Superseded and retired items are not counted.

Below that line the summary is one picture of the open phase and
nothing else: its
goal, its items counted by state, and a drawing of the items, each with
its state, under what it waits on. An item the phase waits on from an
earlier phase is drawn too, marked with that phase, and so is every
open decision or action attached to a drawn item, whatever phase raised
it. Hard edges (the item waits, or waited on something now merged) are
solid and soft ones (it proceeds) dashed. A footer counts what is left
out and gives the command that shows it: `ris decide` for the open
decisions, `ris report` for the report, the decisions taken, failed
checks and hashes, and `ris summary --all` for the long view of every
phase (the decision queue, all work in motion, the report and what is
ready). With no phase open, the summary says so and how to open one,
and lists the items tagged for the phase that opens next.

## The map

Where the summary draws the phase's items, `ris map` draws what the
phase did to the code. Its nodes are the repository's source files,
each with the lines the phase added and removed, read from git as the
phase branch against the main line; unchanged files are there too,
faint. Its edges are how the code connects: for Rust, `mod` and `use`
lines, found by scanning; for TypeScript, relative imports; for Go,
imports of the repository's own packages; for Clojure, required
namespaces. A file that touches the outside (a
database, the filesystem, the network, starting a process), found from
what it imports, is ringed, and so is one you list as a contract or
format:

```toml
[map]
contracts = ["docs/json.md", "crates/*/src/event.rs", "**/*.proto"]
tests = ["**/tests/**", "**/*_test.go"]
```

Test files are left off the map, since the behaviour lands in the
source and the tests only verify it; one line counts the test files
the phase changed and the lines added and removed in them. `tests`
lists them, and by default it is each language's convention: every
file under a `tests`, `test` or `__tests__` directory, and every file
named as a test (`*_test.go`, `*.test.ts`, `*.spec.ts`, `*_test.clj`).
A node is larger the more the phase changed it, so the eye lands first
on the large changes, and the ring picks out those at the edges of the
system. An amber diamond beside a changed file is its risk: hollow for
medium, filled for high, none for low. `ris` computes the level from
what it can count (the file touches the outside, is a contract, the
size of its diff, how many files depend on it), and an auditor seat
records its own judgement as it reviews, with one line of why
(`ris audit --file <path> --risk <level> --reason "..."`); the judgement
stands where there is one, and hovering shows both and the reasons.
`ris map`, run by you at a terminal, writes one page to
`.osiris/map.html` (which git ignores), replacing the last one, opens
it in your browser and prints where it is; if the browser does not
open, it says so and you open the file yourself. A `ris` built with
its `window` feature (`cargo build --release -p ris --features window`;
put the same command in `build` under `[install]` and the installed
`ris` has it) uses a native window instead, and `ris map` returns once
it is shown. For the open phase's map that is the window on the work
(`ris ui`, The window on the work), opened on its Map view, where the map is kept
current as the phase goes; if that window is already open, `ris map`
says so. The map of a git range or of an earlier phase does not
change, and opens as a page in a window of its own, which stays until
you close it. That build needs the system's web view: on macOS it is
part of the system, and on Linux it is the package
`libwebkit2gtk-4.1-dev`. The page needs no
network (d3 is inlined) and has two views of the same files, switched
in its header. It opens on the list: the changed files ranked by risk,
the highest first, each with its lines added and removed and the
reasons for its level. The graph is the other view: hover a file for
its path and numbers, drag it, scroll to zoom. In either, click a file
to read its diff for the phase in a pane beside it (click another file
to swap it, Esc or the pane's button to close it). Code is coloured by
its syntax, there and in the calls view below, for every language the
highlighter knows by a file's name (far more than the four the map
reads inside); a file of any other is drawn plain. `ris map` also
lists the changed files with their risk, the highest first; that list
is all a seat gets, and all you get when the output is piped, since
nothing is opened then. `ris map --list` prints the same list as the
page's, with each file's reasons, and opens nothing.

Inside a changed Rust, TypeScript, Go or Clojure file the map also
finds the functions the phase changed and marks each line that touches
a database, the filesystem, the network or a process, with the function
it sits in and that function's level. It also follows calls one step:
a changed function that calls a function touching the outside triggers
that effect, and one called by such a function feeds it; each is
listed with the function and effect it reaches. A call is followed only
where the text says which function it means: by its path, by its own
file, or for a method by the type of the value it is called on (`self`,
a parameter or a `let` with its type). A method on any other value is
not followed, so a step can be missed and a common method name flags
nothing. A function most of the repository calls or is called by (a
command's dispatcher, say) is said once for a file, and a step to it
does not raise a function's level. `ris map --list` prints a file's
marked lines under its reasons and then the count of its one-step
functions; `ris map --list --steps` lists each. On the page a file
with any expands to show its marked lines, with the one-step functions
folded under their count.
Click one of those lines, or the page's calls view, to see one function
laid out left to right as execution flows: what calls it, the function,
what it calls, and the effects reached, each a box with its own lines,
the phase's changes marked and its effect sites labelled. Click a box
beside it to move there. The page carries the functions one call from
a changed function in full; one call further, it gives their names only. What counts is a list of names per language that ships
with `ris`; add your own (a module of your project that wraps the
database, say) under `[map.effects.<language>]` in
`.osiris/config.toml`. Files of other languages stay at file level.
`ris map --html map.html` writes the page to a file you specify and opens
nothing, and `ris map --json` prints the graph document the page draws
(`docs/json.md`). After `ris phase close` the same commands show the
phase just closed, and `ris map P-n` an earlier one. `ris map A..B`
maps a git range instead (`ris map main..feature`, `ris map
v1.2..v1.3`), in any repository's history, a project or not.

## The leap: your own spot check

Where the map shows the whole change, `ris leap` puts a few places of
the code in front of you to read: your own spot check. It draws
functions at random from the open phase's tree, as the auditor's spot
check draws them (the `[spot_check]` table's `scope` decides from
where, and its `count` how many unless you give `--count`), and
records the draw. It is yours alone, refused to a seat, and refused
where the spot check's scope is `off`. Each place comes with what
`ris` holds about it: its code at the commit drawn at, the merged item
that last changed it, its file's risk as the map gives it, how many
files depend on that file, and whether a spot check drew it. At a terminal,
in a `ris` built with the window, the leap is shown in the window's
Leap view (The window on the work); `ris leap --list` prints it, as does a `ris`
with no window, and where the window does not open the leap is printed
under the line saying why. You answer a place in the view or with a
command, giving the leap's number as the leap printed it and the
place's:

```sh
ris leap --nothing-wrong --draw 412 --place 2
ris leap --answer "what is wrong there" --draw 412 --place 3 --about I-7
```

The first records that nothing is wrong at the place and adds no item.
The second adds an item with your line as its goal: in the open phase,
about the item `--about` gives, which is required where the phase
changed the place's file, and in the backlog otherwise. Either then
says what spot checks found at the same place, which a leap does not
show before you answer, so your reading is your own; a spot check that
has not finished reading is said to have found nothing yet, never
nothing. A leap is answered while its phase is open. `ris metrics P-n`
counts the phase's leaps, the places they drew and the items your
answers added.

## Person actions, and the decisions that wait for you

Person actions (A-n) are your own to-do list: only you raise them
(`ris action raise "..." --done-when "..." --blocks I-7`), linked to
the items they hold up. An agent that is blocked raises a setup fault,
an item or a decision instead, and never an action. An action that
cites a check closes itself the next time you run `ris inbox`, `ris
summary` or `ris up` once the check passes. A check that runs past
`action_check_seconds` does not pass and is stopped with everything it
started; if stopping it fails, the command says so and why, since what
it started may still be running.

Only substantive decisions wait for you: those expensive to reverse,
such as removing, renaming or changing the meaning of something in a
contract or a format, a dependency, or the phase's scope. An agent takes
a mechanical one itself and logs it, which includes adding to a contract
(a new event, a new JSON key). The report lists the mechanical ones, one
line each, so you can see any that should have come to you.

## The auditor's queue and its reviews

The auditor's queue is `ris audit`: the open phase's done and merged
items it did not write and has not reviewed. Earlier phases' unreviewed
items are not its work; `ris audit --all` shows them. A done item joins
the queue only once its commit stands to be read: its seat has handed it
over with `ris done` and its merge has not been refused since. Until
then `ris audit` lists it as waiting for its commit, with the seat that
is to hand it over, so the auditor does not read a commit its author is
still changing.

Beside its review of each item, an auditor does three reviews once in
a phase, each over the phase's whole change set and each following a
skill osiris ships: the code review (`ris skill osiris-review`), the
simplify pass (`ris skill osiris-simplify`) and the security review
(`ris skill osiris-security`). They are due when every item of the
phase has merged: `ris audit` then lists them, and a waiting auditor
is started again for them. The auditor records each with `ris audit
--review <code|simplify|security>`, and what it finds goes into the
open phase as items, each citing the item it corrects, so the builders
fix it before the phase closes. The order is the reviews, then the
rework they raise, then the close: an item that merges after a kind
was recorded does not ask for that kind again. `ris summary`, `ris
status` and `ris phase review` say which kinds are done, by which seat
and at which commit, how many items have merged since, and which are
missing; `ris phase review` also lists the items the reviews raised
and where each stands. A kind may be recorded again where you want it
done again; the later record is the one shown.

## Closing a phase, and retiring items

```sh
ris down                               # each seat finishes its item, then stops
ris phase close                        # merges phase/P-1 into main
```

`ris phase close` merges what is merged into the main line and carries
the rest over: an item not merged loses its phase tag and stays open,
in the backlog, until you tag it for a later phase with `ris item
phase` or bring it into the open one with `ris item bring-in`. An
item that will not be built, and that nothing replaces, you retire
with `ris item retire I-n --reason "<why>"`: it leaves the work for
good, is never carried over again, and `ris show I-n` gives the
reason. An item still in the work that waits on it is retired in the
same command, or the retirement is refused. An item a seat holds is
retired too: its claim ends, the seat is sent a handoff saying so, and
what it had not committed stays in its worktree. One whose merge is
under way is refused until the merge ends.

`--kind` records why the items leave the work, beside the reason:
`built` (merged work already does what they ask), `duplicate` (another
item asks for the same) or `unwanted` (the work is no longer wanted).
`ris metrics P-n` counts the phase's retired items by it, under `not
checked first`, with the claims that ended with no commit handed over,
the decisions whose first reading failed the point on checked facts,
and the claims whose brief said that cited code had changed. Nothing is
read out of the reason: a retire with no kind is counted as `kind not
recorded`, unless it answers a seat's request that gave one, whose kind
it then records.

A seat that finds an item has nothing left to build, because merged
work already does what it asks, does not raise a decision: it asks
you to retire the item with `ris item retire-request I-n --kind built
--reason "<why>"`, and the item is set aside until you answer. `ris status`,
`ris summary` and the Decisions view of the window list each open
request with its item, the seat and the reason, apart from the
decisions. You answer one of two ways:

```sh
ris item retire I-n --reason "..."                   # retire it; the request is closed
ris item retire-request I-n --refuse --reason "..."  # back to ready; the reason goes to the seat
```

## The phase's report, and how large a phase is

The report `ris phase close` prints says how many items the phase opened with (those
tagged for it before it opened), how many were added while it was
open (planned) and how many of those were added to the phase itself
and not for a later phase or the backlog, how many were merged while
it was open, how many of its own items are still in the work, and how
many carry over; `ris report` shows the same line for the open phase,
as it would read if closed now, as its second line. The Metrics view
of the window `ris ui` opens lists the same counts for every phase,
above the phases, the open one first, so one phase is read against
another with the other measurements, and `ris
metrics` gives them for a phase as its `growth`, with the merges for
each item the phase opened with. As a figure to start from, and not a
rule `ris` keeps: a phase meant to close in half a working day opens
with about six items, and one meant to close in a working day with
about twelve.

## The reviews a close asks for

`ris phase close` is refused while a kind of the auditor's reviews has
none recorded for the phase; the refusal lists the kinds missing and
the command that starts the auditor. To close without one, give the
close its flag: `--skip-code-review`, `--skip-simplify` or
`--skip-security-review` or `--skip-spot-check`. Each phase also needs a
completed spot check unless its configured scope is `off`. The auditor runs
`ris audit --spot-check`, reads its places, records findings and runs
`ris audit --review spot-check`. Use `--skip-reviews` to skip all four. The
flags are on `ris phase close` alone, and nothing about the reviews is
asked when a phase opens. A skip leaves out that review and nothing
else: the close still runs the checks on the merged result, and still
asks for your own review unless it is given `--unreviewed`. Each kind
a close went without is recorded with it, and the close says so.

Which of the three reviews a project wants is its configuration's to
say, in the `reviews` line of `.osiris/config.toml`, by the words `ris
audit --review` takes:

```toml
reviews = ["code", "simplify", "security"]
```

`ris init` writes that line with all three on, and a configuration
without it asks for all three as well. Leave a kind out and it is not
due: no auditor is started for it, `ris phase close` does not ask for
it, and `ris status`, `ris summary` and `ris phase review` show it as
turned off in the configuration, not as missing. `reviews = []` asks for
none. The spot check is not in the list: its `[spot_check]` table's
`scope` turns it off. The flags of `ris phase close` still decide for
the one close they are given to: a kind that is on is skipped by its
flag at that close and asked for again in the next phase. A close
records the kinds the configuration asked of its phase, and a closed
phase is shown by those: changing the line later changes what the open
and later phases ask for, not what a closed one shows.

## Bringing the seats down

`ris down` has three forms, which differ in how far each seat goes
before it stops. Each prints, for every seat, what it is doing now and
how far it will go, and `ris status` shows a seat still finishing
under a pause as that. Worktrees and the log are kept in every form,
and `ris up` brings the seats back.

```sh
ris down              # each seat finishes and hands over its item, which ris checks and merges, then stops at its next claim
ris down --at-commit  # each seat finishes and hands over its item; ris checks it, and its merge waits for ris up
ris down --now        # each seat's agent, and any checks or merge of its, are ended at once
```

- Plain `ris down` kills nothing. Each agent stops at its next claim,
  and a check or a merge already running goes on to its end, so a merge
  that has started lands.
- `ris down --at-commit` lets each seat commit and hand its item over
  with `ris done`, which says the merge waits for `ris up`; the item's
  checks run, and its merge does not. After `ris up`, the seat's inbox
  gives `ris done` again as its next step, which hands the item over
  for its merge. Merges are made one at a
  time and each runs every check, so this form stops the seats without
  waiting on a queue of merges.
- `ris down --now` has the supervisor end each seat's agent at once,
  with the checks of a `ris done` or `ris merge` of its that are
  running. These run in a process of ris's own, apart from the command,
  so that an agent tool's limit on a command does not cut them off.
  What the seat holds stays held, what it had not committed stays in
  its worktree, and `ris status` shows where each seat was left. An
  item whose merge was ended is still done and not merged, and `ris
  merge` run again starts the merge afresh.

To have a paused seat finish what it holds and take nothing new, in one
command, run `ris up <seat> --finish`. The seat is started, its claims
are refused, and it is paused again once its run stops. A seat that
holds nothing is not started, and the command says so.

## The order of merges, and the merge lock

Merges from the seats' worktrees are made in the order they were asked
for. A `ris merge` asked for while another is being made waits its
turn, however long the ones ahead of it take, and prints a line such
as `I-381 waits its turn to merge: I-379 (heron) is being merged, for
4m, and 2 merges are ahead of it`; `ris status` says the same of each
seat whose merge waits. A seat may still change its commit while its
merge waits, and the merge takes the commit it finds when its turn
comes; from then until it ends the merge is of that commit, and it is
refused where the branch has moved or the worktree holds anything else
when the checks end. A merge that is refused, or whose process is gone
(`ris down --now` ends it), leaves the line, and the next is made. Every
refusal of a merge ends with a line that says what to do next.

Merges move the shared branch one at a time, under one lock, which
stays as the guard against two at once and holds a phase's close apart
from the seats' merges. The merge
that holds it records which item, or which phase's close, it is for;
a merge or a close that finds it held prints a line giving that one,
such as `waiting for the merge lock: I-379 (heron) is merging; this
merge goes on when it ends`, and waits for as long as it takes. `ris
status` says of each seat's running merge whether it holds the lock
or which merge it waits for, so a merge that is stuck stands apart
from the ones queued behind it.

## Commits `ris` makes

`ris` makes commits of its own: the closing merge (which carries the
rules file rendered again, when the phase changed what it is rendered
from), the rebase inside a
seat's `ris merge`, and the rebase `ris up` does over a change to the
rules file. Each needs a git identity. Where git has none, the command
is refused before anything is touched and says what to run (`git
config user.name` and `git config user.email`), and the phase or the
item stays as it was.

## Reading back

After the close, `ris map` and `ris map --html map.html` still show the
phase just closed, and `ris report` its report.

`ris show <id>` prints any item, decision, action, phase or message in
full.

## Rework and findings

Work that corrects merged work cites it: `ris item add --reworks I-7
"..."` adds an item that fixes what I-7 merged, from an auditor's
finding or from a fault found in old code. The link holds nothing back,
and `ris show I-7` lists the items that rework it. To find which item
a line came from, `ris item changed <path>:<line>` gives the item that
last changed it: the item merged at the commit `git blame` gives for
the line, or the merged item that commit's `Item:` trailer cites.

`ris item add` holds the link to what the log records. Where the goal
cites a message (`M-n`, written so) that was sent with `--kind
finding` about an item that has merged, and the command gives neither
`--reworks` nor `--no-rework`, the add is refused, citing the finding
and the item it is about. Give `--reworks` with that item where the new
item corrects its work, and `--no-rework` where the new item cites the
finding and does not (a test of what the finding saw, say), which adds
it with no link. Only the ids the goal cites are read, and what the log
holds for each; the rest of the goal's words are not. So an item that
corrects merged work and cites no finding is not caught: its link is
the seat's to give. A spot check's finding (`ris audit --pick N --place
N --finding "..."`) is not refused for the findings its text cites: it
reworks the item `--about` gives where that item has merged, and
otherwise is added with no link.

A finding has one item. The findings an item's goal cites are the
findings it is for, recorded when it is added, unless it is added with
`--no-rework`, which cites them only as examples. Where the goal cites
a finding that another item, neither retired nor superseded, is
already for, the add is refused, citing that item: read it, and add
the new one only where it asks for something that one does not, with
`--further`. An item added before ris recorded the findings an item is
for is for none, so it refuses no later add.
