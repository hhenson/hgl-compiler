//! Core's private `at_position` selection, read by the compiler itself.
//! Part of the typing pass ([`super`]): an operator call
//! ([`super::operators`]) whose operator is that declaration is selected
//! here, not among its candidates.
//!
//! Core's fixed-size `map` bodies give each child one entry per
//! argument: `at_position<Ps[arg]>(args[arg], i)` (MAP-2). An argument
//! whose type is the matched parameter's type, `P`, is given whole; one
//! of type `list<P, N>` gives its entry at `i`. Where `P` is a `T?`, a `T`
//! and a `list<T, N>` are taken alike, each as the `T` it is (TYPE-14): the
//! child's call widens it, as it does an argument written there, and a value
//! function then waits for the parts of a connection of T (FN-11). FN-17 lets that selection
//! pass on a whole function argument to its matched parameter
//! (hgl_spec#406), which no candidate can do: a candidate would take the
//! function as a value and return it. So the selection is built in. It is
//! keyed to the resolved declaration, never to the spelling of the call:
//! a program's own `at_position` is an ordinary operator. This module
//! also binds mapped arguments to the callback parameters they supply.

use crate::declared::substitute_within;
use crate::hir::{Argument as CallArgument, Callee, Expr, ExprKind, PackKey};
use crate::program::{DeclarationKind, OperatorRef, Program};
use crate::types::{Argument, Detail, Scalar, Signature, Type};
use crate::values::call_terms::CallKeys;
use crate::values::operands::SourceOperands;

use super::candidates::Given;
use super::fit::{fitted_input_pattern, matches_template, placed, whole};
use super::requests::public_inputs;
use super::{Read, SourceUse, Typer};

/// The name core declares the selection under (`core/mapping.hgl`).
const SELECTION: &str = "at_position";

/// True where `operator` is core's private `at_position`: an operator of
/// core's module, not exported, with a generic parameter first for the
/// part selected and two parameters, the argument and its position.
pub(super) fn is_position_selection(program: &Program, operator: OperatorRef) -> bool {
    let module = &program.modules[operator.module];
    let declared = &module.declarations[operator.declaration];
    Some(operator.module) == program.core()
        && declared.kind == DeclarationKind::Operator
        && !declared.exported
        && declared.name == SELECTION
        && matches!(
            module.details.get(operator.declaration),
            Some(Detail::Callable(signature))
                if signature.parameters.len() == 2 && !signature.generics.is_empty()
        )
}

