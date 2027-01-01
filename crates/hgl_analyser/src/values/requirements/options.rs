//! What a named operator requirement asks for beside its types: the options
//! it names in braces (GEN-16h), and whether the declaration that states it
//! is a graph, whose operators may select a temporal candidate (GEN-16b).

use super::{OperatorRef, RequirementType, SourceUse, names_value_parameter};
use crate::body::{TokenSite, terms::Role as InputRole};
use crate::constant::{Fault, Typed};
use crate::program::{Binding, DeclarationKind, Phase, Program};
use crate::program_tables::{Given, Key, OptionReadings};
use crate::type_facts::mentions_any;
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, Scalar, Signature,
    Type,
};
use crate::values::Typer;
use crate::values::call_terms::CallKeys;
use crate::values::call_terms::GivenTerms;
use crate::values::call_terms::options_of;
use crate::values::candidates::GivenOperands;
use crate::values::fit::{is_integer_literal, not_null, whole};
use crate::values::operands::SourceOperands;
use crate::values::operands::constant_text;
use crate::values::requirement_solver::{Asking, Mark, RequiredOption};
use crate::values::requirements::RequirementSource;
use crate::values::written::modifier;
use crate::{TestCandidateScope, codes, error};
use hgl_diagnostics::{Among, Category, Diagnostics, Location};
use hgl_source::FileId;

/// EXPR-9, GEN-2b: use the common type of a written list's entries
/// when no place was given. Preserve the raw values for R3, and let
/// fitting reject entries that cannot take the inferred type.
fn option_input_type(value: &Typed) -> Option<Type> {
    let mut ty = value.ty()?.clone();
    if value.parts.is_empty() || whole(&ty) {
        return Some(ty);
    }
    match &mut ty {
        Type::List { element, .. } => {
            let entries: Vec<_> = value.parts.iter().filter_map(option_input_type).collect();
            let known: Vec<_> = entries.iter().collect();
            let null = value
                .parts
                .iter()
                .any(|part| matches!(part.value, ConstantValue::Null));
            if let Some(common) = crate::values::lifting::sequence_element(&known, null) {
                **element = common;
            }
        }
        Type::Tuple(types) => {
            for (ty, part) in types.iter_mut().zip(&value.parts) {
                if let Some(actual) = option_input_type(part) {
                    *ty = actual;
                }
            }
        }
        _ => {}
    }
    Some(ty)
}

impl RequiredOption {
    /// The argument a call that gives this option has for it. `public` and
    /// the candidates say which of their parameters the name is.
    fn argument(&self, key: Key, value: crate::hir::Expr) -> Given {
        Given {
            node: Some(self.node.clone()),
            constant: self.readings.clone(),
            ..Given::witness(key, value)
        }
    }
}

/// How the candidates of an operator declare an option of one name
/// (GEN-6e), for what a requirement may give it.
pub(super) enum Declared {
    /// As a generic value parameter, of one of these types: it is given a
    /// constant.
    Constant(Vec<Type>),
    /// As a parameter: it is given a type.
    Type,
    /// By none of them.
    Nowhere,
}

/// GEN-16i: the type of an option under the other stated bindings.
type StatedPlace<'a> = dyn Fn(&Signature, usize) -> Option<Type> + 'a;

/// How `operator` and its candidates, of either kind, declare the option
/// `name` (GEN-16h, conditions 2 and 4).
pub(super) fn declared(
    program: &Program,
    scope: Option<TestCandidateScope>,
    operator: OperatorRef,
    name: &str,
    stated: Option<&StatedPlace<'_>>,
) -> Declared {
    let Some(Detail::Callable(public)) = program.modules[operator.module]
        .details
        .get(operator.declaration)
    else {
        return Declared::Nowhere;
    };
    let candidates = candidates(program, scope, operator);
    let key = options_of(public, &candidates).name_key(name, true);
    match &key {
        Key::Generic(_) => {
            let mut types: Vec<Type> = Vec::new();
            for signature in std::iter::once(public).chain(candidates.iter().map(|found| found.2)) {
                if let Some(index) = key.generic_parameter(signature)
                    && let GenericKind::Value(ty) = &signature.generics[index].kind
                {
                    let ty = stated
                        .and_then(|place| place(signature, index))
                        .unwrap_or_else(|| ty.clone());
                    if !types.contains(&ty) {
                        types.push(ty);
                    }
                }
            }
            Declared::Constant(types)
        }
        key if options_of(public, &candidates).accepts_name(key) => Declared::Type,
        _ => Declared::Nowhere,
    }
}

