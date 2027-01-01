//! What a call gives what it does not write, as the language says it:
//! the default or the null a parameter left out takes, and a field's
//! default (UNIT-7, UNIT-8, TYPE-5), with the calls of core's ordered
//! reduction (RED-5) and keyed map (MAP-1) bound to their callbacks.
//! Part of the analyser's output: the monomorphisation pass
//! ([`crate::monomorphise`]) finds the instances these ask for, and a
//! transpiler writes each call with them (`hgl_lower::calls`).

use crate::const_inputs::{collection_callback, map_bindings};
use crate::instance::{DefaultInputs, InstanceDefaults, InstanceReads};
pub use crate::layout_queries::fields_of;
use crate::values::FieldDefaultInstances;
use crate::values::FieldDefaults;
use crate::values::omission_removed;
use std::borrow::Cow;
use std::ops::Deref;

use crate::hir::{
    Argument, Body, Callee, DefaultExpr, Expr, ExprKind, Form, Local, Value, ValueCategory,
};
use crate::{
    Argument as GenericArgument, ConstantValue, DeclarationKind, Detail, FieldRef,
    FunctionParameter, LocalKind, Parameter, Program, Role, Signature, Type,
};
use hgl_diagnostics::Location;

/// The evaluated arguments of a call in written order, keeping their
/// positions in the analysed argument list (EXPR-2). A function
/// argument is a compile-time binding and has no runtime value (FN-17).
/// Values supplied in configuration braces (FN-18, EXPR-10) use the
/// same parameter slots and keep their place in that order.
pub fn runtime_arguments(arguments: &[Argument]) -> impl Iterator<Item = (usize, &Argument)> {
    arguments
        .iter()
        .enumerate()
        .filter(|(_, argument)| !matches!(argument.value.kind, ExprKind::StaticCallable(_)))
}

/// GEN-6d, FN-17: the physical result of a candidate and the types to
/// construct, inside out, to deliver the checked call's result. Keep the
/// call intact for ERR-7 and for callers synthesized by MAP-1 and RED-5.
/// A direct call already typed with the candidate's result needs no steps.
pub fn result_steps<'a>(
    program: &Program,
    callee: &Callee,
    promised: &'a Type,
) -> (&'a Type, Vec<&'a Type>) {
    let mut steps = Vec::new();
    if matches!(promised, Type::Nullable(_) | Type::Result { .. })
        && let Some(actual) = program.candidate_result(callee)
        && actual != *promised
    {
        let mut inner = promised;
        if let Type::Nullable(payload) = inner {
            steps.push(inner);
            inner = payload;
        }
        if *inner != actual
            && let Type::Result { value, error } = inner
            && **error == Type::Error
        {
            steps.push(inner);
            inner = value;
            if *inner != actual
                && let Type::Nullable(payload) = inner
            {
                steps.push(inner);
                inner = payload;
            }
        }
        if *inner == actual {
            steps.reverse();
            return (inner, steps);
        }
        steps.clear();
    }
    (promised, steps)
}

/// Find the checked static callback of a native core map or reduce (CTRL-7).
pub(crate) fn native_collection_callback<'p, 'a>(
    program: &'p Program,
    callee: &Callee,
    arguments: &'a [Argument],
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

/// A reduction and its combiner (RED-2 through RED-5). One over a list or a set is
/// grouped from the left. One over a dictionary is a tree in any grouping.
pub struct OrderedReduction {
    /// Source position of the collection.
    pub items: usize,
    /// Source position of the required ordered seed or optional tree identity.
    pub zero: Option<usize>,
    /// A tree starts from the first member, including a nullable list gap.
    pub tree: bool,
    /// Only a nullable parameter over a nonnullable element receives gaps.
    pub gaps_as_null: bool,
    /// Whether the seed is a `T` where the accumulator is a `T?` (TYPE-14),
    /// so that the seed is widened before it enters the child.
    pub seed_widened: bool,
    /// A call of `f` with the accumulator and member as two connection locals.
    pub combiner: Expr,
}

/// Bind the native list and set candidates whose combiner can run as a left fold, and
/// that of a dictionary's values.
pub fn ordered_list_reduction(program: &Program, value: &Expr) -> Option<OrderedReduction> {
    let ExprKind::Call {
        callee, arguments, ..
    } = &value.kind
    else {
        return None;
    };
    let found = native_collection_callback(program, callee, arguments, "reduce")?;
    let Folded {
        items,
        zero,
        tree,
        callback,
        target,
        parameters: [accumulator, member],
    } = folded(found, arguments)?;
    // RED-2: inspect the actual collection. The nullable tree may bind its
    // collection as C to preserve fixed extents during selection (RED-3).
    let collection = arguments[items].value.ty.omission_removed();
    let lifted = takes_values(program, target)?;
    let gaps_as_null = match collection {
        Type::List {
            element,
            size: None,
        } => {
            let gaps = matches!(member.ty().omission_removed(), Type::Nullable(t) if t == element);
            // The exact-member list tree needs a different rule for absent subtrees.
            if (tree && !gaps) || (!tree && zero.is_none()) {
                return None;
            }
            gaps
        }
        // RED-4, RED-7: selection already required both laws. A set has
        // no gaps. Regroup only value callbacks, which have no step state.
        Type::Set(element) if tree && lifted && matches!(**element, Type::Scalar(_)) => false,
        // A key without a value is passed over, as is any member that is not valid (RED-2).
        Type::Dict { .. } if tree => false,
        _ => return None,
    };
    Some(OrderedReduction {
        items,
        zero,
        tree,
        gaps_as_null,
        seed_widened: zero.is_some_and(|index| widens(&arguments[index].value.ty, accumulator)),
        combiner: combiner(value, callback, (target, lifted), [accumulator, member]),
    })
}

/// What a call of any candidate of `reduce` gives it.
struct Folded<'a> {
    /// See [`OrderedReduction`] for these three.
    items: usize,
    zero: Option<usize>,
    tree: bool,
    /// The argument that gives the function, and the function.
    callback: &'a Expr,
    target: &'a Callee,
    /// What is accumulated, and a member, as the function takes them.
    parameters: [&'a FunctionParameter; 2],
}

/// Reads a call with `arguments` by the signature, the callback and its target that
/// [`collection_callback`] found.
fn folded<'a>(
    (signature, callback, target): (&Signature, &'a Expr, &'a Callee),
    arguments: &[Argument],
) -> Option<Folded<'a>> {
    let [_, _, zero] = signature.parameters.as_slice() else {
        return None;
    };
    let argument = |slot| {
        arguments
            .iter()
            .position(|argument| argument.parameter == Some(slot))
    };
    let Type::Function(function) = &callback.ty else {
        return None;
    };
    let [accumulator, member] = function.parameters.as_slice() else {
        return None;
    };
    Some(Folded {
        items: argument(1)?,
        zero: argument(2),
        tree: matches!(zero.ty, Type::Nullable(_)),
        callback,
        target,
        parameters: [accumulator, member],
    })
}

