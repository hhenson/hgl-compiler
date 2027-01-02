//! Writes a source of HGL (SOURCE-1) as a piece of the engine, from the stages that
//! lowering cuts its body into.
//!
//! The piece is a state machine. The engine's `Source` beside it holds the one change
//! that waits and the wake for it, and decides what a time means (SOURCE-2, SOURCE-3).
//! It asks for the next `yield`, and the machine runs from the stage it stopped at:
//!
//! ```text
//! self.temp6.resume(now, || loop {
//!     match self.temp7 {                        // the stage
//!         0 => { self.temp7 = 1; }
//!         1 => { self.temp7 = if self.at < n { 2 } else { 3 }; }
//!         2 => { self.at = ..; self.temp7 = 1; return Ok(Some(Yield::after(..))); }
//!         _ => return Ok(None),                 // the end
//!     }
//! }, |change, place| { out.write(change); Ok(()) })
//! ```
//!
//! What outlives a stage is a field of the piece, so it lies in the frame of the graph
//! and ends with it (SOURCE-4): each `state` and `cache`, each local that two stages
//! share, and where each loop is. A value that holds a list has a box of its own, which
//! is made once. No HGL name begins as these fields do (`names`).
//!
//! A source that injects `clock`, `logger` or `global_state` asks them of its run, as any
//! node does (`capabilities`). It has no timer of its own: `scheduler` and `alarm` are not
//! a source's (SOURCE-1).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use hgl_analyser::hir::{LocalId, Publication};
use hgl_analyser::{Detail, Type};
use hgl_diagnostics::Location;
use hgl_lower::Lowered;
use hgl_lower::code::{Block, Over, StatementKind, Value};
use hgl_lower::instances::Instance;
use hgl_lower::nodes::{Moment, Next, Node, Output, Stage, Stages, Why};

use super::cells::Cells;
use super::moves::{Written, computed, moves_of};
use super::repr::{BYTES, Repr};
use super::{Writer, indent};
use crate::collections::{Entries, Keyed, PATH as COLLECTIONS};
use crate::composites::{self, Shape, nullable_keyed};
use crate::graphs::Piece;
use crate::names::{Names, ProgramNames};
use crate::program::place;
use crate::roles::MOST_SETTINGS;
use crate::windows::Window;

/// The field of the piece that holds the engine's `Source`.
const SOURCE: &str = "temp6";
/// The one that says at which stage the body goes on.
const STAGE: &str = "temp7";
/// The run's `Cx` in each hook.
const CONTEXT: &str = "temp4";
/// The engine's type of a change whose positions are looked up before it is due.
const LATE: &str = "::hgl_engine::Late";
/// The number of the first field of a loop. Each loop has two.
const LOOPS: usize = 8;
/// How deep the statements of a stage stand.
const DEPTH: usize = 6;

/// What a source publishes, and what waits for its time until then.
enum Publishes {
    /// A scalar, a nullable or an `atomic`, whole.
    Value,
    /// A window of a tick count, in which the value arrives (TYPE-11).
    Arrival,
    /// The same where the value is a `Vec`. The frame keeps one in an `Option` alone.
    Listed,
    /// A struct, a tuple or a fixed list: what becomes of each part. `late` says that a
    /// `yield` computes which part that is, so that what waits can fail (TYPE-16f).
    Parts { shape: Shape, late: bool },
    /// A set, a dictionary or a growing list of scalars, whole or as a change.
    Keyed(Keyed),
    /// A dictionary whose entries have parts, in the same way.
    Entries(Entries),
}

impl Publishes {
    /// The Rust type of what waits, where a value of the result has the type `value`.
    fn waits(&self, value: &str) -> String {
        match self {
            Self::Value | Self::Arrival => value.to_owned(),
            Self::Listed => format!("::std::option::Option<{value}>"),
            Self::Parts { shape, late } => {
                let change = format!("{}::Change", shape.entry_parts());
                if *late {
                    format!("{LATE}<{change}>")
                } else {
                    change
                }
            }
            Self::Keyed(keyed) => keyed.value("Edit"),
            Self::Entries(of) => {
                let places = of.shape.places();
                format!("{COLLECTIONS}::EntriesEdit<{}, {places}>", of.key)
            }
        }
    }

