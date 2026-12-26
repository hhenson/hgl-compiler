//! Writes what a graph wires: the function of a graph, and what an `eval`
//! calls. Part of the hgl-rust transpiler.
//!
//! ```text
//! GraphBody, RunPlan --[Writer]--> Piece: Rust, what it reaches, what is left out
//! ```
//!
//! A lifted call of a native candidate of core is a node of its own (FN-6). Its
//! type stands in the function of the graph, before the first step: one for each
//! such call in the source, however often a loop wires it.
//!
//! It prints the steps that lowering gives, in their order, and decides
//! nothing. It reads no expression and no callee of the typed tree: a value is
//! a [`Simple`] or it is declined. The first form that is not written is kept
//! in [`Reach::broken`], and the text of such a piece is not used.
//!
//! Every call is written with a path, `crate::f` or `::other_crate::f`, so a
//! local never hides the function (UNIT-12).

use std::collections::BTreeSet;
use std::fmt::{Display, Write as _};

use hgl_analyser::hir::Cell;
use hgl_analyser::{
    Argument, ConstantValue, DeclarationKind, Detail, LocalKind, Role, Scalar, Signature, Type,
};
use hgl_diagnostics::{Category, Code, Diagnostic, Location};
use hgl_lower::Lowered;
use hgl_lower::body::GraphBody;
use hgl_lower::each::{Each, Over};
use hgl_lower::pieces::Reach;
use hgl_lower::reasons::Reason;
use hgl_lower::runs::{Given, Mode, Replayed, RunPlan, Trace};
use hgl_lower::selection::{Form, Output, Step};
use hgl_lower::simple::{self, Simple};
use hgl_lower::statement::{Ordinary, Statement};
use hgl_lower::wire::{Call, Lifted, Operand, Unwritten, Wire, Wired};

use crate::names::{self, ProgramNames};
use crate::natives::{self, Node, Policy};
use crate::program::place;
use crate::{TARGET, codes};

/// The last time that an `eval` can name, from its start at 1 us: the end of the year
/// 9999 (TYPE-2). Replay times may lie past the run's exclusive end
/// (CEVAL-2, CRUN-2). The test host limits which cycles run.
const LAST_TIME: i64 = 253_402_300_799_999_998;

/// What one function or one test is written as.
#[derive(Default)]
pub(crate) struct Piece {
    /// Its Rust.
    pub(crate) text: String,
    /// The first form in it that is not written, and the functions it calls.
    pub(crate) reach: Reach,
    /// What its text names of the engine without a path.
    pub(crate) engine: BTreeSet<&'static str>,
    /// Whether its text names the crate `hgl_value_rules`.
    pub(crate) rules: bool,
    /// Whether it calls the crate's `failed`, which names that crate too.
    pub(crate) fails: bool,
}

impl Piece {
    /// A piece that is not written at all: `what`, at `at`.
    pub(crate) fn left_out(at: Location, what: impl Display) -> Self {
        let reach = Reach {
            broken: Some(unsupported(at, what)),
            ..Reach::default()
        };
        Self {
            reach,
            ..Self::default()
        }
    }
}

/// The report that the target does not write `what` yet, at `at`.
pub(crate) fn unsupported(at: Location, what: impl Display) -> Diagnostic {
    Diagnostic::error(
        Category::Build,
        Code::Local(codes::UNSUPPORTED),
        at,
        format!("the {TARGET} target does not write {what} yet"),
    )
}

/// What lowering does not express, for a message.
pub(crate) fn refusal(reason: &Reason, detail: Option<&str>) -> String {
    reason.text.replacen("{}", detail.unwrap_or("unknown"), 1)
}

/// Writes one piece of module `module`.
pub(crate) struct Writer<'a> {
    lowered: &'a Lowered<'a>,
    names: &'a ProgramNames,
    module: usize,
    /// The Rust name of each local of the body, by its place there.
    locals: Vec<String>,
    /// Which of them are assigned again: a `var` (CTRL-14).
    vars: Vec<bool>,
    /// The Rust of each input of an `eval`, in the order of the plan.
    inputs: Vec<String>,
    /// The types of the nodes of lifted calls so far, and how many there are.
    nodes: String,
    node_count: usize,
    piece: Piece,
}

