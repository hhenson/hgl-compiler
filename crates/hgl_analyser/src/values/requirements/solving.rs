//! Typing adapter for named requirements. It supplies the solver with
//! resolved operands, candidate admissions and the sites of diagnostics.

use super::*;
use crate::services::callable_value_pattern;
use crate::type_values::TypeStorageLimit;
use crate::values::call_terms::CallKeys;
use crate::values::call_terms::GivenTerms;
use crate::values::candidates::{Chosen, GivenOperands, takes_output};
use crate::values::fit::fixed_list_for_parameter;
use crate::values::nullable_ties::holds_nullable;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::read_state::ReadCall;
use crate::values::requirement_solver::{
    AdmissionFrame, Answered, CycleMark, FlipRecord, REQUIRING, ReplayPlan, ReplayVerdict,
    SpecRoot, Step, Tested, Testing, UntoldPath,
};

impl Asking {
    /// GEN-16b (#5146). A graph may select a temporal candidate, which
    /// takes the endpoint whole. A value requirement asks only for const fn.
    fn value_payload<'a>(&self, ty: &'a Type) -> Option<&'a Type> {
        match ty {
            Type::Atomic(payload) if !self.temporal => Some(payload),
            _ => None,
        }
    }

    /// GEN-16b, TYPE-12 (#5146). Infer the requested output from the
    /// arguments a candidate receives. Only a value requirement takes
    /// an atomic operand as its payload. Options retain their types.
    pub(super) fn candidate_inputs<'a>(
        &'a self,
        public: &Signature,
        operands: impl IntoIterator<Item = &'a Type>,
    ) -> Vec<Option<&'a Type>> {
        let inputs = operands
            .into_iter()
            .map(|ty| self.value_payload(ty).unwrap_or(ty));
        requirement_inputs(public, inputs, &self.options)
    }
}

/// How near the end of its stack a thread may be before a requirement's
/// test is given more ([`Typer::answered`]). A level of the test takes
/// about 35 KiB in an unoptimised build.
pub(super) const RED_ZONE: usize = 256 * 1024;

/// How much more stack a thread is given where it runs low: room for
/// some dozens of levels.
pub(super) const STACK_GROWTH: usize = 4 * 1024 * 1024;

/// GEN-3c: an open value in a trial is an unevaluated constant,
/// whereas an open type is unknown.
pub(in crate::values) fn trial_arguments(
    generics: &[GenericParameter],
    bindings: &[Option<Argument>],
) -> Vec<Argument> {
    generics
        .iter()
        .zip(bindings)
        .map(|(parameter, bound)| {
            bound.clone().unwrap_or_else(|| match parameter.kind {
                GenericKind::Value(_) => Argument::Constant(unsaid()),
                _ => Argument::Type(Type::Unknown),
            })
        })
        .collect()
}

/// GEN-3: `strip_null(T)` is T without its outer `?`, read from a type
/// that is resolved, and binds nothing. Where a T is not yet resolved
/// the type it stands in supplies none.
pub(in crate::values) fn strip_null(ty: Type) -> Option<Type> {
    without_strip_null(ty, false)
}

/// `argument` with each `strip_null(T)` of a resolved T read (GEN-3d).
pub(super) fn resolved_argument(argument: Argument) -> Argument {
    match argument {
        Argument::Type(ty) => Argument::Type(strip_null_where_resolved(ty)),
        argument => argument,
    }
}

/// The same for each of `arguments`, copied only where one names a
/// `strip_null`.
pub(super) fn resolved_arguments(arguments: &[Argument]) -> Cow<'_, [Argument]> {
    let named = |argument: &Argument| {
        matches!(argument, Argument::Type(ty)
            if ty.any_part(&|part| matches!(part, Type::StripNull(_)), &|_| false))
    };
    if arguments.iter().any(named) {
        arguments.iter().cloned().map(resolved_argument).collect()
    } else {
        Cow::Borrowed(arguments)
    }
}

/// Where [`Typer::member_answers`] keeps the member requirements it
/// answers: the sites of the constraint calls required of every member
/// ([`required_member_calls`]), and each read there that holds, with the
/// call.
#[derive(Clone, Copy)]
pub(super) struct MemberReads<'a> {
    /// The required sites; a read at another is not kept.
    sites: &'a [crate::body::Site],
    /// The reads kept, each once.
    reads: &'a RefCell<Vec<(SourceUse, Read)>>,
}

impl MemberReads<'_> {
    /// GEN-10: keep each required member call once per operand and result
    /// type combination, however often the condition reaches it.
    fn needs(&self, call: &SourceUse, (_, operands, result, _): &Read) -> bool {
        let site = call.site();
        self.sites.contains(&site)
            && !self.reads.borrow().iter().any(|(at, (_, kept, arrow, _))| {
                at.site() == site
                    && arrow == result
                    && kept
                        .iter()
                        .map(|(_, ty)| ty)
                        .eq(operands.iter().map(|(_, ty)| ty))
            })
    }
}

/// GEN-2d, EXPR-6: the parts of a quantified requirement reached
/// during evaluation, including reads an instance might skip.
#[derive(Default)]
pub(in crate::values) struct PredicateReads {
    pub(in crate::values) leaves: RefCell<Vec<PredicateRead>>,
    /// GEN-10d: different pack lengths are alternative instances of this call.
    pub(in crate::values) lengths: RefCell<Vec<PredicateReads>>,
    /// The solver reached its verdict without visiting every length.
    pub(in crate::values) incomplete: Cell<bool>,
    pub(super) conditional: Cell<bool>,
}

/// GEN-10a: value connectives within a predicate use the bindings of
/// the pass that reached it, including any enclosing quantifiers.
pub(in crate::values) struct PredicateRead {
    pub(in crate::values) node: SourceUse,
    pub(in crate::values) conditional: bool,
    pub(in crate::values) quantifier_arguments: Vec<(Location, Argument)>,
}

impl PredicateReads {
    /// GEN-17: a representative key cannot decide a value expression.
    pub(super) fn record(&self, node: &SourceUse, keys: &[ConstraintKey<'_>]) {
        let quantifier_arguments = keys
            .iter()
            .filter(|key| key.exact)
            .map(|key| (key.at, key.argument.clone()))
            .collect();
        self.leaves.borrow_mut().push(PredicateRead {
            node: node.clone(),
            conditional: self.conditional.get(),
            quantifier_arguments,
        });
    }
}

/// Facts available only at the place this requirement is tested.
#[derive(Default)]
pub(super) struct TrialFacts<'a> {
    /// GEN-2d: trace the predicates a quantified condition reaches.
    pub(super) reads: Option<&'a PredicateReads>,
    /// GEN-15b: leave a direct repeat untold when checking if a guard needs it.
    pub(super) without: Option<&'a Testing>,
    /// GEN-18 answers supplied by the call's static function arguments.
    pub(super) laws: &'a [(crate::body::Site, Option<bool>)],
    /// GEN-6 options supplied by the call, including defaults.
    pub(super) options: &'a [CandidateOption],
    /// GEN-7c: the parts of the condition the caller's `requires` settles.
    pub(super) stated: &'a [StatedPart],
    /// GEN-7c.2: the quantifiers of the condition that the caller's `requires`
    /// makes known for the entries of a pack of its own.
    pub(super) stated_entries: &'a [super::stated::StatedEntry],
    /// GEN-7c: answers for unresolved reflected predicates in a trial.
    pub(super) deferred: &'a [PredicateAnswer],
    /// GEN-10a: trial entries visible only to types(), without placing keys.
    pub(super) reflected_views: &'a [hir::TypePackArgument],
    /// GEN-7c evidence for a forwarded value parameter's type.
    pub(super) value_types: &'a [(usize, Type)],
    /// GEN-7c: records that the tested condition used a stated type.
    pub(super) used_value_type: Option<&'a Cell<bool>>,
    /// GEN-10f: the field's type that the name of an `each` stands for, where
    /// the part to judge is in the body of that `each`.
    pub(super) field: Option<(&'a TokenSite, &'a Type)>,
    /// The part of the condition to judge, where not the whole of it.
    pub(super) part: Option<&'a SourceUse>,
    /// GEN-45: the part is from the independent order condition.
    pub(super) order_condition: bool,
    /// GEN-10, GEN-16: a named requirement that spells a type pack is
    /// supplied with the trial's types for it at a call, including
    /// when the callee is an operator candidate.
    pub(super) supplied_packs: bool,
    /// GEN-10, GEN-16: where given, each named requirement over a type
    /// pack's members that holds, with the constraint call that states
    /// it, read with the member's types ([`Typer::member_answers`]).
    pub(super) member_reads: Option<MemberReads<'a>>,
}

impl TrialFacts<'_> {
    /// The declaration's generic parameters and the condition to judge: its
    /// order condition (GEN-45) or its `requires`, or the given part of it.
    fn condition<'p>(
        &self,
        program: &'p Program,
        owner: (usize, usize),
    ) -> Option<(&'p [GenericParameter], SourceUse)> {
        let slot = if self.order_condition {
            crate::body::Slot::OrderCondition
        } else {
            crate::body::Slot::Requires
        };
        let (parameters, condition) = super::holds::required_at(program, owner, slot)?;
        Some((parameters, self.part.cloned().unwrap_or(condition)))
    }
}

/// What one run of [`Typer::flip_run`] found.
struct FlipRun {
    /// The verdict of each requirement tested, by its chain.
    verdicts: Vec<ReplayVerdict>,
    /// Whether the answer needed a requirement that has none (GEN-15b).
    cycled: bool,
    /// The repeats met, where the run forced none.
    repeats: Rc<Vec<Rc<FlipRecord>>>,
}

impl<'a> Typer<'a> {
    /// Read a call's candidates with the call itself available to repeat
    /// through their requirements (GEN-5, GEN-16). Given beside what `read`
    /// gives is the candidate this compiler cannot judge, where one keeps
    /// the call from being told (GEN-3).
    pub(in crate::values) fn with_call_requirements<T>(
        &mut self,
        operator: OperatorRef,
        given: &[Given],
        wanted: &Wanted,
        at: Location,
        read: impl FnOnce(&mut Self, Option<AdmissionFrame>) -> T,
    ) -> (T, Option<Unjudged>) {
        self.independent_selection(|typer| {
            typer.with_requirement_root(at, |typer| {
                let step = typer.call_step(operator, given, wanted, at, None);
                let frame = step.map(|step| typer.solver.push_test(step));
                let earlier = typer.solver.replace_unjudged(None);
                let result = read(typer, frame);
                let unjudged = typer.solver.replace_unjudged(earlier);
                if frame.is_some() {
                    typer.solver.pop_test();
                }
                (result, unjudged)
            })
        })
    }

