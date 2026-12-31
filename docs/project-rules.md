# Working in this repository

This repository is osiris, the harness itself, and it is built with
itself. What there is to do, and what has been decided, is only in
`ris`. `DESIGN.md` describes the design as built; read its Principles,
Working model and Confidentiality sections for background, but never
take work from it.

`DESIGN.md` changes only when the design changes: a goal, a principle,
the cost model, the working model, the architecture, storage,
confidentiality, a risk or a falsifier. What a command does, prints or
accepts, and the configuration that sets it, goes in the documentation
(`docs/guide.md`, `docs/configuration.md`, `docs/json.md`), and
`DESIGN.md` points there
rather than saying it again.

What follows is this repository's own, beside the rules above. The file
the seats read is rendered from both when a phase closes (`ris phase
close` renders it into the closing merge); to change a rule, change the
rules in `crates/ris/src/rules.md` or this file, and merge that. Leave
the rendered file as it is: no check of yours reads it.

## The seats and the harness

- The seats are named in `.osiris/config.toml`. Outside `ris up`, in a
  tool that starts a fresh shell per command, set your seat on each
  command (`RIS_AGENT=<your seat> ris ...`) or launch the tool with it
  set.
- Run the loop with the harness's `ris`, the one on a seat's PATH,
  never a binary built in your worktree from code you are changing.
  `cargo build -p ris` builds the code under work, at
  `target/debug/ris`, for its tests.
- The `Agent:` trailer is how a commit records co-authorship: by alias,
  with no email address and no model name (the model behind a seat is
  in its binding). Add no other trailer that carries an address; the
  exit scan refuses them and has no exceptions.
- A claim refused with "paused by the person" means stop: finish
  nothing new, and end the session. The person brings seats back with
  `ris up`.
- Read your inbox before starting an item and after a check runs, not
  mid-task, and the messages your brief lists before you start the
  item it is for.
- Adding a crate is substantive. Prefer an existing crate to writing
  the thing yourself; raise the dependency rather than working around
  it.

## Writing for the repository

Anything committed is self-contained: readable by someone with no
knowledge of the conversation that produced it. State decisions,
alternatives, reasons and evidence as facts about the system; no
session narrative, no references to chat or memory. The confidentiality
rule applies to what you write in code, comments, commit messages and
docs alike.

Commit messages are conventional: `type(scope): summary`, imperative,
with the `Item:` and `Agent:` trailers. Types in use: `feat`, `fix`,
`refactor`, `docs`, `test`, `chore`.

## The shape of the code

Code is simple, not easy. Easy is what is near to hand: the pattern
already in the file, one more flag or configuration key, one more loop
on a timer. Simple is un-interwoven: each part does one job, its job is
stated, and it can be understood, changed and tested without the parts
around it; no part reaches into another's. That a design is easy is
not a reason for it. A change is done when it is correct and simple:
that it works is a low bar, and not the one a change is held to. Where
a change does not take the simple design, it says why.

Each piece of knowledge is stated once. Every piece of knowledge the
system holds (a rule it keeps, a format, a constant, a way of doing a
thing, such as running a child process or waiting for the log to move)
is stated in one place, and every other place uses that one.
Duplication is a fault and not a matter of style: copies drift apart,
and a change has to find every one. Code is abstraction: when a thing
is about to be done a second time, the first is given a name and both
use it. What the rule counts is knowledge and not text: two pieces of
code that read alike but state different facts, and would change for
different reasons, are not copies, and joining them weaves two jobs
into one part, which the rule on simple code refuses. Where one fact
has to be written in two places (a contract and the code that fills
it, a skill and the commands it cites), a check holds the two in
agreement, as `crates/ris/src/tests/main.rs` holds each skill to the
commands that exist.

Values are immutable, always: a value is made once, by an expression,
and is not changed afterwards. Mutation is the exception, and it is
justified where it stands, every time. The justification is speed, and
the speed is measured: the mutable form is measurably quicker than the
immutable one, a benchmark kept in the repository shows it, and a
comment at the place cites the benchmark and what it measured. A
justification with no measurement is none. Scope is no justification:
that a mutable value stays inside one function, or inside one closure,
means nothing, since as much damage is done inside a closure as outside
one. The rule covers mutation by any route: a binding or a parameter
declared mutable, a mutable reference in a signature the code writes,
and a value changed through a cell, a lock or an atomic. Mutation used
casually leads to bugs, and in a language whose values are immutable
unless marked otherwise, each mark is a sign that something was reached
for and not chosen.

Mutation is a value changing after a reader could have seen it. A value
set once and only read after is not mutation: a `LazyLock` or a
`LazyCell`, and a `OnceLock` or a `OnceCell` filled by `get_or_init`,
hold a value fixed by an expression and worked out on first read. Every
reader sees the same value, so it is a constant that is computed late,
it needs no justification, and the check on mutation does not count
these four types. A lazily computed static is not removed to satisfy
the rule. One case stays a fault, under a different rule: a once cell
filled by `set` from a place away from its definition is a hidden
input, whose readers depend on the order things run in. That breaks the
rule on simple code and not the rule on mutation, is found by review
and not by the check, and is put right by passing the value in.

