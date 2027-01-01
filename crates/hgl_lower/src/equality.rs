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
use hgl_analyser::instance_set::AnswerKey;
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

/// How core's default `==` compares two values of `ty` at `at`, where `order` answers its
/// `compare_(T, T)` (OPS-12, OPS-14). `None` where only the call itself tells: a
/// `compare_` of the program's decides, or a part has no plan.
///
/// Core's `<=>` of two lists or tuples is `equivalent` where that of each position is, of
/// two sets where they have the same members, and of two dictionaries where they have the
/// same keys and `==` holds of the values of each.
pub fn ordered(
    program: &Program,
    instances: &Instances,
    (ty, order): (&Type, &AnswerKey),
    (tests, at): (Option<TestCandidateScope>, Location),
) -> Option<Equality> {
    let mut comparison = Comparison {
        program,
        instances,
        tests,
        at,
        within: Vec::new(),
    };
    comparison.ordered(ty, order)
}

/// Whether `plan`, the plan of two values of `ty`, finds a member of a set or a key of a
/// dictionary for whose type `test` holds (COLL-11). Only what the plan reads is asked:
/// the fields of a struct are, and the inside of a part with a function of its own is not.
pub fn finds_by(
    program: &Program,
    ty: &Type,
    plan: &Equality,
    test: &dyn Fn(&Type) -> bool,
) -> bool {
    let inside = |ty: &Type, plan: &Equality| finds_by(program, ty, plan, test);
    match (ty, plan) {
        (Type::Set(member), Equality::Set) => test(member),
        (Type::Dict { key, value }, Equality::Dict(plan)) => test(key) || inside(value, plan),
        (Type::List { element, .. }, Equality::List(plan)) => inside(element, plan),
        (Type::Nullable(payload), Equality::Nullable(plan)) => inside(payload, plan),
        (Type::Tuple(positions), Equality::Parts(plans)) => positions
            .iter()
            .zip(plans)
            .any(|(ty, plan)| inside(ty, plan)),
        (Type::Named { .. }, Equality::Parts(plans)) => {
            let fields = fields_of(program, ty).into_iter().flatten();
            // TYPE-9. The field of an ordinary value holds the payload.
            fields
                .zip(plans)
                .any(|((_, field), plan)| inside(&program.equality_field_type(&field), plan))
        }
        _ => false,
    }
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

    /// Two values of `ty`, by whether the `compare_` that `order` names is `equivalent`.
    fn ordered(&mut self, ty: &Type, order: &AnswerKey) -> Option<Equality> {
        let AnswerKey::Candidate {
            declaration,
            requirements,
            ..
        } = order
        else {
            return None;
        };
        if self.program.core() != Some(declaration.0) {
            return None;
        }
        Some(match (ty, requirements.as_slice()) {
            (Type::Scalar(_), _) => Equality::Plain,
            (Type::Set(_), _) => Equality::Set,
            (Type::List { element, .. }, [order]) => {
                Equality::List(Box::new(self.ordered(element, order)?))
            }
            // GEN-10. Each position answers the requirement once, in order.
            (Type::Tuple(positions), orders) if positions.len() == orders.len() => Equality::Parts(
                positions
                    .iter()
                    .zip(orders)
                    .map(|(position, order)| self.ordered(position, order))
                    .collect::<Option<_>>()?,
            ),
            (Type::Dict { value, .. }, [equality]) => {
                Equality::Dict(Box::new(self.selected(value, equality)?))
            }
            _ => return None,
        })
    }

    /// Two values of `ty`, by the `eq_` that `equality` names.
    fn selected(&mut self, ty: &Type, equality: &AnswerKey) -> Option<Equality> {
        let AnswerKey::Candidate {
            declaration,
            requirements,
            ..
        } = equality
        else {
            return None;
        };
        if self.program.structural_equality() == Some(*declaration) {
            return self.parts(ty).ok();
        }
        if self.program.core() != Some(declaration.0) {
            return self.part(ty).ok();
        }
        match requirements.as_slice() {
            // OPS-12. Core's default reads the outcome of `<=>`.
            [order] => self.ordered(ty, order).or_else(|| self.part(ty).ok()),
            // NUM-4. Two numbers have a native candidate of their own.
            _ => matches!(ty, Type::Scalar(_)).then_some(Equality::Plain),
        }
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
