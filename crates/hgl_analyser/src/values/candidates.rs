//! The candidate of an operator that a call selects: which candidates
//! admit the call, and how specific each is (GEN-2, GEN-5, GEN-6). Part of
//! the typing pass ([`super`]): a symbol and a call of an operator by its
//! name both select here. `selected_calls` makes the call of the one
//! selected.

use super::call_terms::{CallbackOption, CallbackOptionSource, CallbackRequest, Place, Wanted};
use super::law_calls::given_for;
use super::operands::{constant_text, default_at, generic_default, takes_its_type, written_null};
use crate::constant::ConstantSubstitution;
use crate::declared::{
    agree, bind_result, names_parameter, substitute_with_members, substitute_within, weight,
};
use crate::hir::{self, Callee, Expr, ExprKind, ValueCategory};
use crate::program::{Binding, Declaration, DeclarationKind, OperatorRef, Program, Role};
pub(crate) use crate::program_tables::Selecting;
pub(super) use crate::program_tables::{DependentCallback, Given, InstanceResultRead, Key};
use crate::substitution::Specialization;
use crate::values::SourceUse;
use crate::values::call_terms::CallKeys;
use crate::values::call_terms::GivenTerms;
use crate::values::candidates::slices::GivenSlices;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;
use easy_ext::ext;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};

mod defaults;
pub(super) use defaults::{FailedDefault, Implementation, Read, TakenDefault};
mod exact;
use exact::callback_input_from_arguments;
mod literals;
mod parent_order;
use parent_order::parent_order;
mod public_conditions;
mod report;
mod sequence_readings;
mod slices;
mod success;
mod tag_tests;
pub(super) use success::{
    ParameterTypes, guarantees_success, parameter_types, payload_fits, result_in_candidate,
};
pub(super) use tag_tests::record_tag_tests;
mod trial_values;
mod unselected;
use super::nullable_ties::CandidateTrial;
use super::read_state::TieFrame;
use sequence_readings::CandidateGroup;
pub(super) use sequence_readings::contains_sequence;
pub(super) use unselected::{DictionaryFallback, UNSETTLED, unreadable, written_tuple};
use unselected::{core_dictionary_fallback, dictionary_fallback_type};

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

use super::callback_evidence::{CallbackEvidence, CallbackInputs};
use super::dependent_packs::{
    InferredInputs, InputMatch, PackTypes, dependent_slot, operator_packs, reflects,
};
use super::fit::{
    accepts_float, arithmetic, checked_child_result, field_value_type, fixed_list_for_parameter,
    fixed_list_for_unsized, is_integer_literal, lifted_value, matches_template, negated, not_null,
    operator_callback_type, placed, whole, window_value,
};
use super::forms::Taken;
use super::inference::{
    default_fails, defaulted_argument, infer_from_place, mentions, pack_bounds, resized_list,
    unsaid, widening_input,
};
use super::lifting::preferred_call_role;
use super::operators::ReflectedCall;
use super::read_results::Event;
use super::requests::{Requested, from_place};
use super::requirement_solver::{AdmissionFrame, Unjudged};
use super::requirements::{Condition, Unvalued, holds};
pub(super) use super::selection::Settled;
use super::selection::{self, Specific};
use super::slots::Takes;
use super::unification::{bare_parameter, infer, type_pack};
use super::{Candidate, Typer};
use crate::body::terms::Predicate;
use crate::body::{
    Site, Term,
    terms::{
        Aggregate, CollectionMode, CoreName, Head, Literal, Operand, Primitive, TypeConstructor,
    },
};
use crate::constant::Fault;
use crate::signals::is_signal;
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
    /// The fewest result reads of a reading whose types fit, one whose
    /// condition alone excludes it included; `None` where none fits.
    fits: Option<usize>,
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

/// The fewer of two counts, where there is one.
fn fewest(left: Option<usize>, right: Option<usize>) -> Option<usize> {
    left.into_iter().chain(right).min()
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
        self.fits = fewest(self.fits, next.fits);
    }
}

/// One reading of a call, which each candidate of a group is tried with.
struct AdmissionReading<'r, 'a> {
    operator: OperatorRef,
    operator_declaration: &'a Declaration,
    /// The operator's own signature.
    public: &'a Signature,
    group: CandidateGroup<'r, 'a>,
    wanted: &'r Wanted<'r>,
    /// True when an integer may widen to a parameter's `f64`.
    widening: bool,
    forms: ArgumentForms,
    options: AdmissionOptions<'r>,
    /// The fallible place that a guaranteed success is tried for.
    success: Option<&'r Type>,
}

impl<'a> AdmissionReading<'_, 'a> {
    /// Whether an argument may be read as another form than its own.
    fn converting(&self) -> bool {
        self.forms != ArgumentForms::Whole
    }

    /// What the call gives the operator's generic parameters, by a
    /// candidate of the signature `taken`.
    fn asked_arguments(
        &self,
        typer: &Typer<'a>,
        taken: &Signature,
        given: &[Given],
    ) -> Vec<Argument> {
        let asked = (self.wanted.place, self.wanted.said);
        typer.public_arguments(self.operator, self.public, taken, asked, given)
    }

    /// The trial of a candidate as `taken`, for the ties in it.
    fn trial<'t>(
        &'t self,
        tried: &'t BoundCandidate<'_, 'a>,
        taken: &'t TakenCandidate<'a>,
    ) -> CandidateTrial<'t> {
        CandidateTrial {
            operator: self.operator,
            public: self.public,
            candidate: (tried.module, tried.declaration),
            declared: tried.signature,
            taken: &taken.signature,
            generics: &taken.generics,
            type_packs: &taken.type_packs,
            given: &tried.given,
            bound: &tried.bound,
            place: self.wanted.place,
            fit: (self.widening, self.converting()),
            success: self.success,
        }
    }
}

/// A candidate with a place for each argument of the call.
struct BoundCandidate<'r, 'a> {
    module: usize,
    declaration: usize,
    /// Its signature as declared.
    signature: &'a Signature,
    declared_in: &'a crate::program::Module,
    candidate: &'a Declaration,
    /// The place of each argument.
    bound: Vec<Place>,
    /// The arguments, a checked child's result whole where its place takes
    /// one (ERR-14).
    given: Cow<'r, [Given]>,
    /// The candidate's own `requires`.
    condition: Option<SourceUse>,
    /// For each generic parameter, whether another form of an argument can
    /// matter to it ([`Typer::decided_parameters`]).
    payload_parameters: Vec<bool>,
}

impl<'a> BoundCandidate<'_, 'a> {
    /// The candidate and the operator, for a default of either.
    fn implementation(&self, reading: &AdmissionReading<'_, 'a>) -> Implementation<'a> {
        (
            (self.candidate, self.signature),
            (reading.operator_declaration, reading.public),
        )
    }

    /// Whether the candidate's condition does not hold with `generic`, one
    /// of its parameters, of type `ty`.
    fn rejects_form(&self, program: &Program, generic: &GenericParameter, ty: &Type) -> bool {
        let Some(condition) = &self.condition else {
            return false;
        };
        let partial: Condition = Condition {
            program,
            stated: &[],
            value_of: &|_| None,
            constant: &|_, _| None,
            equal: &|_, _, _| None,
            type_of: &|written| (written == generic.name).then(|| ty.clone()),
            declared: &|_| None,
            annotation: &|node| {
                let read = program.written_of(node.owner, node.used)?;
                (whole(&read.ty) && !names_parameter(&read.ty)).then(|| read.ty.clone())
            },
            callable: &|_| None,
            caller_type: &|node| {
                matches!(
                    program.binding_of(node.owner, node.used),
                    Some(Binding::Local { at: bound, .. }) if *bound == generic.at && node.direct()
                )
                .then(|| ty.clone())
            },
            unvalued: &std::cell::Cell::new(None),
            open_alternatives: false,
        };
        holds(condition, &partial) == Some(false)
    }
}

/// A bound candidate as one trial takes it: its generic parameters and its
/// packs resolved from the arguments (GEN-2).
struct TakenCandidate<'a> {
    signature: Cow<'a, Signature>,
    generics: Vec<Argument>,
    type_packs: Vec<hir::TypePackArgument>,
    /// The generic value parameters that took their defaults.
    defaulted: Vec<usize>,
    /// ERR-9: a written option failed after inference. Only a candidate
    /// whose other inputs fit can report it.
    failed_option: bool,
    nullable_result_fallback: bool,
    /// The generic arguments where every argument is kept whole, where the
    /// trial reads payloads.
    whole_generics: Option<Vec<Argument>>,
    /// The pack each callback reflects, by the argument's position.
    callbacks: Vec<(usize, hir::TypePackArgument)>,
    inferred_inputs: Option<Box<InferredInputs>>,
    ambiguous_literal: Option<AmbiguousLiteral>,
}

impl TakenCandidate<'_> {
    /// Put the members of the reflected packs in the parameters and the
    /// result of `signature`, the declared one, that name them.
    fn project_members(&mut self, signature: &Signature) {
        let types = PackTypes::new(&signature.generics, &self.type_packs);
        let own = signature.generics.iter().map(|generic| generic.at);
        let map: Vec<_> = own.zip(&self.generics).collect();
        let project = |ty: &Type| types.project(ty, &map).unwrap_or(Type::Unknown);
        let names_member =
            |ty: &Type| ty.any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false);
        let resolved = self.signature.to_mut();
        for (parameter, original) in resolved.parameters.iter_mut().zip(&signature.parameters) {
            if names_member(&original.ty) {
                parameter.ty = project(&original.ty);
            }
        }
        if let Some(result) = &signature.result
            && names_member(result)
        {
            resolved.result = Some(project(result));
        }
    }
}

/// A reading of a candidate's arguments still to try.
#[derive(Clone)]
struct Trial {
    /// The fewest results it can take.
    at_least: usize,
    /// The form chosen of each argument so far.
    forms: Vec<ResultBinding>,
    /// Whether it keeps a `T?` whole that the first reading reads.
    kept: bool,
    /// Whether it keeps every `T?` whole.
    nullables_whole: bool,
}

