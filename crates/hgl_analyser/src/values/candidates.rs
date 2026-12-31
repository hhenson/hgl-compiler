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
    MemberTypes, agree, bind_result, names_parameter, substitute_within, weight,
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

mod adapting;
pub(super) use adapting::undecided;
mod admission;
mod at_instance;
pub(super) use at_instance::AtInstance;
pub(crate) use at_instance::in_instance;
mod binding;
mod defaults;
pub(super) use defaults::{
    FailedDefault, Implementation, Read, TakenDefault, reads_open_value, settled_operator_error,
};
mod exact;
use exact::callback_input_from_arguments;
mod inferred_bindings;
use inferred_bindings::{candidate_bindings, instance};
mod listed;
mod literals;
mod pack_literals;
use pack_literals::AmbiguousLiteral;
pub(super) use pack_literals::form_admits;
mod packs;
mod parent_order;
use parent_order::parent_order;
mod public_conditions;
mod report;
mod sequence_readings;
mod slices;
mod success;
mod tag_tests;
pub(super) use success::{
    ParameterTypes, callback_result, guarantees_success, homogeneous_candidate_pack,
    parameter_types, payload_fits, success_pattern,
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

/// GEN-5h.2 and GEN-5l.2: the field places a candidate supplies to a constructor.
fn constructor_field_places(
    program: &Program,
    constructor: (usize, usize),
    expected: &Type,
) -> Option<Vec<Type>> {
    let Type::Named {
        module,
        declaration,
        arguments,
        widths,
        ..
    } = not_null(Some(expected))?
    else {
        return None;
    };
    if (*module, *declaration) != constructor {
        return None;
    }
    let Detail::Struct(read) = &program.modules[*module].details[*declaration] else {
        return None;
    };
    program.specialized_members(read, arguments, widths.as_deref())
}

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
    accepts_float, checked_child_result, field_value_type, fixed_list_for_parameter,
    fixed_list_for_unsized, is_integer_literal, matches_template, not_null, operator_callback_type,
    placed, whole,
};
use super::forms::Taken;
use super::inference::{
    defaulted_argument, infer_from_place, mentions, pack_bounds, resized_list, unsaid,
    widening_input,
};
use super::lifting::preferred_call_role;
use super::operators::ReflectedCall;
use super::read_results::Event;
use super::requests::{Requested, from_place};
use super::requirement_solver::{AdmissionFrame, Testing, Unjudged};
use super::requirements::{Condition, GuardFacts, Unvalued, holds, intersect_results};
pub(super) use super::selection::Settled;
use super::selection::{self, Specific};
use super::shared_packs::{is_pack, reopen_where};
use super::slots::Takes;
use super::unification::{
    atomic_result_input, bare_parameter, infer, infer_key_parts, infer_whole_packs, result_match,
    settle_atomic_result, type_pack,
};
use super::{Candidate, Typer};
use crate::body::terms::Predicate;
use crate::body::{
    Site, Term,
    terms::{Aggregate, CollectionMode, CoreName, Head, Literal, Operand},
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
    /// GEN-2d.7: a default read before a false guard refused a candidate.
    refused_default: Option<Box<Chosen<'s>>>,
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
        if self.refused_default.is_none() {
            self.refused_default = next.refused_default;
        }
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
    ) -> (Vec<Argument>, Vec<usize>) {
        let asked = (self.wanted.place, self.wanted.said);
        let found = typer.public_inputs_at_call(self.public, taken, asked, given);
        typer.public_arguments(self.operator, self.public, &[], found)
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
            defaulted: &taken.defaulted,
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
            field_category: &|_, _| None,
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
    fn keep_reading(&mut self, possible: bool, reads: Vec<usize>, chosen: Chosen<'a>) {
        if possible {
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
        let sequence = (!options.requirement_probe
            && sequence_readings::may_compete(self.env.program, candidates, given, wanted))
        .then(|| self.sequence_candidates(operator, candidates, given, wanted, options))
        .flatten();
        let selection = sequence.unwrap_or_else(|| {
            let group = CandidateGroup::all(candidates);
            self.admit_reading(operator, group, given, wanted, options)
        });
        let (selected, untold) = &selection.0;
        if selected.len() > 1 && !untold {
            self.tied_repeat(operator, options.frame, selected);
        }
        selection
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
        // CTRL-10, ERR-12: a conditional read by place can still supply
        // a nullable operand whose payload decides a generic parameter.
        let has_forms = has_results
            || given
                .iter()
                .any(|argument| matches!(argument.ty(), Type::Nullable(_)));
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
                            named_spread: wanted.named_spread,
                            said: guard.as_deref().or(wanted.said),
                            place: request.place.as_ref().or(wanted.place),
                            among: intersect_results(request.result_sets.iter().cloned()),
                            explicit_result: wanted.explicit_result,
                            lifted: (wanted.lifted.clone())
                                .map(|lifted| lifted.asking(request.place.as_ref())),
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
            named_spread: wanted.named_spread,
            said: wanted.said,
            place: Some(payload),
            among: wanted.among.clone(),
            explicit_result: false,
            lifted: None,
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
        // and a plain value in another. FN-17: keep the callback constraints
        // for both readings and check the complete promise in fits_request.
        // Condition 6: a lifted value function is given the completed success.
        if let Some(result @ Type::Result { value, error }) = not_null(wanted.place)
            && **error == Type::Error
            && (wanted.lifted.as_ref()).is_none_or(|lifted| {
                self.result_passes(&lifted.place, result, options.requirement_probe)
            })
        {
            let payload = Wanted {
                named_spread: wanted.named_spread,
                place: Some(value),
                among: wanted.among.clone(),
                explicit_result: false,
                lifted: None,
                said: wanted.said,
                callback: wanted.callback,
            };
            // A callback must also match any outer nullable in its template.
            let success = if wanted.callback.is_some() {
                wanted.place
            } else {
                Some(result)
            };
            admitted.include(self.admitted_result_form(
                operator,
                group,
                given,
                &payload,
                (widening, forms, options),
                success,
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
            // GEN-5c, condition 5: each listed result in the order written,
            // until one decides the candidate.
            let bare = listed::bare_result(candidate.2).is_some();
            let untold = admitted.untold;
            let mut trials = ReadingTrials::new(keeps_nullables);
            let outputs = self.requested_outputs(&reading, &tried, bare);
            let mut answer = listed::Answer::before(&outputs);
            for listed in outputs {
                if answer.passes_over(listed) {
                    continue;
                }
                let earlier_untold = std::mem::take(&mut admitted.untold);
                // The parameters whose read a tie refused: a reading that keeps
                // one whole is tried too. GEN-5 A6, GEN-2: so is one that keeps
                // whole a parameter the operator's `requires` reads. What that
                // requirement makes of each form is told by the trial, with the
                // operator's generics as the call binds them, from its place,
                // each argument and any widening by a later one (#1834).
                let mut kept_whole = publicly_decided.clone();
                let every_nullable = vec![true; tried.signature.generics.len()];
                trials = ReadingTrials::new(keeps_nullables);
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
                    let Some(taken) = self.take_candidate(
                        &reading,
                        &tried,
                        listed,
                        held,
                        &mut trials.chooser(trial),
                    ) else {
                        continue;
                    };
                    if !answer.takes(listed, bare, &taken) {
                        continue;
                    }
                    let mut guard = None;
                    let Some(admits) = self.judge_trial(
                        &reading,
                        &tried,
                        &taken,
                        (&mut trials, &mut kept_whole),
                        &mut admitted,
                        &mut guard,
                    ) else {
                        continue;
                    };
                    let possible = matches!(admits, Admits::Unknown(_));
                    let refused =
                        matches!(admits, Admits::No | Admits::Guarded | Admits::PublicRefusal);
                    let (reads, mut chosen) = self.chosen_reading(&reading, &tried, taken, admits);
                    // GEN-2d.7: even a false condition may have needed a
                    // failing default before reaching its verdict. Keep
                    // only that failure for required_default.
                    if refused {
                        self.leave_default(&chosen, false);
                        if chosen.default.required && admitted.refused_default.is_none() {
                            admitted.refused_default = Some(Box::new(chosen));
                        }
                        continue;
                    }
                    chosen.guard = guard;
                    trials.keep_reading(possible, reads, chosen);
                }
                if trials.best.is_some() || trials.possible.is_some() {
                    // What an earlier listed result left untold is settled.
                    admitted.untold |= untold;
                    break;
                }
                admitted.untold |= earlier_untold;
                self.settle_output(&reading, &tried, bare, &mut answer);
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
    /// arguments (GEN-2), each read in the form that `choose` gives, with
    /// `listed` as the result that the operator's `requires` lists.
    /// `None` where they do not fit it.
    fn take_candidate(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        listed: Option<&Type>,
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
            (reading.wanted, listed),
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
                    (reading.wanted, listed),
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
            reading.asked_arguments(self, &partly, &tried.given).0
        };
        let read =
            self.candidate_default_constant(tried.implementation(reading), generic, found, &asked)?;
        let known = (self.env.program, &self.constants);
        let fails = read.fails(&own, found, known);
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

    /// Whether the call admits a candidate as `taken` (GEN-5). A refusal
    /// with defaults is returned for its reads alone (GEN-2d). `None` where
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
        guard: &mut Option<Box<GuardFacts>>,
    ) -> Option<Admits> {
        let AdmissionReading {
            operator,
            public,
            operator_declaration,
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
        let program = self.env.program;
        // GEN-6g: a default may belong only to the operator.
        let check_defaults = || {
            !taken.defaulted.is_empty()
                || public.generics.iter().any(|generic| {
                    matches!(generic.kind, GenericKind::Value(_))
                        && generic_default(program, operator_declaration, generic).is_some()
                })
        };
        let mut public_type_refusal = false;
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
            public_type_refusal = refuses;
            // GEN-7b, GEN-16: a type refusal excludes every reading.
            if refuses {
                if let Some(refused) = options.refused {
                    refused.borrow_mut().insert(declared);
                }
                if !check_defaults() {
                    return None;
                }
            }
        }
        if !self.fits_request(reading, tried, taken) {
            return None;
        }
        match self.unfit_default_taken(&reading.trial(tried, taken), reading.wanted.said) {
            Some(true) => {
                // What the operator refuses is not left untold.
                admitted.untold |= public_holds != Some(false);
                return None;
            }
            Some(false) => return None,
            None => {}
        }
        let ((admits, counts), ties) = self.with_tie_frame(ties, |typer| {
            let admits = typer.admits_call(
                (tried.candidate, tried.signature, taken),
                (operator, public, public_holds == Some(false)),
                declared,
                (given, bound, wanted),
                (reading.widening, reading.converting(), options),
                guard,
            );
            let counts = !public_type_refusal && typer.counts_for_literals(&trial, &admits);
            (admits, counts)
        });
        if counts {
            let reads = self.result_reads(tried, taken).len();
            admitted.fits = fewest(admitted.fits, Some(reads));
        }
        // GEN-7b: the operator's own condition is every candidate's.
        if !public_type_refusal
            && (public_holds == Some(false) || matches!(admits, Admits::No | Admits::Guarded))
            && let Some(refused) = options.refused
        {
            refused.borrow_mut().insert(declared);
        }
        if public_holds == Some(false) {
            return (admits == Admits::PublicRefusal && check_defaults()).then_some(admits);
        }
        if !matches!(admits, Admits::Yes | Admits::Unknown(_)) {
            self.weigh_nested_ties(&trial, &ties, ties_before);
            if ties.keep_refused_whole(kept_whole) {
                trials.restart();
            }
            // GEN-2d, EXPR-6: check what the guard read after A1–A5
            // fit, even when a later operand settled it as false.
            return (admits != Admits::Misfit && check_defaults()).then_some(admits);
        }
        // GEN-8c, GEN-17b.5, ERR-9: keep the public failure with this reading
        // until admission determines whether the call needs it.
        if let Some(failure) = failure {
            return Some(Admits::Unknown(Some(failure)));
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

    /// The candidate as one admitted reading chooses it, with the arguments
    /// whose result that reading takes (ERR-15).
    fn chosen_reading(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: TakenCandidate<'a>,
        admits: Admits,
    ) -> (Vec<usize>, Chosen<'a>) {
        let default = self.taken_default(reading, tried, &taken, &admits);
        let (given, bound) = (&*tried.given, &tried.bound);
        let reads = self.result_reads(tried, &taken);
        // GEN-5k (R4): whether it reads the T of a `T?` operand.
        let reads_nullable = given.iter().zip(bound).any(|(given, &place)| {
            // CTRL-10: an `if` its place types can be a `T?` too.
            parameter_type(&taken.signature, &taken.type_packs, place)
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
            guard: None,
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
            test: self
                .solver
                .candidate_test(reading.options.frame, (tried.module, tried.declaration)),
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
    /// True when it holds or the operator states none. If the inputs
    /// cannot settle it, keep any evaluated failure for ranking.
    fn public_requirement_holds(
        &mut self,
        (operator, laws): (OperatorRef, &[(crate::body::Site, Option<bool>)]),
        public: &Signature,
        taken: (&Signature, PackPlaces<'_>),
        wanted: &Wanted,
        given: &[Given],
    ) -> (Option<bool>, Option<Unjudged>) {
        let declaration =
            &self.env.program.modules[operator.module].declarations[operator.declaration];
        if declaration.requirement(self.env.program).is_none() {
            return (Some(true), None);
        }
        let declared_at = declaration.at;
        let asked = (wanted.place, wanted.said);
        let (arguments, packs) = self.public_bindings(operator, public, taken, asked, given);
        let mark = self.mark();
        let _ = self.solver.replace_unjudged(None);
        // GEN-17b.5: retain a reached lookup fault with this trial. Ranking
        // decides whether the reading matters to the call.
        let member_fault = RefCell::new(None);
        let (held, unvalued) = self
            .requires_told_with_options(
                (operator.module, operator.declaration),
                (&arguments, &packs),
                (laws, &[]),
                &[],
                Some(&member_fault),
                None,
            )
            .map_or((None, None), |(_, holds, why)| (holds, why));
        let nested = self.solver.replace_unjudged(None);
        self.take_back(mark, false);
        let member_report = member_fault
            .into_inner()
            .map(|fault| std::rc::Rc::new(Self::pack_member_report(declared_at, &fault)));
        let held = held.filter(|_| member_report.is_none());
        let failure = (member_report.is_some() || unvalued == Some(Unvalued::FailedOption))
            .then_some(Unjudged {
                candidate: (operator.module, operator.declaration),
                unvalued,
                member_report,
            });
        // A nested answer matters only if the public condition remains untold.
        let nested = nested.filter(|why| held.is_none() && why.member_report.is_some());
        (held, failure.or(nested))
    }

    /// GEN-5j: true when the public requirement, which does not hold,
    /// fails by a condition that counts with the types, so the candidate
    /// takes no integer literal as this reading has it. False when only a
    /// quantifier or a condition on an option failed.
    fn public_types_refuse(
        &mut self,
        (operator, laws): (OperatorRef, &[(crate::body::Site, Option<bool>)]),
        public: &Signature,
        taken: (&Signature, PackPlaces<'_>),
        wanted: &Wanted,
        given: &[Given],
    ) -> bool {
        let asked = (wanted.place, wanted.said);
        let (arguments, packs) = self.public_bindings(operator, public, taken, asked, given);
        // GEN-5j: use the same Boolean evaluation as for a candidate,
        // including negations of mixed type and quantifier conditions.
        self.types_told(
            (operator.module, operator.declaration),
            public,
            (&arguments, &packs),
            laws,
        ) == literals::TypeCondition::Fails
    }

    /// The operator's generic arguments at a call that takes a candidate
    /// as `taken` (GEN-2, GEN-4), before a requirement or default adds any.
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
        from_place(public, expected, &supplied, &mut found);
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

    /// `found` completed by requirements and defaults, else unknown, and the slots defaulted.
    pub(super) fn public_arguments(
        &self,
        operator: OperatorRef,
        public: &Signature,
        packs: &[hir::TypePackArgument],
        mut found: Vec<Option<Argument>>,
    ) -> (Vec<Argument>, Vec<usize>) {
        let declaration =
            &self.env.program.modules[operator.module].declarations[operator.declaration];
        let own: Vec<Location> = public.generics.iter().map(|generic| generic.at).collect();
        // An omitted public value parameter takes its default, read at
        // the operator declaration (GEN-2, GEN-6).
        let defaults = self.resolve_public_defaults(declaration, public, &own, packs, &mut found);
        let arguments = public
            .generics
            .iter()
            .zip(found)
            .map(|(generic, value)| {
                value.unwrap_or_else(|| match generic.kind {
                    GenericKind::Value(_) => Argument::Constant(unsaid()),
                    _ => Argument::Type(Type::Unknown),
                })
            })
            .collect();
        (arguments, defaults)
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
        let unjudged = pending.into_iter().find_map(|chosen| chosen.unjudged);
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
                                    program,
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
            (wanted, None),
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
            let map = super::inference::partial_bindings(generics, &found);
            let Type::Function(mut template) = substitute_within(&parameter.ty, &map) else {
                return None;
            };
            if given.dependent_callback.is_none()
                && keeps_function_read(self.env.program, &given.value, &template)
            {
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
                if !self.candidate_result_admits(wanted, partial.result.as_ref(), false)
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

    /// TYPE-10: a candidate may supply a missing extent to a written
    /// collection, provided its element types match the public pattern.
    pub(super) fn takes_extent(&self, candidate: &Type) -> bool {
        self.retried
            && !self.by_place
            && self.explicit.as_ref().is_some_and(|written| {
                super::fit::unsized_at_sized_pattern(candidate, written)
                    && super::fit::fits_declared_input_pattern(candidate, written)
            })
    }

    /// GEN-5g, GEN-8: a candidate can supply a reading for an open slot.
    /// Boxing the whole argument supplies none, so keep the written
    /// context for its siblings in trials and the selected call (EXPR-5).
    pub(super) fn reread_place<'t>(&'t self, candidate: &'t Type) -> &'t Type {
        let Some(written) = &self.explicit else {
            return candidate;
        };
        let keep = if self.by_place {
            matches!(not_null(Some(candidate)), Some(Type::Scalar(Scalar::Any)))
                && super::fit::aggregate_pattern(written)
                && super::fit::has_any_slot(written)
        } else {
            !self.takes_extent(candidate)
        };
        if keep { written } else { candidate }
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
#[derive(PartialEq)]
enum Admits {
    Yes,
    /// Only the operator's guard was reached (GEN-5 A6).
    PublicRefusal,
    /// A type or named-operator condition does not hold. It does not
    /// settle literal precision (EXPR-5, GEN-5).
    No,
    /// A generic value option's or settled quantified reading's condition
    /// does not hold. Its type conditions decide literal precision.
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

impl Admits {
    /// GEN-13: a candidate that otherwise fits remains unjudged when a
    /// field walk exhausts its budget.
    fn storage_limited(candidate: (usize, usize), at: Location) -> Self {
        Self::Unknown(Some(Unjudged {
            candidate,
            unvalued: None,
            member_report: Some(std::rc::Rc::new(crate::key_types::storage_limit(at))),
        }))
    }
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
                && literals::widens_default_literals(&self.value.value, &value)
            {
                Ok(value)
            } else {
                Err(fault)
            }
        })
    }
}

impl CallbackRequest<'_> {
    fn matches(
        &self,
        signature: &Signature,
        (given, bound): (&[Given], &[Place]),
        result: Option<&Type>,
        promised: Option<&Type>,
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
            && match (result, promised.or(signature.result.as_ref())) {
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
        promised: Option<Type>,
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
        let mut actual =
            operator_callback_type(public, taken, declared.kind.role() == Some(Role::Value));
        if promised.is_some() {
            actual.result = promised;
        }
        let callback = Expr {
            ty: Type::Function(Box::new(actual)),
            kind: ExprKind::StaticCallable(std::sync::Arc::new(Callee::Candidate {
                operator: (operator.module, operator.declaration),
                operator_defaulted: Box::default(),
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
pub(super) fn keeps_function_read(
    program: &Program,
    value: &Expr,
    template: &FunctionType,
) -> bool {
    let Type::Function(actual) = &value.ty else {
        return false;
    };
    matches!(value.kind, ExprKind::StaticCallable(_))
        && whole(&value.ty)
        && template.value == actual.value
        && template.parameters.iter().all(|input| whole(input.ty()))
        && template.result.as_ref().is_none_or(whole)
        && matches_template(program, template, actual)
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
/// (FN-4). Two that are equal as written stay the same.
fn same_parameter_types(
    program: &Program,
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
    fn passed(program: &Program, ty: &Type, role: Option<Role>) -> Type {
        let lifted_value = |ty: &Type| super::held::held_type(program, ty);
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
                    && left_types.iter().zip(&right_types).all(|(l, r)| {
                        l == r || passed(program, l, left_role) == passed(program, r, right_role)
                    })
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
/// position (GEN-17). A pack that a tuple captures keeps its types, and a
/// named parameter that shares it gives them the keys of the call, where
/// `width` says that there is one for each (GEN-32, proposed). A pack with a
/// type not known is left out, so that a requirement that reads it is not told.
fn add_value_packs(
    public: &Signature,
    (taken, (type_packs, bound)): (&Signature, PackPlaces<'_>),
    given: &[Given],
    width: &dyn Fn(&hir::TypePackArgument) -> Option<u64>,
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
        let Some(candidate_slot) = slot else {
            continue;
        };
        if let Some(pack) = packs.iter_mut().find(|pack| pack.parameter == generic) {
            if parameter.pack == Some(Pack::Named) {
                let names: Vec<_> = given
                    .iter()
                    .zip(bound)
                    .filter(|(_, place)| place.parameter() == slot)
                    .map(|(argument, _)| argument.key.name())
                    .collect();
                if names.is_empty()
                    && let Some(source) = packs::forwarded(taken, type_packs, candidate_slot)
                    && pack.forwarded_from == source.forwarded_from
                    && pack.types == source.types
                {
                    pack.keys_forwarded = true;
                } else if width(pack) == Some(names.len() as u64) {
                    super::arguments::capture_named_pack_keys(pack, names.into_iter());
                }
            }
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
                    let index = positional_pack.or(dependent).or_else(|| {
                        super::arguments::tuple_named_parameter(signature, |i| taken[i])
                    })?;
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
                    let index = positional_pack.or(dependent).or_else(|| {
                        super::arguments::tuple_named_parameter(signature, |i| taken[i])
                    })?;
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
    /// GEN-16f: the original guard inputs for a possible tie.
    pub(super) guard: Option<Box<GuardFacts>>,
    /// The test that admitted this candidate by its guard (GEN-16d).
    pub(super) test: Option<Box<Testing>>,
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

/// True when an argument is read as the type of the parameter it is
/// given to: `null` and `.member`, which have no type of their own
/// (TYPE-14, TYPE-7), and a sequence or a tuple written out, whose
/// entries are read as the parameter's (EXPR-5, EXPR-9), so that `[1]`
/// is a `list<f64>` or a `set<i64>` where a candidate takes one. A loop
/// also takes its fixed size from that place (EXPR-17). Blocks and
/// conditionals pass the place to their values (CTRL-10).
pub(super) fn typed_by_place(node: &SourceUse) -> bool {
    let node = &node.ungrouped();
    match node.term() {
        _ if node.view().aggregate().is_some() => true,
        Term::Iterate {
            collect: CollectionMode::List,
            ..
        } => true,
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
mod tests;
