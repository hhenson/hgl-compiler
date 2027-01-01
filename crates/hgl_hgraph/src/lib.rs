//! The hgraph target: an analysed program to C++ against
//! [hgraph](https://github.com/hhenson/hgraph)'s graph, node, type and
//! runtime layers (`docs/hgraph-target.md`).
//!
//! This is a transpiler, the last stage of the pipeline. It reads the
//! analysed program and writes C++ source: for each module
//! translation units and a shared header, and for each module with tests an
//! entry unit, the `main` of one executable that runs the module's
//! tests chosen when it runs. The generated code links `libhglrt`, this
//! repository's C++ runtime library ([`runtime`]), and hgraph. Building
//! and running belong to the adjacent `hgl_hgraph_driver` crate. This
//! stage receives a checked program.
//!
//! What this target cannot yet write is reported as a `build`
//! diagnostic, and is left out of the files, with every piece of the
//! program that reaches it: C++ is compiled whole, so a function that
//! calls one that is not written is not written either. A test that
//! reaches nothing left out can still be run; one that does is listed
//! with the first form it reaches.
//!
//! How an HGL form is written, in short (`emit`'s modules say it all):
//!
//! | HGL | C++ |
//! | --- | --- |
//! | Module `demo.calc` | `modules/mod-demo-calc.h` and `modules/mod-demo-calc.cpp`, in the namespace `hgl::demo::calc::m_`, and `modules/type-demo-calc.h` of the types it declares |
//! | Its named tests | Functions in `hgl::demo::calc::m_::t_`, and `tests/test-demo-calc.cpp`, an entry unit that registers each with the runtime library's test host and runs those its command line names |
//! | Application `demo.app` (UNIT-14) | Its module's unit, with its run statement as the function `hgl::demo::app::m_::application_`, and `applications/app-demo-app.cpp`, an entry unit whose `main` is the runtime library's host of that run |
//! | `const fn total(a: i64, b: i64) -> i64` | A function `::hgraph::Int total(::hgraph::Int a, ::hgraph::Int b)`; a generic one, a function for each instance |
//! | The scalars, enums, `T?`, tuples, lists, results | hgraph's scalars, `enum class`, `std::optional`, `std::tuple`, `hglrt::list`, `hglrt::result` |
//! | Structs, sets, dictionaries, deltas | Aggregates with HGL's equality, `hglrt::set`, `hglrt::dict`, the deltas of `hglrt` and of each struct |
//! | A native candidate of core, `a + b` of two `i64` | The library's function, named by its operation and its parameters' types: `::hglrt::add__i64_i64(a, b)` |
//! | `assert condition`, `assert raises("code") { ... }` | `::hglrt::testing::check(condition)`, `::hglrt::testing::raises("code", ...)`, after `::hglrt::testing::statement()` |
//!
//! Every other form is reported as not written yet: anything temporal
//! among them. `docs/architecture/hgraph.md`
//! says what is covered and how the target's progress is counted.

mod assemble;
mod emit;
pub mod runtime;

/// The header and the first source of a module's provider (NATIVE-7).
pub mod provider {
    pub use crate::emit::provider::{
        Committed, Defined, FORMAT, Function, Provider, ProviderFiles, ProviderRoot, marked,
        no_provider, providers,
    };
}

use std::collections::BTreeSet;
use std::time::Duration;

use hgl_diagnostics::{Diagnostic, Diagnostics, Location};
use hgl_lower::Lowered;
use hgl_lower::instances::CallableLimits;
use provider::{Committed, Provider, ProviderFiles, no_provider};

/// First line of each generated C++ source and header, also used to identify older build outputs.
pub const GENERATED_HEADER: &str =
    "// Written by the hgl compiler for hgraph's C++ API. Do not edit.";

/// The name `hgl emit --target` takes for this target.
pub const TARGET: &str = "hgraph";

/// FN-17: bound copies per request and across the pass, nesting and how many
/// deeper requests a declaration can make along one request chain.
pub const CALLABLE_LIMITS: CallableLimits = CallableLimits {
    size: 200_000,
    total: 2_000_000,
    depth: 512,
    growth: 64,
};

