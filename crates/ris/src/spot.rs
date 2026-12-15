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
    let mut seen = BTreeSet::new();
    for pick in l.state.spot_picks.get(&phase).into_iter().flatten() {
        seen.extend(
            recorded(l, *pick)?
                .into_iter()
                .map(|p| (p.path, p.function)),
        );
    }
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
    let mut files = Vec::new();
    for (path, source) in tree {
        let changed = changed.contains(path.as_str());
        if config.scope == SpotScope::Off || (config.scope == SpotScope::Changeset && !changed) {
            continue;
        }
        let Some(parsed) =
            crate::map::language_of(path).and_then(|lang| crate::syntax::parse(lang, path, source))
        else {
            continue;
        };
        let functions: Vec<_> = parsed
            .functions
            .into_iter()
            .filter(|f| !seen.contains(&(path.clone(), f.name.clone())))
            .collect();
        if !functions.is_empty() {
            files.push((path, changed, functions));
        }
    }
    let mut counter = 0u64;
    let mut index = |len: usize| {
        let bytes = Sha256::new()
            .chain_update(seed.to_le_bytes())
            .chain_update(counter.to_le_bytes())
            .finalize();
        counter += 1;
        (u64::from_le_bytes(bytes[..8].try_into().unwrap()) % len as u64) as usize
    };
    let mut places = Vec::new();
    while !files.is_empty() && places.len() < config.count {
        let i = index(files.len());
        let (path, changed, functions) = &mut files[i];
        let f = functions.swap_remove(index(functions.len()));
        places.push(Place {
            path: (*path).clone(),
            changed: *changed,
            function: f.name,
            start: f.start,
            end: f.end,
        });
        if functions.is_empty() {
            files.swap_remove(i);
        }
    }
    places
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
