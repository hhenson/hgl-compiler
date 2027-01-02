//! Services, stage 1c (hgl-compiler#1996): the `bind` of an application
//! and of a test (SVC-3b, SVC-11, SVC-20, SVC-44, TST-1). What two of
//! them serve is admission's (hgl-compiler#1997).
//!
//! A source with `#!` comments says what is reported of each line, and
//! nothing else is (`common::marked`).

use crate::common;

use common::{Checked, check, example_modules, marked};

use hgl_analyser::hir::{Bind, ExprKind, Stmt};
use hgl_analyser::{
    Argument, Constant, ConstantValue, Program, Scalar, ServiceInstances, Type, analyse,
};
use hgl_diagnostics::Diagnostics;
use hgl_source::SourceMap;

/// No findings.
const NONE: [&str; 0] = [];

/// The module whose adaptors are bound.
const MARKET: &str = r#"module market
export feed ticks() -> i64
export subscribe quotes(symbol: str) -> i64
export subscribe latest<T>(key: str) -> T
channel wire(send: i64) -> i64
fn quiet<R>(x: i64) -> R { when valid(x) { } }
export adaptor fix serves ticks { ticks = wire(1) }
export adaptor paced{every: duration, name: str = "a"} serves ticks { ticks = quiet<i64>(1) }
export native adaptor socket{host: str, port: i64 = 9000} serves wire
export adaptor store<T>{limit: i64 = 3} serves latest<T> { latest = quiet<dict<str, T>>(limit) }
export adaptor kept<T>{first: T} serves latest<T> { latest = quiet<dict<str, T>>(1) }
export adaptor ordered<T> serves latest<T> requires T == i64 || T == str { latest = quiet<dict<str, T>>(1) }
adaptor hidden serves ticks { ticks = 1 }
export const fn port_of(name: str) -> i64 => 9
export const HOST: str = "h"
export fn strategy() -> i64 => ticks()
"#;

/// Checks an application over [`MARKET`] with the statements `binds`.
#[track_caller]
fn application(binds: &str) -> Checked {
    marked(&[
        ("market.hgl", MARKET),
        (
            "live.hgl",
            &format!(
                "application market.live\nuse market as market\n{binds}run market::strategy()\n"
            ),
        ),
    ])
}

/// The `bind`s of module `path`, typed.
fn binds<'a>(checked: &'a Checked, path: &str) -> Vec<&'a Bind> {
    let module = checked.program.module(path).expect("the module exists");
    module
        .bind_bodies
        .iter()
        .flatten()
        .map(|body| match body.statements.as_slice() {
            [Stmt::Bind(bind)] => &**bind,
            other => panic!("a bind is one statement, not {other:?}"),
        })
        .collect()
}

/// SVC-11 items 1 and 4, SVC-20 and SVC-44: what an application's `bind`
/// writes, each value of it typed.
#[test]
fn an_application_binds_adaptors() {
    let checked = application(
        r#"const PLACE: str = "venue.b"
bind market::fix
bind{max_pending: 10_000, max_status_pending: 50} market::socket{host: market::HOST, port: market::port_of("a") + 1}
bind market::fix at PLACE
bind market::paced{every: 1s} at "a"
"#,
    );
    let binds = binds(&checked, "market.live");
    assert_eq!(binds.len(), 4);
    assert!(binds.iter().all(|bind| !bind.generic));
    assert!(binds[0].path.is_none() && binds[2].path.is_some());
    assert!(binds[1].max_pending.is_some() && binds[1].max_status_pending.is_some());
    let ExprKind::Call { arguments, .. } = &binds[1].call.kind else {
        panic!("the adaptor applied to its options");
    };
    assert_eq!(arguments.len(), 2);
}

/// The chapter's application over `examples.market`, and those of its
/// rejections that the source shows.
#[test]
fn the_chapters_rejections_after_an_application() {
    application(
        r#"bind market::fix
bind market::socket{port: 9876} #! type/argument.missing FN-18
bind market::fix{host: "h"} #! name/argument.unknown EXPR-2
bind market::quotes #! local:type/bind.adaptor SVC-11
"#,
    );
    marked(&[
        (
            "market.hgl",
            &format!(
                "{MARKET}{}",
                r#"fn priced() -> i64 => quotes{host: "h"}("ABC") #! name/argument.unknown EXPR-2
bind fix #! phase/application.statement SVC-11
"#
            ),
        ),
        (
            "live.hgl",
            r#"application market.live
use market as market
bind market::fix #! phase/application.statement SVC-11
fn late() -> i64 => 1
run market::strategy()
bind market::fix #! phase/application.statement SVC-11
"#,
        ),
    ]);
}

