//! Finds a program's rejection cases and checks one (TST-12, TST-13,
//! TST-18): the one selection that `hgl test` and the commands that
//! check or build a program ([`crate::check_program`]) share.
//!
//! [`Discovery::of`] reads every annotation, finds the owner of each, and
//! gives each lexer and parser error to the owner it is inside or to the
//! surviving source. [`Discovery::without`] is the source with owners
//! left out, and [`Discovery::check_cases`] checks each owner put back.
//!
//! TST-13 checks an owner "alongside the surviving module": its own
//! module and those it can meet. The modules form groups:
//!
//! - A `use` links the module that writes it and the module it names,
//!   either way round (UNIT-2; a candidate of an imported operator
//!   stands in the module that imports it, GEN-4b). Linked modules are
//!   one group.
//! - Every module meets core (UNIT-11), and so every group with a module
//!   that gives a core operator a candidate, `impl` or `native impl`
//!   (GEN-4b, GEN-6, NATIVE-1). Such a group is global.
//! - The other groups that use the global store are one group: a key
//!   keeps one type in the whole program (TIME-8).
//!
//! A case is checked with its own group, core and the global groups; a
//! case of core or of a global group, with the whole program. Every
//! scope so taken holds what each of its modules imports. Another
//! module's tests and documentation examples (SDOC-9) are its own (TST-1)
//! and are left out, but for those that use the store or give a
//! candidate: an option is one kind in every candidate (GEN-6). A file's
//! examples stay or go together, as the analyser reads them as one. The
//! cases are checked on several threads.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hgl_analyser::{ParsedFile, RejectionChecks, analyse, analyse_for_rejections};
use hgl_diagnostics::{Diagnostic, Diagnostics, Location, Severity};
use hgl_parser::HasSpan;
use hgl_parser::ast::{self, AstNode};
use hgl_source::{FileId, SourceMap};

use crate::annotation::{self, MatchRegion};
use crate::owner::{Owner, file_owner, owner_of, owner_of_error, owners};
use crate::{CaseSelection, Expectation, Outcome, Problem, errors, meets};

/// The rejection cases of a program, found before any is checked.
pub(crate) struct Discovery {
    /// Invalid metadata and annotations nothing can own (TST-14).
    pub problems: Vec<Problem>,
    /// Everything that could own a case.
    candidates: Vec<Owner>,
    /// Each annotation with the position in `candidates` of its owner.
    owned: Vec<(usize, Expectation)>,
    /// The candidates that own a case, in source order.
    pub owning: Vec<usize>,
    /// Each file's text blocks and comments, for the line an error inside
    /// one is matched at (TST-13).
    match_regions: HashMap<FileId, Vec<MatchRegion>>,
    /// The lexer's and parser's errors inside each owner, by position in
    /// `candidates`.
    front_end_of: Vec<Vec<Diagnostic>>,
    /// The lexer's and parser's diagnostics outside every owner: the
    /// surviving source's.
    pub surviving_front_end: Diagnostics,
    /// Each file's text, shared by every analysis of a case.
    shared_sources: Vec<Arc<hgl_source::SourceFile>>,
    /// For each file, by its position among the files, what a case is
    /// checked beside.
    scopes: Vec<FileScope>,
    /// The stack a thread that analyses the program needs.
    stack: usize,
}

