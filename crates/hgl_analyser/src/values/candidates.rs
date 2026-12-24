//! The candidate of an operator that a call selects: which candidates
//! admit the call, how specific each is, and the call of the one selected
//! (GEN-2, GEN-5, GEN-6). Part of the typing pass ([`super`]): a symbol
//! and a call of an operator by its name both select here.

use super::modes::Modes;
use crate::program_tables::InstanceTagTest;
pub(crate) use crate::program_tables::Selecting;
pub(super) use crate::program_tables::{DependentCallback, Given, InstanceResultRead, Key};
use crate::values::SourceUse;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};

use crate::program::Program;
mod defaults;
pub(super) use defaults::{FailedDefault, Implementation, Read, TakenDefault};
mod report;
mod sequence_readings;
use super::nullable_ties::CandidateTrial;
use super::read_state::TieFrame;
use sequence_readings::CandidateGroup;
pub(super) use sequence_readings::contains_sequence;

/// The selected candidates, unsettled evidence and any callback diagnostics.
type Selection<'a> = ((Vec<Chosen<'a>>, bool), Failure);

/// What a failed callback trial reports: its errors, and the parts of
/// those errors, as the declaration's reports of them
/// ([`Program::reported_parts`], OPS-2, GEN-7). The trial is taken back,
/// which drops both; the call that reports the errors reports the parts
/// with them, once ([`Typer::report_failure`]).
#[derive(Clone, Default, PartialEq)]
pub(super) struct Failure {
    /// The errors the trial reported.
    pub(super) diagnostics: Vec<Diagnostic>,
    /// The parts among them, to record as reported with the errors.
    pub(super) parts: Vec<super::ReportedPart>,
}

impl Failure {
    /// True where the trial reported nothing.
    pub(super) fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

use hgl_diagnostics::{Category, Diagnostic, Location};

use super::arguments::Takes;
use super::callback_evidence::{CallbackEvidence, ResultRequirement};
use super::dependent_packs::{
    InferredInputs, InputMatch, PackTypes, dependent_slot, operator_packs, reflects,
    specialize_named_pack,
};
use super::fit::{
    accepts_float, arithmetic, checked_child_result, field_value_type, fixed_list_for_parameter,
    fixed_list_for_unsized, is_integer_literal, lifted_value, negated, not_null, placed, whole,
};
use super::function_arguments::{CallbackInputs, matches_template, operator_callback_type};
use super::inference::{
    bare_parameter, default_fails, defaulted_argument, infer, infer_from_place, mentions,
    pack_bounds, type_pack, unsaid, widening_input,
};
use super::law_calls::CallbackLawInput;
use super::lifting::preferred_call_role;
use super::operands::{constant_text, default_at, generic_default};
use super::operands::{takes_its_type, written_null};
use super::operators::{
    ReflectedCall, Requested, core_dictionary_fallback, dictionary_fallback_type, from_place,
    unreadable,
};
use super::read_results::Event;
use super::requirement_solver::{AdmissionFrame, Unjudged};
use super::requirements::holds;
use super::requirements::{Condition, Unvalued, passes_value_on};
use super::selection::{self, Specific};
use super::{Candidate, Typer};
use crate::body::terms::Predicate;
use crate::body::{
    Site, Term,
    terms::{
        Aggregate, CollectionMode, CoreName, Head, Literal, Operand, Primitive, TypeConstructor,
    },
};
use crate::constant::Fault;
use crate::declared::{
    agree, bind_result, names_parameter, substitute_with_members, substitute_within, weight,
};
use crate::hir::{self, Callee, Expr, ExprKind, Form, ValueCategory};
use crate::program::{Binding, Declaration, LocalKind, OperatorRef, Role};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, FunctionParameter, FunctionType, GenericKind,
    GenericParameter, NamedKind, Pack, ReflectedPack, Scalar, Signature, Type,
};
use crate::{codes, error};

/// The forms considered for operands at one literal precision (ERR-12,
/// ERR-15, GEN-5).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ArgumentForms {
    /// Each argument as it is.
    Whole,
    /// Take a form when its parameter's type calls for one.
    Contextual,
    /// Retry bare bindings whose whole argument is ruled out by the
    /// candidate's condition even without knowing the other bindings.
    ConstrainedPayload,
    /// Also infer an open parameter from a payload when whole matching
    /// did not admit a candidate.
    Payload,
}

/// How an unresolved generic can bind from a result operand.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ResultBinding {
    Whole,
    Success,
    RequiredSuccess,
}

#[derive(Default)]
struct Admissions<'s> {
    known: Vec<(Vec<usize>, Chosen<'s>)>,
    possible: Vec<(usize, Chosen<'s>)>,
    untold: bool,
    fits: bool,
}

#[derive(Default)]
struct FunctionTrials<'a> {
    prepared: Vec<FunctionTrial<'a>>,
    failed: Vec<Failure>,
    public_failures: Vec<Vec<Diagnostic>>,
}

struct FunctionTrial<'a> {
    // The dependent callback is kept from this trial, including its reports.
    reports: Vec<Event>,
    candidate: Candidate<'a>,
    given: Vec<Given>,
    request: Option<Requested>,
}

/// The candidates, by module and declaration, that have the form of the
/// operands and whose own condition does not hold.
pub(super) type Refused = RefCell<HashSet<(usize, usize)>>;

#[derive(Clone, Copy, Default)]
struct AdmissionOptions<'a> {
    // Distinct declarations that passed admission, before any ranking.
    admitted: Option<&'a RefCell<HashSet<(usize, usize)>>>,
    refused: Option<&'a Refused>,
    template_role: Option<Role>,
    pending_default: Option<&'a ReflectedCall>,
    requirement_probe: bool,
    frame: Option<AdmissionFrame>,
}

impl<'s> Admissions<'s> {
    /// Keep each candidate's best arrangement across inference passes.
    fn include(&mut self, next: Self) {
        for (reads, candidate) in next.known {
            let earlier = self.known.iter_mut().find(|(_, earlier)| {
                (earlier.module, earlier.declaration) == (candidate.module, candidate.declaration)
            });
            match earlier {
                Some((previous, chosen)) if previous.len() == reads.len() => {
                    chosen.ambiguous_reads |= *previous != reads || candidate.ambiguous_reads;
                }
                Some((previous, _)) if previous.len() < reads.len() => {}
                Some(earlier) => *earlier = (reads, candidate),
                None => self.known.push((reads, candidate)),
            }
        }
        self.possible.extend(next.possible);
        self.untold |= next.untold;
        self.fits |= next.fits;
    }
}

impl<'a> Typer<'a> {
    /// The candidates of `operator` that admit a call, the most
    /// specific of them (GEN-5), and whether one could not be told to
    /// admit it or not.
    ///
    /// EXPR-5: an integer literal is an `f64` where one is expected; it
    /// selects as the `i64` it is where a candidate takes one. So the
    /// candidates are tried first with no literal widened.
    ///
    /// ERR-15: "An operand of an operator expects the T where the
    /// operator's candidates take one ... Where a candidate takes the
    /// result itself, as `==` and `!=` of two results do (ERR-2), that
    /// candidate is selected and the operands are given whole." ERR-12:
    /// a `T?` "given where a T is expected is read". So the candidates
    /// are tried with each argument as it is, and where none takes the
    /// call so, again with the conversions that fit each candidate's
    /// parameter. The selected argument takes that form in `Typer::fit`.
    pub(super) fn admitted(
        &mut self,
        operator: OperatorRef,
        candidates: &[(usize, usize, &'a Signature)],
        given: &[Given],
        wanted: &Wanted,
        frame: Option<AdmissionFrame>,
    ) -> (Vec<Chosen<'a>>, bool) {
        self.admit_candidates(
            operator,
            candidates,
            given,
            wanted,
            AdmissionOptions {
                frame,
                ..Default::default()
            },
        )
        .0
    }

    /// Test a named requirement with every supplied result or nullable
    /// operand whole. Required calls cannot materialize implicit reads
    /// (GEN-16, ERR-15). `refused` is given each candidate that has the
    /// form of the operands and whose own condition does not hold.
    pub(super) fn admitted_for_requirement(
        &mut self,
        operator: OperatorRef,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
        (frame, refused): (Option<AdmissionFrame>, &Refused),
    ) -> ((Vec<Chosen<'a>>, bool), usize) {
        let (selection, excluded) = self.observed_admission(
            operator,
            candidates,
            given,
            wanted,
            AdmissionOptions {
                refused: Some(refused),
                requirement_probe: true,
                frame,
                ..AdmissionOptions::default()
            },
        );
        (selection.0, excluded)
    }

    /// FN-17: the receiving template supplies the phase of a callback.
    /// The synthetic operands used to match its types have no phase.
    pub(super) fn admitted_for_callback(
        &mut self,
        operator: OperatorRef,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
        role: Role,
        frame: Option<AdmissionFrame>,
    ) -> ((Vec<Chosen<'a>>, bool), usize) {
        let (selection, excluded) = self.observed_admission(
            operator,
            candidates,
            given,
            wanted,
            AdmissionOptions {
                template_role: Some(role),
                frame,
                ..AdmissionOptions::default()
            },
        );
        (selection.0, excluded)
    }

    /// A named call can report what rejected its callback when the rest
    /// of the call picks one candidate and no callback trial succeeds.
    pub(super) fn admitted_with_function_errors(
        &mut self,
        operator: OperatorRef,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
        pending_default: Option<&ReflectedCall>,
        frame: Option<AdmissionFrame>,
    ) -> (Selection<'a>, usize) {
        self.observed_admission(
            operator,
            candidates,
            given,
            wanted,
            AdmissionOptions {
                pending_default,
                frame,
                ..AdmissionOptions::default()
            },
        )
    }

    fn admit_candidates(
        &mut self,
        operator: OperatorRef,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
        options: AdmissionOptions<'_>,
    ) -> Selection<'a> {
        if !options.requirement_probe
            && sequence_readings::may_compete(self.env.program, candidates, given, wanted)
            && let Some(selection) =
                self.sequence_candidates(operator, candidates, given, wanted, options)
        {
            return selection;
        }
        self.admit_reading(
            operator,
            CandidateGroup::all(candidates),
            given,
            wanted,
            options,
        )
    }

    /// Ordinary admission and ranking within one reading (GEN-5).
    fn admit_reading(
        &mut self,
        operator: OperatorRef,
        group: CandidateGroup<'_, 'a>,
        given: &[Given],
        wanted: &Wanted,
        options: AdmissionOptions<'_>,
    ) -> Selection<'a> {
        let has_checked_children = given.iter().any(Given::reads_child);
        let has_results = given
            .iter()
            .any(|argument| !argument.by_place && matches!(argument.value.ty, Type::Result { .. }));
        let has_forms = has_results
            || given.iter().any(|argument| {
                !argument.by_place && matches!(argument.value.ty, Type::Nullable(_))
            });
        let function_trials = given.iter().any(|argument| argument.by_function).then(|| {
            self.function_trials(
                operator,
                group.candidates,
                given,
                wanted,
                options.pending_default,
            )
        });
        let forms = if options.requirement_probe {
            // GEN-16 tests the supplied whole types. Required calls cannot
            // materialize a candidate's implicit result or nullable reads.
            &[ArgumentForms::Whole][..]
        } else if has_forms {
            &[
                ArgumentForms::Whole,
                ArgumentForms::Contextual,
                ArgumentForms::ConstrainedPayload,
                ArgumentForms::Payload,
            ][..]
        } else {
            &[ArgumentForms::Whole][..]
        };
        let mut untold = false;
        for widening in [false, true] {
            let mut fits = false;
            let mut result_forms = Admissions::default();
            for &form in forms {
                let admitted = if let Some(trials) = &function_trials {
                    let mut admitted = Admissions::default();
                    for trial in &trials.prepared {
                        let reflected = trial.request.as_ref().map(|request| Wanted {
                            said: wanted.said,
                            place: request.place.as_ref().or(wanted.place),
                            among: request.among.clone(),
                            explicit_result: wanted.explicit_result,
                            callback: None,
                        });
                        let mut next = self.admitted_as(
                            operator,
                            group.for_candidate(&trial.candidate),
                            &trial.given,
                            reflected.as_ref().unwrap_or(wanted),
                            (widening, form, options),
                        );
                        for (_, chosen) in &mut next.known {
                            chosen.callback_reports.clone_from(&trial.reports);
                            if let Some(request) = &trial.request {
                                chosen.public_generics = Some(request.call_generics.clone());
                                chosen.public_type_packs = request.type_packs.clone();
                            }
                        }
                        admitted.include(next);
                    }
                    admitted
                } else {
                    self.admitted_as(operator, group, given, wanted, (widening, form, options))
                };
                fits |= admitted.fits;
                if has_checked_children || has_results && form != ArgumentForms::Whole {
                    // A more general inference pass can find an admitted
                    // candidate that reads fewer operands (ERR-15). A
                    // checked child can already be read in the whole pass.
                    let keeps_results = admitted.known.iter().any(|(reads, _)| reads.is_empty());
                    result_forms.include(admitted);
                    if keeps_results {
                        break;
                    }
                    continue;
                }
                let takes_types = admitted.fits;
                let (selected, unknown) =
                    self.rank_admitted(operator, given, widening, admitted, options.template_role);
                if !selected.is_empty() || unknown && takes_types {
                    return ((selected, unknown), Failure::default());
                }
                untold |= unknown;
            }
            let takes_types = result_forms.fits;
            let (selected, unknown) = self.rank_admitted(
                operator,
                given,
                widening,
                result_forms,
                options.template_role,
            );
            if !selected.is_empty() || unknown && takes_types {
                return ((selected, unknown), Failure::default());
            }
            untold |= unknown;
            // GEN-5: at this precision, a type fit decides whether to
            // widen literals when an option guard fails. A failed type or
            // named-operator requirement on a generic candidate does not.
            if fits {
                return ((Vec::new(), untold), Failure::default());
            }
        }
        let Some(mut trials) = function_trials else {
            return ((Vec::new(), untold), Failure::default());
        };
        // GEN-4: a public requirement belongs to the operator. If all
        // complete public readings reported the same failure, it is one
        // operator diagnostic, even when multiple candidates saw it.
        if trials.prepared.is_empty()
            && let Some((first, rest)) = trials.public_failures.split_first()
            && rest.iter().all(|failure| failure == first)
        {
            return (
                (Vec::new(), untold),
                Failure {
                    diagnostics: first.clone(),
                    parts: Vec::new(),
                },
            );
        }
        if trials.failed.is_empty()
            && given
                .iter()
                .any(|given| given.by_function && whole(given.ty()))
        {
            // A known callback may have bound a type the ordinary
            // arguments cannot take. Check what the ordinary inputs
            // would ask of it, solely to report a mismatch (FN-17).
            let mut operands = given.to_vec();
            for operand in operands.iter_mut().filter(|given| given.by_function) {
                operand.value.ty = Type::Unknown;
            }
            trials.failed = self
                .function_trials(
                    operator,
                    group.candidates,
                    &operands,
                    wanted,
                    options.pending_default,
                )
                .failed;
        }
        let errors = if trials.failed.len() == 1 {
            trials.failed.pop().unwrap_or_default()
        } else {
            Failure::default()
        };
        ((Vec::new(), untold), errors)
    }

    /// GEN-2 and GEN-8: give a bare nonfallible result a plain place
    /// solely to diagnose an otherwise valid call. Fallible results
    /// already participated in ranking with their contextual success.
    pub(super) fn nullable_result_candidate(
        &mut self,
        operator: OperatorRef,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
    ) -> Option<Chosen<'a>> {
        let Type::Nullable(payload) = wanted.place? else {
            return None;
        };
        if wanted.explicit_result {
            return None;
        }
        let candidates: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|(_, _, signature)| {
                let parameter = signature
                    .result
                    .as_ref()
                    .and_then(|result| bare_parameter(result, &signature.generics));
                // An input mentioning this parameter may already decide it.
                parameter.is_some_and(|index| {
                    let at = signature.generics[index].at;
                    signature
                        .parameters
                        .iter()
                        .all(|input| !mentions(&input.ty, &[at]))
                })
            })
            .collect();
        if candidates.is_empty() {
            return None;
        }
        let plain = Wanted {
            said: wanted.said,
            place: Some(payload),
            among: wanted.among.clone(),
            explicit_result: false,
            callback: None,
        };
        let mark = self.mark();
        let (mut selected, untold) = self.admitted(operator, &candidates, given, &plain, None);
        self.take_back(mark, false);
        if untold || selected.len() != 1 {
            return None;
        }
        let mut chosen = selected.pop()?;
        chosen.nullable_result_fallback = true;
        Some(chosen)
    }

