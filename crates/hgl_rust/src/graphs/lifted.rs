//! FN-6. Adapt scalar wires and settings to a lowered ordinary function.
use super::{STR, Writer, natives, place};
use crate::collections::Keyed;
use crate::composites::{OUTCOME, failure_type};
use crate::nodes::{self, Cycle};
use crate::roles::{MOST_INPUTS, MOST_SETTINGS};
use crate::windows::Window;
use hgl_analyser::{Argument, Scalar, Type};
use hgl_lower::code::FormatPart;
use hgl_lower::operations::OperationId;
use hgl_lower::wire::Lifted;
use std::fmt::Write as _;

mod collections;

/// What the piece of a lifted call is made of.
#[derive(Default)]
pub(super) struct Ports {
    /// The statements that bind the connections of an input with parts.
    before: String,
    /// An input has parts, whose views have no name of their own.
    grouped: bool,
    /// The body names the time of the cycle.
    timed: bool,
    types: String,
    names: String,
    views: String,
    wires: String,
    endpoints: String,
    guards: Vec<String>,
    bindings: String,
    fields: String,
    settings: String,
    keys: String,
    pub(super) shape: String,
    pub(super) arguments: Vec<String>,
    /// How the output takes the result, where that is a collection: the method, and what is
    /// called on the result before.
    publish: Option<(&'static str, &'static str)>,
}

