//! Puts the pieces of a program into its crates. Part of the hgl-rust
//! transpiler.
//!
//! ```text
//! Lowered --[pieces]--> Piece for each declaration and test
//!         --[blocked]--> those that can be written --[krate, main]--> files
//! ```
//!
//! Rust compiles no call of a function that is not there. So a function is
//! written only where all that it reaches is, and a test is
//! [`blocked`](crate::Test::blocked) by the first form that it needs
//! ([`hgl_lower::pieces::blocked`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::time::Duration;

use hgl_analyser::instance_set::{GenericArg, TypeKey};
use hgl_analyser::{DeclarationKind, Detail, Module, Phase, Role, Type};
use hgl_diagnostics::{Diagnostic, Diagnostics, Location};
use hgl_lower::Lowered;
use hgl_lower::instances::Instance;
use hgl_lower::pieces::{Found, Reach, Used, blocked};
use hgl_lower::services::BodyId;

use crate::graphs::{Piece, Writer, refused, uncarried, unsupported};
use crate::names::{Names, ProgramNames, writes_text};
use crate::nodes;
use crate::runtime::{ENGINE, TEST_HOST, VALUE_RULES};
use crate::{Crate, File, Output, PROGRAM, Test, directory};

/// What starts each generated file.
const HEADER: &str = "#![forbid(unsafe_code)]\n";

/// What a program may write and `rustc` warns of: a name in another case
/// (LEX-1), a function, a parameter or a `let` that nothing uses, and what
/// follows a `return`.
const ALLOWED: &str = "#![allow(\n    dead_code,\n    non_snake_case,\n    unreachable_code,\n    \
                       unused_assignments,\n    unused_mut,\n    unused_variables\n)]\n";

/// How a fault of the arithmetic becomes a failure of the operation at `at`, in a
/// crate that has such an operation.
pub(crate) const FAILED: &str = "
/// The execution failure of an operation at `at` (NUM-2, NUM-3).
fn failed(fault: hgl_value_rules::Fault, at: Place) -> Fault {
    Fault::new(fault.code(), at)
}
";

/// The pieces of one module.
pub(crate) struct Pieces {
    /// One for each declaration, in their order.
    pub(crate) declarations: Vec<Piece>,
    /// Concrete functions, by declaration and GEN-2 suffix.
    instances: Vec<BTreeMap<String, Piece>>,
    /// One for each named test, in their order.
    pub(crate) tests: Vec<TestPiece>,
}

impl Pieces {
    /// Every function written or declined, in declaration order.
    pub(crate) fn functions(&self) -> impl Iterator<Item = &Piece> {
        self.declarations
            .iter()
            .zip(&self.instances)
            .flat_map(|(declared, instances)| std::iter::once(declared).chain(instances.values()))
    }

    /// Every piece: the functions, and then the tests.
    fn each(&self) -> impl Iterator<Item = &Piece> {
        self.functions()
            .chain(self.tests.iter().map(|test| &test.piece))
    }

    /// The same, in the same order.
    fn each_mut(&mut self) -> impl Iterator<Item = &mut Piece> {
        let instances = self.instances.iter_mut();
        self.declarations
            .iter_mut()
            .zip(instances)
            .flat_map(|(declared, instances)| {
                std::iter::once(declared).chain(instances.values_mut())
            })
            .chain(self.tests.iter_mut().map(|test| &mut test.piece))
    }

    fn function(&self, declaration: usize, suffix: Option<&str>) -> Option<&Piece> {
        match suffix {
            Some(suffix) => self.instances.get(declaration)?.get(suffix),
            None => self.declarations.get(declaration),
        }
    }
}

/// A test as it is written.
pub(crate) struct TestPiece {
    /// The name of its function, in the crate's module `tests`.
    pub(crate) function: String,
    pub(crate) piece: Piece,
    /// Where each of its statements starts.
    pub(crate) statements: Vec<Location>,
}

