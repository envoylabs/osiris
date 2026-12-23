//! `ris logs`: what the seats' agents printed in their latest runs.

use std::collections::BTreeMap;
use std::ops::ControlFlow::{Break, Continue};

use ris::project::{CliError, Loaded, Project};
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
    let used = ris::runner::run_number(&path, seat)
        .and_then(|run| ris::status::run_use(&l, seat, run))
        .map(|u| ris::runner::usage_lines(&u))
        .unwrap_or_default();
    // Each line is printed as it comes when followed.
    let print = |lines: &[String]| {
        if follow {
            for shown in lines {
                emit_line(seat, shown, json);
            }
        }
    };
    print(&used);
    // Subscribed before the first read, so output written between a read
    // and the wait still wakes it.
    let change = follow
        .then(|| ris::wake::Change::watch(&[ris::wake::paths(p), vec![path.clone()]].concat()));
    // One read of the run's file from byte `at` on, `named` being
    // whether the model it names has been shown: the lines to show,
    // whether it has been now, where the next read starts, and whether
    // the run still goes.
    let read = |named: bool, at: usize| -> Result<(Vec<String>, bool, usize, bool), CliError> {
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
        let asked = asked.as_ref().map(Option::as_deref);
        let (shown, named) = ris::runner::shown_lines(reads, &lines, asked, named);
        Ok((shown, named, next, running))
    };
    let ended =
        std::iter::repeat(()).try_fold((false, 0, used), |(named, at, all), ()| {
            match read(named, at) {
                Err(e) => Break(Err(e)),
                Ok((shown, named, at, running)) => {
                    print(&shown);
                    let all = [all, shown].concat();
                    if !running {
                        return Break(Ok(all));
                    }
                    if let Some(change) = &change {
                        change.wait(None);
                    }
                    Continue((named, at, all))
                }
            }
        });
    let all: Vec<String> = match ended {
        Break(all) => all?,
        Continue(_) => unreachable!("the fold over an endless run of reads ends only by a break"),
    };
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
    let seats: Vec<String> = p.config.agents.keys().cloned().collect();
    let width = seats.iter().map(|s| s.len()).max().unwrap_or(0);
    let change = follow.then(|| ris::wake::Change::of(p));
    // Carried from one pass over the seats to the next: where each
    // seat's reading has got to, and every line read so far.
    let start: (BTreeMap<String, ReadTo>, Vec<SeatLine>) = (BTreeMap::new(), Vec::new());
    let ended = std::iter::repeat(()).try_fold(start, |(at, all), ()| {
        // As for one seat: who is running is read before the files.
        // The log also says which tool wrote each seat's run.
        let l = match p.load() {
            Ok(l) => l,
            Err(e) => return Break(Err(e)),
        };
        let running = |seat: &String| l.state.running.contains_key(&AgentName(seat.clone()));
        let read: Vec<(String, ReadTo, Vec<SeatLine>)> = seats
            .iter()
            .filter_map(|seat| {
                let live = follow && running(seat);
                let was = at.get(seat);
                // The prefix takes the seat's colour, when styling
                // is on; the name stays in it either way.
                let prefix = styling.seat(seat, &format!("{seat:<width$} |"));
                let (to, lines) = seat_read(p, &l, seat, &prefix, live, was, change.as_ref())?;
                Some((seat.clone(), to, lines))
            })
            .collect();
        if follow {
            for (line, prefixed) in read.iter().flat_map(|(_, _, lines)| lines) {
                if json {
                    emit(&render::envelope(&schema::Logs::Line(line.clone())).to_string());
                } else {
                    emit(prefixed);
                }
            }
        }
        let (places, lines): (Vec<(String, ReadTo)>, Vec<Vec<SeatLine>>) = read
            .into_iter()
            .map(|(seat, to, lines)| ((seat, to), lines))
            .unzip();
        let all: Vec<SeatLine> = all.into_iter().chain(lines.into_iter().flatten()).collect();
        if !follow || !seats.iter().any(running) {
            return Break(Ok(all));
        }
        if let Some(change) = &change {
            change.wait(None);
        }
        Continue((at.into_iter().chain(places).collect(), all))
    });
    let all = match ended {
        Break(all) => all?,
        Continue(_) => unreachable!("the fold over an endless run of passes ends only by a break"),
    };
    if follow {
        return Ok(Output::stream::<schema::Logs>(String::new(), &[]));
    }
    if all.is_empty() {
        return Ok(Output::of(
            "no seat has run yet\n  next: `ris up`".to_owned(),
            &schema::Logs::All { lines: Vec::new() },
        ));
    }
    let (lines, text): (Vec<schema::SeatLine>, Vec<String>) = all.into_iter().unzip();
    Ok(Output::of(text.join("\n"), &schema::Logs::All { lines }))
}

/// Where the reading of a seat's run has got to: the run file being
/// read, how far, and whether the model its output names has been shown
/// at its top.
type ReadTo = (std::path::PathBuf, usize, bool);

/// A line of a seat's run, as data and as text with the seat's prefix.
type SeatLine = (schema::SeatLine, String);

/// One read of the latest run of `seat`, from where its reading `was`
/// left where that was in the same file: where it has got to, and the
/// lines read, each behind `prefix`, the seat's name as its lines carry it.
/// `live` is whether the run still goes, so that a last line without a
/// newline is left for the next read. Nothing where the seat has no run
/// or its file cannot be read. The file is followed by `change`.
fn seat_read(
    p: &Project,
    l: &Loaded,
    seat: &str,
    prefix: &str,
    live: bool,
    was: Option<&ReadTo>,
    change: Option<&ris::wake::Change>,
) -> Option<(ReadTo, Vec<SeatLine>)> {
    let dir = p.runs_dir();
    let path = ris::runner::latest_run(&dir, seat)?;
    // Followed before it is read, at every read, so output
    // written after the read wakes the wait.
    if let Some(change) = change {
        change.follow(&path);
    }
    let (from, named) = match was {
        Some((read, n, named)) if *read == path => (*n, *named),
        _ => (0, false),
    };
    let file = std::fs::read_to_string(&path).ok()?;
    let (lines, next) = ris::runner::lines_from(&file, from, !live);
    let reads = ris::status::reads_latest(l, &dir, seat, &p.config.agents[seat]);
    let asked = ris::status::run_asked(l, &path, seat);
    let asked = asked.as_ref().map(Option::as_deref);
    let (shown, named) = ris::runner::shown_lines(reads, &lines, asked, named);
    let lines = shown
        .iter()
        .flat_map(|shown| shown.lines())
        .map(|part| {
            let line = schema::SeatLine {
                seat: seat.to_owned(),
                line: part.to_owned(),
            };
            (line, format!("{prefix} {part}"))
        })
        .collect();
    Some(((path, next, named), lines))
}
