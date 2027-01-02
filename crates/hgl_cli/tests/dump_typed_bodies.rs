//! Runs the hidden `hgl dump-typed-bodies`, the test instrumentation the
//! body-tree migration (#1437) compares a parent and a candidate with.

mod common;

use common::{argument, hgl, scratch, text, write};

/// Two runs over one program print the same text, which holds each typed
/// call with the callee it selected, the instance `instantiate` asks for
/// (GEN-8), and each concrete instance lowering finds (GEN-2).
#[test]
fn the_dump_is_deterministic_and_names_selected_callees() {
    let root = scratch("dump");
    write(
        &root,
        "app.hgl",
        concat!(
            "module app\n",
            "const fn twice<T>(value: T) -> T => value\n",
            "const fn four() -> i64 => twice(2) + twice(2)\n",
            "instantiate twice<str>\n",
            "test four_is_four { assert four() == 4 }\n",
        ),
    );
    let first = hgl(&["dump-typed-bodies", &argument(&root)]);
    let second = hgl(&["dump-typed-bodies", &argument(&root)]);
    assert_eq!(text(&first.stderr), "");
    assert_eq!(first.status.code(), Some(0));
    assert_eq!(first.stdout, second.stdout);
    let dump = text(&first.stdout);
    assert!(dump.contains("--- app declaration 1 `four` @"), "{dump}");
    assert!(dump.contains("--- app test 0 `four_is_four` @"), "{dump}");
    assert!(dump.contains("--- app instance 0 `twice` @"), "{dump}");
    // Lowering's instances, in suffix order: the call's and `instantiate`'s.
    assert!(dump.contains("--- app concrete 0 `twice` @"), "{dump}");
    assert!(dump.contains("((0, 0), \"i64\", false, None)"), "{dump}");
    assert!(dump.contains("((0, 0), \"str\", true, None)"), "{dump}");
    // The call of `twice` selects declaration 0 of `app`'s module.
    let app = dump
        .lines()
        .find_map(|line| line.strip_prefix("=== module ")?.strip_suffix(" app"))
        .expect("app's module is listed");
    let callee =
        format!("callee: Function {{ module: {app}, declaration: 0, generics: [Type(Scalar(I64))]");
    // A wide payload is broken one field per line: join it back up.
    let joined = dump.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(joined.contains(&callee), "{dump}");
}

/// FN-17: an instance for a given function is made within the command's
/// limit on its size, and is not listed past it.
#[test]
fn the_size_limit_of_an_instance_is_the_commands() {
    let root = scratch("dump-size");
    write(
        &root,
        "app.hgl",
        concat!(
            "module app\n",
            "const fn next(x: i64) -> i64 => x + 1\n",
            "const fn applied(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "const fn two() -> i64 => applied(next, 1)\n",
        ),
    );
    let root = argument(&root);
    let made = |limit: &[&str]| {
        let dumped = hgl(&[&["dump-typed-bodies", root.as_str()], limit].concat());
        assert_eq!(text(&dumped.stderr), "");
        assert_eq!(dumped.status.code(), Some(0));
        text(&dumped.stdout)
            .lines()
            .any(|line| line.starts_with("--- app concrete ") && line.contains(" `applied` @"))
    };
    assert!(made(&[]));
    assert!(!made(&["--instance-size-limit", "1"]));
}

/// FN-17, SVC-11: under a limit that leaves a graph no instance, the dump gives
/// the finding to the diagnostics and exits as `hgl check` does.
#[test]
fn the_dump_refuses_what_the_check_refuses() {
    let example =
        hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../examples/weather-station");
    let example = argument(&example);
    for (limit, status) in [(&[][..], 0), (&["--instance-size-limit", "1"][..], 1)] {
        for command in ["check", "dump-typed-bodies"] {
            let output = hgl(&[&[command, example.as_str()], limit].concat());
            let (stdout, stderr) = (text(&output.stdout), text(&output.stderr));
            assert_eq!(output.status.code(), Some(status), "{command}: {stderr}");
            let refused = stderr
                .matches("error[phase/admission.graph_unmade]")
                .count();
            assert_eq!(refused, usize::from(status == 1), "{command}: {stderr}");
            assert!(!stdout.contains("graph_unmade"), "{command}");
        }
    }
}

