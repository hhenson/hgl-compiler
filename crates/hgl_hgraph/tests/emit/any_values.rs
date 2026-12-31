//! The hgraph target against value-code `any`, `any?`, and `delta<any?>`
//! emissions and refusals (TYPE-1, TYPE-8, TYPE-14, TYPE-16; #1296).

use hgl_diagnostics::{Diagnostics, Severity};
use hgl_hgraph::{CALLABLE_LIMITS, transpile_for};

use super::{emit_with, module, read_bundled_program};

/// TYPE-8, OPS-2 (#2083): boxing must not replace the contained struct's
/// declared equality with C++ memberwise equality.
#[test]
fn boxing_a_struct_with_declared_equality_is_refused() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Grade {
    label: str
    rank: i64
}
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank
struct Plain { rank: i64 }
impl const fn eq_(lhs: Plain, rhs: Plain, forced: bool) -> bool => forced
struct Box<T> { item: T }
impl const fn eq_<T>(lhs: Box<T>, rhs: Box<T>) -> bool => false
struct NativeGrade { rank: i64 }
native impl const fn eq_(lhs: NativeGrade, rhs: NativeGrade) -> bool
struct Ordered { rank: i64 }
impl const fn compare_(lhs: Ordered, rhs: Ordered) -> CmpResult => CmpResult.equivalent
const fn box_plain(x: Plain) -> any => x
const fn box_grade(x: Grade) -> any => x
const fn box_optional(x: Grade) -> any? => x
const fn box_whole_nullable(x: Grade?) -> any => x
const fn compare_boxed(x: any, y: Grade) -> bool => x == y
const fn box_nested(x: list<Grade>) -> any => x
const fn box_set(x: set<Grade>) -> any => x
const fn box_dict(x: dict<Grade, i64>) -> any => x
const fn box_generic(x: Box<i64>) -> any => x
const fn box_native(x: NativeGrade) -> any => x
const fn box_delta(x: delta<set<Grade>>) -> any => x
const fn box_ordered(x: Ordered) -> any => x
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported.len(), 11, "{:?}", emitted.reported);
    for (ty, part, count) in [
        ("Grade", "Grade", 3),
        ("Grade?", "Grade", 1),
        ("list<Grade>", "Grade", 1),
        ("set<Grade>", "Grade", 1),
        ("dict<Grade, i64>", "Grade", 1),
        ("Box<i64>", "Box<i64>", 1),
        ("NativeGrade", "NativeGrade", 1),
        ("delta<set<Grade>>", "Grade", 1),
        ("Ordered", "Ordered", 1),
    ] {
        let message = format!("boxing `{ty}` into `any` with declared equality for `{part}`");
        assert_eq!(
            emitted
                .reported
                .iter()
                .filter(|report| report.contains(&message))
                .count(),
            count,
            "{:?}",
            emitted.reported
        );
    }
}

/// TYPE-8, OPS-2, OPS-12: the whole type can select equality even
/// when every part has ordinary core equality.
#[test]
fn boxing_checks_the_whole_type_before_its_parts() {
    let mut source =
        String::from("module m\nenum Tier { gold, silver }\nstruct Plain { n: i64 }\n");
    let types = [
        "Tier",
        "tuple<i64, bool>",
        "list<i64>",
        "set<i64>",
        "dict<i64, bool>",
        "result<i64, str>",
        "delta<set<i64>>",
        "Plain?",
    ];
    for (index, ty) in types.iter().enumerate() {
        source.push_str(&format!(
            "impl const fn eq_(lhs: {ty}, rhs: {ty}) -> bool => true\nconst fn wrap_{index}(x: {ty}) -> any => x\n"
        ));
    }
    // TYPE-14: only the present Plain is boxed at this destination.
    source.push_str("const fn widen(x: Plain?) -> any? => x\n");
    let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
    assert_eq!(
        emitted.reported.len(),
        types.len(),
        "{:?}",
        emitted.reported
    );
    for ty in types {
        let expected = format!("boxing `{ty}` into `any` with declared equality for `{ty}`");
        assert!(
            emitted
                .reported
                .iter()
                .any(|message| message.contains(&expected)),
            "{:?}",
            emitted.reported
        );
    }
}

/// OPS-14, TYPE-8: each singleton tuple contributes one recorded member
/// comparison on the path to the abstract leaf.
#[test]
fn boxing_deeply_nested_tuples_of_abstract_values() {
    let nested = (0..20).fold("Quote".to_owned(), |ty, _| format!("tuple<{ty}>"));
    module(&format!(
        "module m
abstract struct Quote {{ price: i64 }}
struct Bid : Quote {{}}
const fn wrap(x: {nested}) -> any => x
"
    ));
}

/// OPS-14, TYPE-8: a core abstract comparison must leave the declared
/// comparison in another position of the tuple visible.
#[test]
fn boxing_checks_declared_siblings_of_abstract_members() {
    for ty in ["tuple<Ordered, Quote>", "tuple<Quote, Ordered>"] {
        let source = format!(
            "module m
abstract struct Quote {{ price: i64 }}
struct Bid : Quote {{}}
struct Ordered {{ rank: i64 }}
impl const fn compare_(lhs: Ordered, rhs: Ordered) -> CmpResult => CmpResult.equivalent
const fn wrap(x: {ty}) -> any => x
"
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        let expected = format!("boxing `{ty}` into `any` with declared equality for `{ty}`");
        assert_eq!(emitted.reported.len(), 1, "{:?}", emitted.reported);
        assert!(
            emitted.reported[0].contains(&expected),
            "{:?}",
            emitted.reported
        );
    }
}

/// TYPE-3, TYPE-6, TYPE-8, OPS-2: field and leaf candidates both
/// matter, and a different application of the parent stays available.
#[test]
fn abstract_boxes_check_concrete_descendants() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Grade { rank: i64 }
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
abstract struct Base<T> { payload: T }
abstract struct Mid<T>: Base<T> {}
struct Leaf<T>: Mid<T> { grade: T }
abstract struct Other {}
struct Ordered: Other { rank: i64 }
impl const fn compare_(lhs: Ordered, rhs: Ordered) -> CmpResult => CmpResult.equivalent
const fn wrap(x: Base<Grade>) -> any => x
const fn plain(x: Base<i64>) -> any => x
const fn other(x: Other) -> any => x
const fn nested(x: list<Other>) -> any => x
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    // TYPE-8, OPS-14: core compares the list, but Ordered overrides the leaf.
    assert_eq!(emitted.reported.len(), 3, "{:?}", emitted.reported);
    for (ty, part) in [
        ("Base<Grade>", "Grade"),
        ("Other", "Ordered"),
        ("list<Other>", "Ordered"),
    ] {
        let expected = format!("boxing `{ty}` into `any` with declared equality for `{part}`");
        assert!(
            emitted
                .reported
                .iter()
                .any(|message| message.contains(&expected)),
            "{:?}",
            emitted.reported
        );
    }
}

/// GEN-5, OPS-2, TYPE-8: no direct comparison selects between the
/// crossed candidates. Erasure must not resolve the tie.
#[test]
fn boxing_refuses_unselected_equality() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Grade { rank: i64 }
impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true
impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false
const fn wrap(x: Grade) -> any => x
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("boxing `Grade` into `any`")),
        "{:?}",
        emitted.reported
    );
}

