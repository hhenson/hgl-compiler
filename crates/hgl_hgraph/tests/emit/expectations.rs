//! The hgraph target against FN-20's `expect` lines (#1332): each is
//! written as a guard where its declaration checks it, and an instance
//! of a generic declaration, which has no lines read, is declined
//! (#1871). The SDK cases run them (`hgl_cli`'s `expect_guards`).

use super::{Emitted, emit_with};

/// [`emit_with`] for a runtime library that defines every native: what
/// is checked here is the guards, and not which natives are provided.
fn emit(files: &[(&str, &str)]) -> Emitted {
    emit_with(files, &|_| true)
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
/// are written, and a test that reaches one is not blocked. Each
/// instance of a generic function with a line is declined, and so is a
/// test that reaches one (TST-14).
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
    let declined = "demo.expects.hgl:21:5 the hgraph target does not write an `expect` line of an \
                    instance of a generic declaration yet";
    assert_eq!(emitted.reported, [declined]);
    assert_eq!(emitted.blocked("written"), None);
    assert_eq!(emitted.blocked("reaches_a_line"), None);
    assert_eq!(
        emitted.blocked("reaches_an_instance").as_deref(),
        Some(declined)
    );
    let unit = unit(&emitted);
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
