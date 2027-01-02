//! The defaults a call takes for generic value parameters when it selects
//! a candidate (GEN-2d, GEN-6g), and the call one of them rejects.

use super::*;
use crate::body::terms::{Head, Operand, Predicate, Primitive, TermId};
use crate::body::{OwnerId, Term};
use crate::constant::{ConstantSubstitution, Constants, NoDefault, Repeated};
use crate::declared::symbolic_argument;
use crate::substitution::Specialization;
use crate::types::{CallArguments, NamedKind};
use crate::values::fit::uninferred;
use crate::values::inference::generic_value_place;
use crate::values::operands::{DeclarationOperands, SourceOperands, branch_has_tail};
use crate::values::read_state::ExpressionFit;
use crate::values::requirements::{PredicateReads, contains_location, tests_its_body};

/// GEN-8: the generic arguments written at an application, as the reading of
/// the default has them: an instance's are in place (GEN-7).
pub(in crate::values) type WrittenArguments<'t> =
    dyn Fn(&SourceUse) -> Option<&'t CallArguments> + 't;

/// GEN-5, EXPR-5: follow only the part of the requested result that
/// reaches this operation. A sibling's place may already be fixed.
fn takes_default_result(
    (program, written): (&Program, &WrittenArguments<'_>),
    default: &SourceUse,
    expected: &Type,
    operation: &SourceUse,
) -> bool {
    if !contains_location(default.at(), operation.at()) {
        return false;
    }
    let reading = (program, written);
    branch_has_tail(default, |tail| {
        if tail.used.term == operation.used.term {
            return names_parameter(expected);
        }
        if tail.view().aggregate().is_some() {
            return tail.view().entries().enumerate().any(|(index, entry)| {
                let place: &Type = match not_null(Some(expected)) {
                    Some(Type::Tuple(types)) => types.get(index).unwrap_or(expected),
                    Some(Type::List { element, .. } | Type::Set(element)) => element,
                    Some(Type::Dict { key, value }) if tail.view().pair() => {
                        if index == 0 {
                            key
                        } else {
                            value
                        }
                    }
                    _ => expected,
                };
                takes_default_result(reading, &entry.retain(), place, operation)
            });
        }
        call_passes_result(reading, tail, expected, operation)
    })
}

/// GEN-8: a generic construction carries its own name instead of a callee.
fn default_callee<'p>(program: &'p Program, call: &SourceUse) -> Option<&'p Binding> {
    call.callee()
        .and_then(|callee| program.binding_of(callee.owner, callee.used))
        .or_else(|| {
            let callee = crate::body::walk::written_callee(call.body(), call.used)?;
            program.binding_of(call.owner, callee)
        })
}

/// GEN-2: a function infers from its result before reading arguments.
/// For `pass<U>(v: U) -> U`, the requested U also selects a call in v, and
/// so does the T of `pass<T>(..)`, whatever result is requested (GEN-8). A
/// constructor's fields have the types its struct is applied to (GEN-2e).
fn call_passes_result(
    (program, written): (&Program, &WrittenArguments<'_>),
    call: &SourceUse,
    expected: &Type,
    operation: &SourceUse,
) -> bool {
    // A `Boxed<T>(v: ..)` has its callee's name at the construction itself.
    let list = call.construction();
    let Some(Binding::Declarations {
        module,
        declarations,
    }) = default_callee(program, call)
    else {
        return false;
    };
    let argument = list
        .view()
        .arguments()
        .enumerate()
        .find(|(_, (_, argument))| contains_location(argument.at(), operation.at()))
        .map(|(position, (label, value))| {
            let key = label.map_or(Key::Position(position), |label| {
                Key::Name(label.text.as_ref().to_string())
            });
            (key, value.retain())
        });
    let Some((key, argument)) = argument.or_else(|| {
        list.configuration()
            .find(|(_, value)| contains_location(value.at(), operation.at()))
            .map(|(label, value)| (Key::Configuration(label.text.as_ref().to_string()), value))
    }) else {
        return false;
    };
    let given = written(call).map_or(&[][..], |call| &call.arguments);
    declarations.iter().any(|&index| {
        let applied;
        let (generics, slots, result, place) = match &program.modules[*module].details[index] {
            Detail::Callable(signature) => {
                let (Some(result), Some(slot)) =
                    (&signature.result, key.input_parameter(signature))
                else {
                    return false;
                };
                (
                    &signature.generics,
                    signature.written_generics(),
                    result,
                    &signature.parameters[slot].ty,
                )
            }
            Detail::Struct(read) => {
                // A constructor takes its fields by name alone.
                let Key::Name(name) = &key else {
                    return false;
                };
                let member = read.members.iter().find(|member| member.name == *name);
                let Some(place) = member.map(|member| &member.ty) else {
                    return false;
                };
                applied = Type::Named {
                    name: program.modules[*module].declarations[index].name.clone(),
                    module: *module,
                    declaration: index,
                    arguments: read.generics.iter().map(symbolic_argument).collect(),
                    widths: None,
                    kind: NamedKind::Struct,
                };
                let slots = (0..read.generics.len()).collect();
                (&read.generics, slots, &applied, place)
            }
            _ => return false,
        };
        let mut found = vec![None; generics.len()];
        // A written argument already owns its slot, whatever the requested
        // result says. The types of a pack are not told apart here.
        for (slot, (_, argument)) in slots.into_iter().zip(given) {
            found[slot] = Some(match generics[slot].kind {
                GenericKind::Pack { .. } => Argument::Type(Type::Unknown),
                _ => argument.clone(),
            });
        }
        infer_from_place(result, expected, false, generics, &mut found);
        // An open requested type can hide the shape of the result.
        // Matching list<U> against T cannot bind U yet. Keep U symbolic
        // in the input, but erase unbound generics absent from the result.
        let open = names_parameter(expected);
        let unknown = Argument::Type(Type::Hole);
        let map: Vec<_> = generics
            .iter()
            .zip(&found)
            .filter_map(|(generic, binding)| {
                if open && binding.is_none() && mentions(result, &[generic.at]) {
                    return None;
                }
                Some((generic.at, binding.as_ref().unwrap_or(&unknown)))
            })
            .collect();
        let place = substitute_within(place, &map);
        takes_default_result((program, written), &argument, &place, operation)
    })
}

/// The generic arguments written at `call`, as its declaration has them.
pub(in crate::values) fn declared_arguments<'p>(
    program: &'p Program,
    call: &SourceUse,
) -> Option<&'p CallArguments> {
    let key = program.body_tree.annotation_key(call.owner, call.used);
    let mut calls = program.module_of(call.owner)?.applications();
    calls.find(|(at, _)| *at == key).map(|(_, call)| call)
}

/// GEN-8, OPS-2: judge each failure with the operand and result types
/// available at this stage. A sibling in the same default may be concrete.
pub(in crate::values) fn settled_operator_error(
    program: &Program,
    generics: &[GenericParameter],
    default: &SourceUse,
    expected: &Type,
    report: &Diagnostic,
    written: &WrittenArguments<'_>,
) -> bool {
    if !matches!(
        report.code,
        hgl_diagnostics::Code::Catalogued(codes::OPERATOR_NO_CANDIDATE | codes::OPERATOR_AMBIGUOUS)
    )
        // FN-17: what the default gives as a function is judged with the call.
        || crate::values::fit::callback_refused(report)
    {
        return false;
    }
    let operation = default
        .operations()
        .filter(|node| contains_location(node.at(), report.primary) && node.may_select_operator())
        .min_by_key(|node| node.span().len());
    let operand = operation.as_ref().unwrap_or(default);
    if takes_default_result((program, written), default, expected, operand) {
        return false;
    }
    !reads_open_value(program, generics, operand)
}

/// GEN-13: a value can be unknown while its declared type is already fixed.
pub(in crate::values) fn reads_open_value(
    program: &Program,
    generics: &[GenericParameter],
    operand: &SourceUse,
) -> bool {
    operand.generic_reads(program).any(|at| {
        generics.iter().any(|generic| {
            let GenericKind::Value(ty) = &generic.kind else {
                return false;
            };
            generic.at == at && (!whole(ty) || names_parameter(ty))
        })
    })
}

/// GEN-8: whether a default writes a type that the call decides, as the `T`
/// of `pass<T>(make())`, which can select an operator in it.
pub(in crate::values) fn reads_type(
    program: &Program,
    generics: &[GenericParameter],
    default: &SourceUse,
) -> bool {
    if default.generic_reads(program).any(|at| {
        generics
            .iter()
            .any(|generic| generic.at == at && !matches!(generic.kind, GenericKind::Value(_)))
    }) {
        return true;
    }
    // TYPE-10, GEN-8d: both nothing<list<i64, N>>() and blank_size<N>()
    // can carry a fixed-type value parameter into the result's extent.
    program.module_of(default.owner).is_some_and(|module| {
        module.applications().any(|(_, args)| {
            contains_location(default.at(), args.at)
                && args.arguments.iter().any(|(_, arg)| match arg {
                    Argument::Type(ty) => crate::type_facts::mentions_any(ty),
                    Argument::Constant(value) => value.value.names_where(&|_| true),
                    Argument::NoResult => false,
                })
        })
    })
}

