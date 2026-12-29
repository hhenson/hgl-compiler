//! NATIVE-2 checks that need the completed types of native signatures.
//! Declaration collection has already checked name and role.

use hgl_diagnostics::{Category, Diagnostics};

use crate::body::terms::Predicate;
use crate::body::{BodyStore, Slot, Term, Use};
use crate::declare::NativeCompletions;
use crate::declared::{names_parameter, same_type, substitute_within};
use crate::program::{Binding, Declaration, DeclarationKind, LocalKind, Module, Program, Served};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, Scalar, Signature, Type,
};
use crate::{codes, error};

/// GEN-3 operands read by the shared requirement reader. The signature
/// pass compares their bindings without depending on value typing.
pub(crate) enum Relation {
    /// No written constraint.
    Unrestricted,
    /// The two operands of an equality or inequality.
    Comparison(Predicate, Use, Use),
    /// The subject and the explicitly listed members of a set.
    Membership(Use, Vec<Use>),
}

/// The pipeline supplies the reader so signature checking stays below
/// value typing in the analyser's layer order.
pub(crate) type ReadRelation = fn(&Program, &Declaration) -> Option<Relation>;

/// A completing part must match one of the signatures of its name and role.
pub(super) fn check(
    program: &Program,
    store: &BodyStore,
    read: ReadRelation,
    diagnostics: &mut Diagnostics,
) {
    for module in &program.modules {
        let mut implemented = NativeCompletions::default();
        for (own, (part, detail)) in module.declarations.iter().zip(&module.details).enumerate() {
            let Detail::Callable(written) = detail else {
                continue;
            };
            if matches!(part.kind, DeclarationKind::NativeCandidate(..)) {
                check_duplicate_candidate(program, module, own, written, read, diagnostics);
                continue;
            }
            if !matches!(
                part.kind,
                DeclarationKind::NativeImplementation(_)
                    | DeclarationKind::NativeCandidateImplementation(_)
                    | DeclarationKind::NativeAdaptorImplementation
            ) {
                continue;
            }
            let declarations = module.declarations.iter().zip(&module.details).enumerate();
            let mut mismatch = None;
            let mut compatible = 0;
            let mut confirmed = None;
            for (index, (public, detail)) in declarations {
                if part.name != public.name {
                    continue;
                }
                let completes = match (part.kind, public.kind) {
                    (
                        DeclarationKind::NativeImplementation(role),
                        DeclarationKind::NativeFunction(of),
                    ) => {
                        role == of
                            && module
                                .scope
                                .get(&part.name)
                                .is_some_and(|bound| bound.contains(&index))
                    }
                    (
                        DeclarationKind::NativeCandidateImplementation(role),
                        DeclarationKind::NativeCandidate(of, _),
                    ) => role == of,
                    // SVC-30 item 4.
                    (
                        DeclarationKind::NativeAdaptorImplementation,
                        DeclarationKind::NativeAdaptor,
                    ) => true,
                    _ => false,
                };
                let (true, Detail::Callable(contract)) = (completes, detail) else {
                    continue;
                };
                // SVC-30 item 4: the options and the served channel too.
                let served = || {
                    let [public, part] = [index, own].map(|each| module.served.get(each));
                    serves_another((contract, public?), (written, part?))
                };
                let constraints =
                    same_constraints(program, read, (public, contract), (part, written));
                let reason = difference(contract, written, false)
                    .or_else(served)
                    .or_else(|| {
                        (constraints == Some(false)).then(|| {
                            "this declaration and its implementation have different constraints"
                                .into()
                        })
                    });
                if let Some(reason) = reason {
                    mismatch.get_or_insert((public.at, reason));
                    continue;
                }
                compatible += 1;
                if matches!(part.kind, DeclarationKind::NativeCandidateImplementation(_))
                    && ((difference(contract, written, true).is_none()
                        && constraints == Some(true))
                        || repeats_signature(store, public, part))
                {
                    confirmed = Some(index);
                }
            }
            // A deferred comparison cannot establish which candidate this
            // part implements. Record only a unique, confirmed completion.
            if compatible == 1
                && let Some(index) = confirmed
            {
                implemented.record(index, part, diagnostics);
            } else if compatible == 0
                && let Some((at, reason)) = mismatch
            {
                // NATIVE-2: a native declaration of the name and role
                // exists, and the signature matches none of them.
                diagnostics.emit(
                    error(
                        Category::Name,
                        codes::NATIVE_SIGNATURE,
                        part.at,
                        format!(
                            "native implementation `{}` matches no declaration of its signature",
                            part.name
                        ),
                        "NATIVE-2",
                    )
                    .with_related(at, reason),
                );
            }
        }
    }
}

