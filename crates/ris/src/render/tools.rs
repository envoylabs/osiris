//! What `ris tool` says when it lists the project's tools.

use crate::schema::ToolEntry;

/// The tools, one a line with what each is for, marking those that
/// only read; or, where there are none, how a project declares one.
pub fn list(tools: &[ToolEntry]) -> String {
    if tools.is_empty() {
        return "the project declares no tools in .osiris/tools.toml\n  \
                next: ask for one with `ris item add`"
            .to_owned();
    }
    let lines = tools.iter().map(|t| {
        let reads = if t.reads_only { " (reads only)" } else { "" };
        format!("  {}  {}{reads}", t.name, t.about)
    });
    std::iter::once(
        "the project's tools, from .osiris/tools.toml; run one with `ris tool <name> [arguments]`"
            .to_owned(),
    )
    .chain(lines)
    .collect::<Vec<_>>()
    .join("\n")
}