    /// The statement that publishes the change `temp2` of the `yield` at `temp3` (TIME-7).
    fn publish(&self) -> String {
        let either = |edit: &str, whole: &str, change: &str| {
            format!(
                "match temp2 {{ {edit}::Whole(temp2) => temp0.{whole}(temp2, temp3)?, \
                 {edit}::Delta(temp2) => temp0.{change}(temp2, temp3)?, }}"
            )
        };
        match self {
            Self::Value => "temp0.write(temp2);".to_owned(),
            Self::Arrival => "temp0.arrive(temp2);".to_owned(),
            Self::Listed => "if let Some(temp2) = temp2 { temp0.arrive(temp2); }".to_owned(),
            Self::Parts { late: false, .. } => "temp0.publish(temp2, temp3)?;".to_owned(),
            Self::Parts { late: true, .. } => {
                "temp0.publish(temp2.take(temp3)?, temp3)?;".to_owned()
            }
            Self::Keyed(keyed) => {
                let [whole, change] = keyed.publishes();
                either(&keyed.made("Edit"), whole, change)
            }
            Self::Entries(_) => either(
                &format!("{COLLECTIONS}::EntriesEdit"),
                "replace_wholes",
                "change",
            ),
        }
    }
}

/// A loop of the body that can wait.
#[derive(Clone, Copy)]
struct Loop<'a> {
    /// What it goes through.
    over: &'a Over,
    /// The local that is that, where the loop reads it in place.
    in_place: Option<LocalId>,
    /// What each pass binds.
    binds: &'a [LocalId],
}

/// A field that the machine keeps, with its Rust type.
struct Field {
    name: String,
    ty: String,
}

