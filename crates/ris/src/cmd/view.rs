//! Reading the work: `ris show` and `ris summary`.

use ris::project::{CliError, Project};
use ris::render::{self, Output};
use ris::schema;
use ris_core::ids::{Actor, AgentName};

use super::action::close_checked;
use super::seat::run_alive;

/// `ris show <id>`: one record in full, or one piece of evidence.
pub(crate) fn show(p: &Project, id: &str) -> Result<Output, CliError> {
    // Evidence: E-<hex> or E<hex>, the full hash or a unique
    // prefix of at least 8 characters. The stored output is
    // printed as it is.
    let hex = id
        .strip_prefix(['E', 'e'])
        .map(|r| r.strip_prefix('-').unwrap_or(r))
        .filter(|h| h.len() >= 8 && h.chars().all(|c| c.is_ascii_hexdigit()));
    match hex {
        Some(hex) => show_evidence(p, &hex.to_ascii_lowercase()),
        None => render::show(&p.load()?, id).map_err(CliError::Other),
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
pub(crate) fn summary(p: &mut Project, actor: &Actor, all: bool) -> Result<Output, CliError> {
    let closed = close_checked(p, actor)?;
    summary_with(p, actor, all, closed)
}

/// The summary as the work stands, with `closed` the lines of the
/// person actions whose checks have just closed them.
pub(crate) fn summary_with(
    p: &Project,
    actor: &Actor,
    all: bool,
    closed: Vec<String>,
) -> Result<Output, CliError> {
    let l = p.load()?;
    // A run whose process is gone stays in the log as running
    // until `ris up` clears it; it is not counted here.
    let running: Vec<AgentName> = l
        .state
        .running
        .keys()
        .filter(|seat| run_alive(p, &seat.0))
        .cloned()
        .collect();
    let seats = ris::status::summary_seats(p, &l, &|seat| run_alive(p, seat));
    // As the close reads it: the review stands at the tip now.
    let reviewed = ris::review::stands(&l, ris::review::tip(p, &l).as_ref());
    Ok(render::summary(
        &l, actor, all, closed, &running, seats, reviewed,
    ))
}