/// Writes the program, and reports to `diagnostics` each form that is not
/// written. One in a function of core is reported where it is called (UNIT-11).
pub(crate) fn output(lowered: &Lowered, diagnostics: &mut Diagnostics) -> Output {
    let mut output = Output::default();
    let mut runs = Vec::new();
    write_view(lowered, 0, diagnostics, &mut output, &mut runs);
    for (index, view) in lowered.other_applications.iter().enumerate() {
        let mut local = Diagnostics::new();
        write_view(view, index + 1, &mut local, &mut output, &mut runs);
        for report in local.as_slice() {
            if !diagnostics.as_slice().contains(report) {
                diagnostics.emit(report.clone());
            }
        }
    }
    if !lowered.other_applications.is_empty() {
        // UNIT-14, TST-15: stable module order in both the inventory
        // and the host's list of qualified test names.
        output.tests.sort_by(|a, b| a.module.cmp(&b.module));
        runs.sort_by(|a, b| a.0.split("::").next().cmp(&b.0.split("::").next()));
    }
    if !runs.is_empty() {
        let (file, made) = main(&runs);
        output.files.push(file);
        output.crates.push(made);
    }
    output
}

/// UNIT-14, TST-1: each application's tests use its own crates. Register
/// the modules' tests only once in the common test host.
fn write_view(
    lowered: &Lowered,
    view: usize,
    diagnostics: &mut Diagnostics,
    output: &mut Output,
    runs: &mut Vec<(String, String, String)>,
) {
    let program = lowered.program;
    let mut names = ProgramNames::of(lowered);
    if view != 0 || !lowered.other_applications.is_empty() {
        for name in &mut names.crates {
            *name = format!("view{view}_{name}");
        }
    }
    let core = names.core;
    let mut written: Vec<Pieces> = (0..program.modules.len())
        .map(|module| pieces(lowered, &names, module))
        .collect();
    if view != 0 {
        for (unit, pieces) in program.modules.iter().zip(&mut written) {
            if !unit.application {
                pieces.tests.clear();
            }
        }
    }
    decline_cycles(&mut written);
    decline_core_calls(&mut written);
    let function = |(module, declaration, suffix): &Used| {
        written[*module].function(*declaration, suffix.as_deref())
    };
    let mut found = Found::new();
    let mut blocked = |piece: &Piece| blocked_by(&written, &mut found, &piece.reach);

    let mut core_uses = BTreeSet::new();
    let mut pending = Vec::new();
    // SDOC-9, TST-14: the program holds core's tests only where core's source was given.
    // They are cases of the run then, and core that the compiler supplies has none.
    let mut core_tests: Vec<&TestPiece> = Vec::new();
    for (index, (module, made)) in program.modules.iter().zip(&written).enumerate() {
        let own = made.each().filter(|piece| !piece.of_core);
        for broken in own.filter_map(|piece| piece.reach.broken.as_ref()) {
            diagnostics.emit(broken.clone());
        }
        // UNIT-14: its functions are written as a module's are.
        if let Some(run) = &module.run_body {
            diagnostics.emit(unsupported(run.at, "an application's run statement"));
        }
        let clear: Vec<&Piece> = made
            .functions()
            .filter(|_| core != Some(index))
            .filter(|piece| !piece.text.is_empty() && blocked(piece).is_none())
            .collect();
        let reasons: Vec<_> = made.tests.iter().map(|test| blocked(&test.piece)).collect();
        let runnable: Vec<&TestPiece> = made
            .tests
            .iter()
            .zip(&reasons)
            .filter_map(|(test, reason)| reason.is_none().then_some(test))
            .collect();
        for piece in clear
            .iter()
            .copied()
            .chain(runnable.iter().map(|test| &test.piece))
        {
            pending.extend(piece.reach.uses.iter().filter(|used| Some(used.0) == core));
        }
        if core == Some(index) {
            // Its crate is written once, when all that reaches it is known.
            core_tests = runnable;
        } else if !clear.is_empty() || !runnable.is_empty() {
            let (file, made) = krate(lowered, &names, index, &clear, &runnable);
            output.files.push(file);
            output.crates.push(made);
        }
        for ((test, made), reason) in module.tests.iter().zip(&made.tests).zip(reasons) {
            let test = described(module, test, reason, &made.statements);
            if test.blocked.is_none() {
                runs.push((
                    test.identity(),
                    names.crates[index].clone(),
                    made.function.clone(),
                ));
            }
            output.tests.push(test);
        }
    }
    // UNIT-11: core contributes only the functions reached by emitted code, its own
    // tests among it.
    while let Some(used) = pending.pop() {
        if core_uses.insert(used)
            && let Some(piece) = function(used)
        {
            pending.extend(piece.reach.uses.iter().filter(|used| Some(used.0) == core));
        }
    }
    if let Some(core) = core
        && (!core_uses.is_empty() || !core_tests.is_empty())
    {
        let functions: Vec<_> = core_uses.into_iter().filter_map(function).collect();
        let (file, made) = krate(lowered, &names, core, &functions, &core_tests);
        output.files.push(file);
        output.crates.push(made);
    }
}

