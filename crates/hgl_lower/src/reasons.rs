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

/// CTRL-5, CTRL-14: too many arms duplicate the remaining statements.
pub const CONTINUATION_LIMIT: Reason = Reason {
    name: "CONTINUATION_LIMIT",
    text: "a graph exceeding the continuation copy limit for guarded returns",
    rule: Some("CTRL-5"),
    issue: None,
};

/// Refusals for graph composition loops and continuation expansion.
pub const EACH: &[&Reason] = &[&LOOP_SIZE, &PASS_EXPANSION_LIMIT, &CONTINUATION_LIMIT];

/// Refusals for selection in lowering.
pub const SELECTION: &[&Reason] = &[
    &CASE_BINDING,
    &VALUE_RETURN,
    &UNROLLED_RETURN,
    &MISSING_VALUE,
    &ORDINARY_VAR,
    &OPEN_RETURN,
];

/// FN-3: this call.
pub const WIRE_CALL: Reason = Reason {
    name: "WIRE_CALL",
    text: "this call",
    rule: Some("FN-3"),
    issue: None,
};

/// FN-17: an anonymous function with no enclosing capture.
pub const WIRE_CAPTURE: Reason = Reason {
    name: "WIRE_CAPTURE",
    text: "an anonymous function with no enclosing capture",
    rule: Some("FN-17"),
    issue: None,
};

/// GEN-2: a call of an instance that is not written.
pub const WIRE_INSTANCE: Reason = Reason {
    name: "WIRE_INSTANCE",
    text: "a call of an instance that is not written",
    rule: Some("GEN-2"),
    issue: None,
};

/// GEN-10: an argument given to a pack.
pub const WIRE_PACK: Reason = Reason {
    name: "WIRE_PACK",
    text: "an argument given to a pack",
    rule: Some("GEN-10"),
    issue: None,
};

/// UNIT-8: a call that leaves out `{}`.
pub const WIRE_ARGUMENT: Reason = Reason {
    name: "WIRE_ARGUMENT",
    text: "a call that leaves out `{}`",
    rule: Some("UNIT-8"),
    issue: None,
};

/// UNIT-8: a call that leaves out a temporal input.
pub const WIRE_TEMPORAL: Reason = Reason {
    name: "WIRE_TEMPORAL",
    text: "a call that leaves out a temporal input",
    rule: Some("UNIT-8"),
    issue: None,
};

/// TYPE-10: a fixed-size list's connection given to an unsized temporal input.
pub const WIRE_FIXED_LIST: Reason = Reason {
    name: "WIRE_FIXED_LIST",
    text: "a connection of a fixed-size list given to an unsized `list<T>` input",
    rule: Some("TYPE-10"),
    issue: Some(1045),
};

/// FN-7: a `return` with a value here.
pub const WIRE_RETURN: Reason = Reason {
    name: "WIRE_RETURN",
    text: "a `return` with a value here",
    rule: Some("FN-7"),
    issue: None,
};

/// FN-9: an `inject` in a graph.
pub const WIRE_INJECT: Reason = Reason {
    name: "WIRE_INJECT",
    text: "an `inject` in a graph",
    rule: Some("FN-9"),
    issue: None,
};

/// FN-6: this lifted call.
pub const LIFT_CALL: Reason = Reason {
    name: "LIFT_CALL",
    text: "this lifted call",
    rule: Some("FN-6"),
    issue: None,
};

/// FN-8: a lifted call that leaves out a pack.
pub const LIFT_PACK: Reason = Reason {
    name: "LIFT_PACK",
    text: "a lifted call that leaves out a pack",
    rule: Some("FN-8"),
    issue: None,
};

/// GEN-2: a lifted call of an instance that is not written.
pub const LIFT_INSTANCE: Reason = Reason {
    name: "LIFT_INSTANCE",
    text: "a lifted call of an instance that is not written",
    rule: Some("GEN-2"),
    issue: None,
};

/// ERR-7: a call with no wiring for a capture.
pub const CAPTURE_CALL: Reason = Reason {
    name: "CAPTURE_CALL",
    text: "a `capture` of a call of this",
    rule: Some("ERR-7"),
    issue: None,
};

/// ERR-7: a `capture` of this.
pub const CAPTURE_FORM: Reason = Reason {
    name: "CAPTURE_FORM",
    text: "a `capture` of this",
    rule: Some("ERR-7"),
    issue: None,
};

/// ERR-7: a `capture` of an instance that is not written.
pub const CAPTURE_INSTANCE: Reason = Reason {
    name: "CAPTURE_INSTANCE",
    text: "a `capture` of an instance that is not written",
    rule: Some("ERR-7"),
    issue: None,
};

/// ERR-7: a read of a capture.
pub const CAPTURE_READ: Reason = Reason {
    name: "CAPTURE_READ",
    text: "a read of a capture",
    rule: Some("ERR-7"),
    issue: None,
};

