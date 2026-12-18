use super::{HELP_WIDTH, command_areas};

#[test]
fn each_area_is_a_line_with_its_commands_in_one_column() {
    let areas: &[(&str, &[&str])] = &[("work", &["claim", "done"]), ("reading", &["show"])];
    assert_eq!(
        command_areas(areas),
        "  work:     claim done\n  reading:  show\n"
    );
}

#[test]
fn an_area_too_long_for_a_line_goes_on_under_its_first_command() {
    let many: Vec<String> = (0..30).map(|n| format!("command{n}")).collect();
    let commands: Vec<&str> = many.iter().map(String::as_str).collect();
    let text = command_areas(&[("a", &commands)]);
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.len() > 1, "{text}");
    assert!(lines.iter().all(|line| line.len() <= HELP_WIDTH), "{text}");
    let column = lines[0].find("command0").unwrap();
    assert!(
        lines[1..]
            .iter()
            .all(|line| line.find("command") == Some(column)),
        "{text}"
    );
    let listed: Vec<&str> = text.split_whitespace().skip(1).collect();
    assert_eq!(listed, commands, "every command once, in order");
}

#[test]
fn a_command_longer_than_a_line_is_never_split() {
    let long = "x".repeat(HELP_WIDTH);
    let text = command_areas(&[("a", &["one", &long, "two"])]);
    assert_eq!(text.lines().count(), 3, "{text}");
    assert!(text.lines().any(|line| line.trim() == long));
}
