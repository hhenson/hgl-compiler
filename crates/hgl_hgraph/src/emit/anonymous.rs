//! Writes the anonymous function behind a checked static argument
//! (FN-14, FN-17). Its identity selects code at compile time and only
//! its ordinary arguments and captures reach the helper it calls.

use hgl_analyser::hir::AnonymousFunction;
use hgl_analyser::{Signature, Type};
use hgl_lower::body::Lowering;

use super::Emitter;
use super::names;
use super::statements::Scope;

impl Emitter<'_> {
    /// Give an invoked function a private C++ helper in the current
    /// piece. Each invocation binds its lexical captures as extra
    /// ordinary parameters, without a runtime callable object. The helper
    /// is its one call's own, so a graph's is written in the one form that
    /// call uses. `graph` has a graph's body, which its call holds, and
    /// whether that is the `*_refs_` form, which takes a separate
    /// designation of each parameter `graph_routes` names (FN-16, EXPR-7).
    /// It is `None` for a value function.
    pub(super) fn anonymous_helper(
        &mut self,
        function: &AnonymousFunction,
        signature: &Signature,
        graph: Option<(&Lowering, bool)>,
        window_slots: &[usize],
    ) -> Option<String> {
        let name = names::temporary("anonymous", self.anonymous_number);
        self.anonymous_number += 1;
        // The anonymous body owns its locals and flow. The outer node,
        // graph, or test resumes its own emission after the helper.
        let outer = self.temporal.take();
        let control = std::mem::take(&mut self.control);
        let definition = if let Some((lowered, split)) = graph {
            // An anonymous function has no `expect` lines (FN-20).
            let routes = split.then(|| {
                hgl_hgraph_plan::references::graph_routes(
                    self.program,
                    self.instances,
                    signature,
                    &function.body,
                    false,
                )
            });
            self.graph_definition(
                &name,
                signature,
                (&function.body, lowered),
                function.at,
                function.at.span.end,
                routes.as_ref(),
            )
        } else {
            self.anonymous_value(function, signature, &name, window_slots)
        };
        self.temporal = outer;
        self.control = control;
        self.ahead
            .push(format!("namespace {{\n{}}}\n", definition?));
        if graph.is_some() {
            Some(format!("{name}::compose"))
        } else {
            Some(name)
        }
    }

    /// A private C++ function with value return and failure handling.
    fn anonymous_value(
        &mut self,
        function: &AnonymousFunction,
        signature: &Signature,
        name: &str,
        window_slots: &[usize],
    ) -> Option<String> {
        let local_names = names::LocalNames::of(&function.body.locals);
        let head = self
            .head(name, signature, &function.body, &local_names, function.at)?
            .render_callback(window_slots);
        let mut text = format!("{head}\n{{\n");
        let mut scope = Scope::with_names(self.program, &function.body, local_names);
        scope.window_lists.extend(window_slots.iter().copied());
        // FN-14, TIME-9. Captures retain their original local kind. A captured
        // endpoint takes the read flag even when it came from a let.
        let inputs = function.template.parameters.len();
        for (slot, parameter) in signature.parameters.iter().enumerate().skip(inputs) {
            if matches!(parameter.ty, Type::Endpoint(_)) {
                scope.null_bound.insert(slot);
            }
        }
        self.value_body(scope, signature.result.as_ref(), function.at, &mut text)?;
        text.push_str(&self.debug_end(function.at, function.at.span.end, "}\n".to_string()));
        Some(text)
    }
}

pub(super) use hgl_lower::wire::anonymous_signature;