    /// Read each candidate's static arguments once, before ranking the
    /// ordinary arguments' precisions and result forms (FN-17, GEN-5).
    fn function_trials(
        &mut self,
        operator: OperatorRef,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
        pending_default: Option<&ReflectedCall>,
    ) -> FunctionTrials<'a> {
        let program = self.env.program;
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return FunctionTrials::default();
        };
        let mut trials = FunctionTrials::default();
        for &(module, declaration, signature) in candidates {
            let unit = &program.modules[module];
            let Some(slots) = bound(signature, public, given, dependent_slot(unit, signature))
            else {
                continue;
            };
            let mut reports = Vec::new();
            match self.candidate_functions(
                operator,
                (module, declaration, signature),
                (given, &slots),
                wanted,
                &mut reports,
            ) {
                Some(Ok(mut arguments)) => {
                    let call = arguments
                        .iter()
                        .find_map(|argument| argument.dependent_callback.as_ref()?.call.as_ref())
                        .or(pending_default)
                        .cloned();
                    let request = match call {
                        Some(call) => {
                            let mark = self.mark();
                            let before = self.results.diagnostics.len();
                            let result =
                                self.trial_reflected_call(operator, public, &call, &mut arguments);
                            let diagnostics =
                                self.results.diagnostics.as_slice()[before..].to_vec();
                            self.take_back(mark, false);
                            match result {
                                Ok(request) => Some(request),
                                Err(()) => {
                                    if !diagnostics.is_empty() {
                                        trials.public_failures.push(diagnostics);
                                    }
                                    continue;
                                }
                            }
                        }
                        None => None,
                    };
                    trials.prepared.push(FunctionTrial {
                        reports,
                        candidate: (module, declaration, signature),
                        given: arguments,
                        request,
                    });
                }
                Some(Err(errors)) => trials.failed.push(errors),
                None => {}
            }
        }
        trials
    }

    /// Find candidates and their best arrangements with these possible
    /// argument forms. Rank them after gathering the applicable forms.
    fn admitted_as(
        &mut self,
        operator: OperatorRef,
        group: CandidateGroup<'_, 'a>,
        given: &[Given],
        wanted: &Wanted,
        (widening, forms, options): (bool, ArgumentForms, AdmissionOptions<'_>),
    ) -> Admissions<'a> {
        let mut admitted = self.admitted_result_form(
            operator,
            group,
            given,
            wanted,
            (widening, forms, options),
            None,
        );
        // GEN-5, GEN-6: a complete fallible place may also receive a candidate
        // that guarantees its success. Infer each reading independently: the
        // same generic implementation may give a whole result in one instance
        // and a plain value in another. FN-17 still requires an exact template.
        if wanted.callback.is_none()
            && let Some(result @ Type::Result { value, error }) = not_null(wanted.place)
            && **error == Type::Error
        {
            let payload = Wanted {
                place: Some(value),
                among: wanted.among.clone(),
                explicit_result: false,
                said: wanted.said,
                callback: None,
            };
            admitted.include(self.admitted_result_form(
                operator,
                group,
                given,
                &payload,
                (widening, forms, options),
                Some(result),
            ));
        }
        admitted
    }

    /// Try one requested output form. For a guaranteed success, check the
    /// public contract with the candidate's inferred input and result types.
    /// A requirement probe takes the requested result as written: no
    /// candidate's implicit result or nullable read admits it (GEN-16).
    fn admitted_result_form(
        &mut self,
        operator: OperatorRef,
        group: CandidateGroup<'_, 'a>,
        given: &[Given],
        wanted: &Wanted,
        (widening, forms, options): (bool, ArgumentForms, AdmissionOptions<'_>),
        success: Option<&Type>,
    ) -> Admissions<'a> {
        let program = self.env.program;
        let operator_declaration =
            &program.modules[operator.module].declarations[operator.declaration];
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Admissions::default();
        };
        let mut admitted = Admissions::default();
        let converting = forms != ArgumentForms::Whole;
        for &(module, declaration, signature) in group.candidates {
            let declared_in = &program.modules[module];
            let candidate = &declared_in.declarations[declaration];
            let Some(bound) = bound(
                signature,
                public,
                given,
                dependent_slot(declared_in, signature),
            ) else {
                continue;
            };
            // ERR-14 and ERR-15: a checked child's ordinary type is the
            // child's value. A candidate that declares a result slot can
            // take the failure whole. A bare generic does not infer that
            // slot just because the child can fail when read.
            let mut with_results = std::borrow::Cow::Borrowed(given);
            for (position, (argument, place)) in given.iter().zip(&bound).enumerate() {
                if !argument.reads_child() {
                    continue;
                }
                let Some(index) = place.parameter() else {
                    continue;
                };
                let expected = &signature.parameters[index].ty;
                if matches!(expected, Type::Result { error, .. } if **error == Type::Error)
                    && let Some(result) = checked_child_result(&argument.value)
                    && (names_parameter(expected) || self.admits(expected, &result.ty))
                {
                    with_results.to_mut()[position].value = result;
                }
            }
            let given = with_results.as_ref();
            // FN-17: a static argument takes a declared function slot.
            // Inference cannot turn an ordinary parameter into that slot.
            // A pack declared for a callback takes one for the callback's
            // own function parameter, as its call would (FN-8).
            let dependent = dependent_slot(declared_in, signature);
            if given.iter().zip(&bound).any(|(given, place)| {
                matches!(given.ty(), Type::Function(_))
                    && !matches!(place, Place::Parameter(index) if matches!(signature.parameters[*index].ty, Type::Function(_)))
                    && !matches!(place, Place::Pack(index, _) if Some(*index) == dependent)
            }) {
                continue;
            }
            let clause = candidate.requirement(self.env.program);
            // GEN-5 A6: the operator's `requires` is a condition of the
            // candidate too. A public parameter it reads is decided by the
            // candidate's parameter in that slot, so the generic parameters
            // that one names may need another form (#1834).
            let public_uses: Vec<Location> = operator_declaration
                .requirement(program)
                .iter()
                .flat_map(|condition| condition.generic_reads(program))
                .collect();
            let publicly_read: Vec<&Type> = public
                .parameters
                .iter()
                .zip(public.candidate_parameters(signature))
                .filter(|(parameter, _)| mentions(&parameter.ty, &public_uses))
                .filter_map(|(_, slot)| Some(&signature.parameters.get(slot?)?.ty))
                .collect();
            let publicly_decided: Vec<bool> = (signature.generics.iter())
                .map(|generic| publicly_read.iter().any(|ty| mentions(ty, &[generic.at])))
                .collect();
            let payload_parameters = if matches!(
                forms,
                ArgumentForms::ConstrainedPayload | ArgumentForms::Payload
            ) {
                // Only an occurrence elsewhere in the signature or a
                // condition can make an open binding need another form.
                // A parameter such as `keep: T` with neither keeps its
                // result whole when another parameter needs a payload.
                let uses: std::collections::HashSet<Location> = clause
                    .iter()
                    .flat_map(|condition| condition.generic_reads(program))
                    .collect();
                signature
                    .generics
                    .iter()
                    .zip(&publicly_decided)
                    .map(|(generic, &publicly)| {
                        uses.contains(&generic.at)
                            || publicly
                            || signature
                                .parameters
                                .iter()
                                .filter(|parameter| mentions(&parameter.ty, &[generic.at]))
                                .nth(1)
                                .is_some()
                    })
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            let condition = clause;
            // The parameters whose read a tie refused: a reading that keeps
            // one whole is tried too. GEN-5 A6, GEN-2: so is one that keeps
            // whole a parameter the operator's `requires` reads. What that
            // requirement makes of each form is told by the trial, with the
            // operator's generics as the call binds them, from its place,
            // each argument and any widening by a later one (#1834).
            let mut kept_whole = publicly_decided;
            // Whether `condition` does not hold with the generic parameter
            // declared at `at`, and written `name`, of type `ty`.
            let rejects = |condition: &SourceUse, (at, name): (Location, &str), ty: &Type| {
                let partial: Condition = Condition {
                    program,
                    value_of: &|_| None,
                    constant: &|_, _| None,
                    equal: &|_, _, _| None,
                    type_of: &|written| (written == name).then(|| ty.clone()),
                    declared: &|_| None,
                    annotation: &|node| {
                        let read = program.written_of(node.owner, node.used)?;
                        (whole(&read.ty) && !names_parameter(&read.ty)).then(|| read.ty.clone())
                    },
                    callable: &|_| None,
                    category: &|node, category| {
                        matches!(
                            program.binding_of(node.owner, node.used),
                            Some(Binding::Local { at: bound, .. }) if *bound == at && node.direct()
                        )
                        .then(|| super::requirements::category_holds(program, ty, category))
                        .flatten()
                    },
                    unvalued: &std::cell::Cell::new(None),
                };
                holds(condition, &partial) == Some(false)
            };
            let rejects_form = |generic: &GenericParameter, ty: &Type| {
                (condition.as_ref())
                    .is_some_and(|condition| rejects(condition, (generic.at, &generic.name), ty))
            };
            // Each queued alternative that reads a result chooses one more
            // result read; one that keeps a value whole chooses none, so a
            // `T?` kept whole costs no result read. Try lower bounds in
            // order, the queue kept in that order, and stop once they
            // exceed an admitted read count, or one is admitted with none:
            // no other reads fewer, nor as few otherwise (ERR-15). Each
            // entry says whether it keeps a `T?` whole that the first
            // reading reads.
            let mut trials = VecDeque::new();
            let mut initial = Some((0, Vec::new(), false));
            let mut best: Option<(Vec<usize>, Chosen)> = None;
            let mut possible_reads = None;
            // Each parameter kept whole doubles the readings to try, so
            // those that keep one are bounded as a tie's search is (GEN-5).
            let mut kept_trials = 0usize;
            while let Some((at_least, mut trial, kept)) =
                initial.take().or_else(|| trials.pop_front())
            {
                if best
                    .as_ref()
                    .is_some_and(|(reads, _)| reads.is_empty() || at_least > reads.len())
                {
                    break;
                }
                kept_trials += usize::from(kept);
                if kept_trials > super::nullable_ties::MOST_KEPT_WHOLE_TRIALS {
                    self.report_tie_search();
                    break;
                }
                let mut position = 0;
                let mut choose = |options: [Option<ResultBinding>; 3]| {
                    let binding = if let Some(&binding) = trial.get(position) {
                        binding
                    } else {
                        let mut available = options.into_iter().flatten();
                        let first = available.next().expect("at least one form is available");
                        for alternative in available {
                            let whole = alternative == ResultBinding::Whole;
                            let cost = at_least + usize::from(!whole);
                            if best.as_ref().is_some_and(|(reads, _)| cost > reads.len()) {
                                continue;
                            }
                            let mut next = trial.clone();
                            next.push(alternative);
                            // After every queued trial of no higher bound.
                            let at = (trials.iter())
                                .position(|(queued, ..)| *queued > cost)
                                .unwrap_or(trials.len());
                            trials.insert(at, (cost, next, kept || whole));
                        }
                        trial.push(first);
                        first
                    };
                    position += 1;
                    binding
                };
                // The candidate as this call takes it: its generic
                // parameters resolved (GEN-2).
                let widens = |decided: &Type, later: &Type| self.widens(decided, later);
                let implementation = ((candidate, signature), (operator_declaration, public));
                // What the call gives the operator, with what is known of the
                // candidate's own parameters.
                let asked = |found: &[Option<Argument>]| {
                    let own: Vec<_> = signature.generics.iter().map(|own| own.at).collect();
                    let map: Vec<_> = (own.iter().copied().zip(found))
                        .filter_map(|(at, found)| Some((at, found.as_ref()?)))
                        .collect();
                    let mut partly = signature.clone();
                    for parameter in &mut partly.parameters {
                        parameter.ty = placed(substitute_within(&parameter.ty, &map), &own);
                    }
                    let asked = (wanted.place, wanted.said);
                    self.public_arguments(operator, public, &partly, asked, given)
                };
                let defaults = |generic: &GenericParameter, found: &[Option<Argument>]| {
                    if let Some(default) = generic_default(self.env.program, candidate, generic)
                        && let Some(value) = self.law_call(
                            (module, declaration),
                            signature,
                            &default,
                            &|parameter| {
                                let position = bound
                                    .iter()
                                    .position(|place| place.parameter() == Some(parameter))?;
                                Some(&given[position].value)
                            },
                        )
                    {
                        let value = value.map_or(ConstantValue::Unknown, ConstantValue::Bool);
                        return Some((
                            Constant {
                                text: constant_text(&default),
                                value,
                            },
                            false,
                        ));
                    }
                    let own: Vec<_> = signature.generics.iter().map(|own| own.at).collect();
                    let read =
                        self.candidate_default_constant(implementation, generic, found, &|| {
                            asked(found)
                        })?;
                    let fails = read.fails(&own, found);
                    Some((read.constant, fails))
                };
                let Some((
                    mut taken,
                    generics,
                    mut type_packs,
                    defaulted,
                    nullable_result_fallback,
                )) = instance(
                    self,
                    signature,
                    (module, candidate),
                    (given, &bound),
                    wanted,
                    (
                        &widens,
                        &defaults,
                        converting.then_some((
                            self,
                            forms,
                            (&payload_parameters, &kept_whole),
                            &rejects_form,
                        )),
                    ),
                    &mut choose,
                )
                else {
                    continue;
                };
                let whole_generics = (forms == ArgumentForms::Payload
                    && !options.requirement_probe)
                    .then(|| {
                        instance(
                            self,
                            signature,
                            (module, candidate),
                            (given, &bound),
                            wanted,
                            (&widens, &defaults, None),
                            &mut |_| ResultBinding::Whole,
                        )
                    })
                    .flatten()
                    .map(|whole| whole.1);
                let mut callbacks = Vec::new();
                let mut inferred_inputs = None;
                let mut ambiguous_literal = None;
                if reflects(declared_in, signature) {
                    let slots: Vec<_> = bound.iter().map(|place| place.parameter()).collect();
                    let Ok(mut resolved) =
                        operator_packs(program, (module, signature), &generics, given, &slots)
                    else {
                        continue;
                    };
                    callbacks = std::mem::take(&mut resolved.callbacks);
                    inferred_inputs = resolved.inferred.take();
                    if self
                        .hold_reflected_packs(
                            signature,
                            given,
                            &slots,
                            (resolved.packs, resolved.reflectors),
                            &mut type_packs,
                            candidate.kind.role(),
                        )
                        .is_err()
                    {
                        continue;
                    }
                    type_packs.sort_by_key(|pack| pack.parameter);
                    let fitted = self.fit_pack_literals(
                        (module, declaration, candidate, signature),
                        &generics,
                        &mut type_packs,
                        (given, &bound),
                        widening,
                    );
                    if fitted.misfit {
                        continue;
                    }
                    ambiguous_literal = fitted.ambiguous;
                    let types = PackTypes::new(&signature.generics, &type_packs);
                    let map: Vec<_> = signature
                        .generics
                        .iter()
                        .map(|generic| generic.at)
                        .zip(&generics)
                        .collect();
                    let project = |ty: &Type| types.project(ty, &map).unwrap_or(Type::Unknown);
                    let resolved = taken.to_mut();
                    for (parameter, original) in
                        resolved.parameters.iter_mut().zip(&signature.parameters)
                    {
                        if original
                            .ty
                            .any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false)
                        {
                            parameter.ty = project(&original.ty);
                        }
                    }
                    if let Some(result) = &signature.result
                        && result
                            .any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false)
                    {
                        resolved.result = Some(project(result));
                    }
                }
                // Context may leave a pack entry open during inference, but
                // only a complete reading can admit the candidate.
                let incomplete_pack_argument = given.iter().zip(&bound).any(|(given, &place)| {
                    if !given.by_place {
                        return false;
                    }
                    if !matches!(place, Place::Pack(_, _)) {
                        return false;
                    }
                    parameter_type(signature, &type_packs, place).is_none_or(|ty| !whole(ty))
                });
                if incomplete_pack_argument {
                    continue;
                }
                // GEN-3, GEN-4: the operator owns its requirements, so
                // a typed call must satisfy the public one, its generic
                // defaults included. A candidate whose public
                // requirement demonstrably fails with this call's
                // resolved inputs is no candidate for it; one the
                // requirement cannot be told of stays admitted.
                let trial = CandidateTrial {
                    operator,
                    public,
                    candidate: (module, declaration),
                    declared: signature,
                    taken: &taken,
                    generics: &generics,
                    type_packs: &type_packs,
                    given,
                    bound: &bound,
                    place: wanted.place,
                    fit: (widening, converting),
                    success,
                };
                let ties_before = self.nullable_ties.count();
                let ties = if options.requirement_probe || whole_generics.is_some() {
                    let readable = whole_generics.as_deref();
                    let readable = readable.map(|whole| (whole, payload_parameters.as_slice()));
                    self.tie_frame(&trial, options.requirement_probe, readable)
                } else {
                    TieFrame::default()
                };
                let (public_holds, ties) = self.with_tie_frame(ties, |typer| {
                    let places = (&type_packs[..], &bound[..]);
                    typer.public_requirement_holds(
                        operator,
                        public,
                        (&taken, places),
                        wanted,
                        given,
                    )
                });
                if public_holds == Some(false) {
                    self.weigh_nested_ties(&trial, &ties, ties_before);
                    if ties.keep_refused_whole(&mut kept_whole) {
                        trials.clear();
                        initial = Some((0, Vec::new(), false));
                    }
                    // GEN-5i, GEN-5j: where only a quantifier failed, the
                    // candidate is still judged on A1 to A5, to settle
                    // what an integer literal is taken as. It is never
                    // selected.
                    let (refuses, _) = self.with_tie_frame(TieFrame::default(), |typer| {
                        let places = (&type_packs[..], &bound[..]);
                        typer.public_types_refuse(operator, public, (&taken, places), wanted, given)
                    });
                    if refuses {
                        continue;
                    }
                }
                if let Some(result) = success
                    && !candidate.kind.candidate().is_some_and(|(role, _)| {
                        super::candidate_contracts::guarantees_success(public, &taken, role, result)
                    })
                {
                    continue;
                }
                if !group.fits_reading(self.env.program, given, &bound, &taken, &type_packs) {
                    continue;
                }
                // FN-17: a function reference supplies a signature.
                // Contextual operand or result reads do not make it fit.
                if let Some(callback) = &wanted.callback
                    && (!callback.matches(&taken, (given, &bound), wanted.place)
                        || !callback.receiver_admits(
                            self,
                            (operator, public),
                            ((module, declaration, &taken), &generics, &type_packs),
                        ))
                {
                    continue;
                }
                // GEN-13: a generic value parameter has an ordinary
                // type, and the default it takes is of that type as
                // this call resolves it: the `2` of
                // `<T, const fallback: T = 2>` is no `str`. A default
                // that is not of the type as it is declared is reported
                // there, and a call that takes it is not judged
                // (ERR-9).
                let unfit = defaulted.iter().find_map(|&index| {
                    let default =
                        self.candidate_default(implementation, &signature.generics[index])?;
                    if crate::laws::default_parameter(signature, default.body(), default.used)
                        .is_some()
                    {
                        return None;
                    }
                    let (GenericKind::Value(resolved), GenericKind::Value(declared)) =
                        (&taken.generics[index].kind, &signature.generics[index].kind)
                    else {
                        return None;
                    };
                    // Read as a value of each type, as it would be read
                    // there (EXPR-5): `9007199254740993 + 0` of an
                    // `f64` is that `f64`.
                    let fits = |ty: &Type| {
                        self.typed_value(default.view(), Some(ty))
                            .and_then(|read| crate::constant::fit(read, Some(ty), program))
                            .is_ok()
                    };
                    (whole(resolved) && !fits(resolved)).then(|| !fits(declared))
                });
                match unfit {
                    Some(true) => {
                        // What the operator refuses is not left untold.
                        admitted.untold |= public_holds != Some(false);
                        continue;
                    }
                    Some(false) => continue,
                    None => {}
                }
                let (admits, ties) = self.with_tie_frame(ties, |typer| {
                    typer.admits_call(
                        (candidate, &taken),
                        (operator_declaration, public),
                        ((module, declaration), &generics, &type_packs),
                        (given, &bound, wanted),
                        (widening, converting, options),
                    )
                });
                admitted.fits |= !matches!(admits, Admits::Misfit | Admits::No);
                // GEN-7b: the operator's own condition is every candidate's.
                if (public_holds == Some(false) || matches!(admits, Admits::No | Admits::Guarded))
                    && let Some(refused) = options.refused
                {
                    refused.borrow_mut().insert((module, declaration));
                }
                if public_holds == Some(false) {
                    continue;
                }
                if !matches!(admits, Admits::Yes | Admits::Unknown(_)) {
                    let trial = CandidateTrial {
                        operator,
                        public,
                        candidate: (module, declaration),
                        declared: signature,
                        taken: &taken,
                        generics: &generics,
                        type_packs: &type_packs,
                        given,
                        bound: &bound,
                        place: wanted.place,
                        fit: (widening, converting),
                        success,
                    };
                    self.weigh_nested_ties(&trial, &ties, ties_before);
                    if ties.keep_refused_whole(&mut kept_whole) {
                        trials.clear();
                        initial = Some((0, Vec::new(), false));
                    }
                    continue;
                }
                let judged = self.judged_defaults(implementation, (&generics, &defaulted), &|| {
                    let asked = (wanted.place, wanted.said);
                    self.public_arguments(operator, public, &taken, asked, given)
                });
                let mut read = Vec::new();
                if judged.iter().any(defaults::JudgedDefault::in_doubt) {
                    let trial = CandidateTrial {
                        operator,
                        public,
                        candidate: (module, declaration),
                        declared: signature,
                        taken: &taken,
                        generics: &generics,
                        type_packs: &type_packs,
                        given,
                        bound: &bound,
                        place: wanted.place,
                        fit: (widening, converting),
                        success,
                    };
                    read = self.read_by_admission(&trial, wanted.said);
                }
                let default = defaults::TakenDefault::new(
                    judged,
                    (&operator_declaration.name, candidate.at),
                    &|name| {
                        let declared = signature.generics.iter().chain(&public.generics);
                        if admits == Admits::Yes
                            && defaults::fitted_type_reads(signature, &bound, wanted.place, name)
                        {
                            return defaults::Read::Yes;
                        }
                        declared
                            .filter(|generic| generic.name == name)
                            .flat_map(|generic| read.iter().filter(|(at, _)| *at == generic.at))
                            .map(|&(_, read)| read)
                            .max()
                            .unwrap_or(defaults::Read::No)
                    },
                );
                let reads: Vec<usize> = given
                    .iter()
                    .zip(&bound)
                    .enumerate()
                    .filter_map(|(position, (given, &place))| {
                        let ty = parameter_type(&taken, &type_packs, place)?;
                        (!given.by_place
                            && given.explicit.is_none()
                            && (given.reads_child()
                                || matches!(given.ty(), Type::Result { .. })
                                    && self.taken(ty, given.ty()).is_some()))
                        .then_some(position)
                    })
                    .collect();
                let valued_anonymous_parameters = given
                    .iter()
                    .zip(&bound)
                    .filter_map(|(given, &place)| {
                        let Place::Parameter(index) = place else {
                            return None;
                        };
                        if !given.by_function
                            || !matches!(given.ty(), Type::Function(function) if function.result.is_some())
                        {
                            return None;
                        }
                        let node = given.node.as_ref()?.ungrouped();
                        (node.lambda()
                            && matches!(node.term(),Term::Lambda{result:None,..}))
                        .then_some(index)
                    })
                    .collect();
                let chosen = Chosen {
                    module,
                    declaration,
                    declared: signature,
                    success: success.cloned(),
                    taken,
                    generics,
                    type_packs,
                    bound: bound.clone(),
                    callbacks,
                    inferred_inputs,
                    public_generics: None,
                    public_type_packs: Vec::new(),
                    callback_reports: Vec::new(),
                    dependent_callbacks: given
                        .iter()
                        .enumerate()
                        .filter(|(_, argument)| argument.dependent_callback.is_some())
                        .map(|(index, argument)| (index, argument.value.clone()))
                        .collect(),
                    result_reads: reads.len(),
                    sequence_warnings: Vec::new(),
                    valued_anonymous_parameters,
                    ambiguous_reads: false,
                    ambiguous_literal,
                    default,
                    nullable_result_fallback,
                    selecting: None,
                    unjudged: match admits {
                        Admits::Unknown(unjudged) => unjudged,
                        _ => None,
                    },
                };
                if matches!(admits, Admits::Unknown(_)) {
                    if possible_reads
                        .as_ref()
                        .is_none_or(|(fewest, _)| reads.len() < *fewest)
                    {
                        possible_reads = Some((reads.len(), chosen));
                    }
                    continue;
                }
                match &mut best {
                    Some((earlier, chosen)) if earlier.len() == reads.len() => {
                        chosen.ambiguous_reads |= *earlier != reads;
                    }
                    Some((earlier, _)) if earlier.len() < reads.len() => {}
                    _ => best = Some((reads, chosen)),
                }
            }
            if let Some((fewest, possible)) = possible_reads
                && best.as_ref().is_none_or(|(reads, _)| fewest <= reads.len())
            {
                admitted.possible.push((fewest, possible));
            }
            if let Some((reads, chosen)) = best {
                if let Some(known) = options.admitted {
                    known.borrow_mut().insert((module, declaration));
                }
                admitted.known.push((reads, chosen));
            }
        }
        admitted
    }

    /// GEN-3, GEN-4: the operator "owns ... requirements", and a typed
    /// call gives its public generic parameters the resolved argument
    /// types, so the call must satisfy the public requirement with those
    /// types. False when the requirement demonstrably fails with this
    /// candidate's resolved inputs; an omitted generic value parameter
    /// supplies the default the operator declares for it (GEN-2, GEN-6).
    /// True when the operator states no requirement, or when what the
    /// inputs resolve cannot settle it: admission only excludes what the
    /// requirement tells it to.
    fn public_requirement_holds(
        &mut self,
        operator: OperatorRef,
        public: &Signature,
        taken: (&Signature, PackPlaces<'_>),
        wanted: &Wanted,
        given: &[Given],
    ) -> Option<bool> {
        let declaration =
            &self.env.program.modules[operator.module].declarations[operator.declaration];
        if declaration.requirement(self.env.program).is_none() {
            return Some(true);
        }
        let asked = (wanted.place, wanted.said);
        let (arguments, packs) = self.public_bindings(operator, public, taken, asked, given);
        let mark = self.mark();
        // A trial's own reports are not the call's (GEN-6 witnesses try
        // the same way): only a requirement told false excludes.
        let told = self
            .requires_told_with_options(
                (operator.module, operator.declaration),
                (&arguments, &packs),
                &[],
                &[],
            )
            .and_then(|(_, holds, _)| holds);
        self.take_back(mark, false);
        told
    }

    /// GEN-5j: true when the public requirement, which does not hold,
    /// fails by a condition that counts with the types, so the candidate
    /// takes no integer literal as this reading has it. False when only a
    /// quantifier over a pack or a struct's fields failed.
    fn public_types_refuse(
        &mut self,
        operator: OperatorRef,
        public: &Signature,
        taken: (&Signature, PackPlaces<'_>),
        wanted: &Wanted,
        given: &[Given],
    ) -> bool {
        let program = self.env.program;
        let declaration = &program.modules[operator.module].declarations[operator.declaration];
        let Some(condition) = declaration.requirement(program) else {
            return false;
        };
        let asked = (wanted.place, wanted.said);
        let (arguments, packs) = self.public_bindings(operator, public, taken, asked, given);
        let mark = self.mark();
        let refuses = self.condition_refuses(
            (operator.module, operator.declaration),
            (&arguments, &packs),
            &condition,
        );
        self.take_back(mark, false);
        refuses
    }

    /// True when `part` of the `requires` of `callee` is false whatever
    /// its quantifiers come to, each being left untold (GEN-15).
    fn condition_refuses(
        &mut self,
        callee: (usize, usize),
        generics: (&[Argument], &[hir::TypePackArgument]),
        part: &SourceUse,
    ) -> bool {
        let part = part.condition_term();
        // A part with no quantifier is judged as it is written.
        if part.operations().all(|node| node.quantifier().is_none()) {
            return self.condition_part_holds(callee, generics, (&[], &[]), &part) == Some(false);
        }
        let both = match part.predicate() {
            Some(Predicate::And) => true,
            Some(Predicate::Or) => false,
            // A quantifier, or the negation of a part that has one.
            _ => return false,
        };
        let mut sides = [Operand::Left, Operand::Right]
            .into_iter()
            .filter_map(|slot| part.operand(slot));
        // A conjunction is refused by either side, a disjunction by both.
        if both {
            sides.any(|side| self.condition_refuses(callee, generics, &side))
        } else {
            sides.all(|side| self.condition_refuses(callee, generics, &side))
        }
    }

    /// [`Typer::public_arguments`], with the operator's type packs: each
    /// one a tuple captures, moved into its own sequence, and each one a
    /// variadic parameter takes. GEN-10: a pack is a sequence, so in
    /// `requires marked(Grade, tuple<A, Ts>)` the inferred `Ts` expands
    /// into the enclosing tuple; it is never one tuple-valued type.
    pub(super) fn public_bindings(
        &self,
        operator: OperatorRef,
        public: &Signature,
        (taken, places): (&Signature, PackPlaces<'_>),
        asked: (Option<&Type>, Option<&[Option<Argument>]>),
        given: &[Given],
    ) -> (Vec<Argument>, Vec<hir::TypePackArgument>) {
        let arguments = self.public_arguments(operator, public, taken, asked, given);
        let (arguments, mut packs) = self.public_packs(public, arguments);
        // A call of an operator that reflects a pack is judged with its
        // packs, and what they bind, before its candidates are read
        // ([`Typer::reflected_operator_call`]).
        if !reflects(&self.env.program.modules[operator.module], public) {
            add_value_packs(public, (taken, places), given, &mut packs);
        }
        (arguments, packs)
    }

    /// `arguments` for the operator's generic parameters, with each type
    /// pack a tuple captures moved into its own sequence (GEN-10).
    pub(super) fn public_packs(
        &self,
        public: &Signature,
        arguments: Vec<Argument>,
    ) -> (Vec<Argument>, Vec<hir::TypePackArgument>) {
        let mut found: Vec<Option<Argument>> = arguments.into_iter().map(Some).collect();
        let packs = super::inference::tuple_pack_bindings(
            &public.generics,
            &mut found,
            &self.env.signature.generics,
        );
        // Every slot was filled above; `flatten` only unwraps them.
        (found.into_iter().flatten().collect(), packs)
    }

    /// The operator's generic arguments at a call that takes a candidate
    /// as `taken` (GEN-2, GEN-4). One that nothing decides is unknown.
    pub(super) fn public_arguments(
        &self,
        operator: OperatorRef,
        public: &Signature,
        taken: &Signature,
        (expected, written): (Option<&Type>, Option<&[Option<Argument>]>),
        given: &[Given],
    ) -> Vec<Argument> {
        let declaration =
            &self.env.program.modules[operator.module].declarations[operator.declaration];
        // The public parameter each candidate parameter supplies, taken
        // with its resolved type: the typed argument decides its generic
        // (GEN-2).
        let supplied: Vec<Option<&Type>> = public
            .candidate_parameters(taken)
            .map(|slot| slot.map(|slot| &taken.parameters[slot].ty))
            .collect();
        // GEN-2: what the call writes, then its place, then its arguments.
        let mut found = written.map_or(vec![None; public.generics.len()], <[_]>::to_vec);
        from_place(public, expected, &mut found);
        self.infer_operator_inputs(public, &mut found, &supplied);
        // GEN-2, GEN-8: what the call writes of a public generic value
        // parameter decides it, before any inferred type and its default.
        for argument in given {
            let Some(index) = argument.key.generic_parameter(public) else {
                continue;
            };
            let GenericKind::Value(declared) = &public.generics[index].kind else {
                continue;
            };
            let expected = (!names_parameter(declared)).then_some(declared);
            let Some(node) = &argument.node else { continue };
            let value = self
                .given_constant(node, expected)
                .unwrap_or(ConstantValue::Unknown);
            found[index] = Some(Argument::Constant(Constant {
                text: constant_text(node),
                value,
            }));
        }
        // An omitted public value parameter takes its default, read at
        // the operator declaration (GEN-2, GEN-6).
        let own: Vec<Location> = public.generics.iter().map(|generic| generic.at).collect();
        for (index, generic) in public.generics.iter().enumerate() {
            if found[index].is_none()
                && let Some(constant) = self.default_constant(declaration, generic)
                && let Some(argument) =
                    defaulted_argument(self.env.program, constant, index, &own, &found)
            {
                found[index] = Some(argument);
            }
        }
        public
            .generics
            .iter()
            .zip(found)
            .map(|(generic, value)| {
                value.unwrap_or_else(|| match generic.kind {
                    GenericKind::Value(_) => Argument::Constant(unsaid()),
                    _ => Argument::Type(Type::Unknown),
                })
            })
            .collect()
    }

    /// EXPR-9, GEN-17: a literal captured by a type pack is read as the
    /// one type the candidate's `requires` admits for its member that it
    /// is a value of. Until then the pack holds the literal's own reading,
    /// a list. So `map(add_bonus, items, ["bonus": 5])`, for a parameter
    /// `catalog: dict<str, i64>`, gives the literal whole as that
    /// dictionary (MAP-2), where `As[arg] in {Ps[arg], dict<K, Ps[arg]>}`.
    /// A type admitted is one in every conjoined set that holds of the
    /// member's key (GEN-10, GEN-15).
    ///
    /// The literals are read together, by a search over their readings:
    /// a set may name another member, `dict<str, As[anchor]>`, whose
    /// literal must be read first, so a literal is read once nothing its
    /// sets name is still unread, whatever the order of the arguments.
    /// A partial reading with which the `requires` already fails is not
    /// followed (GEN-3). The search stops at the second complete reading
    /// that holds: nothing here ranks one candidate's readings (GEN-3 only
    /// proposes how), so a literal they differ at and its two types are
    /// returned, and the call is ambiguous. A literal whose sets stay
    /// unknown keeps its own reading. Each reading judged spends the
    /// construct's allowance; where that is spent it is reported (local
    /// `reading.limit`) and the literals keep their own readings.
    fn fit_pack_literals(
        &mut self,
        (module, declaration, candidate, signature): (usize, usize, &Declaration, &Signature),
        generics: &[Argument],
        type_packs: &mut [hir::TypePackArgument],
        (given, bound): (&[Given], &[Place]),
        widening: bool,
    ) -> PackLiteralFit {
        let literal = |argument: &Given| {
            argument.explicit.is_none()
                && (argument.by_place || argument.node.as_ref().is_some_and(is_integer_written))
        };
        if !given.iter().any(literal) {
            return PackLiteralFit::default();
        }
        let sets = super::requirements::each_member_sets(self.env.program, module, candidate);
        if sets.is_empty() {
            return PackLiteralFit::default();
        }
        let mut literals = Vec::new();
        for (position, (argument, &place)) in given.iter().zip(bound).enumerate() {
            let Place::Pack(index, entry) = place else {
                continue;
            };
            if !literal(argument) {
                continue;
            }
            let Some(generic) = type_pack(&signature.parameters[index], &signature.generics) else {
                continue;
            };
            let reflected = self.env.program.modules[module]
                .dependent_packs
                .get(&signature.parameters[index].at)
                .and_then(|dependent| {
                    let callback = signature
                        .parameters
                        .iter()
                        .find(|parameter| parameter.at == dependent.function)?;
                    let Type::Function(template) = &callback.ty else {
                        return None;
                    };
                    let reflected = template.named_pack.as_ref()?;
                    signature
                        .generics
                        .iter()
                        .position(|generic| generic.at == reflected.at)
                });
            if let Some(slot) = type_packs
                .iter()
                .position(|pack| pack.parameter == generic)
                .filter(|&pack| entry < type_packs[pack].types.len())
            {
                literals.push(PackLiteral {
                    slot,
                    entry,
                    generic,
                    reflected,
                    position,
                });
            }
        }
        if literals.is_empty() {
            return PackLiteralFit::default();
        }
        let map: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(generics)
            .collect();
        let own: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect();
        let own_readings: Vec<_> = literals
            .iter()
            .map(|literal| type_packs[literal.slot].types[literal.entry].clone())
            .collect();
        let search = PackLiteralSearch {
            module,
            declaration,
            signature,
            generics,
            sets: &sets,
            map: &map,
            own: &own,
            literals: &literals,
            given,
            own_readings: &own_readings,
            widening,
        };
        // An unread literal has no type: a set that names it is unknown.
        for literal in &literals {
            type_packs[literal.slot].types[literal.entry] = Type::Unknown;
        }
        let mut found = Found::default();
        let mut unread: Vec<usize> = (0..literals.len()).collect();
        let mut reading = own_readings.clone();
        self.search_pack_literals(
            &search,
            type_packs,
            (&mut unread, &mut reading),
            false,
            &mut found,
        );
        let chosen = match found.readings.first() {
            Some(first) if !found.spent => first,
            _ => &own_readings,
        };
        for (literal, ty) in literals.iter().zip(chosen) {
            type_packs[literal.slot].types[literal.entry] = ty.clone();
        }
        let ambiguous = match found.readings.as_slice() {
            [first, second] => (0..literals.len())
                .find(|&index| first[index] != second[index])
                .map(|index| {
                    let given = &given[literals[index].position];
                    AmbiguousLiteral {
                        at: given.value.at,
                        // EXPR-1: typing strips the groups, so the typed
                        // literal is the ungrouped occurrence.
                        source: given
                            .node
                            .as_ref()
                            .map(|node| node.view().ungrouped().site()),
                        types: vec![first[index].clone(), second[index].clone()],
                    }
                }),
            _ => None,
        };
        PackLiteralFit {
            ambiguous,
            misfit: !found.spent && found.readings.is_empty() && !found.condition_failed,
        }
    }

    /// One step of [`Typer::fit_pack_literals`]. A literal no set
    /// constrains keeps its own reading. Otherwise the first literal whose
    /// types are all known is read each way it may be. Where every unread
    /// literal waits on another, each is tried in turn with the types it
    /// already has: a cycle of members that only name one another has no
    /// finite reading, so some member of it takes a known type. `branched`
    /// is whether a choice has been made: only then is the `requires`
    /// judged here.
    fn search_pack_literals(
        &mut self,
        search: &PackLiteralSearch<'_>,
        type_packs: &mut [hir::TypePackArgument],
        (unread, reading): (&mut Vec<usize>, &mut Vec<Type>),
        branched: bool,
        found: &mut Found,
    ) {
        if found.readings.len() > 1 || found.spent {
            return;
        }
        // Members read in another order can reach a partial reading the
        // search has already followed: it is not followed again.
        let partial: Vec<_> = reading
            .iter()
            .enumerate()
            .map(|(index, ty)| (!unread.contains(&index)).then_some(ty))
            .collect();
        if !found.visited.insert(format!("{partial:?}")) {
            return;
        }
        if unread.is_empty() {
            if (!branched || self.reading_holds(search, type_packs, found))
                && !found.readings.contains(reading)
            {
                found.readings.push(reading.clone());
            }
            return;
        }
        let mut free = Vec::new();
        let mut known = None;
        let mut waiting = Vec::new();
        for &index in unread.iter() {
            match self.pack_literal_types(search, type_packs, (index, unread), found) {
                LiteralTypes::Free => free.push(index),
                LiteralTypes::Known(types) if types.is_empty() => return,
                LiteralTypes::Known(types) => {
                    known.get_or_insert((index, types));
                }
                LiteralTypes::Waiting(types) => waiting.push((index, types)),
            }
        }
        if !free.is_empty() {
            unread.retain(|index| !free.contains(index));
            for &index in &free {
                let literal = &search.literals[index];
                let own = &search.own_readings[index];
                type_packs[literal.slot].types[literal.entry] = own.clone();
                reading[index] = own.clone();
            }
            self.search_pack_literals(search, type_packs, (unread, reading), branched, found);
            for &index in &free {
                let literal = &search.literals[index];
                type_packs[literal.slot].types[literal.entry] = Type::Unknown;
            }
            unread.extend(free);
            unread.sort_unstable();
            return;
        }
        let (choices, branching) = match known {
            Some((index, types)) => {
                let branching = types.len() > 1;
                (vec![(index, types)], branching)
            }
            None => (waiting, true),
        };
        for (index, types) in choices {
            let literal = &search.literals[index];
            let at = unread.iter().position(|&other| other == index);
            if let Some(at) = at {
                unread.remove(at);
            }
            for ty in types {
                type_packs[literal.slot].types[literal.entry] = ty.clone();
                reading[index] = ty;
                if branching && !self.reading_holds(search, type_packs, found) {
                    continue;
                }
                self.search_pack_literals(
                    search,
                    type_packs,
                    (unread, reading),
                    branched || branching,
                    found,
                );
                if found.readings.len() > 1 || found.spent {
                    break;
                }
            }
            type_packs[literal.slot].types[literal.entry] = Type::Unknown;
            if let Some(at) = at {
                unread.insert(at, index);
            }
            if found.readings.len() > 1 || found.spent {
                break;
            }
        }
    }

    /// Whether the candidate's `requires` may hold with the literals read
    /// so far, those unread being unknown (GEN-3). Each judgement spends
    /// the construct's allowance.
    fn reading_holds(
        &mut self,
        search: &PackLiteralSearch<'_>,
        type_packs: &[hir::TypePackArgument],
        found: &mut Found,
    ) -> bool {
        if !self.may_reread() {
            found.spent = true;
            return false;
        }
        let holds = self
            .requires_told_with_laws(
                (search.module, search.declaration),
                search.generics,
                type_packs,
                None,
                &[],
            )
            .and_then(|(_, held, _)| held)
            != Some(false);
        if !holds {
            found.condition_failed = true;
        }
        holds
    }

    /// The types the sets admit for one literal's member that it is a
    /// value of (GEN-10, GEN-15, GEN-17). Each unread literal's entry is
    /// marked while the sets are read, so that a type naming one is told
    /// from a type not yet known. Whether the literal is a value of a type
    /// does not depend on its siblings: each is asked once per literal.
    fn pack_literal_types(
        &mut self,
        search: &PackLiteralSearch<'_>,
        type_packs: &mut [hir::TypePackArgument],
        (index, unread): (usize, &[usize]),
        found: &mut Found,
    ) -> LiteralTypes {
        let markers: Vec<_> = unread
            .iter()
            .map(|&other| search.given[search.literals[other].position].value.at)
            .collect();
        for (&other, &at) in unread.iter().zip(&markers) {
            let literal = &search.literals[other];
            type_packs[literal.slot].types[literal.entry] = Type::Parameter {
                name: String::new(),
                at,
            };
        }
        let own = search.given[search.literals[index].position].value.at;
        let stated = stated_member_types(search, type_packs, index, own, &markers);
        for &other in unread {
            let literal = &search.literals[other];
            type_packs[literal.slot].types[literal.entry] = Type::Unknown;
        }
        let Some(stated) = stated else {
            return LiteralTypes::Free;
        };
        if stated.is_empty() {
            return LiteralTypes::Free;
        }
        // GEN-15: each conjoined set holds, so the member is in all. A type
        // any set knows is a choice where every other set holds it or still
        // waits on another member, which may yet hold it.
        let argument = &search.given[search.literals[index].position];
        let mut tried: Vec<&Type> = Vec::new();
        let mut fitting: Vec<Type> = Vec::new();
        for choice in stated.iter().flat_map(|(set, _)| set) {
            if tried.contains(&choice)
                || !argument
                    .node
                    .as_ref()
                    .is_some_and(|node| form_admits(node, choice))
                || !stated
                    .iter()
                    .all(|(set, waits)| *waits || set.contains(choice))
            {
                continue;
            }
            tried.push(choice);
            let fits = match found.fits.get(&(index, format!("{choice:?}"))) {
                Some(&fits) => fits,
                None => {
                    let fits = self.fits_argument_place(argument, choice, search.widening);
                    found.fits.insert((index, format!("{choice:?}")), fits);
                    fits
                }
            };
            if fits {
                fitting.push(choice.clone());
            }
        }
        let literal = &search.literals[index];
        let key = &type_packs[literal.slot].keys[literal.entry];
        let direct = literal
            .reflected
            .and_then(|generic| type_packs.iter().find(|pack| pack.parameter == generic))
            .and_then(|pack| {
                let entry = pack.keys.iter().position(|candidate| candidate == key)?;
                Some(&pack.types[entry])
            })
            .filter(|ty| fitting.contains(ty));
        if let Some(node) = &argument.node
            && node.empty_collection()
        {
            // MAP-2, EXPR-9: an empty collection takes its parameter's type
            // in the callback its pack is for, not a same-named parameter of
            // another callback. With no direct reading, an empty sequence
            // loses only its dictionary readings, not list or set readings.
            if let Some(parameter) = direct {
                fitting.retain(|ty| *ty == *parameter);
            } else if node.ungrouped().sequence() {
                fitting.retain(|ty| !matches!(not_null(Some(ty)), Some(Type::Dict { .. })));
            }
        }
        if stated.iter().any(|(_, waits)| *waits) {
            LiteralTypes::Waiting(fitting)
        } else {
            LiteralTypes::Known(fitting)
        }
    }

    /// ERR-15 ranks result reads before GEN-5's specificity and phase rules.
    fn rank_admitted(
        &mut self,
        operator: OperatorRef,
        given: &[Given],
        widening: bool,
        mut admitted: Admissions<'a>,
        template_role: Option<Role>,
    ) -> (Vec<Chosen<'a>>, bool) {
        let program = self.env.program;
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return (Vec::new(), false);
        };
        let generic_operand = !admitted.possible.is_empty()
            && given.iter().any(|given| {
                self.env
                    .signature
                    .generics
                    .iter()
                    .any(|generic| mentions(given.ty(), &[generic.at]))
            });
        let known = admitted.known.iter().map(|(_, chosen)| chosen);
        for chosen in known.chain(admitted.possible.iter().map(|(_, chosen)| chosen)) {
            self.leave_default(chosen, false);
        }
        if let Some(rejects) = admitted.required_failure(generic_operand) {
            return (vec![rejects], false);
        }
        let exact =
            |left: &Chosen<'_>, right: &Chosen<'_>| self.exact_match(left, right, given, widening);
        let structurally_outranks = |left: &Chosen<'_>, right: &Chosen<'_>| {
            selection::outranks(
                (left.declared, &left.type_packs),
                (right.declared, &right.type_packs),
                public,
            )
        };
        let (mut selected, pending) = selection::rank(
            admitted.known,
            admitted.possible,
            generic_operand,
            exact,
            structurally_outranks,
        );
        let untold = admitted.untold || !pending.is_empty();
        let unjudged = pending.iter().find_map(|chosen| chosen.unjudged);
        if widening && selected.len() > 1 {
            Self::prefer_widened(&mut selected, given);
        }
        // GEN-5: of candidates with the same parameter types, prefer
        // the one the operands can call directly (FN-4, FN-6).
        if (self.modes.graph() || self.modes.value_code()) && selected.len() > 1 {
            let preferred = template_role.unwrap_or_else(|| {
                preferred_call_role(
                    self.modes.graph(),
                    given.iter().map(|given| self.category(&given.value)),
                )
            });
            let role = |chosen: &Chosen| {
                program.modules[chosen.module].declarations[chosen.declaration]
                    .kind
                    .candidate()
                    .map(|(role, _)| role)
            };
            let outranked: Vec<bool> = selected
                .iter()
                .map(|chosen| {
                    role(chosen) != Some(preferred)
                        && selected.iter().any(|other| {
                            role(other) == Some(preferred)
                                && exact(other, chosen) == Specific::Same
                                && same_parameter_types(
                                    public,
                                    (other, role(other)),
                                    (chosen, role(chosen)),
                                )
                        })
                })
                .collect();
            let mut position = 0;
            selected.retain(|_| {
                position += 1;
                !outranked[position - 1]
            });
        }
        if let Some(unjudged) = unjudged {
            self.solver.note_unjudged(unjudged);
        }
        if let [chosen] = &selected[..] {
            self.leave_default(chosen, true);
        }
        (selected, untold)
    }

    /// GEN-5: the exact match wins where it takes an argument as it is
    /// and the other candidate widens it. Opposite preferences across
    /// arguments leave the candidates incomparable.
    fn exact_match(
        &self,
        left: &Chosen,
        right: &Chosen,
        given: &[Given],
        widening: bool,
    ) -> Specific {
        given.iter().zip(&left.bound).zip(&right.bound).fold(
            Specific::Same,
            |order, ((argument, &left_place), &right_place)| {
                let left_type = parameter_type(&left.taken, &left.type_packs, left_place);
                let right_type = parameter_type(&right.taken, &right.type_packs, right_place);
                let preference = if argument.by_function {
                    let left = (left, left_place, left_type);
                    let right = (right, right_place, right_type);
                    callback_match(left, right, given)
                } else if let (Some(left), Some(right)) = (left_type, right_type) {
                    // TYPE-14: a parameter's `?` that marks omission is
                    // no part of what it takes.
                    let (left, right) = (left.omission_removed(), right.omission_removed());
                    // FN-3: a candidate that takes an ordinary value as it
                    // is outranks one that has it wired into an atomic; two
                    // that wire it rank by what their atomics hold.
                    let wired = |expected| self.wired_atomic(expected, &argument.value);
                    let widens = |expected| self.argument_widening(argument, expected, widening);
                    let lifted = |exact, parent| self.lifted_over_parent(argument, exact, parent);
                    match (wired(left), wired(right)) {
                        (None, Some(_)) => Specific::More,
                        (Some(_), None) => Specific::Less,
                        (held_left, held_right) => match (
                            widens(held_left.as_ref().unwrap_or(left)),
                            widens(held_right.as_ref().unwrap_or(right)),
                        ) {
                            (Some(false), Some(true)) => Specific::More,
                            (Some(true), Some(false)) => Specific::Less,
                            _ if lifted(left, right) => Specific::More,
                            _ if lifted(right, left) => Specific::Less,
                            _ => Specific::Same,
                        },
                    }
                } else {
                    Specific::Same
                };
                order.and(preference)
            },
        )
    }

    /// True where `exact` takes an `atomic<S>` as its S, lifted, and
    /// `parent` takes it as an atomic of a struct S inherits from. The
    /// first is no widening and the second is one (GEN-5d, GEN-5l). A `?`
    /// on the argument or a parameter is a mark of omission and not part
    /// of the comparison (TYPE-14).
    fn lifted_over_parent(&self, argument: &Given, exact: &Type, parent: &Type) -> bool {
        let unmarked = |ty| not_null(Some(ty)).unwrap_or(ty);
        matches!((unmarked(argument.ty()), unmarked(parent)), (Type::Atomic(held), Type::Atomic(parent))
            if agree(held, unmarked(exact)) && self.widens(held, parent))
    }

    /// GEN-5 distinguishes exact types from nullable, parent, and `any`
    /// widenings. Nullable widening includes `delta<V>` to `delta<V?>`
    /// (TYPE-16). Literal precision is settled before admission. A `?`
    /// that marks omission, on the argument or the parameter, is no part
    /// of either type (TYPE-14), so what is under it is compared.
    pub(super) fn argument_widening(
        &self,
        argument: &Given,
        expected: &Type,
        widening: bool,
    ) -> Option<bool> {
        let expected = expected.omission_removed();
        if !whole(expected) {
            return None;
        }
        let nullable_delta = match expected {
            Type::Delta(of) => match of.as_ref() {
                Type::Nullable(_) => true,
                Type::Atomic(inner) => matches!(inner.as_ref(), Type::Nullable(_)),
                _ => false,
            },
            _ => false,
        };
        if argument.by_place {
            // GEN-5l (R5): admission has already checked the entries in
            // each candidate's reading (EXPR-8, EXPR-9). Only the outer
            // value can widen here. Both list extents are exact until R6.
            return matches!(
                argument.value.kind,
                ExprKind::Tuple(_) | ExprKind::Sequence(_) | ExprKind::Pairs(_)
            )
            .then_some(
                matches!(expected, Type::Nullable(_) | Type::Scalar(Scalar::Any)) || nullable_delta,
            );
        }
        let floated = Type::Scalar(Scalar::F64);
        let actual = if widening
            && argument.explicit.is_none()
            && accepts_float(expected)
            && is_integer_literal(&argument.value)
        {
            &floated
        } else {
            argument.ty().omission_removed()
        };
        if !whole(actual) {
            return None;
        }
        // GEN-5, TYPE-10: a fixed-size list at an unsized `list<T>` is an
        // exact match, not a widening; specificity then ranks `list<T, N>`
        // over `list<T>` (GEN-12).
        if agree(actual, expected) || fixed_list_for_unsized(expected, actual) {
            return Some(false);
        }
        (matches!(expected, Type::Scalar(Scalar::Any))
            || (matches!(expected, Type::Nullable(_)) || nullable_delta)
                && self.admits(expected, actual)
            || fixed_list_for_parameter(expected, actual)
            || self.widens(actual, expected))
        .then_some(true)
    }

    /// GEN-5: "Among candidates that tie and differ only in which
    /// integer literals they take as an `f64`, the one that takes every
    /// one of them as an `f64` is selected." So `1 + 2` where an `f64`
    /// is expected is the candidate for two `f64`, and not a tie with
    /// those that widen one literal.
    ///
    /// `selected` is the tied candidates, and is left as it is where
    /// they differ in anything else, or no one of them widens every
    /// literal.
    fn prefer_widened(selected: &mut Vec<Chosen<'a>>, given: &[Given]) {
        // The type each candidate has for each argument, in the order
        // the arguments are given; `None` for one given to a generic
        // value parameter.
        let taken: Vec<Vec<_>> = selected
            .iter()
            .map(|chosen| {
                chosen
                    .bound
                    .iter()
                    .map(|&place| parameter_type(&chosen.taken, &chosen.type_packs, place).cloned())
                    .collect()
            })
            .collect();
        let literal: Vec<bool> = given
            .iter()
            .map(|given| {
                !given.by_place && given.explicit.is_none() && is_integer_literal(&given.value)
            })
            .collect();
        // They differ only in what they take the literals as: every
        // other argument is given to one type, and they give one
        // result.
        let first = &selected[0];
        let alike = selected.iter().zip(&taken).all(|(chosen, places)| {
            chosen.taken.result == first.taken.result
                && places
                    .iter()
                    .zip(&taken[0])
                    .zip(&literal)
                    .all(|((place, other), literal)| *literal || place == other)
        });
        if !alike || !literal.contains(&true) {
            return;
        }
        // The candidates that take every literal as an `f64`.
        let widest: Vec<usize> = taken
            .iter()
            .enumerate()
            .filter(|(_, places)| {
                places
                    .iter()
                    .zip(&literal)
                    .filter(|(_, literal)| **literal)
                    .all(|(place, _)| place.as_ref().is_some_and(accepts_float))
            })
            .map(|(position, _)| position)
            .collect();
        if let [only] = widest[..] {
            let chosen = selected.swap_remove(only);
            selected.clear();
            selected.push(chosen);
        }
    }

    /// The call of the candidate `chosen` of `operator` with the
    /// arguments `given`, written as `form` says. Each argument is of
    /// the type the candidate's parameter has: the candidate was
    /// admitted, so each is given to one of its parameters.
    pub(super) fn called(
        &mut self,
        operator: OperatorRef,
        chosen: Chosen,
        given: Vec<Given>,
        operator_generics: Vec<Argument>,
        (form, at): (Form, Location),
    ) -> (ExprKind, Type) {
        let Chosen {
            module,
            declaration,
            taken,
            generics,
            type_packs,
            bound,
            callbacks,
            dependent_callbacks,
            callback_reports,
            public_generics,
            public_type_packs,
            mut selecting,
            sequence_warnings,
            success,
            ..
        } = chosen;
        if let Some(reports) = self.results.reports() {
            reports.replay(&callback_reports);
        }
        let operator_generics = public_generics.unwrap_or(operator_generics);
        let signature: &Signature = &taken;
        for warning in sequence_warnings {
            self.results.diagnostics.defer_warning(warning);
        }
        let program = self.env.program;
        let reported = self.results.diagnostics.len();
        // GEN-5: in a test's or an application's value code "a temporal
        // candidate it selects rejects" (TST-3, UNIT-14), the code
        // proposed as `call.role`.
        if self.modes.value_code()
            && !self.modes.graph()
            && matches!(
                program.modules[module].declarations[declaration]
                    .kind
                    .candidate(),
                Some((Role::Temporal, _))
            )
        {
            let name = &program.modules[operator.module].declarations[operator.declaration].name;
            self.results.diagnostics.emit(
                error(
                    Category::FunctionKind,
                    codes::CALL_ROLE,
                    at,
                    format!(
                        "the candidate of `{name}` this selects is temporal, and value code calls \
                         value functions"
                    ),
                    "GEN-5",
                )
                .with_related(
                    program.modules[module].declarations[declaration].at,
                    "this candidate",
                )
                .with_note(
                    "a test outside an `eval` or a `run`, and an application's statements, are \
                     value code (TST-3, UNIT-14)",
                ),
            );
            let arguments = given
                .into_iter()
                .map(|given| hir::Argument {
                    parameter: None,
                    pack: None,
                    value: given.value,
                })
                .collect();
            let kind = ExprKind::Call {
                callee: Callee::Unread,
                arguments,
                form,
                text: None,
                braced: Vec::new(),
                lifted: false,
            };
            return (kind, Type::Unknown);
        }
        if selecting.is_none() && !type_packs.is_empty() {
            let unit = &program.modules[module];
            let pack_types = PackTypes::new(&signature.generics, &type_packs);
            let map: Vec<_> = signature
                .generics
                .iter()
                .map(|generic| generic.at)
                .zip(&generics)
                .collect();
            if let Some(missing) =
                pack_types.written_member_fault(self.env.program, unit, declaration, &map)
            {
                self.pack_member_fault(at, &missing);
                return (self.unselected(given, form), Type::Unknown);
            }
        }
        // FN-15: a `var` parameter "is always given: it has no default,
        // and is not left out where its type is written `T?`". The mark
        // takes no part in selecting the candidate, which admits a call
        // that leaves a `T?` out (UNIT-8): it is asked for here, of the
        // candidate the call resolved to.
        for (index, parameter) in signature.parameters.iter().enumerate() {
            if parameter.var && !bound.contains(&Place::Parameter(index)) {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::ARGUMENT_MISSING,
                    at,
                    format!(
                        "`{}` is given no `{}`, a `var` parameter, which is always given a place",
                        program.modules[module].declarations[declaration].name, parameter.name
                    ),
                    "FN-15",
                ));
            }
        }
        let mut operator_generics = operator_generics;
        // The GEN-7 portion is held: generic-body calls keep their original
        // metadata even when this pass is reading a concrete instance.
        let public = (self.env.signature.generics.is_empty() && !operator_generics.is_empty())
            .then(|| {
                program.modules[operator.module]
                    .details
                    .get(operator.declaration)
            })
            .flatten()
            .and_then(|detail| match detail {
                Detail::Callable(public) => Some(public),
                _ => None,
            });
        let value_candidate = program.modules[module].declarations[declaration]
            .kind
            .role()
            == Some(Role::Value);
        let mut fitted_inputs = vec![None; public.map_or(0, |public| public.parameters.len())];
        let mut braced = Vec::new();
        // GEN-7: when an instance has to select again, keep the input
        // expressions before the provisional candidate fits them. In
        // particular, an implicit result read here must not decide the
        // types used for the next selection (GEN-5, ERR-15).
        let mut checked = super::call_checks::CheckedArguments::new(program, module, declaration);
        let arguments = given
            .into_iter()
            .enumerate()
            .filter_map(|(position, given)| {
                let Some(&bound) = bound.get(position) else {
                    checked.push(given.node.as_ref());
                    return Some(hir::Argument {
                        parameter: None,
                        pack: None,
                        value: given.value,
                    });
                };
                // Options that select are kept among the generic arguments.
                let index = bound.parameter()?;
                let parameter = &signature.parameters[index];
                let place = format!("the parameter `{}`", parameter.name);
                let from_braces = given.key.braced();
                let pack = match bound {
                    Place::Pack(_, position) => type_pack(parameter, &signature.generics)
                        .and_then(|generic| {
                            type_packs.iter().find(|pack| pack.parameter == generic)
                        })
                        .and_then(|pack| pack.keys.get(position))
                        .cloned()
                        .or_else(|| {
                            Some(match given.key.name() {
                                None => hir::PackKey::Position(position),
                                Some(name) => hir::PackKey::Name(name.to_string()),
                            })
                        }),
                    _ => None,
                };
                let ty = parameter_type(signature, &type_packs, bound).unwrap_or(&Type::Unknown);
                // FN-17: the trial read was taken back. The selected
                // static argument now takes the candidate's template.
                let mut input = if let Some((_, value)) = dependent_callbacks
                    .iter()
                    .find(|(index, _)| *index == position)
                {
                    // GEN-5, OPS-2: the callback was read on trial, to
                    // rank, with no part check; the selected one's is
                    // checked here, where it is kept.
                    self.check_selected_callback(value);
                    value.clone()
                } else if given.by_function
                    && let Type::Function(template) = ty
                    && (given.retried || !keeps_function_read(&given.value, template))
                {
                    self.operator_function_argument(
                        given.source(),
                        template,
                        &CallbackInputs::default(),
                    )
                } else if given.retried && !matches!(given.value.kind, ExprKind::StaticCallable(_))
                {
                    self.read_source(given.source(), Some(ty))
                } else {
                    given.value
                };
                if let Some((_, pack)) = callbacks.iter().find(|(index, _)| *index == position) {
                    specialize_named_pack(&mut input, Some(pack.clone()));
                }
                if let Some(selecting) = &mut selecting {
                    selecting.arguments[position].value = input.clone();
                    if given.by_function {
                        selecting.arguments[position].retried = false;
                    }
                }
                let value = if matches!(input.kind, ExprKind::StaticCallable(_)) {
                    input
                } else if (value_candidate
                    || parameter.constant && self.category(&input) == hir::ValueCategory::Value)
                    && fixed_list_for_parameter(ty, &input.ty)
                {
                    // TYPE-10: a value candidate, or a temporal candidate's
                    // `const` parameter given a construction-time value, keeps
                    // the argument's fixed-list type; lowering takes its entries.
                    input
                } else if value_candidate
                    && (self.lifted_window(ty, true, &input, Takes::Parameters)
                        || self.lifted_atomic(ty, true, &input, Takes::Parameters))
                {
                    // TYPE-11, FN-12: a value candidate is lifted over the
                    // window; the argument stays the window's connection,
                    // read whole as the `list<V>` it holds once all_valid.
                    // TYPE-9: so is one over an atomic, given its complete
                    // ordinary payload (`lifted_atomic`).
                    input
                } else if !value_candidate {
                    // TYPE-12: a temporal candidate's `signal` place takes
                    // any connection (`candidate_argument_admits`).
                    self.fit_input(input, ty, &place)
                } else {
                    self.fit(input, ty, &place)
                };
                if let Some(index) = public.and_then(|public| given.key.public_parameter(public)) {
                    fitted_inputs[index] = Some(value.ty.clone());
                }
                checked.push(given.node.as_ref());
                if from_braces {
                    braced.push(value.at);
                }
                Some(hir::Argument {
                    parameter: Some(index),
                    pack,
                    value,
                })
            })
            .collect();
        // GEN-2, GEN-6, UNIT-8: inherited configuration defaults
        // receive the fitted argument's type, not the parameter's.
        // Fitting a literal to f64? gives f64; it does not make it nullable.
        if let Some(public) = public {
            let mut found: Vec<_> = operator_generics
                .iter()
                .map(|argument| match argument {
                    Argument::Type(Type::Unknown) => None,
                    argument => Some(argument.clone()),
                })
                .collect();
            let supplied: Vec<_> = fitted_inputs.iter().map(Option::as_ref).collect();
            self.infer_operator_inputs(public, &mut found, &supplied);
            for (argument, resolved) in operator_generics.iter_mut().zip(found) {
                if let Some(resolved) = resolved {
                    *argument = resolved;
                }
            }
        }
        let requirements = self.answers_at(
            module,
            declaration,
            &generics,
            &[],
            self.results.reports().map(|_| at),
        );
        // OPS-2: core's structural `==` has an equality for each part.
        // Not while an enclosing call's candidates are ranked: the
        // selected reading checks it, a kept lambda's replay included
        // (GEN-5, FN-17).
        if !self.modes.defer_parts() {
            self.check_structural(
                (module, declaration),
                (&generics, &type_packs),
                &requirements,
                at,
            );
        }
        let mut kind = ExprKind::Call {
            callee: Callee::Candidate {
                operator: (operator.module, operator.declaration),
                operator_generics,
                operator_type_packs: public_type_packs,
                module,
                declaration,
                generics,
                type_packs,
                requirements,
                test_candidates: self.env.test_candidates,
            },
            arguments,
            form,
            text: None,
            braced,
            lifted: false,
        };
        self.finished_call(&mut kind, false, checked);
        if selecting.is_none()
            && let Some(Detail::Callable(declared_signature)) =
                program.modules[module].details.get(declaration)
            && !declared_signature.generics.is_empty()
        {
            let own: Vec<Location> = declared_signature.generics.iter().map(|g| g.at).collect();
            let callee_name = &program.modules[module].declarations[declaration].name;
            if let ExprKind::Call { callee, .. } = &kind {
                crate::key_types::call_keys(
                    program,
                    (at, callee_name),
                    declared_signature,
                    (&own, callee.generics(), callee.type_packs()),
                    self.results.diagnostics,
                );
            }
        }
        let deferred = selecting.is_some();
        let kind = if let Some(selecting) = selecting {
            if self.modes.graph() {
                self.constants_of(&kind);
            }
            let braced = selecting
                .arguments
                .iter()
                .filter(|given| given.key.braced())
                .map(|given| given.value.at)
                .collect();
            let arguments = selecting
                .arguments
                .iter()
                .map(|given| hir::Argument {
                    parameter: None,
                    pack: None,
                    value: given.value.clone(),
                })
                .collect();
            if self.results.diagnostics.len() == reported {
                self.results.record_selection(*selecting);
            }
            // GEN-5 and FN-6: a value-only operator keeps its call's
            // phase even when GEN-7 defers candidate selection.
            let value_only = self.modes.graph()
                && self
                    .value_candidates(operator)
                    .iter()
                    .all(|&(module, declaration, _)| {
                        matches!(
                            program.modules[module].declarations[declaration]
                                .kind
                                .candidate(),
                            Some((Role::Value, _))
                        )
                    });
            ExprKind::Call {
                callee: if value_only {
                    Callee::DeferredValue
                } else {
                    Callee::Unread
                },
                form,
                arguments,
                text: None,
                braced,
                lifted: false,
            }
        } else {
            kind
        };
        let ty = signature.result.clone().unwrap_or(Type::Unknown);
        if let Some(result) = success {
            if deferred {
                return (kind, result);
            }
            let payload = Expr {
                kind,
                ty,
                at,
                category: hir::ValueCategory::Unsettled,
                widened: false,
            };
            return (
                ExprKind::Tagged {
                    success: true,
                    payload: Box::new(payload),
                },
                result,
            );
        }
        (kind, ty)
    }

    /// GEN-5 A3 to A5, GEN-6, UNIT-8: whether `signature`, the candidate
    /// as the call takes it, fits the call before its `requires` is told:
    /// its result fits the place and the operator's own requirement of
    /// it, each supplied argument fits its parameter, and each parameter
    /// left out has a default or is nullable. [`Typer::admits_call`] asks
    /// this first; a nested tie asks it of the call once read (#1886).
    pub(super) fn fits_call(
        &mut self,
        (module, candidate, signature): (usize, &Declaration, &Signature),
        (operator, public): (&Declaration, &Signature),
        type_packs: &[hir::TypePackArgument],
        (given, bound, wanted): (&[Given], &[Place], &Wanted),
        (widening, converting, requirement_probe): (bool, bool, bool),
    ) -> bool {
        if core_dictionary_fallback(self.env.program, module, candidate, signature)
            && !exact_dictionary_fallback(signature, given, bound)
        {
            return false;
        }
        let result_fits = self.candidate_result_admits(
            wanted.place,
            signature.result.as_ref(),
            requirement_probe,
        );
        // The operator's own requirement of its result.
        let among = match (&wanted.among, &signature.result) {
            (Some(among), Some(result)) => among.contains(result),
            (Some(_), None) => false,
            (None, _) => true,
        };
        if !result_fits || !among {
            return false;
        }
        let mut declared = vec![None; signature.parameters.len()];
        for (parameter, index) in public
            .parameters
            .iter()
            .zip(public.candidate_parameters(signature))
        {
            if let Some(index) = index {
                declared[index] = Some(parameter);
            }
        }
        // Match each supplied argument, including every entry a pack captures.
        let value_candidate = candidate.kind.role() == Some(Role::Value);
        for (given, &place) in given.iter().zip(bound) {
            let ty = match place {
                Place::OperatorGeneric => continue,
                Place::Generic(index) => match &signature.generics[index].kind {
                    GenericKind::Value(ty) => Some(ty),
                    _ => None,
                },
                _ => parameter_type(signature, type_packs, place),
            };
            let Some(ty) = ty else {
                return false;
            };
            if !self.candidate_argument_admits(
                given,
                place,
                ty,
                (widening, converting),
                value_candidate,
                place
                    .parameter()
                    .is_some_and(|index| signature.parameters[index].constant),
            ) {
                return false;
            }
        }
        for (index, parameter) in signature.parameters.iter().enumerate() {
            let count = bound
                .iter()
                .filter(|place| place.parameter() == Some(index))
                .count() as u64;
            let admitted = if parameter.pack.is_some() {
                let (minimum, maximum) = pack_bounds(parameter, &signature.generics, None);
                count >= minimum && maximum.is_none_or(|maximum| count <= maximum)
            } else {
                // GEN-6 and UNIT-8: an omitted fixed argument must have
                // a default or a nullable type.
                count != 0
                    || parameter.has_default
                    || wanted
                        .callback
                        .as_ref()
                        .and_then(|callback| callback.reflected)
                        .is_some_and(|excluded| {
                            let name =
                                declared[index].map_or(&parameter.name, |public| &public.name);
                            excluded.contains(&name.as_str())
                        })
                    || declared[index].is_some_and(|public| {
                        public.has_default
                            // GEN-6: the public default `null` does not
                            // supply a narrowed, non-nullable candidate input.
                            && (!matches!(public.ty, Type::Nullable(_))
                                || default_at(self.env.program, operator, public)
                                    .is_none_or(|default| !written_null(&default)))
                    })
                    || matches!(parameter.ty, Type::Nullable(_))
            };
            if !admitted {
                return false;
            }
        }
        true
    }

    /// True when the candidate `signature`, of an operator whose public
    /// signature is `public`, admits a call that gives it `given` and of
    /// which `wanted` is expected (GEN-5). With `widening`, an integer
    /// literal is admitted where an `f64` is taken (EXPR-5). A
    /// requirement probe takes the requested result as written, so no
    /// candidate's implicit result or nullable read admits it (GEN-16).
    fn admits_call(
        &mut self,
        (candidate, signature): (&Declaration, &Signature),
        (operator, public): (&Declaration, &Signature),
        ((module, declaration), generics, type_packs): (
            (usize, usize),
            &[Argument],
            &[hir::TypePackArgument],
        ),
        (given, bound, wanted): (&[Given], &[Place], &Wanted),
        (widening, converting, options): (bool, bool, AdmissionOptions<'_>),
    ) -> Admits {
        let requirement_probe = options.requirement_probe;
        if !self.fits_call(
            (module, candidate, signature),
            (operator, public),
            type_packs,
            (given, bound, wanted),
            (widening, converting, requirement_probe),
        ) {
            return Admits::Misfit;
        }
        let mut declared = vec![None; signature.parameters.len()];
        for (parameter, index) in public
            .parameters
            .iter()
            .zip(public.candidate_parameters(signature))
        {
            if let Some(index) = index {
                declared[index] = Some(parameter);
            }
        }
        // GEN-6: "A candidate states in `requires` the values of a
        // const option it is for ... A call admits the candidate only
        // where that holds for the option's value at the call, a
        // default included."
        let Some(clause) = candidate.requirement(self.env.program) else {
            return Admits::Yes;
        };
        let condition = clause;
        // GEN-16: a requirement the condition names may come back to
        // the call or the requirement this candidate is tested for: the
        // repeat names this candidate as the one left out there.
        self.solver
            .testing_candidate(options.frame, (module, declaration));
        let option_guard = signature.generics.iter().any(|generic| {
            matches!(generic.kind, GenericKind::Value(_))
                && condition
                    .generic_reads(self.env.program)
                    .any(|at| at == generic.at)
        });
        let laws = super::law_calls::verdicts(&condition, &|node| {
            self.law_call((module, declaration), signature, node, &|parameter| {
                let position = bound
                    .iter()
                    .position(|place| place.parameter() == Some(parameter))?;
                Some(&given[position].value)
            })
        });
        let pack_operand = |node: SourceUse| match node.term() {
            Term::Iterate {
                collect: CollectionMode::All | CollectionMode::Any,
                ..
            }
            | Term::Apply {
                head: Head::Primitive(Primitive::Type(TypeConstructor::PackMember)),
                ..
            } => true,
            // A bare member in a constraint can also be an index.
            Term::Apply {
                head: Head::Identity(CoreName::GetItem),
                ..
            } => self
                .env
                .program
                .written_of(node.owner, node.used)
                .is_some_and(|read| matches!(read.ty, Type::PackMember { .. })),
            Term::Apply {
                head: Head::Callable(_),
                ..
            } => super::requirements::pack_view(node)
                .is_some_and(|(view, _)| view.bare_name() == Some("arg_keys")),
            _ => false,
        };
        // GEN-10: the `field_types(S)` view is read of the candidate's
        // generic arguments, a pack or none.
        let quantified = (!type_packs.is_empty() && condition.operations().any(pack_operand))
            || condition
                .operations()
                .any(|node| super::requirements::over_fields(&node));
        // GEN-3: "`requires` may use type/category membership,
        // equalities ...". What a generic parameter of the candidate
        // stands for at this call, and what a type written in the
        // condition means with those in place.
        let own: Vec<Location> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect();
        let map: Vec<(Location, &Argument)> = own.iter().copied().zip(generics).collect();
        let type_of = |name: &str| -> Option<Type> {
            let index = signature
                .generics
                .iter()
                .position(|generic| generic.name == name)?;
            match generics.get(index)? {
                Argument::Type(ty) => Some(ty.clone()),
                Argument::Constant(_) | Argument::NoResult => None,
            }
        };
        let program = self.env.program;
        let written = |node: &SourceUse| -> Option<Type> {
            let read = program.written_of(node.owner, node.used)?;
            let ty = placed(substitute_within(&read.ty, &map), &own);
            whole(&ty).then_some(ty)
        };
        // GEN-16: "a named operator requirement tests callability with
        // the supplied types." Each one the condition states is tested
        // where the reading of the condition comes to it, so a side the
        // Boolean connectives never reach, or an option's relation that
        // settles the condition first, tests nothing (GEN-15, GEN-6).
        let program = self.env.program;
        // GEN-10, GEN-16: a type pack that a requirement spells, as in
        // `tuple<A, Ts>`, is supplied as the types this trial gives it.
        let packs =
            (!type_packs.is_empty()).then(|| PackTypes::new(&signature.generics, type_packs));
        let supplied = |node: &SourceUse| -> Option<Type> {
            let Some(packs) = &packs else {
                return written(node);
            };
            let read = program.written_of(node.owner, node.used)?;
            let ty = placed(packs.project(&read.ty, &map).ok()?, &own);
            whole(&ty).then_some(ty)
        };
        let before = self.before_condition();
        let typer = RefCell::new(self);
        let callable = |node: &SourceUse| -> Option<bool> {
            if let Some((_, answer)) = laws.iter().find(|(site, _)| *site == node.site()) {
                return *answer;
            }
            let mut typer = typer.borrow_mut();
            let file = node.at().file;
            let (operator, operands, result) =
                super::requirements::read_requirement(typer.env.program, node, &supplied)?;
            typer.callable(operator, (file, operands), result.as_ref(), node)
        };
        // The value an option has at this call: what the call gives
        // it, or its default, the candidate's and then, for one of the
        // operator's own parameters, the operator's. `None` when it is
        // no constant this pass reads. Each is a value of the option's
        // type (EXPR-5): what `instance` resolved for a generic value
        // parameter, and what is given or defaulted for a parameter.
        let option_type = |name: &str| -> Option<Type> {
            if let Some(generic) = signature.generics.iter().position(|generic| {
                matches!(generic.kind, GenericKind::Value(_)) && generic.name == name
            }) {
                return match &signature.generics[generic].kind {
                    GenericKind::Value(ty) => Some(ty.clone()),
                    _ => None,
                };
            }
            signature
                .parameters
                .iter()
                .find(|parameter| parameter.name == name)
                .map(|parameter| parameter.ty.clone())
        };
        let value_of = |name: &str| -> Option<ConstantValue> {
            // An option that selects: a generic value parameter.
            let generic = signature.generics.iter().position(|generic| {
                matches!(generic.kind, GenericKind::Value(_)) && generic.name == name
            });
            if let Some(generic) = generic {
                return match generics.get(generic) {
                    Some(Argument::Constant(constant)) => Some(constant.value.clone()),
                    _ => None,
                };
            }
            let index = signature
                .parameters
                .iter()
                .position(|parameter| parameter.name == name)?;
            let ty = &signature.parameters[index].ty;
            let argument = bound
                .iter()
                .position(|&place| place == Place::Parameter(index));
            if let Some(position) = argument {
                return typer
                    .borrow()
                    .given_constant(given[position].node.as_ref()?, Some(ty))
                    .ok();
            }
            // A default and the file it is written in: the candidate's,
            // or else the operator's.
            let default = default_at(program, candidate, &signature.parameters[index])
                .map(|default| (candidate.at.file, default))
                .or_else(|| {
                    declared[index]
                        .and_then(|parameter| default_at(program, operator, parameter))
                        .map(|default| (operator.at.file, default))
                });
            match default {
                Some((_, default)) => typer.borrow().read_value(default.view(), Some(ty)).ok(),
                // Written `T?` and left out: it is null.
                None => Some(ConstantValue::Null),
            }
        };
        // What a constant the condition compares an option with comes
        // to, read where the candidate is written.
        let constant = |node: &SourceUse, name: &str| -> Option<ConstantValue> {
            let ty = option_type(name)?;
            typer.borrow().read_value(node.view(), Some(&ty)).ok()
        };
        // GEN-3: a condition not told is no admission either way. What the
        // call leaves open, an option given at run time or a type of the
        // caller's, is for the caller to settle. Where it leaves nothing
        // open the condition is one this compiler cannot judge, which is
        // not taken to hold: the call says so where that candidate could be
        // the one it takes ([`selection::rank`]). A requirement the
        // condition names can be what is not judged.
        let earlier = typer.borrow_mut().solver.replace_unjudged(None);
        let misdeclared = typer.borrow().solver.misdeclared();
        let verdict = |held: Option<bool>, unvalued: Option<Unvalued>| {
            // ERR-9: the operator the condition names is reported where
            // it is declared.
            let reported = typer.borrow().solver.misdeclared() > misdeclared;
            let below = typer.borrow_mut().solver.replace_unjudged(earlier);
            match held {
                Some(true) => Admits::Yes,
                Some(false) if option_guard || quantified => Admits::Guarded,
                Some(false) => Admits::No,
                None => {
                    // One rejected where it is written is not reported again
                    // at a call (ERR-9).
                    if super::requirements::rejected_where_written(
                        typer.borrow().results.diagnostics,
                        &condition,
                    ) {
                        return Admits::Unknown(below);
                    }
                    let constant = unvalued == Some(Unvalued::Constant);
                    let known = || {
                        // A pack's own argument says nothing of it: the
                        // types it takes are in `type_packs`.
                        let one = signature.generics.iter().zip(generics);
                        one.filter(|(generic, _)| !matches!(generic.kind, GenericKind::Pack { .. }))
                            .all(|(_, given)| {
                                super::requirements::all_known(std::slice::from_ref(given))
                            })
                            && type_packs.iter().all(|pack| {
                                pack.types
                                    .iter()
                                    .all(|ty| whole(ty) && !names_parameter(ty))
                            })
                            && condition_option_names(program, &condition, &signature.parameters)
                                .iter()
                                .all(|name| {
                                    value_of(name).is_some_and(|value| {
                                        super::requirements::resolved_default_constant(&value)
                                    })
                                })
                    };
                    let own =
                        (constant || below.is_none() && !reported && known()).then_some(Unjudged {
                            candidate: (module, declaration),
                            constant,
                        });
                    Admits::Unknown(own.or(below))
                }
            }
        };
        if quantified {
            // GEN-6: the options the condition names keep the values
            // this call gives them, a default included.
            let mut options: Vec<super::requirements::CandidateOption> = Vec::new();
            for name in condition_option_names(program, &condition, &signature.parameters) {
                if let (Some(ty), Some(value)) = (option_type(&name), value_of(&name)) {
                    options.push((name, ty, value));
                }
            }
            let (held, unvalued) = typer
                .borrow_mut()
                .requires_told_with_options(
                    (module, declaration),
                    (generics, type_packs),
                    &laws,
                    &options,
                )
                .map_or((None, None), |(_, held, unvalued)| (held, unvalued));
            return verdict(held, unvalued);
        }
        let unvalued = std::cell::Cell::new(None);
        let condition_of: Condition = Condition {
            program,
            value_of: &value_of,
            constant: &constant,
            equal: &|left, right, keys| {
                super::constants::equal_operands(
                    (left, right),
                    &signature.generics,
                    &[map.as_slice(), keys].concat(),
                    (program, &typer.borrow().constants),
                )
            },
            type_of: &type_of,
            declared: &|name| {
                let ty = program.specialize_type(&option_type(name)?, &map);
                (whole(&ty) && !names_parameter(&ty)).then_some(ty)
            },
            annotation: &supplied,
            callable: &callable,
            category: &|node, category| {
                let ty = node
                    .name()
                    .and_then(|name| type_of(name.text.as_ref()))
                    .or_else(|| written(node))?;
                super::requirements::category_holds(program, &ty, category)
            },
            unvalued: &unvalued,
        };
        let held = holds(&condition, &condition_of);
        typer.borrow_mut().condition_read(before, held);
        verdict(held, unvalued.get())
    }

    /// The GEN-18 answers and the option values a candidate's `condition`
    /// is judged with at `trial`'s call, as [`Typer::admits_call`] has them.
    #[allow(clippy::type_complexity)]
    pub(super) fn candidate_condition_facts(
        &self,
        trial: &CandidateTrial<'_>,
        condition: &SourceUse,
    ) -> (
        Vec<(crate::body::Site, Option<bool>)>,
        Vec<super::requirements::CandidateOption>,
    ) {
        let program = self.env.program;
        let (module, declaration) = trial.candidate;
        let candidate = &program.modules[module].declarations[declaration];
        let operator =
            &program.modules[trial.operator.module].declarations[trial.operator.declaration];
        let laws = super::law_calls::verdicts(condition, &|node| {
            self.law_call(trial.candidate, trial.taken, node, &|parameter| {
                let position = trial
                    .bound
                    .iter()
                    .position(|place| place.parameter() == Some(parameter))?;
                Some(&trial.given[position].value)
            })
        });
        let mut options = Vec::new();
        for name in condition_option_names(program, condition, &trial.taken.parameters) {
            let Some(index) = trial
                .taken
                .parameters
                .iter()
                .position(|parameter| parameter.name == name)
            else {
                continue;
            };
            let ty = &trial.taken.parameters[index].ty;
            let argument = trial
                .bound
                .iter()
                .position(|&place| place == Place::Parameter(index));
            let value = match argument {
                Some(position) => trial.given[position]
                    .node
                    .as_ref()
                    .and_then(|node| self.given_constant(node, Some(ty)).ok()),
                None => {
                    let public = trial
                        .public
                        .parameters
                        .iter()
                        .zip(trial.public.candidate_parameters(trial.taken))
                        .find_map(|(parameter, slot)| (slot == Some(index)).then_some(parameter));
                    let default = default_at(program, candidate, &trial.taken.parameters[index])
                        .or_else(|| default_at(program, operator, public?));
                    match default {
                        Some(default) => self.read_value(default.view(), Some(ty)).ok(),
                        None => Some(ConstantValue::Null),
                    }
                }
            };
            if let Some(value) = value {
                options.push((name, ty.clone(), value));
            }
        }
        (laws, options)
    }

    /// GEN-5: compare the known parts of the requested output. A place
    /// may take the output's payload (ERR-12, ERR-15). A requirement
    /// probe takes the requested result as written: a candidate that
    /// gives a `result<R, error>` or an `R?` does not answer an arrow
    /// of the payload, because a required call cannot materialize the
    /// implicit read in an instance (GEN-16).
    fn candidate_result_admits(
        &self,
        expected: Option<&Type>,
        result: Option<&Type>,
        requirement_probe: bool,
    ) -> bool {
        match (expected, result) {
            (Some(expected), Some(result)) => {
                self.admits(expected, result)
                    || !requirement_probe
                        && (matches!(result, Type::Nullable(_))
                            && self.taken(expected, result).is_some()
                            || matches!(result, Type::Result { error, .. } if **error == Type::Error)
                                && self.taken(expected, result).is_some())
            }
            (Some(_), None) => false,
            (None, _) => true,
        }
    }

    /// Whether an argument fits its candidate slot at this precision
    /// and with the operand's allowed read forms (GEN-5, FN-17, ERR-15,
    /// TYPE-10).
    fn candidate_argument_admits(
        &mut self,
        given: &Given,
        place: Place,
        ty: &Type,
        (widening, converting): (bool, bool),
        value_candidate: bool,
        constant: bool,
    ) -> bool {
        match (ty, given.ty()) {
            (Type::Function(template), Type::Function(actual)) => {
                matches_template(template, actual)
            }
            (Type::Function(_), _) | (_, Type::Function(_)) => false,
            // A braced literal may take a candidate's fixed list extent,
            // but its independently established struct schema stays fixed.
            _ if given.by_place
                && let Some(schema) = &given.explicit
                && given
                    .node
                    .as_ref()
                    .is_some_and(|node| super::braces::contains_braced_literal(node.view()))
                && !self.admits(ty, schema)
                && !super::fit::fits_declared_input_pattern(ty, schema)
                && !crate::declared::agrees_with_brace_schema(ty, schema) =>
            {
                false
            }
            _ if given.by_place => {
                given.explicit.as_ref().is_none_or(|public| {
                    sequence_readings::compatible(self.env.program, given, public, ty)
                }) && self.fits_argument_place(given, ty, widening)
            }
            _ => self.typed_argument_admits(
                given,
                place,
                ty,
                (widening, converting),
                value_candidate,
                constant,
            ),
        }
    }

    /// GEN-5, ERR-12, ERR-15, FN-12: the allowed reads of an already
    /// typed argument, also used for a forwarded callback's leading inputs.
    pub(super) fn typed_argument_admits(
        &self,
        given: &Given,
        place: Place,
        ty: &Type,
        (widening, converting): (bool, bool),
        value_candidate: bool,
        constant: bool,
    ) -> bool {
        // TYPE-10: an unsized `list<T>` parameter accepts a fixed-size
        // list of the same element type in a value candidate, or at a
        // temporal candidate's `const` parameter given a construction-
        // time value. Generic value parameters (`Place::Generic`) keep
        // exact size identity.
        self.admits(ty, given.ty())
            // FN-3, TYPE-9: in composition a temporal candidate's
            // `atomic<V>` place takes an ordinary V, as a function's does.
            || !value_candidate
                && self
                    .wired_atomic(ty, &given.value)
                    .is_some_and(|payload| self.admits(&payload, given.ty()))
            // TYPE-12: "`signal` is a complete temporal input
            // constraint with no readable payload", so in a graph
            // a temporal candidate's `signal` place, an option
            // among them, takes any connection, as a function's
            // does (`fit_input`).
            || !value_candidate
                && self.composes(&given.value)
                && crate::signals::crosses(ty, given.ty(), &|expected, ty| {
                    self.admits(expected, ty)
                })
            || (value_candidate
                || constant && self.category(&given.value) == hir::ValueCategory::Value)
                && place.parameter().is_some()
                && fixed_list_for_parameter(ty, given.ty())
            // TYPE-11, FN-12: an unsized `list<T>` parameter of a
            // value candidate accepts a window's connection in
            // composition as the list it holds; the candidate is
            // lifted over it.
            || value_candidate
                && place.parameter().is_some()
                && self.lifted_window(ty, true, &given.value, Takes::Parameters)
            // TYPE-9, FN-12: so a parameter of a value candidate
            // accepts an atomic given to its complete ordinary
            // payload (`lifted_atomic`).
            || value_candidate
                && place.parameter().is_some()
                && self.lifted_atomic(ty, true, &given.value, Takes::Parameters)
            || converting
                && place.parameter().is_some()
                && given.explicit.is_none()
                && self.taken(ty, given.ty()).is_some()
            || widening
                && given.explicit.is_none()
                && is_integer_literal(&given.value)
                && accepts_float(ty)
    }

    /// Candidate-only context may choose a collection reading or extent.
    /// It cannot provide the schema for a shorthand struct construction.
    pub(super) fn fits_argument_place(&mut self, given: &Given, ty: &Type, widening: bool) -> bool {
        let Some(source) = &given.node else {
            return false;
        };
        let node = source.view();
        self.fits_literal(source, ty, widening, |read| {
            !super::braces::contains_braced_literal(node)
                || super::braces::keeps_struct_fields(node, &given.value, read)
        })
    }

    /// True when the expression at `node`, which is read as the type of
    /// its place, is a value of `ty`. It is read as one, and what that
    /// reading reports is taken back: the caller asks, and reports for
    /// itself. Without `widening`, it is no value of `ty` when an
    /// integer literal among its entries had to be widened to be one:
    /// `[1]` is then a `list<i64>` and no `list<f64>`.
    ///
    /// The expression has been read once already, with nothing expected
    /// of it, so a reading here changes nothing but the diagnostics.
    pub(super) fn fits_place(&mut self, node: &SourceUse, ty: &Type, widening: bool) -> bool {
        self.fits_literal(node, ty, widening, |_| true)
    }

    fn fits_literal(
        &mut self,
        node: &SourceUse,
        ty: &Type,
        widening: bool,
        preserves: impl FnOnce(&Expr) -> bool,
    ) -> bool {
        let mark = self.mark();
        // Past the function's bound nothing more is tried, and the
        // caller leaves its call unjudged.
        let Some((value, clean)) = self.trial_expression(node, ty) else {
            self.take_back(mark, false);
            return true;
        };
        let value = self.fit(value, ty, "its place");
        let fits = self.take_back(mark, false) && clean;
        fits && (widening || !widens_an_entry(&value)) && preserves(&value)
    }

    /// GEN-6 and FN-17: resolve the candidate's function templates from
    /// the known arguments, then try each static argument in its slot.
    fn candidate_functions(
        &mut self,
        operator: OperatorRef,
        (module, declaration, signature): Candidate<'_>,
        (given, bound): (&[Given], &[Place]),
        wanted: &Wanted,
        reports: &mut Vec<Event>,
    ) -> Option<Result<Vec<Given>, Failure>> {
        let program = self.env.program;
        let candidate = &program.modules[module].declarations[declaration];
        let functions = given
            .iter()
            .zip(bound)
            .enumerate()
            .filter(|(_, (given, _))| given.by_function);
        // A function already known contributes its types in declaration
        // order, before any later argument can decide them (GEN-2).
        // An unresolved callback contributes only what the probe knows.
        let (mut found, type_packs, _) = candidate_bindings(
            self,
            signature,
            (module, candidate),
            (given, bound),
            wanted,
            (&|earlier, later| self.widens(earlier, later), None),
            &mut |_| unreachable!("whole argument inference does not choose result reads"),
        )?;
        let generics = &signature.generics;
        let mut defaulted = Vec::new();
        for (index, (generic, value)) in generics.iter().zip(&mut found).enumerate() {
            if value.is_none()
                && matches!(generic.kind, GenericKind::Value(_))
                && let Some(default) = self.default_constant(candidate, generic)
            {
                *value = Some(Argument::Constant(default));
                defaulted.push(index);
            }
        }
        let unknown_type = Argument::Type(Type::Unknown);
        let unknown_value = Argument::Constant(super::inference::unsaid());
        let mut checking = given.to_vec();
        // A reflected callback can establish the result type that other
        // callback templates need, regardless of their written order.
        let dependent = functions
            .clone()
            .filter(|(_, (argument, _))| argument.dependent_callback.is_some());
        let other = functions.filter(|(_, (argument, _))| argument.dependent_callback.is_none());
        for (position, (given, slot)) in dependent.chain(other) {
            let parameter = signature.parameters.get(slot.parameter()?)?;
            let map: Vec<_> = generics
                .iter()
                .zip(&found)
                .map(|(generic, value)| {
                    let unknown = if matches!(generic.kind, GenericKind::Value(_)) {
                        &unknown_value
                    } else {
                        &unknown_type
                    };
                    (generic.at, value.as_ref().unwrap_or(unknown))
                })
                .collect();
            let Type::Function(mut template) = substitute_within(&parameter.ty, &map) else {
                return None;
            };
            if given.dependent_callback.is_none() && keeps_function_read(&given.value, &template) {
                checking[position].value = given.value.clone();
                continue;
            }
            // A callback whose reading is kept is not read again, and
            // spends none of the construct's allowance (EXPR-5, #1039).
            let source = given.node.as_ref()?;
            let kept = given.dependent_callback.is_none() && self.keeps_callback(source, &template);
            if !kept && !self.may_reread() {
                return None;
            }
            let mark = self.mark();
            let reported = self.results.diagnostics.len();
            let value = if let Some(reading) = &given.dependent_callback {
                let unit = &program.modules[operator.module];
                let Detail::Callable(public) = &unit.details[operator.declaration] else {
                    return None;
                };
                let public_bindings: Vec<_> = reading
                    .substitutions
                    .iter()
                    .map(|(at, value)| (*at, value))
                    .collect();
                let evidence = CallbackEvidence::from_callables(
                    program,
                    [
                        (
                            (operator.module, operator.declaration, public),
                            public_bindings.as_slice(),
                            reading.defaulted.as_slice(),
                        ),
                        (
                            (module, declaration, signature),
                            map.as_slice(),
                            defaulted.as_slice(),
                        ),
                    ],
                );
                let supplied: Vec<_> = reading
                    .supplied
                    .iter()
                    .map(|&index| (checking[index].key.name(), &checking[index].value))
                    .collect();
                let excluded: Vec<_> = reading.excluded.iter().map(String::as_str).collect();
                let Type::Function(written) = &parameter.ty else {
                    return None;
                };
                let result_shapes = self.sibling_result_shapes(
                    signature,
                    written.result.as_ref(),
                    &map,
                    checking.iter().zip(bound).filter_map(|(argument, slot)| {
                        Some((
                            &signature.parameters[slot.parameter()?].ty,
                            argument.node.as_ref()?,
                        ))
                    }),
                );
                if template.result.as_ref() == Some(&Type::Unknown) {
                    template.result.clone_from(&reading.template.result);
                }
                let mut law_inputs = Vec::new();
                if source.ungrouped().reference() {
                    if let Some(public_slot) = given.key.public_parameter(public) {
                        law_inputs.extend(self.callback_law_inputs(
                            (operator.module, operator.declaration, public),
                            &reading.defaulted,
                            public_slot,
                            checking.iter().filter_map(|argument| {
                                Some((
                                    argument.key.public_parameter(public)?,
                                    argument.node.as_ref()?,
                                    Some(&argument.value),
                                ))
                            }),
                        ));
                    }
                    law_inputs.extend(self.callback_law_inputs(
                        (module, declaration, signature),
                        &defaulted,
                        slot.parameter()?,
                        checking.iter().zip(bound).filter_map(|(argument, slot)| {
                            Some((
                                slot.parameter()?,
                                argument.node.as_ref()?,
                                Some(&argument.value),
                            ))
                        }),
                    ));
                }
                // The trial records its single chosen reading through the shared inputs.
                let inferred = std::cell::Cell::default();
                let inputs = CallbackInputs {
                    supplied: Some(&supplied),
                    excluded: &excluded,
                    evidence: Some(&evidence),
                    inferred: Some(&inferred),
                    result_shapes: &result_shapes,
                    law_inputs: &law_inputs,
                };
                let value = self.ranking_callback(source, &template, &inputs);
                checking[position].dependent_callback.as_mut()?.inferred = inferred.into_inner();
                value
            } else {
                self.ranking_callback(source, &template, &CallbackInputs::default())
            };
            // FN-17: only dependent callbacks reuse this trial's HIR.
            // Other callbacks are typed again after selection.
            if given.dependent_callback.is_some()
                && let Some(sink) = self.results.reports()
            {
                reports.extend(sink.since(mark.results.reports));
            }
            let mut errors = self.results.diagnostics.as_slice()[reported..].to_vec();
            let parts = self
                .env
                .program
                .reported_parts
                .borrow()
                .since(mark.reported_parts);
            if !self.take_back(mark, false) {
                let partial = in_instance(signature, &map);
                let value_candidate = candidate.kind.role() == Some(Role::Value);
                if !self.candidate_result_admits(wanted.place, partial.result.as_ref(), false)
                    || !checking.iter().zip(bound).all(|(other, &slot)| {
                        other.by_function
                            || parameter_type(&partial, &type_packs, slot).is_none_or(|ty| {
                                self.candidate_argument_admits(
                                    other,
                                    slot,
                                    ty,
                                    (true, true),
                                    value_candidate,
                                    slot.parameter()
                                        .is_some_and(|index| partial.parameters[index].constant),
                                )
                            })
                    })
                {
                    return None;
                }
                // A bare operator with no matching function target is
                // a nonmatch of the outer call (GEN-5). A named
                // function's type or an anonymous body's own error is
                // still reported against this candidate (FN-17).
                let node = given.node.as_ref()?.ungrouped();
                if node.is_name()
                    && self.source_local(&node).is_none()
                    && let Some((module, names)) = self.named_declarations(&node)
                    && names.iter().any(|&index| {
                        self.env.program.modules[module].declarations[index].kind
                            == crate::program::DeclarationKind::Operator
                    })
                {
                    errors.retain(|error| error.code.as_str() != codes::TYPE_MISMATCH);
                }
                return Some(Err(Failure {
                    diagnostics: errors,
                    parts,
                }));
            }
            infer(&parameter.ty, &value.ty, generics, &mut found);
            if given.dependent_callback.is_some() {
                checking[position].by_function = false;
            }
            checking[position].value = value;
        }
        Some(Ok(checking))
    }

    /// The constant expression `node` comes to, as
    /// [`Typer::read_constant`] reads it, with what the instance being
    /// read gives each generic value parameter of the declaration in
    /// place ([`super::Env::instance`]), and what the declaration's `requires`
    /// binds one to ([`Typer::bound`]): `mode: M` in an instance for `M =
    /// .medium` is `.medium`, and under `requires M == .slow` is `.slow`.
    pub(super) fn given_constant(
        &self,
        node: &SourceUse,
        expected: Option<&Type>,
    ) -> Result<ConstantValue, Fault> {
        let read = self.source_constant(node, expected)?;
        if self.env.instance().is_empty() && self.flow.bound().is_empty() {
            return Ok(read);
        }
        Ok(read.substituted(&|at| {
            self.env
                .instance()
                .iter()
                .chain(self.flow.bound())
                .find(|(declared, _)| *declared == at)
                .and_then(|(_, given)| match given {
                    Argument::Constant(given) => Some(given.value.clone()),
                    Argument::Type(_) | Argument::NoResult => None,
                })
        }))
    }

    /// GEN-7 D2/D4, TYPE-18: when rereading a literal for one member,
    /// its locals and written type arguments see the same bindings.
    /// Those bindings can settle a query inside a tuple position's type.
    pub(super) fn membership_type(&self, ty: Type) -> Type {
        if !self.modes.trying_member() {
            return ty;
        }
        let map: Vec<_> = self
            .env
            .instance()
            .iter()
            .map(|(at, arg)| (*at, arg))
            .collect();
        self.env.program.specialize_type(&ty, &map)
    }

    /// What a call of `operator` with the arguments `given`, which asks
    /// `wanted` of its result, comes to in the body of the generic
    /// declaration being read, where which candidates admit it is not
    /// told there. `requested` is what the call itself requests of the
    /// output (GEN-8), and `at` the call's form, where it is written, and
    /// where it names its operator.
    ///
    /// GEN-7: "A generic body is checked under its stated requirements".
    /// A call that names no generic parameter of the declaration is
    /// none of this ([`Settled::Elsewhere`]). A candidate known to take
    /// generic operand types checks the body; the actual call selects
    /// again for those types in each instance (GEN-5). A call whose
    /// candidate is not yet known is settled by what the
    /// `requires` states of those parameters: a membership, `T in {i64, f64}` or `M in {.slow,
    /// .fast}`, or an equality with a type, `T == i64`, authorises the
    /// call where every member, and with two parameters every
    /// combination of their members, has one candidate that admits it,
    /// with what is held of a call once its candidate is selected. GEN-3:
    /// a membership of a type parameter "authorizes in the body (GEN-7) an
    /// operation that each listed type has a candidate for ... and each
    /// instance selects its own candidate (GEN-5). An operation that a
    /// listed type lacks rejects at the declaration"; and, proposed, a
    /// membership of a generic value parameter "authorizes in the body a
    /// call that gives M as an option (GEN-6) where each listed value has
    /// a candidate that admits it".
    /// The call is then recorded for each instance to select
    /// ([`Selecting`]), and what it gives in the body is returned. Where
    /// one combination has none, or nothing settles the call, it is
    /// rejected here, at the declaration: no candidate is known to admit
    /// it.
    ///
    /// GEN-7 D2/D4, EXPR-8, OPS-2: a sequence or tuple literal can take
    /// its type from a candidate even when its entries are not constants.
    /// Each trial reads the entries against that member's candidate.
    pub(super) fn select_per_instance(
        &mut self,
        operator: OperatorRef,
        given: &[Given],
        (wanted, requested, operator_generics): (&Wanted, Option<&Type>, &[Argument]),
        (form, at, name): (Form, Location, Location),
        (untold, provisional): (bool, Option<&mut Chosen<'a>>),
    ) -> Settled {
        let own: Vec<_> = self.env.generic_locations();
        if own.is_empty() {
            return Settled::Elsewhere;
        }
        // GEN-17: a function type that reflects a pack of this declaration
        // names it, as a generic input does.
        let reflects_own = |ty: &Type| {
            ty.any_part(
                &|part| {
                    matches!(part, Type::Function(function)
                        if function.named_pack.as_ref().is_some_and(|pack| own.contains(&pack.at)))
                },
                &|_| false,
            )
        };
        let generic_operands = given
            .iter()
            .any(|given| mentions(given.ty(), &own) || reflects_own(given.ty()));
        if !generic_operands
            && !wanted.place.is_some_and(|place| mentions(place, &own))
            && !given.iter().any(|given| {
                self.source_constant(given.source(), None)
                    .is_ok_and(|value| value.names_one_of(&own))
            })
        {
            return Settled::Elsewhere;
        }
        self.report_per_instance(name);
        let evidence_types: Vec<_> = given
            .iter()
            .map(Given::ty)
            .chain(wanted.place)
            .chain(wanted.among.iter().flatten())
            .chain(
                operator_generics
                    .iter()
                    .filter_map(|argument| match argument {
                        Argument::Type(ty) => Some(ty),
                        Argument::Constant(_) | Argument::NoResult => None,
                    }),
            )
            .collect();
        let uses_member = evidence_types.iter().any(|ty| {
            ty.any_part(
                &|part| matches!(part, Type::PackMember { pack, .. } if own.contains(pack)),
                &|_| false,
            )
        });
        // A value supplied as a key argument can restrict its possible values.
        // A key occurring only in a projected type identifies that pack member.
        let supplied: Vec<_> = given
            .iter()
            .filter_map(|arg| self.source_constant(arg.node.as_ref()?, None).ok())
            .collect();
        let values: Vec<_> = own
            .iter()
            .copied()
            .filter(|parameter| {
                supplied
                    .iter()
                    .any(|value| value.names_one_of(&[*parameter]))
                    || passes_value_on(operator_generics, *parameter)
            })
            .collect();
        let member_dependencies = self.stated_member_dependencies(&evidence_types, &values);
        let relevant: Vec<_> = own
            .iter()
            .copied()
            .filter(|parameter| {
                values.contains(parameter)
                    || evidence_types.iter().any(|ty| mentions(ty, &[*parameter]))
            })
            .collect();
        let domains = self.finite_domains();
        let memberships: Vec<_> = domains
            .memberships()
            .into_iter()
            .filter(|(parameter, choices)| {
                relevant.contains(parameter)
                    || (!choices.is_empty() && member_dependencies.contains(parameter))
            })
            .collect();
        let admits_without_membership =
            memberships.is_empty() && (provisional.is_some() || !untold && !uses_member);
        if admits_without_membership && (provisional.is_none() || !generic_operands && !untold) {
            return Settled::Elsewhere;
        }
        let program = self.env.program;
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Settled::Elsewhere;
        };
        let mut record = Selecting {
            at,
            name,
            operator,
            operator_generics: operator_generics.to_vec(),
            form,
            arguments: given.to_vec(),
            place: wanted.place.cloned(),
            among: wanted.among.clone(),
            explicit_result: wanted.explicit_result,
            graph: self.modes.graph(),
            scope: None,
            result: None,
            result_read: None,
            tag_test: None,
        };
        if admits_without_membership {
            if let Some(chosen) = provisional {
                // GEN-7: surrounding expressions and inferred locals have
                // already been checked using this candidate's result.
                record.result = chosen.taken.result.clone();
                chosen.selecting = Some(Box::new(record));
            }
            return Settled::Provisional;
        }
        // The report where nothing the `requires` states settles it.
        let operator_name =
            &program.modules[operator.module].declarations[operator.declaration].name;
        let unresolved = |typer: &Self| {
            typer.no_one_candidate((operator_name, name), public, (given, wanted), (true, &[]))
        };
        let unsettled = |typer: &Self| {
            let report = unresolved(typer).with_note(super::operators::UNSETTLED);
            if uses_member {
                report.with_note(
                    "state a reflected member's type or finite alternatives, for example \
                     `requires Ps[k] == i64` or `requires Ps[k] in {i64, f64}` (GEN-7, GEN-17)",
                )
            } else {
                report
            }
        };
        let proof_limit = |typer: &Self| {
            unresolved(typer).with_note(format!(
                "the analyser's limit of {} combinations of stated requirements was reached \
                 while proving this call (GEN-7)",
                crate::INSTANCES
            ))
        };
        let can_try = given.iter().all(|given| {
            !given.by_place
                || given.source().ungrouped().sequence()
                || super::symbols::written_tuple(given.source())
                || !matches!(
                    self.source_constant(given.source(), None),
                    Err(Fault::NotConstant)
                )
        });
        let mut ordinary_trials = domains.ordinary_trials(&memberships);
        if memberships.is_empty() && uses_member {
            ordinary_trials.push(Vec::new());
        }
        if !can_try || ordinary_trials.is_empty() {
            return Settled::Rejected(unsettled(self));
        }
        if ordinary_trials.len() > crate::INSTANCES {
            return Settled::Rejected(proof_limit(self));
        }
        // Each combination of members, as an instance would have it.
        let bound = self.flow.bound().to_vec();
        let no_packs = PackTypes::new(&[], &[]);
        let mut failed = None;
        let mut tried = 0;
        self.with_position(Modes::TRYING_MEMBER, true, |typer| {
            for combination in &ordinary_trials {
                let bindings: Vec<_> = bound
                    .iter()
                    .chain(combination)
                    .map(|(at, arg)| (*at, arg))
                    .collect();
                let projected = domains.with_trial_keys(&bindings);
                let domains = projected.as_ref().unwrap_or(&domains);
                let Some(member_choices) = typer.stated_member_choices(
                    &evidence_types,
                    &bindings,
                    &relevant,
                    &values,
                    domains,
                ) else {
                    continue;
                };
                let mut member_trials = domains.member_trials(&member_choices);
                if member_choices.is_empty() {
                    if memberships.is_empty() {
                        failed = Some((Vec::new(), Vec::new(), unsettled(typer)));
                        break;
                    }
                    member_trials.push(Vec::new());
                }
                tried += member_trials.len();
                if tried > crate::INSTANCES {
                    failed = Some((Vec::new(), Vec::new(), proof_limit(typer)));
                    break;
                }
                let env = (*typer.env)
                    .clone()
                    .with_arguments(combination.iter().cloned().collect());
                let rejected = typer.with_env(env, |typer| {
                    member_trials.into_iter().find_map(|members| {
                        let mark = typer.mark();
                        let selected = if members.is_empty() {
                            // GEN-7, EXPR-5: a selected result is of the type
                            // the member's instance selects for it (#734).
                            let values = typer.trial_values(&record, combination, 0);
                            typer.select_at_instance(&record, combination, &no_packs, values)
                        } else {
                            // Stated member types can use symbolic keys. They
                            // supply just those members, without a pack's arity.
                            let known = |pack, _: &str, key: &Constant| {
                                members.iter().find_map(|((at, given), ty)| {
                                    (*at == pack && given.value.same(&key.value) == Some(true))
                                        .then(|| ty.clone())
                                })
                            };
                            let bound = members.iter().map(|(_, ty)| weight(ty)).max().unwrap_or(1);
                            let declared: Vec<_> = bindings.iter().map(|(at, _)| *at).collect();
                            typer.select_with_types(&record, combination, None, &|ty| {
                                placed(
                                    substitute_with_members(ty, &bindings, &known, bound),
                                    &declared,
                                )
                            })
                        };
                        let outcome = match selected {
                            // What a call is held to once its candidate is selected
                            // (`Typer::called`): a `var` parameter's place among them.
                            AtInstance::Selected(chosen, given) => {
                                let start = typer.results.diagnostics.len();
                                typer.called(operator, *chosen, given, Vec::new(), (form, name));
                                typer.results.diagnostics.as_slice()[start..]
                                    .first()
                                    .cloned()
                            }
                            AtInstance::Rejected(report) => Some(report),
                            AtInstance::Untold => Some(unsettled(typer)),
                        };
                        typer.take_back(mark, false);
                        outcome.map(|report| (combination.clone(), members, report))
                    })
                });
                if rejected.is_some() {
                    failed = rejected;
                    break;
                }
            }
        });
        if let Some((combination, pack_members, report)) = failed {
            let mut members: Vec<String> = combination
                .iter()
                .map(|(at, member)| {
                    let parameter = self
                        .env
                        .signature
                        .generics
                        .iter()
                        .find(|generic| generic.at == *at)
                        .map_or("_", |generic| generic.name.as_str());
                    let member = match member {
                        Argument::Type(ty) => ty.to_string(),
                        Argument::Constant(constant) => constant.text.clone(),
                        Argument::NoResult => "none".to_string(),
                    };
                    format!("`{parameter}` = `{member}`")
                })
                .collect();
            let reflected = !pack_members.is_empty();
            members.extend(pack_members.into_iter().map(|((pack, key), ty)| {
                let name = self
                    .env
                    .signature
                    .generics
                    .iter()
                    .find(|generic| generic.at == pack)
                    .map_or("_", |generic| generic.name.as_str());
                let key = match key.value {
                    ConstantValue::Str(name) => format!("{name:?}"),
                    ConstantValue::Int(index) => index.to_string(),
                    _ => key.text,
                };
                format!("`{name}[{key}]` = `{ty}`")
            }));
            if members.is_empty() {
                return Settled::Rejected(report);
            }
            if reflected {
                return Settled::Rejected(report.with_note(format!(
                    "for {}, which the declaration's `requires` admits: the body must \
                     support the call under its stated requirements (GEN-7)",
                    members.join(" and ")
                )));
            }
            return Settled::Rejected(report.with_note(format!(
                "for {}, which the declaration's `requires` admits: a membership authorises an \
                 operation only where each listed member has a candidate for it (GEN-3, \
                 GEN-7)",
                members.join(" and ")
            )));
        }
        if tried == 0 {
            return Settled::Rejected(unsettled(self));
        }
        // What the call gives: the operator's result with what the
        // arguments say of its generic parameters, each given to the
        // operator's parameter in its place or of its name (GEN-4).
        let mut found: Vec<Option<Argument>> = vec![None; public.generics.len()];
        for (index, parameter) in public.parameters.iter().enumerate() {
            let argument = given
                .iter()
                .find(|given| given.key.public_parameter(public) == Some(index));
            if let Some(argument) = argument.filter(|argument| !argument.by_place) {
                infer(&parameter.ty, argument.ty(), &public.generics, &mut found);
            }
        }
        let explicit: Vec<Argument> = found
            .into_iter()
            .zip(&public.generics)
            .map(|(found, generic)| {
                found.unwrap_or_else(|| match generic.kind {
                    GenericKind::Value(_) => Argument::Constant(Constant {
                        text: "_".to_string(),
                        value: ConstantValue::Unknown,
                    }),
                    _ => Argument::Type(Type::Unknown),
                })
            })
            .collect();
        let operator_own: Vec<Location> =
            public.generics.iter().map(|generic| generic.at).collect();
        let map: Vec<(Location, &Argument)> = operator_own.iter().copied().zip(&explicit).collect();
        // Known all the way down: no part of it, and no constant in it,
        // left unsaid.
        let known = |ty: &Type| {
            whole(ty)
                && !ty.any_part(&|_| false, &|constant| {
                    matches!(constant.value, ConstantValue::Unknown)
                })
        };
        // GEN-8: what the call itself requests, through the generic
        // arguments it writes and the operator's defaults, decides
        // before what the arguments say: `echo<f64>(1, mode: M)` gives an
        // `f64`. Its contextual place also decides before input-derived
        // types (GEN-2), including a literal's preliminary `i64` reading.
        let gives = requested
            .filter(|requested| known(requested))
            .cloned()
            .or_else(|| wanted.place.filter(|place| known(place)).cloned())
            .or_else(|| {
                public
                    .result
                    .as_ref()
                    .map(|result| placed(substitute_within(result, &map), &operator_own))
                    .filter(|result| known(result))
            })
            .unwrap_or(Type::Unknown);
        // GEN-7: membership admission also supplies a provisional result
        // to the declaration's consumers. An instance that selects another
        // result type must recheck those consumers, just as a provisional
        // candidate's result does.
        record.result = Some(gives.clone());
        self.results.record_selection(record);
        Settled::Deferred(gives)
    }

    /// The candidate the call `selecting` selects in one instance of the
    /// generic declaration it is written in, read with what the
    /// instance gives that declaration's generic parameters
    /// ([`super::Env::instance`]). `values` is each argument's value in the
    /// instance, in the order written, where the call is to be built;
    /// without them each is the value the generic body read, of its type
    /// in the instance.
    ///
    /// GEN-5: "Select exactly one most-specific admitted candidate ...
    /// No match rejects; tied most-specific candidates are ambiguous."
    pub(super) fn select_at_instance(
        &mut self,
        selecting: &Selecting,
        arguments: &[(Location, Argument)],
        packs: &PackTypes<'_>,
        values: Option<Vec<Expr>>,
    ) -> AtInstance<'a> {
        let own: Vec<Location> = arguments.iter().map(|(at, _)| *at).collect();
        let map: Vec<(Location, &Argument)> = arguments
            .iter()
            .map(|(at, argument)| (*at, argument))
            .collect();
        // GEN-17: a reflected member supplies its concrete type before
        // the requested result and operands are matched against candidates.
        let in_place = |ty: &Type| placed(packs.project(ty, &map).unwrap_or(Type::Unknown), &own);
        self.select_with_types(selecting, arguments, values, &in_place)
    }

    /// Select against a concrete instance or against one combination of
    /// the declaration's stated requirements (GEN-5, GEN-7).
    fn select_with_types(
        &mut self,
        selecting: &Selecting,
        arguments: &[(Location, Argument)],
        values: Option<Vec<Expr>>,
        project: &impl Fn(&Type) -> Type,
    ) -> AtInstance<'a> {
        self.modes.select_in_composition(selecting.graph);
        let operator = selecting.operator;
        let program = self.env.program;
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return AtInstance::Untold;
        };
        let candidates = self.value_candidates(operator);
        if unreadable(public, &candidates) {
            return AtInstance::Untold;
        }

        // GEN-5, GEN-7 D2, TYPE-18: a member can settle a query in
        // either an operand or the result requested of the candidate.
        let resolve = |ty| {
            if self.modes.trying_member() {
                program.resolve_instance_type(ty)
            } else {
                ty
            }
        };
        let in_place = |ty: &Type| resolve(project(ty));
        let mut values = values.map(Vec::into_iter);
        let instance: Vec<_> = arguments.iter().map(|(at, value)| (*at, value)).collect();
        let argument_in_place = |value: &Argument| match crate::instance::placed(value, &instance) {
            Argument::Type(ty) => Argument::Type(in_place(&ty)),
            value => value,
        };
        let mut given: Vec<Given> = selecting
            .arguments
            .iter()
            .cloned()
            .map(|mut given| {
                given.explicit = given.explicit.as_ref().map(in_place);
                given.spelled = given.spelled.as_ref().map(in_place);
                given.by_place &= given.explicit.is_none();
                // Without the instance's own value, retain the reading made
                // in the generic body and substitute its argument's type.
                given.value = values
                    .as_mut()
                    .and_then(Iterator::next)
                    .map(|value| Expr {
                        ty: resolve(value.ty),
                        ..value
                    })
                    .unwrap_or_else(|| Expr {
                        ty: in_place(&given.value.ty),
                        ..given.value.clone()
                    });
                given.retried &= given.by_function;
                if let Some(callback) = &mut given.dependent_callback {
                    if let Type::Function(template) =
                        in_place(&Type::Function(Box::new(callback.template.clone())))
                    {
                        callback.template = *template;
                    }
                    for (_, value) in &mut callback.substitutions {
                        *value = argument_in_place(value);
                    }
                    if let Some(call) = &mut callback.call {
                        for value in call.found.iter_mut().flatten() {
                            *value = argument_in_place(value);
                        }
                    }
                }
                given
            })
            .collect();
        // GEN-7: select with the instance's inputs and the actual output
        // request. The provisional candidate supplied the type used to
        // check the generic body.
        let place = selecting
            .place
            .as_ref()
            .or_else(|| {
                selecting
                    .result_read
                    .as_ref()?
                    .expected
                    .as_ref()
                    .map(|(ty, _)| ty)
            })
            .map(in_place);
        let wanted = Wanted {
            said: None,
            place: place.as_ref(),
            among: selecting
                .among
                .as_ref()
                .map(|among| among.iter().map(in_place).collect()),
            explicit_result: selecting.explicit_result,
            callback: None,
        };
        let past_requiring = self.solver.past_requiring();
        let cycles_before = self.solver.cycles();
        let diagnostics_before = self.results.diagnostics.len();
        let ((mut selected, untold), unjudged) = self.with_call_requirements(
            operator,
            &given,
            &wanted,
            selecting.name,
            |typer, frame| typer.admitted(operator, &candidates, &given, &wanted, frame),
        );
        // GEN-16: a cycle found under this call's test is its rejection
        // (`requires.cycle` at the call): the call is not judged
        // further, and no candidate is said to be missing. The report
        // the test emitted at the call is taken out and returned, so
        // the trial's caller reports it after its rollback, and a
        // caller with no rollback reports it once.
        if self.solver.cycles() > cycles_before {
            // The report this test emitted at the call, among its own
            // diagnostics alone: one an earlier pass of the same call
            // reported is left where it stands, and nothing below a
            // mark this trial's caller took is disturbed.
            let emitted = self.results.diagnostics.as_slice()[diagnostics_before..]
                .iter()
                .position(|earlier| {
                    earlier.code == hgl_diagnostics::Code::Catalogued(crate::codes::REQUIRES_CYCLE)
                        && earlier.primary.file == selecting.name.file
                        && earlier.primary.span.start == selecting.name.span.start
                });
            let report = emitted
                .map(|offset| self.results.take_diagnostic(diagnostics_before + offset))
                .unwrap_or_else(|| {
                    super::requirements::cycle(self.env.program, operator, selecting.name, None)
                });
            return AtInstance::Rejected(report);
        }
        // GEN-7b: in a trial, one candidate known to take the call admits it,
        // though a parameter the `requires` does not list is still open.
        let untold = untold && !(self.modes.trying_member() && selected.len() == 1);
        if untold || self.rereads == 0 && given.iter().any(|given| given.by_place) {
            // GEN-13: a requirement tested past [`REQUIRING`] is why.
            if untold
                && let Some(report) = self.past_requiring_since(past_requiring, selecting.name)
            {
                return AtInstance::Rejected(report);
            }
            // GEN-3: so is a condition this compiler cannot judge.
            if untold && let Some(unjudged) = unjudged {
                return AtInstance::Rejected(super::requirements::unjudged_candidate(
                    program,
                    unjudged,
                    selecting.name,
                ));
            }
            return AtInstance::Untold;
        }
        if selected.len() == 1
            && let Some(chosen) = selected.pop()
        {
            if let Some(diagnostic) = self.selection_fault(&chosen, selecting.name) {
                return AtInstance::Rejected(diagnostic);
            }
            // Keep an already typed expression where it still fits its
            // place. Its HIR can contain local declarations and nested
            // calls that the instance walk specializes in turn. A trial of
            // a stated membership has no such expression: its argument
            // written out is read again as the parameter (GEN-3, GEN-7).
            for (given, &place) in given.iter_mut().zip(&chosen.bound) {
                if !given.by_function {
                    given.retried = given.by_place
                        && parameter_type(&chosen.taken, &chosen.type_packs, place)
                            .is_some_and(|ty| ty != given.ty() || !whole(given.ty()));
                }
            }
            return AtInstance::Selected(Box::new(chosen), given);
        }
        if let Err(report) = self.dictionary_get_fallback(operator, public, &candidates, &given) {
            return AtInstance::Rejected(*report);
        }
        // Named as the operator is declared: a symbol stands for it.
        let name = &program.modules[operator.module].declarations[operator.declaration].name;
        AtInstance::Rejected(self.no_one_candidate(
            (name, selecting.name),
            public,
            (&given, &wanted),
            (!candidates.is_empty(), &selected),
        ))
    }

    /// Fits `value` to `place`, what a graph gives out: its result, or
    /// the output an adaptor assigns (SVC-10).
    pub(super) fn fit_result(&mut self, value: Expr, result: &Type, place: &str) -> Expr {
        // A graph may already admit the provisional connection, while
        // a nullable result still decides how it reads the selected call.
        if self.modes.graph() && matches!(result, Type::Nullable(_)) {
            self.record_result_read(&value, Some((result, place)));
        }
        // A projected field can be known nullable before its inferred
        // constructor arguments decide the payload. The graph instance
        // fits that result once the payload and category settle (EXPR-5).
        if self.modes.graph()
            && self.modes.hook().is_none()
            && matches!(&value.ty, Type::Nullable(payload) if **payload == Type::Unknown)
            && self.category(&value) == ValueCategory::Unsettled
        {
            return value;
        }
        self.fit_input(value, result, place)
    }

    /// Apply the same place check where an instance is judged and
    /// where its body is built (GEN-7, ERR-12, ERR-15).
    pub(super) fn fit_selected_result(
        &mut self,
        call: &Selecting,
        value: Expr,
        in_place: impl Fn(&Type) -> Type,
    ) -> Expr {
        if let Some(read) = &call.result_read {
            let scope = hir::ConfigurationRead {
                result: read.scope.result.as_ref().map(&in_place),
                ..read.scope
            };
            if let Some((ty, what)) = &read.expected {
                return self.fit_with(value, &in_place(ty), what, Some(&scope));
            }
            return self.compared_with_null(value, Some(&scope));
        }
        if let Some(test) = call.tag_test {
            self.check_tag_test(test.success, &value.ty, test.at);
            return value;
        }
        if let Some(expected) = call.place.as_ref().map(in_place)
            && expected != value.ty
        {
            return self.fit(
                value,
                &expected,
                "the operator call's result in this instance",
            );
        }
        value
    }
}

