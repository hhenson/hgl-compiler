//! A slice, `x[a:b:c]`, of an ordinary value (EXPR-35, GEN-19f, GEN-38;
//! hgl_spec#634, hgl-compiler#2936): its type, what it is made of, and what
//! is refused. `pack_slices` has those of a pack (FN-19d).
//!
//! A source with `#!` comments says what is reported of each line, and nothing
//! else is (`common::marked`).

use hgl_analyser::hir::{
    BinaryOperator, Callee, Expr, ExprKind, Form, Node, Value, walk_statement_nodes,
};

use super::common::{Checked, body, check, marked};

/// Checks `text`, module `m`, against its marks.
#[track_caller]
pub fn sliced(text: &str) -> Checked {
    let mut files = vec![("m.hgl", text)];
    files.extend(hgl_analyser::CORE_FILES);
    marked(&files)
}

/// `text`, the module `m`, read with a core that declares no `slice`, as one
/// from before hgl_core#835 that a program holds itself (UNIT-11).
fn without_cores_slice(text: &str) -> Checked {
    let text = format!("module m\n{text}");
    let mut files = vec![("m.hgl", text.as_str())];
    files.extend(
        hgl_analyser::CORE_FILES
            .into_iter()
            .filter(|(name, _)| !name.ends_with("/slices.hgl")),
    );
    check(&files)
}

/// The constant positions the function `name` of module `m` reads, in order:
/// the elements that a slice it is made of takes, written out or by a loop
/// form over a constant range.
fn taken(checked: &Checked, name: &str) -> Vec<i64> {
    let mut positions = Vec::new();
    walk_statement_nodes(&body(checked, name).statements, &mut |node| {
        let Node::Expression(value) = node else {
            return;
        };
        match &value.kind {
            ExprKind::Index { index, .. } => {
                if let ExprKind::Literal(Value::Int(position)) = index.kind {
                    positions.push(position);
                }
            }
            ExprKind::ListComprehension {
                sequence, entry, ..
            } => {
                let (ExprKind::Range { lower, upper }, ExprKind::Index { index, .. }) =
                    (&sequence.kind, &entry.kind)
                else {
                    return;
                };
                let (lower, upper) = (worked_out(lower, 0), worked_out(upper, 0));
                positions.extend((lower..upper).map(|pass| worked_out(index, pass)));
            }
            _ => {}
        }
    });
    positions
}

/// What `value` comes to where the loop form's one name is `pass`.
fn worked_out(value: &Expr, pass: i64) -> i64 {
    match &value.kind {
        ExprKind::Literal(Value::Int(value)) => *value,
        ExprKind::Local(_) => pass,
        ExprKind::Call {
            arguments,
            form: Form::Binary(operator),
            ..
        } => {
            let [left, right] = &arguments[..] else {
                panic!("a symbol has two operands");
            };
            let (left, right) = (&left.value, &right.value);
            let (left, right) = (worked_out(left, pass), worked_out(right, pass));
            match operator {
                BinaryOperator::Add => left + right,
                BinaryOperator::Multiply => left * right,
                other => panic!("no slice writes {other:?}"),
            }
        }
        other => panic!("no slice writes {other:?}"),
    }
}

/// How often the function `name` of module `m` calls a candidate.
fn candidate_calls(checked: &Checked, name: &str) -> usize {
    let mut calls = 0;
    walk_statement_nodes(&body(checked, name).statements, &mut |node| {
        if let Node::Expression(value) = node
            && let ExprKind::Call { callee, .. } = &value.kind
        {
            calls += usize::from(matches!(callee, Callee::Candidate { .. }));
        }
    });
    calls
}

/// EXPR-35's table: each row's slice is of its kind, whatever ends are left
/// out, null or known only when the program runs.
#[test]
fn a_slice_has_the_type_of_its_row() {
    let checked = sliced(
        r#"module m
struct Line {
    text: str
    row: tuple<i64, str>
}
const fn text(text: str, n: i64, m: i64?) -> list<str> => [text[n:m:n], text[:], text[::], text[1:], text[:m], text[null:null], "abc"[-1:][0]]
const fn data(data: bytes, n: i64) -> list<bytes> => [data[:n], data[::-1], convert<bytes>("PING")[1:3]]
const fn listed(xs: list<i64>, first: i64, by: i64) -> list<i64> => xs[first::by]
const fn unsized(xs: list<i64, 3>, n: i64) -> list<list<i64>> => [xs[n:], xs[1:], xs[::-1]]
const fn nested(lines: list<Line>) -> str => lines[1:][0].text[:2]
const fn read(row: result<tuple<i64, str>, error>, text: str?, xs: list<i64>?) -> tuple<str, list<i64>, tuple<str>> => (text[1:], xs[1:], row[1:])
const fn wrong_result(xs: list<i64>) -> list<str> => xs[1:] #! type/type.mismatch EXPR-5
const fn wrong_begin(text: str) -> str => text["a":] #! type/type.mismatch EXPR-5
const fn wrong_end(xs: list<i64>) -> list<i64> => xs[:1.0] #! type/type.mismatch EXPR-5
const fn wrong_step(xs: list<i64>) -> list<i64> => xs[::null] #! type/type.mismatch TYPE-14
fn in_a_hook(text: str, xs: list<i64>, window: rolling_window<f64, 3>, n: i64) -> str {
    state seen: list<f64> = []
    when {
        seen = window[-2:]
        return text[n:] + "abc"[xs[1:][0]:]
    }
}
"#,
    );
    // Seven slices, and the character of the last.
    assert_eq!(candidate_calls(&checked, "text"), 8);
    assert_eq!(candidate_calls(&checked, "listed"), 1);
}

/// EXPR-35: a tuple's slice is the tuple of the positions the walk takes, in
/// its order. It calls nothing, and `x` is evaluated once (condition 1).
#[test]
fn a_tuple_slice_is_the_tuple_of_what_the_walk_takes() {
    let checked = sliced(
        r#"module m
const LAST: i64 = -1
const fn made() -> tuple<i64, str, f64> => (1, "a", 2.0)
const fn rest(row: tuple<i64, str, f64>) -> tuple<str, f64> => row[1:]
const fn turned(row: tuple<i64, str, f64>) -> tuple<f64, str, i64> => row[::-1]
const fn every(row: tuple<i64, str, f64>) -> tuple<i64, f64> => row[::2]
const fn last(row: tuple<i64, str, f64>) -> tuple<f64> => row[LAST:]
const fn whole(row: tuple<i64, str, f64>) -> tuple<i64, str, f64> => row[null:null]
const fn past(row: tuple<i64, str, f64>) -> tuple<str, f64> => row[1:99]
const fn outside(row: tuple<i64, str, f64>) -> tuple<> => row[7:]
const fn crossed(row: tuple<i64, str, f64>) -> tuple<> => row[2:1]
const fn moved(row: tuple<i64, str, f64>) -> tuple<f64, i64> => row[10::-2]
const fn least(row: tuple<i64, str, f64>) -> tuple<f64> => row[9223372036854775807:-9223372036854775808:-9223372036854775808]
const fn most(row: tuple<i64, str, f64>) -> tuple<i64> => row[-9223372036854775808:9223372036854775807:9223372036854775807]
const fn of_empty() -> tuple<> => ()[1:]
const fn twice(row: tuple<i64, str, f64>) -> str => row[1:][0]
const fn called() -> tuple<str, i64> => made()[-2::-1]
const fn wrong(row: tuple<i64, str>) -> tuple<i64> => row[1:] #! type/type.mismatch EXPR-5
const fn by_value(row: tuple<i64, str>, n: i64) -> tuple<i64> => row[:n] #! type/tuple.index EXPR-35
const fn by_nullable(row: tuple<i64, str>, n: i64?) -> tuple<i64> => row[n:] #! type/tuple.index EXPR-35
"#,
    );
    let walks: [(&str, &[i64]); 11] = [
        ("rest", &[1, 2]),
        ("turned", &[2, 1, 0]),
        ("every", &[0, 2]),
        ("last", &[2]),
        ("whole", &[0, 1, 2]),
        ("past", &[1, 2]),
        ("outside", &[]),
        ("crossed", &[]),
        ("moved", &[2, 0]),
        ("least", &[2]),
        ("most", &[0]),
    ];
    for (name, positions) in walks {
        assert_eq!(taken(&checked, name), positions, "{name}");
        assert_eq!(candidate_calls(&checked, name), 0, "{name}");
    }
    assert_eq!(taken(&checked, "called"), [1, 0]);
    let mut calls = 0;
    walk_statement_nodes(&body(&checked, "called").statements, &mut |node| {
        calls += usize::from(matches!(node, Node::Expression(value)
            if matches!(value.kind, ExprKind::Call { .. })));
    });
    assert_eq!(calls, 1, "`made()` is called once");
}

/// EXPR-35's table and condition 6: the slice of a `list<T, N>` is a
/// `list<T, M>` where its place expects one and constant ends take M.
#[test]
fn a_fixed_list_slice_is_fixed_where_one_is_expected() {
    let checked = sliced(
        r#"module m
const fn two(xs: list<i64, 3>) -> list<i64, 2> => xs[:2]
const fn ends(xs: list<i64, 3>) -> list<i64, 2> => xs[::-2]
const fn none(xs: list<i64, 3>) -> list<i64, 0> => xs[9:]
const fn past(xs: list<i64, 3>) -> list<i64, 3> => xs[:9]
const fn unsized(xs: list<i64, 3>) -> list<i64> => xs[1:]
const fn unnamed(xs: list<i64, 3>) -> list<i64> {
    let rest = xs[1:]
    return rest
}
const fn fewer(xs: list<i64, 3>) -> list<i64, 2> => xs[2:] #! type/type.mismatch TYPE-10
const fn by_value(xs: list<i64, 3>, n: i64) -> list<i64, 2> => xs[n:] #! type/type.mismatch TYPE-10
"#,
    );
    assert_eq!(taken(&checked, "two"), [0, 1]);
    assert_eq!(taken(&checked, "ends"), [2, 0]);
    assert_eq!(taken(&checked, "none"), [0; 0]);
    assert_eq!(taken(&checked, "past"), [0, 1, 2]);
    assert_eq!(candidate_calls(&checked, "two"), 0);
    assert_eq!(candidate_calls(&checked, "unsized"), 1);
}

/// EXPR-35, condition 4: a constant step of 0 rejects for each type whose
/// slices are core's, of an empty row too, and where a generic argument
/// gives it (GEN-7l). Any other step is judged when the program runs.
#[test]
fn a_constant_step_of_zero_rejects() {
    sliced(
        r#"module m
const ZERO: i64 = 0
const STEPS: list<i64> = [1, 0]
const fn text(text: str) -> str => text[::0] #! type/slice.step EXPR-35
const fn listed(xs: list<i64>) -> list<i64> => xs[1:2:ZERO] #! type/slice.step EXPR-35
const fn held(xs: list<i64>) -> list<i64> => xs[::STEPS[1]] #! type/slice.step EXPR-35
const fn fixed(xs: list<i64, 3>) -> list<i64, 3> => xs[::1 - 1] #! type/slice.step EXPR-35
const fn row(row: tuple<i64, str>) -> tuple<> => row[::0] #! type/slice.step EXPR-35
const fn empty() -> tuple<> => ()[::0] #! type/slice.step EXPR-35
const fn named(xs: list<i64>) -> list<i64> => slice(xs, step: 0) #! type/slice.step EXPR-35
fn direct(s: str) -> str => slice(s, step: 0) #! type/slice.step EXPR-35
fn covered(s: str) -> str => capture{restart: false}(slice, s, step: 0).value #! type/slice.step EXPR-35
fn covered_positional(s: str) -> str => capture(slice, s, null, null, ZERO).value #! type/slice.step EXPR-35
const fn runs(xs: list<i64>, by: i64) -> list<i64> => xs[::by]
const fn stepped<const N: i64>(xs: list<i64>) -> list<i64> => xs[::N]
const fn stepped_row<const N: i64>(row: tuple<i64, str>) -> i64 {
    let some = row[::N]
    return 1
}
const fn instances() -> i64 {
    let one = stepped<2>([1])
    let two = stepped<0>([1]) #! type/slice.step EXPR-35
    return stepped_row<-1>((1, "a"))
}
const fn row_instance() -> i64 => stepped_row<0>((1, "a")) #! type/slice.step EXPR-35
"#,
    );
}

/// ERR-7, FN-19, EXPR-35: a named step is known even when a spread still
/// has to fill the optional ends.
#[test]
fn a_captured_slice_checks_its_step_after_expansion() {
    for ends in ["", ", 1, 2"] {
        sliced(&format!(
            "module m
fn covered(s: str, ends: ...i64) -> str => capture(slice, s, ...ends, step: 0).value #! type/slice.step EXPR-35
fn instance(s: str) -> str => covered(s{ends})
"
        ));
    }
}

