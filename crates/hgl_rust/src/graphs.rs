//! Writes what a graph wires: the function of a graph, and what an `eval`
//! calls. Part of the hgl-rust transpiler.
//!
//! ```text
//! GraphBody, RunPlan --[Writer]--> Piece: Rust, what it reaches, what is left out
//! ```
//!
//! Each lifted call of a native candidate of core has its own Rust type in
//! the graph function, however often a loop wires it. Equal calls share the
//! first one's node when the graph is wired (FN-3, FN-6).
//!
//! It prints the steps that lowering gives, in their order, and decides
//! nothing. It reads no expression and no callee of the typed tree: a value is
//! supplied by lowering as a [`Simple`], a decoded literal or a lowered default.
//! The first form that is not written is kept
//! in [`Reach::broken`], and the text of such a piece is not used.
//!
//! Every call is written with a path, `crate::f` or `::other_crate::f`, so a
//! local never hides the function (UNIT-12).

use std::collections::{BTreeSet, HashMap};
use std::fmt::{Display, Write as _};

use hgl_analyser::hir::Local;
use hgl_analyser::{DeclarationKind, Detail, LocalKind, Phase, Role, Scalar, Signature, Type};
use hgl_diagnostics::{Category, Code, Diagnostic, Location};
use hgl_lower::Lowered;
use hgl_lower::body::GraphBody;
use hgl_lower::instances::Instance;
use hgl_lower::operations::{Form as OperationForm, OperationId};
use hgl_lower::pieces::{Reach, Used};
use hgl_lower::reasons::Reason;
use hgl_lower::selection::{Form, Output, Step};
use hgl_lower::simple::Simple;
use hgl_lower::statement::Statement;
use hgl_lower::wire::{Call, Lifted, Operand, Unwritten, Wire, Wired};

use crate::collections::nested;
use crate::composites::{Shape, port_type};
use crate::names::{self, ProgramNames};
use crate::natives::{self, Node};
use crate::nodes::Cycle;
use crate::program::place;
use crate::{TARGET, codes, reasons};

mod branches;
mod captures;
mod comprehensions;
mod constants;
mod fixed_maps;
mod lifted;
mod list_traces;
mod loops;
mod map_forms;
mod maps;
mod ordinary;
mod reads;
mod rebinds;
mod reductions;
mod results;
mod structs;
mod test_body;
mod texts;

pub(crate) use structs::{WIRE as STRUCT_WIRE, given_apart, put_together, uncarried};

/// What one function or one test is written as.
#[derive(Default)]
pub(crate) struct Piece {
    /// Its Rust.
    pub(crate) text: String,
    /// The first form in it that is not written, and the functions it calls.
    pub(crate) reach: Reach,
    /// UNIT-11. The first call of each core dependency, for a refusal there.
    pub(crate) core_calls: Vec<(Used, Location)>,
    /// UNIT-11. Whether it is a function of core, and not one that a test of core declares.
    /// What is not written of it is reported only where a program or a test calls it.
    pub(crate) of_core: bool,
    /// What its text names of the engine without a path.
    pub(crate) engine: BTreeSet<&'static str>,
    /// Whether its text names the crate `hgl_value_rules`.
    pub(crate) rules: bool,
    /// Whether it calls the crate's `failed`, which names that crate too.
    pub(crate) fails: bool,
    /// The modules that its calls of selected functions are of and its own does not import,
    /// each with the place of the call.
    pub(crate) unimported: Vec<(usize, Location)>,
}

impl Piece {
    /// Record a dependency and keep the user location for core calls.
    pub(crate) fn uses(&mut self, used: Used, at: Location, core: Option<usize>) {
        if Some(used.0) == core {
            if self.reach.uses.insert(used.clone()) {
                self.core_calls.push((used, at));
            }
        } else {
            self.reach.uses.insert(used);
        }
    }

    /// Notes a call at `at` of a function of `module` from the crate of `own`. It can stand
    /// in a crate that uses this one: an instance of a generic function stands in the crate
    /// of its own module and can call a candidate of a module that it does not import (GEN-2,
    /// GEN-16). Whether the crates would then use each other is known once all are written
    /// (`program::decline_cycles`). Gives what is not written where core would call the
    /// program: nearly every crate uses that of core.
    pub(crate) fn calls(
        &mut self,
        lowered: &Lowered,
        core: Option<usize>,
        own: usize,
        (module, at): (usize, Location),
    ) -> Result<(), &'static Reason> {
        if module == own || core == Some(module) {
            return Ok(());
        }
        if core == Some(own) {
            return Err(&reasons::CORE_CALLS_BACK);
        }
        let mut files = lowered.program.modules[own].files.iter();
        let imported = files.any(|file| file.imports.iter().any(|of| of.module == Some(module)));
        if !imported {
            self.unimported.push((module, at));
        }
        Ok(())
    }

    /// Include a lowered expression, keeping the earliest refusal.
    pub(crate) fn expression(&mut self, value: Piece) -> String {
        self.engine.extend(value.engine);
        self.rules |= value.rules;
        self.fails |= value.fails;
        self.reach.uses.extend(value.reach.uses);
        self.core_calls.extend(value.core_calls);
        self.unimported.extend(value.unimported);
        if self.reach.broken.is_none() {
            self.reach.broken = value.reach.broken;
        }
        value.text
    }

    /// A piece that is not written at all: `what`, at `at`.
    pub(crate) fn left_out(at: Location, what: impl Display) -> Self {
        Self::broken(unsupported(at, what))
    }

    /// A piece that is not written at all, for the reason `report` gives.
    pub(crate) fn broken(report: Diagnostic) -> Self {
        let reach = Reach {
            broken: Some(report),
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
    let what = what.to_string();
    let mut diagnostic = Diagnostic::error(
        Category::Build,
        Code::Local(codes::UNSUPPORTED),
        at,
        format!("the {TARGET} target does not write {what} yet"),
    );
    diagnostic.unsupported_form = Some(what.into());
    diagnostic
}

/// The report of a named refusal, of lowering or of this target, with the issue it names.
pub(crate) fn refused(at: Location, reason: &Reason, detail: Option<&str>) -> Diagnostic {
    reason.report(TARGET, codes::UNSUPPORTED, at, reason.form(detail))
}

/// The engine’s shared string representation (TYPE-1).
pub(crate) const STR: &str = "::hgl_engine::types::Str";

/// A scalar represented directly by the engine.
pub(crate) const CMP: &str = "::hgl_value_rules::compare::CmpResult";

/// OPS-3. Member order in core's declaration.
pub(crate) fn comparison_member(index: usize) -> String {
    let member = ["Less", "Equivalent", "Greater", "Unordered"][index];
    format!("{CMP}::{member}")
}

/// Scalar representations shared by graph and ordinary code.
pub(crate) fn scalar_type(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::Named {
            name,
            kind: hgl_analyser::NamedKind::Enum,
            ..
        } if name == "CmpResult" => Some(CMP),
        Type::Scalar(Scalar::I64) => Some("i64"),
        Type::Scalar(Scalar::F64) => Some("f64"),
        Type::Scalar(Scalar::Bool) => Some("bool"),
        Type::Scalar(Scalar::Str) => Some(STR),
        Type::Scalar(Scalar::Date) => Some("::hgl_value_rules::temporal::Date"),
        Type::Scalar(Scalar::Time) => Some("::hgl_value_rules::temporal::Time"),
        Type::Scalar(Scalar::Datetime) => Some("::hgl_value_rules::temporal::DateTime"),
        Type::Scalar(Scalar::CivilDatetime) => Some("::hgl_value_rules::temporal::CivilDateTime"),
        Type::Scalar(Scalar::Duration) => Some("::hgl_value_rules::temporal::Duration"),
        _ => None,
    }
}

