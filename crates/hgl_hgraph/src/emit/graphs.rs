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
//! | An `expect` line (FN-20) | a guard at the top of `compose`, before the wiring (`expectations`) |
//! | An ordinary value where a connection is expected (FN-3) | its temporal form's constant, `::hglrt::constant<T>(wiring_, value)` |
//! | A connection of T where one of `T?` is taken (TYPE-14) | hgraph's widening of its port, `(x).as<TS<Optional<T>>>()`; given to a `ref` parameter of `T?`, the node's `REF` input designates that widened view of the producer's endpoint (FN-16); one of a struct or a tuple is reported, hgraph widening a `TS` only |
//!
//! Only ordinary choices and blocks with statements await the graph walk.

mod children;

use hgl_analyser::hir::{Body, Callee, Expr, Stmt, ValueCategory};
use hgl_analyser::{DeclarationKind, Detail, LocalKind, NamedKind, Role as Phase, Signature, Type};
use hgl_diagnostics::Location;
use hgl_lower::calls::DefaultValue;
use hgl_lower::selection::{Output, Step};
use hgl_lower::wire::{self, Call, Operand, Run, Statement, Wire, Wired};

use super::Emitter;
use super::anonymous::anonymous_signature;
use super::expectations::{Guard, Raising};
use super::forms::Family;
use super::names;
use super::nodes::{Context, IMPLEMENTATION, Kind, Placed, ResultForm, Role, nested};
use super::reasons;
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;

/// The name of the wiring a graph's `compose`, a wiring function and an
/// eval's entry are given: hgraph's `Wiring`. No HGL name gives it
/// (`names::identifier`).
pub(super) const WIRING: &str = "wiring_";

