//! The laws that a declaration's body does not state, and the defaults of a
//! call's generic parameters that ask one (GEN-18b, GEN-2d).

use super::*;
use crate::types::Scalar;
use crate::values::operands::generic_default;
use crate::values::shared_packs::waiting_for_part;

impl<'a> Typer<'a> {
    /// GEN-18b, condition 5: which of the generic parameters `defaulted` have
    /// a default that asks a law the body does not state.
    pub(super) fn unstated_laws(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        defaulted: &[usize],
    ) -> Vec<usize> {
        let given = |parameter: usize| given_value(arguments, parameter);
        defaulted
            .iter()
            .copied()
            .filter(|&index| self.default_unstated(callee, signature, index, &given))
            .collect()
    }

    /// GEN-18b condition 5, GEN-8: the laws and their dependents that no
    /// later binding can settle. A computed spread or a place still open
    /// may supply an argument before any default is taken (GEN-8d).
    pub(super) fn unstated_left(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: &ReadCall<'_>,
        packs: &[hir::TypePackArgument],
        place_unknown: bool,
        computed: bool,
    ) -> Unstated {
        if read.unstated.is_empty() {
            return Unstated::default();
        }
        let FunctionCall {
            callee, signature, ..
        } = call;
        let arguments = &read.read.arguments;
        let generics = &signature.generics;
        let declaration = &self.env.program.modules[callee.0].declarations[callee.1];
        let in_instance = !self.env.signature.generics.is_empty();
        let late = |slot: usize| {
            let mut given = arguments
                .iter()
                .filter(|argument| argument.parameter == Some(slot))
                .peekable();
            computed && (signature.parameters[slot].pack.is_some() || given.peek().is_none())
                || given.any(|argument| {
                    computed && open(&argument.value.ty)
                        || in_instance && waiting_for_part(self, &argument.value)
                })
        };
        let mut possible = read.bound.clone();
        for (generic, bound) in generics.iter().zip(&mut possible) {
            let own = [generic.at];
            let result = signature.result.as_ref();
            let mut parameters = signature.parameters.iter().enumerate();
            *bound |= place_unknown && result.is_some_and(|result| mentions(result, &own))
                || parameters.any(|(slot, parameter)| mentions(&parameter.ty, &own) && late(slot));
        }

        // GEN-8d, GEN-10b: knowing a pack's length does not settle
        // entries that name a parameter of the caller. A forwarded value
        // is supplied before defaults but only a deferred call can use
        // its concrete value in the instance.
        let mut fixed = read.bound.clone();
        let deferred = read.read.unknown && in_instance;
        let caller = self.env.generic_locations();
        let mut has_forwarded = false;
        if deferred {
            for (fixed, value) in fixed.iter_mut().zip(&read.read.found) {
                if *fixed && value.as_ref().is_some_and(|arg| forwards_any(arg, &caller)) {
                    *fixed = false;
                    has_forwarded = true;
                }
            }
        }
        // GEN-17a: a captured graph argument has its key before its
        // type is settled. Its pack is an available but open input.
        for pack in packs {
            if pack.infer_from_arguments && pack.keys.is_empty() {
                continue;
            }
            let open = pack.infer_from_arguments
                || deferred
                    && pack
                        .types
                        .iter()
                        .any(|ty| !whole(ty) || mentions(ty, &caller));
            fixed[pack.parameter] = !open;
            possible[pack.parameter] = true;
            has_forwarded |= open;
        }

        let check = |found: &[Option<Argument>], packs: &[hir::TypePackArgument]| {
            let mut sources =
                self.binding_sources(declaration, generics, (&read.bound, &fixed), found, packs);
            // GEN-3c: a source whose inputs are fixed has already had its chance.
            sources.retain(|(_, inputs)| inputs.iter().any(|&i| !fixed[i]));
            self.waiting_from_sources(
                call,
                (&read.bound, &read.unstated),
                possible.clone(),
                sources,
            )
        };
        if !has_forwarded {
            return check(&read.read.found, packs);
        }

        // GEN-7c.2: first restrict the callee to the conjuncts that
        // can affect the law. Then include caller parameters needed to
        // decide which of the forwarded choices are admitted.
        let Some(condition) = declaration.written_condition(self.env.program) else {
            return check(&read.read.found, packs);
        };
        let trials = self.law_trials(generics, read, packs, &condition);
        if trials.len() > crate::INSTANCES {
            // An incomplete set of trials cannot justify deferring the
            // law. ERR-9: the first check may already have reported it.
            if !read.faulty && self.results.diagnostics.len() == read.reported {
                let at = Location::new(
                    self.env.file,
                    Span::new(call.name.span.start, call.list.span().end),
                );
                let report = crate::values::requirements::untold_with_reason(
                    self.env.program,
                    callee,
                    at,
                    &condition,
                    crate::values::requirements::TRIAL_LIMIT,
                );
                // GEN-7c.2: the proof limit belongs to declaration-time
                // admission, even in a branch selected by a pack key.
                self.results.diagnostics.emit(report.with_rule("GEN-7c"));
            }
            return Unstated::default();
        }
        if trials.is_empty() {
            return check(&read.read.found, packs);
        }
        let mut left = vec![false; generics.len()];
        let mut waiting = vec![false; generics.len()];
        for trial in trials {
            let map: Vec<_> = trial.iter().map(|(at, arg)| (*at, arg)).collect();
            let found: Vec<_> = read
                .read
                .found
                .iter()
                .map(|arg| arg.as_ref().map(|arg| crate::instance::placed(arg, &map)))
                .collect();
            let mut placed = packs.to_vec();
            for pack in &mut placed {
                pack.place_types(|ty| substitute_within(ty, &map));
            }
            let result = check(&found, &placed);
            for slot in result.left {
                left[slot] = true;
            }
            for slot in result.waiting {
                waiting[slot] = true;
            }
        }
        let (left, waiting) = (0..generics.len())
            .filter(|&i| left[i] || waiting[i])
            .partition(|&i| left[i]);
        Unstated { left, waiting }
    }

