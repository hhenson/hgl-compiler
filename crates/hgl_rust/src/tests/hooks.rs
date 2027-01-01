//! The hooks of an ordinary node and the `expect` lines of a node or a source, as text
//! (`nodes::capabilities`, `nodes::checks`). The driver's `generated::hooks` compiles and
//! runs a program of them.

use crate::tests::module;

/// The Rust function of `name` in `text`.
fn function<'a>(text: &'a str, name: &str) -> &'a str {
    let from = text.find(&format!("fn {name}(")).expect(name);
    let text = &text[from..];
    &text[..text.find("\n}\n").unwrap()]
}

/// TIME-5: each hook is written where the node has it, and only then, also for a state
/// that cannot be copied.
#[test]
fn a_node_has_the_hooks_that_are_written() {
    let (text, said) = module(
        "module m
fn plain(x: i64) -> i64 { when { return x } }
fn starts(x: i64) -> str {
    state seen: str = \"a\"
    start { seen = \"b\" }
    when { return seen }
}
fn stops(x: i64) {
    when { }
    stop { if valid(x) { let checked = 1 // x } }
}
fn both(x: i64) -> i64 {
    state n: i64 = 0
    inject out
    start { n = 1 }
    when { return n }
    stop { if valid(out) { let checked = 1 // out } }
}
",
    );
    assert_eq!(said, [""; 0]);
    for (name, marks) in [
        ("plain", [false, false]),
        ("starts", [true, false]),
        ("stops", [false, true]),
        ("both", [true, true]),
    ] {
        let node = function(&text, name);
        let has = ["STARTS", "STOPS"].map(|mark| node.contains(mark));
        assert_eq!(has, marks, "{node}");
    }
    assert!(function(&text, "both").contains("temp0.value()"), "{text}");
}

/// FN-20, ERR-17.3: a line that reads no input stands in `start`, before the hook, and
/// another in `run`, before the handler. Each fails at the call, which gives its place.
#[test]
fn an_expect_line_fails_at_the_call_of_its_node() {
    let (text, said) = module(
        "module m
fn bounded(x: i64, limit: i64?, const least: i64) -> i64
    expect least > 0 raises \"numeric.out_of_range\"
    expect limit != null raises \"numeric.out_of_range\"
{
    state n: i64 = 0
    start { n = 7 }
    when modified(x) && valid(x) { return x + least + n }
}
fn ticks(const n: i64) -> i64
    expect n > 0 raises \"numeric.out_of_range\"
{ yield 1us: n }
fn calls(x: i64, limit: i64?, const n: i64) -> i64 => bounded(x, limit, n)
fn starts(const n: i64) -> i64 => ticks(n)
",
    );
    assert_eq!(said, [""; 0]);
    let node = function(&text, "bounded");
    let (start, run) = node.split_once("fn run(").unwrap();
    let fault = |line: usize, code: &str, written: &str| {
        format!(
            "return Err(::hgl_engine::Fault::new(\"{code}\", crate::at({line}))\
             .with_message(&\"expect {written}\").called_at(temp1._called));"
        )
    };
    let check = start
        .find(&fault(3, "numeric.out_of_range", "least > 0"))
        .expect(node);
    assert!(check < start.find("self.n = 7_i64;").unwrap(), "{node}");
    let check = run
        .find(&fault(4, "numeric.out_of_range", "limit != null"))
        .expect(node);
    let admitted = run.find("if limit.valid() {").expect(node);
    assert!(
        admitted < check && check < run.find("x.modified()").unwrap(),
        "{node}"
    );
    let source = function(&text, "ticks");
    assert!(
        source.contains(&fault(11, "numeric.out_of_range", "n > 0")),
        "{source}"
    );
    for call in [
        "bounded(wiring, x, limit, n, crate::at(13))",
        "ticks(wiring, n, crate::at(14))",
    ] {
        assert!(text.contains(call), "{call}\n{text}");
    }
}

/// FN-12, FN-20: an input with parts is read only where all of them are valid, which is not
/// written yet.
#[test]
fn an_expect_line_of_an_input_with_parts_is_named() {
    let (_, said) = module(
        "module m
struct Quote {
    bid: i64
    ask: i64
}
fn spread(quote: Quote) -> i64
    expect quote.ask >= quote.bid raises \"numeric.out_of_range\"
{
    when valid(quote.bid) { return quote.bid }
}
",
    );
    assert_eq!(
        said,
        ["7: an `expect` check of an input of the type `Quote`"]
    );
}