/// CTRL-10, FN-1, TYPE-8: check the leaf that fills a hoisted result
/// and the value supplied as a node configuration, including at eval.
#[test]
fn hoisted_arms_and_configuration_check_the_payload() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Grade { rank: i64 }
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
const fn wrap(g: Grade, bail: bool) -> any {
    let seed: any = 1
    return if false {
        if bail { return seed }
        seed
    } else {
        g
    }
}
fn configured(const p: any, x: i64) -> i64 {
    when { return x }
}
fn wire(x: i64) -> i64 => configured(Grade(rank: 1), x)
test direct {
    assert eval configured(p: Grade(rank: 2), x: [1]) == [1]
}
fn optional(x: i64, const p: any?) -> i64 {
    when { return x }
}
test sequenced {
    assert eval optional(x: [1], p: { let n = 3
        Grade(rank: n) }) == [1]
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    for line in [10, 16, 18, 24] {
        assert!(
            emitted
                .reported
                .iter()
                .any(|message| message.starts_with(&format!("m.hgl:{line}:"))
                    && message.contains("boxing `Grade` into `any`")),
            "{:?}",
            emitted.reported
        );
    }
}

/// RUN-1, EXPR-2, UNIT-8, TYPE-8: an application holds both the
/// supplied argument and the default before wiring the entry.
#[test]
fn held_application_configuration_checks_the_default() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"application m
struct Grade { rank: i64 }
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
fn counted(const n: i64, const p: any = Grade(rank: 1 + 1)) -> i64 {
    return n
}
const divisor: i64 = 2
eval counted(n: 6 // divisor)
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("boxing `Grade` into `any`")),
        "{:?}",
        emitted.reported
    );
}

/// SVC-4, TYPE-8: a bind supplies an ordinary configuration too.
#[test]
fn adaptor_options_check_the_boxed_payload() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Grade { rank: i64 }
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
feed ticks() -> i64
adaptor steady{setting: any} serves ticks { ticks = 1 }
fn read() -> i64 => ticks()
test configured {
    bind steady{setting: Grade(rank: 1)}
    assert eval read() == [1]
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("boxing `Grade` into `any`")),
        "{:?}",
        emitted.reported
    );
}

/// TST-1, TST-14, TYPE-8: a test sees its equality through a chain of
/// ordinary helpers. A test outside that call chain stays runnable.
#[test]
fn test_equality_reaches_an_ordinary_boxing_helper() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Grade { rank: i64 }
const fn box_it(g: Grade) -> any => g
const fn via(n: i64) -> any => box_it(Grade(rank: n))
test scoped {
    impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
    assert via(1) == via(2)
}
test plain { assert true }
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(
        emitted
            .blocked("scoped")
            .is_some_and(|message| message.contains("boxing `Grade` into `any`")),
        "{:?}",
        emitted.reported
    );
    assert_eq!(emitted.blocked("plain"), None);
}

/// TYPE-8, OPS-2, TST-1: a test-only candidate body sees the module's
/// test equality. Production boxing of the same type remains available.
#[test]
fn boxing_in_a_test_candidate_uses_the_test_view() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Grade { rank: i64 }
const fn box_production(x: Grade) -> any => x
test scoped {
    impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
    impl const fn eq_(lhs: Grade, rhs: Grade, forced: bool) -> bool {
        let boxed: any = lhs
        return forced && boxed == boxed
    }
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported.len(), 1, "{:?}", emitted.reported);
    assert!(
        emitted.reported[0].starts_with("m.hgl:7:")
            && emitted.reported[0].contains("boxing `Grade` into `any` with declared equality"),
        "{:?}",
        emitted.reported
    );
}

/// UNIT-13, UNIT-14, TYPE-8: constants have no specialized body. Each
/// application must still check their boxes against its own candidates.
#[test]
fn only_the_application_with_custom_equality_refuses_shared_constants() {
    let lib = r#"module lib
export struct Grade { rank: i64 }
export const low: any = Grade(rank: 1)
export const high: any = Grade(rank: 2)
"#;
    for custom in ["p", "q"] {
        let app = |name: &str| {
            let declarations = if custom == name {
                "use lib::{Grade, low, high}\nimpl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true"
            } else {
                "use lib::{low, high}"
            };
            format!(
                "application {name}\n{declarations}\nconst fn same() -> bool => low == high\nfn compared() -> bool => same()\neval compared()\n"
            )
        };
        let emitted = emit_with(
            &[("lib.hgl", lib), ("p.hgl", &app("p")), ("q.hgl", &app("q"))],
            &hgl_hgraph::runtime::provides,
        );
        for path in ["p", "q"] {
            let blocked = emitted
                .output
                .applications
                .iter()
                .find(|app| app.path == path)
                .unwrap()
                .blocked
                .as_ref();
            if path == custom {
                assert!(
                    blocked
                        .is_some_and(|report| report.message.contains("boxing `Grade` into `any`")),
                    "{:?}",
                    emitted.reported
                );
            } else {
                assert!(blocked.is_none(), "{:?}", emitted.reported);
            }
        }
    }
}

/// TYPE-3, TYPE-6, TYPE-8: substitution alone produces the two parent
/// types. Expanding one sibling must not hide the other's inferred leaf.
#[test]
fn sibling_parent_applications_are_independent() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Grade { rank: i64 }
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
abstract struct Base<T> { payload: T }
struct Leaf<T>: Base<T> { value: T }
struct Pair<A, B> {
    first: Base<A>
    second: Base<B>
}
const fn left(x: Pair<Grade, i64>) -> any => x
const fn right(x: Pair<i64, Grade>) -> any => x
const fn plain(x: Pair<i64, i64>) -> any => x
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported.len(), 2, "{:?}", emitted.reported);
    for ty in ["Pair<Grade, i64>", "Pair<i64, Grade>"] {
        let expected = format!("boxing `{ty}` into `any` with declared equality for `Grade`");
        assert!(
            emitted
                .reported
                .iter()
                .any(|message| message.contains(&expected)),
            "{:?}",
            emitted.reported
        );
    }
}

/// TYPE-3, TYPE-6, GEN-13d: the second Base has a different set of
/// descendants. Neither concrete application appears in the source.
#[test]
fn a_finite_path_can_revisit_an_abstract_declaration() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Grade { rank: i64 }
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
abstract struct Base<T> { payload: T }
struct Step<T>: Base<list<T>> { next: Base<tuple<T, bool>> }
struct End<T>: Base<tuple<T, bool>> { grade: Grade }
struct Carrier<T> { root: Base<list<T>> }
const fn wrap(value: Carrier<i64>) -> any => value
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(
        emitted.reported.iter().any(|message| message
            .contains("boxing `Carrier<i64>` into `any` with declared equality for `Grade`")),
        "{:?}",
        emitted.reported
    );
}

/// GEN-2, GEN-8, TYPE-8: only a specialized body names Envelope<Grade>.
/// The root can supply that leaf itself or reach it through a call.
#[test]
fn standalone_roots_check_boxes_with_their_selected_instances() {
    let definitions = r#"module m
struct Grade { rank: i64 }
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
abstract struct Shape {}
struct Envelope<T>: Shape { item: T }
const fn wrap<T>(x: T) -> any {
    let s: Shape = Envelope<T>(item: x)
    return s
}
const fn make_shape<T>(x: T) -> Shape => Envelope<T>(item: x)
const fn pack(x: Shape) -> any => x
const fn indirect<T>(x: T) -> any => pack(Envelope<T>(item: x))
"#;
    for root in [
        "instantiate wrap<Grade>",
        "instantiate indirect<Grade>",
        "const fn ordinary(x: Grade) -> any => indirect(x)",
    ] {
        let source = format!("{definitions}{root}\n");
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert!(
            emitted.reported.iter().any(|message| message
                .contains("boxing `Shape` into `any` with declared equality for `Grade`")),
            "{root} {:?}",
            emitted.reported
        );
    }
    // A materialized leaf in an independent root does not flow into pack.
    let source = format!("{definitions}instantiate make_shape<Grade>, wrap<i64>, indirect<i64>\n");
    let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
}

