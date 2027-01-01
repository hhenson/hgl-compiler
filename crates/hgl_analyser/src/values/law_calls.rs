//! GEN-7 and GEN-18: read the laws guaranteed of a declaration's own
//! formal function parameters, or the metadata of a concrete callback.

use super::call_terms::Place;
use super::call_terms::{CallbackLawInput, CallbackLawValue};
use super::dependent_packs::PackTypes;
use super::fit::whole;
use super::inference::mentions;
use super::operands::generic_default;
use super::{Candidate, Typer};
use crate::body::Site;
use crate::body::terms::{Operand, Predicate};
use crate::declared::names_parameter;
use crate::hir::{Callee, Expr, ExprKind, TypePackArgument};
use crate::laws::Law;
use crate::program_tables::Given;
use crate::types::{Argument, Constant, ConstantValue, FunctionType, Signature, Type};
use crate::values::SourceUse;
use crate::values::call_terms::CallKeys;
use crate::values::candidates::GivenOperands;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use hgl_diagnostics::Diagnostic;

/// The declaration whose formal callback laws are visible at a call.
pub(super) struct LexicalLaws<'a> {
    /// The module that resolves the written law predicates.
    pub(super) module: &'a crate::Module,
    /// The declaration that states the lexical laws.
    pub(super) declaration: &'a crate::program::Declaration,
    /// The formal slots the lexical laws refer to.
    pub(super) signature: &'a Signature,
}

impl LexicalLaws<'_> {
    fn stated(&self, program: &crate::Program, slot: usize, law: Law) -> Option<bool> {
        let owner = self.declaration.typing_owner();
        crate::laws::stated(
            self.module,
            (owner, program.body_tree.owner(owner)),
            self.signature,
            slot,
            law,
        )
    }
}

/// GEN-18: read the laws asked by a function's requires at its written call.
pub(super) fn function_laws(
    program: &crate::Program,
    (module, declaration): (usize, usize),
    arguments: &[crate::hir::Argument],
    read: impl Fn(Law, &Expr) -> Option<bool>,
) -> Vec<(Site, Option<bool>)> {
    let unit = &program.modules[module];
    let Some(condition) = unit.declarations[declaration].requirement(program) else {
        return Vec::new();
    };
    let crate::types::Detail::Callable(signature) = &unit.details[declaration] else {
        return Vec::new();
    };
    verdicts(&condition, &|node| {
        let (slot, law) = law_query(unit, signature, node)?;
        Some(
            arguments
                .iter()
                .find(|argument| argument.parameter == Some(slot))
                .and_then(|argument| read(law, &argument.value)),
        )
    })
}

/// GEN-18b: what is known of a law of the function that a call gives, and
/// whether it is a law of the body's own parameter that the body does not state.
type LexicalAnswer = (Option<bool>, bool);

/// Resolve a law predicate and its formal slot for any caller context.
fn law_query(
    unit: &crate::Module,
    signature: &Signature,
    node: &SourceUse,
) -> Option<(usize, Law)> {
    let (law, name) = crate::laws::query(unit, (node.owner, node.body()), node.used)?;
    Some((crate::laws::parameter(signature, &name)?, law))
}

/// GEN-18b: opposite adverse answers to the same unstated law must
/// be tried together. Each trial gives every site of that law one value.
pub(super) fn mixed_laws(
    program: &crate::Program,
    (module, declaration): (usize, usize),
    laws: &[(Site, Option<bool>)],
) -> Vec<Vec<Site>> {
    if !laws.iter().any(|(_, answer)| *answer == Some(true))
        || !laws.iter().any(|(_, answer)| *answer == Some(false))
    {
        return Vec::new();
    }
    paired_sites(program, (module, declaration), |site, _, _| {
        laws.iter().find(|(at, _)| *at == site)?.1
    })
}