/// Inputs a caller has already evaluated or wired.
#[derive(Clone, Copy, Default)]
pub(super) struct HeldInputs<'a> {
    /// Supplied arguments, indexed by their position in the call.
    pub(super) given: &'a [(usize, String)],
    /// Supplied defaults, indexed by parameter position.
    pub(super) defaults: &'a [(usize, String)],
    /// CEVAL-1, CRUN-8: a void entry ends with a call statement.
    pub(super) sink: bool,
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
        // FN-20: an instance's lines have its arguments in place.
        let expectations = self.expectations_of(index, instance);
        let Some(text) =
            self.guarded_definition(IMPLEMENTATION, signature, body, (at, end), expectations)
        else {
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
        self.guarded_definition(name, signature, body, (at, end), None)
    }

    /// [`Emitter::graph_definition`], with the guard of each of the
    /// graph's `expect` lines, `expectations`, at the top of `compose`
    /// (FN-20): "A graph's are checked where the graph is built", a
    /// failure of its building. A condition reads only what is fixed
    /// then (FN-1), so it is written as value code, before the wiring.
    fn guarded_definition(
        &mut self,
        name: &str,
        signature: &Signature,
        body: &Body,
        (at, end): (hgl_diagnostics::Location, u32),
        expectations: Option<&hgl_analyser::hir::Expectations>,
    ) -> Option<String> {
        let program = self.program;
        // Expansion makes nested selection calls from a flat source range.
        const RETURNING_PASSES: usize = 128;
        let expanded =
            match hgl_lower::each::expand_returning_loops(program, body, RETURNING_PASSES) {
                Ok(expanded) => expanded,
                Err(unwritten) => {
                    self.refuse(unwritten.at, unwritten.reason);
                    return None;
                }
            };
        let body = expanded.as_ref();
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
        }
        let result = match &signature.result {
            Some(result) => {
                let schema = self.temporal_schema(result, at)?;
                format!("::hgraph::Port<{schema}>")
            }
            None => "void".to_string(),
        };
        let mut statements = String::new();
        if let Some(expectations) = expectations.filter(|lines| !lines.lines.is_empty()) {
            let names = names::LocalNames::with_parameters(
                &local_names,
                signature.parameters.len(),
                &expectations.locals,
            );
            let guards: Vec<Guard> = expectations.lines.iter().map(Guard::always).collect();
            self.guards(
                expectations,
                &guards,
                &names,
                Raising::Fails,
                2,
                &mut statements,
            );
        }
        let mut scope = Scope::with_names(program, body, local_names);
        self.in_context(&mut context, |emitter| {
            emitter.statements(&mut scope, &body.statements, 2, &mut statements);
        });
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

    /// FN-3: lower the conversion at the use, including ordinary constants.
    pub(super) fn connection(&mut self, scope: &mut Scope, value: &Expr, ty: &Type) -> String {
        let run = self.at_site(scope, |site| wire::connection(site, value, ty));
        self.print_run(scope, run, HeldInputs::default())
    }

    /// A connection requested by a family still walking HIR.
    pub(super) fn wiring_form(&mut self, scope: &mut Scope, value: &Expr) -> String {
        let run = self.at_site(scope, |site| wire::value(site, value));
        self.print_run(scope, run, HeldInputs::default())
    }

    /// TYPE-14: hgraph widens a scalar port, not a struct's or a tuple's
    /// bundle (`Port::as` of a `TS` alone).
    pub(super) fn struct_widening(&mut self, inner: &Type, expected: &Type, at: Location) -> bool {
        let is_struct = matches!(
            inner,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } | Type::Tuple(_)
        );
        if is_struct {
            self.refuse(
                at,
                reasons::with(&reasons::STRUCT_WIDENING, &[inner, expected]),
            );
        }
        is_struct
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
            Ok(run) => {
                let mut printer = Printer::run(self, scope, run.steps, held);
                printer
                    .operand(self, scope, &run.result)
                    .unwrap_or_else(|| "0".into())
            }
            Err(error) => self.unwritten_wire(&error),
        }
    }

    pub(super) fn unwritten_wire(&mut self, error: &wire::Unwritten) -> String {
        if let Some(instance) = &error.instance {
            return self.missing_instance(error.at, &instance.0, &instance.1, error.reason.text);
        }
        if let Some(parameter) = &error.parameter {
            return self.missing_reason(error.at, reasons::with(error.reason, &[parameter]));
        }
        self.missing_reason(error.at, error.reason)
    }

    /// NATIVE-7, GEN-2: select the provider spelling or the placed instance.
    fn called(&mut self, at: Location, call: &Call, form: ResultForm) -> Option<String> {
        if let Callee::Anonymous(function) = &call.callee {
            return self.anonymous_helper(function, &anonymous_signature(function));
        }
        let (module, declaration) = call.callee.declaration()?;
        let program = self.program;
        match program.modules[module].declarations[declaration].kind {
            DeclarationKind::Function(_) | DeclarationKind::Implementation(..) => {}
            _ => {
                let name = self.native_wiring_name(module, declaration);
                if name.is_none() {
                    self.refuse(at, &reasons::UNWIRED_CALL);
                }
                return name;
            }
        }
        let suffix = call
            .instance
            .and_then(|index| self.instances.at(index))
            .map(|item| item.suffix.clone());
        self.piece
            .reach
            .uses
            .insert((module, declaration, suffix.clone()));
        let mut placed = Placed::of(program, module, declaration, suffix.as_deref());
        if let Some(number) = call.variant {
            placed.add_input_variant(number);
        }
        Some(format!(
            "{}{}",
            placed.wiring_qualified(program, module),
            form.suffix()
        ))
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

    /// Print the final step directly into its destination.
    pub(super) fn wire_statement(
        &mut self,
        scope: &mut Scope,
        steps: Vec<Step>,
        wire: Wire,
        depth: usize,
        text: &mut String,
    ) {
        let mut printer = Printer::run(self, scope, steps, HeldInputs::default());
        let port = printer
            .wire(self, scope, &wire)
            .unwrap_or_else(|| "0".into());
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
                            // mirror the reference route for aliases, pure
                            // forwarding calls, and mutable locals in scopes
                            // that carry dual-routed reference ports.
                            if let Some(src_ref) = printer.last_ref.take() {
                                let ref_alias = names::temporary("ref_alias", self.temporary());
                                text.push_str(&format!(
                                    "{indent}[[maybe_unused]] {qualifier}auto {ref_alias} = {src_ref};\n"
                                ));
                                scope.ref_ports.insert(local, ref_alias);
                            } else if kind == LocalKind::Var && !scope.ref_ports.is_empty() {
                                let ref_alias = names::temporary("ref_alias", self.temporary());
                                text.push_str(&format!(
                                    "{indent}[[maybe_unused]] auto {ref_alias} = {name};\n"
                                ));
                                scope.ref_ports.insert(local, ref_alias);
                            }
                        }
                    }
                    None => {
                        let updated_ref = printer.last_ref.take();
                        text.push_str(&format!("{indent}{name} = {port};\n"));
                        // CTRL-14, TIME-10, FN-16: update the variable's
                        // reference route on rebinding so a later `ref` reader
                        // never keeps observing the previous endpoint.
                        if let Some(ref_var) = scope.ref_ports.get(&local) {
                            let updated = updated_ref.as_deref().unwrap_or(&name);
                            text.push_str(&format!("{indent}{ref_var} = {updated};\n"));
                        }
                    }
                }
            }
            Some(Output::Returned(_)) => {
                // FN-9: a deferred child must own its terminal, including
                // when forwarding a boundary port. TYPE-14, CTRL-2: so does a
                // branch whose result is a `T?` connection, as hgraph 0.9.36
                // checks a switch branch's physical terminal against the
                // switch's output, not a widened view of a `T` producer
                // (hgraph#2189). The view may be in a called graph, so every
                // such branch owns its terminal, not only one that widens.
                let port = if self.temporal.as_ref().is_some_and(|context| {
                    context.owns_result
                        || (context.selection_branch
                            && context.result.as_ref().is_some_and(|result| {
                                matches!(result.omission_removed(), Type::Nullable(_))
                            }))
                }) {
                    format!("::hglrt::selected_child_result({WIRING}, {port})")
                } else {
                    port
                };
                text.push_str(&format!("{indent}return {port};\n"));
            }
            None if wire.discarded => {
                text.push_str(&format!("{indent}static_cast<void>({port});\n"))
            }
            None => text.push_str(&format!("{indent}{port};\n")),
            Some(Output::Value { .. }) => unreachable!("a temp is consumed inside its run"),
        }
    }
}

