//! Finds a program's rejection cases and checks one (TST-12, TST-13,
//! TST-18): the one selection that `hgl test` and the commands that
//! check or build a program ([`crate::check_program`]) share.
//!
//! [`Discovery::of`] reads every annotation, finds the owner of each, and
//! gives each lexer and parser error to the owner it is inside or to the
//! surviving source. [`Discovery::without`] is the source with owners
//! left out, and [`Discovery::check_cases`] checks each owner put back.
//!
//! TST-13 checks an owner "alongside the surviving module". Each case is
//! checked beside the whole surviving source, every module (TST-23), test
//! and documentation example of it (TST-24): what a case meets is the program's to
//! say (imports, candidates, store keys and the tests that use them,
//! UNIT-2, GEN-4b, GEN-6, TIME-12), and the whole of it is analysed once
//! and shared. The cases are checked on several threads.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hgl_analyser::{Kept, ParsedFile, Program, RejectionChecks, analyse_with, codes};
use hgl_diagnostics::{Diagnostic, Diagnostics, Location, Severity};
use hgl_parser::ast::{AstNode, TestDecl};
use hgl_parser::{HasSpan, SyntaxNode};
use hgl_source::{FileId, SourceFile, SourceMap, Span};
use serde::{Deserialize, Serialize};

use crate::annotation::{self, MatchRegion};
use crate::owner::{Owner, file_owner, owner_of, owner_of_error, owners};
use crate::{
    CaseKind, CaseSelection, CaseSite, Expectation, Outcome, Place, Problem, errors, meets,
};

/// A case as the sources write it, found before analysis or execution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrittenCase {
    /// Executable or rejection (TST-15).
    pub kind: CaseKind,
    /// How a run selects it (TST-14, TST-17).
    pub selection: CaseSelection,
    /// Where a run's results place it.
    pub place: Place,
    /// The lines that are the case's own, counted from 1: those of a test, of
    /// an example's fence, or of a rejection's owner with its annotations,
    /// their target lines, and the tail of a file that cut the final item short
    /// (TST-12). A whole file is one case's where its header is annotated
    /// (TST-18).
    pub lines: RangeInclusive<usize>,
}

/// The lines, counted from 1, from the first token of `node` to its last.
/// Blank lines and comments before an item can be part of its node.
fn code_lines(source: &SourceFile, node: &SyntaxNode) -> Option<RangeInclusive<usize>> {
    let mut tokens = node
        .descendants_with_tokens()
        .filter_map(|part| part.into_token())
        .filter(|token| !token.kind().is_trivia());
    let first = tokens.next()?;
    let last = tokens.last().unwrap_or_else(|| first.clone());
    Some(source.line_number(first.span().start)..=source.line_number(last.span().start))
}

/// TST-12 to TST-15, TST-17: collect the name and position of each case as
/// [`written_cases`] does, including integration cases only when requested.
/// An example that no module declares has an empty name.
pub fn inventory(
    sources: &SourceMap,
    files: &[ParsedFile],
    diagnostics: &Diagnostics,
    integration: bool,
) -> Vec<(CaseKind, CaseSite)> {
    named_cases(sources, files, diagnostics)
        .into_iter()
        .filter(|(case, _)| {
            integration || case.selection != CaseSelection::Named { integration: true }
        })
        .map(|(case, site)| (case.kind, site))
        .collect()
}

/// TST-12 to TST-15, TST-17: every case of the sources before analysis or
/// execution, integration cases among them. Read owners from annotations
/// independently of the list of cases sent for checking. They have no names:
/// that of an example counts those of its whole module (SDOC-9), and `files`
/// can be a part of one.
pub fn written_cases(
    sources: &SourceMap,
    files: &[ParsedFile],
    diagnostics: &Diagnostics,
) -> Vec<WrittenCase> {
    named_cases(sources, files, diagnostics)
        .into_iter()
        .map(|(case, _)| case)
        .collect()
}

