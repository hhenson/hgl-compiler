//! Diagnostics: what a compiler stage reports when source is wrong.
//!
//! Stages never print and never stop at the first problem. Each one is handed
//! a [`Diagnostics`] sink, appends a [`Diagnostic`] for every problem it finds,
//! and carries on so that one run reports as much as it can. The caller (the
//! `hgl` command, a test runner, an editor) decides what to do with the list;
//! [`render`] turns it into the text a person reads.
//!
//! The record follows the specification's diagnostic contract
//! (`errors-and-diagnostics.md`, rule ERR-1 and the diagnostic catalog): a
//! source rejection has a [`Category`], a stable [`Code`], and a primary
//! [`Location`]. Those three are what a `# expect-error(category, "code")`
//! annotation matches (TST-13); the message is for people and is not a match
//! key.

pub mod catalogue;
pub mod render;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use hgl_source::{FileId, Span};

/// Whether a diagnostic rejects the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Severity {
    /// The source is rejected.
    Error,
    /// The source stays valid (ERR-1: "A warning does not reject valid
    /// source").
    Warning,
}

/// The specification's diagnostic categories (diagnostic catalog).
///
/// All but one are the source-rejection categories. The catalog also
/// names `build`, which is infrastructure failure rather than a property
/// of the source: it "cannot satisfy a source-rejection expectation", so
/// it is not among [`Category::ALL`] and no annotation names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    /// Malformed source text or syntax.
    Parse,
    /// A name does not resolve, or resolves ambiguously.
    Name,
    /// A value has the wrong type.
    Type,
    /// A temporal shape is not admitted.
    Shape,
    /// A declared constraint is not met.
    Constraint,
    /// A callable is used as the wrong kind of function.
    FunctionKind,
    /// An operation appears in a phase that does not admit it.
    Phase,
    /// An injectable is missing or misused.
    Injectable,
    /// Operator declaration or selection fails.
    Operator,
    /// Module, part, import or export structure is wrong.
    Module,
    /// Infrastructure: the tool chain or a target could not do its work
    /// on source the language accepts. No source category.
    Build,
}

impl Category {
    /// Every source-rejection category, in the specification's order.
    /// [`Category::Build`] is not one.
    pub const ALL: [Category; 10] = [
        Category::Parse,
        Category::Name,
        Category::Type,
        Category::Shape,
        Category::Constraint,
        Category::FunctionKind,
        Category::Phase,
        Category::Injectable,
        Category::Operator,
        Category::Module,
    ];

    /// The category the specification spells `name`, for example
    /// `function-kind`; `None` when it spells none so.
    pub fn from_name(name: &str) -> Option<Category> {
        Category::ALL
            .into_iter()
            .find(|category| category.as_str() == name)
    }

    /// The category as the specification spells it, for example
    /// `function-kind`.
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Parse => "parse",
            Category::Name => "name",
            Category::Type => "type",
            Category::Shape => "shape",
            Category::Constraint => "constraint",
            Category::FunctionKind => "function-kind",
            Category::Phase => "phase",
            Category::Injectable => "injectable",
            Category::Operator => "operator",
            Category::Module => "module",
            Category::Build => "build",
        }
    }
}

