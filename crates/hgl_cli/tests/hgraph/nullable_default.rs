//! A lifted call with an omitted nullable argument, defaulted by a value
//! function, through the ordinary emit and SDK drivers.

use super::{hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = concat!(
    "module audit.pnullable_default\n",
    "\n",
    "const fn attempt() -> result<i64, error> => ok(7)\n",
    "\n",
    "const fn pick(x: i64, y: i64? = attempt()) -> i64 {\n",
    "    if y == null { return x } else { return y }\n",
    "}\n",
    "\n",
    "fn drive(x: i64) -> i64 => pick(x)\n",
    "\n",
    "const fn maybe_seven() -> i64? => 7\n",
    "\n",
    "const fn chosen(x: i64, y: i64? = maybe_seven()) -> i64 {\n",
    "    if y == null { return x } else { return y }\n",
    "}\n",
    "\n",
    "fn drive_nullable(x: i64) -> i64 => chosen(x)\n",
    "\n",
    "const fn failed() -> result<i64, error> => err(error(message: \"m\"))\n",
    "\n",
    "const fn refused(x: i64, y: i64? = failed()) -> i64 {\n",
    "    if y == null { return x } else { return y }\n",
    "}\n",
    "\n",
    "fn drive_failed(x: i64) -> i64 => refused(x)\n",
    "\n",
    "const fn blocky(a: i64, b: i64? = {\n",
    "    let z: i64? = 7\n",
    "    z\n",
    "}) -> i64 {\n",
    "    if b == null { return a } else { return b }\n",
    "}\n",
    "\n",
    "fn drive_block(x: i64) -> i64 => blocky(x)\n",
    "\n",
    "test selected {\n",
    "    assert eval drive([3]) == [7]\n",
    "}\n",
    "\n",
    "test chosen {\n",
    "    assert eval drive_nullable([3]) == [7]\n",
    "}\n",
    "\n",
    "test failed {\n",
    "    assert eval drive_failed([3]) == [3]\n",
    "}\n",
    "\n",
    "test block {\n",
    "    assert eval drive_block([3]) == [7]\n",
    "}\n",
);

/// FN-6: "scalar arguments and omitted defaults bind as configuration":
/// a lifted call that leaves out a `T?` whose default is a value
/// function, a result read as its `T?` or an ordinary nullable-returning
/// one, evaluates the default where the graph is built and holds the
/// nullable it gives; the successful default supplies its value to the
/// invocation, and a failed one its null. A statement block whose value
/// is nullable is held so too.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_omitted_nullable_default_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable-default-sdk");
    let source = write(&root, "audit.pnullable_default.hgl", SOURCE);
    let output = hgl_in(&["test", &source, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 4 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// A nullable tuple compared with a tuple literal, and a declared equality
/// the target declines (#1742).
#[path = "delta_tuple_comparison.rs"]
mod delta_tuple_comparison;

/// FN-11, UNIT-8: a lifted call that gives a bare `T` an `i64?`, inferred,
/// written or by an operator's candidate, does not wait for that input: it
/// is evaluated with a null while the input is absent (#2322).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_generic_input_given_a_nullable_type_is_not_waited_for_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable-generic-sdk");
    let source = write(
        &root,
        "audit.pnullable_generic.hgl",
        concat!(
            "module audit.pnullable_generic\n",
            "const fn gen<T>(a: i64, b: T) -> str => format(\"{}:{}\", a, b)\n",
            "operator tell<T>(a: i64, b: T) -> str\n",
            "impl const fn tell<T>(a: i64, b: T) -> str => format(\"{}:{}\", a, b)\n",
            "fn inferred(x: i64, y: i64?) -> str => gen(x, y)\n",
            "fn written(x: i64, y: i64) -> str => gen<i64?>(x, y)\n",
            "fn candidate(x: i64, y: i64?) -> str => tell(x, y)\n",
            "fn plain(x: i64, y: i64) -> str => gen(x, y)\n",
            "test absent {\n",
            "    assert eval inferred(x: [1, 2, 3], y: [_, null, 3]) == [\"1:null\", \"2:null\", \"3:3\"]\n",
            "    assert eval written(x: [1, 2], y: [_, 2]) == [\"1:null\", \"2:2\"]\n",
            "    assert eval candidate(x: [1, 2, 3], y: [_, null, 3]) == [\"1:null\", \"2:null\", \"3:3\"]\n",
            "    assert eval plain(x: [1, 2], y: [_, 2]) == [_, \"2:2\"]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &source, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 1 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
