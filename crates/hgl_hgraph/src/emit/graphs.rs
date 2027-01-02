//! Writes temporal functions whose body is a graph's (FN-2: typed
//! connections and no payload read) as structs whose static `compose`
//! wires hgraph's graph. Part of the transpiler, the last stage; a family of the
//! dispatch point (`forms`) for the statements and the connections of a
//! graph. The wiring supplies dependencies for the runtime's cycle
//! scheduler (TIME-2).
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `fn add_one(value: i64) -> i64 { return value + 1 }` | a struct `n_::add_one::impl_` with `static ::hgraph::Port<TS<Int>> compose(::hgraph::Wiring& wiring_, ::hgraph::Port<TS<Int>> value, std::source_location call_site_)`, which counts the graph (`ComposedGraph`) and calls its body, `body_`, and a wiring function `w_::add_one` that calls it |
//! | A temporal parameter; a `const` one | an `hgraph::Port` of its temporal form; the value, as a value function takes it |
//! | `let x = f(a)`, a connection | `const ::hgraph::Port<S> x = ...;` |
//! | `return x` (FN-7) | `return x;`: the connection the graph gives |
//! | A call of a temporal function | its wiring function, `w_::f(wiring_, a)`; a generic one's instance's |
//! | A native temporal candidate (NATIVE-7) | the provider's `wire_<candidate>` function, with the wiring and its inputs |
//! | A lifted call, `value + 1` (FN-6); `capture` (ERR-7) | the lifting family's (`lifting`) |
//! | An `expect` line (FN-20) | a guard at the top of the graph's body, after its check of the stack and before the wiring (`expectations`) |
//! | An ordinary value where a connection is expected (FN-3) | its temporal form's constant, `::hglrt::constant<T>(wiring_, value)` |
//! | A connection of T where one of `T?` is taken (TYPE-14) | hgraph's widening of its port, `(x).as<TS<Optional<T>>>()`; given to a `ref` parameter of `T?`, the node's `REF` input designates that widened view of the producer's endpoint (FN-16); one of a struct, a tuple, a set, a dictionary or a list `::hglrt::as_nullable<S>(wiring_, x)`, the connection beside a mark that is never valid; one given for an abstract struct's `::hglrt::cast_port`, the same as of a cast, which keeps the struct given (`given`) |
//!
//! What lowering gives a graph's `if` over an ordinary value is composed
//! where it is read (`control`), and so is a block that gives a connection.

mod children;

pub(super) use children::Slot;

use hgl_analyser::hir::{AnonymousFunction, Body, Expr, LocalId, ValueCategory};
use hgl_analyser::{DeclarationKind, LocalKind, Phase, Role as CallableRole, Signature, Type};
use hgl_diagnostics::Location;
use hgl_hgraph_plan::references::Demand;
use hgl_lower::body::Lowering;
use hgl_lower::calls::DefaultValue;
use hgl_lower::choice::Block;
use hgl_lower::code::Target;
use hgl_lower::reasons as lowering;
use hgl_lower::selection::{Output, Step};
use hgl_lower::services::AdaptorBody;
use hgl_lower::wire::{self, Call, Operand, Parts, Run, Wire, Wired};

use super::Emitter;
use super::anonymous::anonymous_signature;
use super::expectations::Guard;
use super::forms::Family;
use super::keyed::holds_dictionary;
use super::names;
use super::nodes::{Context, IMPLEMENTATION, Kind, Placed, ResultForm, Role, nested};
use super::reasons;
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;

/// The function of a graph's struct that holds the graph's body, which
/// `compose` calls once it has counted the graph.
const GRAPH_BODY: &str = "body_";

/// The name of the wiring a graph's `compose`, a wiring function and an
/// eval's entry are given: hgraph's `Wiring`. No HGL name gives it
/// (`names::identifier`).
pub(super) const WIRING: &str = "wiring_";

/// FN-3, RUN-4: the location supplied by the caller to both depth checks.
pub(super) const CALL_SITE: &str = "call_site_";
/// The parameter that carries the caller's diagnostic location.
pub(super) const CALL_SITE_PARAMETER: &str = "::std::source_location call_site_";
/// The location used by generated callers that have no HGL call site.
pub(super) const CALL_SITE_DEFAULT: &str = " = ::std::source_location::current()";

/// The struct of a graph's `*_refs_` form, beside its [`IMPLEMENTATION`]
/// (FN-16).
const SPLIT_IMPLEMENTATION: &str = "impl_refs_";

/// What a `*_refs_` form that forwards a designation returns: the value
/// and the designation of its result, as a wiring-time choice gives them.
pub(super) fn routes_type(schema: &str) -> String {
    format!("::std::pair<::hgraph::Port<{schema}>, ::hgraph::Port<{schema}>>")
}

/// Both routes of `port`, returned from a form returning [`routes_type`]
/// where the result has no separate designation.
pub(super) fn same_routes(port: &str) -> String {
    format!(
        "[&] {{ const auto returned_ = {port}; return ::std::make_pair(returned_, returned_); }}()"
    )
}

/// Inputs a caller has already evaluated or wired.
#[derive(Clone, Copy, Default)]
pub(super) struct HeldInputs<'a> {
    /// Supplied arguments, indexed by their position in the call.
    pub(super) given: &'a [(usize, String)],
    /// Supplied defaults, indexed by parameter position.
    pub(super) defaults: &'a [(usize, String)],
    /// A separate designation for a supplied argument, by its index in
    /// `given`, where a boundary keeps both routes (ERR-7, FN-16).
    pub(super) references: &'a [(usize, String)],
    /// CEVAL-1, CRUN-8: a void entry ends with a call statement.
    pub(super) sink: bool,
}

