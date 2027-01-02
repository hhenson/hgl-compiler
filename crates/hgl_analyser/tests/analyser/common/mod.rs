//! Helpers shared by the analyser integration test targets.

// Keep shared helpers available to every test module without making each
// module's particular subset determine this module's warnings.
#![allow(dead_code)]

pub mod groups;

use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use hgl_analyser::hir::{Body, Callee, Expr, ExprKind, Node, walk_statement_nodes};
use hgl_analyser::{Detail, Kept, ParsedFile, Program, analyse_production, analyse_with};
use hgl_diagnostics::{Diagnostics, catalogue, render};
use hgl_inputs::source::{Parsed, ProgramSources, parse_sources_as_written};
use hgl_lexer::{TokenKind, lex};
use hgl_parser::documentation::{documented_comment_spans, owner_line_spans, parse_examples};
use hgl_parser::{Entry, Limits};
use hgl_source::{SourceMap, Span};

/// Core resolved once for every program of a test target (UNIT-11).
pub static KEPT: Kept = Kept::new();

/// Parse one input as the driver does, leaving source attachment to the caller.
pub fn parse_file(
    sources: &mut SourceMap,
    name: &str,
    text: &str,
    diagnostics: &mut Diagnostics,
) -> ParsedFile {
    let file = sources.add(name, text).expect("a source file");
    let tree = hgl_parser::parse_file(
        sources,
        file,
        Entry::SourceFile,
        Limits::default(),
        diagnostics,
    );
    let mut parsed = ParsedFile::new(file, &tree);
    // As the driver marks them: Core's own source is not warned of.
    parsed.compiler_supplied = name.starts_with("<core>/");
    parsed
}

/// Include the mandatory Core module (UNIT-11) and keep front-end reports in order.
pub fn with_core(
    sources: &mut SourceMap,
    text: &str,
    diagnostics: &mut Diagnostics,
) -> Vec<ParsedFile> {
    let mut parsed = inputs(sources, &[("m.hgl", text)], diagnostics);
    parsed.extend(supplied_core(sources, diagnostics));
    parsed
}

/// Parses `text`, which starts `module m`, once and analyses it twice into one
/// sink (ERR-9). After each reading the report with `code` is the only one,
/// and `check` is given module `m` and the number of the reading.
pub fn read_twice(text: &str, code: &str, mut check: impl FnMut(&hgl_analyser::Module, usize)) {
    let mut diagnostics = Diagnostics::new();
    let parsed = with_core(&mut SourceMap::new(), text, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    for read in 1..=2 {
        let program = hgl_analyser::analyse(&parsed, &mut diagnostics);
        let codes: Vec<&str> = (diagnostics.as_slice().iter())
            .map(|report| report.code.as_str())
            .collect();
        assert_eq!(codes, [code], "read {read}: {text}");
        check(program.module("m").expect("the module exists"), read);
    }
}

/// [`with_core`] for a program of several files, each a name and its text,
/// which parses. Core's files are marked as the compiler's own.
pub fn files_with_core(
    sources: &mut SourceMap,
    files: &[(&str, &str)],
    diagnostics: &mut Diagnostics,
) -> Vec<ParsedFile> {
    let mut parsed = inputs(sources, files, diagnostics);
    parsed.extend(supplied_core(sources, diagnostics));
    for file in &mut parsed[files.len()..] {
        file.compiler_supplied = true;
    }
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    parsed
}

/// Runs an analysis that observes calls beside the ordinary one, from the
/// diagnostics so far, and holds the two to one another: the same reports
/// and the same typed program. Gives what the observing one gives.
pub fn beside_ordinary<T>(
    diagnostics: &mut Diagnostics,
    ordinary: impl FnOnce(&mut Diagnostics) -> Program,
    observing: impl FnOnce(&mut Diagnostics) -> (Program, T),
) -> (Program, T) {
    let mut plain = diagnostics.clone();
    let ordinary = ordinary(&mut plain);
    let (program, observed) = observing(diagnostics);
    assert_eq!(*diagnostics, plain);
    assert_eq!(ordinary.modules.len(), program.modules.len());
    for (before, after) in ordinary.modules.iter().zip(&program.modules) {
        assert_eq!(before.bodies, after.bodies);
        assert_eq!(before.constants, after.constants);
        assert_eq!(before.test_bodies, after.test_bodies);
        assert_eq!(before.defaults, after.defaults);
        assert_eq!(before.expectations, after.expectations);
    }
    (program, observed)
}

fn inputs(
    sources: &mut SourceMap,
    files: &[(&str, &str)],
    diagnostics: &mut Diagnostics,
) -> Vec<ParsedFile> {
    files
        .iter()
        .map(|&(name, text)| {
            let input = parse_file(sources, name, text, diagnostics);
            let source = sources.file(input.file).clone();
            input.with_source(source)
        })
        .collect()
}

/// UNIT-11: only the compiler's own inputs qualify, never a caller's
/// replacement, even one with exactly the same display names.
fn supplied_core(sources: &mut SourceMap, diagnostics: &mut Diagnostics) -> Vec<ParsedFile> {
    if let Some(base) = hgl_inputs::source::CoreBase::shared() {
        let mut files = base.attach(sources);
        // The test helper has always supplied core without driver omissions.
        for file in &mut files {
            file.omit.clear();
        }
        files
    } else {
        inputs(sources, &hgl_analyser::CORE_FILES, diagnostics)
    }
}

/// UNIT-11, TST-18: these checks keep every file. The driver must count
/// even an annotated or recovered `module core` when reading the program.
fn check_inputs(files: &[(&str, &str)]) -> Parsed {
    let inputs = ProgramSources {
        files: files
            .iter()
            .map(|&(name, text)| (name.to_owned(), text.as_bytes().to_vec()))
            .collect(),
        trees: Default::default(),
    };
    let mut parsed =
        parse_sources_as_written(&inputs, Limits::default(), false).expect("test sources");
    // Preserve parse_file's warning policy for explicit core fixtures.
    for (input, (name, _)) in parsed.files.iter_mut().zip(files) {
        input.compiler_supplied = name.starts_with("<core>/");
    }
    // As in supplied_core, tests control their own omissions.
    for input in &mut parsed.files[files.len()..] {
        input.omit.clear();
    }
    parsed
}

/// Parse a complete source file with runnable examples (SDOC-9).
pub fn clean_file(name: &str, text: &str) -> Option<ParsedFile> {
    clean(name, text, Entry::SourceFile)
}

/// Parses `text` as `entry`, with its runnable documentation examples
/// (SDOC-9), or `None` when lexing or parsing reports anything.
fn clean(name: &str, text: &str, entry: Entry) -> Option<ParsedFile> {
    let mut sources = SourceMap::new();
    let file = sources.add(name, text).expect("a source file");
    let mut diagnostics = Diagnostics::new();
    let tree = hgl_parser::parse_file(&sources, file, entry, Limits::default(), &mut diagnostics);
    let parsed_root = tree.syntax();
    let limits = Limits::default();
    let examples = parse_examples(&sources, file, &parsed_root, limits, &mut diagnostics);
    let mut parsed = ParsedFile::new(file, &tree).with_source(sources.file(file).clone());
    parsed.examples = examples;
    diagnostics.is_empty().then_some(parsed)
}

/// A fenced block as a clean parse: a file, a run of declarations, or a
/// run of statements as a function's body, whichever parses cleanly
/// first. Files are not read this way.
pub fn clean_parse(name: &str, text: &str) -> Option<ParsedFile> {
    clean(name, text, Entry::SourceFile)
        .or_else(|| clean(name, text, Entry::Declarations))
        .or_else(|| {
            let wrapped = format!("module sample\nfn sample() {{\n{text}}}\n");
            clean(name, &wrapped, Entry::SourceFile)
        })
}

/// One diagnostic, reduced to what tests compare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Where it points, as `file:line:column`.
    pub at: String,
    /// The source text covered by the primary span.
    pub primary: String,
    /// The category and code, for example `name/name.duplicate`. A code
    /// local to this compiler has `local:` before it.
    pub code: String,
    /// The rule cited, for example `UNIT-12`.
    pub rule: &'static str,
    /// The message.
    pub message: String,
    /// The lines of help under the message, without the rule.
    pub notes: Vec<String>,
    /// Related spans and their labels.
    pub related: Vec<hgl_diagnostics::Related>,
}

