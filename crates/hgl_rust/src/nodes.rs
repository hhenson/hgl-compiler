//! Writes a node of scalars, windows, collections and composites from lowering's interface
//! and executable handlers.
//! The Rust engine wakes the piece using its passive mask. The piece tests
//! admission, then runs each handler in the order supplied by lowering.

use std::fmt::{Display, Write as _};

use hgl_analyser::hir::{LocalId, Stmt};
use hgl_analyser::{Detail, Injectable, Type};
use hgl_diagnostics::Location;
use hgl_lower::Lowered;
use hgl_lower::instances::Instance;
use hgl_lower::nodes::{Demand, Guard, Handler, Kept, Node, Reason, Role, Work};

use crate::composites::{self, Shape, port_type};
use crate::graphs::{Piece, STR, indent, scalar_type, unsupported};
use crate::names::{self, ProgramNames};
use crate::program::place;
use crate::windows::Window;

mod changes;
mod entries;
mod format;
mod functions;
mod keyed;
mod lists;
mod ordinary;
mod parts;
mod repr;
mod sources;
mod texts;
mod values;
pub(crate) use format::{CYCLE, Cycle};
pub(crate) use functions::{Code, boolean_equality, constant, expression, function, test_code};
pub(crate) use texts::{OUTPUT, stream};

/// The most settings that a key of a shared call holds, where one is a text.
const KEYED_SETTINGS: usize = 12;

/// FN-12. The Rust type a value function expects for an ordinary argument.
pub(crate) fn ordinary_type(program: &hgl_analyser::Program, ty: &Type) -> Option<String> {
    repr::Repr::of(program, ty).map(|repr| repr.text())
}