/// Every visible candidate of `operator` (TST-1, UNIT-14). A requirement's options
/// are read from what each declares, whether or not it answers.
fn candidates(
    program: &Program,
    scope: Option<TestCandidateScope>,
    operator: OperatorRef,
) -> Vec<(usize, usize, &Signature)> {
    let mut found = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (index, declaration) in unit.declarations.iter().enumerate() {
            if matches!(declaration.kind.candidate(), Some((_, Some(of))) if of == operator)
                && TestCandidateScope::sees(program, scope, module, declaration)
                && let Some(Detail::Callable(signature)) = unit.details.get(index)
            {
                found.push((module, index, signature));
            }
        }
    }
    found
}

/// Whether `operator`, or a candidate of it, marks a parameter `var` (FN-15).
pub(super) fn takes_place(
    program: &Program,
    scope: Option<TestCandidateScope>,
    operator: OperatorRef,
) -> bool {
    let public = match program.modules[operator.module]
        .details
        .get(operator.declaration)
    {
        Some(Detail::Callable(public)) => Some(public),
        _ => None,
    };
    candidates(program, scope, operator)
        .into_iter()
        .map(|(_, _, signature)| signature)
        .chain(public)
        .any(|signature| signature.parameters.iter().any(|parameter| parameter.var))
}

/// GEN-16g: the modifier that the constraint call `call` states before each
/// of its arguments, with its word, in their order.
pub(super) fn written_marks(
    call: &SourceUse,
) -> impl Iterator<Item = Option<(Mark, TokenSite)>> + '_ {
    call.view()
        .inputs()
        .iter()
        .filter(|input| input.role == InputRole::Positional)
        .map(move |input| {
            let word = modifier(call.body(), input)?;
            let mark = match (word.is_var(), word.is_const()) {
                (true, _) => Mark::Var,
                (_, true) => Mark::Const,
                _ => return None,
            };
            Some((mark, word.clone()))
        })
}

/// The options written in the braces of the constraint call `call`, each
/// with its name.
pub(super) fn written_options(call: &SourceUse) -> Vec<(TokenSite, SourceUse)> {
    call.view()
        .inputs()
        .iter()
        .filter_map(|input| {
            let InputRole::Configuration(label) = &input.role else {
                return None;
            };
            let given = call.view().child_use(input.value)?.retain();
            Some((label.clone(), given))
        })
        .collect()
}

/// What an unknown option of the constraint call `call` may be: one that the
/// operator or a candidate declares.
fn options_near(
    program: &Program,
    scope: Option<TestCandidateScope>,
    operator: OperatorRef,
    call: &SourceUse,
) -> Option<Among> {
    let owner = &program.modules[operator.module];
    let Some(Detail::Callable(public)) = owner.details.get(operator.declaration) else {
        return None;
    };
    let name = &owner.declarations[operator.declaration].name;
    let written = written_options(call).into_iter();
    let written = written.map(|(name, _)| name.text.to_string()).collect();
    let candidates = candidates(program, scope, operator);
    Some(options_of(public, &candidates).near(name, &written, None, true))
}

