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
    };
    assert_eq!(skill.description(), "what it is for");
    assert_eq!(skill.front("missing"), None);
    let bare = Skill {
        name: "y",
        text: "description: no front matter\n",
    };
    assert_eq!(bare.front("description"), None);
    assert_eq!(bare.description(), "");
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
