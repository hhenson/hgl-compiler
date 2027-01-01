//! A printed form of what lowering gives: deterministic text for goldens
//! and for `diff -u` (#1949, #1942 stage 1).
//!
//! ```text
//! (analyser) --> Program --[lower]--> Lowered --[print]--> text
//!                 a place --[wire, selection]--> Run, Step --[print]--> text
//! ```
//!
//! It reads only lowering's values and the analysed program they came
//! from, and is no stage of the pipeline: the hidden `hgl dump-lowered`
//! command and `hgl_lower`'s golden tests call it. A second target is
//! tested against the same text.
//!
//! The form, line by line:
//!
//! * [`lowered`] heads each part with `===` and each owner with `---`,
//!   written as `hgl_analyser::dump_owner` writes it: every instance by
//!   module, declaration and suffix, with its key, suffix and signature
//!   (GEN-2, FN-17); then every reader variant by declaration and
//!   instance (ERR-12, ERR-15); then the plan of every eval's run by
//!   module and test, and of every application's run statement by
//!   module (`=== runs`, CEVAL-1, UNIT-14, #1950); then, of a program
//!   that declares a service, its instances by number, what each body
//!   calls of them, and what serves them in each run (`=== services`,
//!   SVC-3, SVC-11, #1997); then, of a program that asks a mesh, its meshes by
//!   number, the asks of each body, and what each run lays out of them
//!   (`=== meshes`, GEN-40, MESH-8, #3901).
//! * [`graphs`] writes the body of each graph under `=== graphs`: its
//!   parameters, what it gives, and each of its statements (#1657). An
//!   anonymous function's graph follows the call that is made of it.
//! * [`nodes`] follows the graphs with written nodes and their variants.
//! * [`functions`] follows the nodes with the value functions (#3782).
//! * A run's plan is a `run` line (its place, `sequenced`, its mode),
//!   then its bounds, each input it gives as `in#i`, its call as a run,
//!   and what it records.
//! * A step is one line, its output first: `%3: i64` for a temp,
//!   `x#2` for a local, `return: i64`, or `_` for none. A child graph,
//!   a branch or a pass follows it, indented by two spaces.
//! * An operand is `%n` (a temp), `name#n` (a local), `in#n` (a held
//!   input), `null`, or `[k]` for a value of the typed tree. A refusal
//!   is `unwritten(NAME @loc)`.
//! * A value of the typed tree (an expression, a statement, a callee, a
//!   default, a lifted body) is `[k]` on the step's line. Its text
//!   follows the line, labelled `[k]`, as `hgl_analyser::dump_payload`
//!   lays it out.
//! * A type is its canonical text (`hgl_analyser::canonical`); a
//!   location is `@file:start..end`. A supplied file is written `sK`,
//!   where K is its zero-based position in the bundle.
//!
//! Nothing printed is an address or the order of a hash table.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Debug, Write};

use hgl_analyser::Program;
use hgl_analyser::Type;
use hgl_analyser::hir::{Body, Callee, Local};
use hgl_diagnostics::Location;

use crate::Lowered;
use crate::body::Lowering;
use crate::choice::{Arm, Block, Choice};
use crate::each::{Each, Over};
use crate::instances::Instances;
use crate::runs::{CoreCall, Given, Mode, RunPlan, Trace};
use crate::selection::{Branch, Captures, Graph, Key, Output, Selection, Step};
use crate::services::{BodyId, Id};
use crate::statement::{Inside, Ordinary, Statement};
use crate::wire::{
    self, Admits, Ask, Binding, Call, Capture, CaptureSource, Dispatched, Follow, Input, KeyedMap,
    MapSource, Operand, Parent, Parts, Position, ProgramId, Read, Reduction, Run, Selector,
    Unwritten, Wire, Wired,
};

mod meshes;
mod nodes;
mod services;
mod tests;

pub use nodes::{functions, nodes};
#[cfg(test)]
pub(crate) use nodes::{node_actions, node_headers, typed_forms, typed_forms_of};

/// The spaces each level of a child graph adds.
const INDENT: usize = 2;

