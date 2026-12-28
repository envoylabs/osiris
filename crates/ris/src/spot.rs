//! Pick files uniformly, then functions uniformly within them, at a single git tip.
use crate::config::SpotScope;
use crate::project::{CliError, Loaded, Project};
use ris_core::event::Structure;
use ris_core::ids::PhaseId;
use ris_core::text::Text;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub function: String,
    pub start: u64,
    pub end: u64,
    pub changed: bool,
}

/// The places of a draw as the text its event keeps them in, which
/// [`recorded`] reads back: each place's path and function scanned
/// under the project's policy, as every text that enters the log is,
/// and then the list as a whole.
pub fn to_record(p: &Project, places: &[Place]) -> Result<Text, CliError> {
    places.iter().try_for_each(|place| {
        p.text("path", &place.path)?;
        p.text("function", &place.function)?;
        Ok::<(), CliError>(())
    })?;
    p.text(
        "places",
        &serde_json::to_string(places).expect("place list serializes"),
    )
}

/// The places the draw recorded at `pick` kept, as [`to_record`] wrote
/// them.
pub fn recorded(l: &Loaded, pick: u64) -> Result<Vec<Place>, CliError> {
    serde_json::from_str(l.text(pick, "places"))
        .map_err(|_| CliError::Other(format!("locations for spot check {pick} are unavailable")))
}

/// The numbered `place`, from 1, of the places of `drawn` (`the pick`,
/// `the leap`). Refused where it has no such place.
pub fn place_at<'a>(places: &'a [Place], place: usize, drawn: &str) -> Result<&'a Place, CliError> {
    place
        .checked_sub(1)
        .and_then(|i| places.get(i))
        .ok_or_else(|| CliError::Other(format!("choose a numbered place in {drawn}")))
}

/// The numbered `place` of the places of `drawn` ([`place_at`]), for a
/// finding there. Refused too where the phase changed the place's file
/// and `about` cites no phase item: such a finding bears on the phase's
/// work.
pub fn finding_at<'a>(
    places: &'a [Place],
    place: usize,
    about: Option<ris_core::ids::ItemId>,
    drawn: &str,
) -> Result<&'a Place, CliError> {
    let entry = place_at(places, place, drawn)?;
    if entry.changed && about.is_none() {
        return Err(CliError::Other(
            "a finding in the change set needs --about I-n citing the phase item it bears on"
                .into(),
        ));
    }
    Ok(entry)
}

/// An auditor's spot check of `phase`: the commit drawn at, and the
/// configured number of places, none of them a function an earlier
/// pick of the phase holds.
pub fn draw(p: &Project, l: &Loaded, phase: PhaseId) -> Result<(String, Vec<Place>), CliError> {
    let survey = survey(p, l, phase)?;
    let seen = l
        .state
        .spot_picks
        .get(&phase)
        .into_iter()
        .flatten()
        .map(|pick| recorded(l, *pick))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .map(|p| (p.path, p.function))
        .collect();
    let places = choose(
        &survey.tree,
        &survey.changed(),
        &seen,
        &p.config.spot_check,
        seed()?,
    );
    Ok((survey.tip, places))
}

/// What a draw reads of `phase`: the map of its change set, with the
/// judgements auditors recorded, and the tracked source at its tip.
pub struct Survey {
    pub tip: String,
    pub map: crate::schema::Map,
    pub tree: crate::map::Tree,
}

impl Survey {
    /// The paths of the files the phase changed.
    pub fn changed(&self) -> BTreeSet<&str> {
        self.map
            .nodes
            .iter()
            .filter(|node| node.changed())
            .map(|n| n.path.as_str())
            .collect()
    }
}

/// [`Survey`] of `phase`, read from the project's checkout.
pub fn survey(p: &Project, l: &Loaded, phase: PhaseId) -> Result<Survey, CliError> {
    survey_of(p, l, crate::map::range(p, l, Some(phase))?)
}

/// [`Survey`] of `range`, a phase's or one that ends at an earlier
/// commit of its work, read from the project's checkout.
pub fn survey_of(p: &Project, l: &Loaded, range: crate::map::Range) -> Result<Survey, CliError> {
    // Tests are tracked source too; the map ordinarily hides them.
    let config = crate::config::MapConfig {
        tests: Vec::new(),
        ..p.config.map.clone()
    };
    let judged = crate::map::judgements(l, range.phase);
    let (map, tree) = crate::map::read(&p.work, &config, &judged, &range)?;
    Ok(Survey {
        tip: range.tip,
        map,
        tree,
    })
}

/// A random seed for a draw.
pub fn seed() -> Result<u64, CliError> {
    getrandom::u64().map_err(|e| CliError::Other(format!("cannot seed the draw: {e}")))
}