/// SVC-11 item 9: the adaptor is named as any declaration is.
#[test]
fn a_bind_names_an_adaptor() {
    application(
        r#"bind nothing #! name/name.unknown UNIT-10
bind market::nothing #! name/import.unknown_name UNIT-2
bind market::hidden #! module/import.private UNIT-2
bind market::strategy #! local:type/bind.adaptor SVC-11
bind elsewhere::fix #! name/alias.unknown UNIT-2
"#,
    );
}

/// SVC-11 item 4: each option once, of its type, and a value code
/// expression.
#[test]
fn an_adaptors_options_are_value_code() {
    application(
        r#"bind market::paced{every: 5} #! type/type.mismatch EXPR-5
bind market::paced{every: 1s, every: 2s} #! name/argument.duplicate EXPR-2
bind market::paced{every: 1s, path: "a"} #! name/argument.unknown EXPR-2
bind market::socket{host: "h", port: market::strategy()} #! function-kind/call.role UNIT-14
"#,
    );
}

/// SVC-3 and SVC-11 item 1: the path after `at` is a compile-time `str`.
#[test]
fn a_binds_path_is_a_constant() {
    application(
        r#"const fn named() -> str => "a"
bind market::fix at 5 #! type/type.mismatch EXPR-5
bind market::fix at named() #! local:phase/service.path SVC-3
"#,
    );
}

/// SVC-20 and SVC-44: each bound is an `i64` more than zero, on a native
/// adaptor alone, and `bind` has no other option.
#[test]
fn a_bound_is_of_a_native_adaptors_queue() {
    application(
        r#"bind{max_pending: 0} market::socket{host: "h"} #! local:type/bind.bound SVC-20
bind{max_status_pending: -1} market::socket{host: "h"} #! local:type/bind.bound SVC-44
bind{max_pending: "8"} market::socket{host: "h"} #! type/type.mismatch EXPR-5
bind{max_pending: 8} market::fix #! local:type/bind.bound SVC-20
bind{max_status_pending: 8} market::fix #! local:type/bind.bound SVC-44
bind{max_burst: 8} market::socket{host: "h"} #! name/argument.unknown SVC-20
bind{max_pending: 8, max_pending: 9} market::socket{host: "h"} #! name/argument.duplicate EXPR-2
"#,
    );
}

/// SVC-3b items 4 and 8: a generic adaptor is bound for every
/// instantiation, or for the one its arguments give, which is checked
/// where the `bind` is written.
#[test]
fn a_generic_adaptor_is_bound_open_or_with_arguments() {
    let checked = application(
        r#"bind market::store
bind market::store<f64>{limit: 5} at "f"
bind market::kept<str>{first: "a"}
bind market::ordered<str> at "s"
"#,
    );
    let generic: Vec<bool> = binds(&checked, "market.live")
        .iter()
        .map(|bind| bind.generic)
        .collect();
    assert_eq!(generic, [true, false, false, false]);
    application(
        r#"bind market::store{limt: 5} #! name/argument.unknown SVC-11
bind market::store{limit: "a"} #! type/type.mismatch EXPR-5
bind market::kept #! type/argument.missing SVC-11
bind market::kept<str>{first: 1} #! type/type.mismatch EXPR-5
bind market::ordered<f64> #! constraint/requires.unmet GEN-3
bind market::store<f64, i64> #! type/generic.argument_count GEN-8
bind market::fix<i64> #! type/generic.argument_count GEN-8
"#,
    );
}

