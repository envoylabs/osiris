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
fn a_draw_past_the_functions_there_are_gives_each_once_and_none_where_off() {
    let tree = BTreeMap::from([
        ("a.rs".into(), "fn one() {}\nfn two() {}\n".into()),
        ("b.rs".into(), "fn three() {}\n".into()),
    ]);
    let changed = BTreeSet::from(["a.rs"]);
    let draw = |scope, seed| {
        let config = SpotCheckConfig { scope, count: 12 };
        choose(&tree, &changed, &BTreeSet::new(), &config, seed)
    };
    for seed in 0..32 {
        let names: BTreeSet<_> = draw(SpotScope::Codebase, seed)
            .into_iter()
            .map(|p| (p.path, p.function, p.changed))
            .collect();
        let all = [
            ("a.rs", "one", true),
            ("a.rs", "two", true),
            ("b.rs", "three", false),
        ]
        .map(|(path, function, changed)| (path.to_owned(), function.to_owned(), changed));
        assert_eq!(names, BTreeSet::from(all));
        assert_eq!(draw(SpotScope::Codebase, seed).len(), 3);
        assert!(draw(SpotScope::Off, seed).is_empty());
    }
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
