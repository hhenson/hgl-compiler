//! EXPR-9: the warning where brackets are read as a set or a dictionary
//! (#4062), `sequence.braces_expected`. It goes with the reading (#4064).

use crate::common::{Checked, check_broken, module};
use hgl_analyser::codes::local::SEQUENCE_BRACES_EXPECTED;

/// The warnings of brackets, each as its place and what it gives to write.
fn warned(checked: &Checked) -> Vec<(String, String)> {
    (checked.findings.iter())
        .filter(|found| found.code.ends_with(SEQUENCE_BRACES_EXPECTED))
        .map(|found| {
            assert_eq!(found.code, "local:warning/sequence.braces_expected");
            assert_eq!(found.rule, "EXPR-9");
            let [note] = found.notes.as_slice() else {
                panic!("one line says what to write: {:?}", found.notes);
            };
            let written = note
                .strip_prefix("write `")
                .and_then(|note| note.strip_suffix('`'))
                .unwrap_or_else(|| panic!("{note}"));
            let place = found.at.trim_start_matches("m.hgl:").to_string();
            (place, written.to_string())
        })
        .collect()
}

/// Checks `text`, in which each `‹[…]|braces›` is a literal in brackets and
/// what is to be written for it. In brackets each warns once, at the literal
/// and with that text; written so, the program has no such warning. Neither
/// has an error, but for the codes of `errors`.
#[track_caller]
fn each_warns_once(text: &str, errors: &[&str]) {
    let mut brackets = String::new();
    let mut braces = String::new();
    let mut expected = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('‹') {
        let (marked, after) = after.split_once('›').expect("a closing mark");
        let (literal, written) = marked.split_once('|').expect("what to write");
        brackets += before;
        braces += before;
        // The `module` line that the helper adds is the first.
        let line = brackets.matches('\n').count() + 2;
        let column = brackets.rsplit('\n').next().unwrap().chars().count() + 1;
        expected.push((format!("{line}:{column}"), written.to_string()));
        brackets += literal;
        braces += written;
        rest = after;
    }
    brackets += rest;
    braces += rest;
    let found = |checked: &Checked| -> Vec<String> {
        (checked.findings.iter())
            .filter(|found| !found.code.contains("warning/"))
            .map(|found| found.code.clone())
            .collect()
    };
    let checked = module(&brackets);
    assert_eq!(warned(&checked), expected, "{}", checked.report);
    assert_eq!(found(&checked), errors, "{}", checked.report);
    let checked = module(&braces);
    assert_eq!(warned(&checked), [], "{}", checked.report);
    assert_eq!(found(&checked), errors, "{}", checked.report);
}

/// EXPR-9: the two messages, in full.
#[test]
fn the_warning_names_the_type_and_the_text_to_write() {
    let checked = module(
        "const A: set<i64> = [8, 13]\n\
         const B: dict<str, i64> = [\"a\": 1]\n",
    );
    let found: Vec<_> = (checked.findings.iter())
        .map(|found| (found.message.as_str(), found.notes[0].as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (
                "brackets are read as a `set<i64>` here: write the set in braces",
                "write `{8, 13}`"
            ),
            (
                "brackets are read as a `dict<str, i64>` here: write the dictionary in braces",
                "write `{\"a\": 1}`"
            ),
        ]
    );
    assert!(!checked.rejected, "{}", checked.report);
    // A warning rejects nothing, and its text does not say that it does.
    assert!(!checked.report.contains("rejection"), "{}", checked.report);
}

/// EXPR-9, GEN-5d, TYPE-5: the lifted dictionary gives its held type
/// to the nested field literal in either spelling.
#[test]
fn a_lifted_dictionary_supplies_its_entry_schema() {
    each_warns_once(
        r#"struct Pair { p: i64 }
fn nested(book: dict<str, atomic<Pair>>) -> bool => eq_(book, ‹["a": {p: 1}]|{"a": {p: 1}}›)
"#,
        &[],
    );
}