impl<'a> Typer<'a> {
    /// The rejection of the call `selecting` in the instance being read
    /// where a generic option it gives, worked out from the generic
    /// body's own parameters, has no value there: `K: (M *
    /// 4611686018427387904)` at `M = 4`. ERR-9: "Failure during argument
    /// evaluation precedes later admission checks"; GEN-8: what a call
    /// gives a generic value parameter is a compile-time constant, "Any
    /// other rejects". It points at the option in the generic body.
    pub(super) fn option_fails(&mut self, selecting: &Selecting) -> Option<Diagnostic> {
        // In composition the candidates are the temporal ones too (GEN-5).
        self.modes.select_in_composition(selecting.graph);
        let operator = selecting.operator;
        let program = self.env.program;
        let own: Vec<Location> = self.env.instance().iter().map(|(at, _)| *at).collect();
        let given = |at: Location| {
            self.env
                .instance()
                .iter()
                .find(|(declared, _)| *declared == at)
                .and_then(|(_, given)| match given {
                    Argument::Constant(given) => Some(given.value.clone()),
                    Argument::Type(_) | Argument::NoResult => None,
                })
        };
        for Given { key, node, .. } in &selecting.arguments {
            let (Key::Generic(name), Some(node)) = (key, node) else {
                continue;
            };
            let Ok(value) = self.source_constant(node, None) else {
                continue;
            };
            if !value.names_one_of(&own) || matches!(value, ConstantValue::Parameter { .. }) {
                continue;
            }
            if crate::constant::worked_out(&value.substituted(&given)) {
                continue;
            }
            let why = if crate::constant::fails_when_given(&value, &given) {
                "fails when it is evaluated for this call: an operation in it is out of its \
                 type's range, divides by zero, names no member of its enum, or reads what a \
                 list or a dictionary does not hold"
            } else {
                "is no compile-time constant for this call: this compiler does not work out its \
                 value"
            };
            let operator_name =
                &program.modules[operator.module].declarations[operator.declaration].name;
            return Some(error(
                Category::Type,
                codes::GENERIC_ARGUMENT_CONSTANT,
                Location::new(self.env.file, node.span()),
                format!(
                    "`{name}` of `{operator_name}` is a generic value parameter, and what it is \
                     given, `{}`, {why}",
                    constant_text(node)
                ),
                "GEN-8",
            ));
        }
        None
    }
}

