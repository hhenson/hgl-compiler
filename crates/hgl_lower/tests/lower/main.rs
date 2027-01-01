//! Tests of the facts that lowering gives a target, on real analysed programs.
//!
//! They use only what other crates may see of `hgl_lower`. A test that needs a
//! private item is in `src/tests/`, which shares [`support`] with this program.
//!
//! A module here has the path of the source that it tests, or is below it, as
//! `services::plans` is. A change of that source then runs its tests first (#5601).

use hgl_analyser::hir::Cell;
use hgl_analyser::{Program, Type};
use hgl_diagnostics::Diagnostics;
use hgl_lower::runs::{Given, Trace};

mod copies;
mod equality;
mod meshes;
mod nodes {
    mod sources;
}
mod reasons;
mod services;
mod simple;
mod sinks;
mod store;
mod support;
mod types;
mod wire {
    mod condition;
}
mod writes;

use support::{
    LIMITS, PASSES, analysed, analysed_with, body, declaration, program, returned,
    returned_instance, signature, typed,
};

/// [`program`], given without core.
fn program_without_core(files: &[(&str, &str)]) -> Program {
    analysed_with(files, false).1
}

/// What `map` makes of each cell of the trace that the first `eval` of the first
/// test of the module `m` in `source` gives its first input. `map` takes the
/// program and the type that the trace has too.
fn each_cell<T>(source: &str, map: impl Fn(&Program, &Type, &Cell) -> T) -> Vec<T> {
    let program = program(&[("m.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = hgl_lower::lower(&program, LIMITS, PASSES, &mut diagnostics);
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
