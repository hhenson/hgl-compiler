//! GEN-16i: a `requires` that does not match its body. The reading of a
//! body records what each requirement states of it, and
//! [`warn_unmatched`] warns of the rest once every body is read.

use crate::values::call_terms::CallKeys;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use std::collections::BTreeSet;

use hgl_diagnostics::{Category, Diagnostics, Location};

use super::{
    OperatorRef, Requirement, Stating, conjoined_terms, excluded, named_operator, required_calls,
};
use crate::body::owner::Slot;
use crate::body::terms::{CollectionMode, Head, Term};
use crate::body::{Use, walk};
use crate::hir;
use crate::program::{Binding, Declaration, Program};
use crate::program_tables::Given;
use crate::types::{Argument, ConstantValue, Scalar, Signature, Type};
use crate::values::fit::{is_integer_literal, not_null, whole};
use crate::values::requirement_solver::RequiredOption;
use crate::values::{SourceUse, Typer};
use crate::{codes, warning};

impl Typer<'_> {
    /// Whether what is read is the body where it is declared, as it is for
    /// every type: no instance of it, and no trial of a listed type.
    fn reads_declared(&self) -> bool {
        self.env.instance().is_empty() && !self.modes.trying_member()
    }

    /// Records which requirements state the use of `operator` at `at`.
    /// Each index is paired with whether it is credited for the use.
    pub(super) fn note_stated(
        &self,
        operator: OperatorRef,
        at: Location,
        indexes: impl IntoIterator<Item = (usize, bool)>,
    ) {
        if !self.reads_declared() {
            return;
        }
        let mut indexes = indexes.into_iter().peekable();
        if indexes.peek().is_none() {
            return;
        }
        let mut recorded = self.env.program.requirement_uses.borrow_mut();
        let recorded = recorded
            .entry(self.env.declaration.typing_owner())
            .or_default();
        for (index, credited) in indexes {
            if credited {
                recorded.state(index);
            } else {
                recorded.skip_options(index);
            }
        }
        // The passes of a loop over fields read one use for several types.
        if self.flow.bound().is_empty() {
            let operator = (operator.module, operator.declaration);
            recorded.judge((operator, at));
        }
    }

    /// Records the use of `operator` with the arguments `given` where the
    /// types known of them leave none of `requirements` that could state it:
    /// a use that is not recorded may still be one that a requirement states.
    pub(super) fn note_apart(
        &self,
        (operator, public): (OperatorRef, &Signature),
        given: &[&Given],
        requirements: &[Requirement],
    ) {
        if !self.reads_declared() || !self.flow.bound().is_empty() {
            return;
        }
        let operands: Vec<(usize, &Given)> = given
            .iter()
            .filter_map(|argument| {
                let parameter = argument.key.public_parameter(public)?;
                (!public.parameters[parameter].configuration).then(|| {
                    let before = &public.parameters[..parameter];
                    let place = before.iter().filter(|slot| !slot.configuration).count();
                    (place, *argument)
                })
            })
            .collect();
        let differs = |requirement: &Requirement| {
            requirement.operands.len() != operands.len()
                || operands.iter().any(|(place, argument)| {
                    let Some(stated) = requirement.operands.get(*place) else {
                        return true;
                    };
                    if is_integer_literal(&argument.value) {
                        // EXPR-5: it is an `i64`, or an `f64` where one is
                        // expected.
                        !matches!(
                            not_null(Some(stated)),
                            Some(Type::Scalar(Scalar::I64 | Scalar::F64))
                        )
                    } else {
                        !argument.by_place
                            && !argument.retried
                            && whole(&argument.value.ty)
                            && argument.value.ty != *stated
                    }
                })
        };
        let Some(at) = first_operand(public, given) else {
            return;
        };
        if requirements
            .iter()
            .filter(|requirement| requirement.operator == operator)
            .all(differs)
        {
            self.env
                .program
                .requirement_uses
                .borrow_mut()
                .entry(self.env.declaration.typing_owner())
                .or_default()
                .judge(((operator.module, operator.declaration), at));
        }
    }

    /// GEN-7b, condition 6: records the requirement that would state this use
    /// of `operator`, which gives `ty`, for each requirement of the body that
    /// answers one of its one candidate, taken with `generics`.
    pub(in crate::values) fn note_asked(
        &mut self,
        (operator, public): (OperatorRef, &Signature),
        given: &[Given],
        ((module, declaration, generics), ty): ((usize, usize, &[Argument]), &Type),
    ) {
        fn stated(answers: &[hir::Answer], found: &mut Vec<usize>) {
            for answer in answers {
                match answer {
                    hir::Answer::Stated(index) => found.push(*index),
                    hir::Answer::Candidate { requirements, .. } => stated(requirements, found),
                    hir::Answer::Unread => {}
                }
            }
        }
        if !self.reads_declared() || self.requirements().is_empty() {
            return;
        }
        let mut indexes = Vec::new();
        stated(&self.answers(module, declaration, generics), &mut indexes);
        let mut operands: Vec<(usize, Type)> = given
            .iter()
            .filter_map(|argument| {
                let parameter = argument.key.public_parameter(public)?;
                let operand = !public.parameters[parameter].configuration;
                operand.then(|| (parameter, argument.value.ty.clone()))
            })
            .collect();
        if indexes.is_empty() || !operands.iter().map(|(_, ty)| ty).chain([ty]).all(whole) {
            return;
        }
        operands.sort_by_key(|(parameter, _)| *parameter);
        let operands: Vec<Type> = operands.into_iter().map(|(_, ty)| ty).collect();
        let options = self.call_asking((operator, public), given).options;
        let program = self.env.program;
        let name = &program.modules[operator.module].declarations[operator.declaration].name;
        let text = requirement_text(name, &options, &operands, Some(ty));
        let mut recorded = program.requirement_uses.borrow_mut();
        let recorded = recorded
            .entry(self.env.declaration.typing_owner())
            .or_default();
        for index in indexes {
            recorded.ask(index, &text);
        }
    }

    /// [`Typer::note_apart`] for a use that no requirement is looked for:
    /// it names none of the declaration's generic parameters.
    pub(in crate::values) fn note_elsewhere(
        &self,
        (operator, public): (OperatorRef, &Signature),
        given: &[Given],
    ) {
        let requirements = self.requirements();
        if !requirements.is_empty() {
            let given: Vec<&Given> = given.iter().collect();
            self.note_apart((operator, public), &given, &requirements);
        }
    }

    /// GEN-16i, condition 2: warns, at `at`, of a use of `operator` that no
    /// requirement states with its options.
    pub(in crate::values) fn warn_incomplete(
        &mut self,
        at: Location,
        operator: OperatorRef,
        found: &Incomplete,
    ) {
        let program = self.env.program;
        let part = &self.env.module.files[self.env.declaration.file];
        if !self.reads_declared()
            || self.acknowledges(codes::REQUIRES_INCOMPLETE)
            || program.body_tree.files[part.header].compiler_supplied
        {
            return;
        }
        let name = &program.modules[operator.module].declarations[operator.declaration].name;
        let write = requirement_text(name, &found.options, &found.operands, found.result.as_ref());
        self.results.diagnostics.defer_warning(
            warning(
                Category::Constraint,
                codes::REQUIRES_INCOMPLETE,
                at,
                format!(
                    "the `requires` of `{}` states this use of `{name}`, and {}",
                    self.env.declaration.name, found.fault
                ),
                "GEN-16i",
            )
            .with_note(format!("write `requires {write}`")),
        );
    }
}