/// EXPR-15: an assignment to this part of a connection.
pub const WIRE_PLACE: Reason = Reason {
    name: "WIRE_PLACE",
    text: "an assignment to this part of a connection",
    rule: Some("EXPR-15"),
    issue: None,
};

/// EXPR-7: a child of a connection.
pub const WIRE_CHILD: Reason = Reason {
    name: "WIRE_CHILD",
    text: "a child of a connection",
    rule: Some("EXPR-7"),
    issue: None,
};

/// EXPR-9: a value made of connections.
pub const WIRE_SEQUENCE: Reason = Reason {
    name: "WIRE_SEQUENCE",
    text: "a value made of connections",
    rule: Some("EXPR-9"),
    issue: None,
};

/// TYPE-5: a field left out, whose default the struct's type arguments give
/// no form.
pub const WIRE_FIELD_DEFAULT: Reason = Reason {
    name: "WIRE_FIELD_DEFAULT",
    text: "a default of a generic struct's field",
    rule: Some("TYPE-5"),
    issue: Some(2871),
};

/// MAP-9: a keyed map with a const key parameter.
pub const MAP_CONST_KEY: Reason = Reason {
    name: "MAP_CONST_KEY",
    text: "a keyed map with a const key parameter",
    rule: Some("MAP-9"),
    issue: None,
};

/// MAP-1: a keyed map passing a function argument to its child.
pub const MAP_FUNCTION: Reason = Reason {
    name: "MAP_FUNCTION",
    text: "a keyed map passing a function argument to its child",
    rule: Some("MAP-1"),
    issue: None,
};

/// MAP-5: a keyed map with a nullable keys connection.
pub const MAP_KEYS: Reason = Reason {
    name: "MAP_KEYS",
    text: "a keyed map with a nullable keys connection",
    rule: Some("MAP-5"),
    issue: None,
};

/// FN-14: a keyed map whose callback capture is unbound.
pub const MAP_CAPTURE: Reason = Reason {
    name: "MAP_CAPTURE",
    text: "a keyed map whose callback capture is unbound",
    rule: Some("FN-14"),
    issue: None,
};

/// FN-14: an ordered reduction with no enclosing capture.
pub const REDUCTION_CAPTURE: Reason = Reason {
    name: "REDUCTION_CAPTURE",
    text: "an ordered reduction with no enclosing capture",
    rule: Some("FN-14"),
    issue: None,
};

/// NATIVE-7: this call of connections.
pub const WIRE_NATIVE: Reason = Reason {
    name: "WIRE_NATIVE",
    text: "this call of connections",
    rule: Some("NATIVE-7"),
    issue: None,
};

/// FN-3: this connection.
pub const WIRE_CONNECTION: Reason = Reason {
    name: "WIRE_CONNECTION",
    text: "this connection",
    rule: Some("FN-3"),
    issue: None,
};

/// EXPR-5: a connection of `i64` taken as `f64`.
pub const WIRE_WIDEN: Reason = Reason {
    name: "WIRE_WIDEN",
    text: "a connection of `i64` taken as `f64`",
    rule: Some("EXPR-5"),
    issue: None,
};

/// CTRL-5: a wiring-time `if` whose value is a connection returns.
pub const CHOICE_RETURN: Reason = Reason {
    name: "CHOICE_RETURN",
    text: "a `return` in an `if` whose value is used here",
    rule: Some("CTRL-5"),
    issue: None,
};

/// CTRL-5, CTRL-10: a block used without its enclosing continuation.
pub const BLOCK_RETURN: Reason = Reason {
    name: "BLOCK_RETURN",
    text: "a `return` in a connection block used inside another expression",
    rule: Some("CTRL-5"),
    issue: None,
};

/// CTRL-5, EXPR-17: the enclosing graph owns the return, not the pass.
pub const COMPREHENSION_RETURN: Reason = Reason {
    name: "COMPREHENSION_RETURN",
    text: "a `return` from the enclosing graph in a list comprehension",
    rule: Some("CTRL-5"),
    issue: None,
};

/// EXPR-6, CTRL-14: selecting the operand would also select a write.
pub const GUARDED_ASSIGNMENT: Reason = Reason {
    name: "GUARDED_ASSIGNMENT",
    text: "an assignment in a Boolean operand that reads a guarded nullable payload",
    rule: Some("EXPR-6"),
    issue: None,
};

/// CTRL-10: a block that gives a connection.
pub const WIRE_BLOCK: Reason = Reason {
    name: "WIRE_BLOCK",
    text: "a block that gives a connection",
    rule: Some("CTRL-10"),
    issue: None,
};

/// FN-3: a statement of a graph that is a connection nothing takes.
pub const CONNECTION_HERE: Reason = Reason {
    name: "CONNECTION_HERE",
    text: "a connection here",
    rule: Some("FN-3"),
    issue: None,
};

