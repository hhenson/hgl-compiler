//! The equality of each part of a value that core's structural `==`
//! compares (OPS-2), recorded for the transpiler. Part of the typing
//! pass ([`super`]).
//!
//! OPS-2: "Two lists, and two tuples, are equal when they are of one
//! length and each position is equal ... A field, a position, and a
//! value is equal as `==` of its own type has it, at every depth: by the
//! candidate selected for that type, a `compare_` or a more specific
//! `eq_` where it has one, and this structural one again where it has
//! neither." Core's native `eq_<T>`, which `==` selects for a type with
//! no `compare_`, is that structural one. Where it is answered for a
//! type, the candidate `==` selects for each part's type is selected
//! here and recorded with the program ([`Program::equality`]): a target
//! that writes the structural comparison calls it.
//!
//! What `==` selects for a type is what core's `ne_<T>`, "the complement
//! of `==`" (OPS-12), is answered with for it: its one requirement is
//! `eq_(T, T) -> bool`. Where that is the structural candidate again, its
//! own answering records the parts of that part, and so on at every
//! depth. A type met again, as a struct that holds a list of itself, is
//! recorded once.

use crate::hir::Answer;
use crate::program::Equality;
use crate::types::{Argument, Detail, Type};
use crate::{DeclarationKind, Program, Role};

use super::Typer;
use super::fit::whole;

impl Typer<'_> {
    /// Where `(module, declaration)` is core's structural `eq_<T>` and
    /// `generics` gives it a whole type, record what `==` selects for
    /// the type of each of that type's parts (module docs).
    pub(in crate::values) fn note_parts(
        &mut self,
        (module, declaration): (usize, usize),
        generics: &[Argument],
    ) {
        let program = self.env.program;
        if structural_equality(program) != Some((module, declaration)) {
            return;
        }
        let [Argument::Type(ty)] = generics else {
            return;
        };
        if !whole(ty) {
            return;
        }
        for part in parts(program, ty) {
            self.note_equality(part);
        }
    }

    /// Record what `==` selects for two values of `ty` (OPS-2, OPS-12),
    /// once for `ty` and the test candidates in view (TST-1).
    pub(in crate::values) fn note_equality(&mut self, ty: Type) {
        let program = self.env.program;
        if !whole(&ty) {
            return;
        }
        let Some(complement) = complement(program) else {
            return;
        };
        let scope = self.env.test_candidates;
        {
            let mut recorded = program.equalities.borrow_mut();
            if recorded
                .iter()
                .any(|equality| equality.ty == ty && equality.test_candidates == scope)
            {
                return;
            }
            // Recorded before it is answered, so that a part met again
            // on the way is not answered a second time.
            recorded.push(Equality {
                ty: ty.clone(),
                test_candidates: scope,
                answer: Answer::Unread,
            });
        }
        let answer = self
            .answers(complement.0, complement.1, &[Argument::Type(ty.clone())])
            .into_iter()
            .next()
            .unwrap_or(Answer::Unread);
        if let Some(equality) = program
            .equalities
            .borrow_mut()
            .iter_mut()
            .find(|equality| equality.ty == ty && equality.test_candidates == scope)
        {
            equality.answer = answer;
        }
    }
}

/// The parts of a value of `ty` that core's structural `==` compares,
/// each by its own type's `==` (OPS-2): a tuple's positions, a
/// nullable's payload, a list's element, a dictionary's value and a
/// concrete struct's fields. A set's members are its keys, and a value
/// typed as an abstract struct is compared by core's `compare_`
/// (OPS-14): neither has parts here.
pub(crate) fn parts(program: &Program, ty: &Type) -> Vec<Type> {
    match ty {
        Type::Tuple(positions) => positions.clone(),
        Type::Nullable(payload) => vec![(**payload).clone()],
        Type::List { element, .. } => vec![(**element).clone()],
        Type::Dict { value, .. } => vec![(**value).clone()],
        Type::Named {
            module,
            declaration,
            ..
        } if !abstract_struct(program, (*module, *declaration)) => {
            program.field_types(ty).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// True where the struct `(module, declaration)` is one another inherits
/// from: an abstract struct (TYPE-6).
fn abstract_struct(program: &Program, (module, declaration): (usize, usize)) -> bool {
    program.modules.iter().any(|unit| {
        unit.details.iter().any(|detail| {
            matches!(detail, Detail::Struct(read) if read.parents.iter().any(|parent| matches!(
                parent,
                Type::Named { module: m, declaration: d, .. } if *m == module && *d == declaration
            )))
        })
    })
}

/// Core's native `eq_<T>(lhs: T, rhs: T) requires !compare_(T, T)`: the
/// structural `==` of OPS-2.
pub(crate) fn structural_equality(program: &Program) -> Option<(usize, usize)> {
    core_candidate(program, "eq_", |kind| {
        matches!(kind, DeclarationKind::NativeCandidate(Role::Value, _))
    })
}

/// Core's `ne_<T>(lhs: T, rhs: T) requires eq_(T, T) -> bool` (OPS-12).
fn complement(program: &Program) -> Option<(usize, usize)> {
    core_candidate(program, "ne_", |kind| {
        matches!(kind, DeclarationKind::Implementation(Role::Value, _))
    })
}

/// Core's candidate named `name`, of a kind `kind` admits, with one
/// generic parameter.
fn core_candidate(
    program: &Program,
    name: &str,
    kind: impl Fn(DeclarationKind) -> bool,
) -> Option<(usize, usize)> {
    let core = program.core()?;
    let unit = &program.modules[core];
    unit.declarations
        .iter()
        .enumerate()
        .find(|(index, declared)| {
            declared.name == name
                && kind(declared.kind)
                && matches!(
                    unit.details.get(*index),
                    Some(Detail::Callable(signature)) if signature.generics.len() == 1
                )
        })
        .map(|(index, _)| (core, index))
}