/// The function that wires a source, and the piece it wires (FN-2, SOURCE-1).
pub(super) fn source(
    lowered: &Lowered<'_>,
    names: &ProgramNames,
    (node, source): (&Node, &Stages),
    instance: Option<&Instance>,
) -> Piece {
    let (module, declaration) = node.of.declaration;
    let unit = &lowered.program.modules[module];
    let declared = &unit.declarations[declaration];
    let Detail::Callable(signature) = &unit.details[declaration] else {
        unreachable!("a source has a callable signature");
    };
    let signature = instance.map_or(signature, |instance| &instance.signature);
    let home = names.home(node.of.declaration, instance);
    let mut writer = Writer {
        node: Some(node),
        ..Writer::ordinary(lowered, names, home, &node.locals)
    };
    // Blocks that stand beside each other share the scope of a stage, and a local that
    // outlives one is a field: each has a name of its own.
    let mut unique = Names::default();
    for name in &mut writer.locals {
        *name = unique.give(name);
    }
    let mut parameters = vec!["wiring: &mut Wiring".to_owned()];
    let mut settings = Vec::new();
    for &local in &node.settings {
        let at = signature.parameters[local].at;
        let setting = writer.setting(&node.locals[local].ty, at);
        parameters.push(format!("{}: {}", writer.locals[local], setting.ty));
        settings.push((local, setting));
    }
    // FN-20, ERR-17.3. The place of the call, for a check that is false.
    let placed = super::takes_its_call(node);
    if placed {
        parameters.push(format!("{}: Place", super::checks::CALLED));
    }
    let Some(output) = &node.output else {
        return Piece::left_out(node.at, "a source with no result");
    };
    if output.reference {
        return Piece::left_out(node.at, "a `ref` result");
    }
    let wired = writer.publishes(source, output, node.at);
    writer.refuse_interface();
    writer.refuse_capabilities(node, instance);
    if let Some(refusal) = source.refusal {
        let what = match refusal.why {
            Why::Within => "a `yield` in this statement",
            Why::Time => "a `yield` at a time of this type",
        };
        writer.decline(refusal.at, what);
    }
    let key = writer.shared(&settings);
    if settings.len() > MOST_SETTINGS && key.is_some() {
        writer.decline(
            node.at,
            "a source with a text or a list and more than twelve settings",
        );
    }
    if writer.piece.reach.broken.is_some() {
        return writer.piece;
    }

    let mut given = String::new();
    for (local, setting) in &settings {
        let name = &writer.locals[*local];
        let from = match (settings.len(), setting.is_bits()) {
            (1, false) if !placed => "temp1".to_owned(),
            (1, true) if !placed => "*temp1".to_owned(),
            (_, false) => format!("&temp1.{name}"),
            (_, true) => format!("temp1.{name}"),
        };
        let _ = writeln!(given, "            let {name} = {from};");
    }
    let cells = writer.cells();
    let hooks = writer.hooks(&given);
    let mut text = String::new();
    let (const_type, const_values) = writer.settings(&mut text, &settings, placed);
    let loops = loops(source);
    let fields = writer.keep(source, &loops);
    let mut stages = String::new();
    writer.leaves = "Ok(None)";
    for (number, stage) in source.stages.iter().enumerate() {
        let code = writer.stage(stage, &loops, &wired.publishes, output);
        let _ = writeln!(
            stages,
            "                    {number} => {{\n{code}                    }}"
        );
    }
    if writer.piece.reach.broken.is_some() {
        return writer.piece;
    }

    let waits = wired.publishes.waits(&wired.value);
    let mut kept = format!(" {SOURCE}: ::hgl_engine::Source<{waits}>, {STAGE}: i64,");
    let mut made = format!(" {SOURCE}: ::hgl_engine::Source::default(), {STAGE}: 0,");
    for Field { name, ty } in &fields {
        let _ = write!(kept, " {name}: {ty},");
        let _ = write!(made, " {name}: ::std::default::Default::default(),");
    }
    let Cells {
        fields: cell_fields,
        first,
        names: cell_names,
    } = &cells;
    let function = names.function((module, declaration), instance);
    let (piece_type, lint) = match instance {
        Some(_) => (format!("Node_{function}"), ", non_camel_case_types"),
        None => ("Node".to_owned(), ""),
    };
    let public = declared.exported || names.is_opened(node.of.declaration, instance);
    let visibility = if public { "pub " } else { "" };
    let parameters = parameters.join(", ");
    let (result, out) = (&wired.result, &wired.out);
    let desc = place(lowered, home, node.at);
    let name = &declared.name;
    // TIME-6. A first value can read a setting.
    let before = if first.is_empty() { "" } else { given.as_str() };
    // TIME-7. All that one evaluation writes of a result with parts is one edit.
    let edit = match &wired.publishes {
        Publishes::Parts { shape, .. } => format!(
            "            let mut temp0 = temp0.edit_parts::<{}>(temp4);\n",
            shape.leaves().len()
        ),
        _ => String::new(),
    };
    // CAP-1. The edit borrows the run, so a stage asks another view of it.
    let marks = writer.run_marks(node);
    let entry = writer.run_entry(node, CONTEXT, !edit.is_empty());
    let publish = wired.publishes.publish();
    let wires = match key {
        // FN-3. The bits of a text do not fit the key of a written node.
        Some(key) => {
            // The crate and the name in it tell one source from another.
            let path = &lowered.program.modules[home].path;
            let path = format!("source:{path}:{function}");
            format!(
                "{{ let settings_key = ({key}); wiring.value_call::<{piece_type}, _, _>\
                 ({path:?}, {const_values}, (), [], settings_key) }}"
            )
        }
        None => {
            let bits = settings
                .iter()
                .map(|(local, setting)| setting.key(&writer.locals[*local]))
                .collect::<Vec<_>>()
                .join(", ");
            format!("wiring.written::<{piece_type}, _, _>({const_values}, (), [], [{bits}])")
        }
    };
    let wires = match &wired.joined {
        Some(joined) => format!("let temp0 = {wires};\n    {joined}"),
        None => wires,
    };
    writer.piece.text = format!(
        "#[allow(unused_parens, unused_braces{lint})]
{visibility}fn {function}({parameters}) -> {result} {{
    stored! {{ struct {piece_type} {{{cell_fields}{kept} }} }}
{text}    impl Piece for {piece_type} {{
        const DESC: &'static NodeDesc = &NodeDesc {{ name: {name:?}, at: {desc} }};
        const STARTS: bool = true;
{stops}{marks}        type In = ();
        type Out = {out};
        type Consts = {const_type};

        fn init(temp1: &Self::Consts) -> Result<Self, Fault> {{
{before}{first}            Ok(Self {{{cell_names}{made} }})
        }}

        fn wakes(&mut self) -> Option<&mut ::hgl_engine::Wakes> {{ Some(self.{SOURCE}.wakes()) }}

{hooks}        fn run(
            &mut self,
            temp1: &Self::Consts,
            (): (),
            temp0: &mut Out<'_, Self::Out>,
            temp4: &mut Cx<'_>,
        ) -> Result<(), Fault> {{
{entry}{given}            let temp5 = temp4.now();
{edit}            self.{SOURCE}.resume(
                temp5,
                || loop {{ match self.{STAGE} {{
{stages}                    _ => return Ok(None),
                }} }},
                |temp2, temp3| {{ {publish} Ok(()) }},
            )
        }}
    }}

    {wires}
}}
",
        stops = if node.stop.is_some() {
            "        const STOPS: bool = true;\n"
        } else {
            ""
        },
    );
    writer.piece.engine.extend([
        "Cx", "Fault", "NodeDesc", "Out", "Piece", "Place", "Wiring", "stored",
    ]);
    // A `StructWire` is named with its path.
    if result.contains("Wire<") {
        writer.piece.engine.insert("Wire");
    }
    writer.finish()
}

