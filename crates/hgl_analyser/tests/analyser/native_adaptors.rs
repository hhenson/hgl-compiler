//! Services, stage 1c (hgl-compiler#1996): native adaptors, as a module
//! declares one and a part implements it (SVC-30, NATIVE-1 to NATIVE-4).
//!
//! A source with `#!` comments says what is reported of each line, and
//! nothing else is (`common::marked`).

use crate::common;

use common::{check_broken, example_modules, marked};

/// A module that declares channels and their native adaptors.
const DECLARED: &str = r#"module m
export feed heard() -> i64
channel wire(send: i64) -> i64
channel inbound() -> i64
channel batches<T>(send: T) -> dict<str, T>
export native adaptor socket{host: str, port: i64 = 9000} serves wire
native adaptor source serves inbound
native adaptor typed<T> serves batches<T>
native adaptor counts serves batches<i64>
"#;

/// The part that implements them.
const PROVIDER: &str = r#"module m part provider
native adaptor socket{host: str, port: i64 = 9000} serves wire {
    start;
    when;
    stop;
}
native adaptor source serves inbound { start; stop; }
native adaptor typed<U> serves batches<U> { start; when; stop; }
native adaptor counts serves batches<i64> { start; when; stop; }
"#;

/// Checks the module with `more` declared, and the part with `from`
/// written as `to`.
#[track_caller]
fn provided(more: &str, from: &str, to: &str) {
    assert_eq!(PROVIDER.matches(from).count(), 1, "{from}");
    marked(&[
        ("m.hgl", &format!("{DECLARED}{more}")),
        ("provider.hgl", &PROVIDER.replacen(from, to, 1)),
    ]);
}

#[test]
fn a_native_adaptor_and_its_implementation_are_accepted() {
    marked(&[("m.hgl", DECLARED), ("provider.hgl", PROVIDER)]);
}

/// The chapter's part for `socket` of `examples.services.wire`, and its
/// rejections.
#[test]
fn the_chapters_native_adaptor_and_its_rejections() {
    let wire = example_modules()
        .into_iter()
        .find(|sample| sample.text.starts_with("module examples.services.wire\n"))
        .expect("the specification has the module")
        .text;
    let head = "native adaptor socket{host: str, port: i64 = 9000} serves wire";
    let part = |text: &str| format!("module examples.services.wire part provider\n\n{text}\n");
    let accepted = format!("{head} {{\n    start;\n    when;\n    stop;\n}}");
    let check = |more: &str, provider: &str| {
        marked(&[
            ("wire.hgl", &format!("{wire}{more}")),
            ("provider.hgl", &part(provider)),
        ]);
    };
    check("", &accepted);
    // "a graph's body"
    check(
        "",
        &format!("{head} {{}} #! local:phase/adaptor.implementation SVC-30"),
    );
    // "a second interface", and "a service"
    check(
        concat!(
            "native adaptor both serves wire, heard ",
            "#! local:type/adaptor.serves SVC-30; local:type/adaptor.serves SVC-30\n",
            "native adaptor feeder serves heard #! local:type/adaptor.serves SVC-30\n",
        ),
        &accepted,
    );
    // "which no declaration of the module names"
    check(
        "",
        &format!(
            "{accepted}\nnative adaptor absent serves wire {{ start; when; stop; }} \
             #! name/native.missing_declaration NATIVE-2"
        ),
    );
}

/// SVC-30: "`export` on the part's `socket`" rejects. With `export` it is
/// a declaration, whose line ends after its channel.
#[test]
fn an_implementation_is_not_exported() {
    let provider = PROVIDER.replacen("native adaptor source", "export native adaptor source", 1);
    let checked = check_broken(&[("m.hgl", DECLARED), ("provider.hgl", &provider)]);
    assert_ne!(checked.front_end_errors, 0, "{}", checked.report);
}

/// SVC-30 item 3: `start` and `stop` once each, `when` once where the
/// channel has a parameter, and nothing injected.
#[test]
fn an_implementation_lists_each_hook_once() {
    let source = "native adaptor source serves inbound { start; stop; }\n";
    provided(
        "",
        source,
        "native adaptor source serves inbound { start; when; stop; } #! local:phase/adaptor.implementation SVC-30\n",
    );
    provided(
        "",
        source,
        "native adaptor source serves inbound { start; } #! local:phase/adaptor.implementation SVC-30\n",
    );
    provided(
        "",
        source,
        "native adaptor source serves inbound { start; stop; stop; } #! phase/native.duplicate_hook SVC-30\n",
    );
    let counts = "native adaptor counts serves batches<i64> { start; when; stop; }\n";
    provided(
        "",
        counts,
        "native adaptor counts serves batches<i64> { start; stop; } #! local:phase/adaptor.implementation SVC-30\n",
    );
    provided(
        "",
        counts,
        "native adaptor counts serves batches<i64> { start; when; when; stop; } #! phase/native.duplicate_hook SVC-30\n",
    );
    provided(
        "",
        counts,
        concat!(
            "native adaptor counts serves batches<i64> {\n",
            "    inject logger #! local:phase/adaptor.implementation SVC-30\n",
            "    start; when; stop; }\n",
        ),
    );
}

/// SVC-30 item 4: an implementation "completes the declaration of its
/// name whose options and served channel it repeats (NATIVE-2)".
#[test]
fn an_implementation_repeats_its_declaration() {
    let head = "native adaptor source serves inbound {";
    provided(
        "",
        head,
        "native adaptor source{more: i64} serves inbound { #! name/native.signature NATIVE-2\n",
    );
    provided(
        "",
        "native adaptor source serves inbound { start; stop; }",
        "native adaptor source serves wire { start; when; stop; } #! name/native.signature NATIVE-2",
    );
    provided(
        "",
        "native adaptor counts serves batches<i64> {",
        "native adaptor counts serves batches<str> { #! name/native.signature NATIVE-2\n",
    );
    provided(
        "",
        "{ start; when; stop; }\nnative adaptor counts serves batches<i64> { start; when; stop; }\n",
        concat!(
            "{ start; when; stop; }\n",
            "native adaptor counts serves batches<i64> { start; when; stop; }\n",
            "native adaptor counts serves batches<i64> { start; when; stop; } #! name/name.duplicate NATIVE-2\n",
        ),
    );
}

/// SVC-35: a native adaptor with generic parameters pairs them with its
/// channel's as an adaptor does.
#[test]
fn a_native_adaptor_pairs_its_generic_parameters() {
    marked(&[(
        "m.hgl",
        &format!(
            "{DECLARED}{}",
            r#"native adaptor bare serves batches #! local:type/adaptor.generics SVC-35
native adaptor loose<T> serves wire #! local:type/adaptor.generics SVC-35
native adaptor nobody serves missing #! name/name.unknown UNIT-10
native adaptor named serves socket #! local:type/adaptor.serves SVC-10
native adaptor windows serves batches<rolling_window<i64, 2>> #! local:type/channel.type SVC-41
"#
        ),
    )]);
}

/// SVC-10 item 8: a native adaptor is no function either.
#[test]
fn a_native_adaptor_is_not_called() {
    marked(&[(
        "m.hgl",
        &format!(
            "{DECLARED}{}",
            "fn called() -> i64 => source() #! local:type/adaptor.use SVC-10\n"
        ),
    )]);
}
