//! Named refusals of the hgl-rust transpiler: the forms it does not write yet.
//!
//! A site refuses with one of them through `Writer::decline_for`, and the report carries the
//! name with the text ([`hgl_lower::reasons::Reason::report`]). `graphs.rs`,
//! `graphs/loops.rs` and `nodes/values.rs` refuse so, and `program.rs` what no crate can hold.
//! The other files still give free text.

// A text has one `{}` at most, which the site's detail fills (`Reason::form`).
hgl_lower::refusal_catalogue! {
    pub(crate) ALL:
    ANONYMOUS_WIRES = "a call in value code of an anonymous function that wires", Some("FN-17"), None;
    ARGUMENT_TYPE = "the argument type {}", Some("NATIVE-7"), None;
    BOXED_NULLABLE = "a boxed nullable", Some("TYPE-8"), None;
    CALLS_BACK = "a specialization that calls back into a crate that uses its own", Some("GEN-16"), None;
    CALL_READ = "a call that reads what its connections hold", Some("FN-3"), None;
    CAPABILITY_READ = "a read of a capability", Some("TIME-8"), None;
    CAPTURE_PLACE = "a `capture` in this place", Some("ERR-7"), None;
    CAPTURE_READ = "a `capture` read in a function written in place", Some("ERR-7"), None;
    COMPREHENSION_COLLECTION = "a list comprehension over a collection in a graph", Some("EXPR-17"), None;
    COMPUTED_CONSTANT = "a computed named constant", Some("UNIT-13"), None;
    CONVERSION = "a conversion to the type `{}`", Some("EXPR-5"), None;
    ENDPOINT_QUESTION = "the `{}` endpoint question", Some("TIME-9"), None;
    ENUM_ARGUMENT = "an enum argument without a native representation", Some("NATIVE-7"), None;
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
    INPUT_TYPE = "the input {}", Some("FN-11"), None;
    KEYS_CALL = "this call of `keys`", Some("SET-1"), None;
    KEYS_READ = "a call of `keys` that reads what its connection holds", Some("SET-1"), None;
    LIFTED_ANONYMOUS = "an anonymous function over connections", Some("FN-6"), None;
    LIFTED_CALL = "the lifted call of {}", Some("FN-6"), None;
    LIFTED_READ = "the lifted call of `{}`, which reads what its connections hold", Some("FN-6"), None;
    LITERAL = "a literal outside the scalar node types", Some("TYPE-1"), None;
    MESH_ASK = "a mesh ask", Some("MESH-1"), None;
    MISSING_INSTANCE = "a missing value function instance", Some("GEN-2"), None;
    NULLABLE_PAYLOAD = "a nullable with an unsupported payload type", Some("TYPE-14"), None;
    NULL_ARGUMENT = "an omitted nullable argument supplied as `null`", Some("UNIT-8"), None;
    NULL_VALUE = "a `null` value", Some("TYPE-14"), None;
    OPERATION = "the operation {}", Some("NATIVE-7"), None;
    ORDINARY_VALUE = "an ordinary value that is no literal and no local", None, None;
    PASS_COPY_BACK = "`Pass::CopyBack` in a call of `{}`", Some("FN-15"), None;
    PASS_ENDPOINT = "`Pass::Endpoint` in a call of `{}`", Some("TIME-9"), None;
    PASS_ENTRIES = "`Pass::Entries` in a call of `{}`", Some("TYPE-10"), None;
    PASS_PLACE = "`Pass::Place` in a call of `{}`", Some("FN-15"), None;
    QUESTION_OUTSIDE = "an endpoint question outside a node", Some("TIME-9"), None;
    RAISING_DEFAULT = "a default that can raise a failure, where a function that gives a `result` is called or calls", Some("ERR-5"), None;
    RANGE_BINDING = "a range `for` loop without a single binding", Some("CTRL-15"), None;
    // ERR-14, ERR-15, TYPE-14: the rule is that of the value that is read.
    RESULT_PAYLOAD = "a result or child payload", None, None;
    RESULT_TYPE = "the result type {}", Some("NATIVE-7"), None;
    RUN_INPUT = "a run input without a supplied argument", None, None;
    SECOND_CONSTANT = "the additional constant argument {}", Some("FN-6"), None;
    STOPPED_CALL = "the call of {}", None, None;
    TIMER_TWICE = "a timer given twice in one call", Some("TIME-8"), None;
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