/// CTRL-5: the passes of loops that return that one graph may hold. Each is
/// a selection in the one before it, so a flat range in the source makes
/// calls as deep as it is long.
pub const RETURNING_PASSES: usize = 128;

/// The codes of this target's own diagnostics. They are local to the
/// compiler: the specification catalogues what source is rejected, and
/// what a target can write is not the language's to say.
pub mod codes {
    /// A form the target does not write yet.
    pub const UNSUPPORTED: &str = "target.unsupported";
    /// Every code of this target.
    pub const ALL: [&str; 1] = [UNSUPPORTED];
}

/// One file the target writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Where it goes, relative to the output directory, with `/`
    /// between its parts on every system.
    pub path: String,
    /// Its text.
    pub text: String,
}

/// What the target wrote for a program.
#[derive(Debug, Clone)]
pub struct Output {
    /// The files: each module's headers and units, and each entry unit.
    pub files: Vec<File>,
    /// Translation units in module, production/test and file order.
    /// Large files can contribute several units.
    pub units: Vec<Unit>,
    /// The executables, one for each module with a test that can be
    /// run, in the order of the program's modules.
    pub executables: Vec<Executable>,
    /// The named tests of the program, in the order of its modules and
    /// then as declared, those that cannot be run among them.
    pub tests: Vec<Test>,
    /// The applications of the program (UNIT-14), in the order its
    /// units are in.
    pub applications: Vec<Application>,
    /// The provider of each module that has one, in the order of the
    /// program's modules, whether or not a test or application calls it.
    pub providers: Vec<Native>,
}

/// A module's provider, as a build needs it (NATIVE-7): the author's header
/// and source, and the files that tie them to the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Native {
    /// What the header has to hold, and what it declares.
    pub provider: Provider,
    /// The directory [`Provider::header`] and [`Provider::source`] start
    /// from.
    pub root: String,
    /// The stem of the build artifacts of this provider.
    pub stem: String,
    /// The unit that takes the address of each function the header
    /// declares, one of [`Output::files`]. Its object names what the
    /// provider has to define.
    pub check: String,
}

impl Native {
    /// The path of the author's header.
    pub fn header(&self) -> String {
        format!("{}/{}", self.root, self.provider.header)
    }

    /// The path of the author's source.
    pub fn source(&self) -> String {
        format!("{}/{}", self.root, self.provider.source)
    }
}

/// A translation unit owned by a module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    /// The module's path.
    pub module: String,
    /// Whether the unit holds only the module's test definitions (TST-2).
    pub test_only: bool,
    /// The unit's file, one of [`Output::files`].
    pub source: String,
    /// Its header's file, which the units that call into the module
    /// include.
    pub header: String,
    /// Whether this unit already includes Core's generated declarations.
    pub includes_core: bool,
}

/// One executable: the tests of one module, run as its command line
/// asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Executable {
    /// The module whose tests it runs.
    pub module: String,
    /// The stem of the build artifacts for this executable.
    pub stem: String,
    /// Its entry unit's file, one of [`Output::files`]: its `main`.
    pub source: String,
    /// The units it links, as positions in [`Output::units`]: its module's
    /// units and their transitive dependencies. A named launch follows
    /// only the registered tests and the definitions they use.
    pub units: Vec<usize>,
    /// The providers it links, as positions in [`Output::providers`]: its
    /// units' modules' own and those its units call, or every provider
    /// for a debugger launch.
    pub providers: Vec<usize>,
}

/// A named test as the target wrote it.
#[derive(Debug, Clone)]
pub struct Test {
    /// The path of its module.
    pub module: String,
    /// Its name.
    pub name: String,
    /// True for an integration test (TST-17), which may run in real
    /// time and is held to a time limit.
    pub integration: bool,
    /// The limit `@timeout(...)` gives the test, where it writes one.
    pub timeout: Option<Duration>,
    /// The first form the test needs that the target does not write
    /// yet, in the test or in a function it reaches. `None` for a test
    /// that can be run.
    pub blocked: Option<Diagnostic>,
    /// The module's entry in the complete inventory of [`Output::executables`],
    /// or `None` for a blocked test. With [`Entries::Named`], this index is
    /// retained even when the entry no longer registers this test.
    pub executable: Option<usize>,
    /// Where each statement starts in the generated unit holding the test:
    /// the line, counted from 1, and the place in the source. The
    /// generated code tells the runtime library the line of the
    /// statement it is running, and a failure is reported with it.
    statements: Vec<(usize, Location)>,
}