impl Finding {
    /// Whether it is among those of [`Checked::judging`].
    fn judges(&self) -> bool {
        self.rule != "GEN-16i"
    }
}

/// What the compiler makes of a program.
pub struct Checked {
    /// The analysed program.
    pub program: Program,
    /// The analyser's diagnostics, in order of file name and position.
    pub findings: Vec<Finding>,
    /// The lexer and parser diagnostics, in order of file name and position.
    pub front_end_findings: Vec<Finding>,
    /// How many diagnostics the lexer and parser reported.
    pub front_end_errors: usize,
    /// Every diagnostic as `hgl` prints it; empty when there are none.
    pub report: String,
    /// The sources, for looking up positions.
    pub sources: SourceMap,
    /// True when the driver supplied the bundled core (UNIT-11, TST-18).
    pub core_supplied: bool,
    /// True when the analyser reported an error. A warning does not
    /// reject the source (ERR-1).
    pub rejected: bool,
}

impl Checked {
    /// The modules the program itself holds, in path order: every
    /// module but core's where the compiler supplied that.
    pub fn modules(&self) -> Vec<&hgl_analyser::Module> {
        self.program
            .modules
            .iter()
            .filter(|module| !(self.core_supplied && module.path == Program::CORE))
            .collect()
    }

    /// Each finding as `file:line:column code rule`, for comparing in one
    /// assertion.
    pub fn summary(&self) -> Vec<String> {
        self.findings
            .iter()
            .map(|finding| format!("{} {} {}", finding.at, finding.code, finding.rule))
            .collect()
    }

