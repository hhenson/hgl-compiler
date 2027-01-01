//! Writes one module as C++, a piece at a time.
//!
//! The typed bodies the analyser made (`hgl_analyser::hir`) say what
//! each function does without its syntax. This walks them and writes
//! the C++ that does the same on hgraph. Each declaration and each named
//! test is a [`Piece`]: its declaration for the module's header, its
//! definition for the module's unit, and what it reaches, as
//! `hgl_lower::pieces` has it: the functions it names, and the first
//! form in it that is not written yet. `assemble` puts the pieces into
//! files, leaving out each that is not written or reaches one that is
//! not.
//!
//! The modules by concern, each saying what it writes: `names` (every
//! C++ name), `types` (types, and the declarations of enums),
//! `composites` (structs, sets, dictionaries and deltas as values),
//! `values` (value functions, their instances and constants),
//! `expectations` (a declaration's `expect` lines, as guards),
//! `statements`, `expressions` and `calls` (value code, a test's among
//! it), `nodes` and `graphs` (temporal functions), `tests` (named
//! tests), `apps` (applications).
//!
//! The temporal forms are written by families, which `forms`, the
//! dispatch point, looks each form up in: `scalars` (a scalar's temporal
//! form), `endpoints` (a hook's reads, endpoint operations and
//! capabilities), `nodes` (a node's hooks), `sources` (a source's body),
//! `graphs` (a graph's wiring), `lifting` (lifted calls, `capture`, the
//! temporal forms of `error` and `result`, a `?` in a `when`), `tests`
//! (evals and traces), `windows` (a window's temporal form), `references`
//! (a `ref` parameter's and result's designations), `apps` (the run's
//! store where a graph or an application sets it), `scheduling` (a
//! scheduler, an alarm, and a source's declarations and hooks),
//! `activity` (an input's activity, and an enum's temporal form),
//! `control` (`if`, `switch` and `for` over connections in a graph),
//! `nullables` (a nullable scalar's temporal form), `structs` (a struct's,
//! a tuple's and an atomic struct's), `keyed` (a set's and a
//! dictionary's), `lists` (a list's), `parts` (what one evaluation holds of a
//! result with parts);
//! `services` writes adaptors, calls of services and what a run opens
//! for them; `lifecycle` writes a run's bounds for `tests` and `apps`. A construct
//! lane adds its family as a module here and one entry in
//! `forms::FAMILIES`.

use hgl_analyser::{DeclarationKind, Program, TestCandidateScope};
use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};
use hgl_lower::body::Graphs;
use hgl_lower::code::Pending;
use hgl_lower::instances::Instances;
use hgl_lower::pieces::Reach;
use hgl_lower::runs::Runs;
use hgl_lower::services::{Services, Sites};
use hgl_lower::wire::readers::Readers;

use crate::codes;

mod activity;
mod anonymous;
mod apps;
mod calls;
mod channels;
mod composites;
mod configuration;
mod control;
mod dispatch;
mod each;
mod endpoints;
pub(crate) mod equality;
mod expectations;
mod expressions;
mod formatting;
mod forms;
mod given;
mod graphs;
mod keyed;
mod lifecycle;
mod lifting;
mod lists;
mod mapping;
pub(crate) mod names;
mod natives;
mod nodes;
mod nullables;
mod out_places;
mod parts;
mod passed;
pub(crate) mod provider;
mod reasons;
mod reduction;
mod references;
mod scalars;
mod scheduling;
mod services;
mod sources;
mod statements;
mod store;
mod struct_constants;
mod structs;
mod tests;
mod types;
mod values;
mod wholes;
mod windows;

pub(crate) use apps::APPLICATION;
pub(crate) use composites::{Layout, specialized_leaf};
pub(crate) use names::{module_namespace, string, test_identifier, test_namespace, testing};
pub(crate) use struct_constants::register as register_struct_constants;
pub(crate) use windows::add_window_overloads;

/// What writing a module gave.
pub(crate) struct Written {
    /// Value functions called with a borrowed window in this module.
    window_readers: windows::Readers,
    /// A piece for each declaration of the module, in the order
    /// declared.
    pub(crate) declarations: Vec<Piece>,
    /// A piece for each named test of the module, in the order
    /// declared.
    pub(crate) tests: Vec<Piece>,
    /// For an application (UNIT-14), the piece its run statement is
    /// written as. `None` for a module.
    pub(crate) application: Option<Piece>,
    /// A piece for each instance of a generic declaration of the module
    /// (GEN-2): the declaration's position, the instance's suffix, and
    /// the piece, in the order the instances were asked for.
    pub(crate) instances: Vec<(usize, String, Piece)>,
    /// GEN-8, UNIT-14: each explicit request is a root in its own module.
    /// Its single use names the instance in the defining module.
    pub(crate) requests: Vec<Piece>,
}