impl Discovery {
    /// Steps 1 and 2 of TST-13: the annotations, their owners, and the
    /// lexer's and parser's diagnostics shared out among them.
    pub fn of(sources: &SourceMap, files: &[ParsedFile], front_end: &Diagnostics) -> Discovery {
        let mut problems = Vec::new();
        let mut expectations: Vec<Expectation> = Vec::new();
        let mut match_regions: HashMap<FileId, Vec<MatchRegion>> = HashMap::new();
        let mut candidates: Vec<Owner> = Vec::new();
        for parsed in files.iter().filter(|parsed| !parsed.compiler_supplied) {
            let source = sources.file(parsed.file);
            let (file_expectations, regions) =
                annotation::read(source, parsed.file, &parsed.root, &mut problems);
            match_regions.insert(parsed.file, regions);
            // TST-18, TST-19: an annotation that applies to a file's
            // `module` or `application` line makes the file itself the
            // sole owner of one rejection case; no item of the file owns
            // a case of its own.
            let owns_file =
                file_owner(source, parsed.file, &parsed.root).and_then(|(owner, header_lines)| {
                    file_expectations
                        .iter()
                        .any(|expectation| header_lines.contains(&expectation.line))
                        .then_some(owner)
                });
            match owns_file {
                Some(owner) => candidates.push(owner),
                None => candidates.extend(owners(source, parsed.file, &parsed.root)),
            }
            expectations.extend(file_expectations);
        }
        let last_line = |file: FileId| sources.file(file).line_count() as usize - 1;
        let end_of = |file: FileId| sources.file(file).text().len() as u32;
        // The files the end of the file cut something short in: those
        // with an error at their end (TST-12, TST-13).
        let cut_short: Vec<FileId> = errors(front_end)
            .map(|diagnostic| diagnostic.primary)
            .filter(|primary| primary.span.start >= end_of(primary.file))
            .map(|primary| primary.file)
            .collect();

        let mut owned: Vec<(usize, Expectation)> = Vec::new();
        for expectation in expectations {
            let file = expectation.at.file;
            match owner_of(
                &candidates,
                file,
                expectation.line,
                last_line(file),
                cut_short.contains(&file),
            ) {
                Some(owner) => owned.push((owner, expectation)),
                None => problems.push(Problem::at(
                    expectation.at,
                    "this `expect-error` annotation applies to a line of no import, \
                     declaration or named test (TST-12)",
                )),
            }
        }
        let mut owning: Vec<usize> = owned.iter().map(|(owner, _)| *owner).collect();
        owning.sort_unstable();
        owning.dedup();

        // The lexer's and parser's diagnostics, each given to the owner
        // it is inside, or to the surviving source. No warning of theirs
        // is a case's: a warning is not matched (TST-13).
        let mut front_end_of: Vec<Vec<Diagnostic>> = vec![Vec::new(); candidates.len()];
        let mut surviving_front_end = Diagnostics::new();
        for diagnostic in front_end.as_slice() {
            let file = diagnostic.primary.file;
            let owner = owner_of_error(
                &candidates,
                file,
                diagnostic.primary.span,
                end_of(file),
                cut_short.contains(&file),
            );
            match owner {
                Some(owner) if owning.contains(&owner) => {
                    if diagnostic.severity == Severity::Error {
                        front_end_of[owner].push(diagnostic.clone());
                    }
                }
                _ => surviving_front_end.emit(diagnostic.clone()),
            }
        }

        // Attach each file's `hgl_source::SourceFile` once via `Arc` so
        // every rejection-case analysis shares the line table and text
        // without copying.
        let scopes = scopes(files);
        let shared_sources = files
            .iter()
            .map(|parsed| {
                parsed
                    .source
                    .clone()
                    .unwrap_or_else(|| Arc::new(sources.file(parsed.file).clone()))
            })
            .collect();
        Discovery {
            problems,
            candidates,
            owned,
            owning,
            match_regions,
            front_end_of,
            surviving_front_end,
            shared_sources,
            scopes,
            stack: stack(files),
        }
    }

    /// Step 3 of TST-13: `files` with every owner left out but `kept`.
    /// With `kept` `None`, this is the surviving source (TST-13, TST-18).
    pub fn without(&self, files: &[ParsedFile], kept: Option<usize>) -> Vec<ParsedFile> {
        self.without_in(files, kept, &Scope::PROGRAM)
    }

