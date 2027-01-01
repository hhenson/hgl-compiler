//! Reads and fits the defaults an operator gives its candidates, and tells
//! which declarations leave a default to their instances. The walk over the
//! defaults that calls leave out is in `omitted_defaults`.
//!
//! The operator owns the default (GEN-6). The declaration pass binds and
//! checks the expression in its defining scope (UNIT-7). With generic
//! arguments in place, the selected parameter gives it a type (UNIT-8).

use crate::hir::TypePackArgument;
use crate::substitution::Specialization;
use crate::values::constants::FieldDefaults;
use easy_ext::ext;
use std::cell::RefCell;
use std::collections::HashMap;

use hgl_diagnostics::{Category, Diagnostics, Location};

use super::constants::parameter_default_type;
use super::fit::{fixed_list_for_parameter, whole};
use super::requirements::contains_location;
use super::{Env, PackTypes, Tables, Typer, lifting};
use crate::declared::names_parameter;
use crate::hir::{
    self, Body, Callee, ConfigurationRead, DefaultExpr, Expr, ExprKind, Value, walk_statements_mut,
};
use crate::program::{Module, Program};
use crate::program_tables::{Entry, Obligation};
use crate::types::{Argument, Detail, FieldRef, Parameter, Type};
use crate::{codes, error};

/// GEN-7e, FN-18: a deferred reference can gain or lose configuration
/// defaults when the concrete operands select its final candidate.
pub(super) fn provisional_callback(value: &Expr, deferred: &[Obligation]) -> bool {
    matches!(&value.kind, ExprKind::StaticCallable(callee) if matches!(callee.as_ref(), Callee::Candidate { .. }))
        && deferred
            .iter()
            .any(|item| item.entry == Entry::Select && contains_location(value.at, item.at))
}

/// True where an instance can resolve a default's expected type or
/// the selected configuration of a required call.
pub(super) fn selects_configuration(program: &Program, unit: &Module, declaration: usize) -> bool {
    let has_default = |operator: (usize, usize)| {
        let unit = &program.modules[operator.0];
        let Some(Detail::Callable(signature)) = unit.details.get(operator.1) else {
            return false;
        };
        let own: Vec<Location> = signature.generics.iter().map(|g| g.at).collect();
        signature.parameters.iter().any(configuration_default)
            || unit.defaults.get(operator.1).is_some_and(|defaults| {
                signature
                    .parameters
                    .iter()
                    .zip(defaults)
                    .any(|(parameter, default)| {
                        default
                            .as_ref()
                            .is_some_and(|default| default.depends_on_generics(&parameter.ty, &own))
                    })
            })
    };
    if [&unit.selecting, &unit.expect_selecting]
        .iter()
        .any(|sites| {
            sites.get(declaration).is_some_and(|calls| {
                calls
                    .iter()
                    .any(|call| has_default((call.operator.module, call.operator.declaration)))
            })
        })
    {
        return true;
    }
    fn in_body(
        program: &Program,
        body: &Body,
        has_default: &dyn Fn((usize, usize)) -> bool,
        deferred: &[Obligation],
    ) -> bool {
        let mut found = false;
        hir::walk_statements(&body.statements, &mut |value| {
            if found {
                return;
            }
            // Calls and FN-17 references select the same defaults.
            found = match crate::instance_set::called_or_referenced(value) {
                Some(Callee::Required {
                    configuration: Some(_),
                    ..
                }) => true,
                Some(Callee::Required { operator, .. }) => has_default(*operator),
                Some(Callee::Candidate {
                    operator,
                    module,
                    declaration,
                    ..
                }) => {
                    has_default(*operator)
                        || has_default((*module, *declaration))
                        || provisional_callback(value, deferred)
                }
                Some(Callee::Anonymous(function)) => {
                    in_body(program, &function.body, has_default, deferred)
                }
                Some(Callee::Unread) => matches!(value.kind, ExprKind::StaticCallable(_)),
                Some(callee) => callee.declaration().is_some_and(has_default),
                None => {
                    matches!(value.kind, ExprKind::Construct { .. })
                        && omitted_fields(program, value)
                            .any(|(_, field)| program.field_default_depends(field))
                }
            };
        });
        found
    }
    let Some(owner) = unit
        .declarations
        .get(declaration)
        .and_then(|declared| declared.owner)
    else {
        return false;
    };
    let deferred = program.deferred_uses.borrow();
    let needs_instance = |body: &Body| {
        in_body(
            program,
            body,
            &has_default,
            deferred.of(owner).map_or(&[], Vec::as_slice),
        )
    };
    unit.bodies
        .get(declaration)
        .and_then(Option::as_ref)
        .is_some_and(needs_instance)
        || unit
            .expectations
            .get(declaration)
            .is_some_and(|lines| !lines.lines.is_empty() && needs_instance(&lines.as_body()))
}

