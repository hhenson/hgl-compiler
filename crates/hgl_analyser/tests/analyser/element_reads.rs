//! `x[i]` of a `str`, of a `bytes` and of a window in a graph (EXPR-7,
//! GEN-19d, GEN-19e, GEN-20b, GEN-21a condition 7; hgl_spec#634,
//! hgl-compiler#2935): what it gives, what is refused, and that no
//! candidate of a program's reads one.
//!
//! A source with `#!` comments says what is reported of each line, and
//! nothing else is (`common::marked`).

use hgl_analyser::hir::{ExprKind, Node, ValueCategory, walk_statement_nodes};

use super::common::{Checked, body, marked};

/// The type and the category of each bracket read in the function `name` of
/// module `m`, in written order.
fn reads(checked: &Checked, name: &str) -> Vec<(String, ValueCategory)> {
    let mut found = Vec::new();
    walk_statement_nodes(&body(checked, name).statements, &mut |node| {
        if let Node::Expression(value) = node
            && matches!(value.kind, ExprKind::Index { .. })
        {
            found.push((value.ty.to_string(), value.category));
        }
    });
    found
}

/// EXPR-7: an element of a `str` is a `str`, and one of a `bytes` an `i64`,
/// by any `i64` index, constant or not. One out of range is no error where it
/// is compiled, since the type says no length.
#[test]
fn an_element_of_text_or_bytes_has_its_type_in_value_code() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
struct Line {
    text: str
    data: bytes
}
const LAST: i64 = -1
const fn letters(text: str, at: i64) -> list<str> => [text[0], text[-1], text[LAST], text[at], "abc"[3], text[0][0]]
const fn octets(data: bytes, at: i64) -> list<i64> => [data[0], data[-1], data[LAST], data[at], convert<bytes>("PING")[9]]
const fn nested(lines: list<Line>, by_name: dict<str, str>) -> str => lines[0].text[-1] + by_name["a"][0]
const fn summed(line: Line) -> i64 => line.data[0] + 1
const fn by_name(text: str, data: bytes) -> str => getitem_(text, getitem_(data, -1))
const fn generic<T>(value: T) -> T => value
const fn of_a_call(text: str) -> str => generic(text)[0]
fn in_a_hook(text: str, data: bytes) -> str {
    state seen: str = "seen"
    when modified(text) && valid(data) { return text[data[0]] + seen[-1] }
}
const fn wrong_result(data: bytes) -> str => data[0] #! type/type.mismatch EXPR-5
const fn wrong_index(text: str, data: bytes) -> str {
    let one = text["a"] #! type/type.mismatch EXPR-5
    let two = data[1.0] #! type/type.mismatch EXPR-5
    return getitem_(text, "a") #! type/type.mismatch EXPR-5
}
const fn number(count: i64) -> i64 => count[0] #! type/type.mismatch EXPR-7
"#,
    )]);
    let value = |ty: &str| (ty.to_string(), ValueCategory::Value);
    assert_eq!(reads(&checked, "letters"), vec![value("str"); 7]);
    assert_eq!(reads(&checked, "octets"), vec![value("i64"); 5]);
    let message = &checked.findings.last().expect("a finding").message;
    assert_eq!(
        message,
        "this is `i64`. Brackets read a list, a tuple, a `str`, a `bytes`, a window, or a dictionary"
    );
}

/// GEN-21a, condition 7: of a connection each is one too, and the index may be
/// a connection, of an ordinary value among them.
#[test]
fn an_element_of_a_connection_is_a_connection() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
const WORD: str = "abc"
fn kept(price: f64) -> rolling_window<f64, 3, 2> {
    when { return price }
}
fn letter(word: str, i: i64) -> str => word[i]
fn fixed(word: str) -> str => word[-1]
fn octet(data: bytes, i: i64) -> i64 => data[i]
fn of_a_constant(i: i64) -> str => WORD[i]
fn newest(price: f64) -> f64 => kept(price)[-1]
fn held(price: f64, i: i64) -> f64 {
    let window = kept(price)
    return window[i]
}
fn given(window: rolling_window<list<i64>, 5s, 0s>) -> list<i64> => window[0]
fn by_name(word: str) -> str => getitem_(word, 0)
"#,
    )]);
    for (name, ty) in [
        ("letter", "str"),
        ("fixed", "str"),
        ("octet", "i64"),
        ("of_a_constant", "str"),
        ("newest", "f64"),
        ("held", "f64"),
        ("given", "list<i64>"),
        ("by_name", "str"),
    ] {
        let expected = [(ty.to_string(), ValueCategory::Connection)];
        assert_eq!(reads(&checked, name), expected, "{name}");
    }
}