/// The stable identifier of a diagnosed condition.
///
/// The variants keep the codes an `expect-error` annotation can name, the
/// catalogue's and the program's own, apart from this compiler's own, which
/// none can (TST-12).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Code {
    /// A code from the specification's diagnostic catalog, for example
    /// `syntax.expected_token`.
    Catalogued(&'static str),
    /// A code local to this compiler, for a condition the specification
    /// rejects but has not catalogued. It is stable for this compiler's own
    /// tests and may be replaced when the specification assigns a code.
    Local(&'static str),
    /// An accepted code of a module (ERR-16) that an `expect` line lists,
    /// where a call is rejected with it (FN-20): the program's text, kept
    /// by [`Code::listed`].
    Listed(Arc<str>),
}

impl Code {
    /// The code text, whichever kind it is.
    pub fn as_str(&self) -> &str {
        match self {
            Code::Catalogued(text) | Code::Local(text) => text,
            Code::Listed(text) => text,
        }
    }

    /// The code `text` that an `expect` line lists (FN-20). The text is the
    /// program's, and is let go with the last diagnostic that has it.
    pub fn listed(text: &str) -> Code {
        Code::Listed(text.into())
    }

    /// True for a code of the specification, or one the program lists under
    /// it (FN-20): one an annotation can name. False for a local one.
    pub fn is_catalogued(&self) -> bool {
        !matches!(self, Code::Local(_))
    }
}

/// A place in the source: which file, and which bytes of it.
// The unit tests count the comparisons (`tests::COMPARED`).
#[derive(Debug, Clone, Copy, Eq, Hash)]
#[cfg_attr(not(test), derive(PartialEq))]
#[cfg_attr(test, allow(clippy::derived_hash_with_manual_eq))]
pub struct Location {
    /// The file.
    pub file: FileId,
    /// The bytes within it.
    pub span: Span,
}

impl Location {
    /// Creates a location.
    pub fn new(file: FileId, span: Span) -> Location {
        Location { file, span }
    }
}

/// Another place a diagnostic points at, with what to say about it: the
/// first declaration, when the problem is a second one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Related {
    /// The place.
    pub location: Location,
    /// What it is, for example `first declared here`.
    pub message: String,
}

/// One reported problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Whether the source is rejected.
    pub severity: Severity,
    /// The specification category.
    pub category: Category,
    /// The stable code.
    pub code: Code,
    /// Where the problem is. Its first character is the position an
    /// `expect-error` annotation is matched against (TST-13).
    pub primary: Location,
    /// The explanation shown to a person.
    pub message: String,
    /// The unwritten form for a local target.unsupported diagnostic, before
    /// it is formatted for display.
    pub unsupported_form: Option<Box<str>>,
    /// The name of that refusal in its catalogue, for example `MESH_ASK`.
    /// `None` where a writer still refuses in free text, as part of the Rust one does.
    pub unsupported_reason: Option<&'static str>,
    /// Whether the manifest that lacks an entry for a library is the project's
    /// own (LIB-12). Advice for the project then applies. It is false where a
    /// library's manifest lacks one.
    pub project_lacks_entry: bool,
    /// The specification rule that requires the rejection, for example
    /// `LEX-2`. Shown as a note so a reader can look the rule up.
    pub rule: Option<&'static str>,
    /// Extra lines of help shown under the message.
    pub notes: Vec<String>,
    /// Other places worth showing with the problem. They help a reader
    /// and are not what an `expect-error` annotation matches (TST-13).
    pub related: Vec<Related>,
}

impl Diagnostic {
    /// Creates an error. Further detail is added with [`Diagnostic::with_rule`]
    /// and [`Diagnostic::with_note`], each of which returns the diagnostic so
    /// calls can be chained.
    pub fn error(
        category: Category,
        code: Code,
        primary: Location,
        message: impl Into<String>,
    ) -> Diagnostic {
        Diagnostic {
            severity: Severity::Error,
            category,
            code,
            primary,
            message: message.into(),
            unsupported_form: None,
            unsupported_reason: None,
            project_lacks_entry: false,
            rule: None,
            notes: Vec::new(),
            related: Vec::new(),
        }
    }

    /// Creates a warning: a diagnostic that does not reject the source
    /// (ERR-1). It is added to as an error is.
    ///
    /// The catalogue lists a warning by its code alone. `category` says
    /// which part of the language it concerns, as an error's does; it is
    /// not shown with the warning.
    pub fn warning(
        category: Category,
        code: Code,
        primary: Location,
        message: impl Into<String>,
    ) -> Diagnostic {
        Diagnostic {
            severity: Severity::Warning,
            ..Diagnostic::error(category, code, primary, message)
        }
    }

    /// Records the specification rule behind the diagnostic.
    pub fn with_rule(mut self, rule: &'static str) -> Diagnostic {
        self.rule = Some(rule);
        self
    }

    /// Adds a line of help.
    pub fn with_note(mut self, note: impl Into<String>) -> Diagnostic {
        self.notes.push(note.into());
        self
    }

    /// Adds another place to show, with what to say about it.
    pub fn with_related(mut self, location: Location, message: impl Into<String>) -> Diagnostic {
        self.related.push(Related {
            location,
            message: message.into(),
        });
        self
    }
}

