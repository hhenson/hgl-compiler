//! Named refusals of the hgl-rust transpiler: the forms it does not write yet.
//!
//! A site refuses with one of them through `Writer::decline_for`, and the report carries the
//! name with the text ([`hgl_lower::reasons::Reason::report`]). `graphs.rs`,
//! `graphs/loops.rs`, `graphs/test_body.rs`, `nodes/capabilities.rs`, `nodes/parts.rs` and
//! `nodes/values.rs` refuse so, and `program.rs` what no crate can hold. The other files still
//! give free text.

// A text has one `{}` at most, which the site's detail fills (`Reason::form`).
hgl_lower::refusal_catalogue! {
    pub(crate) ALL:
    ANONYMOUS_WIRES = "a call in value code of an anonymous function that wires", Some("FN-17"), None;
    ARGUMENT_PARAMETER = "an argument of no parameter", Some("FN-6"), None;
    ARGUMENT_TYPE = "the argument type {}", Some("NATIVE-7"), None;
    ATOMIC_PART = "this part of an `atomic`", Some("TYPE-9"), None;
    ATOMIC_QUESTION = "a question of a part of an `atomic`", Some("TYPE-9"), None;
    ATOMIC_TYPE = "a part of an `atomic<{}>`", Some("TYPE-9"), None;
    BOXED_NULLABLE = "a boxed nullable", Some("TYPE-8"), None;
    CALLS_BACK = "a specialization that calls back into a crate that uses its own", Some("GEN-16"), None;
    CALL_READ = "a call that reads what its connections hold", Some("FN-3"), None;
    CAPABILITY = "the capability `{}`", Some("CAP-1"), None;
    CAPABILITY_ALIAS = "a capability under another name", Some("CAP-1"), None;
    CAPABILITY_READ = "a read of a capability", Some("TIME-8"), None;
    CAPTURE_PLACE = "a `capture` in this place", Some("ERR-7"), None;
    CAPTURE_READ = "a `capture` read in a function written in place", Some("ERR-7"), None;
    CELL_CAPABILITY = "a capability in the first value of a cell", Some("TIME-5"), None;
    CELL_IS_ACTIVE = "`is_active` in the first value of a cell", Some("TIME-5"), None;
    CELL_SCHEDULED = "`scheduled()` in the first value of a cell", Some("TIME-5"), None;
    CELL_SWITCH = "a switched input in the first value of a cell", Some("TIME-5"), None;
    COMPARED_RECORDINGS = "a comparison of two recordings with results of different types", Some("TST-16"), None;
    COMPARED_TRACES = "a comparison of two traces that are written out", Some("TST-4"), None;
    COMPARED_UNKEPT = "a comparison of a trace that no single `eval` gave", Some("TST-16"), None;
    COMPREHENSION_COLLECTION = "a list comprehension over a collection in a graph", Some("EXPR-17"), None;
    COMPUTED_CONSTANT = "a computed named constant", Some("UNIT-13"), None;
    CONVERSION = "a conversion to the type `{}`", Some("EXPR-5"), None;
    ENDPOINT_QUESTION = "the `{}` endpoint question", Some("TIME-9"), None;
    ENUM_ARGUMENT = "an enum argument without a native representation", Some("NATIVE-7"), None;
    ENUM_FROM = "a member of `{}` made from a value", Some("TYPE-7"), None;
    EVAL_ARGUMENT = "an unrecognized `eval` argument form", Some("CEVAL-1"), None;
    EVAL_PLAN = "an `eval` without a run plan", Some("CEVAL-1"), None;
    EXPANDED_ARGUMENT = "an expanded native argument", Some("NATIVE-7"), None;
    EXPECT_LINE = "an `expect` line", Some("FN-20"), None;
    // FMT-2, FMT-3, FMT-4, FMT-8: the rule is that of the `FormatError`.
    FORMATTER_TEXT = "a formatter with `Call.text`", None, None;
    FOR_COLLECTION = "a `for` loop over an ordinary `{}` in a graph", Some("CTRL-15"), None;
    FOR_CONNECTION = "a `for` loop over a list connection without a single binding", Some("CTRL-15"), None;
    FUNCTION_ARGUMENT = "a function argument of the type `{}`", Some("TYPE-1"), None;
    FUNCTION_RESULT = "a value of the type `{}` that a function gives to a node", Some("TYPE-10"), None;
    IMPLICIT_ARGUMENT = "the implicit argument {}", Some("FN-6"), None;
    INCOMPLETE_CALL = "an incomplete value call", Some("EXPR-2"), None;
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
    LITERAL = "a literal outside the scalar node types", Some("TYPE-1"), None;
    LOCAL_RESULT = "the local `{}` as a result with parts", Some("TIME-7"), None;
    MADE_PART = "this part of a value", Some("EXPR-8"), None;
    MADE_TYPE = "a value of the type `{}`", Some("EXPR-8"), None;
    MESH_ASK = "a mesh ask", Some("MESH-1"), None;
    MISSING_INSTANCE = "a missing value function instance", Some("GEN-2"), None;
    NESTED_DEFAULTS = "a construction that takes more than 1024 defaults in one outermost field default", Some("TYPE-5"), None;
    NULLABLE_PAYLOAD = "a nullable with an unsupported payload type", Some("TYPE-14"), None;
    NULL_ARGUMENT = "an omitted nullable argument supplied as `null`", Some("UNIT-8"), None;
    NULL_VALUE = "a `null` value", Some("TYPE-14"), None;
    OPERATION = "the operation {}", Some("NATIVE-7"), None;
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
    PASS_COPY_BACK = "`Pass::CopyBack` in a call of `{}`", Some("FN-15"), None;
    PASS_ENDPOINT = "`Pass::Endpoint` in a call of `{}`", Some("TIME-9"), None;
    PASS_ENTRIES = "`Pass::Entries` in a call of `{}`", Some("TYPE-10"), None;
    PASS_PLACE = "`Pass::Place` in a call of `{}`", Some("FN-15"), None;
    PROPERTY = "the property `{}`", Some("CAP-8"), None;
    PROPERTY_UNNAMED = "a property that is not named", Some("CAP-8"), None;
    QUESTION_OUTSIDE = "an endpoint question outside a node", Some("TIME-9"), None;
    RAISING_DEFAULT = "a default that can raise a failure, where a function that gives a `result` is called or calls", Some("ERR-5"), None;
    RANGE_BINDING = "a range `for` loop without a single binding", Some("CTRL-15"), None;
    RECORD_TYPE = "the record of a result of type `{}`", Some("CEVAL-1"), None;
    RECURSIVE_DEFAULT = "a field default that makes a struct with the same default", Some("TYPE-5"), None;
    RESULT_INPUT_PART = "a part of an input as the result", Some("TIME-7"), None;
    // ERR-14, ERR-15, TYPE-14: the rule is that of the value that is read.
    RESULT_PAYLOAD = "a result or child payload", None, None;
    RESULT_READ = "a read of the whole of the result", Some("TIME-1"), None;
    RESULT_TYPE = "the result type {}", Some("NATIVE-7"), None;
    RESULT_VALUE_TYPE = "a value of the type `{}` as the result", Some("TIME-9a"), None;
    RUN_BOUND = "a bound of a run that is no value of the test", Some("RUN-6"), None;
    RUN_GIVEN = "{} in what another run is given", Some("TST-3"), None;
    RUN_INPUT = "a run input without a supplied argument", None, None;
    RUN_SERVICE = "a run that reaches a service", Some("SVC-11"), None;
    SCHEDULED_TIMER = "`scheduled()` without a timer", Some("TIME-9"), None;
    SECOND_CONSTANT = "the additional constant argument {}", Some("FN-6"), None;
    STOPPED_CALL = "the call of {}", None, None;
    STOP_OUTPUT = "a `stop` hook beside an injected `{}`", Some("TIME-5"), None;
    STORED_TYPE = "a stored value of the type `{}`", Some("CAP-6"), None;
    STORED_UNTYPED = "a stored value of no known type", Some("CAP-6"), None;
    STORE_GET = "a `get` of no store", Some("CAP-6"), None;
    STORE_KEY = "a store key that the node's settings give", Some("CAP-6"), None;
    SWITCH_INPUT = "`{}` of no input", Some("END-5"), None;
    TEST_BIND = "a `bind` statement in a test", Some("SVC-11"), None;
    TEST_STATEMENT = "{}", Some("TST-3"), None;
    TEST_UNLOWERED = "a test statement without a lowered form", Some("TST-3"), None;
    TIMER_TWICE = "a timer given twice in one call", Some("TIME-8"), None;
    TIMER_WINDOW = "`{}` beside a window of a duration", Some("TIME-7"), None;
    TRACE_CELL = "a cell of a trace that is no literal", Some("TST-5"), None;
    TRACE_CHANGE = "a change in a trace that is not written out", Some("TST-5"), None;
    TRACE_DELTA = "a delta in a trace", Some("TST-5"), None;
    TRACE_KEPT = "a kept trace as an input of the type `{}`", Some("TST-16"), None;
    TRACE_TIME = "a nonliteral time of a trace", Some("TST-7"), None;
    TRACE_TIME_PAST = "a time of a trace past the year 9999", Some("TYPE-2"), None;
    TRACE_TYPE = "a trace of the type `{}`", Some("TST-5"), None;
    TRACE_UNWRITTEN = "a trace that is not written out", Some("CEVAL-2"), None;
    TYPED_VALUE = "a `Typed` expression", None, None, "it stands for every value that lowering has not moved";
    UNLOWERED_CALL = "the call of `{}` without a lowered function", None, None;
    UNRESOLVED_CALL = "an unresolved call ({})", None, None;
    VALUE_HERE = "this value of the type `{}`", Some("TYPE-1"), None;
    VALUE_MISMATCH = "a value of the type `{}` where another is expected", Some("EXPR-5"), None;
    VALUE_TYPE = "the type `{}`", Some("TYPE-1"), None;
}

/// [`hgl_lower::reasons::Reason::form`] fills the first place alone.
#[test]
fn a_text_has_one_place_at_most() {
    for reason in ALL {
        let places = reason.text.matches("{}").count();
        assert!(places <= 1, "{}: {}", reason.name, reason.text);
    }
}

/// An entry keeps why it has no issue, where it says so, and has none where it does not.
#[test]
fn an_entry_can_say_why_it_has_no_issue() {
    assert!(TYPED_VALUE.untracked.is_some());
    assert!(VALUE_TYPE.untracked.is_none());
}
