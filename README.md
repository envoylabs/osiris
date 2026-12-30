# osiris

```
                                      osirisosirisosir
                              risosiris              isosi
                         risosi                          ris
                    risosi                                 o
                 sosi                                      s
              siri                                        ri
           riso                                          si
         osi                                           iso
       ris                                           sir
      si                                          riso
     so                                        sosi
     i                                      siri
     r                                 siriso
     iso                          siriso
       siris              isosiriso
           osirisosirisosir
```

A harness for directing several coding agents in four steps: you open a
phase, bring the agents up, review, and close the phase. Agents build
and test in between and never wait for you; what needs your judgement
is queued for the review. Design: `DESIGN.md`.

## Quickstart

```
cargo install --locked --path crates/ris # --features window: `ris ui` and the map in a native window
export RIS_AGENT=person                  # you; agents get their seat's name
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

Binaries of `ris` for macOS and Linux, on arm64 and x86_64, are attached
to each release, so the first line needs no Rust toolchain.

Init gives the project editable starter rules in `.osiris/project-rules.md`
for a local setup or `docs/project-rules.md` for a tracked setup. Reviews
and spot checks use the rules the project keeps.

During step 2, `ris status` shows an item's checks and merge after its
builder hands it over. The builder's session ends at handover. The last
merge can still leave checks to run and phase reviews for the auditor.

If a seat stops mid-item, use `ris status` to see what it holds and
`ris logs <seat>` to read its last run. A seat stopped on a usage
limit is started again by itself once the limit resets, where its tool
says when as a time that gives one instant; `ris status` says when.
Otherwise run `ris up <seat>` after the limit resets. The seat resumes
its item in the same worktree. A seat whose agent tool could not reach
its service is started again by itself too, a minute later and then at
lengthening intervals for up to ten hours.

The unfinished work of a seat stopped on a usage limit is also kept
where another seat can reach it, on a branch `checkpoint/I-n` that ris
commits and never merges. With `[runner] pass_on_after` set to a length
(`2h`), an item whose seat's limit resets further off than that, or at
a time its tool did not give, returns to ready for another seat to
build on that branch; unset, the item waits for its seat. To keep a
limit from falling in the middle of an item, `ris seat set <seat>
--hold-back five_hour=90%` has the seat finish what it holds and take
nothing new once that usage window is at that share, until the window
resets; `ris status` shows the windows each seat's tool reports.

While seats run, and while ris runs a handed-over item's checks and
merge, it keeps the machine from sleeping for want of input (on macOS,
with `caffeinate`; `ris up` says where it has no guard). A closed lid
still sleeps the machine. `[runner] keep_awake = false` turns it off.

Closing the lid or losing the network in the middle of step 2 loses
nothing finished. `ris status` shows at once which seats no longer run,
and says so where nothing is left to start them again; `ris up` starts
them again, each with what it had in hand, and a cut hand-over is
asked for again with `ris done`. A hand-over cut in the rebase before
its merge leaves that rebase unfinished in the seat's worktree, and
`ris done` run again aborts it first.

Osiris ships skills for onboarding a project, writing a decision for
review, reviewing code, simplifying it and reviewing its security.
`ris skill` lists them, and `ris skill --install` writes them into the skills folder of
each agent tool whose program it finds on PATH; for a tool it does not
find it writes nothing and says so. When a seat's run stops, what it used is recorded:
`ris logs <seat>` shows the run's tokens and spend, and `ris show I-n`
the tokens of the runs that worked the item.

Where a git server makes the merge (`merge_on_close = false`), step 4
waits for it: push the phase's branch, have it merged there, pull, and
`ris phase close` closes the phase once its work is on the main line.

A lead, a builder and an auditor, step by step: `docs/quickstart.md`.
Every key of `.osiris/config.toml`, with its default: `docs/configuration.md`.
Building a client on `ris --json`: `docs/json.md`, with its JSON Schema
in `docs/json.schema.json` (`ris schema` prints it).