/// The sink compiler stages report into: an ordered list of diagnostics.
///
/// A stage receives `&mut Diagnostics` (a mutable reference, like a non-const
/// `Diagnostics&` in C++) and calls [`Diagnostics::emit`]. The sink holds
/// no report twice, so a stage need not ask whether it has said one (ERR-9).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diagnostics {
    items: Vec<Diagnostic>,
    // Where in `items` the reports of a place and code are, in ascending
    // order. Only one of those can equal a new report of that place and
    // code, so `emit` compares it with no other.
    said: HashMap<(Location, Code), Vec<usize>>,
    pending_warnings: Vec<Diagnostic>,
    // GEN-16i can defer a whole module's warnings together. Keep the
    // vector for publication order and index only unpublished warnings.
    pending_keys: HashSet<(Location, Code)>,
    // How many reports `emit` has compared with a new one.
    #[cfg(test)]
    compared: usize,
    // How many places of the index `remove` has visited to move them.
    #[cfg(test)]
    visited: usize,
}

impl Diagnostics {
    /// Creates an empty sink.
    pub fn new() -> Diagnostics {
        Diagnostics::default()
    }

    /// Keep a successful choice's warning separate from the errors that
    /// decide whether a speculative reading fits. Publish it after checking.
    pub fn defer_warning(&mut self, warning: Diagnostic) {
        debug_assert_eq!(warning.severity, Severity::Warning);
        if self
            .pending_keys
            .insert((warning.primary, warning.code.clone()))
        {
            self.pending_warnings.push(warning);
        }
    }

    /// The point to restore if this speculative reading is discarded.
    pub fn warning_mark(&self) -> usize {
        self.pending_warnings.len()
    }

    /// Discard warnings from an uncommitted reading.
    pub fn restore_warnings(&mut self, mark: usize) {
        while self.pending_warnings.len() > mark {
            let warning = self.pending_warnings.pop().expect("past the mark");
            self.pending_keys.remove(&(warning.primary, warning.code));
        }
    }

    /// Removes and returns the warnings deferred so far, for a stage that
    /// reads into a sink of its own and keeps the reading.
    pub fn take_warnings(&mut self) -> Vec<Diagnostic> {
        self.pending_keys.clear();
        std::mem::take(&mut self.pending_warnings)
    }

    /// Publish warnings belonging to committed readings.
    pub fn publish_warnings(&mut self) {
        let warnings = self.take_warnings();
        self.extend(warnings);
    }

    /// Appends a diagnostic, unless an equal one is there: equal in every
    /// field, its message and related places too (ERR-9). False where one
    /// is, and then [`Diagnostics::len`] stays as it was.
    pub fn emit(&mut self, diagnostic: Diagnostic) -> bool {
        let alike = self
            .said
            .entry((diagnostic.primary, diagnostic.code.clone()))
            .or_default();
        let equal = alike
            .iter()
            .position(|&index| self.items[index] == diagnostic);
        #[cfg(test)]
        {
            self.compared += equal.map_or(alike.len(), |at| at + 1);
        }
        if equal.is_some() {
            return false;
        }
        alike.push(self.items.len());
        self.items.push(diagnostic);
        true
    }

    /// True where a report equal to `diagnostic` in every field is there.
    /// It looks at the reports of that place and code alone. To add a
    /// report once, call [`Diagnostics::emit`], which asks this itself.
    pub fn contains(&self, diagnostic: &Diagnostic) -> bool {
        self.said
            .get(&(diagnostic.primary, diagnostic.code.clone()))
            .is_some_and(|alike| alike.iter().any(|&index| self.items[index] == *diagnostic))
    }

    /// Appends each of `reports` as [`Diagnostics::emit`] does.
    pub fn extend(&mut self, reports: impl IntoIterator<Item = Diagnostic>) {
        for report in reports {
            self.emit(report);
        }
    }

    /// Takes over what `other` holds: its reports as [`Diagnostics::emit`]
    /// does, and its deferred warnings, which stay deferred. For a check
    /// that reads into a sink of its own to see whether it reported.
    pub fn absorb(&mut self, mut other: Diagnostics) {
        for warning in other.take_warnings() {
            self.defer_warning(warning);
        }
        self.extend(other.items);
    }

