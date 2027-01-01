//! Writes a `capture` (ERR-7, ERR-8), its two connections, and the nodes that read a
//! connection of an `error` or of a `result` (ERR-3, ERR-4, ERR-15). Part of the
//! hgl-rust transpiler.
//!
//! ```text
//! let seen = capture(attempt, x)  --[Writer]-->
//!     let seen = {
//!         let member0 = x;
//!         wiring.capture_with_restart(.., true, |wiring| {
//!             let member0 = wiring.outer(member0);
//!             let result = crate::attempt(wiring, member0);
//!             result
//!         })
//!     };
//! seen.value, seen.error          seen.value, seen.error
//! ```
//!
//! The closure wires the captured part once, as the graph around it is built (FN-3). The
//! engine starts that part, ends it at a failure and makes the next one. In the closure
//! an input has its name again, for the wire that `outer` brought in, and its tick starts
//! a new part (ERR-8.3). An ordinary value is captured as any value of a closure is.
//!
//! The result leaves the closure as that of a branch does (`branches`): a struct as the
//! wires of its fields, and it is a `StructWire` again where `.value` is read.

use std::fmt::Write as _;

use hgl_analyser::Type;
use hgl_diagnostics::Location;
use hgl_lower::selection::{Output, Selection};
use hgl_lower::wire::{
    Capture, CaptureInput, CaptureSource, Operand, Read, ReadKind, Unwritten, Wire,
};

use super::structs::struct_of;
use super::{STR, Writer, indent, scalar_type, single_type};
use crate::collections::Keyed;
use crate::composites::{Shape, failure_type, nullable_scalar, port_type};
use crate::names;
use crate::natives;
use crate::nodes::{part_method, test_method};
use crate::program::place;
use crate::windows::Window;

/// The engine's two connections of a `capture`.
const CAPTURED: &str = "::hgl_engine::Captured";

/// Whether `reads` are of a connection of an `error` or a `result`.
pub(super) fn reads_failure(reads: &[Read]) -> bool {
    let first = reads.first();
    first.is_some_and(|read| failure_type(&read.input).is_some())
}