/// One top-level part of a module as it is written: a declaration or a
/// named test.
#[derive(Default)]
pub(crate) struct Piece {
    /// Alternate prototype and definition for a borrowed list argument.
    window_overload: Option<Box<values::WindowOverload>>,
    /// What the module's header declares of it: a function's prototype.
    /// Empty for a piece that declares nothing, and for a test, which
    /// its entry unit declares.
    pub(crate) declaration: String,
    /// Its definition, in the module's unit. Empty for one that defines
    /// nothing: an operator, or a native function, which the runtime
    /// library or its module's provider defines.
    pub(crate) text: String,
    /// Whether this piece wires a fixed child for capture (ERR-8).
    pub(crate) capture: bool,
    /// MAP-7: the SDK resolves private stop inputs from the actual map ports.
    pub(crate) stop_readers: bool,
    /// Whether the piece uses the Core value-formatting header.
    pub(crate) formatting: bool,
    /// Whether the piece uses the library's header of services (SVC-4 to
    /// SVC-11), which its unit then includes.
    pub(crate) services: bool,
    /// Whether it uses the library's header of channels (SVC-12 to SVC-20),
    /// which includes that of services.
    pub(crate) channels: bool,
    /// What it reaches (`hgl_lower::pieces`): the first form in it that
    /// the target does not write yet, which leaves it out of the files,
    /// and the declarations of the program it names, whose definitions
    /// it needs, an instance by its suffix (GEN-2).
    pub(crate) reach: Reach,
    /// TYPE-8, TST-1, UNIT-14: payloads to check again in the caller's view.
    pub(crate) boxes: Vec<(Location, hgl_analyser::Type)>,
    /// TYPE-3, TYPE-8: generic descendants constructed by this definition,
    /// including helpers and defaults written inline.
    pub(crate) constructed_leaves: std::collections::BTreeMap<String, hgl_analyser::Type>,
    /// TIME-9a.1: the structs it makes and the abstract structs it wires.
    pub(crate) constants: struct_constants::Constants,
    /// For a test, where each of its statements starts: the line of
    /// its text, counted from 0, and the place in the source.
    pub(crate) statements: Vec<(usize, Location)>,
    /// The enums and structs of other modules it names, each as its
    /// module and its declaration: the header that declares the piece
    /// includes the types header of each one's module. A types header
    /// includes no module's header but another's types header, as an
    /// instance may name a type of a module that imports its own (GEN-2).
    pub(crate) types: std::collections::BTreeSet<(usize, usize)>,
    /// Concrete applications of generic parents needed by this piece,
    /// even where the only publication is null (TYPE-3, TYPE-14).
    pub(crate) applied_parents: std::collections::BTreeMap<String, hgl_analyser::Type>,
    /// TYPE-9: large temporal schemas this piece names, in dependency order.
    pub(crate) schema_aliases: std::collections::BTreeMap<usize, std::sync::Arc<str>>,
    /// The modules whose own native functions it calls (NATIVE-7): its unit
    /// includes the header of each one's provider and is linked with it.
    pub(crate) natives: std::collections::BTreeSet<usize>,
    /// True for the declaration of a type: the module's types header
    /// holds each, which the module's header includes before any
    /// function, which may name it wherever it is declared (UNIT-6).
    pub(crate) is_type: bool,
    /// For a native type whose provider has it (NATIVE-6), what the module's
    /// types header tells the runtime library of it, after the include of the
    /// provider's header. Its `declaration` and `text` are its properties'.
    pub(crate) native_traits: String,
    /// For the declaration of a struct, what the module's types header
    /// holds of it (`composites::Layout`); `None` for any other piece.
    /// An enum's is its `declaration`.
    pub(crate) layout: Option<Box<Layout>>,
}