/// GEN-7: in a generic body the instance says what the brackets read.
#[test]
fn an_element_of_a_type_parameter_is_read_in_each_instance() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn head<T, V>(value: T, like: V) -> V requires T in {str, bytes} => value[0]
const fn uses(text: str, data: bytes) -> str {
    let octet: i64 = head(data, 0)
    return head(text, "")
}
fn tail<T>(value: T) -> str requires T in {str} => value[-1]
fn lifted(word: str) -> str => tail(word)
"#,
    )]);
}

/// GEN-19e: value code reads the element of the value a `T?` or a `result`
/// has. In composition a connection of one rejects (condition 3, ERR-15),
/// but where a null test has proved it (ERR-12).
#[test]
fn a_nullable_is_read_in_value_code_and_not_of_a_connection() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
struct Line {
    text: str
    note: str?
}
const fn text(maybe: str?) -> str => maybe[0]
const fn data(maybe: bytes?) -> i64 => maybe[-1]
const fn named(maybe: str?) -> str => getitem_(maybe, 0)
const fn outcome(given: result<str, error>) -> str => given[0]
const fn both(given: result<bytes?, error>) -> i64 => given[0]
fn hook(maybe: str?) -> str {
    when modified(maybe) { return maybe[0] }
}
fn proved(maybe: str?) -> str => if maybe != null { maybe[0] } else { "" }
fn of_a_constant(i: i64, const maybe: str?) -> str => maybe[i]
fn read(word: str) -> result<str, error> { when { return ok(word) } }
fn lifted_text(maybe: str?) -> str => maybe[0] #! type/type.mismatch GEN-19
fn lifted_data(i: i64, maybe: bytes?) -> i64 => maybe[i] #! type/type.mismatch GEN-19
fn lifted_name(maybe: str?) -> str => getitem_(maybe, 0) #! type/type.mismatch GEN-19
fn of_a_field(line: Line) -> str => line.note[0] #! type/type.mismatch GEN-19
fn of_a_result(word: str) -> str => read(word)[0] #! type/type.mismatch GEN-19
fn of_both(given: result<bytes?, error>) -> i64 => given[0] #! type/type.mismatch GEN-19
"#,
    )]);
    assert_eq!(
        checked.findings[0].message,
        "this is a connection of `str?`, and an element is read from a `str`: read it in a \
         node, which says what a null or a failure does"
    );
}

/// GEN-7b, GEN-19e: a graph reads no element of a connection of a `str?`, so
/// one that lists it among the types of its base rejects where it is declared.
/// Value code reads each.
#[test]
fn a_nullable_connection_among_the_listed_types_is_refused_where_declared() {
    marked(&[(
        "m.hgl",
        r#"module m
fn first<T>(value: T) -> str requires T in {str} => value[0]
fn nullable<T>(value: T) -> str requires T in {str, str?} => value[0] #! operator/operator.no_candidate GEN-7, GEN-19
const fn ordinary<T>(value: T) -> str requires T in {str, str?} => value[0]
fn graph(word: str) -> str => first(word)
const fn value(word: str, maybe: str?) -> str => ordinary(word) + ordinary(maybe)
"#,
    )]);
}