/// Reads a candidate's default under the current bindings.
pub(super) type CandidateDefault<'a> =
    dyn Fn(&GenericParameter, &[Option<Argument>]) -> Option<BoundDefault> + 'a;

/// A candidate's default under some bindings, whether it then fails, and the
/// declaration that writes it.
pub(in crate::values) type BoundDefault = (Constant, bool, OwnerId);

/// What is known of the defaults a call takes with one candidate.
#[derive(Default)]
pub(in crate::values) struct TakenDefault {
    /// The candidate's generic parameters left to a default, by position.
    slots: Vec<usize>,
    /// Public slots supplying inherited or public-only defaults (GEN-6g).
    operator_slots: Box<[usize]>,
    /// What the call gives the operator's generic parameters, where it leaves
    /// one that the candidate does not have to its default. Else empty.
    operator_arguments: Vec<Argument>,
    /// One that fails for the call: one its admission reads, if any does.
    pub(super) failed: Option<FailedDefault>,
    /// Whether the candidate's admission reads `failed`.
    pub(super) required: bool,
    /// Whether an instance of the enclosing declaration may fail one, and
    /// whether the candidate's admission reads such a one.
    left: bool,
    left_required: bool,
}

/// Whether the admission of a candidate reads a parameter (GEN-2d). The
/// order is what lets `max` keep the stronger of two answers.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::values) enum Read {
    No,
    /// It does unless `&&` or `||` skips the read, for what only an
    /// instance of the enclosing declaration decides (EXPR-6, GEN-7l).
    InSomeInstance,
    Yes,
}

/// A generic value parameter's default as a call reads it.
pub(in crate::values) struct ReadDefault {
    /// The value it comes to, of the parameters it names.
    pub(in crate::values) constant: Constant,
    /// Why it has no value whatever those are, read in the type the call
    /// resolves: `9223372036854775807 + 1` is an `f64`, and no `i64`.
    failure: Option<NoDefault>,
    /// Whether it comes to no value where it is read (LEX-12), and that is
    /// because it reads a zoned datetime with no offset.
    left_out: bool,
    /// Whether that is so whatever a call gives, and is reported where the
    /// default is declared (GEN-2d, item 8).
    declared: bool,
    /// The declaration that writes it, which says what candidates a comparison
    /// in it sees (TST-26).
    pub(in crate::values) writer: OwnerId,
}

/// A piece of a default or a condition with no `&&` or `||` of its own.
struct EvaluatedPart {
    source: SourceUse,
    /// The connectives below it, which are pieces of their own.
    short_of: Vec<TermId>,
    /// Whether it is read.
    read: Read,
}

/// A default a call takes, and what is known of it there.
pub(in crate::values) struct JudgedDefault {
    /// The parameter left to it.
    name: String,
    /// The default as it is written.
    text: String,
    /// Whether it comes to a known value for the call.
    settled: bool,
    /// Why it gives the call no compile-time constant, where it gives none.
    fault: Option<NoDefault>,
    /// Whether an instance of the enclosing declaration may fail it.
    left: bool,
    /// The parameters it names, and whether it reads each.
    reads: Vec<(String, Read)>,
}

/// A default a call takes that gives that call no compile-time constant.
pub(in crate::values) struct FailedDefault {
    /// The parameter left to it.
    name: String,
    /// The default as it is written.
    text: String,
    /// Why it gives none.
    why: NoDefault,
    /// The operator's name, and where the candidate that takes the
    /// default is declared.
    candidate: (String, Location),
}

/// A candidate and the operator it is of, each with its signature.
pub(in crate::values) type Implementation<'c> = (
    (&'c Declaration, &'c Signature),
    (&'c Declaration, &'c Signature),
);

impl<'a> Typer<'a> {
    /// UNIT-8, GEN-2: infer a possible enclosing substitution from one
    /// candidate. The whole call must still fit after substitution.
    fn default_bindings(&self, signature: &Signature, given: &[Given]) -> Vec<Option<Argument>> {
        let generics = &self.env.signature.generics;
        let mut found = vec![None; generics.len()];
        let mut types = HashMap::<Location, Type>::new();
        for arg in given {
            let Some(slot) = arg.key.input_parameter(signature) else {
                continue;
            };
            // TYPE-10: an unsized list accepts a fixed list. Keep the
            // narrower binding across all occurrences, in either order.
            crate::substitution::infer_type_occurrences(
                arg.ty(),
                &signature.parameters[slot].ty,
                generics,
                &mut found,
                &mut |at, ty| {
                    types
                        .entry(at)
                        .and_modify(|previous| {
                            if fixed_list_for_parameter(previous, ty)
                                || self.admits(previous, ty) && !self.admits(ty, previous)
                            {
                                *previous = ty.clone();
                            }
                        })
                        .or_insert_with(|| ty.clone());
                },
            );
        }
        for (generic, binding) in generics.iter().zip(&mut found) {
            if let Some(ty) = types.remove(&generic.at) {
                *binding = Some(Argument::Type(ty));
            }
        }
        found
    }

    /// UNIT-8, GEN-5e: each candidate proposes bindings, but a proposal
    /// must select a unique winner among all candidates. Keep a tie only
    /// if none of the other substitutions resolves the call.
    pub(in crate::values) fn default_operand_can_fit(
        &self,
        (operator, public): (OperatorRef, &Signature),
        site: (&str, Location),
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
    ) -> Result<bool, Box<Diagnostic>> {
        use crate::type_facts::mentions_any;
        use crate::values::inference::known_arguments;

        if !given.iter().any(|arg| mentions_any(arg.ty())) {
            return Ok(false);
        }
        let generics = &self.env.signature.generics;
        let mut tie = None;
        let mut tried = Vec::new();
        for &(_, _, signature) in candidates {
            let found = self.default_bindings(signature, given);
            if tried.contains(&found) {
                continue;
            }
            let map = known_arguments(generics, &found, None);
            let project = |ty: &Type| substitute_within(ty, &map);
            let mut inputs = given.to_vec();
            for arg in &mut inputs {
                if mentions_any(arg.ty()) {
                    arg.value.ty = project(&arg.value.ty);
                    arg.explicit = arg.explicit.as_ref().map(project);
                    arg.alone = arg.alone.as_ref().map(project);
                    arg.spelled = arg.spelled.as_ref().map(project);
                    arg.retried = false;
                }
            }
            let place = wanted.place.map(project);
            let said = wanted.said.map(|args| {
                args.iter()
                    .map(|arg| {
                        arg.as_ref()
                            .map(|value| crate::substitution::placed(value, &map))
                    })
                    .collect::<Vec<_>>()
            });
            let request = Wanted {
                named_spread: wanted.named_spread,
                place: place.as_ref(),
                among: wanted
                    .among
                    .as_ref()
                    .map(|types| types.iter().map(project).collect()),
                explicit_result: wanted.explicit_result,
                said: said.as_deref(),
                lifted: None,
                callback: None,
            };
            // Speculative ranking must leave no diagnostics or selection
            // records in the declaration's reader.
            let _apart = self.env.program.read_apart();
            let selecting = RefCell::default();
            let mut diagnostics = hgl_diagnostics::Diagnostics::new();
            let mut probe = Typer::from_env((*self.env).clone(), &selecting, &mut diagnostics);
            probe.flow = self.flow.clone();
            probe.modes = self.modes.clone();
            probe.checking_defaults.clone_from(&self.checking_defaults);
            let ((selected, untold), _) = probe.with_call_requirements(
                operator,
                &inputs,
                &request,
                site.1,
                |reader, frame| reader.admitted(operator, candidates, &inputs, &request, frame),
            );
            match selected.as_slice() {
                [winner] if probe.selection_fault(winner, site.1).is_none() => return Ok(true),
                [] if untold => return Ok(true),
                [_, _, ..] if tie.is_none() => {
                    tie = Some(Box::new(probe.no_one_candidate(
                        site,
                        public,
                        (given, wanted),
                        (true, &selected),
                    )));
                }
                _ => {}
            }
            tried.push(found);
        }
        match tie {
            Some(report) => Err(report),
            None => Ok(false),
        }
    }

