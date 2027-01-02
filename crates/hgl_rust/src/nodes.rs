//! Writes a node of scalars, enums, windows, collections and composites from lowering's interface
//! and executable handlers.
//! The Rust engine wakes the piece using its passive mask. The piece tests
//! admission, then runs each handler in the order supplied by lowering.

use std::cell::Cell;
use std::fmt::{Display, Write as _};
use std::rc::Rc;

use hgl_analyser::hir::{Expr, LocalId, Stmt};
use hgl_analyser::{Detail, NamedKind, Type};
use hgl_diagnostics::{Diagnostic, Location};
use hgl_lower::Lowered;
use hgl_lower::code::{MOST_DEFAULTS, Propagation};
use hgl_lower::instances::Instance;
use hgl_lower::nodes::{Demand, Guard, Handler, Node, Reason, Role, Work};
use hgl_lower::runs::Compared;

use crate::composites::{self, Shape, nullable_shape, port_type};
use crate::graphs::{self, Piece, indent, refused, scalar_type, unsupported};
use crate::names::{self, ProgramNames};
use crate::program::place;
use crate::roles::{MOST_INPUTS, MOST_SETTINGS};
use crate::windows::Window;

mod capabilities;
mod cells;
mod changes;
mod checks;
mod entries;
mod enums;
mod format;
mod functions;
mod keyed;
mod lists;
mod moves;
mod nullables;
mod ordinary;
mod outcomes;
mod parts;
mod references;
mod repr;
mod settings;
mod sources;
mod statements;
mod texts;
mod values;
pub(crate) use checks::takes_its_call;
pub(crate) use enums::{member_of, name_of, number_of};
pub(crate) use format::{CYCLE, Cycle};
pub(crate) use functions::{
    Code, boolean_equality, comparing, constant, expression, fitted, function, in_graph,
    statements_in_graph, test_code,
};
pub(crate) use outcomes::{part_method, test_method};
use references::FOLLOWS;
pub(crate) use settings::{Setting, setting};
pub(crate) use texts::{OUTPUT, stream};
pub(crate) use values::called_at;

/// FN-12. The Rust type a value function expects for an ordinary argument.
pub(crate) fn ordinary_type(program: &hgl_analyser::Program, ty: &Type) -> Option<String> {
    repr::Repr::of(program, ty).map(|repr| repr.text())
}

/// Whether Rust moves an ordinary value of `ty` where that is named, so that a second read
/// needs a clone: a text, a list and what holds one.
pub(crate) fn moved(program: &hgl_analyser::Program, ty: &Type) -> bool {
    repr::Repr::of(program, ty).is_some_and(|repr| !repr.copied())
}

/// TYPE-5. Whether value code can hold the struct at `declaration`, which has no generic
/// parameters, as a whole: an abstract one has no form, and the limits of one are those of
/// all its fields together. A connection of it is another matter (`graphs::structs`).
pub(crate) fn holds_struct(
    program: &hgl_analyser::Program,
    (module, declaration): (usize, usize),
) -> bool {
    let unit = &program.modules[module];
    if !matches!(&unit.details[declaration], Detail::Struct(read) if read.generics.is_empty()) {
        return false;
    }
    let whole = Type::Named {
        name: unit.declarations[declaration].name.clone(),
        module,
        declaration,
        kind: NamedKind::Struct,
        widths: None,
        arguments: Vec::new(),
    };
    ordinary_type(program, &whole).is_some()
}

/// END-9. The statement that asks for a wake when the next value leaves a window in the
/// result, after a write of it.
const EXITS: &str = "temp0.exits(&mut self.temp6);";

/// The local of a node's `run` that says whether the evaluation invalidated the result. It
/// is no numbered `temp`, as the arguments of a call take as many of those as they are.
const CLEARED: &str = "_cleared";

