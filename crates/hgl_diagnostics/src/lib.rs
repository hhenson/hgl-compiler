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
    /// The names that the call's spreads give. `None` where the call has a
    /// spread whose names are not known. `Arc` shares the one list between the
    /// reports of the call.
    pub forwarded: Option<Arc<[String]>>,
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
            unsupported_reason: None,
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
            unsupported_reason,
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
            && *unsupported_reason == other.unsupported_reason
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

/// Tells one report of a sink from every other, equal text or not. A report
/// keeps its number where [`Diagnostics::amend`] changes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReportId(u64);

/// The numbers of the reports of a sink.
#[derive(Debug, Clone, Default)]
struct Numbers {
    /// That of each report, in the order of the reports.
    given: Vec<ReportId>,
    /// The place of each number in `given`.
    places: HashMap<ReportId, usize>,
    /// For a report that an amendment made equal to another, the one that is
    /// kept for both.
    kept: HashMap<ReportId, ReportId>,
    /// The next one to give.
    next: u64,
    /// The reports told since [`Diagnostics::start_noting`], while it is asked.
    noted: Option<Vec<ReportId>>,
}

/// Two sinks are equal where they report the same, however it was numbered.
impl PartialEq for Numbers {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Numbers {}

impl Numbers {
    /// Numbers a new last report.
    fn push(&mut self) {
        let id = ReportId(self.next);
        self.next += 1;
        self.push_back(id);
    }

    /// Gives a new last report the number `id`, which it had before.
    fn push_back(&mut self, id: ReportId) {
        self.places.insert(id, self.given.len());
        self.given.push(id);
    }

    /// Takes out the number at `index`. Each after it moves one place left.
    fn remove(&mut self, index: usize) {
        let id = self.given.remove(index);
        self.places.remove(&id);
        for (place, id) in self.given.iter().enumerate().skip(index) {
            self.places.insert(*id, place);
        }
    }

