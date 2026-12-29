use super::*;

fn tool(reads_only: bool) -> ToolConfig {
    ToolConfig {
        command: "tools/x.sh".to_owned(),
        about: "does x".to_owned(),
        reads_only,
        runs: Vec::new(),
    }
}

#[test]
fn a_tool_is_a_command_and_a_line_and_reads_only_only_when_it_says_so() {
    let tools = ToolsConfig::parse(
        "[tools.starts]\ncommand = \"tools/starts.sh\"\nabout = \"times starts\"\nreads_only = true\n\
         [tools.fix]\ncommand = \"sh tools/fix.sh\"\nabout = \"rewrites\"\nruns = [\"tools/fix.sh\"]\n",
    )
    .unwrap();
    assert_eq!(
        tools.tools["starts"],
        ToolConfig {
            command: "tools/starts.sh".to_owned(),
            about: "times starts".to_owned(),
            reads_only: true,
            runs: Vec::new(),
        }
    );
    assert!(!tools.tools["fix"].reads_only);
    assert_eq!(tools.tools["fix"].runs, ["tools/fix.sh"]);
}

/// The starter declares no tool, and its example, with one comment mark
/// taken off each of its lines, is one tool with every line set.
#[test]
fn the_starter_declares_no_tool_and_its_example_is_one_tool() {
    assert_eq!(
        ToolsConfig::parse(ToolsConfig::TEMPLATE).unwrap(),
        ToolsConfig::default()
    );
    let (_, example) = ToolsConfig::TEMPLATE
        .split_once("\n# [tools.")
        .expect("the starter holds an example");
    let uncommented = format!("# [tools.{example}")
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n");
    let tools = ToolsConfig::parse(&uncommented).unwrap();
    assert_eq!(
        tools.tools.into_iter().collect::<Vec<_>>(),
        [(
            "example".to_owned(),
            ToolConfig {
                command: "sh tools/example.sh".to_owned(),
                about: "says what the example does".to_owned(),
                reads_only: false,
                runs: vec!["tools/example.sh".to_owned()],
            }
        )]
    );
}

#[test]
fn a_file_a_tool_runs_differs_where_its_worktree_copy_is_not_the_landed_one() {
    let file = |path: &str, landed: Option<&str>, here: Option<&str>| RunFile {
        path: path.to_owned(),
        landed: landed.map(str::to_owned),
        here: here.map(str::to_owned),
    };
    let files = [
        file("same", Some("a"), Some("a")),
        file("changed", Some("a"), Some("b")),
        file("new", None, Some("a")),
        file("removed", Some("a"), None),
        file("nowhere", None, None),
    ];
    assert_eq!(differing(&files), ["changed", "new", "removed", "nowhere"]);
    assert!(differing(&files[..1]).is_empty());
}

#[test]
fn a_tool_with_no_line_saying_what_it_is_for_or_an_unknown_key_is_refused() {
    let no_about = ToolsConfig::parse("[tools.x]\ncommand = \"x\"\n").unwrap_err();
    assert!(no_about.starts_with("tools.toml: "), "{no_about}");
    assert!(no_about.contains("about"), "{no_about}");
    let unknown = ToolsConfig::parse("[tools.x]\ncommand = \"x\"\nabout = \"x\"\nwhen = \"now\"\n")
        .unwrap_err();
    assert!(unknown.contains("when"), "{unknown}");
}

#[test]
fn a_project_with_no_tools_file_has_no_tools() {
    let dir = crate::scratch::dir("tools-none");
    std::fs::create_dir_all(dir.join(DIR)).unwrap();
    assert_eq!(ToolsConfig::read(&dir).unwrap(), ToolsConfig::default());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_unknown_name_is_refused_with_the_names_there_are() {
    let tools = ToolsConfig {
        tools: [("b".to_owned(), tool(true)), ("a".to_owned(), tool(false))]
            .into_iter()
            .collect(),
    };
    let why = tools.named("c").unwrap_err().to_string();
    assert_eq!(
        why,
        "refused: .osiris/tools.toml declares no tool named c\n  \
         next: the tools are a, b; `ris tool` lists them with what each is for"
    );
    let none = ToolsConfig::default().named("c").unwrap_err().to_string();
    assert!(
        none.ends_with("next: the project declares no tools; ask for one with `ris item add`"),
        "{none}"
    );
    assert_eq!(tools.named("a").unwrap(), &tool(false));
}

#[test]
fn a_seat_that_never_writes_runs_only_a_tool_that_only_reads() {
    for role in [Role::Auditor, Role::Advisor] {
        assert_eq!(refused(role, &tool(true)), None, "{role}");
        assert!(refused(role, &tool(false)).is_some(), "{role}");
    }
    for role in [Role::Lead, Role::Builder] {
        assert_eq!(refused(role, &tool(false)), None, "{role}");
        assert_eq!(refused(role, &tool(true)), None, "{role}");
    }
}

#[test]
fn the_arguments_follow_the_command_as_its_positional_parameters() {
    assert_eq!(
        sh_args("x", &tool(true), &["-p".to_owned(), "a b".to_owned()]),
        ["-c", "tools/x.sh \"$@\"", "x", "-p", "a b"]
    );
}
