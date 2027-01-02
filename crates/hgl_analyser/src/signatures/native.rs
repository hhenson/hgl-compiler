//! NATIVE-2 checks that need the completed types of native signatures.
//! Declaration collection has already checked name and role.

use hgl_diagnostics::{Category, Diagnostics, Location};

use crate::body::terms::Predicate;
use crate::body::{BodyStore, OwnerId, Slot, Term, Use, walk};
use crate::constant::{self, ConstantSubstitution, Constants, Scope};
use crate::declare::NativeCompletions;
use crate::declared::{
    agree, agree_with_fixed_parameters, fixed_constants_agree, same_type, substitute_within,
};
use crate::hir::BinaryOperator;
use crate::program::{Binding, Declaration, DeclarationKind, LocalKind, Module, Program, Served};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, Scalar, Signature, Type,
};
use crate::{codes, error};

/// GEN-3 operands read by the shared requirement reader. The signature
/// pass compares their bindings without depending on value typing.
pub(crate) enum Relation {
    /// A conjunct to compare by its written form or constant value.
    Other(Use, Option<Predicate>, Option<Use>),
    /// The operands and whole expression of an equality or inequality.
    Comparison(Predicate, Use, Use, Use),
    /// The subject and the explicitly listed members of a set.
    Membership(Use, Use, Vec<Use>),
}