/// GEN-8, UNIT-14, TYPE-8: the library owns the instance, but only the
/// requesting application can see Grade and its equality. The run has
/// no call edge to the instance.
#[test]
fn imported_standalone_instance_uses_the_requesting_application() {
    let library = r#"module lib
abstract struct Shape {}
struct Envelope<T>: Shape { item: T }
export const fn wrap<T>(x: T) -> any {
    let value: Shape = Envelope<T>(item: x)
    return value
}
"#;
    for requester in ["p", "q"] {
        let application = |name: &str| {
            let declarations = if requester == name {
                r#"use lib::{wrap}
struct Grade { rank: i64 }
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
instantiate wrap<Grade>"#
            } else {
                "use lib::{wrap}\ninstantiate wrap<i64>"
            };
            format!(
                "application {name}\n{declarations}\nfn unrelated() -> i64 => 1\neval unrelated()\n"
            )
        };
        let emitted = emit_with(
            &[
                ("lib.hgl", library),
                ("p.hgl", &application("p")),
                ("q.hgl", &application("q")),
            ],
            &hgl_hgraph::runtime::provides,
        );
        assert!(
            emitted
                .output
                .files
                .iter()
                .any(|file| file.path == "modules/mod-lib.cpp"
                    && file.text.contains("namespace i_::wrap_hgl")),
            "the other application's instance must still be emitted"
        );
        assert_eq!(
            emitted.reported.len(),
            1,
            "{requester} {:?}",
            emitted.reported
        );
        assert!(
            emitted.reported[0]
                .contains("boxing `Shape` into `any` with declared equality for `Grade`"),
            "{requester} {:?}",
            emitted.reported
        );
        assert!(
            emitted
                .output
                .applications
                .iter()
                .all(|app| app.blocked.is_none())
        );
    }
}

/// TST-1, TST-2, TYPE-8: a private leaf affects its own test without
/// introducing a new operator candidate. All tests use the same helper.
#[test]
fn test_leaves_are_checked_only_in_their_lexical_test() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Grade { rank: i64 }
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
abstract struct Shape {}
struct Plain: Shape { n: i64 }
struct Envelope<T>: Shape { item: T }
const fn wrap(x: Shape) -> any => x
test probe {
    struct Probe: Shape { grade: Grade }
    let value = wrap(Probe(grade: Grade(rank: 1)))
    assert value == value
}
test applied {
    struct Extra<T>: Shape { item: T }
    let value = wrap(Extra<Grade>(item: Grade(rank: 2)))
    assert value == value
}
test private_argument {
    struct Hidden { grade: Grade }
    let value = wrap(Envelope<Hidden>(item: Hidden(grade: Grade(rank: 3))))
    assert value == value
}
test private_use {
    let value = wrap(Envelope<Grade>(item: Grade(rank: 4)))
    assert value == value
}
test ordinary {
    let value = wrap(Plain(n: 1))
    assert value == value
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("ordinary"), None);
    for test in ["probe", "applied", "private_argument", "private_use"] {
        assert!(
            emitted
                .blocked(test)
                .is_some_and(|message| message.contains("with declared equality for `Grade`")),
            "{test} {:?}",
            emitted.reported
        );
    }
}

/// FN-17, GEN-2, TYPE-8, OPS-2 (#4467): the callback alone constructs
/// the inferred leaf. Until boxes can retain its equality, refuse the
/// conversion instead of running the assertion with memberwise equality.
#[test]
fn boxing_checks_the_leaf_in_a_callback() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Grade { rank: i64 }
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
abstract struct Shape {}
struct Envelope<T>: Shape { item: T }
const fn apply(f: const fn() -> Shape) -> Shape => f()
const fn wrap(x: Shape) -> any => x

test callback_leaf {
    let a = wrap(apply(fn() => Envelope(item: Grade(rank: 1))))
    let b = wrap(apply(fn() => Envelope(item: Grade(rank: 2))))
    assert a == b
}
test nested_callback {
    let a = wrap(apply(fn() => (fn() -> Shape => Envelope(item: Grade(rank: 3)))()))
    assert a == a
}
test plain_callback {
    let a = wrap(apply(fn() => Envelope(item: 1)))
    assert a == a
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("plain_callback"), None);
    for test in ["callback_leaf", "nested_callback"] {
        assert!(
            emitted.blocked(test).is_some_and(|message| {
                message.contains("boxing `Shape` into `any` with declared equality for `Grade`")
            }),
            "{test} {:?}",
            emitted.reported
        );
    }
}

/// FN-17, TYPE-5, TIME-9a, TYPE-8, OPS-2 (#4467): the connection in
/// the callback makes a graph constructor. The lifted function boxes
/// the whole parent without naming the inferred descendant.
#[test]
fn boxing_checks_the_leaf_wired_in_a_graph_callback() {
    let source = r#"module m
struct Grade { rank: i64 }
abstract struct Shape { id: i64 }
struct Envelope<T>: Shape { item: T }
fn apply(f: fn(Grade) -> Shape, x: Grade) -> Shape => f(x)
const fn accepted(x: Shape) -> bool {
    let a: any = x
    return a == a
}
fn wired(x: Grade) -> bool =>
    accepted(apply(fn(g: Grade) -> Shape => Envelope(id: 1, item: g), x))
"#;
    let plain = module(source);
    assert!(plain.contains("::hglrt::made<"), "{plain}");
    assert!(plain.contains("::hglrt::whole_port("), "{plain}");

    let source = format!("{source}impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true\n");
    let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
    assert!(
        emitted.reported.iter().any(|message| message
            .contains("boxing `Shape` into `any` with declared equality for `Grade`")),
        "{:?}",
        emitted.reported
    );
}

/// UNIT-8, TYPE-4, FN-20, GEN-2, TYPE-8 (#4467): the applied default
/// or guard is the only place that constructs the concrete descendant.
/// A sibling test reaches the same box without that constructor.
#[test]
fn boxing_checks_specialized_defaults_and_expect_conditions() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Grade { rank: i64 }
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true
abstract struct Shape {}
struct Plain: Shape { n: i64 }
struct Envelope<T>: Shape { item: T? }
struct Holder<T> {
    sample: T
    value: Shape = Envelope<T>()
}
const fn choose<T>(sample: T, value: Shape = Envelope<T>()) -> Shape => value
const fn wrap(x: Shape) -> any => x
const fn accepted(x: Shape) -> bool {
    let a = wrap(x)
    return a == a
}
const fn guarded<T>(x: T) -> bool
    expect accepted(Envelope<T>(item: x)) raises "numeric.out_of_range"
=> true
test parameter_default {
    assert accepted(choose<Grade>(Grade(rank: 1)))
}
test field_default {
    assert accepted(Holder<Grade>(sample: Grade(rank: 1)).value)
}
test guard {
    assert guarded(Grade(rank: 1))
}
test supplied {
    assert accepted(choose<Grade>(Grade(rank: 1), Plain(n: 1)))
    assert accepted(Holder<Grade>(sample: Grade(rank: 1), value: Plain(n: 2)).value)
    assert guarded(3)
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("supplied"), None);
    for test in ["parameter_default", "field_default", "guard"] {
        assert!(
            emitted.blocked(test).is_some_and(|message| {
                message.contains("boxing `Shape` into `any` with declared equality for `Grade`")
            }),
            "{test} {:?}",
            emitted.reported
        );
    }
}

/// GEN-2, TST-1, TYPE-8: the test-specific instance calls the exact
/// candidate. The ordinary definition alone reaches a box.
#[test]
fn a_specialized_call_does_not_check_the_replaced_body() {
    let equality = "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true";
    for (module_eq, test_eq) in [(equality, ""), ("", equality)] {
        let source = r#"module m
enum Grade { gold, silver }
MODULE_EQ
operator inspect<T>(value: T) -> bool
impl const fn inspect<T>(value: T) -> bool {
    let boxed: any = Grade.gold
    return boxed == boxed
}
const fn helper(n: i64) -> bool => inspect(n)
test specialized {
    impl const fn inspect(value: i64) -> bool => true
    TEST_EQ
    assert helper(1)
}
"#
        .replace("MODULE_EQ", module_eq)
        .replace("TEST_EQ", test_eq);
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.blocked("specialized"), None);
        if module_eq.is_empty() {
            assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
        }
    }
}

