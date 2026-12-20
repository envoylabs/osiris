//! The person's ris is the last build that passed every check (D-48):
//! a merge only records the commit; the person's next command builds it
//! in a checkout outside the repository and installs it, so a seat's
//! work in progress is never installed and the install never goes stale.
//! A failed build leaves the last good program in place.

use crate::common;
use common::{Run, ris};

use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=ris", "-c", "user.email=ris@localhost"])
        .args(args)
        .current_dir(dir)
        .run();
    assert!(out.status.success(), "git {}", args.join(" "));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn ok(dir: &Path, agent: &str, args: &[&str]) -> Output {
    let out = ris(dir, agent, args);
    assert!(
        out.status.success(),
        "ris {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn commit(dir: &Path, file: &str, item: &str) -> String {
    fs::write(dir.join(file), format!("{file}\n")).unwrap();
    git(dir, &["add", "-A"]);
    git(
        dir,
        &[
            "commit",
            "-q",
            "-m",
            &format!("feat: {file}"),
            "-m",
            &format!("Item: {item}\nAgent: heron"),
        ],
    );
    git(dir, &["rev-parse", "HEAD"])
}

/// A project at width one whose "build" writes the commit it was built
/// from, and fails when a file named `broken` is in the tree.
fn setup() -> (PathBuf, PathBuf) {
    setup_building("git rev-parse HEAD > out/ris")
}

/// The same project, whose build makes `out/ris` with `make`, a shell
/// command.
fn setup_building(make: &str) -> (PathBuf, PathBuf) {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("ris-install-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let dir = base.join("proj");
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join("README"), "base\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    ok(&dir, "person", &["init", "--local"]);
    fs::write(
        dir.join(".osiris/checks.toml"),
        "[checks.ok]\ncommand = \"true\"\n",
    )
    .unwrap();
    // Paths outside the repository, assembled at runtime: absolute
    // paths are never written into the tree.
    let to = base.join("bin").join("ris");
    let build = base.join("build");
    fs::write(
        dir.join(".osiris/config.toml"),
        format!(
            "denylist = [\"example client\"]\ndocs_item = false\n\
             [install]\n\
             build = {command:?}\n\
             artifact = \"out/ris\"\n\
             to = {to:?}\n\
             dir = {build:?}\n\
             [agents.heron]\nrole = \"lead\"\n",
            command = format!("test ! -e broken && mkdir -p out && {make}"),
            to = to.to_string_lossy(),
            build = build.to_string_lossy(),
        ),
    )
    .unwrap();
    ok(
        &dir,
        "person",
        &["phase", "open", "install the last good build"],
    );
    git(&dir, &["switch", "-q", "phase/P-1"]);
    ok(&dir, "person", &["item", "add", "first", "--check", "ok"]);
    ok(&dir, "person", &["item", "add", "second", "--check", "ok"]);
    (dir, base)
}

fn installed(base: &Path) -> Option<String> {
    fs::read_to_string(base.join("bin").join("ris"))
        .ok()
        .map(|s| s.trim().to_owned())
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// A close is made by the last merged build, and by the installed
/// program itself. When the close is the person's first command after
/// a merge, the program running is older than the build that command
/// installs: the close is refused with nothing touched. Once the build
/// is current, a close by any other program than the installed one is
/// still refused, and the installed one's goes through.
#[test]
fn a_close_is_made_only_by_the_installed_build_of_the_last_merge() {
    // The build here is the program under test itself, so that the
    // installed program can run the close.
    let (dir, base) = setup_building("cp \"$RIS_UNDER_TEST\" out/ris");
    let installed_ris = base.join("bin").join("ris");
    let installed_commit = || {
        fs::read_to_string(base.join("build").join("installed"))
            .ok()
            .map(|s| s.trim().to_owned())
    };
    let close = |program: &Path| {
        common::program_command(program, &dir, Some("person"))
            .args(["phase", "close", "--unreviewed", "--skip-reviews"])
            .env("RIS_UNDER_TEST", common::RIS)
            .run()
    };
    ok(&dir, "heron", &["claim", "I-1"]);
    let first = commit(&dir, "first.txt", "I-1");
    common::lands(&dir, "heron", &["done", "I-1"]);
    let main_before = git(&dir, &["rev-parse", "main"]);
    let untouched = |what: &str| {
        assert_eq!(git(&dir, &["rev-parse", "main"]), main_before, "{what}");
        assert_eq!(git(&dir, &["rev-parse", "phase/P-1"]), first, "{what}");
        let report = ok(&dir, "person", &["report"]);
        assert!(
            String::from_utf8_lossy(&report.stdout).contains("P-1 open"),
            "the phase stays open: {what}"
        );
    };

    let out = close(Path::new(common::RIS));
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(err.contains("installed ris from"), "{err}");
    assert!(
        err.contains("refused: this ris was older than the last merge"),
        "{err}"
    );
    assert!(err.contains("next: run `ris phase close` again"), "{err}");
    // The build is installed, and nothing else moved.
    assert_eq!(installed_commit().as_deref(), Some(first.as_str()));
    assert!(installed_ris.exists());
    untouched("after the close that installed the build");

    // Again, with the build current, by a program that is not the
    // installed one: refused, though nothing is left to install.
    let out = close(Path::new(common::RIS));
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(!err.contains("installed ris from"), "{err}");
    assert!(
        err.contains("refused: this ris is not the installed one"),
        "{err}"
    );
    untouched("after a close by another program");

    // By the installed program: the close goes through.
    let out = close(&installed_ris);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        !stderr(&out).contains("installed ris from"),
        "{}",
        stderr(&out)
    );
    assert_ne!(git(&dir, &["rev-parse", "main"]), main_before);
    let _ = fs::remove_dir_all(&base);
}

/// The work of `ris done` on `item` made to stand as its worker running,
/// for as long as the returned file is open: its `out` file locked
/// exclusively, as a worker's own descriptor holds it. The lock is held
/// by this process and probed by the person's `ris`, another one.
fn worker_running(dir: &Path, item: &str) -> fs::File {
    let work = dir.join(".osiris/work").join(format!("{item}.done"));
    fs::create_dir_all(&work).unwrap();
    let out = fs::File::create(work.join("out")).unwrap();
    out.lock().unwrap();
    out
}

/// While a seat's checks or merge run apart from its command, the
/// person's commands leave the installed program as it is, since that
/// work runs in it, and say so, naming the items; the first command
/// once the work has ended installs the build. A close is refused while
/// the build waits. `ris install`, asked for by name, installs whether
/// or not work runs, and says what runs.
#[test]
fn the_persons_ris_waits_for_running_work_before_installing() {
    let (dir, base) = setup();
    ok(&dir, "heron", &["claim", "I-1"]);
    let first = commit(&dir, "first.txt", "I-1");
    common::lands(&dir, "heron", &["done", "I-1"]);

    let running = worker_running(&dir, "I-7");
    let out = ok(&dir, "person", &["inbox"]);
    assert!(
        stderr(&out).contains("waits for the checks or merge running for I-7"),
        "{}",
        stderr(&out)
    );
    assert_eq!(
        installed(&base),
        None,
        "nothing installed under running work"
    );
    let close = ris(&dir, "person", &["phase", "close"]);
    assert!(!close.status.success());
    assert!(
        stderr(&close).contains("waits for the work running"),
        "{}",
        stderr(&close)
    );

    // Asked for by name, the install is made, and says what runs.
    let out = ok(&dir, "person", &["install"]);
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("running for I-7 go on"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(installed(&base).as_deref(), Some(first.as_str()));

    // A later merge's build waits in the same way, until the work ends.
    ok(&dir, "heron", &["claim", "I-2"]);
    let second = commit(&dir, "second.txt", "I-2");
    common::lands(&dir, "heron", &["done", "I-2"]);
    ok(&dir, "person", &["report"]);
    assert_eq!(installed(&base).as_deref(), Some(first.as_str()));
    fs::write(dir.join(".osiris/work/I-7.done/exit"), "0").unwrap();
    drop(running);
    let out = ok(&dir, "person", &["report"]);
    assert!(
        stderr(&out).contains("installed ris from") && stderr(&out).contains("I-2"),
        "{}",
        stderr(&out)
    );
    assert_eq!(installed(&base).as_deref(), Some(second.as_str()));

    // With nothing running, `ris install` says nothing of running work.
    let out = ok(&dir, "person", &["install"]);
    assert!(
        !String::from_utf8_lossy(&out.stdout).contains("go on"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let _ = fs::remove_dir_all(&base);
}

/// Work that starts while the catch-up builds holds the rename back as
/// work running before the build does: the build here waits for a file
/// the test writes only once it holds a worker's lock, so the work
/// starts after the catch-up's first look and before its rename. The
/// command renames nothing and says the build waits; once the work's
/// exit is recorded the next command installs it.
#[test]
fn work_started_during_the_build_holds_the_install_back() {
    // Outside the repository, assembled at runtime: `started` says the
    // build has begun, `go` lets it finish. The build's own wait is
    // bounded by the tests' deadline, so a test that fails first leaves
    // no build polling.
    let probe = std::env::temp_dir().join(format!("ris-install-race-{}", std::process::id()));
    let _ = fs::remove_dir_all(&probe);
    fs::create_dir_all(&probe).unwrap();
    let probe = fs::canonicalize(&probe).unwrap();
    let (started, go) = (probe.join("started"), probe.join("go"));
    let tries = common::DEADLINE.as_millis() / 50;
    let (dir, base) = setup_building(&format!(
        "touch {started:?} && n=0 && while [ ! -e {go:?} ] && [ $n -lt {tries} ]; do sleep 0.05; n=$((n+1)); done \
         && git rev-parse HEAD > out/ris"
    ));
    ok(&dir, "heron", &["claim", "I-1"]);
    let first = commit(&dir, "first.txt", "I-1");
    common::lands(&dir, "heron", &["done", "I-1"]);

    let child = common::ris_command(&dir, Some("person"))
        .arg("report")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    // A build that never starts fails the wait; the child and the
    // stand-in build in its group are stopped before the failure goes on,
    // so no build is left polling and writing into `base`.
    let build_started = std::panic::catch_unwind(|| {
        common::until("the catch-up's build to start", || started.exists())
    });
    if let Err(failure) = build_started {
        // Mutable by interface: `std::process::Child` is stopped through `&mut self`.
        let mut child = child;
        common::stop(&mut child);
        std::panic::resume_unwind(failure);
    }
    let running = worker_running(&dir, "I-7");
    fs::write(&go, "").unwrap();
    let out = common::finish(child, "ris report");
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("waits for the checks or merge running for I-7"),
        "{}",
        stderr(&out)
    );
    assert_eq!(installed(&base), None, "nothing renamed under the work");
    assert!(
        !base.join("build").join("installed").exists()
            && !base.join("build").join("failed").exists(),
        "the build is recorded neither installed nor failed"
    );

    fs::write(dir.join(".osiris/work/I-7.done/exit"), "0").unwrap();
    drop(running);
    let out = ok(&dir, "person", &["report"]);
    assert!(
        stderr(&out).contains("installed ris from"),
        "{}",
        stderr(&out)
    );
    assert_eq!(installed(&base).as_deref(), Some(first.as_str()));
    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&probe);
}

#[test]
fn the_persons_ris_is_the_last_merged_build_and_never_work_in_progress() {
    let (dir, base) = setup();

    // Nothing merged: nothing to install, and nothing is.
    let out = ris(&dir, "person", &["install"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("no item has been merged yet"),
        "{}",
        stderr(&out)
    );
    assert_eq!(installed(&base), None);

    // A seat merges: it records the commit and installs nothing.
    ok(&dir, "heron", &["claim", "I-1"]);
    let first = commit(&dir, "first.txt", "I-1");
    common::lands(&dir, "heron", &["done", "I-1"]);
    assert_eq!(installed(&base), None, "a seat's ris never installs");
    let refused = ris(&dir, "heron", &["install"]);
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("the person's"),
        "{}",
        stderr(&refused)
    );

    // The person's next command, whatever it is, installs that build.
    let out = ok(&dir, "person", &["inbox"]);
    assert!(
        stderr(&out).contains("installed ris from") && stderr(&out).contains("I-1"),
        "{}",
        stderr(&out)
    );
    assert_eq!(installed(&base).as_deref(), Some(first.as_str()));
    // Once current, it does nothing more.
    let out = ok(&dir, "person", &["inbox"]);
    assert!(!stderr(&out).contains("installed"), "{}", stderr(&out));

    // Work in progress, committed but not merged, is never installed;
    // stray files in the build's checkout do not survive a build.
    fs::write(base.join("build/src/stray"), "x").unwrap();
    ok(&dir, "heron", &["claim", "I-2"]);
    let second = commit(&dir, "broken", "I-2");
    ok(&dir, "person", &["report"]);
    assert_eq!(installed(&base).as_deref(), Some(first.as_str()));
    let out = ok(&dir, "person", &["install"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("I-1"));
    assert_eq!(installed(&base).as_deref(), Some(first.as_str()));
    assert!(!base.join("build/src/stray").exists());
    assert!(!base.join("build/src/broken").exists());

    // A merged commit whose build fails: the command still runs, says
    // so once, and the last good program stays.
    common::lands(&dir, "heron", &["done", "I-2"]);
    let out = ok(&dir, "person", &["report"]);
    assert!(
        stderr(&out).contains("warning: could not install") && stderr(&out).contains("ris install"),
        "{}",
        stderr(&out)
    );
    assert_eq!(installed(&base).as_deref(), Some(first.as_str()));
    let out = ok(&dir, "person", &["report"]);
    assert!(
        !stderr(&out).contains("warning"),
        "a failed build is not retried on every command"
    );
    // `ris install` retries it, and fails the same way.
    let out = ris(&dir, "person", &["install"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains(&second[..12]), "{}", stderr(&out));
    assert_eq!(installed(&base).as_deref(), Some(first.as_str()));

    let _ = fs::remove_dir_all(&base);
}