/// What a call in a generic body comes to where a generic parameter of
/// the body bears on its candidate ([`Typer::select_per_instance`]).
pub(super) enum Settled {
    /// None does: the call is read as any other.
    Elsewhere,
    /// The one candidate selected takes all the body admits (GEN-7b). It
    /// checks the body, though a narrower one may win in an instance.
    Provisional,
    /// The body's `requires` authorises it, and each instance selects
    /// its candidate: what it gives in the body.
    Deferred(Type),
    /// Nothing the body's `requires` states settles it, or a member it
    /// admits has no candidate: the report, at the declaration.
    Rejected(hgl_diagnostics::Diagnostic),
}

/// Every combination of the members of `memberships`, one member for
/// each generic parameter, each as an instance would give the
/// parameters: for `T in {i64, f64}` and `U in {str}`, `(i64, str)` and
/// `(f64, str)`. None where there is no membership.
pub(super) fn combinations<K: Clone, V: Clone>(memberships: &[(K, Vec<V>)]) -> Vec<Vec<(K, V)>> {
    if memberships.is_empty() {
        return Vec::new();
    }
    let mut all: Vec<Vec<(K, V)>> = vec![Vec::new()];
    for (at, members) in memberships {
        let mut next = Vec::new();
        for combination in &all {
            for member in members {
                let mut more = combination.clone();
                more.push((at.clone(), member.clone()));
                next.push(more);
                // Past the bound on instances there are too many to try.
                if next.len() > crate::INSTANCES {
                    return next;
                }
            }
        }
        all = next;
    }
    all
}