/// UNIT-8, GEN-10: `parameter` with the type a call gives it: the call's
/// generic arguments in place, and the types of its packs, whose slots
/// among those arguments are placeholders.
pub(crate) fn applied_parameter(
    program: &Program,
    parameter: &Parameter,
    map: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
) -> Parameter {
    let ty = packs.project(&parameter.ty, map).unwrap_or(Type::Unknown);
    Parameter {
        ty: program.resolve_instance_type(ty),
        ..parameter.clone()
    }
}

/// The fields a construction leaves out that have a default, each with
/// its place among the struct's fields (TYPE-5).
pub(crate) fn omitted_fields<'a>(
    program: &'a Program,
    value: &'a Expr,
) -> impl Iterator<Item = (usize, crate::types::FieldRef)> + 'a {
    let (members, arguments) = match &value.kind {
        ExprKind::Construct {
            module,
            declaration,
            arguments,
            ..
        } => match program.modules[*module].details.get(*declaration) {
            Some(Detail::Struct(read)) => (&read.members[..], &arguments[..]),
            _ => (&[][..], &[][..]),
        },
        _ => (&[][..], &[][..]),
    };
    members
        .iter()
        .enumerate()
        .filter(|(slot, _)| {
            !arguments
                .iter()
                .any(|argument| argument.parameter == Some(*slot))
        })
        .filter_map(|(slot, member)| Some((slot, member.default?)))
}

/// The calls of a default that depend on the generic arguments are made by
/// the call that omits it, a configuration parameter's too (FN-18). Pack
/// guards retain their dedicated traversal.
/// `own` are the generic parameters of the function that declares it.
pub(super) fn follows_omitted_default(
    parameter: &Parameter,
    default: &hir::DefaultExpr,
    own: &[Location],
) -> bool {
    !default.needs_pack_specialization()
        && (names_parameter(&parameter.ty) || default.names_generic_parameter(own))
}

/// A configuration parameter with a default of its own.
fn configuration_default(parameter: &Parameter) -> bool {
    parameter.configuration && parameter.has_default
}

/// GEN-16: a call in a default uses the operator's own requirements,
/// with the operator's types in place and its lexical candidates visible.
pub(crate) fn operator_default_answers(
    program: &Program,
    (operator, view): ((usize, usize), Option<crate::TestCandidateScope>),
    generics: &[Argument],
    uses: &[(usize, Location)],
    diagnostics: &mut Diagnostics,
) -> Vec<hir::Answer> {
    with_configuration_typer(program, (operator, view), diagnostics, |typer| {
        typer.answers_for_default(operator.0, operator.1, generics, uses)
    })
}

/// Apply the ordinary place rules to the substituted expression in the
/// operator's context. No syntax or nested defaults are read again.
pub(crate) fn fit_operator_default(
    program: &Program,
    (operator, view): ((usize, usize), Option<crate::TestCandidateScope>),
    mut value: Expr,
    parameter: &Parameter,
    diagnostics: &mut Diagnostics,
) -> Expr {
    let null = matches!(value.kind, ExprKind::Literal(Value::Null));
    let expected = parameter_default_type(&parameter.ty, null);
    if value.ty == *expected
        || names_parameter(expected)
        || !whole(expected)
        || names_parameter(&value.ty)
    {
        return value;
    }
    if null {
        if matches!(expected, Type::Nullable(_)) {
            value.ty = expected.clone();
        } else if !matches!(expected, Type::Unknown | Type::Hole | Type::Signal) {
            diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                value.at,
                format!(
                    "`null` is no default of `{}`, which takes `{expected}`",
                    parameter.name
                ),
                "TYPE-14",
            ));
        }
        return value;
    }
    // TYPE-10, GEN-5d: a parameter takes a list of any size (`left_out`).
    if fixed_list_for_parameter(expected, &value.ty) {
        return value;
    }
    let place = format!("the default of `{}`", parameter.name);
    let mut value = with_configuration_typer(program, (operator, view), diagnostics, |typer| {
        typer.fit_default(value, &parameter.ty, expected, &place)
    });
    lifting::record_value(program, &mut value);
    value
}