    /// The default a candidate takes, and how far what the call says reads
    /// it (GEN-2, GEN-6).
    pub(super) fn taken_default(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: &TakenCandidate<'a>,
        admits: &Admits,
    ) -> TakenDefault {
        let signature = tried.signature;
        let wanted = reading.wanted;
        // GEN-6g: keep public-only omissions from the same lazy reading
        // that judges the operator's defaults. A candidate's own option
        // takes precedence over the public option of the same name.
        let public = std::cell::Cell::new((Vec::new(), Vec::new()));
        let judged = self.judged_defaults(
            tried.implementation(reading),
            (&taken.generics, &taken.defaulted),
            &|| {
                let (arguments, slots) =
                    reading.asked_arguments(self, &taken.signature, &tried.given);
                public.set((arguments.clone(), slots));
                arguments
            },
        );
        let (mut operator_arguments, mut operator_slots) = public.into_inner();
        operator_slots.retain(|&slot| {
            signature
                .generics
                .iter()
                .all(|own| own.name != reading.public.generics[slot].name)
        });
        if operator_slots.is_empty() {
            operator_arguments = Vec::new();
        }
        for &slot in &taken.defaulted {
            if let Some((Some(index), _)) = self
                .candidate_default_source(tried.implementation(reading), &signature.generics[slot])
            {
                operator_slots.push(index);
            }
        }
        let mut read = Vec::new();
        if judged.iter().any(JudgedDefault::in_doubt) {
            read = self.read_by_admission(
                &reading.trial(tried, taken),
                wanted.said,
                *admits != Admits::PublicRefusal,
            );
        }
        TakenDefault::new(
            judged,
            (&reading.operator_declaration.name, tried.candidate.at),
            &|name| {
                let declared = signature.generics.iter().chain(&reading.public.generics);
                if *admits == Admits::Yes
                    && fitted_type_reads(signature, &tried.bound, wanted.place, name)
                {
                    return Read::Yes;
                }
                declared
                    .filter(|generic| generic.name == name)
                    .flat_map(|generic| read.iter().filter(|(at, _)| *at == generic.at))
                    .map(|&(_, read)| read)
                    .max()
                    .unwrap_or(Read::No)
            },
        )
        .of(&taken.defaulted, operator_slots, operator_arguments)
    }
}

/// GEN-6g: the implementation supplies no slot for these public defaults.
/// Admission and evaluation separately decide which ones the call takes.
fn public_only_defaults<'a>(
    program: &'a Program,
    signature: &'a Signature,
    operator: &'a Declaration,
    public: &'a Signature,
) -> impl Iterator<Item = (usize, &'a GenericParameter, &'a Type, SourceUse)> + 'a {
    public
        .generics
        .iter()
        .enumerate()
        .filter_map(move |(index, generic)| {
            let GenericKind::Value(ty) = &generic.kind else {
                return None;
            };
            if signature
                .generics
                .iter()
                .any(|own| own.name == generic.name)
            {
                return None;
            }
            Some((
                index,
                generic,
                ty,
                generic_default(program, operator, generic)?,
            ))
        })
}

