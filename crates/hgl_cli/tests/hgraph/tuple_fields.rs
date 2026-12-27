//! GEN-10. Check the hgraph driver's spelling of a struct with a type pack.

use super::{hgl_in, scratch, sdk_named, text, write};

/// GEN-10: a struct whose type pack takes no type is named as the analyser
/// writes it, `Tagged`, in a trace's value and its delta, and one with a
/// parameter after its pack with its arguments as written, though the C++
/// template takes the pack last (#2368).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn pack_structs_are_named_as_written_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("empty-pack-name");
    let file = write(
        &root,
        "demo.empty_pack.hgl",
        concat!(
            "module demo.empty_pack\n",
            "\n",
            "struct Tagged<...Ts> { value: i64 }\n",
            "\n",
            "fn tag(size: i64) -> Tagged {\n",
            "    when { return Tagged(value: size) }\n",
            "}\n",
            "\n",
            "test a_mismatch_names_the_struct {\n",
            "    assert eval tag(size: [1]) == [Tagged(value: 2)]\n",
            "}\n",
            "\n",
            "struct Labelled<...Ts, U> { value: U }\n",
            "\n",
            "fn mark(size: i64) -> Labelled<str, bool, i64> {\n",
            "    when { return Labelled<str, bool, i64>(value: size) }\n",
            "}\n",
            "\n",
            "test a_mismatch_names_the_arguments_in_order {\n",
            "    assert eval mark(size: [1]) == [Labelled<str, bool, i64>(value: 2)]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.contains(
            "the eval has delta<demo.empty_pack::Tagged>(value: 1), holding demo.empty_pack::Tagged(value: 1), and the trace written out has demo.empty_pack::Tagged(value: 2)"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains("demo.empty_pack::Labelled<str, bool, i64>(value: 2)"),
        "{stdout}"
    );
}