    /// GEN-16d: calls inside arguments and OPS-2 part lookups do not
    /// test the enclosing candidate's guard.
    pub(in crate::values) fn independent_selection<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if self.solver.no_active_tests() {
            return read(self);
        }
        let mut outer = Default::default();
        self.solver.swap_tests(&mut outer);
        let result = read(self);
        self.solver.swap_tests(&mut outer);
        result
    }

    /// GEN-7e, GEN-16d: reproduce the selected candidate's exclusions
    /// when recording its evidence for a call or instantiation.
    pub(in crate::values) fn answers_under<T>(
        &mut self,
        test: Option<&Testing>,
        read: impl FnOnce(&mut Self) -> T,
    ) -> T {
        self.independent_selection(|typer| {
            let Some(test) = test else {
                return read(typer);
            };
            let outer = typer.solver.enter_root(test.site);
            typer.solver.push_test(test.clone());
            let answers = read(typer);
            typer.solver.pop_test();
            typer.solver.leave_root(outer);
            answers
        })
    }

    /// GEN-7e: record the selected implementation's requirements.
    pub(in crate::values) fn answers_for(
        &mut self,
        test: Option<&Testing>,
        (module, declaration): (usize, usize),
        generics: &[Argument],
    ) -> Vec<hir::Answer> {
        self.answers_under(test, |typer| typer.answers(module, declaration, generics))
    }

    /// A call owns its diagnostic site. The outermost call also owns
    /// the repeat records and compares the two replays before it reports
    /// candidate admission (GEN-10, GEN-16).
    pub(in crate::values) fn with_requirement_root<T>(
        &mut self,
        at: Location,
        read: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let outer = self.solver.enter_root(at);
        let result = read(self);
        self.solver.leave_root(outer);
        if outer.is_none() {
            self.flip_check(at);
        }
        result
    }

    /// Test a requirement with resolved type packs available to GEN-10 quantifiers.
    pub(in crate::values) fn requires_told_with_packs(
        &mut self,
        (module, declaration): (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
        member_fault: Option<
            &std::cell::RefCell<Option<crate::values::dependent_packs::MemberFault>>,
        >,
    ) -> Option<(SourceUse, Option<bool>, Option<Unvalued>)> {
        self.requires_told_with_laws(
            (module, declaration),
            generics,
            type_packs,
            member_fault,
            &[],
        )
    }

    /// GEN-3 and FN-17: test the known bindings of a callback trial.
    /// Unknown operands remain for the ordinary call check.
    pub(in crate::values) fn callback_requirement_holds(
        &mut self,
        (target, signature): ((usize, usize), &Signature),
        (bindings, defaulted): (&mut [Option<Argument>], &[usize]),
        packs: &[hir::TypePackArgument],
        argument: &dyn Fn(&Typer<'_>, usize, crate::laws::Law) -> Option<bool>,
    ) -> Option<bool> {
        let condition = self.env.program.modules[target.0].declarations[target.1]
            .requirement(self.env.program)?;
        self.apply_law_defaults(target, signature, defaulted, bindings, argument);
        let laws = super::super::law_calls::verdicts(&condition, &|node| {
            self.law_answer(target, signature, node, argument)
        });
        let arguments = trial_arguments(&signature.generics, bindings);
        let mark = self.mark();
        let verdict = self.requires_told_with_laws(target, &arguments, packs, None, &laws);
        self.take_back(mark, false)
            .then_some(verdict)
            .flatten()
            .and_then(|(_, held, _)| held)
    }

    /// Whether `part`, one part of the `requires` of `callee`, holds with
    /// the generic arguments given.
    pub(in crate::values) fn condition_part_holds(
        &mut self,
        callee: (usize, usize),
        generics: (&[Argument], &[hir::TypePackArgument]),
        facts: (&[(crate::body::Site, Option<bool>)], &[CandidateOption]),
        part: &SourceUse,
    ) -> Option<bool> {
        self.condition_part_with_reads(callee, generics, facts, part, (None, &[]))
    }

    /// GEN-2d, GEN-10a: the same trial can trace the predicates reached
    /// with each bound entry for a default read check. GEN-13b: `value_types`
    /// has what `type(n)` is for a parameter, by its position, where its value
    /// does not say: an unknown type leaves the query untold.
    pub(in crate::values) fn condition_part_with_reads(
        &mut self,
        callee: (usize, usize),
        generics: (&[Argument], &[hir::TypePackArgument]),
        (laws, options): (&[(crate::body::Site, Option<bool>)], &[CandidateOption]),
        part: &SourceUse,
        (reads, value_types): (Option<&PredicateReads>, &[(usize, Type)]),
    ) -> Option<bool> {
        // GEN-7c, GEN-5j: splitting a guard preserves the caller's facts.
        let opened = with_open_values(generics.0, value_types);
        let given = (&opened[..], generics.1);
        let stated = self.stated_parts(callee, given, part);
        let stated_entries = self.stated_entries_of(callee, given, part);
        let trial = TrialFacts {
            stated: &stated,
            stated_entries: &stated_entries,
            reads,
            laws,
            options,
            value_types,
            part: Some(part),
            supplied_packs: true,
            ..TrialFacts::default()
        };
        self.requires_for_trial(callee, generics, None, trial)?.1
    }

    /// The same requirement with GEN-18 answers supplied by the call's
    /// static function arguments.
    pub(in crate::values) fn requires_told_with_laws(
        &mut self,
        (module, declaration): (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
        member_fault: Option<
            &std::cell::RefCell<Option<crate::values::dependent_packs::MemberFault>>,
        >,
        laws: &[(crate::body::Site, Option<bool>)],
    ) -> Option<(SourceUse, Option<bool>, Option<Unvalued>)> {
        self.requires_for_trial(
            (module, declaration),
            (generics, type_packs),
            member_fault,
            TrialFacts {
                laws,
                ..TrialFacts::default()
            },
        )
    }

    /// The same requirement at a call of a candidate, with the values
    /// the call gives its options, a default included (GEN-6).
    /// A tied finalist is checked again with only its repeat withheld
    /// (GEN-15b, GEN-16f).
    pub(in crate::values) fn requires_told_with_options(
        &mut self,
        (module, declaration): (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        (laws, stated): (&[(crate::body::Site, Option<bool>)], &[StatedPart]),
        options: &[CandidateOption],
        member_fault: Option<&RefCell<Option<crate::values::dependent_packs::MemberFault>>>,
        without: Option<&Testing>,
    ) -> Option<(SourceUse, Option<bool>, Option<Unvalued>)> {
        // GEN-3d, TYPE-9: an argument is read as the types written in the
        // condition are, so that a relation compares its two sides alike:
        // `atomic<strip_null(bool?)>` is a `bool` on either.
        let generics = resolved_arguments(generics);
        let judge = |typer: &mut Self, laws: &[LawAnswer]| {
            typer.requires_for_trial(
                (module, declaration),
                (&generics, type_packs),
                member_fault,
                TrialFacts {
                    without,
                    laws,
                    options,
                    stated,
                    supplied_packs: true,
                    ..TrialFacts::default()
                },
            )
        };
        self.consistent_laws((module, declaration), laws, judge, |result| result.1)
    }

    /// GEN-18b: test a whole guard or its type conditions with one answer
    /// per law. A refusal wins over an unknown, which wins over success.
    pub(in crate::values) fn consistent_laws<T>(
        &mut self,
        callee: (usize, usize),
        laws: &[LawAnswer],
        judge: impl Fn(&mut Self, &[LawAnswer]) -> Option<T>,
        holds: impl Fn(&T) -> Option<bool>,
    ) -> Option<T> {
        let groups = crate::values::law_calls::mixed_laws(self.env.program, callee, laws);
        if groups.is_empty() {
            return judge(self, laws);
        }
        // GEN-18b: every consistent assignment must admit the candidate.
        // Count in binary to avoid building an exponential table of trials.
        let mut choices = vec![Some(false); groups.len()];
        let mut pending = None;
        loop {
            if !self.may_reread() {
                return None;
            }
            let result = judge(self, &answered(laws, &groups, &choices))?;
            let verdict = holds(&result);
            if verdict == Some(false) {
                return Some(result);
            }
            let Some(next) = choices.iter().position(|value| *value == Some(false)) else {
                return pending.or(Some(result));
            };
            if verdict.is_none() {
                pending = Some(result);
            }
            choices[..next].fill(Some(false));
            choices[next] = Some(true);
        }
    }

    /// ERR-9, GEN-15: preserve an evaluated failure through an enclosing
    /// disjunction. Only this nested admission can supply its cause.
    fn test_required_call(
        &mut self,
        (operator, operands, result, asking): Read,
        node: &SourceUse,
        (unvalued, nested_member): (&Cell<Option<Unvalued>>, &Cell<Option<Unjudged>>),
        without: Option<&Testing>,
    ) -> Option<bool> {
        let earlier = self.solver.replace_unjudged(None);
        let held = self.callable(
            (operator, &asking),
            (node.at().file, operands),
            result.as_ref(),
            node,
            without,
        );
        if let Some(why) = self.solver.replace_unjudged(earlier) {
            if why.unvalued == Some(Unvalued::FailedOption) {
                unvalued.set(why.unvalued);
            }
            if why.member_report.is_some() {
                nested_member.set(Some(why));
            } else {
                self.solver.note_unjudged(why);
            }
        }
        held
    }

    /// GEN-7b, GEN-10, GEN-16: whether a requirement that a quantifier of the
    /// candidate makes of one entry holds where the entry's type names a
    /// parameter of the body: a `T` of `tuple<T, i64>`, or any entry of a pack
    /// that is passed on. Only that it holds is told. A type that names
    /// anything else, or the pack itself beside the entry, is not read.
    fn entry_requirement(
        &mut self,
        (operator, mut operands, mut result, asking): Read,
        call: &SourceUse,
        entries: &[PackEntry],
    ) -> Option<bool> {
        if !asking.options.is_empty() {
            return None;
        }
        let packs = self.own_packs();
        let own = self.stated_for();
        let program = self.env.program;
        let mut given = Vec::new();
        for ty in operands.iter_mut().map(|(_, ty)| ty).chain(&mut result) {
            *ty = self.entry_named(ty, &packs)?;
            if names_another(ty, &own) {
                return None;
            }
            entries_named(ty, &packs, &mut given);
        }
        let mark = self.mark();
        let past_requiring = self.solver.past_requiring();
        let faults = (Cell::new(None), Cell::new(None));
        let outer = program.give_entries(given);
        self.nullable_ties.ask_on_passes(entries);
        let read = (operator, operands, result, asking);
        let held = self.test_required_call(read, call, (&faults.0, &faults.1), None);
        self.nullable_ties.ask_on_passes(&[]);
        program.take_entries_back(outer);
        if held == Some(true) {
            return held;
        }
        let limited = self.solver.past_requiring() > past_requiring;
        self.take_back(mark, false);
        if limited {
            self.solver.note_requirement_limit();
        }
        None
    }

    /// `ty`, in which a quantifier's pass has a pack of the body's for any one
    /// entry of it, with a member of the pack in that place. `None` where the
    /// pack stands where it could be spread too, as in `tuple<...Us>`: the two
    /// are written alike.
    fn entry_named(&self, ty: &Type, packs: &[Location]) -> Option<Type> {
        let whole_pack =
            |part: &Type| matches!(part, Type::Parameter { at, .. } if packs.contains(at));
        let spread = |part: &Type| match part {
            Type::Tuple(_) | Type::Named { .. } | Type::Expansion { .. } => {
                part.any_part(&whole_pack, &|_| false)
            }
            Type::Function(function) => {
                function.named_pack.is_some() || part.any_part(&whole_pack, &|_| false)
            }
            _ => false,
        };
        if ty.any_part(&spread, &|_| false) {
            return None;
        }
        let generics = self.env.signature.generics.iter();
        let members: Vec<_> = generics
            .filter(|generic| packs.contains(&generic.at))
            .map(|generic| {
                let key = ConstantValue::Parameter {
                    name: "_".to_string(),
                    at: any_entry(generic.at),
                };
                let pack = (generic.at, generic.name.as_str());
                let member = crate::values::pack_lengths::pack_member_at(pack, "_", key);
                (generic.at, Argument::Type(member))
            })
            .collect();
        let map: Vec<_> = members.iter().map(|(at, member)| (*at, member)).collect();
        Some(substitute_within(ty, &map))
    }

    /// GEN-44a: test the chosen comparison's order condition with its inferred arguments.
    pub(in crate::values) fn comparison_condition(
        &mut self,
        owner: (usize, usize),
        arguments: (&[Argument], &[hir::TypePackArgument]),
        part: Option<&SourceUse>,
    ) -> Option<bool> {
        self.requires_for_trial(
            owner,
            arguments,
            None,
            TrialFacts {
                part,
                order_condition: part.is_some(),
                supplied_packs: true,
                ..TrialFacts::default()
            },
        )?
        .1
    }

    /// A declaration-time member trial may compare a parameter whose
    /// identity the reflected bounds have established (GEN-3, GEN-7).
    pub(super) fn requires_for_trial(
        &mut self,
        owner: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        member_fault: Option<&RefCell<Option<crate::values::dependent_packs::MemberFault>>>,
        trial: TrialFacts<'_>,
    ) -> Option<(SourceUse, Option<bool>, Option<Unvalued>)> {
        let program = self.env.program;
        let (generics, applied) = arguments_by_slot(program, owner, (generics, type_packs));
        let supplied_packs = trial.supplied_packs || packed_struct(program, owner).is_some();
        let (generics, type_packs) = (&*generics, &*applied);
        let (parameters, condition) = trial.condition(program, owner)?;
        let own: Vec<Location> = parameters.iter().map(|generic| generic.at).collect();
        let opened = with_open_values(generics, trial.value_types);
        let asked = AskedArguments::new(program, &own, (generics, &opened));
        // As `admits_call` supplies them, for a condition that does not
        // come through it whole.
        let packs = (supplied_packs && !type_packs.is_empty())
            .then(|| PackTypes::new(parameters, type_packs));
        // Constants use the declaration's scope and the call's arguments.
        let before = self.before_condition();
        // Each projection reads constants and then tests the resulting
        // types with the same typer. Those borrows do not overlap.
        let typer = RefCell::new(self);
        // GEN-15, GEN-6, GEN-16: each named requirement is tested where the
        // reading comes to it, so one that it never reaches tests nothing.
        let unvalued = Cell::new(None);
        let nested_member = Cell::new(None);
        let faults = (&unvalued, &nested_member);
        let without = trial.without;
        #[cfg(test)]
        if without.is_some() {
            tests::GUARD_PROBES.set(tests::GUARD_PROBES.get() + 1);
        }
        let callable = |node: &SourceUse| -> Option<bool> {
            if let Some((_, answer)) = trial.laws.iter().find(|(site, _)| *site == node.site()) {
                return *answer;
            }
            // GEN-10: a call in the body of an `each` or an `any` over
            // `field_types` is tested by the pack evaluator with each
            // iteration's bound operands, not here.
            if node
                .enclosing_conditions()
                .any(|parent| parent.quantifier().is_some())
            {
                return None;
            }
            let failures = crate::declared::size_failures();
            let map = asked.of(&[node]);
            let written = |operand: &SourceUse| -> Option<Type> {
                let read = program.written_of(operand.owner, operand.used)?;
                let ty = match &packs {
                    Some(packs) => packs.project(&read.ty, map).ok()?,
                    None => substitute_within(&read.ty, map),
                };
                let ty = placed(ty, &own);
                whole(&ty).then_some(ty)
            };
            let read = read_requirement(&typer.borrow(), owner, node, &written, (parameters, map));
            if crate::declared::size_failures() != failures {
                typer.borrow_mut().solver.note_requirement_limit();
                return None;
            }
            typer
                .borrow_mut()
                .test_required_call(read?, node, faults, without)
        };
        let constant = |node: &SourceUse, ty: Option<&Type>| -> Option<ConstantValue> {
            typer
                .borrow()
                .requirement_constant(node, ty, parameters, asked.of(&[node]))
        };
        let compares = |operator: BinaryOperator,
                        operands: (&SourceUse, &SourceUse),
                        given: &[(Location, &Argument)]| {
            let typer = typer.borrow();
            related_operands(
                operator,
                operands,
                parameters,
                given,
                (program, &typer.constants),
            )
        };
        // GEN-10: the pack entries the quantifiers' names stand for on this
        // pass go with the requirement to the nullable-tie replay.
        let quantified = |call: &SourceUse,
                          written: &RequirementType<'_>,
                          (entries, one_of_each): (&[PackEntry], &dyn Fn() -> bool)|
         -> Option<bool> {
            let scope = (parameters, asked.of(&[call]));
            let read = read_requirement(&typer.borrow(), owner, call, written, scope)?;
            if names_a_parameter(&read) {
                if !one_of_each() {
                    return None;
                }
                return typer.borrow_mut().entry_requirement(read, call, entries);
            }
            let kept = trial
                .member_reads
                .filter(|member| member.needs(call, &read));
            let retained = kept.map(|_| read.clone());
            let mut typer = typer.borrow_mut();
            typer.nullable_ties.ask_on_passes(entries);
            let held = typer.test_required_call(read, call, faults, without);
            typer.nullable_ties.ask_on_passes(&[]);
            if let (Some(true), Some(member), Some(read)) = (held, kept, retained) {
                member.reads.borrow_mut().push((call.clone(), read));
            }
            held
        };
        let caller_pack = |pack: Location| typer.borrow().stated_pack(pack);
        let held = requires_holds(
            program,
            owner,
            generics,
            &condition,
            &Told {
                named_types: &[],
                reads: trial.reads,
                field: trial.field,
                stated: trial.stated,
                stated_entries: trial.stated_entries,
                deferred: trial.deferred,
                reflected_views: trial.reflected_views,
                value_types: trial.value_types,
                used_value_type: trial.used_value_type,
                options: trial.options,
                constant: &constant,
                compares: &compares,
                callable: &callable,
                quantified: &quantified,
                field_category: &|ty, asked| typer.borrow().field_category(ty, asked),
                unvalued: &unvalued,
                open_alternatives: false,
                type_packs,
                caller_pack: &caller_pack,
                member_fault,
                nested_member: Some(&nested_member),
            },
        );
        // ERR-9: a later alternative cannot undo a failure in an option
        // that this reading actually evaluated.
        let held = held.filter(|_| unvalued.get() != Some(Unvalued::FailedOption));
        let mut typer = typer.borrow_mut();
        if let Some(why) = nested_member.take() {
            typer.solver.note_unjudged(why);
        }
        typer.condition_read(before, held);
        Some((condition, held, unvalued.get()))
    }

    /// Where a `requires` is about to be read: see
    /// [`Typer::condition_read`].
    pub(in crate::values) fn before_condition(&self) -> (CycleMark, usize) {
        (self.solver.cycle_mark(), self.results.diagnostics.len())
    }

    /// GEN-15b, GEN-10g, GEN-16e–f: a negated repeat, or a requirement
    /// that holds only with a repeat left out, is untold, and the
    /// `requires` that names it is read
    /// on. One that `held` tells holds or does not hold whatever that
    /// requirement gives, in whichever order its terms are written:
    /// nothing turns on the repeat, and its `requires.cycle`, found since
    /// `before`, is taken back.
    pub(in crate::values) fn condition_read(
        &mut self,
        (cycles, reported): (CycleMark, usize),
        held: Option<bool>,
    ) {
        if held.is_none() || !self.solver.take_back_cycles(cycles) {
            return;
        }
        self.results.retract_diagnostics(reported, |report, _| {
            report.code == Code::Catalogued(codes::REQUIRES_CYCLE)
        });
    }

    /// Each of the constraint calls `calls`, written in the `requires`
    /// of `declared` of `module`, read with `generics` for the
    /// declaration's generic parameters: the operator it names, the
    /// types it is supplied with, each with where it is written, and
    /// the type its arrow states. `None` for one that names no
    /// operator, a predicate, and for one supplied with what is no
    /// type, or with a type that is not known.
    fn requirements_read(
        &self,
        owner: (usize, usize),
        parameters: &[GenericParameter],
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        calls: &[SourceUse],
    ) -> Vec<Option<Read>> {
        let program = self.env.program;
        let own: Vec<Location> = parameters.iter().map(|generic| generic.at).collect();
        let map: Vec<(Location, &Argument)> = own.iter().copied().zip(generics).collect();
        // GEN-10: a type that spells a type pack, `tuple<...Ps>`, is read
        // with the pack's types, as admission reads it.
        let packs = (!type_packs.is_empty()).then(|| PackTypes::new(parameters, type_packs));
        // What a type written in the condition means, the declaration's
        // generic parameters in place.
        let written = |node: &SourceUse| -> Option<Type> {
            let read = program.written_of(node.owner, node.used)?;
            let ty = match &packs {
                Some(packs) => packs.project(&read.ty, &map).ok()?,
                None => substitute_within(&read.ty, &map),
            };
            // GEN-3: `strip_null(T)` reads the resolved T without its
            // outer `?`; an unresolved T supplies no type.
            let ty = strip_null(placed(ty, &own))?;
            whole(&ty).then_some(ty)
        };
        calls
            .iter()
            .map(|call| read_requirement(self, owner, call, &written, (parameters, &map)))
            .collect()
    }

    /// What answers each requirement that `declaration` of `module`
    /// states, at a call that takes it with `generics` for its generic
    /// parameters: one [`hir::Answer`] for each constraint call that
    /// holds wherever its `requires` does, in the order written.
    ///
    /// GEN-16: "a named operator requirement tests callability with the
    /// supplied types ... it is tested against the operator's value
    /// candidates, and holds where one most-specific value candidate
    /// takes the types supplied (GEN-5)". That candidate is the answer.
    /// GEN-7: where the types name a generic parameter of the
    /// declaration the call is written in, a requirement that
    /// declaration states is the answer, and what answers that is known
    /// where it is called in turn.
    ///
    /// The candidate that answers may state requirements of its own,
    /// which are answered with it. GEN-16d excludes active candidates
    /// on a repeat, and GEN-13 bounds the active requirement instances
    /// of one operator at [`REQUIRING`].
    pub(in crate::values) fn answers(
        &mut self,
        module: usize,
        declaration: usize,
        generics: &[Argument],
    ) -> Vec<hir::Answer> {
        self.answers_for_default(module, declaration, generics, &[])
    }

    /// Also report a requirement known to fail where an inherited default
    /// actually uses it. A symbolic application can leave an answer unread.
    pub(in crate::values) fn answers_for_default(
        &mut self,
        module: usize,
        declaration: usize,
        generics: &[Argument],
        uses: &[(usize, Location)],
    ) -> Vec<hir::Answer> {
        self.answers_at(module, declaration, generics, uses, None)
    }

    /// OPS-12: only a selected comparison default introduces a call at
    /// the user's site. Other requirement tests are not source calls.
    pub(in crate::values) fn answers_at(
        &mut self,
        module: usize,
        declaration: usize,
        generics: &[Argument],
        uses: &[(usize, Location)],
        at: Option<Location>,
    ) -> Vec<hir::Answer> {
        self.answers_reading((module, declaration), (generics, &[]), uses, at)
    }

    /// GEN-10, GEN-16: [`Typer::answers`] of a `callee` with type packs:
    /// what answers each requirement its condition states of itself, a type
    /// that spells one of `type_packs` read with the pack's types. One it
    /// states of every member of a pack is not among them
    /// ([`Typer::member_answers`]).
    pub(in crate::values) fn scalar_answers(
        &mut self,
        callee: (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
    ) -> Vec<hir::Answer> {
        self.answers_reading(callee, (generics, type_packs), &[], None)
    }

    /// OPS-2, GEN-10, GEN-16: what answers each requirement of `callee`,
    /// at a call that takes it with `generics` and `type_packs`, for the
    /// part check alone: its scalar requirements, a type that spells a
    /// pack read with the pack's types, and those it states of every
    /// member of a pack ([`Typer::member_answers`]).
    pub(in crate::values) fn pack_answers(
        &mut self,
        callee: (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
    ) -> Vec<hir::Answer> {
        let mut answers = self.scalar_answers(callee, generics, type_packs);
        answers.extend(self.member_answers(callee, generics, type_packs));
        answers
    }

    /// [`Typer::answers_at`], a type that spells one of `type_packs` read
    /// with the pack's types.
    fn answers_reading(
        &mut self,
        (module, declaration): (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        uses: &[(usize, Location)],
        at: Option<Location>,
    ) -> Vec<hir::Answer> {
        let site = at.filter(|_| {
            let unit = &self.env.program.modules[module];
            let declared = &unit.declarations[declaration];
            Some(module) == self.env.program.core()
                && matches!(
                    declared.kind,
                    DeclarationKind::Implementation(Role::Value, _)
                )
                && matches!(
                    declared.name.as_str(),
                    "eq_" | "ne_" | "lt_" | "le_" | "gt_" | "ge_"
                )
        });
        // OPS-2: core's structural `==` compares each part by what `==`
        // selects for the part's type.
        self.note_parts((module, declaration), generics);
        let program = self.env.program;
        let declared_in = &program.modules[module];
        let declared = &declared_in.declarations[declaration];
        let Some(Detail::Callable(signature)) = declared_in.details.get(declaration) else {
            return Vec::new();
        };
        let Some(condition) = declared.written_condition(self.env.program) else {
            return Vec::new();
        };
        let mut predicates = Vec::new();
        required_calls(&condition, &mut predicates);
        if predicates.is_empty() {
            return Vec::new();
        }
        let file = declared_in.files[declared.file].file;
        let read = self.requirements_read(
            (module, declaration),
            &signature.generics,
            (generics, type_packs),
            &predicates,
        );
        let report_unmet = !uses.is_empty()
            && generics.len() == signature.generics.len()
            && generics.iter().all(resolved_default_argument);
        // GEN-16: answering re-tests each requirement, whether the
        // condition's reading came to it or not. A cycle met again
        // here was reported by the test that began the whole test, or
        // the condition never came to the requirement at all, so
        // answering reports nothing of its own. Where what an inherited
        // default uses is being checked, that is a test of its own, the
        // only check of the operator's `requires`, and reports its
        // cycle; the requirements it does not use are answered alone.
        let answering = self.solver.answering();
        let answers = read
            .into_iter()
            .enumerate()
            .map(|(index, read)| {
                self.solver
                    .set_answering(answering || !uses.iter().any(|(used, _)| *used == index));
                let answer = match read {
                    Some(read) => self.answer_read(
                        (module, declaration),
                        (index, read, &predicates[index]),
                        (file, site),
                        (report_unmet, uses, &condition),
                    ),
                    None => hir::Answer::Unread,
                };
                self.solver.set_answering(answering);
                answer
            })
            .collect();
        self.solver.set_answering(answering);
        answers
    }

    /// GEN-10, GEN-16: what answers each named operator requirement that
    /// `declaration` of `module` states of every member of its type
    /// packs, `each T in types(Ps) { eq_(T, T) -> bool }`, at a call that
    /// takes it with `generics` and `type_packs`: one answer for each
    /// member's requirement that holds, in the order the test reached
    /// them ([`required_member_calls`]). [`Typer::answers`] gives the
    /// others. The test that finds the members' types is taken back; the
    /// call has made it. Where nothing is required of every member, no
    /// test is made.
    pub(in crate::values) fn member_answers(
        &mut self,
        (module, declaration): (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
    ) -> Vec<hir::Answer> {
        if type_packs.is_empty() {
            return Vec::new();
        }
        let program = self.env.program;
        let declared_in = &program.modules[module];
        let declared = &declared_in.declarations[declaration];
        let Some(condition) = declared.written_condition(program) else {
            return Vec::new();
        };
        // GEN-15: only a call the condition requires of every member is
        // answered, not one under a `!`, an `||` or an `any`.
        let sites = required_member_calls(&condition);
        if sites.is_empty() {
            return Vec::new();
        }
        let file = declared_in.files[declared.file].file;
        let reads = RefCell::new(Vec::new());
        let answering = self.solver.answering();
        let mark = self.mark();
        self.solver.set_answering(true);
        self.requires_for_trial(
            (module, declaration),
            (generics, type_packs),
            None,
            TrialFacts {
                member_reads: Some(MemberReads {
                    sites: &sites,
                    reads: &reads,
                }),
                ..TrialFacts::default()
            },
        );
        self.solver.set_answering(answering);
        self.take_back(mark, false);
        reads
            .into_inner()
            .into_iter()
            .map(|(call, read)| {
                // Answering reports nothing of its own: the test above
                // was the call's (GEN-16). The index serves only an
                // unmet report, which is not made here.
                self.solver.set_answering(true);
                let answer = self.answer_read(
                    (module, declaration),
                    (0, read, &call),
                    (file, None),
                    (false, &[], &condition),
                );
                self.solver.set_answering(answering);
                answer
            })
            .collect()
    }

    /// What answers one requirement of `declaration` of `module`, `read`
    /// from the constraint call `predicate`, at `index` among its
    /// predicates, written in `file` ([`Typer::answers_at`]).
    fn answer_read(
        &mut self,
        (module, declaration): (usize, usize),
        (index, read, predicate): (usize, Read, &SourceUse),
        (file, site): (FileId, Option<Location>),
        (report_unmet, uses, condition): (bool, &[(usize, Location)], &SourceUse),
    ) -> hir::Answer {
        let (operator, operands, result, asking) = read;
        // Where no test is underway, the requirement answered is
        // the one the whole test began at (GEN-16); a cycle found
        // under it reports there.
        let rooted = self
            .solver
            .root_if_idle(Location::new(file, predicate.span()));
        // GEN-10g, GEN-16e: a field repeat or a negated cycle has no
        // candidate evidence of its own to record.
        let (testing, step) = self.requirement_step(
            (operator, &asking),
            &operands,
            result.as_ref(),
            predicate,
            file,
            None,
        );
        let at = self.solver.root();
        if let Step::Done(verdict) = step {
            let chain = self.solver.replay_chain(&testing);
            self.solver.record_verdict(chain, verdict);
            if rooted {
                self.solver.leave_root(None);
            }
            return hir::Answer::Unread;
        }
        let negated = testing.negated;
        self.solver.push_test(testing);
        let answer = self.answer(
            (module, declaration),
            (index, (operator, &asking), site),
            (file, operands),
            result.as_ref(),
            negated,
            (report_unmet, uses, condition),
        );
        self.solver.pop_test();
        if rooted {
            self.solver.leave_root(None);
            // GEN-10, GEN-16: a repeat met on the way that flips
            // a requirement tested on the way is the rejection
            // of the whole test; the check runs where the test
            // began.
            self.flip_check(at.unwrap_or(Location::new(file, predicate.span())));
        }
        answer
    }

    /// What answers one requirement of `declared`, at `index` among its
    /// predicates ([`Typer::answers_for_default`]).
    fn answer(
        &mut self,
        (module, declaration): (usize, usize),
        (index, (operator, asking), site): (usize, (OperatorRef, &Asking), Option<Location>),
        (file, operands): (FileId, Vec<(SourceUse, Type)>),
        result: Option<&Type>,
        negated: bool,
        (report_unmet, uses, condition): (bool, &[(usize, Location)], &SourceUse),
    ) -> hir::Answer {
        let program = self.env.program;
        let cycles_before = self.solver.cycles();
        let answered = self.answered((operator, asking), (file, operands), result, true, negated);
        // GEN-16: a cycle found under this test is its rejection,
        // already reported where the test began: nothing answers a
        // requirement the test gives no verdict for.
        if self.solver.cycles() > cycles_before {
            return hir::Answer::Unread;
        }
        match answered {
            Some(Answered::Stated(index)) => hir::Answer::Stated(index),
            Some(Answered::Selected {
                module,
                declaration,
                generics,
                type_packs,
                defaulted,
                operator_defaulted,
                tested,
                comparison,
            }) => {
                if let (Some(site), Some(comparison), Some(reports)) =
                    (site, comparison, self.results.reports())
                {
                    let unit = &program.modules[operator.module];
                    let op = &unit.declarations[operator.declaration];
                    reports.push(crate::values::read_results::Event::Comparison(
                        site,
                        std::rc::Rc::new((
                            crate::values::reports::identity(unit, op),
                            op.exported,
                            std::rc::Rc::unwrap_or_clone(comparison),
                        )),
                    ));
                }
                // The candidate's own requirements are answered
                // with this one under test, as they were tested
                // when it was selected (GEN-7e, GEN-16d).
                let selected = (module, declaration);
                let pushed = tested.is_some_and(|key| self.solver.push_selected(*key, selected));
                let requirements = stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || {
                    if Some(module) == program.core()
                        && program.modules[module].declarations[declaration].name == "compare_"
                        && !type_packs.is_empty()
                    {
                        // OPS-14: the tuple outcome uses one answer per position.
                        self.pack_answers(selected, &generics, &type_packs)
                    } else {
                        self.answers_at(module, declaration, &generics, &[], site)
                    }
                });
                if pushed {
                    self.solver.pop_key();
                }
                hir::Answer::Candidate {
                    operator: (operator.module, operator.declaration),
                    module,
                    declaration,
                    generics,
                    type_packs,
                    defaulted,
                    operator_defaulted,
                    requirements,
                }
            }
            Some(Answered::Unmet) if report_unmet => {
                for &(_, at) in uses.iter().filter(|(used, _)| *used == index) {
                    if !unmet_reported(self.results.diagnostics, at) {
                        let mut report = unmet(program, (module, declaration), at, condition);
                        // GEN-16: the test that began at this
                        // requirement left a candidate out as a repeat:
                        // the report names the candidate and the
                        // requirement that came back to it.
                        if let Some(note) = self.cycle_note() {
                            report = report.with_rule("GEN-3, GEN-16").with_note(note);
                        }
                        self.results.diagnostics.emit(report);
                    }
                }
                hir::Answer::Unread
            }
            Some(Answered::StatedOfMember | Answered::Unmet) | None => hir::Answer::Unread,
        }
    }

    /// Whether `operator` is callable with values of the types
    /// `operands`, to give `result` where one is stated (GEN-16).
    /// `None` when it cannot be told.
    ///
    /// A requirement names a value operation, whatever declares it:
    /// core's OPS-9 has "Addition requires a value `add_(T, T) -> T`" (TADD-2),
    /// which a node's hook calls (FN-3), and a graph that states the
    /// same requirement may call that node's candidate. So it is tested
    /// against the operator's value candidates.
    ///
    /// Types that name a generic parameter of the declaration being
    /// read are callable where its own requirements state it (GEN-7).
    /// Otherwise, and for any other types, the operator is callable
    /// when one most-specific value candidate admits them (GEN-5). So a
    /// candidate that takes every admitted type answers for a generic
    /// parameter. Under OPS-12, `eq_` instead needs the operation stated.
    ///
    /// GEN-10: "Where testing a named operator requirement comes,
    /// through this view and with no negation on the way, to the same
    /// requirement of the same types, it holds there". `site` is the
    /// constraint call that states the requirement.
    pub(in crate::values) fn callable(
        &mut self,
        (operator, asking): (OperatorRef, &Asking),
        mut supplied: (FileId, Vec<(SourceUse, Type)>),
        result: Option<&Type>,
        site: &SourceUse,
        without: Option<&Testing>,
    ) -> Option<bool> {
        // GEN-3, GEN-7, GEN-16: the types supplied and the arrow are
        // asked resolved, so `strip_null(C)` of a `bool` is that `bool`,
        // as the requirements they are compared with are read.
        for (_, ty) in &mut supplied.1 {
            *ty = strip_null_where_resolved(ty.clone());
        }
        let result = result.cloned().map(strip_null_where_resolved);
        let result = result.as_ref();
        // GEN-5, GEN-16: one that ties on a `T?` operand is not answered by
        // reading it.
        if self.nullable_ties.blocks(site, &supplied.1, result) {
            return Some(false);
        }
        // Where no test is underway, this requirement begins the whole
        // test, and a cycle found under it reports here (GEN-16), not at
        // a requirement tested on the way. A call that began the test
        // has set `test_root` to its own site, which then wins.
        let rooted = self
            .solver
            .root_if_idle(Location::new(supplied.0, site.span()));
        let cycles_before = self.solver.cycles();
        let (testing, step) = self.requirement_step(
            (operator, asking),
            &supplied.1,
            result,
            site,
            supplied.0,
            without,
        );
        // Where a repeat flips a requirement, the whole test reports
        // here (GEN-10, GEN-16).
        let at = self
            .solver
            .root()
            .unwrap_or(Location::new(supplied.0, site.span()));
        let chain = self.solver.replay_chain(&testing);
        let order_path = self
            .order_tests
            .traces_requirements()
            .then(|| self.solver.order_requirement_path(&testing));
        if let Step::Done(verdict) = step {
            self.order_tests.record_requirement(order_path, verdict);
            self.solver.record_verdict(chain, verdict);
            if rooted {
                self.solver.leave_root(None);
            }
            return verdict;
        }
        let negated = testing.negated;
        let ties =
            self.nullable_ties
                .begin_requirement(self.env.program, site, &supplied.1, result);
        self.solver.push_test(testing);
        let answered = self.answered((operator, asking), supplied, result, true, negated);
        if matches!(answered, Some(Answered::Selected { .. }))
            && self.solver.cycles() == cycles_before
        {
            self.solver.note_held_repeat();
        }
        self.solver.pop_test();
        let outcome = self.nullable_ties.end_requirement(ties);
        if rooted {
            self.solver.leave_root(None);
            // GEN-10, GEN-16: a repeat met on the way that flips a
            // requirement tested on the way is the rejection of the
            // whole test; the check runs where the test began.
            self.flip_check(at);
        }
        // GEN-16: a cycle found under this test, its own repeat
        // included, leaves it untold: the requirements give no one
        // answer, and `requires.cycle` already reports it where the
        // whole test began. A repeat with no `!` on the way keeps the
        // #1073 verdict.
        let verdict = if self.solver.cycles() > cycles_before {
            None
        } else {
            answered.map(|answered| !matches!(answered, Answered::Unmet))
        };
        self.solver.record_verdict(chain, verdict);
        let verdict = self.nullable_ties.judged(outcome, verdict);
        self.order_tests.record_requirement(order_path, verdict);
        verdict
    }

    /// GEN-10, GEN-16: where a test of a requirement comes, with no `!`
    /// on the way, back to a candidate whose `requires` it is already
    /// testing with the same types, and a requirement was tested on the
    /// way, the whole test is run again with the repeat left out and
    /// with it counted. A requirement that holds with the repeat left
    /// out and does not hold with it counted has no answer. Where the
    /// whole test needs that answer (GEN-15b), the program rejects as
    /// under a negation, with `requires.cycle` at the call or the
    /// requirement that began the whole test, `at`.
    ///
    /// Whether it needs the answer is told by one more run, which leaves
    /// each such requirement untold. With `b(i64, i64)` one of them,
    /// `b(i64, i64) -> str || T == i64` holds for an `i64` in either order
    /// of its sides. That run can read a side the whole test did not come
    /// to, and a repeat in it is checked in turn, until none is left.
    fn flip_check(&mut self, at: Location) {
        let Some(ReplayPlan { root, mut records }) = self.solver.take_repeats() else {
            return;
        };
        let mut withheld: Rc<Vec<UntoldPath>> = Rc::default();
        loop {
            let known = withheld.len();
            let mut met_more = false;
            let mut next = 0;
            while let Some(record) = records.get(next).cloned() {
                next += 1;
                let mut forced = |holds| {
                    let forced = Some((record.key.clone(), holds));
                    self.flip_run(&root, forced, &withheld).verdicts
                };
                let left_out = forced(false);
                let counted = forced(true);
                let flipped = record.flipped(&left_out, &counted);
                if flipped.is_empty() {
                    continue;
                }
                let whole = flipped.iter().any(|path| path.len() == 1);
                Rc::make_mut(&mut withheld).extend(flipped);
                let needed = whole || {
                    let run = self.flip_run(&root, None, &withheld);
                    for met in run.repeats.iter() {
                        met_more |= met.record_in(&mut records);
                    }
                    run.cycled
                };
                if needed {
                    let rule = if record.through_fields {
                        "GEN-10"
                    } else {
                        "GEN-16"
                    };
                    // One repeat is the rejection; the others' checks
                    // report nothing more.
                    self.report_flip(record.key.0, at, record.site, rule);
                    return;
                }
            }
            // A requirement left untold opens the sides after it, where
            // a repeat checked before can flip another requirement, or
            // is met again on another branch.
            if withheld.len() == known && !met_more {
                return;
            }
        }
    }

    /// GEN-16f: counting an admitted candidate turns its successful
    /// direct repeat into a tie. Report at the start of the whole test.
    pub(in crate::values) fn tied_repeat(
        &mut self,
        operator: OperatorRef,
        frame: Option<AdmissionFrame>,
        selected: &[Chosen<'_>],
    ) {
        let Some(at) = self.solver.root() else {
            return;
        };
        // GEN-15b: the enclosing condition may still settle independently.
        // Recording evidence revisits even the arms it did not need.
        if !self.solver.answering()
            && let Some(site) = selected.iter().find_map(|c| self.needed_repeat(frame, c))
        {
            self.report_flip(operator, at, site, "GEN-16");
        }
    }

    /// GEN-15b: only a tied finalist needs this probe. Withholding the
    /// repeat can reach alternatives that ordinary admission never reads.
    fn needed_repeat(
        &mut self,
        frame: Option<AdmissionFrame>,
        chosen: &Chosen<'_>,
    ) -> Option<Location> {
        let test = chosen.test.as_deref()?;
        let site = test.held?;
        let owner = (chosen.module, chosen.declaration);
        let (_, condition) = required(self.env.program, owner)?;
        if condition.condition_term().predicate() == Some(Predicate::Call) {
            return Some(site);
        }
        let guard = chosen.guard.as_ref()?;
        let mark = self.mark();
        // Ranking may have tested another candidate last.
        self.solver.testing_candidate(frame, owner);
        let probe = self.requires_told_with_options(
            owner,
            (&chosen.generics, &chosen.type_packs),
            (&guard.laws, &guard.stated),
            &guard.options,
            None,
            Some(test),
        );
        self.take_back(mark, false);
        (!matches!(probe, Some((_, Some(true), _)))).then_some(site)
    }

    /// Reports a requirement with no answer that the whole test needs. An
    /// enclosing `requires` that is settled without it takes the report
    /// back ([`Typer::condition_read`]).
    fn report_flip(
        &mut self,
        operator: OperatorRef,
        at: Location,
        site: Location,
        rule: &'static str,
    ) {
        self.solver.count_cycle(false);
        if !cycle_reported(self.results.diagnostics, at) {
            let report = cycle_flip(self.env.program, operator, at, Some(site), rule);
            self.results.diagnostics.emit(report);
        }
    }

    /// One run of the whole test for [`Typer::flip_check`]: the
    /// requirement it began at, with the repeat under check, where one is
    /// given, forced the way `forced` says — true for the counted way,
    /// false for the left-out way — and each requirement of `withheld`
    /// left untold. The run reports and keeps nothing of its own: what it
    /// read is taken back, and only a [`FlipRun`] comes out of it.
    fn flip_run(
        &mut self,
        root: &SpecRoot,
        forced: Option<(Tested, bool)>,
        withheld: &Rc<Vec<UntoldPath>>,
    ) -> FlipRun {
        let mark = self.mark();
        let rereads = self.rereads;
        let spent = self.spent;
        let cycles_before = self.solver.cycles();
        let replay = self.solver.begin_replay(forced, Rc::clone(withheld));
        let root_testing = Testing {
            operator: root.operator,
            operands: root.operands.iter().map(|(_, ty)| ty.clone()).collect(),
            result: root.result.clone(),
            asking: root.asking.clone(),
            site: root.site,
            through_fields: false,
            negated: false,
            candidate: None,
            held: None,
        };
        // The run begins where the test began; the repeat under check
        // comes back to this first test or to one below it, and is
        // forced where it does ([`Typer::requirement_step`]).
        let root_key = root_testing.key();
        self.solver.push_test(root_testing);
        let answered = self.answered(
            (root.operator, &root.asking),
            (root.file, root.operands.clone()),
            root.result.as_ref(),
            true,
            false,
        );
        self.solver.pop_test();
        self.solver.record_verdict(
            Some((0, vec![(root_key, None)])),
            answered
                .as_ref()
                .map(|answered| !matches!(answered, Answered::Unmet)),
        );
        let run = FlipRun {
            verdicts: self.solver.end_replay(replay),
            cycled: self.solver.cycles() > cycles_before,
            repeats: self.solver.met_repeats(),
        };
        self.rereads = rereads;
        self.spent = spent;
        self.take_back(mark, false);
        debug_assert!(self.solver.no_active_tests());
        debug_assert!(self.solver.depth() == 0);
        run
    }

    /// The step a requirement at `site` adds to those being tested, and
    /// whether it holds there without a test: GEN-10, one that comes back
    /// to a requirement still being tested through `field_types`, with
    /// no `!` on the way, holds there. For other positive repeats,
    /// [`Typer::answered`] tests the remaining candidates (GEN-16d).
    /// Answering a call's requirements takes
    /// the same steps as testing them did, so a candidate tested to hold
    /// is the one answered (#1073).
    ///
    /// GEN-16: where the test comes back with a `!` on the way, a `!`
    /// that the repeat or any requirement between the two tests stands
    /// under, the requirements give no one answer, and the program
    /// rejects with `requires.cycle` at the call or the requirement
    /// that began the whole test, not at one tested on the way.
    ///
    /// GEN-10, GEN-16: a repeat with a requirement tested on the way is
    /// kept ([`crate::values::requirement_solver::FlipRecord`]) for [`Typer::flip_check`], which runs the
    /// whole test again with the repeat forced the other way: a
    /// speculating run forces each meeting of the repeat under check,
    /// and reports and keeps nothing of its own.
    fn requirement_step(
        &mut self,
        (operator, asking): (OperatorRef, &Asking),
        operands: &[(SourceUse, Type)],
        result: Option<&Type>,
        site: &SourceUse,
        file: FileId,
        without: Option<&Testing>,
    ) -> (Testing, Step) {
        let requested = self.requested_result((operator, asking), operands, result);
        let testing = Testing {
            operator,
            operands: operands.iter().map(|(_, ty)| ty.clone()).collect(),
            // GEN-8: the output the call asks for, with the operator's
            // defaults in place, as `answered` tells a return by: `spin(Row)`
            // and `spin(Row) -> str` are one requirement where the default
            // gives `str`.
            result: requested.clone().flatten(),
            asking: asking.clone(),
            site: Location::new(file, site.span()),
            through_fields: site.enclosing_conditions().any(|node| over_fields(&node)),
            negated: site
                .enclosing_conditions()
                .any(|node| node.predicate() == Some(Predicate::Not)),
            candidate: None,
            held: None,
        };
        // GEN-16f: withhold exactly the repeat that admission saw, after
        // resolving the operands, arrow and result defaults in both reads.
        if requested.is_some() && without.is_some_and(|test| test.same_requirement(&testing)) {
            return (testing, Step::Done(None));
        }
        // GEN-15b: `flip_check` found that this one has no answer.
        if self.solver.withholds(&testing) {
            return (testing, Step::Done(None));
        }
        if matches!(requested, Some(Some(Type::Scalar(crate::Scalar::Bool))))
            && let Some(holds) = self.order_repeat(&testing)
        {
            return (testing, Step::Done(Some(holds)));
        }
        // A mismatched arrow cannot hold through a cycle (GEN-16).
        if requested.is_some()
            && let Some((step, report_at)) = self.solver.repeat(&testing)
        {
            if let Some(at) = report_at
                && !cycle_reported(self.results.diagnostics, at)
            {
                self.results.diagnostics.emit(cycle(
                    self.env.program,
                    operator,
                    at,
                    Some(testing.site),
                ));
            }
            return (testing, step);
        }
        if self.solver.no_active_tests() {
            self.solver.remember_root(|| SpecRoot {
                operator,
                file,
                operands: operands.to_vec(),
                result: testing.result.clone(),
                asking: testing.asking.clone(),
                site: testing.site,
            });
        }
        (testing, Step::Test)
    }

    /// GEN-47: decide a repeat through plain order requirements before GEN-16d
    /// can exclude the ordering candidate that started the query.
    fn order_repeat(&mut self, testing: &Testing) -> Option<bool> {
        let program = self.env.program;
        let plain_order = |step: &Testing| {
            !step.negated
                && !step.asking.callback
                && step.asking.options.is_empty()
                && Some(step.operator.module) == program.core()
                && matches!(
                    program.modules[step.operator.module].declarations[step.operator.declaration]
                        .name
                        .as_str(),
                    "lt_" | "le_" | "gt_" | "ge_"
                )
        };
        if !plain_order(testing) {
            return None;
        }
        let active = &self.order_tests.active;
        let repeat = active
            .iter()
            .position(|order| order.operands.as_slice() == testing.operands.as_slice())?;
        if !self
            .solver
            .requirements_since(active[repeat].requirement_mark)
            .all(plain_order)
        {
            return None;
        }
        Some(self.order_tests.repeat_refusal(repeat).is_none())
    }

    /// The step a call adds to the tests underway: its own test of its
    /// operator (GEN-16: a repeat may come back to a candidate whose
    /// `requires` is already being tested, "for a call or for a
    /// requirement"). The types it supplies stand in the operator's
    /// parameter order, a configuration parameter aside, and the output
    /// it asks for is read with its written generic values and its
    /// place taking part (GEN-8), keyed as [`Typer::answered`] keys a
    /// requirement by. An implied call supplies its own lookup request.
    /// Returns `None` where the call meets no candidate at
    /// all, which no requirement repeats (GEN-5).
    fn call_step(
        &mut self,
        operator: OperatorRef,
        given: &[Given],
        wanted: &Wanted,
        site: Location,
        asking: Option<&Asking>,
    ) -> Option<Testing> {
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return None;
        };
        // What the call writes of the operator's generics (GEN-8): a
        // type, or a constant of the parameter's type.
        let mut found: Vec<Option<Argument>> = vec![None; public.generics.len()];
        for argument in given {
            let Some(index) = argument.key.generic_parameter(public) else {
                continue;
            };
            found[index] = Some(match &public.generics[index].kind {
                GenericKind::Type => Argument::Type(argument.ty().clone()),
                GenericKind::Value(_) => {
                    // GEN-13a: a plain one has the type of its place.
                    let ty = callable_value_pattern(self.env.program, public, index);
                    let value = self
                        .given_constant(argument.node.as_ref()?, ty.as_ref())
                        .unwrap_or(ConstantValue::Unknown);
                    Argument::Constant(Constant {
                        text: crate::values::operands::constant_text(argument.node.as_ref()?),
                        value,
                    })
                }
                GenericKind::Pack { .. } | GenericKind::Plain => continue,
            });
        }
        let said = found.iter().any(Option::is_some);
        // GEN-8: the place the call's output is expected at takes part
        // in the output it asks for, as an arrow does.
        let supplied = crate::values::requests::public_inputs(public, given);
        from_place(public, wanted.place, &supplied, &mut found);
        let Requested {
            place: requested,
            unfit,
            ..
        } = self.request_output(
            operator,
            public,
            found,
            &supplied,
            said,
            crate::values::requests::OutputInputs::Inferred,
        );
        if unfit.is_some() {
            return None;
        }
        // GEN-10, GEN-16: the call that began the whole test is kept,
        // each operand with the node it is written as, to run the test
        // again both ways where it meets a repeat
        // ([`Typer::flip_check`]).
        let asking = asking
            .cloned()
            .unwrap_or_else(|| self.call_asking((operator, public), given));
        self.solver.remember_root(|| {
            let operands = supplied
                .iter()
                .zip(&public.parameters)
                .zip(given)
                .filter(|((_, parameter), _)| !parameter.configuration)
                .filter_map(|((ty, _), argument)| Some((argument.node.clone()?, ty.cloned()?)))
                .collect();
            SpecRoot {
                operator,
                file: site.file,
                operands,
                result: requested
                    .clone()
                    .or_else(|| wanted.place.cloned())
                    .or_else(|| fixed_result(self.env.program, operator)),
                asking: asking.clone(),
                site,
            }
        });
        Some(Testing {
            operator,
            // A configuration parameter is no operand, as it is not of
            // a requirement (GEN-16).
            operands: supplied
                .into_iter()
                .zip(&public.parameters)
                .filter(|(_, parameter)| !parameter.configuration)
                .filter_map(|(ty, _)| ty.cloned())
                .collect(),
            result: requested
                .or_else(|| wanted.place.cloned())
                .or_else(|| fixed_result(self.env.program, operator)),
            asking,
            site,
            through_fields: false,
            negated: false,
            candidate: None,
            held: None,
        })
    }

    /// What a requirement asks of its operator's result, as the call it
    /// names would (GEN-8): the operator's result with its defaults and
    /// the types supplied in place, or the arrow where those say nothing.
    /// The outer `None` is for a requirement no call meets: an arrow the
    /// call does not give, `spin(Row) -> i64` where the default gives
    /// `str`, or a default that does not fit (GEN-13). [`Typer::answered`]
    /// tests it so.
    fn requested_result(
        &self,
        (operator, asking): (OperatorRef, &Asking),
        operands: &[(SourceUse, Type)],
        result: Option<&Type>,
    ) -> Option<Option<Type>> {
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Some(result.cloned());
        };
        let mut found = options_of_operator(public, &asking.options);
        let said = found.iter().any(Option::is_some);
        let supplied = asking.candidate_inputs(public, operands.iter().map(|(_, ty)| ty));
        from_place(public, result, &supplied, &mut found);
        let Requested {
            place: requested,
            unfit,
            ..
        } = self.output_requested(operator, public, found, &supplied, said);
        if unfit.is_some() {
            return None;
        }
        if let (Some(requested), Some(arrow)) = (&requested, result)
            && !self.admits(arrow, requested)
        {
            return None;
        }
        Some(
            requested
                .or_else(|| result.cloned())
                .or_else(|| fixed_result(self.env.program, operator)),
        )
    }

    /// The report of a call at `at` that is left unjudged because a
    /// requirement's test went past [`REQUIRING`]: GEN-13, "an
    /// implementation has a bound on the instances of one declaration,
    /// and rejects the program where they pass it". `None` when no test
    /// has gone past it since the count was `before`.
    pub(in crate::values) fn past_requiring_since(
        &self,
        before: u32,
        at: Location,
    ) -> Option<Diagnostic> {
        (self.solver.past_requiring() > before).then(|| {
            error(
                Category::Type,
                codes::INSTANCE_LIMIT,
                at,
                format!(
                    "which candidate this call takes is not told: a candidate's `requires` \
                     exceeds the type-size bound, requires one operator more than \
                     {REQUIRING} times over, or is asked for more than {} combinations of \
                     stated alternatives",
                    crate::INSTANCES
                ),
                "GEN-13",
            )
        })
    }

    /// Emits [`Typer::past_requiring_since`], once at `at`; true where
    /// it applies.
    pub(in crate::values) fn report_past_requiring(&mut self, before: u32, at: Location) -> bool {
        let Some(report) = self.past_requiring_since(before, at) else {
            return false;
        };
        // ERR-9: a construction that writes its type, `Box<i64>(x: 1)`,
        // is judged as the type and as the call, which start together.
        if !limit_reported(self.results.diagnostics, at) {
            instance_limit(&[at], report.message, self.results.diagnostics);
        }
        true
    }

    /// GEN-3: reports at `at` the candidate whose `requires` this compiler
    /// cannot judge, for a call left untold for it; once, as a call can be
    /// read again. True where there is one.
    pub(in crate::values) fn report_unjudged(
        &mut self,
        unjudged: Option<Unjudged>,
        at: Location,
    ) -> bool {
        let Some(unjudged) = unjudged else {
            return false;
        };
        if !unmet_reported(self.results.diagnostics, at) {
            let report = unjudged_candidate(self.env.program, unjudged, at);
            self.results.diagnostics.emit(report);
        }
        true
    }

    /// OPS-12, GEN-5: ask for ne_ with the same two operand types as
    /// the complement's eq_ requirement, using its sites for the trial.
    pub(in crate::values) fn selects_complement(
        &mut self,
        ty: &Type,
        expected: (usize, usize),
    ) -> bool {
        self.selects_comparison(ty, expected, "ne_")
    }

    /// GEN-44, OPS-12: check a closed comparison's ordinary admission,
    /// including the order predicate where the symbol asks for it. A scalar may
    /// select core's concrete candidate rather than the generic `expected` one;
    /// a candidate outside core is the program's override and does not qualify.
    pub(in crate::values) fn selects_comparison(
        &mut self,
        ty: &Type,
        expected: (usize, usize),
        name: &str,
    ) -> bool {
        let program = self.env.program;
        let unit = &program.modules[expected.0];
        let Some(condition) = unit.declarations[expected.1].written_condition(program) else {
            return false;
        };
        let mut calls = Vec::new();
        required_calls(&condition, &mut calls);
        let [call] = calls.as_slice() else {
            return false;
        };
        let Some(declaration) = unit.scope.get(name).and_then(|indices| {
            indices
                .iter()
                .copied()
                .find(|&index| unit.declarations[index].kind == DeclarationKind::Operator)
        }) else {
            return false;
        };
        let operator = OperatorRef {
            module: expected.0,
            declaration,
        };
        let operands = call
            .requirement_operands()
            .map(|node| (node, ty.clone()))
            .collect();
        matches!(
            self.answered((operator, &Asking::default()), (self.env.file, operands),
                Some(&Type::Scalar(crate::Scalar::Bool)), false, false),
            Some(Answered::Selected { module, .. }) if module == expected.0
        )
    }

    /// FMT-5 asks for the normal value conversion to `str` for a type
    /// that the native formatter does not directly format.
    pub(in crate::values) fn text_converter(
        &mut self,
        operand: crate::values::SourceUse,
        ty: &Type,
    ) -> Result<Callee, Unconverted> {
        use Unconverted::NoCandidate;
        let program = self.env.program;
        let module = program.core().ok_or(NoCandidate)?;
        let core = &program.modules[module];
        let declaration = core
            .scope
            .get("convert")
            .ok_or(NoCandidate)?
            .iter()
            .copied()
            .find(|&index| core.declarations[index].kind == DeclarationKind::Operator)
            .ok_or(NoCandidate)?;
        let operator = OperatorRef {
            module,
            declaration,
        };
        let result = Type::Scalar(crate::Scalar::Str);
        let Answered::Selected {
            module,
            declaration,
            generics,
            type_packs,
            defaulted,
            operator_defaulted,
            ..
        } = self
            .answered(
                (operator, &Asking::default()),
                (self.env.file, vec![(operand.clone(), ty.clone())]),
                Some(&result),
                false,
                false,
            )
            .ok_or(Unconverted::Untold)?
        else {
            return Err(NoCandidate);
        };
        let Detail::Callable(signature) = &program.modules[module].details[declaration] else {
            return Err(NoCandidate);
        };
        let given: Vec<_> = fixed(&signature.generics).zip(&generics).collect();
        let packs = PackTypes::new(&signature.generics, &type_packs);
        let supplied = signature
            .parameters
            .iter()
            .find(|parameter| !parameter.configuration)
            .ok_or(NoCandidate)?;
        // The formatter holds the whole argument and needs the text
        // itself. Recheck with the selected types and the same TYPE-10
        // fixed-list argument fit as an ordinary value candidate.
        let fits = packs
            .project(&supplied.ty, &given)
            .is_ok_and(|taken| self.admits(&taken, ty) || fixed_list_for_parameter(&taken, ty));
        let gives = signature
            .result
            .as_ref()
            .and_then(|given_result| packs.project(given_result, &given).ok());
        if !fits || gives.as_ref() != Some(&result) {
            return Err(NoCandidate);
        }
        let requirements = self.answers(module, declaration, &generics);
        Ok(Callee::Candidate {
            operator: (operator.module, operator.declaration),
            operator_generics: vec![
                Argument::Type(result.clone()),
                Argument::Type(ty.clone()),
                Argument::Type(result),
            ],
            operator_type_packs: Vec::new(),
            module,
            declaration,
            generics,
            type_packs,
            defaulted,
            operator_defaulted,
            requirements,
            test_candidates: self.env.test_candidates,
        })
    }

    /// GEN-8: what the call a requirement names asks of its result,
    /// supplied with `operands` and asked to give `result`, with the
    /// types the operator's own requirement admits for it. `None` where
    /// the call would be rejected so: a default it would take is not of
    /// its parameter's type (GEN-13), or the operator's defaults make its
    /// output another type than the arrow's. GEN-13d: exhaustion leaves
    /// the answer unknown, including under negation.
    fn requirement_call(
        &mut self,
        (operator, asking): (OperatorRef, &Asking),
        public: &Signature,
        operands: &[&Type],
        result: Option<&Type>,
        testing_requirement: bool,
    ) -> Result<ReadCall, TypeStorageLimit> {
        let mut found = options_of_operator(public, &asking.options);
        let said = found.iter().any(Option::is_some);
        let supplied = if testing_requirement {
            asking.candidate_inputs(public, operands.iter().copied())
        } else {
            // FMT-5 and OPS-12 also use this lookup for ordinary calls.
            requirement_inputs(public, operands.iter().copied(), &asking.options)
        };
        from_place(public, result, &supplied, &mut found);
        let Requested {
            place: requested,
            result_sets,
            unfit,
            ..
        } = self.output_requested(operator, public, found, &supplied, said);
        if let Some(failure) = unfit {
            if matches!(failure, crate::values::requests::Unfit::StorageLimit) {
                self.solver.note_requirement_limit();
                return Err(TypeStorageLimit);
            }
            return Ok(None);
        }
        // With `operator count<T, const mode: i64 = 0>(value: T) -> i64`,
        // `requires count(bool) -> str` holds for no candidate.
        if let (Some(requested), Some(arrow)) = (&requested, result)
            && !self.admits(arrow, requested)
        {
            return Ok(None);
        }
        // What the call asks of the result: with the operator's
        // defaults, or as its arrow says.
        let asked = requested
            .or_else(|| result.cloned())
            .or_else(|| fixed_result(self.env.program, operator));
        let among = intersect_results(result_sets.into_iter());
        Ok(Some((asked, among)))
    }

    /// What answers a requirement that `operator` is callable with
    /// values of the types `operands`, to give `result` where one is
    /// stated: see [`Typer::callable`], which says when it holds.
    /// `None` when it cannot be told.
    ///
    /// GEN-16g: "the requirement then holds only where the candidate
    /// selected marks that parameter so". The modifiers take no part in
    /// selecting it, so it is asked of them once it is selected.
    ///
    /// GEN-7b, condition 2: one of an entry of a pack of the body's that no
    /// statement or candidate answers for every type is tried for each way in
    /// which the body's `each` holds of that entry.
    pub(super) fn answered(
        &mut self,
        asked: (OperatorRef, &Asking),
        (file, operands): (FileId, Vec<(SourceUse, Type)>),
        result: Option<&Type>,
        testing_requirement: bool,
        negated: bool,
    ) -> Option<Answered> {
        let sided = testing_requirement
            && !negated
            && asked.1.options.is_empty()
            && asked.1.marks.is_empty()
            && !asked.1.callback
            && self.flow.entry_sides().is_empty()
            && !self.solver.in_repeat()
            && {
                let types: Vec<_> = operands.iter().map(|(_, ty)| ty).chain(result).collect();
                self.lone_entry(&types).is_some()
            };
        if !sided {
            return self.answered_whole(
                asked,
                (file, operands),
                result,
                testing_requirement,
                negated,
            );
        }
        let mark = self.mark();
        let cycles = self.solver.cycles();
        let answered = self.answered_whole(asked, (file, operands.clone()), result, true, false);
        if !matches!(answered, None | Some(Answered::Unmet)) || self.solver.cycles() > cycles {
            return answered;
        }
        match self.holds_for_entry(asked, (file, &operands), result) {
            BySides::Proved => {}
            BySides::Unproved => return answered,
            BySides::PastLimit => {
                self.solver.note_requirement_limit();
                return None;
            }
        }
        self.take_back(mark, false);
        self.solver.note_provisional();
        Some(Answered::StatedOfMember)
    }

    /// [`Self::answered`] by the whole `requires` of the body.
    fn answered_whole(
        &mut self,
        (operator, asking): (OperatorRef, &Asking),
        (file, operands): (FileId, Vec<(SourceUse, Type)>),
        result: Option<&Type>,
        testing_requirement: bool,
        negated: bool,
    ) -> Option<Answered> {
        let marked: Vec<Type> = if asking.marks.is_empty() {
            Vec::new()
        } else {
            operands.iter().map(|(_, ty)| ty.clone()).collect()
        };
        let answered = self.answered_by_types(
            (operator, asking),
            (file, operands),
            result,
            testing_requirement,
            negated,
        )?;
        let Answered::Selected {
            module,
            declaration,
            ..
        } = &answered
        else {
            return Some(answered);
        };
        if asking.marks.is_empty() {
            return Some(answered);
        }
        let program = self.env.program;
        let callable = |module: usize, declaration: usize| match program.modules[module]
            .details
            .get(declaration)
        {
            Some(Detail::Callable(signature)) => Some(signature),
            _ => None,
        };
        let public = callable(operator.module, operator.declaration)?;
        let holds = asking.marked_by(public, callable(*module, *declaration)?);
        // GEN-7b: for a type that names a generic parameter of the body,
        // an instance may select another candidate than the one that takes
        // every type. Where that one is marked otherwise, each instance
        // tells.
        let own = self.stated_for();
        if marked.iter().any(|ty| mentions(ty, &own))
            && self
                .requirement_candidates(operator, asking.temporal)
                .iter()
                .any(|&(_, _, signature)| {
                    asking.marked_by(public, signature) != holds
                        && !takes_output(signature)
                        && may_take(signature, &marked, result)
                })
        {
            self.solver.note_open_type();
            return None;
        }
        Some(if holds { answered } else { Answered::Unmet })
    }

    /// The same for the types alone, whatever modifiers the requirement
    /// states before them: only what the body states is held to those.
    fn answered_by_types(
        &mut self,
        (operator, asking): (OperatorRef, &Asking),
        (file, operands): (FileId, Vec<(SourceUse, Type)>),
        result: Option<&Type>,
        testing_requirement: bool,
        negated: bool,
    ) -> Option<Answered> {
        let own = self.stated_for();
        let generic = operands.iter().any(|(_, ty)| mentions(ty, &own))
            || result.is_some_and(|result| mentions(result, &own));
        let program = self.env.program;
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return None;
        };
        // A requirement is tested as the call it names would select
        // (GEN-8). It writes no generic argument: its arrow is what its
        // place expects, and the types it is supplied with are its
        // arguments.
        let types: Vec<&Type> = operands.iter().map(|(_, ty)| ty).collect();
        let Some((asked, among)) = self
            .requirement_call(
                (operator, asking),
                public,
                &types,
                result,
                testing_requirement,
            )
            .ok()?
        else {
            return Some(Answered::Unmet);
        };
        // GEN-2, GEN-16: a nested tie is judged at the call as the outer
        // reads make it, which asks of its result what those operands and
        // arrow ask, not what the whole ones do (#1886).
        let read = self.nullable_ties.read_operands().map(<[Type]>::to_vec);
        let arrow = self.nullable_ties.read_arrow().cloned();
        if let Some(read) = read {
            let types: Vec<&Type> = read.iter().collect();
            let read_call = self
                .requirement_call(
                    (operator, asking),
                    public,
                    &types,
                    arrow.as_ref().or(result),
                    testing_requirement,
                )
                .ok()?;
            self.nullable_ties.ask_read_call(Some(read_call));
        }
        if generic {
            // GEN-7: what the declaration being read states is evidence
            // for the same call: this operator, these types, and the
            // same output asked. `requires window(T) -> list<T, 5>` does
            // not say the bare `window(T)`, which asks for the
            // operator's default, is callable.
            let types: Vec<&Type> = operands.iter().map(|(_, ty)| ty).collect();
            let states = |requirement: &Requirement| {
                requirement.operator == operator
                    // GEN-7b, condition 6: known only from a requirement
                    // with the same options. Which kind of candidate the
                    // body's own asks for does not matter: each instance
                    // judges the callee's (GEN-7e).
                    && requirement.asking.options == asking.options
                    && requirement.asking.covers(asking)
                    && (!asking.callback || requirement.matches_callback_result(result))
                    && requirement.operands.iter().eq(types.iter().copied())
                    && match self.asked_by(requirement) {
                        Some(None) => asked.as_ref().is_none_or(|asked| {
                            determined_public_result(public)
                                .is_some_and(|declared| self.admits(asked, &declared))
                        }),
                        Some(Some(stated)) => asked
                            .as_ref()
                            .is_none_or(|asked| self.admits(asked, &stated)),
                        None => false,
                    }
            };
            if let Some(stated) = self.requirements().iter().find(|one| states(one)) {
                return Some(Answered::Stated(stated.index));
            }
            let named: Vec<_> = types.iter().copied().chain(result).collect();
            if self.member_requirements(&named).iter().any(states) {
                self.solver.note_provisional();
                return Some(Answered::StatedOfMember);
            }
        }
        // GEN-16b: a graph's requirement asks for a candidate of either
        // kind, as a call in it does (GEN-5a), and any other for a value
        // candidate, whatever body names the declaration.
        // A `var` mark drops none (condition 3): what a body gives it is
        // judged against the candidate its instance selects (GEN-16g).
        let mut candidates = self.requirement_candidates(operator, asking.temporal);
        // FN-15: nor is a type supplied an output that one could take.
        candidates.retain(|(_, _, signature)| !takes_output(signature));
        // GEN-7b.4, FN-17c: a value arrow cannot supply a void callback.
        if asking.callback && result.is_none() {
            candidates.retain(|(_, _, signature)| signature.result.is_none());
        }
        if unreadable(public, &candidates) {
            self.solver.note_misdeclared();
            return None;
        }
        // GEN-16 and GEN-3: the requirement holds where a candidate takes
        // the types, and a candidate takes them where its own `requires`
        // holds. GEN-16d leaves out each candidate already being
        // tested for this requirement. FMT-5's conversion is a call, as a named
        // one is, and not a requirement under test: the requirements of
        // its candidates are (`testing_requirement`).
        let key = testing_requirement.then(|| {
            (
                operator,
                operands
                    .iter()
                    .map(|(_, ty)| ty.clone())
                    .collect::<Vec<_>>(),
                asked.clone(),
                asking.clone(),
            )
        });
        // A kept answer does not tell whether the requirement ties below
        // itself for outer reads it was not tested with (#1886, #1902).
        if let Some(answer) = key.as_ref().and_then(|key| {
            let reread = negated || !self.nullable_ties.replays(key);
            if !reread
                && self
                    .solver
                    .reuse_cycle(|at| cycle_reported(self.results.diagnostics, at))
            {
                return Some(None);
            }
            self.solver.known_answer(key, reread)
        }) {
            self.nullable_ties.kept(key.as_ref());
            return answer;
        }
        let before = self.solver.footprint();
        let ties_before = self.nullable_ties.count();
        // GEN-7, GEN-16c–d. The repeat key and the caller's statements
        // refer to the supplied types. Only candidate matching uses the
        // payload of a direct atomic argument (TYPE-12, #5146).
        let may_be_open = generic && !self.states_unmet((operator, asking), &operands, result);
        let mut operands = operands;
        if testing_requirement {
            for (_, ty) in &mut operands {
                if let Some(payload) = asking.value_payload(ty) {
                    *ty = payload.clone();
                }
            }
        }
        let nullable_operand = operands.iter().any(|(_, ty)| holds_nullable(ty));
        let open: Option<Vec<Type>> =
            may_be_open.then(|| operands.iter().map(|(_, ty)| ty.clone()).collect());
        let mut given: Vec<Given> = operands
            .into_iter()
            .enumerate()
            .map(|(position, (node, ty))| {
                let at = Location::new(file, node.span());
                let value = Expr {
                    kind: ExprKind::Unread,
                    ty,
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
                Some(Given::read(position, node, value))
            })
            .collect::<Option<_>>()?;
        // GEN-16h: the options, as a call that gives them has them.
        given.extend(self.option_arguments(public, operator, &asking.options));
        // A requirement writes no generic argument (GEN-16).
        let wanted = Wanted {
            named_spread: None,
            said: None,
            place: asked.as_ref(),
            among,
            explicit_result: false,
            lifted: None,
            callback: None,
        };
        // FMT-5's conversion is a call, as a named one is: its own test
        // is a step of the tests underway, so a requirement can come
        // back to it (GEN-16). Record the same value-only lookup used
        // for admission, even in a graph or test.
        let step = if testing_requirement {
            None
        } else {
            self.solver
                .root()
                .and_then(|site| self.call_step(operator, &given, &wanted, site, Some(asking)))
        };
        let earlier = self.solver.replace_unjudged(None);
        let admission = self.solver.begin_admission(key.as_ref(), step);
        let frame = admission.frame;
        // Each requirement under test is a level of the typer calling
        // itself; `stacker` gives the thread more stack where it runs low.
        let refused = crate::values::candidates::Refused::default();
        let ((mut selected, untold), excluded) =
            stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || {
                self.admitted_for_requirement(
                    operator,
                    &candidates,
                    &given,
                    &wanted,
                    (frame, &refused, asking.temporal.then_some(Role::Temporal)),
                )
            });
        // GEN-7b, GEN-7c: no one candidate takes every type the body
        // admits. That is a "no" only where none takes any of them: each
        // refuses by its own condition, or has another form whatever the
        // body's parameters stand for. Otherwise it is not told.
        let for_some = !untold
            && selected.len() != 1
            && open.is_some_and(|open| {
                let refused = refused.borrow();
                candidates.iter().any(|&(module, declaration, signature)| {
                    !refused.contains(&(module, declaration))
                        && may_take(signature, &open, asked.as_ref())
                })
            });
        if for_some {
            self.solver.note_open_type();
        }
        // GEN-7b: one candidate known to take every type the body admits
        // meets the requirement, though a narrower one is not told. Each
        // instance selects between them. FMT-5's conversion is a call, and a
        // `!` asks that no candidate takes any: neither is settled so.
        let provisional =
            untold && generic && testing_requirement && !negated && selected.len() == 1;
        if provisional {
            self.solver.note_provisional();
        }
        let untold = (untold || for_some) && !provisional;
        self.solver.end_admission(admission);
        // GEN-3: a requirement not told for a condition this compiler cannot
        // judge leaves the condition that names it so.
        let unjudged = self.solver.replace_unjudged(earlier);
        if testing_requirement && !generic {
            let why = unjudged.as_ref().filter(|_| untold).cloned();
            self.solver.cache_cycle(before, why.clone());
            // GEN-13: another candidate can ask the same growing question.
            // A nullable tie or a changed outer reading needs its own trial.
            if untold
                && !negated
                && self.nullable_ties.count() == ties_before
                && self.nullable_ties.read_operands().is_none()
                && let Some(key) = key.as_ref()
            {
                self.solver
                    .cache_independent(before, key.clone(), None, why);
            }
        }
        if untold && let Some(unjudged) = unjudged {
            self.solver.note_unjudged(unjudged);
        }
        let mut comparison = None;
        if let Some(reports) = self.results.reports() {
            use crate::selections::{Form, Origin, Outcome, Setting};
            let op = &program.modules[operator.module].declarations[operator.declaration];
            if !testing_requirement && let Some(arg) = given.first() {
                let at = arg.value.at;
                let mut call = self.report_header(operator, at, at, Form::Named, wanted.place);
                call.origin = Origin::Implied("FMT-5");
                call.setting = Setting::ValueBody;
                if !untold {
                    call.outcome = self.report_outcome(
                        operator,
                        &given,
                        &selected,
                        excluded,
                        Some(Role::Value),
                    );
                    // FMT-5 diagnoses a missing unique conversion even
                    // when GEN-5 has several survivors. Keep those ties.
                    if let Outcome::Rejected { code, .. } = &mut call.outcome {
                        *code = codes::OPERATOR_NO_CANDIDATE;
                    }
                }
                reports.push(crate::values::read_results::Event::Site(std::rc::Rc::new(
                    call,
                )));
            } else if Some(operator.module) == program.core()
                && matches!(op.name.as_str(), "eq_" | "compare_")
                && let Outcome::Selected(report) =
                    self.report_outcome(operator, &given, &selected, excluded, None)
            {
                comparison = Some(std::rc::Rc::from(report));
            }
        }
        if let Some(admitted) = &mut self.admitted {
            let each = selected
                .iter()
                .map(|chosen| (chosen.module, chosen.declaration));
            *admitted = each.collect();
        }
        if untold {
            return None;
        }
        self.nullable_ties
            .answered(ties_before, selected.len(), nullable_operand, key.as_ref());
        // GEN-5: "Select exactly one most-specific admitted candidate."
        let answered = match (selected.pop(), selected.is_empty()) {
            // GEN-16, GEN-2d: a candidate with a default that fails for the
            // call is no instance the requirement could name.
            (Some(chosen), true) if !chosen.ambiguous_reads && !chosen.default_fails() => {
                Answered::Selected {
                    module: chosen.module,
                    declaration: chosen.declaration,
                    defaulted: chosen.defaulted().to_vec(),
                    operator_defaulted: chosen.operator_defaulted(),
                    generics: chosen.generics,
                    type_packs: chosen.type_packs,
                    tested: key.clone().map(Box::new),
                    comparison,
                }
            }
            _ => Answered::Unmet,
        };
        // GEN-16d: selection may have recorded direct exclusions for
        // smaller types (FMT-5). Those answers can still serve siblings.
        if !provisional {
            if self.solver.footprint() == before {
                self.solver.cache_answer(key, &answered);
            } else if let Some(key) = key.filter(|_| !generic) {
                self.solver
                    .cache_independent(before, key, Some(&answered), None);
            }
        }
        Some(answered)
    }

    /// GEN-16: the note naming the cycle for a rejection whose whole
    /// test left a candidate out as a repeat: the candidate, and the
    /// requirements from its `requires` back to it, in order. `None`
    /// where the test met no repeat, or met one whose candidate is not
    /// known. The first repeat met is named: the one that came back to
    /// the candidate the whole test is testing, which the sketch names
    /// "the candidate being tested". The note does not say the repeat
    /// was the only cause of the rejection.
    pub(in crate::values) fn cycle_note(&self) -> Option<String> {
        let record = self.solver.first_left_out()?;
        let (module, declaration) = record.candidate?;
        let Detail::Callable(signature) =
            self.env.program.modules[module].details.get(declaration)?
        else {
            return None;
        };
        let name = &self.env.program.modules[module].declarations[declaration].name;
        let step = |(operator, operands, ..): &Tested| {
            let name =
                &self.env.program.modules[operator.module].declarations[operator.declaration].name;
            let operands: Vec<String> = operands.iter().map(Type::to_string).collect();
            format!("`{name}({})`", operands.join(", "))
        };
        let mut steps = record.steps.iter().map(step);
        let mut note = format!(
            "requirement cycle: `{name}{signature}` requires {}",
            steps.next()?
        );
        for step in steps {
            note.push_str(&format!(", whose candidate requires {step}"));
        }
        note.push_str(", the candidate being tested; it is left out");
        Some(note)
    }
}

/// GEN-3: the rejection at `at` of a call that could take the candidate
/// `unjudged`, whose `requires` this compiler cannot judge there.
pub(in crate::values) fn unjudged_candidate(
    program: &Program,
    Unjudged {
        candidate: (module, declaration),
        unvalued,
        member_report,
    }: Unjudged,
    at: Location,
) -> Diagnostic {
    if let Some(report) = member_report {
        let mut report = Rc::unwrap_or_clone(report);
        report.primary = at;
        return report;
    }
    let condition = program.modules[module].declarations[declaration].requirement(program);
    // ERR-9: an option can fail before the candidate's guard is tested,
    // including when it has no guard to supply a related location.
    if condition.is_none() && unvalued == Some(Unvalued::FailedOption) {
        return Unvalued::failed_option(at);
    }
    let condition = condition.expect("a condition is required to report an unjudged guard");
    match unvalued {
        Some(why) => why.report(program, (module, declaration), at, &condition),
        None => unjudged(program, (module, declaration), at, &condition),
    }
}

/// Whether a type of the requirement names a parameter of any declaration.
fn names_a_parameter((_, operands, result, _): &Read) -> bool {
    let mut types = operands.iter().map(|(_, ty)| ty).chain(result);
    types.any(names_parameter)
}

/// The key that stands for any one entry of the pack declared at `pack`. No
/// name is written there.
fn any_entry(pack: Location) -> Location {
    Location::new(pack.file, hgl_source::Span::empty(pack.span.start))
}

/// Whether `ty` names a parameter that is none of `own`, as the name that a
/// quantifier of the candidate binds.
fn names_another(ty: &Type, own: &[Location]) -> bool {
    let another = |at: Location| !own.contains(&at) && !own.iter().any(|of| any_entry(*of) == at);
    ty.any_part(
        &|part| match part {
            Type::Parameter { at, .. } | Type::PackMember { pack: at, .. } => another(*at),
            _ => false,
        },
        &|constant| constant.value.names_where(&another),
    )
}

/// Adds to `given` the key of each entry of `packs` that `ty` names.
fn entries_named(ty: &Type, packs: &[Location], given: &mut Vec<(Location, ConstantValue)>) {
    let found = RefCell::new(given);
    ty.any_part(
        &|part| {
            if let Type::PackMember { pack, key, .. } = part
                && packs.contains(pack)
            {
                found.borrow_mut().push((*pack, key.value.clone()));
            }
            false
        },
        &|_| false,
    );
}

/// GEN-7, GEN-16: whether a candidate may take operands of these types for
/// some type each open generic parameter in them stands for. The forms
/// alone are compared: its `requires` and a parameter it repeats are not.
///
/// A candidate that gives a `T?` takes nothing where the type `asked` is no
/// `?`: a `list<T>` is never one, and a bare parameter only for a type that is
/// itself nullable, which the body says nothing of. Core's OPS-9 asks
/// `!nullable_operand(T) -> T` so, and a body that states `add_(T, T) -> T`
/// adds with `{invalid: .identity}` (TADD-1).
fn may_take(signature: &Signature, operands: &[Type], asked: Option<&Type>) -> bool {
    let nullable = |ty: &Type| matches!(ty, Type::Nullable(_) | Type::Unknown | Type::Hole);
    if asked.is_some_and(|asked| !nullable(asked))
        && matches!(signature.result, Some(Type::Nullable(_)))
    {
        return false;
    }
    operands.iter().enumerate().all(|(position, operand)| {
        let Some(parameter) = signature.parameters.get(position) else {
            return signature
                .parameters
                .iter()
                .any(|taken| taken.pack.is_some());
        };
        let taken = match &parameter.ty {
            Type::Nullable(payload) if !matches!(operand, Type::Nullable(_)) => payload,
            ty => ty,
        };
        parameter.pack.is_some() || crate::declared::same_type(taken, operand) != Some(false)
    })
}

/// GEN-10, GEN-15, GEN-17: the sites of the constraint calls `condition`
/// requires of every member of a type pack: each in the body of an `each`
/// over `types(Ps)` or `arg_keys(Ps)`, an `each` nested in one included,
/// that the condition itself, or a side of its `&&`, is, and there the
/// body itself or a side of its `&&`. A call under a `!`, an `||` or an
/// `any` is not required.
fn required_member_calls(condition: &SourceUse) -> Vec<crate::body::Site> {
    let mut sites = Vec::new();
    member_calls(condition, false, &mut sites);
    sites
}

/// One step of [`required_member_calls`] at `node`, `in_pack` where an
/// `each` over a pack holds it.
fn member_calls(node: &SourceUse, in_pack: bool, sites: &mut Vec<crate::body::Site>) {
    let node = node.condition_term();
    if node.quantifier() == Some(CollectionMode::All) {
        if let (Some(domain), Some(body)) = (node.iteration_domain(), node.iteration_body())
            && pack_view(domain).is_some()
        {
            member_calls(&body, true, sites);
        }
        return;
    }
    match node.predicate() {
        Some(Predicate::Call) if in_pack => sites.push(node.site()),
        Some(Predicate::And) => {
            for side in node.parts() {
                member_calls(&side, in_pack, sites);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    thread_local! {
        /// Guard readings with a successful repeat withheld.
        pub(super) static GUARD_PROBES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    // GEN-15b, GEN-16f: the fallback settles the first arm. Probing the
    // unique winner would branch into two larger requirements at every level.
    #[test]
    fn a_unique_winner_needs_no_guard_probe() {
        let source = concat!(
            "operator p<A, B>(a: A, b: B) -> i64\n",
            "impl const fn p<A, B>(a: A, b: B) -> i64 => 1\n",
            "impl const fn p<B>(a: i64, b: B) -> i64\n",
            "    requires (p(i64, B) -> i64) || ((p(i64, list<B>) -> i64) && ",
            "(p(i64, tuple<B, i64>) -> i64)) => 2\n",
            "const fn probe() -> i64 => p(1, \"x\")\n",
        );
        let reset = || GUARD_PROBES.set(0);
        let measure = || GUARD_PROBES.get();
        let (diagnostics, work) = crate::tests::analyse_with_core(source, reset, measure);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        assert_eq!(work, 0, "{diagnostics:?}");
    }
}
