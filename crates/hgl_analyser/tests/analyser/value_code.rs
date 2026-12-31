//! The analyser against value code, a test's statements outside an
//! `eval` or a `run` and an application's statements (TST-3, UNIT-14,
//! GEN-5), and against the constructor form of a delta that is no type
//! of its own (TYPE-16). Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{body, check, module};
use hgl_analyser::hir::{Callee, Expr, ExprKind, Node, Stmt, walk_statement_nodes};

/// The functions and operators the tests call: `pass` a graph, `node_of`
/// a node, `twice` a `const fn`; `scaled` an operator whose one
/// candidate is a node, `halved` one whose one candidate is an `impl
/// const fn`, and `paired` one with both, of one parameter type.
const DECLARED: &str = concat!(
    "fn pass(value: i64) -> i64 => value\n",
    "const fn twice(value: i64) -> i64 => value * 2\n",
    "fn node_of(value: i64) -> i64 {\n",
    "    when { return value }\n",
    "}\n",
    "export operator scaled<T>(value: T) -> T\n",
    "impl fn scaled(value: i64) -> i64 {\n",
    "    when { return value }\n",
    "}\n",
    "export operator halved<T>(value: T) -> T\n",
    "impl const fn halved(value: i64) -> i64 => value\n",
    "operator paired<T>(value: T) -> T\n",
    "impl fn paired(value: i64) -> i64 {\n",
    "    when { return value }\n",
    "}\n",
    "impl const fn paired(value: i64) -> i64 => value\n",
);

/// CTRL-12/16: each field has its own type and name while its pass
/// is checked. An ordinary collection iteration name is dynamic.
#[test]
fn ordinary_struct_iteration_checks_each_selected_field_type() {
    let checked = module(concat!(
        "struct Quote {\n",
        "    label: str\n",
        "    bid: i64\n",
        "}\n",
        "const fn checked(quote: Quote) {\n",
        "    for name, value in quote {\n",
        "        if name == \"bid\" {\n",
        "            let invalid: str = value\n",
        "        }\n",
        "    }\n",
        "}\n",
        "const fn runtime_label(entries: list<str>) {\n",
        "    for name in entries {\n",
        "        switch \"bid\" {\n",
        "            case name: { }\n",
        "        }\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:32 type/type.mismatch EXPR-5",
            "m.hgl:16:18 type/switch.label_constant CTRL-12",
        ]
    );
}

/// CTRL-12, GEN-3/7: a struct constraint establishes the sequence shape.
/// Nothing establishes a particular field type for the generic body.
#[test]
fn generic_struct_iteration_requires_a_shape_and_checks_field_operations() {
    let checked = module(concat!(
        "operator integer_only(value: i64) -> i64\n",
        "impl const fn integer_only(value: i64) -> i64 => value\n",
        "const fn shape<S>(row: S) { for name in row {} }\n",
        "const fn fields<S>(row: S) requires S in struct {\n",
        "    for name, item in row { let invalid = integer_only(item) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:41 type/type.mismatch CTRL-12",
            "m.hgl:6:43 operator/operator.no_candidate GEN-5",
        ]
    );
}

/// GEN-19, CTRL-15: `getattr_(x, name)` with a constant name is the read
/// `x.name`: a literal, a named argument and the name of a field loop's
/// pass, in a generic body and an ordinary one. A name that is not a
/// constant leaves the call to the operator, which has no candidate.
#[test]
fn a_constant_getattr_name_reads_the_member() {
    let checked = module(concat!(
        "struct Point {\n",
        "    x: f64\n",
        "    y: f64\n",
        "}\n",
        "struct Flat { x: f64 }\n",
        "operator rank<L, R>(lhs: L, rhs: R) -> i64\n",
        "impl const fn rank(lhs: f64, rhs: f64) -> i64 => 1\n",
        "const fn by_read<S>(lhs: S, rhs: S) -> i64\n",
        "    requires S in struct && each T in field_types(S) { rank(T, T) -> i64 }\n",
        "{\n",
        "    var total = 0\n",
        "    for name, left in lhs { total += rank(left, getattr_(rhs, name)) }\n",
        "    return total\n",
        "}\n",
        "const fn plain(lhs: Point, rhs: Point) -> i64 {\n",
        "    var total = 0\n",
        "    for name, left in lhs { total += rank(left, getattr_(rhs, name)) }\n",
        "    return total\n",
        "}\n",
        "const fn written(p: Point) -> f64 => getattr_(p, \"x\") + getattr_(name: \"y\", value: p)\n",
        "const fn across<S, R>(lhs: S, rhs: R) -> i64 requires S in struct && R in struct {\n",
        "    var total = 0\n",
        "    for name, left in lhs { total += rank(left, getattr_(rhs, name)) }\n",
        "    return total\n",
        "}\n",
        "const fn uses(p: Point) -> i64 => by_read(p, p) + plain(p, p) + across(p, p)\n",
        "const fn runtime(p: Point, name: str) -> f64 => getattr_(p, name)\n",
        "const fn unknown(p: Point) -> f64 => getattr_(p, \"z\")\n",
        "const fn typed(p: Point) -> str => getattr_(p, \"x\")\n",
        "const fn missing(p: Point) -> i64 => across(p, Flat(x: 1.0))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:28:49 operator/operator.no_candidate GEN-5",
            "m.hgl:29:50 name/member.unknown EXPR-7",
            "m.hgl:30:36 type/type.mismatch EXPR-5",
            "m.hgl:31:38 name/member.unknown EXPR-7",
        ],
        "{}",
        checked.report
    );
    // The ordinary body reads the field: no operator call is left.
    let mut calls = 0;
    let mut fields = 0;
    walk_statement_nodes(&body(&checked, "written").statements, &mut |node| {
        if let Node::Expression(expr) = node {
            match expr.kind {
                ExprKind::Call { .. } => calls += 1,
                ExprKind::Field { .. } => fields += 1,
                _ => {}
            }
        }
    });
    assert_eq!((calls, fields), (1, 2), "the `+` and two field reads");
}