/// GEN-7, GEN-19e condition 3, EXPR-7: a known wrapper type still needs its
/// element read checked when only the base's category awaited selection.
#[test]
fn an_element_read_is_checked_when_only_its_category_settles() {
    for (wrapper, value, element) in [
        ("str?", "\"ab\"", "str"),
        ("bytes?", "convert<bytes>(\"ab\")", "i64"),
        ("result<str, error>", "ok(\"ab\")", "str"),
        ("result<bytes, error>", "ok(convert<bytes>(\"ab\"))", "i64"),
        ("result<str?, error>", "ok(\"ab\")", "str"),
    ] {
        let source = format!(
            r#"module m
operator pick<T>(value: T) -> {wrapper}
impl const fn pick(value: list<i64>) -> {wrapper} => {value}
impl fn pick(value: list<f64>) -> {wrapper} {{ when valid(value) {{ return {value} }} }}

fn first<T>() -> {element} requires pick(list<T>) -> {wrapper} {{
    let empty: list<T> = []
    let wrapped = pick(empty)
    return wrapped[0]
}}

fn ordinary() -> {element} => first<i64>()
fn temporal() -> {element} => first<f64>() #! type/type.mismatch GEN-19
"#
        );
        marked(&[("m.hgl", &source)]);
    }
}

/// GEN-20b, EXPR-3: an element of a `str` or a `bytes`, and in a graph one of a
/// window, is read-only, whatever holds the value and whichever way it is
/// written to.
#[test]
fn an_element_of_text_bytes_or_a_window_is_never_assigned() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Line { text: str }
const fn set_to(var letter: str) { letter = "A" }
const fn add(var octet: i64) { octet += 1 }
const fn values(given: str, octets: bytes, line: Line) -> str {
    var text = given
    var data = octets
    var next = line
    var maybe: str? = given
    text[0] = "A" #! name/binding.immutable GEN-20
    text[0] += "A" #! name/binding.immutable GEN-20
    set_to(text[0]) #! name/binding.immutable GEN-20
    data[0] = 1 #! name/binding.immutable GEN-20
    data[0] += 1 #! name/binding.immutable GEN-20
    add(data[-1]) #! name/binding.immutable GEN-20
    next.text[0] = "A" #! name/binding.immutable GEN-20
    maybe[0] = "A" #! name/binding.immutable GEN-20
    given[0] = "A" #! name/binding.immutable GEN-20
    return text
}
fn hook(word: str) -> str {
    inject out
    state seen: str = "a"
    when {
        seen[0] = "A" #! name/binding.immutable GEN-20
        out[0] = "A" #! name/binding.immutable GEN-20
    }
}
fn graph(word: str, price: f64, window: rolling_window<f64, 3>) -> rolling_window<f64, 3> {
    var letters = word
    var next = window
    letters[0] = word #! name/binding.immutable GEN-20
    next[0] = price #! name/binding.immutable GEN-20
    next[-1] += price #! name/binding.immutable GEN-20
    return next
}
fn held(price: f64) -> rolling_window<f64, 3> {
    inject out
    when {
        out = price
        var copy_ = out
        copy_[0] = 1.0
    }
}
"#,
    )]);
}

