use itertools::Itertools;

use super::*;

#[test]
fn every_command_has_one_entry_and_every_reference_resolves() {
    // Mutable by interface: `schemars::SchemaGenerator::subschema_for`
    // takes `&mut self`, so `commands` takes the generator as `&mut`.
    let mut g = SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator();
    let names: Vec<&str> = commands(&mut g).into_iter().map(|(n, _)| n).collect();
    let unique = names.iter().unique().count();
    assert_eq!(unique, names.len(), "a command is listed twice");

    let doc = document();
    let defs = doc["$defs"].as_object().unwrap();
    for name in &names {
        assert!(defs.contains_key(&data_name(name)), "{name}");
    }
    // Every $ref in the document points at a definition in it.
    fn refs(v: &Value) -> Vec<String> {
        match v {
            Value::Object(m) => m
                .get("$ref")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .into_iter()
                .chain(m.values().flat_map(refs))
                .collect(),
            Value::Array(a) => a.iter().flat_map(refs).collect(),
            _ => Vec::new(),
        }
    }
    let found = refs(&doc);
    assert!(!found.is_empty());
    for r in found {
        let name = r.strip_prefix("#/$defs/").unwrap_or_else(|| panic!("{r}"));
        assert!(defs.contains_key(name), "{r} does not resolve");
    }
}

#[test]
fn the_document_is_the_same_each_time_it_is_generated() {
    assert_eq!(text(), text());
}

/// The committed file is what the types generate: a change to any
/// output type that is not regenerated and committed fails here.
#[test]
fn the_committed_schema_is_the_generated_one() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(PATH);
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    let generated = text();
    assert!(
        committed == generated,
        "{PATH} is not what the output types generate{}\n  \
             next: `sh tools/write-schema.sh` (a seat: `ris tool write-schema`), read the diff, and commit it; \
             a key removed, renamed or reshaped there is a new format, not format {JSON_FORMAT}",
        first_difference(&committed, &generated)
    );
}

/// Where `committed` first differs from `generated`, line by line: the
/// line's number and each side's text, or nothing where they agree.
fn first_difference(committed: &str, generated: &str) -> String {
    let (ours, theirs) = (committed.lines(), generated.lines());
    ours.map(Some)
        .chain(std::iter::repeat(None))
        .zip(theirs.map(Some).chain(std::iter::repeat(None)))
        .take_while(|pair| *pair != (None, None))
        .enumerate()
        .find(|(_, (a, b))| a != b)
        .map(|(n, (a, b))| {
            format!(
                ": line {} is {:?} where the types generate {:?}",
                n + 1,
                a.unwrap_or("(the end)"),
                b.unwrap_or("(the end)")
            )
        })
        .unwrap_or_default()
}
