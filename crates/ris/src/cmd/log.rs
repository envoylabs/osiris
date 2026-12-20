//! The log itself: `ris verify`, `ris log`, `ris watch`, and what goes
//! into it or out of it whole, `ris import` and `ris export`.

use std::path::Path;

use ris::project::{CliError, Project};
use ris::render::{self, Output};
use ris::schema;
use ris_core::ids::Actor;

use crate::emit;

/// `ris verify`: verify the chain and the derived index, and print the
/// head.
pub(crate) fn verify(p: &Project) -> Result<Output, CliError> {
    let l = p.load()?;
    let v = ris_core::event::verify(&l.log).map_err(ris_core::store::StoreError::Corrupt)?;
    l.state
        .check_index()
        .map_err(|e| CliError::Other(e.to_string()))?;
    Ok(Output::of(
        format!(
            "ok: {} events, head {}{}",
            v.len,
            v.head,
            if v.missing_text.is_empty() {
                String::new()
            } else {
                format!("; text removed from {} event(s)", v.missing_text.len())
            }
        ),
        &schema::Verified {
            len: v.len,
            head: v.head,
            missing_text: v.missing_text,
        },
    ))
}

/// `ris log`: the log as JSON lines, from a sequence number.
pub(crate) fn log(p: &Project, from: u64) -> Result<Output, CliError> {
    let l = p.load()?;
    let events: Vec<_> = l.log.iter().filter(|e| e.seq >= from).collect();
    let lines: Vec<String> = events
        .iter()
        .map(|e| serde_json::to_string(e).unwrap())
        .collect();
    Ok(Output::stream(lines.join("\n"), &events))
}

/// `ris watch`: follow the log, printing each new event as a JSON line
/// once it is verified against the chain. With `once`, the first batch
/// is returned; otherwise it runs until stopped.
pub(crate) fn watch(
    p: &Project,
    json: bool,
    from: Option<u64>,
    once: bool,
    interval_ms: u64,
) -> Result<Output, CliError> {
    // Verify what is there once; after that only what is new.
    let l = p.load()?;
    let start = from.unwrap_or(l.state.len + 1).max(1);
    let (mut len, mut head) = match start - 1 {
        0 => (0, ris_core::ids::Hash::ZERO),
        n => (
            n,
            l.log.get(n as usize - 1).map(|e| e.hash).ok_or_else(|| {
                CliError::Other(format!(
                    "--from {start} is beyond the log's {} events",
                    l.state.len
                ))
            })?,
        ),
    };
    drop(l);
    let interval = std::time::Duration::from_millis(interval_ms.max(10));
    // Subscribed before the first look, so a write between that look
    // and the wait still wakes it.
    let change = ris::wake::Change::of(p);
    loop {
        let (stored, _) = p.head()?;
        if stored < len {
            return Err(CliError::Other(format!(
                "the log shrank from {len} to {stored} events; it was replaced, not appended to"
            )));
        }
        if stored > len {
            let new = p.read_from(len + 1)?;
            let v = ris_core::event::verify_after(len, head, &new)
                .map_err(ris_core::store::StoreError::Corrupt)?;
            let lines: Vec<String> = new
                .iter()
                .map(|e| serde_json::to_string(e).unwrap())
                .collect();
            (len, head) = (v.len, v.head);
            if once {
                return Ok(Output::stream(lines.join("\n"), &new));
            }
            for (line, e) in lines.iter().zip(&new) {
                if json {
                    emit(&render::envelope(e).to_string());
                } else {
                    emit(line);
                }
            }
        }
        change.wait(Some(std::time::Instant::now() + interval));
    }
}

/// `ris import`: items, standing decisions and open questions from a
/// TOML file into the open phase, the whole file validated first. With
/// `dry_run`, validated and reported only. The person's.
pub(crate) fn import(
    p: &mut Project,
    actor: &Actor,
    file: &Path,
    dry_run: bool,
) -> Result<Output, CliError> {
    if *actor != Actor::Person {
        return Err(CliError::Other(
            "imported decisions are the person's; run ris import with RIS_AGENT=person".into(),
        ));
    }
    let l = p.load()?;
    if l.state.open_phase().is_none() {
        return Err(CliError::Refused(ris_core::Refusal::NoOpenPhase));
    }
    let source = std::fs::read_to_string(file)?;
    let plan = ris::import::plan(
        &source,
        &l.state,
        &ris::import::Recorded::from(&l),
        &p.checks,
        &p.policy,
    )
    .map_err(|problems| {
        CliError::Other(format!(
            "refused: nothing was imported; {} problem(s):\n  {}",
            problems.len(),
            problems.join("\n  ")
        ))
    })?;
    let imported = |written: bool| schema::Imported {
        items: plan.items,
        decisions: plan.decisions,
        open: plan.open,
        written,
    };
    if dry_run {
        return Ok(Output::of(
            format!(
                "valid: would import {} item(s) and {} decision(s), {} of them open; nothing written",
                plan.items, plan.decisions, plan.open
            ),
            &imported(false),
        ));
    }
    let first_item = l.state.next_item_id().0;
    let first_decision = l.state.next_decision_id().0;
    for c in &plan.commands {
        p.run(c)?;
    }
    let range = |prefix: &str, first: u32, n: usize| match n {
        0 => "none".to_owned(),
        1 => format!("{prefix}-{first}"),
        _ => format!("{prefix}-{first} to {prefix}-{}", first + n as u32 - 1),
    };
    Ok(Output::of(
        format!(
            "imported items {} and decisions {}{}",
            range("I", first_item, plan.items),
            range("D", first_decision, plan.decisions),
            match plan.open {
                0 => String::new(),
                n => format!("; {n} open, waiting in ris inbox"),
            }
        ),
        &imported(true),
    ))
}

/// `ris export`: each closed phase's events written to a file in
/// `dir`, the log scanned first against the current policy.
pub(crate) fn export(p: &Project, dir: &Path) -> Result<Output, CliError> {
    let l = p.load()?;
    let hits = ris::export::rescan(&l.log, &p.policy);
    if !hits.is_empty() {
        return Err(CliError::Other(format!(
            "refused: the log holds text the current policy refuses; nothing was written\n  {}\n  \
             next: the text cannot be removed yet (no redact command); keep this log local",
            hits.join("\n  ")
        )));
    }
    let files = ris::export::phase_files(&l.log)?;
    let new = ris::export::write(dir, &files)?;
    Ok(Output::of(
        format!(
            "exported {} closed phase(s) to {} ({new} new)",
            files.len(),
            dir.display()
        ),
        &schema::Exported {
            phases: files.iter().map(|f| f.name.clone()).collect(),
            new,
        },
    ))
}

#[cfg(test)]
#[path = "tests/log.rs"]
mod tests;