/// TYPE-14: whether a seed of `seed` is a `T` where the accumulator is a `T?`.
fn widens(seed: &Type, accumulator: &FunctionParameter) -> bool {
    !matches!(seed, Type::Nullable(_))
        && matches!(accumulator.ty().omission_removed(), Type::Nullable(t) if t.as_ref() == seed)
}

/// The call of `target`, the function that `callback` gives to the reduction `value`, with
/// the accumulator and a member as connections.
fn combiner(
    value: &Expr,
    callback: &Expr,
    (target, lifted): (&Callee, bool),
    parameters: [&FunctionParameter; 2],
) -> Expr {
    let parameters = parameters
        .into_iter()
        .enumerate()
        .map(|(position, parameter)| Argument {
            parameter: Some(position),
            pack: None,
            value: Expr {
                kind: ExprKind::Local(position),
                ty: parameter.ty().clone(),
                at: callback.at,
                category: ValueCategory::Connection,
                widened: false,
            },
        })
        .collect();
    Expr {
        kind: ExprKind::Call {
            callee: target.clone(),
            arguments: parameters,
            form: Form::Named,
            text: None,
            braced: Vec::new(),
            lifted,
        },
        ty: value.ty.clone(),
        at: callback.at,
        category: ValueCategory::Connection,
        widened: false,
    }
}

/// RED-3, RED-5: a call of core's own fold over a list of a fixed size, whose function
/// takes the members as they are. Core writes these in HGL, so a target can run that body.
/// One that does not write all of it finds here what the body folds with. `None` for a
/// function that takes every position, one without a value as null (RED-2).
pub fn fixed_list_reduction(program: &Program, value: &Expr) -> Option<OrderedReduction> {
    let ExprKind::Call {
        callee, arguments, ..
    } = &value.kind
    else {
        return None;
    };
    let (module, declaration) = callee.declaration()?;
    if !matches!(
        program.modules[module].declarations[declaration].kind,
        DeclarationKind::Implementation(Role::Temporal, _)
    ) {
        return None;
    }
    let found = collection_callback(program, (module, declaration), arguments, "reduce")?;
    let Folded {
        items,
        zero,
        tree,
        callback,
        target,
        parameters,
    } = folded(found, arguments)?;
    let Type::List {
        element,
        size: Some(_),
    } = &arguments[items].value.ty
    else {
        return None;
    };
    if parameters[1].ty() != &**element {
        return None;
    }
    Some(OrderedReduction {
        items,
        zero,
        tree,
        gaps_as_null: false,
        seed_widened: false,
        combiner: combiner(
            value,
            callback,
            (target, takes_values(program, target)?),
            parameters,
        ),
    })
}

/// FN-6: whether `target`, the function of a reduction, is one of ordinary values, which a
/// step lifts.
fn takes_values(program: &Program, target: &Callee) -> Option<bool> {
    if let Callee::Anonymous(function) = target {
        return Some(function.template.value);
    }
    let (module, declaration) = target.declaration()?;
    let kind = program.modules[module].declarations[declaration].kind;
    Some(kind.role() == Some(Role::Value))
}