/// GEN-19d, GEN-38: a candidate of `getitem_` or `setitem_` for one of these
/// types, or for the `T?` or the `result` of one, is refused where it is
/// declared. One whose first parameter is a type parameter alone is accepted,
/// and reads none of them.
#[test]
fn no_candidate_of_a_program_reads_text_bytes_or_a_window() {
    marked(&[(
        "m.hgl",
        r#"module m
impl const fn getitem_(container: str, key: i64) -> str => "" #! operator/impl.index GEN-38
impl const fn getitem_(container: str, key: str) -> str => "" #! operator/impl.index GEN-38
impl const fn getitem_(container: bytes, key: i64) -> i64 => 0 #! operator/impl.index GEN-38
impl const fn getitem_(container: str?, key: i64?) -> str => "" #! operator/impl.index GEN-38
impl const fn getitem_(container: result<bytes, error>, key: i64) -> i64 => 0 #! operator/impl.index GEN-38
impl fn getitem_(container: rolling_window<f64, 3>, key: i64) -> f64 { when { return 0.0 } } #! operator/impl.index GEN-38
impl fn getitem_<T, N, M>(container: rolling_window<T, N, M>, key: str) -> i64 { when { return 0 } } #! operator/impl.index GEN-38
"#,
    )]);
    let checked = marked(&[(
        "m.hgl",
        r#"module m
impl const fn getitem_<C>(container: C, key: i64) -> bool => true
const fn letter(text: str) -> str => text[0]
const fn named(text: str) -> str => getitem_(text, 0)
const fn octet(maybe: bytes?) -> i64 => getitem_(maybe, 0)
const fn whole(count: i64) -> bool => getitem_(count, 0)
fn lifted(word: str) -> str => getitem_(word, 0)
fn newest(window: rolling_window<f64, 3>) -> f64 => getitem_(window, -1)
"#,
    )]);
    for name in ["letter", "named", "octet", "lifted", "newest"] {
        assert_eq!(reads(&checked, name).len(), 1, "{name}");
    }
}

/// TYPE-14, GEN-21a condition 7: the `?` of a window says only that it can
/// be left out, so an element of one is read as of any window, by the
/// brackets and by `getitem_`, of a parameter, a field and a type parameter.
#[test]
fn an_element_of_a_window_that_may_be_left_out_is_read() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
struct Feed {
    tag: i64
    prices: rolling_window<f64, 3>?
}
fn latest(prices: rolling_window<f64, 3>?) -> f64 => prices[-1]
fn at(i: i64, prices: rolling_window<f64, 3>?) -> f64 => prices[i]
fn named(prices: rolling_window<f64, 3s, 1s>?) -> f64 => getitem_(prices, 0)
fn field(feed: Feed) -> f64 => feed.prices[-1]
fn bound(prices: rolling_window<f64, 3>?) -> f64 {
    let window = prices
    return window[0]
}
fn nullable_elements(prices: rolling_window<f64?, 3>?) -> f64? => prices[0]
fn generic<T>(value: T) -> f64 requires T in {rolling_window<f64, 3>, rolling_window<f64, 3>?} => value[-1]
fn through(prices: rolling_window<f64, 3>?) -> f64 => generic(prices)
fn hook(prices: rolling_window<f64, 3>?) -> f64 { when valid(prices) { return prices[-1] } }
fn left_out() -> f64 => latest()
fn wrong_index(prices: rolling_window<f64, 3>?) -> f64 => prices["a"] #! type/type.mismatch EXPR-5
fn wrong_result(prices: rolling_window<f64, 3>?) -> str => prices[0] #! type/type.mismatch EXPR-5
fn text(word: str?) -> str => word[0] #! type/type.mismatch GEN-19
"#,
    )]);
    for name in ["latest", "at", "named", "field", "bound"] {
        assert_eq!(
            reads(&checked, name),
            [("f64".to_string(), ValueCategory::Connection)],
            "{name}"
        );
    }
}

/// GEN-19a, FN-1: a constant expression reads one, and a constant index outside
/// a text whose characters are known fails there (UNIT-13).
#[test]
fn a_constant_is_an_element_of_one() {
    marked(&[(
        "m.hgl",
        r#"module m
const NAME: str = "né"
const DATA: bytes = convert<bytes>("PING")
const LAST: str = NAME[-1]
const FIRST: str = NAME[0][0]
const OCTET: i64 = DATA[0]
const LETTER: str = "abc"[1]
const fn by_letter<const L: str>() -> str => L
const fn is_last() -> str => by_letter<NAME[-1]>()
const fn only<const L: str>() -> str requires L == "é" => L
const fn valued() -> str => only<NAME[-1]>()
const fn other() -> str => only<NAME[0]>() #! constraint/requires.unmet GEN-3
const BAD: str = NAME[2] #! type/constant.failure UNIT-13
const BELOW: str = NAME[-3] #! type/constant.failure UNIT-13
"#,
    )]);
}

