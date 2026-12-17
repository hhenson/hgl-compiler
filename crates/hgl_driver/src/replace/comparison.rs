//! V1 of #1653. Compare RUN-6 spans on every replacement fixture before
//! switching the driver's reader to the body store.

use hgl_analyser::written::{ConfigEntry, RunConfig};
use hgl_parser::HasSpan;

use super::*;

/// Check absence too, including an application with no store statements.
pub(super) fn check(program: &Program, path: &str) {
    let module = program.module(path).unwrap();
    let syntax: Vec<_> = module
        .store
        .iter()
        .map(|s| injection(s.syntax_node()))
        .collect();
    let stored: Vec<_> = module
        .store
        .iter()
        .map(|s| s.written(program).run_config)
        .collect();
    assert_eq!(stored, syntax);
}

fn injection(statement: &SyntaxNode) -> Option<RunConfig> {
    let inject = statement
        .children()
        .find(|node| node.kind() == SyntaxKind::InjectDecl)?;
    let mut children = inject
        .children_with_tokens()
        .filter(|item| !item.kind().is_trivia());
    let name = children
        .find(|item| {
            item.as_token().is_some_and(|token| {
                token.kind() == SyntaxKind::Ident && token.text() == RUN_CONFIG
            })
        })?
        .into_token()?;
    let braces = children
        .next()
        .and_then(|item| item.into_node())
        .filter(|node| node.kind() == SyntaxKind::OperatorConfig);
    let entries = braces
        .iter()
        .flat_map(SyntaxNode::children)
        .filter(|entry| entry.kind() == SyntaxKind::ConfigArg)
        .filter_map(|entry| {
            let label = entry
                .children_with_tokens()
                .filter_map(|item| item.into_token())
                .find(|token| !token.kind().is_trivia())?;
            Some(ConfigEntry {
                label: label.span(),
                value: entry.children().next()?.span(),
            })
        })
        .collect();
    Some(RunConfig {
        name_end: name.span().end,
        braces: braces.map(|node| node.span()),
        entries,
    })
}