/// UNIT-11. Attach a core refusal at the user call before propagating it
/// to other functions and tests. Unused core pieces have no such call. A test of core
/// and what it declares call core as a user does ([`Piece::of_core`]), and what a test
/// declares keeps its own place.
fn decline_core_calls(written: &mut [Pieces]) {
    let mut found = Found::new();
    let mut refused = BTreeMap::new();
    for piece in written.iter().flat_map(Pieces::each) {
        if piece.of_core || piece.reach.broken.is_some() {
            continue;
        }
        for (used, _) in &piece.core_calls {
            let (module, declaration, suffix) = used;
            let called = written[*module].function(*declaration, suffix.as_deref());
            if refused.contains_key(used) || called.is_some_and(|called| !called.of_core) {
                continue;
            }
            let reach = Reach {
                uses: [used.clone()].into(),
                ..Reach::default()
            };
            if let Some(reason) = blocked_by(written, &mut found, &reach) {
                refused.insert(used.clone(), reason);
            }
        }
    }
    let own = written.iter_mut().flat_map(Pieces::each_mut);
    for piece in own.filter(|piece| !piece.of_core && piece.reach.broken.is_none()) {
        piece.reach.broken = piece.core_calls.iter().find_map(|(used, at)| {
            let mut reason = refused.get(used)?.clone();
            reason.primary = *at;
            Some(reason)
        });
    }
}

/// What is said of a call that would make two crates use each other.
const BACK: &str = "a specialization that calls back into a crate that uses its own";

/// The first form that `reach` needs and that is not written, of the pieces `written`.
fn blocked_by(written: &[Pieces], found: &mut Found, reach: &Reach) -> Option<Diagnostic> {
    let reached = |(module, declaration, suffix): &Used| {
        let piece = written[*module].function(*declaration, suffix.as_deref());
        piece.map(|piece| &piece.reach).into_iter().collect()
    };
    blocked(reached, found, reach)
}

/// Declines each piece with a call that would make two crates use each other, which Cargo
/// does not take. Only the calls to modules that are not imported can
/// ([`Piece::unimported`]).
///
/// Each piece with one is held back at first, and then they are admitted in turn, those
/// first that call no other held back. One stays declined where the crates of what can then
/// be written use each other. So a piece that is left out, for this or for any other
/// reason, counts for nothing, and the order is the same each time.
fn decline_cycles(written: &mut [Pieces]) {
    let mut waiting = Vec::new();
    for (module, made) in written.iter_mut().enumerate() {
        for (nth, piece) in made.each_mut().enumerate() {
            if piece.reach.broken.is_none()
                && let Some((_, at)) = piece.unimported.first()
            {
                piece.reach.broken = Some(unsupported(*at, BACK));
                waiting.push((module, nth));
            }
        }
    }
    while !waiting.is_empty() {
        let mut found = Found::new();
        let ready = waiting.iter().position(|&(module, nth)| {
            let uses = written[module]
                .each()
                .nth(nth)
                .map(|piece| &piece.reach.uses);
            let reach = Reach {
                broken: None,
                uses: uses.cloned().unwrap_or_default(),
            };
            blocked_by(written, &mut found, &reach).is_none()
        });
        // None is ready where some call each other, or a form that is not written.
        let (module, nth) = waiting.remove(ready.unwrap_or(0));
        let admitted = |written: &mut [Pieces], broken| {
            let piece = written[module].each_mut().nth(nth);
            piece.expect("a piece held back").reach.broken = broken;
        };
        admitted(written, None);
        if let Some(uses) = circle(written) {
            let piece = written[module].each().nth(nth);
            let mut calls = piece.into_iter().flat_map(|piece| &piece.unimported);
            let first = calls.clone().next();
            let back = calls.find(|(of, _)| leads(&uses, *of, module)).or(first);
            let (_, at) = back.expect("a piece held back has such a call");
            admitted(written, Some(unsupported(*at, BACK)));
        }
    }
}