/// TYPE-14, TYPE-9, EXPR-7: omission leaves the collection intact.
/// An inner nullable payload needs a value read (ERR-12, GEN-19e).
#[test]
fn wrapped_atomic_indices() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
struct Book { rows: atomic<list<i64, 2>>? }
fn field(book: Book) -> i64 => book.rows[0]
fn folded(pair: atomic<tuple<i64, str>>?) -> str => pair[0 + 1]
fn named(pair: atomic<tuple<i64, str>>?) -> str => getitem_(pair, -1)
fn entry(book: atomic<dict<str, i64>>?) -> i64 => book["a"]
fn past(pair: atomic<tuple<i64, str>>?) -> i64 => pair[9] #! type/tuple.index EXPR-7
fn below(pair: atomic<tuple<i64, str>>?) -> i64 => getitem_(pair, -3) #! type/tuple.index EXPR-7
fn live(i: i64, pair: atomic<tuple<i64, str>>?) -> i64 => pair[i] #! phase/connection.as_constant FN-3
fn wrong(pair: atomic<tuple<i64, str>>?) -> bool => pair[0] #! type/type.mismatch EXPR-5
fn index(xs: atomic<list<i64, 2>>?) -> i64 => xs["a"] #! type/type.mismatch EXPR-5
fn key(book: atomic<dict<str, i64>>?) -> i64 => book[4] #! type/type.mismatch EXPR-5
fn unproved(pair: atomic<tuple<i64, str>?>) -> i64 => pair[0] #! type/type.mismatch GEN-19
fn nullable(xs: atomic<list<i64, 2>?>?) -> i64 => getitem_(xs, 0) #! type/type.mismatch GEN-19
fn nullable_dict(book: atomic<dict<str, i64>?>) -> i64 => book["a"] #! type/type.mismatch GEN-19
fn hook(xs: atomic<list<i64, 2>?>) -> i64 { when { return xs[0] } }
"#,
    )]);
    for (name, ty) in [
        ("field", "i64"),
        ("folded", "str"),
        ("named", "str"),
        ("entry", "i64"),
    ] {
        assert_eq!(
            reads(&checked, name),
            [(ty.to_string(), ValueCategory::Connection)]
        );
    }
}

/// GEN-8, GEN-19d/e: even a partial list of written types binds the
/// language's read. C, K and V each constrain it.
#[test]
fn written_index_types() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
impl const fn getitem_<C>(container: C, key: i64) -> bool => false
const fn rows(xs: list<i64>) -> i64 => getitem_<list<i64>, i64, i64>(xs, 0)
const fn book(xs: dict<str, i64>) -> i64 => getitem_<dict<str, i64>, str, i64>(key: "a", container: xs)
const fn pair(xs: tuple<i64, str>) -> str => getitem_<tuple<i64, str>, i64, str>(xs, 1)
const fn maybe(xs: list<i64>?) -> i64 => getitem_<list<i64>?>(xs, 0)
const fn other(x: i64) -> bool => getitem_<i64>(x, 0)
const fn count(xs: list<i64>) -> i64 => getitem_<list<i64>, i64, i64, i64>(xs, 0) #! type/generic.argument_count GEN-8
const fn wrong_c(xs: list<i64>) -> i64 => getitem_<list<str>>(xs, 0) #! type/type.mismatch EXPR-5
const fn wrong_k(xs: list<i64>) -> i64 => getitem_<list<i64>, str>(xs, 0) #! type/type.mismatch EXPR-5
const fn wrong_v(xs: list<i64>) -> bool => getitem_<list<i64>, i64, bool>(xs, 0) #! type/type.mismatch EXPR-5
const fn partial(xs: list<i64>?) -> bool => getitem_<list<i64>?>(xs, 0) #! type/type.mismatch EXPR-5
"#,
    )]);
    for name in ["rows", "book", "pair", "maybe"] {
        assert_eq!(reads(&checked, name).len(), 1, "{name}");
    }
}