impl<'a> Writer<'a> {
    pub(crate) fn new(lowered: &'a Lowered<'a>, names: &'a ProgramNames, module: usize) -> Self {
        Self {
            lowered,
            names,
            module,
            locals: Vec::new(),
            vars: Vec::new(),
            inputs: Vec::new(),
            nodes: String::new(),
            node_count: 0,
            piece: Piece::default(),
        }
    }

    /// The function of the graph at `declaration` of the module, whose body
    /// lowering gives as `graph` (FN-3).
    pub(crate) fn graph(
        mut self,
        declaration: usize,
        signature: &Signature,
        graph: &GraphBody,
    ) -> Piece {
        let unit = &self.lowered.program.modules[self.module];
        let declared = &unit.declarations[declaration];
        // FN-20: they are checked where the graph is built.
        if let Some(line) = unit.expectations[declaration].lines.first() {
            self.decline(line.at, "an `expect` line");
        }
        if let Some(written) = &unit.bodies[declaration] {
            let locals = &graph.body(written).locals;
            self.locals = names::locals(locals.iter().map(|local| local.name.as_str()));
            let vars = locals.iter().map(|local| local.kind == LocalKind::Var);
            self.vars = vars.collect();
        }
        self.piece.engine.insert("Wiring");
        let mut parameters = String::from("wiring: &mut Wiring");
        for (local, parameter) in signature.parameters.iter().enumerate() {
            let ty = if parameter.constant {
                self.scalar(&parameter.ty, parameter.at).to_string()
            } else {
                self.wire_type(&parameter.ty, parameter.at)
            };
            let _ = write!(parameters, ", {}: {ty}", self.locals[local]);
        }
        let result = match &signature.result {
            Some(ty) => format!(" -> {}", self.wire_type(ty, declared.at)),
            None => String::new(),
        };
        let body = self.statements(&graph.graph.body, 1, signature.result.is_some());
        self.piece.text = format!(
            "{}fn {}({parameters}){result} {{\n{}{body}}}\n",
            if declared.exported { "pub " } else { "" },
            self.names.functions[self.module][declaration],
            self.nodes,
        );
        self.piece
    }

    /// The statement of test `test` of the module that makes the run `plan`
    /// (TST-8, CEVAL-1). `statement` counts from one within that test.
    pub(crate) fn eval(mut self, test: usize, plan: &RunPlan, statement: usize) -> Piece {
        // SVC-11: one with adaptors to build, or that fails admission (RUN-2).
        // Lowering reports the second, and `hgl test` hears of it only here.
        let services = &self.lowered.services;
        if services.eval(self.module, test, plan.at).is_some()
            || services.refused(plan.at).is_some()
        {
            self.decline(plan.at, "a run that reaches a service");
        }
        if plan.mode == Mode::RealTime {
            self.decline(plan.at, "`run`");
        }
        if plan.bounds.configured() {
            self.decline(plan.at, "the bounds of a run");
        }
        let mut wired = String::new();
        for given in &plan.given {
            let input = self.given(given, plan.at, &mut wired);
            self.inputs.push(input);
        }
        match &plan.call {
            Ok(run) => {
                for step in &run.steps {
                    wired.push_str(&self.step(step, plan.at, 3, false));
                }
                // CEVAL-1: the result is recorded. A target with none is a
                // sink (TST-8).
                if plan.record.is_some() {
                    let result = self.operand(&run.result, plan.at);
                    let _ = writeln!(wired, "{}wiring.result({result});", indent(3));
                }
            }
            Err(unwritten) => self.refuse(unwritten),
        }
        let result = match &plan.record {
            None => "()",
            Some(record) => self.recorded(&record.ty, plan.at),
        };
        self.piece.text = format!(
            "        test.eval::<{result}>({statement}, |wiring| {{\n{wired}        }})?;\n"
        );
        self.piece
    }

