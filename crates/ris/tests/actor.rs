//! Who is acting: `RIS_AGENT=person`, or a configured seat. Unset is
//! refused, never taken to mean the person, so an agent that loses its
//! seat variable cannot act with the person's powers.

use std::fs;
use std::path::Path;
use std::process::Output;

use crate::common;
use common::{Run, ris, ris_command};

/// `ris <args>` in `dir` with no seat set.
fn unset(dir: &Path, args: &[&str]) -> Output {
    ris_command(dir, None).args(args).run()
}

#[test]
fn an_unset_ris_agent_is_refused_and_person_is_reserved() {
    let dir = std::env::temp_dir().join(format!("ris-actor-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // Init needs no actor: there is no project to act on yet.
    assert!(unset(&dir, &["init"]).status.success());
    let config = dir.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config)
            .unwrap()
            .replace(
                "denylist = []",
                "denylist = [\"example client\"]\ndocs_item = false",
            )
            .replace("phase_branches = true", "phase_branches = false"),
    )
    .unwrap();

    // Unset: refused, for reading as for writing, naming both ways out.
    for args in [
        &["phase", "open", "x"][..],
        &["ready"],
        &["decide", "D-1", "--choose", "0", "--rationale", "r"],
    ] {
        let r = unset(&dir, args);
        assert_eq!(r.status.code(), Some(2), "ris {}", args.join(" "));
        let err = String::from_utf8_lossy(&r.stderr);
        assert!(err.contains("RIS_AGENT is not set"), "{err}");
        assert!(err.contains("RIS_AGENT=person"), "{err}");
        assert!(err.contains("heron"), "the seats are named: {err}");
    }
    // An empty value is unset.
    assert_eq!(ris(&dir, " ", &["ready"]).status.code(), Some(2));
    // In JSON, the refusal has its own kind.
    let r = unset(&dir, &["--json", "ready"]);
    let v: serde_json::Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(v["error"]["kind"], "no_actor");
    assert!(r.stderr.is_empty());

    // The person, said explicitly; a seat; anything else is refused.
    assert!(
        ris(&dir, "person", &["phase", "open", "x"])
            .status
            .success()
    );
    assert!(ris(&dir, "heron", &["ready"]).status.success());
    assert_eq!(ris(&dir, "nobody", &["ready"]).status.code(), Some(1));

    // No seat may be called person, by command or by hand.
    let r = ris(
        &dir,
        "person",
        &["seat", "add", "person", "--role", "builder"],
    );
    assert!(!r.status.success());
    assert!(String::from_utf8_lossy(&r.stderr).contains("cannot be a seat"));
    let text = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        format!("{text}\n[agents.person]\nrole = \"lead\"\n"),
    )
    .unwrap();
    let r = ris(&dir, "person", &["ready"]);
    assert!(!r.status.success());
    assert!(String::from_utf8_lossy(&r.stderr).contains("cannot be a seat"));
}