/// EXPR-2: visit operands in written order, including ordinary operands
/// between producers. Each step stays in its slot until its only reader
/// asks for it, so a refused call also skips its operands' diagnostics.
pub(super) struct Printer<'a> {
    steps: Vec<Option<Step>>,
    // GEN-21e.3: the left operand of a compound assignment supplies
    // both the leaf and the original parents for writeback in this run.
    pub(super) saved: wire::SavedParents<String>,
    held: HeldInputs<'a>,
    /// Reference-route ports held for single-use temps produced by aliases or
    /// pure forwarding calls in a scope with dual-routed locals (CTRL-2,
    /// TIME-10, FN-16).
    ref_temps: std::collections::BTreeMap<u32, String>,
    /// Reference route of the expression most recently emitted by
    /// [`Self::wire`], consumed by `producer` or `wire_statement`.
    last_ref: Option<String>,
}

impl<'a> Printer<'a> {
    pub(super) fn run(
        emitter: &mut Emitter,
        scope: &mut Scope,
        steps: Vec<Step>,
        held: HeldInputs<'a>,
    ) -> Self {
        let mut steps: Vec<_> = steps.into_iter().map(Some).collect();
        // EXPR-17: keep the leading statements' slots in the numbering
        // of a comprehension pass even after writing them.
        if matches!(steps.first(), Some(Some(Step::Hir(_)))) {
            let statements = steps
                .iter_mut()
                .take_while(|slot| matches!(slot, Some(Step::Hir(_))))
                .filter_map(Option::take);
            let mut body = String::new();
            emitter.write_steps(scope, statements, 0, &mut body);
            scope.before.push(body);
        }
        Self {
            steps,
            saved: wire::SavedParents::default(),
            held,
            ref_temps: std::collections::BTreeMap::new(),
            last_ref: None,
        }
    }

