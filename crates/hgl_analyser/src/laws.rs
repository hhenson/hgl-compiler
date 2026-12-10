//! Compile-time queries of an operator's declared laws (GEN-9, GEN-18).
//!
//! A property is a contract of the public operator and concrete domain,
//! independent of the candidate selected to implement its call. Nothing here
//! proves a law or authorizes an optimizer to regroup arithmetic.
//!
//! It reads the body tree (`crate::body`, slice 3 of #1254): a law query
//! is a core term of a declaration's owner, a `requires` clause and a
//! generic default are roots, and an operator's property clauses are its
//! descriptor's. A reader of the parser's tree hands a query over by
//! the use its node lowered to (`crate::syntax`, "Mixed readers").

use std::collections::HashSet;

use hgl_diagnostics::{Category, Diagnostics, Location};

use crate::body::terms::{Head, NameKey, Operand, Policy, Predicate, Primitive, Role};
use crate::body::walk::{own, written};
use crate::body::{
    BodyStore, OwnerBody, OwnerId, Slot, Term, TermId, TermKey, TokenSite, Use, WrittenForm,
};
use crate::declared::{names_parameter, same_type};
use crate::hir::Callee;
use crate::program::{Declaration, Module, Program};
use crate::types::{ConstantValue, FunctionType, Signature, Type};
use crate::{codes, error};

/// The two law predicates defined by GEN-18.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Law {
    /// The operator permits regrouping under its declared contract.
    Associative,
    /// The operator declares that its operand order may be exchanged.
    Commutative,
}

impl Law {
    fn name(self) -> &'static str {
        match self {
            Self::Associative => "associative",
            Self::Commutative => "commutative",
        }
    }
}

/// The written form of the node term `term` of `body` was made at.
fn term_form(body: &OwnerBody, term: TermId) -> WrittenForm {
    body.origin(body.term_site(term)).form
}

/// True for a path written with a qualifier: `pc::name`.
fn is_qualified(path: &[TokenSite]) -> bool {
    path.iter().any(TokenSite::is_qualifier)
}

/// The first identifier of a path.
fn first_identifier(path: &[TokenSite]) -> Option<&TokenSite> {
    path.iter().find(|token| token.is_identifier())
}

/// A GEN-18 predicate of one bare function parameter, `associative(f)`
/// or `commutative(f)`, in a requirement or generic default: the law and
/// the parameter's name. It is written as a constraint call or as a plain
/// call with one positional argument. Other call forms retain ordinary name
/// resolution. Grouping is transparent (GEN-15): `(e)` is a use of
/// `e`'s term. A node the parser recovered is read as its own node.
pub(crate) fn predicate(body: &OwnerBody, at: Use) -> Option<(Law, String)> {
    predicate_term(body, own(body, at).term)
}

/// [`predicate`] of the term `term` itself: a `Recovered` gap is none.
pub(crate) fn predicate_term(body: &OwnerBody, term: TermId) -> Option<(Law, String)> {
    let origin = body.origin(body.term_site(term));
    let (path, operands): (&[TokenSite], Vec<Use>) = match body.term(term) {
        Term::Apply {
            head: Head::Primitive(Primitive::Predicate(Predicate::Call)),
            inputs,
        } if origin.form == WrittenForm::ConstraintCall => {
            if inputs
                .iter()
                .any(|input| input.role == Role::Operand(Operand::Result))
            {
                return None;
            }
            let callee = inputs
                .iter()
                .find(|input| input.role == Role::Operand(Operand::Callee))?;
            let Term::Ref(NameKey::Lexical(path)) = body.term(callee.value.term) else {
                return None;
            };
            let operands = inputs
                .iter()
                .filter(|input| input.role == Role::Positional)
                .map(|input| input.value)
                .collect();
            (path, operands)
        }
        Term::Apply {
            head: Head::Callable(callee),
            inputs,
        } if origin.form == WrittenForm::Call => {
            // GEN-18 requires a plain call, even when EXPR-10 left empty
            // configuration braces without any input edges.
            if origin.has_configuration || body.origin(callee.at).form != WrittenForm::Name {
                return None;
            }
            let Term::Ref(NameKey::Lexical(path)) = body.term(callee.term) else {
                return None;
            };
            let operands = inputs
                .iter()
                .map(|input| {
                    // GEN-18 takes an ordinary positional argument.
                    (input.role == Role::Positional
                        && body.origin(input.at).form == WrittenForm::Arg)
                        .then_some(input.value)
                })
                .collect::<Option<Vec<_>>>()?;
            (path, operands)
        }
        _ => return None,
    };
    if is_qualified(path) {
        return None;
    }
    let law = match &*first_identifier(path)?.text {
        "associative" => Law::Associative,
        "commutative" => Law::Commutative,
        _ => return None,
    };
    let [operand] = operands.as_slice() else {
        return None;
    };
    if !matches!(
        body.origin(operand.at).form,
        WrittenForm::Name | WrittenForm::NamedType
    ) {
        return None;
    }
    let Term::Ref(NameKey::Lexical(path)) = body.term(operand.term) else {
        return None;
    };
    if is_qualified(path) {
        return None;
    }
    Some((law, first_identifier(path)?.text.to_string()))
}