/// EXPR-2, GEN-19b/d: a positional argument cannot follow a label.
/// Both orders are valid when the operands are named.
#[test]
fn projection_argument_order() {
    let checked = super::common::check(&[(
        "m.hgl",
        r#"module m
struct Box { item: i64 }
const fn bad(xs: list<i64>) -> i64 => getitem_<list<i64>>(container: xs, 0)
const fn field(b: Box) -> i64 => getattr_(value: b, "item")
const fn mixed(xs: list<i64>) -> i64 => getitem_<list<i64>>(xs, key: 0)
const fn named(xs: list<i64>) -> i64 => getitem_(container: xs, key: 0)
const fn reversed(xs: list<i64>) -> i64 => getitem_<list<i64>>(key: 0, container: xs)
"#,
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:74 type/argument.order EXPR-2",
            "m.hgl:4:53 type/argument.order EXPR-2",
        ],
        "{}",
        checked.report
    );
}

/// ERR-12/15, GEN-8/19e: both wrappers must be read before fitting
/// the key and comparing V with the collection's element type.
#[test]
fn nullable_result_indices() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
const fn brackets(xs: result<list<i64>, error>?) -> i64 => xs[0]
const fn written(xs: result<list<i64>, error>?) -> i64 => getitem_<list<i64>, i64, i64>(xs, 0)
const fn wrong(xs: result<list<i64>, error>?) -> bool => getitem_<list<i64>, i64, bool>(xs, 0) #! type/type.mismatch EXPR-5
const fn key(xs: result<list<i64>, error>?) -> i64 => getitem_<list<i64>>(xs, "a") #! type/type.mismatch EXPR-5
const fn bound(xs: result<list<i64, 2>, error>?) -> i64 => xs[2] #! type/list.index EXPR-7
"#,
    )]);
    for name in ["brackets", "written"] {
        assert_eq!(
            reads(&checked, name),
            [("i64".to_owned(), ValueCategory::Value)]
        );
        let mut path = Vec::new();
        walk_statement_nodes(&body(&checked, name).statements, &mut |node| {
            if let Node::Expression(expr) = node {
                match expr.kind {
                    ExprKind::Index { .. } => path.push("index"),
                    ExprKind::Raised { .. } => path.push("success"),
                    ExprKind::NullRead { .. } => path.push("nullable"),
                    _ => {}
                }
            }
        });
        assert_eq!(path, ["index", "success", "nullable"], "{name}");
    }
}

/// GEN-7, GEN-8: the same checks apply after a graph's arguments settle.
#[test]
fn settled_written_index_types() {
    // EXPR-1/2: grouping can disappear from either argument in typed IR.
    for (rows, types, operands, finding) in [
        ("list<i64>", "list<i64>, T, i64", "chosen, 0", ""),
        ("list<i64>", "list<i64>", "(chosen), 0", ""),
        (
            "list<i64>",
            "list<i64>",
            "key: (0), container: (chosen)",
            "",
        ),
        (
            "list<i64>",
            "list<i64>, str, i64",
            "chosen, 0",
            "#! type/type.mismatch EXPR-5",
        ),
        (
            "list<i64>",
            "list<i64>, T, bool",
            "chosen, 0",
            "#! type/type.mismatch EXPR-5",
        ),
        (
            "result<list<i64>, error>?",
            "list<i64>, i64, i64",
            "chosen, 0",
            "#! type/type.mismatch ERR-15",
        ),
        (
            "result<list<i64>, error>?",
            "list<i64>, i64, bool",
            "chosen, 0",
            "#! type/type.mismatch EXPR-5",
        ),
        (
            "result<list<i64>, error>",
            "result<list<i64>, error>, i64, i64",
            "chosen, 0",
            "#! type/type.mismatch ERR-15",
        ),
    ] {
        let source = format!(
            r#"module m
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
fn read<T>(const input: T, const rows: {rows}) -> i64 {{
    let chosen = if predicate(input) {{ rows }}
    return getitem_<{types}>({operands})
}}
fn used(const rows: {rows}) -> i64 => read(1, rows) {finding}
"#
        );
        marked(&[("m.hgl", &source)]);
    }
}

