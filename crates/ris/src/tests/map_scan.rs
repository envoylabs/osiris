//! File trees and outgoing edges from a language scan.

use crate::map::{Scan, Tree};
use std::collections::BTreeMap;

/// `files` as the tree of a tip.
pub(crate) fn tree(files: &[(&str, &str)]) -> Tree {
    files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect()
}

pub(crate) fn edges(scans: &BTreeMap<String, Scan>, from: &str) -> Vec<(String, &'static str)> {
    scans[from].edges.iter().cloned().collect()
}
