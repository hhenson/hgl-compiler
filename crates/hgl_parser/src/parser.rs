//! The parser's machinery: the cursor, the event list, error reports, and
//! taking a reading back.
//!
//! The grammar itself is in the [`crate::grammar`] modules, written as
//! methods on [`Parser`]. This module holds what they share.
//!
//! Three ideas carry most of it:
//!
//! * **Line breaks are asked for, not read.** The cursor steps over line
//!   breaks, and the grammar asks about the ones before the cursor's
//!   token. LEX-5 has three cases. Inside most delimiters a line break
//!   never counts (the [`Context`]). Two or more between two tokens, as
//!   around a blank line, always end the statement ([`Parser::cut`]): no
//!   required piece is taken across them. A single one is ignored where
//!   the statement is incomplete, which is wherever the grammar requires
//!   more, and otherwise ends the statement only when the token after it
//!   could begin a new one ([`Parser::nl`], asked wherever a statement
//!   could end).
//! * **Context.** Whether a line break counts, whether `{` may start an
//!   expression, and whether `>` compares, depend on what encloses the
//!   cursor. [`Context`] holds those answers and each delimiter replaces it.
//! * **Probes.** Where one token cannot tell two readings apart, the parser
//!   tries a reading, notes whether it worked, and takes it back
//!   ([`Parser::choose`]). Nothing is lost by this: the grammar functions
//!   only append to lists, and taking back is cutting the lists short.

use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Category, Code, Diagnostic, Location};
use hgl_lexer::TokenKind;
use hgl_source::{FileId, Span};

use crate::angles::{RangeKey, Split, Trial};
use crate::codes;
use crate::event::Event;
use crate::grammar::closers::{Angles, Closers};
use crate::grammar::{can_begin, is_list_recovery_keyword, is_reserved_word};
use crate::input::Input;
use crate::kind::SyntaxKind;

/// What the enclosing construct lets the cursor's tokens mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Context {
    /// A line break can end what is being parsed (LEX-5). False inside
    /// parentheses, brackets, angle brackets and braces that hold a list.
    pub(crate) newlines: bool,
    /// `{` opens the body of the enclosing `when` or `while`, so it cannot
    /// start an expression here (CTRL-9).
    pub(crate) no_brace: bool,
    /// `>` closes the enclosing generic argument list, so it is not a
    /// comparison here (GEN-14).
    pub(crate) no_gt: bool,
    /// A comma here separates entries, so `a<b, c>(d)` could be two
    /// comparisons (GEN-14).
    pub(crate) comma_list: bool,
    /// A `:` or a `::` here can be a slice's, so `a::b` is a qualified
    /// name only where `a` is an import alias (EXPR-35).
    pub(crate) slice: bool,
    /// These brackets belong directly to an assignment target (`place`),
    /// where a slice `::` inside angle arguments must still be exposed so
    /// EXPR-35 condition 7 reports it at `::`.
    pub(crate) place_slice: bool,
    /// A default can end before a keyword used as the next field's name.
    pub(crate) field_default: bool,
    /// GEN-3d: nested type arguments may use strip_null as a type.
    pub(crate) in_requires: bool,
    /// The token position of the `<` of the argument list that this is
    /// directly inside. It is no part of a decision's key: it says where
    /// an application is noted, not how one reads.
    pub(crate) angle: Option<usize>,
    /// GEN-14c: the names directly inside that list whose `<` compares,
    /// as an index into [`Parser::comparing`].
    pub(crate) compares: Option<usize>,
    /// GEN-14c: the `>` that closes that list, where it is known: a name
    /// directly inside the list has its `<` compare unless a `>` before
    /// this one is left for it.
    pub(crate) closes: Option<usize>,
}

impl Context {
    /// Statements or members, one to a line.
    pub(crate) const BLOCK: Context = Context {
        newlines: true,
        no_brace: false,
        no_gt: false,
        comma_list: false,
        slice: false,
        place_slice: false,
        field_default: false,
        in_requires: false,
        angle: None,
        compares: None,
        closes: None,
    };
    /// Comma-separated expressions: parentheses, sequence brackets,
    /// ordinary call arguments.
    pub(crate) const LIST: Context = Context {
        newlines: false,
        no_brace: false,
        no_gt: false,
        comma_list: true,
        slice: false,
        place_slice: false,
        field_default: false,
        in_requires: false,
        angle: None,
        compares: None,
        closes: None,
    };
    /// Delimiters whose commas, if any, do not separate expressions:
    /// import sets, constraint sets, property lists, pack types.
    pub(crate) const PLAIN: Context = Context {
        newlines: false,
        no_brace: false,
        no_gt: false,
        comma_list: false,
        slice: false,
        place_slice: false,
        field_default: false,
        in_requires: false,
        angle: None,
        compares: None,
        closes: None,
    };
    /// The brackets of an index or a slice. Any delimiter inside them
    /// replaces this context, so what it says of `a::b` holds only
    /// "outside any parentheses, brackets or braces within them" (EXPR-35).
    pub(crate) const INDEX: Context = Context {
        slice: true,
        ..Context::PLAIN
    };
    /// The brackets of an index directly on an assignment target (`place`),
    /// where a slice is never assigned (EXPR-35, condition 7).
    pub(crate) const PLACE_INDEX: Context = Context {
        place_slice: true,
        ..Context::INDEX
    };
    /// Generic parameters or arguments.
    pub(crate) const ANGLE: Context = Context {
        newlines: false,
        no_brace: false,
        no_gt: true,
        comma_list: false,
        slice: false,
        place_slice: false,
        field_default: false,
        in_requires: false,
        angle: None,
        compares: None,
        closes: None,
    };

    /// This context where what is read must end before the brackets of a
    /// slice can go on, as the condition of an `if` must at its `{`: no
    /// `::` there is the slice's (EXPR-35).
    pub(crate) fn within_slice_part(self) -> Context {
        Context {
            slice: false,
            place_slice: false,
            ..self
        }
    }

    /// The context flags packed into one number, for use in a lookup key.
    fn bits(self) -> u8 {
        u8::from(self.newlines)
            | u8::from(self.no_brace) << 1
            | u8::from(self.no_gt) << 2
            | u8::from(self.comma_list) << 3
            | u8::from(self.slice) << 4
            | u8::from(self.place_slice) << 5
            | u8::from(self.field_default) << 6
            | u8::from(self.in_requires) << 7
    }
}

/// A name as it is written, after the alias that qualifies it, if any.
pub(crate) type WrittenName<'a> = (Option<&'a str>, &'a str);

/// What a decision depends on beside its place: [`Context::bits`], the
/// names from there on that compare, and [`Context::closes`].
type ContextKey = (u8, Option<usize>, Option<usize>);

/// An answer kept for later. Where the bound on pending lists had a part in
/// it, also in how many of them it was found. It holds in as many or more:
/// with fewer around it, more can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Kept<T> {
    pub(crate) answer: T,
    limited_at: Option<usize>,
}

/// The answer of a probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The reading the probe is named for holds.
    Yes,
    /// It does not.
    No,
    /// It holds and so does the other reading. Only the constructor probe
    /// gives this answer (GEN-14).
    Both,
}

/// The questions a probe answers. Each names its "yes" reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Choice {
    /// `name<...>(...)` constructs a generic type, rather than comparing.
    Constructor,
    /// An argument that is a name with explicit generic arguments and no call (FN-17).
    FunctionReference,
    /// A name with explicit generic arguments and no call, where no
    /// operand follows the closing `>` for a comparison to take (FN-17d).
    ReferenceOnly,
    /// A generic argument is a type, rather than an expression.
    GenericArgument,
    /// A constraint operand is a type, rather than an expression.
    Operand,
    /// A constraint term is a relation such as `T in {i64, f64}`.
    Relation,
    /// A statement that starts with a name is an assignment.
    Assignment,
    /// A contextual `case` starts a complete switch label (LEX-10).
    CaseLabel,
    /// A brace and `for` start a pack comprehension instead of a block (FN-19).
    PackComprehension,
    /// A braced operand contains comma- or colon-delimited entries (EXPR-9).
    BracedCollection,
    /// A line that begins `expect(` is an `expect` clause: `raises`
    /// follows its condition (FN-20), rather than a store call.
    ExpectClause,
    /// An argument that is a name with braced options and no call: an
    /// `interface_reference` (SVC-3a).
    InterfaceReference,
}