/// SVC-41, SVC-42 item 5 and TYPE-16: each instantiation is tested
/// wherever a `bind` gives its arguments, a native adaptor's too, and
/// reported at the `bind`.
#[test]
fn an_instantiation_a_bind_gives_is_tested() {
    marked(&[
        (
            "m.hgl",
            r#"module m
export subscribe keyed<K>(symbol: K) -> i64
export channel batches<T>() -> dict<str, T>
fn quiet<R>(x: i64) -> R { when valid(x) { } }
export adaptor keying<K> serves keyed<K> { keyed = quiet<dict<K, i64>>(1) }
export adaptor stub<T> serves batches<T> { batches = quiet<dict<str, T>>(1) }
export native adaptor source<T> serves batches<T>
export feed changes<T>() -> delta<atomic<T>>
export adaptor changing<T> serves changes<T> { changes = quiet(1) }
"#,
        ),
        (
            "live.hgl",
            r#"application live
use m as m
fn strategy() -> i64 => 1
bind m::keying<str>
bind m::source<str>
bind m::keying<f64> #! type/key.unstable SVC-42
bind m::stub<rolling_window<i64, 3>> #! local:type/channel.type SVC-41
bind m::source<rolling_window<i64, 3>> #! local:type/channel.type SVC-41
bind m::changing<Type> #! shape/delta.unsupported_shape TYPE-16
run strategy()
"#,
        ),
    ]);
}

/// An application named `name` whose one `bind` leaves out the arguments of
/// `adaptor`, a generic adaptor of the module `m`.
fn app_binds_open(name: &str, adaptor: &str) -> String {
    format!(
        "application {name}\nuse m as m\nfn strategy() -> i64 => 1\n\
         bind m::{adaptor}\nrun strategy()\n"
    )
}

/// An application whose one `bind` leaves out the arguments of `adaptor`, a
/// generic adaptor of the module `m`.
fn binds_open(adaptor: &str) -> String {
    app_binds_open("live", adaptor)
}

/// The one `bind` of `application` with `arguments`, where it is admitted.
fn applied_in(
    program: &Program,
    application: &str,
    arguments: &[Argument],
    sink: &mut Diagnostics,
) -> Option<Bind> {
    let index = (program.modules.iter())
        .position(|module| module.path == application)
        .expect("the application exists");
    program.applied_bind(index, 0, arguments, sink)
}

/// The one `bind` of [`binds_open`] with `arguments`, where it is admitted.
fn applied(program: &Program, arguments: &[Argument], sink: &mut Diagnostics) -> Option<Bind> {
    applied_in(program, "live", arguments, sink)
}

/// The type `scalar` and the constant `number`, as generic arguments.
fn type_and_number(scalar: Scalar, number: i64) -> [Argument; 2] {
    let constant = Constant {
        text: number.to_string(),
        value: ConstantValue::Int(number),
    };
    [
        Argument::Type(Type::Scalar(scalar)),
        Argument::Constant(constant),
    ]
}

/// The code of each report.
fn codes(diagnostics: &Diagnostics) -> Vec<&str> {
    (diagnostics.as_slice().iter())
        .map(|report| report.code.as_str())
        .collect()
}

/// SVC-35, SVC-42 and ERR-9: what an open `bind` does not admit is
/// refused each time it is asked, into a sink that has the report too, and
/// is told once.
#[test]
fn an_open_bind_refuses_the_same_arguments_each_time() {
    let module = r#"module m
export subscribe keyed<K>(symbol: K) -> i64
fn quiet<R>(x: i64) -> R { when valid(x) { } }
export adaptor keying<K> serves keyed<K> { keyed = quiet<dict<K, i64>>(1) }
"#;
    let checked = marked(&[("m.hgl", module), ("live.hgl", &binds_open("keying"))]);
    let float = [Argument::Type(Type::Scalar(Scalar::F64))];
    let mut sink = Diagnostics::new();
    for ask in 1..=2 {
        let bind = applied(&checked.program, &float, &mut sink);
        assert!(bind.is_none(), "ask {ask}");
        assert_eq!(codes(&sink), ["key.unstable"], "ask {ask}");
    }
}

/// Adaptors whose body instances reject on-site (`bad`, `requires.unmet`) and
/// off-site (`reserved`, `name.reserved` at `unused<Type>`), each also carrying
/// a repeated channel call (`channel.call`, SVC-13).
const REJECTED_ADAPTORS: &str = r#"module m
export feed numbers<T, const K: i64>() -> T
channel wire(send: i64) -> i64
fn quiet<R>(x: i64) -> R { when valid(x) { } }
@suppress_warning("requires.unused")
const fn need_add<U>() -> i64 requires add_(U, U) -> U => 1
const fn mid<V>() -> i64 => need_add<V>()
const fn unused<Type>() -> i64 => 1
export adaptor bad<T, const K: i64> serves numbers<T, K> {
    for i in 0..<K { let got = wire(i) }
    let checked = mid<T>()
    numbers = quiet(checked + K)
}
export adaptor reserved<T, const K: i64> serves numbers<T, K> {
    for i in 0..<K { let got = wire(i) }
    let checked = unused<T>()
    numbers = quiet(checked + K)
}
"#;

