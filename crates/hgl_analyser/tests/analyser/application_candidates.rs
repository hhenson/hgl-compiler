//! Which candidates a program of several applications selects among
//! (UNIT-14, GEN-5, GEN-6, TST-1; hgl-compiler#2372). UNIT-14: "Its
//! declarations are private: an application exports nothing, and no `use`
//! names one", so each application is a program of its own, made of the
//! modules and that application.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common::{check, check_production};
use hgl_analyser::hir::{Callee, ExprKind, Stmt};

/// No lines.
const NONE: [&str; 0] = [];

/// An operator with no candidate in its module.
const LIB: &str = "module lib\nexport operator o(x: i64) -> i64\n";

/// An application named `name`: `items`, from the second line, and an
/// entry that calls none of them.
fn application(name: &str, items: &str) -> String {
    format!("application {name}\n{items}\nfn g() -> i64 => 1\neval g()\n")
}

/// What `lib`, and applications `p` and `q` with these items, report.
fn found(lib: &str, p: &str, q: &str) -> Vec<String> {
    let (p, q) = (application("p", p), application("q", q));
    check(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &q)]).summary()
}

/// A candidate that multiplies, and a function that calls the operator.
fn times(by: i64) -> String {
    format!(
        "use lib::{{o}}\nimpl const fn o(x: i64) -> i64 => x * {by}\nconst fn f(x: i64) -> i64 => o(x)"
    )
}

/// GEN-5, UNIT-14: equal candidates in two applications are no tie, and
/// each application's call selects its own.
#[test]
fn each_application_selects_its_own_candidate() {
    let (p, q) = (application("p", &times(1)), application("q", &times(7)));
    let checked = check(&[("lib.hgl", LIB), ("p.hgl", &p), ("q.hgl", &q)]);
    assert_eq!(checked.summary(), NONE);
    for name in ["p", "q"] {
        let modules = &checked.program.modules;
        let at = modules.iter().position(|unit| unit.path == name).unwrap();
        let unit = &modules[at];
        let f = unit.declarations.iter().position(|item| item.name == "f");
        let body = unit.bodies[f.unwrap()].as_ref().unwrap();
        let Some(
            Stmt::Return {
                value: Some(call), ..
            }
            | Stmt::Expr(call),
        ) = body.statements.last()
        else {
            panic!("{:?}", body.statements);
        };
        let ExprKind::Call { callee, .. } = &call.kind else {
            panic!("{call:?}");
        };
        assert!(
            matches!(callee, Callee::Candidate { module, .. } if *module == at),
            "{name}: {callee:?}"
        );
    }
}

/// GEN-5: a module's function selects for each application that sees it.
#[test]
fn a_modules_function_selects_for_each_application() {
    let lib =
        format!("{LIB}export const fn h(x: i64) -> i64 => o(x)\nfn w(x: i64) -> i64 => o(x)\n");
    assert_eq!(found(&lib, &times(1), &times(7)), NONE);
}

/// GEN-5, GEN-6: two candidates of one application still tie.
#[test]
fn candidates_of_one_application_tie() {
    let twice = "use lib::{o}\nimpl const fn o(x: i64) -> i64 => x\nimpl const fn o(x: i64) -> i64 => x + 1\nconst fn f(x: i64) -> i64 => o(x)";
    let expected = |file: &str| {
        [
            format!("{file}:3:15 warning/operator.candidates_tie GEN-6"),
            format!("{file}:4:15 warning/operator.candidates_tie GEN-6"),
            format!("{file}:5:30 operator/operator.ambiguous GEN-5"),
        ]
    };
    // Whichever application comes first.
    assert_eq!(found(LIB, &times(1), twice), expected("q.hgl"));
    assert_eq!(found(LIB, twice, &times(1)), expected("p.hgl"));
}

