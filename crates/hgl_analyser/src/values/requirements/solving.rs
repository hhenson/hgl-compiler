//! Typing adapter for named requirements. It supplies the solver with
//! resolved operands, candidate admissions and the sites of diagnostics.

use super::*;
use crate::values::fit::fixed_list_for_parameter;
use crate::values::nullable_ties::holds_nullable;
use crate::values::requirement_solver::{
    AdmissionFrame, Answered, CycleMark, ProofScope, REQUIRING, ReplayVerdict, SpecRoot, Step,
    Tested, Testing, Unjudged, type_depth,
};

/// How near the end of its stack a thread may be before a requirement's
/// test is given more ([`Typer::answered`]). A level of the test takes
/// about 35 KiB in an unoptimised build.
const RED_ZONE: usize = 256 * 1024;

/// How much more stack a thread is given where it runs low: room for
/// some dozens of levels.
const STACK_GROWTH: usize = 4 * 1024 * 1024;

/// GEN-3: `strip_null(T)` is T without its outer `?`, read from a type
/// that is resolved, and binds nothing. Where a T is not yet resolved
/// the type it stands in supplies none.
pub(in crate::values) fn strip_null(ty: Type) -> Option<Type> {
    without_strip_null(ty, false)
}

/// GEN-3: `ty` with each `strip_null(T)` of a resolved T read, and each
/// other left as it is written. A requirement as stated and a query of
/// it are both read so before they are compared (GEN-7).
pub(in crate::values) fn strip_null_where_resolved(ty: Type) -> Type {
    without_strip_null(ty.clone(), true).unwrap_or(ty)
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

/// Facts available only at the place this requirement is tested.
#[derive(Default)]
pub(super) struct TrialFacts<'a> {
    /// GEN-18 answers supplied by the call's static function arguments.
    pub(super) laws: &'a [(crate::body::Site, Option<bool>)],
    /// GEN-6 options supplied by the call, including defaults.
    pub(super) options: &'a [CandidateOption],
    /// GEN-7c: the parts of the condition the caller's `requires` states.
    pub(super) stated: &'a [crate::body::Site],
    /// GEN-7c evidence for a forwarded value parameter's type.
    pub(super) value_types: &'a [(usize, Type)],
    /// GEN-7c: records that the tested condition used a stated type.
    pub(super) used_value_type: Option<&'a Cell<bool>>,
    /// The part of the condition to judge, where not the whole of it.
    pub(super) part: Option<&'a SourceUse>,
    /// GEN-10, GEN-16: a named requirement that spells a type pack is
    /// supplied with the trial's types for it. Set for the conditions of
    /// an operator candidate at a call.
    pub(super) supplied_packs: bool,
    /// GEN-10, GEN-16: where given, each named requirement over a type
    /// pack's members that holds, with the constraint call that states
    /// it, read with the member's types ([`Typer::member_answers`]).
    pub(super) member_reads: Option<MemberReads<'a>>,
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
        self.with_requirement_root(at, |typer| {
            let step = typer.call_step(operator, given, wanted, at);
            let frame = step.map(|step| typer.solver.push_test(step));
            let earlier = typer.solver.replace_unjudged(None);
            let result = read(typer, frame);
            let unjudged = typer.solver.replace_unjudged(earlier);
            if frame.is_some() {
                typer.solver.pop_test();
            }
            (result, unjudged)
        })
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

    pub(super) fn requires_told(
        &mut self,
        callee: (usize, usize),
        generics: &[Argument],
    ) -> Option<(SourceUse, Option<bool>, Option<Unvalued>)> {
        self.requires_told_with_packs(callee, generics, &[], None)
    }

    /// The same check with any resolved type packs available to GEN-10
    /// quantifiers in the condition.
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
        let arguments: Vec<_> = signature
            .generics
            .iter()
            .zip(bindings.iter())
            .map(|(parameter, bound)| {
                bound.clone().unwrap_or_else(|| match parameter.kind {
                    GenericKind::Value(_) => Argument::Constant(unsaid()),
                    _ => Argument::Type(Type::Unknown),
                })
            })
            .collect();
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
        (laws, options): (&[(crate::body::Site, Option<bool>)], &[CandidateOption]),
        part: &SourceUse,
    ) -> Option<bool> {
        let trial = TrialFacts {
            laws,
            options,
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
    pub(in crate::values) fn requires_told_with_options(
        &mut self,
        (module, declaration): (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        (laws, stated): (&[(crate::body::Site, Option<bool>)], &[crate::body::Site]),
        options: &[CandidateOption],
    ) -> Option<(SourceUse, Option<bool>, Option<Unvalued>)> {
        self.requires_for_trial(
            (module, declaration),
            (generics, type_packs),
            None,
            TrialFacts {
                laws,
                options,
                stated,
                supplied_packs: true,
                ..TrialFacts::default()
            },
        )
    }

    /// A declaration-time member trial may compare a parameter whose
    /// identity the reflected bounds have established (GEN-3, GEN-7).
    pub(super) fn requires_for_trial(
        &mut self,
        (module, declaration): (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        member_fault: Option<&RefCell<Option<crate::values::dependent_packs::MemberFault>>>,
        trial: TrialFacts<'_>,
    ) -> Option<(SourceUse, Option<bool>, Option<Unvalued>)> {
        let program = self.env.program;
        let (parameters, condition) = required(program, (module, declaration))?;
        let condition = trial.part.cloned().unwrap_or(condition);
        let declared = &program.modules[module].declarations[declaration];
        let file = declared.at.file;
        let own: Vec<Location> = parameters.iter().map(|generic| generic.at).collect();
        let map: Vec<(Location, &Argument)> = own.iter().copied().zip(generics).collect();
        // As `admits_call` supplies them, for a condition that does not
        // come through it whole.
        let packs = (trial.supplied_packs && !type_packs.is_empty())
            .then(|| PackTypes::new(parameters, type_packs));
        // What a constant the condition compares with comes to, read
        // where the declaration is written (`crate::constant`). The
        // values the call gives are `generics`, each read as a value of
        // its parameter's type where the call writes it or leaves it to
        // its default.
        let before = self.before_condition();
        // Each projection reads constants and then tests the resulting
        // types with the same typer. Those borrows do not overlap.
        let typer = RefCell::new(self);
        // GEN-16: "a named operator requirement tests callability with
        // the supplied types." Each one is tested where the reading of
        // the condition comes to it, so a side the Boolean connectives
        // never reach, or an option's relation that settles the
        // condition first, tests nothing (GEN-15, GEN-6).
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
            let read = {
                let typer = typer.borrow();
                let written = |operand: &SourceUse| -> Option<Type> {
                    let read = program.written_of(operand.owner, operand.used)?;
                    let ty = match &packs {
                        Some(packs) => packs.project(&read.ty, &map).ok()?,
                        None => substitute_within(&read.ty, &map),
                    };
                    let ty = placed(ty, &own);
                    whole(&ty).then_some(ty)
                };
                read_requirement(&typer, (module, declaration), node, &written, &map)
            }?;
            let (operator, operands, result, asking) = read;
            typer.borrow_mut().callable(
                (operator, &asking),
                (file, operands),
                result.as_ref(),
                node,
            )
        };
        let constant = |node: &SourceUse, ty: Option<&Type>| -> Option<ConstantValue> {
            typer.borrow().source_constant(node, ty).ok()
        };
        let equal = |left: &SourceUse, right: &SourceUse, given: &[(Location, &Argument)]| {
            let typer = typer.borrow();
            equal_operands(
                (left, right),
                parameters,
                given,
                (program, &typer.constants),
            )
        };
        // GEN-10: the pack entries the quantifiers' names stand for on this
        // pass go with the requirement to the nullable-tie replay.
        let quantified = |call: &SourceUse,
                          written: &RequirementType<'_>,
                          entries: &[PackEntry]|
         -> Option<bool> {
            let file = declared.at.file;
            let read = {
                let typer = typer.borrow();
                read_requirement(&typer, (module, declaration), call, written, &map)
            }?;
            let (operator, operands, result, asking) = read;
            // GEN-10: a read at a site required of every member is kept,
            // once however often the condition's reading comes to it.
            let kept = trial.member_reads.filter(|member| {
                let site = call.site();
                member.sites.contains(&site)
                    && !member
                        .reads
                        .borrow()
                        .iter()
                        .any(|(at, (_, kept, arrow, _))| {
                            at.site() == site
                                && arrow == &result
                                && kept
                                    .iter()
                                    .map(|(_, ty)| ty)
                                    .eq(operands.iter().map(|(_, ty)| ty))
                        })
            });
            let read = kept.map(|_| (operator, operands.clone(), result.clone(), asking.clone()));
            let mut typer = typer.borrow_mut();
            typer.nullable_ties.ask_on_passes(entries);
            let held = typer.callable((operator, &asking), (file, operands), result.as_ref(), call);
            typer.nullable_ties.ask_on_passes(&[]);
            if let (Some(true), Some(member), Some(read)) = (held, kept, read) {
                member.reads.borrow_mut().push((call.clone(), read));
            }
            held
        };
        let caller_pack = |pack: Location| typer.borrow().stated_pack(pack);
        let unvalued = std::cell::Cell::new(None);
        let held = requires_holds(
            program,
            (module, declaration),
            generics,
            &condition,
            &Told {
                stated: trial.stated,
                value_types: trial.value_types,
                used_value_type: trial.used_value_type,
                options: trial.options,
                constant: &constant,
                equal: &equal,
                callable: &callable,
                quantified: &quantified,
                unvalued: &unvalued,
                open_alternatives: false,
                type_packs,
                caller_pack: &caller_pack,
                member_fault,
            },
        );
        typer.borrow_mut().condition_read(before, held);
        Some((condition, held, unvalued.get()))
    }

    /// Where a `requires` is about to be read: see
    /// [`Typer::condition_read`].
    pub(in crate::values) fn before_condition(&self) -> (CycleMark, usize) {
        (self.solver.cycle_mark(), self.results.diagnostics.len())
    }

    /// GEN-15, GEN-16e: a requirement whose test comes back to itself
    /// under a `!` is not told, and the `requires` that names it is read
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
            .map(|call| read_requirement(self, owner, call, &written, &map))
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
    /// which are answered with it. That ends: a candidate is selected
    /// only where each of its requirements was told to hold, which is
    /// tested no deeper than [`REQUIRING`].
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
        // GEN-10: answered with the steps it was tested with. One
        // that holds by coming back through `field_types`, or
        // does not hold where the candidate is left out (GEN-16),
        // has no answer of its own to give.
        let (testing, step) = self.requirement_step(
            (operator, &asking),
            &operands,
            result.as_ref(),
            predicate,
            file,
        );
        let at = self.solver.root();
        match step {
            Step::Hold | Step::Fail => {
                let chain = self.solver.replay_chain(&testing);
                self.solver
                    .record_verdict(chain, Some(matches!(step, Step::Hold)));
                if rooted {
                    self.solver.leave_root(None);
                }
                return hir::Answer::Unread;
            }
            Step::Test => {}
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
                // when it was selected: one that comes back to it,
                // or goes past [`REQUIRING`], is not answered.
                let pushed = tested.map(|tested| self.solver.push_key(*tested)).is_some();
                let requirements = stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || {
                    self.answers_at(module, declaration, &generics, &[], site)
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
        let (testing, step) =
            self.requirement_step((operator, asking), &supplied.1, result, site, supplied.0);
        // Where a repeat flips a requirement, the whole test reports
        // here (GEN-10, GEN-16).
        let at = self
            .solver
            .root()
            .unwrap_or(Location::new(supplied.0, site.span()));
        let chain = self.solver.replay_chain(&testing);
        match step {
            Step::Hold => {
                self.solver.record_verdict(chain, Some(true));
                if rooted {
                    self.solver.leave_root(None);
                }
                return Some(true);
            }
            Step::Fail => {
                self.solver.record_verdict(chain, Some(false));
                if rooted {
                    self.solver.leave_root(None);
                }
                return Some(false);
            }
            Step::Test => {}
        }
        let negated = testing.negated;
        let ties =
            self.nullable_ties
                .begin_requirement(self.env.program, site, &supplied.1, result);
        self.solver.push_test(testing);
        let answered = self.answered((operator, asking), supplied, result, true, negated);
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
        self.nullable_ties.judged(outcome, verdict)
    }

    /// GEN-10, GEN-16: where a test of a requirement comes, with no `!`
    /// on the way, back to a candidate whose `requires` it is already
    /// testing with the same types, and a requirement was tested on the
    /// way, the whole test is run again with the repeat left out and
    /// with it counted. Where a requirement's test holds with the
    /// repeat left out and does not hold with it counted, the program
    /// rejects as under a negation, with `requires.cycle` at the call
    /// or the requirement that began the whole test, `at`; nothing is
    /// reported where no test flips so, or where the repeat met no
    /// requirement tested on the way.
    fn flip_check(&mut self, at: Location) {
        let Some(replay) = self.solver.take_repeats() else {
            return;
        };
        let root = replay.root;
        let records = replay.records;
        for record in records.iter() {
            let left_out = self.flip_run(&root, record.key.clone(), false);
            let counted = self.flip_run(&root, record.key.clone(), true);
            if !record.flips(&left_out, &counted) {
                continue;
            }
            self.solver.count_cycle();
            if !cycle_reported(self.results.diagnostics, at) {
                let rule = if record.through_fields {
                    "GEN-10"
                } else {
                    "GEN-16"
                };
                self.results.diagnostics.emit(cycle_flip(
                    self.env.program,
                    record.key.0,
                    at,
                    Some(record.site),
                    rule,
                ));
            }
            // One repeat flipped is the rejection; the others' checks
            // report nothing more.
            break;
        }
    }

    /// One run of the whole test for [`Typer::flip_check`]: the
    /// requirement it began at, with the repeat under check forced the
    /// way `forced` says — true for the counted way, false for the
    /// left-out way. The run reports and keeps nothing of its own:
    /// what it read is taken back, and only the recorded verdicts
    /// (the solver's replay log) come out of it.
    fn flip_run(&mut self, root: &SpecRoot, repeat: Tested, forced: bool) -> Vec<ReplayVerdict> {
        let mark = self.mark();
        let rereads = self.rereads;
        let spent = self.spent;
        let replay = self.solver.begin_replay(repeat, forced);
        let root_testing = Testing {
            operator: root.operator,
            operands: root.operands.iter().map(|(_, ty)| ty.clone()).collect(),
            result: root.result.clone(),
            asking: root.asking.clone(),
            site: root.site,
            through_fields: false,
            negated: false,
            candidate: None,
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
            Some(vec![root_key]),
            answered
                .as_ref()
                .map(|answered| !matches!(answered, Answered::Unmet)),
        );
        let run = self.solver.end_replay(replay);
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
    /// no `!` on the way, holds there; GEN-16, any other repeat with no
    /// `!` on the way does not hold there, the candidate left out, which
    /// [`Typer::answered`] tells. Answering a call's requirements takes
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
        };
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

    /// The step a call adds to the tests underway: its own test of its
    /// operator (GEN-16: a repeat may come back to a candidate whose
    /// `requires` is already being tested, "for a call or for a
    /// requirement"). The types it supplies stand in the operator's
    /// parameter order, a configuration parameter aside, and the output
    /// it asks for is read with its written generic values and its
    /// place taking part (GEN-8), keyed as [`Typer::answered`] keys a
    /// requirement by. `None` where the call meets no candidate at
    /// all, which no requirement repeats (GEN-5).
    fn call_step(
        &mut self,
        operator: OperatorRef,
        given: &[Given],
        wanted: &Wanted,
        site: Location,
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
                GenericKind::Value(ty) => {
                    let value = self
                        .given_constant(argument.node.as_ref()?, Some(ty))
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
        from_place(public, wanted.place, &mut found);
        let supplied = crate::values::requests::public_inputs(public, given);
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
        let asking = self.call_asking((operator, public), given);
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
        from_place(public, result, &mut found);
        let supplied =
            requirement_inputs(public, operands.iter().map(|(_, ty)| ty), &asking.options);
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
                     names a call whose candidate requires another in turn, one operator's \
                     more than {REQUIRING} times over, which this compiler does not follow"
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
            requirements,
            test_candidates: self.env.test_candidates,
        })
    }

    /// GEN-8: what the call a requirement names asks of its result,
    /// supplied with `operands` and asked to give `result`, with the
    /// types the operator's own requirement admits for it. `None` where
    /// the call would be rejected so: a default it would take is not of
    /// its parameter's type (GEN-13), or the operator's defaults make its
    /// output another type than the arrow's.
    pub(super) fn requirement_call(
        &mut self,
        (operator, asking): (OperatorRef, &Asking),
        public: &Signature,
        operands: &[&Type],
        result: Option<&Type>,
    ) -> Option<(Option<Type>, Option<Vec<Type>>)> {
        let mut found = options_of_operator(public, &asking.options);
        let said = found.iter().any(Option::is_some);
        from_place(public, result, &mut found);
        let supplied = requirement_inputs(public, operands.iter().copied(), &asking.options);
        let Requested {
            place: requested,
            among,
            unfit,
            ..
        } = self.output_requested(operator, public, found, &supplied, said);
        if unfit.is_some() {
            return None;
        }
        // With `operator count<T, const mode: i64 = 0>(value: T) -> i64`,
        // `requires count(bool) -> str` holds for no candidate.
        if let (Some(requested), Some(arrow)) = (&requested, result)
            && !self.admits(arrow, requested)
        {
            return None;
        }
        // What the call asks of the result: with the operator's
        // defaults, or as its arrow says.
        let asked = requested
            .or_else(|| result.cloned())
            .or_else(|| fixed_result(self.env.program, operator));
        Some((asked, among))
    }

    /// What answers a requirement that `operator` is callable with
    /// values of the types `operands`, to give `result` where one is
    /// stated: see [`Typer::callable`], which says when it holds.
    /// `None` when it cannot be told.
    fn answered(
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
        let Some((asked, among)) =
            self.requirement_call((operator, asking), public, &types, result)
        else {
            return Some(Answered::Unmet);
        };
        // GEN-2, GEN-16: a nested tie is judged at the call as the outer
        // reads make it, which asks of its result what those operands and
        // arrow ask, not what the whole ones do (#1886).
        let read = self.nullable_ties.read_operands().map(<[Type]>::to_vec);
        let arrow = self.nullable_ties.read_arrow().cloned();
        let read_call = read.map(|read| {
            let types: Vec<&Type> = read.iter().collect();
            self.requirement_call(
                (operator, asking),
                public,
                &types,
                arrow.as_ref().or(result),
            )
        });
        if read_call.is_some() {
            self.nullable_ties.ask_read_call(read_call);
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
        let private_before = self.selection.saw_private_candidates();
        let candidates = self.requirement_candidates(operator, asking.temporal);
        if unreadable(public, &candidates) {
            self.solver.note_misdeclared();
            return None;
        }
        // GEN-16 and GEN-3: the requirement holds where a candidate takes
        // the types, and a candidate takes them where its own `requires`
        // holds. A test that comes back to a requirement still being
        // tested, `text(T?)` requiring `text(T)` with `bytes` for `T`
        // (#1073), finds no candidate there that is shown to take them:
        // that way does not hold. FMT-5's conversion is a call, as a named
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
            self.solver.known_answer(key, reread)
        }) {
            self.nullable_ties.kept(key.as_ref());
            return answer;
        }
        // FMT-5, GEN-5, GEN-16: reuse a previously proved concrete,
        // context-independent value-operator requirement answer whenever
        // active recursion depths stay within GEN-13 and no enclosing active
        // frame can be reached by the proof (#2406).
        let entry_depth = operands
            .iter()
            .map(|(_, ty)| type_depth(ty))
            .chain(asked.as_ref().map(type_depth))
            .max()
            .unwrap_or(0);
        let cache_key = if !negated && self.selection.saw_private_candidates() == private_before {
            stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || {
                self.concrete_cache_key(operator, asking, &operands, asked.as_ref(), generic)
            })
        } else {
            None
        };
        if let Some(cache_key) = cache_key.as_ref()
            && let Some(cached) = program.cached_requirement_answer(cache_key)
            && self
                .solver
                .can_reuse_cached(key.as_ref(), cached.max_inner_depth, &cached.sub_ops)
        {
            self.solver
                .note_cached_hit(entry_depth, cached.max_inner_depth, &cached.sub_ops);
            return Some(restore_cached_answer(cached.answer, key));
        }
        let cache_guard = Box::new(self.begin_cache_guard(operator, entry_depth, private_before));
        let cycles_before = self.solver.cycles();
        let ties_before = self.nullable_ties.count();
        let nullable_operand = operands.iter().any(|(_, ty)| holds_nullable(ty));
        // GEN-7, GEN-16: the types to judge a "no" by, where one names a
        // generic parameter of the body being read. The body may state it.
        let open: Option<Vec<Type>> = (generic
            && !self.states_unmet((operator, asking), &operands, result))
        .then(|| operands.iter().map(|(_, ty)| ty.clone()).collect());
        // Each operand as an argument in its place, of the type
        // supplied: there is no expression to read.
        let mut given: Vec<Given> = match operands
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
            .collect::<Option<_>>()
        {
            Some(given) => given,
            None => {
                self.solver.end_proof_scope(cache_guard.proof);
                return None;
            }
        };
        // GEN-16h: the options, as a call that gives them has them.
        given.extend(self.option_arguments(public, operator, &asking.options));
        // A requirement writes no generic argument (GEN-16).
        let wanted = Wanted {
            said: None,
            place: asked.as_ref(),
            among,
            explicit_result: false,
            callback: None,
        };
        // FMT-5's conversion is a call, as a named one is: its own test
        // is a step of the tests underway, so a requirement can come
        // back to it (GEN-16).
        let step = if testing_requirement {
            None
        } else {
            self.solver
                .root()
                .and_then(|site| self.call_step(operator, &given, &wanted, site))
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
        let unjudged_none = unjudged.is_none();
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
                    call.outcome = self.report_outcome(operator, &given, &selected, excluded);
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
                    self.report_outcome(operator, &given, &selected, excluded)
            {
                comparison = Some(std::rc::Rc::from(report));
            }
        }
        if untold {
            self.solver.end_proof_scope(cache_guard.proof);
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
                    generics: chosen.generics,
                    type_packs: chosen.type_packs,
                    tested: key.clone().map(Box::new),
                    comparison,
                }
            }
            _ => Answered::Unmet,
        };
        self.finish_cache_guard(
            cache_key,
            *cache_guard,
            (unjudged_none, cycles_before, ties_before, provisional),
            &answered,
        );
        // The answer stands for this call's other candidates that ask
        // the same requirement; it is not read elsewhere. One that met a
        // cycle is told for none of them (GEN-16e). A provisional one is
        // noted by each test that rests on it.
        if self.solver.cycles() == cycles_before && !provisional {
            self.solver.cache_answer(key, &answered);
        }
        Some(answered)
    }

    /// Cache key for a concrete, value-only, context-independent requirement
    /// check (FMT-5, GEN-5, GEN-16). Returns `None` when any open generic,
    /// nullable tie, option, temporal candidate, or selection report applies.
    fn concrete_cache_key(
        &self,
        operator: OperatorRef,
        asking: &Asking,
        operands: &[(SourceUse, Type)],
        asked: Option<&Type>,
        generic: bool,
    ) -> Option<crate::program_tables::RequirementCacheKey> {
        if generic
            || asking.temporal
            || !asking.options.is_empty()
            || self.spent
            || self.rereads == 0
            || self.modes.trying_member()
            || self.results.reports().is_some()
            || self.solver.is_speculating()
            || !self.nullable_ties.is_unconstrained()
            || operands.iter().any(|(_, ty)| holds_nullable(ty))
            || asked.is_some_and(holds_nullable)
        {
            return None;
        }
        let program = self.env.program;
        let canonical_operands = operands
            .iter()
            .map(|(_, ty)| crate::canonical::canonical(program, ty))
            .collect::<Option<Vec<_>>>()?;
        let canonical_result = match asked {
            Some(ty) => Some(crate::canonical::canonical(program, ty)?),
            None => None,
        };
        Some(crate::program_tables::RequirementCacheKey {
            operator: (operator.module, operator.declaration),
            temporal: asking.temporal,
            test_candidates: self.env.test_candidates,
            operands: canonical_operands,
            result: canonical_result,
        })
    }

    /// Captures side-effect and recursion counters before proving a candidate
    /// requirement so only pure, outer-independent outcomes are cached.
    fn begin_cache_guard(
        &mut self,
        operator: OperatorRef,
        entry_depth: usize,
        private_before: u32,
    ) -> ConcreteCacheGuard {
        let program = self.env.program;
        ConcreteCacheGuard {
            proof: self.solver.begin_proof_scope(operator, entry_depth),
            past_requiring: self.solver.past_requiring(),
            open_types: self.solver.open_types(),
            provisional: self.solver.provisional(),
            misdeclared: self.solver.misdeclared(),
            flip_records: self.solver.flip_records_len(),
            left_out: self.solver.left_out_len(),
            diagnostics: self.results.diagnostics.len(),
            reported_parts: program.reported_parts.borrow().len(),
            equalities: program.equalities.borrow().len(),
            deferred_uses: program.deferred_uses_count(),
            type_queries: self.type_query_locations.len(),
            ties_limited: self.nullable_ties.limited(),
            private_candidates: private_before,
        }
    }

    /// Stores `answered` in [`Program::requirement_answers`] when the proof
    /// depended on no enclosing frame and left no side effect behind.
    fn finish_cache_guard(
        &mut self,
        cache_key: Option<crate::program_tables::RequirementCacheKey>,
        guard: ConcreteCacheGuard,
        (unjudged_none, cycles_before, ties_before, provisional): (bool, u32, u32, bool),
        answered: &Answered,
    ) {
        let summary = self.solver.end_proof_scope(guard.proof);
        let Some(cache_key) = cache_key else {
            return;
        };
        let program = self.env.program;
        let clean = !summary.depended_on_outer
            && unjudged_none
            && !provisional
            && !self.spent
            && self.rereads > 0
            && self.solver.cycles() == cycles_before
            && self.solver.past_requiring() == guard.past_requiring
            && self.solver.open_types() == guard.open_types
            && self.solver.provisional() == guard.provisional
            && self.solver.misdeclared() == guard.misdeclared
            && self.solver.flip_records_len() == guard.flip_records
            && self.solver.left_out_len() == guard.left_out
            && self.results.diagnostics.len() == guard.diagnostics
            && program.reported_parts.borrow().len() == guard.reported_parts
            && program.equalities.borrow().len() == guard.equalities
            && program.deferred_uses_count() == guard.deferred_uses
            && self.type_query_locations.len() == guard.type_queries
            && self.nullable_ties.limited() == guard.ties_limited
            && self.selection.saw_private_candidates() == guard.private_candidates
            && self.nullable_ties.count() == ties_before;
        if !clean {
            return;
        }
        let answer = match answered {
            Answered::Unmet => Some(crate::program_tables::CachedRequirementAnswer::Unmet),
            Answered::Selected {
                module,
                declaration,
                generics,
                type_packs,
                ..
            } => Some(crate::program_tables::CachedRequirementAnswer::Selected {
                module: *module,
                declaration: *declaration,
                generics: generics.clone(),
                type_packs: type_packs.clone(),
            }),
            Answered::Stated(_) | Answered::StatedOfMember => None,
        };
        if let Some(answer) = answer {
            program.cache_requirement_answer(
                cache_key,
                crate::program_tables::CachedRequirement {
                    answer,
                    max_inner_depth: summary.max_inner_depth,
                    sub_ops: summary.sub_ops,
                },
            );
        }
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
        constant,
    }: Unjudged,
    at: Location,
) -> Diagnostic {
    let condition = program.modules[module].declarations[declaration]
        .requirement(program)
        .expect("only a candidate that states a `requires` is not judged");
    let report = if constant { untold } else { unjudged };
    report(program, (module, declaration), at, &condition)
}

