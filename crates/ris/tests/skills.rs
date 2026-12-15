//! The skills osiris ships, as `ris skill` gives them: every `ris
//! <command>` a skill names is a real command, so the skills cannot
//! drift from the CLI unnoticed; the list and each text are what is
//! compiled in; an unknown name is refused; and every role may read
//! them. A skill folder that is not compiled in fails the unit test
//! beside `crates/ris/src/skills.rs`, so every skill is read here.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ris::skills::SHIPPED;
use serde_json::Value;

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
    cmd.output().unwrap()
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
        let text = skill.text;
        for (i, _) in text.match_indices("`ris ") {
            let rest = &text[i + 5..];
            let word: String = rest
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
