//! The analyser's first pass against the rules it implements: modules,
//! declarations, imports. Each test cites the rule it checks.
//!
//! A program is given as `(file name, text)` pairs. A finding is written
//! `file:line:column category/code rule`.

use crate::common;

use common::{check, check_broken, check_with, span_of};
use hgl_analyser::{DeclarationKind, ImportKind, Role};

/// The names module `path` declares, each with what it is, in the
/// module's own order.
fn declared(checked: &common::Checked, path: &str) -> Vec<String> {
    checked
        .program
        .module(path)
        .expect("the module exists")
        .declarations
        .iter()
        .map(|declaration| {
            format!(
                "{}{}{} {}",
                if declaration.exported { "export " } else { "" },
                if declaration.test_only { "test " } else { "" },
                declaration.kind.describe(),
                declaration.name
            )
        })
        .collect()
}

// ---- Modules and parts ----

/// UNIT-1: "An assembled module has one declaration scope". The files of
/// a module may be given in any order; the unnamed one is first and the
/// parts follow by name.
#[test]
fn files_of_one_module_share_one_scope() {
    let files = [
        ("z.hgl", "module pricing part curves\nfn curve() {}\n"),
        ("a.hgl", "module pricing part bumps\nfn bump() {}\n"),
        ("m.hgl", "module pricing\nfn price() {}\n"),
        ("o.hgl", "module other\nfn curve() {}\n"),
    ];
    let checked = check(&files);
    assert_eq!(checked.summary(), [] as [&str; 0]);

    let paths: Vec<&str> = checked
        .modules()
        .iter()
        .map(|module| module.path.as_str())
        .collect();
    assert_eq!(paths, ["other", "pricing"], "modules are in path order");

    let pricing = checked.program.module("pricing").unwrap();
    let parts: Vec<Option<&str>> = pricing
        .files
        .iter()
        .map(|file| file.part.as_deref())
        .collect();
    assert_eq!(parts, [None, Some("bumps"), Some("curves")]);
    assert_eq!(
        declared(&checked, "pricing"),
        [
            "temporal function price",
            "temporal function bump",
            "temporal function curve"
        ]
    );
    for name in ["price", "bump", "curve"] {
        assert_eq!(pricing.lookup(name).count(), 1, "{name}");
    }
    assert_eq!(pricing.lookup("missing").count(), 0);
    assert!(checked.program.module("pricing.curves").is_none());
}

/// UNIT-1: "at most one unnamed file".
#[test]
fn a_second_unnamed_file_is_rejected() {
    let checked = check(&[
        ("a.hgl", "module pricing\n"),
        ("b.hgl", "module pricing\n"),
        ("c.hgl", "module pricing part curves\n"),
    ]);
    assert_eq!(
        checked.summary(),
        ["b.hgl:1:8 module/module.duplicate_unnamed UNIT-1"]
    );
    assert!(
        checked.report.contains("the other is here"),
        "{}",
        checked.report
    );
}

/// UNIT-1: "unique part names".
#[test]
fn a_repeated_part_name_is_rejected() {
    let checked = check(&[
        ("a.hgl", "module pricing part curves\n"),
        ("b.hgl", "module pricing part curves\n"),
        ("c.hgl", "module other part curves\n"),
    ]);
    assert_eq!(
        checked.summary(),
        ["b.hgl:1:21 module/module.duplicate_part UNIT-1"]
    );
}

/// UNIT-1: "assembly order does not change meaning". Whatever order the
/// files are given in, the program and what is reported are the same.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn the_order_of_the_files_changes_nothing() {
    let files = [
        ("a.hgl", "module m part a\nfn f() {}\nfn g() {}\n"),
        ("b.hgl", "module m part b\nfn f() {}\nstruct g { x: i64 }\n"),
        ("c.hgl", "module m\nuse n::{missing}\nfn h() {}\n"),
        ("n.hgl", "module n\nuse m::{h}\n"),
    ];
    let expected = check(&files);
    assert_eq!(
        expected.summary(),
        [
            "b.hgl:2:4 name/name.duplicate UNIT-5",
            "b.hgl:3:8 name/name.duplicate UNIT-12",
            "c.hgl:2:5 module/import.cycle UNIT-3",
            "c.hgl:2:9 name/import.unknown_name UNIT-2",
            "n.hgl:2:9 module/import.private UNIT-2",
        ]
    );
    // Every rotation and the reverse.
    let mut orders: Vec<Vec<(&str, &str)>> = (1..files.len())
        .map(|shift| {
            let mut order = files.to_vec();
            order.rotate_left(shift);
            order
        })
        .collect();
    orders.push(files.iter().rev().copied().collect());
    for order in orders {
        let checked = check(&order);
        assert_eq!(checked.summary(), expected.summary());
        assert_eq!(declared(&checked, "m"), declared(&expected, "m"));
    }
}

/// UNIT-1: a file that names no module is in none. The parser reports
/// it; the analyser goes on with the rest.
#[test]
fn a_file_with_no_module_line_is_left_out() {
    let checked = check_broken(&[
        ("a.hgl", "fn stray() {}\n"),
        ("b.hgl", "module m\nfn f() {}\n"),
    ]);
    assert_eq!(checked.front_end_errors, 1);
    assert_eq!(checked.summary(), [] as [&str; 0]);
    assert_eq!(checked.modules().len(), 1);
    assert_eq!(declared(&checked, "m"), ["temporal function f"]);
}

// ---- Declarations ----

/// UNIT-5: "Duplicate ordinary functions of the same name/role ... are
/// rejected". FN-4: "A temporal/value pair may share a name."
#[test]
fn two_functions_of_one_role_are_duplicates_and_a_pair_is_not() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "fn scale(value: f64) -> f64 { return value }\n",
            "const fn scale(value: f64) -> f64 => value\n",
            "fn scale(value: i64) -> i64 { return value }\n",
            "const fn scale(value: i64) -> i64 => value\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:4 name/name.duplicate UNIT-5",
            "m.hgl:5:10 name/name.duplicate UNIT-5",
        ]
    );
    let module = checked.program.module("m").unwrap();
    let roles: Vec<DeclarationKind> = module.lookup("scale").map(|found| found.kind).collect();
    assert_eq!(
        roles,
        [
            DeclarationKind::Function(Role::Temporal),
            DeclarationKind::Function(Role::Value)
        ]
    );
    assert!(
        checked.report.contains("first declared here"),
        "{}",
        checked.report
    );
}

/// UNIT-12: "No binding takes a name already in scope". Only a temporal
/// and value function share one (FN-4): a type, an operator or a native
/// type with a function's name is a duplicate.
#[test]
fn declarations_of_different_kinds_do_not_share_a_name() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "fn quote() {}\n",
            "struct quote { bid: f64 }\n",
            "enum side { buy, sell }\n",
            "const fn side() -> i64 => 1\n",
            "operator add(left: i64, right: i64) -> i64\n",
            "fn add() {}\n",
            "native type handle\n",
            "enum handle { open }\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:8 name/name.duplicate UNIT-12",
            "m.hgl:5:10 name/name.duplicate UNIT-12",
            "m.hgl:7:4 name/name.duplicate UNIT-12",
            "m.hgl:9:6 name/name.duplicate UNIT-12",
        ]
    );
}

/// UNIT-1, UNIT-5: one scope across parts. Of two declarations in
/// different parts, the one in the later part by name is reported,
/// whichever file was given first.
#[test]
fn a_duplicate_across_parts_is_reported_in_the_later_part() {
    let early = ("x.hgl", "module m part alpha\nfn f() {}\n");
    let late = ("a.hgl", "module m part beta\nfn f() {}\n");
    let unnamed = ("q.hgl", "module m\nfn f() {}\n");
    for order in [[early, late, unnamed], [unnamed, late, early]] {
        assert_eq!(
            check(&order).summary(),
            [
                "a.hgl:2:4 name/name.duplicate UNIT-5",
                "x.hgl:2:4 name/name.duplicate UNIT-5",
            ]
        );
    }
}

/// UNIT-12: "An `impl fn` adds a candidate to its operator (GEN-4), not a
/// name", and "A member name is not a binding and may match any name."
#[test]
fn implementations_and_members_take_no_name() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "operator add<T>(left: T, right: T) -> T\n",
            "impl fn add(left: i64, right: i64) -> i64 => left\n",
            "impl fn add(left: f64, right: f64) -> f64 => left\n",
            "struct pair {\n    add: i64\n    pair: i64\n}\n",
            "enum side { add, pair, side }\n",
        ),
    )]);
    assert_eq!(checked.summary(), [] as [&str; 0]);
    assert_eq!(
        checked.program.module("m").unwrap().lookup("add").count(),
        1
    );
}

// ---- Imports ----

