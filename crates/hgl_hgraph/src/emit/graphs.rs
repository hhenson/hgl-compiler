//! Writes temporal functions whose body is a graph's (FN-2: typed
//! connections and no payload read) as structs whose static `compose`
//! wires hgraph's graph. Part of the transpiler, the last stage; a family of the
//! dispatch point (`forms`) for the statements and the connections of a
//! graph. The wiring supplies dependencies for the runtime's cycle
//! scheduler (TIME-2).
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `fn add_one(value: i64) -> i64 { return value + 1 }` | a struct `n_::add_one::impl_` with `static ::hgraph::Port<TS<Int>> compose(::hgraph::Wiring& wiring_, ::hgraph::Port<TS<Int>> value)`, and a wiring function `w_::add_one` that calls it |
//! | A temporal parameter; a `const` one | an `hgraph::Port` of its temporal form; the value, as a value function takes it |
//! | `let x = f(a)`, a connection | `const ::hgraph::Port<S> x = ...;` |
//! | `return x` (FN-7) | `return x;`: the connection the graph gives |
//! | A call of a temporal function | its wiring function, `w_::f(wiring_, a)`; a generic one's instance's |
//! | A native temporal candidate (NATIVE-7) | the provider's `wire_<candidate>` function, with the wiring and its inputs |
//! | A lifted call, `value + 1` (FN-6); `capture` (ERR-7) | the lifting family's (`lifting`) |
//! | An ordinary value where a connection is expected (FN-3) | its temporal form's constant, `::hglrt::constant<T>(wiring_, value)` |
//! | A connection of T where one of `T?` is taken (TYPE-14) | hgraph's widening of its port, `(x).as<TS<Optional<T>>>()`; given to a `ref` parameter of `T?`, the node's `REF` input designates that widened view of the producer's endpoint (FN-16); one of a struct is reported, hgraph widening a `TS` only |
//!
//! Not written yet, and reported: `if`, `switch` and `for` over
//! connections (CTRL-7) and a `var` connection. `inject global_state`
//! in a graph (FN-9) is the `apps` family's.

use hgl_analyser::hir::{Argument, Body, Callee, Expr, ExprKind, Stmt, Value, ValueCategory};
use hgl_analyser::{DeclarationKind, Detail, LocalKind, NamedKind, Role as Phase, Signature, Type};
use hgl_diagnostics::Location;
use hgl_lower::calls::{
    LeftOut, keyed_map_call, left_out, ordered_list_reduction, runtime_arguments,
};

use super::Emitter;
use super::anonymous::{anonymous_arguments, anonymous_signature};
use super::calls::{changes, may_fail};
use super::forms::Family;
use super::names;
use super::nodes::{Context, IMPLEMENTATION, Kind, Placed, ResultForm, Role, nested};
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;

/// The name of the wiring a graph's `compose`, a wiring function and an
/// eval's entry are given: hgraph's `Wiring`. No HGL name gives it
/// (`names::identifier`).
pub(super) const WIRING: &str = "wiring_";

/// Inputs a caller has already evaluated or wired.
#[derive(Default)]
pub(super) struct HeldInputs<'a> {
    /// Supplied arguments, indexed by their position in the call.
    pub(super) given: &'a [(usize, String)],
    /// Supplied defaults, indexed by parameter position.
    pub(super) defaults: &'a [(usize, String)],
    /// Supplied arguments that still need a read at the consuming node.
    pub(super) raw_ports: &'a [usize],
}

/// What a graph call wires, including any physical reader variant.
struct GraphTarget<'a> {
    name: String,
    signature: &'a Signature,
    instance: Option<&'a hgl_lower::instances::Instance>,
    callee: &'a Callee,
    reads: Option<&'a [super::readers::Reading]>,
}