/// The crates that each crate uses, by the pieces that can be written, where two of them
/// use each other by a call to a module that is not imported.
fn circle(written: &[Pieces]) -> Option<Vec<BTreeSet<usize>>> {
    let mut found = Found::new();
    let mut uses = vec![BTreeSet::new(); written.len()];
    let mut calls = Vec::new();
    for (module, made) in written.iter().enumerate() {
        for piece in made.each() {
            if blocked_by(written, &mut found, &piece.reach).is_some() {
                continue;
            }
            let used = piece.reach.uses.iter().map(|(used, _, _)| *used);
            uses[module].extend(used.filter(|used| *used != module));
            calls.extend(piece.unimported.iter().map(|(of, _)| (*of, module)));
        }
    }
    let circular = calls.iter().any(|&(of, module)| leads(&uses, of, module));
    circular.then_some(uses)
}

/// Whether the crate `from` uses the crate `to`, itself or through others.
fn leads(uses: &[BTreeSet<usize>], from: usize, to: usize) -> bool {
    let mut seen = BTreeSet::new();
    let mut waiting = vec![from];
    while let Some(next) = waiting.pop() {
        if next == to {
            return true;
        }
        if seen.insert(next) {
            waiting.extend(&uses[next]);
        }
    }
    false
}

/// `test` of `module` for the driver.
fn described(
    module: &Module,
    test: &hgl_analyser::Test,
    blocked: Option<Diagnostic>,
    statements: &[Location],
) -> Test {
    Test {
        module: module.path.clone(),
        name: test.name.clone(),
        integration: test.integration,
        // A duration literal is never negative (LEX-7).
        timeout: test
            .timeout
            .map(|micros| Duration::from_micros(micros.unsigned_abs())),
        blocked,
        statements: statements.to_vec(),
    }
}

/// Every piece of module `module`, those that are left out among them.
pub(crate) fn pieces(lowered: &Lowered, names: &ProgramNames, module: usize) -> Pieces {
    let unit = &lowered.program.modules[module];
    let declarations = 0..unit.declarations.len();
    let mut functions = Names::default();
    let tests = unit.tests.iter().enumerate().map(|(index, test)| {
        // A documentation example is named by words (SDOC-9).
        let function = if test.documentation_example {
            functions.give(&format!("example_{index}"))
        } else {
            functions.give(&test.name)
        };
        written_test(lowered, names, (module, index), function)
    });
    let mut made = Pieces {
        declarations: declarations
            .clone()
            .map(|declaration| declared(lowered, names, (module, declaration), None))
            .collect(),
        instances: declarations
            .map(|declaration| {
                lowered
                    .instances
                    .declared(module, declaration)
                    .iter()
                    .filter(|_| {
                        matches!(
                            unit.declarations[declaration].kind,
                            DeclarationKind::Function(_)
                                | DeclarationKind::Implementation(Role::Value, _)
                        ) || writes_text(names.core, module, &unit.declarations[declaration])
                    })
                    .map(|instance| {
                        let piece = declared(lowered, names, (module, declaration), Some(instance));
                        (instance.suffix.clone(), piece)
                    })
                    .collect()
            })
            .collect(),
        tests: tests.collect(),
    };
    if names.core == Some(module) {
        let declared = made.declarations.iter_mut().zip(&mut made.instances);
        for (written, (piece, instances)) in unit.declarations.iter().zip(declared) {
            for piece in std::iter::once(piece).chain(instances.values_mut()) {
                piece.of_core = !written.test_only;
            }
        }
    }
    made
}

