# The `--json` contract

Every `ris` command takes `--json`. The output is for programs: a GUI,
a daemon, a script. Format 1 is described here. Within a format, keys
may be added to `data`; a key is never removed, renamed or given a new
shape without a new format number, so a client ignores keys it does
not know.

## Envelope

Every outcome is one JSON document on stdout, success or failure:

```json
{"format": 1, "ok": true, "data": { ... }}
```

```json
{"format": 1, "ok": false, "error": {
  "kind": "refused",
  "message": "refused: no item I-9",
  "next": "list items with `ris ready` or `ris report`",
  "refusal": {"unknown_item": "I-9"}
}}
```

- `ok` always agrees with the exit status, which keeps its meaning:
  0 success, 1 an error, 2 a refusal or a leak, 3 a failed check.
- Nothing is written to stderr in JSON mode.
- `error.kind` is one of `refused`, `leak`, `role_forbids`,
  `check_failed`, `checks_failed`, `not_a_project`,
  `already_a_project`, `config`, `unknown_agent`, `no_actor`, `contended`, `store`,
  `io`, `other`. `next` is the suggested next step, or null.
- Some kinds carry details: `refused` has `refusal` (the core's reason,
  as `{"<reason>": ...}`), or for a seat refused new work while it holds
  back near its usage limit, which the core does not decide, `seat` and
  a null `refusal`; `leak` has `hits`, each with `file`, `line`
  and `category` and never the matched text; `checks_failed` has
  `item`, `stage` and `failed` (`check` and `evidence`); `role_forbids`
  has `seat` and `role`.

## Streams

`ris log` and `ris watch` print one envelope per line, each with one
event as `data`. Without `--json` they print bare event lines.

`ris logs <seat> --follow` prints one envelope per line of the run's
output as it is written, each with `seat` and `line` as `data`. Without
`--follow`, `ris logs` is one document with `seat` and `lines`. With no
seat, `ris logs --follow` streams every seat's output the same way, one
line of output per envelope, and ends once no seat is running; without
`--follow` it is one document whose `lines` are each `seat` and `line`.
Where a run's output gives the model the tool used, as Claude Code's
does, a run's first line is `model: <model>`, followed in brackets by
the model its seat's binding asked for where that differs, or by the
tool's default where the binding gave none; and the next is
`plugins: <names>; MCP servers: <names>`, what the run loaded of the
person's own setup (`none` for an empty list). For a tool whose output
gives neither, as the OpenAI agent CLI's does not, a run's first line
is `plugins and MCP servers: not listed in this tool's output`.

## Values

- Ids are strings in display form: `"I-7"`, `"D-5"`, `"A-2"`, `"P-1"`,
  `"M-3"`, and evidence as `"E-<64 hex>"`.
- What an item is blocked on is typed: `{"kind": "decision", "id": "D-5"}`,
  `{"kind": "item", "id": "I-3"}` or `{"kind": "action", "id": "A-2"}`.
- An item record gives its `state` as a lowercase word (`ready`,
  `claimed`, `blocked`, `done`, `merged`, `superseded` or `retired`).
  A `ready` item with an
  unmerged dependency also has `waiting_on`, the ids it waits on; the
  text output shows it as `waiting`, and `ris ready` leaves it out.
