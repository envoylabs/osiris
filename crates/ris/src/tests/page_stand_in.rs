//! What a test of a page's script needs, for every page `ris` draws: the
//! page taken apart into its markup, its document and its script, and
//! the script run in a JavaScript engine against a stand-in for the
//! browser (`dom.js`) and the page's own helpers, so an error in it at
//! run time fails a test.

use std::cell::RefCell;

use boa_engine::{Context, Source};

/// The stand-in for the browser.
const DOM: &str = include_str!("dom.js");

/// The elements of the page's markup that the script can reach: each
/// with an id, and the first of each tag (for `body` and `header`),
/// with its attributes. A small reader of tags, enough for markup that
/// `ris` writes; it is not an HTML parser.
pub(crate) fn elements(markup: &str) -> Vec<serde_json::Value> {
    std::iter::successors(tag(markup), |(_, rest)| tag(rest))
        .filter_map(|(element, _)| element)
        .filter(|e| {
            e["attrs"].get("id").is_some() || matches!(e["tag"].as_str(), Some("body" | "header"))
        })
        .collect()
}

/// The attribute `s` begins with, as its name and value, and what
/// follows it; nothing where the tag ends there.
fn attribute(s: &str) -> Option<((String, serde_json::Value), &str)> {
    let s = s.trim_start();
    if s.starts_with('>') || s.starts_with("/>") || s.is_empty() {
        return None;
    }
    let end = s
        .find(|c: char| c == '=' || c == '>' || c.is_whitespace())
        .unwrap_or(s.len());
    let (name, after_name) = s.split_at(end);
    let (value, rest) = match after_name.strip_prefix("=\"") {
        Some(after) => {
            let close = after.find('"').expect("a closed attribute value");
            (&after[..close], &after[close + 1..])
        }
        None => ("", after_name),
    };
    Some(((name.to_owned(), value.into()), rest))
}

/// What the next `<` of `markup` opens, and what follows it: an element
/// with its attributes, or no element where the `<` opens no tag (a
/// closing tag, a comment). Nothing where `markup` holds no `<`.
fn tag(markup: &str) -> Option<(Option<serde_json::Value>, &str)> {
    let rest = &markup[markup.find('<')? + 1..];
    let name_len = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or(rest.len());
    let (name, after_name) = rest.split_at(name_len);
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Some((None, rest));
    }
    let read: Vec<((String, serde_json::Value), &str)> =
        std::iter::successors(attribute(after_name), |(_, after)| attribute(after)).collect();
    let after = read.last().map_or(after_name, |(_, after)| after);
    let attrs: serde_json::Map<String, serde_json::Value> =
        read.into_iter().map(|(attr, _)| attr).collect();
    Some((
        Some(serde_json::json!({ "tag": name.to_ascii_lowercase(), "attrs": attrs })),
        after,
    ))
}

/// `doc` with what `change` makes of the value at `pointer` in that
/// value's place, for a test that needs a page's document other than as
/// it was made. `pointer` names the place as a JSON pointer does: a `/`
/// before each key of an object or index of a list on the way down. A
/// key the object there lacks is added, its value made from null; an
/// index the list there lacks is a fault of the test.
pub(crate) fn changed(
    doc: &serde_json::Value,
    pointer: &str,
    change: &dyn Fn(&serde_json::Value) -> serde_json::Value,
) -> serde_json::Value {
    let path: Vec<&str> = pointer.split('/').skip(1).collect();
    changed_at(doc, &path, change)
}

/// As [`changed`], with the place as the keys and indexes down to it.
fn changed_at(
    doc: &serde_json::Value,
    path: &[&str],
    change: &dyn Fn(&serde_json::Value) -> serde_json::Value,
) -> serde_json::Value {
    let Some((key, deeper)) = path.split_first() else {
        return change(doc);
    };
    match doc {
        serde_json::Value::Array(items) => {
            let at: usize = key.parse().expect("a list's index");
            assert!(at < items.len(), "the list has no item {at}");
            items
                .iter()
                .enumerate()
                .map(|(i, item)| match i == at {
                    true => changed_at(item, deeper, change),
                    false => item.clone(),
                })
                .collect()
        }
        serde_json::Value::Object(fields) => {
            let made = changed_at(
                fields.get(*key).unwrap_or(&serde_json::Value::Null),
                deeper,
                change,
            );
            serde_json::Value::Object(
                fields
                    .iter()
                    .filter(|(k, _)| k != key)
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .chain([((*key).to_owned(), made)])
                    .collect(),
            )
        }
        other => panic!("{other} has no {key}"),
    }
}