/// UNIT-14, GEN-7: a module's body is judged as each application sees it,
/// whichever comes first and whether or not its run reaches the body.
#[test]
fn a_modules_body_is_judged_for_each_application() {
    let lib = format!("{LIB}export const fn h(x: i64) -> i64 => o(x)\n");
    let missing = ["lib.hgl:3:37 operator/operator.no_candidate GEN-5"];
    assert_eq!(found(&lib, &times(1), ""), missing);
    assert_eq!(found(&lib, "", &times(1)), missing);
    // A run that reaches it has the one report, at its call (ERR-9).
    assert_eq!(
        found(
            &lib,
            &times(1),
            "use lib::{h}\nconst fn f(x: i64) -> i64 => h(x)"
        ),
        ["q.hgl:3:30 operator/operator.no_candidate GEN-5"]
    );
}

/// UNIT-14, GEN-7: a generic function of a module is judged where it is
/// declared as each application sees it, whether or not a call makes an
/// instance of it: `o(1)` names no `T` (#2514).
#[test]
fn a_modules_generic_body_is_judged_for_each_application() {
    let lib = format!("{LIB}export const fn h<T>(x: T) -> i64 => o(1)\n");
    let missing = ["lib.hgl:3:38 operator/operator.no_candidate GEN-5"];
    let answered = "use lib::{o}\nimpl const fn o(x: i64) -> i64 => x";
    assert_eq!(found(&lib, answered, "use lib::{o}"), missing);
    assert_eq!(found(&lib, "use lib::{o}", answered), missing);
    assert_eq!(found(&lib, answered, &times(7)), NONE);
}

/// FN-3: a round of the module's own graphs is the module's, as it is
/// released: an application's candidate that a call selects there, whichever
/// application comes first, hides none (#2514).
#[test]
fn an_applications_candidate_hides_no_round_of_the_module() {
    let lib = "module lib\nexport operator o<T>(x: T) -> i64\n\
               impl fn o<T>(x: T) -> i64 => w(1)\nfn w(x: i64) -> i64 => o(x)\n";
    let own = "use lib::{o}\nimpl fn o(x: i64) -> i64 => x";
    let round = ["lib.hgl:3:30 type/graph.recursive FN-3"];
    assert_eq!(found(lib, own, "use lib::{o}"), round);
    assert_eq!(found(lib, "use lib::{o}", own), round);
}

/// GEN-6: an option may differ in kind between two applications.
#[test]
fn option_kinds_are_held_within_one_application() {
    let lib = "module lib\nexport operator pick<T>(value: T) -> i64\n";
    let used = |items: &str| format!("use lib::{{pick}}\n{items}");
    let generic = "impl const fn pick<const n: i64>(value: list<i64, n>) -> i64 => n";
    let option = "impl const fn pick{n: i64 = 2}(value: i64) -> i64 => value + n";
    assert_eq!(found(lib, &used(generic), &used(option)), NONE);
    let both = found(lib, &used(&format!("{generic}\n{option}")), "");
    assert_eq!(both, ["p.hgl:4:20 operator/impl.option_kind GEN-6"]);
}

/// UNIT-13, UNIT-14, GEN-5: the call through via determines a signature
/// before either application's run is lowered. Input order is immaterial.
#[test]
fn a_modules_list_size_belongs_to_each_application() {
    let lib = format!(
        "{LIB}const fn via(x: i64) -> i64 => o(x)\nconst base: i64 = via(3)\nexport const fn first_item(xs: list<i64, base>) -> i64 => xs[0]\n"
    );
    let caller = |name: &str, by: i64, size: usize| {
        let items = vec!["1"; size].join(", ");
        format!(
            "application {name}\nuse lib::{{o, first_item}}\nimpl const fn o(x: i64) -> i64 => x * {by}\nfn g() -> i64 => first_item([{items}])\neval g()\n"
        )
    };
    let (p, q) = (caller("p", 1, 3), caller("q", 7, 21));
    let checked = check(&[("q.hgl", &q), ("lib.hgl", &lib), ("p.hgl", &p)]);
    assert_eq!(checked.summary(), NONE);
    check_sizes(&checked.program, "first_item", [3, 21]);
    // TYPE-10: the first application's size must still fail in the second.
    let wrong = caller("q", 7, 3);
    let rejected = check(&[("p.hgl", &p), ("lib.hgl", &lib), ("q.hgl", &wrong)]);
    let reports = rejected.summary();
    assert!(
        !reports.is_empty() && reports.iter().all(|line| line.starts_with("q.hgl:")),
        "{reports:?}"
    );
}