/// FN-19, ERR-12, EXPR-35: an expanded integer or present nullable step
/// retains the constant pack key from the pass in which it was read.
#[test]
fn a_captured_slice_rejects_a_zero_step_from_a_computed_spread() {
    let template = r#"module m
const STEPS: list<i64?> = [0]
fn covered<...Ts>(s: str, items: ...Ts) -> str =>
    capture(slice, s, 0, 0, ...{for k in arg_keys(Ts): STEP_VALUE}).value
fn instance(s: str) -> str => covered(s, 1)
"#;
    let bound = template.replace(
        "=>\n    capture(slice, s, 0, 0, ...{for k in arg_keys(Ts): STEP_VALUE}).value",
        "{
    let steps = {for k in arg_keys(Ts): STEP_VALUE}
    return capture(slice, s, 0, 0, ...steps).value
}",
    );
    let direct = bound
        .replace("capture(slice, ", "slice(")
        .replace(").value", ")");
    for (template, step) in [
        (template, "k"),
        (template, "STEPS[k]"),
        (bound.as_str(), "STEPS[k]"),
        (direct.as_str(), "0"),
    ] {
        let source = template.replace("STEP_VALUE", step);
        let mut files = vec![("m.hgl", source.as_str())];
        files.extend(hgl_analyser::CORE_FILES);
        let checked = check(&files);
        if checked.rejected {
            assert_eq!(checked.findings.len(), 1, "{}", checked.report);
            assert_eq!(checked.findings[0].code, "type/slice.step");
        } else {
            let limits = hgl_analyser::CallableLimits {
                size: 200_000,
                total: 2_000_000,
                depth: 512,
                growth: 64,
            };
            let mut emitted = hgl_diagnostics::Diagnostics::new();
            hgl_analyser::monomorphise(&checked.program, limits, &mut emitted);
            assert_eq!(emitted.len(), 1, "computed step {step}: {emitted:?}");
            assert_eq!(
                emitted.as_slice()[0].code.as_str(),
                hgl_analyser::codes::SLICE_STEP
            );
        }
    }
}

/// GEN-7j, condition 5: what a generic argument decides of a slice, its type
/// and each use of it, is judged in the instance.
#[test]
fn a_generic_slice_is_judged_in_its_instance() {
    sliced(
        r#"module m
const fn second<...Ts>(row: tuple<...Ts>) -> str => row[1:][0]
const fn at<const N: i64>(row: tuple<i64, str>) -> str => row[N:][0]
const fn tail<T, const N: i64>(xs: list<T, N>) -> list<T, 2> => xs[1:]
const fn turned<T>(xs: list<T>) -> list<T> => xs[::-1]
const fn same<T>(value: T) -> T => value[1:]
const fn accepted(three: list<i64, 3>) -> str {
    let two: list<i64, 2> = tail(three)
    let words: list<str> = turned(["a"])
    let numbers: list<i64> = same([1])
    return second((1, "a")) + at<1>((1, "a")) + same("abc")
}
const fn wrong_type() -> str => second((1, 2)) #! type/type.mismatch EXPR-5
const fn too_short() -> str => second((1,)) #! type/tuple.index EXPR-7
const fn wrong_begin() -> str => at<0>((1, "a")) #! type/type.mismatch EXPR-5
const fn wrong_length(four: list<i64, 4>) -> list<i64, 2> => tail(four) #! type/type.mismatch TYPE-10
const fn no_slice() -> i64 => same(1) #! operator/operator.no_candidate EXPR-35
const fn another_type() -> tuple<i64, str> => same((1, "a")) #! type/type.mismatch EXPR-5
"#,
    );
}

/// GEN-19f, conditions 1 and 4: the call by name is the slice, and says which
/// of the two ends are taken.
#[test]
fn a_slice_by_name_takes_the_ends_that_closed_says() {
    let checked = sliced(
        r#"module m
const fn end(row: tuple<i64, str, f64>) -> tuple<str, f64> => slice{closed: .end}(row, 0, 2)
const fn both(row: tuple<i64, str, f64>) -> tuple<i64, str, f64> => slice{closed: .both}(row, 0, 2)
const fn neither(row: tuple<i64, str, f64>) -> tuple<str> => slice{closed: ClosedEnds.neither}(row, 0, 2)
const fn begin(row: tuple<i64, str, f64>) -> tuple<i64, str> => slice{closed: .begin}(sequence: row, end: 2)
const fn stepped(row: tuple<i64, str, f64>) -> tuple<i64, f64> => slice(row, step: 2)
const fn moved(row: tuple<i64, str, f64>) -> tuple<f64, i64> => slice{closed: .end}(row, 10, null, -2)
const fn fixed(xs: list<i64, 4>) -> list<i64, 3> => slice{closed: .both}(xs, 0, 2)
const fn of_values(xs: list<i64>, how: ClosedEnds) -> list<i64> => slice{closed: how}(xs, 0, 2)
const fn of_text(text: str) -> str => slice(text, 1)
const fn by_value(row: tuple<i64, str>, how: ClosedEnds) -> tuple<str> => slice{closed: how}(row, 1) #! type/tuple.index EXPR-35
const fn no_option(row: tuple<i64, str>) -> tuple<str> => slice{closed: 3}(row, 1) #! type/type.mismatch EXPR-5
const fn unknown(row: tuple<i64, str>) -> tuple<str> => slice(row, nope: 1) #! name/argument.unknown EXPR-2
const fn too_many(row: tuple<i64, str>) -> tuple<str> => slice(row, 1, 2, 3, 4) #! type/argument.unexpected FN-18
"#,
    );
    let walks: [(&str, &[i64]); 7] = [
        ("end", &[1, 2]),
        ("both", &[0, 1, 2]),
        ("neither", &[1]),
        ("begin", &[0, 1]),
        ("stepped", &[0, 2]),
        ("moved", &[2, 0]),
        ("fixed", &[0, 1, 2]),
    ];
    for (name, positions) in walks {
        assert_eq!(taken(&checked, name), positions, "{name}");
    }
}

/// GEN-19f, condition 3: a slice of any other type is a call of the program's
/// candidates, which say themselves what a step of 0 is.
#[test]
fn a_type_of_a_program_has_the_slices_of_its_candidate() {
    let checked = sliced(
        r#"module m
impl const fn slice{closed: ClosedEnds = .begin}(
    sequence: Track, begin: i64? = null, end: i64? = null, step: i64 = 1,
) -> Track => Track(points: slice{closed: closed}(sequence.points, begin, end, step))
struct Track { points: list<f64> }
struct Plain { value: i64 }
const fn from(track: Track, n: i64) -> Track => track[n:]
const fn every(track: Track) -> Track => track[::2]
const fn still(track: Track) -> Track => track[::0]
const fn point(track: Track) -> f64 => track[1:].points[0]
const fn none(plain: Plain) -> i64 {
    let some = plain[1:] #! operator/operator.no_candidate EXPR-35
    return 1
}
const fn of_a_dict(entries: dict<str, i64>) -> i64 {
    let some = entries[1:] #! operator/operator.no_candidate EXPR-35
    return 1
}
"#,
    );
    for name in ["from", "every", "still", "point"] {
        assert_eq!(candidate_calls(&checked, name), 1, "{name}");
    }
}

/// GEN-19f, condition 2, GEN-38: no slice selects a candidate that names a
/// type whose slices are core's. One generic in the type is accepted, and is
/// none for those types (condition 1). A dictionary has no slice of core's.
#[test]
fn a_candidate_for_a_type_of_the_language_rejects() {
    sliced(
        r#"module m
struct Track { points: list<f64> }
impl const fn slice{closed: ClosedEnds = .begin}(sequence: str, begin: i64? = null) -> i64 => 1 #! operator/impl.index GEN-38
impl const fn slice{closed: ClosedEnds = .begin}(sequence: bytes?, begin: i64? = null) -> i64 => 1 #! operator/impl.index GEN-38
impl const fn slice{closed: ClosedEnds = .begin}(sequence: list<Track>, begin: i64? = null) -> i64 => 1 #! operator/impl.index GEN-38
impl const fn slice{closed: ClosedEnds = .begin}(sequence: list<Track, 2>, begin: i64? = null) -> i64 => 1 #! operator/impl.index GEN-38
impl const fn slice{closed: ClosedEnds = .begin}(sequence: tuple<i64>, begin: i64? = null) -> i64 => 1 #! operator/impl.index GEN-38
impl const fn slice{closed: ClosedEnds = .begin}(sequence: result<list<i64>, error>, begin: i64? = null) -> i64 => 1 #! operator/impl.index GEN-38
impl fn slice{closed: ClosedEnds = .begin}(sequence: rolling_window<f64, 3>, begin: i64? = null) -> i64 => 1 #! operator/impl.index GEN-38
impl const fn slice{closed: ClosedEnds = .begin}(sequence: dict<str, i64>, begin: i64? = null, end: i64? = null, step: i64 = 1) -> i64 => 1
impl const fn slice<T>{closed: ClosedEnds = .begin}(sequence: T, begin: i64? = null, end: i64? = null, step: i64 = 1) -> i64 => 1
const fn of_core(text: str, xs: list<i64>, row: tuple<i64, str>) -> tuple<str, list<i64>, tuple<str>> => (text[1:], xs[1:], row[1:])
const fn of_program(entries: dict<str, i64>, track: Track) -> i64 => entries[1:] + track[1:]
"#,
    );
}

/// GEN-38: a wrapper's list owns the brackets and slices.
#[test]
fn candidates_for_a_wrapped_list_are_rejected() {
    // The pinned core has no setitem_ identity. Supply it in its own core part.
    let identity = "module core part test_index_write\n\
                    export operator setitem_<C, K, V>(container: C, key: K, value: V)\n";
    // FN-1: atomic parameters are admitted in temporal candidates.
    for ty in [
        "list<i64>?",
        "atomic<list<i64>>",
        "atomic<list<i64>?>",
        "atomic<result<list<i64>, error>>",
    ] {
        let source = format!(
            r#"module m
impl fn slice{{closed: ClosedEnds = .begin}}(sequence: {ty}, begin: i64? = null, end: i64? = null, step: i64 = 1) -> list<i64> {{ when {{ return [] }} }} #! operator/impl.index GEN-38
impl fn getitem_(container: {ty}, key: i64?) -> i64 {{ when {{ return 0 }} }} #! operator/impl.index GEN-38
impl fn setitem_(container: {ty}, key: i64?, value: i64?) {{ when {{}} }} #! operator/impl.index GEN-38
"#,
        );
        let mut files = vec![
            ("m.hgl", source.as_str()),
            ("test_index_write.hgl", identity),
        ];
        files.extend(hgl_analyser::CORE_FILES);
        let checked = marked(&files);
        assert!(
            checked
                .report
                .contains("the slices of `list<i64>` are core's own"),
            "{}",
            checked.report
        );
    }
}

/// EXPR-35, UNIT-2: in the step `a::b` is a name of the module `a`, and an
/// alias that no import declares is reported as anywhere (#3212).
#[test]
fn an_unknown_alias_in_a_step_is_reported() {
    sliced(
        r#"module m
const fn f(xs: list<i64>) -> list<i64> => xs[::nothing::step] #! name/alias.unknown UNIT-2
const fn g(xs: list<i64>) -> list<i64> => xs[0:1:nothing::step] #! name/alias.unknown UNIT-2
"#,
    );
}

/// EXPR-35, conditions 7 and 8: a slice is no place, and one of an input is a
/// value that reads it whole, and no endpoint.
#[test]
fn a_slice_is_a_value_and_no_place_or_endpoint() {
    sliced(
        r#"module m
const fn change(var xs: list<i64>) { xs[0] = 1 }
const fn given(var xs: list<i64>) { change(xs[1:]) } #! type/argument.place FN-15
const fn element(var rows: list<list<i64>>) { change(rows[1:][0]) } #! type/argument.place FN-15
fn tests(xs: list<i64>) -> bool {
    when valid(xs[1:3]) { return modified(xs[1:3]) } #! phase/endpoint.argument TIME-9; phase/endpoint.argument TIME-9
}
fn admitted(row: tuple<i64, str>) -> str {
    when all_valid(row) { return row[1:][0] }
}
fn partly(row: tuple<i64, str>) -> str {
    when { return row[1:][0] } #! phase/payload.unguarded TIME-1
}
fn designated(ref xs: list<i64>) -> i64 {
    when { return xs[1:][0] } #! phase/ref.read FN-16
}
"#,
    );
}