/// How the graph sees the source.
struct Wired {
    publishes: Publishes,
    /// The Rust type of a whole value that waits.
    value: String,
    /// The type of the piece's output.
    out: String,
    /// That of the connection.
    result: String,
    /// What makes the connection of the node's output `temp0`, where that is another.
    joined: Option<String>,
}

impl Writer<'_> {
    /// What `source` publishes, for the result `output` at `at`.
    fn publishes(&mut self, source: &Stages, output: &Output, at: Location) -> Wired {
        let ty = &output.ty;
        if let Some(shape) = self.shape(ty) {
            if !shape.is_kept() || shape.holds_window() {
                self.decline(
                    at,
                    format_args!("the type `{ty}` of the result of a source"),
                );
            }
            let [result, made] = self.result_parts(ty, &shape, at);
            return Wired {
                value: shape.value(),
                out: format!("{}::InPlace<{}>", composites::PATH, shape.places()),
                publishes: Publishes::Parts {
                    shape,
                    late: source.stages.iter().any(looks_up),
                },
                result,
                joined: Some(format!("let temp0 = wiring.parts(temp0);\n    {made}")),
            };
        }
        if nullable_keyed(self.lowered.program, ty).is_some() {
            self.decline(
                at,
                format_args!("the type `{ty}` of the result of a source"),
            );
        }
        let wire = self.port(ty, at, "result");
        let result = format!("Wire<{wire}>");
        if let Some(window) = Window::of(self.lowered.program, ty) {
            // END-9. The engine's own node holds the arrivals of a window of a duration.
            let timed = window.timed();
            let listed = window.element.starts_with("::std::vec::Vec<");
            // The arrivals of one are an output of their own, which is no `Vec`.
            if timed && listed {
                self.decline(
                    at,
                    format_args!("the type `{ty}` of the result of a source"),
                );
            }
            return Wired {
                out: if timed { window.element.clone() } else { wire },
                publishes: match (timed, listed) {
                    (true, _) => Publishes::Value,
                    (false, true) => Publishes::Listed,
                    (false, false) => Publishes::Arrival,
                },
                result,
                joined: timed.then(|| window.held("temp0")),
                value: window.element,
            };
        }
        let publishes = if let Some(keyed) = Keyed::of(self.lowered.program, ty) {
            Publishes::Keyed(keyed)
        } else if let Some(entries) = self.entries(ty) {
            // TYPE-11. Only a written node gives arrivals to the windows in a part.
            if entries.shape.holds_window() {
                let what = format!("the type `{ty}` of the result of a source");
                self.decline(at, what);
            }
            Publishes::Entries(entries)
        } else {
            Publishes::Value
        };
        Wired {
            publishes,
            value: wire.clone(),
            out: wire,
            result,
            joined: None,
        }
    }

    /// TIME-5, SOURCE-1. `start`, which also asks for the first evaluation, and `stop`.
    /// A `return` in `start` leaves that alone.
    fn hooks(&mut self, given: &str) -> String {
        let node = self.node.expect("node context");
        let [start, stop] = [&node.start, &node.stop].map(|hook| {
            let hook = hook.as_ref()?;
            Some(self.block(&hook.code, 3))
        });
        // FN-20. The checks come before the hook's own statements.
        let checks = self.start_checks(3);
        let entry = self.run_entry(node, CONTEXT, false);
        let start = match start {
            None if checks.is_empty() => String::new(),
            start => format!("{entry}{given}{checks}{}", start.unwrap_or_default()),
        };
        let mut text = format!(
            "        fn start(&mut self, temp1: &Self::Consts, temp4: &mut Cx<'_>) -> Result<(), Fault> {{
            self.{SOURCE}.start(temp4);
{start}            Ok(())
        }}

