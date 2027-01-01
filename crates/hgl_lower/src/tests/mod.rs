//! Unit tests of lowering. By convention a test is here where it needs a private
//! item: a count of lowering's work (`crate::work`), the site of a graph, or a
//! pass on its own. Others stand beside the code that they test. A new test that
//! uses only what other crates may see goes to the test program `tests/lower/`, so
//! that a change to it does not compile this crate again (#5592).
//!
//! Some tests here could move and have not yet: `facts`, `limits`, `graph_bodies`
//! and `nodes` need no private item, or few (#5602).

use hgl_analyser::Program;
use hgl_analyser::hir::Expr;
use hgl_parser::Limits;

use crate::selection::{Site, Step};
use crate::wire::{Builder, Lifted, Run, Unwritten, Wired};

/// The programs and helpers that `tests/lower/` has too.
#[path = "../../tests/lower/support/mod.rs"]
mod support;

pub(super) use support::{LIMITS, body, program, returned, returned_instance, signature, typed};
use support::{PASSES, analysed, declaration};

mod check;
mod dispatch;
mod facts;
mod golden;
mod graph_bodies;
mod growth;
mod instances;
mod limits;
mod nodes;
mod runs;
mod selection;
mod service_bodies;
mod service_timing;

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