/// EXPR-9: every place of an expression.
#[test]
fn each_place_of_an_expression_warns_once() {
    each_warns_once(
        r#"const HELD: set<i64> = ‹[1, 2]|{1, 2}›
struct Marks {
    members: set<i64> = ‹[3]|{3,}›
    named: dict<str, i64>
}
const fn first(members: set<i64>) -> i64 => 1
const fn any_first<T>(members: set<T>) -> i64 => 1
const fn configured{members: set<i64> = ‹[4, 5]|{4, 5}›}(x: i64) -> i64 => x
const fn values(key: i64) -> set<i64> {
    let a: set<i64> = ‹[6, 7]|{6, 7}›
    let b: dict<str, i64> = ‹["a": 1]|{"a": 1}›
    let n = first(‹[1]|{1,}›) + any_first(‹[1, 2]|{1, 2}›) + configured{members: ‹[1]|{1,}›}(1)
    let c = Marks(members: ‹[1]|{1,}›, named: ‹[]|{:}›)
    let d = a == ‹[1, 2]|{1, 2}›
    let o = ‹[]|{,}› == a && ‹[]|{:}› != b
    let e = b == ‹[]|{:}›
    var held: set<i64> = ‹[]|{,}›
    held = ‹[key]|{key,}›
    return ‹[1, 2]|{1, 2}›
}
fn node(x: i64) -> set<i64> {
    state seen: set<i64> = ‹[]|{,}›
    cache kept: dict<i64, i64> = ‹[]|{:}›
    when { return delta<set<i64>>(added: ‹[1]|{1,}›, removed: ‹[2]|{2,}›) }
}
fn prices(x: i64) -> dict<str, i64> {
    when { return delta<dict<str, i64>>(updated: ‹["a": 1]|{"a": 1}›, removed: ‹["b"]|{"b",}›) }
}
fn joined(a: i64, b: i64) -> set<i64> {
    let both: set<i64> = ‹[a, b]|{a, b}›
    return both
}
fn valued(a: i64) -> dict<str, i64> {
    let both: dict<str, i64> = ‹["a": a]|{"a": a}›
    return both
}
test traces {
    assert eval joined(a: [1], b: [2]) == [‹[1, 2]|{1, 2}›]
}
"#,
        &[],
    );
}

/// EXPR-9, GEN-8: what the constant reader reads: the default and the
/// argument of a generic value parameter, and what a `requires` compares.
#[test]
fn each_place_of_a_constant_warns_once() {
    each_warns_once(
        r#"struct Box<const S: set<str> = ‹["q"]|{"q",}›> { x: i64 }
const fn named<const S: set<str> = ‹["a", "b"]|{"a", "b"}›>() -> i64 => 1
const fn prices<const D: dict<str, i64> = ‹["a": 1]|{"a": 1}›>() -> i64 => 1
const fn keyed<K, const S: set<K> = ‹["a"]|{"a",}›>(key: K) -> i64 => 1
const fn typed<T, const S: T = ‹["a"]|{"a",}›>(like: T) -> i64 => 1
const fn lists<const S: list<set<str>>>() -> i64 => 1
const fn tested<const S: set<str>>() -> i64 requires S == ‹["a"]|({"a",})› => 1
const fn boxed(b: Box<‹["c"]|{"c",}›>) -> i64 => b.x
const fn calls() -> i64 {
    let a = named<‹["a"]|{"a",}›>() + named(S: ‹["b", "c"]|{"b", "c"}›) + named()
    let b = prices<‹["b": 2]|{"b": 2}›>() + keyed("k") + keyed("k", S: ‹["d"]|{"d",}›)
    let c = typed({"k",}) + lists<[‹["e"]|{"e",}›, ‹[]|{,}›]>() + tested<{"a",}>()
    return a + b + c
}
"#,
        &[],
    );
}

