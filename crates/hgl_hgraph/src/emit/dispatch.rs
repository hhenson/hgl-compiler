//! GEN-39 (GEN-39e). The hgraph writer for a lowered dispatch call. The outer
//! wiring function takes the public arguments once, in their usual order.
//! Each child calls its own implementation in that implementation's order.

use std::collections::BTreeMap;

use hgl_analyser::Type;
use hgl_lower::services::BodyId;
use hgl_lower::wire::{Call, Dispatched, Plan, ProgramId};

use super::{Emitter, configuration, control, names, nodes::ResultForm, reasons};

/// The outer wiring parameters and the corresponding child boundary.
/// HGraph takes all connections first, followed by scalar captures.
struct Inputs {
    parameters: Vec<String>,
    child: Vec<String>,
    given: Vec<String>,
    sources: Vec<String>,
    values: Vec<String>,
    selector_schema: String,
}

/// What composition must retain or delay in one program (FN-3, FN-9).
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Effects {
    sink: bool,
    deferred: Vec<bool>,
}

impl Emitter<'_> {
    /// GEN-39d. A program's first table identifies it within the executable.
    fn dispatch_id(&self, program: ProgramId) -> Option<usize> {
        self.program
            .dispatch_tables
            .iter()
            .position(|table| table.program == program)
    }

    /// Keep the entry's plan in scope during composition of shared graphs.
    pub(super) fn dispatch_scope(&self) -> String {
        self.dispatch_id((self.module, self.test))
            .map_or_else(String::new, |id| {
                format!("    const ::hglrt::DispatchProgram program_{{{id}}};\n")
            })
    }

    /// The graph's local wiring function, or the entry's namespace helper.
    pub(super) fn dispatch_call(
        &mut self,
        call: &Call,
        dispatch: &Dispatched,
        form: ResultForm,
    ) -> Option<String> {
        // GEN-39e.7: select the wiring function before composing any child.
        let mut selected = None;
        for plan in &dispatch.plans {
            if !plan.rounds.is_empty() || !plan.enters.is_empty() {
                return Some(self.missing_reason(call.operation, &reasons::DISPATCH_ROUND));
            }
            // A nested dispatch can change which arms defer or hold a sink
            // even when the outer choices agree (FN-3, FN-9, ERR-5).
            let mut groups = BTreeMap::new();
            for &program in &plan.programs {
                let mut sink = false;
                let mut deferred = Vec::new();
                for arm in &plan.arms {
                    let id = arm.callee.declaration()?;
                    let instance = arm.instance.map_or(BodyId::Declared(id), BodyId::Instance);
                    sink |= self.graphs.holds_sink_in(instance, program);
                    deferred.push(arm.built.on_activation_in(program));
                }
                groups
                    .entry(Effects { sink, deferred })
                    .or_insert_with(Vec::new)
                    .push(program);
            }
            for (effects, programs) in &groups {
                let name = self.dispatch_plan(call, dispatch, plan, effects, form)?;
                selected = Some(if let Some(previous) = selected {
                    let mut tests = Vec::new();
                    for &program in programs {
                        let id = self.dispatch_id(program)?;
                        tests.push(format!("::hglrt::DispatchProgram::current == {id}"));
                    }
                    format!("({} ? {name} : {previous})", tests.join(" || "))
                } else {
                    name
                });
            }
        }
        Some(
            selected
                .unwrap_or_else(|| self.missing_reason(call.operation, &reasons::DISPATCH_UNUSED)),
        )
    }

    /// GEN-39e.4–7: each call has its own set of children, including
    /// when the caller passes identical arguments twice.
    fn dispatch_plan(
        &mut self,
        call: &Call,
        dispatch: &Dispatched,
        plan: &Plan,
        effects: &Effects,
        form: ResultForm,
    ) -> Option<String> {
        let at = call.operation;
        let name = format!("{}{}", self.entry_name("dispatch", at), self.temporary());
        let Some(first) = plan.arms.first() else {
            return Some(self.missing_reason(at, &reasons::DISPATCH_EMPTY));
        };
        let plain = !plan.chooses;
        let selector = dispatch.selector;
        let Inputs {
            parameters,
            child,
            given,
            sources,
            values,
            selector_schema,
        } = self.dispatch_inputs(call, dispatch, first, plain)?;
        let mut definitions = String::new();
        let mut body = String::new();
        let result = call
            .publishes
            .first()
            .map(|read| &read.ty)
            .or(first.result.as_ref());
        let (returns, schema) = if let Some(ty) = result {
            let schema = self.temporal_schema(ty, at)?;
            (format!("::hgraph::Port<{schema}>"), schema)
        } else {
            ("void".into(), "void".into())
        };
        if !plain {
            definitions = self.dispatch_key(call, dispatch, plan, &selector_schema)?;
            let count = sources.len();
            let inputs = sources.join(", ");
            let what = &values[selector];
            body = format!(
                "        const auto key_ = ::hgraph::wire<choice_>(wiring_, {what});
        const ::std::array<::hgraph::WiringPortRef, {count}> inputs_{{{inputs}}};
        const auto shaped_ = ::hglrt::branch_inputs(inputs_);
        ::std::vector<::hgraph::SwitchBranchGraph> branches_;
"
            );
        }
        for (number, arm) in plan.arms.iter().enumerate() {
            let id = arm.callee.declaration()?;
            let (target, graph) = self.placed_call(id, arm.instance, call.variant, form);
            let mut args = vec![String::new(); values.len() + 1];
            args[0] = "wiring_".into();
            for (index, input) in arm.inputs.iter().enumerate() {
                let value = &values[index];
                args[input.parameter + 1] = if index == selector {
                    let taken = self.temporal_schema(&input.ty, at)?;
                    if taken == selector_schema {
                        value.clone()
                    } else {
                        format!("::hglrt::dispatch_input<{taken}>(wiring_, {value})")
                    }
                } else {
                    value.clone()
                };
            }
            if graph && self.position.is_some() {
                args.push(self.source_location(at));
            }
            let invoke = format!("{target}({})", args.join(", "));
            if plain {
                // GEN-39e.5: compose immediately, even without a first value.
                body = format!("        return {invoke};\n");
                break;
            }
            let branch = names::temporary("branch", number);
            let label = names::string(&format!(
                "{}:{}:{number}",
                self.program.modules[self.module].path, name
            ));
            // FN-9, ERR-5: use the same live composition boundary as CTRL-2.
            let deferred = effects.deferred[number];
            let output = match (result, deferred) {
                (None, _) => invoke,
                (_, true) => format!("::hglrt::selected_child_result(wiring_, {invoke})"),
                _ => format!("::hglrt::branch_result(wiring_, {invoke})"),
            };
            definitions.push_str(&format!(
                "    struct {branch} {{
        static constexpr auto name = {label};
        static {returns} compose({}) {{
            return {output};
        }}
    }};
",
                child.join(", ")
            ));
            let compiled = if deferred {
                let compose = control::composer(
                    &branch,
                    &label,
                    Some("shaped_.shapes"),
                    given.iter().cloned(),
                    &Default::default(),
                );
                format!(
                    "{{}}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<{branch}>(), shaped_), {compose}, {label}"
                )
            } else {
                let configs: String = given.iter().map(|value| format!(", {value}")).collect();
                format!("::hglrt::compile_branch<{branch}>(wiring_, shaped_.shapes{configs})")
            };
            body.push_str(&format!("        branches_.push_back(::hgraph::SwitchBranchGraph{{::hgraph::Value{{::hgraph::Int{{{number}}}}}, {compiled}}});\n"));
        }
        if !plain {
            let switch = format!(
                "::hglrt::switch_<{schema}>(wiring_, key_, shaped_.sources, ::std::move(branches_))"
            );
            if result.is_some() {
                body.push_str(&format!("        const auto selected_ = ::hgraph::Port<void>{{wiring_, {switch}}}.as<{schema}>();\n"));
                if effects.sink {
                    body.push_str("        ::hglrt::keep(wiring_, selected_);\n");
                }
                body.push_str(
                    "        return ::hglrt::selected_result(wiring_, key_, selected_);\n",
                );
            } else {
                body.push_str(&format!("        {switch};\n"));
            }
        }
        let helper = format!(
            "struct {name} {{\n{definitions}    static {returns} wire_({}) {{\n{body}    }}\n}};\n",
            parameters.join(", ")
        );
        self.temporal.as_mut()?.lifted.push(helper);
        Some(format!("{name}::wire_"))
    }

    /// GEN-39b, GEN-39e.4: all arms agree on the non-selector inputs.
    fn dispatch_inputs(
        &mut self,
        call: &Call,
        dispatch: &Dispatched,
        first: &hgl_lower::wire::Arm,
        plain: bool,
    ) -> Option<Inputs> {
        let at = call.operation;
        let mut parameters = vec!["::hgraph::Wiring& wiring_".to_string()];
        let mut child = vec![parameters[0].clone()];
        let mut scalars = Vec::new();
        let mut given = Vec::new();
        let mut sources = Vec::new();
        let mut values = Vec::new();
        let selector = dispatch.selector;
        let selector_schema =
            self.temporal_schema(&Type::Atomic(Box::new(dispatch.given.clone())), at)?;
        for (index, input) in call.inputs.iter().enumerate() {
            let arg = names::temporary("input", index);
            if let Some((ty, location)) = &input.constant {
                let written = self.written_type(ty, *location)?;
                parameters.push(format!("{written} {arg}"));
                let held = configuration::held(self.program, ty, &written);
                scalars.push(format!("::hgraph::Scalar<\"{arg}\", {held}> {arg}"));
                given.push(configuration::given(self.program, ty, &written, &arg));
                values.push(if plain {
                    arg
                } else {
                    configuration::read(self.program, ty, &arg)
                });
            } else {
                let schema = if index == selector {
                    selector_schema.clone()
                } else {
                    self.temporal_schema(&first.inputs[index].ty, at)?
                };
                let port = format!("::hgraph::Port<{schema}> {arg}");
                parameters.push(port.clone());
                child.push(port);
                sources.push(format!("{arg}.erased()"));
                values.push(arg);
            }
        }
        child.extend(scalars);
        Some(Inputs {
            parameters,
            child,
            given,
            sources,
            values,
            selector_schema,
        })
    }

    /// GEN-39e.1–3: only a change of arm, including loss, restarts the child.
    fn dispatch_key(
        &mut self,
        call: &Call,
        dispatch: &Dispatched,
        plan: &Plan,
        schema: &str,
    ) -> Option<String> {
        // Compare schema identities directly. In particular an unknown bundle
        // has no registered HGL constructor to read its contents (GEN-39f).
        let mut cases = String::new();
        for (ty, number) in &plan.structs {
            let leaf = self.written_type(ty, call.operation)?;
            cases.push_str(&format!("            if (leaf_ == ::hgraph::scalar_descriptor<{leaf}>::value_meta()) {{ out_.set(::hgraph::Int{{{number}}}); return; }}\n"));
        }
        let otherwise = match plan.otherwise {
            Some(number) => format!("out_.set(::hgraph::Int{{{number}}});"),
            None => format!(
                "::hglrt::fail({}, ::std::string{{{}}} + ::std::string{{leaf_->bundle_local_name()}}, {});",
                names::string(hgl_lower::codes::IMPL_UNMATCHED),
                names::string(&format!("no implementation of {} for ", dispatch.name)),
                self.source_location(call.operation)
            ),
        };
        Some(format!(
            "    struct choice_ {{
        static constexpr auto name = \"hgl.dispatch\";
        static void eval(::hgraph::In<\"what\", {schema}, ::hgraph::InputValidity::Unchecked> what_, ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_) {{
            if (!what_.valid()) {{ if (::hglrt::fn_valid(out_)) ::hglrt::fn_invalidate(out_); return; }}
            [[maybe_unused]] const auto* leaf_ = what_.base().value().concrete().schema();
{cases}            {otherwise}
        }}
    }};
"
        ))
    }
}
