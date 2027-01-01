//! CTRL-6: a `return` that takes a name before a label on its line.
//!
//! `return case default:` returns the value named `case` and begins the
//! default, though a reader can take it for a bare `return` and a label. The
//! analyser warns of it. The form of the line alone decides, so the question
//! is put to the tree here.

use crate::{SyntaxKind as K, SyntaxNode};

/// The name that the `return` at `returned` takes, and the label behind it on
/// the same line as it stands, with its colon. `None` for any other `return`:
/// one with no value, with another value (a name in parentheses is one), with
/// no label behind it, or with a line break before the label (LEX-5).
pub fn name_before_label(returned: &SyntaxNode) -> Option<(SyntaxNode, String)> {
    if returned.kind() != K::ReturnStmt {
        return None;
    }
    let name = returned.first_child()?;
    if name.kind() != K::NameExpr {
        return None;
    }
    let mut next = returned.last_token()?.next_token()?;
    while next.kind().is_trivia() {
        // A comment can hold the line break, and a continuation is none.
        if next.kind() != K::LineContinuation && next.text().contains(['\n', '\r']) {
            return None;
        }
        next = next.next_token()?;
    }
    // `case` and `default` stand directly in the node of their label.
    let label = next.parent()?;
    if !matches!(label.kind(), K::SwitchCase | K::SwitchDefault) {
        return None;
    }
    let begins = label.first_token()? == next;
    let colon = label
        .children_with_tokens()
        .position(|part| part.kind() == K::Colon)?;
    let written = label.children_with_tokens().take(colon + 1);
    begins.then(|| (name, written.map(|part| part.to_string()).collect()))
}