impl Writer<'_> {
    /// ERR-7. The statement that gives the two connections of `capture` their name.
    pub(super) fn capture(&mut self, wire: &Wire, capture: &Capture, depth: usize) -> String {
        let made = self.boundary(capture, wire.at, depth);
        let name = match &wire.gives {
            Some(Output::Var(local)) => {
                self.captured.insert(*local);
                self.locals[*local].clone()
            }
            Some(Output::Value { name, .. }) => names::temporary(name.0),
            Some(Output::Returned(_)) | None => {
                self.decline(wire.at, "a `capture` with no name");
                return String::new();
            }
        };
        // TIME-2. What a branch reads of the graph around it is said first.
        let mut text = self.noted(depth);
        let _ = writeln!(text, "{}let {name} = {made};", indent(depth));
        // ERR-8, ERR-17. A failure as the part is built is none that it takes.
        text.push_str(&self.checked(depth));
        text
    }

    /// The Rust block that makes the boundary at `at`. It begins on a line at `depth`.
    fn boundary(&mut self, capture: &Capture, at: Location, depth: usize) -> String {
        let result = match self.captured_result(capture) {
            Ok(result) => result,
            Err(what) => {
                self.decline(at, what);
                return String::new();
            }
        };
        let tab = indent(depth + 1);
        let first = self.member_count;
        self.member_count += capture.inputs.len() + 1;
        let name = |slot: usize| names::member(first + slot);
        let mut text = String::from("{\n");
        // ERR-8.4, EXPR-2. The option is evaluated once, before the arguments.
        let restart = match &capture.restart {
            None => "true".to_owned(),
            Some(option) => {
                let from = self.operand(option, at);
                let option = name(capture.inputs.len());
                let _ = writeln!(text, "{tab}let {option} = {from};");
                option
            }
        };
        // EXPR-2. Each argument is taken once, in the order written.
        for (slot, input) in capture.inputs.iter().enumerate() {
            let from = match &input.from {
                Ok(from) => self.operand(from, input.at),
                Err(unwritten) => {
                    self.refuse(unwritten);
                    return String::new();
                }
            };
            // A literal alone would be of Rust's `i32`.
            let ty = match input.source {
                CaptureSource::Configuration(_) => {
                    format!(": {}", self.scalar(&input.ty, input.at))
                }
                CaptureSource::Constant | CaptureSource::Connection => String::new(),
            };
            let _ = writeln!(text, "{tab}let {}{ty} = {from};", name(slot));
        }
        // TIME-2. What these read of the graph around is said there, and not in the part.
        let reads = std::mem::take(&mut self.reads);
        let part = self.part_graph(capture, first, result.as_ref(), depth + 1);
        self.reads = reads;
        self.piece.engine.insert("Place");
        let desc = format!(
            "const {{ &::hgl_engine::NodeDesc {{ name: \"capture\", at: {} }} }}",
            place(self.lowered, self.module, at)
        );
        let _ = if result.is_some() {
            writeln!(
                text,
                "{tab}wiring.capture_with_restart({desc}, {restart}, {part})"
            )
        } else {
            writeln!(
                text,
                "{tab}{CAPTURED} {{ value: (), error: wiring.capture_sink({desc}, {restart}, {part}) }}"
            )
        };
        let _ = write!(text, "{}}}", indent(depth));
        text
    }

    /// The closure that wires the captured part, which gives a `result`. `first` is the
    /// number of its first input. It begins on a line at `depth`.
    fn part_graph(
        &mut self,
        capture: &Capture,
        first: usize,
        result: Option<&Type>,
        depth: usize,
    ) -> String {
        let tab = indent(depth + 1);
        let mut text = String::from("|wiring| {\n");
        let mut inputs = Vec::with_capacity(capture.inputs.len());
        for (slot, input) in capture.inputs.iter().enumerate() {
            let name = names::member(first + slot);
            let connection = !matches!(input.source, CaptureSource::Configuration(_));
            if connection {
                let _ = writeln!(
                    text,
                    "{tab}let {name} = {};",
                    self.brought(&name, &input.ty)
                );
            }
            // The call can take it more than once, and these are no `Copy`.
            let owned = if connection {
                struct_of(&input.ty).is_some()
            } else {
                scalar_type(&input.ty) == Some(STR)
            };
            inputs.push(if owned { name + ".clone()" } else { name });
        }
        // ERR-17. A failure as it is built leaves the closure.
        let left = match result {
            Some(_) => format!("return {};", self.nothing(result, capture.at)),
            None => "return;".to_owned(),
        };
        let apart = self.taken_apart(result, capture.at);
        let abort = std::mem::replace(&mut self.abort, left);
        let apart = std::mem::replace(&mut self.apart, apart);
        let around = std::mem::replace(&mut self.inputs, inputs);
        // The steps of the part number their own temporaries from zero.
        let temporaries = std::mem::take(&mut self.borrowed_temps);
        let (producers, call) = capture.child.call();
        for step in producers {
            text.push_str(&self.step(step, call.at, depth + 1, false));
        }
        let made = self.wired(call);
        if result.is_some() {
            let given = self.leaves("result");
            let _ = writeln!(text, "{tab}let result = {made};\n{tab}{given}");
        } else {
            let _ = writeln!(text, "{tab}{made};");
        }
        self.borrowed_temps = temporaries;
        self.inputs = around;
        self.apart = apart;
        self.abort = abort;
        let _ = write!(text, "{}}}", indent(depth));
        text
    }

    /// The type of the connection that the captured call gives, if it gives one. Where
    /// the `capture` is not written, what that is.
    fn captured_result(&self, capture: &Capture) -> Result<Option<Type>, String> {
        let crosses = |input: &CaptureInput| match input.source {
            CaptureSource::Configuration(_) => true,
            CaptureSource::Constant | CaptureSource::Connection => self.crosses(&input.ty),
        };
        if let Some(input) = capture.inputs.iter().find(|input| !crosses(input)) {
            return Err(format!("a `capture` that takes a `{}`", input.ty));
        }
        // ERR-8.3, TIME-10. Such an input starts a new part by its designation alone.
        let follows = |input: &CaptureInput| {
            !matches!(input.source, CaptureSource::Configuration(_)) && !input.restart_on_value
        };
        if capture.inputs.iter().any(follows) {
            return Err("a `capture` that gives a connection to a `ref` parameter".into());
        }
        let ty = match capture.child.gives.as_slice() {
            [] => return Ok(None),
            [Output::Returned(ty)] => ty,
            _ => return Err("a `capture` of a call with this result".into()),
        };
        let held = single_type(ty).is_some()
            || Keyed::of(ty).is_some()
            || Shape::of(self.lowered.program, ty).is_some()
            || nullable_scalar(ty).is_some()
            || failure_type(ty).is_some();
        if held {
            Ok(Some(ty.clone()))
        } else {
            Err(format!("a `capture` of a call that gives a `{ty}`"))
        }
    }

    /// Whether a captured part can have a connection of `ty` of the graph around. A new
    /// part samples it (ERR-8.3), and a window has nothing to sample then (TYPE-11).
    fn crosses(&self, ty: &Type) -> bool {
        let program = self.lowered.program;
        struct_of(ty).is_some()
            || single_type(ty).is_some()
            || Shape::of(program, ty).is_some()
            || (port_type(program, ty).is_some() && Window::of(program, ty).is_none())
    }

    /// The connection `name` of `ty` in a graph inside the one that has it.
    fn brought(&self, name: &str, ty: &Type) -> String {
        if struct_of(ty).is_some() || Shape::of(self.lowered.program, ty).is_some() {
            format!("wiring.outer_whole(&{name})")
        } else {
            format!("wiring.outer({name})")
        }
    }

    /// ERR-7, CTRL-7. A branch of `selection` takes each connection that it reads of the
    /// `capture` in `local`. The other one stays what it is outside, where nothing in the
    /// branch names it.
    pub(super) fn brought_capture(&self, selection: &Selection, local: usize, tab: &str) -> String {
        let name = &self.locals[local];
        let side = |error: bool| {
            let side = format!("{name}.{}", if error { "error" } else { "value" });
            let mut fields = selection.fields.iter();
            match fields.find(|field| (field.capture, field.error) == (local, error)) {
                Some(field) => self.brought(&side, &field.ty),
                None => side,
            }
        };
        format!(
            "{tab}let {name} = {CAPTURED} {{ value: {}, error: {} }};\n",
            side(false),
            side(true)
        )
    }

    /// ERR-7. `.value` or `.error` of `capture`.
    pub(super) fn captured_field(&mut self, wire: &Wire, capture: &Operand, error: bool) -> String {
        let name = match capture {
            Operand::Local { local, .. } if self.captured.contains(local) => {
                self.locals[*local].clone()
            }
            Operand::Temp { name, .. } => names::temporary(name.0),
            _ => {
                self.decline(wire.at, "a `capture` in this place");
                return String::new();
            }
        };
        if error {
            return format!("{name}.error");
        }
        let ty = match &wire.gives {
            Some(Output::Var(local)) => self.types[*local].clone(),
            Some(Output::Returned(ty) | Output::Value { ty, .. }) => ty.clone(),
            None => return format!("{name}.value"),
        };
        self.joined(&format!("{name}.value"), &ty, wire.at)
    }

    /// ERR-3, ERR-4, ERR-15: the node that publishes what `reads` make of each
    /// publication of an `error` or a `result`.
    pub(super) fn read_failure(
        &mut self,
        of: &Result<Operand, Unwritten>,
        reads: &[Read],
        at: Location,
    ) -> String {
        const READ: &str = "a read of a connection";
        let of = match of {
            Ok(of) => self.operand(of, at),
            Err(unwritten) => {
                self.refuse(unwritten);
                return String::new();
            }
        };
        let program = self.lowered.program;
        let ends = reads.first().zip(reads.last());
        let types = ends.and_then(|(first, last)| {
            Some((
                port_type(program, &first.input)?,
                port_type(program, &last.ty)?,
            ))
        });
        let Some((from, to)) = types else {
            self.decline(at, READ);
            return String::new();
        };
        let mut value = "whole.clone()".to_owned();
        for read in reads {
            let site = place(self.lowered, self.module, read.at);
            let step = match read.kind {
                ReadKind::TagTest(success) => format!("{}()", test_method(success)),
                ReadKind::Part(part) => format!("{}()", part_method(part)),
                ReadKind::OrNull => "or_null()".to_owned(),
                ReadKind::Raised(_) => format!("taken({site})?"),
                ReadKind::NullRead(_) => {
                    format!("ok_or_else(|| Fault::new(\"value.null\", {site}))?")
                }
                _ => {
                    self.decline(at, READ);
                    return String::new();
                }
            };
            let _ = write!(value, ".{step}");
        }
        // ERR-15. The `T?` of a result has no value while the result has none.
        let lost = if matches!(reads.last(), Some(read) if read.kind == ReadKind::OrNull) {
            "out.invalidate()"
        } else {
            "{}"
        };
        self.piece.engine.extend(natives::ENGINE);
        let desc = place(self.lowered, self.module, at);
        let n = self.node_count;
        self.node_count += 1;
        let _ = writeln!(
            self.nodes,
            "    stored! {{ struct Read{n} {{}} }}
    impl Piece for Read{n} {{
        const DESC: &'static NodeDesc = &NodeDesc {{ name: \"read\", at: {desc} }};
        type Consts = ();
        type In = ({from},);
        type Out = {to};
        fn init(_: &Self::Consts) -> Result<Self, Fault> {{ Ok(Self {{}}) }}
        fn run(&mut self, _: &Self::Consts, (whole,): (In<'_, {from}>,), out: &mut Out<'_, Self::Out>, _: &mut Cx<'_>) -> Result<(), Fault> {{
            match whole.value() {{
                Some(whole) => out.write({value}),
                None => {lost},
            }}
            Ok(())
        }}
    }}"
        );
        // FN-3. Two equal reads of one connection are one node.
        format!("wiring.value_call::<Read{n}, _, _>({value:?}, (), ({of},), [{of}.node()], ())")
    }
}