impl Emitter<'_> {
    /// FN-1, TYPE-24 (3, 5): evaluate a parameter-free constant argument
    /// in one block, before any conversion to the parameter's type.
    pub(super) fn constant_operand(&mut self, operand: &Operand, text: String) -> Option<String> {
        if let Some((ty, at)) = operand.constant_configuration(self.program) {
            let ty = self.written_type(ty, at)?;
            return Some(super::values::in_one_block(&ty, &text));
        }
        Some(text)
    }

    /// FN-6: a lifted call also takes ordinary arguments as configuration.
    /// Only a parameter marked `const` calls for FN-1 constant evaluation.
    pub(super) fn input_value(&mut self, input: &wire::Input, text: String) -> Option<String> {
        match (&input.from, &input.constant) {
            (Ok(operand), Some((ty, _))) => {
                // TYPE-8, EXPR-2: eval and run may have already evaluated
                // this expression. Its conversion still happens here.
                if let Some((source, null, at)) = input.configuration_source()
                    && !self.check_any_type(ty, source, null, at)
                {
                    return None;
                }
                self.constant_operand(operand, text)
            }
            _ => Some(text),
        }
    }

    /// Writes the graph `index`, or its instance `instance`, of
    /// `signature` and `body`, which `shown` describes.
    pub(super) fn graph(
        &mut self,
        index: usize,
        instance: Option<&str>,
        signature: &Signature,
        body: &Body,
        shown: &str,
    ) {
        self.graph_serving(index, instance, signature, body, shown, None);
    }

    /// [`Emitter::graph`], or the graph of `adaptor`, which says what its
    /// body gives to instances of services (SVC-10) and calls of channels
    /// (SVC-12).
    pub(super) fn graph_serving(
        &mut self,
        index: usize,
        instance: Option<&str>,
        signature: &Signature,
        body: &Body,
        shown: &str,
        adaptor: Option<&AdaptorBody>,
    ) {
        let instances = self.instances.declared(self.module, index);
        let made = instances
            .iter()
            .find(|made| Some(made.suffix.as_str()) == instance);
        let id = super::services::body_id(self.module, index, made);
        let lowered = self.graphs.body(id).expect("lowering gives each graph");
        self.with_sites(self.services.sites(id), |emitter| {
            let body = (body, lowered);
            // GEN-39e.7, TST-14: only an entry using a plan reaches its
            // dependencies, including test-local types and refusals.
            if let Some(programs) = emitter.graphs.dispatch_programs(id) {
                for &view in programs {
                    emitter.view = Some(view);
                    let suffix = emitter.view_suffix(instance);
                    emitter.graph_text(index, instance, signature, body, shown, adaptor);
                    let piece = emitter.close();
                    emitter.instanced.push((index, suffix, piece));
                }
                emitter.view = None;
            } else {
                emitter.graph_text(index, instance, signature, body, shown, adaptor);
            }
        });
    }

    fn graph_text(
        &mut self,
        index: usize,
        instance: Option<&str>,
        signature: &Signature,
        (body, lowered): (&Body, &Lowering),
        shown: &str,
        adaptor: Option<&AdaptorBody>,
    ) {
        let program = self.program;
        let declaration = &program.modules[self.module].declarations[index];
        let at = declaration.at;
        let end = declaration.span().end;
        // FN-20: an instance's lines have its arguments in place.
        let expectations = self.expectations_of(index, instance);
        // The graph as a failure to wire it names it.
        let called = format!(
            "{}::{}",
            program.modules[self.module].path, declaration.name
        );
        let Some(text) = self.guarded_definition(
            (IMPLEMENTATION, &called),
            signature,
            (body, lowered),
            (at, end),
            expectations,
            None,
            adaptor,
        ) else {
            return;
        };
        let mut text = format!("// {shown}\n{text}");
        // ERR-7, EXPR-7, FN-16: a parameter both projected and given to a
        // reference input has a second form taking its designation apart.
        let routes = hgl_hgraph_plan::references::graph_routes(
            program,
            self.instances,
            signature,
            body,
            expectations.is_some(),
        );
        let designated = routes.designated();
        if !designated.is_empty() {
            let Some(split) = self.guarded_definition(
                (SPLIT_IMPLEMENTATION, &called),
                signature,
                (body, lowered),
                (at, end),
                expectations,
                Some(&routes),
                adaptor,
            ) else {
                return;
            };
            text.push_str(&format!("// {shown}, with separate designations\n{split}"));
        }
        let specialized = self.view.map(|_| self.view_suffix(instance));
        let placed = Placed::of(
            program,
            self.module,
            index,
            specialized.as_deref().or(instance),
        );
        let qualified = placed.qualified(program, self.module);
        let mut whole = nested(&placed.structs, &text);
        let Some((mut prototype, wiring)) = self.wiring_function(
            signature,
            &placed,
            shown,
            &format!("{qualified}::compose"),
            body,
        ) else {
            return;
        };
        whole.push_str(&wiring);
        if !designated.is_empty() {
            let Some((declaration, definition)) =
                self.split_wiring(signature, &placed, shown, body, &routes)
            else {
                return;
            };
            prototype.push_str(&declaration);
            whole.push_str(&definition);
        }
        self.piece.declaration = prototype;
        self.piece.text = whole;
    }

    /// The wiring function of a graph's `*_refs_` form: the ordinary
    /// parameters, then a designation for each it takes apart; it returns
    /// the result's value and designation where it forwards one (FN-16).
    fn split_wiring(
        &mut self,
        signature: &Signature,
        placed: &Placed,
        shown: &str,
        body: &Body,
        routes: &hgl_hgraph_plan::references::GraphRoutes,
    ) -> Option<(String, String)> {
        let program = self.program;
        let split = routes.designated();
        let local_names = names::LocalNames::of(&body.locals);
        let mut parameters = vec![format!("::hgraph::Wiring& {WIRING}")];
        let mut given = vec![WIRING.to_string()];
        let mut designations = Vec::new();
        for (local, parameter) in signature.parameters.iter().enumerate() {
            let name = local_names.local(&body.locals, local);
            if parameter.constant {
                let ty = self.written_type(&parameter.ty, parameter.at)?;
                let taken = super::values::parameter_type(program, &parameter.ty, false, &ty);
                parameters.push(format!("{taken} {name}"));
            } else {
                let schema = self.temporal_schema(&parameter.ty, parameter.at)?;
                parameters.push(format!("::hgraph::Port<{schema}> {name}"));
                if split.contains(&local) {
                    let reference = names::temporary("ref", local);
                    designations.push((format!("::hgraph::Port<{schema}> {reference}"), reference));
                }
            }
            given.push(name);
        }
        for (parameter, reference) in designations {
            parameters.push(parameter);
            given.push(reference);
        }
        let schema = match &signature.result {
            Some(result) => Some(self.temporal_schema(result, placed.at)?),
            None => None,
        };
        let result = match &schema {
            Some(schema) if !routes.forwarded.is_empty() => routes_type(schema),
            Some(schema) => format!("::hgraph::Port<{schema}>"),
            None => "void".to_string(),
        };
        let gives = if signature.result.is_some() {
            "return "
        } else {
            ""
        };
        let qualified = placed.qualified(program, self.module);
        let qualified = qualified.strip_suffix(IMPLEMENTATION).map_or_else(
            || qualified.clone(),
            |base| format!("{base}{SPLIT_IMPLEMENTATION}"),
        );
        given.push(CALL_SITE.into());
        let composed = format!("{qualified}::compose({})", given.join(", "));
        // A graph has no `ref` result (FN-16), so a pair needs no view.
        let called = if routes.forwarded.is_empty() {
            self.result_port(signature, schema.as_deref(), composed)
        } else {
            composed
        };
        let prototype = format!(
            "{result} {}({}, {CALL_SITE_PARAMETER}",
            names::split_refs_name(&placed.name),
            parameters.join(", ")
        );
        let declaration =
            format!("// {shown}, with separate designations\n{prototype}{CALL_SITE_DEFAULT});\n");
        let definition = self.debug_stamp(
            placed.at,
            format!("// {shown}, with separate designations\n{prototype})\n{{\n{INDENT}{gives}{called};\n}}\n"),
        );
        Some((
            nested(&placed.wiring, &declaration),
            nested(&placed.wiring, &definition),
        ))
    }

    /// The composition function and the graph-local types it wires.
    /// A temporal anonymous function uses the same graph form (FN-17).
    pub(super) fn graph_definition(
        &mut self,
        name: &str,
        signature: &Signature,
        body: (&Body, &Lowering),
        at: hgl_diagnostics::Location,
        end: u32,
        split: Option<&hgl_hgraph_plan::references::GraphRoutes>,
    ) -> Option<String> {
        // The module it is written in: core's `map` instantiated with a
        // program's function is written in core's unit.
        let program = self.program;
        let module = program
            .modules
            .iter()
            .find(|module| module.files.iter().any(|file| file.file == at.file))
            .map_or(&program.modules[self.module], |module| module);
        let called = match program.line_of(at) {
            Some(line) => format!("{}::fn on line {line}", module.path),
            None => format!("{}::fn", module.path),
        };
        self.guarded_definition(
            (name, &called),
            signature,
            body,
            (at, end),
            None,
            split,
            None,
        )
    }

    /// [`Emitter::graph_definition`] as the struct `name`, of the graph a
    /// failure to wire it names `called`, with the guard of each of the
    /// graph's `expect` lines, `expectations`, at the top of its body
    /// (FN-20): "A graph's are checked where the graph is built", a
    /// failure of its building. A condition reads only what is fixed
    /// then (FN-1), so it is written as value code, before the wiring.
    /// The body of an `adaptor` starts with how its channel calls receive,
    /// and ends with what gives what it assigned to the services it serves.
    #[allow(clippy::too_many_arguments)]
    fn guarded_definition(
        &mut self,
        (name, called): (&str, &str),
        signature: &Signature,
        (body, lowered): (&Body, &Lowering),
        (at, end): (hgl_diagnostics::Location, u32),
        expectations: Option<&hgl_analyser::hir::Expectations>,
        split: Option<&hgl_hgraph_plan::references::GraphRoutes>,
        adaptor: Option<&AdaptorBody>,
    ) -> Option<String> {
        let program = self.program;
        let lowered = match lowered {
            Ok(lowered) => lowered,
            Err(unwritten) => {
                self.refuse(unwritten.at, unwritten.reason);
                return None;
            }
        };
        let body = lowered.body(body);
        let local_names = names::LocalNames::of(&body.locals);
        let mut context = Context::new(Kind::Graph, body.locals.len(), local_names.clone());
        for (local, declared) in body.locals.iter().enumerate() {
            let temporal_parameter = signature
                .parameters
                .get(local)
                .is_some_and(|parameter| !parameter.constant);
            if temporal_parameter || declared.category == ValueCategory::Connection {
                context.roles[local] = Role::Connection;
            }
        }
        context.result = signature.result.clone();
        let mut parameters = vec![format!("::hgraph::Wiring& {WIRING}")];
        // The parameters' names, which `compose` gives its body.
        let mut given = vec![WIRING.to_string()];
        for (local, parameter) in signature.parameters.iter().enumerate() {
            let name = local_names.local(&body.locals, local);
            if parameter.constant {
                let ty = self.written_type(&parameter.ty, parameter.at)?;
                let taken = super::values::parameter_type(program, &parameter.ty, false, &ty);
                parameters.push(format!("[[maybe_unused]] {taken} {name}"));
            } else {
                let schema = self.temporal_schema(&parameter.ty, parameter.at)?;
                parameters.push(format!("[[maybe_unused]] ::hgraph::Port<{schema}> {name}"));
            }
            given.push(name);
        }
        // FN-16: the `*_refs_` form's designations follow its parameters.
        let mut ref_ports = std::collections::BTreeMap::new();
        for local in split.map(|routes| routes.designated()).unwrap_or_default() {
            let parameter = &signature.parameters[local];
            let schema = self.temporal_schema(&parameter.ty, parameter.at)?;
            let reference = names::temporary("ref", local);
            parameters.push(format!(
                "[[maybe_unused]] ::hgraph::Port<{schema}> {reference}"
            ));
            given.push(reference.clone());
            ref_ports.insert(local, reference);
        }
        // CTRL-1, FN-16: a form forwarding a designation returns both routes.
        let routes_return = split.is_some_and(|routes| !routes.forwarded.is_empty());
        context.routes_return = routes_return;
        let result = match &signature.result {
            Some(result) => {
                let schema = self.temporal_schema(result, at)?;
                if routes_return {
                    routes_type(&schema)
                } else {
                    format!("::hgraph::Port<{schema}>")
                }
            }
            None => "void".to_string(),
        };
        let mut statements = String::new();
        statements.push_str(&self.enter_body());
        if lowered.reduction {
            statements.push_str(&format!(
                "{INDENT}{INDENT}::hglrt::Calls reduction_calls_{{::hglrt::Calls::Position{{}}}};\n"
            ));
        }
        if let Some(expectations) = expectations.filter(|lines| !lines.lines.is_empty()) {
            let names = names::LocalNames::with_parameters(
                &local_names,
                signature.parameters.len(),
                &expectations.locals,
            );
            let guards: Vec<Guard> = expectations.lines.iter().map(Guard::always).collect();
            self.guards(expectations, &guards, &names, None, 2, &mut statements);
        }
        let mut served = Vec::new();
        let mut scope = Scope::with_names(program, body, local_names.clone());
        let mut channels = Vec::new();
        if let Some(adaptor) = adaptor {
            served = self.serve_outputs(adaptor, body, &local_names, at)?;
            for line in self.received(adaptor, &local_names, &mut scope, &mut served) {
                let line = super::tests::indented(&line, &INDENT.repeat(2));
                statements.push_str(&self.debug_stamp(at, line));
            }
            channels = adaptor
                .calls
                .iter()
                .map(|called| local_names.local(&body.locals, called.name))
                .collect();
        }
        let outer = std::mem::replace(&mut self.called, channels);
        if let Some(routes) = split {
            scope.ref_ports = ref_ports;
            scope.demands.clone_from(&routes.uses);
        }
        self.in_context(&mut context, |emitter| {
            emitter.body(&mut scope, &lowered.graph.body, 2, &mut statements);
        });
        self.called = outer;
        for line in served {
            let line = format!("{INDENT}{INDENT}{line}\n");
            statements.push_str(&self.debug_stamp(at, line));
        }
        let mut text = format!("struct {name}\n{{\n");
        for lifted in &context.lifted {
            for line in lifted.lines() {
                if !line.is_empty() {
                    text.push_str(INDENT);
                    text.push_str(line);
                }
                text.push('\n');
            }
            text.push('\n');
        }
        // FN-3, RUN-4: the graph counts itself before anything it wires, at
        // the location of the call. A function takes its whole frame as it
        // is entered, so the body is a function of its own, never inlined:
        // the count is made while the body's frame is not yet taken. The body
        // checks the stack again with its frame taken, before its `expect`
        // lines and its wiring: what they call makes no check of its own.
        parameters.push(CALL_SITE_PARAMETER.into());
        given.push(CALL_SITE.into());
        let parameters = parameters.join(", ");
        let entry = format!(
            "{INDENT}static {result} compose({parameters}{CALL_SITE_DEFAULT})\n{INDENT}{{\n\
             {INDENT}{INDENT}const ::{}::ComposedGraph composed_{{\"{called}\", {CALL_SITE}}};\n\
             {INDENT}{INDENT}return {GRAPH_BODY}({});\n{INDENT}}}\n\n",
            runtime::NAMESPACE,
            given.join(", ")
        );
        text.push_str(&self.debug_stamp(at, entry));
        let opening = format!(
            "{INDENT}[[gnu::noinline]] static {result} {GRAPH_BODY}({parameters})\n{INDENT}{{\n\
             {INDENT}{INDENT}::{}::check_graph_body({CALL_SITE});\n",
            runtime::NAMESPACE
        );
        text.push_str(&self.debug_stamp(at, opening));
        text.push_str(&statements);
        text.push_str(&self.debug_end(at, end, format!("{INDENT}}}\n")));
        text.push_str("};\n");
        Some(text)
    }

    /// TYPE-14: `port`, seen as the wider `ty`, whose schema is `schema`. One of a
    /// composite keeps its own children beside a null mark (TYPE-9, TIME-9). That
    /// of an abstract struct has the fields it declares, and keeps the struct given,
    /// as that of a cast does (TIME-9a, EXPR-34.9).
    pub(super) fn widened_port(
        &mut self,
        ty: &Type,
        port: &str,
        schema: &str,
        at: Location,
    ) -> String {
        if let Type::Nullable(inner) = ty {
            let ns = runtime::NAMESPACE;
            if self.plain_abstract(inner) {
                if let Some(held) = self.temporal_schema_of(inner) {
                    let given = format!("::{ns}::branch_cast<{held}>({port}, true)");
                    return self.cast_port(&given, inner, at);
                }
            } else if super::nullables::with_parts(self, ty)
                && let Some(held) = self.temporal_schema_of(inner)
            {
                return format!("::{ns}::as_nullable<{held}>({WIRING}, {port})");
            }
        }
        format!("({port}).as<{schema}>()")
    }

    /// The C++ of `run`, a run lowering gives (`hgl_lower::wire`), over
    /// the inputs `held` names: an eval's or an application's call, or
    /// another held call. A refusal is reported, and gives `0`.
    pub(super) fn print_run(
        &mut self,
        scope: &mut Scope,
        run: Result<Run, wire::Unwritten>,
        held: HeldInputs,
    ) -> String {
        match run {
            Ok(run) => Printer::run(&run.steps, held)
                .operand(self, scope, &run.result)
                .unwrap_or_else(|| "0".into()),
            Err(error) => self.unwritten_wire(&error),
        }
    }

    pub(super) fn unwritten_wire(&mut self, error: &wire::Unwritten) -> String {
        if let Some(instance) = &error.instance {
            return self.missing_instance(error.at, &instance.0, &instance.1, error.reason);
        }
        if let Some(parameter) = &error.parameter {
            return self.missing_reason(error.at, reasons::with(error.reason, &[parameter]));
        }
        self.missing_reason(error.at, error.reason)
    }

    /// NATIVE-7, GEN-2: select the provider spelling or the placed instance.
    /// An anonymous function has none before its arguments are printed
    /// ([`Printer::arguments`]).
    fn called(&mut self, at: Location, call: &Call, form: ResultForm) -> Option<(String, bool)> {
        if let Some(dispatch) = &call.dispatch {
            return self
                .dispatch_call(call, dispatch, form)
                .map(|name| (name, false));
        }
        let (module, declaration) = call.callee.declaration()?;
        let program = self.program;
        match program.modules[module].declarations[declaration].kind {
            DeclarationKind::Function(_) | DeclarationKind::Implementation(..) => {}
            // SVC-3a: a service given to a parameter that takes a
            // function is called there.
            DeclarationKind::Interface(_) => {
                return self.service_call(at, call).map(|name| (name, false));
            }
            _ => {
                let name = self.native_wiring_name(module, declaration);
                if name.is_none() {
                    self.refuse(at, &reasons::UNWIRED_CALL);
                }
                return name.map(|name| (name, false));
            }
        }
        Some(self.placed_call((module, declaration), call.instance, call.variant, form))
    }

    /// GEN-2, GEN-39e: name an ordinary call or one implementation and
    /// include its definition in the caller's dependencies.
    pub(super) fn placed_call(
        &mut self,
        (module, declaration): (usize, usize),
        instance: Option<usize>,
        variant: Option<usize>,
        form: ResultForm,
    ) -> (String, bool) {
        let program = self.program;
        let suffix = instance
            .and_then(|index| self.instances.at(index))
            .map(|item| item.suffix.clone());
        let id = instance.map_or(
            hgl_lower::services::BodyId::Declared((module, declaration)),
            hgl_lower::services::BodyId::Instance,
        );
        let suffix = self.call_suffix(id, suffix);
        self.piece
            .reach
            .uses
            .insert((module, declaration, suffix.clone()));
        let mut placed = Placed::of(program, module, declaration, suffix.as_deref());
        if let Some(number) = variant {
            placed.add_input_variant(number);
        }
        let graph = program.modules[module].phases[declaration] == Some(Phase::Graph);
        (
            format!(
                "{}{}",
                placed.wiring_qualified(program, module),
                form.suffix()
            ),
            graph,
        )
    }

    /// The wiring function supplied for a native temporal candidate of core.
    /// SET-1 wires the provider's dictionary membership projection this way.
    pub(super) fn native_wiring_name(&self, module: usize, index: usize) -> Option<String> {
        if !matches!(
            self.program.modules[module].declarations[index].kind,
            DeclarationKind::NativeCandidate(CallableRole::Temporal, _)
        ) {
            return None;
        }
        let (name, _) = names::provider(self.program, self.operations, module, index)?;
        (self.provides)(&name).then(|| names::native(&name))
    }

    /// Print the final step directly into its destination.
    pub(super) fn wire_statement(
        &mut self,
        scope: &mut Scope,
        steps: &[Step],
        wire: &Wire,
        depth: usize,
        text: &mut String,
    ) {
        let mut printer = Printer::run(steps, HeldInputs::default());
        if self.cast_declared(scope, &mut printer, wire, &INDENT.repeat(depth), text) {
            return;
        }
        let demand = match wire.gives {
            Some(Output::Returned(_)) => self.returned_demand(),
            _ => scope.demands.for_wire(wire),
        };
        let ports = printer
            .wire_with_demand(self, scope, wire, demand)
            .unwrap_or_else(|| Ports::single("0".into()));
        if let Some(Output::Returned(_)) = wire.gives {
            self.returned(ports, depth, text);
            return;
        }
        let Ports {
            value: port,
            reference,
        } = ports;
        let indent = INDENT.repeat(depth);
        match wire.gives {
            Some(Output::Var(local)) => {
                let name = scope.local(local);
                match wire.declares {
                    Some(wire::Declaration::Capture) => text.push_str(&format!(
                        "{indent}[[maybe_unused]] const auto {name} = {port};\n"
                    )),
                    Some(wire::Declaration::Local(kind)) => {
                        let declared = &scope.body.locals[local];
                        let qualifier = if kind == LocalKind::Var { "" } else { "const " };
                        if let Some(schema) = self.temporal_schema(&declared.ty, declared.at) {
                            text.push_str(&format!("{indent}[[maybe_unused]] {qualifier}::hgraph::Port<{schema}> {name} = {port};\n"));
                            // CTRL-2, CTRL-14, TIME-10, FN-16: propagate or
                            // mirror the reference route for aliases, calls
                            // returning an input, and mutable locals in scopes
                            // that carry dual-routed reference ports.
                            if let Some(src_ref) = reference {
                                let ref_alias = names::temporary("ref_alias", self.temporary());
                                text.push_str(&format!(
                                    "{indent}[[maybe_unused]] {qualifier}auto {ref_alias} = {src_ref};\n"
                                ));
                                scope.ref_ports.insert(local, ref_alias);
                            } else if kind == LocalKind::Var && scope.has_references() {
                                let ref_alias = names::temporary("ref_alias", self.temporary());
                                text.push_str(&format!(
                                    "{indent}[[maybe_unused]] auto {ref_alias} = {name};\n"
                                ));
                                scope.ref_ports.insert(local, ref_alias);
                            } else if demand == Demand::Reference {
                                scope.ref_ports.insert(local, name);
                            }
                        }
                    }
                    None => {
                        text.push_str(&format!("{indent}{name} = {port};\n"));
                        // CTRL-14, TIME-10, FN-16: update the variable's
                        // reference route on rebinding so a later `ref` reader
                        // never keeps observing the previous endpoint.
                        if let Some(ref_var) = scope.ref_ports.get(&local) {
                            let updated = reference.as_deref().unwrap_or(&name);
                            text.push_str(&format!("{indent}{ref_var} = {updated};\n"));
                        }
                        let replace = self.replace_capture(local);
                        if !replace.is_empty() {
                            text.push_str(&format!("{indent}{}\n", replace.trim_end()));
                        }
                    }
                }
            }
            None if wire.discarded => {
                text.push_str(&format!("{indent}static_cast<void>({port});\n"))
            }
            None => text.push_str(&format!("{indent}{port};\n")),
            Some(Output::Returned(_)) => unreachable!("written above"),
            Some(Output::Value { .. }) => unreachable!("a temp is consumed inside its run"),
        }
    }
}

