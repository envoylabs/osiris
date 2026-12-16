//! The skills osiris ships, as `ris skill` gives them: every `ris
//! <command>` a skill names is a real command, so the skills cannot
//! drift from the CLI unnoticed; every `ris` and `git` command one
//! names is allowed to each role the skill is for, by the hook that
//! holds a seat to its role; the list and each text are what is
//! compiled in; an unknown name is refused; and every role may read
//! them. A skill folder that is not compiled in fails the unit test
//! beside `crates/ris/src/skills.rs`, so every skill is read here.

mod common;
use common::Run;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ris::adapter::claude::allowlist;
use ris::config::{ChecksConfig, Role};
use ris::hook::{Limits, Verdict, decide};
use ris::skills::{SHIPPED, commands_named};
use serde_json::{Value, json};

fn ris(dir: &Path, agent: Option<&str>, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ris"));
    cmd.args(args)
        .current_dir(dir)
        .env_remove("RIS_ROOT")
        .env_remove("RIS_SEAT")
        .env("NO_COLOR", "1");
    match agent {
        Some(a) => cmd.env("RIS_AGENT", a),
        None => cmd.env_remove("RIS_AGENT"),
    };
    cmd.run()
}

fn ok(dir: &Path, agent: Option<&str>, args: &[&str]) -> String {
    let out = ris(dir, agent, args);
    assert!(
        out.status.success(),
        "{agent:?}: ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// A directory of the test's own, in its canonical form.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ris-skills-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

#[test]
fn every_ris_command_in_a_skill_exists() {
    let dir = scratch("commands");
    let mut checked = 0;
    for skill in SHIPPED {
        let named = commands_named(skill.text, "ris");
        assert!(!named.is_empty(), "{} names no ris command", skill.name);
        for command in named {
            let word: String = command["ris ".len()..]
                .chars()
                .take_while(|c| c.is_ascii_lowercase() || *c == '-')
                .collect();
            if word.is_empty() || word.starts_with('-') {
                continue;
            }
            let out = ris(&dir, None, &[word.as_str(), "--help"]);
            assert!(
                out.status.success(),
                "{} names `ris {word}`, which is not a command",
                skill.name
            );
            checked += 1;
        }
    }
    assert!(
        checked >= 5,
        "only {checked} commands found; is the skill there?"
    );
}

/// The onboarding skill asks for the project's constraints, and where
/// the answer goes, before any step that reads the project's code:
/// the checks read its build files, and the next step reads the rest.
#[test]
fn onboarding_asks_for_constraints_before_reading_the_project() {
    let text = ris::skills::named("osiris-onboard")
        .expect("the onboarding skill")
        .text;
    let at = |what: &str| {
        text.find(what)
            .unwrap_or_else(|| panic!("the onboarding skill has no `{what}`"))
    };
    let asked = at("ask the person what\n   constraints the project works under");
    let recorded = at("`## Constraints\n     on this project`");
    assert!(asked < recorded);
    for reads in ["## 2. Checks", "## 3. Read the project"] {
        assert!(
            recorded < at(reads),
            "the constraints must come before `{reads}`"
        );
    }
    assert!(text.contains("If agents may not work on the code, stop here"));
}

/// The approved constraints go into the source a rules file is rendered
/// from, never into the rendered file, which its next render overwrites:
/// the step that records them names the local source, and not the
/// local rendered file, as the place they go.
#[test]
fn onboarding_records_constraints_in_the_rules_source_not_the_rendered_file() {
    let text = ris::skills::named("osiris-onboard")
        .expect("the onboarding skill")
        .text;
    let from = text.find("## Constraints").expect("the constraints step");
    let to = from + text[from..].find("\n5. ").expect("the step after it");
    let step = &text[from..to];
    assert!(step.contains("`.osiris/project-rules.md`"), "{step}");
    assert!(!step.contains(".osiris/OSIRIS.md"), "{step}");
    assert!(step.contains("Never write the rendered file"), "{step}");
}

/// The simplify pass and the review each hold a change to simple, not
/// easy, and say that working is a low bar.
#[test]
fn the_simplify_pass_and_the_review_hold_a_change_to_simple_not_easy() {
    for name in ["osiris-simplify", "osiris-review"] {
        let text = ris::skills::named(name).expect("a shipped skill").text;
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for words in [
            "simple, not easy",
            "un-interwoven",
            "is a low bar, and not the one",
        ] {
            assert!(flat.contains(words), "{name} has no `{words}`");
        }
    }
}

/// What the hook that holds a seat to its role says of `command` for a
/// seat of `role` in a project that adds nothing to the role's list. A
/// placeholder (`<base>`, `<main line>`) stands for one word.
fn verdict(role: Role, command: &str) -> Verdict {
    let mut plain = String::new();
    let mut rest = command;
    while let Some((before, after)) = rest.split_once('<') {
        plain.push_str(before);
        plain.push('x');
        rest = after.split_once('>').expect("a placeholder closes").1;
    }
    plain.push_str(rest);
    let limits = Limits {
        role,
        allow: allowlist(role, &ChecksConfig::default(), &[]),
        protected: Vec::new(),
        closed: Vec::new(),
    };
    decide(
        &limits,
        &json!({"tool_name": "Bash", "tool_input": {"command": plain}}),
    )
}

#[test]
fn a_skill_names_only_commands_its_roles_may_run() {
    for skill in SHIPPED {
        assert!(!skill.roles.is_empty(), "{} is for no role", skill.name);
        let mut named = commands_named(skill.text, "ris");
        named.extend(commands_named(skill.text, "git"));
        for command in &named {
            for role in skill.roles {
                assert_eq!(
                    verdict(*role, command),
                    Verdict::Allowed,
                    "{} names `{command}`, which a {} seat may not run",
                    skill.name,
                    role.as_str()
                );
            }
        }
    }
}

/// The check above can fail: a command that writes history is refused
/// to an auditor, and any git command to an advisor.
#[test]
fn the_check_of_a_skill_s_commands_refuses_what_a_role_may_not_run() {
    assert_eq!(
        verdict(Role::Auditor, "git diff <base>...<tip>"),
        Verdict::Allowed
    );
    assert_ne!(verdict(Role::Auditor, "git commit -m x"), Verdict::Allowed);
    assert_ne!(
        verdict(Role::Auditor, "git status --porcelain"),
        Verdict::Allowed
    );
    assert_ne!(
        verdict(Role::Advisor, "git log --oneline"),
        Verdict::Allowed
    );
    assert_eq!(verdict(Role::Advisor, "ris show I-1"), Verdict::Allowed);
}

/// The three skills that read a change set are for every role that may
/// read history with git, the auditor among them.
#[test]
fn the_three_reviews_are_for_writing_seats_and_auditors() {
    for name in ["osiris-review", "osiris-simplify", "osiris-security"] {
        let skill = ris::skills::named(name).expect(name);
        for role in [Role::Lead, Role::Builder, Role::Auditor] {
            assert!(skill.roles.contains(&role), "{name}: {}", role.as_str());
        }
        assert!(
            !commands_named(skill.text, "git").is_empty(),
            "{name} reads no change set"
        );
    }
}

#[test]
fn the_list_names_every_skill_with_what_it_is_for() {
    let dir = scratch("list");
    let text = ok(&dir, None, &["skill"]);
    let json: Value = serde_json::from_str(&ok(&dir, None, &["--json", "skill"])).unwrap();
    let listed = json["data"]["skills"].as_array().expect("a list");
    assert_eq!(listed.len(), SHIPPED.len(), "{json}");
    for (skill, entry) in SHIPPED.iter().zip(listed) {
        assert!(text.contains(skill.name), "{text}");
        assert!(text.contains(skill.description()), "{text}");
        assert_eq!(entry["name"], skill.name, "{json}");
        assert_eq!(entry["description"], skill.description(), "{json}");
    }
}

#[test]
fn a_skill_is_printed_as_its_file_holds_it() {
    let dir = scratch("text");
    for skill in SHIPPED {
        let text = ok(&dir, None, &["skill", skill.name]);
        assert_eq!(text.trim_end(), skill.text.trim_end(), "{}", skill.name);
        let json: Value =
            serde_json::from_str(&ok(&dir, None, &["--json", "skill", skill.name])).unwrap();
        assert_eq!(json["data"]["text"], skill.text, "{}", skill.name);
        assert_eq!(json["data"]["name"], skill.name, "{}", skill.name);
    }
}

#[test]
fn an_unknown_name_is_refused_with_the_names_there_are() {
    let dir = scratch("unknown");
    let out = ris(&dir, None, &["skill", "no-such-skill"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("no-such-skill"), "{err}");
    for skill in SHIPPED {
        assert!(err.contains(skill.name), "{err}");
    }
}

/// A project whose runner is `fake-agent`, a home directory and a PATH
/// holding only that program, all made by the test, so that exactly
/// one agent tool (Claude Code's adapter, which runs the configured
/// program) is found and the machine's own home is never touched.
struct Home {
    repo: PathBuf,
    home: PathBuf,
    bin: PathBuf,
}

impl Home {
    fn new(name: &str) -> Self {
        let base = scratch(name);
        let (repo, home, bin) = (base.join("repo"), base.join("home"), base.join("bin"));
        for d in [&repo, &home, &bin] {
            fs::create_dir_all(d).unwrap();
        }
        let fake = bin.join("fake-agent");
        fs::write(&fake, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        ok(&repo, Some("person"), &["init", "--local"]);
        fs::write(
            repo.join(".osiris/config.toml"),
            "denylist = [\"example client\"]\n[runner]\nprogram = \"fake-agent\"\n\
             [agents.rook]\nrole = \"builder\"\n",
        )
        .unwrap();
        Self { repo, home, bin }
    }

    fn ris(&self, agent: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ris"))
            .args(args)
            .current_dir(&self.repo)
            .env("RIS_AGENT", agent)
            .env_remove("RIS_ROOT")
            .env_remove("RIS_SEAT")
            .env("NO_COLOR", "1")
            .env("HOME", &self.home)
            .env("PATH", &self.bin)
            .run()
    }

    fn ok(&self, agent: &str, args: &[&str]) -> String {
        let out = self.ris(agent, args);
        assert!(
            out.status.success(),
            "{agent}: ris {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    /// `ris --json <args>`, checked against the committed schema.
    fn json(&self, agent: &str, args: &[&str]) -> Value {
        let mut all = vec!["--json"];
        all.extend_from_slice(args);
        let v: Value = serde_json::from_str(&self.ok(agent, &all)).unwrap();
        common::validate(&all, &v);
        v["data"].clone()
    }

    fn skill_md(&self, folder: &str, name: &str) -> PathBuf {
        self.home.join(folder).join(name).join("SKILL.md")
    }
}

#[test]
fn install_writes_each_skill_for_the_tools_found_and_only_those() {
    let h = Home::new("install");
    // A skill of the person's own, which the install leaves alone.
    let theirs = h.skill_md(".claude/skills", "their-own");
    fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    fs::write(&theirs, "theirs\n").unwrap();

    let out = h.ok("person", &["skill", "--install"]);
    assert!(out.contains("claude: wrote"), "{out}");
    assert!(out.contains("codex: codex not found on PATH"), "{out}");
    for skill in SHIPPED {
        let written = fs::read_to_string(h.skill_md(".claude/skills", skill.name)).unwrap();
        assert_eq!(written, skill.text, "{}", skill.name);
    }
    assert!(
        !h.home.join(".agents").exists(),
        "nothing for a tool not found"
    );
    assert_eq!(fs::read_to_string(&theirs).unwrap(), "theirs\n");

    // Again: nothing to write, and it says so.
    let out = h.ok("person", &["skill", "--install"]);
    assert!(
        out.contains("claude: every skill in ~/.claude/skills is as shipped, nothing written"),
        "{out}"
    );
    let data = h.json("person", &["skill", "--install"]);
    assert_eq!(data["tools"][0]["wrote"], serde_json::json!([]), "{data}");
    assert_eq!(fs::read_to_string(&theirs).unwrap(), "theirs\n");
}

#[test]
fn check_finds_a_changed_skill_and_install_replaces_it() {
    let h = Home::new("check");
    h.ok("person", &["skill", "--install"]);
    let name = SHIPPED[0].name;
    let path = h.skill_md(".claude/skills", name);
    fs::write(&path, "changed by hand\n").unwrap();
    fs::write(path.with_file_name("extra.md"), "beside it\n").unwrap();

    // A seat may check; it writes nothing.
    let out = h.ok("rook", &["skill", "--install", "--check"]);
    assert!(out.contains(&format!("{name} not as shipped")), "{out}");
    assert!(out.contains("next: `ris skill --install`"), "{out}");
    let data = h.json("rook", &["skill", "--install", "--check"]);
    assert_eq!(data["check"], true, "{data}");
    assert_eq!(
        data["tools"][0]["differs"],
        serde_json::json!([name]),
        "{data}"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "changed by hand\n");

    // A seat may not install.
    let out = h.ris("rook", &["skill", "--install"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("only the person"));

    // The person's install replaces the folder, what was beside it too.
    let data = h.json("person", &["skill", "--install"]);
    assert_eq!(
        data["tools"][0]["wrote"],
        serde_json::json!([name]),
        "{data}"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), SHIPPED[0].text);
    assert!(!path.with_file_name("extra.md").exists());
    let out = h.ok("person", &["skill", "--install", "--check"]);
    assert!(!out.contains("next:"), "{out}");
}

/// A file where a skill's folder would be is the person's to move: the
/// install leaves it, writes every other skill for every tool found,
/// says what it did for each, and fails naming the file.
#[test]
fn a_file_at_a_skill_s_path_is_left_named_and_the_rest_installed() {
    let h = Home::new("file-at-path");
    // The OpenAI CLI's adapter is found too, so a second tool is written.
    let codex = h.bin.join("codex");
    fs::write(&codex, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&codex, fs::Permissions::from_mode(0o755)).unwrap();
    let held = SHIPPED[0].name;
    let file = h.home.join(".claude/skills").join(held);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "the person's own file\n").unwrap();

    let check = h.json("person", &["skill", "--install", "--check"]);
    assert_eq!(
        check["tools"][0]["blocked"],
        serde_json::json!([held]),
        "{check}"
    );

    let out = h.ris("person", &["skill", "--install"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{err}");
    assert!(
        err.contains(&format!(
            "left ~/.claude/skills/{held} alone: it is not a folder"
        )),
        "{err}"
    );
    assert!(err.contains("codex: wrote"), "{err}");
    assert!(
        err.contains("refused: not every skill was written"),
        "{err}"
    );
    assert!(err.contains("next: move aside"), "{err}");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "the person's own file\n"
    );
    for skill in SHIPPED {
        let codex_md = h.skill_md(".agents/skills", skill.name);
        assert_eq!(fs::read_to_string(codex_md).unwrap(), skill.text);
        if skill.name != held {
            let claude_md = h.skill_md(".claude/skills", skill.name);
            assert_eq!(fs::read_to_string(claude_md).unwrap(), skill.text);
        }
    }

    // Moved aside, the next install writes it and succeeds.
    fs::remove_file(&file).unwrap();
    let data = h.json("person", &["skill", "--install"]);
    assert_eq!(
        data["tools"][0]["wrote"],
        serde_json::json!([held]),
        "{data}"
    );
}

/// Listing and printing run anywhere; the install reads the project's
/// configuration for each tool's program, so it needs a project, as the
/// quickstart says.
#[test]
fn the_install_needs_a_project_and_the_list_does_not() {
    let dir = scratch("install-outside");
    assert!(ris(&dir, Some("person"), &["skill"]).status.success());
    let out = ris(&dir, Some("person"), &["skill", "--install", "--check"]);
    assert!(!out.status.success());
    let quickstart = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/quickstart.md"
    ))
    .unwrap();
    let flat = quickstart.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("Unlike listing and printing, it runs in a project"));
}

#[test]
fn every_role_and_the_person_may_read_the_skills() {
    let dir = scratch("roles");
    ok(&dir, Some("person"), &["init", "--local"]);
    for (seat, role) in [
        ("lead1", "lead"),
        ("build1", "builder"),
        ("audit1", "auditor"),
        ("advise1", "advisor"),
    ] {
        ok(&dir, Some("person"), &["seat", "add", seat, "--role", role]);
    }
    let name = SHIPPED[0].name;
    for agent in ["person", "lead1", "build1", "audit1", "advise1"] {
        ok(&dir, Some(agent), &["skill"]);
        let text = ok(&dir, Some(agent), &["skill", name]);
        assert_eq!(text.trim_end(), SHIPPED[0].text.trim_end(), "{agent}");
    }
}
