//! Generic constant and type equalities stated as requirements, run on
//! the SDK (GEN-2, GEN-3, GEN-7).

use super::{hgl_in, scratch, sdk_named, text, write};

/// GEN-2, GEN-3 and GEN-7: equality inference supplies the returned value,
/// takes precedence over a fallback default, and checks the generic body.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn positive_generic_equalities_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("positive_generic_equalities");
    let file = write(
        &root,
        "equality.hgl",
        concat!(
            "module demo.equality\n",
            "const fn pinned<const N: i64 = 4>() -> i64 requires N == 3 => N\n",
            "const fn fixed<T>() -> T requires T == i64 => 7\n",
            "const fn linked<const N: i64, const M: i64 = 3>() -> i64 requires N == M => N\n",
            "const fn sized<const N: i64 = 2>(items: list<i64, N>) -> i64 requires N == 3 => N\n",
            "const fn dependent<const N: i64, const M: i64 = N>() -> i64 requires N == 3 => M\n",
            "const fn sized_dependent<const N: i64 = 2, const M: i64 = N>(items: list<i64, M>) -> i64 requires N == 3 => M\n",
            "const fn chained<const N: i64 = 2, const K: i64, const M: i64 = N>(items: list<i64, M>) -> i64 requires N == K && K == 3 => M\n",
            "const fn pair<const N: i64 = 2, const M: i64 = N>(a: list<i64, N>, b: list<i64, M>) -> i64 requires N == 3 => M\n",
            "test inferred { assert pinned() == 3 }\n",
            "test linked { assert linked() == 3 }\n",
            "test sized { assert sized([1, 2, 3]) == 3 }\n",
            "test dependent { assert dependent() == 3 }\n",
            "test sized_dependent { assert sized_dependent([1, 2, 3]) == 3 }\n",
            "test chained { assert chained([1, 2, 3]) == 3 }\n",
            "test pair { assert pair([1, 2, 3], [1, 2, 3]) == 3 }\n",
            "test bound {\n",
            "    let inferred = fixed()\n",
            "    assert type(inferred) == type(0)\n",
            "    assert inferred == 7\n",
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
    assert!(
        stdout.contains("passed   executable  demo.equality::inferred")
            && stdout.contains("passed   executable  demo.equality::bound")
            && stdout.contains("passed   executable  demo.equality::linked")
            && stdout.contains("passed   executable  demo.equality::sized")
            && stdout.contains("passed   executable  demo.equality::dependent")
            && stdout.contains("passed   executable  demo.equality::sized_dependent")
            && stdout.contains("passed   executable  demo.equality::chained")
            && stdout.contains("passed   executable  demo.equality::pair"),
        "{stdout}"
    );
}