impl Test {
    /// What names the test (TST-15): `module.path::name`.
    pub fn identity(&self) -> String {
        format!("{}::{}", self.module, self.name)
    }

    /// How long the test may run, by the host clock, before it is
    /// stopped and fails. `None` for one with no limit.
    ///
    /// TST-17: an integration test "is time-bound: it runs within a
    /// time limit by the host clock, the duration `@timeout(5s)` gives
    /// on the line before it, or one minute where none is written."
    pub fn limit(&self) -> Option<Duration> {
        self.integration
            .then(|| self.timeout.unwrap_or(hgl_analyser::INTEGRATION_LIMIT))
    }

    /// The statement of the test that line `line` of its generated unit
    /// is part of: the last one to start at or before it.
    pub fn statement_at(&self, line: usize) -> Option<Location> {
        self.statements
            .iter()
            .rev()
            .find(|(start, _)| *start <= line)
            .map(|(_, at)| *at)
    }

    /// Generated statement lines and their corresponding HGL locations.
    pub fn statements(&self) -> &[(usize, Location)] {
        &self.statements
    }
}

/// An application as the target wrote it (UNIT-14): one executable,
/// which runs its run statement once.
#[derive(Debug, Clone)]
pub struct Application {
    /// Its path.
    pub path: String,
    /// True where its run statement is `run`, a run in real time, and
    /// false for `eval`, a simulation (RUN-3).
    pub real_time: bool,
    /// The first form the application needs that the target does not
    /// write yet. `None` for one that can be run.
    pub blocked: Option<Diagnostic>,
    /// Its entry unit's file, one of [`Output::files`], whose `main` is
    /// the runtime library's host of its run (`hglrt/application_host.h`).
    /// `None` for one that is blocked.
    pub source: Option<String>,
    /// The units its executable is linked from, as positions in
    /// [`Output::units`]: its own module's, and each that one calls into,
    /// through those, as an [`Executable`]'s.
    pub units: Vec<usize>,
    /// The providers it links, as an [`Executable`]'s.
    pub providers: Vec<usize>,
}

/// The header name relative to the modules directory.
fn header_name(module: &str, suffix: &str) -> String {
    format!("{}{suffix}.h", path_stem("mod-", module))
}

/// The types header name relative to the modules directory.
fn types_header_name(module: &str, suffix: &str) -> String {
    format!("{}{suffix}.h", path_stem("type-", module))
}

/// The stem of what a build makes of module `module`'s provider.
fn provider_stem(module: &str) -> String {
    path_stem("prov-", module)
}

/// The unit that checks the provider of module `module` against its
/// header: `modules/check-demo-calc.cpp`.
fn provider_check_path(module: &str) -> String {
    format!("modules/{}.cpp", path_stem("check-", module))
}

/// The header of module `module`, such as `modules/mod-demo-calc.h`.
pub fn header_path(module: &str) -> String {
    format!("modules/{}", header_name(module, ""))
}

/// The types header of module `module`, which holds the enums and the
/// structs it declares, such as `modules/type-demo-calc.h`.
pub fn types_header_path(module: &str) -> String {
    format!("modules/{}", types_header_name(module, ""))
}

/// The first unit of a single-file module or its unnamed file, such
/// as `modules/mod-demo-calc.cpp`. See [`Output::units`] for all paths.
pub fn unit_path(module: &str) -> String {
    format!("modules/{}.cpp", path_stem("mod-", module))
}

/// The file stem shared by a module's test entry unit, executable and results.
pub fn test_stem(module: &str) -> String {
    path_stem("test-", module)
}

/// The entry unit of the tests of module `module`:
/// `tests/test-demo-calc.cpp`.
pub fn entry_path(module: &str) -> String {
    format!("tests/{}.cpp", test_stem(module))
}

/// The file stem of application `path` (UNIT-14).
pub fn application_stem(path: &str) -> String {
    path_stem("app-", path)
}