    /// One input of an `eval` at `at` (EXPR-2). A trace is wired in `wired`, and
    /// its name given.
    fn given(&mut self, given: &Given, at: Location, wired: &mut String) -> String {
        match given {
            Given::Replayed(replayed) => {
                let name = names::input(self.inputs.len());
                let replay = self.replay(replayed);
                let _ = writeln!(wired, "{}let {name} = {replay};", indent(3));
                name
            }
            // It is held to fail in its turn. What is written here cannot fail, so
            // it stands where it is used.
            Given::Held { value, .. } => self.operand(value, at),
            _ => {
                self.decline(at, "an unrecognized `eval` argument form");
                String::new()
            }
        }
    }

    /// The engine's own `replay` of a trace written out (CEVAL-1, CEVAL-2). Core's
    /// is not needed for it.
    fn replay(&mut self, replayed: &Replayed) -> String {
        let ty = self.scalar(&replayed.ty, replayed.at);
        let cells = match &replayed.trace {
            Trace::Cells(cells) => self.cells(cells),
            _ => {
                self.decline(replayed.at, "a trace that is not written out");
                String::new()
            }
        };
        format!("wiring.replay::<{ty}>(vec![{cells}])")
    }

    /// The time and the value of each publication of a trace. A `_` is none, and
    /// the place of a cell is its time (TST-6), unless it has one (TST-7).
    fn cells(&mut self, cells: &[Cell]) -> String {
        let mut written = Vec::new();
        for (place, cell) in (0..).zip(cells) {
            let Some(published) = &cell.value else {
                continue;
            };
            let time = match &cell.time {
                None => place,
                Some(time) => match simple::micros(time) {
                    Some(micros) if micros <= LAST_TIME => micros,
                    Some(_) => {
                        self.decline(time.at, "a time of a trace past the year 9999");
                        continue;
                    }
                    None => {
                        self.decline(time.at, "a time of a trace that is no `duration` literal");
                        continue;
                    }
                },
            };
            if cell.publication.is_delta() {
                self.decline(published.at, "a delta in a trace");
            }
            let value = match simple::literal(published) {
                Some(value) => self.value(Some(value), published.at),
                None => {
                    self.decline(published.at, "a cell of a trace that is no literal");
                    continue;
                }
            };
            written.push(format!("({time}, {value})"));
        }
        written.join(", ")
    }

