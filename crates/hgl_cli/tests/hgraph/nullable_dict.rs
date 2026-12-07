//! A temporal dictionary whose values are nullable, written whole and
//! passed through a node on the SDK, the executable case of the issue
//! (#1135): `dict<str, i64?>` is its own form, hgraph's
//! `TSD<Str, TS<Optional<Int>>>`, as a list of nullables is.

use super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-14: each of the three tests runs and passes: the dictionary of
/// nullables as the list of them does, and a plain dictionary as it did.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_dictionary_value_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("dict-nullable");
    let file = write(
        &root,
        "probe.hgl",
        concat!(
            "module probe\n",
            "\n",
            "fn pass_dict(a: dict<str, i64?>) -> dict<str, i64?> => a\n",
            "fn pass_list(a: list<i64?, 2>) -> list<i64?, 2> => a\n",
            "fn pass_plain(a: dict<str, i64>) -> dict<str, i64> => a\n",
            "\n",
            "test dict_of_nullable {\n",
            "    assert eval pass_dict(a: [[\"x\": 1, \"y\": null]]) == [[\"x\": 1, \"y\": null]]\n",
            "}\n",
            "\n",
            "test list_of_nullable {\n",
            "    assert eval pass_list(a: [[1, null]]) == [[1, null]]\n",
            "}\n",
            "\n",
            "test dict_of_plain {\n",
            "    assert eval pass_plain(a: [[\"x\": 1]]) == [[\"x\": 1]]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  probe::dict_of_nullable\n\
         passed   executable  probe::list_of_nullable\n\
         passed   executable  probe::dict_of_plain\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 3 passed, 0 failed, 0 not run\n"
    );
}