    /// Takes over the numbers in a new order.
    fn reorder(&mut self, given: Vec<ReportId>) {
        self.places = (given.iter().enumerate())
            .map(|(place, &id)| (id, place))
            .collect();
        self.given = given;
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
    numbers: Numbers,
    // Where in `items` the reports of a place and code are, in ascending
    // order. Only one of those can equal a new report of that place and
    // code, so `emit` compares it with no other.
    said: HashMap<(Location, Code), Vec<usize>>,
    pending_warnings: Vec<Diagnostic>,
    // GEN-16i can defer a whole module's warnings together. Keep the
    // vector for publication order and index only unpublished warnings.
    pending_keys: HashSet<(Location, Code)>,
    // How many reports `emit` and `contains` have compared with another. In a
    // `Cell`, which a `&self` method can change.
    #[cfg(test)]
    compared: std::cell::Cell<usize>,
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

    /// Appends a diagnostic, unless one that reports the same is there:
    /// equal in every field, its message and related places too, but for the
    /// name it suggests and the note that a settled suggestion adds to its
    /// notes ([`Diagnostic::same_report`], ERR-9). False where one is, and
    /// then [`Diagnostics::len`] stays as it was.
    pub fn emit(&mut self, diagnostic: Diagnostic) -> bool {
        self.take_in(diagnostic).1
    }

    /// Appends a diagnostic as [`Diagnostics::emit`] does, and gives the number
    /// of the report that then says it: the equal one, where one was there. For
    /// a stage that changes its report later ([`Diagnostics::index_of`]).
    pub fn emit_numbered(&mut self, diagnostic: Diagnostic) -> ReportId {
        let (index, _) = self.take_in(diagnostic);
        self.numbers.given[index]
    }

    /// Where the report that says `diagnostic` is, and whether it is new.
    fn take_in(&mut self, diagnostic: Diagnostic) -> (usize, bool) {
        let alike = self
            .said
            .entry((diagnostic.primary, diagnostic.code.clone()))
            .or_default();
        // A reading apart can have settled another suggestion, or none.
        let equal = alike
            .iter()
            .position(|&index| self.items[index].same_report(&diagnostic));
        #[cfg(test)]
        {
            let compared = equal.map_or(alike.len(), |at| at + 1);
            self.compared.set(self.compared.get() + compared);
        }
        if let Some(at) = equal {
            let index = alike[at];
            self.note(index);
            return (index, false);
        }
        let index = self.items.len();
        alike.push(index);
        self.items.push(diagnostic);
        self.numbers.push();
        self.note(index);
        (index, true)
    }

    /// Notes each report told from here on, until [`Diagnostics::noted`]: one
    /// emitted, one amended, and one that an equal report repeats. So a caller
    /// learns what a check reported without a look at the other reports.
    pub fn start_noting(&mut self) {
        self.numbers.noted = Some(Vec::new());
    }

    /// The reports told since [`Diagnostics::start_noting`], which ends. One
    /// can be there twice, or be removed again.
    pub fn noted(&mut self) -> Vec<ReportId> {
        self.numbers.noted.take().unwrap_or_default()
    }

    /// Notes the report at `index` as told again, for a check that finds its
    /// fault reported there and adds nothing.
    pub fn note(&mut self, index: usize) {
        if let Some(noted) = &mut self.numbers.noted {
            noted.push(self.numbers.given[index]);
        }
    }

    /// Where the report `id` is among [`Diagnostics::as_slice`], if it is not
    /// removed. For one that an amendment made equal to another, that is where
    /// the one kept for both is.
    pub fn index_of(&self, mut id: ReportId) -> Option<usize> {
        while let Some(&kept) = self.numbers.kept.get(&id) {
            id = kept;
        }
        self.numbers.places.get(&id).copied()
    }

    /// Changes the report at `index`, which keeps its place and stays the same
    /// report ([`ReportId`]). Where it is then the same as another, as
    /// [`Diagnostic::same_report`] and so [`Diagnostics::emit`] have it (ERR-9),
    /// the earlier of the two is kept, and both numbers lead to it.
    pub fn amend(&mut self, index: usize, change: impl FnOnce(Diagnostic) -> Diagnostic) {
        // `change` can panic, so it ends before the sink is touched.
        let changed = change(self.items[index].clone());
        let old = std::mem::replace(&mut self.items[index], changed);
        self.forget(&old, index);
        let changed = &self.items[index];
        let alike = self
            .said
            .entry((changed.primary, changed.code.clone()))
            .or_default();
        let equal = alike
            .iter()
            .copied()
            .find(|&other| self.items[other].same_report(changed));
        // The places ascend, so the search gives where this one belongs.
        let at = alike.partition_point(|&other| other < index);
        alike.insert(at, index);
        let Some(other) = equal else {
            self.note(index);
            return;
        };
        let (first, second) = (index.min(other), index.max(other));
        let (kept, dropped) = (self.numbers.given[first], self.numbers.given[second]);
        self.remove(second);
        self.numbers.kept.insert(dropped, kept);
        self.note(first);
    }

    /// True where a report equal to `diagnostic` in every field is there.
    /// It looks at the reports of that place and code alone. To add a
    /// report once, call [`Diagnostics::emit`] and do not ask this first.
    /// Emitting asks less: it leaves out the suggestion, and the note that a
    /// settled one adds to the notes ([`Diagnostic::same_report`]), so it can
    /// refuse a report that is not there in every field.
    pub fn contains(&self, diagnostic: &Diagnostic) -> bool {
        self.said
            .get(&(diagnostic.primary, diagnostic.code.clone()))
            .is_some_and(|alike| {
                alike.iter().any(|&index| {
                    #[cfg(test)]
                    self.compared.set(self.compared.get() + 1);
                    self.items[index] == *diagnostic
                })
            })
    }

    /// Where the report is that says the same as `diagnostic`, as
    /// [`Diagnostics::emit`] has it. It looks at the reports of that place and
    /// code alone.
    pub fn position(&self, diagnostic: &Diagnostic) -> Option<usize> {
        let alike = (self.said).get(&(diagnostic.primary, diagnostic.code.clone()))?;
        (alike.iter().copied()).find(|&index| self.items[index].same_report(diagnostic))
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
            self.numbers.remove(self.items.len());
            self.forget(&dropped, self.items.len());
        }
    }

