//! Named reasons for graph forms lowering cannot express yet. A target
//! reports the same reason and location as a local unsupported diagnostic.

/// A form still tracked by its implementing issue.
#[derive(Debug, PartialEq, Eq)]
pub struct Reason {
    /// Stable name used by the reason catalogue.
    pub name: &'static str,
    /// The form named in the diagnostic, as a noun phrase.
    pub text: &'static str,
    /// The governing language rule.
    pub rule: &'static str,
    /// The open compiler issue tracking the form.
    pub issue: u32,
}

/// UNIT-12: A binding of a case of a `switch` over a connection, read after it.
pub const CASE_BINDING: Reason = Reason {
    name: "CASE_BINDING",
    text: "a binding of a case of a `switch` over a connection, read after it",
    rule: "UNIT-12",
    issue: 1042,
};

/// CTRL-5: A `return` in an `if` over a connection whose value is used here.
pub const VALUE_RETURN: Reason = Reason {
    name: "VALUE_RETURN",
    text: "a `return` in an `if` over a connection whose value is used here",
    rule: "CTRL-5",
    issue: 1042,
};

/// CTRL-14: A `return` under a branch selected at runtime in a loop unrolled while the graph is built.
pub const UNROLLED_RETURN: Reason = Reason {
    name: "UNROLLED_RETURN",
    text: "a `return` under a branch selected at runtime in a loop unrolled while the graph is built",
    rule: "CTRL-14",
    issue: 1042,
};

/// CTRL-5: A `return` in an `if` or a `switch` of a graph with no result.
pub const NO_RESULT: Reason = Reason {
    name: "NO_RESULT",
    text: "a `return` in an `if` or a `switch` of a graph with no result",
    rule: "CTRL-5",
    issue: 1042,
};

/// CTRL-13: A `return` in an `if` over a connection that gives a `let` or a `var` its value, with a branch that has no value.
pub const MISSING_VALUE: Reason = Reason {
    name: "MISSING_VALUE",
    text: "a `return` in an `if` over a connection that gives a `let` or a `var` its value, with a branch that has no value",
    rule: "CTRL-13",
    issue: 1042,
};

/// CTRL-14: An assignment in a branch selected at runtime to this.
pub const ORDINARY_VAR: Reason = Reason {
    name: "ORDINARY_VAR",
    text: "an assignment in a branch selected at runtime to this",
    rule: "CTRL-14",
    issue: 1042,
};

/// CTRL-5: A branch that can reach its end with no `return`.
pub const OPEN_RETURN: Reason = Reason {
    name: "OPEN_RETURN",
    text: "a branch that can reach its end with no `return`",
    rule: "CTRL-5",
    issue: 1042,
};

/// Refusals for selection in lowering.
pub const SELECTION: &[&Reason] = &[
    &CASE_BINDING,
    &VALUE_RETURN,
    &UNROLLED_RETURN,
    &NO_RESULT,
    &MISSING_VALUE,
    &ORDINARY_VAR,
    &OPEN_RETURN,
];
