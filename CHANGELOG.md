# Changelog

One entry for each released version, the newest first. An entry says
what `ris` does as of that version, by area as `ris --help` groups its
commands, and what is known not to work or not to be built yet.

## 0.1.0

The first release. Osiris is a harness for directing several coding
agents on one git repository in four steps, all the person's: open a
phase, bring the agents up, review, close the phase. Its command is
`ris`. Everything it knows is in an append-only log kept in a SQLite
store under `.osiris/`, each event chained to the one before by its
hash. `ris --json` prints every view as JSON; `docs/json.md` describes
the contract and `docs/json.schema.json` is its schema.

### Set up: `init`, `up`, `down`, `seat`, `status`, `logs`, `watch`

- `ris init` makes a repository a project, tracked or, with `--local`,
  with nothing tracked changed. It writes the rules the agents read
  and a starter for the project's own rules, which the project edits.
- Seats are declared in `.osiris/config.toml`: a lead and builders,
  which write, each in a git worktree of its own; an auditor, which
  reviews and never writes; an advisor, which plans beside the person
  and never writes. A seat runs on Claude Code or on the OpenAI agent
  CLI (`codex`), with a model and a reasoning level of its own.
- `ris up` makes the worktrees and starts every seat's agent
  unattended, inside its agent tool's sandbox and limited to the
  commands its role and the project's allow lists give it. `ris down`
  brings the seats down: once each has finished what it holds, at its
  commit, or at once.
- A seat stopped on a usage limit is started again when the limit
  resets, where its tool gives the time as one instant. Its unfinished
  work is kept on a branch another seat can take up, and a seat can be
  held back near a limit so that the limit does not fall in the middle
  of an item. A seat whose tool could not reach its service is started
  again at lengthening intervals.
- `ris status` shows what each seat holds, the checks and merges under
  way and each seat's usage windows; `ris logs <seat>` shows a seat's
  runs with their tokens and spend; `ris watch` follows the log as
  JSON lines, for a client.
- While seats run, ris keeps the machine from sleeping for want of
  input.
- One supervisor process for a project starts the seats and the work
  that runs with no agent. What it prints is kept from one start to
  the next, and `ris status` shows the last of it where a supervisor
  ended without recording its end.
- A `ris` still running when a newer one writes to the log an event,
  a field or a value it does not know hands its command over to the
  installed program, or, where it has already written to the log,
  stops and gives the command to run again.

### Plan: `phase`, `item`, `decision`, `decide`, `eli5`, `action`

- A phase is a goal with a branch of its own, `phase/P-n` unless
  another is given. `ris phase open`, `ris phase review` and
  `ris phase close` are the person's steps; the close merges the phase
  into the main line, or waits for a git server to make that merge.
- Items are the work: added one at a time or imported from a file,
  tagged for a phase or left in the backlog, with dependencies given
  when an item is added or after, with a link to the merged work an item
  corrects and a record of who added it, and superseded or retired by
  the person. A seat that finds nothing left to build in an item asks
  the person to retire it.
- A seat takes a decision that is cheap to reverse itself and logs it.
  One that is expensive to reverse is queued for the person with its
  case, sets its item aside and never stops the phase. The person
  reads each with `ris eli5`, takes it with `ris decide`, or sends it
  back to be written again. What follows from a taken decision is
  tracked until a seat has turned it into items.
- `ris action` records something only the person can do, linked to the
  items it holds up.

### Work: `ready`, `claim`, `release`, `checkpoint`, `check`, `done`, `merge`, `after-merge`

- A seat claims an item from `ris ready`, builds it as one commit and
  hands it over with `ris done`. ris then runs the project's checks on
  the commit and merges it onto the phase branch with no agent
  running, one merge at a time, each rebased onto the merges before
  it. A failed check or a refused merge starts the seat again with the
  failure first in its inbox.
- A commit is held to one item and one seat by its trailers. Checks
  marked to run after merges run on the phase branch once a merge
  lands, and the phase does not close until each passes. Those
  checks, the closing checks and the `[install]` build of the person's
  own `ris`, which run outside any sandbox, build with a cargo home no
  seat may write.