/// UNIT-2: "A selective import binds public declarations; an alias
/// qualifies a public interface". UNIT-3: "Ordinary functions and types
/// are private unless exported. Operators are public by definition."
#[test]
fn an_import_binds_public_declarations() {
    let library = (
        "lib.hgl",
        concat!(
            "module lib\n",
            "export fn shared() {}\n",
            "export const fn value() -> i64 => 1\n",
            "export struct Quote { bid: f64 }\n",
            "export enum Side { buy, sell }\n",
            "export native type Handle\n",
            "export operator add(left: i64, right: i64) -> i64\n",
            // Of a pair, the exported one is what an import binds.
            "export fn pair() {}\n",
            "const fn pair() -> i64 => 1\n",
            "fn hidden() {}\n",
            "struct Secret { x: i64 }\n",
            "test { fn helper() {} }\n",
        ),
    );
    let checked = check(&[
        library,
        (
            "app.hgl",
            concat!(
                "module app\n",
                "use lib::{shared, value, Quote, Side, Handle, add, pair}\n",
                "use lib as l\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), [] as [&str; 0]);
    let app = checked.program.module("app").unwrap();
    let lib = checked.program.module_index("lib");
    let imports = &app.files[0].imports;
    assert_eq!(imports.len(), 8);
    assert!(imports.iter().all(|import| import.module == lib));
    assert!(imports.iter().all(|import| import.from == "lib"));
    assert_eq!(imports[7].name, "l");
    assert_eq!(imports[7].kind, ImportKind::Alias);
    assert!(
        imports[..7]
            .iter()
            .all(|import| import.kind == ImportKind::Selective)
    );

    let rejected = check(&[
        library,
        (
            "app.hgl",
            "module app\nuse lib::{hidden, Secret, helper, missing, shared}\n",
        ),
    ]);
    assert_eq!(
        rejected.summary(),
        [
            "app.hgl:2:11 module/import.private UNIT-2",
            "app.hgl:2:19 module/import.private UNIT-2",
            "app.hgl:2:27 module/import.private UNIT-2",
            "app.hgl:2:35 name/import.unknown_name UNIT-2",
        ]
    );
    assert!(rejected.report.contains("(UNIT-3)"), "{}", rejected.report);
    assert!(rejected.report.contains("(TST-2)"), "{}", rejected.report);
}

/// UNIT-2: a module is found by its `module` line among the files given.
/// One that none declares is reported once for its `use` line.
#[test]
fn an_unknown_module_is_reported_once_for_its_line() {
    let checked = check(&[(
        "app.hgl",
        "module app\nuse lib.missing::{a, b, c}\nuse lib.other as other\n",
    )]);
    assert_eq!(
        checked.summary(),
        [
            "app.hgl:2:5 module/import.unknown_module UNIT-2",
            "app.hgl:3:5 module/import.unknown_module UNIT-2",
        ]
    );
}

/// UNIT-2: "Imports precede ordinary declarations".
#[test]
fn an_import_after_a_declaration_is_rejected() {
    let checked = check(&[
        ("lib.hgl", "module lib\nexport fn shared() {}\n"),
        (
            "app.hgl",
            "module app\nuse lib as l\nfn f() {}\nuse lib::{shared}\ntest t { assert true }\nuse lib as m\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "app.hgl:4:1 module/import.misplaced UNIT-2",
            "app.hgl:6:1 module/import.misplaced UNIT-2",
        ]
    );
    // It is bound all the same.
    let app = checked.program.module("app").unwrap();
    assert_eq!(app.files[0].imports.len(), 3);

    // UNIT-2: either kind of test alone ends the imports.
    for first in ["test {}", "test t { assert true }"] {
        let app = format!("module app\n{first}\nuse lib as dep\n");
        let checked = check(&[("lib.hgl", "module lib\n"), ("app.hgl", &app)]);
        assert_eq!(
            checked.summary(),
            ["app.hgl:3:1 module/import.misplaced UNIT-2"]
        );
    }
}

/// UNIT-12: a `use` binds no name already bound in its file. UNIT-2:
/// imports "bind in their own file", so two files of a module may import
/// one name.
#[test]
fn a_name_is_imported_once_in_a_file() {
    let checked = check(&[
        (
            "lib.hgl",
            "module lib\nexport fn a() {}\nexport fn b() {}\n",
        ),
        ("other.hgl", "module other\nexport fn a() {}\n"),
        (
            "app.hgl",
            "module app\nuse lib::{a, b, a}\nuse other::{a}\nuse other as b\nuse lib as b\n",
        ),
        ("part.hgl", "module app part second\nuse lib::{a, b}\n"),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "app.hgl:2:17 name/name.duplicate UNIT-12",
            "app.hgl:3:13 name/name.duplicate UNIT-12",
            "app.hgl:4:14 name/name.duplicate UNIT-12",
            "app.hgl:5:12 name/name.duplicate UNIT-12",
        ]
    );
}

/// UNIT-12: "A declaration takes no name its module imports", in any of
/// its files; the declaration is the one reported.
#[test]
fn a_declaration_takes_no_imported_name() {
    let checked = check(&[
        (
            "lib.hgl",
            "module lib\nexport fn shared() {}\nexport fn other() {}\n",
        ),
        (
            "app.hgl",
            "module app\nuse lib::{shared}\nuse lib as l\nfn shared() {}\nstruct l { x: i64 }\n",
        ),
        (
            "part.hgl",
            "module app part second\nuse lib::{other}\nfn fine() {}\n",
        ),
        (
            "third.hgl",
            "module app part third\nconst fn other() -> i64 => 1\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "app.hgl:4:4 name/name.duplicate UNIT-12",
            "app.hgl:5:8 name/name.duplicate UNIT-12",
            "third.hgl:2:10 name/name.duplicate UNIT-12",
        ]
    );
    assert!(
        checked.report.contains("imported here"),
        "{}",
        checked.report
    );
}

/// UNIT-3: "Import cycles are rejected." A group of modules that import
/// one another is reported once, in its first module by path.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn an_import_cycle_is_rejected() {
    let a = (
        "a.hgl",
        "module a\nuse b as b\nuse c::{h}\nexport fn f() {}\n",
    );
    let b = ("b.hgl", "module b\nuse c::{h}\nexport fn g() {}\n");
    let c = ("c.hgl", "module c\nuse a::{f}\nexport fn h() {}\n");
    let d = ("d.hgl", "module d\nuse a::{f}\nuse d as me\n");
    for order in [[a, b, c, d], [d, c, b, a]] {
        let checked = check(&order);
        assert_eq!(
            checked.summary(),
            [
                "a.hgl:2:5 module/import.cycle UNIT-3",
                "d.hgl:3:5 module/import.cycle UNIT-3",
            ]
        );
        assert!(
            checked
                .report
                .contains("modules `a`, `b` and `c` import one another"),
            "{}",
            checked.report
        );
        assert!(
            checked.report.contains("module `d` imports itself"),
            "{}",
            checked.report
        );
    }

    // A chain is no cycle.
    let chain = check(&[
        ("a.hgl", "module a\nuse b::{g}\n"),
        ("b.hgl", "module b\nuse c::{h}\nexport fn g() {}\n"),
        ("c.hgl", "module c\nexport fn h() {}\n"),
    ]);
    assert_eq!(chain.summary(), [] as [&str; 0]);
}

// ---- Tests and test contexts ----

/// TST-1: "Unnamed contexts contribute private fn/const-fn helpers,
/// unexported struct/enum types, and named tests to one module-wide test
/// scope across all parts, independent of order."
#[test]
fn test_contexts_form_one_test_scope() {
    let checked = check(&[
        (
            "a.hgl",
            concat!(
                "module m\n",
                "fn production() {}\n",
                "test {\n",
                "    fn helper() {}\n",
                "    struct Fixture { x: i64 }\n",
                "    test inner { assert true }\n",
                "}\n",
                "test outer { assert true }\n",
            ),
        ),
        (
            "b.hgl",
            "module m part b\ntest {\n    const fn helper() -> i64 => 1\n    enum Kind { a }\n}\n",
        ),
    ]);
    assert_eq!(checked.summary(), [] as [&str; 0]);
    assert_eq!(
        declared(&checked, "m"),
        [
            "temporal function production",
            "test temporal function helper",
            "test struct Fixture",
            "test value function helper",
            "test enum Kind",
        ]
    );
    let module = checked.program.module("m").unwrap();
    assert_eq!(module.lookup("helper").count(), 2);
    let tests: Vec<&str> = module.tests.iter().map(|test| test.name.as_str()).collect();
    assert_eq!(tests, ["inner", "outer"]);
}

/// TST-2: "A test-only helper or type takes no name of a production
/// declaration or import (UNIT-12). Duplicate test names or roles
/// reject." The helper is the one reported, wherever it stands.
#[test]
fn a_test_helper_needs_its_own_name() {
    let checked = check(&[
        ("lib.hgl", "module lib\nexport fn shared() {}\n"),
        (
            "a.hgl",
            concat!(
                "module m\n",
                "use lib::{shared}\n",
                "test {\n",
                "    fn choose() {}\n",
                "    struct shared { x: i64 }\n",
                "    fn helper() {}\n",
                "}\n",
                "fn choose() {}\n",
                "fn temporal() {}\n",
                "test {\n",
                "    fn helper() {}\n",
                // Two helpers may be a temporal and value pair (FN-4).
                "    const fn helper() -> i64 => 1\n",
                // A helper and a declaration of the module may not.
                "    const fn temporal() -> i64 => 1\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "a.hgl:4:8 name/name.duplicate TST-2",
            "a.hgl:5:12 name/name.duplicate TST-2",
            "a.hgl:11:8 name/name.duplicate TST-2",
            "a.hgl:13:14 name/name.duplicate TST-2",
        ]
    );
    assert!(
        checked.report.contains("needs a name of its own"),
        "{}",
        checked.report
    );
}

/// TST-2: "Duplicate test names ... reject", across files and contexts.
/// UNIT-6: "A test is not a callable value", so its name is in no scope
/// and may match a declaration's.
#[test]
fn test_names_are_unique_in_a_module() {
    let checked = check(&[
        (
            "a.hgl",
            concat!(
                "module m\n",
                "fn survives() {}\n",
                "test survives { assert true }\n",
                "test { test survives { assert true } }\n",
            ),
        ),
        ("b.hgl", "module m part b\ntest survives { assert true }\n"),
        ("c.hgl", "module n\ntest survives { assert true }\n"),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "a.hgl:4:13 name/test.duplicate_name TST-2",
            "b.hgl:2:6 name/test.duplicate_name TST-2",
        ]
    );
}

/// TST-1: "exports, and operator implementations are not admitted here."
/// UNIT-6: "Test-only declarations cannot be exported".
#[test]
fn a_test_context_exports_nothing_and_implements_no_operator() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "operator add(left: i64, right: i64) -> i64\n",
            "test {\n",
            "    export fn helper() {}\n",
            "    export struct Fixture { x: i64 }\n",
            "    export enum Kind { a }\n",
            "    impl fn add(left: i64, right: i64) -> i64 => left\n",
            "}\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:5 module/test.export TST-1",
            "m.hgl:5:5 module/test.export TST-1",
            "m.hgl:6:5 module/test.export TST-1",
            "m.hgl:7:13 operator/test.implementation TST-1",
        ]
    );
    // None is exported for all that.
    let module = checked.program.module("m").unwrap();
    assert!(
        module
            .declarations
            .iter()
            .filter(|declaration| declaration.test_only)
            .all(|declaration| !declaration.is_public())
    );
}

// ---- The prelude ----

/// UNIT-11: "The prelude is the public declarations of core's mandatory
/// module, `core`, and nothing else. Every module binds them without a
/// `use`." GEN-4: a candidate binds its operator "through local
/// declaration, selective import, or the prelude". UNIT-12: "outside
/// core's mandatory module neither a declaration nor an import alias
/// takes a prelude name", and a local takes no name bound by "the
/// prelude".
#[test]
fn a_module_binds_cores_public_names_without_a_use() {
    let checked = check(&[
        (
            "core.hgl",
            concat!(
                "module core\n",
                "export enum CmpResult { less, equivalent, greater, unordered }\n",
                "export operator add_<L, R, O>(lhs: L, rhs: R) -> O\n",
                "export operator sub_<L, R, O>(lhs: L, rhs: R) -> O\n",
                "native impl const fn add_(lhs: i64, rhs: i64) -> i64\n",
                // Private to core: no prelude name.
                "const fn hidden() -> i64 => 1\n",
                // Core's own module finds its declarations as any does.
                "const fn own() -> i64 => add_(1, 2)\n",
            ),
        ),
        (
            "lib.hgl",
            "module lib\nexport const fn helper() -> i64 => 1\n",
        ),
        (
            "app.hgl",
            concat!(
                "module app\n",
                "const fn sum(a: i64) -> i64 => add_(a, a)\n",
                "const fn outcome() -> CmpResult => .less\n",
                "const fn private() -> i64 => hidden()\n",
                // A candidate of core's operator, bound through the
                // prelude.
                "impl const fn add_(lhs: str, rhs: str) -> str => lhs\n",
                "const fn joined(s: str) -> str => add_(s, s)\n",
            ),
        ),
        (
            "bad.hgl",
            concat!(
                "module bad\n",
                "use lib as add_\n",
                "const fn CmpResult() -> i64 => 1\n",
                "const fn local(a: i64) -> i64 {\n    let sub_ = a\n    return a\n}\n",
            ),
        ),
        (
            "worse.hgl",
            // GEN-4: what the prelude binds to an enum is no operator.
            "module worse\nimpl const fn CmpResult() -> i64 => 1\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "app.hgl:4:30 name/name.unknown UNIT-10",
            "bad.hgl:2:12 name/name.duplicate UNIT-12",
            "bad.hgl:3:10 name/name.duplicate UNIT-12",
            "bad.hgl:5:9 warning/name.hides_declaration UNIT-12",
            "worse.hgl:2:15 operator/impl.unknown_operator GEN-4",
        ]
    );
    assert_eq!(checked.prelude_names("app"), ["hidden"]);
    assert_eq!(checked.prelude_names("worse"), [] as [&str; 0]);
    let app = checked.program.module("app").unwrap();
    let core = checked.program.core().unwrap();
    // Each use of `add_` and of `CmpResult` in `app` is core's.
    let bound: Vec<bool> = app
        .uses
        .iter()
        .filter(|used| matches!(used.name.as_str(), "add_" | "CmpResult"))
        .map(|used| matches!(&used.binding, hgl_analyser::Binding::Declarations { module, .. } if *module == core))
        .collect();
    assert_eq!(bound, [true, true, true]);
}

// ---- Operators ----

/// UNIT-3, GEN-4: an operator takes candidates within its own module.
/// An exported operator also takes candidates in the modules that import it.
#[test]
fn operators_can_be_used_locally_or_exported() {
    let checked = check(&[
        (
            "lib.hgl",
            concat!(
                "module lib\n",
                "operator helper<T>(value: T) -> T\n",
                "impl const fn helper(value: i64) -> i64 => value\n",
                "impl const fn helper(value: str) -> str => value\n",
                "const fn count() -> i64 => helper(1)\n",
                "const fn label() -> str => helper(\"one\")\n",
                "export operator scale<T>(value: T) -> T\n",
            ),
        ),
        (
            "app.hgl",
            concat!(
                "module app\n",
                "use lib::{scale}\n",
                "impl const fn scale(value: i64) -> i64 => value\n",
                "const fn scaled() -> i64 => scale(1)\n",
            ),
        ),
    ]);
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let lib = checked.program.module("lib").unwrap();
    let operators: Vec<_> = lib
        .declarations
        .iter()
        .filter(|declaration| declaration.kind == DeclarationKind::Operator)
        .map(|declaration| (declaration.name.as_str(), declaration.exported))
        .collect();
    assert_eq!(operators, [("helper", false), ("scale", true)]);
}

/// UNIT-3, GEN-4: a private operator cannot be imported through a
/// selective import or a module alias and binds no external candidate.
#[test]
fn a_private_operator_cannot_be_imported_or_implemented_outside_its_module() {
    let checked = check(&[
        (
            "lib.hgl",
            "module lib\noperator hidden(value: i64) -> i64\n",
        ),
        ("import.hgl", "module try_import\nuse lib::{hidden}\n"),
        (
            "alias.hgl",
            "module try_alias\nuse lib as l\nconst fn bad() -> i64 => l::hidden(1)\n",
        ),
        (
            "impl.hgl",
            "module try_impl\nimpl const fn hidden(value: i64) -> i64 => value\n",
        ),
        (
            "both.hgl",
            "module try_both\nuse lib::{hidden}\nimpl const fn hidden(value: i64) -> i64 => value\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "alias.hgl:3:29 module/import.private UNIT-2",
            "both.hgl:2:11 module/import.private UNIT-2",
            "both.hgl:3:15 operator/impl.unknown_operator GEN-4",
            "impl.hgl:2:15 operator/impl.unknown_operator GEN-4",
            "import.hgl:2:11 module/import.private UNIT-2",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-11, GEN-4: an unexported core operator is absent from the
/// prelude, and syntax cannot call the private identity from outside core.
#[test]
fn the_prelude_excludes_private_core_operators() {
    let checked = check(&[
        (
            "core.hgl",
            concat!(
                "module core\n",
                "operator add_(lhs: i64, rhs: i64) -> i64\n",
                "impl const fn add_(lhs: i64, rhs: i64) -> i64 => lhs\n",
                "const fn local() -> i64 => 1 + 2\n",
                "operator eq_(lhs: i64, rhs: i64) -> bool\n",
            ),
        ),
        (
            "app.hgl",
            concat!(
                "module app\n",
                "impl const fn add_(lhs: i64, rhs: i64) -> i64 => rhs\n",
                "const fn named() -> i64 => add_(1, 2)\n",
                "const fn symbol() -> i64 => 1 + 2\n",
                "const fn absent(value: i64?) -> bool => value == null\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "app.hgl:2:15 operator/impl.unknown_operator GEN-4",
            "app.hgl:3:28 name/name.unknown UNIT-10",
            "app.hgl:4:31 operator/operator.no_candidate GEN-4",
        ],
        "{}",
        checked.report
    );
}

/// GEN-4 applies to Boolean symbols as well. Single links and grouped
/// pairs bind `and_`, while an unparenthesized chain binds `all_`.
#[test]
fn boolean_symbols_cannot_call_private_operator_identities() {
    let checked = check(&[
        (
            "core.hgl",
            concat!(
                "module core\n",
                "operator and_(lhs: bool, rhs: bool) -> bool\n",
                "operator not_(value: bool) -> bool\n",
                "export operator all_(values: ...bool) -> bool\n",
            ),
        ),
        (
            "app.hgl",
            concat!(
                "module app\n",
                "const fn pair() -> bool => true && false\n",
                "const fn one() -> bool => !true\n",
                "const fn chain() -> bool => true && false && true\n",
                "const fn grouped() -> bool => (true && false) && true\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "app.hgl:2:33 operator/operator.no_candidate GEN-4",
            "app.hgl:3:27 operator/operator.no_candidate GEN-4",
            "app.hgl:5:37 operator/operator.no_candidate GEN-4",
            "app.hgl:5:47 operator/operator.no_candidate GEN-4",
        ],
        "{}",
        checked.report
    );
}

/// GEN-4: "An `impl fn` binds that operator through local declaration,
/// selective import, or the prelude."
#[test]
fn an_implementation_finds_its_operator() {
    let checked = check(&[
        (
            "lib.hgl",
            "module lib\nexport operator mul(left: i64, right: i64) -> i64\nexport fn plain() {}\n",
        ),
        (
            "app.hgl",
            concat!(
                "module app\n",
                "use lib::{mul}\n",
                "operator add(left: i64, right: i64) -> i64\n",
                "impl fn add(left: i64, right: i64) -> i64 => left\n",
                "impl fn mul(left: i64, right: i64) -> i64 => left\n",
                "impl fn div(left: i64, right: i64) -> i64 => left\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["app.hgl:6:9 operator/impl.unknown_operator GEN-4",]
    );
    let app = checked.program.module("app").unwrap();
    let operators: Vec<Option<(&str, &str)>> = app
        .declarations
        .iter()
        .filter_map(|declaration| match declaration.kind {
            DeclarationKind::Implementation(_, operator) => Some(operator.map(|operator| {
                let module = &checked.program.modules[operator.module];
                (
                    module.path.as_str(),
                    module.declarations[operator.declaration].name.as_str(),
                )
            })),
            _ => None,
        })
        .collect();
    assert_eq!(
        operators,
        [Some(("app", "add")), Some(("lib", "mul")), None]
    );
    // GEN-4: nothing in the program or in core declares an operator
    // `div`, which is reported above.
    assert_eq!(checked.prelude_names("app"), ["div"]);
}

/// GEN-4: "No matching operator is a declaration error. A plain fn is not
/// a candidate." UNIT-2: an import binds in its own file.
#[test]
fn an_implementation_of_something_else_is_rejected() {
    let checked = check(&[
        (
            "lib.hgl",
            "module lib\nexport operator mul(left: i64, right: i64) -> i64\nexport fn plain() {}\n",
        ),
        (
            "app.hgl",
            concat!(
                "module app\n",
                "use lib::{plain, mul}\n",
                "use lib as l\n",
                "fn local() {}\n",
                "impl fn local() {}\n",
                "impl fn plain() {}\n",
                "impl fn l() {}\n",
            ),
        ),
        (
            "part.hgl",
            // `mul` is imported in the other file, not this one.
            "module app part second\nimpl fn mul(left: i64, right: i64) -> i64 => left\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "app.hgl:5:9 operator/impl.unknown_operator GEN-4",
            "app.hgl:6:9 operator/impl.unknown_operator GEN-4",
            "app.hgl:7:9 operator/impl.unknown_operator GEN-4",
            "part.hgl:2:9 operator/impl.unknown_operator GEN-4",
        ]
    );
    assert_eq!(checked.prelude_names("app"), ["mul"]);
}

/// GEN-4: "An `impl fn` is a temporal candidate of the operator it names
/// and an `impl const fn` a value candidate." FN-1: a `const fn`'s
/// "parameter and result types are ordinary value types".
#[test]
fn a_candidate_is_temporal_or_value() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "operator doubled<T>(value: T) -> T\n",
            "impl const fn doubled(value: i64) -> i64 => value * 2\n",
            "impl fn doubled(value: f64) -> f64 => value * 2.0\n",
            // FN-1: a value candidate takes ordinary values.
            "impl const fn doubled(value: signal) -> bool => true\n",
            // A value candidate's body is a value function's.
            "impl const fn doubled(value: str) -> str => 1\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:30 type/type.not_ordinary TYPE-12",
            "m.hgl:6:45 type/type.mismatch EXPR-5",
        ]
    );
    let module = checked.program.module("m").unwrap();
    let kinds: Vec<String> = module
        .declarations
        .iter()
        .map(|declaration| declaration.kind.describe())
        .collect();
    assert_eq!(
        kinds,
        [
            "operator",
            "value operator implementation",
            "temporal operator implementation",
            "value operator implementation",
            "value operator implementation",
        ]
    );
    // Each found the operator, and none binds the name (UNIT-12).
    assert!(
        module.declarations[1..]
            .iter()
            .all(|declaration| matches!(declaration.kind.candidate(), Some((_, Some(_)))))
    );
    assert_eq!(module.lookup("doubled").count(), 1);
}

// ---- Native candidates ----

/// NATIVE-1: "A `native impl fn` or `native impl const fn` declares a
/// candidate of the operator it names (GEN-4), temporal or value, whose
/// body a provider supplies." NATIVE-2: "Native candidates of one
/// operator that differ in role or parameter types are distinct
/// declarations, and an implementation completes the candidate whose
/// signature it matches."
#[test]
fn a_native_candidate_names_its_operator_and_is_completed_by_a_part() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module examples.native\n",
                "operator total<T>(lhs: T, rhs: T) -> T\n",
                "native impl const fn total(lhs: i64, rhs: i64) -> i64\n",
                "native impl const fn total(lhs: f64, rhs: f64) -> f64\n",
                "native impl fn total(lhs: str, rhs: str) -> str\n",
                // GEN-4: "No matching operator is a declaration error."
                "fn plain() {}\n",
                "native impl fn plain()\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module examples.native part provider\n",
                "native impl const fn total(lhs: i64, rhs: i64) -> i64 {}\n",
                "native impl const fn total(lhs: f64, rhs: f64) -> f64 {}\n",
                "native impl fn total(lhs: str, rhs: str) -> str { when; }\n",
                // NATIVE-3: a const implementation has no hook.
                "native impl const fn total(lhs: str, rhs: str) -> str { when; }\n",
                // No candidate of this name is declared.
                "native impl fn stray() {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "interface.hgl:7:16 operator/impl.unknown_operator GEN-4",
            "provider.hgl:5:22 name/native.signature NATIVE-2",
            "provider.hgl:5:57 phase/native.const_hook NATIVE-3",
            "provider.hgl:6:16 name/native.missing_declaration NATIVE-2",
        ]
    );
    let module = checked.program.module("examples.native").unwrap();
    let kinds: Vec<String> = module
        .declarations
        .iter()
        .filter(|declaration| declaration.name == "total")
        .map(|declaration| declaration.kind.describe())
        .collect();
    assert_eq!(
        kinds,
        [
            "operator",
            "native value operator implementation",
            "native value operator implementation",
            "native temporal operator implementation",
            "native value operator implementation part",
            "native value operator implementation part",
            "native temporal operator implementation part",
            "native value operator implementation part",
        ]
    );
    // UNIT-12: a candidate binds no name.
    assert_eq!(module.lookup("total").count(), 1);
}

// ---- Native declarations ----

/// NATIVE-2: "A selected implementation part completes exactly one shared
/// declaration." NATIVE-1: "Native temporal and native const roles remain
/// distinct". NATIVE-3: "A missing body is a declaration".
#[test]
fn a_native_implementation_completes_its_declaration() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module examples.native\n",
                "native fn accumulate(value: i64) -> i64\n",
                "native const fn describe(value: i64) -> str\n",
                "native fn describe(value: i64) -> str\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module examples.native part provider\n",
                "native fn accumulate(value: i64) -> i64 {\n    inject out\n    when;\n}\n",
                "native const fn describe(value: i64) -> str {}\n",
            ),
        ),
        (
            "other.hgl",
            concat!(
                "module examples.native part other\n",
                "native fn accumulate(value: i64) -> i64 { when; }\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), [] as [&str; 0]);
    let module = checked.program.module("examples.native").unwrap();
    assert_eq!(module.lookup("accumulate").count(), 1);
    assert_eq!(module.lookup("describe").count(), 2);
}

/// NATIVE-2 requires matching public types, order, and `var` and `ref` marks.
#[test]
fn native_parts_reject_a_different_public_signature() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native const fn count(value: i64) -> i64\n",
                "native const fn update(var value: i64)\n",
                "native fn follow(ref value: i64) -> ref i64\n",
                "native const fn pair(first: i64, second: i64)\n",
                "operator choice<T>(value: T) -> i64\n",
                "native impl const fn choice(value: i64) -> i64\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn count(value: str) -> i64 {}\n",
                "native const fn update(value: i64) {}\n",
                "native fn follow(value: i64) -> i64 { when; }\n",
                "native const fn pair(second: i64, first: i64) {}\n",
                "native impl const fn choice(value: str) -> i64 {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:2:17 name/native.signature NATIVE-2",
            "provider.hgl:3:17 name/native.signature NATIVE-2",
            "provider.hgl:4:11 name/native.signature NATIVE-2",
            "provider.hgl:5:17 name/native.signature NATIVE-2",
            "provider.hgl:6:22 name/native.signature NATIVE-2",
        ]
    );
}

/// Agreed reading of NATIVE-2 (#517): a type parameter is positional
/// (GEN-8), a reordered membership names the same set, and the default
/// belongs to the public declaration.
#[test]
fn native_parts_keep_accepted_spellings_of_a_signature() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native const fn choose<T>(value: list<T>) -> list<T>\n",
                "native const fn member<T>(value: T) -> T requires T in {i64, f64}\n",
                "native const fn defaulted(value: i64 = 1) -> i64\n",
                "native const fn part_default(value: i64) -> i64\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn choose<U>(value: list<U>) -> list<U> {}\n",
                "native const fn member<T>(value: T) -> T requires T in {f64, i64} {}\n",
                "native const fn defaulted(value: i64) -> i64 {}\n",
                "native const fn part_default(value: i64 = 2) -> i64 {}\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), [] as [&str; 0]);
}

/// NATIVE-2, GEN-8: a rename preserves each generic slot, even inside a list.
#[test]
fn native_parts_keep_the_generic_positions() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native const fn pick<T, U>(a: T, b: U) -> T\n",
                "native const fn nested<T, U>(a: list<T>, b: U) -> U\n",
                "native const fn renamed<T, U>(a: T, b: U) -> T\n",
                "native const fn sized<const N: i64, const M: i64>() -> list<i64, N>\n",
                "native const fn kept<const N: i64, const M: i64>() -> list<i64, N>\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn pick<A, B>(a: A, b: B) -> B {}\n",
                "native const fn nested<A, B>(a: list<B>, b: B) -> B {}\n",
                "native const fn renamed<A, B>(a: A, b: B) -> A {}\n",
                "native const fn sized<const A: i64, const B: i64>() -> list<i64, B> {}\n",
                "native const fn kept<const A: i64, const B: i64>() -> list<i64, A> {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:2:17 name/native.signature NATIVE-2",
            "provider.hgl:3:17 name/native.signature NATIVE-2",
            "provider.hgl:5:17 name/native.signature NATIVE-2",
        ]
    );
}

/// NATIVE-2 compares finite type memberships for both functions and candidates.
/// A rename or reorder keeps the contract, but a changed set or slot does not.
#[test]
fn native_parts_match_finite_type_constraints() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native const fn wider<T>(value: T) -> T requires T in {i64}\n",
                "native const fn narrower<T>(value: T) -> T requires T in {i64, f64}\n",
                "native const fn slot<T, U>(a: T, b: U) -> T requires T in {i64}\n",
                "native const fn reordered<T>(value: T) -> T requires T in {i64, f64}\n",
                "operator pick<T>(value: T) -> T\n",
                "native impl const fn pick<T>(value: T) -> T requires T in {i64}\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn wider<U>(value: U) -> U requires U in {i64, f64} {}\n",
                "native const fn narrower<U>(value: U) -> U requires U in {i64} {}\n",
                "native const fn slot<A, B>(a: A, b: B) -> A requires B in {i64} {}\n",
                "native const fn reordered<U>(value: U) -> U requires U in {f64, i64} {}\n",
                "native impl const fn pick<U>(value: U) -> U requires U in {f64} {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:2:17 name/native.signature NATIVE-2",
            "provider.hgl:3:17 name/native.signature NATIVE-2",
            "provider.hgl:4:17 name/native.signature NATIVE-2",
            "provider.hgl:6:22 name/native.signature NATIVE-2",
        ]
    );
}