/// Fits supplied configuration as a value of the selected candidate's
/// parameter (FN-18). The original call still checks its public type.
pub(crate) fn fit_required_configuration(
    program: &Program,
    caller: (usize, usize),
    mut value: Expr,
    expected: &Type,
    name: &str,
    context: &ConfigurationRead,
    diagnostics: &mut Diagnostics,
) -> Expr {
    if names_parameter(expected) || !whole(expected) || names_parameter(&value.ty) {
        return value;
    }
    if matches!(value.kind, ExprKind::Literal(Value::Null)) {
        if matches!(expected, Type::Nullable(_)) {
            value.ty = expected.clone();
        } else if !matches!(expected, Type::Unknown | Type::Hole | Type::Signal) {
            diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                value.at,
                format!(
                    "`null` cannot be given to the configuration parameter `{name}`, which takes `{expected}`"
                ),
                "TYPE-14",
            ));
        }
        return value;
    }
    fit_configuration(
        program,
        caller,
        value,
        expected,
        name,
        Some(context),
        diagnostics,
    )
}

fn fit_configuration(
    program: &Program,
    declaration: (usize, usize),
    value: Expr,
    expected: &Type,
    name: &str,
    context: Option<&ConfigurationRead>,
    diagnostics: &mut Diagnostics,
) -> Expr {
    with_configuration_typer(program, (declaration, None), diagnostics, |typer| {
        typer.fit_with(
            value,
            expected,
            &format!("the configuration parameter `{name}`"),
            context,
        )
    })
}