/// The Rust type of a member of an enum of a program (TYPE-7), on a connection and as an
/// ordinary value alike. No type is generated for an enum, so any crate can name one.
pub(crate) const MEMBER: &str = "::hgl_engine::types::Member";

/// The Rust of the member at `index` of the enum at `declaration`, named as a program
/// writes it: `Side.buy`.
pub(crate) fn enum_member(
    program: &hgl_analyser::Program,
    (module, declaration): (usize, usize),
    index: usize,
) -> String {
    let unit = &program.modules[module];
    let Detail::Enum(read) = &unit.details[declaration] else {
        unreachable!("a member is of an enum");
    };
    let (of, member) = (
        &unit.declarations[declaration].name,
        &read.members[index].name,
    );
    format!("{MEMBER}::new({index}, {:?})", format!("{of}.{member}"))
}

/// The Rust type of what a connection of `ty` carries that is a scalar or an enum.
pub(crate) fn single_type(ty: &Type) -> Option<&'static str> {
    let member = matches!(
        ty,
        Type::Named {
            kind: hgl_analyser::NamedKind::Enum,
            ..
        }
    );
    scalar_type(ty).or(member.then_some(MEMBER))
}

/// A string, also inside a nullable, needs a clone when read by value.
pub(crate) fn text_payload(ty: &Type) -> bool {
    let inner = match ty {
        Type::Nullable(inner) => inner.as_ref(),
        _ => ty,
    };
    scalar_type(inner) == Some(STR)
}

/// FN-3, TYPE-5, TYPE-10. A graph can pass the same array of wires to
/// many parameters. Borrow it so those arguments need only one copy,
/// even when a tuple contains the array.
fn borrows(signature: &Signature, slot: usize) -> bool {
    signature
        .parameters
        .get(slot)
        .is_some_and(|parameter| !parameter.constant && composite_input(&parameter.ty))
}

/// TYPE-5, TYPE-10. These connections contain their wires inline.
fn composite_input(ty: &Type) -> bool {
    matches!(ty, Type::List { size: Some(_), .. } | Type::Tuple(_))
}

/// FN-3. The temporary that holds a reference after a block or choice.
fn composite_result(output: Option<&Output>) -> Option<u32> {
    match output {
        Some(Output::Value { name, ty }) if composite_input(ty) => Some(name.0),
        _ => None,
    }
}

/// Writes one piece of module `module`.
pub(crate) struct Writer<'a> {
    lowered: &'a Lowered<'a>,
    names: &'a ProgramNames,
    module: usize,
    /// The Rust name of each local of the body, by its place there.
    locals: Vec<String>,
    /// Graph parameters whose wires the caller owns (FN-3).
    borrowed: BTreeSet<usize>,
    /// Named graph connections that own a heap allocation, including
    /// those declared within a block or choice arm.
    boxed: BTreeSet<usize>,
    /// Composite temporaries in this run of steps, numbered by lowering.
    borrowed_temps: BTreeSet<u32>,
    /// Which of them are assigned again: a `var` (CTRL-14).
    vars: Vec<bool>,
    /// Which of them are connections of a struct, whose Rust is no `Copy`.
    structs: Vec<bool>,
    /// Which of them, as ordinary values, a second read has to clone.
    owned: Vec<bool>,
    /// The type of each of them.
    types: Vec<Type>,
    /// The locals themselves, for a value that is worked out as the graph is built.
    bindings: Vec<Local>,
    /// Where the selections are whose branch is being written, the outermost first.
    around: Vec<Location>,
    /// The `var`s that the branch at hand has of the graph around it.
    held: BTreeSet<usize>,
    /// Those that the step at hand reads.
    reads: BTreeSet<usize>,
    /// What the branch at hand makes of the struct that it gives.
    apart: Option<branches::Apart>,
    /// The locals that hold a `capture`, which has no type (ERR-7).
    captured: BTreeSet<usize>,
    /// The Rust of each input of an `eval`, in the order of the plan.
    inputs: Vec<String>,
    /// EXPR-2. The ordinary arguments that have a `let` before the producers of those after
    /// them: its name, by the place of the operand in lowering's steps.
    ahead: HashMap<*const Operand, String>,
    /// EXPR-2, CTRL-14. In the same way, the connections that are taken before an operand
    /// after them rebinds their `var` (`rebinds`).
    kept: HashMap<*const Operand, String>,
    /// How many names `ahead` and `kept` have given.
    ahead_count: usize,
    /// CRUN-3. The start of the `eval` at hand is known only as the test runs.
    unknown_start: bool,
    /// What the trace at hand needs that the test works out (TST-5, TST-7).
    computed: test_body::Computed,
    /// The types of the nodes of lifted calls so far, and how many there are.
    nodes: String,
    node_count: usize,
    /// How many inputs its `map`s have so far, and how many anonymous functions it has.
    member_count: usize,
    anonymous_count: usize,
    /// The types of a test that stand for the names of a dictionary's entries.
    described: String,
    /// Return immediately on construction failure. A failed plan never runs.
    abort: String,
    piece: Piece,
}