/// TYPE-8, OPS-2: selecting equality for a plain box during emission
/// leaves the analysed program's structural equality records alone.
#[test]
fn boxing_does_not_record_structural_equality_in_the_analysed_program() {
    let (_, program, mut diagnostics) = super::analysed(&[(
        "m.hgl",
        "module m\nstruct Plain { item: i64 }\nconst fn box_plain(x: Plain) -> any => x\n",
    )]);
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let equalities = program.equalities.borrow().clone();
    transpile_for(
        &lowered,
        &hgl_hgraph::runtime::provides,
        None,
        &mut diagnostics,
    );
    assert!(!diagnostics.has_errors(), "{:?}", diagnostics.as_slice());
    assert_eq!(*program.equalities.borrow(), equalities);
}

/// What the target refuses of the module `text`, when the analyser has
/// rejected nothing in it but a `null` given to an `any` (TYPE-14). A
/// driver stops at that error; the target's own check is tested past it.
fn refused_past_null_errors(text: &str) -> Vec<String> {
    let (_, program, diagnostics) = read_bundled_program(&[("m.hgl", text)]);
    for diagnostic in diagnostics.as_slice() {
        assert!(
            diagnostic.severity != Severity::Error
                || diagnostic.message == "`null` is no value of `any`: write `any?`",
            "{diagnostic:?}"
        );
    }
    let mut reported = Diagnostics::new();
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut reported,
    );
    transpile_for(
        &lowered,
        &hgl_hgraph::runtime::provides,
        None,
        &mut reported,
    );
    reported
        .as_slice()
        .iter()
        .map(|diagnostic| diagnostic.message.clone())
        .collect()
}

/// TYPE-8, TYPE-14 (#1296): value-code `any` and `any?` emit as
/// `::hglrt::any` (passed by reference, not by value) and
/// `::std::optional<::hglrt::any>`, with explicit boxing for non-`any`
/// operands of `==` / `!=` and source-order holding when both may fail.
#[test]
fn any_and_nullable_any_emit_in_value_code() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Holder {\n",
                "    v: any\n",
                "    o: any? = null\n",
                "}\n",
                "const fn k_eq(p: any) -> bool => p == p\n",
                "const fn k_lit(p: any) -> bool => p == 1\n",
                "const fn k_rev(p: any) -> bool => 1 != p\n",
                "const fn k_opt(p: any? = null) -> bool => p == null\n",
                "const fn k_local() -> any? {\n",
                "    let x: any? = 1\n",
                "    return x\n",
                "}\n",
                "const fn k_ordered(items: list<i64>, a: any) -> bool => items[0] == a && a == items[1]\n",
                "const fn k_both_fail(items: list<i64>) -> bool {\n",
                "    let a: any = items[0]\n",
                "    return a == items[1]\n",
                "}\n",
                "const fn first_any(items: list<i64>) -> any => items[0]\n",
                "const fn k_two_fail(items: list<i64>) -> bool => first_any(items) == items[1]\n",
                "test t {\n",
                "    assert k_eq(1) == true\n",
                "    assert k_opt() == true\n",
                "    assert k_local() != null\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("::hgraph::Bool k_eq_hgl([[maybe_unused]] const ::hglrt::any& p_hgl)")
            && unit.contains("return (p_hgl == p_hgl);"),
        "expected k_eq to pass any by const ref and compare directly:\n{unit}"
    );
    assert!(
        unit.contains("return (p_hgl == ::hglrt::any(1));")
            && unit.contains("return (::hglrt::any(1) != p_hgl);"),
        "expected mixed any/value comparisons to box the non-any side:\n{unit}"
    );
    assert!(
        unit.contains("const ::hglrt::any a_hgl = ::hglrt::item(items_hgl, 0);"),
        "expected boxing a referenced element into `any` to bind by value:\n{unit}"
    );
    assert!(
        unit.contains("const ::hglrt::any left_00_ = ::hgl::m_hgl::m_::first_any_hgl(items_hgl);")
            && unit.contains(
                "const ::hglrt::any right_01_ = ::hglrt::any(::hglrt::item(items_hgl, 1));"
            ),
        "expected both-failing any equality to hold operands in source order:\n{unit}"
    );
    assert!(
        unit.contains(
            "::hgraph::Bool k_opt_hgl([[maybe_unused]] const ::std::optional<::hglrt::any>& p_hgl)"
        ) && unit.contains("return (!p_hgl.has_value());")
            && unit.contains("const ::std::optional<::hglrt::any> x_hgl = 1;"),
        "expected any? parameter, null check and local initializer:\n{unit}"
    );
}

/// TYPE-8, TYPE-14, FN-3, NUM-2: temporal `any` forms stay refused. Lookup
/// receives the complete box so it can distinguish hidden zero signs.
#[test]
fn temporal_any_stays_refused_and_any_config_reaches_call_lookup() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn temporal_any(x: any) -> any => x\n",
                "fn temporal_opt(x: any?) -> any? => x\n",
                "fn takes_config(const p: any, x: i64) -> i64 {\n",
                "    when { return x }\n",
                "}\n",
                "fn wire(x: i64) -> i64 => takes_config(0.0, x)\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("temporal value of `any`")),
        "{:?}",
        emitted.reported
    );
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("temporal value of `any?`")),
        "{:?}",
        emitted.reported
    );
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("::hglrt::configured<::hglrt::any>"),
        "expected const p: any to use hglrt::configured:\n{unit}"
    );
    assert!(
        unit.contains(concat!(
            "::hglrt::shared_node<::hgl::m_hgl::m_::n_::takes_config_hgl::impl_>",
            "(wiring_, ::hglrt::configured<::hglrt::any>{p_hgl}, x_hgl)"
        )),
        "expected call lookup with the boxed configuration and input:\n{unit}"
    );
}

/// TYPE-8, TYPE-14, ERR-12: read an optional box and box a different
/// nullable whole, including in arguments and aggregate entries.
#[test]
fn nullable_values_in_boxed_places() {
    let unit = module(concat!(
        "module m\n",
        "struct Holder { v: any }\n",
        "struct Link { tail: Link? = null }\n",
        "const NONE_I64: i64? = null\n",
        "const fn with_default(x: any = NONE_I64) -> bool => x == x\n",
        "const fn calls_default() -> bool => with_default()\n",
        "const fn lift_link(p: Link?) -> any? => p\n",
        "const fn whole(p: i64?) -> any => p\n",
        "const fn mixed(c: bool, p: any?) -> any => if c { p } else { 1 }\n",
        "const fn holder(p: any?) -> Holder => Holder(v: p)\n",
        "const fn comp(xs: list<any?>) -> list<any> => [for x in xs: x]\n",
        "const fn take(p: any?) -> bool => with_default(p)\n",
        "const fn success(p: any?) -> result<any, error> => ok(p)\n",
        "const fn lookup(d: dict<any, i64>, p: any?) -> i64 => d[p]\n",
        "const fn assign(p: any?) -> any {\n",
        "    var x: any = 1\n",
        "    x = p\n",
        "    return x\n",
        "}\n",
    ));
    assert!(unit.contains("::hglrt::any::box_nullable(p_hgl)"), "{unit}");
    assert!(unit.contains("require_non_null<::hglrt::any>"), "{unit}");
    assert!(unit.contains("propagate_non_null<::hglrt::any>"), "{unit}");
}

