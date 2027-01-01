//! A generic parameter that only a witness among the entries of a pack can bind,
//! `any k in arg_keys(Ts) { n == k }` (GEN-10b), at a call that gives the pack on
//! (GEN-7c). Which entry it is only an instance says. That there is one, for each
//! length the pack can have, is judged here, where the body is declared.
//!
//! A value that makes the whole `requires` hold for every length is a witness in
//! each. So the values that the body knows to be there are tried: an entry
//! that the call writes or a part of its type, a position below the fewest
//! entries, a stated key, a member at such a position, and what the body's own
//! `requires` names. [`super::pending_requires`] judges each trial.

use super::pending_requires::{Asked, Pending, said};
use crate::body::terms::{CollectionMode, Operand, Predicate};
use crate::declared::same_type;
use crate::hir::{PackKey, TypePackArgument};
use crate::program::Binding;
use crate::types::{Argument, Constant, ConstantValue, GenericKind, Pack, Scalar, Type};
use crate::values::operands::{DeclarationOperands, SourceOperands, pack_view};
use crate::values::pack_lengths::{indexed_member, keyed_by_name};
use crate::values::quantifiers::{Connected, Witnesses, binding_any};
use crate::values::requirements::{conjoined_terms, declared_at, only_names};
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;
use std::cell::RefCell;

/// The most trials for parameters that depend on each other.
const TRIALS: usize = 256;

/// What the body of an `any` makes of one entry of its pack (GEN-10b).
enum Takes {
    /// It holds, by this alternative first.
    Always(usize),
    /// No binding makes it hold.
    Never,
    /// It holds with each of these: the alternative, the parameter and its value.
    With(Vec<(usize, usize, Argument)>),
    /// It is not known to hold; the alternatives before this one do not.
    Untold(usize),
}

/// The search of one group.
struct Search {
    /// The trials it has left.
    trials: usize,
    /// Whether a first choice, a parameter and its value, may hold.
    judged: Vec<(usize, Argument, bool)>,
}

impl Asked<'_> {
    /// Whether the callee's pack at `slot` takes entries by position, so that its
    /// keys count them.
    fn counts(&self, slot: usize) -> bool {
        (self.signature.parameters.iter()).any(|parameter| {
            parameter.pack == Some(Pack::Positional)
                && parameter.type_pack(&self.signature.generics) == Some(slot)
        })
    }
}