    /// Removes and returns, in their order, the diagnostics from `start` on
    /// that `taken` picks by place and report. The others keep their order and
    /// their numbers ([`ReportId`]).
    pub fn take_from(
        &mut self,
        start: usize,
        mut taken: impl FnMut(usize, &Diagnostic) -> bool,
    ) -> Vec<Diagnostic> {
        // `taken` can panic, so every decision finishes before the sink is touched.
        let picked: Vec<bool> = self.items[start..]
            .iter()
            .enumerate()
            .map(|(at, report)| taken(start + at, report))
            .collect();
        if !picked.contains(&true) {
            return Vec::new();
        }
        let mut later = Vec::with_capacity(picked.len());
        let mut given = Vec::with_capacity(picked.len());
        while self.items.len() > start {
            let index = self.items.len() - 1;
            let report = self.items.pop().expect("longer than `start`");
            let id = self.numbers.given[index];
            self.numbers.remove(index);
            self.forget(&report, index);
            later.push(report);
            given.push(id);
        }
        let mut removed = Vec::new();
        for ((report, id), take) in later
            .into_iter()
            .rev()
            .zip(given.into_iter().rev())
            .zip(picked)
        {
            if take {
                removed.push(report);
                continue;
            }
            self.said
                .entry((report.primary, report.code.clone()))
                .or_default()
                .push(self.items.len());
            self.items.push(report);
            self.numbers.push_back(id);
        }
        removed
    }

    /// Removes and returns the diagnostic at `index`, shifting every
    /// one after it left. A stage that reports a diagnostic itself,
    /// and hands its report to a caller that re-reports it after a
    /// rollback, takes the reported one out this way.
    pub fn remove(&mut self, index: usize) -> Diagnostic {
        let removed = self.items.remove(index);
        self.numbers.remove(index);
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

    /// Says that the unknown names of `call`, among the diagnostics after the
    /// first `from`, are of the declaration `callee`: of a struct that its
    /// place names and the call does not, or of a pair the one that was chosen.
    pub fn name_callee(&mut self, from: usize, call: CallSite, callee: (usize, usize)) {
        for names in self.names_of(from, call) {
            names.callee.get_or_insert(callee);
        }
    }

    /// Says which names the spreads of `call` give, for its unknown names among
    /// the diagnostics after the first `from`.
    pub fn name_forwarded(&mut self, from: usize, call: CallSite, forwarded: Vec<String>) {
        let forwarded: Arc<[String]> = forwarded.into();
        for names in self.names_of(from, call) {
            names.forwarded = Some(forwarded.clone());
        }
    }

    /// The unknown names of `call` that the diagnostics after the first `from`
    /// seek.
    fn names_of(&mut self, from: usize, call: CallSite) -> impl Iterator<Item = &mut CallNames> {
        self.items.iter_mut().skip(from).filter_map(move |item| {
            let Some(Suggestion::Sought(sought)) = item.suggestion.0.as_deref_mut() else {
                return None;
            };
            match &mut sought.among {
                Among::Call(names) if names.call == call => Some(&mut **names),
                _ => None,
            }
        })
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
        let given = std::mem::take(&mut self.numbers.given);
        let mut numbered: Vec<_> = std::mem::take(&mut self.items)
            .into_iter()
            .zip(given)
            .collect();
        numbered.sort_by_key(|(item, _)| (item.primary.file, item.primary.span.start));
        let (items, given) = numbered.into_iter().unzip();
        self.items = items;
        self.numbers.reorder(given);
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

    /// ERR-9: a report is the same one after it is amended, moved or sorted, and
    /// one that an equal report repeats is noted as told again.
    #[test]
    fn a_report_keeps_its_number() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "0123456789").unwrap();
        let at = |start| sample(file, start, Severity::Error);
        let mut sink = Diagnostics::new();
        sink.emit(at(5));
        sink.start_noting();
        sink.emit(at(3));
        sink.emit(at(5));
        let noted = sink.noted();
        assert_eq!(noted.len(), 2);
        let (third, fifth) = (noted[0], noted[1]);
        assert_eq!(sink.index_of(fifth), Some(0));
        sink.start_noting();
        sink.amend(0, |report| report.with_note("more"));
        assert_eq!(sink.noted(), [fifth]);
        assert_eq!(sink.index_of(fifth), Some(0));
        assert_eq!(sink.as_slice()[0].notes, ["more"]);
        sink.emit(at(1));
        sink.sort_by_location();
        assert_eq!(sink.index_of(third), Some(1));
        assert_eq!(sink.index_of(fifth), Some(2));
        sink.remove(1);
        assert_eq!(sink.index_of(third), None);
        assert_eq!(sink.index_of(fifth), Some(1));
        sink.truncate(1);
        assert_eq!(sink.index_of(fifth), None);
        // Nothing is noted unless it is asked for.
        assert!(sink.noted().is_empty());
    }