/// The opening brackets that directly follow what they apply to (LEX-27).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bracket {
    /// The `(` of a call: `f(x)`, `Box<i64>(x)`, `eval f(x)`.
    Call,
    /// The `[` of an index: `rows[i]`.
    Index,
    /// The `(` of a parameter list: `fn f(x: i64)`, `fn(x) => x`.
    Parameters,
    /// The `<` of generic parameters or arguments: `fn f<T>`, `list<i64>`.
    Generics,
    /// The `{` of a cardinality: `...T{1:*}`.
    Cardinality,
}

/// A place in the event list a node may later be started from. See
/// [`Event::Mark`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mark(usize);

/// One error, with the token position it was reported at.
pub(crate) struct Report {
    /// Index of the significant token the cursor stood on.
    pub(crate) at: usize,
    /// The error.
    pub(crate) diagnostic: Diagnostic,
}

/// Where a statement whose header ends at a `{` began: see
/// [`Parser::drop_misread_header`].
pub(crate) struct HeaderStart {
    position: usize,
    events: usize,
    runs: usize,
    errors: usize,
    /// The errors reported before the block being read.
    before_block: usize,
    /// True once a block of the statement held an error.
    misread: bool,
}

/// Everything a probe may change, saved so it can be put back.
pub(crate) struct Snapshot {
    position: usize,
    events: usize,
    runs: usize,
    reports: usize,
    errors: usize,
    last_error_at: Option<usize>,
    context: Context,
    glued_assign: Option<usize>,
    entry_start: Option<usize>,
}

/// The shape of an angle-bracketed list that was just parsed.
#[derive(Default)]
pub(crate) struct AngleList {
    /// Number of entries.
    pub(crate) count: usize,
    /// Token position of each comma between entries.
    pub(crate) commas: Vec<usize>,
    /// True when the closing `>` was found.
    pub(crate) closed: bool,
    /// Token position at which each entry started.
    pub(crate) starts: Vec<usize>,
}

/// GEN-14c: a name in an argument list whose `<` compares, and those after
/// it. A list of such names is kept as its first one and the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Comparing {
    /// Token position of the name.
    pub(crate) name: usize,
    /// Index of the rest in [`Parser::comparing`].
    pub(crate) rest: Option<usize>,
}

/// The state of one parse.
///
/// `'a` is a lifetime: the parser borrows the tokens and the source text
/// for as long as it lives and copies neither.
pub(crate) struct Parser<'a> {
    pub(crate) input: &'a Input<'a>,
    file: FileId,
    /// Index of the significant token the cursor stands on.
    pub(crate) position: usize,
    events: Vec<Event>,
    /// GEN-14: undecided openings at the current delimiter level and
    /// the retained trial for each opening.
    runs: Vec<(usize, RangeKey)>,
    reports: Vec<Report>,
    /// Number of errors found, counting those not reported because one was
    /// already reported at the same token. Grammar functions compare it
    /// before and after a piece to learn whether the piece was clean.
    pub(crate) errors: usize,
    /// Token position of the last error reported.
    pub(crate) last_error_at: Option<usize>,
    /// What the enclosing construct allows.
    pub(crate) context: Context,
    /// Set when `>=` has been taken as the `>` that closes a generic
    /// argument list (LEX-17): the cursor is then standing where the `=`
    /// would have been, at this position.
    glued_assign: Option<usize>,
    /// The token position of the statement, member or declaration being
    /// parsed. The line breaks before it have separated it from the one
    /// before, and are not counted against its first token.
    entry_start: Option<usize>,
    /// A token position at which a name is read as a plain name, not as
    /// the start of generic arguments. Set while the comparison reading of
    /// `name < ...` is tried (GEN-14).
    pub(crate) no_generic_at: Option<usize>,
    /// GEN-14: resume both readings at this token, with the surrounding
    /// operators and suffixes still pending.
    pub(crate) comparison_end: Option<usize>,
    /// Where the type of an `x is S` ends (EXPR-34): no operator that binds
    /// tighter than a comparison goes on from there.
    pub(crate) type_test_end: Option<usize>,
    /// The expression nodes and commas of successful comparison trials.
    comparisons: crate::angles::Trials,
    /// CTRL-6: for the name that a `return` takes before a label on its
    /// line, the events of the label that the name begins without it.
    labels: crate::return_labels::Labels,
    /// Answers already worked out, so that probes nested in probes do not
    /// repeat work. The key is the question, the token position and the
    /// context.
    decisions: HashMap<(Choice, usize, ContextKey), Kept<Verdict>>,
    /// The lists of names that [`Context::compares`] refers to.
    pub(crate) comparing: Vec<Comparing>,
    /// The index of each entry of `comparing`, so that equal lists share one.
    pub(crate) comparing_index: HashMap<Comparing, usize>,
    /// GEN-14c: for each argument list read so far, which names in it
    /// compare. The key is the position of its `<`, whether a call has to
    /// follow it, and whether a comma may follow that call.
    pub(crate) argument_lists: HashMap<(usize, bool, bool), Kept<Option<usize>>>,
    /// The applications read directly inside the argument lists in
    /// progress: the `<` of the list, and the name that is applied.
    pub(crate) applications: Vec<(usize, usize)>,
    /// Number of probes in progress: more than one when a probe meets a
    /// question of its own.
    pub(crate) probing: usize,
    /// Token positions at which an entry of a generic argument list has
    /// started, in a list that then never reached its `>`. Any list with
    /// an entry starting at one of these reads the same tokens to the same
    /// end, so a probe that comes to one need not read on. Where a name
    /// stands beside the position, that holds for the lists that follow
    /// that name alone ([`Parser::argument_list`]).
    pub(crate) unclosed_from: HashSet<(usize, Option<WrittenName<'a>>)>,
    /// Current nesting depth.
    depth: usize,
    /// The argument lists in progress in a later entry of another one,
    /// each read only to find where that one ends.
    pub(crate) pending_lists: usize,
    /// For each token, whether a `>` stands after it inside the same
    /// brackets. Where none does, no angle list closes.
    angle_ahead: Vec<bool>,
    /// Which angle brackets of the input could belong together (GEN-14c).
    pub(crate) angles: Angles,
    /// What has been found so far of the `>` that close argument lists.
    pub(crate) closers: Closers,
    /// How often the bound on pending lists has stopped a reading. An
    /// answer that it had a part in counts again where it is used.
    pub(crate) limited: usize,
    /// The depth past which nesting is reported, not read:
    /// [`crate::Limits::nesting`].
    max_depth: usize,
    /// The import aliases read so far. Imports precede every declaration
    /// of their file (UNIT-2), so within one these are all of them.
    aliases: HashSet<String>,
}

