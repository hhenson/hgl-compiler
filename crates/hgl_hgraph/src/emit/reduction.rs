//! Writes core's list and set folds (RED-2 through RED-5) in the hgraph target.
//! The selected HGL callable becomes the graph of one guarded fold step.

use hgl_analyser::Type;
use hgl_lower::wire::Reduction;

use super::Emitter;
use super::graphs::{Ports, Printer, WIRING};
use super::statements::Scope;
use super::values::INDENT;
use super::{names, reasons};
use crate::runtime;

impl Emitter<'_> {
    /// Wire the collection and seed once, and the selected binary function as a child graph.
    pub(super) fn ordered_reduction(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        reduction: &Reduction,
    ) -> String {
        // FN-14, FN-16, TIME-10: a captured connection that reaches a
        // reference input is captured as `REF<S>`, with a value port beside
        // it where the callback also projects it.
        let routes = hgl_hgraph_plan::references::reduction_references(
            self.program,
            self.instances,
            scope.body,
            reduction,
        );
        let (steps, combiner) = reduction.child.call();
        let accumulator = reduction.gives.ty(&scope.body.locals);
        let Some(accumulator_schema) = self.temporal_schema(accumulator, combiner.at) else {
            return "0".to_string();
        };
        let Some(member_schema) = self.temporal_schema(&reduction.member, combiner.at) else {
            return "0".to_string();
        };
        let name = names::temporary("combiner", self.temporary());
        let mut given = vec![(0, "accumulator_".to_owned()), (1, "member_".to_owned())];
        let mut references = Vec::new();
        let mut capture_types = Vec::new();
        // The designations of captures on both routes follow every capture.
        let mut designation_types = Vec::new();

        // FN-14: the tuple is wiring-time data. Captured ports remain connections.
        for (index, capture) in reduction.captures.iter().enumerate() {
            let position = index + 2;
            let mut read = format!("::std::get<{index}>(captures_.value())");
            let written_type = if reduction.child.captures.inputs.contains(&position) {
                let Some(schema) = self.temporal_schema(&capture.ty, capture.at) else {
                    return "0".to_string();
                };
                let refs = format!("::hgraph::Port<::hgraph::REF<{schema}>>");
                if routes.needs_dual_route(position) {
                    let slot = reduction.captures.len() + designation_types.len();
                    references.push((
                        position,
                        format!("::std::get<{slot}>(captures_.value()).as<{schema}>()"),
                    ));
                    designation_types.push(refs);
                    format!("::hgraph::Port<{schema}>")
                } else if routes.preserved.contains(&position) {
                    read.push_str(&format!(".as<{schema}>()"));
                    refs
                } else {
                    format!("::hgraph::Port<{schema}>")
                }
            } else {
                let Some(cpp) = self.written_type(&capture.ty, capture.at) else {
                    return "0".to_string();
                };
                cpp
            };
            capture_types.push(written_type);
            given.push((position, read));
        }
        capture_types.extend(designation_types);
        let (before, call) = Printer::callback(self, scope, (steps, combiner), &given, &references);
        // TYPE-14, RED-5: the fold step selects the combiner in a switch of its
        // own, and hgraph 0.9.36 checked a branch's physical terminal against
        // the switch's output (hgraph#2189). A `T?` accumulator's combiner
        // may give a widened view of a `T` producer, so it owns its terminal.
        // TIME-9a.1: one that keeps its struct gets its terminal as it crosses.
        let call = if matches!(accumulator.omission_removed(), Type::Nullable(_))
            && !self.keeps_given(accumulator)
        {
            format!(
                "::{}::selected_child_result({WIRING}, {call})",
                runtime::NAMESPACE
            )
        } else {
            call
        };
        // EXPR-2: keep the source order even when the two inputs are named.
        let mut inputs = vec![("items", &reduction.list)];
        if let Some(seed) = &reduction.seed {
            inputs.push(("zero", seed));
        }
        inputs.sort_by_key(|(_, argument)| argument.position);
        for (bound, argument) in inputs {
            let input = printer.supply(self, scope, &argument.binding.from);
            scope
                .before
                .push(format!("const auto {name}{bound}_ = {input};"));
        }
        let mut capture_values = Vec::new();
        let mut designations = Vec::new();
        for (index, capture) in reduction.captures.iter().enumerate() {
            let position = index + 2;
            let Ports { value, reference } =
                printer.crossing(self, scope, &capture.from, &routes, position);
            if routes.needs_dual_route(position) {
                designations.push(reference.unwrap_or_else(|| value.clone()));
            }
            capture_values.push(value);
        }
        capture_values.extend(designations);
        let (capture_definition, capture_parameter, capture_argument) = if capture_types.is_empty()
        {
            (String::new(), String::new(), String::new())
        } else {
            (
                format!(
                    "{INDENT}using captures_type_ = ::{}::captures<{}>;\n",
                    runtime::NAMESPACE,
                    capture_types.join(", ")
                ),
                format!(
                    ",\n{INDENT}{INDENT}::hgraph::Scalar<\"captures\", captures_type_> captures_"
                ),
                format!(", {name}::captures_type_{{{}}}", capture_values.join(", ")),
            )
        };
        let definition = format!(
            "// RED-2: the callback for one member of the fold.\n\
             struct {name}\n{{\n\
             {capture_definition}{INDENT}static ::hgraph::Port<{accumulator_schema}> compose(\n\
             {INDENT}{INDENT}::hgraph::Wiring& {WIRING}, ::hgraph::Port<{accumulator_schema}> accumulator_,\n\
             {INDENT}{INDENT}::hgraph::Port<{member_schema}> member_{capture_parameter})\n\
             {INDENT}{{\n{before}{INDENT}{INDENT}return {call};\n{INDENT}}}\n}};\n"
        );
        let Some(context) = self.temporal.as_mut() else {
            return self.missing_reason(reduction.at, &reasons::REDUCTION_OUTSIDE);
        };
        context.lifted.push(definition);

        let runtime = crate::runtime::NAMESPACE;
        let holds = self.holds(reduction.at, &[hgl_lower::services::ChildKind::Reduce]);
        let zero = if reduction.seed.is_some() {
            format!("{name}zero_")
        } else {
            format!("::{runtime}::never<{accumulator_schema}>({WIRING})")
        };
        let function = if matches!(reduction.list.binding.ty.omission_removed(), Type::Set(_)) {
            format!("set_reduce<{name}, {member_schema}>")
        } else if reduction.gaps_as_null {
            let tree = reduction.tree;
            format!("nullable_list_reduce<{name}, {member_schema}, {tree}>")
        } else if self.crosses_given(&reduction.member) || self.crosses_given(accumulator) {
            // RED-2, TIME-9a.1: each step needs the common member schema.
            format!("given_list_reduce<{name}, {accumulator_schema}, {member_schema}>")
        } else {
            format!("ordered_list_reduce<{name}>")
        };
        let reduced = holds.named(format!(
            "::{runtime}::{function}({WIRING}, {name}items_, {zero}{capture_argument})"
        ));
        // RED-9, FN-3: keep a reduction whose child holds a sink with one passive
        // no-output reader in the enclosing graph.
        if self.holds_sink_for(&reduction.child) {
            format!("::{runtime}::keep({WIRING}, {reduced})")
        } else {
            reduced
        }
    }
}