/// UNIT-8, UNIT-14, TYPE-5: either default alone requires its own view.
#[test]
fn defaults_select_for_each_application() {
    for item in [
        "export const fn h(x: i64 = o(4)) -> i64 => x",
        "export struct S { b: i64 = o(5) }",
    ] {
        let lib = format!("{LIB}{item}\n");
        let (p, q) = (application("p", &times(7)), application("q", &times(1)));
        let checked = check(&[("lib.hgl", &lib), ("p.hgl", &p), ("q.hgl", &q)]);
        assert_eq!(checked.summary(), NONE);
        assert_eq!(checked.program.application_views.len(), 2);
    }
}

/// The same operator with a candidate for a module's own type leaves the
/// module's and core's own values as they are.
#[test]
fn an_unrelated_candidate_changes_no_value() {
    let lib = "module lib\nexport struct Price {\n    v: i64\n}\nexport const fn twice(x: i64, by: i64 = 1 + 1) -> i64 => x * by\nexport const two: i64 = 1 + 1\n";
    let sum = "use lib::{Price, twice, two}\nimpl const fn add_(lhs: Price, rhs: Price) -> Price => Price(v: lhs.v + rhs.v)\nconst fn f() -> i64 => (Price(v: 1) + Price(v: 2)).v + twice(two)";
    assert_eq!(found(lib, sum, sum), NONE);
}

/// TST-1, UNIT-14: a module's tests see no application's candidate.
#[test]
fn a_modules_tests_see_no_applications_candidate() {
    let lib = format!(
        "{LIB}test own {{\n    impl const fn o(x: i64) -> i64 => x\n    assert o(1) == 1\n}}\n"
    );
    let p = application("p", &times(3));
    assert_eq!(check(&[("lib.hgl", &lib), ("p.hgl", &p)]).summary(), NONE);
    let lib = format!("{LIB}test none {{\n    assert o(1) == 3\n}}\n");
    assert_eq!(
        check(&[("lib.hgl", &lib), ("p.hgl", &p)]).summary(),
        ["lib.hgl:4:12 operator/operator.no_candidate GEN-5"]
    );
}

/// The module whose candidate the constant `base` of `lib` selects, in each
/// of the programs that are read apart.
fn selected(program: &hgl_analyser::Program) -> Vec<&str> {
    let views = program.application_views.iter();
    views
        .map(|view| {
            let unit = view.module("lib").unwrap();
            let base = unit.constants[unit.scope["base"][0]].as_ref().unwrap();
            let ExprKind::Call {
                callee: Callee::Candidate { module, .. },
                ..
            } = &base.value.kind
            else {
                panic!("{:?}", base.value);
            };
            view.modules[*module].path.as_str()
        })
        .collect()
}

/// UNIT-14, UNIT-13, GEN-5: a module's tests read its constant with the
/// module's own candidate, whether the program has one application or two,
/// and each application reads it with its own (#5296).
#[test]
fn a_modules_tests_read_its_constants_without_an_application() {
    let lib = "module lib
export operator o<T>(x: T) -> T
impl const fn o<T>(x: T) -> T => x
const base: i64 = o(3)
test own { assert base == 3 }
";
    let (p, q) = (
        application("p", &times(2)),
        application(
            "q",
            &format!("{}\ntest mine {{ assert f(3) == 21 }}", times(7)),
        ),
    );
    let tests = |program: &hgl_analyser::Program| -> Vec<Vec<String>> {
        let views = program.application_views.iter();
        views
            .map(|view| {
                let units = view.modules.iter();
                units
                    .flat_map(|unit| unit.tests.iter().map(|test| test.name.clone()))
                    .collect()
            })
            .collect()
    };
    let one = check(&[("lib.hgl", lib), ("p.hgl", &p)]);
    assert_eq!(one.summary(), NONE);
    assert_eq!(selected(&one.program), ["lib", "p"]);
    assert_eq!(tests(&one.program), [vec!["own"], vec![]]);
    for files in [
        [("lib.hgl", lib), ("p.hgl", &*p), ("q.hgl", &*q)],
        [("q.hgl", &*q), ("p.hgl", &*p), ("lib.hgl", lib)],
    ] {
        let two = check(&files);
        assert_eq!(two.summary(), NONE);
        assert_eq!(selected(&two.program), ["lib", "p", "q"]);
        assert_eq!(tests(&two.program), [vec!["own"], vec![], vec!["mine"]]);
    }
}

