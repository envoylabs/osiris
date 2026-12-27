//! What the supervisor prints, kept across its starts in one file in the
//! runs directory, so that a supervisor that ended with no record of its
//! end can still be read: it prints why on its output and nowhere else.
//!
//! `ris up` opens the file to append to ([`open`]), cutting it first to
//! [`KEPT`] bytes from its oldest end ([`kept`]). Each start the
//! supervisor records is followed on its output by a line that gives
//! the start's place in the log and the time ([`start_line`]), so that
//! `ris status` can find what that supervisor printed ([`said`]) by the
//! start the log records for it.

use std::path::{Path, PathBuf};

use crate::project::Project;

/// The file what the supervisor prints goes to.
pub fn file(p: &Project) -> PathBuf {
    p.runs_dir().join("supervisor.out")
}

/// The size, in bytes, the file is cut to when the supervisor is
/// started: room for many starts' worth of lines, a small file on disk.
pub const KEPT: usize = 256 * 1024;

/// How many of the last lines an ended supervisor printed `ris status`
/// shows.
pub const LAST: usize = 10;

/// The start of each line [`start_line`] makes, before the start's place.
const START: &str = "supervisor: start recorded at event ";

/// The line the supervisor prints once it has recorded its start at
/// event `seq`, at `millis` since the Unix epoch.
pub fn start_line(seq: u64, millis: u64) -> String {
    format!("{START}{seq}, {}", crate::status::clock(millis))
}

/// The start a line made by [`start_line`] gives; none for any other
/// line.
fn start_of(line: &str) -> Option<u64> {
    let (seq, _) = line.strip_prefix(START)?.split_once(',')?;
    seq.parse().ok()
}

/// The newest whole lines of `text` that fit in `limit` bytes: all of it
/// where it fits, and otherwise what follows the first line break at or
/// after the place `limit` bytes from its end, so that no line is cut.
pub fn kept(text: &str, limit: usize) -> &str {
    let Some(from) = text.len().checked_sub(limit).filter(|from| *from > 0) else {
        return text;
    };
    if text.as_bytes()[from - 1] == b'\n' {
        return &text[from..];
    }
    text.as_bytes()[from..]
        .iter()
        .position(|b| *b == b'\n')
        .map_or("", |at| &text[from + at + 1..])
}

/// The last [`LAST`] lines `text` holds of what the supervisor whose
/// start the log records at event `started` printed: the lines after its
/// [`start_line`], up to the next start line; none where `text` holds no
/// start line for it.
pub fn said(text: &str, started: u64) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let Some(at) = lines.iter().rposition(|l| start_of(l) == Some(started)) else {
        return Vec::new();
    };
    let run: Vec<&str> = lines[at + 1..]
        .iter()
        .take_while(|l| start_of(l).is_none())
        .copied()
        .collect();
    run[run.len().saturating_sub(LAST)..]
        .iter()
        .map(|l| (*l).to_owned())
        .collect()
}

/// The file at `out`, cut to [`KEPT`] bytes ([`kept`]) and opened to be
/// appended to, its directory made where there is none.
pub fn open(out: &Path) -> std::io::Result<std::fs::File> {
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    match std::fs::read(out) {
        Ok(bytes) if bytes.len() > KEPT => {
            let text = String::from_utf8_lossy(&bytes);
            std::fs::write(out, kept(&text, KEPT))?;
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(out)
}

/// What the supervisor whose start the log records at event `started`
/// printed last, as the file in the project `p` holds it ([`said`]);
/// none where the file cannot be read.
pub fn said_in(p: &Project, started: u64) -> Vec<String> {
    std::fs::read(file(p))
        .map(|bytes| said(&String::from_utf8_lossy(&bytes), started))
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "tests/supervisor_out.rs"]
mod tests;
