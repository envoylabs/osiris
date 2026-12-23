use super::*;

/// The coloured spans of a file's lines, by definitions loaded for the
/// call.
fn tokens(path: &str, text: &str) -> Option<Vec<Vec<Span>>> {
    Syntaxes::load().tokens(path, text)
}

/// The coloured text of each line of a file, with its kind: what the
/// spans cover, cut from the line as the page cuts it, by UTF-16 code
/// units.
fn coloured(path: &str, text: &str) -> Vec<Vec<(String, TokenKind)>> {
    let lines: Vec<&str> = text.lines().collect();
    tokens(path, text)
        .unwrap_or_else(|| panic!("no syntax definition for {path}"))
        .iter()
        .zip(lines)
        .map(|(spans, line)| {
            let units: Vec<u16> = line.encode_utf16().collect();
            spans
                .iter()
                .map(|(from, to, kind)| {
                    let cut = &units[*from as usize..*to as usize];
                    (String::from_utf16(cut).unwrap(), *kind)
                })
                .collect()
        })
        .collect()
}

/// That `file`'s text holds each of `want` as a coloured span of that
/// kind, somewhere in it.
fn holds(path: &str, text: &str, want: &[(&str, TokenKind)]) {
    let all: Vec<(String, TokenKind)> = coloured(path, text).into_iter().flatten().collect();
    for (word, kind) in want {
        assert!(
            all.iter().any(|(w, k)| w == word && k == kind),
            "{path}: {word:?} is not a {kind:?} in {all:?}"
        );
    }
}

use TokenKind::{Comment, Function, Keyword, Number, String as Str, Type};

#[test]
fn rust_is_coloured() {
    holds(
        "src/a.rs",
        "// a note\npub struct Seat;\nfn count(n: u32) -> u32 {\n    let s = \"held\";\n    n + 42\n}\n",
        &[
            ("// a note", Comment),
            ("pub", Keyword),
            ("Seat", Type),
            ("fn", Keyword),
            ("count", Function),
            ("let", Keyword),
            ("\"held\"", Str),
            ("42", Number),
        ],
    );
}

#[test]
fn typescript_and_tsx_are_coloured() {
    let text = "// a note\ninterface Seat { name: string }\nexport function count(n: number): number {\n  const s = \"held\";\n  return n + 42;\n}\n";
    let want = [
        ("// a note", Comment),
        ("Seat", Type),
        ("export", Keyword),
        ("function", Keyword),
        ("count", Function),
        ("const", Keyword),
        ("\"held\"", Str),
        ("return", Keyword),
        ("42", Number),
    ];
    holds("web/a.ts", text, &want);
    holds("web/a.tsx", text, &want);
    holds(
        "web/b.tsx",
        "export const Row = () => <div className=\"row\">{count(1)}</div>;\n",
        &[("export", Keyword), ("\"row\"", Str), ("1", Number)],
    );
}

#[test]
fn go_is_coloured() {
    holds(
        "cmd/a.go",
        "package main\n\n// a note\ntype Seat struct{}\n\nfunc count(n int) int {\n\ts := \"held\"\n\t_ = s\n\treturn n + 42\n}\n",
        &[
            ("package", Keyword),
            ("// a note", Comment),
            ("type", Keyword),
            ("Seat", Type),
            ("func", Keyword),
            ("count", Function),
            ("\"held\"", Str),
            ("return", Keyword),
            ("42", Number),
        ],
    );
}

#[test]
fn clojure_is_coloured() {
    holds(
        "src/a.clj",
        "; a note\n(defn count-up [n]\n  (str \"held\" (+ n 42)))\n",
        &[
            ("; a note", Comment),
            ("defn", Keyword),
            ("count-up", Function),
            ("\"held\"", Str),
            ("42", Number),
        ],
    );
}

#[test]
fn python_is_coloured() {
    holds(
        "tools/a.py",
        "# a note\nclass Seat:\n    def count(self, n):\n        s = \"held\"\n        return n + 42\n",
        &[
            ("# a note", Comment),
            ("class", Keyword),
            ("Seat", Type),
            ("def", Keyword),
            ("count", Function),
            ("\"held\"", Str),
            ("return", Keyword),
            ("42", Number),
        ],
    );
}

