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

Each tool's folder is the one its adapter gives, under the home
directory: `.claude/skills` for Claude Code, `.agents/skills` for the
OpenAI agent CLI. A run replaces the folders of the shipped skills'
names and leaves every other folder there alone. Run it again whenever
the skills change: `ris up` says when a tool's folder is behind.

- `osiris-decide`: write a decision put to the person so that someone
  who has not followed the work can take it: a procedure, a checklist
  whose checkable points `ris` refuses on, and three decisions each
  written both ways.
- `osiris-onboard`: load an existing project into osiris: checks, a
  backlog and standing decisions, imported after the person approves.
- `osiris-review`: review a change set for defects, and report each
  with where it is and the input or state that shows it.
- `osiris-simplify`: go over a change set for code that repeats what
  the project has, can be said more simply, does needless work or sits
  at the wrong level, and report each with what to do instead.
- `osiris-security`: review a change set for what it exposes: what
  comes from outside followed to where the change uses it, secrets,
  what a caller can newly do, what leaves the machine and each
  dependency added.

The last three read a change set, which is a range of commits read
with git: a phase's whole change for an auditor, a seat's own commit
for a writing seat. They are for the roles that may read history with
git, which an advisor may not.

## The form a skill keeps

A skill is written so that an agent on any agent tool and any model
can follow it and find what it is for:

- Its front matter gives its `name` and, in one line, a `description`
  that says what it does and when to use it. That line is what an
  agent choosing among skills reads.
- Each step says what to read, what to look for, what counts as a
  finding, and what the report of one holds.
- It refers to no tool, feature or model of one agent tool. It says what
  to read and what to run, never which of a tool's own tools to do it
  with.
- Its steps use only commands a seat's role allows: `ris`, and for a
  skill that reads a change set the git commands that read history.
- It asks for nothing a seat cannot do: it starts no other agent, and
  it asks an auditor, which never writes to the tree, to write
  nothing.
- It reads the same whether a person starts it by name in their own
  session or a seat's rules send the seat to it, so it says where a
  report goes for each.

Tests keep the skills to this, and the skills and the seats' limits
from drifting apart: each skill has its front matter; every `ris`
command a skill cites exists; every `ris` and `git` command a skill
cites is allowed to each role the skill is for, by the same list a
seat of that role is started with; and a skill that cites one of
Claude Code's own tools, as its adapter lists them, fails
(`crates/ris/src/tests/main.rs`, `crates/ris/src/tests/skills.rs`).