/// TYPE-8, EXPR-5, CTRL-10, OPS-5, TST-4: no implicit unboxing, even
/// when a concrete type is required by an operation or an argument.
#[test]
fn concrete_places_reject_boxes_during_analysis() {
    for declaration in [
        "const fn f(p: any) -> i64 => p",
        "const fn f(p: any?) -> i64? => p",
        "const fn g(p: i64) -> i64 => p\nconst fn f(p: any) -> i64 => g(p)",
        "const fn f(p: any) -> result<i64, str> => err(p)",
        "const fn f(p: any) -> error => error(message: p)",
        "const fn f(p: any) -> error => error(message: \"m\", code: p)",
        "const fn f(p: any) -> i64 => if p { 1 } else { 0 }",
        "const fn f(p: any) -> i64 {\n    if p { return 1 }\n    return 0\n}",
        "const fn f(p: any) -> i64 {\n    while p { return 1 }\n    return 0\n}",
        "const fn f(xs: list<i64>, p: any) -> i64 => xs[p]",
        "const fn f(p: any) {\n    var xs = [1]\n    xs[p] = 2\n}",
        "const fn f(p: any) -> delta<i64?> => delta<i64?>(value: p)",
        "struct Row { x: i64 }\nconst fn f(p: any) -> delta<Row> => delta<Row>(x: p)",
        "const fn f(p: any) -> bool => !p",
        "const fn f(p: any) -> bool => p && true",
        "const fn f(p: any) -> bool => false || p",
        "const fn f(n: any) -> list<i64> => [for i in 0..<n: i]",
        "const fn f(n: any) -> list<i64> => [for i in n..<5: i]",
        "test bad_assert {\n    let p: any = true\n    assert p\n}",
        "const fn f(d: delta<any?>) -> bool => !d.value",
        "const fn f(d: delta<any?>) -> i64 => d.value",
        "struct Row { x: any }\nconst fn f(d: delta<Row>) -> i64 => d.x",
        "const fn f(p: any) {\n    var xs: list<i64> = []\n    append(xs, p)\n}",
        "const fn f(d: dict<i64, i64>, p: any?) -> result<i64, error> => get(d, p)",
    ] {
        let source = format!("module m\n{declaration}\n");
        let (_, _, diagnostics) = read_bundled_program(&[("m.hgl", &source)]);
        assert!(diagnostics.has_errors(), "{declaration}");
    }
}

/// EXPR-2: keyed literals holding boxes can fail before later operands.
#[test]
fn keyed_literals_order_failures() {
    let ordered = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn take_set(s: set<any>, n: i64) -> i64 => n\n",
                "const fn take_dict(d: dict<any, i64>, n: i64) -> i64 => n\n",
                "const fn set_before_div(p: any) -> i64 => take_set({p,}, 1 // 0)\n",
                "const fn dict_before_div(p: any) -> i64 => take_dict({p: 1}, 1 // 0)\n",
                "const fn set_before_index(p: any, items: list<any>) -> bool => {p,} == items[5]\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(ordered.reported, Vec::<String>::new());
    let unit = &ordered
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("argument_00_")
            && unit.contains("argument_01_")
            && unit.contains("left_00_")
            && unit.contains("right_01_"),
        "expected EXPR-2 ordered argument evaluation when set/dict literals may fail:\n{unit}"
    );
}

/// TYPE-8, TYPE-16g.3: explicit delta construction and abstract fields.
#[test]
fn boxed_delta_construction_and_abstract_fields() {
    let ok = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "abstract struct Quote {\n",
                "    price: f64\n",
                "}\n",
                "struct Bid : Quote {}\n",
                "const fn publish(p: any) -> delta<any?> => p\n",
                "const fn publish_lit() -> delta<any?> => delta<any?>(value: 1)\n",
                "const fn publish_null() -> delta<any?> => delta<any?>(value: null)\n",
                "const fn publish_opt(p: any?) -> delta<any?> => delta<any?>(value: p)\n",
                "const fn empty_quotes(xs: list<Quote>) -> set<any> => {xs,}\n",
                // OPS-14, TYPE-8: a tuple also selects core for its abstract member.
                "const fn tagged(x: tuple<i64, Quote>) -> any => x\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(ok.reported, Vec::<String>::new());
    let unit = &ok
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let types = &ok
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-m.h")
        .unwrap()
        .text;
    assert!(
        unit.contains("return p_hgl;")
            && unit.contains("::hglrt::nullable_delta<::hglrt::any, ::hglrt::any>{::hglrt::any(1)}")
            && unit.contains(
                "::hglrt::nullable_delta<::hglrt::any, ::hglrt::any>::of(::std::optional<::hglrt::any>{})"
            )
            && unit.contains(
                "::hglrt::nullable_delta<::hglrt::any, ::hglrt::any>::of(::std::optional<::hglrt::any>(p_hgl))"
            ),
        "expected unambiguous delta<any?> emission:\n{unit}"
    );
    assert!(
        types.contains("struct hglrt::abstract_fields<::hgl::m_hgl::m_::Quote_hgl>")
            && types.contains("using types = ::std::tuple<::hgraph::Float>;"),
        "expected abstract_fields trait for Quote:\n{types}"
    );
}

/// TYPE-8, TYPE-14, TYPE-16g.3, ERR-12: implicit publication boxes
/// the payload. Reading its optional value as any checks for null.
#[test]
fn optional_any_delta_and_null_reads() {
    let unit = module(concat!(
        "module m\n",
        "struct OptRow { x: any? }\n",
        "struct Row { x: any }\n",
        "const fn publish(p: i64) -> delta<any?> => p\n",
        "const fn row(p: i64) -> delta<OptRow> => delta<OptRow>(x: p)\n",
        "const fn maybe(p: i64) -> delta<any?>? => p\n",
        "const fn optional(p: any?) -> delta<any?>? => p\n",
        "const fn payload(d: delta<any?>) -> any => d.value\n",
        "const fn field(d: delta<Row>) -> any => d.x\n",
    ));
    assert_eq!(unit.matches("require_non_null<::hglrt::any>").count(), 2);

    let ok = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct OptRow {\n",
                "    x: any?\n",
                "}\n",
                "struct Row {\n",
                "    x: any\n",
                "}\n",
                "const fn any_in_opt_row(p: any) -> delta<OptRow> => delta<OptRow>(x: p)\n",
                "const fn null_in_opt_row() -> delta<OptRow> => delta<OptRow>(x: null)\n",
                "const fn any_in_opt_delta(p: any) -> delta<any?>? => p\n",
                "const fn missing_value(d: delta<any?>) -> bool => d.value == null\n",
                "const fn present_value(d: delta<any?>) -> bool => d.value != null\n",
                "const fn missing_row_field(d: delta<Row>) -> bool => d.x == null\n",
                "const fn read_delta_value(d: delta<any?>) -> any? => d.value\n",
                "const fn tag_value(d: delta<any?>) -> str => convert<str>(type(d.value))\n",
                "const fn tag_row(d: delta<Row>) -> str => convert<str>(type(d.x))\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(ok.reported, Vec::<String>::new());
    let unit = &ok
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("return (!((d_hgl).value).has_value());")
            && unit.contains("return ((d_hgl).value).has_value();")
            && unit.contains("return (!((d_hgl).x_hgl).has_value());")
            && unit.contains("return p_hgl;")
            && unit.contains("\"any?\""),
        "expected optional has_value() checks, type \"any?\", and direct any -> delta<any?>? return:\n{unit}"
    );
}