/// The instances and reader variants of `lowered`, as text (GEN-2,
/// ERR-12, ERR-15).
///
/// Instances are written by module, declaration and suffix, each with
/// its key, suffix and signature; then the reader variants of each
/// declaration, and of each of its instances, in the same order.
pub fn lowered(lowered: &Lowered) -> String {
    let program = lowered.program;
    let instances = &lowered.instances;
    let mut out = String::new();
    let mut found = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for declaration in 0..unit.declarations.len() {
            let mut declared: Vec<_> = instances.declared(module, declaration).iter().collect();
            declared.sort_by(|left, right| left.suffix.cmp(&right.suffix));
            found.extend(declared.into_iter().map(|item| (module, declaration, item)));
        }
    }
    let _ = writeln!(out, "=== instances {}", found.len());
    for (number, (module, declaration, instance)) in found.iter().enumerate() {
        let written = &program.modules[*module].declarations[*declaration];
        out.push_str(&hgl_analyser::dump_owner(
            program,
            *module,
            &format!("instance {number}"),
            &written.name,
            written.at,
        ));
        out.push_str(&hgl_analyser::dump_payload("suffix", &instance.suffix));
        out.push_str(&hgl_analyser::dump_payload("key", instance.key()));
        out.push_str(&hgl_analyser::dump_payload(
            "signature",
            &instance.signature,
        ));
        out.push_str(&hgl_analyser::dump_payload(
            "materialized/pack_use",
            &(instance.materialized, instance.pack_use),
        ));
    }
    let _ = writeln!(out, "=== readers");
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, written) in unit.declarations.iter().enumerate() {
            let mut owners = vec![None];
            let mut suffixes: Vec<_> = instances
                .declared(module, declaration)
                .iter()
                .map(|item| item.suffix.as_str())
                .collect();
            suffixes.sort_unstable();
            owners.extend(suffixes.into_iter().map(Some));
            for owner in owners {
                let variants: Vec<_> = lowered
                    .readers
                    .declared(module, declaration, owner)
                    .collect();
                if variants.is_empty() {
                    continue;
                }
                let label = owner.map_or_else(
                    || "readers".to_string(),
                    |suffix| format!("readers of `{suffix}`"),
                );
                out.push_str(&hgl_analyser::dump_owner(
                    program,
                    module,
                    &label,
                    &written.name,
                    written.at,
                ));
                for (number, reads) in variants.iter().enumerate() {
                    out.push_str(&hgl_analyser::dump_payload(
                        &format!("variant {number}"),
                        reads,
                    ));
                }
            }
        }
    }
    let _ = writeln!(out, "=== runs {}", lowered.runs.len());
    for ((module, test), plans) in lowered.runs.tests() {
        let unit = &program.modules[module];
        let written = &unit.tests[test];
        out.push_str(&hgl_analyser::dump_owner(
            program,
            module,
            &format!("test {test}"),
            &written.name,
            written.at,
        ));
        let locals = unit
            .test_bodies
            .get(test)
            .and_then(Option::as_ref)
            .map_or(&[][..], |body| body.locals.as_slice());
        let printer = Printer::new(program)
            .with_instances(instances)
            .with_locals(locals);
        printer.test_statements(&mut out, &lowered.runs, module, test);
        for (_, plan) in plans {
            out.push_str(&printer.plan(plan));
        }
    }
    // UNIT-14: each application's run statement, read with its own
    // locals.
    for (module, plan) in lowered.runs.applications() {
        let unit = &program.modules[module];
        let Some(run) = &unit.run_body else { continue };
        // Headed as the typed dump heads the statement.
        out.push_str(&hgl_analyser::dump_owner(
            program, module, "run", "", run.at,
        ));
        let printer = Printer::new(program)
            .with_instances(instances)
            .with_locals(&run.locals);
        out.push_str(&printer.plan(plan));
    }
    services::services(&mut out, lowered);
    meshes::meshes(&mut out, lowered);
    for view in &lowered.other_applications {
        out.push_str(&self::lowered(view));
    }
    out
}

/// The body of each graph of `lowered`, whole, as text: by module,
/// declaration and suffix, or those of the module at `only` (#1657).
pub fn graphs(lowered: &Lowered, only: Option<usize>) -> String {
    by_view(lowered, only, graph_dump)
}

/// UNIT-14: translate the caller's module index through its path before
/// looking up any graph, node or function in an application's own tables.
fn by_view(
    lowered: &Lowered,
    only: Option<usize>,
    dump: impl Fn(&Lowered, Option<usize>) -> String,
) -> String {
    if lowered.other_applications.is_empty() {
        return dump(lowered, only);
    }
    let path = only.map(|index| &lowered.inventory.modules[index].path);
    let mut out = String::new();
    for view in std::iter::once(lowered).chain(&lowered.other_applications) {
        let selected = match path {
            Some(path) => {
                let Some(module) = view.program.module_index(path) else {
                    continue;
                };
                Some(module)
            }
            None => None,
        };
        out.push_str(&dump(view, selected));
    }
    out
}

fn graph_dump(lowered: &Lowered, only: Option<usize>) -> String {
    let program = lowered.program;
    let mut found = Vec::new();
    for (id, body) in lowered.graphs.bodies() {
        let suffix = match id {
            BodyId::Instance(position) => lowered.instances.at(position),
            BodyId::Declared(_) => None,
        };
        let suffix = suffix.map(|instance| instance.suffix.as_str());
        let Some((declared, _, typed)) = lowered.graphs.typed(program, &lowered.instances, id)
        else {
            continue;
        };
        if only.is_none_or(|module| module == declared.0) {
            found.push((declared, suffix, typed, body));
        }
    }
    found.sort_by_key(|&(declared, suffix, ..)| (declared, suffix));
    let mut out = String::new();
    let _ = writeln!(out, "=== graphs {}", found.len());
    for ((module, declaration), suffix, typed, body) in found {
        let written = &program.modules[module].declarations[declaration];
        let label = suffix.map_or_else(
            || "graph".to_string(),
            |suffix| format!("graph of `{suffix}`"),
        );
        out.push_str(&hgl_analyser::dump_owner(
            program,
            module,
            &label,
            &written.name,
            written.at,
        ));
        Printer::new(program)
            .with_instances(&lowered.instances)
            .whole(&mut out, INDENT, body, typed);
    }
    out
}

/// The statements and values of value code that were printed as `typed`: lowering
/// has not moved them (#3782). Each is counted by the plan beside it, and a value with
/// two plans by both names. What a plan holds is counted too, though it is not printed.
#[derive(Default)]
struct Typed {
    statements: RefCell<Forms>,
    values: RefCell<Forms>,
}

/// How many there are with each plan, by the name of that. [`UNPLANNED`] has none.
type Forms = BTreeMap<String, usize>;

/// The name for what only the typed tree says.
const UNPLANNED: &str = "none";

impl Typed {
    /// The end of a heading: all of them, and then those of two readings, the typed
    /// tree and a plan (#5559).
    fn heading(&self) -> String {
        let all = |forms: &RefCell<Forms>| forms.borrow().values().sum::<usize>();
        let planned = |forms: &RefCell<Forms>| {
            all(forms) - forms.borrow().get(UNPLANNED).copied().unwrap_or(0)
        };
        format!(
            "typed statements {} values {} planned statements {} values {}",
            all(&self.statements),
            all(&self.values),
            planned(&self.statements),
            planned(&self.values)
        )
    }
}

/// Prints lowering's per-place values: runs, steps, graphs and their
/// parts. It names a local by the body's locals and an instance by its
/// suffix where it is given them.
pub struct Printer<'a> {
    program: &'a Program,
    instances: Option<&'a Instances>,
    locals: &'a [Local],
    /// Where the typed forms it prints of value code are counted.
    typed: Option<&'a Typed>,
}

impl<'a> Printer<'a> {
    /// A printer for values lowered from `program`.
    pub fn new(program: &'a Program) -> Self {
        Self {
            program,
            instances: None,
            locals: &[],
            typed: None,
        }
    }