impl Typer<'_> {
    /// FN-8, GEN-17: apply only defaults that decide which arguments
    /// reflection excludes. The remaining generics may depend on the pack.
    pub(in crate::values) fn arguments_for_reflection(
        &self,
        owner: &crate::Module,
        declaration: &Declaration,
        signature: &Signature,
        found: &[Option<Argument>],
    ) -> Vec<Argument> {
        let dependent = dependent_slot(owner, signature)
            .and_then(|slot| owner.dependent_packs.get(&signature.parameters[slot].at));
        // FN-8d, GEN-2d.3: an exclusion can read another default, in
        // either declaration order. Resolve in private and retain only
        // the exclusions. The reflected pack can still bind other slots.
        let mut provisional = found.to_vec();
        if let Some(pack) = dependent
            && !pack.without.is_empty()
        {
            let own: Vec<_> = signature.generics.iter().map(|g| g.at).collect();
            self.resolve_public_defaults(
                declaration,
                signature,
                &own,
                &[],
                &mut provisional,
                |_| None,
            );
        }
        signature
            .generics
            .iter()
            .zip(found)
            .zip(provisional)
            .map(|((generic, value), trial)| {
                if dependent.is_some_and(|pack| pack.without.contains(&generic.at)) {
                    trial
                } else {
                    value.clone()
                }
                .unwrap_or_else(|| uninferred(generic))
            })
            .collect()
    }

    /// GEN-13: a generic value parameter has an ordinary
    /// type, and the default it takes is of that type as
    /// this call resolves it: the `2` of
    /// `<T, const fallback: T = 2>` is no `str`. A default
    /// that is not of the type as it is declared is reported
    /// there, and a call that takes it is not judged
    /// (ERR-9): `true` for one. `None` where each default taken fits.
    pub(in crate::values) fn unfit_default_taken(
        &self,
        trial: &CandidateTrial<'_>,
        written: Option<&[Option<Argument>]>,
    ) -> Option<bool> {
        let program = self.env.program;
        let (module, index) = trial.candidate;
        let candidate = &program.modules[module].declarations[index];
        let operator =
            &program.modules[trial.operator.module].declarations[trial.operator.declaration];
        let signature = trial.declared;
        let implementation = ((candidate, signature), (operator, trial.public));
        if self.public_default_misfits(trial, written, operator) {
            return Some(false);
        }
        trial.defaulted.iter().find_map(|&index| {
            let generic = &signature.generics[index];
            let default = self.candidate_default(implementation, generic)?;
            let law = crate::laws::default_parameter(signature, default.body(), default.used);
            if law.is_some() {
                return None;
            }
            let GenericKind::Value(resolved) = &trial.taken.generics[index].kind else {
                return None;
            };
            let GenericKind::Value(declared) = &generic.kind else {
                return None;
            };
            if !whole(resolved) {
                return None;
            }
            // GEN-13, GEN-6g: an own default names the candidate's
            // parameters, of the types this trial gives them, and one the
            // operator writes names the operator's.
            let inherited;
            let (named, arguments) = if candidate.owner == Some(default.owner) {
                (signature.generics.as_slice(), trial.generics)
            } else if self.checking_defaults.contains(&default.at()) {
                (trial.public.generics.as_slice(), &[][..])
            } else {
                inherited = self.inherited_arguments(trial, written);
                (trial.public.generics.as_slice(), inherited.as_slice())
            };
            let given: Vec<_> = (named.iter().map(|generic| generic.at))
                .zip(arguments)
                .collect();
            let fits_with = |ty: &Type, given: &[(Location, &Argument)]| {
                self.typed_default(&default, Some(ty), (named, given))
                    .and_then(|read| crate::constant::fit(read, Some(ty), program))
            };
            let fits = |ty: &Type| fits_with(ty, &given);
            let calls = || {
                default.operations().any(|node| {
                    matches!(
                        node.term(),
                        Term::Apply {
                            head: Head::Callable(_),
                            ..
                        }
                    )
                })
            };
            match fits(resolved) {
                Ok(_) if default.has_value_operator() => (!self
                    .default_expression_fits(trial, written, &default, resolved, true))
                .then_some(false),
                Ok(_) => None,
                // EXPR-9: it is of the type, and repeats a member or a key
                // in it. `judged_defaults` reports that at the call (GEN-2d).
                Err(Fault::Duplicate { .. }) if names_parameter(declared) => None,
                // LEX-12, GEN-2d.7: one that reads a zoned datetime with no
                // offset has the call rejected for it where its value is
                // required, whatever a `requires` reads.
                Err(Fault::NotConstant)
                    if (self.constants_of(default.view()))
                        .reads_left_out(program, (default.owner, default.used)) =>
                {
                    (!self.default_expression_fits(trial, written, &default, resolved, false))
                        .then_some(false)
                }
                // GEN-13: a call that cannot be folded still has a type.
                // Check the complete expression in its defining module.
                Err(Fault::NotConstant) if calls() => {
                    if candidate.requirement(program).is_some_and(|condition| {
                        condition
                            .generic_reads(program)
                            .any(|at| at == signature.generics[index].at)
                    }) {
                        return Some(true);
                    }
                    (!self.default_expression_fits(trial, written, &default, resolved, false))
                        .then_some(false)
                }
                // ERR-9: reported where declared only where no call decides it.
                Err(_) => Some(fits_with(declared, &[]).is_err()),
            }
        })
    }

    /// What the call of `trial` gives the operator's generic parameters,
    /// and which of them took a default.
    fn trial_public_arguments(
        &self,
        trial: &CandidateTrial<'_>,
        written: Option<&[Option<Argument>]>,
    ) -> (Vec<Argument>, Vec<usize>) {
        let wanted = (trial.place, written);
        let found = self.public_inputs_at_call(trial.public, trial.taken, wanted, trial.given);
        self.public_arguments(trial.operator, trial.public, &[], found)
    }

    /// GEN-6g: what a default that the operator writes reads for each of the
    /// operator's parameters in `trial`: what the candidate's of that name
    /// has, or else what the call gives the operator.
    fn inherited_arguments(
        &self,
        trial: &CandidateTrial<'_>,
        written: Option<&[Option<Argument>]>,
    ) -> Vec<Argument> {
        let (asked, _) = self.trial_public_arguments(trial, written);
        operator_bindings(trial.declared, trial.generics, trial.public, &asked)
    }

    /// GEN-6g: an option absent from the implementation has no slot in
    /// trial.defaulted. Check it only if the public call took its default.
    fn public_default_misfits(
        &self,
        trial: &CandidateTrial<'_>,
        written: Option<&[Option<Argument>]>,
        operator: &Declaration,
    ) -> bool {
        let program = self.env.program;
        let public = trial.public;
        let asked = std::cell::LazyCell::new(|| self.trial_public_arguments(trial, written));
        for (index, _, ty, default) in
            public_only_defaults(program, trial.declared, operator, public)
        {
            if !default.has_value_operator()
                || self.checking_defaults.contains(&default.at())
                || crate::laws::predicate(default.body(), default.used).is_some()
                || !asked.1.contains(&index)
            {
                continue;
            }
            let map: Vec<_> = public.generics.iter().map(|g| g.at).zip(&asked.0).collect();
            let expected = substitute_within(ty, &map);
            if !whole(&expected) || names_parameter(&expected) {
                continue;
            }
            let _apart = program.read_apart();
            let module = &program.modules[trial.operator.module];
            let scope = (module, operator, public);
            if self.read_default_in_instance(scope, &default, &map, |reader| {
                reader
                    .default_operator_error(&default, &expected, None)
                    .is_some()
            }) {
                return true;
            }
        }
        false
    }

    /// GEN-13, UNIT-8: check a candidate default without publishing
    /// trial diagnostics. A repeated omission is for the cycle walk.
    fn default_expression_fits(
        &self,
        trial: &CandidateTrial<'_>,
        written: Option<&[Option<Argument>]>,
        default: &SourceUse,
        expected: &Type,
        folded: bool,
    ) -> bool {
        if self.checking_defaults.contains(&default.at()) {
            return true;
        }
        let program = self.env.program;
        let _apart = program.read_apart();
        // GEN-6g: the source refers to siblings by their declaration
        // locations. Match inherited options by name before projection.
        let (module, index) = trial.candidate;
        let candidate = &program.modules[module].declarations[index];
        let public;
        let (module, owner, signature, arguments) = if candidate.owner == Some(default.owner) {
            (
                &program.modules[module],
                candidate,
                trial.declared,
                trial.generics,
            )
        } else {
            public = self.inherited_arguments(trial, written);
            let unit = &program.modules[trial.operator.module];
            (
                unit,
                &unit.declarations[trial.operator.declaration],
                trial.public,
                public.as_slice(),
            )
        };
        let map: Vec<_> = signature
            .generics
            .iter()
            .map(|g| g.at)
            .zip(arguments)
            .collect();
        self.read_default_in_instance((module, owner, signature), default, &map, |reader| {
            if folded {
                reader
                    .default_operator_error(default, expected, None)
                    .is_none()
            } else {
                let tried = reader.operand_fit(default, None, expected, ExpressionFit::Value, true);
                tried.value.admitted()
            }
        })
    }

    /// EXPR-6 skips evaluation only. Select operators with the types
    /// supplied by the call, even in parts that folding discarded.
    /// ERR-9: a function reports only failures the declaration could
    /// not decide. Candidate admission must exclude either kind.
    pub(in crate::values) fn default_operator_error(
        &mut self,
        default: &SourceUse,
        expected: &Type,
        declaration: Option<(&Signature, &Type)>,
    ) -> Option<Diagnostic> {
        self.read_source(default, Some(expected));
        let program = self.env.program;
        let here = |call: &SourceUse| self.env.call_of(call.owner, call.used);
        // Read the original at most once, and only on a projected failure.
        let original = std::cell::OnceCell::new();
        self.results
            .diagnostics
            .as_slice()
            .iter()
            .find(|report| {
                settled_operator_error(
                    program,
                    &self.env.signature.generics,
                    default,
                    expected,
                    report,
                    &here,
                ) && !declaration.is_some_and(|(signature, ty)| {
                    if !settled_operator_error(
                        program,
                        &signature.generics,
                        default,
                        ty,
                        report,
                        &|call| declared_arguments(program, call),
                    ) {
                        return false;
                    }
                    // ERR-9: a projected operand no longer tells us whether
                    // any candidate could take its original shape. Replay
                    // only on failure, with the declaration's written types.
                    original
                        .get_or_init(|| {
                            let scope = (self.env.module, self.env.declaration, signature);
                            self.read_default_in_instance(scope, default, &[], |reader| {
                                reader.read_source(default, Some(ty));
                                reader
                                    .results
                                    .diagnostics
                                    .as_slice()
                                    .iter()
                                    // ERR-9: a declaration tie can become a missing
                                    // candidate for one call. Report the site once.
                                    .filter(|d| {
                                        matches!(
                                            d.code,
                                            hgl_diagnostics::Code::Catalogued(
                                                codes::OPERATOR_AMBIGUOUS
                                                    | codes::OPERATOR_NO_CANDIDATE
                                            )
                                        )
                                    })
                                    .map(|d| d.primary)
                                    .collect::<Vec<_>>()
                            })
                        })
                        .contains(&report.primary)
                })
            })
            .cloned()
    }

    /// Project a default in its defining scope, keeping trial diagnostics private.
    pub(in crate::values) fn read_default_in_instance<R>(
        &self,
        (module, owner, signature): (&crate::Module, &Declaration, &Signature),
        default: &SourceUse,
        map: &[(Location, &Argument)],
        check: impl FnOnce(&mut Typer<'_>) -> R,
    ) -> R {
        projected_default(
            self.env.program,
            (module, owner, signature),
            default,
            map,
            None,
            |reader| {
                reader.checking_defaults.clone_from(&self.checking_defaults);
                reader.checking_defaults.push(default.at());
                check(reader)
            },
        )
    }

    /// GEN-6g: the default the candidate's `generic` takes, as written:
    /// its own, or else the one the operator writes for the parameter of
    /// that name.
    pub(in crate::values) fn candidate_default(
        &self,
        implementation: Implementation<'_>,
        generic: &GenericParameter,
    ) -> Option<SourceUse> {
        self.candidate_default_source(implementation, generic)
            .map(|(_, source)| source)
    }

    /// GEN-6g: keep the public slot when the operator supplies the default.
    pub(in crate::values) fn candidate_default_source(
        &self,
        implementation: Implementation<'_>,
        generic: &GenericParameter,
    ) -> Option<(Option<usize>, SourceUse)> {
        default_source(self.env.program, implementation, generic)
    }

    /// GEN-2d, EXPR-5: `default`, of the generic value parameter declared
    /// of type `declared` among those at `own`, as a call reads it that has
    /// `found` for them: as a value of the type the parameter then has.
    pub(in crate::values) fn read_default(
        &self,
        default: &SourceUse,
        declared: &Type,
        (own, found): (&[Location], &[Option<Argument>]),
    ) -> ReadDefault {
        self.read_default_given(default, declared, (own, found), &bindings(own, found))
    }

    /// [`Typer::read_default`] of a default whose expression names the
    /// parameters that `given` has: the operator's, where a candidate with
    /// parameters at `own` inherits it (GEN-6g).
    fn read_default_given(
        &self,
        default: &SourceUse,
        declared: &Type,
        (own, found): (&[Location], &[Option<Argument>]),
        given: &[(Location, &Argument)],
    ) -> ReadDefault {
        let program = self.env.program;
        let dependent = names_parameter(declared);
        let place = generic_value_place(declared, own, found);
        let expected = if !dependent {
            Some(declared)
        } else {
            whole(&place).then_some(&place)
        };
        let mut unvalued = false;
        let mut read = |expected: Option<&Type>| {
            // GEN-3c, GEN-8d: an equality may need the selected value
            // before the request can tell which defaults its output uses.
            let mut instance = dependent;
            let read = match self.typed_value(default.view(), expected) {
                Err(Fault::NotConstant) if default.operations().any(|part| part.conditional()) => {
                    instance |= default
                        .generic_reads(program)
                        .any(|at| given.iter().any(|(slot, _)| *slot == at));
                    self.computed_default_part(default, expected, given)
                }
                read => read,
            }
            .inspect_err(|fault| unvalued = *fault == Fault::NotConstant)?;
            // A fixed type can still have a branch selected by this instance.
            let fails = instance && expected.is_some() && read.evaluation_failed();
            let value = crate::constant::fit(read, expected, program)?;
            unvalued = !crate::constant::worked_out(&value);
            Ok((value, fails.then_some(NoDefault::Fails)))
        };
        let (mut value, failure) = read(expected).unwrap_or_else(|fault: Fault| {
            let nothing = (ConstantValue::Unknown, None);
            if !dependent {
                return nothing;
            }
            // EXPR-9: two that are one in the type the call gives.
            if let Some(repeated) = Repeated::of(&fault) {
                return (ConstantValue::Unknown, Some(NoDefault::Repeats(repeated)));
            }
            // One that is not of that type is reported as such, not here.
            read(None).unwrap_or(nothing)
        });
        let by_call = dependent || default.generic_reads(program).next().is_some();
        let left_out = unvalued && self.reads_left_out(default, &value, given);
        // LEX-12, ERR-9: one that no call decides is reported where it is
        // declared, and says nothing more here.
        let declared = left_out && !by_call;
        if declared {
            value = ConstantValue::Unknown;
        }
        ReadDefault {
            constant: Constant {
                text: constant_text(default),
                value,
            },
            failure,
            left_out: left_out && by_call,
            declared,
            writer: default.owner,
        }
    }

    /// LEX-12: whether `default`, which comes to `value`, gives a call that
    /// gives the parameters it names what `given` has no constant, because
    /// it reads a zoned datetime with no offset. Its source is asked, for
    /// the value of a literal that has none does not say why.
    fn reads_left_out(
        &self,
        default: &SourceUse,
        value: &ConstantValue,
        given: &[(Location, &Argument)],
    ) -> bool {
        let program = self.env.program;
        let known = !matches!(value, ConstantValue::Unknown)
            && crate::constant::worked_out(&program.specialize_constant(
                Some(crate::values::part_equalities::compare_constants),
                self.constants_of(default.view()),
                value,
                given,
            ));
        // TYPE-18: `type(e)` does not evaluate `e`.
        let evaluates = |node: &SourceUse| {
            !matches!(
                node.term(),
                Term::Apply {
                    head: Head::Primitive(Primitive::TypeQuery),
                    ..
                }
            )
        };
        !known
            && (self.evaluated_parts(default, given, &evaluates).iter()).any(|part| {
                // EXPR-6: a side that may yet be skipped says nothing.
                part.read == Read::Yes
                    && self.constants_of(default.view()).reads_left_out_short_of(
                        program,
                        (part.source.owner, part.source.used),
                        &part.short_of,
                    )
            })
    }

    /// The constant [`Typer::candidate_default`] comes to, of the
    /// candidate's generic parameters, with what the call has `found` for
    /// them. `None` where the operator's is no value of the candidate's
    /// parameter, which then has none (GEN-6g).
    ///
    /// An operator's default may name a parameter the candidate does not
    /// declare. That is then what the call gives the operator, `asked`.
    pub(in crate::values) fn candidate_default_constant(
        &self,
        implementation: Implementation<'_>,
        generic: &GenericParameter,
        found: &[Option<Argument>],
        asked: &dyn Fn() -> Vec<Argument>,
    ) -> Option<ReadDefault> {
        let ((candidate, signature), (_, public)) = implementation;
        let GenericKind::Value(ty) = &generic.kind else {
            return None;
        };
        let default = self.candidate_default(implementation, generic)?;
        let own: Vec<_> = signature.generics.iter().map(|own| own.at).collect();
        if generic_default(self.env.program, candidate, generic).is_some() {
            return Some(self.read_default(&default, ty, (&own, found)));
        }
        // The operator's names its own parameters: the candidate's of the
        // same names stand for them.
        let theirs: Vec<_> = public.generics.iter().map(|theirs| theirs.at).collect();
        let own_index = |at: Location| {
            let index = theirs.iter().position(|theirs| *theirs == at)?;
            let name = &public.generics[index].name;
            signature.generics.iter().position(|own| own.name == *name)
        };
        // Its source is asked: the value of one that reads a literal with no
        // offset may name none of them (LEX-12).
        let public_only = (default.generic_reads(self.env.program))
            .any(|at| theirs.contains(&at) && own_index(at).is_none());
        let asked = if public_only { asked() } else { Vec::new() };
        let stand: Vec<_> = (theirs.iter().enumerate())
            .filter_map(|(index, &at)| {
                let stands = match own_index(at) {
                    Some(own) => found[own].as_ref(),
                    None => asked.get(index),
                };
                Some((at, stands?))
            })
            .collect();
        let mut read = self.read_default_given(&default, ty, (&own, found), &stand);
        let given = |at: Location| {
            if let Some(own) = own_index(at).map(|own| &signature.generics[own]) {
                return Some(ConstantValue::Parameter {
                    name: own.name.clone(),
                    at: own.at,
                });
            }
            let index = theirs.iter().position(|theirs| *theirs == at)?;
            match asked.get(index)? {
                Argument::Constant(given)
                    if !matches!(given.value, ConstantValue::Unknown)
                        && crate::constant::worked_out(&given.value) =>
                {
                    Some(given.value.clone())
                }
                _ => None,
            }
        };
        // GEN-7, OPS-2: the types in a comparison it holds name the operator's
        // parameters too, and the candidate's stand for them.
        let types: Vec<_> = (theirs.iter().enumerate())
            .filter_map(|(index, &at)| {
                let stands = match own_index(at) {
                    Some(own) => symbolic_argument(&signature.generics[own]),
                    None => asked.get(index)?.clone(),
                };
                Some((at, stands))
            })
            .collect();
        let types: Vec<_> = types.iter().map(|(at, stands)| (*at, stands)).collect();
        read.constant.value =
            crate::substitution::operand_types_placed(read.constant.value, &types);
        let constants = self.constants_of(default.view());
        let known = (self.env.program, constants);
        read.failure = (read.failure).or_else(|| {
            crate::constant::default_failure(
                &read.constant.value,
                &given,
                known,
                Some(crate::values::part_equalities::compare_constants),
            )
        });
        read.constant.value = crate::constant::scalars_compared(
            read.constant.value.substituted(&given),
            self.env.program,
            constants,
            crate::values::part_equalities::compare_constants,
        );
        (!read.constant.value.names_one_of(&theirs)).then_some(read)
    }

    /// GEN-2d, GEN-3c: settles omitted generic parameters of an operator
    /// candidate after `candidate_bindings` has run `bind_by_requirement`.
    /// Take defaults together before testing equalities again. A failure
    /// reserves its slot so that a sibling default cannot replace it via
    /// an equality. Keep dependent defaults for the later check of which
    /// values admission or selection requires (GEN-2d, condition 7).
    pub(in crate::values) fn settle_candidate_omitted(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        evidence: (&[hir::TypePackArgument], &[Location]),
        own: &[Location],
        defaults: &CandidateDefault<'_>,
        found: &mut [Option<Argument>],
    ) -> Vec<usize> {
        let mut defaulted = Vec::new();
        crate::values::requirements::take_defaults(
            found,
            |index, found| {
                let generic = &generics[index];
                if !matches!(generic.kind, GenericKind::Value(_)) {
                    return None;
                }
                let (default, fails, writer) = defaults(generic, found)?;
                let argument = if fails {
                    Some(Argument::Constant(unsaid()))
                } else {
                    defaulted_argument(self, (default, writer), index, own, found)
                };
                if argument.is_some() {
                    defaulted.push(index);
                }
                argument
            },
            |found| self.bind_unheld(declaration, generics, evidence, found),
        );
        defaulted.sort_unstable();
        defaulted
    }

    /// GEN-2d, GEN-8c: each default of a call that admits the candidate
    /// with `generics`: those the candidate takes for the parameters at
    /// `defaulted`, and the operator's for each parameter the candidate
    /// does not declare, with the operator's arguments as `asked` gives
    /// them.
    pub(in crate::values) fn judged_defaults(
        &self,
        implementation: Implementation<'_>,
        (generics, defaulted): (&[Argument], &[usize]),
        asked: &dyn Fn() -> Vec<Argument>,
    ) -> Vec<JudgedDefault> {
        let program = self.env.program;
        let ((_, signature), (operator, public)) = implementation;
        let mut judged = Vec::new();
        let asked = std::cell::LazyCell::new(asked);
        // `writes` is the parameter that is declared with the default: the
        // operator's, where the candidate's `generic` inherits it (GEN-6g).
        let judge = |(generic, writes): (&GenericParameter, &GenericParameter),
                     all: &Signature,
                     found: &[Option<Argument>],
                     read: ReadDefault,
                     default: Option<SourceUse>| {
            let own: Vec<_> = all.generics.iter().map(|generic| generic.at).collect();
            let mut fault = read.fault(&own, found, (program, &self.constants));
            let mut given: Vec<_> = (own.iter().copied().zip(found))
                .filter_map(|(at, given)| Some((at, given.as_ref()?)))
                .collect();
            let value = program.specialize_constant(
                Some(crate::values::part_equalities::compare_constants),
                self.constants.of_writer(program, read.writer),
                &read.constant.value,
                &given,
            );
            // GEN-2d.7, OPS-12: nor has a comparison a value whose candidate
            // this compiler does not evaluate. One that names no parameter,
            // in itself or in its declared type, is reported where it is
            // declared.
            let judged_here = || {
                matches!(&writes.kind, GenericKind::Value(ty) if names_parameter(ty))
                    || (default.as_ref())
                        .is_some_and(|default| default.generic_reads(program).next().is_some())
            };
            if fault.is_none() && crate::constant::unselected(&value) && judged_here() {
                fault = Some(NoDefault::Unknown);
            }
            // The operator's default names its own parameters: the
            // candidate's of the same names stand for them, and what the
            // call gives the operator for the others.
            for (index, theirs) in public.generics.iter().enumerate() {
                if default.is_some() && !own.contains(&theirs.at) {
                    let same = all.generics.iter().position(|own| own.name == theirs.name);
                    let stands = match same {
                        Some(same) => found[same].as_ref(),
                        None => asked.get(index),
                    };
                    given.extend(stands.map(|stands| (theirs.at, stands)));
                }
            }
            let both = || signature.generics.iter().chain(&public.generics);
            let reads = (default.iter())
                .flat_map(|default| self.read_by_value(default, &given))
                .filter_map(|(at, read)| {
                    let named = both().find(|generic| generic.at == at)?;
                    Some((named.name.clone(), read))
                })
                .collect();
            JudgedDefault {
                name: generic.name.clone(),
                text: read.constant.text,
                settled: fault.is_none()
                    && !matches!(value, ConstantValue::Unknown)
                    && crate::constant::worked_out(&value),
                fault,
                left: fault.is_none() && self.may_fail_in_an_instance(&value),
                reads,
            }
        };
        if !defaulted.is_empty() {
            let found: Vec<_> = generics.iter().cloned().map(Some).collect();
            for &index in defaulted {
                let generic = &signature.generics[index];
                let read =
                    self.candidate_default_constant(implementation, generic, &found, &|| {
                        asked.to_vec()
                    });
                if let Some(read) = read {
                    let source = self.candidate_default_source(implementation, generic);
                    let (slot, default) = source.unzip();
                    let writes = slot
                        .flatten()
                        .map_or(generic, |slot| &public.generics[slot]);
                    judged.push(judge((generic, writes), signature, &found, read, default));
                }
            }
        }
        let mut theirs = public_only_defaults(program, signature, operator, public).peekable();
        if theirs.peek().is_none() {
            return judged;
        }
        let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        let found: Vec<_> = asked.iter().cloned().map(Some).collect();
        for (index, generic, ty, default) in theirs {
            // What the call gives, or its types decide, leaves no default. A
            // comparison with no outcome is no value of either (OPS-12).
            if let Some(Some(Argument::Constant(given))) = found.get(index)
                && !matches!(given.value, ConstantValue::Unknown)
                && crate::constant::worked_out(&given.value)
                && !crate::constant::unselected(&given.value)
            {
                // The default may be in it already, of the enclosing body's
                // own parameters.
                judged.push(JudgedDefault {
                    name: generic.name.clone(),
                    text: given.text.clone(),
                    settled: true,
                    fault: None,
                    left: self.may_fail_in_an_instance(&given.value),
                    reads: Vec::new(),
                });
            } else {
                let read = self.read_default(&default, ty, (&own, &found));
                judged.push(judge(
                    (generic, generic),
                    public,
                    &found,
                    read,
                    Some(default),
                ));
            }
        }
        judged
    }

    /// GEN-2d: where the generic parameters are declared that the
    /// candidate's `requires` and the operator's read at `trial`'s call,
    /// which writes `said` for the operator's.
    pub(super) fn read_by_admission(
        &mut self,
        trial: &CandidateTrial<'_>,
        said: Option<&[Option<Argument>]>,
        candidate_guard: bool,
    ) -> Vec<(Location, Read)> {
        let program = self.env.program;
        let declared = |(module, declaration): (usize, usize)| {
            &program.modules[module].declarations[declaration]
        };
        let mut read = Vec::new();
        if candidate_guard && let Some(condition) = declared(trial.candidate).requirement(program) {
            let (laws, options) = self.candidate_condition_facts(trial, &condition);
            read = self.read_by_requirement(
                trial.candidate,
                (trial.generics, trial.type_packs),
                (&laws, &options),
                &condition,
            );
        }
        let operator = (trial.operator.module, trial.operator.declaration);
        if let Some(condition) = declared(operator).requirement(program) {
            let (arguments, packs) = self.public_bindings(
                trial.operator,
                trial.public,
                (trial.taken, (trial.type_packs, trial.bound)),
                (trial.place, said),
                trial.given,
            );
            read.extend(self.read_by_requirement(
                operator,
                (&arguments, &packs),
                (&[], &[]),
                &condition,
            ));
        }
        read
    }

    /// GEN-2d, EXPR-6: where the generic parameters are declared that
    /// `part`, a part of the `requires` of `callee`, reads for a call that
    /// gives it `generics`: a side that `&&` or `||` skips reads none, nor
    /// does the body of a quantifier over no element (GEN-10a), and one
    /// that may be skipped in an instance reads there.
    pub(in crate::values) fn read_by_requirement(
        &mut self,
        callee: (usize, usize),
        generics: (&[Argument], &[hir::TypePackArgument]),
        facts: (
            &[(crate::body::Site, Option<bool>)],
            &[crate::values::requirements::CandidateOption],
        ),
        part: &SourceUse,
    ) -> Vec<(Location, Read)> {
        let part = part.condition_term();
        let connective = part.predicate();
        if matches!(connective, Some(Predicate::And | Predicate::Or))
            && let Some((left, right)) = part.predicate_pair()
        {
            let mut read = self.read_by_requirement(callee, generics, facts, &left);
            let mark = self.mark();
            let held = self.condition_part_holds(callee, generics, facts, &left);
            self.take_back(mark, false);
            if held != Some(connective == Some(Predicate::Or)) {
                let most = held.map_or(Read::InSomeInstance, |_| Read::Yes);
                let right = self.read_by_requirement(callee, generics, facts, &right);
                read.extend(right.into_iter().map(|(at, read)| (at, read.min(most))));
            }
            return read;
        }
        if connective == Some(Predicate::Not)
            && let Some(operand) = part.operand(Operand::Sole)
        {
            return self.read_by_requirement(callee, generics, facts, &operand);
        }
        let program = self.env.program;
        let own = match program.modules[callee.0].details.get(callee.1) {
            Some(Detail::Callable(signature)) => signature.generics.as_slice(),
            _ => &[],
        };
        let given: Vec<_> = (own.iter().map(|own| own.at)).zip(generics.0).collect();
        let mut read = Vec::new();
        let mut conditions = Vec::new();
        part.visit(|node| {
            // GEN-10a: judge a known domain with each entry bound.
            // An unresolved domain leaves the body to the instance.
            let joined = matches!(node.predicate(), Some(Predicate::And | Predicate::Or))
                && node.predicate_pair().is_some();
            let value = !joined && node.value_connective().is_some();
            let body = (node.quantifier()).and_then(|_| node.iteration_body());
            let descends = !joined && !value && body.is_none();
            if joined {
                conditions.push((node.clone(), Read::Yes));
            } else if let Some(body) = body {
                match tests_its_body(program, own, generics, node) {
                    Some(true) => {
                        let trace = PredicateReads::default();
                        let mark = self.mark();
                        let _ = self.condition_part_with_reads(
                            callee,
                            generics,
                            facts,
                            node,
                            (Some(&trace), &[]),
                        );
                        self.take_back(mark, false);
                        read.extend(self.quantified_reads(node, &given, trace));
                    }
                    Some(false) => {}
                    None => conditions.push((body, Read::InSomeInstance)),
                }
            } else if value || matches!(node.term(), Term::Ref(_)) {
                read.extend(self.read_by_value(node, &given));
            }
            descends
        });
        for (condition, most) in conditions {
            let condition = self.read_by_requirement(callee, generics, facts, &condition);
            read.extend(condition.into_iter().map(|(at, read)| (at, read.min(most))));
        }
        read
    }

    /// GEN-2d, GEN-10a: one pass can require a value for a given length.
    /// Only a read required at every length is required before specialization.
    fn quantified_reads(
        &self,
        node: &SourceUse,
        given: &[(Location, &Argument)],
        trace: PredicateReads,
    ) -> Vec<(Location, Read)> {
        if trace.incomplete.get() {
            // An unvisited length may either reach or skip any body read.
            return node
                .generic_reads(self.env.program)
                .map(|at| (at, Read::InSomeInstance))
                .collect();
        }
        let mut read = Vec::new();
        for leaf in trace.leaves.into_inner() {
            let most = if leaf.conditional {
                Read::InSomeInstance
            } else {
                Read::Yes
            };
            let mut bound = given.to_vec();
            bound.extend(
                leaf.quantifier_arguments
                    .iter()
                    .map(|(at, argument)| (*at, argument)),
            );
            let values = self.read_by_value(&leaf.node, &bound);
            read.extend(values.into_iter().map(|(at, read)| (at, read.min(most))));
        }
        let lengths = trace.lengths.into_inner();
        let total = lengths.len();
        let mut required = HashMap::new();
        for trial in lengths {
            // Count a parameter once even if several keys read it.
            let mut seen = HashSet::new();
            for (at, how) in self.quantified_reads(node, given, trial) {
                let count = required.entry(at).or_insert(0usize);
                if how == Read::Yes && seen.insert(at) {
                    *count += 1;
                }
            }
        }
        read.extend(required.into_iter().map(|(at, count)| {
            (
                at,
                if count == total {
                    Read::Yes
                } else {
                    Read::InSomeInstance
                },
            )
        }));
        read
    }

    /// GEN-2d, EXPR-6: where the generic parameters are declared that
    /// working `part` out reads, with what is `given` for them. It is read
    /// as it is written, for a constant no longer names what a known left
    /// operand skips: that side reads none, and one that `&&` or `||` may
    /// skip in an instance reads there.
    pub(in crate::values) fn read_by_value(
        &self,
        part: &SourceUse,
        given: &[(Location, &Argument)],
    ) -> Vec<(Location, Read)> {
        let program = self.env.program;
        let mut read = Vec::new();
        for part in self.evaluated_parts(part, given, &|_| true) {
            part.source.visit(|node| {
                let within = !part.short_of.contains(&node.used.term);
                if within && matches!(node.term(), Term::Ref(_)) {
                    read.extend(node.generic_reads(program).map(|at| (at, part.read)));
                }
                within
            });
        }
        read
    }

    /// CTRL-10, EXPR-6: split at each conditional or short circuit, with
    /// whether working `part` out reads each piece, with what is `given` for
    /// the generic parameters. A side that a known left operand skips is left
    /// out. Nothing is looked for below a node that `enters` refuses.
    fn evaluated_parts(
        &self,
        part: &SourceUse,
        given: &[(Location, &Argument)],
        enters: &dyn Fn(&SourceUse) -> bool,
    ) -> Vec<EvaluatedPart> {
        let program = self.env.program;
        let mut short_of = Vec::new();
        let mut choices = Vec::new();
        part.visit(|node| {
            if !enters(node) {
                return false;
            }
            // Only evaluation depends on the guard. Operator checking still
            // visits the entire written default (GEN-13, EXPR-6).
            if let Some(guard) = node.guard() {
                choices.push((guard, node.branch(true), node.branch(false)));
            } else if let Some((skips, left, right)) = node.value_connective() {
                if skips {
                    choices.push((left, None, Some(right)));
                } else {
                    choices.push((left, Some(right), None));
                }
            } else {
                return true;
            }
            short_of.push(node.used.term);
            false
        });
        let mut parts = Vec::new();
        if !short_of.contains(&part.used.term) {
            parts.push(EvaluatedPart {
                source: part.clone(),
                short_of,
                read: Read::Yes,
            });
        }
        for (guard, yes, no) in choices {
            parts.extend(self.evaluated_parts(&guard, given, enters));
            let selected = self
                .computed_default_part(&guard, None, given)
                .and_then(|read| crate::constant::fit(read, None, program))
                .map(|value| {
                    program.specialize_constant(
                        Some(crate::values::part_equalities::compare_constants),
                        self.constants_of(guard.view()),
                        &value,
                        given,
                    )
                });
            for (test, branch) in [(true, yes), (false, no)] {
                let Some(branch) = branch else { continue };
                let most = match selected {
                    Ok(ConstantValue::Bool(value)) if value != test => continue,
                    Ok(ConstantValue::Bool(_)) => Read::Yes,
                    _ => Read::InSomeInstance,
                };
                let arm = self.evaluated_parts(&branch, given, enters);
                parts.extend(arm.into_iter().map(|part| EvaluatedPart {
                    read: part.read.min(most),
                    ..part
                }));
            }
        }
        parts
    }

    /// Whether an instance of the enclosing declaration may fail `value`,
    /// which names its parameters. One handed on as it is given cannot.
    fn may_fail_in_an_instance(&self, value: &ConstantValue) -> bool {
        !matches!(value, ConstantValue::Parameter { .. }) && self.left_to_instances(value)
    }

    /// GEN-7 (I8): each instance of the enclosing declaration judges again
    /// a default this body cannot, where the admission of `chosen` reads it
    /// or the candidate is `selected`. The typed body need not hold it.
    pub(super) fn leave_default(&self, chosen: &Chosen<'_>, selected: bool) {
        let default = &chosen.default;
        if default.left_required || selected && default.left {
            self.env.program.defer_body_to_instances(
                self.env.declaration.typing_owner(),
                crate::obligations::Entry::ValueCheck,
                self.env.declaration.at,
            );
        }
    }

    /// GEN-2d, condition 7: the candidate of `admitted` that a default its
    /// admission reads rejects the call for, if any. One that only an
    /// instance can judge is left to it ([`Typer::leave_default`]).
    pub(super) fn required_default<'s>(
        &self,
        admitted: &mut Admissions<'s>,
        pending: bool,
    ) -> Option<Chosen<'s>> {
        let known = admitted.known.iter().map(|(_, chosen)| chosen);
        for chosen in known.chain(admitted.possible.iter().map(|(_, chosen)| chosen)) {
            self.leave_default(chosen, false);
        }
        admitted.required_failure(pending)
    }
}