/// A node's graph builder and the single engine piece it wires (FN-2, FN-3).
pub(crate) fn write(
    lowered: &Lowered<'_>,
    names: &ProgramNames,
    node: &Node,
    instance: Option<&Instance>,
) -> Piece {
    if let Work::Source(body) = &node.work {
        return sources::source(lowered, names, (node, body), instance);
    }
    let (module, declaration) = node.of.declaration;
    let unit = &lowered.program.modules[module];
    let declared = &unit.declarations[declaration];
    let Detail::Callable(signature) = &unit.details[declaration] else {
        unreachable!("a declared node has a callable signature");
    };
    let signature = instance.map_or(signature, |instance| &instance.signature);
    let id = node.of.declaration;
    let home = names.home(id, instance);
    let mut writer = Writer {
        lowered,
        node: Some(node),
        module: home,
        names,
        bindings: &node.locals,
        buffers: Default::default(),
        result: None,
        propagates: Default::default(),
        gives_result: false,
        arrives: false,
        inline_time: false,
        exits: false,
        clears: false,
        testing: false,
        nested: None,
        updated: None,
        starting: false,
        defaults: Default::default(),
        within: capabilities::Within::Handler,
        wiring: false,
        cycle: Cycle::None,
        leaves: "Ok(())",
        locals: names::locals(node.locals.iter().map(|local| local.name.as_str())),
        piece: Piece::default(),
        followed: Vec::new(),
    };
    let mut parameters = vec![String::new(); signature.parameters.len()];
    let mut settings = Vec::new();
    let mut inputs = Vec::new();
    let mut endpoints = Vec::new();
    // TYPE-5. What takes the composite connections apart, before the node.
    let mut apart = String::new();
    let mut passive = 0u64;
    for &local in &node.settings {
        let parameter = &signature.parameters[local];
        let setting = writer.setting(&node.locals[local].ty, parameter.at);
        let name = &writer.locals[local];
        parameters[local] = format!("{name}: {}", setting.ty);
        settings.push((local, setting));
    }
    let key = writer.shared(&settings);
    if key.is_some() && settings.len() > MOST_SETTINGS {
        writer.decline(
            node.at,
            "a node with a text or a list among more than twelve settings",
        );
    }
    for (slot, input) in node.inputs.iter().enumerate() {
        let parameter = &signature.parameters[input.local];
        let name = &parameter.name;
        if !input.reads.is_empty() {
            writer.decline(
                parameter.at,
                format_args!("the reader conversion of `{name}`"),
            );
        }
        if slot >= MOST_INPUTS {
            writer.decline(parameter.at, "a node with more than twelve inputs");
        } else if !input.active {
            passive |= 1 << slot;
        }
        let port = if input.reference {
            writer.reference_input(input, parameter.at)
        } else {
            writer.input(input, parameter.at, &format!("input `{name}`"))
        };
        let name = &writer.locals[input.local];
        parameters[input.local] = format!("{name}: {}", port.parameter);
        if let Some(wires) = port.apart {
            let _ = writeln!(apart, "    let {name} = {wires};");
        }
        endpoints.extend(port.endpoints);
        inputs.push(port.ty);
    }
    // FN-16. They read the connections of the inputs, so they are no endpoints of their own.
    writer.followed = writer.follow(node);
    for followed in std::mem::take(&mut writer.followed) {
        if inputs.len() == MOST_INPUTS {
            let what =
                "a node with more than twelve inputs, those that it designates counted again";
            writer.decline(followed.at, what);
        }
        if followed.keyed && inputs.len() < MOST_INPUTS {
            passive |= 1 << inputs.len();
        }
        inputs.push(followed.ty.clone());
        writer.followed.push(followed);
    }
    // FN-20, ERR-17.3. The place of the call, for a check that is false.
    let placed = takes_its_call(node);
    if placed {
        parameters.push(format!("{}: Place", checks::CALLED));
    }
    // Parameters stand before the result, whose only IR location is the
    // declaration name. A signature refusal precedes every body refusal.
    if writer.piece.reach.broken.is_some() {
        return writer.piece;
    }
    // FN-3: a sink has a unit output in the engine and roots its inputs.
    let window = node
        .output
        .as_ref()
        .and_then(|out| Window::of(lowered.program, &out.ty));
    // TIME-7. An injected output must see writes immediately. Ordinary
    // collections also need the window itself as storage for their snapshots.
    let inline_time = window.as_ref().is_some_and(Window::timed)
        && (node.locals.iter().any(|local| local.role == Role::Out)
            || matches!(node.output.as_ref().map(|out| &out.ty), Some(Type::RollingWindow {value, ..}) if scalar_type(lowered.program, value).is_none()));
    // What gives the connection of a result that has parts, from its output.
    let mut joined = None;
    let (output, result, sink, follow) = match &node.output {
        // FN-16. To whoever reads it, it is a connection of what it designates.
        Some(output) if output.reference => {
            let to = writer.reference_result(&output.ty, node.at);
            let follow = "wiring.follow(temp0)".to_owned();
            (
                format!("::hgl_engine::Ref<{to}>"),
                format!(" -> Wire<{to}>"),
                "",
                Some(follow),
            )
        }
        Some(output) if let Some(shape) = Shape::of(lowered.program, &output.ty) => {
            let [wire, made] = writer.result_parts(&output.ty, &shape, node.at);
            joined = Some(made);
            let places = format!("{}::InPlace<{}>", composites::PATH, shape.places());
            (places, format!(" -> {wire}"), "", None)
        }
        // TYPE-9. A nullable struct has a leaf for the null before its parts.
        Some(output) if let Some(shape) = nullable_shape(lowered.program, &output.ty) => {
            let made = graphs::put_together(lowered, names, module, ("temp0", &output.ty, node.at));
            joined = Some(writer.piece.expression(made));
            let places = composites::or_null(&shape.places());
            let places = format!("{}::InPlace<{places}>", composites::PATH);
            (places, format!(" -> {}", graphs::STRUCT_WIRE), "", None)
        }
        Some(output) => {
            let wire = writer.port(&output.ty, node.at, "result");
            // END-9. The arrivals of a window of a duration are the output of
            // this node, and the engine's own beside it holds them.
            let output = match &window {
                Some(window) if window.timed() && !inline_time => window.element.to_owned(),
                _ => wire.clone(),
            };
            (output, format!(" -> Wire<{wire}>"), "", None)
        }
        None => (
            "()".to_owned(),
            String::new(),
            "        const SINK: bool = true;\n",
            None,
        ),
    };
    let end = if node.output.is_none() { ";" } else { "" };
    if writer.piece.reach.broken.is_some() {
        return writer.piece;
    }

    writer.inline_time = inline_time;
    writer.exits = writer.edited().is_some_and(|shape| shape.timed())
        || (writer.publishes_entries()).is_some_and(|entries| entries.shape.timed());
    if writer.formats() {
        writer.cycle = Cycle::Given;
    }
    writer.arrives = window.as_ref().is_some_and(|window| !window.timed());
    writer.refuse_interface();
    writer.refuse_capabilities(node, instance);
    writer.clears = writer.clears_output();
    let body = writer.handlers();
    // How many leaves the one evaluation of a result with parts has.
    let edited = match writer.edited() {
        Some(shape) => Some(shape.leaves().len()),
        None => writer
            .gives_null_shape()
            .map(|shape| 1 + shape.leaves().len()),
    };
    // FMT-9. Only a text that asks for it reads the time.
    let timed = writer.cycle == Cycle::Read;
    let context = if edited.is_some() || timed || !node.injected.is_empty() {
        "temp2"
    } else {
        "_"
    };
    let mut cells = writer.cells();
    writer.run_fields(node, &mut cells);
    if writer.keeps_path() {
        let _ = write!(cells.fields, " {FOLLOWS}: i64,");
        let _ = write!(cells.names, " {FOLLOWS}: 0,");
    }
    let marks = writer.run_marks(node);
    let entry = writer.run_entry(node, "temp2", edited.is_some());
    let mut wakes = String::new();
    let mut expire = String::new();
    if inline_time || writer.exits {
        // The entries of a dictionary have an exit each, and share the wake.
        let (kind, lent) = if writer.exits && edited.is_none() {
            ("Exits", "self.temp6.wakes()")
        } else {
            ("Wakes", "&mut self.temp6")
        };
        let _ = write!(cells.fields, " temp6: ::hgl_engine::{kind},");
        let _ = write!(cells.names, " temp6: ::hgl_engine::{kind}::new(),");
        wakes = format!(
            "        fn wakes(&mut self) -> Option<&mut ::hgl_engine::Wakes> {{ Some({lent}) }}\n"
        );
        // TIME-3, END-9. An exit alone skips the handlers. A simultaneous loss
        // wakes them even though the withdrawn input no longer reports modified.
        let active = writer.input_woke(node);
        let expired = if inline_time {
            "temp0.update_window(None, &mut self.temp6);".to_owned()
        } else if edited.is_some() {
            format!("temp0.expire(); {EXITS}")
        } else {
            "temp0.expire(&mut self.temp6);".to_owned()
        };
        let _ = writeln!(
            expire,
            "            if self.temp6.delivered() {{ {expired} if !({active}) {{ return Ok(()); }} }}"
        );
    }
    if writer.piece.reach.broken.is_some() {
        return writer.piece;
    }

    let mut text = String::new();
    let public = names::is_public(lowered.program, id) || names.is_opened(id, instance);
    let visibility = if public { "pub " } else { "" };
    parameters.insert(0, "wiring: &mut Wiring".into());
    let function = names.function((module, declaration), instance);
    let (piece_type, lint) = if instance.is_some() {
        (format!("Node_{function}"), ", non_camel_case_types")
    } else {
        ("Node".to_string(), "")
    };
    let parameters = parameters.join(", ");
    let endpoints = endpoints.join(", ");
    let _ = writeln!(
        text,
        "#[allow(unused_parens, unused_braces{lint})]\n{visibility}fn {function}({parameters}){result} {{\n    stored! {{ struct {piece_type} {{{}}} }}",
        cells.fields
    );
    let (const_type, const_values) = writer.settings(&mut text, &settings, placed);
    let input_types = tuple(inputs.into_iter());
    let declared_names = || node.inputs.iter().map(|input| &writer.locals[input.local]);
    let followed = || writer.followed.iter();
    let input_names = tuple(declared_names().chain(followed().map(|followed| &followed.name)));
    let input_wires = tuple(declared_names().chain(followed().map(|followed| &followed.wire)));
    let desc = place(lowered, home, node.at);
    let name = &declared.name;
    let mut given = String::new();
    for (local, setting) in &settings {
        let name = &writer.locals[*local];
        let from = match (settings.len(), setting.is_bits()) {
            (1, false) if !placed => "temp1".to_owned(),
            (1, true) if !placed => "*temp1".to_owned(),
            _ => format!("temp1.{name}"),
        };
        let clone = if setting.is_bits() { "" } else { ".clone()" };
        let _ = writeln!(given, "            let {name} = {from}{clone};");
    }
    let lifecycle = writer.lifecycle(node, &given, &input_names);
    if writer.piece.reach.broken.is_some() {
        return writer.piece;
    }
    // TIME-6. A first value can read a setting.
    let (consts, set) = if cells.first.is_empty() {
        ("_", "")
    } else {
        ("temp1", given.as_str())
    };
    let cells::Cells { first, names, .. } = &cells;
    let _ = write!(
        text,
        "    impl Piece for {piece_type} {{
        const DESC: &'static NodeDesc = &NodeDesc {{ name: {name:?}, at: {desc} }};
        const PASSIVE: u64 = {passive:#b};
{sink}{marks}        type In = {input_types};
        type Out = {output};
        type Consts = {const_type};

        fn init({consts}: &Self::Consts) -> Result<Self, Fault> {{
{set}{first}            Ok(Self {{{names}}})
        }}

{wakes}{lifecycle}        fn run(
            &mut self,
            temp1: &Self::Consts,
            {input_names}: <Self::In as ::hgl_engine::Inputs>::Views<'_>,
            temp0: &mut Out<'_, Self::Out>,
            {context}: &mut Cx<'_>,
        ) -> Result<(), Fault> {{
"
    );
    // The parts of a fixed result are written through one edit, which begins below.
    if edited.is_none() {
        text.push_str(&expire);
    }
    text.push_str(&entry);
    if timed {
        let _ = writeln!(text, "            let {CYCLE} = temp2.now();");
    }
    text.push_str(&given);
    if writer.clears {
        // A `Cell`, as Rust warns of a variable that is set just before a `return`.
        let _ = writeln!(
            text,
            "            let {CLEARED} = ::std::cell::Cell::new(false);"
        );
    }
    if let Some(leaves) = edited {
        let _ = writeln!(
            text,
            "            let mut temp0 = temp0.edit_parts::<{leaves}>(temp2);"
        );
        text.push_str(&expire);
    }
    text.push_str(&writer.refresh(node));
    text.push_str(&body);
    let mut wired = if let Some(key) = key {
        // The function is told apart by its name, of which a crate has one.
        format!(
            "{{ let settings_key = ({key}); wiring.value_call::<{piece_type}, _, _>(concat!(module_path!(), \"::{function}\"), {const_values}, {input_wires}, [{endpoints}], settings_key) }}"
        )
    } else {
        let bits = settings
            .iter()
            .map(|(local, setting)| setting.key(&writer.locals[*local]));
        let bits = bits.collect::<Vec<_>>().join(", ");
        format!(
            "wiring.written::<{piece_type}, _, _>({const_values}, {input_wires}, [{endpoints}], [{bits}])"
        )
    };
    if let Some(window) = window.filter(|w| w.timed() && !inline_time) {
        wired = format!("let temp0 = {wired};\n    {}", window.held("temp0"));
    }
    if let Some(follow) = follow {
        wired = format!("let temp0 = {wired};\n    {follow}");
    }
    if let Some(joined) = joined {
        wired = format!("let temp0 = {wired};\n    let temp0 = wiring.parts(temp0);\n    {joined}");
    }
    let _ = writeln!(
        text,
        "            Ok(())
        }}
    }}

{apart}    {wired}{end}
}}"
    );
    writer.piece.engine.extend([
        "Cx", "Fault", "NodeDesc", "Out", "Piece", "Place", "Wiring", "stored",
    ]);
    // A `StructWire` is named with its path.
    if parameters.contains("Wire<") || result.contains("Wire<") {
        writer.piece.engine.insert("Wire");
    }
    writer.piece.text = text;
    writer.piece
}