/// Writes module `index` of the lowered program `lowered`, reporting
/// each form it does not write to `diagnostics`. `provides` says whether
/// the runtime library defines a native, by the name `names` gives it, and
/// `natives` where the program's own natives are.
/// `lowered` gives the instances of generic declarations the program asks
/// for, each written in its declaration's module, the readers of its
/// nodes, and the plan of each eval's run.
#[allow(clippy::too_many_arguments)]
pub(crate) fn module(
    lowered: &hgl_lower::Lowered,
    index: usize,
    provides: &dyn Fn(&str) -> bool,
    natives: &provider::Natives,
    equality: &equality::Boxes<'_>,
    positions: crate::Positions<'_>,
    lifts: &mut std::collections::HashMap<String, usize>,
    diagnostics: &mut Diagnostics,
) -> Written {
    let program = lowered.program;
    let instances = &lowered.instances;
    let readers = &lowered.readers;
    let runs = &lowered.runs;
    let services = &lowered.services;
    let graphs = &lowered.graphs;
    let mut emitter = Emitter {
        program,
        window_readers: windows::Readers::default(),
        module: index,
        abstract_structs: &equality.parents,
        struct_schemas: Vec::new(),
        provides,
        natives,
        equality,
        position: positions.source,
        debugger: positions.debugger,
        lifts,
        instances,
        readers,
        runs,
        services,
        trace_captures: services.plans().any(|(_, _, plan)| services::inspect(plan)),
        graphs,
        nodes: &lowered.nodes,
        functions: &lowered.functions,
        operations: &lowered.operations,
        sites: None,
        called: Vec::new(),
        test: None,
        view: None,
        candidate_scope: None,
        diagnostics,
        piece: Piece::default(),
        pending: Pending::default(),
        temporaries: 0,
        anonymous_number: 0,
        instanced: Vec::new(),
        temporal: None,
        ahead: Vec::new(),
        control: control::State::default(),
    };
    let declared = &program.modules[index];
    let mut declarations: Vec<Piece> = (0..declared.declarations.len())
        .map(|declaration| {
            emitter.candidate_scope = TestCandidateScope::of(
                program,
                declared,
                declared.declarations[declaration].test_only,
            );
            emitter.declaration(declaration);
            emitter.close()
        })
        .collect();
    let mut tests: Vec<Piece> = (0..declared.tests.len())
        .map(|test| {
            emitter.candidate_scope = TestCandidateScope::of(program, declared, true);
            emitter.view = Some((index, Some(test)));
            emitter.test(test);
            emitter.view = None;
            emitter.test = None;
            emitter.close()
        })
        .collect();
    // UNIT-14: "It holds what a module holds, and one run statement".
    emitter.candidate_scope = TestCandidateScope::of(program, declared, false);
    let mut application = declared.application.then(|| {
        emitter.view = Some((index, None));
        emitter.application();
        emitter.close()
    });
    let requests = declared
        .instantiation_requests
        .iter()
        .filter_map(|request| {
            let instance = instances.find_request(program, request)?;
            let (owner, of) = request.target;
            let mut root = Piece::default();
            root.reach
                .uses
                .insert((owner, of, Some(instance.suffix.clone())));
            Some(root)
        })
        .collect();
    let mut instanced = std::mem::take(&mut emitter.instanced);
    // Last, so that the aliases of large schemas keep their numbers.
    for piece in declarations
        .iter_mut()
        .chain(&mut tests)
        .chain(&mut application)
        .chain(instanced.iter_mut().map(|(_, _, piece)| piece))
    {
        emitter.struct_constant_forms(piece);
    }
    Written {
        window_readers: emitter.window_readers,
        declarations,
        tests,
        application,
        instances: instanced,
        requests,
    }
}