    /// The findings apart from the warnings of a `requires` that does not
    /// match its body (GEN-16i): a stub of these tests often states what its
    /// body does not use, or uses with an option the test is about.
    /// `requirement_matches_body.rs` tests the warnings.
    pub fn judging(&self) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(|finding| finding.judges())
    }

    /// [`Checked::summary`] of [`Checked::judging`].
    pub fn judged(&self) -> Vec<String> {
        self.judging()
            .map(|finding| format!("{} {} {}", finding.at, finding.code, finding.rule))
            .collect()
    }

    /// GEN-7b: a use is admitted or has a single missing operator candidate.
    #[track_caller]
    pub fn assert_operator_admission(&self, admitted: bool) {
        let codes: Vec<_> = self
            .judging()
            .map(|finding| finding.code.as_str())
            .collect();
        let expected: &[&str] = if admitted {
            &[]
        } else {
            &["operator/operator.no_candidate"]
        };
        assert_eq!(codes, expected, "{}", self.report);
    }

    /// Asserts that the errors are `calls` ambiguous operator calls and
    /// nothing else (GEN-5). Warnings are left out.
    #[track_caller]
    pub fn assert_ambiguous(&self, calls: usize) {
        let errors: Vec<_> = self
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .filter(|code| {
                // A code of the compiler alone is written `local:warning/...`.
                let code = code.strip_prefix("local:").unwrap_or(code);
                !code.starts_with("warning/")
            })
            .collect();
        assert_eq!(
            errors,
            vec!["operator/operator.ambiguous"; calls],
            "{}",
            self.report
        );
    }

    /// The names module `path` is waiting on the prelude for.
    pub fn prelude_names(&self, path: &str) -> Vec<&str> {
        self.program
            .module(path)
            .expect("the module exists")
            .prelude_names
            .iter()
            .map(|name| name.name.as_str())
            .collect()
    }
}

/// Lexes, parses and analyses a program given as `(file name, text)`
/// pairs. The lexer and parser must accept every file.
pub fn check(files: &[(&str, &str)]) -> Checked {
    let checked = check_with(files, |_, _| Vec::new());
    assert_eq!(
        checked.front_end_errors, 0,
        "the lexer and parser accept the files:\n{}",
        checked.report
    );
    checked
}

/// As [`check`], for files the parser may reject.
pub fn check_broken(files: &[(&str, &str)]) -> Checked {
    check_with(files, |_, _| Vec::new())
}

/// Checks `files`, isolating every rejection owner in files whose origin
/// ends with any suffix in `isolated` against surviving source (TST-13)
/// while checking the remaining files together.
pub fn check_broken_isolated(files: &[(&str, &str)], isolated: &[&str]) -> Checked {
    let Parsed {
        sources,
        files: parsed_base,
        diagnostics: front_end,
        supplied,
        ..
    } = check_inputs(files);

    // Collect every owner whose lines hold a `# expect-error` target.
    let mut rejection_owners: Vec<(usize, std::ops::RangeInclusive<usize>, Span)> = Vec::new();
    let mut isolated_indices: Vec<usize> = Vec::new();
    for (file_idx, (name, text)) in files.iter().enumerate() {
        let targets: Vec<usize> = expected_rejections(text)
            .into_iter()
            .map(|(line, _)| line)
            .collect();
        if targets.is_empty() {
            continue;
        }
        let is_isolated = isolated.iter().any(|suffix| name.ends_with(suffix));
        for (lines, span) in owner_spans(text) {
            if targets.iter().any(|line| lines.contains(line)) {
                let idx = rejection_owners.len();
                rejection_owners.push((file_idx, lines, span));
                if is_isolated {
                    isolated_indices.push(idx);
                }
            }
        }
    }

    let without = |kept: Option<usize>, only_isolated: bool| -> Vec<_> {
        parsed_base
            .iter()
            .enumerate()
            .map(|(file_idx, base)| {
                let mut file = base.clone();
                if only_isolated {
                    file.omit.extend(
                        isolated_indices
                            .iter()
                            .map(|&idx| &rejection_owners[idx])
                            .filter(|(owner_file, _, _)| *owner_file == file_idx)
                            .map(|(_, _, span)| *span),
                    );
                } else {
                    file.omit.extend(
                        rejection_owners
                            .iter()
                            .enumerate()
                            .filter(|&(idx, (owner_file, _, _))| {
                                *owner_file == file_idx && Some(idx) != kept
                            })
                            .map(|(_, &(_, _, span))| span),
                    );
                }
                file
            })
            .collect()
    };

    let format_findings =
        |slice: &[hgl_diagnostics::Diagnostic], require_rule: bool| -> Vec<Finding> {
            let mut items = slice.to_vec();
            items.sort_by_key(|diagnostic| {
                (
                    sources.file(diagnostic.primary.file).name().to_string(),
                    diagnostic.primary.span.start,
                )
            });
            items
                .iter()
                .map(|diagnostic| {
                    let source = sources.file(diagnostic.primary.file);
                    let span = diagnostic.primary.span;
                    let code = diagnostic.code.as_str();
                    let local = !diagnostic.code.is_catalogued();
                    let warned = diagnostic.severity == hgl_diagnostics::Severity::Warning;
                    let category = if warned {
                        "warning"
                    } else {
                        diagnostic.category.as_str()
                    };
                    let rule = if require_rule {
                        diagnostic
                            .rule
                            .expect("every analyser diagnostic cites a rule")
                    } else {
                        diagnostic.rule.unwrap_or("")
                    };
                    Finding {
                        at: format!("{}:{}", source.name(), source.line_col(span.start)),
                        primary: source.slice(span).to_owned(),
                        code: format!("{}{category}/{code}", if local { "local:" } else { "" }),
                        rule,
                        message: diagnostic.message.clone(),
                        notes: diagnostic.notes.clone(),
                        related: diagnostic.related.clone(),
                    }
                })
                .collect()
        };

    let front_end_errors = front_end.len();
    let front_end_findings = format_findings(front_end.as_slice(), false);

    let mut main_diagnostics = front_end.clone();
    let program = analyse_with(&without(None, true), &KEPT, &mut main_diagnostics);
    let mut findings = format_findings(&main_diagnostics.as_slice()[front_end_errors..], true);

    let mut report = if main_diagnostics.is_empty() {
        String::new()
    } else {
        main_diagnostics.sort_by_location();
        render::to_string(&sources, &main_diagnostics)
    };
    let mut rejected = main_diagnostics.has_errors();

    for &idx in &isolated_indices {
        let (owner_file_idx, ref owner_lines, _) = rejection_owners[idx];
        let owner_file = parsed_base[owner_file_idx].file;
        let in_owner = |diagnostic: &hgl_diagnostics::Diagnostic| {
            diagnostic.primary.file == owner_file
                && owner_lines.contains(
                    &(sources
                        .file(owner_file)
                        .line_index(diagnostic.primary.span.start)
                        + 1),
                )
        };
        let mut isolated_diagnostics = Diagnostics::new();
        analyse_with(&without(Some(idx), false), &KEPT, &mut isolated_diagnostics);
        rejected |= isolated_diagnostics.has_errors();
        let owned: Vec<_> = isolated_diagnostics
            .as_slice()
            .iter()
            .filter(|diagnostic| {
                if diagnostic.severity == hgl_diagnostics::Severity::Error {
                    assert!(
                        in_owner(diagnostic),
                        "isolated owner leaked error outside its lines: {}",
                        render::to_string(&sources, &isolated_diagnostics)
                    );
                    true
                } else {
                    in_owner(diagnostic)
                }
            })
            .cloned()
            .collect();
        findings.extend(format_findings(&owned, true));
        if !isolated_diagnostics.is_empty() {
            isolated_diagnostics.sort_by_location();
            if !report.is_empty() {
                report.push('\n');
            }
            report.push_str(&render::to_string(&sources, &isolated_diagnostics));
        }
    }

    Checked {
        program,
        findings,
        front_end_findings,
        front_end_errors,
        report,
        sources,
        core_supplied: supplied != 0,
        rejected,
    }
}

