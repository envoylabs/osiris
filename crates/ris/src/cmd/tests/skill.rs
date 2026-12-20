//! `ris skill` on its own functions: the list and each text are what is
//! compiled in, an unknown name is refused, and the install writes each
//! skill for the agent tools found, against a project of the test's own
//! (`cmd::own`) and a home directory and a PATH the test makes, so the
//! machine's own home is never touched and no process runs.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use ris::project::{CliError, Project};
use ris::render::Output;
use ris::skills::SHIPPED;
use ris_core::ids::{Actor, AgentName};
use serde_json::{Value, json};

use super::{install_in, list, show};
use crate::cmd::own;
use crate::page_schema::validate_data;

/// The seat `rook`, a builder in the project [`Home`] makes.
fn rook() -> Actor {
    Actor::Agent(AgentName("rook".to_owned()))
}

/// A failure's words.
fn refused(result: Result<Output, CliError>) -> String {
    match result {
        Err(CliError::Other(why)) => why,
        Err(other) => panic!("expected a refusal in words, got {other:?}"),
        Ok(out) => panic!("expected a refusal, got {}", out.text),
    }
}

#[test]
fn the_list_names_every_skill_with_what_it_is_for() {
    let out = list();
    validate_data("skill", &out.json);
    let listed = out.json["skills"].as_array().expect("a list");
    assert_eq!(listed.len(), SHIPPED.len(), "{}", out.json);
    for (skill, entry) in SHIPPED.iter().zip(listed) {
        assert!(out.text.contains(skill.name), "{}", out.text);
        assert!(out.text.contains(skill.description()), "{}", out.text);
        assert_eq!(entry["name"], skill.name, "{}", out.json);
        assert_eq!(entry["description"], skill.description(), "{}", out.json);
    }
}

#[test]
fn a_skill_is_printed_as_its_file_holds_it() {
    for skill in SHIPPED {
        let out = show(skill.name).unwrap();
        validate_data("skill", &out.json);
        assert_eq!(out.text, skill.text.trim_end(), "{}", skill.name);
        assert_eq!(out.json["text"], skill.text, "{}", skill.name);
        assert_eq!(out.json["name"], skill.name, "{}", skill.name);
    }
}

#[test]
fn an_unknown_name_is_refused_with_the_names_there_are() {
    let said = refused(show("no-such-skill"));
    assert!(said.contains("no-such-skill"), "{said}");
    for skill in SHIPPED {
        assert!(said.contains(skill.name), "{said}");
    }
}

/// A project whose runner is `fake-agent`, with a builder seat `rook`, a
/// home directory and a directory for PATH holding only that program,
/// all made by the test, so that exactly one agent tool (Claude Code's
/// adapter, which runs the configured program) is found.
struct Home {
    project: Project,
    home: PathBuf,
    bin: PathBuf,
}

impl Home {
    fn new(name: &str) -> Self {
        let made = own::project(&format!("skill-{name}"));
        let (home, bin) = (made.root.join("home"), made.root.join("bin"));
        for d in [&home, &bin] {
            fs::create_dir_all(d).unwrap();
        }
        program(&bin, "fake-agent");
        fs::write(
            made.root.join(".osiris/config.toml"),
            "denylist = [\"example client\"]\n[runner]\nprogram = \"fake-agent\"\n\
             [agents.rook]\nrole = \"builder\"\n",
        )
        .unwrap();
        let project = Project::open(&made.root).unwrap();
        Self { project, home, bin }
    }

    /// `ris skill --install`, with `--check` where `check`, as `actor`.
    fn install(&self, actor: &Actor, check: bool) -> Result<Output, CliError> {
        let path = self.bin.to_str().expect("a path in UTF-8");
        install_in(&self.project, actor, check, &self.home, Some(path))
    }

    /// [`Home::install`], which succeeds: its output, its data held to
    /// the committed schema.
    fn installed(&self, actor: &Actor, check: bool) -> Output {
        let out = self
            .install(actor, check)
            .unwrap_or_else(|e| panic!("ris skill --install: {e}"));
        validate_data("skill", &out.json);
        out
    }

    fn skill_md(&self, folder: &str, name: &str) -> PathBuf {
        self.home.join(folder).join(name).join("SKILL.md")
    }
}

/// An executable file named `name` in `dir`, which is all the search of
/// PATH looks for; nothing runs it.
fn program(dir: &Path, name: &str) {
    let path = dir.join(name);
    fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn install_writes_each_skill_for_the_tools_found_and_only_those() {
    let h = Home::new("install");
    // A skill of the person's own, which the install leaves alone.
    let theirs = h.skill_md(".claude/skills", "their-own");
    fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    fs::write(&theirs, "theirs\n").unwrap();

    let out = h.installed(&Actor::Person, false).text;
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
    let again = h.installed(&Actor::Person, false);
    assert!(
        again
            .text
            .contains("claude: every skill in ~/.claude/skills is as shipped, nothing written"),
        "{}",
        again.text
    );
    assert_eq!(again.json["tools"][0]["wrote"], json!([]), "{}", again.json);
    assert_eq!(fs::read_to_string(&theirs).unwrap(), "theirs\n");
}

#[test]
fn check_finds_a_changed_skill_and_install_replaces_it() {
    let h = Home::new("check");
    h.installed(&Actor::Person, false);
    let name = SHIPPED[0].name;
    let path = h.skill_md(".claude/skills", name);
    fs::write(&path, "changed by hand\n").unwrap();
    fs::write(path.with_file_name("extra.md"), "beside it\n").unwrap();

    // A seat may check; it writes nothing.
    let checked = h.installed(&rook(), true);
    assert!(
        checked.text.contains(&format!("{name} not as shipped")),
        "{}",
        checked.text
    );
    assert!(
        checked.text.contains("next: `ris skill --install`"),
        "{}",
        checked.text
    );
    let data: &Value = &checked.json;
    assert_eq!(data["check"], true, "{data}");
    assert_eq!(data["tools"][0]["differs"], json!([name]), "{data}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "changed by hand\n");

    // A seat may not install.
    assert!(refused(h.install(&rook(), false)).contains("only the person"));

    // The person's install replaces the folder, what was beside it too.
    let data = h.installed(&Actor::Person, false).json;
    assert_eq!(data["tools"][0]["wrote"], json!([name]), "{data}");
    assert_eq!(fs::read_to_string(&path).unwrap(), SHIPPED[0].text);
    assert!(!path.with_file_name("extra.md").exists());
    let out = h.installed(&Actor::Person, true).text;
    assert!(!out.contains("next:"), "{out}");
}

/// A file where a skill's folder would be is the person's to move: the
/// install leaves it, writes every other skill for every tool found,
/// says what it did for each, and fails naming the file.
#[test]
fn a_file_at_a_skill_s_path_is_left_named_and_the_rest_installed() {
    let h = Home::new("file-at-path");
    // The OpenAI CLI's adapter is found too, so a second tool is written.
    program(&h.bin, "codex");
    let held = SHIPPED[0].name;
    let file = h.home.join(".claude/skills").join(held);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "the person's own file\n").unwrap();

    let check = h.installed(&Actor::Person, true).json;
    assert_eq!(check["tools"][0]["blocked"], json!([held]), "{check}");

    let err = refused(h.install(&Actor::Person, false));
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
    let data = h.installed(&Actor::Person, false).json;
    assert_eq!(data["tools"][0]["wrote"], json!([held]), "{data}");
}