/// CTRL-10, TYPE-8, TYPE-14 (#2073): an `if` over `any` with no `else`, or
/// with a null branch, is an `any?` that holds null, not an empty box.
#[test]
fn conditional_any_with_a_null_side_is_a_nullable_any() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn no_else(c: bool, p: any) -> any? => if c { p }\n",
                "const fn null_else(c: bool, p: any) -> any? => if c { p } else { null }\n",
                "const fn null_then(c: bool, p: any) -> any? => if c { null } else { p }\n",
                "const fn local_no_else(c: bool, p: any) -> bool {\n",
                "    let x = if c { p }\n",
                "    return x == null\n",
                "}\n",
                "const fn local_null_else(c: bool, p: any) -> any? {\n",
                "    let x = if c { p } else { null }\n",
                "    return x\n",
                "}\n",
                "const fn local_null_then(c: bool, p: any) -> any? {\n",
                "    let x = if c { null } else { p }\n",
                "    return x\n",
                "}\n",
                "const fn nested(c: bool, d: bool, p: any) -> any? {\n",
                "    let x = if c { p } else if d { p } else { null }\n",
                "    return x\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for (written, count) in [
        (
            "(c_hgl ? ::std::optional<::hglrt::any>(p_hgl) : ::std::optional<::hglrt::any>())",
            2,
        ),
        (
            "(c_hgl ? ::std::optional<::hglrt::any>(p_hgl) : ::std::optional<::hglrt::any>(::std::nullopt))",
            2,
        ),
        (
            "(c_hgl ? ::std::optional<::hglrt::any>(::std::nullopt) : ::std::optional<::hglrt::any>(p_hgl))",
            2,
        ),
        ("return (!x_hgl.has_value());", 1),
    ] {
        assert_eq!(unit.matches(written).count(), count, "`{written}`:\n{unit}");
    }
    assert!(!unit.contains("::hglrt::any()"), "{unit}");
}

/// CTRL-10, TYPE-8, TYPE-14, ERR-12: read the nullable result once.
#[test]
fn conditional_any_with_no_else_is_read_as_an_any() {
    let unit = module(concat!(
        "module m\n",
        "const fn no_else(c: bool, p: any) -> any => if c { p }\n",
        "const fn chain(c: bool, d: bool, p: any) -> any => if c { p } else if d { p }\n",
        "const fn local(c: bool, p: any) -> any {\n",
        "    let x = if c { p }\n",
        "    return x\n",
        "}\n",
    ));
    assert_eq!(unit.matches("require_non_null<::hglrt::any>").count(), 3);
}

/// TYPE-8, TYPE-14, LIST-1, CAP-6: generic native calls check the
/// substituted parameter type before boxing or reading a nullable.
#[test]
fn generic_native_calls_substitute_type_parameters_for_any_checks() {
    let accepted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn append_any(p: any) -> list<any> {\n",
                "    var xs: list<any> = []\n",
                "    append(xs, p)\n",
                "    return xs\n",
                "}\n",
                "const fn append_opt_any(p: any) -> list<any?> {\n",
                "    var xs: list<any?> = []\n",
                "    append(xs, p)\n",
                "    append(xs, null)\n",
                "    return xs\n",
                "}\n",
                "const fn extend_any(ys: list<any>) -> list<any> {\n",
                "    var xs: list<any> = []\n",
                "    extend(xs, ys)\n",
                "    return xs\n",
                "}\n",
                "const fn get_boxed_key(d: dict<any, i64>, k: i64) -> result<i64, error> => get(d, k)\n",
                "const fn put_i64(store: GlobalState, v: i64) {\n",
                "    put(store, \"k\", v)\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(accepted.reported, Vec::<String>::new());
    let unit = &accepted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("::hglrt::fn_append<::hglrt::any>(xs_hgl, p_hgl);")
            && unit.contains("::hglrt::fn_append<::std::optional<::hglrt::any>>(xs_hgl, p_hgl);")
            && unit.contains("::hglrt::fn_extend<::hglrt::any>(xs_hgl, ys_hgl);")
            && unit.contains("::hglrt::get_dict_result<::hglrt::any, ::hgraph::Int>(d_hgl, k_hgl)")
            && unit.contains("::hglrt::put_GlobalState_str_V<::hgraph::Int>"),
        "expected substituted generic native calls to emit cleanly:\n{unit}"
    );

    let unit = module(concat!(
        "module m\n",
        "const fn add_boxes(i: i64?, p: any?) -> list<any> {\n",
        "    var xs: list<any> = []\n",
        "    append(xs, i)\n",
        "    append(xs, p)\n",
        "    return xs\n",
        "}\n",
        "const fn lookup(d: dict<any, i64>, k: i64?) -> result<i64, error> => get(d, k)\n",
        "const fn read_key(d: dict<any, i64>, k: any?) -> result<i64, error> => get(d, k)\n",
    ));
    assert!(unit.contains("::hglrt::any::box_nullable("), "{unit}");
    assert!(unit.contains("require_non_null<::hglrt::any>"), "{unit}");
}

/// CTRL-10, TYPE-8, TYPE-14 (#2121): the target refuses a block or an `if`
/// that is null alone where an `any` is expected, as it does a `null`, and
/// writes one where an `any?` is.
#[test]
fn a_null_only_block_or_if_is_refused_as_an_any() {
    let mut functions = String::from("module m\n");
    let mut count = 0;
    for value in [
        "{ null }",
        "{ { null } }",
        "if c { null }",
        "if c { null } else { null }",
    ] {
        for body in [
            "-> any => VALUE",
            "-> any {\n    return VALUE\n}",
            "{\n    let x: any = VALUE\n}",
            "{\n    var x: any = 1\n    x = VALUE\n}",
        ] {
            let body = body.replace("VALUE", value);
            functions += &format!("const fn f{count}(c: bool) {body}\n");
            count += 1;
        }
    }
    assert_eq!(
        refused_past_null_errors(&functions),
        vec!["the hgraph target does not write a conversion from `null` to `any` yet"; count]
    );
    let accepted = functions.replace("any", "any?");
    let emitted = emit_with(&[("m.hgl", &accepted)], &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.reported, Vec::<String>::new());
}

/// GEN-8, TYPE-8, TYPE-14, EXPR-6 (#4510): a generic call leaves both boxes
/// to the run, so the instance compares them, by the box's own `==`.
#[test]
fn a_compile_time_argument_compares_two_nullable_boxes() {
    let unit = module(concat!(
        "module m\n",
        "const fn missing<T>() -> T? => null\n",
        "const NUMBER: i64? = missing<i64>()\n",
        "const TEXT: str? = missing<str>()\n",
        "const LEFT: any? = NUMBER\n",
        "const RIGHT: any? = TEXT\n",
        "const fn flag<const enabled: bool>() -> bool => enabled\n",
        "test compared {\n",
        "    assert flag<(LEFT == RIGHT)>()\n",
        "    assert !flag<(!(LEFT == RIGHT))>()\n",
        "}\n",
    ));
    assert!(unit.contains(" == "), "{unit}");
}

/// EXPR-6, GEN-8, GEN-13 (#4571): `&&` and `||` of such comparisons are
/// written as C++ writes them. What they give, in a graph too, is in the
/// fixture `audit.joined_box_comparisons`.
#[test]
fn a_compile_time_argument_connects_comparisons_of_boxes() {
    for symbol in ["&&", "||"] {
        let unit = module(&format!(
            "module m\n{ARGUMENT_BOXES}\
             const OTHER: any? = 1\n\
             test joined {{\n    \
             let read = flag<(!(LEFT == RIGHT) {symbol} (LEFT != OTHER))>()\n    \
             assert read\n}}\n"
        ));
        assert!(unit.contains(&format!(" {symbol} ")), "{unit}");
    }
}

/// OPS-2, TYPE-8 (#4510): the lift in such an argument boxes its payload,
/// and is refused where the box would lose an `==` the program declares.
#[test]
fn a_compile_time_argument_boxes_no_struct_with_declared_equality() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Grade { rank: i64 }\n",
                "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => true\n",
                "const fn missing<T>() -> T? => null\n",
                "const GRADE: Grade? = missing<Grade>()\n",
                "const TEXT: str? = missing<str>()\n",
                "const LEFT: any? = GRADE\n",
                "const RIGHT: any? = TEXT\n",
                "const fn flag<const enabled: bool>() -> bool => enabled\n",
                "test compared { assert flag<(LEFT == RIGHT)>() }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    let reason = emitted.blocked("compared").expect("the box is refused");
    assert!(
        reason.contains("boxing `Grade` into `any` with declared equality for `Grade`"),
        "{reason}"
    );
}

