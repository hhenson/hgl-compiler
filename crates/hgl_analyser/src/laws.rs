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

use crate::body::terms::{Head, Operand, Policy, Predicate, Primitive, Role};
use crate::body::walk::{own, through_recovery, written};
use crate::body::{BodyStore, OwnerBody, OwnerId, Slot, Term, TermId, Use};
use crate::declared::same_type;
use crate::hir::Callee;
use crate::program::{Declaration, Module, Program};
pub(crate) use crate::resolve::Law;
use crate::resolve::predicate_term;
use crate::type_facts::{mentions_any, names_parameter};
use crate::types::{ConstantValue, FunctionParameter, FunctionType, Signature, Type};
use crate::{codes, error};

/// GEN-18: a law in a requirement has a predicate head.
fn constraint_call(body: &OwnerBody, term: TermId) -> bool {
    matches!(
        body.term(term),
        Term::Apply {
            head: Head::Primitive(Primitive::Predicate(Predicate::Call)),
            ..
        }
    )
}

/// A GEN-18 predicate of one bare function parameter, `associative(f)`
/// or `commutative(f)`, in a requirement or generic default: the law and
/// the parameter's name. It is written as a constraint call or as a plain
/// call with one positional argument. Other call forms retain ordinary name
/// resolution. Grouping is transparent (GEN-15): `(e)` is a use of
/// `e`'s term. A node the parser recovered is read as its own node, and
/// so is one a group wraps: `((associative(f) junk))` is the call, as the
/// inner group's recovery gap stands where the outer group's term does.
pub(crate) fn predicate(body: &OwnerBody, at: Use) -> Option<(Law, String)> {
    predicate_term(body, through_recovery(body, own(body, at).term))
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
    if !constraint_call(body, call.term) {
        return None;
    }
    let Term::Apply { inputs, .. } = body.term(call.term) else {
        return None;
    };
    let callee = inputs
        .iter()
        .find(|input| input.role == Role::Operand(Operand::Callee))?;
    if module.binding_of(owner, callee.value).is_some() {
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
    if constraint_call(body, own(body, at).term) {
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
        .filter(|call| constraint_call(body, call.term))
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
    let Some(owner) = declaration.owner else {
        return false;
    };
    let body = program.body_tree.owner(owner);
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
        | Callee::UnreadWithoutResult
        | Callee::Unread => return None,
        _ => return Some(false),
    };
    // The operands alone: a candidate's configuration is no slot of the
    // function type (FN-18), and a law is stated of the operands' type.
    let operands: Vec<&Type> = template
        .ordinary_parameters()
        .map(FunctionParameter::ty)
        .collect();
    if operands.is_empty() {
        // GEN-9, GEN-18: a selected zero-operand callback has no operand
        // domain for a property clause to match.
        return matches!(callback, Callee::Candidate { .. }).then_some(false);
    }
    if operands
        .iter()
        .any(|ty| names_parameter(ty) || matches!(ty, Type::Unknown | Type::Hole))
    {
        return None;
    }
    let module = &program.modules[operator.0];
    let declaration = &module.declarations[operator.1];
    let Some(owner) = declaration.owner else {
        return Some(false);
    };
    let body = program.body_tree.owner(owner);
    for domains in law_domains(body, Some(law)) {
        for domain in domains {
            let Some(domain) = program.written_of(owner, domain).map(|entry| &entry.ty) else {
                continue;
            };
            if !mentions_any(domain)
                && operands
                    .iter()
                    .all(|ty| same_type(domain, ty) == Some(true))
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
    conjunct(body, body.root(Slot::Requires)?, true, &states)
}

/// GEN-15, GEN-18b: each negation reverses the truth required of its
/// operand. Only a true conjunction guarantees both of its operands.
fn conjunct(
    body: &OwnerBody,
    at: Use,
    positive: bool,
    states: &dyn Fn(Use) -> bool,
) -> Option<bool> {
    let node = own(body, at);
    match body.term(node.term) {
        Term::Apply {
            head: Head::Primitive(Primitive::Predicate(Predicate::And)),
            inputs,
        } if positive => inputs
            .iter()
            .find_map(|input| conjunct(body, input.value, true, states)),
        Term::Apply {
            head: Head::Primitive(Primitive::Predicate(Predicate::Not)),
            inputs,
        } => conjunct(body, inputs.first()?.value, !positive, states),
        _ => states(node).then_some(positive),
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
                    let Some(ty) = program.written_of(owner, domain).map(|entry| &entry.ty) else {
                        continue;
                    };
                    if mentions_any(ty) {
                        diagnostics.emit(error(
                            Category::Type,
                            codes::PROPERTY_DOMAIN,
                            at,
                            "an operator property domain must be a concrete type".to_string(),
                            "GEN-9",
                        ));
                        continue;
                    }
                    if ty.any_part(
                        &|part| matches!(part, Type::Unknown | Type::Hole),
                        &|constant| matches!(constant.value, ConstantValue::Unknown),
                    ) {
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
