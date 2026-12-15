# Skills

Agent skills that ship with osiris. Each is a folder here holding a
`SKILL.md`, with front matter giving its `name` (the folder's) and a
`description`. They are compiled into `ris`, so that a seat on any
agent tool reads one the same way, whatever its tool has loaded:

```
ris skill                  # the skills, with what each is for
ris skill osiris-onboard   # one skill's text
```

A skill added here is added to `SHIPPED` in `crates/ris/src/skills.rs`
too, with the roles whose seats can follow it; a test fails for a
folder that is not compiled in.

For the person's own sessions, and a seat that loads the person's
setup, the person writes them into the user skills folder of each agent
tool found on PATH, never into a project, so a client repository
carries no trace of them:

```
ris skill --install           # write what is missing or differs
ris skill --install --check   # say what that would write, writing nothing
```

Each tool's folder is the one its adapter names, under the home
directory: `.claude/skills` for Claude Code, `.agents/skills` for the
OpenAI agent CLI. A run replaces the folders of the shipped skills'
names and leaves every other folder there alone. Run it again whenever
the skills change: `ris up` says when a tool's folder is behind.

- `osiris-onboard`: load an existing project into osiris: checks, a
  backlog and standing decisions, imported after the person approves.
- `osiris-review`: review a change set for defects, and report each
  with where it is and the input or state that shows it.
- `osiris-simplify`: go over a change set for code that repeats what
  the project has, can be said more simply, does needless work or sits
  at the wrong level, and report each with what to do instead.

The last two read a change set, which is a range of commits read with
git: a phase's whole change for an auditor, a seat's own commit for a
writing seat. They are for the roles that may read history with git,
which an advisor may not.

Each skill's steps use only commands a seat's role allows: `ris`, and
for a skill that reads a change set the git commands that read
history. Two tests keep the skills and the seats' limits from drifting
apart: every `ris` command a skill names exists, and every `ris` and
`git` command a skill names is allowed to each role the skill is for,
by the same list a seat of that role is started with
(`crates/ris/tests/skills.rs`).
