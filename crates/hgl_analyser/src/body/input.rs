//! Parser inputs at the analyser boundary. The builder retains the roots
//! here while the passes work exclusively on the frozen store (#1443).

use std::sync::Arc;

use hgl_diagnostics::{Diagnostics, Location};
use hgl_parser::SyntaxNode;
use hgl_parser::documentation::RunnableExample;
use hgl_source::{FileId, Span};

use crate::{Program, body};

/// One parsed file: what the analyser is given for each source file.
#[derive(Debug, Clone)]
pub struct ParsedFile {
    /// The file.
    pub file: FileId,
    /// The root of its syntax tree, as `hgl_parser::parse` gives it for a
    /// whole file.
    pub root: SyntaxNode,
    /// GEN-14 comparison trees retained across rollback.
    pub(super) comparisons: hgl_parser::Comparisons,
    /// The compiler supplied this file outside the caller's source roots (TST-14).
    pub compiler_supplied: bool,
    /// Declarations and imports to leave out, each named by the bytes
    /// its node covers. The program is analysed as if they were not
    /// written.
    ///
    /// This is how a test runner checks a rejection case: the
    /// declaration that is expected to be rejected is left out of the
    /// program that must be accepted (TST-13).
    pub omit: Vec<Span>,
    /// Runnable documentation fences when analysis includes tests (SDOC-9).
    pub examples: Vec<RunnableExample>,
    /// The file's source text and line table from `hgl_source`, when already
    /// built by the caller. Where `None`, assembly builds one from `root`'s
    /// lossless text through `hgl_source`.
    pub source: Option<Arc<hgl_source::SourceFile>>,
    /// True when this file owns a rejection case and is being checked
    /// alongside the surviving source (TST-18, TST-20).
    ///
    /// A duplicate-file error (`module.duplicate_unnamed`,
    /// `module.duplicate_part`, `application.duplicate_path`) is then
    /// reported once, at its place in this file, and in no surviving file.
    pub rejection_owner: bool,
}

impl ParsedFile {
    /// A file with nothing left out.
    pub fn new(file: FileId, parse: &hgl_parser::Parse) -> ParsedFile {
        ParsedFile {
            file,
            root: parse.syntax(),
            comparisons: parse.comparisons.clone(),
            compiler_supplied: false,
            omit: Vec::new(),
            examples: Vec::new(),
            source: None,
            rejection_owner: false,
        }
    }

    /// Attaches the [`hgl_source::SourceFile`] already built for this file.
    pub fn with_source(mut self, source: hgl_source::SourceFile) -> ParsedFile {
        self.source = Some(Arc::new(source));
        self
    }

    /// Attaches a shared [`hgl_source::SourceFile`] already built for this file.
    pub fn with_shared_source(mut self, source: Arc<hgl_source::SourceFile>) -> ParsedFile {
        self.source = Some(source);
        self
    }
}

/// A stack size, in bytes, on which analysing source parsed within
/// `limits` does not overflow.
///
/// The analyser reads the tree by calling itself for what is nested: a
/// block inside an `if` inside a block, a member of a member, the `if`
/// of an `else if`. A chain of binary operators is read in a loop and
/// costs none. Measured in an unoptimised build, a level of nesting
/// costs about 12 KiB and a level of tree depth about 6 KiB. This
/// allows near three times that, on top of 1 MiB.
pub fn stack_size(limits: hgl_parser::Limits) -> usize {
    const KIB: usize = 1024;
    // `saturating_*` stops at the largest number instead of wrapping
    // round to a small one when the limits are absurdly large.
    (1024 * KIB)
        .saturating_add(limits.nesting.saturating_mul(32 * KIB))
        .saturating_add(limits.tree_depth.saturating_mul(16 * KIB))
}

/// Analyses a program: every file of every module it is made of.
///
/// The files may be given in any order; the result does not depend on it
/// (UNIT-1). A file whose `module` line the parser could not read belongs
/// to no module and is left out; the parser has reported it.
pub fn analyse(files: &[ParsedFile], diagnostics: &mut Diagnostics) -> Program {
    analyse_with_test_candidates(files, diagnostics, true, None).0
}

/// Analyse the same program as [`analyse`], retaining GEN-5 decisions
/// in source order. Compiler-supplied files and generic bodies are omitted.
pub fn analyse_with_selections(
    files: &[ParsedFile],
    diagnostics: &mut Diagnostics,
) -> (Program, Vec<crate::selections::Call>) {
    let reports = crate::values::Reports::default();
    let (mut program, _) = analyse_with_test_candidates(files, diagnostics, true, Some(&reports));
    let equalities = program.instance_set.get_mut().test_equalities.take();
    let mut calls = reports.finish(equalities.as_deref());
    calls.retain(|call| {
        files
            .iter()
            .any(|file| file.file == call.call.file && !file.compiler_supplied)
    });
    (program, calls)
}

