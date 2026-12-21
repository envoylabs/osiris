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

/// The onboarding skill asks for the project's constraints, and where
/// the answer goes, before any step that reads the project's code:
/// the checks read its build files, and the next step reads the rest.
#[test]
fn onboarding_asks_for_constraints_before_reading_the_project() {
    let text = named("osiris-onboard").expect("the onboarding skill").text;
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
    let text = named("osiris-onboard").expect("the onboarding skill").text;
    let from = text.find("## Constraints").expect("the constraints step");
    let to = from + text[from..].find("\n5. ").expect("the step after it");
    let step = &text[from..to];
    assert!(step.contains("`.osiris/project-rules.md`"), "{step}");
    assert!(!step.contains(".osiris/OSIRIS.md"), "{step}");
    assert!(step.contains("Never write the rendered file"), "{step}");
}

/// `command` with each placeholder (`<base>`, `<main line>`) put as one
/// word.
fn plain(command: &str) -> String {
    command
        .split('<')
        .enumerate()
        .map(|(n, part)| match n {
            0 => part.to_owned(),
            _ => format!("x{}", part.split_once('>').expect("a placeholder closes").1),
        })
        .collect()
}

/// What the hook that holds a seat to its role says of `command` for a
/// seat of `role` in a project that adds nothing to the role's list.
fn verdict(role: crate::config::Role, command: &str) -> crate::hook::Verdict {
    let limits = crate::hook::Limits {
        role,
        allow: crate::adapter::claude::allowlist(
            role,
            &crate::config::ChecksConfig::default(),
            &[],
        ),
        protected: Vec::new(),
        closed: Vec::new(),
    };
    crate::hook::decide(
        &limits,
        &serde_json::json!({"tool_name": "Bash", "tool_input": {"command": plain(command)}}),
    )
}

/// Every `ris` and `git` command a skill names is allowed to each role
/// the skill is for, by the hook that holds a seat to its role.
#[test]
fn a_skill_names_only_commands_its_roles_may_run() {
    for skill in SHIPPED {
        assert!(!skill.roles.is_empty(), "{} is for no role", skill.name);
        let named: Vec<String> = commands_named(skill.text, "ris")
            .into_iter()
            .chain(commands_named(skill.text, "git"))
            .collect();
        for command in &named {
            for role in skill.roles {
                assert_eq!(
                    verdict(*role, command),
                    crate::hook::Verdict::Allowed,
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
    use crate::config::Role;
    use crate::hook::Verdict;
    assert_eq!(plain("git diff <base>...<tip>"), "git diff x...x");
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
    use crate::config::Role;
    for name in ["osiris-review", "osiris-simplify", "osiris-security"] {
        let skill = named(name).expect(name);
        for role in [Role::Lead, Role::Builder, Role::Auditor] {
            assert!(skill.roles.contains(&role), "{name}: {}", role.as_str());
        }
        assert!(
            !commands_named(skill.text, "git").is_empty(),
            "{name} reads no change set"
        );
    }
}

/// The skill on writing a decision, as shipped.
fn decide() -> &'static Skill {
    named(ris_core::standard::SKILL).expect("the skill the core's refusal names is shipped")
}

/// The checklist of the skill states each point a program checks in
/// the words the refusal gives, as an entry of a list.
#[test]
fn the_decide_skill_s_checklist_holds_every_point_ris_refuses_on() {
    let said = decide()
        .text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for point in ris_core::standard::Point::ALL {
        let entry = format!("- {} ", point.said());
        assert!(said.contains(&entry), "the checklist lacks: {entry}");
    }
}

/// The checklist states each point only a reader checks in the words
/// an auditor's failed reading gives the raiser, as an entry of a list.
#[test]
fn the_decide_skill_s_checklist_holds_every_point_an_auditor_reads_against() {
    let said = decide()
        .text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for point in ris_core::standard::ReaderPoint::ALL {
        let entry = format!("- {} ", point.said());
        assert!(said.contains(&entry), "the checklist lacks: {entry}");
    }
}

/// A decision as the skill writes an example: a fenced block of lines
/// that each begin with what they hold.
struct Example {
    question: String,
    options: Vec<String>,
    summary: Option<String>,
}

/// The lines of `block` that begin with `key`, without it.
fn held<'a>(block: &'a str, key: &'a str) -> impl Iterator<Item = String> + 'a {
    block
        .lines()
        .filter_map(move |line| line.strip_prefix(key))
        .map(str::to_owned)
}

/// The example decisions of `text`, in order: its fenced blocks that
/// open with a question.
fn examples(text: &str) -> Vec<Example> {
    text.split("```")
        .skip(1)
        .step_by(2)
        .filter(|block| block.trim_start().starts_with("question: "))
        .map(|block| Example {
            question: held(block, "question: ").next().expect("a question"),
            options: held(block, "option: ").collect(),
            summary: held(block, "summary: ").next(),
        })
        .collect()
}

/// What the core would refuse `example` for, raised by a seat.
fn wording_faults(example: &Example) -> Vec<ris_core::standard::Fault> {
    let options: Vec<&str> = example.options.iter().map(String::as_str).collect();
    ris_core::standard::wording(&example.question, &options)
}

/// Each of the skill's three decisions is shown twice. As first raised
/// it fails what `ris` checks; as rewritten it passes, its case too.
#[test]
fn the_decide_skill_s_examples_fail_as_first_raised_and_pass_as_rewritten() {
    let examples = examples(decide().text);
    assert_eq!(examples.len(), 6, "three decisions, each written twice");
    for pair in examples.chunks(2) {
        let (first, rewritten) = (&pair[0], &pair[1]);
        assert!(first.options.len() >= 2 && rewritten.options.len() >= 2);
        assert!(
            !wording_faults(first).is_empty(),
            "passes as first raised: {}",
            first.question
        );
        assert_eq!(wording_faults(rewritten), Vec::new());
        let summary = rewritten.summary.as_deref().expect("a rewritten case");
        let a_point_each = vec![1; rewritten.options.len()];
        assert_eq!(ris_core::standard::case(summary, &a_point_each), Vec::new());
    }
}
