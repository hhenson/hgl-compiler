//! C++ checks for keys of the run's store (CAP-6, TIME-8). Lowering
//! supplies the keys that can be checked when a node attaches.

use std::collections::HashSet;

use hgl_analyser::Signature;
use hgl_analyser::hir::{Body, Expr, ExprKind};
use hgl_lower::store;

use super::Emitter;
use super::graphs::WIRING;
use super::names;
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;

/// Store keys checked when the SDK attaches a node.
pub(super) struct Keys {
    /// Each key, written with the node's configuration.
    values: Vec<Expr>,
    /// Whether the node is core's recorder, which writes the run's key.
    pub(super) recorder: bool,
}

impl Keys {
    /// Read lowering's attachment checks for the node being emitted.
    pub(super) fn of(
        emitter: &Emitter<'_>,
        declaration: usize,
        signature: &Signature,
        body: &Body,
    ) -> Self {
        let store::Keys { values, recorder } = store::Keys::of(
            emitter.program,
            emitter.instances,
            emitter.module,
            declaration,
            signature,
            body,
        );
        Self { values, recorder }
    }

    /// The SDK invokes prepare once on first attachment, including for a
    /// temporal child, before any node of that graph starts.
    pub(super) fn prepare(
        &self,
        emitter: &mut Emitter<'_>,
        signature: &Signature,
        body: &Body,
    ) -> Option<String> {
        if self.values.is_empty() {
            return Some(String::new());
        }
        let indent = INDENT.repeat(2);
        let mut checks = String::new();
        // Read only the configuration the keys are made of.
        let mut read_slots = HashSet::new();
        for key in &self.values {
            key.walk(&mut |part| {
                if let ExprKind::Local(slot) | ExprKind::Narrowed(slot) = part.kind {
                    read_slots.insert(slot);
                }
            });
        }
        let mut scope = Scope::cold(emitter.program, body);
        for (slot, parameter) in signature.parameters.iter().enumerate() {
            if !parameter.constant || !read_slots.contains(&slot) {
                continue;
            }
            let name = scope.local(slot);
            let scalar = names::temporary("store_config", slot);
            let label = names::string(&parameter.name);
            let ty = emitter.written_type(&parameter.ty, parameter.at)?;
            let held = super::configuration::held(emitter.program, &parameter.ty, &ty);
            let read = super::configuration::read(emitter.program, &parameter.ty, &scalar);
            checks.push_str(&format!(
                "{indent}const ::hgraph::Scalar<{label}, {held}> {scalar}{{node_.scalars().as_bundle().field({label})}};\n\
                 {indent}[[maybe_unused]] const auto& {name} = {read};\n"
            ));
        }
        let mut seen = HashSet::new();
        for key in &self.values {
            let value = emitter.expression(&mut scope, key);
            if !seen.insert(value.clone()) {
                continue;
            }
            let library = runtime::NAMESPACE;
            let at = emitter.source_location(key.at);
            let step = format!(
                "{indent}::{library}::prepare_store_key([&]() -> ::hgraph::Str {{ return {value}; }}, {at});\n"
            );
            checks.push_str(&emitter.debug_stamp(key.at, step));
        }
        Some(format!(
            "\n{INDENT}static void prepare([[maybe_unused]] const ::hgraph::NodeView& node_)\n{INDENT}{{\n{checks}{INDENT}}}\n"
        ))
    }
}

/// The C++ that binds `name` to the run's store in a graph being wired
/// (FN-9). hgraph gives the wiring of a child graph a store of its own, so the
/// library finds the run's.
pub(super) fn binding(indent: &str, name: &str) -> String {
    let library = runtime::NAMESPACE;
    format!(
        "{indent}[[maybe_unused]] const ::{library}::GlobalState {name}{{::{library}::run_store({WIRING})}};\n"
    )
}

/// The C++ that hands `value` on to a store operation as its key, checked
/// there, as the operation is evaluated (TIME-8, CAP-6).
pub(super) fn checked(value: &str) -> String {
    let library = runtime::NAMESPACE;
    format!("::{library}::checked_store_key({value})")
}