/// EXPR-9, GEN-13: a default for a `const S: T` is a set where a call makes
/// `T` one: a function's, an operator's and a candidate's. It warns once for
/// all the calls that take it, and not where they make `T` a list.
#[test]
fn a_default_whose_type_the_call_says_warns_where_it_is_a_set() {
    each_warns_once(
        r#"const fn plain<T, const S: T = ‹["a"]|{"a",}›>(like: T) -> i64 => 1
operator public<T, const S: T = ‹["a"]|{"a",}›>(like: T) -> i64
impl const fn public<const S: set<str>>(like: set<str>) -> i64 => 1
operator option<T>(like: T) -> i64
impl const fn option<T, const S: T = ‹["a"]|{"a",}›>(like: T) -> i64 => 1
const fn calls() -> i64 => plain({"k",}) + plain({"k",}) + public({"k",}) + option({"k",})
"#,
        &[],
    );
    let checked = module(
        "const fn plain<T, const S: T = [\"a\"]>(like: T) -> i64 => 1\n\
         operator option<T>(like: T) -> i64\n\
         impl const fn option<T, const S: T = [\"a\"]>(like: T) -> i64 => 1\n\
         const fn calls() -> i64 => plain([\"k\"]) + option([\"k\"])\n",
    );
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
}

/// GEN-6g: a default that the operator alone has, for a parameter that the
/// candidate does not name, warns where the call makes it a set.
#[test]
fn a_default_of_the_operator_alone_warns_where_it_is_a_set() {
    each_warns_once(
        r#"operator pick<T, const S: T = ‹["a"]|{"a",}›>(like: T) -> i64
impl const fn pick(like: set<str>) -> i64 => 1
const fn calls() -> i64 => pick({"k",}) + pick({"k",})
operator wide<T, const S: T = ‹["a"]|{"a",}›>(like: T) -> i64
impl const fn wide<K>(like: set<K>) -> i64 => 1
const fn more() -> i64 => wide({"k",})
"#,
        &[],
    );
}

/// GEN-6g: the type is what the call writes for the operator, or its place
/// expects, where no input says it.
#[test]
fn a_default_of_the_operator_alone_takes_the_type_the_call_asks_for() {
    for call in ["make<set<str>>()", "make()"] {
        each_warns_once(
            &format!(
                "operator make<T, const S: T = \u{2039}[\"a\"]|{{\"a\",}}\u{203a}>() -> T\n\
                 impl const fn make() -> set<str> => {{\"k\",}}\n\
                 const fn calls() -> set<str> => {call}\n"
            ),
            &[],
        );
    }
}

/// EXPR-9, GEN-13: brackets inside a list whose element type the call says.
#[test]
fn a_default_inside_a_type_the_call_says_warns_where_it_is_a_set() {
    each_warns_once(
        r#"const fn plain<T, const S: list<T> = [‹["a"]|{"a",}›]>(like: T) -> i64 => 1
operator option<T>(like: T) -> i64
impl const fn option<T, const S: list<T> = [‹["a"]|{"a",}›]>(like: T) -> i64 => 1
operator public<T, const S: list<T> = [‹["a"]|{"a",}›]>(like: T) -> i64
impl const fn public(like: set<str>) -> i64 => 1
const fn calls() -> i64 => plain({"k",}) + option({"k",}) + public({"k",})
"#,
        &[],
    );
}

/// EXPR-9, UNIT-13: a literal inside a constant that a function or an `if`
/// computes warns, also where nothing takes the default.
#[test]
fn a_literal_inside_a_computed_constant_warns_once() {
    each_warns_once(
        r#"const fn count(of: set<str>) -> i64 => 1
const fn defaulted<const N: i64 = count(‹["a"]|{"a",}›)>() -> i64 => N
const fn chosen<const S: set<str> = if 1 < 2 { ‹["a"]|{"a",}› } else { ‹["b"]|{"b",}› }>() -> i64 => 1
const fn sized<const N: i64>() -> i64 => N
const fn calls() -> i64 => sized<count(‹["a"]|{"a",}›)>() + sized(N: count(‹["b"]|{"b",}›))
"#,
        &[],
    );
}

/// EXPR-9: a constant that reads a field's default reads another
/// declaration's literal: that one warns where it is written, and the
/// reading of the constant neither repeats it nor fails.
#[test]
fn a_part_of_a_constant_warns_where_it_is_written() {
    each_warns_once(
        r#"struct Wide {
    a: i64 = 1
    b: i64 = 2 + 3
    c: list<i64> = [1, 2, 3, 4]
    d: str = "text"
    e: tuple<i64, i64> = (1, 2)
    tags: set<str> = ‹["x"]|{"x",}›
}
const C: Wide = Wide()
const fn held<const S: list<set<str>> = [C.tags]>() -> i64 => 1
const fn calls() -> i64 => held() + held<[C.tags]>()
"#,
        &[],
    );
}

