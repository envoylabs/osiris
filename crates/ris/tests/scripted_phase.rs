//! Drives the built `ris` binary through a scripted phase: two agents,
//! three items, one mechanical and one substantive decision, a message,
//! a merging and a close. Output is compared to a golden file with
//! hashes normalised. `sh tools/write-golden.sh`, which a seat runs as
//! `ris tool write-golden`, rewrites the golden file: it runs the test
//! with [`UPDATE_GOLDEN`] set.

use crate::common;
use common::Run as _;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Sender, channel};

struct Run {
    status: i32,
    stdout: String,
    stderr: String,
}

struct Sandbox {
    dir: PathBuf,
    transcript: Sender<String>,
}

impl Sandbox {
    fn new(transcript: Sender<String>) -> Self {
        // The canonical temp directory, so the path `ris` prints (it
        // resolves symlinks, as macOS's /var to /private/var) is the
        // one the transcript replaces with `<dir>` on every system.
        let dir = common::scratch("cli-test");
        common::built::git(&dir, &["init", "-q", "-b", "main"]);
        Self { dir, transcript }
    }

    /// Run `ris` as `agent` (or the person when `None`), recording the
    /// call and its output in the transcript.
    fn ris(&self, agent: Option<&str>, args: &[&str]) -> Run {
        let out = common::ris(&self.dir, agent.unwrap_or("person"), args);
        self.record(agent, args, out)
    }

    /// As [`Sandbox::ris`] for a `ris done` or `ris merge`, with the work
    /// it hands over waited for ([`common::worked`]): what the command and
    /// then its work printed, with the work's exit code.
    fn worked(&self, agent: Option<&str>, args: &[&str]) -> Run {
        let out = common::worked(&self.dir, agent.unwrap_or("person"), args);
        self.record(agent, args, out)
    }

    /// The run `out` of `ris <args>` as `agent`, put in the transcript.
    fn record(&self, agent: Option<&str>, args: &[&str], out: std::process::Output) -> Run {
        let run = Run {
            status: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8(out.stdout).unwrap(),
            stderr: String::from_utf8(out.stderr).unwrap(),
        };
        let stderr = if run.stderr.is_empty() {
            String::new()
        } else {
            format!("[stderr] {}", run.stderr)
        };
        self.transcript
            .send(format!(
                "$ {}ris {}\n{}{}[exit {}]\n\n",
                agent.map(|a| format!("RIS_AGENT={a} ")).unwrap_or_default(),
                args.join(" "),
                run.stdout,
                stderr,
                run.status
            ))
            .unwrap();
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
        common::built::git(&self.dir, &["add", "-A"]);
        common::built::git(
            &self.dir,
            &[
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                subject,
                "-m",
                trailer,
            ],
        );
    }

    fn ok(&self, agent: Option<&str>, args: &[&str]) -> Run {
        let r = self.ris(agent, args);
        assert_eq!(r.status, 0, "ris {} failed: {}", args.join(" "), r.stderr);
        r
    }

    fn refused(&self, agent: Option<&str>, args: &[&str]) -> Run {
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
            "stderr gives the refusal: {}",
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
    let normalized = s
        .split_inclusive('\n')
        .map(|line| {
            if let Some((field, ms)) = line.trim_end().rsplit_once(": ")
                && matches!(
                    field.trim(),
                    "to done ms" | "to merge ms" | "to phase close ms"
                )
                && ms.parse::<u64>().is_ok()
            {
                format!("{field}: <ms>\n")
            } else {
                line.to_owned()
            }
        })
        .collect::<String>();
    hashes(&normalized)
}

/// An identifying path, assembled so the literal never sits in the
/// repository: the diff check would rightly refuse it.
fn path_canary() -> String {
    ["/Us", "ers/someone/src/x.rs"].concat()
}

fn hashes(s: &str) -> String {
    let hex = |c: char| c.is_ascii_hexdigit() && !c.is_ascii_uppercase();
    s.as_bytes()
        .chunk_by(|a, b| hex(char::from(*a)) == hex(char::from(*b)))
        .map(|run| {
            if hex(char::from(run[0])) && matches!(run.len(), 8 | 12 | 40 | 64) {
                "<hash>"
            } else {
                std::str::from_utf8(run).unwrap()
            }
        })
        .collect()
}

fn golden_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/scripted_phase.txt")
}

/// The variable of the environment that, where it is set, has the test
/// below write its transcript over the golden file.
pub(crate) const UPDATE_GOLDEN: &str = "UPDATE_GOLDEN";

