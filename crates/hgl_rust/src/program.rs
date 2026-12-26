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

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::time::Duration;

use hgl_analyser::{DeclarationKind, Detail, Module, Phase, Role, Type};
use hgl_diagnostics::{Diagnostic, Diagnostics, Location};
use hgl_lower::Lowered;
use hgl_lower::pieces::{Found, Used, blocked};
use hgl_lower::runs::bare_refusal;
use hgl_lower::services::BodyId;

use crate::graphs::{Piece, Writer, refusal, unsupported};
use crate::names::{Names, ProgramNames};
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
#[derive(Default)]
pub(crate) struct Pieces {
    /// One for each declaration, in their order.
    pub(crate) declarations: Vec<Piece>,
    /// One for each named test, in their order.
    pub(crate) tests: Vec<TestPiece>,
}

/// A test as it is written.
pub(crate) struct TestPiece {
    /// The name of its function, in the crate's module `tests`.
    pub(crate) function: String,
    pub(crate) piece: Piece,
    /// Where each of its statements starts.
    pub(crate) statements: Vec<Location>,
}

/// Writes the program, and reports to `diagnostics` each form of a module but
/// core's that is not written.
pub(crate) fn output(lowered: &Lowered, diagnostics: &mut Diagnostics) -> Output {
    let program = lowered.program;
    let core = program.core();
    let names = ProgramNames::of(program);
    let written: Vec<Pieces> = (0..program.modules.len())
        .map(|module| {
            if core == Some(module) {
                Pieces::default()
            } else {
                pieces(lowered, &names, module)
            }
        })
        .collect();
    let reached = |(module, declaration, _): &Used| {
        let piece = written[*module].declarations.get(*declaration);
        piece.map(|piece| &piece.reach).into_iter().collect()
    };
    let mut found = Found::new();
    let mut blocked = |piece: &Piece| blocked(reached, &mut found, &piece.reach);

    let mut output = Output::default();
    let mut runs = Vec::new();
    for (index, (module, made)) in program.modules.iter().zip(&written).enumerate() {
        if core == Some(index) {
            continue;
        }
        let own = made.declarations.iter();
        let own = own.chain(made.tests.iter().map(|test| &test.piece));
        for broken in own.filter_map(|piece| piece.reach.broken.as_ref()) {
            diagnostics.emit(broken.clone());
        }
        // UNIT-14: its functions are written as a module's are.
        if let Some(run) = &module.run_body {
            diagnostics.emit(unsupported(run.at, "an application's run statement"));
        }
        let clear = made.declarations.iter();
        let clear: Vec<&Piece> = clear.filter(|piece| blocked(piece).is_none()).collect();
        let reasons: Vec<_> = made.tests.iter().map(|test| blocked(&test.piece)).collect();
        let runnable: Vec<&TestPiece> = made
            .tests
            .iter()
            .zip(&reasons)
            .filter_map(|(test, reason)| reason.is_none().then_some(test))
            .collect();
        if !clear.is_empty() || !runnable.is_empty() {
            let (file, made) = krate(lowered, &names, index, &clear, &runnable);
            output.files.push(file);
            output.crates.push(made);
        }
        for ((test, made), reason) in module.tests.iter().zip(&made.tests).zip(reasons) {
            let test = described(module, test, reason, &made.statements);
            if test.blocked.is_none() {
                runs.push((test.identity(), index, made.function.as_str()));
            }
            output.tests.push(test);
        }
    }
    if !runs.is_empty() {
        let (file, made) = main(&names, &runs);
        output.files.push(file);
        output.crates.push(made);
    }
    output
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
    Pieces {
        declarations: declarations
            .map(|declaration| declared(lowered, names, module, declaration))
            .collect(),
        tests: tests.collect(),
    }
}

