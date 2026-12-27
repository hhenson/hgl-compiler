//! The cases of a call that only an instance selects, where they are few
//! and known, each tried for `hgl check --open-calls` (CORE-11): the kinds
//! of a pack key (GEN-17) and the number of a spread's entries (FN-19).
//! Layer 10: it selects the symbol or the named call again and takes it
//! back, so nothing but the observation stays ([`super::reports`]).

use std::cell::Cell;

use hgl_diagnostics::Location;

use super::inference::pack_bounds;
use super::operators::OperatorRead;
use super::pack_entries::{pack_operand, spread_operands};
use super::{SourceUse, Typer};
use crate::body::terms::{CoreName, Head, Operand, Predicate};
use crate::body::{Term, TokenSite};
use crate::declared::names_parameter;
use crate::hir::{BinaryOperator, Expr, ExprKind, ValueCategory};
use crate::program::{Binding, DeclarationKind, LocalKind, OperatorRef};
use crate::program_tables::Given;
use crate::selections::Basis;
use crate::types::{CallArguments, Detail, Scalar, Type};
use crate::values::fit::whole;

/// The most entries of a spread that are tried. A candidate whose pack is
/// for more leaves the call undecided.
const MOST_ENTRIES: u64 = 8;

/// Whether `node` is a symbol with its operands, grouping aside.
fn is_operation(node: &SourceUse) -> bool {
    matches!(
        node.term(),
        Term::Apply {
            head: Head::Identity(CoreName::Binary(_) | CoreName::Unary(_)),
            ..
        }
    )
}