    /// Names each call's instance by its suffix (GEN-2).
    #[must_use]
    pub fn with_instances(mut self, instances: &'a Instances) -> Self {
        self.instances = Some(instances);
        self
    }

    /// Counts in `typed` what it prints of value code that is still typed.
    fn counting(mut self, typed: &'a Typed) -> Self {
        self.typed = Some(typed);
        self
    }

    /// Names each local by the body's locals.
    #[must_use]
    pub fn with_locals(mut self, locals: &'a [Local]) -> Self {
        self.locals = locals;
        self
    }

    /// A run: the operand it leaves, then its steps.
    pub fn run(&self, run: &Run) -> String {
        let mut out = String::new();
        let mut line = Line::default();
        let result = self.operand(&mut line, &run.result);
        line.text = format!("run -> {result}");
        self.flush(&mut out, 0, line);
        self.steps(&mut out, INDENT, &run.steps);
        out
    }

    /// A run's plan as [`crate::runs`] gives it (#1950).
    pub fn plan(&self, plan: &Result<RunPlan, Unwritten>) -> String {
        let mut out = String::new();
        let plan = match plan {
            Ok(plan) => plan,
            Err(error) => {
                let _ = writeln!(out, "run {}", unwritten(error));
                return out;
            }
        };
        let mode = match plan.mode {
            Mode::Simulation => "simulation",
            Mode::RealTime => "real_time",
        };
        let sequenced = if plan.sequenced { " sequenced" } else { "" };
        let _ = writeln!(out, "run {}{sequenced} {mode}", at(plan.at));
        let mut line = Line::default();
        let mut text = String::from("bounds");
        if !plan.bounds.configured() {
            text.push_str(" none");
        }
        if plan.bounds.sequenced {
            text.push_str(" sequenced");
        }
        for (field, value) in &plan.bounds.given {
            let value = self.operand(&mut line, value);
            let _ = write!(text, " {}={value}", field.name());
        }
        if let Some(local) = plan.bounds.inherited {
            let _ = write!(text, " inherited {}", self.local(local));
        }
        line.text = text;
        self.flush(&mut out, INDENT, line);
        for (index, given) in plan.given.iter().enumerate() {
            let mut line = Line::default();
            line.text = match given {
                Given::Replayed(replayed) => {
                    let replay = self.core_call(&replayed.replay);
                    let trace = match &replayed.trace {
                        Trace::Cells(cells) => format!("cells {}", line.payload("cells", cells)),
                        Trace::Value(value) => self.operand(&mut line, value),
                    };
                    format!(
                        "in#{index} = replay {} {replay} {trace} {}",
                        self.ty(&replayed.ty),
                        at(replayed.at)
                    )
                }
                Given::Held { value, ty, .. } => {
                    let value = self.operand(&mut line, value);
                    format!("in#{index} = held {} {value}", self.ty(ty))
                }
            };
            self.flush(&mut out, INDENT, line);
        }
        match &plan.call {
            Ok(run) => {
                for text in self.run(run).lines() {
                    let _ = writeln!(out, "{}{text}", pad(INDENT));
                }
            }
            Err(error) => {
                let mut line = Line::default();
                line.text = format!("call {}", self.result(&mut line, &Err(error.clone())));
                self.flush(&mut out, INDENT, line);
            }
        }
        match &plan.record {
            Some(record) => {
                let whole = if record.whole { " whole" } else { "" };
                let _ = writeln!(
                    out,
                    "{}record {} {}{whole}",
                    pad(INDENT),
                    self.ty(&record.ty),
                    self.core_call(&record.record)
                );
            }
            None => {
                let _ = writeln!(out, "{}record none", pad(INDENT));
            }
        }
        out
    }

    /// An instance of core's `replay` or `record`, by its suffix.
    fn core_call(&self, call: &Result<CoreCall, Unwritten>) -> String {
        match call {
            Ok(call) => {
                let name = self.declaration(call.declaration.0, call.declaration.1);
                let suffix = self
                    .instances
                    .and_then(|instances| instances.at(call.instance))
                    .map_or_else(|| format!("#{}", call.instance), |item| item.suffix.clone());
                format!("{name}`{suffix}`")
            }
            Err(error) => unwritten(error),
        }
    }

    /// A graph's body, whole ([`GraphBody`](crate::body::GraphBody)).
    pub fn graph(&self, graph: &Graph) -> String {
        let mut out = String::new();
        self.graph_at(&mut out, 0, "graph", graph, Names::Locals);
        out
    }

    /// One statement of a graph.
    pub fn statement(&self, statement: &Statement) -> String {
        let mut out = String::new();
        self.statement_at(&mut out, 0, statement);
        out
    }

    fn statement_at(&self, out: &mut String, indent: usize, statement: &Statement) {
        let ends = if statement.ends { " ends" } else { "" };
        let _ = writeln!(out, "{}steps{ends}", pad(indent));
        self.steps(out, indent + INDENT, &statement.steps);
    }

    fn statements(&self, out: &mut String, indent: usize, statements: &[Statement]) {
        for statement in statements {
            self.statement_at(out, indent, statement);
        }
    }

    fn steps(&self, out: &mut String, indent: usize, steps: &[Step]) {
        for step in steps {
            self.step(out, indent, step);
        }
    }

    fn step(&self, out: &mut String, indent: usize, step: &Step) {
        match step {
            Step::Wire(wire) => self.wire(out, indent, wire),
            Step::KeyedMap(map) => self.keyed_map(out, indent, map),
            Step::Reduction(reduction) => self.reduction(out, indent, reduction),
            Step::Selection(selection) => self.selection(out, indent, selection),
            Step::Each(each) => self.each(out, indent, each),
            Step::Evaluate(evaluate) => {
                let mut line = Line::default();
                let k = line.payload("statement", &evaluate.statement);
                self.inside(&mut line, &evaluate.inside);
                line.text = format!("evaluate {k}");
                self.flush(out, indent, line);
            }
            Step::Choice(choice) => self.choice(out, indent, choice),
            Step::Block(block) => self.block(out, indent, block),
            Step::Reserve(local) => {
                let _ = writeln!(out, "{}reserve {}", pad(indent), self.local(*local));
            }
            Step::Leave => {
                let _ = writeln!(out, "{}leave", pad(indent));
            }
            Step::Refused { error, first } => {
                let mut line = Line::default();
                let mut text = unwritten(error);
                for value in first {
                    let k = line.payload("value", value);
                    let _ = write!(text, " after {k}");
                }
                line.text = text;
                self.flush(out, indent, line);
            }
        }
    }

