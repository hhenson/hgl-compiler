//! Lowering: the facts every target decides the same way.
//!
//! ```text
//! (analyser) --> analysed program --[hgl_lower]--> lowered facts --> (transpilers)
//! ```
//!
//! This stage sits where the pipeline has its optimiser, between the
//! analyser and the transpilers. It reads the analysed program and says
//! what follows from the language's rules alone, with no target's
//! knowledge: where a value is copied, which instances a program asks
//! for, what a type holds, and what a node's handlers and a graph's
//! branches need. A transpiler asks it, and writes what the answers mean
//! on its target; no two targets work them out twice.
//! Lowering applies the [`limits`] that its caller gives.
//!
//! It reads only the analysed program (`hgl_analyser`) and the
//! diagnostics model (`hgl_diagnostics`), and depends on no target.
//!
//! [`Lowered::of`] is the one entry: it makes a [`Lowered`], which a
//! transpiler takes in place of the analysed program. [`lower`] is the same
//! with the limits apart.
//!
//! * [`copies`]: where a value is copied, and which structs are values
//!   (the owner's rule on the compiler's issue 151; FN-13, FN-15);
//! * [`instances`]: which instances of generic declarations a program
//!   asks for, and what an eval's run is wired with (GEN-2, CEVAL-1);
//! * [`limits`]: how much lowering writes out for one program, and the check
//!   of a program that no target writes (FN-17, CTRL-5);
//! * [`calls`]: what a call gives a parameter it leaves out, and a
//!   field's default (UNIT-7, UNIT-8, TYPE-5);
//! * [`facts`]: names, kinds, fields and signatures of declarations, with no
//!   body, for a target's writers (UNIT-4, FN-1, TYPE-4);
//! * [`vocabulary`]: the types, constants and literals that facts and lowered
//!   forms are said with;
//! * [`canonical`]: the analyser's canonical type text, for names;
//! * [`graphs`]: what a graph's branches and loops over connections
//!   take, bind and return, as child graphs (CTRL-7, CTRL-14);
//! * [`body`]: each graph's body, whole, for a target to print (#1657);
//! * [`each`]: passes of composition loops in the enclosing graph (CTRL-7, CTRL-15);
//! * [`statement`]: what each statement of a graph's body is (FN-3, CTRL-1);
//! * [`selection`]: graph steps for runtime branch selection (CTRL-2, CTRL-15);
//! * [`wire`]: ordered steps for graph connections and calls (FN-3, EXPR-2),
//!   with what a call of a dispatch chooses in each program (GEN-39e);
//! * [`code`]: value bindings, branches and exits of hooks and of value
//!   functions, with a function's `expect` lines (EXPR-3, CTRL-10, FN-7, FN-20);
//! * [`equality`]: how core's structural `==` compares each part of a value (OPS-2);
//! * [`meshes`]: the implementations of each mesh as graphs, what each ask is
//!   for, and which meshes a run joins (MESH-2, MESH-3, MESH-8, MESH-9);
//! * [`capabilities`]: what a node asks of its run, itself and through the value
//!   functions it reaches, for a target's marks (TIME-8, CAP-3, CAP-4);
//! * [`store`]: which keys a node's or source's configuration fixes for
//!   checks at attachment, including keys passed to helpers (CAP-6, TIME-8, TIME-12);
//! * [`nodes`]: what a node's handlers subscribe to and require, and
//!   which inputs a `ref` result designates (TIME-3, TIME-4, FN-16);
//! * [`operations`]: the checked list of core's native functions, by which
//!   a call names one and a target says what its runtime lacks (NATIVE-7);
//! * [`references`]: which captured inputs of a runtime selection may flow
//!   to a reference input or whole-parameter follower (CTRL-2, TIME-10, FN-16);
//! * [`optimise`]: body optimisations, starting with in-place string
//!   append (TYPE-1, EXPR-3);
//! * [`pieces`]: what a piece of a program reaches, and which tests and
//!   applications reach a form a target does not write;
//! * [`runs`]: what an eval's run, or an application's run statement,
//!   evaluates, wires and records, and its bounds (CEVAL-1 to CEVAL-5,
//!   TST-5, TST-8, UNIT-14, RUN-1, RUN-6);
//! * [`services`]: the instances of a program's services, and for each
//!   run what serves each, or why the run is not admitted (SVC-3, SVC-11
//!   to SVC-13), and which connections reach which in a graph that calls
//!   or serves them (SVC-23, SVC-25, SVC-39);
//! * [`simple`]: an ordinary value that is a literal or a local, for the
//!   hgl-rust target until the node IR has every value;
//! * [`types`]: what a type of the program holds: a struct's fields and
//!   descendants, and whether a value of it is read whole only where it
//!   is all valid (TYPE-3, TYPE-4, TIME-1).
//!
//! [`codes`] has the diagnostic codes of its own reports.
//!
//! Two modules decide nothing and serve tests and tools: [`print`], the
//! deterministic text of [`Lowered`] and of each value above, and
//! [`check`], which checks what holds of those values (#1042) on every
//! run lowering gives in a debug build.

