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
use crate::values::requirements::{conjoined_terms, only_names};
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;
use std::cell::RefCell;

/// The most trials for parameters that depend on each other.
const TRIALS: usize = 256;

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
            let mut trials = TRIALS;
            if let Some(held) = self.witness_found(asked, call, (&group, &found), &mut trials) {
                found = held;
            } else {
                let told = |&slot: &usize| self.any_entry_binds(asked, call, slot);
                untold.extend(group.into_iter().filter(|slot| !told(slot)));
            }
        }
        if untold.is_empty() {
            self.judge_found(asked, call, &found, false);
            return;
        }
        let names: Vec<_> = (untold.iter())
            .map(|&slot| format!("`{}`", asked.signature.generics[slot].name))
            .collect();
        let why = format!("no entry of the pack is known to give {}", names.join(", "));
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

    /// The witnessed parameters, those that depend on each other together: a
    /// conjunct names both, or names one and a third parameter that depends on
    /// the other. Each group has its witnesses whatever those of another are.
    fn searched_groups(&self, asked: &Asked<'_>, call: &Pending) -> Vec<Vec<usize>> {
        let program = self.env.program;
        let generics = &asked.signature.generics;
        let left = &call.unwritten;
        let unsettled = |slot: usize| {
            let generic = &generics[slot];
            call.found[slot].is_none()
                && !matches!(generic.kind, GenericKind::Pack { .. })
                && !left.awaited.contains(&generic.at)
        };
        let mut parts = Vec::new();
        conjoined_terms(
            asked.condition,
            &|term| term.predicate() != Some(Predicate::And),
            &mut parts,
        );
        let mut groups: Vec<Vec<usize>> = (0..generics.len())
            .filter(|&slot| unsettled(slot))
            .map(|slot| vec![slot])
            .collect();
        for part in &parts {
            let reads: Vec<_> = part.generic_reads(program).collect();
            let named = |slot: &usize| reads.contains(&generics[*slot].at);
            let (joined, apart): (Vec<_>, Vec<_>) =
                (groups.into_iter()).partition(|group| group.iter().any(named));
            groups = apart;
            if !joined.is_empty() {
                groups.push(joined.concat());
            }
        }
        for group in &mut groups {
            group.retain(|slot| left.witnessed.contains(slot));
            group.sort_unstable();
        }
        groups.retain(|group| !group.is_empty());
        groups.sort_unstable();
        groups
    }

    /// `found` with a value for each parameter of `group` that it lacks, where
    /// some make what names them known to hold. Nothing is reported.
    fn witness_found(
        &mut self,
        asked: &Asked<'_>,
        call: &Pending,
        (group, found): (&[usize], &[Option<Argument>]),
        trials: &mut usize,
    ) -> Option<Vec<Option<Argument>>> {
        let program = self.env.program;
        let declared = &program.modules[asked.callee.0].declarations[asked.callee.1];
        let left = &call.unwritten;
        let mut found = found.to_vec();
        // GEN-3c: one witness may bind another parameter by an equality.
        self.settle_omitted(
            declared,
            &asked.signature.generics,
            &[],
            (&left.defaults[..], &left.awaited),
            &mut found,
        );
        // A choice that a settled conjunct refutes is given up at once.
        let mark = self.mark();
        let before = self.results.diagnostics.len();
        self.judge_found(asked, call, &found, true);
        let held = self.results.diagnostics.len() == before;
        self.take_back(mark, false);
        if !held {
            return None;
        }
        let Some(&slot) = group.iter().find(|&&slot| found[slot].is_none()) else {
            return Some(found);
        };
        for value in self.witnesses(asked, &call.type_packs, slot) {
            *trials = trials.checked_sub(1)?;
            let mut found = found.clone();
            found[slot] = Some(value);
            let held = self.witness_found(asked, call, (group, &found), trials);
            if held.is_some() {
                return held;
            }
        }
        None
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
            for (source, given) in &sources {
                let named = keyed_by_name(program, source.at);
                found.extend((0..given.fewest.min(TRIALS as u64)).map(|index| {
                    let of = (source.at, source.name.clone());
                    indexed_member(of, index.cast_signed(), named, None)
                }));
            }
            for generic in own.iter().filter(|own| own.kind == GenericKind::Type) {
                found.push(Type::Parameter {
                    name: generic.name.clone(),
                    at: generic.at,
                });
            }
            found.extend(parts.into_inner());
            return found.into_iter().map(Argument::Type).collect();
        };
        let mut values: Vec<ConstantValue> = Vec::new();
        for pack in packs {
            // The keys of a pack that takes entries by position count them.
            let positional = (asked.signature.parameters.iter()).any(|parameter| {
                parameter.pack == Some(Pack::Positional)
                    && parameter.type_pack(&asked.signature.generics) == Some(pack.parameter)
            });
            if positional {
                let fewest = (pack.types.iter()).fold(0u64, |sum, ty| {
                    let source = pack.element_source(ty).0;
                    sum.saturating_add(source.map_or(1, |at| self.given_pack(at).fewest))
                });
                let positions = 0..fewest.min(TRIALS as u64);
                values.extend(positions.map(|index| ConstantValue::Int(index.cast_signed())));
            }
        }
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
            *ty == Type::Unknown || of().is_some_and(|of| same_type(&of, ty) == Some(true))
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
        (values.into_iter())
            .map(|value| {
                let text = value.key().unwrap_or_default();
                Argument::Constant(Constant { text, value })
            })
            .collect()
    }

    /// Whether any entry at all gives the parameter at `slot` its value, and the
    /// pack has one: the parameter stands alone beside the name that an `any`
    /// binds, `label == key`, and nothing else asks anything of it.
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
        let [part] = &parts[..] else { return false };
        let local = |node: &SourceUse| -> Option<Location> {
            node.bare_name()?;
            match self.binding(node)? {
                Binding::Local { at, .. } => Some(*at),
                _ => None,
            }
        };
        let read = || {
            let (view, pack) = pack_view(part.iteration_domain()?)?;
            let bound = part.quantifier_name()?;
            let bound = Location::new(part.view().at().file, bound.span);
            let body = part.iteration_body()?.condition_term();
            let (left, right) = (body.operand(Operand::Left)?, body.operand(Operand::Right)?);
            let sides = (local(&left.ungrouped())?, local(&right.ungrouped())?);
            let alone = body.predicate() == Some(Predicate::Equal)
                && (sides == (generic.at, bound) || sides == (bound, generic.at));
            Some((view.bare_name()? == "arg_keys", local(&pack)?, alone))
        };
        let Some((keys, pack, true)) = read() else {
            return false;
        };
        let index = (asked.signature.generics.iter()).position(|generic| generic.at == pack);
        let given = (call.type_packs.iter()).find(|given| Some(given.parameter) == index);
        let has_entry = given.is_some_and(|given| {
            given.types.iter().any(|ty| {
                let source = given.element_source(ty).0;
                source.is_none_or(|at| self.given_pack(at).fewest > 0)
            })
        });
        // GEN-17a: a key is a `str` or an `i64` by the pack it is of.
        let positional = (asked.signature.parameters.iter()).any(|parameter| {
            parameter.pack == Some(Pack::Positional)
                && parameter.type_pack(&asked.signature.generics) == index
        });
        let fits = match &generic.kind {
            GenericKind::Value(Type::Unknown) => keys,
            GenericKind::Value(Type::Scalar(Scalar::Str)) => keys && only_names(program, pack),
            GenericKind::Value(Type::Scalar(Scalar::I64)) => keys && positional,
            GenericKind::Type => !keys,
            _ => false,
        };
        part.quantifier() == Some(CollectionMode::Any) && has_entry && fits
    }
}