/// UNIT-13: a slice in a constant and in a default. One of a tuple calls
/// nothing. An end that a call computes is its value, also where a loop does,
/// and one whose loop takes more steps than a read may decides no tuple.
#[test]
fn a_slice_stands_in_a_constant_and_a_default() {
    sliced(
        r#"module m
const ROW: tuple<i64, str, i64> = (1, "a", 3)
const REST: tuple<str, i64> = ROW[1:]
const NAME: str = "abcdef"[1:3]
const THREE: list<i64, 3> = [1, 2, 3]
const TWO: list<i64, 2> = THREE[1:]
const ENDS: tuple<i64, i64> = (1, 2)
const fn one() -> i64 => 1
const ONE: i64 = one()
const fn counted(top: i64) -> i64 {
    var n = 0
    while n < top { n += 1 }
    return n
}
const COUNTED: i64 = counted(1)
const LONG: i64 = counted(100_000)
struct Options { row: tuple<str> = ROW[1:2] }
const fn given(row: tuple<i64> = ROW[2:], name: str = NAME[1:]) -> str => name
const fn defaults() -> str => given() + Options().row[0]
const fn by_part() -> tuple<str> => ROW[ENDS[0]:ENDS[1]]
const fn by_call() -> tuple<str, i64> => ROW[ONE:]
const fn by_loop() -> tuple<str, i64> => ROW[COUNTED:]
const fn by_long_loop() -> tuple<str, i64> => ROW[LONG:] #! type/tuple.index EXPR-35
const fn failing() -> tuple<str, i64> => ROW[THREE[7]:] #! type/constant.failure ERR-9; type/list.index EXPR-7
"#,
    );
}

/// GEN-21h, condition 1: which slice each row of the table is, by its type.
/// `a_const_input` is an ordinary value.
#[test]
fn a_slice_in_a_graph_is_what_the_table_says() {
    sliced(
        r#"module m
fn fixed(xs: list<i64, 3>) -> list<i64, 2> => xs[-2:]
fn fixed_unsized(xs: list<i64, 3>) -> list<i64> => xs[:2] #! type/type.mismatch EXPR-5
fn fixed_wrong(xs: list<i64, 3>) -> list<i64, 2> => xs[:1] #! type/type.mismatch EXPR-5
fn row(price: f64, name: str) -> tuple<str, f64> => (price, name)[::-1]
fn built(xs: list<i64, 3>, const n: i64) -> list<i64> => xs[:n]
fn built_sized(xs: list<i64, 3>, const n: i64) -> list<i64, 2> => xs[:n] #! type/type.mismatch TYPE-10
fn live(xs: list<i64, 3>, n: i64) -> list<i64> => xs[:n]
fn live_sized(xs: list<i64, 3>, n: i64) -> list<i64, 2> => xs[:n] #! type/type.mismatch TYPE-10
fn unsized(xs: list<i64>) -> list<i64> => xs[1:]
fn atomic_list(xs: atomic<list<i64>>, n: i64) -> list<i64> => xs[1:n]
fn atomic_sized(xs: atomic<list<i64>>) -> list<i64, 2> => xs[:2] #! type/type.mismatch TYPE-10
fn window(xs: rolling_window<i64, 3>, n: i64) -> list<i64> => xs[:n]
fn text(text: str, n: i64) -> str => text[:n]
fn octets(data: bytes) -> bytes => data[1:]
fn ordinary_text(n: i64) -> str => "abc"[:n]
fn named_row(row: tuple<i64, str>) -> tuple<str> => slice(row, 1)
fn named_fixed(xs: list<i64, 3>) -> list<i64, 2> => slice(xs, 1)
fn named_closed(xs: list<i64, 3>) -> list<i64, 2> => slice{closed: .both}(xs, 0, 1)
fn nothing(row: tuple<i64>) -> tuple<> => row[1:]
fn a_const_input(const row: tuple<i64, str>, const text: str) -> str => row[1:][0] + text[1:]
"#,
    );
}

/// TYPE-10, GEN-21h: a type can name any length, and no position of one is
/// written out where a slice is read.
#[test]
fn a_slice_in_a_graph_of_the_longest_list_is_read() {
    sliced(
        r#"module m
fn clip(xs: list<i64, 9223372036854775807>, const n: i64) -> list<i64> => xs[:n]
fn named(xs: list<i64, 9223372036854775807>, const k: i64) -> list<i64> => slice(xs, step: k)
fn pair(xs: list<i64, 9223372036854775807>) -> list<i64, 2> => xs[:2]
fn all(xs: list<i64, 9223372036854775807>) -> list<i64, 9223372036854775807> => xs[:]
"#,
    );
}

/// GEN-7, GEN-21h: where the size is generic, the ends that are no constants
/// are judged in the declaration, and the slice is a `list<T>`.
#[test]
fn a_slice_in_a_graph_of_a_generic_size_is_judged_where_it_is_written() {
    sliced(
        r#"module m
fn built<N>(xs: list<i64, N>, const n: i64) -> list<i64> => xs[:n]
fn named<N>(xs: list<i64, N>, const n: i64) -> list<i64> => slice(xs, end: n)
fn of_three(xs: list<i64, 3>) -> list<i64> => built(xs, 2) + named(xs, 1)
fn sized<N>(xs: list<i64, N>, const n: i64) -> list<i64, 2> => xs[:n] #! type/type.mismatch TYPE-10
fn text<N>(xs: list<i64, N>) -> list<i64> => xs[:"a"] #! type/type.mismatch EXPR-5
fn zero<N>(xs: list<i64, N>, const n: i64) -> list<i64> => xs[:n:0] #! type/slice.step EXPR-35
"#,
    );
}

/// GEN-21h, condition 4: an end is a connection by what its block gives, a
/// local of the block among them, and the call is lifted with the list whole.
#[test]
fn a_slice_in_a_graph_is_lifted_by_an_end_that_a_block_gives() {
    let checked = sliced(
        r#"module m
fn inner(xs: list<i64, 3>, n: i64) -> list<i64> => xs[:{
    let end = n + 1
    end
}]
"#,
    );
    let mut lifted = 0;
    walk_statement_nodes(&body(&checked, "inner").statements, &mut |node| {
        if let Node::Expression(value) = node {
            assert!(!matches!(value.kind, ExprKind::ListComprehension { .. }));
            lifted += usize::from(
                matches!(
                    &value.kind,
                    ExprKind::Call {
                        form: Form::Slice,
                        ..
                    }
                ) && value.is_lifted(),
            );
        }
    });
    assert_eq!(lifted, 1);
}

/// GEN-21h, GEN-7: a candidate that a test declares has each graph's instance
/// read its destinations again. The slice keeps the size it has.
#[test]
fn a_slice_in_a_graph_keeps_its_size_beside_a_tests_candidate() {
    sliced(
        r#"module m
test candidate {
    impl const fn getitem_<C>(container: C, key: i64) -> i64 => 0
    assert true
}
fn fixed(xs: list<f64, 3>) -> list<f64, 2> => xs[-2:]
fn turned(xs: list<f64, 3>) -> list<f64, 3> => xs[::-1]
fn named(xs: list<f64, 3>) -> list<f64, 2> => slice(xs, 1)
fn counted(xs: list<f64, 3>) -> i64 => len(xs[1:])
fn built(xs: list<f64, 3>, const n: i64) -> list<f64> => xs[n:]
fn row(row: tuple<f64, i64>) -> tuple<i64> => row[1:]
test slices {
    assert eval fixed(xs: [[1.0, 2.0, 3.0]]) == [[2.0, 3.0]]
    assert eval turned(xs: [[1.0, 2.0, 3.0]]) == [[3.0, 2.0, 1.0]]
    assert eval named(xs: [[1.0, 2.0, 3.0]]) == [[2.0, 3.0]]
    assert eval counted(xs: [[1.0, 2.0, 3.0]]) == [2]
    assert eval built(xs: [[1.0, 2.0, 3.0]], n: 1) == [[2.0, 3.0]]
    assert eval row(row: [(1.0, 1)]) == [(1,)]
}
"#,
    );
}

/// GEN-21h, conditions 2, 3, 4 and 6: what a slice in a graph takes no
/// connection of. The first two rows select through a `T?`.
#[test]
fn a_slice_in_a_graph_rejects_what_it_cannot_read() {
    sliced(
        r#"module m
fn live_row(row: tuple<i64, str>, n: i64) -> tuple<i64> => row[:n] #! phase/connection.as_constant FN-3
fn ordinary_row(n: i64) -> tuple<i64> => (1, "a")[:n] #! phase/connection.as_constant FN-3
fn built_row(row: tuple<i64, str>, const n: i64) -> tuple<i64> => row[:n] #! type/tuple.index EXPR-35
fn null_fixed(xs: list<i64, 3>?) -> list<i64, 2> => xs[1:]
fn null_row(row: tuple<i64, str>?) -> tuple<str> => row[1:]
fn null_list(xs: list<i64>?) -> list<i64> => xs[1:] #! type/type.mismatch GEN-21
fn null_live(n: i64, xs: list<i64, 3>?) -> list<i64> => xs[:n] #! type/type.mismatch GEN-21
fn null_text(text: str?) -> str => text[1:] #! type/type.mismatch GEN-21
fn failed_text(text: result<str, error>) -> str => text[1:] #! type/type.mismatch GEN-21
fn null_end(xs: list<i64>, n: i64? = null) -> list<i64> => xs[:n]
fn null_step(xs: list<i64>, k: i64?) -> list<i64> => xs[::k] #! type/type.mismatch ERR-12
fn null_fixed_step(xs: list<i64, 3>, k: i64?) -> list<i64> => xs[::k] #! type/type.mismatch ERR-12
fn zero(xs: list<i64>) -> list<i64> => xs[::0] #! type/slice.step EXPR-35
fn zero_fixed(xs: list<i64, 3>) -> list<i64, 0> => xs[::0] #! type/slice.step EXPR-35
fn of_text(xs: list<i64, 3>, n: str) -> list<i64> => xs[:n] #! type/type.mismatch EXPR-5
"#,
    );
}

/// GEN-21h, condition 4, GEN-19f: a slice of a program's own type by a
/// connection is the lifted call of its candidate. The brackets are
/// `Form::Slice`, which waits for a part written whose type has no `?` and
/// takes an invalid `i64?` end as null; the call by name is `Form::Named`,
/// which follows FN-11 alone (condition 5).
#[test]
fn a_slice_of_a_programs_own_type_by_a_connection_is_lifted() {
    let checked = sliced(
        r#"module m
struct Track { points: list<f64> }
impl const fn slice{closed: ClosedEnds = .begin}(sequence: Track, begin: i64? = null, end: i64? = null, step: i64 = 1) -> Track => sequence
fn by_end(n: i64, const t: Track) -> Track => t[:n]
fn by_begin(n: i64, const t: Track) -> Track => t[n:]
fn by_step(k: i64, const t: Track) -> Track => t[::k]
fn by_both(n: i64, k: i64, const t: Track) -> Track => t[:n:k]
fn by_nullable(const t: Track, n: i64?) -> Track => t[:n]
fn by_null_step(const t: Track, k: i64?) -> Track => t[::k] #! type/type.mismatch ERR-12
fn by_sum(n: i64, const t: Track) -> Track => t[:n + 1]
fn connected(t: Track) -> Track => t[1:]
fn in_an_instance<T>(n: i64, const t: T) -> T => t[:n]
fn of_a_track(n: i64, const t: Track) -> Track => in_an_instance(n, t)
fn named(n: i64, k: i64, const t: Track) -> Track => slice(t, end: n, step: k)
fn configured(const n: i64, const t: Track) -> Track => t[:n]
fn in_a_node(n: i64, const t: Track) -> Track {
    when { return t[:n] }
}
"#,
    );
    for name in ["by_end", "by_begin", "by_step", "by_both", "connected"] {
        assert_eq!(slice_forms(&checked, name), [Form::Slice], "{name}");
    }
    assert_eq!(slice_forms(&checked, "named"), [Form::Named]);
}

/// The form of each call of `slice` in the function `name` of module `m`.
fn slice_forms(checked: &Checked, name: &str) -> Vec<Form> {
    let mut forms = Vec::new();
    walk_statement_nodes(&body(checked, name).statements, &mut |node| {
        if let Node::Expression(Expr {
            kind: ExprKind::Call { form, .. },
            ..
        }) = node
            && matches!(form, Form::Slice | Form::Named)
        {
            forms.push(*form);
        }
    });
    forms
}