    /// True where an error is reported inside `at`, so another rule need not
    /// reject the same text in its own words (ERR-9). A warning is none.
    pub fn rejected_within(&self, at: Location) -> bool {
        self.items.iter().any(|report| {
            report.severity == Severity::Error
                && report.primary.file == at.file
                && at.span.start <= report.primary.span.start
                && report.primary.span.end <= at.span.end
        })
    }

    /// Takes a diagnostic that has left `items`, where it was at `index`,
    /// out of `said`.
    fn forget(&mut self, diagnostic: &Diagnostic, index: usize) {
        let key = (diagnostic.primary, diagnostic.code.clone());
        if let Some(alike) = self.said.get_mut(&key) {
            // The places ascend, so the last report there is, which
            // `truncate` takes out, is the last of them too. Only `remove`
            // has to look for one between others.
            if alike.last() == Some(&index) {
                alike.pop();
            } else if let Ok(at) = alike.binary_search(&index) {
                alike.remove(at);
            }
            if alike.is_empty() {
                self.said.remove(&key);
            }
        }
    }

    /// True when at least one diagnostic is an error, so the source is
    /// rejected.
    pub fn has_errors(&self) -> bool {
        self.items
            .iter()
            .any(|item| item.severity == Severity::Error)
    }

    /// True when nothing has been reported.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Number of diagnostics reported.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Drops every diagnostic after the first `len`. A stage that tries
    /// a reading, to see whether it holds, takes back what the reading
    /// reported.
    pub fn truncate(&mut self, len: usize) {
        while self.items.len() > len {
            let dropped = self.items.pop().expect("longer than `len`");
            self.forget(&dropped, self.items.len());
        }
    }

    /// Removes and returns the diagnostic at `index`, shifting every
    /// one after it left. A stage that reports a diagnostic itself,
    /// and hands its report to a caller that re-reports it after a
    /// rollback, takes the reported one out this way.
    pub fn remove(&mut self, index: usize) -> Diagnostic {
        let removed = self.items.remove(index);
        self.forget(&removed, index);
        // Each report after it has moved one place to the left. The places of
        // one key move together, at the last report of that key, so each place
        // is visited once however many reports share a key.
        for (now, item) in self.items.iter().enumerate().skip(index) {
            let key = (item.primary, item.code.clone());
            let alike = self.said.get_mut(&key).expect("each report is indexed");
            if alike.last() != Some(&(now + 1)) {
                continue;
            }
            let later = alike.iter_mut().rev().take_while(|place| **place > index);
            for place in later {
                #[cfg(test)]
                {
                    self.visited += 1;
                }
                *place -= 1;
            }
        }
        removed
    }

    /// The diagnostics in the order they were reported.
    pub fn as_slice(&self) -> &[Diagnostic] {
        &self.items
    }