/// Writes the pieces of one module.
struct Emitter<'a> {
    /// Overloads requested while writing calls, including across modules.
    window_readers: windows::Readers,
    /// The program.
    program: &'a Program,
    /// The position of the module being written in `program.modules`.
    module: usize,
    /// Structs represented by an abstract class with indirect storage.
    abstract_structs: &'a std::collections::HashSet<(usize, usize)>,
    /// TYPE-9: completed temporal schemas by full struct application.
    /// A shared child needs one expansion across the module's pieces.
    struct_schemas: Vec<(hgl_analyser::Type, forms::StructSchema)>,
    /// Whether the runtime library defines a native, by its name.
    provides: &'a dyn Fn(&str) -> bool,
    /// The program's own native functions and their providers.
    natives: &'a provider::Natives,
    /// Isolated lookup for equality of values put in an erased box.
    equality: &'a equality::Boxes<'a>,
    /// The source position to show, where the driver gives one: the
    /// generated code then sets the HGL file and line of each statement
    /// with `#line` ([`Emitter::line_directive`]).
    position: Option<crate::SourcePosition<'a>>,
    /// Whether to add HGL positions for debugger stepping.
    debugger: bool,
    /// FN-3: the program-wide number for each lowered lift identity.
    lifts: &'a mut std::collections::HashMap<String, usize>,
    /// The instances of generic declarations the program asks for.
    instances: &'a Instances,
    /// Schema variants for contextual reads in a node.
    readers: &'a Readers,
    /// The plan of each eval's run (`hgl_lower::runs`).
    runs: &'a Runs,
    /// What serves each service, and what each body calls of them.
    services: &'a Services,
    /// SVC-23, SVC-39: some run inspects connections at construction.
    trace_captures: bool,
    /// The body of each graph, as lowering gives it.
    graphs: &'a Graphs,
    /// Concrete written nodes including their reader variants (ERR-15).
    nodes: &'a hgl_lower::nodes::Nodes,
    /// Value functions with a body and their instances (FN-1, GEN-2).
    functions: &'a hgl_lower::code::Functions,
    /// Which of core's operations each of its native functions is.
    operations: &'a hgl_lower::operations::Operations,
    /// What the body being written calls of services, or what the entry's
    /// call of the run being written does (`services`).
    sites: Option<&'a Sites>,
    /// The C++ instance name of each channel call site in the body being
    /// written, in the order of its sites' channels.
    called: Vec<String>,
    /// The position of the test being written, while one is.
    test: Option<usize>,
    /// GEN-39e.7: entry whose dispatch choices apply in this piece.
    view: Option<hgl_lower::wire::ProgramId>,
    /// Candidate view in which the current declaration, instance or test was read.
    candidate_scope: Option<TestCandidateScope>,
    /// Where what is not written yet is reported.
    diagnostics: &'a mut Diagnostics,
    /// The piece being written.
    piece: Piece,
    /// The defaults being written, and what the next call lowered takes: the
    /// instance that a lifted helper calls (`lifting`), and whether it is a
    /// compound assignment's value (EXPR-18).
    pending: Pending,
    /// How many names of its own the piece being written has made for
    /// what it holds while a statement runs: each is told apart by its
    /// number (`names::temporary`).
    temporaries: usize,
    /// The module-wide sequence for private anonymous helpers (FN-17).
    anonymous_number: usize,
    /// The pieces written for the instances of the module's generic
    /// declarations so far: see [`Written::instances`].
    instanced: Vec<(usize, String, Piece)>,
    /// What the code being written is part of, where it is temporal: a
    /// node's hook, a source's body, a graph, a lifted call's node or an
    /// eval's entry (`nodes::Context`). `None` in value code.
    temporal: Option<nodes::Context>,
    /// What the piece being written puts ahead of its definition, at the
    /// scope of its namespace: the node an eval writes for a value
    /// function it lifts (`lifting`), which a test, a function, cannot
    /// hold with its name.
    ahead: Vec<String>,
    /// What `control` keeps while it writes a graph: what wires of the
    /// value code being written (`control`).
    control: control::State,
}