/// GEN-2b, GEN-19a, EXPR-9, TYPE-10/11: C supplies a literal's
/// context and takes fixed lists and lifted windows as list parameters.
#[test]
fn written_index_fits() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn entry() -> i64 => getitem_<dict<str, i64>, str, i64>({"a": 1}, "a")
const fn fixed(xs: list<i64, 2>) -> i64 => getitem_<list<i64>>(xs, 0)
const fn past(xs: list<i64, 2>) -> i64 => getitem_<list<i64>>(xs, 2) #! type/list.index EXPR-7
fn lifted(xs: rolling_window<i64, 3>) -> i64 => getitem_<list<i64>>(xs, 0)
fn wrong(xs: rolling_window<i64, 3>) -> i64 => getitem_<list<str>>(xs, 0) #! type/type.mismatch EXPR-5
"#,
    )]);
}

/// TIME-1/4, GEN-19d: calls and brackets name the same child.
#[test]
fn written_index_guards() {
    marked(&[(
        "m.hgl",
        r#"module m
fn fixed(xs: list<i64, 2>) -> i64 {
    when valid(xs[0]) { return getitem_<list<i64, 2>, i64, i64>(xs, 0) + 1 }
}
fn named(xs: list<i64, 2>) -> i64 {
    when valid(getitem_<list<i64>>(key: 0, container: xs)) { return xs[0] + 1 }
}
fn sibling(xs: list<i64, 2>) -> i64 {
    when valid(xs[0]) { return getitem_(xs, 1) + 1 } #! phase/payload.unguarded TIME-1
}
fn grouped(xs: list<i64>) -> i64 {
    when valid(xs[0]) { return (getitem_<list<i64>>(key: 0, container: xs)) + 1 }
}
fn growing(xs: list<i64>) -> i64 {
    when valid(xs) { return getitem_<list<i64>, i64, i64>(xs, 0) + 1 } #! phase/payload.unguarded TIME-1
}
"#,
    )]);
}

/// GEN-7/8, TYPE-9: V still constrains a projection whose result
/// settles after selection, even when the destination accepts it.
#[test]
fn written_projection_after_selection() {
    for (field, finding) in [
        ("atomic<Inner>", ""),
        ("Inner", "#! type/type.mismatch EXPR-5"),
    ] {
        let source = format!(
            r#"module m
struct Inner {{ n: i64 }}
struct Holder {{ inner: atomic<Inner> }}
operator make_holder<T>(input: T) -> Holder
impl const fn make_holder<T>(input: T) -> Holder => Holder(inner: Inner(n: 1))
impl fn make_holder(input: i64) -> Holder {{ when {{ return Holder(inner: Inner(n: input)) }} }}
fn read_holder<T>(const input: T) -> atomic<Inner> {{
    let built = make_holder(input)
    return getattr_<Holder, {field}>(built, "inner")
}}
fn connection() -> atomic<Inner> => read_holder(1) {finding}
"#
        );
        marked(&[("m.hgl", &source)]);
    }
}

/// GEN-7 D1, GEN-8, EXPR-8, IDX-3: the tuple fixes position zero
/// even without a call. Only an undecided comparison waits for selection.
#[test]
fn written_tuple_result_type() {
    let mismatch = "#! type/type.mismatch EXPR-5";
    for (element, finding, use_read) in [
        ("bool", mismatch, ""),
        ("bool", mismatch, "fn used() -> i64 => read(1)"),
        ("list<T>", mismatch, ""),
        ("T", "", "fn used() -> i64 => read(1)"),
        (
            "T",
            "",
            r#"fn used() -> i64 => read("s") #! type/type.mismatch EXPR-5"#,
        ),
    ] {
        let source = format!(
            r#"module m
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
fn read<T>(const input: T) -> i64 {{
    let chosen = if predicate(input) {{ 1 }}
    return getitem_<tuple<i64, i64>, i64, {element}>((chosen, 2), 0) {finding}
}}
{use_read}
"#
        );
        marked(&[("m.hgl", &source)]);
    }
}