/// GEN-21h, condition 4, GEN-7e, GEN-7g: a part of a known type can be a
/// connection in one instance and an ordinary value in another. Brackets are read again in
/// each.
#[test]
fn a_slice_by_a_part_whose_category_an_instance_settles_is_read_there() {
    let source = |result: &str, row: &str, slice: &str| {
        format!(
            r#"module m
struct Track {{ points: list<f64> }}
impl const fn slice{{closed: ClosedEnds = .begin}}(sequence: Track, begin: i64? = null, end: i64? = null, step: i64 = 1) -> Track => sequence
operator pick<T>(value: T, late: bool) -> i64
impl const fn pick(value: list<i64>, late: bool) -> i64 => 1
impl fn pick(value: list<f64>, late: bool) -> i64 {{ when valid(late) {{ if late {{ return 1 }} }} }}
operator held<T>(value: T) -> {result}
impl const fn held(value: list<i64>) -> {result} => {row}
impl fn held(value: list<f64>) -> {result} {{ when valid(value) {{ return {row} }} }}

fn cut<T>() -> {result} requires pick(list<T>, bool) -> i64 && held(list<T>) -> {result} {{
    let empty: list<T> = []
    let row: {result} = {row}
    let other = held(empty)
    let n = pick(empty, false)
    let k = pick(empty, true)
    return {slice}
}}

fn ordinary() -> {result} => cut<i64>()
fn temporal() -> {result} => cut<f64>()
"#
        )
    };
    for (result, row) in [
        ("Track", "Track(points: [1.0])"),
        ("list<i64>", "[1, 2]"),
        ("str", "\"ab\""),
    ] {
        for slice in [
            "row[:n:k]",
            "row[n:]",
            "row[::k]",
            "row[:n + 1]",
            "other[1:]",
        ] {
            sliced(&source(result, row, slice));
        }
        sliced(&source(result, row, "slice(row, end: n, step: k)"));
        sliced(&source(result, row, "row[1:]"));
    }
}

/// The module of EXPR-35, with the two rejections it lists.
#[test]
fn the_specifications_module_is_read_as_it_says() {
    let text = include_str!("../../../hgl_parser/tests/fixtures/slices/slices.hgl");
    let text = text
        .replace(
            "return row[::0]",
            "return row[::0] #! type/slice.step EXPR-35",
        )
        .replace(
            "return row[:n]",
            "return row[:n] #! type/tuple.index EXPR-35",
        );
    assert_eq!(text.matches("#!").count(), 2);
    sliced(&text);
}