/// NATIVE-2: a native declaration and its part must both state the
/// finite membership when either side restricts the parameter's type.
#[test]
fn native_parts_match_whether_a_finite_constraint_is_present() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native const fn missing<T>(value: T) -> i64 requires T in {str, bool}\n",
                "native const fn extra<T>(value: T) -> i64\n",
                "operator missing_candidate<T>(value: T) -> i64\n",
                "native impl const fn missing_candidate<T>(value: T) -> i64 requires T in {str, bool}\n",
                "operator extra_candidate<T>(value: T) -> i64\n",
                "native impl const fn extra_candidate<T>(value: T) -> i64\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part sdk\n",
                "native const fn missing<A>(value: A) -> i64 {}\n",
                "native const fn extra<A>(value: A) -> i64 requires A in {str, bool} {}\n",
                "native impl const fn missing_candidate<A>(value: A) -> i64 {}\n",
                "native impl const fn extra_candidate<A>(value: A) -> i64 requires A in {str, bool} {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:2:17 name/native.signature NATIVE-2",
            "provider.hgl:3:17 name/native.signature NATIVE-2",
            "provider.hgl:4:22 name/native.signature NATIVE-2",
            "provider.hgl:5:22 name/native.signature NATIVE-2",
        ]
    );
}

/// NATIVE-2, GEN-36: both spellings of inequality match in either
/// direction, even with operands reversed. Positive equality still differs.
#[test]
fn native_parts_match_nonbinding_inequality() {
    let checked = check(&[
        (
            "interface.hgl",
            r#"module probe.inequality
native const fn direct<T, U>(x: T, y: U) -> i64 requires T != U
native const fn reverse<T, U>(x: T, y: U) -> i64 requires !(T == U)
native const fn positive<T, U>(x: T, y: U) -> i64 requires T == U
"#,
        ),
        (
            "provider.hgl",
            r#"module probe.inequality part provider
native const fn direct<T, U>(x: T, y: U) -> i64 requires !(T == U) {}
native const fn reverse<A, B>(x: A, y: B) -> i64 requires B != A {}
native const fn positive<T, U>(x: T, y: U) -> i64 requires !(T == U) {}
"#,
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["provider.hgl:4:17 name/native.signature NATIVE-2"],
        "{}",
        checked.report
    );
}

/// NATIVE-2, GEN-3, GEN-8: equality relates positions, regardless of
/// the names or the order in which the two operands are written.
#[test]
fn native_parts_match_dependent_constraints() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module probe.native_dep_mismatch\n",
                "export native const fn dep_probe<T, U>(a: T, b: U) -> i64 requires T == U\n",
                "native const fn extra<T, U>(a: T, b: U) -> i64\n",
                "native const fn reversed<T, U>(a: T, b: U) -> i64 requires T == U\n",
                "native const fn opposite<T, U>(a: T, b: U) -> i64 requires T == U\n",
                "native const fn changed<T, U, V>(a: T, b: U, c: V) -> i64 requires T == U\n",
                "native const fn fixed<T, U>(a: T, b: U) -> i64 requires T == U\n",
                "operator pick<T, U>(a: T, b: U) -> i64\n",
                "native impl const fn pick<T, U>(a: T, b: U) -> i64 requires T == U\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module probe.native_dep_mismatch part provider\n",
                "native const fn dep_probe<T, U>(a: T, b: U) -> i64 {}\n",
                "native const fn extra<A, B>(a: A, b: B) -> i64 requires A == B {}\n",
                "native const fn reversed<A, B>(a: A, b: B) -> i64 requires (B == A) {}\n",
                "native const fn opposite<A, B>(a: A, b: B) -> i64 requires B != A {}\n",
                "native const fn changed<A, B, C>(a: A, b: B, c: C) -> i64 requires C == A {}\n",
                "native const fn fixed<A, B>(a: A, b: B) -> i64 requires A == i64 {}\n",
                "native impl const fn pick<A, B>(a: A, b: B) -> i64 requires A != B {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:2:17 name/native.signature NATIVE-2",
            "provider.hgl:3:17 name/native.signature NATIVE-2",
            "provider.hgl:5:17 name/native.signature NATIVE-2",
            "provider.hgl:6:17 name/native.signature NATIVE-2",
            "provider.hgl:7:17 name/native.signature NATIVE-2",
            "provider.hgl:8:22 name/native.signature NATIVE-2",
        ],
        "{}",
        checked.report
    );
}

