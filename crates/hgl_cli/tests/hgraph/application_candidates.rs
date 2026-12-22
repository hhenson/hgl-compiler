//! GEN-5, UNIT-14 on the C++ SDK: two applications of one program, each
//! with its own candidate of one operator, run with their own values
//! (hgl-compiler#2372).

use super::{hgl_in, scratch, sdk_named, text, write};

/// Each application calls the operator itself, and through a module's
/// value function and graph.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn each_application_runs_with_its_own_candidate_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application-candidates");
    let lib = write(
        &root,
        "lib.hgl",
        "module lib\n\nexport operator o(x: i64) -> i64\n\nexport const fn h(x: i64) -> i64 => o(x) + 100\nexport fn w(x: i64) -> i64 => o(x) + 1000\n",
    );
    let application = |name: &str, by: i64| {
        write(
            &root,
            &format!("{name}.hgl"),
            &format!(
                "application {name}\n\nuse lib::{{o, h, w}}\n\nimpl const fn o(x: i64) -> i64 => x * {by}\n\nfn g() -> i64 => o(1) + h(2) + w(3)\n\neval g()\n"
            ),
        )
    };
    let (p, q) = (application("p", 1), application("q", 7));
    for (name, value) in [("p", 1106), ("q", 1142)] {
        let run = hgl_in(
            &[
                "run",
                &lib,
                &p,
                &q,
                "--application",
                name,
                "--target",
                "hgraph",
            ],
            &[],
            &[],
        );
        let stdout = text(&run.stdout);
        assert!(run.status.success(), "{stdout}{}", text(&run.stderr));
        assert!(stdout.contains(&format!("  {value}\n")), "{stdout}");
    }
}
