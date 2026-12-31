use std::collections::BTreeSet;

use super::*;

#[test]
fn the_templates_parse() {
    let c = Config::parse(Config::TEMPLATE).unwrap();
    assert!(c.denylist.is_empty());
    c.check_agent_names().unwrap();
    assert_eq!(c.install, None, "installing is off until configured");
    let on = Config::parse(&reference_example("[install]")).unwrap();
    let install = on.install.expect("the reference's example parses");
    assert_eq!(install.artifact, "target/release/ris");
}

#[test]
fn the_starter_gives_a_lead_a_builder_and_an_auditor_on_one_runner() {
    let c = Config::parse(Config::TEMPLATE).unwrap();
    let seats: Vec<(&str, Role, Option<&str>)> = c
        .agents
        .iter()
        .map(|(name, a)| (name.as_str(), a.role, a.runner.as_deref()))
        .collect();
    assert_eq!(
        seats,
        vec![
            ("heron", Role::Lead, Some("claude")),
            ("rook", Role::Builder, Some("claude")),
            ("wren", Role::Auditor, Some("claude")),
        ]
    );
}

/// The reference for the configuration's keys, `docs/configuration.md`.
fn reference() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/configuration.md"
    ))
    .unwrap()
}

/// The TOML examples the reference gives, each a fenced block.
fn reference_examples() -> Vec<String> {
    reference()
        .split("```toml\n")
        .skip(1)
        .map(|block| block.split("```").next().unwrap().to_owned())
        .collect()
}

/// The reference's example that opens with `header`.
fn reference_example(header: &str) -> String {
    reference_examples()
        .into_iter()
        .find(|block| block.starts_with(header))
        .unwrap_or_else(|| panic!("the reference gives an example of {header}"))
}

/// A configuration with every key the type reads given: each optional
/// value present and each map holding one entry, keyed by the word the
/// reference stands in for such a key (`<seat>`, `<model>`). Written
/// without `..`, so that a field added to any of these types does not
/// compile here until it is given, and so reaches the reference test.
fn every_key_given() -> Config {
    fn one<V>(key: &str, value: V) -> BTreeMap<String, V> {
        BTreeMap::from([(key.to_owned(), value)])
    }
    let seat = AgentConfig {
        role: Role::Builder,
        runner: Some("claude".into()),
        model: Some("m".into()),
        reasoning: Some("high".into()),
        person_setup: Some(false),
        allow_read: vec!["Bash(rg *)".into()],
        allow_write: vec!["Bash(make *)".into()],
        start: false,
        hold_back: one("<window>", crate::hold_back::Percent::parse("90%").unwrap()),
    };
    let price: crate::prices::KindPrices =
        toml::from_str("input = 1\noutput = 1\ncache_read = 1\ncache_write = 1\n").unwrap();
    Config {
        agents: one("<seat>", seat),
        denylist: vec!["x".into()],
        main_line: "main".into(),
        phase_branches: false,
        confirm_empty_denylist: true,
        trailers: false,
        merge_on_close: false,
        runner: RunnerConfig {
            program: "claude".into(),
            allow: one("<list>", vec!["Bash(ls *)".into()]),
            network: vec!["h".into()],
            write: vec!["w".into()],
            quiet_after_seconds: 1,
            check_stuck_multiple: 1,
            preflight: false,
            person_setup: Some(false),
            wait_for_work: false,
            keep_awake: false,
            keep_awake_with: Some("k".into()),
            pass_on_after: PassOnAfter::After(60_000),
        },
        docs_item: false,
        worktrees: DEFAULT_WORKTREES.into(),
        action_check_seconds: 1,
        install: Some(crate::install::InstallConfig {
            build: "b".into(),
            artifact: "a".into(),
            to: "t".into(),
            dir: Some("d".into()),
        }),
        map: MapConfig {
            contracts: vec!["c".into()],
            tests: vec!["t".into()],
            effects: one("<language>", one("<kind>", vec!["e".into()])),
        },
        spot_check: SpotCheckConfig {
            scope: SpotScope::Changeset,
            count: 1,
        },
        reviews: vec![ReviewKind::Code],
        push: PushConfig {
            record: PushRecord::Reflog,
            remote: Some("r".into()),
            branch: Some("b".into()),
        },
        prices: one("<model>", price),
    }
}

/// The key of each value `table` holds, as a dotted path, a table's
/// keys standing for themselves only through the values within them.
fn key_paths(table: &toml::Table) -> BTreeSet<String> {
    table
        .iter()
        .flat_map(|(key, value)| match value {
            toml::Value::Table(inner) => key_paths(inner)
                .into_iter()
                .map(|path| format!("{key}.{path}"))
                .collect(),
            _ => BTreeSet::from([key.clone()]),
        })
        .collect()
}

/// The tables whose keys are the file's own words (a seat's name, a
/// model's), each with the word the reference stands in for those keys.
const KEYED_BY_THE_FILE: &[(&str, &str)] = &[
    ("agents", "<seat>"),
    ("agents.<seat>.hold_back", "<window>"),
    ("runner.allow", "<list>"),
    ("prices", "<model>"),
    ("map.effects", "<language>"),
    ("map.effects.<language>", "<kind>"),
];

/// `path` with each key that is the file's own word replaced by the word
/// the reference stands in for it: `agents.heron.role` is
/// `agents.<seat>.role`.
fn general(path: &str) -> String {
    path.split('.')
        .map(|segment| segment.trim_matches('"'))
        .fold(Vec::<String>::new(), |done, segment| {
            let within = done.join(".");
            let word = KEYED_BY_THE_FILE
                .iter()
                .find(|(table, _)| *table == within)
                .map_or(segment, |(_, word)| word);
            [done, vec![word.to_owned()]].concat()
        })
        .join(".")
}

/// Every key the configuration type reads, as the reference gives it.
fn keys_the_type_reads() -> BTreeSet<String> {
    let toml::Value::Table(given) = toml::Value::try_from(every_key_given()).unwrap() else {
        panic!("a configuration is a table")
    };
    key_paths(&given)
}

