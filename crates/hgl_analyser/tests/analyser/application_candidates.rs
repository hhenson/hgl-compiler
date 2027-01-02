//! An application's file declares no candidate and nothing that one implements
//! (UNIT-14, UNIT-16, UNIT-17), so no application changes what a module is, and
//! a constant of a module has one value, in its tests too (UNIT-13, TST-1;
//! hgl-compiler#5575).
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common::{check, check_production, module};

/// No lines.
const NONE: [&str; 0] = [];

/// An application named `name`: `items`, from the second line, and an
/// entry that calls none of them.
fn application(name: &str, items: &str) -> String {
    format!("application {name}\n{items}\nfn g() -> i64 => 1\neval g()\n")
}

/// What an application `p` with these items reports.
fn found(items: &str) -> Vec<String> {
    check(&[("p.hgl", &application("p", items))]).summary()
}

/// UNIT-14, UNIT-16: a candidate rejects at its name, whatever it implements,
/// and "before every other fault of the candidate": one that names no operator,
/// does not fit it or implements a closed one has this report alone.
#[test]
fn an_application_declares_no_candidate() {
    for (item, column) in [
        ("impl const fn len(container: i64) -> i64 => 2", 15),
        ("impl fn len(container: i64) -> i64 => container", 9),
        ("native impl const fn len(container: i64) -> i64", 22),
        ("impl const fn nothing(x: i64) -> i64 => x", 15),
        ("impl const fn len(a: i64, b: str) -> str => b", 15),
        ("impl const fn eq_(lhs: i64, rhs: i64) -> bool => true", 15),
    ] {
        let line = format!("p.hgl:2:{column} operator/application.implementation UNIT-16");
        assert_eq!(found(item), [line], "{item}");
    }
    let in_test =
        "test own {\n    impl const fn len(container: i64) -> i64 => 2\n    assert true\n}";
    assert_eq!(
        found(in_test),
        ["p.hgl:3:19 operator/application.implementation UNIT-16"]
    );
}

/// UNIT-16: the same for a dispatch and a mesh of a module, and the report says
/// what to do instead (UNIT-14).
#[test]
fn an_application_implements_no_dispatch_or_mesh() {
    let lib = "module lib\nexport abstract struct Item {}\nexport struct Coin : Item {}\nexport dispatch fee(what: atomic<Item>) -> i64 => 1\nexport mesh price(id: str) -> result<i64, error>\nimpl fn price(id: str) -> result<i64, error> => ok(1)\n";
    let items = "use lib::{Coin, fee, price}\nimpl fn fee(what: atomic<Coin>) -> i64 => 2\nimpl fn price(id: str) -> result<i64, error> => ok(2)";
    let checked = check(&[("lib.hgl", lib), ("p.hgl", &application("p", items))]);
    assert_eq!(
        checked.summary(),
        [
            "p.hgl:3:9 operator/application.implementation UNIT-16",
            "p.hgl:4:9 operator/application.implementation UNIT-16",
        ]
    );
    assert!(
        checked.report.contains("a setting of the entry"),
        "{}",
        checked.report
    );
}

/// UNIT-17: an application declares no operator, dispatch or mesh, in a test
/// there too.
#[test]
fn an_application_declares_nothing_to_implement() {
    let items = "abstract struct Item {}\noperator rate(year: i64) -> f64\ndispatch worth(what: atomic<Item>) -> i64 => 1\nmesh price(id: str) -> result<i64, error>\ntest own {\n    operator kept(x: i64) -> i64\n    assert true\n}";
    assert_eq!(
        found(items),
        [
            "p.hgl:3:10 operator/application.operator UNIT-17",
            "p.hgl:4:10 operator/application.operator UNIT-17",
            "p.hgl:5:6 operator/application.operator UNIT-17",
            "p.hgl:7:14 operator/application.operator UNIT-17",
        ]
    );
}

/// What a module and its tests report beside an application that declares
/// `candidate`, in either order: the refusal, and nothing of the module.
fn only_refused(lib: &str, candidate: &str) {
    assert_eq!(check(&[("m.hgl", lib)]).summary(), NONE, "{lib}");
    let p = application("p", &format!("use m::{{o, Pair}}\n{candidate}"));
    for files in [
        [("m.hgl", lib), ("p.hgl", &*p)],
        [("p.hgl", &*p), ("m.hgl", lib)],
    ] {
        let refused = ["p.hgl:3:15 operator/application.implementation UNIT-16"];
        assert_eq!(check(&files).summary(), refused, "{lib}");
        assert_eq!(check_production(&files).summary(), refused, "{lib}");
    }
}

