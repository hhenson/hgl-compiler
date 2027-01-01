//! Real analysed programs for tests of the facts lowering exposes to targets.

use hgl_analyser::core_base::{read_core, supply_core};
use hgl_analyser::hir::{Body, Cell, Expr, Stmt};
use hgl_analyser::{
    CORE_FILES, Detail, Kept, Module, ParsedFile, Program, Signature, Type, analyse_with,
};
use hgl_diagnostics::{Diagnostics, render};
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, Limits, parse};
use hgl_source::SourceMap;

use crate::instances::CallableLimits;
use crate::runs::{Given, Trace};
use crate::selection::{Site, Step};
use crate::wire::{Builder, Lifted, Run, Unwritten, Wired};

mod check;
mod conditions;
mod copies;
mod dispatch;
mod equality;
mod facts;
mod flow;
mod golden;
mod graph_bodies;
mod growth;
mod instances;
mod meshes;
mod nodes;
mod reasons;
mod runs;
mod selection;
mod service_bodies;
mod service_plans;
mod service_timing;
mod services;
mod simple;
mod sinks;
mod sources;
mod store;
mod types;
mod writes;

/// Analyse the fixtures with the pinned prelude, as the compiler does.
///
/// Every file's CRLF pairs are made `\n` first (a lone CR stays). Core's files
/// come from the `spec/hgl_core` submodule, which this repository's
/// `.gitattributes` does not reach, so a Windows checkout may hold them with
/// CRLF. LEX-15 counts a CRLF as one line break, so line numbers hold, but the
/// goldens keep byte offsets into those files and each CRLF would shift every
/// later offset by a byte (#2044). Only such a checkout reads core in each
/// case: the others share one parse of it, as the compiler does (UNIT-11).
pub(super) fn program(files: &[(&str, &str)]) -> Program {
    analysed(files).1
}

/// UNIT-14: the applications `p` and `q`, which give one constant of the module
/// `lib` two values. So each has a view of the program of its own, `p`'s first.
fn two_applications() -> Program {
    let lib = "module lib\nexport operator o(x: i64) -> i64\nexport const base: i64 = o(3)\n";
    let app = |name: &str, by: i64| {
        format!(
            "application {name}\nuse lib::{{o, base}}\nimpl const fn o(x: i64) -> i64 => x * {by}\nfn g() -> i64 => base\neval g()\n"
        )
    };
    let (p, q) = (app("p", 1), app("q", 7));
    program(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &q)])
}

/// [`program`], with its sources.
fn analysed(files: &[(&str, &str)]) -> (SourceMap, Program) {
    analysed_with(files, true)
}

/// [`program`], given without core.
fn program_without_core(files: &[(&str, &str)]) -> Program {
    analysed_with(files, false).1
}

/// Core resolved once for the programs of these tests (UNIT-11).
static KEPT: Kept = Kept::new();