    /// `%0: i64 = choice if [0] @0:1..2`, then each arm.
    fn choice(&self, out: &mut String, indent: usize, choice: &Choice) {
        let mut line = Line::default();
        let on = self.ordinary(&mut line, "on", &choice.on);
        let else_if = if choice.else_if { "else " } else { "" };
        let binds: Vec<_> = choice
            .binds
            .iter()
            .map(|local| self.local(*local))
            .collect();
        line.text = format!(
            "{} = choice {else_if}{} {on} binds [{}] {}",
            self.outputs(choice.gives.as_slice()),
            choice.form.keyword(),
            binds.join(", "),
            at(choice.at)
        );
        self.flush(out, indent, line);
        for Arm { key, body, gives } in &choice.arms {
            let mut line = Line::default();
            let key = self.key(&mut line, key);
            let gives = self.taken(&mut line, gives.as_ref());
            line.text = format!("arm {key}{gives}");
            self.flush(out, indent + INDENT, line);
            self.statements(out, indent + 2 * INDENT, body);
        }
    }

    /// `_ = block @0:1..2`, then its statements.
    fn block(&self, out: &mut String, indent: usize, block: &Block) {
        let mut line = Line::default();
        let from = self.taken(&mut line, block.from.as_ref());
        line.text = format!(
            "{} = block{from}{} {}",
            self.outputs(block.gives.as_slice()),
            if block.shared.is_some() {
                " shared"
            } else {
                ""
            },
            at(block.at)
        );
        self.flush(out, indent, line);
        self.statements(out, indent + INDENT, &block.body);
    }

    /// Value code: the typed tree's, and then what of it wires.
    fn ordinary(&self, line: &mut Line, label: &str, value: &Ordinary) -> String {
        let k = line.payload(label, &value.value);
        self.inside(line, &value.inside);
        k
    }

    /// Each `if` or block of value code that wires, `inside @0:1..2`, and its
    /// statements.
    fn inside(&self, line: &mut Line, inside: &[Inside]) {
        for entry in inside {
            let mut text = format!("inside {}\n", at(entry.at));
            self.statements(&mut text, INDENT, &entry.body);
            line.payloads.push(text);
        }
    }

    /// What an arm or a block gives, taken in its last statement.
    fn taken(&self, line: &mut Line, from: Option<&Operand>) -> String {
        from.map_or_else(String::new, |from| {
            format!(" gives {}", self.operand(line, from))
        })
    }

    /// What selects a branch or an arm.
    fn key(&self, line: &mut Line, key: &Key) -> String {
        match key {
            Key::Condition(value) => value.to_string(),
            Key::Label(label, _) => format!("case {}", line.payload("label", label)),
            Key::Default => "default".to_string(),
            Key::Unmatched => "unmatched".to_string(),
        }
    }

    fn wire(&self, out: &mut String, indent: usize, wire: &Wire) {
        let mut line = Line::default();
        let gives = wire
            .gives
            .as_ref()
            .map_or_else(|| "_".to_string(), |output| self.output(output));
        let what = self.wired(&mut line, &wire.what);
        let mut flags = String::new();
        if wire.sequenced {
            flags.push_str(" sequenced");
        }
        match wire.declares {
            Some(wire::Declaration::Local(kind)) => {
                let _ = write!(flags, " declares {kind:?}");
            }
            Some(wire::Declaration::Capture) => flags.push_str(" declares capture"),
            None => {}
        }
        if wire.discarded {
            flags.push_str(" discarded");
        }
        line.text = format!("{gives} = {what}{flags} {}", at(wire.at));
        self.flush(out, indent, line);
        if let Wired::Capture { capture } = &wire.what {
            self.graph_at(out, indent + INDENT, "child", &capture.child, Names::Inputs);
        }
        if let Wired::Call { call } = &wire.what
            && let Callee::Anonymous(function) = &call.callee
            && let Some(graph) = &call.graph
        {
            self.whole(out, indent + INDENT, graph, &function.body);
        }
    }

    /// A graph's body, lowered from `typed`, whose locals are its own.
    fn whole(&self, out: &mut String, indent: usize, body: &Lowering, typed: &Body) {
        match body {
            Ok(body) => Printer {
                locals: &body.body(typed).locals,
                ..*self
            }
            .graph_at(out, indent, "graph", &body.graph, Names::Locals),
            Err(error) => {
                let refused = Unwritten::new(error.at, error.reason);
                let _ = writeln!(out, "{}{}", pad(indent), unwritten(&refused));
            }
        }
    }

