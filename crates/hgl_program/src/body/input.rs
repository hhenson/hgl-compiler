//! Parser inputs at the analyser boundary. Only the builder and its
//! verifier borrow the trees. The program retains the frozen store.
//! The entry points that run the passes over them are in `pipeline`.

use std::sync::{Arc, OnceLock};

use hgl_diagnostics::{Diagnostics, Location};
use hgl_parser::SyntaxNode;
use hgl_parser::documentation::RunnableExample;
use hgl_source::{FileId, Span};

use crate::body;
use crate::limits::Tuning;

/// One parsed file: what the analyser is given for each source file.
#[derive(Debug, Clone)]
pub struct ParsedFile {
    /// Present only on an explicit attachment of a bundled parse.
    pub(super) bundled: Option<Arc<CoreInput>>,
    /// The file.
    pub file: FileId,
    /// The root of its syntax tree, as `hgl_parser::parse_file` gives it for a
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
    /// The start of an `inject run_config{...}` that what starts the
    /// application supplied, and the application does not write (RUN-6).
    /// It configures the run, and binds no name the application's own
    /// text reads.
    pub supplied_configuration: Option<u32>,
}

impl ParsedFile {
    /// A file with nothing left out.
    pub fn new(file: FileId, parse: &hgl_parser::Parse) -> ParsedFile {
        ParsedFile {
            bundled: None,
            file,
            root: parse.syntax(),
            comparisons: parse.comparisons.clone(),
            compiler_supplied: false,
            omit: Vec::new(),
            examples: Vec::new(),
            source: None,
            rejection_owner: false,
            supplied_configuration: None,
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

/// One silent parser result for the bundled core (UNIT-11). Only the green
/// tree and frozen data cross threads. Each attachment has its own syntax root.
#[derive(Debug)]
pub struct CoreInput {
    position: Option<usize>,
    source: Arc<hgl_source::SourceFile>,
    parsed: hgl_parser::Parse,
    omit: Vec<Span>,
    pub(super) built: OnceLock<super::build::BuiltFile>,
    verified: OnceLock<super::verify::Stats>,
}

impl CoreInput {
    /// Freeze one supplied file with its TST-14 omissions.
    pub fn new(source: hgl_source::SourceFile, parsed: hgl_parser::Parse, omit: Vec<Span>) -> Self {
        Self {
            // The GEN-6h proof covers the complete embedded text. Check
            // the lossless tree too, since callers supply it separately.
            position: crate::CORE_FILES.iter().position(|&(name, text)| {
                source.name() == name
                    && source.text() == text
                    && omit.is_empty()
                    && parsed.syntax().text() == text
            }),
            source: Arc::new(source),
            parsed,
            omit,
            built: OnceLock::new(),
            verified: OnceLock::new(),
        }
    }

    /// Pass this base explicitly through the parser input, including when
    /// the runner clones the file for TST-13. Plain `ParsedFile::new` has none.
    pub fn attach(self: &Arc<Self>, file: FileId) -> ParsedFile {
        let mut input = ParsedFile::new(file, &self.parsed).with_shared_source(self.source.clone());
        input.compiler_supplied = true;
        input.omit.clone_from(&self.omit);
        input.bundled = Some(self.clone());
        input
    }
}

impl ParsedFile {
    /// True only for an unchanged attachment. A path or the supplied flag
    /// alone must never let a custom core skip verification.
    pub fn shares_core(&self) -> bool {
        self.unchanged_core().is_some()
    }

    /// UNIT-11: the unchanged pinned input at its fixed bundle position.
    pub fn shares_core_at(&self, index: usize) -> bool {
        self.file.supplied_index() == Some(index)
            && self
                .unchanged_core()
                .is_some_and(|base| base.position == Some(index))
    }

    pub(super) fn verification(&self) -> Option<&OnceLock<super::verify::Stats>> {
        self.unchanged_core().map(|base| &base.verified)
    }

    /// Building and verifying must agree on which inputs are unchanged.
    pub(super) fn unchanged_core(&self) -> Option<&CoreInput> {
        let base = self.bundled.as_deref()?;
        (self.compiler_supplied
            && !self.rejection_owner
            && self.supplied_configuration.is_none()
            && self.examples.is_empty()
            && self.omit == base.omit
            && Arc::ptr_eq(self.source.as_ref()?, &base.source)
            && self.root.parent().is_none()
            && std::ptr::eq(self.root.green(), base.parsed.syntax().green())
            && self.comparisons == base.parsed.comparisons)
            .then_some(base)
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
    let tuning = Tuning::DEFAULT;
    // `saturating_*` stops at the largest number instead of wrapping
    // round to a small one when the limits are absurdly large.
    tuning
        .stack_base
        .saturating_add(limits.nesting.saturating_mul(tuning.stack_per_nesting))
        .saturating_add(limits.tree_depth.saturating_mul(tuning.stack_per_depth))
}

impl body::BodyStore {
    /// Leaves `owner` out of the program, as `ParsedFile::omit` does for a
    /// declaration or a test. Its position stays.
    pub fn omit(&mut self, owner: body::OwnerId) {
        // Arc::make_mut copies only this body, sharing all others.
        let body = Arc::make_mut(&mut self.owners[owner.index()]);
        body.declaration.omitted = true;
    }

    /// UNIT-14: takes every application out of the program but the one whose
    /// header is at `kept`. File and owner positions stay as they are,
    /// including those of omission lists: assembly skips a file without a
    /// header (UNIT-1).
    pub fn keep_application(&mut self, kept: Option<usize>) {
        for (index, file) in self.files.iter_mut().enumerate() {
            if Some(index) != kept && file.module.as_ref().is_some_and(|line| line.application) {
                file.module = None;
            }
        }
    }

    /// The position of `file` among the store's file headers.
    pub fn file_index(&self, file: FileId) -> Option<usize> {
        self.files.iter().position(|header| header.file == file)
    }

    /// A copy of the store with the import or owner of file `index` at
    /// `span` no longer omitted (TST-13): the one item a rejection case
    /// restores to the surviving source.
    pub fn restored(&self, index: usize, span: Span) -> body::BodyStore {
        let mut store = self.clone();
        let header = &mut store.files[index];
        for import in &mut header.imports {
            if header.origins[import.at.index()].span == span {
                import.omitted = false;
            }
        }
        for body in &mut store.owners {
            if body.key.file as usize == index && body.declaration.omitted && body.span() == span {
                // Arc::make_mut copies only the restored body, sharing all others.
                Arc::make_mut(body).declaration.omitted = false;
            }
        }
        store
    }
}

/// The tests that `files` declare, documentation examples among them (SDOC-9):
/// the path of each one's module, its name and its place. Names alone are
/// read, so a program with errors gives its tests too.
pub fn declared_tests(files: &[ParsedFile]) -> Vec<(String, String, Location)> {
    let store = body::build(files);
    let omitted: Vec<&[Span]> = files.iter().map(|file| file.omit.as_slice()).collect();
    // What is wrong with the program is for its analysis to report.
    let mut unreported = Diagnostics::new();
    let mut program = crate::assemble::assemble(&store, &[], &mut unreported);
    let mut found = Vec::new();
    for module in &mut program.modules {
        crate::declare::declare(module, &store, &omitted, &mut unreported);
        let tests = module.tests.iter();
        found.extend(tests.map(|test| (module.path.clone(), test.name.clone(), test.at)));
    }
    found
}

/// Test instrumentation: the body tree of `files` as text (#1437). The
/// full view adds every origin record.
#[doc(hidden)]
pub fn dump_body_tree(files: &[ParsedFile], full: bool) -> String {
    let store = body::build(files);
    let view = if full {
        body::dump::View::Full
    } else {
        body::dump::View::Compact
    };
    body::dump::store(&store, view)
}
/// Test instrumentation: what `files` lower to that a clean parse must
/// not (#1468): each `Recovered` origin, `Missing` origin, gap at a
/// written node, and name token no term or binder holds, one line each,
/// as `file:line:column form fault: "text"`.
#[doc(hidden)]
pub fn body_tree_lowering_faults(files: &[ParsedFile]) -> Vec<String> {
    let store = body::build(files);
    body::clean::faults(&store)
        .into_iter()
        .map(|fault| {
            let body = store.owner(fault.owner);
            let source = &store.files[body.key.file as usize].source;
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