/// The pipeline supplies the reader so signature checking stays below
/// value typing in the analyser's layer order.
pub(crate) type ReadRelation = fn(&Program, &Declaration, Slot) -> Vec<Relation>;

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
                    && constraints == Some(true)
                    && (difference(contract, written, true).is_none()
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
        let requires = body
            .root(Slot::Requires)
            .map(|used| body.origin(used.at).span.start);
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
            .filter(|token| requires.is_none_or(|start| token.span.start < start))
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
        if requires.is_some() && tokens.last().is_some_and(|&(_, text)| text == "requires") {
            tokens.pop();
        }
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
    let renamed = generic_renaming(contract, written);
    let map: Vec<_> = renamed
        .iter()
        .map(|(at, argument)| (*at, argument))
        .collect();
    let types_differ = |public: &Type, part: &Type| {
        let dependent = |ty: &Type| ty.any_part(&dependent_signature_part, &|_| false);
        let unread = |ty: &Type| {
            ty.any_part(
                &|part| matches!(part, Type::Unknown | Type::Hole),
                &|constant| matches!(constant.value, ConstantValue::Unknown),
            )
        };
        if require_equal && (unread(public) || unread(part)) {
            return true;
        }
        if dependent(public) || dependent(part) {
            return require_equal;
        }
        // NATIVE-2, GEN-8: inference cannot make two different slots one.
        let renamed;
        let part = if map.is_empty() {
            part
        } else {
            renamed = substitute_within(part, &map);
            &renamed
        };
        if require_equal {
            !agree(public, part)
        } else {
            !agree_with_fixed_parameters(public, part)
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
    let renamed = generic_renaming(contract, written);
    let map: Vec<_> = renamed
        .iter()
        .map(|(at, argument)| (*at, argument))
        .collect();
    let differs = |public: &Argument, part: &Argument| match (public, part) {
        (Argument::Type(public), Argument::Type(part)) => {
            let part = substitute_within(part, &map);
            !agree_with_fixed_parameters(public, &part)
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
            !fixed_constants_agree(public, given.unwrap_or(part))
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

/// GEN-8: put symbolic type and value operands in the declaration's scope.
fn generic_renaming(contract: &Signature, written: &Signature) -> Vec<(Location, Argument)> {
    contract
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
        .collect()
}

/// Structural callback equality cannot compare symbolic parts bound in
/// different declarations. Leave them for the general NATIVE-2 check.
fn dependent_signature_part(ty: &Type) -> bool {
    match ty {
        Type::PackMember { .. } => true,
        Type::Function(template) => {
            template.named_pack.is_some()
                || template.types().any(|ty| {
                    ty.any_part(
                        &|ty| matches!(ty, Type::Unknown | Type::Hole),
                        &|constant| constant.value.key().is_none(),
                    )
                })
        }
        _ => false,
    }
}

/// NATIVE-2, GEN-3c: compare conjuncts in both directions. An unresolved
/// comparison can keep a candidate possible, but cannot confirm it.
fn same_constraints(
    program: &Program,
    read: ReadRelation,
    public: (&Declaration, &Signature),
    part: (&Declaration, &Signature),
) -> Option<bool> {
    let same = |slot| same_condition(program, read, public, part, slot);
    let states_order = |declaration: &Declaration| {
        let body = program.body_tree.owner(declaration.owner?);
        (!body.declaration.order_statements.is_empty())
            .then(|| body.root(Slot::OrderCondition).is_some())
    };
    if states_order(public.0) != states_order(part.0) {
        return Some(false);
    }
    match (same(Slot::Requires), same(Slot::OrderCondition)) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

/// Match the independently written conditions of a native signature.
fn same_condition(
    program: &Program,
    read: ReadRelation,
    public: (&Declaration, &Signature),
    part: (&Declaration, &Signature),
    slot: Slot,
) -> Option<bool> {
    let constants = Constants::default();
    let mut left: Vec<_> = read(program, public.0, slot)
        .into_iter()
        .filter_map(|relation| constraint(program, public, relation, &constants))
        .collect();
    let mut right: Vec<_> = read(program, part.0, slot)
        .into_iter()
        .filter_map(|relation| constraint(program, part, relation, &constants))
        .collect();
    normalize_types(&mut left, public.1);
    normalize_types(&mut right, part.1);
    let renamed = generic_renaming(public.1, part.1);
    let map: Vec<_> = renamed
        .iter()
        .map(|(at, argument)| (*at, argument))
        .collect();
    same_set(&left, &right, SetKind::Conjuncts, |public, part| {
        public.compare(part, &map)
    })
}

/// NATIVE-2, GEN-3: a successful equality or singleton membership
/// fixes a type for the other tests. Keep each predicate intact as only
/// equality offers a binding. Each further pass settles at least one slot.
fn normalize_types(constraints: &mut [Constraint], signature: &Signature) {
    let mut fixed: Vec<Option<Argument>> = vec![None; signature.generics.len()];
    loop {
        let map: Vec<_> = signature
            .generics
            .iter()
            .zip(&fixed)
            .filter_map(|(parameter, argument)| Some((parameter.at, argument.as_ref()?)))
            .collect();
        for atom in constraints.iter_mut() {
            let Constraint::Types(_, members, _) = atom else {
                continue;
            };
            for member in members {
                let resolved = substitute_within(member, &map);
                if let Some(ty) = crate::substitution::without_strip_null(resolved, true) {
                    *member = ty;
                }
            }
        }
        let mut changed = false;
        for atom in constraints.iter() {
            match atom {
                Constraint::Types(slot, types, Predicate::Equal | Predicate::Membership)
                    if fixed[*slot].is_none()
                        && let Some(ty) = types.first()
                        && ty.identity().is_some()
                        && types.iter().all(|other| same_type(ty, other) == Some(true)) =>
                {
                    fixed[*slot] = Some(Argument::Type(ty.clone()));
                    changed = true;
                }
                Constraint::Pair(a, b, true) => {
                    for (to, from) in [(*a, *b), (*b, *a)] {
                        if fixed[to].is_none() && fixed[from].is_some() {
                            fixed[to] = fixed[from].clone();
                            changed = true;
                        }
                    }
                }
                _ => {}
            }
        }
        if !changed {
            break;
        }
    }
}

/// Order and repeated members do not change a GEN-3 set. A missing
/// counterpart disproves equality, even if another member is unresolved.
fn same_set<T>(
    left: &[T],
    right: &[T],
    kind: SetKind,
    compare: impl Fn(&T, &T) -> Option<bool>,
) -> Option<bool> {
    let missing_left: Vec<_> = left
        .iter()
        .filter(|left| !right.iter().any(|right| compare(left, right) == Some(true)))
        .collect();
    let missing_right: Vec<_> = right
        .iter()
        .filter(|right| !left.iter().any(|left| compare(left, right) == Some(true)))
        .collect();
    if missing_left.is_empty() && missing_right.is_empty() {
        return Some(true);
    }
    let possible = |left: &T, right: &T| compare(left, right).is_none();
    let all_left;
    let all_right;
    let (left, right) = match kind {
        // A repeated conjunct cannot stand in for a different restriction.
        SetKind::Conjuncts => (&missing_left, &missing_right),
        // Two alternatives can become duplicates after specialization.
        SetKind::Members => {
            all_left = left.iter().collect();
            all_right = right.iter().collect();
            (&all_left, &all_right)
        }
    };
    let may_match = missing_left
        .iter()
        .all(|left| right.iter().any(|right| possible(left, right)))
        && missing_right
            .iter()
            .all(|right| left.iter().any(|left| possible(left, right)));
    (!may_match).then_some(false)
}

enum SetKind {
    Conjuncts,
    Members,
}

/// A GEN-3 conjunct. Generic slots are compared by position (GEN-8).
enum Constraint {
    False,
    Pair(usize, usize, bool),
    Types(usize, Vec<Type>, Predicate),
    Value(usize, Box<ValueConstraint>, Predicate),
    Written(Shape, Vec<ConstraintToken>),
}

struct ValueConstraint {
    // None means no value of the subject type can equal this operand.
    tested: Option<ConstantValue>,
    offered: Offer,
}

impl ValueConstraint {
    fn same_test(
        &self,
        other: &Self,
        rename: impl Fn(Location) -> Option<ConstantValue>,
    ) -> Option<bool> {
        let (value, other) = match (&self.tested, &other.tested) {
            (None, None) => return Some(true),
            (Some(value), None) | (None, Some(value)) => {
                value.key()?;
                return value.equals(value).map(|equal| !equal);
            }
            (Some(value), Some(other)) => (value, other.substituted(&rename)),
        };
        if value.same(&other) == Some(true) {
            return Some(true);
        }
        value.key()?;
        other.key()?;
        match constant::combined(BinaryOperator::Equal, value, &other) {
            ConstantValue::Bool(same) => Some(same),
            _ => None,
        }
    }
}

enum Offer {
    Unavailable,
    Deferred,
    Value(ConstantValue),
}

/// The relation and its directly named generic slots, when available.
#[derive(PartialEq, Eq)]
enum Shape {
    Subject(Option<usize>, Predicate),
    Other(Option<Predicate>),
}

#[derive(PartialEq, Eq)]
enum ConstraintToken {
    Text(String),
    Generic(usize),
    Declaration(usize, Vec<usize>),
    Nominal(usize, usize),
    KnownType(Box<Type>),
}

impl Constraint {
    fn compare(&self, other: &Self, map: &[(Location, &Argument)]) -> Option<bool> {
        use Constraint::*;
        match (self, other) {
            (False, False) => Some(true),
            (Pair(a, b, op), Pair(c, d, repeated)) => Some((a, b, op) == (c, d, repeated)),
            (Value(a, value, op), Value(b, other, repeated)) => {
                if a != b || op != repeated {
                    return Some(false);
                }
                let rename = |at| {
                    map.iter()
                        .find_map(|&(parameter, argument)| match argument {
                            Argument::Constant(constant) if parameter == at => {
                                Some(constant.value.clone())
                            }
                            _ => None,
                        })
                };
                // GEN-3c: two tests can admit the same explicit values
                // yet offer different bindings, such as opposite zeros.
                let offers_match = match (&value.offered, &other.offered) {
                    (Offer::Value(value), Offer::Value(other)) => {
                        value.same(&other.substituted(&rename))
                    }
                    (Offer::Unavailable, Offer::Unavailable) => Some(true),
                    (Offer::Deferred, _) | (_, Offer::Deferred) => None,
                    _ => Some(false),
                };
                if offers_match == Some(false) {
                    return Some(false);
                }
                // GEN-8 identifies symbolic bindings by generic position.
                let test_matches = value.same_test(other, rename);
                match (test_matches, offers_match) {
                    (Some(false), _) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                }
            }
            (Types(a, types, op), Types(b, other, repeated)) => {
                if a != b || op != repeated {
                    return Some(false);
                }
                let right: Vec<_> = other.iter().map(|ty| substitute_within(ty, map)).collect();
                same_set(types, &right, SetKind::Members, |left, right| {
                    same_type(left, right)
                })
            }
            (Written(a, left), Written(b, right)) if a == b => compare_written(left, right),
            (Written(shape, _), atom) | (atom, Written(shape, _)) if atom.has_shape(shape) => None,
            _ => Some(false),
        }
    }

    fn has_shape(&self, shape: &Shape) -> bool {
        match self {
            Self::Types(slot, _, op) | Self::Value(slot, _, op) => {
                *shape == Shape::Subject(Some(*slot), *op)
            }
            Self::Written(other, _) => shape == other,
            Self::False | Self::Pair(..) => false,
        }
    }
}

/// GEN-10: compare the known type in otherwise identical existential
/// tests. Other differences in deferred source require specialization.
fn compare_written(left: &[ConstraintToken], right: &[ConstraintToken]) -> Option<bool> {
    if left.is_empty() || left.len() != right.len() {
        return None;
    }
    let mut types_match = Some(true);
    for (left, right) in left.iter().zip(right) {
        match (left, right) {
            (ConstraintToken::KnownType(left), ConstraintToken::KnownType(right)) => {
                types_match = same_type(left, right);
            }
            (ConstraintToken::Nominal(a, left), ConstraintToken::Nominal(b, right)) => {
                types_match = Some((a, left) == (b, right));
            }
            _ if left != right => return None,
            _ => {}
        }
    }
    types_match
}

/// Read a conjunct without resolving its generic parameters (GEN-3c).
/// No atom is needed for a condition that is always true.
fn constraint(
    program: &Program,
    (declaration, signature): (&Declaration, &Signature),
    relation: Relation,
    constants: &Constants,
) -> Option<Constraint> {
    let owner = declaration.owner?;
    let body = program.body_tree.owner(owner);
    let position = |at| {
        signature
            .generics
            .iter()
            .position(|generic| generic.at == at)
    };
    let slot = |operand: Use| {
        if !matches!(body.term(operand.term), Term::Ref(_)) {
            return None;
        }
        let Binding::Local {
            at,
            kind: LocalKind::GenericParameter,
        } = program.binding_of(owner, operand)?
        else {
            return None;
        };
        position(*at)
    };
    let ty = |operand| {
        let ty = &program.written_of(owner, operand)?.ty;
        comparable_constraint_member(ty).then(|| ty.clone())
    };
    let parameter = |at| match &signature.generics[position(at)?].kind {
        GenericKind::Value(ty) => Some(ty.clone()),
        _ => None,
    };
    let scope = Scope {
        program,
        file: declaration.at.file,
        parameter: &parameter,
        arguments: &[],
        type_packs: &[],
        present: &[],
        constants,
    };
    let (used, shape, nominal) = match relation {
        Relation::Membership(used, subject, members) => {
            let known = slot(subject).and_then(|position| {
                let types = members.into_iter().map(ty).collect::<Option<Vec<_>>>()?;
                (!types.is_empty()).then_some(Constraint::Types(
                    position,
                    types,
                    Predicate::Membership,
                ))
            });
            if known.is_some() {
                return known;
            }
            (
                used,
                Shape::Subject(slot(subject), Predicate::Membership),
                None,
            )
        }
        Relation::Other(used, predicate, nominal) => (used, Shape::Other(predicate), nominal),
        Relation::Comparison(predicate, left, right, used) => {
            let equal = predicate == Predicate::Equal;
            let slots = (slot(left), slot(right));
            match slots {
                (Some(a), Some(b)) => {
                    if equal
                        && a == b
                        && matches!(
                            signature.generics[a].kind,
                            GenericKind::Type
                                | GenericKind::Value(Type::Scalar(
                                    Scalar::I64 | Scalar::Bool | Scalar::Str | Scalar::Duration
                                ))
                        )
                    {
                        return None;
                    }
                    return Some(Constraint::Pair(a.min(b), a.max(b), equal));
                }
                (Some(a), None) | (None, Some(a)) => {
                    let operand = if slots.0.is_some() { right } else { left };
                    let atom = match &signature.generics[a].kind {
                        // GEN-3 and UNIT-13: compare the expression's
                        // value without changing the arithmetic it uses.
                        GenericKind::Value(expected) => value_constraint(
                            (declaration, signature),
                            operand,
                            expected,
                            equal,
                            &scope,
                        )
                        .map(|value| Constraint::Value(a, Box::new(value), predicate)),
                        _ => ty(operand).map(|ty| Constraint::Types(a, vec![ty], predicate)),
                    };
                    if atom.is_some() {
                        return atom;
                    }
                }
                (None, None) => {}
            }
            (used, Shape::Subject(slots.0.or(slots.1), predicate), None)
        }
    };
    // Fold only closed conditions. A symbolic equality can bind, and
    // an unresolved float can still be NaN (GEN-3c, UNIT-13).
    let closed = Scope {
        parameter: &|_| None,
        ..scope
    };
    if let Some(held) = constant::closed_requirement((owner, used), &closed) {
        return (!held).then_some(Constraint::False);
    }

    let written = constraint_tokens(program, owner, used, nominal, position);
    Some(Constraint::Written(shape, written))
}

/// GEN-3c: the test reads unhinted arithmetic, while a positive
/// equality evaluates its offer at the receiving generic's type.
fn value_constraint(
    (declaration, signature): (&Declaration, &Signature),
    operand: Use,
    expected: &Type,
    equal: bool,
    scope: &Scope,
) -> Option<ValueConstraint> {
    let owner = declaration.owner?;
    let operand = (owner, operand);
    let read = constant::typed(operand, None, scope).ok()?;
    read.value.same(&read.value).filter(|same| *same)?;
    let eligible = equal
        && constant::value_offer_eligible(scope.program, declaration.kind, operand, false, |at| {
            signature.generics.iter().any(|generic| generic.at == at)
        });
    let offered = if eligible {
        match constant::read(operand, Some(expected), scope) {
            Ok(value) if value.same(&value) == Some(true) => Offer::Value(value),
            Err(constant::Fault::Mismatch(_))
                if read.value.key().is_some() && expected.identity().is_some() =>
            {
                Offer::Unavailable
            }
            _ => Offer::Deferred,
        }
    } else {
        Offer::Unavailable
    };
    // With an optional box the subject lifts its nullable payload. A
    // required box instead holds the subject's whole declared type.
    let optional_box = matches!(read.ty(), Some(ty @ Type::Nullable(_)) if ty.is_any_box());
    let tested = subject_value(expected, read.tested_against(expected)?, optional_box);
    Some(ValueConstraint { tested, offered })
}

/// TYPE-8, NUM-2, NUM-5: find the concrete subject value that can equal
/// this operand. Leave symbolic operands for comparison after renaming.
fn subject_value(
    expected: &Type,
    operand: ConstantValue,
    optional_box: bool,
) -> Option<ConstantValue> {
    use ConstantValue as V;
    // UNIT-13: even a box or aggregate containing NaN has a constant
    // identity, but no subject can equal it under language equality.
    if operand.equals(&operand) == Some(false) && operand.key().is_some() {
        return None;
    }
    if expected.is_any_box() || expected.identity().is_none() {
        return Some(operand);
    }
    let subject = constant::non_null(expected);
    let value = match operand {
        V::Boxed(tag, value, false) if value.key().is_some() => {
            let boxed = if optional_box { subject } else { expected };
            match tag.identity() {
                Some(identity) => (Some(identity) == boxed.identity()).then_some(*value)?,
                None => return Some(V::Boxed(tag, value, false)),
            }
        }
        V::Null if !matches!(expected, Type::Nullable(_)) => return None,
        value => value,
    };
    let Type::Scalar(subject @ (Scalar::I64 | Scalar::F64)) = subject else {
        return Some(value);
    };
    // A cast only proposes a candidate. Exact equality rejects rounding
    // and saturation at the i64 bounds.
    #[allow(clippy::cast_possible_truncation)]
    let candidate = match (subject, &value) {
        (Scalar::I64, V::Float(real)) => V::Int(*real as i64),
        (Scalar::F64, V::Int(whole)) => V::Float(*whole as f64),
        _ => return Some(value),
    };
    matches!(
        constant::combined(BinaryOperator::Equal, &candidate, &value),
        V::Bool(true)
    )
    .then_some(candidate)
}

/// UNIT-10: preserve lexical bindings when comparing deferred constraints.
fn constraint_tokens(
    program: &Program,
    owner: OwnerId,
    used: Use,
    nominal: Option<Use>,
    position: impl Fn(Location) -> Option<usize>,
) -> Vec<ConstraintToken> {
    let body = program.body_tree.owner(owner);
    let known_type = nominal.and_then(|used| {
        let ty = &program.written_of(owner, used)?.ty;
        if !comparable_constraint_member(ty) {
            return None;
        }
        ty.identity()?;
        Some((body.origin(used.at).span, ty))
    });
    let nominal = nominal.and_then(|used| walk::name(body, used));
    let mut references: std::collections::HashMap<_, _> = walk::references(body, used)
        .filter_map(|used| {
            let token = walk::name(body, used)?;
            let binding = match program.binding_of(owner, used)? {
                Binding::Local {
                    at,
                    kind: LocalKind::GenericParameter,
                } => ConstraintToken::Generic(position(*at)?),
                Binding::Declarations {
                    module,
                    declarations,
                } => match declarations.as_slice() {
                    [index] if nominal.is_some_and(|nominal| nominal.span == token.span) => {
                        let kind = program.modules[*module].declarations[*index].kind;
                        if matches!(
                            kind,
                            DeclarationKind::Struct
                                | DeclarationKind::Enum
                                | DeclarationKind::NativeType
                        ) {
                            ConstraintToken::Nominal(*module, *index)
                        } else {
                            ConstraintToken::Declaration(*module, declarations.clone())
                        }
                    }
                    _ => ConstraintToken::Declaration(*module, declarations.clone()),
                },
                _ => return None,
            };
            Some((token.span.start, binding))
        })
        .collect();
    let mut written = Vec::new();
    for token in walk::subtree_tokens(body, used) {
        if let Some((span, ty)) = known_type
            && token.span.start >= span.start
            && token.span.end <= span.end
        {
            if token.span.start == span.start {
                written.push(ConstraintToken::KnownType(Box::new(ty.clone())));
            }
            continue;
        }
        written.push(
            references
                .remove(&token.span.start)
                .unwrap_or_else(|| ConstraintToken::Text(token.text.to_string())),
        );
    }
    written
}

/// Unknown types and unresolved reflected packs cannot prove a mismatch.
fn comparable_constraint_member(ty: &Type) -> bool {
    !ty.any_part(
        &|part| matches!(part, Type::Unknown | Type::Hole) || dependent_signature_part(part),
        &|constant| matches!(constant.value, ConstantValue::Unknown),
    )
}

#[cfg(test)]
mod tests {
    use hgl_diagnostics::Location;
    use hgl_source::{SourceMap, Span};

    use super::comparable_constraint_member;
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
        assert!(comparable_constraint_member(&Type::Function(Box::new(
            template.clone()
        ))));
        let file = SourceMap::new().add("part.hgl", "Ps").unwrap();
        template.named_pack = Some(ReflectedPack {
            at: Location::new(file, Span::new(0, 2)),
            name: "Ps".into(),
            bounds: (0, None),
        });
        let reflected = Type::Tuple(vec![Type::Function(Box::new(template))]);
        assert!(!comparable_constraint_member(&reflected));
    }
}
