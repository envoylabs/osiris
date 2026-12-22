//! The document a map page embeds, read back out of the page, stated
//! once for the library's tests of the page (`map_fixture.rs`) and the
//! integration tests that read a page `ris map` wrote (`tests/map.rs`).

use serde_json::Value;

/// The document a page embeds.
pub fn embedded(html: &str) -> Value {
    let open = "<script id=\"map-data\" type=\"application/json\">";
    let start = html.find(open).expect("the data element") + open.len();
    let end = start + html[start..].find("</script>").unwrap();
    serde_json::from_str(&html[start..end]).unwrap()
}