    /// GEN-7c.2: the finite assignments relevant to an unstated law.
    /// A caller parameter outside these trials is still symbolic.
    fn law_trials(
        &self,
        generics: &[GenericParameter],
        read: &ReadCall<'_>,
        packs: &[hir::TypePackArgument],
        condition: &SourceUse,
    ) -> Vec<Vec<(Location, Argument)>> {
        let laws = read.unstated.iter().map(|&index| generics[index].at);
        let reads = self.related_parameters(condition, generics, laws);
        let relevant = |slot: usize| reads.contains(&generics[slot].at);
        let forwarded: HashSet<_> = self
            .env
            .generic_locations()
            .into_iter()
            .filter(|at| {
                let own = [*at];
                read.read.found.iter().enumerate().any(|(slot, arg)| {
                    read.bound[slot]
                        && relevant(slot)
                        && arg.as_ref().is_some_and(|arg| forwards_any(arg, &own))
                }) || packs.iter().any(|pack| {
                    relevant(pack.parameter) && pack.types.iter().any(|ty| mentions(ty, &own))
                })
            })
            .collect();
        if forwarded.is_empty() {
            return Vec::new();
        }
        let caller = &self.env.signature.generics;
        let inputs = match self.env.declaration.written_condition(self.env.program) {
            Some(own) => self.related_parameters(&own, caller, forwarded.iter().copied()),
            None => forwarded.clone(),
        };
        let domains = self.finite_domains();
        let mut choices: Vec<_> = domains
            .memberships()
            .into_iter()
            .filter(|(at, _)| inputs.contains(at))
            .collect();
        // GEN-7c.2: a forwarded Boolean has two choices even without
        // a written membership. A narrower stated domain takes priority.
        for generic in caller {
            if forwarded.contains(&generic.at)
                && matches!(generic.kind, GenericKind::Value(Type::Scalar(Scalar::Bool)))
                && !choices.iter().any(|(at, _)| *at == generic.at)
            {
                let both = [false, true].map(|value| {
                    Argument::Constant(Constant {
                        text: value.to_string(),
                        value: ConstantValue::Bool(value),
                    })
                });
                choices.push((generic.at, both.into()));
            }
        }
        self.admitted_trials(&domains, &choices)
    }