/// EXPR-3, GEN-21c: an assignment to a place in a connection of a `T?`.
pub const PLACE_ASSIGNMENT: Reason = Reason {
    name: "PLACE_ASSIGNMENT",
    text: "an assignment to this place",
    rule: Some("EXPR-3"),
    issue: None,
};

/// A statement of no form a graph has: one the analyser could not read, say.
pub const WIRE_STATEMENT: Reason = Reason {
    name: "WIRE_STATEMENT",
    text: "this statement",
    rule: None,
    issue: None,
};

/// EXPR-17: a composed list comprehension without a supported fixed size.
pub const COMPOSED_LIST_SIZE: Reason = Reason {
    name: "COMPOSED_LIST_SIZE",
    text: "a composed list comprehension without a supported fixed size",
    rule: Some("EXPR-17"),
    issue: None,
};

/// EXPR-17: a comprehension over a connection without a fixed size.
pub const COMPOSED_SOURCE_SIZE: Reason = Reason {
    name: "COMPOSED_SOURCE_SIZE",
    text: "a comprehension over a connection without a fixed size",
    rule: Some("EXPR-17"),
    issue: None,
};

/// CEVAL-1: an eval whose target lowering cannot read as a call of a function.
pub const EVAL_TARGET: Reason = Reason {
    name: "EVAL_TARGET",
    text: "an eval of this",
    rule: Some("CEVAL-1"),
    issue: None,
};

/// CEVAL-1: a trace given to a parameter the run has no input for.
pub const EVAL_TRACE: Reason = Reason {
    name: "EVAL_TRACE",
    text: "a trace given to this",
    rule: Some("CEVAL-1"),
    issue: None,
};

/// CEVAL-1: a program whose core has no `replay` or `record`.
pub const EVAL_CORE: Reason = Reason {
    name: "EVAL_CORE",
    text: "an eval with no core `{}`",
    rule: Some("CEVAL-1"),
    issue: None,
};

/// CEVAL-1, CEVAL-2: no instance of core's `replay` for the input's type.
pub const REPLAY_INSTANCE: Reason = Reason {
    name: "REPLAY_INSTANCE",
    text: "core's `replay` of `{}`",
    rule: Some("CEVAL-2"),
    issue: None,
};

/// CRUN-8: no instance of core's `record` for the result's type.
pub const RECORD_INSTANCE: Reason = Reason {
    name: "RECORD_INSTANCE",
    text: "core's `record` of `{}`",
    rule: Some("CRUN-8"),
    issue: None,
};

/// RUN-1: an application's run statement whose call is of no function,
/// which the analyser rejects.
pub const APPLICATION_RUN: Reason = Reason {
    name: "APPLICATION_RUN",
    text: "this application's run statement",
    rule: Some("RUN-1"),
    issue: None,
};

/// RUN-6: an entry of a run's configuration that names no field of `RunConfig`.
pub const RUN_FIELD: Reason = Reason {
    name: "RUN_FIELD",
    text: "this field of a run's configuration",
    rule: Some("RUN-6"),
    issue: None,
};

/// Refusals for the plan of a run in lowering (`runs`).
pub const RUNS: &[&Reason] = &[
    &EVAL_TARGET,
    &EVAL_TRACE,
    &EVAL_CORE,
    &REPLAY_INSTANCE,
    &RECORD_INSTANCE,
    &APPLICATION_RUN,
    &RUN_FIELD,
];

/// Refusals for wiring a graph in lowering.
pub const WIRE: &[&Reason] = &[
    &LIFT_CALL,
    &LIFT_PACK,
    &LIFT_INSTANCE,
    &CAPTURE_FORM,
    &CAPTURE_CALL,
    &CAPTURE_INSTANCE,
    &CAPTURE_READ,
    &WIRE_PLACE,
    &WIRE_CHILD,
    &WIRE_SEQUENCE,
    &WIRE_FIELD_DEFAULT,
    &MAP_CONST_KEY,
    &MAP_FUNCTION,
    &MAP_KEYS,
    &MAP_CAPTURE,
    &REDUCTION_CAPTURE,
    &WIRE_CONNECTION,
    &WIRE_WIDEN,
    &CHOICE_RETURN,
    &BLOCK_RETURN,
    &COMPREHENSION_RETURN,
    &GUARDED_ASSIGNMENT,
    &WIRE_BLOCK,
    &COMPOSED_LIST_SIZE,
    &COMPOSED_SOURCE_SIZE,
    &WIRE_NATIVE,
    &WIRE_CALL,
    &WIRE_CAPTURE,
    &WIRE_INSTANCE,
    &WIRE_PACK,
    &WIRE_ARGUMENT,
    &WIRE_TEMPORAL,
    &WIRE_FIXED_LIST,
    &WIRE_RETURN,
    &WIRE_INJECT,
    &CONNECTION_HERE,
    &PLACE_ASSIGNMENT,
    &WIRE_STATEMENT,
];