/// EXPR-9, OPS-2: brackets with entries on the left of `==` are a list, which no
/// set or dictionary equals: that is an error already, and no warning.
#[test]
fn brackets_with_entries_on_the_left_of_an_equality_are_refused() {
    let checked = module(
        "const fn a(s: set<i64>) -> bool => [1, 2] == s\n\
         const fn b(d: dict<bool, i64>) -> bool => [true: 1] == d\n\
         const fn c(s: set<i64>) -> bool => {1, 2} == s\n\
         const fn e(d: dict<bool, i64>) -> bool => {true: 1} == d\n",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:43 operator/operator.no_candidate OPS-2",
            "m.hgl:3:53 operator/operator.no_candidate OPS-2",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-10, CTRL-9: the text has parentheses where the braces need them: in a
/// header, and after a symbol where the first key is a name.
#[test]
fn braces_stand_in_parentheses_where_they_would_be_read_as_something_else() {
    each_warns_once(
        r#"const fn first(members: set<i64>) -> bool => true
const fn headers(name: i64, s: set<i64>, d: dict<i64, i64>) -> i64 {
    if s == ‹[1]|({1,})› { return 1 }
    if s == (‹[1, 2]|{1, 2}›) { return 1 }
    if first(‹[1, 2]|{1, 2}›) { return 1 }
    if d == ‹[]|({:})› { return 1 }
    while name > 3 && s == ‹[]|({,})› { return 2 }
    switch s == ‹[3]|({3,})› {
        case true: return 5
        default: return 4
    }
    let a = d == ‹[name: 1]|({name: 1})›
    let b = d == ‹[1: name]|{1: name}›
    let c = d == ‹[(name): 1]|{(name): 1}›
    let e: dict<i64, i64> = ‹[name: 1]|{name: 1}›
    let f = if s == ‹[9]|({9,})› { 1 } else { 2 }
    return f
}
const fn words(d: dict<bool, i64>, s: dict<str, i64>) -> bool =>
    d == ‹[true: 1]|({true: 1})› && s == ‹["a": 1]|{"a": 1}›
fn node(s: set<i64>) -> bool {
    when s == ‹[1]|({1,})› { return true }
}
"#,
        &[],
    );
}

/// EXPR-9: each literal of a nested one warns, and the outer one's text is
/// in braces throughout. Comments and lines stay as they are written.
#[test]
fn a_nested_literal_is_written_in_braces_throughout() {
    let checked = module(
        "const A: dict<str, set<i64>> = [\"a\": [1, 2,], \"b\": ([3])]\n\
         const B: list<set<i64>?> = [[1], null]\n\
         const C: set<i64> = [\n    1 # one, two\n]\n",
    );
    let written: Vec<_> = warned(&checked).into_iter().map(|(_, text)| text).collect();
    assert_eq!(
        written,
        [
            "{\"a\": {1, 2,}, \"b\": ({3,})}",
            "{1, 2,}",
            "{3,}",
            "{1,}",
            "{\n    1, # one, two\n}",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-9: brackets that are a list say nothing: a list of pairs, a trace,
/// dense or timed, among them.
#[test]
fn a_list_does_not_warn() {
    let checked = module(
        r#"const PAIRS: list<tuple<str, i64>> = ["a": 1]
const NONE: list<i64> = []
const fn generic<const N: list<i64> = [1]>() -> i64 => 1
const fn lists() -> i64 {
    let a = [1, 2]
    let b = ["a": 1]
    return generic<[1, 2]>() + generic(N: [3])
}
fn twice(x: i64) -> i64 => x + x
test traces {
    assert eval twice([1, 2]) == [2, 4]
    assert eval twice([0us: 1, 2us: 2]) == [0us: 2, 2us: 4]
}
"#,
    );
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
}

/// GEN-7: a body read again for each of its instances warns once.
#[test]
fn a_generic_body_warns_once_for_all_its_instances() {
    each_warns_once(
        r#"const fn held<T>(members: set<T>) -> bool => true
const fn wrapped<T>(x: T) -> bool {
    let s: set<T> = ‹[x]|{x,}›
    return held(s) && held(‹[x]|{x,}›)
}
const fn calls() -> bool => wrapped(1) && wrapped("a")
"#,
        &[],
    );
}

/// GEN-5g: only the reading that is kept warns. One that is tried for
/// another candidate says nothing.
#[test]
fn a_reading_that_is_tried_and_dropped_does_not_warn() {
    let candidates = "operator pick<C>(values: C, x: i64) -> i64\n\
         impl const fn pick(values: list<i64>, x: i64) -> i64 => 1\n";
    let set = "impl const fn pick(values: set<i64>, x: i64) -> i64 => 2\n";
    let call = "const fn calls() -> i64 => pick([1, 2], 3)\n";
    let checked = module(&format!("{candidates}{set}{call}"));
    assert_eq!(warned(&checked), [], "{}", checked.report);
    // The advice of the choice is in braces too.
    assert!(
        (checked.report).contains("bind `let members: set<i64> = {1, 2}` and pass `members`"),
        "{}",
        checked.report
    );
    // With no list to take them, the brackets are the set.
    let checked = module(&format!(
        "operator pick<C>(values: C, x: i64) -> i64\n{set}{call}"
    ));
    assert_eq!(
        warned(&checked),
        [("4:33".to_string(), "{1, 2}".to_string())],
        "{}",
        checked.report
    );
}

/// ERR-9: entries that make no set or dictionary of the place are the error's
/// to report.
#[test]
fn brackets_of_the_wrong_entries_do_not_warn() {
    let checked = module(
        "const A: set<i64> = [1: 2]\n\
         const B: dict<str, i64> = [1, 2]\n",
    );
    assert!(checked.rejected);
    assert_eq!(warned(&checked), [], "{}", checked.report);
}

/// ERR-9: a source that breaks off inside a literal, at any character, is
/// analysed. A literal that does not end gives no text to write.
#[test]
fn a_literal_that_breaks_off_does_not_warn() {
    let start = "module m\nconst A: dict<i64, set<i64>> = ";
    let literal = "[1: [2, ((3))], (4): ([5])";
    for (end, _) in literal.char_indices().skip(1) {
        let checked = check_broken(&[("m.hgl", &format!("{start}{}", &literal[..end]))]);
        for (_, text) in warned(&checked) {
            assert!(text.starts_with('{') && text.ends_with('}'), "{text}");
        }
    }
    // A group with nothing in it, in a literal that ends and in one that
    // does not.
    for literal in ["[1, (", "[1, ()", "[1, ()]", "[(]", "[(())]"] {
        check_broken(&[("m.hgl", &format!("module m\nconst A: set<i64> = {literal}"))]);
    }
}

/// EXPR-9, GEN-13a: a request's value is read in the type that the signature
/// gives its place, which can be the first to make it a set (#5885).
#[test]
fn a_requests_brackets_warn_in_the_type_of_their_place() {
    each_warns_once(
        "struct Held<T, const n: T> { v: T }\n\
         const fn tags<N>() -> Held<set<str>, N>? => null\n\
         instantiate tags<‹[\"a\"]|{\"a\",}›>\n\
         const fn rows<N>() -> Held<list<str>, N>? => null\n\
         instantiate rows<[\"a\"]>\n\
         const fn open_first<T, U, N>() -> tuple<Held<tuple<T, str>, N>, Held<tuple<set<str>, U>, N>>? => null\n\
         instantiate open_first<_, _, (‹[\"a\"]|{\"a\",}›, \"b\")>\n\
         const fn open_last<T, U, N>() -> tuple<Held<tuple<set<str>, U>, N>, Held<tuple<T, str>, N>>? => null\n\
         instantiate open_last<_, _, (‹[\"a\"]|{\"a\",}›, \"b\")>\n",
        &[],
    );
}