/// GEN-16h: rejects, where a requirement is written, an option named twice,
/// one that no candidate of the operator declares, and one given a type
/// where it takes a constant or a constant where it takes a type.
pub(super) fn check_options(
    program: &Program,
    (file, generics, scope): (FileId, &[GenericParameter], Option<TestCandidateScope>),
    (operator, call): (OperatorRef, &SourceUse),
    diagnostics: &mut Diagnostics,
) {
    let of = &program.modules[operator.module].declarations[operator.declaration].name;
    let mut named: Vec<String> = Vec::new();
    let near = std::cell::OnceCell::new();
    for (name, given) in written_options(call) {
        let text = name.text.to_string();
        let at = Location::new(file, name.span);
        if named.contains(&text) {
            diagnostics.emit(error(
                Category::Name,
                codes::ARGUMENT_DUPLICATE,
                at,
                format!("`{text}` is given twice"),
                "GEN-16h, EXPR-2",
            ));
            continue;
        }
        let declared = declared(program, scope, operator, &text, None);
        let constant = match declared {
            Declared::Constant(_) => true,
            Declared::Type => false,
            Declared::Nowhere => {
                let near = near.get_or_init(|| options_near(program, scope, operator, call));
                diagnostics.emit(
                    error(
                        Category::Name,
                        codes::ARGUMENT_UNKNOWN,
                        at,
                        format!("no candidate of `{of}` declares an option `{text}`"),
                        "GEN-16h",
                    )
                    .seeking(&text, near.clone()),
                );
                named.push(text);
                continue;
            }
        };
        if supplies_type(program, generics, &given) == constant {
            let (takes, what) = if constant {
                ("a constant", "a type")
            } else {
                ("a type", "a value")
            };
            diagnostics.emit(error(
                Category::Constraint,
                codes::REQUIREMENT_OPERAND,
                Location::new(file, given.span()),
                format!(
                    "a requirement gives the option `{text}` of `{of}` {takes}, and this is {what}"
                ),
                "GEN-16h",
            ));
        } else if let Declared::Constant(types) = declared {
            // GEN-16h, EXPR-5: read in the declaring scope, before any
            // instance tests the requirement. Any declared type can fit.
            let parameter = |at| match &generics.iter().find(|generic| generic.at == at)?.kind {
                GenericKind::Value(ty) => Some(ty.clone()),
                _ => None,
            };
            let context = crate::constant::Scope {
                program,
                file,
                parameter: &parameter,
                arguments: &[],
                type_packs: &[],
                present: &[],
                constants: &crate::constant::Constants::default(),
            };
            let mut fault = None;
            let mut failed = false;
            for ty in &types {
                let read = crate::constant::typed((given.owner, given.used), Some(ty), &context);
                // EXPR-5, ERR-9: an open slot may still select float
                // arithmetic. Report failure only in a settled context.
                if !mentions_any(ty) && read.as_ref().is_ok_and(Typed::evaluation_failed) {
                    failed = true;
                    continue;
                }
                match read.and_then(|read| crate::constant::fit(read, Some(ty), program)) {
                    Ok(_) => {
                        failed = false;
                        fault = None;
                        break;
                    }
                    Err(why) => {
                        fault.get_or_insert((why, ty));
                    }
                }
            }
            // GEN-16h.3: one successful context leaves the choice and
            // any faults in other contexts to candidate admission.
            if failed {
                diagnostics.emit(error(
                    Category::Type,
                    codes::CONSTANT_FAILURE,
                    given.at(),
                    format!("evaluating the option `{text}` fails"),
                    "ERR-9",
                ));
            } else if let Some((why, ty)) = fault {
                // GEN-8: only this context knows why a constant is required.
                if why == Fault::NotConstant {
                    diagnostics.emit(error(
                        Category::Type,
                        codes::GENERIC_ARGUMENT_CONSTANT,
                        given.at(),
                        format!("the option `{text}` requires a compile-time constant"),
                        "GEN-8",
                    ));
                } else if let Some(report) =
                    why.report(given.at(), &format!("the option `{text}`"), ty)
                {
                    diagnostics.emit(report);
                }
            }
        }
        named.push(text);
    }
}

/// Whether what an option is given is a type: one written as a type, and no
/// name of a constant or of a generic value parameter.
fn supplies_type(program: &Program, generics: &[GenericParameter], given: &SourceUse) -> bool {
    if given.index_operand() {
        return program.written_of(given.owner, given.used).is_some();
    }
    let constant = matches!(
        program.binding_of(given.owner, given.used),
        Some(Binding::Declarations { module, declarations })
            if declarations.iter().any(|&named| {
                program.modules[*module].declarations[named].kind == DeclarationKind::Constant
            })
    );
    given.source_type() && !constant && !names_value_parameter(program, generics, given)
}

/// GEN-16b, conditions 1 and 2: whether a requirement of this declaration
/// is tested against temporal candidates too. A graph's is, and so is that
/// of a candidate that is a graph and of an adaptor with a body.
pub(in crate::values) fn asks_as_graph(
    program: &Program,
    (module, declaration): (usize, usize),
) -> bool {
    program.modules[module].phases.get(declaration) == Some(&Some(Phase::Graph))
}

