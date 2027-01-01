//! A construct is judged the same however much of its function was read
//! again before it. The analyser reads some expressions a second time:
//! one that takes its type from its place (EXPR-5) is tried as each
//! candidate's parameter (GEN-5), a value is read whole or as its delta
//! (TIME-7), a sequence's entries are read to learn their type (EXPR-9),
//! a generic call's arguments to learn its parameters (GEN-2, GEN-13).
//! Each test reads one construct after none, 999, 1,000 and 2,000
//! statements of its function that are read again, and asks for the
//! same diagnostics each time.

use crate::common;

use common::check;

/// What is read before the construct: `count` statements, each of which
/// reads an expression again, the `null` of `maybe == null` taking its
/// type from the other operand (EXPR-5).
fn fillers(count: usize, indent: &str) -> String {
    (0..count)
        .map(|index| format!("{indent}let filler{index} = maybe == null\n"))
        .collect()
}

/// The findings for `template`, a module `m` whose line `@FILL@` is
/// replaced by `count` fillers at its indentation, each as
/// `line:column code rule`, with the line counted as in `template`.
fn judged(template: &str, count: usize) -> Vec<String> {
    let lines: Vec<&str> = template.lines().collect();
    let fill = lines
        .iter()
        .position(|line| line.trim() == "@FILL@")
        .expect("the template has a line `@FILL@`");
    let indent = &lines[fill][..lines[fill].len() - lines[fill].trim_start().len()];
    let mut text = String::from("module m\n");
    for (index, line) in lines.iter().enumerate() {
        if index == fill {
            text.push_str(&fillers(count, indent));
        } else {
            text.push_str(line);
            text.push('\n');
        }
    }
    // Line numbers of `text`: the module line, then the template's.
    let fill_line = fill + 2;
    let checked = check(&[("m.hgl", &text)]);
    checked
        .findings
        .iter()
        .map(|finding| {
            let mut parts = finding.at.splitn(3, ':');
            let (_, line, column) = (parts.next(), parts.next(), parts.next());
            let line: usize = line.and_then(|line| line.parse().ok()).unwrap_or(0);
            // A line after the fillers is one of the template's.
            let line = if line >= fill_line + count {
                line + 1 - count
            } else {
                line
            };
            format!(
                "{line}:{} {} {}",
                column.unwrap_or(""),
                finding.code,
                finding.rule
            )
        })
        .collect()
}

/// Asserts that `template` is judged as `expected` after each count of
/// earlier statements that are read again.
fn judged_alike(template: &str, expected: &[&str]) {
    for count in [0, 999, 1_000, 2_000] {
        assert_eq!(
            judged(template, count),
            expected,
            "after {count} statements read again"
        );
    }
}

/// GEN-5: "No match rejects". `.nan` takes its type from its place
/// (TYPE-7), so `+` tries it as each candidate's parameter: no
/// candidate takes a `bool` and it (`symbols.rs`, the operand read
/// again and the candidates tried, `candidates.rs`).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_symbol_with_an_operand_of_its_place_is_judged_after_any_count() {
    judged_alike(
        concat!(
            "const fn symbol(maybe: i64?) -> bool {\n",
            "    @FILL@\n",
            "    let wrong = true + .nan\n",
            "    return true\n",
            "}\n",
        ),
        &["4:22 operator/operator.no_candidate OPS-1"],
    );
}

/// GEN-5 for an operator called by its name (`operators.rs`): the
/// argument `.nan` is tried as each candidate's parameter.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_named_operator_call_is_judged_after_any_count() {
    judged_alike(
        concat!(
            "const fn named(maybe: i64?) -> bool {\n",
            "    @FILL@\n",
            "    let wrong = add_(true, .nan)\n",
            "    return true\n",
            "}\n",
        ),
        &["4:17 operator/operator.no_candidate GEN-5"],
    );
}

