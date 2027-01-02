//! A list's or a window's size that a generic value parameter is given
//! (TYPE-10, TYPE-11): a size written as a constant is held to the rules
//! where it is written, and one that names a generic value parameter
//! where the parameter is given one, by a struct application or a call.
//! Each test cites its rule, and uses the core the compiler is built
//! with.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, module};

/// The message of each finding, in order.
fn messages(checked: &Checked) -> Vec<&str> {
    checked
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect()
}

/// TYPE-10: "fixed sizes are nonnegative integer constants. A generic
/// value parameter declared with a type other than `i64` is no size; one
/// declared with none is a size". TYPE-4: a struct's own field has the
/// type "with the arguments the struct is given", and a field from a
/// parent "the type that parent's arguments give it". So an application
/// that gives a size a negative count, or no count, is `list.size` where
/// it is written: in a parameter's type, in a construction, in a field's
/// type and in a parent; with the argument written, worked out from a
/// size expression, taken from a default, and given through a parent or
/// a field's own application. An application that gives a count is
/// accepted.
#[test]
fn a_struct_application_that_gives_a_list_no_count_is_rejected() {
    let checked = module(concat!(
        "struct Fixed<const N: i64> {\n",
        "    items: list<i64, N>\n",
        "    n: i64 = 0\n",
        "}\n",
        "const fn written(f: Fixed<-1>) -> i64 => f.n\n",
        "const fn built() -> i64 => Fixed<-1>(items: []).n\n",
        "struct Less<const N: i64> { items: list<i64, N - 3> }\n",
        "const fn less(f: Less<1>) -> i64 => 0\n",
        "struct Defaulted<const N: i64 = -2> { items: list<i64, N> }\n",
        "const fn defaulted(f: Defaulted) -> i64 => 0\n",
        "abstract struct Base<const N: i64> { items: list<i64, N> }\n",
        "struct Child<const M: i64> : Base<M - 5> { n: i64 = 0 }\n",
        "const fn child(c: Child<1>) -> i64 => c.n\n",
        "struct Plain : Base<-1> { n: i64 = 0 }\n",
        "struct Outer<const N: i64> { inner: Fixed<N - 3> }\n",
        "const fn outer(o: Outer<1>) -> i64 => 0\n",
        "struct Holder { f: Fixed<-1> }\n",
        "struct Untyped<N> { items: list<i64, N> }\n",
        "const fn untyped(u: Untyped<\"x\">) -> i64 => 0\n",
        "const fn counted(f: Fixed<0>, g: Less<3>, u: Untyped<2>) -> i64 => 0\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:21 type/list.size TYPE-10",
            "m.hgl:7:28 type/list.size TYPE-10",
            "m.hgl:7:45 type/type.mismatch TYPE-10",
            "m.hgl:9:18 type/list.size TYPE-10",
            "m.hgl:11:23 type/list.size TYPE-10",
            "m.hgl:14:19 type/list.size TYPE-10",
            "m.hgl:15:16 type/list.size TYPE-10",
            "m.hgl:17:19 type/list.size TYPE-10",
            "m.hgl:18:20 type/list.size TYPE-10",
            "m.hgl:20:21 type/list.size TYPE-10",
        ]
    );
    let messages = messages(&checked);
    assert_eq!(
        messages[0],
        "`Fixed<-1>` makes `items` a `list<i64, -1>`: a list's size is not negative"
    );
    assert_eq!(
        messages[7],
        "`Outer<1>` makes `inner.items` a `list<i64, -2>`: a list's size is not negative"
    );
    assert_eq!(
        messages[9],
        "`Untyped<\"x\">` makes `items` a `list<i64, \"x\">`: a list's size is a count, and \
         this is a string"
    );
}

/// TYPE-10: a generic value parameter "declared with none is a size", so
/// a size worked out from one, `N * 2`, is the same constant wherever it
/// is written, as it is for `const N: i64` (GEN-7a).
#[test]
fn a_size_worked_out_from_an_unmarked_parameter_is_one_size() {
    for generic in ["N", "const N: i64"] {
        let source = [
            "const fn second<@>(xs: list<i64, N>, y: list<i64, N * 2>) -> list<i64, N * 2> => y\n",
            "const fn before<@>(y: list<i64, N * 2>, xs: list<i64, N>) -> list<i64, N * 2> => y\n",
            "fn graph<@>(xs: list<i64, N>, y: list<i64, N * 2>) -> list<i64, N * 2> => y\n",
            "const fn local<@>(xs: list<i64, N>, y: list<i64, N * 2>) -> i64 {\n",
            "    let z: list<i64, N * 2> = y\n",
            "    return z[0]\n",
            "}\n",
            "struct S<@> {\n",
            "    a: list<i64, N>\n",
            "    b: list<i64, N + 1>\n",
            "}\n",
            "const fn field<@>(s: S<N>) -> list<i64, N + 1> => s.b\n",
            "operator pick<@>(xs: list<i64, N>, y: list<i64, N * 2>) -> i64\n",
            "impl const fn pick<@>(xs: list<i64, N>, y: list<i64, N * 2>) -> i64 => y[0]\n",
            "test calls {\n",
            "    let two: list<i64, 2> = [1, 2]\n",
            "    let four: list<i64, 4> = [1, 2, 3, 4]\n",
            "    assert local(two, four) == 1\n",
            "    assert pick(two, four) == 1\n",
            "}\n",
        ]
        .concat()
        .replace('@', generic);
        let checked = module(&source);
        assert_eq!(checked.summary(), Vec::<String>::new(), "{generic}");
        let source =
            "const fn third<@>(xs: list<i64, N>, y: list<i64, N * 2>) -> list<i64, N * 3> => y\n"
                .replace('@', generic);
        let checked = module(&source);
        assert_eq!(checked.summary().len(), 1, "{generic}");
        assert!(
            checked.summary()[0].contains("type/type.mismatch"),
            "{generic}"
        );
    }
}

/// TYPE-11: "Tick sizes are positive; duration maximum is positive and
/// minimum may be zero ... Minimum cannot exceed maximum", and "A size
/// that is a generic value parameter has its declared type's kind ...
/// One declared with no type has its kind once resolved". So an
/// application that gives a window's size one of these is
/// `rolling_window.size_bounds`, and one that gives it no tick count or
/// duration `rolling_window.size_kind`, where it is written. One that
/// gives sizes the rules admit is accepted.
#[test]
fn a_struct_application_that_gives_a_window_a_size_it_cannot_have_is_rejected() {
    let checked = module(concat!(
        "struct Ticks<const N: i64> { w: rolling_window<f64, N> }\n",
        "fn ticks(w: Ticks<0>) -> i64 => 0\n",
        "struct Aged<const D: duration> { w: rolling_window<f64, D> }\n",
        "fn aged(w: Aged<0s>) -> i64 => 0\n",
        "struct Bounded<const N: i64, const M: i64> { w: rolling_window<f64, N, M> }\n",
        "fn bounded(w: Bounded<3, 5>) -> i64 => 0\n",
        "struct Kinded<N> { w: rolling_window<f64, N> }\n",
        "fn kinded(w: Kinded<\"x\">) -> i64 => 0\n",
        "struct Floor<const M: duration> { w: rolling_window<f64, 5m, M> }\n",
        "fn floor(w: Floor<-1s>) -> i64 => 0\n",
        "fn admitted(a: Ticks<1>, b: Aged<5m>, c: Bounded<5, 3>, d: Floor<0s>, e: Kinded<2s>) -> i64 => 0\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:13 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:5:12 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:7:15 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:9:14 type/rolling_window.size_kind TYPE-11",
            "m.hgl:11:13 type/rolling_window.size_bounds TYPE-11",
        ]
    );
    let messages = messages(&checked);
    assert_eq!(
        messages[0],
        "`Ticks<0>` makes `w` a `rolling_window<f64, 0>`: a window holds at least one tick"
    );
    assert_eq!(
        messages[2],
        "`Bounded<3, 5>` makes `w` a `rolling_window<f64, 3, 5>`: a window's minimum cannot \
         exceed its maximum"
    );
}

/// TYPE-10 as above, for a call of a generic function: GEN-2, "A call
/// resolves a generic of its callee from what it writes after the name
/// (GEN-8) ... A generic value parameter may have a default ... which it
/// takes where a call ... neither gives it nor resolves it". A call that
/// gives a size of its callee's parameter or result a negative count is
/// `list.size` at the call: written, and taken from a default. A value
/// given to a parameter of that size is held to it as well
/// (`type.mismatch`).
#[test]
fn a_call_that_gives_a_list_a_negative_size_is_rejected() {
    let checked = module(concat!(
        "const fn sized<const N: i64>(values: list<i64, N>) -> i64 => 0\n",
        "const fn make<const N: i64>() -> list<i64, N> => [for i in 0..<N: i]\n",
        "const fn by_default<const N: i64 = -4>() -> list<i64, N> => [for i in 0..<N: i]\n",
        "const fn uses() -> i64 {\n",
        "    let a = sized<-1>([])\n",
        "    let b = make<-1>()\n",
        "    let c = by_default()\n",
        "    let d = sized<0>([])\n",
        "    let e = make<2>()\n",
        "    return 0\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:13 type/list.size TYPE-10",
            "m.hgl:6:23 type/type.mismatch TYPE-10",
            "m.hgl:7:13 type/list.size TYPE-10",
            "m.hgl:8:13 type/list.size TYPE-10",
        ]
    );
    let messages = messages(&checked);
    assert_eq!(
        messages[0],
        "this call of `sized` makes its parameter `values` a `list<i64, -1>`: a list's size \
         is not negative"
    );
    assert_eq!(
        messages[3],
        "this call of `by_default` makes its result a `list<i64, -4>`: a list's size is not \
         negative"
    );
}

