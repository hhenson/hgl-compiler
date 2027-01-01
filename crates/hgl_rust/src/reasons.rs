//! Named refusals of the hgl-rust transpiler: the forms it does not write yet.
//!
//! A site refuses with one of them through `Writer::decline_for`, and the report carries the
//! name with the text ([`Reason::report`]). `graphs.rs` refuses so. Its submodules and
//! `nodes` still give free text.

use hgl_lower::reasons::Reason;

// Declares each reason and puts it in the list that the tests read. A name that is declared
// twice or that no site uses does not pass the compiler and its lints.
macro_rules! catalogue {
    ($($name:ident = $text:literal, $rule:expr;)*) => {
        $(
            #[doc = $text]
            pub(crate) const $name: Reason = Reason {
                name: stringify!($name),
                text: $text,
                rule: $rule,
                issue: None,
                untracked: None,
            };
        )*

        #[cfg(test)]
        const ALL: &[&Reason] = &[$(&$name),*];
    };
}

// A text has one `{}` at most, which the site's detail fills ([`Reason::form`]).
catalogue! {
    CALL_READ = "a call that reads what its connections hold", Some("FN-3");
    CAPTURE_PLACE = "a `capture` in this place", Some("ERR-7");
    CAPTURE_READ = "a `capture` read in a function written in place", Some("ERR-7");
    COMPREHENSION_COLLECTION = "a list comprehension over a collection in a graph", Some("EXPR-17");
    CORE_CALLS_BACK = "a core specialization that calls back into the program", Some("GEN-16");
    EXPECT_LINE = "an `expect` line", Some("FN-20");
    FOR_COLLECTION = "a `for` loop over an ordinary collection in a graph", Some("CTRL-15");
    FOR_CONNECTION = "a `for` loop over a list connection in a graph", Some("CTRL-15");
    IMPLICIT_ARGUMENT = "the implicit argument {}", Some("FN-6");
    INPUT_FALLBACK = "the input {} with a fallback value", Some("FN-11");
    INPUT_HOLDS_BACK = "the input {} that can hold back the call", Some("FN-11");
    INPUT_TYPE = "the input {}", Some("FN-11");
    KEYS_CALL = "this call of `keys`", Some("SET-1");
    KEYS_READ = "a call of `keys` that reads what its connection holds", Some("SET-1");
    LIFTED_ANONYMOUS = "an anonymous function over connections", Some("FN-6");
    LIFTED_CALL = "the lifted call of {}", Some("FN-6");
    LIFTED_READ = "the lifted call of `{}`, which reads what its connections hold", Some("FN-6");
    MESH_ASK = "a mesh ask", Some("MESH-1");
    NULL_ARGUMENT = "an omitted nullable argument supplied as `null`", Some("UNIT-8");
    NULL_VALUE = "a `null` value", Some("TYPE-14");
    ORDINARY_VALUE = "an ordinary value that is no literal and no local", None;
    RAISING_DEFAULT = "a default that can raise a failure, where a function that gives a `result` is called or calls", Some("ERR-5");
    RANGE_BINDING = "a range `for` loop without a single binding", Some("CTRL-15");
    RUN_INPUT = "a run input without a supplied argument", None;
    SECOND_CONSTANT = "the additional constant argument {}", Some("FN-6");
    VALUE_TYPE = "the type `{}`", Some("TYPE-1");
    WHILE_LOOP = "a `while` loop in a graph", Some("CTRL-12");
}

/// [`Reason::form`] fills the first place alone.
#[test]
fn a_text_has_one_place_at_most() {
    for reason in ALL {
        let places = reason.text.matches("{}").count();
        assert!(places <= 1, "{}: {}", reason.name, reason.text);
    }
}
