use super::advisor_forbids;
use crate::Cmd;

/// An advisor's role lets `ris tool` through, listed or run by name:
/// which tool it may run is the tool's declaration's to say, read as the
/// command runs (`ris::tools::refused`, tested in `cmd/tests/tool.rs`).
#[test]
fn an_advisor_may_ask_for_a_tool_and_its_declaration_decides() {
    assert_eq!(
        advisor_forbids(&Cmd::Tool {
            name: None,
            args: Vec::new(),
        }),
        None
    );
    assert_eq!(
        advisor_forbids(&Cmd::Tool {
            name: Some("starts".to_owned()),
            args: vec!["-p".to_owned()],
        }),
        None
    );
    // Beside it, running the checks is still refused to an advisor.
    assert_eq!(
        advisor_forbids(&Cmd::Check { names: Vec::new() }),
        Some("run checks")
    );
}