/// Each written case, and its site with the name that `files` give it.
fn named_cases(
    sources: &SourceMap,
    files: &[ParsedFile],
    diagnostics: &Diagnostics,
) -> Vec<(WrittenCase, CaseSite)> {
    let parsed = Discovery::of(sources, files, diagnostics);
    let mut cases = Vec::new();
    let mut omitted = HashMap::<_, HashSet<_>>::new();
    let line_of = |expectation: &Expectation| {
        let at = expectation.at;
        sources.file(at.file).line_number(at.span.start)
    };
    // An annotation applies to `expectation.line` (counted from 0), which
    // follows the annotation itself (TST-12).
    let mut last_annotated: HashMap<usize, usize> = HashMap::new();
    for (index, expectation) in &parsed.owned {
        let end = line_of(expectation).max(expectation.line + 1);
        last_annotated
            .entry(*index)
            .and_modify(|last| *last = (*last).max(end))
            .or_insert(end);
    }
    for (index, expectation) in &parsed.owned {
        let owner = &parsed.candidates[*index];
        // The annotations are in source order, so an owner's first comes first.
        if omitted.entry(owner.file).or_default().insert(owner.span) {
            let site = parsed.site(sources, *index);
            // An owner's lines are counted from 0. A final item cut short by
            // the end of the file owns every line after it to EOF (TST-12).
            let mut end = last_annotated[index].max(owner.lines.end() + 1);
            if owner.ends_file && parsed.cut_short.contains(&owner.file) {
                end = end.max(sources.file(owner.file).line_count() as usize);
            }
            let case = WrittenCase {
                kind: CaseKind::Rejection,
                selection: parsed.selection(*index),
                place: site.place.clone(),
                lines: line_of(expectation).min(owner.lines.start() + 1)..=end,
            };
            cases.push((case, site));
        }
    }
    // SDOC-9: an example is named after what its comment documents, and is
    // numbered where its module has several of one name.
    let has_examples = files
        .iter()
        .any(|file| !file.compiler_supplied && !file.examples.is_empty());
    let named: HashMap<Location, String> = if has_examples {
        let mut surviving = parsed.without(files, None);
        surviving.retain(|file| !file.compiler_supplied);
        hgl_analyser::declared_tests(&surviving)
            .into_iter()
            .map(|(_, name, at)| (at, name))
            .collect()
    } else {
        HashMap::new()
    };
    for file in files.iter().filter(|file| !file.compiler_supplied) {
        // SDOC-9: a member's example belongs to the omitted outer item too.
        let left_out = omitted.get(&file.file);
        let survives = |span: Span| {
            !left_out
                .into_iter()
                .flatten()
                .any(|outer| outer.start <= span.start && span.end <= outer.end)
        };
        if !survives(file.root.span()) {
            continue; // TST-18: one case for the entire file.
        }
        let tests = file
            .root
            .descendants()
            .filter_map(TestDecl::cast)
            .filter(|test| survives(test.syntax().span()))
            .filter_map(|test| {
                let name = test.name()?;
                let text = name.text().to_string();
                let integration = test.is_integration();
                Some((name.span(), text, integration, test.syntax().clone()))
            });
        // SDOC-9: an opening fence identifies its example even when two
        // declarations share a name. The example's syntax runs from that
        // fence to the closing one.
        let examples = file
            .examples
            .iter()
            .filter(|example| survives(example.owner.span()))
            .map(|example| {
                let name = named.get(&Location::new(file.file, example.at));
                let name = name.cloned().unwrap_or_default();
                (example.at, name, false, example.test.clone())
            });
        let source = sources.file(file.file);
        let module = crate::unit_path(&file.root);
        for (at, name, integration, node) in tests.chain(examples) {
            let line = source.line_number(at.start);
            let site = CaseSite {
                module: module.clone(),
                name,
                place: Place::new(sources, file.file, at.start),
            };
            let case = WrittenCase {
                kind: CaseKind::Executable,
                selection: CaseSelection::Named { integration },
                place: site.place.clone(),
                lines: code_lines(source, &node).unwrap_or(line..=line),
            };
            cases.push((case, site));
        }
    }
    cases
}