impl Typer<'_> {
    /// MAP-2 and FN-17: select core's `at_position<P>(arg, at)` where
    /// `P` and the argument's type are known. An argument of type `P` is
    /// the selection, whole: a function stays the function the call site
    /// fixed, and the parameter it reaches checks it (FN-17). One of type
    /// `list<P, N>` is read at `at`, as `arg[at]` is (EXPR-7). Where `P` is a
    /// `T?`, a `T` or a `list<T, N>` is selected as a `T`, and the parameter
    /// it reaches widens it (TYPE-14). Anything else is `None`: the ordinary
    /// candidates judge the call.
    pub(super) fn select_position(
        &mut self,
        operator: OperatorRef,
        explicit: &[Option<Argument>],
        given: &mut Vec<Given>,
    ) -> Option<(ExprKind, Type)> {
        let program = self.env.program;
        if !is_position_selection(program, operator) {
            return None;
        }
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return None;
        };
        let Some(Some(Argument::Type(part))) = explicit.first() else {
            return None;
        };
        if !whole(part) {
            return None;
        }
        let slot = |index| {
            given
                .iter()
                .position(|given| given.key.public_parameter(public) == Some(index))
        };
        let (Some(argument), Some(position)) = (slot(0), slot(1)) else {
            return None;
        };
        if given.len() != 2 || given[argument].by_place || given[argument].by_function {
            return None;
        }
        let ty = given[argument].value.ty.clone();
        let is_whole = |part: &Type| match (part, &ty) {
            (Type::Function(expected), Type::Function(actual)) => {
                matches_template(program, expected, actual)
            }
            (part, ty) => part == ty,
        };
        let is_split = |part: &Type| {
            matches!(
                &ty,
                Type::List { element, size: Some(_) } if element.as_ref() == part
            )
        };
        // MAP-2: "a parameter of `T?` also takes a `T` whole and a collection
        // of `T` split". The part selected is then the `T`.
        let part = match part {
            Type::Nullable(payload)
                if !is_whole(part)
                    && !is_split(part)
                    && (is_whole(payload) || is_split(payload)) =>
            {
                payload.as_ref()
            }
            _ => part,
        };
        let is_whole = is_whole(part);
        if !is_whole && !is_split(part) {
            return None;
        }
        // An entry is read at an `i64`. A whole argument reads none, so its
        // `at` is held only to the parameter core declares: a key of any
        // type where that is generic (MAP-2).
        let at = if is_whole {
            self.whole_position(public, explicit, given, position)?
        } else {
            Type::Scalar(Scalar::I64)
        };
        let part = part.clone();
        // The two entries, taken out by value: `given` has exactly two.
        let [first, second]: [Given; 2] = std::mem::take(given).try_into().ok()?;
        let (argument, position) = if argument < position {
            (first, second)
        } else {
            (second, first)
        };
        let key = position.node.as_ref().map(SourceUse::site);
        let index = self.argument_value(position, &at, "`at`");
        if !is_whole {
            let source = argument.node.as_ref().map(SourceUse::site);
            let base = self.argument_value(argument, &ty, "`arg`");
            // MAP-2: this index has the same FN-1 base and TIME-1 key
            // checks as a projection written with brackets.
            if !self.env.inputs.const_inputs.is_empty()
                && let Some(node) = self.fitted_operand(source, base.at)
            {
                self.retain_read(Read::Projection, base.at, node);
            }
            if let Some(node) = self.fitted_operand(key, index.at) {
                self.retain_read(Read::Key, index.at, node);
            }
            let kind = ExprKind::Index {
                base: Box::new(base),
                index: Box::new(index),
            };
            return Some((kind, part));
        }
        // A function stays the function the call site fixed (StaticCallable
        // or a pack's entry); its matched parameter checks it (FN-17).
        let value = match ty {
            Type::Function(_) => argument.value,
            _ => self.argument_value(argument, &part, "`arg`"),
        };
        Some((value.kind, part))
    }

    /// MAP-2, GEN-2: the type of the `at` that selects a whole argument.
    /// It is the one core declares for the parameter, with the generic
    /// arguments the call writes, then those its arguments say, in place.
    /// `None` where that leaves it unknown, as for a `null` or a `[]` given
    /// to a generic `at`, and for a function: neither is a key, and the
    /// ordinary candidates report the call.
    fn whole_position(
        &self,
        public: &Signature,
        explicit: &[Option<Argument>],
        given: &[Given],
        position: usize,
    ) -> Option<Type> {
        let position = &given[position];
        if position.by_function {
            return None;
        }
        let mut found = explicit.to_vec();
        self.infer_operator_inputs(public, &mut found, &public_inputs(public, given));
        let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        let bindings: Vec<_> = own
            .iter()
            .zip(&found)
            .filter_map(|(at, argument)| Some((*at, argument.as_ref()?)))
            .collect();
        let at = placed(substitute_within(&public.parameters[1].ty, &bindings), &own);
        whole(&at).then(|| fitted_input_pattern(&position.value, &at).unwrap_or(at))
    }
}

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

/// One ordinary parameter of a `map`'s callback, and what the call gives it.
pub(crate) struct MapBinding<'p, 'a> {
    /// Its position among the callback type's parameters.
    pub parameter: usize,
    /// The parameter itself.
    pub item: &'p crate::FunctionParameter,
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
    parameters: &'p [crate::FunctionParameter],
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
        DeclarationKind::Implementation(crate::Role::Temporal, _)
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
