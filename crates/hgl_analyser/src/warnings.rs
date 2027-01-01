//! The warning a body's written terms decide, `statement.no_effect`, and
//! what `@suppress_warning` may name (ERR-10). Part of the checks made once
//! the whole program is typed ([`crate::analyse`]): an error reported before
//! then is not followed by a warning about the same source (ERR-9).
//!
//! [`return_value`] is asked apart: it needs a second analysis.
//!
//! A warning that needs a name, a type or a selected call is given where
//! that is found: `name.hides_declaration` and `name.hides_function` in
//! [`crate::resolve`], `node.no_activation` in the typing pass.

use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location, Severity, catalogue};
use hgl_source::FileId;

use crate::body::return_labels::LabelledReturn;
use crate::body::terms::{CollectionMode, Head, Match, Operand, Primitive, Role as InputRole};
use crate::body::walk::Edge;
use crate::body::{BodyStore, OwnerBody, OwnerRole, Slot, Term, Use};
use crate::hir;
use crate::program::{Program, WarningRead};
use crate::resolve::{suppresses_warning, visit_anonymous, warn_hidden_callables, warning_strings};
use crate::{codes, error, warning};

/// Checks each function, adaptor and test of the program, and each statement
/// of an application (UNIT-14).
pub(crate) fn check(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    let errors = Rejections::collect(program, diagnostics);
    warn_hidden_callables(program, store, &errors.sites, diagnostics);
    let void = void_functions(program);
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
                no_effect(body, file, &void, &errors, diagnostics);
            }
        }
    }
}

/// ERR-9, GEN-7: a rejection reported at the call also has an error
/// site in the instance body. Another instance may check the same expression.
#[derive(Default)]
struct Rejections {
    sites: Vec<Location>,
    /// The first sites are original instance reports, the rest public errors.
    instance_sites: usize,
    checked: HashSet<Location>,
}

impl Rejections {
    fn collect(program: &Program, diagnostics: &Diagnostics) -> Self {
        let mut errors = Self::default();
        let mut rejected = HashSet::new();
        let instances = program.instances();
        for instance in instances.instances() {
            for report in instance.reports() {
                if report.severity == Severity::Error {
                    errors.sites.push(report.primary);
                    rejected.insert(instance.key().declaration);
                }
            }
        }
        // EXPR-5: a mismatch at the call's span may belong to its
        // consumer. Only the typer knows whether its own arguments fit.
        let fits = program.take_call_fits();
        let fitting = |instance: &crate::Instance| fits.get(instance.key()) != Some(&false);
        // ERR-9, ERR-10: an error elsewhere in a reading can leave this
        // expression valid. Check each drop against that reading's errors.
        for &declaration in &rejected {
            for &id in instances.of_declaration(declaration) {
                let instance = instances.get(id);
                if !fitting(instance) {
                    continue;
                }
                for &at in &instance.checked.dropped {
                    if checked_in(instance, at) {
                        errors.checked.insert(at);
                    }
                }
            }
        }
        errors.instance_sites = errors.sites.len();
        for report in diagnostics.as_slice() {
            if report.severity == Severity::Error {
                errors.sites.push(report.primary);
            }
        }
        // GEN-7: a placed instance may reuse the body alone. A call
        // needing no entry also uses the original conditions (FN-20).
        if !rejected.is_empty() {
            for (index, module) in program.modules.iter().enumerate() {
                let reads = module.warning_reads.borrow();
                let mut declared = HashSet::new();
                for &read in reads.iter() {
                    if let WarningRead::DeclaredCall { declaration } = read
                        && rejected.contains(&(index, declaration))
                    {
                        declared.insert(declaration);
                    }
                }
                let reused = |declaration, at| {
                    let key = (index, declaration);
                    rejected.contains(&key)
                        && instances.of_declaration(key).iter().any(|&id| {
                            let instance = instances.get(id);
                            fitting(instance)
                                && !instance.checked.reread_body
                                && checked_in(instance, at)
                        })
                };
                for &read in reads.iter() {
                    let at = match read {
                        WarningRead::Dropped { declaration, at }
                            if declared.contains(&declaration) || reused(declaration, at) =>
                        {
                            at
                        }
                        WarningRead::ConditionDrop { declaration, at }
                            if declared.contains(&declaration) =>
                        {
                            at
                        }
                        _ => continue,
                    };
                    errors.checked.insert(at);
                }
            }
        }
        errors
    }