/// Up to `config.count` places of `tree` in `config.scope`, none of
/// them a function `seen` holds, drawn by the sequence `seed` gives: the
/// same seed gives the same places.
pub fn choose(
    tree: &crate::map::Tree,
    changed: &BTreeSet<&str>,
    seen: &BTreeSet<(String, String)>,
    config: &crate::config::SpotCheckConfig,
    seed: u64,
) -> Vec<Place> {
    let files: Vec<Candidate> = tree
        .iter()
        .filter_map(|(path, source)| {
            let changed = changed.contains(path.as_str());
            let in_scope = match config.scope {
                SpotScope::Off => false,
                SpotScope::Changeset => changed,
                SpotScope::Codebase => true,
            };
            let functions: Vec<_> = in_scope
                .then(|| crate::map::language_of(path))
                .flatten()
                .and_then(|lang| crate::syntax::parse(lang, path, source))?
                .functions
                .into_iter()
                .filter(|f| !seen.contains(&(path.clone(), f.name.clone())))
                .collect();
            (!functions.is_empty()).then_some(Candidate {
                path,
                changed,
                functions,
            })
        })
        .collect();
    (0..config.count)
        .fold(Vec::new(), |taken: Vec<(usize, usize)>, _| {
            match next(&files, &taken, seed) {
                Some(place) => taken.into_iter().chain([place]).collect(),
                None => taken,
            }
        })
        .into_iter()
        .map(|(file, function)| {
            let f = &files[file].functions[function];
            Place {
                path: files[file].path.clone(),
                changed: files[file].changed,
                function: f.name.clone(),
                start: f.start,
                end: f.end,
            }
        })
        .collect()
}

/// A file the draw may pick from, with its functions that no earlier
/// pick of the phase holds.
struct Candidate<'a> {
    path: &'a String,
    changed: bool,
    functions: Vec<crate::syntax::Function>,
}

/// The draw's next place, as the positions of a file and of a function
/// in it: a file drawn evenly from those with a function not yet
/// `taken`, then a function drawn evenly from those of the file. None
/// when every function is taken.
fn next(files: &[Candidate], taken: &[(usize, usize)], seed: u64) -> Option<(usize, usize)> {
    let left = |file: usize| {
        (0..files[file].functions.len()).filter(move |function| !taken.contains(&(file, *function)))
    };
    let open: Vec<usize> = (0..files.len())
        .filter(|file| left(*file).next().is_some())
        .collect();
    // Each place takes two numbers of the seed's sequence.
    let step = 2 * taken.len() as u64;
    let file = *open.get(index(seed, step, open.len())?)?;
    let functions: Vec<usize> = left(file).collect();
    Some((file, functions[index(seed, step + 1, functions.len())?]))
}

/// The `step`th number of the sequence `seed` gives, as a position in
/// a list of `len`. None for an empty list.
fn index(seed: u64, step: u64, len: usize) -> Option<usize> {
    let bytes = Sha256::new()
        .chain_update(seed.to_le_bytes())
        .chain_update(step.to_le_bytes())
        .finalize();
    let number = u64::from_le_bytes(bytes[..8].try_into().expect("a digest has eight bytes"));
    (len > 0).then(|| (number % len as u64) as usize)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Standing {
    Missing,
    Off,
    Done {
        seat: String,
        places: usize,
        items: usize,
    },
}

impl Standing {
    pub fn line(&self) -> String {
        match self {
            Self::Missing => "spot check: missing".into(),
            Self::Off => "spot check: off in configuration".into(),
            Self::Done {
                seat,
                places,
                items,
            } => format!("spot check: done by {seat}, {places} place(s), {items} finding item(s)"),
        }
    }
}

pub fn standing(l: &Loaded, phase: PhaseId) -> Standing {
    if let Some(done) = l
        .state
        .kind_review(phase, ris_core::primitives::ReviewKind::SpotCheck)
    {
        let (places, items) = l.log.iter().take_while(|e| e.seq < done.at).fold(
            (0, 0),
            |(places, items), e| match &e.structure {
                Structure::SpotPicked {
                    phase: p, count, ..
                } if *p == phase => (places + count, items),
                Structure::SpotFinding { phase: p, .. } if *p == phase => (places, items + 1),
                _ => (places, items),
            },
        );
        Standing::Done {
            seat: done.seat.0.clone(),
            places,
            items,
        }
    } else if l.spot_scope == SpotScope::Off {
        Standing::Off
    } else {
        Standing::Missing
    }
}

pub fn totals(l: &Loaded, phase: PhaseId) -> Option<(usize, usize)> {
    let picks = l.state.spot_picks.get(&phase)?;
    let places = picks
        .iter()
        .filter_map(|seq| match &l.event(*seq)?.structure {
            Structure::SpotPicked { count, .. } => Some(count),
            _ => None,
        })
        .sum();
    let items = l
        .log
        .iter()
        .filter(|e| matches!(e.structure, Structure::SpotFinding { phase: p, .. } if p == phase))
        .count();
    Some((places, items))
}
#[cfg(test)]
#[path = "tests/spot.rs"]
mod tests;