/// What a call has `found` for the parameters declared at `own`.
fn bindings<'f>(own: &[Location], found: &'f [Option<Argument>]) -> Vec<(Location, &'f Argument)> {
    (own.iter().copied().zip(found))
        .filter_map(|(at, found)| Some((at, found.as_ref()?)))
        .collect()
}

/// Whether a type the call is fitted against names the candidate's generic
/// value parameter `name`: that of a parameter given an argument, or the
/// result where the call has a `place`.
fn fitted_type_reads(
    signature: &Signature,
    bound: &[Place],
    place: Option<&Type>,
    name: &str,
) -> bool {
    let Some(generic) = signature.generics.iter().find(|own| own.name == name) else {
        return false;
    };
    let result = signature.result.as_ref().filter(|_| place.is_some());
    (bound.iter().filter_map(|place| place.parameter()))
        .map(|index| &signature.parameters[index].ty)
        .chain(result)
        .any(|ty| mentions(ty, &[generic.at]))
}

impl Chosen<'_> {
    /// Which of the candidate's generic parameters this call leaves to a
    /// default, by position (GEN-2d, GEN-6g).
    pub(in crate::values) fn defaulted(&self) -> &[usize] {
        &self.default.slots
    }

    /// GEN-6g: defaults read in the public operator's scope.
    pub(in crate::values) fn operator_defaulted(&self) -> Box<[usize]> {
        self.default.operator_slots.clone()
    }

    /// GEN-6g: what each generic parameter of the operator stands for where
    /// the call takes a default that the operator alone has. Else empty.
    pub(in crate::values) fn operator_arguments(&self) -> &[Argument] {
        &self.default.operator_arguments
    }
}

