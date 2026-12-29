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
//! counts, whichever branch a call takes.
//!
//! [`ConstantValue::Named`]: crate::types::ConstantValue::Named

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::body::terms::{Head, Literal, Policy, Role};
use crate::body::walk;
use crate::body::{OwnerBody, OwnerId, Slot, Term, Use, WrittenForm};
use crate::constant_terms::{constant_expression, constant_type, default_of};
use crate::program::{Binding, DeclarationKind, Program};

/// What such a value is, for a message that needs a constant.
pub(crate) const LEFT_OUT: &str = "it reads a `zoned_datetime` written without its offset, which \
     is found only when the program runs: write the offset, as in \
     `@2026-09-03T09:30+01:00[Europe/London]`";

/// The answers for the constants and functions followed so far.
#[derive(Default)]
pub(crate) struct Followed(RefCell<HashMap<(usize, usize), bool>>);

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
/// through once.
pub(crate) fn reads_left_out_offset(
    program: &Program,
    (owner, root): (OwnerId, Use),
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
        // TYPE-18: `type(e)` does not evaluate `e`.
        for written in walk::written_short_of(body, [root], |form| form == WrittenForm::TypeOf) {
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
            let named = walk::written_callee(body, used)
                .and_then(|callee| program.binding_of(owner, callee))
                .or_else(|| program.binding_of(owner, used));
            let Some(Binding::Declarations {
                module,
                declarations,
            }) = named
            else {
                continue;
            };
            let [declaration] = declarations.as_slice() else {
                continue;
            };
            let target = (*module, *declaration);
            if !matches!(
                program.modules[target.0].declarations[target.1].kind,
                DeclarationKind::Constant | DeclarationKind::Function(_)
            ) {
                continue;
            }
            match followed.0.borrow().get(&target) {
                Some(true) => return true,
                Some(false) => continue,
                None => {}
            }
            if seen.insert(target) {
                pending.extend(evaluated(program, target));
            }
        }
    }
    // Nothing reached reads one, so none of what was followed does.
    let mut followed = followed.0.borrow_mut();
    followed.extend(seen.into_iter().map(|target| (target, false)));
    false
}

impl Followed {
    /// Keeps the answer for the constant `key`.
    pub(crate) fn keep(&self, key: (usize, usize), reads: bool) {
        self.0.borrow_mut().insert(key, reads);
    }
}

fn body_of(program: &Program, owner: OwnerId) -> Option<&OwnerBody> {
    program
        .body_tree
        .owners
        .get(owner.index())
        .map(|body| &**body)
}

/// What reading the constant or calling the function `target` evaluates:
/// the constant's expression, and all that the function writes.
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
