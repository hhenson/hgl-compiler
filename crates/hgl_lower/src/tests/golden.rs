//! Goldens of lowering's printed form (#1949): one for each fixture
//! under `fixtures/`, in `goldens/`.
//!
//! A golden holds the fixture's [`Lowered`](crate::Lowered) as
//! [`print::lowered`] writes it, the plan of each eval's run and each
//! application's run statement among it (`runs`, #1950), then each statement of each graph of
//! module `m`, lowered where it stands as a target's walk asks for it:
//! [`selection::statement`] first, and [`wire::statement`] where that
//! gives no step. Each statement then binds what it binds on every path
//! (`selection::bind_statement`, CTRL-10, CTRL-14). The walk stops after a statement whose step takes
//! the statements after it. Lowering's checker runs on each of them
//! ([`crate::check`]).
//!
//! Renew them with
//!
//! ```text
//! HGL_UPDATE_GOLDENS=1 cargo test -p hgl_lower golden
//! ```
//!
//! and read the diff: each changed line is a change to what lowering
//! gives a target.

use std::fmt::Write;
use std::path::PathBuf;

use hgl_analyser::hir::ValueCategory;
use hgl_analyser::{Detail, LocalKind, Phase, Program};
use hgl_diagnostics::Diagnostics;

use crate::instances::CallableLimits;
use crate::print::{self, Printer};
use crate::selection::{self, Site};
use crate::wire;

use super::program;

/// The limits the fixtures are lowered under (FN-17), as the other
/// tests of this crate use.
const LIMITS: CallableLimits = CallableLimits {
    size: 128,
    depth: 16,
    growth: 16,
};

/// Each fixture and the name of its golden.
const FIXTURES: [(&str, &str, &str); 10] = [
    (
        "bindings/m.hgl",
        include_str!("fixtures/bindings/m.hgl"),
        "bindings",
    ),
    (
        "children/m.hgl",
        include_str!("fixtures/children/m.hgl"),
        "children",
    ),
    (
        "comprehension/m.hgl",
        include_str!("fixtures/comprehension/m.hgl"),
        "comprehension",
    ),
    (
        "comprehension/refusals/m.hgl",
        include_str!("fixtures/comprehension/refusals/m.hgl"),
        "comprehension_refusals",
    ),
    (
        "comprehension/switch/m.hgl",
        include_str!("fixtures/comprehension/switch/m.hgl"),
        "comprehension_switch",
    ),
    (
        "mapping/m.hgl",
        include_str!("fixtures/mapping/m.hgl"),
        "mapping",
    ),
    (
        "readers/m.hgl",
        include_str!("fixtures/readers/m.hgl"),
        "readers",
    ),
    ("runs/m.hgl", include_str!("fixtures/runs/m.hgl"), "runs"),
    (
        "runs/app/m.hgl",
        include_str!("fixtures/runs/app/m.hgl"),
        "runs_application",
    ),
    (
        "service_calls/m.hgl",
        include_str!("fixtures/service_calls/m.hgl"),
        "service_calls",
    ),
];

/// The printed form of each fixture is its golden's.
#[test]
fn golden_of_each_fixture() {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/tests/goldens");
    let update = std::env::var_os("HGL_UPDATE_GOLDENS").is_some();
    let mut differ = Vec::new();
    for (path, text, golden) in FIXTURES {
        let printed = printed(path, text);
        let file = directory.join(format!("{golden}.lowered"));
        if update {
            std::fs::create_dir_all(&directory).expect("the goldens directory");
            std::fs::write(&file, &printed).expect("a golden written");
            continue;
        }
        let kept = std::fs::read_to_string(&file).unwrap_or_default();
        if kept != printed {
            differ.push(file.display().to_string());
        }
    }
    assert!(
        differ.is_empty(),
        "differ from their goldens (HGL_UPDATE_GOLDENS=1 writes them again): {differ:?}"
    );
}

/// Printing a fixture twice gives the same text: nothing printed is an
/// address or a hash order.
#[test]
fn the_printed_form_is_stable() {
    let (path, text, _) = FIXTURES[5];
    assert_eq!(printed(path, text), printed(path, text));
}

/// The golden text of one fixture.
fn printed(path: &str, text: &str) -> String {
    let program = program(&[(path, text)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let mut out = format!("=== fixture {path}\n");
    out.push_str(&print::lowered(&lowered));
    out.push_str("=== places\n");
    let module = program.module("m").expect("a fixture of module m");
    let index = program
        .modules
        .iter()
        .position(|unit| unit.path == "m")
        .expect("module m");
    for (declaration, written) in module.declarations.iter().enumerate() {
        if module.phases.get(declaration).copied().flatten() != Some(Phase::Graph) {
            continue;
        }
        let Some(Some(_)) = module.bodies.get(declaration) else {
            continue;
        };
        out.push_str(&hgl_analyser::dump_owner(
            &program,
            index,
            "graph",
            &written.name,
            written.at,
        ));
        places(&mut out, &program, &lowered, index, declaration);
    }
    out
}

/// Each statement of one graph, lowered where it stands.
fn places(
    out: &mut String,
    program: &Program,
    lowered: &crate::Lowered,
    module: usize,
    declaration: usize,
) {
    let unit = &program.modules[module];
    let body = unit.bodies[declaration].as_ref().expect("a graph body");
    let Detail::Callable(signature) = &unit.details[declaration] else {
        panic!("a graph is callable");
    };
    let connections: Vec<bool> = (0..body.locals.len())
        .map(|local| {
            signature
                .parameters
                .get(local)
                .is_some_and(|parameter| !parameter.constant)
                || body.locals[local].category == ValueCategory::Connection
        })
        .collect();
    let is_connection = move |local: usize| connections[local];
    let mut bound: Vec<usize> = (0..body.locals.len())
        .filter(|&local| body.locals[local].kind == LocalKind::Parameter)
        .collect();
    let printer = Printer::new(program)
        .with_instances(&lowered.instances)
        .with_locals(&body.locals);
    for (index, statement) in body.statements.iter().enumerate() {
        let site = Site {
            program,
            instances: &lowered.instances,
            locals: &body.locals,
            bound: &bound,
            is_connection: &is_connection,
            readers: &lowered.readers,
            unrolled: false,
            result: signature.result.as_ref(),
        };
        let _ = writeln!(out, "  statement {index}");
        let step = selection::statement(&site, statement, &body.statements[index + 1..]);
        let ends = match &step {
            selection::Lowered::No => false,
            selection::Lowered::Step { ends, .. } | selection::Lowered::Unwritten { ends, .. } => {
                *ends
            }
            selection::Lowered::Continued(_) => true,
        };
        if matches!(step, selection::Lowered::No) {
            let text = match wire::statement(&site, statement, false) {
                Ok(Some(lowered)) => printer.statement(&lowered),
                Ok(None) => "none\n".to_string(),
                Err(error) => format!(
                    "unwritten({} @{}:{}..{})\n",
                    error.reason.name,
                    error.at.file.index(),
                    error.at.span.start,
                    error.at.span.end
                ),
            };
            indented(out, &text);
        } else {
            indented(out, &printer.selection_statement(&step));
        }
        if ends {
            break;
        }
        // CTRL-10, CTRL-14: what the statement binds on every path,
        // including a first binding on each arm of a selection.
        selection::bind_statement(program, &mut bound, statement);
    }
}

fn indented(out: &mut String, text: &str) {
    for line in text.lines() {
        let _ = writeln!(out, "    {line}");
    }
}
