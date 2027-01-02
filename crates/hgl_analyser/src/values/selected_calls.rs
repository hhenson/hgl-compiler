//! The call an operator gives once its candidate is known: the one selected,
//! the one a requirement supplies, or none (GEN-5, GEN-7).

use super::Typer;
use super::call_terms::{Place, Wanted};
use super::callback_evidence::CallbackInputs;
use super::candidates::{
    AtInstance, Chosen, UNSETTLED, in_instance, keeps_function_read, named_alone, parameter_type,
};
use super::dependent_packs::{PackTypes, specialize_named_pack};
use super::fit::{placed, whole};
use super::inference::{fixed, generic_value_place, mentions};
use super::modes::Modes;
use super::operands::{argument_place, generic_default};
use super::operators::has_generic_configuration_default;
use super::requests::{Unfit, from_place};
use super::requirements::{BySides, Required, StatedUse, passes_value_on, requirement_inputs};
use super::selection::{Candidate, Settled};
use super::slots::Takes;
use super::unification::{infer, infer_key_parts, type_pack};
use crate::constant::Fault;
use crate::declared::{same_type, substitute_with_members, substitute_within, weight};
use crate::hir::{Callee, Expr, ExprKind, Form};
use crate::instance_set::Decision;
use crate::pack_types::MemberFault;
use crate::program::{OperatorRef, Role};
use crate::program_tables::{Given, ReflectedCall, Selecting};
use crate::selections::{Basis, Requested};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, Parameter, Signature, Type,
};
use crate::values::call_terms::CallKeys;
use crate::values::candidates::GivenOperands;
use crate::values::operands::{DeclarationOperands, SourceOperands};
use crate::{codes, error, hir};
use hgl_diagnostics::{Category, Location};
use std::collections::HashSet;

/// Puts in `body`, the body of an instance of `declaration` of `module`
/// for `generics`, the call of the candidate that each of `calls`, the
/// calls it selects for each instance ([`Selecting`]), selects there: as
/// the call would be read with those types in place (GEN-5). `calls` are
/// the declaration's body's ([`Module::selecting`]), its `expect` lines'
/// ([`Module::expect_selecting`]) or its defaults'. `after` is given each call so
/// put, for the instance's arguments to be put in place in what it
/// holds. A call that selects no one candidate is left with no callee;
/// the analyser has reported it (`instances_hold`).
/// Returns the calls that changed the result type used to check their uses.
///
/// `unwalked` takes the reports of what is in no body, a default: nothing
/// else reads its calls in an instance (GEN-7e).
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
    unwalked: Option<&std::cell::RefCell<hgl_diagnostics::Diagnostics>>,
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
    // What a body reports here has been reported where the program was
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
            type_packs: Some(packs),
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
        let Some((call, values)) = pending_call(expression, calls) else {
            return;
        };
        let selected =
            typer.select_at_instance(call, selection_env.instance(), packs, Some(values));
        let (mut chosen, given) = match selected {
            AtInstance::Selected(chosen, given, _) => (chosen, given),
            AtInstance::Rejected(report) => {
                typer.results.diagnostics.emit(report);
                return;
            }
            AtInstance::Untold => return,
        };
        // GEN-7, GEN-17: keep the public reflection as for immediate
        // selection. The placement walk below fills its forwarded inputs.
        if !call.operator_type_packs.is_empty() {
            chosen
                .public_type_packs
                .clone_from(&call.operator_type_packs);
        }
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
    body.locals = typer.flow.take_locals();
    retype_locals(body, &retagged);
    pass_on(&diagnostics, unwalked);
    changed_results
}

/// GEN-7: find the pending selection and its current inputs, including
/// a call wrapped in a provisional read of its result.
fn pending_call<'a>(
    expression: &Expr,
    calls: &'a [Selecting],
) -> Option<(&'a Selecting, Vec<Expr>)> {
    // A source read of the provisional result can be obsolete.
    // Replace it with the selected call in the actual place's form.
    let source_read = match &expression.kind {
        ExprKind::OrNull { result, .. } | ExprKind::Raised { result, .. } => Some(result.as_ref()),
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
        return None;
    };
    // The last put at the place: the reading of it that stands.
    let call = calls.iter().rfind(|call| call.at == source.at)?;
    if source_read.is_some() && (source.at != expression.at || call.result_read.is_none()) {
        return None;
    }
    let values = arguments
        .iter()
        .map(|argument| argument.value.clone())
        .collect();
    Some((call, values))
}

/// Emits each of `reports` in `to` as well, where there is one.
fn pass_on(
    reports: &hgl_diagnostics::Diagnostics,
    to: Option<&std::cell::RefCell<hgl_diagnostics::Diagnostics>>,
) {
    if let Some(to) = to {
        for report in reports.as_slice() {
            to.borrow_mut().emit(report.clone());
        }
    }
}

/// Gives each read in `body` of a local in `changed` the type that the
/// local has now.
fn retype_locals(body: &mut hir::Body, changed: &HashSet<usize>) {
    if changed.is_empty() {
        return;
    }
    let locals = &body.locals;
    hir::walk_statements_mut(&mut body.statements, &mut |expression| {
        if let ExprKind::Local(local) | ExprKind::Narrowed(local) = expression.kind
            && changed.contains(&local)
        {
            expression.ty = locals[local].ty.clone();
        }
    });
}

/// The candidate a call selected, as [`Typer::called`] gives it arguments.
struct CalledCandidate<'c> {
    module: usize,
    declaration: usize,
    /// Its signature as this call takes it.
    signature: &'c Signature,
    type_packs: &'c [hir::TypePackArgument],
    /// The place of each argument.
    bound: &'c [Place],
    /// The pack each callback reflects, by the argument's position.
    callbacks: &'c [(usize, hir::TypePackArgument)],
    /// The callbacks read on trial, by the argument's position (FN-17).
    dependent_callbacks: &'c [(usize, Expr)],
    /// The operator's signature, where the call's arguments still say what
    /// its generic parameters are.
    public: Option<&'c Signature>,
    /// True for a value candidate, false for a temporal one.
    value: bool,
}

impl CalledCandidate<'_> {
    /// The key of the argument `given` in the pack at `index`, where
    /// `bound` is a place in one: that of its own entry (FN-8b).
    fn pack_key(&self, bound: Place, index: usize, given: &Given) -> Option<hir::PackKey> {
        let Place::Pack(_, position) = bound else {
            return None;
        };
        type_pack(&self.signature.parameters[index], &self.signature.generics)
            .and_then(|generic| {
                self.type_packs
                    .iter()
                    .find(|pack| pack.parameter == generic)
            })
            .and_then(|pack| pack.keys.get(position))
            .cloned()
            .or_else(|| {
                Some(match given.key.name() {
                    None => hir::PackKey::Position(position),
                    Some(name) => hir::PackKey::Name(name.to_string()),
                })
            })
    }
}