/// A checked map over split dictionaries and sets, or growing lists (MAP-1, MAP-2).
pub struct KeyedMap<'e> {
    /// Whether the map gives a result. MAP-10: "Where `f` gives no result,
    /// `map` gives none".
    pub has_result: bool,
    /// Whether the children are by position over a growing list (MAP-6), not
    /// by key over dictionaries and sets (MAP-5). A positional map has no key set.
    pub positional: bool,
    /// The written lifecycle key set, if one is supplied (MAP-5).
    pub keys: Option<usize>,
    /// The written join option. An omitted option takes the inner join (MAP-5).
    pub join: Option<usize>,
    /// The callback as the checked call names it. It lives as long as that
    /// call; [`Self::callback`] holds a copy.
    pub target: &'e Callee,
    /// The callback applied to this child's bindings. A function given whole
    /// (MAP-2, FN-17) is an argument with no source, after the others.
    pub callback: Expr,
    /// Each bound argument's source, in the callback call's argument order. The
    /// `path` of a service and the options of a mesh follow with none.
    pub inputs: Vec<KeyedMapInput>,
    /// MAP-2, TIME-10: written positions passed whole to a ref parameter.
    pub whole_refs: Vec<usize>,
}

/// How a checked map argument is delivered to one child.
#[derive(Clone, Copy)]
pub enum KeyedMapInput {
    /// The key, or the position, that the engine publishes when the child
    /// starts (MAP-9).
    Key,
    /// The entry of this child in the written dictionary or list argument, or
    /// the member that the written set holds under the child's key.
    Split(usize),
    /// The entire connection supplied by the written argument.
    Whole(usize),
    /// A value passed to a compile-time parameter.
    Configuration(usize),
}

/// A checked keyed map form whose callback cannot be bound by this adapter.
pub enum KeyedMapProblem {
    /// The key is a connection, but this callback takes a constant.
    ConstantKey(Location),
    /// A dependent argument supplies a function to an anonymous child, which
    /// has no instance to take it.
    FunctionArgument(Location),
    /// A dependent argument is a function that the checker still defers, so it
    /// is not known here which one the child is given.
    DeferredFunction(Location),
}

// MAP-4: an untyped graph local has no result place to reveal the
// collection. A known split dictionary argument can still identify it.
fn deferred_map_splits_dictionary(
    arguments: &[Argument],
    parameters: &[crate::FunctionParameter],
) -> bool {
    let split = |argument: &Argument| match &argument.value.ty {
        Type::Dict { value, .. } | Type::List { element: value, .. }
            if parameters
                .iter()
                .any(|parameter| parameter.ty() == value.as_ref())
                && parameters
                    .iter()
                    .all(|parameter| parameter.ty() != &argument.value.ty) =>
        {
            Some(matches!(argument.value.ty, Type::Dict { .. }))
        }
        Type::Set(member)
            if parameters
                .iter()
                .any(|parameter| set_member(parameter.ty(), member).is_some())
                && parameters
                    .iter()
                    .all(|parameter| !takes(parameter.ty(), &argument.value.ty)) =>
        {
            Some(true)
        }
        _ => None,
    };
    arguments.iter().filter_map(split).reduce(|a, b| a && b) == Some(true)
}

/// MAP-2: whether a callback's parameter takes the given connection.
/// TYPE-14: remove omission markers before checking for ordinary widening.
fn takes(ty: &Type, given: &Type) -> bool {
    let (ty, given) = (ty.omission_removed(), given.omission_removed());
    ty == given || matches!(ty, Type::Nullable(payload) if payload.as_ref() == given)
}

/// MAP-2: "A `set<K>` for a parameter that is a K or an `atomic<K>` is split
/// too". The type that a child reads its member as, where `ty` is one of these
/// or the `T?` of one. TYPE-25: the member has none of the parts of its key.
fn set_member(ty: &Type, key: &Type) -> Option<Type> {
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

/// MAP-2, MAP-7: the inputs of an anonymous fixed-position callback.
pub(crate) struct FixedInputs<'a> {
    /// The anonymous function supplied to core's map.
    pub function: &'a crate::hir::AnonymousFunction,
    /// Each child parameter and how its argument reaches the child.
    pub inputs: Vec<(usize, KeyedMapInput)>,
}

/// GEN-39g.1: fixed-size map is written in HGL. Follow the choice made by
/// core's at_position. The position key has no source argument.
pub(crate) fn fixed_map_inputs<'a>(program: &Program, expr: &'a Expr) -> Option<FixedInputs<'a>> {
    let ExprKind::Call {
        callee, arguments, ..
    } = &expr.kind
    else {
        return None;
    };
    let (Callee::Anonymous(function), bindings) =
        crate::values::fixed_map_bindings(program, callee, arguments)?
    else {
        return None;
    };
    let mut inputs = Vec::new();
    for binding in bindings {
        let item = binding.item;
        let Some((source, arg)) = binding.given else {
            continue;
        };
        let input = if takes(item.ty(), &arg.value.ty) {
            KeyedMapInput::Whole(source)
        } else if let Type::List {
            element,
            size: Some(_),
        } = &arg.value.ty
            && takes(item.ty(), element)
        {
            KeyedMapInput::Split(source)
        } else {
            continue;
        };
        inputs.push((binding.parameter, input));
    }
    Some(FixedInputs { function, inputs })
}