impl Typer<'_> {
    /// GEN-2b, GEN-16i: resolve an option in the types a requirement
    /// states before comparing it with a use. During admission each
    /// candidate instead supplies its own complete bindings.
    fn stated_option_type(
        &self,
        signature: &Signature,
        index: usize,
        (operands, arrow): (&[Type], Option<&Type>),
        siblings: &[(String, Type)],
    ) -> Option<Type> {
        let GenericKind::Value(pattern) = &signature.generics[index].kind else {
            return None;
        };
        if !mentions_any(pattern) {
            return None;
        }
        let mut found = vec![None; signature.generics.len()];
        // GEN-2b: the requested output binds before the inputs.
        let inputs = requirement_inputs(signature, operands, &[]);
        crate::values::requests::from_place(signature, arrow, &inputs, &mut found);
        self.infer_operator_inputs(signature, &mut found, &inputs);
        // GEN-12: earlier declared options bind first, even if the
        // requirement writes them in reverse order.
        for sibling in &signature.generics[..index] {
            if let GenericKind::Value(ty) = &sibling.kind
                && let Some((_, actual)) = siblings.iter().find(|(name, _)| *name == sibling.name)
            {
                crate::values::unification::infer(ty, actual, &signature.generics, &mut found);
            }
        }
        let own: Vec<_> = signature.generics.iter().map(|g| g.at).collect();
        let ty = crate::values::inference::generic_value_place(pattern, &own, &found);
        (whole(&ty) && !mentions_any(&ty)).then_some(ty)
    }

    /// GEN-16c, EXPR-5: a use can widen to a stated type. Read literal
    /// entries in that context while keeping typed values and constants exact.
    pub(super) fn option_fits(
        &mut self,
        supplied: &RequiredOption,
        expected: &RequiredOption,
        given: &[Given],
    ) -> bool {
        if let (Some(actual), Some(stated)) = (&supplied.readings, &expected.readings) {
            // GEN-16i: a dependent slot may have a concrete type only
            // on the stated side, once its other operands are known.
            return stated.fits.iter().any(|(ty, wanted)| {
                if let Some((_, value)) = actual.fits.iter().find(|(place, _)| place == ty) {
                    return value == wanted;
                }
                self.given_constant(&supplied.node, Some(ty))
                    .is_ok_and(|value| value.same(&wanted.value) == Some(true))
            });
        }
        supplied == expected
            || matches!(
                (&supplied.given, &expected.given),
                (Argument::Type(_), Argument::Type(_))
            ) && (self.admits(&expected.ty, &supplied.ty)
                || crate::values::fit::fixed_list_for_parameter(&expected.ty, &supplied.ty)
                || given.iter().any(|argument| {
                    argument.key.name() == Some(supplied.name.as_str())
                        && (argument.by_place || is_integer_literal(&argument.value))
                        && self.fits_argument_place(argument, &expected.ty, true)
                }))
    }

    /// GEN-16h.2–3: read a value option with the declaring parameters
    /// and the arguments of this use. Keep the unplaced reading for R3
    /// and the scope only where a candidate still has to infer its type.
    fn required_option_readings(
        &self,
        node: &SourceUse,
        types: Vec<Type>,
        parameters: &[GenericParameter],
        bound: &[(Location, &Argument)],
    ) -> OptionReadings {
        let program = self.env.program;
        let parameter = |at| {
            let generic = parameters.iter().find(|p| p.at == at)?;
            super::declared_value_type(program, generic, bound).or_else(|| {
                let (_, argument) = bound.iter().find(|(site, _)| *site == at)?;
                let Argument::Constant(value) = argument else {
                    return None;
                };
                crate::constant::given_type(program, &value.value)
            })
        };
        let text = constant_text(node);
        let read =
            |expected: Option<&Type>| self.typed_in_scope(node.view(), expected, &parameter, bound);
        // GEN-16d: a failed unplaced trial has no value to compare.
        let original = read(None)
            .ok()
            .filter(|read| !read.evaluation_failed())
            .and_then(|value| {
                Some((
                    option_input_type(&value)?,
                    Constant {
                        text: text.clone(),
                        value: value.value,
                    },
                ))
            });
        let mut fits = Vec::with_capacity(types.len());
        let mut failed = Vec::new();
        for ty in types {
            let Ok(value) = read(Some(&ty)) else { continue };
            if value.evaluation_failed() && !mentions_any(&ty) {
                failed.push(ty);
                continue;
            }
            if let Ok(value) = crate::constant::fit(value, Some(&ty), program) {
                fits.push((
                    ty,
                    Constant {
                        text: text.clone(),
                        value,
                    },
                ));
            }
        }
        let scope = fits
            .iter()
            .any(|(ty, _)| mentions_any(ty) || !whole(ty))
            .then(|| {
                parameters
                    .iter()
                    .filter_map(|p| {
                        let ty = parameter(p.at)?;
                        let argument = bound
                            .iter()
                            .find(|(site, _)| *site == p.at)
                            .map(|(_, a)| (*a).clone());
                        Some((p.at, ty, argument))
                    })
                    .collect()
            });
        OptionReadings {
            fits,
            failed,
            original,
            scope,
        }
    }

    /// GEN-16g: the modifiers that the requirement `call` of `operator`
    /// states, but for each that the operator states of the parameter
    /// itself: every candidate then has it (GEN-6c), and asking for it asks
    /// nothing.
    fn required_marks(&self, operator: OperatorRef, call: &SourceUse) -> Vec<Option<Mark>> {
        let mut marks = written_marks(call)
            .map(|written| written.map(|(mark, _)| mark))
            .collect::<Vec<_>>();
        if let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        {
            let ordinary = public.parameters.iter().filter(|it| !it.configuration);
            for (mark, parameter) in marks.iter_mut().zip(ordinary) {
                *mark = mark.filter(|mark| !mark.marks(parameter));
            }
        }
        if marks.iter().all(Option::is_none) {
            marks.clear();
        }
        marks
    }

    /// What the constraint call `call` asks of `operator` beside its types,
    /// `temporal` where a graph states it. `written` reads a type and
    /// `bound` gives the declaration's generic arguments. Return `None`
    /// for an unreadable option. Keep evaluation faults for admission
    /// so only a candidate that fits the operands can report one.
    pub(super) fn asking(
        &self,
        (temporal, operator): (bool, OperatorRef),
        call: &SourceUse,
        written: &RequirementType<'_>,
        stated: Option<(&[Type], Option<&Type>)>,
        (parameters, bound): (&[GenericParameter], &[(Location, &Argument)]),
    ) -> Option<Asking> {
        let program = self.env.program;
        let mut options = Vec::new();
        let written_options = written_options(call);
        let mut siblings = Vec::new();
        if stated.is_some() && written_options.len() > 1 {
            for (name, node) in &written_options {
                if let Some((ty, _)) = self
                    .required_option_readings(node, Vec::new(), parameters, bound)
                    .original
                {
                    siblings.push((name.text.to_string(), ty));
                }
            }
        }
        let place = |signature: &Signature, index| {
            self.stated_option_type(signature, index, stated?, &siblings)
        };
        for (name, node) in written_options {
            let mut readings = None;
            let (given, ty) = match declared(
                program,
                self.env.test_candidates,
                operator,
                &name.text,
                Some(&place),
            ) {
                Declared::Constant(types) => {
                    let read = self.required_option_readings(&node, types, parameters, bound);
                    // GEN-15, ERR-9: incompatibility and evaluation failure
                    // are both readable, even without a successful trial.
                    let (ty, constant) = read
                        .fits
                        .first()
                        .or(read.original.as_ref())
                        .cloned()
                        .or_else(|| {
                            Some((
                                read.failed.first()?.clone(),
                                Constant {
                                    text: constant_text(&node),
                                    value: ConstantValue::Unevaluated,
                                },
                            ))
                        })?;
                    readings = Some(std::sync::Arc::new(read));
                    (Argument::Constant(constant), ty)
                }
                Declared::Type => {
                    let ty = written(&node)?;
                    (Argument::Type(ty.clone()), ty)
                }
                Declared::Nowhere => return None,
            };
            options.push(RequiredOption {
                name: name.text.to_string(),
                readings,
                node,
                given,
                ty,
            });
        }
        options.sort_by(|left, right| left.name.cmp(&right.name));
        Some(Asking {
            options,
            temporal,
            callback: false,
            marks: self.required_marks(operator, call),
        })
    }

    /// The arguments that the options of a requirement are at the call it
    /// names (GEN-16h, condition 3).
    pub(super) fn option_arguments(
        &self,
        public: &Signature,
        operator: OperatorRef,
        options: &[RequiredOption],
    ) -> Vec<Given> {
        if options.is_empty() {
            return Vec::new();
        }
        let candidates = candidates(self.env.program, self.env.test_candidates, operator);
        let known = options_of(public, &candidates);
        options
            .iter()
            .map(|option| {
                let value = crate::hir::Expr {
                    kind: crate::hir::ExprKind::Unread,
                    // GEN-2b, GEN-12: infer an open slot from the expression,
                    // independent of the first candidate's declared type.
                    ty: option
                        .readings
                        .as_ref()
                        .and_then(|read| read.original.as_ref())
                        .map_or(&option.ty, |(ty, _)| ty)
                        .clone(),
                    at: option.node.at(),
                    category: match option.given {
                        Argument::Constant(_) => crate::hir::ValueCategory::Value,
                        _ => crate::hir::ValueCategory::Unsettled,
                    },
                    widened: false,
                };
                option.argument(known.name_key(&option.name, true), value)
            })
            .collect()
    }

    /// GEN-16d: a call can also start a repeat. Keep the same contextual
    /// readings as for a requirement, using the call's own bindings.
    fn call_option_readings(
        &self,
        given: &Given,
        types: Vec<Type>,
        text: &str,
    ) -> std::sync::Arc<OptionReadings> {
        let read = |expected: Option<&Type>| {
            let value = self.option_constant(given, expected)?.ok()?;
            Some(Constant {
                text: text.into(),
                value,
            })
        };
        let original = read(None).map(|value| (given.ty().clone(), value));
        let fits = types
            .into_iter()
            .filter_map(|ty| {
                let value = read(Some(&ty))?;
                Some((ty, value))
            })
            .collect();
        std::sync::Arc::new(OptionReadings {
            fits,
            failed: Vec::new(),
            original,
            scope: None,
        })
    }

    /// What a call of the operator `public` with the arguments `given` asks
    /// for beside its operands, as a requirement of the same call would: a
    /// requirement can come back to it (GEN-16d).
    pub(super) fn call_asking<'g>(
        &self,
        (operator, public): (OperatorRef, &Signature),
        given: impl IntoIterator<Item = &'g Given>,
    ) -> Asking {
        let mut options: Vec<RequiredOption> = given
            .into_iter()
            .filter(|given| {
                matches!(given.key, Key::Generic(_) | Key::Configuration(_))
                    || given.key.name().is_some() && given.key.public_parameter(public).is_none()
            })
            .filter_map(|given| {
                let name = given.key.name()?.to_string();
                let node = given.node.clone()?;
                let mut readings = None;
                let (given, ty) = match declared(
                    self.env.program,
                    self.env.test_candidates,
                    operator,
                    &name,
                    None,
                ) {
                    Declared::Constant(types) => {
                        let text = constant_text(&node);
                        let read = given
                            .constant
                            .clone()
                            .unwrap_or_else(|| self.call_option_readings(given, types, &text));
                        let (ty, value) = read.fits.first().cloned().unwrap_or_else(|| {
                            (
                                given.ty().clone(),
                                Constant {
                                    text,
                                    value: ConstantValue::Unknown,
                                },
                            )
                        });
                        readings = Some(read);
                        (Argument::Constant(value), ty)
                    }
                    _ => {
                        // EXPR-5: an integer literal is an `f64` where the
                        // option takes one.
                        let ty = self
                            .literal_option(operator, given)
                            .unwrap_or_else(|| given.ty().clone());
                        (Argument::Type(ty.clone()), ty)
                    }
                };
                Some(RequiredOption {
                    readings,
                    name,
                    node,
                    given,
                    ty,
                })
            })
            .collect();
        options.sort_by(|left, right| left.name.cmp(&right.name));
        Asking {
            options,
            temporal: self.modes.graph() || self.modes.value_code(),
            callback: false,
            marks: Vec::new(),
        }
    }

    /// The `f64` that an integer literal `given` is as an option, where every
    /// candidate declaring it takes an `f64` or `f64?` (EXPR-5, TYPE-14).
    fn literal_option(&self, operator: OperatorRef, given: &Given) -> Option<Type> {
        let float = Type::Scalar(Scalar::F64);
        let name = given.key.name()?;
        let mut declaring = candidates(self.env.program, self.env.test_candidates, operator)
            .into_iter()
            .flat_map(|(_, _, signature)| &signature.parameters)
            .filter(|parameter| parameter.name == name)
            .peekable();
        (is_integer_literal(&given.value)
            && declaring.peek().is_some()
            && declaring.all(|parameter| not_null(Some(&parameter.ty)) == Some(&float)))
        .then_some(float)
    }

    /// EXPR-5, GEN-13: reread a dependent option with its declaring
    /// bindings after the operands have given it a concrete type.
    fn scoped_option(
        &self,
        node: &SourceUse,
        readings: &OptionReadings,
        expected: Option<&Type>,
    ) -> Option<Result<ConstantValue, Fault>> {
        let scope = readings.scope.as_ref()?;
        let parameter = |at| {
            scope
                .iter()
                .find(|(site, ..)| *site == at)
                .map(|(_, ty, _)| ty.clone())
        };
        let bound: Vec<_> = scope
            .iter()
            .filter_map(|(site, _, arg)| Some((*site, arg.as_ref()?)))
            .collect();
        let read = self.typed_in_scope(node.view(), expected, &parameter, &bound);
        Some(read.and_then(|read| {
            let failed = read.evaluation_failed();
            let value = crate::constant::fit(read, expected, self.env.program)?;
            if failed && expected.is_some_and(|ty| whole(ty) && !mentions_any(ty)) {
                return Err(Fault::Failed);
            }
            Ok(value)
        }))
    }

    /// The constant `given` supplies an option of the type `expected`: what
    /// a requirement has read already (GEN-16h), or what the call writes.
    /// `None` where it has no node to read.
    pub(in crate::values) fn option_constant(
        &self,
        given: &Given,
        expected: Option<&Type>,
    ) -> Option<Result<ConstantValue, Fault>> {
        if let Some(readings) = &given.constant {
            if expected.is_some_and(|ty| readings.failed.contains(ty)) {
                return Some(Err(Fault::Failed));
            }
            if let Some((_, constant)) = readings.fits.iter().find(|(ty, _)| Some(ty) == expected) {
                return Some(Ok(constant.value.clone()));
            }
            // GEN-13: fit the original expression once a dependent
            // parameter has a type. A previous slot is not its type.
            if readings.scope.is_some() {
                return self.scoped_option(given.node.as_ref()?, readings, expected);
            }
            if expected.is_none() {
                return Some(Ok(readings.fits.first()?.1.value.clone()));
            }
            return Some(Err(Fault::Mismatch(Some(Box::new(given.ty().clone())))));
        }
        Some(self.given_constant(given.node.as_ref()?, expected))
    }
}

/// GEN-16 names ordinary operand types, and GEN-16h the options. Output
/// inference takes a slot for every declared parameter, so a configuration
/// slot (FN-18) has the type that an option of its name gives it.
pub(in crate::values) fn requirement_inputs<'a>(
    signature: &Signature,
    operands: impl IntoIterator<Item = &'a Type>,
    options: &'a [RequiredOption],
) -> Vec<Option<&'a Type>> {
    let mut operands = operands.into_iter();
    signature
        .parameters
        .iter()
        .map(|parameter| {
            if parameter.configuration {
                let named = options
                    .iter()
                    .find(|option| option.name == parameter.name)?;
                Some(&named.ty)
            } else {
                operands.next()
            }
        })
        .collect()
}

/// The operator's own generic value parameters that `options` give, in the
/// order declared, each other `None`: what a call that writes them says of
/// its output (GEN-8).
pub(super) fn options_of_operator(
    public: &Signature,
    options: &[RequiredOption],
) -> Vec<Option<Argument>> {
    public
        .generics
        .iter()
        .map(|generic| {
            let GenericKind::Value(_) = generic.kind else {
                return None;
            };
            let named = options.iter().find(|option| option.name == generic.name)?;
            Some(named.given.clone())
        })
        .collect()
}