/// GEN-7: "A generic body is checked under its stated requirements": a
/// call the requirement does not answer is selected among the
/// candidates, and `T` and `.nan` select none (`requirements.rs`).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_call_in_a_generic_body_is_judged_after_any_count() {
    judged_alike(
        concat!(
            "const fn generic<T>(value: T, maybe: i64?) -> bool requires eq_(T, T) {\n",
            "    @FILL@\n",
            "    let wrong = value == .nan\n",
            "    return true\n",
            "}\n",
        ),
        &["4:23 operator/operator.no_candidate OPS-2"],
    );
}

/// TST-6: a trace is compared "with a trace written out": the sequence
/// before an eval is read as a trace of the eval's cells, learnt from a
/// reading of the eval that is taken back (`evals.rs`).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_sequence_compared_with_an_eval_is_judged_after_any_count() {
    judged_alike(
        concat!(
            "fn doubled(value: i64) -> i64 {\n",
            "    when { return value * 2 }\n",
            "}\n",
            "test doubling {\n",
            "    let maybe: i64? = null\n",
            "    @FILL@\n",
            "    assert [2, 4] == eval doubled(value: [1, 2])\n",
            "}\n",
        ),
        &[],
    );
}

/// EXPR-9: a sequence's entries say what it holds. With a block among
/// them the others are read first to learn their type, and each is then
/// read as an element of it: the `[]` of `{ [] }` is a `list<i64>`
/// (`expressions.rs`).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_sequence_with_a_block_is_judged_after_any_count() {
    judged_alike(
        concat!(
            "const fn lists(maybe: i64?) -> i64 {\n",
            "    @FILL@\n",
            "    let held = [{ [1] }, { [] }]\n",
            "    return 0\n",
            "}\n",
        ),
        &[],
    );
}

/// GEN-2: a generic call's arguments say what `T` is. With a block among
/// them each is read to learn it and that reading taken back, and every
/// argument is then read where it is written (`inference.rs`).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_generic_call_with_a_block_is_judged_after_any_count() {
    judged_alike(
        concat!(
            "const fn first<T>(a: T, b: T) -> T => a\n",
            "const fn called(maybe: i64?) -> i64 {\n",
            "    @FILL@\n",
            "    let one = first({ 1 }, 2)\n",
            "    return one\n",
            "}\n",
        ),
        &[],
    );
}

/// TYPE-10, EXPR-9: a sequence written out given to a `list<T, 2>` is
/// held to its size once `T` is known: three entries are no
/// `list<i64, 2>` (`inference.rs`).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_sequence_given_to_a_generic_fixed_list_is_judged_after_any_count() {
    judged_alike(
        concat!(
            "const fn head<T>(items: list<T, 2>) -> T => items[0]\n",
            "const fn called(maybe: i64?) -> i64 {\n",
            "    @FILL@\n",
            "    let one = head([1, 2, 3])\n",
            "    return one\n",
            "}\n",
        ),
        &["5:20 type/type.mismatch TYPE-10"],
    );
}

/// GEN-13: what a call gives a generic value parameter says what a type
/// parameter its type names is, "before any argument is held to its
/// place": `fallback: 1` makes `T` an `i64`, and the `null` given to `T`
/// is then no value of it (`inference.rs`).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_generic_value_argument_is_judged_after_any_count() {
    judged_alike(
        concat!(
            "const fn pick<T, const fallback: T>(value: T) -> T => fallback\n",
            "const fn called(maybe: i64?) -> i64 {\n",
            "    @FILL@\n",
            "    let one = pick(null, fallback: 1)\n",
            "    return one\n",
            "}\n",
        ),
        &["5:20 type/type.mismatch TYPE-14"],
    );
}

/// TIME-7: "In a hook, `return value` ... take[s] a complete value of
/// the result's type T, published whole, or a `delta<T>`": `(first,
/// null)` is no `tuple<f64, f64>` and is its delta (`node.rs`).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_published_delta_is_judged_after_any_count() {
    judged_alike(
        concat!(
            "fn pairs(first: f64, maybe: i64?) -> tuple<f64, f64> {\n",
            "    when {\n",
            "        @FILL@\n",
            "        return (first, null)\n",
            "    }\n",
            "}\n",
        ),
        &[],
    );
}

