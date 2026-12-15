//! `ris seat add`: the person adds a seat; a name is never reused.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

mod common;
use common::Run;

fn ris(dir: &Path, agent: Option<&str>, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ris"));
    cmd.args(args)
        .current_dir(dir)
        .env("RIS_AGENT", "person")
        .env_remove("RIS_ROOT")
        .env("NO_COLOR", "1");
    if let Some(a) = agent {
        cmd.env("RIS_AGENT", a);
    }
    cmd.run()
}

fn ok(dir: &Path, agent: Option<&str>, args: &[&str]) -> String {
    let out = ris(dir, agent, args);
    assert!(
        out.status.success(),
        "ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn the_person_adds_seats_and_a_name_in_the_log_is_never_reused() {
    let dir = std::env::temp_dir().join(format!("ris-seat-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    ok(&dir, None, &["init"]);
    let config = dir.join(".osiris/config.toml");

    let out = ok(&dir, None, &["seat", "add", "rook", "--role", "builder"]);
    assert!(out.contains("seat rook added"), "{out}");
    let text = fs::read_to_string(&config).unwrap();
    assert!(text.contains("# osiris configuration"), "comments kept");
    assert!(
        text.contains("[agents.rook]\nrole = \"builder\"\nrunner = \"claude\"\n"),
        "{text}"
    );

    // Only the person adds seats, and only once per name.
    assert!(
        !ris(
            &dir,
            Some("heron"),
            &["seat", "add", "kite", "--role", "lead"]
        )
        .status
        .success()
    );
    assert!(
        !ris(&dir, None, &["seat", "add", "rook", "--role", "lead"])
            .status
            .success()
    );
    assert!(
        !ris(&dir, None, &["seat", "add", "kite", "--role", "boss"])
            .status
            .success()
    );

    // The new seat works at once.
    fs::write(
        &config,
        fs::read_to_string(&config).unwrap().replace(
            "denylist = []",
            "confirm_empty_denylist = true\ndenylist = []",
        ),
    )
    .unwrap();
    ok(&dir, None, &["phase", "open", "seats"]);
    ok(&dir, None, &["item", "add", "a task"]);
    ok(&dir, Some("rook"), &["claim", "I-1"]);

    // Remove rook from the config: the log still has it, so the name
    // cannot be given to a new seat.
    let without = fs::read_to_string(&config).unwrap().replace(
        "[agents.rook]\nrole = \"builder\"\nrunner = \"claude\"\n",
        "",
    );
    fs::write(&config, without).unwrap();
    let r = ris(&dir, None, &["seat", "add", "rook", "--role", "auditor"]);
    assert!(!r.status.success());
    assert!(
        String::from_utf8_lossy(&r.stderr).contains("never given to another seat"),
        "{}",
        String::from_utf8_lossy(&r.stderr)
    );
}

/// A seat's binding names its runner and model without the file being
/// edited by hand: `ris seat add` writes them, `ris seat set` changes
/// one seat's, and `ris seat name-runners` writes the runner a binding
/// with none is read as. Each leaves the rest of the file as it was, and
/// each is the person's.
#[test]
fn the_person_binds_a_seat_to_its_runner_and_model() {
    let dir = std::env::temp_dir().join(format!("ris-seat-bind-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = fs::canonicalize(&dir).unwrap();
    ok(&dir, None, &["init"]);
    let config = dir.join(".osiris/config.toml");
    let read = || fs::read_to_string(&config).unwrap();
    let refused = |agent: Option<&str>, args: &[&str]| {
        let out = ris(&dir, agent, args);
        assert!(!out.status.success(), "ris {}", args.join(" "));
        String::from_utf8_lossy(&out.stderr).into_owned()
    };

    // Added on another tool with a model and a reasoning level: each
    // written.
    let out = ok(
        &dir,
        None,
        &[
            "seat",
            "add",
            "finch",
            "--role",
            "builder",
            "--runner",
            "codex",
            "--model",
            "gpt-5.5",
            "--reasoning",
            "xhigh",
        ],
    );
    assert!(
        out.contains(
            "seat finch added, on codex with the person's setup, reasoning xhigh, model gpt-5.5"
        ),
        "{out}"
    );
    assert!(
        read().ends_with(
            "[agents.finch]\nrole = \"builder\"\nrunner = \"codex\"\nmodel = \"gpt-5.5\"\n\
             reasoning = \"xhigh\"\n"
        ),
        "{}",
        read()
    );
    // A level Claude Code does not take is refused for a seat on it,
    // naming those it takes, and nothing is written.
    let was = read();
    let said = refused(
        None,
        &[
            "seat",
            "add",
            "owl",
            "--role",
            "builder",
            "--reasoning",
            "ultra",
        ],
    );
    assert!(
        said.contains("it takes low, medium, high, xhigh, max"),
        "{said}"
    );
    assert_eq!(read(), was);
    // A runner no adapter has is refused, naming those there are.
    let said = refused(
        None,
        &[
            "seat", "add", "kite", "--role", "builder", "--runner", "cursor",
        ],
    );
    assert!(
        said.contains(
            "no runner adapter is named `cursor`; the runner adapters are: claude, codex"
        ),
        "{said}"
    );

    // A seat added before runner lines were written, by hand: nothing
    // refuses it, and name-runners gives it the line.
    let before = read();
    fs::write(
        &config,
        format!("{before}\n# added by hand\n[agents.kite]\nrole = \"auditor\"\n"),
    )
    .unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&ok(&dir, None, &["--json", "status"])).unwrap();
    let kite = json["data"]["seats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["seat"] == "kite")
        .unwrap()
        .clone();
    assert_eq!(kite["runner"], "claude");
    let was = read();
    let out = ok(&dir, None, &["seat", "name-runners"]);
    assert!(
        out.contains("runner = \"claude\" written for kite"),
        "{out}"
    );
    assert_eq!(
        read(),
        was.replace(
            "[agents.kite]\nrole = \"auditor\"\n",
            "[agents.kite]\nrole = \"auditor\"\nrunner = \"claude\"\n"
        )
    );
    let out = ok(&dir, None, &["seat", "name-runners"]);
    assert!(out.contains("nothing changed"), "{out}");

    // Set: one seat's lines change, and nothing else.
    let was = read();
    let out = ok(
        &dir,
        None,
        &[
            "seat",
            "set",
            "finch",
            "--runner",
            "claude",
            "--default-model",
        ],
    );
    assert!(
        out.contains(
            "seat finch is on claude with the person's setup, reasoning xhigh, \
             on the tool's default model"
        ),
        "{out}"
    );
    assert_eq!(
        read(),
        was.replace(
            "runner = \"codex\"\nmodel = \"gpt-5.5\"\n",
            "runner = \"claude\"\n"
        )
    );
    let was = read();
    let out = ok(&dir, None, &["seat", "set", "finch", "--reasoning", "high"]);
    assert!(out.contains("reasoning high"), "{out}");
    assert_eq!(
        read(),
        was.replace("reasoning = \"xhigh\"\n", "reasoning = \"high\"\n")
    );
    // Whether it loads the person's setup: written as a boolean, said in
    // the reply, and in ris status --json.
    let was = read();
    let out = ok(
        &dir,
        None,
        &["seat", "set", "finch", "--person-setup", "false"],
    );
    assert!(
        out.contains("on claude without the person's setup"),
        "{out}"
    );
    assert_eq!(
        read(),
        was.replace(
            "reasoning = \"high\"\n",
            "reasoning = \"high\"\nperson_setup = false\n"
        )
    );
    let json: serde_json::Value =
        serde_json::from_str(&ok(&dir, None, &["--json", "status"])).unwrap();
    let setup_of = |name: &str| {
        json["data"]["seats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["seat"] == name)
            .unwrap()["person_setup"]
            .clone()
    };
    assert_eq!(setup_of("finch"), false);
    assert_eq!(setup_of("kite"), true, "loaded where nothing says");
    let was = read();
    refused(None, &["seat", "set", "finch"]);
    refused(None, &["seat", "set", "nobody", "--runner", "codex"]);
    refused(None, &["seat", "set", "finch", "--runner", "cursor"]);
    refused(None, &["seat", "set", "finch", "--reasoning", "ultra"]);
    assert_eq!(read(), was, "a refused set writes nothing");

    // Only the person binds seats.
    let was = read();
    for args in [
        &["seat", "add", "owl", "--role", "builder"][..],
        &["seat", "set", "finch", "--runner", "codex"],
        &["seat", "name-runners"],
    ] {
        let said = refused(Some("heron"), args);
        assert!(said.contains("the person's"), "{said}");
    }
    assert_eq!(read(), was);
}

/// What a seat may read and write with is listed for it alone with `ris
/// seat set`, and for every seat with `ris seat allow`, each changing its
/// key alone in a file that holds comments. A seat added on a tool that
/// reads by shell command is told what it needs until it has it; a write
/// entry on a seat that never writes is refused; and only the person
/// changes the lists.
#[test]
fn the_person_lists_what_seats_may_read_and_write_with() {
    let dir = std::env::temp_dir().join(format!("ris-seat-lists-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = fs::canonicalize(&dir).unwrap();
    ok(&dir, None, &["init"]);
    let config = dir.join(".osiris/config.toml");
    let read = || fs::read_to_string(&config).unwrap();
    let refused = |agent: Option<&str>, args: &[&str]| {
        let out = ris(&dir, agent, args);
        assert!(!out.status.success(), "ris {}", args.join(" "));
        String::from_utf8_lossy(&out.stderr).into_owned()
    };

    let out = ok(
        &dir,
        None,
        &[
            "seat", "add", "finch", "--role", "builder", "--runner", "codex",
        ],
    );
    let needs = "seat finch is on codex, which reads files with shell commands";
    assert!(out.contains(needs), "{out}");
    assert!(
        out.contains("`ris seat set finch --add-read 'Bash(cat *)'"),
        "{out}"
    );

    // Its own lists: each key alone, after its last key.
    let was = read();
    let out = ok(
        &dir,
        None,
        &[
            "seat",
            "set",
            "finch",
            "--add-read",
            "Bash(cat *)",
            "--add-read",
            "Bash(ls *)",
            "--add-write",
            "Bash(just *)",
        ],
    );
    assert!(
        out.contains("finch alone may read with: Bash(cat *), Bash(ls *)"),
        "{out}"
    );
    assert!(!out.contains(needs), "it has a command to read with: {out}");
    assert_eq!(
        read(),
        was.replace(
            "runner = \"codex\"\n",
            "runner = \"codex\"\nallow_read = [\"Bash(cat *)\", \"Bash(ls *)\"]\n\
             allow_write = [\"Bash(just *)\"]\n"
        )
    );
    let was = read();
    ok(
        &dir,
        None,
        &["seat", "set", "finch", "--remove-write", "Bash(just *)"],
    );
    assert_eq!(
        read(),
        was.replace("allow_write = [\"Bash(just *)\"]\n", "")
    );

    // An auditor never writes: refused, and nothing is written.
    let was = read();
    let said = refused(None, &["seat", "set", "wren", "--add-write", "Bash(rm *)"]);
    assert!(
        said.contains("seat wren is an auditor, which never writes"),
        "{said}"
    );
    assert_eq!(read(), was);

    // Every seat's: the file has no [runner.allow] (the template's is a
    // comment), so the table is added at its end and nothing else moves.
    let was = read();
    let out = ok(&dir, None, &["seat", "allow", "--add-read", "Bash(rg *)"]);
    assert!(
        out.contains("every seat may read with: Bash(rg *)"),
        "{out}"
    );
    assert_eq!(
        read(),
        format!(
            "{}\n\n[runner.allow]\nread = [\"Bash(rg *)\"]\n",
            was.trim_end()
        )
    );
    let was = read();
    ok(
        &dir,
        None,
        &["seat", "allow", "--add-write", "Bash(make *)"],
    );
    assert_eq!(
        read(),
        was.replace(
            "read = [\"Bash(rg *)\"]\n",
            "read = [\"Bash(rg *)\"]\nwrite = [\"Bash(make *)\"]\n"
        )
    );

    let was = read();
    for args in [
        &["seat", "allow", "--add-read", "Bash(curl *)"][..],
        &["seat", "set", "finch", "--add-read", "Bash(curl *)"],
    ] {
        let said = refused(Some("heron"), args);
        assert!(said.contains("the person's"), "{said}");
    }
    assert_eq!(read(), was);
}

/// Each of `ris seat add`, `set` and `allow` records that the person
/// changed the configuration, which the person's steps count, and one
/// that leaves the file as it was records nothing.
#[test]
fn a_change_to_the_configuration_is_recorded_and_no_change_is_not() {
    let dir = std::env::temp_dir().join(format!("ris-seat-changed-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dir = fs::canonicalize(&dir).unwrap();
    ok(&dir, None, &["init"]);
    let changes = || -> Vec<String> {
        ok(&dir, None, &["log"])
            .lines()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
            .filter(|e| e["structure"]["event"] == "config_changed")
            .map(|e| e["structure"]["command"].as_str().unwrap().to_owned())
            .collect()
    };
    let config = dir.join(".osiris/config.toml");
    let read = || fs::read_to_string(&config).unwrap();

    ok(&dir, None, &["seat", "add", "rook", "--role", "builder"]);
    ok(
        &dir,
        None,
        &["seat", "set", "rook", "--model", "some-model"],
    );
    ok(&dir, None, &["seat", "allow", "--add-read", "Bash(cat *)"]);
    assert_eq!(changes(), ["seat_add", "seat_set", "seat_allow"]);

    // The same again changes nothing in the file, and records nothing.
    let was = read();
    ok(
        &dir,
        None,
        &["seat", "set", "rook", "--model", "some-model"],
    );
    ok(&dir, None, &["seat", "allow", "--add-read", "Bash(cat *)"]);
    assert_eq!(read(), was);
    assert_eq!(changes().len(), 3);
}
