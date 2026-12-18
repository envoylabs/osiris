use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::*;

/// The folders under `skills/` that hold a `SKILL.md`, read from the
/// repository this build was made from.
fn folders() -> BTreeSet<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills");
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.join("SKILL.md").is_file())
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn every_skill_folder_is_compiled_in_and_nothing_else() {
    let compiled: BTreeSet<String> = SHIPPED.iter().map(|s| s.name.to_owned()).collect();
    assert_eq!(compiled, folders());
}

#[test]
fn each_skill_s_text_is_its_file_s() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills");
    for skill in SHIPPED {
        let on_disk = fs::read_to_string(dir.join(skill.name).join("SKILL.md")).unwrap();
        assert_eq!(skill.text, on_disk, "{}", skill.name);
    }
}

#[test]
fn each_skill_names_itself_and_says_what_it_is_for() {
    for skill in SHIPPED {
        assert_eq!(skill.front("name"), Some(skill.name), "{}", skill.name);
        assert!(!skill.description().is_empty(), "{}", skill.name);
    }
}

#[test]
fn front_matter_is_read_only_between_its_markers() {
    let skill = Skill {
        name: "x",
        text: "---\nname: x\ndescription:  what it is for \n---\ndescription: body\n",
        roles: &[],
    };
    assert_eq!(skill.description(), "what it is for");
    assert_eq!(skill.front("missing"), None);
    let bare = Skill {
        name: "y",
        text: "description: no front matter\n",
        roles: &[],
    };
    assert_eq!(bare.front("description"), None);
    assert_eq!(bare.description(), "");
}

#[test]
fn a_skill_stands_missing_differing_or_current() {
    let skill = &SHIPPED[0];
    let as_shipped = OnDisk {
        skill_md: Some(skill.text.to_owned()),
        others: false,
        not_a_folder: false,
    };
    assert_eq!(standing(skill, None), Standing::Missing);
    assert_eq!(standing(skill, Some(&as_shipped)), Standing::Current);
    let edited = OnDisk {
        skill_md: Some("edited".into()),
        ..as_shipped.clone()
    };
    assert_eq!(standing(skill, Some(&edited)), Standing::Differs);
    let beside = OnDisk {
        others: true,
        ..as_shipped.clone()
    };
    assert_eq!(standing(skill, Some(&beside)), Standing::Differs);
    assert_eq!(standing(skill, Some(&OnDisk::default())), Standing::Differs);
    let file = OnDisk {
        not_a_folder: true,
        ..OnDisk::default()
    };
    assert_eq!(standing(skill, Some(&file)), Standing::NotAFolder);
}

fn tool(found: bool, missing: &[&'static str], differs: &[&'static str]) -> ToolSkills {
    ToolSkills {
        tool: "claude",
        program: "claude".into(),
        found,
        folder: ".claude/skills",
        missing: missing.to_vec(),
        differs: differs.to_vec(),
        blocked: Vec::new(),
    }
}

#[test]
fn the_commands_a_text_names_are_its_spans_and_its_fenced_lines() {
    let text = "Run `git diff\nHEAD` or `ris show I-1`, never `git`.\n\n\
                ```\ngit log --oneline <base>..<tip>   # its commits\n  ris map --list\ncargo test\n```\n\
                Then `ris done`.\n";
    assert_eq!(
        commands_named(text, "git"),
        ["git log --oneline <base>..<tip>", "git diff HEAD"]
    );
    assert_eq!(
        commands_named(text, "ris"),
        ["ris map --list", "ris show I-1", "ris done"]
    );
    assert!(commands_named(text, "cargo").contains(&"cargo test".to_owned()));
    assert!(commands_named("no command here", "git").is_empty());
}

/// A skill names no tool of one agent tool, so that a seat on any tool
/// can follow it: Claude Code's own, as its adapter lists them.
#[test]
fn no_shipped_skill_names_a_tool_of_one_agent_tool() {
    let tools = crate::adapter::claude::tool_names();
    for tool in ["Read", "Grep", "Glob", "Edit", "Write"] {
        assert!(tools.contains(&tool), "{tools:?}");
    }
    assert!(tools.iter().all(|t| !t.starts_with("Bash")), "{tools:?}");
    for skill in SHIPPED {
        assert_eq!(
            tools_named(skill.text, &tools),
            Vec::<&str>::new(),
            "{}",
            skill.name
        );
    }
}

#[test]
fn a_tool_is_named_as_a_span_or_before_the_word_tool() {
    let tools = ["Read", "Grep", "Write"];
    assert_eq!(
        tools_named("Open it with `Read`, or use the Grep\ntool.", &tools),
        ["Read", "Grep"]
    );
    assert!(tools_named("Read the diff. Write the report with `ris send`.", &tools).is_empty());
}

/// The auditor's rules name the three reviews osiris ships, and say
/// where a finding goes and what it never holds.
#[test]
fn the_auditor_s_rules_name_the_three_reviews() {
    let rules = crate::project::RULES;
    let from = rules.find("## An auditor's seat").expect("the section");
    let len = rules[from + 3..].find("\n## ").expect("a next section");
    let said = rules[from..from + 3 + len]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for part in [
        "`ris skill osiris-review`",
        "`ris skill osiris-simplify`",
        "`ris skill osiris-security`",
        "where the fault is older than the item",
        "without the secret",
    ] {
        assert!(
            said.contains(part),
            "the auditor's rules do not say: {part}"
        );
    }
    for name in ["osiris-review", "osiris-simplify", "osiris-security"] {
        assert!(named(name).is_some(), "{name}");
    }
}

/// The rules tell a writing seat that it may run the simplify pass over
/// its own change before `ris done`, and name the skill.
#[test]
fn the_rules_name_the_simplify_pass_for_a_writing_seat() {
    let said = crate::project::RULES
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for part in [
        "A writing seat may run the simplify pass over its own change before `ris done`",
        "`ris skill osiris-simplify`",
        "`ris skill osiris-review`",
    ] {
        assert!(said.contains(part), "the rules do not say: {part}");
    }
    for name in ["osiris-simplify", "osiris-review"] {
        assert!(named(name).is_some(), "{name}");
    }
}

#[test]
fn up_names_only_tools_found_that_are_behind() {
    assert_eq!(behind_line(&[tool(true, &[], &[])]), None);
    assert_eq!(behind_line(&[tool(false, &["a"], &[])]), None);
    let line = behind_line(&[tool(true, &["a"], &["b"])]).expect("a line");
    assert_eq!(
        line,
        "skills osiris ships are missing or differ for claude (.claude/skills: a missing; b not as shipped)\n  \
         next: `ris skill --install` writes them"
    );
    assert_eq!(tool(true, &["a"], &["b"]).behind(), vec!["a", "b"]);
}

/// A name held by something that is not a folder is never written, and
/// still keeps the tool from being current, so it is said.
#[test]
fn a_name_held_by_a_file_is_said_and_never_written() {
    let held = ToolSkills {
        blocked: vec!["c"],
        ..tool(true, &["a"], &[])
    };
    assert!(!held.current());
    assert_eq!(held.behind(), vec!["a"]);
    assert_eq!(
        standing_said(&held),
        "a missing; c held by something that is not a folder"
    );
}

#[test]
fn a_name_is_found_and_an_unknown_one_is_not() {
    assert_eq!(
        named("osiris-onboard").map(|s| s.name),
        Some("osiris-onboard")
    );
    assert!(named("no-such-skill").is_none());
    assert_eq!(names(), SHIPPED.iter().map(|s| s.name).collect::<Vec<_>>());
}
