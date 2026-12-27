//! The cases of a call that only an instance selects, where what the body
//! writes says which they are, each tried for `hgl check --open-calls`
//! (CORE-11): the kinds of a pack key (GEN-17) and the number of a spread's
//! entries (FN-19). Layer 10: it selects the symbol or the named call again
//! in a reader of its own, so nothing but the observation stays
//! ([`super::reports`]).

use std::cell::Cell;
use std::collections::BTreeSet;

use hgl_diagnostics::Location;

use super::inference::pack_bounds;
use super::operators::OperatorRead;
use super::pack_entries::{pack_operand, spread_operands};
use super::pack_lengths::{keyed_by_name, pack_lengths};
use super::typer::allowance;
use super::{SourceUse, Typer};
use crate::body::terms::{CoreName, Head, Operand};
use crate::body::{Term, TokenSite};
use crate::declared::names_parameter;
use crate::hir::{BinaryOperator, Expr, ExprKind, ValueCategory};
use crate::program::{Binding, LocalKind, OperatorRef};
use crate::program_tables::Given;
use crate::selections::Basis;
use crate::types::{CallArguments, Detail, Pack, Scalar, Type};
use crate::values::fit::whole;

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
    /// (CTRL-16). Elsewhere it is the call for each kind of key the pack has
    /// (GEN-17), but where it compares keys of two kinds: a constant again.
    pub(super) fn report_key_comparison(
        &mut self,
        node: &SourceUse,
        (operator, at): (BinaryOperator, Location),
        identity: OperatorRef,
        (left, right): (&Given, &Given),
    ) {
        if !self.observes_every_call() {
            return;
        }
        let pack = |given: &Given| {
            (given.value.ty == Type::Unknown)
                .then(|| self.pass_pack(given.source()))
                .flatten()
        };
        let packs = [pack(left), pack(right)];
        if packs == [None, None] {
            return;
        }
        if self.selects_pass_branch(node) {
            self.report_basis(at, Basis::Constant);
            return;
        }
        let program = self.env.program;
        let named = (packs.iter().flatten())
            .any(|pack| pack.is_none_or(|pack| keyed_by_name(program, pack)));
        let compares = matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual);
        let kinds = [Type::Scalar(Scalar::I64), Type::Scalar(Scalar::Str)];
        let mut called = false;
        for kind in kinds.iter().take(if named { 2 } else { 1 }) {
            // GEN-17: `pack_pass_key_comparison` of an instance, which has
            // the key itself.
            let folds = |given: &Given, key: &Option<_>| {
                key.is_none()
                    && (self.typed_value(given.source().view(), None).ok()).is_some_and(|read| {
                        read.ty().is_some_and(|ty| ty != kind && kinds.contains(ty))
                    })
            };
            if compares && (folds(left, &packs[0]) || folds(right, &packs[1])) {
                continue;
            }
            let of_kind = |given: &Given, key: &Option<_>| {
                let mut given = given.clone();
                if key.is_some() {
                    given.value.ty = kind.clone();
                    given.retried = false;
                }
                given
            };
            let sides = (of_kind(left, &packs[0]), of_kind(right, &packs[1]));
            self.report_case(at, |typer| {
                let written = (Vec::new(), false, false);
                typer.symbol((operator, at), Some(identity), sides, written, None);
            });
            called = true;
        }
        if !called {
            self.report_basis(at, Basis::Constant);
        }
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

    /// CTRL-16: whether the constant reader takes `node`, with the keys of
    /// the passes around it still to come. It reads a pack's membership only
    /// in an instance.
    fn constant_in_pass(&self, node: &SourceUse) -> bool {
        let node = node.ungrouped();
        if Self::holds_pack_membership(&node) && is_operation(&node) {
            return [Operand::Left, Operand::Right, Operand::Sole]
                .into_iter()
                .filter_map(|slot| node.operand(slot))
                .all(|operand| self.constant_in_pass(&operand));
        }
        Self::holds_pack_membership(&node) || self.source_constant(&node, None).is_ok()
    }

    /// For the name of a pack's key in a pass, the pack: `Some(None)` where
    /// the pass does not say which.
    fn pass_pack(&self, node: &SourceUse) -> Option<Option<Location>> {
        let node = node.ungrouped();
        let Some(Binding::Local {
            at,
            kind: LocalKind::PackIterationKey,
        }) = node.is_name().then(|| self.binding(&node)).flatten()
        else {
            return None;
        };
        let pass = std::iter::successors(node.parent(), SourceUse::parent).find(|pass| {
            pass.iteration_domain().is_some()
                && (pass.name()).is_some_and(|name| Location::new(self.env.file, name.span) == *at)
        });
        Some(pass.and_then(|pass| self.pass_domain(&pass)))
    }

    /// GEN-17: the type pack whose keys `pass` reads.
    fn pass_domain(&self, pass: &SourceUse) -> Option<Location> {
        let pack = pack_operand(&pass.iteration_domain()?)?;
        match self.binding(&pack)? {
            Binding::Local {
                at,
                kind: LocalKind::GenericParameter,
            } => Some(*at),
            _ => None,
        }
    }

    /// FN-19: a call with a spread whose entries are all of one known type
    /// and have no names differs between instances in their number alone.
    /// Each number an instance can have from which another candidate admits
    /// the call is tried.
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
        let Some(counts) = self.spread_counts(&spreads, list, operator) else {
            return;
        };
        let at = Location::new(self.env.file, name.span);
        let spread = &spreads[0];
        for count in counts {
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

    /// The fewest and the most entries of `spread` in an instance. `None`
    /// where they can have names, or the pack does not say how many.
    fn spread_length(&self, spread: &SourceUse) -> Option<(u64, Option<u64>)> {
        let spread = spread.ungrouped();
        let program = self.env.program;
        if spread.pack_comprehension() {
            let pack = self.pass_domain(&spread)?;
            let (least, most) =
                pack_lengths(program, pack).filter(|_| !keyed_by_name(program, pack))?;
            // CTRL-16: an `if` with no `else` leaves an entry out.
            let mut entry = spread.iteration_body()?.ungrouped();
            while entry.conditional() {
                match entry.branch(false) {
                    Some(otherwise) => entry = otherwise.ungrouped(),
                    None => return Some((0, most)),
                }
            }
            return Some((least, most));
        }
        if self.sliced_pack(spread.view()).is_some() {
            return None;
        }
        let pack = self.pack_origin(self.pack_named(spread.view())?);
        let parameter = self.parameter_pack(pack)?;
        (parameter.pack == Some(Pack::Positional))
            .then(|| pack_bounds(parameter, &self.env.signature.generics, None))
    }

    /// The numbers of entries to try: the least an instance can have, and
    /// each at which a candidate starts or stops taking the call (GEN-10).
    /// `None` where one of them is more than a call's own rereads would read.
    fn spread_counts(
        &mut self,
        spreads: &[SourceUse],
        list: &SourceUse,
        operator: OperatorRef,
    ) -> Option<BTreeSet<u64>> {
        let (mut least, mut most) = (0, Some(0));
        for spread in spreads {
            let (fewest, limit) = self.spread_length(spread)?;
            least += fewest;
            most = most.zip(limit).map(|(most, limit)| most + limit);
        }
        let program = self.env.program;
        let Detail::Callable(public) =
            &program.modules[operator.module].details[operator.declaration]
        else {
            return None;
        };
        // The parameters the spread's first entries are given to: those
        // before the pack that no written argument takes (EXPR-10).
        let mut fixed = 0;
        for (label, _) in list.view().arguments() {
            fixed -= i64::from(label.is_none());
        }
        let named: Vec<_> = (list.view().arguments())
            .filter_map(|(label, _)| Some(label?.text.to_string()))
            .collect();
        fixed += (public.parameters.iter())
            .take_while(|parameter| parameter.pack.is_none())
            .filter(|parameter| !named.contains(&parameter.name))
            .count() as i64;
        let mut turns = vec![0, 1];
        for (.., signature) in self.value_candidates(operator) {
            for parameter in signature.parameters.iter().filter(|one| one.pack.is_some()) {
                let (fewest, limit) = pack_bounds(parameter, &signature.generics, None);
                turns.push(fewest);
                turns.extend(limit.map(|limit| limit + 1));
            }
        }
        let counts: BTreeSet<_> = turns
            .into_iter()
            .filter_map(|turn| u64::try_from(i64::try_from(turn).ok()? + fixed).ok())
            .filter(|count| *count > least && most.is_none_or(|most| *count <= most))
            .chain([least])
            .collect();
        let allowed = allowance(self.env.tree().origin(list.site()).written_node_count);
        counts
            .last()
            .is_none_or(|most| *most <= u64::from(allowed))
            .then_some(counts)
    }
}