/// The piece of one declaration: the function of a graph. Every other one is
/// left out, by its kind and name.
fn declared(lowered: &Lowered, names: &ProgramNames, module: usize, declaration: usize) -> Piece {
    let unit = &lowered.program.modules[module];
    let written = &unit.declarations[declaration];
    let named = |kind: &str| Piece::left_out(written.at, format!("the {kind} `{}`", written.name));
    match (written.kind, unit.phases[declaration]) {
        (DeclarationKind::Function(Role::Temporal), Some(Phase::Node)) => return named("node"),
        (DeclarationKind::Function(Role::Temporal), Some(Phase::Graph)) => {}
        (kind, _) => return named(&kind.describe()),
    }
    let graph = lowered.graphs.body(BodyId::Declared((module, declaration)));
    let Detail::Callable(signature) = &unit.details[declaration] else {
        return named("graph");
    };
    match graph {
        Some(Ok(graph)) => Writer::new(lowered, names, module).graph(declaration, signature, graph),
        Some(Err(unwritten)) => Piece::left_out(unwritten.at, refusal(unwritten.reason, None)),
        // GEN-2: its body is lowered for each instance (slice R2.7).
        None if !signature.generics.is_empty() => named("generic function"),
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

/// One test: the runs of its bare `eval`s, one after another (TST-3).
fn written_test(
    lowered: &Lowered,
    names: &ProgramNames,
    (module, index): (usize, usize),
    function: String,
) -> TestPiece {
    let mut test = Piece::default();
    let mut statements = Vec::new();
    match lowered.runs.bare(lowered.program, module, index) {
        Err(at) => {
            test = Piece::left_out(at, bare_refusal(lowered.program, module, index, at));
        }
        Ok(planned) => {
            for (at, plan) in planned {
                statements.push(*at);
                let made = match plan {
                    // ERR-1, TST-3: two statements on one line need distinct
                    // keys. The driver maps each number back to its location.
                    Ok(plan) => {
                        Writer::new(lowered, names, module).eval(index, plan, statements.len())
                    }
                    Err(unwritten) => Piece::left_out(
                        unwritten.at,
                        refusal(unwritten.reason, unwritten.parameter.as_deref()),
                    ),
                };
                test.text.push_str(&made.text);
                test.reach.uses.extend(made.reach.uses);
                test.reach.broken = test.reach.broken.or(made.reach.broken);
            }
        }
    }
    test.text = format!(
        "    pub fn {function}(test: &mut Running<'_>) -> Result<(), Failures> {{\n{}        \
         Ok(())\n    }}\n",
        test.text
    );
    TestPiece {
        function,
        piece: test,
        statements,
    }
}

/// The Rust of a place in the module: `crate::at(LINE)` in its first file, for
/// which the crate has that function, and in full in another part (UNIT-1).
pub(crate) fn place(lowered: &Lowered, module: usize, at: Location) -> String {
    let line = lowered.program.line_of(at).unwrap_or_default();
    let mut files = lowered.program.modules[module].files.iter();
    let file = files.position(|file| file.file == at.file).unwrap_or(0);
    if file == 0 {
        format!("crate::at({line})")
    } else {
        let name = file_name(lowered, module, file);
        format!("::hgl_engine::Place {{ file: {name:?}, line: {line} }}")
    }
}

/// The name of a module's file, with no directory: the generated code, and what
/// a failure says, are the same wherever the program lies.
fn file_name<'a>(lowered: &Lowered<'a>, module: usize, file: usize) -> &'a str {
    let program = lowered.program;
    let source = program.source(program.modules[module].files[file].file);
    let name = source.map_or("", |source| source.name());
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
    // Import the type where lifted nodes and tests need it. Calls to the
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
            file_name(lowered, module, 0)
        );
    }
    if pieces().any(|piece| piece.fails) {
        text.push_str(FAILED);
    }
    for piece in functions {
        let _ = write!(text, "\n{}", piece.text);
    }
    if !tests.is_empty() {
        text.push_str(
            "\npub mod tests {\n    use hgl_engine::Failures;\n    use hgl_test_host::Running;\n",
        );
        if shadows_result {
            text.push_str("    use std::result::Result;\n");
        }
        for test in tests {
            let _ = write!(text, "\n{}", test.piece.text);
        }
        text.push_str("}\n");
    }
    uses.insert(ENGINE.name.to_string());
    if pieces().any(|piece| piece.rules || piece.fails) {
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
pub(crate) fn main(names: &ProgramNames, tests: &[(String, usize, &str)]) -> (File, Crate) {
    let mut text = format!(
        "{HEADER}//! The program's tests. Written by the hgl compiler. Do not edit.\n\n\
         use hgl_test_host::Test;\n\n\
         fn main() -> std::process::ExitCode {{\n    hgl_test_host::main(&[\n"
    );
    let mut uses = BTreeSet::from([TEST_HOST.name.to_string()]);
    for (identity, module, function) in tests {
        let krate = &names.crates[*module];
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
