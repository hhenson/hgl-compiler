//! Concrete parameter lists for instances with packs or function
//! parameters (FN-8, GEN-10, FN-17). Part of the analyser's output: the
//! monomorphisation pass ([`crate::monomorphise`]) gives each captured
//! argument its own runtime slot and removes compile-time function
//! slots and entries, and lowering and a target read the slots.

use crate::hir::{
    Argument, Body, Callee, ExprKind, Held, LocalId, NodeMut, PackInput, PackKey, Stmt,
    walk_statement_nodes_mut,
};
use crate::values::CallPackInputs;
use crate::{Program, Signature, Type};
use hgl_diagnostics::Location;

/// A concrete parameter's origin in the unexpanded call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    /// The position in the original signature.
    pub parameter: usize,
    pack: Option<PackKey>,
}

impl Slot {
    /// The one slot of a parameter that is no pack.
    pub fn fixed(parameter: usize) -> Self {
        Self {
            parameter,
            pack: None,
        }
    }

    /// Whether this is the slot of a parameter that is no pack.
    pub fn is_fixed(&self) -> bool {
        self.pack.is_none()
    }

    /// GEN-39b.6: the same input, at the parameter that takes it in another
    /// signature.
    pub fn moved(&self, parameter: usize) -> Self {
        Self {
            parameter,
            pack: self.pack.clone(),
        }
    }

    /// Whether this parameter takes the analysed argument.
    pub fn takes(&self, argument: &Argument) -> bool {
        Some(self.parameter) == argument.parameter && self.pack == argument.pack
    }
}

/// The pack captures of one call in the order in which it gives them.
#[derive(Debug, Clone, Default)]
pub struct Captures {
    entries: Vec<PackInput>,
}

impl Captures {
    /// Read a call's packed arguments. A trace supplies the type it replays.
    /// Each entry has the generic arguments that the request for the call's
    /// instance has, an open default completed among them (GEN-2d).
    pub fn of(
        program: &Program,
        callee: &Callee,
        signature: &Signature,
        arguments: &[Argument],
    ) -> Self {
        // Resolving a default can evaluate it: only a pack needs one here.
        if arguments.iter().all(|argument| argument.pack.is_none()) {
            return Self::default();
        }
        let generics = crate::monomorphise::instance_generics(program, callee);
        Self::with_generics(program, callee, &generics, signature, arguments)
    }

    /// [`Captures::of`], where the caller has resolved the generic arguments
    /// of the instance already: `generics`.
    pub(crate) fn with_generics(
        program: &Program,
        callee: &Callee,
        generics: &[crate::Argument],
        signature: &Signature,
        arguments: &[Argument],
    ) -> Self {
        Self {
            entries: program.call_pack_inputs(callee, generics, signature, arguments),
        }
    }

    /// The analyzer's input shape for an instance that forwards a pack (FN-19).
    pub fn inputs(&self) -> Vec<PackInput> {
        self.entries.clone()
    }

    /// The endpoint or value type bound to a captured argument.
    pub fn ty(&self, argument: &Argument) -> Option<&Type> {
        self.entries
            .iter()
            .find(|entry| {
                argument.parameter == Some(entry.parameter)
                    && argument.pack.as_ref() == Some(&entry.key)
            })
            .map(|entry| &entry.ty)
    }

    /// Expand the packed inputs, remove the static inputs and remap
    /// local identities. A use of a pack itself still needs a typed
    /// pack expression or reflection.
    /// A configuration parameter keeps its own slot, as the separator
    /// does when expanding Core's `join` pieces (FN-18, OPS-11).
    pub fn expand(
        self,
        signature: &mut Signature,
        body: &mut Body,
    ) -> (Option<Vec<Slot>>, Option<Location>) {
        self.expand_beside(signature, body, &[])
    }