/// The arguments of a call, each fitted to its parameter.
struct FittedInputs {
    arguments: Vec<hir::Argument>,
    /// The type of the argument given to each parameter of the operator.
    types: Vec<Option<Type>>,
    /// Where the arguments given in braces are (FN-18).
    braced: Vec<Location>,
    /// The written operands needed for core checks.
    checked: super::arguments::CheckedArguments,
}

/// The public signature of `operator`.
fn program_callable(program: &crate::Program, operator: OperatorRef) -> Option<&Signature> {
    match program.modules[operator.module]
        .details
        .get(operator.declaration)?
    {
        Detail::Callable(public) => Some(public),
        _ => None,
    }
}

/// GEN-6d: wrap a selected success payload only after selection is final.
fn selected_result(
    kind: ExprKind,
    ty: Type,
    success: Option<Type>,
    deferred: bool,
    at: Location,
) -> (ExprKind, Type) {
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

impl<'a> Typer<'a> {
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
        self.report_selected_struct_repeats(&chosen);
        let defaulted = chosen.defaulted().to_vec();
        let operator_defaulted = chosen.operator_defaulted();
        let asked = chosen.operator_arguments().to_vec();
        let Chosen {
            test,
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
        let mut operator_generics = public_generics.unwrap_or(operator_generics);
        let signature: &Signature = &taken;
        for warning in sequence_warnings {
            self.results.diagnostics.defer_warning(warning);
        }
        let program = self.env.program;
        let role = program.modules[module].declarations[declaration]
            .kind
            .role();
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
            return self.temporal_in_value_code(operator, (module, declaration), given, (form, at));
        }
        if selecting.is_none()
            && !type_packs.is_empty()
            && let Some(missing) =
                self.missing_pack_member((module, declaration), signature, &generics, &type_packs)
        {
            self.pack_member_fault(at, &missing);
            return (self.unselected(given, form), Type::Unknown);
        }
        let public = self.inferred_public(operator, &operator_generics);
        let candidate = CalledCandidate {
            module,
            declaration,
            signature,
            type_packs: &type_packs,
            bound: &bound,
            callbacks: &callbacks,
            dependent_callbacks: &dependent_callbacks,
            public,
            value: role == Some(Role::Value),
        };
        let fitted = self.fitted_inputs(&candidate, given, selecting.as_deref_mut());
        self.infer_inherited_defaults(public, &mut operator_generics, &fitted.types);
        let taken = [(&*generics, &*defaulted), (&asked, &operator_defaulted)];
        self.warn_default_brackets(operator, (module, declaration), taken);
        let site = self.results.reports().map(|_| at);
        let requirements = self.answers_under(test.as_deref(), |typer| {
            typer.answers_at(module, declaration, &generics, &[], site)
        });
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
                operator_defaulted,
                operator_type_packs: public_type_packs,
                module,
                declaration,
                generics,
                type_packs,
                defaulted,
                requirements,
                test_candidates: self.env.test_candidates,
            },
            arguments: fitted.arguments,
            form,
            text: None,
            braced: fitted.braced,
            lifted: false,
        };
        self.finished_call(&mut kind, false, fitted.checked);
        // FN-7, TIME-12: a direct body with no closed callee discards
        // its selections. Keep the native store call's parameter slots
        // and payload type for the enclosing instance's key check.
        if selecting.is_some()
            && self
                .anonymous_flow
                .as_ref()
                .is_some_and(|scope| scope.direct_only)
            && super::Selected::of(program, &kind)
                .and_then(|selected| selected.store_signature(program))
                .is_some()
        {
            selecting = None;
        }
        if selecting.is_none() {
            self.check_called_keys((module, declaration), &kind, at);
        }
        let deferred = selecting.is_some();
        let kind = match selecting {
            Some(selecting) => self.deferred_call(operator, *selecting, &kind, form, reported),
            None => kind,
        };
        let ty = signature.result.clone().unwrap_or(Type::Unknown);
        selected_result(kind, ty, success, deferred, at)
    }

    /// EXPR-9: warns where the call selected takes a default that writes a set
    /// or a dictionary in brackets for a parameter whose type names another,
    /// such as `const x: T`: the call says what that is. `own` is what each
    /// generic parameter of the candidate stands for, and which are left to a
    /// default, the candidate's or its operator's (GEN-6g). `public` is the
    /// same of the operator, for those that the candidate does not have.
    #[inline(never)]
    fn warn_default_brackets(
        &mut self,
        operator: OperatorRef,
        (module, index): (usize, usize),
        [own, public]: [(&[Argument], &[usize]); 2],
    ) {
        if own.1.is_empty() && public.1.is_empty() {
            return;
        }
        let program = self.env.program;
        let Some(theirs) = program_callable(program, operator) else {
            return;
        };
        let Some(Detail::Callable(ours)) = program.modules[module].details.get(index) else {
            return;
        };
        let candidate = &program.modules[module].declarations[index];
        let declared = &program.modules[operator.module].declarations[operator.declaration];
        let implementation = ((candidate, ours), (declared, theirs));
        let inherited = (own.1.iter()).filter_map(|&slot| {
            let generic = ours.generics.get(slot)?;
            let default = self.candidate_default(implementation, generic)?;
            Some((generic, default, &ours.generics))
        });
        let only_public = (public.1.iter()).filter_map(|&slot| {
            let generic = theirs.generics.get(slot)?;
            if ours.generics.iter().any(|own| own.name == generic.name) {
                return None;
            }
            let default = generic_default(program, declared, generic)
                .filter(|default| crate::laws::predicate(default.body(), default.used).is_none())?;
            Some((generic, default, &theirs.generics))
        });
        let inherited: Vec<_> = inherited.collect();
        let only_public: Vec<_> = only_public.collect();
        for (taken, given) in [(inherited, own.0), (only_public, public.0)] {
            let found: Vec<_> = given.iter().cloned().map(Some).collect();
            for (generic, default, generics) in taken {
                if let GenericKind::Value(declared) = &generic.kind {
                    let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
                    let expected = generic_value_place(declared, &own, &found);
                    self.warn_constant_brackets(default.view(), Some(&expected));
                }
            }
        }
    }

    /// GEN-5: reports that the candidate selected is temporal where value
    /// code calls the operator, and gives the call no callee.
    fn temporal_in_value_code(
        &mut self,
        operator: OperatorRef,
        (module, declaration): (usize, usize),
        given: Vec<Given>,
        (form, at): (Form, Location),
    ) -> (ExprKind, Type) {
        let program = self.env.program;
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
        (kind, Type::Unknown)
    }

    /// The member of a pack that the candidate's written types name and the
    /// packs of this call have not (GEN-17).
    fn missing_pack_member(
        &self,
        (module, declaration): (usize, usize),
        signature: &Signature,
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
    ) -> Option<MemberFault> {
        let program = self.env.program;
        let pack_types = PackTypes::new(&signature.generics, type_packs);
        let map: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(generics)
            .collect();
        pack_types.written_member_fault(program, &program.modules[module], declaration, &map)
    }

    /// The signature of `operator`, where the arguments of the call still
    /// say what its generic parameters are.
    fn inferred_public(
        &self,
        operator: OperatorRef,
        operator_generics: &[Argument],
    ) -> Option<&'a Signature> {
        if operator_generics.is_empty() {
            return None;
        }
        match self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)?
        {
            Detail::Callable(public) => Some(public),
            _ => None,
        }
    }

    /// Each argument as the candidate's parameter takes it.
    ///
    /// GEN-7: when an instance has to select again, `selecting` keeps the
    /// input expressions before the provisional candidate fits them. In
    /// particular, an implicit result read here must not decide the
    /// types used for the next selection (GEN-5, ERR-15).
    fn fitted_inputs(
        &mut self,
        candidate: &CalledCandidate,
        given: Vec<Given>,
        mut selecting: Option<&mut Selecting>,
    ) -> FittedInputs {
        let CalledCandidate {
            module,
            declaration,
            signature,
            type_packs,
            public,
            ..
        } = *candidate;
        let mut fitted = FittedInputs {
            arguments: Vec::with_capacity(given.len()),
            types: vec![None; public.map_or(0, |public| public.parameters.len())],
            braced: Vec::new(),
            checked: super::arguments::CheckedArguments::new(self.env.program, module, declaration),
        };
        for (position, given) in given.into_iter().enumerate() {
            let Some(&bound) = candidate.bound.get(position) else {
                fitted.checked.push(given.node.as_ref());
                fitted.arguments.push(hir::Argument {
                    parameter: None,
                    pack: None,
                    value: given.value,
                });
                continue;
            };
            // Options that select are kept among the generic arguments.
            let Some(index) = bound.parameter() else {
                continue;
            };
            fitted.checked.push(given.node.as_ref());
            let pack = candidate.pack_key(bound, index, &given);
            let projected = self.tuple_argument_type(signature, type_packs, bound);
            let ty = projected
                .as_ref()
                .or_else(|| parameter_type(signature, type_packs, bound))
                .unwrap_or(&Type::Unknown);
            let from_braces = given.key.braced();
            let from_public = public.and_then(|public| given.key.public_parameter(public));
            let by_function = given.by_function;
            let input = self.called_input(candidate, position, given, ty);
            if let Some(selecting) = &mut selecting {
                selecting.arguments[position].value = input.clone();
                if by_function {
                    selecting.arguments[position].retried = false;
                }
            }
            let value = self.fit_called_input(candidate, index, input, ty);
            if let Some(index) = from_public {
                fitted.types[index] = Some(value.ty.clone());
            }
            if from_braces {
                fitted.braced.push(value.at);
            }
            fitted.arguments.push(hir::Argument {
                parameter: Some(index),
                pack,
                value,
            });
        }
        fitted
    }

    /// The argument at `position`, read as the selected candidate has it:
    /// its parameter is of type `ty`.
    fn called_input(
        &mut self,
        candidate: &CalledCandidate,
        position: usize,
        given: Given,
        ty: &Type,
    ) -> Expr {
        // FN-17: the trial read was taken back. The selected
        // static argument now takes the candidate's template.
        let tried = candidate
            .dependent_callbacks
            .iter()
            .find(|(index, _)| *index == position)
            .map(|(_, value)| value);
        let anonymous = (given.node.as_ref()).is_some_and(|node| node.ungrouped().lambda());
        let mut input = if anonymous
            && given.by_function
            && let Some(Type::Function(read)) = tried.map(|value| &value.ty)
            && let Type::Function(template) = ty
            && (given.retried || !keeps_function_read(self.env.program, &given.value, template))
        {
            // GEN-34: its body's locals are the trial's, so it is read
            // again, with the input types that the trial resolved.
            let mut template = template.clone();
            let fixed = template.parameters.len();
            template
                .parameters
                .extend(read.parameters.iter().skip(fixed).cloned());
            self.operator_function_argument(given.source(), &template, &CallbackInputs::default())
        } else if let Some(value) = tried.filter(|_| !anonymous) {
            // GEN-5, OPS-2: the callback was read on trial, to
            // rank, with no part check; the selected one's is
            // checked here, where it is kept.
            self.check_selected_callback(value);
            value.clone()
        } else if given.by_function
            && let Type::Function(template) = ty
            && (given.retried || !keeps_function_read(self.env.program, &given.value, template))
        {
            self.operator_function_argument(given.source(), template, &CallbackInputs::default())
        } else if given.retried && !matches!(given.value.kind, ExprKind::StaticCallable(_))
            || self.read_for_place(&given, (candidate.bound[position], ty), candidate.value, {
                let slot = candidate.bound[position].parameter();
                slot.is_some_and(|slot| candidate.signature.parameters[slot].constant)
            })
        {
            // TYPE-12, EXPR-9: a `signal` says nothing of its argument.
            // GEN-5c.6: commit the same reading as the selected candidate.
            let fit = self
                .candidate_fit(candidate.value && candidate.bound[position].parameter().is_some());
            self.read_source_with_fit(
                given.source(),
                argument_place(given.reread_place(ty), given.source()),
                fit,
            )
        } else {
            given.value
        };
        if let Some((_, pack)) = candidate
            .callbacks
            .iter()
            .find(|(index, _)| *index == position)
        {
            specialize_named_pack(&mut input, Some(pack.clone()));
        }
        input
    }

    /// `input` fitted to the type `ty` of the parameter at `index`, but for
    /// what the candidate takes as it is.
    fn fit_called_input(
        &mut self,
        candidate: &CalledCandidate,
        index: usize,
        input: Expr,
        ty: &Type,
    ) -> Expr {
        // TST-16: use the same publication list as candidate admission.
        let input = if candidate.value {
            super::held::publications(input)
        } else {
            input
        };
        let parameter = &candidate.signature.parameters[index];
        // TYPE-12, TIME-9a.3: a value candidate reads the connection
        // unless the core operation takes only a list size or dictionary keys.
        if candidate.value
            && !matches!(ty, Type::Endpoint(_))
            && !super::held::structure_only(
                &input.ty,
                self.env.program,
                (candidate.module, candidate.declaration),
            )
            && self.reject_window_value(&input)
        {
            return Expr::unsettled(ExprKind::Unread, Type::Unknown, input.at);
        }
        let place = format!("the parameter `{}`", parameter.name);
        if matches!(input.kind, ExprKind::StaticCallable(_)) {
            input
        } else if (candidate.value
            || parameter.constant && self.category(&input) == hir::ValueCategory::Value)
            && self.fixed_list_input(ty, candidate.value, &input)
        {
            // TYPE-10: a value candidate, or a temporal candidate's
            // `const` parameter given a construction-time value, keeps
            // the argument's fixed-list type; lowering takes its entries.
            input
        } else if candidate.value
            && (self.lifted_window(ty, true, &input, Takes::Parameters)
                || self.lifted_atomic(ty, true, &input, Takes::Parameters))
        {
            // TYPE-11, FN-12: a value candidate is lifted over the
            // window; the argument stays the window's connection,
            // read whole as the `list<V>` it holds once all_valid.
            // TYPE-9: so is one over an atomic, given its complete
            // ordinary payload (`lifted_atomic`).
            input
        } else if !candidate.value {
            // TYPE-12: a temporal candidate's `signal` place takes
            // any connection (`candidate_argument_admits`).
            self.fit_input(input, ty, &place)
        } else {
            self.fit(input, ty, &place)
        }
    }

    /// GEN-2, GEN-6, UNIT-8: inherited configuration defaults
    /// receive the fitted argument's type, not the parameter's.
    /// Fitting a literal to f64? gives f64; it does not make it nullable.
    fn infer_inherited_defaults(
        &self,
        public: Option<&Signature>,
        operator_generics: &mut [Argument],
        fitted: &[Option<Type>],
    ) {
        let Some(public) = public else { return };
        let mut found: Vec<_> = operator_generics
            .iter()
            .map(|argument| match argument {
                Argument::Type(Type::Unknown | Type::Hole) => None,
                argument => Some(argument.clone()),
            })
            .collect();
        let supplied: Vec<_> = fitted.iter().map(Option::as_ref).collect();
        self.infer_operator_inputs(public, &mut found, &supplied);
        for (argument, resolved) in operator_generics.iter_mut().zip(found) {
            if let Some(resolved) = resolved {
                *argument = resolved;
            }
        }
    }

    /// Checks the keys of the types that the call `kind` gives a generic
    /// candidate (TYPE-1).
    fn check_called_keys(
        &mut self,
        (module, declaration): (usize, usize),
        kind: &ExprKind,
        at: Location,
    ) {
        let program = self.env.program;
        if let Some(Detail::Callable(declared_signature)) =
            program.modules[module].details.get(declaration)
            && !declared_signature.generics.is_empty()
        {
            let own: Vec<Location> = declared_signature.generics.iter().map(|g| g.at).collect();
            let callee_name = &program.modules[module].declarations[declaration].name;
            if let ExprKind::Call {
                callee, arguments, ..
            } = kind
            {
                crate::key_types::call_keys(
                    program,
                    (at, callee_name, self.modes.graph()),
                    declared_signature,
                    (&own, callee.generics(), callee.type_packs()),
                    arguments,
                    self.results.diagnostics,
                );
            }
        }
    }

    /// GEN-6d: whether the call at `at`, whose candidate each instance
    /// selects (GEN-7), gives no result: a candidate gives "none where the
    /// operator declares none", whichever is selected.
    pub(super) fn deferred_without_result(&self, callee: &Callee, at: Location) -> bool {
        matches!(callee, Callee::Unread | Callee::DeferredValue)
            && self
                .results
                .selections()
                .iter()
                .rev()
                .find(|call| call.at == at)
                .and_then(|call| program_callable(self.env.program, call.operator))
                .is_some_and(|public| public.result.is_none())
    }

    /// GEN-7: the call that each instance selects a candidate for, as
    /// `selecting` keeps it. It is recorded where nothing was reported since
    /// `reported`. `kind` is the call of the provisional candidate.
    fn deferred_call(
        &mut self,
        operator: OperatorRef,
        selecting: Selecting,
        kind: &ExprKind,
        form: Form,
        reported: usize,
    ) -> ExprKind {
        let program = self.env.program;
        if self.modes.graph() {
            self.constants_of(kind);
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
            self.results.record_selection(selecting);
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
    }

    /// EXPR-9: report struct-constant repeats of the selected candidate, whether
    /// the call selects it directly or defers that selection.
    fn report_selected_struct_repeats(&mut self, chosen: &Chosen<'_>) {
        if !chosen.generics.iter().any(|argument| {
            matches!(argument, Argument::Constant(constant)
                if crate::constant::holds_name(&constant.value))
        }) {
            return;
        }
        let Some(Detail::Callable(signature)) = self.env.program.modules[chosen.module]
            .details
            .get(chosen.declaration)
        else {
            return;
        };
        let mut found: Vec<_> = chosen.generics.iter().cloned().map(Some).collect();
        let mut repeats = Vec::new();
        self.give_struct_fields(&signature.generics, &mut found, Some(&mut repeats));
        self.emit_struct_repeats(&repeats);
    }

    /// [`Typer::note_asked`] of the one candidate `selected` for a use that
    /// gives `ty`.
    pub(super) fn note_selected(
        &mut self,
        (operator, public): (OperatorRef, &Signature),
        given: &[Given],
        selected: &[Chosen<'_>],
        ty: &Type,
    ) {
        if let [chosen] = selected {
            self.report_selected_struct_repeats(chosen);
            let callee = (chosen.module, chosen.declaration, &chosen.generics[..]);
            self.note_asked((operator, public), given, (callee, ty));
        }
    }

    /// Whether a type of the arguments `given` names a generic parameter
    /// of `own`.
    fn generic_operands(&self, given: &[Given], own: &[Location]) -> bool {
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
        given.iter().any(|given| {
            mentions(given.ty(), own)
                || reflects_own(given.ty())
                || self.listed_value(&given.value).is_some()
        })
    }

    /// GEN-3, GEN-7, GEN-8: the generic arguments written at a call of
    /// `operator`, as `said` has them, that name one of `own` and that the
    /// operator's `requires` reads. It then depends on the instance even where
    /// no operand does. Where the candidates are `untold`, so may a type that
    /// only a candidate's `requires` reads ([`named_alone`]).
    fn required_writing(
        &self,
        operator: OperatorRef,
        (said, untold): (Option<&[Option<Argument>]>, bool),
        own: &[Location],
    ) -> Vec<Argument> {
        let program = self.env.program;
        let declaration = &program.modules[operator.module].declarations[operator.declaration];
        let (Some(said), Some(public)) = (said, program_callable(program, operator)) else {
            return Vec::new();
        };
        let condition = declaration.requirement(program);
        let read: Vec<_> = (condition.iter())
            .flat_map(|condition| condition.generic_reads(program))
            .collect();
        (public.generics.iter().zip(said))
            .filter(|(generic, _)| {
                read.contains(&generic.at) || untold && named_alone(public, generic)
            })
            .filter_map(|(_, argument)| argument.as_ref())
            .filter(|argument| match argument {
                Argument::Type(ty) => mentions(ty, own),
                Argument::Constant(constant) => constant.value.names_one_of(own),
                Argument::NoResult => false,
            })
            .cloned()
            .collect()
    }

    /// GEN-7b, GEN-10h: the type of a value bound by a generic field loop
    /// also makes candidate selection depend on the instance's layout.
    pub(super) fn uses_generic_field(&self, given: &[Given], place: Option<&Type>) -> bool {
        self.flow.fields().iter().any(|field| {
            given
                .iter()
                .map(Given::ty)
                .chain(place)
                .any(|ty| mentions(ty, &[field.at]))
        })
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
    /// GEN-7 D2/D4, EXPR-8, EXPR-9, OPS-2: a collection or tuple literal can take
    /// its type from a candidate even when its entries are not constants.
    /// Each trial reads the entries against that member's candidate.
    pub(super) fn select_per_instance(
        &mut self,
        operator: OperatorRef,
        given: &[Given],
        (wanted, requested, operator_generics): (&Wanted, Option<&Type>, &[Argument]),
        (result_sets, operator_type_packs): (&[Vec<Type>], &[hir::TypePackArgument]),
        (form, at, name): (Form, Location, Location),
        (untold, provisional): (bool, Option<&mut Chosen<'a>>),
    ) -> Settled {
        // GEN-7, FN-19. A DeferredPackCall rereads the whole call once
        // the instance supplies the spread. A separate Selecting record
        // would replay only the written arguments and lose the pack keys.
        if wanted.named_spread.is_some() {
            return Settled::Elsewhere;
        }
        let own = self.stated_for();
        if own.is_empty() {
            return Settled::Elsewhere;
        }
        // GEN-8: `g<T>()` names T in what it writes alone. The operator's
        // `requires` is of that T, which only the instance knows (GEN-3).
        if !self.generic_operands(given, &own)
            && self
                .required_writing(operator, (wanted.said, untold), &own)
                .is_empty()
            && !wanted.place.is_some_and(|place| mentions(place, &own))
            && !result_sets.iter().flatten().any(|ty| mentions(ty, &own))
            && !(wanted.lifted.as_ref()).is_some_and(|lifted| mentions(&lifted.place, &own))
            && !given.iter().any(|given| {
                self.source_constant(given.source(), None)
                    .is_ok_and(|value| value.names_one_of(&own))
            })
        {
            if let Some(public) = program_callable(self.env.program, operator) {
                self.note_elsewhere((operator, public), given);
            }
            return Settled::Elsewhere;
        }
        self.report_per_instance(name);
        // GEN-7b, conditions 5 and 7: a requirement states the use whatever
        // options either names, and each instance selects its candidate with
        // the options given (GEN-7e).
        let stated = match program_callable(self.env.program, operator) {
            Some(public) => self.stated_use(
                (operator, public),
                given,
                (requested, wanted.place),
                wanted.said,
            ),
            None => None,
        };
        if let Some(StatedUse {
            gives,
            operands,
            named,
            incomplete,
        }) = stated
        {
            self.report_basis(name, Basis::Stated);
            // GEN-16h, condition 5: a requirement that names an option says
            // that the operator takes it.
            let configured = self.unnamed_configuration(operator, given, &named);
            // GEN-16i, condition 2: no warning where something else in the
            // `requires`, as a membership may, makes the use known with its
            // options. The operator's own parameter types say nothing of
            // it there either.
            if incomplete.is_some() || !configured.is_empty() {
                let mark = self.mark();
                let known = self.select_as_listed(
                    operator,
                    given,
                    (wanted, requested, operator_generics),
                    (result_sets, operator_type_packs),
                    (form, at, name),
                    (untold, None),
                );
                self.take_back(mark, false);
                if !matches!(known, Settled::Deferred(_)) {
                    let sides = (&operands[..], Some(&gives).filter(|gives| whole(gives)));
                    if !self.configuration_fits(operator, configured, sides, operator_generics) {
                        return Settled::Deferred(gives);
                    }
                    if let Some(incomplete) = incomplete {
                        self.warn_incomplete(name, operator, &incomplete);
                    }
                }
            }
            let record = self.selecting(
                (operator, given),
                (wanted, operator_generics),
                (result_sets, operator_type_packs),
                (form, at, name),
                Some(gives.clone()),
            );
            self.results.record_selection(record);
            return Settled::Deferred(gives);
        }
        self.select_as_listed(
            operator,
            given,
            (wanted, requested, operator_generics),
            (result_sets, operator_type_packs),
            (form, at, name),
            (untold, provisional),
        )
    }

    /// The record by which each instance selects its own candidate (GEN-7e),
    /// with what the use gives in the body where that is known.
    fn selecting(
        &self,
        (operator, given): (OperatorRef, &[Given]),
        (wanted, operator_generics): (&Wanted, &[Argument]),
        (result_sets, operator_type_packs): (&[Vec<Type>], &[hir::TypePackArgument]),
        (form, at, name): (Form, Location, Location),
        result: Option<Type>,
    ) -> Selecting {
        Selecting {
            at,
            name,
            operator,
            operator_generics: operator_generics.to_vec(),
            operator_type_packs: operator_type_packs.to_vec(),
            said: wanted.said.map(<[_]>::to_vec),
            form,
            arguments: given.to_vec(),
            place: wanted.place.cloned(),
            result_sets: result_sets.to_vec(),
            explicit_result: wanted.explicit_result,
            lifted: wanted.lifted.clone(),
            graph: self.modes.graph(),
            scope: None,
            result,
            result_read: None,
            tag_test: None,
        }
    }

    /// GEN-7b, condition 2: what a use comes to that the whole `requires` leaves
    /// without a candidate known to take it, where each side of an `||` in it
    /// makes one known, each in its own way. Each instance then selects its own
    /// (GEN-7e). The candidates are read again under one side at a time, and the
    /// type is unknown where the sides give more than one. It stays as it is
    /// `settled` where a side does not prove the use. `known` is whether the
    /// candidates read without the `requires` have one, and `past_requiring` how
    /// many requirements had passed a limit before they were read: a rejection
    /// names a limit passed since (GEN-13).
    pub(super) fn select_by_sides(
        &mut self,
        (operator, candidates, given): (OperatorRef, &[Candidate<'a>], &[Given]),
        asked: (&Wanted, Option<&Type>, &[Argument]),
        sets: (&[Vec<Type>], &[hir::TypePackArgument]),
        places: (Form, Location, Location),
        pending_default: Option<&ReflectedCall>,
        (settled, known, past_requiring): (Settled, bool, u32),
    ) -> Settled {
        let (wanted, _, operator_generics) = asked;
        let name = places.2;
        let settled = match (settled, self.past_requiring_since(past_requiring, name)) {
            (Settled::Rejected(report), Some(limit)) => {
                Settled::Rejected(report.with_note(limit.message))
            }
            (settled, _) => settled,
        };
        let open = match settled {
            Settled::Rejected(_) => true,
            Settled::Elsewhere => !known,
            Settled::Deferred(_) | Settled::Provisional => false,
        };
        if !open || wanted.named_spread.is_some() || !self.has_sides() {
            return settled;
        }
        let types: Vec<_> = given.iter().map(Given::ty).chain(wanted.place).collect();
        let mut gives: Vec<Type> = Vec::new();
        let by_sides = self.each_side(&types, &mut |typer| {
            let reported = typer.results.diagnostics.len();
            let cycles = typer.solver.cycles();
            let ((((mut selected, untold), _), _), _) =
                typer.with_call_requirements(operator, given, wanted, name, |typer, frame| {
                    typer.admitted_with_function_errors(
                        operator,
                        candidates,
                        given,
                        wanted,
                        pending_default,
                        frame,
                    )
                });
            if typer.solver.cycles() > cycles {
                return false;
            }
            let provisional = (selected.len() == 1).then(|| &mut selected[0]);
            let settled = typer.select_per_instance(
                operator,
                given,
                asked,
                sets,
                places,
                (untold, provisional),
            );
            let ty = match (settled, selected.as_slice()) {
                (Settled::Deferred(ty), _) => ty,
                (Settled::Provisional, [chosen])
                    if !chosen.ambiguous_reads && !chosen.default_fails() =>
                {
                    chosen.result().cloned().unwrap_or(Type::Unknown)
                }
                _ => return false,
            };
            let clean = typer.results.diagnostics.len() == reported;
            if clean {
                gives.push(ty);
            }
            clean
        });
        match by_sides {
            BySides::Proved => {}
            BySides::Unproved => return settled,
            BySides::PastLimit => {
                let Some(public) = program_callable(self.env.program, operator) else {
                    return settled;
                };
                let report = self.no_candidate_known((operator, public), (given, wanted), name);
                return Settled::Rejected(past_proof_limit(report));
            }
        }
        let agreed = gives
            .first()
            .filter(|first| gives.iter().all(|ty| ty == *first));
        let gives = agreed.cloned().unwrap_or(Type::Unknown);
        self.report_per_instance(name);
        self.report_basis(name, Basis::Listed);
        let record = self.selecting(
            (operator, given),
            (wanted, operator_generics),
            sets,
            places,
            Some(gives.clone()),
        );
        self.results.record_selection(record);
        Settled::Deferred(gives)
    }

    /// The report of a use in a generic body, named at `name`, for which the
    /// body's `requires` makes no candidate known (GEN-7).
    fn no_candidate_known(
        &self,
        (operator, public): (OperatorRef, &Signature),
        (given, wanted): (&[Given], &Wanted),
        name: Location,
    ) -> hgl_diagnostics::Diagnostic {
        let declared = (operator.module, operator.declaration);
        let operator_name = &self.env.program.modules[declared.0].declarations[declared.1].name;
        let report =
            self.no_one_candidate((operator_name, name), public, (given, wanted), (true, &[]));
        self.with_law_note(report, declared, public, given)
    }

    /// GEN-7b, GEN-17: the request and the decision of `record` for one
    /// combination of the types its body admits, with the reflected members
    /// it was `selected` with, where [`crate::open_calls`] asks.
    fn listed_decision(&self, record: &Selecting, selected: &AtInstance<'_>) -> Option<Decision> {
        let AtInstance::Selected(chosen, given, place) = selected else {
            return None;
        };
        if !self.observes_every_call() {
            return None;
        }
        let requested = place.clone().filter(whole).map(|ty| Requested {
            ty,
            written: record.explicit_result,
        });
        let chosen = std::slice::from_ref(&**chosen);
        let outcome = self.report_outcome(record.operator, given, chosen, 0, None);
        Some((requested, outcome))
    }

    /// [`Typer::select_per_instance`] for a call that names a generic
    /// parameter of the declaration, by what its `requires` states beside
    /// named operator requirements.
    fn select_as_listed(
        &mut self,
        operator: OperatorRef,
        given: &[Given],
        (wanted, requested, operator_generics): (&Wanted, Option<&Type>, &[Argument]),
        (result_sets, operator_type_packs): (&[Vec<Type>], &[hir::TypePackArgument]),
        (form, at, name): (Form, Location, Location),
        (untold, provisional): (bool, Option<&mut Chosen<'a>>),
    ) -> Settled {
        let own = self.stated_for();
        let written = self.required_writing(operator, (wanted.said, untold), &own);
        let generic_operands = self.generic_operands(given, &own)
            || !written.is_empty()
            || result_sets.iter().flatten().any(|ty| mentions(ty, &own));
        let arguments = [operator_generics, &written].concat();
        let evidence_types: Vec<_> = given
            .iter()
            .map(Given::ty)
            .chain(wanted.place)
            .chain(wanted.lifted.as_ref().map(|lifted| &lifted.place))
            .chain(result_sets.iter().flatten())
            .chain(arguments.iter().filter_map(|argument| match argument {
                Argument::Type(ty) => Some(ty),
                Argument::Constant(_) | Argument::NoResult => None,
            }))
            .collect();
        let uses_member = names_member(&evidence_types, &own);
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
                given
                    .iter()
                    .any(|arg| self.listed_value(&arg.value) == Some(*parameter))
                    || supplied
                        .iter()
                        .any(|value| value.names_one_of(&[*parameter]))
                    || passes_value_on(&arguments, *parameter)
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
        let choices = self.call_trials(&domains, &relevant, &member_dependencies, &[]);
        let (memberships, past_limit) = (choices.memberships, choices.past_limit);
        let mut ordinary_trials = choices.trials;
        // GEN-3b.5: an empty domain supplies no evidence. A candidate
        // already known to take the generic operands needs none.
        let admits_without_membership = ordinary_trials.is_empty()
            && (provisional.is_some() || memberships.is_empty() && !untold && !uses_member);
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
        let mut record = self.selecting(
            (operator, given),
            (wanted, operator_generics),
            (result_sets, operator_type_packs),
            (form, at, name),
            None,
        );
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
        let unresolved =
            |typer: &Self| typer.no_candidate_known((operator, public), (given, wanted), name);
        let unsettled = |typer: &Self| {
            let report = unresolved(typer).with_note(UNSETTLED);
            if uses_member {
                report.with_note(
                    "state a reflected member's type or finite alternatives, for example \
                     `requires Ps[k] == i64` or `requires Ps[k] in {i64, f64}` (GEN-7, GEN-17)",
                )
            } else {
                report
            }
        };
        let proof_limit = |typer: &Self| past_proof_limit(unresolved(typer));
        let can_try = given.iter().all(|given| {
            if !given.by_place {
                return true;
            }
            // GEN-7b, EXPR-8, EXPR-9: each candidate supplies the place
            // for a tuple or collection, including both forms of braces.
            let source = given.source();
            let node = source.view().ungrouped();
            (node.aggregate().is_some() && !node.pair())
                || !matches!(self.source_constant(source, None), Err(Fault::NotConstant))
        });
        if memberships.is_empty() && uses_member {
            ordinary_trials.push(Vec::new());
        }
        if !memberships.is_empty() && ordinary_trials.is_empty() {
            return Settled::Rejected(
                unresolved(self)
                    .with_note("no combination satisfies the stated finite requirements (GEN-3b)"),
            );
        }
        if !can_try || (ordinary_trials.is_empty() && !past_limit) {
            return Settled::Rejected(unsettled(self));
        }
        if ordinary_trials.is_empty() || ordinary_trials.len() > crate::INSTANCES {
            return Settled::Rejected(proof_limit(self));
        }
        // Each combination of members, as an instance would have it.
        let bound = self.flow.bound().to_vec();
        let no_packs = PackTypes::new(&[], &[]);
        let mut failed = None;
        let mut tried = 0;
        // The type the selected candidate gives in each combination.
        let mut results: Vec<Type> = Vec::new();
        let waiting_for_member = self.with_position(Modes::TRYING_MEMBER, true, |typer| {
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
                        // GEN-17, ERR-9: a pending pack lookup is judged in
                        // the selected arm before the operation depends on it.
                        if uses_member
                            && typer.modes.admitting_branch()
                            && typer.awaits_arm_pack_lookup(&evidence_types)
                        {
                            return true;
                        }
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
                            typer.select_with_types(
                                &record,
                                (combination, &no_packs),
                                None,
                                &|ty| {
                                    placed(
                                        substitute_with_members(ty, &bindings, &known, bound),
                                        &declared,
                                    )
                                },
                            )
                        };
                        let member = typer.listed_decision(&record, &selected);
                        let outcome = match selected {
                            // What a call is held to once its candidate is selected
                            // (`Typer::called`): a `var` parameter's place among them.
                            AtInstance::Selected(chosen, given, _) => {
                                let start = typer.results.diagnostics.len();
                                let (_, ty) = typer.called(
                                    operator,
                                    *chosen,
                                    given,
                                    Vec::new(),
                                    (form, name),
                                );
                                results.push(ty);
                                typer.results.diagnostics.as_slice()[start..]
                                    .first()
                                    .cloned()
                            }
                            AtInstance::Rejected(report) => Some(report),
                            AtInstance::Untold => Some(unsettled(typer)),
                        };
                        typer.take_back(mark, false);
                        if let Some(member) = member {
                            typer.report_member(name, None, member);
                        }
                        outcome.map(|report| (combination.clone(), members, report))
                    })
                });
                if rejected.is_some() {
                    failed = rejected;
                    break;
                }
            }
            false
        });
        if waiting_for_member {
            return Settled::Deferred(Type::Unknown);
        }
        if past_limit && failed.is_some() {
            return Settled::Rejected(proof_limit(self));
        }
        if let Some((combination, pack_members, report)) = failed {
            let mut members = self.members_named(&combination);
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
                let (program, generics) = (self.env.program, &public.generics);
                let (pattern, actual) = (&parameter.ty, argument.ty());
                infer_key_parts(program, pattern, actual, generics, &[], &mut found);
                infer(pattern, actual, generics, &mut found);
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
            .or_else(|| {
                let place = wanted.place_of_result();
                place.filter(|place| known(place)).cloned()
            })
            .or_else(|| {
                public
                    .result
                    .as_ref()
                    .map(|result| placed(substitute_within(result, &map), &operator_own))
                    .filter(|result| known(result))
            })
            // GEN-3, GEN-7: where the operator's own signature leaves its
            // result open, one type that the candidate of every combination
            // gives is the call's: the `Cmp` of `k3(x)` under `X == i64`
            // for `operator k3<T, O>(x: T) -> O` (#1495).
            .or_else(|| {
                let (first, rest) = results.split_first()?;
                (known(first) && rest.iter().all(|ty| ty == first)).then(|| first.clone())
            })
            // The lifted function is given this value whichever connection
            // the candidate of each instance gives.
            .or_else(|| {
                let lifted = wanted.lifted.as_ref()?;
                known(&lifted.place).then(|| lifted.place.clone())
            })
            // GEN-2, ERR-9: the members give different results, and nothing was
            // reported: an instance says which.
            .unwrap_or(Type::Hole);
        // GEN-7: membership admission also supplies a provisional result
        // to the declaration's consumers. An instance that selects another
        // result type must recheck those consumers, just as a provisional
        // candidate's result does.
        record.result = Some(gives.clone());
        self.report_basis(name, Basis::Listed);
        self.results.record_selection(record);
        Settled::Deferred(gives)
    }

    /// GEN-17, ERR-9: the operation needs a member whose lookup still waits
    /// for an instance. The key is checked in the scope that read the type.
    fn awaits_arm_pack_lookup(&self, types: &[&Type]) -> bool {
        self.flow.arm_pack_lookups().iter().any(|lookup| {
            types.iter().any(|ty| {
                ty.any_part(
                    &|part| same_type(part, &lookup.member) == Some(true),
                    &|_| false,
                )
            }) && !self.admission_has_pack_key(&lookup.member, lookup.guards)
        })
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
        // GEN-5c condition 6: the lifted function reads this connection.
        if let Some(lifted) = &call.lifted {
            let passed = super::held::held_type(self.env.program, &value.ty);
            let place = in_place(&lifted.place);
            if passed != value.ty
                && (self.admits(&place, &passed)
                    || super::fit::fixed_list_for_parameter(&place, &passed))
            {
                return value;
            }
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

    /// The generic arguments of a use of the operator `public` under a
    /// requirement of `operands` that gives `result`, `written` being what
    /// the call says of them.
    fn required_generics(
        &mut self,
        operator: OperatorRef,
        public: &Signature,
        (operands, result): (&[Type], Option<&Type>),
        mut written: Vec<Argument>,
    ) -> Result<Vec<Argument>, Unfit> {
        let implicit_configuration =
            written.is_empty() && has_generic_configuration_default(public);
        if !implicit_configuration && written.is_empty() {
            return Ok(written);
        }
        // The requirement supplies the ordinary operand types. A brace
        // entry is checked against those types (FN-18), so it cannot
        // redefine the generic type of an ordinary operand.
        let mut inferred = vec![None; public.generics.len()];
        let supplied = requirement_inputs(public, operands, &[]);
        from_place(public, result, &supplied, &mut inferred);
        if implicit_configuration {
            // A symbol has no written generic arguments. Resolve defaults
            // in the public signature with the requirement's operand types.
            let requested = self.output_requested(operator, public, inferred, &supplied, false);
            return match requested.unfit {
                Some(unfit) => Err(unfit),
                None => Ok(requested.generics),
            };
        }
        self.infer_operator_inputs(public, &mut inferred, &supplied);
        for (argument, found) in written.iter_mut().zip(inferred) {
            if let Some(found) = found {
                *argument = found;
            }
        }
        Ok(written)
    }

    /// The configuration arguments among `given` that are not `named`, each
    /// with the parameter that the operator itself declares (FN-18).
    fn unnamed_configuration<'g>(
        &self,
        operator: OperatorRef,
        given: &'g [Given],
        named: &HashSet<String>,
    ) -> Vec<(&'g Given, &'a Parameter)> {
        let Some(public) = program_callable(self.env.program, operator) else {
            return Vec::new();
        };
        given
            .iter()
            .filter_map(|given| {
                let parameter = &public.parameters[given.key.public_parameter(public)?];
                (parameter.configuration && !named.contains(&parameter.name))
                    .then_some((given, parameter))
            })
            .collect()
    }

    /// FN-18: whether each of `configured` fits the parameter that the
    /// operator itself declares, where a requirement of `operands` that
    /// gives `result` states the use. Each instance selects by the
    /// candidates' own parameters, and does not ask this. One that does not
    /// fit is reported.
    fn configuration_fits(
        &mut self,
        operator: OperatorRef,
        configured: Vec<(&Given, &Parameter)>,
        (operands, result): (&[Type], Option<&Type>),
        written: &[Argument],
    ) -> bool {
        let Some(public) = program_callable(self.env.program, operator) else {
            return true;
        };
        if configured.is_empty() {
            return true;
        }
        let supplied = (operands, result);
        let Ok(generics) = self.required_generics(operator, public, supplied, written.to_vec())
        else {
            return true;
        };
        let map: Vec<_> = fixed(&public.generics).zip(&generics).collect();
        let reported = self.results.diagnostics.len();
        let mark = self.mark();
        for (given, parameter) in configured {
            let ty = substitute_within(&parameter.ty, &map);
            let place = format!("configuration parameter `{}`", parameter.name);
            self.argument_value(given.clone(), &ty, &place);
        }
        let reports = self.results.diagnostics.as_slice()[reported..].to_vec();
        // The arguments stand as they were read, for each instance to fit.
        if self.take_back(mark, false) {
            return true;
        }
        for report in reports {
            self.results.diagnostics.emit(report);
        }
        false
    }

    /// The call of an operation the enclosing declaration requires
    /// (GEN-7): of the type the requirement's arrow states, and of no
    /// known type where it states none. No candidate is selected: that
    /// is done where the generic parameters are known. An argument
    /// whose first reading was taken back is read where it stands, as
    /// the type the requirement supplies.
    pub(super) fn call_required(
        &mut self,
        operator: OperatorRef,
        required: Required,
        given: Vec<Given>,
        mut operator_generics: Vec<Argument>,
        (form, at): (Form, Location),
    ) -> (ExprKind, Type) {
        let Required {
            index,
            result,
            operands,
            places,
        } = required;
        self.report_basis(at, Basis::Stated);
        let public = match &self.env.program.modules[operator.module].details[operator.declaration]
        {
            Detail::Callable(public) => public,
            _ => unreachable!("a requirement names an operator signature"),
        };
        let supplied = (&operands[..], result.as_ref());
        match self.required_generics(operator, public, supplied, operator_generics) {
            Ok(generics) => operator_generics = generics,
            Err(unfit) => {
                self.results.diagnostics.emit(unfit.diagnostic(public, at));
                return (self.unselected(given, form), Type::Unknown);
            }
        }
        let map: Vec<_> = fixed(&public.generics).zip(&operator_generics).collect();
        let configuration = places.iter().any(|place| place.operand.is_none()).then(|| {
            Box::new(hir::ConfigurationRead {
                raise: self.raise_here(),
                result: self.result_type().cloned(),
                anonymous: self.env.anonymous.is_some(),
            })
        });
        let arguments = given
            .into_iter()
            .zip(places)
            .map(|(given, place)| {
                let value = match place.operand {
                    Some(operand) if given.retried || given.alone.is_some() => self.argument_value(
                        given,
                        &operands[operand],
                        "the operand its requirement supplies",
                    ),
                    Some(_) => given.value,
                    None => {
                        let configuration = &public.parameters[place.parameter];
                        let ty = substitute_within(&configuration.ty, &map);
                        // Check the public place now. The candidate's
                        // place chooses its own form once it is known.
                        let value = self.argument_read(given, &ty);
                        self.fit(
                            value.clone(),
                            &ty,
                            &format!("configuration parameter `{}`", configuration.name),
                        );
                        value
                    }
                };
                hir::Argument {
                    parameter: Some(place.parameter),
                    pack: None,
                    value,
                }
            })
            .collect();
        let kind = ExprKind::Call {
            callee: Callee::Required {
                operator: (operator.module, operator.declaration),
                requirement: index,
                operator_generics,
                operator_type_packs: Vec::new(),
                configuration,
            },
            arguments,
            form,
            text: None,
            braced: Vec::new(),
            lifted: false,
        };
        (kind, result.unwrap_or(Type::Unknown))
    }

    /// [`Typer::unselected`] for a named call that still waits, with its type
    /// `ty`. An operand can report for the first time where it is read again
    /// here. Nothing in `ty` is then still to be inferred (ERR-9).
    pub(super) fn unselected_waiting(&mut self, given: Vec<Given>, ty: Type) -> (ExprKind, Type) {
        let reported = self.results.diagnostics.len();
        let kind = self.unselected(given, Form::Named);
        if self.results.diagnostics.len() == reported {
            (kind, ty)
        } else {
            (kind, super::fit::rejected(ty))
        }
    }

    /// The call of an operator for which no candidate is selected: its
    /// arguments as they were read, and no callee. One whose first
    /// reading was taken back is read where it stands.
    pub(super) fn unselected(&mut self, given: Vec<Given>, form: Form) -> ExprKind {
        let arguments = given
            .into_iter()
            .map(|given| hir::Argument {
                parameter: None,
                pack: None,
                value: if given.retried && !given.by_function {
                    if let Some(schema) = &given.explicit
                        && (super::braces::contains_braced_literal(given.source().view())
                            || !given.by_place && super::fit::aggregate_pattern(schema))
                    {
                        self.read_source_with_fit(
                            given.source(),
                            Some(schema),
                            super::expressions::ExpressionFit::InputPattern,
                        )
                    } else {
                        // GEN-7: a symbolic request can leave no candidate
                        // while other parts of this input are closed.
                        let place = given.symbolic_place.as_ref();
                        self.read_source(given.source(), place.or(Some(&Type::Unknown)))
                    }
                } else {
                    given.value
                },
            })
            .collect();
        ExprKind::Call {
            callee: Callee::Unread,
            arguments,
            form,
            text: None,
            braced: Vec::new(),
            lifted: false,
        }
    }
}

/// `report` of a use whose proof takes more combinations than are tried.
fn past_proof_limit(report: hgl_diagnostics::Diagnostic) -> hgl_diagnostics::Diagnostic {
    report.with_note(format!(
        "the analyser's limit of {} combinations of stated requirements was reached \
         while proving this call (GEN-7)",
        crate::INSTANCES
    ))
}

/// GEN-17: whether one of `types` names a member of a pack of `own`.
fn names_member(types: &[&Type], own: &[Location]) -> bool {
    types.iter().any(|ty| {
        ty.any_part(
            &|part| matches!(part, Type::PackMember { pack, .. } if own.contains(pack)),
            &|_| false,
        )
    })
}