/// Runs `use_typer` with a bare reader in the context of the callable
/// `declaration`: its module, its signature and no written types or calls.
/// It sees the candidates of `view` where the caller has one (TST-1).
/// What it reports goes to `diagnostics`. Panics where `declaration` is no
/// callable.
pub(super) fn with_configuration_typer<T>(
    program: &Program,
    (declaration, view): ((usize, usize), Option<crate::TestCandidateScope>),
    diagnostics: &mut Diagnostics,
    use_typer: impl FnOnce(&mut Typer<'_>) -> T,
) -> T {
    let owner = &program.modules[declaration.0];
    let Detail::Callable(signature) = &owner.details[declaration.1] else {
        unreachable!("configuration is read in a callable declaration");
    };
    let (written, calls) = (HashMap::new(), HashMap::new());
    let selecting = RefCell::new(Vec::new());
    let found = Tables {
        annotations: &written,
        applications: &calls,
        selecting: &selecting,
    };
    let declared = &owner.declarations[declaration.1];
    let env = Env::new(program, owner, declared, signature, found).with_test_candidates(view);
    let mut typer = Typer::from_env(env, found.selecting, diagnostics);
    use_typer(&mut typer)
}

/// The reading of a field's default.
#[ext(FieldDefaultReads)]
impl Program {
    /// [`Program::specialize_field_default`], with what the arguments
    /// make wrong of the default reported into `reports`: the check of a
    /// construction that leaves the field out (TYPE-5, UNIT-8).
    pub(crate) fn read_field_default(
        &self,
        field: FieldRef,
        arguments: &[Argument],
        widths: Option<&[usize]>,
        expected: &Type,
        reports: &mut Diagnostics,
    ) -> Option<DefaultExpr> {
        let mut diagnostics = Diagnostics::new();
        let read = self.applied_field_default(
            field,
            (arguments, widths),
            expected,
            false,
            &mut diagnostics,
        )?;
        for report in diagnostics.as_slice() {
            reports.emit(report.clone());
        }
        if diagnostics.has_errors() {
            return None;
        }
        let mut body = read.into_body();
        record_field_default_lambda_arguments(&mut body, arguments);
        super::record(self, &mut body, false);
        Some(DefaultExpr::from_body(body))
    }
}

/// GEN-13 and FN-17: the same lambda in a reread field default can hold
/// different values and types for different applications of its struct.
fn record_field_default_lambda_arguments(body: &mut Body, arguments: &[Argument]) {
    walk_statements_mut(&mut body.statements, &mut |expression| {
        let callee = match &mut expression.kind {
            ExprKind::Call { callee, .. } => callee,
            ExprKind::StaticCallable(callee) => std::sync::Arc::make_mut(callee),
            _ => return,
        };
        if let Callee::Anonymous(function) = callee {
            function
                .specialization
                .generics
                .extend_from_slice(arguments);
            record_field_default_lambda_arguments(&mut function.body, arguments);
        }
    });
}

/// GEN-4c, GEN-6g: what a candidate's parameter inherits from its operator
/// where a call leaves it out.
pub(crate) enum InheritedDefault<'a> {
    /// The operator writes none, or the parameter takes none of it.
    Absent,
    /// The operator writes one, and its expression is not read yet (UNIT-8).
    Pending,
    /// The operator's parameter that declares it, and the expression.
    Given(usize, &'a DefaultExpr),
}

impl<'a> InheritedDefault<'a> {
    /// The declaring parameter and the expression, once it is read.
    pub(crate) fn given(self) -> Option<(usize, &'a DefaultExpr)> {
        match self {
            Self::Given(index, default) => Some((index, default)),
            Self::Absent | Self::Pending => None,
        }
    }
}

/// A configuration default an implementation inherits.
#[ext(ConfigurationDefaults)]
impl Program {
    /// The operator's configuration default inherited by a candidate's parameter
    /// at `slot` (GEN-6g, condition 3). There is none where the candidate
    /// writes its own (condition 2), as for candidate-only configuration.
    pub fn inherited_configuration_default(
        &self,
        callee: &Callee,
        slot: usize,
    ) -> Option<&DefaultExpr> {
        let (_, default) = self.callee_default(callee, slot, true).given()?;
        Some(default)
    }
}

/// The defaults an operator gives its candidates.
#[ext(OperatorDefaultReads)]
impl Program {
    /// GEN-4c, GEN-6g: the operator's default that a call of the candidate
    /// `callee` gives its parameter at `slot` where it is left out: a
    /// configuration parameter's, and that of a parameter in the
    /// parentheses the candidate writes no default for and which admits it.
    /// A `var` parameter admits none (FN-15), and `null` only a `signal`
    /// (TYPE-12) or one written `T?`, which has that of itself (UNIT-8).
    /// [`Program::inherited_default`] holds it to the type the call gives.
    pub(crate) fn operators_default(&self, callee: &Callee, slot: usize) -> Option<&DefaultExpr> {
        let (_, default) = self.callee_default(callee, slot, false).given()?;
        Some(default)
    }

    /// [`Program::operator_parameter_default`] of the candidate that `callee`
    /// names. Any other callee inherits none.
    pub(crate) fn callee_default(
        &self,
        callee: &Callee,
        slot: usize,
        configuration_only: bool,
    ) -> InheritedDefault<'_> {
        match callee {
            Callee::Candidate {
                operator,
                module,
                declaration,
                ..
            } => self.operator_parameter_default(
                *operator,
                (*module, *declaration),
                slot,
                configuration_only,
            ),
            _ => InheritedDefault::Absent,
        }
    }

    /// GEN-6g, UNIT-8: the public slot and initializer actually inherited
    /// by a candidate parameter. Cycle checking needs the declaring slot,
    /// while specialization uses the expression written there.
    pub(crate) fn operator_parameter_default(
        &self,
        operator: (usize, usize),
        called: (usize, usize),
        slot: usize,
        configuration_only: bool,
    ) -> InheritedDefault<'_> {
        use InheritedDefault::{Absent, Given, Pending};
        let signature = |(module, declaration): (usize, usize)| match self
            .modules
            .get(module)?
            .details
            .get(declaration)?
        {
            Detail::Callable(signature) => Some(signature),
            _ => None,
        };
        let (Some(public), Some(candidate)) = (signature(operator), signature(called)) else {
            return Absent;
        };
        let Some(taken) = candidate.parameters.get(slot) else {
            return Absent;
        };
        if taken.has_default || !taken.configuration && (configuration_only || taken.var) {
            return Absent;
        }
        let Some(index) = public
            .candidate_parameters(candidate)
            .position(|index| index == Some(slot))
        else {
            return Absent;
        };
        let read = (self.modules[operator.0].defaults.get(operator.1))
            .and_then(|defaults| defaults.get(index)?.as_ref());
        let Some(default) = read else {
            return match public.parameters[index].has_default {
                true => Pending,
                false => Absent,
            };
        };
        let null = matches!(default.value.kind, ExprKind::Literal(Value::Null));
        match taken.configuration || !null || taken.ty == Type::Signal {
            true => Given(index, default),
            false => Absent,
        }
    }

    /// GEN-6/10/17: inherited defaults use the public operator's packs,
    /// preserving reflected keys and falling back to positional tuple arguments.
    /// This applies even when the selected candidate has no generics.
    pub(crate) fn operator_default_packs(
        &self,
        operator: (usize, usize),
        generics: &[Argument],
        reflected: &[TypePackArgument],
    ) -> Vec<TypePackArgument> {
        let Detail::Callable(signature) = &self.modules[operator.0].details[operator.1] else {
            return Vec::new();
        };
        signature
            .generics
            .iter()
            .zip(generics)
            .enumerate()
            .filter_map(|(index, (generic, argument))| {
                if !matches!(generic.kind, crate::GenericKind::Pack { .. }) {
                    return None;
                }
                if let Some(pack) = reflected.iter().find(|pack| pack.parameter == index) {
                    return Some(pack.clone());
                }
                let Argument::Type(Type::Tuple(types)) = argument else {
                    return None;
                };
                Some(TypePackArgument::positional(index, types.clone()))
            })
            .collect()
    }
}