/// GEN-19, GEN-7: outside a field loop, a constant name reads a member of
/// a generic parameter its requirement states is a struct, in each
/// instance, where a missing field rejects. With no such requirement the
/// call keeps the operator's candidates: one the requirement states, or
/// none.
#[test]
fn a_constant_getattr_name_reads_a_generic_struct_parameter() {
    let checked = module(concat!(
        "struct Point { x: f64 }\n",
        "const FIELD: str = \"x\"\n",
        "const fn literal<S>(p: S) -> f64 requires S in struct => getattr_(p, \"x\")\n",
        "const fn named<S>(p: S) -> f64 requires S in struct => getattr_(p, FIELD)\n",
        "const fn stated<S>(p: S) -> f64 requires getattr_(S, str) -> f64 => getattr_(p, \"x\")\n",
        "const fn open<S>(p: S) -> f64 => getattr_(p, \"x\")\n",
        "const fn uses(p: Point) -> f64 => literal(p) + named(p)\n",
        "struct Flat { z: f64 }\n",
        "const fn missing(f: Flat) -> f64 => literal(f)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:34 operator/operator.no_candidate GEN-5",
            "m.hgl:10:37 name/member.unknown EXPR-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-19: a program's own candidate still serves a value whose type
/// the language reads no member of.
#[test]
fn a_constant_getattr_name_keeps_a_program_candidate() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "impl const fn getattr_(value: Side, const name: str) -> bool => value == Side.buy\n",
        "const fn bought(side: Side) -> bool => getattr_(side, \"buy\")\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-19b, GEN-8c: a generic value parameter is a constant of the callee,
/// so `getattr_(p, f)` is the member read each instance names.
#[test]
fn a_generic_value_parameter_names_a_member() {
    let checked = module(concat!(
        "struct P {\n    x: i64\n    s: str\n}\n",
        "const fn ge<const f: str>(p: P) -> i64 => getattr_(p, f)\n",
        "const fn gn<const f: str>(p: P) -> i64 => getattr_(name: f, value: p)\n",
        "const fn gt<T, const f: str>(p: T) -> i64 requires T in struct => getattr_(p, f)\n",
        "fn node<const f: str>(p: P) -> i64 => getattr_(p, f)\n",
        "const fn uses(p: P) -> i64 => ge<\"x\">(p) + gn<\"x\">(p) + gt<P, \"x\">(p)\n",
        "fn wired(p: P) -> i64 => node<\"x\">(p)\n",
        "const fn runtime(p: P, name: str) -> i64 => getattr_(p, name)\n",
        "const fn missing(p: P) -> i64 => ge<\"z\">(p)\n",
        "const fn typed(p: P) -> i64 => ge<\"s\">(p)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:45 operator/operator.no_candidate GEN-5",
            "m.hgl:13:34 name/member.unknown EXPR-7",
            "m.hgl:14:32 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-19b, GEN-19 condition 6, GEN-8: the call that writes its generic
/// arguments is the same member read, and no candidate a program declares
/// takes it. The arguments written are held to the value and the field.
#[test]
fn a_member_read_can_write_its_generic_arguments() {
    let declared = "impl const fn getattr_<C>(value: C, const name: str) -> f64 => 100.0\n";
    for candidate in ["\n", declared] {
        let checked = module(&format!(
            "{candidate}{}",
            concat!(
                "struct Quote {\n    bid: f64\n    ask: f64\n}\n",
                "const fn both(q: Quote) -> f64 => getattr_<Quote, f64>(q, \"bid\")\n",
                "const fn first(q: Quote) -> f64 => getattr_<Quote>(q, \"bid\")\n",
                "const fn maybe(q: Quote?) -> f64 => getattr_<Quote, f64>(q, \"bid\")\n",
                "fn wired(q: Quote) -> f64 => getattr_<Quote, f64>(q, \"bid\")\n",
                "const fn of<S>(v: S) -> f64 requires S in struct => getattr_<S, f64>(v, \"bid\")\n",
                "const fn uses(q: Quote) -> f64 => of(q)\n",
                "const fn missing(q: Quote) -> f64 => getattr_<Quote, f64>(q, \"mid\")\n",
                "const fn texts(q: Quote) -> str => getattr_<Quote, str>(q, \"bid\")\n",
                "const fn value(q: Quote) -> f64 => getattr_<str, f64>(q, \"bid\")\n",
                "const fn count(q: Quote) -> f64 => getattr_<Quote, f64, f64>(q, \"bid\")\n",
            )
        ));
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:13:62 name/member.unknown EXPR-7",
                "m.hgl:14:36 type/type.mismatch EXPR-5",
                "m.hgl:15:55 type/type.mismatch EXPR-5",
                "m.hgl:16:36 type/generic.argument_count GEN-8",
            ],
            "{}",
            checked.report
        );
        let mut calls = 0;
        walk_statement_nodes(&body(&checked, "both").statements, &mut |node| {
            calls += usize::from(matches!(
                node,
                Node::Expression(expr) if matches!(expr.kind, ExprKind::Call { .. })
            ));
        });
        assert_eq!(calls, 0, "the field is read, and no candidate called");
    }
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "impl const fn getattr_(value: Side, const name: str) -> bool => value == Side.buy\n",
        "const fn bought(side: Side) -> bool => getattr_<Side, bool>(side, \"buy\")\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-8, GEN-19b: the generic arguments of a field loop's read are judged
/// where the generic function is declared, and its field in each instance.
/// A result is of the field's own type, and a struct given as its parent
/// has the parent's fields.
#[test]
fn a_member_reads_written_generic_arguments_are_judged_in_every_form() {
    let looped = |call: &str| {
        module(&format!(
            "struct Quote {{ bid: i64 }}\nconst fn f<S>(v: S) -> i64 requires S in struct {{\n    \
             for name in v {{ let x = {call} }}\n    return 0\n}}\n\
             const fn uses(q: Quote) -> i64 => f(q)\n"
        ))
        .summary()
    };
    assert_eq!(
        looped("getattr_<S, i64, i64>(v, name)"),
        ["m.hgl:4:29 type/generic.argument_count GEN-8"]
    );
    assert_eq!(
        looped("getattr_<1, 2>(v, name)"),
        [
            "m.hgl:4:38 type/generic.argument_kind GEN-14",
            "m.hgl:4:41 type/generic.argument_kind GEN-14",
        ]
    );
    assert_eq!(
        looped("getattr_<str, i64>(v, name)"),
        [
            "m.hgl:4:48 type/type.mismatch EXPR-5",
            "m.hgl:7:35 type/type.mismatch EXPR-5",
        ]
    );
    assert!(looped("getattr_<S, i64>(v, name)").is_empty());
    assert_eq!(
        looped("getattr_<S, str>(v, name)"),
        ["m.hgl:7:35 type/type.mismatch EXPR-5"]
    );
    let checked = module(concat!(
        "abstract struct Base { id: i64 }\n",
        "struct Quote: Base { bid: i64 }\n",
        "const fn parent(q: Quote) -> i64 => getattr_<Base, i64>(q, \"id\")\n",
        "const fn own(q: Quote) -> i64 => getattr_<Base, i64>(q, \"bid\")\n",
        "const fn wider(q: Quote) -> i64? => getattr_<Quote, i64?>(q, \"bid\")\n",
        "const fn float(q: Quote) -> f64 => getattr_<Quote, f64>(q, \"bid\")\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:57 name/member.unknown EXPR-7",
            "m.hgl:6:37 type/type.mismatch EXPR-5",
            "m.hgl:7:36 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7e, GEN-19 condition 6: an instance whose type is a struct reads the
/// field, whatever generic candidate the declaration could select. One
/// whose type has no members keeps the candidate.
#[test]
fn an_instance_reads_the_member_of_its_struct() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "enum Side { buy, sell }\n",
        "impl const fn getattr_<C>(value: C, const name: str) -> f64 => 100.0\n",
        "const fn open<S>(v: S) -> f64 => getattr_(v, \"bid\")\n",
        "const fn listed<S>(v: S) -> f64 requires S in {Quote} => getattr_(v, \"bid\")\n",
        "const fn stated<S>(v: S) -> f64 requires getattr_(S, str) -> f64 => getattr_(v, \"bid\")\n",
        "fn graph<S>(v: S) -> f64 => getattr_(v, \"bid\")\n",
        "const fn mid<S>(v: S) -> f64 => getattr_(v, \"mid\")\n",
        "const fn uses(q: Quote) -> f64 => open(q) + listed(q) + stated(q)\n",
        "fn wired(q: Quote) -> f64 => graph(q)\n",
        "const fn side(s: Side) -> f64 => open(s) + mid(s)\n",
        "const fn missing(q: Quote) -> f64 => mid(q)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:13:38 name/member.unknown EXPR-7"],
        "{}",
        checked.report
    );
    // GEN-3: with no candidate declared, listed structs that each have the
    // member admit the read; one that lacks it rejects where it is declared.
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "struct Flat { z: f64 }\n",
        "const fn listed<S>(v: S) -> f64 requires S in {Quote} => getattr_(v, \"bid\")\n",
        "const fn lacks<S>(v: S) -> f64 requires S in {Quote, Flat} => getattr_(v, \"bid\")\n",
        "const fn uses(q: Quote) -> f64 => listed(q)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:63 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// CTRL-16: in a generic body, an `if` on the names of field loops has
/// its branch selected and checked in each instance; here only the
/// matching pass of the inner loop reads both fields.
#[test]
fn a_field_name_condition_is_checked_in_each_instance() {
    let checked = module(concat!(
        "struct Point {\n",
        "    x: f64\n",
        "    y: f64\n",
        "}\n",
        "struct Mixed {\n",
        "    x: f64\n",
        "    on: bool\n",
        "}\n",
        "operator rank<L, R>(lhs: L, rhs: R) -> i64\n",
        "impl const fn rank(lhs: f64, rhs: f64) -> i64 => 1\n",
        "const fn by_pass<S>(lhs: S, rhs: S) -> i64 requires S in struct {\n",
        "    var total = 0\n",
        "    for name, left in lhs {\n",
        "        for other, right in rhs {\n",
        "            if name == other { total += rank(left, right) }\n",
        "        }\n",
        "    }\n",
        "    return total\n",
        "}\n",
        "const fn keyed<S>(lhs: S, key: str) -> i64 requires S in struct {\n",
        "    var total = 0\n",
        "    for name, left in lhs {\n",
        "        if name == key { total += rank(left, left) }\n",
        "    }\n",
        "    return total\n",
        "}\n",
        "const fn points(p: Point) -> i64 => by_pass(p, p)\n",
        "const fn mixed(m: Mixed) -> i64 => by_pass(m, m)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:24:35 operator/operator.no_candidate GEN-5",
            "m.hgl:29:36 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-12, GEN-7 and FMT-5: a concrete field with only a fallible
/// conversion rejects where the outer caller makes the instance.
#[test]
fn generic_field_text_checks_the_field_at_the_outside_call() {
    let checked = module(concat!(
        "struct Raw { data: bytes }\n",
        "const fn fields<S>(row: S) -> str requires S in struct {\n",
        "    var text = \"\"\n",
        "    for name, value in row { text += format(\"{}\", value) }\n",
        "    return text\n",
        "}\n",
        "const fn through<T>(row: T) -> str requires T in struct => fields(row)\n",
        "const fn direct(value: Raw) -> str => through(value)\n",
    ));
    // The conversion's test meets the nullable converter's requirement of
    // the payload, back to itself: the candidate is left out, and the
    // report names the cycle (GEN-16).
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:39 operator/operator.no_candidate FMT-5, GEN-16"]
    );
}

/// CTRL-12/16 and GEN-8: only the name of a known struct field is a
/// compile-time string. A runtime iteration or field value stays dynamic,
/// including inside a struct pass. Each error points to its written argument.
#[test]
fn written_field_arguments_check_type_and_constancy() {
    let checked = module(concat!(
        "struct Quote {\n",
        "    bid: str\n",
        "    ask: str\n",
        "}\n",
        "const fn text<const K: str>() -> str => K\n",
        "const fn count<const N: i64>() -> i64 => N\n",
        "const fn scan(row: Quote, names: list<str>, entries: dict<str, i64>, suffix: str) {\n",
        "    for field, value in row {\n",
        "        let wrong_type = count<field>()\n",
        "        let runtime_field = text<value>()\n",
        "        let runtime_suffix = text<(field + suffix)>()\n",
        "        for name in names { let runtime_name = text<name>() }\n",
        "    }\n",
        "    for key, value in entries { let runtime_key = text<key>() }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:32 type/type.mismatch EXPR-5",
            "m.hgl:11:34 type/generic.argument_constant GEN-8",
            "m.hgl:12:35 type/generic.argument_constant GEN-8",
            "m.hgl:13:53 type/generic.argument_constant GEN-8",
            "m.hgl:15:56 type/generic.argument_constant GEN-8",
        ]
    );
}

/// GEN-7/8/13: the type of a written field name is checked after the
/// call supplies all its generics, including later and inferred types.
#[test]
fn written_field_arguments_fit_the_final_declared_type() {
    let checked = module(concat!(
        "struct Quote {\n",
        "    bid: str\n",
        "    ask: str\n",
        "}\n",
        "const fn later<const Key: T, T>(witness: T) -> T => witness\n",
        "const fn earlier<T, const Key: T>(witness: T) -> T => witness\n",
        "const fn check_names(quote: Quote, runtime: list<str>) {\n",
        "    for field in quote {\n",
        "        let explicit = later<field, i64>(2)\n",
        "        let inferred = later<field>(2)\n",
        "        let reordered = earlier<i64, field>(2)\n",
        "    }\n",
        "    for name in runtime {\n",
        "        let invalid = later<name, str>(\"bid\")\n",
        "    }\n",
        "}\n",
        "const fn unconstrained<T>(row: Quote, w: T) {\n",
        "    for field in row { let invalid = later<field, T>(w) }\n",
        "}\n",
        "const fn permitted<T>(row: Quote, w: T) requires T == str {\n",
        "    for field in row { let accepted = later<field, T>(w) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:30 type/type.mismatch EXPR-5",
            "m.hgl:11:30 type/type.mismatch EXPR-5",
            "m.hgl:12:38 type/type.mismatch EXPR-5",
            "m.hgl:15:29 type/generic.argument_constant GEN-8",
            "m.hgl:19:44 type/type.mismatch EXPR-5",
        ]
    );
}

/// GEN-1/8 and EXPR-5: the type of a written literal argument is checked
/// against its parameter's type once the call supplies all its generics,
/// whatever order they are written in. A `str` literal is no `i64`, and a
/// matching `str` stays valid in both orders.
#[test]
fn written_literal_arguments_fit_the_final_declared_type() {
    let checked = module(concat!(
        "const fn later<const Key: T, T>(witness: T) -> T => witness\n",
        "const fn earlier<T, const Key: T>(witness: T) -> T => witness\n",
        "test wrong_later { assert later<\"bid\", i64>(4) == 4 }\n",
        "test wrong_earlier { assert earlier<i64, \"bid\">(4) == 4 }\n",
        "test right_later { assert later<\"bid\", str>(\"bid\") == \"bid\" }\n",
        "test right_earlier { assert earlier<str, \"bid\">(\"bid\") == \"bid\" }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:33 type/type.mismatch EXPR-5",
            "m.hgl:5:42 type/type.mismatch EXPR-5",
        ]
    );
}

/// TST-3: "Outside the argument of an `eval` or a `run`, which is
/// composition (TST-5, TST-8), its statements are value code, as an
/// application's are (UNIT-14) ... They call `const fn`s only: a call of
/// any other function there, a node, a graph or a source, rejects, so no
/// connection is bound in a test ... Nothing there is lifted (FN-6).
/// Proposed: those rejections have the code `call.role`." The call an
/// eval takes is composition's, and selects the graph (FN-4).
#[test]
fn a_test_outside_an_eval_calls_const_fns_only() {
    let checked = module(&format!(
        "{DECLARED}{}",
        concat!(
            "test t {\n",
            "    let a = pass(1)\n",
            "    let b = twice(2)\n",
            "    let c = node_of(2)\n",
            "    let d = twice(b)\n",
            "    assert twice(2) == 4\n",
            "    assert eval pass(value: [1]) == [1]\n",
            "    assert eval node_of(value: [twice(1)]) == [2]\n",
            "}\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:19:13 function-kind/call.role TST-3",
            "m.hgl:21:13 function-kind/call.role TST-3",
        ]
    );
    // `twice(b)` is an ordinary call, and is not lifted.
    let module = checked.program.module("m").expect("module m exists");
    let index = module
        .tests
        .iter()
        .position(|test| test.name == "t")
        .expect("the test exists");
    let statements = &module.test_bodies[index]
        .as_ref()
        .expect("it has a block")
        .statements;
    let mut lifted = Vec::new();
    let mut calls = 0;
    walk_statement_nodes(statements, &mut |node| {
        if let Node::Expression(Expr {
            kind:
                ExprKind::Call {
                    callee: Callee::Function { .. },
                    ..
                },
            ..
        }) = node
        {
            calls += 1;
        }
        if let Node::Expression(value) = node
            && let ExprKind::Call {
                callee: Callee::Function { .. },
                lifted: true,
                ..
            } = &value.kind
        {
            lifted.push(value.at);
        }
    });
    assert!(calls > 0);
    assert!(lifted.is_empty(), "{lifted:?}");
}

/// GEN-5: "A call in a test's or an application's value code (TST-3,
/// UNIT-14) selects among all of them, a value candidate outranking a
/// temporal one of the same parameter types, and a temporal candidate it
/// selects rejects." TST-3's example: "`1 +{invalid: .identity} 2`, whose
/// one candidate that takes the option is temporal (core's OPS-9),
/// rejects the same way", and `1 + 2` is admitted.
#[test]
fn an_operator_in_value_code_selects_a_value_candidate() {
    let checked = module(&format!(
        "{DECLARED}{}",
        concat!(
            "test t {\n",
            "    let a = scaled(1)\n",
            "    let b = halved(1)\n",
            "    let c = paired(1)\n",
            "    assert 1 + 2 == 3\n",
            "    assert 1 +{invalid: .identity} 2 == 3\n",
            "}\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:19:13 function-kind/call.role GEN-5",
            "m.hgl:23:14 function-kind/call.role GEN-5",
        ]
    );
}

/// GEN-5: the phase decides between a value and a temporal candidate
/// "of the same parameter types" where each declares its own generic
/// pack: in value code the value candidate, in composition the temporal
/// one for a temporal argument and the value one for scalars (FN-6).
#[test]
fn candidates_with_their_own_packs_are_ranked_by_phase() {
    let checked = module(concat!(
        "export operator joined<...As>(args: ...As) -> i64\n",
        "impl const fn joined<...As>(args: ...As) -> i64 => 0\n",
        "impl fn joined<...As>(args: ...As) -> i64 {\n",
        "    when valid([]) { return 1 }\n",
        "}\n",
        "fn wired(a: i64, b: i64) -> i64 => joined(a, b)\n",
        "fn constant() -> i64 => joined(1, 2)\n",
        "test t {\n",
        "    let v = joined(1, 2)\n",
        "}\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-5: a homogeneous pack and a heterogeneous one are of the same
/// parameter types where the call binds them to the same types, one
/// entry or two, so the phase decides between them in value code and in
/// composition. A pack the call leaves empty keeps its element type
/// (hgl_spec#301).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn mixed_packs_bound_alike_are_ranked_by_phase() {
    let body = "{\n    when valid([]) { return 1 }\n}\n";
    // The heterogeneous pack is the value candidate's, then the temporal's.
    let declarations = [
        format!(
            "impl const fn gather<...As>(items: ...As) -> i64 => 0\nimpl fn gather<T>(items: ...T) -> i64 {body}"
        ),
        format!(
            "impl const fn gather<T>(items: ...T) -> i64 => 0\nimpl fn gather<...As>(items: ...As) -> i64 {body}"
        ),
    ];
    for declared in declarations {
        for call in [
            // One entry, then two, in value code and in composition.
            "test t {\n    let v = gather(1)\n}\n",
            "test t {\n    let v = gather(1, 2)\n}\n",
            "fn constant() -> i64 => gather(1, 2)\n",
            "fn wired(a: i64, b: i64) -> i64 => gather(a, b)\n",
            "fn wired_one(a: i64) -> i64 => gather(a)\n",
        ] {
            let source =
                format!("export operator gather<...Bs>(items: ...Bs) -> i64\n{declared}{call}");
            let checked = module(&source);
            assert!(
                checked
                    .findings
                    .iter()
                    .all(|finding| finding.code != "operator/operator.ambiguous"),
                "{source}\n{}",
                checked.report
            );
        }
    }
}

/// GEN-5: the phase decides only between candidates of the same
/// parameter types of the operator's own parameters, those the call
/// omits and an empty pack's element type included. Candidates unlike in
/// either stay ambiguous, in value code and in composition, whichever
/// phase the call's arguments have (the pick and gather examples of
/// hgl_spec#301), and each pair warns `operator.candidates_tie` (GEN-6).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn unlike_omitted_parameters_and_empty_packs_are_not_ranked_by_phase() {
    let value = "impl const fn";
    let node = "impl fn";
    let block = "{\n    when valid([]) { return 1 }\n}\n";
    // Operator, value candidate, temporal candidate, call written.
    let cases = [
        // Unlike omitted defaults.
        (
            "export operator pick<T>(value: i64, extra: T) -> i64\n".to_owned(),
            format!("{value} pick(value: i64, extra: i64 = 0) -> i64 => 0\n"),
            format!("{node} pick(value: i64, extra: str = \"\") -> i64 {block}"),
            "pick",
            true,
        ),
        // Unlike omitted defaults, then independent packs.
        (
            "export operator pick<T, ...Bs>(value: i64, extra: T, rest: ...Bs) -> i64\n".to_owned(),
            format!("{value} pick<...As>(value: i64, extra: i64 = 0, rest: ...As) -> i64 => 0\n"),
            format!(
                "{node} pick<...As>(value: i64, extra: str = \"\", rest: ...As) -> i64 {block}"
            ),
            "pick",
            false,
        ),
        // Empty packs of unlike element types.
        (
            "export operator gather<T>(items: ...T) -> i64\n".to_owned(),
            format!("{value} gather(items: ...i64) -> i64 => 0\n"),
            format!("{node} gather(items: ...str) -> i64 {block}"),
            "gather",
            true,
        ),
    ];
    for (operator, const_candidate, node_candidate, name, warns) in cases {
        let arguments = if name == "pick" { "1" } else { "" };
        let wired = if name == "pick" { "a" } else { "" };
        for call in [
            format!("test t {{\n    let v = {name}({arguments})\n}}\n"),
            format!("fn constant() -> i64 => {name}({arguments})\n"),
            // A temporal first argument.
            format!("fn wired(a: i64) -> i64 => {name}({wired})\n"),
        ] {
            let source = format!("{operator}{const_candidate}{node_candidate}{call}");
            let checked = module(&source);
            assert!(
                checked
                    .findings
                    .iter()
                    .any(|finding| finding.code == "operator/operator.ambiguous"),
                "{source}\n{}",
                checked.report
            );
            if warns {
                let ties = checked
                    .findings
                    .iter()
                    .filter(|finding| finding.code == "warning/operator.candidates_tie")
                    .count();
                assert_eq!(ties, 2, "{source}\n{}", checked.report);
            }
        }
    }
}

/// GEN-5: an option only the candidates declare is no parameter of the
/// operator, so two candidates sharing its name with unlike types are
/// still of the same parameter types, omitted or given, and the phase
/// decides (GEN-6, hgl_spec#300).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_shared_candidate_only_option_does_not_stop_the_phase_deciding() {
    let declared = concat!(
        "export operator pick(value: i64) -> i64\n",
        "impl const fn pick{style: i64 = 0}(value: i64) -> i64 => 0\n",
        "impl fn pick{style: str = \"x\"}(value: i64) -> i64 {\n",
        "    when valid([]) { return 1 }\n",
        "}\n",
    );
    for call in [
        // Omitted, in value code and in composition.
        "test t {\n    let v = pick(1)\n}\n",
        "fn constant() -> i64 => pick(1)\n",
        "fn wired(a: i64) -> i64 => pick(a)\n",
        // Given as each candidate takes it.
        "test t {\n    let v = pick{style: 2}(1)\n}\n",
        "fn wired(a: i64) -> i64 => pick{style: \"y\"}(a)\n",
    ] {
        let source = format!("{declared}{call}");
        let checked = module(&source);
        assert!(checked.findings.is_empty(), "{source}\n{}", checked.report);
    }
}

/// UNIT-14: "Those statements, and the arguments of the run statement's
/// call and its configuration, are value code; the call itself, of the
/// entry, is composition (RUN-1). Value code calls `const fn`s only ...
/// An operator applied there is resolved by GEN-5, and the candidate it
/// selects must be a value candidate ... Proposed: those rejections have
/// the code `call.role`." So a test and an application are one.
#[test]
fn an_applications_statements_are_value_code() {
    let checked = check(&[
        (
            "m.hgl",
            &format!(
                "module m\n{}{}",
                DECLARED
                    .replace("fn pass", "export fn pass")
                    .replace("const fn twice", "export const fn twice")
                    .replace("export const export fn", "export const fn"),
                concat!(
                    "export fn limited(const limit: i64) -> i64 {\n",
                    "    inject scheduler\n",
                    "    start { schedule(scheduler, 0s) }\n",
                    "    when scheduled() { return limit }\n",
                    "}\n",
                )
            ),
        ),
        (
            "app.hgl",
            concat!(
                "application app.one\n",
                "\n",
                "use m::{pass, twice, limited, scaled, halved}\n",
                "\n",
                "inject global_state\n",
                "put(global_state, \"a\", pass(1))\n",
                "put(global_state, \"b\", scaled(3))\n",
                "put(global_state, \"c\", halved(4))\n",
                "put(global_state, \"d\", twice(2))\n",
                "run limited(limit: pass(2))\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "app.hgl:6:24 function-kind/call.role UNIT-14",
            "app.hgl:7:24 function-kind/call.role GEN-5",
            "app.hgl:10:20 function-kind/call.role UNIT-14",
        ]
    );
}

/// TYPE-16d: "A delta that is another type the language has (a scalar's
/// ... a window's of a non-nullable V ...) has no constructor:
/// `delta<T>(...)` for such a T rejects (`delta.argument_name`), where it
/// names a property and in the empty form alike". A tuple's has one, which
/// takes no position by a name. Each property named is reported; the empty
/// form at the constructor. A delta that is a type of its own is constructed
/// as before.
#[test]
fn a_delta_that_is_another_type_has_no_constructor() {
    let checked = module(concat!(
        "const fn a() -> i64 => delta<i64>(added: 3)\n",
        "const fn b() -> i64 => delta<rolling_window<i64, 2>>(gone: 3)\n",
        "const fn c() -> i64 => delta<rolling_window<i64, 2>>()\n",
        "const fn d() -> delta<tuple<i64, i64>> => delta<tuple<i64, i64>>(first: 1, second: 2)\n",
        "const fn e() -> delta<set<i64>> => delta<set<i64>>(added: {1,})\n",
        "const fn f() -> delta<f64?> => delta<rolling_window<f64?, 3>>(value: 3.0)\n",
        "const fn g() -> delta<f64?> => delta<f64?>(value: 3.0)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:35 name/delta.argument_name TYPE-16",
            "m.hgl:3:54 name/delta.argument_name TYPE-16",
            "m.hgl:4:24 name/delta.argument_name TYPE-16",
            "m.hgl:5:66 name/delta.argument_name TYPE-16",
            "m.hgl:5:76 name/delta.argument_name TYPE-16",
        ]
    );
    // The constructor of one that is a type of its own is read.
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = body(&checked, "e").statements.first()
    else {
        panic!("an arrow body is one return");
    };
    assert!(
        matches!(value.kind, ExprKind::Delta { .. }),
        "{:?}",
        value.kind
    );
}

/// GEN-10: a schema view cannot be stored, returned, or supplied to an
/// ordinary value parameter.
#[test]
fn a_schema_view_is_rejected_in_an_ordinary_value_context() {
    let checked = check(&[(
        "schemas.hgl",
        r#"module probes.schemas_return
const fn schema_result<...Ts>(args: ...{Ts}) -> i64 => schemas(args)
const fn caller() -> i64 => schema_result(probe: 1)

const fn schema_binding<...Ts>(args: ...{Ts}) -> i64 {
    let view = {
        (schemas)(args)
    }
    return 0
}

const fn schema_explicit_return<...Ts>(args: ...{Ts}) -> i64 {
    return schemas(args)
}

const fn takes_value(value: i64) -> i64 => value
const fn schema_argument<...Ts>(args: ...{Ts}) -> i64 => takes_value(schemas(args))
"#,
    )]);
    assert_eq!(
        checked.summary(),
        [
            "schemas.hgl:2:56 type/type.mismatch GEN-10",
            "schemas.hgl:7:9 type/type.mismatch GEN-10",
            "schemas.hgl:13:12 type/type.mismatch GEN-10",
            "schemas.hgl:17:70 type/type.mismatch GEN-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-10: A discarded schema view still takes exactly one pack operand.
#[test]
fn a_discarded_schema_view_requires_one_pack_operand() {
    let checked = module(concat!(
        "const fn borrow<...Ts>(args: ...{Ts}) {\n",
        "    schemas()\n",
        "    ((schemas))(1, 2)\n",
        "    schemas(1)\n",
        "    schemas(args, ...args)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:5 local:type/schemas.form GEN-10",
            "m.hgl:4:7 local:type/schemas.form GEN-10",
            "m.hgl:5:5 local:type/schemas.form GEN-10",
            "m.hgl:6:5 local:type/schemas.form GEN-10",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-10 and EXPR-2: a declaration or parameter named schemas keeps its signature.
#[test]
fn a_callable_named_schemas_keeps_ordinary_binding() {
    let checked = check(&[
        (
            "declared.hgl",
            r#"module probes.declared
const fn schemas(left: i64, right: i64) -> i64 => left + right
const fn named() -> i64 => schemas(1, 2)
const fn missing() -> i64 => schemas(1)
"#,
        ),
        (
            "parameter.hgl",
            r#"module probes.parameter
const fn through_parameter(schemas: const fn(i64) -> i64) -> i64 => schemas(2)
"#,
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["declared.hgl:4:30 type/argument.missing EXPR-2"],
        "{}",
        checked.report
    );
}

/// GEN-19, GEN-19b, GEN-20, EXPR-7: memberless values reject invalid
/// reads and writes. A program candidate gives the dot its result type.
#[test]
fn memberless_values_use_member_candidates() {
    common::marked(&[(
        "m.hgl",
        r#"module m
enum Side { buy, sell }
const fn number(n: i64) -> i64 => n.foo #! name/member.unknown EXPR-7
const fn text(s: str) -> i64 => s.foo #! name/member.unknown EXPR-7
const fn anything(a: any) -> i64 => a.foo #! name/member.unknown EXPR-7
const fn pair(t: tuple<i64, str>) -> i64 => t.foo #! name/member.unknown EXPR-7
const fn list_read(xs: list<i64>) -> i64 => xs.length #! name/member.unknown EXPR-7
const fn set_read(xs: set<i64>) -> i64 => xs.foo #! name/member.unknown EXPR-7
const fn dict_read(xs: dict<str, i64>) -> i64 => xs.foo #! name/member.unknown EXPR-7
const fn named(xs: list<i64>) -> i64 => getattr_(name: "length", value: xs) #! name/member.unknown EXPR-7
const fn runtime(xs: list<i64>, name: str) -> i64 => getattr_(xs, name) #! operator/operator.no_candidate GEN-5
const fn enum_read(side: Side) -> bool => side.buy #! operator/operator.no_candidate GEN-19
fn atomic_read(xs: atomic<list<i64>>) -> i64 => xs.foo #! name/member.unknown EXPR-7
const fn bump(var v: i64) { v += 1 }
const fn writes(input: i64) -> i64 {
    var n = input
    n.foo = 1 #! name/member.unknown EXPR-7
    n.foo += 1 #! name/member.unknown EXPR-7
    n.foo.bar = 1 #! name/member.unknown EXPR-7
    bump(n.foo) #! name/member.unknown EXPR-7
    return n
}
"#,
    )]);
    common::marked(&[(
        "m.hgl",
        r#"module m
enum Side { buy, sell }
impl const fn getattr_(value: Side, const name: str) -> bool => value == Side.buy
impl const fn getattr_(value: i64, const name: str) -> str => name
const fn bought(side: Side) -> bool => side.buy
const fn typed(n: i64) -> str => n.foo + getattr_(n, "bar")
const fn writes(input: i64) -> i64 {
    var n = input
    n.foo = "x" #! name/member.unknown EXPR-7
    return n
}
"#,
    )]);
}

/// GEN-19 condition 6, TYPE-2: these names belong to date and clock
/// types and must not receive the memberless-type diagnostic.
#[test]
fn date_and_clock_properties_are_not_memberless() {
    common::marked(&[(
        "m.hgl",
        r#"module m
const fn date_year(d: date) -> i64 => d.year
const fn time_hour(t: time) -> i64 => t.hour
const fn zoned_minute(t: zoned_time) -> i64 => t.minute
const fn civil_month(d: civil_datetime) -> i64 => d.month
const fn utc_second(d: datetime) -> i64 => d.second
const fn zoned_day(d: zoned_datetime) -> i64 => d.day
"#,
    )]);
}

/// GEN-19, GEN-7: reject a member after its base settles in the graph.
#[test]
fn memberless_base_settles_in_a_graph_instance() {
    common::marked(&[(
        "m.hgl",
        r#"module m
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
fn read<T>(const input: T) -> i64 {
    let held = if predicate(input) { 5 }
    let selected = held.foo
    return 1
}
fn instance() -> i64 => read(1) #! name/member.unknown EXPR-7
"#,
    )]);
}

/// GEN-20e, GEN-7: a deferred getter needs a setter even when the
/// assignment reaches through a read-only string position.
#[test]
fn deferred_member_assignment_checks_for_a_setter_through_a_string_index() {
    common::marked(&[(
        "m.hgl",
        r#"module m
impl const fn getattr_(value: i64, const name: str) -> str => name
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
fn assign_inside<T>(const input: T) -> i64 {
    var held = if predicate(input) { 5 }
    held.foo[0] = "x"
    return 1
}
fn instance() -> i64 => assign_inside(1) #! name/member.unknown EXPR-7
"#,
    )]);
}

/// GEN-5, GEN-7, GEN-20e: a deferred read keeps its output request,
/// while a plain assignment asks for a setter without selecting a getter.
#[test]
fn member_overloads_respect_the_read_or_write_place() {
    common::marked(&[(
        "m.hgl",
        r#"module m
impl const fn getattr_(value: i64, const name: str) -> i64 => value
impl const fn getattr_(value: i64, const name: str) -> str => name
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
fn read<T>(const input: T) -> str {
    let held = if predicate(input) { 5 }
    return held.foo
}
fn read_call<T>(const input: T) -> str {
    let held = if predicate(input) { 5 }
    return getattr_(held, "foo")
}
fn instance() -> str => read(1)
fn call_instance() -> str => read_call(1)
const fn assign_member(input: i64) -> i64 {
    var n = input
    n.foo = "x" #! name/member.unknown EXPR-7
    return n
}
"#,
    )]);
}

/// GEN-19b/e, GEN-5f: a result owns value and error. Other names follow
/// the success type, including a constrained parameter, or use candidates.
#[test]
fn wrapped_member_owners() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: f64 }
const fn maybe<S>(p: S?) -> f64 requires S in struct => getattr_(p, "bid")
fn whole<S>(p: atomic<S>) -> f64 requires S in struct => getattr_(p, "bid")
const fn listed<S>(p: S?) -> f64 requires S in {Quote} => getattr_(p, "bid")
const fn missing(r: result<i64, error>) -> result<i64, error> => ok(getattr_(r, "foo")) #! name/member.unknown EXPR-7
const fn generic<S>(r: result<S, error>) -> result<i64, error> => ok(getattr_(r, "foo")) #! operator/operator.no_candidate GEN-5
"#,
    )]);
    common::marked(&[(
        "m.hgl",
        r#"module m
enum Side { buy, sell }
impl const fn getattr_<C>(value: C, const name: str) -> i64 => 100
const fn buy(r: result<Side, error>) -> i64 => getattr_(r, "buy")
const fn buy_dot(r: result<Side, error>) -> i64 => r.buy
struct Quote { bid: i64 }
const fn open<S>(r: result<S, error>) -> result<i64, error> => ok(getattr_(r, "mid"))
const fn missing(r: result<Quote, error>) -> result<i64, error> => open(r) #! name/member.unknown EXPR-7
"#,
    )]);
    common::marked(&[(
        "m.hgl",
        r#"module m
enum Side { buy, sell }
impl const fn getattr_(value: Side, const name: str) -> bool => value == Side.buy
const fn buy(r: result<Side, error>) -> result<bool, error> => ok(getattr_(r, "buy"))
const fn wrong(r: result<Side, error>) -> result<i64, error> => ok(getattr_(r, "buy")) #! operator/operator.no_candidate GEN-5
"#,
    )]);
}

/// GEN-14, GEN-19b, TIME-1, TIME-4: the constructor arm and its choice
/// denote one read on the way to the guarded leaf.
#[test]
fn wrapped_member_chain() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote {
    bid: f64
    ask: f64
}
struct Book { quote: Quote }
fn read_bid<...As>(items: ...{As}) -> f64 {
    when valid(items["b"].quote.bid) && valid([]) {
        return getattr_<Book, Quote>(items["b"], "quote").bid
    }
}
fn partial<...As>(items: ...{As}) -> f64 {
    when valid(items["b"].quote.bid) && valid([]) {
        return getattr_<Book>(items["b"], "quote").bid
    }
}
fn grouped<...As>(items: ...{As}) -> f64 {
    when valid(items["b"].quote.bid) && valid([]) {
        return (getattr_<Book>(items["b"], "quote")).bid
    }
}
fn sibling<...As>(items: ...{As}) -> f64 {
    when valid(items["b"].quote.bid) && valid([]) {
        return (getattr_<Book>(items["b"], "quote")).ask #! phase/payload.unguarded TIME-1
    }
}
fn caller(b: Book) -> f64 => read_bid(b: b) + partial(b: b) + grouped(b: b)
"#,
    )]);
}

/// GEN-8, TYPE-9, TYPE-11: V is the temporal field in composition and
/// its held value when a hook reads it.
#[test]
fn wrapped_member_phase() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: f64 }
struct Book {
    last: atomic<Quote>
    win: rolling_window<f64, 5>
}
fn last(b: Book) -> atomic<Quote> => getattr_<Book, atomic<Quote>>(b, "last")
fn window(b: Book) -> rolling_window<f64, 5> => getattr_<Book, rolling_window<f64, 5>>(b, "win")
fn bad_last(b: Book) -> atomic<Quote> => getattr_<Book, Quote>(b, "last") #! type/type.mismatch EXPR-5
fn bad_win(b: Book) -> rolling_window<f64, 5> => getattr_<Book, list<f64>>(b, "win") #! type/type.mismatch EXPR-5
fn hook(b: Book) -> Quote {
    when valid(b.last) { return getattr_<Book, Quote>(b, "last") }
}
fn bad_hook(b: Book) -> Quote {
    when valid(b.last) { return getattr_<Book, atomic<Quote>>(b, "last") } #! type/type.mismatch EXPR-5
}
"#,
    )]);
}

/// TIME-9, GEN-8, TYPE-9/14/16: a named endpoint keeps the published
/// type. Omission applies only to the input or field.
#[test]
fn written_member_endpoints() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64 }
struct Book { last: atomic<Quote> }
struct Maybe { last: atomic<Quote>? }
fn last(b: Maybe) -> atomic<Quote> => getattr_<Maybe, atomic<Quote>>(b, "last")
fn hook(b: Book) -> Quote {
    when valid(getattr_<Book, atomic<Quote>>(b, "last")) { return b.last }
}
fn bound(b: Book) -> bool {
    when {
        let observed = getattr_<Book, atomic<Quote>>(b, "last")
        return valid(observed)
    }
}
fn bad<S>(p: atomic<S>?) -> i64 requires S in struct => getattr_(p, "absent")
fn used(p: atomic<Quote>) -> i64 => bad(p) #! name/member.unknown EXPR-7
"#,
    )]);
}

/// IDX-2, ERR-3, TYPE-14, GEN-8: omission leaves the published
/// atomic intact. A result owns its two payload names.
#[test]
fn written_projection_owners() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64 }
fn bid(q: atomic<Quote>?) -> i64 => getattr_<atomic<Quote>, i64>(q, "bid")
const fn read(r: result<i64, error>) -> i64 {
    if is_ok(r) { return getattr_<result<i64, error>, i64>(r, "value") }
    return 0
}
const fn wrong(r: result<i64, error>) -> i64 {
    if is_ok(r) { return getattr_<i64, i64>(r, "value") } #! type/type.mismatch EXPR-5
    return 0
}
const fn narrowed(r: result<i64, error>?) -> i64 {
    if r != null && is_ok(r) { return getattr_<result<i64, error>, i64>(r, "value") }
    return 0
}
const fn wrapped(r: result<i64, error>?) -> i64 {
    if r != null && is_ok(r) { return getattr_<i64, i64>(r, "value") } #! type/type.mismatch EXPR-5
    return 0
}
const fn failure(r: result<i64, error>) -> error {
    if is_err(r) { return getattr_<i64, error>(r, "error") } #! type/type.mismatch EXPR-5
    return error(message: "absent")
}
"#,
    )]);
}