/// The piece of one declaration: the function of a graph or a node.
fn declared(
    lowered: &Lowered,
    names: &ProgramNames,
    (module, declaration): (usize, usize),
    instance: Option<&Instance>,
) -> Piece {
    let unit = &lowered.program.modules[module];
    let written = &unit.declarations[declaration];
    let named = |kind: &str| Piece::left_out(written.at, format!("the {kind} `{}`", written.name));
    // MESH-1. The ask reports the unsupported operation. TYPE-7 and
    // UNIT-13. Member indices and simple constants are written at their uses.
    if matches!(written.kind, DeclarationKind::Mesh | DeclarationKind::Enum)
        || (written.kind == DeclarationKind::Constant
            && hgl_lower::code::Constant::simple_initializer(lowered.program, module, declaration))
    {
        return Piece::default();
    }
    if matches!(
        written.kind,
        DeclarationKind::Function(Role::Value) | DeclarationKind::Implementation(Role::Value, _)
    ) {
        let suffix = instance.map(|i| i.suffix.as_str());
        if let Some(function) = lowered.functions.get((module, declaration), suffix) {
            return nodes::function(lowered, names, function, instance);
        }
        if instance.is_none()
            && lowered
                .instances
                .instanced(lowered.program, module, declaration)
        {
            return Piece::default();
        }
        return named("value function");
    }
    // UNIT-13. The value of a computed constant is that of a function.
    if written.kind == DeclarationKind::Constant
        && let Some(constant) = lowered.constants.get((module, declaration), None)
    {
        return nodes::constant(lowered, names, constant);
    }
    let phase = match (written.kind, unit.phases[declaration]) {
        (DeclarationKind::Function(Role::Temporal), Some(phase @ (Phase::Node | Phase::Graph))) => {
            phase
        }
        // GEN-5. A graph calls the candidate that was selected for it as it does a function.
        (_, Some(phase @ (Phase::Node | Phase::Graph)))
            if writes_text(names.core, module, written) =>
        {
            phase
        }
        // TIME-9a: a struct is no Rust type here. Its connections name it. One that only
        // value code can hold is written there, and declined where a connection has it.
        (DeclarationKind::Struct, _) => {
            let held = nodes::holds_struct(lowered.program, (module, declaration));
            return match uncarried(lowered.program, (module, declaration)).filter(|_| !held) {
                None => Piece::default(),
                Some(what) => Piece::left_out(written.at, what),
            };
        }
        (kind, _) => return named(&kind.describe()),
    };
    let Detail::Callable(signature) = &unit.details[declaration] else {
        return named("temporal function");
    };
    if let Some(instance) = instance {
        // GEN-2: only the engine's scalar types can specialize a Rust
        // function here. A program type could require a reverse crate dependency.
        let key = instance.key();
        let types = key.generics.iter().flat_map(|generic| match generic {
            GenericArg::Type(ty) => std::slice::from_ref(ty),
            GenericArg::Pack(pack) => &pack.types,
            _ => &[],
        });
        let arguments = key.pack_entries.iter().flatten().map(|(_, _, ty)| ty);
        if let Some(ty) = types
            .chain(arguments)
            .filter_map(TypeKey::whole)
            .find(|ty| {
                !matches!(
                    *ty,
                    "i64"
                        | "f64"
                        | "bool"
                        | "str"
                        | "date"
                        | "time"
                        | "duration"
                        | "datetime"
                        | "civil_datetime"
                )
            })
        {
            return Piece::left_out(
                written.at,
                format!("the type `{ty}` in an instance of `{}`", written.name),
            );
        }
        if !key.functions.is_empty() {
            return named("function specialized with a callable argument");
        }
        if let Some(at) = instance.pack_use {
            return Piece::left_out(at, "a read of a pack as a whole");
        }
    } else if !signature.generics.is_empty() {
        // GEN-2: only its concrete instances have functions.
        return Piece::default();
    }
    if phase == Phase::Node {
        // FN-20: a check that did not specialize still blocks the node.
        if instance.is_some_and(|instance| instance.expectations.is_none())
            && let Some(line) = unit.expectations[declaration].lines.first()
        {
            return Piece::left_out(line.at, "an `expect` line");
        }
        let suffix = instance.map(|instance| instance.suffix.as_str());
        return match lowered
            .nodes
            .declared((module, declaration), suffix)
            .first()
        {
            Some(node) => nodes::write(lowered, names, node, instance),
            None => named("node"),
        };
    }
    let id = instance.map_or(BodyId::Declared((module, declaration)), |instance| {
        BodyId::Instance(instance.position())
    });
    match lowered.graphs.body(id) {
        Some(Ok(graph)) => {
            let writer = Writer::new(lowered, names, module);
            let mut piece = writer.graph(declaration, instance, graph);
            if piece.reach.broken.is_none()
                && let Some((at, what)) = names.designations.refused(id)
            {
                piece.reach.broken = Some(unsupported(at, what));
            }
            piece
        }
        Some(Err(unwritten)) => Piece::broken(refused(unwritten.at, unwritten.reason, None)),
        None if instance.is_some() => named("graph instance"),
        None => {
            // FN-8, FN-17, FN-19: a pack or a callable can require a separate
            // body for each call even on a declaration with no generics.
            for parameter in &signature.parameters {
                let kind = if parameter.pack.is_some() {
                    "pack parameter"
                } else if matches!(parameter.ty, Type::Function(_)) {
                    "callable parameter"
                } else {
                    continue;
                };
                return Piece::left_out(
                    parameter.at,
                    format!("the {kind} `{}` of `{}`", parameter.name, written.name),
                );
            }
            if lowered
                .instances
                .instanced(lowered.program, module, declaration)
            {
                named("specialized function")
            } else {
                named("graph declaration")
            }
        }
    }
}