/// EXPR-2, GEN-19d: a call changing n must precede the list that reads n.
#[test]
fn written_index_argument_order() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
const fn set_key(var n: i64) -> i64 {
    n = 1
    return 0
}
const fn read() -> i64 {
    var n = 0
    return getitem_<list<i64>>(key: set_key(n), container: [n])
}
const fn inferred() -> i64 {
    var n = 0
    return getitem_(key: (set_key(n)), container: [n])
}
"#,
    )]);
    for name in ["read", "inferred"] {
        let mut order = Vec::new();
        walk_statement_nodes(&body(&checked, name).statements, &mut |node| {
            if let Node::Expression(value) = node {
                match value.kind {
                    ExprKind::Call { .. } => order.push("key"),
                    ExprKind::Sequence(_) => order.push("list"),
                    _ => {}
                }
            }
        });
        assert_eq!(order, ["key", "list"], "{name}");
    }
}

/// IDX-1, IDX-3, GEN-2b, EXPR-5/8/9: the written type reaches
/// aggregate entries and the value at the end of a block.
#[test]
fn contextual_projection_literals() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn pair() -> f64 => getitem_<tuple<f64, i64>, i64, f64>((1, 2), 0)
const fn braces() -> f64 => getitem_<dict<str, f64>>({"x": 1}, "x")
const fn tail() -> f64 => getitem_<tuple<f64, i64>>({ let n = 2
    (1, n)
}, 0)
const fn wrong(n: str) -> f64 => getitem_<tuple<f64, i64>>((n, 2), 0) #! type/type.mismatch EXPR-5
"#,
    )]);
}

/// IDX-1, IDX-6, TYPE-5, GEN-8/19d: the schema decides whether the
/// braces denote a struct even where the field name also denotes a key.
#[test]
fn contextual_projection_schema() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
struct Track { x: i64 }
impl const fn getitem_(container: Track, key: i64) -> i64 => container.x
const fn item(x: str) -> i64 => getitem_<Track>({x: 1}, 0)
const fn field(x: str) -> i64 => getattr_<Track, i64>({x: 1}, "x")
const fn dictionary(x: str) -> i64 => getitem_<dict<str, i64>>({x: 1}, x)
"#,
    )]);
    assert_eq!(
        super::common::selected(&checked, "item"),
        ["getitem_(Track, i64)"]
    );
    assert_eq!(reads(&checked, "dictionary").len(), 1);
}

/// GEN-7/8, TYPE-3, ERR-3: the owner and the result are separate
/// constraints on a projection whose type or category settles later.
#[test]
fn settled_projection_constraints() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Box<U> { item: U }
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
fn read<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { 1 }
    let b = Box(item: chosen)
    return getattr_<Box<str>, i64>(b, "item")
}
fn used() -> i64 => read(1) #! type/type.mismatch EXPR-5
operator probe<T>(input: T) -> result<i64, error>
impl const fn probe<T>(input: T) -> result<i64, error> => ok(7)
impl fn probe(input: i64) -> result<i64, error> { when { return ok(input) } }
fn guarded<T>(const input: T) -> i64 {
    let outcome = probe(input)
    if is_ok(outcome) { return getattr_<result<i64, error>, bool>(outcome, "value") }
    return 0
}
fn ordinary() -> i64 => guarded("s") #! type/type.mismatch EXPR-5
"#,
    )]);
}

/// GEN-2b/e, EXPR-5: the written owner supplies the expected result of
/// a constructor or a generic call, including the integer literal inside.
#[test]
fn contextual_projection_calls() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Box<T> { item: T }
const fn singleton<T>(x: T) -> list<T> => [x]
const fn field() -> f64 => getattr_<Box<f64>, f64>(Box(item: 1), "item")
const fn item() -> f64 => getitem_<list<f64>>(singleton(1), 0)
const fn wrong() -> f64 => getitem_<list<f64>>(singleton("bad"), 0) #! type/type.mismatch EXPR-5
"#,
    )]);
}
