//! `ris status`: each seat's worktree, branch, claim, divergence from the
//! phase branch and uncommitted changes, from git and the log. What git
//! is read to say is shown here, once, on a repository with a seat's
//! worktree in it; how a seat's line says it is the function's
//! (`status::tests::a_seat_s_status_line_says_where_it_works_and_what_it_holds`).

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::common;
use common::{Run, ris};

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
        .args(args)
        .current_dir(dir)
        .run();
    assert!(out.status.success(), "git {}", args.join(" "));
}

fn ok(dir: &Path, agent: &str, args: &[&str]) -> String {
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
fn status_shows_where_each_seat_is() {
    let base = std::env::temp_dir().join(format!("ris-status-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let main = base.join("proj");
    fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q", "-b", "main"]);
    fs::write(main.join("README"), "base\n").unwrap();
    git(&main, &["add", "-A"]);
    git(&main, &["commit", "-q", "-m", "base"]);
    ok(&main, "person", &["init", "--local"]);
    let config = main.join(".osiris/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config).unwrap().replace(
            "denylist = []",
            "denylist = [\"example client\"]\ndocs_item = false",
        ),
    )
    .unwrap();
    ok(
        &main,
        "person",
        &["seat", "add", "rook", "--role", "builder"],
    );
    ok(
        &main,
        "person",
        &["seat", "add", "kite", "--role", "builder"],
    );
    ok(&main, "person", &["phase", "open", "status"]);
    ok(&main, "person", &["item", "add", "a task"]);
    ok(&main, "person", &["worktree", "rook"]);
    let rook = base.join("proj-rook");
    ok(&rook, "rook", &["claim", "I-1"]);
    fs::write(rook.join("a.txt"), "a\n").unwrap();
    git(&rook, &["add", "-A"]);
    git(&rook, &["commit", "-q", "-m", "wip"]);
    fs::write(rook.join("b.txt"), "b\n").unwrap();

    let out = ok(&main, "person", &["--json", "status"]);
    assert!(
        !out.contains(base.to_str().unwrap()),
        "no absolute path: {out}"
    );
    let v = serde_json::from_str::<serde_json::Value>(&out).unwrap()["data"].clone();
    let seat = |name: &str| {
        v["seats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["seat"] == name)
            .unwrap()
            .clone()
    };
    let r = seat("rook");
    assert_eq!(r["worktree"], "../proj-rook", "{r}");
    assert_eq!(r["branch"], "rook");
    assert_eq!(r["claim"], "I-1");
    assert_eq!(
        (r["ahead"].clone(), r["behind"].clone()),
        (1.into(), 0.into())
    );
    assert_eq!(r["uncommitted"], 1);

    let k = seat("kite");
    assert!(k["worktree"].is_null() && k["claim"].is_null(), "{k}");
    // Without a worktree of its own, a seat is shown in the main
    // checkout, which stays on the main line (D-43).
    for name in ["heron", "wren"] {
        let s = seat(name);
        assert_eq!(s["worktree"], "main checkout", "{s}");
        assert_eq!(s["branch"], "main", "{s}");
    }
}