/// A GEN-18 requirement only where ordinary name resolution binds no
/// operator to its callee (UNIT-10, GEN-16): a constraint call of
/// `owner` whose callee `module` has no binding for.
pub(crate) fn requirement(
    module: &Module,
    (owner, body): (OwnerId, &OwnerBody),
    at: Use,
) -> Option<(Law, String)> {
    let call = own(body, at);
    if term_form(body, call.term) != WrittenForm::ConstraintCall {
        return None;
    }
    let Term::Apply { inputs, .. } = body.term(call.term) else {
        return None;
    };
    let callee = inputs
        .iter()
        .find(|input| input.role == Role::Operand(Operand::Callee))?;
    if module
        .bindings
        .contains_key(&TermKey::new(owner, callee.value.term))
    {
        return None;
    }
    predicate(body, call)
}

/// Recognize a law query at a call: requirements honor the binding of
/// their callee; defaults retain GEN-18's special formal-argument query.
pub(crate) fn query(
    module: &Module,
    (owner, body): (OwnerId, &OwnerBody),
    at: Use,
) -> Option<(Law, String)> {
    if term_form(body, own(body, at).term) == WrittenForm::ConstraintCall {
        requirement(module, (owner, body), at)
    } else {
        predicate(body, at)
    }
}

/// Each constraint call a declaration's `requires` clause writes, in
/// written order: the use of its node, and its span.
fn constraint_calls(body: &OwnerBody) -> Vec<(Use, hgl_source::Span)> {
    let Some(requires) = body.root(Slot::Requires) else {
        return Vec::new();
    };
    written(body, [requires])
        .into_iter()
        .filter(|call| body.origin(call.site).form == WrittenForm::ConstraintCall)
        .map(|call| {
            let used = Use {
                term: call.term,
                at: call.site,
            };
            (used, body.origin(call.site).span)
        })
        .collect()
}

/// GEN-18: a law requirement names a formal parameter that takes a
/// function. Reject an invalid operand where the requirement is declared.
pub(crate) fn check_requirements(
    program: &Program,
    store: &BodyStore,
    diagnostics: &mut Diagnostics,
) {
    for module in &program.modules {
        for (declaration, detail) in module.declarations.iter().zip(&module.details) {
            let crate::types::Detail::Callable(signature) = detail else {
                continue;
            };
            let Some(owner) = declaration.owner else {
                continue;
            };
            let body = store.owner(owner);
            for (call, span) in constraint_calls(body) {
                let Some((_, name)) = requirement(module, (owner, body), call) else {
                    continue;
                };
                if parameter(signature, &name).is_none() {
                    diagnostics.emit(error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        Location::new(declaration.at.file, span),
                        "a law requirement must query a formal parameter that takes a function"
                            .to_string(),
                        "GEN-18",
                    ));
                }
            }
        }
    }
}

