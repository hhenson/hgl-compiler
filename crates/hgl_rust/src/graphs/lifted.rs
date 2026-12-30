//! FN-6. Adapt scalar wires and settings to a lowered ordinary function.
use super::{STR, Writer, natives, place};
use hgl_lower::wire::Lifted;
use std::fmt::Write as _;

#[derive(Default)]
struct Ports {
    types: String,
    names: String,
    views: String,
    wires: String,
    endpoints: String,
    guards: Vec<String>,
    fields: String,
    settings: String,
    keys: String,
    shape: String,
    arguments: Vec<String>,
}

impl Writer<'_> {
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
        let Some(ports) = self.ports(lifted, name, &types) else {
            return String::new();
        };
        let result = function.result.as_ref().map(|ty| self.scalar(ty, at));
        self.piece
            .reach
            .uses
            .insert((id.0, id.1, function.of.instance.clone()));
        let path = self.names.path(self.module, id, instance);
        let key = format!(
            "{}:{}:{}",
            id.0,
            self.names.function(id, instance),
            ports.shape
        );
        let args = ports.arguments.join(", ");
        self.adapt(ports, name, &key, at, result, &format!("{path}({args})?"))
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

    fn ports(
        &mut self,
        lifted: &Lifted,
        name: &str,
        types: &[&hgl_analyser::Type],
    ) -> Option<Ports> {
        let at = lifted.at;
        let call = &lifted.call;
        if call.inputs.len() != types.len() || !call.publishes.is_empty() {
            self.decline(at, format!("the lifted signature of `{name}`"));
            return None;
        }
        let mut ports = Ports::default();
        for (slot, input) in call.inputs.iter().enumerate() {
            let from = match &input.from {
                Ok(from) => self.operand(from, at),
                Err(error) => {
                    self.refuse(error);
                    return None;
                }
            };
            let ty = self.scalar(types[slot], at);
            let port = format!("p{slot}");
            if let Some(Some(admit)) = input.written.and_then(|i| lifted.admits.get(i)) {
                let wire_ty = self.scalar(&admit.input, at);
                if admit.holds_back
                    || admit.entries.is_some()
                    || !input.reads.is_empty()
                    || !(wire_ty == ty || (wire_ty == "i64" && ty == "f64"))
                {
                    self.decline(at, format!("the reader of `{name}`"));
                    return None;
                }
                let _ = write!(ports.types, "{wire_ty}, ");
                let _ = write!(ports.views, "In<'_, {wire_ty}>, ");
                let _ = write!(ports.names, "{port}, ");
                let _ = write!(ports.wires, "{from}, ");
                let _ = write!(ports.endpoints, "{from}.node(), ");
                ports.shape.push('w');
                let mut value = format!("{port}.value().cloned()");
                if wire_ty != ty {
                    value.push_str(".map(|v| v as f64)");
                }
                if let Some(fallback) = &admit.fallback {
                    let default = self.operand(fallback, at);
                    let _ = write!(value, ".or_else(|| Some({default}))");
                }
                ports.guards.push(format!("let Some({port}) = {value}"));
                ports.arguments.push(port);
            } else {
                ports.shape.push('c');
                let _ = write!(ports.fields, "{port}: {ty}, ");
                let from = if ty == "f64"
                    && input
                        .configuration_source()
                        .is_some_and(|(given, _, _)| super::scalar_type(given) == Some("i64"))
                {
                    format!("({from} as f64)")
                } else {
                    from
                };
                let _ = write!(ports.settings, "{port}: {from}, ");
                let key = if ty == STR {
                    format!("settings_value.{port}.clone()")
                } else {
                    format!("::hgl_engine::Wiring::setting_bits(settings_value.{port})")
                };
                let _ = write!(ports.keys, "{key}, ");
                ports.arguments.push(format!("settings.{port}.clone()"));
            }
        }
        if ports.shape.matches('c').count() > 12 {
            self.decline(at, "a lifted function with more than twelve settings");
            return None;
        }
        if ports.guards.is_empty() || ports.guards.len() > 12 {
            self.decline(at, "a lifted function outside the supported input count");
            return None;
        }
        Some(ports)
    }

    /// FN-6. Define the engine piece in the graph or test that wires it.
    fn adapt(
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
            types,
            views,
            names,
            wires,
            endpoints,
            guards,
            fields,
            settings,
            keys,
            ..
        } = ports;
        let valid = guards.join(" && ");
        let _ = writeln!(self.nodes, "    stored! {{ struct Value{n} {{}} }}
    stored! {{ struct Settings{n} {{ {fields} }} }}
    impl Piece for Value{n} {{
        const DESC: &'static NodeDesc = &NodeDesc {{ name: {name:?}, at: {at} }};
        {sink}
        type Consts = Settings{n};
        type In = ({types});
        type Out = {result};
        fn init(_: &Self::Consts) -> Result<Self, Fault> {{ Ok(Self {{}}) }}
        fn run(&mut self, settings: &Self::Consts, ({names}): ({views}), out: &mut Out<'_, Self::Out>, _: &mut Cx<'_>) -> Result<(), Fault> {{
            if {valid} {{
                out.write({body});
            }}
            Ok(())
        }}
    }}");
        format!(
            "{{ let settings_value = Settings{n} {{ {settings} }}; let settings_key = ({keys}); wiring.value_call::<Value{n}, _, _>({key:?}, settings_value, ({wires}), [{endpoints}], settings_key) }}"
        )
    }
}