/// Without core's `slice`, one of a tuple, and of a fixed-size list where one
/// is expected, is read: it calls nothing. Any other is refused once, with
/// what else is wrong in it.
#[test]
fn a_slice_that_calls_waits_for_cores_operator() {
    let checked = without_cores_slice(concat!(
        "const fn row(row: tuple<i64, str>) -> tuple<str> => row[1:]\n",
        "const fn fixed(xs: list<i64, 3>) -> list<i64, 2> => xs[1:]\n",
        "const fn text(text: str) -> str => text[1:]\n",
        "const fn step(xs: list<i64>) -> list<i64> => xs[::0]\n",
        "const fn unknown(xs: list<i64>) -> list<i64> => xs[lost:]\n",
        "test slices {\n",
        "    assert [1, 2, 3][1:3] == [2, 3]\n",
        "}\n",
        "const fn default(text: str, n: i64 = [1, 2][1:][0]) -> i64 => n\n",
        "const fn turned(xs: list<i64>) -> list<i64> => xs[::-1][1:3]\n",
        "const fn unknown_step(xs: list<i64>, a: i64) -> list<i64> => xs[a::lost]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:36 local:type/slice.unsupported GEN-19",
            "m.hgl:5:46 local:type/slice.unsupported GEN-19",
            "m.hgl:5:51 type/slice.step EXPR-35",
            "m.hgl:6:49 local:type/slice.unsupported GEN-19",
            "m.hgl:6:52 name/name.unknown UNIT-10",
            "m.hgl:8:12 local:type/slice.unsupported GEN-19",
            "m.hgl:10:38 local:type/slice.unsupported GEN-19",
            "m.hgl:11:48 local:type/slice.unsupported GEN-19",
            "m.hgl:11:48 local:type/slice.unsupported GEN-19",
            "m.hgl:12:62 local:type/slice.unsupported GEN-19",
            "m.hgl:12:68 name/name.unknown UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// Two slices that wait in one declaration, the one in a default, are two
/// reports.
#[test]
fn a_default_and_its_body_each_report_their_slice() {
    let checked = without_cores_slice(
        "const fn head(text: str, n: i64 = [1, 2][1:][0]) -> str => text[:n]\n",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:35 local:type/slice.unsupported GEN-19",
            "m.hgl:2:60 local:type/slice.unsupported GEN-19",
        ],
        "{}",
        checked.report
    );
}

/// GEN-14, EXPR-35: a slice in or after a run that reads two ways, `a<b>(c)`,
/// is reported for the reading taken alone, once.
#[test]
fn a_slice_of_an_undecided_run_is_reported_once() {
    let checked = without_cores_slice(concat!(
        "struct Box<T> { rows: list<T> }\n",
        "const fn built(c: list<i64>) -> bool => Box<Box>(c)[1:3] == c\n",
        "const fn compared(a: i64, b: i64, c: list<i64>) -> bool => a<b>(c)[1:3]\n",
        "const fn split(a: i64, b: i64, c: list<i64>) -> bool => a<c[1:3]>(b)\n",
        "const fn unbound(b: i64, c: list<i64>) -> bool => nothing<b>(c)[1:3]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:41 local:type/slice.unsupported GEN-19",
            "m.hgl:3:45 type/generic.argument_count GEN-2",
            "m.hgl:3:50 type/argument.unexpected TYPE-5",
            "m.hgl:4:63 operator/operator.no_candidate OPS-2",
            "m.hgl:4:64 local:type/slice.unsupported GEN-19",
            "m.hgl:5:58 operator/operator.no_candidate OPS-2",
            "m.hgl:5:59 local:type/slice.unsupported GEN-19",
            "m.hgl:5:65 operator/operator.no_candidate OPS-2",
            "m.hgl:6:51 name/name.unknown UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-14, EXPR-35: a run that reads two ways is sliced as the reading that
/// its names choose, a call or a comparison.
#[test]
fn a_slice_of_an_undecided_run_is_of_the_reading_chosen() {
    sliced(
        r#"module m
struct Box<T> { rows: list<T> }
const fn same<T>(xs: list<T>) -> list<T> => xs
const fn called(c: list<i64>) -> list<i64> => same<i64>(c)[1:3]
const fn field(c: list<i64>) -> list<i64> => Box<i64>(rows: c).rows[1:3]
const fn split(a: i64, b: i64, c: list<i64>) -> bool => a<c[1:3][0] && b>(a)
const fn compared(a: i64, b: i64, c: list<i64>) -> bool => a<b>(c)[1:3] #! operator/operator.no_candidate OPS-2
const fn built(c: list<i64>) -> list<i64> => Box<i64>(rows: c)[1:3] #! operator/operator.no_candidate EXPR-35
const fn unbound(b: i64, c: list<i64>) -> bool => nothing<b>(c)[1:3] #! name/name.unknown UNIT-10
const fn inside(a: i64, b: i64, c: list<i64>) -> bool => a<c[1:3]>(b) #! operator/operator.no_candidate OPS-2; operator/operator.no_candidate OPS-2
"#,
    );
}

/// GEN-5, EXPR-35's table: an operator's operand is a `list<T, M>` where the
/// place its candidate gives it expects one, and a `list<T>` elsewhere.
#[test]
fn a_fixed_list_slice_is_fixed_for_a_candidate_that_takes_one() {
    let checked = sliced(
        r#"module m
const FROM: i64 = 1
operator take(xs: list<i64, 2>) -> i64
impl const fn take(xs: list<i64, 2>) -> i64 => xs[0]
operator any_of<T>(xs: T) -> i64
impl const fn any_of(xs: list<i64, 2>) -> i64 => 2
impl const fn any_of(xs: list<i64>) -> i64 => 0
operator joined(xs: list<i64, 2>, ys: list<i64>) -> i64
impl const fn joined(xs: list<i64, 2>, ys: list<i64>) -> i64 => xs[0]
const fn taken(xs: list<i64, 3>) -> i64 => take(xs[:2])
const fn turned(xs: list<i64, 3>) -> i64 => take((xs[::-2]))
const fn named(xs: list<i64, 3>) -> i64 => take(slice(xs, FROM))
const fn both(xs: list<i64, 3>) -> i64 => joined(xs[1:], xs[1:])
const fn chosen(xs: list<i64, 3>, c: bool) -> i64 => take(if c { xs[:2] } else { xs[1:] })
const fn inside(xs: list<i64, 3>) -> i64 => take(if any_of(xs[:1]) == 0 { xs[:2] } else { xs[1:] })
const fn in_a_block(xs: list<i64, 3>, c: bool) -> i64 => take(if c {
    let by = xs[2:]
    let least = by[0]
    slice(xs, end: 2)
} else { xs[1:] })
const fn still_chosen(xs: list<i64, 3>, c: bool) -> i64 => take(if c { xs[:2] } else { xs[::0] }) #! type/slice.step EXPR-35
const fn fewer_chosen(xs: list<i64, 3>, c: bool) -> i64 => take(if c { xs[:2] } else { xs[2:] }) #! operator/operator.no_candidate GEN-5
operator maybe(xs: list<i64, 2>?) -> i64
impl const fn maybe(xs: list<i64, 2>?) -> i64 => 1
operator every(xs: list<i64>) -> i64
impl const fn every(xs: list<i64>) -> i64 => 1
operator whatever<T>(xs: T) -> i64
impl const fn whatever<T>(xs: T) -> i64 => 1
const fn beside(xs: list<i64, 3>, ys: list<i64, 2>, c: bool) -> i64 => take(if c { ys } else { xs[:2] }) + any_of(if c { xs[1:] } else { ys })
const fn or_null(xs: list<i64, 3>, c: bool) -> i64 => maybe(if c { null } else { xs[:2] }) + maybe(if c { xs[1:] })
const fn within(xs: list<i64, 3>, ys: list<i64, 2>, c: bool) -> i64 => maybe(if c { if xs[0] == 1 { ys } else { xs[:2] } } else { if xs[0] == 2 { null } else { xs[1:] } })
const fn unsized_beside(xs: list<i64, 3>, ys: list<i64, 2>, c: bool) -> i64 => every(if c { ys } else { xs[1:] }) #! operator/operator.no_candidate GEN-5; type/type.mismatch CTRL-10
const fn placeless(xs: list<i64, 3>, ys: list<i64, 2>, c: bool) -> i64 => whatever(if c { ys } else { xs[:2] }) #! operator/operator.no_candidate GEN-5; type/type.mismatch CTRL-10
const fn fewer_beside(xs: list<i64, 3>, ys: list<i64, 2>, c: bool) -> i64 => take(if c { ys } else { xs[2:] }) #! operator/operator.no_candidate GEN-5; type/type.mismatch CTRL-10
const fn fewer_or_null(xs: list<i64, 3>, c: bool) -> i64 => maybe(if c { null } else { xs[2:] }) #! operator/operator.no_candidate GEN-5
const fn null_for_none(xs: list<i64, 3>, c: bool) -> i64 => take(if c { null } else { xs[:2] }) #! operator/operator.no_candidate GEN-5
const fn text_beside(xs: list<i64, 3>, ys: list<str, 2>, c: bool) -> i64 => take(if c { ys } else { xs[:2] }) #! operator/operator.no_candidate GEN-5; type/type.mismatch CTRL-10
const fn of_nullable(xs: list<i64, 3>?) -> i64 => take(xs[:2])
const fn generic<const N: i64>(xs: list<i64, 3>) -> i64 => take(xs[N:])
const fn instance(xs: list<i64, 3>) -> i64 => generic<1>(xs)
const fn unsized(xs: list<i64, 3>, n: i64) -> i64 => any_of(xs[n:])
const fn fewer(xs: list<i64, 3>) -> i64 => take(xs[2:]) #! operator/operator.no_candidate GEN-5
const fn by_value(xs: list<i64, 3>, n: i64) -> i64 => take(xs[n:]) #! operator/operator.no_candidate GEN-5
const fn still(xs: list<i64, 3>) -> i64 => take(xs[::0]) #! type/slice.step EXPR-35
const fn unknown(xs: list<i64, 3>) -> i64 => take(xs[lost:]) #! name/name.unknown UNIT-10
fn in_a_hook(xs: list<i64, 3>) -> i64 {
    when all_valid(xs) { return take(xs[:2]) }
}
fn unguarded(xs: list<i64, 3>) -> i64 {
    when { return take(xs[:2]) } #! phase/payload.unguarded TIME-1
}
"#,
    );
    assert_eq!(taken(&checked, "taken"), [0, 1]);
    assert_eq!(taken(&checked, "chosen"), [0, 1, 1, 2]);
    assert_eq!(taken(&checked, "turned"), [2, 0]);
    assert_eq!(taken(&checked, "named"), [1, 2]);
    assert_eq!(taken(&checked, "both"), [1, 2]);
    assert_eq!(candidate_calls(&checked, "taken"), 1);
    // `joined`, and core's `slice` for the unsized list.
    assert_eq!(candidate_calls(&checked, "both"), 2);
    assert_eq!(candidate_calls(&checked, "unsized"), 2);
}

/// The same with a core that declares no `slice`: a fixed-size slice calls nothing.
#[test]
fn a_fixed_list_slice_for_a_candidate_needs_no_operator_of_cores() {
    let checked = without_cores_slice(concat!(
        "operator take(xs: list<i64, 2>) -> i64\n",
        "impl const fn take(xs: list<i64, 2>) -> i64 => xs[0]\n",
        "operator all(xs: list<i64>) -> i64\n",
        "impl const fn all(xs: list<i64>) -> i64 => 0\n",
        "const fn fixed(xs: list<i64, 3>) -> i64 => take(xs[:2])\n",
        "const fn unsized(xs: list<i64, 3>) -> i64 => all(xs[:2])\n",
        "const fn chosen(xs: list<i64, 3>, c: bool) -> i64 => take(if c { xs[:2] } else { xs[1:] })\n",
        "const fn within(xs: list<i64, 3>, c: bool) -> i64 => take(if c { [1, 2] } else { if xs[0] == 1 { xs[:2] } else { (xs[::2]) } })\n",
        "const fn neither(xs: list<i64, 3>, c: bool) -> i64 => all(if c { [1, 2] } else { xs[1:] })\n",
        "const fn fewer(xs: list<i64, 3>, c: bool) -> i64 => take(if c { xs[:2] } else { xs[2:] })\n",
        "const fn direct(xs: list<i64, 3>) -> i64 => take(xs[2:])\n",
        "const fn beside(xs: list<i64, 3>, ys: list<i64, 2>, c: bool) -> i64 => take(if c { ys } else { xs[:2] })\n",
        "const fn before(xs: list<i64, 3>, ys: list<i64, 2>, c: bool) -> i64 => take(if c { xs[1:] } else { ys })\n",
        "operator maybe(xs: list<i64, 2>?) -> i64\n",
        "impl const fn maybe(xs: list<i64, 2>?) -> i64 => 1\n",
        "const fn or_null(xs: list<i64, 3>, c: bool) -> i64 => maybe(if c { null } else { xs[:2] })\n",
        "const fn null_after(xs: list<i64, 3>, c: bool) -> i64 => maybe(if c { xs[1:] } else { null })\n",
        "const fn or_left(xs: list<i64, 3>, c: bool, ys: list<i64, 2>?) -> i64 => maybe(if c { ys } else { xs[:2] })\n",
        "const fn no_else(xs: list<i64, 3>, c: bool) -> i64 => maybe(if c { xs[1:] })\n",
    ));
    for (name, positions) in [
        ("beside", [0, 1]),
        ("before", [1, 2]),
        ("or_null", [0, 1]),
        ("null_after", [1, 2]),
        ("or_left", [0, 1]),
        ("no_else", [1, 2]),
    ] {
        assert_eq!(taken(&checked, name), positions, "{name}");
    }
    let slice = |at: &str| format!("m.hgl:{at} local:type/slice.unsupported GEN-19");
    assert_eq!(taken(&checked, "chosen"), [0, 1, 1, 2]);
    assert_eq!(
        checked.summary(),
        [
            slice("7:50"),
            slice("10:82"),
            "m.hgl:11:53 operator/operator.no_candidate GEN-5".to_owned(),
            slice("11:65"),
            slice("11:81"),
            "m.hgl:12:45 operator/operator.no_candidate GEN-5".to_owned(),
            slice("12:50"),
        ],
        "{}",
        checked.report
    );
}

/// EXPR-3, CTRL-11: an operand is read before the candidate is known, and what
/// it assigns is assigned for the operands after it, as for any other.
#[test]
fn what_a_sliced_operand_assigns_is_read_by_a_later_one() {
    let checked = sliced(
        r#"module m
operator pick(a: list<i64, 2>, b: i64) -> i64
impl const fn pick(a: list<i64, 2>, b: i64) -> i64 => a[0] + b
operator last(a: i64, b: list<i64, 2>) -> i64
impl const fn last(a: i64, b: list<i64, 2>) -> i64 => a
operator rows(a: tuple<list<i64, 2>, i64>, b: i64) -> i64
impl const fn rows(a: tuple<list<i64, 2>, i64>, b: i64) -> i64 => b
operator good(a: result<list<i64, 2>, error>, b: i64) -> i64
impl const fn good(a: result<list<i64, 2>, error>, b: i64) -> i64 => b
operator bad(a: result<i64, list<i64, 2>>, b: i64) -> i64
impl const fn bad(a: result<i64, list<i64, 2>>, b: i64) -> i64 => b
operator plain(a: result<i64, error>, b: i64) -> i64
impl const fn plain(a: result<i64, error>, b: i64) -> i64 => b
operator loops(a: list<list<i64, 2>>, b: i64) -> i64
impl const fn loops(a: list<list<i64, 2>>, b: i64) -> i64 => b
operator names(a: dict<str, list<i64, 2>>, b: i64) -> i64
impl const fn names(a: dict<str, list<i64, 2>>, b: i64) -> i64 => b
const fn after(xs: list<i64, 3>) -> i64 {
    var y: i64
    return pick(({
        y = 7
        xs
    })[:2], y)
}
const fn before(xs: list<i64, 3>) -> i64 {
    var y: i64
    return last(y, ({ #! name/binding.unassigned EXPR-3
        y = 7
        xs
    })[:2])
}
const fn in_an_entry(xs: list<i64, 3>) -> i64 {
    var y: i64
    return rows((({
        y = 7
        xs
    })[:2], 0), y)
}
const fn in_one_branch(xs: list<i64, 3>, c: bool) -> i64 {
    var y: i64
    return pick(({
        if c { y = 7 }
        xs
    })[:2], y) #! name/binding.unassigned EXPR-3
}
const fn in_one_entry(xs: list<i64, 3>, c: bool) -> i64 {
    var y: i64
    return rows((({
        if c { y = 7 }
        xs
    })[:2], 0), y) #! name/binding.unassigned EXPR-3
}
const fn good_always(xs: list<i64, 3>, c: bool) -> i64 {
    var y: i64
    return good(ok(({
        y = 7
        xs
    })[:2]), y)
}
const fn good_branch(xs: list<i64, 3>, c: bool) -> i64 {
    var y: i64
    return good(ok(({
        if c { y = 7 }
        xs
    })[:2]), y) #! name/binding.unassigned EXPR-3
}
const fn bad_always(xs: list<i64, 3>, c: bool) -> i64 {
    var y: i64
    return bad(err(({
        y = 7
        xs
    })[:2]), y)
}
const fn bad_branch(xs: list<i64, 3>, c: bool) -> i64 {
    var y: i64
    return bad(err(({
        if c { y = 7 }
        xs
    })[:2]), y) #! name/binding.unassigned EXPR-3
}
const fn plain_always(xs: list<i64, 3>, c: bool) -> i64 {
    var y: i64
    return plain(ok(({
        y = 7
        1
    })), y)
}
const fn plain_branch(xs: list<i64, 3>, c: bool) -> i64 {
    var y: i64
    return plain(ok(({
        if c { y = 7 }
        1
    })), y) #! name/binding.unassigned EXPR-3
}
const fn names_always(xs: list<i64, 3>, c: bool) -> i64 {
    var y: i64
    return names({"a": ({
        y = 7
        xs
    })[:2]}, y)
}
const fn names_branch(xs: list<i64, 3>, c: bool) -> i64 {
    var y: i64
    return names({"a": ({
        if c { y = 7 }
        xs
    })[:2]}, y) #! name/binding.unassigned EXPR-3
}
const fn loops_branch(xs: list<i64, 3>, c: bool) -> i64 {
    var y: i64
    return loops([for i in 0..<2: ({
        if c { y = 7 }
        xs
    })[:2]], y) #! name/binding.unassigned EXPR-3
}
"#,
    );
    assert_eq!(taken(&checked, "after"), [0, 1]);
}

/// EXPR-5, EXPR-8, EXPR-35, GEN-5: an entry of a literal takes its type from
/// the entry's place, which a candidate gives, so a slice among the entries is
/// a `list<T, M>` there and calls nothing.
#[test]
fn a_fixed_list_slice_in_a_literal_is_fixed_for_a_candidate_that_takes_one() {
    let text = r#"operator pick(v: tuple<list<i64, 2>, i64>) -> i64
impl const fn pick(v: tuple<list<i64, 2>, i64>) -> i64 => v[1]
operator each_of(v: list<list<i64, 2>>) -> i64
impl const fn each_of(v: list<list<i64, 2>>) -> i64 => 1
operator deep(v: tuple<tuple<list<i64, 2>, f64>, i64>) -> i64
impl const fn deep(v: tuple<tuple<list<i64, 2>, f64>, i64>) -> i64 => 1
operator by_name(v: dict<str, list<i64, 2>>) -> i64
impl const fn by_name(v: dict<str, list<i64, 2>>) -> i64 => 1
operator by_any<T>(v: dict<str, list<T, 2>>) -> i64
impl const fn by_any<T>(v: dict<str, list<T, 2>>) -> i64 => 1
const fn any_named(xs: list<i64, 3>) -> i64 => by_any<i64>({"a": xs[:2]})
const fn row(xs: list<i64, 3>) -> i64 => pick((xs[:2], 0))
const fn listed(xs: list<i64, 3>) -> i64 => each_of([xs[:2], xs[1:]])
const fn nested(xs: list<i64, 3>) -> i64 => deep(((xs[1:], 1), 0))
const fn keyed(xs: list<i64, 3>) -> i64 => by_name({"a": xs[1:]})
const fn chosen(xs: list<i64, 3>, c: bool) -> i64 => pick(if c { (xs[:2], 0) } else { ({ xs[1:] }, 1) })
const fn beside(xs: list<i64, 3>, ys: list<i64, 2>, c: bool) -> i64 => pick((if c { ys } else { xs[:2] }, 0))
const fn listed_beside(xs: list<i64, 3>, ys: list<i64, 2>) -> i64 => each_of([ys, xs[:2]])
const fn grouped(xs: list<i64, 3>) -> i64 => pick(((xs[1:]), 0))
"#;
    let checked = without_cores_slice(text);
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    let refused = without_cores_slice(&format!(
        "{text}{}",
        "operator every(v: tuple<list<i64>, i64>) -> i64\n\
         impl const fn every(v: tuple<list<i64>, i64>) -> i64 => 1\n\
         const fn unsized(xs: list<i64, 3>) -> i64 => every((xs[:2], 0))\n\
         const fn fewer(xs: list<i64, 3>) -> i64 => pick((xs[2:], 0))\n"
    ));
    // Only the slice is refused where the candidate takes a `list<T>`.
    assert_eq!(
        refused.summary(),
        [
            "m.hgl:23:53 local:type/slice.unsupported GEN-19",
            "m.hgl:24:44 operator/operator.no_candidate GEN-5",
            "m.hgl:24:50 local:type/slice.unsupported GEN-19",
        ],
        "{}",
        refused.report
    );
    let walks: [(&str, &[i64]); 8] = [
        ("row", &[0, 1]),
        ("listed", &[0, 1, 1, 2]),
        ("nested", &[1, 2]),
        ("keyed", &[1, 2]),
        ("chosen", &[0, 1, 1, 2]),
        ("beside", &[0, 1]),
        ("listed_beside", &[0, 1]),
        ("grouped", &[1, 2]),
    ];
    for (name, positions) in walks {
        assert_eq!(taken(&checked, name), positions, "{name}");
        assert_eq!(candidate_calls(&checked, name), 1, "{name}");
    }
    sliced(&format!(
        "module m\n{text}{}",
        r#"operator every(v: tuple<list<i64>, i64>) -> i64
impl const fn every(v: tuple<list<i64>, i64>) -> i64 => 1
const fn unsized(xs: list<i64, 3>) -> i64 => every((xs[:2], 0))
const fn fewer(xs: list<i64, 3>) -> i64 => pick((xs[2:], 0)) #! operator/operator.no_candidate GEN-5
const fn still(xs: list<i64, 3>) -> i64 => pick((xs[::0], 0)) #! type/slice.step EXPR-35
const fn fewer_listed(xs: list<i64, 3>) -> i64 => each_of([xs[:2], xs[2:]]) #! operator/operator.no_candidate GEN-5
"#
    ));
}

/// EXPR-17, ERR-2, EXPR-35, GEN-5: so is the entry of a loop form, and what
/// `ok` or `err` takes: each has the type its candidate's place gives it.
#[test]
fn a_fixed_list_slice_in_a_loop_form_or_a_tag_is_fixed_for_a_candidate() {
    let text = r#"operator each_of(v: list<list<i64, 2>>) -> i64
impl const fn each_of(v: list<list<i64, 2>>) -> i64 => 1
operator two_of(v: list<list<i64, 2>, 2>) -> i64
impl const fn two_of(v: list<list<i64, 2>, 2>) -> i64 => 1
operator take(v: result<list<i64, 2>, error>) -> i64
impl const fn take(v: result<list<i64, 2>, error>) -> i64 => 1
operator fail(v: result<i64, list<i64, 2>>) -> i64
impl const fn fail(v: result<i64, list<i64, 2>>) -> i64 => 1
operator pair(v: tuple<result<list<i64, 2>, error>, i64>) -> i64
impl const fn pair(v: tuple<result<list<i64, 2>, error>, i64>) -> i64 => 1
const fn looped(xs: list<i64, 3>) -> i64 => each_of([for i in 0..<2: xs[:2]])
const fn sized(xs: list<i64, 3>) -> i64 => two_of([for i in 0..<2: xs[:2]])
const fn chosen(xs: list<i64, 3>) -> i64 => each_of([for i in 0..<2: if i == 0 { xs[:2] } else { xs[1:] }])
const fn good(xs: list<i64, 3>) -> i64 => take(ok(xs[:2]))
const fn bad(xs: list<i64, 3>) -> i64 => fail(err(xs[1:]))
const fn branch(xs: list<i64, 3>, c: bool) -> i64 => take(if c { ok(xs[:2]) } else { ok(xs[1:]) })
const fn within(xs: list<i64, 3>) -> i64 => pair((ok(xs[:2]), 0))
"#;
    let checked = without_cores_slice(text);
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    for (name, positions) in [("good", [0, 1]), ("bad", [1, 2]), ("within", [0, 1])] {
        assert_eq!(taken(&checked, name), positions, "{name}");
    }
    for name in ["looped", "sized", "good", "bad", "branch", "within"] {
        assert_eq!(candidate_calls(&checked, name), 1, "{name}");
    }
    sliced(&format!(
        "module m\n{text}{}",
        r#"operator every(v: list<list<i64>>) -> i64
impl const fn every(v: list<list<i64>>) -> i64 => 1
operator texts(v: list<str>) -> i64
impl const fn texts(v: list<str>) -> i64 => 1
const fn unsized(xs: list<i64, 3>) -> i64 => every([for i in 0..<2: xs[:2]])
const fn text(s: str) -> i64 => texts([for i in 0..<2: s[i:]])
const fn fewer(xs: list<i64, 3>) -> i64 => each_of([for i in 0..<2: xs[2:]]) #! operator/operator.no_candidate GEN-5
const fn moving(xs: list<i64, 3>) -> i64 => each_of([for i in 0..<2: xs[i:]]) #! operator/operator.no_candidate GEN-5
const fn fewer_good(xs: list<i64, 3>) -> i64 => take(ok(xs[2:])) #! operator/operator.no_candidate GEN-5
const fn still(xs: list<i64, 3>) -> i64 => take(ok(xs[::0])) #! type/slice.step EXPR-35
"#
    ));
}

/// EXPR-35, GEN-2b: a parameter written `list<T, 2>` expects a list of two,
/// and what the slice is of says what T is, whether the call writes T or not.
#[test]
fn a_fixed_list_slice_is_fixed_for_a_generic_functions_parameter() {
    let text = r#"struct Two<T> { rows: list<T, 2> }
const fn d<T>(v: list<T, 2>) -> i64 => 1
const fn beside<T>(v: list<T, 2>, one: T) -> T => one
const fn row<T>(v: tuple<list<T, 2>, i64>) -> i64 => 1
const fn each_of<T>(v: list<list<T, 2>>) -> i64 => 1
const fn inferred(xs: list<i64, 3>) -> i64 => d(xs[:2])
const fn explicit(xs: list<i64, 3>) -> i64 => d<i64>(xs[:2])
const fn grouped(xs: list<str, 3>) -> i64 => d((xs[::-2]))
const fn with_one(xs: list<i64, 3>) -> i64 => beside(xs[1:], 3)
const fn chosen(xs: list<i64, 3>, c: bool) -> i64 => d(if c { xs[:2] } else { xs[1:] })
const fn in_a_row(xs: list<i64, 3>) -> i64 => row((xs[:2], 0))
const fn looped(xs: list<i64, 3>) -> i64 => each_of([for i in 0..<2: xs[:2]])
const fn held(xs: list<i64, 3>) -> Two<i64> => Two(rows: xs[:2])
const fn passed<T>(xs: list<T, 3>) -> i64 => d(xs[:2])
const fn instance(xs: list<i64, 3>) -> i64 => passed(xs)
const fn named<T>(v: dict<str, list<T, 2>>) -> i64 => 1
const fn keyed<K, T>(v: dict<K, list<T, 2>>, one: T) -> T => one
const fn sets<T>(v: set<list<T, 2>>) -> i64 => 1
const fn nested<T>(v: list<dict<str, list<T, 2>>>) -> i64 => 1
struct Rows<T> { rows: dict<str, list<T, 2>> }
const fn in_a_dict(xs: list<i64, 3>) -> i64 => named({"a": xs[:2]})
const fn in_an_explicit_dict(xs: list<i64, 3>) -> i64 => named<i64>({"a": xs[:2]})
const fn in_two_entries(xs: list<i64, 3>) -> i64 => keyed({"a": xs[:2], "b": xs[1:]}, 3)
const fn in_a_set(xs: list<i64, 3>) -> i64 => sets({xs[:2],})
const fn in_a_nested_dict(xs: list<i64, 3>) -> i64 => nested([{"a": xs[:2]}])
const fn in_a_field(xs: list<i64, 3>) -> Rows<i64> => Rows(rows: {"a": xs[:2]})
const fn in_a_chosen_dict(xs: list<i64, 3>, c: bool) -> i64 => named(if c { {"a": xs[:2]} } else { {"b": xs[1:]} })
const fn assigned(xs: list<i64, 3>) -> i64 {
    var y: i64
    return beside(({
        y = 7
        xs
    })[:2], y)
}
"#;
    let checked = without_cores_slice(text);
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    for (name, positions) in [
        ("inferred", &[0, 1][..]),
        ("explicit", &[0, 1]),
        ("grouped", &[2, 0]),
        ("with_one", &[1, 2]),
        ("chosen", &[0, 1, 1, 2]),
        ("in_a_row", &[0, 1]),
        ("held", &[0, 1]),
        ("in_a_dict", &[0, 1]),
        ("in_an_explicit_dict", &[0, 1]),
        ("in_two_entries", &[0, 1, 1, 2]),
        ("in_a_set", &[0, 1]),
        ("in_a_nested_dict", &[0, 1]),
        ("in_a_field", &[0, 1]),
        ("in_a_chosen_dict", &[0, 1, 1, 2]),
    ] {
        assert_eq!(taken(&checked, name), positions, "{name}");
    }
    sliced(&format!(
        "module m\n{text}{}",
        r#"const fn all<T>(v: list<T>) -> i64 => 1
const fn whole<T>(v: T) -> T => v
const fn count<const N: i64>(v: list<i64, N>) -> i64 => N
const fn unsized(xs: list<i64, 3>) -> i64 => all(xs[:2]) + len(whole(xs[1:]))
const fn fewer(xs: list<i64, 3>) -> i64 => d(xs[2:]) #! type/type.mismatch TYPE-10
const fn fewer_explicit(xs: list<i64, 3>) -> i64 => d<i64>(xs[2:]) #! type/type.mismatch TYPE-10
const fn another(xs: list<i64, 3>) -> i64 => d<str>(xs[:2]) #! type/type.mismatch EXPR-5
const fn fewer_named(xs: list<i64, 3>) -> i64 => named({"a": xs[2:]}) #! type/type.mismatch TYPE-10
const fn fewer_named_explicit(xs: list<i64, 3>) -> i64 => named<i64>({"a": xs[2:]}) #! type/type.mismatch TYPE-10
const fn uncounted(xs: list<i64, 3>) -> i64 => count(xs[:2]) #! type/type.mismatch TYPE-10
const fn unassigned(xs: list<i64, 3>) -> i64 {
    var y: i64
    return beside(one: y, v: ({ #! name/binding.unassigned EXPR-3
        y = 7
        xs
    })[:2])
}
"#
    ));
}

/// GEN-19f, conditions 1 and 2: a program's candidate that is generic in the
/// type is none for a type whose slices are core's, in brackets, by name and
/// in an instance, whatever result is asked for.
#[test]
fn a_generic_candidate_is_none_for_a_type_of_the_language() {
    sliced(
        r#"module m
struct Track { points: list<f64> }
impl const fn slice<T>{closed: ClosedEnds = .begin}(sequence: T, begin: i64? = null, end: i64? = null, step: i64 = 1) -> i64 => 1
const fn bad(s: str) -> i64 => slice(s, 1) #! operator/operator.no_candidate GEN-5
const fn bad_brackets(s: str) -> i64 => s[1:] #! type/type.mismatch EXPR-5
const fn bad_nullable(s: str?) -> i64 => slice(s, 1) #! operator/operator.no_candidate GEN-5
const fn bad_list(xs: list<i64>) -> i64 => slice(xs, 1) #! operator/operator.no_candidate GEN-5
const fn core(s: str, xs: list<i64>) -> tuple<str, list<i64>> => (slice(s, 1), slice(xs, 1))
const fn own(track: Track) -> i64 => slice(track, 1) + track[1:]
const fn of<T>(value: T) -> i64 => slice(value, 1)
const fn own_instance(track: Track) -> i64 => of(track)
const fn bad_instance() -> i64 => of("abc") #! operator/operator.no_candidate GEN-5
"#,
    );
}

/// GEN-8, GEN-19f: the types written for `slice<S, R>` are held to, and the
/// slice is judged and typed as it is without them.
#[test]
fn a_slice_by_name_with_its_types_written_is_the_slice() {
    let checked = sliced(
        r#"module m
const fn text() -> str => slice<str, str>("abc", 1)
const fn still() -> str => slice<str, str>("abc", step: 0) #! type/slice.step EXPR-35
const fn row(row: tuple<i64, str>) -> tuple<str> => slice<tuple<i64, str>, tuple<str>>(row, 1)
const fn unbound(row: tuple<i64, str>) -> str {
    let rest = slice<tuple<i64, str>, tuple<str>>(row, 1)
    return rest[0]
}
const fn still_row(row: tuple<i64, str>) -> tuple<str> => slice<tuple<i64, str>, tuple<str>>(row, step: 0) #! type/slice.step EXPR-35
const fn fixed(xs: list<i64, 3>) -> i64 {
    let two = slice<list<i64, 3>, list<i64, 2>>(xs, end: 2)
    return two[1]
}
const fn unsized(xs: list<i64, 3>) -> list<i64> => slice<list<i64>, list<i64>>(xs, 2)
const fn sized(xs: list<i64, 3>) -> list<i64> => slice<list<i64, 3>, list<i64>>(xs, 2)
const fn wrong_text(text: str) -> i64 => slice<str, i64>(text, 2) #! operator/operator.no_candidate GEN-5
const fn literal() -> list<f64> => slice<list<f64>, list<f64>>([1, 2], 1)
const fn wrong_result(row: tuple<i64, str>) -> tuple<i64> => slice<tuple<i64, str>, tuple<i64>>(row, 1) #! type/type.mismatch EXPR-5
const fn wrong_sequence(row: tuple<i64, str>) -> tuple<str> => slice<tuple<str, str>, tuple<str>>(row, 1) #! type/type.mismatch EXPR-5
const fn text_of_row(row: tuple<i64, str>) -> tuple<str> => slice<str, tuple<str>>(row, 1) #! operator/operator.no_candidate GEN-5
const fn text_of_list(xs: list<i64, 3>) -> list<i64, 2> => slice<str, list<i64, 2>>(xs, 1) #! operator/operator.no_candidate GEN-5
const fn list_of_row(row: tuple<i64, i64>) -> tuple<i64> => slice<list<i64>, tuple<i64>>(row, 1) #! operator/operator.no_candidate GEN-5
const fn sized_of_unsized(xs: list<i64, 3>) -> list<i64, 2> => slice<list<i64>, list<i64, 2>>(xs, 1) #! operator/operator.no_candidate GEN-5
"#,
    );
    assert_eq!(taken(&checked, "row"), [1]);
    assert_eq!(taken(&checked, "fixed"), [0, 1, 1]);
    for name in ["row", "unbound", "fixed"] {
        assert_eq!(candidate_calls(&checked, name), 0, "{name}");
    }
}

/// ERR-12, EXPR-35: a constant `i64?` is read as the `i64` it holds where the
/// step stands: 0 rejects as any 0 does, and null fails where the step
/// decides the elements. Where core's `slice` runs, null fails there.
#[test]
fn a_constant_step_of_a_nullable_is_read() {
    let checked = sliced(
        r#"module m
const Z: i64? = 0
const TWO: i64? = 2
const NONE: i64? = null
const fn row(row: tuple<i64, str, f64>) -> tuple<i64, f64> => row[::TWO]
const fn still(row: tuple<i64, str>) -> tuple<> => row[::Z] #! type/slice.step EXPR-35
const fn none(row: tuple<i64, str>) -> tuple<> => row[::NONE] #! type/constant.failure ERR-9
const fn listed(xs: list<i64>) -> list<i64> => xs[::TWO]
const fn still_list(xs: list<i64>) -> list<i64> => xs[::Z] #! type/slice.step EXPR-35
const fn none_list(xs: list<i64>) -> list<i64> => xs[::NONE]
const fn fixed(xs: list<i64, 3>) -> list<i64, 2> => xs[::TWO]
const fn total(values: ...i64) -> i64 => 0
const fn packed(values: ...i64) -> i64 => total(...values[::TWO])
const fn still_packed(values: ...i64) -> i64 => total(...values[::Z]) #! type/slice.step EXPR-35
const fn none_packed(values: ...i64) -> i64 => total(...values[::NONE]) #! type/constant.failure ERR-9
const fn stepped<const N: i64?>(row: tuple<i64, str>) -> i64 {
    let some = row[::N]
    return 1
}
const fn uses() -> i64 => packed(1, 2, 3) + stepped<1>((1, "a"))
const fn still_instance() -> i64 => stepped<0>((1, "a")) #! type/slice.step EXPR-35
"#,
    );
    assert_eq!(taken(&checked, "row"), [0, 2]);
    assert_eq!(taken(&checked, "fixed"), [0, 2]);
}

/// EXPR-35: a slice of a fixed-size list takes any count of its elements, and
/// is as quick to judge whatever that is. One whose count is not the size
/// expected takes none of them. The type of a tuple's slice names each of its
/// elements, so it has the bound a type has (GEN-10).
#[test]
fn a_slice_of_a_long_row_takes_what_its_type_may_name() {
    let elements = |count: usize| vec!["i64"; count].join(", ");
    let checked = sliced(&format!(
        r#"module m
const fn one(xs: list<i64, 1000000000>) -> list<i64, 1> => xs[:] #! type/type.mismatch TYPE-10
const fn first(xs: list<i64, 1000000000>) -> list<i64, 1> => xs[:1]
const fn spaced(xs: list<i64, 1000000000>) -> list<i64, 2> => xs[::-500000000]
const fn every(xs: list<i64, 1000000000>) -> list<i64, 1000000000> => xs[:]
const fn most(xs: list<i64, 4096>) -> list<i64, 4096> => xs[::-1]
const fn turned(xs: list<i64, 4097>) -> list<i64, 4097> => xs[::-1]
const fn a_long_row(row: tuple<{0}>) -> tuple<{0}> => row[::-1]
const fn all_but_one(row: tuple<{0}>) -> tuple<{1}> => row[1:]
const fn packed<...Ts{{1000000000:1000000000}}>(row: tuple<...Ts>) -> i64 {{
    let some = row[:] #! local:type/slice.unsupported GEN-10
    return 1
}}
"#,
        elements(4097),
        elements(4096)
    ));
    // The count at which slices were once refused, and one past it.
    assert!(taken(&checked, "most").into_iter().eq((0..4096).rev()));
    assert_eq!(taken(&checked, "spaced"), [999_999_999, 499_999_999]);
    assert!(taken(&checked, "turned").into_iter().eq((0..4097).rev()));
    assert!(
        taken(&checked, "a_long_row")
            .into_iter()
            .eq((0..4097).rev())
    );
    assert!(taken(&checked, "all_but_one").into_iter().eq(1..4097));
}

/// EXPR-2: "positional arguments come first", in a call of core's `slice`
/// by its name as in any other. Recovery uses the next free slot, so
/// the misplaced position does not duplicate the named argument.
#[test]
fn a_named_slice_takes_no_position_after_a_name() {
    let checked = sliced(
        r#"module m
operator take(xs: list<i64, 2>) -> i64
impl const fn take(xs: list<i64, 2>) -> i64 => xs[0]
const fn swapped(row: tuple<i64, str, f64>) -> tuple<str, f64> => slice(begin: 1, sequence: row)
const fn after(row: tuple<i64, str, f64>) -> tuple<str, f64> => slice(row, begin: 1)
const fn tuple_order(row: tuple<i64, str>) -> tuple<str> => slice(sequence: row, 1) #! type/argument.order EXPR-2
const fn fixed_order(xs: list<i64, 3>) -> list<i64, 2> => slice(sequence: xs, 1) #! type/argument.order EXPR-2
const fn list_order(xs: list<i64>) -> list<i64> => slice(sequence: xs, 1) #! type/argument.order EXPR-2
const fn operand_order(xs: list<i64, 3>) -> i64 => take(slice(sequence: xs, 1)) #! type/argument.order EXPR-2
const fn entry_order(row: tuple<i64, str>) -> i64 => getitem_(container: row, 0) #! type/argument.order EXPR-2
"#,
    );
    assert_eq!(taken(&checked, "swapped"), [1, 2]);
}

/// EXPR-35, condition 1, GEN-19f: the step is an `i64` and each end an
/// `i64?`, however many of them are written. That needs no instance: a
/// generic body that nothing calls says it, of core's `slice` or without it.
#[test]
fn a_null_step_of_a_generic_value_rejects_where_it_is_written() {
    let text = r#"const fn both_ends<T>(x: T) -> T => x[0:1:null] #! type/type.mismatch TYPE-14
const fn no_ends<T>(x: T) -> T => x[::null] #! type/type.mismatch TYPE-14
const fn begin_alone<T>(x: T) -> T => x[0::null] #! type/type.mismatch TYPE-14
const fn end_alone<T>(x: T) -> T => x[:1:null] #! type/type.mismatch TYPE-14
const fn null_ends<T>(x: T) -> T => x[null:null:null] #! type/type.mismatch TYPE-14
const fn good_both<T>(x: T) -> T => x[0:1:2]
const fn good_none<T>(x: T) -> T => x[::2]
const fn good_null_ends<T>(x: T) -> T => x[null:null:-1]
"#;
    sliced(&format!("module m\n{text}"));
    let mismatches = without_cores_slice(text).summary();
    assert_eq!(mismatches.len(), 5, "{mismatches:?}");
}

/// GEN-19f, condition 1: a slice reads through a result and a nullable in
/// either order, as an index does (GEN-19e). That of a tuple, or of a fixed
/// list where one is expected, needs no candidate of core's.
#[test]
fn a_slice_reads_a_result_and_a_nullable_in_either_order() {
    let checked = without_cores_slice(
        r#"
const fn outer(x: result<tuple<i64, str>, error>?) -> tuple<str> => x[1:]
const fn inner(x: result<tuple<i64, str>?, error>) -> tuple<str> => x[1:]
const fn both(x: result<tuple<i64, str>?, error>?) -> tuple<str> => x[1:]
const fn fixed(x: result<list<i64, 3>, error>?) -> list<i64, 2> => x[1:]
const fn generic<T>(x: result<T, error>?) -> tuple<str> => x[1:]
const fn instance(x: result<tuple<i64, str>, error>?) -> tuple<str> => generic(x)
"#,
    );
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    for (name, positions) in [("outer", &[1][..]), ("inner", &[1]), ("both", &[1])] {
        assert_eq!(taken(&checked, name), positions, "{name}");
    }
}

/// GEN-19f, conditions 1 and 2: by its name too, and a program's candidate
/// that is generic in the type has none of the slices of a row, however a
/// result and a nullable stand around it.
#[test]
fn a_row_in_a_result_in_a_nullable_has_the_slices_of_core() {
    let checked = sliced(
        r#"module m
impl const fn slice<T>{closed: ClosedEnds = .begin}(sequence: T, begin: i64? = null, end: i64? = null, step: i64 = 1) -> i64 => 1
const fn outer(x: result<tuple<i64, str>, error>?) -> tuple<str> => slice(x, 1)
const fn inner(x: result<tuple<i64, str>?, error>) -> tuple<str> => slice(x, 1)
const fn fixed(x: result<list<i64, 3>, error>?) -> list<i64, 2> => slice(x, 1)
const fn text(x: result<str, error>?) -> str => x[1:]
const fn text_named(x: result<str, error>?) -> str => slice(x, 1)
const fn text_inner(x: result<str?, error>) -> str => slice(x, 1)
const fn listed(x: result<list<i64>, error>?) -> list<i64> => x[1:]
const fn listed_named(x: result<list<i64>, error>?) -> list<i64> => slice(x, 1)
const fn typed(x: result<str, error>?) -> str => slice<str, str>(x, 1)
const fn optioned(x: result<list<i64>, error>?) -> list<i64> => slice{closed: .both}(x, end: 1)
const fn own(x: result<i64, error>?) -> i64 => x[1:]
fn in_a_hook(whole: atomic<list<i64>>?, row: atomic<tuple<i64, str>>?, window: rolling_window<f64, 3>?) -> str {
    state seen: list<f64> = []
    when valid(window) && valid(row) && valid(whole) {
        seen = window[-2:]
        let from = whole[1:]
        return row[1:][0]
    }
}
"#,
    );
    for name in ["outer", "inner"] {
        assert_eq!(taken(&checked, name), [1], "{name}");
    }
}

/// GEN-19f, GEN-21h: an atomic row still has core's slices. A hook reads
/// the payload before slicing it, including a nullable or a result.
#[test]
fn an_atomic_wrapped_row_has_the_slices_of_core() {
    let checked = sliced(
        r#"module m
impl const fn slice<T>{closed: ClosedEnds = .begin}(sequence: T, begin: i64? = null, end: i64? = null, step: i64 = 1) -> i64 => 1
fn nullable(xs: atomic<list<i64>?>) -> tuple<list<i64>, list<i64>> {
    when valid(xs) { return (xs[1:], slice(xs, 1)) }
}
fn fallible(xs: atomic<result<list<i64>, error>>) -> tuple<list<i64>, list<i64>> {
    when valid(xs) { return (xs[1:], slice(xs, 1)) }
}
fn nullable_graph(xs: atomic<list<i64>?>) -> list<i64> => xs[1:]
fn nullable_named(xs: atomic<list<i64>?>) -> list<i64> => slice(xs, 1)
fn fallible_graph(xs: atomic<result<list<i64>, error>>) -> list<i64> => xs[1:] #! type/type.mismatch GEN-21
fn fallible_named(xs: atomic<result<list<i64>, error>>) -> list<i64> => slice(xs, 1) #! type/type.mismatch GEN-21
"#,
    );
    for name in ["nullable_graph", "nullable_named"] {
        let calls = super::common::selected(&checked, name);
        assert!(
            calls.iter().any(|call| call.starts_with("lifted slice(")),
            "{name}: {calls:?}"
        );
    }
}

/// GEN-21h, EXPR-35: core's `slice` takes no tuple, and an atomic that can
/// publish a null has no children, so a graph is told to read one in a node.
#[test]
fn a_nullable_tuple_in_an_atomic_is_sliced_in_a_node() {
    let checked = sliced(
        r#"module m
fn brackets(xs: atomic<tuple<i64, str>?>) -> tuple<str> => xs[1:] #! type/type.mismatch GEN-21
fn named(xs: atomic<tuple<i64, str>?>) -> tuple<str> => slice(xs, 1) #! type/type.mismatch GEN-21
fn empty(xs: atomic<tuple<i64, str>?>) -> tuple<> => xs[2:] #! type/type.mismatch GEN-21
fn generic<T>(xs: T) -> tuple<str> => xs[1:]
fn instance(xs: atomic<tuple<i64, str>?>) -> tuple<str> => generic(xs) #! type/type.mismatch GEN-21
fn plain(xs: atomic<tuple<i64, str>>) -> tuple<str> => xs[1:]
fn node(xs: atomic<tuple<i64, str>?>) -> tuple<str> {
    when valid(xs) { return xs[1:] }
}
fn proved(xs: atomic<tuple<i64, str>?>) -> str {
    when {
        if xs == null { return "none" }
        return xs[1:][0]
    }
}
"#,
    );
    assert_eq!(
        checked.findings[0].message,
        "this is a connection of `atomic<tuple<i64, str>?>`, and a slice is taken of a \
         `tuple<i64, str>`: read it in a node, which says what a null or a failure does"
    );
}

/// GEN-8, GEN-19e, GEN-19f: the S written for a slice is held to what is
/// sliced once its result and its nullable are read, as the type written for
/// an index is. One written with them takes the value whole first.
#[test]
fn a_written_sequence_is_of_what_the_wrappers_hold() {
    let checked = sliced(
        r#"module m
const fn row(x: result<tuple<i64, str>, error>?) -> tuple<str> => slice<tuple<i64, str>, tuple<str>>(x, 1)
const fn inner(x: result<tuple<i64, str>?, error>?) -> tuple<str> => slice<tuple<i64, str>, tuple<str>>(x, 1)
const fn fixed(x: result<list<i64, 3>, error>?) -> list<i64, 2> => slice<list<i64, 3>, list<i64, 2>>(x, 1)
const fn unsized(x: result<list<i64, 3>, error>?) -> list<i64> => slice<list<i64>, list<i64>>(x, 1)
const fn listed(x: result<list<i64>, error>?) -> list<i64> => slice<list<i64>, list<i64>>(x, 1)
const fn whole(x: result<tuple<i64, str>, error>?) -> tuple<str> => slice<result<tuple<i64, str>, error>?, tuple<str>>(x, 1)
const fn wrong_sequence(x: result<tuple<i64, str>, error>?) -> tuple<str> => slice<tuple<str, str>, tuple<str>>(x, 1) #! type/type.mismatch EXPR-5
const fn wrong_result(x: result<tuple<i64, str>, error>?) -> tuple<i64> => slice<tuple<i64, str>, tuple<i64>>(x, 1) #! type/type.mismatch EXPR-5
const fn wrong_size(x: result<list<i64, 3>, error>?) -> list<i64, 1> => slice<list<i64, 2>, list<i64, 1>>(x, 1) #! type/type.mismatch EXPR-5
const fn no_row(x: result<i64, error>?) -> tuple<str> => slice<tuple<i64, str>, tuple<str>>(x, 1) #! type/type.mismatch EXPR-5
"#,
    );
    for name in ["row", "inner", "whole"] {
        assert_eq!(taken(&checked, name), [1], "{name}");
    }
}

/// GEN-19e, condition 2, ERR-5: both wrappers are read whatever the result's
/// error is, by name as by the brackets, and that error raises only where it
/// may. A program's generic candidate is still none for a row.
#[test]
fn a_slice_reads_a_result_of_any_error() {
    sliced(
        r#"module m
impl const fn slice<T>{closed: ClosedEnds = .begin}(sequence: T, begin: i64? = null, end: i64? = null, step: i64 = 1) -> i64 => 1
const fn brackets(x: result<str?, str>) -> result<str, str> => ok(x[1:])
const fn named(x: result<str?, str>) -> result<str, str> => ok(slice(x, 1))
const fn typed(x: result<str?, str>) -> result<str, str> => ok(slice<str, str>(x, 1))
const fn listed(x: result<list<i64>?, str>) -> result<list<i64>, str> => ok(slice(x, 1))
const fn outer(x: result<str, str>?) -> result<str, str> => ok(slice(x, 1))
const fn row(x: result<tuple<i64, str>?, str>) -> result<tuple<str>, str> => ok(slice(x, 1))
const fn plain(x: result<str, str>) -> result<str, str> => ok(slice(x, 1))
const fn present(x: str?) -> str => slice(x, 1)
const fn made() -> result<str?, str> => ok("abc")
const fn called() -> result<str, str> => ok(slice(made(), 1))
const fn labelled(x: result<str?, str>) -> result<str, str> => ok(slice(begin: 1, sequence: x))
const fn chosen(x: result<str?, str>, c: bool) -> result<str, str> => ok(slice(if c { x } else { made() }, 1))
const fn elsewhere(x: result<str?, str>) -> str => x[1:] #! type/result.propagation_type ERR-5
const fn elsewhere_named(x: result<str?, str>) -> str => slice(x, 1) #! type/result.propagation_type ERR-5
"#,
    );
}

/// EXPR-2, EXPR-3, EXPR-13: `closed`, the parts and what is sliced are read in
/// the order written, so one written first reads no `var` that a later one
/// assigns, and what it assigns is read by a later one.
#[test]
fn a_named_slice_in_a_graph_is_read_in_the_order_written() {
    sliced(
        r#"module m
fn ordered(xs: list<i64, 3>, const ends: ClosedEnds) -> list<i64> {
    var p: i64
    return slice{closed: {
        p = 1
        ends
    }}({
        let k = p
        xs
    }, 0, 2)
}
fn end_first(xs: list<i64, 3>, const n: i64) -> list<i64> {
    var p: i64
    return slice(end: {
        p = n
        p
    }, sequence: {
        let k = p
        xs
    }, begin: p)
}
fn late(xs: list<i64, 3>, const ends: ClosedEnds) -> list<i64> {
    var p: ClosedEnds
    return slice{closed: p}({ #! name/binding.unassigned EXPR-3
        p = ends
        xs
    }, 0, 2)
}
fn late_end(xs: list<i64, 3>) -> list<i64> {
    var p: i64
    return slice(end: p, sequence: { #! name/binding.unassigned EXPR-3
        p = 2
        xs
    })
}
fn unassigned(xs: list<i64, 3>) -> list<i64> {
    var n: i64
    return slice(end: n, sequence: xs) #! name/binding.unassigned EXPR-3
}
fn unassigned_step(xs: list<i64, 3>) -> list<i64> {
    var n: i64
    return slice(step: n, sequence: xs, end: 2) #! name/binding.unassigned EXPR-3
}
fn unassigned_last(xs: list<i64, 3>) -> list<i64> {
    var n: i64
    return slice(xs, end: n) #! name/binding.unassigned EXPR-3
}
fn unassigned_row(xs: list<i64, 3>, const n: i64) -> list<i64> {
    var ys: list<i64, 3>
    return slice(end: n, sequence: ys) #! name/binding.unassigned EXPR-3
}
fn of_a_tuple(xs: tuple<i64, str>) -> tuple<str> {
    var n: i64
    return slice(begin: n, sequence: xs) #! name/binding.unassigned EXPR-3
}
fn of_any_list(xs: list<i64>) -> list<i64> {
    var n: i64
    return slice(end: n, sequence: xs) #! name/binding.unassigned EXPR-3
}
"#,
    );
}

/// EXPR-14: a connection given to `closed` rejects, whatever the ends are and
/// however it is written.
#[test]
fn a_connected_closed_of_a_slice_rejects() {
    sliced(
        r#"module m
fn constant_ends(xs: list<i64, 3>, ends: ClosedEnds) -> list<i64> => slice{closed: ends}(xs, 0, 2) #! phase/connection.as_constant EXPR-14
fn built_end(xs: list<i64, 3>, ends: ClosedEnds, const n: i64) -> list<i64> => slice{closed: ends}(xs, 0, n) #! phase/connection.as_constant EXPR-14
fn live_end(xs: list<i64, 3>, ends: ClosedEnds, n: i64) -> list<i64> => slice{closed: ends}(xs, 0, n) #! phase/connection.as_constant EXPR-14
fn any_list(xs: list<i64>, ends: ClosedEnds) -> list<i64> => slice{closed: ends}(xs, 0, 2) #! phase/connection.as_constant EXPR-14
fn in_a_local(xs: list<i64, 3>, ends: ClosedEnds) -> list<i64> {
    let how = ends
    return slice{closed: how}(xs, 0, 2) #! phase/connection.as_constant EXPR-14
}
fn configured(xs: list<i64, 3>, const ends: ClosedEnds) -> list<i64> => slice{closed: ends}(xs, 0, 2)
"#,
    );
}

/// GEN-21h, TYPE-13, ERR-15: even a zero-child slice cannot discard a
/// connection's failure. ERR-5 reports an incompatible failure just once.
#[test]
fn result_connections_have_no_slice_children() {
    let checked = sliced(
        r#"module m
fn empty(x: result<tuple<i64>, error>) -> tuple<> => x[1:] #! type/type.mismatch GEN-21
fn named(x: result<tuple<i64>, error>) -> tuple<> => slice(x, 1) #! type/type.mismatch GEN-21
fn tail(x: result<list<i64, 3>, error>) -> list<i64, 2> => x[1:] #! type/type.mismatch GEN-21
fn built(x: result<list<i64, 3>, error>, const n: i64) -> list<i64> => slice(x, n) #! type/type.mismatch GEN-21
fn nested(x: result<str?, error>) -> str => x[1:] #! type/type.mismatch GEN-21
fn wrong(x: result<str, str>) -> str => x[1:] #! type/result.propagation_type ERR-5
fn lifted(x: str?) -> str => slice(x, 1) #! type/type.mismatch GEN-21
fn children(x: list<i64, 3>?) -> list<i64, 2> => slice(x, 1)
"#,
    );
    assert!(
        checked
            .report
            .contains("connection of `result<str?, error>`"),
        "{}",
        checked.report
    );
}

/// GEN-7e, GEN-21h, ERR-12: only the temporal instance reads connections.
/// Test each operand alone so one deferral cannot mask a missed one.
#[test]
fn nullable_slice_operands_are_checked_when_their_category_settles() {
    for (ty, value, slice, rule) in [
        ("i64?", "1", r#""abc"[::other]"#, "ERR-12"),
        ("str?", r#""abc""#, "other[1:]", "GEN-21"),
        ("str?", r#""abc""#, "slice(other, 1)", "GEN-21"),
    ] {
        sliced(&format!(
            r#"module m
operator held<T>(value: T) -> {ty}
impl const fn held(value: list<i64>) -> {ty} => {value}
impl fn held(value: list<f64>) -> {ty} {{ when valid(value) {{ return {value} }} }}
fn cut<T>() -> str requires held(list<T>) -> {ty} {{
    let empty: list<T> = []
    let other = held(empty)
    return {slice}
}}
fn ordinary() -> str => cut<i64>()
fn temporal() -> str => cut<f64>() #! type/type.mismatch {rule}
"#
        ));
    }
}

/// EXPR-1, GEN-19f, GEN-5: the candidate supplies the fixed slice size.
#[test]
fn grouped_slice_callees_take_the_candidates_size() {
    sliced(
        r#"module m
operator take(xs: list<i64, 2>) -> i64
impl const fn take(xs: list<i64, 2>) -> i64 => xs[0]
const fn head_of(xs: list<i64, 3>) -> i64 => take(((slice))(xs, 0, 2))
"#,
    );
}

/// EXPR-35, GEN-5, ERR-9 (#4631): an end or a step that is rejected itself
/// says nothing of the candidates of `slice`, of a row of any kind, of a type
/// of the program and of a connection.
#[test]
fn a_part_that_names_nothing_is_reported_alone() {
    sliced(
        r#"module m
struct Track { points: list<f64> }
impl const fn slice{closed: ClosedEnds = .begin}(sequence: Track, begin: i64? = null, end: i64? = null, step: i64 = 1) -> Track => sequence
impl const fn slice{closed: ClosedEnds = .begin}(sequence: Track, begin: i64, end: i64? = null, step: i64 = 1) -> Track => sequence
const fn begin(xs: list<i64>) -> list<i64> => xs[nothing:] #! name/name.unknown UNIT-10
const fn end(xs: list<i64>) -> list<i64> => xs[1:nothing] #! name/name.unknown UNIT-10
const fn step(xs: list<i64>) -> list<i64> => xs[1:2:nothing] #! name/name.unknown UNIT-10
const fn text(text: str) -> str => text[nothing:] #! name/name.unknown UNIT-10
const fn data(data: bytes) -> bytes => data[nothing:] #! name/name.unknown UNIT-10
const fn sized(xs: list<i64, 3>) -> list<i64> => xs[nothing:] #! name/name.unknown UNIT-10
const fn track(t: Track) -> Track => t[nothing:] #! name/name.unknown UNIT-10
const fn early(xs: list<i64>) -> list<i64> {
    let taken = xs[later:] #! name/name.used_before_declaration UNIT-6
    let later = 1
    return taken[later:]
}
const fn early_end(xs: list<i64>) -> list<i64> {
    let taken = xs[0:later] #! name/name.used_before_declaration UNIT-6
    let later = 1
    return taken[:later]
}
const fn early_step(xs: list<i64>) -> list<i64> {
    let taken = xs[0:2:later] #! name/name.used_before_declaration UNIT-6
    let later = 1
    return taken[::later]
}
fn wired(xs: list<i64>) -> list<i64> => xs[nothing:] #! name/name.unknown UNIT-10
fn composed(xs: list<i64, 3>) -> list<i64> => xs[nothing:] #! name/name.unknown UNIT-10
const fn known(xs: list<i64>, n: i64, m: i64?) -> list<list<i64>> => [xs[n:], xs[m:], xs[n:m:n]]
const fn known_track(t: Track, n: i64) -> Track => t[n:]
"#,
    );
}