impl Typer<'_> {
    /// Judges the call where `call` leaves a parameter to a witness.
    pub(super) fn judge_witnessed(&mut self, asked: &Asked<'_>, call: &Pending) {
        let before = self.results.diagnostics.len();
        // What names no parameter that is searched for is judged once.
        self.judge_found(asked, call, &call.found, true);
        if self.results.diagnostics.len() != before {
            return;
        }
        let mut found = call.found.clone();
        let mut untold = Vec::new();
        for group in self.searched_groups(asked, call) {
            let mut search = Search {
                trials: TRIALS,
                judged: Vec::new(),
            };
            let states = (&found[..], &found[..]);
            if let Some(held) = self.witness_found(asked, call, &group, states, &mut search) {
                found = held;
            } else {
                let told = |&slot: &usize| self.any_entry_binds(asked, call, slot);
                untold.extend(group.slots.into_iter().filter(|slot| !told(slot)));
            }
        }
        if untold.is_empty() {
            self.judge_found(asked, call, &found, false);
            return;
        }
        let names: Vec<_> = (untold.iter())
            .map(|&slot| format!("`{}`", asked.signature.generics[slot].name))
            .collect();
        let why = format!(
            "the entries of the pack are not known to give {}",
            names.join(", ")
        );
        self.reject_untold(
            asked.at,
            asked.callee,
            (&call.generics, &call.type_packs),
            (asked.condition, &why),
        );
    }

    /// Judges the `requires` with `found`. With `part`, what names a parameter
    /// that is still searched for, or that one of those binds, is left out.
    fn judge_found(
        &mut self,
        asked: &Asked<'_>,
        call: &Pending,
        found: &[Option<Argument>],
        part: bool,
    ) {
        let (generics, open) = said(asked.signature, found, &call.type_packs);
        let searched: Vec<_> = (open.iter().copied())
            .filter(|at| part && !call.unwritten.awaited.contains(at))
            .collect();
        self.judge_pending(asked, (&generics, &call.type_packs, &open), &searched);
    }

    /// The witnessed parameters with the conjuncts that name them, those that
    /// depend on each other together. Each group has its witnesses whatever those
    /// of another are (GEN-3c.3).
    fn searched_groups(&self, asked: &Asked<'_>, call: &Pending) -> Vec<Connected> {
        let left = &call.unwritten;
        let unsettled = |slot: usize| {
            let at = asked.signature.generics[slot].at;
            call.found[slot].is_none() && !left.awaited.contains(&at)
        };
        let mut groups =
            (self.solver(asked, &call.type_packs)).connected(asked.condition, &unsettled);
        for group in &mut groups {
            group.slots.retain(|slot| left.witnessed.contains(slot));
        }
        groups.retain(|group| !group.slots.is_empty());
        groups
    }

    /// The solver of an instance's call (GEN-3c), over `packs`.
    fn solver<'s>(
        &'s self,
        asked: &'s Asked<'_>,
        packs: &'s [TypePackArgument],
    ) -> Witnesses<'s, 's>
    where
        Self: 's,
    {
        let program = self.env.program;
        Witnesses {
            program,
            declaration: &program.modules[asked.callee.0].declarations[asked.callee.1],
            generics: &asked.signature.generics,
            packs,
            held: &[],
            typer: Some(self),
        }
    }

    /// GEN-3c: gives what an equality, or a default, binds by what `found` has.
    fn close(&self, asked: &Asked<'_>, call: &Pending, found: &mut [Option<Argument>]) {
        let program = self.env.program;
        let left = &call.unwritten;
        self.settle_omitted(
            &program.modules[asked.callee.0].declarations[asked.callee.1],
            &asked.signature.generics,
            &[],
            (&left.defaults[..], &left.awaited),
            found,
        );
    }

    /// `found` with a value for each parameter of `group` that it lacks, where
    /// some make what names them known to hold and are those that each instance
    /// takes. `base` is what was found before. Nothing is reported.
    fn witness_found(
        &mut self,
        asked: &Asked<'_>,
        call: &Pending,
        group: &Connected,
        (base, found): (&[Option<Argument>], &[Option<Argument>]),
        search: &mut Search,
    ) -> Option<Vec<Option<Argument>>> {
        let mut found = found.to_vec();
        self.close(asked, call, &mut found);
        // A choice that a settled conjunct refutes is given up at once.
        let mark = self.mark();
        let before = self.results.diagnostics.len();
        self.judge_found(asked, call, &found, true);
        let held = self.results.diagnostics.len() == before;
        self.take_back(mark, false);
        if !held {
            return None;
        }
        if group.slots.iter().all(|&slot| found[slot].is_some()) {
            return (self.first_for_each(asked, call, group, (base, &found), search))
                .then_some(found);
        }
        // GEN-10b.1–3: an `any` binds the one parameter in its body that nothing
        // has resolved, and a set only one that each of its alternatives names.
        let slot = {
            let solver = self.solver(asked, &call.type_packs);
            (group.terms.iter().filter(|term| binding_any(term)))
                .filter_map(|any| {
                    let body = any.iteration_body()?.condition_term();
                    let open = solver.open_slots(any, &found);
                    let &[slot] = &open[..] else { return None };
                    let binds =
                        group.slots.contains(&slot) && solver.can_supply_slot(any, &body, slot);
                    binds.then_some(slot)
                })
                .min()?
        };
        for value in self.witnesses(asked, &call.type_packs, slot) {
            search.trials = search.trials.checked_sub(1)?;
            let mut found = found.clone();
            found[slot] = Some(value);
            let held = self.witness_found(asked, call, group, (base, &found), search);
            if held.is_some() {
                return held;
            }
        }
        None
    }

    /// GEN-3c.3, GEN-10b.5: whether `found` is the first for every `any` of
    /// `group` in each instance. Where the `any`s take different ones, an
    /// instance binds none. One `any` alone always has a first, and so have those
    /// that ask the same of one parameter.
    fn first_for_each(
        &mut self,
        asked: &Asked<'_>,
        call: &Pending,
        group: &Connected,
        (base, found): (&[Option<Argument>], &[Option<Argument>]),
        search: &mut Search,
    ) -> bool {
        let mut anys: Vec<_> = group.terms.iter().filter(|t| binding_any(t)).collect();
        let mut seen = Vec::new();
        anys.retain(|any| {
            let generics = asked.signature.generics.iter();
            let of = |at| Some((at, self.entry_itself(any, at)?));
            let Some(asks) = generics.map(|generic| generic.at).find_map(of) else {
                return true;
            };
            let first = !seen.contains(&asks);
            seen.push(asks);
            first
        });
        if anys.len() < 2 {
            return true;
        }
        let mut base = base.to_vec();
        self.close(asked, call, &mut base);
        anys.into_iter().all(|any| {
            let (entries, _) = self.known_entries(asked, &call.type_packs, any);
            for entry in &entries {
                let taken = self.takes(asked, call, any, entry, found);
                let first = match taken {
                    Takes::Always(first) => Some(first),
                    Takes::Never => None,
                    Takes::With(_) | Takes::Untold(_) => return false,
                };
                // What another binding takes before that would be first for it.
                let before = match self.takes(asked, call, any, entry, &base) {
                    Takes::Never => Vec::new(),
                    Takes::With(offers) => offers,
                    Takes::Always(alternative) if first == Some(alternative) => Vec::new(),
                    Takes::Untold(from) if first.is_some_and(|first| first <= from) => Vec::new(),
                    Takes::Always(_) if first == Some(0) => Vec::new(),
                    Takes::Always(_) | Takes::Untold(_) => return false,
                };
                for (alternative, slot, value) in before {
                    if first.is_some_and(|first| first <= alternative) {
                        continue;
                    }
                    let judged = (search.judged.iter())
                        .find(|(of, choice, _)| *of == slot && *choice == value)
                        .map(|(_, _, may)| *may);
                    let may = judged.unwrap_or_else(|| {
                        let mut other = base.clone();
                        other[slot] = Some(value.clone());
                        let may = self.may_hold(asked, call, group, other, search);
                        search.judged.push((slot, value, may));
                        may
                    });
                    if may {
                        return false;
                    }
                }
                if first.is_some() {
                    return true;
                }
            }
            false
        })
    }

    /// What the body of `any` makes of one `entry` with what `found` has.
    fn takes(
        &mut self,
        asked: &Asked<'_>,
        call: &Pending,
        any: &SourceUse,
        entry: &TypePackArgument,
        found: &[Option<Argument>],
    ) -> Takes {
        let mut packs = call.type_packs.clone();
        for pack in &mut packs {
            if pack.parameter == entry.parameter {
                *pack = entry.clone();
            }
        }
        let (generics, _) = said(asked.signature, found, &packs);
        let laws = (&asked.laws[..], &[][..]);
        let held = self.condition_part_holds(asked.callee, (&generics, &packs), laws, any);
        if held == Some(false) {
            return Takes::Never;
        }
        let offers = self.solver(asked, &packs).offers(any, found);
        let possible = offers.as_ref().and_then(|offers| offers.first_possible);
        let from = possible.map_or(0, |(_, alternative)| alternative);
        let Some(offers) = offers.filter(|offers| offers.complete) else {
            return Takes::Untold(from);
        };
        // An equality has one alternative. The solver offers none for a member of
        // the body's pack, which is itself all the same.
        let of_equality = (any.iteration_body())
            .is_some_and(|body| body.condition_term().predicate() == Some(Predicate::Equal));
        if held == Some(true) && of_equality {
            return Takes::Always(0);
        }
        let known = offers.matches.iter().find(|one| one.binding.is_none());
        if let Some(known) = known {
            // An earlier alternative that is not told may be the one.
            let first = offers
                .first_possible
                .is_none_or(|first| first == known.rank());
            return if held == Some(true) && first {
                Takes::Always(known.rank().1)
            } else {
                Takes::Untold(from)
            };
        }
        let offered: Vec<_> = (offers.matches.into_iter())
            .filter_map(|one| {
                let alternative = one.rank().1;
                let (slot, value) = one.binding?;
                Some((alternative, slot, value))
            })
            .collect();
        if offered.is_empty() {
            return Takes::Untold(from);
        }
        Takes::With(offered)
    }

    /// Whether an instance may have a binding with what `found` has, by what
    /// `group` asks: nothing refutes it, nor each way to complete it.
    fn may_hold(
        &mut self,
        asked: &Asked<'_>,
        call: &Pending,
        group: &Connected,
        mut found: Vec<Option<Argument>>,
        search: &mut Search,
    ) -> bool {
        self.close(asked, call, &mut found);
        let (generics, _) = said(asked.signature, &found, &call.type_packs);
        let given = (&generics[..], &call.type_packs[..]);
        if (group.terms.iter())
            .any(|term| self.condition_refuses(asked.callee, given, (&asked.laws, &[]), term))
        {
            return false;
        }
        // Only what no settled conjunct refutes takes a trial.
        let Some(left) = search.trials.checked_sub(1) else {
            return true;
        };
        search.trials = left;
        (group.terms.iter().filter(|term| binding_any(term))).all(|any| {
            let (entries, all) = self.known_entries(asked, &call.type_packs, any);
            !all || (entries.iter()).any(|entry| {
                let offers = match self.takes(asked, call, any, entry, &found) {
                    Takes::Never => return false,
                    Takes::Always(_) | Takes::Untold(_) => return true,
                    Takes::With(offers) => offers,
                };
                offers.into_iter().any(|(_, slot, value)| {
                    let mut found = found.clone();
                    found[slot] = Some(value);
                    self.may_hold(asked, call, group, found, search)
                })
            })
        })
    }

    /// The entries of the pack that `any` reads which every instance has in the
    /// same place, each as a pack of its own, and whether those are all: an
    /// entry that the call writes, and a member of a pack given on below its
    /// fewest. The name of a member is known only where it is the one entry of its
    /// pack, and the body states its key.
    fn known_entries(
        &self,
        asked: &Asked<'_>,
        packs: &[TypePackArgument],
        any: &SourceUse,
    ) -> (Vec<TypePackArgument>, bool) {
        let program = self.env.program;
        let own = &self.env.signature.generics;
        let read = || {
            let (view, pack) = pack_view(any.iteration_domain()?)?;
            let at = declared_at(program, &pack)?;
            let given =
                |pack: &&TypePackArgument| asked.signature.generics[pack.parameter].at == at;
            Some((view.bare_name()? == "arg_keys", packs.iter().find(given)?))
        };
        let Some((keys, pack)) = read() else {
            return (Vec::new(), false);
        };
        let mut entries = Vec::new();
        let one = |key, ty| TypePackArgument::keyed(pack.parameter, vec![(key, ty)]);
        for (key, ty) in pack.keys.iter().zip(&pack.types) {
            let Some(at) = pack.element_source(ty).0 else {
                entries.push(one(key.clone(), ty.clone()));
                continue;
            };
            let given = self.given_pack(at);
            let name = match &given.keys[..] {
                [ConstantValue::Str(name)] if given.most == Some(1) => Some(name),
                _ => None,
            };
            let told = !keys || name.is_some() || asked.counts(pack.parameter);
            let source = own.iter().find(|own| own.at == at);
            let Some(source) = source.filter(|_| told) else {
                return (entries, false);
            };
            let known = given.fewest.min(TRIALS as u64);
            let named = keyed_by_name(program, at);
            for index in 0..known {
                let of = (at, source.name.clone());
                let member = indexed_member(of, index.cast_signed(), named, None);
                let position = PackKey::Position(entries.len());
                let key = name.map_or(position, |name| PackKey::Name(name.clone()));
                entries.push(one(key, member));
            }
            if given.most != Some(known) {
                return (entries, false);
            }
        }
        (entries, true)
    }

    /// What the body knows that an entry of `packs` may give the parameter at
    /// `slot` of the callee.
    fn witnesses(
        &self,
        asked: &Asked<'_>,
        packs: &[TypePackArgument],
        slot: usize,
    ) -> Vec<Argument> {
        let program = self.env.program;
        let own = &self.env.signature.generics;
        let mut found = Vec::new();
        let sources: Vec<_> = (packs.iter())
            .flat_map(|pack| &pack.tuple_sources)
            .filter_map(|at| own.iter().find(|own| own.at == *at))
            .map(|source| (source, self.given_pack(source.at)))
            .collect();
        let condition = self.env.declaration.written_condition(program);
        let nodes: Vec<_> = (condition.iter())
            .flat_map(|condition| condition.operations())
            .collect();
        // What the entries that the call writes are known to be.
        let entries = || {
            packs.iter().flat_map(|pack| {
                (pack.keys.iter().zip(&pack.types))
                    .filter(|(_, ty)| pack.element_source(ty).0.is_none())
            })
        };
        // The types and the constants that the `requires` writes, that a written
        // entry has, or a part of one: the `i64` of
        // `any T in types(Us) { T == list<i64> }`.
        let parts = RefCell::new(Vec::new());
        let constants = RefCell::new(Vec::new());
        let stated = (nodes.iter())
            .filter_map(|node| program.written_of(node.owner, node.used))
            .map(|read| &read.ty);
        for ty in entries().map(|(_, ty)| ty).chain(stated) {
            ty.any_part(
                &|part| {
                    let mut parts = parts.borrow_mut();
                    if !parts.contains(part) {
                        parts.push(part.clone());
                    }
                    false
                },
                &|constant| {
                    constants.borrow_mut().push(constant.value.clone());
                    false
                },
            );
        }
        let GenericKind::Value(ty) = &asked.signature.generics[slot].kind else {
            // What is known of a type goes before a member, which may be any.
            found.extend(parts.into_inner());
            for generic in own.iter().filter(|own| own.kind == GenericKind::Type) {
                found.push(Type::Parameter {
                    name: generic.name.clone(),
                    at: generic.at,
                });
            }
            for (source, given) in &sources {
                let named = keyed_by_name(program, source.at);
                found.extend((0..given.fewest.min(TRIALS as u64)).map(|index| {
                    let of = (source.at, source.name.clone());
                    indexed_member(of, index.cast_signed(), named, None)
                }));
            }
            return found.into_iter().map(Argument::Type).collect();
        };
        let mut values: Vec<ConstantValue> = Vec::new();
        values.extend(entries().filter_map(|(key, _)| match key {
            PackKey::Name(name) => Some(ConstantValue::Str(name.clone())),
            PackKey::Position(_) => None,
        }));
        values.extend(sources.iter().flat_map(|(_, given)| given.keys.clone()));
        if *ty == Type::Scalar(Scalar::Bool) {
            values.extend([true, false].map(ConstantValue::Bool));
        }
        values.extend(constants.into_inner());
        for (left, right) in (nodes.iter()).filter_map(SourceUse::predicate_pair) {
            let sides = [left.ungrouped(), right.ungrouped()];
            values.extend((sides.iter()).filter_map(|side| self.source_constant(side, None).ok()));
        }
        values.retain(|value| {
            let of = || crate::constant::given_type(program, value);
            ty.is_unresolved() || of().is_some_and(|of| same_type(&of, ty) == Some(true))
        });
        for generic in own {
            if matches!(&generic.kind, GenericKind::Value(own) if *own == Type::Unknown || own == ty)
            {
                values.push(ConstantValue::Parameter {
                    name: generic.name.clone(),
                    at: generic.at,
                });
            }
        }
        // They may be more than there are trials, so they come last.
        if matches!(ty, Type::Unknown | Type::Hole | Type::Scalar(Scalar::I64)) {
            for pack in packs {
                // The keys of a pack that takes entries by position count them.
                if asked.counts(pack.parameter) {
                    let fewest = (pack.types.iter()).fold(0u64, |sum, ty| {
                        let source = pack.element_source(ty).0;
                        sum.saturating_add(source.map_or(1, |at| self.given_pack(at).fewest))
                    });
                    let positions = 0..fewest.min(TRIALS as u64);
                    values.extend(positions.map(|index| ConstantValue::Int(index.cast_signed())));
                }
            }
        }
        (values.into_iter())
            .map(|value| {
                let text = value.key().unwrap_or_default();
                Argument::Constant(Constant { text, value })
            })
            .collect()
    }

    /// Whether any entry at all gives the parameter at `slot` its value, and the
    /// pack has one: nothing asks anything of it but that an entry is it.
    fn any_entry_binds(&self, asked: &Asked<'_>, call: &Pending, slot: usize) -> bool {
        let program = self.env.program;
        let generic = &asked.signature.generics[slot];
        let mut parts = Vec::new();
        conjoined_terms(
            asked.condition,
            &|term| term.predicate() != Some(Predicate::And),
            &mut parts,
        );
        parts.retain(|part| part.generic_reads(program).any(|at| at == generic.at));
        let asks: Option<Vec<_>> = (parts.iter())
            .map(|part| self.entry_itself(part, generic.at))
            .collect();
        let (keys, pack) = match asks.as_deref() {
            Some([one, others @ ..]) if others.iter().all(|other| other == one) => *one,
            _ => return false,
        };
        let index = (asked.signature.generics.iter()).position(|generic| generic.at == pack);
        let given = (call.type_packs.iter()).find(|given| Some(given.parameter) == index);
        let has_entry = index.is_some_and(|slot| call.nonempty_tail == Some(slot))
            || given.is_some_and(|given| {
                given.types.iter().any(|ty| {
                    let source = given.element_source(ty).0;
                    source.is_none_or(|at| self.given_pack(at).fewest > 0)
                })
            });
        // GEN-17a: a key is a `str` or an `i64` by the pack it is of.
        let positional = index.is_some_and(|index| asked.counts(index));
        let fits = match &generic.kind {
            GenericKind::Value(Type::Unknown | Type::Hole) => keys,
            GenericKind::Value(Type::Scalar(Scalar::Str)) => keys && only_names(program, pack),
            GenericKind::Value(Type::Scalar(Scalar::I64)) => keys && positional,
            GenericKind::Type => !keys,
            _ => false,
        };
        has_entry && fits
    }

    /// The pack that `any` reads where it asks that some entry is the parameter
    /// at `at` itself, `label == key`, and whether it reads the keys.
    fn entry_itself(&self, any: &SourceUse, at: Location) -> Option<(bool, Location)> {
        let local = |node: &SourceUse| -> Option<Location> {
            node.bare_name()?;
            match self.binding(node)? {
                Binding::Local { at, .. } => Some(*at),
                _ => None,
            }
        };
        let (view, pack) = pack_view(any.iteration_domain()?)?;
        let bound = any.quantifier_name()?;
        let bound = Location::new(any.view().at().file, bound.span);
        let body = any.iteration_body()?.condition_term();
        let (left, right) = (body.operand(Operand::Left)?, body.operand(Operand::Right)?);
        let sides = (local(&left.ungrouped())?, local(&right.ungrouped())?);
        let itself = any.quantifier() == Some(CollectionMode::Any)
            && body.predicate() == Some(Predicate::Equal)
            && (sides == (at, bound) || sides == (bound, at));
        itself.then_some((view.bare_name()? == "arg_keys", local(&pack)?))
    }
}