/// GEN-16i, condition 2: a use that requirements state, none of which names
/// the options it gives.
pub(in crate::values) struct Incomplete {
    /// How the first of them differs.
    fault: String,
    /// What the use gives, and what the requirement to write names.
    options: Vec<RequiredOption>,
    /// The types it is supplied with.
    operands: Vec<Type>,
    /// The result it states.
    result: Option<Type>,
}

impl Incomplete {
    /// What `stating` leave out of a use that gives `options`, none of them
    /// naming the same. `None` where a constant or a type the use gives is
    /// not worked out, which is reported itself.
    pub(super) fn of(options: Vec<RequiredOption>, stating: &[Stating]) -> Option<Self> {
        let said = stating.first()?;
        let unread = |option: &RequiredOption| match &option.given {
            Argument::Constant(constant) => matches!(constant.value, ConstantValue::Unknown),
            _ => !whole(&option.ty),
        };
        if options.iter().any(unread) {
            return None;
        }
        let named = &said.asking.options;
        let same_name = |options: &[RequiredOption], name: &str| {
            options.iter().position(|option| option.name == name)
        };
        let left_out = options
            .iter()
            .find(|option| same_name(named, &option.name).is_none());
        let added = named
            .iter()
            .find(|option| same_name(&options, &option.name).is_none());
        let fault = match (left_out, added) {
            (Some(option), _) => format!("leaves out its option `{}`", option.name),
            (None, Some(option)) => format!(
                "names the option `{}`, which this use does not give",
                option.name
            ),
            (None, None) => {
                let other = options.iter().find(|option| !named.contains(option))?;
                let what = match other.given {
                    Argument::Constant(_) => "constant",
                    _ => "type",
                };
                format!("gives its option `{}` another {what}", other.name)
            }
        };
        Some(Incomplete {
            fault,
            operands: said.required.operands.clone(),
            result: said.required.result.clone(),
            options,
        })
    }
}