/// SVC-35, GEN-7, TYPE-18, SVC-13 and ERR-9: an adaptor whose body an instance
/// rejects is not asked for its channel calls, each time it is checked, into a
/// sink that has the report too — whether the report points at the `bind` or
/// elsewhere (TYPE-18). Without the check of its body they are told.
#[test]
fn a_rejected_adaptor_instance_ends_its_check_each_time() {
    for (adaptor, expected, at_bind) in [
        ("bad", "requires.unmet", true),
        ("reserved", "name.reserved", false),
    ] {
        let checked = marked(&[
            ("m.hgl", REJECTED_ADAPTORS),
            ("live.hgl", &binds_open(adaptor)),
        ]);
        let program = &checked.program;
        let mut sink = Diagnostics::new();
        let bind = applied(program, &type_and_number(Scalar::Bool, 2), &mut sink)
            .expect("the bind is admitted");
        assert!(sink.is_empty(), "{adaptor}: {sink:?}");
        for check in 1..=2 {
            program.check_adaptor_instance(&bind, true, &mut sink);
            assert_eq!(
                codes(&sink),
                [expected],
                "{adaptor}, check {check}: {sink:?}"
            );
            assert_eq!(
                sink.as_slice()[0].primary == bind.call.at,
                at_bind,
                "{adaptor}, check {check}: {sink:?}"
            );
        }
        let mut channels = Diagnostics::new();
        program.check_adaptor_instance(&bind, false, &mut channels);
        assert_eq!(
            codes(&channels),
            ["channel.call"],
            "{adaptor}: {channels:?}"
        );
    }
}

/// SVC-35, GEN-7, TYPE-18, SVC-13 and ERR-9: two distinct `bind`s to an
/// adaptor whose instance rejects at a generic parameter outside the `bind`
/// both end their check in one sink, in either order, without treating the
/// first `bind`'s report as a declaration error of the callee.
#[test]
fn two_binds_to_an_off_site_rejected_adaptor_both_end_in_one_sink() {
    let first = app_binds_open("first", "reserved");
    let second = app_binds_open("second", "reserved");
    let checked = marked(&[
        ("m.hgl", REJECTED_ADAPTORS),
        ("first.hgl", &first),
        ("second.hgl", &second),
    ]);
    let program = &checked.program;
    let args = type_and_number(Scalar::Bool, 2);
    for order in [["first", "second"], ["second", "first"]] {
        let mut sink = Diagnostics::new();
        let binds: Vec<_> = order
            .into_iter()
            .map(|app| applied_in(program, app, &args, &mut sink).expect("the bind is admitted"))
            .collect();
        assert!(sink.is_empty(), "{order:?}: {sink:?}");
        for round in 1..=2 {
            for (step, bind) in binds.iter().enumerate() {
                program.check_adaptor_instance(bind, true, &mut sink);
                let expected = if round == 1 && step == 0 {
                    vec!["name.reserved"]
                } else {
                    vec!["name.reserved", "name.reserved"]
                };
                assert_eq!(
                    codes(&sink),
                    expected,
                    "{order:?}, round {round}, step {step}: {sink:?}"
                );
            }
        }
        for (app, bind) in order.into_iter().zip(&binds) {
            let mut channels = Diagnostics::new();
            program.check_adaptor_instance(bind, false, &mut channels);
            assert_eq!(codes(&channels), ["channel.call"], "{app}: {channels:?}");
        }
    }
}