/// The reference has an entry, a heading of the key in code, for every
/// key the configuration type reads, and none for a key it does not, so
/// that neither can change without the other.
#[test]
fn the_reference_gives_every_key_the_configuration_reads_and_no_other() {
    let entries: BTreeSet<String> = reference()
        .lines()
        .filter_map(|line| line.strip_prefix("### `")?.strip_suffix('`'))
        .map(str::to_owned)
        .collect();
    let read = keys_the_type_reads();
    assert_eq!(
        read.difference(&entries).collect::<Vec<_>>(),
        Vec::<&String>::new(),
        "keys the type reads that the reference has no entry for"
    );
    assert_eq!(
        entries.difference(&read).collect::<Vec<_>>(),
        Vec::<&String>::new(),
        "entries in the reference for keys the type does not read"
    );
}

/// Each entry of the reference: its key, and the text below its heading.
fn reference_entries() -> Vec<(String, String)> {
    reference()
        .split("\n### `")
        .skip(1)
        .filter_map(|entry| {
            let (key, text) = entry.split_once("`\n")?;
            Some((key.to_owned(), text.split("\n## ").next()?.to_owned()))
        })
        .collect()
}

/// The first span in code on an entry's `Default:` line, as written. None
/// where it has no such line.
fn stated_span(text: &str) -> Option<&str> {
    text.lines()
        .find_map(|line| line.strip_prefix("Default: `"))?
        .split('`')
        .next()
}

/// The default an entry's text states as one value: its stated span, read
/// as TOML. None where it has no such line, or the span is no TOML value.
fn stated_default(text: &str) -> Option<toml::Value> {
    let span = stated_span(text)?;
    toml::from_str::<toml::Table>(&format!("v = {span}"))
        .ok()?
        .get("v")
        .cloned()
}

/// `table` with `value` at the dotted `path`, the tables on the way kept.
fn with_value(table: &toml::Table, path: &[&str], value: toml::Value) -> toml::Table {
    let placed = match path {
        [] => return table.clone(),
        [_] => value,
        [key, rest @ ..] => {
            let inner = match table.get(*key) {
                Some(toml::Value::Table(inner)) => inner.clone(),
                _ => toml::Table::new(),
            };
            toml::Value::Table(with_value(&inner, rest, value))
        }
    };
    table
        .clone()
        .into_iter()
        .chain([(path[0].to_owned(), placed)])
        .collect()
}

/// The entries whose default the reference states in words, or not at
/// all, and so no TOML value can be compared for: a key a file must give
/// (`Required`, and each key of a price or of `[install]`), a key whose
/// default is unset and means something said in words (the tool's own
/// model, the runner's `person_setup`), and a list or table whose default
/// is what ris ships or nothing.
const DEFAULTS_IN_WORDS: &[&str] = &[
    "agents.<seat>.role",
    "agents.<seat>.model",
    "agents.<seat>.person_setup",
    "agents.<seat>.hold_back.<window>",
    "runner.allow.<list>",
    "runner.person_setup",
    "runner.keep_awake_with",
    "push.remote",
    "push.branch",
    "prices.<model>.input",
    "prices.<model>.output",
    "prices.<model>.cache_read",
    "prices.<model>.cache_write",
    "install.build",
    "install.artifact",
    "install.to",
    "install.dir",
    "map.tests",
    "map.effects.<language>.<kind>",
];

/// What the code gives for a seat's key it reads as a value where unset.
type WorkedOut = fn(&AgentConfig) -> String;

/// The entries for a seat's key that the type leaves unset by default, and
/// that the code reads as a value where it is unset, so no TOML value read
/// into the type can be compared for them: each with the value the code
/// works out for a seat that sets it to nothing. The reference writes the
/// value as a bare word.
const DEFAULTS_WORKED_OUT: &[(&str, WorkedOut)] = &[
    ("agents.<seat>.runner", |seat| {
        crate::adapter::named(seat.runner.as_deref())
            .expect("an unset runner gives an adapter")
            .name()
            .to_owned()
    }),
    ("agents.<seat>.reasoning", |seat| {
        seat.reasoning_level().to_owned()
    }),
];

/// Each default the reference states for a key the code works out where
/// it is unset is the one a seat that sets nothing is given, so that
/// changing the default adapter or `DEFAULT_REASONING` and not the
/// reference, or the other way, fails here.
#[test]
fn each_default_the_code_works_out_is_the_one_the_reference_states() {
    let seat: AgentConfig = toml::from_str("role = \"builder\"").unwrap();
    let entries = reference_entries();
    let differing: Vec<String> = DEFAULTS_WORKED_OUT
        .iter()
        .filter_map(|(key, worked_out)| {
            let stated = entries
                .iter()
                .find(|(entry, _)| entry == key)
                .and_then(|(_, text)| stated_span(text));
            let given = worked_out(&seat);
            (stated != Some(given.as_str()))
                .then(|| format!("{key}: the reference says {stated:?}, the code gives {given}"))
        })
        .collect();
    assert_eq!(differing, Vec::<String>::new());
}

/// Each default the reference states as a value is the one the type
/// reads: a file with one seat and that key set to that value reads as
/// `Config::default()` with that seat, so that a default changed in the
/// code and not in the reference, or the other way, fails here.
#[test]
fn each_default_the_reference_states_is_the_one_the_type_reads() {
    let seat: toml::Table = toml::from_str("role = \"builder\"").unwrap();
    let file = toml::Table::from_iter([(
        "agents".to_owned(),
        toml::Value::Table(toml::Table::from_iter([(
            "<seat>".to_owned(),
            toml::Value::Table(seat.clone()),
        )])),
    )]);
    let defaults = Config {
        agents: BTreeMap::from([(
            "<seat>".to_owned(),
            toml::Value::Table(seat).try_into::<AgentConfig>().unwrap(),
        )]),
        ..Config::default()
    };
    let entries = reference_entries();
    let set_aside: Vec<&str> = DEFAULTS_IN_WORDS
        .iter()
        .copied()
        .chain(DEFAULTS_WORKED_OUT.iter().map(|(key, _)| *key))
        .collect();
    let stale: Vec<&&str> = set_aside
        .iter()
        .filter(|key| !entries.iter().any(|(entry, _)| entry == *key))
        .collect();
    assert_eq!(stale, Vec::<&&str>::new(), "listed, with no entry");
    let differing: Vec<String> = entries
        .iter()
        .filter(|(key, _)| !set_aside.contains(&key.as_str()))
        .filter_map(|(key, text)| {
            let Some(value) = stated_default(text) else {
                return Some(format!("{key}: states no default as one TOML value"));
            };
            let path: Vec<&str> = key.split('.').collect();
            match toml::Value::Table(with_value(&file, &path, value.clone())).try_into::<Config>() {
                Ok(read) if read == defaults => None,
                Ok(_) => Some(format!(
                    "{key}: the reference says {value}, the type reads another"
                )),
                Err(e) => Some(format!("{key}: {value} does not read: {e}")),
            }
        })
        .collect();
    assert_eq!(differing, Vec::<String>::new());
}