/// GEN-18b: group sites of one formal and law when their answers differ.
/// The caller supplies favourable answers for unbound functions or adverse
/// answers for unstated laws, and skips sites with no answer.
pub(super) fn paired_sites(
    program: &crate::Program,
    (module, declaration): (usize, usize),
    mut answer: impl FnMut(Site, usize, bool) -> Option<bool>,
) -> Vec<Vec<Site>> {
    let unit = &program.modules[module];
    let Some(crate::types::Detail::Callable(signature)) = unit.details.get(declaration) else {
        return Vec::new();
    };
    let Some(condition) = unit.declarations[declaration].requirement(program) else {
        return Vec::new();
    };
    let mut queries = Vec::new();
    let mut groups: Vec<Vec<(Site, bool)>> = Vec::new();
    for (node, positive) in wanted(&condition) {
        let Some(query) = law_query(unit, signature, &node) else {
            continue;
        };
        let site = node.site();
        let Some(value) = answer(site, query.0, positive) else {
            continue;
        };
        if let Some(index) = queries.iter().position(|known| *known == query) {
            groups[index].push((site, value));
        } else {
            queries.push(query);
            groups.push(vec![(site, value)]);
        }
    }
    opposite_sites(groups)
}

/// GEN-3: keep groups whose sites cannot all take their preferred answers.
pub(super) fn opposite_sites(groups: Vec<Vec<(Site, bool)>>) -> Vec<Vec<Site>> {
    groups
        .into_iter()
        .filter(|sites| sites.iter().any(|(_, answer)| *answer != sites[0].1))
        .map(|sites| sites.into_iter().map(|(site, _)| site).collect())
        .collect()
}

/// A formal takes only the laws of its lexical declaration. Read a concrete
/// function's law from its metadata.
pub(super) fn callback_law(
    program: &crate::Program,
    caller: Option<&LexicalLaws<'_>>,
    law: Law,
    expression: &Expr,
) -> Option<bool> {
    if let ExprKind::StaticCallable(callback) = &expression.kind
        && let Callee::Parameter { parameter, .. } = callback.as_ref()
    {
        return caller?.stated(program, *parameter, law);
    }
    crate::laws::value(program, law, expression)
}

impl CallbackLawInput {
    /// Answer a law of this receiver's static argument, if the slot matches.
    pub(super) fn answer(
        &self,
        typer: &Typer<'_>,
        receiver: (usize, usize),
        slot: usize,
        law: Law,
    ) -> Option<Option<bool>> {
        (self.receiver == receiver && self.slot == slot).then(|| match &self.value {
            CallbackLawValue::Static(value) => typer.law_value(law, value),
            CallbackLawValue::Anonymous => Some(false),
            CallbackLawValue::Named(_) => None,
        })
    }
}

