//! What a call or a construction resolves of the generic parameters that
//! neither it, its place nor its arguments say anything of: what the
//! `requires` binds, and then the defaults (GEN-2d, GEN-3c). Part of the
//! `requires` checks ([`super`]).

use crate::body::terms::Predicate;
use crate::constant::ConstantTypes;
pub(in crate::values) use crate::constant_terms::take_defaults;
use crate::declared::substitute_within;
use crate::hir;
use crate::program::Declaration;
use crate::types::{Argument, Constant, ConstantValue, GenericKind, GenericParameter, Type};
use crate::values::fit::whole;
use crate::values::inference::defaulted_argument;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::requirements::RequirementSource;
use crate::values::{SourceUse, Typer, quantifiers};
use hgl_diagnostics::Location;
use std::collections::HashSet;

/// Where each argument that [`Typer::settle_omitted`] resolved is from. One
/// entry for each generic parameter; `false` in all is what was known.
#[derive(Clone, Default)]
pub(in crate::values) struct Omitted {
    /// It was resolved here, by the `requires` or by a default.
    pub(in crate::values) resolved: Vec<bool>,
    /// It is a default, or a binding that is known only from defaults.
    pub(in crate::values) fallback: Vec<bool>,
    /// It is the parameter's own default.
    pub(in crate::values) defaulted: Vec<bool>,
}

impl Omitted {
    /// The parameters that took their own defaults, by position.
    pub(in crate::values) fn defaults(&self) -> Vec<usize> {
        let defaulted = self.defaulted.iter().enumerate();
        defaulted
            .filter_map(|(index, &defaulted)| defaulted.then_some(index))
            .collect()
    }

    /// Takes back what was resolved here, leaving what was known before.
    pub(in crate::values) fn withdraw(&self, found: &mut [Option<Argument>]) {
        for (value, &resolved) in found.iter_mut().zip(&self.resolved) {
            if resolved {
                *value = None;
            }
        }
    }
}