/// Where the first operand of a call of the operator `public` with the
/// arguments `given` is written: what tells one use of it from another.
/// `None` for a call with none.
pub(super) fn first_operand(public: &Signature, given: &[&Given]) -> Option<Location> {
    let first = given.iter().find(|argument| {
        let parameter = argument.key.public_parameter(public);
        parameter.is_some_and(|index| !public.parameters[index].configuration)
    })?;
    Some(first.value.at)
}

/// A requirement as it is written: `eq_{abs: f64}(T, T) -> bool`.
fn requirement_text(
    name: &str,
    options: &[RequiredOption],
    operands: &[Type],
    result: Option<&Type>,
) -> String {
    let given: Vec<String> = options
        .iter()
        .map(|option| match &option.given {
            Argument::Constant(constant) => format!("{}: {}", option.name, constant.text),
            _ => format!("{}: {}", option.name, option.ty),
        })
        .collect();
    let braces = if given.is_empty() {
        String::new()
    } else {
        format!("{{{}}}", given.join(", "))
    };
    let operands: Vec<String> = operands.iter().map(Type::to_string).collect();
    let arrow = result.map_or(String::new(), |result| format!(" -> {result}"));
    format!("{name}{braces}({}){arrow}", operands.join(", "))
}

/// GEN-16i, conditions 3, 5 and 6: warns of each requirement that states no
/// use of its operator in the body of its declaration, and of each type or
/// value a membership lists that every call rejects. A declaration with no
/// body has neither, and nor has one that an error is reported in, whose
/// uses may not have been read.
pub(crate) fn warn_unmatched(program: &Program, diagnostics: &mut Diagnostics) {
    let mut warnings = Vec::new();
    let mut asked = excluded::Asked::default();
    for (index, module) in program.modules.iter().enumerate() {
        for (position, declaration) in module.declarations.iter().enumerate() {
            let Some(Some(_)) = module.bodies.get(position) else {
                continue;
            };
            let Some(condition) = declaration.written_condition(program) else {
                continue;
            };
            let extent = declaration.extent(program);
            let part = &module.files[declaration.file];
            // The reader of a warning cannot change what the compiler
            // supplies.
            if program.body_tree.files[part.header].compiler_supplied {
                continue;
            }
            let file = part.file;
            if diagnostics.as_slice().iter().any(|report| {
                report.severity == hgl_diagnostics::Severity::Error
                    && report.primary.file == file
                    && extent.start <= report.primary.span.start
                    && report.primary.span.end <= extent.end
            }) {
                continue;
            }
            let owner = program.body_tree.owner(declaration.typing_owner());
            let acknowledged = |code: &str| crate::resolve::suppresses_warning(owner, code);
            if declaration.kind.candidate().is_none() && !acknowledged(codes::REQUIRES_UNUSED) {
                unused(program, declaration, &condition, &mut warnings);
            }
            if !acknowledged(codes::REQUIRES_EXCLUDED) {
                excluded::warn(
                    (program, &mut asked),
                    (index, position),
                    &condition,
                    &mut warnings,
                );
            }
        }
    }
    for warning in warnings {
        diagnostics.defer_warning(warning);
    }
}

