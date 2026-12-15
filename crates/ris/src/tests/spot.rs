use super::*;
use crate::config::{Config, SpotCheckConfig};

#[test]
fn a_seed_repeats_the_pick_and_a_later_pick_excludes_previous_functions() {
    let tree = BTreeMap::from([
        ("a.rs".into(), "fn one() {}\nfn two() {}\n".into()),
        ("b.rs".into(), "fn three() {}\n".into()),
        ("data.rs".into(), "const N: usize = 0;".into()),
    ]);
    let changed = BTreeSet::from(["a.rs"]);
    let config = SpotCheckConfig {
        scope: SpotScope::Changeset,
        count: 2,
    };
    let first = choose(&tree, &changed, &BTreeSet::new(), &config, 7);
    assert_eq!(first, choose(&tree, &changed, &BTreeSet::new(), &config, 7));
    assert_eq!(first.len(), 2);
    assert_ne!(first[0].function, first[1].function);
    assert!(first.iter().all(|p| p.path == "a.rs" && p.changed));
    let seen = first.into_iter().map(|p| (p.path, p.function)).collect();
    let later = choose(&tree, &changed, &seen, &SpotCheckConfig::default(), 8);
    assert_eq!(later.len(), 1);
    assert_eq!(later[0].function, "three");
}

#[test]
fn configuration_defaults_and_names_the_scopes() {
    let defaults = Config::default().spot_check;
    assert_eq!(defaults.scope, SpotScope::Codebase);
    assert_eq!(defaults.count, 12);
    let err = toml::from_str::<SpotCheckConfig>("scope = 'other'")
        .unwrap_err()
        .to_string();
    for word in ["codebase", "changeset", "off"] {
        assert!(err.contains(word));
    }
}