impl<'a> Writer<'a> {
    pub(crate) fn new(lowered: &'a Lowered<'a>, names: &'a ProgramNames, module: usize) -> Self {
        Self {
            lowered,
            names,
            module,
            locals: Vec::new(),
            borrowed: BTreeSet::new(),
            borrowed_temps: BTreeSet::new(),
            boxed: BTreeSet::new(),
            vars: Vec::new(),
            structs: Vec::new(),
            owned: Vec::new(),
            types: Vec::new(),
            bindings: Vec::new(),
            around: Vec::new(),
            held: BTreeSet::new(),
            reads: BTreeSet::new(),
            apart: None,
            captured: BTreeSet::new(),
            inputs: Vec::new(),
            ahead: HashMap::new(),
            kept: HashMap::new(),
            ahead_count: 0,
            unknown_start: false,
            computed: test_body::Computed::default(),
            nodes: String::new(),
            node_count: 0,
            member_count: 0,
            anonymous_count: 0,
            described: String::new(),
            abort: "return;".into(),
            piece: Piece::default(),
        }
    }

    /// The function of the graph at `declaration` of the module, whose body
    /// lowering gives as `graph` (FN-3).
    pub(crate) fn graph(
        mut self,
        declaration: usize,
        instance: Option<&Instance>,
        graph: &GraphBody,
    ) -> Piece {
        let unit = &self.lowered.program.modules[self.module];
        let declared = &unit.declarations[declaration];
        // FN-20: they are checked where the graph is built.
        if let Some(line) = unit.expectations[declaration].lines.first() {
            self.decline_for(line.at, &reasons::EXPECT_LINE, None);
        }
        let Detail::Callable(signature) = &unit.details[declaration] else {
            unreachable!("a graph has a callable signature");
        };
        let (signature, written) = match instance {
            Some(instance) => (&instance.signature, Some(&instance.body)),
            None => (signature, unit.bodies[declaration].as_ref()),
        };
        if let Some(written) = written {
            self.name_locals(&graph.body(written).locals);
        }
        let name = self.names.function((self.module, declaration), instance);
        let public = names::is_public(self.lowered.program, (self.module, declaration));
        let name = format!("{}fn {name}", if public { "pub " } else { "" });
        self.function(&name, signature, declared.at, graph)
    }

    /// Gives each of a body's `locals` its Rust name.
    fn name_locals(&mut self, locals: &[Local]) {
        self.locals = names::locals(locals.iter().map(|local| local.name.as_str()));
        self.vars = locals
            .iter()
            .map(|local| local.kind == LocalKind::Var)
            .collect();
        self.owned = locals.iter().map(|local| self.owned(&local.ty)).collect();
        self.structs = locals
            .iter()
            .map(|local| structs::struct_of(&local.ty).is_some())
            .collect();
        self.types = locals.iter().map(|local| local.ty.clone()).collect();
        self.bindings = locals.to_vec();
    }

    /// The Rust function of a graph, whose text begins with `name`. Its locals are named.
    fn function(
        mut self,
        name: &str,
        signature: &Signature,
        at: Location,
        graph: &GraphBody,
    ) -> Piece {
        self.piece.engine.insert("Wiring");
        // FN-3, RUN-4. Local snapshots can outlive a rebind, so store an
        // owned copy outside the graph frame, even inside a choice arm.
        for (local, ty) in self
            .types
            .iter()
            .enumerate()
            .skip(signature.parameters.len())
        {
            if composite_input(ty) {
                self.boxed.insert(local);
            }
        }
        let mut parameters = String::from("wiring: &mut Wiring");
        for (local, parameter) in signature.parameters.iter().enumerate() {
            let ty = if parameter.constant {
                self.setting_type(&parameter.ty, parameter.at)
            } else {
                self.wire_type(&parameter.ty, parameter.at)
            };
            let borrow = if borrows(signature, local) {
                self.borrowed.insert(local);
                "&"
            } else {
                ""
            };
            let _ = write!(parameters, ", {}: {borrow}{ty}", self.locals[local]);
        }
        let result = match &signature.result {
            Some(ty) => {
                self.abort = format!("return {};", self.silent(ty, at));
                format!(" -> {}", self.wire_type(ty, at))
            }
            None => String::new(),
        };
        let body = self.statements(&graph.graph.body, 1, signature.result.is_some());
        self.piece.text = format!("{name}({parameters}){result} {{\n{}{body}}}\n", self.nodes,);
        self.piece
    }

    /// The first form that is not written is the one reported.
    fn decline(&mut self, at: Location, what: impl Display) {
        let broken = &mut self.piece.reach.broken;
        broken.get_or_insert_with(|| unsupported(at, what));
    }

    /// The same for a refusal of the catalogue ([`crate::reasons`]), with `detail` where
    /// its text has a place for it.
    fn decline_for(&mut self, at: Location, reason: &'static Reason, detail: Option<&str>) {
        let broken = &mut self.piece.reach.broken;
        broken.get_or_insert_with(|| refused(at, reason, detail));
    }

    /// Declines what lowering does not express.
    fn refuse(&mut self, unwritten: &Unwritten) {
        let detail = unwritten.parameter.as_deref();
        self.broken(refused(unwritten.at, unwritten.reason, detail));
    }

    /// Keeps `report` where it is the first of the piece.
    fn broken(&mut self, report: Diagnostic) {
        self.piece.reach.broken.get_or_insert(report);
    }