/// GEN-16i, condition 3: the requirements of `declaration` that state no
/// use in its body. One is reported only where every use of its operator in
/// the text is known to be none that it states.
fn unused(
    program: &Program,
    declaration: &Declaration,
    condition: &SourceUse,
    warnings: &mut Vec<hgl_diagnostics::Diagnostic>,
) {
    let recorded = program.requirement_uses.borrow();
    let recorded = recorded.get(&declaration.typing_owner());
    let judged = |operator: OperatorRef| {
        recorded.map_or(0, |found| {
            let operator = (operator.module, operator.declaration);
            let uses = found.judged.iter();
            uses.filter(|(of, _)| *of == operator).count()
        })
    };
    let mut report = |call: &SourceUse,
                      operator: OperatorRef,
                      instead: Option<&String>,
                      other_options| {
        let name = &program.modules[operator.module].declarations[operator.declaration].name;
        let mut found = warning(
            Category::Constraint,
            codes::REQUIRES_UNUSED,
            call.at(),
            format!(
                "the body of `{}` has no use of `{name}` that this requirement states",
                declaration.name
            ),
            "GEN-16i",
        );
        found = match instead {
            Some(write) => found.with_note(format!(
                "a candidate of an operator that the body calls asks for it: write \
                 `requires {write}` in its place, which states that call"
            )),
            None if other_options => found.with_note(
                "another requirement covers this use with the options it supplies: leave this one out",
            ),
            None => found.with_note(
                "a function that the body calls states what it uses itself: leave this out, or \
                 write `@suppress_warning(\"requires.unused\")` before a declaration that only \
                 tests a type",
            ),
        };
        warnings.push(found);
    };
    let mut calls = Vec::new();
    required_calls(condition, &mut calls);
    for (index, call) in calls.iter().enumerate() {
        let Some(operator) = named_operator(program, call) else {
            continue;
        };
        if recorded.is_some_and(|found| found.stated.contains(&index))
            || written_uses(program, declaration, operator) > judged(operator)
        {
            continue;
        }
        let instead = recorded.and_then(|found| found.asked.get(&index));
        let other_options = recorded.is_some_and(|found| found.other_options.contains(&index));
        report(call, operator, instead, other_options);
    }
    // One in an `each` states a use for each type: it is reported only
    // where the text has no use of its operator at all.
    let mut universal = Vec::new();
    conjoined_terms(
        condition,
        &|node| node.quantifier() == Some(CollectionMode::All),
        &mut universal,
    );
    for quantified in universal {
        let Some(each) = quantified.iteration_body() else {
            continue;
        };
        let mut calls = Vec::new();
        required_calls(&each, &mut calls);
        for call in &calls {
            if let Some(operator) = named_operator(program, call)
                && written_uses(program, declaration, operator) == 0
            {
                report(call, operator, None, false);
            }
        }
    }
}

/// How many uses of `operator` the text of `declaration` has beside its
/// `requires`: by a symbol, a call or a name given as a function, those of
/// its anonymous functions included.
fn written_uses(program: &Program, declaration: &Declaration, operator: OperatorRef) -> usize {
    let owner = declaration.typing_owner();
    let body = program.body_tree.owner(owner);
    let named = &program.modules[operator.module].declarations[operator.declaration].name;
    let core = program.core() == Some(operator.module);
    let roots = body
        .roots
        .iter()
        .filter(|(slot, _)| *slot != Slot::Requires)
        .map(|(_, root)| *root);
    let mut found = BTreeSet::new();
    for reached in walk::reached(body, roots) {
        let uses = match body.term(reached.term) {
            Term::Apply {
                head: Head::Identity(name),
                ..
            } => core && name.identity() == named,
            Term::Ref(_) => {
                let used = Use {
                    term: reached.term,
                    at: body.term_site(reached.term),
                };
                matches!(
                    program.binding_of(owner, used),
                    Some(Binding::Declarations { module, declarations })
                        if *module == operator.module
                            && declarations.contains(&operator.declaration)
                )
            }
            _ => false,
        };
        if uses {
            found.insert(reached.term);
        }
    }
    found.len()
}
