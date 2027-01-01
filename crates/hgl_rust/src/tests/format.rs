//! Calls of `format` as text (`nodes::format`). The driver's
//! `generated::format` compiles and runs a program of them.

use crate::tests::{module, written};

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

/// FMT-4, FMT-5: what the value rules do not write is named where it stands.
#[test]
fn what_is_not_written_is_named() {
    let (_, said) = module(
        "module m
const fn quoted(x: str) -> str => format(\"{:>10?}\", x)
const fn moved(x: zoned_datetime) -> str => format(\"{}\", x.year)
const fn told(x: tenor) -> str => format(\"{}\", x)
",
    );
    assert_eq!(
        said,
        [
            "2: the specifier `>10?` of the type `str` in `format`",
            // A zoned time has no Rust form yet, so its function is left out. A tenor is written.
            "3: the parameter type `zoned_datetime` of `moved`",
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
    keys_in(&text)
}

/// The same of the generated `text`.
fn keys_in(text: &str) -> Vec<String> {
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

/// FMT-5, OPS-4: a part is written by the conversion that its own type selects, from
/// where it lies.
#[test]
fn a_value_of_parts_is_written_part_by_part() {
    let (text, said) = module(
        r#"module m
enum Side { buy, sell }
struct Lot { size: i64 }
impl const fn convert(value: Lot) -> str => "lot"
const fn sides(x: list<Side?>) -> str => format("{}", x)
const fn lots(x: dict<str, Lot>) -> str => convert<str>(x)
"#,
    );
    assert_eq!(said, [""; 0]);
    for expected in [
        "for (temp4, temp5) in temp3.iter().enumerate() { \
         if temp4 > 0 { temp2.push_str(\", \"); } \
         match temp5 { Some(temp5) => { temp2.push_str([\"buy\", \"sell\"][temp5.index() as usize]); } \
         None => { temp2.push_str(\"null\"); } } } temp2.push_str(\"]\"); } ",
        "if temp3.is_empty() { temp2.push_str(\"{:}\"); } else { temp2.push_str(\"{\"); \
         for (temp4, (temp5, temp6)) in temp3.iter().enumerate() { \
         if temp4 > 0 { temp2.push_str(\", \"); } ",
        "temp2.push_str(\": \"); ",
        "temp2.push_str(&crate::convert(temp6.clone())?); ",
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

/// FN-20, FMT-5, OPS-4, ERR-17.3: a false `expect` of the conversion of a part fails at
/// the call that asks for the text.
#[test]
fn a_false_expect_of_the_text_of_a_part_has_the_place_of_the_call() {
    let (text, said) = module(
        r#"module m
struct Lot { size: i64 }
impl const fn convert(value: Lot) -> str
    expect value.size > 0 raises "numeric.out_of_range"
{ return "lot" }
const fn placed(x: Lot) -> str => format("{}", x)
const fn listed(x: list<Lot>) -> str => convert<str>(x)
"#,
    );
    assert_eq!(said, [""; 0]);
    for line in [6, 7] {
        let expected = format!(".clone()).map_err(|fault| fault.called_at(crate::at({line})))?); ");
        assert!(text.contains(&expected), "{expected}\n{text}");
    }
    assert_eq!(text.matches("called_at").count(), 2, "{text}");
}

/// OPS-7, OPS-8, ERR-5, ERR-17: a conversion that fails does so where its result is read.
#[test]
fn a_failed_conversion_has_the_line_of_its_read() {
    let (text, said) = module(
        r#"module m
const fn read(text: str) -> i64 {
    let found: result<i64, error> = convert<i64>(text)
    return found
}
"#,
    );
    assert_eq!(said, [""; 0]);
    for expected in [
        ".map_err(|fault| crate::failed(fault, crate::at(3)))",
        ".taken(crate::at(4))?",
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

/// FN-3, FMT-6: two structs with fields of the same types have each its own text.
#[test]
fn the_types_of_connections_tell_two_lifted_calls_apart() {
    let keys = keys(
        "module m
struct One { value: f64 }
struct Two { value: f64 }
impl const fn convert(value: One) -> str => \"one\"
impl const fn convert(value: Two) -> str => \"two\"
fn one(x: One) -> str => format(\"{}\", x)
fn two(x: Two) -> str => format(\"{}\", x)
",
    );
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert_ne!(keys[0], keys[1]);
}

/// Two structs of one name, lists and tuples of them, and a node with a late argument. The
/// driver's `generated` builds and runs the same files.
const A: &str = include_str!("../../../hgl_rust_driver/tests/goldens/shared_names/a.hgl");
const B: &str = include_str!("../../../hgl_rust_driver/tests/goldens/shared_names/b.hgl");
const M: &str = include_str!("../../../hgl_rust_driver/tests/goldens/shared_names/m.hgl");
const LATE: &str = include_str!("../../../hgl_rust_driver/tests/goldens/shared_names/late.hgl");

/// FN-3, FMT-6: nor do two structs of one name share a node where a list or a tuple
/// holds them, as the key has the module of each.
#[test]
fn the_modules_of_held_types_tell_two_lifted_calls_apart() {
    let (output, said) = written(&[("a.hgl", A), ("b.hgl", B), ("m.hgl", M)]);
    assert_eq!(said, [""; 0]);
    let text: String = output.files.iter().map(|file| file.text.as_str()).collect();
    let keys = keys_in(&text);
    assert_eq!(keys.len(), 4, "{keys:?}");
    for pair in keys.chunks(2) {
        assert!(pair[0].contains("a::Item"), "{pair:?}");
        assert_eq!(pair[0].replace("a::Item", "b::Item"), pair[1]);
    }
}

/// FN-3, FMT-6, #5776: a list of members that is a setting is kept as their positions, which
/// two enums of one name can share. The key has the module of each.
#[test]
fn the_modules_of_listed_enums_tell_two_lifted_calls_apart() {
    let side = |module: &str, members: &str, first: &str| {
        format!(
            "module {module}
enum Side {{ {members} }}
export fn labelled(span: duration) -> str {{
    let labels: list<Side> = [Side.{first}]
    return format(\"{{}} {{}}\", span, labels)
}}
"
        )
    };
    let left = side("left", "buy, sell", "buy");
    let right = side("right", "sell, buy", "sell");
    let (output, said) = written(&[("left.hgl", &*left), ("right.hgl", &*right)]);
    assert_eq!(said, [""; 0]);
    let text: String = output.files.iter().map(|file| file.text.as_str()).collect();
    let keys = keys_in(&text);
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert!(keys[0].contains("left::Side"), "{keys:?}");
    assert_eq!(keys[0].replace("left::Side", "right::Side"), keys[1]);
}

/// END-4, EXPR-2: the arguments of a call take a `temp` each, and the last of six can still
/// ask whether the result was invalidated.
#[test]
fn a_late_argument_asks_whether_the_result_is_cleared() {
    let (text, said) = module(LATE);
    assert_eq!(said, [""; 0]);
    let (_, last) = text.split_once("let temp7: i64 = ").unwrap();
    assert!(last.contains("if _cleared.get()"), "{text}");
    assert!(!text.contains("temp7.get()"), "{text}");
}

/// OUT-1, OUT-2, DBG-2: `write` in value code, and as a node where a graph calls it. A
/// `debug_print` of a set is one too.
#[test]
fn a_line_is_written_where_it_is_called() {
    let (text, said) = module(
        r#"module m
const fn now(text: str) { write(text, .err) }
fn later(text: str) { write(text, flush: true) }
fn names(held: set<str>) { debug_print("{}", held) }
"#,
    );
    assert_eq!(said, [""; 0]);
    for expected in [
        "let temp4: ::hgl_engine::types::Member = \
         ::hgl_engine::types::Member::new(1, \"Stream.err\"); let temp5: bool = false; \
         ::hgl_value_rules::output::write(&temp3, if temp4.index() == 0 { ",
        "out.write(::hgl_value_rules::output::write(&p0, if settings.p1 { ",
        "Settings0 { p1: true, p2: true, ",
        "held.members().collect::<::hgl_engine::collections::Members<::hgl_engine::types::Str>>()",
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

/// FMT-6, FMT-8, DBG-2, GEN-5: a graph's `format` and `debug_print` over scalars are
/// core's own candidates, and nothing that they reach is left out.
#[test]
fn a_graph_calls_cores_candidates() {
    let (output, said) = crate::tests::written(&[(
        "m.hgl",
        r#"module m
fn quoted(bid: f64, ask: f64) -> str =>
    format{require_valid: false, not_valid: "none"}("{engine_time:%S} {*} {ask:.1f}", bid, ask: ask)
fn printed(value: i64) -> i64 {
    debug_print{sample: 2}("value {}", value)
    return value
}
"#,
    )]);
    assert_eq!(said, [""; 0]);
    let text: String = output.files.iter().map(|file| file.text.as_str()).collect();
    for expected in [
        "const STARTS: bool = true;",
        "let cycle_now = temp2.now();",
        "::from(\"sample is below 1\")",
        "::hgl_value_rules::output::write(&p0, ",
        "wiring.value_call::<Node_",
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

/// EXPR-2, FN-3: a text that is worked out as the graph is built keeps its turn in the
/// call, for a graph, a node and a lifted function.
#[test]
fn built_texts_keep_the_order_written() {
    let (text, said) = module(
        r#"module m
const fn logged(text: str) -> str {
    write(text)
    return text
}
fn graph(x: i64, const left: str, const right: str) -> i64 => x
const fn joined(x: i64, left: str, right: str) -> str => left + right
fn calls(x: i64) -> i64 => graph(x, right: logged("R"), left: logged("L"))
fn lifts(x: i64) -> str => joined(x, right: logged("R"), left: logged("L"))
"#,
    );
    assert_eq!(said, [""; 0]);
    for function in ["fn calls(", "fn lifts("] {
        let (_, body) = text.split_once(function).unwrap();
        let (right, left) = (
            body.find("let default_arg_2 = ").unwrap(),
            body.find("let default_arg_1 = ").unwrap(),
        );
        assert!(right < left, "{function}\n{text}");
    }
}

/// FMT-9: only a text that asks for the time of its cycle reads it. Its name in the
/// pattern asks for nothing.
#[test]
fn a_text_without_the_time_reads_none() {
    let (output, said) = crate::tests::written(&[(
        "m.hgl",
        r#"module m
fn named(span: duration) -> str => format("cycle_now {}", span)
fn plain(x: i64) -> str => format("cycle_now {}", x)
"#,
    )]);
    assert_eq!(said, [""; 0]);
    for file in &output.files {
        assert!(!file.text.contains("let cycle_now"), "{}", file.text);
    }
}

/// OPS-3, OPS-6, OPS-8: core's outcome of a comparison has the name of its member, and a
/// `bytes` its own row.
#[test]
fn other_conversions_to_text_keep_their_forms() {
    let (text, said) = module(
        r#"module m
const fn outcome() -> str => format("{}", CmpResult.greater)
const fn decoded(data: bytes) -> str => convert<str>(data, invalid: .fail)
"#,
    );
    assert_eq!(said, [""; 0]);
    for expected in [
        r#"["less", "equivalent", "greater", "unordered"][temp3 as usize]"#,
        "hgl_value_rules::bytes::decode_utf8(&value)",
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

/// FMT-5, EXPR-8, EXPR-9: every character around the parts comes from core's bodies.
#[test]
fn the_spelling_of_each_form_is_cores() {
    let (text, said) = module(
        r#"module m
const fn members(x: set<i64>) -> str => format("{}", x)
const fn none(x: tuple<>) -> str => format("{}", x)
const fn one(x: tuple<i64>) -> str => format("{}", x)
const fn two(x: tuple<i64, bool>) -> str => format("{}", x)
"#,
    );
    assert_eq!(said, [""; 0]);
    for expected in [
        r#"if temp3.is_empty() { temp2.push_str("{,}"); } else { temp2.push_str("{"); "#,
        r#"temp2.push_str(if temp3.len() == 1 { ",}" } else { "}" }); "#,
        r#"temp2.push_str("()"); "#,
        r#"temp2.push_str(",)"); "#,
        r#"temp2.push_str(", "); "#,
        r#"temp2.push_str(")"); "#,
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

/// DBG-2, DBG-3, UNIT-11: core's `debug_print` cannot call a `convert` of the program's, so
/// it is refused at its call. A `write` of the text is not.
#[test]
fn a_line_of_a_type_of_the_programs_is_refused_at_its_call() {
    let (_, said) = module(
        r#"module m
struct Lot { size: i64 }
impl const fn convert(value: Lot) -> str => "lot"
const fn value(x: Lot) { debug_print("{}", x) }
fn graph(book: dict<str, Lot>) { debug_print("{}", book) }
fn written(book: dict<str, Lot>) { write(format("{}", book)) }
"#,
    );
    let refused = "a core specialization that calls back into the program";
    assert_eq!(said, [format!("4: {refused}"), format!("5: {refused}")]);
}