/// Encodes a module or application path (UNIT-1, UNIT-2, UNIT-14).
/// Hyphens replace dots and a `+` marks each folded uppercase letter.
/// Neither character occurs in an identifier, so paths stay distinct
/// on case-insensitive filesystems. The role prefix keeps artifact
/// kinds apart and avoids reserved basenames.
fn path_stem(prefix: &str, path: &str) -> String {
    let mut stem = String::from(prefix);
    for character in path.chars() {
        match character {
            '.' => stem.push('-'),
            'A'..='Z' => {
                stem.push('+');
                stem.push(character.to_ascii_lowercase());
            }
            other => stem.push(other),
        }
    }
    stem
}

/// The entry unit of application `path`: `applications/app-demo-app.cpp`. An
/// application's path is no module's (UNIT-14), and the directory is not
/// the tests' own.
pub fn application_path(path: &str) -> String {
    format!("applications/{}.cpp", application_stem(path))
}

/// Writes the lowered program as C++: each module's headers and units, and an entry
/// unit for each module with a test that can be run and for each
/// application that can be.
///
/// `lowered` is [`hgl_lower::lower`]'s value for a program the analyser
/// accepted, made under the limits that its caller gives
/// ([`Lowered::limits`]). A form this target does not
/// write yet is reported to `diagnostics`, and the declaration or the
/// test it is in is left out of its file, with all that reaches it. The
/// files are then no whole program; each test says whether it can still
/// be run. Bundled core contributes only the pieces reached by the
/// program. Explicit source files, including core itself, stay whole.
/// `providers` are the files of the providers of the program's own natives.
pub fn transpile(
    lowered: &Lowered,
    file_name: FileName,
    providers: ProviderFiles,
    diagnostics: &mut Diagnostics,
) -> Output {
    let position = |at, line| Some((file_name(at), line));
    transpile_with_positions(lowered, &position, providers, diagnostics)
}

/// The name of the file a place of the program is in, as the driver
/// prints a place: what the generated code's `#line` directives name, so
/// that a failure the C++ raises names the HGL file and line it was
/// written at (`emit`, `Emitter::line_directive`).
pub type FileName<'a> = &'a dyn Fn(Location) -> String;

/// Maps a checked location and its one-based line to the source the debugger
/// should show. An inserted statement can have no original location.
pub type SourcePosition<'a> = &'a dyn Fn(Location, usize) -> Option<(String, usize)>;