#[test]
fn toml_is_coloured() {
    holds(
        "Cargo.toml",
        "# a note\n[package]\nname = \"ris\"\nwidth = 42\nlocal = true\n",
        &[
            ("# a note", Comment),
            ("\"ris\"", Str),
            ("42", Number),
            ("true", Keyword),
        ],
    );
}

/// A comment or a string that spans lines is one on every line it
/// covers, which is why a file is read whole: the middle line alone
/// would read as code.
#[test]
fn a_comment_or_string_that_spans_lines_is_coloured_on_each() {
    let lines = coloured(
        "src/a.rs",
        "/* it starts\n   let x = 1;\n   and ends */\nlet s = \"one\n  fn two\n  three\";\n",
    );
    assert_eq!(lines[0], [("/* it starts".to_owned(), Comment)]);
    assert_eq!(lines[1], [("   let x = 1;".to_owned(), Comment)]);
    assert_eq!(lines[2], [("   and ends */".to_owned(), Comment)]);
    assert_eq!(lines[4], [("  fn two".to_owned(), Str)]);
    assert_eq!(lines[5][0], ("  three\"".to_owned(), Str));
    // The same middle line read on its own is code.
    assert_eq!(
        coloured("src/a.rs", "   let x = 1;\n")[0],
        [("let".to_owned(), Keyword), ("1".to_owned(), Number)]
    );
}

/// The page cuts a line by UTF-16 code units, so a span after a
/// character outside the basic plane, or one of several bytes, is
/// counted as the page counts it.
#[test]
fn spans_are_counted_as_the_page_counts_a_line() {
    let text = "let s = \"caf\u{e9} \u{1f600}\"; // fin\n";
    let spans = &tokens("src/a.rs", text).unwrap()[0];
    // `"café 😀"` is nine code units from the eighth: the face is two.
    assert!(spans.contains(&(8, 17, Str)), "{spans:?}");
    assert!(spans.contains(&(19, 25, Comment)), "{spans:?}");
    assert_eq!(coloured("src/a.rs", text)[0][2].0, "// fin");
}

/// One entry a line, in order, an empty one for a line with nothing
/// coloured; and the line's end is not part of any span.
#[test]
fn every_line_has_an_entry_and_no_span_runs_past_its_line() {
    let text = "fn a() {\n\n    x\n}\r\n// last, with no newline";
    let lines = tokens("src/a.rs", text).unwrap();
    assert_eq!(lines.len(), 5);
    assert!(lines[1].is_empty());
    assert!(lines[2].is_empty(), "{:?}", lines[2]);
    for (spans, line) in lines.iter().zip(text.lines()) {
        for (from, to, _) in spans {
            assert!(from < to && *to as usize <= line.encode_utf16().count());
        }
    }
    assert_eq!(lines[4], [(0, 24, Comment)]);
}

/// A file's language is found from its name; one the definitions do
/// not know gives nothing, and the page draws it as it is.
#[test]
fn a_file_of_no_known_language_is_not_coloured() {
    assert_eq!(tokens("notes/a.unknown-kind", "let x = 1;\n"), None);
    assert_eq!(tokens("LICENSE-OF-NO-KIND", "let x = 1;\n"), None);
    let syntaxes = Syntaxes::load();
    assert!(!syntaxes.known("a.unknown-kind"));
    // By the whole name, and by what follows the last dot.
    for path in ["Makefile", "deep/in/Makefile", "a.b.rs", "x.kt", "x.swift"] {
        assert!(syntaxes.known(path), "{path}");
    }
}