/// CTRL-6, GEN-7p, ERR-9: two instances of one open `bind` that repeat the
/// same `switch` label are one report, which names both, however often each is
/// checked.
#[test]
fn two_instances_of_one_bind_share_the_report_of_a_repeated_label() {
    let module = r#"module m
export feed numbers<T, const K: i64>() -> T
fn quiet<R>(x: i64) -> R { when valid(x) { } }
const fn placed<V, const Key: i64>(route: i64) -> i64 {
    switch route {
        case Key: return 1
        case 0: return 2
        default: return 3
    }
}
export adaptor labelled<T, const K: i64> serves numbers<T, K> {
    let got = placed<T, K>(0)
    numbers = quiet(got + K)
}
"#;
    let checked = marked(&[("m.hgl", module), ("live.hgl", &binds_open("labelled"))]);
    let program = &checked.program;
    let mut sink = Diagnostics::new();
    for (check, scalar, named) in [
        (1, Scalar::I64, 1),
        (2, Scalar::Str, 2),
        (3, Scalar::I64, 2),
        (4, Scalar::Str, 2),
    ] {
        let bind =
            applied(program, &type_and_number(scalar, 0), &mut sink).expect("the bind is admitted");
        program.check_adaptor_instance(&bind, true, &mut sink);
        assert_eq!(
            codes(&sink),
            ["switch.duplicate_label"],
            "check {check}: {sink:?}"
        );
        let instances = (sink.as_slice()[0].notes.iter())
            .filter(|note| note.starts_with("this call makes the instance `"))
            .count();
        assert_eq!(instances, named, "check {check}: {sink:?}");
    }
}

/// GEN-13a, GEN-7, ERR-9: an adaptor that its declaration rejects, with a
/// parameter of no kind, is not read again for a `bind`, each time it is
/// checked into the sink that has the declaration's reports — whether that
/// error is a plain type mismatch or an independent call inside the body that
/// names an instance. A sink without them has the instance's.
#[test]
fn an_adaptor_its_declaration_rejects_is_not_read_for_a_bind() {
    let given = [Scalar::I64, Scalar::Bool].map(|scalar| Argument::Type(Type::Scalar(scalar)));
    let unmet = |diagnostics: &Diagnostics| {
        (codes(diagnostics).iter())
            .filter(|code| **code == "requires.unmet")
            .count()
    };
    let live = binds_open("bad");
    for (name, line, expected_code) in [
        ("mismatch", "let wrong: str = 1", "type.mismatch"),
        (
            "instance",
            "let dup = placed<i64, 0>(0)",
            "switch.duplicate_label",
        ),
    ] {
        let module = format!(
            r#"module m
export feed numbers<N, T>() -> T
fn quiet<R>(x: i64) -> R {{ when valid(x) {{ }} }}
@suppress_warning("requires.unused")
const fn need_add<U>() -> i64 requires add_(U, U) -> U => 1
const fn mid<V>() -> i64 => need_add<V>()
const fn placed<V, const Key: i64>(route: i64) -> i64 {{
    switch route {{
        case Key: return 1
        case 0: return 2
        default: return 3
    }}
}}
export adaptor bad<N, T> serves numbers<N, T> {{
    {line}
    let checked = mid<T>()
    numbers = quiet(checked)
}}
"#
        );
        let files = [("m.hgl", module.as_str()), ("live.hgl", live.as_str())];
        let mut declared = Diagnostics::new();
        let parsed = common::files_with_core(&mut SourceMap::new(), &files, &mut declared);
        let program = analyse(&parsed, &mut declared);
        let mut sink = Diagnostics::new();
        let bind = applied(&program, &given, &mut sink).expect("the bind is admitted");
        assert!(
            codes(&declared).contains(&expected_code),
            "{name}: {declared:?}"
        );
        assert_eq!(unmet(&declared), 0, "{name}: {declared:?}");
        for check in 1..=2 {
            program.check_adaptor_instance(&bind, true, &mut declared);
            assert_eq!(unmet(&declared), 0, "{name}, check {check}: {declared:?}");
        }
        program.check_adaptor_instance(&bind, true, &mut sink);
        assert_eq!(unmet(&sink), 1, "{name}: {sink:?}");
    }
}