/// Which entries need native code. Selection changes registration and
/// link inputs only. Every case is still checked and listed (TST-14).
#[derive(Clone, Copy)]
pub enum Entries<'a> {
    /// All tests and applications.
    All,
    /// The production inventory without tests (TST-2).
    Production,
    /// The qualified test identities to register (TST-15). In each module
    /// with a runnable selection, only those tests are registered. Callers
    /// must filter the complete test inventory by these identities before
    /// using [`Test::executable`] to launch a test.
    Named(&'a BTreeSet<String>),
    /// The production application to launch (UNIT-14).
    Application(&'a str),
}

/// Writes a launch with the same module sources as its full build so
/// Ninja can reuse their objects when the selection grows.
pub fn transpile_entries(
    lowered: &Lowered,
    position: SourcePosition,
    providers: ProviderFiles,
    entries: Entries<'_>,
    diagnostics: &mut Diagnostics,
) -> Output {
    transpile_project(
        lowered,
        position,
        providers,
        entries,
        false,
        &|_| false,
        diagnostics,
    )
}

/// Write a project with its dependencies. The driver identifies declarations
/// from library trees by source location (LIB-10 to LIB-12). Bundled files
/// already carry their origin (UNIT-11).
pub fn transpile_project(
    lowered: &Lowered,
    position: SourcePosition,
    providers: ProviderFiles,
    entries: Entries<'_>,
    debugger: bool,
    library: &dyn Fn(Location) -> bool,
    diagnostics: &mut Diagnostics,
) -> Output {
    transpile_with(
        lowered,
        &runtime::provides,
        providers,
        Positions {
            source: Some(position),
            debugger,
        },
        entries,
        library,
        diagnostics,
    )
}

/// Writes a program with source positions supplied by the driver, including
/// mappings back to the original HGL file after command-line replacements.
pub fn transpile_with_positions(
    lowered: &Lowered,
    position: SourcePosition,
    providers: ProviderFiles,
    diagnostics: &mut Diagnostics,
) -> Output {
    transpile_entries(lowered, position, providers, Entries::All, diagnostics)
}

/// Writes source positions for a native debugger, including test
/// statements (TST-17) and the ends of HGL functions.
pub fn transpile_for_debugger(
    lowered: &Lowered,
    position: SourcePosition,
    providers: ProviderFiles,
    diagnostics: &mut Diagnostics,
) -> Output {
    transpile_project(
        lowered,
        position,
        providers,
        Entries::All,
        true,
        &|_| false,
        diagnostics,
    )
}

/// Writes production units with source positions for the driver (TST-2).
/// When debugging, also marks the ends of HGL functions.
pub fn transpile_production(
    lowered: &Lowered,
    position: SourcePosition,
    debugger: bool,
    providers: ProviderFiles,
    diagnostics: &mut Diagnostics,
) -> Output {
    transpile_project(
        lowered,
        position,
        providers,
        Entries::Production,
        debugger,
        &|_| false,
        diagnostics,
    )
}

/// [`transpile`], for a runtime library that defines the native
/// functions for which `provides` is true, each by the name it gives
/// it: `add__i64_i64` for `add_(i64, i64)`. A call of a native it does
/// not define is a form not written yet. The library `hgl` carries
/// defines those [`runtime::provides`] says it does; a test of the
/// emitter names its own, so that what it checks does not hang on the
/// library's progress. Where `file_name` is given, each statement the
/// target writes outside a test is preceded by a `#line` directive of its
/// HGL file and line; with none, by nothing. The program's own natives
/// have no provider.
pub fn transpile_for(
    lowered: &Lowered,
    provides: &dyn Fn(&str) -> bool,
    file_name: Option<FileName>,
    diagnostics: &mut Diagnostics,
) -> Output {
    let position = |at, line| file_name.map(|name| (name(at), line));
    transpile_with(
        lowered,
        provides,
        ProviderFiles {
            root: &no_provider,
            header: &|_| Committed::Missing,
        },
        Positions {
            source: file_name.map(|_| &position as SourcePosition),
            debugger: false,
        },
        Entries::All,
        &|_| false,
        diagnostics,
    )
}

#[derive(Clone, Copy)]
struct Positions<'a> {
    source: Option<SourcePosition<'a>>,
    debugger: bool,
}

fn transpile_with(
    lowered: &Lowered,
    provides: &dyn Fn(&str) -> bool,
    providers: ProviderFiles,
    positions: Positions<'_>,
    entries: Entries<'_>,
    library: &dyn Fn(Location) -> bool,
    diagnostics: &mut Diagnostics,
) -> Output {
    // UNIT-14: units in one executable must agree on every type. Keep
    // module headers and objects separate when a value can change a type.
    let emit = |lowered: &Lowered, suffix: &str, diagnostics: &mut Diagnostics| {
        let program = lowered.program;
        let core = program.core();
        let mut unwritten_in_core = Diagnostics::new();
        let natives = emit::provider::Natives::of(program, providers);
        let equality = emit::equality::Boxes::new(lowered);
        // FN-3, UNIT-1: number specializations in emission order across all
        // modules. File IDs and byte offsets stay out of the generated units.
        let mut lift_numbers = std::collections::HashMap::new();
        let mut written: Vec<emit::Written> = (0..program.modules.len())
            .map(|index| {
                let module_diagnostics = if Some(index) == core {
                    &mut unwritten_in_core
                } else {
                    &mut *diagnostics
                };
                emit::module(
                    lowered,
                    index,
                    provides,
                    &natives,
                    &equality,
                    positions,
                    &mut lift_numbers,
                    module_diagnostics,
                )
            })
            .collect();
        emit::add_window_overloads(&mut written);
        emit::register_struct_constants(program, &mut written);
        assemble::check_entry_boxes(program, &mut written, &equality, library, diagnostics);
        let (output, blocking) = assemble::output(
            program,
            suffix,
            &written,
            natives,
            entries,
            positions.debugger,
            library,
        );
        // A piece of the program that reaches a piece of core's that is not
        // written is reported with what that piece lacks, once.
        for diagnostic in blocking {
            if unwritten_in_core.as_slice().contains(&diagnostic)
                && !diagnostics.as_slice().contains(&diagnostic)
            {
                diagnostics.emit(diagnostic);
            }
        }
        output
    };
    let mut output = emit(lowered, "", diagnostics);
    for (index, view) in lowered.other_applications.iter().enumerate() {
        let mut local = Diagnostics::new();
        let other = emit(view, &format!(".view{}", index + 1), &mut local);
        output.append_view(other);
        for report in local.as_slice() {
            if !diagnostics.as_slice().contains(report) {
                diagnostics.emit(report.clone());
            }
        }
    }
    if !lowered.other_applications.is_empty() {
        output.order_modules();
    }
    output
}