    /// [`Discovery::without`], held to what `scope` takes.
    fn without_in(
        &self,
        files: &[ParsedFile],
        kept: Option<usize>,
        scope: &Scope<'_>,
    ) -> Vec<ParsedFile> {
        let candidates = &self.candidates;
        files
            .iter()
            .zip(&self.shared_sources)
            .zip(&self.scopes)
            .filter(|(_, of)| scope.takes(of))
            .map(|((parsed, source), of)| (parsed, source, scope.other_module(of)))
            .filter_map(|(parsed, source, other_module)| {
                // TST-18: a file that owns a case is left out of the
                // surviving source completely, and included only when its
                // own case is checked.
                let omitted_file = self.owning.iter().any(|&owner| {
                    Some(owner) != kept
                        && candidates[owner].whole_file
                        && candidates[owner].file == parsed.file
                });
                if omitted_file {
                    return None;
                }
                // Retain source scope (TST-14) and documentation
                // examples of surviving declarations (SDOC-9).
                let mut file = parsed.clone().with_shared_source(Arc::clone(source));
                // TST-20: mark the file owner being checked alongside the
                // surviving source so duplicate-file errors are reported
                // once in this file and in no surviving file.
                file.rejection_owner = kept.is_some_and(|owner| {
                    candidates[owner].whole_file && candidates[owner].file == parsed.file
                });
                file.omit.extend(
                    self.owning
                        .iter()
                        .filter(|&&owner| Some(owner) != kept)
                        .map(|&owner| &candidates[owner])
                        .filter(|owner| !owner.whole_file && owner.file == parsed.file)
                        .map(|owner| owner.span),
                );
                // TST-1: a module's tests and examples are its own, and
                // no case of another module meets them. The surviving
                // source's analysis has checked them. A test that uses
                // the store stays: its keys are the program's (TIME-8).
                // So does one with a candidate: an option has one kind in
                // a module's candidates and its tests' (GEN-6). An example
                // is a test (SDOC-9). The analyser reads a file's examples
                // as one tree, so they are kept or left out together.
                if other_module {
                    if !examples_meet_other_modules(parsed) {
                        file.examples.clear();
                    }
                    file.omit.extend(
                        parsed
                            .root
                            .descendants()
                            .filter(|node| ast::TestDecl::cast(node.clone()).is_some())
                            .filter(|test| !meets_other_modules(test))
                            .map(|test| test.span()),
                    );
                }
                Some(file)
            })
            .collect()
    }

    /// What names the case `owner` owns (TST-15, TST-21):
    /// `module.path::name` for a test; the file, the line the owner
    /// starts on and a few words for it otherwise.
    pub fn identity(&self, sources: &SourceMap, owner: usize) -> String {
        let owner = &self.candidates[owner];
        match &owner.test {
            Some((module, name)) => format!("{module}::{name}"),
            None => format!(
                "{}:{} {}",
                sources.file(owner.file).name(),
                owner.start_line + 1,
                owner.label
            ),
        }
    }

    /// The identities of the named tests that own a case.
    pub fn rejected_tests(&self, sources: &SourceMap) -> Vec<String> {
        self.owning
            .iter()
            .filter(|&&owner| self.candidates[owner].test.is_some())
            .map(|&owner| self.identity(sources, owner))
            .collect()
    }

    /// How the case `owner` owns is selected (TST-14, TST-17).
    pub fn selection(&self, owner: usize) -> CaseSelection {
        let candidate = &self.candidates[owner];
        match candidate.test {
            Some(_) => CaseSelection::Named {
                integration: candidate.integration,
            },
            None => CaseSelection::Always,
        }
    }

    /// The file the case `owner` owns is written in.
    pub fn file(&self, owner: usize) -> FileId {
        self.candidates[owner].file
    }

