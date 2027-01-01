//! The hgraph target against FN-20's `expect` lines (#1332): each is
//! written as a guard where its declaration checks it, an instance of a
//! generic declaration's with its arguments in place (GEN-2, GEN-7,
//! FN-8, FN-17, #1871). The SDK cases run them (`hgl_cli`'s
//! `expect_guards`).

use super::input::read_bundled_program;
use super::{Emitted, emit_analysed, emit_with};

/// [`emit_with`] for a runtime library that defines every native: what
/// is checked here is the guards, and not which natives are provided.
fn emit(files: &[(&str, &str)]) -> Emitted {
    emit_with(files, &|_| true)
}

/// [`emit`] for a program the checks reject: their errors, each as
/// `file:line:column message`, and what the target makes of the program all
/// the same. No driver asks a target for one.
fn emit_rejected(files: &[(&str, &str)]) -> (Vec<String>, Emitted) {
    let (sources, program, diagnostics) = read_bundled_program(files);
    let faults = diagnostics
        .as_slice()
        .iter()
        .filter(|report| report.severity == hgl_diagnostics::Severity::Error)
        .map(|report| {
            let source = sources.file(report.primary.file);
            let place = source.line_col(report.primary.span.start);
            format!("{}:{place} {}", source.name(), report.message)
        })
        .collect();
    let emitted = emit_analysed((sources, program, diagnostics), &|_| true, false);
    (faults, emitted)
}

/// The module's unit, as the target wrote it.
fn unit(emitted: &Emitted) -> &str {
    &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-expects.cpp")
        .expect("the module's unit is written")
        .text
}

/// The text of `unit` from the first `from` to the first `to` after it.
fn between<'u>(unit: &'u str, from: &str, to: &str) -> &'u str {
    let start = unit.find(from).unwrap_or_else(|| panic!("no `{from}`"));
    let end = unit[start..]
        .find(to)
        .unwrap_or_else(|| panic!("no `{to}` after `{from}`"));
    &unit[start..start + end]
}