impl Emitter<'_> {
    /// UNIT-1, UNIT-14: nodes written ahead of a test or run share a
    /// namespace across parts. Reserve 0 for this unit's unnamed file
    /// and escape the separators of every other file's name (LEX-1).
    fn entry_name(&self, kind: &str, at: Location) -> String {
        let file = self
            .program
            .file_name(at.file)
            .expect("an entry node belongs to a unit");
        let file = if file == self.program.modules[self.module].path {
            "0".to_string()
        } else {
            file.replace('_', "_1")
                .replace('.', "_2")
                .replace('#', "_3")
        };
        format!("{kind}_0{file}_{}_", at.span.start)
    }

    /// Writes declaration `index` of the module into the piece.
    fn declaration(&mut self, index: usize) {
        let declared = &self.program.modules[self.module].declarations[index];
        match declared.kind {
            DeclarationKind::Function(hgl_analyser::Role::Value) => self.value_function(index),
            DeclarationKind::Function(hgl_analyser::Role::Temporal) => {
                self.temporal_function(index);
            }
            DeclarationKind::Constant => self.constant(index),
            DeclarationKind::Struct | DeclarationKind::Enum | DeclarationKind::NativeType => {
                self.type_declaration(index);
            }
            // An HGL candidate of an operator is a function of its
            // module (GEN-4): a value one is a value function's.
            DeclarationKind::Implementation(hgl_analyser::Role::Value, _) => {
                self.value_function(index);
            }
            // GEN-4: a temporal candidate is a node or a graph of its
            // module, as a temporal function is.
            DeclarationKind::Implementation(hgl_analyser::Role::Temporal, _) => {
                self.temporal_function(index);
            }
            // SVC-10: an adaptor's body is a graph (`services`).
            DeclarationKind::Adaptor => self.adaptor(index),
            // An operator names its candidates and is no code of its
            // own. A native function or candidate is the runtime
            // library's or a provider's (NATIVE-7), and a contract body
            // describes it:
            // each call is checked where it is written.
            // NATIVE-7: a call of a provider's function that takes or gives
            // a struct goes through one of the module's (`natives`).
            DeclarationKind::NativeFunction(hgl_analyser::Role::Value) => {
                self.native_function_declaration(index);
            }
            // GEN-39e: the default block has a body of its own.
            DeclarationKind::Dispatch
                if self.program.modules[self.module].bodies[index].is_some() =>
            {
                self.temporal_function(index);
            }
            DeclarationKind::Mesh
            | DeclarationKind::Dispatch
            | DeclarationKind::Operator
            | DeclarationKind::Interface(_)
            | DeclarationKind::NativeAdaptor
            | DeclarationKind::NativeAdaptorImplementation
            | DeclarationKind::NativeFunction(_)
            | DeclarationKind::NativeImplementation(_)
            | DeclarationKind::NativeCandidate(..)
            | DeclarationKind::NativeCandidateImplementation(_) => {}
        }
    }

    /// Reports that the target does not write `what` yet, at `at`: the
    /// piece being written is broken, and is left out of the files.
    fn unsupported(&mut self, at: Location, what: &str) {
        self.report_unsupported(at, what);
    }

    /// Reports a catalogued refusal and omits the broken piece.
    fn refuse<'a>(&mut self, at: Location, refusal: impl Into<reasons::Refusal<'a>>) {
        self.record(refusal.into().report(at));
    }

    /// Reports an uncatalogued refusal and gives a stand-in for the expression.
    fn missing(&mut self, at: Location, what: &str) -> String {
        self.unsupported(at, what);
        "0".to_string()
    }

    /// Reports a catalogued refusal and gives a stand-in for the expression.
    fn missing_reason<'a>(
        &mut self,
        at: Location,
        refusal: impl Into<reasons::Refusal<'a>>,
    ) -> String {
        self.refuse(at, refusal);
        "0".to_string()
    }

    /// [`Emitter::unsupported`] of what is put together at the site.
    fn report_unsupported(&mut self, at: Location, what: impl std::fmt::Display) {
        self.record(unsupported(at, what));
    }

    /// Records the diagnostic for the current piece and deduplicates reports.
    fn record(&mut self, diagnostic: Diagnostic) {
        if self.piece.reach.broken.is_none() {
            self.piece.reach.broken = Some(diagnostic.clone());
        }
        if !self.diagnostics.as_slice().contains(&diagnostic) {
            self.diagnostics.emit(diagnostic);
        }
    }

    /// The `#line` directive that gives what follows it the HGL file and
    /// line of `at`, on a line of its own: a failure the C++ raises there
    /// names that place, as the runtime library's `std::source_location`
    /// gives it (`docs/architecture/hgraph.md`, "The C++ runtime library").
    /// `assemble` gives what follows each piece its own file and line
    /// again. `None` where the driver gave no file names, or `at` is in no
    /// file of the program.
    fn line_directive(&mut self, at: Location) -> Option<String> {
        let position = self.position?;
        let line = self.hgl_line(at)?;
        Some(match position(at, line) {
            Some((name, line)) => format!("#line {line} {}\n", string(&name)),
            None => format!("{RESTORE}\n"),
        })
    }

    /// Maps a debug-only position and keeps ordinary C++ unchanged.
    fn debug_position(&mut self, at: Location) -> Option<String> {
        if self.debugger {
            self.line_directive(at)
        } else {
            None
        }
    }

    /// Gives these generated lines their HGL source in a debugger build.
    fn debug_stamp(&mut self, at: Location, text: String) -> String {
        match self.debug_position(at) {
            Some(directive) => stamped(&directive, &text),
            None => text,
        }
    }

    /// Gives the generated closing line the position at the end of its
    /// HGL body. Syntax spans end immediately after the closing token.
    fn debug_end(&mut self, mut at: Location, end: u32, text: String) -> String {
        at.span.end = end;
        at.span.start = end.saturating_sub(1);
        self.debug_stamp(at, text)
    }

    /// The line, counted from 1, that `at` is on in its file, read from the
    /// analysed program's `hgl_source` line table.
    fn hgl_line(&self, at: Location) -> Option<usize> {
        self.program.line_of(at)
    }

    /// Ends the piece being written, and gives it.
    fn close(&mut self) -> Piece {
        self.temporaries = 0;
        if !self.ahead.is_empty() {
            let helpers = std::mem::take(&mut self.ahead).join("\n") + "\n";
            let mut prefix = helpers.clone();
            restore_after(&mut prefix, &helpers);
            let moved = prefix.matches('\n').count();
            for (line, _) in &mut self.piece.statements {
                *line += moved;
            }
            self.piece.text = prefix + &self.piece.text;
        }
        std::mem::take(&mut self.piece)
    }
}

