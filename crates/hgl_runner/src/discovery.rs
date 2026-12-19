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
//! module and those it can meet. A module meets another only through a
//! `use`, either way round (UNIT-2; a candidate of an imported operator
//! stands in the module that imports it, GEN-4b), and every module
//! meets core (UNIT-11). So a case is checked with the files of the
//! modules its module is connected to by imports, and core's, and not
//! with every module of the program. That is what keeps a check of a
//! tree of many modules and cases short.

use std::collections::HashMap;
use std::sync::Arc;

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
    /// For each file, by its position among the files, the group of
    /// modules connected by imports its module is in; `None` for a file
    /// every case is checked with: core's, and one whose module line
    /// could not be read.
    groups: Vec<Option<usize>>,
    /// For each file, by its position, the path of its module; `None`
    /// for one whose module line could not be read.
    modules: Vec<Option<String>>,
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
        let (groups, modules) = groups(files);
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
            groups,
            modules,
        }
    }

    /// Step 3 of TST-13: `files` with every owner left out but `kept`.
    /// With `kept` `None`, this is the surviving source (TST-13, TST-18).
    pub fn without(&self, files: &[ParsedFile], kept: Option<usize>) -> Vec<ParsedFile> {
        self.without_in(files, kept, &Scope::Program)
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
            .zip(self.groups.iter().zip(&self.modules))
            .filter_map(|((parsed, source), (group, module))| {
                let other_module = match scope {
                    Scope::Program => false,
                    Scope::Module {
                        group: of,
                        module: own,
                    } => {
                        if group.is_some() && group != of {
                            return None;
                        }
                        module.as_deref().is_some_and(|module| Some(module) != *own)
                    }
                };
                Some((parsed, source, other_module))
            })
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
                // source's analysis has checked them.
                if other_module {
                    file.examples.clear();
                    file.omit.extend(
                        parsed
                            .root
                            .descendants()
                            .filter_map(ast::TestDecl::cast)
                            .map(|test| test.syntax().span()),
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
    /// The surviving source of each group of modules is analysed once,
    /// and its cases checked against that. An error of that analysis is
    /// added to `surviving`, and the group's cases are then not checked:
    /// the surviving source is rejected (TST-14). `whole`, the whole
    /// surviving source analysed for rejections, is used for a group
    /// that is the whole program.
    pub fn check_cases(
        &self,
        sources: &SourceMap,
        files: &[ParsedFile],
        chosen: &[usize],
        whole: Option<&RejectionChecks<'_>>,
        surviving: &mut Diagnostics,
    ) -> Vec<(usize, Outcome, Vec<Diagnostic>)> {
        let index_of = |file: FileId| files.iter().position(|parsed| parsed.file == file);
        // A case is checked within its module's group, beside its
        // module's tests; an owner in a file with no module line read,
        // beside the whole program.
        let scope_of = |owner: usize| match index_of(self.candidates[owner].file) {
            Some(index) if self.modules[index].is_some() => Scope::Module {
                group: self.groups[index],
                module: self.modules[index].as_deref(),
            },
            _ => Scope::Program,
        };
        let mut by_scope: Vec<(Scope<'_>, Vec<usize>)> = Vec::new();
        for &owner in chosen {
            let scope = scope_of(owner);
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
                        for error in errors(&reported) {
                            if !surviving.as_slice().contains(error) {
                                surviving.emit(error.clone());
                            }
                        }
                        continue;
                    }
                    &analysed
                }
            };
            for owner in owners {
                let (outcome, expected) = self.check_case(sources, files, checks, owner, &scope);
                outcomes.push((owner, outcome, expected));
            }
        }
        // Back in the order asked for.
        outcomes.sort_by_key(|(owner, _, _)| chosen.iter().position(|of| of == owner));
        outcomes
    }

    /// True when `scope` leaves out a file, or a test or an example, that
    /// the whole program has.
    fn narrows(&self, files: &[ParsedFile], scope: &Scope<'_>) -> bool {
        let Scope::Module {
            group: of,
            module: own,
        } = scope
        else {
            return false;
        };
        files
            .iter()
            .zip(self.groups.iter().zip(&self.modules))
            .any(|(parsed, (group, module))| {
                let other_group = group.is_some() && group != of;
                let other_module = module.as_deref().is_some_and(|module| Some(module) != *own);
                other_group
                    || (other_module
                        && (!parsed.examples.is_empty()
                            || parsed.root.descendants().any(|node| {
                                node.kind() == hgl_parser::SyntaxKind::TestDecl
                                    && !parsed.omit.contains(&node.span())
                            })))
            })
    }

    /// One case: `owner` put back beside the surviving source of its
    /// `group`, which `checks` holds.
    fn check_case(
        &self,
        sources: &SourceMap,
        files: &[ParsedFile],
        checks: &RejectionChecks<'_>,
        owner: usize,
        scope: &Scope<'_>,
    ) -> (Outcome, Vec<Diagnostic>) {
        let candidate = &self.candidates[owner];
        let mut reported = Diagnostics::new();
        if candidate.whole_file {
            // TST-18: this file was absent from the surviving source.
            analyse(&self.without_in(files, Some(owner), scope), &mut reported);
        } else {
            // TST-13: restore one item in the same set of files.
            checks.check(Location::new(candidate.file, candidate.span), &mut reported);
        }
        let mut unexpected: Vec<Diagnostic> = self.front_end_of[owner].clone();
        unexpected.extend(errors(&reported).cloned());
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
#[derive(PartialEq, Eq)]
enum Scope<'a> {
    /// Every file of the program.
    Program,
    /// The files of one group of modules connected by imports, and
    /// those in none; the tests and examples of `module`'s files alone.
    Module {
        /// The group; `None` for a module in none, core.
        group: Option<usize>,
        /// The case's module.
        module: Option<&'a str>,
    },
}

/// For each file, by its position: the group of modules connected by
/// imports its module is in, and its module's path (TST-13). An import
/// joins the module that writes it and each module whose path is the
/// imported path or begins it. Core's files, compiler-supplied or
/// given, and a file with no module or application line it can be read
/// by, are in no group: every case is checked with them (UNIT-11).
fn groups(files: &[ParsedFile]) -> (Vec<Option<usize>>, Vec<Option<String>>) {
    let path_of = |parsed: &ParsedFile| {
        let source = ast::SourceFile::cast(parsed.root.clone())?;
        let path = source
            .module_decl()
            .and_then(|module| module.path())
            .or_else(|| source.application_decl().and_then(|app| app.path()))?;
        Some(path.dotted())
    };
    let modules: Vec<Option<String>> = files.iter().map(path_of).collect();
    let read: Vec<Option<(String, Vec<String>)>> = files
        .iter()
        .zip(&modules)
        .map(|(parsed, path)| {
            let path = path.clone()?;
            if parsed.compiler_supplied || path == hgl_analyser::Program::CORE {
                return None;
            }
            // Every `use` of the file, an owner's among them.
            let imports = parsed
                .root
                .descendants()
                .filter_map(ast::UseDecl::cast)
                .filter_map(|import| import.path())
                .map(|path| path.dotted())
                .collect();
            Some((path, imports))
        })
        .collect();
    let mut paths: Vec<&str> = read
        .iter()
        .flatten()
        .map(|(path, _)| path.as_str())
        .collect();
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
    let position = |path: &str| paths.binary_search(&path).ok();
    for (path, imports) in read.iter().flatten() {
        let from = position(path).expect("every module path is listed");
        for import in imports {
            for (to, module) in paths.iter().enumerate() {
                let named = import == module
                    || import
                        .strip_prefix(module)
                        .is_some_and(|rest| rest.starts_with('.'));
                if named {
                    let (a, b) = (root(&mut parent, from), root(&mut parent, to));
                    parent[a] = b;
                }
            }
        }
    }
    let groups = read
        .iter()
        .map(|file| {
            let (path, _) = file.as_ref()?;
            Some(root(&mut parent, position(path)?))
        })
        .collect();
    (groups, modules)
}