/// Lexes, parses and analyses a program. `omit` is asked, for each file
/// name and text, which declarations to leave out, as byte spans.
///
/// The driver supplies `<core>/...` when no input declares `module core`
/// (UNIT-11). Omitting declarations leaves the file header in place.
pub fn check_with(files: &[(&str, &str)], omit: impl Fn(&str, &str) -> Vec<Span>) -> Checked {
    check_configured(files, omit, None, false)
}

/// As [`check`], for a production build, which judges the tests too (TST-1).
pub fn check_production(files: &[(&str, &str)]) -> Checked {
    check_configured(files, |_, _| Vec::new(), None, true)
}

/// Analyses `files` with the named file marked as a rejection-case owner
/// (TST-18, TST-20).
pub fn check_with_rejection_owner(files: &[(&str, &str)], owner: &str) -> Checked {
    check_configured(files, |_, _| Vec::new(), Some(owner), false)
}

fn check_configured(
    files: &[(&str, &str)],
    omit: impl Fn(&str, &str) -> Vec<Span>,
    rejection_owner: Option<&str>,
    production: bool,
) -> Checked {
    let Parsed {
        sources,
        files: mut parsed,
        mut diagnostics,
        supplied,
        ..
    } = check_inputs(files);
    for (input, &(name, text)) in parsed
        .iter_mut()
        .zip(files.iter().chain(&hgl_analyser::CORE_FILES))
    {
        input.omit = omit(name, text);
        input.rejection_owner = rejection_owner == Some(name);
    }
    let front_end_errors = diagnostics.len();

    let program = if production {
        analyse_production(&parsed, &KEPT, &mut diagnostics)
    } else {
        analyse_with(&parsed, &KEPT, &mut diagnostics)
    };
    let to_findings = |slice: &[hgl_diagnostics::Diagnostic], require_rule: bool| -> Vec<Finding> {
        let mut items = slice.to_vec();
        items.sort_by_key(|diagnostic| {
            (
                sources.file(diagnostic.primary.file).name().to_string(),
                diagnostic.primary.span.start,
            )
        });
        items
            .iter()
            .map(|diagnostic| {
                let source = sources.file(diagnostic.primary.file);
                let span = diagnostic.primary.span;
                assert!(
                    span.start <= span.end && span.end as usize <= source.text().len(),
                    "a diagnostic points inside its file"
                );
                // "A diagnostic uses the catalogued category and code when
                // the specification has one, and is marked local when it has
                // not."
                let code = diagnostic.code.as_str();
                let local = !diagnostic.code.is_catalogued();
                let warned = diagnostic.severity == hgl_diagnostics::Severity::Warning;
                if local {
                    assert!(
                        hgl_analyser::codes::local::ALL.contains(&code),
                        "`{code}` is one of the analyser's local codes"
                    );
                    assert!(
                        catalogue::category_of(code).is_none(),
                        "`{code}` is not marked local when the catalogue has it"
                    );
                } else if warned {
                    assert!(
                        catalogue::is_warning(code),
                        "`{code}` is a row of the warning catalogue"
                    );
                } else if matches!(diagnostic.code, hgl_diagnostics::Code::Listed(_)) {
                    // FN-20: the code of an `expect` line needs no row.
                    assert_eq!(diagnostic.category, hgl_diagnostics::Category::Constraint);
                } else {
                    assert!(
                        catalogue::contains(diagnostic.category, code),
                        "{}/{code} is a row of the diagnostic catalogue",
                        diagnostic.category.as_str()
                    );
                }
                // A warning is written `warning/code`: the catalogue gives
                // it no category.
                let category = if warned {
                    "warning"
                } else {
                    diagnostic.category.as_str()
                };
                let rule = if require_rule {
                    diagnostic
                        .rule
                        .expect("every analyser diagnostic cites a rule")
                } else {
                    diagnostic.rule.unwrap_or("")
                };
                Finding {
                    at: format!("{}:{}", source.name(), source.line_col(span.start)),
                    primary: source.slice(span).to_owned(),
                    code: format!("{}{category}/{code}", if local { "local:" } else { "" }),
                    rule,
                    message: diagnostic.message.clone(),
                    notes: diagnostic.notes.clone(),
                    related: diagnostic.related.clone(),
                }
            })
            .collect()
    };
    let front_end_findings = to_findings(&diagnostics.as_slice()[..front_end_errors], false);
    // The analyser's diagnostics are the ones after the front end's, here
    // put in order of file and position.
    let findings = to_findings(&diagnostics.as_slice()[front_end_errors..], true);
    diagnostics.sort_by_location();
    let rejected = diagnostics.has_errors();
    let report = if diagnostics.is_empty() {
        String::new()
    } else {
        render::to_string(&sources, &diagnostics)
    };
    Checked {
        program,
        findings,
        front_end_findings,
        front_end_errors,
        report,
        sources,
        core_supplied: supplied != 0,
        rejected,
    }
}