/// The test below as `cargo test` takes it for this test program: the
/// module `integration.rs` declares this file as, then the function's
/// name. Stated here as text, and not read from the compiler, because
/// the standard library specifies the format of neither `module_path!`
/// nor `std::any::type_name`. Its source for the pinned toolchain,
/// 1.98.1, read 2026-12-28, says of `module_path!`, in
/// `library/core/src/macros/mod.rs`: "The current module path can be
/// thought of as the hierarchy of modules leading back up to the crate
/// root. The first component of the path returned is the name of the
/// crate currently being compiled.", and gives no separator; and of
/// `type_name`, in `library/core/src/any.rs`: "The exact contents and
/// format of the string returned are not specified". The Rust
/// reference was not read for this. `write_tools.rs` holds the text to
/// the function in this file, and `tools/write-golden.sh` to it.
pub(crate) const GOLDEN_TEST: &str = "scripted_phase::scripted_phase_matches_the_golden_transcript";

#[test]
fn scripted_phase_matches_the_golden_transcript() {
    let (record, transcript) = channel();
    let sb = Sandbox::new(record);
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
    common::built::denylist(&sb.dir);
    let config = sb.dir.join(common::built::CONFIG_FILE);
    let c = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        c.replace("phase_branches = true", "phase_branches = false")
            // Two writers and a separate auditor: the starter's builder
            // and auditor change places.
            .replace(
                "[agents.wren]\nrole = \"auditor\"",
                "[agents.wren]\nrole = \"builder\"",
            )
            .replace(
                "[agents.rook]\nrole = \"builder\"",
                "[agents.rook]\nrole = \"auditor\"",
            ),
    )
    .unwrap();
    // Checks the sandbox can run: one that passes, one that fails.
    fs::write(
        sb.dir.join(common::built::CHECKS_FILE),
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
            "--reason",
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
            "--reason",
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
            "--reason",
            "fewer failure modes for agents",
        ],
    );
    sb.refused(
        None,
        &["decide", "D-2", "--choose", "0", "--reason", "again"],
    );
    // An old spelling of the reason is refused in one line, which gives
    // the new one and so is its own next step.
    let old = sb.ris(
        None,
        &["decide", "D-2", "--choose", "0", "--rationale", "again"],
    );
    assert_eq!(old.status, 2, "{}", old.stderr);
    assert_eq!(old.stderr.lines().count(), 1, "{}", old.stderr);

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

    // Done hands the item over at its commit, and its work runs the
    // item's checks; a failing check leaves it claimed, with the failure
    // as evidence.
    sb.ok(wren, &["claim", "I-4"]);
    sb.commit("feat: nothing yet", "Item: I-4\nAgent: wren");
    let r = sb.worked(wren, &["done", "I-4"]);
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

    // A merge is of a done item; a hand-over needs a commit citing the
    // item at the head of the worktree.
    sb.refused(None, &["merge", "I-2"]); // not done
    let r = sb.ris(heron, &["done", "I-1"]);
    assert_eq!(r.status, 1, "no commit for I-1 yet: {}", r.stderr);
    assert!(r.stderr.contains("cites I-4, not I-1"), "{}", r.stderr);
    sb.commit("feat: the envelope", "Item: I-3\nAgent: heron");
    let r = sb.ris(heron, &["done", "I-1"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("cites I-3, not I-1"), "{}", r.stderr);
    // Co-authorship is the agent's alias, and it must be the item's
    // author: the merge the hand-over's work makes vets it.
    sb.commit("feat: the envelope", "Item: I-1");
    let r = sb.worked(heron, &["done", "I-1"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("no `Agent:` trailer"), "{}", r.stderr);
    sb.commit("feat: the envelope", "Item: I-1\nAgent: wren");
    let r = sb.worked(heron, &["done", "I-1"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("done by heron"), "{}", r.stderr);
    // Only the holder hands an item over.
    sb.refused(wren, &["done", "I-1"]);
    sb.commit("feat: the envelope", "Item: I-1\nAgent: heron");
    // The full checks run at merge, and the project's lint check fails.
    let r = sb.worked(heron, &["done", "I-1"]);
    assert_eq!(r.status, 3);
    assert!(r.stderr.contains("check lint FAILED"));
    // Fix the lint and hand it over again: it merges.
    fs::write(
        sb.dir.join(common::built::CHECKS_FILE),
        "[checks.test]\ncommand = \"echo 3 tests ok\"\n\n[checks.lint]\ncommand = \"echo lint clean\"\n",
    )
    .unwrap();
    let r = sb.worked(heron, &["done", "I-1"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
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
    // The exit scan: a commit that adds an identifying path is refused
    // at merge, citing the file and line and not the text; `ris scan`
    // finds the same thing in the tree.
    fs::write(
        sb.dir.join("notes.txt"),
        format!("fine line\nsee {canary}\n"),
    )
    .unwrap();
    sb.commit("docs: notes", "Item: I-3\nAgent: heron");
    let r = sb.worked(heron, &["done", "I-3"]);
    assert_eq!(r.status, 2, "no evidence: {}", r.stderr);
    assert!(r.stderr.contains("refused:"), "{}", r.stderr);
    fs::write(sb.dir.join("bench.txt"), "1200 events/s\n").unwrap();
    let r = sb.worked(heron, &["done", "I-3", "--evidence", "bench.txt"]);
    assert_eq!(r.status, 2, "{}", r.stderr);
    assert!(r.stderr.contains("notes.txt:2"), "{}", r.stderr);
    assert!(!r.stderr.contains(&canary[..12]));
    let r = sb.ris(None, &["scan"]);
    assert_eq!(r.status, 2);
    fs::remove_file(sb.dir.join("notes.txt")).unwrap();
    sb.commit("docs: notes, without the path", "Item: I-3\nAgent: heron");
    sb.ok(None, &["scan"]);
    // A fix stacked on the refused commit makes two: an item merges as
    // exactly one commit beyond the last merge, so it is squashed.
    let r = sb.worked(heron, &["done", "I-3"]);
    assert_eq!(r.status, 1);
    assert!(
        r.stderr.contains("2 commits since the last merge"),
        "{}",
        r.stderr
    );
    sb.squash(2, "docs: notes", "Item: I-3\nAgent: heron");
    let r = sb.worked(heron, &["done", "I-3"]);
    assert_eq!(r.status, 0, "{}", r.stderr);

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
            "--reason",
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

    let got = normalise(&transcript.try_iter().collect::<String>(), &sb.dir);
    assert!(
        !got.contains("/tmp/") && !got.contains("/private") && !got.contains(&canary[..6]),
        "golden is clean"
    );
    let golden = golden_path();
    if std::env::var_os(UPDATE_GOLDEN).is_some() || !golden.exists() {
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
    // Rows and columns count from the ends of the two transcripts.
    // Each row is built from the row for the preceding suffix.
    let rows: Vec<_> = std::iter::successors(Some((0, vec![0; g.len() + 1])), |(i, previous)| {
        let word = w.iter().rev().nth(*i)?;
        let row = std::iter::successors(Some((0, 0)), |(j, left)| {
            let other = g.len().checked_sub(j + 1).and_then(|at| g.get(at))?;
            let length = if word == other {
                previous[*j] + 1
            } else {
                previous[j + 1].max(*left)
            };
            Some((j + 1, length))
        })
        .map(|(_, length)| length)
        .collect();
        Some((i + 1, row))
    })
    .map(|(_, row)| row)
    .collect();
    let length = |i: usize, j: usize| rows[w.len() - i][g.len() - j];
    let moves = std::iter::successors(Some((0, 0)), |&(i, j)| {
        if i == w.len() && j == g.len() {
            None
        } else if w.get(i) == g.get(j) {
            Some((i + 1, j + 1))
        } else if j == g.len() || (i < w.len() && length(i + 1, j) >= length(i, j + 1)) {
            Some((i + 1, j))
        } else {
            Some((i, j + 1))
        }
    });
    use itertools::Itertools;
    let lines: Vec<_> = moves
        .tuple_windows()
        .filter_map(|((i, j), (next_i, next_j))| {
            if next_j == j {
                Some(format!("-{:>5} {}\n", i + 1, w[i]))
            } else if next_i == i {
                Some(format!("+{:>5} {}\n", j + 1, g[j]))
            } else {
                None
            }
        })
        .collect();
    match lines.len() {
        0 => "(the lines match; the files differ in line endings or a final newline)\n".to_owned(),
        n if n > LIMIT => format!(
            "{}... {} more differing lines\n",
            lines[..LIMIT].concat(),
            n - LIMIT
        ),
        _ => lines.concat(),
    }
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

/// The program prints the root help that lists the commands by area,
/// several to a line. Every help's length, and that every command has an
/// area, are checked over clap's own command tree in the unit tests of
/// main.rs; this checks the program itself prints it.
#[test]
fn the_root_help_lists_the_commands_by_area_in_one_screen() {
    // Help needs no project and no seat.
    let out = common::ris_command(Path::new(env!("CARGO_MANIFEST_DIR")), None)
        .arg("--help")
        .run();
    assert!(out.status.success());
    let help = String::from_utf8(out.stdout).unwrap();
    assert!(help.lines().count() <= 40, "{help}");
    let work = help
        .lines()
        .find(|line| line.trim_start().starts_with("work:"))
        .unwrap_or_else(|| panic!("no work area:\n{help}"));
    for command in ["claim", "done", "merge"] {
        assert!(work.split_whitespace().any(|w| w == command), "{work}");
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