impl Emitter<'_> {
    /// What a `return` in the graph being written asks of what it returns.
    /// EXPR-7, FN-16: a form returning both routes needs the value and the
    /// designation, so a call it returns keeps both.
    fn returned_demand(&self) -> Demand {
        match &self.temporal {
            Some(context) if context.routes_return => Demand::Projected,
            _ => Demand::Ordinary,
        }
    }

    /// Writes the `return` of `from`, which the run `steps` gives.
    pub(super) fn returned_from(
        &mut self,
        scope: &mut Scope,
        steps: &[Step],
        from: &Operand,
        depth: usize,
        text: &mut String,
    ) {
        let demand = self.returned_demand();
        let ports = match (steps.split_last(), from) {
            // The last producer is returned as it is made.
            (Some((Step::Wire(wire), steps)), Operand::Temp { name, .. })
                if name.0 as usize == steps.len() =>
            {
                Printer::run(steps, HeldInputs::default())
                    .wire_with_demand(self, scope, wire, demand)
            }
            _ => Printer::run(steps, HeldInputs::default())
                .operand_with_demand(self, scope, from, demand),
        };
        let ports = ports.unwrap_or_else(|| Ports::single("0".into()));
        self.returned(ports, depth, text);
    }

    /// Writes the `return` of `ports` from the graph being written.
    fn returned(&mut self, ports: Ports, depth: usize, text: &mut String) {
        let Ports {
            value: port,
            reference,
        } = ports;
        let indent = INDENT.repeat(depth);
        let port = if let Some(context) = &self.temporal
            && context.selection_branch
        {
            self.selection_result(WIRING, port, context.result.as_ref())
        } else {
            port
        };
        if self
            .temporal
            .as_ref()
            .is_some_and(|context| context.routes_return)
        {
            // FN-16: the value and the designation it forwards.
            let returned = match reference {
                Some(reference) => format!("{{{port}, {reference}}}"),
                None => same_routes(&port),
            };
            text.push_str(&format!("{indent}return {returned};\n"));
        } else {
            text.push_str(&format!("{indent}return {port};\n"));
        }
    }

    /// The terminal of an ordinary selection or dispatch branch (GEN-39e).
    pub(super) fn selection_result(
        &self,
        wiring: &str,
        port: String,
        result: Option<&Type>,
    ) -> String {
        // TYPE-14, CTRL-2: a widened port can still have a non-nullable
        // producer. Give the switch a terminal of its own type (hgraph#2189).
        // A widened collection already has its own null mark.
        let port = if result.is_some_and(super::nullables::entry) {
            format!("::hglrt::selected_child_result({wiring}, {port})")
        } else if result.is_some_and(|ty| holds_dictionary(self.program, ty)) {
            // SET-1, CTRL-2: the branch before it may have left keys.
            format!("::hglrt::selected_dictionary({wiring}, {port})")
        } else {
            port
        };
        format!("::hglrt::branch_result({wiring}, {port})")
    }

    /// CTRL-13: `port`, the result of the graph being written, given on to the
    /// selection around where that graph is a branch. The `if` it may be the
    /// value of has its samples pass there.
    pub(super) fn branch_result(&self, port: String) -> String {
        match &self.temporal {
            Some(context) if context.selection_branch => {
                format!("::hglrt::branch_result({WIRING}, {port})")
            }
            _ => port,
        }
    }
}