/// Bind the checked dependent pack to the selected callback's own slots.
/// A missing callback argument stays omitted, so it keeps its own default.
pub fn keyed_map_call<'e>(
    program: &Program,
    value: &'e Expr,
) -> Option<Result<KeyedMap<'e>, KeyedMapProblem>> {
    let ExprKind::Call {
        callee, arguments, ..
    } = &value.kind
    else {
        return None;
    };
    if let Callee::DeferredOperator(call) = callee
        && Some(call.identity.module) == program.core()
        && program.modules[call.identity.module].declarations[call.identity.declaration].name
            == "map"
        && arguments
            .iter()
            .any(|argument| matches!(argument.value.kind, ExprKind::Unread))
        && let Some((callback, function)) = arguments.iter().find_map(|argument| {
            let Type::Function(function) = &argument.value.ty else {
                return None;
            };
            function
                .parameters
                .iter()
                .any(|parameter| matches!(parameter.ty(), Type::Function(_)))
                .then_some((argument, function))
        })
        && (matches!(call.expected, Some(Type::Dict { .. }))
            || matches!(call.expected, None | Some(Type::Unknown))
                && deferred_map_splits_dictionary(arguments, &function.parameters))
    {
        // The checker can defer a forwarded function argument before the
        // native candidate and its dependent pack slots are recorded.
        return Some(Err(KeyedMapProblem::DeferredFunction(callback.value.at)));
    }
    let found = native_collection_callback(program, callee, arguments, "map")?;
    bound_map(program, value, found, false)
}

/// MAP-2, MAP-7: the same for a call of core's own map over lists of a fixed size. Core
/// writes that in HGL, so a target can run its body. One that does not write all of it
/// finds here what the body gives each position. `None` too where the callback cannot be
/// bound here: the body says so.
pub fn fixed_map_call<'e>(program: &Program, value: &'e Expr) -> Option<KeyedMap<'e>> {
    let ExprKind::Call {
        callee, arguments, ..
    } = &value.kind
    else {
        return None;
    };
    let (module, declaration) = callee.declaration()?;
    if !matches!(
        program.modules[module].declarations[declaration].kind,
        DeclarationKind::Implementation(Role::Temporal, _)
    ) {
        return None;
    }
    let found = collection_callback(program, (module, declaration), arguments, "map")?;
    bound_map(program, value, found, true)?.ok()
}

