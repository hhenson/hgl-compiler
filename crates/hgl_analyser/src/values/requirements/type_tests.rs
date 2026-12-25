//! `T is S` as a condition (EXPR-34, CTRL-16): which conditions hold a test of
//! a type, the two types it compares in this reading, what the condition
//! comes to, and how a test of a type or a value names a generic parameter. `control` selects the branch by it, and `expressions` gives a test
//! its value. The relation is the one that a `requires` asks (GEN-3e).

use crate::body::Term;
use crate::body::operators::{BinaryOperator, UnaryOperator};
use crate::body::terms::{Binder, CoreName, Head, Operand, Predicate};
use crate::body::{Use, walk};
use crate::constant::Fault;
use crate::program::Binding;
use crate::type_facts::mentions_any;
use crate::types::{Argument, ConstantValue, Detail, Scalar, Type};
use crate::values::fit::is_or_inherits;
use crate::values::{SourceUse, Typer, tables};
use crate::{codes, error};
use hgl_diagnostics::{Category, Location};
use std::collections::HashSet;

impl Typer<'_> {
    /// CTRL-16, EXPR-34: what an `if` on `condition` selects where that is "a
    /// constant expression that holds a test of a type", and `None` where it
    /// is not one. The answer is not known where the condition names a
    /// generic parameter, or a type that has been reported: each instance
    /// then selects the branch (GEN-7j, condition 2).
    pub(in crate::values) fn type_condition(&self, condition: &SourceUse) -> Option<Option<bool>> {
        self.holds_type_test(condition)
            .then(|| self.constant_condition(condition))?
            .and_then(|read| match read {
                Folded::Holds(holds) => Some(Some(holds)),
                Folded::InInstance => Some(None),
                // It selects none, and fails where it is evaluated.
                Folded::Fails => None,
            })
    }

    /// EXPR-34: "Where the left side names a type, the test is GEN-3e's
    /// `T is S`". The written-type pass has recorded what names one.
    pub(in crate::values) fn tests_type(&self, node: &SourceUse) -> bool {
        node.predicate() == Some(Predicate::Is)
            && node.operand(Operand::Left).is_some_and(|left| {
                tables::names_type(self.env.program, left.owner, left.used)
                    && !self.gives_value(&left)
            })
    }

    /// GEN-13a, condition 4: a parameter whose kind nothing determines is
    /// what the call supplies: a value, in `free<3>()`.
    fn gives_value(&self, left: &SourceUse) -> bool {
        let written = self.env.program.written_of(left.owner, left.used);
        let Some(Type::Parameter { at, .. }) = written.map(|written| &written.ty) else {
            return false;
        };
        let given = self.env.instance().iter().find(|(own, _)| own == at);
        matches!(given, Some((_, Argument::Constant(_))))
    }

    /// EXPR-34, condition 7: "S is a type". Reports the right side of a test
    /// where the call has made it a value.
    pub(in crate::values) fn reject_given_value(&mut self, side: &SourceUse) -> bool {
        let value = self.gives_value(side);
        if value {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_NOT_A_TYPE,
                side.at(),
                "this is given a value, and a test takes a type here".to_string(),
                "EXPR-34",
            ));
        }
        value
    }

    /// EXPR-34: resolves the two types that the test `node` compares in this
    /// reading, for [`Typer::constant_condition`].
    pub(in crate::values) fn resolve_tested_types(&mut self, node: &SourceUse) {
        for side in [Operand::Left, Operand::Right] {
            let Some(side) = node.operand(side) else {
                continue;
            };
            if self.reject_given_value(&side) {
                continue;
            }
            if let Some(ty) = self.written_type_at(side.owner, side.used) {
                let ty = self.project_pack_pass_type(&ty, side.at());
                let key = self.env.tree().annotation_key(side.owner, side.used);
                self.tested_types.insert(key, ty);
            }
        }
    }

    pub(in crate::values) fn holds_type_test(&self, condition: &SourceUse) -> bool {
        condition.operations().any(|part| self.tests_type(&part))
    }

    /// The value of a condition that is a constant expression, by its parts.
    fn constant_condition(&self, condition: &SourceUse) -> Option<Folded> {
        let condition = condition.ungrouped();
        if self.tests_type(&condition) {
            let (left, right) = condition.predicate_pair()?;
            let ty = |side: &SourceUse| {
                let key = self.env.tree().annotation_key(side.owner, side.used);
                (self.tested_types.get(&key))
                    .or_else(|| self.env.written_at(key))
                    .filter(|ty| closed(ty))
            };
            let holds = ty(&left)
                .zip(ty(&right))
                .and_then(|(tested, parent)| is_or_inherits(self.env.program, tested, parent));
            return Some(holds.map_or(Folded::InInstance, Folded::Holds));
        }
        if condition.predicate() == Some(Predicate::Membership) {
            let holds = self.read_pack_condition(&condition, None);
            return Some(holds.map_or(Folded::InInstance, Folded::Holds));
        }
        if let Term::Apply {
            head: Head::Identity(CoreName::Unary(UnaryOperator::Not)),
            ..
        } = condition.term()
            && !condition.configured()
        {
            let read = self.constant_condition(&condition.operand(Operand::Sole)?)?;
            return Some(match read {
                Folded::Holds(holds) => Folded::Holds(!holds),
                read => read,
            });
        }
        if let Term::Apply {
            head: Head::Identity(CoreName::Binary(operator)),
            ..
        } = condition.term()
            && !condition.configured()
        {
            let of_tests = match operator {
                BinaryOperator::And | BinaryOperator::Or => true,
                BinaryOperator::Equal | BinaryOperator::NotEqual => {
                    self.holds_type_test(&condition)
                }
                _ => false,
            };
            if of_tests {
                let left = self.constant_condition(&condition.operand(Operand::Left)?)?;
                let right = self.constant_condition(&condition.operand(Operand::Right)?)?;
                // EXPR-6: "the right operand is evaluated only where the
                // left does not decide". One that fails there says nothing.
                let decides = match operator {
                    BinaryOperator::And => Some(Folded::Holds(false)),
                    BinaryOperator::Or => Some(Folded::Holds(true)),
                    _ => None,
                };
                return Some(match (left, right) {
                    // CTRL-16: a condition that names a generic parameter
                    // selects in each instance, whatever the left decides.
                    (_, Folded::InInstance) => Folded::InInstance,
                    (left, _) if Some(left) == decides => left,
                    (Folded::Holds(left), Folded::Holds(right)) => Folded::Holds(match operator {
                        BinaryOperator::And | BinaryOperator::Or => right,
                        BinaryOperator::Equal => left == right,
                        _ => left != right,
                    }),
                    (Folded::Holds(_), right) => right,
                    (left, _) => left,
                });
            }
        }
        let expected = Type::Scalar(Scalar::Bool);
        let read = self
            .pack_pass_constant(&condition, &expected, None)
            .or_else(|_| self.source_constant(&condition, Some(&expected)));
        match read {
            Ok(ConstantValue::Bool(value)) => Some(Folded::Holds(value)),
            Ok(value) => (self.left_to_instances(&value)).then_some(Folded::InInstance),
            Err(Fault::Failed) => Some(Folded::Fails),
            Err(_) => None,
        }
        .or_else(|| {
            let typed = self.typed_value(condition.view(), Some(&expected)).ok()?;
            typed.evaluation_failed().then_some(Folded::Fails)
        })
    }
}