/// NATIVE-2: exact written signatures establish identity even when the
/// typed comparison defers symbolic parts. Defaults are outside the
/// comparison (#517), as they are for typed signatures.
fn repeats_signature(store: &BodyStore, public: &Declaration, part: &Declaration) -> bool {
    let header = |declaration: &Declaration| {
        let body = store.owner(declaration.owner?);
        let start = declaration.at.span.start;
        let end = body
            .root(Slot::Contract)
            .map_or(declaration.span().end, |contract| {
                body.origin(contract.at).span.start
            });
        let fields = &body.declaration;
        let defaults: Vec<_> = fields
            .generics
            .iter()
            .chain(&fields.configuration)
            .chain(&fields.parameters)
            .filter_map(|binder| {
                let assign = binder.assign.as_ref()?;
                let end = body.origin(binder.at).span.end;
                Some(assign.span.start..end)
            })
            .collect();
        let mut tokens: Vec<_> = body.origins[..body.primary]
            .iter()
            .flat_map(|origin| &origin.tokens)
            .map(|(_, token)| token)
            .filter(|token| token.span.start >= start && token.span.end <= end)
            .filter_map(|token| {
                let text = if let Some(default) = defaults
                    .iter()
                    .find(|default| default.contains(&token.span.start))
                {
                    // LEX-17: a glued `>=` also closes the type.
                    (token.span.start == default.start && &*token.text == ">=").then_some(">")?
                } else {
                    token.text.as_ref()
                };
                Some((token.span.start, text))
            })
            .collect();
        tokens.sort_by_key(|&(start, _)| start);
        Some(tokens)
    };
    let (Some(public), Some(part)) = (header(public), header(part)) else {
        return false;
    };
    !public.is_empty()
        && public
            .iter()
            .map(|&(_, text)| text)
            .eq(part.iter().map(|&(_, text)| text))
}

/// NATIVE-2: report repeated candidate declarations with known equal signatures.
fn check_duplicate_candidate(
    program: &Program,
    module: &Module,
    own: usize,
    written: &Signature,
    read: ReadRelation,
    diagnostics: &mut Diagnostics,
) {
    let part = &module.declarations[own];
    let first = module.declarations[..own]
        .iter()
        .zip(&module.details[..own])
        .find_map(|(earlier, detail)| {
            let Detail::Callable(contract) = detail else {
                return None;
            };
            (earlier.name == part.name
                && earlier.kind == part.kind
                && difference(contract, written, true).is_none()
                && same_constraints(program, read, (earlier, contract), (part, written))
                    == Some(true))
            .then_some(earlier.at)
        });
    if let Some(first) = first {
        diagnostics.emit(
            error(
                Category::Name,
                codes::NAME_DUPLICATE,
                part.at,
                format!("native candidate `{}` is declared twice", part.name),
                "NATIVE-2",
            )
            .with_related(first, "first declared here"),
        );
    }
}