    fn wired(&self, line: &mut Line, wired: &Wired) -> String {
        match wired {
            Wired::Lifted { lifted } => {
                let call = self.call(line, &lifted.call);
                let admits: Vec<_> = lifted
                    .admits
                    .iter()
                    .map(|admits| {
                        admits
                            .as_ref()
                            .map_or_else(|| "config".to_string(), |a| self.admits(line, a))
                    })
                    .collect();
                let body = line.payload("body", &lifted.body);
                let result = lifted
                    .result
                    .as_ref()
                    .map_or_else(|| "none".to_string(), |ty| self.ty(ty));
                format!(
                    "lifted {call} admits [{}] body {body} result {result}",
                    admits.join(", ")
                )
            }
            Wired::Child { parent, of, by } => {
                let of = self.result(line, of);
                let by = self.selector(line, by);
                format!("child {of}: {} by {by}", self.ty(parent))
            }
            Wired::Made { ty, parts } => {
                let parts = self.parts(line, parts);
                format!("made {} {parts}", self.ty(ty))
            }
            Wired::Read { of, reads, other } => {
                let of = self.result(line, of);
                let reads = self.reads(reads);
                let other = other
                    .as_ref()
                    .map(|other| format!(" other {}", self.result(line, other)))
                    .unwrap_or_default();
                format!("read {of} {reads}{other}")
            }
            Wired::Capture { capture } => self.capture(line, capture),
            Wired::Captured { capture, error } => {
                let capture = self.operand(line, capture);
                let part = if *error { "error" } else { "value" };
                format!("captured {capture} {part}")
            }
            Wired::Alias { of } => format!("alias {}", self.result(line, of)),
            Wired::Call { call } => format!("call {}", self.call(line, call)),
            Wired::Ask { ask } => self.ask(line, ask),
            Wired::Constant {
                value,
                ty,
                silent_null,
            } => {
                let value = self.operand(line, value);
                let silent = if *silent_null { " silent if null" } else { "" };
                format!("constant {value}: {}{silent}", self.ty(ty))
            }
            Wired::Silent { ty } => format!("silent {}", self.ty(ty)),
            Wired::Struct {
                of, ty, operation, ..
            } => {
                let of = self.result(line, of);
                format!("struct {operation:?} {of} as {}", self.ty(ty))
            }
            Wired::View { of, ty } => {
                let of = self.result(line, of);
                format!("view {of} as {}", self.ty(ty))
            }
            Wired::Unsized { of, from, ty } => {
                let of = self.result(line, of);
                format!("unsized {of}: {} as {}", self.ty(from), self.ty(ty))
            }
        }
    }

    /// The instance at the pass's position `index`, by its suffix (GEN-2).
    fn instance(&self, index: usize) -> String {
        self.instances
            .and_then(|instances| instances.at(index))
            .map_or_else(|| format!("#{index}"), |item| format!("`{}`", item.suffix))
    }

    fn call(&self, line: &mut Line, call: &Call) -> String {
        let callee = self.callee(line, &call.callee);
        let mut text = callee;
        if let Some(index) = call.instance {
            let _ = write!(text, " instance {}", self.instance(index));
        }
        if let Some(variant) = call.variant {
            let _ = write!(text, " variant {variant}");
        }
        let inputs: Vec<_> = call
            .inputs
            .iter()
            .map(|input| self.input(line, input))
            .collect();
        let _ = write!(text, " ({})", inputs.join(", "));
        if !call.publishes.is_empty() {
            let _ = write!(text, " publishes {}", self.reads(&call.publishes));
        }
        if let Some(path) = &call.path {
            let path = line.payload("path", &**path);
            let _ = write!(text, " path {path}");
        }
        if let Some(dispatched) = &call.dispatch {
            text.push_str(&self.dispatched(line, dispatched));
        }
        text
    }

    /// What a call of a dispatch chooses, by program (GEN-39e). An arm is
    /// written with its number.
    fn dispatched(&self, line: &mut Line, dispatched: &Dispatched) -> String {
        let mut text = format!(
            " dispatch p{} of {}",
            dispatched.selector,
            self.ty(&dispatched.given)
        );
        let programs = |programs: &[ProgramId]| {
            let programs: Vec<_> = programs
                .iter()
                .map(|(module, test)| {
                    let path = self.program.modules.get(*module).map(|unit| &unit.path);
                    let path = path.map_or("?", String::as_str);
                    test.map_or_else(|| path.to_string(), |test| format!("{path} test {test}"))
                })
                .collect();
            programs.join(", ")
        };
        for plan in &dispatched.plans {
            // GEN-39g.4: programs that choose alike can still differ in form.
            let mut forms: Vec<(&str, Vec<ProgramId>)> = Vec::new();
            for &program in &plan.programs {
                let form = match (plan.plain(program), plan.enters.contains(&program)) {
                    (Some(_), false) => "plain",
                    (Some(_), true) => "plain entering a round",
                    (None, true) => "switch entering a round",
                    (None, false) if plan.rounds.contains(&program) => "switch on a round",
                    (None, false) => "switch",
                };
                match forms.iter().position(|(known, _)| *known == form) {
                    Some(place) => forms[place].1.push(program),
                    None => forms.push((form, vec![program])),
                }
            }
            for (form, found) in &forms {
                let _ = write!(text, " {form} in [{}]", programs(found));
            }
            for (number, arm) in plan.arms.iter().enumerate() {
                let _ = write!(text, " arm {number} {}", self.callee(line, &arm.callee));
                if let Some(index) = arm.instance {
                    let _ = write!(text, " instance {}", self.instance(index));
                }
                let inputs: Vec<_> = arm
                    .inputs
                    .iter()
                    .map(|input| format!("p{}: {}", input.parameter, self.ty(&input.ty)))
                    .collect();
                let _ = write!(text, " ({})", inputs.join(", "));
            }
            let structs: Vec<_> = plan
                .structs
                .iter()
                .map(|(ty, arm)| format!("{} {arm}", self.ty(ty)))
                .collect();
            let otherwise = plan
                .otherwise
                .map_or_else(|| "unmatched".to_string(), |arm| arm.to_string());
            let _ = write!(text, " takes [{}] else {otherwise}", structs.join(", "));
        }
        text
    }

    /// `ask m.price [0] key p0@0 %1 options [p1 default p1 [1]] path [2]`.
    fn ask(&self, line: &mut Line, ask: &Ask) -> String {
        let callee = self.callee(line, &ask.callee);
        let key = self.input(line, &ask.key);
        let options = ask.options.iter();
        let options: Vec<_> = options.map(|option| self.input(line, option)).collect();
        let mut text = format!("ask {callee} key {key} options [{}]", options.join(", "));
        if let Some(path) = &ask.path {
            let path = line.payload("path", &**path);
            let _ = write!(text, " path {path}");
        }
        text
    }

