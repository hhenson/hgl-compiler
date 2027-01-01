//! Calls of `format` as text (`nodes::format`). The driver's
//! `generated::format` compiles and runs a program of them.

use crate::tests::module;

/// FMT-3, FMT-4: a specifier is a constant of the generated code, with the
/// fields it gives, and the text beside its place is written as it is.
#[test]
fn a_specifier_is_read_by_the_compiler() {
    let (text, said) = module(
        "module m
const fn price(x: f64) -> str => format(\"{:>10.2f}|\", x)
const fn clock(x: duration) -> str => format(\"{:%H h %S.3}\", x)
",
    );
    assert_eq!(said, [""; 0]);
    for expected in [
        "::hgl_value_rules::format::format_f64(&mut temp2, temp3, \
         &::hgl_value_rules::format::Spec { \
         align: Some(::hgl_value_rules::format::Align::Right), width: 10, precision: Some(2), \
         kind: ::hgl_value_rules::format::Kind::Fixed, \
         ..::hgl_value_rules::format::Spec::DEFAULT }); temp2.push_str(\"|\"); ",
        "::hgl_value_rules::pattern::format_duration(&mut temp2, temp3, \
         &::hgl_value_rules::format::Spec::DEFAULT, \
         &[::hgl_value_rules::pattern::Part::Hour, \
         ::hgl_value_rules::pattern::Part::Text(\" h \"), \
         ::hgl_value_rules::pattern::Part::Second(\
         ::hgl_value_rules::pattern::Fraction::Millis)]); ",
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

/// EXPR-2, FMT-2: an argument that two places name is evaluated once.
#[test]
fn an_argument_is_evaluated_once() {
    let (text, said) = module(
        "module m
const fn twice(x: i64) -> str => format(\"{a} {a}\", a: x + 1)
",
    );
    assert_eq!(said, [""; 0]);
    assert_eq!(text.matches("hgl_value_rules::add(").count(), 1, "{text}");
    assert_eq!(text.matches("::format_i64(").count(), 2, "{text}");
}

/// FMT-4, FMT-5, FMT-9: what the value rules do not write is named where it
/// stands.
#[test]
fn what_is_not_written_is_named() {
    let (_, said) = module(
        "module m
const fn quoted(x: str) -> str => format(\"{:>10?}\", x)
const fn items(x: list<i64>) -> str => format(\"{}\", x)
const fn now() -> str => format(\"{wall_time}\")
",
    );
    assert_eq!(
        said,
        [
            "2: the specifier `>10?` of the type `str` in `format`",
            "3: the type `list<i64>` in `format`",
            "4: the place `{wall_time}` in `format`",
        ]
    );
}

/// FN-3, FMT-6: two lifted calls of one connection share a node only where
/// they have one pattern, so it is a part of the key.
#[test]
fn the_pattern_tells_two_lifted_calls_apart() {
    let (text, said) = module(
        "module m
fn both(day: date) -> str => format(\"{:%m}\", day) + format(\"{:%Y}\", day)
",
    );
    assert_eq!(said, [""; 0]);
    for key in [r#""format:\"{:%m}\":"#, r#""format:\"{:%Y}\":"#] {
        assert_eq!(text.matches(key).count(), 1, "{key}\n{text}");
    }
}

/// The sharing key of each lifted `format` call of `source`, in the order of the
/// text. All of `source` is written.
fn keys(source: &str) -> Vec<String> {
    let (text, said) = module(source);
    assert_eq!(said, [""; 0]);
    text.split("\"format:")
        .skip(1)
        .map(|rest| rest.split_once("\", ").unwrap().0.to_string())
        .collect()
}

/// FN-3, FMT-2: nor do two calls share one where the same two connections fill
/// each other's places.
#[test]
fn the_places_tell_two_lifted_calls_apart() {
    let keys = keys(
        "module m
fn both(a: date, b: date) -> str =>
    format(\"{x} {y}\", x: a, y: b) + format(\"{x} {y}\", y: a, x: b)
",
    );
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert_ne!(keys[0], keys[1]);
}

/// FN-3, FMT-6: nor where constants of two types have the same bits. The key is
/// one for two constants of one type, whose values the engine compares.
#[test]
fn the_types_of_constants_tell_two_lifted_calls_apart() {
    let keys = keys(
        "module m
fn whole(span: duration) -> str => format(\"{} {}\", span, 0)
fn real(span: duration) -> str => format(\"{} {}\", span, 0.0)
fn truth(span: duration) -> str => format(\"{} {}\", span, false)
fn micro(span: duration) -> str => format(\"{} {}\", span, 0us)
fn other(span: duration) -> str => format(\"{} {}\", span, 1)
",
    );
    assert_eq!(keys.len(), 5, "{keys:?}");
    for (index, key) in keys[..4].iter().enumerate() {
        assert!(!keys[..index].contains(key), "{keys:?}");
    }
    assert_eq!(keys[0], keys[4]);
}

/// EXPR-18. Append after the right operand is complete, without concatenating
/// another copy of the growing prefix.
#[test]
fn a_text_loop_grows_one_buffer() {
    let (text, said) = module(
        r#"module m
const fn listed(n: i64) -> str {
    var text = ""
    for i in 0..<n { text += "x" }
    return text
}
"#,
    );
    assert!(said.is_empty(), "{said:?}");
    assert!(text.contains("text.push_str(&temp0)"), "{text}");
    assert!(!text.contains(".concat()"));
}

/// EXPR-3, EXPR-18. A text variable without appends keeps shared reads
/// even when another variable in the same loop grows.
#[test]
fn only_append_targets_need_text_buffers() {
    let (text, said) = module(
        r#"module m
const fn repeated(source: str, n: i64) -> str {
    var held = source
    var text = ""
    for i in 0..<n {
        if held != "" { text += "x" }
    }
    return text
}
"#,
    );
    assert!(said.is_empty(), "{said:?}");
    assert!(
        text.contains("let mut held: ::hgl_engine::types::Str"),
        "{text}"
    );
    assert!(text.contains("held.clone()"), "{text}");
    assert!(text.contains("text.push_str(&temp0)"), "{text}");
}