/// NATIVE-2, GEN-3c: equality can bind the result type while membership
/// tests an already resolved subject. GEN-3c.4 and UNIT-13: every integer
/// equals itself, but NaN fails N == N.
#[test]
fn native_parts_preserve_binding_and_self_equality() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native const fn fixed<T>() -> T requires T == i64\n",
                "native const fn bounded<T>() -> T requires T in {i64}\n",
                "native const fn finite<const N: f64>() -> i64 requires N == N\n",
                "native const fn unrestricted<const N: f64>() -> i64\n",
                "native const fn repeated<const N: f64>() -> i64 requires N == N\n",
                "native const fn reflexive<T>(x: T) -> T requires T == T\n",
                "native const fn integer<const N: i64>() -> i64 requires N == N\n",
                "native const fn unbounded<const N: i64>() -> i64\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn fixed<A>() -> A requires A in {i64} {}\n",
                "native const fn bounded<A>() -> A requires i64 == A {}\n",
                "native const fn finite<const M: f64>() -> i64 {}\n",
                "native const fn unrestricted<const M: f64>() -> i64 requires M == M {}\n",
                "native const fn repeated<const M: f64>() -> i64 requires M == M {}\n",
                "native const fn reflexive<A>(x: A) -> A {}\n",
                "native const fn integer<const M: i64>() -> i64 {}\n",
                "native const fn unbounded<const M: i64>() -> i64 requires M == M {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:2:17 name/native.signature NATIVE-2",
            "provider.hgl:3:17 name/native.signature NATIVE-2",
            "provider.hgl:4:17 name/native.signature NATIVE-2",
            "provider.hgl:5:17 name/native.signature NATIVE-2",
        ],
        "{}",
        checked.report
    );
}