/// A module with an operator, whose one candidate the reader of constants
/// follows, and a struct; and a candidate of it for an application.
const HEAD: &str = "module m
export operator o<T>(x: T) -> i64
impl const fn o(x: i64?) -> i64 => 3
export struct Pair {
    a: i64
    b: i64
}
";
const DOUBLES: &str = "impl const fn o(x: i64) -> i64 => x * 2";

/// UNIT-13, UNIT-14: no application changes a constant of a module, which a
/// size reads.
#[test]
fn an_application_changes_no_constant() {
    let body = "const base: i64 = o(3)\nconst fn first(xs: list<i64, base>) -> i64 => xs[0]\ntest own { assert first([7, 8, 9]) == 7 }\n";
    only_refused(&format!("{HEAD}{body}"), DOUBLES);
}

/// GEN-2d, UNIT-14: nor the default of a struct's generic parameter.
#[test]
fn an_application_changes_no_struct_default() {
    let body = "struct G<const n: i64 = o(7)> { v: i64 }\nconst fn bare(x: G) -> G<3> => x\ntest own { assert bare(G(v: 1)).v == 1 }\n";
    only_refused(&format!("{HEAD}{body}"), DOUBLES);
}

/// SVC-11, UNIT-14: nor what a test's `bind` reads of a constant.
#[test]
fn an_application_changes_no_bind_of_a_test() {
    let body = "const base: i64 = o(3)\nfeed fee() -> i64\nadaptor desk{rate: i64} serves fee { fee = rate }\ntest own {\n    bind desk{rate: base}\n    assert eval fee() == [3]\n}\n";
    only_refused(&format!("{HEAD}{body}"), DOUBLES);
}

/// OPS-2, UNIT-14: nor a comparison of two struct constants in a type.
#[test]
fn an_application_changes_no_comparison_in_a_type() {
    let body = "struct Flag<const same: bool> { v: i64 }\nconst X: Pair = Pair(a: 1, b: 2)\nconst Y: Pair = Pair(a: 1, b: 9)\nconst fn ask(f: Flag<(X == Y)>) -> Flag<false> => f\ntest own { assert ask(Flag<false>(v: 1)).v == 1 }\n";
    only_refused(
        &format!("{HEAD}{body}"),
        "impl const fn compare_(l: Pair, r: Pair) -> CmpResult => l.a <=> r.a",
    );
}

/// GEN-13: a default whose instances have no end is reported, and nothing
/// follows it again for an application.
#[test]
fn an_endless_default_ends_beside_an_application() {
    let lib = "module m\nexport operator o<T>(x: T) -> i64\nimpl const fn o<T>(x: T) -> i64 => 3\nconst fn climb<const N: i64>(x: i64) -> i64 =>\n    if x <= 0 { N } else { climb<N + 1>(x - 1) }\nconst fn f(a: i64 = climb<0>(3), b: i64 = o(3)) -> i64 => a + b\ntest own { assert f() == 6 }\n";
    let alone = check(&[("m.hgl", lib)]).summary();
    assert!(
        alone
            .iter()
            .any(|line| line.contains("generic.instance_limit")),
        "{alone:?}"
    );
    let p = application("p", "use m::{o}\nimpl const fn o(x: i64) -> i64 => x * 2");
    let mut beside = check(&[("m.hgl", lib), ("p.hgl", &p)]).summary();
    beside.retain(|line| line != "p.hgl:3:15 operator/application.implementation UNIT-16");
    assert_eq!(beside, alone);
}

/// UNIT-13, TST-1: "No candidate that a test declares changes" a constant.
/// `read`, which reads one that a call gives, is 3 in the test that declares a
/// candidate too, as the size of a list shows (TYPE-10).
fn keeps_its_value(read: &str) {
    let text = |size: usize| {
        let items = vec!["7"; size].join(", ");
        format!(
            "operator pick<T>(x: T) -> i64
impl const fn pick(x: i64?) -> i64 => 3
struct Held {{
    v: i64
}}
const K: i64 = pick(1)
const AGAIN: i64 = K
const PARTS: tuple<i64, i64> = (pick(1), 0)
const HELD: Held = Held(v: pick(1))
const fn first(xs: list<i64, 3>) -> i64 => xs[0]
const fn inside() -> i64 {{
    let xs: list<i64, {read}> = [7, 7, 7]
    return first(xs)
}}
test own {{
    impl const fn pick(x: i64) -> i64 => 1
    const COPY: i64 = {read}
    let xs: list<i64, {read}> = [{items}]
    let ys: list<i64, COPY> = [{items}]
    assert inside() == 7
    assert xs[0] == ys[0]
}}
"
        )
    };
    let checked = module(&text(3));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // The size that the test's own candidate would give.
    assert!(!module(&text(1)).summary().is_empty(), "{read}");
}