/// Two boxes whose values a generic call leaves to the run, and an instance
/// that compares them.
const ARGUMENT_BOXES: &str = "\
const fn missing<T>() -> T? => null
const NUMBER: i64? = missing<i64>()
const TEXT: str? = missing<str>()
const LEFT: any? = NUMBER
const RIGHT: any? = TEXT
const fn flag<const enabled: bool>() -> bool => enabled
";

/// OPS-2, GEN-5, TYPE-14 (#4510): a declared equality for the box, or for
/// the nullable box alone, is not replaced by the box's own.
#[test]
fn a_compile_time_argument_keeps_a_declared_equality_of_boxes() {
    for ty in ["any", "any?"] {
        let source = format!(
            "module m\n{ARGUMENT_BOXES}\
             impl const fn eq_(lhs: {ty}, rhs: {ty}) -> bool => false\n\
             test compared {{ assert !flag<(LEFT == RIGHT)>() }}\n"
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        let reason = emitted.blocked("compared").expect("the box is refused");
        assert!(
            reason.contains("a comparison of boxes in a compile-time argument"),
            "{ty}: {reason}"
        );
    }
}

/// Two required boxes whose values a generic call leaves to the run, and
/// optional boxes of the same two values.
const REQUIRED_BOXES: &str = "\
const fn given<T>(value: T) -> T => value
const NUMBER: i64 = given<i64>(1)
const TEXT: str = given<str>(\"a\")
const LEFT: any = NUMBER
const RIGHT: any = TEXT
const LEFT_OPTIONAL: any? = NUMBER
const RIGHT_OPTIONAL: any? = TEXT
const fn flag<const enabled: bool>() -> bool => enabled
const fn optional<const A: any?, const B: any?>() -> bool => flag<(A == B)>()
const fn required<const A: any, const B: any>() -> bool => flag<(A == B)>()
";

/// OPS-2, TYPE-8, GEN-8 (#4580): two required boxes are compared as `any`,
/// which a declared equality for `any?` alone does not take, as in the direct
/// comparison. One for `any` does, and blocks the test. So does either for a
/// comparison with an `any?`, however its value was given. TST-1: what one
/// test declares is a candidate for every test of the module.
/// What the accepted comparison gives is in the fixture
/// `audit.required_box_equality`.
#[test]
fn a_compile_time_argument_compares_required_boxes_by_their_own_type() {
    for (compared, blocking) in [
        ("flag<(LEFT == RIGHT)>()", &["any"][..]),
        ("flag<(LEFT != RIGHT)>()", &["any"]),
        ("required<LEFT, RIGHT>()", &["any"]),
        (
            "flag<(LEFT_OPTIONAL == RIGHT_OPTIONAL)>()",
            &["any", "any?"],
        ),
        ("flag<(LEFT == RIGHT_OPTIONAL)>()", &["any", "any?"]),
        ("optional<LEFT, RIGHT>()", &["any", "any?"]),
    ] {
        for ty in ["any", "any?"] {
            let source = format!(
                "module m\n{REQUIRED_BOXES}\
                 test scoped {{\n    \
                 impl const fn eq_(lhs: {ty}, rhs: {ty}) -> bool => true\n    \
                 let read = {compared}\n    \
                 assert read || !read\n}}\n\
                 test plain {{\n    \
                 let read = {compared}\n    \
                 assert read || !read\n}}\n"
            );
            let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
            for name in ["scoped", "plain"] {
                let reason = emitted.blocked(name);
                if blocking.contains(&ty) {
                    assert!(
                        reason.as_ref().is_some_and(|reason| reason
                            .contains("a comparison of boxes in a compile-time argument")),
                        "{compared} {ty} {name}: {reason:?}"
                    );
                } else {
                    assert_eq!(reason, None, "{compared} {ty} {name}");
                }
            }
        }
    }
}

/// TST-1, TYPE-8 (#4510): a test's own equality reaches the comparison
/// through an ordinary helper. A test that does not call it stays runnable.
#[test]
fn a_test_equality_reaches_boxes_compared_in_an_argument() {
    for ty in ["any", "any?"] {
        let source = format!(
            "module m\n{ARGUMENT_BOXES}\
             const fn same() -> bool => flag<(LEFT == RIGHT)>()\n\
             test scoped {{\n    \
             impl const fn eq_(lhs: {ty}, rhs: {ty}) -> bool => false\n    \
             assert !same()\n}}\n\
             test plain {{ assert true }}\n"
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert!(
            emitted.blocked("scoped").is_some_and(
                |reason| reason.contains("a comparison of boxes in a compile-time argument")
            ),
            "{ty}: {:?}",
            emitted.reported
        );
        assert_eq!(emitted.blocked("plain"), None);
    }
}

/// UNIT-14, TYPE-8 (#4510): the first or the second application's private
/// equality blocks that application alone, not the shared instance.
#[test]
fn only_the_application_with_custom_equality_refuses_compared_boxes() {
    let library = format!(
        "module lib\n{ARGUMENT_BOXES}\
         export const fn same() -> bool => flag<(LEFT == RIGHT)>()\n"
    );
    for (custom, ty) in [("p", "any"), ("p", "any?"), ("q", "any"), ("q", "any?")] {
        let application = |name: &str| {
            let equality = if custom == name {
                format!("impl const fn eq_(lhs: {ty}, rhs: {ty}) -> bool => false\n")
            } else {
                String::new()
            };
            format!(
                "application {name}\nuse lib::{{same}}\n{equality}\
                 fn compared() -> bool => same()\neval compared()\n"
            )
        };
        let emitted = emit_with(
            &[
                ("lib.hgl", &library),
                ("p.hgl", &application("p")),
                ("q.hgl", &application("q")),
            ],
            &hgl_hgraph::runtime::provides,
        );
        for path in ["p", "q"] {
            let application = emitted
                .output
                .applications
                .iter()
                .find(|application| application.path == path)
                .unwrap();
            assert_eq!(
                application.blocked.as_ref().is_some_and(|report| report
                    .message
                    .contains("a comparison of boxes in a compile-time argument")),
                path == custom,
                "{custom} {ty} {path}: {:?}",
                emitted.reported
            );
            assert_eq!(application.blocked.is_some(), path == custom);
        }
    }
}

/// TYPE-8, TYPE-14, TYPE-9, TST-5, RUN-1 (#2082): a temporal `any` or `any?`
/// has no form on the target yet. Each eval and application that needs one is
/// refused by the type's name, before any C++ is compiled.
#[test]
fn temporal_boxes_are_refused_at_each_boundary() {
    for ty in ["any", "any?"] {
        let reason = format!(" of `{ty}`");
        let source = format!(
            "module m\n\
             fn taken(x: {ty}) -> i64 {{ when {{ return 1 }} }}\n\
             fn given(x: i64) -> {ty} {{ when {{ return x }} }}\n\
             fn source() -> {ty} {{ yield 1us: 1 }}\n\
             const fn seen(x: i64, p: {ty}) -> i64 => x\n\
             fn plain(x: i64) -> i64 => x\n\
             test input {{ assert eval taken(x: [1]) == [1] }}\n\
             test output {{ assert eval given(x: [1]) == [1] }}\n\
             test yielded {{ assert eval source() == [1us: 1] }}\n\
             test lifted {{ assert eval seen(x: [1], p: [1]) == [1] }}\n\
             test other {{ assert eval plain(x: [1]) == [1] }}\n"
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        for test in ["input", "output", "yielded", "lifted"] {
            assert!(
                emitted
                    .blocked(test)
                    .is_some_and(|message| message.contains(&reason)),
                "{ty} {test}: {:?}",
                emitted.reported
            );
        }
        assert_eq!(emitted.blocked("other"), None);

        let source =
            format!("application m\nfn entry() -> {ty} {{ yield 1us: 1 }}\neval entry()\n");
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert!(
            emitted.output.applications[0]
                .blocked
                .as_ref()
                .is_some_and(|report| report.message.contains(&reason)),
            "{ty}: {:?}",
            emitted.reported
        );
    }
}

/// FN-14, RED-5, TYPE-8, TYPE-14 (#2082): an ordered fold holds a captured
/// box as the configuration it is. A captured connection of one is refused at
/// the callback, in a graph that has no such input of its own.
#[test]
fn an_ordered_fold_captures_a_box_as_configuration() {
    for (ty, held) in [
        ("any", "::hglrt::any"),
        ("any?", "::std::optional<::hglrt::any>"),
    ] {
        let weigh =
            format!("const fn weigh(acc: i64, member: i64, p: {ty}) -> i64 => acc + member\n");
        let callback = "fn(acc: i64, member: i64) => weigh(acc, member, p)";
        let unit = module(&format!(
            "module m\n{weigh}\
             fn fold(xs: list<i64>, const p: {ty}) -> i64 => reduce({callback}, xs, 0)\n"
        ));
        assert!(
            unit.contains(&format!("::hglrt::captures<{held}>")),
            "{unit}"
        );
        let source = format!(
            "module m\n{weigh}\
             fn made(x: i64) -> {ty} {{ when {{ return x }} }}\n\
             fn fold(xs: list<i64>, x: i64) -> i64 {{\n    \
             let p = made(x)\n    \
             return reduce({callback}, xs, 0)\n}}\n"
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        let refusal = format!(
            "{} the hgraph target does not write a temporal value of `{ty}` yet",
            place_of(&source, callback)
        );
        assert!(
            emitted.reported.contains(&refusal),
            "{refusal}\n{:?}",
            emitted.reported
        );
    }
}

/// Where `part` first begins in `source`, the file `m.hgl`, as
/// `file:line:column`. Both are ASCII.
fn place_of(source: &str, part: &str) -> String {
    let before = &source[..source.find(part).expect("the part is written")];
    let line = before.matches('\n').count() + 1;
    let column = before.len() - before.rfind('\n').map_or(0, |end| end + 1) + 1;
    format!("m.hgl:{line}:{column}")
}

/// TYPE-8, TYPE-14, GEN-5k, UNIT-8 (#2082): the default of an `any` that a
/// call leaves out is boxed whole. A graph, an eval and an application are
/// each a program of its own, whose one call of `g` is given the box.
#[test]
fn an_omitted_default_is_boxed_whole() {
    const BLOCK: &str = "::hglrt::constant_value<::hglrt::any>([&]() -> ::hglrt::any { return ";
    let node = "fn g(x: i64, const n: any = NONE) -> i64 { when { return x } }\n";
    let graph = format!("module m\n{node}fn wired(x: i64) -> i64 => g(x)\n");
    let eval = format!("module m\n{node}test t {{ assert eval g(x: [1]) == [1] }}\n");
    let application =
        "application m\nfn g(const n: any = NONE) -> i64 { yield 1s: 1 }\neval g()\n".to_string();
    // What the call gives before the default: the wiring, and `x` if it has one.
    for (path, source, before) in [
        ("graph", graph, 2),
        ("eval", eval, 2),
        ("application", application, 1),
    ] {
        let source = source.replacen("m\n", "m\nconst NONE: i64? = null\n", 1);
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.reported, Vec::<String>::new(), "{path}");
        let mut calls = 0;
        for file in &emitted.output.files {
            for call in file.text.split("::w_::g_hgl(wiring_").skip(1) {
                calls += 1;
                let given = call
                    .splitn(before + 1, ", ")
                    .nth(before)
                    .unwrap_or_default();
                // EXPR-2: a default held first is given by its name.
                let name = given.split([')', ',']).next().unwrap_or_default();
                let operand = if name.starts_with("argument_") {
                    let held = format!("const ::hglrt::any {name} = ");
                    file.text.split(&held).nth(1).unwrap_or_default()
                } else {
                    given
                };
                // FN-1: a constant argument is evaluated in one block, which
                // gives the box itself.
                let operand = operand.strip_prefix(BLOCK).unwrap_or(operand);
                assert!(
                    operand.starts_with("::hglrt::any::box_nullable(::hgl::m_hgl::m_::NONE_hgl())"),
                    "{path}: {given}\n{}",
                    file.text
                );
            }
        }
        assert_eq!(calls, 1, "{path}");
    }
}

/// TYPE-8, TYPE-14, EXPR-5, EXPR-20, GEN-5, RUN-6, UNIT-8 (#2082): the
/// analyser refuses a box where a concrete configuration, a packed `bool` or a
/// bound of the run is expected, and a `null` where an `any` is. Each program
/// is accepted with a value of the type its place expects.
#[test]
fn boundaries_reject_boxes_during_analysis() {
    const MISMATCH: &str = "type/type.mismatch EXPR-5";
    const NULL: &str = "type/type.mismatch TYPE-14";
    const NO_CANDIDATE: &str = "operator/operator.no_candidate GEN-5";
    // `@` stands before the place reported, and `VALUE` for what is given.
    for (text, bad, good, finding) in [
        (
            "module m\nfn f(x: bool, y: bool, const p: any) -> bool => @VALUE && x && y\n",
            "p",
            "x",
            MISMATCH,
        ),
        (
            "module m\nfn f(x: bool, y: bool, const p: any) -> bool => x && y && @VALUE\n",
            "p",
            "x",
            MISMATCH,
        ),
        (
            "module m\nfn f(x: bool, y: bool, const p: any) -> bool => @all_(VALUE, x, y)\n",
            "p",
            "x",
            NO_CANDIDATE,
        ),
        (
            "module m\nfn g(x: i64, const n: i64) -> i64 => x\n\
             test t { assert eval g(x: [1], n: @VALUE) == [1] }\n",
            "boxed()",
            "1",
            MISMATCH,
        ),
        (
            "module m\nfn g(x: i64, const n: any) -> i64 => x\n\
             test t { assert eval g(x: [1], n: @VALUE) == [1] }\n",
            "null",
            "1",
            NULL,
        ),
        (
            "module m\nfn g(x: i64, const n: any = @VALUE) -> i64 => x\n\
             test t { assert eval g(x: [1]) == [1] }\n",
            "null",
            "1",
            NULL,
        ),
        (
            "application m\nfn g(const n: i64) -> i64 { yield 1s: n }\neval g(n: @VALUE)\n",
            "boxed()",
            "1",
            MISMATCH,
        ),
        (
            "application m\nfn g() -> i64 { yield 1s: 1 }\n\
             inject run_config{length: @VALUE}\neval g()\n",
            "boxed()",
            "3s",
            MISMATCH,
        ),
    ] {
        let text = text.replacen("m\n", "m\nconst fn boxed() -> any => 1\n", 1);
        let place = place_of(&text, "@");
        let findings = |value: &str| -> Vec<String> {
            let source = text.replace('@', "").replace("VALUE", value);
            let (sources, _, diagnostics) = read_bundled_program(&[("m.hgl", &source)]);
            (diagnostics.as_slice().iter())
                .filter(|report| report.severity == Severity::Error)
                .map(|report| {
                    let file = sources.file(report.primary.file);
                    format!(
                        "{}:{} {}/{} {}",
                        file.name(),
                        file.line_col(report.primary.span.start),
                        report.category.as_str(),
                        report.code.as_str(),
                        report.rule.unwrap_or_default()
                    )
                })
                .collect()
        };
        assert_eq!(findings(bad), [format!("{place} {finding}")], "{text}");
        assert_eq!(findings(good), Vec::<String>::new(), "{text}");
    }
}