/// NATIVE-2: equivalent constraints identify the same candidate even
/// when each implementation spells its generic parameters differently.
#[test]
fn native_candidate_completions_match_dependent_constraints() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "operator pick<T, U>(a: T, b: U) -> i64\n",
                "native impl const fn pick<T, U>(a: T, b: U) -> i64 requires T == U\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native impl const fn pick<X, Y>(a: X, b: Y) -> i64 requires Y == X {}\n",
                "native impl const fn pick<A, B>(a: A, b: B) -> i64 requires A == B {}\n",
                "native impl const fn pick<A, B>(a: A, b: B) -> i64 {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:3:22 name/name.duplicate NATIVE-2",
            "provider.hgl:4:22 name/native.signature NATIVE-2",
        ],
        "{}",
        checked.report
    );
}

/// NATIVE-2: grouping a finite membership preserves its requirement.
#[test]
fn native_parts_match_grouped_memberships() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native const fn member<T>(value: T) -> T requires (T in {i64})\n",
                "native const fn same<T>(value: T) -> T requires (T in {i64, f64})\n",
                "operator pick<T>(value: T) -> T\n",
                "native impl const fn pick<T>(value: T) -> T\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn member<U>(value: U) -> U {}\n",
                "native const fn same<U>(value: U) -> U requires U in {f64, i64} {}\n",
                "native impl const fn pick<U>(value: U) -> U requires ((U in {i64})) {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:2:17 name/native.signature NATIVE-2",
            "provider.hgl:4:22 name/native.signature NATIVE-2",
        ]
    );
}

/// NATIVE-2, GEN-3c: all plain conjuncts matter, regardless of order,
/// and dependent types and constants are compared in their own domains.
#[test]
fn native_parts_match_compound_constraints() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native const fn omitted<T, U, V>(a: T, b: U, c: V) -> i64 requires T == U && U == V\n",
                "native const fn nested<T, U>(a: T, b: U) -> i64 requires T == list<U> && U == i64\n",
                "native const fn changed<T, U>(a: T, b: U) -> i64 requires T == list<U> && U == i64\n",
                "native const fn count<const N: i64>() -> i64 requires N == 1 + 2\n",
                "native const fn other<const N: i64>() -> i64 requires N == 1 + 2\n",
                "native const fn packed<...Ts>(items: ...Ts) -> i64 requires any T in types(Ts) { T == str }\n",
                "operator pick<T, U, V>(a: T, b: U, c: V) -> i64\n",
                "native impl const fn pick<T, U, V>(a: T, b: U, c: V) -> i64 requires T == U && U == V\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn omitted<A, B, C>(a: A, b: B, c: C) -> i64 {}\n",
                "native const fn nested<A, B>(a: A, b: B) -> i64 requires (i64 == B && list<B> == A) {}\n",
                "native const fn changed<A, B>(a: A, b: B) -> i64 requires A == list<B> && B == str {}\n",
                "native const fn count<const M: i64>() -> i64 requires 3 == M {}\n",
                "native const fn other<const M: i64>() -> i64 requires M == 4 {}\n",
                "native const fn packed<...Ts>(items: ...Ts) -> i64 {}\n",
                "native impl const fn pick<A, B, C>(a: A, b: B, c: C) -> i64 requires C == B && B == A {}\n",
                "native impl const fn pick<T, U, V>(a: T, b: U, c: V) -> i64 {}\n",
                "native impl const fn pick<T, U, V>(a: T, b: U, c: V) -> i64 requires T == U && U == V {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:2:17 name/native.signature NATIVE-2",
            "provider.hgl:4:17 name/native.signature NATIVE-2",
            "provider.hgl:6:17 name/native.signature NATIVE-2",
            "provider.hgl:7:17 name/native.signature NATIVE-2",
            "provider.hgl:9:22 name/native.signature NATIVE-2",
            "provider.hgl:10:22 name/name.duplicate NATIVE-2",
        ],
        "{}",
        checked.report
    );
}