    /// [`Captures::expand`], where an entry's name is also none of
    /// `beside`'s: the locals of another body that reads the same
    /// parameters, a declaration's `expect` lines beside its body
    /// (FN-20), so that both expand each entry under one name.
    pub fn expand_beside(
        self,
        signature: &mut Signature,
        body: &mut Body,
        beside: &[crate::hir::Local],
    ) -> (Option<Vec<Slot>>, Option<Location>) {
        let packed: Vec<_> = signature
            .parameters
            .iter()
            .map(|p| p.pack.is_some())
            .collect();
        let functions: Vec<_> = signature
            .parameters
            .iter()
            .map(|p| matches!(p.ty, Type::Function(_)))
            .collect();
        if !packed.contains(&true) && !functions.contains(&true) {
            return (None, None);
        }
        let original = std::mem::take(&mut body.locals);
        let mut remapped = vec![0; original.len()];
        let packs_at: Vec<_> = (original.iter().take(packed.len()))
            .map(|local| local.at)
            .collect();
        let held: Vec<_> = original
            .iter()
            .enumerate()
            .filter(|(_, local)| matches!(local.holds, Some(Held::Entry(_))))
            .map(|(index, local)| (index, local.clone()))
            .collect();
        let mut inputs = vec![Vec::new(); packed.len()];
        let mut slots = Vec::new();
        let parameters = std::mem::take(&mut signature.parameters);
        for (index, parameter) in parameters.into_iter().enumerate() {
            if functions[index] {
                continue;
            }
            if parameter.pack.is_none() {
                remapped[index] = body.locals.len();
                inputs[index].push(body.locals.len());
                body.locals.push(original[index].clone());
                slots.push(Slot {
                    parameter: index,
                    pack: None,
                });
                signature.parameters.push(parameter);
                continue;
            }
            // FN-17: an entry that is a function given whole is known at the
            // call and takes no slot, as a parameter of function type.
            for (offset, entry) in self
                .entries
                .iter()
                .filter(|entry| entry.parameter == index && entry.function.is_none())
                .enumerate()
            {
                let mut name = match &entry.key {
                    PackKey::Name(key) => format!("pack_{index}_{offset}_{key}"),
                    _ => format!("pack_{index}_{offset}"),
                };
                while original
                    .iter()
                    .chain(beside)
                    .any(|local| local.name == name)
                {
                    name.push('_');
                }
                let mut local = original[index].clone();
                local.ty = entry.ty.clone();
                if entry.ordinary {
                    local.category = crate::hir::ValueCategory::Value;
                }
                local.name = name.clone();
                inputs[index].push(body.locals.len());
                body.locals.push(local);
                slots.push(Slot {
                    parameter: index,
                    pack: Some(entry.key.clone()),
                });
                let mut expanded = parameter.clone();
                expanded.name = name;
                expanded.ty = entry.ty.clone();
                expanded.constant |= entry.ordinary;
                expanded.pack = None;
                signature.parameters.push(expanded);
            }
        }
        // Retain unresolved pack and function bindings with their source
        // locations for the diagnostic if a value still reads one.
        for (index, local) in original.into_iter().enumerate() {
            if packed.get(index) != Some(&false) || functions.get(index) == Some(&true) {
                remapped[index] = body.locals.len();
                body.locals.push(local);
            }
        }

        let mut unsupported = None;
        // Each runtime slot and its input local were added together.
        let entry = |pack, key: &PackKey| {
            slots
                .iter()
                .position(|slot| slot.parameter == pack && slot.pack.as_ref() == Some(key))
        };
        // ERR-14: a use of a `let` that holds an entry is one of its input.
        for (index, local) in held {
            if let Some(Held::Entry(held)) = &local.holds
                && let Some(pack) = packs_at.iter().position(|at| *at == held.pack)
                && let Some(slot) = held.key.as_ref().and_then(|key| entry(pack, key))
            {
                remapped[index] = slot;
            }
        }
        let change = |local: &mut LocalId| *local = remapped[*local];
        walk_statement_nodes_mut(&mut body.statements, &mut |node| match node {
            NodeMut::Statement(statement) => match statement {
                Stmt::Declare { local, .. }
                | Stmt::Assign { local, .. }
                | Stmt::Inject { local, .. } => change(local),
                Stmt::For { names, .. } => names.iter_mut().for_each(change),
                Stmt::Hook {
                    header: Some(header),
                    at,
                    ..
                } => {
                    for (selected, packed) in [
                        (&mut header.subscribed, &mut header.subscribed_entries),
                        (&mut header.required, &mut header.required_entries),
                    ] {
                        *selected = selected
                            .iter()
                            .flat_map(|&local| {
                                inputs
                                    .get(local)
                                    .cloned()
                                    .unwrap_or_else(|| vec![remapped[local]])
                            })
                            .collect();
                        for input in std::mem::take(packed) {
                            if let Some(local) =
                                input.key.as_ref().and_then(|key| entry(input.pack, key))
                            {
                                if !selected.contains(&local) {
                                    selected.push(local);
                                }
                            } else {
                                unsupported.get_or_insert(*at);
                            }
                        }
                    }
                }
                _ => {}
            },
            NodeMut::Expression(expression) => {
                let read = |local: &mut LocalId, unsupported: &mut Option<Location>| {
                    if packed.get(*local) == Some(&true) {
                        unsupported.get_or_insert(expression.at);
                    }
                    change(local);
                };
                let mut remap_captures = |callee: &mut Callee| {
                    if let Callee::Anonymous(function) = callee {
                        for index in 0..function.captures.len() {
                            let capture = function.captures[index];
                            function.captures[index] = match function.capture_pack_key(index) {
                                Some(key) => entry(capture, key).unwrap_or_else(|| {
                                    unsupported.get_or_insert(expression.at);
                                    remapped[capture]
                                }),
                                None => remapped[capture],
                            };
                        }
                        function.pack_captures.clear();
                    }
                };
                match &mut expression.kind {
                    ExprKind::Call { callee, .. } => remap_captures(callee),
                    ExprKind::StaticCallable(callee) => {
                        remap_captures(std::sync::Arc::make_mut(callee))
                    }
                    // FN-19: remap a borrowed entry to the endpoint of the
                    // expanded temporal formal, without a payload read.
                    ExprKind::ChildEndpointOf(inner)
                        if matches!(inner.kind, ExprKind::PackEntry { .. }) =>
                    {
                        if let ExprKind::PackEntry { pack, key, .. } = &inner.kind
                            && let Some(local) = entry(*pack, key)
                        {
                            expression.kind = ExprKind::EndpointOf(local);
                        } else {
                            unsupported.get_or_insert(expression.at);
                        }
                    }
                    ExprKind::PackEntry { pack, key, .. } => {
                        if let Some(local) = entry(*pack, key) {
                            expression.kind = ExprKind::Local(local);
                        } else {
                            unsupported.get_or_insert(expression.at);
                        }
                    }
                    ExprKind::PackedEndpoint { operation, inputs } => {
                        let locals = inputs
                            .iter()
                            .map(|input| match &input.kind {
                                ExprKind::PackEntry { pack, key, .. } => entry(*pack, key),
                                ExprKind::EndpointOf(local) => Some(remapped[*local]),
                                _ => None,
                            })
                            .collect::<Option<Vec<_>>>();
                        if let Some(locals) = locals {
                            expression.kind = ExprKind::Endpoint {
                                operation: *operation,
                                inputs: Some(locals),
                            };
                        } else {
                            unsupported.get_or_insert(expression.at);
                        }
                    }
                    ExprKind::ListComprehension { names, .. } => names.iter_mut().for_each(change),
                    ExprKind::Local(local)
                    | ExprKind::Narrowed(local)
                    | ExprKind::EndpointOf(local)
                    | ExprKind::BoundChild(local) => {
                        read(local, &mut unsupported);
                    }
                    ExprKind::Endpoint {
                        inputs: Some(locals),
                        ..
                    } => {
                        locals
                            .iter_mut()
                            .for_each(|local| read(local, &mut unsupported));
                    }
                    ExprKind::Eval {
                        inherited: Some(local),
                        ..
                    } => change(local),
                    _ => {}
                }
            }
        });
        (Some(slots), unsupported)
    }
}