/// What a call selected for each instance ([`Selecting`]) selects in one
/// instance ([`Typer::select_at_instance`]).
pub(super) enum AtInstance<'a> {
    /// The one most-specific candidate admitted, and the call's
    /// arguments as it takes them.
    Selected(Box<Chosen<'a>>, Vec<Given>),
    /// None is admitted, or more than one most-specific candidate is
    /// admitted equally: the report, at the call's operator.
    Rejected(hgl_diagnostics::Diagnostic),
    /// Which candidates admit it is not told, as it is not where the
    /// call is written with those types: a constant a condition
    /// compares that this compiler does not work out. The call is not
    /// judged.
    Untold,
}

impl Selecting {
    /// Its arguments, as the call gives them.
    pub(super) fn given(&self) -> &[Given] {
        &self.arguments
    }

    /// The written argument that fills this parameter before selection.
    pub(crate) fn argument_for(&self, signature: &Signature, slot: usize) -> Option<&Expr> {
        self.arguments
            .iter()
            .find(|given| given.key.public_parameter(signature) == Some(slot))
            .map(|given| &given.value)
    }
}

/// ERR-3 checks the selected result without choosing its candidate.
/// Retain tag tests of calls and of directly initialized `let` bindings.
pub(super) fn record_tag_tests(body: &hir::Body, selections: &mut [Selecting]) {
    if selections.is_empty() {
        return;
    }
    let mut selections: HashMap<_, _> = selections.iter_mut().map(|call| (call.at, call)).collect();
    let mut initializers = vec![None; body.locals.len()];
    let mut counts = vec![(0, 0); body.locals.len()];
    let count_captures = |callee: &Callee, counts: &mut [(usize, usize)]| {
        if let Callee::Anonymous(function) = callee {
            for &local in &function.captures {
                counts[local].0 += 1;
            }
        }
    };
    hir::walk_statement_nodes(&body.statements, &mut |node| match node {
        hir::Node::Statement(hir::Stmt::Declare {
            local,
            value: Some(value),
        }) if body.locals[*local].kind == LocalKind::Let => {
            initializers[*local] = selected_call_at(value);
        }
        hir::Node::Expression(Expr {
            kind: ExprKind::TagTest { success, value },
            ..
        }) => {
            let (initializer, local) = match value.kind {
                ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                    counts[local].1 += 1;
                    (initializers[local], Some(local))
                }
                _ => (selected_call_at(value), None),
            };
            if let Some(at) = initializer
                && let Some(call) = selections.get_mut(&at)
                && call.place.is_none()
                && call.tag_test.is_none()
            {
                call.tag_test = Some(InstanceTagTest {
                    success: *success,
                    at: value.at,
                    local,
                    keeps_result_type: false,
                });
            }
        }
        hir::Node::Expression(Expr {
            kind:
                ExprKind::Local(local) | ExprKind::Narrowed(local) | ExprKind::DeferredPresent(local),
            ..
        }) => counts[*local].0 += 1,
        hir::Node::Expression(Expr {
            kind: ExprKind::Call { callee, .. },
            ..
        }) => {
            count_captures(callee, &mut counts);
        }
        hir::Node::Expression(Expr {
            kind: ExprKind::StaticCallable(callee),
            ..
        }) => {
            count_captures(callee, &mut counts);
        }
        _ => {}
    });
    for test in selections
        .values_mut()
        .filter_map(|call| call.tag_test.as_mut())
    {
        // A value used elsewhere must still fit the type under which
        // those other expressions were checked (GEN-7).
        test.keeps_result_type = test.local.is_some_and(|local| {
            let (reads, tag_reads) = counts[local];
            reads != tag_reads
        });
    }
}