    /// Step 4 of TST-13: each case of `chosen`, positions in `candidates`
    /// of owners, put back alone beside its surviving module. Gives the
    /// outcome of each and the errors its annotations met, in the order
    /// `chosen` gives them.
    ///
    /// The surviving source a scope of cases is checked beside is
    /// analysed once, in the tests' view, and its cases checked against
    /// that on several threads. `whole`, the whole surviving source so
    /// analysed, serves a scope that narrows nothing. Where a scope's
    /// surviving source is rejected, no case is checked and its errors
    /// are given instead: the caller decides what they mean (TST-14).
    pub fn check_cases(
        &self,
        sources: &SourceMap,
        files: &[ParsedFile],
        chosen: &[usize],
        whole: Option<&RejectionChecks<'_>>,
    ) -> Result<Vec<(usize, Outcome, Vec<Diagnostic>)>, Diagnostics> {
        let mut by_scope: Vec<(Scope<'_>, Vec<usize>)> = Vec::new();
        for &owner in chosen {
            let scope = self.scope_of(files, owner);
            match by_scope.iter_mut().find(|(of, _)| *of == scope) {
                Some((_, owners)) => owners.push(owner),
                None => by_scope.push((scope, vec![owner])),
            }
        }
        let mut outcomes = Vec::new();
        for (scope, owners) in by_scope {
            // Declared here so that the analysis below may borrow them
            // for as long as `checks` is used.
            let surviving_files;
            let analysed;
            let checks = match whole {
                Some(whole) if !self.narrows(files, &scope) => whole,
                _ => {
                    surviving_files = self.without_in(files, None, &scope);
                    let mut reported = Diagnostics::new();
                    analysed = analyse_for_rejections(&surviving_files, &mut reported).1;
                    if reported.has_errors() {
                        let mut rejected = Diagnostics::new();
                        for error in errors(&reported) {
                            rejected.emit(error.clone());
                        }
                        return Err(rejected);
                    }
                    &analysed
                }
            };
            // A file owner is analysed afresh with its file put back,
            // from parsed files, which stay on this thread (TST-18).
            // Every other case restores its item in `checks`, which the
            // threads share.
            let (whole_files, items): (Vec<usize>, Vec<usize>) = owners
                .into_iter()
                .partition(|&owner| self.candidates[owner].whole_file);
            for owner in whole_files {
                let mut reported = Diagnostics::new();
                analyse(&self.without_in(files, Some(owner), &scope), &mut reported);
                let (outcome, expected) = self.judge(sources, owner, &reported);
                outcomes.push((owner, outcome, expected));
            }
            outcomes.extend(self.check_items(sources, checks, &items));
        }
        // Back in the order asked for.
        outcomes.sort_by_key(|(owner, _, _)| chosen.iter().position(|of| of == owner));
        Ok(outcomes)
    }

    /// The item cases `owners`, each restored in `checks` (TST-13), on
    /// as many threads as there are processors, up to eight.
    fn check_items(
        &self,
        sources: &SourceMap,
        checks: &RejectionChecks<'_>,
        owners: &[usize],
    ) -> Vec<(usize, Outcome, Vec<Diagnostic>)> {
        let check = |owner: usize| {
            let candidate = &self.candidates[owner];
            let mut reported = Diagnostics::new();
            checks.check(Location::new(candidate.file, candidate.span), &mut reported);
            let (outcome, expected) = self.judge(sources, owner, &reported);
            (owner, outcome, expected)
        };
        let threads = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8)
            .min(owners.len());
        if threads <= 1 {
            return owners.iter().map(|&owner| check(owner)).collect();
        }
        // Each thread takes the next case not yet taken, so a slow case
        // holds up no other. `thread::scope` lets the threads borrow
        // `checks` and `self`, and joins them all before it returns.
        let next = AtomicUsize::new(0);
        let mut outcomes = Vec::new();
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    std::thread::Builder::new()
                        .stack_size(self.stack)
                        .spawn_scoped(scope, || {
                            let mut done = Vec::new();
                            loop {
                                let at = next.fetch_add(1, Ordering::Relaxed);
                                let Some(&owner) = owners.get(at) else {
                                    return done;
                                };
                                done.push(check(owner));
                            }
                        })
                        .expect("a thread to check rejection cases on")
                })
                .collect();
            for worker in workers {
                // A panic in a worker carries on here, as if there had
                // been no thread.
                outcomes.extend(
                    worker
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
                );
            }
        });
        outcomes
    }

    /// What `owner`'s case is checked beside (TST-13): its module's group
    /// and its module's tests; for a case of core, of a global group, or
    /// of a file whose module line could not be read, every module.
    fn scope_of(&self, files: &[ParsedFile], owner: usize) -> Scope<'_> {
        let file = self.candidates[owner].file;
        let Some(of) = files
            .iter()
            .position(|parsed| parsed.file == file)
            .map(|index| &self.scopes[index])
        else {
            return Scope::PROGRAM;
        };
        Scope {
            group: of.group,
            module: of.module.as_deref(),
        }
    }

    /// True when `scope` leaves out a file, or a test or an example, that
    /// the whole program has.
    fn narrows(&self, files: &[ParsedFile], scope: &Scope<'_>) -> bool {
        files.iter().zip(&self.scopes).any(|(parsed, of)| {
            !scope.takes(of)
                || (scope.other_module(of)
                    && ((!parsed.examples.is_empty() && !examples_meet_other_modules(parsed))
                        || parsed.root.descendants().any(|node| {
                            ast::TestDecl::cast(node.clone()).is_some()
                                && !parsed.omit.contains(&node.span())
                                && !meets_other_modules(&node)
                        })))
        })
    }

    /// The outcome of `owner`'s case, from what checking it `reported`:
    /// its errors and the lexer's and parser's inside it, matched one to
    /// one with its annotations (TST-13). Gives the errors annotations
    /// met too.
    fn judge(
        &self,
        sources: &SourceMap,
        owner: usize,
        reported: &Diagnostics,
    ) -> (Outcome, Vec<Diagnostic>) {
        let mut unexpected: Vec<Diagnostic> = self.front_end_of[owner].clone();
        unexpected.extend(errors(reported).cloned());
        let mut missing: Vec<Expectation> = self
            .owned
            .iter()
            .filter(|(of, _)| *of == owner)
            .map(|(_, expectation)| expectation.clone())
            .collect();

        // TST-13: "Every primary diagnostic must match one annotation
        // exactly by category, code, file, and next-line location; every
        // annotation must match once."
        let mut expected = Vec::new();
        unexpected.retain(|diagnostic| {
            let met = missing.iter().position(|expectation| {
                meets(sources, &self.match_regions, diagnostic, expectation)
            });
            match met {
                // The annotation is used up, and the error is expected:
                // `false` drops it from `unexpected`.
                Some(position) => {
                    missing.remove(position);
                    expected.push(diagnostic.clone());
                    false
                }
                None => true,
            }
        });
        let outcome = if missing.is_empty() && unexpected.is_empty() {
            Outcome::Passed
        } else {
            Outcome::Failed {
                missing,
                unexpected,
            }
        };
        (outcome, expected)
    }
}

