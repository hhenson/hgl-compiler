//! Counts of the work lowering does on input that grows, for the tests that
//! bound it (#3449).
//!
//! A pass calls [`note`] where it does one unit of work. Only a test build
//! keeps the count; in any other [`note`] is empty and leaves no code behind.

/// A unit of work that a test bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Work {
    /// `pieces::blocked` asks whether a name is on its path.
    PieceProbe,
    /// A trace of an eval is matched with the input it is replayed to.
    ReplayPosition,
    /// An argument is read for the capture it holds.
    CaptureSlot,
    /// A held default is read for the parameter it is of.
    DefaultSlot,
    /// An interface served, or an assignment, is read for a step's end.
    Endpoint,
    /// A vertex is made for a check of a run's connections.
    CycleVertex,
    /// A binding goes into an arm of a choice between ordinary branches.
    ArmBinding,
    /// A source of one flow is added to another.
    AddedSource,
    /// Two calls of services at one place are compared.
    CallCompared,
    /// A report is looked for among those already made.
    ReportLookup,
    /// A bound instance is checked for potentially equal arguments.
    InstanceComparison,
    /// An instance display name is formatted from its parts.
    InstanceName,
    /// A client is looked for among the instances already reached.
    ReachedLookup,
    /// The run of a plan that is timed is looked for.
    RunLookup,
    /// An output is asked whether an input of its adaptor reaches it.
    OutputProbe,
    /// A graph is tried as the next to compose.
    OrderCandidate,
    /// A channel call is compared for the alternatives of another.
    Alternative,
    /// A local of an adaptor's body moves behind what the body is given.
    MovedLocal,
    /// A call is read for the channel instance it is given.
    NamedCall,
    /// A statement is read for what an adaptor assigns.
    AssignmentRead,
    /// The pass is asked for the instance of a call.
    Resolved,
    /// A statement is met in the search for a call of a service.
    SearchedStatement,
    /// A call is met in that search.
    SearchedCall,
    /// Every declaration is read for the candidates of an operator.
    OperatorScan,
    /// A module is looked at to find core's.
    CoreLookup,
    /// A slot of a map from the locals of a loop's body to those of a pass
    /// is filled.
    RemappedLocal,
    /// A declaration is met in a search for reads of the locals of a case.
    MentionedDeclaration,
    /// An input's local is copied for what a child starts with.
    BoundInput,
    /// A field is looked for among those a constructor writes.
    FieldLookup,
    /// A local is copied from what is bound where a run starts.
    CopiedBound,
    /// The later uses of a local that a case binds are asked for.
    CaseRead,
    /// Two input variants of one node are compared.
    VariantCompared,
    /// An expression in an argument is copied, to stand beside what the
    /// function called captures.
    CopiedArgument,
    /// A constant is read to classify an index.
    IndexConstant,
}

/// Notes one unit of `work`.
#[inline]
pub(crate) fn note(work: Work) {
    note_all(work, 1);
}

/// Notes `count` units of `work`.
#[cfg(not(test))]
#[inline]
pub(crate) fn note_all(_: Work, _: usize) {}

/// Notes a unit of `work` for each expression of `value`, itself among them.
#[cfg(not(test))]
#[inline]
pub(crate) fn note_nodes(_: Work, _: &hgl_analyser::hir::Expr) {}

/// Notes a unit of `work` for each expression of `value`, itself among them.
#[cfg(test)]
pub(crate) fn note_nodes(work: Work, value: &hgl_analyser::hir::Expr) {
    value.walk(&mut |_| note(work));
}

/// Notes that `statement` is lowered in a run.
#[cfg(not(test))]
#[inline]
pub(crate) fn note_statement(_: &hgl_analyser::hir::Stmt) {}

/// Notes that `statement` is lowered in a run, by where it is in memory, while
/// [`lowered_statements`] asks for it.
#[cfg(test)]
pub(crate) fn note_statement(statement: &hgl_analyser::hir::Stmt) {
    STATEMENTS.with_borrow_mut(|statements| {
        if let Some(statements) = statements {
            statements.push(std::ptr::from_ref(statement));
        }
    });
}

/// The statements that `run` lowers in its runs, by where each is in memory: a
/// copy is at another place than what it is of.
#[cfg(test)]
pub(crate) fn lowered_statements(run: impl FnOnce()) -> Vec<*const hgl_analyser::hir::Stmt> {
    STATEMENTS.set(Some(Vec::new()));
    run();
    STATEMENTS.take().unwrap_or_default()
}

#[cfg(test)]
std::thread_local! {
    /// `None` where nothing asks for them, so that no other test keeps any.
    static STATEMENTS: std::cell::RefCell<Option<Vec<*const hgl_analyser::hir::Stmt>>> =
        const { std::cell::RefCell::new(None) };
    static COUNTS: std::cell::RefCell<std::collections::BTreeMap<Work, usize>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

/// Notes `count` units of `work`.
#[cfg(test)]
pub(crate) fn note_all(work: Work, count: usize) {
    COUNTS.with_borrow_mut(|counts| *counts.entry(work).or_default() += count);
}

/// What `run` gives, with the units of `work` it did.
#[cfg(test)]
pub(crate) fn counted<T>(work: Work, run: impl FnOnce() -> T) -> (T, usize) {
    let read = || COUNTS.with_borrow(|counts| counts.get(&work).copied().unwrap_or(0));
    let before = read();
    let result = run();
    (result, read() - before)
}