fn selected_call_at(value: &Expr) -> Option<Location> {
    matches!(
        value.kind,
        ExprKind::Call {
            callee: Callee::Unread | Callee::DeferredValue,
            ..
        }
    )
    .then_some(value.at)
}

/// `signature`, a generic declaration's, as one instance of it reads its
/// body: what `map` gives each generic parameter put in place in its
/// parameters, its result, and the type of each generic value
/// parameter, `N` of `<T, const N: T>` a `bool` where `T` is (GEN-13).
/// The generic parameters stay, each where it is declared, so that a
/// generic value parameter read as a value is still known by name.
pub(crate) fn in_instance(signature: &Signature, map: &[(Location, &Argument)]) -> Signature {
    Signature {
        generics: signature
            .generics
            .iter()
            .map(|generic| GenericParameter {
                kind: match &generic.kind {
                    GenericKind::Value(ty) => GenericKind::Value(substitute_within(ty, map)),
                    other => other.clone(),
                },
                ..generic.clone()
            })
            .collect(),
        parameters: signature
            .parameters
            .iter()
            .map(|parameter| crate::types::Parameter {
                ty: substitute_within(&parameter.ty, map),
                ..parameter.clone()
            })
            .collect(),
        result: bind_result(signature.result.as_ref(), map)
            .map(|result| substitute_within(result, map)),
        reference: signature.reference,
    }
}

/// Puts in `body`, the body of an instance of `declaration` of `module`
/// for `generics`, the call of the candidate that each of `calls`, the
/// calls it selects for each instance ([`Selecting`]), selects there: as
/// the call would be read with those types in place (GEN-5). `calls` are
/// the declaration's body's ([`Module::selecting`]) or its `expect`
/// lines' ([`Module::expect_selecting`]). `after` is given each call so
/// put, for the instance's arguments to be put in place in what it
/// holds. A call that selects no one candidate is left with no callee;
/// the analyser has reported it (`instances_hold`).
/// Returns the calls that changed the result type used to check their uses.
///
/// [`Module::selecting`]: crate::program::Module::selecting
/// [`Module::expect_selecting`]: crate::program::Module::expect_selecting
#[allow(clippy::too_many_arguments)] // Each is one part of the instance.
pub(crate) fn select_in_instance(
    program: &crate::program::Program,
    (module, declaration): (usize, usize),
    generics: &[Argument],
    packs: &PackTypes<'_>,
    test_candidates: Option<crate::TestCandidateScope>,
    calls: &[Selecting],
    body: &mut hir::Body,
    after: &dyn Fn(&mut Expr),
) -> Vec<Location> {
    let unit = &program.modules[module];
    if calls.is_empty() {
        return Vec::new();
    }
    let Some(Detail::Callable(declared)) = unit.details.get(declaration) else {
        return Vec::new();
    };
    let map: Vec<(Location, &Argument)> = declared
        .generics
        .iter()
        .map(|generic| generic.at)
        .zip(generics)
        .collect();
    let signature = in_instance(declared, &map);
    let (written, arguments) = super::tables(unit);
    let selecting = std::cell::RefCell::new(Vec::new());
    // What is reported here has been reported where the program was
    // checked, if it is to be at all.
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let found = super::Tables {
        annotations: &written,
        applications: &arguments,
        selecting: &selecting,
    };
    let env = super::Env {
        inputs: super::InstanceInputs {
            arguments: Some(
                signature
                    .generics
                    .iter()
                    .map(|generic| generic.at)
                    .zip(generics.iter().cloned())
                    .collect(),
            ),
            ..Default::default()
        },
        ..super::Env::new(
            program,
            unit,
            &unit.declarations[declaration],
            &signature,
            found,
        )
        .with_test_candidates(test_candidates)
    };
    let mut typer = Typer::from_env(env, found.selecting, &mut diagnostics);
    // The instance's own locals, which its arguments read: each has a
    // value where a call reads it (EXPR-3).
    typer.use_instance_locals(body.locals.clone());
    let selection_env = std::rc::Rc::clone(&typer.env);
    let mut retagged = HashSet::new();
    let mut changed_results = Vec::new();
    hir::walk_statements_mut(&mut body.statements, &mut |expression| {
        // A source read of the provisional result can be obsolete.
        // Replace it with the selected call in the actual place's form.
        let source_read = match &expression.kind {
            ExprKind::OrNull { result, .. } | ExprKind::Raised { result, .. } => {
                Some(result.as_ref())
            }
            ExprKind::NullRead { value, .. } => Some(value.as_ref()),
            _ => None,
        };
        let source = source_read.unwrap_or(expression);
        let ExprKind::Call {
            callee: Callee::Unread | Callee::DeferredValue,
            arguments,
            ..
        } = &source.kind
        else {
            return;
        };
        // The last put at the place: the reading of it that stands.
        let Some(call) = calls.iter().rfind(|call| call.at == source.at) else {
            return;
        };
        if source_read.is_some() && (source.at != expression.at || call.result_read.is_none()) {
            return;
        }
        let values: Vec<Expr> = arguments
            .iter()
            .map(|argument| argument.value.clone())
            .collect();
        let AtInstance::Selected(chosen, given) =
            typer.select_at_instance(call, selection_env.instance(), packs, Some(values))
        else {
            return;
        };
        let operator_generics = call
            .operator_generics
            .iter()
            .map(|argument| crate::instance::placed(argument, &map))
            .collect();
        let before = typer.results.diagnostics.len();
        let (kind, ty) = typer.called(
            call.operator,
            *chosen,
            given,
            operator_generics,
            (call.form, call.name),
        );
        let selected = Expr {
            kind,
            ty,
            at: expression.at,
            category: expression.category,
            widened: false,
        };
        let selected = typer.fit_selected_result(call, selected, |ty| substitute_within(ty, &map));
        if call.result.is_some()
            && expression.ty != selected.ty
            && typer.results.diagnostics.len() == before
        {
            changed_results.push(call.at);
        }
        *expression = selected;
        after(expression);
        if let Some(test) = call.tag_test
            && !test.keeps_result_type
            && let Some(local) = test.local
            && matches!(expression.ty, Type::Result { .. })
            && typer.flow.locals()[local].ty != expression.ty
        {
            // EXPR-3 and ERR-3: a tag-only local takes the selected
            // result type from its initializer.
            typer.flow.settle_type(local, expression.ty.clone());
            retagged.insert(local);
        }
    });
    if !retagged.is_empty() {
        hir::walk_statements_mut(&mut body.statements, &mut |expression| {
            if let ExprKind::Local(local) | ExprKind::Narrowed(local) = expression.kind
                && retagged.contains(&local)
            {
                expression.ty = typer.flow.locals()[local].ty.clone();
            }
        });
    }
    body.locals = typer.flow.take_locals();
    changed_results
}

/// How one candidate's pack literals settled at the current literal precision.
#[derive(Default)]
struct PackLiteralFit {
    /// A literal and two admitted types, where the readings are ambiguous.
    ambiguous: Option<AmbiguousLiteral>,
    /// A literal fits no admitted type at this precision.
    misfit: bool,
}

/// EXPR-9, GEN-3: a literal a candidate admits as two types. The
/// written operand is kept for the report's suggestion.
pub(super) struct AmbiguousLiteral {
    /// The typed literal, where the report is placed.
    pub(super) at: Location,
    /// The literal as written, when the argument was read from source.
    pub(super) source: Option<Site>,
    /// The two admitted types, in reading order.
    pub(super) types: Vec<Type>,
}

/// A literal a dependent pack captures, read by its candidate's sets
/// ([`Typer::fit_pack_literals`]).
struct PackLiteral {
    /// Its pack's position in the candidate's type packs.
    slot: usize,
    /// Its entry in that pack.
    entry: usize,
    /// The generic parameter of its pack.
    generic: usize,
    /// The generic parameter of its designated callback's reflected pack.
    reflected: Option<usize>,
    /// Its position among the call's arguments.
    position: usize,
}

/// What the search over a candidate's pack literals reads.
struct PackLiteralSearch<'s> {
    module: usize,
    declaration: usize,
    signature: &'s Signature,
    generics: &'s [Argument],
    sets: &'s [super::requirements::EachMemberSet],
    map: &'s [(Location, &'s Argument)],
    own: &'s [Location],
    literals: &'s [PackLiteral],
    given: &'s [Given],
    /// Each literal's own reading, a list, in the order of `literals`.
    own_readings: &'s [Type],
    /// Whether this pass admits integer literals where an f64 is expected.
    widening: bool,
}

/// The known types each set that holds of a literal's key states for
/// its member, in the order of the sets, each with whether it also has a
/// type naming another unread literal, marked at one of `unread`. A type
/// naming the member's own entry, marked at `own`, inside another,
/// `dict<str, As[a]>` for `As[a]`, is no type it can be, and is left out.
/// A set holding the member itself, `As[k] in {As[k], ...}`, admits every
/// type and constrains nothing. `None` where a set cannot be read: a type
/// in it stays unknown, or the pack its quantifier visits is not bound.
fn stated_member_types(
    search: &PackLiteralSearch<'_>,
    type_packs: &[hir::TypePackArgument],
    index: usize,
    own: Location,
    unread: &[Location],
) -> Option<Vec<(Vec<Type>, bool)>> {
    let literal = &search.literals[index];
    let pack_at = search.signature.generics[literal.generic].at;
    let key = type_packs[literal.slot]
        .keys
        .get(literal.entry)
        .and_then(super::forwarded_packs::pack_key_argument)?;
    let Argument::Constant(Constant {
        value: key_value, ..
    }) = &key
    else {
        return None;
    };
    let types = PackTypes::new(&search.signature.generics, type_packs);
    let mut stated = Vec::new();
    'sets: for set in search.sets.iter().filter(|set| set.pack == pack_at) {
        // GEN-10: the set holds of the keys its quantifier visits, those
        // of the pack it names, which may be another pack.
        let visited = set.visited.and_then(|at| {
            search
                .signature
                .generics
                .iter()
                .position(|generic| generic.at == at)
        });
        if visited != Some(literal.generic) {
            let pack = visited
                .and_then(|visited| type_packs.iter().find(|pack| pack.parameter == visited))?;
            if pack.member(key_value).is_none() {
                continue;
            }
        }
        let mut known = Vec::new();
        let mut waits = false;
        for ty in &set.types {
            let ty = substitute_within(ty, &[(set.key, &key)]);
            let ty = placed(types.project(&ty, search.map).ok()?, search.own);
            match ty {
                Type::Parameter { at, .. } if at == own => continue 'sets,
                _ if crate::declared::mentions(&ty, &[own]) => {}
                // A type the literal's form cannot be is not waited for.
                _ if crate::declared::mentions(&ty, unread) => {
                    waits |= search.given[literal.position]
                        .node
                        .as_ref()
                        .is_some_and(|node| form_admits(node, &ty));
                }
                _ if whole(&ty) => known.push(ty),
                _ => return None,
            }
        }
        stated.push((known, waits));
    }
    Some(stated)
}

/// Whether a literal written as `node` may be a value of a type of the
/// form of `ty`, by its brackets alone (EXPR-8, EXPR-9): brackets are a
/// sequence, which is a dictionary only of pairs; `{a,}` is a set; a
/// keyed brace is a dictionary or a struct; parentheses are a tuple.
/// Only what the form rules out is false.
fn form_admits(node: &SourceUse, ty: &Type) -> bool {
    let node = node.ungrouped();
    let ty = not_null(Some(ty)).unwrap_or(ty);
    let collection = matches!(
        ty,
        Type::List { .. } | Type::Set(_) | Type::Dict { .. } | Type::Tuple(_)
    );
    match node.view().aggregate() {
        Some(Aggregate::Sequence) => match ty {
            Type::Dict { .. } => {
                node.empty_collection() || node.view().entries().any(|entry| entry.pair())
            }
            Type::Tuple(_) => false,
            Type::Scalar(scalar) if *scalar != Scalar::Any => false,
            _ => true,
        },
        Some(Aggregate::Braces) if !node.view().keyed() => {
            matches!(ty, Type::Set(_)) || !collection
        }
        Some(Aggregate::Braces) => matches!(ty, Type::Dict { .. }) || !collection,
        Some(Aggregate::Product) => matches!(ty, Type::Tuple(_)) || !collection,
        _ => true,
    }
}

/// What the sets say of one unread literal ([`Typer::fit_pack_literals`]).
enum LiteralTypes {
    /// No set constrains it, or one cannot be read: it keeps its own reading.
    Free,
    /// Every type its sets admit is known: those it is a value of.
    Known(Vec<Type>),
    /// Some type waits on another literal: the known ones it is a value of.
    Waiting(Vec<Type>),
}

/// The complete readings that hold, at most two, whether the construct's
/// allowance was spent before the search ended, and the partial readings
/// already followed.
#[derive(Default)]
struct Found {
    readings: Vec<Vec<Type>>,
    spent: bool,
    /// A possible reading was ruled out by another requirement, not by its type.
    condition_failed: bool,
    /// Each partial reading followed, written out: which literals are
    /// read, and as what.
    visited: HashSet<String>,
    /// Whether each literal, by its index, is a value of each type tried,
    /// written out.
    fits: HashMap<(usize, String), bool>,
}

impl Given {
    /// Only actual calls can be committed, replayed or read as symbols.
    /// A GEN-6 witness stops at candidate admission.
    pub(super) fn source(&self) -> &SourceUse {
        self.node.as_ref().expect("a written operator argument")
    }

    /// Move the written operand into a fresh scalar or temporal reading.
    pub(super) fn into_source(self) -> SourceUse {
        self.node.expect("a written operator argument")
    }

    fn operand<'p>(&self, program: &'p Program) -> Option<super::Written<'p>> {
        let node = self.node.as_ref()?;
        Some(program.operand_use(node.owner, node.used))
    }

    fn reads_child(&self) -> bool {
        !self.by_place
            && self.explicit.is_none()
            && matches!(
                self.value.kind,
                ExprKind::CheckedChild { result: false, .. }
            )
    }

    /// The type the candidate sees. For example an explicit `i64?`
    /// stays nullable even when its argument is an `i64` value.
    pub(super) fn ty(&self) -> &Type {
        if self.by_place {
            &self.value.ty
        } else {
            self.explicit.as_ref().unwrap_or(&self.value.ty)
        }
    }

    /// An argument that contributes a type when resolving a bare callback.
    pub(super) fn inference_type(&self) -> &Type {
        if self.type_evidence {
            self.explicit.as_ref().unwrap_or(self.ty())
        } else {
            &Type::Unknown
        }
    }

    /// An operand of a symbol, which is read before the symbol's
    /// candidates are: in the place `position`, with the value it has.
    pub(super) fn read(position: usize, node: SourceUse, value: Expr) -> Given {
        Given {
            node: Some(node),
            ..Self::witness(Key::Position(position), value)
        }
    }

    /// GEN-6: a local with the supplied type and no source expression.
    pub(super) fn witness(key: Key, value: Expr) -> Given {
        Given {
            key,
            node: None,
            by_place: false,
            by_function: false,
            type_evidence: true,
            dependent_callback: None,
            value,
            explicit: None,
            retried: false,
            spelled: None,
        }
    }
}

impl Key {
    /// The name written in either argument list.
    pub(super) fn name(&self) -> Option<&str> {
        match self {
            Self::Position(_) | Self::ForwardedPosition(_) => None,
            Self::Name(name)
            | Self::Callback(name)
            | Self::Brace(name)
            | Self::Configuration(name)
            | Self::Generic(name) => Some(name),
        }
    }

    /// True for an entry in the call's braces (EXPR-10).
    fn braced(&self) -> bool {
        matches!(self, Self::Brace(_) | Self::Configuration(_))
    }

    /// The index of this option in a signature's generic value parameters.
    pub(super) fn generic_parameter(&self, signature: &Signature) -> Option<usize> {
        let Self::Generic(name) = self else {
            return None;
        };
        signature.generics.iter().position(|generic| {
            matches!(generic.kind, GenericKind::Value(_)) && generic.name == *name
        })
    }

    /// The index of a public parameter, if this entry names one.
    pub(super) fn public_parameter(&self, signature: &Signature) -> Option<usize> {
        match self {
            Self::Callback(_) | Self::Generic(_) => None,
            Self::ForwardedPosition(index) => *index,
            Self::Position(position) => signature
                .positional_parameters()
                .nth(*position)
                .map(|(index, _)| index),
            Self::Name(name) | Self::Brace(name) | Self::Configuration(name) => {
                let configuration = matches!(self, Self::Configuration(_));
                signature.parameters.iter().position(|parameter| {
                    parameter.configuration == configuration
                        && parameter.pack.is_none()
                        && parameter.name == *name
                })
            }
        }
    }

    /// A braced entry prefers a configuration parameter of this candidate
    /// (EXPR-10). Otherwise a public name maps to its candidate slot, and
    /// a candidate-only option uses its own name (GEN-6).
    pub(super) fn named_candidate_parameter(
        &self,
        signature: &Signature,
        public: &Signature,
        mapping: &[usize],
    ) -> Option<usize> {
        let name = match self {
            Self::Name(name) | Self::Brace(name) | Self::Configuration(name) => name,
            _ => return None,
        };
        if matches!(self, Self::Configuration(_))
            && let Some(index) = signature
                .parameters
                .iter()
                .position(|parameter| parameter.configuration && parameter.name == *name)
        {
            return Some(index);
        }
        let matches = |parameter: &crate::types::Parameter| {
            !parameter.configuration && parameter.pack.is_none() && parameter.name == *name
        };
        public
            .parameters
            .iter()
            .position(matches)
            .map(|index| mapping[index])
            .or_else(|| {
                signature
                    .parameters
                    .iter()
                    .enumerate()
                    .find(|(index, option)| !mapping.contains(index) && matches(option))
                    .map(|(index, _)| index)
            })
    }
}

/// Whether a candidate admits a call.
#[derive(Clone, Copy, PartialEq)]
enum Admits {
    Yes,
    /// A type or named-operator condition does not hold. It does not
    /// settle literal precision (EXPR-5, GEN-5).
    No,
    /// A generic value option's or settled quantified reading's condition
    /// does not hold. Its types still settle literal precision.
    Guarded,
    /// It does not take the call's arguments or give the result asked
    /// for: the types do not fit, or the call names an option it does
    /// not declare.
    Misfit,
    /// It cannot be told: a condition of the candidate reads an option
    /// whose value at the call is no constant this pass reads. Where the
    /// call leaves nothing open, what this compiler cannot judge (GEN-3).
    Unknown(Option<Unjudged>),
}

/// What a call asks of a candidate's result (GEN-5: "the requested
/// output before inputs").
pub(super) struct Wanted<'w> {
    /// The type the call's place expects, or the one the call's generic
    /// arguments make of the operator's result.
    pub(super) place: Option<&'w Type>,
    /// The types the operator's own requirement admits for its result,
    /// when it states them and they are known: for
    /// `operator convert<T, V, O>(value: V) -> O
    ///     requires O in {T, result<T, error>}`
    /// called as `convert<f64>(count)`, an `f64` and a
    /// `result<f64, error>`.
    pub(super) among: Option<Vec<Type>>,
    /// True where `place` is the type the call writes for an operator's
    /// result that is its type parameter and nothing more, which a
    /// candidate is given whole (GEN-8; see `infer_from_place`).
    pub(super) explicit_result: bool,
    /// What the call writes for each of the operator's generic parameters,
    /// a pack's types as a tuple (GEN-8b): its requirement may name one that
    /// neither its result nor an input does (GEN-3).
    pub(super) said: Option<&'w [Option<Argument>]>,
    /// The exact signature and options of an explicit operator callback (FN-17).
    pub(super) callback: Option<CallbackRequest<'w>>,
}

