//! Parser outlines and diagnostics shared by the rules and services tests.

use crate::common::{Finding, run};
use hgl_parser::Entry;

/// Parses `text`, which the grammar accepts, and gives the outline of what
/// the root holds.
pub(super) fn accepted(entry: Entry, text: &str) -> String {
    let outcome = run(entry, text);
    assert_eq!(outcome.findings, [], "`{text}`\n{}", outcome.report);
    assert!(!outcome.has_error_node(), "`{text}`");
    let outline = outcome.outline();
    // Strip the root kind and the surrounding brackets.
    let inside = outline.find('[').expect("a root") + 1;
    outline[inside..outline.len() - 1].to_string()
}

/// [`accepted`] for statements.
pub(super) fn statements(text: &str) -> String {
    accepted(Entry::Statements, text)
}

/// [`accepted`] for declarations with no `module` line.
pub(super) fn declarations(text: &str) -> String {
    accepted(Entry::Declarations, text)
}

/// Checks each diagnostic's code and returns `rule line:column: message`
/// in source order, with `-` where no rule is cited.
pub(super) fn rejected(entry: Entry, text: &str, check_code: impl Fn(&Finding)) -> Vec<String> {
    let outcome = run(entry, text);
    assert!(!outcome.findings.is_empty(), "`{text}` should be rejected");
    outcome
        .findings
        .iter()
        .map(|finding| {
            check_code(finding);
            format!(
                "{} {}: {}",
                finding.rule.unwrap_or("-"),
                finding.at,
                finding.message
            )
        })
        .collect()
}
