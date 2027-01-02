//! How far the target specializes calls that take a function: the limits on
//! growth along one call chain, on copies per request and pass, and on depth (FN-17).

use std::fmt::Write;

use hgl_parser::Limits;

use super::{Emitted, analysed, emit_under, emit_with};

/// FN-17: one instance fits exactly. The next distinct call crosses the
/// limit, and the last test can still use the first instance.
#[test]
fn callable_total_limit_reports_the_crossing_call() {
    let source = r#"module m
const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => f(value)
const fn identity(x: i64) -> i64 => x
const fn twice(x: i64) -> i64 => x + x
test first { assert apply(identity, 1) == 1 }
test crossing { assert apply(twice, 2) == 4 }
test reused { assert apply(identity, 3) == 3 }
"#;
    let default = hgl_lower::Limits::default();
    let limits = hgl_lower::Limits {
        callable: hgl_lower::instances::CallableLimits {
            total: 7,
            ..default.callable
        },
        ..default
    };
    let emitted = emit_under(
        analysed(&[("m.hgl", source)]),
        &hgl_hgraph::runtime::provides,
        false,
        &limits,
    );
    let expected = "m.hgl:6:24 the hgraph target does not write a function argument to `apply` whose specialization would take the total above 7 copied nodes yet";
    assert_eq!(emitted.reported, [expected]);
    assert_eq!(emitted.blocked("crossing").as_deref(), Some(expected));
    assert_eq!(emitted.blocked("first"), None);
    assert_eq!(emitted.blocked("reused"), None);
}

/// FN-17: the checker accepts the callable arguments. The target must
/// finish when specializing a call keeps wrapping its current argument.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn growing_callable_specializations_are_reported_at_the_call() {
    let cases = [
        (
            "grow",
            "4:34",
            concat!(
                "module m\n",
                "struct Harmless { a: i64 = grow(identity, 2) }\n",
                "const fn grow(f: const fn(i64) -> i64, step: i64) -> i64 =>\n",
                "    if step == 0 { f(1) } else { grow(fn(n) => f(n + 1), step - 1) }\n",
                "const fn identity(value: i64) -> i64 => value\n",
                "test growing { assert Harmless().a == 3 }\n",
                "test independent { assert 2 + 2 == 4 }\n",
            ),
        ),
        (
            "first",
            "5:34",
            concat!(
                "module m\n",
                "const fn first(f: const fn(i64) -> i64, step: i64) -> i64 =>\n",
                "    if step == 0 { f(1) } else { second(fn(n) => f(n + 1), step - 1) }\n",
                "const fn second(f: const fn(i64) -> i64, step: i64) -> i64 =>\n",
                "    if step == 0 { f(1) } else { first(fn(n) => f(n + 1), step - 1) }\n",
                "const fn identity(value: i64) -> i64 => value\n",
                "test growing { assert first(identity, 2) == 3 }\n",
                "test independent { assert 2 + 2 == 4 }\n",
            ),
        ),
    ];
    for (function, at, source) in cases {
        let emitted = emit_on_analysis_stack(source);
        let expected = format!(
            "m.hgl:{at} the hgraph target does not write a function argument to `{function}` with more than 64 deeper specializations on one call chain yet"
        );
        assert_eq!(emitted.reported, std::slice::from_ref(&expected));
        assert_eq!(
            emitted.blocked("growing").as_deref(),
            Some(expected.as_str())
        );
        assert_eq!(emitted.blocked("independent"), None);
    }
}

/// As in `hgl emit`, give nested and synthesized bodies the analyser's
/// stack budget. The libtest worker's default stack is smaller.
fn emit_on_analysis_stack(source: &str) -> Emitted {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(hgl_analyser::stack_size(Limits::default()))
            .spawn_scoped(scope, || {
                emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides)
            })
            .expect("allocate the compiler stack")
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