/// Each example the reference gives is a configuration as it stands.
#[test]
fn the_reference_s_examples_parse() {
    let examples = reference_examples();
    assert!(!examples.is_empty());
    for example in examples {
        Config::parse(&example).unwrap_or_else(|e| panic!("{e}\n{example}"));
    }
}

/// Every key the starter sets is one the type reads, and every table it
/// gives in a comment, for the person to add, is one the type reads.
#[test]
fn every_key_in_the_starter_is_one_the_configuration_reads() {
    let read = keys_the_type_reads();
    let starter: toml::Table = toml::from_str(Config::TEMPLATE).unwrap();
    let set: Vec<String> = key_paths(&starter)
        .iter()
        .map(|path| general(path))
        .filter(|path| !read.contains(path))
        .collect();
    assert_eq!(set, Vec::<String>::new(), "keys the type does not read");
    let commented: Vec<String> = Config::TEMPLATE
        .lines()
        .filter_map(|line| line.strip_prefix("# [")?.split(']').next())
        .map(general)
        .collect();
    assert!(commented.len() >= 5, "{commented:?}");
    let unread: Vec<&String> = commented
        .iter()
        .filter(|table| !read.iter().any(|key| key.starts_with(&format!("{table}."))))
        .collect();
    assert_eq!(
        unread,
        Vec::<&String>::new(),
        "tables the type does not read"
    );
}

/// The starter reads as the configuration with every key at its default,
/// but for the seats it gives.
#[test]
fn the_starter_reads_as_the_defaults_but_for_its_seats() {
    let starter = Config::parse(Config::TEMPLATE).unwrap();
    assert_eq!(
        Config {
            agents: BTreeMap::new(),
            ..starter
        },
        Config::default()
    );
}

/// The starter is short enough to read in a minute, and its first line
/// gives where every key is described. It holds the denylist, the seats,
/// the keys set at their defaults with a line of comment each, and one
/// line for each optional table: about 60 lines. 70 leaves room for a key
/// or two more; a starter that needs more is restating the reference.
#[test]
fn the_starter_is_short_and_points_to_the_reference() {
    let lines = Config::TEMPLATE.lines().count();
    assert!(lines <= 70, "the starter is {lines} lines");
    assert!(
        Config::TEMPLATE
            .lines()
            .next()
            .unwrap()
            .contains("docs/configuration.md")
    );
}

#[test]
fn the_reviews_a_project_asks_for_are_all_three_unless_its_configuration_says_otherwise() {
    // The template writes the line with all three on, and a file without
    // it asks for the same.
    let template = Config::parse(Config::TEMPLATE).unwrap();
    assert_eq!(template.reviews, ReviewKind::ALL);
    assert!(
        Config::TEMPLATE.contains("\nreviews = [\"code\", \"simplify\", \"security\"]\n"),
        "the template states the setting"
    );
    assert_eq!(Config::parse("").unwrap().reviews, ReviewKind::ALL);

    // The words are those `ris audit --review` takes.
    let two = Config::parse("reviews = [\"code\", \"security\"]\n").unwrap();
    assert_eq!(two.reviews, vec![ReviewKind::Code, ReviewKind::Security]);
    assert!(Config::parse("reviews = []\n").unwrap().reviews.is_empty());
    for kind in ReviewKind::ALL {
        let one = Config::parse(&format!("reviews = [\"{}\"]\n", kind.as_str())).unwrap();
        assert_eq!(one.reviews, vec![kind]);
    }

    // The spot check is not one of them: its scope sets it.
    let why = Config::parse("reviews = [\"code\", \"spot_check\"]\n").unwrap_err();
    assert!(
        why.contains("the spot check is set by [spot_check] scope"),
        "{why}"
    );
    assert!(Config::parse("reviews = [\"style\"]\n").is_err());
}

#[test]
fn a_check_runs_after_merges_only_where_its_when_line_says_so() {
    let k = ChecksConfig::parse(
        "[checks.unit]\ncommand = \"true\"\n\n[checks.e2e]\ncommand = \"true\"\nwhen = \"after-merge\"\n",
    )
    .unwrap();
    assert_eq!(k.checks["unit"].when, When::WithTheItem);
    assert_eq!(k.after_merge(), ["e2e"]);
    let named = ["e2e".to_owned(), "unit".to_owned(), "undeclared".to_owned()];
    assert_eq!(
        k.split(&named),
        (
            vec!["unit".to_owned(), "undeclared".to_owned()],
            vec!["e2e".to_owned()]
        )
    );
    // A file with no `when` line leaves every check with the item.
    let today = ChecksConfig::parse("[checks.test]\ncommand = \"true\"\n").unwrap();
    assert!(today.after_merge().is_empty());
    // And a `when` it does not know is an error, not a check left out.
    assert!(ChecksConfig::parse("[checks.x]\ncommand = \"true\"\nwhen = \"later\"\n").is_err());
}

/// An item that lists no checks is held to every declared check; one
/// that lists some is held to those; one that lists none at all is held
/// to no check.
#[test]
fn an_item_naming_no_checks_is_held_to_every_declared_check() {
    let k = ChecksConfig::parse(
        "[checks.build]\ncommand = \"true\"\n\n[checks.test]\ncommand = \"true\"\n",
    )
    .unwrap();
    let ids = |names: &[&str]| -> Vec<ris_core::ids::CheckId> {
        names
            .iter()
            .map(|n| ris_core::ids::CheckId((*n).to_owned()))
            .collect()
    };
    assert_eq!(k.for_item(None), ids(&["build", "test"]));
    assert_eq!(k.for_item(Some(&["test".to_owned()])), ids(&["test"]));
    assert_eq!(k.for_item(Some(&[])), ids(&[]));
}

#[test]
fn a_denylist_filled_in_the_template_takes_effect() {
    let c =
        Config::parse(&Config::TEMPLATE.replace("denylist = []", "denylist = [\"acme\"]")).unwrap();
    assert_eq!(c.policy().denylist_len(), 1);
}