    /// ERR-9: a checked drop rules out only the rejections of other
    /// instances, never an error reported directly at the expression.
    fn rejects(&self, at: Location) -> bool {
        let sites = if self.checked.contains(&at) {
            &self.sites[self.instance_sites..]
        } else {
            &self.sites
        };
        sites.iter().any(|&error| overlaps(error, at))
    }
}

/// GEN-7: use the original location in this instance, before a diagnostic
/// is moved to the call. Errors elsewhere leave the drop intact (ERR-9).
fn checked_in(instance: &crate::Instance, at: Location) -> bool {
    !instance
        .reports()
        .any(|report| report.severity == Severity::Error && overlaps(report.primary, at))
}

fn overlaps(error: Location, at: Location) -> bool {
    error.file == at.file && error.span.start < at.span.end && at.span.start < error.span.end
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

/// The anonymous functions that the typing pass read, by where
/// each is written, with whether each gives no result (FN-7, FN-17): the
/// parameter one is given to says so, and not its text. One read more than
/// once gives none only where no reading has a result.
fn void_functions(program: &Program) -> HashMap<Location, bool> {
    let mut void = HashMap::new();
    // TYPE-18: only the query's type remains in the surrounding expression.
    for module in &program.modules {
        for read in module.warning_reads.take() {
            if let WarningRead::Callback { at, void: dropped } = read {
                *void.entry(at).or_insert(true) &= dropped;
            }
        }
    }
    let mut read = |expr: &hir::Expr| {
        visit_anonymous(expr, &mut |function| {
            *void.entry(function.at).or_insert(true) &= function.template.result.is_none();
        });
    };
    for module in &program.modules {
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
        if let Some(run) = &module.run_body {
            run.call.walk(&mut read);
        }
    }
    // GEN-7: a selected branch can be typed only in a concrete instance.
    for instance in program.instances().instances() {
        hir::walk_statements(&instance.body().statements, &mut read);
        if let Some(expected) = instance.expectations() {
            for line in &expected.lines {
                line.condition.walk(&mut read);
            }
        }
    }
    void
}

/// ERR-10: "An expression statement that holds no call, assignment, or
/// `return` at any depth has no effect, and its dropped value is a warning,
/// `statement.no_effect`." The outermost such expression is reported, once.
///
/// `void` says which anonymous functions give no result ([`void_functions`]).
fn no_effect(
    body: &OwnerBody,
    file: FileId,
    void: &HashMap<Location, bool>,
    errors: &Rejections,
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
    // FN-7: both a block and an arrow lower to a region. Its tail is a
    // statement where the declaration gives no result. An adaptor returns
    // nothing (SVC-10, item 2).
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
        .map(|&(slot, root)| (root, slot == Slot::Body && unread_tail))
        .collect();
    while let Some((used, dropped)) = stack.pop() {
        if !seen.insert(used.term) {
            continue;
        }
        // A block is read by its statements, and the last of them is what is
        // dropped.
        let block = matches!(body.term(used.term), Term::Region { .. });
        if dropped && !block && gives_value(body, used) && !has_effect(body, used) {
            let at = Location::new(file, body.origin(used.at).span);
            // ERR-9: only a warning on the outer expression subsumes
            // independent statements inside it, including in a type query.
            if !errors.rejects(at) {
                found.push(at);
                continue;
            }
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
                    void.get(&at) == Some(&true)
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

/// CTRL-6: the warning at the name that `found`, a `return` in `file`,
/// returns. `None` where its function acknowledges it (ERR-10). The caller
/// has yet to ask whether the other reading is accepted.
pub(crate) fn return_value(
    store: &BodyStore,
    file: FileId,
    found: &LabelledReturn,
) -> Option<Diagnostic> {
    let index = store.file_index(file)?;
    let acknowledged = store.owners.iter().any(|body| {
        let span = body.span();
        body.key.file as usize == index
            && span.start <= found.name.start
            && found.name.end <= span.end
            && suppresses_warning(body, codes::SWITCH_RETURN_VALUE)
    });
    if acknowledged {
        return None;
    }
    let label = &found.label;
    Some(
        warning(
            Category::Type,
            codes::SWITCH_RETURN_VALUE,
            Location::new(file, found.name),
            format!("this returns `case`, and `{label}` is the next label"),
            "CTRL-6",
        )
        .with_note(format!(
            "without that value, `case {label}` would be a label here: write \
             `return (case) {label}` to return `case`",
        )),
    )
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
            // TYPE-18: the operand is checked but never evaluated.
            Term::Lambda { .. }
            | Term::Apply {
                head: Head::Primitive(Primitive::TypeQuery),
                ..
            } => continue,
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