/// NATIVE-2, GEN-3c, UNIT-13: an unresolved quantifier cannot hide a
/// different equality. Closed relations and numeric operands use the
/// requirement's equality semantics.
#[test]
fn native_parts_compare_constant_relations_and_quantifiers() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native const fn always() -> i64 requires !(1 + 2 == 4)\n",
                "native const fn closed_false() -> i64 requires 1 + 2 == 4\n",
                "native const fn rounded<const N: f64>() -> i64 ",
                "requires N == 9007199254740992 + 1 - 9007199254740992\n",
                "native const fn packed<T, ...Ts>(value: T, items: ...Ts) -> i64 ",
                "requires any X in types(Ts) { X == str } && T == i64\n",
                "const KEY: str = \"item\"\n",
                "native const fn member<T, ...Ps>(value: T, f: const fn(...{Ps}) -> i64) -> i64 ",
                "requires T in {Ps[KEY], i64} && T in {i64, str}\n",
                "const I: any = 1\n",
                "const F: any = 1.0\n",
                "native const fn boxed<const N: any>() -> i64 requires N == I\n",
                "native const fn equivalent<const N: any>() -> i64 requires N == I\n",
                "native const fn literal<const N: any>() -> i64 requires N != 1\n",
                "native const fn named<const N: any>() -> i64 requires N != I\n",
                "native const fn optional<const N: any?>() -> i64 requires N != 1\n",
                "native const fn numeric<const N: f64>() -> i64 requires N != 1\n",
                "native const fn same_box<const N: any>() -> i64 requires N != I\n",
                "native const fn mixed<const N: i64>() -> i64 requires N != I\n",
                "native const fn mixed_match<const N: i64>() -> i64 requires N != I\n",
                "native const fn mixed_float<const N: f64>() -> i64 requires N != 1\n",
                "native const fn wrong_tag<const N: i64>() -> i64 requires N != F\n",
                "native const fn fraction<const N: i64>() -> i64 requires N != F\n",
                "native const fn beyond<const N: i64>() -> i64 requires N != F\n",
                "native const fn unordered<const N: i64>() -> i64 requires N != F\n",
                "native const fn inexact<const N: f64>() -> i64 requires N != I\n",
                "native const fn exact<const N: f64>() -> i64 requires N != I\n",
                "native const fn nan_float<const N: f64>() -> i64 requires N != I\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn always() -> i64 {}\n",
                "native const fn closed_false() -> i64 requires 2 == 2 {}\n",
                "native const fn rounded<const N: f64>() -> i64 requires N == 0.0 {}\n",
                "native const fn packed<T, ...Ts>(value: T, items: ...Ts) -> i64 ",
                "requires any X in types(Ts) { X == str } && T == str {}\n",
                "native const fn member<T, ...Ps>(value: T, f: const fn(...{Ps}) -> i64) -> i64 ",
                "requires T in {Ps[KEY], i64} && T in {i64, bool} {}\n",
                "native const fn boxed<const N: any>() -> i64 requires N == F {}\n",
                "native const fn equivalent<const N: any>() -> i64 requires N == 1 {}\n",
                "native const fn literal<const N: any>() -> i64 requires N != 1.0 {}\n",
                "native const fn named<const N: any>() -> i64 requires N != 1.0 {}\n",
                "native const fn optional<const N: any?>() -> i64 requires 1.0 != N {}\n",
                "native const fn numeric<const N: f64>() -> i64 requires N != 1.0 {}\n",
                "native const fn same_box<const N: any>() -> i64 requires N != 1 {}\n",
                "native const fn mixed<const N: i64>() -> i64 requires N != 2 {}\n",
                "native const fn mixed_match<const N: i64>() -> i64 requires N != 1 {}\n",
                "native const fn mixed_float<const N: f64>() -> i64 requires F != N {}\n",
                "native const fn wrong_tag<const N: i64>() -> i64 requires N != 1.0 {}\n",
                "native const fn fraction<const N: i64>() -> i64 requires N != 1.5 {}\n",
                "native const fn beyond<const N: i64>() -> i64 requires N != 9223372036854775808.0 {}\n",
                "native const fn unordered<const N: i64>() -> i64 requires N != 0.0 / 0.0 {}\n",
                "native const fn inexact<const N: f64>() -> i64 requires N != 9007199254740993 {}\n",
                "native const fn exact<const N: f64>() -> i64 requires N != 9007199254740992 {}\n",
                "native const fn nan_float<const N: f64>() -> i64 requires N != 0.0 / 0.0 {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:3:17 name/native.signature NATIVE-2",
            "provider.hgl:4:17 name/native.signature NATIVE-2",
            "provider.hgl:5:17 name/native.signature NATIVE-2",
            "provider.hgl:6:17 name/native.signature NATIVE-2",
            "provider.hgl:7:17 name/native.signature NATIVE-2",
            "provider.hgl:9:17 name/native.signature NATIVE-2",
            "provider.hgl:10:17 name/native.signature NATIVE-2",
            "provider.hgl:11:17 name/native.signature NATIVE-2",
            "provider.hgl:14:17 name/native.signature NATIVE-2",
            "provider.hgl:17:17 name/native.signature NATIVE-2",
            "provider.hgl:22:17 name/native.signature NATIVE-2",
        ],
        "{}",
        checked.report
    );
}

/// NATIVE-2, TYPE-8: a concrete subject can equal a boxed constant only
/// when the payload type agrees, even when the provider uses a literal.
#[test]
fn native_parts_compare_boxed_booleans_and_strings() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "const B: any = true\n",
                "const S: any = \"item\"\n",
                "const OPT: any? = B\n",
                "native const fn mixed_bool<const N: bool>() -> i64 requires N != B\n",
                "native const fn same_bool<const N: bool>() -> i64 requires N != B\n",
                "native const fn mixed_str<const N: str>() -> i64 requires N != S\n",
                "native const fn same_str<const N: str>() -> i64 requires N != S\n",
                "native const fn wrong_bool<const N: bool>() -> i64 requires N != S\n",
                "native const fn wrong_str<const N: str>() -> i64 requires N != B\n",
                "native const fn lifted<const N: bool?>() -> i64 requires N != OPT\n",
                "native const fn whole<const N: bool?>() -> i64 requires N != B\n",
                "native const fn items<const N: list<f64>>() -> i64 requires N != B\n",
                "native const fn finite<const N: list<f64>>() -> i64 requires N != B\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn mixed_bool<const N: bool>() -> i64 requires N != false {}\n",
                "native const fn same_bool<const N: bool>() -> i64 requires N != true {}\n",
                "native const fn mixed_str<const N: str>() -> i64 requires N != \"other\" {}\n",
                "native const fn same_str<const N: str>() -> i64 requires \"item\" != N {}\n",
                "native const fn wrong_bool<const N: bool>() -> i64 requires N != true {}\n",
                "native const fn wrong_str<const N: str>() -> i64 requires N != \"item\" {}\n",
                "native const fn lifted<const N: bool?>() -> i64 requires N != true {}\n",
                "native const fn whole<const N: bool?>() -> i64 requires N != true {}\n",
                "native const fn items<const N: list<f64>>() -> i64 requires N != [0.0 / 0.0] {}\n",
                "native const fn finite<const N: list<f64>>() -> i64 requires N != [1.0] {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:2:17 name/native.signature NATIVE-2",
            "provider.hgl:4:17 name/native.signature NATIVE-2",
            "provider.hgl:6:17 name/native.signature NATIVE-2",
            "provider.hgl:7:17 name/native.signature NATIVE-2",
            "provider.hgl:9:17 name/native.signature NATIVE-2",
            "provider.hgl:11:17 name/native.signature NATIVE-2",
        ],
        "{}",
        checked.report
    );
}

/// NATIVE-2, GEN-3c, GEN-10, UNIT-13: binding equalities preserve
/// constant identity, and an existential compares known type identities.
#[test]
fn native_parts_compare_offers_and_existential_types() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native const fn zero<const N: f64>() -> i64 requires N == 0.0\n",
                "native const fn nonzero<const N: f64>() -> i64 requires N != 0.0\n",
                "native const fn packed<...Ts>(items: ...Ts) -> i64 ",
                "requires any X in types(Ts) { X == i64 }\n",
                "const ONE: f64 = 1.0\n",
                "native const fn named<const N: f64>() -> i64 requires N == ONE\n",
                "native const fn named_match<const N: f64>() -> i64 requires N == ONE\n",
                "native const fn packed_lists<...Ts>(items: ...Ts) -> i64 ",
                "requires any X in types(Ts) { X == list<i64> }\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn zero<const N: f64>() -> i64 requires N == -0.0 {}\n",
                "native const fn nonzero<const N: f64>() -> i64 requires N != -0.0 {}\n",
                "native const fn packed<...Ts>(items: ...Ts) -> i64 ",
                "requires any X in types(Ts) { X == str } {}\n",
                "native const fn named<const N: f64>() -> i64 requires N == 2.0 {}\n",
                "native const fn named_match<const N: f64>() -> i64 requires 1.0 == N {}\n",
                "native const fn packed_lists<...Ts>(items: ...Ts) -> i64 ",
                "requires any X in types(Ts) { X == list<str> } {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:2:17 name/native.signature NATIVE-2",
            "provider.hgl:4:17 name/native.signature NATIVE-2",
            "provider.hgl:5:17 name/native.signature NATIVE-2",
            "provider.hgl:7:17 name/native.signature NATIVE-2",
        ],
        "{}",
        checked.report
    );
}

