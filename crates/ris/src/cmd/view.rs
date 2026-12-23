//! Reading the work: `ris show` and `ris summary`.

use ris::project::{Appended, CliError, Project};
use ris::render::{self, Output};
use ris::schema;
use ris::style::Styling;
use ris_core::ids::{Actor, ItemId, PhaseId};

use super::action::{close_checked, lines};

pub(crate) fn metrics(p: &Project, id: Option<&str>) -> Result<Output, CliError> {
    let l = p.load()?;
    if let Some(item) = id.and_then(|s| s.parse::<ItemId>().ok()) {
        let record = l
            .state
            .items
            .get(&item)
            .ok_or_else(|| CliError::Other(format!("no item {item}")))?;
        return Ok(render::metrics::item(&l, record));
    }
    let phase = match id {
        Some(s) => s
            .parse::<PhaseId>()
            .map_err(|_| CliError::Other(format!("use an item or phase id, got {s}")))?,
        None => *l
            .state
            .phases
            .keys()
            .next_back()
            .ok_or_else(|| CliError::Other("no phase has opened".into()))?,
    };
    if !l.state.phases.contains_key(&phase) {
        return Err(CliError::Other(format!("no phase {phase}")));
    }
    Ok(render::metrics::phase(&l, phase))
}

/// `ris show <id>`: one record in full, as `actor` reads it, or one
/// piece of evidence. A record is written with `styling`.
pub(crate) fn show(
    p: &Project,
    actor: &Actor,
    id: &str,
    styling: Styling,
) -> Result<Output, CliError> {
    // Evidence: E-<hex> or E<hex>, the full hash or a unique
    // prefix of at least 8 characters. The stored output is
    // printed as it is.
    let hex = id
        .strip_prefix(['E', 'e'])
        .map(|r| r.strip_prefix('-').unwrap_or(r))
        .filter(|h| h.len() >= 8 && h.chars().all(|c| c.is_ascii_hexdigit()));
    match hex {
        Some(hex) => show_evidence(p, &hex.to_ascii_lowercase()),
        None => render::show(&p.load()?, id, actor, styling).map_err(CliError::Other),
    }
}

/// `ris show E-<hex>`: one piece of evidence, by full hash or a unique
/// prefix. Content-addressed, so the bytes are checked against the id.
fn show_evidence(p: &Project, hex: &str) -> Result<Output, CliError> {
    let dir = p.root.join(ris::project::DIR).join("evidence");
    let matches: Vec<String> = std::fs::read_dir(&dir)?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with(hex))
        .collect();
    let name = match matches.as_slice() {
        [one] => one,
        [] => return Err(CliError::Other(format!("no evidence E-{hex}"))),
        many => {
            return Err(CliError::Other(format!(
                "E-{hex} matches {} pieces of evidence; give more of the hash",
                many.len()
            )));
        }
    };
    let bytes = std::fs::read(dir.join(name))?;
    if ris::evidence::EvidenceStore::id_of(&bytes).to_string() != format!("E-{name}") {
        return Err(CliError::Other(format!(
            "evidence E-{name} does not match its hash; it was changed after it was stored"
        )));
    }
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(Output::of(
        text.trim_end().to_owned(),
        &schema::Show::Evidence(schema::EvidenceContent {
            evidence: format!("E-{name}"),
            content: text.clone(),
        }),
    ))
}

/// `ris summary`: one picture of the open phase, or with `all` of
/// every phase's work. The person's runs the checks of their open
/// actions first.
pub(crate) fn summary(
    p: &Project,
    actor: &Actor,
    all: bool,
    styling: Styling,
) -> Result<Output, CliError> {
    let (runs, appended) = close_checked(p, &Appended::none(), actor)?;
    summary_with(p, &appended, actor, all, lines(runs), styling)
}

/// The summary as the work stands, with `closed` the lines of the
/// person actions whose checks have just closed them, in a process that
/// has appended `appended`, written with `styling`.
pub(crate) fn summary_with(
    p: &Project,
    appended: &Appended,
    actor: &Actor,
    all: bool,
    closed: Vec<String>,
    styling: Styling,
) -> Result<Output, CliError> {
    let l = p.load_after(appended)?;
    Ok(render::summary(
        &l,
        actor,
        all,
        closed,
        ris::status::reads(p, &l),
        styling,
    ))
}

#[cfg(test)]
#[path = "tests/view.rs"]
mod tests;
