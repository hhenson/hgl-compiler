//! Whether an expression reads a `zoned_datetime` literal written without
//! its offset (part of the constant reader, layer 5).
//!
//! LEX-12: such a value "is not known where the program is compiled. It
//! is no compile-time constant", and "a constant computed from it is
//! worked out as the program runs". The reader gives neither a value;
//! this asks why, so that each place that needs one says to write the
//! offset, and so that a struct or a call is not held by its constant's
//! name as if it were known ([`ConstantValue::Named`]).
//!
//! It goes by what is written, through the constants and the functions
//! an expression names. A function that reads such a literal anywhere
//! counts, whichever branch a call takes. A call of an operator counts
//! where a candidate it may select does ([`operator_calls`]).
//!
//! [`operator_calls`]: super::operator_calls
//! [`ConstantValue::Named`]: crate::types::ConstantValue::Named

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};

use super::operator_calls::{Candidates, of_symbol, selectable};
use crate::TestCandidateScope;
use crate::body::terms::{Head, Literal, Operand, Policy, Role};
use crate::body::walk;
use crate::body::{OwnerBody, OwnerId, Slot, Term, TermId, Use, WrittenForm};
use crate::constant_terms::{constant_expression, constant_type, default_of};
use crate::program::{Binding, DeclarationKind, Program, Role as FunctionRole};

/// What such a value is, for a message that needs a constant.
pub(crate) const LEFT_OUT: &str = "it reads a `zoned_datetime` written without its offset, which \
     is found only when the program runs: write the offset, as in \
     `@2026-09-03T09:30+01:00[Europe/London]`";

/// What is known of the constants, functions and candidates followed so far,
/// in one view of the program's candidates.
#[derive(Default)]
pub(super) struct Followed {
    /// Whether each reads such a literal.
    answers: RefCell<HashMap<(usize, usize), bool>>,
    /// The candidates of the program's operators.
    candidates: Candidates,
    /// What is known of the modules' constants, for a reader in another view
    /// ([`Followed::released`]).
    released: OnceCell<Box<Followed>>,
}

/// An expression to look through, and the structs a `{field: value}` in
/// it may be a value of.
struct Pending {
    owner: OwnerId,
    root: Use,
    keyed: Vec<(usize, usize)>,
}

/// True where the expression `root` of `owner` reads a `zoned_datetime`
/// literal with no offset, itself or through what it names. `followed`
/// keeps what is found, so that each of a chain of constants is looked
/// through once. The terms `short_of` below `root` are left out.
pub(super) fn reads_left_out_offset(
    program: &Program,
    (owner, root): (OwnerId, Use),
    mut short_of: &[TermId],
    followed: &Followed,
) -> bool {
    let keyed = match body_of(program, owner) {
        Some(body) => structs_of_type(program, owner, body),
        None => return false,
    };
    let mut pending = vec![Pending { owner, root, keyed }];
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    // UNIT-8: a default may construct its own struct, which is reported
    // later (`default.cycle`), so each default is looked through once.
    let mut defaults: HashSet<(OwnerId, Use)> = HashSet::new();
    let mut omitted = |of: (usize, usize), labels: &[&str]| {
        let mut found = omitted_defaults(program, of, labels);
        found.retain(|default| defaults.insert((default.owner, default.root)));
        found
    };
    while let Some(Pending { owner, root, keyed }) = pending.pop() {
        let Some(body) = body_of(program, owner) else {
            continue;
        };
        // They are terms of the first body, that of `root`.
        let short_of = std::mem::take(&mut short_of);
        // TYPE-18: `type(e)` does not evaluate `e`.
        let reached = walk::written_short_of(body, [root], |term, form| {
            form == WrittenForm::TypeOf || short_of.contains(&term)
        });
        // What a call names is followed from the call, with its arguments.
        let callees: HashSet<TermId> = (reached.iter())
            .flat_map(|written| callees_of(body, written.term))
            .collect();
        for written in reached {
            let used = Use {
                term: written.term,
                at: written.site,
            };
            let term = body.term(used.term);
            if let Term::Atom(Literal::Temporal(text)) = term
                && crate::type_facts::leaves_out_offset(text)
            {
                return true;
            }
            // TYPE-5: a constructor evaluates the default of each field it
            // leaves out.
            if body.origin(used.at).form == WrittenForm::Keyed {
                for of in &keyed {
                    pending.extend(omitted(*of, &keyed_labels(body, term)));
                }
            } else if let Term::Apply {
                head: Head::Callable(callee),
                inputs,
            } = term
                && let Some(of) = struct_named(program, owner, *callee)
                    .or_else(|| struct_named(program, owner, used))
            {
                let labels: Vec<&str> = inputs
                    .iter()
                    .filter_map(|input| match &input.role {
                        Role::Labelled(label) => Some(&*label.text),
                        _ => None,
                    })
                    .collect();
                pending.extend(omitted(of, &labels));
            }
            if callees.contains(&used.term) {
                continue;
            }
            for target in named_by(program, (owner, used), &followed.candidates) {
                if let Some(released) = followed.released(program, target) {
                    if constant_reads_one(program, target, released) {
                        return true;
                    }
                    continue;
                }
                match followed.answers.borrow().get(&target) {
                    Some(true) => return true,
                    Some(false) => continue,
                    None => {}
                }
                if seen.insert(target) {
                    pending.extend(evaluated(program, target));
                }
            }
        }
    }
    // Nothing reached reads one, so none of what was followed does.
    let mut followed = followed.answers.borrow_mut();
    followed.extend(seen.into_iter().map(|target| (target, false)));
    false
}

