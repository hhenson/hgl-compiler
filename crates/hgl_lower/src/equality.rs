//! How core's structural `==` compares two values of one type (OPS-2): part by part,
//! each by the `==` that its own type selects. Part of lowering: a target asks it where
//! a call names that native, and writes the comparison on its own values.
//!
//! ```text
//! struct Report { grade: Grade, count: i64 }     Parts([Declared(eq_ of Grade), Plain])
//! list<f64>?                                     Nullable(List(Plain))
//! dict<str, set<i64>>                            Dict(Set)
//! ```
//!
//! The analyser records what `==` selects for each part (`Program::part_equality`),
//! with the candidates of a test in view (TST-1).

use hgl_analyser::hir::{Answer, ExprKind};
use hgl_analyser::{NamedKind, PartEqualities, PartEquality, Program, TestCandidateScope, Type};
use hgl_diagnostics::Location;

use crate::instances::Instances;
use crate::types::fields_of;

/// How two values of a type are compared.
#[derive(Debug, Clone, PartialEq)]
pub enum Equality {
    /// They have no parts that are looked at, and no program declares their `==`: a
    /// scalar, a member of an enum, or a change (TYPE-16), whose `==` is the target's.
    Plain,
    /// The fields of a struct or the positions of a tuple, in their order. Each is equal.
    Parts(Vec<Equality>),
    /// Both are null, or both hold equal values (TYPE-14).
    Nullable(Box<Equality>),
    /// They are of one length, and each position is equal.
    List(Box<Equality>),
    /// They have the same members, in any order.
    Set,
    /// They have the same keys, in any order, and the values of each are equal.
    Dict(Box<Equality>),
    /// By a function that a program declares.
    Declared(Box<Declared>),
}

/// The function of a program that compares two values of a part's type.
#[derive(Debug, Clone, PartialEq)]
pub struct Declared {
    /// The type of the part. The function can take a wider one.
    pub ty: Type,
    /// Its module and its position there.
    pub declaration: (usize, usize),
    /// Its instance, as [`Instances::at`] takes it, where it is written by instance.
    pub instance: Option<usize>,
    /// It is a `compare_`, whose outcome is `equivalent` for two equal values (OPS-12).
    /// Otherwise it is an `eq_`.
    pub outcome: bool,
}

/// How core's structural `==` compares two values of `ty` at `at`, with the candidates
/// of `tests` in view (OPS-2, TST-1). The error is the type of the first part whose
/// comparison has no plan: a result, a type that holds itself, or a part that no one
/// candidate compares.
pub fn structural(
    program: &Program,
    instances: &Instances,
    ty: &Type,
    (tests, at): (Option<TestCandidateScope>, Location),
) -> Result<Equality, Box<Type>> {
    let mut comparison = Comparison {
        program,
        instances,
        tests,
        at,
        within: Vec::new(),
    };
    comparison.parts(ty)
}

/// One comparison that is being planned.
struct Comparison<'a> {
    program: &'a Program,
    instances: &'a Instances,
    tests: Option<TestCandidateScope>,
    at: Location,
    /// The types whose parts are being planned, the outermost first.
    within: Vec<Type>,
}

/// OPS-14: a wholly core comparison still needs the collection's
/// representation. Lists and tuples compare by the chosen orders, so do
/// not select a different equality for their elements here.
fn core_plan(ty: &Type) -> Equality {
    match ty {
        Type::Set(_) => Equality::Set,
        Type::Dict { value, .. } => Equality::Dict(Box::new(core_plan(value))),
        Type::List { element, .. } => Equality::List(Box::new(core_plan(element))),
        Type::Tuple(parts) => Equality::Parts(parts.iter().map(core_plan).collect()),
        Type::Nullable(payload) => Equality::Nullable(Box::new(core_plan(payload))),
        _ => Equality::Plain,
    }
}

impl Comparison<'_> {
    /// Two values of `ty`, by what `==` selects for it.
    fn part(&mut self, ty: &Type) -> Result<Equality, Box<Type>> {
        match self.program.part_equality(ty, self.tests) {
            PartEquality::Plain => Ok(core_plan(ty)),
            PartEquality::Structural => self.parts(ty),
            PartEquality::Declared(answer) => self
                .declared(&answer, ty)
                .map(|function| Equality::Declared(Box::new(function)))
                .ok_or_else(|| Box::new(ty.clone())),
            PartEquality::Unselected => Err(Box::new(ty.clone())),
        }
    }

    /// Two values of `ty`, part by part.
    fn parts(&mut self, ty: &Type) -> Result<Equality, Box<Type>> {
        // TYPE-6. The parts of one that holds itself have no end.
        if self.within.contains(ty) {
            return Err(Box::new(ty.clone()));
        }
        self.within.push(ty.clone());
        let planned = self.each_part(ty);
        self.within.pop();
        planned
    }

    fn each_part(&mut self, ty: &Type) -> Result<Equality, Box<Type>> {
        Ok(match ty {
            Type::Tuple(positions) => Equality::Parts(
                positions
                    .iter()
                    .map(|position| self.part(position))
                    .collect::<Result<_, _>>()?,
            ),
            Type::Nullable(payload) => Equality::Nullable(Box::new(self.part(payload)?)),
            Type::List { element, .. } => Equality::List(Box::new(self.part(element)?)),
            Type::Set(_) => Equality::Set,
            Type::Dict { value, .. } => Equality::Dict(Box::new(self.part(value)?)),
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => {
                let fields = fields_of(self.program, ty).ok_or_else(|| Box::new(ty.clone()))?;
                let mut parts = Vec::with_capacity(fields.len());
                for (_, field) in fields {
                    // TYPE-9. The field of an ordinary value holds the payload.
                    let field = self.program.equality_field_type(&field);
                    parts.push(self.part(&field)?);
                }
                Equality::Parts(parts)
            }
            Type::Result { .. } => return Err(Box::new(ty.clone())),
            _ => Equality::Plain,
        })
    }

    /// The function that `answer` names for two values of `ty`.
    fn declared(&self, answer: &Answer, ty: &Type) -> Option<Declared> {
        let Answer::Candidate { module, .. } = answer else {
            return None;
        };
        let call = self.program.part_call(answer, ty, self.tests, self.at)?;
        let ExprKind::Call {
            callee, arguments, ..
        } = &call.kind
        else {
            return None;
        };
        let instance = if self.instances.instanced_call(self.program, callee) {
            let made = self.instances.find_call(self.program, callee, arguments)?;
            Some(made.position())
        } else {
            None
        };
        Some(Declared {
            ty: ty.clone(),
            declaration: callee.declaration()?,
            instance,
            // OPS-12. Core's default `==` reads the outcome of a program's `compare_`.
            outcome: self.program.core() == Some(*module),
        })
    }
}