/// What a case is checked beside.
#[derive(Debug, PartialEq, Eq)]
struct Scope<'a> {
    /// The group of modules it takes; `None` for every module.
    group: Option<usize>,
    /// The module whose tests and examples it takes; `None` for every
    /// module's.
    module: Option<&'a str>,
}

impl Scope<'_> {
    /// The whole program, every test in it.
    const PROGRAM: Scope<'static> = Scope {
        group: None,
        module: None,
    };

    /// Whether the scope takes the file `of` describes.
    fn takes(&self, of: &FileScope) -> bool {
        self.group.is_none() || of.group.is_none() || of.group == self.group
    }

    /// Whether the file `of` describes is of another module than the
    /// scope's, so that its tests are not the scope's.
    fn other_module(&self, of: &FileScope) -> bool {
        self.module
            .is_some_and(|own| of.module.as_deref().is_some_and(|module| module != own))
    }
}

/// What a file is to the scope of a case (TST-13).
struct FileScope {
    /// The path of its module or application; `None` where its first
    /// line could not be read as one.
    module: Option<String>,
    /// The group of connected modules its module is in; `None` for a
    /// file every case is checked with: core's, one of a global group,
    /// and one with no module read.
    group: Option<usize>,
}

/// For each file, by its position: its module, and the group of modules
/// a case of it is checked with (TST-13).
///
/// Two modules are linked when one writes a `use` of the other: of its
/// path, or of a path it begins (UNIT-2, GEN-4b). A link holds either way
/// round, and the linked modules form groups. A group with a module that
/// gives a core operator a candidate meets every case, as core does
/// (UNIT-11, GEN-6): its files are in no group. Of the other groups,
/// those that use the store are one group (TIME-8). Core and a file with
/// no module or application line read are in no group too.
fn scopes(files: &[ParsedFile]) -> Vec<FileScope> {
    let path_of = |parsed: &ParsedFile| {
        let source = ast::SourceFile::cast(parsed.root.clone())?;
        let path = source
            .module_decl()
            .and_then(|module| module.path())
            .or_else(|| source.application_decl().and_then(|app| app.path()))?;
        Some(path.dotted())
    };
    let modules: Vec<Option<String>> = files.iter().map(path_of).collect();
    let is_core = |module: Option<&str>| module == Some(hgl_analyser::Program::CORE);
    // GEN-4b, GEN-6: core's operators, every module's to call and to
    // give candidates.
    let core_operators: HashSet<String> = files
        .iter()
        .zip(&modules)
        .filter(|(parsed, module)| parsed.compiler_supplied || is_core(module.as_deref()))
        .flat_map(|(parsed, _)| {
            parsed
                .root
                .descendants()
                .filter_map(ast::OperatorDecl::cast)
        })
        .filter_map(|operator| operator.name())
        .map(|name| name.text().to_string())
        .collect();
    // Each file of a module other than core: its module's path, every
    // `use` it or one of its examples writes, an owner's among them,
    // whether it gives a core operator a candidate, and whether it may
    // use the store.
    struct Read<'a> {
        path: &'a str,
        imports: Vec<String>,
        candidate: bool,
        store: bool,
    }
    let read: Vec<Option<Read<'_>>> = files
        .iter()
        .zip(&modules)
        .map(|(parsed, path)| {
            let path = path.as_deref()?;
            if parsed.compiler_supplied || is_core(Some(path)) {
                return None;
            }
            let trees = std::iter::once(&parsed.root)
                .chain(parsed.examples.iter().map(|example| &example.test));
            let nodes: Vec<hgl_parser::SyntaxNode> =
                trees.flat_map(|tree| tree.descendants()).collect();
            Some(Read {
                path,
                imports: nodes
                    .iter()
                    .filter_map(|node| ast::UseDecl::cast(node.clone()))
                    .filter_map(|import| import.path())
                    .map(|path| path.dotted())
                    .collect(),
                // GEN-4b, NATIVE-1: an `impl` function and a `native
                // impl` one are each a candidate.
                candidate: nodes.iter().any(|node| {
                    candidate_name(node).is_some_and(|name| core_operators.contains(&name))
                }),
                store: uses_store(&parsed.root.text().to_string()),
            })
        })
        .collect();
    let mut paths: Vec<&str> = read.iter().flatten().map(|read| read.path).collect();
    paths.sort_unstable();
    paths.dedup();
    // Union-find over the module paths: `parent[i]` leads to the
    // representative of the group of `paths[i]`.
    let mut parent: Vec<usize> = (0..paths.len()).collect();
    fn root(parent: &mut [usize], mut at: usize) -> usize {
        while parent[at] != at {
            parent[at] = parent[parent[at]];
            at = parent[at];
        }
        at
    }
    fn join(parent: &mut [usize], a: usize, b: usize) {
        let (a, b) = (root(parent, a), root(parent, b));
        parent[a] = b;
    }
    let position = |path: &str| paths.binary_search(&path).ok();
    for read in read.iter().flatten() {
        let from = position(read.path).expect("every module path is listed");
        for import in &read.imports {
            for (to, module) in paths.iter().enumerate() {
                let named = import == module
                    || import
                        .strip_prefix(module)
                        .is_some_and(|rest| rest.starts_with('.'));
                if named {
                    join(&mut parent, from, to);
                }
            }
        }
    }
    // The groups every case meets: those with a candidate of a core
    // operator.
    let global_roots: HashSet<usize> = read
        .iter()
        .flatten()
        .filter(|read| read.candidate)
        .filter_map(|read| position(read.path))
        .map(|at| root(&mut parent, at))
        .collect();
    let global: Vec<bool> = (0..paths.len())
        .map(|at| global_roots.contains(&root(&mut parent, at)))
        .collect();
    // TIME-8: a store key keeps one type in the whole program. A global
    // group is with every case already.
    let mut stored: Vec<usize> = read
        .iter()
        .flatten()
        .filter(|read| read.store)
        .filter_map(|read| position(read.path))
        .filter(|&at| !global[at])
        .collect();
    stored.sort_unstable();
    stored.dedup();
    for pair in stored.windows(2) {
        join(&mut parent, pair[0], pair[1]);
    }
    read.iter()
        .zip(&modules)
        .map(|(read, module)| {
            let group = read
                .as_ref()
                .and_then(|read| position(read.path))
                .filter(|&at| !global[at])
                .map(|at| root(&mut parent, at));
            FileScope {
                module: module.clone(),
                group,
            }
        })
        .collect()
}