/// A rejection declaration or file before analysis, for indexing source comments.
pub struct RejectionSource {
    /// The file containing the owner.
    pub file: FileId,
    /// From the first non-trivia byte through the end of the owner.
    pub span: Span,
    /// Bare declaration name, if present.
    pub name: Option<String>,
    /// Description beginning with the declaration keyword.
    pub label: String,
    /// Whether the rejected test belongs to the integration tier (TST-17).
    pub integration: bool,
}

/// TST-12, TST-18: expose the runner's rejection boundaries to source checks.
/// An unowned annotation would make the index incomplete.
pub fn rejection_sources(
    sources: &SourceMap,
    files: &[ParsedFile],
    diagnostics: &Diagnostics,
) -> Result<Vec<RejectionSource>, Vec<Problem>> {
    let found = Discovery::of(sources, files, diagnostics);
    if !found.problems.is_empty() {
        return Err(found.problems);
    }
    Ok(found
        .owning
        .iter()
        .map(|&index| {
            let owner = &found.candidates[index];
            RejectionSource {
                file: owner.file,
                span: Span::new(owner.start, owner.span.end),
                name: owner.name.clone(),
                label: owner.label.clone(),
                integration: owner.integration,
            }
        })
        .collect())
}

/// TST-15: the identity a run prints for each rejection case.
pub fn rejection_identities(
    sources: &SourceMap,
    files: &[ParsedFile],
    diagnostics: &Diagnostics,
) -> Vec<String> {
    let found = Discovery::of(sources, files, diagnostics);
    let cases = found.owning.iter();
    cases.map(|&case| found.identity(sources, case)).collect()
}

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
    /// Files where an error at the end of the file cut the final item short
    /// (TST-12, TST-13).
    cut_short: HashSet<FileId>,
    /// Each file's text blocks and comments, for the line an error inside
    /// one is matched at (TST-13).
    match_regions: HashMap<FileId, Vec<MatchRegion>>,
    /// The lexer's and parser's errors inside each owner, by position in
    /// `candidates`.
    front_end_of: Vec<Diagnostics>,
    /// The lexer's and parser's diagnostics outside every owner: the
    /// surviving source's.
    pub surviving_front_end: Diagnostics,
    /// For each of `surviving_front_end`, its position among the
    /// diagnostics [`Discovery::of`] was given. They ascend.
    surviving_origins: Vec<usize>,
    /// Each file's text, shared by every analysis of a case.
    shared_sources: Vec<Arc<hgl_source::SourceFile>>,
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
        let cut_short: HashSet<FileId> = errors(front_end)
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
        let mut front_end_of = vec![Diagnostics::new(); candidates.len()];
        let mut surviving_front_end = Diagnostics::new();
        let mut surviving_origins = Vec::new();
        for (origin, diagnostic) in front_end.as_slice().iter().enumerate() {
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
                        front_end_of[owner].emit(diagnostic.clone());
                    }
                }
                _ => {
                    surviving_front_end.emit(diagnostic.clone());
                    surviving_origins.push(origin);
                }
            }
        }

        // Attach each file's `hgl_source::SourceFile` once via `Arc` so
        // every rejection-case analysis shares the line table and text
        // without copying.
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
            cut_short,
            match_regions,
            front_end_of,
            surviving_front_end,
            surviving_origins,
            shared_sources,
            stack: stack(files),
        }
    }

    /// TST-12: each annotation whose code neither the catalogue lists nor
    /// its module accepts (ERR-16), once `program`, the surviving source, is
    /// analysed. The module is the one the case is checked in: with the owner
    /// put back, which can bring the module's `errors` block, or a file that
    /// is the whole of it (TST-18). Only a code the surviving module does not
    /// accept asks for that analysis.
    pub fn unaccepted_codes(
        &self,
        files: &[ParsedFile],
        kept: &Kept,
        program: &Program,
    ) -> Vec<Problem> {
        let accepts = |program: &Program, expectation: &Expectation| {
            program.modules.iter().any(|module| {
                let mut files = module.files.iter();
                files.any(|file| file.file == expectation.at.file)
                    && module.accepts_code(&expectation.code)
            })
        };
        let pending: Vec<&(usize, Expectation)> = self
            .owned
            .iter()
            .filter(|(_, expectation)| {
                annotation::listed_only(expectation) && !accepts(program, expectation)
            })
            .collect();
        let owners: BTreeSet<usize> = pending.iter().map(|(owner, _)| *owner).collect();
        // One owner's program at a time: each is as large as the whole
        // surviving source, and only its answers are kept.
        let mut refused: HashSet<Location> = HashSet::new();
        for owner in owners {
            let restored = analyse_with(
                &self.without(files, Some(owner)),
                kept,
                &mut Diagnostics::new(),
            );
            let own = pending.iter().filter(|(of, _)| *of == owner);
            refused.extend(
                own.filter(|(_, expectation)| !accepts(&restored, expectation))
                    .map(|(_, expectation)| expectation.at),
            );
        }
        pending
            .into_iter()
            .filter(|(_, expectation)| refused.contains(&expectation.at))
            .map(|(_, expectation)| {
                Problem::at(
                    expectation.at,
                    format!(
                        "invalid `expect-error` annotation: `{}` is no code of the diagnostic \
                         catalogue in category `{}`, and no accepted code of this module (TST-12)",
                        expectation.code,
                        expectation.category.as_str()
                    ),
                )
            })
            .collect()
    }

    /// The surviving source's diagnostics among the first `count` that
    /// [`Discovery::of`] was given: what is left without those a caller
    /// put after them.
    pub fn surviving_among_first(&self, count: usize) -> Diagnostics {
        // The origins ascend, so those to keep come first, and a binary
        // search finds how many they are.
        let kept = self.surviving_origins.partition_point(|&origin| {
            #[cfg(test)]
            ORIGIN_READS.set(ORIGIN_READS.get() + 1);
            origin < count
        });
        let mut surviving = self.surviving_front_end.clone();
        surviving.truncate(kept);
        surviving
    }

    /// Step 3 of TST-13: `files` with every owner left out but `kept`.
    /// With `kept` `None`, this is the surviving source (TST-13, TST-18).
    pub fn without(&self, files: &[ParsedFile], kept: Option<usize>) -> Vec<ParsedFile> {
        let candidates = &self.candidates;
        files
            .iter()
            .zip(&self.shared_sources)
            .filter_map(|(parsed, source)| {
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
                Some(file)
            })
            .collect()
    }

    /// What names the case `owner` owns (TST-15, TST-21):
    /// `module.path::name` for a test; the file, the line the owner
    /// starts on and a few words for it otherwise.
    pub fn identity(&self, sources: &SourceMap, owner: usize) -> String {
        let owner = &self.candidates[owner];
        if owner.test {
            format!(
                "{}::{}",
                owner.module,
                owner.name.as_deref().expect("named test")
            )
        } else {
            let source = sources.file(owner.file);
            format!(
                "{}:{} {}",
                source.name(),
                source.line_number(owner.start),
                owner.label
            )
        }
    }

    /// The rejection owner before its identity is formatted (TST-15, TST-21).
    pub fn site(&self, sources: &SourceMap, owner: usize) -> crate::CaseSite {
        let item = &self.candidates[owner];
        crate::CaseSite {
            module: item.module.clone(),
            name: item.name.as_ref().unwrap_or(&item.label).clone(),
            place: crate::Place::new(sources, item.file, item.start),
        }
    }

    /// The identities of the named tests that own a case.
    pub fn rejected_tests(&self, sources: &SourceMap) -> Vec<String> {
        self.owning
            .iter()
            .filter(|&&owner| self.candidates[owner].test)
            .map(|&owner| self.identity(sources, owner))
            .collect()
    }

    /// How the case `owner` owns is selected (TST-14, TST-17).
    pub fn selection(&self, owner: usize) -> CaseSelection {
        let candidate = &self.candidates[owner];
        if candidate.test {
            CaseSelection::Named {
                integration: candidate.integration,
            }
        } else {
            CaseSelection::Always
        }
    }

    /// The file the case `owner` owns is written in.
    pub fn file(&self, owner: usize) -> FileId {
        self.candidates[owner].file
    }

    /// Step 4 of TST-13: each case of `chosen`, positions in `candidates`
    /// of owners, put back alone beside the surviving source.
    ///
    /// `checks` is the whole surviving source analysed in the tests'
    /// view, which every case is checked beside: a case meets what the
    /// whole program has (TST-13). `baseline` is what that analysis
    /// reported. It has no error unless a documentation example causes one
    /// and the command reads no example (SDOC-6): each such error is then
    /// the surviving source's, not a case's, and no case is judged by it.
    ///
    /// `passed_over` are the examples in which an error is no case's
    /// (TST-24): [`surviving_examples`] for a command that reads none, and
    /// nothing for any other.
    pub fn check_cases(
        &self,
        sources: &SourceMap,
        files: &[ParsedFile],
        chosen: &[usize],
        checks: &RejectionChecks<'_>,
        baseline: &Diagnostics,
        passed_over: &Places,
    ) -> CheckedCases {
        #[cfg(test)]
        OWNERS_SENT.set(chosen.len());
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        // The places the baseline warns of are its own to report: a case's
        // copy of one is not kept.
        let known: HashSet<Location> = (brackets(baseline)).map(|found| found.primary).collect();
        let judge = |owner, case: &Restored<'_>, mut reported| {
            case.errors(&mut reported);
            // TST-24: what an owner causes in an example is reported only by
            // a command that reads the examples.
            if !passed_over.by_file.is_empty() {
                let mut kept = Diagnostics::new();
                let all = reported
                    .as_slice()
                    .iter()
                    .map(|found| (found, found.primary));
                let outside = all.filter(|(_, at)| !passed_over.contain(at.file, at.span));
                kept.extend(outside.map(|(found, _)| found.clone()));
                reported = kept;
            }
            let (outcome, expected) = self.judge(sources, owner, &reported, baseline);
            let new: Vec<Diagnostic> = (brackets(&reported))
                .filter(|found| !known.contains(&found.primary))
                .cloned()
                .collect();
            (owner, outcome, expected, new)
        };
        let mut outcomes = self.each_case(files, chosen, checks, threads.min(8), &judge);
        // The threads have counted in `passed_over`, which they share.
        #[cfg(test)]
        PLACE_READS.set(PLACE_READS.get() + passed_over.reads.load(Ordering::Relaxed));
        // Back in the order asked for.
        outcomes.sort_by_key(|(owner, ..)| chosen.iter().position(|of| of == owner));
        // One place warns once, whichever cases met it.
        let mut warnings = Vec::new();
        let mut met = HashSet::new();
        let outcomes = (outcomes.into_iter())
            .map(|(owner, outcome, expected, found)| {
                for warning in found {
                    if met.insert(warning.primary) {
                        warnings.push(warning);
                    }
                }
                (owner, outcome, expected)
            })
            .collect();
        CheckedCases { outcomes, warnings }
    }

    /// Puts each case of `chosen` back alone and gives it to `read`, with
    /// its owner and the owner's front-end diagnostics: an analysis needs
    /// those errors before it starts, to suppress what follows from them
    /// (ERR-9). Uses up to `threads` threads; the results are in no order.
    fn each_case<T: Send>(
        &self,
        files: &[ParsedFile],
        chosen: &[usize],
        checks: &RejectionChecks<'_>,
        threads: usize,
        read: &(impl Fn(usize, &Restored<'_>, Diagnostics) -> T + Sync),
    ) -> Vec<T> {
        // A file owner is analysed afresh with its file put back, from
        // parsed files, which stay on this thread (TST-18). Every other
        // case restores its item in `checks`, which the threads share.
        let (whole_files, items): (Vec<usize>, Vec<usize>) = chosen
            .iter()
            .partition(|&&owner| self.candidates[owner].whole_file);
        let front_end = |owner: usize| self.front_end_of[owner].clone();
        let mut results = Vec::new();
        for owner in whole_files {
            let case = Restored::File(checks, self.without(files, Some(owner)));
            results.push(read(owner, &case, front_end(owner)));
        }
        let next = AtomicUsize::new(0);
        // Each worker takes the next case not yet taken, so a slow case
        // holds up no other.
        let work = || {
            let mut done = Vec::new();
            loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(&owner) = items.get(at) else {
                    return done;
                };
                let candidate = &self.candidates[owner];
                let at = Location::new(candidate.file, candidate.span);
                done.push(read(owner, &Restored::Item(checks, at), front_end(owner)));
            }
        };
        results.extend(on_threads(threads.min(items.len()), self.stack, &work));
        results
    }

    /// The outcome of `owner`'s case, from what checking it `reported`:
    /// its front-end and analysis errors, excluding baseline errors,
    /// matched one to one with its annotations (TST-13). Gives
    /// the errors annotations met too.
    fn judge(
        &self,
        sources: &SourceMap,
        owner: usize,
        reported: &Diagnostics,
        baseline: &Diagnostics,
    ) -> (Outcome, Vec<Diagnostic>) {
        // Each error of the surviving source, reported again beside the
        // case, is the surviving source's (see `check_cases`).
        let mut surviving: Vec<&Diagnostic> = errors(baseline).collect();
        let mut unexpected: Vec<Diagnostic> = errors(reported)
            .filter(|error| match surviving.iter().position(|of| of == error) {
                Some(at) => {
                    surviving.swap_remove(at);
                    false
                }
                None => true,
            })
            .cloned()
            .collect();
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

/// Places in files that are looked up by what they contain. Those of one
/// file do not overlap, so the place that can contain a span is the last one
/// that starts no later, and a binary search finds it.
#[derive(Default)]
pub(crate) struct Places {
    /// Each file's places, ascending. A file with none is not listed.
    by_file: HashMap<FileId, Vec<Span>>,
    /// The places that lookups read, on any thread.
    #[cfg(test)]
    reads: AtomicUsize,
}

impl Places {
    /// The places `spans` in each file, in any order.
    fn new(files: impl IntoIterator<Item = (FileId, Vec<Span>)>) -> Places {
        let mut places = Places::default();
        for (file, mut spans) in files {
            if spans.is_empty() {
                continue;
            }
            spans.sort_unstable_by_key(|span| span.start);
            debug_assert!(spans.windows(2).all(|pair| pair[0].end <= pair[1].start));
            places.by_file.insert(file, spans);
        }
        places
    }

    /// Whether `span` of `file` is written in one of the places.
    fn contain(&self, file: FileId, span: Span) -> bool {
        let Some(places) = self.by_file.get(&file) else {
            return false;
        };
        let after = places.partition_point(|place| {
            self.count_read();
            place.start <= span.start
        });
        after.checked_sub(1).is_some_and(|last| {
            self.count_read();
            span.end <= places[last].end
        })
    }

    /// Counts a place read, for the tests of how much work a lookup is.
    fn count_read(&self) {
        #[cfg(test)]
        self.reads.fetch_add(1, Ordering::Relaxed);
    }
}

/// Where the documentation examples of `surviving` are written, the source
/// that [`Discovery::without`] gives. The example of an owner left out goes
/// with its owner (SDOC-9), and is none of them: an error in it is its case's.
pub(crate) fn surviving_examples(surviving: &[ParsedFile]) -> Places {
    use hgl_parser::HasSpan;
    let omitted = Places::new(surviving.iter().map(|file| (file.file, file.omit.clone())));
    let examples = Places::new(surviving.iter().map(|file| {
        let kept = (file.examples.iter())
            .filter(|example| !omitted.contain(file.file, example.owner.span()))
            .map(|example| example.test.span());
        (file.file, kept.collect::<Vec<_>>())
    }));
    #[cfg(test)]
    PLACE_READS.set(PLACE_READS.get() + omitted.reads.into_inner());
    examples
}

/// The warnings `reported` that brackets are read as a set or a dictionary
/// (EXPR-9).
fn brackets(reported: &Diagnostics) -> impl Iterator<Item = &Diagnostic> {
    (reported.as_slice().iter())
        .filter(|found| found.code.as_str() == codes::local::SEQUENCE_BRACES_EXPECTED)
}

/// What [`Discovery::check_cases`] finds.
pub struct CheckedCases {
    /// Each owner with its case's outcome and the errors its annotations
    /// met, in the order the owners were given.
    pub outcomes: Vec<(usize, Outcome, Vec<Diagnostic>)>,
    /// The warnings that brackets are read as a set or a dictionary (EXPR-9)
    /// which the baseline does not have, each place once: those in the cases'
    /// own source, and those at a default that only a case's call makes one.
    /// A case is asked for its errors alone, and its author is still to be
    /// told what will be refused (#4064).
    pub warnings: Vec<Diagnostic>,
}

/// A case put back beside the surviving source, not yet analysed.
enum Restored<'a> {
    /// The analysed surviving source, and the same source with the file that
    /// is the case (TST-18).
    File(&'a RejectionChecks<'a>, Vec<ParsedFile>),
    /// The analysed surviving source, and the item that is the case.
    Item(&'a RejectionChecks<'a>, Location),
}

impl Restored<'_> {
    /// Adds the case's errors to `reported`. A case is judged by its errors
    /// (TST-13), so no ties between candidates are looked for, which only
    /// warn (GEN-6h). The warnings of brackets (EXPR-9) are still among what
    /// it adds. Gives whether the analyser read the case whole.
    fn errors(&self, reported: &mut Diagnostics) -> bool {
        match self {
            Restored::File(checks, files) => checks.check_file_errors(files, reported),
            Restored::Item(checks, at) => checks.check_errors(*at, reported),
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Origins [`Discovery::surviving_among_first`] reads to part the
    /// surviving diagnostics.
    pub(crate) static ORIGIN_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Places that lookups in [`Places`] read to part the errors in examples
    /// from the cases', whichever thread judged the case.
    pub(crate) static PLACE_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Runs `work` on `threads` threads of `stack` bytes each, and gives
/// what they gave together. Each call of `work` takes its share of a
/// queue they have in common, so any number of threads does it all.
/// Where the system starts fewer threads than asked, or none, the work
/// is done by those it starts, or on this thread.
fn on_threads<T: Send>(
    threads: usize,
    stack: usize,
    work: &(impl Fn() -> Vec<T> + Sync),
) -> Vec<T> {
    if threads <= 1 {
        return work();
    }
    let mut done = Vec::new();
    // `thread::scope` lets the threads borrow `work`, and joins them all
    // before it returns.
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map_while(|_| {
                std::thread::Builder::new()
                    .stack_size(stack)
                    .spawn_scoped(scope, work)
                    .ok()
            })
            .collect();
        if workers.is_empty() {
            done = work();
        }
        for worker in workers {
            // A panic in a worker carries on here, as if there had been
            // no thread.
            done.extend(
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            );
        }
    });
    done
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

#[cfg(test)]
mod error_tests;

#[cfg(test)]
thread_local! {
    // This records the input to judging on the caller's thread, before workers start.
    pub(crate) static OWNERS_SENT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::{Discovery, on_threads, surviving_examples, written_cases};
    use crate::CaseKind;
    use crate::test_support::Parsed;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The work of a queue of `count` items, each doubled, in order.
    fn doubled(threads: usize, stack: usize, count: usize) -> Vec<usize> {
        let next = AtomicUsize::new(0);
        let work = || {
            let mut done = Vec::new();
            loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                if at >= count {
                    return done;
                }
                done.push(at * 2);
            }
        };
        let mut done = on_threads(threads, stack, &work);
        done.sort_unstable();
        done
    }

    /// TST-24: a file with no example of a surviving declaration is not in
    /// the index, so the diagnostics of a case are not copied to be parted.
    #[test]
    fn a_file_with_no_surviving_example_is_not_indexed() {
        let example = "/** One.\n\nExamples:\n    ```hgl\n    assert true\n    ```\n*/\n";
        let owned = format!(
            "module m\n# expect-error(type, \"type.mismatch\")\n\
             {example}const fn owned() -> i64 => \"text\"\n"
        );
        let kept = "const fn kept() -> i64 => 1\n";
        for (text, examples, indexed) in [
            (format!("{owned}{kept}"), 1, 0),
            (format!("{owned}{example}{kept}"), 2, 1),
        ] {
            let parsed = Parsed::of(&text);
            assert!(parsed.front_end.is_empty(), "{:?}", parsed.front_end);
            assert_eq!(parsed.files[0].examples.len(), examples, "{text}");
            let discovery = Discovery::of(&parsed.sources, &parsed.files, &parsed.front_end);
            assert_eq!(discovery.owning.len(), 1, "{text}");
            let surviving = discovery.without(&parsed.files, None);
            let places = surviving_examples(&surviving);
            assert_eq!(places.by_file.len(), indexed, "{text}");
        }
    }

    /// TST-12: a rejection case's lines cover its annotations' target lines
    /// and, when EOF cut the final item short, every trailing line to EOF; a
    /// non-cut-short final item ends at its own last line.
    #[test]
    fn written_case_lines_cover_targets_and_cut_short_tail() {
        let lines_of = |text: &str| {
            let parsed = Parsed::of(text);
            let cases = written_cases(&parsed.sources, &parsed.files, &parsed.front_end);
            let case = cases
                .into_iter()
                .find(|case| case.kind == CaseKind::Rejection)
                .expect("a rejection case");
            case.lines
        };

        assert_eq!(
            lines_of(concat!(
                "module m\n",
                "test survives { assert true }\n",
                "fn open() {\n",
                "    # expect-error(parse, \"syntax.expected_token\")\n",
                "# trailing\n",
            )),
            3..=6
        );
        assert_eq!(
            lines_of(concat!(
                "module m\n",
                "test survives { assert true }\n",
                "fn open() {\n",
                "    # expect-error(parse, \"syntax.expected_token\")\n",
                "    # expect-error(parse, \"comment.unclosed\")\n",
                "    /* never closed\n",
            )),
            3..=7
        );
        assert_eq!(
            lines_of(concat!(
                "module m\n",
                "# expect-error(type, \"type.mismatch\")\n",
                "const fn wrong() -> i64 => true\n",
                "# trailing\n",
            )),
            2..=3
        );
        assert_eq!(
            lines_of(concat!(
                "module m\n",
                "fn ok() {}\n",
                "# expect-error(parse, \"syntax.expected_token\")\n",
            )),
            2..=4
        );
    }

    #[test]
    fn work_is_shared_among_threads() {
        assert_eq!(
            doubled(4, 1 << 20, 9),
            (0..9).map(|at| at * 2).collect::<Vec<_>>()
        );
    }

    /// A system that starts no thread of the stack asked for leaves the
    /// work to the calling thread, which does it all: no panic.
    #[test]
    fn work_is_done_here_when_no_thread_starts() {
        let refused = std::thread::Builder::new().stack_size(1 << 60).spawn(|| ());
        assert!(refused.is_err(), "the system starts a thread of that stack");
        assert_eq!(doubled(4, 1 << 60, 5), vec![0, 2, 4, 6, 8]);
    }
}
