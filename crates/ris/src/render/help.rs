//! The command list of `ris --help`: the top-level commands by area,
//! several to a line, so the root help stays within one screen however
//! many commands there are. Each command's own `--help` describes it.

/// The width the list is kept within, so it reads in a terminal of the
/// usual 80 columns.
pub const HELP_WIDTH: usize = 80;

/// Each area on a line of its own: two spaces, its name and a colon,
/// padded so that the commands of every area start in one column, then
/// its commands in the order given. An area whose commands pass
/// [`HELP_WIDTH`] goes on in lines indented to that column. Every line
/// ends with a newline.
pub fn command_areas(areas: &[(&str, &[&str])]) -> String {
    let label_width = areas
        .iter()
        .map(|(name, _)| name.len() + 1)
        .max()
        .unwrap_or(0);
    areas
        .iter()
        .map(|(name, commands)| {
            let head = format!("  {:<label_width$}  ", format!("{name}:"));
            area_lines(head, label_width + 4, commands)
        })
        .collect()
}

/// One area's lines: `head` and as many commands as fit, then lines of
/// `indent` spaces and the rest. A command is never split, and one too
/// long for a line with another on it goes on a line of its own.
fn area_lines(head: String, indent: usize, commands: &[&str]) -> String {
    let (lines, last, _) = commands.iter().fold(
        (String::new(), head, false),
        |(lines, line, started), command| {
            if !started || line.len() + 1 + command.len() <= HELP_WIDTH {
                let gap = if started { " " } else { "" };
                (lines, format!("{line}{gap}{command}"), true)
            } else {
                let next = format!("{}{command}", " ".repeat(indent));
                (format!("{lines}{line}\n"), next, true)
            }
        },
    );
    format!("{lines}{last}\n")
}

#[cfg(test)]
#[path = "tests/help.rs"]
mod tests;