#[test]
fn recording_a_push_is_off_unless_set_and_names_its_branch_whole() {
    assert_eq!(Config::parse("").unwrap().push, PushConfig::default());
    let template = Config::parse(Config::TEMPLATE).unwrap();
    assert_eq!(
        template.push.record,
        PushRecord::Off,
        "the starter leaves it off"
    );
    let on = Config::parse(&reference_example("[push]")).unwrap();
    assert_eq!(on.push.record, PushRecord::Reflog);
    assert_eq!(on.push.remote.as_deref(), Some("origin"));
    assert_eq!(on.push.branch.as_deref(), Some("main"));
    let half = Config::parse("[push]\nrecord = \"reflog\"\nremote = \"origin\"\n");
    assert!(half.unwrap_err().contains("both"));
    assert!(Config::parse("[push]\nrecord = \"on\"\n").is_err());
}

/// A project has no prices unless its configuration gives some, the
/// template included; a model's table gives all four kinds, in US
/// dollars for a million tokens, whole or with a fraction, and a model
/// whose name holds a full stop is written in quotes.
#[test]
fn prices_are_none_unless_given_and_a_model_s_are_given_whole() {
    assert!(Config::parse("").unwrap().prices.is_empty());
    assert!(Config::parse(Config::TEMPLATE).unwrap().prices.is_empty());
    let example = Config::parse(&reference_example("[prices.")).unwrap();
    assert_eq!(
        example.prices.keys().collect::<Vec<_>>(),
        ["model-name"],
        "the reference's example is a table as it stands"
    );
    let given = Config::parse(
        "[prices.\"model-4.5\"]\ninput = 3\noutput = 15.0\ncache_read = 0.3\ncache_write = 3.75\n",
    )
    .unwrap();
    let prices = given.prices["model-4.5"];
    let million = crate::prices::Kinds {
        input: 1_000_000,
        output: 1_000_000,
        cache_read: 1_000_000,
        cache_write: 1_000_000,
    };
    let cost = crate::prices::Kinds {
        input: 3_000_000_000,
        output: 15_000_000_000,
        cache_read: 300_000_000,
        cache_write: 3_750_000_000,
    };
    assert_eq!(prices.of(million), cost);
    // Written back, the table reads as it was given.
    let again = Config::parse(&toml::to_string(&given).unwrap()).unwrap();
    assert_eq!(again.prices, given.prices);
    let short = Config::parse("[prices.m]\ninput = 3\noutput = 15\ncache_read = 0.3\n");
    assert!(short.unwrap_err().contains("cache_write"));
    let below =
        Config::parse("[prices.m]\ninput = -3\noutput = 15\ncache_read = 0\ncache_write = 0\n");
    assert!(below.unwrap_err().contains("nought or more"));
    assert!(
        Config::parse(
            "[prices.m]\ninput = 3\noutput = 15\ncache_read = 0\ncache_write = 0\nreasoning = 1\n"
        )
        .is_err()
    );
}

/// Passing an item on is off unless set; the key takes `off` or a whole
/// number of minutes or hours, and any other word is refused as the
/// configuration is read, saying what it takes.
#[test]
fn passing_an_item_on_is_off_unless_set_and_takes_a_length_in_words() {
    let read = |words: &str| {
        Config::parse(&format!("[runner]\npass_on_after = \"{words}\"\n"))
            .map(|c| c.runner.pass_on_after)
    };
    assert_eq!(
        Config::parse("").unwrap().runner.pass_on_after,
        PassOnAfter::Off
    );
    assert_eq!(
        Config::parse(Config::TEMPLATE)
            .unwrap()
            .runner
            .pass_on_after,
        PassOnAfter::Off,
        "written as off"
    );
    assert_eq!(read("off"), Ok(PassOnAfter::Off));
    assert_eq!(read("30m"), Ok(PassOnAfter::After(30 * 60_000)));
    assert_eq!(read("2h"), Ok(PassOnAfter::After(2 * 3_600_000)));
    for refused in [
        "",
        "on",
        "2",
        "h",
        "2 h",
        "-2h",
        "1.5h",
        "2d",
        "30M",
        "99999999999999999h",
    ] {
        let e = read(refused).expect_err(refused);
        assert!(
            e.contains("it takes `off`, or a whole number of minutes or hours"),
            "{refused}: {e}"
        );
    }
    assert_eq!(PassOnAfter::After(90 * 60_000).words(), "90m");
    assert_eq!(PassOnAfter::After(2 * 3_600_000).words(), "2h");
}

/// Under a length, an item is passed on where the reset is further off
/// than it or not known, and never while off.
#[test]
fn an_item_is_passed_on_past_the_length_or_with_no_reset_known() {
    let hour = 3_600_000;
    let after = PassOnAfter::After(hour);
    assert!(!PassOnAfter::Off.passes_on(None, 0));
    assert!(after.passes_on(None, 0));
    assert!(!after.passes_on(Some(hour), 0));
    assert!(after.passes_on(Some(hour + 1), 0));
    assert!(!after.passes_on(Some(5), 10), "a reset already past");
}

#[test]
fn a_key_in_the_wrong_table_is_an_error() {
    let misplaced = "[agents.wren]\nrole = \"auditor\"\ndenylist = [\"acme\"]\n";
    assert!(Config::parse(misplaced).is_err());
}

/// A binding on the first runner with no model, as `ris seat add` writes
/// one when given no flags.
fn on_claude(role: Role) -> Binding<'static> {
    Binding {
        role,
        runner: "claude",
        model: None,
        reasoning: None,
        person_setup: None,
    }
}

/// A change to a binding: the runner, the model, the reasoning level and
/// the person's setup, each `None` where it is left as it is.
fn change<'a>(
    runner: Option<&'a str>,
    model: Option<Option<&'a str>>,
    reasoning: Option<&'a str>,
) -> Change<'a> {
    Change {
        runner,
        model,
        reasoning,
        ..Change::default()
    }
}