impl Typer<'_> {
    /// GEN-18: preserve static siblings named by laws or by law-derived defaults.
    pub(super) fn callback_law_inputs<'e>(
        &self,
        (module, declaration, signature): Candidate<'_>,
        defaulted: &[usize],
        callback_slot: usize,
        arguments: impl IntoIterator<Item = (usize, &'e SourceUse, Option<&'e Expr>)>,
    ) -> Vec<CallbackLawInput> {
        let unit = &self.env.program.modules[module];
        let declared = &unit.declarations[declaration];
        let mut needed: Vec<_> = declared
            .requirement(self.env.program)
            .into_iter()
            .flat_map(|clause| clause.operations().collect::<Vec<_>>())
            .filter(|node| node.constraint_call())
            .filter_map(|node| {
                let (_, name) = crate::laws::query(unit, (node.owner, node.body()), node.used)?;
                crate::laws::parameter(signature, &name)
            })
            .collect();
        needed.extend(defaulted.iter().filter_map(|&index| {
            let node = generic_default(self.env.program, declared, &signature.generics[index])?;
            crate::laws::default_parameter(signature, node.body(), node.used)
        }));
        if needed.is_empty() {
            return Vec::new();
        }
        let mut known = Vec::new();
        for (slot, node, ready) in arguments {
            if slot == callback_slot || !needed.contains(&slot) {
                continue;
            }
            let node = node.ungrouped();
            let value = if let Some(value) =
                ready.filter(|value| matches!(value.kind, ExprKind::StaticCallable(_)))
            {
                CallbackLawValue::Static(Box::new(value.clone()))
            } else if node.lambda() {
                // GEN-18: anonymous callbacks declare no laws even before
                // the argument reader has checked the body against its slot.
                CallbackLawValue::Anonymous
            } else if node.is_name() || node.reference() {
                CallbackLawValue::Named(node)
            } else {
                continue;
            };
            known.push(CallbackLawInput {
                receiver: (module, declaration),
                slot,
                value,
            });
        }
        known
    }

    /// Resolve named siblings after the reflected trial has bound the receiver's types.
    pub(super) fn read_law_siblings(
        &mut self,
        (receiver, signature): ((usize, usize), &Signature),
        found: &mut [Option<Argument>],
        packs: &[TypePackArgument],
        inputs: &[CallbackLawInput],
    ) -> Result<Vec<(usize, Expr)>, ()> {
        let mut named = inputs
            .iter()
            .filter(|input| input.receiver == receiver)
            .filter_map(|input| match &input.value {
                CallbackLawValue::Named(node) => Some((input.slot, node)),
                _ => None,
            })
            .peekable();
        if named.peek().is_none() {
            return Ok(Vec::new());
        }
        let unit = &self.env.program.modules[receiver.0];
        let declaration = &unit.declarations[receiver.1];
        let generics = &signature.generics;
        super::quantifiers::bind(self.env.program, declaration, generics, packs, found);
        let unbound: Vec<_> = generics
            .iter()
            .zip(found.iter())
            .filter_map(|(generic, value)| value.is_none().then_some(generic.at))
            .collect();
        let bindings: Vec<_> = generics
            .iter()
            .zip(found.iter())
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        let packs = PackTypes::new(generics, packs);
        let mut resolved = Vec::new();
        for (slot, node) in named {
            let Ok(Type::Function(template)) =
                packs.project(&signature.parameters[slot].ty, &bindings)
            else {
                continue;
            };
            if template.named_pack.is_some()
                || !template
                    .ordinary_parameters()
                    .all(|input| whole(input.ty()) && !mentions(input.ty(), &unbound))
                || !self.may_reread()
            {
                continue;
            }
            // An outer generic can still name an ordinary function or
            // a formal argument with a stated law. A failed symbolic
            // reading leaves the final instance check to the caller.
            let complete = template
                .ordinary_parameters()
                .map(|input| input.ty())
                .chain(template.result.iter())
                .all(|ty| whole(ty) && !names_parameter(ty));
            let mark = self.mark();
            let value = self.function_argument(node, &template);
            if !self.take_back(mark, false) {
                if complete {
                    return Err(());
                }
                continue;
            }
            if matches!(value.kind, ExprKind::StaticCallable(_)) {
                resolved.push((slot, value));
            }
        }
        Ok(resolved)
    }

    /// GEN-18: evaluate defaults the call actually takes from its static arguments.
    pub(super) fn apply_law_defaults(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        defaulted: &[usize],
        found: &mut [Option<Argument>],
        argument: &dyn Fn(&Typer<'_>, usize, Law) -> Option<bool>,
    ) {
        let declaration = &self.env.program.modules[callee.0].declarations[callee.1];
        for &index in defaulted {
            let Some(default) =
                generic_default(self.env.program, declaration, &signature.generics[index])
            else {
                continue;
            };
            if let Some(value) = self.law_default(callee, signature, &default, argument) {
                found[index] = Some(Argument::Constant(value));
            }
        }
    }

    /// GEN-18a: read one predicate default as a constant. A law without
    /// evidence is unknown, distinct from a non-law default.
    fn law_default(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        default: &SourceUse,
        argument: &dyn Fn(&Typer<'_>, usize, Law) -> Option<bool>,
    ) -> Option<Constant> {
        let answer = self.law_answer(callee, signature, default, argument)?;
        Some(Constant {
            text: super::operands::constant_text(default),
            value: answer.map_or(ConstantValue::Unknown, ConstantValue::Bool),
        })
    }

    /// GEN-18b.5: public and candidate defaults consult the same lexical
    /// evidence, with their own mapping from formal slots to arguments.
    pub(super) fn operator_law_default<'g>(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        default: &SourceUse,
        argument: impl Fn(usize) -> Option<&'g Given>,
        unstated: &std::cell::Cell<bool>,
    ) -> Option<Constant> {
        self.law_default(callee, signature, default, &|typer, slot, law| {
            let input = argument(slot)?;
            let answer = typer.argument_law(law, input);
            if answer.is_none() && input.function_parameter().is_some() {
                unstated.set(true);
            }
            answer
        })
    }

    /// GEN-18: find the formal function a query names and read the
    /// supplied function's law. Outer `None` means an ordinary call;
    /// `Some(None)` is a law whose value is not known under GEN-7.
    pub(super) fn law_answer(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        node: &SourceUse,
        argument: &dyn Fn(&Typer<'_>, usize, Law) -> Option<bool>,
    ) -> Option<Option<bool>> {
        let module = &self.env.program.modules[callee.0];
        let (parameter, law) = law_query(module, signature, node)?;
        Some(argument(self, parameter, law))
    }

    /// A formal function's law is known only under this declaration's
    /// stated requirements; a concrete callback reads its metadata.
    pub(super) fn law_value(&self, law: Law, expression: &Expr) -> Option<bool> {
        callback_law(
            self.env.program,
            Some(&self.lexical_laws()),
            law,
            expression,
        )
        .or_else(|| {
            let (Type::Function(template), ExprKind::StaticCallable(callback)) =
                (&expression.ty, &expression.kind)
            else {
                return None;
            };
            if !matches!(
                callback.as_ref(),
                Callee::Candidate { .. } | Callee::Required { .. }
            ) {
                return None;
            }
            let concrete = self.callback_with_singleton_types(template)?;
            crate::laws::holds(self.env.program, law, callback, &concrete)
        })
    }

    /// GEN-7c: substitute the types fixed by the body's requirements into
    /// a callback signature, while its declared pack keeps the original types.
    pub(super) fn callback_with_singleton_types(
        &self,
        template: &FunctionType,
    ) -> Option<Box<FunctionType>> {
        let bindings =
            self.singleton_callback_bindings(|at| template.types().any(|ty| mentions(ty, &[at])));
        if bindings.is_empty() {
            return None;
        }
        let map: Vec<_> = bindings.iter().map(|(at, ty)| (*at, ty)).collect();
        let Type::Function(projected) =
            crate::declared::substitute_within(&Type::Function(Box::new(template.clone())), &map)
        else {
            return None;
        };
        Some(projected)
    }

    /// GEN-7c: the caller's type parameters fixed to a single type and
    /// used by this callback's signature or written arguments.
    pub(super) fn singleton_callback_bindings(
        &self,
        used: impl Fn(hgl_diagnostics::Location) -> bool,
    ) -> Vec<(hgl_diagnostics::Location, Argument)> {
        self.env
            .signature
            .generics
            .iter()
            .filter(|parameter| used(parameter.at))
            .filter_map(|parameter| {
                let ty = Type::Parameter {
                    name: parameter.name.clone(),
                    at: parameter.at,
                };
                self.singleton_type_bound(&ty)
                    .map(|bound| (parameter.at, Argument::Type(bound)))
            })
            .collect()
    }

    /// GEN-18b: the law of an operator call's argument. One that gives on a
    /// function parameter of the body has what the body states of it, in an
    /// instance too, whatever function the instance is given.
    pub(super) fn argument_law(&self, law: Law, given: &Given) -> Option<bool> {
        match given.function_parameter() {
            Some(parameter) => self.stated_law(law, parameter),
            None => self.law_value(law, &given.value),
        }
    }

    /// GEN-18: what each law `condition`, the `requires` of `candidate`, asks
    /// says of the function this call gives, by the site of its predicate.
    ///
    /// A law of the body's own parameter that the body does not state neither
    /// holds nor fails there (GEN-18b, condition 1), in no instance either.
    /// It has at each site the answer that keeps the condition from holding:
    /// a condition that turns on it admits no call, and one that another term
    /// settles, or may yet settle, is left to that term.
    pub(super) fn candidate_laws(
        &self,
        candidate: (usize, usize),
        signature: &Signature,
        condition: &SourceUse,
        given: &[Given],
        bound: &[Place],
    ) -> Vec<(Site, Option<bool>)> {
        self.operator_laws(candidate, signature, condition, &|slot| {
            given_for(given, bound, slot)
        })
    }

    /// GEN-18b: public and candidate predicates see the same lexical function.
    pub(super) fn operator_laws<'g>(
        &self,
        candidate: (usize, usize),
        signature: &Signature,
        condition: &SourceUse,
        argument: &dyn Fn(usize) -> Option<&'g Given>,
    ) -> Vec<(Site, Option<bool>)> {
        self.adverse_laws(candidate, signature, condition, &|typer, parameter, law| {
            let Some(given) = argument(parameter) else {
                return (None, false);
            };
            let answer = typer.argument_law(law, given);
            let missing = answer.is_none() && given.function_parameter().is_some();
            (answer, missing)
        })
    }

    /// [`Self::operator_laws`] by what `argument` says of a law of the function
    /// given for a parameter.
    pub(super) fn adverse_laws(
        &self,
        candidate: (usize, usize),
        signature: &Signature,
        condition: &SourceUse,
        argument: &dyn Fn(&Typer<'_>, usize, Law) -> LexicalAnswer,
    ) -> Vec<(Site, Option<bool>)> {
        let unstated = std::cell::RefCell::new(Vec::new());
        let mut laws = verdicts(condition, &|node| {
            self.law_answer(candidate, signature, node, &|typer, parameter, law| {
                let (answer, missing) = argument(typer, parameter, law);
                if missing {
                    unstated.borrow_mut().push(node.site());
                }
                answer
            })
        });
        let unstated = unstated.into_inner();
        if unstated.is_empty() {
            return laws;
        }
        for (node, holds) in wanted(condition) {
            if unstated.contains(&node.site()) {
                for (_, answer) in laws.iter_mut().filter(|(site, _)| *site == node.site()) {
                    *answer = Some(!holds);
                }
            }
        }
        laws
    }

    /// GEN-18b, condition 5: whether this call leaves the generic parameter
    /// `index` of `callee` to a default that asks a law of the body's own
    /// function parameter, which the body does not state.
    pub(super) fn default_unstated<'e>(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        index: usize,
        argument: &dyn Fn(usize) -> Option<&'e Expr>,
    ) -> bool {
        let formal = |slot: usize| {
            argument(slot).is_some_and(|value| {
                matches!(&value.kind, ExprKind::StaticCallable(callback)
                    if matches!(callback.as_ref(), Callee::Parameter { .. }))
            })
        };
        self.law_default_unstated(callee, signature, index, &formal, &|typer, slot, law| {
            argument(slot).and_then(|value| typer.law_value(law, value))
        })
    }

    /// [`Self::default_unstated`] by whether the argument for a parameter is one
    /// of the body's own function parameters, and by what is known of its laws.
    pub(super) fn law_default_unstated(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        index: usize,
        formal: &dyn Fn(usize) -> bool,
        answer: &dyn Fn(&Typer<'_>, usize, Law) -> Option<bool>,
    ) -> bool {
        let declaration = &self.env.program.modules[callee.0].declarations[callee.1];
        let Some(default) =
            generic_default(self.env.program, declaration, &signature.generics[index])
        else {
            return false;
        };
        crate::laws::default_parameter(signature, default.body(), default.used).is_some_and(formal)
            && self.law_answer(callee, signature, &default, answer) == Some(None)
    }

    /// The note of [`unstated_note`] for an operator call that gives `given`,
    /// where the operator, of the public signature `public`, declares such a
    /// parameter and the call does not give it.
    fn operator_law_note(
        &self,
        (module, declaration): (usize, usize),
        public: &Signature,
        given: &[Given],
    ) -> Option<String> {
        let program = self.env.program;
        let unit = &program.modules[module];
        public
            .generics
            .iter()
            .enumerate()
            .find_map(|(index, generic)| {
                if given
                    .iter()
                    .any(|given| given.key.generic_parameter(public) == Some(index))
                {
                    return None;
                }
                let default = generic_default(program, &unit.declarations[declaration], generic)?;
                let answer = self.law_answer(
                    (module, declaration),
                    public,
                    &default,
                    &|typer, parameter, law| {
                        given
                            .iter()
                            .find(|given| given.key.public_parameter(public) == Some(parameter))
                            .filter(|given| given.function_parameter().is_some())
                            // Only what the body leaves unstated is of interest.
                            .map_or(Some(true), |given| typer.argument_law(law, given))
                    },
                )?;
                answer
                    .is_none()
                    .then(|| unstated_note(&generic.name, &default))
            })
    }

    /// `report`, that no candidate takes the operator call that gives `given`,
    /// with the note of [`Self::operator_law_note`] where there is one.
    pub(super) fn with_law_note(
        &self,
        report: Diagnostic,
        operator: (usize, usize),
        public: &Signature,
        given: &[Given],
    ) -> Diagnostic {
        match self.operator_law_note(operator, public, given) {
            Some(note) => report.with_note(note),
            None => report,
        }
    }

    /// What this declaration's `requires` states of its function `parameter`.
    pub(super) fn stated_law(&self, law: Law, parameter: usize) -> Option<bool> {
        self.lexical_laws().stated(self.env.program, parameter, law)
    }

    /// GEN-18: the formal callback laws visible in this reading.
    pub(super) fn lexical_laws(&self) -> LexicalLaws<'_> {
        LexicalLaws {
            module: self.env.module,
            declaration: self.env.declaration,
            signature: self.env.signature,
        }
    }
}