/// A known difference between the implementation and a public signature.
/// Defaults belong to the public declaration and are outside this comparison.
fn difference(contract: &Signature, written: &Signature, require_equal: bool) -> Option<String> {
    if contract.generics.len() != written.generics.len() {
        return Some("this declaration takes a different number of generic parameters".into());
    }
    // GEN-8 supplies type arguments by position. Compare their uses in
    // the declaration's names and locations, independent of how the
    // provider names a type parameter.
    let generics = contract.generics.iter().zip(&written.generics);
    let renamed: Vec<_> = generics
        .clone()
        .filter(|(public, part)| {
            !matches!(public.kind, GenericKind::Value(_))
                && !matches!(part.kind, GenericKind::Value(_))
        })
        .map(|(public, part)| {
            (
                part.at,
                Argument::Type(Type::Parameter {
                    name: public.name.clone(),
                    at: public.at,
                }),
            )
        })
        .collect();
    let map: Vec<_> = renamed
        .iter()
        .map(|(at, argument)| (*at, argument))
        .collect();
    let types_differ = |public: &Type, part: &Type| {
        let dependent = |ty: &Type| ty.any_part(&dependent_signature_part, &|_| false);
        let unread = |ty: &Type| {
            ty.any_part(&|part| matches!(part, Type::Unknown), &|constant| {
                matches!(constant.value, ConstantValue::Unknown)
            })
        };
        if require_equal && (unread(public) || unread(part)) {
            return true;
        }
        if dependent(public) || dependent(part) {
            return require_equal;
        }
        let same = if map.is_empty() {
            same_type(public, part)
        } else {
            same_type(public, &substitute_within(part, &map))
        };
        if require_equal {
            same != Some(true)
        } else {
            same == Some(false)
        }
    };
    for (public, part) in generics {
        let differs = match (&public.kind, &part.kind) {
            (GenericKind::Value(public), GenericKind::Value(part)) => types_differ(public, part),
            (GenericKind::Plain | GenericKind::Type, GenericKind::Plain | GenericKind::Type) => {
                false
            }
            (public, part) => public != part,
        };
        if differs {
            return Some(format!(
                "generic parameter `{}` has a different kind",
                public.name
            ));
        }
    }
    if contract.parameters.len() != written.parameters.len() {
        return Some("this declaration takes a different number of parameters".into());
    }
    for (public, part) in contract.parameters.iter().zip(&written.parameters) {
        if public.name != part.name {
            return Some(format!("this parameter is named `{}` here", public.name));
        }
        if public.var != part.var || public.reference != part.reference {
            return Some(format!(
                "parameter `{}` has a different `var` or `ref` mark",
                public.name
            ));
        }
        if public.configuration != part.configuration
            || public.constant != part.constant
            || public.pack != part.pack
            || public.pack_bounds != part.pack_bounds
        {
            return Some(format!("parameter `{}` has a different form", public.name));
        }
        if types_differ(&public.ty, &part.ty) {
            return Some(format!(
                "parameter `{}` has type `{}` here",
                public.name, public.ty
            ));
        }
    }
    match (&contract.result, &written.result) {
        _ if contract.reference != written.reference => {
            Some("this result has a different `ref` mark".into())
        }
        (Some(public), Some(part)) if types_differ(public, part) => {
            Some(format!("this declaration returns `{public}`"))
        }
        (None, Some(_)) => Some("this declaration has no result".into()),
        (Some(public), None) => Some(format!("this declaration returns `{public}`")),
        _ => None,
    }
}

