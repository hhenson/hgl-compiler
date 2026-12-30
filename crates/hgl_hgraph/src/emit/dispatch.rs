//! GEN-39 (GEN-39e). The hgraph writer for a lowered dispatch call. The outer
//! wiring function takes the public arguments once, in their usual order.
//! Each child calls its own implementation in that implementation's order.

use hgl_analyser::Type;
use hgl_lower::selection::{Built, Graph};
use hgl_lower::services::BodyId;
use hgl_lower::wire::{Call, Dispatched, Plan};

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

impl Emitter<'_> {
    /// GEN-39e.7: use the same instance name at the call and definition.
    pub(super) fn view_suffix(&self, instance: Option<&str>) -> String {
        let (module, test) = self.view.expect("a specialized definition");
        let entry = test.map_or_else(|| "app".to_string(), |i| format!("test{i}"));
        format!("program{module}_{entry}_{}", instance.unwrap_or("base"))
    }

    /// TST-14: an ordinary caller of a specialized graph follows its entry.
    pub(super) fn call_suffix(&self, body: BodyId, instance: Option<String>) -> Option<String> {
        if let Some(view) = self.view
            && self
                .graphs
                .dispatch_programs(body)
                .is_some_and(|views| views.contains(&view))
        {
            return Some(self.view_suffix(instance.as_deref()));
        }
        instance
    }

    /// GEN-39e.7, FN-3: account for sinks reachable in this program.
    pub(super) fn holds_sink_for(&self, graph: &Graph) -> bool {
        self.view
            .map_or(graph.holds_sink, |view| graph.holds_sink_for(view))
    }

    /// GEN-39e.7, FN-9: only a reachable failure delays composition.
    pub(super) fn deferred(&self, built: &Built) -> bool {
        self.view.map_or_else(
            || built.on_activation(),
            |view| built.on_activation_in(view),
        )
    }

    /// The graph's local wiring function, or the entry's namespace helper.
    pub(super) fn dispatch_call(
        &mut self,
        call: &Call,
        dispatch: &Dispatched,
        form: ResultForm,
    ) -> Option<String> {
        let Some((view, plan)) = self
            .view
            .and_then(|view| dispatch.plan(view).map(|plan| (view, plan)))
        else {
            return Some(self.missing_reason(call.operation, &reasons::DISPATCH_UNUSED));
        };
        if plan.rounds.contains(&view) || plan.enters.contains(&view) {
            return Some(self.missing_reason(call.operation, &reasons::DISPATCH_ROUND));
        }
        let at = call.operation;
        let name = format!("{}{}", self.entry_name("dispatch", at), self.temporary());
        let Some(first) = plan.arms.first() else {
            return Some(self.missing_reason(at, &reasons::DISPATCH_EMPTY));
        };
        let plain = plan.plain(view).is_some();
        let mut bodies = Vec::new();
        for arm in &plan.arms {
            let id = arm.callee.declaration()?;
            bodies.push(arm.instance.map_or(BodyId::Declared(id), BodyId::Instance));
        }
        let sink = bodies.iter().any(|&id| self.graphs.holds_sink_in(id, view));
        let holds = if plain {
            Default::default()
        } else {
            self.dispatch_holds(bodies)
        };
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
            .or(dispatch.result.as_ref());
        // TIME-9a.1: an erased switch boundary cannot carry GivenSource.
        if !plain
            && (result.is_some_and(|ty| self.keeps_given(ty))
                || call.inputs.iter().enumerate().any(|(i, input)| {
                    i != selector
                        && input.constant.is_none()
                        && self.keeps_given(&first.inputs[i].ty)
                }))
        {
            return Some(self.missing_reason(at, &reasons::PLAIN_ABSTRACT));
        }
        let (returns, schema) = if let Some(ty) = result {
            let schema = self.temporal_schema(ty, at)?;
            (format!("::hgraph::Port<{schema}>"), schema)
        } else {
            let schema = if holds.any() {
                format!("{}::Nothing", super::services::LIBRARY)
            } else {
                "void".into()
            };
            ("void".into(), schema)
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
        if holds.any() {
            body.push_str(&format!(
                "        const {}::Children children_;\n",
                super::services::LIBRARY
            ));
        }
        for (number, arm) in plan.arms.iter().enumerate() {
            let id = arm.callee.declaration()?;
            let fallible = matches!(arm.result, Some(Type::Result { .. }));
            let read = if fallible { form } else { ResultForm::Whole };
            let (target, graph) = self.placed_call(id, arm.instance, call.variant, read);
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
            // GEN-6, GEN-39b: adapt the candidate to the public connection.
            let invoke = if let (Some(ty), Some(own)) = (result, &arm.result)
                && read == ResultForm::Whole
                && ty != own
            {
                match ty {
                    Type::Nullable(inner) => {
                        if self.struct_widening(inner, ty, at) {
                            return None;
                        }
                        // GEN-6: T -> result<T, error>? needs a success
                        // before TYPE-14 can widen the resulting port.
                        let payload = if let Type::Result { .. } = inner.as_ref()
                            && inner.as_ref() != own
                        {
                            let success = self.temporal_schema(inner, at)?;
                            format!("::hglrt::dispatch_result<{success}>(wiring_, {invoke})")
                        } else {
                            invoke
                        };
                        format!("({payload}).as<{schema}>()")
                    }
                    _ => format!("::hglrt::dispatch_result<{schema}>(wiring_, {invoke})"),
                }
            } else {
                invoke
            };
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
            let deferred = self.deferred(&arm.built);
            let output = if let Some(ty) = result {
                self.selection_result("wiring_", invoke, Some(ty), deferred)
            } else {
                invoke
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
            let branch = if result.is_none() {
                holds.sink_graph(&branch)
            } else {
                branch
            };
            let compiled = if deferred {
                let compose = control::composer(
                    &branch,
                    &label,
                    Some("shaped_.shapes"),
                    given.iter().cloned(),
                    &holds,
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
            let port = format!("::hgraph::Port<void>{{wiring_, {switch}}}.as<{schema}>()");
            if result.is_some() {
                body.push_str(&format!(
                    "        const auto selected_ = {};\n",
                    holds.named(port)
                ));
                if sink {
                    body.push_str("        ::hglrt::keep(wiring_, selected_);\n");
                }
                body.push_str(
                    "        return ::hglrt::selected_result(wiring_, key_, selected_);\n",
                );
            } else if holds.any() {
                body.push_str(&format!("        {};\n", holds.sink(&port, &schema)));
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