    fn ref_of(&self, scope: &Scope, operand: &Operand) -> Option<String> {
        match operand {
            Operand::Local { local, .. } => scope.ref_ports.get(local).cloned(),
            Operand::Temp { name, .. } => self.ref_temps.get(&name.0).cloned(),
            _ => None,
        }
    }

    /// CTRL-4, CTRL-11, CTRL-14: rendering a producer can both use and
    /// establish bindings. Do it after earlier operands, then write its
    /// declaration before the next operand can change any of its inputs.
    fn producer(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        slot: usize,
    ) -> Option<String> {
        self.producer_with_ref(emitter, scope, slot, false)
    }

    fn producer_with_ref(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        slot: usize,
        want_ref: bool,
    ) -> Option<String> {
        let step = self.steps[slot].take().expect("a temp has one reader");
        self.last_ref = None;
        let port = match step {
            Step::Wire(wire) => self.wire_with_ref(emitter, scope, &wire, want_ref)?,
            Step::Selection(selection) => emitter.selection(scope, selection)?,
            Step::Each(each) => emitter.list_comprehension_port(scope, self, each),
            Step::KeyedMap(map) => emitter.keyed_map(scope, self, *map),
            Step::Reduction(fold) => emitter.ordered_reduction(scope, self, *fold),
            Step::Hir(_) => unreachable!("statements precede the pass result"),
        };
        if let Some(src_ref) = self.last_ref.take() {
            let held_ref = names::temporary("ref_temp", emitter.temporary());
            scope.before.push(format!(
                "[[maybe_unused]] const auto {held_ref} = {src_ref};"
            ));
            self.ref_temps.insert(slot as u32, held_ref);
        }
        if self.held.sink && slot + 1 == self.steps.len() {
            return Some(port);
        }
        Some(Self::hold(emitter, scope, "port", "auto", port))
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
        match operand {
            Operand::Local { local, .. } => Some(scope.local(*local)),
            Operand::Input { index, .. } => self
                .held
                .given
                .iter()
                .chain(self.held.defaults)
                .nth(*index)
                .map(|(_, text)| text.clone()),
            Operand::Value { value, .. } => Some(emitter.expression(scope, value)),
            Operand::Default { value, .. } => emitter.write_default(&DefaultValue::Declared(value)),
            Operand::Null { .. } => Some("::std::nullopt".into()),
            Operand::Hir { value, .. } => {
                // EXPR-7, FN-16: value-only consumers discard the paired
                // reference route so a parent struct's ref never leaks to a
                // projected child.
                Some(emitter.composed_value_with_ref(scope, value).0)
            }
            Operand::Temp { name, .. } => self.producer(emitter, scope, name.0 as usize),
        }
    }

    pub(super) fn operand_with_ref(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        operand: &Operand,
    ) -> (Option<String>, Option<String>) {
        self.operand_with_ref_mode(emitter, scope, operand, false)
    }

    fn operand_with_ref_mode(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        operand: &Operand,
        want_ref: bool,
    ) -> (Option<String>, Option<String>) {
        match operand {
            Operand::Hir { value, .. } => {
                let (port, ref_port) = emitter.composed_value_with_ref(scope, value);
                (Some(port), ref_port)
            }
            Operand::Temp { name, .. } => {
                let port = self.producer_with_ref(emitter, scope, name.0 as usize, want_ref);
                let ref_port = self.ref_of(scope, operand);
                (port, ref_port)
            }
            _ => {
                let port = self.operand(emitter, scope, operand);
                let ref_port = self.ref_of(scope, operand);
                (port, ref_port)
            }
        }
    }

    /// EXPR-17: each pass has its own run and result.
    pub(super) fn entry(
        emitter: &mut Emitter,
        scope: &mut Scope,
        pass: Vec<Step>,
        from: &Operand,
    ) -> String {
        Self::run(emitter, scope, pass, HeldInputs::default())
            .operand(emitter, scope, from)
            .unwrap_or_else(|| "0".into())
    }

