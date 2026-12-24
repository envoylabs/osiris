use serde_json::Value;

/// The top-level keys of a JSON object, in order.
pub(crate) fn keys(v: &Value) -> Vec<&str> {
    v.as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect()
}