#[test]
fn a_tests_candidate_changes_no_constant() {
    keeps_its_value("K");
}

#[test]
fn a_tests_candidate_changes_no_constant_that_names_another() {
    keeps_its_value("AGAIN");
}

#[test]
fn a_tests_candidate_changes_no_entry_of_a_constant() {
    keeps_its_value("PARTS[0]");
}

#[test]
fn a_tests_candidate_changes_no_field_of_a_constant() {
    keeps_its_value("HELD.v");
}

/// An application with a function that puts `value` under the key `k`.
fn keeping(name: &str, value: &str) -> String {
    let put = format!("    inject global_state\n    put(global_state, \"k\", {value})");
    application(name, &format!("fn keep() {{\n{put}\n}}"))
}

/// TIME-12, UNIT-14: each application is a program of its own, so two of them
/// may give one key two types.
#[test]
fn two_applications_give_a_key_their_own_types() {
    let (p, q) = (keeping("p", "7"), keeping("q", "\"text\""));
    let checked = check(&[("p.hgl", &p), ("q.hgl", &q)]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // One application has one type for it.
    let twice = "fn keep() {\n    inject global_state\n    put(global_state, \"k\", 7)\n    put(global_state, \"k\", \"text\")\n}";
    assert_eq!(
        found(twice),
        ["p.hgl:5:5 injectable/store.key_type TIME-12"]
    );
}

/// TIME-12, UNIT-14, GEN-7: an instance of a module's function is a use of the
/// application whose call makes it.
#[test]
fn an_instance_gives_a_key_the_type_of_its_application() {
    let lib = "module lib\nexport fn save<V>(const key: str, const value: V) {\n    inject global_state\n    put(global_state, key, value)\n}\n";
    let saving = |name: &str, calls: &str| {
        application(
            name,
            &format!("use lib::{{save}}\nfn keep() {{\n{calls}\n}}"),
        )
    };
    let text = "    save(key: \"k\", value: \"text\")";
    let number = "    save(key: \"k\", value: 7)";
    let (p, q) = (saving("p", number), saving("q", text));
    let checked = check(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &q)]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let both = saving("q", &format!("{number}\n{text}"));
    assert_eq!(
        check(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &both)]).summary(),
        ["q.hgl:5:5 injectable/store.key_type TIME-12"]
    );
}

/// TIME-12, UNIT-14: what a module or its test puts is compared with each
/// application.
#[test]
fn a_module_and_each_application_give_a_key_one_type() {
    let own =
        "module lib\nfn own() {\n    inject global_state\n    put(global_state, \"k\", 7)\n}\n";
    let in_test = "module lib\nfn save(const key: str) {\n    inject global_state\n    put(global_state, key, 7)\n}\ntest own { eval save(key: \"k\") }\n";
    let (same, other) = (keeping("p", "7"), keeping("q", "\"text\""));
    let last = keeping("r", "true");
    for lib in [own, in_test] {
        let alone = check(&[("lib.hgl", lib), ("p.hgl", &same)]);
        assert_eq!(alone.summary(), NONE, "{}", alone.report);
        let all = check(&[
            ("lib.hgl", lib),
            ("p.hgl", &same),
            ("q.hgl", &other),
            ("r.hgl", &last),
        ]);
        assert_eq!(
            all.summary(),
            [
                "q.hgl:4:5 injectable/store.key_type TIME-12",
                "r.hgl:4:5 injectable/store.key_type TIME-12",
            ],
            "{lib}"
        );
    }
}

/// Checks that `base` of a module with the items `text` is `size`, as the size
/// of a list shows (TYPE-10), and no other number.
fn base_is(text: &str, size: usize) {
    let with = |size: usize| {
        let items = vec!["7"; size].join(", ");
        module(&format!(
            "{text}const fn first(xs: list<i64, base>) -> i64 => xs[0]\ntest own {{ assert first([{items}]) == 7 }}\n"
        ))
    };
    let checked = with(size);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert!(!with(size + 1).summary().is_empty(), "{text}");
}

