//! The warning a body's written terms decide, `statement.no_effect`, and
//! what `@suppress_warning` may name (ERR-10). Part of the checks made once
//! the whole program is typed ([`crate::analyse`]): an error reported before
//! then is not followed by a warning about the same source (ERR-9).
//!
//! A warning that needs a name, a type or a selected call is given where
//! that is found: `name.hides_declaration` and `name.hides_function` in
//! [`crate::resolve`], `node.no_activation` in the typing pass.

use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Category, Diagnostics, Location, Severity, catalogue};
use hgl_source::FileId;

use crate::body::terms::{CollectionMode, Head, Match, Operand, Primitive, Role as InputRole};
use crate::body::walk::{Edge, own};
use crate::body::{BodyStore, OwnerBody, OwnerRole, Slot, Term, Use, WrittenForm};
use crate::hir::{self, Callee, ExprKind};
use crate::program::{Module, Program};
use crate::resolve::{suppresses_warning, warning_strings};
use crate::{codes, error, warning};

/// Checks each function, adaptor and test of the program, and each statement
/// of an application (UNIT-14).
pub(crate) fn check(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        let functions = module
            .declarations
            .iter()
            .filter_map(|declaration| Some((declaration.file, declaration.owner?)));
        let tests = module.tests.iter().map(|test| (test.file, test.owner));
        // A block among the values these are given can drop one of its own.
        let store_statements = module
            .store
            .iter()
            .map(|statement| (statement.file, statement.owner));
        let binds = module.binds.iter().map(|bind| (bind.file, bind.owner));
        let run = module.run.iter().map(|run| (run.file, run.owner));
        let void = void_functions(module);
        let owners = functions
            .chain(tests)
            .chain(store_statements)
            .chain(binds)
            .chain(run);
        for (file, owner) in owners {
            let file = module.files[file].file;
            let body = store.owner(owner);
            unknown_strings(body, file, diagnostics);
            if !suppresses_warning(body, codes::STATEMENT_NO_EFFECT) {
                no_effect(body, file, &void, diagnostics);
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

/// The anonymous functions of a module that the typing pass read, by where
/// each is written, with whether each gives no result (FN-7, FN-17): the
/// parameter one is given to says so, and not its text. One read more than
/// once gives none only where no reading has a result.
fn void_functions(module: &Module) -> HashMap<Location, bool> {
    let mut void = HashMap::new();
    let mut read = |expr: &hir::Expr| note_anonymous(expr, &mut void);
    for body in module
        .bodies
        .iter()
        .flatten()
        .chain(module.statement_bodies())
    {
        hir::walk_statements(&body.statements, &mut read);
    }
    for expected in &module.expectations {
        for line in &expected.lines {
            line.condition.walk(&mut read);
        }
    }
    let defaults = module.defaults.iter().flatten().flatten();
    for written in defaults.chain(module.constants.iter().flatten()) {
        written.value.walk(&mut read);
    }
    for direct in &module.direct_anonymous {
        hir::walk_statements(&direct.statements, &mut read);
    }
    if let Some(run) = &module.run_body {
        run.call.walk(&mut read);
    }
    void
}

/// Adds the anonymous function `expr` calls or gives, and those its body
/// holds, to [`void_functions`]: a walk of an expression leaves a callee's
/// body out.
fn note_anonymous(expr: &hir::Expr, void: &mut HashMap<Location, bool>) {
    let callee = match &expr.kind {
        ExprKind::Call { callee, .. } => callee,
        ExprKind::StaticCallable(callee) => callee.as_ref(),
        _ => return,
    };
    if let Callee::Anonymous(function) = callee {
        *void.entry(function.at).or_insert(true) &= function.template.result.is_none();
        hir::walk_statements(&function.body.statements, &mut |inner| {
            note_anonymous(inner, void);
        });
    }
}

/// ERR-10: "An expression statement that holds no call, assignment, or
/// `return` at any depth has no effect, and its dropped value is a warning,
/// `statement.no_effect` ... A call is not reported, nor is a block or an
/// `if` that assigns." The outermost such expression is reported, once.
///
/// `void` says which anonymous functions give no result ([`void_functions`]).
fn no_effect(
    body: &OwnerBody,
    file: FileId,
    void: &HashMap<Location, bool>,
    diagnostics: &mut Diagnostics,
) {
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
    // declaration gives no result, and what it returns where it does. An
    // adaptor returns nothing (SVC-10, item 2).
    let unread_tail = match body.declaration.role {
        OwnerRole::Function => body.root(Slot::Result).is_none(),
        role => matches!(
            role,
            OwnerRole::Adaptor | OwnerRole::Test | OwnerRole::Example
        ),
    };
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    // What is left to visit, last first, each with whether its value is
    // dropped where it stands.
    let mut stack: Vec<(Use, bool)> = body
        .roots
        .iter()
        .map(|&(slot, root)| {
            (
                root,
                slot == Slot::Body && unread_tail && written_block(body, root),
            )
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
                (Term::Region { .. }, Edge::Tail) => dropped,
                // A `switch` is a statement wherever it stands, and so is
                // what its cases hold (CTRL-6). An `if` that is not reported
                // holds a call, an assignment or a `return`, and the value of
                // its branch is part of it.
                (
                    Term::Select {
                        subject: Some(_), ..
                    },
                    Edge::ArmBody(_),
                ) => true,
                (Term::Iterate { collect, .. }, Edge::Body) => *collect == CollectionMode::Nothing,
                // FN-7: the body of an anonymous function that gives no
                // result ends in a statement, as a declared one's does.
                (Term::Lambda { result: None, .. }, Edge::Body) => {
                    let at = Location::new(file, body.origin(body.term_site(used.term)).span);
                    void.get(&at) == Some(&true) && written_block(body, inner)
                }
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

/// True where `used` is a body written as a block, `{ ... }`, and not the
/// expression after `=>`.
fn written_block(body: &OwnerBody, used: Use) -> bool {
    let used = own(body, used);
    matches!(body.term(used.term), Term::Region { .. })
        && body.origin(used.at).form == WrittenForm::Block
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
///
/// Nor does an anonymous function that is written and not called: its `return`
/// is its own (CTRL-5), and no statement of its body runs. One that is called
/// or given to a call stands in a call, which is the effect.
fn has_effect(body: &OwnerBody, used: Use) -> bool {
    let mut seen = HashSet::new();
    let mut pending = vec![used.term];
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let term = body.term(id);
        let effect = match term {
            Term::Lambda { .. } => continue,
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
        };
        if effect {
            return true;
        }
        pending.extend(term.uses().into_iter().map(|inner| inner.term));
    }
    false
}