/// [`reads_left_out_offset`] of what the constant `target` is declared with.
fn constant_reads_one(program: &Program, target: (usize, usize), followed: &Followed) -> bool {
    let known = followed.answers.borrow().get(&target).copied();
    known.unwrap_or_else(|| {
        let reads = evaluated(program, target)
            .into_iter()
            .any(|one| reads_left_out_offset(program, (one.owner, one.root), &[], followed));
        followed.keep(target, reads);
        reads
    })
}

impl Followed {
    /// UNIT-13, TST-1: what follows `target`, a constant of a module, for a
    /// reader in the view of a test or of an application: no candidate of a test
    /// changes the constant. `None` where this reader follows it itself.
    fn released(&self, program: &Program, (module, declaration): (usize, usize)) -> Option<&Self> {
        self.view()?;
        let unit = &program.modules[module];
        let declared = &unit.declarations[declaration];
        if unit.application || declared.test_only || declared.kind != DeclarationKind::Constant {
            return None;
        }
        Some(self.released.get_or_init(Box::default))
    }

    /// Nothing followed yet, for a reader that sees the candidates of `view`
    /// (TST-1, UNIT-14).
    pub(super) fn in_view(view: Option<TestCandidateScope>) -> Self {
        Self {
            candidates: Candidates::in_view(view),
            ..Self::default()
        }
    }

    /// The view given to [`Followed::in_view`].
    pub(super) fn view(&self) -> Option<TestCandidateScope> {
        self.candidates.view()
    }

    /// The candidates that this reader sees.
    pub(super) fn candidates(&self) -> &Candidates {
        &self.candidates
    }

    /// Keeps the answer for the constant `key`.
    pub(super) fn keep(&self, key: (usize, usize), reads: bool) {
        self.answers.borrow_mut().insert(key, reads);
    }
}

/// The terms that write what the call `term` calls: its callee, and the
/// name that one gives generic arguments to.
fn callees_of(body: &OwnerBody, term: TermId) -> Vec<TermId> {
    let mut found = Vec::new();
    let mut term = term;
    while let Term::Apply {
        head: Head::Callable(callee),
        ..
    } = body.term(term)
    {
        found.push(callee.term);
        term = callee.term;
    }
    if !found.is_empty()
        && let Term::Apply { inputs, .. } = body.term(term)
    {
        found.extend(
            (inputs.iter())
                .filter(|input| input.role == Role::Operand(Operand::Callee))
                .map(|input| input.value.term),
        );
    }
    found
}

/// What evaluating `used` of `owner` itself may read or call: the constant
/// or the function it names, or the candidates its operator may select.
fn named_by(
    program: &Program,
    (owner, used): (OwnerId, Use),
    candidates: &Candidates,
) -> Vec<(usize, usize)> {
    let body = program.body_tree.owner(owner);
    if let Term::Apply {
        head: Head::Identity(name),
        ..
    } = body.term(used.term)
    {
        return of_symbol(program, *name)
            .into_iter()
            .flat_map(|operator| selectable(program, (owner, used), operator, candidates))
            .collect();
    }
    let callee = match body.term(used.term) {
        Term::Apply {
            head: Head::Callable(callee),
            ..
        } => Some(*callee),
        _ => walk::written_callee(body, used),
    };
    let named = callee
        .and_then(|callee| program.binding_of(owner, callee))
        .or_else(|| program.binding_of(owner, used));
    let Some(Binding::Declarations {
        module,
        declarations,
    }) = named
    else {
        return Vec::new();
    };
    let kind = |declaration: usize| program.modules[*module].declarations[declaration].kind;
    let mut found = Vec::new();
    for &declaration in declarations {
        let target = (*module, declaration);
        match kind(declaration) {
            DeclarationKind::Constant => found.push(target),
            // FN-4: of a pair, value code calls the value function.
            DeclarationKind::Function(role)
                if declarations.len() == 1 || role == FunctionRole::Value =>
            {
                found.push(target);
            }
            DeclarationKind::Operator => {
                found.extend(selectable(program, (owner, used), target, candidates));
            }
            _ => {}
        }
    }
    found
}