/// GEN-6g, UNIT-13, TYPE-10: a nullable implementation inherits the operator's
/// default by position, before its implicit null.
#[test]
fn an_inherited_argument_sets_the_list_size() {
    base_is(
        "const seed: i64 = 3\noperator o(x: i64? = seed) -> i64\nimpl const fn o(x: i64?) -> i64 => if x == null { 1 } else { 7 }\nconst base: i64 = o()\n",
        7,
    );
}

/// GEN-4, GEN-6a, GEN-6g, UNIT-13: the call names the public input and gives
/// one option. The other is inherited by name, or has the implementation's own
/// default.
#[test]
fn a_configured_operator_sets_the_list_size() {
    for (default, size) in [("", 7), (" = 4", 9)] {
        base_is(
            &format!(
                "const seed: i64 = 3\noperator o{{by: i64 = seed, offset: i64 = 0}}(x: i64) -> i64\nimpl const fn o{{offset: i64, by: i64{default}}}(v: i64) -> i64 => v * by + offset\nconst base: i64 = o{{offset: 1}}(x: 2)\n"
            ),
            size,
        );
    }
}

/// TST-24, GEN-6: a production build reports the option to which two tests of
/// a module give two kinds, as the tests' view does, and keeps the body of
/// neither candidate (TST-1).
#[test]
fn a_production_build_judges_the_option_kinds_of_tests() {
    let text = "module lib
export operator taste<T>(value: T) -> i64
impl const fn taste<T>(value: T) -> i64 => 0
test generic_option {
    impl const fn taste<const mode: i64 = 3>(value: i64) -> i64 => mode
    assert true
}
test parameter_option {
    impl const fn taste{mode: i64 = 4}(value: i64) -> i64 => mode
    assert true
}
";
    let files = [("lib.hgl", text)];
    let built = check_production(&files);
    assert_eq!(
        built.summary(),
        ["lib.hgl:9:25 operator/impl.option_kind GEN-6"]
    );
    assert_eq!(built.summary(), check(&files).summary());
    // The declarations stay, with no body for a target to write.
    let kept = (built.program.modules.iter()).flat_map(|module| {
        let declared = module.declarations.iter().zip(&module.bodies);
        declared.filter(|(declaration, _)| declaration.test_owner.is_some())
    });
    let kept: Vec<_> = kept.map(|(_, body)| body.is_some()).collect();
    assert_eq!(kept, [false, false]);
}

/// GEN-6, TST-24, UNIT-16: no application beside a module hides that a test's
/// candidate gives an option another kind than an ordinary candidate that
/// nothing calls. An application that declares a candidate has its own refusal
/// beside that report (#5839).
#[test]
fn an_application_hides_no_option_kind_of_a_test() {
    let taste = "module demo.a

export operator taste<T>(value: T) -> i64

impl const fn taste<T>(value: T) -> i64 => 0

impl const fn taste{mode: i64 = 4}(value: str) -> i64 => mode

test generic_option {
    impl const fn taste<const mode: i64 = 3>(value: i64) -> i64 => mode
    assert true
}
";
    let lib = "module lib
export operator o<T>(x: T) -> T
impl const fn o<T>(x: T) -> T => x
const base: i64 = o(3)
test own { assert base == 3 }
";
    let kind = "a.hgl:7:21 operator/impl.option_kind GEN-6";
    let refused = "p.hgl:3:15 operator/application.implementation UNIT-16";
    let calls = "const fn f(x: i64) -> i64 => o(x)";
    let candidate = "impl const fn o(x: i64) -> i64 => x * 2";
    for (items, expected) in [
        (format!("use lib::{{o}}\n{calls}"), vec![kind]),
        (
            format!("use lib::{{o}}\n{candidate}\n{calls}"),
            vec![kind, refused],
        ),
    ] {
        let p = application("p", &items);
        let mut files = [("a.hgl", taste), ("lib.hgl", lib), ("p.hgl", &*p)];
        for _ in 0..2 {
            for checked in [check(&files), check_production(&files)] {
                let mut found = checked.summary();
                found.sort();
                assert_eq!(found, expected, "{}", checked.report);
            }
            files.reverse();
        }
    }
}