/// The function parameter a well-formed predicate asks about.
pub(crate) fn parameter(signature: &Signature, name: &str) -> Option<usize> {
    signature
        .parameters
        .iter()
        .position(|parameter| parameter.name == name && matches!(parameter.ty, Type::Function(_)))
}

/// Whether a generic default is the exception UNIT-8 permits to read
/// one of this declaration's formal function parameters.
pub(crate) fn default_parameter(
    signature: &Signature,
    body: &OwnerBody,
    default: Use,
) -> Option<usize> {
    let (_, name) = predicate(body, default)?;
    parameter(signature, &name)
}

/// True when a declaration writes a GEN-18 predicate anywhere, as a
/// requirement, a default or a call in its body.
pub(crate) fn writes_predicate(program: &Program, declaration: &Declaration) -> bool {
    let (Some(tree), Some(owner)) = (&program.body_tree, declaration.owner) else {
        return false;
    };
    let body = tree.store.owner(owner);
    (0..body.terms.len()).any(|index| predicate_term(body, TermId(index as u32)).is_some())
}

/// The domain types of a property clause of an operator that states
/// `law`, each with where it is written, in written order (GEN-9).
fn law_domains(body: &OwnerBody, law: Option<Law>) -> Vec<Vec<Use>> {
    body.declaration
        .properties
        .iter()
        .filter(|clause| {
            law.is_none_or(|law| {
                body.declaration.members[clause.members.start as usize..clause.members.end as usize]
                    .iter()
                    .filter(|member| member.policy == Policy::OperatorProperty)
                    .filter_map(|member| member.name.as_ref())
                    .any(|name| name.is_identifier() && &*name.text == law.name())
            })
        })
        .map(|clause| {
            clause
                .domain
                .clone()
                .filter_map(|index| body.root(Slot::PropertyDomain(index)))
                .collect()
        })
        .collect()
}

/// The operator's metadata at this concrete function type. A formal
/// function has no metadata here; its declaration must state a guarantee.
pub(crate) fn holds(
    program: &Program,
    law: Law,
    callback: &Callee,
    template: &FunctionType,
) -> Option<bool> {
    let operator = match callback {
        Callee::Candidate { operator, .. } | Callee::Required { operator, .. } => *operator,
        Callee::Parameter { .. }
        | Callee::DeferredOperator(_)
        | Callee::UnreadWithConnection
        | Callee::Unread => return None,
        _ => return Some(false),
    };
    if template.parameters.is_empty()
        || template.parameters.iter().any(|parameter| {
            names_parameter(parameter.ty()) || matches!(parameter.ty(), Type::Unknown)
        })
    {
        return None;
    }
    let module = &program.modules[operator.0];
    let declaration = &module.declarations[operator.1];
    let file = module.files[declaration.file].file;
    let (Some(tree), Some(owner)) = (&program.body_tree, declaration.owner) else {
        return Some(false);
    };
    let body = tree.store.owner(owner);
    for domains in law_domains(body, Some(law)) {
        for domain in domains {
            let at = Location::new(file, body.origin(domain.at).span);
            let Some(domain) = module
                .written
                .iter()
                .find(|written| written.at == at)
                .map(|written| &written.ty)
            else {
                continue;
            };
            if !names_parameter(domain)
                && template
                    .parameters
                    .iter()
                    .all(|parameter| same_type(domain, parameter.ty()) == Some(true))
            {
                return Some(true);
            }
        }
    }
    Some(false)
}

/// Query the concrete operator supplied as one static function argument.
pub(crate) fn value(program: &Program, law: Law, expression: &crate::hir::Expr) -> Option<bool> {
    let Type::Function(template) = &expression.ty else {
        return None;
    };
    let crate::hir::ExprKind::StaticCallable(callback) = &expression.kind else {
        return None;
    };
    holds(program, law, callback, template)
}