/// UNIT-14, SVC-11: where lowering refuses the first application, the second is
/// lowered and dumped all the same.
#[test]
fn an_application_is_lowered_after_one_that_is_refused() {
    let root = scratch("dump-refused-application");
    write(
        &root,
        "z.hgl",
        concat!(
            "module z\n",
            "export operator o(x: i64) -> i64\n",
            "export const base: i64 = o(3)\n",
            "export subscribe quotes(symbol: str) -> f64\n",
            "fn all(keys: set<str>) -> dict<str, f64> { when { } }\n",
            "export adaptor fix serves quotes { quotes = all(quotes.keys) }\n",
        ),
    );
    write(
        &root,
        "p.hgl",
        concat!(
            "application p\n",
            "use z::{o, quotes, fix}\n",
            "impl const fn o(x: i64) -> i64 => x\n",
            "fn plain(s: str) -> f64 => 1.0\n",
            "fn beside(f: fn(str) -> f64, s: str) -> f64 => f(s) + quotes(s)\n",
            "fn entry() -> f64 => beside(plain, \"x\")\n",
            "bind fix\n",
            "eval entry()\n",
        ),
    );
    write(
        &root,
        "q.hgl",
        concat!(
            "application q\n",
            "use z::{o, base}\n",
            "impl const fn o(x: i64) -> i64 => x * 7\n",
            "const fn id_q<T>(x: T) -> T => x\n",
            "fn g() -> i64 => id_q(base)\n",
            "eval g()\n",
        ),
    );
    let root = argument(&root);
    for (limit, refused) in [(&[][..], 0), (&["--instance-size-limit", "1"][..], 1)] {
        let output = hgl(&[&["dump-typed-bodies", root.as_str()], limit].concat());
        let (dump, stderr) = (text(&output.stdout), text(&output.stderr));
        assert_eq!(output.status.code(), Some(refused), "{stderr}");
        for error in ["error[", "error[phase/admission.graph_unmade]"] {
            let told = stderr.matches(error).count();
            assert_eq!(told, usize::from(refused == 1), "{stderr}");
        }
        let second = |line: &str| line.starts_with("--- q concrete ") && line.contains(" `id_q` @");
        assert!(dump.lines().any(second), "{dump}");
    }
}

/// GEN-13: a rejected growing generic instance keeps `dump-typed-bodies`
/// bounded and preserves the ordered `generic.instance_limit` diagnostic.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn dump_typed_bodies_stays_bounded_on_rejected_growing_generic() {
    let root = scratch("dump-growing-generic");
    let source = write(
        &root,
        "nest.hgl",
        concat!(
            "module m\n",
            "const fn nest<T>(x: i64, v: T) -> i64 {\n",
            "    if x <= 0 { return 0 }\n",
            "    return nest<list<T>>(x - 1, [v])\n",
            "}\n",
            "const fn a() -> i64 => nest(3, 1)\n",
        ),
    );
    let checked = hgl(&["check", "--json", &source]);
    assert_eq!(checked.status.code(), Some(1), "{}", text(&checked.stderr));
    let report: serde_json::Value = serde_json::from_slice(&checked.stdout).unwrap();
    let diagnostics = report["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 1, "{report}");
    assert_eq!(diagnostics[0]["category"], "type");
    assert_eq!(diagnostics[0]["code"], "generic.instance_limit");
    assert_eq!(diagnostics[0]["rule"], "GEN-13");

    let dumped = hgl(&["dump-typed-bodies", &source]);
    assert_eq!(dumped.status.code(), Some(1), "{}", text(&dumped.stderr));
    let stdout = text(&dumped.stdout);
    let stderr = text(&dumped.stderr);
    assert!(
        stdout
            .lines()
            .any(|line| line.starts_with("=== module ") && line.ends_with(" m")),
        "{stdout}"
    );
    assert!(stdout.contains("--- m declaration 0 `nest` @"), "{stdout}");
    assert!(stdout.contains("--- m declaration 1 `a` @"), "{stdout}");
    assert!(stdout.contains("=== instances "), "{stdout}");
    assert!(!stdout.contains("--- m concrete "), "{stdout}");
    assert!(stderr.contains("generic.instance_limit"), "{stderr}");
    assert!(stderr.contains("GEN-13"), "{stderr}");
    let line = diagnostics[0]["primary"]["start"]["line"].as_u64().unwrap() + 1;
    let column = diagnostics[0]["primary"]["start"]["character"]
        .as_u64()
        .unwrap()
        + 1;
    let message = diagnostics[0]["message"].as_str().unwrap();
    assert!(
        stderr.contains(&format!("{source}:{line}:{column}")),
        "{stderr}"
    );
    assert!(stderr.contains(message), "{stderr}");
}