What the standard library offers only as a change
in place (sorting a list, grouping into a map, keeping each once) the
code does with the `itertools` crate, from an iterator to a value:
`sorted`, `sorted_by_key`, `into_group_map`, `unique`, `dedup`.

Where an interface the code does not own demands a mutable reference in
what the code must write (the standard library's formatting trait hands
its implementer a mutable formatter; a handle on a child process must
be mutable to be waited on or stopped), the place is in the shell, the
code at the edge that talks to the outside. It carries a comment stating
the interface that demands it, and does no other mutation on the
strength of it. The core has none.

A justification is a comment in one of two forms, on the line of the
place it justifies, in the comment lines directly above it, or in those
directly above the declaration the place is part of:

```
// Mutable for speed: `<the benchmark's path, under a benches directory>` <what it measured>
// Mutable by interface: `<the interface>` <why it demands it>
```

`crates/ris/tests/mutation.rs` reads the workspace's Rust source, tests
included, and fails on a place with neither, and on a benchmark cited
that is no file under a `benches` directory.

To check the source during a change, run
`cargo test -p ris --test integration mutation::the_workspace_justifies_each_mutation`
from the workspace.

The code keeps the core's split between working out and doing, in the
command line as well as the core (`DESIGN.md`, Architecture):

- `crates/ris/src/main.rs` holds the argument types and the dispatch.
  What a command does is a function named for it, in a module by area
  under `crates/ris/src/cmd/`.
- A piece of functionality that has grown past a trivial length is a
  function of its own, named for what it does, and the match or the
  function it came from calls it. About fifteen lines is a guide to
  where trivial ends, not a limit, and no test or check counts lines.
- A long function that acts on the outside (git, a file, a process)
  keeps its deciding in a function with no effect, which a test calls
  directly, and does the effects as a short sequence after it. A run of
  effects in a fixed order stays in one function where it reads better
  whole.
- What a command prints, as text and as JSON, is built under
  `crates/ris/src/render/`: functions from loaded state to output, with
  no effect and no decision about what the command does. Agents read
  that output, so its text is kept stable. These functions are long
  because they are procedural, a line of output at a time, and are not
  broken up for their length. A test reads this repository's source as
  the map does and fails when a function there has an effect or calls
  one that has.

What `ris` decides, refuses or counts is worked out from the log and
the store, by ids and the events recorded for them: what kind a message
is, what state an item is in, what an item links to. It is looked up,
never guessed from the words of a text: not from how an item's goal
begins, nor from what a message says it is. Where the log does not hold
the fact a check needs, the fix is to record it, as a flag on the
command or a key on the event, and not to infer it from the text. An
id cited in a text, read out of it and then looked up in the log, is a
recorded fact, and `ris` may decide by it: what the log holds for that
id decides, not the words around it. What is refused is judging a
thing by those other words, such as how a goal begins or what a message
calls itself. For example, an add that refuses an item citing a finding
about a merged item with no reworks link goes by the kind the message
was sent with and the state the log holds for the item it is about;
matching goals that begin with "Fix" would be a guess, wrong both ways.
The one exception is the scan for secrets, whose job is to read text
for what it is.

## Checks

The standing checks, declared in `.osiris/checks.toml` and run by
`ris done` and `ris merge`:

- `build`: `cargo build --workspace`
- `test`: `cargo test --workspace --lib --bins`, the tests of the
  functions inside each crate
- `clippy`: `cargo clippy --workspace --all-targets -- -D warnings`
- `fmt`: `cargo fmt --all --check`

and one that runs after merges (`when = "after-merge"`), which ris
runs on the phase branch once a merge lands:

- `e2e`: `cargo test --workspace --test '*'`, the tests under each
  crate's `tests` directory, which run `ris` as a process and take
  minutes

`.osiris/` is not in git, so `.osiris/checks.toml` is the person's, and
this split takes effect once that file carries it, with a `ris` that
reads the `when` line installed; a checks file without it, whose
`test` is `cargo test --workspace`, runs every test at `ris done` and
`ris merge`. The lines that make the split:

```toml
[checks.test]
command = "cargo test --workspace --lib --bins"