/// What a call names in C++, as its arguments are about to be printed.
enum Called<'a> {
    /// A wiring function that is written elsewhere.
    Named { name: String, graph: bool },
    /// An anonymous function, written once the arguments are known (FN-17).
    Unwritten(&'a AnonymousFunction, &'a Lowering),
}

/// The two routes of a single evaluated connection (EXPR-2, EXPR-7, FN-16).
/// Each temporary has one consumer. Pass both routes to it together so that
/// evaluating a sibling or projecting a child cannot change the pairing.
#[derive(Clone)]
pub(super) struct Ports {
    /// Ordinary connection, also used to project fields and elements.
    pub(super) value: String,
    /// Original designation, when it travels on a separate port.
    pub(super) reference: Option<String>,
}

impl Ports {
    /// A value port without a separate designation.
    pub(super) fn single(value: String) -> Self {
        Self {
            value,
            reference: None,
        }
    }
}

/// EXPR-2: visit operands in written order, including ordinary operands
/// between producers. Each step is printed when its only reader
/// asks for it, so a refused call also skips its operands' diagnostics.
pub(super) struct Printer<'a> {
    steps: &'a [Step],
    /// For each step, whether its reader has taken it.
    taken: Vec<bool>,
    // GEN-21e.3: the left operand of a compound assignment supplies
    // both the leaf and the original parents for writeback in this run.
    pub(super) saved: wire::SavedParents<String, Slot>,
    held: HeldInputs<'a>,
}