/// The lines of a diff the page draws: the removed ones by their old
/// numbers, the added and unchanged ones by their new numbers, over
/// every hunk, with the file header and git's remark left out.
#[test]
fn a_diff_s_drawn_lines_are_numbered_on_the_side_they_are_from() {
    let diff = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n\
                @@ -1,3 +1,3 @@\n keep\n-old\n+new\n same\n\
                @@ -10 +10,2 @@ fn x() {\n-ten\n+ten\n+eleven\n\\ No newline at end of file\n";
    let (old, new) = drawn(diff);
    assert_eq!(old.into_iter().collect::<Vec<_>>(), [2, 10]);
    assert_eq!(new.into_iter().collect::<Vec<_>>(), [1, 2, 3, 10, 11]);
    assert_eq!(drawn("Binary files a/x and b/x differ\n").1.len(), 0);
}

/// The document's colours: a removed line is coloured as the old file
/// reads there and every other line as the new file does, a function
/// the calls view shows is coloured though its file has no diff, and a
/// file of no known language or with nothing coloured is left out.
#[test]
fn a_map_s_colours_are_each_side_s_own_and_only_for_lines_drawn() {
    let tree = |files: &[(&str, &str)]| -> BTreeMap<String, String> {
        files
            .iter()
            .map(|(p, t)| ((*p).to_owned(), (*t).to_owned()))
            .collect()
    };
    // Line 2 was inside a comment at the base and is code at the tip.
    let old = tree(&[("src/a.rs", "/* was\nlet x = 1;\n*/\n")]);
    let new = tree(&[
        ("src/a.rs", "fn a() {\nlet x = 1;\n}\n"),
        ("src/b.rs", "\n\nfn b() {\n    2\n}\nfn unseen() {}\n"),
        ("notes.unknown-kind", "let x = 1;\n"),
        ("src/plain.rs", "x\n"),
    ]);
    let range = crate::map::Range {
        phase: None,
        base: Some("base".to_owned()),
        tip: "tip".to_owned(),
        tip_ref: "HEAD".to_owned(),
    };
    let empty = crate::map::document(
        &range,
        &[],
        &BTreeMap::new(),
        &BTreeMap::new(),
        &crate::config::MapConfig::default(),
        &BTreeMap::new(),
    );
    let diffs = [
        (
            "src/a.rs",
            "@@ -1,3 +1,3 @@\n-/* was\n-let x = 1;\n-*/\n+fn a() {\n+let x = 1;\n+}\n",
        ),
        ("notes.unknown-kind", "@@ -0,0 +1 @@\n+let x = 1;\n"),
        ("src/plain.rs", "@@ -0,0 +1 @@\n+x\n"),
    ]
    .map(|(path, diff)| (path.to_owned(), diff.to_owned()));
    let function = |name: &str, start: u64, end: u64, shown: bool| crate::map::CallNode {
        id: format!("src/b.rs:{start}"),
        path: "src/b.rs".to_owned(),
        name: name.to_owned(),
        start,
        end,
        direct: false,
        effects: Vec::new(),
        sites: Vec::new(),
        changed: Vec::new(),
        lines: shown.then(Vec::new),
        calls: Vec::new(),
        callers: Vec::new(),
    };
    // One function shown in full, and one given by name only.
    let functions = [function("b", 3, 5, true), function("unseen", 6, 6, false)];
    let map = crate::schema::Map {
        diffs: empty.diffs.into_iter().chain(diffs).collect(),
        call_graph: crate::map::CallGraph {
            functions: empty
                .call_graph
                .functions
                .into_iter()
                .chain(functions)
                .collect(),
        },
        ..empty
    };
    let colours = Syntaxes::load().of_map(&map, &old, &new);
    assert_eq!(
        colours.keys().collect::<Vec<_>>(),
        ["src/a.rs", "src/b.rs"],
        "only files with something coloured"
    );
    let a = &colours["src/a.rs"];
    assert_eq!(a.old[&2], [(0, 10, Comment)]);
    assert_eq!(a.new[&2], [(0, 3, Keyword), (8, 9, Number)]);
    let b = &colours["src/b.rs"];
    assert!(b.old.is_empty());
    assert_eq!(
        b.new.keys().copied().collect::<Vec<_>>(),
        [3, 4],
        "the function's lines with a colour, and no line outside it"
    );
}