    /// MAP-1, RED-5: begin a separate run with only the child's inputs.
    pub(super) fn callback(
        emitter: &mut Emitter,
        scope: &mut Scope,
        steps: Vec<Step>,
        call: &Wire,
        given: &[(usize, String)],
    ) -> (String, String) {
        let held = HeldInputs {
            given,
            ..HeldInputs::default()
        };
        let mut body = String::new();
        let mut result = String::new();
        emitter.with_statement_prelude(scope, 2, &mut body, |emitter, scope, _| {
            result = Printer::run(emitter, scope, steps, held)
                .wire(emitter, scope, call)
                .unwrap_or_else(|| "0".into());
        });
        (body, result)
    }

    pub(super) fn wire(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        wire: &Wire,
    ) -> Option<String> {
        self.wire_with_ref(emitter, scope, wire, false)
    }

    fn wire_with_ref(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        wire: &Wire,
        want_ref: bool,
    ) -> Option<String> {
        let at = wire.at;
        self.last_ref = None;
        match &wire.what {
            Wired::Alias { of, .. } => match of {
                Ok(from) => {
                    let (port, ref_port) =
                        self.operand_with_ref_mode(emitter, scope, from, want_ref);
                    if port.is_some() {
                        self.last_ref = ref_port;
                    }
                    port
                }
                Err(error) => Some(emitter.unwritten_wire(error)),
            },
            Wired::Constant { value, ty, .. } => {
                let written = self.operand(emitter, scope, value)?;
                Some(emitter.temporal_constant(ty, &written, at))
            }
            Wired::Silent { ty, .. } => {
                let schema = emitter.temporal_schema(ty, at)?;
                Some(format!(
                    "::{}::never<{schema}>({WIRING})",
                    runtime::NAMESPACE
                ))
            }
            Wired::View { of, ty, .. } => {
                if let Type::Nullable(inner) = ty.omission_removed()
                    && emitter.struct_widening(inner, ty, at)
                {
                    return None;
                }
                // TYPE-14, NATIVE-7: a refused producer leaves no port to widen.
                let port = match of {
                    Ok(from) => self.operand(emitter, scope, from)?,
                    Err(error) => emitter.unwritten_wire(error),
                };
                let schema = emitter.temporal_schema(ty, at)?;
                Some(format!("({port}).as<{schema}>()"))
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
                emitter.capture_step(scope, self, at, capture, wire.sequenced)
            }
            Wired::Captured { capture, error, .. } => {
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
            Wired::Call { call, .. } => {
                let form = if let Some(read) = call.publishes.first() {
                    let (form, reason) = match read.kind {
                        wire::ReadKind::Raised(_) => (ResultForm::Value, &reasons::RESULT_VALUE),
                        wire::ReadKind::OrNull => (ResultForm::Nullable, &reasons::RESULT_NULLABLE),
                        _ => unreachable!("ERR-15 specifies a result read"),
                    };
                    if emitter.temporal_schema(&read.ty, read.at).is_none() {
                        return Some(emitter.missing_reason(read.at, reason));
                    }
                    form
                } else {
                    ResultForm::Whole
                };
                let called = emitter.called(at, call, form)?;
                self.arguments(
                    emitter,
                    scope,
                    call,
                    wire.sequenced,
                    called,
                    want_ref,
                    wire.gives.is_some(),
                )
            }
        }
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

    fn supply_with_ref(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        from: &Result<Operand, wire::Unwritten>,
        want_ref: bool,
    ) -> (String, Option<String>) {
        match from {
            Ok(op) => {
                let (port, ref_port) = self.operand_with_ref_mode(emitter, scope, op, want_ref);
                (port.unwrap_or_else(|| "0".into()), ref_port)
            }
            Err(error) => (emitter.unwritten_wire(error), None),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn arguments(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        call: &Call,
        sequenced: bool,
        called: String,
        want_ref: bool,
        has_value_dest: bool,
    ) -> Option<String> {
        let mut written = vec![String::new(); call.inputs.len()];
        let has_refs = !scope.ref_ports.is_empty() || !self.ref_temps.is_empty();
        let forwarding = has_refs
            .then(|| {
                hgl_lower::references::unchanged_return_param(
                    emitter.program,
                    emitter.instances,
                    call,
                )
            })
            .flatten();
        let mut ref_params = has_refs.then(|| {
            hgl_lower::references::call_ref_params(emitter.program, emitter.instances, call)
        });
        if want_ref && let Some(ref_params) = &mut ref_params {
            // CTRL-1, CTRL-2, TIME-10, END-10: propagate a caller's `ref`
            // demand to inputs that a forwarding graph may return directly.
            ref_params.extend(hgl_lower::references::call_returned_ref_params(
                emitter.program,
                emitter.instances,
                call,
            ));
        }
        let split_params = if has_refs {
            hgl_lower::references::call_split_ref_params(emitter.program, emitter.instances, call)
        } else {
            std::collections::BTreeSet::new()
        };
        let mut extra_refs = std::collections::BTreeMap::new();
        let mut used_split = false;
        let mut forwarded_ref = None;
        let mut forwarded_val = None;
        // EXPR-2: evaluate in written order, then call in parameter order.
        for (index, input) in call.evaluation_order() {
            let is_split = split_params.contains(&input.parameter);
            let mut split_ref = None;
            let mut text = if let Some((target, needs_ref)) = forwarding
                && target == input.parameter
            {
                let (value, ref_port) =
                    self.supply_with_ref(emitter, scope, &input.from, want_ref || needs_ref);
                if needs_ref {
                    // EXPR-2, EXPR-7, TYPE-9, FN-16: execute the wrapper once
                    // with the `REF` route for its internal demand, while
                    // preserving the original value port for caller projections.
                    if let Some(src_ref) = ref_port {
                        let held_ref =
                            if sequenced && !matches!(input.from, Ok(Operand::Temp { .. })) {
                                let name = names::temporary("ref_temp", emitter.temporary());
                                scope.before.push(format!(
                                    "[[maybe_unused]] const auto {name} = {src_ref};"
                                ));
                                name
                            } else {
                                src_ref
                            };
                        let held_val =
                            if sequenced && !matches!(input.from, Ok(Operand::Temp { .. })) {
                                Self::hold(emitter, scope, "argument", "auto", value)
                            } else {
                                value
                            };
                        forwarded_ref = Some(held_ref.clone());
                        forwarded_val = Some(held_val);
                        held_ref
                    } else {
                        value
                    }
                } else if want_ref {
                    if let Some(src_ref) = ref_port {
                        let held_ref =
                            if sequenced && !matches!(input.from, Ok(Operand::Temp { .. })) {
                                let name = names::temporary("ref_temp", emitter.temporary());
                                scope.before.push(format!(
                                    "[[maybe_unused]] const auto {name} = {src_ref};"
                                ));
                                name
                            } else {
                                src_ref
                            };
                        forwarded_ref = Some(held_ref.clone());
                        held_ref
                    } else {
                        value
                    }
                } else {
                    // Keep the value route for a pure forwarding call so any
                    // child projection on its result still binds, while carrying
                    // the argument's reference route alongside it (CTRL-2, FN-16).
                    if let Some(src_ref) = ref_port {
                        forwarded_ref = Some(
                            if sequenced && !matches!(input.from, Ok(Operand::Temp { .. })) {
                                let held_ref = names::temporary("ref_temp", emitter.temporary());
                                scope.before.push(format!(
                                    "[[maybe_unused]] const auto {held_ref} = {src_ref};"
                                ));
                                held_ref
                            } else {
                                src_ref
                            },
                        );
                    }
                    value
                }
            } else if is_split {
                // FN-16, TIME-10: keep the value route for the node's child
                // follower(s) and pass the original `REF` route separately.
                let (value, ref_port) = self.supply_with_ref(emitter, scope, &input.from, false);
                if let Some(src_ref) = ref_port {
                    used_split = true;
                    split_ref = Some(
                        if sequenced && !matches!(input.from, Ok(Operand::Temp { .. })) {
                            let held_ref = names::temporary("ref_temp", emitter.temporary());
                            scope.before.push(format!(
                                "[[maybe_unused]] const auto {held_ref} = {src_ref};"
                            ));
                            held_ref
                        } else {
                            src_ref
                        },
                    );
                }
                value
            } else if let Some(ref_params) = &ref_params
                && ref_params.contains(&input.parameter)
                && let Ok(op) = &input.from
            {
                match op {
                    Operand::Local { local, .. } => scope
                        .ref_ports
                        .get(local)
                        .cloned()
                        .unwrap_or_else(|| self.supply(emitter, scope, &input.from)),
                    Operand::Temp { .. } | Operand::Hir { .. } => {
                        let (value, ref_port) =
                            self.supply_with_ref(emitter, scope, &input.from, true);
                        if let Some(ref_port) = ref_port {
                            scope.before.push(format!("static_cast<void>({value});"));
                            ref_port
                        } else {
                            value
                        }
                    }
                    _ => self.supply(emitter, scope, &input.from),
                }
            } else {
                self.supply(emitter, scope, &input.from)
            };
            if let Some((list, at)) = &input.entries {
                let Some(ty) = emitter.named_type(list) else {
                    return Some(
                        emitter.missing_reason(*at, reasons::with(&reasons::VALUE_TYPE, &[list])),
                    );
                };
                // TYPE-10: hold the fixed list by value. A reference could
                // name part of a temporary that dies at the end of its
                // declaration, before the conversion reads it.
                let entries = Self::hold(emitter, scope, "entries", "auto", text);
                text = format!("{ty}({entries}.begin(), {entries}.end())");
            }
            if sequenced && !matches!(input.from, Ok(Operand::Temp { .. })) {
                let ty = match &input.constant {
                    Some((ty, at)) => emitter.written_type(ty, *at)?,
                    None => "auto".into(),
                };
                text = Self::hold(emitter, scope, "argument", &ty, text);
            }
            if is_split {
                let ref_text = match split_ref {
                    Some(ref_port) => ref_port,
                    None => {
                        // EXPR-2, FN-9: hold any non-trivial expression once
                        // before reusing it in the extra split-ref slot.
                        if !sequenced
                            && !matches!(
                                input.from,
                                Ok(Operand::Temp { .. } | Operand::Local { .. })
                            )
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
        self.last_ref = forwarded_ref;
        let call_text = if used_split {
            written.extend(extra_refs.into_values());
            let split_name = names::split_refs_name(&called);
            format!("{split_name}({})", written.join(", "))
        } else {
            format!("{called}({})", written.join(", "))
        };
        if !want_ref
            && has_value_dest
            && let Some(val) = forwarded_val
        {
            let held = Self::hold(emitter, scope, "port", "auto", call_text);
            scope.before.push(format!("static_cast<void>({held});"));
            return Some(val);
        }
        Some(call_text)
    }
}

/// The graph family prints the statements lowering recognized.
pub(super) struct Graphs;

impl Family for Graphs {
    fn statement(
        &self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) -> bool {
        if emitter.kind() != Some(Kind::Graph) {
            return false;
        }
        match emitter.at_site(scope, |site| {
            wire::statement(site, statement, scope.conditional != 0)
        }) {
            Ok(None) => return false,
            Ok(Some(Statement::Reserve(local))) => {
                let declared = &scope.body.locals[local];
                let name = scope.local(local);
                let indent = INDENT.repeat(depth);
                if let Some(schema) = emitter.temporal_schema(&declared.ty, declared.at) {
                    text.push_str(&format!(
                        "{indent}[[maybe_unused]] ::hgraph::Port<{schema}> {name}{{}};\n"
                    ));
                    if !scope.ref_ports.is_empty() && declared.kind == LocalKind::Var {
                        let ref_alias = names::temporary("ref_alias", emitter.temporary());
                        text.push_str(&format!(
                            "{indent}[[maybe_unused]] ::hgraph::Port<{schema}> {ref_alias}{{}};\n"
                        ));
                        scope.ref_ports.insert(local, ref_alias);
                    }
                }
            }
            Ok(Some(Statement::Steps(steps))) => emitter.write_steps(scope, steps, depth, text),
            Err(error) => {
                emitter.unwritten_wire(&error);
            }
        }
        true
    }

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
