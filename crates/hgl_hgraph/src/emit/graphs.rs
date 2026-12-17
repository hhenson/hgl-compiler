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
        let mut scope = Scope::with_names(program, body, local_names);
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

    /// FN-3: lower the conversion at the use, including ordinary constants.
    pub(super) fn connection(&mut self, scope: &mut Scope, value: &Expr, ty: &Type) -> String {
        let run = self.at_site(scope, |site| wire::connection(site, value, ty));
        self.print_run(scope, run, HeldInputs::default(), ResultForm::Whole)
    }

    /// A connection requested by a family still walking HIR.
    pub(super) fn wiring_form(&mut self, scope: &mut Scope, value: &Expr) -> String {
        let run = self.at_site(scope, |site| wire::value(site, value));
        self.print_run(scope, run, HeldInputs::default(), ResultForm::Whole)
    }

    /// TYPE-14: hgraph widens a scalar port, not a struct bundle.
    pub(super) fn struct_widening(&mut self, inner: &Type, expected: &Type, at: Location) -> bool {
        let is_struct = matches!(
            inner,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            }
        );
        if is_struct {
            self.refuse(
                at,
                reasons::with(&reasons::STRUCT_WIDENING, &[inner, expected]),
            );
        }
        is_struct
    }

    /// An eval or application run can hold defaults as well as written inputs.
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
            HeldInputs { given, defaults },
            ResultForm::Whole,
        )
    }

    /// A harness, callback or result reader supplies its boundary inputs (ERR-15).
    pub(super) fn temporal_call_in_form(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        held: HeldInputs<'_>,
        form: ResultForm,
    ) -> String {
        let run = self.at_site(scope, |site| {
            wire::held_call(
                site,
                value,
                wire::Held {
                    given: &held.given.iter().map(|&(pos, _)| pos).collect::<Vec<_>>(),
                    defaults: &held
                        .defaults
                        .iter()
                        .map(|&(pos, _)| pos)
                        .collect::<Vec<_>>(),
                    raw: &[],
                },
            )
        });
        self.print_run(scope, run, held, form)
    }

    pub(super) fn print_run(
        &mut self,
        scope: &mut Scope,
        run: Result<Run, wire::Unwritten>,
        held: HeldInputs,
        form: ResultForm,
    ) -> String {
        match run {
            Ok(run) => {
                let mut printer = Printer::new(run.steps, held);
                printer
                    .operand(self, scope, &run.result, form)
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

    /// Print the final step with its destination. Earlier steps in the
    /// same run are printed at their sole uses.
    pub(super) fn wire_statement(
        &mut self,
        scope: &mut Scope,
        steps: Vec<Step>,
        wire: Wire,
        depth: usize,
        text: &mut String,
    ) {
        let mut printer = Printer::new(steps, HeldInputs::default());
        let port = printer
            .wire(self, scope, &wire, ResultForm::Whole)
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
                        }
                    }
                    None => text.push_str(&format!("{indent}{name} = {port};\n")),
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

/// Keep main's nested text and numbering while the graph walk still
/// visits HIR. Taking a producer out of its slot enforces one use.
pub(super) struct Printer<'a> {
    steps: Vec<Option<Step>>,
    // ERR-7: child ports printed while naming the capture's inputs.
    pub(super) prepared: Vec<Option<String>>,
    // GEN-21e.3: the left operand of a compound assignment supplies
    // both the leaf and the original parents for writeback in this run.
    pub(super) saved: wire::SavedParents<String>,
    held: HeldInputs<'a>,
}

impl<'a> Printer<'a> {
    pub(super) fn new(steps: Vec<Step>, held: HeldInputs<'a>) -> Self {
        Self {
            steps: steps.into_iter().map(Some).collect(),
            prepared: Vec::new(),
            saved: wire::SavedParents::default(),
            held,
        }
    }

    pub(super) fn operand(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        operand: &Operand,
        form: ResultForm,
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
            Operand::Hir { value, .. } => Some(emitter.composed_value(scope, value)),
            Operand::Temp { name, .. } => {
                let step = self.steps[name.0 as usize]
                    .take()
                    .expect("a temp has one reader");
                if let Some(port) = self
                    .prepared
                    .get_mut(name.0 as usize)
                    .and_then(Option::take)
                {
                    return Some(port);
                }
                match step {
                    Step::Wire(wire) => self.wire(emitter, scope, &wire, form),
                    Step::Selection(selection) => emitter.selection(scope, selection),
                    Step::Each(each) => Some(emitter.list_comprehension_port(scope, self, each)),
                    Step::KeyedMap(map) => Some(emitter.keyed_map(scope, self, *map)),
                    Step::Reduction(fold) => Some(emitter.ordered_reduction(scope, self, *fold)),
                    _ => unreachable!("only producers name a temp"),
                }
            }
        }
    }

    /// CTRL-10, EXPR-17: print the pass statements before consuming its
    /// tail. Leave their slots empty so the tail's temp indices stay valid.
    pub(super) fn entry(
        emitter: &mut Emitter,
        scope: &mut Scope,
        pass: Vec<Step>,
        from: &Operand,
    ) -> String {
        let mut printer = Self::new(pass, HeldInputs::default());
        let statements = printer
            .steps
            .iter_mut()
            .take_while(|slot| matches!(slot, Some(Step::Hir(_))))
            .filter_map(Option::take);
        let mut body = String::new();
        emitter.write_steps(scope, statements, 0, &mut body);
        if !body.is_empty() {
            scope.before.push(body);
        }
        printer
            .operand(emitter, scope, from, ResultForm::Whole)
            .unwrap_or_else(|| "0".into())
    }

    /// MAP-1, RED-5: begin a separate run with only the child's inputs.
    pub(super) fn callback(
        emitter: &mut Emitter,
        scope: &mut Scope,
        steps: Vec<Step>,
        call: &Wire,
        given: &[(usize, String)],
    ) -> String {
        let held = HeldInputs {
            given,
            ..HeldInputs::default()
        };
        Printer::new(steps, held)
            .wire(emitter, scope, call, ResultForm::Whole)
            .unwrap_or_else(|| "0".into())
    }

    pub(super) fn wire(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        wire: &Wire,
        form: ResultForm,
    ) -> Option<String> {
        let at = wire.at;
        match &wire.what {
            Wired::Alias { of, .. } => match of {
                Ok(from) => self.operand(emitter, scope, from, form),
                Err(error) => Some(emitter.unwritten_wire(error)),
            },
            Wired::Constant { value, ty, .. } => {
                let written = self.operand(emitter, scope, value, ResultForm::Whole)?;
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
                    Ok(from) => self.operand(emitter, scope, from, ResultForm::Whole)?,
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
                    .operand(emitter, scope, capture, ResultForm::Whole)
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
                    form
                };
                let called = emitter.called(at, call, form)?;
                self.arguments(emitter, scope, call, wire.sequenced, called)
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
                .operand(emitter, scope, from, ResultForm::Whole)
                .unwrap_or_else(|| "0".into()),
            Err(error) => emitter.unwritten_wire(error),
        }
    }

    fn arguments(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        call: &Call,
        sequenced: bool,
        called: String,
    ) -> Option<String> {
        // Print operand expressions in evaluation order so subgraphs and
        // helpers get their names in the same order as before the move.
        let order = call.evaluation_order();
        let mut written = vec![String::new(); call.inputs.len()];
        for &(index, input) in &order {
            let mut text = self.supply(emitter, scope, &input.from);
            if let Some((list, at)) = &input.entries {
                let Some(ty) = emitter.named_type(list) else {
                    return Some(
                        emitter.missing_reason(*at, reasons::with(&reasons::VALUE_TYPE, &[list])),
                    );
                };
                text = format!(
                    "[](const auto& entries_) {{ return {ty}(entries_.begin(), entries_.end()); }}({text})"
                );
            }
            written[index] = text;
        }
        let mut steps = String::new();
        if sequenced {
            // EXPR-2: snapshot values (including proxies) as the parameter
            // type. C++ alone makes no promise about argument order.
            for (index, input) in order {
                let name = names::temporary("argument", emitter.temporary());
                let held = std::mem::replace(&mut written[index], name.clone());
                let ty = match &input.constant {
                    Some((ty, at)) => emitter.written_type(ty, *at)?,
                    None => "auto".into(),
                };
                steps.push_str(&format!("const {ty} {name} = {held}; "));
            }
        }
        written.insert(0, WIRING.into());
        let call = format!("{called}({})", written.join(", "));
        Some(if sequenced {
            format!("[&] {{ {steps}return {call}; }}()")
        } else {
            call
        })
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