/// `doc` with `value` at `pointer`, as [`changed`] reads a pointer.
pub(crate) fn set(
    doc: &serde_json::Value,
    pointer: &str,
    value: serde_json::Value,
) -> serde_json::Value {
    changed(doc, pointer, &|_| value.clone())
}

/// The object `object` with its key `key` set to `value`: [`set`] for a
/// key of the object itself, which may hold any character.
pub(crate) fn with(
    object: &serde_json::Value,
    key: &str,
    value: serde_json::Value,
) -> serde_json::Value {
    changed_at(object, &[key], &|_| value.clone())
}

/// The page's parts: its markup up to the element with the id
/// `data_id` that holds the document, which it includes, the document
/// as the page embeds it, and the script that draws it (the page's last
/// script element, whatever its tag carries).
pub(crate) fn parts<'a>(html: &'a str, data_id: &str) -> (&'a str, &'a str, &'a str) {
    let open = format!("<script id=\"{data_id}\" type=\"application/json\">");
    let data_at = html.find(&open).expect("the data element");
    let data = &html[data_at + open.len()..];
    let data = &data[..data.find("</script>").unwrap()];
    let script = &html[html.rfind("<script").expect("the page's script")..];
    let script = &script[script.find('>').expect("the script's tag is closed") + 1..];
    let script = &script[..script.find("</script>").unwrap()];
    (&html[..data_at + open.len()], data, script)
}

/// A page whose scripts have run in a JavaScript engine, or the error
/// one threw. A test holds the page as a value and asks it through a
/// shared reference: the engine, which changes as a script runs, is
/// borrowed mutably in `eval` and nowhere else.
// Mutable by interface: `boa_engine::Context::eval` and
// `boa_engine::Context::run_jobs` take the engine through `&mut self`,
// so the page keeps it in a cell.
pub(crate) struct Page(RefCell<Context>);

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
        let build = format!(
            "__build({}, {}, {});",
            serde_json::Value::Array(elements(markup)),
            serde_json::Value::String(data_id.to_owned()),
            serde_json::Value::String(data.to_owned())
        );
        Page::of(&[DOM, helpers, &build, script])
    }

    /// A fresh engine with each of `scripts` run in it, in order, as
    /// [`Page::eval`] runs one: no stand-in for the browser is loaded
    /// unless one of them is it.
    pub(crate) fn of(scripts: &[&str]) -> Result<Page, String> {
        // Mutable by interface: `boa_engine::Context::eval` and
        // `boa_engine::Context::run_jobs` take the engine through
        // `&mut self`, so the page keeps it in a cell.
        let page = Page(RefCell::new(Context::default()));
        scripts.iter().try_for_each(|s| page.eval(s).map(drop))?;
        Ok(page)
    }

    /// What `code` gives, as text (empty where it gives nothing), or the
    /// error it threw, once everything it left waiting on a promise has
    /// run.
    pub(crate) fn eval(&self, code: &str) -> Result<String, String> {
        // Mutable by interface: `boa_engine::Context::eval`,
        // `boa_engine::Context::run_jobs` and
        // `boa_engine::JsValue::to_string` take the engine through a
        // mutable reference.
        let mut engine = self.0.borrow_mut();
        let value = engine
            .eval(Source::from_bytes(code))
            .map_err(|e| e.to_string())?;
        engine.run_jobs().map_err(|e| e.to_string())?;
        if value.is_undefined() {
            return Ok(String::new());
        }
        value
            .to_string(&mut engine)
            .map(|s| s.to_std_string_escaped())
            .map_err(|e| e.to_string())
    }

    /// What the page's helpers say a reader sees (`__state()`).
    pub(crate) fn state(&self) -> serde_json::Value {
        serde_json::from_str(&self.eval("__state()").expect("the page reads back")).unwrap()
    }

    pub(crate) fn act(&self, code: &str) {
        if let Err(e) = self.eval(code) {
            panic!("the page's script threw on `{code}`: {e}");
        }
    }
}