/// A construct whose judging reads its expressions again more often
/// than this compiler does for one statement is reported
/// (`reading.limit`), and is never left unjudged: a call nested forty
/// deep whose result its place decides, `pick<T>(values: list<T>) -> T`,
/// tries each level as each candidate's parameter, and each candidate
/// expects the level inside as a different type, so no reading of it
/// stands for another (#1039). The statement after it is judged as it
/// would be alone.
#[test]
fn a_construct_past_its_allowance_is_reported_and_the_next_is_judged() {
    let depth = 40;
    let nested = format!("{}1{}", "pick([".repeat(depth), "])".repeat(depth));
    let text = format!(
        "module m\n\
         operator pick<T>(values: list<T>) -> T\n\
         impl const fn pick(values: list<i64>) -> i64 => values[0]\n\
         impl const fn pick(values: list<f64>) -> f64 => values[0]\n\
         const fn nested(maybe: i64?) -> i64 {{\n    let held = {nested}\n    \
         let wrong = true + .nan\n    return 0\n}}\n"
    );
    let checked = on_sized_stack(text);
    assert_eq!(
        checked,
        [
            "m.hgl:6:5 type/reading.limit EXPR-5",
            "m.hgl:7:22 operator/operator.no_candidate OPS-1",
        ]
    );
}

/// EXPR-5, EXPR-19: a brace operand is read once to ask the candidates of
/// its symbol. Where that reading spends the allowance the report is kept,
/// once, on either side of the symbol, whether the reading then stands or
/// a candidate's place takes the brace instead (#3666).
#[test]
fn a_brace_operand_past_the_allowance_keeps_its_report() {
    let depth = 40;
    let nested = format!("{}1{}", "pick([".repeat(depth), "])".repeat(depth));
    let general =
        "impl const fn mul_<C, T>(lhs: C, rhs: set<T>) -> C requires C == set<T> => lhs\n";
    let concrete = "impl const fn mul_(lhs: set<i64>, rhs: set<i64>) -> set<i64> => lhs\n";
    for candidates in [general, concrete] {
        for operation in [
            format!("marks * {{{nested},}}"),
            format!("({{{nested},}}) * marks"),
        ] {
            let checked = on_sized_stack(format!(
                "module m\noperator pick<T>(values: list<T>) -> T\n\
                 impl const fn pick(values: list<i64>) -> i64 => values[0]\n\
                 impl const fn pick(values: list<f64>) -> f64 => values[0]\n\
                 {candidates}const fn spent(marks: set<i64>) -> i64 {{\n    \
                 let held = {operation}\n    let wrong = true + .nan\n    return 0\n}}\n"
            ));
            let line = 6 + candidates.lines().count();
            assert_eq!(
                checked,
                [
                    format!("m.hgl:{line}:5 type/reading.limit EXPR-5"),
                    format!("m.hgl:{}:22 operator/operator.no_candidate OPS-1", line + 1),
                ],
                "{candidates}"
            );
        }
    }
}

