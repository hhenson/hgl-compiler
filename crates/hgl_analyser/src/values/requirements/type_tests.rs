//! `T is S` as a condition (EXPR-34, CTRL-16): which conditions hold a test of
//! a type, the two types it compares in this reading, what the condition
//! comes to, and how a test of a value names a generic parameter. `control`
//! selects the branch by it, and `expressions` gives a test its value. The
//! relation is the one that a `requires` asks (GEN-3e).

use crate::body::Term;
use crate::body::operators::{BinaryOperator, UnaryOperator};
use crate::body::origin::TokenSite;
use crate::body::terms::{CoreName, Head, Operand, Predicate};
use crate::constant::Fault;
use crate::program::{LocalKind, Naming};
use crate::type_facts::mentions_any;
use crate::types::{Argument, ConstantValue, Scalar, Type};
use crate::values::fit::{is_or_inherits, whole};
use crate::values::modes::{ArmAdmission, Modes};
use crate::values::operands::SourceOperands;
use crate::values::{SourceUse, Typer, tables};
use crate::{codes, error};
use easy_ext::ext;
use hgl_diagnostics::{Category, Code, Location};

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

    /// Whether a guard asks for a type pack's key (GEN-17c).
    pub(in crate::values) fn holds_pack_membership(condition: &SourceUse) -> bool {
        tables::holds_pack_membership(&condition.store, condition.owner, condition.used)
    }

    /// CTRL-16: a constant guard can wait for an instance's arguments.
    pub(in crate::values) fn condition_needs_instance(&self, condition: &SourceUse) -> bool {
        matches!(self.constant_condition(condition), Some(Folded::InInstance))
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
                    self.holds_type_test(&condition) || Self::holds_pack_membership(&condition)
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

/// The log of rejected instances, taken back.
#[ext(RejectedInstances)]
impl crate::Program {
    /// Forget the instances rejected since there were `kept` of them: a read
    /// whose reports do not stand made them.
    pub(in crate::values) fn keep_rejected(&self, kept: usize) {
        self.rejected_instances.borrow_mut().truncate(kept);
    }
}

/// Which naming a type is.
#[ext(NamingReads)]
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
    /// `at`, of a value of the type `held` and the S `of`, the types they have
    /// in this reading. An instance's types name no parameter: it takes what
    /// the declaration's own reading has recorded, by a trial in a branch that
    /// is left to the instances ([`Typer::name_tests`]).
    pub(in crate::values) fn test_naming(&self, at: Location, held: &Type, of: &Type) -> Naming {
        let program = self.env.program;
        if !self.env.instance().is_empty() {
            // One that the declaration could not type rejects nothing.
            return program.declared_test(at).unwrap_or(Naming::Within);
        }
        let naming = match (Naming::of(held), Naming::of(of)) {
            (Naming::Itself, _) => Naming::Itself,
            (Naming::Nothing, Naming::Nothing) => Naming::Nothing,
            _ => Naming::Within,
        };
        if self.modes.judges_for_instances() {
            // The declaration judges it here, and an instance not again.
            program.declare_test(at, naming.max(Naming::Within));
        } else if self.modes.naming_tests() && whole(held) && whole(of) {
            program.declare_test(at, naming);
        }
        naming
    }

    /// EXPR-34, conditions 3 and 5: reads each of `parts`, which is left to the
    /// instances (GEN-7, GEN-7j), for what the types of the tests `x is S` in
    /// it name in the declaration. A pack key defers the branch but
    /// still requires proof of a called function's requirements (GEN-7c,
    /// GEN-7j.2). Preserve a failed admission trial across rollback.
    pub(in crate::values) fn name_tests(
        &mut self,
        parts: impl IntoIterator<Item = SourceUse>,
        read: impl Fn(&mut Self, &SourceUse),
    ) {
        self.read_deferred_arms(parts, ArmAdmission::Nothing, read);
    }

    /// Read an arm once for its value-test names and, where D2–D4 still
    /// apply, its declaration admission (EXPR-34, GEN-7j).
    pub(in crate::values) fn read_deferred_arms(
        &mut self,
        parts: impl IntoIterator<Item = SourceUse>,
        admission: ArmAdmission,
        read: impl Fn(&mut Self, &SourceUse),
    ) {
        if !self.env.instance().is_empty() {
            return;
        }
        let declared = self.env.inputs.arguments.is_none();
        let admit = declared && admission == ArmAdmission::Whole;
        let loops = declared && admission == ArmAdmission::FieldLoops;
        let choices = (admit || loops).then(|| {
            self.modes.branch_memberships().cloned().unwrap_or_else(|| {
                self.finite_domains()
                    .parameter_memberships()
                    .map(|(at, _)| at)
                    .collect::<std::rc::Rc<[Location]>>()
            })
        });
        let memberships = choices.clone().filter(|_| admit);
        let in_loops = choices.filter(|_| loops);
        for part in parts {
            let tests_value = |inner: SourceUse| {
                matches!(inner.predicate(), Some(Predicate::Is | Predicate::Cast))
                    && !self.tests_type(&inner)
            };
            let key_branch = part
                .parent()
                .and_then(|parent| parent.guard())
                .is_some_and(|guard| guard.ungrouped().predicate() == Some(Predicate::Membership));
            let asked = admit
                || loops
                    && part
                        .operations()
                        .any(|inner| inner.iteration_domain().is_some())
                || (part.operations())
                    .any(|inner| key_branch && inner.callee().is_some() || tests_value(inner));
            // CORE-11: the calls of a part no instance has read yet are asked
            // for. Read for them alone, it says nothing else.
            if !asked && !self.observes_every_call() {
                continue;
            }
            let program = self.env.program;
            let _apart = (!asked).then(|| program.read_apart());
            let mark = self.mark();
            let reports = self.results.diagnostics.len();
            let rejected = program.rejected_instances.borrow().len();
            let allowance = (self.rereads, self.spent);
            if (admit || loops)
                && let Some(parent) = part.parent()
                && let Some(guard) = parent.guard()
                && let Some(then) = parent.branch(true)
            {
                self.flow
                    .assume_admission_guard(guard, then.used == part.used);
            }
            self.with_position(Modes::NAMING_TESTS, true, |typer| {
                typer.with_position(Modes::FIELD_LOOPS, in_loops.clone(), |typer| {
                    typer.with_position(Modes::BRANCH_MEMBERSHIPS, memberships.clone(), |typer| {
                        read(typer, &part);
                    });
                });
            });
            let mut kept = self.results.branch_admissions_since(&mark.results);
            // GEN-7c.4, GEN-7j.2: even outside a field pass, a direct key
            // guard defers selection but still needs proof for calls.
            if key_branch && !admit {
                kept.extend(
                    self.results.diagnostics.as_slice()[reports..]
                        .iter()
                        .filter(|report| {
                            report.code == Code::Catalogued(codes::REQUIRES_UNMET)
                                && report.rule == Some("GEN-7c")
                        })
                        .cloned(),
                );
            }
            self.take_back_observed(mark);
            if !admit {
                // A read for test names does not spend the program's allowance (EXPR-5).
                (self.rereads, self.spent) = allowance;
                self.results.drop_diagnostics(reports);
            }
            program.keep_rejected(rejected);
            for report in kept.into_iter().filter(|_| asked) {
                if !self.results.diagnostics.as_slice().contains(&report) {
                    // An arm around this one keeps what this one's loops said.
                    if self.modes.field_loops().is_some() && !self.modes.admitting_branch() {
                        self.results.record_branch_admission(&report);
                    }
                    self.report_branch_admission(report);
                }
            }
        }
    }

    /// [`Typer::name_tests`] of a whole body whose declaration takes a type
    /// pack: what its ordinary reading has of an entry says no type (FN-19).
    pub(in crate::values) fn name_pack_tests(
        &mut self,
        body: &SourceUse,
        read: impl Fn(&mut Self, &SourceUse),
    ) {
        let signature = self.env.signature;
        let packs = (signature.parameters.iter())
            .any(|parameter| parameter.type_pack(&signature.generics).is_some());
        self.name_tests(packs.then(|| body.clone()), read);
    }

    /// [`Typer::name_tests`] of the passes over the keys of a type pack,
    /// which only an instance has (GEN-17): `body` is read once, with `key`
    /// as the name it binds.
    pub(in crate::values) fn name_pass_tests(
        &mut self,
        key: &TokenSite,
        body: Option<SourceUse>,
        read: impl Fn(&mut Self, &SourceUse),
    ) {
        let at = Location::new(self.env.file, key.span);
        self.name_tests(body, |typer, body| {
            typer.declare(&key.text, at, LocalKind::Iteration, Type::Unknown, true);
            read(typer, body);
        });
    }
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
pub(super) fn closed(ty: &Type) -> bool {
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