/// The operator `node` gives a candidate of, when it is an `impl`
/// function or a `native impl` one (GEN-4b, NATIVE-1).
fn candidate_name(node: &hgl_parser::SyntaxNode) -> Option<String> {
    let name = match ast::FnDecl::cast(node.clone()) {
        Some(function) => function.is_impl().then(|| function.name())?,
        None => {
            let native = ast::NativeFnDecl::cast(node.clone())?;
            native.is_impl().then(|| native.name())?
        }
    };
    Some(name?.text().to_string())
}

/// Whether another module's case meets `test` (TST-1, TST-13): it may use
/// the store, whose keys are the program's (TIME-8), or gives a candidate,
/// whose options are one kind in every candidate of its operator (GEN-6).
fn meets_other_modules(test: &hgl_parser::SyntaxNode) -> bool {
    uses_store(&test.text().to_string())
        || test
            .descendants()
            .any(|node| candidate_name(&node).is_some())
}

/// Whether another module's case meets one of `parsed`'s documentation
/// examples, as [`meets_other_modules`] says of a test (SDOC-9), and so
/// meets them all: they are one tree to the analyser.
fn examples_meet_other_modules(parsed: &ParsedFile) -> bool {
    parsed
        .examples
        .iter()
        .any(|example| meets_other_modules(&example.test))
}