"
        );
        if let Some(body) = stop {
            let context = if entry.is_empty() { "_" } else { CONTEXT };
            let _ = write!(
                text,
                "        fn stop(&mut self, temp1: &Self::Consts, (): (), _: ::hgl_engine::In<'_, Self::Out>, {context}: &mut Cx<'_>) -> Result<(), Fault> {{
{entry}{given}{body}            Ok(())
        }}

"
            );
        }
        text
    }

    /// SOURCE-4. The fields of the locals that outlive a stage and of the loops. From
    /// now on each such local is named as the field that it is.
    fn keep(&mut self, source: &Stages, loops: &[Loop]) -> Vec<Field> {
        let mut fields = Vec::new();
        for &local in &source.held {
            let Some((repr, ty)) = self.local_form(&self.bindings[local].ty) else {
                // The statement that binds it says why it is not written.
                continue;
            };
            // Such a value of a pass is read where the loop has it (`read_in_place`).
            if !in_frame(repr.as_ref()) && loops.iter().any(|of| of.binds.contains(&local)) {
                continue;
            }
            let name = self.locals[local].clone();
            if in_frame(repr.as_ref()) {
                self.locals[local] = format!("self.{name}");
                fields.push(Field { name, ty });
            } else {
                self.locals[local] = format!("(*self.{name})");
                let ty = format!("::std::boxed::Box<{ty}>");
                fields.push(Field { name, ty });
            }
        }
        for (nth, of) in loops.iter().enumerate() {
            let [first, second] = loop_fields(nth);
            self.read_in_place(source, nth, of);
            let ty = match of.over {
                Over::Range { .. } => "i64".to_owned(),
                Over::Values { value, .. } => match self.repr(&value.ty) {
                    Some(repr @ (Repr::Elements(_) | Repr::Members(_) | Repr::Entries(..))) => {
                        format!("::std::boxed::Box<{}>", repr.text())
                    }
                    _ => {
                        let what = format!("a loop over a value of the type `{}`", value.ty);
                        self.decline(value.at, what);
                        continue;
                    }
                },
            };
            if of.in_place.is_none() {
                fields.push(Field { name: first, ty });
            }
            fields.push(Field {
                name: second,
                ty: "i64".to_owned(),
            });
        }
        fields
    }

    /// CTRL-17. What the loop `nth`, which is `of`, goes through, by its Rust place.
    fn sequence(&self, nth: usize, of: &Loop) -> String {
        match of.in_place {
            Some(local) => self.locals[local].clone(),
            None => format!("self.{}", loop_fields(nth)[0]),
        }
    }

    /// A pass of the loop `nth` can bind a list, or another value that the frame does not
    /// hold as it is. Names each by its place in the sequence, so that no pass copies one.
    /// The loop has moved on by one by then. An outer loop comes first, as an inner one can
    /// go through what it binds.
    fn read_in_place(&mut self, source: &Stages, nth: usize, of: &Loop) {
        let Over::Values { value, .. } = of.over else {
            return;
        };
        let parts: &[&str] = match self.repr(&value.ty) {
            Some(Repr::Entries(..)) => &[".0", ".1"],
            _ => &[""],
        };
        let sequence = self.sequence(nth, of);
        let [_, next] = loop_fields(nth);
        for (&local, part) in of.binds.iter().zip(parts) {
            let form = self.local_form(&self.bindings[local].ty);
            if source.held.contains(&local)
                && form.is_some_and(|(repr, _)| !in_frame(repr.as_ref()))
            {
                self.locals[local] = format!("{sequence}[(self.{next} - 1) as usize]{part}");
            }
        }
    }

    /// The statements of a stage, and how the machine goes on after them.
    fn stage(
        &mut self,
        stage: &Stage,
        loops: &[Loop],
        publishes: &Publishes,
        output: &Output,
    ) -> String {
        let tab = indent(DEPTH);
        let mut text = String::new();
        for statement in &stage.code.statements {
            match &statement.kind {
                StatementKind::Let { local, value, .. } if self.is_field(*local) => {
                    let Some((repr, _)) = self.local_form(&self.bindings[*local].ty) else {
                        unreachable!("a field has a form");
                    };
                    let from = self.fitted(value, repr.as_ref(), DEPTH);
                    let _ = writeln!(text, "{tab}{} = {from};", self.locals[*local]);
                }
                _ => {
                    let statements = vec![statement.clone()];
                    text.push_str(&self.block(&Block { statements }, DEPTH));
                }
            }
        }
        match &stage.next {
            Next::End => {
                let _ = writeln!(text, "{tab}return Ok(None);");
            }
            Next::Go(stage) => {
                let _ = writeln!(text, "{tab}self.{STAGE} = {stage};");
            }
            Next::Choose {
                cond,
                then,
                otherwise,
            } => {
                let cond = self.value(cond, DEPTH);
                let _ = writeln!(
                    text,
                    "{tab}self.{STAGE} = if {cond} {{ {then} }} else {{ {otherwise} }};"
                );
            }
            Next::Yield {
                moment,
                time,
                publication,
                change,
                at,
                then,
            } => {
                let made = match moment {
                    Moment::After => "after",
                    Moment::At => "at",
                };
                // SOURCE-2. Rust evaluates the time, and then the change.
                let time = self.value(time, DEPTH);
                let change = self.change((change, *publication), publishes, output);
                let site = place(self.lowered, self.module, *at);
                let _ = writeln!(
                    text,
                    "{tab}self.{STAGE} = {then};\n\
                     {tab}return Ok(Some(::hgl_engine::Yield::{made}(({time}).micros(), {change}, {site})));"
                );
            }
            Next::Enter {
                nth,
                over,
                in_place,
                pass,
            } => {
                let [first, second] = loop_fields(*nth);
                match over {
                    // CTRL-17. The `let` stays as it is, so nothing is copied.
                    _ if in_place.is_some() => {
                        let _ = writeln!(text, "{tab}self.{second} = 0;");
                    }
                    Over::Range { from, to } => {
                        let from = self.value(from, DEPTH);
                        let to = self.value(to, DEPTH);
                        let _ = writeln!(
                            text,
                            "{tab}self.{first} = {from};\n{tab}self.{second} = {to};"
                        );
                    }
                    Over::Values { value, .. } => {
                        let values = self.value(value, DEPTH);
                        let _ = writeln!(
                            text,
                            "{tab}*self.{first} = {values};\n{tab}self.{second} = 0;"
                        );
                    }
                }
                let _ = writeln!(text, "{tab}self.{STAGE} = {pass};");
            }
            Next::Pass {
                nth, body, after, ..
            } => text.push_str(&self.pass((*nth, &loops[*nth]), *body, *after)),
        }
        text
    }

    /// CTRL-12, CTRL-17. Takes the next of what the loop `nth` goes through, which is
    /// `of`, or goes on at the stage `after`. Only what lies in the frame is copied.
    fn pass(&mut self, (nth, of): (usize, &Loop), body: usize, after: usize) -> String {
        let tab = indent(DEPTH);
        let [first, second] = loop_fields(nth);
        let out = format!("self.{STAGE} = {after}; continue;");
        let mut text = String::new();
        let (at, next, taken) = match of.over {
            Over::Range { from, .. } => {
                let _ = writeln!(text, "{tab}if self.{first} >= self.{second} {{ {out} }}");
                let taken = vec![(format!("self.{first}"), Repr::Scalar("i64"))];
                (from.at, first, taken)
            }
            Over::Values { value, .. } => {
                let held = self.sequence(nth, of);
                let _ = writeln!(
                    text,
                    "{tab}if self.{second} as usize >= {held}.len() {{ {out} }}"
                );
                let entry = format!("{held}[self.{second} as usize]");
                let taken = match self.repr(&value.ty) {
                    Some(Repr::Elements(of) | Repr::Members(of)) => {
                        vec![(format!("{entry}.clone()"), *of)]
                    }
                    Some(Repr::Entries(key, held)) => vec![
                        (format!("{entry}.0.clone()"), *key),
                        (format!("{entry}.1.clone()"), *held),
                    ],
                    // The field of the loop is declined already.
                    _ => return String::new(),
                };
                (value.at, second, taken)
            }
        };
        if taken.len() != of.binds.len() {
            self.decline(at, "an unsupported collection loop binding");
            return String::new();
        }
        for (&local, (from, repr)) in of.binds.iter().zip(taken) {
            // One that no stage reads is not kept.
            if !self.is_field(local) {
                continue;
            }
            if self.repr(&self.bindings[local].ty).as_ref() != Some(&repr) {
                let ty = &self.bindings[local].ty;
                self.decline(
                    at,
                    format_args!("a loop that binds a value of the type `{ty}`"),
                );
                return String::new();
            }
            if in_frame(Some(&repr)) {
                let _ = writeln!(text, "{tab}{} = {from};", self.locals[local]);
            }
        }
        let _ = writeln!(text, "{tab}self.{next} += 1;\n{tab}self.{STAGE} = {body};");
        text
    }

    /// TIME-7. What waits for the time of a `yield`, from the value `value` of it.
    fn change(
        &mut self,
        (value, publication): (&Value, Publication),
        publishes: &Publishes,
        output: &Output,
    ) -> String {
        let delta = publication.is_delta();
        match publishes {
            Publishes::Parts { shape, late: false } => self.entry_change(shape, value, true, DEPTH),
            // SOURCE-2, SOURCE-3, TYPE-16f. The positions are evaluated now. One that the
            // type does not have fails the write, if its time comes.
            Publishes::Parts { shape, late: true } => {
                let same = matches!(&value.ty, Type::Delta(of)
                    if self.shape(of).as_ref() == Some(shape));
                let change = match moves_of(value).filter(|_| same) {
                    Some(moves) => self.moves(moves, shape, value, Written::Later, DEPTH),
                    None => format!("Ok({})", self.entry_change(shape, value, true, DEPTH)),
                };
                format!("{LATE}::new({change})")
            }
            Publishes::Keyed(keyed) => {
                let (form, repr) = if delta {
                    ("Delta", Repr::Delta(*keyed))
                } else {
                    ("Whole", Repr::whole(*keyed))
                };
                let from = self.fitted(value, Some(&repr), DEPTH);
                let from = match keyed.sequence() {
                    made if !delta && !made.is_empty() => format!("({from}){made}"),
                    _ => from,
                };
                format!("{}::{form}({from})", keyed.made("Edit"))
            }
            Publishes::Entries(entries) => {
                let of = match &value.ty {
                    Type::Delta(of) => &**of,
                    ty => ty,
                };
                if self.entries(of).as_ref() != Some(entries) {
                    let what = format!("a value of the type `{}` in this place", value.ty);
                    return self.missing(value.at, what);
                }
                let from = self.value(value, DEPTH);
                let from = self.to_engine(&value.ty, from);
                let form = if delta { "Delta" } else { "Whole" };
                format!("{COLLECTIONS}::EntriesEdit::{form}({from})")
            }
            Publishes::Value | Publishes::Arrival | Publishes::Listed => {
                let expected = match &output.ty {
                    _ if self.publishes_parts() => Some(Repr::Composite),
                    Type::RollingWindow { value, .. } => self.repr(value),
                    ty => self.repr(ty),
                };
                let value = self.fitted(value, expected.as_ref(), DEPTH);
                if matches!(publishes, Publishes::Listed) {
                    format!("Some({value})")
                } else {
                    value
                }
            }
        }
    }

    /// Whether [`keep`](Self::keep) made a field of `local`.
    fn is_field(&self, local: LocalId) -> bool {
        let name = &self.locals[local];
        name.starts_with("self.") || name.starts_with("(*self.")
    }
}