/// The readings of one candidate still to try, and the best found.
///
/// Each queued alternative that reads a result chooses one more
/// result read; one that keeps a value whole chooses none, so a
/// `T?` kept whole costs no result read. Try lower bounds in
/// order, the queue kept in that order, and stop once they
/// exceed an admitted read count, or one is admitted with none:
/// no other reads fewer, nor as few otherwise (ERR-15).
struct ReadingTrials<'a> {
    queue: VecDeque<Trial>,
    /// Whether a reading that keeps every `T?` whole is tried first. GEN-5k
    /// (R4) asks no more than that of a call, so it is one more first
    /// reading and no choice of each parameter's.
    keeps_nullables: bool,
    /// The admitted reading that takes the fewest results, with those.
    best: Option<(Vec<usize>, Chosen<'a>)>,
    /// The reading not told of that takes the fewest, with how many.
    possible: Option<(usize, Chosen<'a>)>,
    /// Each parameter kept whole doubles the readings to try, so
    /// those that keep one are bounded as a tie's search is (GEN-5).
    kept_trials: usize,
}

impl<'a> ReadingTrials<'a> {
    fn new(keeps_nullables: bool) -> Self {
        let mut trials = ReadingTrials {
            queue: VecDeque::new(),
            keeps_nullables,
            best: None,
            possible: None,
            kept_trials: 0,
        };
        trials.restart();
        trials
    }

    /// Drops the readings queued, and starts again from the first.
    fn restart(&mut self) {
        self.queue.clear();
        let modes = [self.keeps_nullables.then_some(true), Some(false)];
        (self.queue).extend(modes.into_iter().flatten().map(|nullables_whole| Trial {
            at_least: 0,
            forms: Vec::new(),
            kept: false,
            nullables_whole,
        }));
    }

    /// The next reading, where one can still be better than the best.
    fn next(&mut self) -> Option<Trial> {
        loop {
            let next = self.queue.pop_front()?;
            let Some((reads, best)) = &self.best else {
                return Some(next);
            };
            if reads.is_empty() || next.at_least > reads.len() {
                return None;
            }
            // No later one that reads a `T?` outranks one that reads none.
            let outranked = self.keeps_nullables
                && !next.nullables_whole
                && !best.reads_nullable
                && next.at_least >= reads.len();
            if !outranked {
                return Some(next);
            }
        }
    }

    /// Chooses the form of each argument that has more than one, in turn:
    /// as `trial` says, then the first there is, with a reading queued for
    /// each other.
    fn chooser(
        &mut self,
        mut trial: Trial,
    ) -> impl FnMut([Option<ResultBinding>; 3]) -> ResultBinding {
        let mut position = 0;
        move |options| {
            // Only a `T?` has its whole form second.
            if trial.nullables_whole && options[1] == Some(ResultBinding::Whole) {
                return ResultBinding::Whole;
            }
            let binding = if let Some(&binding) = trial.forms.get(position) {
                binding
            } else {
                let mut available = options.into_iter().flatten();
                let first = available.next().expect("at least one form is available");
                for alternative in available {
                    let whole = alternative == ResultBinding::Whole;
                    let cost = trial.at_least + usize::from(!whole);
                    if self
                        .best
                        .as_ref()
                        .is_some_and(|(reads, _)| cost > reads.len())
                    {
                        continue;
                    }
                    let mut next = trial.clone();
                    next.at_least = cost;
                    next.forms.push(alternative);
                    next.kept |= whole;
                    // After every queued trial of no higher bound.
                    let at = (self.queue.iter())
                        .position(|queued| queued.at_least > cost)
                        .unwrap_or(self.queue.len());
                    self.queue.insert(at, next);
                }
                trial.forms.push(first);
                first
            };
            position += 1;
            binding
        }
    }

    /// Keeps `chosen`, which takes the results of the arguments `reads`,
    /// where no reading kept takes fewer. GEN-5k: of as few, one that reads
    /// no `T?` is taken, and two alike in that are compared.
    fn keep_reading(&mut self, admits: Admits, reads: Vec<usize>, chosen: Chosen<'a>) {
        if matches!(admits, Admits::Unknown(_)) {
            if self
                .possible
                .as_ref()
                .is_none_or(|(fewest, _)| reads.len() < *fewest)
            {
                self.possible = Some((reads.len(), chosen));
            }
            return;
        }
        match &mut self.best {
            Some((earlier, current))
                if earlier.len() == reads.len()
                    && current.reads_nullable == chosen.reads_nullable =>
            {
                current.ambiguous_reads |= *earlier != reads;
            }
            Some((earlier, _))
                if earlier.len() < reads.len()
                    || earlier.len() == reads.len() && chosen.reads_nullable => {}
            _ => self.best = Some((reads, chosen)),
        }
    }
}

impl<'a> Typer<'a> {
    /// The candidates of `operator` that admit a call, the most
    /// specific of them (GEN-5), and whether one could not be told to
    /// admit it or not.
    ///
    /// EXPR-5: an integer literal is an `f64` where one is expected; it
    /// selects as the `i64` it is where a candidate takes one. So the
    /// candidates are tried first with no literal widened, and those that
    /// read the fewest results settle it (GEN-5f, GEN-5h).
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
        (frame, refused, template_role): (Option<AdmissionFrame>, &Refused, Option<Role>),
    ) -> ((Vec<Chosen<'a>>, bool), usize) {
        let (selection, excluded) = self.observed_admission(
            operator,
            candidates,
            given,
            wanted,
            AdmissionOptions {
                refused: Some(refused),
                requirement_probe: true,
                template_role,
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
        // GEN-5e: R1 stands before R3, so a call that reads a result does
        // not settle its literals before a candidate that takes one as an
        // `f64` is known to read no fewer. The first pass waits here.
        let has_literals = literals::has_literals(given);
        let mut kept: Option<Admissions> = None;
        let mut untold = false;
        for widening in [false, true] {
            let mut fits = None;
            let mut result_forms = Admissions::default();
            for &form in forms {
                let admitted = if let Some(trials) = &function_trials {
                    let mut admitted = Admissions::default();
                    for trial in &trials.prepared {
                        let guard = trial
                            .request
                            .as_ref()
                            .and_then(|request| request.trial_guard(wanted.said));
                        let reflected = trial.request.as_ref().map(|request| Wanted {
                            said: guard.as_deref().or(wanted.said),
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
                fits = fewest(fits, admitted.fits);
                if has_checked_children
                    || has_results && (form != ArgumentForms::Whole || kept.is_some())
                {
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
                let takes_types = admitted.fits.is_some();
                let (selected, unknown) =
                    self.rank_admitted(operator, given, widening, admitted, options.template_role);
                if !selected.is_empty() || unknown && takes_types {
                    return ((selected, unknown), Failure::default());
                }
                untold |= unknown;
            }
            result_forms.fits = fits;
            if let Some(mut kept) = kept.take() {
                // GEN-2d, condition 7: a default that admission reads is
                // required, whichever pass R1 or R3 then leaves.
                let pending = self.gives_generic(given);
                let failed =
                    [&mut kept, &mut result_forms].map(|pass| self.required_default(pass, pending));
                if let Some(rejects) = failed.into_iter().flatten().next() {
                    return ((vec![rejects], false), Failure::default());
                }
                let (admitted, widening) = kept.settle_literals(result_forms);
                let (selected, unknown) =
                    self.rank_admitted(operator, given, widening, admitted, options.template_role);
                let unknown = unknown || selected.is_empty() && untold;
                return ((selected, unknown), Failure::default());
            }
            let reads_results = has_results || has_checked_children;
            let reads_none = result_forms.known.iter().any(|(reads, _)| reads.is_empty());
            if !widening && has_literals && reads_results && fits.is_some() && !reads_none {
                kept = Some(result_forms);
                continue;
            }
            let (selected, unknown) = self.rank_admitted(
                operator,
                given,
                widening,
                result_forms,
                options.template_role,
            );
            if !selected.is_empty() || unknown && fits.is_some() {
                return ((selected, unknown), Failure::default());
            }
            untold |= unknown;
            // GEN-5: at this precision, a type fit decides whether to
            // widen literals when an option guard fails. A failed type or
            // named-operator requirement on a generic candidate does not.
            if fits.is_some() {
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
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Admissions::default();
        };
        let reading = AdmissionReading {
            operator,
            operator_declaration: &program.modules[operator.module].declarations
                [operator.declaration],
            public,
            group,
            wanted,
            widening,
            forms,
            options,
            success,
        };
        let mut admitted = Admissions::default();
        // GEN-5k (R4): a call that reads a result does not then read a `T?`
        // that a candidate's own parameters can take whole. Only the payload
        // pass reads one for them.
        let keeps_nullables = forms == ArgumentForms::Payload
            && given.iter().any(|argument| {
                argument.reads_child()
                    || !argument.by_place && matches!(argument.ty(), Type::Result { .. })
            })
            && (given.iter())
                .any(|argument| !argument.by_place && matches!(argument.ty(), Type::Nullable(_)));
        let of_core = self.slices_a_row(operator, public, given);
        let kept = |module: usize| !of_core || Some(module) == program.core();
        for &candidate in group.candidates.iter().filter(|of| kept(of.0)) {
            let Some((tried, publicly_decided)) = self.bind_candidate(&reading, candidate, given)
            else {
                continue;
            };
            // The parameters whose read a tie refused: a reading that keeps
            // one whole is tried too. GEN-5 A6, GEN-2: so is one that keeps
            // whole a parameter the operator's `requires` reads. What that
            // requirement makes of each form is told by the trial, with the
            // operator's generics as the call binds them, from its place,
            // each argument and any widening by a later one (#1834).
            let mut kept_whole = publicly_decided;
            let every_nullable = vec![true; tried.signature.generics.len()];
            let mut trials = ReadingTrials::new(keeps_nullables);
            while let Some(trial) = trials.next() {
                trials.kept_trials += usize::from(trial.kept);
                if trials.kept_trials > super::nullable_ties::MOST_KEPT_WHOLE_TRIALS {
                    self.report_tie_search();
                    break;
                }
                let held = if trial.nullables_whole {
                    &every_nullable
                } else {
                    &kept_whole
                };
                // The candidate as this call takes it: its generic
                // parameters resolved (GEN-2).
                let Some(taken) =
                    self.take_candidate(&reading, &tried, held, &mut trials.chooser(trial))
                else {
                    continue;
                };
                let Some(admits) = self.judge_trial(
                    &reading,
                    &tried,
                    &taken,
                    (&mut trials, &mut kept_whole),
                    &mut admitted,
                ) else {
                    continue;
                };
                let (reads, chosen) = self.chosen_reading(&reading, &tried, taken, admits);
                trials.keep_reading(admits, reads, chosen);
            }
            if let Some((fewest, possible)) = trials.possible
                && trials
                    .best
                    .as_ref()
                    .is_none_or(|(reads, _)| fewest <= reads.len())
            {
                admitted.possible.push((fewest, possible));
            }
            if let Some((reads, chosen)) = trials.best {
                if let Some(known) = options.admitted {
                    known.borrow_mut().insert((tried.module, tried.declaration));
                }
                admitted.known.push((reads, chosen));
            }
        }
        admitted
    }

    /// Gives each argument its place in a candidate, with which of the
    /// candidate's generic parameters the operator's `requires` decides.
    /// `None` where the arguments have no such places.
    fn bind_candidate<'r>(
        &self,
        reading: &AdmissionReading<'_, 'a>,
        (module, declaration, signature): Candidate<'a>,
        given: &'r [Given],
    ) -> Option<(BoundCandidate<'r, 'a>, Vec<bool>)> {
        let declared_in = &self.env.program.modules[module];
        let candidate = &declared_in.declarations[declaration];
        let dependent = dependent_slot(declared_in, signature);
        let bound = bound(signature, reading.public, given, dependent)?;
        // ERR-14 and ERR-15: a checked child's ordinary type is the
        // child's value. A candidate that declares a result slot can
        // take the failure whole. A bare generic does not infer that
        // slot just because the child can fail when read.
        let mut with_results = Cow::Borrowed(given);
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
        // FN-17: a static argument takes a declared function slot.
        // Inference cannot turn an ordinary parameter into that slot.
        // A pack declared for a callback takes one for the callback's
        // own function parameter, as its call would (FN-8).
        if with_results.iter().zip(&bound).any(|(given, place)| {
            matches!(given.ty(), Type::Function(_))
                && !matches!(place, Place::Parameter(index) if matches!(signature.parameters[*index].ty, Type::Function(_)))
                && !matches!(place, Place::Pack(index, _) if Some(*index) == dependent)
        }) {
            return None;
        }
        let condition = candidate.requirement(self.env.program);
        let (publicly_decided, payload_parameters) =
            self.decided_parameters(reading, signature, condition.as_ref());
        let tried = BoundCandidate {
            module,
            declaration,
            signature,
            declared_in,
            candidate,
            bound,
            given: with_results,
            condition,
            payload_parameters,
        };
        Some((tried, publicly_decided))
    }

    /// For each generic parameter of a candidate, whether the operator's
    /// `requires` reads what it decides, and whether another form of an
    /// argument can matter to it: nothing for the latter where the reading
    /// takes no result's payload. `condition` is the candidate's own.
    fn decided_parameters(
        &self,
        reading: &AdmissionReading<'_, 'a>,
        signature: &Signature,
        condition: Option<&SourceUse>,
    ) -> (Vec<bool>, Vec<bool>) {
        let program = self.env.program;
        // GEN-5 A6: the operator's `requires` is a condition of the
        // candidate too. A public parameter it reads is decided by the
        // candidate's parameter in that slot, so the generic parameters
        // that one names may need another form (#1834).
        let public_uses: Vec<Location> = reading
            .operator_declaration
            .requirement(program)
            .iter()
            .flat_map(|condition| condition.generic_reads(program))
            .collect();
        let publicly_read: Vec<&Type> = reading
            .public
            .parameters
            .iter()
            .zip(reading.public.candidate_parameters(signature))
            .filter(|(parameter, _)| mentions(&parameter.ty, &public_uses))
            .filter_map(|(_, slot)| Some(&signature.parameters.get(slot?)?.ty))
            .collect();
        let publicly_decided: Vec<bool> = (signature.generics.iter())
            .map(|generic| publicly_read.iter().any(|ty| mentions(ty, &[generic.at])))
            .collect();
        let payload_parameters = if matches!(
            reading.forms,
            ArgumentForms::ConstrainedPayload | ArgumentForms::Payload
        ) {
            // Only an occurrence elsewhere in the signature or a
            // condition can make an open binding need another form.
            // A parameter such as `keep: T` with neither keeps its
            // result whole when another parameter needs a payload.
            let uses: HashSet<Location> = condition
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
        (publicly_decided, payload_parameters)
    }

    /// Resolves the generic parameters and the packs of a candidate from the
    /// arguments (GEN-2), each read in the form that `choose` gives. `None`
    /// where they do not fit it.
    fn take_candidate(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        kept_whole: &[bool],
        choose: &mut dyn FnMut([Option<ResultBinding>; 3]) -> ResultBinding,
    ) -> Option<TakenCandidate<'a>> {
        let (given, bound) = (&*tried.given, &tried.bound[..]);
        let program = self.env.program;
        let widens = |decided: &Type, later: &Type| self.widens(decided, later);
        let rejects_form =
            |generic: &GenericParameter, ty: &Type| tried.rejects_form(program, generic, ty);
        let defaults = |generic: &GenericParameter, found: &[Option<Argument>]| {
            self.trial_default(reading, tried, generic, found)
        };
        let mut taken = instance(
            self,
            tried.signature,
            (tried.module, tried.candidate),
            (given, bound),
            reading.wanted,
            (
                &widens,
                &defaults,
                reading.converting().then_some((
                    self,
                    reading.forms,
                    (&tried.payload_parameters, kept_whole),
                    &rejects_form,
                )),
            ),
            choose,
        )?;
        taken.whole_generics = (reading.forms == ArgumentForms::Payload
            && !reading.options.requirement_probe)
            .then(|| {
                instance(
                    self,
                    tried.signature,
                    (tried.module, tried.candidate),
                    (given, bound),
                    reading.wanted,
                    (&widens, &defaults, None),
                    &mut |_| ResultBinding::Whole,
                )
            })
            .flatten()
            .map(|whole| whole.generics);
        if reflects(tried.declared_in, tried.signature) {
            self.take_reflected_packs(reading, tried, &mut taken)?;
        }
        // Context may leave a pack entry open during inference, but
        // only a complete reading can admit the candidate.
        let incomplete_pack_argument = given.iter().zip(bound).any(|(given, &place)| {
            if !given.by_place {
                return false;
            }
            if !matches!(place, Place::Pack(_, _)) {
                return false;
            }
            parameter_type(tried.signature, &taken.type_packs, place).is_none_or(|ty| !whole(ty))
        });
        (!incomplete_pack_argument).then_some(taken)
    }

    /// The default of a candidate's generic parameter, with what is `found`
    /// of its parameters, and whether it fails.
    fn trial_default(
        &self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        generic: &GenericParameter,
        found: &[Option<Argument>],
    ) -> Option<(Constant, bool)> {
        let signature = tried.signature;
        let own: Vec<_> = signature.generics.iter().map(|own| own.at).collect();
        let unstated = std::cell::Cell::new(false);
        if let Some(default) = generic_default(self.env.program, tried.candidate, generic)
            && let Some(value) = self.law_answer(
                (tried.module, tried.declaration),
                signature,
                &default,
                &|typer, parameter, law| {
                    let given = given_for(&tried.given, &tried.bound, parameter)?;
                    let answer = typer.argument_law(law, given);
                    unstated.set(answer.is_none() && given.function_parameter().is_some());
                    answer
                },
            )
        {
            // GEN-18b, condition 5: with no value here, nothing gives the parameter (GEN-2d).
            if unstated.get() {
                return None;
            }
            let value = value.map_or(ConstantValue::Unknown, ConstantValue::Bool);
            return Some((
                Constant {
                    text: constant_text(&default),
                    value,
                },
                false,
            ));
        }
        // What the call gives the operator, with what is known of the
        // candidate's own parameters.
        let asked = || {
            let map: Vec<_> = (own.iter().copied().zip(found))
                .filter_map(|(at, found)| Some((at, found.as_ref()?)))
                .collect();
            let mut partly = signature.clone();
            for parameter in &mut partly.parameters {
                parameter.ty = placed(substitute_within(&parameter.ty, &map), &own);
            }
            reading.asked_arguments(self, &partly, &tried.given)
        };
        let read =
            self.candidate_default_constant(tried.implementation(reading), generic, found, &asked)?;
        let fails = read.fails(&own, found);
        Some((read.constant, fails))
    }

    /// Resolves the packs that the callbacks given reflect (GEN-17), and
    /// puts them in the parameters and the result that name their members.
    /// `None` where the arguments do not fit them.
    fn take_reflected_packs(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: &mut TakenCandidate<'a>,
    ) -> Option<()> {
        let (signature, given) = (tried.signature, &*tried.given);
        let slots: Vec<_> = tried.bound.iter().map(|place| place.parameter()).collect();
        let mut resolved = operator_packs(
            self.env.program,
            (tried.module, signature),
            &taken.generics,
            given,
            &slots,
        )
        .ok()?;
        taken.callbacks = std::mem::take(&mut resolved.callbacks);
        taken.inferred_inputs = resolved.inferred.take();
        self.hold_reflected_packs(
            signature,
            given,
            &slots,
            (resolved.packs, resolved.reflectors),
            &mut taken.type_packs,
            tried.candidate.kind.role(),
        )
        .ok()?;
        taken.type_packs.sort_by_key(|pack| pack.parameter);
        let fitted = self.fit_pack_literals(
            (tried.module, tried.declaration, tried.candidate, signature),
            &taken.generics,
            &mut taken.type_packs,
            (given, &tried.bound),
            (reading.widening, reading.group),
        );
        if fitted.misfit {
            return None;
        }
        taken.ambiguous_literal = fitted.ambiguous;
        taken.project_members(signature);
        if !fitted.unread_by_type.is_empty() && !self.call_counts_by_type(reading, tried, taken) {
            for (slot, entry, ty) in fitted.unread_by_type {
                taken.type_packs[slot].types[entry] = ty;
            }
            taken.project_members(signature);
        }
        Some(())
    }

    /// Whether the call admits a candidate as `taken` (GEN-5). `None` where
    /// it does not, or where it is not told and never will be: `admitted`
    /// and the reading's options keep what that says of the group, and a
    /// tie the operator refused has `trials` start again with the parameter
    /// in `kept_whole`.
    fn judge_trial(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: &TakenCandidate<'a>,
        (trials, kept_whole): (&mut ReadingTrials<'a>, &mut [bool]),
        admitted: &mut Admissions<'a>,
    ) -> Option<Admits> {
        let AdmissionReading {
            operator,
            operator_declaration,
            public,
            wanted,
            options,
            ..
        } = *reading;
        let declared = (tried.module, tried.declaration);
        let (given, bound) = (&*tried.given, &tried.bound[..]);
        let places = (&taken.type_packs[..], bound);
        // GEN-3, GEN-4: the operator owns its requirements, so
        // a typed call must satisfy the public one, its generic
        // defaults included. A candidate whose public
        // requirement demonstrably fails with this call's
        // resolved inputs is no candidate for it; one the
        // requirement cannot be told of stays admitted.
        let trial = reading.trial(tried, taken);
        let ties_before = self.nullable_ties.count();
        let ties = if options.requirement_probe || taken.whole_generics.is_some() {
            let readable = taken.whole_generics.as_deref();
            let readable = readable.map(|whole| (whole, tried.payload_parameters.as_slice()));
            self.tie_frame(&trial, options.requirement_probe, readable)
        } else {
            TieFrame::default()
        };
        let laws = self.public_laws(reading, tried);
        let ((public_holds, failure), ties) = self.with_tie_frame(ties, |typer| {
            typer.public_requirement_holds(
                (operator, &laws),
                public,
                (&taken.signature, places),
                wanted,
                given,
            )
        });
        if public_holds == Some(false) {
            self.weigh_nested_ties(&trial, &ties, ties_before);
            if ties.keep_refused_whole(kept_whole) {
                trials.restart();
            }
            // GEN-5i, GEN-5j: where only a quantifier failed, the
            // candidate is still judged on A1 to A5, to settle
            // what an integer literal is taken as. It is never
            // selected.
            let (refuses, _) = self.with_tie_frame(TieFrame::default(), |typer| {
                typer.public_types_refuse(
                    (operator, &laws),
                    public,
                    (&taken.signature, places),
                    wanted,
                    given,
                )
            });
            if refuses {
                // GEN-7b, GEN-16: the operator's own condition
                // refuses this candidate for every type.
                if let Some(refused) = options.refused {
                    refused.borrow_mut().insert(declared);
                }
                return None;
            }
        }
        if !self.fits_request(reading, tried, taken) {
            return None;
        }
        match self.unfit_default_taken(reading, tried, taken) {
            Some(true) => {
                // What the operator refuses is not left untold.
                admitted.untold |= public_holds != Some(false);
                return None;
            }
            Some(false) => return None,
            None => {}
        }
        let (admits, ties) = self.with_tie_frame(ties, |typer| {
            typer.admits_call(
                (tried.candidate, tried.signature, taken),
                (operator_declaration, public),
                declared,
                (given, bound, wanted),
                (reading.widening, reading.converting(), options),
            )
        });
        if !matches!(admits, Admits::Misfit | Admits::No) {
            let reads = self.result_reads(tried, taken).len();
            admitted.fits = fewest(admitted.fits, Some(reads));
        }
        // GEN-7b: the operator's own condition is every candidate's.
        if (public_holds == Some(false) || matches!(admits, Admits::No | Admits::Guarded))
            && let Some(refused) = options.refused
        {
            refused.borrow_mut().insert(declared);
        }
        if public_holds == Some(false) {
            return None;
        }
        if !matches!(admits, Admits::Yes | Admits::Unknown(_)) {
            self.weigh_nested_ties(&trial, &ties, ties_before);
            if ties.keep_refused_whole(kept_whole) {
                trials.restart();
            }
            return None;
        }
        // GEN-8c, ERR-9: keep the public failure with this reading
        // until admission determines whether the call needs it.
        if failure == Some(Unvalued::FailedOption) {
            return Some(Admits::Unknown(Some(Unjudged {
                candidate: (operator.module, operator.declaration),
                unvalued: failure,
            })));
        }
        // GEN-18b: a law of the operator's condition that the body does not
        // state is not known there, as one of the candidate's is not.
        if public_holds.is_none()
            && matches!(admits, Admits::Yes)
            && laws.iter().any(|(_, answer)| answer.is_none())
        {
            return Some(Admits::Unknown(None));
        }
        Some(admits)
    }

    /// Whether a candidate as `taken` gives what the call asks: a success it
    /// guarantees, the group's reading, and the callback's signature.
    fn fits_request(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: &TakenCandidate<'a>,
    ) -> bool {
        let (given, bound) = (&*tried.given, &tried.bound[..]);
        if let Some(result) = reading.success
            && !tried.candidate.kind.candidate().is_some_and(|(role, _)| {
                guarantees_success(reading.public, &taken.signature, role, result)
            })
        {
            return false;
        }
        if !reading.group.fits_reading(
            self.env.program,
            given,
            bound,
            &taken.signature,
            &taken.type_packs,
        ) {
            return false;
        }
        // FN-17: a function reference supplies a signature.
        // Contextual operand or result reads do not make it fit.
        reading.wanted.callback.as_ref().is_none_or(|callback| {
            callback.matches(&taken.signature, (given, bound), reading.wanted.place)
                && callback.receiver_admits(
                    self,
                    (reading.operator, reading.public),
                    (
                        (tried.module, tried.declaration, &taken.signature),
                        &taken.generics,
                        &taken.type_packs,
                    ),
                )
        })
    }

    /// GEN-13: a generic value parameter has an ordinary
    /// type, and the default it takes is of that type as
    /// this call resolves it: the `2` of
    /// `<T, const fallback: T = 2>` is no `str`. A default
    /// that is not of the type as it is declared is reported
    /// there, and a call that takes it is not judged
    /// (ERR-9): `true` for one. `None` where each default taken fits.
    fn unfit_default_taken(
        &self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: &TakenCandidate<'a>,
    ) -> Option<bool> {
        let signature = tried.signature;
        taken.defaulted.iter().find_map(|&index| {
            let default =
                self.candidate_default(tried.implementation(reading), &signature.generics[index])?;
            if crate::laws::default_parameter(signature, default.body(), default.used).is_some() {
                return None;
            }
            let (GenericKind::Value(resolved), GenericKind::Value(declared)) = (
                &taken.signature.generics[index].kind,
                &signature.generics[index].kind,
            ) else {
                return None;
            };
            // Read as a value of each type, as it would be read
            // there (EXPR-5): `9007199254740993 + 0` of an
            // `f64` is that `f64`.
            let fits = |ty: &Type| {
                self.typed_value(default.view(), Some(ty))
                    .and_then(|read| crate::constant::fit(read, Some(ty), self.env.program))
                    .is_ok()
            };
            (whole(resolved) && !fits(resolved)).then(|| !fits(declared))
        })
    }

    /// The default a candidate takes, and how far what the call says reads
    /// it (GEN-2, GEN-6).
    fn taken_default(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: &TakenCandidate<'a>,
        admits: Admits,
    ) -> defaults::TakenDefault {
        let signature = tried.signature;
        let wanted = reading.wanted;
        let judged = self.judged_defaults(
            tried.implementation(reading),
            (&taken.generics, &taken.defaulted),
            &|| reading.asked_arguments(self, &taken.signature, &tried.given),
        );
        let mut read = Vec::new();
        if judged.iter().any(defaults::JudgedDefault::in_doubt) {
            read = self.read_by_admission(&reading.trial(tried, taken), wanted.said);
        }
        defaults::TakenDefault::new(
            judged,
            (&reading.operator_declaration.name, tried.candidate.at),
            &|name| {
                let declared = signature.generics.iter().chain(&reading.public.generics);
                if admits == Admits::Yes
                    && defaults::fitted_type_reads(signature, &tried.bound, wanted.place, name)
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
        )
        .of(&taken.defaulted)
    }

    /// The arguments whose result a candidate as `taken` takes (ERR-15).
    fn result_reads(
        &self,
        tried: &BoundCandidate<'_, 'a>,
        taken: &TakenCandidate<'a>,
    ) -> Vec<usize> {
        (tried.given)
            .iter()
            .zip(&tried.bound)
            .enumerate()
            .filter_map(|(position, (given, &place))| {
                let ty = parameter_type(&taken.signature, &taken.type_packs, place)?;
                (!given.by_place
                    && given.explicit.is_none()
                    && (given.reads_child()
                        || matches!(given.ty(), Type::Result { .. })
                            && self.taken(ty, given.ty()).is_some()))
                .then_some(position)
            })
            .collect()
    }

    /// The candidate as one admitted reading chooses it, with the arguments
    /// whose result that reading takes (ERR-15).
    fn chosen_reading(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: TakenCandidate<'a>,
        admits: Admits,
    ) -> (Vec<usize>, Chosen<'a>) {
        let default = self.taken_default(reading, tried, &taken, admits);
        let (given, bound) = (&*tried.given, &tried.bound);
        let reads = self.result_reads(tried, &taken);
        // GEN-5k (R4): whether it reads the T of a `T?` operand.
        let reads_nullable = given.iter().zip(bound).any(|(given, &place)| {
            // CTRL-10: an `if` its place types can be a `T?` too.
            (given.by_place || given.explicit.is_none())
                && parameter_type(&taken.signature, &taken.type_packs, place)
                    .is_some_and(|ty| self.taken(ty, given.ty()) == Some(Taken::Read))
        });
        let valued_anonymous_parameters = given
            .iter()
            .zip(bound)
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
                (node.lambda() && matches!(node.term(), Term::Lambda { result: None, .. }))
                    .then_some(index)
            })
            .collect();
        let chosen = Chosen {
            module: tried.module,
            declaration: tried.declaration,
            declared: tried.signature,
            success: reading.success.cloned(),
            taken: taken.signature,
            generics: taken.generics,
            type_packs: taken.type_packs,
            bound: bound.clone(),
            callbacks: taken.callbacks,
            inferred_inputs: taken.inferred_inputs,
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
            reads_nullable,
            sequence_warnings: Vec::new(),
            valued_anonymous_parameters,
            ambiguous_reads: false,
            ambiguous_literal: taken.ambiguous_literal,
            default,
            nullable_result_fallback: taken.nullable_result_fallback,
            selecting: None,
            unjudged: match admits {
                Admits::Unknown(unjudged) => unjudged,
                _ => None,
            },
        };
        (reads, chosen)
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
        (operator, laws): (OperatorRef, &[(crate::body::Site, Option<bool>)]),
        public: &Signature,
        taken: (&Signature, PackPlaces<'_>),
        wanted: &Wanted,
        given: &[Given],
    ) -> (Option<bool>, Option<Unvalued>) {
        let declaration =
            &self.env.program.modules[operator.module].declarations[operator.declaration];
        if declaration.requirement(self.env.program).is_none() {
            return (Some(true), None);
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
                (laws, &[]),
                &[],
            )
            .map_or((None, None), |(_, holds, why)| (holds, why));
        self.take_back(mark, false);
        told
    }

    /// GEN-5j: true when the public requirement, which does not hold,
    /// fails by a condition that counts with the types, so the candidate
    /// takes no integer literal as this reading has it. False when only a
    /// quantifier over a pack or a struct's fields failed.
    fn public_types_refuse(
        &mut self,
        (operator, laws): (OperatorRef, &[(crate::body::Site, Option<bool>)]),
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
            laws,
            &condition,
        );
        self.take_back(mark, false);
        refuses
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
        let (found, mut packs) =
            self.public_evidence(operator, public, (taken, places), asked, given);
        let arguments = self.complete_public_arguments(operator, public, &packs, found);
        let (arguments, captured) = self.public_packs(public, arguments);
        packs.extend(captured);
        packs.sort_by_key(|pack| pack.parameter);
        (arguments, packs)
    }

    /// GEN-4: collect the same public inputs and packs for inference
    /// and for checking the condition once the candidate is complete.
    fn public_evidence(
        &self,
        operator: OperatorRef,
        public: &Signature,
        (taken, places): (&Signature, PackPlaces<'_>),
        asked: (Option<&Type>, Option<&[Option<Argument>]>),
        given: &[Given],
    ) -> (Vec<Option<Argument>>, Vec<hir::TypePackArgument>) {
        let mut found = self.public_inputs_at_call(public, taken, asked, given);
        let mut packs = super::inference::tuple_pack_bindings(
            &public.generics,
            &mut found,
            &self.env.signature.generics,
        );
        // A call of an operator that reflects a pack is judged with its
        // packs, and what they bind, before its candidates are read
        // ([`Typer::reflected_operator_call`]).
        if !reflects(&self.env.program.modules[operator.module], public) {
            add_value_packs(public, (taken, places), given, &mut packs);
        }
        (found, packs)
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
        let found = self.public_inputs_at_call(public, taken, (expected, written), given);
        self.complete_public_arguments(operator, public, &[], found)
    }

    /// GEN-2: the inputs before requirements and defaults fill any slots.
    fn public_inputs_at_call(
        &self,
        public: &Signature,
        taken: &Signature,
        (expected, written): (Option<&Type>, Option<&[Option<Argument>]>),
        given: &[Given],
    ) -> Vec<Option<Argument>> {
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
        let own: Vec<Location> = public.generics.iter().map(|generic| generic.at).collect();
        // GEN-2, GEN-8: what the call writes of a public generic value
        // parameter decides it, before any inferred type and its default.
        for argument in given {
            let Some(index) = argument.key.generic_parameter(public) else {
                continue;
            };
            let GenericKind::Value(declared) = &public.generics[index].kind else {
                continue;
            };
            // GEN-5 A6: the public guard reads the value in the type
            // inferred from this candidate's inputs.
            let expected = super::inference::generic_value_place(declared, &own, &found);
            let Some(node) = &argument.node else { continue };
            let value = self
                .option_constant(argument, whole(&expected).then_some(&expected))
                .and_then(Result::ok)
                .unwrap_or(ConstantValue::Unknown);
            found[index] = Some(Argument::Constant(Constant {
                text: constant_text(node),
                value,
            }));
        }
        found
    }

    fn complete_public_arguments(
        &self,
        operator: OperatorRef,
        public: &Signature,
        packs: &[hir::TypePackArgument],
        mut found: Vec<Option<Argument>>,
    ) -> Vec<Argument> {
        let declaration =
            &self.env.program.modules[operator.module].declarations[operator.declaration];
        let own: Vec<_> = public.generics.iter().map(|g| g.at).collect();
        // An omitted public value parameter takes its default, read at
        // the operator declaration (GEN-2, GEN-6).
        self.resolve_public_defaults(declaration, public, &own, packs, &mut found);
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

    /// GEN-3c, GEN-4: project what the public condition resolves back
    /// into this candidate's open slots by position, regardless of names.
    /// Use the candidate's reading of literals and its ordered pack entries.
    fn bind_by_operator(
        &self,
        candidate: &Declaration,
        signature: &Signature,
        places: PackPlaces<'_>,
        (given, wanted): (&[Given], &Wanted),
        found: &mut [Option<Argument>],
    ) {
        if found.iter().all(Option::is_some) {
            return;
        }
        let Some((_, Some(operator))) = candidate.kind.candidate() else {
            return;
        };
        let program = self.env.program;
        let unit = &program.modules[operator.module];
        let declaration = &unit.declarations[operator.declaration];
        let Some(Detail::Callable(public)) = unit.details.get(operator.declaration) else {
            return;
        };
        if declaration.requirement(program).is_none() || reflects(unit, public) {
            // Reflected requests already carry their bindings before admission.
            return;
        }
        let known = super::requirements::trial_arguments(&signature.generics, found);
        let map: Vec<_> = signature
            .generics
            .iter()
            .zip(&known)
            .filter(|(g, _)| !matches!(g.kind, GenericKind::Pack { .. }))
            .map(|(g, a)| (g.at, a))
            .collect();
        let taken = in_instance(signature, &map);
        let (mut bound, packs) = self.public_evidence(
            operator,
            public,
            (&taken, places),
            (wanted.place, wanted.said),
            given,
        );
        let open: Vec<_> = bound.iter().map(Option::is_none).collect();
        self.bind_by_requirement(declaration, &public.generics, &packs, &mut bound);
        let map: Vec<_> = public
            .generics
            .iter()
            .zip(&bound)
            .filter_map(|(g, a)| Some((g.at, a.as_ref()?)))
            .collect();
        let resolved: Vec<_> = public
            .generics
            .iter()
            .zip(open)
            .zip(&bound)
            .filter_map(|((g, open), a)| (open && a.is_some()).then_some(g.at))
            .collect();
        if resolved.is_empty() {
            return;
        }
        let parameters = public
            .parameters
            .iter()
            .zip(public.candidate_parameters(signature))
            .filter_map(|(parameter, slot)| {
                Some((&parameter.ty, &signature.parameters.get(slot?)?.ty))
            });
        let packs = super::quantifiers::trial_packs(&public.generics, &packs, &bound);
        let types = PackTypes::new(&public.generics, &packs);
        for (pattern, own) in
            parameters.chain(public.result.as_ref().zip(signature.result.as_ref()))
        {
            if mentions(pattern, &resolved)
                && let Ok(ty) = types.project(pattern, &map)
            {
                infer(own, &ty, &signature.generics, found);
            }
        }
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
    ///
    /// Where the `requires` rules out every reading, the candidate can
    /// still settle what an integer literal is, if it reads each sequence
    /// as the candidates of `group` do (GEN-5i, condition 1). The literals
    /// then take such a reading, found by their types alone. Where neither
    /// that nor its contrary is shown, they keep their own readings.
    fn fit_pack_literals(
        &mut self,
        (module, declaration, candidate, signature): (usize, usize, &Declaration, &Signature),
        generics: &[Argument],
        type_packs: &mut [hir::TypePackArgument],
        (given, bound): (&[Given], &[Place]),
        (widening, group): (bool, CandidateGroup<'_, 'a>),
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
            by_type: None,
        };
        // An unread literal has no type: a set that names it is unknown.
        for literal in &literals {
            type_packs[literal.slot].types[literal.entry] = Type::Unknown;
        }
        let mut found = self.read_pack_literals(&search, type_packs, HashMap::new());
        let excluded = !found.spent && found.readings.is_empty() && found.condition_failed;
        let by_type = excluded && group.requires_reading();
        if by_type {
            let search = PackLiteralSearch {
                by_type: Some(group),
                ..search
            };
            found = self.read_pack_literals(&search, type_packs, found.fits);
        }
        let misfit = !found.spent
            && found.readings.is_empty()
            && if by_type { !found.unproven } else { !excluded };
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
        let mut unread_by_type = Vec::new();
        if by_type && !found.spent && !found.readings.is_empty() {
            let own = literals.iter().zip(own_readings);
            unread_by_type.extend(own.map(|(literal, ty)| (literal.slot, literal.entry, ty)));
        }
        PackLiteralFit {
            ambiguous,
            misfit,
            unread_by_type,
        }
    }

    /// Search the literals' readings from the start, all of them unread.
    /// `fits` is what an earlier search of the same literals tried.
    fn read_pack_literals(
        &mut self,
        search: &PackLiteralSearch<'_>,
        type_packs: &mut [hir::TypePackArgument],
        fits: HashMap<(usize, String), bool>,
    ) -> Found {
        let mut found = Found {
            fits,
            ..Found::default()
        };
        let mut unread: Vec<usize> = (0..search.literals.len()).collect();
        let mut reading = search.own_readings.to_vec();
        self.search_pack_literals(
            search,
            type_packs,
            (&mut unread, &mut reading),
            false,
            &mut found,
        );
        found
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
        if search.ended(found) {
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
            let holds = match search.by_type {
                Some(group) => self.counts_by_type(search, group, type_packs, reading, found),
                None => !branched || self.reading_holds(search, type_packs, found),
            };
            if holds && !found.readings.contains(reading) {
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
                if search.ended(found) {
                    break;
                }
            }
            type_packs[literal.slot].types[literal.entry] = Type::Unknown;
            if let Some(at) = at {
                unread.insert(at, index);
            }
            if search.ended(found) {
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
        if search.by_type.is_some() {
            return self.search_told(search, type_packs) != literals::TypeCondition::Fails;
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
        if let Some(group) = search.by_type {
            fitting.retain(|ty| group.may_read_alike(self.env.program, argument, ty));
        }
        if stated.iter().any(|(_, waits)| *waits) {
            LiteralTypes::Waiting(fitting)
        } else {
            LiteralTypes::Known(fitting)
        }
    }

    /// Whether an argument's type names a generic parameter of the
    /// enclosing declaration, which an instance settles (GEN-7).
    fn gives_generic(&self, given: &[Given]) -> bool {
        given.iter().any(|given| {
            (self.env.signature.generics.iter()).any(|generic| mentions(given.ty(), &[generic.at]))
        })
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
        let generic_operand = !admitted.possible.is_empty() && self.gives_generic(given);
        if let Some(rejects) = self.required_default(&mut admitted, generic_operand) {
            return (vec![rejects], false);
        }
        let exact =
            |left: &Chosen<'_>, right: &Chosen<'_>| self.exact_match(left, right, given, widening);
        let structurally_outranks = |left: &Chosen<'_>, right: &Chosen<'_>| {
            selection::outranks(
                (left.declared, &left.taken, &left.type_packs),
                (right.declared, &right.taken, &right.type_packs),
                public,
                &|supplied, left, right| parent_order(program, supplied, left, right),
                |left_index, right_index| {
                    given.iter().zip(&left.bound).zip(&right.bound).find_map(
                        |((argument, left_place), right_place)| {
                            (left_place.parameter() == Some(left_index)
                                && right_place.parameter() == Some(right_index))
                            .then(|| selection::Supplied::of(argument.ty(), &argument.value))
                            .flatten()
                        },
                    )
                },
            )
        };
        let (mut selected, pending) = selection::rank(
            admitted.known,
            admitted.possible,
            generic_operand,
            |chosen| chosen.reads_nullable,
            exact,
            structurally_outranks,
        );
        let untold = admitted.untold || !pending.is_empty();
        let unjudged = pending.iter().find_map(|chosen| chosen.unjudged);
        if widening && selected.len() > 1 {
            self.prefer_widened(&mut selected, given);
        }
        // GEN-5: of candidates with the same parameter types, prefer
        // the one the operands can call directly (FN-4, FN-6).
        let mixed = self.modes.graph() || self.modes.value_code() || template_role.is_some();
        if mixed && selected.len() > 1 {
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

    /// GEN-5: "Among candidates that tie and differ only in which
    /// integer literals they take as an `f64`, the one that takes every
    /// one of them as an `f64` is selected." So `1 + 2` where an `f64`
    /// is expected is the candidate for two `f64`, and not a tie with
    /// those that widen one literal.
    ///
    /// `selected` is the tied candidates, and is left as it is where
    /// they differ in anything else, or no one of them widens every
    /// literal.
    fn prefer_widened(&self, selected: &mut Vec<Chosen<'a>>, given: &[Given]) {
        if selected
            .iter()
            .any(|chosen| chosen.taken.result != selected[0].taken.result)
        {
            return;
        }
        // GEN-5h.4: ignore places on which all candidates agree. A
        // generic option has a fitted value in each chosen instance,
        // both for a written call and for a requirement without HIR.
        let mut widest: Vec<usize> = (0..selected.len()).collect();
        for (position, argument) in given.iter().enumerate() {
            let types: Vec<_> = selected
                .iter()
                .map(|chosen| {
                    argument_place_type(&chosen.taken, &chosen.type_packs, chosen.bound[position])
                })
                .collect();
            if types.iter().all(|ty| *ty == types[0]) {
                continue;
            }
            if matches!(selected[0].bound[position], Place::Generic(_)) {
                // GEN-5h.2,4: a winning reading must take every differing
                // entry as float. Comparing the fitted trees also handles
                // crossed tuples, where no candidate widens every entry.
                let values: Option<Vec<_>> = selected
                    .iter()
                    .map(|chosen| {
                        let Place::Generic(slot) = chosen.bound[position] else {
                            return None;
                        };
                        let Argument::Constant(value) = &chosen.generics[slot] else {
                            return None;
                        };
                        Some(&value.value)
                    })
                    .collect();
                let Some(values) = values else { return };
                widest.retain(|&index| {
                    values
                        .iter()
                        .all(|value| widens_default_literals(value, values[index]))
                });
            } else if !argument.by_place
                && argument.explicit.is_none()
                && is_integer_literal(&argument.value)
            {
                widest.retain(|&index| types[index].is_some_and(accepts_float));
            } else {
                return;
            }
        }
        // GEN-5e.3: a literal preference cannot reverse opposite
        // exact matches. Compare just the proposed winner with its peers.
        if let [only] = widest[..]
            && selected.iter().all(|other| {
                self.exact_match(&selected[only], other, given, true) == Specific::Same
            })
        {
            let chosen = selected.swap_remove(only);
            selected.clear();
            selected.push(chosen);
        }
    }

    /// GEN-5 A3 to A5, GEN-6, UNIT-8: whether `signature`, the candidate
    /// as the call takes it, fits the call before its `requires` is told:
    /// its result fits the place and the operator's own requirement of
    /// it, each supplied argument fits its parameter, and each parameter
    /// left out has a default or was declared nullable.
    /// [`Typer::admits_call`] asks this first; a nested tie asks it of the
    /// call once read (#1886).
    pub(super) fn fits_call(
        &mut self,
        (module, candidate, written, signature): (usize, &Declaration, &Signature, &Signature),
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
        // Match each supplied argument, including every entry a pack captures.
        let value_candidate = candidate.kind.role() == Some(Role::Value);
        for (given, &place) in given.iter().zip(bound) {
            if place == Place::OperatorGeneric {
                continue;
            }
            let ty = argument_place_type(signature, type_packs, place);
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
        signature
            .parameters
            .iter()
            .enumerate()
            .filter(|(_, parameter)| parameter.pack.is_some())
            .all(|(index, parameter)| {
                let count = bound
                    .iter()
                    .filter(|place| place.parameter() == Some(index))
                    .count() as u64;
                let (minimum, maximum) = pack_bounds(parameter, &signature.generics, None);
                count >= minimum && maximum.is_none_or(|maximum| count <= maximum)
            })
            && self.fixed_candidate_inputs_supplied(
                (signature, written),
                (operator, public),
                bound,
                wanted
                    .callback
                    .as_ref()
                    .and_then(|callback| callback.reflected),
            )
    }

    /// True when the candidate `signature`, of an operator whose public
    /// signature is `public`, admits a call that gives it `given` and of
    /// which `wanted` is expected (GEN-5). With `widening`, an integer
    /// literal is admitted where an `f64` is taken (EXPR-5). A
    /// requirement probe takes the requested result as written, so no
    /// candidate's implicit result or nullable read admits it (GEN-16).
    fn admits_call(
        &mut self,
        (candidate, written, taken): (&Declaration, &Signature, &TakenCandidate<'_>),
        (operator, public): (&Declaration, &Signature),
        (module, declaration): (usize, usize),
        (given, bound, wanted): (&[Given], &[Place], &Wanted),
        (widening, converting, options): (bool, bool, AdmissionOptions<'_>),
    ) -> Admits {
        let requirement_probe = options.requirement_probe;
        let signature = taken.signature.as_ref();
        let generics = taken.generics.as_slice();
        let type_packs = taken.type_packs.as_slice();
        if !self.fits_call(
            (module, candidate, written, signature),
            (operator, public),
            type_packs,
            (given, bound, wanted),
            (widening, converting, requirement_probe),
        ) {
            return Admits::Misfit;
        }
        // ERR-9: after A1–A5, a failed dependent option belongs to
        // this candidate even where it declares no guard.
        if taken.failed_option {
            return Admits::Unknown(Some(Unjudged {
                candidate: (module, declaration),
                unvalued: Some(Unvalued::FailedOption),
            }));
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
        let laws = self.candidate_laws((module, declaration), signature, &condition, given, bound);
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
        // GEN-7b: what the body states of its own parameters, `N != 0`,
        // holds of a candidate that asks the same of them (#778).
        let stated = self.stated_parts((module, declaration), (generics, type_packs), &condition);
        let program = self.env.program;
        // GEN-6: the value an option parameter has at this call: what the
        // call gives it, or its default, the candidate's and then, for one
        // of the operator's own parameters, the operator's. `None` when it
        // is no constant this pass reads. Generic value parameters are
        // supplied through `generics` in `requires_told_with_options`.
        let option_names = condition_option_names(program, &condition, &signature.parameters);
        let mut options: Vec<super::requirements::CandidateOption> = Vec::new();
        for name in &option_names {
            let Some(index) = signature
                .parameters
                .iter()
                .position(|parameter| parameter.name == *name)
            else {
                continue;
            };
            let ty = &signature.parameters[index].ty;
            let argument = bound
                .iter()
                .position(|&place| place == Place::Parameter(index));
            let value = if let Some(position) = argument {
                self.option_constant(&given[position], Some(ty))
                    .and_then(Result::ok)
            } else {
                // A default and the file it is written in: the candidate's,
                // or else the operator's.
                let default =
                    default_at(program, candidate, &signature.parameters[index]).or_else(|| {
                        declared[index]
                            .and_then(|parameter| default_at(program, operator, parameter))
                    });
                match default {
                    Some(default) => self.read_value(default.view(), Some(ty)).ok(),
                    // Written `T?` and left out: it is null.
                    None => Some(ConstantValue::Null),
                }
            };
            if let Some(value) = value {
                options.push((name.clone(), ty.clone(), value));
            }
        }
        // GEN-3: a condition not told is no admission either way. What the
        // call leaves open, an option given at run time or a type of the
        // caller's, is for the caller to settle. Where it leaves nothing
        // open the condition is one this compiler cannot judge, which is
        // not taken to hold: the call says so where that candidate could be
        // the one it takes ([`selection::rank`]). A requirement the
        // condition names can be what is not judged.
        let earlier = self.solver.replace_unjudged(None);
        let misdeclared = self.solver.misdeclared();
        // GEN-3, GEN-3e, GEN-7b, GEN-7c: judge every candidate `requires`
        // through `requires_holds` (via `requires_told_with_options`), so
        // substituted compound types mentioning the caller's own generic
        // parameters keep their symbolic identity during recursive
        // self-calls while unsupplied parameters stay unknown.
        let (held, unvalued) = self
            .requires_told_with_options(
                (module, declaration),
                (generics, type_packs),
                (&laws, &stated),
                &options,
            )
            .map_or((None, None), |(_, held, unvalued)| (held, unvalued));
        // ERR-9: the operator the condition names is reported where
        // it is declared.
        let reported = self.solver.misdeclared() > misdeclared;
        let below = self.solver.replace_unjudged(earlier);
        match held {
            Some(true) => Admits::Yes,
            Some(false) if option_guard || quantified => {
                // GEN-5i, GEN-5j: a failed guard can settle R3 only if
                // the types alone do not rule out the integer reading.
                // The written signature distinguishes sizes from options.
                if !widening
                    && literals::has_literals(given)
                    && self.types_told((module, declaration), written, (generics, type_packs))
                        == literals::TypeCondition::Fails
                {
                    Admits::No
                } else {
                    Admits::Guarded
                }
            }
            Some(false) => Admits::No,
            None => {
                // One rejected where it is written is not reported again
                // at a call (ERR-9).
                if super::requirements::rejected_where_written(self.results.diagnostics, &condition)
                {
                    return Admits::Unknown(below);
                }
                let constant = unvalued.filter(|why| *why != Unvalued::Option);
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
                        && option_names.iter().all(|name| {
                            options.iter().any(|(option, _, value)| {
                                option == name
                                    && super::requirements::resolved_default_constant(value)
                            })
                        })
                };
                let own = (constant.is_some() || below.is_none() && !reported && known())
                    .then_some(Unjudged {
                        candidate: (module, declaration),
                        unvalued: constant,
                    });
                Admits::Unknown(own.or(below))
            }
        }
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
        let laws = self.candidate_laws(
            trial.candidate,
            trial.taken,
            condition,
            trial.given,
            trial.bound,
        );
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
                Some(position) => self
                    .option_constant(&trial.given[position], Some(ty))
                    .and_then(Result::ok),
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

    /// Whether an argument fits its candidate slot at this precision and with
    /// the operand's allowed read forms (GEN-5, FN-17, ERR-15, TYPE-10).
    fn candidate_argument_admits(
        &mut self,
        given: &Given,
        place: Place,
        ty: &Type,
        (widening, converting): (bool, bool),
        value_candidate: bool,
        constant: bool,
    ) -> bool {
        // GEN-16h.3: hold a requirement's constant to this candidate's
        // type, just as when binding its generic argument.
        if matches!(place, Place::Generic(_))
            && let Some(readings) = &given.constant
        {
            // TYPE-10: a name keeps its declared list sizes at every
            // depth. Only a written aggregate can take new entry places.
            if given
                .node
                .as_ref()
                .is_some_and(|node| node.ungrouped().is_name())
                && let Some((actual, _)) = &readings.original
                && !self.admits(ty, actual)
            {
                return false;
            }
            let value = match self.option_constant(given, Some(ty)) {
                Some(Ok(value)) => value,
                Some(Err(Fault::Failed)) => return true,
                _ => return false,
            };
            // GEN-5h, GEN-5i: only the second pass admits an integer
            // literal widened to float, even if the exact fit failed A6.
            return widening
                || readings.original.as_ref().is_none_or(|(_, raw)| {
                    raw.value.same(&value) == Some(true)
                        || !widens_default_literals(&raw.value, &value)
                });
        }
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
            // EXPR-35: a slice of a fixed-size list is a `list<T>` but where
            // the place expects a fixed-size one.
            _ if given.by_place && !(given.sliced() && !slices::fixed_list(ty)) => {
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
        // TYPE-12: any connection crosses to a `signal`.
        let value = if is_signal(ty) {
            self.fit_input(value, ty, "its place")
        } else {
            self.fit(value, ty, "its place")
        };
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
        // GEN-2: the others are tried in the order the candidate declares
        // them, whatever order the call names them in.
        let mut other: Vec<_> = functions
            .filter(|(_, (argument, _))| argument.dependent_callback.is_none())
            .collect();
        other.sort_by_key(|(_, (_, slot))| slot.parameter());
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
                let anonymous_entries: Vec<_> = reading
                    .supplied
                    .iter()
                    .map(|&index| &checking[index])
                    .filter(|argument| self.forwarded_function(argument))
                    .filter_map(|argument| argument.node.as_ref())
                    .filter(|node| node.ungrouped().lambda())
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
                    anonymous_entries: &anonymous_entries,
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
    pub(super) fn select_with_types(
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
                given.gives_on = given.function_parameter();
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
            return AtInstance::Selected(Box::new(chosen), given, place);
        }
        if let Err(report) = self.dictionary_get_fallback(operator, public, &candidates, &given) {
            return AtInstance::Rejected(*report);
        }
        // Named as the operator is declared: a symbol stands for it.
        let name = &program.modules[operator.module].declarations[operator.declaration].name;
        let (sites, found) = (
            (name.as_str(), selecting.name),
            (!candidates.is_empty(), &*selected),
        );
        let mut report = self.no_one_candidate(sites, public, (&given, &wanted), found);
        if selected.is_empty() {
            let operator = (operator.module, operator.declaration);
            report = self.with_law_note(report, operator, public, &given);
            report
                .notes
                .extend(self.tied_candidates(public, &candidates, &given, &wanted));
        }
        AtInstance::Rejected(report)
    }

    /// GEN-34 (proposed), condition 7: for the report of a call that no
    /// candidate admits, a note of each candidate whose alternatives fit
    /// with none best.
    pub(super) fn tied_candidates(
        &self,
        public: &Signature,
        candidates: &[Candidate<'_>],
        given: &[Given],
        wanted: &Wanted,
    ) -> Vec<String> {
        if given
            .iter()
            .any(|arg| !arg.by_place && !arg.by_function && !whole(arg.ty()))
        {
            return Vec::new();
        }
        let program = self.env.program;
        // A diagnostic retry must not spend paths of the enclosing call.
        let _report = crate::program::WitnessAllowance::enter(program);
        let tied = |&(module, declaration, signature): &Candidate<'_>| {
            let unit = &program.modules[module];
            let candidate = &unit.declarations[declaration];
            if !candidate
                .written_condition(program)?
                .operations()
                .any(|term| term.predicate() == Some(Predicate::Membership))
            {
                return None;
            }
            let bound = bound(signature, public, given, dependent_slot(unit, signature))?;
            let (found, packs, _) = candidate_bindings(
                self,
                signature,
                (module, candidate),
                (given, &bound),
                wanted,
                (&|earlier, later| self.widens(earlier, later), None),
                &mut |_| ResultBinding::Whole,
            )?;
            super::requirements::tied_alternatives(
                program,
                candidate,
                &signature.generics,
                &packs,
                &found,
            )
        };
        candidates.iter().filter_map(tied).collect()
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
            // GEN-7l, ERR-9: retain the operation until we have checked
            // it. Reading with the instance already in place loses both
            // the parameter reference and the cause of a failed operation.
            let Ok(read) = self.typed_written_value(node.view(), None) else {
                continue;
            };
            let value = read.value;
            if !value.names_one_of(&own) || matches!(value, ConstantValue::Parameter { .. }) {
                continue;
            }
            let known = (program, &self.constants);
            let Some(fails) = crate::constant::unvalued_when_given(&value, &given, known) else {
                continue;
            };
            let (code, why) = crate::constant::Refused::for_a_call(fails);
            let operator_name =
                &program.modules[operator.module].declarations[operator.declaration].name;
            return Some(error(
                Category::Type,
                code,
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

/// What a call selected for each instance ([`Selecting`]) selects in one
/// instance ([`Typer::select_at_instance`]).
pub(super) enum AtInstance<'a> {
    /// The one most-specific candidate admitted, the call's arguments as
    /// it takes them, and the output it was asked for (GEN-8).
    Selected(Box<Chosen<'a>>, Vec<Given>, Option<Type>),
    /// None is admitted, or more than one most-specific candidate is
    /// admitted equally: the report, at the call's operator.
    Rejected(hgl_diagnostics::Diagnostic),
    /// Which candidates admit it is not told, as it is not where the
    /// call is written with those types: a constant a condition
    /// compares that this compiler does not work out. The call is not
    /// judged.
    Untold,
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

/// How one candidate's pack literals settled at the current literal precision.
#[derive(Default)]
struct PackLiteralFit {
    /// A literal and two admitted types, where the readings are ambiguous.
    ambiguous: Option<AmbiguousLiteral>,
    /// A literal fits no admitted type at this precision.
    misfit: bool,
    /// Where the literals are read by type (GEN-5i): the pack, the entry and
    /// the type each has where the whole call does not show that this counts.
    unread_by_type: Vec<(usize, usize, Type)>,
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
    /// Set where the literals are read by their types alone, the `requires`
    /// having ruled out every reading: the group whose reading of each
    /// sequence they take (GEN-5i).
    by_type: Option<CandidateGroup<'s, 's>>,
}

impl PackLiteralSearch<'_> {
    /// Whether nothing further is read: the allowance is spent, or there
    /// are readings enough, two to show an ambiguity and one by type.
    fn ended(&self, found: &Found) -> bool {
        let enough = if self.by_type.is_some() { 1 } else { 2 };
        found.spent || found.readings.len() >= enough
    }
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
        .and_then(super::pack_entries::pack_key_argument)?;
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
    /// By type, a reading was neither shown to count at R3 nor shown not to.
    unproven: bool,
    /// Each partial reading followed, written out: which literals are
    /// read, and as what.
    visited: HashSet<String>,
    /// Whether each literal, by its index, is a value of each type tried,
    /// written out.
    fits: HashMap<(usize, String), bool>,
}

/// What a call gives a parameter, by its operand.
#[ext(GivenOperands)]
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

    /// GEN-18b: the function parameter of the enclosing body this argument
    /// gives on, if it is one.
    pub(super) fn function_parameter(&self) -> Option<usize> {
        self.gives_on.or(match &self.value.kind {
            ExprKind::StaticCallable(callee) => match callee.as_ref() {
                Callee::Parameter { parameter, .. } => Some(*parameter),
                _ => None,
            },
            _ => None,
        })
    }

    pub(super) fn operand<'p>(&self, program: &'p Program) -> Option<super::Written<'p>> {
        let node = self.node.as_ref()?;
        Some(program.operand_use(node.owner, node.used))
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

    /// The written numeric type still supplies context when the selected
    /// candidate takes the resulting value through a wider parameter.
    pub(super) fn reread_place<'t>(&'t self, candidate: &'t Type) -> &'t Type {
        let written = self.explicit.as_ref().filter(|_| !self.by_place);
        written.unwrap_or(candidate)
    }

    /// An argument that contributes a type when resolving a bare callback.
    pub(super) fn inference_type(&self) -> &Type {
        if self.type_evidence {
            self.explicit.as_ref().unwrap_or(self.ty())
        } else {
            &Type::Unknown
        }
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

/// IDX-4 (hgl_core) requires a supplied fallback with the dictionary's
/// exact value type. A literal can take its expected type under EXPR-5.
fn exact_dictionary_fallback(signature: &Signature, given: &[Given], bound: &[Place]) -> bool {
    given.iter().zip(bound).any(|(argument, place)| {
        place.parameter() == Some(2)
            && !argument.node.as_ref().is_some_and(written_null)
            && dictionary_fallback_type(argument, &signature.parameters[2].ty)
    })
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
                (None, Some(actual)) if self.open_result => {
                    self.result_shapes.iter().all(|shape| agree(shape, actual))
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
                defaulted: Vec::new(),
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
pub(super) fn keeps_function_read(value: &Expr, template: &FunctionType) -> bool {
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

/// GEN-5, GEN-6: the resolved input type, including a generic value option.
fn argument_place_type<'a>(
    signature: &'a Signature,
    packs: &'a [hir::TypePackArgument],
    place: Place,
) -> Option<&'a Type> {
    match place {
        Place::Generic(index) => match &signature.generics[index].kind {
            GenericKind::Value(ty) => Some(ty),
            _ => None,
        },
        _ => parameter_type(signature, packs, place),
    }
}

/// The type of one argument of the instantiated signature, including
/// the corresponding type from a heterogeneous pack (GEN-10).
pub(super) fn parameter_type<'a>(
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
    pub(super) success: Option<Type>,
    /// Its signature as this call takes it: what its generic
    /// parameters stand for put in place.
    pub(super) taken: std::borrow::Cow<'s, Signature>,
    /// What each of its generic parameters stands for at this call.
    pub(super) generics: Vec<Argument>,
    /// The ordered types of each heterogeneous pack (GEN-10).
    pub(super) type_packs: Vec<hir::TypePackArgument>,
    /// Candidate slots in written argument order.
    pub(super) bound: Vec<Place>,
    /// The concrete named pack of a static callback, when it has one.
    pub(super) callbacks: Vec<(usize, hir::TypePackArgument)>,
    /// The trial's bare callback reads. Only the admitted candidate supplies them.
    pub(super) dependent_callbacks: Vec<(usize, Expr)>,
    /// Observations made while reading those same callbacks (FN-17).
    pub(super) callback_reports: Vec<Event>,
    /// The dependent callback slot and the inputs inferred in this trial (GEN-5m).
    inferred_inputs: Option<Box<InferredInputs>>,
    /// Public defaults and generics as resolved with this candidate's callback.
    pub(super) public_generics: Option<Vec<Argument>>,
    /// The public reflection's keys and prefix from that same callback trial.
    pub(super) public_type_packs: Vec<hir::TypePackArgument>,
    /// Number of result operands this arrangement takes as payloads (ERR-15).
    result_reads: usize,
    /// Whether this arrangement reads the T of a `T?` operand (ERR-12, GEN-5k).
    reads_nullable: bool,
    /// List readings that took precedence over a viable set (GEN-5, WRITE-7).
    pub(super) sequence_warnings: Vec<Diagnostic>,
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
    pub(super) selecting: Option<Box<Selecting>>,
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
        &defaults::CandidateDefault<'_>,
        Option<(
            &Typer<'_>,
            ArgumentForms,
            (&[bool], &[bool]),
            &dyn Fn(&GenericParameter, &Type) -> bool,
        )>,
    ),
    choose: &mut dyn FnMut([Option<ResultBinding>; 3]) -> ResultBinding,
) -> Option<TakenCandidate<'s>> {
    let generics = &signature.generics;
    let mut trial = TakenCandidate {
        signature: Cow::Borrowed(signature),
        generics: Vec::new(),
        type_packs: Vec::new(),
        defaulted: Vec::new(),
        failed_option: false,
        nullable_result_fallback: false,
        whole_generics: None,
        callbacks: Vec::new(),
        inferred_inputs: None,
        ambiguous_literal: None,
    };
    if generics.is_empty() {
        return Some(trial);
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
    trial.failed_option = fit_option_values(
        typer,
        generics,
        (given, bound),
        wanted.callback.as_ref(),
        &own,
        &mut found,
    )?;
    let defaulted = typer.settle_candidate_omitted(
        declaration,
        generics,
        (&type_packs, &[]),
        &own,
        defaults,
        &mut found,
    );
    let resolved: Vec<Argument> = found.into_iter().collect::<Option<_>>()?;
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
    trial.signature = Cow::Owned(taken);
    trial.generics = resolved;
    trial.type_packs = type_packs;
    trial.defaulted = defaulted;
    trial.nullable_result_fallback = nullable_result_fallback;
    Some(trial)
}

/// GEN-2d, GEN-6f, GEN-16h: fit written options before resolving defaults.
/// Return whether a written option failed (ERR-9).
fn fit_option_values(
    typer: &Typer<'_>,
    generics: &[GenericParameter],
    (given, bound): (&[Given], &[Place]),
    callback: Option<&CallbackRequest<'_>>,
    own: &[Location],
    found: &mut [Option<Argument>],
) -> Option<bool> {
    let mut failed_option = false;
    for (index, generic) in generics.iter().enumerate() {
        let GenericKind::Value(ty) = &generic.kind else {
            continue;
        };
        if found[index].is_none() {
            continue;
        }
        let expected = || super::inference::generic_value_place(ty, own, found);
        let value = if let Some(option) = callback.and_then(|request| {
            request
                .values
                .iter()
                .find(|option| option.name == generic.name)
        }) {
            option.fit(typer, &expected()).ok()?
        } else if let Some(position) = bound
            .iter()
            .position(|place| *place == Place::Generic(index))
            && given[position].node.is_some()
            && (crate::type_facts::mentions_any(ty)
                || given[position]
                    .constant
                    .as_ref()
                    .is_some_and(|read| read.failed.contains(ty)))
        {
            let argument = &given[position];
            // EXPR-5: both written calls and requirement witnesses take
            // the type found by the candidate's output and operands.
            match typer.option_constant(argument, Some(&expected()))? {
                Ok(value) => value,
                // UNIT-13: written calls keep their own diagnostics, including
                // a failure at the declaration of a named constant. Only a
                // requirement witness can expose a new ERR-9 here.
                Err(_) if argument.constant.is_none() => continue,
                Err(Fault::Failed) => {
                    failed_option = true;
                    continue;
                }
                Err(_) => return None,
            }
        } else {
            continue;
        };
        let Some(Argument::Constant(option)) = &mut found[index] else {
            return None;
        };
        option.value = value;
    }
    Some(failed_option)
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

/// GEN-2b, GEN-12: after the result and operands, each generic
/// option can bind types and sizes in its own pattern. Follow declaration
/// order even where the call names the options in another order.
fn infer_option_bindings(
    generics: &[GenericParameter],
    (given, bound): (&[Given], &[Place]),
    callback: Option<&CallbackRequest<'_>>,
    found: &mut [Option<Argument>],
) {
    for (index, generic) in generics.iter().enumerate() {
        let GenericKind::Value(ty) = &generic.kind else {
            continue;
        };
        if let Some(position) = bound
            .iter()
            .position(|&place| place == Place::Generic(index))
        {
            let option = &given[position];
            let actual = if option.constant.is_some()
                && let Some(node) = &option.node
            {
                let mut actual = option.ty().clone();
                super::inference::counted_option(ty, node.view(), &mut actual);
                actual
            } else {
                super::inference::counted(ty, &option.value, option.ty().clone())
            };
            infer(ty, &actual, generics, found);
        } else if let Some(option) = callback.and_then(|request| {
            request
                .values
                .iter()
                .find(|option| option.name == generic.name)
        }) {
            infer(ty, &option.ty, generics, found);
        }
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
                .option_constant(given, expected)
                .and_then(Result::ok)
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
    // OPS-2 compares lists "whatever the size of each": core's `eq_<T>` and
    // `ne_<T>` take such a pair until core has `compare_` of lists (OPS-14).
    let sizes_compare = Some(module) == typer.env.program.core()
        && matches!(declaration.name.as_str(), "eq_" | "ne_");
    let mut contextual = Vec::new();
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
                if given.by_place && given.explicit.is_none() {
                    contextual.push((generic, position));
                }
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
            // GEN-2b, conditions 3 and 5: an argument of another size than the
            // one that decided the parameter is not admitted.
            if !given.by_place
                && !sizes_compare
                && resized_list(&parameter.ty, actual, generics, &by_argument, &found)
            {
                return None;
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
                // EXPR-9, GEN-2: a candidate supplies the collection
                // reading before its element parameters are known.
                let collection =
                    super::inference::collected(&parameter.ty, &given.value, actual.clone());
                fixed = super::inference::counted(&parameter.ty, &given.value, collection);
                &fixed
            } else if value_candidate
                && matches!(actual.omission_removed(), Type::RollingWindow { .. })
            {
                // TYPE-11, FN-12: a value candidate's parameter binds a
                // window's connection in composition as the list it holds:
                // the `T` of `list<T>` is V, and a bare `T` is `list<V>`
                // (fit::inferred_from). A temporal one takes no window. An
                // omission mark changes nothing here (TYPE-14).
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
    infer_option_bindings(
        generics,
        (given, bound),
        wanted.callback.as_ref(),
        &mut found,
    );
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
        let provisional = typer.arguments_for_reflection(owner, declaration, signature, &found);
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
        if !contextual.is_empty() && reflects(owner, signature) {
            typer.bind_before_literal_fit(declaration, generics, &type_packs, &contextual, found);
        } else {
            typer.bind_by_requirement(declaration, generics, &type_packs, found);
        }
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
    typer.bind_by_operator(
        declaration,
        signature,
        (&type_packs, bound),
        (given, wanted),
        &mut found,
    );
    type_packs.extend(super::inference::tuple_pack_bindings(
        generics,
        &mut found,
        &typer.env.signature.generics,
    ));
    type_packs.sort_by_key(|pack| pack.parameter);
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
pub(super) fn is_integer_written(node: &SourceUse) -> bool {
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
            let tree =
                crate::tests::store(&format!("module m\nconst fn f(x: i64) -> i64 => {expr}\n"));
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
            form: crate::hir::Form::Named,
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
        let program = crate::tests::analyse_files(&sources, &[file], &mut diagnostics);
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