/// TST-3: one key per top-level statement, as on hgraph. The runs in a
/// raises block share its key, including in the record (ERR-1).
fn written_test(
    lowered: &Lowered,
    names: &ProgramNames,
    (module, index): (usize, usize),
    function: String,
) -> TestPiece {
    let Some(plan) = lowered.runs.test(module, index) else {
        let at = lowered.program.modules[module].tests[index].at;
        return TestPiece {
            function,
            piece: Piece::left_out(at, "a test without a lowered body"),
            statements: Vec::new(),
        };
    };
    TestPiece {
        piece: Writer::new(lowered, names, module).test(index, plan, &function),
        function,
        statements: plan.statements.clone(),
    }
}

/// The Rust of a place in the module: `crate::at(LINE)` in its first file, for
/// which the crate has that function, and in full in another part (UNIT-1).
pub(crate) fn place(lowered: &Lowered, module: usize, at: Location) -> String {
    let line = lowered.program.line_of(at).unwrap_or_default();
    // UNIT-7. A default may come from a different module.
    if lowered.program.modules[module]
        .files
        .first()
        .is_some_and(|file| file.file == at.file)
    {
        format!("crate::at({line})")
    } else {
        let name = lowered
            .program
            .source(at.file)
            .map_or("", |source| source.name());
        let name = file_name(name);
        format!("::hgl_engine::Place {{ file: {name:?}, line: {line} }}")
    }
}