/// Whether `stage` ends in a `yield` of a change that computes a position or a field.
fn looks_up(stage: &Stage) -> bool {
    let Next::Yield { change, .. } = &stage.next else {
        return false;
    };
    moves_of(change).is_some_and(|moves| moves.iter().any(|part| computed(part).is_some()))
}

/// The loops of the body, by their numbers.
fn loops(source: &Stages) -> Vec<Loop<'_>> {
    let mut loops = BTreeMap::new();
    for stage in &source.stages {
        if let Next::Enter {
            nth,
            over,
            in_place,
            pass,
        } = &stage.next
            && let Next::Pass { binds, .. } = &source.stages[*pass].next
        {
            let (in_place, binds) = (*in_place, binds.as_slice());
            loops.insert(
                *nth,
                Loop {
                    over,
                    in_place,
                    binds,
                },
            );
        }
    }
    loops.into_values().collect()
}

/// The two fields of the loop `nth`: the next number and the bound of a range, or the
/// values and the place of the next one.
fn loop_fields(nth: usize) -> [String; 2] {
    [0, 1].map(|field| format!("temp{}", LOOPS + 2 * nth + field))
}

/// Whether a local of the form `repr` lies in the frame as it is. The engine keeps no
/// `Vec` there but behind a pointer.
fn in_frame(repr: Option<&Repr>) -> bool {
    match repr {
        Some(Repr::Scalar(ty)) => *ty != BYTES,
        Some(Repr::Optional(of) | Repr::Published(of)) => {
            matches!(**of, Repr::Scalar(_)) && in_frame(Some(of))
        }
        Some(Repr::Composite) => true,
        _ => false,
    }
}