/// SVC-35, GEN-7, ERR-9 (#6023): a roots-only adaptor walk into a fresh sink
/// (as admission runs via `check_adaptor_instances`) still follows a settled
/// two-hop failing call reached by a reread adaptor body, while whole-program
/// analysis reports that settled call once at its call site.
#[test]
fn a_roots_only_adaptor_reread_still_reports_a_settled_two_hop_failure() {
    let module = r#"module m
export feed numbers<const P: str>() -> str
fn quiet<R>(x: str) -> R { when valid(x) { } }
const fn leaf<const K: i64>(x: i64) -> i64 {
    switch x {
        case K: return 1
        case 0: return 2
        default: return 3
    }
}
const fn mid<const K: i64>(x: i64) -> i64 => leaf<K>(x)
export adaptor reread<const P: str> serves numbers<P> {
    numbers = quiet(format(P, 1) + format("{}", mid<0>(0)))
}
"#;
    let live = binds_open("reread");
    let files = [("m.hgl", module), ("live.hgl", live.as_str())];
    let mut declared = Diagnostics::new();
    let parsed = common::files_with_core(&mut SourceMap::new(), &files, &mut declared);
    let program = analyse(&parsed, &mut declared);
    assert_eq!(codes(&declared), ["switch.duplicate_label"], "{declared:?}");

    let pattern = [Argument::Constant(Constant {
        text: "\"{}\"".to_string(),
        value: ConstantValue::Str("{}".to_string()),
    })];
    let mut sink = Diagnostics::new();
    let bind = applied(&program, &pattern, &mut sink).expect("the bind is admitted");
    program.check_adaptor_instances(&[&bind.call], &mut sink);
    assert_eq!(codes(&sink), ["switch.duplicate_label"], "{sink:?}");

    program.check_adaptor_instance(&bind, true, &mut declared);
    assert_eq!(codes(&declared), ["switch.duplicate_label"], "{declared:?}");
}

/// SVC-3b items 7 and 8, GEN-7r: what an interface asks of an operator is
/// not asked of the adaptor's parameters where it is declared, and is asked
/// of the arguments a `bind` writes, whether or not anything calls it.
#[test]
fn a_bind_meets_what_a_served_interface_asks_of_an_operator() {
    marked(&[
        (
            "m.hgl",
            r#"module m
export feed first<T>() -> T
export feed sums<T>() -> T requires add_(T, T) -> T
fn quiet<R>(x: i64) -> R { when valid(x) { } }
export adaptor both<T> serves first<T>, sums<T> {
    first = quiet(1)
    sums = quiet(1)
}
"#,
        ),
        (
            "live.hgl",
            r#"application live
use m as m
fn strategy() -> i64 => m::first<i64>()
bind m::both<i64>
bind m::both<bool> #! constraint/requires.unmet GEN-3
run strategy()
"#,
        ),
    ]);
}

/// SVC-11 items 2 and 9 and TST-1: a test binds for its own runs, an
/// adaptor it declares among them.
#[test]
fn a_test_binds_its_own_adaptor() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
feed ticks() -> i64
adaptor steady{level: i64} serves ticks { ticks = level }
fn read() -> i64 => ticks()
test one {
    adaptor own{level: i64 = 2} serves ticks { ticks = level }
    const fn chosen() -> i64 => 3
    bind own{level: chosen()}
    bind steady{level: 1} at "far"
    assert eval read() == [3]
}
test two {
    bind own #! name/name.unknown UNIT-10
    bind steady #! type/argument.missing FN-18
    assert eval read() == [3]
}
"#,
    )]);
    let module = checked.program.module("m").expect("the module exists");
    let tests: Vec<Option<usize>> = module.binds.iter().map(|bind| bind.test).collect();
    assert_eq!(tests, [Some(0), Some(0), Some(1), Some(1)]);
}

/// The two modules of the chapter whose tests bind an adaptor.
#[test]
fn the_chapters_tests_bind_their_adaptors() {
    for name in ["examples.services.desk", "examples.services.wire"] {
        let module = example_modules()
            .into_iter()
            .find(|sample| sample.text.starts_with(&format!("module {name}\n")))
            .expect("the specification has the module");
        let checked = marked(&[("m.hgl", &module.text)]);
        assert!(!binds(&checked, name).is_empty(), "{name}");
    }
}

/// SVC-11 item 3: in a function's body `bind` is an ordinary name.
#[test]
fn bind_is_a_name_in_a_function() {
    let checked = check(&[(
        "m.hgl",
        "module m\nconst fn bind(at: i64) -> i64 => at\nconst fn one() -> i64 => bind(1)\n",
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-14, RUN-6: only a preceding explicit injection supplies the option.
#[test]
fn an_application_bind_reads_the_injected_configuration() {
    application(
        r#"inject run_config
bind market::socket{host: if run_config.start == null { "a" } else { "b" }, port: 9876}
"#,
    );
    application(
        r#"bind market::socket{host: if run_config.start == null { "a" } else { "b" }} #! name/name.unknown UNIT-10
"#,
    );
    application(
        r#"bind market::socket{host: if run_config.start == null { "a" } else { "b" }} #! name/name.used_before_declaration UNIT-6
inject run_config
"#,
    );
}