impl<'a> Parser<'a> {
    /// A parser at the start of `input` that reads nesting up to
    /// `max_depth` levels deep. `aliases` are import aliases declared
    /// outside `input`: those of the file a documentation example is in.
    pub(crate) fn new(
        input: &'a Input<'a>,
        file: FileId,
        max_depth: usize,
        aliases: HashSet<String>,
    ) -> Parser<'a> {
        Parser {
            input,
            file,
            position: 0,
            events: Vec::new(),
            runs: Vec::new(),
            reports: Vec::new(),
            errors: 0,
            last_error_at: None,
            context: Context::BLOCK,
            glued_assign: None,
            entry_start: None,
            no_generic_at: None,
            decisions: HashMap::new(),
            comparing: Vec::new(),
            comparing_index: HashMap::new(),
            argument_lists: HashMap::new(),
            applications: Vec::new(),
            comparison_end: None,
            type_test_end: None,
            comparisons: Default::default(),
            labels: Default::default(),
            probing: 0,
            unclosed_from: HashSet::new(),
            depth: 0,
            limited: 0,
            pending_lists: 0,
            angle_ahead: angles_ahead(input),
            angles: Angles::new(input),
            closers: Closers::default(),
            max_depth,
            aliases,
        }
    }

    /// Ends the parse, giving the events, the errors found and the other
    /// readings kept.
    pub(crate) fn finish_parse(
        self,
    ) -> (
        Vec<Event>,
        Vec<Diagnostic>,
        crate::angles::Trials,
        crate::return_labels::Labels,
    ) {
        let reports = self
            .reports
            .into_iter()
            .map(|report| report.diagnostic)
            .collect();
        (self.events, reports, self.comparisons, self.labels)
    }

    /// Keep a successful trial across rollback (GEN-14). Its marks
    /// become local to a fragment starting at the original name.
    pub(crate) fn retain_comparison(
        &mut self,
        snapshot: &Snapshot,
        split: bool,
        nested_call: Option<(usize, usize)>,
    ) {
        let first = snapshot.events;
        let events = self.fragment_since(snapshot);
        let nested = self.runs[snapshot.runs..]
            .iter()
            .filter_map(|&(event, key)| {
                let trial = self.comparisons.get(&key)?;
                if trial.split {
                    Some(Split::Here(event - first + 1))
                } else if trial.may_split() {
                    Some(Split::Nested(key))
                } else {
                    None
                }
            })
            .collect();
        self.comparisons.insert(
            (
                snapshot.position,
                self.position,
                snapshot.context.comma_list,
                nested_call.is_some(),
            ),
            Trial {
                nested_call,
                events,
                split,
                nested,
            },
        );
    }

    /// The events since `snapshot` as a fragment of their own.
    fn fragment_since(&self, snapshot: &Snapshot) -> Vec<Event> {
        let first = snapshot.events;
        let mut events = vec![Event::Start(SyntaxKind::Fragment)];
        events.extend(self.events[first..].iter().map(|event| match *event {
            Event::StartAt(mark, kind) => Event::StartAt(mark - first + 1, kind),
            other => other,
        }));
        events.push(Event::Finish);
        events
    }

    /// CTRL-6: keep what `label` reads at the cursor, a whole label, beside
    /// the value that the parser takes there. Nothing moves.
    pub(crate) fn retain_label(&mut self, label: impl FnOnce(&mut Self)) {
        // What a probe reads is read again for the tree.
        if self.probing > 0 {
            return;
        }
        let snapshot = self.snapshot();
        let no_generic_at = self.no_generic_at;
        let comparison_end = self.comparison_end;
        let type_test_end = self.type_test_end;
        self.probing += 1;
        label(self);
        self.probing -= 1;
        let events = self.fragment_since(&snapshot);
        self.labels.insert(snapshot.position, events);
        self.rollback(&snapshot);
        self.no_generic_at = no_generic_at;
        self.comparison_end = comparison_end;
        self.type_test_end = type_test_end;
    }

    /// GEN-14: record the event before wrapping the application.
    pub(crate) fn undecided(&mut self, start: usize) {
        self.runs.push((
            self.events.len(),
            (start, self.position, self.context.comma_list, false),
        ));
    }

    /// GEN-14c: register the shorter reading at the enclosing call so
    /// additive restrictions reach it even when its own name cannot compare.
    pub(crate) fn shorter_run(&mut self, start: usize) -> bool {
        let key = (start, self.position, self.context.comma_list, true);
        if self.comparisons.contains_key(&key) {
            self.runs.push((self.events.len(), key));
            return true;
        }
        false
    }

    /// EXPR-9: a comma can stand inside a nested comparison trial.
    pub(crate) fn may_split(&self, mark: Mark) -> bool {
        self.runs
            .iter()
            .rev()
            .take_while(|(event, _)| *event >= mark.0)
            .any(|(_, key)| self.comparisons.get(key).is_some_and(Trial::may_split))
    }

    /// EXPR-16, GEN-3 and EXPR-9: the delimiter following a prefix
    /// can rule out comparisons or comma splits at this level. Nested
    /// calls and parentheses retain their own choices.
    pub(crate) fn restrict_runs(&mut self, mark: Mark, additive: bool) {
        let mut pending = Vec::new();
        for &(index, key) in self
            .runs
            .iter()
            .rev()
            .take_while(|(event, _)| *event >= mark.0)
        {
            if additive || self.comparisons.get(&key).is_some_and(|trial| trial.split) {
                Self::require_constructor(&mut self.events[index]);
            } else {
                pending.push(key);
            }
        }
        // In a pair, a<b<c,d>(e)>(f) may still compare a if b takes
        // its comma as a generic separator. Restrict just the run that
        // would expose the comma, even several trials down.
        while let Some(key) = pending.pop() {
            let Some(trial) = self.comparisons.get_mut(&key) else {
                continue;
            };
            for split in trial.nested.drain(..) {
                match split {
                    Split::Here(event) => Self::require_constructor(&mut trial.events[event]),
                    Split::Nested(child) => pending.push(child),
                }
            }
        }
    }

    fn require_constructor(event: &mut Event) {
        if let Event::StartAt(_, kind) = event {
            *kind = SyntaxKind::TypedConstructor;
        }
    }

    // ---- Cursor ----

    /// Kind of the token under the cursor; [`SyntaxKind::Eof`] at the end.
    pub(crate) fn current(&self) -> SyntaxKind {
        self.input.kind(self.position)
    }

    /// Kind of the token `n` places after the cursor.
    pub(crate) fn nth(&self, n: usize) -> SyntaxKind {
        self.input.kind(self.position + n)
    }

    /// Offset of the closing brace for the opening brace at `open`,
    /// counting nested braces. Returns none if the opening brace is absent
    /// or unclosed.
    pub(crate) fn matching_brace(&self, open: usize) -> Option<usize> {
        if self.nth(open) != SyntaxKind::LBrace {
            return None;
        }
        let mut depth = 1;
        for offset in open + 1.. {
            match self.nth(offset) {
                SyntaxKind::LBrace => depth += 1,
                SyntaxKind::RBrace if depth == 1 => return Some(offset),
                SyntaxKind::RBrace => depth -= 1,
                SyntaxKind::Eof => return None,
                _ => {}
            }
        }
        None
    }

    /// True when the token under the cursor is of `kind`.
    pub(crate) fn at(&self, kind: SyntaxKind) -> bool {
        self.current() == kind
    }

    /// The name that starts at the token `name`, with the alias that
    /// qualifies it, if any.
    pub(crate) fn name_at(&self, name: usize) -> WrittenName<'a> {
        let last = self.name_end(name) - 1;
        let alias = (last != name).then(|| self.input.text(name));
        (alias, self.input.text(last))
    }

    /// The token position just after the name that starts at `name`.
    pub(crate) fn name_end(&self, name: usize) -> usize {
        let qualified = self.input.kind(name + 1) == SyntaxKind::ColonColon;
        name + if qualified { 3 } else { 1 }
    }

    /// The token position at which the name before the token `end` starts.
    pub(crate) fn name_start(&self, end: usize) -> usize {
        let qualified = end >= 3 && self.input.kind(end - 2) == SyntaxKind::ColonColon;
        end.saturating_sub(if qualified { 3 } else { 1 })
    }

    /// True when the `<` under the cursor has a `>` of its own
    /// ([`Angles`]).
    pub(crate) fn at_paired_angle(&self) -> bool {
        self.angles.is_paired(self.position)
    }

    /// Text of the token `n` places after the cursor.
    pub(crate) fn text(&self, n: usize) -> &'a str {
        self.input.text(self.position + n)
    }

    /// True when the token under the cursor is the name `word`.
    ///
    /// This is how a contextual name such as `const` or `case` is
    /// recognised: the lexer gives it as an identifier and its position
    /// gives it its meaning (LEX-9, LEX-10).
    pub(crate) fn at_word(&self, word: &str) -> bool {
        self.nth_word(0, word)
    }

    /// True when the token `n` places after the cursor is the name `word`.
    pub(crate) fn nth_word(&self, n: usize, word: &str) -> bool {
        self.nth(n) == SyntaxKind::Ident && self.text(n) == word
    }

    /// The line breaks that count before the token `n` places after the
    /// cursor: 0, 1, or 2 for two or more. None counts where the context
    /// ignores line breaks, or before the first token of an entry.
    fn breaks_at(&self, n: usize) -> u8 {
        let index = self.position + n;
        if !self.context.newlines || self.entry_start == Some(index) {
            return 0;
        }
        self.input.line_breaks_before(index)
    }

    /// True when the declaration or statement in progress ends before the
    /// cursor's token, given that it can end there (LEX-5). It does when
    /// two or more line breaks stand between, and when one does and the
    /// cursor's token can begin a declaration or statement: such a token
    /// begins one. A token that cannot, such as `+` or `.`, continues the
    /// line before.
    ///
    /// The grammar asks this wherever what it has parsed could be all
    /// there is: before a suffix, a binary operator, an `else`.
    pub(crate) fn nl(&self) -> bool {
        self.nl_at(0)
    }

    /// As [`Parser::nl`], for the token `n` places after the cursor.
    pub(crate) fn nl_at(&self, n: usize) -> bool {
        match self.breaks_at(n) {
            0 => false,
            1 => can_begin(self.nth(n)),
            _ => true,
        }
    }

    /// LEX-5, LEX-9: a field name followed by its separator starts a
    /// member on the next line, even when the name is `is` or `else`.
    pub(crate) fn field_after_default(&self) -> bool {
        self.context.field_default
            && self.broken()
            && self.nth_member_name(0)
            && !self.cut_at(1)
            && matches!(self.nth(1), SyntaxKind::Colon | SyntaxKind::Eq)
    }

    /// True when two or more line breaks stand before the cursor's token.
    /// LEX-5: they "always separate", so nothing the grammar requires next
    /// is taken across them. A single line break before something
    /// required is ignored: the statement is incomplete.
    pub(crate) fn cut(&self) -> bool {
        self.cut_at(0)
    }

    /// As [`Parser::cut`], for the token `n` places after the cursor.
    pub(crate) fn cut_at(&self, n: usize) -> bool {
        self.breaks_at(n) >= 2
    }

    /// True when any line break that counts stands before the cursor's
    /// token.
    pub(crate) fn broken(&self) -> bool {
        self.broken_at(0)
    }

    /// As [`Parser::broken`], for the token `n` places after the cursor.
    pub(crate) fn broken_at(&self, n: usize) -> bool {
        self.breaks_at(n) >= 1
    }

    /// True when the token `n` places after the cursor directly follows
    /// the token before it, with nothing between them (LEX-27).
    pub(crate) fn adjacent_at(&self, n: usize) -> bool {
        self.input.adjacent(self.position + n)
    }

    /// True when a call's `(` or an index's `[` `n` places after the
    /// cursor belongs to the token before it (LEX-27): it touches that
    /// token, or it stands apart on the same line, which
    /// [`Parser::attached`] then reports. After a line break that counts
    /// it belongs to nothing: it begins a statement of its own (LEX-5).
    pub(crate) fn suffix_at(&self, n: usize) -> bool {
        self.adjacent_at(n) || !self.broken_at(n)
    }

    /// LEX-27: "An opening bracket directly follows what it applies to".
    /// Reports the bracket under the cursor, as `bracket` describes it,
    /// when something stands between it and the token before. The caller
    /// reads on all the same: what was meant is plain.
    pub(crate) fn attached(&mut self, bracket: Bracket) {
        if self.adjacent_at(0) {
            return;
        }
        let message = match bracket {
            Bracket::Call => "a call's `(` directly follows what it calls",
            Bracket::Index => "an index's `[` directly follows what it indexes",
            Bracket::Parameters => "a parameter list's `(` directly follows what it belongs to",
            Bracket::Generics => {
                "the `<` of generic parameters or arguments directly follows the name"
            }
            Bracket::Cardinality => "a cardinality's `{` directly follows the pack it bounds",
        };
        self.error(message, "LEX-27", Some("remove what stands between them"));
    }

    /// Says that the cursor's token starts a statement, member or
    /// declaration: the line breaks before it have separated it from the
    /// one before and are not counted against it.
    pub(crate) fn begin_entry(&mut self) {
        self.entry_start = Some(self.position);
    }

    /// True when the statement can go on at the cursor's token: no blank
    /// line stands before it. Reports that `what` was expected, at the end
    /// of the last line, when one does.
    pub(crate) fn goes_on(&mut self, what: &str) -> bool {
        if self.cut() {
            self.expected(what);
            return false;
        }
        true
    }

    /// True when the cursor's token is the first on its line, whatever the
    /// context. Recovery uses this to find where to resume.
    pub(crate) fn at_line_start(&self) -> bool {
        self.position == 0 || self.input.line_break_before(self.position)
    }

    /// Takes the cursor's token into the open node and moves on. Does
    /// nothing at the end of the input.
    pub(crate) fn bump(&mut self) {
        if !self.at(SyntaxKind::Eof) {
            self.events.push(Event::Token);
            self.position += 1;
        }
    }

    /// Takes the cursor's token when it is of `kind`, unless a blank line
    /// stands before it (LEX-5). A single line break is crossed: this is
    /// for a token the grammar needs next, so the statement is incomplete
    /// without it.
    pub(crate) fn eat(&mut self, kind: SyntaxKind) -> bool {
        let found = self.at(kind) && !self.cut();
        if found {
            self.bump();
        }
        found
    }

    /// Takes the cursor's token as [`Parser::eat`] does; reports when it
    /// is not of `kind`.
    pub(crate) fn expect(&mut self, kind: SyntaxKind) -> bool {
        if self.eat(kind) {
            return true;
        }
        self.expected(&describe(kind));
        false
    }

    /// Takes an identifier; reports that `what` was expected otherwise.
    pub(crate) fn expect_name(&mut self, what: &str) -> bool {
        if self.eat(SyntaxKind::Ident) {
            return true;
        }
        self.expected(what);
        false
    }

    /// Takes the name `word`, as [`Parser::eat`] takes a token; reports
    /// when it is not there.
    pub(crate) fn expect_word(&mut self, word: &str) -> bool {
        if self.at_word(word) && !self.cut() {
            self.bump();
            return true;
        }
        self.expected(&format!("`{word}`"));
        false
    }

    /// True at a member name: an identifier, or a reserved word.
    ///
    /// LEX-9: "A member name is any word of identifier form, a hard
    /// reserved word included: the name of a struct field or enum
    /// member, a member reached with `.`, and a named-argument label
    /// cannot be taken for what the word reserves". So `quote.time`, a
    /// field called `list` and `order.if` are read, though none of those
    /// words can name a local or a function.
    pub(crate) fn at_member_name(&self) -> bool {
        self.nth_member_name(0)
    }

    /// As [`Parser::at_member_name`], `n` places after the cursor.
    pub(crate) fn nth_member_name(&self, n: usize) -> bool {
        let kind = self.nth(n);
        kind == SyntaxKind::Ident || is_reserved_word(kind)
    }

    /// Takes a member name; reports otherwise.
    pub(crate) fn expect_member_name(&mut self) -> bool {
        if self.at_member_name() && !self.cut() {
            self.bump();
            return true;
        }
        self.expected("a member name");
        false
    }

    /// Remembers the name under the cursor as an import alias (UNIT-2).
    pub(crate) fn declare_alias(&mut self) {
        self.aliases.insert(self.text(0).to_string());
    }

    /// True at `name::` where the `::` is a slice's and qualifies nothing.
    ///
    /// EXPR-35, condition 9: directly in brackets, `a::b` is a qualified
    /// name where `a` is an import alias and a name stands on each side,
    /// and otherwise the slice from `a` on, every `b`-th. An alias that a
    /// parameter or a local hides is still read as the alias.
    pub(crate) fn slice_after_name(&self) -> bool {
        self.context.slice
            && self.nth(1) == SyntaxKind::ColonColon
            && !(self.nth(2) == SyntaxKind::Ident && self.aliases.contains(self.text(0)))
    }

    /// True at `name::name`, a `qualified_name`.
    pub(crate) fn qualified_ahead(&self) -> bool {
        self.nth(1) == SyntaxKind::ColonColon
            && self.nth(2) == SyntaxKind::Ident
            && !self.nl_at(1)
            && !self.slice_after_name()
    }

    // ---- Nodes ----

    /// Opens a node of `kind` at the cursor.
    pub(crate) fn start(&mut self, kind: SyntaxKind) {
        self.events.push(Event::Start(kind));
    }

    /// Closes the innermost open node.
    pub(crate) fn finish(&mut self) {
        self.events.push(Event::Finish);
    }

    /// Remembers the cursor's place, so that what is parsed next can be
    /// wrapped in a node once its kind is known.
    pub(crate) fn mark(&mut self) -> Mark {
        self.events.push(Event::Mark);
        Mark(self.events.len() - 1)
    }

    /// Wraps everything parsed since `mark` in a node of `kind`.
    pub(crate) fn wrap(&mut self, mark: Mark, kind: SyntaxKind) {
        self.events.push(Event::StartAt(mark.0, kind));
        self.events.push(Event::Finish);
    }

    /// Takes the cursor's token as a node of `kind` holding just it.
    pub(crate) fn leaf(&mut self, kind: SyntaxKind) {
        self.start(kind);
        self.bump();
        self.finish();
    }

    // ---- Context and depth ----

    /// Runs `parse` with `context` in place of the current one.
    ///
    /// `impl FnOnce(&mut Self) -> R` is "any function or closure that can
    /// be called once with the parser and gives an `R`".
    pub(crate) fn nested<R>(&mut self, context: Context, parse: impl FnOnce(&mut Self) -> R) -> R {
        // Delimiters change newline handling but stay inside the requirement.
        let mut context = context;
        context.in_requires |= self.context.in_requires;
        let outer = std::mem::replace(&mut self.context, context);
        let runs = self.runs.len();
        let result = parse(self);
        self.runs.truncate(runs);
        self.context = outer;
        result
    }

    /// Goes one level deeper. False, with a report, at the nesting limit;
    /// the caller then parses nothing. A true answer is paired with
    /// [`Parser::leave`].
    pub(crate) fn enter(&mut self) -> bool {
        if self.depth >= self.max_depth {
            let span = self.input.span(self.position);
            let message = format!("nesting deeper than {} levels is not read", self.max_depth);
            self.report(span, Code::Local(codes::NESTING_LIMIT), message, None, None);
            return false;
        }
        self.depth += 1;
        true
    }

    /// Comes back up one level.
    pub(crate) fn leave(&mut self) {
        self.depth -= 1;
    }

    // ---- Errors ----

    /// Records an error at the cursor. A second error at the same token is
    /// counted and not recorded: one token, one report.
    pub(crate) fn report(
        &mut self,
        span: Span,
        code: Code,
        message: String,
        rule: Option<&'static str>,
        note: Option<&str>,
    ) {
        self.errors += 1;
        if self.last_error_at == Some(self.position) {
            return;
        }
        self.last_error_at = Some(self.position);
        self.push_report(span, self.position, code, message, rule, note);
    }

    fn push_report(
        &mut self,
        span: Span,
        at: usize,
        code: Code,
        message: String,
        rule: Option<&'static str>,
        note: Option<&str>,
    ) {
        let location = Location::new(self.file, span);
        let mut diagnostic = Diagnostic::error(Category::Parse, code, location, message);
        if let Some(rule) = rule {
            diagnostic = diagnostic.with_rule(rule);
        }
        if let Some(note) = note {
            diagnostic = diagnostic.with_note(note);
        }
        self.reports.push(Report { at, diagnostic });
    }

    /// Where an "expected" error points and what it says was found.
    ///
    /// At the end of a line the error points just after the last token
    /// read, which is where the missing piece belongs, not at whatever
    /// the next line begins with. At the end of the file it points at the
    /// end of the file, after any blank lines and comments that close
    /// it: TST-13 matches an error there on "the EOF position's line".
    fn found(&self) -> (Span, String) {
        let after_previous = match self.position.checked_sub(1) {
            Some(index) => self.input.span(index).end,
            None => 0,
        };
        if self.at(SyntaxKind::Eof) {
            // Past the last token, `span` is the empty span at the end
            // of the file.
            (self.input.span(self.position), "end of file".to_string())
        } else if self.broken() {
            (Span::empty(after_previous), "end of line".to_string())
        } else {
            let text = self.text(0);
            let shown =
                if self.at(SyntaxKind::Str) && (text.len() > 40 || text.contains(['\n', '\r'])) {
                    "a string literal".to_string()
                } else {
                    format!("`{text}`")
                };
            (self.input.span(self.position), shown)
        }
    }

    /// Reports "expected `what`, found ...".
    pub(crate) fn expected(&mut self, what: &str) {
        self.expected_with(what, None, None);
    }

    /// As [`Parser::expected`], citing the rule that requires `what`.
    pub(crate) fn expected_rule(&mut self, what: &str, rule: &'static str) {
        self.expected_with(what, Some(rule), None);
    }

    /// As [`Parser::expected`], with an optional rule and note.
    pub(crate) fn expected_with(
        &mut self,
        what: &str,
        rule: Option<&'static str>,
        note: Option<&str>,
    ) {
        let (span, found) = self.found();
        let message = format!("expected {what}, found {found}");
        let code = Code::Catalogued(codes::SYNTAX_EXPECTED_TOKEN);
        self.report(span, code, message, rule, note);
    }

    /// Reports `message` against the cursor's token.
    pub(crate) fn error(&mut self, message: &str, rule: &'static str, note: Option<&str>) {
        let span = self.input.span(self.position);
        let code = Code::Catalogued(codes::SYNTAX_EXPECTED_TOKEN);
        self.report(span, code, message.to_string(), Some(rule), note);
    }

    /// Reports `message` against the token at position `at`, which the
    /// cursor has already passed. Always recorded.
    pub(crate) fn error_behind(&mut self, at: usize, message: &str, rule: &'static str) {
        self.errors += 1;
        let span = self.input.span(at);
        let code = Code::Catalogued(codes::SYNTAX_EXPECTED_TOKEN);
        self.push_report(span, at, code, message.to_string(), Some(rule), None);
    }

    /// Reports that `what` was expected where the token at position `at`
    /// stands, which the cursor has already passed. Always recorded.
    pub(crate) fn expected_behind(
        &mut self,
        at: usize,
        what: &str,
        rule: &'static str,
        note: &str,
    ) {
        self.errors += 1;
        let span = self.input.span(at);
        let message = format!("expected {what}, found `{}`", self.input.text(at));
        let code = Code::Catalogued(codes::SYNTAX_EXPECTED_TOKEN);
        self.push_report(span, at, code, message, Some(rule), Some(note));
    }

    /// Number of errors recorded so far. With [`Parser::errors_between`].
    pub(crate) fn report_count(&self) -> usize {
        self.reports.len()
    }

    /// The token position of the report number `index`.
    pub(crate) fn report_position(&self, index: usize) -> Option<usize> {
        self.reports.get(index).map(|report| report.at)
    }

    /// True when an error recorded since `first_report` stands before token
    /// position `end`.
    pub(crate) fn errors_between(&self, first_report: usize, end: usize) -> bool {
        self.reports[first_report..]
            .iter()
            .any(|report| report.at < end)
    }

    // ---- Probes ----

    /// Saves what a probe may change.
    pub(crate) fn snapshot(&self) -> Snapshot {
        Snapshot {
            position: self.position,
            events: self.events.len(),
            runs: self.runs.len(),
            reports: self.reports.len(),
            errors: self.errors,
            last_error_at: self.last_error_at,
            context: self.context,
            glued_assign: self.glued_assign,
            entry_start: self.entry_start,
        }
    }

    /// Puts back what `snapshot` saved, forgetting everything parsed and
    /// reported since.
    pub(crate) fn rollback(&mut self, snapshot: &Snapshot) {
        self.position = snapshot.position;
        self.events.truncate(snapshot.events);
        self.runs.truncate(snapshot.runs);
        self.reports.truncate(snapshot.reports);
        self.errors = snapshot.errors;
        self.last_error_at = snapshot.last_error_at;
        self.context = snapshot.context;
        self.glued_assign = snapshot.glued_assign;
        self.entry_start = snapshot.entry_start;
    }

    /// Answers `choice` at the cursor by running `probe`, then takes back
    /// everything the probe did. The caller parses the chosen reading
    /// afterwards, for real.
    ///
    /// An answer is kept and reused: a probe may itself reach the same
    /// question at the same place many times, and without this the work
    /// would double with each level of nesting.
    pub(crate) fn choose(
        &mut self,
        choice: Choice,
        probe: impl FnOnce(&mut Self) -> Verdict,
    ) -> Verdict {
        let compares = self.comparing_from_here();
        let context = (self.context.bits(), compares, self.context.closes);
        let key = (choice, self.position, context);
        // While a name at this very token is being read as a plain name,
        // answers here are not the usual ones, so they are not shared.
        let shared = self.no_generic_at != Some(self.position);
        if shared
            && let Some(&kept) = self.decisions.get(&key)
            && let Some(verdict) = self.still_holds(kept)
        {
            return verdict;
        }
        let limited = self.limited;
        let snapshot = self.snapshot();
        let no_generic_at = self.no_generic_at;
        let comparison_end = self.comparison_end;
        let type_test_end = self.type_test_end;
        // Inside the probe every error counts, including one at a token
        // that already has a report.
        self.last_error_at = None;
        self.probing += 1;
        let verdict = probe(self);
        self.probing -= 1;
        self.rollback(&snapshot);
        self.no_generic_at = no_generic_at;
        self.comparison_end = comparison_end;
        self.type_test_end = type_test_end;
        if shared {
            let kept = self.keep(verdict, limited);
            self.decisions.insert(key, kept);
        }
        verdict
    }

    /// `answer`, to be kept for later, where `limited` is what
    /// [`Parser::limited`] was before it was worked out.
    pub(crate) fn keep<T>(&self, answer: T, limited: usize) -> Kept<T> {
        Kept {
            answer,
            limited_at: (self.limited != limited).then_some(self.pending_lists),
        }
    }

    /// The answer of `kept` where it holds in the present pending lists.
    pub(crate) fn still_holds<T>(&mut self, kept: Kept<T>) -> Option<T> {
        if let Some(pending) = kept.limited_at {
            if self.pending_lists < pending {
                return None;
            }
            self.limited += 1;
        }
        Some(kept.answer)
    }

    /// As [`Parser::choose`], for a probe that reads at another depth
    /// than the reading it decides: what it learns on the way, a
    /// verdict, a trial or an unclosed list, depends on how deep it read
    /// (`Limits::nesting`), and is forgotten with the probe, so that the
    /// real reading of the same tokens works it out again at its own
    /// depth. Nothing is kept of the answer either.
    ///
    /// The probe reads with empty caches, and what it fills is dropped:
    /// the caches so far are moved aside, not copied, so each probe costs
    /// what it reads and no more. FN-20's probe is asked between
    /// declarations, where no reading is pending that one could hold.
    pub(crate) fn choose_apart(
        &mut self,
        choice: Choice,
        probe: impl FnOnce(&mut Self) -> Verdict,
    ) -> Verdict {
        // `std::mem::take` moves a value out and leaves its empty default
        // in its place; assigning the saved one back drops the probe's.
        let decisions = std::mem::take(&mut self.decisions);
        let unclosed_from = std::mem::take(&mut self.unclosed_from);
        let argument_lists = std::mem::take(&mut self.argument_lists);
        let closers = std::mem::take(&mut self.closers);
        let comparisons = std::mem::take(&mut self.comparisons);
        let verdict = self.choose(choice, probe);
        self.decisions = decisions;
        self.unclosed_from = unclosed_from;
        self.argument_lists = argument_lists;
        self.closers = closers;
        self.comparisons = comparisons;
        verdict
    }

    // ---- `=` after `>` ----

    /// True at `=`, or where a `>=` was split into `>` and `=` (LEX-17).
    pub(crate) fn at_assign(&self) -> bool {
        self.at(SyntaxKind::Eq) || self.glued_assign == Some(self.position)
    }

    /// As [`Parser::at_assign`], for an `=` that must be on the line of what
    /// it follows (LEX-5). A glued `>=` was taken on that line already, so
    /// what follows it may begin on the next one, as after `> =`.
    pub(crate) fn at_assign_on_line(&self) -> bool {
        self.glued_assign == Some(self.position) || self.at(SyntaxKind::Eq) && !self.nl()
    }

    /// Takes the `=` that [`Parser::at_assign`] saw.
    pub(crate) fn eat_assign(&mut self) {
        if self.glued_assign == Some(self.position) {
            // The token was taken as the closing `>`; nothing is left.
            self.glued_assign = None;
        } else if self.at(SyntaxKind::Eq) {
            self.bump();
        }
    }

    /// Takes the `>` that closes an angle-bracketed list.
    ///
    /// LEX-17: `>` directly followed by `=` is the one token `>=`, even
    /// after generic arguments. Such a `>=` is reported, then read as the
    /// two tokens the author meant so that parsing can go on.
    pub(crate) fn close_angle(&mut self) -> bool {
        // `at`, not `eat`: the `>` belongs to the list, where line breaks
        // do not count, though the list's context has been left by now.
        if self.at(SyntaxKind::Gt) {
            self.bump();
            return true;
        }
        if self.at(SyntaxKind::GtEq) {
            self.error(
                "`>=` is one token and does not close generic arguments",
                "LEX-17",
                Some("write `> =`, with a space"),
            );
            self.bump();
            self.glued_assign = Some(self.position);
            return true;
        }
        self.expected("`>`");
        false
    }

    /// Takes the token `close` that ends a delimiter holding one thing,
    /// such as the `]` of an index. Anything else before it is reported
    /// and stepped over.
    pub(crate) fn close(&mut self, close: SyntaxKind) {
        if !self.eat(close) {
            self.expected(&describe(close));
            self.recover_to(close);
            self.eat(close);
        }
    }

    /// Takes the `}` that closes a block or body, on whatever line it
    /// stands; reports when it is missing.
    pub(crate) fn close_brace(&mut self) {
        if self.at(SyntaxKind::RBrace) {
            self.bump();
        } else {
            self.expected("`}`");
        }
    }

    // ---- Lists ----

    /// Parses `entry {, entry} [,]` and the closing token `close`. The
    /// opening token has been taken.
    ///
    /// `entry` parses one entry and leaves the cursor where it was when it
    /// finds none. Where line breaks count (an enum body), a comma may
    /// start a line but not follow a blank one (LEX-5). `trailing` says
    /// whether a comma may follow the last entry.
    pub(crate) fn list(
        &mut self,
        close: SyntaxKind,
        what: &str,
        trailing: bool,
        mut entry: impl FnMut(&mut Self),
    ) {
        let mut recovered = false;
        loop {
            if self.at(close) {
                break;
            }
            // An entry may start on a new line, where line breaks count.
            self.begin_entry();
            let start = self.position;
            let errors = self.errors;
            entry(self);
            if self.position == start {
                if self.errors == errors {
                    self.expected(what);
                }
                self.recover_to(close);
                recovered = true;
                break;
            }
            if self.at(SyntaxKind::Comma) && !self.nl() {
                self.bump();
                if self.at(close) && !trailing {
                    self.expected(what);
                }
                continue;
            }
            if !self.at(close) {
                self.expected(&format!("`,` or {}", describe(close)));
                self.recover_to(close);
                recovered = true;
            }
            break;
        }
        // The closing token may stand on its own line.
        if self.at(close) {
            self.bump();
        } else if !recovered {
            // After recovery the error is reported already; a missing
            // closer is not a second one.
            self.expected(&describe(close));
        }
    }

    /// Parses `< entry {, entry} [,] >` with the cursor on the `<`.
    ///
    /// `entry` parses one entry. Nothing is skipped on an error: the tokens
    /// after a `<` that turns out not to open a list belong to whatever
    /// follows.
    ///
    /// `arguments` says the list is one of generic arguments, the kind a
    /// probe may read only to find that `<` was a comparison. In
    /// `f(a < b, c < d, e < f)` every `<` starts such a reading, and each
    /// would run to the `)` before failing, which for a long list is a
    /// great deal of reading. So where an unclosed list's entries started
    /// is remembered, and a probe that reaches one of those places stops
    /// there: the list it is reading cannot close either. The caller
    /// remembers them, once it has tried every reading of the list.
    ///
    /// `compares` gives the names in the list whose `<` compares
    /// ([`Context::compares`]), and `closes` the `>` it is read to
    /// ([`Context::closes`]). A probe of the latter stops at the first
    /// error: the list does not close there.
    pub(crate) fn angle_list(
        &mut self,
        what: &str,
        trailing: bool,
        arguments: bool,
        compares: Option<usize>,
        closes: Option<usize>,
        mut entry: impl FnMut(&mut Self),
    ) -> AngleList {
        let mut shape = AngleList {
            count: 0,
            commas: Vec::new(),
            closed: false,
            starts: Vec::new(),
        };
        let context = Context {
            angle: arguments.then_some(self.position),
            compares,
            closes,
            ..Context::ANGLE
        };
        // A list with names that compare is known to reach its `>`.
        let stops = arguments && self.probing > 0 && compares.is_none() && closes.is_none();
        let only_whole = closes.is_some() && self.probing > 0;
        let own = self.name_at(self.name_start(self.position));
        let hopeless = stops
            && !self
                .angle_ahead
                .get(self.position)
                .copied()
                .unwrap_or(false);
        self.bump();
        // GEN-14: restrictions on an enclosing range or constraint
        // stop at the angle delimiter, just as at parentheses.
        self.nested(context, |parser| {
            loop {
                let at_close =
                    |parser: &Self| parser.at(SyntaxKind::Gt) || parser.at(SyntaxKind::GtEq);
                if at_close(parser) {
                    if shape.count == 0 {
                        parser.expected(what);
                    }
                    break;
                }
                let start = parser.position;
                if hopeless {
                    break;
                }
                if stops
                    && (parser.unclosed_from.contains(&(start, None))
                        || parser.unclosed_from.contains(&(start, Some(own))))
                {
                    // No `>` is reached from here. Outside a probe the
                    // list is read on all the same, for its diagnostics.
                    break;
                }
                shape.starts.push(start);
                let limited = parser.limited;
                let pending = parser.pending_lists;
                parser.pending_lists += usize::from(arguments && shape.count > 0);
                let errors = parser.errors;
                entry(parser);
                parser.pending_lists = pending;
                if stops && parser.limited != limited {
                    // What this entry is cannot be told from here, so
                    // neither can where the list ends.
                    break;
                }
                if parser.position == start {
                    if parser.errors == errors {
                        parser.expected(what);
                    }
                    break;
                }
                if only_whole && parser.errors != errors {
                    break;
                }
                shape.count += 1;
                if !parser.at(SyntaxKind::Comma) {
                    break;
                }
                shape.commas.push(parser.position);
                parser.bump();
                if at_close(parser) {
                    if !trailing {
                        parser.expected(what);
                    }
                    break;
                }
            }
        });
        shape.closed = self.close_angle();
        shape
    }

    /// Parses entries that stand one to a line, up to a `}` or the end of
    /// the input: the statements of a block, the fields of a struct.
    ///
    /// `entry` parses one entry and leaves the cursor where it was when it
    /// finds none. `stop` is asked before each entry and ends the run
    /// early. `rule` is cited when two entries share a line.
    pub(crate) fn lines(
        &mut self,
        what: &str,
        rule: &'static str,
        stop: impl Fn(&mut Self) -> bool,
        mut entry: impl FnMut(&mut Self),
    ) {
        loop {
            if self.at(SyntaxKind::RBrace) || self.at(SyntaxKind::Eof) || stop(self) {
                break;
            }
            if self.at(SyntaxKind::Semicolon) {
                self.stray_semicolon();
                continue;
            }
            // The line breaks before this entry have done their work as
            // a separator; the entry's first token is not "across" them.
            self.begin_entry();
            let start = self.position;
            let errors = self.errors;
            entry(self);
            if self.position == start {
                if self.errors == errors {
                    self.expected(what);
                }
                self.skip_line(true);
            } else if self.errors != errors {
                // The entry is broken somewhere; what is left of its line
                // would only produce reports that follow from that.
                self.skip_line(false);
            } else if self.at(SyntaxKind::Semicolon) {
                self.stray_semicolon();
            } else if !(self.at(SyntaxKind::RBrace)
                || self.at(SyntaxKind::Eof)
                || self.at_line_start()
                || stop(self))
            {
                self.expected_rule("a line break", rule);
                // CTRL-9: a `{` here follows a body the brace before it
                // opened, `when { ready } { step() }`. It begins no entry
                // of its own, and what it holds is not read as one.
                if self.at(SyntaxKind::LBrace) {
                    self.skip_line(false);
                }
            }
        }
    }

    /// Reports a `;` and steps over it. LEX-4: a semicolon does not end a
    /// statement; it appears only in native hook markers.
    fn stray_semicolon(&mut self) {
        self.error(
            "`;` does not end a statement",
            "LEX-4",
            Some("a line break separates statements; `;` belongs to native hook markers"),
        );
        self.leaf(SyntaxKind::Error);
    }

    // ---- Recovery ----

    /// Steps over tokens, into one `Error` node, up to the `close` that
    /// matches the list the cursor is in.
    ///
    /// Stops early at the end of the input, at a closing token that
    /// belongs to an enclosing construct, and at a keyword after a line
    /// break that suggests the next statement or declaration has begun.
    pub(crate) fn recover_to(&mut self, close: SyntaxKind) {
        let mut depth = 0usize;
        let mut open = false;
        loop {
            let kind = self.current();
            if kind == SyntaxKind::Eof {
                break;
            }
            if depth == 0 && (kind == close || is_closer(kind)) {
                break;
            }
            if self.input.line_break_before(self.position)
                && (is_list_recovery_keyword(kind)
                    // FN-10, LEX-5: leave a named declaration, but allow fn(...).
                    || kind == SyntaxKind::KwFn && self.nth(1) == SyntaxKind::Ident
                    || close == SyntaxKind::RParen && self.at_interface_word(0, false))
            {
                break;
            }
            if is_opener(kind) {
                depth += 1;
            } else if is_closer(kind) {
                depth -= 1;
            }
            if !open {
                self.start(SyntaxKind::Error);
                open = true;
            }
            self.bump();
        }
        if open {
            self.finish();
        }
    }

    /// The cursor's place before a statement whose header ends at a `{`,
    /// for [`Parser::drop_misread_header`].
    pub(crate) fn header_start(&self) -> HeaderStart {
        HeaderStart {
            position: self.position,
            events: self.events.len(),
            runs: self.runs.len(),
            errors: self.errors,
            before_block: self.errors,
            misread: false,
        }
    }

    /// A header of the statement that began at `start` is read, up to its
    /// `{`. An error in it is of the header itself, and does not say that
    /// the `{` was misread.
    pub(crate) fn header_read(&self, start: &mut HeaderStart) {
        start.before_block = self.errors;
    }

    /// The block after the last [`Parser::header_read`] is read.
    pub(crate) fn block_read(&self, start: &mut HeaderStart) {
        start.misread |= self.errors != start.before_block;
    }

    /// CTRL-9: "the first `{` outside parentheses, brackets, and operator
    /// configuration (EXPR-10) opens the body". In `if f{by: 1}(x) { ... }`
    /// that is the brace of `f{by: 1}`, so the block does not parse and the
    /// header goes on after it. In `when { ready } { step() }` the block
    /// parses, and the body the reader meant follows it. The syntax error
    /// stands. What was read since `start` is not the header and body meant,
    /// and becomes one `Error` node, so that no later stage judges it. A
    /// statement of several lines keeps what was read.
    ///
    /// Nothing is dropped with no error reported (ERR-9): a `{` after a
    /// statement is one, which [`Parser::lines`] reports, and `statement`
    /// says that this is one. After an `if` in an expression it can be the
    /// configuration of a call, `if c { f } else { g }{k: 1}(3)` (EXPR-10).
    pub(crate) fn drop_misread_header(&mut self, start: &HeaderStart, statement: bool) {
        let goes_on = !self.at_line_start()
            && !matches!(
                self.current(),
                SyntaxKind::Eof | SyntaxKind::Comma | SyntaxKind::Semicolon
            )
            && !is_closer(self.current());
        let one_line =
            || (start.position + 1..=self.position).all(|at| !self.input.line_break_before(at));
        let reported = statement || self.errors != start.errors;
        let misread = start.misread || reported && self.at(SyntaxKind::LBrace);
        if self.probing > 0 || !misread || !goes_on || !one_line() {
            return;
        }
        let end = self.position;
        self.events.truncate(start.events);
        self.runs.truncate(start.runs);
        self.position = start.position;
        self.start(SyntaxKind::Error);
        while self.position < end {
            self.bump();
        }
        self.finish();
    }

    /// TST-13: keep an unexpected token after an incomplete item and
    /// the text skipped with it inside the item that owns the error.
    pub(crate) fn recover_item_tail(&mut self, in_test: bool) {
        let at_unexpected_token = self.reports.last().is_some_and(|report| {
            report.at == self.position && !report.diagnostic.primary.span.is_empty()
        });
        if at_unexpected_token && self.events.last() == Some(&Event::Finish) {
            // The item parser just closed its node. Move that closing
            // event after the skipped text to retain the item's extent.
            self.events.pop();
            self.skip_line_in_scope(false, in_test);
            self.finish();
        } else {
            self.skip_line_in_scope(false, in_test);
        }
    }

    /// Steps over the rest of the line, into one `Error` node.
    ///
    /// The line ends at a line break outside any brackets opened on it, at
    /// a `}` that closes the enclosing block, or at the end of the input.
    /// With `at_least_one` the cursor's token is taken even when it is the
    /// first of its line, so that the caller is certain to move on.
    pub(crate) fn skip_line(&mut self, at_least_one: bool) {
        self.skip_line_in_scope(at_least_one, true);
    }

    /// Line recovery for a scope that may have an enclosing brace.
    fn skip_line_in_scope(&mut self, at_least_one: bool, stop_at_enclosing_brace: bool) {
        let mut depth = 0usize;
        let mut braces = Vec::new();
        let mut open = false;
        loop {
            let kind = self.current();
            if kind == SyntaxKind::Eof
                || (stop_at_enclosing_brace && braces.is_empty() && kind == SyntaxKind::RBrace)
            {
                break;
            }
            let forced = at_least_one && !open;
            if depth == 0 && !forced && self.input.line_break_before(self.position) {
                break;
            }
            match kind {
                // A brace can only close a brace. Discard any unclosed
                // parentheses or brackets inside the brace being closed.
                SyntaxKind::LBrace => {
                    braces.push(depth);
                    depth += 1;
                }
                SyntaxKind::RBrace => {
                    if let Some(outer) = braces.pop() {
                        depth = outer;
                    }
                }
                SyntaxKind::LParen | SyntaxKind::LBracket => depth += 1,
                SyntaxKind::RParen | SyntaxKind::RBracket
                    if depth > braces.last().map_or(0, |outer| outer + 1) =>
                {
                    depth -= 1;
                }
                _ => {}
            }
            if !open {
                self.start(SyntaxKind::Error);
                open = true;
            }
            self.bump();
        }
        if open {
            self.finish();
        }
    }
}