#[test]
fn a_seat_is_appended_with_comments_kept_and_bad_names_refused() {
    let out =
        Config::with_seat(Config::TEMPLATE, "plover", &on_claude(Role::Builder), &[]).unwrap();
    assert!(
        out.starts_with(Config::TEMPLATE.trim_end()),
        "nothing above is rewritten"
    );
    let c = Config::parse(&out).unwrap();
    assert_eq!(c.agents["plover"].role, Role::Builder);
    assert_eq!(c.agents.len(), 4);

    let refused = |name: &str, retired: &[String]| {
        Config::with_seat(Config::TEMPLATE, name, &on_claude(Role::Lead), retired).is_err()
    };
    assert!(refused("heron", &[]), "taken");
    assert!(refused("kite", &["kite".to_owned()]), "retired");
    for bad in ["", "Rook", "two words", "x]\ndenylist = []\n[y", "9lives"] {
        assert!(refused(bad, &[]), "{bad:?}");
    }
    let with_denylist = Config::TEMPLATE.replace("denylist = []", "denylist = [\"examplename\"]");
    assert!(
        Config::with_seat(&with_denylist, "examplename", &on_claude(Role::Lead), &[]).is_err(),
        "denylisted"
    );
}

/// `person` is RIS_AGENT's name for the person and is no seat's: `ris
/// seat add` refuses it, and so does reading a configuration that gives
/// it by hand, which every command does first.
#[test]
fn no_seat_is_called_person_by_command_or_by_hand() {
    let added =
        Config::with_seat(Config::TEMPLATE, "person", &on_claude(Role::Builder), &[]).unwrap_err();
    assert!(added.to_string().contains("cannot be a seat"), "{added}");
    let by_hand = format!("{}\n[agents.person]\nrole = \"lead\"\n", Config::TEMPLATE);
    let read = Config::parse(&by_hand).unwrap_err();
    assert!(read.to_string().contains("cannot be a seat"), "{read}");
}

/// A seat added with a role, an advisor's as a lead's, is read back with
/// that role.
#[test]
fn a_seat_added_with_a_role_is_read_back_with_it() {
    for &role in Role::ALL {
        let out = Config::with_seat(Config::TEMPLATE, "kite", &on_claude(role), &[]).unwrap();
        assert_eq!(Config::parse(&out).unwrap().agents["kite"].role, role);
    }
}

/// Every seat added gives its runner, the first one included, and its
/// model where one is given; a runner no adapter has is refused with the
/// names there are.
#[test]
fn a_seat_is_added_naming_its_runner_and_its_model() {
    let out =
        Config::with_seat(Config::TEMPLATE, "plover", &on_claude(Role::Builder), &[]).unwrap();
    assert!(
        out.ends_with("[agents.plover]\nrole = \"builder\"\nrunner = \"claude\"\n"),
        "{out}"
    );
    let codex = Binding {
        role: Role::Builder,
        runner: "codex",
        model: Some("gpt-5.5"),
        reasoning: None,
        person_setup: None,
    };
    let out = Config::with_seat(Config::TEMPLATE, "finch", &codex, &[]).unwrap();
    assert!(
        out.ends_with(
            "[agents.finch]\nrole = \"builder\"\nrunner = \"codex\"\nmodel = \"gpt-5.5\"\n"
        ),
        "{out}"
    );
    let finch = &Config::parse(&out).unwrap().agents["finch"];
    assert_eq!(finch.runner.as_deref(), Some("codex"));
    assert_eq!(finch.model.as_deref(), Some("gpt-5.5"));

    let unknown = Binding {
        runner: "cursor",
        ..on_claude(Role::Builder)
    };
    let refused = Config::with_seat(Config::TEMPLATE, "kite", &unknown, &[]).unwrap_err();
    assert_eq!(
        refused,
        "no runner adapter is named `cursor`; the runner adapters are: claude, codex"
    );
    assert!(
        Config::with_binding(
            Config::TEMPLATE,
            "heron",
            &change(Some("cursor"), None, None)
        )
        .unwrap_err()
        .contains("the runner adapters are: claude, codex")
    );
}