impl Typer<'_> {
    /// A comparison with the key of a pass over a pack. In the condition
    /// that selects the pass's branch it is part of a constant expression
    /// (CTRL-16). Elsewhere the key is an `i64` for a positional entry and a
    /// `str` for a named one (GEN-17), and the comparison is the call for
    /// each: but where the other operand is of the other kind, which is a
    /// constant again.
    pub(super) fn report_key_comparison(
        &mut self,
        node: &SourceUse,
        (operator, at): (BinaryOperator, Location),
        identity: OperatorRef,
        (left, right): (&Given, &Given),
    ) {
        let key =
            |given: &Given| given.value.ty == Type::Unknown && self.names_pass_key(given.source());
        let keys = [key(left), key(right)];
        if !self.observes_every_call() || keys == [false, false] {
            return;
        }
        if self.selects_pass_branch(node) {
            self.report_basis(at, Basis::Constant);
            return;
        }
        for kind in [Type::Scalar(Scalar::I64), Type::Scalar(Scalar::Str)] {
            let [left, right] = [(left, keys[0]), (right, keys[1])].map(|(given, key)| {
                let mut given = given.clone();
                if key {
                    given.value.ty = kind.clone();
                    given.retried = false;
                }
                given
            });
            let other = |given: &Given| {
                whole(&given.value.ty)
                    && given.value.ty != kind
                    && matches!(given.value.ty, Type::Scalar(Scalar::I64 | Scalar::Str))
            };
            if other(&left) || other(&right) {
                continue;
            }
            self.report_case(at, |typer| {
                let written = (Vec::new(), false, false);
                typer.symbol((operator, at), Some(identity), (left, right), written, None);
            });
        }
        self.report_basis(at, Basis::Listed);
    }

    /// CTRL-16: whether `node` stands in the condition of an `if` that is a
    /// constant expression in each pass.
    fn selects_pass_branch(&self, node: &SourceUse) -> bool {
        let mut condition = node.clone();
        while let Some(parent) = condition.parent().filter(is_operation) {
            condition = parent;
        }
        let guards = condition
            .parent()
            .and_then(|parent| parent.guard())
            .is_some_and(|guard| guard.used.term == condition.used.term);
        guards && self.constant_in_pass(&condition)
    }

    /// CTRL-16: an expression "of such a name, generic value parameters,
    /// constants (UNIT-13) and literals", or a test of a pack's keys.
    fn constant_in_pass(&self, node: &SourceUse) -> bool {
        let node = node.ungrouped();
        if is_operation(&node) {
            return [Operand::Left, Operand::Right, Operand::Sole]
                .into_iter()
                .filter_map(|slot| node.operand(slot))
                .all(|operand| self.constant_in_pass(&operand));
        }
        if node.predicate() == Some(Predicate::Membership) {
            return node
                .operand(Operand::Domain)
                .is_some_and(|domain| pack_operand(&domain).is_some());
        }
        match self.binding(&node) {
            Some(Binding::Local { kind, .. }) => matches!(
                kind,
                LocalKind::PackIterationKey | LocalKind::PackKey | LocalKind::GenericParameter
            ),
            Some(Binding::Declarations {
                module,
                declarations,
            }) => declarations.iter().all(|&position| {
                let module = &self.env.program.modules[*module];
                module.declarations[position].kind == DeclarationKind::Constant
            }),
            None => matches!(node.term(), Term::Atom(_)),
        }
    }

    fn names_pass_key(&self, node: &SourceUse) -> bool {
        let node = node.ungrouped();
        node.is_name()
            && matches!(
                self.binding(&node),
                Some(Binding::Local {
                    kind: LocalKind::PackIterationKey,
                    ..
                })
            )
    }

    /// FN-19: a call with a spread whose entries are all of one known type
    /// differs between instances in their number alone. Every number that a
    /// candidate's pack tells apart is tried.
    pub(super) fn report_spread_call(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        operator: OperatorRef,
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
    ) {
        if !self.observes_every_call() || !self.env.instance().is_empty() {
            return;
        }
        let spreads: Vec<_> = spread_operands(list).collect();
        let mut types = spreads.iter().map(|spread| self.spread_entry_type(spread));
        let Some(Some(ty)) = types.next() else {
            return;
        };
        if types.any(|other| other.as_ref() != Some(&ty)) {
            return;
        }
        let Some((least, most)) = self.spread_counts(operator) else {
            return;
        };
        let at = Location::new(self.env.file, name.span);
        let spread = &spreads[0];
        for count in least..=most {
            let entries: Vec<_> = (0..count)
                .map(|_| {
                    let value = Expr {
                        kind: ExprKind::Unread,
                        ty: ty.clone(),
                        at: spread.at(),
                        category: ValueCategory::Unsettled,
                        widened: false,
                    };
                    (spread.clone(), value)
                })
                .collect();
            self.report_case(at, |typer| {
                let read = OperatorRead::Supposed(&entries);
                typer.call_operator_with(name, list, operator, expected, generics, read);
            });
        }
        self.report_basis(at, Basis::Listed);
    }

    /// The type every entry of `spread` has, whatever the instance.
    fn spread_entry_type(&mut self, spread: &SourceUse) -> Option<Type> {
        let spread = spread.ungrouped();
        let ty = if spread.pack_comprehension() {
            // `Cell`: the reader is a shared closure, and says what it read
            // through it.
            let read = Cell::new(None);
            self.name_pass_tests(&spread.name()?, spread.iteration_body(), |typer, entry| {
                let ty = typer.read_source(entry, None).ty;
                read.set(Some(match ty {
                    Type::Unknown => typer.declared_result(entry).unwrap_or(ty),
                    ty => ty,
                }));
            });
            read.into_inner()?
        } else {
            let pack = self.pack_origin(self.pack_named(spread.view())?);
            self.parameter_pack(pack)?.ty.clone()
        };
        (whole(&ty) && !names_parameter(&ty)).then_some(ty)
    }

    /// The result every candidate of the operator `node` calls gives, where
    /// its declaration alone says it (GEN-6d). A candidate of one that
    /// declares a `result` may give the success alone.
    fn declared_result(&self, node: &SourceUse) -> Option<Type> {
        let callee = node.ungrouped().callee()?;
        let Some(Binding::Declarations {
            module,
            declarations,
        }) = self.binding(&callee)
        else {
            return None;
        };
        let [declaration] = declarations.as_slice() else {
            return None;
        };
        let Detail::Callable(signature) = self.env.program.modules[*module]
            .details
            .get(*declaration)?
        else {
            return None;
        };
        signature
            .result
            .clone()
            .filter(|ty| !matches!(ty, Type::Result { .. }))
    }

    /// The least and the most entries to try: one more than any bound a
    /// candidate's pack has, within those of the operator (GEN-10).
    fn spread_counts(&mut self, operator: OperatorRef) -> Option<(u64, u64)> {
        let program = self.env.program;
        let Detail::Callable(public) =
            &program.modules[operator.module].details[operator.declaration]
        else {
            return None;
        };
        let bounds = |signature: &crate::Signature| {
            signature
                .parameters
                .iter()
                .filter(|parameter| parameter.pack.is_some())
                .map(|parameter| pack_bounds(parameter, &signature.generics, None))
                .collect::<Vec<_>>()
        };
        let (least, limit) = *bounds(public).first()?;
        let most = self
            .value_candidates(operator)
            .iter()
            .flat_map(|(.., signature)| bounds(signature))
            .map(|(least, most)| least.max(most.unwrap_or(0)))
            .max()?
            + 1;
        let most = limit.map_or(most, |limit| most.min(limit)).max(least);
        (most <= MOST_ENTRIES).then_some((least, most))
    }
}