/// A law stated as a positive conjunct (or its negation) of the
/// `requires` clause of the declaration `owner` of `module`, GEN-7 and
/// GEN-18.
pub(crate) fn stated(
    module: &Module,
    (owner, body): (OwnerId, &OwnerBody),
    signature: &Signature,
    parameter: usize,
    law: Law,
) -> Option<bool> {
    let name = &signature.parameters.get(parameter)?.name;
    let states = |at: Use| {
        requirement(module, (owner, body), at)
            .is_some_and(|(other, function)| other == law && function == *name)
    };
    conjunct(body, body.root(Slot::Requires)?, &states)
}

/// What a requirement says of the law `states` recognizes: `Some(true)`
/// where it or a conjunct of it states the law, `Some(false)` where it
/// or a conjunct states its negation (GEN-15: grouping is transparent).
fn conjunct(body: &OwnerBody, at: Use, states: &dyn Fn(Use) -> bool) -> Option<bool> {
    let node = own(body, at);
    let site = body.origin(body.term_site(node.term));
    match body.term(node.term) {
        Term::Apply {
            head: Head::Primitive(Primitive::Predicate(Predicate::And | Predicate::Or)),
            inputs,
        } if site.form == WrittenForm::ConstraintBinary
            && site.tokens.iter().any(|(_, token)| token.is_and()) =>
        {
            inputs
                .iter()
                .find_map(|input| conjunct(body, input.value, states))
        }
        Term::Apply {
            head: Head::Primitive(Primitive::Predicate(Predicate::Not)),
            inputs,
        } if site.form == WrittenForm::ConstraintNot => {
            states(inputs.first()?.value).then_some(false)
        }
        _ => states(node).then_some(true),
    }
}

/// GEN-9: domains are concrete ordinary value types named once per
/// operator, and each clause states a property at most once. The
/// written-type pass already enforces the ordinary-value restriction.
pub(crate) fn check_properties(
    program: &Program,
    store: &BodyStore,
    diagnostics: &mut Diagnostics,
) {
    for module in &program.modules {
        for declaration in &module.declarations {
            let Some(owner) = declaration.owner else {
                continue;
            };
            let body = store.owner(owner);
            let mut seen: Vec<&Type> = Vec::new();
            for (clause, domains) in body
                .declaration
                .properties
                .iter()
                .zip(law_domains(body, None))
            {
                let earlier = seen.len();
                for domain in domains {
                    let at = Location::new(declaration.at.file, body.origin(domain.at).span);
                    let Some(ty) = module
                        .written
                        .iter()
                        .find(|written| written.at == at)
                        .map(|written| &written.ty)
                    else {
                        continue;
                    };
                    if names_parameter(ty) {
                        diagnostics.emit(error(
                            Category::Type,
                            codes::PROPERTY_DOMAIN,
                            at,
                            "an operator property domain must be a concrete type".to_string(),
                            "GEN-9",
                        ));
                        continue;
                    }
                    if ty.any_part(&|part| matches!(part, Type::Unknown), &|constant| {
                        matches!(constant.value, ConstantValue::Unknown)
                    }) {
                        continue;
                    }
                    if let Some(first) = seen
                        .iter()
                        .position(|previous| same_type(previous, ty) == Some(true))
                    {
                        let clause = if first < earlier {
                            "an earlier property clause"
                        } else {
                            "this property clause"
                        };
                        diagnostics.emit(error(
                            Category::Operator,
                            codes::PROPERTY_DUPLICATE,
                            at,
                            format!("{clause} already names `{ty}`"),
                            "GEN-9",
                        ));
                    }
                    seen.push(ty);
                }
                let mut properties = HashSet::new();
                for name in body.declaration.members
                    [clause.members.start as usize..clause.members.end as usize]
                    .iter()
                    .filter(|member| member.policy == Policy::OperatorProperty)
                    .filter_map(|member| member.name.as_ref())
                    .filter(|name| name.is_identifier())
                {
                    if !properties.insert(name.text.to_string()) {
                        diagnostics.emit(error(
                            Category::Operator,
                            codes::PROPERTY_DUPLICATE,
                            Location::new(declaration.at.file, name.span),
                            format!("this property clause already gives `{}`", name.text),
                            "GEN-9",
                        ));
                    }
                }
            }
        }
    }
}
