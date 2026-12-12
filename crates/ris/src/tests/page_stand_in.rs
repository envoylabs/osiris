//! What a test of a page's script needs, for every page `ris` draws: the
//! page taken apart into its markup, its document and its script, and
//! the script run in a JavaScript engine against a stand-in for the
//! browser (`dom.js`) and the page's own helpers, so an error in it at
//! run time fails a test.

use boa_engine::{Context, Source};

/// The stand-in for the browser.
const DOM: &str = include_str!("dom.js");

/// The elements of the page's markup that the script can reach: each
/// with an id, and the first of each tag (for `body` and `header`),
/// with its attributes. A small reader of tags, enough for markup that
/// `ris` writes; it is not an HTML parser.
pub(crate) fn elements(markup: &str) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    let mut rest = markup;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let name_len = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or(rest.len());
        let tag = &rest[..name_len];
        if tag.is_empty() || !tag.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        let mut attrs = serde_json::Map::new();
        let mut s = &rest[name_len..];
        loop {
            s = s.trim_start();
            if s.starts_with('>') || s.starts_with("/>") || s.is_empty() {
                break;
            }
            let end = s
                .find(|c: char| c == '=' || c == '>' || c.is_whitespace())
                .unwrap_or(s.len());
            let name = &s[..end];
            s = &s[end..];
            let value = if let Some(after) = s.strip_prefix("=\"") {
                let close = after.find('"').expect("a closed attribute value");
                s = &after[close + 1..];
                &after[..close]
            } else {
                ""
            };
            attrs.insert(name.to_owned(), value.into());
        }
        rest = s;
        out.push(serde_json::json!({ "tag": tag.to_ascii_lowercase(), "attrs": attrs }));
    }
    out.retain(|e| {
        e["attrs"].get("id").is_some() || matches!(e["tag"].as_str(), Some("body" | "header"))
    });
    out
}

/// The page's parts: its markup up to the element with the id
/// `data_id` that holds the document, which it includes, the document
/// as the page embeds it, and the script that draws it (the page's last
/// script element).
pub(crate) fn parts<'a>(html: &'a str, data_id: &str) -> (&'a str, &'a str, &'a str) {
    let open = format!("<script id=\"{data_id}\" type=\"application/json\">");
    let data_at = html.find(&open).expect("the data element");
    let data = &html[data_at + open.len()..];
    let data = &data[..data.find("</script>").unwrap()];
    let script_at = html.rfind("<script>").expect("the page's script") + "<script>".len();
    let script = &html[script_at..];
    let script = &script[..script.find("</script>").unwrap()];
    (&html[..data_at + open.len()], data, script)
}

/// A page whose script has run in the stand-in, or the error it threw.
pub(crate) struct Page(Context);

impl Page {
    /// Build `html`'s markup and document (in the element `data_id`) in
    /// the stand-in, load the page's own helpers `helpers`, then run
    /// `script` in place of the page's.
    pub(crate) fn run(
        html: &str,
        data_id: &str,
        helpers: &str,
        script: &str,
    ) -> Result<Page, String> {
        let (markup, data, _) = parts(html, data_id);
        let mut page = Page(Context::default());
        page.eval(DOM)?;
        page.eval(helpers)?;
        let build = format!(
            "__build({}, {}, {});",
            serde_json::Value::Array(elements(markup)),
            serde_json::Value::String(data_id.to_owned()),
            serde_json::Value::String(data.to_owned())
        );
        page.eval(&build)?;
        page.eval(script)?;
        Ok(page)
    }

    pub(crate) fn eval(&mut self, code: &str) -> Result<String, String> {
        let value = self
            .0
            .eval(Source::from_bytes(code))
            .map_err(|e| e.to_string())?;
        if value.is_undefined() {
            return Ok(String::new());
        }
        value
            .to_string(&mut self.0)
            .map(|s| s.to_std_string_escaped())
            .map_err(|e| e.to_string())
    }

    /// What the page's helpers say a reader sees (`__state()`).
    pub(crate) fn state(&mut self) -> serde_json::Value {
        serde_json::from_str(&self.eval("__state()").expect("the page reads back")).unwrap()
    }

    pub(crate) fn act(&mut self, code: &str) {
        if let Err(e) = self.eval(code) {
            panic!("the page's script threw on `{code}`: {e}");
        }
    }
}
