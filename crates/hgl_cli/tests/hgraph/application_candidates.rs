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
    check_runs(&lib, &p, &q, [1106, 1142]);
}

/// UNIT-14: launch both entries from the same set of source paths.
fn check_runs(lib: &str, p: &str, q: &str, [first, second]: [i64; 2]) {
    for (name, value) in [("p", first), ("q", second)] {
        let run = hgl_in(
            &[
                "run",
                lib,
                p,
                q,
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

/// UNIT-13, UNIT-14, GEN-5: h(1) is 4 or 22. Calling h() and S()
/// also checks the parameter and field defaults. The label and generic
/// argument both read base at compile time (CTRL-6, GEN-8).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn each_application_uses_its_module_values_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application-values");
    let lib = write(
        &root,
        "lib.hgl",
        "module lib\n\nexport operator o(x: i64) -> i64\n\nconst fn via(x: i64) -> i64 => o(x)\nconst base: i64 = via(3)\nconst fn amount<const N: i64>() -> i64 => N\nexport const fn h(x: i64 = o(4)) -> i64 {\n    switch base {\n        case base: return x + amount<base>()\n        default: return 0\n    }\n}\nexport struct S { b: i64 = o(5) }\n",
    );
    let application = |name: &str, by: i64| {
        write(
            &root,
            &format!("{name}.hgl"),
            &format!(
                "application {name}\n\nuse lib::{{o, h, S}}\n\nimpl const fn o(x: i64) -> i64 => x * {by}\n\nfn g() -> i64 => h(1) * 10000 + h() * 100 + S().b\n\neval g()\n"
            ),
        )
    };
    let (p, q) = (application("p", 1), application("q", 7));
    check_runs(&lib, &p, &q, [40705, 224935]);
}

/// UNIT-14, TST-1: a module's tests read its constant with the module's own
/// candidate, with no application, with one and with two in either order.
/// The applications' tests read it with their own (#5296).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_modules_tests_read_its_constant_without_an_application_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application-module-tests");
    let z = write(
        &root,
        "z.hgl",
        "module z\n\nexport operator o<T>(x: T) -> T\n\nimpl const fn o<T>(x: T) -> T => x\n\nexport const base: i64 = o(3)\n\ntest alone {\n    assert base == 3\n}\n\ntest both {\n    assert base == o(3)\n}\n",
    );
    let m = write(
        &root,
        "m.hgl",
        "module m\n\nuse z::{base}\n\nexport fn f(x: i64) -> i64 => x * base\n\ntest uses {\n    assert eval f([1]) == [3]\n}\n",
    );
    let application = |name: &str, by: i64| {
        write(
            &root,
            &format!("{name}.hgl"),
            &format!(
                "application {name}\n\nuse z::{{base, o}}\n\nimpl const fn o(x: i64) -> i64 => x * {by}\n\ntest own {{\n    assert base == {}\n}}\n\nfn e() -> i64 => 1\n\neval e()\n",
                3 * by
            ),
        )
    };
    let (p, q) = (application("p", 2), application("q", 7));
    for applications in [vec![], vec![&p], vec![&p, &q], vec![&q, &p]] {
        let mut arguments = vec!["test", &z, &m, "--target", "hgraph"];
        arguments.extend(applications.iter().map(|path| path.as_str()));
        let output = hgl_in(&arguments, &[], &[]);
        let stdout = text(&output.stdout);
        assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
        let passed = 3 + applications.len();
        let counts = format!("executable cases: {passed} passed, 0 failed, 0 not run");
        assert!(stdout.contains(&counts), "{stdout}");
    }
}