/// A configuration written by hand, with comments, other tables, a seat
/// with no runner and one with a model, in the order and spacing a
/// person might leave them.
const BY_HAND: &str = "\
# my settings
denylist = [\"acme\"]

[runner]
quiet_after_seconds = 600 # ten minutes

# the lead
[agents.heron]
role = \"lead\"   # runs everything
model = \"claude-opus-5-5\"

# a builder on the other tool
[agents.finch]
role = \"builder\"
runner = \"codex\"

[agents.wren]
role = \"auditor\"
start = false
# end of wren

[map]
contracts = [\"docs/api.md\"]
";

/// Setting a seat's runner or model changes that seat's lines and no
/// other: a key it has is rewritten in place, one it lacks goes after its
/// last key, and taking the model out removes its line.
#[test]
fn setting_a_binding_changes_that_seats_lines_alone() {
    let out = Config::with_binding(
        BY_HAND,
        "finch",
        &change(Some("claude"), Some(Some("claude-opus-5-5")), None),
    )
    .unwrap();
    assert_eq!(
        out,
        BY_HAND.replace(
            "role = \"builder\"\nrunner = \"codex\"\n",
            "role = \"builder\"\nrunner = \"claude\"\nmodel = \"claude-opus-5-5\"\n"
        )
    );
    let out = Config::with_binding(BY_HAND, "heron", &change(None, Some(None), None)).unwrap();
    assert_eq!(out, BY_HAND.replace("model = \"claude-opus-5-5\"\n", ""));
    let out = Config::with_binding(BY_HAND, "wren", &change(Some("codex"), None, None)).unwrap();
    assert_eq!(
        out,
        BY_HAND.replace(
            "start = false\n# end of wren",
            "start = false\nrunner = \"codex\"\n# end of wren"
        )
    );
    // A value is quoted as TOML.
    let out =
        Config::with_binding(BY_HAND, "wren", &change(None, Some(Some("a \"b\"")), None)).unwrap();
    assert_eq!(
        Config::parse(&out).unwrap().agents["wren"].model.as_deref(),
        Some("a \"b\"")
    );
    assert!(
        Config::with_binding(BY_HAND, "kite", &change(Some("codex"), None, None))
            .unwrap_err()
            .contains("kite is not a seat")
    );
}

/// Whether a seat loads the person's setup is written into its binding
/// as a boolean, set like the rest, and read with `[runner]`'s and the
/// default: the seat's own, else `[runner]`'s, else loaded.
#[test]
fn whether_a_seat_loads_the_person_s_setup_is_written_and_set_with_the_binding() {
    let without = Binding {
        person_setup: Some(false),
        ..on_claude(Role::Builder)
    };
    let out = Config::with_seat(Config::TEMPLATE, "plover", &without, &[]).unwrap();
    assert!(
        out.ends_with(
            "[agents.plover]\nrole = \"builder\"\nrunner = \"claude\"\nperson_setup = false\n"
        ),
        "{out}"
    );
    let c = Config::parse(&out).unwrap();
    assert!(!c.runner.loads_person_setup(&c.agents["plover"]));
    assert!(
        c.runner.loads_person_setup(&c.agents["heron"]),
        "loaded by default"
    );

    let on = Change {
        person_setup: Some(true),
        ..Change::default()
    };
    let out = Config::with_binding(BY_HAND, "finch", &on).unwrap();
    assert_eq!(
        out,
        BY_HAND.replace(
            "runner = \"codex\"\n",
            "runner = \"codex\"\nperson_setup = true\n"
        )
    );
    // [runner] decides for every seat whose binding does not say.
    let off_for_all = BY_HAND.replace(
        "quiet_after_seconds = 600 # ten minutes\n",
        "quiet_after_seconds = 600 # ten minutes\nperson_setup = false\n",
    );
    let c = Config::parse(&Config::with_binding(&off_for_all, "finch", &on).unwrap()).unwrap();
    assert!(
        c.runner.loads_person_setup(&c.agents["finch"]),
        "its own wins"
    );
    assert!(!c.runner.loads_person_setup(&c.agents["heron"]));
}

/// A seat's reasoning level is written into its binding and set like its
/// model; a seat whose binding gives none runs at medium.
#[test]
fn a_reasoning_level_is_written_and_set_with_the_binding() {
    let high = Binding {
        reasoning: Some("high"),
        ..on_claude(Role::Builder)
    };
    let out = Config::with_seat(Config::TEMPLATE, "plover", &high, &[]).unwrap();
    assert!(
        out.ends_with(
            "[agents.plover]\nrole = \"builder\"\nrunner = \"claude\"\nreasoning = \"high\"\n"
        ),
        "{out}"
    );
    let c = Config::parse(&out).unwrap();
    assert_eq!(c.agents["plover"].reasoning_level(), "high");
    assert_eq!(c.agents["heron"].reasoning, None);
    assert_eq!(c.agents["heron"].reasoning_level(), "medium");

    let out = Config::with_binding(BY_HAND, "finch", &change(None, None, Some("ultra"))).unwrap();
    assert_eq!(
        out,
        BY_HAND.replace(
            "runner = \"codex\"\n",
            "runner = \"codex\"\nreasoning = \"ultra\"\n"
        )
    );
}

/// A level Claude Code's `--effort` does not take is refused for a seat
/// on it when the configuration is read, listing the levels it takes; a
/// seat on the other tool, whose levels depend on the model, has its
/// level taken as written. A binding that gives none is read as medium,
/// which Claude Code takes.
#[test]
fn a_level_claude_code_does_not_take_is_refused_when_the_config_is_read() {
    let seat = |runner: &str, level: &str| {
        format!(
            "denylist = []\n[agents.rook]\nrole = \"builder\"\nrunner = \"{runner}\"\nreasoning = \"{level}\"\n"
        )
    };
    let refused = Config::parse(&seat("claude", "ultra")).unwrap_err();
    assert_eq!(
        refused,
        "config.toml: seat rook: reasoning `ultra` is not a level the claude runner takes; \
         it takes low, medium, high, xhigh, max"
    );
    // With no runner line the seat is on claude, and checked the same.
    assert!(
        Config::parse("denylist = []\n[agents.rook]\nrole = \"builder\"\nreasoning = \"ultra\"\n")
            .is_err()
    );
    for level in ["low", "medium", "high", "xhigh", "max"] {
        Config::parse(&seat("claude", level)).unwrap();
    }
    let codex = Config::parse(&seat("codex", "ultra")).unwrap();
    assert_eq!(codex.agents["rook"].reasoning_level(), "ultra");
    // Setting a seat's runner to claude while its level is one claude
    // does not take is refused, and the file is not changed.
    let on_codex = seat("codex", "ultra");
    assert!(
        Config::with_binding(&on_codex, "rook", &change(Some("claude"), None, None))
            .unwrap_err()
            .contains("is not a level the claude runner takes")
    );
}

/// A seat written in a form the line edit does not handle is refused,
/// with what to do, rather than changed wrongly: here an inline table.
#[test]
fn a_binding_not_written_as_its_own_table_is_left_to_be_changed_by_hand() {
    let inline = "denylist = []\n[agents]\nrook = { role = \"builder\" }\n";
    let refused =
        Config::with_binding(inline, "rook", &change(Some("codex"), None, None)).unwrap_err();
    assert!(refused.contains("change its runner by hand"), "{refused}");
}

/// Every binding with no runner line gains `runner = "claude"`; one with
/// a runner is left as it is, as is every other line.
#[test]
fn every_binding_naming_no_runner_is_given_the_first() {
    let (out, seats) = Config::with_runners_named(BY_HAND).unwrap();
    assert_eq!(seats, ["heron", "wren"]);
    assert_eq!(
        out,
        BY_HAND
            .replace(
                "model = \"claude-opus-5-5\"\n",
                "model = \"claude-opus-5-5\"\nrunner = \"claude\"\n"
            )
            .replace(
                "start = false\n# end of wren",
                "start = false\nrunner = \"claude\"\n# end of wren"
            )
    );
    let (again, none) = Config::with_runners_named(&out).unwrap();
    assert!(none.is_empty());
    assert_eq!(again, out, "nothing left to give a runner");
}

/// A configuration with no runner lines still loads, and its seats run
/// on the first adapter; the template gives a runner on every seat.
#[test]
fn a_binding_with_no_runner_is_read_as_the_first() {
    let c = Config::parse("denylist = []\n[agents.rook]\nrole = \"builder\"\n").unwrap();
    assert_eq!(c.agents["rook"].runner, None);
    assert_eq!(
        crate::adapter::named(c.agents["rook"].runner.as_deref())
            .unwrap()
            .name(),
        "claude"
    );
    let t = Config::parse(Config::TEMPLATE).unwrap();
    assert!(
        t.agents
            .values()
            .all(|a| a.runner.as_deref() == Some("claude"))
    );
}

/// The starter file's commented `[runner.allow]` lines, with their comment
/// marks taken off as the file says to, list for every seat the commands
/// `READ_COMMANDS` lists, in its order: the template writes them as a
/// literal, so this holds the two in agreement.
#[test]
fn the_templates_read_line_lists_the_read_commands() {
    let on = ["# [runner.allow]", "# read = ", "# write = "]
        .iter()
        .fold(Config::TEMPLATE.to_owned(), |t, line| {
            t.replace(line, &line[2..])
        });
    let c = Config::parse(&on).unwrap();
    assert_eq!(
        c.runner.read_entries(&c.agents["heron"]),
        crate::adapter::READ_COMMANDS
    );
}

/// A configuration with allow lists for every seat, for every writing
/// seat, for a role, and for one seat of each kind.
const LISTS: &str = "\
denylist = []
[runner.allow]
read = [\"Bash(cat *)\"]
write = [\"Bash(make *)\"]
builder = [\"Bash(cargo *)\"]

[agents.rook]
role = \"builder\"
allow_read = [\"Bash(rg *)\"]
allow_write = [\"Bash(npm *)\"]

[agents.finch]
role = \"builder\"

[agents.wren]
role = \"auditor\"
allow_read = [\"Bash(ls *)\"]
";

/// A seat's own entries are its alone; a project-wide read entry is every
/// seat's, and a project-wide write entry every writing seat's; a role's
/// list is that role's. Each entry once.
#[test]
fn each_seat_is_allowed_its_own_lists_and_the_project_wide_ones() {
    let c = Config::parse(LISTS).unwrap();
    let allowed = |seat: &str| c.runner.allowed(&c.agents[seat]);
    assert_eq!(
        allowed("rook"),
        [
            "Bash(cat *)",
            "Bash(make *)",
            "Bash(cargo *)",
            "Bash(rg *)",
            "Bash(npm *)"
        ]
    );
    assert_eq!(
        allowed("finch"),
        ["Bash(cat *)", "Bash(make *)", "Bash(cargo *)"]
    );
    assert_eq!(allowed("wren"), ["Bash(cat *)", "Bash(ls *)"]);
    assert_eq!(
        c.runner.read_entries(&c.agents["rook"]),
        ["Bash(cat *)", "Bash(rg *)"]
    );
    assert_eq!(c.runner.read_entries(&c.agents["finch"]), ["Bash(cat *)"]);
    // With none of the keys, a seat is allowed its role's list alone.
    let t = Config::parse(Config::TEMPLATE).unwrap();
    assert!(t.runner.allowed(&t.agents["heron"]).is_empty());
}

/// A write entry on a seat whose role never writes is refused when the
/// configuration is read, citing the seat.
#[test]
fn a_write_entry_on_a_seat_that_never_writes_is_refused() {
    let refused = Config::parse(&LISTS.replace(
        "allow_read = [\"Bash(ls *)\"]",
        "allow_write = [\"Bash(rm *)\"]",
    ))
    .unwrap_err();
    assert!(
        refused.contains("seat wren is an auditor, which never writes"),
        "{refused}"
    );
}

/// A seat's own lists are changed in its table alone: an entry added
/// goes at the end of its list, one taken out leaves the rest, and a
/// list left empty is taken out. The project-wide lists are changed in
/// `[runner.allow]` alone, which is added where the file has none.
#[test]
fn the_lists_are_changed_one_key_at_a_time() {
    let add = |entries: &[&'static str]| ListChange {
        add: entries.to_vec(),
        remove: Vec::new(),
    };
    let remove = |entries: &[&'static str]| ListChange {
        add: Vec::new(),
        remove: entries.to_vec(),
    };
    let set = |text: &str, seat: &str, read: ListChange<'static>| {
        let change = Change {
            read,
            ..Change::default()
        };
        Config::with_binding(text, seat, &change).unwrap()
    };
    let out = set(BY_HAND, "finch", add(&["Bash(cat *)", "Bash(ls *)"]));
    assert_eq!(
        out,
        BY_HAND.replace(
            "runner = \"codex\"\n",
            "runner = \"codex\"\nallow_read = [\"Bash(cat *)\", \"Bash(ls *)\"]\n"
        )
    );
    let out = set(&out, "finch", remove(&["Bash(cat *)"]));
    assert!(out.contains("allow_read = [\"Bash(ls *)\"]\n"), "{out}");
    let out = set(&out, "finch", remove(&["Bash(ls *)"]));
    assert_eq!(out, BY_HAND, "an empty list is taken out");

    // Project-wide, in a file with no [runner.allow]: the table is added
    // at the end, and nothing above it changes.
    let out =
        Config::with_allowed(BY_HAND, &add(&["Bash(cat *)"]), &ListChange::default()).unwrap();
    assert_eq!(
        out,
        format!(
            "{}\n\n[runner.allow]\nread = [\"Bash(cat *)\"]\n",
            BY_HAND.trim_end()
        )
    );
    let again = Config::with_allowed(&out, &add(&["Bash(rg *)"]), &add(&["Bash(make *)"])).unwrap();
    assert!(
        again.ends_with(
            "[runner.allow]\nread = [\"Bash(cat *)\", \"Bash(rg *)\"]\nwrite = [\"Bash(make *)\"]\n"
        ),
        "{again}"
    );
    let c = Config::parse(&again).unwrap();
    assert_eq!(
        c.runner.allowed(&c.agents["finch"]),
        ["Bash(cat *)", "Bash(rg *)", "Bash(make *)"]
    );
}

#[test]
fn worktrees_default_beside_the_repository_and_can_be_placed() {
    // A root assembled from pieces: a literal absolute path in the
    // tree is refused by the exit scan.
    let root: PathBuf = [std::path::MAIN_SEPARATOR_STR, "w", "proj"]
        .iter()
        .collect();
    let base = root.parent().unwrap();
    let c = Config::parse(Config::TEMPLATE).unwrap();
    assert_eq!(c.worktrees, DEFAULT_WORKTREES);
    assert_eq!(c.worktree_path(&root, "rook"), base.join("proj-rook"));
    assert_eq!(
        Config::default().worktree_path(&root, "rook"),
        base.join("proj-rook"),
        "unset is the default"
    );

    let inside = Config::parse("worktrees = \".seats/{seat}\"\n").unwrap();
    assert_eq!(
        inside.worktree_path(&root, "kite"),
        root.join(".seats").join("kite")
    );
    let elsewhere = Config::parse("worktrees = \"../trees/{repo}/./{seat}\"\n").unwrap();
    assert_eq!(
        elsewhere.worktree_path(&root, "kite"),
        base.join("trees").join("proj").join("kite")
    );
    assert!(
        Config::parse("worktrees = \"../{repo}-shared\"\n").is_err(),
        "every seat would share one path"
    );
}

#[test]
fn a_path_is_shown_relative_without_its_prefix() {
    let root: PathBuf = [std::path::MAIN_SEPARATOR_STR, "w", "proj"]
        .iter()
        .collect();
    let base = root.parent().unwrap();
    assert_eq!(
        relative(&root, &base.join("proj-rook")),
        Path::new("../proj-rook")
    );
    assert_eq!(
        relative(&root, &root.join(".seats/kite")),
        Path::new(".seats/kite")
    );
    assert_eq!(relative(&root, &root), Path::new("."));
    assert_eq!(
        relative(&root, &base.join("a/../trees/x")),
        Path::new("../trees/x")
    );
}

#[test]
fn a_path_is_normalized_without_reading_the_filesystem() {
    let root = std::path::MAIN_SEPARATOR_STR;
    let at_root = |p: &str| normalize(&Path::new(root).join(p));
    assert_eq!(at_root("a/./b/../c"), Path::new(root).join("a/c"));
    // A `..` at the root stays at the root.
    assert_eq!(at_root(".."), Path::new(root));
    assert_eq!(at_root("../a"), Path::new(root).join("a"));
    // A `..` with no name before it is kept, after another one too.
    assert_eq!(normalize(Path::new("../a")), Path::new("../a"));
    assert_eq!(normalize(Path::new("../..")), Path::new("../.."));
    assert_eq!(normalize(Path::new("a/../..")), Path::new(".."));
    assert_eq!(normalize(Path::new("a/..")), Path::new(""));
}

#[test]
fn a_denylisted_agent_name_is_refused() {
    let c = Config::parse(
        "denylist = [\"Example Person\"]\n[agents.\"example person\"]\nrole = \"lead\"\n",
    )
    .unwrap();
    assert!(c.check_agent_names().is_err());
}

/// Each language's convention for its tests is a test file by default,
/// and the source beside it is not.
#[test]
fn the_default_test_patterns_cover_each_languages_convention() {
    let tests = default_map_tests();
    let is_test = |path: &str| tests.iter().any(|t| crate::map::glob(t, path));
    for path in [
        "tests/map.rs",
        "crates/ris/src/tests/map.rs",
        "store/store_test.go",
        "store_test.go",
        "src/app.test.ts",
        "src/ui/button.test.tsx",
        "src/app.spec.ts",
        "web/app.spec.js",
        "src/__tests__/app.ts",
        "test/shop/core_test.clj",
        "src/shop/core_test.cljs",
        "src/shop/wire_test.cljc",
    ] {
        assert!(is_test(path), "{path} is a test file");
    }
    for path in [
        "src/map.rs",
        "store/store.go",
        "store/testdata.go",
        "src/app.ts",
        "src/latest.ts",
        "src/contest.spec-helper.ts",
        "src/shop/core.clj",
        "src/shop/test_util.clj",
    ] {
        assert!(!is_test(path), "{path} is source");
    }
}

#[test]
fn a_seat_is_started_where_the_configuration_has_ris_up_start_it() {
    let c = Config::parse(
        "[agents.kite]\nrole = \"builder\"\n\n[agents.wren]\nrole = \"auditor\"\nstart = false\n",
    )
    .unwrap();
    assert_eq!(
        started(&c.agents, "kite").map(|cfg| cfg.role),
        Some(Role::Builder),
        "start is on unless the seat's table turns it off"
    );
    assert_eq!(
        started(&c.agents, "wren"),
        None,
        "start = false is the person's"
    );
    assert_eq!(started(&c.agents, "heron"), None, "no such seat");
}

#[test]
fn a_threshold_that_is_no_percentage_is_refused_when_the_configuration_is_read() {
    let seat = |value: &str| {
        Config::parse(&format!(
            "[agents.kite]\nrole = \"builder\"\nhold_back = {{ five_hour = {value} }}\n"
        ))
    };
    let read = seat("\"90%\"").unwrap();
    assert_eq!(read.agents["kite"].hold_back["five_hour"].get(), 90);
    for not in ["90", "\"90\"", "\"101%\"", "0.9"] {
        let refused = seat(not).unwrap_err();
        assert!(
            refused.starts_with(CONFIG_FILE) && refused.contains("hold_back"),
            "{not}: {refused}"
        );
    }
    assert!(
        seat("\"ninety%\"")
            .unwrap_err()
            .contains("is not a percentage")
    );
    assert!(
        Config::parse("[agents.kite]\nrole = \"builder\"\n")
            .unwrap()
            .agents["kite"]
            .hold_back
            .is_empty(),
        "with none set, nothing holds the seat back"
    );
}

#[test]
fn a_seats_thresholds_are_set_and_cleared_on_its_lines_alone() {
    let ninety = crate::hold_back::Percent::parse("90%").unwrap();
    let forty = crate::hold_back::Percent::parse("40%").unwrap();
    let set = Change {
        hold_back: vec![("five_hour", ninety), ("seven_day", forty)],
        ..Change::default()
    };
    let out = Config::with_binding(Config::TEMPLATE, "rook", &set).unwrap();
    // The template's comments show the key too, so the seat's own line
    // is looked for at the start of a line.
    assert!(
        out.contains("\nhold_back = { five_hour = \"90%\", seven_day = \"40%\" }\n"),
        "{out}"
    );
    let c = Config::parse(&out).unwrap();
    assert_eq!(c.agents["rook"].hold_back.len(), 2);
    assert!(
        c.agents["heron"].hold_back.is_empty(),
        "another seat's lines stay"
    );
    // One cleared, the other kept; the last cleared takes the key out.
    let clear = |window: &'static str| Change {
        clear_hold_back: vec![window],
        ..Change::default()
    };
    let one = Config::with_binding(&out, "rook", &clear("seven_day")).unwrap();
    assert!(
        one.contains("\nhold_back = { five_hour = \"90%\" }\n"),
        "{one}"
    );
    let none = Config::with_binding(&one, "rook", &clear("five_hour")).unwrap();
    assert_eq!(none, Config::TEMPLATE);
}
