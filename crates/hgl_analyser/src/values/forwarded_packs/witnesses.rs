//! A generic parameter that only a witness among the entries of a pack can bind,
//! `any k in arg_keys(Ts) { n == k }` (GEN-10b), at a call that gives the pack on
//! (GEN-7c). Which entry it is only an instance says. That there is one, for each
//! length the pack can have, is judged here, where the body is declared.
//!
//! A value that makes the whole `requires` hold for every length is a witness in
//! each. So the values that the body knows to be there are tried: a position
//! below the fewest entries, a stated key, a member at such a position, and what
//! the body's own `requires` names. [`super::pending_requires`] judges each trial.

use super::pending_requires::{Asked, Pending, said};
use crate::body::terms::{CollectionMode, Operand, Predicate};
use crate::hir::TypePackArgument;
use crate::program::Binding;
use crate::types::{Argument, Constant, ConstantValue, GenericKind, Pack, Scalar, Type};
use crate::values::operands::{DeclarationOperands, SourceOperands, pack_view};
use crate::values::pack_lengths::{indexed_member, keyed_by_name};
use crate::values::requirements::{conjoined_terms, only_names};
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;
use std::cell::RefCell;

/// The most positions of one pack that are tried, and the most trials of a call.
const POSITIONS: u64 = 8;
const TRIALS: usize = 256;

impl Typer<'_> {
    /// Judges the call where `call` leaves a parameter to a witness.
    pub(super) fn judge_witnessed(&mut self, asked: &Asked<'_>, call: &Pending) {
        let mut trials = TRIALS;
        if self.witness_found(asked, call, call.found.clone(), &mut trials) {
            return;
        }
        let witnessed = &call.unwritten.witnessed;
        if (witnessed.iter()).all(|&slot| self.any_entry_binds(asked, call, slot)) {
            self.judge_pending(asked, (&call.generics, &call.type_packs, &call.open));
            return;
        }
        let names: Vec<_> = (witnessed.iter())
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

    /// Whether some value for each witnessed parameter that `found` lacks makes
    /// the `requires` known to hold. Nothing is reported.
    fn witness_found(
        &mut self,
        asked: &Asked<'_>,
        call: &Pending,
        mut found: Vec<Option<Argument>>,
        trials: &mut usize,
    ) -> bool {
        let program = self.env.program;
        let declared = &program.modules[asked.callee.0].declarations[asked.callee.1];
        let left = &call.unwritten;
        // GEN-3c: one witness may bind another parameter by an equality.
        let defaults = (&left.defaults[..], &left.awaited);
        self.settle_omitted(
            declared,
            &asked.signature.generics,
            &[],
            defaults,
            &mut found,
        );
        let next = left.witnessed.iter().find(|&&slot| found[slot].is_none());
        let Some(&slot) = next else {
            let (generics, open) = said(asked.signature, &found, &call.type_packs);
            let mark = self.mark();
            let before = self.results.diagnostics.len();
            self.judge_pending(asked, (&generics, &call.type_packs, &open));
            let held = self.results.diagnostics.len() == before;
            self.take_back(mark, false);
            return held;
        };
        for value in self.witnesses(asked, &call.type_packs, slot) {
            if *trials == 0 {
                return false;
            }
            *trials -= 1;
            let mut found = found.clone();
            found[slot] = Some(value);
            if self.witness_found(asked, call, found, trials) {
                return true;
            }
        }
        false
    }

    /// What the body knows that an entry of `packs` may give the parameter at
    /// `slot` of the callee.
    fn witnesses(
        &self,
        asked: &Asked<'_>,
        packs: &[TypePackArgument],
        slot: usize,
    ) -> Vec<Argument> {
        let own = &self.env.signature.generics;
        let mut found = Vec::new();
        let sources: Vec<_> = (packs.iter())
            .filter_map(|pack| own.iter().find(|own| Some(own.at) == pack.forwarded_from))
            .map(|source| (source, self.given_pack(source.at)))
            .collect();
        let condition = self.env.declaration.written_condition(self.env.program);
        let nodes: Vec<_> = (condition.iter())
            .flat_map(|condition| condition.operations())
            .collect();
        let GenericKind::Value(ty) = &asked.signature.generics[slot].kind else {
            for (source, given) in &sources {
                let named = keyed_by_name(self.env.program, source.at);
                found.extend((0..given.fewest.min(POSITIONS)).map(|index| {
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
            // A type the `requires` writes, or a part of one: the `i64` of
            // `any T in types(Us) { T == list<i64> }`.
            let written = RefCell::new(Vec::new());
            for node in &nodes {
                if let Some(read) = self.env.program.written_of(node.owner, node.used) {
                    read.ty.any_part(
                        &|part| {
                            let mut written = written.borrow_mut();
                            if !written.contains(part) {
                                written.push(part.clone());
                            }
                            false
                        },
                        &|_| false,
                    );
                }
            }
            found.extend(written.into_inner());
            return found.into_iter().map(Argument::Type).collect();
        };
        let fits = |value: &ConstantValue| match ty {
            Type::Unknown => true,
            Type::Scalar(Scalar::I64) => matches!(value, ConstantValue::Int(_)),
            Type::Scalar(Scalar::Str) => matches!(value, ConstantValue::Str(_)),
            _ => false,
        };
        let mut values: Vec<ConstantValue> = Vec::new();
        for (source, given) in &sources {
            if !keyed_by_name(self.env.program, source.at) {
                let positions = 0..given.fewest.min(POSITIONS);
                values.extend(positions.map(|index| ConstantValue::Int(index.cast_signed())));
            }
            values.extend(given.keys.iter().cloned());
        }
        for number in nodes.iter().filter_map(SourceUse::whole_number) {
            values.extend(i64::try_from(number).ok().map(ConstantValue::Int));
        }
        values.retain(fits);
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
        let has_entry = given
            .and_then(|given| given.forwarded_from)
            .is_some_and(|source| self.given_pack(source).fewest > 0);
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