/// Binds the call `value` of a candidate of `map`, whose signature, callback and callback's
/// target are `found`. `fixed` says whether it splits lists of a fixed size, or what comes
/// and goes.
fn bound_map<'e>(
    program: &Program,
    value: &'e Expr,
    (signature, callback, target): (&Signature, &'e Expr, &'e Callee),
    fixed: bool,
) -> Option<Result<KeyedMap<'e>, KeyedMapProblem>> {
    let ExprKind::Call {
        callee, arguments, ..
    } = &value.kind
    else {
        return None;
    };
    let position = |name: &str| {
        signature
            .parameters
            .iter()
            .position(|item| item.name == name)
    };
    // MAP-1: only the keyed candidate has `keys`.
    let keys_parameter = position("keys");
    let join_parameter = position("join")?;
    let pack_parameter = position("args")?;
    let selected = signature
        .generics
        .iter()
        .position(|item| item.name == "key")?;
    let GenericArgument::Constant(selected) = callee.generics().get(selected)? else {
        return None;
    };
    let ConstantValue::Str(key_name) = &selected.value else {
        return None;
    };
    let Type::Function(function) = &callback.ty else {
        return None;
    };
    let lifted = match target {
        Callee::Anonymous(function) => function.template.value,
        _ => {
            let (module, declaration) = target.declaration()?;
            program.modules[module].declarations[declaration]
                .kind
                .role()
                == Some(Role::Value)
        }
    };
    let keys = arguments.iter().position(|arg| {
        keys_parameter.is_some()
            && arg.parameter == keys_parameter
            && !matches!(arg.value.kind, ExprKind::Literal(Value::Null))
    });
    let join = arguments
        .iter()
        .position(|arg| arg.parameter == Some(join_parameter));
    let supplied: Vec<_> = arguments
        .iter()
        .enumerate()
        .filter(|(_, arg)| arg.parameter == Some(pack_parameter))
        .collect();
    // FN-14, FN-17: an anonymous child has no instance to put a function in.
    if let Some((_, argument)) = supplied.iter().find(|(_, argument)| {
        matches!(argument.value.ty, Type::Function(_))
            && (matches!(target, Callee::Anonymous(_))
                || !matches!(argument.value.kind, ExprKind::StaticCallable(_)))
    }) {
        let at = argument.value.at;
        return Some(Err(if matches!(target, Callee::Anonymous(_)) {
            KeyedMapProblem::FunctionArgument(at)
        } else {
            KeyedMapProblem::DeferredFunction(at)
        }));
    }
    let bindings = map_bindings(signature, &function.parameters, arguments)?;
    // MAP-4: the selected result carries the key type of what is split.
    // MAP-1: a growing list result is by position, which has no key type.
    // MAP-10: a map with no result has the key type of its first split.
    let has_result = signature.result.is_some();
    let (key, result) = match (&value.ty, keys_parameter) {
        (Type::Dict { key, value }, Some(_)) if has_result => (Some(key.as_ref()), value.as_ref()),
        (Type::List { element, size }, None) if has_result && size.is_some() == fixed => {
            (None, element.as_ref())
        }
        (none, Some(_)) if !has_result => {
            let key = bindings.iter().find_map(|binding| {
                let item = binding.item;
                if item.name() == Some(key_name.as_str()) || binding.is_constant() {
                    return None;
                }
                let whole = &binding.given?.1.value.ty;
                match whole {
                    Type::Dict { key, value }
                        if !takes(item.ty(), whole) && takes(item.ty(), value) =>
                    {
                        Some(key.as_ref())
                    }
                    Type::Set(member)
                        if !takes(item.ty(), whole) && set_member(item.ty(), member).is_some() =>
                    {
                        Some(member.as_ref())
                    }
                    _ => None,
                }
            })?;
            (Some(key), none)
        }
        (none, None) if !has_result => (None, none),
        _ => return None,
    };
    let mut inputs = Vec::new();
    let mut bound = Vec::new();
    // MAP-2: the functions given whole, each with the values it carries.
    let mut functions: Vec<(usize, usize)> = Vec::new();
    let mut matched = 0;
    let mut splits = 0;
    let mut whole_refs = Vec::new();
    for binding in bindings {
        let item = binding.item;
        // TYPE-12, TYPE-14: a struct's fields can say that a `?` marks omission.
        let ty = omission_removed(program, item.ty());
        let name = item.name();
        let mut widened = None;
        let input = if name == Some(key_name.as_str()) {
            if binding.is_constant() {
                return Some(Err(KeyedMapProblem::ConstantKey(callback.at)));
            }
            KeyedMapInput::Key
        } else {
            let Some((source, arg)) = binding.given else {
                continue;
            };
            matched += 1;
            if matches!(arg.value.kind, ExprKind::StaticCallable(_)) {
                functions.push((binding.parameter, source));
                continue;
            }
            if let Some((source, argument)) = binding.configuration() {
                inputs.push(KeyedMapInput::Configuration(source));
                bound.push(argument);
                continue;
            }
            let of_set;
            let member = match (&arg.value.ty, key) {
                (Type::Dict { key: actual, value }, Some(key)) if actual.as_ref() == key => {
                    Some(value.as_ref())
                }
                (Type::Set(actual), Some(key)) if actual.as_ref() == key => {
                    of_set = set_member(ty, key);
                    of_set.as_ref()
                }
                // MAP-6, MAP-7: a list is split by position.
                (Type::List { element, size }, None) if size.is_some() == fixed => {
                    Some(element.as_ref())
                }
                _ => None,
            };
            // MAP-2: "A parameter of `T?` also takes a `T` whole, and
            // splits a `dict<K, T>`, a `list<T>`". A non-ordinary
            // `T?` binds as `T`; only an ordinary `T` widens (TYPE-14).
            let whole = omission_removed(program, &arg.value.ty);
            let member = member.map(|member| omission_removed(program, member));
            if whole == ty {
                KeyedMapInput::Whole(source)
            } else if member == Some(ty) {
                splits += 1;
                KeyedMapInput::Split(source)
            } else if takes(ty, whole) {
                widened = Some(whole.clone());
                KeyedMapInput::Whole(source)
            } else {
                let member = member.filter(|member| takes(ty, member))?;
                widened = Some(member.clone());
                splits += 1;
                KeyedMapInput::Split(source)
            }
        };
        if let KeyedMapInput::Whole(source) = input
            && item.declared().is_some_and(|parameter| parameter.reference)
        {
            whole_refs.push(source);
        }
        let local = inputs.len();
        inputs.push(input);
        bound.push(Argument {
            parameter: Some(binding.parameter),
            pack: None,
            value: Expr {
                kind: ExprKind::Local(local),
                widened: widened.is_some(),
                ty: widened.unwrap_or_else(|| ty.clone()),
                at: callback.at,
                category: ValueCategory::Connection,
            },
        });
    }
    // FN-14, FN-17: the map's call holds what a function carries right after
    // it. Each child is given the same values, in the parameters that its
    // instance adds after its own, in the order of the functions.
    if !functions.is_empty() {
        let (module, declaration) = target.declaration()?;
        let Detail::Callable(own) = &program.modules[module].details[declaration] else {
            return None;
        };
        let carried = functions.iter().flat_map(|(_, source)| {
            let after = arguments.iter().enumerate().skip(source + 1);
            after.take_while(|(_, arg)| {
                (arg.parameter).is_some_and(|slot| slot >= signature.parameters.len())
            })
        });
        for (hidden, (source, arg)) in carried.enumerate() {
            let value = if arg.value.is_connection() {
                let local = inputs.len();
                inputs.push(KeyedMapInput::Whole(source));
                Expr {
                    kind: ExprKind::Local(local),
                    at: callback.at,
                    ..arg.value.clone()
                }
            } else {
                inputs.push(KeyedMapInput::Configuration(source));
                arg.value.clone()
            };
            bound.push(Argument {
                parameter: Some(own.parameters.len() + hidden),
                pack: None,
                value,
            });
        }
    }
    // SVC-3a items 2 and 3: each child's call is a client, with the
    // options the service was given with. The `timeout` is evaluated where
    // the service is given, as an argument of its own of the map's call.
    // MESH-1.5: each child's call of a mesh is an ask with the options that the
    // mesh was given with. They come after the arguments that `inputs` has a
    // source for, and are values of the graph around the map.
    let mut callee = target.clone();
    if let Some((module, declaration)) = target.declaration()
        && let Detail::Callable(own) = &program.modules[module].details[declaration]
    {
        let mesh = program.modules[module].declarations[declaration].kind == DeclarationKind::Mesh;
        for option in callee.take_service_options(own) {
            let handed = arguments
                .iter()
                .position(|argument| argument.parameter == Some(signature.parameters.len()));
            if own.parameters[option.parameter?].name != crate::program::INTERFACE_PATH && !mesh {
                inputs.push(KeyedMapInput::Configuration(handed?));
            }
            bound.push(option);
        }
    }
    // A function is no input of a child: it follows those that `inputs` has a
    // source for, and the `path` and options of a service or a mesh.
    bound.extend(functions.into_iter().map(|(parameter, source)| Argument {
        parameter: Some(parameter),
        pack: None,
        value: arguments[source].value.clone(),
    }));
    // MAP-3, MAP-6: keep every split in parameter order for the length join.
    if splits == 0 || supplied.len() != matched {
        return None;
    }
    let callback = Expr {
        kind: ExprKind::Call {
            callee,
            arguments: bound,
            form: Form::Named,
            text: None,
            braced: Vec::new(),
            lifted,
        },
        ty: result.clone(),
        at: callback.at,
        category: ValueCategory::Connection,
        widened: false,
    };
    Some(Ok(KeyedMap {
        has_result,
        positional: key.is_none(),
        keys,
        join,
        target,
        callback,
        inputs,
        whole_refs,
    }))
}

