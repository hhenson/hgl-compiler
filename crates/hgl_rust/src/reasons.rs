//! Named refusals of the hgl-rust transpiler: the forms it does not write yet.
//!
//! A site refuses with one of them through `Writer::decline_for`, and the report carries the
//! name with the text ([`hgl_lower::reasons::Reason::report`]). `graphs.rs` refuses so, and
//! `program.rs` what no crate can hold. The submodules of `graphs` and `nodes` still give free
//! text.

// A text has one `{}` at most, which the site's detail fills (`Reason::form`).
hgl_lower::refusal_catalogue! {
    pub(crate) ALL:
    CALLS_BACK = "a specialization that calls back into a crate that uses its own", Some("GEN-16"), None;
    CALL_READ = "a call that reads what its connections hold", Some("FN-3"), None;
    CAPTURE_PLACE = "a `capture` in this place", Some("ERR-7"), None;
    CAPTURE_READ = "a `capture` read in a function written in place", Some("ERR-7"), None;
    COMPREHENSION_COLLECTION = "a list comprehension over a collection in a graph", Some("EXPR-17"), None;
    EXPECT_LINE = "an `expect` line", Some("FN-20"), None;
    FOR_COLLECTION = "a `for` loop over an ordinary collection in a graph", Some("CTRL-15"), None;
    FOR_CONNECTION = "a `for` loop over a list connection in a graph", Some("CTRL-15"), None;
    IMPLICIT_ARGUMENT = "the implicit argument {}", Some("FN-6"), None;
    INPUT_FALLBACK = "the input {} with a fallback value", Some("FN-11"), None;
    INPUT_HOLDS_BACK = "the input {} that can hold back the call", Some("FN-11"), None;
    INPUT_TYPE = "the input {}", Some("FN-11"), None;
    KEYS_CALL = "this call of `keys`", Some("SET-1"), None;
    KEYS_READ = "a call of `keys` that reads what its connection holds", Some("SET-1"), None;
    LIFTED_ANONYMOUS = "an anonymous function over connections", Some("FN-6"), None;
    LIFTED_CALL = "the lifted call of {}", Some("FN-6"), None;
    LIFTED_READ = "the lifted call of `{}`, which reads what its connections hold", Some("FN-6"), None;
    MESH_ASK = "a mesh ask", Some("MESH-1"), None;
    NULL_ARGUMENT = "an omitted nullable argument supplied as `null`", Some("UNIT-8"), None;
    NULL_VALUE = "a `null` value", Some("TYPE-14"), None;
    ORDINARY_VALUE = "an ordinary value that is no literal and no local", None, None;
    RAISING_DEFAULT = "a default that can raise a failure, where a function that gives a `result` is called or calls", Some("ERR-5"), None;
    RANGE_BINDING = "a range `for` loop without a single binding", Some("CTRL-15"), None;
    RUN_INPUT = "a run input without a supplied argument", None, None;
    SECOND_CONSTANT = "the additional constant argument {}", Some("FN-6"), None;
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