/// ERR-12: the dump shows a read a null test proved not null as
/// `Narrowed`, and the read before the test, and a copy of the binding that
/// no test narrowed, as `Local`.
#[test]
fn the_dump_shows_a_narrowed_read() {
    let root = scratch("dump-narrowed");
    write(
        &root,
        "app.hgl",
        concat!(
            "module app\n",
            "fn first(zero: i64?) -> i64? {\n",
            "    if zero != null { return zero }\n",
            "    return zero\n",
            "}\n",
        ),
    );
    let run = hgl(&["dump-typed-bodies", &argument(&root)]);
    assert_eq!(text(&run.stderr), "");
    assert_eq!(run.status.code(), Some(0));
    let dump = text(&run.stdout);
    let first = dump
        .split("--- ")
        .find(|section| section.starts_with("app declaration 0 `first`"))
        .expect("first's section is listed");
    assert_eq!(first.matches("kind: Narrowed(0)").count(), 1, "{first}");
    assert!(first.matches("kind: Local(0)").count() >= 2, "{first}");
}

/// SDOC-9 (#1513): a production dump does not read the documentation
/// examples, as a production build does not, so one that does not parse
/// rejects the test view alone.
#[test]
fn a_production_dump_skips_the_documentation_examples() {
    let root = scratch("dump-examples");
    write(
        &root,
        "app.hgl",
        concat!(
            "module app\n",
            "/** Gives one.\n",
            "\n",
            "Examples:\n",
            "    ```hgl\n",
            "    fn broken( =>\n",
            "    ```\n",
            "*/\n",
            "export const fn one() -> i64 => 1\n",
        ),
    );
    for command in ["dump-typed-bodies", "dump-lowered"] {
        let tests = hgl(&[command, &argument(&root)]);
        let reported = text(&tests.stderr);
        assert_eq!(tests.status.code(), Some(1), "{command}: {reported}");
        assert!(reported.contains("app.hgl:6:"), "{command}: {reported}");

        let production = hgl(&[command, "--production", &argument(&root)]);
        assert_eq!(text(&production.stderr), "", "{command}");
        assert_eq!(production.status.code(), Some(0), "{command}");
    }
}

/// UNIT-14, GEN-2: each instance is labelled with the module in its view.
#[test]
fn concrete_instances_in_the_second_application() {
    let root = scratch("dump-applications");
    write(
        &root,
        "z.hgl",
        "module z\nexport operator o(x: i64) -> i64\nexport const base: i64 = o(3)\n",
    );
    for (name, by) in [("p", 1), ("q", 7)] {
        write(
            &root,
            &format!("{name}.hgl"),
            &format!(
                "application {name}\nuse z::{{o, base}}\nimpl const fn o(x: i64) -> i64 => x * {by}\nconst fn id_{name}<T>(x: T) -> T => x\nfn g() -> i64 => id_{name}(base)\neval g()\n"
            ),
        );
    }
    let result = hgl(&["dump-typed-bodies", &argument(&root)]);
    assert!(result.status.success(), "{}", text(&result.stderr));
    let dump = text(&result.stdout);
    for name in ["p", "q"] {
        assert!(
            dump.lines()
                .any(|line| line.starts_with(&format!("--- {name} concrete "))
                    && line.contains(&format!("`id_{name}`"))),
            "{dump}"
        );
    }
}