/// What a call that leaves a parameter out gives it (UNIT-8).
pub enum LeftOut<'p> {
    /// Its default, in the declaration’s enclosing scope (UNIT-7).
    Default(DefaultValue<'p>),
    /// `null`. UNIT-8: "A parameter whose type is written `T?` needs no
    /// default to be omitted: it is taken to have a default of `null`".
    Null,
}

/// A checked default, with the arguments to its enclosing declaration in place.
pub enum DefaultValue<'p> {
    /// The original checked expression.
    Declared(&'p DefaultExpr),
    /// An expression specialized for this call (GEN-6, UNIT-7).
    Specialized(Box<DefaultExpr>),
}

impl Deref for DefaultValue<'_> {
    type Target = Expr;

    fn deref(&self) -> &Expr {
        &self.checked().value
    }
}

impl DefaultValue<'_> {
    /// The expression and its local bindings as an isolated body (UNIT-7).
    pub fn body(&self) -> Body {
        self.checked().clone().into_body()
    }

    /// TYPE-10, GEN-5d: a default that is a list of a fixed size, where
    /// `parameter` is declared a `list<T>` or a `list<T>?`, gives it its
    /// entries in order. That is the list `[for entry in default: entry]`
    /// makes (EXPR-17), of the type the parameter has.
    fn taken_by(self, parameter: &Parameter) -> Self {
        let expected = parameter.ty.omission_removed();
        let (expected, widened) = match expected {
            Type::Nullable(payload) => (&**payload, true),
            _ => (expected, false),
        };
        let Type::List {
            element,
            size: Some(size),
        } = &self.ty
        else {
            return self;
        };
        if !matches!(expected, Type::List { size: None, .. })
            || matches!(size.value, ConstantValue::Unbounded)
        {
            return self;
        }
        let element = (**element).clone();
        let mut default = self.checked().clone();
        let at = default.value.at;
        let entry = default.locals.len();
        default.locals.push(Local {
            name: "entry".to_string(),
            at,
            kind: LocalKind::Iteration,
            ty: element.clone(),
            category: ValueCategory::Value,
            holds: None,
        });
        default.value = Expr {
            at,
            category: default.value.category,
            widened,
            ty: Type::List {
                element: Box::new(element.clone()),
                size: None,
            },
            kind: ExprKind::ListComprehension {
                composition: false,
                names: vec![entry],
                sequence: Box::new(default.value),
                entry: Box::new(Expr {
                    kind: ExprKind::Local(entry),
                    ty: element,
                    at,
                    category: ValueCategory::Value,
                    widened: false,
                }),
                ordinary_size: None,
                collection_size: None,
            },
        };
        Self::Specialized(Box::new(default))
    }

    /// TYPE-5, TYPE-4: this default as a field of type `ty` takes it: an empty
    /// collection, which its declaration may leave untyped, has the field's.
    pub fn of_field(self, ty: &Type) -> Self {
        let empty = match &self.checked().value.kind {
            ExprKind::Sequence(entries) => entries.is_empty(),
            ExprKind::Pairs(entries) => entries.is_empty(),
            _ => false,
        };
        if !empty {
            return self;
        }
        let mut default = self.checked().clone();
        let mut held = ty;
        while let Type::Nullable(inner) | Type::Atomic(inner) = held {
            held = inner;
        }
        default.value.ty = held.clone();
        Self::Specialized(Box::new(default))
    }

    fn checked(&self) -> &DefaultExpr {
        match self {
            Self::Declared(default) => default,
            Self::Specialized(default) => default,
        }
    }
}