/// Checks `files` against the marks in them: a line that ends in
/// `#! code rule` has that one finding, `#! code rule; code rule` those
/// two, and a line with no mark has none. A local code is written
/// `local:category/code`, as in [`Checked::summary`].
#[track_caller]
pub fn marked(files: &[(&str, &str)]) -> Checked {
    marked_among(files, |_| true)
}

/// As [`marked`], of the findings of [`Checked::judging`] alone: a stub that
/// states a requirement its body does not use needs no mark for it.
#[track_caller]
pub fn marked_judging(files: &[(&str, &str)]) -> Checked {
    marked_among(files, Finding::judges)
}

/// [`marked`], of the findings that `counts` holds of.
#[track_caller]
fn marked_among(files: &[(&str, &str)], counts: impl Fn(&Finding) -> bool) -> Checked {
    let mut wanted: Vec<String> = Vec::new();
    for (name, text) in files {
        for (index, line) in split_lines(text).into_iter().enumerate() {
            let Some((_, marks)) = line.split_once("#!") else {
                continue;
            };
            for mark in marks.split(';') {
                wanted.push(format!("{name}:{} {}", index + 1, mark.trim()));
            }
        }
    }
    let checked = check(files);
    let mut found: Vec<String> = checked
        .findings
        .iter()
        .filter(|finding| counts(finding))
        .map(|finding| {
            // `file:line:column`: the marks give no column.
            let (line, _) = finding.at.rsplit_once(':').expect("a position");
            format!("{line} {} {}", finding.code, finding.rule)
        })
        .collect();
    wanted.sort();
    found.sort();
    assert_eq!(found, wanted, "{}", checked.report);
    checked
}

/// Checks one file, `m.hgl`, of module `m`, with the core the compiler
/// is built with. The `module` line is added, so the text given starts
/// on line 2.
pub fn module(text: &str) -> Checked {
    check(&[("m.hgl", &format!("module m\n{text}"))])
}

/// Makes the instances `program` asks for (GEN-2, FN-17), under the
/// hgraph target's limits.
pub fn monomorphise(program: &Program) {
    monomorphise_with_diagnostics(program, &mut Diagnostics::new());
}

/// Returns the instances and records their diagnostics under the same limits (GEN-2, FN-17).
pub fn monomorphise_with_diagnostics(
    program: &Program,
    diagnostics: &mut Diagnostics,
) -> hgl_analyser::Monomorphised {
    let limits = hgl_analyser::CallableLimits {
        size: 200_000,
        total: 2_000_000,
        depth: 512,
        growth: 64,
    };
    hgl_analyser::monomorphise(program, limits, diagnostics)
}

/// The signature and body of the instance of `declaration` a call
/// makes, read from the program's one instance table (GEN-2) once the
/// monomorphisation pass has made the program's instances: `None` where
/// neither the checks nor the pass made it.
pub fn instance(
    program: &Program,
    declaration: (usize, usize),
    generics: &[hgl_analyser::Argument],
    requirements: &[hgl_analyser::hir::Answer],
    inputs: hgl_analyser::InstanceInputs<'_>,
) -> Option<(hgl_analyser::Signature, Body)> {
    monomorphise(program);
    let key = program.instance_key(declaration, generics, requirements, inputs);
    let made = program.instance(program.instances().find(&key)?);
    Some((made.signature().clone(), made.body().clone()))
}

/// The typed body of the function `name` of module `m`.
pub fn body<'a>(checked: &'a Checked, name: &str) -> &'a Body {
    let module = checked.program.module("m").expect("module m exists");
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect("the declaration exists");
    module.bodies[index].as_ref().expect("it has a body")
}

/// Each candidate the body of `function` selects, in order, as its name
/// and parameter types; `lifted` before one a lifted call selects.
pub fn selected(checked: &Checked, function: &str) -> Vec<String> {
    let mut found = Vec::new();
    visit_selected(checked, function, |candidate, signature, lifted| {
        let parameters: Vec<String> = signature
            .parameters
            .iter()
            .map(|parameter| parameter.ty.to_string())
            .collect();
        found.push(format!(
            "{}{}({})",
            if lifted { "lifted " } else { "" },
            candidate.name,
            parameters.join(", ")
        ));
    });
    found
}