/// Always give Rust a tuple, including the comma after a single field.
fn tuple<T: Display>(items: impl Iterator<Item = T>) -> String {
    let mut text = String::from("(");
    for item in items {
        let _ = write!(text, "{item}, ");
    }
    if text.len() > 1 {
        text.pop();
    }
    text.push(')');
    text
}

/// What is a test's own inside its ordinary code (TST-3).
#[derive(Clone, Copy)]
pub(crate) enum Inside<'a> {
    /// A statement, an `eval` or an `assert` in a loop say.
    Statement(&'a Stmt),
    /// TST-4. A comparison of two traces that is a value, as it is written and as lowering
    /// has it. Its Rust is an expression.
    Compared(&'a Expr, &'a Compared),
}

/// Writes what is a test's own, at a depth.
type Nested<'a> = dyn FnMut(Inside<'_>, usize) -> String + 'a;

/// EXPR-18. The part that a compound assignment updates (`changes`).
struct Updated {
    /// Where the value of the assignment reads it.
    at: Location,
    /// The Rust that reads it. Its indices and keys are held in temporaries.
    read: String,
}

/// TYPE-5. The defaults of fields that are being written. Each is written out inside the
/// construction that takes it, so what stands in one can double at each step
/// ([`MOST_DEFAULTS`]). All the writers of one text count together, also that of a function
/// written in place, which lowering gives apart.
#[derive(Default)]
struct Defaults {
    /// How many enclose what is written now.
    open: Cell<usize>,
    /// How many were written inside the outermost of them, with that one.
    count: Cell<usize>,
}