/// SVC-30 item 4: an implementation of a native adaptor "completes the
/// declaration of its name whose options and served channel it repeats".
/// A known difference between the channels the two serve, with the
/// generic arguments of each. What a native adaptor serves that is no one
/// channel is reported where it is written, and is not compared.
fn serves_another(
    (contract, public): (&Signature, &[Served]),
    (written, part): (&Signature, &[Served]),
) -> Option<String> {
    let ([public], [part]) = (public, part) else {
        return None;
    };
    let (Some(channel), Some(repeated)) = (public.interface, part.interface) else {
        return None;
    };
    // GEN-8: a generic parameter is one with the declaration's at its
    // position, whatever name the part gives it.
    let renamed: Vec<_> = contract
        .generics
        .iter()
        .zip(&written.generics)
        .map(|(public, part)| {
            let (name, at) = (public.name.clone(), public.at);
            let argument = match part.kind {
                GenericKind::Value(_) => Argument::Constant(Constant {
                    text: name.clone(),
                    value: ConstantValue::Parameter { name, at },
                }),
                _ => Argument::Type(Type::Parameter { name, at }),
            };
            (part.at, argument)
        })
        .collect();
    let map: Vec<_> = renamed
        .iter()
        .map(|(at, argument)| (*at, argument))
        .collect();
    let differs = |public: &Argument, part: &Argument| match (public, part) {
        (Argument::Type(public), Argument::Type(part)) => {
            let part = substitute_within(part, &map);
            // A parameter may be any type, and is still not the one type
            // that the other declaration writes in its place.
            let open = [public, &part].map(|ty| matches!(ty, Type::Parameter { .. }));
            open[0] != open[1] || same_type(public, &part) == Some(false)
        }
        (Argument::Constant(public), Argument::Constant(part)) => {
            let given = map
                .iter()
                .find_map(|(at, argument)| match (&part.value, argument) {
                    (ConstantValue::Parameter { at: own, .. }, Argument::Constant(given))
                        if own == at =>
                    {
                        Some(given)
                    }
                    _ => None,
                });
            public.value.same(&given.unwrap_or(part).value) == Some(false)
        }
        _ => false,
    };
    let same = channel == repeated
        && public.arguments.len() == part.arguments.len()
        && !public
            .arguments
            .iter()
            .zip(&part.arguments)
            .any(|((_, public), (_, part))| differs(public, part));
    (!same).then(|| {
        format!(
            "this declaration serves another channel, or `{}` with other arguments",
            public.name
        )
    })
}

/// Structural callback equality cannot compare symbolic parts bound in
/// different declarations. Leave them for the general NATIVE-2 check.
fn dependent_signature_part(ty: &Type) -> bool {
    match ty {
        Type::PackMember { .. } => true,
        Type::Function(template) => {
            template.named_pack.is_some()
                || template.types().any(|ty| {
                    ty.any_part(&|ty| matches!(ty, Type::Unknown), &|constant| {
                        constant.value.key().is_none()
                    })
                })
        }
        _ => false,
    }
}

/// NATIVE-2: a known mismatch excludes a candidate. Only a known match
/// can establish a duplicate. Leave other constraint forms undecided.
fn same_constraints(
    program: &Program,
    read: ReadRelation,
    public: (&Declaration, &Signature),
    part: (&Declaration, &Signature),
) -> Option<bool> {
    let public = constraint(program, public, read(program, public.0)?)?;
    let part = constraint(program, part, read(program, part.0)?)?;
    Some(match (public, part) {
        (Constraint::Unrestricted, Constraint::Unrestricted) => true,
        (Constraint::Pair(a, b, equal), Constraint::Pair(c, d, other)) => {
            (a, b, equal) == (c, d, other)
        }
        (Constraint::Types(a, types, relation), Constraint::Types(b, other, repeated)) => {
            // GEN-3: order and repeated members do not change the set.
            let subset = |left: &[&Type], right: &[&Type]| {
                left.iter()
                    .all(|ty| right.iter().any(|other| same_type(ty, other) == Some(true)))
            };
            a == b && relation == repeated && subset(&types, &other) && subset(&other, &types)
        }
        _ => false,
    })
}

/// A single GEN-3 relation in generic parameter order (GEN-8).
enum Constraint<'a> {
    Unrestricted,
    /// Two positions, with true for equality and false for inequality.
    Pair(usize, usize, bool),
    /// GEN-3c: equality can bind the subject, even for a singleton.
    Types(usize, Vec<&'a Type>, Predicate),
}