/// EXPR-5, EXPR-13: a brace operand whose candidates all have a concrete
/// place is read as that place alone, on either side. The deepest entry that
/// the allowance admits in a typed `let` is then admitted in the operand: a
/// reading that no candidate asked for would spend it (#3666). `<=>` is the
/// symbol core declares no generic candidate for. A generic dictionary
/// candidate cannot take set entries (EXPR-9) and costs no extra read.
#[test]
fn a_brace_operand_of_a_concrete_place_is_read_once() {
    let findings = |depth: usize, statement: &str| {
        let nested = format!("{}1{}", "pick([".repeat(depth), "])".repeat(depth));
        on_sized_stack(format!(
            "module m\noperator pick<T>(values: list<T>) -> T\n\
             impl const fn pick(values: list<i64>) -> i64 => values[0]\n\
             impl const fn pick(values: list<f64>) -> f64 => values[0]\n\
             impl const fn compare_<K, V>(lhs: set<i64>, rhs: dict<K, V>) -> CmpResult => .equivalent\n\
             impl const fn compare_(lhs: set<i64>, rhs: set<i64>) -> CmpResult => .equivalent\n\
             const fn spent(marks: set<i64>) -> i64 {{\n    {}\n    return 0\n}}\n",
            statement.replace("NESTED", &nested)
        ))
    };
    let typed = "let held: set<i64> = {NESTED,}";
    let deepest = (1..40)
        .take_while(|depth| findings(*depth, typed).is_empty())
        .last()
        .expect("one level is within the allowance");
    assert!(deepest < 39, "the allowance bounds the depth");
    for operand in [
        "let held = ({NESTED,}) <=> marks",
        "let held = marks <=> {NESTED,}",
    ] {
        assert_eq!(
            findings(deepest, operand),
            [""; 0],
            "{operand} at {deepest}"
        );
    }
}

/// The findings of a module `m` of `text`, checked on the analyser's
/// sized stack, as `hgl` checks it: deep nesting needs it.
fn on_sized_stack(text: String) -> Vec<String> {
    std::thread::Builder::new()
        .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
        .spawn(move || check(&[("m.hgl", &text)]).summary())
        .expect("a thread starts")
        .join()
        .expect("the analyser fits the stack")
}

/// EXPR-5, GEN-5: a comparison of lists nested as deep as the parser
/// admits is judged, with no report of its own, and the statement after
/// it as it would be alone. Each level tries the level inside as each
/// candidate's parameter. A comparison's result is a `bool` whatever its
/// place, so its reading is kept and used again for each (#1039):
/// before readings were kept four levels were past the allowance, and
/// before they were kept whatever the place, eight.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_nested_comparison_is_judged_at_any_depth() {
    for depth in [4, 7, 8, 16, 40] {
        let mut nested = String::from("maybe == null");
        for _ in 0..depth {
            nested = format!("[{nested}] == [true]");
        }
        let text = format!(
            "module m\nconst fn nested(maybe: i64?) -> i64 {{\n    let held = {nested}\n    \
             let wrong = true + .nan\n    return 0\n}}\n"
        );
        assert_eq!(
            on_sized_stack(text),
            ["m.hgl:4:22 operator/operator.no_candidate OPS-1"],
            "depth {depth}"
        );
    }
}

/// FN-17 and EXPR-5: a callback given to an operator is read under the
/// call's template and again where the call is committed. Its reading is
/// kept by node, template and the state it is read in, and a reading
/// used again spends none of the statement's allowance, so callbacks
/// nested through the operator are judged at any depth, with a result
/// or with none (#821, #1039). Thirteen resultless levels were past the
/// allowance (`reading.limit`) before readings were kept.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn nested_callbacks_are_judged_within_the_construct_reading_allowance() {
    for (depth, resultless) in [(6, true), (13, true), (14, false), (40, true), (40, false)] {
        let mut nested = if resultless {
            format!("record(x{depth})")
        } else {
            format!("x{depth} + 1")
        };
        for level in (1..=depth).rev() {
            let input = if level == 1 {
                "value".to_string()
            } else {
                format!("x{}", level - 1)
            };
            nested = format!("visit(fn(x{level}) => {nested}, {input})");
        }
        let body = if resultless {
            format!("{{ {nested} }}")
        } else {
            format!("-> i64 => {nested}")
        };
        let text = format!(
            "module m\nfn record(value: i64) {{}}\n\
             operator visit<R>(f: fn(i64) -> R, value: i64) -> R\n\
             impl fn visit<R>(f: fn(i64) -> R, value: i64) -> R => f(value)\n\
             fn run_it(value: i64) {body}\n"
        );
        // Forty levels need the analyser's sized stack, as in `hgl`.
        let worker = std::thread::Builder::new()
            .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
            .spawn(move || {
                let checked = check(&[("m.hgl", &text)]);
                assert!(
                    checked.summary().is_empty(),
                    "depth {depth}, resultless {resultless}: {}",
                    checked.report
                );
            })
            .expect("a thread starts");
        worker.join().expect("the analyser fits the stack");
    }
}

