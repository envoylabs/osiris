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
cargo install --locked --path crates/ris   # or download ris: binaries for macOS and Linux are attached to each release
export RIS_AGENT=person                    # you; agents get their seat's name
cd your-repo
ris init --local                           # nothing tracked changes
# .osiris/config.toml: set the denylist and the seats
ris phase open "the goal"                  # branches phase/P-1 from main
ris item add "a task"
ris up                                     # every seat's agent: they build, test and merge
ris status                                 # where each seat is and what it holds
ris ui                                     # the same in a window, kept current
```

The same steps, with a line on each: `docs/quickstart.md`.
The review, the close and all else a phase does, by topic: `docs/guide.md`.
Every key of `.osiris/config.toml`, with its default: `docs/configuration.md`.
Building a client on `ris --json`: `docs/json.md`, with its JSON Schema
in `docs/json.schema.json` (`ris schema` prints it).
