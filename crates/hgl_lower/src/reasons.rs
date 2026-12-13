//! Named refusals for graph lowering and target emission. A target
//! reports the reason and location as a local unsupported diagnostic.

/// A form the compiler cannot write, with its rule and task where known.
#[derive(Debug, PartialEq, Eq)]
pub struct Reason {
    /// Stable name used by the reason catalogue.
    pub name: &'static str,
    /// The form named in the diagnostic, as a noun phrase.
    pub text: &'static str,
    /// The governing language rule.
    pub rule: Option<&'static str>,
    /// The open compiler issue tracking the form.
    pub issue: Option<u32>,
}

/// UNIT-12: A binding of a case of a `switch` over a connection, read after it.
pub const CASE_BINDING: Reason = Reason {
    name: "CASE_BINDING",
    text: "a binding of a case of a `switch` over a connection, read after it",
    rule: Some("UNIT-12"),
    issue: Some(1042),
};

/// CTRL-5: A `return` in an `if` over a connection whose value is used here.
pub const VALUE_RETURN: Reason = Reason {
    name: "VALUE_RETURN",
    text: "a `return` in an `if` over a connection whose value is used here",
    rule: Some("CTRL-5"),
    issue: Some(1042),
};

/// CTRL-5, CTRL-15: a temporal return in a loop with no enumerable continuation.
pub const UNROLLED_RETURN: Reason = Reason {
    name: "UNROLLED_RETURN",
    text: "a `return` under a branch selected at runtime in a loop over ordinary values or a range with unresolved bounds",
    rule: Some("CTRL-14"),
    issue: Some(1042),
};

/// CTRL-5: A `return` in an `if` or a `switch` of a graph with no result.
pub const NO_RESULT: Reason = Reason {
    name: "NO_RESULT",
    text: "a `return` in an `if` or a `switch` of a graph with no result",
    rule: Some("CTRL-5"),
    issue: Some(1042),
};

/// CTRL-13: A `return` in an `if` over a connection that gives a `let` or a `var` its value, with a branch that has no value.
pub const MISSING_VALUE: Reason = Reason {
    name: "MISSING_VALUE",
    text: "a `return` in an `if` over a connection that gives a `let` or a `var` its value, with a branch that has no value",
    rule: Some("CTRL-13"),
    issue: Some(1042),
};

/// CTRL-14: An assignment in a branch selected at runtime to this.
pub const ORDINARY_VAR: Reason = Reason {
    name: "ORDINARY_VAR",
    text: "an assignment in a branch selected at runtime to this",
    rule: Some("CTRL-14"),
    issue: Some(1042),
};

/// CTRL-5: A branch that can reach its end with no `return`.
pub const OPEN_RETURN: Reason = Reason {
    name: "OPEN_RETURN",
    text: "a branch that can reach its end with no `return`",
    rule: Some("CTRL-5"),
    issue: Some(1042),
};

/// CTRL-15: composition requires a resolved fixed-list size.
pub const LOOP_SIZE: Reason = Reason {
    name: "LOOP_SIZE",
    text: "a `for` over a connection of a list of this size",
    rule: Some("CTRL-15"),
    issue: Some(1041),
};

/// CTRL-5: expanding the remaining passes would exceed the target's budget.
pub const PASS_EXPANSION_LIMIT: Reason = Reason {
    name: "PASS_EXPANSION_LIMIT",
    text: "a graph exceeding the pass expansion limit for temporal loop returns",
    rule: Some("CTRL-5"),
    issue: Some(1042),
};

/// Refusals for graph composition loops in lowering.
pub const EACH: &[&Reason] = &[&LOOP_SIZE, &PASS_EXPANSION_LIMIT];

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

/// FN-3: this call.
pub const WIRE_CALL: Reason = Reason {
    name: "WIRE_CALL",
    text: "this call",
    rule: Some("FN-3"),
    issue: Some(1656),
};

/// FN-17: an anonymous function with no enclosing capture.
pub const WIRE_CAPTURE: Reason = Reason {
    name: "WIRE_CAPTURE",
    text: "an anonymous function with no enclosing capture",
    rule: Some("FN-17"),
    issue: Some(1656),
};

/// GEN-2: a call of an instance that is not written.
pub const WIRE_INSTANCE: Reason = Reason {
    name: "WIRE_INSTANCE",
    text: "a call of an instance that is not written",
    rule: Some("GEN-2"),
    issue: Some(1656),
};

/// GEN-10: an argument given to a pack.
pub const WIRE_PACK: Reason = Reason {
    name: "WIRE_PACK",
    text: "an argument given to a pack",
    rule: Some("GEN-10"),
    issue: Some(1656),
};

/// UNIT-8: a call that leaves out `{}`.
pub const WIRE_ARGUMENT: Reason = Reason {
    name: "WIRE_ARGUMENT",
    text: "a call that leaves out `{}`",
    rule: Some("UNIT-8"),
    issue: Some(1656),
};

/// UNIT-8: a call that leaves out a temporal input.
pub const WIRE_TEMPORAL: Reason = Reason {
    name: "WIRE_TEMPORAL",
    text: "a call that leaves out a temporal input",
    rule: Some("UNIT-8"),
    issue: Some(1656),
};

/// FN-7: a `return` with a value here.
pub const WIRE_RETURN: Reason = Reason {
    name: "WIRE_RETURN",
    text: "a `return` with a value here",
    rule: Some("FN-7"),
    issue: Some(1656),
};

/// FN-9: an `inject` in a graph.
pub const WIRE_INJECT: Reason = Reason {
    name: "WIRE_INJECT",
    text: "an `inject` in a graph",
    rule: Some("FN-9"),
    issue: Some(1656),
};

/// Refusals for wiring a graph in lowering.
pub const WIRE: &[&Reason] = &[
    &WIRE_CALL,
    &WIRE_CAPTURE,
    &WIRE_INSTANCE,
    &WIRE_PACK,
    &WIRE_ARGUMENT,
    &WIRE_TEMPORAL,
    &WIRE_RETURN,
    &WIRE_INJECT,
];
