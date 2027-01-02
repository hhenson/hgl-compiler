//! The trials of a requirement that names the generic parameters of the
//! body it stands in: it is tried for each type those may be, and a call is
//! rejected for the types that fail (GEN-7). Part of [`super`].

use super::instances::{ConstArguments, argument_fails, given_in, plain_forwarding};
use super::of_callee::conjuncts_of_spreads;
use super::*;
use crate::declared::{substitute_with_members, weight};

/// The types that one trial gives the values passed on, each by its position
/// among the callee's generic arguments.
type ValueTypes = Vec<(usize, Type)>;

/// GEN-7c: what the caller's `requires` makes known of a callee's condition.
#[derive(Clone, Copy)]
struct StatedOfCallee<'s> {
    /// The parts that it settles, and those that each instance answers.
    parts: &'s [StatedPart],
    /// The quantifiers that hold for the entries of one pack of the caller's.
    entries: &'s [stated::StatedEntry],
}

impl<'a> Typer<'a> {
    /// The rejection of a call at `at`, in the generic body being read, of
    /// `callee` with `generics`, which pass on the body's own generic
    /// parameters, where what the body's `requires` states of those does
    /// not make the callee's `requires`, `condition`, known to hold.
    /// `None` where it does.
    ///
    /// GEN-7: "It is judged once, where it is declared, by what its
    /// `requires` states" (hhenson/hgl_spec#144: a call of another generic
    /// function whose `requires` the body's own stated requirements do not
    /// make known to hold rejects where the body is declared). What the
    /// body states: an equality that binds a parameter (GEN-3), or a bound
    /// on the type of a value parameter (GEN-7c, GEN-13), and a
    /// membership, every member of which, and every combination of them
    /// for two parameters, must make the callee's `requires` hold. So under
    /// `requires Y in {i64, f64}` a call of `inner<X>` under `requires X in
    /// {i64, f64}` holds, and under a superset it does not; under
    /// `requires Y == 1.0` one of `one_only` under `requires X == 1.0`
    /// holds. A named operator requirement the callee states is answered
    /// by the body's own (GEN-16).
    pub(super) fn check_stated_requirements(
        &mut self,
        at: Location,
        callee: (usize, usize),
        arguments: (&[Argument], &[hir::TypePackArgument]),
        condition: &SourceUse,
        laws: &[LawAnswer],
        pending: &Reflection,
    ) -> bool {
        let before = self.results.diagnostics.len();
        let rejected = self.env.program.rejected_instances.borrow().len();
        let sides = self.has_sides().then(|| self.mark());
        let mut ordinary =
            self.check_requirement_trials(at, callee, arguments, condition, laws, pending);
        // GEN-7c, condition 2: under `||` the call is proved on each side. One
        // that is not proved so is reported for the whole `requires`.
        if let Some(mark) = sides
            && self.results.diagnostics.len() > before
        {
            self.take_back(mark, false);
            self.keep_rejected(rejected);
            let types: Vec<_> = (arguments.0.iter())
                .filter_map(|argument| match argument {
                    Argument::Type(ty) => Some(ty),
                    _ => None,
                })
                .chain(arguments.1.iter().flat_map(|pack| &pack.types))
                .collect();
            let by_sides = self.each_side(&types, &mut |typer| {
                let before = typer.results.diagnostics.len();
                typer.check_requirement_trials(at, callee, arguments, condition, laws, pending);
                typer.results.diagnostics.len() == before
            });
            match by_sides {
                BySides::Proved => ordinary = true,
                BySides::Unproved => {
                    ordinary = self
                        .check_requirement_trials(at, callee, arguments, condition, laws, pending);
                }
                BySides::PastLimit => self.report_branch_admission(untold_with_reason(
                    self.env.program,
                    callee,
                    at,
                    condition,
                    TRIAL_LIMIT,
                )),
            }
        }
        // GEN-7e, GEN-16: the types a trial lists may each select another
        // candidate for a requirement of the callee. Each instance reads
        // the call again and answers it with its own.
        if self.results.diagnostics.len() == before && names_operator(self.env.program, condition) {
            self.defer_use(condition, crate::program_tables::Entry::Select, at);
        }
        ordinary
    }