impl Emitter<'_> {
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
        let program = self.program;
        let declaration = &program.modules[self.module].declarations[index];
        let at = declaration.at;
        let end = declaration.span().end;
        let Some(text) = self.graph_definition(IMPLEMENTATION, signature, body, at, end) else {
            return;
        };
        let text = format!("// {shown}\n{text}");
        let placed = Placed::of(program, self.module, index, instance);
        let qualified = placed.qualified(program, self.module);
        let mut whole = nested(&placed.structs, &text);
        let Some((prototype, wiring)) = self.wiring_function(
            signature,
            &placed,
            shown,
            &format!("{qualified}::compose"),
            body,
        ) else {
            return;
        };
        whole.push_str(&wiring);
        self.piece.declaration = prototype;
        self.piece.text = whole;
    }

    /// The composition function and the graph-local types it wires.
    /// A temporal anonymous function uses the same graph form (FN-17).
    pub(super) fn graph_definition(
        &mut self,
        name: &str,
        signature: &Signature,
        body: &Body,
        at: hgl_diagnostics::Location,
        end: u32,
    ) -> Option<String> {
        let program = self.program;
        // Expansion makes nested selection calls from a flat source range.
        const RETURNING_PASSES: usize = 128;
        let expanded =
            match hgl_lower::each::expand_returning_loops(program, body, RETURNING_PASSES) {
                Ok(expanded) => expanded,
                Err(unwritten) => {
                    self.unsupported(unwritten.at, unwritten.reason.text);
                    return None;
                }
            };
        let body = expanded.as_ref();
        let mut context = Context::new(Kind::Graph, body.locals.len());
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
        for (local, parameter) in signature.parameters.iter().enumerate() {
            let name = names::local(&body.locals, local);
            if parameter.constant {
                let ty = self.written_type(&parameter.ty, parameter.at)?;
                let taken = super::values::parameter_type(program, &parameter.ty, false, &ty);
                parameters.push(format!("[[maybe_unused]] {taken} {name}"));
            } else {
                let schema = self.temporal_schema(&parameter.ty, parameter.at)?;
                parameters.push(format!("[[maybe_unused]] ::hgraph::Port<{schema}> {name}"));
            }
        }
        let result = match &signature.result {
            Some(result) => {
                let schema = self.temporal_schema(result, at)?;
                format!("::hgraph::Port<{schema}>")
            }
            None => "void".to_string(),
        };
        let mut scope = Scope::cold(program, body);
        let mut statements = String::new();
        self.in_context(&mut context, |emitter| {
            emitter.statements(&mut scope, &body.statements, 2, &mut statements);
        });
        let mut text = format!("struct {name}\n{{\n");
        for lifted in &context.lifted {
            for line in lifted.lines() {
                text.push_str(&format!("{INDENT}{line}\n"));
            }
            text.push('\n');
        }
        let opening = format!(
            "{INDENT}static {result} compose({})\n{INDENT}{{\n",
            parameters.join(", ")
        );
        text.push_str(&self.debug_stamp(at, opening));
        text.push_str(&statements);
        text.push_str(&self.debug_end(at, end, format!("{INDENT}}}\n")));
        text.push_str("};\n");
        Some(text)
    }

    /// `value` where a connection of `ty` is expected: the port of a
    /// connection (`forms::wiring_form`), or an ordinary value wired as a
    /// constant (FN-3: "An ordinary value of type T is accepted where
    /// composition expects a connection of T"). A local the graph has as
    /// a connection is one wherever it is read: a loop's key, which the
    /// language has as an ordinary value and hgraph gives a child graph
    /// as a connection (CTRL-15).
    ///
    /// TYPE-14: "A T is a value where a `T?` is expected": a connection of
    /// T where one of `T?` is taken is hgraph's own read-only nullable
    /// widening of it, its port as one of `T?` (`Port::as`), which reads
    /// each value as present, and is valid, modified and invalid as the
    /// connection is ("The runtime endpoint borrows the producer's payload
    /// and tracking; no conversion node is needed").
    pub(super) fn connection(&mut self, scope: &mut Scope, value: &Expr, ty: &Type) -> String {
        if let Some(inner) = widened_from(&value.ty, ty) {
            if self.struct_widening(inner, ty, value.at) {
                return "0".to_string();
            }
            let port = self.connection(scope, value, inner);
            let Some(schema) = self.temporal_schema(ty, value.at) else {
                return "0".to_string();
            };
            return format!("({port}).as<{schema}>()");
        }
        let ported =
            matches!(value.kind, ExprKind::Local(local) if self.role(local) == Role::Connection);
        if value.is_connection() || ported {
            return self.wiring_form(scope, value);
        }
        let written = self.expression(scope, value);
        self.temporal_constant(ty, &written, value.at)
    }

    /// True, with the report, where the widening of a connection of `inner` to
    /// `expected`, `inner?`, is of a struct: hgraph's read-only widening
    /// (`Port::as`) admits a `TS` source, and a struct's port is a bundle,
    /// which it does not widen to `TS<Optional<S>>` (TYPE-14).
    pub(super) fn struct_widening(&mut self, inner: &Type, expected: &Type, at: Location) -> bool {
        let is_struct = matches!(
            inner,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            }
        );
        if is_struct {
            self.unsupported(
                at,
                &format!("a connection of `{inner}` where `{expected}` is expected"),
            );
        }
        is_struct
    }

    /// The call `value` of a temporal function, wired: its wiring
    /// function, given the wiring, a connection for each temporal
    /// parameter and a value for each `const` one. `given` are the ports
    /// already wired for some of its arguments, by their positions among
    /// the call's arguments: an eval's replays.
    pub(super) fn temporal_call(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        given: &[(usize, String)],
    ) -> String {
        self.temporal_call_held(scope, value, given, &[])
    }

    /// [`Emitter::temporal_call`], where `defaults` are the values already
    /// held for some of the parameters the call leaves out, by their
    /// positions among the function's parameters: an eval's, which holds
    /// them before its run's configuration (EXPR-2).
    pub(super) fn temporal_call_held(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        given: &[(usize, String)],
        defaults: &[(usize, String)],
    ) -> String {
        self.temporal_call_in_form(
            scope,
            value,
            HeldInputs {
                given,
                defaults,
                ..HeldInputs::default()
            },
            ResultForm::Whole,
        )
    }

    /// Wire a temporal call with its recorded result form (ERR-15).
    pub(super) fn temporal_call_in_form(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        held: HeldInputs<'_>,
        result_form: ResultForm,
    ) -> String {
        if let Some(map) = keyed_map_call(self.program, value) {
            return self.keyed_map(scope, value, map, held);
        }
        if let Some(reduction) = ordered_list_reduction(self.program, value) {
            return self.ordered_reduction(scope, value, &reduction, held);
        }
        if let ExprKind::Call {
            callee: callee @ Callee::Anonymous(function),
            arguments,
            ..
        } = &value.kind
            && !function.template.value
        {
            let signature = anonymous_signature(function);
            let Some(name) = self.anonymous_helper(function, &signature) else {
                return "0".to_string();
            };
            let Some(arguments) = anonymous_arguments(scope, function, arguments) else {
                return self.missing(
                    function.at,
                    "an anonymous function with no enclosing capture",
                );
            };
            return self.graph_call(
                scope,
                value,
                &arguments,
                held,
                GraphTarget {
                    name,
                    signature: &signature,
                    instance: None,
                    callee,
                    reads: None,
                },
            );
        }
        let HeldInputs {
            given, raw_ports, ..
        } = held;
        let ExprKind::Call {
            callee:
                callee @ (Callee::Function {
                    module,
                    declaration,
                    ..
                }
                | Callee::Candidate {
                    module,
                    declaration,
                    ..
                }),
            arguments,
            ..
        } = &value.kind
        else {
            return self.missing(value.at, "this call");
        };
        let program = self.program;
        let (module, declaration) = (*module, *declaration);
        let Some(Detail::Callable(declared)) = program.modules[module].details.get(declaration)
        else {
            return self.missing(value.at, "this call");
        };
        if let Some(name) = self.native_wiring_name(module, declaration) {
            return self.graph_call(
                scope,
                value,
                arguments,
                held,
                GraphTarget {
                    name,
                    signature: declared,
                    instance: None,
                    callee,
                    reads: None,
                },
            );
        }
        let concrete = if self.instances.instanced_call(program, callee) {
            let instances = self.instances;
            match instances.find_call(program, callee, arguments) {
                Some(instance) => Some(instance),
                None => {
                    return self.missing_instance(
                        value.at,
                        callee,
                        arguments,
                        "a call of an instance that is not written",
                    );
                }
            }
        } else {
            None
        };
        let signature = concrete.map_or(declared, |instance| &instance.signature);
        let suffix = concrete.map(|instance| instance.suffix.clone());
        let parameter_for = |argument: &Argument| {
            concrete.map_or_else(
                || argument.parameter.filter(|_| argument.pack.is_none()),
                |instance| instance.parameter(argument),
            )
        };
        self.piece
            .reach
            .uses
            .insert((module, declaration, suffix.clone()));
        let readers = self.readers;
        let reader = readers
            .at_call(program, self.instances, value)
            .filter(|(_, reads)| {
                !arguments.iter().enumerate().any(|(position, argument)| {
                    given.iter().any(|(provided, _)| *provided == position)
                        && !raw_ports.contains(&position)
                        && reads
                            .iter()
                            .any(|read| Some(read.parameter) == parameter_for(argument))
                })
            });
        let mut placed = Placed::of(program, module, declaration, suffix.as_deref());
        if let Some((number, _)) = reader {
            placed.add_input_variant(number);
        }
        let name = format!(
            "{}{}",
            placed.wiring_qualified(program, module),
            result_form.suffix()
        );
        self.graph_call(
            scope,
            value,
            arguments,
            held,
            GraphTarget {
                name,
                signature,
                instance: concrete,
                callee,
                reads: reader.map(|(_, reads)| reads),
            },
        )
    }

    /// The wiring function supplied for a native temporal candidate of core.
    /// SET-1 wires the provider's dictionary membership projection this way.
    pub(super) fn native_wiring_name(&self, module: usize, index: usize) -> Option<String> {
        let owner = &self.program.modules[module];
        let declaration = &owner.declarations[index];
        if Some(module) != self.program.core()
            || !matches!(
                declaration.kind,
                DeclarationKind::NativeCandidate(Phase::Temporal, _)
            )
        {
            return None;
        }
        let Detail::Callable(signature) = owner.details.get(index)? else {
            return None;
        };
        let name = format!(
            "wire_{}",
            names::native_candidate(&declaration.name, signature)
        );
        (self.provides)(&name).then(|| names::native(&name))
    }

    /// Wires the runtime arguments of a named or anonymous graph call.
    fn graph_call(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        arguments: &[Argument],
        HeldInputs {
            given, defaults, ..
        }: HeldInputs<'_>,
        GraphTarget {
            name: called,
            signature,
            instance: concrete,
            callee,
            reads,
        }: GraphTarget<'_>,
    ) -> String {
        let program = self.program;
        let parameter_for = |argument: &Argument| {
            concrete.map_or_else(
                || argument.parameter.filter(|_| argument.pack.is_none()),
                |instance| instance.parameter(argument),
            )
        };
        let mut written: Vec<Option<String>> = vec![None; signature.parameters.len()];
        // The parameters in the order their arguments are written, and
        // what may fail or run statements among those (EXPR-2).
        let mut order: Vec<usize> = Vec::new();
        let mut failing = 0;
        let mut changing = false;
        for (position, argument) in runtime_arguments(arguments) {
            let Some(index) =
                parameter_for(argument).filter(|&index| index < signature.parameters.len())
            else {
                return self.missing(argument.value.at, "an argument given to a pack");
            };
            let parameter = &signature.parameters[index];
            let signal = matches!(parameter.ty.omission_removed(), Type::Signal);
            let port = given
                .iter()
                .find(|(at, _)| *at == position)
                .map(|(_, port)| port.clone());
            let mut input = match port {
                Some(port) => port,
                None if parameter.constant => self.expression(scope, &argument.value),
                None if reads
                    .is_some_and(|reads| reads.iter().any(|read| read.parameter == index)) =>
                {
                    self.wiring_form(scope, super::lifting::reader_operand(&argument.value))
                }
                None if signal => self.connection(scope, &argument.value, &argument.value.ty),
                None => self.connection(scope, &argument.value, &parameter.ty),
            };
            // TYPE-10: an unsized `const` list parameter takes the fixed
            // list's entries, whether the value is direct or forwarded
            // through a capture boundary. Read the array once, in argument order.
            if parameter.constant
                && let (
                    Type::List { size: None, .. },
                    Type::List {
                        element,
                        size: Some(_),
                    },
                ) = (&parameter.ty, &argument.value.ty)
            {
                let list_type = Type::List {
                    element: element.clone(),
                    size: None,
                };
                let Some(ty) = self.named_type(&list_type) else {
                    return self.missing(argument.value.at, &format!("the type `{list_type}`"));
                };
                input = format!(
                    "[](const auto& entries_) {{ return {ty}(entries_.begin(), entries_.end()); }}({input})"
                );
            }
            // TYPE-12: observe the producer's publications without reading
            // its payload, including when the test runner wired its replay.
            written[index] = Some(if signal {
                format!("({input}).as<::hgraph::SIGNAL>()")
            } else {
                input
            });
            order.push(index);
            failing += usize::from(may_fail(&argument.value));
            changing |= changes(&argument.value);
        }
        for (index, parameter) in signature.parameters.iter().enumerate() {
            if matches!(parameter.ty, Type::Function(_)) || written[index].is_some() {
                continue;
            }
            let declared = concrete.map_or(index, |instance| instance.original_parameter(index));
            if !parameter.constant {
                let omitted = left_out(program, callee, declared, parameter);
                written[index] = Some(match omitted {
                    // A silent signal supplies no publication to `modified`.
                    Some(_) if matches!(parameter.ty.omission_removed(), Type::Signal) => format!(
                        "::{}::never<::hgraph::SIGNAL>({WIRING})",
                        runtime::NAMESPACE
                    ),
                    // UNIT-8: a temporal default supplies a constant connection.
                    Some(LeftOut::Default(default))
                        if !matches!(default.kind, ExprKind::Literal(Value::Null)) =>
                    {
                        let Some(initial) = self.write_default(&default) else {
                            return "0".to_string();
                        };
                        failing += usize::from(may_fail(&default));
                        changing |= changes(&default);
                        self.temporal_constant(&parameter.ty, &initial, default.at)
                    }
                    // UNIT-8: omission of an optional temporal input
                    // supplies a never-valid connection, not a null tick.
                    Some(LeftOut::Default(_) | LeftOut::Null) => {
                        let Some(schema) = self.temporal_schema(&parameter.ty, value.at) else {
                            return "0".to_string();
                        };
                        format!("::{}::never<{schema}>({WIRING})", runtime::NAMESPACE)
                    }
                    None => {
                        return self.missing(value.at, "a call that leaves out a temporal input");
                    }
                });
                continue;
            }
            if let Some((_, held)) = defaults.iter().find(|(at, _)| *at == declared) {
                written[index] = Some(held.clone());
                continue;
            }
            written[index] = Some(match left_out(program, callee, declared, parameter) {
                Some(LeftOut::Default(default)) => {
                    let Some(written) = self.write_default(&default) else {
                        return "0".to_string();
                    };
                    // EXPR-2: a default is evaluated after the
                    // arguments written, in the order of the
                    // parameters, and counts in what is held.
                    failing += usize::from(may_fail(&default));
                    written
                }
                Some(LeftOut::Null) => "::std::nullopt".to_string(),
                None => {
                    return self.missing(
                        value.at,
                        &format!("a call that leaves out `{}`", parameter.name),
                    );
                }
            });
        }
        // EXPR-2: the arguments in the order written, then the defaults of
        // those left out. C++ evaluates a call's arguments in no order it
        // promises, so where more than one may fail, or one runs
        // statements, each is held first, in that order.
        if failing > 1 || changing {
            let rest: Vec<usize> = (0..written.len())
                .filter(|index| written[*index].is_some() && !order.contains(index))
                .collect();
            order.extend(rest);
            let mut steps = String::new();
            for index in order {
                let name = names::temporary("argument", self.temporary());
                let held = written[index].replace(name.clone()).unwrap_or_default();
                // A `const` parameter's value is held as its HGL type, so
                // that what a later argument changes, an element of a
                // `list<bool>` read through its proxy among it, is not
                // what it holds; a port as it is.
                let parameter = &signature.parameters[index];
                let ty = if parameter.constant {
                    match self.written_type(&parameter.ty, parameter.at) {
                        Some(ty) => ty,
                        None => return "0".to_string(),
                    }
                } else {
                    "auto".to_string()
                };
                steps.push_str(&format!("const {ty} {name} = {held}; "));
            }
            let mut all = vec![WIRING.to_string()];
            all.extend(written.into_iter().flatten());
            return format!("[&] {{ {steps}return {called}({}); }}()", all.join(", "));
        }
        let mut all = vec![WIRING.to_string()];
        all.extend(written.into_iter().flatten());
        format!("{called}({})", all.join(", "))
    }
}

