//! `ris logs`: what the seats' agents printed in their latest runs.

use ris::project::{CliError, Project};
use ris::render::{self, Output};
use ris::schema;
use ris_core::ids::AgentName;

use crate::emit;

/// `ris logs`: the seat's latest run, with the agent tool's stream
/// rendered as text where its adapter understands it and shown raw
/// otherwise.
pub(crate) fn logs(p: &Project, seat: &str, follow: bool, json: bool) -> Result<Output, CliError> {
    let Some(cfg) = p.config.agents.get(seat) else {
        return Err(CliError::UnknownAgent(seat.to_owned()));
    };
    let dir = p.root.join(ris::project::DIR).join("runs");
    let reads = ris::status::reads_latest(&p.load()?, &dir, seat, cfg);
    let Some(path) = ris::runner::latest_run(&dir, seat) else {
        return Ok(Output::of(
            format!("{seat} has not run yet\n  next: `ris up {seat}`"),
            &schema::Logs::Seat {
                seat: seat.to_owned(),
                lines: Vec::new(),
            },
        ));
    };
    let mut at = 0;
    let mut all = Vec::new();
    loop {
        // Whether the run is still going is read before the file, so
        // the last read after it stops sees everything it wrote, and
        // only then is a last line without a newline taken as it is.
        let running = follow
            && p.load()?
                .state
                .running
                .contains_key(&AgentName(seat.to_owned()));
        let text = std::fs::read_to_string(&path)?;
        let (lines, next) = ris::runner::lines_from(&text, at, !running);
        at = next;
        for line in lines {
            let Some(shown) = reads.render_line(line) else {
                continue;
            };
            if follow {
                // Followed output goes out as it comes: with --json, one
                // envelope per line, as `ris watch` streams events.
                if json {
                    emit(
                        &render::envelope(&schema::Logs::Line(schema::SeatLine {
                            seat: seat.to_owned(),
                            line: shown.clone(),
                        }))
                        .to_string(),
                    );
                } else {
                    emit(&shown);
                }
            }
            all.push(shown);
        }
        if !running {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    if follow {
        // Everything has been printed; nothing follows it.
        return Ok(Output::stream::<schema::Logs>(String::new(), &[]));
    }
    Ok(Output::of(
        all.join("\n"),
        &schema::Logs::Seat {
            seat: seat.to_owned(),
            lines: all,
        },
    ))
}

/// `ris logs` with no seat: every configured seat's latest run, each
/// line prefixed with its seat as `docker compose logs` does, the
/// prefix in the seat's own colour when styling is on. Followed,
/// each seat is read from where it was left, a seat's newer run is
/// picked up when it starts, and it ends once no seat is running and
/// what they wrote has been read.
pub(crate) fn logs_all(p: &Project, follow: bool, json: bool) -> Result<Output, CliError> {
    let dir = p.root.join(ris::project::DIR).join("runs");
    let seats: Vec<String> = p.config.agents.keys().cloned().collect();
    let width = seats.iter().map(|s| s.len()).max().unwrap_or(0);
    // Per seat, the run file being read and how far.
    let mut at: std::collections::BTreeMap<String, (std::path::PathBuf, usize)> =
        std::collections::BTreeMap::new();
    let mut all = Vec::new();
    let mut text = Vec::new();
    loop {
        // As for one seat: who is running is read before the files.
        // The log also says which tool wrote each seat's run.
        let l = p.load()?;
        for seat in &seats {
            let Some(path) = ris::runner::latest_run(&dir, seat) else {
                continue;
            };
            let from = match at.get(seat) {
                Some((read, n)) if *read == path => *n,
                _ => 0,
            };
            let Ok(file) = std::fs::read_to_string(&path) else {
                continue;
            };
            let live = follow && l.state.running.contains_key(&AgentName(seat.clone()));
            let (lines, next) = ris::runner::lines_from(&file, from, !live);
            at.insert(seat.clone(), (path, next));
            let reads = ris::status::reads_latest(&l, &dir, seat, &p.config.agents[seat]);
            for line in lines {
                let Some(shown) = reads.render_line(line) else {
                    continue;
                };
                for part in shown.lines() {
                    // The prefix takes the seat's colour, when styling
                    // is on; the name stays in it either way.
                    let prefix = ris::style::seat(seat, &format!("{seat:<width$} |"));
                    let prefixed = format!("{prefix} {part}");
                    let line = schema::SeatLine {
                        seat: seat.clone(),
                        line: part.to_owned(),
                    };
                    if follow {
                        if json {
                            emit(&render::envelope(&schema::Logs::Line(line.clone())).to_string());
                        } else {
                            emit(&prefixed);
                        }
                    }
                    all.push(line);
                    text.push(prefixed);
                }
            }
        }
        if !follow
            || !seats
                .iter()
                .any(|s| l.state.running.contains_key(&AgentName(s.clone())))
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    if follow {
        return Ok(Output::stream::<schema::Logs>(String::new(), &[]));
    }
    if text.is_empty() {
        return Ok(Output::of(
            "no seat has run yet\n  next: `ris up`".to_owned(),
            &schema::Logs::All { lines: Vec::new() },
        ));
    }
    Ok(Output::of(
        text.join("\n"),
        &schema::Logs::All { lines: all },
    ))
}