/// Read only relations whose operands are generic parameters or concrete
/// types. GEN-3c distinguishes an equality from a membership test.
fn constraint<'a>(
    program: &'a Program,
    (declaration, signature): (&Declaration, &Signature),
    relation: Relation,
) -> Option<Constraint<'a>> {
    let owner = declaration.owner?;
    let slot = |operand: Use| {
        // UNIT-10 also resolves a callee's name for an application.
        // Only a reference is the generic parameter itself.
        if !matches!(
            program.body_tree.owner(owner).term(operand.term),
            Term::Ref(_)
        ) {
            return None;
        }
        let Binding::Local {
            at,
            kind: LocalKind::GenericParameter,
        } = program.binding_of(owner, operand)?
        else {
            return None;
        };
        signature
            .generics
            .iter()
            .position(|generic| generic.at == *at)
    };
    let concrete = |operand: Use| {
        let ty = &program.written_of(owner, operand)?.ty;
        concrete_constraint_member(ty).then_some(ty)
    };
    let (predicate, left, right) = match relation {
        Relation::Unrestricted => return Some(Constraint::Unrestricted),
        Relation::Comparison(predicate, left, right) => (predicate, left, right),
        Relation::Membership(subject, members) => {
            let position = slot(subject)?;
            let types = members
                .into_iter()
                .map(concrete)
                .collect::<Option<Vec<_>>>()?;
            return (!types.is_empty()).then_some(Constraint::Types(
                position,
                types,
                Predicate::Membership,
            ));
        }
    };
    let equal = match predicate {
        Predicate::Equal => true,
        Predicate::NotEqual => false,
        _ => return None,
    };
    let (position, operand) = match (slot(left), slot(right)) {
        (Some(a), Some(b)) => {
            if equal && a == b {
                // GEN-3c.4 uses ordinary equality. These scalar domains
                // have the same equality as in the requirement solver.
                match &signature.generics[a].kind {
                    GenericKind::Type
                    | GenericKind::Value(Type::Scalar(
                        Scalar::I64 | Scalar::Bool | Scalar::Str | Scalar::Duration,
                    )) => return Some(Constraint::Unrestricted),
                    // UNIT-13: NaN fails even its own equality.
                    GenericKind::Value(Type::Scalar(Scalar::F64)) => {}
                    _ => return None,
                }
            }
            return Some(Constraint::Pair(a.min(b), a.max(b), equal));
        }
        (Some(a), None) => (a, right),
        (None, Some(b)) => (b, left),
        (None, None) => return None,
    };
    if matches!(signature.generics[position].kind, GenericKind::Value(_)) {
        return None;
    }
    Some(Constraint::Types(
        position,
        vec![concrete(operand)?],
        predicate,
    ))
}

/// A member whose identity can be compared before specialization.
fn concrete_constraint_member(ty: &Type) -> bool {
    !names_parameter(ty)
        && !ty.any_part(
            &|part| matches!(part, Type::Unknown) || dependent_signature_part(part),
            &|constant| constant.value.key().is_none(),
        )
}

#[cfg(test)]
mod tests {
    use hgl_diagnostics::Location;
    use hgl_source::{SourceMap, Span};

    use super::concrete_constraint_member;
    use crate::types::{FunctionType, ReflectedPack, Scalar, Type};

    /// NATIVE-2 does not compare unresolved GEN-17 packs as concrete members.
    #[test]
    fn reflected_callback_members_need_specialization() {
        let mut template = FunctionType {
            value: true,
            parameters: Vec::new(),
            named_pack: None,
            result: Some(Type::Scalar(Scalar::I64)),
            result_admits_none: false,
            reference: false,
        };
        assert!(concrete_constraint_member(&Type::Function(Box::new(
            template.clone()
        ))));
        let file = SourceMap::new().add("part.hgl", "Ps").unwrap();
        template.named_pack = Some(ReflectedPack {
            at: Location::new(file, Span::new(0, 2)),
            name: "Ps".into(),
            bounds: (0, None),
        });
        let reflected = Type::Tuple(vec![Type::Function(Box::new(template))]);
        assert!(!concrete_constraint_member(&reflected));
    }
}