/// How a token kind is named in an "expected" message.
pub(crate) fn describe(kind: SyntaxKind) -> String {
    // A keyword or symbol is named by its spelling, found in the lexer's
    // own tables.
    let fixed = TokenKind::KEYWORDS
        .iter()
        .chain(TokenKind::PUNCTUATION)
        .find(|(_, token)| SyntaxKind::from(*token) == kind);
    match (fixed, kind) {
        (Some((text, _)), _) => format!("`{text}`"),
        (None, SyntaxKind::Ident) => "a name".to_string(),
        (None, SyntaxKind::Str) => "a string literal".to_string(),
        (None, SyntaxKind::Eof) => "end of file".to_string(),
        (None, other) => format!("{other:?}"),
    }
}

/// See [`Parser::angle_ahead`].
fn angles_ahead(input: &Input<'_>) -> Vec<bool> {
    let count = (0..)
        .take_while(|&at| input.kind(at) != SyntaxKind::Eof)
        .count();
    let mut ahead = vec![false; count];
    // From the end: what the brackets around those being read hold after
    // them, and what these hold.
    let mut outer = Vec::new();
    let mut found = false;
    for at in (0..count).rev() {
        let kind = input.kind(at);
        if is_closer(kind) {
            outer.push(found);
            found = false;
        } else if is_opener(kind) {
            found = outer.pop().unwrap_or(false);
        }
        ahead[at] = found;
        found |= matches!(kind, SyntaxKind::Gt | SyntaxKind::GtEq);
    }
    ahead
}