    fn input(&self, line: &mut Line, input: &Input) -> String {
        let mut text = format!("p{}", input.parameter);
        if let Some(written) = input.written {
            let _ = write!(text, "@{written}");
        }
        let _ = write!(text, " {}", self.result(line, &input.from));
        if !input.reads.is_empty() {
            let _ = write!(text, " reads {}", self.reads(&input.reads));
        }
        if let Some((ty, location)) = &input.constant {
            let _ = write!(text, " const {} {}", self.ty(ty), at(*location));
        }
        if let Some((ty, location)) = &input.entries {
            let _ = write!(text, " entries {} {}", self.ty(ty), at(*location));
        }
        text
    }

    fn admits(&self, line: &mut Line, admits: &Admits) -> String {
        let mut text = self.ty(&admits.input);
        if let Some(fallback) = &admits.fallback {
            let _ = write!(text, " or {}", self.operand(line, fallback));
        }
        // FN-11, FN-12: asked at each depth of what is valid. It is no
        // `all_valid`: an invalid position of an unsized list passes.
        if admits.holds_back {
            text.push_str(" recursive_admission");
        }
        if let Some(entries) = &admits.entries {
            let _ = write!(text, " entries {}", self.ty(entries));
        }
        text
    }

    fn selector(&self, line: &mut Line, selector: &Selector) -> String {
        match selector {
            Selector::Payload { save_parent } => {
                format!("payload{}", if *save_parent { " saved" } else { "" })
            }
            Selector::Member {
                save_parent,
                index,
                ty,
            } => format!(
                "member {index}: {}{}",
                self.ty(ty),
                if *save_parent { " saved" } else { "" }
            ),
            Selector::At { index, save_parent } => format!(
                "at {}{}",
                self.ordinary(line, "index", index),
                if *save_parent { " saved" } else { "" }
            ),
            Selector::Followed {
                by, key, at: from, ..
            } => {
                let by = match by {
                    Follow::Position => "position".to_string(),
                    Follow::Offset(ty) => format!("offset {}", self.ty(ty)),
                    Follow::Key(_) => "key".to_string(),
                };
                format!("followed {by} {} {}", self.result(line, key), at(*from))
            }
            Selector::Entry {
                key,
                at: from,
                path,
                ty,
                ..
            } => {
                let path: String = path.iter().map(|index| format!(".{index}")).collect();
                format!(
                    "entry {}{path}: {} {}",
                    self.result(line, key),
                    self.ty(ty),
                    at(*from)
                )
            }
        }
    }

    fn parts(&self, line: &mut Line, parts: &Parts) -> String {
        match parts {
            Parts::Entries(entries) => {
                let entries: Vec<_> = entries
                    .iter()
                    .map(|entry| self.result(line, entry))
                    .collect();
                format!("entries [{}]", entries.join(", "))
            }
            Parts::Members(members) => {
                let members: Vec<_> = members
                    .iter()
                    .map(|member| format!("{}: {}", member.index, self.result(line, &member.from)))
                    .collect();
                format!("members [{}]", members.join(", "))
            }
            Parts::Keyed(entries) => {
                let entries: Vec<_> = entries
                    .iter()
                    .map(|(key, entry)| {
                        let key = self.operand(line, key);
                        format!("{key}: {}", self.result(line, entry))
                    })
                    .collect();
                format!("keyed [{}]", entries.join(", "))
            }
            Parts::Compound { parents, part } => {
                let parents: Vec<_> = parents.iter().map(|ty| self.ty(ty)).collect();
                format!(
                    "compound [{}] part {}",
                    parents.join(", "),
                    self.result(line, part)
                )
            }
            Parts::Replaced { place, part } => {
                let place = match place {
                    Ok(replacement) => {
                        let path: Vec<_> = replacement
                            .path
                            .iter()
                            .map(|(position, ty)| {
                                format!("{}: {}", self.position(line, position), self.ty(ty))
                            })
                            .collect();
                        let member = self.position(line, &replacement.member);
                        format!(
                            "{} path [{}] member {member}",
                            self.operand(line, &replacement.root),
                            path.join(", "),
                        )
                    }
                    Err(error) => unwritten(error),
                };
                format!("replaced {place} part {}", self.result(line, part))
            }
        }
    }

    fn position(&self, line: &mut Line, position: &Position) -> String {
        match position {
            Position::Payload => "payload".to_string(),
            Position::Member(index) => index.to_string(),
            Position::Indexed { key, source, .. } => {
                format!("index {source:?} {}", self.result(line, key))
            }
            Position::At(index) => format!("at {}", self.ordinary(line, "index", index)),
        }
    }

    fn reads(&self, reads: &[Read]) -> String {
        let reads: Vec<_> = reads
            .iter()
            .map(|read| {
                let scope = read
                    .test_candidates
                    .map(|scope| format!(" {scope:?}"))
                    .unwrap_or_default();
                format!(
                    "{:?} {} {} -> {} {}{scope}",
                    read.kind,
                    self.ty(&read.input),
                    at(read.input_at),
                    self.ty(&read.ty),
                    at(read.at)
                )
            })
            .collect();
        format!("[{}]", reads.join(", "))
    }

    fn capture(&self, line: &mut Line, capture: &Capture) -> String {
        let callee = capture.origin.map_or_else(
            || "anonymous".to_string(),
            |(module, declaration)| self.declaration(module, declaration),
        );
        let inputs: Vec<_> = capture
            .inputs
            .iter()
            .map(|input| {
                let source = match &input.source {
                    CaptureSource::Configuration(name) => format!("config {name}"),
                    CaptureSource::Constant => "constant".to_string(),
                    CaptureSource::Connection => "connection".to_string(),
                };
                format!(
                    "{source} {}: {} {}",
                    self.result(line, &input.from),
                    self.ty(&input.ty),
                    at(input.at)
                )
            })
            .collect();
        format!(
            "capture {callee} call {} inputs [{}]",
            at(capture.at),
            inputs.join(", ")
        )
    }

