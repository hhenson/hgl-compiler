//! Writes core's growing ordered reduction (RED-5) in the hgraph target.
//! The selected HGL callable becomes the graph of one guarded fold step.

use hgl_analyser::Type;
use hgl_lower::selection::Step;
use hgl_lower::wire::Reduction;

use super::Emitter;
use super::graphs::{Printer, WIRING};
use super::statements::Scope;
use super::values::INDENT;
use super::{names, reasons};
use crate::runtime;

impl Emitter<'_> {
    /// Wire the list and seed once, and the selected binary function as a child graph.
    pub(super) fn ordered_reduction(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        mut reduction: Reduction,
    ) -> String {
        let Some(Step::Wire(combiner)) = reduction.child.steps.pop() else {
            unreachable!("RED-5 ends in a call")
        };
        let accumulator = &reduction.seed.binding.ty;
        let Some(accumulator_schema) = self.temporal_schema(accumulator, combiner.at) else {
            return "0".to_string();
        };
        let Some(member_schema) = self.temporal_schema(&reduction.member, combiner.at) else {
            return "0".to_string();
        };
        let name = names::temporary("combiner", self.temporary());
        let mut given = vec![(0, "accumulator_".to_owned()), (1, "member_".to_owned())];
        let mut capture_types = Vec::new();

        // FN-14: the tuple is wiring-time data. Captured ports remain connections.
        for (index, capture) in reduction.captures.iter().enumerate() {
            let position = index + 2;
            let written_type = if reduction.child.captures.inputs.contains(&position) {
                let Some(schema) = self.temporal_schema(&capture.ty, capture.at) else {
                    return "0".to_string();
                };
                format!("::hgraph::Port<{schema}>")
            } else {
                let Some(cpp) = self.written_type(&capture.ty, capture.at) else {
                    return "0".to_string();
                };
                cpp
            };
            capture_types.push(written_type);
            given.push((position, format!("::std::get<{index}>(captures_.value())")));
        }
        let (before, call) =
            Printer::callback(self, scope, reduction.child.steps, &combiner, &given, &[]);
        // TYPE-14, RED-5: the fold step selects the combiner in a switch of its
        // own, and hgraph 0.9.36 checked a branch's physical terminal against
        // the switch's output (hgraph#2189). A `T?` accumulator's combiner
        // may give a widened view of a `T` producer, so it owns its terminal.
        let call = if matches!(accumulator.omission_removed(), Type::Nullable(_)) {
            format!(
                "::{}::selected_child_result({WIRING}, {call})",
                runtime::NAMESPACE
            )
        } else {
            call
        };
        // EXPR-2: keep the source order even when the two inputs are named.
        let mut inputs = [("items", &reduction.list), ("zero", &reduction.seed)];
        inputs.sort_by_key(|(_, argument)| argument.position);
        for (bound, argument) in inputs {
            let input = printer.supply(self, scope, &argument.binding.from);
            scope
                .before
                .push(format!("const auto {name}{bound}_ = {input};"));
        }
        let capture_values: Vec<_> = reduction
            .captures
            .iter()
            .map(|capture| printer.supply(self, scope, &capture.from))
            .collect();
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
            "// RED-5: the callback for one valid member of the ordered fold.\n\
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
        holds.named(format!(
            "::{runtime}::ordered_list_reduce<{name}>({WIRING}, {name}items_, {name}zero_{capture_argument})"
        ))
    }
}