/// True for `(`, `[` and `{`.
pub(crate) fn is_opener(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::LParen | SyntaxKind::LBracket | SyntaxKind::LBrace
    )
}

/// True for `)`, `]` and `}`.
pub(crate) fn is_closer(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::RParen | SyntaxKind::RBracket | SyntaxKind::RBrace
    )
}

/// GEN-14: a run registered by an angle-list entry must never be
/// rewritten by an enclosing additive restriction (EXPR-16, GEN-3).
#[test]
fn angle_list_keeps_entry_runs_local() {
    let mut sources = hgl_source::SourceMap::new();
    let file = sources.add("angles.hgl", "<A<1>(2)>").unwrap();
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let tokens = hgl_lexer::lex(&sources, file, &mut diagnostics);
    let input = Input::new(sources.file(file), &tokens);
    let mut parser = Parser::new(&input, file, crate::Limits::DEFAULT.nesting, HashSet::new());
    // Exercise the delimiter boundary independently of the grammar's
    // verdict on a bare greater-than at this nesting level (GEN-14c).
    let shape = parser.angle_list("an argument", true, true, None, None, |entry| {
        let start = entry.position;
        entry.expression();
        entry.undecided(start);
    });
    assert!(shape.closed);
    assert!(parser.runs.is_empty());
}