/// The name of a module's file, with no directory: the generated code, and what
/// a failure says, are the same wherever the program lies.
fn file_name(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// The crate of module `module`, of the pieces that can be written.
pub(crate) fn krate(
    lowered: &Lowered,
    names: &ProgramNames,
    module: usize,
    functions: &[&Piece],
    tests: &[&TestPiece],
) -> (File, Crate) {
    let pieces = || {
        let tests = tests.iter().map(|test| &test.piece);
        functions.iter().copied().chain(tests)
    };
    let engine: BTreeSet<&str> = pieces().flat_map(|piece| &piece.engine).copied().collect();
    let mut uses: BTreeSet<String> = pieces()
        .flat_map(|piece| &piece.reach.uses)
        .filter(|(used, _, _)| *used != module)
        .map(|(used, _, _)| names.crates[*used].clone())
        .collect();
    // LEX-1, UNIT-2: a dependency named `Result` hides the prelude type.
    // Import the type where lifted nodes need it. Calls to the
    // other module still start with the absolute path `::Result::`.
    let shadows_result = uses.contains("Result");
    let mut text = format!(
        "{HEADER}{ALLOWED}//! Module `{}`. Written by the hgl compiler. Do not edit.\n",
        lowered.program.modules[module].path
    );
    // Writing to a `String` cannot fail.
    match engine.iter().copied().collect::<Vec<_>>().as_slice() {
        [] => {}
        [one] => {
            let _ = write!(text, "\nuse hgl_engine::{one};\n");
        }
        many => {
            let _ = write!(text, "\nuse hgl_engine::{{{}}};\n", many.join(", "));
        }
    }
    if shadows_result && engine.contains("Piece") {
        text.push_str("use std::result::Result;\n");
    }
    if engine.contains("Place") {
        let _ = write!(
            text,
            "\nconst FILE: &str = {:?};\n\nconst fn at(line: u32) -> Place {{\n    \
             Place {{ file: FILE, line }}\n}}\n",
            file_name(
                lowered
                    .program
                    .source(lowered.program.modules[module].files[0].file)
                    .map_or("", |source| source.name())
            )
        );
    }
    if pieces().any(|piece| piece.fails) {
        text.push_str(FAILED);
    }
    for piece in functions {
        let _ = write!(text, "\n{}", piece.text);
    }
    if !tests.is_empty() {
        // TST-4. An assertion is an expression in a closure, with no function of its own
        // to carry this.
        if tests
            .iter()
            .any(|test| test.piece.text.contains("test.check("))
        {
            text.push_str("\n#[allow(unused_parens, unused_braces)]");
        }
        text.push_str("\npub mod tests {\n    use hgl_test_host::{Running, TestResult};\n");
        for test in tests {
            let _ = write!(text, "\n{}", test.piece.text);
        }
        text.push_str("}\n");
    }
    uses.insert(ENGINE.name.to_string());
    if pieces().any(|piece| piece.rules || piece.fails || piece.text.contains("hgl_value_rules::"))
    {
        uses.insert(VALUE_RULES.name.to_string());
    }
    if !tests.is_empty() {
        uses.insert(TEST_HOST.name.to_string());
    }
    let made = Crate {
        name: names.crates[module].clone(),
        uses: uses.into_iter().collect(),
    };
    let path = format!("{}/src/lib.rs", made.directory());
    (File { path, text }, made)
}

/// The `main` that runs `tests`: the identity of each, its module and its
/// function.
pub(crate) fn main(tests: &[(String, String, String)]) -> (File, Crate) {
    let mut text = format!(
        "{HEADER}//! The program's tests. Written by the hgl compiler. Do not edit.\n\n\
         use hgl_test_host::Test;\n\n\
         fn main() -> std::process::ExitCode {{\n    hgl_test_host::main(&[\n"
    );
    let mut uses = BTreeSet::from([TEST_HOST.name.to_string()]);
    for (identity, krate, function) in tests {
        let _ = write!(
            text,
            "        Test {{\n            name: {identity:?},\n            \
             body: ::{krate}::tests::{function},\n        }},\n"
        );
        uses.insert(krate.clone());
    }
    text.push_str("    ])\n}\n");
    let file = File {
        path: format!("{}/src/main.rs", directory(PROGRAM)),
        text,
    };
    let made = Crate {
        name: PROGRAM.to_string(),
        uses: uses.into_iter().collect(),
    };
    (file, made)
}