/// GEN-7d, FN-17: a specialized operator fits every admitted callback type.
#[test]
fn a_specialized_operator_fits_a_pinned_callback() {
    let checked = module(
        "struct Stamp<T> { x: T }\n\
         operator stamp_op<U>(s: Stamp<U>) -> i64\n\
         impl const fn stamp_op<U>(s: Stamp<U>) -> i64 => 1\n\
         const fn apply_stamp<T>(s: Stamp<T>, f: const fn(Stamp<T>) -> i64) -> i64 => f(s)\n\
         const fn via_op<T>(s: Stamp<T>) -> i64 requires T in {i64} => apply_stamp(s, stamp_op<i64>)\n",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// EXPR-7, GEN-19, ERR-15: a missing projection still reads its operand.
#[test]
fn missing_descriptor_and_result_members() {
    for (source, code) in [
        (
            "const fn f(const t: Type) -> i64 => t.foo",
            "name/member.unknown",
        ),
        (
            "const fn f(r: result<i64, str>) -> i64 => r.foo",
            "result/result.propagation_type",
        ),
    ] {
        let checked = module(source);
        assert!(
            checked.findings.iter().any(|f| f.code == code),
            "{}",
            checked.report
        );
    }
}

/// CTRL-16, GEN-7j: constant projections in a field guard select
/// only the branch taken with the instance's arguments.
#[test]
fn projected_field_guards_select_in_the_instance() {
    let source = r#"enum Side { buy, sell }
struct FieldQuote { bid: i64 }
const fn qualified_enum<const Key: str, const Mode: Side>(q: FieldQuote) -> i64 {
    for name in q {
        if name == Key && Mode == Side.buy { return 7 } else { return "wrong" }
    }
    return 0
}
const fn indexed_key<const Keys: list<str, 1>>(q: FieldQuote) -> i64 {
    for name in q {
        if name == Keys[0] { return 7 } else { return "wrong" }
    }
    return 0
}
test projected_guards {
    let q = FieldQuote(bid: 1)
    assert qualified_enum<"bid", Side.buy>(q) == 7
    assert indexed_key<["bid"]>(q) == 7
}
"#;
    let checked = module(source);
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let rejected = module(&source.replace("Side.buy>(q)", "Side.sell>(q)"));
    assert!(rejected.rejected, "{}", rejected.report);
}
