//! `ris export`: the event log as JSONL, one file per closed phase.
//!
//! A phase's file holds every event after the previous phase's close up
//! to and including its own close, one JSON object per line, with text
//! and salts so another machine can verify and replay it. Evidence blobs
//! are not exported; their hashes are. Before anything is written, every
//! text field is scanned again under the current policy: the denylist
//! may have grown since the text went in. A closed phase's file never
//! changes, so an existing file must match byte for byte or the export
//! is refused.

use std::fs;
use std::path::Path;

use ris_core::event::{Event, Structure};
use ris_core::text::{Policy, scan};

use crate::project::CliError;

/// One file to write: its name and contents.
pub struct PhaseFile {
    pub name: String,
    pub contents: String,
}

/// Split the log at each phase close into one file per closed phase.
pub fn phase_files(log: &[Event]) -> Result<Vec<PhaseFile>, CliError> {
    let closes: Vec<(usize, String)> = log
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match &e.structure {
            Structure::PhaseClosed { phase, .. } => Some((i, format!("{phase}.jsonl"))),
            _ => None,
        })
        .collect();
    let starts = std::iter::once(0).chain(closes.iter().map(|(i, _)| i + 1));
    closes
        .iter()
        .zip(starts)
        .map(|((end, name), start)| {
            let lines = log[start..=*end]
                .iter()
                .map(|ev| {
                    serde_json::to_string(ev)
                        .map(|line| format!("{line}\n"))
                        .map_err(|e| CliError::Other(e.to_string()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(PhaseFile {
                name: name.clone(),
                contents: lines.concat(),
            })
        })
        .collect()
}

/// Every text field in `log` that fails the scan, as `event seq: field`.
pub fn rescan(log: &[Event], policy: &Policy) -> Vec<String> {
    log.iter()
        .flat_map(|e| {
            e.text.iter().flatten().filter_map(move |(field, t)| {
                scan(t.as_str(), policy).map(|category| {
                    format!("event {} `{field}`: {}", e.seq, category.description())
                })
            })
        })
        .collect()
}

/// Write the files into `dir`. Returns how many were new.
pub fn write(dir: &Path, files: &[PhaseFile]) -> Result<usize, CliError> {
    fs::create_dir_all(dir)?;
    for f in files {
        let path = dir.join(&f.name);
        if let Ok(existing) = fs::read_to_string(&path)
            && existing != f.contents
        {
            return Err(CliError::Other(format!(
                "{} exists and differs from the log; a closed phase's file never changes\n  \
                 next: export to a fresh directory, or find out why it differs",
                f.name
            )));
        }
    }
    let fresh: Vec<&PhaseFile> = files
        .iter()
        .filter(|f| !dir.join(&f.name).exists())
        .collect();
    fresh
        .iter()
        .try_for_each(|f| fs::write(dir.join(&f.name), &f.contents))?;
    Ok(fresh.len())
}