    fn check_requirement_trials(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        condition: &SourceUse,
        laws: &[LawAnswer],
        pending: &Reflection,
    ) -> bool {
        let program = self.env.program;
        let own = self.stated_for();
        let mut evidence_types = generics
            .iter()
            .filter_map(|argument| match argument {
                Argument::Type(ty) => Some(ty),
                _ => None,
            })
            .chain(type_packs.iter().flat_map(|pack| &pack.types))
            .collect::<Vec<_>>();
        let values: Vec<_> = own
            .iter()
            .copied()
            .filter(|at| passes_value_on(generics, *at))
            .collect();
        let reflected = evidence_types.iter().any(|ty| {
            ty.any_part(
                &|part| matches!(part, Type::PackMember { pack, .. } if own.contains(pack)),
                &|_| false,
            )
        });
        let relevant: Vec<_> = own
            .iter()
            .copied()
            .filter(|parameter| {
                passes_on(generics, &[*parameter]) || packs_pass_on(type_packs, &[*parameter])
            })
            .collect();
        let domains = self.finite_domains();
        // GEN-13b: the type of a value can be that of a pack member, which the
        // trials then have to give a type.
        let linked = domains.linked_members(&values, &self.env.signature.generics);
        evidence_types.extend(&linked);
        let dependencies = self.stated_member_dependencies(&evidence_types, &values);
        let choices = self.call_trials(&domains, &relevant, &dependencies, &values);
        let (memberships, past_limit) = (choices.memberships, choices.past_limit);
        let mut combinations = choices.trials;
        let mut stated = self.stated_parts(callee, (generics, type_packs), condition);
        let entries = self.stated_entries_of(callee, (generics, type_packs), condition);
        // GEN-7c, condition 6: what the callee asks of an operator is judged
        // in each instance.
        stated.extend(stated_to_hold(
            self.conjuncts_of_operators(callee, (generics, type_packs))
                .iter()
                .map(SourceUse::site),
        ));
        stated.extend(stated_to_hold(
            self.conjuncts_of_field_names(callee, (generics, type_packs))
                .iter()
                .chain(&conjuncts_of_spreads(
                    program,
                    callee,
                    (generics, type_packs),
                ))
                .chain(&self.conjuncts_of_selected_types(callee, (generics, type_packs)))
                .map(SourceUse::site),
        ));
        stated.extend(stated_to_hold(self.left_to_instance.iter().copied()));
        let stated = StatedOfCallee {
            parts: &stated,
            entries: &entries,
        };
        if !memberships.is_empty() && combinations.is_empty() {
            self.report_branch_admission(untold_with_reason(
                program,
                callee,
                at,
                condition,
                "no combination satisfies the stated finite requirements",
            ));
            return !reflected;
        }
        if memberships.is_empty() {
            combinations.push(Vec::new());
        }
        let bound = self.flow.bound().to_vec();
        let name = &program.modules[callee.0].declarations[callee.1].name;
        let body = &self.env.declaration.name;
        let values_given = self.values_passed_on(generics);
        // OnceCell delays the product of value types until a trial needs it.
        let value_trials = std::cell::OnceCell::new();
        let mut remaining = crate::INSTANCES;
        let limit = || untold_with_reason(program, callee, at, condition, TRIAL_LIMIT);
        if combinations.len() > remaining {
            self.report_branch_admission(limit());
            return !reflected;
        }
        // Past the limit a trial may be one that the `requires` excludes.
        // Where the call is not proved, what the trials observed and reported is
        // taken back: the limit is the reason.
        let speculative = past_limit.then(|| self.mark());
        for combination in &combinations {
            let given: Vec<(Location, &Argument)> = bound
                .iter()
                .chain(combination)
                .map(|(at, argument)| (*at, argument))
                .collect();
            let projected = domains.with_trial_keys(&given);
            let domains = projected.as_ref().unwrap_or(&domains);
            let Some(member_choices) =
                self.stated_member_choices(&evidence_types, &given, &relevant, &values, domains)
            else {
                continue;
            };
            // ERR-9: "Failure during argument evaluation precedes later
            // admission checks": a generic argument worked out from the
            // body's parameters that fails for what the body admits.
            let made = Made {
                rejected: false,
                callee,
                generics: generics.to_vec(),
                type_packs: type_packs.to_vec(),
                defaulted: self.defaulted_of(callee),
                constants: ConstArguments::default(),
                answers: Vec::new(),
                laws: Vec::new(),
                test_candidates: self.env.test_candidates,
                required: None,
                at,
                via: None,
            };
            if let Some(report) = argument_fails(program, &made, &given, &own, self.own_constants())
            {
                if let Some(mark) = speculative {
                    self.take_back(mark, false);
                    self.report_branch_admission(limit());
                    return !reflected;
                }
                self.results.diagnostics.emit(if combination.is_empty() {
                    report
                } else {
                    report.with_note(format!(
                        "for {}, which the `requires` of `{body}` admits",
                        self.members_named(combination).join(" and ")
                    ))
                });
                return true;
            }
            let mut member_trials = domains.member_trials(&member_choices);
            if member_choices.is_empty() {
                member_trials.push(Vec::new());
            }
            let Some(rest) = remaining.checked_sub(member_trials.len()) else {
                if let Some(mark) = speculative {
                    self.take_back(mark, false);
                }
                self.report_branch_admission(limit());
                return !reflected;
            };
            remaining = rest;
            let cycles_before = self.solver.cycles();
            let failed = member_trials.iter().find_map(|members| {
                let member_type = |pack, _: &str, key: &Constant| {
                    members.iter().find_map(|((at, stated), ty)| {
                        (*at == pack && stated.value.same(&key.value) == Some(true))
                            .then(|| ty.clone())
                    })
                };
                let bound = members.iter().map(|(_, ty)| weight(ty)).max().unwrap_or(1);
                let project = |ty: &Type| {
                    // GEN-7: a parameter of the body no trial chooses a type
                    // for keeps its identity ([`identity`]).
                    substitute_with_members(ty, &given, &member_type, bound)
                };
                let placed_generics = generics
                    .iter()
                    .map(|argument| match argument {
                        Argument::Type(ty) => Argument::Type(project(ty)),
                        _ => given_in((program, self.own_constants()), argument, &given, &own),
                    })
                    .collect::<Vec<_>>();
                let placed_packs = type_packs
                    .iter()
                    .cloned()
                    .map(|mut pack| {
                        pack.infer_from_arguments = false;
                        pack.place_types(project);
                        pack
                    })
                    .collect::<Vec<_>>();
                let before = self.solver.past_requiring();
                let reports = self.results.diagnostics.len();
                // GEN-7c.2: when a value type still has choices, leave
                // reflection open until each of those choices is tried.
                let wait_for_types = !pending.favourable.is_empty()
                    && value_trials
                        .get_or_init(|| self.stated_type_trials(generics))
                        .is_some();
                let empty = Reflection::default();
                let held = self.binding_holds(
                    callee,
                    (&placed_generics, &placed_packs),
                    laws,
                    (stated, if wait_for_types { &empty } else { pending }),
                    (&[], None),
                );
                if held == Some(Some(true)) {
                    return None;
                }
                // GEN-7c.2: try the value types alongside this ordinary
                // choice. Cache the domains, never a verdict for another choice.
                // GEN-13b: those linked to one another or to a type of it come
                // first, as the product of the others takes no account of a link.
                let mut tried = false;
                for linked in [true, false] {
                    if self.solver.cycles() != cycles_before
                        || self.solver.past_requiring() != before
                        || self.results.diagnostics.len() != reports
                    {
                        break;
                    }
                    let trials: Option<Cow<'_, [ValueTypes]>> = if linked {
                        let trials = domains.value_type_trials(
                            &values_given,
                            &self.env.signature.generics,
                            (&given, members),
                        );
                        self.linked_type_trials(generics, trials).map(Cow::Owned)
                    } else {
                        let trials = value_trials.get_or_init(|| self.stated_type_trials(generics));
                        trials.as_deref().map(Cow::Borrowed)
                    };
                    let Some(trials) = trials else {
                        continue;
                    };
                    let Some(rest) = remaining.checked_sub(trials.len().saturating_sub(1)) else {
                        if tried {
                            break;
                        }
                        return Some(Err(()));
                    };
                    remaining = rest;
                    tried = true;
                    let mark = self.mark();
                    if self.prove_stated_types(
                        callee,
                        (&placed_generics, &placed_packs),
                        &trials,
                        laws,
                        (stated, pending),
                    ) && self.results.diagnostics.len() == reports
                    {
                        return None;
                    }
                    self.take_back(mark, false);
                }
                Some(Ok((held, before)))
            });
            let Some(outcome) = failed else {
                continue;
            };
            if let Some(mark) = speculative {
                self.take_back(mark, false);
                self.report_branch_admission(limit());
                return !reflected;
            }
            let Ok((held, before)) = outcome else {
                self.report_branch_admission(limit());
                return !reflected;
            };
            // GEN-16: a cycle found under a member's trial is its
            // rejection, already reported where the test began.
            if self.solver.cycles() > cycles_before {
                return !reflected;
            }
            // GEN-13: where the member's trial is not told for a
            // requirement tested past [`REQUIRING`], that is the reason,
            // as it is at a call that gives the member itself.
            if held != Some(Some(false)) && self.report_past_requiring(before, at) {
                return !reflected;
            }
            let members = self.members_named(combination);
            let message = match (held, members.is_empty()) {
                (Some(Some(false)), false) => format!(
                    "the `requires` of `{name}` does not hold for this call for {}, which the \
                     `requires` of `{body}` admits",
                    members.join(" and ")
                ),
                (_, false) => format!(
                    "the `requires` of `{name}` is not known to hold for this call for {}, which \
                     the `requires` of `{body}` admits",
                    members.join(" and ")
                ),
                (Some(Some(false)), true) => format!(
                    "the `requires` of `{name}` does not hold for this call with what the \
                     `requires` of `{body}` binds"
                ),
                (_, true) => format!(
                    "the `requires` of `{name}` is not known to hold for this call under what the \
                     `requires` of `{body}` states"
                ),
            };
            let declared_in = &program.modules[callee.0];
            let declared = &declared_in.declarations[callee.1];
            // GEN-3, ERR-9: this reading's call is rejected, as one whose
            // `requires` does not hold is, so a part check of it, kept to
            // be replayed, finds it so (CTRL-12).
            self.record_rejected(at, callee, generics, type_packs);
            let mut report = error(
                Category::Constraint,
                codes::REQUIRES_UNMET,
                at,
                message,
                "GEN-7",
            )
            .with_related(
                Location::new(declared_in.files[declared.file].file, condition.span()),
                "the condition that is not known to hold",
            )
            .with_note(format!(
                "a generic body is judged once, where it is declared, by what its \
                         `requires` states (GEN-7): state of `{body}`'s generic parameters what \
                         makes this hold"
            ));
            if law_unknown(laws) {
                report = report.with_note(format!(
                    "{LAW_UNKNOWN}: state by itself, in the `requires` of `{body}`, the law \
                     asked of the function it gives (GEN-18)"
                ));
            }
            self.report_branch_admission(report);
            return !reflected;
        }
        if !combinations.is_empty() && remaining == crate::INSTANCES {
            self.report_branch_admission(untold_with_reason(
                program,
                callee,
                at,
                condition,
                "no combination satisfies the stated reflected member bounds",
            ));
            return !reflected;
        }
        true
    }

    /// GEN-7c, GEN-17: try this binding with reflection left open.
    /// Only an unknown verdict needs a second pass that gives unresolved
    /// reflected predicates the answers most favourable to the caller.
    fn binding_holds(
        &mut self,
        callee: (usize, usize),
        given: (&[Argument], &[hir::TypePackArgument]),
        laws: &[LawAnswer],
        (stated, pending): (StatedOfCallee<'_>, &Reflection),
        (value_types, used_value_type): (&[(usize, Type)], Option<&Cell<bool>>),
    ) -> Option<Option<bool>> {
        let judge = |typer: &mut Self,
                     deferred: &[PredicateAnswer],
                     reflected_views: &[hir::TypePackArgument]| {
            typer
                .requires_for_trial(
                    callee,
                    given,
                    None,
                    TrialFacts {
                        laws,
                        stated: stated.parts,
                        stated_entries: stated.entries,
                        deferred,
                        reflected_views,
                        value_types,
                        used_value_type,
                        ..TrialFacts::default()
                    },
                )
                .map(|(_, held, _)| held)
        };
        let held = judge(self, &[], &[]);
        if held != Some(None) || pending.favourable.is_empty() {
            return held;
        }
        // GEN-10a: one choice of input types serves every witness and
        // universal check, including every pass of an enclosing quantifier.
        if let Some(views) = &pending.views
            && let Some(trials) = reflected_types::trials(self, callee, given, views)
        {
            for selection in &trials.selections {
                let mark = self.mark();
                let result = judge(self, &trials.other, selection);
                if result == Some(Some(true)) {
                    return result;
                }
                self.take_back(mark, false);
            }
            return held;
        }
        if pending.both_ways.is_empty() {
            return judge(self, &pending.favourable, &[]);
        }
        let found = Self::consistent_answers(
            &pending.both_ways,
            &mut Vec::new(),
            &pending.favourable,
            &mut |answers| {
                let mark = self.mark();
                let met = judge(self, answers, &[]) == Some(Some(true));
                self.take_back(mark, false);
                met
            },
        );
        match found {
            AnswersFound::Met(answers) => judge(self, &answers, &[]),
            AnswersFound::Unmet(_) => held,
        }
    }

    /// GEN-7c: try direct value-type evidence on the arguments of the
    /// call after substituting the ordinary D3 trial.
    fn prove_stated_types(
        &mut self,
        callee: (usize, usize),
        (generics, packs): (&[Argument], &[hir::TypePackArgument]),
        trials: &[ValueTypes],
        laws: &[LawAnswer],
        (stated, pending): (StatedOfCallee<'_>, &Reflection),
    ) -> bool {
        let program = self.env.program;
        let own = self.env.generic_locations();
        let used_value_type = Cell::new(false);
        trials.iter().all(|types| {
            let mut types = types.clone();
            plain_forwarding(program, callee, generics, &mut types, &own)
                && self.binding_holds(
                    callee,
                    (generics, packs),
                    laws,
                    (stated, pending),
                    (&types, Some(&used_value_type)),
                ) == Some(Some(true))
        }) && (used_value_type.get() || !pending.favourable.is_empty())
    }

    /// Reports a `requires` that does not hold, has an index outside its
    /// tuple (EXPR-7), or is not told for a constant this compiler does not
    /// work out, for an instance a call at `at` makes: `callee` with
    /// `generics`, called at `made` in the body of what `at` calls ([`crate::values::instance_walk::instances_hold`]). `path` gives the calls
    /// from that body's instance out to `at`, which the report names from
    /// the outside in (GEN-7p). True where the application is rejected: it
    /// makes no instance, and what its fields apply is not judged (ERR-9).
    pub(super) fn instance_met(
        &mut self,
        (at, made): (Location, Location),
        callee: (usize, usize),
        (generics, packs): (&[Argument], &[hir::TypePackArgument]),
        path: &dyn Fn() -> Vec<MakingCall>,
    ) -> bool {
        let past_requiring = self.solver.past_requiring();
        let misdeclared = self.solver.misdeclared();
        let cycles_before = self.solver.cycles();
        let slots = requirement_slots(self.env.program, callee, generics, packs);
        let Some((condition, held, unvalued)) =
            self.requires_told_with_packs(callee, &slots, packs, None)
        else {
            return false;
        };
        // GEN-16: a cycle found under the test of this `requires` is
        // its rejection, already reported where the test began.
        if self.solver.cycles() > cycles_before {
            return false;
        }
        let program = self.env.program;
        // EXPR-7: an index outside its tuple rejects whatever the condition
        // comes to. One that names no parameter is reported where it is
        // written (ERR-9).
        let outside = self.outside_applied_tuple(at, callee, (generics, packs));
        let index_rejects = outside.is_some();
        let report = match (outside, held) {
            (Some(None), _) => return true,
            (Some(Some(report)), _) => report,
            (None, Some(false)) => self.unmet_with_field(callee, at, &condition, (generics, packs)),
            // GEN-13: a requirement tested past [`REQUIRING`] is why it
            // is not told, at the application that makes the instance. A
            // call rejected already is not told of the bound too (ERR-9).
            (None, None) => match self.past_requiring_since(past_requiring, at) {
                Some(report)
                    if !limit_reported(self.results.diagnostics, at)
                        && !unmet_reported(self.results.diagnostics, at) =>
                {
                    report
                }
                Some(_) => return false,
                None if let Some(why) = unvalued => why.report(program, callee, at, &condition),
                None if judgeable(program, callee, generics, packs)
                    && self.solver.misdeclared() == misdeclared
                    && !rejected_where_written(self.results.diagnostics, &condition) =>
                {
                    unjudged(program, callee, at, &condition)
                }
                None => return false,
            },
            (None, Some(true)) => return false,
        };
        let rejected = index_rejects || report.code == Code::Catalogued(codes::REQUIRES_UNMET);
        let name = &program.modules[callee.0].declarations[callee.1].name;
        let applied = format!(
            "`{name}` is called here, with the generic arguments this call gives the \
             function it calls"
        );
        line_reports::tell_application(report, (made, applied), path(), self.results.diagnostics);
        rejected
    }
}
