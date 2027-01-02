//! GEN-7's instance obligations (hgl-compiler#1040, steps 2 and 3): what a
//! generic declaration leaves to its instances, recorded where it is
//! admitted, and read by each instance that needs it. Each test cites
//! its rule and the issue its program comes from.

use crate::common;
use hgl_analyser::Obligations;

use common::{Checked, module};
use hgl_analyser::obligations::{Entry, Need};

/// No lines.
const NONE: [&str; 0] = [];

/// The declaration `name` of module `m` as a `(module, declaration)`.
fn declared(checked: &Checked, name: &str) -> (usize, usize) {
    let module = checked
        .program
        .modules
        .iter()
        .position(|module| module.path == "m")
        .expect("module m exists");
    let declaration = checked.program.modules[module]
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect("the declaration exists");
    (module, declaration)
}

/// GEN-7, I3 (#681): "In the instance the call is of the type its
/// selected candidate gives". `Need(inner: values)` is judged in
/// `outer<i64>`, where `values` is a `list<i64, 3>`; the declaration
/// records the use at the construction and rejects nothing.
#[test]
fn a_use_of_a_selected_result_is_left_to_each_instance() {
    let checked = module(concat!(
        "operator items_of<T, C>(value: T) -> C\n",
        "impl const fn items_of<T>(value: T) -> list<i64, 2> => [1, 2]\n",
        "impl const fn items_of(value: i64) -> list<i64, 3> => [value, value + 1, value + 2]\n",
        "struct Need<T> requires T in {list<i64, 3>, i64} { inner: T }\n",
        "const fn outer<T>(value: T) -> i64 {\n",
        "    let values = items_of(value)\n",
        "    return Need(inner: values).inner[0]\n",
        "}\n",
        "test t { assert outer(5) == 5 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let outer = declared(&checked, "outer");
    let obligations = checked.program.obligations(outer);
    let deferred: Vec<_> = obligations
        .iter()
        .filter(|obligation| obligation.need == Need::Always)
        .map(|obligation| (obligation.entry, checked.program.slice(obligation.at)))
        .collect();
    assert_eq!(deferred, [(Entry::ResultUse, Some("Need(inner: values)"))]);
}

/// GEN-7, I3 and GEN-3 (#681): where the selected candidate's result does
/// not meet the `requires`, the instance rejects at the call that makes
/// it, outside every generic body.
#[test]
fn an_instance_whose_selected_result_fails_rejects_at_its_making_call() {
    let checked = module(concat!(
        "operator items_of<T, C>(value: T) -> C\n",
        "impl const fn items_of<T>(value: T) -> list<i64, 2> => [1, 2]\n",
        "impl const fn items_of(value: i64) -> list<i64, 3> => [value, value + 1, value + 2]\n",
        "struct Need<T> requires T in {list<i64, 3>, i64} { inner: T }\n",
        "const fn outer<T>(value: T) -> i64 {\n",
        "    let values = items_of(value)\n",
        "    return Need(inner: values).inner[0]\n",
        "}\n",
        "test t { assert outer(5) == 5 }\n",
        "test bad { assert outer(\"x\") == 1 }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:19 constraint/requires.unmet GEN-3"]
    );
}

/// GEN-3, GEN-7, D1 and D3: a struct's `requires` that fails whatever
/// the selected results are, for a concrete argument beside one, is the
/// declaration's: it rejects where the declaration is written, with no
/// call. Only what a provisional argument decides is left to instances.
#[test]
fn an_instance_independent_requires_rejects_where_it_is_declared() {
    let checked = module(concat!(
        "operator items_of<T, C>(value: T) -> C\n",
        "impl const fn items_of<T>(value: T) -> list<i64, 2> => [1, 2]\n",
        "impl const fn items_of(value: i64) -> list<i64, 3> => [value, value + 1, value + 2]\n",
        "struct Pair<A, B> requires B in {i64} {\n",
        "    first: A\n",
        "    second: B\n",
        "}\n",
        "export const fn wrong<T>(value: T) -> i64 {\n",
        "    let values = items_of(value)\n",
        "    return Pair(first: values, second: \"x\").first[0]\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:12 constraint/requires.unmet GEN-3"]
    );
    let wrong = declared(&checked, "wrong");
    assert!(
        checked
            .program
            .obligations(wrong)
            .iter()
            .all(|obligation| obligation.need != Need::Always)
    );
}

/// GEN-3, GEN-7, EXPR-5 (#734): a membership trial reads an operator
/// call's result given to another call, or to an operator, as the
/// member's instance types it: `n1(items, 1)` is an `f64` for `V` =
/// `f64`, its literal read as the selected candidate's parameter.
#[test]
fn a_trial_types_a_selected_result_as_the_members_instance_does() {
    let checked = module(concat!(
        "operator n1<L, C>(items: C, zero: L? = null) -> L\n",
        "impl const fn n1<V>(items: list<V>, zero: V? = null) -> V\n",
        "    requires V in {i64, f64} => if zero == null { items[0] } else { zero + items[0] }\n",
        "const fn chained<V>(items: list<V>) -> V requires V in {i64, f64} => n1(items, n1(items, 1))\n",
        "const fn product<V>(items: list<V>) -> V requires V in {i64, f64} => n1(items, 1) * n1(items, 2)\n",
        "test t {\n",
        "    assert chained([1.5, 2.0]) == 4.0\n",
        "    assert product([3, 4]) == 20\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7, EXPR-5 (#734, #5630): a trial follows nine calls below the outermost. With
/// one more, the innermost literal result keeps its provisional `i64`, which no
/// candidate takes for `V` = `f64`.
#[test]
fn a_trial_follows_nested_calls_to_its_depth() {
    let summary = |calls: usize| {
        let nested = (1..calls).fold("n1(items, 1)".to_owned(), |inner, _| {
            format!("n1(items, {inner})")
        });
        module(&format!(
            concat!(
                "operator n1<L, C>(items: C, zero: L? = null) -> L\n",
                "impl const fn n1<V>(items: list<V>, zero: V? = null) -> V\n",
                "    requires V in {{i64, f64}} => if zero == null {{ items[0] }} else {{ zero + items[0] }}\n",
                "const fn chained<V>(items: list<V>) -> V requires V in {{i64, f64}} => {nested}\n",
            ),
            nested = nested
        ))
        .summary()
    };
    assert_eq!(summary(10), NONE);
    assert_eq!(
        summary(11),
        ["m.hgl:5:70 operator/operator.no_candidate GEN-5"]
    );
}

/// GEN-7, D2 (#806): a use no listed member admits rejects where it is
/// declared, with no call: the trial still judges it, with each member's
/// own result in place.
#[test]
fn a_use_no_member_admits_rejects_where_it_is_declared() {
    let checked = module(concat!(
        "operator n1<L, C>(items: C, zero: L? = null) -> L\n",
        "impl const fn n1<V>(items: list<V>, zero: V? = null) -> V\n",
        "    requires V in {i64, f64} => if zero == null { items[0] } else { zero + items[0] }\n",
        "export const fn bad<V>(items: list<V>) -> V requires V in {i64, f64} => n1(items, 1) + \"a\"\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:86 operator/operator.no_candidate OPS-1"]
    );
}

/// GEN-7: a declaration with nothing its instances decide records only
/// obligations an instance's inputs bring (a test's candidates, a type
/// parameter bound to none or to `signal`, const inputs): an ordinary
/// instance reads nothing again.
#[test]
fn a_plain_declaration_leaves_its_instances_nothing_to_read() {
    let checked = module(concat!(
        "const fn same<T>(value: T) -> T => value\n",
        "test t { assert same(1) == 1 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let obligations = checked.program.obligations(declared(&checked, "same"));
    let needs: Vec<_> = obligations
        .iter()
        .map(|obligation| obligation.need)
        .collect();
    assert_eq!(
        needs,
        [
            Need::TestScope,
            Need::NoResult,
            Need::Signal,
            Need::Constants
        ]
    );
}

/// GEN-7, EXPR-7 (#2777): a field read through a type parameter leaves
/// its resolution to each instance, where the concrete struct supplies
/// the field and its type: under equality, membership, struct category,
/// inheritance, `let` bindings, wrappers (`atomic<T>`, `T?`, `delta<T>`),
/// and a node hook. A field of a concrete generic struct (`h.v` on
/// `Holder<T>`) needs no reread.
#[test]
fn a_field_read_through_a_type_parameter_resolves_in_each_instance() {
    let checked = module(concat!(
        "abstract struct Shape { name: str }\n",
        "struct Plain { name: str }\n",
        "struct Outer { inner: Plain }\n",
        "struct Round : Shape { radius: f64 }\n",
        "struct Square : Shape { side: f64 }\n",
        "struct Holder<T> { v: T }\n",
        "const fn eq_read<T>(value: T) -> str requires T == Plain => value.name\n",
        "const fn one_read<T>(value: T) -> str requires T in {Round} => value.name\n",
        "const fn two_read<T>(value: T) -> str requires T in {Round, Square} {\n",
        "    let label: str = value.name\n",
        "    return label\n",
        "}\n",
        "const fn cat_read<T>(value: T) -> str requires T in struct => value.name\n",
        "const fn parent_read<T>(value: T) -> str requires T is Shape => value.name\n",
        "const fn nullable_read<T>(value: T?) -> str requires T == Plain => value.name\n",
        "const fn result_read<T>(value: result<T, error>) -> result<str, error> requires T == Plain => ok(value.name)\n",
        "const fn chained_read<T>(value: T) -> str requires T == Outer => value.inner.name\n",
        "const fn lambda_read<T>(value: T) -> str requires T == Plain => (fn() -> str => value.name)()\n",
        "const fn holder_read<T>(h: Holder<T>) -> T => h.v\n",
        "fn node_read<T>(value: atomic<T>) -> str requires T == Plain {\n",
        "    when { return value.name }\n",
        "}\n",
        "fn graph_plain<T>(value: T) -> str requires T == Plain => value.name\n",
        "fn graph_read<T>(value: atomic<T>) -> str requires T == Plain => value.name\n",
        "fn delta_read<T>(change: delta<T>) -> str? requires T == Plain => change.name\n",
        "test t {\n",
        "    let p = Plain(name: \"p\")\n",
        "    let o = Outer(inner: p)\n",
        "    let r = Round(name: \"r\", radius: 1.0)\n",
        "    let s = Square(name: \"s\", side: 2.0)\n",
        "    assert eq_read(p) == \"p\"\n",
        "    assert one_read(r) == \"r\"\n",
        "    assert two_read(r) == \"r\"\n",
        "    assert two_read(s) == \"s\"\n",
        "    assert cat_read(p) == \"p\"\n",
        "    assert parent_read(s) == \"s\"\n",
        "    assert nullable_read(p) == \"p\"\n",
        "    assert result_read(ok(p)) == ok(\"p\")\n",
        "    assert chained_read(o) == \"p\"\n",
        "    assert lambda_read(p) == \"p\"\n",
        "    assert holder_read(Holder(v: 3)) == 3\n",
        "    assert eval node_read(value: [p]) == [\"p\"]\n",
        "    assert eval graph_plain(value: [p]) == [\"p\"]\n",
        "    assert eval graph_read(value: [p]) == [\"p\"]\n",
        "    assert eval delta_read(change: [delta<Plain>(name: \"x\")]) == [\"x\"]\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for name in [
        "eq_read",
        "one_read",
        "two_read",
        "cat_read",
        "parent_read",
        "nullable_read",
        "result_read",
        "chained_read",
        "lambda_read",
        "node_read",
        "graph_plain",
        "graph_read",
        "delta_read",
    ] {
        let obligations = checked.program.obligations(declared(&checked, name));
        assert!(
            obligations
                .iter()
                .any(|obligation| obligation.need == Need::Always
                    && obligation.entry == Entry::ResultUse),
            "{name} should record an instance obligation: {obligations:?}"
        );
    }
    let holder = checked
        .program
        .obligations(declared(&checked, "holder_read"));
    assert!(
        holder
            .iter()
            .all(|obligation| obligation.need != Need::Always),
        "Holder<T>.v should not force an instance reread: {holder:?}"
    );
}

/// GEN-7b, GEN-19: `value.name` is a call of `getattr_`, so a member of a type
/// parameter that nothing bounds, or of one with a listed type that has no such
/// member, rejects where it is declared, with a call or with none (#677).
#[test]
fn a_member_of_a_bare_type_parameter_rejects_where_it_is_declared() {
    let declared = concat!(
        "struct Plain { name: str }\n",
        "struct Other { size: i64 }\n",
        "const fn bare<T>(value: T) -> str => value.name\n",
        "const fn nullable<T>(value: T?) -> str => value.name\n",
        "const fn one_lacks_it<T>(value: T) -> str requires T in {Plain, Other} => value.name\n",
        "const fn no_field<T>(value: T) -> str requires T is Plain => value.title\n",
        "const fn lacks_it_still<T>(value: T) -> str requires T in {Plain, Other} && T in struct => value.name\n",
        "const fn fields<T>(value: T) -> str requires T == Other && each F in field_types(T) { F == i64 } => value.name\n",
        "const fn either<T>(value: T) -> str requires (T == Other || T == Plain) && T in struct => value.name\n",
        "const fn beside<T>(value: T) -> str requires T == Plain || T in struct => value.name\n",
        "fn graph<T>(value: T) -> str => value.name\n",
        "fn node<T>(value: T) -> str { when valid(value) { return value.name } }\n",
        "const fn listed<T>(value: T) -> str requires T in {Plain} => value.name\n",
        "const fn stated<T>(value: T) -> str requires getattr_(T, str) -> str => value.name\n",
        "const fn selected<T>(value: T) -> str {\n",
        "    if T is Plain { return value.name }\n",
        "    return \"\"\n",
        "}\n",
    );
    let calls = "test calls {\n    bare(Plain(name: \"a\"))\n    bare(1)\n}\n";
    for source in [declared.to_string(), format!("{declared}{calls}")] {
        let checked = module(&source);
        let rejected = |line: usize, column: usize| {
            format!("m.hgl:{line}:{column} operator/operator.no_candidate GEN-7, GEN-19")
        };
        assert_eq!(
            checked.summary(),
            [
                rejected(4, 44),
                rejected(5, 49),
                rejected(6, 81),
                rejected(7, 68),
                rejected(8, 98),
                rejected(9, 107),
                rejected(10, 97),
                rejected(12, 39),
                rejected(13, 64),
            ],
            "{}",
            checked.report
        );
    }
}

/// GEN-7, EXPR-7 (#2777): when listed types give the same field name
/// different types, each instance reads the field with its own type,
/// selects operators for that type, and rejects a mismatched or missing
/// field at the making call.
#[test]
fn a_type_parameter_field_keeps_each_instances_own_field_type() {
    let checked = module(concat!(
        "struct IntBox { value: i64 }\n",
        "struct StrBox { value: str }\n",
        "struct Empty { other: bool }\n",
        "operator tag<X>(x: X) -> str\n",
        "impl const fn tag(x: i64) -> str => format(\"i:{}\", x)\n",
        "impl const fn tag(x: str) -> str => format(\"s:{}\", x)\n",
        "const fn tagged<T>(box: T) -> str requires T in {IntBox, StrBox} => tag(box.value)\n",
        "const fn as_int<T>(box: T) -> i64 requires T in {IntBox, StrBox} => box.value\n",
        "const fn any_struct<T>(box: T) -> i64 requires T in struct => box.value\n",
        "const fn ok_i() -> str => tagged(IntBox(value: 7))\n",
        "const fn ok_s() -> str => tagged(StrBox(value: \"a\"))\n",
        "const fn ok_int() -> i64 => as_int(IntBox(value: 7))\n",
        "const fn wrong_type() -> i64 => as_int(StrBox(value: \"a\"))\n",
        "const fn missing_field() -> i64 => any_struct(Empty(other: true))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:33 type/type.mismatch EXPR-5",
            "m.hgl:15:36 name/member.unknown EXPR-7",
        ],
        "{}",
        checked.report
    );
}

/// FN-20, GEN-7 (#2777): a dependent member read inside an `expect` line
/// alone records `Need::Lines` and does not force the body to reread.
#[test]
fn a_type_parameter_field_in_expect_records_only_a_line_obligation() {
    let checked = module(concat!(
        "errors { \"name.empty\" }\n",
        "struct Plain { name: str }\n",
        "const fn checked_arg<T>(value: T) -> T requires T == Plain\n",
        "    expect value.name != \"\" raises \"name.empty\"\n",
        "=> value\n",
        "test t { assert checked_arg(Plain(name: \"a\")).name == \"a\" }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let obligations = checked
        .program
        .obligations(declared(&checked, "checked_arg"));
    assert!(
        obligations
            .iter()
            .any(|obligation| obligation.need == Need::Lines),
        "expected a Need::Lines obligation: {obligations:?}"
    );
    assert!(
        obligations
            .iter()
            .all(|obligation| obligation.need != Need::Always),
        "expect-only field read should not force a body reread: {obligations:?}"
    );
}

/// TYPE-16, GEN-7a (#2777): `delta<T?>` and `delta<atomic<T?>>` already
/// have a known layout whose only property is `value`. Unknown properties
/// still reject at the declaration even when never called, and valid
/// `.value` reads resolve without forcing a body reread.
#[test]
fn a_known_nullable_delta_layout_checks_at_declaration() {
    let checked = module(concat!(
        "export const fn bad_opt<T>(d: delta<T?>) -> i64 requires T == i64 => d.missing\n",
        "export const fn bad_atomic<T>(d: delta<atomic<T?>>) -> i64 requires T == i64 => d.missing\n",
        "const fn ok_opt<T>(d: delta<T?>) -> delta<T>? => d.value\n",
        "const fn ok_atomic<T>(d: delta<atomic<T?>>) -> T? => d.value\n",
        "struct Plain { name: str }\n",
        "test t {\n",
        "    assert ok_opt(delta<i64?>(value: 3)) == 3\n",
        "    let p = Plain(name: \"a\")\n",
        "    assert ok_atomic(delta<atomic<Plain?>>(value: p)) == p\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:72 name/member.unknown TYPE-16",
            "m.hgl:3:83 name/member.unknown TYPE-16",
        ],
        "{}",
        checked.report
    );
    for name in ["ok_opt", "ok_atomic"] {
        let obligations = checked.program.obligations(declared(&checked, name));
        assert!(
            obligations
                .iter()
                .all(|obligation| obligation.need != Need::Always),
            "{name} has a known delta layout and should not force a body reread: {obligations:?}"
        );
    }
}
