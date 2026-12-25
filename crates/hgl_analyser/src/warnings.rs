//! The warning a body's written terms decide, `statement.no_effect`, and
//! what `@suppress_warning` may name (ERR-10). Part of the checks made once
//! the whole program is typed ([`crate::analyse`]): an error reported before
//! then is not followed by a warning about the same source (ERR-9).
//!
//! A warning that needs a name, a type or a selected call is given where
//! that is found: `name.hides_declaration` and `name.hides_function` in
//! [`crate::resolve`], `node.no_activation` in the typing pass.

use std::collections::HashSet;

use hgl_diagnostics::{Category, Diagnostics, Location, Severity, catalogue};
use hgl_source::FileId;

use crate::body::terms::{CollectionMode, Head, Match, Operand, Primitive, Role as InputRole};
use crate::body::walk::{Edge, own, reached};
use crate::body::{BodyStore, OwnerBody, OwnerRole, Slot, Term, Use, WrittenForm};
use crate::program::Program;
use crate::resolve::{suppresses_warning, warning_strings};
use crate::{codes, error, warning};

/// Checks each function and test of the program.
pub(crate) fn check(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        let functions = module
            .declarations
            .iter()
            .filter_map(|declaration| Some((declaration.file, declaration.owner?)));
        let tests = module.tests.iter().map(|test| (test.file, test.owner));
        for (file, owner) in functions.chain(tests) {
            let file = module.files[file].file;
            let body = store.owner(owner);
            unknown_strings(body, file, diagnostics);
            if !suppresses_warning(body, codes::STATEMENT_NO_EFFECT) {
                no_effect(body, file, diagnostics);
            }
        }
    }
}

/// ERR-10: "a string that is no code of the table below rejects, at the
/// string (`warning.unknown`): `@suppress_warning("node.no_activations")`."
fn unknown_strings(body: &OwnerBody, file: FileId, diagnostics: &mut Diagnostics) {
    for (string, value) in warning_strings(body) {
        if catalogue::is_warning(&value) {
            continue;
        }
        diagnostics.emit(
            error(
                Category::Name,
                codes::WARNING_UNKNOWN,
                Location::new(file, string.span),
                format!("`{value}` is no warning, and nothing is suppressed by it"),
                "ERR-10",
            )
            .with_note(format!(
                "the warnings are `{}`",
                catalogue::WARNING_CODES.join("`, `")
            )),
        );
    }
}