    /// Reorders the diagnostics by file, then by position in the file, so
    /// output reads top to bottom whatever order the stages ran in. The sort
    /// is stable: diagnostics at the same position keep their reported order.
    pub fn sort_by_location(&mut self) {
        self.items
            .sort_by_key(|item| (item.primary.file, item.primary.span.start));
        self.said.clear();
        for (index, item) in self.items.iter().enumerate() {
            self.said
                .entry((item.primary, item.code.clone()))
                .or_default()
                .push(index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hgl_source::SourceMap;
    use std::cell::Cell;

    thread_local! {
        /// How often two locations were compared.
        static COMPARED: Cell<usize> = const { Cell::new(0) };
    }

    // The same as the derived one, and counted.
    impl PartialEq for Location {
        fn eq(&self, other: &Location) -> bool {
            COMPARED.set(COMPARED.get() + 1);
            (self.file, self.span) == (other.file, other.span)
        }
    }

    fn sample(file: FileId, start: u32, severity: Severity) -> Diagnostic {
        let mut diagnostic = Diagnostic::error(
            Category::Parse,
            Code::Catalogued("syntax.expected_token"),
            Location::new(file, Span::new(start, start + 1)),
            "sample",
        );
        diagnostic.severity = severity;
        diagnostic
    }

    #[test]
    fn categories_use_the_specification_spelling() {
        assert_eq!(Category::FunctionKind.as_str(), "function-kind");
        assert_eq!(Category::Parse.as_str(), "parse");
    }

    #[test]
    fn local_codes_are_not_catalogued() {
        assert!(Code::Catalogued("syntax.expected_token").is_catalogued());
        assert!(!Code::Local("example.local_code").is_catalogued());
        assert_eq!(
            Code::Local("example.local_code").as_str(),
            "example.local_code"
        );
    }

    /// FN-20: a listed code is its text, however often it is asked for.
    #[test]
    fn a_listed_code_is_one_by_its_text() {
        let text = String::from("order.floor");
        let code = Code::listed(&text);
        assert_eq!(code.as_str(), "order.floor");
        assert_eq!(code, Code::listed("order.floor"));
        assert_ne!(code, Code::listed("order.price"));
        assert!(code.is_catalogued());
    }

    #[test]
    fn only_errors_reject_the_source() {
        let mut sources = SourceMap::new();
        let file = sources.add("t.hgl", "abc").unwrap();
        let mut diagnostics = Diagnostics::new();
        assert!(diagnostics.is_empty());
        diagnostics.emit(sample(file, 0, Severity::Warning));
        assert!(!diagnostics.has_errors());
        diagnostics.emit(sample(file, 1, Severity::Error));
        assert!(diagnostics.has_errors());
        assert_eq!(diagnostics.len(), 2);
    }

    #[test]
    fn deferred_warnings_keep_the_first_per_location_and_code_until_publication() {
        // GEN-16i: a generated module can have one unused requirement per function.
        let mut sources = SourceMap::new();
        let file = sources.add("generated.hgl", "x".repeat(2000)).unwrap();
        let mut diagnostics = Diagnostics::new();
        let unused = |start| {
            let mut warning = sample(file, start, Severity::Warning);
            warning.code = Code::Catalogued("requires.unused");
            warning
        };
        COMPARED.set(0);
        for start in 0..2000 {
            diagnostics.defer_warning(unused(start));
        }
        // A scan of the earlier warnings would compare 1,999,000 pairs. The hash set
        // compares only the few whose hashes are alike.
        let compared = COMPARED.get();
        assert!(compared < 20_000, "{compared} comparisons");
        let mark = diagnostics.warning_mark();
        assert_eq!(mark, 2000);
        diagnostics.defer_warning(unused(0).with_note("duplicate"));
        assert!(COMPARED.get() > compared, "a duplicate is compared");
        let mut other = unused(0);
        other.code = Code::Catalogued("requires.excluded");
        diagnostics.defer_warning(other.clone());
        assert_eq!(diagnostics.warning_mark(), mark + 1);
        diagnostics.restore_warnings(mark);
        diagnostics.defer_warning(other.clone());
        diagnostics.defer_warning(unused(0));
        diagnostics.publish_warnings();
        assert_eq!(diagnostics.len(), mark + 1);
        assert_eq!(diagnostics.as_slice()[0], unused(0));
        assert_eq!(diagnostics.as_slice()[mark], other);
        diagnostics.defer_warning(unused(0));
        assert_eq!(diagnostics.take_warnings(), [unused(0)]);
        assert_eq!(diagnostics.warning_mark(), 0);
        // Publication clears the keys, and the sink still refuses an equal one.
        diagnostics.defer_warning(unused(0));
        assert_eq!(diagnostics.warning_mark(), 1);
        diagnostics.publish_warnings();
        assert_eq!(diagnostics.len(), mark + 1);
        let noted = unused(0).with_note("another");
        diagnostics.defer_warning(noted.clone());
        diagnostics.publish_warnings();
        assert_eq!(diagnostics.len(), mark + 2);
        assert_eq!(diagnostics.as_slice()[mark + 1], noted);
    }

    /// ERR-9: an equal report is refused while the first is there, and one
    /// that differs in any field is another report.
    #[test]
    fn an_equal_report_is_refused_while_the_first_is_there() {
        let mut sources = SourceMap::new();
        let file = sources.add("t.hgl", "abcdef").unwrap();
        let report = |start| sample(file, start, Severity::Error);
        let mut diagnostics = Diagnostics::new();
        assert!(diagnostics.emit(report(0)));
        assert!(!diagnostics.emit(report(0)));
        assert_eq!(diagnostics.len(), 1);
        assert!(!diagnostics.contains(&report(0).with_note("another")));
        assert!(diagnostics.emit(report(0).with_note("another")));
        assert!(diagnostics.contains(&report(0)));
        assert!(diagnostics.contains(&report(0).with_note("another")));
        assert!(!diagnostics.contains(&report(1)));
        assert!(diagnostics.emit(report(1)));

        // Cut back, then told again. The first of the place is still there.
        diagnostics.truncate(1);
        assert!(diagnostics.emit(report(1)));
        assert!(!diagnostics.emit(report(0)));
        assert!(diagnostics.emit(report(0).with_note("another")));

        assert_eq!(diagnostics.remove(0), report(0));
        assert!(!diagnostics.emit(report(1)));
        assert!(diagnostics.emit(report(0)));
        diagnostics.sort_by_location();
        assert!(!diagnostics.emit(report(0)));

        let before = diagnostics.len();
        diagnostics.extend([report(1), report(2), report(2)]);
        assert_eq!(diagnostics.len(), before + 1);
        assert_eq!(diagnostics.as_slice()[before], report(2));
    }

    /// ERR-9: a repeated report is compared with those of its own place and
    /// code alone, so a batch told twice takes time in step with its length.
    #[test]
    fn the_index_gives_the_reports_of_one_place_and_code() {
        let mut sources = SourceMap::new();
        let file = sources.add("t.hgl", "x".repeat(200)).unwrap();
        let report = |start| sample(file, start, Severity::Warning);
        // Each report is at its own place in the index, and nothing else is.
        let indexed = |diagnostics: &Diagnostics| {
            let places: usize = diagnostics.said.values().map(Vec::len).sum();
            assert_eq!(places, diagnostics.len());
            for (index, item) in diagnostics.as_slice().iter().enumerate() {
                let alike = &diagnostics.said[&(item.primary, item.code.clone())];
                assert!(alike.contains(&index), "{index}: {alike:?}");
                assert!(alike.is_sorted(), "{alike:?}");
            }
        };
        let mut diagnostics = Diagnostics::new();
        for _ in 0..2 {
            for start in (0..100).rev() {
                diagnostics.defer_warning(report(start));
            }
            diagnostics.publish_warnings();
            assert_eq!(diagnostics.len(), 100);
            assert!(diagnostics.said.values().all(|alike| alike.len() == 1));
            indexed(&diagnostics);
        }
        diagnostics.emit(report(40).with_note("another"));
        indexed(&diagnostics);
        diagnostics.sort_by_location();
        indexed(&diagnostics);
        assert_eq!(diagnostics.remove(40), report(40));
        indexed(&diagnostics);
        diagnostics.truncate(60);
        indexed(&diagnostics);
        assert!(!diagnostics.emit(report(40).with_note("another")));
        assert!(!diagnostics.emit(report(59)));
        assert!(diagnostics.emit(report(40)));
        assert!(diagnostics.emit(report(60)));
        indexed(&diagnostics);
    }

    /// ERR-9: the work of a batch told twice, and of a merge of two
    /// applications' reports (UNIT-14), by the reports compared.
    #[test]
    fn a_repeated_report_is_compared_with_its_own_place_alone() {
        const COUNT: usize = 1000;
        let mut sources = SourceMap::new();
        let file = sources.add("t.hgl", "x".repeat(COUNT)).unwrap();
        let batch: Vec<_> = (0..COUNT as u32)
            .map(|start| sample(file, start, Severity::Warning))
            .collect();
        let mut diagnostics = Diagnostics::new();
        let publish = |diagnostics: &mut Diagnostics| {
            for warning in &batch {
                diagnostics.defer_warning(warning.clone());
            }
            diagnostics.compared = 0;
            diagnostics.publish_warnings();
            diagnostics.compared
        };
        // Reports of different places are compared with none. A caller that
        // searched the list before each, as the HGraph emitter did, made
        // 0 + 1 + ... + (COUNT - 1) = 499,500 comparisons.
        assert_eq!(publish(&mut diagnostics), 0);
        assert_eq!(publish(&mut diagnostics), COUNT);
        // A search of the whole list, `as_slice().contains(report)`, stops
        // at the equal report: 1 + 2 + ... + COUNT comparisons.
        let searched: usize = (batch.iter())
            .map(|report| {
                let found = diagnostics
                    .as_slice()
                    .iter()
                    .position(|item| item == report);
                found.expect("it is there") + 1
            })
            .sum();
        assert_eq!(searched, COUNT * (COUNT + 1) / 2);

        // Another application has each report with another note. A caller
        // that searched first would compare each with all there are.
        let noted = batch
            .iter()
            .map(|report| report.clone().with_note("another"));
        diagnostics.compared = 0;
        diagnostics.extend(noted);
        assert_eq!(diagnostics.compared, COUNT);
        assert_eq!(diagnostics.len(), 2 * COUNT);
    }

    /// ERR-9: the reports of a refused reading are taken back from the last,
    /// as the analyser does. Each is found by its own place, and only those
    /// after it move.
    #[test]
    fn a_report_taken_back_visits_only_those_after_it() {
        const COUNT: usize = 1000;
        let mut sources = SourceMap::new();
        let file = sources.add("t.hgl", "x".repeat(COUNT)).unwrap();
        let report = |index: usize| sample(file, index as u32, Severity::Error);
        let mut diagnostics = Diagnostics::new();
        diagnostics.extend((0..COUNT).map(report));
        for index in (0..COUNT).rev() {
            assert_eq!(diagnostics.remove(index), report(index));
        }
        assert!(diagnostics.said.is_empty());
        assert_eq!(diagnostics.visited, 0);

        diagnostics.extend((0..COUNT).map(report));
        diagnostics.remove(COUNT - 11);
        assert_eq!(diagnostics.visited, 10);
    }

    /// ERR-9: reports of one place and code move together when an earlier one
    /// is taken out, and each is visited once. Those of another place among
    /// them move too.
    #[test]
    fn reports_of_one_place_move_once_when_the_first_is_taken_out() {
        const COUNT: usize = 100;
        let mut sources = SourceMap::new();
        let file = sources.add("t.hgl", "abc").unwrap();
        // Each third report is at the other place.
        let report = |index: usize| {
            let start = u32::from(index % 3 == 2);
            sample(file, start, Severity::Error).with_note(index.to_string())
        };
        let mut diagnostics = Diagnostics::new();
        diagnostics.extend((0..COUNT).map(report));
        assert_eq!(diagnostics.remove(0), report(0));
        assert_eq!(diagnostics.visited, COUNT - 1);
        // The next is between others of its key, and only those after it move.
        assert_eq!(diagnostics.remove(49), report(50));
        assert_eq!(diagnostics.visited, COUNT - 1 + COUNT - 51);
        let mut places: Vec<usize> = diagnostics.said.values().flatten().copied().collect();
        places.sort_unstable();
        assert!(places.into_iter().eq(0..COUNT - 2));
        for (index, item) in diagnostics.as_slice().iter().enumerate() {
            let alike = &diagnostics.said[&(item.primary, item.code.clone())];
            assert!(alike.is_sorted(), "{alike:?}");
            assert!(alike.contains(&index), "{index}: {alike:?}");
        }
    }

    /// ERR-9, UNIT-14: the callers that merge the reports of several
    /// applications, and the HGraph emitter with its refusals, leave the
    /// search for an equal one to the sink. A second search changes no output
    /// and is outside the counts of the tests above, so their text is what
    /// shows it, whatever the report is called.
    #[test]
    fn a_report_is_searched_for_by_the_sink_alone() {
        let lower = hgl_test_paths::fixture!("crates/hgl_lower/src/lib.rs");
        let rust = hgl_test_paths::fixture!("crates/hgl_rust/src/program.rs");
        let hgraph = hgl_test_paths::fixture!("crates/hgl_hgraph/src/lib.rs");
        for (name, text) in [
            ("hgl_lower", lower),
            ("hgl_rust", rust),
            ("hgl_hgraph", hgraph),
        ] {
            let merge = "diagnostics.extend(local.as_slice().iter().cloned());";
            assert_eq!(text.matches(merge).count(), 1, "{name}");
        }
        let searches: Vec<(&str, usize)> = [
            ("hgl_lower", lower),
            ("hgl_rust", rust),
            ("hgl_hgraph", hgraph),
            (
                "hgl_hgraph emit",
                hgl_test_paths::fixture!("crates/hgl_hgraph/src/emit.rs"),
            ),
            (
                "hgl_hgraph assemble",
                hgl_test_paths::fixture!("crates/hgl_hgraph/src/assemble.rs"),
            ),
        ]
        .into_iter()
        .map(|(name, text)| (name, text.matches(".as_slice().contains(").count()))
        .filter(|(_, count)| *count > 0)
        .collect();
        assert!(searches.is_empty(), "{searches:?}");
    }

    /// Reports of one place and code are taken back from the last.
    #[test]
    fn reports_of_one_place_are_taken_back() {
        let mut sources = SourceMap::new();
        let file = sources.add("t.hgl", "abc").unwrap();
        let report = |note: u32| sample(file, 0, Severity::Error).with_note(note.to_string());
        let mut diagnostics = Diagnostics::new();
        diagnostics.extend((0..10).map(report));
        diagnostics.truncate(4);
        assert!(!diagnostics.emit(report(3)));
        assert!(diagnostics.emit(report(4)));
        assert_eq!(diagnostics.remove(1), report(1));
        assert!(!diagnostics.emit(report(4)));
        assert!(diagnostics.emit(report(1)));
        diagnostics.truncate(0);
        assert!(diagnostics.said.is_empty());
    }

    /// What a sink takes over from another keeps its kind: a report is there
    /// once (ERR-9), and a deferred warning is still to be published.
    #[test]
    fn a_sink_takes_over_reports_and_deferred_warnings() {
        let mut sources = SourceMap::new();
        let file = sources.add("t.hgl", "abcdef").unwrap();
        let mut diagnostics = Diagnostics::new();
        diagnostics.emit(sample(file, 0, Severity::Error));
        let mut other = Diagnostics::new();
        other.emit(sample(file, 0, Severity::Error));
        other.emit(sample(file, 1, Severity::Error));
        other.defer_warning(sample(file, 2, Severity::Warning));
        diagnostics.absorb(other);
        assert_eq!(diagnostics.len(), 2);
        assert_eq!(diagnostics.warning_mark(), 1);
        diagnostics.publish_warnings();
        assert_eq!(diagnostics.len(), 3);
    }

    /// ERR-9: only an error whose whole place is inside rejects a place.
    #[test]
    fn a_place_is_rejected_by_an_error_inside_it() {
        let mut sources = SourceMap::new();
        let file = sources.add("t.hgl", "abcdef").unwrap();
        let other = sources.add("u.hgl", "abcdef").unwrap();
        let at = |file, start, end| Location::new(file, Span::new(start, end));
        let mut diagnostics = Diagnostics::new();
        diagnostics.emit(sample(file, 2, Severity::Warning));
        assert!(!diagnostics.rejected_within(at(file, 0, 6)));
        diagnostics.emit(sample(file, 2, Severity::Error));
        assert!(diagnostics.rejected_within(at(file, 0, 6)));
        assert!(diagnostics.rejected_within(at(file, 2, 3)));
        assert!(!diagnostics.rejected_within(at(file, 3, 6)));
        assert!(!diagnostics.rejected_within(at(file, 0, 2)));
        assert!(!diagnostics.rejected_within(at(other, 0, 6)));
    }

    #[test]
    fn sorting_orders_by_file_then_position() {
        let mut sources = SourceMap::new();
        let first = sources.add("a.hgl", "abc").unwrap();
        let second = sources.add("b.hgl", "abc").unwrap();
        let mut diagnostics = Diagnostics::new();
        diagnostics.emit(sample(second, 0, Severity::Error));
        diagnostics.emit(sample(first, 2, Severity::Error));
        diagnostics.emit(sample(first, 1, Severity::Error));
        diagnostics.sort_by_location();
        let order: Vec<(usize, u32)> = diagnostics
            .as_slice()
            .iter()
            .map(|item| (item.primary.file.index(), item.primary.span.start))
            .collect();
        assert_eq!(order, [(0, 1), (0, 2), (1, 0)]);
    }
}