/// The T of `expected` where it is `T?` and `given` is that T, so that a
/// connection of `given` is widened where one of `expected` is taken
/// (TYPE-14). A `T?` that only marks a temporal parameter that may be left
/// out (`Type::omission_removed`) is no nullable, and is not widened to.
pub(super) fn widened_from<'t>(given: &Type, expected: &'t Type) -> Option<&'t Type> {
    match expected.omission_removed() {
        Type::Nullable(inner) if !matches!(given, Type::Nullable(_)) && **inner == *given => {
            Some(inner)
        }
        _ => None,
    }
}

/// The graphs' family: the statements of a graph, and its connections.
pub(super) struct Graphs;

impl Family for Graphs {
    fn statement(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) -> bool {
        if emitter.kind() != Some(Kind::Graph) {
            return false;
        }
        let indent = INDENT.repeat(depth);
        match statement {
            Stmt::Declare {
                local,
                value: Some(value),
            } if emitter.role(*local) == Role::Connection => {
                let declared = &scope.body.locals[*local];
                if declared.kind == LocalKind::Var {
                    emitter.unsupported(declared.at, "a `var` connection");
                    return true;
                }
                let (ty, at, name) = (
                    declared.ty.clone(),
                    declared.at,
                    names::local(&scope.body.locals, *local),
                );
                let port = emitter.connection(scope, value, &ty);
                if let Some(schema) = emitter.temporal_schema(&ty, at) {
                    text.push_str(&format!(
                        "{indent}[[maybe_unused]] const ::hgraph::Port<{schema}> {name} = {port};\n"
                    ));
                }
                true
            }
            // FN-7: "A composition return selects a connection". A
            // `return` written inside a value, the block a lambda gives
            // (`expressions`), is the value's own, which `conditional`
            // marks.
            Stmt::Return {
                value: Some(value),
                at,
            } if scope.conditional == 0 => {
                let Some(result) = emitter
                    .temporal
                    .as_ref()
                    .and_then(|context| context.result.clone())
                else {
                    emitter.unsupported(*at, "a `return` with a value here");
                    return true;
                };
                let port = emitter.connection(scope, value, &result);
                let port = if emitter
                    .temporal
                    .as_ref()
                    .is_some_and(|context| context.owns_result)
                {
                    // FN-9: hgraph's deferred child cannot return a boundary
                    // input or an unpreserved forwarding terminal. Give every
                    // result a child-owned output instead.
                    format!("::hglrt::selected_child_result({WIRING}, {port})")
                } else {
                    port
                };
                text.push_str(&format!("{indent}return {port};\n"));
                true
            }
            // A call that stands as a statement: a node with no result,
            // or one whose result is not taken.
            Stmt::Expr(value) if wires(emitter, value) => {
                let port = emitter.wiring_form(scope, value);
                if gives_port(emitter, value) {
                    text.push_str(&format!("{indent}static_cast<void>({port});\n"));
                } else {
                    text.push_str(&format!("{indent}{port};\n"));
                }
                true
            }
            Stmt::Inject { at, .. } => {
                emitter.unsupported(*at, "an `inject` in a graph");
                true
            }
            _ => false,
        }
    }