impl<'a> Printer<'a> {
    pub(super) fn run(steps: &'a [Step], held: HeldInputs<'a>) -> Self {
        Self {
            steps,
            taken: vec![false; steps.len()],
            saved: wire::SavedParents::default(),
            held,
        }
    }

    /// FN-19: the parts of `from` where it is a list assembled in this run
    /// (EXPR-9), for a reader that takes them one by one and not the list.
    pub(super) fn entries(
        &mut self,
        from: &Result<Operand, wire::Unwritten>,
    ) -> Option<&'a [Result<Operand, wire::Unwritten>]> {
        let Ok(Operand::Temp { name, .. }) = from else {
            return None;
        };
        let Step::Wire(Wire {
            what: Wired::Made { ty, parts, .. },
            ..
        }) = &self.steps[name.0 as usize]
        else {
            return None;
        };
        let Parts::Entries(entries) = &**parts else {
            return None;
        };
        // TYPE-10: the parts of a growing list are its node's.
        if !super::lists::fixed_list(ty) {
            return None;
        }
        self.taken[name.0 as usize] = true;
        Some(entries)
    }

    /// EXPR-34.9: the cast that `of` names in this run, taken by a null test:
    /// what it asks, the struct and where it is.
    pub(super) fn cast_step(
        &mut self,
        of: &Result<Operand, wire::Unwritten>,
    ) -> Option<(&'a Result<Operand, wire::Unwritten>, &'a Type, Location)> {
        let Ok(Operand::Temp { name, .. }) = of else {
            return None;
        };
        let Step::Wire(Wire {
            what:
                Wired::Struct {
                    of,
                    ty,
                    operation: wire::StructOp::Cast,
                    ..
                },
            at,
            ..
        }) = &self.steps[name.0 as usize]
        else {
            return None;
        };
        self.taken[name.0 as usize] = true;
        Some((of, ty, *at))
    }

    /// FN-3: the ordinary value that `from` wires as a constant in this run,
    /// for a reader that takes the value.
    pub(super) fn constant_value(
        &mut self,
        from: &Result<Operand, wire::Unwritten>,
    ) -> Option<(&'a hgl_lower::statement::Ordinary, &'a Type, Location)> {
        let Ok(Operand::Temp { name, .. }) = from else {
            return None;
        };
        let Step::Wire(Wire {
            what:
                Wired::Constant {
                    value: Operand::Value { value, .. },
                    ty,
                    ..
                },
            at,
            ..
        }) = &self.steps[name.0 as usize]
        else {
            return None;
        };
        self.taken[name.0 as usize] = true;
        Some((value, ty, *at))
    }

    /// CTRL-4, CTRL-11, CTRL-14: rendering a producer can both use and
    /// establish bindings. Do it after earlier operands, then write its
    /// declaration before the next operand can change any of its inputs.
    fn producer(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        slot: usize,
        demand: Demand,
    ) -> Option<Ports> {
        let taken = std::mem::replace(&mut self.taken[slot], true);
        assert!(!taken, "a temp has one reader");
        let mut ports = match &self.steps[slot] {
            Step::Wire(wire) => self.wire_with_demand(emitter, scope, wire, demand)?,
            Step::Selection(selection) => Ports::single(emitter.selection(scope, self, selection)?),
            Step::Each(each) => Ports::single(emitter.list_comprehension_port(scope, self, each)),
            Step::Choice(choice) => return emitter.composed_if(scope, choice, demand),
            Step::Block(block) => Self::block(emitter, scope, block, demand)?,
            Step::KeyedMap(map) => Ports::single(emitter.keyed_map(scope, self, map)),
            // RED-4: hgraph has no fold over the values of a dictionary here yet (#370).
            Step::Reduction(fold)
                if matches!(fold.list.binding.ty.omission_removed(), Type::Dict { .. }) =>
            {
                Ports::single(emitter.missing_reason(
                    fold.at,
                    reasons::with(&lowering::COLLECTION_CALL, &[&"reduce"]),
                ))
            }
            Step::Reduction(fold)
                if [&fold.member, fold.gives.ty(&scope.body.locals)]
                    .iter()
                    .any(|ty| {
                        emitter.keeps_given(ty) && (!emitter.crosses_given(ty) || fold.gaps_as_null)
                    }) =>
            {
                Ports::single(emitter.missing_reason(fold.at, &reasons::PLAIN_ABSTRACT))
            }
            Step::Reduction(fold) => Ports::single(emitter.ordered_reduction(scope, self, fold)),
            Step::Evaluate(_) | Step::Reserve(_) | Step::Leave | Step::Refused { .. } => {
                unreachable!("a statement gives no temp")
            }
        };
        ports.reference = ports
            .reference
            .map(|port| Self::hold_ref(emitter, scope, port));
        if !(self.held.sink && slot + 1 == self.steps.len()) {
            ports.value = Self::hold(emitter, scope, "port", "auto", ports.value);
        }
        Some(ports)
    }

    /// CTRL-10: a block that gives a connection. Its statements are written
    /// where it stands, as those of a loop form's pass are, and then what it
    /// gives. Each local has a C++ name of its own.
    fn block(
        emitter: &mut Emitter,
        scope: &mut Scope,
        block: &Block,
        demand: Demand,
    ) -> Option<Ports> {
        let (Some((last, leading)), Some(from)) = (block.body.split_last(), &block.from) else {
            unreachable!("a block whose value is used gives one")
        };
        let mut body = String::new();
        emitter.body(scope, leading, 0, &mut body);
        scope.before.push(body);
        Printer::run(&last.steps, HeldInputs::default())
            .operand_with_demand(emitter, scope, from, demand)
    }

    /// EXPR-2: whether `from` is a producer already held under a name, which
    /// a later operand cannot change. A choice composed where its reader is
    /// has no name of its own (CTRL-1).
    pub(super) fn holds(&self, from: &Result<Operand, wire::Unwritten>) -> bool {
        matches!(from, Ok(Operand::Temp { name, .. })
            if !matches!(self.steps[name.0 as usize], Step::Choice(_) | Step::Block(_)))
    }

    // EXPR-2: snapshot the designation before later operands can rebind it.
    // A value-only consumer can discard this half of the pair.
    fn hold_ref(emitter: &mut Emitter, scope: &mut Scope, port: String) -> String {
        let name = names::temporary("ref_temp", emitter.temporary());
        scope
            .before
            .push(format!("[[maybe_unused]] const auto {name} = {port};"));
        name
    }

    /// EXPR-2: snapshot a port or copy a value out of its proxy before
    /// composing the next input.
    pub(super) fn hold(
        emitter: &mut Emitter,
        scope: &mut Scope,
        label: &str,
        ty: &str,
        text: String,
    ) -> String {
        let name = names::temporary(label, emitter.temporary());
        scope.before.push(format!("const {ty} {name} = {text};"));
        name
    }

    pub(super) fn operand(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        operand: &Operand,
    ) -> Option<String> {
        self.operand_with_demand(emitter, scope, operand, Demand::Ordinary)
            .map(|ports| ports.value)
    }

    /// Render an operand once, carrying a separate designation if available.
    pub(super) fn operand_with_demand(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        operand: &Operand,
        demand: Demand,
    ) -> Option<Ports> {
        let value = match operand {
            Operand::Local { local, .. } => {
                if scope.casts.contains(local) {
                    // EXPR-34.9: a `let` that holds a cast, given on whole.
                    let declared = &scope.body.locals[*local];
                    let Type::Nullable(ty) = declared.ty.omission_removed() else {
                        unreachable!("a cast gives a nullable")
                    };
                    let cast = scope.local(*local);
                    return Some(Ports::single(emitter.cast_port(&cast, ty, declared.at)));
                }
                let mut value = emitter.read_capture(*local, scope.local(*local));
                if let Some(sites) = scope.channel_members.get(local) {
                    value = format!("{sites}.read({value})");
                }
                let reference = scope
                    .ref_ports
                    .get(local)
                    .map(|port| emitter.read_capture(*local, port.clone()));
                return Some(Ports { value, reference });
            }
            Operand::Input { index, .. } => {
                return self
                    .held
                    .given
                    .iter()
                    .chain(self.held.defaults)
                    .nth(*index)
                    .map(|(_, text)| Ports {
                        value: text.clone(),
                        reference: self
                            .held
                            .references
                            .iter()
                            .find(|(given, _)| given == index)
                            .map(|(_, port)| port.clone()),
                    });
            }
            Operand::Value { value, .. } => Some(emitter.ordinary(scope, value)),
            Operand::Default { value, .. } => emitter.write_default(&DefaultValue::Declared(value)),
            Operand::Null { .. } => Some("::std::nullopt".into()),
            Operand::Temp { name, .. } => {
                return self.producer(emitter, scope, name.0 as usize, demand);
            }
        };
        value.map(Ports::single)
    }

    /// MAP-1, RED-5: begin a separate run with only the child's inputs.
    pub(super) fn callback(
        emitter: &mut Emitter,
        scope: &mut Scope,
        child: (&[Step], &Wire),
        given: &[(usize, String)],
        references: &[(usize, String)],
    ) -> (String, String) {
        let demand = Demand::Ordinary;
        let (body, ports) = Self::callback_for(emitter, scope, child, given, references, demand);
        (body, ports.value)
    }

    /// [`Printer::callback`] whose result is put to `demand`, with the
    /// designation beside it where the call gives one apart (ERR-7, FN-16).
    pub(super) fn callback_for(
        emitter: &mut Emitter,
        scope: &mut Scope,
        (steps, call): (&[Step], &Wire),
        given: &[(usize, String)],
        references: &[(usize, String)],
        demand: Demand,
    ) -> (String, Ports) {
        let held = HeldInputs {
            given,
            references,
            sink: call.gives.is_none() && matches!(steps.last(), Some(Step::KeyedMap(_))),
            ..HeldInputs::default()
        };
        let mut body = String::new();
        let mut result = Ports::single(String::new());
        emitter.with_statement_prelude(scope, 2, &mut body, |emitter, scope, _| {
            result = Printer::run(steps, held)
                .wire_with_demand(emitter, scope, call, demand)
                .unwrap_or_else(|| Ports::single("0".into()));
        });
        (body, result)
    }

    fn wire_with_demand(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        wire: &Wire,
        demand: Demand,
    ) -> Option<Ports> {
        let at = wire.at;
        let value = match &wire.what {
            Wired::Alias { of, .. } => match of {
                Ok(from) => return self.operand_with_demand(emitter, scope, from, demand),
                Err(error) => Some(emitter.unwritten_wire(error)),
            },
            Wired::Constant {
                value,
                ty,
                silent_null,
                ..
            } => {
                let written = self.operand(emitter, scope, value)?;
                Some(match value {
                    Operand::Default { value, .. } if *silent_null => {
                        emitter.default_constant(ty, &value.value.ty, &written, at)
                    }
                    _ => emitter.temporal_constant(ty, &written, at),
                })
            }
            Wired::Silent { ty, .. } => {
                let schema = emitter.temporal_schema(ty, at)?;
                Some(format!(
                    "::{}::never<{schema}>({WIRING})",
                    runtime::NAMESPACE
                ))
            }
            Wired::Struct { .. } => Some(emitter.struct_step(scope, self, wire)),
            Wired::View { of, ty, .. } => {
                // TYPE-14, NATIVE-7: a refused producer leaves no port to widen.
                let port = match of {
                    Ok(from) => {
                        self.operand_with_demand(emitter, scope, from, Demand::Projected)?
                            .value
                    }
                    Err(error) => emitter.unwritten_wire(error),
                };
                let schema = emitter.temporal_schema(ty, at)?;
                // TYPE-3, TYPE-9: an `atomic<Child>` connection given where
                // `atomic<Parent>` is expected converts each whole publication.
                if matches!(ty.omission_removed(), Type::Atomic(_)) {
                    Some(format!(
                        "::{}::atomic_parent<{schema}>({WIRING}, {port})",
                        runtime::NAMESPACE
                    ))
                } else {
                    Some(emitter.widened_port(ty.omission_removed(), &port, &schema, at))
                }
            }
            Wired::Unsized { of, from, ty, .. } => {
                let port = match of {
                    Ok(from) => {
                        self.operand_with_demand(emitter, scope, from, Demand::Projected)?
                            .value
                    }
                    Err(error) => emitter.unwritten_wire(error),
                };
                let held = emitter.temporal_schema(from, at)?;
                let schema = emitter.temporal_schema(ty, at)?;
                Some(format!(
                    "::{}::unsized_list<{schema}, {held}>({WIRING}, {port})",
                    runtime::NAMESPACE
                ))
            }
            Wired::Child { parent, of, by, .. } => {
                Some(self.child(emitter, scope, wire, parent, of, by))
            }
            Wired::Made { ty, parts, .. } => Some(self.made(emitter, scope, at, ty, parts)),
            Wired::Read {
                of, reads, other, ..
            } => emitter.read_step(scope, self, of, reads, other.as_ref()),
            Wired::Lifted { lifted, .. } => {
                emitter.lifted_step(scope, self, at, lifted, wire.sequenced)
            }
            Wired::Capture { capture, .. } => {
                let port = emitter.capture_step(scope, self, at, capture, wire.sequenced)?;
                // FN-3: keep a capture whose child holds a sink with one
                // passive no-output reader on the capture's output, including
                // where that is the error alone.
                Some(if emitter.holds_sink_for(&capture.child) && port != "0" {
                    format!("::{}::keep({WIRING}, {port})", runtime::NAMESPACE)
                } else {
                    port
                })
            }
            Wired::Captured { capture, error, .. } => {
                // ERR-7, CTRL-2: a branch takes the connection, not the whole.
                if let Operand::Local { local, .. } = capture
                    && let Some(ports) = scope.captured_fields.get(&(*local, *error))
                {
                    let read = super::control::field_read(&scope.body.locals, (*local, *error));
                    let port = |port: &String| emitter.read_capture(read, port.clone());
                    return Some(Ports {
                        value: port(&ports.value),
                        reference: ports.reference.as_ref().map(port),
                    });
                }
                let boundary = self
                    .operand(emitter, scope, capture)
                    .unwrap_or_else(|| "0".into());
                let field = if *error {
                    "captured_error"
                } else {
                    "captured_value"
                };
                Some(format!("::{}::{field}({boundary})", runtime::NAMESPACE))
            }
            Wired::Ask { ask, .. } => {
                let refused = emitter.missing_reason(ask.site, &reasons::MESH_ASK);
                // EXPR-2: what the inputs refuse is reported too.
                for input in ask.evaluation_order() {
                    self.supply(emitter, scope, &input.from);
                }
                Some(refused)
            }
            Wired::Call { call, .. } => {
                let form = if let Some(read) = call.publishes.first() {
                    let (form, reason) = match read.kind {
                        wire::ReadKind::Raised(_) => (ResultForm::Value, &reasons::RESULT_VALUE),
                        wire::ReadKind::OrNull => (ResultForm::Nullable, &reasons::RESULT_NULLABLE),
                        _ => unreachable!("ERR-15 specifies a result read"),
                    };
                    if emitter.temporal_schema(&read.ty, read.at).is_none() {
                        return Some(Ports::single(emitter.missing_reason(read.at, reason)));
                    }
                    form
                } else {
                    ResultForm::Whole
                };
                let target = Target::of(emitter.operations, &call.callee);
                let called = match &target {
                    Ok(Target::Anonymous(function)) => {
                        let graph = call.graph.as_deref();
                        Called::Unwritten(function, graph.expect("the call holds its graph"))
                    }
                    _ => {
                        let (name, graph) = emitter.called(at, call, form)?;
                        Called::Named { name, graph }
                    }
                };
                return self.arguments(emitter, scope, call, wire, called, demand);
            }
        };
        value.map(Ports::single)
    }

    /// Report lowering and printing refusals in the same walk so neither
    /// suppresses diagnostics from later inputs (EXPR-2).
    pub(super) fn supply(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        from: &Result<Operand, wire::Unwritten>,
    ) -> String {
        match from {
            Ok(from) => self
                .operand(emitter, scope, from)
                .unwrap_or_else(|| "0".into()),
            Err(error) => emitter.unwritten_wire(error),
        }
    }

    /// EXPR-7, TYPE-9: child selectors need a structural parent, even
    /// through a chain of intermediate calls and wiring-time choices.
    pub(super) fn projection_parent(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        from: &Result<Operand, wire::Unwritten>,
    ) -> String {
        self.supply_with_demand(emitter, scope, from, Demand::Projected)
            .value
    }

    /// [`Printer::supply`] with the routes `demand` asks for.
    pub(super) fn supply_with_demand(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        from: &Result<Operand, wire::Unwritten>,
        demand: Demand,
    ) -> Ports {
        match from {
            Ok(op) => self
                .operand_with_demand(emitter, scope, op, demand)
                .unwrap_or_else(|| Ports::single("0".into())),
            Err(error) => Ports::single(emitter.unwritten_wire(error)),
        }
    }

    /// The ports of `from`, a connection a child graph takes as its input
    /// `index`: the one its boundary binds, and the separate designation an
    /// input on both routes has where the parent keeps one (TIME-10, FN-16,
    /// EXPR-7). An input the child only gives to reference inputs has the
    /// designation as its one port.
    pub(super) fn crossing(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        from: &Result<Operand, wire::Unwritten>,
        routes: &hgl_hgraph_plan::references::CaptureReferences,
        index: usize,
    ) -> Ports {
        if !routes.preserved.contains(&index) {
            return Ports::single(self.supply(emitter, scope, from));
        }
        if routes.needs_dual_route(index) {
            return self.supply_with_demand(emitter, scope, from, Demand::Projected);
        }
        let ports = self.supply_with_demand(emitter, scope, from, Demand::Reference);
        let Some(reference) = ports.reference else {
            return ports;
        };
        // The value half is still evaluated once (EXPR-2).
        if !matches!(from, Ok(Operand::Local { .. })) {
            scope
                .before
                .push(format!("static_cast<void>({});", ports.value));
        }
        Ports::single(reference)
    }

    /// CTRL-13, FN-16: the one port a graph takes for a parameter that it gives
    /// both to an ordinary reader and to a reference input. It has the ticks of
    /// `value`, and `designated` finds the designation `reference` through it.
    /// Gives the value, evaluated once (EXPR-2), and that port.
    fn crossed(
        &self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        from: &Result<Operand, wire::Unwritten>,
        value: String,
        reference: String,
    ) -> (String, String) {
        let value = if self.holds(from) || matches!(from, Ok(Operand::Local { .. })) {
            value
        } else {
            Self::hold(emitter, scope, "argument", "auto", value)
        };
        let name = names::temporary("crossed", emitter.temporary());
        scope.before.push(format!(
            "const ::{}::CrossedPort {name}{{{WIRING}, {value}, {reference}}};",
            runtime::NAMESPACE
        ));
        (value, format!("{name}.port()"))
    }

    #[allow(clippy::too_many_arguments)]
    fn arguments(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        call: &Call,
        wire: &Wire,
        called: Called,
        demand: Demand,
    ) -> Option<Ports> {
        let sequenced = wire.sequenced;
        let has_value_dest = wire.gives.is_some();
        let mut written = vec![String::new(); call.inputs.len()];
        let routes = if !scope.has_references() && self.held.references.is_empty() {
            Default::default()
        } else {
            hgl_hgraph_plan::references::call_references(
                emitter.program,
                emitter.instances,
                call,
                demand,
            )
        };
        let mut extra_refs = std::collections::BTreeMap::new();
        let mut used_split = false;
        let mut forwarded_ref = None;
        let mut forwarded_val = None;
        // CTRL-1, EXPR-7, FN-16: a caller with a separate designation for a
        // parameter the callee may return calls the `*_refs_` form, whatever
        // its own demand, and takes the result's designation from it. A
        // parameter given its designation alone forwards it through either.
        let forwards = !routes.forwarded.is_empty();
        // EXPR-2: evaluate in written order, then call in parameter order.
        for (index, input) in call.evaluation_order() {
            let is_split = routes.split_params.contains(&input.parameter);
            let is_forwarded = routes.forwarded.contains(&input.parameter);
            let mut split_ref = None;
            // ERR-17.3: finish a fallible configuration before entering the
            // call, whose location would cover the argument's own.
            let fallible = emitter.position.is_some()
                && input.constant.is_some()
                && match &input.from {
                    Ok(Operand::Value { value, .. }) => emitter.may_fail_here(&value.value),
                    Ok(Operand::Default { value, .. }) => super::calls::may_fail(&value.value),
                    _ => false,
                };
            let snapshot = (sequenced || fallible) && !self.holds(&input.from);
            let argument = routes.arguments.get(input.parameter);
            let Ports { value, reference } =
                self.supply_with_demand(emitter, scope, &input.from, argument);
            let text = if let Some(info) = routes.unchanged
                && info.param == input.parameter
            {
                forwarded_ref = reference.map(|port| {
                    if snapshot {
                        Self::hold_ref(emitter, scope, port)
                    } else {
                        port
                    }
                });
                // EXPR-2, EXPR-7, FN-16: only the callee's own uses select its
                // input. A caller requesting a reference can itself forward
                // the value to a projection, at any depth of nested calls.
                if info.needs_ref
                    && let Some(port) = forwarded_ref.clone()
                {
                    let mixed = routes.mixed.contains(&input.parameter);
                    let (value, port) = if mixed {
                        self.crossed(emitter, scope, &input.from, value, port)
                    } else {
                        (value, port)
                    };
                    if has_value_dest {
                        forwarded_val = Some(if snapshot {
                            Self::hold(emitter, scope, "argument", "auto", value)
                        } else {
                            value
                        });
                    } else if !mixed {
                        scope.before.push(format!("static_cast<void>({value});"));
                    }
                    port
                } else {
                    value
                }
            } else if is_split || forwards && is_forwarded && argument != Demand::Reference {
                // FN-16, TIME-10: give the node both its child follower's
                // value and the original reference when available.
                if let Some(port) = reference {
                    used_split = true;
                    split_ref = Some(if snapshot {
                        Self::hold_ref(emitter, scope, port)
                    } else {
                        port
                    });
                }
                value
            } else if argument == Demand::Reference
                && let Some(port) = reference
            {
                if routes.mixed.contains(&input.parameter) {
                    self.crossed(emitter, scope, &input.from, value, port).1
                } else {
                    if !matches!(input.from, Ok(Operand::Local { .. })) {
                        scope.before.push(format!("static_cast<void>({value});"));
                    }
                    port
                }
            } else {
                value
            };
            let mut text = emitter.input_value(input, text)?;
            if let Some((list, at)) = &input.entries {
                let Some(ty) = emitter.named_type(list) else {
                    return Some(Ports::single(
                        emitter.missing_reason(*at, reasons::with(&reasons::VALUE_TYPE, &[list])),
                    ));
                };
                // TYPE-10: hold the fixed list by value. A reference could
                // name part of a temporary that dies at the end of its
                // declaration, before the conversion reads it.
                let entries = Self::hold(emitter, scope, "entries", "auto", text);
                text = format!("{ty}({entries}.begin(), {entries}.end())");
            }
            if snapshot {
                let ty = match &input.constant {
                    Some((ty, at)) => emitter.written_type(ty, *at)?,
                    None => "auto".into(),
                };
                text = Self::hold(emitter, scope, "argument", &ty, text);
            }
            if is_split || is_forwarded {
                let ref_text = match split_ref {
                    Some(ref_port) => ref_port,
                    None => {
                        // EXPR-2, FN-9: hold any non-trivial expression once
                        // before reusing it in the extra split-ref slot.
                        if !sequenced
                            && !self.holds(&input.from)
                            && !matches!(input.from, Ok(Operand::Local { .. }))
                        {
                            text = Self::hold(emitter, scope, "argument", "auto", text);
                        }
                        text.clone()
                    }
                };
                extra_refs.insert(input.parameter, ref_text);
            }
            written[index] = text;
        }
        written.insert(0, WIRING.into());
        if used_split {
            written.extend(extra_refs.into_values());
        }
        let (called, graph) = match called {
            Called::Named { name, graph } if used_split => (names::split_refs_name(&name), graph),
            Called::Named { name, graph } => (name, graph),
            // FN-16, EXPR-7: the arguments decide which form of an anonymous
            // function its one call needs. Writing only that one keeps the
            // text of nested callbacks linear.
            Called::Unwritten(function, graph) => {
                let signature = anonymous_signature(function);
                (
                    emitter.anonymous_helper(
                        function,
                        &signature,
                        Some((graph, used_split)),
                        &[],
                    )?,
                    true,
                )
            }
        };
        if graph && emitter.position.is_some() {
            written.push(emitter.source_location(call.operation));
        }
        let call_text =
            emitter.located_call(call.operation, format!("{called}({})", written.join(", ")));
        if used_split && !routes.forwarded.is_empty() {
            // CTRL-1, FN-16: the form returns the value and the designation.
            let held = Self::hold(emitter, scope, "routes", "auto", call_text);
            return Some(Ports {
                value: format!("{held}.first"),
                reference: Some(format!("{held}.second")),
            });
        }
        let value = if let Some(original) = forwarded_val {
            // The call still wires its sinks exactly once (EXPR-2).
            let held = Self::hold(emitter, scope, "port", "auto", call_text);
            scope.before.push(format!("static_cast<void>({held});"));
            original
        } else {
            call_text
        };
        Some(Ports {
            value,
            reference: forwarded_ref,
        })
    }
}