/// GEN-7, GEN-16: whether a candidate may take operands of these types for
/// some type each open generic parameter in them stands for. The forms
/// alone are compared: its `requires` and a parameter it repeats are not.
///
/// A candidate that gives a `T?` takes nothing where the type `asked` is no
/// `?`: a `list<T>` is never one, and a bare parameter only for a type that is
/// itself nullable, which the body says nothing of. Core's OPS-9 asks
/// `!nullable_operand(T) -> T` so, and a body that states `add_(T, T) -> T`
/// adds with `{invalid: .identity}`.
fn may_take(signature: &Signature, operands: &[Type], asked: Option<&Type>) -> bool {
    let nullable = |ty: &Type| matches!(ty, Type::Nullable(_) | Type::Unknown);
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

/// Counters captured around one concrete requirement check so only proofs
/// with no outer-frame dependency or side effect are stored in
/// [`Program::requirement_answers`].
struct ConcreteCacheGuard {
    proof: ProofScope,
    past_requiring: u32,
    open_types: u32,
    provisional: u32,
    misdeclared: u32,
    flip_records: usize,
    left_out: usize,
    diagnostics: usize,
    reported_parts: usize,
    equalities: usize,
    deferred_uses: usize,
    type_queries: usize,
    ties_limited: Option<Location>,
    private_candidates: u32,
}

/// Converts a cached concrete requirement outcome back into [`Answered`].
fn restore_cached_answer(
    cached: crate::program_tables::CachedRequirementAnswer,
    key: Option<Tested>,
) -> Answered {
    match cached {
        crate::program_tables::CachedRequirementAnswer::Unmet => Answered::Unmet,
        crate::program_tables::CachedRequirementAnswer::Selected {
            module,
            declaration,
            generics,
            type_packs,
        } => Answered::Selected {
            module,
            declaration,
            generics,
            type_packs,
            tested: key.map(Box::new),
            comparison: None,
        },
    }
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