/// The report that the target does not write `what` yet, at `at`.
fn unsupported(at: Location, what: impl std::fmt::Display) -> Diagnostic {
    let what = what.to_string();
    let mut diagnostic = Diagnostic::error(
        Category::Build,
        Code::Local(codes::UNSUPPORTED),
        at,
        format!("the hgraph target does not write {what} yet"),
    );
    diagnostic.unsupported_form = Some(what.into());
    diagnostic
}

/// The line written after code that sets the HGL file and line of its
/// statements with `#line` ([`Emitter::line_directive`]), which `assemble`
/// makes the directive that numbers what follows as the file's own again,
/// once the file's lines are all written: after each piece of a unit, and
/// after what a test writes ahead of itself (`tests`).
pub(crate) const RESTORE: &str = "// The lines of this file again, from here (#line).";

/// `text`, the code written for one HGL statement, with `directive`, the
/// statement's `#line` ([`Emitter::line_directive`]), before each of its
/// lines that does not follow a directive already. C++ numbers the line
/// after `#line N` as N and each line after it one more, so every line the
/// statement writes is given the statement's line: what it needs run
/// before it (`Scope::before`), the statement itself, and the lines of a
/// block around the statements inside it. Each statement inside it has
/// given its own lines its own line first, and keeps it. Restore the C++
/// location before the next compiler-generated line.
pub(crate) fn stamped(directive: &str, text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    let mut after_directive = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let is_directive = trimmed.starts_with("#line ") || trimmed == RESTORE;
        if !is_directive && !after_directive {
            out.push_str(directive);
        }
        out.push_str(line);
        out.push('\n');
        after_directive = is_directive;
    }
    if !out.is_empty() {
        out.push_str(RESTORE);
        out.push('\n');
    }
    out
}

/// Writes [`RESTORE`] on a line of its own at the end of `text`, where
/// `written`, the code just put there, sets an HGL line: a directive on a
/// line of its own, at any indent, as a window result's handlers are
/// written inside the evaluation that holds what they publish (`windows`).
pub(crate) fn restore_after(text: &mut String, written: &str) {
    if !written
        .lines()
        .any(|line| line.trim_start().starts_with("#line "))
    {
        return;
    }
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(RESTORE);
    text.push('\n');
}

/// The program of the module `m` that `source` is, with core.
#[cfg(test)]
fn analysed(source: &str) -> Program {
    use hgl_analyser::{CORE_FILES, ParsedFile, analyse};
    use hgl_diagnostics::render;
    use hgl_lexer::lex;
    use hgl_parser::{Entry, Limits, parse};
    use hgl_source::SourceMap;

    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut trees = Vec::new();
    for (name, text) in std::iter::once(("m.hgl", source)).chain(CORE_FILES) {
        let file = sources.add(name, text).expect("add a file");
        let tokens = lex(&sources, file, &mut diagnostics);
        let tree = parse(
            &sources,
            file,
            &tokens,
            Entry::SourceFile,
            Limits::default(),
            &mut diagnostics,
        );
        trees.push((file, tree));
    }
    let parsed: Vec<ParsedFile> = trees
        .iter()
        .map(|(file, tree)| ParsedFile::new(*file, tree).with_source(sources.file(*file).clone()))
        .collect();
    let program = analyse(&parsed, &mut diagnostics);
    assert!(
        !diagnostics.has_errors(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    program
}
