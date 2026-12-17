//! Pick files uniformly, then functions uniformly within them, at a single git tip.
use crate::config::SpotScope;
use crate::project::{CliError, Loaded, Project};
use ris_core::event::Structure;
use ris_core::ids::PhaseId;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub function: String,
    pub start: u64,
    pub end: u64,
    pub changed: bool,
}

pub fn recorded(l: &Loaded, pick: u64) -> Result<Vec<Place>, CliError> {
    serde_json::from_str(l.text(pick, "places"))
        .map_err(|_| CliError::Other(format!("locations for spot check {pick} are unavailable")))
}

pub fn draw(p: &Project, l: &Loaded, phase: PhaseId) -> Result<(String, Vec<Place>), CliError> {
    let range = crate::map::range(p, l, Some(phase))?;
    // Tests are tracked source too; the map ordinarily hides them.
    let config = crate::config::MapConfig {
        tests: Vec::new(),
        ..p.config.map.clone()
    };
    let (map, tree) = crate::map::read(&p.work, &config, &BTreeMap::new(), &range)?;
    let changed = map
        .nodes
        .iter()
        .filter(|node| node.status != "unchanged")
        .map(|n| n.path.as_str())
        .collect();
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
    let seed = getrandom::u64()
        .map_err(|e| CliError::Other(format!("cannot seed the spot check: {e}")))?;
    Ok((
        range.tip,
        choose(&tree, &changed, &seen, &p.config.spot_check, seed),
    ))
}

fn choose(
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
