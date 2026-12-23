//! A composition loop over an ordinary iterable whose count is known only
//! when the graph is built (EXPR-17, #1637), as `hgl test` sees it on the
//! hgraph target.

use super::{hgl_in, scratch, text, write};

/// `shifted_unsized` and the two rejections of `examples.loop_forms`, and
/// a fixed result over a call that awaits selection: each instance's call
/// owns its one rejection, also with a connected entry (GEN-7 I3).
const LOOPS: &str = concat!(
    "module demo.loops_counted\n",
    "\n",
    "fn shifted_unsized(const xs: list<i64>, offset: i64) -> list<i64> =>\n",
    "    [for x in xs: x + offset]\n",
    "\n",
    "fn first_fixed<N>(items: list<i64, N>) -> i64 => items[0]\n",
    "\n",
    "# expect-error(type, \"type.mismatch\")\n",
    "fn first(const xs: list<i64>, offset: i64) -> i64 => first_fixed([for x in xs: x + offset])\n",
    "\n",
    "# expect-error(type, \"type.mismatch\")\n",
    "fn sized(const xs: list<i64>, offset: i64) -> list<i64, 2> => [for x in xs: x + offset]\n",
    "\n",
    "operator items<T>(value: T) -> list<i64>\n",
    "impl const fn items<T>(value: T) -> list<i64> => [10, 20]\n",
    "impl fn items(value: i64) -> list<i64> {\n",
    "    when { return [value, value + 1] }\n",
    "}\n",
    "\n",
    "fn direct<T>(const seed: T) -> list<i64, 2> => [for x in items(seed): x + 1]\n",
    "\n",
    "# expect-error(type, \"for.sequence\")\n",
    "fn temporal() -> list<i64, 2> => direct(seed: 1)\n",
    "\n",
    "fn bound<T>(const seed: T, offset: i64) -> list<i64, 2> {\n",
    "    let got = [for x in items(seed): x + offset]\n",
    "    return got\n",
    "}\n",
    "\n",
    "# expect-error(type, \"for.sequence\")\n",
    "fn bound_temporal(offset: i64) -> list<i64, 2> => bound(seed: 1, offset: offset)\n",
    "\n",
    "# expect-error(type, \"type.mismatch\")\n",
    "fn bound_ordinary(offset: i64) -> list<i64, 2> => bound(seed: \"s\", offset: offset)\n",
    "\n",
    "test shifted_unsized_runs {\n",
    "    assert eval shifted_unsized(xs: [10, 20], offset: [1, _, 2]) == [[11, 21], _, [12, 22]]\n",
    "}\n",
);

/// EXPR-17, TYPE-10: the loop checks as a connection of `list<i64>`, and
/// a fixed-size consumer rejects it. The hgraph target does not yet write
/// a `list<T>` made of connections (#1327), so the eval is not run, with
/// #1327's text, before the SDK is asked for; #1327 makes it pass.
#[test]
fn a_loop_counted_when_built_checks_and_waits_for_1327() {
    let root = scratch("loops-counted-when-built");
    let file = write(&root, "demo.loops_counted.hgl", LOOPS);
    let output = hgl_in(
        &["test", &file, "--target", "hgraph"],
        &[],
        &["HGL_HGRAPH_SDK", "HGL_HGRAPH_DEPS"],
    );
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        format!(
            "passed   rejection   {file}:9 fn first\n\
             passed   rejection   {file}:12 fn sized\n\
             passed   rejection   {file}:23 fn temporal\n\
             passed   rejection   {file}:31 fn bound_temporal\n\
             passed   rejection   {file}:34 fn bound_ordinary\n\
             not run  executable  demo.loops_counted::shifted_unsized_runs\n    \
             {file}:4:5: the hgraph target does not write a value made of connections yet\n\
             rejection cases: 5 passed, 0 failed\n\
             executable cases: 0 passed, 0 failed, 1 not run\n"
        )
    );
}