fn body_of(program: &Program, owner: OwnerId) -> Option<&OwnerBody> {
    program
        .body_tree
        .owners
        .get(owner.index())
        .map(|body| &**body)
}

/// What reading the constant or calling the function or candidate `target`
/// evaluates: the constant's expression, and all that the function writes.
fn evaluated(program: &Program, target: (usize, usize)) -> Vec<Pending> {
    let declared = &program.modules[target.0].declarations[target.1];
    let Some((owner, body)) = declared
        .owner
        .and_then(|owner| Some((owner, body_of(program, owner)?)))
    else {
        return Vec::new();
    };
    let keyed = structs_of_type(program, owner, body);
    let roots: Vec<Use> = if declared.kind == DeclarationKind::Constant {
        constant_expression(body).into_iter().collect()
    } else {
        walk::roots(body).collect()
    };
    roots
        .into_iter()
        .map(|root| Pending {
            owner,
            root,
            keyed: keyed.clone(),
        })
        .collect()
}

/// The structs the written type of the constant `body` declares names:
/// what a `{field: value}` in its expression is a value of.
fn structs_of_type(program: &Program, owner: OwnerId, body: &OwnerBody) -> Vec<(usize, usize)> {
    let Some(written) = constant_type(body) else {
        return Vec::new();
    };
    walk::references(body, written)
        .filter_map(|used| struct_named(program, owner, used))
        .collect()
}

fn struct_named(program: &Program, owner: OwnerId, used: Use) -> Option<(usize, usize)> {
    let Binding::Declarations {
        module,
        declarations,
    } = program.binding_of(owner, used)?
    else {
        return None;
    };
    declarations
        .iter()
        .map(|declaration| (*module, *declaration))
        .find(|of| program.modules[of.0].declarations[of.1].kind == DeclarationKind::Struct)
}

/// The labels of `{field: value}`.
fn keyed_labels<'b>(body: &'b OwnerBody, term: &'b Term) -> Vec<&'b str> {
    let Term::Apply { inputs, .. } = term else {
        return Vec::new();
    };
    inputs
        .iter()
        .filter_map(|entry| match body.term(entry.value.term) {
            Term::Apply { inputs, .. } => inputs.first(),
            _ => None,
        })
        .filter_map(|key| walk::field_name(body, key.value))
        .map(|name| &*name.text)
        .collect()
}

/// The defaults of the fields of the struct `of` and its parents that
/// `labels` leaves out. UNIT-9: a struct's own default is its field's, and
/// otherwise the last of its parents, in list order, that has one gives it.
fn omitted_defaults(program: &Program, of: (usize, usize), labels: &[&str]) -> Vec<Pending> {
    let mut found = Vec::new();
    let mut settled: HashSet<&str> = labels.iter().copied().collect();
    let mut seen = HashSet::new();
    let mut structs = vec![of];
    while let Some(of) = structs.pop() {
        if !seen.insert(of) {
            continue;
        }
        let Some((owner, body)) = program.modules[of.0].declarations[of.1]
            .owner
            .and_then(|owner| Some((owner, body_of(program, owner)?)))
        else {
            continue;
        };
        for member in &body.declaration.members {
            if matches!(member.policy, Policy::Field | Policy::Override)
                && let Some(name) = &member.name
                && let Some(default) = default_of(body, member)
                && settled.insert(&name.text)
            {
                let keyed = member
                    .annotation
                    .into_iter()
                    .flat_map(|written| walk::references(body, written))
                    .filter_map(|used| struct_named(program, owner, used))
                    .collect();
                found.push(Pending {
                    owner,
                    root: default,
                    keyed,
                });
            }
        }
        for (slot, parent) in &body.roots {
            if matches!(slot, Slot::Base(_))
                && let Some(parent) = walk::references(body, *parent)
                    .find_map(|used| struct_named(program, owner, used))
            {
                structs.push(parent);
            }
        }
    }
    found
}