/// Whether `text` may use the global store (TIME-8, CAP-6): it names
/// `global_state`, or calls `put`, `get` or `has`. A file's documentation
/// examples are in its text too. More is taken than is used.
fn uses_store(text: &str) -> bool {
    if text.contains("global_state") {
        return true;
    }
    ["put", "get", "has"].iter().any(|name| {
        text.match_indices(name).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            let after = text[at + name.len()..].trim_start().chars().next();
            !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
                && matches!(after, Some('(' | '<'))
        })
    })
}

/// A stack on which analysing `files` does not overflow: the analyser's
/// for trees as deep as the deepest of them, and no less than for the
/// default limits (`hgl_analyser::stack_size`).
fn stack(files: &[ParsedFile]) -> usize {
    let mut deepest = 0;
    for parsed in files {
        // Depth-first, with a list of its own rather than the call
        // stack, which a deep tree would exhaust.
        let mut pending = vec![(parsed.root.clone(), 1)];
        while let Some((node, depth)) = pending.pop() {
            deepest = deepest.max(depth);
            pending.extend(node.children().map(|child| (child, depth + 1)));
        }
    }
    let limits = hgl_parser::Limits {
        nesting: deepest.max(hgl_parser::Limits::DEFAULT.nesting),
        tree_depth: deepest.max(hgl_parser::Limits::DEFAULT.tree_depth),
    };
    hgl_analyser::stack_size(limits).max(limits.stack_size())
}