/// FN-17: reusing `apply` across a chain allows 64 requests for deeper
/// arguments and declines the next. A shorter chain checks key growth.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn callable_growth_limit_counts_requests_on_one_chain() {
    for (wrappers, expected) in [
        (10, None),
        (66, None),
        (
            67,
            Some(
                "m.hgl:68:61 the hgraph target does not write a function argument to `apply` with more than 64 deeper specializations on one call chain yet",
            ),
        ),
    ] {
        let mut source = String::from(concat!(
            "module m\n",
            "const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => f(value)\n",
        ));
        for index in 1..wrappers {
            let next = index + 1;
            writeln!(
                source,
                "const fn w{index}(f: const fn(i64) -> i64, value: i64) -> i64 => apply(fn(n) => w{next}(fn(m) => f(m + 1), n), value)"
            )
            .unwrap();
        }
        writeln!(
            source,
            "const fn w{wrappers}(f: const fn(i64) -> i64, value: i64) -> i64 => apply(fn(n) => f(n + 1), value)\n\
             const fn identity(value: i64) -> i64 => value\n\
             test chain {{ assert w1(identity, 0) == {wrappers} }}"
        )
        .unwrap();
        let emitted = emit_on_analysis_stack(&source);
        assert_eq!(emitted.reported, expected.into_iter().collect::<Vec<_>>());
        assert_eq!(emitted.blocked("chain").as_deref(), expected);
        if wrappers == 10 {
            let module = emitted
                .output
                .files
                .iter()
                .find(|file| file.path == "modules/mod-m.cpp")
                .expect("the accepted wrapper chain is written");
            // Escaping an already serialized child key at every layer
            // makes its spelling, and the names derived from it, grow exponentially.
            assert!(module.text.len() < 128 * 1024);
        }
    }
}

/// FN-17: every occurrence of the same named target costs space in a
/// copied anonymous callback. One more block crosses the exact size limit.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn callable_size_limit_counts_repeated_targets() {
    for (returned, expected) in [
        ("{ f(v1) }", None),
        (
            "{ { f(v1) } }",
            Some(
                "m.hgl:9:12 the hgraph target does not write a function argument to `apply` whose specialization copies more than 200000 nodes yet",
            ),
        ),
    ] {
        let mut source = String::from(concat!(
            "module m\n",
            "const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 {\n",
            "    let v0 = value\n",
            "    let v1 = v0\n",
        ));
        writeln!(source, "    return {returned}\n}}").unwrap();
        source.push_str(concat!(
            "const fn identity(value: i64) -> i64 => value\n",
            "test wide {\n",
            "    assert apply(fn(x) {\n",
        ));
        for index in 1..=19_998 {
            writeln!(source, "        let a{index} = identity(x)").unwrap();
        }
        source.push_str(concat!(
            "        return a19998\n",
            "    }, 3) == 3\n",
            "}\n",
        ));
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.reported, expected.into_iter().collect::<Vec<_>>());
        assert_eq!(emitted.blocked("wide").as_deref(), expected);
    }
}

/// FN-17: a static argument can be copied only if its insertion into the
/// called body stays within the structural nesting limit.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn callable_depth_limit_counts_the_specialized_body() {
    for (returned, expected) in [
        ("{ f(value) }", None),
        (
            "{ { f(value) } }",
            Some(
                "m.hgl:171:62 the hgraph target does not write a function argument to `apply` with a specialized body deeper than 512 nodes yet",
            ),
        ),
    ] {
        let mut source = String::from("module m\n");
        writeln!(
            source,
            "const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => {returned}"
        )
        .unwrap();
        for index in 1..169 {
            let next = index + 1;
            writeln!(
                source,
                "const fn w{index}(f: const fn(i64) -> i64, value: i64) -> i64 => w{next}(fn(n) => f(n + 1), value)"
            )
            .unwrap();
        }
        source.push_str(concat!(
            "const fn w169(f: const fn(i64) -> i64, value: i64) -> i64 => apply(fn(n) => f(n + 1), value)\n",
            "const fn identity(value: i64) -> i64 => value\n",
            "test chain { assert w1(identity, 0) == 169 }\n",
        ));
        let emitted = emit_on_analysis_stack(&source);
        assert_eq!(emitted.reported, expected.into_iter().collect::<Vec<_>>());
        assert_eq!(emitted.blocked("chain").as_deref(), expected);
    }
}

/// FN-17: instancing a wide wrapper would copy the callback into each of
/// its calls. Check the copy budget before creating another such instance.
#[test]
fn callable_size_limit_checks_wide_growth_before_copying() {
    let mut source = String::from(concat!(
        "module m\n",
        "const fn grow(f: const fn(i64) -> i64, step: i64) -> i64 =>\n",
        "    if step == 0 { f(1) } else { grow(fn(n) {\n",
    ));
    for index in 1..=127 {
        writeln!(source, "        let a{index} = f(n)").unwrap();
    }
    source.push_str(concat!(
        "        return a127\n",
        "    }, step - 1) }\n",
        "const fn identity(value: i64) -> i64 => value\n",
        "test growing { assert grow(identity, 2) == 1 }\n",
        "test independent { assert 2 + 2 == 4 }\n",
    ));
    let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
    let expected = "m.hgl:3:34 the hgraph target does not write a function argument to `grow` whose specialization copies more than 200000 nodes yet";
    assert_eq!(emitted.reported, [expected]);
    assert_eq!(emitted.blocked("growing").as_deref(), Some(expected));
    assert_eq!(emitted.blocked("independent"), None);
}