/// What a call gives parameter `index` when it leaves it out (UNIT-8).
/// A named `callee` may declare a default. A `T?` parameter without a
/// declared default is given `null`, including in an anonymous function.
pub fn left_out<'p>(
    program: &'p Program,
    callee: &Callee,
    index: usize,
    parameter: &Parameter,
) -> Option<LeftOut<'p>> {
    left_out_with_parameter(program, callee, index, parameter).1
}

/// FN-6, FN-11: a lifted call also needs the selected parameter type to
/// hold the configuration value or admit a connection's fallback.
pub fn left_out_with_parameter<'p, 'a>(
    program: &'p Program,
    callee: &Callee,
    index: usize,
    parameter: &'a Parameter,
) -> (Cow<'a, Parameter>, Option<LeftOut<'p>>) {
    // GEN-6g, GEN-10d, EXPR-5: a pack's generic slot is a placeholder.
    // Apply its bound types before admitting and typing the default.
    let parameter = if !callee.generics().is_empty()
        && crate::type_facts::mentions_any(&parameter.ty)
        && let Some((module, declaration)) = callee.declaration()
        && let Some(Detail::Callable(signature)) = program.modules[module].details.get(declaration)
    {
        let arguments: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(callee.generics())
            .collect();
        let packs = crate::pack_types::PackTypes::new(&signature.generics, callee.type_packs());
        Cow::Owned(crate::values::applied_parameter(
            program, parameter, &arguments, &packs,
        ))
    } else {
        // Borrow a parameter that the caller already specialized.
        Cow::Borrowed(parameter)
    };
    let omitted = default_for_parameter(program, callee, index, &parameter);
    (parameter, omitted)
}

/// The default that the callable `owner` declares for parameter `index`.
fn declared_default(
    program: &Program,
    (module, declaration): (usize, usize),
    index: usize,
) -> Option<&DefaultExpr> {
    let defaults = program.modules[module].defaults.get(declaration)?;
    defaults.get(index)?.as_ref()
}

/// True where the default that the callable `owner` declares for parameter
/// `index` names a generic parameter of `owner` (UNIT-8, GEN-2). It has a
/// value only with the generic arguments of a call in place.
pub fn default_names_generics(program: &Program, owner: (usize, usize), index: usize) -> bool {
    let Some(Detail::Callable(signature)) = program.modules[owner.0].details.get(owner.1) else {
        return false;
    };
    let own: Vec<Location> = signature.generics.iter().map(|g| g.at).collect();
    declared_default(program, owner, index)
        .is_some_and(|default| default.names_generic_parameter(&own))
}

/// UNIT-8: select the default against the parameter as taken at this call.
fn default_for_parameter<'p>(
    program: &'p Program,
    callee: &Callee,
    index: usize,
    parameter: &Parameter,
) -> Option<LeftOut<'p>> {
    // GEN-4c, GEN-6g: the operator owns the default of its configuration
    // parameter, and gives that of any other the candidate writes none for.
    if let Callee::Candidate {
        operator,
        operator_generics,
        operator_type_packs,
        ..
    } = callee
        && let Some(default) = program.inherited_default(callee, index, parameter)
    {
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        let default = program.specialize_operator_default(
            default,
            *operator,
            DefaultInputs {
                generics: operator_generics,
                type_packs: operator_type_packs,
                test_candidates: callee.test_candidates(),
            },
            parameter,
            &mut diagnostics,
        );
        return (!diagnostics.has_errors())
            .then(|| DefaultValue::Specialized(Box::new(default)).taken_by(parameter))
            .map(LeftOut::Default);
    }
    let default = callee
        .declaration()
        .and_then(|owner| declared_default(program, owner, index));
    if let Some(default) = default {
        // UNIT-8, GEN-2: a default that names the owner's generic
        // parameters, `helper<T>()` or `Skip || x`, is taken with this
        // call's generic arguments in place. One that is not reread
        // (`specialize_parameter_default`) is placed without type packs, as
        // an operator default is; a pack type left open is still declined.
        let names_generics = || {
            callee
                .declaration()
                .is_some_and(|owner| default_names_generics(program, owner, index))
        };
        let given = DefaultInputs {
            generics: callee.generics(),
            type_packs: callee.type_packs(),
            test_candidates: callee.test_candidates(),
        };
        // TST-1: the default is part of the function a test calls, so its
        // calls select among the candidates of the module's tests too.
        if (given.tests_view(default).is_some()
            || !callee.generics().is_empty()
                && (default.needs_contextual_specialization(&parameter.ty) || names_generics()))
            && let Some(owner) = callee.declaration()
        {
            let mut diagnostics = hgl_diagnostics::Diagnostics::new();
            let default = program.specialize_parameter_default(
                default,
                owner,
                given,
                parameter,
                &mut diagnostics,
            );
            return (!diagnostics.has_errors())
                .then(|| DefaultValue::Specialized(Box::new(default)).taken_by(parameter))
                .map(LeftOut::Default);
        }
        Some(LeftOut::Default(
            DefaultValue::Declared(default).taken_by(parameter),
        ))
    } else if matches!(parameter.ty, Type::Nullable(_)) {
        Some(LeftOut::Null)
    } else {
        None
    }
}

