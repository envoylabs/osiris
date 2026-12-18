//! Drives the built `ris` binary through a scripted phase: two agents,
//! three items, one mechanical and one substantive decision, a message,
//! a merging and a close. Output is compared to a golden file with
//! hashes normalised. Set `UPDATE_GOLDEN=1` to rewrite the golden file.

mod common;
use common::Run as _;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Run {
    status: i32,
    stdout: String,
    stderr: String,
}

struct Sandbox {
    dir: PathBuf,
    transcript: String,
}

impl Sandbox {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // The canonical temp directory, so the path `ris` prints (it
        // resolves symlinks, as macOS's /var to /private/var) is the
        // one the transcript replaces with `<dir>` on every system.
        let tmp = std::env::temp_dir().canonicalize().unwrap();
        let dir = tmp.join(format!("ris-cli-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let git = Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&dir)
            .run()
            .status;
        assert!(git.success());
        Self {
            dir,
            transcript: String::new(),
        }
    }

    /// Run `ris` as `agent` (or the person when `None`), recording the
    /// call and its output in the transcript.
    fn ris(&mut self, agent: Option<&str>, args: &[&str]) -> Run {
        let out = common::ris(&self.dir, agent.unwrap_or("person"), args);
        let run = Run {
            status: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8(out.stdout).unwrap(),
            stderr: String::from_utf8(out.stderr).unwrap(),
        };
        self.transcript.push_str(&format!(
            "$ {}ris {}\n",
            agent.map(|a| format!("RIS_AGENT={a} ")).unwrap_or_default(),
            args.join(" ")
        ));
        if !run.stdout.is_empty() {
            self.transcript.push_str(&run.stdout);
        }
        if !run.stderr.is_empty() {
            self.transcript
                .push_str(&format!("[stderr] {}", run.stderr));
        }
        self.transcript
            .push_str(&format!("[exit {}]\n\n", run.status));
        run
    }

    /// Squash the last `n` commits into one, staging everything, with
    /// `trailer` as the last message line.
    fn squash(&self, n: usize, subject: &str, trailer: &str) {
        let reset = Command::new("git")
            .args(["reset", "-q", "--soft", &format!("HEAD~{n}")])
            .current_dir(&self.dir)
            .run()
            .status;
        assert!(reset.success());
        self.commit(subject, trailer);
    }

    /// Stage everything and commit it (empty commits allowed) with
    /// `trailer` as the last message line.
    fn commit(&self, subject: &str, trailer: &str) {
        let added = Command::new("git")
            .args(["add", "-A"])
            .current_dir(&self.dir)
            .run()
            .status;
        assert!(added.success());
        let status = Command::new("git")
            .args([
                "-c",
                "user.name=ris",
                "-c",
                "user.email=ris@localhost",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                subject,
                "-m",
                trailer,
            ])
            .current_dir(&self.dir)
            .run()
            .status;
        assert!(status.success());
    }

    fn ok(&mut self, agent: Option<&str>, args: &[&str]) -> Run {
        let r = self.ris(agent, args);
        assert_eq!(r.status, 0, "ris {} failed: {}", args.join(" "), r.stderr);
        r
    }

    fn refused(&mut self, agent: Option<&str>, args: &[&str]) -> Run {
        let r = self.ris(agent, args);
        assert_eq!(
            r.status,
            2,
            "ris {} should be refused: {}{}",
            args.join(" "),
            r.stdout,
            r.stderr
        );
        assert!(
            r.stderr.contains("refused:"),
            "stderr names the refusal: {}",
            r.stderr
        );
        assert!(
            r.stderr.contains("next:"),
            "stderr says what to do next: {}",
            r.stderr
        );
        r
    }
}

/// Make the transcript deterministic and clean: the sandbox path
/// becomes `<dir>`, the planted path canary `<canary>`, and 64-hex
/// hashes `<hash>` (salts are random, so hashes differ between runs).
fn normalise(s: &str, dir: &Path) -> String {
    let s = s.replace(&dir.display().to_string(), "<dir>");
    let s = s.replace(&path_canary(), "<canary>");
    let mut normalized = String::new();
    for line in s.split_inclusive('\n') {
        if let Some((field, ms)) = line.trim_end().rsplit_once(": ")
            && matches!(
                field.trim(),
                "to done ms" | "to merge ms" | "to phase close ms"
            )
            && ms.parse::<u64>().is_ok()
        {
            normalized.push_str(&format!("{field}: <ms>\n"));
        } else {
            normalized.push_str(line);
        }
    }
    hashes(&normalized)
}

/// An identifying path, assembled so the literal never sits in the
/// repository: the diff check would rightly refuse it.
fn path_canary() -> String {
    ["/Us", "ers/someone/src/x.rs"].concat()
}

fn hashes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        if matches!(run.len(), 8 | 12 | 40 | 64) {
            out.push_str("<hash>");
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for c in s.chars() {
        if c.is_ascii_hexdigit() && !c.is_ascii_uppercase() {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

fn golden_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/scripted_phase.txt")
}

#[test]
fn scripted_phase_matches_the_golden_transcript() {
    let mut sb = Sandbox::new();
    let heron = Some("heron");
    let wren = Some("wren");

    // Not a project yet.
    let r = sb.ris(None, &["ready"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("ris init"));

    sb.ok(None, &["init"]);
    let rules = fs::read_to_string(sb.dir.join("OSIRIS.md")).unwrap();
    assert!(rules.contains("RIS_AGENT") && rules.contains("Agent:"));
    assert!(rules.contains(sb.ok(None, &["rules"]).stdout.trim_end()));
    assert!(
        fs::read_to_string(sb.dir.join(".gitignore"))
            .unwrap()
            .contains(".osiris/")
    );
    let r = sb.ris(None, &["init"]);
    assert_eq!(r.status, 1, "a second init is an error");
    // The sandbox has no commits, so there is no main line to branch
    // from: it opts out of phase branches.
    let config = sb.dir.join(".osiris/config.toml");
    let c = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        c.replace("phase_branches = true", "phase_branches = false")
            .replace(
                "denylist = []",
                "denylist = [\"example client\"]\ndocs_item = false",
            )
            // Two writers and a separate auditor.
            .replace(
                "[agents.wren]\nrole = \"auditor\"",
                "[agents.wren]\nrole = \"builder\"\n\n[agents.rook]\nrole = \"auditor\"",
            ),
    )
    .unwrap();
    // Checks the sandbox can run: one that passes, one that fails.
    fs::write(
        sb.dir.join(".osiris/checks.toml"),
        "[checks.test]\ncommand = \"echo 3 tests ok\"\n\n[checks.lint]\ncommand = \"echo lint error >&2; exit 1\"\n",
    )
    .unwrap();

    // No phase to close before one is open.
    sb.refused(None, &["phase", "close", "--skip-reviews"]);
    sb.ok(None, &["phase", "open", "first slice"]);
    sb.refused(None, &["phase", "open", "second at once"]);

    sb.ok(
        None,
        &["item", "add", "the event envelope", "--check", "test"],
    );
    sb.ok(None, &["item", "add", "the fold", "--depends", "I-1"]);
    sb.ok(None, &["item", "add", "the cli", "--no-checks"]);
    sb.ok(None, &["item", "add", "a lint fix", "--check", "lint"]);
    let r = sb.ris(None, &["item", "add", "bad check", "--check", "nope"]);
    assert_eq!(r.status, 1);

    // The scan at the command line.
    let canary = path_canary();
    let r = sb.refused(None, &["item", "add", &format!("see {canary}")]);
    assert!(r.stderr.contains("absolute path"));
    assert!(!r.stderr.contains(&canary[..12]), "the match is not echoed");

    sb.ok(None, &["ready"]);
    let r = sb.ris(None, &["claim", "I-1"]);
    assert_eq!(r.status, 1, "the person does not claim");
    sb.ok(heron, &["claim", "I-1"]);
    sb.refused(wren, &["claim", "I-1"]);
    sb.refused(wren, &["claim", "I-2"]); // depends on I-1
    sb.ok(heron, &["claim", "I-3"]);

    // A mechanical decision: taken at once by the raiser.
    sb.ok(
        heron,
        &[
            "decision",
            "raise",
            "--about",
            "I-1",
            "--question",
            "sha2 or blake3?",
            "--option",
            "sha2",
            "--option",
            "blake3",
            "--recommend",
            "0",
            "--rationale",
            "checkable with standard tools",
        ],
    );
    // A substantive one: queued, and I-3 is set aside.
    sb.ok(
        heron,
        &[
            "decision",
            "raise",
            "--substantive",
            "--about",
            "I-3",
            "--question",
            "daemon now or CLI-direct?",
            "--option",
            "daemon",
            "--option",
            "cli-direct",
            "--recommend",
            "1",
        ],
    );
    sb.ok(None, &["inbox"]);
    sb.refused(
        heron,
        &[
            "decide",
            "D-2",
            "--choose",
            "1",
            "--rationale",
            "agents do not take these",
        ],
    );
    sb.ok(
        None,
        &[
            "decide",
            "D-2",
            "--choose",
            "1",
            "--rationale",
            "fewer failure modes for agents",
        ],
    );
    sb.refused(
        None,
        &["decide", "D-2", "--choose", "0", "--rationale", "again"],
    );

    // ris check runs checks without recording anything.
    sb.ok(None, &["check", "test"]);
    let before = sb.ok(None, &["--json", "report"]).stdout;
    let r = sb.ris(None, &["check"]);
    assert_eq!(r.status, 3);
    assert!(
        r.stderr.contains("lint: FAILED") && r.stderr.contains("| lint error"),
        "{}",
        r.stderr
    );
    assert_eq!(
        sb.ok(None, &["--json", "report"]).stdout,
        before,
        "check records nothing"
    );

    // Done runs the item's checks; a failing check leaves it claimed,
    // with the failure as evidence.
    sb.ok(wren, &["claim", "I-4"]);
    let r = sb.ris(wren, &["done", "I-4"]);
    assert_eq!(r.status, 3, "a failed check exits 3: {}", r.stderr);
    assert!(r.stderr.contains("check lint FAILED"));
    let r = sb.ok(None, &["--json", "report"]);
    let v: serde_json::Value =
        serde_json::from_str::<serde_json::Value>(&r.stdout).unwrap()["data"].clone();
    let i4 = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == "I-4")
        .unwrap();
    assert_eq!(i4["state"], "claimed");

    // Only the holder finishes; then merge needs a commit naming the item.
    sb.refused(wren, &["done", "I-1"]);
    sb.ok(heron, &["done", "I-1"]);
    sb.refused(None, &["merge", "I-2"]); // not done
    let r = sb.ris(None, &["merge", "I-1"]);
    assert_eq!(r.status, 1, "no commits yet: {}", r.stderr);
    sb.commit("feat: the envelope", "Item: I-3\nAgent: heron");
    let r = sb.ris(None, &["merge", "I-1"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("names I-3, not I-1"), "{}", r.stderr);
    // Co-authorship is the agent's alias, and it must be the item's author.
    sb.commit("feat: the envelope", "Item: I-1");
    let r = sb.ris(None, &["merge", "I-1"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("no `Agent:` trailer"), "{}", r.stderr);
    sb.commit("feat: the envelope", "Item: I-1\nAgent: wren");
    let r = sb.ris(None, &["merge", "I-1"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("done by heron"), "{}", r.stderr);
    sb.commit("feat: the envelope", "Item: I-1\nAgent: heron");
    // The full checks run at merge, and the project's lint check fails.
    let r = sb.ris(None, &["merge", "I-1"]);
    assert_eq!(r.status, 3);
    assert!(r.stderr.contains("check lint FAILED"));
    // Fix the lint and merge.
    fs::write(
        sb.dir.join(".osiris/checks.toml"),
        "[checks.test]\ncommand = \"echo 3 tests ok\"\n\n[checks.lint]\ncommand = \"echo lint clean\"\n",
    )
    .unwrap();
    sb.ok(None, &["merge", "I-1"]);
    // Run again once it has landed, the merge says where (D-229).
    let again = sb.ok(None, &["merge", "I-1"]);
    assert!(
        again.stdout.starts_with("I-1 merged at "),
        "{}",
        again.stdout
    );
    // I-3 went back to ready when its decision was taken, so it is
    // claimed afresh; with no checks it needs attached evidence.
    sb.ok(heron, &["claim", "I-3"]);
    sb.refused(heron, &["done", "I-3"]);
    fs::write(sb.dir.join("bench.txt"), "1200 events/s\n").unwrap();
    sb.ok(heron, &["done", "I-3", "--evidence", "bench.txt"]);
    // The exit scan: a commit that adds an identifying path is refused
    // at merge, naming the file and line and not the text; `ris scan`
    // finds the same thing in the tree.
    fs::write(
        sb.dir.join("notes.txt"),
        format!("fine line\nsee {canary}\n"),
    )
    .unwrap();
    sb.commit("docs: notes", "Item: I-3\nAgent: heron");
    let r = sb.refused(None, &["merge", "I-3"]);
    assert!(r.stderr.contains("notes.txt:2"), "{}", r.stderr);
    assert!(!r.stderr.contains(&canary[..12]));
    let r = sb.ris(None, &["scan"]);
    assert_eq!(r.status, 2);
    fs::remove_file(sb.dir.join("notes.txt")).unwrap();
    sb.commit("docs: notes, without the path", "Item: I-3\nAgent: heron");
    sb.ok(None, &["scan"]);
    // A fix stacked on the refused commit makes two: an item merges as
    // exactly one commit beyond the last merge, so it is squashed.
    let r = sb.ris(None, &["merge", "I-3"]);
    assert_eq!(r.status, 1);
    assert!(
        r.stderr.contains("2 commits since the last merge"),
        "{}",
        r.stderr
    );
    sb.squash(2, "docs: notes", "Item: I-3\nAgent: heron");
    sb.ok(None, &["merge", "I-3"]);

    // I-2's dependency has merged.
    sb.ok(wren, &["claim", "I-2"]);
    sb.ok(
        wren,
        &[
            "send",
            "heron",
            "--kind",
            "question",
            "--about",
            "I-2",
            "is the fold's interface settled?",
        ],
    );
    sb.refused(wren, &["send", "wren", "--kind", "question", "to myself"]);
    sb.ok(heron, &["inbox"]);
    sb.ok(wren, &["inbox"]);

    // An answer outside the offered options.
    sb.ok(
        wren,
        &[
            "decision",
            "raise",
            "--substantive",
            "--about",
            "I-2",
            "--question",
            "rocksdb or sqlite?",
            "--option",
            "rocksdb",
            "--option",
            "sqlite",
        ],
    );
    sb.ok(
        None,
        &[
            "decide",
            "D-3",
            "--other",
            "sqlite now, bench rocksdb later",
            "--rationale",
            "the plan's own answer",
        ],
    );
    sb.ok(None, &["show", "D-3"]);
    // The auditor's seat reads and never writes: it cannot take, finish
    // or merge an item, and gets no worktree.
    let rook = Some("rook");
    sb.refused(rook, &["claim", "I-2"]);
    sb.refused(rook, &["done", "I-2"]);
    sb.refused(rook, &["merge", "I-2"]);
    sb.refused(None, &["worktree", "rook"]);
    // The auditor's queue: rook reviews heron's merged I-1. Its author
    // cannot, and nobody reviews it twice. A builder may review another
    // builder's work: wren audits I-1 too, but not its own I-2.
    let q = sb.ok(rook, &["audit"]).stdout;
    assert!(q.contains("I-1"), "{q}");
    sb.refused(heron, &["audit", "I-1"]);
    sb.ok(rook, &["audit", "I-1"]);
    sb.refused(rook, &["audit", "I-1"]);
    let q = sb.ok(wren, &["audit"]).stdout;
    assert!(q.contains("I-1") && !q.contains("I-2 "), "{q}");
    sb.ok(None, &["show", "I-1"]);
    sb.ok(None, &["show", "I-2"]);
    sb.ok(None, &["show", "D-2"]);
    sb.ok(None, &["show", "P-1"]);
    sb.ok(None, &["show", "M-1"]);
    let r = sb.ris(None, &["show", "I-99"]);
    assert_eq!(r.status, 1);
    let r = sb.ris(None, &["show", "banana"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("I-n (item)"));
    sb.ok(None, &["report"]);
    sb.ok(None, &["summary"]);
    sb.ok(None, &["verify"]);
    // Close waits for the person's review, which is theirs alone.
    let r = sb.ris(None, &["phase", "close", "--skip-reviews"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("`ris phase review`"), "{}", r.stderr);
    sb.refused(heron, &["phase", "review"]);
    sb.ok(None, &["phase", "review"]);
    sb.ok(None, &["summary"]);
    sb.ok(None, &["phase", "close", "--skip-reviews"]);
    sb.refused(None, &["phase", "close", "--unreviewed", "--skip-reviews"]);
    let r = sb.ok(None, &["--json", "report"]);
    let v: serde_json::Value =
        serde_json::from_str::<serde_json::Value>(&r.stdout).unwrap()["data"].clone();
    assert_eq!(v["phase"]["state"], "closed");
    assert_eq!(v["items"].as_array().unwrap().len(), 4);
    assert_eq!(v["substantive"].as_array().unwrap().len(), 2);
    assert_eq!(v["answered_outside_options"], 1);
    assert_eq!(v["mechanical"].as_array().unwrap().len(), 1);

    let got = normalise(&sb.transcript, &sb.dir);
    assert!(
        !got.contains("/tmp/") && !got.contains("/private") && !got.contains(&canary[..6]),
        "golden is clean"
    );
    let golden = golden_path();
    if std::env::var_os("UPDATE_GOLDEN").is_some() || !golden.exists() {
        fs::create_dir_all(golden.parent().unwrap()).unwrap();
        fs::write(&golden, &got).unwrap();
    }
    let want = fs::read_to_string(&golden).unwrap();
    if got != want {
        let actual = actual_path();
        fs::write(&actual, &got).unwrap();
        panic!(
            "transcript differs from {}; actual written to {}\n{}",
            golden.display(),
            actual.display(),
            differing_lines(&want, &got)
        );
    }
}

/// The lines where `got` differs from `want`, for a failure message a
/// CI log can show without the files. The lines both share are found
/// as their longest common subsequence; every other line is printed in
/// order with its line number, `-` for a line of the golden file and `+`
/// for a line of the run, at most `LIMIT` lines in all.
fn differing_lines(want: &str, got: &str) -> String {
    const LIMIT: usize = 60;
    let w: Vec<&str> = want.lines().collect();
    let g: Vec<&str> = got.lines().collect();
    // common[i][j]: the length of the longest common subsequence of
    // w[i..] and g[j..].
    let mut common = vec![vec![0u32; g.len() + 1]; w.len() + 1];
    for i in (0..w.len()).rev() {
        for j in (0..g.len()).rev() {
            common[i][j] = if w[i] == g[j] {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }
    let mut lines = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < w.len() || j < g.len() {
        if i < w.len() && j < g.len() && w[i] == g[j] {
            i += 1;
            j += 1;
        } else if j == g.len() || (i < w.len() && common[i + 1][j] >= common[i][j + 1]) {
            lines.push(format!("-{:>5} {}\n", i + 1, w[i]));
            i += 1;
        } else {
            lines.push(format!("+{:>5} {}\n", j + 1, g[j]));
            j += 1;
        }
    }
    let mut out: String = lines.iter().take(LIMIT).map(String::as_str).collect();
    if lines.len() > LIMIT {
        out.push_str(&format!(
            "... {} more differing lines\n",
            lines.len() - LIMIT
        ));
    }
    if out.is_empty() {
        out.push_str("(the lines match; the files differ in line endings or a final newline)\n");
    }
    out
}

#[test]
fn a_differing_transcript_names_only_the_lines_that_differ() {
    let want = "a\nb\nc\nd\n";
    let got = "a\nB\nx\nd\n";
    assert_eq!(
        differing_lines(want, got),
        "-    2 b\n-    3 c\n+    2 B\n+    3 x\n"
    );
    // A line added at the end shows only on the run's side.
    assert_eq!(differing_lines("a\n", "a\nb\n"), "+    2 b\n");
    // Two changes far apart show as those two, not the lines between.
    let want: String = (0..100).map(|n| format!("{n}\n")).collect();
    let got = want.replace("\n3\n", "\nthree\n").replace("\n97\n", "\n");
    assert_eq!(
        differing_lines(&want, &got),
        "-    4 3\n+    4 three\n-   98 97\n"
    );
    // Files whose lines match still say why they differ.
    assert!(differing_lines("a\n", "a").contains("final newline"));
}

/// The help `ris <path> --help` prints. Help needs no project and no seat.
fn help_of(path: &[String]) -> String {
    let out = common::ris_command(Path::new(env!("CARGO_MANIFEST_DIR")), None)
        .args(path)
        .arg("--help")
        .run();
    assert!(out.status.success(), "`ris {} --help`", path.join(" "));
    String::from_utf8(out.stdout).unwrap()
}

/// The names a help text lists under its `Commands:` heading. clap writes
/// each command as two spaces, its name and its description; a line
/// indented further continues the one before, and the section ends at the
/// first line that is blank or not indented.
fn listed_commands(help: &str) -> Vec<String> {
    help.lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| line.starts_with(' '))
        .filter(|line| !line.starts_with("   "))
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_string)
        .collect()
}

#[test]
fn listed_commands_are_the_commands_section_and_nothing_else() {
    let help = "osiris: about\n\
                Usage: ris <COMMAND>\n\
                Commands:\n  \
                  init     Start a project\n  \
                  phase    Phases: open one,\n           \
                           close one\n  \
                  show     One record\n\
                \n\
                Options:\n  \
                  --json  Print JSON\n";
    assert_eq!(listed_commands(help), ["init", "phase", "show"]);
    assert!(listed_commands("Usage: ris init\n\nOptions:\n  --json  JSON\n").is_empty());
}

#[test]
fn every_help_fits_one_screen() {
    let mut todo: Vec<Vec<String>> = vec![vec![]];
    let mut checked = Vec::new();
    while let Some(path) = todo.pop() {
        let help = help_of(&path);
        let lines = help.lines().count();
        assert!(
            lines <= 40,
            "`ris {} --help` is {lines} lines",
            path.join(" ")
        );
        todo.extend(
            listed_commands(&help)
                .into_iter()
                .map(|name| path.iter().cloned().chain([name]).collect()),
        );
        checked.push(path.join(" "));
    }
    // A change of clap's layout that the reading above no longer follows
    // would check the root alone; these show the walk reached the commands.
    for want in ["metrics", "item", "item add", "decision raise", "seat"] {
        assert!(
            checked.iter().any(|c| c == want),
            "`ris {want} --help` was not checked; checked: {checked:?}"
        );
    }
}

/// Where a differing transcript is written for inspection: under the
/// build directory, so a failed run never leaves a file in the source
/// tree to be committed by accident.
fn actual_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("scripted_phase.actual.txt")
}

#[test]
fn a_differing_transcript_is_written_where_git_ignores_it() {
    let path = actual_path();
    let out = std::process::Command::new("git")
        .args(["check-ignore", "-q", "--no-index"])
        .arg(&path)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .run();
    assert!(
        out.status.success(),
        "{} would be visible to git",
        path.display()
    );
}
