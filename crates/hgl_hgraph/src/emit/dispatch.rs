//! GEN-39 (GEN-39e). The hgraph writer for a lowered dispatch call. The outer
//! wiring function takes the public arguments once, in their usual order.
//! Each child calls its own implementation in that implementation's order.
//!
//! A call that leads into a round, and each call on it, takes its children from
//! one table of layouts (GEN-39g.6, `hglrt::Round`). Each of these calls gives a
//! layout the same connections: the selector as the declared `atomic<S>`, and one
//! source for each input. A client of a service in a layout reads and writes the
//! run's own object of the instance (SVC-11, `hglrt/services.h`), so it needs no
//! input of the layout.

use hgl_analyser::Type;
use hgl_lower::selection::Graph;
use hgl_lower::services::BodyId;
use hgl_lower::wire::{Call, Dispatched, LAYOUTS, Plan};

use super::lists::fixed_list;
use super::structs::unheld_leaf;
use super::windows::holds_window;
use super::{Emitter, configuration, names, nodes::ResultForm, reasons};

/// The outer wiring parameters and the corresponding child boundary.
/// HGraph takes all connections first, followed by scalar captures.
struct Inputs {
    parameters: Vec<String>,
    child: Vec<String>,
    given: Vec<String>,
    sources: Vec<String>,
    values: Vec<String>,
    /// The selector's connection as the call has it, by its parameter's name.
    what: String,
    /// The schemas of the selector at the call and in a child.
    selector_schema: String,
    child_selector: String,
}