    fn keyed_map(&self, out: &mut String, indent: usize, map: &KeyedMap) {
        let mut line = Line::default();
        let mut text = format!("{} = keyed_map", self.outputs(map.gives.as_slice()));
        if map.positional {
            text.push_str(" positional");
        }
        if let Some(keys) = &map.keys {
            let _ = write!(text, " keys {}", self.parent(&mut line, keys));
        }
        if let Some(join) = &map.join {
            let _ = write!(text, " join {}", self.parent(&mut line, join));
        }
        let inputs: Vec<_> = map
            .inputs
            .iter()
            .map(|input| {
                let source = match &input.source {
                    MapSource::Key => "key".to_string(),
                    MapSource::Split(parent) => format!("split {}", self.parent(&mut line, parent)),
                    MapSource::Whole(parent) => format!("whole {}", self.parent(&mut line, parent)),
                    MapSource::Configured(parent) => {
                        format!("config {}", self.parent(&mut line, parent))
                    }
                    MapSource::Captured(from) => {
                        format!("captured {}", self.result(&mut line, from))
                    }
                };
                format!("{source}: {} {}", self.ty(&input.ty), at(input.at))
            })
            .collect();
        let _ = write!(text, " inputs [{}] {}", inputs.join(", "), at(map.at));
        line.text = text;
        self.flush(out, indent, line);
        self.graph_at(out, indent + INDENT, "child", &map.child, Names::Inputs);
    }

    fn reduction(&self, out: &mut String, indent: usize, reduction: &Reduction) {
        let mut line = Line::default();
        let kind = match reduction.list.binding.ty.omission_removed() {
            Type::Set(_) => "set",
            Type::Dict { .. } => "dictionary",
            _ => "list",
        };
        let list = self.parent(&mut line, &reduction.list);
        let seed = reduction
            .seed
            .as_ref()
            .map(|seed| self.parent(&mut line, seed))
            .unwrap_or_else(|| "absent".to_owned());
        let captures: Vec<_> = reduction
            .captures
            .iter()
            .map(|binding| self.binding(&mut line, binding))
            .collect();
        line.text = format!(
            "{} = reduction {kind} {list} seed {seed} member {} captures [{}] {}",
            self.output(&reduction.gives),
            self.ty(&reduction.member),
            captures.join(", "),
            at(reduction.at)
        );
        self.flush(out, indent, line);
        self.graph_at(
            out,
            indent + INDENT,
            "child",
            &reduction.child,
            Names::Inputs,
        );
    }

    fn parent(&self, line: &mut Line, parent: &Parent) -> String {
        format!(
            "@{} {}",
            parent.position,
            self.binding(line, &parent.binding)
        )
    }

    fn binding(&self, line: &mut Line, binding: &Binding) -> String {
        format!(
            "{}: {} {}",
            self.result(line, &binding.from),
            self.ty(&binding.ty),
            at(binding.at)
        )
    }

    fn selection(&self, out: &mut String, indent: usize, selection: &Selection) {
        let mut line = Line::default();
        let key = self.operand(&mut line, &selection.key);
        let gives = self.outputs(&selection.gives);
        line.text = format!(
            "{gives} = selection {} {key}: {} {}{} {} {}{}",
            selection.form.keyword(),
            self.ty(&selection.key_ty),
            at(selection.key_at),
            if selection.key_assigns {
                " key_assigns"
            } else {
                ""
            },
            self.captures(&selection.captures, Names::Locals),
            at(selection.at),
            selection
                .shared
                .as_ref()
                .map_or_else(String::new, |shared| {
                    let rehearsed = if shared.rehearsed { " rehearsed" } else { "" };
                    let settles: Vec<_> = shared.settles.iter().map(ToString::to_string).collect();
                    let settles = match settles.as_slice() {
                        [] => String::new(),
                        _ => format!(" settles [{}]", settles.join(", ")),
                    };
                    format!(" shared{rehearsed}{settles} {}", at(shared.mark))
                })
        );
        self.flush(out, indent, line);
        for branch in &selection.branches {
            self.branch(out, indent + INDENT, branch);
        }
    }

    fn branch(&self, out: &mut String, indent: usize, branch: &Branch) {
        let mut line = Line::default();
        let key = self.key(&mut line, &branch.key);
        let declares: Vec<_> = branch
            .declares
            .iter()
            .map(|local| self.local(*local))
            .collect();
        let sources: Vec<_> = branch
            .sources
            .iter()
            .map(|source| self.operand(&mut line, source))
            .collect();
        line.text = format!(
            "branch {key} declares [{}] sources [{}]",
            declares.join(", "),
            sources.join(", ")
        );
        self.flush(out, indent, line);
        self.graph_at(out, indent + INDENT, "body", &branch.body, Names::Locals);
    }

    fn each(&self, out: &mut String, indent: usize, each: &Each) {
        let mut line = Line::default();
        let over = match &each.over {
            Over::Positions { list, count } => {
                format!("positions {} count {count}", self.result(&mut line, list))
            }
            Over::Children { list, count } => {
                format!("children {} count {count}", self.result(&mut line, list))
            }
            Over::Range { lower, upper } => format!(
                "range {}..<{}",
                self.ordinary(&mut line, "lower", lower),
                self.ordinary(&mut line, "upper", upper)
            ),
            Over::Values(values) => {
                format!("values {}", self.ordinary(&mut line, "values", values))
            }
            Over::While(condition) => {
                format!("while {}", self.ordinary(&mut line, "while", condition))
            }
        };
        let names: Vec<_> = each.names.iter().map(|local| self.local(*local)).collect();
        let (gives, entry) = match &each.entry {
            Some(entry) => (
                self.output(&entry.gives),
                format!(
                    " entry {} count {}",
                    self.operand(&mut line, &entry.from),
                    entry
                        .count
                        .map_or_else(|| "when built".to_string(), |count| count.to_string())
                ),
            ),
            None => ("_".to_string(), String::new()),
        };
        line.text = format!(
            "{gives} = each {over} names [{}]{entry} {}",
            names.join(", "),
            at(each.at)
        );
        self.flush(out, indent, line);
        let _ = writeln!(out, "{}pass", pad(indent + INDENT));
        self.statements(out, indent + 2 * INDENT, &each.pass);
    }