/// GEN-18b, condition 5: why a call that leaves the generic parameter `name`
/// to the law `default` asks rejects, and the ways out.
pub(super) fn unstated_note(name: &str, default: &SourceUse) -> String {
    let default = default.text();
    format!(
        "`{name}` is left to its default, `{default}`, and this declaration states nothing of \
         that law of the function it is given: state the law or its absence in its `requires`, \
         give `{name}` in the call, or take it as a parameter of its own and give it on \
         (GEN-18b)"
    )
}

/// The argument a call gives the parameter `slot` of a candidate, whose
/// places `bound` has for each of `given`.
pub(super) fn given_for<'g>(given: &'g [Given], bound: &[Place], slot: usize) -> Option<&'g Given> {
    let position = bound
        .iter()
        .position(|place| place.parameter() == Some(slot))?;
    given.get(position)
}

/// Collect this call's answers to the built-in law requirements: for
/// each constraint call `condition` writes, by its site, what
/// `query` answers. The query returns no entry for an ordinary
/// named-operator requirement.
pub(super) fn verdicts(
    condition: &SourceUse,
    query: &dyn Fn(&SourceUse) -> Option<Option<bool>>,
) -> Vec<(crate::body::Site, Option<bool>)> {
    condition
        .operations()
        .filter(|node| node.constraint_call())
        .filter_map(|node| Some((node.site(), query(&node)?)))
        .collect()
}

