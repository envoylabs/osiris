use super::*;

fn row(shared: ModelTokens) -> TokensRow<'static> {
    TokensRow {
        seat: AgentName("rook".to_owned()),
        model: None,
        exact: None,
        shared: vec![(vec![ItemId(1), ItemId(2)], shared)],
    }
}

/// An item no run gave tokens exactly has none of a kind the tool
/// reports, and nothing known of a kind it does not: a tool that gives
/// no spend shows none, never a spend of zero.
#[test]
fn an_item_with_no_exact_share_has_no_value_where_the_tool_reports_none() {
    // The OpenAI CLI reports output and no spend.
    let codex = row(ModelTokens {
        input: 9,
        output: Some(2),
        ..ModelTokens::default()
    })
    .into_json();
    assert_eq!(codex.exact.output, Some(0));
    assert_eq!(codex.exact.spend_nano_usd, None);
    assert_eq!(codex.exact.reasoning_output, None);

    // Claude Code reports a spend.
    let claude = row(ModelTokens {
        input: 9,
        output: Some(2),
        spend_nano_usd: Some(5),
        ..ModelTokens::default()
    })
    .into_json();
    assert_eq!(claude.exact.spend_nano_usd, Some(0));
    assert_eq!(claude.exact.input, 0);
}