#[cfg(test)]
mod tests {
    use super::*;
    use hgl_diagnostics::Diagnostics;
    use hgl_source::SourceMap;

    /// A probe apart reads with the caches so far moved aside, not
    /// copied, and leaves them as they were (FN-20's `expect(` probe,
    /// r6): so a run of such probes costs what each one reads.
    #[test]
    fn a_probe_apart_moves_the_caches_aside() {
        let mut sources = SourceMap::new();
        let file = sources.add("test.hgl", "a b").unwrap();
        let mut diagnostics = Diagnostics::new();
        let tokens = hgl_lexer::lex(&sources, file, &mut diagnostics);
        let input = Input::new(sources.file(file), &tokens);
        let mut parser = Parser::new(&input, file, 8, HashSet::new());
        let kept = |answer| Kept {
            answer,
            limited_at: None,
        };
        parser
            .decisions
            .insert((Choice::Constructor, 1, (0, None, None)), kept(Verdict::No));
        parser.unclosed_from.insert((1, None));
        let verdict = parser.choose_apart(Choice::ExpectClause, |parser| {
            assert!(parser.decisions.is_empty());
            assert!(parser.unclosed_from.is_empty());
            assert!(parser.comparisons.is_empty());
            parser.decisions.insert(
                (Choice::Constructor, 2, (0, None, None)),
                kept(Verdict::Yes),
            );
            parser.unclosed_from.insert((2, None));
            Verdict::Yes
        });
        assert_eq!(verdict, Verdict::Yes);
        assert_eq!(
            parser.decisions.keys().copied().collect::<Vec<_>>(),
            [(Choice::Constructor, 1, (0, None, None))]
        );
        assert_eq!(
            parser.unclosed_from.iter().copied().collect::<Vec<_>>(),
            [(1, None)]
        );
    }
}