/// Calls nested `depth` deep through a pack declared for a function (FN-8).
/// `HELD` in `entry` is the call inside.
fn nested_dependent_calls(depth: usize, entry: &str) -> String {
    let nested = (0..depth).fold("x".to_string(), |held, _| {
        format!("pick(taken, 1, {})", entry.replace("HELD", &held))
    });
    let taken = if entry == "HELD" { "i64" } else { "list<i64>" };
    format!(
        "module m\n\
         const fn pick<R, ...Ps, ...As>(g: const fn(...{{Ps}}) -> R, args: ...{{As for g}}) -> R \
         => g(...args)\n\
         const fn taken(f: i64, x: {taken}) -> i64 => f\n\
         const fn nested(x: i64) -> i64 => {nested}\n"
    )
}

/// Dictionaries nested `depth` deep around a value that settles in the
/// instance of a generic graph (EXPR-9, GEN-7).
fn nested_late_dictionaries(depth: usize) -> String {
    let nested = (0..depth).fold("late".to_string(), |held, _| format!("{{1: {held}}}"));
    format!(
        "module m\n\
         operator predicate<T>(input: T) -> bool\n\
         impl const fn predicate<T>(input: T) -> bool => true\n\
         impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}\n\
         fn wrapper<T>(const input: T) -> bool {{\n\
         let late = if predicate(input) {{ 1.5 }}\n\
         let kept = {nested}\n\
         return true\n}}\n\
         fn run_it() -> bool => wrapper(1)\n"
    )
}

/// EXPR-5, FN-8 (#5298): an entry of a pack declared for a function that has a
/// type of its own is read once. Two readings at each of 40 levels would not
/// end in the life of the test.
#[test]
fn calls_nested_in_a_pack_for_a_function_are_read_once() {
    assert_eq!(on_sized_stack(nested_dependent_calls(40, "HELD")), [""; 0]);
}

/// EXPR-5, FN-8 (#5298): an entry that is typed by its place is read again, and
/// the construct's allowance bounds how often.
#[test]
fn lists_nested_in_a_pack_for_a_function_spend_the_allowance() {
    assert_eq!(on_sized_stack(nested_dependent_calls(4, "[HELD]")), [""; 0]);
    assert_eq!(
        on_sized_stack(nested_dependent_calls(40, "[HELD]")),
        ["m.hgl:4:35 type/reading.limit EXPR-5"]
    );
}

/// EXPR-5, EXPR-9 (#5298): a dictionary whose types are still open reads each
/// entry once, at any depth.
#[test]
fn dictionaries_nested_around_a_late_value_are_read_once() {
    assert_eq!(on_sized_stack(nested_late_dictionaries(40)), [""; 0]);
}

/// TEMPORARY (#5298): the time of both nestings before and after the change.
#[test]
fn temporary_times_of_both_nestings() {
    use std::io::Write;
    let time = |before: bool, text: String| {
        std::thread::Builder::new()
            .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
            .spawn(move || {
                hgl_program::BEFORE_5298.set(before);
                let started = std::time::Instant::now();
                let found = check(&[("m.hgl", &text)]).summary();
                (started.elapsed(), found)
            })
            .expect("a thread starts")
    };
    for depth in [12, 16, 20] {
        let runs = [true, false].map(|before| {
            [
                nested_dependent_calls(depth, "HELD"),
                nested_late_dictionaries(depth),
            ]
            .map(|text| time(before, text))
        });
        let [before, after] = runs.map(|run| run.map(|thread| thread.join().expect("it ends")));
        let line = format!("TIMES {depth}: before {before:?} after {after:?}\n");
        // Not `eprintln!`: the harness would hide it where the test passes.
        std::io::stderr()
            .write_all(line.as_bytes())
            .expect("stderr");
    }
}