pub mod body;
pub mod calls;
pub mod canonical;
pub mod capabilities;
pub mod check;
pub mod choice;
pub mod code;
pub mod codes;
pub mod copies;
mod dropped_calls;
pub mod each;
pub mod endpoints;
pub mod equality;
pub mod facts;
pub mod graphs;
pub mod instances;
pub mod limits;
pub mod meshes;
pub mod nodes;
mod numbered;
pub mod operations;
pub mod optimise;
mod packs;
pub mod pieces;
pub mod print;
pub mod reasons;
pub mod references;
mod rounds;
pub mod runs;
pub mod selection;
pub mod services;
pub mod simple;
mod sinks;
#[cfg(any(test, feature = "test_hooks"))]
pub mod sized_stack;
pub mod statement;
pub mod store;
pub mod text;
pub mod types;
pub mod vocabulary;
pub mod wire;
mod wired_calls;
mod work;
pub mod writes;

use hgl_analyser::{CallableLimits, Program};
use hgl_diagnostics::Diagnostics;

use crate::body::Graphs;
use crate::facts::Facts;
use crate::instances::Instances;
pub use crate::limits::Limits;
use crate::meshes::Meshes;
use crate::runs::Runs;
use crate::services::Services;
use crate::wire::readers::{Collector, Readers};

/// What lowering makes of an analysed program: the one value a
/// transpiler takes (#1942).
///
/// It holds the program, the instances the program asks for under the
/// caller's limits, the input variants its nodes are read with, and the
/// plan of each eval's run and of each application's run statement. A
/// transpiler reads them and asks the other [`hgl_lower`](crate) passes
/// what it needs; it does not make them itself.
///
/// The struct is `#[non_exhaustive]`: only [`Lowered::of`] makes one, and a
/// field added later breaks no reader.
#[non_exhaustive]
pub struct Lowered<'a> {
    /// What [`Lowered::limits`] gives.
    limits: Limits,
    /// UNIT-14: the caller's inventory, before selecting the first view.
    inventory: &'a Program,
    /// UNIT-14: the remaining applications when module values differ.
    /// The first view uses the ordinary fields of this record: the first
    /// application's, or the modules' own where their tests need one
    /// (`Program::application_views`).
    pub other_applications: Vec<Lowered<'a>>,
    /// The analysed program, as the analyser handed it over.
    pub program: &'a Program,
    /// The instances of generic declarations the program asks for (GEN-2).
    pub instances: Instances,
    /// The input variants the program's nodes are read with (ERR-12, ERR-15).
    pub readers: Readers,
    /// The plan of each eval's run (CEVAL-1, TST-5, TST-8), by module,
    /// test and place (`Runs::eval`), and of each application's run
    /// statement, by module (`Runs::application`, UNIT-14, RUN-1).
    pub runs: Runs,
    /// The program's services: the numbering of their instances, what each
    /// body calls, and for each run that binds or reaches one what serves
    /// it (SVC-3, SVC-11), by the keys `runs` has.
    pub services: Services,
    /// The program's meshes: the implementations that each chooses from, and
    /// for each run what it asks and which of them it joins (MESH-2, MESH-8).
    pub meshes: Meshes,
    /// The body of each graph, whole: a declaration's, an instance's and an
    /// adaptor's (FN-3, #1657). An anonymous function's hangs on its call.
    pub graphs: Graphs,
    /// Written nodes, their instances and input variants (FN-2, GEN-2, ERR-15).
    pub nodes: nodes::Nodes,
    /// Value functions with a body and their instances (FN-1, GEN-2, GEN-4).
    pub functions: code::Functions,
    /// The constants whose value is computed, each as a function that gives it
    /// (UNIT-13).
    pub constants: code::Functions,
    /// Which of core's operations each of its native functions is (NATIVE-7).
    pub operations: operations::Operations,
}