impl Defaults {
    /// Begins one. `false` where it is one too many, and then it has not begun.
    fn enter(&self) -> bool {
        let open = self.open.get();
        let count = if open == 0 { 1 } else { self.count.get() + 1 };
        self.count.set(count);
        let fits = count <= MOST_DEFAULTS;
        if fits {
            self.open.set(open + 1);
        }
        fits
    }

    /// Ends the one that began last.
    fn leave(&self) {
        self.open.set(self.open.get() - 1);
    }
}

struct Writer<'a> {
    lowered: &'a Lowered<'a>,
    node: Option<&'a Node>,
    bindings: &'a [hgl_lower::nodes::Local],
    result: Option<&'a Type>,
    /// ERR-5. The reads whose failure is that of the function's own result.
    propagates: Propagation,
    /// Whether the value function around gives a `result`, also for a default in it.
    gives_result: bool,
    /// The output is a window that a published value arrives in.
    arrives: bool,
    /// TIME-7. The written node manages its own timed output and exit wakes.
    inline_time: bool,
    /// END-9. A window of a duration is a part of the result, whose exits wake the node.
    exits: bool,
    /// END-4. The node takes its whole value away somewhere, so [`CLEARED`] says whether
    /// this evaluation did, and each write asks it.
    clears: bool,
    /// The text stands in the function of a test, whose failure is no `Fault`.
    testing: bool,
    nested: Option<&'a mut Nested<'a>>,
    /// Taken by the read of that part.
    updated: Option<Updated>,
    /// A cell's first value is being written, where those before it are locals.
    starting: bool,
    /// The count that it shares with the writers inside it and around it.
    defaults: Rc<Defaults>,
    /// The hook that is being written.
    within: capabilities::Within,
    /// FN-9. The text stands in a graph, whose store is that of the wiring.
    wiring: bool,
    /// FMT-9. Whether the code has the time of its cycle, as [`CYCLE`].
    cycle: Cycle,
    /// FN-7. What a hook or the body of a source gives as it leaves.
    leaves: &'static str,
    /// The module in whose crate the text stands ([`crate::homes`]).
    module: usize,
    names: &'a ProgramNames,
    locals: Vec<String>,
    /// Mutable text locals held as growable strings until read.
    buffers: std::collections::HashSet<LocalId>,
    /// FN-16. The inputs that the node is given once more, as its result can name them.
    followed: Vec<references::Followed>,
    piece: Piece,
}