impl Emitter<'_> {
    /// A local of a connection with no first value (CTRL-14).
    pub(super) fn reserved(
        &mut self,
        scope: &mut Scope,
        local: LocalId,
        depth: usize,
        text: &mut String,
    ) {
        let declared = &scope.body.locals[local];
        let name = scope.local(local);
        let indent = INDENT.repeat(depth);
        let Some(schema) = self.temporal_schema(&declared.ty, declared.at) else {
            return;
        };
        text.push_str(&format!(
            "{indent}[[maybe_unused]] ::hgraph::Port<{schema}> {name}{{}};\n"
        ));
        // UNIT-12, END-10: a switch can reserve a let as well
        // as a var. Its case initializes both ports of the alias.
        if scope.has_references() && matches!(declared.kind, LocalKind::Var | LocalKind::Let) {
            let ref_alias = names::temporary("ref_alias", self.temporary());
            text.push_str(&format!(
                "{indent}[[maybe_unused]] ::hgraph::Port<{schema}> {ref_alias}{{}};\n"
            ));
            scope.ref_ports.insert(local, ref_alias);
        }
    }
}

/// The graph family reports a connection read as a value. The control
/// family writes a graph's statements.
pub(super) struct Graphs;

impl Family for Graphs {
    // FN-3: a graph cannot read current input payloads.
    fn expression(
        &self,
        emitter: &mut Emitter,
        _scope: &mut Scope,
        value: &Expr,
    ) -> Option<String> {
        (emitter.kind() == Some(Kind::Graph) && value.is_connection())
            .then(|| emitter.missing_reason(value.at, &reasons::CONNECTION_HERE))
    }
}