fn analysed_with(files: &[(&str, &str)], core: bool) -> (SourceMap, Program) {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut parsed = Vec::new();
    for &(name, text) in files {
        let text = text.replace("\r\n", "\n");
        let file = sources.add(name, text).expect("a distinct fixture path");
        let tokens = lex(&sources, file, &mut diagnostics);
        literal::validate_literals(&sources, file, &tokens, &mut diagnostics);
        let tree = parse(
            &sources,
            file,
            &tokens,
            Entry::SourceFile,
            Limits::default(),
            &mut diagnostics,
        );
        parsed.push(ParsedFile::new(file, &tree).with_source(sources.file(file).clone()));
    }
    let supplied = if !core {
        Ok(Vec::new())
    } else if CORE_FILES.iter().any(|(_, text)| text.contains("\r\n")) {
        let core = CORE_FILES.map(|(name, text)| (name, text.replace("\r\n", "\n")));
        let core = core.each_ref().map(|(name, text)| (*name, text.as_str()));
        read_core(&core, &mut sources, &mut diagnostics)
    } else {
        supply_core(&mut sources, &mut diagnostics)
    };
    parsed.extend(supplied.expect("core fits in the map"));
    let program = analyse_with(&parsed, &KEPT, &mut diagnostics);
    assert!(
        !diagnostics.has_errors(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    (sources, program)
}

/// What `work` gives on a thread with the stack that `hgl` analyses and lowers
/// on under the default limits (`hgl_analyser::stack_size`). It is for a test
/// of deep source: a test's own thread has 2 MiB, which an unoptimised build
/// can use up well within those limits (#4500).
///
/// The counts of [`crate::work`] are kept for each thread, so `work` does both
/// what is counted and the reading of the count.
fn on_sized_stack<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    // `thread::scope` lets the thread borrow what `work` reads.
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .stack_size(hgl_analyser::stack_size(Limits::default()))
            .spawn_scoped(scope, work)
            .expect("a thread starts");
        // A failed assertion carries on here, as if there had been no thread.
        worker
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

/// The instances `program` asks for, as the analyser's
/// monomorphisation pass makes them under `limits` (GEN-2, FN-17), named
/// for a target. The pass reports nothing for a fixture that checks.
pub(super) fn typed(program: &Program, limits: CallableLimits) -> crate::instances::Instances {
    let mut diagnostics = Diagnostics::new();
    let made = hgl_analyser::monomorphise(program, limits, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    crate::instances::Instances::of(program, made)
}

/// The passes a graph's returning loops may be written out as (CTRL-5).
const PASSES: usize = 128;

/// Limits that no small fixture reaches (GEN-2).
pub(super) const LIMITS: CallableLimits = CallableLimits {
    size: 128,
    total: usize::MAX,
    depth: 16,
    growth: 16,
};

/// What `map` makes of each cell of the trace that the first `eval` of the first
/// test of the module `m` in `source` gives its first input. `map` takes the
/// program and the type that the trace has too.
fn each_cell<T>(source: &str, map: impl Fn(&Program, &Type, &Cell) -> T) -> Vec<T> {
    let program = program(&[("m.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let module = program.module_index("m").unwrap();
    let test = lowered.runs.test(module, 0).unwrap();
    let planned = lowered.runs.eval(module, 0, test.statements[0]).unwrap();
    let Given::Replayed(replayed) = &planned.as_ref().unwrap().given[0] else {
        panic!("a trace")
    };
    let Trace::Cells(cells) = &replayed.trace else {
        panic!("a trace written out")
    };
    let cells = cells.iter();
    cells
        .map(|cell| map(&program, &replayed.ty, cell))
        .collect()
}

/// `expr`, a value of the graph `site` is in, as a run of its own.
fn value(site: &Site, expr: &Expr) -> Result<Run, Unwritten> {
    let mut builder = Builder::new(site);
    let run = builder.port(expr).map(|result| Run {
        steps: builder.steps,
        result,
    });
    crate::check::debug_run(&run, site, 0);
    run
}

/// The lifted call that `steps`, a run of one step, holds.
#[track_caller]
fn lifted(steps: &[Step]) -> &Lifted {
    let [Step::Wire(wire)] = steps else {
        panic!("expected one wire: {steps:#?}")
    };
    let Wired::Lifted { lifted } = &wire.what else {
        panic!("expected a lift: {wire:#?}")
    };
    lifted
}

/// The declaration index in a fixture with one declaration of this name.
fn declaration(module: &Module, name: &str) -> usize {
    module
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .unwrap_or_else(|| panic!("fixture declaration {name}"))
}

/// Return the body of a named fixture function.
pub(super) fn body<'p>(program: &'p Program, path: &str, name: &str) -> &'p Body {
    let module = program.module(path).expect("fixture module");
    module.bodies[declaration(module, name)]
        .as_ref()
        .expect("fixture function has a body")
}

/// Return the signature of a named fixture function.
pub(super) fn signature<'p>(program: &'p Program, path: &str, name: &str) -> &'p Signature {
    let module = program.module(path).expect("fixture module");
    let Detail::Callable(signature) = &module.details[declaration(module, name)] else {
        panic!("{name} is a function");
    };
    signature
}

/// The instance called by a fixture's return expression (FN-17).
pub(super) fn returned_instance<'a>(
    program: &Program,
    instances: &'a crate::instances::Instances,
    body: &Body,
) -> &'a crate::instances::Instance {
    let hgl_analyser::hir::ExprKind::Call {
        callee, arguments, ..
    } = &returned(body).kind
    else {
        panic!("expected a call")
    };
    instances.find_call(program, callee, arguments).unwrap()
}

/// The value of the fixture's final return statement.
pub(super) fn returned(body: &Body) -> &Expr {
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = body.statements.last()
    else {
        panic!("fixture body returns a value");
    };
    value
}