/// Stable sorting keeps declaration order. Return the new position of
/// each old index so links to the reordered inventory still resolve.
fn reorder<T>(items: &mut Vec<T>, compare: impl Fn(&T, &T) -> std::cmp::Ordering) -> Vec<usize> {
    let mut positions = vec![0; items.len()];
    let mut indexed: Vec<_> = items.drain(..).enumerate().collect();
    indexed.sort_by(|(_, a), (_, b)| compare(a, b));
    for (old, item) in indexed {
        positions[old] = items.len();
        items.push(item);
    }
    positions
}

impl Output {
    /// UNIT-14, TST-1: restore the program's module order across views.
    fn order_modules(&mut self) {
        let units = reorder(&mut self.units, |a, b| {
            (&a.module, a.test_only).cmp(&(&b.module, b.test_only))
        });
        let providers = reorder(&mut self.providers, |a, b| {
            a.provider.module.cmp(&b.provider.module)
        });
        let entries = reorder(&mut self.executables, |a, b| a.module.cmp(&b.module));
        self.tests.sort_by(|a, b| a.module.cmp(&b.module));
        for test in &mut self.tests {
            test.executable = test.executable.map(|old| entries[old]);
        }
        let remap = |linked: &mut [usize], native: &mut [usize]| {
            for index in linked {
                *index = units[*index];
            }
            for index in native {
                *index = providers[*index];
            }
        };
        for entry in &mut self.executables {
            remap(&mut entry.units, &mut entry.providers);
        }
        for app in &mut self.applications {
            remap(&mut app.units, &mut app.providers);
        }
    }

    /// UNIT-14, TST-1: append an independent application, keeping shared
    /// providers and each module's test entry just once.
    fn append_view(&mut self, other: Output) {
        let units = self.units.len();
        let providers: Vec<_> = other
            .providers
            .into_iter()
            .map(|native| {
                if let Some(index) = self
                    .providers
                    .iter()
                    .position(|known| known.stem == native.stem)
                {
                    index
                } else {
                    self.providers.push(native);
                    self.providers.len() - 1
                }
            })
            .collect();
        self.units.extend(other.units);
        let known: std::collections::HashSet<_> =
            self.files.iter().map(|file| file.path.clone()).collect();
        self.files.extend(
            other
                .files
                .into_iter()
                .filter(|file| !known.contains(&file.path)),
        );
        for mut app in other.applications {
            for index in &mut app.units {
                *index += units;
            }
            for index in &mut app.providers {
                *index = providers[*index];
            }
            self.applications.push(app);
        }
        let mut entries = Vec::new();
        for mut entry in other.executables {
            let index = self
                .executables
                .iter()
                .position(|known| known.module == entry.module)
                .unwrap_or_else(|| {
                    for index in &mut entry.units {
                        *index += units;
                    }
                    for index in &mut entry.providers {
                        *index = providers[*index];
                    }
                    self.executables.push(entry);
                    self.executables.len() - 1
                });
            entries.push(index);
        }
        for mut test in other.tests {
            if !self
                .tests
                .iter()
                .any(|known| known.name == test.name && known.module == test.module)
            {
                test.executable = test.executable.map(|index| entries[index]);
                self.tests.push(test);
            }
        }
    }
}