/// Analyse for a production build or run, retaining diagnostics from every body.
/// Test-view instances are kept out of the resulting production units (TST-1).
pub fn analyse_production(files: &[ParsedFile], diagnostics: &mut Diagnostics) -> Program {
    analyse_with_test_candidates(files, diagnostics, false, None).0
}

/// Analyse the surviving source and retain the unbound bodies for TST-13.
/// Whole-file cases (TST-18) still need a fresh build with that file present.
pub fn analyse_for_rejections<'a>(
    files: &'a [ParsedFile],
    diagnostics: &mut Diagnostics,
) -> (Program, RejectionChecks<'a>) {
    analyse_with_test_candidates(files, diagnostics, true, None)
}

/// The original builder output, before name resolution and GEN-14 choices.
/// Each TST-13 case starts here, never from another case's typed program.
pub struct RejectionChecks<'a> {
    store: Arc<body::BodyStore>,
    omitted: Vec<&'a [Span]>,
    rejection_owners: Vec<bool>,
}

impl RejectionChecks<'_> {
    /// Check one omitted declaration, import or test alongside the surviving
    /// source (TST-13). The location must name an entry in `ParsedFile::omit`.
    pub fn check(&self, owner: Location, diagnostics: &mut Diagnostics) {
        let index = self
            .store
            .files
            .iter()
            .position(|file| file.file == owner.file)
            .expect("a rejection item belongs to a surviving file");
        let mut remaining = self.omitted[index].to_vec();
        let restored = remaining
            .iter()
            .rposition(|&span| span == owner.span)
            .expect("the caller omitted the rejection item");
        remaining.remove(restored);
        let mut omitted = self.omitted.clone();
        omitted[index] = &remaining;

        // The builder lowers omitted owners too. Only the import and owner
        // descriptors depend on omission. SDOC-9 also needs the span list.
        let mut store = (*self.store).clone();
        if !remaining.contains(&owner.span) {
            let header = &mut store.files[index];
            for import in &mut header.imports {
                if header.origins[import.at.index()].span == owner.span {
                    import.omitted = false;
                }
            }
            for body in &mut store.owners {
                if body.key.file as usize == index
                    && body.declaration.omitted
                    && body.span() == owner.span
                {
                    // Arc::make_mut copies only the restored body, sharing all others.
                    Arc::make_mut(body).declaration.omitted = false;
                }
            }
        }
        crate::analyse_store(
            &Arc::new(store),
            &omitted,
            &self.rejection_owners,
            diagnostics,
            true,
            None,
        );
    }
}

fn analyse_with_test_candidates<'a>(
    files: &'a [ParsedFile],
    diagnostics: &mut Diagnostics,
    tests: bool,
    reports: Option<&crate::values::Reports>,
) -> (Program, RejectionChecks<'a>) {
    let built = body::build(files);
    if cfg!(debug_assertions) {
        body::verify(&built, files);
    }
    let omitted: Vec<&[Span]> = files.iter().map(|file| file.omit.as_slice()).collect();
    let rejection_owners: Vec<bool> = files.iter().map(|file| file.rejection_owner).collect();
    let mut program = crate::analyse_store(
        &built.store,
        &omitted,
        &rejection_owners,
        diagnostics,
        tests,
        reports,
    );
    let checks = RejectionChecks {
        store: Arc::clone(&built.store),
        omitted,
        rejection_owners,
    };
    // No pass above has a live parse handle. Only outside clients need them.
    built.attach(files, &mut program);
    (program, checks)
}

/// Test instrumentation: the body tree of `files` as text (#1437). The
/// full view adds every origin record.
#[doc(hidden)]
pub fn dump_body_tree(files: &[ParsedFile], full: bool) -> String {
    let built = body::build(files);
    let view = if full {
        body::dump::View::Full
    } else {
        body::dump::View::Compact
    };
    body::dump::store(&built.store, view)
}
/// Test instrumentation: what `files` lower to that a clean parse must
/// not (#1468): each `Recovered` origin, `Missing` origin, gap at a
/// written node, and name token no term or binder holds, one line each,
/// as `file:line:column form fault: "text"`.
#[doc(hidden)]
pub fn body_tree_lowering_faults(files: &[ParsedFile]) -> Vec<String> {
    let built = body::build(files);
    body::clean::faults(&built.store)
        .into_iter()
        .map(|fault| {
            let body = built.store.owner(fault.owner);
            let source = &built.store.files[body.key.file as usize].source;
            let what = match &fault.kind {
                body::clean::FaultKind::Recovered => "recovered".to_string(),
                body::clean::FaultKind::Missing => "missing".to_string(),
                body::clean::FaultKind::Gap => "gap".to_string(),
                body::clean::FaultKind::Unheld(name) => format!("unheld name `{name}`"),
            };
            let text: String = source
                .slice(fault.span)
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(60)
                .collect();
            format!(
                "{}:{} {} {what}: {text:?}",
                source.name(),
                source.line_col(fault.span.start),
                fault.form.name(),
            )
        })
        .collect()
}