/// GEN-7, D1: a body is judged with "each generic parameter standing for
/// what the `requires` says of it", so a list written out for a
/// `list<T, N>` rejects where the `requires` does not say that `N` is the
/// number of its entries (TYPE-10), with or without a call, whatever place
/// in the body takes it (#2348).
#[test]
fn a_written_list_of_a_size_nothing_states_is_rejected_where_it_is_declared() {
    for (source, place) in [
        (
            "const fn g<const N: i64>() -> list<i64, N> => [7, 8]\n",
            "2:47",
        ),
        (
            "const fn filled<const N: i64>() -> list<i64, N> => [7, 8]\ntest short { assert filled<3>()[0] == 7 }\n",
            "2:52",
        ),
        ("const fn g<const N: i64>() -> list<i64, N> => []\n", "2:47"),
        (
            "const fn g<const N: i64>() -> list<i64, N + 1> => [7, 8]\n",
            "2:51",
        ),
        (
            "const fn g<const N: i64>() -> list<list<i64, N>, 1> => [[7, 8]]\n",
            "2:57",
        ),
        (
            "const fn g<const N: i64>() -> list<i64, N> requires N in {2, 3} => [7, 8]\n",
            "2:68",
        ),
        (
            "const fn g<N>(v: list<i64, N>) -> list<i64, N> => [7, 8]\n",
            "2:51",
        ),
        (
            "const fn take<const M: i64>(v: list<i64, M>) -> i64 => v[0]\nconst fn g<const N: i64>() -> i64 => take<N>([7, 8])\n",
            "3:46",
        ),
        (
            "struct C<const M: i64> { v: list<i64, M> }\nconst fn g<const N: i64>() -> C<N> => C<N>(v: [7, 8])\n",
            "3:47",
        ),
        (
            "operator g<const N: i64>() -> list<i64, N>\nimpl const fn g<const N: i64>() -> list<i64, N> => [7, 8]\n",
            "3:52",
        ),
        // The instance's reading of the body tells it no second time.
        (
            "const fn g<const N: i64>() -> i64 {\n    let v: list<i64, N> = [7, 8]\n    return v[0]\n}\ntest a { assert g<3>() == 7 }\n",
            "3:27",
        ),
        (
            "fn g<const N: i64>(x: i64) -> list<i64, N> => [x, x]\n",
            "2:47",
        ),
        (
            "fn g<const N: i64>(x: i64) -> list<i64, N> { when { return [x, x] } }\n",
            "2:60",
        ),
    ] {
        let checked = module(source);
        assert_eq!(
            checked.summary(),
            [format!("m.hgl:{place} type/type.mismatch TYPE-10")],
            "{source}: {}",
            checked.report
        );
    }
    let checked = module(concat!(
        "const fn stated<const N: i64>() -> list<i64, N> requires N == 2 => [7, 8]\n",
        "const fn chosen<const N: i64>() -> list<i64, N> requires N in {2} => [7, 8]\n",
        "const fn more<const N: i64>() -> list<i64, N + 1> requires N == 2 => [7, 8, 9]\n",
        "const fn none<const N: i64>() -> list<i64, N> requires N == 0 => []\n",
        "const fn linked<const N: i64, const M: i64>() -> list<i64, N> requires N == M && M == 2 => [7, 8]\n",
        "const fn unmarked<N>(v: list<i64, N>) -> list<i64, N> requires N == 2 => [7, 8]\n",
        "fn graph<const N: i64>(x: i64) -> list<i64, N> requires N == 2 => [x, x]\n",
        "const fn counted<const N: i64>() -> list<i64, N> => [for i in 0..<N: i]\n",
        "test calls { assert stated<2>()[1] == 8 && chosen<2>()[1] == 8 && counted<3>()[2] == 2 }\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// GEN-7, condition 4: a default is no body. A parameter's whose fit turns
/// on a generic argument is judged for the call that leaves it to stand, and
/// rejects there (UNIT-7, UNIT-8, GEN-7p).
#[test]
fn a_parameter_default_of_another_length_is_rejected_at_the_call() {
    for default in ["[7, 8]", "[N * 0 + 7, 8]"] {
        let shared = format!(
            "const fn g<const N: i64>(v: list<i64, N> = {default}) -> i64 => v[0]\nconst fn h<const M: i64>() -> i64 => g<M>()\n"
        );
        assert_eq!(module(&shared).summary(), Vec::<String>::new(), "{default}");
        for (call, found) in [
            ("g<2>()", 0),
            ("h<2>()", 0),
            ("g<3>([7, 8, 9])", 0),
            ("g<1>()", 1),
            ("g<3>()", 1),
            ("h<3>()", 1),
        ] {
            let checked = module(&format!("{shared}test a {{ assert {call} == 7 }}\n"));
            let wanted = vec!["m.hgl:4:17 type/type.mismatch TYPE-10"; found];
            assert_eq!(
                checked.summary(),
                wanted,
                "{default} {call}: {}",
                checked.report
            );
        }
    }
}

/// A struct that holds itself with arguments that grow at each level
/// names a new type at every step, and its field is rejected as TYPE-6
/// has it (#959): `Grow<N + N>` in `Grow<const N: i64>`,
/// `Twice<tuple<T, T>>` in `Twice<T>`, `Pairs<[N, N]>` in `Pairs<N>`
/// and `Text<S + S>` in `Text<const S: str>`. Each is applied with
/// known arguments as well, where the instances end at an `N + N` out
/// of range (ERR-9) or not within the bound (GEN-13); TYPE-10 as above
/// for `Grow<-1>`.
#[test]
fn a_struct_that_holds_itself_with_growing_arguments_is_held_in_bounds() {
    let checked = module(concat!(
        "struct Grow<const N: i64> {\n",
        "    next: atomic<list<Grow<N + N>>>\n",
        "    items: list<i64, N>\n",
        "}\n",
        "struct Twice<T> {\n",
        "    next: atomic<list<Twice<tuple<T, T>>>>\n",
        "    value: T\n",
        "}\n",
        "const fn grown(g: Grow<1>, t: Twice<i64>) -> i64 => 0\n",
        "const fn shrunk(g: Grow<-1>) -> i64 => 0\n",
        "struct Pairs<N> {\n",
        "    next: atomic<list<Pairs<[N, N]>>>\n",
        "}\n",
        "const fn paired(p: Pairs<0>) -> i64 => 0\n",
        "struct Text<const S: str> {\n",
        "    next: atomic<list<Text<S + S>>>\n",
        "}\n",
        "const fn texts(t: Text<\"x\">) -> i64 => 0\n",
    ));
    // TYPE-6 rejects each struct's recursive field, which is given an
    // argument built from a generic parameter, a new type at every
    // step: `Twice<tuple<T, T>>`, `Grow<N + N>`, `Pairs<[N, N]>` and
    // `Text<S + S>`. The instances of `Grow` end at an `N + N` out of
    // range (ERR-9), and those of `Pairs` and `Text` do not end within
    // the bound (GEN-13).
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:5 type/field.recursive TYPE-6",
            "m.hgl:7:5 type/field.recursive TYPE-6",
            "m.hgl:10:19 type/constant.failure GEN-8",
            "m.hgl:11:20 type/constant.failure GEN-8",
            "m.hgl:11:20 type/list.size TYPE-10",
            "m.hgl:13:5 type/field.recursive TYPE-6",
            "m.hgl:15:20 type/generic.instance_limit GEN-13",
            "m.hgl:17:5 type/field.recursive TYPE-6",
            "m.hgl:19:19 type/generic.instance_limit GEN-13",
        ]
    );
}

/// GEN-7: what a generic body does with a generic argument "is checked
/// there, as for the same body written with the instance's types", and
/// "an instance in which one of these does not hold rejects at the call
/// that makes the instance". TYPE-10: "fixed sizes are nonnegative
/// integer constants"; TYPE-11: "Tick sizes are positive". So a local's
/// `list<i64, N - 3>` in `measure<2>` and `rolling_window<i64, N - 1>`
/// in `probe<0>` reject at the call (#963), each naming the type written
/// in the body. Instances whose sizes are counts are accepted, and the
/// generic declarations themselves are judged once (GEN-7).
#[test]
fn a_call_that_gives_a_local_in_the_body_a_size_it_cannot_have_is_rejected() {
    let checked = module(concat!(
        "const fn measure<const N: i64>(value: list<i64, N>) -> i64 {\n",
        "    var rest: list<i64, N - 3>\n",
        "    return 4\n",
        "}\n",
        "fn probe<const N: i64>(tick: i64) -> i64 {\n",
        "    var held: rolling_window<i64, N - 1>\n",
        "    return tick\n",
        "}\n",
        "const fn boxed<const N: i64>() -> i64 {\n",
        "    var held: Fixed<N - 3>\n",
        "    return 0\n",
        "}\n",
        "struct Fixed<const N: i64> { items: list<i64, N> }\n",
        "const fn small() -> i64 => measure<2>([1, 2])\n",
        "fn invalid(tick: i64) -> i64 => probe<0>(tick)\n",
        "const fn boxed_small() -> i64 => boxed<1>()\n",
        "const fn large() -> i64 => measure<3>([1, 2, 3]) + boxed<3>()\n",
        "fn admitted(tick: i64) -> i64 => probe<2>(tick)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:28 type/list.size TYPE-10",
            "m.hgl:16:33 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:17:34 type/list.size TYPE-10",
        ]
    );
    let first = &checked.findings[0];
    assert_eq!(
        first.message,
        "this instance of `measure` makes this type a `list<i64, -1>`: a list's size is not \
         negative"
    );
    assert!(
        checked.report.contains("the instance's body rejects here")
            && checked
                .report
                .contains("this call makes the instance `measure<2>`"),
        "{}",
        checked.report
    );
    assert_eq!(
        checked.findings[1].message,
        "this instance of `probe` makes this type a `rolling_window<i64, -1>`: a window holds \
         at least one tick"
    );
    assert_eq!(
        checked.findings[2].message,
        "this instance of `boxed` makes this type's field `items` a `list<i64, -2>`: a list's \
         size is not negative"
    );
}

/// GEN-7 as above, where the call is in a test, as #963 writes it, and
/// where one instance makes another: "that call is the one written
/// outside every generic body, and the report names each instance on the
/// way". A call inside a generic body whose size is not known there is
/// not judged until an instance gives it one.
#[test]
fn an_instance_made_on_the_way_holds_its_body_sizes() {
    let checked = module(concat!(
        "const fn measure<const N: i64>(value: list<i64, N>) -> i64 {\n",
        "    var rest: list<i64, N - 3>\n",
        "    return 4\n",
        "}\n",
        "const fn outer<const M: i64>() -> i64 requires M == 1 => measure<M - 1>([])\n",
        "const fn through() -> i64 => outer<1>()\n",
        "test native_case { assert measure<2>([1, 2]) == 4 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:30 type/list.size TYPE-10",
            "m.hgl:8:27 type/list.size TYPE-10",
        ],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("this call makes the instance `outer<1>`")
            && checked
                .report
                .contains("this call makes the instance `measure<0>`"),
        "{}",
        checked.report
    );
}

/// GEN-7 and TYPE-10 as above, for a value parameter declared after a
/// type pack: GEN-8, a call "may supply the first of them" and give the
/// rest by name, or leave one to its default (GEN-2). Its sizes in the
/// body are held in the instance as a parameter's before the pack are.
#[test]
fn a_value_parameter_after_a_pack_holds_its_body_sizes() {
    let checked = module(concat!(
        "struct Fixed<const N: i64> { items: list<i64, N> }\n",
        "const fn named<...Ts, const N: i64>(args: ...Ts) -> i64 {\n",
        "    var a: list<i64, N - 3>\n",
        "    return 0\n",
        "}\n",
        "const fn defaulted<...Ts, const N: i64 = -4>(args: ...Ts) -> i64 {\n",
        "    var a: list<i64, N - 3>\n",
        "    return 0\n",
        "}\n",
        "const fn boxed<...Ts, const N: i64>(args: ...Ts) -> i64 {\n",
        "    var a: Fixed<N - 3>\n",
        "    return 0\n",
        "}\n",
        "const fn by_name() -> i64 => named<i64>(1, N: 2)\n",
        "const fn by_default() -> i64 => defaulted<i64>(1)\n",
        "const fn in_struct() -> i64 => boxed<i64>(1, N: 2)\n",
        "const fn admitted() -> i64 => named<i64>(1, N: 3) + boxed<i64>(1, N: 5)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:30 type/list.size TYPE-10",
            "m.hgl:16:33 type/list.size TYPE-10",
            "m.hgl:17:32 type/list.size TYPE-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2, TYPE-11: a value parameter that the arguments or the place give
/// a value takes one of its own type, as a written one does. A window's
/// `3s` is no `const n: i64`, and an operator's candidate that declares
/// one is not admitted (GEN-5) (#2339).
#[test]
fn an_inferred_value_is_held_to_its_parameters_type() {
    let checked = module(concat!(
        "struct Wrap<const n: i64> { w: rolling_window<i64, n> }\n",
        "fn ticks<const n: i64>(x: rolling_window<i64, n>) -> i64 { when { return n } }\n",
        "fn span<const n: duration>(x: rolling_window<i64, n>) -> i64 { when { return 1 } }\n",
        "fn made<const n: i64>(x: i64) -> rolling_window<i64, n> { when { return x } }\n",
        "fn all(x: rolling_window<i64, 3s>, y: rolling_window<i64, 3>) {\n",
        "    let a = ticks(x)\n",
        "    let b = span(y)\n",
        "    let c: rolling_window<i64, 3s> = made(1)\n",
        "    let d = Wrap(w: x)\n",
        "    let e = ticks(y)\n",
        "    let f = span(x)\n",
        "    let g = Wrap(w: y)\n",
        "}\n",
        "fn forwarded<const d: duration>(x: rolling_window<i64, d>) -> i64 => ticks(x)\n",
        "fn doubled<const d: duration>(x: rolling_window<i64, d * 2>) -> i64 => ticks(x)\n",
        "fn scaled<const k: i64>(x: rolling_window<i64, k * 1s>) -> i64 => ticks(x)\n",
        "fn counted<const k: i64>(x: rolling_window<i64, k * 2>) -> i64 => span(x)\n",
        "fn fits<const k: i64>(x: rolling_window<i64, k * 2>) -> i64 => ticks(x)\n",
        "fn lasts<const d: duration>(x: rolling_window<i64, d * 2>) -> i64 => span(x)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:19 type/type.mismatch GEN-2",
            "m.hgl:8:18 type/type.mismatch GEN-2",
            "m.hgl:9:38 type/type.mismatch GEN-2",
            "m.hgl:10:21 type/type.mismatch GEN-2",
            "m.hgl:15:76 type/type.mismatch GEN-2",
            "m.hgl:16:78 type/type.mismatch GEN-2",
            "m.hgl:17:73 type/type.mismatch GEN-2",
            "m.hgl:18:72 type/type.mismatch GEN-2",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        messages(&checked)[0],
        "this gives `n` a value that is a `duration`, and `n` is `i64`"
    );

    let selected = module(concat!(
        "operator size<N>(x: rolling_window<i64, N>) -> str\n",
        "impl fn size<const n: i64>(x: rolling_window<i64, n>) -> str { when { return \"ticks\" } }\n",
        "impl fn size<const n: duration>(x: rolling_window<i64, n>) -> str { when { return \"span\" } }\n",
        "operator ticks<N>(x: rolling_window<i64, N>) -> str\n",
        "impl fn ticks<const n: i64>(x: rolling_window<i64, n>) -> str { when { return \"ticks\" } }\n",
        "fn by_ticks(x: rolling_window<i64, 3>) -> str => size(x)\n",
        "fn by_span(x: rolling_window<i64, 3s>) -> str => size(x)\n",
        "fn no_span(x: rolling_window<i64, 3s>) -> str => ticks(x)\n",
        "fn no_double<const d: duration>(x: rolling_window<i64, d * 2>) -> str => ticks(x)\n",
    ));
    assert_eq!(
        selected.summary(),
        [
            "m.hgl:9:50 operator/operator.no_candidate GEN-5",
            "m.hgl:10:74 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        selected.report
    );
}

/// GEN-2, GEN-13: a list or a tuple that a struct's argument gives a value
/// parameter has the type that struct declares for it, an empty list's
/// among them, and is held to the parameter's own as a scalar is (#2339).
#[test]
fn an_inferred_composite_value_is_held_to_its_parameters_type() {
    let checked = module(concat!(
        "struct Fixed<T, const X: T> { v: i64 }\n",
        "const fn text<T, const K: str>(x: Fixed<T, K>) -> i64 => 1\n",
        "const fn ints<T, const K: list<i64>>(x: Fixed<T, K>) -> i64 => 1\n",
        "const fn a(x: Fixed<list<i64>, [1]>) -> i64 => text(x)\n",
        "const fn b(x: Fixed<list<i64>, []>) -> i64 => text(x)\n",
        "const fn c(x: Fixed<tuple<i64, str>, (1, \"a\")>) -> i64 => text(x)\n",
        "const fn d(x: Fixed<list<str>, [\"a\"]>) -> i64 => ints(x)\n",
        "const fn e(x: Fixed<list<str>, []>) -> i64 => ints(x)\n",
        "const fn f(x: Fixed<list<i64?>, [1, null]>) -> i64 => ints(x)\n",
        "const fn g(x: Fixed<list<i64>, [1]>) -> i64 => ints(x)\n",
        "const fn h(x: Fixed<list<i64>, []>) -> i64 => ints(x)\n",
        "const fn i(x: Fixed<str, \"a\">) -> i64 => text(x)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["5:53", "6:52", "7:64", "8:55", "9:52", "10:60"]
            .map(|at| format!("m.hgl:{at} type/type.mismatch GEN-2")),
        "{}",
        checked.report
    );

    let selected = module(concat!(
        "struct Fixed<T, const X: T> { v: i64 }\n",
        "operator kind<T, U>(x: Fixed<T, U>) -> i64\n",
        "impl const fn kind<T, const K: str>(x: Fixed<T, K>) -> i64 => 1\n",
        "impl const fn kind<T, const K: list<str>>(x: Fixed<T, K>) -> i64 => 2\n",
        "const fn none(x: Fixed<list<i64>, []>) -> i64 => kind(x)\n",
        "const fn texts(x: Fixed<list<str>, []>) -> i64 => kind(x)\n",
        "const fn text(x: Fixed<str, \"a\">) -> i64 => kind(x)\n",
    ));
    assert_eq!(
        selected.summary(),
        ["m.hgl:6:50 operator/operator.no_candidate GEN-5"],
        "{}",
        selected.report
    );
}

/// GEN-2b, GEN-13b: an unmarked slot supplies the type of the actual
/// constant when a call infers a marked value parameter from it.
/// GEN-7c.2: the declared list type must also satisfy Held's bound.
#[test]
fn an_unmarked_slot_does_not_hide_the_inferred_values_type() {
    let checked = module(concat!(
        "struct Held<N> requires type(N) in {duration, list<i64>} { v: i64 }\n",
        "const fn span<const K: duration>(x: Held<K>) -> i64 => 1\n",
        "const fn ints<const K: list<i64>>(x: Held<K>) -> i64 => 1\n",
        "const fn a(x: Held<[1]>) -> i64 => span(x)\n",
        "const fn b(x: Held<1s>) -> i64 => ints(x)\n",
        "const fn c(x: Held<[1]>) -> i64 => ints(x)\n",
        "const fn d(x: Held<1s>) -> i64 => span(x)\n",
        "const fn other<const K: list<str>>(x: Held<K>) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:41 type/type.mismatch GEN-2",
            "m.hgl:6:40 type/type.mismatch GEN-2",
            "m.hgl:9:39 constraint/requires.unmet GEN-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2, GEN-10: the argument that gives a value is found where another
/// argument decides how its tuple is matched: `a` says what `As` is, so
/// that `b` gives `k` from `Held<i64, 3>` (#2339).
#[test]
fn a_value_inferred_past_a_pack_is_held_to_its_parameters_type() {
    let checked = module(concat!(
        "struct Held<T, const n: T> { v: i64 }\n",
        "const fn f<T, const k: str, ...As, ...Bs>(a: tuple<...As>, b: tuple<...As, Held<T, k>, ...Bs>) -> i64 => 1\n",
        "const fn bad(a: tuple<i64, str>, b: tuple<i64, str, Held<i64, 3>, bool>) -> i64 => f(a, b)\n",
        "const fn good(a: tuple<i64, str>, b: tuple<i64, str, Held<str, \"x\">, bool>) -> i64 => f(a, b)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:89 type/type.mismatch GEN-2"],
        "{}",
        checked.report
    );
}

/// GEN-2, GEN-10: the argument that gives a value is found however many
/// arguments decide the split before it, the last first: `c` says what
/// `Cs` is, `b` then `Bs`, and `a` then gives `k` (#2339).
#[test]
fn a_value_inferred_past_a_chain_of_packs_is_held_to_its_parameters_type() {
    let checked = module(concat!(
        "struct Held<T, const n: T> { v: i64 }\n",
        "const fn f<T, const k: str, ...As, ...Bs, ...Cs>(a: tuple<...As, Held<T, k>, ...Bs>, b: tuple<...Bs, ...Cs>, c: tuple<...Cs>) -> i64 => 1\n",
        "const fn bad(a: tuple<str, Held<i64, 3>, bool>, b: tuple<bool, i64, str>, c: tuple<i64, str>) -> i64 => f(a, b, c)\n",
        "const fn good(a: tuple<str, Held<str, \"x\">, bool>, b: tuple<bool, i64, str>, c: tuple<i64, str>) -> i64 => f(a, b, c)\n",
        "const fn g<T, const k: str, ...As, ...Bs, ...Cs, ...Ds>(a: tuple<...As, Held<T, k>, ...Bs>, b: tuple<...Bs, ...Cs>, c: tuple<...Cs, ...Ds>, d: tuple<...Ds>) -> i64 => 1\n",
        "const fn longer(a: tuple<str, Held<i64, 3>, bool>, b: tuple<bool, i64>, c: tuple<i64, str>, d: tuple<str>) -> i64 => g(a, b, c, d)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:107 type/type.mismatch GEN-2",
            "m.hgl:7:120 type/type.mismatch GEN-2",
        ],
        "{}",
        checked.report
    );
}

/// ERR-9, GEN-7l, condition 2: a size is a required constant, so one
/// whose evaluation fails is `constant.failure`, once, at the size, and
/// one that has a value and is no count or bound keeps its own code. A
/// module's constant that fails is reported where it is declared alone,
/// and a size with a call written in it is no constant (UNIT-13, #2213).
#[test]
fn a_written_size_whose_evaluation_fails_is_a_constant_failure() {
    let checked = module(concat!(
        "const Z: i64 = 0\n",
        "const BAD: i64 = 1 // 0\n",
        "const fn five() -> i64 => 5\n",
        "fn divided(x: list<i64, 10 // 0>) {}\n",
        "fn named(x: list<i64, 10 // Z>) {}\n",
        "fn past(x: list<i64, 4 * 4611686018427387904>) {}\n",
        "fn ticks(x: rolling_window<f64, 10 // 0>) {}\n",
        "fn minimum(x: rolling_window<f64, 10, 10 // Z>) {}\n",
        "fn length(x: rolling_window<f64, 9223372036854775807 * 1s>) {}\n",
        "fn both(x: rolling_window<f64, 10 // 0, 1s>) {}\n",
        "const fn local() -> i64 {\n",
        "    let none: list<i64, 10 // 0>? = null\n",
        "    let pair: list<i64, 10 // 0> = [1, 2]\n",
        "    return 1\n}\n",
        "struct Held { items: list<i64, 10 // 0> }\n",
        "fn declared(x: list<i64, BAD>, y: rolling_window<f64, BAD>) {}\n",
        "fn called(x: list<i64, five()>) {}\n",
        "fn negative(x: list<i64, 0 - 1>, y: rolling_window<f64, 0 // 1>) {}\n",
        "fn good(x: list<i64, 10 // 2>, y: rolling_window<f64, 10 // 2>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:18 type/constant.failure UNIT-13",
            "m.hgl:5:25 type/constant.failure TYPE-10",
            "m.hgl:6:23 type/constant.failure TYPE-10",
            "m.hgl:7:22 type/constant.failure TYPE-10",
            "m.hgl:8:33 type/constant.failure TYPE-11",
            "m.hgl:9:39 type/constant.failure TYPE-11",
            "m.hgl:10:34 type/constant.failure TYPE-11",
            "m.hgl:11:32 type/constant.failure TYPE-11",
            "m.hgl:13:25 type/constant.failure TYPE-10",
            "m.hgl:14:25 type/constant.failure TYPE-10",
            "m.hgl:17:32 type/constant.failure TYPE-10",
            "m.hgl:19:24 type/list.size TYPE-10",
            "m.hgl:20:26 type/list.size TYPE-10",
            "m.hgl:20:57 type/rolling_window.size_bounds TYPE-11",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-13, TYPE-10, TYPE-11: a size written in a type admits "no call,
/// constructor", so one written there is rejected at the size and says
/// nothing more, whatever the call gives and wherever the type is
/// written. In a generic body it is rejected once, where it is written.
/// A call to a name that nothing binds is that fault alone (ERR-9).
#[test]
fn a_call_written_in_a_size_is_rejected_at_the_size() {
    let checked = module(concat!(
        "const fn double(x: i64) -> i64 => x * 2\n",
        "const fn wait_for() -> duration => 3s\n",
        "struct Point { x: i64 }\n",
        "fn listed(x: list<i64, double(2)>) {}\n",
        "struct Held { items: list<i64, double(2)> }\n",
        "const fn bare() -> i64 {\n",
        "    var held: list<i64, double(2)>\n",
        "    return 1\n}\n",
        "const fn filled() -> i64 {\n",
        "    var held: list<i64, double(2)> = [1, 2, 3, 4]\n",
        "    return 1\n}\n",
        "fn wired(x: i64) -> i64 {\n",
        "    var held: list<i64, double(2)>\n",
        "    return x\n}\n",
        "fn within(x: list<i64, 1 + double(2)>) {}\n",
        "fn immediate(x: list<i64, (fn(n: i64) => n + 1)(3)>) {}\n",
        "fn built(x: list<i64, Point(x: 2).x>) {}\n",
        "fn windowed(x: i64) -> rolling_window<i64, double(2)> {\n",
        "    when { return x }\n}\n",
        "struct Kept { ticks: rolling_window<i64, double(2)> }\n",
        "fn lasting(x: rolling_window<i64, wait_for()>) {}\n",
        "fn least(x: rolling_window<i64, 4, double(1)>) {}\n",
        "fn both(x: rolling_window<i64, double(2), double(1)>) {}\n",
        // TYPE-11: the size beside the call is still held to its bounds.
        "fn none_least(x: rolling_window<i64, double(2), 0>) {}\n",
        "fn none_most(x: rolling_window<i64, 0, double(1)>) {}\n",
        "const fn sized<const N: i64>() -> i64 {\n",
        "    let x: list<i64, double(N)>? = null\n",
        "    return 1\n}\n",
        "const fn made() -> i64 => sized<3>() + sized<4>()\n",
        "fn lost(x: list<i64, nowhere(2)>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:24 type/list.size TYPE-10",
            "m.hgl:6:32 type/list.size TYPE-10",
            "m.hgl:8:25 type/list.size TYPE-10",
            "m.hgl:12:25 type/list.size TYPE-10",
            "m.hgl:16:25 type/list.size TYPE-10",
            "m.hgl:19:24 type/list.size TYPE-10",
            "m.hgl:20:27 type/list.size TYPE-10",
            "m.hgl:21:23 type/list.size TYPE-10",
            "m.hgl:22:44 type/rolling_window.size_kind TYPE-11",
            "m.hgl:25:42 type/rolling_window.size_kind TYPE-11",
            "m.hgl:26:35 type/rolling_window.size_kind TYPE-11",
            "m.hgl:27:36 type/rolling_window.size_kind TYPE-11",
            "m.hgl:28:32 type/rolling_window.size_kind TYPE-11",
            "m.hgl:28:43 type/rolling_window.size_kind TYPE-11",
            "m.hgl:29:38 type/rolling_window.size_kind TYPE-11",
            "m.hgl:29:49 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:30:37 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:30:40 type/rolling_window.size_kind TYPE-11",
            "m.hgl:32:22 type/list.size TYPE-10",
            "m.hgl:36:22 name/name.unknown UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-17, UNIT-13, TYPE-10, TYPE-11: a pack-key predicate can select a
/// constant entry for a list size and for either window extent.
#[test]
fn a_size_can_test_for_a_pack_key() {
    let checked = module(concat!(
        "const FIRST: i64 = 0\n",
        "const WIDTHS: dict<bool, i64> = {true: 2, false: 4}\n",
        "const fn width<...Ps>(xs: ...Ps) -> i64 {\n",
        "    let row: list<i64, WIDTHS[FIRST in arg_keys(Ps)]>? = null\n",
        "    let pair: tuple<list<i64, WIDTHS[FIRST in arg_keys(Ps)]>?, i64> = (row, 0)\n",
        "    return 0\n}\n",
        "fn windows<...Ps>(xs: ...Ps) -> rolling_window<i64, WIDTHS[FIRST in arg_keys(Ps)], WIDTHS[FIRST in arg_keys(Ps)]> {\n",
        "    when { return 1 }\n}\n",
        "const fn row_for<...Ps>(xs: ...Ps) -> list<i64, WIDTHS[FIRST in arg_keys(Ps)]>? => null\n",
        "const fn concrete() -> list<i64, 2>? => row_for(1)\n",
        "const BOXED_WIDTHS: dict<any, i64> = {true: 2, false: 4}\n",
        "const fn boxed_row<...Ps>(xs: ...Ps) -> list<i64, BOXED_WIDTHS[FIRST in arg_keys(Ps)]>? => null\n",
        "const fn present() -> list<i64, 2>? => boxed_row(1)\n",
        "const fn absent() -> list<i64, 4>? => boxed_row()\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
}

/// GEN-17c, TYPE-10: two pack-key tests in a tuple select one entry, and the
/// size it gives is the result's and is held at the call. A list written out
/// for the open size still rejects where it is declared (GEN-7).
#[test]
fn a_size_can_test_for_two_pack_keys_in_a_tuple() {
    let shared = concat!(
        "const FIRST: str = \"first\"\n",
        "const SECOND: str = \"second\"\n",
        "const WIDTHS: dict<tuple<bool, bool>, i64> = {(true, true): 4, (true, false): 2, ",
        "(false, true): -1, (false, false): 3}\n",
        "const ALONE: dict<bool, i64> = {true: 2, false: 4}\n",
        "const fn pair<...Ps>(values: ...{Ps}) -> ",
        "list<i64, WIDTHS[(FIRST in arg_keys(Ps), SECOND in arg_keys(Ps))]>? => null\n",
        "const fn single<...Ps>(values: ...{Ps}) -> list<i64, ALONE[FIRST in arg_keys(Ps)]>? => null\n",
    );
    let checked = module(&format!(
        "{shared}\
         const fn first() -> list<i64, 2>? => pair(first: 9)\n\
         const fn both() -> list<i64, 4>? => pair(first: 9, second: 8)\n\
         const fn neither() -> list<i64, 3>? => pair()\n\
         const fn alone() -> list<i64, 2>? => single(first: 9)\n"
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);

    for (source, code) in [
        (
            "const fn wrong() -> list<i64, 4>? => pair(first: 9)\n",
            "type/type.mismatch",
        ),
        (
            "const fn negative() -> i64 => if pair(second: 9) == null { 0 } else { 1 }\n",
            "type/list.size",
        ),
        (
            "const fn built<...Ps>(values: ...{Ps}) -> \
             list<i64, WIDTHS[(FIRST in arg_keys(Ps), SECOND in arg_keys(Ps))]> => [1, 2]\n",
            "type/type.mismatch",
        ),
    ] {
        let checked = module(&format!("{shared}{source}"));
        let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
        assert_eq!(codes, [code], "{source}{}", checked.report);
    }
}

/// GEN-17c, GEN-10d, TYPE-4, TYPE-10, TYPE-11: a struct's field has the size
/// that the keys of the application's pack select, held where the application
/// is written, through a field's own application and a call's result.
#[test]
fn a_fields_size_can_test_for_a_key_of_its_structs_pack() {
    let checked = module(concat!(
        "const FIRST: i64 = 0\n",
        "const SECOND: i64 = 1\n",
        "const WIDTHS: dict<bool, i64> = {true: -1, false: 2}\n",
        "const TICKS: dict<bool, i64> = {true: 0, false: 3}\n",
        "const LEAST: dict<bool, i64> = {true: 5, false: 1}\n",
        "struct Row<...Ps> { items: list<i64, WIDTHS[FIRST in arg_keys(Ps)]> }\n",
        "struct Later<...Ps> { items: list<i64, WIDTHS[SECOND in arg_keys(Ps)]> }\n",
        "struct Recent<...Ps> { ticks: rolling_window<i64, TICKS[FIRST in arg_keys(Ps)]> }\n",
        "struct Ready<...Ps> { ticks: rolling_window<i64, 4, LEAST[FIRST in arg_keys(Ps)]> }\n",
        "struct Outer<...Us> { row: Row<...Us> }\n",
        "struct After<...Us> { later: Later<bool, ...Us> }\n",
        "const fn made<...Us>(xs: ...Us) -> Row<...Us>? => null\n",
        // The empty pack has no key, so each of these is accepted.
        "fn accepted(a: Row, b: Recent, c: Ready, d: Outer, e: After, f: Later<i64>) {}\n",
        "const fn items(x: Row) -> list<i64, 2> => x.items\n",
        "const fn later(x: After) -> list<i64, 2> => x.later.items\n",
        "const fn none() -> i64 => if made() == null { 0 } else { 1 }\n",
        "fn row(x: Row<i64>) {}\n",
        "fn recent(x: Recent<i64>) {}\n",
        "fn ready(x: Ready<i64>) {}\n",
        "fn outer(x: Outer<i64>) {}\n",
        "fn after(x: After<i64>) {}\n",
        "const fn one() -> i64 => if made(1) == null { 0 } else { 1 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:18:11 type/list.size TYPE-10",
            "m.hgl:19:14 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:20:13 type/rolling_window.size_bounds TYPE-11",
            "m.hgl:21:13 type/list.size TYPE-10",
            "m.hgl:22:13 type/list.size TYPE-10",
            "m.hgl:23:29 type/list.size TYPE-10",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        messages(&checked)[0],
        "`Row<i64>` makes `items` a `list<i64, -1>`: a list's size is not negative"
    );
}

/// GEN-10d, GEN-17c, TYPE-10: a pack passed on over a fixed parameter and the
/// struct's own pack says which keys that pack has only once an instance gives
/// its types.
#[test]
fn a_size_waits_for_a_pack_passed_on_past_the_structs_own() {
    let source = |present: i64, absent: i64| {
        format!(
            "const FIRST: i64 = 0\n\
             const WIDTHS: dict<bool, i64> = {{true: {present}, false: {absent}}}\n\
             struct First<A, ...Ps> requires A != bool {{ items: list<i64, WIDTHS[FIRST in arg_keys(Ps)]> }}\n\
             const fn held<...Us{{2}}>(x: First<...Us>) -> i64 => 1\n\
             const fn made<...Us{{2}}>(xs: tuple<...Us>) -> First<...Us>? => null\n\
             const fn two() -> i64 => if made((1, 2)) == null {{ 0 }} else {{ 1 }}\n"
        )
    };
    let checked = module(&source(2, -1));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);

    // A body reads the field with the size that the pack's one width gives.
    let reads = |size: i64| {
        let given = source(2, -1);
        module(&format!(
            "{given}const fn read<...Us{{2}}>(x: First<...Us>) -> list<i64, {size}> => x.items\n"
        ))
    };
    let checked = reads(2);
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    let checked = reads(3);
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["type/type.mismatch"], "{}", checked.report);

    let checked = module(&source(-1, 2));
    let summary = checked.summary();
    assert!(
        matches!(summary.as_slice(), [found]
            if found.starts_with("m.hgl:7:") && found.ends_with("type/list.size TYPE-10")),
        "{}",
        checked.report
    );
}

/// GEN-10d, GEN-17c, TYPE-4, TYPE-10: an inherited field's size keeps what its
/// parent's pack is given, with a pack passed on twice or a key still open,
/// until the child's own arguments tell it.
#[test]
fn an_inherited_size_can_test_for_a_key_of_its_parents_pack() {
    let checked = module(concat!(
        "const FIRST: i64 = 0\n",
        "const THIRD: i64 = 2\n",
        "const WIDTHS: dict<bool, i64> = {true: -1, false: 2}\n",
        "abstract struct Base<...Ps> { items: list<i64, WIDTHS[FIRST in arg_keys(Ps)]> }\n",
        "abstract struct Third<...Ps> { items: list<i64, WIDTHS[THIRD in arg_keys(Ps)]> }\n",
        "abstract struct Keyed<const K: i64, ...Ps> { items: list<i64, WIDTHS[K in arg_keys(Ps)]> }\n",
        "struct Child<...Us> : Base<...Us, ...Us> { n: i64 = 0 }\n",
        "struct Twice<...Us> : Third<...Us, ...Us> { n: i64 = 0 }\n",
        "struct Picked<const K: i64> : Keyed<K, i64> { n: i64 = 0 }\n",
        "fn accepted(a: Child, b: Twice<i64>, c: Picked<1>) {}\n",
        "const fn child(x: Child) -> list<i64, 2> => x.items\n",
        "const fn twice(x: Twice<i64>) -> list<i64, 2> => x.items\n",
        "const fn picked(x: Picked<1>) -> list<i64, 2> => x.items\n",
        "fn one(x: Child<i64>) {}\n",
        "fn four(x: Twice<i64, str>) {}\n",
        "fn first(x: Picked<0>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:11 type/list.size TYPE-10",
            "m.hgl:16:12 type/list.size TYPE-10",
            "m.hgl:17:13 type/list.size TYPE-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-10d, GEN-17c, TYPE-4, TYPE-10: a child that passes its pack on over the
/// parent's fixed parameter and pack has the parent's sizes once its own
/// arguments are given, where the field names that parameter too.
#[test]
fn an_inherited_size_waits_for_a_pack_passed_on_past_the_parents_own() {
    for element in ["i64", "A"] {
        let checked = module(&format!(
            "const FIRST: i64 = 0\n\
             const WIDTHS: dict<bool, i64> = {{true: 2, false: -1}}\n\
             abstract struct First<A, ...Ps> {{\n    \
             first: A\n    \
             items: list<{element}, WIDTHS[FIRST in arg_keys(Ps)]>\n}}\n\
             struct One<...Us{{1}}> : First<...Us> {{ n: i64 = 0 }}\n\
             struct Two<...Us{{2}}> : First<...Us> {{ n: i64 = 0 }}\n\
             fn two(x: Two<i64, str>) {{}}\n\
             const fn read(x: Two<i64, str>) -> list<i64, 2> => x.items\n\
             fn one(x: One<i64>) {{}}\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:12:11 type/list.size TYPE-10"],
            "{element}: {}",
            checked.report
        );
        assert_eq!(
            messages(&checked),
            ["`One<i64>` makes `items` a `list<i64, -1>`: a list's size is not negative"]
        );
    }
}

/// GEN-10d, GEN-17c, TYPE-4, TYPE-10, ERR-9: an inherited size that the pack
/// alone selects is held where the element's type is still open, and one that
/// another parent gives is reported at that parent and not at each use.
#[test]
fn a_deferred_size_is_held_apart_from_its_element_and_other_parents() {
    let shared = concat!(
        "const FIRST: i64 = 0\n",
        "const WIDTHS: dict<bool, i64> = {true: 2, false: -1}\n",
        "abstract struct First<A, ...Ps> {\n    first: A\n",
        "    items: list<A, WIDTHS[FIRST in arg_keys(Ps)]>\n}\n",
    );
    let checked = module(&format!(
        "{shared}struct One<...Us{{1}}> : First<...Us> {{ n: i64 = 0 }}\n\
         fn bad<T>(x: One<T>) {{}}\n"
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:14 type/list.size TYPE-10"],
        "{}",
        checked.report
    );

    let checked = module(&format!(
        "{shared}abstract struct Fixed<const N: i64> {{ other: list<i64, N> }}\n\
         struct Two<...Us{{2}}> : First<...Us>, Fixed<-1> {{ n: i64 = 0 }}\n\
         fn once(x: Two<i64, str>) {{}}\n\
         fn again(x: Two<str, i64>) {{}}\n"
    ));
    let summary = checked.summary();
    assert!(
        matches!(summary.as_slice(), [found]
            if found.starts_with("m.hgl:9:") && found.ends_with("type/list.size TYPE-10")),
        "{}",
        checked.report
    );
}

/// GEN-10d, GEN-17c, TYPE-10, ERR-9: a size that a parent's application tells
/// before the pack passed on in it is given is held there, and once.
#[test]
fn a_size_told_beside_a_pack_passed_on_is_held_at_the_parent() {
    let checked = module(concat!(
        "const WIDTHS: dict<bool, i64> = {true: -1, false: 2}\n",
        "abstract struct S<A, const K: i64, ...Ps> {\n    first: A\n",
        "    items: list<i64, WIDTHS[K in arg_keys(Ps)]>\n}\n",
        "struct Child<...Us{1}> : S<...Us, 0, str, bool> { n: i64 = 0 }\n",
        "fn once(x: Child<i64>) {}\n",
        "fn again(x: Child<str>) {}\n",
    ));
    let summary = checked.summary();
    assert!(
        matches!(summary.as_slice(), [found]
            if found.starts_with("m.hgl:7:") && found.ends_with("type/list.size TYPE-10")),
        "{}",
        checked.report
    );
}

/// GEN-10d, GEN-17c, TYPE-4, TYPE-10: two paths to one field can give its
/// struct's pack other lengths, and each is held: in either order of the
/// parents, beside one that tells the field's type or declares another of the
/// name, and whether or not the element's type is known.
#[test]
fn a_deferred_size_is_held_on_each_path_to_its_field() {
    for element in ["i64", "A"] {
        for (one, other) in [
            ("Left<...Us, str>", "Right<...Us>"),
            ("Told", "Right<...Us>"),
            ("Same", "Right<...Us>"),
        ] {
            for parents in [format!("{one}, {other}"), format!("{other}, {one}")] {
                let checked = module(&format!(
                    "const FIRST: i64 = 0\n\
                     const WIDTHS: dict<bool, i64> = {{true: 2, false: -1}}\n\
                     abstract struct First<A, ...Ps> {{\n    first: A\n    \
                     items: list<{element}, WIDTHS[FIRST in arg_keys(Ps)]>\n}}\n\
                     abstract struct Left<...Ls{{2}}> : First<...Ls> {{ }}\n\
                     abstract struct Right<...Rs{{1}}> : First<...Rs> {{ }}\n\
                     abstract struct Told : First<i64, str> {{ }}\n\
                     abstract struct Same {{ items: list<i64, 2> }}\n\
                     struct Both<...Us{{1}}> : {parents} {{ n: i64 = 0 }}\n\
                     fn bad(x: Both<i64>) {{}}\n"
                ));
                assert_eq!(
                    checked.summary(),
                    ["m.hgl:13:11 type/list.size TYPE-10"],
                    "{element}, {parents}: {}",
                    checked.report
                );
            }
        }
    }
}

/// GEN-10d, TYPE-4, TYPE-10: a long line of parents on one path does not keep
/// the next path from being held.
#[test]
fn a_deferred_size_is_held_past_a_long_line_of_parents() {
    const LINKS: usize = 300;
    let mut text = String::from(concat!(
        "const FIRST: i64 = 0\n",
        "const WIDTHS: dict<bool, i64> = {true: 2, false: -1}\n",
        "abstract struct First<A, ...Ps> {\n    first: A\n",
        "    items: list<A, WIDTHS[FIRST in arg_keys(Ps)]>\n}\n",
        "abstract struct Right<...Rs{1}> : First<...Rs> { }\n",
        "abstract struct Told0 : First<i64, str> { }\n",
    ));
    for link in 1..=LINKS {
        text.push_str(&format!(
            "abstract struct Told{link} : Told{} {{ }}\n",
            link - 1
        ));
    }
    text.push_str(&format!(
        "struct Both<...Us{{1}}> : Told{LINKS}, Right<...Us> {{ n: i64 = 0 }}\n\
         fn bad(x: Both<i64>) {{}}\n"
    ));
    let checked = module(&text);
    assert_eq!(
        checked.summary(),
        [format!("m.hgl:{}:11 type/list.size TYPE-10", LINKS + 11)],
        "{}",
        checked.report
    );
}

/// Structs `A` and `B` of each level up to `levels` that inherit from both of the
/// level before, each with another first argument, and `rest` passed on.
fn ladder(levels: usize, generics: &str, rest: &str) -> String {
    let mut text = String::new();
    for level in 1..=levels {
        let below = level - 1;
        for side in ["A", "B"] {
            text.push_str(&format!(
                "abstract struct {side}{level}<const N: i64, {generics}> : \
                 A{below}<N * 2, {rest}>, B{below}<N * 2 + 1, {rest}> {{ }}\n"
            ));
        }
    }
    text
}

/// TYPE-4, TYPE-10: an argument that a field's size does not ask for makes no
/// work of its own, however many paths of inheritance change it.
#[test]
fn a_size_is_held_once_for_paths_that_differ_in_other_arguments() {
    // The paths apply about a thousand parents: more than are followed for a
    // field left unknown, and fewer than the instances that the check of
    // `requires` follows (GEN-13).
    const LEVELS: usize = 8;
    let ladder = ladder(LEVELS, "const M: i64", "M");
    let checked = module(&format!(
        "abstract struct Root<const M: i64> {{ items: list<i64, M> }}\n\
         abstract struct A0<const N: i64, const M: i64> : Root<M> {{ }}\n\
         abstract struct B0<const N: i64, const M: i64> : Root<M> {{ }}\n\
         {ladder}\
         struct Top<const N: i64, const M: i64> : A{LEVELS}<N, M>, B{LEVELS}<N, M> {{ \
         n: i64 = 0 }}\n\
         fn good(x: Top<0, 2>) {{}}\n\
         fn bad(x: Top<0, -2>) {{}}\n"
    ));
    assert_eq!(
        checked.summary(),
        [format!(
            "m.hgl:{}:11 type/list.size TYPE-10",
            2 * LEVELS + 7
        )],
        "{}",
        checked.report
    );
}

/// GEN-10d, GEN-13, TYPE-4: a field that each path leaves unknown is followed on
/// each, and past the bound that is reported and not left out.
#[test]
fn too_many_paths_to_a_deferred_size_are_reported() {
    const LEVELS: usize = 10;
    let ladder = ladder(LEVELS, "...Us{1}", "...Us");
    let checked = module(&format!(
        "const FIRST: i64 = 0\n\
         const WIDTHS: dict<bool, i64> = {{true: 2, false: 1}}\n\
         abstract struct First<A, ...Ps> {{ items: list<A, WIDTHS[FIRST in arg_keys(Ps)]> }}\n\
         abstract struct A0<const N: i64, ...Us{{1}}> : First<...Us> {{ }}\n\
         abstract struct B0<const N: i64, ...Us{{1}}> : First<...Us> {{ }}\n\
         {ladder}\
         struct Top<...Us{{1}}> : A{LEVELS}<0, ...Us>, B{LEVELS}<1, ...Us> {{ n: i64 = 0 }}\n\
         fn read(x: Top<i64>) {{}}\n"
    ));
    let summary = checked.summary();
    assert!(!summary.is_empty(), "{}", checked.report);
    assert!(
        (summary.iter()).all(|found| found.ends_with("type/generic.instance_limit GEN-13")),
        "{}",
        checked.report
    );
}

/// GEN-10d, GEN-13, TYPE-4: a field left unknown on as many paths is no work for
/// the check of sizes where none of them comes to a size.
#[test]
fn many_paths_to_a_deferred_field_without_a_size_are_accepted() {
    const LEVELS: usize = 8;
    let ladder = ladder(LEVELS, "...Us{1}", "...Us");
    for items in ["A", "Held<A>"] {
        let checked = module(&format!(
            "struct Held<T> {{ value: T }}\n\
             abstract struct First<A, ...Ps> {{ items: {items} }}\n\
             abstract struct A0<const N: i64, ...Us{{1}}> : First<...Us> {{ }}\n\
             abstract struct B0<const N: i64, ...Us{{1}}> : First<...Us> {{ }}\n\
             {ladder}\
             struct Top<...Us{{1}}> : A{LEVELS}<0, ...Us>, B{LEVELS}<1, ...Us> {{ n: i64 = 0 }}\n\
             fn read(x: Top<i64>) {{}}\n"
        ));
        assert_eq!(checked.summary(), [""; 0], "{items}: {}", checked.report);
    }
}

/// GEN-10d, GEN-17c, TYPE-4, TYPE-10: a pack of two types passed on over a fixed
/// parameter and the struct's own pack gives each one, so what the pack
/// passes on to a parent waits until the types are given.
#[test]
fn a_deferred_size_waits_for_a_pack_that_fills_two_places() {
    let checked = module(concat!(
        "const FIRST: i64 = 0\n",
        "const WIDTHS: dict<bool, i64> = {true: 2, false: -1}\n",
        "abstract struct First<A, ...Ps> { items: list<A, WIDTHS[FIRST in arg_keys(Ps)]> }\n",
        "abstract struct Middle<B, ...Ms{1}> : First<...Ms, i64> { b: B }\n",
        "abstract struct Empty<B, ...Ms{1}> : First<...Ms> { b: B }\n",
        "fn good<...Us{2}>(x: Middle<...Us>) {}\n",
        "fn given(x: Middle<i64, str>) {}\n",
        "fn open<...Us{2}>(x: Empty<...Us>) {}\n",
        "fn bad(x: Empty<i64, str>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:11 type/list.size TYPE-10"],
        "{}",
        checked.report
    );
}

/// GEN-10d, GEN-17c, TYPE-4, TYPE-10: a pack that fills fixed parameters and ends
/// with them leaves the struct's own pack the arguments behind it, so a field
/// from a parent that takes that pack is read with its size.
#[test]
fn a_deferred_size_is_read_behind_a_pack_that_fills_the_fixed_places() {
    let reads = |size: i64| {
        module(&format!(
            "const FIRST: i64 = 0\n\
             const WIDTHS: dict<bool, i64> = {{true: 2, false: -1}}\n\
             abstract struct First<A, ...Ps> {{\n    \
             items: list<A, WIDTHS[FIRST in arg_keys(Ps)]>\n}}\n\
             abstract struct Middle<B, C, ...Ms{{2}}> : First<...Ms, i64> {{\n    \
             b: B\n    c: C\n}}\n\
             const fn read<...Us{{2}}>(x: Middle<...Us, i64, i64>) -> list<i64, {size}> \
             => x.items\n"
        ))
    };
    let checked = reads(2);
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    let checked = reads(3);
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["type/type.mismatch"], "{}", checked.report);
}

/// GEN-10d, GEN-17c, TYPE-10: a constant behind a pack of an exact width is the
/// parameter's that stands there, so a size that asks for it is told.
#[test]
fn a_size_reads_a_key_behind_a_spread_of_exact_width() {
    let reads = |size: i64| {
        module(&format!(
            "const WIDTHS: dict<bool, i64> = {{true: 2, false: 3}}\n\
             struct S<A, const K: i64, ...Ps> {{\n    first: A\n    \
             items: list<i64, WIDTHS[K in arg_keys(Ps)]>\n}}\n\
             const fn read<...Us{{1}}>(x: S<...Us, 0, str>) -> list<i64, {size}> => x.items\n"
        ))
    };
    let checked = reads(2);
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    let checked = reads(3);
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["type/type.mismatch"], "{}", checked.report);
}

/// GEN-10d, GEN-17c, TYPE-10: two applications that pass the same packs on in
/// another order have fields of one size.
#[test]
fn the_order_of_packs_passed_on_does_not_change_a_size() {
    let checked = module(concat!(
        "const FIRST: i64 = 0\n",
        "const WIDTHS: dict<bool, i64> = {true: 4, false: 2}\n",
        "struct Row<...Ps> { items: list<i64, WIDTHS[FIRST in arg_keys(Ps)]> }\n",
        "const fn same<T>(a: T, b: T) -> i64 => 1\n",
        "const fn swapped<...As, ...Bs>(a: tuple<...As>, b: tuple<...Bs>, ",
        "x: Row<...As, ...Bs>, y: Row<...Bs, ...As>) -> i64 => same(x.items, y.items)\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
}

/// GEN-2, GEN-10, GEN-17c, TYPE-10: a call that settles one pack is held to the
/// sizes that pack selects, though it passes on another whose types are open.
#[test]
fn a_settled_pack_selects_a_size_beside_an_open_one() {
    let shared = concat!(
        "const FIRST: i64 = 0\n",
        "const WIDTHS: dict<bool, i64> = {true: -1, false: 2}\n",
        "struct Row<...Ps> { items: list<i64, WIDTHS[FIRST in arg_keys(Ps)]> }\n",
        "const fn make<...As, ...Bs>(a: tuple<...As>, b: tuple<...Bs>) -> Row<...As>? => null\n",
        "const fn beside<...As, ...Bs>(a: tuple<...As>, b: tuple<...Bs>) -> ",
        "list<tuple<...Bs>, WIDTHS[FIRST in arg_keys(As)]>? => null\n",
    );
    for name in ["make", "beside"] {
        let source = |given: &str| {
            format!(
                "{shared}const fn wraps<...Us>(xs: tuple<...Us>) -> i64 => \
                 if {name}({given}, xs) == null {{ 0 }} else {{ 1 }}\n"
            )
        };
        let checked = module(&source("()"));
        assert_eq!(checked.summary(), [""; 0], "{name}{}", checked.report);
        let checked = module(&source("(1,)"));
        let summary = checked.summary();
        assert!(
            matches!(summary.as_slice(), [found]
                if found.starts_with("m.hgl:7:") && found.ends_with("type/list.size TYPE-10")),
            "{name}{}",
            checked.report
        );
    }
}

/// GEN-8c, GEN-17, UNIT-13: the same entry is read in braces that a type is
/// given, so a pack with that key gives the type its members say.
#[test]
fn braces_in_a_type_can_test_for_a_pack_key() {
    let checked = module(concat!(
        "const FIRST: i64 = 0\n",
        "const WIDTHS: dict<bool, i64> = {true: 2, false: 4}\n",
        "struct Bag<const S: set<i64>> { v: i64 }\n",
        "struct Book<const D: dict<str, i64>> { v: i64 }\n",
        "const fn bag<...Ps>(xs: ...Ps) -> Bag<{WIDTHS[FIRST in arg_keys(Ps)], 9}>? => null\n",
        "const fn book<...Ps>(xs: ...Ps) -> Book<{\"a\": WIDTHS[FIRST in arg_keys(Ps)]}>? => null\n",
        "const fn a() -> Bag<{9, 2}>? => bag(1)\n",
        "const fn b() -> Book<{\"a\": 2}>? => book(1)\n",
        "const fn c() -> Bag<{9, 4}>? => bag(1)\n",
        "const fn d() -> Book<{\"a\": 4}>? => book(1)\n",
    ));
    let summary = checked.summary();
    assert!(
        matches!(summary.as_slice(), [bag, book]
            if bag.starts_with("m.hgl:10:") && bag.contains("type/type.mismatch")
                && book.starts_with("m.hgl:11:") && book.contains("type/type.mismatch")),
        "{}",
        checked.report
    );
}

/// GEN-17c: an open pack still requires an i64 or str key.
#[test]
fn a_size_rejects_a_boolean_pack_membership_key() {
    let checked = module(concat!(
        "const FIRST: bool = true\n",
        "const WIDTHS: dict<bool, i64> = {true: 2, false: 4}\n",
        "const fn width<...Ps>(xs: ...Ps) -> i64 {\n",
        "    let row: list<i64, WIDTHS[FIRST in arg_keys(Ps)]>? = null\n",
        "    return 0\n}\n",
    ));
    assert!(
        checked
            .report
            .contains("a pack membership key needs an `i64` index or a `str` name"),
        "{}",
        checked.report
    );
}

/// GEN-17c, GEN-7, TYPE-10: use the selected dictionary entry when
/// checking a concrete instance's local list size.
#[test]
fn a_pack_key_can_select_an_invalid_size_in_an_instance() {
    let checked = module(concat!(
        "const FIRST: i64 = 0\n",
        "const INDICES: dict<bool, i64> = {true: 2, false: 4}\n",
        "const WIDTHS: dict<i64, i64> = {2: -1, 4: 4}\n",
        "const fn width<...Ps>(xs: ...Ps) -> i64 {\n",
        "    let row: list<i64, WIDTHS[INDICES[FIRST in arg_keys(Ps)]]>? = null\n",
        "    return 0\n}\n",
        "const fn concrete() -> i64 => width(1)\n",
    ));
    assert!(
        checked.report.contains("a list's size is not negative")
            && checked
                .summary()
                .iter()
                .any(|line| line.ends_with("type/list.size TYPE-10")),
        "{}",
        checked.report
    );
}

/// TYPE-11, GEN-7, ERR-9: judge the maximum first even when only pack
/// projection reveals its failure and value substitution reveals the minimum's.
#[test]
fn a_projected_window_maximum_failure_precedes_a_minimum_failure() {
    let checked = module(concat!(
        "const FIRST: i64 = 0\n",
        "const WIDTHS: dict<bool, i64> = {false: 4}\n",
        "fn windows<const N: i64, ...Ps>(xs: ...Ps) -> rolling_window<i64, WIDTHS[FIRST in arg_keys(Ps)], (10 // N)> {\n",
        "    when { return 1 }\n}\n",
        "fn concrete(x: i64) -> i64 => len(windows<0>(x))\n",
    ));
    let summary = checked.summary();
    assert!(
        matches!(summary.as_slice(), [finding] if finding.ends_with("type/constant.failure TYPE-11")),
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("evaluating a window's size, `WIDTHS[")
            && !checked.report.contains("evaluating a window's size, `(10"),
        "{}",
        checked.report
    );
}

/// TYPE-10, TYPE-11, EXPR-9, ERR-9: a size that compares braces fails where a
/// call makes two members the same, and a maximum that does is told before a
/// minimum that fails too.
#[test]
fn a_size_whose_braces_repeat_a_member_fails() {
    for size in ["WIDTHS[{N, 1} == {1,}]", "WIDTHS[N > 0 && {N, 1} == {1,}]"] {
        let source = |given: i64| {
            format!(
                "const WIDTHS: dict<bool, i64> = {{true: 2, false: 4}}\n\
                 const fn row<const N: i64>() -> list<i64, {size}>? => null\n\
                 fn windows<const N: i64>(x: i64) -> rolling_window<i64, {size}, (4 // (N - 1))> {{\n    \
                 when {{ return 1 }}\n}}\n\
                 const fn a() -> i64 => if row<{given}>() == null {{ 0 }} else {{ 1 }}\n\
                 fn b(x: i64) -> i64 => len(windows<{given}>(x))\n"
            )
        };
        let checked = module(&source(2));
        assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
        let checked = module(&source(1));
        let summary = checked.summary();
        assert!(
            matches!(summary.as_slice(), [list, window]
                if list.ends_with("type/constant.failure TYPE-10")
                    && window.ends_with("type/constant.failure TYPE-11")),
            "{}",
            checked.report
        );
        let maximum = format!("evaluating a window's size, `{size}`");
        assert!(checked.report.contains(&maximum), "{}", checked.report);
    }
}

/// UNIT-13, TYPE-18: a named constant that a call gives is a size, as an
/// operator on constants and an entry of one are, and the `type(e)` that
/// says which entry calls nothing.
#[test]
fn a_size_names_a_constant_that_a_call_gives() {
    let checked = module(concat!(
        "const fn double(x: i64) -> i64 => x * 2\n",
        "const D: i64 = double(2)\n",
        "const W: i64 = 2\n",
        "const WIDTHS: dict<Type, i64> = {type(0): 2, type(\"a\"): 3}\n",
        "const fn named() -> i64 {\n",
        "    var held: list<i64, D> = [1, 2, 3, 4]\n",
        "    return held[3]\n}\n",
        "fn sums(x: list<i64, 2 + 2>, y: list<i64, W + 2>, z: rolling_window<i64, D>) {}\n",
        "fn queried(x: i64) -> i64 {\n",
        "    var held: list<i64, WIDTHS[type(double(2))]>\n",
        "    return x\n}\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
}

/// UNIT-13, TYPE-10, TYPE-11: a size admits no `if`, which is reported where
/// it stands, once, whatever its condition asks. A constant that an `if`
/// gives is a size, and one inside `type(e)` is not evaluated (TYPE-18).
#[test]
fn an_if_written_in_a_size_is_rejected() {
    let shared = concat!(
        "const W: i64 = 2\n",
        "const CHOSEN: i64 = if W > 1 { 2 } else { 1 }\n",
        "const WIDTHS: dict<Type, i64> = {type(0): 2, type(\"a\"): 3}\n",
    );
    let checked = module(&format!(
        "{shared}\
         fn named(x: list<i64, CHOSEN>, y: rolling_window<i64, CHOSEN>) {{}}\n\
         fn queried(input: i64) -> i64 {{\n    \
         var held: list<i64, WIDTHS[type(if W > 1 {{ 1 }} else {{ 2 }})]>\n    \
         return input\n}}\n"
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);

    for (source, code) in [
        (
            "fn local(input: i64) -> i64 {\n    \
             var held: list<i64, if type(input) == type(0) { 2 } else { 1 }>\n    \
             return input\n}\n",
            "type/list.size",
        ),
        (
            "fn grouped(x: list<i64, (if W > 1 { 2 } else { 1 })>) {}\n",
            "type/list.size",
        ),
        (
            "fn within(x: list<i64, 1 + (if W > 1 { 2 } else { 1 })>) {}\n",
            "type/list.size",
        ),
        (
            "struct Held { items: list<i64, if W == 2 { 2 } else { 1 }> }\n",
            "type/list.size",
        ),
        (
            "fn most(x: rolling_window<i64, if W == 2 { 2 } else { 1 }>) {}\n",
            "type/rolling_window.size_kind",
        ),
        (
            "fn least(x: rolling_window<i64, 4, if W == 2 { 2 } else { 1 }>) {}\n",
            "type/rolling_window.size_kind",
        ),
    ] {
        let checked = module(&format!("{shared}{source}"));
        let found: Vec<_> = (checked.findings.iter())
            .map(|found| (found.code.as_str(), found.primary.starts_with("if ")))
            .collect();
        assert_eq!(found, [(code, true)], "{source}{}", checked.report);
    }
}

/// ERR-9, GEN-7l and GEN-7p: a size that fails with what an instance, a
/// call or a struct application gives it is `constant.failure` there: in
/// a body, through a second instance, in a field and in a result
/// (#2213).
#[test]
fn a_given_size_whose_evaluation_fails_is_a_constant_failure() {
    let checked = module(concat!(
        "const fn sized<const N: i64>() -> i64 {\n",
        "    let x: list<i64, 10 // N>? = null\n    return 1\n}\n",
        "const fn times<const N: i64>() -> i64 {\n",
        "    let x: list<i64, N * 4611686018427387904>? = null\n    return 1\n}\n",
        "const fn nested<const N: i64>() -> i64 {\n",
        "    let x: list<i64, 1 + 10 // N>? = null\n    return 1\n}\n",
        "const fn inner<const N: i64>() -> i64 {\n",
        "    let x: tuple<list<i64, 10 // N>, str>? = null\n    return 1\n}\n",
        "const fn outer<const N: i64>() -> i64 => inner<N>()\n",
        "fn wired<const N: i64>(x: i64) -> i64 {\n",
        "    let y: list<i64, 10 // N>? = null\n    return x\n}\n",
        "const fn less<const N: i64>() -> i64 {\n",
        "    let x: list<i64, 0 - N>? = null\n    return 1\n}\n",
        "const fn given<const N: i64>() -> list<i64, 10 // N>? => null\n",
        "struct Items<const N: i64> { items: list<i64, 10 // N> }\n",
        "struct Recent<const N: i64> { w: rolling_window<f64, 10 // N> }\n",
        "struct Bounded<const N: i64> { w: rolling_window<f64, 10, 10 // N> }\n",
        "const fn a() -> i64 => sized<0>()\n",
        "const fn b() -> i64 => times<4>()\n",
        "const fn c() -> i64 => nested<0>()\n",
        "const fn d() -> i64 => outer<0>()\n",
        "fn e(x: i64) -> i64 => wired<0>(x)\n",
        "const fn f() -> i64 => less<1>()\n",
        "const fn g() -> bool => given<0>() == null\n",
        "fn h(x: Items<0>?) {}\n",
        "fn i(x: Recent<0>?) {}\n",
        "fn j(x: Bounded<0>?) {}\n",
        "fn k(x: Recent<20>?) {}\n",
        "const fn good() -> i64 => sized<5>() + times<1>() + outer<5>()\n",
        "fn held(x: Items<5>?, y: Recent<5>?, z: Bounded<5>?) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:31:24 type/constant.failure TYPE-10",
            "m.hgl:32:24 type/constant.failure TYPE-10",
            "m.hgl:33:24 type/constant.failure TYPE-10",
            "m.hgl:34:24 type/constant.failure TYPE-10",
            "m.hgl:35:24 type/constant.failure TYPE-10",
            "m.hgl:36:24 type/list.size TYPE-10",
            "m.hgl:37:25 type/constant.failure TYPE-10",
            "m.hgl:38:9 type/constant.failure TYPE-10",
            "m.hgl:39:9 type/constant.failure TYPE-11",
            "m.hgl:40:9 type/constant.failure TYPE-11",
            "m.hgl:41:9 type/rolling_window.size_bounds TYPE-11",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        messages(&checked)[0],
        "this instance of `sized` makes this type a `list<i64, 10 // N>`: evaluating a list's \
         size, `10 // N`, fails"
    );
}

/// TYPE-10, UNIT-8: an application checks the field default only when
/// it omits the field, even if every entry depends on the size (#2348).
#[test]
fn a_field_default_counts_entries_at_the_omission() {
    let checked = module(concat!(
        "struct L<const N: i64> { v: list<i64, N> = [N, N] }\n",
        "const fn good() -> L<2> => L<2>()\n",
        "const fn supplied() -> L<3> => L<3>(v: [1, 2, 3])\n",
        "const fn bad() -> L<3> => L<3>()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:27 type/type.mismatch TYPE-10"],
        "{}",
        checked.report
    );
}

/// GEN-7l, GEN-8c: substituting a named constant leaves its field
/// to be read before judging a list or window size (#2213).
#[test]
fn sizes_read_the_fields_of_named_generic_arguments() {
    let checked = module(
        "struct Settings { n: i64 }
const zero: Settings = Settings(n: 0)
const two: Settings = Settings(n: 2)
struct Rows<const S: Settings> { xs: list<i64, 10 // S.n> }
struct Recent<const S: Settings> { w: rolling_window<f64, 10, 10 // S.n> }
fn a(x: Rows<zero>) {}
fn b(x: Recent<zero>) {}
fn good(x: Rows<two>, y: Recent<two>) {}
",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:9 type/constant.failure TYPE-10",
            "m.hgl:8:9 type/constant.failure TYPE-11",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-7, ERR-9: a failing entry read in a size is not an arithmetic
/// error. The size report must also cover this failure (#2213).
#[test]
fn a_missing_entry_can_fail_a_size() {
    let checked = module("const XS: list<i64> = [1]\nfn f(x: list<i64, XS[2]>) {}\n");
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:19 type/constant.failure TYPE-10"],
        "{}",
        checked.report
    );
    assert_eq!(messages(&checked), ["evaluating a list's size fails"]);
}

/// TYPE-10, GEN-7l, ERR-9 (#5827): a list size that divides by a dictionary
/// entry keeps its symbolic expression while the entry's type is still unknown,
/// so a zero divisor reports `constant.failure` at the struct application or
/// call, both for a direct key and for a deferred comparison key.
#[test]
fn a_list_size_dividing_by_a_dictionary_entry_reports_constant_failure() {
    let checked = module(concat!(
        "enum Tone { dark, light }\n",
        "const WIDTHS: dict<bool, i64> = {true: 0, false: 1}\n",
        "impl const fn compare_(lhs: Tone, rhs: Tone) -> CmpResult => .greater\n",
        "struct Row<const N: Tone> { items: list<i64, (1 // WIDTHS[N > Tone.light])> }\n",
        "const fn given<const N: Tone>() -> list<i64, (1 // WIDTHS[N > Tone.light])>? => null\n",
        "struct ByKey<const B: bool> { items: list<i64, (1 // WIDTHS[B])> }\n",
        "const fn by_key<const B: bool>() -> list<i64, (1 // WIDTHS[B])>? => null\n",
        "fn calls(x: Row<Tone.dark>) {}\n",
        "const fn made() -> bool => given<Tone.dark>() == null\n",
        "fn bad_key(x: ByKey<true>) {}\n",
        "const fn bad_call() -> bool => by_key<true>() == null\n",
        "fn good_key(x: ByKey<false>) {}\n",
        "const fn good_call() -> bool => by_key<false>() == null\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:13 type/constant.failure TYPE-10",
            "m.hgl:10:28 type/constant.failure TYPE-10",
            "m.hgl:11:15 type/constant.failure TYPE-10",
            "m.hgl:12:32 type/constant.failure TYPE-10",
        ],
        "{}",
        checked.report
    );
}