/// UNIT-14, TST-1: where the first application selects as the modules alone
/// do, the modules' tests are read with it, and not with the second one.
#[test]
fn a_modules_tests_are_not_read_with_a_later_application() {
    let lib = "module lib
export operator o<T>(x: T) -> T
impl const fn o<T>(x: T) -> T => x
const base: i64 = o(3)
test own { assert base == 3 }
";
    let (p, q) = (application("p", ""), application("q", &times(7)));
    let checked = check(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &q)]);
    assert_eq!(checked.summary(), NONE);
    assert_eq!(selected(&checked.program), ["lib", "q"]);
    let tests = |view: usize| {
        let lib = checked.program.application_views[view].module("lib");
        lib.unwrap().tests.len()
    };
    assert_eq!([tests(0), tests(1)], [1, 0]);
}

/// A module that leaves `hook` to the applications, with this test, another
/// module, and an application that implements it.
fn hooked(test: &str) -> [(&'static str, String); 3] {
    let lib = format!(
        "module lib
export operator o<T>(x: T) -> T
impl const fn o<T>(x: T) -> T => x
export operator hook(x: i64) -> i64
export const base: i64 = o(3)
const scaled: i64 = hook(2)
export const fn h(x: i64) -> i64 => hook(x)
struct Money {{ v: i64 }}
impl const fn add_(lhs: Money, rhs: Money) -> Money => Money(v: hook(lhs.v + rhs.v))
const fn f(x: i64 = hook(2)) -> i64 => x
struct Held {{ v: i64 = hook(2) }}
test own {{ {test} }}
"
    );
    let other = "module other\nuse lib::{h, base}\nexport const fn k(x: i64) -> i64 => h(x)\ntest own { assert base == 3 }\n";
    let p = application(
        "p",
        "use lib::{o, hook}\nimpl const fn o(x: i64) -> i64 => x * 2\nimpl const fn hook(x: i64) -> i64 => x",
    );
    [("lib.hgl", lib), ("other.hgl", other.into()), ("p.hgl", p)]
}

/// The files of [`hooked`], as a check takes them.
fn named<'a>(files: &'a [(&'static str, String); 3]) -> [(&'a str, &'a str); 3] {
    files.each_ref().map(|(name, text)| (*name, text.as_str()))
}

/// UNIT-14, GEN-5: an operator that a module leaves to the applications has
/// no candidate for the module's tests. That is an error of a constant that
/// a test reads, and none of what no test reaches, in any module.
#[test]
fn a_modules_tests_need_a_candidate_only_for_what_they_reach() {
    let unreached = check(&named(&hooked("assert base == 3")));
    assert_eq!(unreached.summary(), NONE);
    assert_eq!(unreached.program.application_views.len(), 2);
    assert_eq!(
        check(&named(&hooked("assert scaled == 2"))).summary(),
        ["lib.hgl:6:21 operator/operator.no_candidate GEN-5"]
    );
}

/// GEN-5, UNIT-8, TYPE-5: a test needs the candidate that a symbol selects,
/// and a default that its call leaves out, and no other.
#[test]
fn a_modules_tests_need_what_they_select_and_leave_out() {
    for given in ["f(base) == 3", "Held(v: base).v == 3"] {
        let checked = check(&named(&hooked(&format!("assert {given}"))));
        assert_eq!(checked.summary(), NONE, "{given}");
    }
    for left_out in [
        "f() == 2",
        "Held().v == 2",
        "(Money(v: 1) + Money(v: 2)).v == 3",
    ] {
        let found = check(&named(&hooked(&format!("assert {left_out}")))).summary();
        assert!(
            !found.is_empty()
                && (found.iter())
                    .all(|line| line.ends_with("operator/operator.no_candidate GEN-5")),
            "{left_out}: {found:?}"
        );
    }
}

/// TST-1, UNIT-14: a production build judges the modules' tests without an
/// application too, and keeps no program of them.
#[test]
fn a_production_build_judges_the_modules_tests_alone() {
    let clean = check_production(&named(&hooked("assert base == 3")));
    assert_eq!(clean.summary(), NONE);
    assert_eq!(clean.program.application_views.len(), 0);
    assert_eq!(
        check_production(&named(&hooked("assert scaled == 2"))).summary(),
        ["lib.hgl:6:21 operator/operator.no_candidate GEN-5"]
    );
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

/// TIME-12, UNIT-14: a module's test and an application give one key one type,
/// also where they are read apart, whichever application it is.
#[test]
fn a_modules_test_and_an_application_give_a_key_one_type() {
    let lib = "module lib
export operator o<T>(x: T) -> T
impl const fn o<T>(x: T) -> T => x
const base: i64 = o(3)
fn save(const key: str) {
    inject global_state
    put(global_state, key, 7)
}
test own {
    assert base == 3
    eval save(key: \"k\")
}
";
    let keeping = |name: &str, value: &str| {
        application(
            name,
            &format!(
                "use lib::{{o}}\nimpl const fn o(x: i64) -> i64 => x * 2\nfn keep() {{\n    inject global_state\n    put(global_state, \"k\", {value})\n}}"
            ),
        )
    };
    let (same, other) = (keeping("p", "7"), keeping("p", "\"text\""));
    let found = |files: &[(&str, &str)]| check(files).summary();
    assert_eq!(found(&[("lib.hgl", lib), ("p.hgl", &same)]), NONE);
    assert_eq!(
        found(&[("lib.hgl", lib), ("p.hgl", &other)]),
        ["p.hgl:6:5 injectable/store.key_type TIME-12"]
    );
    // The tests are read with `p` here, which selects as the modules do.
    let (p, q) = (application("p", ""), keeping("q", "\"text\""));
    assert_eq!(
        found(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &q)]),
        ["q.hgl:6:5 injectable/store.key_type TIME-12"]
    );
}

/// TIME-12, UNIT-13, UNIT-14: a constant can set the type of a key. A test and
/// an application are compared by the types that each has in its own reading.
#[test]
fn a_key_is_compared_by_the_types_of_each_reading() {
    let inject = "    inject global_state\n";
    let put = "    put(global_state";
    let list = |size: usize| {
        let items = vec!["1"; size].join(", ");
        format!("    let xs: list<i64, {size}> = [{items}]\n")
    };
    // The module puts a list of `base` items, and its test one of seven.
    let lib = format!(
        "module lib\nconst seed: i64 = 3\nexport operator o(x: i64? = seed) -> i64\nconst base: i64 = o()\nfn keep(const xs: list<i64, base>) {{\n{inject}{put}, \"k\", xs)\n}}\nfn seven(const key: str) {{\n{inject}{}{put}, key, xs)\n}}\ntest own {{ eval seven(key: \"k\") }}\n",
        list(7)
    );
    let giving = |name: &str, size: usize| {
        application(
            name,
            &format!(
                "use lib::{{o}}\nimpl const fn o(x: i64?) -> i64 => if x == null {{ 1 }} else {{ {size} }}"
            ),
        )
    };
    let found = |sizes: [usize; 2]| {
        let (p, q) = (giving("p", sizes[0]), giving("q", sizes[1]));
        check(&[("lib.hgl", &lib), ("p.hgl", &p), ("q.hgl", &q)]).summary()
    };
    assert_eq!(found([7, 7]), NONE);
    let later = ["lib.hgl:12:5 injectable/store.key_type TIME-12"];
    assert_eq!(found([7, 9]), later);
    assert_eq!(found([9, 7]), later);

    // The test puts the three items that `base` says without an application,
    // where `p` has 6. No candidate is generic, and that of `p` is the more
    // exact one, so the size is known in both readings (TYPE-10).
    let lib = format!(
        "module lib\nexport operator o<T>(x: T) -> i64\nimpl const fn o(x: i64?) -> i64 => 3\nconst base: i64 = o(3)\nfn fill(const key: str, const xs: list<i64, base>) {{\n{inject}{put}, key, xs)\n}}\ntest own {{\n    assert base == 3\n    eval fill(key: \"k\", xs: [1, 2, 3])\n}}\n"
    );
    let holding = |size: usize| {
        let p = application(
            "p",
            &format!(
                "use lib::{{o}}\nimpl const fn o(x: i64) -> i64 => x * 2\nfn own() {{\n{inject}{}{put}, \"k\", xs)\n}}",
                list(size)
            ),
        );
        check(&[("lib.hgl", &lib), ("p.hgl", &p)])
    };
    let same = holding(3);
    assert_eq!(same.summary(), NONE, "{}", same.report);
    let other = holding(6);
    assert_eq!(
        other.summary(),
        ["p.hgl:7:5 injectable/store.key_type TIME-12"],
        "{}",
        other.report
    );
}

/// TYPE-18, UNIT-13: a test that asks for the type of a constant does not
/// evaluate it. Its value in error is left out of the tests' program.
#[test]
fn a_modules_test_asks_for_a_type_without_the_value() {
    let files = hooked("assert type(scaled) == type(2)\n    assert base == 3");
    let checked = check(&named(&files));
    assert_eq!(checked.summary(), NONE);
    let lib = checked.program.application_views[0].module("lib").unwrap();
    assert!(lib.constants[lib.scope["scaled"][0]].is_none());
}

/// GEN-6g, UNIT-13, TYPE-10: a nullable implementation inherits the
/// operator's default in the operator's module before falling back to null.
#[test]
fn an_inherited_argument_sets_the_list_size() {
    let lib = "module lib\nconst seed: i64 = 3\nexport operator o(x: i64? = seed) -> i64\nconst base: i64 = o()\nexport const fn head_of(xs: list<i64, base>) -> i64 => xs[0]\n";
    let candidate = |n| {
        format!(
            "use lib::{{o}}\nimpl const fn o(x: i64?) -> i64 => if x == null {{ 1 }} else {{ {n} }}"
        )
    };
    let (p, q) = (
        application("p", &candidate(7)),
        application("q", &candidate(9)),
    );
    let checked = check(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &q)]);
    assert_eq!(checked.summary(), NONE);
    check_sizes(&checked.program, "head_of", [7, 9]);
}