impl Writer<'_> {
    /// COLL-1, FN-11. Count in place only after the minimum is reached.
    pub(super) fn window_length(&mut self, lifted: &Lifted) -> Option<String> {
        let [Some(admit)] = lifted.admits.as_slice() else {
            return None;
        };
        let window = Window::of(self.lowered.program, &admit.input)?;
        let ports = self.ports(lifted, "len", &[&admit.input])?;
        let key = format!("len:{}", window.text());
        Some(self.adapt(
            ports,
            "len",
            &key,
            lifted.at,
            Some("i64"),
            "i64::try_from(p0.count()).unwrap_or(i64::MAX)",
        ))
    }

    pub(super) fn value_call(&mut self, lifted: &Lifted, id: (usize, usize), name: &str) -> String {
        let call = &lifted.call;
        let at = lifted.at;
        let instance = call.instance.and_then(|i| self.lowered.instances.at(i));
        let suffix = instance.map(|i| i.suffix.as_str());
        let Some(function) = self.lowered.functions.get(id, suffix) else {
            self.decline(at, format!("the lifted call of `{name}`"));
            return String::new();
        };

        let types = function
            .locals
            .iter()
            .take(function.parameters)
            .map(|l| &l.ty)
            .collect::<Vec<_>>();
        let Some(mut ports) = self.ports(lifted, name, &types) else {
            return String::new();
        };
        let result = function.result.as_ref();
        let result = result.map(|ty| self.lifted_result(ty, at, &mut ports));
        let result = result.as_deref();
        // The crate and the name in it tell one function from another.
        let key = format!(
            "{}:{}:{}",
            self.names.home(id, instance),
            self.names.function(id, instance),
            ports.shape
        );
        let args = ports.arguments.join(", ");
        if natives::boolean_equality(
            self.names.core == Some(id.0),
            &self.lowered.program.modules[id.0].declarations[id.1],
            call.callee.generics(),
        ) {
            let body =
                nodes::boolean_equality(self.lowered, self.names, self.module, function, &args);
            let result_text = self.piece.expression(body);
            return self.adapt(ports, name, &key, at, result, &result_text);
        }
        self.piece
            .uses((id.0, id.1, function.of.instance.clone()), at);
        let path = self.names.path(self.module, id, instance);
        // ERR-17.3, ERR-17.5. A false `expect` fails at the lifted call.
        let placed = nodes::called_at(function, &place(self.lowered, self.module, at));
        let body = format!("{path}({args}){placed}?");
        self.adapt(ports, name, &key, at, result, &body)
    }

    /// FMT-6, FN-11. A lifted call of the native `format` is a node that writes
    /// the text each time an argument ticks. `None` for any other call.
    pub(super) fn format_call(&mut self, lifted: &Lifted, name: &str) -> Option<String> {
        let (mut locals, value) = lifted.formatted(self.lowered)?;
        // The entries of one pack have one name (FN-8), and Rust needs several.
        for (index, local) in locals.iter_mut().enumerate() {
            local.name = format!("argument{index}");
        }
        // The locals are in the order of evaluation, and the ports in that of
        // the parameters.
        let order = lifted.call.evaluation_order();
        let slots: Vec<usize> = order.into_iter().map(|(slot, _)| slot).collect();
        let types: Vec<_> = (0..slots.len())
            .filter_map(|slot| {
                let local = slots.iter().position(|&at| at == slot)?;
                locals.get(local).map(|local| &local.ty)
            })
            .collect();
        let Some(mut ports) = self.ports(lifted, name, &types) else {
            return Some(String::new());
        };
        let mut body = String::from("{ ");
        for (slot, local) in slots.iter().zip(&locals) {
            let _ = write!(body, "let {} = {}; ", local.name, ports.arguments[*slot]);
        }
        let text = nodes::expression(
            self.lowered,
            self.names,
            self.module,
            (&locals, &value),
            Cycle::Given,
        );
        body.push_str(&self.piece.expression(text));
        body.push_str(" }");
        // FN-3. Two calls are one node only where the same port fills each place.
        // The order of the places says so. That of the arguments does not, as a
        // name may stand anywhere among them (FMT-2).
        let plan = value.format()?;
        // FMT-9. Only a text that asks for it reads the time.
        let timed = |part: &FormatPart| matches!(part, FormatPart::Clock { name, .. } if name == "engine_time");
        ports.timed = plan.parts.iter().any(timed);
        let filled: Vec<_> = plan
            .parts
            .iter()
            .filter_map(|part| match part {
                FormatPart::Field { argument, .. } => {
                    Some(slots[plan.arguments[*argument].written].to_string())
                }
                FormatPart::Text(_) | FormatPart::Clock { .. } => None,
            })
            .collect();
        // FN-3. `format` takes a value of any type, so its name does not say what
        // the bits of a setting mean: `true` and `1` have the same. The engine
        // tells the types of the connections apart itself, but for two structs with
        // fields of the same types.
        let constants: Vec<_> = ports
            .shape
            .chars()
            .zip(&types)
            .filter(|&(port, ty)| {
                port == 'c' || super::scalar_type(self.lowered.program, ty).is_none()
            })
            .map(|(_, ty)| super::texts::named(self.lowered.program, ty))
            .collect();
        let key = format!(
            "format:{:?}:{}:{}:{}",
            plan.pattern,
            filled.join(","),
            ports.shape,
            constants.join(",")
        );
        Some(self.adapt(ports, name, &key, lifted.at, Some(STR), &body))
    }

    /// OPS-5. Each expanded operand participates in admission before reduction.
    pub(super) fn boolean_pack(
        &mut self,
        lifted: &Lifted,
        native: &natives::Native,
        row: usize,
    ) -> String {
        let boolean = hgl_analyser::Type::Scalar(hgl_analyser::Scalar::Bool);
        let types = vec![&boolean; lifted.call.inputs.len()];
        let Some(ports) = self.ports(lifted, native.name, &types) else {
            return String::new();
        };
        let key = format!("boolean:{row}:{}", ports.shape);
        let body = format!(
            "{{ let values = &[{}]; {} }}",
            ports.arguments.join(", "),
            native.rust
        );
        self.piece.rules = true;
        self.adapt(ports, native.name, &key, lifted.at, Some("bool"), &body)
    }

    /// NUM-4, NUM-11. Use the same checked comparison as an ordinary call.
    pub(super) fn numeric_equality(
        &mut self,
        lifted: &Lifted,
        signature: &hgl_analyser::Signature,
        native: &natives::Native,
        row: usize,
    ) -> String {
        let types = signature
            .parameters
            .iter()
            .map(|p| &p.ty)
            .collect::<Vec<_>>();
        let Some(ports) = self.ports(lifted, "eq_", &types) else {
            return String::new();
        };
        let args = hgl_lower::operations::provider_order(signature, true)
            .map(|(i, _)| ports.arguments[i].as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let key = format!("numeric:{row}:{}", ports.shape);
        self.piece.rules = true;
        let body = format!(
            "{}({args}).map_err(|fault| Fault::new(fault.code(), Self::DESC.at))?",
            native.tolerance_body()
        );
        self.adapt(ports, "eq_", &key, lifted.at, Some("bool"), &body)
    }

    /// The Rust type of a value that a lifted function takes or gives: a scalar, an enum,
    /// an `error` or a `result` (TYPE-7, TYPE-13).
    fn lifted_type(&mut self, ty: &Type, at: hgl_diagnostics::Location) -> String {
        failure_type(self.lowered.program, ty).unwrap_or_else(|| self.single(ty, at).to_owned())
    }

    /// TYPE-7, OPS-6, OPS-7, FN-6. A lifted conversion between a member of an enum and its
    /// name or its number. `None` for any other call.
    pub(super) fn enum_conversion(&mut self, lifted: &Lifted, id: OperationId) -> Option<String> {
        let row = id.get();
        let [Argument::Type(ty), ..] = lifted.call.callee.generics() else {
            return None;
        };
        if row.name != "convert" {
            return None;
        }
        let number = Type::Scalar(Scalar::I64);
        let program = self.lowered.program;
        let (taken, given, made) = match (row.parameters, row.result?) {
            (["E"], "str") => (ty, STR.to_owned(), nodes::name_of(program, ty, "p0")?),
            (["E"], "i64") => (ty, "i64".to_owned(), nodes::number_of(program, ty, "p0")?),
            (["i64"], "E") => {
                let made = nodes::member_of(program, ty, "p0")?;
                let made = format!("({made}).taken(Self::DESC.at)?");
                (&number, self.single(ty, lifted.at).to_owned(), made)
            }
            (["i64"], "result<E, error>") => {
                let given = format!("{OUTCOME}<{}>", self.single(ty, lifted.at));
                (&number, given, nodes::member_of(program, ty, "p0")?)
            }
            _ => return None,
        };
        let Some(ports) = self.ports(lifted, row.name, &[taken]) else {
            return Some(String::new());
        };
        // FN-3. The name of the enum says what the places and the numbers mean.
        let (of, to) = (super::texts::named(program, ty), row.result?);
        let key = format!("convert:{of}:{to}:{}", ports.shape);
        Some(self.adapt(ports, row.name, &key, lifted.at, Some(&given), &made))
    }

    pub(super) fn ports(
        &mut self,
        lifted: &Lifted,
        name: &str,
        types: &[&hgl_analyser::Type],
    ) -> Option<Ports> {
        self.ports_as(lifted, name, types, false)
    }

    /// The same, with each set and dictionary `in_place`: as the engine's own, and not as
    /// a list of its members or entries.
    fn ports_as(
        &mut self,
        lifted: &Lifted,
        name: &str,
        types: &[&hgl_analyser::Type],
        in_place: bool,
    ) -> Option<Ports> {
        let at = lifted.at;
        let call = &lifted.call;
        if call.inputs.len() != types.len() || !call.publishes.is_empty() {
            self.decline(at, format!("the lifted signature of `{name}`"));
            return None;
        }
        let mut ports = Ports::default();
        // EXPR-2, ERR-9. Diagnose and evaluate in written order, but bind
        // the wires, settings and arguments in the signature's order.
        let mut ordered = Vec::new();
        // The way from the connections of an input with parts to that of each.
        let mut leaves = std::collections::HashMap::new();
        // FMT-5, DBG-3. Text is made of a value of any type.
        let any = self.makes_text(lifted);
        for (slot, input) in call.evaluation_order() {
            let stream = self.is_stream(lifted, types[slot]);
            let from = match &input.from {
                Ok(from) if stream => self.stream_operand(from, at),
                // EXPR-2. What is worked out keeps its turn, whatever its slot is.
                Ok(from)
                    if let Some(name) = self.in_turn(
                        (slot, from),
                        Some(types[slot]),
                        &call.inputs,
                        &mut ports.before,
                    ) =>
                {
                    name
                }
                Ok(from) => self.operand(from, at),
                Err(error) => {
                    self.refuse(error);
                    return None;
                }
            };

            let admission = input
                .written
                .and_then(|i| lifted.admits.get(i))
                .and_then(Option::as_ref);
            // FN-11, FN-12. The view is absent until the minimum. An
            // ordinary list parameter owns its snapshot for the call.
            if let Some(admit) = admission
                && let Some(window) = Window::of(self.lowered.program, &admit.input)
            {
                let port = format!("p{slot}");
                if admit.fallback.is_some() || !input.reads.is_empty() {
                    self.decline(at, format!("the reader of `{name}`"));
                    return None;
                }
                ports
                    .guards
                    .push(format!("let Some({port}) = {port}.values()"));
                if let Type::List { element, .. } = types[slot] {
                    // FN-12. Cloning cannot turn a fixed row in a window
                    // element into the Vec a value function takes.
                    if nodes::ordinary_type(self.lowered.program, element).as_ref()
                        != Some(&window.element)
                    {
                        self.decline(at, format!("the window element of `{name}`"));
                        return None;
                    }
                    let _ = writeln!(
                        ports.bindings,
                        "let {port} = {port}.cloned().collect::<::std::vec::Vec<_>>();"
                    );
                } else if types[slot] != &admit.input {
                    self.decline(at, format!("the window argument of `{name}`"));
                    return None;
                }
                ordered.push((slot, input, from, "()".to_owned(), Some(window.text())));
                continue;
            }
            // FN-11, FN-12. A set or a dictionary is given once it is valid.
            if let Some(admit) = admission
                && let Some((endpoint, read)) =
                    self.collection_port(slot, types[slot], admit, in_place)
            {
                if admit.fallback.is_some() || !input.reads.is_empty() || admit.entries.is_some() {
                    self.decline(at, format!("the reader of `{name}`"));
                    return None;
                }
                ports.guards.push(format!("let Some(p{slot}) = {read}"));
                if !in_place
                    && let Some(keyed @ Keyed::List(_)) =
                        Keyed::of(self.lowered.program, &admit.input)
                {
                    let whole = collections::unset_fails(&keyed.whole(&format!("p{slot}")));
                    let _ = writeln!(ports.bindings, "let p{slot} = {whole};");
                }
                ordered.push((slot, input, from, "()".to_owned(), Some(endpoint)));
                continue;
            }
            // FN-12. A value function is given one with parts once it can be read whole. A call
            // that needs only its length or its entries can be made before that.
            if let Some(admit) = admission
                && (any || !(in_place || stream || admit.structure_only))
                && let Some(whole) = self.whole_input(types[slot], admit, (slot, at))
                && input.reads.is_empty()
            {
                ports.guards.push(whole.guard);
                let mut from = from;
                if let Some(apart) = whole.apart {
                    ports.grouped = true;
                    let _ = write!(ports.before, "let default_arg_{slot} = {from}; ");
                    let _ = write!(ports.before, "let default_arg_{slot} = {apart}; ");
                    from = format!("default_arg_{slot}");
                }
                leaves.insert(slot, whole.leaves);
                ordered.push((slot, input, from, "()".to_owned(), Some(whole.ty)));
                continue;
            }
            // OUT-1. A setting says which of the two it is.
            let setting = nodes::setting(self.lowered.program, types[slot])
                .filter(|_| admission.is_none() && !stream);
            let ty = if stream {
                "bool".to_owned()
            } else if let Some(setting) = setting {
                setting.ty
            } else {
                self.lifted_type(types[slot], at)
            };
            let wire = if let Some(admit) = admission {
                let wire_ty = self.lifted_type(&admit.input, at);
                if admit.holds_back
                    || admit.entries.is_some()
                    || !input.reads.is_empty()
                    || !(wire_ty == ty || (wire_ty == "i64" && ty == "f64"))
                {
                    self.decline(at, format!("the reader of `{name}`"));
                    return None;
                }
                let fallback = admit
                    .fallback
                    .as_ref()
                    .map(|operand| self.fallback(operand, at, Some(&ty)));
                let port = format!("p{slot}");
                let mut value = format!("{port}.value().cloned()");
                if wire_ty != ty {
                    value.push_str(".map(|v| v as f64)");
                }
                if let Some(default) = fallback {
                    // FN-11. Check every required input before evaluating a fallback.
                    let _ = writeln!(
                        ports.bindings,
                        "let {port} = match {value} {{ Some(value) => value, None => {default} }};"
                    );
                } else {
                    ports.guards.push(format!("let Some({port}) = {value}"));
                }
                Some(wire_ty)
            } else if failure_type(self.lowered.program, types[slot]).is_some() {
                self.decline(at, format!("a constant `{}` of `{name}`", types[slot]));
                return None;
            } else {
                None
            };
            ordered.push((slot, input, from, ty, wire));
        }
        ordered.sort_by_key(|entry| entry.0);
        for (slot, input, from, ty, wire) in ordered {
            let port = format!("p{slot}");
            if let Some(wire_ty) = wire {
                let _ = write!(ports.types, "{wire_ty}, ");
                let _ = write!(ports.views, "In<'_, {wire_ty}>, ");
                let _ = write!(ports.names, "{port}, ");
                let _ = write!(ports.wires, "{from}, ");
                for leaf in leaves.remove(&slot).unwrap_or_else(|| vec![String::new()]) {
                    let _ = write!(ports.endpoints, "{from}{leaf}.node(), ");
                }
                ports.shape.push('w');
                ports.arguments.push(port);
            } else {
                ports.shape.push('c');
                let _ = write!(ports.fields, "{port}: {ty}, ");
                let from = if ty == "f64"
                    && input.configuration_source().is_some_and(|(given, _, _)| {
                        super::scalar_type(self.lowered.program, given) == Some("i64")
                    }) {
                    format!("({from} as f64)")
                } else {
                    from
                };
                let _ = write!(ports.settings, "{port}: {from}, ");
                let held = format!("settings_value.{port}");
                let key = match nodes::setting(self.lowered.program, types[slot]) {
                    Some(setting) if ty != "bool" => setting.key(&held),
                    _ => format!("::hgl_engine::Wiring::setting_bits({held})"),
                };
                let _ = write!(ports.keys, "{key}, ");
                ports
                    .arguments
                    .push(if self.is_stream(lifted, types[slot]) {
                        nodes::stream(&format!("settings.{port}"))
                    } else {
                        format!("settings.{port}.clone()")
                    });
            }
        }
        if ports.shape.matches('c').count() > MOST_SETTINGS {
            self.decline(at, "a lifted function with more than twelve settings");
            return None;
        }
        if !(1..=MOST_INPUTS).contains(&ports.shape.matches('w').count()) {
            self.decline(at, "a lifted function outside the supported input count");
            return None;
        }
        Some(ports)
    }

    /// FN-6. Define the engine piece in the graph or test that wires it.
    pub(super) fn adapt(
        &mut self,
        ports: Ports,
        name: &str,
        key: &str,
        at: hgl_diagnostics::Location,
        result: Option<&str>,
        body: &str,
    ) -> String {
        let sink = if result.is_none() {
            "const SINK: bool = true;"
        } else {
            ""
        };
        let result = result.unwrap_or("()");
        self.piece.engine.extend(natives::ENGINE);
        let at = place(self.lowered, self.module, at);
        let n = self.node_count;
        self.node_count += 1;
        let Ports {
            before,
            grouped,
            timed,
            types,
            views,
            names,
            wires,
            endpoints,
            guards,
            bindings,
            fields,
            settings,
            keys,
            publish,
            ..
        } = ports;
        let publish = match publish {
            Some((method, "")) => format!("out.{method}({body}, Self::DESC.at)?;"),
            Some((method, made)) => format!("out.{method}(({body}){made}, Self::DESC.at)?;"),
            None => format!("out.write({body});"),
        };
        let valid = if guards.is_empty() {
            "true".to_owned()
        } else {
            guards.join(" && ")
        };
        let views = if grouped {
            "<Self::In as ::hgl_engine::Inputs>::Views<'_>".to_owned()
        } else {
            format!("({views})")
        };
        let (context, now) = if timed {
            let now = format!("let {} = context.now();\n                ", nodes::CYCLE);
            ("context", now)
        } else {
            ("_", String::new())
        };
        let _ = writeln!(self.nodes, "    stored! {{ struct Value{n} {{}} }}
    stored! {{ struct Settings{n} {{ {fields} }} }}
    impl Piece for Value{n} {{
        const DESC: &'static NodeDesc = &NodeDesc {{ name: {name:?}, at: {at} }};
        {sink}
        type Consts = Settings{n};
        type In = ({types});
        type Out = {result};
        fn init(_: &Self::Consts) -> Result<Self, Fault> {{ Ok(Self {{}}) }}
        #[allow(unused_parens, unused_braces)]
        fn run(&mut self, settings: &Self::Consts, ({names}): {views}, out: &mut Out<'_, Self::Out>, {context}: &mut Cx<'_>) -> Result<(), Fault> {{
            if {valid} {{
                {now}{bindings}{publish}
            }}
            Ok(())
        }}
    }}");
        format!(
            "{{ {before}let settings_value = Settings{n} {{ {settings} }}; let settings_key = ({keys}); wiring.value_call::<Value{n}, _, _>({key:?}, settings_value, ({wires}), [{endpoints}], settings_key) }}"
        )
    }
}