/// The local of a node's `run` that says whether the evaluation invalidated the result.
const CLEARED: &str = "temp7";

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
    let mut writer = Writer {
        lowered,
        node: Some(node),
        module,
        names,
        bindings: &node.locals,
        buffers: Default::default(),
        dictionaries: Default::default(),
        indexed: Default::default(),
        result: None,
        arrives: false,
        inline_time: false,
        clears: false,
        testing: false,
        nested: None,
        updated: None,
        starting: false,
        cycle: Cycle::None,
        leaves: "Ok(())",
        locals: names::locals(node.locals.iter().map(|local| local.name.as_str())),
        piece: Piece::default(),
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
        let ty = writer.scalar(&node.locals[local].ty, parameter.at, "setting");
        let name = &writer.locals[local];
        parameters[local] = format!("{name}: {ty}");
        settings.push((local, ty));
    }
    let key = writer.shared(&settings);
    if key.is_some() && settings.len() > KEYED_SETTINGS {
        writer.decline(
            node.at,
            "a node with a text among more than twelve settings",
        );
    }
    for (slot, input) in node.inputs.iter().enumerate() {
        let parameter = &signature.parameters[input.local];
        let name = &parameter.name;
        if input.reference {
            writer.decline(parameter.at, format_args!("the `ref` input `{name}`"));
        }
        if input.switched {
            writer.decline(parameter.at, format_args!("the switched input `{name}`"));
        }
        if !input.reads.is_empty() {
            writer.decline(
                parameter.at,
                format_args!("the reader conversion of `{name}`"),
            );
        }
        // The engine implements Inputs for tuples of up to twelve ports.
        if slot >= 12 {
            writer.decline(parameter.at, "a node with more than twelve inputs");
        } else if !input.active && !input.switched {
            passive |= 1 << slot;
        }
        let port = writer.input(input, parameter.at, &format!("input `{name}`"));
        let name = &writer.locals[input.local];
        parameters[input.local] = format!("{name}: {}", port.parameter);
        if let Some(wires) = port.apart {
            let _ = writeln!(apart, "    let {name} = {wires};");
        }
        endpoints.extend(port.endpoints);
        inputs.push(port.ty);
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
            || matches!(node.output.as_ref().map(|out| &out.ty), Some(Type::RollingWindow {value, ..}) if scalar_type(value).is_none()));
    // What gives the connection of a result that has parts, from its output.
    let mut joined = None;
    let (output, result, sink, end) = match &node.output {
        Some(output) if output.reference => return Piece::left_out(node.at, "a `ref` result"),
        Some(output) if let Some(shape) = Shape::of(lowered.program, &output.ty) => {
            let [wire, made] = writer.result_parts(&output.ty, &shape, node.at);
            joined = Some(made);
            let places = format!("{}::InPlace<{}>", composites::PATH, shape.places());
            (places, format!(" -> {wire}"), "", "")
        }
        Some(output) => {
            let wire = writer.port(&output.ty, node.at, "result");
            // END-9. The arrivals of a window of a duration are the output of
            // this node, and the engine's own beside it holds them.
            let output = match &window {
                Some(window) if window.timed() && !inline_time => window.element.to_owned(),
                _ => wire.clone(),
            };
            (output, format!(" -> Wire<{wire}>"), "", "")
        }
        None => (
            "()".to_owned(),
            String::new(),
            "        const SINK: bool = true;\n",
            ";",
        ),
    };
    if writer.piece.reach.broken.is_some() {
        return writer.piece;
    }

    writer.inline_time = inline_time;
    if writer.formats() {
        writer.cycle = Cycle::Given;
    }
    writer.arrives = window.as_ref().is_some_and(|window| !window.timed());
    writer.refuse_interface();
    writer.refuse_hooks();
    writer.clears = writer.clears_output();
    let body = writer.handlers();
    let edited = writer.edited();
    // FMT-9. Only a text that asks for it reads the time.
    let timed = writer.cycle == Cycle::Read;
    let context = if edited.is_some() || timed {
        "temp2"
    } else {
        "_"
    };
    let mut cells = writer.cells();
    let mut wakes = "";
    let mut expire = String::new();
    if inline_time {
        cells.fields.push_str(" temp6: ::hgl_engine::Wakes,");
        cells.names.push_str(" temp6: ::hgl_engine::Wakes::new(),");
        wakes = "        fn wakes(&mut self) -> Option<&mut ::hgl_engine::Wakes> { Some(&mut self.temp6) }\n";
        // TIME-3, END-9. An exit alone skips the handlers. A simultaneous loss
        // wakes them even though the withdrawn input no longer reports modified.
        let active = node
            .inputs
            .iter()
            .filter(|input| input.active)
            .map(|input| {
                let view = writer.view(input.local);
                format!("{}::Seen::changed(&{view})", composites::PATH)
            })
            .collect::<Vec<_>>()
            .join(" || ");
        let active = if active.is_empty() { "false" } else { &active };
        let _ = writeln!(
            expire,
            "            if self.temp6.delivered() {{ temp0.update_window(None, &mut self.temp6); if !({active}) {{ return Ok(()); }} }}"
        );
    }
    if writer.piece.reach.broken.is_some() {
        return writer.piece;
    }

    let mut text = String::new();
    let public = declared.exported || names::writes_text(names.core, module, declared);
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
    let (const_type, const_values) = writer.settings(&mut text, &settings);
    let input_types = tuple(inputs.into_iter());
    let input_names = tuple(node.inputs.iter().map(|input| &writer.locals[input.local]));
    let desc = place(lowered, module, node.at);
    let name = &declared.name;
    let mut given = String::new();
    for &(local, ty) in &settings {
        let name = &writer.locals[local];
        let from = if settings.len() == 1 && ty == STR {
            "temp1".to_owned()
        } else if settings.len() == 1 {
            "*temp1".to_owned()
        } else {
            format!("temp1.{name}")
        };
        let clone = if ty == STR { ".clone()" } else { "" };
        let _ = writeln!(given, "            let {name} = {from}{clone};");
    }
    let start = writer.start(&given);
    // TIME-6. A first value can read a setting.
    let (consts, set) = if cells.first.is_empty() {
        ("_", "")
    } else {
        ("temp1", given.as_str())
    };
    let Cells { first, names, .. } = &cells;
    let _ = write!(
        text,
        "    impl Piece for {piece_type} {{
        const DESC: &'static NodeDesc = &NodeDesc {{ name: {name:?}, at: {desc} }};
        const PASSIVE: u64 = {passive:#b};
{sink}        type In = {input_types};
        type Out = {output};
        type Consts = {const_type};

        fn init({consts}: &Self::Consts) -> Result<Self, Fault> {{
{set}{first}            Ok(Self {{{names}}})
        }}

{start}{wakes}        fn run(
            &mut self,
            temp1: &Self::Consts,
            {input_names}: <Self::In as ::hgl_engine::Inputs>::Views<'_>,
            temp0: &mut Out<'_, Self::Out>,
            {context}: &mut Cx<'_>,
        ) -> Result<(), Fault> {{
"
    );
    text.push_str(&expire);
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
    if let Some(shape) = edited {
        let leaves = shape.leaves().len();
        let _ = writeln!(
            text,
            "            let mut temp0 = temp0.edit_parts::<{leaves}>(temp2);"
        );
    }
    text.push_str(&body);
    let mut wired = if let Some(key) = key {
        // The function is told apart by its name, of which a crate has one.
        format!(
            "{{ let settings_key = ({key}); wiring.value_call::<{piece_type}, _, _>(concat!(module_path!(), \"::{function}\"), {const_values}, {input_names}, [{endpoints}], settings_key) }}"
        )
    } else {
        let bits = settings.iter().map(|&(local, _)| {
            let name = &writer.locals[local];
            format!("Wiring::setting_bits({name})")
        });
        let bits = bits.collect::<Vec<_>>().join(", ");
        format!(
            "wiring.written::<{piece_type}, _, _>({const_values}, {input_names}, [{endpoints}], [{bits}])"
        )
    };
    if let Some(window) = window.filter(|w| w.timed() && !inline_time) {
        wired = format!("let temp0 = {wired};\n    {}", window.held("temp0"));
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

/// Writes a statement of a test that stands inside an ordinary one, an `eval` or an
/// `assert` in a loop say, at a depth.
type Nested<'a> = dyn FnMut(&Stmt, usize) -> String + 'a;

/// EXPR-18. The part that a compound assignment updates (`changes`).
struct Updated {
    /// Where the value of the assignment reads it.
    at: Location,
    /// The Rust that reads it. Its indices and keys are held in temporaries.
    read: String,
}

/// The Rust of a node's `state` and `cache` cells, the fields of its piece.
#[derive(Default)]
struct Cells {
    /// Each with its type.
    fields: String,
    /// The statements that bind the first value of each, in written order.
    first: String,
    /// The names that these bind.
    names: String,
}

struct Writer<'a> {
    lowered: &'a Lowered<'a>,
    node: Option<&'a Node>,
    bindings: &'a [hgl_lower::nodes::Local],
    result: Option<&'a Type>,
    /// The output is a window that a published value arrives in.
    arrives: bool,
    /// TIME-7. The written node manages its own timed output and exit wakes.
    inline_time: bool,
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
    /// FMT-9. Whether the code has the time of its cycle, as [`CYCLE`].
    cycle: Cycle,
    /// FN-7. What a hook or the body of a source gives as it leaves.
    leaves: &'static str,
    module: usize,
    names: &'a ProgramNames,
    locals: Vec<String>,
    /// Mutable text locals held as growable strings until read.
    buffers: std::collections::HashSet<LocalId>,
    /// Ordinary dictionary parameters that cannot change (FN-15).
    dictionaries: std::collections::HashSet<LocalId>,
    /// Those for which the body requests an index, in declaration order.
    indexed: std::collections::BTreeSet<LocalId>,
    piece: Piece,
}

impl Writer<'_> {
    /// Keep the first unsupported form by source position. The IR lists
    /// hooks, storage and checks separately.
    fn decline(&mut self, at: Location, what: impl Display) {
        let broken = &mut self.piece.reach.broken;
        if broken.as_ref().is_none_or(|first| {
            first.primary.file == at.file && first.primary.span.start > at.span.start
        }) {
            *broken = Some(unsupported(at, what));
        }
    }

    /// Report unsupported interface features without consulting typed bodies.
    fn refuse_interface(&mut self) {
        let node = self.node.expect("node context");
        for cell in &node.cells {
            if cell.initial.is_some() && scalar_type(&cell.ty).is_some() {
                continue;
            }
            let kind = match cell.kept {
                Kept::State => "state",
                Kept::Cache => "cache",
            };
            self.decline(
                cell.at,
                format_args!("the `{kind}` cell `{}`", self.bindings[cell.local].name),
            );
        }
        // FMT-6, CAP-3. The `format` of a graph gives its clock to the text alone.
        let formats = self.formats();
        let declined = |kind: Injectable| !(formats && kind == Injectable::Clock);
        for supplied in node.injected.iter().filter(|of| declined(of.kind)) {
            let form = if node.timer.is_some_and(|(_, local)| local == supplied.local) {
                "timer"
            } else {
                "capability"
            };
            self.decline(
                supplied.at,
                format_args!("the {form} `{}`", self.bindings[supplied.local].name),
            );
        }
        for check in &node.checks {
            self.decline(check.line.at, "an `expect` check");
        }
        if let Some(refusal) = &node.refusal {
            let what = match refusal.reason {
                Reason::Beside => "a mixed empty and nonempty modification selector",
                Reason::Statement => "an unlowered node statement",
            };
            self.decline(refusal.at, what);
        }
    }

    /// FMT-6, FMT-8, CORE-11. Whether this is a node by which core writes the `format` of
    /// a graph. What it injects and its `start` hook are written for it alone so far.
    fn formats(&self) -> bool {
        let Some(node) = self.node.filter(|_| self.names.core == Some(self.module)) else {
            return false;
        };
        let (module, declaration) = node.of.declaration;
        let name = &self.lowered.program.modules[module].declarations[declaration].name;
        name.starts_with("_format_on_")
    }

    /// TIME-5, FMT-8. The `start` hook of such a node, which checks a setting. Empty
    /// where there is none.
    fn start(&mut self, given: &str) -> String {
        let node = self.node.expect("node context");
        let Some(start) = node.start.as_ref().filter(|_| self.formats()) else {
            return String::new();
        };
        let body = self.block(&start.code, 3);
        format!(
            "        const STARTS: bool = true;\n\n        \
             fn start(&mut self, temp1: &Self::Consts, _: &mut Cx<'_>) -> Result<(), Fault> {{\n\
             {given}{body}            Ok(())\n        }}\n\n"
        )
    }

    /// FN-3. The fields of the key that two equal calls share, where a setting is a text.
    /// `None` where the bits of the settings are enough.
    fn shared(&self, settings: &[(LocalId, &str)]) -> Option<String> {
        settings.iter().any(|(_, ty)| *ty == STR).then(|| {
            let mut key = String::new();
            for &(local, ty) in settings {
                let name = &self.locals[local];
                let _ = match ty {
                    STR => write!(key, "{name}.clone(), "),
                    _ => write!(key, "Wiring::setting_bits({name}), "),
                };
            }
            key
        })
    }

    /// The hooks that only a source has so far (`sources`).
    fn refuse_hooks(&mut self) {
        let node = self.node.expect("node context");
        if let Some(start) = &node.start
            && !self.formats()
        {
            self.decline(start.source.at, "a `start` hook");
        }
        if let Some(stop) = &node.stop {
            self.decline(stop.source.at, "a `stop` hook");
        }
    }

    /// TIME-5, TIME-6: each cell is a field of the piece, which the engine makes at
    /// every start of the node. A first value can read the cells before it.
    fn cells(&mut self) -> Cells {
        let mut cells = Cells::default();
        self.starting = true;
        for cell in &self.node.expect("node context").cells {
            let (Some(ty), Some(first)) = (scalar_type(&cell.ty), &cell.initial) else {
                continue;
            };
            let from = self.value(first, 3);
            let name = &self.locals[cell.local];
            let _ = write!(cells.fields, " {name}: {ty},");
            let _ = write!(cells.names, " {name},");
            let _ = writeln!(cells.first, "            let {name}: {ty} = {from};");
        }
        self.starting = false;
        for text in [&mut cells.fields, &mut cells.names] {
            if !text.is_empty() {
                text.push(' ');
            }
        }
        cells
    }

    /// What names the ordinary value `local`: a cell is a field of the piece.
    fn name(&self, local: LocalId) -> String {
        let name = &self.locals[local];
        if self.bindings[local].role == Role::Cell && !self.starting {
            format!("self.{name}")
        } else {
            name.clone()
        }
    }

    fn scalar(&mut self, ty: &Type, at: Location, role: &str) -> &'static str {
        scalar_type(ty).unwrap_or_else(|| {
            self.decline(at, format_args!("the type `{ty}` of the {role}"));
            "()"
        })
    }

    /// The Rust of what a connection of `ty` carries.
    fn port(&mut self, ty: &Type, at: Location, role: &str) -> String {
        port_type(self.lowered.program, ty).unwrap_or_else(|| self.scalar(ty, at, role).to_owned())
    }

    /// FN-3. Zero or one setting fits directly in Consts. A record keeps
    /// multiple settings in their signature order.
    fn settings(&self, text: &mut String, settings: &[(LocalId, &str)]) -> (String, String) {
        match settings {
            [] => ("()".into(), "()".into()),
            [(local, ty)] => ((*ty).into(), self.locals[*local].clone()),
            several => {
                let fields: Vec<_> = several
                    .iter()
                    .map(|&(local, ty)| format!("{}: {ty}", self.locals[local]))
                    .collect();
                let _ = writeln!(
                    text,
                    "    stored! {{ struct Settings {{ {} }} }}",
                    fields.join(", ")
                );
                let fields: Vec<_> = several
                    .iter()
                    .map(|&(local, _)| self.locals[local].as_str())
                    .collect();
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
            && self.edited().is_none();
        let mut bodies = handlers.iter().map(|handler| &handler.body.code);
        whole && bodies.any(values::clears_whole)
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
                Guard::Woken(_) => {
                    self.decline(handler.body.source.at, "a timer wake");
                    continue;
                }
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
                if self.bindings[local].role == Role::Out && self.edited().is_some() {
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
