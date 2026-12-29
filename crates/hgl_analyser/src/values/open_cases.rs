//! The cases of a call that only an instance selects, where what the body
//! writes says which they are, each tried for `hgl check --open-calls`
//! (CORE-11): the kinds of a pack key (GEN-17) and the number of a spread's
//! entries (FN-19). A case that no instance is shown to have is marked
//! ([`Basis::Supposed`]). Layer 10: it selects the symbol or the named call again
//! in a reader of its own, so nothing but the observation stays
//! ([`super::reports`]).

use crate::values::candidates::GivenOperands;
use crate::values::operands::SourceOperands;
use std::cell::RefCell;
use std::collections::BTreeSet;

use hgl_diagnostics::Location;

use super::inference::pack_bounds;
use super::lifting::join_categories;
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
use crate::selections::{Basis, Outcome};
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
    /// candidates admit the call alike is tried, and apart for each category
    /// that the entries can have together (GEN-5o).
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
        let Some(entries) = self.spread_entries(&spreads) else {
            return;
        };
        let Some(trials) = self.spread_trials(&spreads, &entries, list, operator) else {
            return;
        };
        let at = Location::new(self.env.file, name.span);
        for lengths in &trials.lengths {
            let supposed: Vec<_> = (spreads.iter().zip(&entries).zip(lengths))
                .flat_map(|(given, &length)| (0..length).map(move |_| given))
                .map(|(spread, entry)| (spread.clone(), entry.clone()))
                .collect();
            self.report_case(at, trials.occur, |typer| {
                let read = OperatorRead::Supposed(&supposed);
                typer.call_operator_with(name, list, operator, expected, generics, read);
            });
        }
        if trials.untried {
            let reason = "The analyser does not try as many entries as a spread can have.";
            self.report_member(at, None, (None, Outcome::NotJudged { reason }));
        }
    }

    /// An entry of each of `spreads`, where all are of one type whatever the
    /// instance. A literal beside an entry that is none is ranked by where it
    /// stands (GEN-5h), which the lengths alone do not say: `None`.
    fn spread_entries(&mut self, spreads: &[SourceUse]) -> Option<Vec<Expr>> {
        let mut entries: Vec<Expr> = Vec::new();
        for spread in spreads {
            let mut entry = None;
            // The entries of a pass are read again: apart, as a case is.
            self.observed_apart(|typer| entry = typer.one_spread_entry(&spread.ungrouped()));
            let entry = entry.filter(|entry| whole(&entry.ty) && !names_parameter(&entry.ty))?;
            if let Some(first) = entries.first()
                && (first.ty != entry.ty || is_integer_literal(first) != is_integer_literal(&entry))
            {
                return None;
            }
            entries.push(entry);
        }
        (!entries.is_empty()).then_some(entries)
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
                occurs: matches!(
                    self.env.declaration.kind,
                    DeclarationKind::Function(_)
                        | DeclarationKind::Mesh
                        | DeclarationKind::Dispatch
                ),
            }
        })
    }

    /// The lengths of `spreads` to try, whose `entries` these are: for each
    /// category that the entries of an instance can have together (FN-6), and
    /// each range of [`Typer::entry_ranges`], the first number that they can
    /// have. `None` where the lengths of one are not known.
    fn spread_trials(
        &mut self,
        spreads: &[SourceUse],
        entries: &[Expr],
        list: &SourceUse,
        operator: OperatorRef,
    ) -> Option<Trials> {
        let mut packs: Vec<SpreadPack> = Vec::new();
        // The pack of each spread. One given twice has one length.
        let mut of = Vec::new();
        for (spread, entry) in spreads.iter().zip(entries) {
            let length = self.spread_length(spread)?;
            let category = self.category(entry);
            let known = packs.iter().position(|known| known.length.of == length.of);
            if let Some(known) = known {
                let pack = &mut packs[known];
                pack.times += 1;
                pack.category = join_categories(pack.category, category);
            } else {
                packs.push(SpreadPack {
                    length,
                    times: 1,
                    category,
                });
            }
            of.push(known.unwrap_or(packs.len() - 1));
        }
        let ranges = self.entry_ranges(list, operator)?;
        let allowed = u64::from(allowance(
            self.env.tree().origin(list.site()).written_node_count,
        ));
        let mut trials = Trials::of(&packs, &ranges, allowed);
        for lengths in &mut trials.lengths {
            *lengths = of.iter().map(|&pack| lengths[pack]).collect();
        }
        Some(trials)
    }

    /// The ranges of the number of entries the spreads of `list` give, the
    /// first and the last of each, over which no parameter fills up and no
    /// pack starts or stops taking the call (FN-18, FN-19, GEN-10), within
    /// what the operator itself takes.
    fn entry_ranges(&mut self, list: &SourceUse, operator: OperatorRef) -> Option<Vec<(u64, u64)>> {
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
        let most = most.unwrap_or(u64::MAX);
        let ends = (starts.iter().skip(1).map(|next| next - 1)).chain([u64::MAX]);
        let ranges = (starts.iter().zip(ends))
            .map(|(&start, end)| (start.max(least), end.min(most)))
            .filter(|(first, last)| first <= last);
        Some(ranges.collect())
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

/// A pack that a call spreads.
struct SpreadPack {
    length: Length,
    /// How often the call spreads it.
    times: u64,
    /// What its entries are together (FN-6).
    category: ValueCategory,
}

/// The lengths of a call's spreads that are tried.
struct Trials {
    /// For each trial, the length of each pack, and then of each spread as
    /// they are written.
    lengths: Vec<Vec<u64>>,
    /// Whether instances are known to have them.
    occur: bool,
    /// Whether an instance may have others that a call's own rereads would
    /// not read, which stay undecided.
    untried: bool,
}

impl Trials {
    /// For each category that the entries of `packs` can have together, and
    /// each of `ranges`, the first number up to `allowed` that they can have.
    ///
    /// A connection decides the category, and then an unsettled entry. So
    /// whether a pack is empty matters only where the packs that never are
    /// leave the category open. Each choice then says of one pack that it has
    /// an entry, and leaves the others free. A choice is worked out only
    /// where it can reach a range that none before it did, and is dropped
    /// before the next: one table is held, whatever the number of packs.
    fn of(packs: &[SpreadPack], ranges: &[(u64, u64)], allowed: u64) -> Self {
        use ValueCategory::{Connection, Unsettled, Value};
        let mut trials = Trials {
            lengths: Vec::new(),
            occur: packs.iter().all(|pack| pack.length.occurs),
            untried: false,
        };
        let sure = (packs.iter())
            .filter(|pack| pack.length.least > 0)
            .fold(Value, |sure, pack| join_categories(sure, pack.category));
        for category in [Value, Unsettled, Connection] {
            if join_categories(category, sure) != category {
                continue;
            }
            let brings =
                |pack: &SpreadPack| pack.category == category && pack.length.most != Some(0);
            // Two packs of the same bounds bring it in the same numbers.
            let alike = |one: &SpreadPack, other: &SpreadPack| {
                (one.times, one.length.least, one.length.most)
                    == (other.times, other.length.least, other.length.most)
            };
            let choices: Vec<_> = if sure == category {
                vec![None]
            } else {
                (0..packs.len())
                    .filter(|&index| brings(&packs[index]))
                    .filter(|&index| {
                        !(packs[..index].iter())
                            .any(|before| brings(before) && alike(before, &packs[index]))
                    })
                    .map(Some)
                    .collect()
            };
            let mut found: Vec<Option<Vec<u64>>> = vec![None; ranges.len()];
            let mut past = vec![false; ranges.len()];
            for given in choices {
                if found.iter().all(Option::is_some) {
                    break;
                }
                let bounds = Bounds::of(packs, category, given);
                let (least, most) = Bounds::together(&bounds);
                // Whether a range has a number from `start` on that this
                // choice may give.
                let reaches = |range: usize, start: u64, end: u64| {
                    let (first, last) = ranges[range];
                    first.max(least).max(start) <= last.min(most).min(end)
                };
                for (range, past) in past.iter_mut().enumerate() {
                    *past |= reaches(range, allowed.saturating_add(1), u64::MAX);
                }
                let left: Vec<_> = (0..ranges.len())
                    .filter(|&range| found[range].is_none() && reaches(range, 0, allowed))
                    .collect();
                if left.is_empty() {
                    continue;
                }
                let sums = Sums::of(bounds, most.min(allowed));
                for range in left {
                    let (first, last) = ranges[range];
                    found[range] =
                        (first..=last.min(sums.limit)).find_map(|count| sums.lengths(count));
                }
            }
            // The rest of a range past the limit is not known to be empty.
            trials.untried |= (found.iter().zip(past)).any(|(found, past)| found.is_none() && past);
            trials.lengths.extend(found.into_iter().flatten());
        }
        trials
    }
}

/// How many entries a pack has in one choice, and how often it is spread.
struct Bounds {
    least: u64,
    most: Option<u64>,
    times: u64,
}

impl Bounds {
    /// Those of `packs` where nothing they give outranks `category`, and the
    /// pack `given` has an entry.
    fn of(packs: &[SpreadPack], category: ValueCategory, given: Option<usize>) -> Vec<Self> {
        let of_pack = |(index, pack): (usize, &SpreadPack)| Bounds {
            least: (pack.length.least).max(u64::from(given == Some(index))),
            most: if join_categories(category, pack.category) == category {
                pack.length.most
            } else {
                Some(0)
            },
            times: pack.times,
        };
        packs.iter().enumerate().map(of_pack).collect()
    }

    /// The fewest and the most entries that `packs` give together. One past
    /// `u64`, or with no limit, is its largest number.
    fn together(packs: &[Self]) -> (u64, u64) {
        let sum = |of: &dyn Fn(&Self) -> u64| {
            (packs.iter()).fold(0u64, |total, pack| {
                total.saturating_add(of(pack).saturating_mul(pack.times))
            })
        };
        let most = sum(&|pack| pack.most.unwrap_or(u64::MAX));
        (sum(&|pack| pack.least), most)
    }
}

/// The numbers of entries that some packs give together, up to a limit.
struct Sums {
    packs: Vec<Bounds>,
    limit: u64,
    /// For each pack, whether it and those before it can give a number: a
    /// byte for each.
    reached: Vec<Vec<bool>>,
}

impl Sums {
    fn of(packs: Vec<Bounds>, limit: u64) -> Self {
        #[cfg(test)]
        tests::TABLES.with_borrow_mut(tests::Tables::made);
        let mut reached: Vec<Vec<bool>> = Vec::new();
        for pack in &packs {
            let least = pack.least.checked_mul(pack.times);
            let more = pack.most.map(|most| most.saturating_sub(pack.least));
            // The fewest entries past its least with which the pack gives a
            // number. Of the packs before it only whether they can is kept.
            let mut past: Vec<Option<u64>> = Vec::new();
            for count in 0..=limit {
                let rest = least.and_then(|least| count.checked_sub(least));
                let others = rest.is_some_and(|rest| gives(reached.last(), rest));
                past.push(if others {
                    Some(0)
                } else {
                    (count.checked_sub(pack.times))
                        .and_then(|before| past[before as usize])
                        .map(|entries| entries + 1)
                        .filter(|entries| more.is_none_or(|more| *entries <= more))
                });
            }
            reached.push(past.iter().map(Option::is_some).collect());
        }
        Self {
            packs,
            limit,
            reached,
        }
    }

    /// A length of each pack with which they give `count` entries together.
    fn lengths(&self, mut count: u64) -> Option<Vec<u64>> {
        if !gives(self.reached.last(), count) {
            return None;
        }
        let mut lengths = Vec::new();
        for (index, pack) in self.packs.iter().enumerate().rev() {
            let before = index.checked_sub(1).map(|index| &self.reached[index]);
            let length = (pack.least..=count / pack.times)
                .find(|length| gives(before, count - length * pack.times))?;
            count -= length * pack.times;
            lengths.push(length);
        }
        lengths.reverse();
        Some(lengths)
    }
}

/// Whether the packs that `reached` is of can give `count` entries: with no
/// pack, none.
fn gives(reached: Option<&Vec<bool>>, count: u64) -> bool {
    reached.map_or(count == 0, |reached| reached[count as usize])
}

#[cfg(test)]
impl Drop for Sums {
    fn drop(&mut self) {
        tests::TABLES.with_borrow_mut(tests::Tables::dropped);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ValueCategory::{Connection, Unsettled, Value};

    /// How many [`Sums`] a test made, and how many it held at once.
    #[derive(Default)]
    pub(super) struct Tables {
        made: usize,
        live: usize,
        most: usize,
    }

    impl Tables {
        pub(super) fn made(&mut self) {
            self.made += 1;
            self.live += 1;
            self.most = self.most.max(self.live);
        }

        pub(super) fn dropped(&mut self) {
            self.live -= 1;
        }
    }

    thread_local! {
        pub(super) static TABLES: RefCell<Tables> = RefCell::default();
    }

    fn pack(
        index: usize,
        (least, most, times): (u64, Option<u64>, u64),
        category: ValueCategory,
    ) -> SpreadPack {
        SpreadPack {
            length: Length {
                of: LengthOf::Entries(index),
                least,
                most,
                occurs: true,
            },
            times,
            category,
        }
    }

    /// The trials, how many tables they took and how many were held at once.
    fn tried(packs: &[SpreadPack], ranges: &[(u64, u64)], allowed: u64) -> (Trials, usize, usize) {
        TABLES.take();
        let trials = Trials::of(packs, ranges, allowed);
        let tables = TABLES.take();
        assert_eq!(tables.live, 0);
        (trials, tables.made, tables.most)
    }

    /// 480 connections that can each be empty: the first pack brings every
    /// number, so one table is made, and never one for each pack.
    #[test]
    fn many_optional_connections_take_one_table_at_a_time() {
        let ranges = [(0, 0), (1, 1), (2, u64::MAX)];
        let mut packs: Vec<_> = (0..479)
            .map(|i| pack(i, (0, Some(1), 1), Connection))
            .collect();
        packs.push(pack(479, (0, None, 1), Connection));
        let (trials, made, held) = tried(&packs, &ranges, 40);
        // Empty: one with no entry. A connection: one entry, and two.
        let counts: Vec<u64> = (trials.lengths.iter())
            .map(|one| one.iter().sum())
            .collect();
        assert_eq!((counts, trials.untried), (vec![0, 1, 2], false));
        // The empty choice takes one too.
        assert_eq!((made, held), (2, 1));

        // Each is spread twice, so no choice gives an odd number. Those of
        // the same bounds are one choice.
        let twice: Vec<_> = (0..480)
            .map(|i| pack(i, (0, Some(1), 2), Connection))
            .collect();
        let (trials, made, held) = tried(&twice, &[(0, 0), (1, 1), (3, 3)], 40);
        assert_eq!((trials.lengths.len(), trials.untried), (1, false));
        assert_eq!((made, held), (2, 1));

        // Packs of different bounds are different choices, one after another.
        let apart: Vec<_> = (1..=12)
            .map(|i| pack(i, (0, Some(1), 2 * i as u64), Connection))
            .collect();
        let (_, made, held) = tried(&apart, &[(1, 1), (3, 3), (5, 5)], 40);
        assert!(made > 1, "{made}");
        assert_eq!(held, 1);
    }

    /// Every category and range that some lengths give has a trial, and no
    /// other: held against all lengths of small packs.
    #[test]
    fn the_trials_are_those_that_lengths_give() {
        let (allowed, unbounded) = (3, 7);
        let ranges = [(0, 0), (1, 2), (3, 3), (4, 5), (6, u64::MAX)];
        let mut kinds = Vec::new();
        for bounds in [
            (0, Some(1)),
            (1, Some(2)),
            (0, None),
            (2, None),
            (0, Some(0)),
        ] {
            for times in [1, 2] {
                for category in [Value, Unsettled, Connection] {
                    kinds.push(((bounds.0, bounds.1, times), category));
                }
            }
        }
        for (one, &first) in kinds.iter().enumerate() {
            for &second in &kinds[one..] {
                for third in [((0, Some(1), 1), Connection), ((1, Some(1), 1), Value)] {
                    let packs: Vec<_> = [first, second, third]
                        .into_iter()
                        .enumerate()
                        .map(|(index, (bounds, category))| pack(index, bounds, category))
                        .collect();
                    let said = |lengths: &[u64]| {
                        let count: u64 = (lengths.iter().zip(&packs))
                            .map(|(length, pack)| length * pack.times)
                            .sum();
                        let category = (lengths.iter().zip(&packs))
                            .filter(|(length, _)| **length > 0)
                            .fold(Value, |all, (_, pack)| join_categories(all, pack.category));
                        let range = ranges.iter().position(|(a, b)| (*a..=*b).contains(&count));
                        (count, (category as usize, range.unwrap()))
                    };
                    let all = |pack: &SpreadPack| {
                        pack.length.least..=pack.length.most.unwrap_or(unbounded)
                    };
                    let (mut within, mut past) = (BTreeSet::new(), BTreeSet::new());
                    for a in all(&packs[0]) {
                        for b in all(&packs[1]) {
                            for c in all(&packs[2]) {
                                let (count, case) = said(&[a, b, c]);
                                if count <= allowed {
                                    within.insert(case);
                                } else {
                                    past.insert(case);
                                }
                            }
                        }
                    }
                    let (trials, _, held) = tried(&packs, &ranges, allowed);
                    let cases: Vec<_> = trials.lengths.iter().map(|one| said(one).1).collect();
                    let what = format!("{first:?}, {second:?}, {third:?}: {:?}", trials.lengths);
                    assert_eq!(cases.len(), within.len(), "{what}");
                    assert_eq!(cases.into_iter().collect::<BTreeSet<_>>(), within, "{what}");
                    for lengths in &trials.lengths {
                        assert!(
                            (lengths.iter().zip(&packs)).all(|(one, pack)| all(pack).contains(one)),
                            "{what}"
                        );
                    }
                    // A range that only longer spreads reach is left undecided.
                    // One may be named that parity keeps empty.
                    if past.difference(&within).next().is_some() {
                        assert!(trials.untried, "{what}");
                    }
                    assert!(held <= 1, "{what}");
                }
            }
        }
    }
}