    /// The Rust of the type of a result that is recorded, one whose text the test
    /// host writes. That of an `f64` comes with slice V2.
    fn recorded(&mut self, ty: &Type, at: Location) -> &'static str {
        match ty {
            Type::Scalar(Scalar::I64 | Scalar::Bool) => self.scalar(ty, at),
            _ => {
                self.decline(at, format!("the record of a result of type `{ty}`"));
                "()"
            }
        }
    }

    /// The first form that is not written is the one reported.
    fn decline(&mut self, at: Location, what: impl Display) {
        let broken = &mut self.piece.reach.broken;
        broken.get_or_insert_with(|| unsupported(at, what));
    }

    /// Declines what lowering does not express.
    fn refuse(&mut self, unwritten: &Unwritten) {
        self.decline(
            unwritten.at,
            refusal(unwritten.reason, unwritten.parameter.as_deref()),
        );
    }

    /// The Rust of a value's type.
    fn scalar(&mut self, ty: &Type, at: Location) -> &'static str {
        match ty {
            Type::Scalar(Scalar::I64) => "i64",
            Type::Scalar(Scalar::F64) => "f64",
            Type::Scalar(Scalar::Bool) => "bool",
            _ => {
                self.decline(at, format!("the type `{ty}`"));
                "()"
            }
        }
    }

    /// The Rust of a connection's type.
    fn wire_type(&mut self, ty: &Type, at: Location) -> String {
        self.piece.engine.insert("Wire");
        format!("Wire<{}>", self.scalar(ty, at))
    }

    /// `statements`, at `depth`. `ends` where they are a value-returning
    /// function's whole body: a trailing `return` is written as Rust's tail
    /// expression, and a trailing `for` ends in `;` so Rust does not take its
    /// `()` as the function's result (FN-3, CTRL-5, CTRL-15).
    fn statements(&mut self, statements: &[Statement], depth: usize, ends: bool) -> String {
        let mut text = String::new();
        for (index, statement) in statements.iter().enumerate() {
            let ends = ends && index + 1 == statements.len();
            for (step_index, step) in statement.steps.iter().enumerate() {
                let ends = ends && step_index + 1 == statement.steps.len();
                text.push_str(&self.step(step, statement.at, depth, ends));
            }
        }
        text
    }

    /// One step of a statement at `at`.
    fn step(&mut self, step: &Step, at: Location, depth: usize, ends: bool) -> String {
        match step {
            Step::Wire(wire) => return self.wire(wire, depth, ends),
            Step::Each(each) => return self.each(each, depth, ends),
            Step::Refused { error, .. } => self.refuse(error),
            Step::KeyedMap(_) => self.decline(at, "a `map`"),
            Step::Reduction(_) => self.decline(at, "a `reduce`"),
            Step::Selection(selection) => {
                let what = format!("{} over a connection", keyword(selection.form));
                self.decline(selection.at, what);
            }
            Step::Choice(choice) => {
                let what = format!("{} in a graph", keyword(choice.form));
                self.decline(choice.at, what);
            }
            Step::Block(block) => self.decline(block.at, "a block in a graph"),
            Step::Evaluate(_) => self.decline(at, "an ordinary statement in a graph"),
            Step::Reserve(_) => self.decline(at, "a connection that is given its value later"),
            Step::Leave => self.decline(at, "a `return` with no value in a graph"),
        }
        String::new()
    }

    /// A connection made or named, with what takes it (FN-3, CTRL-14).
    fn wire(&mut self, wire: &Wire, depth: usize, ends: bool) -> String {
        let made = self.wired(wire);
        let indent = indent(depth);
        match &wire.gives {
            Some(Output::Var(local)) => {
                let name = &self.locals[*local];
                let binds = match (wire.declares.is_some(), self.vars[*local]) {
                    (false, _) => "",
                    (true, false) => "let ",
                    (true, true) => "let mut ",
                };
                format!("{indent}{binds}{name} = {made};\n")
            }
            Some(Output::Returned(_)) if ends => format!("{indent}{made}\n"),
            Some(Output::Returned(_)) => format!("{indent}return {made};\n"),
            // The call of a target with no result has no type (TST-8).
            Some(Output::Value { ty, .. }) if *ty == Type::Unknown => {
                format!("{indent}{made};\n")
            }
            Some(Output::Value { name, .. }) => {
                format!("{indent}let {} = {made};\n", names::temporary(name.0))
            }
            None => format!("{indent}{made};\n"),
        }
    }

    /// The Rust expression of what `wire` connects.
    fn wired(&mut self, wire: &Wire) -> String {
        let what = match &wire.what {
            Wired::Alias { of: Ok(of), .. } => return self.operand(of, wire.at),
            Wired::Alias {
                of: Err(unwritten), ..
            } => {
                self.refuse(unwritten);
                return String::new();
            }
            Wired::Call { call, .. } => return self.call(call, wire.at),
            Wired::Lifted { lifted, .. } => return self.lifted(lifted, wire.at),
            Wired::Child { .. } => "a part of a connection",
            Wired::Made { .. } => "a connection made of parts",
            Wired::Read { .. } => "a read of a connection",
            Wired::Capture { .. } | Wired::Captured { .. } => "a `capture`",
            Wired::Constant { .. } => "an ordinary value as a connection",
            Wired::Silent { .. } => "a connection that never ticks",
            Wired::View { .. } => "a connection taken as another type",
        };
        self.decline(wire.at, what);
        String::new()
    }

    /// A call of a graph's or a node's function. The arguments are looked at
    /// as they are evaluated and written in the order of the parameters
    /// (EXPR-2): each is a name or a literal, so where it is written changes
    /// nothing.
    fn call(&mut self, call: &Call, at: Location) -> String {
        let program = self.lowered.program;
        let Some((module, declaration)) = call.callee.declaration() else {
            self.decline(at, "a call of an anonymous function");
            return String::new();
        };
        let declared = &program.modules[module].declarations[declaration];
        // Core's functions are written once a program can reach one (R2.7).
        if program.core() == Some(module) {
            self.decline(at, format!("a call of core's `{}`", declared.name));
            return String::new();
        }
        // GEN-2: a function for each instance comes with slice R2.7.
        if call.instance.is_some() {
            self.decline(at, format!("a call of the generic `{}`", declared.name));
        }
        let reads = call.inputs.iter().any(|input| !input.reads.is_empty());
        if reads || !call.publishes.is_empty() {
            self.decline(at, "a call that reads what its connections hold");
        }
        let mut arguments = vec![String::new(); call.inputs.len()];
        for (slot, input) in call.evaluation_order() {
            arguments[slot] = match &input.from {
                Ok(from) => self.operand(from, at),
                Err(unwritten) => {
                    self.refuse(unwritten);
                    continue;
                }
            };
        }
        self.piece.reach.uses.insert((module, declaration, None));
        let function = &self.names.functions[module][declaration];
        let path = if module == self.module {
            "crate".to_string()
        } else {
            format!("::{}", self.names.crates[module])
        };
        arguments.insert(0, "wiring".to_string());
        format!("{path}::{function}({})", arguments.join(", "))
    }

    /// A value function over connections: a node of its own (FN-6). That of a
    /// native candidate of core is written. Nothing writes that of a function yet
    /// (slice 2b), so the call is declined. Its text is what the golden has.
    fn lifted(&mut self, lifted: &Lifted, at: Location) -> String {
        let call = &lifted.call;
        let Some((module, declaration)) = call.callee.declaration() else {
            self.decline(at, "an anonymous function over connections");
            return String::new();
        };
        let program = self.lowered.program;
        let declared = &program.modules[module].declarations[declaration];
        let name = &declared.name;
        if let DeclarationKind::NativeCandidate(Role::Value, _) = declared.kind
            && program.core() == Some(module)
            && let Detail::Callable(signature) = &program.modules[module].details[declaration]
        {
            return self.native(name, signature, lifted, at);
        }
        self.decline(at, format!("the lifted call of `{name}`"));
        let (mut consts, mut inputs) = (Vec::new(), String::new());
        for from in call
            .inputs
            .iter()
            .filter_map(|input| input.from.as_ref().ok())
        {
            let written = self.operand(from, at);
            match from {
                Operand::Local { .. } | Operand::Temp { .. } => {
                    let _ = write!(inputs, "{written},");
                }
                _ => consts.push(written),
            }
        }
        let consts = match consts.as_slice() {
            [one] => one.clone(),
            many => format!("({})", many.join(", ")),
        };
        let node = names::type_name(name);
        format!("wiring.node::<{node}>({consts}, ({inputs}))")
    }

    /// A lifted call of core's native candidate `name`, which `signature`
    /// declares: a node whose inputs are the connections, and whose `const` is the
    /// other operand, where it has one (FN-6). The body that lowering gives with it
    /// is of the typed tree, and is not read.
    fn native(
        &mut self,
        name: &str,
        signature: &Signature,
        lifted: &Lifted,
        at: Location,
    ) -> String {
        let call = &lifted.call;
        let mut candidates = natives::candidates(name, signature).peekable();
        if candidates.peek().is_none() {
            self.decline(at, format!("the lifted call of `{name}`"));
            return String::new();
        }
        // NUM-3, NUM-12, OPS-7, OPS-8: only the supplied member selects a body.
        let policy = signature
            .generics
            .iter()
            .zip(call.callee.generics())
            .find_map(|(generic, argument)| {
                let member = match argument {
                    Argument::Constant(constant) => match &constant.value {
                        ConstantValue::Member(member) => Some(&*member.name),
                        _ => None,
                    },
                    _ => None,
                };
                match generic.name.as_str() {
                    "zero" => Some(("zero", member, Policy::Zero(member))),
                    "invalid" => Some(("invalid", member, Policy::Invalid(member))),
                    _ => None,
                }
            });
        let selected = policy.map_or(Policy::None, |(_, _, selected)| selected);
        let result = signature.result.as_ref().map(Type::to_string);
        let Some(native) = candidates
            .find(|native| native.policy == selected && Some(native.result) == result.as_deref())
        else {
            if let Some((option, member, _)) = policy {
                let option = match member {
                    Some(member) => format!("`{option}: .{member}`"),
                    None => format!("a `{option}` that is not known"),
                };
                self.decline(at, format!("the lifted call of `{name}` with {option}"));
            } else {
                self.decline(at, format!("the lifted call of `{name}`"));
            }
            return String::new();
        };
        let result = self.scalar(signature.result.as_ref().unwrap(), at);
        let reads = call.inputs.iter().any(|input| !input.reads.is_empty());
        if reads || !call.publishes.is_empty() {
            self.decline(
                at,
                format!("the lifted call of `{name}`, which reads what its connections hold"),
            );
        }
        let mut node = Node::default();
        for (parameter, input) in signature.parameters.iter().zip(&call.inputs) {
            let from = match &input.from {
                Ok(from) => self.operand(from, at),
                Err(unwritten) => {
                    self.refuse(unwritten);
                    continue;
                }
            };
            let ty = self.scalar(&parameter.ty, at);
            // The entries of `admits` are in the order of the arguments written.
            let admits = input.written.and_then(|written| lifted.admits.get(written));
            match admits {
                Some(Some(admits)) => {
                    // FN-11: these nodes take required scalar inputs directly.
                    let reason = if admits.fallback.is_some() {
                        Some("with a fallback value".to_string())
                    } else if admits.holds_back {
                        Some("that can hold back the call".to_string())
                    } else if admits.input != parameter.ty {
                        Some(format!("with connection type `{}`", admits.input))
                    } else {
                        None
                    };
                    if let Some(reason) = reason {
                        self.decline(
                            at,
                            format!(
                                "the input `{}` of the lifted call of `{name}` {reason}",
                                parameter.name
                            ),
                        );
                    }
                    node.inputs.push(natives::Given {
                        name: &parameter.name,
                        ty,
                        from,
                    });
                }
                // One operand at least is a connection, and no entry has a third.
                Some(None) if node.constant.is_none() => {
                    node.constant = Some(natives::Given {
                        name: &parameter.name,
                        ty,
                        from,
                    });
                }
                Some(None) => self.decline(
                    at,
                    format!(
                        "the additional constant argument `{}` of the lifted call of `{name}`",
                        parameter.name
                    ),
                ),
                None => self.decline(
                    at,
                    format!(
                        "the implicit argument `{}` of the lifted call of `{name}`",
                        parameter.name
                    ),
                ),
            }
        }
        let ty = format!("{}{}", names::type_name(name), self.node_count);
        self.node_count += 1;
        self.piece.engine.extend(natives::ENGINE);
        self.piece.rules |= native.uses_rules();
        self.piece.fails |= native.fails;
        // ERR-17.3, ERR-17.5: the native node fails at the lifted operation.
        let place = place(self.lowered, self.module, lifted.at);
        self.nodes.push_str(&node.text(native, result, &ty, &place));
        node.wired(&ty)
    }

    /// A connection by its name, or an ordinary value. `at` is the step's.
    fn operand(&mut self, operand: &Operand, at: Location) -> String {
        match operand {
            Operand::Local { local, .. } => self.locals[*local].clone(),
            Operand::Temp { name, .. } => names::temporary(name.0),
            Operand::Value { value, .. } => self.value(operand.simple(), value.value.at),
            Operand::Default { value, .. } => self.value(operand.simple(), value.value.at),
            Operand::Input { index, .. } if *index < self.inputs.len() => {
                self.inputs[*index].clone()
            }
            Operand::Null { .. } => {
                // UNIT-8: lowering supplies null for an omitted nullable argument.
                self.decline(at, "an omitted nullable argument supplied as `null`");
                String::new()
            }
            Operand::Input { .. } => {
                self.decline(at, "a run input without a supplied argument");
                String::new()
            }
        }
    }

    /// `value`, written at `at`, which is declined where it is not simple.
    fn value(&mut self, value: Option<Simple>, at: Location) -> String {
        match value {
            Some(Simple::Int(value)) => value.to_string(),
            // `{:?}` writes the shortest literal that reads back as the same
            // `f64`, never one that would be an integer.
            Some(Simple::Float(value)) => format!("{value:?}"),
            Some(Simple::Bool(value)) => value.to_string(),
            Some(Simple::Local(local)) => self.locals[local].clone(),
            Some(Simple::Null) => {
                self.decline(at, "a `null` value");
                String::new()
            }
            None => {
                self.decline(at, "an ordinary value that is no literal and no local");
                String::new()
            }
        }
    }

    /// `for k in a..<b` over an ordinary range (CTRL-15, EXPR-16): each pass
    /// wires in this graph, as the graph is built. `ends` is true where the
    /// loop ends a value-returning function's body (FN-3, CTRL-5), so a
    /// trailing `;` keeps Rust from taking the loop's `()` as the result.
    fn each(&mut self, each: &Each, depth: usize, ends: bool) -> String {
        let what = match (&each.over, each.names.as_slice(), &each.entry) {
            // EXPR-17: a comprehension collects connections even over a range.
            (_, _, Some(_)) => "a list comprehension in a graph",
            (Over::While(_), _, _) => "a `while` loop in a graph",
            (Over::Positions { .. } | Over::Children { .. }, _, _) => {
                "a `for` loop over a list connection in a graph"
            }
            (Over::Values(_), _, _) => "a `for` loop over an ordinary collection in a graph",
            (Over::Range { lower, upper }, [name], _) => {
                return self.range((lower, upper), *name, &each.pass, depth, ends);
            }
            (Over::Range { .. }, _, _) => "a range `for` loop without a single binding",
        };
        self.decline(each.at, what);
        String::new()
    }

    /// The single binding and body of a half-open range loop (CTRL-15).
    fn range(
        &mut self,
        (lower, upper): (&Ordinary, &Ordinary),
        name: usize,
        pass: &[Statement],
        depth: usize,
        ends: bool,
    ) -> String {
        let mut bound = |bound: &Ordinary| {
            let simple = bound.simple();
            let written = self.value(simple, bound.value.at);
            (simple, written)
        };
        let (first, mut lower) = bound(lower);
        let (_, upper) = bound(upper);
        // Two literals alone would be of Rust's `i32`.
        if let Some(Simple::Int(_)) = first {
            lower.push_str("_i64");
        }
        let name = self.locals[name].clone();
        let pass = self.statements(pass, depth + 1, false);
        let indent = indent(depth);
        let end = if ends { ";" } else { "" };
        format!("{indent}for {name} in {lower}..{upper} {{\n{pass}{indent}}}{end}\n")
    }
}

/// An `if` or a `switch`, for a message.
fn keyword(form: Form) -> String {
    let article = match form {
        Form::If => "an",
        Form::Switch => "a",
    };
    format!("{article} `{}`", form.keyword())
}

fn indent(depth: usize) -> String {
    "    ".repeat(depth)
}