    /// GEN-2d, GEN-8d, GEN-18b: follow dependencies from result parameters
    /// or unstated laws, first through equalities and then through defaults.
    pub(super) fn waiting_from_sources(
        &self,
        call: FunctionCall<'_, 'a>,
        (bound, roots): (&[bool], &[usize]),
        mut possible: Vec<bool>,
        mut sources: Vec<(usize, Vec<usize>)>,
    ) -> Unstated {
        let generics = &call.signature.generics;
        let (module, index) = call.callee;
        let declaration = &self.env.program.modules[module].declarations[index];
        loop {
            let mut changed = false;
            for (slot, inputs) in &sources {
                if !possible[*slot] && inputs.iter().all(|&i| possible[i]) {
                    possible[*slot] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        // GEN-2d.2-4: reserve every default together, including one blocked
        // on another input. After this point an equality can only supply
        // a parameter without a default. Keep its other links for GEN-8
        // so a cycle beside an unstated law is reported with that law.
        let mut affected = vec![false; generics.len()];
        for &index in roots {
            affected[index] = !bound[index];
        }
        let equalities = sources.len();
        let mut defaulted = vec![false; generics.len()];
        for (index, generic) in generics.iter().enumerate() {
            if possible[index] {
                continue;
            }
            if let Some(default) = generic_default(self.env.program, declaration, generic) {
                defaulted[index] = true;
                if !affected[index] {
                    let reads = default.generic_reads(self.env.program);
                    let inputs =
                        reads.filter_map(|at| generics.iter().position(|own| own.at == at));
                    sources.push((index, inputs.collect()));
                }
            }
        }
        loop {
            let mut changed = false;
            for (index, (slot, inputs)) in sources.iter().enumerate() {
                if !possible[*slot]
                    && (index >= equalities || !defaulted[*slot])
                    && inputs.iter().all(|&i| possible[i])
                {
                    possible[*slot] = true;
                    changed = true;
                }
                if !affected[*slot] && !bound[*slot] && inputs.iter().any(|&i| affected[i]) {
                    affected[*slot] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let (left, waiting) = (0..generics.len())
            .filter(|&index| affected[index])
            .partition(|&index| !possible[index]);
        Unstated { left, waiting }
    }

    /// GEN-18b, condition 5: a law the body does not state has no value,
    /// whatever the arguments still to be known are. The call rejects where
    /// it is declared for the generic parameters `unstated` that are left to
    /// one ([`Self::unstated_left`]).
    pub(super) fn report_unstated_defaults(
        &mut self,
        name: &TokenSite,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        unstated: &[usize],
    ) {
        if unstated.is_empty() {
            return;
        }
        let names: Vec<_> = unstated
            .iter()
            .map(|&index| signature.generics[index].name.as_str())
            .collect();
        let laws = self.unstated_defaults(callee, signature, arguments, unstated);
        self.report_unresolved(name, &names, laws);
    }

    /// The note of [`unstated_note`](crate::values::law_calls::unstated_note) for each
    /// of the generic parameters `without` a value that lacks it for want of
    /// a law.
    pub(super) fn unstated_defaults(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        without: &[usize],
    ) -> Vec<String> {
        let declared = &self.env.program.modules[callee.0].declarations[callee.1];
        let given = |parameter: usize| given_value(arguments, parameter);
        without
            .iter()
            .filter(|&&index| self.default_unstated(callee, signature, index, &given))
            .filter_map(|&index| {
                let generic = &signature.generics[index];
                let default = generic_default(self.env.program, declared, generic)?;
                Some(crate::values::law_calls::unstated_note(
                    &generic.name,
                    &default,
                ))
            })
            .collect()
    }

    /// GEN-18: a law default reads the actual function supplied at this call.
    pub(super) fn function_law_defaults(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        defaulted: &[usize],
        found: &mut [Option<Argument>],
    ) {
        let given = |parameter: usize| given_value(arguments, parameter);
        self.apply_law_defaults(
            callee,
            signature,
            defaulted,
            found,
            &|typer, parameter, law| given(parameter).and_then(|value| typer.law_value(law, value)),
        );
        // GEN-18b, condition 5: such a default has no value here, and the
        // call leaves its parameter unresolved (GEN-8).
        for &index in defaulted {
            if self.default_unstated(callee, signature, index, &given) {
                found[index] = None;
            }
        }
    }
}