- Graph edges (`ris summary`'s `graph`) have `from`, `to` and `kind`:
  `blocks` (the target waits), `informs` (it proceeds), `met` (the
  target depended on an item that has merged) or `reworks` (the target
  corrects the source's merged work, and waits on nothing). Graph nodes
  have `id` and `state`, and an item node has its `phase`.
- An item gives the merged work it corrects in `reworks`, an item id,
  absent when it gives none; `depends_on` keeps its form and meaning.
  `ris show I-n` adds `reworked_by`, the items added to correct its
  merged work, in the order added. `ris item add --reworks I-n` writes
  the link as `reworks` on its `item_added` event, left out of the
  event when absent, and is refused with `{"reworks_unmerged": "I-n"}`
  for an item that has not merged. `ris item add` whose goal cites a
  message that is a finding about an item that has merged, with neither
  `--reworks` nor `--no-rework`, is refused with
  `{"finding_not_reworked": {"message": "M-n", "item": "I-n"}}`;
  `--no-rework` writes no link.
- The findings an item is for are `findings` on its `item_added`
  event, the ids of the messages its goal cites that were sent with
  `--kind finding`, in the order first cited; it is left out when
  empty, and is empty for an item added with `--no-rework`, for a spot
  check's or a leap's finding, and for every item added before ris
  recorded it. `ris item add` whose goal cites a finding that an item,
  neither retired nor superseded, is already for is refused with
  `{"finding_has_item": {"message": "M-n", "item": "I-n"}}`, unless it
  gives `--further`, which writes `"further": true` on the event (left
  out when false), so that such items can be counted. Where no such
  item is for a finding the goal cites, `--further` is not needed: the
  add is applied and writes no `further`.
- `ris item changed <path>:<line>`: `path`, `line`, `commit`, the
  commit `git blame` gives for the line in the current checkout (null
  where it is not committed yet), and `item`, the item the log records
  as merged at that commit, or else the merged item its `Item:` trailer
  cites (null where it is no item's, and where the trailer cites an
  item that has not merged).
- Hashes are 64 lowercase hex characters.
- Actors are typed: `{"kind": "person"}` or
  `{"kind": "agent", "seat": "heron"}`.
- Events are the stored form (event format 3): `structure.event` is a
  snake_case name such as `"decision_raised"`.

## What a client reads most

- `ris summary`: `inbox`, `report`, `ready`, `graph` and `checks`
  (what running the person's action checks did, often empty). By
  default these cover the open phase alone. The `graph` is then the
  phase's picture, which is all the text output draws: every item of
  the phase in whatever state, each unmerged item of an earlier phase
  that one of them waits on, and the decisions, open or sent back to
  be written again, and open actions attached to any of those, whatever
  phase raised them; `unlinked`
  counts the nodes with no edge, which are listed all the same.
  `carried_over` counts the unmerged `items`, the open `decisions` and
  the decisions `sent_back` to be written again
  outside the open phase that are left out. `supervisor` is where the
  process that starts the seats stands: `alive`, and `due` (a seat is
  running, brought up by `ris up` and not started yet, or waiting for
  more work, which nothing acts on while it is not alive; `ris up`
  starts it). When the supervisor is down and the log holds a `supervisor_ended`
  event, `supervisor.last_end` gives the latest such event’s `reason`. Its value
  is `nothing_left`, `another_alive`, `handed_over`, or an object with `error`
  set to the CLI error kind. The installed ris records a handover when it takes
  over. While down, `supervisor.latest_run` identifies the most recent lock owner
  by its `started` event sequence and gives its matching `end`, or `null` if
  it ended without a record. An exit by a competing supervisor still updates
  `last_end`. Logs without a recorded start omit `latest_run`.
  If an error prevents the log write itself, the supervisor reports the
  failed write on its error output, which goes to
  `.osiris/runs/supervisor.out`. Each supervisor `ris up` starts appends to
  that file, which is cut from its oldest end to 256 KiB as it is opened,
  and prints a line there with the event number of each start it records.
  Where `end` is `null`, `latest_run.said` gives the last ten lines printed
  there after that start's line, oldest first, and is otherwise empty.
  `next_phase` is `null`
  with a phase open; with none open it is the `phase` that opens next
  and the `items` tagged for it. `phase_state` is where the open
  phase stands, `null` with no phase open: `line` (the one line the
  text output opens with), `items` (the phase's items, superseded and
  retired ones left out), `merged`, `in_progress` (claimed, or done and not yet
  merged; each an `item` and the `seat` on it), `set_aside` (the
  blocked items' ids), `not_started`, `open_decisions` (the phase's
  open substantive decisions, which wait on the person), `follow_ups`
  (how many taken decisions, of any phase, wait for a follow-up, held
  by a seat or not: what `ris decision follow-ups` lists), `faults` (the
  seats with a setup fault), `running` (the seats whose agent is
  running; a run whose process is gone is not counted) and
  `ready_to_close` (every item merged, and at least one) and
  `reviewed` (the person's review with `ris phase review` stands at
  the tip of the phase's work now, as `ris phase close` asks: nothing
  has reached the phase's branch since). `reviews` is where each of
  the three reviews an auditor does over the phase's whole change set
  stands, in the order code, simplify, security: its `kind` (`code`,
  `simplify` or `security`), the `skill` it follows (the name `ris
  skill` takes), `done` (one is recorded for the phase), and for the
  latest one recorded the `seat` that did it, the `tip` it read (the
  commit at the head of the phase's work then; `null` when the project
  is not in git) and `merged_since` (how many of the phase's items
  have merged after it); the three are `null` for a kind not done.
  `spot_check` accompanies the reviews in summary phase state, status and
  phase review. Its `state` is `off`, `missing` or `done`. A completed check
  carries the auditor `seat`, the number of `places` read and the number of
  finding `items` recorded by completion. Status gives `null` outside a phase.
  `skipped` says the phase was closed without the kind. `off` says the
  project's configuration, as it is read now, turns the kind off: the
  `reviews` line of `.osiris/config.toml` leaves it out, or, on the spot
  check's row in `ris metrics`, `[spot_check] scope` is `off`; a kind
  turned off is not due and `ris phase close` does not ask for it, nor
  lists it in `skipped_reviews`. An item merged
  after a review does not undo it. `merged`,
  `in_progress`, `set_aside` and `not_started` add up to `items`. It
  is the open phase's whether or not `--all` is given, though only the
  default text output shows the line. `seats` is every configured
  seat, as the text shows them under that line: `seat`, `role`,
  `running` (its agent is running now; a run whose process is gone is
  not), `claim` (the item it holds, or `null`), `activity` (for a
  running seat, as in `ris status`), `stopped` (for a seat that has
  run and is not running, why, as in `ris status`), `stop_said` (that
  stop in the words the text gives it: `waiting for` the seat's work,
  or `stopped: ` and why; `null` where `stopped` is), `attended` (the
  person runs it, and `ris up` does not start it), `next` (the
  command that brings a seat that is not running back; `null` while
  it runs and for an attended seat) and `next_said` (what brings it
  back, in the words the text gives after its state: for a seat that
  waits, that it starts again by itself and that `next` starts it
  now; for one stopped otherwise, whether anything starts it again and
  what comes before `next`; `null` where `next` is), `in_hand` (every
  item it has in hand, in id order: those it claimed and those it
  finished that have not merged), `waits` (what its items in hand and
  set aside wait on, as in `ris status`), `faults` (its setup faults,
  as in `ris status`) and `run` (its latest run: `started_at` and
  `ended_at`, in milliseconds since the Unix epoch, `ended_at` null
  while it runs and where its stop is not recorded yet, and `closing`,
  the whole of the last thing the seat said in that run, in its own
  words, null while it runs or where it said nothing; `run` is null
  before its first run). `all` says whether `--all` was
  given, in which case nothing is left out and the `graph` is the work
  in motion in every phase: decisions open or sent back to be written
  again, open actions and unmerged items, where only nodes with an edge are listed.
- `ris phase review`: `phase`, `tip` (the commit at the head of the
  phase's work that was reviewed; `null` when the project is not in
  git), `taken` (decisions taken during the review's walk of the
  queue; with `--json` there is no walk, so none), `open` (substantive
  decisions still open) and `map` (the change set, as `ris map --json`
  gives it; `null` when it cannot be read). `reviews` is the auditor's
  three reviews of the phase, as in `phase_state` above, and `raised`
  the items those reviews raised, each once in id order: its `item`,
  the `kinds` that raised it, its `state` and its `phase` (`null` in
  the backlog). The review is recorded as a
  `phase_reviewed` event carrying `phase` and `tip`. `ris phase close`
  refuses unless the latest review stands at the tip of the phase's
  work now; `--unreviewed` closes without one.
- `ris phase close`: `skipped_reviews`, the kinds of the auditor's
  reviews the close went without: those its flags skipped
  (`--skip-code-review`, `--skip-simplify`, `--skip-security-review`,
  `--skip-spot-check`, or `--skip-reviews` for all four) that had no review recorded. A
  skipped spot check has kind `spot_check`. A kind that was done is not listed, nor
  one the configuration's `reviews` line leaves out, which the close does
  not ask for. Each is written just before the
  close as a `review_skipped` event carrying `phase` and `kind`. Before
  those, every close writes one `reviews_asked` event carrying `phase`
  and `kinds`, the kinds the configuration asked of the phase (the three
  reviews its `reviews` line holds, then `spot_check` unless the spot
  check's scope is `off`). With a
  kind neither recorded nor skipped the close fails with an `other`
  error listing the kinds missing, and the phase stays open. The flags
  leave the checks and the person's own review as they are.
- `ris phase close` where the closing merge is left to the git server
  (`merge_on_close = false`): the close of a phase whose work it found
  on the main line writes, after the phase's own events, a
  `phase_merged` event carrying `phase`, `first` and `last`, the commits
  on the main line where the work starts and ends (the same commit
  when one carries all of it). `ris map P-n` for that phase reads them:
  its `tip` is `last`, its `base` the commit before `first`, and its
  `tip_ref` says `the work of P-n on <main line>`. Until the work is
  found the close fails with an `other` error and the phase stays open;
  `--merged-at <commit>` gives the commit for a merge it does not
  recognise.
- `ris report` (and `phase` in `ris phase close`'s data): `tally`,
  the items the phase `opened_with` (those tagged for it before it
  opened that `ris phase open` brought in, not those it moved on), the
  phase's `planned` items (added while it was open, wherever each was
  tagged for), `added_to_phase` (those of `planned` added to the phase
  itself, not with a tag for another phase or for the backlog; an item
  the person moved out of the phase afterwards was still added to it),
  the `merged` count (merges made while it
  was open, carried-in items included), `in_the_work` (the items tagged
  for the phase that are neither merged, superseded nor retired: as
  they stand for the open phase, and as its close found them for a
  closed one) and `carried_over` (items, from
  any phase up to it, neither merged, superseded nor retired, the
  backlog included; for an open phase, what would carry over if it
  closed now). The two count different sets, `carried_over` the wider:
  `in_the_work` only the phase's own items. The text gives the tally
  on its second line, under the phase's own, and says of the first
  that it counts the phase's own items and of the second that it
  counts the backlog too. `retired` counts
  the items the person has retired in the whole project; the report
  lists none of them, and its text gives the count on a `retired:` line
  when there is at least one. `phase.branch` is the name the phase's
  branch was given when it opened, or `null` where it took the default,
  `phase/P-n`; the text gives it on a `branch:` line when there is one.
- `ris ready`: for a seat, the open phase's items it may claim and no
  other. For the person, those first and then every other item that
  could be claimed were it in the phase: the backlog, and what is
  tagged for later phases.
- An item's `phase`, wherever an item record appears, is its tag: the
  phase it is in, a later phase it is planned for, or `null` when it
  has none, which is the backlog. `ris item add` gives `item` and the
  `phase` it was tagged for: the open phase, or what `--phase P-n` or
  `--phase none` gave, or `null` with no phase open. `ris item phase
  I-n <P-n|none>` gives the same two keys for an item nobody has
  started. The event `item_added` carries the phase open when the item
  was added, `null` when none was, and `by`, the actor who added it:
  the one who ran `ris item add`, `ris phase open` for the docs item it
  adds, `ris import` for an imported item, or the seat or person whose
  finding at a drawn place (`ris audit --pick`, `ris leap`) added it. `by`
  is left out of events written before it existed, which keep their
  hash. `ris show I-n` gives it as `added_by`, absent where the event
  does not record it, and its text says `added by:` with the person,
  the seat, or `not recorded`. Every later change of tag is an
  `item_scoped` event (with `item` and `phase`, `null` for none): one
  for a tag given at `ris item add` that is not the open phase, one
  for `ris item phase` and `ris item bring-in`, one per item whose tag
  `ris phase open --move-on` moves to the next phase, and one per
  unmerged item of a phase when it closes, after its `phase_closed`
  event. An item's current phase is the phase of the last of its
  `item_added` and `item_scoped` events; the phase it was added in does
  not change, and a phase's `tally` counts by that. The refusals:
  `{"phase_is_closed": "P-n"}` for a tag citing a closed phase,
  `{"already_tagged": {"item", "phase"}}`,
  `{"scope_is_for_the_person": "I-n"}` for a seat moving an item into
  or out of the open phase, and `role_forbids` for a seat that is not
  an advisor tagging for a phase that is not open.
- `ris item bring-in I-n`, the person's only: `item` and the open
  `phase` it is now in. A claim of an item outside the open phase is
  refused with `{"not_in_open_phase": {"item", "phase"}}`, `phase`
  being `null` when the item has none, and an agent's bring-in with
  `{"bring_in_is_for_the_person": "I-n"}`.
- `cited_changed`, the code an item cites that has changed since the
  item was written: a list, in path order, of each file the item's
  goal cites by its path that a merge recorded after the item's
  `item_added` event changed, each with `path` and `by`, the items
  merged at the commits that changed it, in the order merged. A word
  of the goal is a cited file where it is the path of a file one of
  those commits changed, with the brackets, quotes and punctuation
  around it and a line after a colon (`src/main.rs:12`) left off; a
  directory is not a file. The list is empty where no cited file
  changed. `ris show I-n` and each item of `ris report` carry it,
  left out for an item that is merged, superseded or retired; `ris
  claim I-n` (the brief), `ris item phase` and `ris item bring-in`
  carry it for their item. It is left out wherever git could not be
  asked for the commits' files, and a commit git no longer holds
  counts for nothing. Where the list is not empty the text of `ris
  show`, the brief, `ris item phase` and `ris item bring-in` has one
  line for it, `cited code changed since this item was written:
  <path> by <items>; read it before building`. It reports and refuses
  nothing.
- `ris item depend I-n --on I-m [--on I-k ...]`, anyone's, for a
  dependency found after the item was added: `item`; `added`, the
  items given that it did not depend on already, each once, in the
  order given; `depends_on`, every item it depends on now; `waiting_on`,
  those of them not merged, a replaced one given by its replacement;
  and `holder`, the seat that has the item claimed, which is to release
  it, or `null`. While `waiting_on` holds an item, `ris ready` leaves
  the item out and a claim of it is refused with `dependencies_open`.
  One `item_dependency_added` event records it, with `item`,
  `depends_on` (what `added` gives) and `by`, the actor who recorded it;
  an item's dependencies are those of its `item_added` event and of
  each `item_dependency_added` event after it. It takes an item that is
  ready, claimed or blocked; a done, merged, superseded or retired one
  is refused with `illegal_item_transition`. The other refusals:
  `{"would_wait_on_itself": {"item", "on"}}` where `on` is the item or
  waits on it, directly, through other items or through an item it
  replaced, and one such item refuses the whole command;
  `{"already_depends_on": "I-n"}` where the item depends on every item
  given already; `{"depends_on_retired": "I-m"}`; and `unknown_item`.
- `ris item retire I-n [I-m ...] --reason "<why>" [--kind <kind>]`, the
  person's only:
  `items`, those retired, each once, in the order given. One
  `items_retired` event records them all, its text part carrying the
  one `reason`. The event carries `kind`, why the items leave the work
  (`built`, merged work already does what they ask; `duplicate`,
  another item asks for the same; `unwanted`, the work is no longer
  wanted), where `--kind` gives one, or else where every item given has
  an open request to retire it and those requests carry the same kind;
  otherwise it has no `kind`, as an event written before retires
  recorded one has none. Nothing is decided from the words of the
  reason. A retired item's `state` is `retired` and its record
  carries `retired_reason`; it is final, never offered, claimed,
  brought in or tagged, and `ris summary --all` leaves it out. It takes
  an item that is ready, blocked, claimed, or done and never merged; a
  merged, superseded or retired one is refused with
  `illegal_item_transition`, and one refusal refuses the whole command.
  A claimed item's claim ends with it, and the seat that held it is
  sent a `handoff` about it saying so. The other refusals:
  `retire_is_for_the_person`, `retire_needs_reason` (an empty reason),
  `nothing_to_retire`, `{"retire_while_merging": "I-n"}` while the
  item's merge is in the line of merges, asked for and not yet made,
  refused or gone, `{"retire_waited_on": {"item", "waiting"}}` when an
  item that is not merged, superseded or retired, and not given in the
  same command, waits on it (directly, or through an item it replaced),
  and
  `{"depends_on_retired": "I-n"}` for `ris item add --depends` citing a
  retired item, `{"reworks_unmerged": "I-n"}` for `ris item add
  --reworks` citing an item that has not merged, and
  `{"finding_not_reworked": {"message", "item"}}` for `ris item add`
  citing a finding about merged work with neither `--reworks` nor
  `--no-rework`, and `{"finding_has_item": {"message", "item"}}` for
  `ris item add` citing a finding another item is already for, with
  neither `--further` nor `--no-rework`. A retirement closes the item's open request to
  retire it, if it has one.
- `ris item retire-request I-n --reason "<why>" [--kind <kind>]`, a
  writing seat's or
  an auditor's (an advisor is refused it by its role): a request that
  the person retire an item in which there is nothing left to build,
  with the reason, which cites the merged commit or item that does the
  work. It is not a decision, and no decision is raised or taken
  anywhere in its flow. `item`; `refused`, `false`; `seat`, the seat
  that asked; and `state`, the item's state after, `blocked`. One
  `retire_requested` event records it, with `item` and `by`, and with
  `kind` (as on `items_retired`) where `--kind` gives one, its text
  part carrying `reason`, and an `item_blocked` event sets the item
  aside on `{"kind": "retire_request"}`, a blocker with no `id`, beside
  what it was set aside on already. It takes an item that is ready,
  blocked, or claimed by the seat asking, which gives the claim up; a
  done, merged, superseded or retired one is refused with
  `illegal_item_transition`, and one another seat holds with
  `not_the_claimant`. The other refusals: `retire_request_is_for_a_seat`
  (the person asking, who retires the item instead),
  `retire_already_requested` (a request is open already),
  `retire_needs_reason` and `seat_paused`. The open requests are in
  `retire_requests` of `ris status`, of `phase_state` in `ris summary`
  and of the Decisions view's document, each with `item`, `seat`,
  `reason` and `said`, the line the text shows; they are counted apart
  from `open_decisions`.
- `ris item retire-request I-n --refuse --reason "<why>"`, the
  person's only: refuses the open request. The same keys, with
  `refused` `true`, `seat` the seat that asked and `state` `ready`, or
  `blocked` where something else still holds the item. One
  `retire_refused` event records it, with `item` and `message`, and no
  text part: the reason is the body of `message`, a `message_sent` of
  kind `handoff` from the person to the seat that asked, about the item,
  written with it; an `item_ready` follows where nothing else holds the
  item. Refused with `retire_refuse_is_for_the_person` (a seat
  refusing), `no_retire_request` (none is open) and
  `retire_needs_reason`.
- `ris inbox` as the person: `decisions` waiting, `actions` for the
  person, and `checks`.
- `ris inbox` as a seat: `holding`, the items it has in hand: those it
  has claimed, and those of the open phase it finished (done) that have
  not merged (a done item of a phase that closed without its merge is
  not in hand, here or wherever an item in hand is spoken of);
  `next`, for each of them in the same order, its `item` and `next`,
  what it needs next in words ending in the command that carries it
  on, `ris done` (after its commit where the seat's branch carries
  none, or its fix where its hand-over failed), or while it is handed
  over the end of the session;
  `case_again`, where there is any, the decisions whose case the seat
  is to attach again for an auditor's failed reading, in the order of
  `messages`, each its `decision`, `finding` (the message that carried
  the reading's finding) and `next`, the words the text gives under
  that message, holding the command that attaches the case again,
  `ris decision explain D-n` (left out where there is none);
  `messages`, every message sent to it, oldest first; `current`, the
  ids of those that are current, newest first: about an item not yet
  merged, retired or superseded, or sent since the open phase opened;
  and `earlier`, how many of `messages` are not current. The text shows
  the current ones and counts the rest, or with `--all` shows the rest
  after them; the JSON is the same either way.
- `ris claim I-n` (the brief) carries `messages`, the messages about
  the item or an item it replaced that the claiming seat did not send,
  newest first, at most eight, each its `id`, `kind` and `from`, and
  `messages_left_out`, how many older ones it left out. It carries
  `checkpoint`, the checkpoint that stands for the item, as `ris
  status` gives one (`item`, `branch`, `seat`, `commit`,
  `left_unmerged`, `keeps`), or null where none does; `ris show I-n` carries
  the same under `checkpoint`, left out where none does. It carries
  `passed_on`, where ris last passed the item on from a seat stopped
  on a usage limit and it has not merged since: `from`, the seat; `at`,
  when, and `resets_at`, when that seat's limit resets, in milliseconds
  since the Unix epoch, left out where its tool gave no time; `files`,
  the files the checkpoint changes; and `words`, the last of the seat's
  own words; the last two left out where not recorded. It is null
  where the item was not passed on; `ris show I-n` carries the same
  under `passed_on`, left out then. `ris show I-n`
  carries the same messages in full under `messages`, every one, as
  the seat or person running it reads them. It also carries `tokens`,
  what the runs that worked the item used on it, summed over every
  `run_used` event whose `shares` list it: one entry for each seat and
  model, in the order first met in the log, with `seat`, `model` (null
  where the runs' output gives none), `exact`, the tokens exactly the
  item's, and `shared`, each set of items whose work some tokens were
  used across and not divided (the item among them; the item alone
  where the other work was no item's), with those `items` and their
  `tokens`. A count is null where a run that gave it some could not
  say it; an entry with no exact share has zeros there.
- `ris audit`: `queue`, the open phase's done and merged items the
  caller has still to review, each with its `id`, `phase`, `goal`,
  `state` and `checks`; with `--all`, earlier phases' too; and
  `reviews_due`, the kinds of review of the whole phase an auditor has
  still to do: those the open phase has none recorded for, once every
  item of the phase has merged, and empty before then, for the person
  and with `--all`. For an agent, a done item is in `queue` only once
  a commit of it stands to be read: its seat has handed it over (`ris
  done`) and its merge has not been refused since. Until then it is in
  `awaiting_commit`, each with its `item` and `seat`, the seat that is
  to hand it over; empty with none, and for the person. With an
  item, the review recorded: `item` and `by`. With `--review
  <code|simplify|security>`, an auditor's review of that kind over the
  open phase's change set, recorded: `phase`, `kind`, `seat`, `tip`
  (the commit at the head of the phase's work; `null` when the project
  is not in git) and `raised` (the items given with `--raised`, which
  the review added for what it found). It is written as a
  `kind_reviewed` event carrying the same five; a kind recorded again
  stands beside the earlier record, and the later is the one read.
  With
  `--file <path> --risk <low|medium|high> --reason "<one line>"`, an auditor's risk
  judgement of a file the open phase changed, recorded: `phase`,
  `path`, `level` and `seat`. The map document carries it (below).
  An auditor's queue includes `spot_check_due` with the open phase ID
  while its spot check is owed: from when it is due until `ris audit
  --review spot-check` records it, whether or not its pick is drawn.
  Beside it, `spot_check_drawn` says whether the pick is drawn: `false`
  when the next step is `ris audit --spot-check`, `true` when it is to
  read the pick and record the review. `ris audit --spot-check` returns `phase`,
  `pick` (the event number), `commit`, `places` and `off`. Each place
  gives its path, function, inclusive line range (`start`, `end`) and
  whether the phase changed the file. When the configuration turns the
  check off, `pick` and `commit` are null and `places` is empty.
  A finding records the pick, one-based place, new item, goal,
  originating phase item (`about`) and destination phase, null for the
  backlog. The phase report includes sampled place and finding item
  counts under `spot_check`. Phase review includes the recorded picks
  and findings under `spot_checks` and `spot_findings`.
- `ris leap`, the person's: a leap drawn, `phase`, `draw` (the event
  number, which an answer gives as `--draw`), `commit` and `places`,
  the same whether the leap is printed (`--list`, or wherever no window
  is opened) or shown in the window on the work.
  Each place gives its one-based number `place`, the fields of a spot
  check's place (`path`, `function`, `start`, `end`, `changed`), `code`
  (those lines at `commit`, each ending in a newline), `last_changed`
  (`commit`, and `item`, `goal` and `phase` of the merged item whose
  work it is, each null where it is no item's; null where git blames no
  commit), `risk` as the map gives the file, null for a file the phase
  did not change, `dependents`, and `spot_picks`, the picks of any
  phase that drew the function. `ris leap --answer` returns `goal`,
  `draw`, `place`, the new `item`, `about`, `phase` (null for the
  backlog) and `spot`: each pick that drew the place, with `pick`,
  `seat` and `found`, the `item` and `goal` its findings there added.
  `ris leap --nothing-wrong` returns `draw`, `place` and `spot`, and
  adds no item; the log records it as `leap_nothing_wrong`, with
  `phase`, `draw` and `place`. The draw itself is recorded as
  `leap_drawn`, with `phase`, `tip` (the commit drawn at) and `count`,
  and an answer as `leap_finding`, with `phase`, `draw`, `place`,
  `item` and `about`, after the event that adds its item.
- `ris status`: `follow_ups`, how many taken decisions wait for a
  follow-up, as the phase state counts them; `reviews`, the auditor's
  three reviews of the open phase as `phase_state` gives them in `ris
  summary`, empty with no phase open; `supervisor`, as `ris summary`
  gives it; and `seats`, each with its role, place, branch,
  `claim`, the item it has in hand (one it claimed, or one it finished
  that has not merged), and `claim_state`, that item's state, `claimed`
  or `done` (both null when it holds none), `paused`, `stop_at` (how far
  a paused seat goes before it stops, as `ris down` was given it:
  `claim`, `commit` or `now`; null where it is not paused), `finishing`
  (brought up by `ris up --finish` and its run not yet stopped),
  `running` (its agent is running now; a run whose process is gone is
  not running, though its stop is not yet recorded) and `activity`: for
  a running seat with a run
  file, `last` (what it last ran or said, or null), `quiet_seconds`
  since its output last changed, and `stuck` (quiet for longer than
  `[runner] quiet_after_seconds`); null otherwise; and `faults`, the
  setup faults the seat reported with `ris seat fault` since its latest
  run started, oldest first; `waits`, what its items wait on: for each
  item in hand, each dependency not yet merged, and for each item it
  set aside, each thing it is set aside on, each as `item`, `on` (the
  id of what it waits on), `state` (that thing's state in words: for an
  item `done, not merged`, `claimed by` its seat or its state as `ris
  summary` shows it; for a decision `open`, `taken`, `sent back to` its
  raiser `to be written again` or `superseded by` the one that replaced
  it; for an action `not done` or `done`) and `said` (the wait in the words the
  text gives it, `I-7 waits on I-3 (done, not merged)`), empty where
  nothing waits; and `stopped`, for a seat not running that
  has run, why it stopped (null otherwise): `reason`, the first of
  `usage_limit` (the agent tool's last result says it hit its usage
  limit), `setup_fault` (it reported one in that run, which stands),
  `paused` (by the person), `fault_over` (it reported setup faults in
  that run, each about an item it held that has merged since, so it is
  treated as a seat whose run stopped for want of work), `work_ready` (its run finished normally holding no item
  while the open phase has an item it could claim: ready, with every
  dependency merged, for a lead or a builder), `nothing_left` (its run
  finished normally holding no item, with none it could claim),
  `holding` (its run finished normally with an item in hand, claimed
  or done and not merged), `no_result` (its run was cut off before
  the agent tool reported a result: killed, or the tool did not
  start), `unreachable` (the agent tool could not reach its service,
  as the log's `run_stopped` of that run records), `error` (the agent
  tool reported an error of another kind) and `waiting`
  (its run finished as for `work_ready`,
  `nothing_left`, `holding` or `fault_over`, and the supervisor, which is alive,
  starts it again once there is more for its role while the phase it
  stopped in is open, where `[runner] wait_for_work` is on, or once
  what an item it had stopped with waits for comes), and `held_back`
  in place of any of these but `usage_limit`, `setup_fault` and
  `paused`, while a usage window of its account is at the share its
  binding's `hold_back` sets: it takes nothing new until that window
  resets, and its `held_back` gives `windows`, each with `window`, the
  tool's name for it, `used`, the share used as a whole percentage,
  `threshold`, the share set (`"90%"`), and `resets_at`, and `until`,
  the last of their resets, in milliseconds since the epoch (null for
  any other reason); `resets`, for `usage_limit`, when the limit resets in the
  tool's own words, or null. For example, a tool can report a clock time
  without a date or zone. Clients can display this string verbatim.
  `said_at`, for `usage_limit`, is when the seat's run stopped on the
  limit, in milliseconds since the Unix epoch, as the log's
  `run_stopped` of that run records it: its `ended_at`, the last change
  of the run's output, for a stop recorded after the run's process was
  gone, and otherwise the event's own time, at which the run ended,
  never the time a late stop was recorded. `resets` and `words` are the
  tool's words at that time, not a reading taken now, and `words`
  gives the time. It is null where the log records no stop of that run,
  and for any other reason.
  `restarts_at`, for `usage_limit`, and for `held_back` where its run
  stopped while it held back, is when the supervisor, which is
  alive, starts the seat again because its limit has reset, in
  milliseconds since the Unix epoch. It is null where nothing starts it
  by itself: the tool gave no reset that specifies one instant, `[runner]
  wait_for_work` is off, the seat was paused or a start of it failed
  since, the phase it stopped in has closed, or no supervisor is alive.
  For `unreachable`, `restarts_at` is when the supervisor starts the
  seat again for its next run to try the service: a minute after the
  stop, and after each further run in a row that ended the same way
  twice as long, to thirty minutes at most. It is null after 25 such
  runs in a row, since when the person last brought the seat up, and
  where a usage limit's would be.
  `ready`, for `work_ready`, gives the ids of
  the items it could claim, in id order, and empty for any other
  reason; and `waits_on`, for `waiting`, what the items it had when its
  run stopped, in hand or set aside, wait for, each in a few words
  (`a refusal of I-7's merge`, `D-4 to be taken, for I-7`, `I-5 to
  merge, for I-7`, `a message about I-7 or to rook`), and empty where
  it had none and for any other reason; `words`, the reason in the
  words `ris status`, `ris summary` and the Progress view show; and
  `last`, the last line of its latest run, leaving out the record
  that ended it, or null where the run said and did nothing: `text`,
  on one line and cut as `activity.last` is, and `own_words`, true
  where it is the start of what the seat last said and false where it
  is what it last did; `checkpoints`, the checkpoints that stand for
  the items it has in hand, empty where none does, each with `item`,
  `branch` (`checkpoint/I-n`), `seat` (whose unfinished work it holds),
  `commit` and `left_unmerged` (true where the seat's worktree held an
  unfinished rebase or unmerged paths, which stay there, so that the
  commit holds what the seat's branch held and nothing of the
  worktree), and `keeps`, the commit of the checkpoint of the item made
  before it, where this one has that one as its second parent, so that
  its own tree holds that one's work only where the seat had taken it
  in, left out where it keeps none; `checkpoints_refused`, the items it has in hand of which
  the latest attempt at a checkpoint made none, each with `item` and
  `why`, empty where there is none; `runner`, the name of the runner adapter the seat's next run
  uses (`claude` or `codex`); `model`, the
  model the seat's binding asks for, in the tool's own naming, or null
  where the binding gives none and the seat runs on the tool's
  default; `reasoning`, the reasoning level the seat's next run is
  given, its binding's or `medium` where the binding gives none;
  `person_setup`, whether that run loads the person's own setup for its
  agent tool (as the binding says, else as `[runner] person_setup`
  says, else true); and `held_by`, what holds the seat on that agent tool, a line each, where
  that is not the per-role list of commands alone: empty for `claude`,
  and for `codex` the sandbox with a hook that refuses a command
  outside the list and fails open, and the two features of that tool
  its limits rest on; and `last_run`, what the seat's latest run that
  has stopped used, as its `run_used` event records it (below), or null
  before a run has stopped and where that run's output reported no use:
  `run`, the sequence number of the event that started it, which its
  file under `.osiris/runs` carries; `length_ms`, from its start to the
  record of its use, or null where either event's time is unknown;
  `partial`, `turns`, `messages`, `tool_calls` and `largest_prompt` as
  the event has them; and `models`, each with `model`, its name in the
  tool's own naming or null where the run's output gives none or its
  name was left out, `left_out`, true where the output gave it and the
  text checks refused the name, and `tokens`, the event's counts for it.
  `usage` is how much of each usage window the seat's account had used,
  as its agent tool last reported it, or null where its tool has
  reported none: for `claude` from a run's output, and for `codex` by
  asking the tool's app server as a run starts and each time the seat
  puts an item down. It holds `read_at`, when the process that followed
  the run read the report, in milliseconds since the epoch, so that the
  figures are the tool's at that time and not a reading taken now; and
  `windows`, each with `name`, the tool's own name for the window (for
  `claude`, the keys of its `unifiedWindows`, such as `five_hour` and
  `seven_day`, in name order; for `codex`, `primary` and `secondary`),
  `used`, the share used as a fraction, which may pass 1, `resets_at`,
  when it resets in milliseconds since the epoch, or null where the
  tool gave no time, and `length_mins`, how long the window is in
  minutes, absent where the tool gives no length (`claude` gives none).
  `usage_unread` is, for a seat whose tool is asked, the tool's words,
  or what went wrong in asking, where its latest asking gave no report;
  `usage` is then null and nothing holds the seat back. It is null
  otherwise. Only the latest report is kept, one
  for each seat, under `.osiris/usage/`, and the log records none; a
  report is a seat's own, and seats on one tool may report different
  windows. `hold_back` is the usage windows at which the seat holds
  back, as its binding sets them (`{"five_hour": "90%"}`), empty where
  nothing holds it back; and `hold_back_unmatched` the windows it lists
  that `usage` does not give, in name order, which have nothing to be
  compared with and hold nothing back.
  `work` is the work of the seat's `ris done` or `ris merge` that runs
  apart from the command that asked for it, and is empty where none
  runs: each with `item`; `command`, `done` or `merge`; `waited`,
  whether a command waits for it, false once every command that waited
  was cut off (the work runs on to its end all the same, and the
  command run again joins it), and since no command of this ris waits
  for its work, false but for a command of an earlier one; and
  `merge_lock`, for a merge, where it
  stands with the lock that lets one merge move the shared branch at a
  time, or null for the work of `ris done` while its checks run and
  where no merge records holding the lock: `holds`, whether this merge
  holds it, false while it waits for the one that does; `holder`, what
  the merge holding it merges, an item's id, or a phase's for its
  closing merge; and `holder_seat`, the seat that merge is for; `stage`,
  where the item stands: `checks` (the work of `ris done`, its item not
  yet done), `merge_line` (its merge waiting its turn or the lock) or
  `merging` (holding the lock); `said`, where the item stands in the
  words the text gives after `I-n handed over: `, from `stage` with
  what `merge_line` or `merge_lock` gives it to wait for; and
  `merge_line`, for a merge that
  waits its turn in the line of merges, which are made in the order they
  were asked for, or null for the work of `ris done` while its checks
  run, for a merge whose turn it is and for one that has not asked yet:
  `ahead`, how many merges are ahead of it, the one being merged among
  them; `merging`, the item being merged now; `merging_seat`, the seat
  that merge is for; and `merging_seconds`, for how long that merge has
  had its turn; and `check`, the check it is running now, or null
  between checks and where it runs none: `check`, its name; `stage`,
  `done` where it runs as one of the item's checks for `ris done` and
  `merge` where it runs as one of every check its merge runs;
  `seconds`, for how long it has run; `usual_seconds`, the median of
  its passing runs of the same stage in the open phase, or null where
  it has none; `usual_runs`, how many runs that is taken from, 0 where
  it is null; `alongside`, the other seats whose work runs the same
  check now, empty where none does; and `stuck`, true once it has run
  longer than `[runner] check_stuck_multiple` times its usual time and
  never where it has none. While a seat has such work, `ris status`
  marks it possibly stuck from its checks' `stuck` and not from
  `activity.stuck`, which still says only that its output has been
  quiet. `ris summary` carries the same `work` for each of its `seats`.
- The checks that run after merges (a check with `when =
  "after-merge"` in `.osiris/checks.toml`). `ris after-merge` runs each
  of them that has not run on the head of the open phase's work, and
  each whose latest run there failed (the supervisor's run, with the
  hidden `--unrun-only`, takes only the first), and records each run:
  `commit`, the commit they ran on, `runs`, each with `check`,
  `commit`, `passed`, `evidence` and `since`, the phase's merges after
  the check's last run that passed, up to the one that made `commit`;
  and `none_because`, why none ran, in words, null when they ran
  (`commit` is null where no head was read). `ris status`,
  `phase_state` in `ris summary` and `ris phase review` carry
  `after_merge`, one entry for each such check, empty with none or no
  phase open: `check`; `on_tip`, `passed` or `failed` for its run on
  the head of the phase's work, or `waiting` where it has not run
  there; `tip`, that head, null where it cannot be read (the project is
  not in git); `last_run`, its latest run in the phase as `runs` gives
  one, or null; and `last_passed`, the commit its latest passing run was
  on, or null. `ris phase close` is refused while one of them is not
  `passed`. An auditor's `ris audit` carries `after_merge_failed`, the
  latest run of each such check where that run failed, as `runs` gives
  one; empty with none and for the person.
- `ris done`, as a seat runs it: `item`; `commit`, the commit handed
  over; and `started`, false where the item's work was running already.
  It returns at once; what the work records is in the log
  (`item_handed_over`, then `check_started` and `check_ran` for each
  check, `item_done` and the merge's events, its checks' among them).
- `ris merge`: `item` and `commit` (as `merged at` says) where the merge
  has landed; else `item` and `started`, the merge put in the line, and
  false where it was running already. It returns at once.
- `ris init [--local]`: `root`, the directory initialised; `local`,
  true with `--local`, which keeps the rules inside `.osiris/` and
  changes nothing tracked; `check`, the starter check written to
  `.osiris/checks.toml`, `{"name", "command", "from"}`, `from` being the
  project file it was chosen from, or null where none was written; and
  `project_files`, the project files found in `root` that a starter
  check is chosen from: the one that gave `check`, none, or the several
  among which none was chosen.
- `ris seat add`: `seat`, `role`, `runner`, the runner adapter written
  for it (`claude` where none was given), `model`, the model written
  for it, or null where none was given, `reasoning`, the level its
  runs are given (`medium` where none was given), and `person_setup`,
  whether its runs load the person's own setup for its tool. `ris seat
  set`: the seat's binding as it now stands, `seat`, `runner`, `model`
  (null where it gives none), `reasoning`, `person_setup`, its own
  allow lists, `allow_read` and `allow_write`, and `hold_back`, the
  usage windows at which it holds back, each by its tool's name with
  the share as a percentage string (`{"five_hour": "90%"}`), empty
  where nothing holds it back. `ris seat allow`: the
  project-wide allow lists as they now stand, `read` (every seat's) and
  `write` (every writing seat's). `ris seat name-runners`: `seats`, those whose
  bindings gave no runner and now give `runner`, in name order, empty
  when every binding gave one.
- `ris seat hook`: `allowed`, and `reason`, why the tool call is
  refused, or null. An agent tool runs it without `--json` and reads
  the answer in the tool's own shape, which this is not.
- `ris phase open`: `brought_in`, the items that were tagged for the
  phase and are in it, or `moved_on`, the same items when `--move-on`
  moved their tags to the phase after (the other is empty); and
  `phase`, `branch`, `docs_item` and `preflight`, what
  the writing seats would lack to run the checks, each
  `{"kind": "program", "check", "program"}`, `{"kind": "write", "tool",
  "path"}` or `{"kind": "network", "tool", "host"}`; empty when nothing
  is missing or `[runner] preflight` is off. `ris up` refuses with the
  same findings, as a `config` error, before it starts any seat, and
  with what a seat it would start lacks of its agent tool (the tool not
  found, or signed out), which `ris phase open` does not look for.
  `pushes` lists the pushes of closed phases the open recorded, with
  `[push] record = "reflog"` (empty with it off), each as `ris phase
  pushed` gives one; `push_not_read` says why the remote-tracking branch
  could not be read (the main line has no upstream and `[push]` gives
  no branch), or is null.
- `ris phase pushed P-n [--at <time>]`, the person's or the advisor's:
  `phase`; `branch`, the remote-tracking branch the push reached as a
  full ref (`refs/remotes/origin/main`), null for one recorded by hand;
  `pushed_at_ms`, in milliseconds since the Unix epoch; `source`; and
  `after_close_ms`, from the phase's close to the push, null where the
  push is recorded as earlier. `source` is `pushed` (the reflog shows a
  push from this checkout), `fetched` (a fetch brought it; the time is
  when this checkout first saw it) or `by_hand`; `first_seen` (the time
  is when ris first saw the work there, not when it arrived) is in logs
  written before ris stopped recording a push the reflog no longer
  shows, and no ris records it now. Each records a `phase_pushed` event carrying `phase`,
  `pushed_at` and `source`, once for a phase: a second is refused
  (`push_recorded`), as is one for a phase not closed
  (`phase_not_closed`) or not known (`unknown_phase`).
  `branch` is the phase's branch: `phase/P-n`, or the name `--branch
  <name>` gave it, which the `phase_opened` event then carries as its
  `branch` text beside `goal`; `null` when phase branches are off.
- `ris show A-n`: a person action, with `blocks`, `informs`, `state`
  and, when it has one, its `check`.
- `ris rules`: `rules`, the agents' rules as text. With `--starter <path>`,
  the person gets `source` and `created` (true if a new file was written).
  With `--render
  <project part> --to <rules file>`, the person's only, it writes the
  rules file (those rules, then the project's part) and gives `source`
  and `rendered`, the two paths as given, and `changed`, whether the
  file differed from what was there. With `--check` added, anyone's, it
  writes nothing and gives `source`, `checked` (the rules file) and
  `current`, which is true: a file that is not what the two render is
  the error `check_failed`, exit status 3.
- `ris skill`: `skills`, the skills osiris ships, each `{"name",
  "description"}`, the description from the skill's front matter. With
  a name, `name`, `description` and `text`, the skill's `SKILL.md` as
  shipped, front matter and all. A name that is no skill is the error
  `other`, whose message lists the names. Runs in a project or not, and
  for every role. With `--install`, the person's, in a project: `check`
  (false) and `tools`, one entry for each agent tool's adapter, `{"tool",
  "program", "found", "folder", "missing", "differs", "blocked",
  "wrote"}`: the program looked for on PATH and whether it was found,
  the tool's user skills folder relative to the home directory, the
  shipped skills missing there, those there but not as shipped, and
  those whose name there is held by something that is not a folder
  (all three empty for a tool not found), and the skills written. An
  install never replaces a name in `blocked`; where any tool has one,
  or a write fails, the install writes what it can for every tool and
  then fails with the error `other`, whose message has each tool's
  line. With `--check` added, anyone's, `check` is true and `wrote` is
  empty: nothing is written.
  `ris up` gives the same entries as `skills_behind`, for each tool
  found whose folder is missing a skill or holds one not as shipped,
  with `wrote` empty; it writes none.
- `ris tool`: `tools`, the tools `.osiris/tools.toml` declares, each
  `{"name", "about", "command", "reads_only"}`, by name; empty where
  the project has no tools file. With a name, the tool run in the
  caller's worktree: `tool`, its name, and `output`, what it printed,
  its standard output then its standard error. A name the file does not
  declare is the error `config`, whose message lists the names; a tool
  that exits other than zero is the error `other`, whose message holds
  what it printed; an auditor or an advisor that specifies a tool not
  declared `reads_only` is the error `role_forbids`.
- `ris eli5 D-n` gives `decision` and `explanation`, null before a case
  is attached; an explanation carries `facts`, the facts the case rests
  on as `ris decision explain` or `ris decision rewrite` gave them, the
  checked ones first, each `{"fact", "checked", "how"}`, `how` being the
  check as cited or, for one not checked, why not; and `no_facts`, why
  the case rests on none, left out where it does not say so. A case
  attached before facts were listed has `facts` empty and no
  `no_facts`. The case's event, `decision_explained`, carries `facts`,
  `checked` or `unchecked` for each, its text part `fact.<k>` and
  `fact.<k>.how`, and `no_facts`, true where the case says why it rests
  on none, its text part then carrying `no_facts`; both keys are left
  out when empty or false. Each `--fact`'s check is looked up, and the
  case refused with `{"fact_not_found": {"decision", "fact", "missing"}}`
  where what it cites is not there: `fact` is the fact's place in the
  case's list, from 1, which for the `--fact`s is their place among
  them since they come first, and `missing` one of `{"kind": "no_file",
  "path"}`, `{"kind": "past_end", "path", "line", "lines"}`, `{"kind":
  "no_event", "event", "last"}`, `{"kind": "no_id", "id"}`,
  `{"kind": "no_evidence", "start"}`, `{"kind": "many_evidence",
  "start", "matches"}` and `{"kind": "changed_evidence", "start"}`, the
  one piece that begins so having content that no longer has its id. A
  lookup that fails (the branch merges land on not found, git failing,
  the evidence store unreadable) is no refusal of the fact: the command
  fails with that error. A case a seat attaches with no `--fact`, no
  `--unchecked` and no `--no-facts`, or with `--no-facts` and an empty
  reason, is refused with `{"no_facts_listed": "D-n"}`; the person's
  own case may list none.
- `ris decide` with no decision: `queue`, the open substantive
  decisions oldest first, whatever phase raised them, each entry the
  `data` that `ris eli5 D-n` gives (`decision`, and `explanation` or
  null). A client shows each and answers with
  `ris decide D-n --choose <k>`, or with
  `ris decide D-n --other "<an answer that is none of the options>"`,
  which it should always offer; `--reason` is optional. Either
  gives `decision`; `unblocked`, the items the decision alone had
  set aside; `carried_by`, the items recorded as carrying it out as it
  was taken (the item it is about, when that is still in the work and
  an offered option was chosen; empty otherwise); and `queued`, whether
  it waits in the follow-up queue for a seat to add what follows from
  it. An answer outside the options is recorded as one more
  option: `chosen` is its number, one past those offered, and `other`
  its text.
- `ris decision send-back D-n --reason "<what is unclear>"`, the person's only,
  and `ris decision rewrite D-n`, its raiser's only, each give
  `decision`. Send-back moves an open decision to the state
  `sent_back`: it is out of `ris decide`'s `queue` and of
  `open_decisions`, and the item it set aside stays set aside. Its
  record then carries `sent_back`, with `by` and `why`, what the person
  found unclear; the key is absent in any other state. Rewrite takes
  `--question`, the `--option`s and `--recommend` as `ris decision
  raise` does, and the case (`--summary`, `--pro`, `--con`, `--reason`)
  as `ris decision explain` does, the case required since the old one
  answered the old wording, and moves it back to `open` under its
  number. Send-back is
  written as a `decision_sent_back` event (`decision`, `by`, its text
  part carrying `why`); rewrite as a `decision_rewritten` event
  (`decision`, `by`, `options`, `recommended`, its text part carrying
  `question` and `option.0` and on), followed by the
  `decision_explained` that gives it its case again. A decision's
  wording is read from the latest of its `decision_raised` and
  `decision_rewritten`, and the earlier wordings stay on their events.
  `ris inbox` as a seat carries `sent_back`, the decisions it raised
  that are sent back to it, in the order raised, each a decision
  record; `phase_state` in `ris summary` carries `sent_back`, their
  ids. The refusals: `{"send_back_is_for_the_person": "D-n"}`,
  `{"send_back_needs_reason": "D-n"}` (an empty line),
  `{"rewrite_is_for_the_raiser": "D-n"}`, `malformed_decision` (fewer
  than two options, or a recommendation that is none of them),
  `{"thin_explanation": "D-n"}` as for `ris decision explain`, and
  `{"illegal_decision_transition": {"decision", "state", "command"}}`
  for a send-back of a decision that is
  not open, a rewrite of one that is not sent back, and `ris decide` or
  `ris decision explain` of one that is sent back.
- `ris decision read D-n`, an auditor's only, records its reading of an
  open decision another seat raised, with its case, against the points
  of the standard that only a reader checks. It gives `decision`, `by`,
  `failed` (the points it fails, from `--fails`; empty where it passed)
  and, where it failed, `finding`, the id of the message sent to the
  decision's raiser, a `finding` about the item the decision is about,
  whose body gives the points and the text of `--finding`. A point is
  typed with `-` and recorded with `_`: `facts_checked`,
  `answered_alone`, `options_seen`, `commands_named`, `summary_walks`,
  `one_thing`. It is written as a `decision_read` event (`decision`,
  `by`, `failed`, and where it failed `finding`, the message's id),
  with the `message_sent` beside it where it failed. The raiser's
  `ris inbox` text gives, under that message, the line that says to
  attach the case again, while the decision is in the person's queue
  and has no case attached since the reading; once the case is
  attached again or the decision leaves the queue, no such line; its
  JSON gives the same, under `case_again`. A finding sent before
  `finding` was recorded keeps that line in its body. A reading is of
  the case the decision had: once a `decision_explained` follows it,
  the decision is unread again. The
  refusals: `{"read_is_of_a_seats_decision": "D-n"}` (the person raised
  it), `{"read_own_decision": "D-n"}`, `{"no_case_to_read": "D-n"}`,
  `{"failed_reading_names_no_point": "D-n"}`, and
  `illegal_decision_transition` for a decision that is not open.
  `ris audit` as a seat carries `decisions_to_read`, the open decisions
  it has to read, oldest first, each with `decision`, `raised_by` and
  `explained`.
- How decisions are written, counted. A substantive decision `ris`
  refuses as a seat raises it, with `not_as_a_decision_is_written`,
  is written as a `decision_refused` event (`by`, and `points`, each
  point it failed once); nothing else of it is kept. `ris metrics P-n`
  carries `decisions_written`, an object by the seat that raised, each
  with `raised` (the substantive decisions the seat raised while the
  phase was open), `passed_first_reading` (those whose first
  `decision_read` passed), `case_replaced` (those with more than one
  `decision_explained`) and `refused_at_raising` (the seat's
  `decision_refused` events in the phase); a seat with none of any is
  absent. `ris phase review` carries `decisions_written`, the same four
  counts for every seat together; `decisions_unread`, the open
  substantive decisions seats raised that no auditor has read as they
  stand, each with `decision`, `raised_by` and `explained` (false where
  it has no case yet); and `decisions_failed`, those whose reading as
  they stand failed, each with `decision`, `raised_by`, `read_by` and
  `failed`. The two lists are of the queue as the review began,
  whatever phase raised each decision.
- Work spent on something not checked first, counted. `ris claim`
  writes a `cited_change_shown` event (`item`, and `to`, the seat)
  after its `item_claimed` where the brief it prints says that merged
  work has changed code the item cites (`cited_changed` is not empty);
  the event changes no state. Where the event cannot be written, the
  claim stands, its JSON is as it would be, and a last line of its text
  says that the showing was not recorded and why. `ris metrics P-n` carries
  `not_checked_first`, counted from the events written while the phase
  was open: `retired`, the items of its `items_retired` events by the
  `kind` each event carries (`built`, `duplicate`, `unwanted`, and
  `kind_not_recorded` for an event with none);
  `claims_ended_with_no_commit`, its `item_claimed` events after which
  the first of the item's events to settle it is its release by someone
  (an `item_ready` that carries `by`) or its `items_retired`, and not an
  `item_handed_over`, an `item_done`, a later `item_claimed`, an
  `item_passed_on`, which is ris taking the item from a seat stopped on
  a usage limit, or an `item_blocked` whose `on` holds a decision, which
  is a substantive decision raised about the item setting it aside (a
  block on a request to retire the item holds none, and the retire
  after it counts); `decisions_failed_facts_checked`, its `decision_read`
  events that are the first reading of their decision and whose
  `failed` holds `facts_checked`; and `claims_shown_cited_change`, its
  `cited_change_shown` events. Each is a count of events, and none
  reads a reason, a goal or a finding.
- How seats held back near their usage limit, counted. A run's start
  or stop that finds its seat holding back, where the log has no hold
  of that seat standing, is followed by a `hold_began` event (`seat`,
  and `until`, when the last window that held it resets, in
  milliseconds since the Unix epoch); a start or stop that finds it no
  longer holding back, where one stands, by a `hold_ended` event
  (`seat`). Each hold is written once, however many runs start and
  stop during it, as a seat that holds back is started to finish the
  item it has in hand. `ris metrics P-n` carries `held_back` in its
  `usage_limits`, an object by seat, each with `times` (the `hold_began` events of the
  seat while the phase was open) and `held_ms` (the time from each of
  them to the seat's next `hold_ended`, summed; not known while one of
  them has no `hold_ended`); a seat that did not hold back is absent,
  so the object is empty for a phase in which none did.
- What follows from a taken substantive decision. A decision record
  carries `carried_by`, the items that carry it out, in id order, when
  there are any, and `follow_up` once it is taken: `state` (`queued`,
  nothing follows from it yet; `held`, someone is following it up;
  `done`), `by` (the holder, or who recorded it), `items` (those
  recorded as carrying it out, empty when none is needed) and `why`
  (when none is needed). `follow_up` is absent for an open or
  mechanical decision, and for one taken before follow-ups were
  recorded, which counts as followed up. An item record carries
  `carries`, the decisions it carries out, when there are any. `ris
  decide` writes, with the `decision_taken` of a decision about an item
  still in the work (not merged, superseded or retired) answered by an
  offered option, a `followed_up` event citing that item, since the
  item's brief already shows the answer; for any other it writes
  `follow_up_queued`. `ris item add --carries D-n` (repeatable) writes
  an `item_carries` event (`item`, `decisions`) after the item's
  `item_added`; a decision that does not exist is refused with
  `unknown_decision`. `ris decision follow-ups` gives `follow_ups`, the
  queued and held decisions, oldest taken first, each a decision
  record. `ris decision follow D-n` (event `follow_up_taken`), `ris
  decision unfollow D-n` (`follow_up_returned`) and `ris decision
  followed D-n --item I-n ...` or `--none --reason "<why>"` (`followed_up`, its
  text part carrying `why` when no item is given) each give `decision`
  and its `follow_up` as it now stands. Any seat may follow a decision
  up, the advisor included, and so may the person, who may also record
  or give back one another holds. The refusals: `{"no_follow_up":
  "D-n"}` for a decision that is open or mechanical,
  `{"follow_up_held": {"decision", "holder"}}` for a follow-up another
  holds, `{"follow_up_not_held": "D-n"}` for giving back one nobody
  holds, `{"already_followed_up": "D-n"}` for one recorded already or
  taken before follow-ups were recorded, `{"follow_up_needs_reason":
  "D-n"}` for a record with no item and no reason, and `seat_paused`
  for a paused seat taking one.
- `ris merge`: refused with `{"merge_waits_for_up": {"seat", "item"}}`
  for a seat that `ris down --at-commit` paused at its commit, which
  starts no merge until `ris up`; a merge already running is joined and
  lands.
- `ris watch`: every event as it is appended, including `run_started`
  (its text `runner`, and `model` and `reasoning` where the run was
  given them) and `run_stopped` when the runner starts and stops a
  seat's agent (with `resets_at`, for a run that stopped on its tool's
  usage limit where the tool gave a time that specifies one instant, when
  the limit resets, in milliseconds since the Unix epoch; left out
  otherwise; with `ended_at`, for a stop recorded after the run's
  process was gone, when the run ended, as the last change of its
  output, in milliseconds since the Unix epoch; left out for a stop
  recorded as the run ended, whose event's time is its end; with
  `held_back_until`, for a run that stopped while its seat held back
  near its usage limit, when the last window that held it resets, in
  the same unit; left out otherwise; with `unreachable`, true for a
  run that ended because its agent tool could not reach its service,
  and left out otherwise; and with `usage_limit`, true for a run that
  ended on its tool's usage limit, whether or not the tool gave a time
  for `resets_at`, false for one whose result was read and says
  otherwise, and left out where how the run ended was not read; each
  followed by `hold_began` or `hold_ended`
  where it changes whether the seat holds back, as under how seats
  held back, counted), before
  the `run_stopped` of a run that ended on its tool's usage limit
  while its seat had an item claimed, or one it finished whose merge
  was refused and of which no commit stands handed over since,
  `checkpoint_made` (`item`,
  `seat`, `commit`, the commit ris made of the seat's unfinished work
  at the tip of the branch `checkpoint/I-n`, and `left_unmerged`, true
  where the worktree held an unfinished rebase or unmerged paths,
  which the commit leaves there, and `keeps`, the commit of the
  checkpoint of the item made before it, where `commit` has that one as
  its second parent, left out where it keeps none, as it does where
  the log says the seat's worktree held that one's work: ris made it
  of that worktree, or the seat took it in, `checkpoint_taken`, and
  the item was not passed on from the seat since) or `checkpoint_refused` (`item`,
  `seat`, and in its text `why` none was made); after those, where
  `[runner] pass_on_after` gives a length that the limit's reset is
  further off than, or the reset is not known, and every item the seat
  had in hand is claimed and had its checkpoint made whole at this
  stop, `item_passed_on` for each (`item`, `seat`, the seat it was
  taken from, `resets_at`, left out where not known, and in its text
  `files`, the files its checkpoint changes, a line each, and `words`,
  the last of the seat's own words in the run, each left out where not
  recorded), followed by the `item_ready` that returns it to ready
  (`by` the person) and the `message_sent` handoff that tells the seat;
  and after
  `run_stopped`, for a run whose output reports
  any use, `run_used`: `seat`; `run`, the sequence number of the run's
  `run_started`; and `usage`, with `partial` (the run ended with no
  closing report of its use, so its numbers are summed from its
  messages and its output tokens and spend are null), `models` (one
  entry a model, each with `input`, `output`, `cache_read`,
  `cache_write`, `reasoning_output` and `spend_nano_usd`, the spend the
  tool reported in billionths of a US dollar; a count the tool does not
  report is null, never zero), `turns`, `messages` (each counted once),
  `tool_calls`, `largest_prompt` (one message's input, cache read
  and cache write tokens together) and, left out where empty, `shares`:
  the run's tokens given to the items it worked, each share a `to`
  (`{"item": "I-n"}`, exactly that item's; `{"shared": [...]}`, used
  across those items' work, or one item's and work that was no item's,
  and given to none; or `"overhead"`, outside any item's work) and
  `models`, its tokens for each of the run's models in their order. The
  shares are summed from the run's messages and the totals taken from
  its closing report, so the shares of a kind need not add up to the
  run's: use no message shows is in no share. An item's work runs from
  a `ris claim` of it that succeeded, or from the run's first message
  for an item its `run_started` lists in `holding`, to a `ris merge` or
  `ris release` of it that succeeded, or the run's end; whether a call succeeded is
  read from what ris printed (the claimed or merged line, against a
  refusal or a merge whose checks failed), and from the tool's report
  of an error only where the output shows neither, since a command
  piped into another reports the last one's status. Every claim, merge
  and release a command line runs is taken, in order, and words inside
  quotes (a commit message, a message's text) are none. For
  `claude` a message's input and cache tokens go to the items being
  worked as it began, and each stretch's output tokens and spend (from
  one result line to the next) to an item only where every message of
  the stretch was that item's alone, shared otherwise; a message after
  the last result line is in no share. For `codex`, which reports use
  once for the run, every token goes to the one item the run worked
  (held as it started, or claimed), is shared between the items where
  it worked more, and is overhead where it worked none. Its text carries `model.{n}`, the
  name of `models[n]` where the run's output gives it and the name
  passes the checks every text passes; a name they refuse is left out
  and the model's numbers kept, so the run's stop is still recorded,
  and its position in `models` listed in the event's `left_out`, which
  is itself left out where empty, so a name refused is told from one
  the output never gave.
  What each count includes is the agent tool's: for `codex` whether the cache counts
  are part of `input` and `reasoning_output` part of `output` is not
  established, and the adapter (`crates/ris/src/adapter/codex/events.rs`)
  says so; `setup_fault` (with `seat`, and `about`, the item the seat
  held and was working, left out where it gave none, as on events
  written before the key existed) when a seat reports a fault in its
  setup, which ends the seat's starts by the supervisor until `ris up`,
  or, for one with `about`, until that item merges after it; `checkpoint_taken` (with `item`, `seat` and `commit`) each time
  the seat that holds an item puts the work of one of its checkpoints,
  `commit`, in its worktree with `ris checkpoint take`, which is how a
  checkpoint made of that worktree afterwards is known to hold that
  work, a squash leaving no trace in git; `seat_up` (with `seat`) for each seat `ris up` brings up, which
  the supervisor starts until its next run starts or a setup fault is
  recorded for it, with `finish: true` (left out when false) for `ris up
  --finish`, where the seat takes nothing new and its run's stop pauses
  it; `item_handed_over` (with `item`, `by` and `commit`) when a seat's
  `ris done`, or its `ris merge`, hands an item over for its checks and
  merge to run with no agent; `merge_refused` is now also recorded for
  a refusal of reason `setup`, so that the supervisor starts the seat for
  it; `seat_paused` (with `seat`) for each seat `ris down` or `ris seat
  pause` pauses, with `at` (`commit` for `ris down --at-commit`, `now`
  for `ris down --now`; left out for a pause at the seat's next claim);
  `risk_judged` (with `phase`, `seat` and `level`) when an
  auditor records a risk judgement; `kind_reviewed` (with `phase`,
  `kind`, `seat`, `tip` and `raised`) when an auditor records a review
  of one kind over the phase's whole change set; `phase_check_ran`
  (with `phase`, `check`, `commit`, `passed`, `evidence` and `since`)
  for each run `ris after-merge` records of a check that runs after
  merges; `review_skipped`
  (with `phase` and `kind`) for each kind a close goes without, written
  just before the close; `reviews_asked` (with `phase` and `kinds`),
  the kinds the configuration asked of the phase, written by every
  close before its `review_skipped` events; and `config_changed` (with
  `command`: `seat_add`, `seat_set`, `seat_allow` or
  `seat_name_runners`) when one of the person's commands changes the
  configuration, giving the command and no value from the
  configuration, and only where the command changed the file.
  `run_started` carries `by`, the actor who started the run, absent on
  events written before it existed, and `holding`, the items the seat
  held as the run started (claimed, or done and not merged, by it), in
  id order; `holding` is left out where the seat held none, and an
  event written before it existed, which has none, held none. It
  carries `process`, with `id` and `group`: the process id and the
  process group of the process that runs the seat's agent, as that
  process gave them; `process` is absent on events written before it
  existed. It carries `at_reset`, `true`, for a run the supervisor
  started because the time the seat's previous stop recorded for its
  usage limit to reset (`resets_at`, or `held_back_until`) had come;
  `at_reset` is left out where false, and an event written before it
  existed, which has none, was not started at a reset. `item_scoped` carries `by`, the actor who tagged the
  item or brought it in, and `item_ready` carries `by`, the actor who
  released it; each is absent where the harness wrote the event (an
  item added with a tag, a phase opening or closing, blockers that
  cleared) and on events written before it existed.

`crates/ris/src/tests/main.rs` pins the envelope, and with
`crates/ris/src/render/tests/contract.rs` the top-level keys of the
most-read commands' `data`.

## Metrics

`ris metrics I-n --json` includes the token rows that `ris show I-n --json`
gives under `tokens`. The remaining fields appear under `metrics` in
the item detail. Elapsed times are milliseconds from the item
being added to its finish, merge, phase close and, as `to_push_ms`, its
phase's push, where one is recorded. The record counts failed
checks, merge refusals by reason and findings. Rework lists the items
from the same phase, later phases and those without a comparable phase.
Run IDs are log sequence numbers, and `run_count` counts them. Token rows identify models and retain
exact and shared usage. A measurement of the form `{"unknown":"…"}`
gives the reason its value is unavailable.

For an item handed over more than once, `to_done_ms` uses the latest
`item_done` event, recorded after the item's checks pass. Both
`to_done_ms` and `to_merge_ms` include time
the item spent waiting to be claimed.

A conflict, failed combined-tree check, invalid commit or confidentiality
scan refusal records a `merge_refused` event for the item. Its reason is
`conflict`, `check`, `commit_form` or `scan`. Counts cover refusals of
the work since this event was introduced.

A merge from a seat's worktree records a `merge_checked` event, giving
the item and the commit, once the commit has passed its trailers, the
scan and every check, and before the phase branch moves to it. A later
`ris merge` that finds that commit at the tip of the phase branch with
no merge recorded at it records the merge and runs no check again; a
commit with no such event is never recorded as merged that way.

A merge from a seat's worktree whose branch is not already on top of
the phase branch records a `merge_rebasing` event, giving the item, the
seat's `commit` and the commit it rebases `onto` (the phase branch's
tip), once the rebase is found to meet no conflict and before it
starts. A merge cut while its rebase runs leaves the rebase unfinished
in the worktree; `ris done` or `ris merge` run again for the item aborts
that rebase first, where its commits are those of the item's last
merge record and no worker of the item's merge runs. A rebase that no
such event cites, such as one the seat started after a refused merge,
is left alone.

A merge from a seat's worktree records a `merge_asked` event, giving
the item and the `seat` that holds it, once the item is found done and
the worktree found to hold only its commit, before the wait for its
turn and before any check; a merge refused before that records none.
Merges are made one at a time in the order of these events, and an
item's stands until its merge is recorded as made (`item_merged`) or
refused (`merge_refused`), or a `merge_left` event cites the item. A
merge records one only where none stands for its item: `ris merge` run
again while an earlier one stands, as after its process was stopped and
before its leaving was recorded, records none and takes the place the
first asked for. `merge_left` is recorded where a merge that was asked
for ended with neither: by the merge itself where it could not be set
up, and where its process is gone, by the supervisor or by a merge
waiting behind it, whichever sees it first.

The checks and then the merge of an item handed over by `ris done`, and
the merge of `ris merge`, run in a process apart from the command, a
worker. A worker records a
`work_begun` event before anything else it does, giving the `item`, the
`kind` (`done` or `merge`), `by`, the actor whose command started it,
and `process`, with `id` and `group`: its own process id and process
group. The latest for an item and a kind is the worker that stands for
them. The `process` of a `work_begun`, as of a `run_started`, is a
record and nothing signals by it: `ris down --now` records a
`seat_paused` with `at` `now`, and each run and worker of that seat,
following the log, ends its own process group when it sees it. No
process is stopped by a number read from the log or from a file under
`.osiris/`.

Each check run against an item records a `check_started` event as it
begins, giving the `item`, the `check` and the `stage`: `done` where it
runs as one of the item's checks for `ris done`, `merge` where it runs
as one of every check a merge runs. Its `check_ran` follows when it
ends. An item's checks run one at a time, so the check running against
an item is the one whose `check_started` is the item's latest
`check_started`, `check_ran` or `work_begun`; a start followed by a
`work_begun` for the item, with no `check_ran` between, is of a worker
that was cut off. A run's length is from its `check_started` to the
`check_ran` of the same check that follows it; checks run before this
event was introduced have none.

`ris metrics P-n --json` gives that phase's item totals, run IDs and
count, largest and median turns and largest-prompt sizes, and usage by
seat and model. It lists items added during the phase and counts decisions
and the person's steps. `added_by` counts the items of `items_added`
by who added them, one row for each adder with `by` (the actor, the
person's row first and then each seat's by its name), `items`, those
that correct no merged item's work, and `reworks`, those that do
(`ris item add --reworks`), counted apart. Items whose `item_added`
event was written before the log recorded who added an item come last,
in one row whose `by` is `null`, which the text prints as `not
recorded`. The `reviews` rows show which kinds were done,
skipped or turned off in the configuration. `off_from` says where a
row's `off` is read from: `close`, the kinds the phase's close recorded
in its `reviews_asked` event, so that a later change to the
configuration does not change what a closed phase shows;
`configuration`, the configuration as it is read now, for a phase still
open; or `configuration_after_close`, the configuration as it is read
now for a closed phase whose close wrote no `reviews_asked` event,
which the text says as `as it reads now; the close recorded none`.
`spot_check_review` is the spot check as one more such row,
with kind `spot_check`: done, with the seat that recorded it; skipped at
the close; or neither, for a phase still open or one closed with the
spot check off. The spot check follows no skill, so its row's `skill`
holds the words `spot check`, which `ris skill` does not take.
`leaps` counts the person's leaps in the phase: `draws`, the `places`
they drew, `answered`, the places of those the person answered, each
counted once however often it was answered, and the `items` their
answers added. The
`review_items` rows link each item to the kinds that
raised it and report its current state. Usage notes identify incomplete reports. Omitting
the ID selects the open phase or the most recently closed phase.
In `totals`, `to_done_ms` and `to_merge_ms` are each the sum over the
phase's items that have that time: an item still in the work, and a
retired or superseded one, which will never finish or merge, are left
out of the sum and do not make it unknown. The total is unknown only
where no item of the phase has the time. `to_done_covers` and
`to_merge_covers` say what each sum covers: `items`, how many items it
is over, and `left_out`, how many it leaves out by reason (`retired`,
`superseded`, `not_finished`, `not_merged`, or `no_time` for an item
that reached the point with no event time to measure by), listing only
the reasons some item has. A retired item with a time keeps it in the
sum. Each item's own `to_done_ms` and `to_merge_ms` are as `ris metrics
I-n` gives them.
`close_to_push_ms` runs from the phase's close to its push; where the
work reached the remote before the close was recorded (merged there and
fetched before `ris phase close`, or recorded by hand at an earlier
time) it is unknown, as `pushed before the phase's close was recorded`.
`push_source` says how the push was learned, as `ris phase pushed`'s
`source` does, or is null where none is recorded; a `first_seen` time
is when ris first saw the work on the remote, not when it arrived.
`usage_limits` counts, from the events written while the phase was
open, what the agent tools' usage limits came to: `restarts`, the runs
the supervisor started at a limit's reset (a `run_started` with
`at_reset` whose seat's previous `run_stopped` ended on a usage limit,
by its `usage_limit` or, where it does not say, by carrying
`resets_at`; a start once a hold near the limit ends is not one); `checkpoints` and
`checkpoints_refused`, the `checkpoint_made` and `checkpoint_refused`
events; and `passed_on`, the `item_passed_on` events. `held` has a row
for each item a seat held when its run ended on a usage limit (each
`checkpoint_made` or `checkpoint_refused`, which ris writes for such an
item as the run ends): the `item`, the `seat`, `until`, what ended the
hold (`restarted`, the seat's next run started; `passed_on`; `left`,
the item returned to ready, set aside, merged or retired; or
`still_held`), and `held_ms`, from the run's end (its `run_stopped`'s
`ended_at`, or else its time) to that event. An item passed on is taken
from the seat before its stop is recorded, so its `held_ms` is 0; one
still held has `held_ms` unknown. `held_back` gives, by seat, how often
and for how long each seat held back near its limit, as "How seats
held back near their usage limit, counted" under "What a client reads
most" says.
`not_checked_first` counts how often work was spent on something not
checked first, as "Work spent on something not checked first, counted"
under "What a client reads most" says.
`where_time_went` says where the time of the phase's items went
between their adding and their merge, and how full the line of merges
was, from the events the log records for them. `hand_overs` counts the
items' `item_handed_over` events, `items_handed_over` the items with
one, and `items_handed_over_again` those with more than one. Each step
gives `measured`, how many times it is measured; `median_ms` and
`total_ms` over those; and `left_out`, the times it is not, by reason.
`added_to_claimed` runs from an item's `item_added` to its first
`item_claimed`, once for each item (`not_claimed` where it has none).
`claimed_to_handed_over` runs to each hand-over from the last event
before it, since the hand-over before, that gave the item back to its
seat to build: its `item_claimed`, a `check_ran` that failed, or a
`merge_refused` or `merge_left` (`no_claim_or_failure_before_it` where
there is none). `handed_over_to_checks_passed` runs from each
hand-over to the `item_done` after it (`check_failed` where a check
failed first, `no_item_done` where none followed, as for a hand-over by
`ris merge` of an item already done). A turn is a merge's time at the
head of the line of merges, as `ris status` reads the line: from when it
came to the head (its `merge_asked`, or the end of the turn before it)
to the `item_merged`, `merge_refused` or `merge_left` that took it out
of the line; a merge that leaves from behind another had no turn.
`asked_to_turn` runs from the `merge_asked` to the start of the turn,
and `turn` over the turn, once for each turn that has ended. `turns`
counts those, `turns_merged` the merged, `turns_refused` the refused by
reason, `turns_left` those gone with neither, and `turns_rechecked`
those in which a check started at the `merge` stage. `checks` gives,
for each check and stage (`done` or `merge`), the `runs` whose
`check_started` and `check_ran` the log holds and their `median_ms`.
Both are unknown on a log that records a `check_ran` of the phase's
items and no `check_started`, which ris wrote before it recorded a
check's start. A step is unknown where it is never measured. `line`
gives the building window, `window_ms`, from the phase's opening to
its last `item_merged`; `busy_ms`, the part of it in which a turn of
any item ran; and `busy_share`, the one over the other. It is unknown
before the phase's first merge.

`growth` says how the phase grew against how it merged, and what
rework its items brought after them, from the log's events and the
links items were added with, never from an item's text:

- `tally` is the phase's tally, as `ris report --json` gives it.
- `merged_per_opened_with` is the tally's `merged` for each item of its
  `opened_with`; unknown for a phase that opened with none.
- `reworks` counts the items added with a reworks link (`ris item add
  --reworks`) to an item tagged for the phase, and `reworks_per_merged`
  is that count for each item tagged for the phase that has merged,
  unknown where none has. An item added to fix merged work without the
  link is not counted.
- `longest_rework_chain` is the number of items in the longest chain of
  reworks that starts at an item tagged for the phase, that item among
  them: three for a fix of a fix of an item, and zero where no item of
  the phase is reworked.
- `added_unlinked` counts, of the items added to the phase itself while
  it was open, those that rework nothing and depend on nothing, so a
  low `reworks` that comes from links not given can be told from one
  that comes from little rework.

`by_seats_running` and `waiting_to_merge` say what each further seat
added to the phase, from the log alone. A writing seat is one the log
has claim an item, in any phase, since a seat's role is not in the log.
A run goes from its `run_started` to its seat's next `run_stopped`, at
that event's `ended_at` where it has one, or to the seat's next
`run_started` where no stop lies between, or to the last event of the
log. The phase's time is from the first to the last event of each of
its openings, so an open phase is measured to the last thing recorded.

- `by_seats_running` has a row for each number of writing seats with a
  run going, the fewest first: `seats`, the number, 0 for the time none
  ran; `ms`, the time the phase spent at it; `merged`, the items whose
  `item_merged` was recorded while that many ran, a run that starts or
  ends at that very time among them; and `merged_per_hour`, `merged` for
  each hour of `ms`, to a hundredth, unknown where no time was spent at
  the number. A number with no time and no merge has no row. ris merges
  a handed-over item with no agent running, so a merge may be counted at
  fewer seats than built it.
- `waiting_to_merge` has, for each writing seat with a run going while
  the phase was open or an item of the phase waiting to merge:
  `running_ms`, the time it had a run going while the phase was open, 0
  for a seat there only for its wait; `tied_up_ms`, the time, inside the
  phase's time, in which an item of the phase the seat held was handed
  over and not yet merged, whether the seat had a run going or not; and
  `tied_up_share`, `tied_up_ms` as a fraction of the phase's time, to a
  hundredth. Read together they give a seat's time working, its time
  tied to its own checks and merge, and the rest. An item waits to
  merge from its `item_done`, recorded once its checks pass, to the
  next event that merges it, refuses its merge or
  takes it out of that state (`item_merged`, `merge_refused`,
  `item_ready`, `item_blocked`, `item_claimed`, another `item_done`,
  `item_superseded`, `items_retired`), and its wait is that of the seat
  whose `item_claimed` came before the `item_done`. `tied_up_ms` counts
  the wait from the `item_handed_over` that the `item_done` answers,
  which `ris done` records before the checks run: the last one before
  the `item_done` with none of those events between the two, and the
  `item_done` itself where the log has none. A hand-over whose checks
  did not pass has no `item_done` and is not counted. An item of the phase
  is one whose phase, as the log has it now (the last of its
  `item_added` and `item_scoped`), is the phase, so an item of an
  earlier phase left done adds nothing.
  `waiting_ms` and `share` are superseded by `tied_up_ms` and
  `tied_up_share`, and keep their meaning: `waiting_ms` is the part of
  `running_ms` in which an item the seat held, of any phase, was
  waiting to merge, with no bound on the wait, and `share` is it as a
  fraction of `running_ms`, to a hundredth, 0 where `running_ms` is 0.
  A seat's session ends when it hands an item over, so a seat is not
  running while its item waits, and the two are 0 for a seat with no
  item left done from an earlier phase and the whole of its running
  time for one with such an item.

`cost` is what the phase cost, in the few figures a phase's
measurements open with, over the runs started while it was open;
`cost_before` is the same for the phase before it, as `phase` and
`cost`, the phase with the next lower number, and null for the first
phase; and `opening` is the lines `ris metrics P-n` prints first and the
Metrics view draws first, each figure of `cost` with that of
`cost_before` beside it. The text of `ris metrics P-n` gives `opening`
as its first lines and leaves `opening` and `cost_before` out of the
fields under them. In `cost`:

- `merged` is the merges made while the phase was open, as the phase's
  tally counts them (`growth.tally.merged`): what each figure for each
  merged item divides by.
- `spend_nano_usd` is the spend of the runs that reported one, summed,
  unknown where none did, and `spend_runs` says what it is over: `runs`,
  the runs summed, and `left_out`, the runs with no usage report or with
  a model that reported no spend. `spend_per_merged_nano_usd` is that
  spend for each of `merged`.
- `runs_per_merged` is the phase's runs, every one, for each of
  `merged`, to a hundredth, and `agent_ms_per_merged` the time the
  writing seats had a run going (each seat's `running_ms` in
  `waiting_to_merge`, summed) for each of `merged`. Each is unknown
  where nothing merged.
- `spend_by_model` lists each model's `share` of `spend_nano_usd`, the
  largest first, with `model` as the run's usage report gives it, null
  where it gives none; `spend_by_seat` gives each seat's share by seat.
  A share is a fraction to a thousandth; both are empty where no spend
  is known.
- `cache_read_share` is the cache reads as a share of the tokens of
  every kind (input, output, cache read and cache write added up as the
  tool counts each), a fraction to a thousandth, and `token_runs` what
  it is over, as `spend_runs`: a run with no usage report, or with no
  closing count of its output, is left out. So is a run on a tool whose
  counts of each kind are not known to be apart, none part of another,
  since where a tool counts its cache reads within its input as well the
  sum counts them twice: the tool is the one the run's `run_started`
  records as `runner`, and Claude Code's counts are apart while Codex's
  are not known to be. `token_runs_not_apart` is how many of the runs
  `token_runs` leaves out are left out for that alone, a run whose
  record names no tool `ris` knows among them. Where every run that
  reported every kind is such a run, the share is unknown and says so.
- `ended_on_limit` counts, by seat, the runs that ended on their agent
  tool's usage limit: a `run_stopped` whose `usage_limit` is true, or
  one that has `resets_at`, as a stop written before `usage_limit`
  existed does. `stops` says what that is counted over: `runs`, the
  stops that record how their run ended, and `left_out`, those that
  record neither key.
- `lines_merged` is the lines the merges made while the phase was open
  changed: each `item_merged`'s `lines_added` and `lines_removed`, added
  up, over the merges that record them. A merge records them as it is
  made, counted by git against the commit's parent, a binary file
  counting none; a merge recorded before the keys existed, or one whose
  lines git could not count, has neither. `line_merges` says what the
  sum is over: `merges`, the merges summed, and `left_out`, those with
  no count. `lines_merged` is unknown where nothing merged or no merge
  records its lines. `spend_per_thousand_lines_nano_usd` is
  `spend_nano_usd` for each thousand of `lines_merged`, unknown where
  either is or where the merges changed no line. The spend is every
  reporting run's and the lines only the counted merges', so where
  `line_merges` leaves merges out the figure is higher than the phase's
  whole change would give.
- `spend_by_kind` is how the cost of the phase's tokens divides between
  the kinds of token, at the prices the project's configuration gives
  under `[prices."<model>"]`, over the runs of `token_runs`:
  `priced_nano_usd`, what those runs' tokens cost, each model's at its
  own prices, and `input`, `output`, `cache_read` and `cache_write`,
  each kind's share of it, a fraction to a thousandth. The shares are of
  `priced_nano_usd` and not of `spend_nano_usd`, which is what the tools
  reported, and the two need not agree: ris holds no price of its own,
  and a tool may charge by rules the four prices do not state. It is
  unknown where the configuration gives no price, where a model that
  used tokens has none, the reason listing each such model, where no
  run reported every kind, or where the tokens cost nothing at the
  prices given. A model that used no token needs no price.

## The schema

`docs/json.schema.json` is the JSON Schema (draft 2020-12) of format 1,
for a client to validate against and to generate its types from.
`ris schema` prints the same document, from any directory.

- The document itself is the envelope: a success or a failure, each
  with `format` 1.
- `#/$defs/envelope.failure` holds the error: its `kind` (the list
  above, as an enumeration), `message`, `next`, and the details each
  kind carries, a refusal's reason included.
- `#/$defs/data.<command>` is the `data` of one command, with `_` for
  each space in the command: `data.ready`, `data.phase_open`,
  `data.decision_raise`. For a stream (`log`, `watch`, a followed
  `logs`) it is the data of one line. A command whose data depends on
  what it was asked (`show`, `inbox`, `decide`, `audit`, `logs`,
  `report`) is an `anyOf` of its forms.
- Ids, hashes and evidence ids are strings with a `pattern`; actors,
  blockers and events are the typed objects described under Values.

A client validates an envelope against the document and then its
`data` against the definition of the command it ran; the envelope alone
accepts the data of any command.

The schema is generated from the Rust types that produce the output
(`crates/ris/src/schema.rs`, and the core's event and refusal types):
no command can build its output from anything else, so the two cannot
drift apart. Tests hold the rest: the committed file is regenerated and
compared, every command of the CLI must have a definition (all but
`ris window`, which `ris map` runs to hold the page's window: it has no
data, prints one line saying the page is shown or why not, and ends
with the window), and every
command's real output, and every error kind a run can reach, is
validated against the committed file (`crates/ris/tests/schema.rs`;
the data of the commands built from the log alone is validated on a
log a test writes, in `crates/ris/src/render/tests/contract.rs`).

The compatibility rule in schema terms. Within format 1:

- A property may be added to an object, and a definition to `$defs`.
  The schema's objects are open (no `additionalProperties: false`),
  so a client holding an older copy of the schema still accepts what a
  newer `ris` writes. Three definitions are closed, each an object
  that is one of several named forms: `Actor`, `Refusal` and
  `Structure` (a stored event's structure, whose form is the event
  format's). The tests validate with every object closed, so a key
  that `ris` writes and no type declares fails there.
- A property is never removed from `properties` or from `required`,
  never renamed, and never given another `type`, `pattern` or shape;
  a value is never removed from an `enum`. A change of that kind is a
  new format: the `format` constant changes, and with it the schema.
- A property that is in `properties` and not in `required` is present
  only in some states, as the `evidence` of an item is once it is done.
  A client reads it as optional.
- Adding a value to an `enum`, or a form to an `anyOf`, is an addition:
  a new error `kind`, a new event. A client treats a value it does not
  know as it treats a key it does not know.

## The map document

`ris map` gives the phase's change set as a graph over the source
code: the open phase's, or with none open the last closed one's, or
that of the phase given (`ris map P-3`). Given a git range in place of
a phase, `ris map A..B` maps the files at `B` against `A`, and `ris map
A...B` against where the two met, as `git diff` reads them; either end
left out is `HEAD`. A range is read in any git repository, a project or
not (outside one, with the default `[map]` configuration, and the page
is written only with `--html`); its document has `phase` null, the
range as `tip_ref`, and no auditor's judgements. Its `data` is the
graph document. The document is the contract and holds everything there is
to draw: `ris map --html <file>` writes a page that embeds the same
document, as JSON in the element `<script id="map-data"
type="application/json">`, and draws nothing that is not in it, so any
other renderer draws the same map from either source. `ris map` with
no flags, run by the person at a terminal, writes that page to
`.osiris/map.html` and opens it, in a window of its own or in the
browser; for the open phase's map, where `ris` is built with a window,
it writes no page and shows the map in the window on the work (`ris
ui`), on its Map view, where it is kept current; with `--json` or
`--list`, run by a seat, or with output that is not a terminal,
nothing is written or opened. `ris map --list --json` gives the same
document as `ris map --json`. It follows the
rule of the rest of format 1: keys are added, never removed, renamed
or reshaped.

```json
{
  "phase": "P-3",
  "base": "<commit>",
  "tip": "<commit>",
  "tip_ref": "phase/P-3",
  "totals": {"files": 64, "changed": 12, "added": 371, "removed": 48, "outside": 43,
             "tests": {"files": 30, "changed": 4, "added": 210, "removed": 6}},
  "nodes": [
    {"path": "src/store.rs", "language": "rust", "status": "modified",
     "added": 12, "removed": 3, "external": ["filesystem"],
     "contract": false, "weight": 5.77, "dependents": 4,
     "risk": {
       "level": "high",
       "computed": {"level": "medium", "signals": [
         {"signal": "outside", "reason": "touches the outside: filesystem"},
         {"signal": "dependents", "reason": "4 other files depend on it"}]},
       "judged": {"level": "high", "why": "writes the store with no lock", "seat": "wren"}
     },
     "functions": [
       {"name": "Store::save", "start": 40, "end": 58, "added": 6, "removed": 1,
        "effects": ["filesystem"], "direct": true,
        "risk": {"level": "low", "signals": [
          {"signal": "outside", "reason": "touches the outside: filesystem"}]}}
     ],
     "marks": [
       {"line": 47, "kind": "filesystem", "function": "Store::save", "risk": "low"}
     ]}
  ],
  "ranked": ["src/store.rs"],
  "edges": [
    {"from": "src/store.rs", "to": "src/wire.rs", "kind": "use"}
  ],
  "diffs": {
    "src/store.rs": "diff --git a/src/store.rs b/src/store.rs\nindex ...\n--- a/src/store.rs\n+++ b/src/store.rs\n@@ -1,4 +1,5 @@\n use std::fs;\n+use std::io;\n ..."
  },
  "colours": {
    "src/store.rs": {
      "old": {},
      "new": {"1": [[0, 3, "keyword"]], "2": [[0, 3, "keyword"]]}
    }
  }
}
```

- `base` and `tip` are the commits compared: where the phase left the
  main line, and the phase's tip, whose files are the nodes. `tip_ref`
  says what gave the tip: the phase's branch while it exists, `HEAD`
  for an open phase with no branch of its own, or the closing merge
  for a closed phase, or the range as given. `base` is null when where the work left the main
  line is not known, and then no node carries a diff. `phase` is null
  in a project that has never opened one.
- `nodes` are the repository's source files, sorted by `path`, which
  is relative to the repository root and is the node's identity. A
  file is source by its extension; `language` says which. A file that
  matches a `[map] contracts` pattern in `.osiris/config.toml` is a
  node as well, with `language` null when it is not source code.
  Files that are neither are not on the map, whatever the phase did to
  them.
- Test files are not on the map either: a file that would be a node
  and matches a `[map] tests` pattern has no node and no edge, unless a
  `contracts` pattern also matches it. By default the patterns are each
  language's convention: every file under a `tests`, `test` or
  `__tests__` directory, and every file named as a test beside its
  source (`*_test.go`; `*.test.ts`, `*.spec.ts` and the same for
  `.tsx`, `.js` and `.jsx`; `*_test.clj`, `.cljs` and `.cljc`). The
  tests verify the behaviour
  that lands in the source; `totals.tests` says what the phase did to
  them.
- `status` is `added`, `modified`, `deleted` or `unchanged` in the
  phase, and `added` and `removed` count the lines the phase added and
  removed (`git diff --numstat` of `base` against `tip`, renames not
  followed). A deleted file is a node with no edges.
- `external` says how the file touches the outside, found from what it
  imports: any of `database`, `filesystem`, `network` and `process`,
  sorted; empty when it does not. `contract` is whether a `[map]
  contracts` pattern matches it.
- `weight` is how much the node should draw the eye. It is 1 for a
  file nothing happened to, grows with the size of the diff (on a log
  scale) and is 2 higher for a file that is external or a contract. A
  renderer may size by it; the exact formula is not part of the
  contract.
- `dependents` is how many other nodes have an edge to this one: the
  files that reference it, each counted once whatever kinds of line do.
- `risk` says how closely a changed file should be read, so the person
  sees where to look first; it is null for an `unchanged` node. It has
  two layers. `computed` is what `ris` works out with no model: a
  `level` of `low`, `medium` or `high`, and the `signals` that count
  toward it, each with its name in `signal` and the same in words, with
  its numbers, in `reason`. The signals are `outside` (the file is
  `external`), `contract`, `diff` (the lines added plus removed are 50
  or more, and count double from 200) and `dependents` (3 or more, and
  double from 8), in that order; `signals` is empty when none counts.
  A contract counts double and touching the outside once; two points
  are `medium` and four `high`, so one mild signal alone stays `low`
  and `high` takes signals together. The thresholds are not part of
  the contract; the level, and the reasons given for it, are. `judged`
  is what an auditor recorded for the file in this phase with
  `ris audit --file`: its `level`, one line of `why`, and the `seat`;
  the latest, if more than one was recorded, and null when none was.
  `risk.level` is the level that stands, and the one to draw: the
  judgement's where there is one, and the computed one otherwise. A
  closed phase's map keeps its judgements.
- `functions` and `marks` look inside a changed file of Rust,
  TypeScript, Go or Clojure, read from its syntax tree at `tip` and
  its diff; they are null for any other language, an unchanged or
  deleted file, and when `base` is null. `functions` are the
  functions the phase changed (a line added in one, or removed from
  it), in the order they start: `name` as a reader finds it (a method
  with its type in front), `start` and `end` lines at `tip`, the lines
  `added` in it and `removed` from it, the kinds of `effects` on its
  lines, whether it is `direct` (holds an effect site itself), the
  functions of the repository it `calls` (`path` and `function`), its
  `steps` one step from an effect, whether it is `wide` itself, and
  its `risk`, computed from the same signals as a file's (its effects
  and the size of its change), with one point more and the signal
  `reach` when it has a step that counts, as `level` and `signals`. A
  step is a direct function it calls (`direction` `triggers`) or one
  that calls it (`feeds`), with that function's `path`, `function` and
  `effects`, and whether that function is `wide`. A function is wide
  when the functions it calls, or those that call it, lie in more than
  half of the files that hold functions, and in at least eight: a
  command's dispatcher, a helper everything uses. Most functions are
  one step from such a function, so a step to one does not count
  toward the level, and no step of a function that is wide itself
  does. Calls are resolved over every file on the map of those
  languages, and only where the text says which function is meant: a
  call into a module the repository does not hold (a standard library,
  a package, another crate) is left out; a call that cites a module
  means the functions of the file or directory named as the module's
  last segment is; a name with a type in front means that type's
  method; and a name with neither means a function of the caller's own
  file, or in Go, where a package is a directory, failing that its
  directory. A method called on a value is a
  call only where the text says the value's type (`self` or `this`, a
  Go method's receiver, a parameter or a `let` with its type, a `let`
  set to `Type::new(..)`, `Type::default()` or a struct written out),
  and then means that type's method. A name the function binds more
  than once (shadowed by another `let`, a loop or a pattern) says
  nothing, since which binding a call sees takes the scopes. On any
  other value it is not
  resolved, so a call is never matched to a method by its name alone
  and the hint errs toward missing a step. `marks` are the
  lines that touch the outside (an effect site), on a line the phase
  changed or in a function it changed, by line: `line` at `tip`,
  `kind` (`database`, `filesystem`, `network` or `process`), the
  innermost `function` it sits in, and `risk`, that function's level,
  which is the line's (null outside any function, where the file's
  stands). A file's own `risk` does not change with them. An effect
  site is a name the code uses, its imports and aliases resolved
  (`std::fs::read`, `fs.readFile`, `os.ReadFile`,
  `clojure.java.io/file`), that is one of the language's patterns or
  lies under one: a list shipped per language, extended per project in
  `[map.effects.<language>]` of `.osiris/config.toml`. A method called
  on a value cites no module and is not read.
- `call_graph` holds the calls around the phase's changed functions,
  for a view of one function: `functions`, sorted by `path` and then
  `start`, are every changed function and every function one call from
  one, in full, and the functions one call further, by name only. Each
  has an `id` (`path:start`), its `path`, `name`, `start` and `end`,
  whether it is `direct` and its `effects`, its effect `sites` (`line`
  and `kind`), the lines of it the phase added (`changed`), its text at
  `tip` as `lines` (one entry a line from `start`), and the ids of the
  functions it `calls` and its `callers`. A function given by name only
  has `lines` null and no sites, calls or callers. Empty when no file is
  read inside.
- `ranked` is the path of every changed node, each once, in the order
  to read them: the highest `risk.level` first, then the greatest
  `weight`, then by `path`. It is the order `ris map --list` prints
  and the page lists, so neither ranks the files itself.
- `edges` are how the code connects, each from the file that references the
  other, sorted. `kind` is the kind of line that makes the edge. For
  Rust: `mod` (a `mod name;` line, to the module's file) and `use` (a
  `use` line or a qualified path through `crate`, `self`, `super` or a
  package of the repository, to the deepest module file it references).
  For TypeScript: `import` (an `import` or `export ... from`, a
  `require` or an `import()` of a relative specifier, to the file it
  references: with or without its extension, `./wire.js` for `wire.ts`, or
  a directory's `index` file). For Go: `import` (an import path under
  a module a `go.mod` in the repository declares, to every Go file in
  that package's directory). For Clojure: `require` (a namespace an
  `ns` form's `:require` or `:use` lists, to every file whose `ns` form
  declares it). Rust's edges are found by scanning the text, the
  others' from their syntax trees; a language with no scanner yet has
  nodes and no edges, and gaining one adds edges and `kind` values
  without changing the document's shape.
- `totals` counts the nodes (`files`), those not `unchanged`
  (`changed`), their lines `added` and `removed`, and the nodes that
  are external or a contract (`outside`). `tests` counts the test files
  left off the map in the same terms: all of them (`files`), those the
  phase changed (`changed`), and the lines `added` and `removed` in
  them. A page shows it as one line of text.

- `diffs` holds each changed node's unified diff between `base` and
  `tip`, by `path`: the text `git diff` writes for that one file, with
  its file header (`diff --git`, `index`, `---`, `+++`), then each hunk
  header (`@@ -old,count +new,count @@`) and its lines, marked in the
  first column as added (`+`), removed (`-`) or context (a space),
  with three lines of context, the prefixes `a/` and `b/`, and renames
  not followed. An added file's old side is `/dev/null`, and a deleted
  file's new side. A node that is `unchanged` has no entry, and
  neither has a file that is not a node; the object is empty when
  `base` is null. A binary file's entry has the header and git's one
  line saying the files differ, and no hunk. Bytes that are not UTF-8
  are replaced. The page draws a clicked node's entry in a pane beside
  the graph, so another renderer can draw the same pane.
- `colours` holds the colours of the code a page draws, by `path`. An
  entry has `old` and `new`, each an object from a line's number (from
  1, as a string) to that line's coloured spans: `old` numbers the file
  at `base` and holds the lines the file's diff removes, and `new`
  numbers the file at `tip` and holds the lines its diff adds or keeps
  as context and the lines of each function `call_graph` gives in
  full. A span is `[start, end, kind]`: it starts at `start`, ends
  before `end`, counted in UTF-16 code units from the start of the
  line, and `kind` is `keyword`, `string`, `comment`, `number`, `type`
  or `function`. Spans are in order and do not overlap; what lies
  between them has no colour of its own. A token is read from the whole
  file on its side, so a comment or string that spans lines is coloured
  on each. The language is found from the file's name; a file whose
  language is not known has no entry, a line with nothing coloured has
  none, and the object is empty when `base` is null.

`crates/ris/src/tests/map_fixture.rs` pins these keys.

## The progress document

The progress of the work is one JSON object that the progress page
draws (`ris ui` opens the page in a window, which hands it a new
document whenever the log or a seat's run has moved). No command prints
it: `ris ui` has no `--json` data. It is in the schema as `Progress`,
so another renderer can draw the same picture, and where `ris summary
--json` carries a part the same types are used, so the two cannot
disagree.

- `phase` is the open phase and `phase_state` its state in one line and
  as counts, as `ris summary` gives them; both are null with no phase
  open. Then `next_phase` gives the phase the next `ris phase open`
  opens and the items tagged for it; it is null while a phase is open.
- `items` are the open phase's items that are neither superseded nor
  retired, in id order: `id`, `goal_start` (the goal's first sentence,
  cut at 120 characters), `state` as `ris summary` shows it (`ready`,
  `waiting`, `claimed`, `blocked`, `done` or `merged`), `seat` (who
  holds it, or who did it), `waits_on` (the ids it is set aside on or
  whose merge it waits for), `audited_by`, `decisions` (the decisions
  about it, as `ris show --json` gives them, each with its answer and
  rationale once taken) and `messages` (the messages about it, newest
  first, each in full, as `ris show --json` gives them to the person:
  those the person did not send).
- `graph` is what waits on what in the open phase, the tree `ris
  summary` draws, with the open decisions and person actions attached.
- `seats` is every seat as `ris summary` gives it: running or stopped
  and why, its last activity and what it holds, and `merge_line`, what
  its merge waits for in the line of merges, as a seat's `work` has it
  in `ris status`, or null where it has no merge waiting. The page
  draws a seat's line from `stop_said` and `next_said`, each of its
  `waits` and each piece of its `work` from `said`, so it says what
  `ris summary` and `ris status` say. A seat's row opens on its `run`,
  its closing message marked as its own words, its `faults` and each
  item of `in_hand`, and an item's row on its `decisions` and
  `messages`, each a row that opens in its turn.
- `supervisor` is where the supervisor, which starts the seats, stands,
  worked out from what `ris status --json` gives as `supervisor`:
  `state`, one of `up` (it is alive), `down` (it is not alive and
  nothing waits for it: no seat is due or has anything in its queue,
  and it did not end in a failure) and `fault` (it is not alive, and a
  seat is due or has something in its queue, or the latest supervisor
  ended with no record, or its end is recorded as an error); and
  `line`, what `ris status` prints of the supervisor, with the next
  step where it is down. The window's bar draws its mark from the two,
  whichever view is shown, and decides nothing of the state itself.
- `decisions` are the open substantive decisions of every phase, which
  wait on the person.
- `failed_checks` are the failed runs of checks on the open phase's
  items, newest first: `item`, `check`, `evidence`, `at` (milliseconds
  since the Unix epoch, 0 when unknown) and `passed_since`, true when a
  later run of the same check on the same item passed.
- `events` are the latest of the whole log, newest first, at most 30:
  `seq`, `at`, `kind` (`claim`, `merge`, `finding`, `decision_raised`,
  `decision_taken`, `seat_started` or `seat_stopped`), `by`, the `item`
  or `decision` it is about, and `line`, the event in words.
- `built_at` is when the document was built, in milliseconds since the
  Unix epoch, and `stale_after_seconds` how old it may be, by the
  reader's clock, before the page marks it stale (60: twice the 30
  seconds a following window ever leaves one unbuilt, so an older one
  says the window has stopped following). `look_error` is why the
  window's latest look at the work failed, while no look since has
  succeeded, the rest being the last document built; null while looks
  succeed.
- `config_unreadable` is true when `.osiris/config.toml` or
  `.osiris/checks.toml` changed while the window was open and can no
  longer be read as text or no longer parses: the window reads both
  again whenever their contents change, and where a change cannot be
  read or does not parse it keeps the last that did, so the seats are
  as that one gives them. Nothing from the file is in the document.
  False otherwise. The map view takes in a changed configuration the
  same way (its main line and `[map]` settings), keeping the last good
  one, and carries no such key.

## The open phase's map, kept current

The open phase's map is also kept as a document for a page that
follows the work to draw: the Map view of the page `ris ui`
opens. No command prints it. It is in the schema as
`page.map`, and it is the map document above with keys added and none
removed or changed, so what draws `ris map --json` draws this.

It is built again only when what a map shows can have changed: the
phase's branch moved (a merge), a risk judgement was recorded, or a
phase opened or closed. A claim, a message and a seat's output build
nothing.

- `open` says whether a phase is open. With none, the document holds no
  map: none of the map document's keys is there.
- `tip`, the map document's own key, is the commit at the tip of the
  phase's branch. `tip_item` is the item whose merge put it there and
  `tip_merged_at` when the log recorded that merge, in milliseconds
  since the Unix epoch; both are null when no recorded merge did (no
  item is merged yet, or the branch was moved by hand).
- `judged_at` is when the latest risk judgement the map carries was
  recorded, or null with none.
- `built_at` is when the document was built. Its age says nothing of
  whether it is current, since nothing rebuilds it while the map would
  be the same. `looked_at` says that: when what follows the work last
  looked and found the document still the map, which it writes at most
  every 30 seconds. `stale_after_seconds` (60) is how long ago that may
  be, by the reader's clock, before the page says the view is not
  current. A document that differs from the last only in `looked_at`
  has nothing new to draw.
- `look_error` is why the latest look at the work, or the latest build
  of the map, failed, while none since has succeeded, the rest being
  the last document built; null while they succeed.

`crates/ris/tests/map_live.rs` pins these keys.

## The person's latest leap

The Leap view of the page `ris ui` opens draws the person's latest leap
in the open phase. No command prints the document. It is in the schema
as `page.leap`. The leap is read back from the log and the repository:
its places as the log recorded them, their code and what git blames for
each at the commit the leap was drawn at, whatever has been committed
since. It is read again only when what was read can have changed: a
leap was drawn, a phase opened or closed, a risk judgement was recorded
or a spot check drew places. Any other change to the log gives the
leap as last read, with a new `built_at`; what the person has answered
at its places is in the log alone, and every document has it as the
log then holds it.

- `line` is what the view says at its top: the leap's number, phase,
  commit and how many places it drew, or that no leap has been drawn in
  the open phase, or that no phase is open.
- `leap` is the leap as `ris leap --json` gives one drawn (`phase`,
  `draw`, `commit`, `places`), or null with none to show.
- `shown` has an entry for each place of `leap`, in its order, in the
  words `ris leap --list` prints for the place, so the view writes none
  of its own: `heading` (its number, file, lines and function, and
  whether the phase changed it), `orientation` (a line each for what
  last changed it, its file's risk and dependents, and whether a spot
  check drew it), `answer`, the command that records what is wrong
  there, `nothing_wrong`, the command that records that nothing is, and
  `answered`: a line for each answer the person has given at the place,
  in the order given, and after them a line for what each spot check
  that drew the place found there. `answered` is empty until the place
  is answered, so what a spot check found is given with the answer and
  not before. Empty where `leap` is null.
- `colours` is the colours of the places' code by path, in the form of
  the map document's `colours`: the lines of each place under `new`, by
  line number, and nothing under `old`.
- `built_at`, `stale_after_seconds` and `look_error` are as the backlog
  document's below.

`crates/ris/src/render/tests/leap.rs` pins the words, and
`crates/ris/src/cmd/tests/leap.rs` the read-back.

## The items outside the open phase

The Backlog view of the page `ris ui` opens draws the items outside
the open phase: every item that has no phase or is tagged for a phase
not yet open, and is not merged, retired or superseded. No command
prints the document. It is in the schema as `page.backlog`. It is built
from the log alone, with no call to git, again whenever the log's head
moves and otherwise every 30 seconds.

- `open` is the open phase, which an item is brought into, or null
  with none open.
- `line` is what the view says at its top: how many items there are,
  and how many of them are tagged for a phase not yet open and how many
  for none.
- `items` lists each item once, in id order: `id`, `phase` (the phase
  it is tagged for, or null), `goal_start` (as the progress document's
  items carry it), `goal` whole, `state` as `ris summary` shows it
  (`ready`, `waiting` or `blocked`), `waits_on` (the ids it is set aside
  on or whose merge it waits for), `depends_on` (every item it depends
  on, merged or not, a replaced one given by what replaced it) and
  `bring_in`, the command that brings it into the open phase (`ris item
  bring-in I-n`), or null with no phase open.
- `groups` are the items by the phase they wait for: each phase not yet
  open that has items tagged for it, in phase order, then the items
  with no phase; a group with no items is left out. Each has its
  `phase` (null for none) and its `lines`, the tree `ris summary` draws
  of those items, in its order: `id`, `branch` (what is drawn before the
  item, as the summary's text draws it; empty for a root) and `above`
  (the item is drawn in full on a line above, under another parent).
- `built_at`, `stale_after_seconds` and `look_error` are as the
  progress document's.

`crates/ris/src/render/tests/backlog_doc.rs` pins these keys.

## The decisions

The Decisions view of the page `ris ui` opens shows the decisions
waiting to be taken and reads back over those taken, in every phase.
No command prints the document. It is in the schema as
`page.decisions`. It is built from the log alone, by the code `ris
eli5` prints a decision with, again whenever the log's head moves and
otherwise every 30 seconds.

- `line` is what the view says at its top, a count of each list: how
  many decisions wait to be taken, how many have been taken, and how
  many of those were substantive and how many mechanical; and where any
  do, how many taken decisions wait for a follow-up.
- `follow_ups` is how many taken decisions, of any phase, wait for a
  follow-up: what `ris decision follow-ups` lists, held by a seat or
  not, as `phase_state` in `ris summary --json` counts them.
- `waiting` lists the decisions waiting to be taken, which are the
  person's queue: the open substantive decisions of every phase, in the
  order raised. Each has `raised_at`, when it was raised, in
  milliseconds since the Unix epoch (0 when unknown), `phase`, the
  phase that was open when it was raised (null when none was),
  `decision` and `explanation` as `ris eli5 --json` gives them, and
  `answers`, the commands that answer it as `ris eli5` prints them: the
  one that takes one of its options, then the one that gives an answer
  outside them. A decision taken leaves this list for `decisions`.
- `decisions` lists every decision taken, the newest first: `taken_at`,
  when it was taken, in milliseconds since the Unix epoch (0 when
  unknown), `phase`, the phase that was open when it was taken (null
  when none was), and `decision` and `explanation` as `ris eli5 --json`
  gives them. A text removed from the log reads `[text removed]`, as
  `ris show` prints it.
- `sent_back` lists the decisions the person sent back to their raisers
  as unclear and not yet written again, in the order raised, each as
  `ris eli5 --json` gives it, its `decision` carrying `sent_back`. The
  view shows each as sent back, with what the person found unclear,
  and not as waiting on the person.
- `phases` lists every phase the log has, the newest first, each as
  `ris report --json` gives its phase: `id`, `goal`, `state` and
  `branch`.
  The view narrows its list to one of them, and heads each phase's
  decisions with its id and goal.
- `built_at`, `stale_after_seconds` and `look_error` are as the
  progress document's.

`crates/ris/src/render/tests/decisions_doc.rs` pins these keys.

## The measurements

The Metrics view of the page `ris ui` opens shows what each phase's
work cost and how it went. No command prints the document. It is in
the schema as `page.metrics`. It is built from the log alone, by the
code `ris metrics` prints with, again whenever the log's head moves and
otherwise every 30 seconds.

- `line` is what the view says at its top.
- `opens_on` is the phase the view opens on: the open phase, or the
  last closed where none is open, as `ris metrics` with no id chooses;
  null when no phase has opened.
- `phases` lists every phase the log has, the newest first, each with
  `phase`, as `ris report --json` gives its phase (`id`, `goal`,
  `state` and `branch`), `metrics`, what `ris metrics P-n --json`
  gives for it, and `items`, what `ris metrics I-n --json` gives for
  each item tagged for it, in id order. A measure not known is
  `{"unknown": "…"}` with why, as there.
- `built_at`, `stale_after_seconds` and `look_error` are as the
  progress document's.

Above the phases, the view draws a table of how each phase grew
against how it merged, one row for each entry of `phases` from its
`metrics.growth`, in the document's order, so the open phase, where
there is one, is the first, and is marked: opened with, added to it,
merged, still in the work, merged for each item opened with, reworks
for each item merged and the longest chain of reworks.

The view sums and counts nothing itself. It writes a time of a second
or more in hours, minutes and seconds, and a spend in dollars to the
cent, or to two significant digits for a spend under a cent, written
in digits however small, so a measured spend never reads as none. It keeps the number the document
has in the cell's title.
`crates/ris/src/render/tests/metrics.rs` pins these keys.

## What a page asks the window to do

The pages of the window `ris ui` opens read the documents above, and
two of its views also change the log: the Decisions view takes a
decision waiting, and the Leap view answers a place of the latest
leap. A page asks the window's own process for one of a fixed set of
acts, each a command of `ris`, which the process does with that
command's own function. No command prints what is asked or answered,
and neither is in the schema; `crates/ris/src/act.rs` states both.

What is asked is one JSON object, with its `act` saying which:

- `{"act": "decide", "decision": "D-4", "option": 1, "reason": "…"}`
  takes the decision as that option, as `ris decide D-4 --choose 1
  --reason "…"` does.
- `{"act": "decide_other", "decision": "D-4", "other": "…", "reason":
  "…"}` takes it by an answer outside its options, as `ris decide D-4
  --other "…" --reason "…"` does. In both, `reason` may be left out,
  and the decision is then taken as the command takes it with none.
- `{"act": "leap_answer", "draw": 412, "place": 3, "about": "I-7",
  "wrong": "…"}` says what is wrong at that place of that leap, as
  `ris leap --answer "…" --draw 412 --place 3 --about I-7` does;
  `about` is null where no item is given.
- `{"act": "leap_nothing_wrong", "draw": 412, "place": 3}` says that
  nothing is wrong there, as `ris leap --nothing-wrong --draw 412
  --place 3` does.

Anything else is refused: an act that is not one of these, a key an
act does not have, a value of another type. Who acts is no key of what
is asked. The process acts as the actor of the command that opened the
window, which `ris ui` refuses to any but the person, and each act
passes the check its command makes of the actor. The page shows that
actor, which it is written with, and never sends it.

The page sends the object by `POST` to the path `act` under its own
address, as text in the request's `ris-asked` header. A request to
that path by another method, or without the header, is refused. The
answer is `{"ok": true, "said": "…"}`, where `said` is what the command
prints, or `{"ok": false, "said": "…"}`, where it is the command's
refusal; this is not the envelope a command's `--json` gives. An act
changes no document itself: the documents follow the log, and the next
one a view reads carries what the act recorded.

`crates/ris/src/tests/act.rs` pins the decision acts and the refusals,
`crates/ris/src/cmd/tests/leap.rs` the leap's acts, and
`crates/ris-window/src/tests/lib.rs` the request.

## The records an id opens

On any view of the page `ris ui` opens, a click on an id (`I-7`, `D-4`,
`A-2`, `P-3`, `M-12`, or the start of an evidence id) shows the record
it references in a pane beside the view, as `ris show` prints it for the
person who opened the window. The window reads the log again whenever
its head moves and otherwise every 30 seconds, with the evidence of
each failed run of a check in the open phase, on its items or after its
merges, from its store, and holds what it read. No command prints
either of the two documents below.

The page follows `page.records`, which says when the window read them:

- `built_at`, `stale_after_seconds` and `look_error` are as the
  progress document's.

On a click, and again for the record the pane shows each time
`page.records` changes, the page asks at `record/<word>` for the word
clicked, and the window answers with `page.record`:

- `asked` is the word asked for.
- `record` is the record it references, or null where it references none: `id`,
  the word asked for, or for evidence its whole id; `text`, what `ris
  show <id>` prints with no colour; and `data`, what `ris show <id>
  --json` carries as its data.

The records are asked for one at a time, and not sent whole, because on
a log of a few hundred items they come to megabytes
(`crates/ris/benches/records.rs` measures them). The page runs no
command to show a record. A word that has the form of an id and references
no record opens nothing. The start of an evidence id references it as `ris
show` takes one: `E-` or `E` in either case, and at least eight hex
digits, the start of one piece of evidence alone (`evidence::named_start`).
`crates/ris/src/render/tests/records.rs` pins these keys.