/// NATIVE-2, UNIT-10: equal header text does not establish candidate
/// identity when a deferred constraint refers to different declarations.
#[test]
fn native_candidate_completion_respects_imports_in_deferred_constraints() {
    let checked = check(&[
        (
            "first.hgl",
            "module first\nexport struct Item { value: i64 }\nexport const LIMIT: i64 = 1\n",
        ),
        (
            "second.hgl",
            "module second\nexport struct Item { value: i64 }\nexport const LIMIT: i64 = 1\n",
        ),
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "use first as dep\n",
                "operator pick<...Ts>(items: ...Ts) -> i64\n",
                "native impl const fn pick<...Ts>(items: ...Ts) -> i64 ",
                "requires any X in types(Ts) { X == dep::Item }\n",
                "native const fn other<...Ts>(items: ...Ts) -> i64 ",
                "requires any X in types(Ts) { X == i64 && dep::LIMIT == 1 }\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "use second as dep\n",
                "native impl const fn pick<...Ts>(items: ...Ts) -> i64 ",
                "requires any X in types(Ts) { X == dep::Item } {}\n",
                "native impl const fn pick<...Ts>(items: ...Ts) -> i64 ",
                "requires any X in types(Ts) { X == dep::Item } {}\n",
                "native const fn other<...Ts>(items: ...Ts) -> i64 ",
                "requires any X in types(Ts) { X == i64 && dep::LIMIT == 1 } {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:3:22 name/native.signature NATIVE-2",
            "provider.hgl:4:22 name/native.signature NATIVE-2",
        ],
        "{}",
        checked.report
    );
}

/// NATIVE-2, GEN-3, TYPE-8: a symbolic member can duplicate a concrete
/// member, and an absent nullable box compares as null.
#[test]
fn native_parts_keep_deferred_members_and_match_absent_boxes() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "const ABSENT: any? = null\n",
                "native const fn sized<T, const N: i64>(value: T) -> i64 ",
                "requires N == 3 && T in {list<i64, N>, list<i64, 3>}\n",
                "operator pick(value: i64) -> i64\n",
                "native impl const fn pick<const N: any?>(value: i64) -> i64 requires N == ABSENT\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn sized<T, const N: i64>(value: T) -> i64 ",
                "requires N == 3 && T in {list<i64, N>} {}\n",
                "native impl const fn pick<const N: any?>(value: i64) -> i64 requires N == ABSENT {}\n",
                "native impl const fn pick<const N: any?>(value: i64) -> i64 requires N == null {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["provider.hgl:4:22 name/name.duplicate NATIVE-2"],
        "{}",
        checked.report
    );
}

/// NATIVE-2, GEN-8, TYPE-8: a symbolic boxed entry refers to the same
/// generic by position in the declaration and its provider.
#[test]
fn native_candidate_completions_match_symbolic_boxes_by_position() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "operator pick(value: i64) -> i64\n",
                "native impl const fn pick<const N: any, const XS: list<any>>(value: i64) -> i64 ",
                "requires N == XS[0]\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native impl const fn pick<const M: any, const YS: list<any>>(value: i64) -> i64 ",
                "requires M == YS[0] {}\n",
                "native impl const fn pick<const K: any, const ZS: list<any>>(value: i64) -> i64 ",
                "requires K == ZS[0] {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["provider.hgl:3:22 name/name.duplicate NATIVE-2"],
        "{}",
        checked.report
    );
}

/// NATIVE-2 compares known callback types. A symbolic size belongs to
/// the signature that declares it and leaves that comparison deferred.
#[test]
fn native_parts_defer_symbolic_callback_sizes() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native const fn apply<const N: i64>(f: const fn(list<i64, N>) -> i64) -> i64\n",
                "native const fn concrete(f: const fn(list<i64, 2>) -> i64) -> i64\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn apply<const M: i64>(f: const fn(list<i64, M>) -> i64) -> i64 {}\n",
                "native const fn concrete(f: const fn(list<i64, 3>) -> i64) -> i64 {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["provider.hgl:3:17 name/native.signature NATIVE-2"]
    );
}

/// Agreed reading of NATIVE-2 (#517): the complete written result type
/// includes the failure type of `result<T, E>`.
#[test]
fn native_parts_match_the_complete_result_type() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native const fn same() -> result<i64, str>\n",
                "native const fn different() -> result<i64, str>\n",
                "native fn follow(ref value: i64) -> ref i64\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native const fn same() -> result<i64, str> {}\n",
                "native const fn different() -> result<i64, i64> {}\n",
                "native fn follow(ref value: i64) -> i64 { when; }\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "provider.hgl:3:17 name/native.signature NATIVE-2",
            "provider.hgl:4:11 name/native.signature NATIVE-2",
        ]
    );
}