/// How a type that a test names, or that its value has, names a generic
/// parameter where it is declared (EXPR-34, conditions 3 and 5).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::values) enum Naming {
    /// It names none: each reading judges the test alike.
    Nothing,
    /// It names one, or what gives the type is its instance's to select.
    Within,
    /// The value's type is a type parameter.
    Itself,
}

impl Naming {
    fn of(ty: &Type) -> Self {
        match ty {
            Type::Nullable(inner) | Type::Atomic(inner) => Self::of(inner),
            Type::Parameter { .. } | Type::PackMember { .. } => Self::Itself,
            ty if mentions_any(ty) => Self::Within,
            _ => Self::Nothing,
        }
    }
}

impl Typer<'_> {
    /// EXPR-34, conditions 3 and 5: what the declaration says of the test at
    /// `at`, of a value and an S, each given with the type it has in this
    /// reading. An instance's types name no parameter: it takes what the
    /// declaration's own reading has recorded. Where that has left the branch
    /// to its instances (GEN-7j) the types are looked up as they are written.
    pub(in crate::values) fn test_naming(
        &self,
        at: Location,
        (tested, held): (&SourceUse, &Type),
        (asked, of): (&SourceUse, &Type),
    ) -> Naming {
        let program = self.env.program;
        let (tested, asked) = if self.env.instance().is_empty() {
            let tested = Naming::of(held);
            program.declare_test(at, tested == Naming::Itself);
            (tested, Naming::of(of))
        } else if let Some(of_parameter) = program.declared_test(at) {
            return if of_parameter {
                Naming::Itself
            } else {
                Naming::Within
            };
        } else {
            let asked = program.written_of(asked.owner, asked.used);
            (
                self.value_naming(tested, &mut HashSet::new()),
                asked.map_or(Naming::Within, |written| Naming::of(&written.ty)),
            )
        };
        match (tested, asked) {
            (Naming::Itself, _) => Naming::Itself,
            (Naming::Nothing, Naming::Nothing) => Naming::Nothing,
            _ => Naming::Within,
        }
    }

    /// [`Naming`] of the type that the value written at `node` has in its
    /// declaration. `seen` holds the bindings already looked at.
    fn value_naming(&self, node: &SourceUse, seen: &mut HashSet<Location>) -> Naming {
        if let Some(ty) = self.declared_type(node, seen) {
            return Naming::of(&ty);
        }
        let named = node.operations().any(|part| match part.term() {
            // What an operator or a call gives, an instance selects (GEN-7).
            Term::Apply { head, .. } => !matches!(head, Head::Primitive(_)),
            Term::Ref(_) => match self.env.program.binding_of(part.owner, part.used) {
                Some(Binding::Local { at, .. }) => {
                    seen.insert(*at) && self.binding_naming(&part, *at, seen) != Naming::Nothing
                }
                _ => false,
            },
            _ => false,
        });
        if named {
            Naming::Within
        } else {
            Naming::Nothing
        }
    }

    /// [`Typer::value_naming`] of the binding declared at `at`.
    fn binding_naming(
        &self,
        used: &SourceUse,
        at: Location,
        seen: &mut HashSet<Location>,
    ) -> Naming {
        if let Some(ty) = self.binding_type(used, at, seen) {
            return Naming::of(&ty);
        }
        match self.binding_source(used, at) {
            Some((source, _)) => self.value_naming(&source, seen),
            None => Naming::Within,
        }
    }

    /// The type of `node` as its declaration writes it, where `node` is a name
    /// and a written type says it.
    fn declared_type(&self, node: &SourceUse, seen: &mut HashSet<Location>) -> Option<Type> {
        let node = node.ungrouped();
        if !node.is_name() {
            return None;
        }
        match self.env.program.binding_of(node.owner, node.used)? {
            Binding::Local { at, .. } => self.binding_type(&node, *at, seen),
            Binding::Declarations { .. } => None,
        }
    }

    /// The type of the binding declared at `at`: a parameter's, one written for
    /// a local, that of the name it is initialized with, or an element's of a
    /// list or set that a loop visits.
    fn binding_type(
        &self,
        used: &SourceUse,
        at: Location,
        seen: &mut HashSet<Location>,
    ) -> Option<Type> {
        let module = self.env.module;
        let own = (module.declarations.iter().zip(&module.details))
            .find(|(declaration, _)| std::ptr::eq(*declaration, self.env.declaration));
        if let Some((_, Detail::Callable(signature))) = own
            && let Some(parameter) = signature.parameters.iter().find(|own| own.at == at)
        {
            return Some(parameter.ty.clone());
        }
        let (source, given) = self.binding_source(used, at)?;
        match given {
            Says::Type => {
                let written = self.env.program.written_of(source.owner, source.used)?;
                Some(written.ty.clone())
            }
            Says::Value => self.declared_type(&source, seen),
            Says::Element => match self.declared_type(&source, seen)?.omission_removed() {
                Type::List { element, .. } | Type::Set(element) => Some((**element).clone()),
                _ => None,
            },
            Says::Part => None,
        }
    }

    /// What says the type of the local declared at `at` in the body of `used`.
    fn binding_source(&self, used: &SourceUse, at: Location) -> Option<(SourceUse, Says)> {
        let declares = |binder: &Binder| {
            let name = binder.name.as_ref();
            name.is_some_and(|name| Location::new(self.env.file, name.span) == at)
        };
        let body = used.body();
        (walk::written(body, walk::roots(body)).into_iter()).find_map(|part| {
            let part = used.to(Use {
                term: part.term,
                at: part.site,
            });
            match part.term() {
                Term::Bind { binder } if declares(binder) => match binder.annotation {
                    Some(written) => Some((part.child(written)?, Says::Type)),
                    None => Some((part.child(binder.default?)?, Says::Value)),
                },
                Term::Iterate {
                    domain, binders, ..
                } if binders.iter().any(declares) => {
                    let given = if binders.len() == 1 {
                        Says::Element
                    } else {
                        Says::Part
                    };
                    Some((part.child(*domain)?, given))
                }
                _ => None,
            }
        })
    }
}

/// How what [`Typer::binding_source`] finds says a local's type.
enum Says {
    /// It is the type, as written.
    Type,
    /// It is a value of the type.
    Value,
    /// It is what a loop visits with one name.
    Element,
    /// It is what a loop visits with two.
    Part,
}

/// What a condition that is a constant expression comes to (CTRL-16).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Folded {
    /// It holds, or does not.
    Holds(bool),
    /// It names a generic parameter, or a type that has been reported.
    InInstance,
    /// Its evaluation fails (UNIT-13).
    Fails,
}

/// Whether an instance has nothing more to say of `ty`: it names no generic
/// parameter and no member of a pack, and it is known.
fn closed(ty: &Type) -> bool {
    !ty.any_part(
        &|part| {
            matches!(
                part,
                Type::Parameter { .. }
                    | Type::PackMember { .. }
                    | Type::StripNull(_)
                    | Type::Expansion { .. }
                    | Type::Unknown
            )
        },
        &|constant| constant.value.key().is_none(),
    )
}