/// Visits each selected candidate declaration, its signature and whether its call is lifted.
pub fn visit_selected(
    checked: &Checked,
    function: &str,
    mut visit: impl FnMut(&hgl_analyser::Declaration, &hgl_analyser::Signature, bool),
) {
    visit_selected_of(&checked.program, body(checked, function), &mut visit);
}

/// The same for the body of each instance of `function` of module `m`.
pub fn visit_selected_in_instances(
    checked: &Checked,
    function: &str,
    mut visit: impl FnMut(&hgl_analyser::Declaration, &hgl_analyser::Signature, bool),
) {
    each_instance_body(checked, function, &mut |program, body| {
        visit_selected_of(program, body, &mut visit);
    });
}

fn visit_selected_of(
    program: &Program,
    body: &Body,
    visit: &mut dyn FnMut(&hgl_analyser::Declaration, &hgl_analyser::Signature, bool),
) {
    walk_statement_nodes(&body.statements, &mut |node| {
        let Node::Expression(Expr {
            kind:
                ExprKind::Call {
                    callee:
                        Callee::Candidate {
                            module,
                            declaration,
                            ..
                        },
                    lifted,
                    ..
                },
            ..
        }) = node
        else {
            return;
        };
        let unit = &program.modules[*module];
        let Detail::Callable(signature) = &unit.details[*declaration] else {
            return;
        };
        visit(&unit.declarations[*declaration], signature, *lifted);
    });
}

/// The generic arguments of each call of the function or the candidate
/// `callee` in `caller` of module `m`, one entry for a call.
pub fn call_generics(checked: &Checked, caller: &str, callee: &str) -> Vec<Vec<String>> {
    generics_of_calls(&checked.program, body(checked, caller), callee)
}

/// The same for the calls in the instances of `caller`.
pub fn call_generics_in_instances(
    checked: &Checked,
    caller: &str,
    callee: &str,
) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    each_instance_body(checked, caller, &mut |program, body| {
        found.extend(generics_of_calls(program, body, callee));
    });
    found
}

fn generics_of_calls(program: &Program, body: &Body, callee: &str) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    walk_statement_nodes(&body.statements, &mut |node| {
        if let Node::Expression(Expr {
            kind: ExprKind::Call { callee: called, .. },
            ..
        }) = node
            && let Some((module, declaration)) = called.declaration()
            && program.modules[module].declarations[declaration].name == callee
        {
            found.push(called.generics().iter().map(ToString::to_string).collect());
        }
    });
    found
}

/// Visits the body of each instance of `function` of module `m`.
fn each_instance_body(checked: &Checked, function: &str, visit: &mut dyn FnMut(&Program, &Body)) {
    monomorphise(&checked.program);
    let program = &checked.program;
    let module = program.modules.iter().position(|unit| unit.path == "m");
    let module = module.expect("module m exists");
    let declaration = program.modules[module]
        .declarations
        .iter()
        .position(|declaration| declaration.name == function)
        .expect("the declaration exists");
    let made = program
        .instances()
        .of_declaration((module, declaration))
        .to_vec();
    for id in made {
        visit(program, program.instance(id).body());
    }
}

/// Each candidate that the instances of `function` of module `m` select, its
/// anonymous functions included: its role, its name with its generic
/// arguments, and its parameter types.
pub fn selected_in_instances(checked: &Checked, function: &str) -> Vec<String> {
    let mut found = Vec::new();
    each_instance_body(checked, function, &mut |program, body| {
        candidates_of(program, body, &mut found);
    });
    found
}

/// The types that each instance of `function` of module `m` gives its locals,
/// as `local: type`, and then its dictionary literals.
pub fn types_in_instances(checked: &Checked, function: &str) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    each_instance_body(checked, function, &mut |_, body| {
        let locals = body.locals.iter();
        let mut types: Vec<String> = locals
            .map(|local| format!("{}: {}", local.name, local.ty))
            .collect();
        walk_statement_nodes(&body.statements, &mut |node| {
            if let Node::Expression(value) = node
                && matches!(value.kind, ExprKind::Pairs(_))
            {
                types.push(value.ty.to_string());
            }
        });
        found.push(types);
    });
    found
}

/// The candidates of [`selected_in_instances`] that `body` selects.
fn candidates_of(program: &Program, body: &Body, found: &mut Vec<String>) {
    walk_statement_nodes(&body.statements, &mut |node| {
        let Node::Expression(Expr {
            kind: ExprKind::Call { callee, .. },
            ..
        }) = node
        else {
            if let Node::Expression(value) = node
                && let ExprKind::StaticCallable(callee) = &value.kind
                && let Callee::Anonymous(function) = callee.as_ref()
            {
                candidates_of(program, &function.body, found);
            }
            return;
        };
        let Callee::Candidate {
            module,
            declaration,
            generics,
            ..
        } = callee
        else {
            return;
        };
        let unit = &program.modules[*module];
        let Detail::Callable(signature) = &unit.details[*declaration] else {
            return;
        };
        let candidate = &unit.declarations[*declaration];
        let role = candidate.kind.role().expect("a candidate has a role");
        let generics: Vec<String> = generics.iter().map(ToString::to_string).collect();
        let parameters = signature.parameters.iter();
        let parameters: Vec<String> = parameters.map(|slot| slot.ty.to_string()).collect();
        found.push(format!(
            "{} {}<{}>({})",
            role.as_str(),
            candidate.name,
            generics.join(", "),
            parameters.join(", ")
        ));
    });
}