    /// ERR-9: a report emitted for its number has that of an equal one before
    /// it, and keeps it where others are taken from around it.
    #[test]
    fn a_report_keeps_its_number_where_others_are_taken() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "0123456789").unwrap();
        let at = |start| sample(file, start, Severity::Error);
        let mut sink = Diagnostics::new();
        let ids = [1, 2, 3, 4].map(|start| sink.emit_numbered(at(start)));
        assert_eq!(sink.emit_numbered(at(3)), ids[2]);
        assert_eq!(sink.len(), 4);
        let taken = sink.take_from(1, |place, report| place == 1 || *report == at(4));
        assert_eq!(taken, [at(2), at(4)]);
        assert_eq!(sink.as_slice(), [at(1), at(3)]);
        assert_eq!(
            ids.map(|id| sink.index_of(id)),
            [Some(0), None, Some(1), None]
        );
        assert_eq!(sink.position(&at(3)), Some(1));
        assert_eq!(sink.position(&at(4)), None);
        // One told again is another report.
        let again = sink.emit_numbered(at(4));
        assert!(!ids.contains(&again));
        assert!(!sink.emit(at(3)));
    }

    /// ERR-9: a selection that panics leaves the sink, its numbers and its
    /// index as they were, even after earlier reports were picked.
    #[test]
    fn a_take_from_that_panics_leaves_the_sink_as_it_was() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "0123456789").unwrap();
        let at = |start| sample(file, start, Severity::Error);
        let mut sink = Diagnostics::new();
        let ids = [1, 2, 3, 4].map(|start| sink.emit_numbered(at(start)));
        // The sink is looked at after the panic, which the compiler asks to
        // have stated.
        let taken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = sink.take_from(1, |place, _| {
                if place == 2 {
                    panic!("the selection fails");
                }
                true
            });
        }));
        assert!(taken.is_err());
        assert_eq!(sink.as_slice(), [at(1), at(2), at(3), at(4)]);
        assert_eq!(
            ids.map(|id| sink.index_of(id)),
            [Some(0), Some(1), Some(2), Some(3)]
        );
        for start in [1, 2, 3, 4] {
            assert!(!sink.emit(at(start)));
        }
    }

    /// ERR-9: a change that panics leaves the report as it was, and an equal
    /// one is still refused.
    #[test]
    fn a_change_that_panics_leaves_the_sink_as_it_was() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "0123456789").unwrap();
        let report = sample(file, 5, Severity::Error);
        let mut sink = Diagnostics::new();
        sink.emit(report.clone());
        // The sink is looked at after the panic, which the compiler asks to
        // have stated.
        let amended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            sink.amend(0, |_| panic!("the change fails"));
        }));
        assert!(amended.is_err());
        assert!(!sink.emit(report.clone()));
        assert_eq!(sink.as_slice(), [report]);
    }

    /// ERR-9: where an amendment makes two reports equal, the earlier is kept
    /// and is found by the number of each, also after another such amendment.
    #[test]
    fn reports_that_become_equal_are_found_by_either_number() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "0123456789").unwrap();
        let noted = |note: &str| sample(file, 5, Severity::Error).with_note(note);
        for amended in [0, 1] {
            let mut sink = Diagnostics::new();
            sink.start_noting();
            sink.emit(noted("first"));
            sink.emit(noted("second"));
            sink.emit(noted("third"));
            sink.emit(sample(file, 7, Severity::Error));
            let ids = sink.noted();
            let places = |sink: &Diagnostics| -> Vec<_> {
                ids.iter().map(|&id| sink.index_of(id)).collect()
            };
            let other = sink.as_slice()[1 - amended].clone();
            sink.start_noting();
            sink.amend(amended, |_| other.clone());
            assert_eq!(sink.noted(), [ids[0]]);
            assert_eq!(sink.as_slice()[0], other);
            assert_eq!(places(&sink), [Some(0), Some(0), Some(1), Some(2)]);

            // The one kept is amended by the number of the one dropped.
            let index = sink.index_of(ids[1]).unwrap();
            sink.amend(index, |report| report.with_note("more"));
            assert_eq!(sink.as_slice()[0], other.clone().with_note("more"));
            sink.amend(1, |_| other.clone().with_note("more"));
            assert_eq!(places(&sink), [Some(0), Some(0), Some(0), Some(1)]);
            assert!(!sink.emit(other.clone().with_note("more")));
            assert!(sink.emit(other));
            sink.remove(0);
            assert_eq!(places(&sink), [None, None, None, Some(0)]);
        }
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
                let id = diagnostics.numbers.given[index];
                assert_eq!(diagnostics.index_of(id), Some(index));
            }
            assert_eq!(diagnostics.numbers.places.len(), diagnostics.len());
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
        diagnostics.amend(30, |report| report.with_note("amended"));
        indexed(&diagnostics);
        diagnostics.amend(30, |_| report(30));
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
            diagnostics.compared.set(0);
            diagnostics.publish_warnings();
            diagnostics.compared.get()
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
        // The index gives the one report of its place.
        diagnostics.compared.set(0);
        assert!(batch.iter().all(|report| diagnostics.contains(report)));
        assert_eq!(diagnostics.compared.get(), COUNT);

        // Another application has each report with another note. A caller
        // that searched first would compare each with all there are.
        let noted = batch
            .iter()
            .map(|report| report.clone().with_note("another"));
        diagnostics.compared.set(0);
        diagnostics.extend(noted);
        assert_eq!(diagnostics.compared.get(), COUNT);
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

    /// ERR-9: lowering, the targets and the analyser, with the reports of an
    /// instance, leave the search for an equal report to the sink. A search of
    /// the whole list changes no output and is outside the counts of the tests
    /// above, so their text is what shows it, whatever the report is called.
    #[test]
    fn a_report_is_searched_for_by_the_sink_alone() {
        let lower = hgl_test_paths::fixture!("crates/hgl_lower/src/lib.rs");
        let rust = hgl_test_paths::fixture!("crates/hgl_rust/src/program.rs");
        let hgraph = hgl_test_paths::fixture!("crates/hgl_hgraph/src/lib.rs");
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
            (
                "hgl_analyser instance",
                hgl_test_paths::fixture!("crates/hgl_analyser/src/instance.rs"),
            ),
            (
                "hgl_analyser forwarding_walk",
                hgl_test_paths::fixture!("crates/hgl_analyser/src/values/forwarding_walk.rs"),
            ),
            (
                "hgl_analyser lifting",
                hgl_test_paths::fixture!("crates/hgl_analyser/src/values/lifting.rs"),
            ),
            (
                "hgl_analyser line_reports",
                hgl_test_paths::fixture!(
                    "crates/hgl_analyser/src/values/requirements/line_reports.rs"
                ),
            ),
            (
                "hgl_analyser instances",
                hgl_test_paths::fixture!(
                    "crates/hgl_analyser/src/values/requirements/instances.rs"
                ),
            ),
            (
                "hgl_analyser type_tests",
                hgl_test_paths::fixture!(
                    "crates/hgl_analyser/src/values/requirements/type_tests.rs"
                ),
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

    /// A suggestion is a note of its report, and two readings that differ in
    /// it alone made one report.
    #[test]
    fn a_suggestion_settles_to_a_note_and_makes_no_other_report() {
        let mut sources = SourceMap::new();
        let file = sources.add("a.hgl", "abc").unwrap();
        let at = |start| sample(file, start, Severity::Error).with_note("help");
        let plain = at(0);
        let mut diagnostics = Diagnostics::new();
        diagnostics.emit(at(0).seeking("totl", Among::Scope));
        diagnostics.emit(at(1).seeking("x", Among::Modules));
        diagnostics.emit(at(2).seeking("x", None));
        diagnostics.settle_suggestions(|at, sought| {
            assert_eq!(at.span.start == 0, sought.among == Among::Scope);
            (sought.among == Among::Scope).then(|| format!("not `{}`", sought.name))
        });
        let [found, unfound, unsought] = diagnostics.as_slice() else {
            panic!("no report is added or lost");
        };
        assert_eq!(found.notes, ["help", "not `totl`"]);
        assert!(found.sought().is_none());
        assert!(*found != plain && found.same_report(&plain) && plain.same_report(found));
        assert_eq!((unfound, unsought), (&at(1), &at(2)));
        assert!(!found.same_report(&plain.clone().with_note("more")));
        // Before it is settled it does not count either.
        let pending = plain.clone().seeking("totl", Among::Scope);
        assert_eq!(pending, plain);
        assert_eq!(pending, plain.clone().seeking("totl", Among::Modules));
        // A reading that found no name adds no second report.
        assert!(!diagnostics.emit(plain.clone()));
        assert!(diagnostics.emit(plain.with_note("more")));
    }

    /// ERR-9: an amendment that leaves two reports to differ only in the name
    /// that one suggests makes them one, whichever of them it changes.
    #[test]
    fn reports_that_an_amendment_leaves_to_differ_in_a_suggestion_are_one() {
        let mut sources = SourceMap::new();
        let file = sources.add("a.hgl", "abc").unwrap();
        let plain = sample(file, 0, Severity::Error);
        for amended in [0, 1] {
            let mut sink = Diagnostics::new();
            sink.start_noting();
            let sought = plain.clone().seeking("totl", Among::Scope);
            let reports = [sought, plain.clone()];
            for (index, report) in reports.into_iter().enumerate() {
                // The one to amend lacks the label that the other has.
                sink.emit(if index == amended {
                    report
                } else {
                    report.with_related(plain.primary, "a route")
                });
            }
            let ids = sink.noted();
            sink.settle_suggestions(|_, sought| Some(format!("not `{}`", sought.name)));
            assert_eq!(sink.len(), 2);
            sink.amend(amended, |told| told.with_related(plain.primary, "a route"));
            let [report] = sink.as_slice() else {
                panic!("{amended}: {sink:?}");
            };
            assert_eq!(report.notes, ["not `totl`"]);
            assert_eq!(report.related.len(), 1);
            assert!(ids.iter().all(|&id| sink.index_of(id) == Some(0)));
        }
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