    /// The Rust of a value's type.
    fn scalar(&mut self, ty: &Type, at: Location) -> &'static str {
        scalar_type(ty).unwrap_or_else(|| {
            self.decline_for(at, &reasons::VALUE_TYPE, Some(&ty.to_string()));
            "()"
        })
    }

    /// The Rust of a connection's type.
    fn wire_type(&mut self, ty: &Type, at: Location) -> String {
        if let Some(held) = structs::struct_of(ty) {
            self.carries(held, at);
            return structs::WIRE.to_string();
        }
        self.piece.engine.insert("Wire");
        // TYPE-5: a tuple or a fixed list is a connection for each part.
        if let Some(shape) = Shape::of(self.lowered.program, ty) {
            return shape.wires();
        }
        format!("Wire<{}>", self.port(ty, at))
    }

    /// The Rust of what a connection of `ty` carries, which has no parts.
    fn port(&mut self, ty: &Type, at: Location) -> String {
        port_type(self.lowered.program, ty)
            .or_else(|| nested(ty))
            .unwrap_or_else(|| self.single(ty, at).to_string())
    }

    /// The Rust of a connection's scalar or enum.
    fn single(&mut self, ty: &Type, at: Location) -> &'static str {
        single_type(ty).unwrap_or_else(|| self.scalar(ty, at))
    }

    /// The Rust of the member at `index` of the enum `ty` (TYPE-7).
    fn member_of(&self, ty: &Type, index: usize) -> String {
        if scalar_type(ty) == Some(CMP) {
            return comparison_member(index);
        }
        let Type::Named {
            module,
            declaration,
            ..
        } = ty
        else {
            unreachable!("a member is of an enum");
        };
        enum_member(self.lowered.program, (*module, *declaration), index)
    }

    /// The member of an enum that `value` names, if it does.
    fn member_literal(&self, value: &hgl_analyser::hir::Expr) -> Option<String> {
        let member = hgl_lower::simple::enum_member(value)?;
        Some(self.member_of(&value.ty, member))
    }

    /// `statements`, at `depth`. `ends` where they are a value-returning
    /// function's whole body: a trailing `return` is written as Rust's tail
    /// expression, and a trailing `for` ends in `;` so Rust does not take its
    /// `()` as the function's result (FN-3, CTRL-5, CTRL-15).
    fn statements(&mut self, statements: &[Statement], depth: usize, ends: bool) -> String {
        let mut text = String::new();
        for (index, statement) in statements.iter().enumerate() {
            let ends = ends && index + 1 == statements.len();
            text.push_str(&self.steps(&statement.steps, statement.at, depth, ends));
        }
        text
    }

    /// MESH-1: report an ask at its own site even when the enclosing
    /// selection, map or result type would otherwise be declined first.
    fn mesh_ask(&self, step: &Step) -> Option<Location> {
        let nested = |body: &[Statement]| {
            body.iter()
                .flat_map(|statement| &statement.steps)
                .find_map(|step| self.mesh_ask(step))
        };
        match step {
            Step::Wire(wire) => match &wire.what {
                Wired::Ask { ask, .. } => Some(ask.site),
                Wired::Call { call, .. } => {
                    nested(&call.graph.as_deref()?.as_ref().ok()?.graph.body)
                }
                Wired::Capture { capture, .. } => nested(&capture.child.body),
                _ => None,
            },
            Step::KeyedMap(map) => nested(&map.child.body),
            Step::Reduction(fold) => nested(&fold.child.body),
            Step::Selection(selection) => selection
                .branches
                .iter()
                .find_map(|branch| nested(&branch.body.body)),
            Step::Choice(choice) => choice.arms.iter().find_map(|arm| nested(&arm.body)),
            Step::Block(block) => nested(&block.body),
            Step::Each(each) => nested(&each.pass),
            _ => None,
        }
    }

    /// One step of a statement at `at`.
    fn step(&mut self, step: &Step, at: Location, depth: usize, ends: bool) -> String {
        if let Some(site) = self.mesh_ask(step) {
            self.piece.reach.broken = Some(refused(site, &reasons::MESH_ASK, None));
            return String::new();
        }
        if let Some(temp) = step.temp() {
            self.borrowed_temps.remove(&temp.0);
        }
        if let Step::Wire(wire) = step {
            return self.wire(wire, depth, ends);
        }
        // CTRL-1, CTRL-10. Each ordinary body numbers its own temporaries
        // from zero. Its result belongs to the surrounding run of steps.
        let (outer, output) = match step {
            Step::Choice(choice) => (
                std::mem::take(&mut self.borrowed_temps),
                choice.gives.as_ref(),
            ),
            Step::Block(block) => (
                std::mem::take(&mut self.borrowed_temps),
                block.gives.as_ref(),
            ),
            Step::Each(each) => (
                self.borrowed_temps.clone(),
                each.entry.as_ref().map(|entry| &entry.gives),
            ),
            // Maps and temporal selections can also read outer operands.
            // CTRL-4. At most one of its results is the value of the expression.
            Step::Selection(selection) => {
                let mut gives = selection.gives.iter();
                let value = gives.find(|output| matches!(output, Output::Value { .. }));
                (self.borrowed_temps.clone(), value)
            }
            _ => (self.borrowed_temps.clone(), None),
        };
        let text = self.nested_step(step, at, depth, ends);
        self.borrowed_temps = outer;
        if let Some(name) = composite_result(output) {
            self.borrowed_temps.insert(name);
        }
        text
    }

    /// Write a step that may introduce its own run of wire steps.
    fn nested_step(&mut self, step: &Step, at: Location, depth: usize, ends: bool) -> String {
        match step {
            Step::Wire(_) => unreachable!("handled before entering a nested body"),
            Step::Each(each) => return self.each(each, depth, ends),
            Step::Refused { error, .. } => self.refuse(error),
            Step::KeyedMap(map) => return self.keyed_map(map, depth, ends),
            Step::Reduction(fold) => return self.reduction(fold, depth, ends),
            Step::Selection(selection) => return self.selection(selection, depth, ends),
            Step::Choice(choice) => return self.choice(choice, depth, ends),
            Step::Block(block) => return self.block(block, depth, ends),
            Step::Evaluate(evaluate) => return self.evaluated(evaluate, at, depth),
            Step::Reserve(local) => return self.reserved(*local, at, depth),
            // CTRL-14: the result of that path, where there is one, never ticks.
            Step::Leave => return format!("{}{}\n", indent(depth), self.abort),
        }
        String::new()
    }

    /// A connection made or named, with what takes it (FN-3, CTRL-14).
    fn wire(&mut self, wire: &Wire, depth: usize, ends: bool) -> String {
        if let Wired::Capture { capture, .. } = &wire.what {
            return self.capture(wire, capture, depth);
        }
        let made = match &wire.gives {
            Some(Output::Value { name, ty }) if composite_input(ty) => {
                let value = self.composite_temp(wire, ty);
                self.borrowed_temps.insert(name.0);
                value
            }
            Some(Output::Var(local)) if self.boxed.contains(local) => {
                let ty = self.types[*local].clone();
                self.stored_wire(wire, &ty)
            }
            _ => self.wired(wire),
        };
        let mut text = self.noted(depth);
        text.push_str(&self.placed(
            wire.gives.as_ref(),
            wire.declares.is_some(),
            &made,
            depth,
            ends,
        ));
        // ERR-17. A tail call already returns directly to its caller. A value that is worked
        // out in the closure of a stored connection leaves only that.
        let within = made.contains("::stored(") && made.contains("wiring.fail(");
        if (matches!(wire.what, Wired::Call { .. }) || within)
            && !matches!(wire.gives, Some(Output::Returned(_)))
        {
            text.push_str(&self.checked(depth));
        }
        text
    }

    /// FN-3, EXPR-7, RUN-4. A list or tuple projection is a place. Borrow
    /// it directly, even through a chain of projections. Other producers
    /// need their own storage until the consuming call returns.
    fn composite_temp(&mut self, wire: &Wire, ty: &Type) -> String {
        if let Wired::Child { parent, .. } = &wire.what
            && composite_input(parent)
        {
            return format!("&{}", self.wired(wire));
        }
        // Borrowing the dereferenced box in a let extends its lifetime.
        format!("&*{}", self.stored_wire(wire, ty))
    }

    /// Build an owned list or tuple outside the graph's frame (RUN-4).
    fn stored_wire(&mut self, wire: &Wire, ty: &Type) -> String {
        // ERR-17. A failed call leaves the builder closure with a silent
        // result. The usual check after the call then leaves the graph.
        let left = format!("return {};", self.silent(ty, wire.at));
        let abort = std::mem::replace(&mut self.abort, left);
        let made = self.wired(wire);
        self.abort = abort;
        format!("::hgl_engine::composite::stored(|| {made})")
    }

    /// FN-3, RUN-4. Only the final value leaves the scope. Keep statements
    /// outside the closure so early returns still leave the enclosing graph.
    fn scope_tail(&mut self, from: &Operand, at: Location, output: Option<&Output>) -> String {
        let value = self.operand(from, at);
        if composite_result(output).is_some() {
            format!("::hgl_engine::composite::stored(|| {value})")
        } else {
            value
        }
    }

    /// CTRL-1, CTRL-10. Borrow the box returned by the chosen arm or block
    /// in the outer let binding, where it lives through the consuming call.
    fn scope_result(
        &self,
        output: Option<&Output>,
        mut made: String,
        depth: usize,
        ends: bool,
    ) -> String {
        if composite_result(output).is_some() {
            made.insert_str(0, "&*");
        }
        self.placed(output, false, &made, depth, ends)
    }

    /// ERR-17: leaves the graph where what was wired just now failed.
    fn checked(&self, depth: usize) -> String {
        let indent = indent(depth);
        format!(
            "{indent}if wiring.failure().is_some() {{\n{indent}    {}\n{indent}}}\n",
            self.abort
        )
    }

    /// The statement by which the connection `made` goes where `gives` says.
    /// `declares` is true where that is a local's declaration (CTRL-14).
    fn placed(
        &self,
        gives: Option<&Output>,
        declares: bool,
        made: &str,
        depth: usize,
        ends: bool,
    ) -> String {
        let indent = indent(depth);
        let given;
        let made = match gives {
            Some(Output::Returned(_)) => {
                given = self.leaves(made);
                &given
            }
            _ => made,
        };
        match gives {
            Some(Output::Var(local)) => {
                let name = &self.locals[*local];
                let binds = match (declares, self.vars[*local]) {
                    (false, _) => "",
                    (true, false) => "let ",
                    (true, true) => "let mut ",
                };
                format!("{indent}{binds}{name} = {made};\n")
            }
            Some(Output::Returned(_)) if ends => format!("{indent}{made}\n"),
            Some(Output::Returned(_)) => format!("{indent}return {made};\n"),
            // The call of a target with no result has no type (TST-8).
            Some(Output::Value { ty, .. }) if ty.is_untold() => {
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
            Wired::Captured { capture, error, .. } => {
                return self.captured_field(wire, capture, *error);
            }
            Wired::Read {
                of,
                reads,
                other: None,
                ..
            } if captures::reads_failure(reads) => return self.read_failure(of, reads, wire.at),
            Wired::Read {
                of, reads, other, ..
            } => match self.read_value(of, reads, other.as_ref(), wire.at) {
                Ok(made) => return made,
                Err(what) => what,
            },
            Wired::Capture { .. } => {
                self.decline_for(wire.at, &reasons::CAPTURE_PLACE, None);
                return String::new();
            }
            structural => match self.structural(structural, wire.at) {
                Ok(made) => return made,
                Err(what) => what,
            },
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
            return self.anonymous_call(call, at);
        };
        // RED-9: core's own fold over a list of a fixed size is written here.
        if let Some(fold) = &call.fold
            && let Some(made) = self.fixed_fold(fold, call, at)
        {
            return made;
        }
        // MAP-7: nor is core's own map over lists of a fixed size called.
        if let Some(map) = &call.positions
            && let Some(made) = self.fixed_map(map, call, at)
        {
            return made;
        }
        let declared = &program.modules[module].declarations[declaration];
        // SET-1: a node of the engine.
        if matches!(
            declared.kind,
            DeclarationKind::NativeCandidate(Role::Temporal, _)
        ) && let Some(id) = self.lowered.operations.get(module, declaration)
            && natives::is_keys(id)
        {
            return self.key_set(call, at);
        }
        // The piece of any other declaration says what is not written.
        if !names::is_called(program, (module, declaration)) {
            self.piece
                .uses((module, declaration, None), at, self.names.core);
            return String::new();
        }
        if !self.may_call(module, at) {
            return String::new();
        }
        // GEN-2: the call and emitted body share the same lowered instance.
        let instance = call.instance.map(|position| {
            self.lowered
                .instances
                .at(position)
                .expect("a lowered call names a lowered instance")
        });
        self.piece.uses(
            (
                module,
                declaration,
                instance.map(|instance| instance.suffix.clone()),
            ),
            at,
            self.names.core,
        );
        let path = self
            .names
            .path(self.module, (module, declaration), instance);
        let unit = &program.modules[module];
        let graph = if unit.phases[declaration] == Some(Phase::Graph) {
            let Detail::Callable(signature) = &unit.details[declaration] else {
                unreachable!("a graph has a callable signature");
            };
            Some(instance.map_or(signature, |instance| &instance.signature))
        } else {
            None
        };
        let suffix = instance.map(|instance| instance.suffix.as_str());
        let written = self.lowered.nodes.declared((module, declaration), suffix);
        let placed = written.first().is_some_and(crate::nodes::takes_its_call);
        self.invoked(&path, call, at, graph, placed)
    }

    /// GEN-16: see [`Piece::calls`]. `false` where the call is declined here.
    fn may_call(&mut self, module: usize, at: Location) -> bool {
        let noted = self
            .piece
            .calls(self.lowered, self.names.core, self.module, (module, at));
        noted
            .map_err(|reason| self.decline_for(at, reason, None))
            .is_ok()
    }

    /// SET-1, MAP-10: the connection of the keys that the one dictionary of `call` has.
    fn key_set(&mut self, call: &Call, at: Location) -> String {
        let [input] = call.inputs.as_slice() else {
            self.decline_for(at, &reasons::KEYS_CALL, None);
            return String::new();
        };
        if !input.reads.is_empty() || !call.publishes.is_empty() {
            self.decline_for(at, &reasons::KEYS_READ, None);
            return String::new();
        }
        match &input.from {
            Ok(from) => format!("wiring.keys({})", self.operand(from, at)),
            Err(unwritten) => {
                self.refuse(unwritten);
                String::new()
            }
        }
    }

    /// The call of the Rust function `path` with the arguments of `call`, and its place
    /// where the function is `placed` (FN-20, ERR-17.3).
    fn invoked(
        &mut self,
        path: &str,
        call: &Call,
        at: Location,
        graph: Option<&Signature>,
        placed: bool,
    ) -> String {
        let reads = call.inputs.iter().any(|input| !input.reads.is_empty());
        if reads || !call.publishes.is_empty() {
            self.decline_for(at, &reasons::CALL_READ, None);
        }
        let mut before = String::new();
        let mut arguments = vec![String::new(); call.inputs.len()];
        for (slot, input) in call.evaluation_order() {
            let wanted = input.constant.as_ref().map(|(ty, _)| ty);
            let optional = matches!(wanted, Some(Type::Nullable(_)));
            let borrow = graph.is_some_and(|signature| borrows(signature, slot));
            // A forwarded parameter or composite temporary is already a reference.
            if borrow
                && let Ok(from) = &input.from
                && let Some(name) = self.borrowed_name(from)
            {
                arguments[slot] = name;
                continue;
            }
            arguments[slot] = match &input.from {
                // EXPR-2. It was taken before the producers of an argument after it.
                Ok(from) if let Some(name) = self.taken_ahead(from) => name,
                // UNIT-8, TYPE-14. The null of a setting, given or left out.
                Ok(from)
                    if optional
                        && (matches!(from, Operand::Null { .. })
                            || from.simple() == Some(Simple::Null)) =>
                {
                    "::std::option::Option::None".to_owned()
                }
                // TYPE-14. The value of a default is fitted to such a type.
                Ok(from @ Operand::Default { .. })
                    if let Some(ty) = wanted.filter(|ty| scalar_type(ty).is_none())
                        && let Some(value) = self.ordinary(from, ty) =>
                {
                    let _ = write!(before, "let default_arg_{slot} = {value}; ");
                    format!("default_arg_{slot}")
                }
                Ok(from @ Operand::Default { .. }) if from.simple().is_none() => {
                    let value = self.operand(from, at);
                    let _ = write!(before, "let default_arg_{slot} = {value}; ");
                    format!("default_arg_{slot}")
                }
                // EXPR-2. What is worked out keeps its turn, whatever its parameter is.
                Ok(from)
                    if let Some(name) =
                        self.in_turn((slot, from), wanted, &call.inputs, &mut before) =>
                {
                    name
                }
                Ok(from) => self.operand(from, at),
                Err(unwritten) => {
                    self.refuse(unwritten);
                    continue;
                }
            };
            if borrow {
                arguments[slot].insert(0, '&');
            }
            // EXPR-5, NUM-1. A value held around a `capture` or a `map` has its own type.
            if matches!(input.from, Ok(Operand::Input { .. }))
                && let Some((given, _, _)) = input.configuration_source()
                && let Some((wanted, _)) = &input.constant
                && scalar_type(given) == Some("i64")
                && scalar_type(wanted) == Some("f64")
            {
                arguments[slot] = format!("({} as f64)", arguments[slot]);
            }
            // TYPE-14. So has a `T` that is held for a `T?`.
            if let (Ok(Operand::Input { .. }), Some(Type::Nullable(payload))) =
                (&input.from, wanted)
                && let Some((given, false, _)) = input.configuration_source()
                && !matches!(given, Type::Nullable(_))
            {
                let wide = scalar_type(given) == Some("i64") && scalar_type(payload) == Some("f64");
                let cast = if wide { " as f64" } else { "" };
                arguments[slot] = format!("Some({}{cast})", arguments[slot]);
            }
        }
        arguments.insert(0, "wiring".to_string());
        if placed {
            self.piece.engine.insert("Place");
            arguments.push(place(self.lowered, self.module, at));
        }
        // FN-3, RUN-4. Enter after the defaults. The block drops the guard
        // as soon as the graph returns, even inside a loop or a branch.
        if graph.is_some() {
            self.piece.engine.insert("Place");
            let site = place(self.lowered, self.module, at);
            let _ = write!(
                before,
                "let Some(_graph) = wiring.enter_graph({site}) else {{ {} }}; ",
                self.abort
            );
        }
        let invoke = format!("{path}({})", arguments.join(", "));
        if before.is_empty() {
            invoke
        } else {
            format!("{{ {before}{invoke} }}")
        }
    }

    /// FN-6. Native candidates and HGL functions share the same admission rules.
    fn lifted(&mut self, lifted: &Lifted, at: Location) -> String {
        let call = &lifted.call;
        let Some((module, declaration)) = call.callee.declaration() else {
            self.decline_for(at, &reasons::LIFTED_ANONYMOUS, None);
            return String::new();
        };
        let program = self.lowered.program;
        let declared = &program.modules[module].declarations[declaration];
        let name = &declared.name;
        if let Some(made) = self.format_call(lifted, name) {
            return made;
        }
        if let Detail::Callable(signature) = &program.modules[module].details[declaration] {
            let selected = self.lowered.operations.get(module, declaration);
            if selected.is_some_and(natives::is_write) {
                return self.write_call(lifted);
            }
            if let Some(id) = selected
                && let Some(made) = self.enum_conversion(lifted, id)
            {
                return made;
            }
            if selected.is_some_and(natives::is_length)
                && let Some(made) = self.window_length(lifted)
            {
                return made;
            }
            if let Some(id) = selected
                && let Some(made) = self.collection_question(lifted, id, name)
            {
                return made;
            }
            if selected.is_some_and(|id| {
                id.get().form == OperationForm::Candidate
                    || matches!(id.get().name, "cmp_outcome_number" | "time_after_midnight")
            }) || natives::native_boolean_equality(
                self.lowered,
                self.names.core == Some(module),
                declared,
                call.callee.generics(),
                call.instance,
            ) {
                return self.native(name, signature, selected, lifted, at);
            }
        }
        self.value_call(lifted, (module, declaration), name)
    }

    /// A lifted call of core's native candidate `name`, which `signature`
    /// declares: a node whose inputs are the connections, and whose `const` is the
    /// other operand, where it has one (FN-6). The body that lowering gives with it
    /// is of the typed tree, and is not read.
    fn native(
        &mut self,
        name: &str,
        signature: &Signature,
        operation: Option<OperationId>,
        lifted: &Lifted,
        at: Location,
    ) -> String {
        let call = &lifted.call;
        let order = call.evaluation_order();
        let (row, native) = match operation {
            None => (natives::boolean_equality_row(), &natives::BOOL_EQUAL),
            Some(id) => match natives::resolve(id, signature, call.callee.generics()) {
                Ok(body) => body,
                Err(option) => {
                    let suffix =
                        option.map_or_else(String::new, |option| format!(" with {option}"));
                    let called = format!("`{name}`{suffix}");
                    self.decline_for(at, &reasons::LIFTED_CALL, Some(&called));
                    return String::new();
                }
            },
        };
        if matches!(name, "all_" | "any_") {
            return self.boolean_pack(lifted, native, row);
        }
        // NUM-11. The exact fast path can drop two literal zeros. Otherwise
        // preserve both settings and let the operation validate their values.
        if name == "eq_"
            && order.iter().any(|(slot, input)| {
                signature
                    .parameters
                    .get(*slot)
                    .is_some_and(|p| p.configuration && natives::is_tolerance(&p.name))
                    && !input
                        .from
                        .as_ref()
                        .is_ok_and(|v| natives::zero_tolerance(v.fitted_literal()))
            })
        {
            return self.numeric_equality(lifted, signature, native, row);
        }
        let result = self.scalar(signature.result.as_ref().unwrap(), at);
        let reads = call.inputs.iter().any(|input| !input.reads.is_empty());
        if reads || !call.publishes.is_empty() {
            self.decline_for(at, &reasons::LIFTED_READ, Some(name));
        }
        // EXPR-2, ERR-9: the first refusal follows the written arguments.
        // Keep the connections in parameter order for the native body.
        let mut node = Node::default();
        let mut before = String::new();
        let mut connections = Vec::with_capacity(call.inputs.len());
        for (slot, input) in order {
            let Some(parameter) = signature.parameters.get(slot) else {
                self.decline_for(at, &reasons::LIFTED_CALL, Some(&format!("`{name}`")));
                return String::new();
            };
            let from = match &input.from {
                Ok(from) => from,
                Err(unwritten) => {
                    self.refuse(unwritten);
                    continue;
                }
            };
            if name == "eq_" && parameter.configuration && natives::is_tolerance(&parameter.name) {
                continue;
            }
            let of = match (name, call.callee.generics()) {
                ("compare_" | "eq_", [hgl_analyser::Argument::Type(ty)]) => ty,
                _ => &parameter.ty,
            };
            // EXPR-2. The method that wires the call borrows the wiring, and so does this.
            let turn = self.in_turn((slot, from), Some(of), &call.inputs, &mut before);
            let from = turn.unwrap_or_else(|| self.operand(from, at));
            let ty = self.scalar(of, at);
            // The entries of `admits` are in the order of the arguments written.
            let admits = input.written.and_then(|written| lifted.admits.get(written));
            let input = || format!("`{}` of the lifted call of `{name}`", parameter.name);
            match admits {
                Some(Some(admits)) => {
                    // FN-11: these nodes take required scalar inputs directly.
                    if admits.fallback.is_some() {
                        self.decline_for(at, &reasons::INPUT_FALLBACK, Some(&input()));
                    } else if admits.holds_back {
                        self.decline_for(at, &reasons::INPUT_HOLDS_BACK, Some(&input()));
                    } else if scalar_type(&admits.input) != Some(ty) {
                        let input = format!("{} with connection type `{}`", input(), admits.input);
                        self.decline_for(at, &reasons::INPUT_TYPE, Some(&input));
                    }
                    connections.push((
                        slot,
                        natives::Given {
                            name: native.operand(slot, &parameter.name),
                            ty,
                            from,
                        },
                    ));
                }
                // One operand at least is a connection, and no entry has a third.
                Some(None) if node.constant.is_none() => {
                    node.constant = Some(natives::Given {
                        name: native.operand(slot, &parameter.name),
                        ty,
                        from,
                    });
                }
                Some(None) => {
                    self.decline_for(at, &reasons::SECOND_CONSTANT, Some(&input()));
                }
                None => {
                    self.decline_for(at, &reasons::IMPLICIT_ARGUMENT, Some(&input()));
                }
            }
        }
        connections.sort_by_key(|(slot, _)| *slot);
        node.inputs = connections.into_iter().map(|(_, given)| given).collect();
        let ty = format!("{}{}", names::type_name(name), self.node_count);
        self.node_count += 1;
        self.piece.engine.extend(natives::ENGINE);
        self.piece.rules |= native.uses_rules();
        self.piece.fails |= native.fails;
        // ERR-17.3, ERR-17.5: the native node fails at the lifted operation.
        let place = place(self.lowered, self.module, lifted.at);
        self.nodes.push_str(&node.text(native, result, &ty, &place));
        let wired = node.wired(&ty, row);
        if before.is_empty() {
            wired
        } else {
            format!("{{ {before}{wired} }}")
        }
    }

    /// UNIT-7, FN-11. Lower the default in its own scope. A missing input
    /// takes the same numeric conversion as an ordinary argument (EXPR-5).
    fn fallback(&mut self, operand: &Operand, at: Location, expected: Option<&str>) -> String {
        if let Some((locals, value)) = operand.lowered_default(self.lowered) {
            if let Some(read) = operand.default_read().filter(|read| read.unsettled(false)) {
                self.decline_for(read.at, &reasons::RAISING_DEFAULT, None);
                return String::new();
            }
            let piece = crate::nodes::expression(
                self.lowered,
                self.names,
                self.module,
                (&locals, &value),
                Cycle::None,
            );
            let expression = self.piece.expression(piece);
            if expected == Some("f64") && scalar_type(&value.ty) == Some("i64") {
                format!("({expression} as f64)")
            } else {
                expression
            }
        } else {
            self.operand(operand, at)
        }
    }

    /// The name of a local that the step at hand reads.
    fn read(&mut self, local: usize) -> &str {
        if self.held.contains(&local) {
            self.reads.insert(local);
        }
        &self.locals[local]
    }

    /// A borrowed input or temporary can be passed on or indexed directly.
    fn borrowed_name(&mut self, operand: &Operand) -> Option<String> {
        match operand {
            Operand::Local { local, .. } if let Some(name) = self.kept_name(operand) => {
                self.boxed.contains(local).then_some(name)
            }
            Operand::Local { local, .. } if self.borrowed.contains(local) => {
                Some(self.read(*local).to_owned())
            }
            Operand::Local { local, .. } if self.boxed.contains(local) => {
                Some(format!("{}.as_ref()", self.read(*local)))
            }
            Operand::Temp { name, .. } if self.borrowed_temps.contains(&name.0) => {
                Some(names::temporary(name.0))
            }
            _ => None,
        }
    }

    /// A connection by its name, or an ordinary value. `at` is the step's.
    fn operand(&mut self, operand: &Operand, at: Location) -> String {
        // Bindings, node inputs and results take the wires by value.
        if let Some(name) = self.borrowed_name(operand) {
            return format!("*{name}");
        }
        match operand {
            // ERR-7. Only its two connections are read, and each where it is named.
            Operand::Local { local, .. } if self.captured.contains(local) => {
                self.decline_for(at, &reasons::CAPTURE_READ, None);
                String::new()
            }
            // A struct's connection can be read again after this use.
            Operand::Local { local, .. } => {
                let clone = if self.structs[*local] { ".clone()" } else { "" };
                let name = self.kept_name(operand);
                let name = name.unwrap_or_else(|| self.read(*local).to_owned());
                format!("{name}{clone}")
            }
            Operand::Temp { name, .. } => names::temporary(name.0),
            Operand::Value { value, .. }
                if let Some(index) =
                    hgl_lower::simple::comparison_member(self.lowered.program, &value.value) =>
            {
                comparison_member(index)
            }
            // TYPE-7. A member that is written or is a default, for a setting.
            Operand::Value { value, .. }
                if let Some(member) = self.member_literal(&value.value) =>
            {
                member
            }
            Operand::Default { value, .. }
                if let Some(member) = self.member_literal(&value.value) =>
            {
                member
            }
            Operand::Value { value, .. } => hgl_lower::simple::scalar_literal(&value.value)
                .and_then(scalar_literal)
                .unwrap_or_else(|| {
                    // EXPR-5. An integer literal is written as the `f64` that it is given as.
                    let simple = operand.simple().or_else(|| operand.fitted_literal());
                    self.value(simple, value.value.at)
                }),
            Operand::Default { value, .. } => {
                if let Some(literal) = operand.simple() {
                    return self.value(Some(literal), value.value.at);
                }
                if let Some(literal) =
                    hgl_lower::simple::scalar_literal(&value.value).and_then(scalar_literal)
                {
                    return literal;
                }
                // UNIT-7, ERR-17. Stop this graph at the first failing default.
                let expression = self.fallback(operand, at, None);
                format!(
                    "match (|| -> ::std::result::Result<_, ::hgl_engine::Fault> {{ Ok({expression}) }})() {{ Ok(value) => value, Err(fault) => {{ wiring.fail(fault); {} }} }}",
                    self.abort
                )
            }
            Operand::Input { index, .. } if *index < self.inputs.len() => {
                self.inputs[*index].clone()
            }
            Operand::Null { .. } => {
                // UNIT-8: lowering supplies null for an omitted nullable argument.
                self.decline_for(at, &reasons::NULL_ARGUMENT, None);
                String::new()
            }
            Operand::Input { .. } => {
                self.decline_for(at, &reasons::RUN_INPUT, None);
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
            Some(Simple::Local(local)) if self.owned[local] => {
                format!("{}.clone()", self.locals[local])
            }
            Some(Simple::Local(local)) => self.locals[local].clone(),
            Some(Simple::Null) => {
                self.decline_for(at, &reasons::NULL_VALUE, None);
                String::new()
            }
            None => {
                self.decline_for(at, &reasons::ORDINARY_VALUE, None);
                String::new()
            }
        }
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

pub(crate) fn indent(depth: usize) -> String {
    "    ".repeat(depth)
}

/// TYPE-2, TYPE-17, LEX-8, LEX-11. Constructors for checked literal parts.
pub(crate) fn scalar_literal(value: &hgl_analyser::hir::Value) -> Option<String> {
    use hgl_analyser::hir::{Tenor, Value};
    let temporal = "::hgl_value_rules::temporal";
    Some(match value {
        Value::Str(text) => format!("{STR}::from({text:?})"),
        Value::Duration(us) => format!("{temporal}::Duration::from_micros({us})"),
        Value::Tenor(tenor) => {
            let form = match tenor {
                Tenor::Moves { months, days } => {
                    format!("Moves {{ months: {months}, days: {days} }}")
                }
                Tenor::BusinessDays(count) => format!("BusinessDays({count})"),
            };
            format!("::hgl_value_rules::tenors::Tenor::{form}")
        }
        Value::Temporal(parts) if parts.zone.is_none() => {
            match (parts.date, parts.time, parts.offset) {
                (Some(d), None, _) => format!(
                    "{temporal}::Date::new({}, {}, {}).unwrap()",
                    d.year, d.month, d.day
                ),
                (None, Some(t), _) => {
                    let micros = ((i64::from(t.hour) * 60 + i64::from(t.minute)) * 60
                        + i64::from(t.second))
                        * 1_000_000
                        + i64::from(t.microsecond);
                    format!("{temporal}::Time::from_micros({micros}).unwrap()")
                }
                (Some(_), Some(_), offset) => {
                    let mut instant = parts.clone();
                    instant.offset = Some(offset.unwrap_or_default());
                    let ty = if offset.is_some() {
                        "DateTime"
                    } else {
                        "CivilDateTime"
                    };
                    format!(
                        "{temporal}::{ty}::from_micros({}).unwrap()",
                        instant.epoch_micros()?
                    )
                }
                _ => return None,
            }
        }
        _ => return None,
    })
}