/// The locals of the function `name` of module `m` as `local: type`,
/// parameters first; `_` for a type that is not known.
pub fn locals(checked: &Checked, name: &str) -> Vec<String> {
    body(checked, name)
        .locals
        .iter()
        .map(|local| format!("{}: {}", local.name, local.ty))
        .collect()
}

/// The span of the first occurrence of `needle` in `text`, up to the end
/// of its line or of its closing brace, whichever `needle` asks for: the
/// span runs from the start of `needle` to the end of `through`.
pub fn span_of(text: &str, needle: &str, through: &str) -> Span {
    let start = text.find(needle).expect("the text holds the needle");
    let end = text[start..]
        .find(through)
        .expect("the text holds the end marker")
        + start
        + through.len();
    Span::new(start as u32, end as u32)
}

// ---- The specification's HGL ----

/// One piece of HGL source and where it came from.
pub struct Sample {
    /// For example `hgl_spec/spec/language/source-text.md:12`.
    pub origin: String,
    /// The source, with LF line breaks.
    pub text: String,
}

/// The `spec/` directory at the workspace root.
pub fn spec_root() -> PathBuf {
    // The workspace root is two levels above the crate.
    hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../spec")
}

/// Collects every file under `directory`, depth first, in name order so
/// the tests visit files in the same order on every machine.
fn files_under(directory: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            // `hgl_core` has its own nested `spec/hgl_spec` submodule; test only top-level `spec/`.
            if !path.ends_with(Path::new("hgl_core").join("spec").join("hgl_spec")) {
                files_under(&path, found);
            }
        } else {
            found.push(path);
        }
    }
}

/// The fenced `hgl` blocks of a Markdown document, each with the 1-based
/// line number of its first line of code.
fn hgl_blocks(markdown: &str) -> Vec<(usize, String)> {
    let mut blocks = Vec::new();
    // `Some((first_line, text_so_far))` while inside a block.
    let mut open: Option<(usize, String)> = None;
    for (index, line) in markdown.lines().enumerate() {
        let fence = line.trim_start().starts_with("```");
        match (&mut open, fence) {
            (None, true) if line.trim() == "```hgl" => open = Some((index + 2, String::new())),
            (Some(_), true) => blocks.extend(open.take()),
            (Some((_, text)), false) => {
                text.push_str(line);
                text.push('\n');
            }
            _ => {}
        }
    }
    blocks
}

/// Reads a file as text with LF line breaks, whatever the checkout wrote.
fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

/// The path of `path` under `spec/`, with `/` on every system.
fn origin(path: &Path) -> String {
    path.strip_prefix(spec_root())
        .unwrap_or(path)
        .display()
        .to_string()
        .replace('\\', "/")
}

/// Every complete module among the pinned specification's examples: the
/// fenced `hgl` blocks of its Markdown that start with a `module` line.
pub fn example_modules() -> Vec<Sample> {
    let mut files = Vec::new();
    files_under(&spec_root(), &mut files);
    let mut samples = Vec::new();
    for path in files {
        if path.extension().is_some_and(|extension| extension == "md") {
            for (line, text) in hgl_blocks(&read(&path)) {
                if text.trim_start().starts_with("module ") {
                    samples.push(Sample {
                        origin: format!("{}:{line}", origin(&path)),
                        text,
                    });
                }
            }
        }
    }
    // An empty corpus means the submodules are not checked out. Passing
    // then would report success for a check that never ran.
    assert!(
        !samples.is_empty(),
        "no HGL found under spec/; run `git submodule update --init`"
    );
    samples
}

/// Every piece of HGL in the pinned specification and core: each
/// fenced `hgl` block of their Markdown and each `.hgl` file.
pub fn spec_hgl() -> Vec<Sample> {
    let mut files = Vec::new();
    files_under(&spec_root(), &mut files);
    let mut samples = Vec::new();
    for path in files {
        match path.extension().and_then(|extension| extension.to_str()) {
            Some("md") => samples.extend(hgl_blocks(&read(&path)).into_iter().map(
                |(line, text)| Sample {
                    origin: format!("{}:{line}", origin(&path)),
                    text,
                },
            )),
            Some("hgl") => samples.push(Sample {
                origin: origin(&path),
                text: read(&path),
            }),
            _ => {}
        }
    }
    assert!(
        !samples.is_empty(),
        "no HGL found under spec/; run `git submodule update --init`"
    );
    samples
}

/// Every `.hgl` file of the workspace's `examples/` (#1216).
pub fn workspace_examples() -> Vec<Sample> {
    let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../examples");
    let mut files = Vec::new();
    files_under(&root, &mut files);
    files
        .iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "hgl"))
        .map(|path| Sample {
            origin: path
                .strip_prefix(&root)
                .unwrap_or(path)
                .display()
                .to_string()
                .replace('\\', "/"),
            text: read(path),
        })
        .collect()
}

/// Every `.hgl` file under `directory` of `spec/`.
pub fn hgl_files(directory: &str) -> Vec<Sample> {
    let mut files = Vec::new();
    files_under(&spec_root().join(directory), &mut files);
    let samples: Vec<Sample> = files
        .iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "hgl"))
        .map(|path| Sample {
            origin: origin(path),
            text: read(path),
        })
        .collect();
    assert!(
        !samples.is_empty(),
        "no HGL found under spec/{directory}; run `git submodule update --init`"
    );
    samples
}

