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
    let dir = p.runs_dir();
    let l = p.load()?;
    let reads = ris::status::reads_latest(&l, &dir, seat, cfg);
    let Some(path) = ris::runner::latest_run(&dir, seat) else {
        return Ok(Output::of(
            format!("{seat} has not run yet\n  next: `ris up {seat}`"),
            &schema::Logs::Seat {
                seat: seat.to_owned(),
                lines: Vec::new(),
            },
        ));
    };
    let asked = ris::status::run_asked(&l, &path, seat);
    let mut named = false;
    let mut at = 0;
    let mut all = Vec::new();
    let used = ris::runner::run_number(&path, seat)
        .and_then(|run| ris::status::run_use(&l, seat, run))
        .map(|u| ris::runner::usage_lines(&u))
        .unwrap_or_default();
    for shown in used {
        if follow {
            emit_line(seat, &shown, json);
        }
        all.push(shown);
    }
    // Subscribed before the first read, so output written between a read
    // and the wait still wakes it.
    let change = follow
        .then(|| ris::wake::Change::watch(&[ris::wake::paths(p), vec![path.clone()]].concat()));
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
        let asked = asked.as_ref().map(Option::as_deref);
        let (shown_lines, now_named) = ris::runner::shown_lines(reads, &lines, asked, named);
        named = now_named;
        for shown in shown_lines {
            if follow {
                emit_line(seat, &shown, json);
            }
            all.push(shown);
        }
        if !running {
            break;
        }
        if let Some(change) = &change {
            change.wait(None);
        }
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

/// One line of a followed run, printed as it comes: with `json`, one
/// envelope per line, as `ris watch` streams events.
fn emit_line(seat: &str, shown: &str, json: bool) {
    if json {
        emit(
            &render::envelope(&schema::Logs::Line(schema::SeatLine {
                seat: seat.to_owned(),
                line: shown.to_owned(),
            }))
            .to_string(),
        );
    } else {
        emit(shown);
    }
}

/// `ris logs` with no seat: every configured seat's latest run, each
/// line prefixed with its seat as `docker compose logs` does, the
/// prefix in the seat's own colour when `styling` is on. Followed,
/// each seat is read from where it was left, a seat's newer run is
/// picked up when it starts, and it ends once no seat is running and
/// what they wrote has been read.
pub(crate) fn logs_all(
    p: &Project,
    follow: bool,
    json: bool,
    styling: ris::style::Styling,
) -> Result<Output, CliError> {
    let dir = p.runs_dir();
    let seats: Vec<String> = p.config.agents.keys().cloned().collect();
    let width = seats.iter().map(|s| s.len()).max().unwrap_or(0);
    // Per seat, the run file being read, how far, and whether the model
    // its output names has been shown at its top.
    let mut at: std::collections::BTreeMap<String, (std::path::PathBuf, usize, bool)> =
        std::collections::BTreeMap::new();
    let mut all = Vec::new();
    let mut text = Vec::new();
    let change = follow.then(|| ris::wake::Change::of(p));
    loop {
        // As for one seat: who is running is read before the files.
        // The log also says which tool wrote each seat's run.
        let l = p.load()?;
        for seat in &seats {
            let Some(path) = ris::runner::latest_run(&dir, seat) else {
                continue;
            };
            // Followed before it is read, at every read, so output
            // written after the read wakes the wait.
            if let Some(change) = &change {
                change.follow(&path);
            }
            let (from, named) = match at.get(seat) {
                Some((read, n, named)) if *read == path => (*n, *named),
                _ => (0, false),
            };
            let Ok(file) = std::fs::read_to_string(&path) else {
                continue;
            };
            let live = follow && l.state.running.contains_key(&AgentName(seat.clone()));
            let (lines, next) = ris::runner::lines_from(&file, from, !live);
            let reads = ris::status::reads_latest(&l, &dir, seat, &p.config.agents[seat]);
            let asked = ris::status::run_asked(&l, &path, seat);
            let asked = asked.as_ref().map(Option::as_deref);
            let (shown_lines, named) = ris::runner::shown_lines(reads, &lines, asked, named);
            at.insert(seat.clone(), (path, next, named));
            for shown in shown_lines {
                for part in shown.lines() {
                    // The prefix takes the seat's colour, when styling
                    // is on; the name stays in it either way.
                    let prefix = styling.seat(seat, &format!("{seat:<width$} |"));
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
        if let Some(change) = &change {
            change.wait(None);
        }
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