impl TakenDefault {
    /// With the parameters it is of, `slots`, and the operator's.
    fn of(
        self,
        slots: &[usize],
        operator_slots: Vec<usize>,
        operator_arguments: Vec<Argument>,
    ) -> Self {
        TakenDefault {
            slots: slots.to_vec(),
            operator_slots: operator_slots.into_boxed_slice(),
            operator_arguments,
            ..self
        }
    }

    /// GEN-2d: what is known of the defaults a call takes, `judged`, with a
    /// candidate of `candidate`. `required` says whether admission reads
    /// the parameter of a name. It then reads what the parameter's default
    /// does, unless that comes to a value without it (EXPR-6).
    pub(in crate::values) fn new(
        judged: Vec<JudgedDefault>,
        candidate: (&str, Location),
        required: &dyn Fn(&str) -> Read,
    ) -> Self {
        let mut read: Vec<Read> = (judged.iter())
            .map(|default| required(&default.name))
            .collect();
        for _ in 0..judged.len() {
            for index in 0..judged.len() {
                let through = (judged.iter().zip(&read))
                    .filter(|(reader, _)| !reader.settled)
                    .flat_map(|(reader, &read)| {
                        (reader.reads.iter())
                            .filter(|(name, _)| *name == judged[index].name)
                            .map(move |&(_, own)| own.min(read))
                    })
                    .max();
                read[index] = read[index].max(through.unwrap_or(Read::No));
            }
        }
        let mut taken = Self::default();
        for (default, read) in judged.into_iter().zip(read) {
            let required = read == Read::Yes;
            taken.left |= default.left;
            taken.left_required |=
                default.left && required || default.in_doubt() && read == Read::InSomeInstance;
            // One admission reads rejects the call whichever is selected.
            if let Some(why) = default.fault
                && (taken.failed.is_none() || required && !taken.required)
            {
                taken.required = required;
                taken.failed = Some(FailedDefault {
                    name: default.name,
                    text: default.text,
                    why,
                    candidate: (candidate.0.to_string(), candidate.1),
                });
            }
        }
        taken
    }