/// GEN-3: each constraint call `condition` writes, and the answer to it that
/// lets the condition hold: that it does not hold, for one under a `!`.
pub(super) fn wanted(condition: &SourceUse) -> Vec<(SourceUse, bool)> {
    wanted_leaves(condition, &|node| node.predicate() == Some(Predicate::Call))
}

/// GEN-3: follow Boolean connectives to the selected predicates. A
/// quantifier can itself be selected when its domain awaits reflection.
pub(super) fn wanted_leaves(
    condition: &SourceUse,
    select: &dyn Fn(&SourceUse) -> bool,
) -> Vec<(SourceUse, bool)> {
    let mut found = Vec::new();
    let mut left = vec![(condition.condition_term(), true)];
    while let Some((node, wanted)) = left.pop() {
        match node.predicate() {
            Some(Predicate::Not) => left.extend(
                node.operand(Operand::Sole)
                    .map(|negated| (negated.condition_term(), !wanted)),
            ),
            Some(Predicate::And | Predicate::Or) => left.extend(
                [Operand::Right, Operand::Left]
                    .into_iter()
                    .filter_map(|side| node.operand(side))
                    .map(|side| (side.condition_term(), wanted)),
            ),
            _ if select(&node) => found.push((node, wanted)),
            None if node.quantifier().is_some() => left.extend(
                node.iteration_body()
                    .map(|body| (body.condition_term(), wanted)),
            ),
            _ => {}
        }
    }
    found
}
