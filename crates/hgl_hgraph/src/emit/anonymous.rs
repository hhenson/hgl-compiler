//! Writes the anonymous function behind a checked static argument
//! (FN-14, FN-17). Its identity selects code at compile time and only
//! its ordinary arguments and captures reach the helper it calls.

use hgl_analyser::Signature;
use hgl_analyser::hir::{AnonymousFunction, Argument};
use hgl_lower::body::Lowering;

use super::Emitter;
use super::names;
use super::statements::Scope;

impl Emitter<'_> {
    /// Give an invoked function a private C++ helper in the current
    /// piece. Each invocation binds its lexical captures as extra
    /// ordinary parameters, without a runtime callable object. The helper
    /// is its one call's own, so a graph's is written in the one form that
    /// call uses: where `graph` says so, the `*_refs_` form, which takes a separate
    /// designation of each parameter `graph_routes` names (FN-16, EXPR-7).
    /// `graph` has a graph's body, which its call holds, and is `None` for a
    /// value function.
    pub(super) fn anonymous_helper(
        &mut self,
        function: &AnonymousFunction,
        signature: &Signature,
        graph: Option<(&Lowering, bool)>,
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
                hgl_lower::references::graph_routes(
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
            self.anonymous_value(function, signature, &name)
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
    ) -> Option<String> {
        let local_names = names::LocalNames::of(&function.body.locals);
        let (_, head) = self.head(name, signature, &function.body, &local_names, function.at)?;
        let mut text = format!("{head}\n{{\n");
        self.value_body(
            &function.body,
            &local_names,
            signature.result.as_ref(),
            function.at,
            &mut text,
        )?;
        text.push_str(&self.debug_end(function.at, function.at.span.end, "}\n".to_string()));
        Some(text)
    }
}

pub(super) use hgl_lower::wire::anonymous_signature;

/// Bind captures to the calling body's locals (FN-14).
pub(super) fn anonymous_arguments(
    scope: &Scope,
    function: &AnonymousFunction,
    arguments: &[Argument],
) -> Option<Vec<Argument>> {
    hgl_lower::wire::anonymous_arguments(&scope.body.locals, function, arguments)
}