/// ERR-10: "An expression statement that holds no call, assignment, or
/// `return` at any depth has no effect, and its dropped value is a warning,
/// `statement.no_effect` ... A call is not reported, nor is a block or an
/// `if` that assigns." The outermost such expression is reported, once.
fn no_effect(body: &OwnerBody, file: FileId, diagnostics: &mut Diagnostics) {
    // ERR-9: in a body the parser could not read whole, `let half = sum //`
    // and `1` on the next line, a statement may be the rest of another.
    if body
        .terms
        .iter()
        .any(|term| matches!(term, Term::Gap { .. }))
    {
        return;
    }
    // FN-7: the expression a body ends in is a statement where the
    // declaration gives no result, and what it returns where it does.
    let unread_tail = match body.declaration.role {
        OwnerRole::Function => body.root(Slot::Result).is_none(),
        role => matches!(role, OwnerRole::Test | OwnerRole::Example),
    };
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    // What is left to visit, last first, each with whether its value is
    // dropped where it stands.
    let mut stack: Vec<(Use, bool)> = body
        .roots
        .iter()
        .map(|&(slot, root)| {
            let block = matches!(body.term(own(body, root).term), Term::Region { .. })
                && body.origin(own(body, root).at).form == WrittenForm::Block;
            (root, slot == Slot::Body && block && unread_tail)
        })
        .collect();
    while let Some((used, dropped)) = stack.pop() {
        if !seen.insert(used.term) {
            continue;
        }
        // A block is read by its statements, and the last of them is what is
        // dropped.
        let block = matches!(body.term(used.term), Term::Region { .. });
        if dropped && !block && gives_value(body, used) && !has_effect(body, used) {
            found.push(Location::new(file, body.origin(used.at).span));
            continue;
        }
        let term = body.term(used.term);
        for (edge, inner) in term.edges() {
            let drops = match (term, edge) {
                (Term::Region { .. }, Edge::Step(_)) => true,
                (Term::Region { .. }, Edge::Tail)
                // A `switch` is a statement, and so is what its cases hold
                // (CTRL-6). An `if` that is not reported holds a call, an
                // assignment or a `return`, and the value of its branch is
                // part of it.
                | (
                    Term::Select {
                        subject: Some(_), ..
                    },
                    Edge::ArmBody(_),
                ) => dropped,
                (Term::Iterate { collect, .. }, Edge::Body) => *collect == CollectionMode::Nothing,
                // `assert raises("...") { 7 // 0 }` (TST-10) evaluates the last
                // expression of its block for the error it raises, and that is
                // no value dropped.
                (Term::Apply { head, inputs, .. }, Edge::Input(index)) => {
                    inputs[index].role == InputRole::Operand(Operand::Body)
                        && !matches!(head, Head::Primitive(Primitive::Raises))
                }
                _ => false,
            };
            stack.push((inner, drops));
        }
    }
    found.sort_by_key(|at| at.span.start);
    for at in found {
        // What is reported of the expression says more than this (ERR-9).
        let rejected = diagnostics.as_slice().iter().any(|report| {
            report.severity == Severity::Error
                && report.primary.file == file
                && report.primary.span.start < at.span.end
                && at.span.start < report.primary.span.end
        });
        if rejected {
            continue;
        }
        diagnostics.emit(
            warning(
                Category::Type,
                codes::STATEMENT_NO_EFFECT,
                at,
                "this expression has no effect, and its value is dropped".to_string(),
                "ERR-10",
            )
            .with_note(
                "it holds no call, assignment or `return`: bind its value, return it, or \
                 remove it",
            ),
        );
    }
}

/// True where the term is an expression that has a value: no declaration,
/// loop or other statement, and no block whose branches all end in one.
fn gives_value(body: &OwnerBody, used: Use) -> bool {
    let mut pending = vec![used];
    while let Some(used) = pending.pop() {
        match body.term(used.term) {
            Term::Region { tail, .. } => pending.extend(*tail),
            // A `switch` is a statement (CTRL-6).
            Term::Select {
                subject: Some(_), ..
            }
            | Term::Bind { .. }
            | Term::Leave { .. }
            | Term::Gap { .. } => {}
            Term::Select { arms, .. } => pending.extend(arms.iter().map(|arm| arm.body)),
            Term::Iterate { collect, .. } if *collect == CollectionMode::Nothing => {}
            _ => return true,
        }
    }
    false
}

/// True where a call, an assignment or a `return` stands in the term at any
/// depth, or something the parser could not read, which may be one.
/// `type(e)` calls nothing (UNIT-12) and evaluates nothing of `e` (TYPE-18).
fn has_effect(body: &OwnerBody, used: Use) -> bool {
    reached(body, [used])
        .into_iter()
        .any(|reached| match body.term(reached.term) {
            Term::Leave { .. } | Term::Gap { .. } => true,
            Term::Apply {
                head: Head::Callable(_),
                ..
            } => true,
            Term::Apply {
                head: Head::Primitive(primitive),
                ..
            } => matches!(
                primitive,
                Primitive::Store
                    | Primitive::Capability
                    | Primitive::Hook(_)
                    | Primitive::Yield
                    | Primitive::Assert
                    | Primitive::Raises
                    | Primitive::Eval
                    | Primitive::Run
                    | Primitive::Instantiate
                    | Primitive::Bind
            ),
            // GEN-14: one reading of an undecided `<...>` run is a call.
            Term::Select { arms, .. } => {
                arms.iter().any(|arm| matches!(arm.test, Match::Static(_)))
            }
            _ => false,
        })
}