/// Splits `text` into lines at LF, CRLF, or lone CR (LEX-15).
pub fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            lines.push(&text[start..i]);
            if bytes.get(i + 1) == Some(&b'\n') {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else if bytes[i] == b'\n' {
            lines.push(&text[start..i]);
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < text.len() || lines.is_empty() {
        lines.push(&text[start..]);
    }
    lines
}

/// SDOC-1, TST-12/13: match annotations by line and diagnostics by span.
/// Each attached comment has a span, its line and its declaration's line.
fn parse_documented_comments(text: &str) -> Vec<(Span, usize, usize)> {
    let mut sources = SourceMap::new();
    let file = sources.add("<sample>", text).expect("a source file");
    let mut diagnostics = Diagnostics::new();
    let tree = hgl_parser::parse_file(
        &sources,
        file,
        Entry::SourceFile,
        Limits::default(),
        &mut diagnostics,
    );
    let parsed_root = tree.syntax();
    let source = sources.file(file);
    documented_comment_spans(source, &parsed_root)
        .map(|(span, declaration)| (span, source.line_index(span.start), declaration))
        .collect()
}

/// Parses `text` and returns each top-level (or test-context) item's
/// 1-based inclusive line range paired with its byte span.
pub fn owner_spans(text: &str) -> Vec<(std::ops::RangeInclusive<usize>, Span)> {
    let mut sources = SourceMap::new();
    let file = sources.add("<sample>", text).expect("a source file");
    let mut diagnostics = Diagnostics::new();
    let tree = hgl_parser::parse_file(
        &sources,
        file,
        Entry::SourceFile,
        Limits::default(),
        &mut diagnostics,
    );
    let parsed_root = tree.syntax();
    owner_line_spans(sources.file(file), &parsed_root)
}

/// The line, from 1, that a parse error at `line` and `column` of `text`
/// is matched at (TST-13): inside a text block or a comment, the end of the
/// file included where it is left unclosed, the line it begins on. Inside
/// the documentation comment of a declaration that TST-12 sends an
/// annotation past, it is the line the declaration begins on.
pub fn matched_line(text: &str, line: usize, column: usize) -> usize {
    let mut sources = SourceMap::new();
    let file = sources.add("<sample>", text).expect("a source file");
    let source = sources.file(file);
    let at = (line, column);
    let place = |offset: u32| {
        let place = source.line_col(offset);
        (place.line as usize, place.column as usize)
    };
    for token in lex(&sources, file, &mut Diagnostics::new()) {
        let written = source.slice(token.span);
        let closed = match token.kind {
            TokenKind::Str if written.starts_with("\"\"\"") => is_closed_text_block(written),
            TokenKind::BlockComment | TokenKind::DocComment => {
                written.len() >= 4 && written.ends_with("*/")
            }
            _ => continue,
        };
        let (start, end) = (place(token.span.start), place(token.span.end));
        if start <= at && (at < end || (at == end && !closed)) {
            if token.kind != TokenKind::DocComment {
                return start.0;
            }
            // TST-13: a detached comment can share the attached one's line.
            return parse_documented_comments(text)
                .into_iter()
                .find(|(span, _, _)| *span == token.span)
                .map_or(start.0, |(_, _, declaration)| declaration + 1);
        }
    }
    line
}

/// Whether `text`, which begins with `"""`, is a text block that is closed
/// (LEX-25): a last `"""` whose first quote a backslash escapes is no end.
fn is_closed_text_block(text: &str) -> bool {
    let Some(body) = text
        .strip_prefix("\"\"\"")
        .and_then(|rest| rest.strip_suffix("\"\"\""))
    else {
        return false;
    };
    let backslashes = body.bytes().rev().take_while(|&byte| byte == b'\\');
    backslashes.count().is_multiple_of(2)
}

/// The rejections a sample says it has (TST-12): for each
/// `# expect-error(category, "code")` line, the number of the line it
/// applies to, counted from 1, and `category/code`.
pub fn expected_rejections(text: &str) -> Vec<(usize, String)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let documented = parse_documented_comments(text);
    let lines = split_lines(text);
    let mut found = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(inside) = line
            .trim()
            .strip_prefix("# expect-error(")
            .and_then(|rest| rest.strip_suffix(')'))
        else {
            continue;
        };
        let (category, code) = inside.split_once(',').expect("a category, then a code");
        found.push((
            index,
            format!("{}/{}", category.trim(), code.trim().trim_matches('"')),
        ));
    }
    let annotated: Vec<usize> = found.iter().map(|(line, _)| *line).collect();
    found
        .into_iter()
        .map(|(index, expected)| {
            // TST-12: consecutive annotations apply to the first non-annotation line.
            let mut next = index + 1;
            while annotated.contains(&next) {
                next += 1;
            }
            let target = documented
                .iter()
                .find(|(_, comment, _)| *comment == next)
                .map_or(next, |(_, _, declaration)| *declaration);
            (target + 1, expected)
        })
        .collect()
}

/// Checks a complete module against its own `# expect-error` lines.
#[track_caller]
pub fn as_annotated(name: &str, text: &str) -> Checked {
    let checked = check(&[(name, text)]);
    let mut found: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| {
            let mut at = finding.at.rsplit(':');
            let line = at.nth(1).and_then(|line| usize::from_str(line).ok());
            (line.expect("a line"), finding.code.clone())
        })
        .collect();
    found.sort();
    let mut wanted = expected_rejections(text);
    wanted.sort();
    assert_eq!(found, wanted, "{}", checked.report);
    checked
}