/// GEN-4, GEN-6a, GEN-6g, UNIT-13: an operator call names the public
/// input and supplies an option. The other option is inherited by name
/// or overridden by the application's candidate.
#[test]
fn a_configured_operator_sets_the_list_size() {
    let lib = "module lib
const seed: i64 = 3
export operator o{by: i64 = seed, offset: i64 = 0}(x: i64) -> i64
const base: i64 = o{offset: 1}(x: 2)
export const fn head_of(xs: list<i64, base>) -> i64 => xs[0]
";
    let candidate = |name, default: &str| {
        application(
            name,
            &format!(
                "use lib::{{o}}\nimpl const fn o{{offset: i64, by: i64{default}}}(v: i64) -> i64 => v * by + offset"
            ),
        )
    };
    let (p, q) = (candidate("p", ""), candidate("q", " = 4"));
    let checked = check(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &q)]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    check_sizes(&checked.program, "head_of", [7, 9]);
}

/// TYPE-10: inspect the first parameter of each application's signature.
fn check_sizes(program: &hgl_analyser::Program, name: &str, sizes: [i64; 2]) {
    use hgl_analyser::{ConstantValue, Detail, Type};

    assert_eq!(program.application_views.len(), sizes.len());
    for (view, expected) in program.application_views.iter().zip(sizes) {
        let unit = view.module("lib").unwrap();
        let Detail::Callable(signature) = &unit.details[unit.scope[name][0]] else {
            panic!("expected a function");
        };
        let Type::List {
            size: Some(size), ..
        } = &signature.parameters[0].ty
        else {
            panic!("expected a fixed list");
        };
        assert!(matches!(size.value, ConstantValue::Int(n) if n == expected));
    }
}