- A check's output is kept as evidence, addressed by its hash.

### Talk: `inbox`, `send`

- Seats send each other typed messages about an item: a handoff, a
  question, a finding, a changed interface. `ris inbox` shows a seat
  what is current for it, with what it holds and what that needs next.

### Read: `show`, `summary`, `report`, `metrics`

- `ris show` prints any item, decision, action, phase, message or
  piece of evidence by its id. `ris summary` gives one picture of the
  open phase, and `ris report` the phases with every item and
  decision.
- `ris metrics` measures a phase: what it cost in tokens, spend and
  agent time, how it grew against how it merged, its rework, its
  failed checks and refused merges, and how the decisions written for
  the person fared when read.

### Review: `audit`, `map`, `leap`, `ui`

- An auditor seat reviews each item's change against its goal, sends
  findings to its author, reads each queued decision before the person
  does, reviews the phase's whole change for defects, for code that
  could be simpler and for what it exposes, and reads a random sample
  of functions against the project's rules. The project's
  configuration says which of the three reviews of a phase's whole
  change it wants. Merges never wait for it: findings are fixed
  forward.
- `ris map` shows what a phase, or any git range, did to the code, its
  files ranked by how closely to read them, for Rust, TypeScript, Go
  and Clojure. `ris leap` draws places in the code at random for the
  person to read and answer.
- Built with the `window` feature, `ris ui` opens one window on the
  work, kept current: progress, the map, the leap, the backlog, the
  decisions and the metrics. Without it the map is a page in the
  browser.

### Safety: `scan`, `verify`

- ris scans every text it is given, and the merge scans every line a
  commit adds and its message, for secrets and for the words the
  project's denylist holds, and refuses on a hit without echoing it.
  `ris scan` runs the same scan over the tree.
- `ris verify` checks the log's chain of hashes from its first event
  to its head.

### Not listed by `ris --help`: `skill`, `tool`

Two commands a person or a seat runs are in no area of the help, which
does not list them; the rules the seats read describe both.

- `ris skill` lists the procedures osiris ships (onboarding a project,
  writing a decision, the three reviews), `ris skill <name>` prints
  one, and `ris skill --install` writes them into the skills folder of
  each agent tool it finds.
- `ris tool` lists the commands of the project's own that the person
  declares in `.osiris/tools.toml`, each with what it is for, and
  `ris tool <name> [arguments]` runs one in the caller's worktree and
  prints what it printed. A seat that never writes to the tree, an
  auditor or an advisor, runs only a tool declared `reads_only`.

### Known not to work, or not built yet

- Agent tools: only Claude Code and the OpenAI agent CLI. A seat
  cannot run on Google's Gemini tool or on omp.
- Seats run as processes on the person's machine. Running a seat in a
  container is not built.
- No check runs on Windows: CI runs the checks on Linux, and the
  harness is developed on macOS.
- What holds a seat is not complete. A lead that can write its
  checkout's root can rename the `.osiris` directory and put a
  configuration of its own beside it. No test yet makes each attempt
  of a seat to act as the person and expects it refused. A seat that
  misbehaves is not noticed while it works: its run log holds every
  tool call, and nothing reads it during the run.
- An auditor works in the main checkout, whose files are the main
  line's, and reads the phase's work through git. A review of one
  phase by several auditors on different models is not built.
- `ris merge` takes any line of a commit message that begins with
  `Item:` or `Agent:` as a trailer, where git reads trailers only from
  the message's last paragraph.
- `ris down --now` can signal a process group that is not the seat's,
  where a process id the log holds has since been given to another
  process.
- `ris import` can write part of its file, or link its entries
  wrongly, when another process writes to the log while it runs.
- Where a git server makes the closing merge, the rules file a project
  commits is not rendered again at the close; the person renders and
  commits it.
- A closed phase's count of items carried over, in `ris report`, drops
  when one of them merges in a later phase.
- The Map view of `ris ui` takes in a change to the project's
  configuration only when the window is closed and opened again, and
  the window `ris map` opens on its own is served without the content
  security policy the window on the work has.