/// NATIVE-2: "Duplicate declarations or selected implementations are
/// errors, not overloads."
#[test]
fn native_duplicates_and_stray_implementations_are_rejected() {
    let checked = check(&[
        (
            "interface.hgl",
            concat!(
                "module m\n",
                "native fn tick() -> i64\n",
                "native fn tick() -> i64\n",
                "fn plain() {}\n",
                "struct Shape { x: i64 }\n",
            ),
        ),
        (
            "provider.hgl",
            concat!(
                "module m part provider\n",
                "native fn tick() -> i64 { when; }\n",
                "native fn tick() -> i64 {}\n",
                "native fn plain() {}\n",
                "native fn Shape() {}\n",
                "native fn stray() {}\n",
                "native const fn tick() -> i64 {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "interface.hgl:3:11 name/name.duplicate NATIVE-2",
            "provider.hgl:3:11 name/name.duplicate NATIVE-2",
            "provider.hgl:4:11 name/name.duplicate NATIVE-2",
            "provider.hgl:5:11 name/name.duplicate NATIVE-2",
            "provider.hgl:6:11 name/native.missing_declaration NATIVE-2",
            "provider.hgl:7:17 name/native.missing_declaration NATIVE-2",
        ]
    );
}

/// NATIVE-2, NATIVE-3 (#1313): the native chapter's deliberate
/// rejections each have the code the text gives. Only a native
/// declaration of the name and role makes a mismatch
/// `native.signature`; a name taken in the role is `name.duplicate`;
/// an `inject` in a native const implementation is
/// `native.const_inject`, and a hook there `native.const_hook`.
#[test]
fn the_native_chapters_deliberate_rejections_have_their_codes() {
    let interface = (
        "interface.hgl",
        concat!(
            "module examples.native\n",
            "export native type Handle {\n",
            "    size: i64\n",
            "}\n",
            "export native const fn describe(value: i64) -> str\n",
            "native const fn f() -> i64\n",
            "const fn larger(handle: Handle, limit: i64) -> bool => handle.size > limit\n",
        ),
    );
    let part = |name: &'static str, body: &'static str| check(&[interface, (name, body)]);
    // NATIVE-2: no native declaration of the signature.
    let mismatch = part(
        "provider.hgl",
        concat!(
            "module examples.native part provider\n",
            "native const fn describe(value: str) -> str {}\n",
        ),
    );
    assert_eq!(
        mismatch.summary(),
        ["provider.hgl:2:17 name/native.signature NATIVE-2"],
        "{}",
        mismatch.report
    );
    // NATIVE-2: no declaration of the name.
    let absent = part(
        "provider.hgl",
        concat!(
            "module examples.native part provider\n",
            "native const fn absent() -> i64 {}\n",
        ),
    );
    assert_eq!(
        absent.summary(),
        ["provider.hgl:2:17 name/native.missing_declaration NATIVE-2"],
        "{}",
        absent.report
    );
    // NATIVE-2, UNIT-5: the name is taken by a value function's HGL body.
    let taken = part(
        "provider.hgl",
        concat!(
            "module examples.native part provider\n",
            "native const fn larger(handle: Handle, limit: i64) -> bool {}\n",
        ),
    );
    assert_eq!(
        taken.summary(),
        ["provider.hgl:2:17 name/name.duplicate NATIVE-2"],
        "{}",
        taken.report
    );
    // NATIVE-3: a native const implementation admits no `inject`.
    let injected = part(
        "provider.hgl",
        concat!(
            "module examples.native part provider\n",
            "native const fn describe(value: i64) -> str { inject out }\n",
        ),
    );
    assert_eq!(
        injected.summary(),
        ["provider.hgl:2:47 phase/native.const_inject NATIVE-3"],
        "{}",
        injected.report
    );
    // NATIVE-3: nor a temporal lifecycle hook.
    let hooked = part(
        "provider.hgl",
        concat!(
            "module examples.native part provider\n",
            "native const fn describe(value: i64) -> str { start; }\n",
        ),
    );
    assert_eq!(
        hooked.summary(),
        ["provider.hgl:2:47 phase/native.const_hook NATIVE-3"],
        "{}",
        hooked.report
    );
    // NATIVE-3, RUN-6: a native const implementation's contract is
    // judged whatever it injects, so a lone `run_config` keeps both
    // codes: RUN-6 at the name and NATIVE-3 at the keyword.
    let runtime = part(
        "provider.hgl",
        concat!(
            "module examples.native part provider\n",
            "native const fn f() -> i64 { inject run_config }\n",
        ),
    );
    assert_eq!(
        runtime.summary(),
        [
            "provider.hgl:2:30 phase/native.const_inject NATIVE-3",
            "provider.hgl:2:37 injectable/inject.position RUN-6",
        ],
        "{}",
        runtime.report
    );
}

// ---- Leaving declarations out ----

/// TST-13: "Exclude all rejection owners from executable source." A
/// declaration, import, test or helper named in a file's `omit` list is
/// analysed as if it were not written.
#[test]
fn an_omitted_item_is_not_declared() {
    let lib = ("lib.hgl", "module lib\nexport fn shared() {}\n");
    let text = concat!(
        "module m\n",
        "use lib::{missing}\n",
        "fn f() {}\n",
        "fn f() { return }\n",
        "test t { assert true }\n",
        "test t { assert false }\n",
        "test {\n",
        "    fn helper() {}\n",
        "    fn helper() { return }\n",
        "}\n",
    );
    let whole = check(&[lib, ("m.hgl", text)]);
    assert_eq!(
        whole.summary(),
        [
            "m.hgl:2:11 name/import.unknown_name UNIT-2",
            "m.hgl:4:4 name/name.duplicate UNIT-5",
            "m.hgl:6:6 name/test.duplicate_name TST-2",
            "m.hgl:9:8 name/name.duplicate TST-2",
        ]
    );

    let without = check_with(&[lib, ("m.hgl", text)], |name, text| {
        if name != "m.hgl" {
            return Vec::new();
        }
        vec![
            span_of(text, "use lib::{missing}", "}"),
            span_of(text, "fn f() { return }", "}"),
            span_of(text, "test t { assert false }", "}"),
            span_of(text, "fn helper() { return }", "}"),
        ]
    });
    assert_eq!(without.front_end_errors, 0);
    assert_eq!(without.summary(), [] as [&str; 0]);
    let module = without.program.module("m").unwrap();
    assert_eq!(module.declarations.len(), 2);
    assert_eq!(module.tests.len(), 1);
    assert!(module.files[0].imports.is_empty());
}

/// NATIVE-2: repeated declarations and repeated bodies in one part reject.
#[test]
fn native_candidate_duplicates_are_rejected_per_declaration_and_part() {
    let interface = (
        "m.hgl",
        "module m
operator total(x: i64) -> i64
native impl const fn total(x: i64) -> i64
native impl fn total(x: i64) -> i64
",
    );
    let first = (
        "first.hgl",
        "module m part first
native impl const fn total(x: i64) -> i64 {}
",
    );
    let other = (
        "other.hgl",
        "module m part other
native impl const fn total(x: i64) -> i64 {}
",
    );
    let checked = check(&[interface, first, other]);
    assert!(
        checked
            .findings
            .iter()
            .all(|finding| { finding.code == "operator/operator.candidates_tie" }),
        "{}",
        checked.report
    );

    let checked = check(&[
        interface,
        (
            "first.hgl",
            "module m part first
native impl const fn total(x: i64) -> i64 {}
native impl const fn total(x: i64) -> i64 {}
native impl fn total(x: i64) -> i64 {}
native impl fn total(x: i64) -> i64 { when; }
",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "first.hgl:3:22 name/name.duplicate NATIVE-2",
            "first.hgl:5:16 name/name.duplicate NATIVE-2",
        ],
        "{}",
        checked.report
    );

    let checked = check(&[(
        "m.hgl",
        "module m
operator total<T>(x: T) -> T
native impl const fn total<T>(x: T) -> T
native impl const fn total<U>(x: U) -> U
",
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:22 name/name.duplicate NATIVE-2"],
        "{}",
        checked.report
    );
}

/// NATIVE-2: an imported name is already taken by another binding.
#[test]
fn a_native_implementation_cannot_take_an_imported_name() {
    let checked = check(&[
        (
            "lib.hgl",
            "module lib\nexport const fn describe(x: i64) -> i64 => x\n",
        ),
        (
            "m.hgl",
            "module m\nuse lib::{describe}\nnative const fn describe(x: i64) -> i64 {}\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:17 name/name.duplicate NATIVE-2"],
        "{}",
        checked.report
    );
}

/// NATIVE-3, FN-2 and TIME-7: validate the injections the contract requires.
#[test]
fn native_contract_injections_require_a_node_and_result_where_applicable() {
    let checked = check(&[(
        "m.hgl",
        "module m
native fn graph() -> i64
native fn graph() -> i64 { inject clock, scheduler }
native fn store_graph() -> i64
native fn store_graph() -> i64 { inject global_state }
native fn node() -> i64
native fn node() -> i64 { inject clock, out; when; }
native fn unknown() -> i64
native fn unknown() -> i64 { inject bogus }
native fn outputless()
native fn outputless() { inject out; when; }
operator outputless_candidate(x: i64)
native impl fn outputless_candidate(x: i64)
native impl fn outputless_candidate(x: i64) { inject out; when; }
",
    )]);
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:28 local:phase/native.inject_without_when NATIVE-3",
            "m.hgl:9:37 injectable/inject.unknown_capability TIME-8",
            "m.hgl:11:33 injectable/inject.out_without_result TIME-7",
            "m.hgl:14:54 injectable/inject.out_without_result TIME-7",
        ],
        "{}",
        checked.report
    );
}

/// NATIVE-2: deferred comparisons cannot make two bodies duplicates.
#[test]
fn native_candidate_bodies_with_symbolic_callbacks_do_not_share_a_completion() {
    let checked = check(&[
        (
            "interface.hgl",
            "module m
operator apply<F>(f: F) -> i64
native impl const fn apply<const N: i64>(f: const fn(list<i64, N>) -> i64) -> i64
native impl const fn apply<const N: i64>(f: const fn(list<i64, N + 1>) -> i64) -> i64
",
        ),
        (
            "provider.hgl",
            "module m part provider
native impl const fn apply<const N: i64>(f: const fn(list<i64, N>) -> i64) -> i64 {}
native impl const fn apply<const N: i64>(f: const fn(list<i64, N + 1>) -> i64) -> i64 {}
",
        ),
    ]);
    assert!(!checked.rejected, "{}", checked.report);

    let checked = check(&[
        (
            "interface.hgl",
            "module m
operator apply<F>(f: F) -> i64
native impl const fn apply<const N: i64 = 2>(f: const fn(list<i64, N>) -> i64) -> i64
",
        ),
        (
            "provider.hgl",
            "module m part provider
native impl const fn apply<const N: i64>(f: const fn(list<i64, N>) -> i64) -> i64 {}
native impl const fn apply<const N: i64>(f: const fn(list<i64, N>) -> i64) -> i64 {}
",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["provider.hgl:3:22 name/name.duplicate NATIVE-2"],
        "{}",
        checked.report
    );
}

/// NATIVE-2, TYPE-8 keep the contained type in both signs of a test.
#[test]
fn native_boxed_constraints() {
    let checked = check(&[
        (
            "interface.hgl",
            r#"module m
native const fn boxed_ne<const N: any>() -> i64 requires N != 1
operator pick<const N: any>() -> i64
native impl const fn pick<const N: any>() -> i64 requires N == 1
"#,
        ),
        (
            "provider.hgl",
            r#"module m part provider
native const fn boxed_ne<const N: any>() -> i64 requires N != 1.0 {}
native impl const fn pick<const N: any>() -> i64 requires N == 1.0 {}
"#,
        ),
    ]);
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|f| f.code.as_str())
            .collect::<Vec<_>>(),
        ["name/native.signature"; 2],
        "{}",
        checked.report
    );
}

/// NATIVE-2, GEN-3 compare sets after known bindings simplify members.
#[test]
fn native_normalized_members() {
    for (bound, member) in [
        ("i64?", "strip_null(U)"),
        ("i64", "atomic<U>"),
        ("i64", "delta<U>"),
    ] {
        let renamed = member.replace('U', "B");
        for concrete in ["i64", "str"] {
            let checked = check(&[
                (
                    "interface.hgl",
                    &format!(
                        "module m\nnative const fn strip<T, U>(a: T, b: U) -> i64 requires U == {bound} && T in {{{member}, {concrete}}}\n"
                    ),
                ),
                (
                    "provider.hgl",
                    &format!(
                        "module m part provider\nnative const fn strip<A, B>(a: A, b: B) -> i64 requires B == {bound} && A in {{{renamed}}} {{}}\n"
                    ),
                ),
            ]);
            let expected = if concrete == "i64" {
                vec![]
            } else {
                vec!["provider.hgl:2:17 name/native.signature NATIVE-2"]
            };
            assert_eq!(checked.summary(), expected, "{}", checked.report);
        }
    }
}

/// NATIVE-2, GEN-3: normalized types also occur in comparisons and
/// singleton membership restrictions. A genuinely different test still fails.
#[test]
fn normalized_type_tests() {
    for (bound, member) in [
        ("i64?", "strip_null(U)"),
        ("i64", "atomic<U>"),
        ("i64", "delta<U>"),
    ] {
        let renamed = member.replace('U', "B");
        let closed = member.replace('U', bound);
        let checked = check(&[
            (
                "interface.hgl",
                &format!(
                    "module m
native const fn eq<T,U>(a: T, b: U) -> i64 requires U == {bound} && T == {member}
native const fn ne<T,U>(a: T, b: U) -> i64 requires U == {bound} && T != {member}
native const fn one<T,U>(a: T, b: U) -> i64 requires U in {{{bound}}} && T in {{{member}, i64}}
native const fn direct<T>(a: T) -> i64 requires T == {closed}
native const fn wrong<T,U>(a: T, b: U) -> i64 requires U == {bound} && T != {member}
native const fn chain<T,U,V>(a: T, b: U, c: V) -> i64 requires T == {member} && V == U && V == {bound}
"
                ),
            ),
            (
                "provider.hgl",
                &format!(
                    "module m part provider
native const fn eq<A,B>(a: A, b: B) -> i64 requires A == i64 && B == {bound} {{}}
native const fn ne<A,B>(a: A, b: B) -> i64 requires B == {bound} && A != i64 {{}}
native const fn one<A,B>(a: A, b: B) -> i64 requires B in {{{bound}}} && A in {{{renamed}}} {{}}
native const fn direct<A>(a: A) -> i64 requires A == i64 {{}}
native const fn wrong<A,B>(a: A, b: B) -> i64 requires B == {bound} && A != str {{}}
native const fn chain<A,B,C>(a: A, b: B, c: C) -> i64 requires C == {bound} && B == C && A == i64 {{}}
"
                ),
            ),
        ]);
        assert_eq!(
            checked.summary(),
            ["provider.hgl:6:17 name/native.signature NATIVE-2"],
            "{}",
            checked.report
        );
    }
}