/// How a call of a dispatch has its implementations.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// GEN-39e.5: the one implementation, wired in place.
    Plain,
    /// GEN-39e: a `switch_` over children of its own.
    Switch,
    /// GEN-39g: a `switch_` over the layouts of a round, which the call opens
    /// where it `enters` the round.
    Round { enters: bool },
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
        let at = call.operation;
        let name = format!("{}{}", self.entry_name("dispatch", at), self.temporary());
        let one = plan.plain(view).is_some();
        let form_of = if plan.enters.contains(&view) {
            Form::Round { enters: true }
        } else if plan.rounds.contains(&view) {
            Form::Round { enters: false }
        } else if one {
            Form::Plain
        } else {
            Form::Switch
        };
        let plain = form_of == Form::Plain;
        let round = matches!(form_of, Form::Round { .. });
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
        let window_result = round && matches!(dispatch.result, Some(Type::RollingWindow { .. }));
        if round
            && !window_result
            && let Some(window) = dispatch
                .result
                .as_ref()
                .filter(|ty| holds_window(self.program, ty))
        {
            // TYPE-11: a composite terminal still copies changes and loses the
            // history of a window inside it (#4586).
            return Some(
                self.missing_reason(at, reasons::with(&reasons::DISPATCH_ROUND_TYPE, &[window])),
            );
        }
        let selector = dispatch.selector;
        let Inputs {
            mut parameters,
            child,
            given,
            sources,
            values,
            what,
            selector_schema,
            child_selector,
        } = self.dispatch_inputs(call, dispatch, form_of)?;
        let mut definitions = String::new();
        let mut body = String::new();
        let result = call
            .publishes
            .first()
            .map(|read| &read.ty)
            .or(dispatch.result.as_ref());
        // TIME-9a.1: a child keeps the struct given for an input beside the
        // selector, and the call has the one that all the children give.
        let keeps = !plain
            && (result.is_some_and(|ty| self.keeps_given(ty))
                || call.inputs.iter().enumerate().any(|(i, input)| {
                    i != selector
                        && input.constant.is_none()
                        && self.keeps_given(&dispatch.inputs[i])
                }));
        // GEN-39g.6: calls of a round that give other structs share a layout.
        if keeps && round {
            return Some(self.missing_reason(at, &reasons::PLAIN_ABSTRACT));
        }
        // SVC-13: a child that holds a client is named by its result, so one
        // with none is given one that never ticks. GEN-39g.6: the calls of a round
        // share a layout and may hold other clients, so in a program with a service
        // each of them has that form.
        let silent =
            result.is_none() && (holds.any() || (round && !self.services.instances().is_empty()));
        self.piece.services |= silent;
        let (returns, schema) = if let Some(ty) = result {
            let schema = self.temporal_schema(ty, at)?;
            (format!("::hgraph::Port<{schema}>"), schema)
        } else {
            let schema = if silent {
                format!("{}::Nothing", super::services::LIBRARY)
            } else {
                "void".into()
            };
            ("void".into(), schema)
        };
        if plan.arms.is_empty() {
            // GEN-39d–f: no child can run. Keep the selector check alive even
            // when nothing reads the result, so an unknown struct still fails.
            for (index, parameter) in parameters.iter_mut().skip(1).enumerate() {
                if index != selector {
                    parameter.insert_str(0, "[[maybe_unused]] ");
                }
            }
            definitions = self.dispatch_key(call, dispatch, plan, &selector_schema)?;
            let parent = self.written_type(&dispatch.given, at)?;
            body = format!(
                "        using storage_ = ::hgraph::value_schema_descriptor<{parent}>::silent_storage;\n        static_cast<void>(::hgraph::value_schema_descriptor<storage_>::value_meta());\n        ::hglrt::keep(wiring_, ::hgraph::wire<choice_>(wiring_, {what}));\n"
            );
            if result.is_some() {
                body.push_str(&format!(
                    "        return ::hglrt::never<{schema}>(wiring_);\n"
                ));
            }
        } else if !plain {
            let count = sources.len();
            let inputs = sources.join(", ");
            let key = if one {
                // GEN-39e.5: nothing is chosen, and the graph starts with the
                // graph around, before the selector has a value.
                "::hglrt::constant<::hgraph::Int>(wiring_, ::hgraph::Int{0})".to_string()
            } else {
                definitions = self.dispatch_key(call, dispatch, plan, &selector_schema)?;
                format!("::hgraph::wire<choice_>(wiring_, {what})")
            };
            if keeps {
                let ports: String = call
                    .inputs
                    .iter()
                    .enumerate()
                    .filter(|(_, input)| input.constant.is_none())
                    .map(|(index, _)| format!(", {}", names::temporary("input", index)))
                    .collect();
                body = format!(
                    "        const auto key_ = {key};\n        ::hglrt::GivenBranches<{schema}> branches_{{wiring_{ports}}};\n"
                );
                if holds.any() {
                    // SVC-13: name the switch itself before its result is sampled.
                    let hold = if silent {
                        holds.sink("result_", &schema)
                    } else {
                        holds.named("result_".into())
                    };
                    body.push_str(&format!(
                        "        branches_.on_selection = [&](const auto& result_) {{ {hold}; }};\n"
                    ));
                }
            } else {
                let children = match form_of {
                    Form::Round { enters: true } => {
                        format!("const auto round_ = ::hglrt::Round::into({LAYOUTS});")
                    }
                    Form::Round { enters: false } => {
                        "const auto round_ = ::hglrt::Round::on();".to_string()
                    }
                    _ => "const auto shaped_ = ::hglrt::branch_inputs(inputs_);".to_string(),
                };
                body = format!(
                    "        const auto key_ = {key};
        const ::std::array<::hgraph::WiringPortRef, {count}> inputs_{{{inputs}}};
        {children}
        ::std::vector<::hgraph::SwitchBranchGraph> branches_;
"
                );
            }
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
                    if taken == child_selector {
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
                        self.widened_port(ty, &payload, &schema, at)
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
            let output = if window_result {
                // TYPE-11, CTRL-13: keep the window's endpoint and sample times.
                format!("::hglrt::round_window(wiring_, {invoke})")
            } else if round && result.is_some() {
                // GEN-39g.6: a layout is chosen where it was not wired, so its
                // result is always of a node of its own.
                format!("::hglrt::selected_child_result(wiring_, {invoke})")
            } else if let Some(ty) = result {
                self.selection_result("wiring_", invoke, Some(ty))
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
            let branch = if silent {
                format!("{}::Sink<{branch}>", super::services::LIBRARY)
            } else {
                branch
            };
            let configs: String = given.iter().map(|value| format!(", {value}")).collect();
            if round {
                // GEN-39g.6: the arm is told by its instance, which has the
                // generic arguments and the functions, and by its values.
                let arm = names::string(&format!("{} {target}", dispatch.name));
                let place = self.source_location(at);
                body.push_str(&format!("        branches_.push_back(round_.branch<{branch}>({number}, {arm}, {place}{configs}));\n"));
                continue;
            }
            if keeps {
                // TIME-9a.1: composed before any is closed, so that what they give
                // says which struct the call has.
                body.push_str(&format!("        branches_.add<{branch}>(::hgraph::Value{{::hgraph::Int{{{number}}}}}{configs});\n"));
                continue;
            }
            // GEN-39e.7, FN-3: compose each reachable child once during wiring.
            let compiled = format!("::hglrt::compile_branch<{branch}>(wiring_, shaped_{configs})");
            body.push_str(&format!("        branches_.push_back(::hgraph::SwitchBranchGraph{{::hgraph::Value{{::hgraph::Int{{{number}}}}}, {compiled}}});\n"));
        }
        if keeps && !plan.arms.is_empty() {
            // FN-3: a result that nothing reads does not drop a child's sink.
            let returns = if result.is_some() { "return " } else { "" };
            body.push_str(&format!(
                "        {returns}branches_.switch_(key_, {sink});\n"
            ));
        } else if !plain && !plan.arms.is_empty() {
            let sources = if round {
                // ERR-8, SVC-4: a layout is wired apart from the call on the round
                // that chooses it, so that call says which feeds its parts read.
                if holds.any() && form_of == (Form::Round { enters: false }) {
                    body.push_str(&format!("        round_.reads({{{}}});\n", holds.list()));
                }
                body.push_str("        round_.lay_out(wiring_);\n");
                "inputs_"
            } else {
                "shaped_.sources"
            };
            let switch = format!(
                "::hglrt::switch_<{schema}>(wiring_, key_, {sources}, ::std::move(branches_))"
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
                // CTRL-13: a sample says that another graph was selected, which
                // a call of one implementation never does.
                body.push_str(if one {
                    "        return selected_;\n"
                } else {
                    "        return ::hglrt::selected_result(wiring_, key_, selected_);\n"
                });
            } else if holds.any() {
                body.push_str(&format!("        {};\n", holds.sink(&port, &schema)));
            } else if silent {
                // FN-3: hgraph drops a node with a result that nothing reads.
                body.push_str(&format!("        ::hglrt::keep(wiring_, {port});\n"));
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
        form: Form,
    ) -> Option<Inputs> {
        let plain = form == Form::Plain;
        let round = matches!(form, Form::Round { .. });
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
        let child_selector = if round {
            self.temporal_schema(&Type::Atomic(Box::new(dispatch.declared.clone())), at)?
        } else {
            selector_schema.clone()
        };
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
                    self.temporal_schema(&dispatch.inputs[index], at)?
                };
                parameters.push(format!("::hgraph::Port<{schema}> {arg}"));
                let taken = dispatch.inputs[index].omission_removed();
                if index == selector {
                    child.push(format!("::hgraph::Port<{child_selector}> {arg}"));
                    // GEN-39g.6, TYPE-3: calls that give another struct share a
                    // layout, which takes the declared one.
                    sources.push(if child_selector == selector_schema {
                        format!("{arg}.erased()")
                    } else {
                        format!(
                            "::hglrt::dispatch_input<{child_selector}>(wiring_, {arg}).erased()"
                        )
                    });
                    values.push(arg);
                } else if round && matches!(taken, Type::Signal) {
                    // TYPE-12: whether separate connections make what it is given
                    // differs by call, so those tick through one source.
                    child.push(format!("::hgraph::Port<{schema}> {arg}"));
                    sources.push(format!("::hglrt::signal_source(wiring_, {arg}).erased()"));
                    values.push(arg);
                } else if round && (self.structural_parent(taken) || fixed_list(taken)) {
                    // EXPR-9, EXPR-15: whether separate connections make it
                    // differs by call, so a layout reads its parts through one.
                    child.push(format!("::hgraph::Port<{schema}> {arg}"));
                    sources.push(format!("::hglrt::designated(wiring_, {arg}).erased()"));
                    values.push(format!(
                        "::hglrt::whole_input<{schema}>(wiring_, {arg}, true)"
                    ));
                } else {
                    child.push(format!("::hgraph::Port<{schema}> {arg}"));
                    sources.push(format!("{arg}.erased()"));
                    values.push(arg);
                }
            }
        }
        child.extend(scalars);
        Some(Inputs {
            parameters,
            child,
            given,
            sources,
            values,
            what: names::temporary("input", selector),
            selector_schema,
            child_selector,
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
            // TYPE-3: a struct with no value in hgraph is held in no connection.
            if unheld_leaf(self.program, ty) {
                continue;
            }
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