impl Writer<'_> {
    /// Keep the first unsupported form by source position. The IR lists
    /// hooks, storage and checks separately.
    fn decline(&mut self, at: Location, what: impl Display) {
        self.keep_report(unsupported(at, what));
    }

    /// The same for a refusal of the catalogue ([`crate::reasons`]), with `detail` where
    /// its text has a place for it.
    fn decline_for(
        &mut self,
        at: Location,
        reason: &'static hgl_lower::reasons::Reason,
        detail: Option<&str>,
    ) {
        self.keep_report(refused(at, reason, detail));
    }

    /// The same for the report of a form.
    fn keep_report(&mut self, report: Diagnostic) {
        let at = report.primary;
        let broken = &mut self.piece.reach.broken;
        if broken.as_ref().is_none_or(|first| {
            first.primary.file == at.file && first.primary.span.start > at.span.start
        }) {
            *broken = Some(report);
        }
    }

    /// Report unsupported interface features without consulting typed bodies.
    fn refuse_interface(&mut self) {
        let node = self.node.expect("node context");
        self.refuse_cells();
        if let Some(refusal) = &node.refusal {
            let what = match refusal.reason {
                Reason::Beside => "a mixed empty and nonempty modification selector",
                Reason::Statement => "an unlowered node statement",
            };
            self.decline(refusal.at, what);
        }
    }

    /// FMT-6, FMT-8, CORE-11. Whether this is a node by which core writes the `format` of
    /// a graph. Its texts can name the time of the cycle.
    fn formats(&self) -> bool {
        let Some((module, declaration)) = self.node.map(|node| node.of.declaration) else {
            return false;
        };
        if self.names.core != Some(module) {
            return false;
        }
        let name = &self.lowered.program.modules[module].declarations[declaration].name;
        name == "format" || name.starts_with("_format_on_")
    }

    /// FN-3. The fields of the key that two equal calls share, where a setting is a text
    /// or a list. `None` where the bits of the settings are enough.
    fn shared(&self, settings: &[(LocalId, Setting)]) -> Option<String> {
        let bits = settings.iter().all(|(_, setting)| setting.is_bits());
        (!bits).then(|| {
            let mut key = String::new();
            for (local, setting) in settings {
                let _ = write!(key, "{}, ", setting.key(&self.locals[*local]));
            }
            key
        })
    }

    /// The form of a setting of the type `ty`, which is declined at `at` where it has none.
    fn setting(&mut self, ty: &Type, at: Location) -> Setting {
        setting(self.lowered.program, ty).unwrap_or_else(|| {
            self.decline(at, format_args!("the type `{ty}` of the setting"));
            Setting::NONE
        })
    }

    fn scalar(&mut self, ty: &Type, at: Location, role: &str) -> &'static str {
        scalar_type(self.lowered.program, ty).unwrap_or_else(|| {
            self.decline(at, format_args!("the type `{ty}` of the {role}"));
            "()"
        })
    }

    /// The Rust of what a connection of `ty` carries.
    fn port(&mut self, ty: &Type, at: Location, role: &str) -> String {
        port_type(self.lowered.program, ty).unwrap_or_else(|| self.scalar(ty, at, role).to_owned())
    }

    /// FN-3. Zero or one setting fits directly in Consts. A record keeps
    /// multiple settings in their signature order, and then the place of the call where
    /// the node is `placed` (`checks`).
    fn settings(
        &self,
        text: &mut String,
        settings: &[(LocalId, Setting)],
        placed: bool,
    ) -> (String, String) {
        match settings {
            [] if !placed => ("()".into(), "()".into()),
            [(local, setting)] if !placed => (setting.ty.clone(), self.locals[*local].clone()),
            several => {
                let mut fields: Vec<_> = several
                    .iter()
                    .map(|(local, setting)| format!("{}: {}", self.locals[*local], setting.ty))
                    .collect();
                if placed {
                    fields.push(format!("{}: Place", checks::CALLED));
                }
                let _ = writeln!(
                    text,
                    "    stored! {{ struct Settings {{ {} }} }}",
                    fields.join(", ")
                );
                let mut fields: Vec<_> = several
                    .iter()
                    .map(|(local, _)| self.locals[*local].as_str())
                    .collect();
                if placed {
                    fields.push(checks::CALLED);
                }
                (
                    "Settings".into(),
                    format!("Settings {{ {} }}", fields.join(", ")),
                )
            }
        }
    }

    /// TIME-3, TIME-4. The engine and lowered guards already encode wake
    /// selection. In particular a default selector may run on an input
    /// loss, so it gets no extra modification test here.
    fn handlers(&mut self) -> String {
        let node = self.node.expect("node context");
        let required: Vec<_> = node
            .inputs
            .iter()
            .filter_map(|input| (input.required == Demand::Valid).then_some(input.local))
            .collect();
        let mut text = String::new();
        if !required.is_empty() {
            let test = self.valid(&required);
            let _ = writeln!(text, "            if !({test}) {{ return Ok(()); }}");
        }
        // FN-20. At every wake, also at one where no handler runs.
        text.push_str(&self.input_checks(&required, 3));
        let Work::Handlers(handlers) = &node.work else {
            unreachable!("`sources` writes a source");
        };
        for handler in handlers {
            self.handler(handler, &required, &mut text);
        }
        text
    }

    /// END-4. Whether a handler has an `invalidate(out)` of a result that publishes whole.
    /// The engine's edit of a collection or of fixed parts bars the later write itself.
    fn clears_output(&self) -> bool {
        let node = self.node.expect("node context");
        let (Work::Handlers(handlers), Some(output)) = (&node.work, &node.output) else {
            return false;
        };
        let whole = !matches!(output.ty, Type::RollingWindow { .. })
            && self.publishes_keyed().is_none()
            && self.publishes_entries().is_none()
            && self.edited().is_none()
            && self.gives_null_keyed().is_none()
            && self.gives_null_shape().is_none();
        let mut bodies = handlers.iter().map(|handler| &handler.body.code);
        whole && bodies.any(statements::clears_whole)
    }

    /// TIME-4. Only elide checks that the node already made, in the
    /// admission test before all handlers.
    fn handler(&mut self, handler: &Handler, required: &[LocalId], text: &mut String) {
        let mut guards = Vec::new();
        for guard in &handler.guards {
            let guard = match guard {
                Guard::Valid(local) if required.contains(local) => continue,
                Guard::Valid(local) => self.valid(&[*local]),
                Guard::Modified(inputs) => self.modified(inputs),
                Guard::Holds(value) => self.value(value, 3),
                Guard::Woken(wake) => self.woken(*wake),
            };
            guards.push(guard);
        }
        if guards.is_empty() {
            let body = self.block(&handler.body.code, 4);
            let _ = writeln!(text, "            {{\n{body}            }}");
        } else {
            let guard = guards.join(" && ");
            let body = self.block(&handler.body.code, 4);
            let _ = writeln!(text, "            if {guard} {{\n{body}            }}");
        }
    }

    fn view(&self, local: LocalId) -> &str {
        if self.bindings[local].role == Role::Out {
            "temp0"
        } else {
            &self.locals[local]
        }
    }

    fn valid(&self, locals: &[LocalId]) -> String {
        self.tests(locals, "valid", " && ", "true")
    }

    fn modified(&self, locals: &[LocalId]) -> String {
        let test = self.tests(locals, "modified", " || ", "false");
        // A modification selector is a disjunction within a conjunction.
        if locals.len() > 1 {
            format!("({test})")
        } else {
            test
        }
    }

    fn tests(&self, locals: &[LocalId], method: &str, join: &str, empty: &str) -> String {
        if locals.is_empty() {
            return empty.into();
        }
        locals
            .iter()
            .map(|&local| {
                let view = self.view(local);
                // TIME-9. An input with parts is asked through each of them.
                if let Some(test) = self.null_test(local, method) {
                    test
                } else if self.bindings[local].role == Role::Out && self.edited().is_some() {
                    format!("{}::{method}(&{view}.parts())", composites::PATH)
                } else if self.composite(local).is_some() {
                    format!("{}::{method}(&{view})", composites::PATH)
                } else {
                    format!("{view}.{method}()")
                }
            })
            .collect::<Vec<_>>()
            .join(join)
    }

    /// ERR-17.3. Attach the read's place to an execution error.
    fn take(&self, value: String, code: &str, at: Location) -> String {
        let place = place(self.lowered, self.module, at);
        format!("({value}).ok_or_else(|| ::hgl_engine::Fault::new({code:?}, {place}))?")
    }
}