    /// The default that fails, where admission reads it.
    pub(in crate::values) fn required_failure(self) -> Option<FailedDefault> {
        self.failed.filter(|_| self.required)
    }
}

impl JudgedDefault {
    /// Whether it gives no compile-time constant, or may give none in an
    /// instance of the enclosing declaration.
    pub(in crate::values) fn in_doubt(&self) -> bool {
        self.fault.is_some() || self.left
    }
}

impl ReadDefault {
    /// GEN-2d, item 7: whether it gives no compile-time constant to a call
    /// that has `found` for the parameters at `own` it may name.
    pub(in crate::values) fn fails(
        &self,
        own: &[Location],
        found: &[Option<Argument>],
        known: (&Program, &Constants),
    ) -> bool {
        self.fault(own, found, known).is_some()
    }

    /// Why [`ReadDefault::fails`], where it does.
    pub(in crate::values) fn fault(
        &self,
        own: &[Location],
        found: &[Option<Argument>],
        known: (&Program, &Constants),
    ) -> Option<NoDefault> {
        self.failure
            .or_else(|| self.fault_of_constant(own, found, known))
    }

    /// [`ReadDefault::fault`] of the constant alone, short of a failure that
    /// only the type the call resolves makes. An entry that repeats another
    /// in that type is one of the constant's.
    pub(in crate::values) fn fault_of_constant(
        &self,
        own: &[Location],
        found: &[Option<Argument>],
        known: (&Program, &Constants),
    ) -> Option<NoDefault> {
        let given = crate::constant::given_to(own, found);
        let (program, constants) = known;
        let known = (program, constants.of_writer(program, self.writer));
        self.failure
            .filter(|why| matches!(why, NoDefault::Repeats(_)))
            .or_else(|| {
                crate::constant::default_failure(
                    &self.constant.value,
                    &given,
                    known,
                    Some(crate::values::part_equalities::compare_constants),
                )
            })
            .or_else(|| self.left_out.then_some(NoDefault::LeftOut))
    }

