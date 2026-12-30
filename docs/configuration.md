# Configuration

`.osiris/config.toml` holds the project's seats, its denylist and how
ris runs. It stays on the machine and is never exported: the denylist
is itself sensitive. `ris init` writes a starter that sets the keys a
project usually reads first; every other key keeps its default until
the file gives it. This document gives every key the file takes, with
its default and what it decides.

A key the file does not know is refused when the file is read, so a key
in the wrong place (a denylist written under a seat's table, say) is an
error and not a setting that does nothing. In TOML a key below a
table's header (`[runner]`) belongs to that table: the top-level keys
go above the first header.

`ris seat add` and `ris seat set` write a seat's binding, and `ris seat
allow` its allow lists, each changing those lines alone and leaving the
rest of the file, comments included, as it is.

## Top-level keys

### `denylist`

Default: `[]`.

Terms that must never appear in harness state or a commit: the
person's name, client names, the home directory. Matched without
regard to case. `ris phase open` refuses while it is empty, since text
is scanned as it is written and the log cannot be redacted.

### `confirm_empty_denylist`

Default: `false`.

Says that an empty denylist is deliberate, so that `ris phase open`
does not refuse for it.

### `main_line`

Default: `"main"`.

The branch each phase's branch merges into when the phase closes.
Where the phase's work is on the main line itself, there is nothing to
merge.

### `phase_branches`

Default: `true`.

Whether `ris phase open` creates the phase's branch from the main line
(`phase/P-n`, or the name `--branch` gives) and switches the main
worktree to it, and `ris phase close` merges it back and deletes it.
Off, phases leave branches alone, and close merges whatever branch the
main worktree has checked out, where that is not the main line.

### `trailers`

Default: `true`.

Whether `ris merge` requires the `Item:` and `Agent:` trailers in each
commit message. Off, the log alone maps commits to items and to their
authors, and commit messages follow the project's own convention.

### `merge_on_close`

Default: `true`.

Whether `ris phase close` merges the phase branch into the main line.
Off, the merge is made on the git server (a pull or merge request):
push the branch, have it merged, pull the main line, then run `ris
phase close`, which closes the phase once its work is on the main line
and refuses, leaving the phase open, until it is there.

### `docs_item`

Default: `true`.

Whether `ris phase open` adds an item to bring the documentation up to
date, which `ris phase close` waits for.

### `reviews`

Default: `["code", "simplify", "security"]`.

The reviews of a phase's whole change set an auditor does once the
phase's items have merged, each by the word `ris audit --review`
takes: `code`, the review for defects (`ris skill osiris-review`);
`simplify`, the pass for code that could be said more simply (`ris
skill osiris-simplify`); `security`, the review of what the change
exposes (`ris skill osiris-security`). A kind left out is not due,
starts no auditor, and `ris phase close` does not ask for it; a kind
listed can still be skipped at one close with its flag
(`--skip-code-review`, `--skip-simplify`, `--skip-security-review`).
The spot check is not one of them: `[spot_check] scope` sets it.

### `worktrees`

Default: `"../{repo}-{seat}"`.

Where each writing seat's worktree goes: a path template, relative to
the main checkout unless absolute, in which `{repo}` is the main
checkout's directory name and `{seat}` the seat's name. It must
contain `{seat}`, so that no two seats share a path.

### `action_check_seconds`

Default: `10`.

How long a person action's check may run, in seconds, before it is
stopped and counted as not passing yet. The checks run from the
person's inbox, summary and `ris up`, so a check that hangs must not
hang the person's command.

## Seats: `[agents.<seat>]`

One table for each seat, by its durable name: a lowercase word of
letters, digits and hyphens, a pseudonym and never a real person's
name. An agent's environment sets `RIS_AGENT=<seat>`, and the
person's `RIS_AGENT=person`; with it unset, ris refuses every command.
A seat started by `ris up` also has `RIS_SEAT`, its run's mark, which
ris reads first; it is never set by hand.

The starter `ris init` writes gives three seats, each on `claude`:
`heron`, a lead; `rook`, a builder; and `wren`, an auditor.

```toml
[agents.rook]
role = "builder"
runner = "claude"
model = "claude-sonnet-5-5"
reasoning = "high"
person_setup = false
allow_read = ["Bash(rg *)"]
allow_write = ["Bash(make *)"]
hold_back = { five_hour = "90%", seven_day = "40%" }
```

### `agents.<seat>.role`

Required.

What the seat does: `lead`, `builder`, `auditor` or `advisor`. A lead
and a builder write to the tree, each in its own worktree; an auditor
and an advisor never do.

### `agents.<seat>.runner`

Default: `claude`.

The agent tool that runs the seat: `claude` (Claude Code) or `codex`
(the OpenAI agent CLI).

### `agents.<seat>.model`

Default: the tool's own default.

The model the tool is asked for, in the tool's own naming.

### `agents.<seat>.reasoning`

Default: `medium`, which is passed all the same.

The reasoning level the seat runs at, in the tool's own naming; for
`claude`: `low`, `medium`, `high`, `xhigh` or `max`.

### `agents.<seat>.person_setup`

Default: as `[runner] person_setup` says, and loaded where that says
nothing either.

Whether the seat's tool loads the person's own setup for that tool
(their settings, plugins, hooks, MCP servers and skills). Loaded, a
hook or plugin of the person's acts on the seat's session.

### `agents.<seat>.allow_read`

Default: `[]`.

Tools and commands this seat alone may use to read, in the syntax
`[runner.allow]` takes.

### `agents.<seat>.allow_write`

Default: `[]`.

Tools and commands this seat alone may use to write, in the same
syntax. Refused on a seat whose role never writes.

### `agents.<seat>.start`

Default: `true`.

Whether `ris up` starts the seat's agent and `ris down` stops it.
`false` marks an attended seat, one a person runs interactively beside
the others: `ris up` still gives it a worktree where it has none, and
otherwise `ris up` and `ris down` leave it alone.

### `agents.<seat>.hold_back.<window>`

Default: none; the seat claims until its tool stops it.

Has the seat finish what it holds and take nothing new once a usage
window of its account reaches a share, until that window resets. Each
window is given by the seat's tool's own word for it, which `ris
status` shows, with the share as a whole percentage and its sign
(`"90%"`).

## How seats run: `[runner]`

```toml
[runner]
quiet_after_seconds = 600
check_stuck_multiple = 3
preflight = true
wait_for_work = true
keep_awake = true
pass_on_after = "30m"
network = ["crates.io"]
write = ["~/.cargo"]
```

### `runner.program`

Default: `"claude"`.

Claude Code's program, found on PATH: what the `claude` runner starts.
Which runner a seat uses is its `runner` key, not this.

### `runner.allow.<list>`

Default: none.

What seats may use beyond their role's built-in list and the project's
checks, in Claude Code's syntax: `Bash(command *)` for a command, a
tool's name alone for a tool. The list `read` is allowed to every
seat, `write` to every writing seat, and a list given by a role's word
(`builder = [...]`) to the seats of that role; a seat's own lists are
`allow_read` and `allow_write` in its table. Nothing is allowed that
no list holds. A listed command is allowed with any arguments, one that
runs a program included (`rg --pre`): the lists are a guardrail, and
the sandbox is the boundary. A seat on `codex` reads files with shell
commands, and `ris up` does not start it until a command is listed for
it under `read`; `ris seat allow --add-read` adds one. For a seat on a
tool with no list of allowed commands of its own, the hook that holds
it reads a command (`Bash(command)`, `Bash(command *)`) and a tool's
name alone, and an entry of any other form allows nothing there.

```toml
[runner.allow]
read = ["Bash(cat *)", "Bash(ls *)", "Bash(head *)", "Bash(tail *)", "Bash(wc *)", "Bash(nl *)", "Bash(sed -n *)", "Bash(rg *)", "Bash(grep *)"]
write = []
builder = ["Bash(cargo *)"]
```

### `runner.network`

Default: `[]`, no host.

Network hosts the sandbox lets an agent reach.

### `runner.write`

Default: `[]`.

More paths the sandbox lets an agent write, in the agent tool's syntax
(`~/` is the home directory), such as a build tool's cache.

### `runner.quiet_after_seconds`

Default: `600`.

How long, in seconds, a running seat's output may stay quiet before
`ris status` marks it possibly stuck.

### `runner.check_stuck_multiple`

Default: `3`.

While the checks or the merge a seat handed over run, the seat is not
marked from its output's quiet, since its agent waits on the command.
It is marked instead once the check running has run this many times
its usual length, the median of that check's passing runs in the open
phase.

### `runner.preflight`

Default: `true`.

Whether, before `ris up` starts any seat, ris checks that the writing
seats can run the project's checks: that each check's program is on
PATH, and that the build tools it uses may write their caches (`write`)
and reach their registries (`network`). It lists any line missing. It
also lists a seat whose agent tool is not found or says it is signed
out. Off for a project whose build needs none of that, such as one
with vendored dependencies.

### `runner.person_setup`

Default: unset, which loads it.

Whether a seat's agent tool loads the person's own setup for that tool,
for every seat whose binding does not say.

### `runner.wait_for_work`

Default: `true`.

Whether a seat `ris up` starts waits, once its run ends holding nothing
(not for a usage limit, a setup fault or a pause), while the phase is
open, and starts again in a fresh session once there is something for
its role. Off, a seat `ris up` starts runs once. A bare `ris seat
start` is one run either way.

### `runner.keep_awake`

Default: `true`.

Whether ris keeps the machine from sleeping for want of input while a
seat's run, its handed-over checks and merge, or the checks after a
merge go, with the system's own tool (`caffeinate` on macOS; `ris up`
says where it has none). A closed lid still sleeps the machine.

### `runner.keep_awake_with`

Default: unset, the system's own tool where ris has one for the system.

The program that keeps the machine awake in place of the system's own:
it is run as macOS's `caffeinate` is, with `-i -w` and a process id,
and is to end once that process is gone.

### `runner.pass_on_after`

Default: `"off"`.

A seat whose run ends on its agent tool's usage limit while it holds an
item keeps the item until it starts again. Given a length, a whole
number of minutes or hours (`30m`, `2h`), ris returns the item to
ready, for another seat to build on its checkpoint, where the limit
resets further off than that or at a time not known. `off` never does.

## The spot check: `[spot_check]`

### `spot_check.scope`

Default: `"codebase"`.

Where `ris audit --spot-check` draws the functions an auditor reads
once in a phase: `codebase`, from every file of source code;
`changeset`, from the files the phase changed; or `off`, no spot check,
and `ris phase close` does not ask for one.

### `spot_check.count`

Default: `12`.

How many functions a spot check draws.

## Recording pushes: `[push]`

Off unless set.

```toml
[push]
record = "reflog"
remote = "origin"
branch = "main"
```

### `push.record`

Default: `"off"`.

Whether ris records when each closed phase's work reached the remote,
so that metrics can run to the push. `off` records nothing. `reflog`
reads git's own record and reaches no network: when the person next
runs a command that reads git (`ris phase open` at the latest), ris
looks for each closed phase's closing commit on the main line's
remote-tracking branch and records once when the branch's reflog shows
it arrived, by a push from this checkout or a fetch. Where the reflog
no longer shows when it arrived, as for a phase closed long before the
key is turned on, nothing is recorded, and metrics give that phase no
push: the person or the advisor may record one with `ris phase pushed
P-n --at <time>`.

### `push.remote`

Default: unset.

With `branch`, the remote-tracking branch read,
`refs/remotes/<remote>/<branch>`, in place of the main line's upstream.
The two are given both or neither.

### `push.branch`

Default: unset.

The branch on `remote`; given with it or not at all.

## Prices: `[prices."<model>"]`

None unless given.

What a million tokens of each kind cost on a model, in US dollars, so
that `ris metrics` can split a phase's spend by kind of token. ris has
no price of its own: with no table, or for a model the tables leave
out, it says the split is not known. One table for each model, by the
model as `ris metrics` lists it, quoted where the name holds a full
stop, with all four kinds, each nought or more. The numbers below are
an example and no model's prices.

```toml
[prices."model-name"]
input = 1.00
output = 5.00
cache_read = 0.10
cache_write = 1.25
```

### `prices.<model>.input`

Required in each model's table. The price of a million input tokens.

### `prices.<model>.output`

Required in each model's table. The price of a million output tokens.

### `prices.<model>.cache_read`

Required in each model's table. The price of a million tokens read from
the cache.

### `prices.<model>.cache_write`

Required in each model's table. The price of a million tokens written
to the cache.

## Installing ris: `[install]`

Off unless given. For a project that builds ris itself: the person's
ris is rebuilt from the last merged commit, which passed every check,
and installed on their PATH, by `ris install` and on their next command
after a merge. The build runs in a checkout outside the repository.

```toml
[install]
build = "cargo build --release -p ris"
artifact = "target/release/ris"
to = "~/.local/bin/ris"
```

### `install.build`

Required in the table. The build command, run by `sh -c` in the
checkout of the commit.

### `install.artifact`

Required in the table. The built program, relative to the checkout.

### `install.to`

Required in the table. Where the program is installed: a path on the
person's PATH. `~/` is the home directory.

### `install.dir`

Default: `osiris/<repo>-<id>` in the user's cache directory, where
`<id>` tells apart checkouts with one name.

Where the checkout and the record of what was installed live, outside
the repository and every seat's sandbox. `~/` is the home directory.

## The map: `[map]`

What `ris map` marks beside what it finds for itself. Path patterns are
relative to the repository root, where `*` matches within a path
segment and `**` any number of segments.

```toml
[map]
contracts = ["docs/api.md", "src/wire/**", "**/*.proto"]
tests = ["**/tests/**", "**/*_test.go"]

[map.effects.rust]
database = ["crate::db"]
```

### `map.contracts`

Default: `[]`.

The files that are contracts and formats (a wire format's types, a
schema, the document describing an interface). A file matching one is
drawn as touching the outside, and is on the map even when it is not
source code.

### `map.tests`

Default: every file under a `tests`, `test` or `__tests__` directory,
and every file named as a test: `*_test.go`, `*.test.ts`, `*.spec.ts`
(and `.tsx`, `.js`, `.jsx`), `*_test.clj` (and `.cljs`, `.cljc`).

The files that are tests. A test file is left off the map and counted
in its totals instead. A file a `contracts` pattern matches stays on
the map. Given, the list replaces the default.

### `map.effects.<language>.<kind>`

Default: none beyond the lists ris ships.

Inside Rust, TypeScript, Go and Clojure files the map marks each line
that touches a database, the filesystem, the network or a process, by
the names the code uses (`std::fs::read`, `fs.readFile`, `os.ReadFile`,
`clojure.java.io/file`). ris ships a list for each language; these add
names, or the prefixes they lie under, by language (`rust`,
`typescript`, `go`, `clojure`) and kind (`database`, `filesystem`,
`network`, `process`).