/// FN-20: a value function, a node, a graph and a source with a line
/// are written, and a test that reaches one is not blocked. So is an
/// instance of a generic function with a line, and a test that reaches
/// one (GEN-2, #1871).
#[test]
fn a_declaration_with_an_expect_line_is_written() {
    let emitted = emit(&[(
        "demo.expects.hgl",
        concat!(
            "module demo.expects\n",
            "errors { \"order.floor\" }\n",
            "const fn rounded{places: i64 = 2}(value: i64) -> i64\n",
            "    expect places >= 0 raises \"numeric.out_of_range\"\n",
            "=> value\n",
            "fn floored(price: f64, floor: f64) -> f64\n",
            "    expect floor >= 0.0 raises \"order.floor\"\n",
            "{\n",
            "    when modified(price) { return price }\n",
            "}\n",
            "fn wired(price: f64, const n: i64) -> f64\n",
            "    expect n > 0 raises \"order.floor\"\n",
            "=> floored(price, 1.0)\n",
            "fn counted(const limit: i64) -> i64\n",
            "    expect limit > 0 raises \"order.floor\"\n",
            "{\n",
            "    yield 1us: limit\n",
            "}\n",
            "const fn same<T>(value: T) -> T\n",
            "    requires T in {i64, f64}\n",
            "    expect value == value raises \"order.floor\"\n",
            "=> value\n",
            "const fn plain(value: i64) -> i64 => value + 1\n",
            "test written {\n",
            "    assert plain(1) == 2\n",
            "}\n",
            "test reaches_a_line {\n",
            "    assert rounded(1) == 1\n",
            "    assert eval wired(price: [1.0], n: 1) == [1.0]\n",
            "    assert eval counted(limit: 1) == [_, 1]\n",
            "}\n",
            "test reaches_an_instance {\n",
            "    assert same(1) == 1\n",
            "}\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("written"), None);
    assert_eq!(emitted.blocked("reaches_a_line"), None);
    assert_eq!(emitted.blocked("reaches_an_instance"), None);

    let unit = unit(&emitted);
    // An instance's, with the candidate of `==` it selects (GEN-7).
    let same = between(unit, "the instance `i64`", "return value_hgl;");
    assert!(
        same.contains(
            "if (!(::hglrt::eq__i64_i64_f64_f64(value_hgl, value_hgl, 0.0, 0.0)))\n\
             \x20       {\n\
             \x20           ::hglrt::fail(\"order.floor\", \"expect value == value\");"
        ),
        "{same}"
    );
    // A value function's, at the top of its body.
    let rounded = between(unit, "rounded_hgl(", "return value_hgl;");
    assert!(
        rounded.contains("::hglrt::fail(\"numeric.out_of_range\", \"expect places >= 0\");"),
        "{rounded}"
    );
    // A graph's, at the top of `compose`, before the wiring.
    let wired = between(unit, "compose(", "w_::floored_hgl(");
    assert!(
        wired.contains("::hglrt::fail(\"order.floor\", \"expect n > 0\");"),
        "{wired}"
    );
    // A source's, in `start`, before its body is made.
    let counted = between(unit, "static void start(", "kept_.frame_.emplace(");
    assert!(
        counted.contains("::hglrt::fail(\"order.floor\", \"expect limit > 0\");"),
        "{counted}"
    );
}

/// FN-20: a value function that gives `result<U, error>` "gives the
/// error as its own failure instead, an `err(...)`".
#[test]
fn a_result_function_returns_the_error() {
    let emitted = emit(&[(
        "demo.expects.hgl",
        concat!(
            "module demo.expects\n",
            "const fn stepped(step: i64) -> result<i64, error>\n",
            "    expect step > 0 raises \"numeric.out_of_range\"\n",
            "{\n",
            "    return ok(step)\n",
            "}\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert!(unit(&emitted).contains(
        "return ::std::unexpected(::hglrt::make_error(\"expect step > 0\", \
         ::std::string{\"numeric.out_of_range\"}));"
    ));
}

/// FN-20, TIME-4: in a node, a line that reads no input is checked in
/// `start`; one that reads an input in `eval`, before the first `when`,
/// where each input it reads is valid. The node's validity counts the
/// line by what it reads: `price`, which only the handler and the third
/// line require together with `floor`, is not the node's to require.
#[test]
fn a_node_checks_its_lines_where_they_read() {
    let emitted = emit(&[(
        "demo.expects.hgl",
        concat!(
            "module demo.expects\n",
            "errors { \"order.floor\", \"order.price\" }\n",
            "fn clipped(price: f64, floor: f64, const scale: f64 = 1.0) -> f64\n",
            "    expect scale > 0.0 raises \"numeric.out_of_range\"\n",
            "    expect floor >= 0.0 raises \"order.floor\"\n",
            "    expect price >= 0.0 raises \"order.price\"\n",
            "{\n",
            "    when modified(price) {\n",
            "        if price < floor { return floor * scale }\n",
            "        return price * scale\n",
            "    }\n",
            "}\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = unit(&emitted);
    let start = between(unit, "static void start(", "static void eval(");
    assert!(
        start.contains("::hglrt::fail(\"numeric.out_of_range\", \"expect scale > 0.0\");"),
        "{start}"
    );
    let eval = between(unit, "static void eval(", "// when, line 8");
    assert!(
        eval.contains(
            "::hgraph::In<\"price\", ::hgraph::TS<::hgraph::Float>, \
             ::hgraph::InputValidity::Unchecked> price_hgl"
        ),
        "{eval}"
    );
    let floor = eval.find("if (::hglrt::fn_valid(floor_hgl))").expect(eval);
    let price = eval.find("if (::hglrt::fn_valid(price_hgl))").expect(eval);
    assert!(floor < price, "{eval}");
    assert!(eval.contains("::hglrt::fail(\"order.floor\", \"expect floor >= 0.0\");"));
    assert!(eval.contains("::hglrt::fail(\"order.price\", \"expect price >= 0.0\");"));
    // The handler tests what the node no longer requires.
    let handler = between(unit, "// when, line 8", "return;");
    assert!(
        handler.contains("::hglrt::fn_valid(price_hgl) && ::hglrt::fn_valid(floor_hgl)"),
        "{handler}"
    );
}

/// The guards an instance writes: the text of `unit` from the comment
/// of `declaration`'s instance `instance` to the end of its first guard.
fn guard_of<'u>(unit: &'u str, declaration: &str, instance: &str) -> &'u str {
    let from = format!("// {declaration}");
    let start = unit
        .match_indices(&from)
        .map(|(at, _)| at)
        .find(|at| {
            unit[*at..]
                .lines()
                .next()
                .is_some_and(|line| line.contains(instance))
        })
        .unwrap_or_else(|| panic!("no instance `{instance}` of `{declaration}`"));
    let end = unit[start..].find("::hglrt::fail(").expect("a guard");
    let close = unit[start + end..].find('\n').expect("a line");
    &unit[start..start + end + close]
}

/// FN-20, GEN-2: each instance writes its declaration's lines with its
/// arguments in place: the candidate a membership selects for it and a
/// requirement's answer (GEN-7, GEN-16), a generic value's constant
/// (GEN-13), a requirement with no arrow read with the instance's types
/// (GEN-7), in a value function, a node, a graph and a source, and an
/// instance written for its function parameter, a capture among its
/// parameters (FN-17), or for its pack, the pack's entries each one
/// (FN-8).
#[test]
fn an_instance_writes_its_lines() {
    let emitted = emit(&[(
        "demo.expects.hgl",
        concat!(
            "module demo.expects\n",
            "errors { \"order.floor\" }\n",
            "const fn positive<T>(value: T, zero: T) -> T\n",
            "    requires T in {i64, f64}\n",
            "    expect value > zero raises \"order.floor\"\n",
            "=> value\n",
            "const fn above<T>(value: T, zero: T) -> T\n",
            "    requires gt_(T, T) -> bool\n",
            "    expect value > zero raises \"order.floor\"\n",
            "=> value\n",
            "const fn summed<T>(value: T, zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "    expect value + zero == value raises \"order.floor\"\n",
            "=> value\n",
            "const fn under<const N: i64>(value: i64) -> i64\n",
            "    expect value < N raises \"order.floor\"\n",
            "=> value\n",
            "fn floored<T>(price: T, floor: T) -> T\n",
            "    requires T in {i64, f64}\n",
            "    expect floor <= price raises \"order.floor\"\n",
            "{\n",
            "    when modified(price) { return price }\n",
            "}\n",
            "fn scaled<T>(price: T, const n: T, const zero: T) -> T\n",
            "    requires T in {i64, f64}\n",
            "    expect n > zero raises \"order.floor\"\n",
            "=> price\n",
            "fn counted<T>(const limit: T, const zero: T) -> T\n",
            "    requires T in {i64, f64}\n",
            "    expect limit > zero raises \"order.floor\"\n",
            "{\n",
            "    yield 1us: limit\n",
            "}\n",
            "const fn applied(f: const fn(i64) -> i64, x: i64) -> i64\n",
            "    expect f(x) > 0 raises \"order.floor\"\n",
            "=> f(x)\n",
            "const fn firsts(first: i64, rest: ...i64) -> i64\n",
            "    expect {\n",
            "        let held = first\n",
            "        held > 0\n",
            "    } raises \"order.floor\"\n",
            "=> first\n",
            "const fn inc(x: i64) -> i64 => x + 1\n",
            "const fn applied_by(n: i64, k: i64) -> i64 => applied(fn(x) => x + k, n)\n",
            "test reaches_each {\n",
            "    assert positive(1, 0) == 1\n",
            "    assert positive(1.5, 0.0) == 1.5\n",
            "    assert above(2, 0) == 2\n",
            "    assert summed(2, 0) == 2\n",
            "    assert under<3>(2) == 2\n",
            "    assert eval floored(price: [2], floor: [1]) == [2]\n",
            "    assert eval scaled(price: [1.0], n: 2.0, zero: 0.0) == [1.0]\n",
            "    assert eval counted(limit: 2, zero: 0) == [_, 2]\n",
            "    assert applied(inc, 1) == 2\n",
            "    assert applied_by(1, 2) == 3\n",
            "    assert firsts(4, 1, 2) == 4\n",
            "}\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("reaches_each"), None);
    let unit = unit(&emitted);
    let greater = "::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d117_";
    for (declaration, instance, condition, message) in [
        (
            "positive",
            "`i64`",
            format!("{greater}::of_i64_hgl(value_hgl, zero_hgl)"),
            "expect value > zero",
        ),
        (
            "positive",
            "`f64`",
            format!("{greater}::of_f64_hgl(value_hgl, zero_hgl)"),
            "expect value > zero",
        ),
        (
            "above",
            "`i64`",
            format!("{greater}::of_i64_hgl(value_hgl, zero_hgl)"),
            "expect value > zero",
        ),
        (
            "summed",
            "`i64`",
            "::hglrt::eq__i64_i64_f64_f64(::hglrt::add__i64_i64(value_hgl, zero_hgl), value_hgl, \
             0.0, 0.0)"
                .to_string(),
            "expect value + zero == value",
        ),
        (
            "under",
            "`3`",
            "::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d113_::of_i64_hgl(value_hgl, 3)"
                .to_string(),
            "expect value < N",
        ),
        (
            "floored",
            "`i64`",
            "::hgl::core_hgl::m_::c_::i_::le_1_1T_1T_1hgl_d115_::of_i64_hgl(floor_hgl, price_hgl)"
                .to_string(),
            "expect floor <= price",
        ),
        (
            "scaled",
            "`f64`",
            format!("{greater}::of_f64_hgl(n_hgl, zero_hgl)"),
            "expect n > zero",
        ),
        (
            "counted",
            "`i64`",
            format!("{greater}::of_i64_hgl(limit_hgl.value(), zero_hgl.value())"),
            "expect limit > zero",
        ),
        (
            "applied",
            "`function_0__demo_expects__inc_",
            format!("{greater}::of_i64_hgl(::hgl::demo_hgl::expects_hgl::m_::inc_hgl(x_hgl), 0)"),
            "expect f(x) > 0",
        ),
        (
            "applied",
            "`function_0__anonymous",
            format!("{greater}::of_i64_hgl(anonymous_00_(x_hgl, fn_capture_0_0_hgl), 0)"),
            "expect f(x) > 0",
        ),
    ] {
        let guard = guard_of(unit, declaration, instance);
        assert!(
            guard.contains(&format!("if (!({condition}))")),
            "{declaration} {instance}: {guard}"
        );
        assert!(
            guard.ends_with(&format!("::hglrt::fail(\"order.floor\", \"{message}\");")),
            "{declaration} {instance}: {guard}"
        );
    }
    // FN-8: the pack's entries are parameters of their own, and the
    // condition's own binding follows them.
    let firsts = guard_of(unit, "firsts", "arguments");
    assert!(
        firsts.contains(
            "::hgraph::Int first_hgl, [[maybe_unused]] ::hgraph::Int pack_1_0_hgl, \
             [[maybe_unused]] ::hgraph::Int pack_1_1_hgl)"
        ),
        "{firsts}"
    );
    assert!(
        firsts.contains("const ::hgraph::Int held_hgl = first_hgl;"),
        "{firsts}"
    );
    // A node's line that reads its inputs is checked where they are valid.
    let floored = guard_of(unit, "floored", "`i64`");
    assert!(
        floored.contains("if (::hglrt::fn_valid(price_hgl) && ::hglrt::fn_valid(floor_hgl))"),
        "{floored}"
    );
}

/// FN-20, GEN-7: "In the instance the call is of the type its selected
/// candidate gives." A line that, read so, selects no candidate, `==`
/// of a `Total` and a `Money`, is reported at each call outside every
/// instance that makes it, through a relay too (GEN-7p), and the
/// instance is declined, so no line is left unchecked. The calls are a
/// line's of a function that is not generic: the checks follow them as they
/// follow a body's (#1882, #1915).
#[test]
fn a_line_that_does_not_read_in_an_instance_is_declined() {
    let (faults, emitted) = emit_rejected(&[(
        "demo.expects.hgl",
        concat!(
            "module demo.expects\n",
            "errors { \"order.floor\" }\n",
            "struct Money {\n",
            "    cents: i64\n",
            "}\n",
            "struct Total {\n",
            "    cents: i64\n",
            "}\n",
            "impl const fn add_(lhs: Money, rhs: Money) -> Total => Total(cents: lhs.cents + rhs.cents)\n",
            "const fn summed<T>(value: T, zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "    expect value + zero == value raises \"order.floor\"\n",
            "=> value\n",
            "const fn relayed<T>(value: T, zero: T) -> T\n",
            "    requires add_(T, T)\n",
            "=> summed(value, zero)\n",
            "const fn direct(x: Money) -> Money\n",
            "    expect summed(x, x).cents >= 0 raises \"order.floor\"\n",
            "=> x\n",
            "const fn relay(x: Money) -> Money\n",
            "    expect relayed(x, x).cents >= 0 raises \"order.floor\"\n",
            "=> x\n",
            "test reaches_it {\n",
            "    assert direct(Money(cents: 1)).cents == 1\n",
            "}\n",
            "test relays_it {\n",
            "    assert relay(Money(cents: 1)).cents == 1\n",
            "}\n",
        ),
    )]);
    let declined = "demo.expects.hgl:12:5 the hgraph target does not write an `expect` line that \
                    does not read in its instance of a generic declaration yet";
    // GEN-7p: the checks tell it at each call outside every instance that
    // makes it.
    let fault = "`==` takes no `Total` and `Money` to give `bool`";
    assert_eq!(
        faults,
        [
            format!("demo.expects.hgl:18:12 {fault}"),
            format!("demo.expects.hgl:21:12 {fault}"),
        ]
    );
    assert!(
        emitted.reported.iter().any(|report| report == declined),
        "{:?}",
        emitted.reported
    );
    assert_eq!(emitted.blocked("reaches_it").as_deref(), Some(declined));
    assert_eq!(emitted.blocked("relays_it").as_deref(), Some(declined));
}

/// FN-20, GEN-7: an instance reads its lines again with its own types
/// and inputs, whatever its body reads: a pack's entry and a pack given
/// on (FN-8, FN-19), a pattern that depends on a generic argument
/// (FMT-3), and a generic `result<U, E>` whose E is `error`, which
/// returns the line's error (ERR-5). A pack's entry is one name in the
/// signature and in the lines, though a line binds the name the entry
/// would otherwise take.
#[test]
fn an_instance_reads_its_lines_with_its_inputs() {
    let emitted = emit(&[(
        "demo.expects.hgl",
        concat!(
            "module demo.expects\n",
            "errors { \"order.floor\" }\n",
            "const fn total(items: ...i64) -> i64 => 3\n",
            "const fn read_rest(first: i64, rest: ...i64) -> i64\n",
            "    expect rest[0] > 0 raises \"order.floor\"\n",
            "=> first\n",
            "const fn forward_rest(first: i64, rest: ...i64) -> i64\n",
            "    expect total(...rest) > 0 raises \"order.floor\"\n",
            "=> first\n",
            "const fn shown<T>(value: T) -> T\n",
            "    requires T in {i64, f64}\n",
            "    expect format(\"{}\", value) != \"\" raises \"order.floor\"\n",
            "=> value\n",
            "const fn patterned<const FMT: str>(x: i64) -> i64\n",
            "    expect format(FMT, x) != \"\" raises \"order.floor\"\n",
            "=> x\n",
            "const fn guarded<E>(value: i64, failure: E) -> result<i64, E>\n",
            "    expect value > 0 raises \"order.floor\"\n",
            "=> ok(value)\n",
            "const fn pack_named(first: i64, rest: ...i64) -> i64\n",
            "    expect {\n",
            "        let pack_1_0 = first\n",
            "        rest[0] + pack_1_0 > 0\n",
            "    } raises \"order.floor\"\n",
            "=> first\n",
            "test reaches_each {\n",
            "    assert read_rest(1, 2, 3) == 1\n",
            "    assert forward_rest(1, 2, 3) == 1\n",
            "    assert shown(1) == 1\n",
            "    assert shown(1.5) == 1.5\n",
            "    assert patterned<\"{}\">(1) == 1\n",
            "    assert is_ok(guarded(1, error(message: \"x\")))\n",
            "    assert pack_named(1, 2) == 1\n",
            "}\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("reaches_each"), None);
    let unit = unit(&emitted);
    let greater = "::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d117_::of_i64_hgl";
    let read = guard_of(unit, "read_rest", "arguments");
    assert!(
        read.contains(&format!("if (!({greater}(pack_1_0_hgl, 0)))")),
        "{read}"
    );
    let forward = guard_of(unit, "forward_rest", "arguments");
    assert!(
        forward
            .contains("::of_1arguments_10_10_1_1i64_10_11_1_1i64_1hgl(pack_1_0_hgl, pack_1_1_hgl)"),
        "{forward}"
    );
    for (instance, convert) in [("`i64`", "convert_i64"), ("`f64`", "convert_f64")] {
        let shown = guard_of(unit, "shown", instance);
        assert!(
            shown.contains(&format!(
                "::hglrt::{convert}<::hglrt::str>(format_argument_00_)"
            )),
            "{shown}"
        );
    }
    let patterned = guard_of(unit, "patterned", "`");
    assert!(
        patterned.contains("::hglrt::convert_i64<::hglrt::str>(format_argument_00_)"),
        "{patterned}"
    );
    let start = unit
        .find("the instance `error`")
        .expect("the instance of `guarded`");
    let guarded = between(&unit[start..], "// expect", "}\n");
    assert!(
        guarded.contains(
            "return ::std::unexpected(::hglrt::make_error(\"expect value > 0\", \
             ::std::string{\"order.floor\"}));"
        ),
        "{guarded}"
    );
    // The entry `pack_1_0` is `pack_1_0_` in both, beside the line's own
    // `pack_1_0`.
    let named = guard_of(unit, "pack_named", "arguments");
    assert!(
        named.contains("::hgraph::Int pack_11_10_1_1hgl)")
            && named.contains("::hglrt::add__i64_i64(pack_11_10_1_1hgl, pack_1_0_hgl)"),
        "{named}"
    );
}

/// FN-20, GEN-7: what an instance decides of its lines is judged there.
/// A generic `result<U, E>` whose E is `str` takes no `expect`
/// (`result.propagation_type`), and two labels a generic value gives
/// one value are `switch.duplicate_label` (CTRL-6, GEN-13), each at the
/// call that makes the instance (GEN-7p), which is declined. The analyser's
/// `expectations` tests read the same program.
#[test]
fn an_instance_judges_its_lines() {
    let (faults, emitted) = emit_rejected(&[(
        "demo.expects.hgl",
        include_str!("../../../hgl_analyser/tests/analyser/fixtures/demo.expects_judged.hgl"),
    )]);
    let declined = |line| {
        format!(
            "demo.expects.hgl:{line}:5 the hgraph target does not write an `expect` line that \
             does not read in its instance of a generic declaration yet"
        )
    };
    assert_eq!(
        faults,
        [
            "demo.expects.hgl:17:18 `guarded` gives `result<i64, str>`, whose failure is `str`, \
             and an `expect` raises an `error`",
            "demo.expects.hgl:20:12 this label has the value of an earlier one",
        ]
    );
    assert_eq!(
        emitted.blocked("bad_result").as_deref(),
        Some(declined(4).as_str())
    );
    assert_eq!(
        emitted.blocked("bad_labels").as_deref(),
        Some(declined(7).as_str())
    );
}

/// FN-20, FN-17: a node's line that calls a function argument reads
/// the inputs the argument captures, hidden among the instance's
/// parameters. It is checked in `eval`, where they are valid, and not
/// as the node starts.
#[test]
fn a_line_reads_the_inputs_its_function_argument_captures() {
    let emitted = emit(&[(
        "demo.expects.hgl",
        concat!(
            "module demo.expects\n",
            "errors { \"order.floor\" }\n",
            "fn checked(f: const fn(i64) -> i64, tick: i64) -> i64\n",
            "    expect f(0) > 0 raises \"order.floor\"\n",
            "{\n",
            "    when modified(tick) { return tick }\n",
            "}\n",
            "fn biased(tick: i64, bias: i64) -> i64 => checked(fn(x) => x + bias, tick)\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = unit(&emitted);
    let eval = between(unit, "static void eval(", "if (::hglrt::fn_valid(tick_hgl)");
    assert!(
        eval.contains(
            "// expect, line 4 (FN-20)\n        if (::hglrt::fn_valid(fn_capture_0_0_hgl))"
        ),
        "{eval}"
    );
    assert!(eval.contains("::hglrt::fail(\"order.floor\""), "{eval}");
    let start = between(unit, "static void start(", "static void eval(");
    assert!(!start.contains("expect"), "{start}");
}

/// FN-20, FN-19: a line's block may hold statements whose value is
/// discarded, a loop over a pack's keys (whose passes have no value)
/// and a call that gives no result, also as an `if`'s branch (CTRL-10)
/// or in the body of a function the line calls (FN-14); each instance
/// writes the line.
#[test]
fn a_line_may_discard_a_statement() {
    let emitted = emit(&[(
        "demo.expects.hgl",
        concat!(
            "module demo.expects\n",
            "errors { \"order.floor\" }\n",
            "const fn noted(x: i64) {}\n",
            "const fn keyed<...Ts>(first: i64, items: ...Ts) -> i64\n",
            "    expect {\n",
            "        var n = 0\n",
            "        for k in arg_keys(Ts) { n += 1 }\n",
            "        n > 0\n",
            "    } raises \"order.floor\"\n",
            "=> first\n",
            "const fn logged<T>(first: T, zero: T) -> T\n",
            "    requires T in {i64, f64}\n",
            "    expect {\n",
            "        noted(1)\n",
            "        first > zero\n",
            "    } raises \"order.floor\"\n",
            "=> first\n",
            "const fn branched<T>(first: T, zero: T) -> T\n",
            "    requires T in {i64, f64}\n",
            "    expect {\n",
            "        if first > zero { noted(1) }\n",
            "        first > zero\n",
            "    } raises \"order.floor\"\n",
            "=> first\n",
            "const fn applied(f: const fn(i64) -> i64, x: i64) -> i64\n",
            "    expect f(x) > 0 raises \"order.floor\"\n",
            "=> x\n",
            "test each_once {\n",
            "    assert keyed(1, 2, 3.0) == 1\n",
            "    assert logged(1, 0) == 1\n",
            "    assert branched(1, 0) == 1\n",
            "    assert applied(fn(x: i64) -> i64 {\n",
            "        noted(x)\n",
            "        return x\n",
            "    }, 1) == 1\n",
            "}\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = unit(&emitted);
    let keyed = between(unit, "// keyed<...Ts>", "}  // namespace i_::keyed_hgl");
    // One pass of the loop for each of the instance's two entries.
    assert_eq!(
        keyed
            .matches("n_hgl = ::hglrt::add__i64_i64(n_hgl, 1);")
            .count(),
        2,
        "{keyed}"
    );
    assert!(keyed.contains("::hglrt::fail(\"order.floor\""), "{keyed}");
    let logged = guard_of(unit, "logged", "`i64`");
    assert!(
        logged.contains("::hgl::demo_hgl::expects_hgl::m_::noted_hgl(1);"),
        "{logged}"
    );
    // CTRL-10: a discarded `if` discards its branch's value.
    let branched = guard_of(unit, "branched", "`i64`");
    assert!(
        branched.contains("::hgl::demo_hgl::expects_hgl::m_::noted_hgl(1);"),
        "{branched}"
    );
    // FN-14: an anonymous body's own statement is discarded too.
    let applied = guard_of(unit, "applied", "anonymous");
    assert!(
        applied.contains("::hglrt::fail(\"order.floor\""),
        "{applied}"
    );
}

/// FN-20, FMT-3: a `const` parameter that only a line reads as its
/// pattern is a compile-time input, each call's own: two patterns at
/// one type are written each with its text, and one a relay gives on.
#[test]
fn a_pattern_only_a_line_reads_is_constant() {
    let emitted = emit(&[(
        "demo.expects.hgl",
        concat!(
            "module demo.expects\n",
            "errors { \"order.floor\" }\n",
            "const fn shown<T>(const p: str, x: T) -> T\n",
            "    expect format(p, x) != \"\" raises \"order.floor\"\n",
            "=> x\n",
            "const fn relayed<T>(const p: str, x: T) -> T => shown(p, x)\n",
            "test two_patterns {\n",
            "    assert shown(\"{}\", 1) == 1\n",
            "    assert shown(\"<{}>\", 2) == 2\n",
            "    assert relayed(\"[{}]\", 3) == 3\n",
            "}\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = unit(&emitted);
    // `{}`, `<{}>` and `[{}]`: the text before each value.
    for opened in [
        "",
        "format_text_03_.append(\"<\", 1); ",
        "format_text_03_.append(\"[\", 1); ",
    ] {
        let written = format!("::hglrt::str format_text_03_; {opened}format_text_03_ += ");
        assert!(unit.contains(&written), "{written}\n{unit}");
    }
    assert_eq!(
        unit.matches("// shown<T>(const p: str, x: T) -> T").count(),
        3,
        "{unit}"
    );
}

/// FN-20, FN-12, FN-19: a node's line reads a pack's entry as it reads
/// an input, its payload, by index, by spread and in a loop: a window's
/// entry is its `list` of values, admitted as the window it is.
#[test]
fn a_nodes_line_reads_a_packs_entry_as_its_value() {
    let emitted = emit(&[(
        "demo.expects.hgl",
        concat!(
            "module demo.expects\n",
            "errors { \"order.floor\" }\n",
            "const fn filled(xs: list<i64>) -> bool => true\n",
            "fn collect(reading: i64) -> rolling_window<i64, 3, 2> {\n",
            "    when { return reading }\n",
            "}\n",
            "fn windowed<...Ts>(tick: i64, items: ...Ts) -> i64\n",
            "    expect filled(items[0]) raises \"order.floor\"\n",
            "{\n",
            "    when modified(tick) { return tick }\n",
            "}\n",
            "fn spread<...Ts>(tick: i64, items: ...Ts) -> i64\n",
            "    expect filled(...items) raises \"order.floor\"\n",
            "{\n",
            "    when modified(tick) { return tick }\n",
            "}\n",
            "fn looped(tick: i64, items: ...rolling_window<i64, 3, 2>) -> i64\n",
            "    expect {\n",
            "        var n = 0\n",
            "        for v in items { if filled(v) { n += 1 } }\n",
            "        n > 0\n",
            "    } raises \"order.floor\"\n",
            "{\n",
            "    when modified(tick) { return tick }\n",
            "}\n",
            "fn made(tick: i64, x: i64) -> i64 => windowed(tick, collect(x))\n",
            "fn made_spread(tick: i64, x: i64) -> i64 => spread(tick, collect(x))\n",
            "fn made_looped(tick: i64, x: i64) -> i64 => looped(tick, collect(x))\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = unit(&emitted);
    // The entry is admitted as the window it is, then read as its values.
    let admitted = "if (::hglrt::fn_admitted(pack_1_0_hgl))\n        {\n            \
                    const auto expected_00_ = ::hglrt::checked_whole(pack_1_0_hgl);";
    for (line, written) in [
        (8, "expect filled(items[0])"),
        (13, "expect filled(...items)"),
        (18, "expect {"),
    ] {
        let guard = between(
            unit,
            &format!("// expect, line {line} (FN-20)"),
            "::hglrt::fail(",
        );
        assert!(guard.contains(admitted), "{guard}");
        assert!(
            unit.contains(&format!("::hglrt::fail(\"order.floor\", \"{written}")),
            "{unit}"
        );
    }
}

/// TYPE-3, GEN-13, FN-20: an instance that is given a child for a generic value
/// parameter of its parent's type writes the child as a value of the parent, in
/// its line and in its body (#5750).
#[test]
fn a_line_reads_a_child_given_for_its_parent() {
    let emitted = emit(&[(
        "demo.expects.hgl",
        concat!(
            "module demo.expects\n",
            "errors { \"shape.flat\" }\n",
            "abstract struct Shape { area: f64 }\n",
            "struct Round : Shape { radius: f64 }\n",
            "const C: Round = Round(area: 4.0, radius: 2.0)\n",
            "const fn area<const s: Shape>() -> f64\n",
            "    expect s.area > 0.0 raises \"shape.flat\"\n",
            "=> s.area\n",
            "test areas { assert area<C>() == 4.0 }\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let of_parent =
        "m_::Shape_hgl(::hgl::demo_hgl::expects_hgl::m_::Round_hgl{4.0, 2.0})).area_hgl()";
    let written = unit(&emitted).matches(of_parent).count();
    assert_eq!(written, 2, "{}", unit(&emitted));
}