[checks.e2e]
command = "cargo test --workspace --test '*'"
when = "after-merge"
```

They build `ris` with its `window` feature off, so the few lines of
`ris` behind that feature are compiled by none of them. After changing
those lines, or what they call in `crates/ris-window`, also run, the
first two before `ris done` and the third as well where the change is
more than those lines:

- `cargo clippy -p ris --features window --all-targets -- -D warnings`
- `cargo test -p ris --features window --lib --bins`
- `cargo test -p ris --features window --test '*'`

CI runs both. No test opens a window, and no seat does: run
`ris window` and `ris ui` only through a test that expects the
refusal.

The integration tests of `ris` are one test program,
`crates/ris/tests/integration.rs`, and each file beside it is a module
of it: a program file just linked starts slowly the first time it runs,
and with one program for each file that wait was paid once for every
file on every rebuilt tree (`crates/ris/Cargo.toml` gives the
measurement). A new test file is
declared there with a `mod` line, and takes the shared helpers with
`use crate::common;`; `test_layout.rs` fails on a file that is not
declared. One file's tests run with
`cargo test -p ris --test integration <file>::`. No crate has doc tests,
since a doc test is a test in a source file.

Use the helpers in `crates/ris/tests/common` for process tests that
need a scratch directory, a repository with a base commit or a checked
command result. Keep the expected output in the test so a change in
what the command prints can still fail the assertion.

A test runs `ris` as a process only for what only a process can show: a
process started, ended or killed; a lock held between processes; a file
watched; and what a command prints as a whole, once, which
`crates/ris/tests/scripted_phase.rs` holds for the commands of a phase.
What a command decides, and what it prints of the state it leaves, is
tested on the function that decides or prints it, in the test module
beside its source, on a log the test writes:

- whether the core applies a command or refuses it, and with which
  refusal, in `crates/ris-core/src/tests/command.rs`; the words of a
  refusal in `crates/ris-core/src/tests/refusal.rs`;
- what a view prints (`ris ready`, `ris show`, `ris report`, the brief
  of a claim, the progress document), by calling its function under
  `crates/ris/src/render/` on a log made with
  `crates/ris/src/tests/written.rs`, which writes a log through the
  core and loads it with no store and no process;
- what a command's own function gives back, by calling it on a project
  made with `crates/ris/src/cmd/tests/own.rs`, against a real store in
  a directory of the test's own;
- the exit code of a failed command, on `exit_code` in
  `crates/ris/src/main.rs`.

A process test starts several processes for each command it runs, so an
assertion that a function test can hold is not made by a process test.

## Tools

This repository's tools, run with `ris tool <name>`, are declared in
`.osiris/tools.toml`, which is the person's as the checks file is, and
are kept under `tools/`:

- `test-starts`: `bash tools/test-starts.sh`, which builds the test
  programs with `cargo test --no-run` (its arguments go to cargo; with
  none, `--workspace`) and times each program's first and second start,
  one line for each. It is not declared `reads_only`: the build writes
  `target/` (and `Cargo.lock` where it is stale) and compiles and runs
  the tree's build scripts, so only a lead or a builder runs it, in its
  own worktree, and an auditor or an advisor, which has no worktree and
  would build in the checkout it runs from, is refused it.
- `write-schema`: `sh tools/write-schema.sh`, which writes the schema
  the worktree's code generates (`cargo run -p ris -- schema`) over
  `docs/json.schema.json`. Run it after changing an output type, read
  the file's diff, and commit it with the change. A tree that does not
  compile leaves the file as it was.
- `write-golden`: `sh tools/write-golden.sh`, which runs the scripted
  phase's test (`crates/ris/tests/scripted_phase.rs`) with
  `UPDATE_GOLDEN` set, so that the test writes its transcript over
  `crates/ris/tests/golden/scripted_phase.txt`. Run it after changing
  what a command of the phase prints, read the file's diff, and commit
  it with the change. Where an assertion of the test fails before the
  transcript is whole, the file is left as it was.

Neither of the two is declared `reads_only`, for the reason
`test-starts` is not: each builds, and each writes a file of the
worktree. Writing a file with a tool does not make its change a
mechanical one: a key removed, renamed or reshaped in the schema is
still a new format, and the diff is where that is seen.

The lines that declare them:

```toml
[tools.test-starts]
command = "bash tools/test-starts.sh"
about = "times each test program's first and second start; arguments go to cargo test --no-run"
runs = ["tools/test-starts.sh"]

[tools.write-schema]
command = "sh tools/write-schema.sh"
about = "writes the schema the worktree's code generates over docs/json.schema.json"
runs = ["tools/write-schema.sh"]

[tools.write-golden]
command = "sh tools/write-golden.sh"
about = "runs the scripted phase and writes its transcript over crates/ris/tests/golden/scripted_phase.txt"
runs = ["tools/write-golden.sh"]
```

A `runs` line gives the tool's script, so a seat is refused the tool
while its worktree holds that script other than the phase branch does:
a change to the script, committed or not, runs through `ris tool` once
it has merged, and not before. Without the line, ris checks nothing,
and a seat that changed the script in its worktree would run its own
copy.

`test-starts` reads no process list. Whether a seat's sandbox shows one was not
checked by running a command: a seat's allow list refuses `ps` and a
script alike. The description of its sandbox that Claude Code gives a
seat's session says (read 2026-12-20, on macOS): "a sandboxed command
can look into and signal only the processes that it started itself, not
those of an earlier command or of the user".
`crates/ris/tests/test_starts.rs` runs the script against a stand-in
for cargo, and `crates/ris/tests/write_tools.rs` the other two.