    /// GEN-2d, item 8: whether it is no compile-time constant whatever a
    /// call gives, which is reported where it is declared.
    pub(in crate::values) fn rejected_where_declared(&self) -> bool {
        self.declared
    }
}

impl FailedDefault {
    /// GEN-2d, GEN-8c: the rejection of the call or the request at `at`
    /// for it. The candidate may not be the one a reader expects, so the
    /// report names it.
    pub(in crate::values) fn report(&self, at: Location) -> Diagnostic {
        let (operator, candidate) = &self.candidate;
        (self.why.report((&self.name, &self.text), "call", at)).with_related(
            *candidate,
            format!("this candidate of `{operator}` takes the default"),
        )
    }
}

impl Chosen<'_> {
    /// GEN-2d, GEN-16: whether a default this call takes with the candidate
    /// fails, so that there is no instance for it to call.
    pub(in crate::values) fn default_fails(&self) -> bool {
        self.default.failed.is_some()
    }

    /// [`FailedDefault::report`] of the default this call takes with the
    /// candidate, where it fails.
    pub(in crate::values) fn default_fault(&self, at: Location) -> Option<Diagnostic> {
        Some(self.default.failed.as_ref()?.report(at))
    }
}

impl<'s> Admissions<'s> {
    /// GEN-2d, ERR-9: the candidate with a default that fails and that its
    /// admission reads, which rejects the call whatever the others are. In
    /// a `requires` it leaves the condition untold, and the enclosing
    /// instance may yet drop that candidate, where `pending`. Any other
    /// default is required only of the candidate selected.
    fn required_failure(&mut self, pending: bool) -> Option<Chosen<'s>> {
        if let Some(refused) = self.refused_default.take() {
            return Some(*refused);
        }
        let fails =
            |chosen: &Chosen<'_>| chosen.default.failed.is_some() && chosen.default.required;
        if let Some(at) = self.known.iter().position(|(_, chosen)| fails(chosen)) {
            return Some(self.known.swap_remove(at).1);
        }
        let at = (self.possible.iter()).position(|(_, chosen)| !pending && fails(chosen))?;
        Some(self.possible.swap_remove(at).1)
    }
}

/// GEN-6g: a candidate's own default takes precedence over an inherited one.
fn default_source(
    program: &Program,
    ((candidate, _), (operator, public)): Implementation<'_>,
    generic: &GenericParameter,
) -> Option<(Option<usize>, SourceUse)> {
    if let Some(own) = generic_default(program, candidate, generic) {
        return Some((None, own));
    }
    let (slot, theirs) = public.generics.iter().enumerate().find(|(_, theirs)| {
        theirs.name == generic.name && matches!(theirs.kind, GenericKind::Value(_))
    })?;
    // GEN-18: a law of the operator's own callback parameter is
    // read with the candidate that writes it.
    generic_default(program, operator, theirs)
        .filter(|default| crate::laws::predicate(default.body(), default.used).is_none())
        .map(|source| (Some(slot), source))
}

/// GEN-6g: match candidate slots by name and keep public-only arguments.
fn operator_bindings(
    declared: &Signature,
    arguments: &[Argument],
    public: &Signature,
    asked: &[Argument],
) -> Vec<Argument> {
    let own = |name: &str| {
        let mut declared = declared.generics.iter();
        let index = declared.position(|own| own.name == name)?;
        arguments.get(index)
    };
    (public.generics.iter().enumerate())
        .map(|(slot, parameter)| {
            own(&parameter.name)
                .or_else(|| asked.get(slot))
                .cloned()
                .unwrap_or_else(|| uninferred(parameter))
        })
        .collect()
}

/// GEN-8: use the same defining scope and substitutions when checking a
/// default and when computing its value after function bodies are available.
/// TST-26: the default of a module is read without the candidates of tests,
/// whatever `view` the call has.
fn projected_default<R>(
    program: &Program,
    (module, owner, signature): (&crate::Module, &Declaration, &Signature),
    default: &SourceUse,
    map: &[(Location, &Argument)],
    view: Option<crate::TestCandidateScope>,
    check: impl FnOnce(&mut Typer<'_>) -> R,
) -> R {
    let signature = in_instance(signature, map);
    let view = crate::TestCandidateScope::of_writer(program, view, module, owner);
    // GEN-8: explicit arguments inside the initializer use the same
    // substitution as references to the surrounding generic parameters.
    crate::values::tables::project_operand(
        module,
        &[default.view()],
        !map.is_empty(),
        |arg| crate::substitution::placed(arg, map),
        |ty| program.specialize_type(ty, map),
        |tables| {
            let env = crate::values::Env::new(program, module, owner, &signature, tables)
                .with_test_candidates(view)
                .with_arguments(map.iter().map(|(at, arg)| (*at, (*arg).clone())).collect());
            let mut diagnostics = hgl_diagnostics::Diagnostics::new();
            let mut reader = Typer::from_env(env, tables.selecting, &mut diagnostics);
            check(&mut reader)
        },
    )
}

/// GEN-2d, GEN-5: select the default's calls with the result type and
/// written type arguments that the enclosing call supplies.
pub(crate) fn instance_default(
    program: &Program,
    callee: &Callee,
    arguments: &[Argument],
    index: usize,
) -> Option<(Expr, Type)> {
    let (module, declaration) = callee.declaration()?;
    let module = &program.modules[module];
    let owner = &module.declarations[declaration];
    let Detail::Callable(signature) = &module.details[declaration] else {
        return None;
    };
    let generic = signature.generics.get(index)?;
    let GenericKind::Value(ty) = &generic.kind else {
        return None;
    };
    let map: Vec<_> = signature
        .generics
        .iter()
        .map(|g| g.at)
        .zip(arguments)
        .collect();
    let expected = program.specialize_type(ty, &map);
    if !whole(&expected) || names_parameter(&expected) {
        return None;
    }
    // GEN-6g: the candidate supplies the place, but the operator owns
    // the names in an inherited initializer, including its type arguments.
    let inherited;
    let (scope, default, bindings) = if let Callee::Candidate {
        operator: (unit, slot),
        operator_generics,
        ..
    } = callee
    {
        let unit = &program.modules[*unit];
        let operator = &unit.declarations[*slot];
        let Detail::Callable(public) = &unit.details[*slot] else {
            return None;
        };
        let implementation = ((owner, signature), (operator, public));
        let (source, default) = default_source(program, implementation, generic)?;
        if source.is_some() {
            inherited = operator_bindings(signature, arguments, public, operator_generics);
            let bindings = public
                .generics
                .iter()
                .map(|g| g.at)
                .zip(&inherited)
                .collect();
            ((unit, operator, public), default, bindings)
        } else {
            ((module, owner, signature), default, map)
        }
    } else {
        (
            (module, owner, signature),
            generic_default(program, owner, generic)?,
            map,
        )
    };
    let expression = projected_default(
        program,
        scope,
        &default,
        &bindings,
        callee.test_candidates(),
        |reader| {
            reader.checking_defaults.push(default.at());
            let read = reader.read_source(&default, Some(&expected));
            let fitted = reader.fit(read, &expected, "a generic default");
            (!reader.results.diagnostics.has_errors()).then_some(fitted)
        },
    )?;
    Some((expression, expected))
}