    fn graph_at(&self, out: &mut String, indent: usize, label: &str, graph: &Graph, names: Names) {
        let _ = writeln!(
            out,
            "{}{label} {} gives [{}]",
            pad(indent),
            self.captures(&graph.captures, names),
            self.outputs(&graph.gives)
        );
        self.statements(out, indent + INDENT, &graph.body);
    }

    fn captures(&self, captures: &Captures, names: Names) -> String {
        let names = |entries: &[usize]| -> String {
            entries
                .iter()
                .map(|&entry| match names {
                    Names::Locals => self.local(entry),
                    Names::Inputs => format!("in#{entry}"),
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "inputs [{}] configured [{}] stores [{}]",
            names(&captures.inputs),
            names(&captures.configured),
            names(&captures.stores)
        )
    }

    fn outputs(&self, outputs: &[Output]) -> String {
        if outputs.is_empty() {
            return "_".to_string();
        }
        outputs
            .iter()
            .map(|output| self.output(output))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn output(&self, output: &Output) -> String {
        match output {
            Output::Var(local) => self.local(*local),
            Output::Returned(ty) => format!("return: {}", self.ty(ty)),
            Output::Value { name, ty } => format!("%{}: {}", name.0, self.ty(ty)),
        }
    }

    fn result(&self, line: &mut Line, result: &Result<Operand, Unwritten>) -> String {
        match result {
            Ok(operand) => self.operand(line, operand),
            Err(error) => {
                let mut text = unwritten(error);
                if let Some(instance) = &error.instance {
                    let k = line.payload("instance", instance);
                    text.insert_str(text.len() - 1, &format!(" instance {k}"));
                }
                text
            }
        }
    }

    fn operand(&self, line: &mut Line, operand: &Operand) -> String {
        match operand {
            Operand::Local { local } => self.local(*local),
            Operand::Temp { name } => format!("%{}", name.0),
            Operand::Input { index } => format!("in#{index}"),
            Operand::Value { value } => format!("value {}", self.ordinary(line, "value", value)),
            Operand::Default {
                parameter, value, ..
            } => {
                format!("default p{parameter} {}", line.payload("default", value))
            }
            Operand::Null {} => "null".to_string(),
        }
    }

    fn callee(&self, line: &mut Line, callee: &Callee) -> String {
        let name = match callee.declaration() {
            Some((module, declaration)) => self.declaration(module, declaration),
            None => "anonymous".to_string(),
        };
        format!("{name} {}", line.payload("callee", callee))
    }

    fn declaration(&self, module: usize, declaration: usize) -> String {
        self.program
            .modules
            .get(module)
            .and_then(|unit| {
                let written = unit.declarations.get(declaration)?;
                Some(format!("{}.{}", unit.path, written.name))
            })
            .unwrap_or_else(|| format!("({module}, {declaration})"))
    }

    fn local(&self, local: usize) -> String {
        self.locals.get(local).map_or_else(
            || format!("#{local}"),
            |declared| format!("{}#{local}", declared.name),
        )
    }

    fn ty(&self, ty: &Type) -> String {
        hgl_analyser::canonical::canonical(self.program, ty).unwrap_or_else(|| format!("{ty:?}"))
    }

    /// Writes a step's line at `indent`, then its typed-tree values.
    fn flush(&self, out: &mut String, indent: usize, line: Line) {
        let _ = writeln!(out, "{}{}", pad(indent), line.text);
        for payload in line.payloads {
            for text in payload.lines() {
                let _ = writeln!(out, "{}{text}", pad(indent + INDENT));
            }
        }
    }
}

/// What a graph's [`Captures`] number: the enclosing body's locals (a
/// selection's branch, CTRL-7), or the positions of the inputs its
/// boundary supplies (a map's, a reduction's or a capture's child).
#[derive(Clone, Copy)]
enum Names {
    Locals,
    Inputs,
}

/// One step's line and the typed-tree values it names by `[k]`.
#[derive(Default)]
struct Line {
    text: String,
    payloads: Vec<String>,
}

impl Line {
    /// Keeps `value` for the lines after this one, as
    /// `hgl_analyser::dump_payload` lays it out, and gives its `[k]`.
    fn payload(&mut self, label: &str, value: &dyn Debug) -> String {
        let k = format!("[{}]", self.payloads.len());
        self.payloads
            .push(hgl_analyser::dump_payload(&format!("{k} {label}"), value));
        k
    }
}

fn unwritten(error: &Unwritten) -> String {
    let mut text = format!("unwritten({} {}", error.reason.name, at(error.at));
    if let Some(parameter) = &error.parameter {
        let _ = write!(text, " parameter {parameter}");
    }
    text.push(')');
    text
}

/// A location as `@file:start..end`, as the typed dump writes it.
fn at(location: Location) -> String {
    format!(
        "@{}:{}..{}",
        location.file, location.span.start, location.span.end
    )
}

fn pad(indent: usize) -> String {
    " ".repeat(indent)
}

/// A declaration with its module, `m::price`.
fn declaration_name(program: &Program, (module, declaration): Id) -> String {
    let unit = &program.modules[module];
    format!("{}::{}", unit.path, unit.declarations[declaration].name)
}

/// The declaration of a body, with the suffix of its instance.
fn body_name(program: &Program, instances: &Instances, body: BodyId) -> String {
    match body {
        BodyId::Declared(id) => declaration_name(program, id),
        BodyId::Instance(position) => instances.at(position).map_or_else(String::new, |instance| {
            let name = declaration_name(program, instance.key().declaration);
            format!("{name} `{}`", instance.suffix)
        }),
    }
}

/// `#1 #4`, or `nothing`.
fn numbers(numbers: &BTreeSet<usize>) -> String {
    if numbers.is_empty() {
        return "nothing".to_string();
    }
    let all: Vec<String> = numbers.iter().map(|number| format!("#{number}")).collect();
    all.join(" ")
}