    // FN-3: "A composition body cannot read current input payloads": a
    // connection that is not where a graph's statements take one is not
    // written yet.
    fn expression(
        &self,
        emitter: &mut Emitter<'_>,
        _scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        (emitter.kind() == Some(Kind::Graph) && value.is_connection())
            .then(|| emitter.missing(value.at, "a connection here"))
    }

    fn wiring(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        match &value.kind {
            ExprKind::Local(local) if emitter.role(*local) == Role::Connection => {
                Some(names::local(&scope.body.locals, *local))
            }
            ExprKind::Block {
                statements,
                value: Some(tail),
            } if statements.is_empty() => Some(emitter.connection(scope, tail, &value.ty)),
            ExprKind::Call {
                callee: Callee::Anonymous(function),
                ..
            } if !function.template.value => Some(emitter.temporal_call(scope, value, &[])),
            ExprKind::Call {
                callee, arguments, ..
            } => {
                if let Some(map) = keyed_map_call(emitter.program, value) {
                    return Some(emitter.keyed_map(scope, value, map, HeldInputs::default()));
                }
                if matches!(callee, Callee::DeferredOperator(_))
                    && let Some((inner, problem)) = arguments.iter().find_map(|argument| {
                        let problem = keyed_map_call(emitter.program, &argument.value)?.err()?;
                        Some((&argument.value, problem))
                    })
                {
                    return Some(emitter.keyed_map(
                        scope,
                        inner,
                        Err(problem),
                        HeldInputs::default(),
                    ));
                }
                let (module, declaration) = callee.declaration()?;
                let declared = &emitter.program.modules[module].declarations[declaration];
                match declared.kind {
                    DeclarationKind::Function(Phase::Temporal) => {
                        Some(emitter.temporal_call(scope, value, &[]))
                    }
                    // GEN-5: a temporal candidate is the node or the graph
                    // its call selects, wired as a temporal function is.
                    DeclarationKind::Implementation(Phase::Temporal, _) => {
                        Some(emitter.temporal_call(scope, value, &[]))
                    }
                    DeclarationKind::NativeCandidate(Phase::Temporal, _) => {
                        if let Some(reduction) = ordered_list_reduction(emitter.program, value) {
                            return Some(emitter.ordered_reduction(
                                scope,
                                value,
                                &reduction,
                                HeldInputs::default(),
                            ));
                        }
                        emitter.native_wiring_name(module, declaration)?;
                        Some(emitter.temporal_call(scope, value, &[]))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// True where `value`, a statement of a graph, is a call that is wired:
/// of a temporal function, or lifted.
fn wires(emitter: &Emitter, value: &Expr) -> bool {
    let ExprKind::Call { callee, .. } = &value.kind else {
        return false;
    };
    value.is_lifted()
        || matches!(callee, Callee::Anonymous(function) if !function.template.value)
        || callee.declaration().is_some_and(|(module, declaration)| {
            emitter.program.modules[module].declarations[declaration]
                .kind
                .role()
                == Some(Phase::Temporal)
        })
}

/// True where the call `value` gives a connection: its function has a
/// result.
fn gives_port(emitter: &Emitter, value: &Expr) -> bool {
    let ExprKind::Call { callee, .. } = &value.kind else {
        return false;
    };
    callee.has_result(emitter.program) == Some(true)
}
