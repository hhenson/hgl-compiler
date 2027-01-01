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
pub mod nearest;
pub mod render;

use std::collections::HashSet;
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
#[derive(Debug, Clone, Copy, Eq)]
#[cfg_attr(not(test), derive(PartialEq, Hash))]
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

/// A name that nothing has, and where the one that was probably meant is
/// looked for. A stage only says this much as it reports: many a report is
/// made in a reading that is then taken back. The search waits until the
/// reports are final ([`Diagnostics::settle_suggestions`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sought {
    /// The name as written.
    pub name: Box<str>,
    /// What could stand in its place.
    pub among: Among,
}

/// The names that could stand where an unknown one is written. A module or a
/// declaration is given by its position in the analysed program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Among {
    /// What is in scope at the report's place, of the kind the place takes.
    Scope,
    /// The modules a `use` can name.
    Modules,
    /// What a module exports.
    Exports(usize),
    /// The fields, members or properties of a declaration of a module.
    Members(usize, usize),
    /// The parameters, options or fields that a call can name.
    Call(Box<CallNames>),
    /// These few names.
    Names {
        /// What has them, as the note writes it: `` `date` ``.
        of: String,
        /// What each is: `a property`.
        noun: &'static str,
        /// The names.
        names: Vec<String>,
        /// The call that can write each once, if one does.
        call: Option<CallSite>,
    },
}

/// A call as written: the numbers of its owner and its term in the analysed
/// program.
pub type CallSite = (u32, u32);

/// An argument of a call under a name that nothing has. It says where the
/// call and the callee are, and copies no name of theirs: a program can have
/// as many such calls as its callee has parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallNames {
    /// The callee as the note writes it: `` `total` ``.
    pub of: Box<str>,
    /// The module and declaration of the callee. `None` for the one that the
    /// callee's name is bound to.
    pub callee: Option<(usize, usize)>,
    /// The call, whose other arguments each take a name away.
    pub call: CallSite,
    /// Where the name is written.
    pub section: Section,
    /// The names that are taken and the number of arguments without one, where
    /// they are not those that the call writes for the callee.
    pub taken: Option<(Vec<String>, usize)>,
}

/// Where a call writes an argument's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// In the parentheses, or a struct's keyed braces.
    Arguments,
    /// In the braces before them.
    Braces,
    /// In the braces of an operator whose operands stand elsewhere: after its
    /// symbol, or in a requirement.
    Configuration,
    /// In the braces of a service or an adaptor that is named and not called.
    Options,
    /// Among the arguments that reach a function given to the call.
    Callback,
    /// Among the inputs of a function type that an operator is given for.
    Reference,
}

/// The name that was probably meant, before and after it is looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suggestion {
    /// Still to be looked for.
    Sought(Sought),
    /// Found: this line is one of the report's notes.
    Note(String),
}

/// A report's [`Suggestion`], if it has one. It is no part of what the report
/// is: two readings that differ in it alone report one problem, and a list
/// that holds the one holds the other.
#[derive(Debug, Clone, Default)]
pub struct Suggested(Option<Box<Suggestion>>);

impl PartialEq for Suggested {
    fn eq(&self, _: &Suggested) -> bool {
        true
    }
}

impl Eq for Suggested {}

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
    /// Of a report of an unknown name: the one that was probably meant.
    pub suggestion: Suggested,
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
            project_lacks_entry: false,
            rule: None,
            notes: Vec::new(),
            related: Vec::new(),
            suggestion: Suggested::default(),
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

    /// Says that `name`, which nothing has, may be a misspelling of one of
    /// `among`. `None` leaves the report as it is.
    pub fn seeking(mut self, name: &str, among: impl Into<Option<Among>>) -> Diagnostic {
        self.suggestion = Suggested(among.into().map(|among| {
            Box::new(Suggestion::Sought(Sought {
                name: name.into(),
                among,
            }))
        }));
        self
    }

    /// The name still to be looked for, where there is one.
    pub fn sought(&self) -> Option<&Sought> {
        match self.suggestion.0.as_deref() {
            Some(Suggestion::Sought(sought)) => Some(sought),
            _ => None,
        }
    }

    /// True where `other` reports the same problem in the same words,
    /// whatever name each suggests.
    pub fn same_report(&self, other: &Diagnostic) -> bool {
        // Destructuring without `..` makes a new field a compile error until
        // the comparison includes it.
        let Diagnostic {
            severity,
            category,
            code,
            primary,
            message,
            unsupported_form,
            project_lacks_entry,
            rule,
            notes: _,
            related,
            suggestion: _,
        } = self;
        *primary == other.primary
            && *code == other.code
            && *severity == other.severity
            && *category == other.category
            && *message == other.message
            && *unsupported_form == other.unsupported_form
            && *project_lacks_entry == other.project_lacks_entry
            && *rule == other.rule
            && *related == other.related
            && self.own_notes().eq(other.own_notes())
    }

    /// The notes, without the one that suggests a name.
    fn own_notes(&self) -> impl Iterator<Item = &String> {
        let suggested = match self.suggestion.0.as_deref() {
            Some(Suggestion::Note(note)) => Some(note),
            _ => None,
        };
        self.notes
            .iter()
            .filter(move |note| Some(*note) != suggested)
    }
}

