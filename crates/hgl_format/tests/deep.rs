//! Source nested to the parser's limits is formatted in a moment.
//!
//! Each shape nests constructs that have several forms. Trying each form of
//! one inside each form of the one around it would double the time with
//! every level; so would laying a block out again for each form of its `if`.
//! A long line takes about the time of the same source over many lines.

use std::time::{Duration, Instant};

use hgl_diagnostics::{Code, Diagnostics};
use hgl_format::{Options, Outcome, format};
use hgl_parser::{Limits, codes};
use hgl_source::SourceMap;

/// `inner` between `depth` times `before` and as often `after`.
fn nested(depth: usize, before: &str, inner: &str, after: &str) -> String {
    format!("{}{inner}{}", before.repeat(depth), after.repeat(depth))
}

/// Formats a function with the body `value`, and gives the time it took.
/// `None` where the parser refuses to read as deep as that.
fn time(value: &str, width: usize) -> Option<Duration> {
    let source = format!("module m\n\nconst fn f(a: i64) -> i64 {{\n{value}\n}}\n");
    let mut sources = SourceMap::new();
    let file = sources.add("test.hgl", source).unwrap();
    let mut diagnostics = Diagnostics::new();
    let options = Options { width };
    let start = Instant::now();
    let outcome = format(&sources, file, options, Limits::DEFAULT, &mut diagnostics);
    let time = start.elapsed();
    match outcome {
        Ok(Outcome::Changed(_)) => Some(time),
        Ok(Outcome::Rejected) => {
            let mut found = diagnostics.as_slice().iter();
            assert!(
                found.all(|one| one.code == Code::Local(codes::NESTING_LIMIT)),
                "{value}"
            );
            None
        }
        other => panic!("{other:?}: {value}"),
    }
}

#[test]
fn nesting_to_the_limit_takes_less_than_a_second() {
    type Shape = fn(usize) -> String;
    let shapes: [(&str, Shape); 10] = [
        ("values of `if`", |depth| {
            let value = nested(depth, "if a > 1 { ", "1", " } else { a + 2 }");
            format!("return {value}")
        }),
        ("guards", |depth| {
            nested(depth, "if a > 1 { ", "return a", " }")
        }),
        ("calls", |depth| {
            format!("return {}", nested(depth, "g(a, ", "1", ", 2)"))
        }),
        ("lists", |depth| {
            format!("return {}", nested(depth, "[a, ", "1", ", 2]"))
        }),
        ("operators in brackets", |depth| {
            format!("return {}", nested(depth, "a * (a + ", "1", " + 2)"))
        }),
        ("comparisons", |depth| {
            format!("return {}", nested(depth, "(", "a", " == [1])"))
        }),
        ("functions with a block", |depth| {
            let value = nested(depth, "g(a, fn(x) { return ", "x", " })");
            format!("return {value}")
        }),
        ("functions with a value", |depth| {
            format!("return {}", nested(depth, "g(fn(x) => ", "x", ")"))
        }),
        ("an `else if` after another", |depth| {
            let arms = "if a > 1 { return 1 } else ".repeat(4 * depth);
            format!("{arms}{{ return 2 }}")
        }),
        ("a chain of operators", |depth| {
            format!("return {}", "a + a * ".repeat(4 * depth) + "a")
        }),
    ];
    for (name, shape) in shapes {
        let deepest = (20..=100)
            .rev()
            .find(|depth| time(&shape(*depth), 120).is_some())
            .unwrap_or_else(|| panic!("{name}: not read 20 deep"));
        for width in [40, 120] {
            let time = time(&shape(deepest), width).expect("it was read");
            // Shown by `cargo test -- --nocapture`.
            println!("{name}, {deepest} deep, at {width}: {time:?}");
            assert!(time < Duration::from_secs(1), "{name} at {width}: {time:?}");
        }
    }
}

#[test]
fn a_long_line_takes_about_the_time_of_many_short_ones() {
    let calls: Vec<String> = (0..2_000)
        .map(|number| format!("f(a: {number}, b: 1)"))
        .collect();
    // The least of three runs: another program may slow one down.
    let least = |between: &str| {
        let value = format!("return [{}]", calls.join(between));
        let times = (0..3).map(|_| time(&value, 80).expect("it is not deep"));
        times.min().expect("there are three")
    };
    let (one_line, many_lines) = (least(", "), least(",\n"));
    // Shown by `cargo test -- --nocapture`.
    println!("one line: {one_line:?}, many lines: {many_lines:?}");
    assert!(
        one_line < 3 * many_lines,
        "one line: {one_line:?}, many lines: {many_lines:?}"
    );
}