/// The default of the field `default` of a struct, which a construction
/// that leaves the field out gives it (TYPE-5), read with no local in
/// scope (UNIT-7). `None` where the analysed program has none for it.
pub fn field_default(program: &Program, default: FieldRef) -> Option<&DefaultExpr> {
    program.declared_field_default(default)
}

/// TYPE-5: the checked default of an omitted field at an applied struct type.
/// Its own defining declaration supplies the lexical and generic scope (UNIT-7).
pub fn applied_field_default<'p>(
    program: &'p Program,
    field: FieldRef,
    structure: &Type,
    expected: &Type,
) -> Option<DefaultValue<'p>> {
    let default = field_default(program, field)?;
    if !program.reads_field_default_per_application(field) {
        return Some(DefaultValue::Declared(default));
    }
    let (arguments, widths) = program.field_arguments(field, structure)?;
    program
        .specialize_field_default_in(field, &arguments, widths.as_deref(), expected)
        .map(|value| DefaultValue::Specialized(Box::new(value)))
}

/// True where evaluating `value` may fail or do anything at all: any
/// expression but a literal, a local, an enum's member, a field of one of
/// those that is no native type's property (NATIVE-6), a tuple made of those,
/// and an empty set or dictionary or one whose keys have no dynamic parts
/// (TYPE-1: runtime `key.unstable` validation makes non-empty sets and
/// dictionaries with dynamic key parts fallible).
pub fn may_fail(value: &Expr) -> bool {
    match &value.kind {
        // LEX-12: a literal that names a zone is checked by the run's
        // provider where it is evaluated.
        ExprKind::Literal(Value::Temporal(temporal)) => temporal.zone.is_some(),
        ExprKind::Literal(_)
        | ExprKind::Local(_)
        | ExprKind::Narrowed(_)
        | ExprKind::EnumMember { .. } => false,
        ExprKind::Tuple(entries) => entries.iter().any(may_fail),
        // TYPE-1: inserting into a set or dictionary validates keys that may
        // hold an `any` or abstract struct (`key.unstable`), so a non-empty literal of those may
        // fail even when every entry expression is a local or literal.
        ExprKind::Sequence(entries) => {
            matches!(&value.ty, Type::Set(element) if !entries.is_empty() && may_hold_dynamic_key(element))
                || entries.iter().any(may_fail)
        }
        ExprKind::Pairs(entries) => {
            matches!(&value.ty, Type::Dict { key, .. } if !entries.is_empty() && may_hold_dynamic_key(key))
                || entries
                    .iter()
                    .any(|(key, value)| may_fail(key) || may_fail(value))
        }
        // NATIVE-6: a native type's property is what its provider's function
        // gives, which may fail.
        ExprKind::Field { base, .. } if reads_native(base) => true,
        // A field of a struct or a property of a delta is read as it is.
        ExprKind::Widen(inner)
        | ExprKind::NullableValue(inner)
        | ExprKind::Field { base: inner, .. } => may_fail(inner),
        _ => true,
    }
}

/// True where a field of `base` is a property of a native type (NATIVE-6), and
/// no field of a struct.
pub fn reads_native(base: &Expr) -> bool {
    matches!(
        base.ty,
        Type::Named {
            kind: crate::NamedKind::Native,
            ..
        }
    )
}

/// True where a set element or dictionary key of type `ty` may hold a dynamic part
/// whose runtime key check can fail with `key.unstable` (TYPE-1). Without
/// `Program`, named structs and unresolved types are treated conservatively.
fn may_hold_dynamic_key(ty: &Type) -> bool {
    ty.any_part(
        &|part| {
            matches!(
                part,
                Type::Scalar(crate::Scalar::Any)
                    | Type::Named {
                        kind: crate::NamedKind::Struct,
                        ..
                    }
                    | Type::Parameter { .. }
                    | Type::PackMember { .. }
                    | Type::Unknown
            )
        },
        &|_| false,
    )
}
