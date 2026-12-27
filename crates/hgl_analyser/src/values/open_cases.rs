//! The cases of a call that only an instance selects, where what the body
//! writes says which they are, each tried for `hgl check --open-calls`
//! (CORE-11): the kinds of a pack key (GEN-17) and the number of a spread's
//! entries (FN-19). A case that no instance is shown to have is marked
//! ([`Basis::Supposed`]). Layer 10: it selects the symbol or the named call again
//! in a reader of its own, so nothing but the observation stays
//! ([`super::reports`]).

use std::cell::RefCell;
use std::collections::BTreeSet;

use hgl_diagnostics::Location;

use super::inference::pack_bounds;
use super::operators::OperatorRead;
use super::pack_entries::{pack_operand, spread_operands};
use super::pack_lengths::{keyed_by_name, only_bounded, pack_lengths};
use super::typer::allowance;
use super::{SourceUse, Typer};
use crate::body::terms::{CoreName, Head, Operand};
use crate::body::{Term, TokenSite};
use crate::declared::names_parameter;
use crate::hir::{BinaryOperator, Callee, Expr, ExprKind, Form, LocalId, PackKey, ValueCategory};
use crate::program::{Binding, DeclarationKind, LocalKind, OperatorRef};
use crate::program_tables::Given;
use crate::selections::Basis;
use crate::types::{CallArguments, Detail, Pack, Scalar, Signature, Type};
use crate::values::fit::{is_integer_literal, whole};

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
        let key = |given: &Given| {
            (given.value.ty == Type::Unknown)
                .then(|| self.pass_key(given.source()))
                .flatten()
        };
        let keys = (key(left), key(right));
        if keys == (None, None) {
            return;
        }
        if self.selects_pass_branch(node) {
            self.report_basis(at, Basis::Constant);
            return;
        }
        // GEN-17: `pack_pass_key_comparison` of an instance, which has the
        // keys themselves: those of two kinds are never equal.
        let compares = matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual);
        let constants = (self.key_constant(left), self.key_constant(right));
        let mut called = false;
        for (one, one_occurs) in self.key_kinds(&keys.0) {
            for (other, other_occurs) in self.key_kinds(&keys.1) {
                let mixed = matches!((&one, &other), (Some(one), Some(other)) if one != other);
                // One pass has one key, wherever its name is written.
                let same = (keys.0.as_ref().zip(keys.1.as_ref()))
                    .is_some_and(|(one, other)| one.pass == other.pass);
                let folds = compares
                    && (one.as_ref().or(constants.0.as_ref()))
                        .zip(other.as_ref().or(constants.1.as_ref()))
                        .is_some_and(|(one, other)| one != other);
                if folds || same && mixed {
                    continue;
                }
                let of_kind = |given: &Given, kind: &Option<Type>| {
                    let mut given = given.clone();
                    if let Some(kind) = kind {
                        given.value.ty = kind.clone();
                        given.retried = false;
                    }
                    given
                };
                let sides = (of_kind(left, &one), of_kind(right, &other));
                // Nothing shows that two passes meet keys of two kinds.
                let occurs = one_occurs && other_occurs && !mixed;
                self.report_case(at, occurs, |typer| {
                    let written = (Vec::new(), false, false);
                    typer.symbol((operator, at), Some(identity), sides, written, None);
                });
                called = true;
            }
        }
        if !called {
            self.report_basis(at, Basis::Constant);
        }
    }

    /// The kinds an operand can have, each with whether an instance is known
    /// to have it: one, `None`, for an operand that is no key of a pass. A
    /// pack of named inputs has a position only where a call gives one, and
    /// a pass that does not say its pack can have either (FN-8, GEN-17).
    fn key_kinds(&self, key: &Option<PassKey>) -> Vec<(Option<Type>, bool)> {
        let position = Some(Type::Scalar(Scalar::I64));
        let name = Some(Type::Scalar(Scalar::Str));
        match key {
            None => vec![(None, true)],
            Some(PassKey { pack: None, .. }) => vec![(position, false), (name, false)],
            Some(PassKey {
                pack: Some(pack), ..
            }) if keyed_by_name(self.env.program, *pack) => vec![(position, false), (name, true)],
            Some(_) => vec![(position, true)],
        }
    }

    /// The type of `given` where it is a constant that a key can equal.
    fn key_constant(&self, given: &Given) -> Option<Type> {
        let read = self.typed_value(given.source().view(), None).ok()?;
        (read.ty().cloned()).filter(|ty| matches!(ty, Type::Scalar(Scalar::I64 | Scalar::Str)))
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

    /// The pass whose key `node` names, where it names one.
    fn pass_key(&self, node: &SourceUse) -> Option<PassKey> {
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
        Some(PassKey {
            pass: *at,
            pack: pass.and_then(|pass| self.pass_domain(&pass)),
        })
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
    /// The first number an instance can have in each range over which the
    /// candidates admit the call alike is tried.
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
        let Some(entry) = self.spread_entry(&spreads) else {
            return;
        };
        let Some((counts, occur)) = self.spread_counts(&spreads, list, operator) else {
            return;
        };
        let at = Location::new(self.env.file, name.span);
        for count in counts {
            let entries: Vec<_> = (0..count)
                .map(|_| (spreads[0].clone(), entry.clone()))
                .collect();
            self.report_case(at, occur, |typer| {
                let read = OperatorRead::Supposed(&entries);
                typer.call_operator_with(name, list, operator, expected, generics, read);
            });
        }
    }

    /// An entry of `spreads`, where each is of the same type whatever the
    /// instance, and as a connection or a value where they all are (FN-6).
    fn spread_entry(&mut self, spreads: &[SourceUse]) -> Option<Expr> {
        let mut entries = Vec::new();
        for spread in spreads {
            let mut entry = None;
            // The entries of a pass are read again: apart, as a case is.
            self.observed_apart(|typer| entry = typer.one_spread_entry(&spread.ungrouped()));
            entries.push(entry.filter(|entry| whole(&entry.ty) && !names_parameter(&entry.ty))?);
        }
        let mut one = entries.pop()?;
        if entries.iter().any(|other| other.ty != one.ty) {
            return None;
        }
        let category = self.category(&one);
        if (entries.iter()).any(|other| self.category(other) != category) {
            one.kind = ExprKind::DeferredPackRead;
        }
        Some(one)
    }

    /// An entry of `spread` as an instance reads it (FN-19): of a pack, one
    /// of the caller's inputs; of a pass, what it computes.
    fn one_spread_entry(&mut self, spread: &SourceUse) -> Option<Expr> {
        let value = |kind, ty| Expr {
            kind,
            ty,
            at: spread.at(),
            category: ValueCategory::Unsettled,
            widened: false,
        };
        if !spread.pack_comprehension() {
            let pack = self.pack_origin(self.pack_named(spread.view())?);
            let ty = self.spread_type(pack, &self.parameter_pack(pack)?.ty);
            let key = PackKey::Position(0);
            return Some(value(ExprKind::PackEntry { pack, key }, ty));
        }
        // `RefCell`: the reader is a shared closure, and says what it read
        // through it.
        let read = RefCell::new(None);
        self.name_pass_tests(&spread.name()?, spread.iteration_body(), |typer, entry| {
            let entry_value = typer.read_source(entry, None);
            let known = entry_value.ty != Type::Unknown;
            // The locals of the pass end with it, so only what the entry is
            // stays. A literal keeps its own type (EXPR-5).
            let kind = match typer.category(&entry_value) {
                _ if is_integer_literal(&entry_value) => entry_value.kind,
                ValueCategory::Value if known => ExprKind::Unread,
                ValueCategory::Connection => ExprKind::Call {
                    callee: Callee::UnreadWithConnection,
                    arguments: Vec::new(),
                    form: Form::Named,
                    text: None,
                    braced: Vec::new(),
                    lifted: false,
                },
                _ => ExprKind::DeferredPackRead,
            };
            let ty = match entry_value.ty {
                Type::Unknown => typer.declared_result(entry).unwrap_or(Type::Unknown),
                ty => ty,
            };
            *read.borrow_mut() = Some(value(kind, ty));
        });
        read.into_inner()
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

    /// How many entries `spread` has in an instance. `None` where they can
    /// have names, or the pack does not say how many.
    fn spread_length(&self, spread: &SourceUse) -> Option<Length> {
        let spread = spread.ungrouped();
        let program = self.env.program;
        if spread.pack_comprehension() {
            let pack = self.pass_domain(&spread)?;
            let (least, most) =
                pack_lengths(program, pack).filter(|_| !keyed_by_name(program, pack))?;
            // CTRL-16: an `if` with no `else` leaves an entry out, for keys
            // that its condition alone tells.
            let mut entry = spread.iteration_body()?.ungrouped();
            while entry.conditional() {
                match entry.branch(false) {
                    Some(otherwise) => entry = otherwise.ungrouped(),
                    None => {
                        return Some(Length {
                            of: LengthOf::Pass(spread.at()),
                            least: 0,
                            most,
                            occurs: false,
                        });
                    }
                }
            }
            return Some(Length {
                of: LengthOf::Types(pack),
                least,
                most,
                occurs: only_bounded(program, pack),
            });
        }
        if self.sliced_pack(spread.view()).is_some() {
            return None;
        }
        let pack = self.pack_origin(self.pack_named(spread.view())?);
        let parameter = self.parameter_pack(pack)?;
        (parameter.pack == Some(Pack::Positional)).then(|| {
            let (least, most) = pack_bounds(parameter, &self.env.signature.generics, None);
            Length {
                of: LengthOf::Entries(pack),
                least,
                most,
                // GEN-6: the operator can bound a candidate's pack further.
                occurs: matches!(self.env.declaration.kind, DeclarationKind::Function(_)),
            }
        })
    }

    /// The numbers of entries to try, and whether instances are known to have
    /// them: the first that `spreads` can have together of each range over
    /// which no parameter fills up and no pack starts or stops taking the
    /// call (FN-18, FN-19, GEN-10). `None` where a range that they may reach
    /// lies past what a call's own rereads would read.
    fn spread_counts(
        &mut self,
        spreads: &[SourceUse],
        list: &SourceUse,
        operator: OperatorRef,
    ) -> Option<(Vec<u64>, bool)> {
        let mut lengths: Vec<(Length, u64)> = Vec::new();
        for spread in spreads {
            let length = self.spread_length(spread)?;
            match lengths.iter_mut().find(|(known, _)| known.of == length.of) {
                // One pack given twice has one length.
                Some((_, times)) => *times += 1,
                None => lengths.push((length, 1)),
            }
        }
        let occur = lengths.iter().all(|(length, _)| length.occurs);
        let program = self.env.program;
        let Detail::Callable(public) =
            &program.modules[operator.module].details[operator.declaration]
        else {
            return None;
        };
        // The positions that written arguments take (EXPR-10, FN-18). The
        // spreads' entries take the others.
        let written = (list.view().arguments())
            .filter(|(label, _)| {
                label.is_none_or(|label| {
                    (public.positional_parameters())
                        .any(|(_, parameter)| parameter.name == label.text.as_ref())
                })
            })
            .count() as u64;
        // Each number of positions taken from which a signature takes others.
        // One that is past `u64` is past every length too.
        let turns = |signature: &Signature| {
            let fixed = signature.positional_parameters().count() as u64;
            let mut turns: Vec<_> = (0..=fixed + 1).map(Some).collect();
            for parameter in &signature.parameters {
                if parameter.pack == Some(Pack::Positional) {
                    let (fewest, most) = pack_bounds(parameter, &signature.generics, None);
                    turns.push(fixed.checked_add(fewest));
                    let past = most.and_then(|most| most.checked_add(1)?.checked_add(fixed));
                    turns.push(past);
                }
            }
            turns
        };
        let mut starts: BTreeSet<u64> = turns(public)
            .into_iter()
            .chain((self.value_candidates(operator).iter()).flat_map(|(.., one)| turns(one)))
            .filter_map(|turn| turn?.checked_sub(written))
            .collect();
        starts.extend([0, 1]);
        // The operator's own bounds reject any other number (GEN-10).
        let taken = (public.parameters.iter())
            .find(|parameter| parameter.pack == Some(Pack::Positional))
            .map(|pack| pack_bounds(pack, &public.generics, None));
        let (least, most) = taken.map_or((0, None), |(fewest, most)| {
            let fixed = public.positional_parameters().count() as u64;
            let entries = |count: u64| Some(count.checked_add(fixed)?.saturating_sub(written));
            let least = if fewest == 0 {
                Some(0)
            } else {
                entries(fewest)
            };
            (least.unwrap_or(u64::MAX), most.and_then(entries))
        });
        let most = [most, most_together(&lengths)].into_iter().flatten().min();
        let allowed = u64::from(allowance(
            self.env.tree().origin(list.site()).written_node_count,
        ));
        let reached = lengths_together(&lengths, allowed);
        let mut counts = Vec::new();
        let ends = (starts.iter().skip(1).copied().map(Some)).chain([None]);
        for (&start, end) in starts.iter().zip(ends) {
            // The last of the range, within what the call and its spreads
            // can have.
            let last = (end.map(|end| end - 1).into_iter().chain(most).min()).unwrap_or(u64::MAX);
            let first = start.max(least);
            let found = (first..=last.min(allowed)).find(|count| reached[*count as usize]);
            if found.is_none() && first <= last && last > allowed {
                return None;
            }
            counts.extend(found);
        }
        Some((counts, occur))
    }
}

/// The key of a pass over a pack that an operand names.
#[derive(PartialEq)]
struct PassKey {
    /// Where the pass declares the key.
    pass: Location,
    /// The type pack, where the pass says which.
    pack: Option<Location>,
}

/// What says how many entries a spread has: two spreads of one have the same
/// number in every instance.
#[derive(PartialEq)]
enum LengthOf {
    /// The entries of a value pack.
    Entries(LocalId),
    /// The types of a type pack, one entry for each.
    Types(Location),
    /// The keys that a pass chooses.
    Pass(Location),
}

/// How many entries a spread can have.
struct Length {
    of: LengthOf,
    least: u64,
    most: Option<u64>,
    /// Whether an instance can have each number between the two.
    occurs: bool,
}

/// The most entries that `lengths` have together, each as many times as it
/// is spread, or `None` for no limit.
fn most_together(lengths: &[(Length, u64)]) -> Option<u64> {
    lengths.iter().try_fold(0u64, |total, (length, times)| {
        total.checked_add(length.most?.checked_mul(*times)?)
    })
}

/// Which numbers up to `limit` are the sum of a number of each of `lengths`.
fn lengths_together(lengths: &[(Length, u64)], limit: u64) -> Vec<bool> {
    let mut reached: Vec<_> = (0..=limit).map(|count| count == 0).collect();
    for (length, times) in lengths {
        let least = length.least.checked_mul(*times);
        let more = length.most.map(|most| most.checked_sub(length.least));
        // The fewest entries of this pack past its least that give a number.
        let mut past: Vec<Option<u64>> = Vec::new();
        for count in 0..=limit {
            let least = least.and_then(|least| count.checked_sub(least));
            past.push(if least.is_some_and(|rest| reached[rest as usize]) {
                Some(0)
            } else {
                (count.checked_sub(*times))
                    .and_then(|before| past[before as usize])
                    .map(|entries| entries + 1)
                    .filter(|entries| more.is_none_or(|more| more >= Some(*entries)))
            });
        }
        reached = past.iter().map(Option::is_some).collect();
    }
    reached
}
