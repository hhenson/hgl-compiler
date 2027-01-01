//! Named refusals of the hgl-rust transpiler: the forms it does not write yet.
//!
//! A site refuses with one of them through `Writer::decline_for`, and the report carries the
//! name with the text ([`hgl_lower::reasons::Reason::report`]). `graphs.rs`, `graphs::test_body`,
//! `nodes::parts` and `nodes::capabilities` refuse so. The others still give free text.

// A text has one `{}` at most, which the site's detail fills (`Reason::form`).
hgl_lower::refusal_catalogue! {
    pub(crate) ALL:
    ARGUMENT_PARAMETER = "an argument of no parameter", Some("FN-6"), None;
    ARGUMENT_TYPE = "the argument type {}", Some("FN-6"), None;
    ATOMIC_PART = "this part of an `atomic`", Some("TYPE-9"), None;
    ATOMIC_QUESTION = "a question of a part of an `atomic`", Some("TYPE-9"), None;
    ATOMIC_TYPE = "a part of an `atomic<{}>`", Some("TYPE-9"), None;
    CALL_READ = "a call that reads what its connections hold", Some("FN-3"), None;
    CAPABILITY = "the capability `{}`", Some("CAP-1"), None;
    CAPABILITY_ALIAS = "a capability under another name", Some("CAP-1"), None;
    CAPTURE_PLACE = "a `capture` in this place", Some("ERR-7"), None;
    CAPTURE_READ = "a `capture` read in a function written in place", Some("ERR-7"), None;
    CELL_CAPABILITY = "a capability in the first value of a cell", Some("TIME-5"), None;
    CELL_IS_ACTIVE = "`is_active` in the first value of a cell", Some("TIME-5"), None;
    CELL_SCHEDULED = "`scheduled()` in the first value of a cell", Some("TIME-5"), None;
    CELL_SWITCH = "a switched input in the first value of a cell", Some("TIME-5"), None;
    COMPARED_RECORDINGS = "a comparison of two recordings that are not of one scalar", Some("TST-16"), None;
    COMPARED_TRACES = "a comparison of two traces that are written out", Some("TST-4"), None;
    COMPARED_UNKEPT = "a comparison of a trace that no single `eval` gave", Some("TST-16"), None;
    COMPREHENSION_COLLECTION = "a list comprehension over a collection in a graph", Some("EXPR-17"), None;
    CORE_CALLS_BACK = "a core specialization that calls back into the program", Some("GEN-16"), None;
    EVAL_ARGUMENT = "an unrecognized `eval` argument form", Some("CEVAL-1"), None;
    EVAL_PLAN = "an `eval` without a run plan", Some("CEVAL-1"), None;
    EXPECT_LINE = "an `expect` line", Some("FN-20"), None;
    FOR_COLLECTION = "a `for` loop over an ordinary collection in a graph", Some("CTRL-15"), None;
    FOR_CONNECTION = "a `for` loop over a list connection in a graph", Some("CTRL-15"), None;
    IMPLICIT_ARGUMENT = "the implicit argument {}", Some("FN-6"), None;
    INPUT_FALLBACK = "the input {} with a fallback value", Some("FN-11"), None;
    INPUT_HOLDS_BACK = "the input {} that can hold back the call", Some("FN-11"), None;
    INPUT_PART = "this part of an input", Some("TYPE-5"), None;
    INPUT_READ = "a read of the whole of the input `{}`", Some("TIME-1"), None;
    INPUT_TYPE = "the input {}", Some("FN-11"), None;
    KEYS_CALL = "this call of `keys`", Some("SET-1"), None;
    KEYS_READ = "a call of `keys` that reads what its connection holds", Some("SET-1"), None;
    LET_CHOSEN = "a `let` of a trace that is chosen", Some("TST-16"), None;
    LET_IN_SWITCH = "a `let` of a trace in a `switch`", Some("UNIT-12"), None;
    LET_REAL_TIME = "a `let` of a `run` in real time", Some("RUN-3"), None;
    LET_WRITTEN = "a `let` of a trace that is written out", Some("TST-16"), None;
    LIFTED_ANONYMOUS = "an anonymous function over connections", Some("FN-6"), None;
    LIFTED_CALL = "the lifted call of {}", Some("FN-6"), None;
    LIFTED_READ = "the lifted call of `{}`, which reads what its connections hold", Some("FN-6"), None;
    LOCAL_RESULT = "the local `{}` as a result with parts", Some("TIME-7"), None;
    MADE_PART = "this part of a value", Some("EXPR-8"), None;
    MADE_TYPE = "a value of the type `{}`", Some("EXPR-8"), None;
    MESH_ASK = "a mesh ask", Some("MESH-1"), None;
    NULL_ARGUMENT = "an omitted nullable argument supplied as `null`", Some("UNIT-8"), None;
    NULL_VALUE = "a `null` value", Some("TYPE-14"), None;
    ORDINARY_VALUE = "an ordinary value that is no literal and no local", None, None;
    OUTPUT_INVALIDATE = "an invalidate of this output", Some("END-11"), None;
    OUTPUT_PART = "a part of this output", Some("TIME-7"), None;
    PART_INDEX_QUESTION = "a question of a part at a computed index", Some("TIME-9"), None;
    PART_LOCAL_QUESTION = "a question of a part of a local", Some("TIME-9"), None;
    PART_PASSED_ON = "a part of an input that is passed on", Some("TIME-7"), None;
    PART_QUESTION = "the `{}` endpoint question of a part", Some("TIME-9"), None;
    PART_READ = "a read of a part that has parts itself", Some("TIME-1"), None;
    PART_TYPE = "a part of the {}", Some("TYPE-5"), None;
    PART_WINDOW_READ = "a read of a part with a window and a fixed list in it", Some("TYPE-11"), None;
    PROPERTY = "the property `{}`", Some("CAP-8"), None;
    PROPERTY_UNNAMED = "a property that is not named", Some("CAP-8"), None;
    QUESTION_OUTSIDE_NODE = "an endpoint question outside a node", Some("TIME-9"), None;
    RAISING_DEFAULT = "a default that can raise a failure, where a function that gives a `result` is called or calls", Some("ERR-5"), None;
    RANGE_BINDING = "a range `for` loop without a single binding", Some("CTRL-15"), None;
    RECORD_TYPE = "the record of a result of type `{}`", Some("CEVAL-1"), None;
    RESULT_INPUT_PART = "a part of an input as the result", Some("TIME-7"), None;
    RESULT_READ = "a read of the whole of the result", Some("TIME-1"), None;
    RESULT_TYPE = "a value of the type `{}` as the result", Some("TIME-9a"), None;
    RUN_BOUND = "a bound of a run that is no value of the test", Some("RUN-6"), None;
    RUN_INPUT = "a run input without a supplied argument", None, None;
    RUN_SERVICE = "a run that reaches a service", Some("SVC-11"), None;
    SCHEDULED_TIMER = "`scheduled()` without a timer", Some("TIME-9"), None;
    SECOND_CONSTANT = "the additional constant argument {}", Some("FN-6"), None;
    STOP_OUTPUT = "a `stop` hook beside an injected `{}`", Some("TIME-5"), None;
    STORED_TYPE = "a stored value of the type `{}`", Some("CAP-6"), None;
    STORED_UNTYPED = "a stored value of no known type", Some("CAP-6"), None;
    STORE_GET = "a `get` of no store", Some("CAP-6"), None;
    STORE_KEY = "a store key that the node's settings give", Some("CAP-6"), None;
    SWITCH_INPUT = "`{}` of no input", Some("END-5"), None;
    TEST_BIND = "a `bind` statement in a test", Some("SVC-11"), None;
    TEST_STATEMENT = "{}", Some("TST-3"), None;
    TEST_UNLOWERED = "a test statement without a lowered form", Some("TST-3"), None;
    TIMER_WINDOW = "`{}` beside a window of a duration", Some("TIME-7"), None;
    TRACE_CELL = "a cell of a trace that is no literal", Some("TST-5"), None;
    TRACE_CHANGE = "a change in a trace that is not written out", Some("TST-5"), None;
    TRACE_DELTA = "a delta in a trace", Some("TST-5"), None;
    TRACE_KEPT = "a kept trace as an input of the type `{}`", Some("TST-16"), None;
    TRACE_REAL_TIME = "a trace that is worked out beside a `run` in real time", Some("RUN-3"), None;
    TRACE_TIME = "a nonliteral time of a trace", Some("TST-7"), None;
    TRACE_TIME_PAST = "a time of a trace past the year 9999", Some("TYPE-2"), None;
    TRACE_TYPE = "a trace of the type `{}`", Some("TST-5"), None;
    TRACE_UNWRITTEN = "a trace that is not written out", Some("CEVAL-2"), None;
    VALUE_TYPE = "the type `{}`", Some("TYPE-1"), None;
    WHILE_LOOP = "a `while` loop in a graph", Some("CTRL-12"), None;
}

/// [`hgl_lower::reasons::Reason::form`] fills the first place alone.
#[test]
fn a_text_has_one_place_at_most() {
    for reason in ALL {
        let places = reason.text.matches("{}").count();
        assert!(places <= 1, "{}: {}", reason.name, reason.text);
    }
}
