//! What a call of core's `map` or `reduce` gives its callback: the callback
//! itself, the argument each of its parameters takes, and whether the map
//! gives that argument whole or an entry to each child (CTRL-7, MAP-2, MAP-7).
//! Data about a checked call, with no reader: the typing pass ([`super`])
//! and the later stages ask it alike.

use crate::FunctionParameter;
use crate::hir::{Argument as CallArgument, Callee, Expr, ExprKind, PackKey};
use crate::program::{DeclarationKind, Program, Role};
use crate::types::{Detail, Signature, Type};

/// The checked static callback of a core `map` or `reduce` (CTRL-7).
pub(crate) fn collection_callback<'p, 'a>(
    program: &'p Program,
    (module, declaration): (usize, usize),
    arguments: &'a [CallArgument],
    name: &str,
) -> Option<(&'p Signature, &'a Expr, &'a Callee)> {
    if Some(module) != program.core() {
        return None;
    }
    let owner = &program.modules[module];
    let declared = &owner.declarations[declaration];
    if declared.name != name {
        return None;
    }
    let Detail::Callable(signature) = &owner.details[declaration] else {
        return None;
    };
    let slot = signature
        .parameters
        .iter()
        .position(|item| item.name == "f")?;
    let callback = &arguments
        .iter()
        .find(|arg| arg.parameter == Some(slot))?
        .value;
    let ExprKind::StaticCallable(target) = &callback.kind else {
        return None;
    };
    Some((signature, callback, target))
}

/// Find the checked static callback of a native core map or reduce (CTRL-7).
pub(crate) fn native_collection_callback<'p, 'a>(
    program: &'p Program,
    callee: &Callee,
    arguments: &'a [CallArgument],
    name: &str,
) -> Option<(&'p Signature, &'a Expr, &'a Callee)> {
    let (module, declaration) = callee.declaration()?;
    if !matches!(
        program.modules[module].declarations[declaration].kind,
        DeclarationKind::NativeCandidate(Role::Temporal, _)
    ) {
        return None;
    }
    collection_callback(program, (module, declaration), arguments, name)
}

/// One ordinary parameter of a `map`'s callback, and what the call gives it.
pub(crate) struct MapBinding<'p, 'a> {
    /// Its position among the callback type's parameters.
    pub parameter: usize,
    /// The parameter itself.
    pub item: &'p FunctionParameter,
    /// The argument of its pack key, with its place in the written list.
    pub given: Option<(usize, &'a CallArgument)>,
}

impl MapBinding<'_, '_> {
    /// Whether the parameter is a `const` one (FN-1).
    pub(crate) fn is_constant(&self) -> bool {
        self.item
            .declared()
            .is_some_and(|declared| declared.constant)
    }

    /// The child's argument for a `const` parameter that is given one: the
    /// written value whole, with its place in the written list.
    pub(crate) fn configuration(&self) -> Option<(usize, CallArgument)> {
        let (source, argument) = self.given.filter(|_| self.is_constant())?;
        Some((
            source,
            CallArgument {
                parameter: Some(self.parameter),
                pack: None,
                value: argument.value.clone(),
            },
        ))
    }
}

/// MAP-2: bind the dependent pack of a call of `map` to its callback's
/// ordinary `parameters`. The same keys select fixed and dynamic children.
pub(crate) fn map_bindings<'p, 'a>(
    map: &Signature,
    parameters: &'p [FunctionParameter],
    arguments: &'a [CallArgument],
) -> Option<Vec<MapBinding<'p, 'a>>> {
    let pack = map.parameters.iter().position(|item| item.name == "args")?;
    let ordinary = parameters.iter().enumerate().filter(|(_, item)| {
        item.declared()
            .is_none_or(|declared| !declared.configuration)
    });
    Some(
        ordinary
            .enumerate()
            .map(|(ordinal, (parameter, item))| {
                let key = item.name().map_or(PackKey::Position(ordinal), |name| {
                    PackKey::Name(name.to_string())
                });
                let given = arguments.iter().enumerate().find(|(_, argument)| {
                    argument.parameter == Some(pack) && argument.pack.as_ref() == Some(&key)
                });
                MapBinding {
                    parameter,
                    item,
                    given,
                }
            })
            .collect(),
    )
}

/// MAP-7: the callback and its argument bindings for a fixed-size core map.
pub(crate) fn fixed_map_bindings<'a>(
    program: &Program,
    callee: &Callee,
    arguments: &'a [CallArgument],
) -> Option<(&'a Callee, Vec<MapBinding<'a, 'a>>)> {
    let (module, declaration) = callee.declaration()?;
    if !matches!(
        program.modules[module].declarations[declaration].kind,
        DeclarationKind::Implementation(Role::Temporal, _)
    ) {
        return None;
    }
    let (signature, callback, target) =
        collection_callback(program, (module, declaration), arguments, "map")?;
    let parameters = match (target, &callback.ty) {
        (Callee::Anonymous(function), _) => &function.template.parameters,
        (_, Type::Function(function)) => &function.parameters,
        _ => return None,
    };
    Some((target, map_bindings(signature, parameters, arguments)?))
}

/// MAP-2: whether a callback's parameter takes the given connection.
/// TYPE-14: remove omission markers before checking for ordinary widening.
pub(crate) fn takes(ty: &Type, given: &Type) -> bool {
    let (ty, given) = (ty.omission_removed(), given.omission_removed());
    ty == given || matches!(ty, Type::Nullable(payload) if payload.as_ref() == given)
}

/// MAP-2: "A `set<K>` for a parameter that is a K or an `atomic<K>` is split
/// too". The type that a child reads its member as, where `ty` is one of these
/// or the `T?` of one. TYPE-25: the member has none of the parts of its key.
pub(crate) fn set_member(ty: &Type, key: &Type) -> Option<Type> {
    let member = key.without_key_parts();
    let whole = Type::atomic(member.clone());
    [member, whole].into_iter().find(|given| takes(ty, given))
}

/// MAP-2: whether a map splits `given` for a callback's parameter of type `ty`, so that
/// each child has an entry of its own. A type that is still generic is not judged.
pub(crate) fn splits(ty: &Type, given: &Type) -> bool {
    !takes(ty, given)
        && match given {
            Type::Dict { value: entry, .. } | Type::List { element: entry, .. } => takes(ty, entry),
            Type::Set(member) => set_member(ty, member).is_some(),
            _ => false,
        }
}