impl Typer<'_> {
    /// Resolves what is not yet `found` of the generic parameters of
    /// `declaration`, whose packs hold `packs`.
    ///
    /// GEN-2d: "Defaults are taken together and last of all: each parameter
    /// that what is written, the place, the arguments and what `requires`
    /// binds, by an equality or a positive `any` (GEN-3, GEN-10), leave
    /// unresolved takes its default", and "`requires` may then bind another
    /// parameter from the defaults". So no binding is ever compared with a
    /// default that it comes before, nor taken from one that is replaced.
    ///
    /// An argument still to settle may decide a parameter at one of `late`
    /// (GEN-12): leave its type binding open while reading the pending argument.
    pub(in crate::values) fn settle_omitted(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
        (defaults, late): (&[Option<Constant>], &HashSet<Location>),
        found: &mut [Option<Argument>],
    ) -> Omitted {
        let mut held: Vec<Location> = generics
            .iter()
            .filter(|generic| !matches!(generic.kind, GenericKind::Value(_)))
            .map(|generic| generic.at)
            .filter(|at| late.contains(at))
            .collect();
        if self.modes.graph() && !self.env.signature.generics.is_empty() {
            for at in quantifiers::pending_pack_generics(
                self.env.program,
                declaration,
                generics,
                packs,
                found,
            ) {
                if !held.contains(&at) {
                    held.push(at);
                }
            }
        }
        let known: Vec<bool> = found.iter().map(Option::is_some).collect();
        self.bind_unheld(declaration, generics, (packs, &held), found);
        let before_defaults: Vec<bool> = found.iter().map(Option::is_some).collect();
        // GEN-2d.2, GEN-10b: a default does not stand in for a witness that
        // only the caller's instances can choose.
        if (found.iter().zip(defaults)).any(|(found, default)| found.is_none() && default.is_some())
        {
            let search = quantifiers::Witnesses {
                program: self.env.program,
                declaration,
                generics,
                packs,
                held: &held,
                typer: Some(self),
            };
            let withheld = search.withheld(found);
            held.extend(withheld.into_iter().map(|slot| generics[slot].at));
        }
        let bind = |found: &mut [Option<Argument>]| {
            self.bind_unheld(declaration, generics, (packs, &held), found);
        };
        let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
        let mut defaulted = vec![false; generics.len()];
        take_defaults(
            found,
            |index, found| {
                if held.contains(&generics[index].at) {
                    return None;
                }
                let default = defaults.get(index)?.clone()?;
                let default = (default, declaration.typing_owner());
                let argument = defaulted_argument(self, default, index, &own, found);
                defaulted[index] = argument.is_some();
                argument
            },
            bind,
        );
        let resolved = (known.iter().zip(&*found))
            .map(|(known, found)| !known && found.is_some())
            .collect();
        let fallback = (before_defaults.iter().zip(&*found))
            .map(|(before, found)| !before && found.is_some())
            .collect();
        Omitted {
            resolved,
            fallback,
            defaulted,
        }
    }

    /// GEN-2d, FN-17d: apply defaults together after inference. A
    /// bare function reference takes only template bindings. A list size may
    /// still come from a late argument. A member lookup consumes its key
    /// without supplying a binding for it.
    pub(in crate::values) fn callback_defaults(
        &mut self,
        (at, allow_defaults): (Location, bool),
        declared: &Declaration,
        generics: &[GenericParameter],
        equations: &[(&Type, &Type)],
        packs: &[hir::TypePackArgument],
        found: &mut [Option<Argument>],
    ) -> Option<(HashSet<Location>, Vec<usize>)> {
        // GEN-2d: infer_value binds a parameter at a value position,
        // including inside lists and tuples. An expression such as N * 2
        // only reads N, so it cannot postpone the default.
        let mut late = HashSet::new();
        let mut defaults = vec![None; generics.len()];
        for (index, generic) in generics.iter().enumerate() {
            if found[index].is_some() {
                continue;
            }
            let at = generic.at;
            if equations.iter().any(|(pattern, actual)| {
                !whole(actual)
                    && pattern.any_part_within(
                        &|part| matches!(part, Type::Parameter {at: named, ..} if *named == at),
                        &|constant| crate::values::unification::binds_value(&constant.value, at),
                        &|part| !matches!(part, Type::PackMember { .. }),
                    )
            }) {
                late.insert(at);
            } else if allow_defaults {
                defaults[index] = self.default_constant(declared, generic);
            }
        }
        if !allow_defaults {
            return Some((late, Vec::new()));
        }
        // Resolve dependencies in either declaration order, then check
        // the defaults actually taken at their resolved types (GEN-8c).
        let defaulted = self
            .settle_omitted(declared, generics, packs, (&defaults, &late), found)
            .defaults();
        if !defaulted.is_empty() {
            let reported = self.results.diagnostics.len();
            self.generic_defaults(at, declared, generics, &defaulted, found);
            if self.results.diagnostics.len() != reported {
                return None;
            }
        }
        // A default that reads a late argument also waits for it. A
        // cycle with no such source supplies no value (GEN-2d.3).
        loop {
            let before = late.len();
            for (generic, default) in generics.iter().zip(&defaults) {
                if let Some(default) = default
                    && late.iter().any(|at| default.value.names_one_of(&[*at]))
                {
                    late.insert(generic.at);
                }
            }
            if late.len() == before {
                return Some((late, defaulted));
            }
        }
    }

    /// What the `requires` of `declaration` binds of its parameters from
    /// those `found`, by an equality of types or of values, or by a positive
    /// `any`, to a fixed point (GEN-3c, GEN-10b). It replaces nothing.
    pub(in crate::values) fn bind_by_requirement(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
        found: &mut [Option<Argument>],
    ) {
        self.bind_unheld(declaration, generics, (packs, &[]), found);
    }

    /// A type equality may supply a value and vice versa. Close both before
    /// choosing a witness and after each offer (GEN-3c).
    pub(in crate::values) fn close_equalities(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
        held: &[Location],
        state: &mut [Option<Argument>],
        bound: &mut dyn FnMut(usize, SourceUse),
    ) {
        loop {
            let before = state.iter().filter(|argument| argument.is_some()).count();
            quantifiers::bind_type_equalities(
                (self.env.program, Some(self)),
                declaration,
                generics,
                packs,
                held,
                state,
            );
            self.generic_value_equalities(declaration, generics, held, state, bound);
            if state.iter().filter(|argument| argument.is_some()).count() == before {
                break;
            }
        }
    }

    /// [`Typer::bind_by_requirement`], leaving any parameter at `held`
    /// untouched (GEN-3c, GEN-10b, GEN-12).
    pub(in crate::values) fn bind_unheld(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        (packs, held): (&[hir::TypePackArgument], &[Location]),
        found: &mut [Option<Argument>],
    ) {
        self.offered_requirement_bindings(
            declaration,
            generics,
            (packs, held),
            packs,
            found,
            &mut |_, _| {},
        );
    }

    /// MAP-2, GEN-17: a contextual literal can supply a witness, but its
    /// provisional type cannot refute an `each` before fit_pack_literals.
    /// Check all conjuncts with the other entries, then admission checks
    /// the same condition with the fitted literals.
    pub(in crate::values) fn bind_before_literal_fit(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
        contextual: &[(usize, usize)],
        found: &mut [Option<Argument>],
    ) {
        let mut known = packs.to_vec();
        for &(parameter, position) in contextual {
            if let Some(ty) = known
                .iter_mut()
                .find(|pack| pack.parameter == parameter)
                .and_then(|pack| pack.types.get_mut(position))
            {
                *ty = Type::Unknown;
            }
        }
        self.offered_requirement_bindings(
            declaration,
            generics,
            (packs, &[]),
            &known,
            found,
            &mut |_, _| {},
        );
    }

    /// GEN-3c.3: settle a call or a private diagnostic trial. Return
    /// true only when a complete set of offers was refuted. A contextual
    /// literal can offer its provisional type, but only fitted entries
    /// in `known` can disprove a trial.
    /// Report only actual plain equality bindings, never private trials.
    pub(in crate::values) fn offered_requirement_bindings(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        (packs, held): (&[hir::TypePackArgument], &[Location]),
        known: &[hir::TypePackArgument],
        found: &mut [Option<Argument>],
        bound: &mut dyn FnMut(usize, SourceUse),
    ) -> bool {
        let program = self.env.program;
        let Some(condition) = declaration.written_condition(program) else {
            return false;
        };
        self.close_equalities(declaration, generics, packs, held, found, bound);
        let close = |state: &mut [Option<Argument>]| {
            self.close_equalities(declaration, generics, packs, held, state, &mut |_, _| {});
        };
        if !found
            .iter()
            .enumerate()
            .any(|(i, value)| value.is_none() && !packs.iter().any(|pack| pack.parameter == i))
        {
            return false;
        }
        let target = std::cell::LazyCell::new(|| super::declaration_index(program, declaration));
        let search = quantifiers::Witnesses {
            program,
            declaration,
            generics,
            packs,
            held,
            typer: Some(self),
        };
        let fitted = quantifiers::Witnesses {
            packs: known,
            ..search
        };
        search.settle(&condition, found, &close, &|term, state| {
            let Some(callee) = *target else { return false };
            let holds = |trial: &[Option<Argument>]| {
                let sequences = quantifiers::trial_packs(generics, known, trial);
                self.condition_holds_for_binding(callee, term, generics, &sequences, trial)
            };
            match holds(state) {
                Some(verdict) => !verdict,
                None => self
                    .trial_defaults(&fitted, state, &close)
                    .is_some_and(|trial| holds(&trial) == Some(false)),
            }
        })
    }

    /// GEN-2d.2–4, GEN-3c.3: an otherwise open sibling can rule out
    /// this witness once it takes its default. Test only known defaults
    /// in a private copy. Actual default selection and diagnostics stay
    /// with the caller, after the witnesses agree.
    fn trial_defaults(
        &self,
        witnesses: &quantifiers::Witnesses<'_, '_>,
        state: &[Option<Argument>],
        close: &dyn Fn(&mut [Option<Argument>]),
    ) -> Option<Vec<Option<Argument>>> {
        let program = self.env.program;
        let declaration = witnesses.declaration;
        let generics = witnesses.generics;
        let any = quantifiers::positive_anys(program, declaration);
        let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        let mut trial = state.to_vec();
        let mut taken = false;
        take_defaults(
            &mut trial,
            |index, found| {
                let generic = &generics[index];
                let GenericKind::Value(ty) = &generic.kind else {
                    return None;
                };
                if witnesses.held.contains(&generic.at) {
                    return None;
                }
                let default =
                    crate::values::operands::generic_default(program, declaration, generic)?;
                // A pending view can still bind this slot before a default,
                // unless it only tests that default (GEN-6f.3).
                let tested = quantifiers::tests_default(program, declaration, generic);
                if !tested
                    && any.iter().any(|term| {
                        self.witness_can_supply_value(term, generics, index)
                            && !witnesses.membership_rules_out_binding(term, found, index)
                    })
                {
                    return None;
                }
                let place = crate::values::inference::generic_value_place(ty, &own, found);
                if !crate::values::fit::whole(&place) || crate::type_facts::mentions_any(&place) {
                    return None;
                }
                let read = self.read_default(&default, ty, (&own, found));
                let argument =
                    defaulted_argument(self, (read.constant, read.writer), index, &own, found)?;
                let Argument::Constant(value) = &argument else {
                    return None;
                };
                value.value.known_after_substitution(&|_| None)?;
                taken = true;
                Some(argument)
            },
            close,
        );
        taken.then_some(trial)
    }

    /// GEN-2d, GEN-3c: reserve a default only for a position that
    /// inference can fill. A computed extent reads its operands, and an
    /// equality that needs the same slot on both sides only tests it.
    pub(in crate::values) fn witness_can_supply_value(
        &self,
        term: &SourceUse,
        generics: &[GenericParameter],
        index: usize,
    ) -> bool {
        let Some(body) = term.iteration_body().map(|body| body.condition_term()) else {
            return false;
        };
        let Some((left, right)) = body.predicate_pair() else {
            return false;
        };
        let program = self.env.program;
        let at = generics[index].at;
        let pattern = |node: &SourceUse| {
            program
                .written_of(node.owner, node.used)
                .is_some_and(|written| crate::values::unification::value_position(&written.ty, at))
        };
        if body.predicate() == Some(Predicate::Membership) {
            return quantifiers::every_alternative_names(program, &right, at)
                && right.parts().any(|part| pattern(&part));
        }
        let supplies = |lhs: &SourceUse, rhs: &SourceUse| {
            (self.value_parameter_slot(generics, lhs) == Some(index) || pattern(lhs))
                && self.value_parameter_slot(generics, rhs) != Some(index)
                && !rhs.generic_reads(program).any(|read| read == at)
        };
        supplies(&left, &right) || supplies(&right, &left)
    }

    /// GEN-3c: close only plain equalities here. Quantified equalities
    /// must compete with every other offer before a slot can be filled.
    fn generic_value_equalities(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        held: &[Location],
        found: &mut [Option<Argument>],
        bound: &mut dyn FnMut(usize, SourceUse),
    ) {
        let Some(condition) = declaration.written_condition(self.env.program) else {
            return;
        };
        let mut terms = Vec::new();
        quantifiers::positive(&condition, &mut terms);
        for term in &terms {
            if term.relation()
                && let Some((slot, Some(value), source)) =
                    self.value_equality(declaration, generics, term, found, &[])
                && found[slot].is_none()
                && !held.contains(&generics[slot].at)
            {
                // GEN-3c.3–4, GEN-13c: leave distinct identities that
                // compare equal for the witness search. A negated type
                // test can rule out one sign without offering the other.
                if let Argument::Constant(constant) = &value
                    && quantifiers::contains_float_zero(&constant.value)
                    && terms.iter().any(|other| {
                        if quantifiers::type_witness_mentions(
                            self.env.program,
                            other,
                            generics[slot].at,
                        ) && self.witness_can_supply_value(other, generics, slot)
                        {
                            return true;
                        }
                        if let Some((left, right)) = self.open_value_pair(generics, other, found)
                            && (left == slot || right == slot)
                        {
                            return true;
                        }
                        // GEN-15a.1: a peer such as k == j - 1.0
                        // may offer the other sign after j settles.
                        match self.value_equality(declaration, generics, other, found, &[]) {
                            Some((index, None, _)) => index == slot,
                            Some((index, Some(Argument::Constant(peer)), _)) => {
                                index == slot
                                    && peer != *constant
                                    && peer.value.equals(&constant.value) == Some(true)
                            }
                            _ => false,
                        }
                    })
                {
                    continue;
                }
                bound(slot, source);
                found[slot] = Some(value);
            }
        }
    }

    /// GEN-3c.3, GEN-15a.1: while both ends of k == j are open,
    /// neither offers a value yet, but either can supply the other.
    pub(in crate::values) fn open_value_pair(
        &self,
        generics: &[GenericParameter],
        term: &SourceUse,
        state: &[Option<Argument>],
    ) -> Option<(usize, usize)> {
        if term.predicate() != Some(Predicate::Equal) {
            return None;
        }
        let (left, right) = term.predicate_pair()?;
        let i = self.value_parameter_slot(generics, &left)?;
        let j = self.value_parameter_slot(generics, &right)?;
        (i != j && state[i].is_none() && state[j].is_none()).then_some((i, j))
    }

    /// GEN-3c, GEN-10b.1: the slot tested by a value equality and the
    /// value offered (when known), and the source of the offer. Include
    /// filled slots so a completed witness can be ranked by the same test.
    pub(in crate::values) fn value_equality(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        relation: &SourceUse,
        found: &[Option<Argument>],
        keys: &[(Location, &Argument)],
    ) -> Option<(usize, Option<Argument>, SourceUse)> {
        if relation.predicate() != Some(Predicate::Equal) {
            return None;
        }
        let (left, right) = relation.predicate_pair()?;
        let parameter = |operand: &SourceUse| self.value_parameter_slot(generics, operand);
        let (index, constant) = match (parameter(&left), parameter(&right)) {
            (Some(i), Some(j)) if found[i].is_none() && found[j].is_none() => return None,
            (_, Some(j)) if found[j].is_none() => (j, left),
            (Some(i), _) if found[i].is_none() || !keys.is_empty() => (i, right),
            (None, Some(j)) if !keys.is_empty() => (j, left),
            _ => return None,
        };
        let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        if !crate::constant::value_offer_eligible(
            self.env.program,
            declaration.kind,
            (constant.owner, constant.used),
            !keys.is_empty(),
            |at| own.contains(&at),
        ) {
            return None;
        }
        let GenericKind::Value(ty) = &generics[index].kind else {
            return None;
        };
        let mut resolved = super::solving::trial_arguments(generics, found);
        // GEN-3c.3: retain open references inside lists and tuples.
        // An unknown placeholder would hide the dependency from value_offer.
        for ((generic, bound), argument) in generics.iter().zip(found).zip(&mut resolved) {
            if bound.is_none()
                && let Argument::Constant(value) = argument
            {
                value.value = ConstantValue::Parameter {
                    at: generic.at,
                    name: generic.name.clone(),
                };
            }
        }
        let map: Vec<_> = own.iter().copied().zip(&resolved).collect();
        let expected = substitute_within(ty, &map);
        let value = self.value_offer(&constant, &expected, (generics, &resolved), &own, keys);
        Some((index, value, constant))
    }

    /// GEN-3c, GEN-10b.1: evaluate the opposite side of an equality in
    /// the scope of this witness. Only a known value can bind the slot.
    fn value_offer(
        &self,
        constant: &SourceUse,
        expected: &Type,
        bindings: (&[GenericParameter], &[Argument]),
        own: &[Location],
        keys: &[(Location, &Argument)],
    ) -> Option<Argument> {
        // GEN-7c.2, GEN-17a: even a pending pack has keys.
        // Wait for the declared value type before binding one.
        if let [(_, Argument::Constant(_))] = keys
            && (!crate::values::fit::whole(expected) || crate::type_facts::mentions_any(expected))
        {
            return None;
        }
        let read = |keys: &[(Location, &Argument)]| {
            self.instance_value_with_keys(
                crate::values::part_equalities::compare_constants,
                constant.view(),
                expected,
                bindings,
                keys,
            )
        };
        read(keys)
            .or_else(|fault| {
                // GEN-3c.1, EXPR-7: what the call has resolved is known. A
                // tuple's index needs its value before its element has a type.
                if fault != crate::constant::Fault::NotConstant {
                    return Err(fault);
                }
                let own = bindings.0.iter().map(|generic| generic.at);
                let known: Vec<_> = own.zip(bindings.1).chain(keys.iter().copied()).collect();
                read(&known)
            })
            .ok()
            .filter(|value| {
                !crate::constant::contains_unknown(value)
                    && crate::constant::worked_out(value)
                    && !value.names_one_of(own)
            })
            .map(|value| {
                Argument::Constant(Constant {
                    text: constant.text().trim().to_string(),
                    value,
                })
            })
    }
}