impl<'a> Lowered<'a> {
    /// Lowers `program` under the caller's `limits` (FN-17, CTRL-5, CTRL-14).
    ///
    /// The analyser's monomorphisation pass makes the instances first and
    /// reports a rejected instance body to `diagnostics` (GEN-2, GEN-7);
    /// lowering then names them and collects reader variants while wiring runs
    /// and graph bodies, before planning the nodes that use those variants.
    /// The services of a run are planned with the instances, as each asks
    /// for the other. A run that fails admission is reported to `diagnostics`
    /// (RUN-2, SVC-11).
    ///
    /// A graph past [`Limits::returning_passes`] is a refusal in
    /// [`Lowered::graphs`], and is not in `diagnostics`: the target reports it
    /// where it writes the graph.
    ///
    /// A request that [`Limits::callable`] declines (FN-17) is not in
    /// `diagnostics`: the instance is simply absent, and the target asks
    /// [`Instances::callable_limit`] which limit declined it where a call
    /// finds none, and reports it in its own terms.
    pub fn of(program: &'a Program, limits: &Limits, diagnostics: &mut Diagnostics) -> Self {
        let inventory = program;
        let (program, others) = program
            .application_views
            .split_first()
            .unwrap_or((program, &[]));
        let GraphPlans {
            instances,
            services,
            meshes,
            mut runs,
            graphs,
            readers,
            operations,
        } = graph_plans(program, limits, diagnostics);
        let readers = readers.finish();
        let nodes = nodes::Nodes::of(program, &instances, &readers, &operations);
        let functions = code::Functions::of(program, &instances, &operations);
        let constants = code::Functions::constants(program, &instances, &operations);
        graphs.mark_runs(program, &instances, &mut runs);
        Self {
            limits: *limits,
            inventory,
            other_applications: others
                .iter()
                .map(|view| in_view(diagnostics, |local| Self::of(view, limits, local)))
                .collect(),
            program,
            instances,
            readers,
            runs,
            services,
            meshes,
            graphs,
            nodes,
            functions,
            constants,
            operations,
        }
    }

    /// The limits the program was lowered under. A transpiler reads them here
    /// and has none of its own.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// What the program's declarations are: names, kinds, fields and
    /// signatures, and no body. For a target's writers, in place of
    /// [`Lowered::program`].
    pub fn facts(&self) -> Facts<'a> {
        Facts::of(self.program)
    }
}

/// [`Lowered::of`] with the two limits apart, for the callers that do not
/// have a [`Limits`] yet.
pub fn lower<'a>(
    program: &'a Program,
    limits: CallableLimits,
    passes: usize,
    diagnostics: &mut Diagnostics,
) -> Lowered<'a> {
    let limits = Limits {
        callable: limits,
        returning_passes: passes,
    };
    Lowered::of(program, &limits, diagnostics)
}

/// UNIT-14, ERR-9: keep a shared module's report once when planning
/// the same declaration for more than one application.
fn in_view<T>(diagnostics: &mut Diagnostics, plan: impl FnOnce(&mut Diagnostics) -> T) -> T {
    let mut local = Diagnostics::new();
    let result = plan(&mut local);
    for report in local.as_slice() {
        if !diagnostics.as_slice().contains(report) {
            diagnostics.emit(report.clone());
        }
    }
    result
}

/// [`limits::check`] with the two limits apart, for the callers that do not
/// have a [`Limits`] yet.
pub fn check_program(
    program: &Program,
    limits: CallableLimits,
    passes: usize,
    diagnostics: &mut Diagnostics,
) {
    let limits = Limits {
        callable: limits,
        returning_passes: passes,
    };
    limits::check(program, &limits, diagnostics);
}

struct GraphPlans {
    instances: Instances,
    services: Services,
    meshes: Meshes,
    runs: Runs,
    graphs: Graphs,
    readers: Collector,
    operations: operations::Operations,
}

fn graph_plans(program: &Program, limits: &Limits, diagnostics: &mut Diagnostics) -> GraphPlans {
    let passes = limits.returning_passes;
    let (made, mut services) = Services::of(program, limits.callable, diagnostics);
    let meshes = Meshes::of(program, &made, &mut services);
    let instances = Instances::of(program, made);
    services.time(program, &instances, &meshes, diagnostics);
    meshes.warn(program, &services, diagnostics);
    let readers = Collector::default();
    let operations = operations::Operations::of(program);
    let mut runs = Runs::of(program, &instances, &operations, &readers, passes);
    let mut graphs = Graphs::of(program, &instances, &readers, &services, passes);
    rounds::mark_runs(program, &instances, &mut runs);
    graphs.warn_dropped_calls(program, &instances, &mut runs, diagnostics);
    GraphPlans {
        instances,
        services,
        meshes,
        runs,
        graphs,
        readers,
        operations,
    }
}

/// Admits each run of `program` whose checks found no error (RUN-2, SVC-11),
/// and warns of a mesh that an application calls for nothing (MESH-10).
pub fn admit(program: &Program, limits: CallableLimits, diagnostics: &mut Diagnostics) {
    if !program.application_views.is_empty() {
        for view in &program.application_views {
            in_view(diagnostics, |local| admit(view, limits, local));
        }
        return;
    }
    if Services::declared(program) {
        let (made, mut services) = Services::of(program, limits, diagnostics);
        let meshes = Meshes::of(program, &made, &mut services);
        let instances = Instances::of(program, made);
        services.time(program, &instances, &meshes, diagnostics);
        meshes.warn(program, &services, diagnostics);
    }
}

/// The unit tests share files with `tests/lower/`, which name this crate as
/// another crate does.
#[cfg(test)]
extern crate self as hgl_lower;
#[cfg(test)]
mod tests;