/// A callback must have the template's actual types before ranking (FN-17).
pub(super) struct CallbackRequest<'w> {
    /// The operator's compile-time options taken by a candidate that uses them.
    pub(super) values: &'w [CallbackOption<'w>],
    /// A reflected callback can leave these parameters for its caller (FN-8).
    pub(super) reflected: Option<&'w [&'w str]>,
    /// Result shapes that the enclosing call independently established (GEN-3).
    pub(super) result_shapes: &'w [&'w Type],
    /// Enclosing requirements that can be checked with the chosen result (GEN-3).
    pub(super) result_requirements: &'w [ResultRequirement],
    /// Prefer a proven receiver in the first complete reflected trial (GEN-3).
    pub(super) require_receiver_proof: bool,
    /// The original expressions in the enclosing call's dependent pack (GEN-17).
    pub(super) supplied: &'w [(Option<&'w str>, &'w Expr)],
    /// Other known static arguments the receiving declarations query (GEN-18).
    pub(super) law_inputs: &'w [CallbackLawInput],
}

/// IDX-4 (hgl_core) requires a supplied fallback with the dictionary's
/// exact value type. A literal can take its expected type under EXPR-5.
fn exact_dictionary_fallback(signature: &Signature, given: &[Given], bound: &[Place]) -> bool {
    given.iter().zip(bound).any(|(argument, place)| {
        place.parameter() == Some(2)
            && !argument.node.as_ref().is_some_and(written_null)
            && dictionary_fallback_type(argument, &signature.parameters[2].ty)
    })
}

/// A public option that a candidate may take under the same name.
pub(super) struct CallbackOption<'w> {
    /// Its name in the public operator and its candidates.
    pub(super) name: &'w str,
    /// Its value as read for the public operator.
    pub(super) value: &'w Constant,
    /// The resolved type of the operator's value parameter.
    pub(super) ty: Type,
    /// The expression, if available, that gave the public option its value.
    pub(super) source: CallbackOptionSource<'w>,
}

/// Where an explicit callback's public option gets its value (GEN-8).
pub(super) enum CallbackOptionSource<'w> {
    /// A value written at the reference.
    Written(SourceUse),
    /// The operator's default, read in the file that declares it.
    Default {
        node: SourceUse,
        generics: &'w [GenericParameter],
        arguments: &'w [Argument],
    },
    /// A value inferred from the callback's template.
    Resolved,
}

impl CallbackOption<'_> {
    fn fit(&self, typer: &Typer<'_>, expected: &Type) -> Result<ConstantValue, Fault> {
        if let CallbackOptionSource::Written(node) = &self.source {
            return typer.given_constant(node, Some(expected));
        }
        let read = crate::constant::Typed::of(self.value.value.clone(), Some(self.ty.clone()));
        crate::constant::fit(read, Some(expected), typer.env.program).or_else(|fault| {
            // EXPR-5 contextualizes literals in the candidate's type.
            // Read in the definition scope so a named constant keeps its type.
            if let CallbackOptionSource::Default {
                node,
                generics,
                arguments,
            } = &self.source
                && let Ok(value) =
                    typer.instance_default_value(node.view(), expected, (generics, arguments))
                && widens_default_literals(&self.value.value, &value)
            {
                Ok(value)
            } else {
                Err(fault)
            }
        })
    }
}

/// A contextual read may widen an integer literal at any depth (EXPR-5).
/// The constant reader decides whether each expression fits the new type.
/// Other parts keep their resolved values, including an implied enum member
/// whose nominal identity was resolved at the public parameter.
fn widens_default_literals(public: &ConstantValue, fitted: &ConstantValue) -> bool {
    match (public, fitted) {
        (ConstantValue::Int(_), ConstantValue::Float(_)) => true,
        (ConstantValue::List(public), ConstantValue::List(fitted))
        | (ConstantValue::Tuple(public), ConstantValue::Tuple(fitted)) => {
            public.len() == fitted.len()
                && public
                    .iter()
                    .zip(fitted)
                    .all(|(public, fitted)| widens_default_literals(public, fitted))
        }
        _ => public.same(fitted) == Some(true),
    }
}

impl CallbackRequest<'_> {
    fn matches(
        &self,
        signature: &Signature,
        (given, bound): (&[Given], &[Place]),
        result: Option<&Type>,
    ) -> bool {
        let ordinary = signature
            .parameters
            .iter()
            .filter(|parameter| !parameter.configuration)
            .count();
        (self.reflected.is_some()
            || ordinary == given.len()
                && given.iter().zip(bound).all(|(given, place)| {
                    matches!(*place, Place::Parameter(index)
                        if !signature.parameters[index].configuration
                            && agree(given.ty(), &signature.parameters[index].ty))
                }))
            && match (result, &signature.result) {
                (Some(expected), Some(actual)) => {
                    agree(expected, actual)
                        && self.result_shapes.iter().all(|shape| agree(shape, actual))
                }
                (None, None) => true,
                _ => false,
            }
    }

    fn receiver_admits(
        &self,
        typer: &mut Typer<'_>,
        (operator, public): (OperatorRef, &Signature),
        ((module, declaration, taken), generics, packs): (
            Candidate<'_>,
            &[Argument],
            &[hir::TypePackArgument],
        ),
    ) -> bool {
        if self.result_requirements.is_empty() {
            return true;
        }
        // Bind the receiver's packs with the same public callback type
        // as final selection and the original, unsplit argument types.
        let declared = &typer.env.program.modules[module].declarations[declaration];
        let actual =
            operator_callback_type(public, taken, declared.kind.role() == Some(Role::Value));
        let callback = Expr {
            ty: Type::Function(Box::new(actual)),
            kind: ExprKind::StaticCallable(Box::new(Callee::Candidate {
                operator: (operator.module, operator.declaration),
                operator_generics: Vec::new(),
                operator_type_packs: Vec::new(),
                module,
                declaration,
                generics: generics.to_vec(),
                type_packs: packs.to_vec(),
                requirements: Vec::new(),
                test_candidates: typer.env.test_candidates,
            })),
            at: declared.at,
            category: hir::ValueCategory::Value,
            widened: false,
        };
        self.result_requirements.iter().all(|requirement| {
            requirement
                .admits(typer, &callback, self.supplied, self.law_inputs)
                .unwrap_or(!self.require_receiver_proof)
        })
    }
}

/// An already typed static argument can keep its body and captures when
/// the candidate gives the same complete function context (FN-17, GEN-7).
fn keeps_function_read(value: &Expr, template: &FunctionType) -> bool {
    let Type::Function(actual) = &value.ty else {
        return false;
    };
    matches!(value.kind, ExprKind::StaticCallable(_))
        && whole(&value.ty)
        && template.value == actual.value
        && template.parameters.iter().all(|input| whole(input.ty()))
        && template.result.as_ref().is_none_or(whole)
        && matches_template(template, actual)
}

/// What an argument of a call is given to in a candidate.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Place {
    /// The parameter at this position of the candidate's.
    Parameter(usize),
    /// The parameter and position in a pack (FN-8, GEN-10).
    Pack(usize, usize),
    /// The generic value parameter at this position of the candidate's
    /// generic parameters: an option that selects (GEN-6).
    Generic(usize),
    /// An operator-wide generic value, already checked and used for
    /// the requested type, which this candidate does not redeclare.
    OperatorGeneric,
}

impl Place {
    /// The fixed or packed value parameter this argument is given to.
    pub(super) fn parameter(self) -> Option<usize> {
        match self {
            Self::Parameter(index) | Self::Pack(index, _) => Some(index),
            Self::Generic(_) | Self::OperatorGeneric => None,
        }
    }
}

/// GEN-5: whether two admitted candidates take the same parameter
/// types, the condition under which a call's phase prefers one. Each
/// generic candidate declares its own variables, so two candidates
/// written `...As` differ as declared; they are the same where each
/// parameter the operator declares, supplied or omitted, takes the same
/// type and each pack takes the same element types, an empty pack
/// included. An option only a candidate declares, even one two candidates
/// share by name, is its own (GEN-6) and is not compared. Types that
/// differ as written are the same where a temporal candidate's is the
/// other's as the value lifting passes for it (FN-12), so that the
/// connection selects it before the value candidate it could only lift
/// (FN-4). Two that are equal as written stay the same: a bare `T` binds
/// an atomic connection's own type on both sides.
fn same_parameter_types(
    public: &Signature,
    (left, left_role): (&Chosen, Option<Role>),
    (right, right_role): (&Chosen, Option<Role>),
) -> bool {
    /// What one parameter takes at this call: its pack kind and one type
    /// for each argument it takes, those of a heterogeneous pack as the
    /// call gave them (GEN-10) and those of a homogeneous one its element
    /// type at the bound cardinality, so the two compare equal where they
    /// take the same types. A pack the call leaves empty keeps its
    /// declared element type, which another candidate's variable never
    /// equals.
    fn taken(chosen: &Chosen, slot: usize) -> (Option<Pack>, Vec<Type>) {
        let parameter = &chosen.taken.parameters[slot];
        let instantiated = type_pack(parameter, &chosen.taken.generics).and_then(|generic| {
            chosen
                .type_packs
                .iter()
                .find(|pack| pack.parameter == generic)
        });
        let types = match (instantiated, parameter.pack) {
            (Some(pack), _) => pack.types.clone(),
            (None, Some(_)) => {
                let count = chosen
                    .bound
                    .iter()
                    .filter(|place| matches!(place, Place::Pack(at, _) if *at == slot))
                    .count();
                vec![parameter.ty.clone(); count.max(1)]
            }
            (None, None) => vec![parameter.ty.clone()],
        };
        let types = types.into_iter().map(|ty| called(chosen, ty)).collect();
        (parameter.pack, types)
    }
    /// A function's type as the call has it, any other type as it is. Its
    /// kind is no part of it (GEN-5o, condition 5; GEN-6j). A pack it names,
    /// `fn(...{Ps})`, is the candidate's own variable, so the inputs the
    /// call gave the pack stand in its place (GEN-17). A pack whose rest an
    /// enclosing pack supplies is known by that one, and one the call has
    /// not settled stays the candidate's own.
    fn called(chosen: &Chosen, ty: Type) -> Type {
        let Type::Function(mut function) = ty else {
            return ty;
        };
        function.value = false;
        let settled = function.named_pack.as_ref().and_then(|named| {
            chosen
                .type_packs
                .iter()
                .find(|pack| chosen.taken.generics[pack.parameter].at == named.at)
        });
        if let Some(pack) = settled {
            let inputs = pack.types.iter().zip(&pack.keys);
            function
                .parameters
                .extend(inputs.map(|(ty, key)| FunctionParameter::Fixed {
                    name: match key {
                        hir::PackKey::Name(name) => Some(name.clone()),
                        hir::PackKey::Position(_) => None,
                    },
                    ty: ty.clone(),
                }));
            function.named_pack = pack.forwarded_from.map(|at| ReflectedPack {
                at,
                name: String::new(),
                bounds: (0, None),
            });
        }
        Type::Function(function)
    }
    /// The value a candidate of `role` is passed for a parameter of `ty`.
    fn passed(ty: &Type, role: Option<Role>) -> Type {
        match ty {
            _ if role != Some(Role::Temporal) => ty.clone(),
            // FN-17b, condition 1: a value function lifted there has each
            // type as lifting passes it.
            Type::Function(function) => {
                let mut function = function.clone();
                for input in &mut function.parameters {
                    *input.ty_mut() = lifted_value(input.ty());
                }
                function.result = function.result.as_ref().map(lifted_value);
                Type::Function(function)
            }
            _ => lifted_value(ty),
        }
    }
    // Each operator parameter, with the candidate parameter that takes it
    // (GEN-6): `zip` pairs the two candidates' slots for the same one.
    public
        .candidate_parameters(&left.taken)
        .zip(public.candidate_parameters(&right.taken))
        .all(|slots| match slots {
            (Some(l), Some(r)) => {
                let (left_pack, left_types) = taken(left, l);
                let (right_pack, right_types) = taken(right, r);
                left_pack == right_pack
                    && left_types.len() == right_types.len()
                    && left_types
                        .iter()
                        .zip(&right_types)
                        .all(|(l, r)| l == r || passed(l, left_role) == passed(r, right_role))
            }
            _ => true,
        })
}

/// A candidate's type packs, and the parameter of it that each argument of a
/// call is given to, in the order they are written.
pub(super) type PackPlaces<'a> = (&'a [hir::TypePackArgument], &'a [Place]);

/// GEN-3, GEN-10: adds to `packs` the type pack that each variadic
/// parameter of the operator, `items: ...Ts` or `named: ...{Ps}`, takes
/// from a call, so that the operator's `requires` is told of it. A
/// candidate has a pack where its operator has one (GEN-6a), so each
/// argument is of the type the candidate takes it as, with its name or
/// position (GEN-17). A pack that a tuple captures is left as it is, and
/// one with a type not known is left out, so that a requirement that reads
/// it is not told.
fn add_value_packs(
    public: &Signature,
    (taken, (type_packs, bound)): (&Signature, PackPlaces<'_>),
    given: &[Given],
    packs: &mut Vec<hir::TypePackArgument>,
) {
    let parameters = public
        .parameters
        .iter()
        .zip(public.candidate_parameters(taken));
    for (parameter, slot) in parameters {
        let Some(generic) = type_pack(parameter, &public.generics) else {
            continue;
        };
        if slot.is_none() || packs.iter().any(|pack| pack.parameter == generic) {
            continue;
        }
        let entries: Option<Vec<_>> = given
            .iter()
            .zip(bound)
            .filter(|(_, place)| place.parameter() == slot)
            .enumerate()
            .map(|(position, (argument, &place))| {
                // GEN-2b, GEN-8b: what the call writes of the pack fixes
                // the entry, however wide the candidate takes it.
                let ty = (argument.spelled.as_ref())
                    .or_else(|| parameter_type(taken, type_packs, place))
                    .filter(|ty| whole(ty))?;
                let key = argument
                    .key
                    .name()
                    .map_or(hir::PackKey::Position(position), |name| {
                        hir::PackKey::Name(name.to_string())
                    });
                Some((key, ty.clone()))
            })
            .collect();
        if let Some(entries) = entries {
            packs.push(hir::TypePackArgument::keyed(generic, entries));
        }
    }
    packs.sort_by_key(|pack| pack.parameter);
}

/// The type of one argument of the instantiated signature, including
/// the corresponding type from a heterogeneous pack (GEN-10).
fn parameter_type<'a>(
    signature: &'a Signature,
    packs: &'a [hir::TypePackArgument],
    place: Place,
) -> Option<&'a Type> {
    let parameter = &signature.parameters[place.parameter()?];
    if let Place::Pack(_, position) = place
        && let Some(generic) = type_pack(parameter, &signature.generics)
    {
        return packs
            .iter()
            .find(|pack| pack.parameter == generic)?
            .types
            .get(position);
    }
    Some(&parameter.ty)
}

/// What each argument of a call is given to in a candidate, in the
/// order the arguments are written; `None` when the candidate does not
/// take them.
///
/// GEN-6: "An operator declares the parameters every candidate takes. A
/// candidate's shape honors them ... and it may declare further options
/// of its own". So a candidate's first parameters are the operator's,
/// place for place, and are named as the operator names them (EXPR-2);
/// those after are its options, by its own names. An argument with no
/// name is given to the parameter in its position. GEN-8: "A name binds
/// the callee's generic value parameter of that name, or else its
/// parameter of that name."
pub(super) fn bound<'g>(
    signature: &Signature,
    public: &Signature,
    given: impl IntoIterator<Item = &'g Given>,
    dependent: Option<usize>,
) -> Option<Vec<Place>> {
    let mapping: Vec<_> = public
        .candidate_parameters(signature)
        .collect::<Option<_>>()?;
    let mut taken = vec![false; signature.parameters.len()];
    let mut named = vec![false; signature.generics.len()];
    let mut captured = vec![0; signature.parameters.len()];
    let positional_pack = signature
        .parameters
        .iter()
        .position(|p| p.pack == Some(Pack::Positional));
    let named_pack = signature
        .parameters
        .iter()
        .position(|p| p.pack == Some(Pack::Named));
    let positional: Vec<_> = signature
        .positional_parameters()
        .map(|(index, _)| index)
        .collect();
    // FN-18: past the operator's own, a position is the callback's.
    let fixed = public.positional_parameters().count();
    let given = given.into_iter();
    let mut places = Vec::with_capacity(given.size_hint().0);
    for given in given {
        let place = match &given.key {
            Key::Position(position) => match positional
                .get(*position)
                .filter(|_| dependent.is_none() || *position < fixed)
            {
                Some(&index) => Place::Parameter(index),
                None => {
                    let index = positional_pack.or(dependent)?;
                    Place::Pack(index, captured[index])
                }
            },
            Key::ForwardedPosition(Some(index)) => Place::Parameter(mapping[*index]),
            Key::ForwardedPosition(None) => {
                if let Some(&index) = positional
                    .iter()
                    .find(|&&index| dependent.is_none() && !taken[index])
                {
                    Place::Parameter(index)
                } else {
                    let index = positional_pack.or(dependent)?;
                    Place::Pack(index, captured[index])
                }
            }
            Key::Configuration(_) => Place::Parameter(
                given
                    .key
                    .named_candidate_parameter(signature, public, &mapping)?,
            ),
            Key::Generic(_) => {
                if let Some(index) = given.key.generic_parameter(signature) {
                    Place::Generic(index)
                } else if given.key.generic_parameter(public).is_some() {
                    Place::OperatorGeneric
                } else {
                    return None;
                }
            }
            Key::Name(_) | Key::Callback(_) | Key::Brace(_) => {
                if let Some(index) = given
                    .key
                    .named_candidate_parameter(signature, public, &mapping)
                {
                    Place::Parameter(index)
                } else {
                    let index = named_pack?;
                    Place::Pack(index, captured[index])
                }
            }
        };
        // FN-8: a pack can be given more than one argument.
        let slot = match place {
            Place::Parameter(index) => taken.get_mut(index)?,
            Place::Generic(index) => named.get_mut(index)?,
            Place::OperatorGeneric => {
                places.push(place);
                continue;
            }
            Place::Pack(index, _) => {
                captured[index] += 1;
                places.push(place);
                continue;
            }
        };
        if *slot {
            return None;
        }
        *slot = true;
        places.push(place);
    }
    Some(places)
}

/// A candidate a call admits.
pub(super) struct Chosen<'s> {
    /// The position of its module in `Program::modules`.
    pub(super) module: usize,
    /// Its position in that module's `declarations`.
    pub(super) declaration: usize,
    /// Its signature as it is declared, generic parameters and all.
    declared: &'s Signature,
    /// A complete fallible place taking this implementation's guaranteed success.
    success: Option<Type>,
    /// Its signature as this call takes it: what its generic
    /// parameters stand for put in place.
    taken: std::borrow::Cow<'s, Signature>,
    /// What each of its generic parameters stands for at this call.
    pub(super) generics: Vec<Argument>,
    /// The ordered types of each heterogeneous pack (GEN-10).
    pub(super) type_packs: Vec<hir::TypePackArgument>,
    /// Candidate slots in written argument order.
    bound: Vec<Place>,
    /// The concrete named pack of a static callback, when it has one.
    callbacks: Vec<(usize, hir::TypePackArgument)>,
    /// The trial's bare callback reads. Only the admitted candidate supplies them.
    dependent_callbacks: Vec<(usize, Expr)>,
    /// Observations made while reading those same callbacks (FN-17).
    callback_reports: Vec<Event>,
    /// The dependent callback slot and the inputs inferred in this trial (GEN-5m).
    inferred_inputs: Option<Box<InferredInputs>>,
    /// Public defaults and generics as resolved with this candidate's callback.
    public_generics: Option<Vec<Argument>>,
    /// The public reflection's keys and prefix from that same callback trial.
    public_type_packs: Vec<hir::TypePackArgument>,
    /// Number of result operands this arrangement takes as payloads (ERR-15).
    result_reads: usize,
    /// List readings that took precedence over a viable set (GEN-5, WRITE-7).
    sequence_warnings: Vec<Diagnostic>,
    /// Slots where the candidate's reading retains an unwritten callback result.
    valued_anonymous_parameters: Vec<usize>,
    /// Equally preferred choices of which operands to read (ERR-15).
    pub(super) ambiguous_reads: bool,
    /// A literal the candidate's `requires` admits as more than one
    /// type, and those types (EXPR-9, GEN-3).
    pub(super) ambiguous_literal: Option<AmbiguousLiteral>,
    /// What is known of the defaults this call takes with the candidate.
    default: defaults::TakenDefault,
    /// A nullable place supplied an unresolved bare success type for
    /// ranking. A named call cannot use that type to settle the result.
    pub(super) nullable_result_fallback: bool,
    /// The call to select again after its generic operand types are known (GEN-7).
    selecting: Option<Box<Selecting>>,
    /// Set for a candidate this compiler cannot tell to admit the call,
    /// though the call leaves nothing in its `requires` open (GEN-3).
    unjudged: Option<Unjudged>,
}

impl Chosen<'_> {
    /// The result of the candidate as this call takes it.
    pub(super) fn result(&self) -> Option<&Type> {
        self.taken.result.as_ref()
    }

    /// The resolved signature of this operator candidate.
    pub(super) fn signature(&self) -> &Signature {
        &self.taken
    }
}

/// A candidate as a call takes it: itself where it has no generic
/// parameter, and otherwise with each resolved (GEN-2) and put in
/// place. `None` when the call does not say what one of them is, or
/// does not fit the candidate's parameters at all.
///
/// GEN-5: "Match candidates against the requested output before
/// inputs". GEN-12: "A prior binding constrains every later occurrence
/// in declared parameter order." An argument whose type is not known
/// all the way down, `null`, `.member` or `[]`, says nothing.
///
/// `defaults` gives the constant a generic value parameter's default
/// comes to, with what is found for the others, and whether it fails for
/// the call (GEN-2). The typer reads the constants the call supplies
/// or takes from an operator default (GEN-8).
/// `converting` supplies the typer in the pass that tries the forms a
/// parameter can take of an argument (ERR-12, ERR-15).
#[allow(clippy::type_complexity)]
fn instance<'s>(
    typer: &Typer<'_>,
    signature: &'s Signature,
    (module, declaration): (usize, &Declaration),
    (given, bound): (&[Given], &[Place]),
    wanted: &Wanted,
    (widens, defaults, converting): (
        &dyn Fn(&Type, &Type) -> bool,
        &dyn Fn(&GenericParameter, &[Option<Argument>]) -> Option<(Constant, bool)>,
        Option<(
            &Typer<'_>,
            ArgumentForms,
            (&[bool], &[bool]),
            &dyn Fn(&GenericParameter, &Type) -> bool,
        )>,
    ),
    choose: &mut dyn FnMut([Option<ResultBinding>; 3]) -> ResultBinding,
) -> Option<(
    std::borrow::Cow<'s, Signature>,
    Vec<Argument>,
    Vec<hir::TypePackArgument>,
    Vec<usize>,
    bool,
)> {
    let generics = &signature.generics;
    if generics.is_empty() {
        return Some((
            std::borrow::Cow::Borrowed(signature),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            false,
        ));
    }
    let (mut found, type_packs, nullable_result_fallback) = candidate_bindings(
        typer,
        signature,
        (module, declaration),
        (given, bound),
        wanted,
        (widens, converting),
        choose,
    )?;
    let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
    let mut defaulted = Vec::new();
    for (index, generic) in generics.iter().enumerate() {
        if found[index].is_some() || !matches!(generic.kind, GenericKind::Value(_)) {
            continue;
        }
        if let Some((default, fails)) = defaults(generic, &found) {
            if fails
                && let Some(bound) =
                    typer.bound_for_default(declaration, generics, index, (&found, &defaulted))
            {
                found[index] = Some(bound);
                continue;
            }
            // GEN-2d: a type fitted against one that fails has no size to
            // miss, so the candidate is not passed over for it.
            found[index] = Some(if fails {
                Argument::Constant(unsaid())
            } else {
                defaulted_argument(typer.env.program, default, index, &own, &found)?
            });
            defaulted.push(index);
        }
    }
    let mut resolved: Vec<Argument> = found.into_iter().collect::<Option<_>>()?;
    if let Some(callback) = &wanted.callback {
        fit_callback_values(typer, generics, &own, callback, &mut resolved)?;
    }
    let map: Vec<(Location, &Argument)> = own.iter().copied().zip(&resolved).collect();
    let pack_types = PackTypes::new(generics, &type_packs);
    let mut taken = signature.clone();
    for parameter in &mut taken.parameters {
        if type_pack(parameter, generics).is_none() {
            parameter.ty = placed(pack_types.project(&parameter.ty, &map).ok()?, &own);
        }
    }
    // A generic value parameter's type may name another generic
    // parameter: the `T` of `<T, const fallback: T>`.
    for generic in &mut taken.generics {
        if let GenericKind::Value(ty) = &mut generic.kind {
            *ty = placed(substitute_within(ty, &map), &own);
        }
    }
    // GEN-2b, GEN-5: a candidate is admitted only where what the call's
    // types say a value parameter is has the type it declares. A value the
    // call writes, or a default, is held to that type where it is read.
    for (index, generic) in taken.generics.iter().enumerate() {
        let written = bound.contains(&Place::Generic(index))
            || defaulted.contains(&index)
            || wanted.callback.as_ref().is_some_and(|callback| {
                callback
                    .values
                    .iter()
                    .any(|value| value.name == generic.name)
            });
        if !written
            && let GenericKind::Value(expected) = &generic.kind
            && let Argument::Constant(value) = &resolved[index]
        {
            let slot = given
                .iter()
                .zip(bound)
                .find_map(|(given, place)| match place {
                    Place::Parameter(slot) => typer.slot_type(
                        generic.at,
                        &signature.parameters[*slot].ty,
                        &given.value.ty,
                    ),
                    _ => None,
                });
            if typer.unfit_inferred(&value.value, slot, expected).is_some() {
                return None;
            }
        }
    }
    taken.result = taken
        .result
        .as_ref()
        .map(|result| pack_types.project(result, &map).map(|ty| placed(ty, &own)))
        .transpose()
        .ok()?;
    Some((
        std::borrow::Cow::Owned(taken),
        resolved,
        type_packs,
        defaulted,
        nullable_result_fallback,
    ))
}

/// Puts the value a callback request names for a generic value parameter in
/// its place, fitted against the type the candidate gives that parameter.
/// `None` when one does not fit.
fn fit_callback_values(
    typer: &Typer<'_>,
    generics: &[GenericParameter],
    own: &[Location],
    callback: &CallbackRequest<'_>,
    resolved: &mut [Argument],
) -> Option<()> {
    let map: Vec<_> = own.iter().copied().zip(&*resolved).collect();
    let mut fitted = Vec::new();
    for (index, generic) in generics.iter().enumerate() {
        let GenericKind::Value(ty) = &generic.kind else {
            continue;
        };
        let Some(option) = callback
            .values
            .iter()
            .find(|option| option.name == generic.name)
        else {
            continue;
        };
        let expected = placed(substitute_within(ty, &map), own);
        let value = option.fit(typer, &expected).ok()?;
        fitted.push((
            index,
            Constant {
                text: option.value.text.clone(),
                value,
            },
        ));
    }
    for (index, value) in fitted {
        resolved[index] = Argument::Constant(value);
    }
    Some(())
}

