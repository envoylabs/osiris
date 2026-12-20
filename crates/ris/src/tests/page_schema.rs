//! The committed schema of the `--json` contract, with every object
//! closed, and a page's document held to it. The schema leaves objects
//! open, so that a client holding an older copy accepts a newer `ris`
//! of the same format; here the copy is this build's own, so a key the
//! schema does not name is a key some output has and no type declares,
//! and validation fails on it.
//!
//! The library's tests and the process tests (`tests/common`) both
//! read the schema through this file, so the closing is stated once.

use serde_json::{Map, Value, json};

/// The committed schema, read from the repository, with every object
/// closed.
pub(crate) fn closed_schema() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/json.schema.json");
    let text = std::fs::read_to_string(path).expect("the committed schema");
    closed(serde_json::from_str(&text).expect("the schema is JSON"))
}

/// `v` with every object schema that names properties and says nothing
/// of others given `additionalProperties: false`.
fn closed(v: Value) -> Value {
    match v {
        Value::Object(map) => {
            let shut = map.get("properties").is_some_and(Value::is_object)
                && !map.contains_key("additionalProperties");
            let map: Map<String, Value> = map
                .into_iter()
                .map(|(key, value)| (key, closed(value)))
                .chain(shut.then(|| ("additionalProperties".to_owned(), json!(false))))
                .collect();
            Value::Object(map)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(closed).collect()),
        other => other,
    }
}

/// What does not fit `schema` in `instance`, one line for each.
pub(crate) fn errors(schema: &Value, instance: &Value) -> Vec<String> {
    let validator = jsonschema::validator_for(schema).expect("the schema compiles");
    validator
        .iter_errors(instance)
        .map(|e| format!("at {}: {e}", e.instance_path()))
        .collect()
}

/// What does not fit `$defs.<def>` of `schema` in `instance`.
pub(crate) fn misfits(schema: &Value, def: &str, instance: &Value) -> Vec<String> {
    let def = json!({
        "$schema": schema["$schema"],
        "$ref": format!("#/$defs/{def}"),
        "$defs": schema["$defs"],
    });
    errors(&def, instance)
}

/// Hold `document` to `$defs.<def>` of `schema`, a closed schema.
/// Panics, naming what does not fit, when it does not.
fn validate_in(schema: &Value, def: &str, document: &Value) {
    let said = misfits(schema, def, document);
    assert!(
        said.is_empty(),
        "not {def} of the schema:\n  {}\n{document:#}",
        said.join("\n  ")
    );
}

/// Hold the document a page draws to `page.<page>` of `schema`.
pub(crate) fn validate_page_in(schema: &Value, page: &str, document: &Value) {
    validate_in(schema, &format!("page.{page}"), document)
}

/// [`validate_page_in`] the committed schema, closed.
pub(crate) fn validate_page(page: &str, document: &Value) {
    validate_page_in(&closed_schema(), page, document)
}

/// Hold the data of the command `command` (as the schema names it,
/// such as `summary` or `phase open`) to the committed schema, closed.
pub(crate) fn validate_data(command: &str, data: &Value) {
    validate_in(
        &closed_schema(),
        &format!("data.{}", command.replace(' ', "_")),
        data,
    )
}