/// The sink compiler stages report into: an ordered list of diagnostics.
///
/// A stage receives `&mut Diagnostics` (a mutable reference, like a non-const
/// `Diagnostics&` in C++) and calls [`Diagnostics::emit`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diagnostics {
    items: Vec<Diagnostic>,
    pending_warnings: Vec<Diagnostic>,
    // GEN-16i can defer a whole module's warnings together. Keep the
    // vector for publication order and index only unpublished warnings.
    pending_keys: HashSet<(Location, Code)>,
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
        self.items.append(&mut self.pending_warnings);
        self.pending_keys.clear();
    }

    /// Appends a diagnostic.
    pub fn emit(&mut self, diagnostic: Diagnostic) {
        self.items.push(diagnostic);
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
        self.items.truncate(len);
    }

    /// Removes and returns the diagnostic at `index`, shifting every
    /// one after it left. A stage that reports a diagnostic itself,
    /// and hands its report to a caller that re-reports it after a
    /// rollback, takes the reported one out this way.
    pub fn remove(&mut self, index: usize) -> Diagnostic {
        self.items.remove(index)
    }

    /// Says that the unknown names of `call`, among the diagnostics after the
    /// first `from`, are of the declaration `callee`. For a struct that its
    /// place names and the call does not.
    pub fn name_callee(&mut self, from: usize, call: CallSite, callee: (usize, usize)) {
        for item in self.items.iter_mut().skip(from) {
            if let Some(Suggestion::Sought(sought)) = item.suggestion.0.as_deref_mut()
                && let Among::Call(names) = &mut sought.among
                && names.call == call
            {
                names.callee.get_or_insert(callee);
            }
        }
    }

    /// Looks for each name still sought, and adds what `find` says of it to
    /// the notes of its report. `find` is given the report's place.
    pub fn settle_suggestions(
        &mut self,
        mut find: impl FnMut(Location, &Sought) -> Option<String>,
    ) {
        for item in &mut self.items {
            let Some(sought) = item.sought() else {
                continue;
            };
            let note = find(item.primary, sought);
            item.notes.extend(note.clone());
            item.suggestion = Suggested(note.map(|note| Box::new(Suggestion::Note(note))));
        }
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hgl_source::SourceMap;

    // Count actual location comparisons in this test thread, including
    // the ones a linear scan would make. Production derives both traits.
    thread_local! {
        static COMPARISONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    impl PartialEq for Location {
        fn eq(&self, other: &Self) -> bool {
            COMPARISONS.set(COMPARISONS.get() + 1);
            self.file == other.file && self.span == other.span
        }
    }

    impl std::hash::Hash for Location {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            (self.file, self.span).hash(state);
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
        COMPARISONS.set(0);
        for start in 0..2000 {
            diagnostics.defer_warning(unused(start));
        }
        let mark = diagnostics.warning_mark();
        assert_eq!(mark, 2000);
        // Allow ample room for hash collisions. A scan compares 1,999,000 pairs.
        let comparisons = COMPARISONS.get();
        assert!(
            comparisons < 32 * mark,
            "{comparisons} location comparisons"
        );
        diagnostics.defer_warning(unused(0).with_note("duplicate"));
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
        diagnostics.defer_warning(unused(0));
        diagnostics.publish_warnings();
        assert_eq!(diagnostics.len(), mark + 2);
        assert_eq!(diagnostics.as_slice()[mark + 1], unused(0));
    }

    /// A suggestion is a note of its report, and two readings that differ in
    /// it alone made one report.
    #[test]
    fn a_suggestion_settles_to_a_note_and_makes_no_other_report() {
        let mut sources = SourceMap::new();
        let file = sources.add("a.hgl", "abc").unwrap();
        let plain = sample(file, 0, Severity::Error).with_note("help");
        let mut diagnostics = Diagnostics::new();
        diagnostics.emit(plain.clone().seeking("totl", Among::Scope));
        diagnostics.emit(plain.clone().seeking("x", Among::Modules));
        diagnostics.emit(plain.clone().seeking("x", None));
        diagnostics.settle_suggestions(|at, sought| {
            assert_eq!(at, plain.primary);
            (sought.among == Among::Scope).then(|| format!("not `{}`", sought.name))
        });
        let [found, unfound, unsought] = diagnostics.as_slice() else {
            panic!("no report is added or lost");
        };
        assert_eq!(found.notes, ["help", "not `totl`"]);
        assert!(found.sought().is_none());
        assert!(*found != plain && found.same_report(&plain) && plain.same_report(found));
        assert_eq!((unfound, unsought), (&plain, &plain));
        assert!(!found.same_report(&plain.clone().with_note("more")));
        // Before it is settled it does not count either.
        let pending = plain.clone().seeking("totl", Among::Scope);
        assert_eq!(pending, plain);
        assert_eq!(pending, plain.seeking("totl", Among::Modules));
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
