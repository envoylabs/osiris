# Skills

Agent skills that ship with osiris. Each is a folder here holding a
`SKILL.md`, with front matter giving its `name` (the folder's) and a
`description`. They are compiled into `ris`, so that a seat on any
agent tool reads one the same way:

```
ris skill                  # the skills, with what each is for
ris skill osiris-onboard   # one skill's text
```

A skill added here is added to `SHIPPED` in `crates/ris/src/skills.rs`
too; a test fails for a folder that is not compiled in.

For a person's own sessions, a skill can also be installed per user,
never into a project, so a client repository carries no trace of it:

```
cp -r skills/osiris-onboard ~/.claude/skills/
```

- `osiris-onboard`: load an existing project into osiris: checks, a
  backlog and standing decisions, imported after the person approves.

Each skill's steps use only `ris` commands; a test checks that every
command a skill names exists, so they do not drift apart.