/// The one destination that core's two permitted enum results share.
fn enum_conversion_destination<'a>(one: &'a Type, two: &'a Type) -> Option<&'a Type> {
    match (one, two) {
        (destination, Type::Result { value, error })
        | (Type::Result { value, error }, destination)
            if **error == Type::Error
                && destination == value.as_ref()
                && matches!(
                    destination,
                    Type::Named {
                        kind: NamedKind::Enum,
                        ..
                    } | Type::Parameter { .. }
                        | Type::PackMember { .. }
                ) =>
        {
            Some(destination)
        }
        _ => None,
    }
}

/// Infer a candidate's generic parameters from the requested result and
/// the arguments known so far. Unresolved parameters can still provide
/// the known parts of a function template (FN-17, GEN-2, GEN-6).
#[allow(clippy::type_complexity)]
fn candidate_bindings(
    typer: &Typer<'_>,
    signature: &Signature,
    (module, declaration): (usize, &Declaration),
    (given, bound): (&[Given], &[Place]),
    wanted: &Wanted,
    (widens, converting): (
        &dyn Fn(&Type, &Type) -> bool,
        Option<(
            &Typer<'_>,
            ArgumentForms,
            (&[bool], &[bool]),
            &dyn Fn(&GenericParameter, &Type) -> bool,
        )>,
    ),
    choose: &mut dyn FnMut([Option<ResultBinding>; 3]) -> ResultBinding,
) -> Option<(Vec<Option<Argument>>, Vec<hir::TypePackArgument>, bool)> {
    let generics = &signature.generics;
    let value_candidate = declaration.kind.role() == Some(Role::Value);
    let mut found: Vec<Option<Argument>> = vec![None; generics.len()];
    if let Some(callback) = &wanted.callback {
        for (index, generic) in generics.iter().enumerate() {
            if matches!(generic.kind, GenericKind::Value(_))
                && let Some(option) = callback
                    .values
                    .iter()
                    .find(|option| option.name == generic.name)
            {
                found[index] = Some(Argument::Constant(option.value.clone()));
            }
        }
    }
    // GEN-2: what the call writes decides first. A generic value
    // parameter it gives by name is that, whatever an argument's type
    // would say of it: `pick(pair, N: 3)` for `value: list<i64, N>` asks
    // for a list of three, and a list of two is then no argument for it.
    for (position, place) in bound.iter().enumerate() {
        if let Place::Generic(index) = *place {
            let given = &given[position];
            // EXPR-5: a value of the option's type, as this candidate
            // declares it: `scale: 1` is the `f64` one.
            let expected = match &generics[index].kind {
                GenericKind::Value(ty) if !names_parameter(ty) => Some(ty),
                _ => None,
            };
            let Some(node) = &given.node else { continue };
            let value = typer
                .given_constant(node, expected)
                .unwrap_or(ConstantValue::Unknown);
            found[index] = Some(Argument::Constant(Constant {
                text: constant_text(node),
                value,
            }));
        }
    }
    // OPS-4, OPS-7: `convert<E>` states the enum even when the result's
    // place says nothing. The policy still selects `E` or `result<E, error>`.
    if Some(module) == typer.env.program.core()
        && declaration.name == "convert"
        && let Some(result) = signature.result.as_ref()
        && let Some([one, two]) = wanted.among.as_deref()
        && let Some(destination) = enum_conversion_destination(one, two)
    {
        let success = match result {
            Type::Result { value, error } if **error == Type::Error => value.as_ref(),
            other => other,
        };
        if bare_parameter(success, generics).is_some() {
            infer(success, destination, generics, &mut found);
        }
    }
    // GEN-5: "Match candidates against the requested output before
    // inputs". The `V` of core's `get<V>(store: GlobalState, const key:
    // str) -> V` is the `i64?` that `get<i64?>(global_state, key)`
    // writes (core's CAP-6).
    let result_fallback =
        signature
            .result
            .as_ref()
            .zip(wanted.place)
            .and_then(|(result, place)| {
                infer_from_place(result, place, wanted.explicit_result, generics, &mut found)
            });
    // The generic parameters an argument decided: what the call writes,
    // or its place expects, is not widened (GEN-2).
    let mut by_argument = vec![false; generics.len()];
    let mut type_packs = Vec::new();
    let mut tuple_inputs = Vec::new();
    // GEN-5, GEN-17: the result can give a tuple literal its place.
    // Only inputs can supply the reflected pack itself.
    let mut reflected_slots = Vec::new();
    for parameter in &signature.parameters {
        if let Type::Function(template) = &parameter.ty
            && let Some(reflects) = &template.named_pack
            && let Some(slot) = generics
                .iter()
                .position(|generic| generic.at == reflects.at)
        {
            if reflected_slots.contains(&slot) {
                continue;
            }
            if found[slot].is_some() {
                let slots: Vec<_> = bound.iter().map(|place| place.parameter()).collect();
                // GEN-5, EXPR-5: a sibling pack may be supplied by a
                // later input. Keep the requested places provisionally
                // until all inputs have been inferred and fitted.
                if super::shared_packs::operator_tuple(signature, &slots, slot)
                    .is_none_or(|(_, argument)| !given[argument].by_place)
                {
                    found[slot] = None;
                }
            }
            reflected_slots.push(slot);
        }
    }
    for (index, parameter) in signature.parameters.iter().enumerate() {
        let arguments = given
            .iter()
            .zip(bound)
            .filter_map(|(given, place)| (place.parameter() == Some(index)).then_some(given));
        if let Some(generic) = type_pack(parameter, generics) {
            let mut entries = Vec::new();
            for (position, given) in arguments.enumerate() {
                if !whole(given.ty()) && !given.by_place {
                    return None;
                }
                let key = given
                    .key
                    .name()
                    .map_or(hir::PackKey::Position(position), |name| {
                        hir::PackKey::Name(name.to_string())
                    });
                entries.push((key, given.ty().clone()));
            }
            found[generic] = Some(Argument::Type(Type::Unknown));
            type_packs.push(hir::TypePackArgument::keyed(generic, entries));
            continue;
        }
        for given in arguments {
            let actual = given.inference_type();
            let actual = match converting {
                Some((typer, forms, (payload_parameters, kept_whole), rejects_form))
                    if !given.by_place && given.explicit.is_none() =>
                {
                    // GEN-2: the first argument decides a bare parameter.
                    // A payload may meet that place when the whole form fails.
                    if whole(actual)
                        && let Some(index) = bare_parameter(&parameter.ty, generics)
                        && found[index].is_none()
                        && payload_parameters.get(index) == Some(&true)
                    {
                        infer_payload(
                            actual,
                            (forms, kept_whole.get(index) == Some(&true)),
                            |ty| rejects_form(&generics[index], ty),
                            choose,
                        )
                    } else {
                        typer.inference_input(
                            &parameter.ty,
                            actual,
                            generics,
                            &found,
                            result_fallback,
                        )
                    }
                }
                _ => actual,
            };
            // GEN-2: "an abstract struct that the type decided inherits
            // from widens the parameter to that struct".
            if let Some((generic, actual)) = widening_input(&parameter.ty, actual, generics)
                && by_argument[generic]
                && let Some(Argument::Type(decided)) = &found[generic]
                && widens(decided, actual)
            {
                found[generic] = Some(Argument::Type(actual.clone()));
                continue;
            }
            if super::inference::has_tuple_equation(&parameter.ty, generics) {
                tuple_inputs.push((&parameter.ty, actual));
            }
            let before: Vec<bool> = found.iter().map(Option::is_some).collect();
            // GEN-2, TYPE-10: a fixed-list candidate can infer its extent
            // from the number of entries in the written sequence.
            let fixed;
            let held;
            let input = if given.by_place {
                fixed = super::inference::counted(&parameter.ty, &given.value, actual.clone());
                &fixed
            } else if value_candidate && matches!(actual, Type::RollingWindow { .. }) {
                // TYPE-11, FN-12: a value candidate's parameter binds a
                // window's connection in composition as the list it holds:
                // the `T` of `list<T>` is V, and a bare `T` is `list<V>`
                // (fit::inferred_from). A temporal candidate's parameter
                // takes no window.
                held = typer.inferred_from(true, &given.value, Takes::Parameters);
                &held
            } else {
                actual
            };
            // FN-3, TYPE-9: an ordinary value wired into a temporal
            // candidate's `atomic<V>` place says what V is.
            let payload = (!value_candidate && typer.wires_constant(&parameter.ty, &given.value))
                .then(|| field_value_type(&parameter.ty));
            infer(
                payload.as_ref().unwrap_or(&parameter.ty),
                input,
                generics,
                &mut found,
            );
            for (generic, was) in before.into_iter().enumerate() {
                by_argument[generic] |= !was && found[generic].is_some();
            }
        }
    }
    super::inference::settle_tuple_inputs(&tuple_inputs, generics, &mut found);
    for pack in
        super::inference::tuple_pack_bindings(generics, &mut found, &typer.env.signature.generics)
    {
        if !super::inference::tuple_pack_fits(
            &pack,
            &generics[pack.parameter],
            &typer.env.signature.generics,
            typer.env.program,
        ) {
            return None;
        }
        type_packs.retain(|other| other.parameter != pack.parameter);
        type_packs.push(pack);
    }
    for slot in reflected_slots {
        found[slot] = Some(Argument::Type(Type::Unknown));
    }
    type_packs.sort_by_key(|pack| pack.parameter);
    // A generic value parameter's own type may name a type parameter:
    // the `T` of `<T, const fallback: T>`. What the call gives it says
    // what that is where the result and the parameters, which are
    // declared to take the call's arguments, have not.
    // GEN-12: in the order they are declared, whatever order the call
    // writes them in.
    for (index, generic) in generics.iter().enumerate() {
        let GenericKind::Value(ty) = &generic.kind else {
            continue;
        };
        let argument_type = bound
            .iter()
            .position(|&place| place == Place::Generic(index))
            .map(|position| given[position].ty())
            .or_else(|| {
                wanted
                    .callback
                    .as_ref()?
                    .values
                    .iter()
                    .find(|option| option.name == generic.name)
                    .map(|option| &option.ty)
            });
        if let Some(actual) = argument_type {
            infer(ty, actual, generics, &mut found);
        }
    }
    // GEN-6: "An option that selects among candidates is a generic
    // value parameter". One that neither the call nor an argument's
    // type says anything of takes its default (GEN-2). GEN-6: "a
    // candidate whose option has none is admitted only when the call
    // gives it."
    // Keep the payload binding for admission and ranking. A nullable
    // place alone leaves the bare result unresolved (GEN-2).
    let provisional_result = result_fallback.and_then(|(result, place)| {
        let provisional = match place {
            Type::Nullable(_) => {
                bare_parameter(result, generics).filter(|&index| found[index].is_none())
            }
            _ => None,
        };
        infer(
            result,
            not_null(Some(place)).unwrap_or(place),
            generics,
            &mut found,
        );
        provisional
    });
    // GEN-10: reflected packs are known before a positive existential
    // equality chooses its first binding. Unresolved non-pack arguments
    // remain placeholders during this projection.
    let owner = &typer.env.program.modules[module];
    // A preliminary static-argument trial has only the inputs that do
    // not depend on the bare callback. Reflect its keys on the complete
    // pass after the candidate has resolved it (FN-17, GEN-17).
    let pending_callback = given.iter().any(|argument| {
        argument.dependent_callback.is_some()
            && !matches!(argument.value.kind, ExprKind::StaticCallable(_))
    });
    if reflects(owner, signature) && !pending_callback {
        let dependent = dependent_slot(owner, signature)
            .and_then(|slot| owner.dependent_packs.get(&signature.parameters[slot].at));
        let provisional: Vec<_> = generics
            .iter()
            .zip(&found)
            .map(|(generic, value)| {
                value
                    .clone()
                    .or_else(|| {
                        // FN-8: a defaulted exclusion decides which arguments
                        // belong to this pack, before the pack can infer types.
                        dependent
                            .filter(|pack| pack.without.contains(&generic.at))
                            .and_then(|_| typer.default_constant(declaration, generic))
                            .map(Argument::Constant)
                    })
                    .unwrap_or(Argument::Type(Type::Unknown))
            })
            .collect();
        let slots: Vec<_> = bound
            .iter()
            .zip(given)
            .map(|(place, argument)| {
                let slot = place.parameter()?;
                // Read a candidate-only anonymous callback before
                // checking its reflected suffix (FN-17, GEN-17).
                let unread_reflection = argument.by_function
                    && matches!(argument.value.kind, ExprKind::Unread)
                    && matches!(&signature.parameters[slot].ty,
                        Type::Function(template) if template.named_pack.is_some())
                    && argument
                        .node
                        .as_ref()
                        .is_some_and(|node| node.ungrouped().lambda());
                (!unread_reflection).then_some(slot)
            })
            .collect();
        let reflected = operator_packs(
            typer.env.program,
            (module, signature),
            &provisional,
            given,
            &slots,
        )
        .ok()?;
        typer
            .hold_reflected_packs(
                signature,
                given,
                &slots,
                (reflected.packs, reflected.reflectors),
                &mut type_packs,
                declaration.kind.role(),
            )
            .ok()?;
        type_packs.sort_by_key(|pack| pack.parameter);
    }
    let bind = |found: &mut [Option<Argument>]| {
        super::quantifiers::bind(typer.env.program, declaration, generics, &type_packs, found);
    };
    // GEN-3: a positive equality can solve the result without the
    // nullable place's guess. Keep the original admission bindings
    // when that trial does not resolve the result.
    let solved_result = provisional_result.is_some_and(|index| {
        let mut evidence = found.clone();
        evidence[index] = None;
        bind(&mut evidence);
        if evidence[index].is_none() {
            return false;
        }
        found = evidence;
        true
    });
    if !solved_result {
        bind(&mut found);
    }
    Some((
        found,
        type_packs,
        provisional_result.is_some() && !solved_result,
    ))
}

/// ERR-12 and ERR-15: a result of a nullable value can supply the
/// success or its required value. A candidate's condition can rule
/// out one form for this binding independently of its other bindings.
fn infer_payload<'t>(
    actual: &'t Type,
    (forms, kept_whole): (ArgumentForms, bool),
    rejects: impl Fn(&Type) -> bool,
    choose: &mut dyn FnMut([Option<ResultBinding>; 3]) -> ResultBinding,
) -> &'t Type {
    let keep = !rejects(actual);
    if forms == ArgumentForms::ConstrainedPayload && keep {
        return actual;
    }
    match actual {
        Type::Result { value, .. } => {
            let required = match value.as_ref() {
                Type::Nullable(required) => Some(required.as_ref()),
                _ => None,
            };
            let success = (!rejects(value)).then_some(value.as_ref());
            let required = required.filter(|ty| !rejects(ty));
            if forms == ArgumentForms::ConstrainedPayload {
                return success.or(required).unwrap_or(actual);
            }
            let options = [
                keep.then_some(ResultBinding::Whole),
                success.map(|_| ResultBinding::Success),
                required.map(|_| ResultBinding::RequiredSuccess),
            ];
            match options.into_iter().flatten().count() {
                0 => actual,
                1 => success.or(required).unwrap_or(actual),
                _ => match choose(options) {
                    ResultBinding::Whole => actual,
                    ResultBinding::Success => value,
                    ResultBinding::RequiredSuccess => {
                        required.expect("required form was available")
                    }
                },
            }
        }
        Type::Nullable(value) if !rejects(value) => {
            // GEN-5: where a tie refused this read, the reading without
            // it is tried after the one with it.
            if kept_whole
                && keep
                && choose([
                    Some(ResultBinding::Success),
                    Some(ResultBinding::Whole),
                    None,
                ]) == ResultBinding::Whole
            {
                return actual;
            }
            value
        }
        _ => actual,
    }
}

/// GEN-5 and FN-17: a candidate can take an inferred callback's inputs
/// without widening and keep the value of its unwritten result.
fn callback_match(
    (left, left_place, left_type): (&Chosen, Place, Option<&Type>),
    (right, right_place, right_type): (&Chosen, Place, Option<&Type>),
    given: &[Given],
) -> Specific {
    let (
        Some(Type::Function(left_type)),
        Some(Type::Function(right_type)),
        Some(left_index),
        Some(right_index),
    ) = (
        left_type,
        right_type,
        left_place.parameter(),
        right_place.parameter(),
    )
    else {
        return Specific::Same;
    };
    let result = if right_type.result.is_none()
        && left.valued_anonymous_parameters.contains(&left_index)
    {
        Specific::More
    } else if left_type.result.is_none() && right.valued_anonymous_parameters.contains(&right_index)
    {
        Specific::Less
    } else {
        Specific::Same
    };
    let (Type::Function(left_written), Type::Function(right_written)) = (
        &left.declared.parameters[left_index].ty,
        &right.declared.parameters[right_index].ty,
    ) else {
        return result;
    };
    let fits_without_widening = |(plain, written, chosen): (
        &FunctionType,
        &FunctionType,
        &Chosen,
    ),
                                 widened: &FunctionType| {
        let arity = plain.ordinary_parameters().count();
        arity == widened.ordinary_parameters().count()
                && arity == written.ordinary_parameters().count()
                && plain
                    .ordinary_parameters()
                    .zip(widened.ordinary_parameters())
                    .zip(written.ordinary_parameters())
                    .all(|((plain, widened), written)| {
                        plain.ty() == widened.ty()
                            || matches!(widened.ty(), Type::Nullable(inner) if inner.as_ref() == plain.ty())
                                && callback_input_from_arguments(chosen, given, written.ty())
                    })
    };
    let left_exact = fits_without_widening((left_type, left_written, left), right_type);
    let right_exact = fits_without_widening((right_type, right_written, right), left_type);
    let reflected = reflected_match((left, left_index), (right, right_index));
    result.and(reflected).and(match (left_exact, right_exact) {
        (true, false) => Specific::More,
        (false, true) => Specific::Less,
        _ => Specific::Same,
    })
}

/// GEN-5e, GEN-5m: compare the same written argument in each trial.
/// Different exact readings tie only at that argument.
fn reflected_match(left: (&Chosen, usize), right: (&Chosen, usize)) -> Specific {
    use InputMatch::{Exact, Widened};

    fn inputs<'a>((chosen, slot): (&'a Chosen, usize)) -> Option<&'a InferredInputs> {
        chosen
            .inferred_inputs
            .as_deref()
            .filter(|inputs| inputs.slot == slot)
    }
    let (Some(left), Some(right)) = (inputs(left), inputs(right)) else {
        return Specific::Same;
    };
    let mut order = Specific::Same;
    for pair in left.supplied.iter().zip(&right.supplied) {
        order = order.and(match pair {
            (Some(Exact(a)), Some(Widened(b))) if a == b => Specific::More,
            (Some(Widened(a)), Some(Exact(b))) if a == b => Specific::Less,
            _ => Specific::Same,
        });
    }
    order
}

/// A callback input's type variable also occurs in an ordinary parameter
/// whose argument supplies its type, including inside a structured type
/// and when the supplied argument widens into the candidate's nullable
/// slot (GEN-5, #879): the callback takes the argument as supplied.
fn callback_input_from_arguments(chosen: &Chosen, given: &[Given], input: &Type) -> bool {
    bare_parameter(input, &chosen.declared.generics).is_some()
        && given.iter().zip(&chosen.bound).any(|(argument, &place)| {
            !argument.by_function
                && parameter_type(&chosen.taken, &chosen.type_packs, place).is_some_and(
                    |parameter| {
                        parameter == argument.ty()
                            || matches!(
                                parameter,
                                Type::Nullable(inner) if inner.as_ref() == argument.ty()
                            )
                    },
                )
                && parameter_type(chosen.declared, &chosen.type_packs, place)
                    .is_some_and(|parameter| parameter.any_part(&|part| part == input, &|_| false))
        })
}

/// True when an integer literal was widened among the entries of a
/// sequence or a tuple written out, at any depth. A literal widened
/// inside a call by name among the entries is that call's, and is not
/// counted; one widened under a symbol that is core's own arithmetic
/// is.
fn widens_an_entry(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Widen(_) => true,
        ExprKind::Sequence(entries) | ExprKind::Tuple(entries) => {
            entries.iter().any(widens_an_entry)
        }
        // Either side of a pair: `["a": 1]` where an `f64` is asked for.
        ExprKind::Pairs(entries) => entries
            .iter()
            .any(|(key, value)| widens_an_entry(key) || widens_an_entry(value)),
        // The value of a block, and of each branch of an `if`.
        ExprKind::Block { .. } | ExprKind::If { .. } => value
            .kind
            .branch_values()
            .is_some_and(|values| values.into_iter().any(widens_an_entry)),
        // A symbol among the entries is read with the entry's type as
        // its place, so that core's own arithmetic over literals may
        // widen them: the `1` of `[-1]`, the `1` and `2` of `[1 + 2]`,
        // where an `f64` is asked for. That is the entry's widening.
        _ => {
            negated(value).is_some_and(widens_an_entry)
                || arithmetic(value)
                    .is_some_and(|(_, left, right)| widens_an_entry(left) || widens_an_entry(right))
        }
    }
}

/// True when an argument is read as the type of the parameter it is
/// given to: `null` and `.member`, which have no type of their own
/// (TYPE-14, TYPE-7), and a sequence or a tuple written out, whose
/// entries are read as the parameter's (EXPR-5, EXPR-9), so that `[1]`
/// is a `list<f64>` or a `set<i64>` where a candidate takes one. A block
/// is, when its value is; an `if`, when a branch is (CTRL-10).
pub(super) fn typed_by_place(node: &SourceUse) -> bool {
    let node = &node.ungrouped();
    match node.term() {
        _ if node.view().aggregate().is_some() => true,
        Term::Iterate {
            collect: CollectionMode::List,
            ..
        } => node
            .iteration_body()
            .is_some_and(|entry| super::braces::contains_braced_literal(entry.view())),
        Term::Region { .. } => node
            .tail()
            .is_some_and(|value| typed_by_place(&value) || is_integer_written(&value)),
        Term::Select { .. } if node.conditional() => [true, false]
            .into_iter()
            .filter_map(|yes| node.branch(yes))
            .any(|branch| typed_by_place(&branch)),
        _ => takes_its_type(node),
    }
}

/// EXPR-5: integer literals under a sign or grouping take their place.
fn is_integer_written(node: &SourceUse) -> bool {
    match node.term() {
        Term::Atom(Literal::Integer(_)) => true,
        // EXPR-10: a configured operator is not a literal sign.
        Term::Apply {
            head: Head::Identity(CoreName::Unary(_)),
            ..
        } if !node.ungrouped().configured() => node
            .operand(Operand::Sole)
            .is_some_and(|inner| is_integer_written(&inner)),
        _ => false,
    }
}

/// GEN-6: the candidate parameters referenced in a quantified `requires`
/// condition, in reference order and without duplicates. Reads resolved
/// references (`walk::references` and `Program::binding_of`) so a member
/// token or label spelled like another parameter is not collected.
fn condition_option_names(
    program: &Program,
    condition: &SourceUse,
    parameters: &[crate::types::Parameter],
) -> Vec<String> {
    let mut names = Vec::new();
    for used in crate::body::walk::references(condition.body(), condition.used) {
        let Some(Binding::Local { at, .. }) = program.binding_of(condition.owner, used) else {
            continue;
        };
        let Some(parameter) = parameters.iter().find(|parameter| parameter.at == *at) else {
            continue;
        };
        if !names.contains(&parameter.name) {
            names.push(parameter.name.clone());
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::read_results::{Results, ResultsMark};
    use hgl_diagnostics::Diagnostics;
    use hgl_source::{SourceMap, Span};

    /// EXPR-5, EXPR-10: the option is not the operand, and a
    /// configured operator does not introduce a signed literal.
    #[test]
    fn configured_unary_is_not_a_written_integer() {
        for (expr, expected) in [("-{k: 1} x", false), ("-{k: x} 1", false), ("-1", true)] {
            let tree = crate::body::tests::store(&format!(
                "module m\nconst fn f(x: i64) -> i64 => {expr}\n"
            ));
            let owner = crate::body::OwnerId(0);
            let body = tree.owner(owner);
            let root = SourceUse {
                owner,
                used: body.root(crate::body::Slot::Body).unwrap(),
                store: tree,
            };
            assert_eq!(
                is_integer_written(&root.tail().unwrap()),
                expected,
                "{expr}"
            );
        }
    }

    // ERR-12 and GEN-7: a probe may reread a result selected before its mark.
    #[test]
    fn selection_result_read_overwrites_are_rolled_back_in_order() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "check(v)").unwrap();
        let at = Location::new(file, Span::new(0, 8));
        let selection = Selecting {
            at,
            name: at,
            operator: OperatorRef {
                module: 0,
                declaration: 0,
            },
            operator_generics: Vec::new(),
            form: Form::Named,
            arguments: Vec::new(),
            place: None,
            among: None,
            explicit_result: false,
            graph: false,
            scope: None,
            result: Some(Type::Scalar(Scalar::I64)),
            result_read: None,
            tag_test: None,
        };
        let read = |scalar| InstanceResultRead {
            expected: Some((
                Type::Nullable(Box::new(Type::Scalar(scalar))),
                "argument".into(),
            )),
            scope: hir::ConfigurationRead {
                raise: hir::Raise::Execution,
                result: None,
                anonymous: false,
            },
        };
        let selecting = RefCell::new(vec![selection.clone()]);
        let mut diagnostics = Diagnostics::new();
        let mut results = Results::new(&selecting, &mut diagnostics);
        let outer = results.mark();
        let original = read(Scalar::I64);
        results.record_result_read(0, original.clone());

        type Rollback = fn(&mut Results<'_>, &ResultsMark);
        let rollbacks: [(&str, Rollback); 3] = [
            ("full", |results, probe| assert!(results.take_back(probe))),
            ("cold", |results, probe| results.discard_selections(probe)),
            ("size", |results, probe| results.discard_size_read(probe)),
        ];
        for (kind, rollback) in rollbacks {
            let probe = results.mark();
            results.record_result_read(0, read(Scalar::Str));
            results.record_result_read(0, read(Scalar::Bool));
            results.record_selection(selection.clone());
            results.record_result_read(1, read(Scalar::Str));
            results.record_selection_scope(0, &[]);

            rollback(&mut results, &probe);

            let selections = results.selections();
            assert_eq!(selections.len(), 1, "{kind}");
            assert_eq!(
                selections[0].result_read.as_ref(),
                Some(&original),
                "{kind}"
            );
            assert!(selections[0].scope.is_none(), "{kind}");
        }

        assert!(results.take_back(&outer));
        assert_eq!(&*results.selections(), &[selection]);
    }

    /// Rule 3 (#1647): quantified option collection follows resolved
    /// parameter bindings, so an enum member `.flag` never collects an
    /// unreferenced `flag` parameter when another parameter is referenced.
    #[test]
    fn condition_option_names_ignores_member_tokens_spelled_like_parameters() {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let file = sources
            .add(
                "m.hgl",
                concat!(
                    "module m\n",
                    "enum Mode { flag, fast }\n",
                    "operator pick<...Ts>(const chosen: Mode = .fast, const flag: Mode = .fast, xs: ...Ts) -> i64\n",
                    "impl const fn pick<...Ts>(const chosen: Mode = .fast, const flag: Mode = .fast, xs: ...Ts) -> i64\n",
                    "    requires /* c */ chosen /* c */ == .flag && each E in /* c */ types(/* c */ Ts /* c */) { E == i64 }\n",
                    "    => 1\n",
                ),
            )
            .unwrap();
        let program = crate::body::tests::analyse_files(&sources, &[file], &mut diagnostics);
        // GEN-3: the ordinary parameter rejects where the `requires`
        // names it. It still tells which candidate a call is for.
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        let module = program.module("m").unwrap();
        let index = module
            .declarations
            .iter()
            .position(|declaration| declaration.requirement(&program).is_some())
            .unwrap();
        let candidate = &module.declarations[index];
        let crate::types::Detail::Callable(signature) = &module.details[index] else {
            panic!("candidate has a callable signature");
        };
        let condition = candidate.requirement(&program).unwrap();
        let collected = super::condition_option_names(&program, &condition, &signature.parameters);
        assert_eq!(collected, ["chosen"]);
    }
}
