//! The analyser's resolution pass against the rules it implements: what
//! each name in a signature, body, type or constraint is bound to, and
//! which bindings a scope does not admit. Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, check, module};
use hgl_analyser::Binding;

/// No lines.
const NONE: [&str; 0] = [];

/// Each resolved use of module `path` as `name line:column -> what`,
/// where `what` is the kind of a local binding or the module and kinds
/// of the declarations found.
fn uses(checked: &Checked, path: &str) -> Vec<String> {
    let module = checked.program.module(path).expect("the module exists");
    module
        .uses
        .iter()
        .map(|used| {
            let place = checked
                .sources
                .file(used.at.file)
                .line_col(used.at.span.start);
            let what = match &used.binding {
                Binding::Local { kind, .. } => format!("{kind:?}"),
                Binding::Declarations {
                    module,
                    declarations,
                } => {
                    let module = &checked.program.modules[*module];
                    let kinds: Vec<String> = declarations
                        .iter()
                        .map(|&index| module.declarations[index].kind.describe())
                        .collect();
                    format!("{} {}", module.path, kinds.join(" + "))
                }
            };
            format!("{} {place} -> {what}", used.name)
        })
        .collect()
}

// ---- UNIT-10: what a name resolves to ----

/// UNIT-10, TIME-9, FN-9: only the call is a wake selector.
#[test]
fn bare_scheduled_needs_a_value_binding() {
    let bare = module("const fn wake() -> bool => scheduled\n");
    assert_eq!(bare.summary(), ["m.hgl:2:28 name/name.unknown UNIT-10"]);

    let bound = module("const scheduled: bool = true\nconst fn wake() -> bool => scheduled\n");
    assert!(bound.findings.is_empty(), "{}", bound.report);
    assert_eq!(uses(&bound, "m"), ["scheduled 3:28 -> m constant"]);

    let call = module("const fn wake() -> bool => scheduled()\n");
    assert_eq!(
        call.summary(),
        ["m.hgl:2:28 phase/scheduled.outside_node FN-9"]
    );
}

/// UNIT-10: "A name resolves to the one binding in scope for it: an
/// earlier local or iteration binding of an enclosing block; a parameter
/// of an enclosing function; a generic parameter of an enclosing
/// declaration; a module declaration; a selective import; or the
/// prelude."
#[test]
fn a_name_resolves_to_the_one_binding_in_scope() {
    let checked = check(&[
        (
            "lib.hgl",
            "module lib\nexport const fn shared() -> i64 => 1\nexport struct Quote { bid: f64 }\n",
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use lib::{shared}\n",
                "use lib as l\n",
                "const fn pick<T>(first: T, items: dict<i64, T>) -> T {\n",
                "    let local = first\n",
                "    var count = shared()\n",
                "    for index, item in items {\n",
                "        count = helper(index) + count\n",
                "        let seen: l::Quote = make(item, local)\n",
                "    }\n",
                "    return first\n",
                "}\n",
                // UNIT-6: a module declaration may be used before it.
                "const fn helper(value: i64) -> i64 => value\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), ["m.hgl:9:30 name/name.unknown UNIT-10",]);
    assert_eq!(
        uses(&checked, "m"),
        [
            "T 4:25 -> GenericParameter",
            "T 4:45 -> GenericParameter",
            "T 4:52 -> GenericParameter",
            "first 5:17 -> Parameter",
            "shared 6:17 -> lib value function",
            "items 7:24 -> Parameter",
            "count 8:9 -> Var",
            "helper 8:17 -> m value function",
            "index 8:24 -> Iteration",
            "count 8:33 -> Var",
            "Quote 9:22 -> lib struct",
            "item 9:35 -> Iteration",
            "local 9:41 -> Let",
            "first 11:12 -> Parameter",
            "value 13:39 -> Parameter",
        ]
    );
    // UNIT-10: `make` is bound by nothing, the prelude included, and is
    // reported above. The program keeps it as a name nothing binds.
    assert_eq!(checked.prelude_names("m"), ["make"]);
}

/// UNIT-10 binds names, and these are not names in scope: a member after
/// `.`, the label of an argument or of an operator's configuration, a
/// field of a struct, a member of an enum.
#[test]
fn members_and_labels_are_not_looked_up() {
    let checked = module(concat!(
        "struct Quote {\n    bid: f64\n    ask: f64 = 0.0\n}\n",
        "enum Side { buy, sell = 2 }\n",
        "const fn spread(quote: Quote, side: Side) -> f64 {\n",
        "    let made = Quote(bid: 1.0, ask: 2.0)\n",
        "    let near = quote.ask =={abs: quote.bid} made.bid\n",
        "    if side == Side.buy { return quote.bid.abs() }\n",
        "    return quote.ask\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:44 name/member.unknown EXPR-7"]
    );
    assert_eq!(checked.prelude_names("m"), NONE);
    let names: Vec<String> = uses(&checked, "m")
        .iter()
        .map(|line| line.split(' ').next().unwrap().to_string())
        .collect();
    assert_eq!(
        names,
        [
            "Quote", "Side", "Quote", "quote", "quote", "made", "side", "Side", "quote", "quote"
        ]
    );
}

/// UNIT-11: "Every module binds [the prelude's declarations] without a
/// `use`." A name nothing binds, core's declarations included, is
/// rejected (UNIT-10, `name.unknown`), once for its module, at its
/// first use.
/// TIME-9: "The operations on an endpoint are intrinsics of the
/// language ... These reserved intrinsics cannot be shadowed." No
/// declaration binds one, so it is not a name the prelude is waited on
/// for.
#[test]
fn a_name_nothing_binds_is_left_for_the_prelude() {
    let checked = module(concat!(
        "fn pass(value: i64) -> i64 {\n",
        "    when modified(value) && valid(value) { return smooth(delta_value(value)) }\n",
        "}\n",
        "fn again(value: i64) -> i64 {\n",
        "    when { return clamp(smooth(value)) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:51 name/name.unknown UNIT-10",
            "m.hgl:6:19 name/name.unknown UNIT-10",
            "m.hgl:6:25 name/name.unknown UNIT-10",
        ]
    );
    assert_eq!(checked.prelude_names("m"), ["smooth", "clamp"]);
}

// ---- UNIT-12 and UNIT-5: one binding for a name ----

/// UNIT-12, FN-15: a mutable parameter binds for the whole body.
#[test]
fn a_var_parameter_hiding_a_constant_is_not_a_local_warning() {
    let checked = module("const count: i64 = 7\nconst fn bump(var count: i64) { count += 1 }\n");
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// UNIT-12 permits lexical bindings to hide declarations and imports.
/// UNIT-5 and UNIT-12 still reject duplicate lexical bindings.
#[test]
fn a_binding_can_hide_declarations_and_imports_but_cannot_reuse_lexical_names() {
    let checked = check(&[
        ("lib.hgl", "module lib\nexport fn shared() {}\n"),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use lib::{shared}\n",
                "use lib as l\n",
                "const fn seed() -> i64 => 7\n",
                // A parameter named for a declaration; one named twice;
                // one named for a generic parameter.
                "const fn a<T>(seed: i64, twice: i64, twice: i64, T: i64, last: T) -> i64 => 1\n",
                "const fn b(base: i64, book: dict<i64, i64>) -> i64 {\n",
                // A local named for a parameter, an import, an alias.
                "    let base = 1\n",
                "    let shared = 2\n",
                "    var l = 3\n",
                "    let outer = 4\n",
                "    if base == 1 {\n",
                // A local of an inner block named for one around it.
                "        let outer = 5\n",
                "        for outer, fine in book { }\n",
                "    }\n",
                // Twice in one block.
                "    let outer = 6\n",
                "    return base\n",
                "}\n",
                "fn c<U, U>(value: U) {}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:38 name/name.duplicate UNIT-5",
            "m.hgl:5:50 name/name.duplicate UNIT-5",
            "m.hgl:7:9 name/name.duplicate UNIT-12",
            "m.hgl:8:9 warning/name.hides_declaration UNIT-12",
            "m.hgl:9:9 warning/name.hides_declaration UNIT-12",
            "m.hgl:12:13 name/name.duplicate UNIT-12",
            "m.hgl:13:13 name/name.duplicate UNIT-12",
            "m.hgl:15:9 name/name.duplicate UNIT-5",
            "m.hgl:18:9 name/name.duplicate UNIT-5",
        ]
    );
}

/// UNIT-12: "Two blocks, neither enclosing the other, may each bind the
/// same local name", and the same holds for two declarations.
#[test]
fn blocks_that_do_not_enclose_one_another_may_reuse_a_name() {
    let checked = module(concat!(
        "const fn first(value: i64) -> i64 {\n",
        "    if value == 1 {\n        let local = 1\n        return local\n    }\n",
        "    if value == 2 {\n        let local = 2\n        return local\n    }\n",
        "    for local in [1, 2] { }\n",
        "    return value\n",
        "}\n",
        "const fn second<T>(value: T) -> T {\n    let local = value\n    return local\n}\n",
        "const fn third<T>(value: T) -> T => value\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// UNIT-12 allows a parameter named for the module's `seed` and rejects
/// duplicate lexical declarations. UNIT-7 keeps formals out of defaults.
#[test]
fn the_chapters_rejections_are_rejected() {
    let accepted = module(concat!(
        "const fn seed() -> i64 => 7\n",
        "const fn choose(base: i64, value: i64 = seed()) -> i64 => base + value\n",
        "test defining_closure {\n    assert choose(1) == 8\n}\n",
    ));
    assert_eq!(accepted.summary(), NONE);

    let rejected = module(concat!(
        "const fn seed() -> i64 => 7\n",
        "const fn first(seed: i64) -> i64 => seed\n",
        "const fn choose(base: i64) -> i64 {\n    let base = 1\n    return base\n}\n",
        "const fn inner(base: i64) -> i64 {\n",
        "    let earlier = 1\n",
        "    if base == 1 {\n        let earlier = 2\n    }\n",
        "    return earlier\n",
        "}\n",
        // UNIT-7: "a default of `base` in place of `seed()` reads a
        // formal argument".
        "const fn defaulted(base: i64, value: i64 = base) -> i64 => value\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:5:9 name/name.duplicate UNIT-12",
            "m.hgl:11:13 name/name.duplicate UNIT-12",
            "m.hgl:15:44 name/default.formal_argument UNIT-7",
        ]
    );
}

/// UNIT-12: "A block's scope is the scope around it plus its own
/// bindings; an anonymous function's is the scope around it plus its
/// parameters". The statements under a `switch` case are neither, and
/// the grammar gives a case no block, so what a case declares is
/// declared in the block the `switch` stands in. UNIT-5: "Duplicate ...
/// local bindings in one scope are rejected."
#[test]
fn a_switch_case_declares_in_the_block_around_its_switch() {
    let checked = module(concat!(
        "const fn pick(value: i64) -> i64 {\n",
        "    let before = early\n",
        "    switch value {\n",
        "        case 1:\n",
        "            let chosen = 1\n",
        "            let early = 2\n",
        "        case 2:\n",
        "            let chosen = 2\n",
        "        default:\n",
        "            let other = chosen\n",
        "    }\n",
        "    return other\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:18 name/name.used_before_declaration UNIT-6",
            "m.hgl:9:17 name/name.duplicate UNIT-5",
            // The names resolve, being in scope. A case's local has no
            // value on a path that did not declare it (CTRL-11).
            "m.hgl:11:25 name/binding.unassigned EXPR-3",
            "m.hgl:13:12 name/binding.unassigned EXPR-3",
        ]
    );
    assert_eq!(checked.prelude_names("m"), NONE);
    let tail: Vec<String> = uses(&checked, "m")
        .into_iter()
        .filter(|line| line.starts_with("chosen") || line.starts_with("other"))
        .collect();
    assert_eq!(tail, ["chosen 11:25 -> Let", "other 13:12 -> Let"]);
}

// ---- UNIT-6 and UNIT-7 ----

/// UNIT-6: "Module declarations and shared test helpers may be referenced
/// forward. Ordinary block locals become visible after declaration."
#[test]
fn a_local_is_visible_after_its_declaration() {
    let checked = module(concat!(
        "const fn early() -> i64 {\n",
        "    let first = second\n",
        "    let second = 1\n",
        "    let own = own\n",
        "    if first == 1 { return later }\n",
        "    let later = 2\n",
        "    return forward()\n",
        "}\n",
        "const fn forward() -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:17 name/name.used_before_declaration UNIT-6",
            "m.hgl:5:15 name/name.used_before_declaration UNIT-6",
            "m.hgl:6:28 name/name.used_before_declaration UNIT-6",
        ]
    );
    assert_eq!(checked.prelude_names("m"), NONE);
}

/// UNIT-6 and LEX-17: when a local's type closes with a glued `>=`,
/// the initializer still resolves before the local is bound, matching
/// the spaced `> =` spelling (#1481).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_local_with_glued_type_close_does_not_resolve_to_itself() {
    let source = |close_assign: &str| {
        format!(
            concat!(
                "module m\n",
                "struct Box<T> {{ value: T }}\n",
                "const fn self_init() -> list<i64> {{\n",
                "    let xs: list<i64{close_assign}xs\n",
                "    var ys: Box<i64{close_assign}ys\n",
                "    let zs: list<list<i64>{close_assign}zs\n",
                "    return xs\n",
                "}}\n",
                "fn temporal() {{\n",
                "    state st: list<i64{close_assign}st\n",
                "    cache ca: list<i64{close_assign}ca\n",
                "    when {{ st = ca }}\n",
                "}}\n",
            ),
            close_assign = close_assign,
        )
    };
    let spaced = check(&[("m.hgl", &source("> = "))]);
    let glued = common::check_broken(&[("m.hgl", &source(">="))]);
    assert_eq!(glued.front_end_errors, 5);

    let line_of = |at: &str| -> u32 {
        at.split(':')
            .nth(1)
            .expect("file:line:col")
            .parse()
            .expect("line number")
    };
    let findings = |checked: &Checked| -> Vec<(u32, String, String, &'static str)> {
        checked
            .findings
            .iter()
            .map(|finding| {
                (
                    line_of(&finding.at),
                    finding.primary.clone(),
                    finding.code.clone(),
                    finding.rule,
                )
            })
            .collect()
    };

    // Glued `>=` produces the exact same analyser diagnostics as spaced `> =`,
    // including every UNIT-6 use-before-declaration finding.
    assert_eq!(findings(&glued), findings(&spaced));
    assert_eq!(
        findings(&glued),
        [
            (
                4,
                "xs".to_string(),
                "name/name.used_before_declaration".to_string(),
                "UNIT-6",
            ),
            (
                5,
                "ys".to_string(),
                "name/name.used_before_declaration".to_string(),
                "UNIT-6",
            ),
            (
                6,
                "zs".to_string(),
                "name/name.used_before_declaration".to_string(),
                "UNIT-6",
            ),
            (
                10,
                "st".to_string(),
                "name/name.used_before_declaration".to_string(),
                "UNIT-6",
            ),
            (
                11,
                "ca".to_string(),
                "name/name.used_before_declaration".to_string(),
                "UNIT-6",
            ),
        ]
    );

    // Neither spelling publishes a self-binding for any of the five RHS names;
    // the published uses match line-for-line and target-for-target.
    let resolved = |checked: &Checked| -> Vec<(u64, String, String)> {
        let m = checked.program.module("m").expect("the module exists");
        m.uses
            .iter()
            .map(|used| {
                let line = checked
                    .sources
                    .file(used.at.file)
                    .line_col(used.at.span.start)
                    .line;
                let what = match &used.binding {
                    Binding::Local { kind, at } => {
                        let decl = checked.sources.file(at.file).line_col(at.span.start).line;
                        format!("{kind:?}@{decl}")
                    }
                    Binding::Declarations {
                        module,
                        declarations,
                    } => {
                        let m = &checked.program.modules[*module];
                        let kinds: Vec<String> = declarations
                            .iter()
                            .map(|&index| m.declarations[index].kind.describe())
                            .collect();
                        format!("{} {}", m.path, kinds.join(" + "))
                    }
                };
                (line, used.name.clone(), what)
            })
            .collect()
    };
    assert_eq!(resolved(&glued), resolved(&spaced));
    assert_eq!(
        resolved(&glued),
        [
            (2, "T".to_string(), "GenericParameter@2".to_string()),
            (5, "Box".to_string(), "m struct".to_string()),
            (7, "xs".to_string(), "Let@4".to_string()),
            (12, "st".to_string(), "State@10".to_string()),
            (12, "ca".to_string(), "Cache@11".to_string()),
        ]
    );

    // Outer bindings, earlier locals, switch arms, and RHS typing also agree
    // between the glued `>=` and spaced `> =` spellings.
    let contexts = |close_assign: &str| {
        format!(
            concat!(
                "module m\n",
                "const outer: list<i64> = []\n",
                "const fn outer_const() -> list<i64> {{\n",
                "    let outer: list<i64{close_assign}outer\n",
                "    return outer\n",
                "}}\n",
                "const fn param_shadow(xs: list<i64>) -> list<i64> {{\n",
                "    let xs: list<i64{close_assign}xs\n",
                "    return xs\n",
                "}}\n",
                "const fn earlier_and_mismatch(flag: i64) -> list<i64> {{\n",
                "    let seed: list<i64> = []\n",
                "    let ok: list<i64{close_assign}seed\n",
                "    let wrong: list<i64{close_assign}1\n",
                "    switch flag {{\n",
                "        case 1:\n",
                "            let armed: list<i64{close_assign}armed\n",
                "    }}\n",
                "    return ok\n",
                "}}\n",
            ),
            close_assign = close_assign,
        )
    };
    let spaced_ctx = check(&[("m.hgl", &contexts("> = "))]);
    let glued_ctx = common::check_broken(&[("m.hgl", &contexts(">="))]);
    assert_eq!(glued_ctx.front_end_errors, 5);
    assert_eq!(findings(&glued_ctx), findings(&spaced_ctx));
    assert_eq!(resolved(&glued_ctx), resolved(&spaced_ctx));

    // Unclosed outer angle bracket with an inner glued `>=` still keeps its
    // initializer before binding `xs`.
    let nested_unclosed = common::check_broken(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn f() -> list<list<i64>> {\n",
            "    let xs: list<list<i64>=xs\n",
            "    return xs\n",
            "}\n",
        ),
    )]);
    assert!(
        findings(&nested_unclosed)
            .iter()
            .any(|(line, primary, code, rule)| {
                *line == 3
                    && primary == "xs"
                    && code == "name/name.used_before_declaration"
                    && *rule == "UNIT-6"
            }),
        "expected UNIT-6 on line 3:\n{}",
        nested_unclosed.report
    );
    assert_eq!(
        resolved(&nested_unclosed),
        [(4, "xs".to_string(), "Let@3".to_string())]
    );
}

/// UNIT-7: "Resolve defaults in the declaration's enclosing binding
/// closure with its generic environment, excluding the callable's formal
/// arguments and the struct's instance fields."
#[test]
fn a_default_reads_no_parameter_and_no_field() {
    let checked = module(concat!(
        "const fn seed() -> i64 => 7\n",
        "const fn sized<const N: i64>(count: i64 = N, base: i64 = seed(), more: i64 = count) -> i64 => 1\n",
        "struct Quote {\n    bid: f64 = 1.0\n    ask: f64 = bid\n    size: i64 = seed()\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:78 name/default.formal_argument UNIT-7",
            "m.hgl:6:16 name/default.formal_argument UNIT-7",
        ]
    );
}

// ---- FN-14: anonymous functions ----

/// FN-14: "An anonymous function's scope is the scope around it plus its
/// parameters (UNIT-12). From the functions and blocks around it, its
/// body uses only parameters, generic parameters, `let` locals, and
/// iteration bindings. Use of an enclosing `var`, `state`, or `cache`
/// rejects."
#[test]
fn an_anonymous_function_uses_only_what_fn_14_admits() {
    let checked = module(concat!(
        "fn node<T>(value: T, items: list<T>) -> T {\n",
        "    state kept = 0\n",
        "    cache seen = 0\n",
        "    inject out\n",
        "    when {\n",
        "        let fixed = 1\n",
        "        var moving = 2\n",
        "        for item in items {\n",
        // Parameters, a `let`, an iteration binding, its own parameter.
        "            let fine = fn(x) => x + fixed + item + value\n",
        "        }\n",
        "        let bad = fn(x) => x + moving + kept + seen\n",
        "        let worse = fn() => out\n",
        // Its parameters take no name around it.
        "        let clash = fn(fixed, value) => 1\n",
        // One inside another: the outer one's parameter is a parameter.
        "        let nested = fn(a) => fn(b) => a + b + moving\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            // FN-17: a local holds no function, and a body is read all the same.
            "m.hgl:10:24 type/function.value FN-17",
            "m.hgl:12:19 type/function.value FN-17",
            "m.hgl:12:32 name/name.captured FN-14",
            "m.hgl:12:41 name/name.captured FN-14",
            "m.hgl:12:48 name/name.captured FN-14",
            "m.hgl:13:21 type/function.value FN-17",
            "m.hgl:13:29 name/name.captured FN-14",
            "m.hgl:14:21 type/function.value FN-17",
            "m.hgl:14:24 name/name.duplicate UNIT-12",
            "m.hgl:14:31 name/name.duplicate UNIT-12",
            "m.hgl:15:22 type/function.value FN-17",
            // A function is no result either.
            "m.hgl:15:31 type/function.value FN-17",
            "m.hgl:15:48 name/name.captured FN-14",
        ]
    );
}

/// FN-14: an enclosing `var` parameter names a place. A `let` of that
/// parameter can be captured as the value read when the `let` was bound.
#[test]
fn an_anonymous_function_captures_the_snapshot_of_a_var_parameter() {
    let checked = module(concat!(
        "const fn direct(var count: i64) -> i64 => (fn() -> i64 => count)()\n",
        "operator choose(value: i64) -> i64\n",
        "impl const fn choose(var value: i64) -> i64 => (fn() -> i64 => value)()\n",
        "const fn snapshot(var count: i64) -> i64 {\n",
        "    let saved = count\n",
        "    count += 1\n",
        "    return (fn() -> i64 => saved)()\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:59 name/name.captured FN-14",
            "m.hgl:4:64 name/name.captured FN-14",
        ],
        "{}",
        checked.report
    );
}

// ---- TST-1 and TST-2: the test scope ----

/// TST-1: "A named test sees module-private declarations", and the
/// helpers of the module's test scope. TST-2: "Production cannot refer to
/// test-only declarations."
#[test]
fn production_names_no_test_only_declaration() {
    let checked = check(&[
        (
            "a.hgl",
            concat!(
                "module m\n",
                "const fn private() -> i64 => 1\n",
                "const fn production() -> Fixture => helper()\n",
                "test uses_both { assert helper().x == private() }\n",
            ),
        ),
        (
            "b.hgl",
            concat!(
                "module m part tests\n",
                "test {\n",
                "    struct Fixture { x: i64 }\n",
                "    const fn helper() -> Fixture => Fixture(x: private())\n",
                // A local may hide a test-scope declaration in a test helper.
                "    const fn clash() -> i64 {\n        let helper = 1\n        return helper\n    }\n",
                "}\n",
                "const fn free() -> i64 {\n    let helper = 1\n    return helper\n}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "a.hgl:3:26 name/name.test_only TST-2",
            "a.hgl:3:37 name/name.test_only TST-2",
            "b.hgl:6:13 warning/name.hides_declaration UNIT-12",
        ]
    );
}

/// UNIT-10 and CTRL-12: both statement loops call the parameter and bind
/// the returned list's elements as ordinary iteration names.
#[test]
fn arg_keys_parameter_resolves_in_statement_loop_domains() {
    let checked = module(concat!(
        "const fn first(arg_keys: const fn(i64) -> list<i64>) -> i64 {\n",
        "    for row in arg_keys(1) {\n",
        "        return row\n",
        "    }\n",
        "    for row in (arg_keys(1)) {\n",
        "        return row\n",
        "    }\n",
        "    return 0\n",
        "}\n",
    ));
    assert_eq!(
        uses(&checked, "m"),
        [
            "arg_keys 3:16 -> Parameter",
            "row 4:16 -> Iteration",
            "arg_keys 6:17 -> Parameter",
            "row 7:16 -> Iteration",
        ]
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-10, FN-17 and EXPR-5: a bound call checks its argument
/// against the callback parameter, including when the domain is grouped.
#[test]
fn arg_keys_parameter_checks_statement_loop_call_arguments() {
    let checked = module(concat!(
        "const fn probe(arg_keys: const fn(i64) -> list<i64>) {\n",
        "    for row in arg_keys(\"wrong\") {}\n",
        "    for row in (arg_keys(\"wrong\")) {}\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:25 type/type.mismatch EXPR-5",
            "m.hgl:4:26 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

// ---- UNIT-2: aliases ----

/// UNIT-2: "an alias qualifies a public interface with `alias::name`."
#[test]
fn an_alias_qualifies_a_public_declaration() {
    let checked = check(&[
        (
            "lib.hgl",
            concat!(
                "module lib\n",
                "export const fn shared() -> i64 => 1\n",
                "export struct Quote { bid: f64 }\n",
                "const fn hidden() -> i64 => 1\n",
            ),
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use lib as l\n",
                "use lib::{shared}\n",
                "const fn uses(quote: l::Quote) -> i64 {\n",
                "    let a = l::shared() + shared()\n",
                "    let b = l::hidden()\n",
                "    let c = l::missing()\n",
                // An alias names nothing by itself.
                "    let d = l\n",
                // And only an alias goes before `::`.
                "    let e = shared::thing() + quote::bid + nothing::at_all()\n",
                "    return a\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:16 module/import.private UNIT-2",
            "m.hgl:7:16 name/import.unknown_name UNIT-2",
            "m.hgl:8:13 name/alias.unqualified UNIT-2",
            "m.hgl:9:13 name/alias.unknown UNIT-2",
            "m.hgl:9:31 name/alias.unknown UNIT-2",
            "m.hgl:9:44 name/alias.unknown UNIT-2",
        ]
    );
    assert_eq!(
        uses(&checked, "m")[..4],
        [
            "Quote 4:25 -> lib struct",
            "shared 5:16 -> lib value function",
            "shared 5:27 -> lib value function",
            "a 10:12 -> Let",
        ]
    );
    assert_eq!(checked.prelude_names("m"), NONE);
}

/// UNIT-2, CTRL-12, GEN-17: a qualified loop domain resolves its
/// exported function and binds a list element as an ordinary iteration name.
#[test]
fn arg_keys_alias_resolves_exported_loop_domain() {
    let checked = check(&[
        (
            "feeds.hgl",
            "module feeds\nexport const fn rows() -> list<i64> => [1]\n",
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use feeds as arg_keys\n",
                "const fn first() -> i64 {\n",
                "    for row in arg_keys::rows() {\n",
                "        return row\n",
                "    }\n",
                "    return 0\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        uses(&checked, "m"),
        ["rows 4:26 -> feeds value function", "row 5:16 -> Iteration"]
    );
}

/// UNIT-2, CTRL-12, GEN-17: a qualified loop domain checks the alias
/// and requires a public declaration for the named function.
#[test]
fn arg_keys_alias_reports_qualified_lookup_errors_in_loop_domains() {
    let checked = check(&[
        (
            "feeds.hgl",
            "module feeds\nconst fn rows() -> list<i64> => [1]\n",
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use feeds as arg_keys\n",
                "const fn probe() {\n",
                "    for row in arg_keys::rows() {}\n",
                "    for row in (arg_keys::missing()) {}\n",
                "}\n",
            ),
        ),
        (
            "unknown.hgl",
            "module unknown\nconst fn probe() {\n    for row in (arg_keys::rows()) {}\n}\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:26 module/import.private UNIT-2",
            "m.hgl:5:27 name/import.unknown_name UNIT-2",
            "unknown.hgl:3:17 name/alias.unknown UNIT-2",
        ],
        "{}",
        checked.report
    );
}

// ---- GEN-1 and GEN-14: generics ----

/// GEN-8 and GEN-14: a request names a callable and checks its written
/// argument kinds. An underscore keeps a slot open.
#[test]
fn an_instantiate_request_checks_its_target_and_written_arguments() {
    let checked = module(concat!(
        "operator choose<T>(value: T) -> i64\n",
        "operator pair<T, U>(first: T, second: U) -> i64\n",
        "operator sized<const N: i64>(value: i64) -> i64\n",
        "const value: i64 = 7\n",
        "instantiate choose<7>\n",
        "instantiate choose<i64, str>\n",
        "instantiate value<i64>\n",
        "instantiate pair<i64, _>, choose<i64>, sized<4>\n",
        "instantiate sized<i64>\n",
        "instantiate missing<i64>\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:20 type/generic.argument_kind GEN-14",
            "m.hgl:7:13 type/generic.argument_count GEN-8",
            "m.hgl:8:13 type/generic.invalid_application GEN-8",
            "m.hgl:9:27 operator/operator.no_candidate GEN-8",
            "m.hgl:9:40 operator/operator.no_candidate GEN-8",
            "m.hgl:10:19 type/generic.argument_kind GEN-14",
            "m.hgl:11:13 name/name.unknown UNIT-10",
        ]
    );
}

/// GEN-8, GEN-13 and EXPR-5: an `instantiate` request checks dependent value
/// parameter types—including nested compound types such as `list<T>`,
/// `list<T, N>`, `tuple<T, str>`, and `T?`—regardless of whether the type or
/// size parameter is declared before or after the value parameter. Open `_`
/// slots and omitted trailing parameters leave only the open part unconstrained.
#[test]
fn an_instantiate_request_checks_dependent_value_types_in_any_order() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "const BAD_LIST: list<str> = [\"wrong\"]\n",
        "const GOOD_LIST: list<i64> = [1, 2]\n",
        "const LABEL: str = \"x\"\n",
        "operator width<T, const Factors: list<T>>(value: T) -> i64\n",
        "operator width_rev<const Factors: list<T>, T>(value: T) -> i64\n",
        "const fn fixed<const V: T, T>(x: T) -> T => x\n",
        "operator fixed_list<T, const N: i64, const Items: list<T, N>>(x: T) -> i64\n",
        "operator fixed_list_rev<const Items: list<T, N>, T, const N: i64>(x: T) -> i64\n",
        "const fn chain<const Items: list<T, N>, const N: T, T>(x: T) -> i64 => 0\n",
        "operator tagged<T, const Pair: tuple<T, str>>(x: T) -> i64\n",
        "operator maybe<T, const Fallback: T?>(x: T) -> i64\n",
        // Earlier T in `list<T>` (the #1018 review reproducer and controls).
        "instantiate width<i64, [\"wrong\"]>\n",
        "instantiate width<i64, BAD_LIST>\n",
        "instantiate width<i64, [1, 2]>, width<i64, GOOD_LIST>, width<f64, [1, 2]>, width<i64, []>\n",
        "instantiate width<_, [\"wrong\"]>\n",
        "instantiate width<_, 7>\n",
        // Later T in `list<T>` and direct `const V: T`.
        "instantiate width_rev<[\"wrong\"], i64>\n",
        "instantiate width_rev<[1, 2], i64>, width_rev<[\"wrong\"], _>\n",
        "instantiate width_rev<7, _>\n",
        "instantiate fixed<\"x\", i64>\n",
        "instantiate fixed<LABEL, i64>\n",
        "instantiate fixed<4, i64>, fixed<1, f64>, fixed<LABEL, str>, fixed<\"x\", _>, fixed<\"x\">\n",
        "instantiate fixed<.fast, Mode>, fixed<.fast, _>\n",
        "instantiate fixed<.nope, Mode>\n",
        "instantiate fixed<.fast, i64>\n",
        // Dependent list size `list<T, N>` in forward, reverse, and chained order.
        "instantiate fixed_list<i64, 2, [1, 2, 3]>\n",
        "instantiate fixed_list<i64, 2, [\"a\", \"b\"]>\n",
        "instantiate fixed_list<i64, 2, [1, 2]>, fixed_list<i64, _, [1, 2, 3]>\n",
        "instantiate fixed_list<_, 2, [\"a\", \"b\", \"c\"]>\n",
        "instantiate fixed_list_rev<[1, 2, 3], i64, 2>\n",
        "instantiate fixed_list_rev<[1, 2], i64, 2>\n",
        "instantiate chain<[1, 2, 3], 2, i64>\n",
        "instantiate chain<[1, 2], 2, i64>\n",
        // Compound tuple and nullable dependent value types.
        "instantiate tagged<i64, (\"wrong\", \"ok\")>\n",
        "instantiate tagged<_, (\"wrong\", 7)>\n",
        "instantiate tagged<i64, (1, \"ok\")>, tagged<_, (\"wrong\", \"ok\")>\n",
        "instantiate maybe<i64, \"wrong\">\n",
        "instantiate maybe<i64, null>, maybe<i64, 1>, maybe<_, \"wrong\">\n",
        "impl const fn width<T, const Factors: list<T>>(value: T) -> i64 => 0\n",
        "impl const fn width_rev<const Factors: list<T>, T>(value: T) -> i64 => 0\n",
        "impl const fn fixed_list<T, const N: i64, const Items: list<T, N>>(x: T) -> i64 => 0\n",
        "impl const fn fixed_list_rev<const Items: list<T, N>, T, const N: i64>(x: T) -> i64 => 0\n",
        "impl const fn tagged<T, const Pair: tuple<T, str>>(x: T) -> i64 => 0\n",
        "impl const fn maybe<T, const Fallback: T?>(x: T) -> i64 => 0\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:24 type/type.mismatch EXPR-5",
            "m.hgl:15:24 type/type.mismatch EXPR-5",
            "m.hgl:18:22 type/type.mismatch EXPR-5",
            "m.hgl:19:23 type/type.mismatch EXPR-5",
            "m.hgl:21:23 type/type.mismatch EXPR-5",
            "m.hgl:22:19 type/type.mismatch EXPR-5",
            "m.hgl:23:19 type/type.mismatch EXPR-5",
            "m.hgl:26:19 name/member.unknown TYPE-7",
            "m.hgl:27:19 type/enum.context_type TYPE-7",
            "m.hgl:28:32 type/type.mismatch EXPR-5",
            "m.hgl:29:32 type/type.mismatch EXPR-5",
            "m.hgl:31:30 type/type.mismatch EXPR-5",
            "m.hgl:32:28 type/type.mismatch EXPR-5",
            "m.hgl:34:19 type/type.mismatch EXPR-5",
            "m.hgl:36:25 type/type.mismatch EXPR-5",
            "m.hgl:37:23 type/type.mismatch EXPR-5",
            "m.hgl:39:24 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// FN-4, GEN-8, GEN-10 and GEN-14: `instantiate` checks paired callables
/// (admitting a request when at least one role accepts it, and rejecting when
/// neither does) as well as positional pack cardinalities and non-writable
/// named packs.
#[test]
fn an_instantiate_request_checks_paired_and_pack_callables() {
    let checked = module(concat!(
        // Paired callables with identical, disjoint, and differing arities.
        "const fn both_types<T>(x: T) -> T => x\n",
        "fn both_types<T>(x: T) -> T => x\n",
        "const fn split_kind<T>(x: T) -> T => x\n",
        "fn split_kind<const N: i64>(x: i64) -> i64 => x\n",
        "const fn split_arity<T>(x: T) -> T => x\n",
        "fn split_arity<T, U>(x: T, y: U) -> T => x\n",
        "const fn both_dep<T, const Factors: list<T>>(x: T) -> i64 => 0\n",
        "fn both_dep<T, const Factors: list<T>>(x: T) -> i64 => 0\n",
        // Positional bounded packs and non-writable named packs.
        "const fn bounded<T, ...Ts{1:2}>(x: T, items: ...Ts) -> i64 => 0\n",
        "const fn exact_two<...Ts{2}>(items: ...Ts) -> i64 => 0\n",
        "const fn named_only<T, ...Fields>(x: T, named: ...{Fields}) -> i64 => 0\n",
        // Valid paired requests.
        "instantiate both_types<i64>, both_types<_>\n",
        "instantiate split_kind<i64>, split_kind<7>, split_kind<Type>\n",
        "instantiate split_arity<i64>, split_arity<i64, str>\n",
        "instantiate both_dep<i64, [1, 2]>\n",
        // Invalid paired requests (rejected by both roles).
        "instantiate both_types<7>\n",
        "instantiate both_types<i64, str>\n",
        "instantiate split_arity<i64, str, bool>\n",
        "instantiate both_dep<i64, [\"wrong\"]>\n",
        // Valid pack requests (shortened, open `_`, and within bounds).
        "instantiate bounded<i64>, bounded<i64, _>, bounded<i64, str>, bounded<i64, str, bool>\n",
        "instantiate exact_two<_>, exact_two<i64, _>, exact_two<i64, str>\n",
        "instantiate named_only<i64>\n",
        // Invalid pack requests (overflow, underflow without hole, wrong kind, named pack).
        "instantiate bounded<i64, str, bool, f64>\n",
        "instantiate bounded<i64, 7>\n",
        "instantiate exact_two<i64>\n",
        "instantiate exact_two<i64, str, bool>\n",
        "instantiate named_only<i64, str>\n",
        // A named constant admits the value role alone.
        "const size: i64 = 2\n",
        "instantiate split_kind<size>\n",
        "instantiate both_types<size>\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:17:24 type/generic.argument_kind GEN-14",
            "m.hgl:18:13 type/generic.argument_count GEN-8",
            "m.hgl:19:13 type/generic.argument_count GEN-8",
            "m.hgl:20:27 type/type.mismatch EXPR-5",
            "m.hgl:24:13 type/pack.cardinality GEN-10",
            "m.hgl:25:26 type/generic.argument_kind GEN-14",
            "m.hgl:26:13 type/pack.cardinality GEN-10",
            "m.hgl:27:13 type/pack.cardinality GEN-10",
            "m.hgl:28:13 type/generic.argument_count GEN-8",
            "m.hgl:31:24 type/generic.argument_kind GEN-14",
        ],
        "{}",
        checked.report
    );
}

/// GEN-8, ERR-9: a request that neither role of a pair admits is recorded for
/// none each time it is read, into a sink that has the report too, and is told
/// once. One that both admit is recorded for both.
#[test]
fn a_rejected_paired_request_is_not_recorded_each_time_it_is_read() {
    let text = concat!(
        "module m\n",
        "const fn split_arity<T>(x: T) -> T => x\n",
        "fn split_arity<T, U>(x: T, y: U) -> T => x\n",
        "instantiate split_arity<i64>\n",
        "instantiate split_arity<i64, str, bool>\n",
    );
    common::read_twice(text, "generic.argument_count", |module, read| {
        let given: Vec<usize> = (module.instantiation_checks.iter())
            .map(|check| check.arguments.len())
            .collect();
        assert_eq!(given, [1, 1], "read {read}");
    });
}

/// EXPR-9, GEN-8, ERR-9: a paired `instantiate` request whose dictionary
/// constant repeats a key is rejected for both roles on every read and enters
/// no instantiation check.
#[test]
fn a_rejected_paired_dictionary_request_is_not_recorded_each_time_it_is_read() {
    let text = concat!(
        "module m\n",
        "const fn f<const D: dict<str, i64>>(x: i64) -> i64 => x\n",
        "fn f<const D: dict<str, i64>>(x: i64) -> i64 => x\n",
        "instantiate f<{\"a\": 1, \"a\": 2}>\n",
    );
    common::read_twice(text, "dict.duplicate_key", |module, read| {
        assert!(module.instantiation_checks.is_empty(), "read {read}");
    });
}

/// UNIT-10: Pack-view names used as values or types need ordinary bindings.
#[test]
fn unbound_pack_view_names_are_reported_outside_view_calls() {
    let checked = module(concat!(
        "const fn bad_types() -> i64 => types\n",
        "const fn bad_schemas() -> i64 => schemas\n",
        "const fn bad_type_name(value: types) {}\n",
        "const fn bad_schema_name(value: schemas) {}\n",
        "const fn bad_call() -> i64 => types()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:32 name/name.unknown UNIT-10",
            "m.hgl:3:34 name/name.unknown UNIT-10",
            "m.hgl:4:31 name/name.unknown UNIT-10",
            "m.hgl:5:33 name/name.unknown UNIT-10",
            "m.hgl:6:31 name/name.unknown UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-10 and GEN-10: An unbound runtime view is unknown in a requirement.
#[test]
fn a_schema_view_is_unknown_in_an_uncalled_requirement() {
    let checked = module(concat!(
        "const fn misplaced<...Ts>(args: ...Ts) -> i64\n",
        "    requires each T in schemas(args) { T == i64 } => 1\n",
        "const fn grouped<...Ts>(args: ...Ts) -> i64\n",
        "    requires each T in ((schemas))(args) { T == i64 } => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:24 name/name.unknown UNIT-10",
            "m.hgl:5:26 name/name.unknown UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-10 and GEN-10: Pack-view calls can use their language meaning.
#[test]
fn pack_view_calls_need_no_binding_in_their_contexts() {
    let checked = module(concat!(
        "const fn all<...Ts>(args: ...Ts) -> i64\n",
        "    requires each T in (types(Ts)) { T == i64 } => 1\n",
        "const fn some<...Ts>(args: ...Ts) -> i64\n",
        "    requires any T in types(Ts) { T == i64 } => 1\n",
        "const fn borrow<...Ts>(args: ...{Ts}) {\n",
        "    schemas(args)\n",
        "    ((schemas))(args)\n",
        "}\n",
        "const fn use_views() -> i64 {\n",
        "    borrow(item: 1)\n",
        "    return all(1) + some(true, 1)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-1: "Generic scope covers the whole declaration": the signature,
/// the constraints, the body. An `each` constraint binds its name inside
/// its braces.
#[test]
fn generic_scope_covers_the_whole_declaration() {
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "operator total<T, ...Ts, const N: i64>(first: T, rest: ...Ts) -> Box<T>\n",
        "    requires each U in types(Ts) { comparable(U, T) } && N == 3\n",
        "    properties<i64> { identity = N }\n",
        "impl fn total<T>(first: T, rest: ...T) -> Box<T> => Box<T>(value: first)\n",
        "instantiate total<i64, _>\n",
        // `U` is bound only inside its braces, and takes no name around
        // them.
        "fn outside<T, ...Ts>(value: T) requires each T in types(Ts) { numeric(T) } && comparable(U) {}\n",
        // The generic parameters are in scope of one another, whatever
        // their order: the type of `N` is the `T` after it.
        "fn ordered<const N: T, T>(value: T) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            // UNIT-10: nothing binds `comparable`, `numeric`, or the
            // `U` outside the braces its `each` binds it in. `types`
            // is a form of the language, and is not reported.
            "m.hgl:4:36 name/name.unknown UNIT-10",
            "m.hgl:8:46 name/name.duplicate UNIT-12",
            "m.hgl:8:63 name/name.unknown UNIT-10",
            "m.hgl:8:79 name/name.unknown UNIT-10",
            "m.hgl:8:90 name/name.unknown UNIT-10",
        ]
    );
    assert_eq!(
        checked.prelude_names("m"),
        ["types", "comparable", "numeric", "U"]
    );
    let ordered: Vec<String> = uses(&checked, "m")
        .into_iter()
        .filter(|line| line.contains(" 9:"))
        .collect();
    assert_eq!(
        ordered,
        ["T 9:21 -> GenericParameter", "T 9:34 -> GenericParameter"]
    );
    let total: Vec<String> = uses(&checked, "m")
        .into_iter()
        .filter(|line| line.starts_with("total") || line.starts_with("N "))
        .collect();
    assert_eq!(
        total,
        [
            "N 4:58 -> GenericParameter",
            "N 5:34 -> GenericParameter",
            "total 7:13 -> m operator",
        ]
    );
}

/// GEN-14: "directly following (LEX-27) a name resolved to a generic type
/// in an expression, `<` opens generic arguments rather than a
/// comparison ... Reject an invalid application without comparison
/// fallback. Ordinary `<` and `>` do not order type names."
#[test]
fn a_generic_types_name_decides_an_undecided_constructor() {
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "struct Plain { value: i64 }\n",
        "const fn decide(a: i64, b: i64, c: i64) -> bool {\n",
        // Both readings parse. `Box` is a generic type: a constructor,
        // whose fields are then given by name (TYPE-5).
        "    let made = Box<Plain>(c)\n",
        // `a` is a parameter: comparisons.
        "    let compared = a<b>(c)\n",
        // `Plain` is a type with no generic parameters: comparisons.
        "    let plain = Plain<b>(c)\n",
        // Nothing binds `unknown` (UNIT-10): the decision is not made.
        "    let open = unknown<b>(c)\n",
        // A generic type before a `<` that opens no arguments.
        "    let ordered = Box < a\n",
        "    return compared\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:27 type/argument.unexpected TYPE-5",
            // EXPR-1: the second comparison takes the first one's bool.
            "m.hgl:6:23 operator/operator.no_candidate OPS-2",
            "m.hgl:7:17 type/type.mismatch GEN-13",
            "m.hgl:7:24 operator/operator.no_candidate OPS-2",
            "m.hgl:8:16 name/name.unknown UNIT-10",
            "m.hgl:9:19 type/generic.invalid_application GEN-14",
        ]
    );
    let decisions: Vec<(u64, Option<bool>)> = checked
        .program
        .module("m")
        .unwrap()
        .decisions
        .iter()
        .map(|decision| {
            (
                checked
                    .sources
                    .file(decision.at.file)
                    .line_col(decision.at.span.start)
                    .line,
                decision.constructor,
            )
        })
        .collect();
    assert_eq!(
        decisions,
        [
            (5, Some(true)),
            (6, Some(false)),
            (7, Some(false)),
            (8, None)
        ]
    );
    assert_eq!(checked.prelude_names("m"), ["unknown"]);
}

/// GEN-14 and LEX-27: an adjacent `<` opens a generic callable's
/// arguments. A spaced comparison and a local value keep their reading,
/// and a function compared there is read as a value (FN-17).
#[test]
fn adjacent_less_than_starts_a_generic_callable_application() {
    let checked = module(concat!(
        "const fn alpha<T>(value: T) -> T => value\n",
        "operator beta<T>(value: T) -> T\n",
        "impl const fn beta<T>(value: T) -> T => value\n",
        "const fn wrong_fn(x: i64) -> bool => alpha<x\n",
        "const fn wrong_op(x: i64) -> bool => beta<x\n",
        "const fn spaced(x: i64) -> bool => alpha < x\n",
        "const fn shadow(alpha: i64, x: i64) -> bool => alpha<x\n",
        "const fn applied() -> i64 => alpha<i64>(beta<i64>(2))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:38 type/generic.invalid_application GEN-14",
            "m.hgl:6:38 type/generic.invalid_application GEN-14",
            "m.hgl:7:36 type/function.value FN-17",
        ]
    );
}

/// GEN-14 and LEX-27: a spaced `<` compares within a generic argument.
/// A bare `>` closes the list, while a parenthesized `>` compares.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn comparisons_inside_generic_value_arguments() {
    for argument in [
        "2 < 3",
        "(limit < 3)",
        "limit >= 1",
        "limit == 2",
        "(limit > 1)",
        "limit < 3",
    ] {
        let checked = module(&format!(
            "const limit: i64 = 2\n\
             const fn flagged<const on: bool>() -> bool => on\n\
             test check_value {{ assert flagged<{argument}>() }}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{argument}");
    }
}

/// GEN-14, condition 2, and GEN-14c: an attached `<` after a value's name
/// compares inside an argument list, and leaves the `>` to the list.
#[test]
fn an_attached_comparison_leaves_the_closer_to_the_argument_list() {
    let checked = module(concat!(
        "const limit: i64 = 2\n",
        "struct F<const on: bool> { v: i64 }\n",
        "const fn flagged<const on: bool>() -> bool => on\n",
        "const fn left<const on: bool, const n: i64>() -> i64 => n\n",
        "const fn right<const n: i64, const on: bool>() -> i64 => n\n",
        "const fn plain() -> bool => flagged<limit<3>()\n",
        "const fn generic<const n: i64>() -> bool => flagged<n<3>()\n",
        "const fn made() -> i64 => F<limit<3>(v: 1).v\n",
        "const fn first() -> i64 => left<limit<3, 4>()\n",
        "const fn last() -> i64 => right<4, limit<3>()\n",
        "const fn typed(f: F<limit<3>) -> i64 => f.v\n",
        "instantiate flagged<limit<3>\n",
        "const fn used() -> bool => generic<1>()\n",
        // Another element after the call.
        "const fn listed_calls() -> list<bool> => [flagged<limit<3>(), true]\n",
        "const fn two_calls() -> list<bool> => [flagged<limit<3>(), flagged<limit<4>()]\n",
        "const fn many<const on: bool, const a: i64, const b: i64, const c: i64, const d: i64, \
         const e: i64, const f: i64, const g: i64, const h: i64, const i: i64, const j: i64, \
         const k: i64, const l: i64, const m: i64, const n: i64, const o: i64, const p: i64>\
         () -> i64 => p\n",
        "const fn seventeen() -> i64 => \
         many<limit<3, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16>()\n",
        // A name that is no generic one compares, whatever follows it.
        "const fn value(a: i64, b: i64, c: i64) -> bool => a<b && b<c\n",
        "const fn call<const k: i64>(n: i64) -> i64 => n + k\n",
        "const fn beside(a: i64) -> bool => a<call<limit>(3)\n",
        "const fn listed(a: i64) -> list<bool> => [a<limit, a<call<limit>(3)]\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // A generic call beside the comparison, or inside it, is still one, and
    // its value is the argument's, however it is written (GEN-8, #4908).
    for argument in [
        "count<i64>(3) + limit<3",
        "(count<i64>(3) + limit < 3)",
        "limit<count<i64>(3)",
        "(limit < count<i64>(3))",
    ] {
        let checked = module(&format!(
            "const limit: i64 = 2\n\
             const fn flagged<const on: bool>() -> bool => on\n\
             const fn count<T>(n: i64) -> i64 => n\n\
             const fn a() -> bool => flagged<{argument}>()\n"
        ));
        assert_eq!(checked.summary(), NONE, "{argument}\n{}", checked.report);
    }
}

/// GEN-14c sets no bound on the comparisons of one list, and LEX-27 leaves a
/// `(` that stands apart to no call.
#[test]
fn many_attached_comparisons_leave_the_closer_to_the_argument_list() {
    for count in [17, 40] {
        let each = |entry: &dyn Fn(usize) -> String| {
            let entries: Vec<String> = (0..count).map(entry).collect();
            entries.join(", ")
        };
        let constants: String = (0..count)
            .map(|at| format!("const limit{at}: i64 = {at}\n"))
            .collect();
        let parameters = each(&|at| format!("const on{at}: bool"));
        let compared = each(&|at| format!("limit{at}<3"));
        let checked = module(&format!(
            "{constants}\
             struct FlagsForTest<{parameters}> {{ v: i64 }}\n\
             const fn flagged<{parameters}>() -> bool => on0\n\
             const fn call<const k: i64>(n: i64) -> i64 => n + k\n\
             const fn one() -> bool => flagged<{compared}>()\n\
             const fn listed() -> list<bool> => [flagged<{compared}>(), true]\n\
             const fn typed(m: FlagsForTest<{compared}>) -> i64 => m.v\n\
             const fn beside() -> list<bool> => [{compared}, limit0<call<limit1>(3)]\n\
             instantiate flagged<{compared}>\n"
        ));
        assert_eq!(checked.summary(), NONE, "{count}\n{}", checked.report);
    }
    let checked = module(concat!(
        "const limit: i64 = 2\n",
        "const fn count_of<const on: bool>() -> i64 => 1\n",
        "const fn apart(other: i64) -> bool => count_of<limit<3>() > (other)\n",
        "const fn listed(other: i64) -> list<bool> => [count_of<limit<3>() > (other), true]\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-14 condition 2, GEN-14c, LEX-27: the name inside the list
/// decides which call owns the first `>()`.
#[test]
fn a_comparison_after_a_generic_call_keeps_its_parenthesized_operand() {
    use hgl_analyser::hir::{BinaryOperator, ExprKind, Stmt};

    // EXPR-1: arithmetic before the comparison belongs to its left operand.
    for tail in ["", " + 1", " + (1)"] {
        let checked = module(&format!(
            "const limit: i64 = 2\n\
        const fn count_of<const on: bool>() -> i64 => 1\n\
        const fn tight(other: i64) -> bool => count_of<limit<3>(){tail} >(other)\n"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        let Some(Stmt::Return {
            value: Some(value), ..
        }) = common::body(&checked, "tight").statements.last()
        else {
            panic!("expected a return")
        };
        let (operator, left, _) = value.kind.binary().expect("outer comparison");
        assert_eq!(operator, BinaryOperator::Greater);
        let call = if tail.is_empty() {
            left
        } else {
            let (operator, call, _) = left.kind.binary().expect("sum before comparison");
            assert_eq!(operator, BinaryOperator::Add);
            call
        };
        let ExprKind::Call { arguments, .. } = &call.kind else {
            panic!("expected count_of")
        };
        assert!(arguments.is_empty());
    }

    // GEN-8: a generic inner call stays an application, and its value is
    // the constant argument (#4908).
    let nested = module(concat!(
        "const fn limit<const n: i64>() -> bool => n < 4\n",
        "const fn count_of<const on: bool>(value: i64) -> i64 => value\n",
        "const fn tight(other: i64) -> i64 => count_of<limit<3>() >(other)\n",
    ));
    assert_eq!(nested.summary(), NONE, "{}", nested.report);
}

/// GEN-14: attached comparisons before an attached call in one list keep
/// their reading, however many there are.
#[test]
fn attached_comparisons_stand_before_an_attached_application() {
    for count in [1, 2, 5, 15, 16, 17, 40] {
        let compared = "a<limit, ".repeat(count);
        let made: String = (0..count)
            .map(|at| format!("make<Key, Val>({at}), "))
            .collect();
        let checked = module(&format!(
            "const limit: i64 = 2\n\
             const fn call<const k: i64>(n: i64) -> i64 => n + k\n\
             struct Key {{ k: i64 }}\nstruct Val {{ v: i64 }}\n\
             const fn make<T, U>(n: i64) -> bool => n == 0\n\
             const fn both<const p: i64, const q: i64>(n: i64) -> i64 => n + p + q\n\
             const fn e(a: i64) -> list<bool> => [{compared}a<call<limit>(3)]\n\
             const fn f(a: i64) -> list<bool> => [{compared}a<both<limit, limit>(3)]\n\
             const fn g(a: i64) -> list<bool> => [a<limit, {made}a<call<limit>(3)]\n\
             const fn i(a: i64) -> list<bool> => [{compared}{made}a<limit]\n"
        ));
        assert_eq!(checked.summary(), NONE, "{count}\n{}", checked.report);
    }
}

/// GEN-14, condition 3: an invalid application is not read again as a
/// comparison, so the comparisons after its name report nothing more.
#[test]
fn an_invalid_application_reports_no_comparison() {
    for (result, body) in [
        ("bool", "flagged<limit > 1>()"),
        ("i64", "flagged<limit > 1>()"),
        ("i64", "count<3"),
        ("i64", "Box < 3"),
        ("i64", "count<3 == 4"),
        ("i64", "count<3 > \"a\""),
    ] {
        let checked = module(&format!(
            "const limit: i64 = 2\n\
             struct Box<T> {{ value: T }}\n\
             const fn count<T>(n: i64) -> i64 => n\n\
             const fn flagged<const on: bool>() -> bool => on\n\
             const fn a() -> {result} => {body}\n\
             const fn b() -> bool {{\nlet x = {body}\nreturn true\n}}\n\
             fn c(ts: i64) -> i64 {{\nlet x = {body}\nreturn ts\n}}\n"
        ));
        let codes: Vec<&str> = checked.findings.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(
            codes, ["type/generic.invalid_application"; 3],
            "{body}\n{}",
            checked.report
        );
    }
    // A construction is a value: comparing it is no application.
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "const fn a() -> bool => Box<i64>(value: 1) < 3\n",
    ));
    let codes: Vec<&str> = checked.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        checked.report
    );
    // What the operands report themselves is kept.
    let checked = module(concat!(
        "const fn count<T>(n: i64) -> i64 => n\n",
        "const fn a() -> i64 => count<(1 + \"a\")\n",
    ));
    let codes: Vec<&str> = checked.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(
        codes,
        [
            "type/generic.invalid_application",
            "operator/operator.no_candidate"
        ],
        "{}",
        checked.report
    );
}

/// GEN-14, condition 3: a rejected application in a generic call argument
/// has no additional constant-evaluation diagnostic.
#[test]
fn a_rejected_application_in_a_generic_call_argument_reports_once() {
    let checked = module(concat!(
        "const limit: i64 = 2\n",
        "const fn count<T>(n: i64) -> i64 => n\n",
        "const fn flagged<const on: bool>() -> bool => on\n",
        "const fn a() -> bool => flagged<count<3>()\n",
        "const fn b() -> bool => flagged<(count<3)>()\n",
        "const fn c() -> bool => flagged<limit<3>()\n",
        "const fn d() -> bool => flagged<(count<3 > 1)>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:33 type/generic.invalid_application GEN-14",
            "m.hgl:6:34 type/generic.invalid_application GEN-14",
            "m.hgl:8:34 type/generic.invalid_application GEN-14",
        ],
        "{}",
        checked.report
    );
}

/// GEN-14: a qualified application uses the resolved callable and the
/// `<` adjoining its final identifier.
#[test]
fn a_qualified_generic_callable_does_not_fall_back_to_comparison() {
    let checked = check(&[
        (
            "lib.hgl",
            concat!(
                "module lib\n",
                "export const fn alpha<T>(value: T) -> T => value\n",
                "export operator beta<T>(value: T) -> T\n",
                "impl const fn beta<T>(value: T) -> T => value\n",
            ),
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use lib as l\n",
                "const fn wrong_fn(x: i64) -> bool => l::alpha<x\n",
                "const fn wrong_op(x: i64) -> bool => l::beta<x\n",
                "const fn spaced(x: i64) -> bool => l::alpha < x\n",
                "const fn applied() -> i64 => l::alpha<i64>(l::beta<i64>(2))\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:41 type/generic.invalid_application GEN-14",
            "m.hgl:4:41 type/generic.invalid_application GEN-14",
            "m.hgl:5:36 type/function.value FN-17",
        ]
    );
}

/// GEN-14: the same holds for a generic type reached as `alias::name`
/// or through a selective import.
#[test]
fn an_imported_generic_type_is_not_ordered_either() {
    let checked = check(&[
        (
            "lib.hgl",
            concat!(
                "module lib\n",
                "export struct Box<T> { value: T }\n",
                "export struct Unit { value: i64 }\n",
            ),
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use lib as l\n",
                "const fn first(a: i64) -> bool => l::Box < a\n",
                "const fn made(b: i64) -> l::Box<l::Unit> => l::Box<l::Unit>(b)\n",
            ),
        ),
        (
            "part.hgl",
            concat!(
                "module m part second\n",
                "use lib::{Box}\n",
                "const fn second(a: i64) -> bool => Box < a\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:38 type/generic.invalid_application GEN-14",
            // The constructor is decided, and its fields are then given
            // by name (TYPE-5).
            "m.hgl:4:61 type/argument.unexpected TYPE-5",
            "part.hgl:3:36 type/generic.invalid_application GEN-14",
        ]
    );
    let decisions: Vec<Option<bool>> = checked
        .program
        .module("m")
        .unwrap()
        .decisions
        .iter()
        .map(|decision| decision.constructor)
        .collect();
    assert_eq!(decisions, [Some(true)]);
}

// ---- Scopes of the other statements ----

/// UNIT-12, TIME-5: `state`, `cache` and `inject` bind in their block as
/// a local does, a `for` pattern binds for its body alone, and a native
/// contract's `inject` names stand in its declaration's scope.
#[test]
fn every_binding_form_binds_in_its_scope() {
    let checked = module(concat!(
        // CTRL-12: two names iterate a dictionary's keys and values.
        "fn node(value: i64, items: dict<i64, i64>) -> i64 {\n",
        "    state kept: i64 = 0\n",
        "    cache seen = kept\n",
        "    inject out, clock\n",
        "    start { kept = 1 }\n",
        "    when value == kept {\n",
        "        for index, item in items { seen = item + index }\n",
        "        return out\n",
        "    }\n",
        "    stop { seen = index }\n",
        "}\n",
        "native fn tick(clock: i64) -> i64\n",
        "native fn tick(clock: i64) -> i64 {\n    inject out, clock\n    when;\n}\n",
        "fn logger(kept: i64) {\n    state kept = 0\n    inject logger\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:19 name/name.unknown UNIT-10",
            "m.hgl:15:17 name/name.duplicate UNIT-5",
            "m.hgl:19:11 name/name.duplicate UNIT-12",
            "m.hgl:20:12 warning/name.hides_declaration UNIT-12",
        ]
    );
    // `index` is bound for the `for` body alone.
    assert_eq!(checked.prelude_names("m"), ["index"]);
}

// ---- TIME-8: capabilities ----

/// TIME-8: "The injectables are `out`, `logger`, `clock`, `scheduler`,
/// `alarm`, and `global_state`; `inject` names no other."
#[test]
fn inject_names_a_capability() {
    let checked = module(concat!(
        "fn node(value: i64) -> i64 {\n",
        "    inject out, logger, clock\n",
        "    inject scheduler, global_state\n",
        "    inject banana, value_store\n",
        "    when { return value }\n",
        "}\n",
        "native fn tick() -> i64\n",
        "native fn tick() -> i64 {\n    inject out, engine\n    when;\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:12 injectable/inject.unknown_capability TIME-8",
            "m.hgl:5:20 injectable/inject.unknown_capability TIME-8",
            "m.hgl:10:17 injectable/inject.unknown_capability TIME-8",
        ]
    );
    assert!(
        checked.report.contains(
            "`inject` names one of `out`, `logger`, `clock`, `scheduler`, `alarm`, `global_state`"
        ),
        "{}",
        checked.report
    );
    // The name that is no capability is bound all the same, and its kind
    // says so; a capability's says which it is.
    let kinds: Vec<_> = common::body(&checked, "node")
        .locals
        .iter()
        .filter_map(|local| {
            local
                .kind
                .injected()
                .map(|injected| (local.name.as_str(), injected))
        })
        .collect();
    use hgl_analyser::Injectable::{Clock, GlobalState, Logger, Out, Scheduler, Unknown};
    assert_eq!(
        kinds,
        [
            ("out", Out),
            ("logger", Logger),
            ("clock", Clock),
            ("scheduler", Scheduler),
            ("global_state", GlobalState),
            ("banana", Unknown),
            ("value_store", Unknown),
        ]
    );
}

/// The crate's list is TIME-8's, so a pin that changes the rule's list
/// fails here.
#[test]
fn the_capability_names_are_the_chapters_list() {
    let path = common::spec_root().join("hgl_spec/spec/language/temporal-model.md");
    let chapter = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    // The rule's first sentence, up to where it says the list is closed.
    let start = chapter
        .find("The injectables are")
        .expect("TIME-8 lists them");
    let end = chapter[start..]
        .find("`inject` names")
        .expect("TIME-8 closes the list")
        + start;
    // The names are the odd pieces: between a pair of backquotes.
    let listed: Vec<&str> = chapter[start..end].split('`').skip(1).step_by(2).collect();
    assert_eq!(listed, hgl_analyser::INJECTABLES);
}

/// TST-1 and TST-2: the names of a test's declarations are invisible to
/// every other test and to production, and may not take a visible name.
#[test]
fn test_local_declarations_do_not_escape_their_owner() {
    let checked = module(
        r#"const module_value: i64 = 1

test first {
    const hidden: i64 = 7
    struct Secret { value: i64 }
    enum Mode { private }
    operator rule(value: i64) -> i64
    impl const fn rule(value: i64) -> i64 => value
    assert rule(hidden) == hidden
}

test other {
    assert hidden == 7
    assert rule(1) == 1
    assert Mode.private == Mode.private
    let value: Secret = Secret(value: 7)
}

test collides {
    struct module_value { field: i64 }
    assert true
}

const fn outside() -> i64 => hidden
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:12 name/name.unknown UNIT-10",
            "m.hgl:15:12 name/name.unknown UNIT-10",
            "m.hgl:16:12 name/name.unknown UNIT-10",
            "m.hgl:16:28 name/name.unknown UNIT-10",
            "m.hgl:17:16 name/name.unknown UNIT-10",
            "m.hgl:17:25 name/name.unknown UNIT-10",
            "m.hgl:21:12 name/name.duplicate TST-2",
            "m.hgl:25:30 name/name.unknown UNIT-10",
        ]
    );
}

/// UNIT-10 and UNIT-7 resolve signature types and defaults before the
/// callable binds its formal parameters, including in an anonymous function.
#[test]
fn annotations_and_defaults_see_the_outer_scope() {
    let checked = module(
        r#"const n: i64 = 2
const fn seed() -> i64 => 11
const fn same_name(n: i64, items: list<f64, n>) -> list<f64, n> => items
const fn lambda() -> list<f64, 2> => (fn(n: i64, items: list<f64, n>) => items)(3, [1.0, 2.0])
const fn module_default(data: i64 = seed()) -> i64 => data
const fn prelude_default(answer: str = format("seed")) -> str => answer
const fn missing_formal(parameter: i64 = 1, value: i64 = parameter) -> i64 => value"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "name/default.formal_argument");
    let names = uses(&checked, "m");
    assert!(
        names
            .iter()
            .any(|used| used == "seed 6:37 -> m value function")
    );
    assert!(
        names
            .iter()
            .any(|used| used == "format 7:40 -> core operator")
    );
    assert_eq!(
        names
            .iter()
            .filter(|used| used.starts_with("n ") && used.ends_with("constant"))
            .count(),
        3,
        "{names:?}"
    );
}

/// UNIT-12 warns once at a function-typed binding hiding a function or
/// operator. ERR-10 silences it. Ordinary anonymous formals may hide too.
#[test]
fn function_bindings_call_the_binding_and_report_only_unsuppressed_warnings() {
    let checked = module(
        r#"const fn helper(value: i64) -> i64 => value + 1
const fn typed(helper: const fn(i64) -> i64) -> i64 => helper(7)
const fn module_target() -> i64 => helper(7)
const fn hidden_operator(add_: const fn(i64) -> i64) -> i64 => add_(7)
const fn anonymous_formal() -> i64 => (fn(helper: i64) => helper)(7)
@suppress_warning("name.hides_function")
const fn quiet(helper: const fn(i64) -> i64) -> i64 => helper(7)"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:16 warning/name.hides_function UNIT-12",
            "m.hgl:5:26 warning/name.hides_function UNIT-12",
        ],
        "{}",
        checked.report
    );

    let rejected = module(
        r#"const fn helper(value: i64) -> i64 => value
const fn call(helper: i64) -> i64 => helper(7)"#,
    );
    assert!(rejected.rejected);
    assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
    assert!(
        rejected
            .report
            .contains("function or operator is hidden by the binding"),
        "{}",
        rejected.report
    );
}

/// UNIT-2 and UNIT-12 use the ordinary nearest binding for a qualifier.
#[test]
fn a_lexical_binding_hides_an_import_alias_only_in_its_scope() {
    let checked = check(&[
        (
            "lib.hgl",
            "module lib\nexport const fn marker() -> i64 => 7\n",
        ),
        (
            "m.hgl",
            r#"module m
use lib as dep
const fn ordinary() -> i64 => dep::marker()
const fn bad(dep: i64) -> i64 => dep::marker()
const fn value(dep: i64) -> i64 => dep"#,
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:34 name/alias.unknown UNIT-2"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("parameter hides the alias"),
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("the alias is declared here"),
        "{}",
        checked.report
    );
}

/// UNIT-12, ERR-13: activation and result names are reserved. The rejected
/// activation parameter supplies no binding for the later use (UNIT-10).
#[test]
fn activation_and_result_forms_are_reserved_for_lexical_bindings() {
    let checked = module(
        r#"const fn reserved(scheduled: i64, modified: i64, valid: i64, ok: i64) -> i64 => scheduled
const fn local() -> i64 {
    let valid = 1
    return 1
}"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:19 name/name.duplicate UNIT-12",
            "m.hgl:2:35 name/name.duplicate UNIT-12",
            "m.hgl:2:50 name/name.duplicate UNIT-12",
            "m.hgl:2:62 name/name.duplicate ERR-13",
            "m.hgl:2:81 name/name.unknown UNIT-10",
            "m.hgl:4:9 name/name.duplicate UNIT-12",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-12 allows each lexical form to hide a module or prelude name.
#[test]
fn generic_configuration_iteration_and_storage_bindings_hide_module_names() {
    let checked = module(
        r#"const fn helper(value: i64) -> i64 => value + 100
const limit: i64 = 2
const kept: i64 = 1
const seen: i64 = 1
const clock: i64 = 1
const fn generic<const limit: i64>() -> i64 requires limit == 3 => limit
const fn configuration{helper: i64}(value: i64) -> i64 => value + helper
const fn iteration(items: list<i64>) -> i64 {
    var sum = 0
    for helper in items { sum += helper }
    return sum
}
fn node(value: i64) -> i64 {
    state kept: i64 = 0
    cache seen = kept
    inject clock
    when { return value + seen }
}"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:11 warning/name.hides_declaration UNIT-12",
            "m.hgl:16:11 warning/name.hides_declaration UNIT-12",
            "m.hgl:17:12 warning/name.hides_declaration UNIT-12",
        ],
        "{}",
        checked.report
    );
}

/// GEN-18's law predicate reads its own callback formal, and FN-8's
/// pack clause reads that formal and its own generic exclusion key.
#[test]
fn requirements_and_pack_exclusions_use_lexical_bindings() {
    let checked = module(
        r#"const key: str = "outer"
const fn f(a: i64, b: i64) -> i64 => a + b
const fn law<const answered: bool = associative(f)>(f: const fn(i64, i64) -> i64, a: i64, b: i64) -> i64 requires associative(f) => f(a, b)
operator pass<R, ...Ps, ...As, const key: str = "inner">(f: fn(...{Ps}) -> R, args: ...{As for f without key}) -> R"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        ["warning/name.hides_function", "warning/name.hides_function"],
        "{}",
        checked.report
    );
    let names = uses(&checked, "m");
    assert!(
        names
            .iter()
            .any(|used| used.starts_with("key 5:") && used.ends_with("GenericParameter")),
        "{names:?}"
    );
    assert_eq!(
        names
            .iter()
            .filter(|used| used.starts_with("f 4:") && used.ends_with("Parameter"))
            .count(),
        3,
        "{names:?}"
    );
    assert_eq!(
        names
            .iter()
            .filter(|used| used.starts_with("f 5:") && used.ends_with("Parameter"))
            .count(),
        1,
        "{names:?}"
    );

    let rejected = module(
        r#"const key: str = "outer"
const fn f(a: i64, b: i64) -> i64 => a + b
const fn bad(f: i64) -> i64 requires associative(f) => f
operator wrong<...Ps, ...As, const key: i64 = 0>(f: fn(...{Ps}), args: ...{As for f without key})"#,
    );
    assert!(rejected.rejected);
    assert_eq!(rejected.findings.len(), 3, "{}", rejected.report);
    assert_eq!(rejected.findings[2].code, "type/type.mismatch");
}

/// UNIT-12 keeps option labels, fields and pack keys out of lexical lookup.
#[test]
fn written_call_labels_members_and_pack_keys_keep_their_own_meanings() {
    let checked = module(
        r#"const fn option() -> i64 => 7
struct Record { option: i64 }
operator choose{option: i64}(value: i64) -> i64
impl const fn choose{option: i64}(value: i64) -> i64 => value + option
const fn take<...As>(values: ...{As}) -> i64 => 1
const fn uses_labels(option: i64) -> i64 {
    let record = Record(option: option)
    return choose{option: record.option}(1) + take(option: option)
}"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-10, FN-14 and EXPR-2 still reject an unbound type argument, a
/// captured mutable binding and an unmatched call label.
#[test]
fn shadowing_changes_no_signature_capture_or_call_label_rules() {
    let checked = module(
        r#"const fn missing_size(n: i64, items: list<f64, n>) -> i64 => n
const fn helper() -> i64 => 1
const fn invalid_capture(value: i64) -> i64 {
    var helper = value
    return (fn() => helper)()
}
const fn label_only(foo: i64) -> i64 => foo
const fn wrong_label(bad: i64) -> i64 => label_only(bad: bad)"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:48 name/name.unknown UNIT-10",
            "m.hgl:5:9 warning/name.hides_declaration UNIT-12",
            "m.hgl:6:21 name/name.captured FN-14",
            "m.hgl:9:42 type/argument.missing EXPR-2",
            "m.hgl:9:53 name/argument.unknown EXPR-2",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-7 prohibits names of formals and fields in defaults, including
/// when UNIT-12 allows a formal to take a callable's name.
#[test]
fn a_default_checks_formal_and_field_names_before_outer_lookup() {
    let checked = module(
        r#"struct S {
    format: str = "a"
    b: str = format
}
struct S2 {
    format: str = "a"
    b: str = format("{}", 1)
}
const fn d2(format: str, b: str = format) -> str => b
const fn helper() -> i64 => 1
const fn e(helper: i64, c: i64 = helper) -> i64 => c
const fn g(helper: i64, c: i64 = helper()) -> i64 => c
struct U3 {
    helper: i64 = 5
    c: i64 = helper()
}"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:14 name/default.formal_argument UNIT-7",
            "m.hgl:8:14 name/default.formal_argument UNIT-7",
            "m.hgl:10:35 name/default.formal_argument UNIT-7",
            "m.hgl:12:34 name/default.formal_argument UNIT-7",
            "m.hgl:13:34 name/default.formal_argument UNIT-7",
            "m.hgl:16:14 name/default.formal_argument UNIT-7",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-7 also holds when the formal shares a name with a file import.
#[test]
fn a_default_checks_formal_names_before_resolving_file_imports() {
    let checked = check(&[
        (
            "lib.hgl",
            "module lib\nexport const fn marker() -> i64 => 7\n",
        ),
        (
            "m.hgl",
            r#"module m
use lib::{marker}
use lib as dep
const fn first(marker: i64, value: i64 = marker()) -> i64 => value
const fn second(dep: i64, value: i64 = dep::marker()) -> i64 => value
const fn outer(value: i64 = dep::marker()) -> i64 => value"#,
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:42 name/default.formal_argument UNIT-7",
            "m.hgl:5:40 name/default.formal_argument UNIT-7",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-7 excludes formal and field names in generic value defaults, even
/// when the enclosing module or a file import provides a matching value.
#[test]
fn generic_value_defaults_exclude_formal_and_field_names() {
    let checked = check(&[
        ("lib.hgl", "module lib\nexport const cap: i64 = 3\n"),
        (
            "m.hgl",
            r#"module m
use lib as dep
const outer: i64 = 2
const fn callable<const K: i64 = outer>(outer: i64) -> i64 => K
const fn missing<const K: i64 = depth>(depth: i64) -> i64 => K
const fn configured<const K: i64 = dep::cap>{const dep: i64 = 3}() -> i64 => K
struct Held<const N: i64 = outer> { outer: i64 }
struct Alone<const N: i64 = width> { width: i64 }
operator guarded<const N: i64 = outer>(outer: i64) -> i64"#,
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:34 name/default.formal_argument UNIT-7",
            "m.hgl:5:33 name/default.formal_argument UNIT-7",
            "m.hgl:6:36 name/default.formal_argument UNIT-7",
            "m.hgl:7:28 name/default.formal_argument UNIT-7",
            "m.hgl:8:29 name/default.formal_argument UNIT-7",
            "m.hgl:9:33 name/default.formal_argument UNIT-7",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-7: a field a parent declares is the struct's instance field too,
/// so neither an ordinary nor a generic default reads it through an
/// outer constant of the same name. A different outer constant remains
/// readable.
#[test]
fn a_default_reads_no_inherited_field() {
    let checked = module(concat!(
        "const size: i64 = 2\n",
        "const other: i64 = 3\n",
        "abstract struct Base { size: i64 = 7 }\n",
        "struct Ordinary : Base { copied: i64 = size }\n",
        "struct Child<const N: i64 = size> : Base {}\n",
        "struct Independent : Base { copied: i64 = other }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:40 name/default.formal_argument UNIT-7",
            "m.hgl:6:29 name/default.formal_argument UNIT-7",
        ],
        "{}",
        checked.report
    );
    assert!(
        checked.findings.iter().all(|finding| finding.message
            == "a default cannot read `size`, an inherited field of the struct"),
        "{}",
        checked.report
    );
}

/// UNIT-7: the exclusion follows a chain of parents, including parents
/// another file declares and this file imports under an alias or by name.
#[test]
fn a_default_reads_no_field_inherited_through_a_parent_chain() {
    let checked = check(&[
        (
            "lib.hgl",
            "module lib\nexport abstract struct Base { size: i64 = 7 }\n",
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use lib as dep\n",
                "use lib::{Base}\n",
                "const size: i64 = 2\n",
                "abstract struct Middle : dep::Base {}\n",
                "struct Leaf : Middle { copied: i64 = size }\n",
                "struct Direct : Base { copied: i64 = size }\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:38 name/default.formal_argument UNIT-7",
            "m.hgl:7:38 name/default.formal_argument UNIT-7",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-7: where several bases have a field of the name, the report points at
/// the first in base order, each base with what is above it before the next.
#[test]
fn a_default_names_the_first_inherited_field_in_base_order() {
    let checked = module(concat!(
        "const x: i64 = 2\n",
        "abstract struct Root { x: i64 }\n",
        "abstract struct Left : Root {}\n",
        "abstract struct Right { x: i64 }\n",
        "struct Leaf : Left, Right { copied: i64 = x }\n",
    ));
    let report = checked
        .report
        .split("\n\n")
        .find(|report| report.contains("default.formal_argument"))
        .unwrap_or_else(|| panic!("{}", checked.report));
    assert!(report.contains("abstract struct Root { x"), "{report}");
    assert!(!report.contains("abstract struct Right { x"), "{report}");
}

/// UNIT-7: through a long chain a default reads no field of any struct
/// above it, and the report points at the nearest that declares the name.
#[test]
fn a_default_at_the_end_of_a_long_chain_names_the_nearest_field() {
    const LINKS: usize = 200;
    let mut text = String::from("const f0: i64 = 1\nconst f9: i64 = 1\n");
    text.push_str("abstract struct S0 { f0: i64 }\n");
    for link in 1..LINKS {
        // S9 writes `f0` again.
        let again = if link == 9 { "f0: i64 = 3\n" } else { "" };
        text.push_str(&format!(
            "abstract struct S{link} : S{} {{ {again}f{link}: i64 }}\n",
            link - 1
        ));
    }
    text.push_str(&format!(
        "struct Leaf : S{} {{\na: i64 = f0\nb: i64 = f9 }}\n",
        LINKS - 1
    ));
    let checked = module(&text);
    // After `module m`, the constants, a line for each link and S9's second.
    let leaf = 3 + LINKS + 1 + 1;
    let findings: Vec<_> = checked
        .summary()
        .into_iter()
        .filter(|finding| finding.contains("default.formal_argument"))
        .collect();
    assert_eq!(
        findings,
        [
            format!("m.hgl:{}:10 name/default.formal_argument UNIT-7", leaf + 1),
            format!("m.hgl:{}:10 name/default.formal_argument UNIT-7", leaf + 2),
        ],
        "{}",
        checked.report
    );
    // S9's own `f0`, and not S0's, is where the first report points.
    assert!(checked.report.contains("13 │ abstract struct S9 : S8 { f0"));
    assert!(!checked.report.contains("abstract struct S0 "));
}

/// UNIT-7 leaves ordinary names in signature types, earlier generic
/// bindings, a default's local bindings, and GEN-18's callback visible.
#[test]
fn generic_defaults_keep_their_lexical_scope_and_law_operand() {
    let checked = module(
        r#"struct Kind { n: i64 }
const fn typed<const K: Kind>(Kind: i64) -> i64 => K.n
const limit: i64 = 3
struct Shape<const N: i64 = limit> { n: i64 }
const fn local<const N: i64 = { let count = 2
count }, const K: i64 = N>(count: i64) -> i64 => K + count
const fn laws<const A: bool = associative(f), const C: bool = commutative(f)>(
    f: const fn(i64, i64) -> i64) -> tuple<bool, bool> => (A, C)"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-7 and GEN-14: the slot decides whether the bare name reads a
/// value. The same spelling can legitimately supply a type in a default.
#[test]
fn bare_generic_arguments_in_defaults_follow_the_declared_slot_kind() {
    let checked = check(&[(
        "m.hgl",
        r#"module m
struct Price { cents: i64 }
struct Quote<T> { bid: T }
struct Tag<const N: i64> { n: i64 }
const amount: Price = Price(cents: 77)
const outer: i64 = 4
const fn correct<const K: Type = type(Quote<Price>(bid: amount))>(Price: i64) -> Type => K
const fn wrong<const K: Type = type(Tag<Price>(n: 1))>(Price: i64) -> Type => K
const fn shadowed<const K: Type = type(Tag<outer>(n: 1))>(outer: i64) -> Type => K
const fn unbound<const K: Type = type(Tag<absent>(n: 1))>(absent: i64) -> Type => K
struct Good<const K: Type = type(Quote<Price>(bid: amount))> { Price: i64 }
struct Bad<const K: Type = type(Tag<Price>(n: 1))> { Price: i64 }
"#,
    )]);
    let reports: Vec<_> = checked
        .findings
        .iter()
        .map(|report| report.code.as_str())
        .collect();
    assert_eq!(
        reports, ["name/default.formal_argument"; 4],
        "{}",
        checked.report
    );
}

/// FN-4, FN-17, UNIT-7 and GEN-14: the selected role, in either
/// declaration order, determines the namespace of its written argument.
#[test]
fn a_default_uses_the_selected_generic_slot_of_a_callable_pair() {
    for reverse in [false, true] {
        let paired = |value: &str, temporal: &str| {
            if reverse {
                format!("{temporal}\n{value}")
            } else {
                format!("{value}\n{temporal}")
            }
        };
        let type_pair = paired(
            "const fn pick<T>(v:T)->i64=>17",
            "fn pick<const N:i64>(v:i64)->i64=>N",
        );
        let value_pair = paired(
            "const fn choose_count<const N:i64>(v:i64)->i64=>N",
            "fn choose_count<T>(v:T)->i64=>19",
        );
        let source = format!(
            r#"module m
struct Key {{ value: i64 }}
const row: Key = Key(value: 9)
const size: i64 = 29
{type_pair}
{value_pair}
const fn call(f:const fn(Key)->i64)->i64=>f(row)
const fn use_int(f:const fn(i64)->i64)->i64=>f(7)
const fn direct<const Kind:Type=type(pick<Key>(row))>(Key:i64)->Type=>Kind
struct Callback<const Kind:Type=type(call(pick<Key>))> {{ Key:i64 }}
const fn wrong<const N:i64=choose_count<size>(7)>(size:i64)->i64=>N
struct Wrong<const Kind:Type=type(use_int(choose_count<size>))> {{ size:i64 }}
const first:i64=0
const fn guarded<...Ts, const N:i64=if first in arg_keys(Ts) {{ choose_count<size>(7) }} else {{ 2 }}>(size:i64, xs:...Ts)->i64=>N
const fn guarded_type<...Ts, const K:Type=if first in arg_keys(Ts) {{ type(pick<Key>(row)) }} else {{ type(row) }}>(Key:i64, xs:...Ts)->Type=>K
"#
        );
        let checked = check(&[("m.hgl", &source)]);
        let codes: Vec<_> = checked
            .findings
            .iter()
            .map(|report| report.code.as_str())
            .collect();
        assert_eq!(
            codes, ["name/default.formal_argument"; 3],
            "{source}\n{}",
            checked.report
        );
        assert!(
            checked
                .findings
                .iter()
                .all(|report| report.message.contains("size"))
        );
    }
}

/// UNIT-7 and UNIT-8 read names lexically in all four kinds of default.
/// A GEN-10 guard can skip a value at execution but cannot hide its name.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn pack_guards_preserve_the_selected_role_in_every_default() {
    let value_helper = "const fn measure<const N:i64>(v:i64)->i64=>N";
    let temporal_helper = "fn measure<T>(v:T)->T=>v";
    let type_helper = "const fn describe<T>(v:T)->T=>v";
    let other_role = "fn describe<const N:i64>(v:i64)->i64=>N";
    for helpers in [
        format!("{value_helper}\n{type_helper}"),
        format!("{value_helper}\n{temporal_helper}\n{type_helper}\n{other_role}"),
        format!("{temporal_helper}\n{value_helper}\n{other_role}\n{type_helper}"),
    ] {
        for (name, query, rejects) in [
            ("width", "type(measure<width>(8))", true),
            ("Unit", "type(describe<Unit>(row))", false),
            ("unused", "type(measure<width>(8))", false),
        ] {
            let conditional = format!("if first in arg_keys(Ts) {{ {query} }} else {{ type(0) }}");
            let other_arm = format!("if first in arg_keys(Ts) {{ type(0) }} else {{ {query} }}");
            let source = format!(
                r#"module m
const first:i64 = 0
const width:i64 = 23
struct Unit {{ n:i64 }}
const row:Unit = Unit(n:11)
{helpers}
const fn generic<...Ts,const K:Type={conditional}>({name}:i64,xs:tuple<...Ts>)->Type=>K
const fn ordinary<...Ts>({name}:i64,xs:tuple<...Ts>,fallback:Type={other_arm})->Type=>fallback
const fn config<...Ts>{{{name}:i64, fallback:Type={conditional}}}(xs:tuple<...Ts>)->Type=>fallback
struct Fields<...Ts> {{
    {name}:i64
    xs:tuple<...Ts>
    fallback:Type={other_arm}
}}
"#
            );
            let checked = check(&[("m.hgl", &source)]);
            let codes: Vec<_> = checked
                .findings
                .iter()
                .map(|report| report.code.as_str())
                .collect();
            let expected = if rejects {
                &["name/default.formal_argument"; 4][..]
            } else {
                &[]
            };
            assert_eq!(codes, expected, "{source}\n{}", checked.report);
        }
    }
}

/// FN-19 can leave an entire expansion unopened. UNIT-7 still applies
/// at each written use, and a function reference takes the receiving
/// template's role (FN-17) even when there is no pack entry to run.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn excluded_names_in_an_unexpanded_pack_follow_the_lexical_call_site() {
    let prelude = r#"
const width:i64=23
struct Unit { n:i64 }
const row:Unit=Unit(n:3)
const fn measure<const N:i64>(x:i64)->i64=>N
fn measure<T>(x:T)->T=>x
const fn pick<T>(x:T)->T=>x
fn pick<const N:i64>(x:i64)->i64=>N
const fn entries<...As>(args:...As)->i64=>1
const fn inspect(f:const fn(Unit)->Unit)->i64=>f(row).n
const fn route(f:fn(i64)->i64)->i64=>4
"#;
    for (binding, entry, invalid) in [
        ("width", "measure<width>(2)", true),
        ("Unit", "inspect(pick<Unit>)", false),
        ("width", "route(pick<width>)", true),
        (
            "width",
            "entries(...{for j in arg_keys(Ps): measure<width>(2)})",
            true,
        ),
        ("other", "measure<width>(2)", false),
    ] {
        let spread = format!("entries(...{{for k in arg_keys(Ps): {entry}}})");
        let checked = module(&format!(
            "{prelude}
const fn generic<...Ps,const K:i64={spread}>({binding}:i64,v:tuple<...Ps>)->i64=>K
const fn ordinary<...Ps>({binding}:i64,v:tuple<...Ps>,k:i64={spread})->i64=>k
const fn config<...Ps>{{{binding}:i64,k:i64={spread}}}(v:tuple<...Ps>)->i64=>k
struct Fields<...Ps> {{ {binding}:i64\n v:tuple<...Ps>\n k:i64={spread} }}
test override {{ assert ordinary(9,(11,),12)==12 }}
"
        ));
        let codes: Vec<_> = checked
            .findings
            .iter()
            .map(|report| report.code.as_str())
            .collect();
        let expected = if invalid {
            &["name/default.formal_argument"; 4][..]
        } else {
            &[]
        };
        assert_eq!(codes, expected, "{entry}\n{}", checked.report);
    }
}

/// GEN-14, EXPR-1, EXPR-2: the same tokens under both bindings. Print
/// each typed call with its operands' exact source slices, outer first.
#[test]
fn angle_reading_goldens() {
    use hgl_analyser::hir::{Callee, ExprKind, Node, walk_statement_nodes};
    for (declarations, source, result, expected) in [
        (
            "const fn a<const B: i64, const C: i64>(v: i64) -> i64 => v\nconst fn f(v: i64) -> i64 => v",
            "f(a<b,c>(d))",
            "i64",
            &["f(a<b,c>(d))", "a(d)"][..],
        ),
        (
            "const a: i64 = 1\nconst fn f(l: bool, r: bool) -> bool => l && r",
            "f(a<b,c>(d))",
            "bool",
            &["f(a<b, c>(d))", "lt_(a, b)", "gt_(c, d)"][..],
        ),
        (
            "const fn a<const B: i64>(v: i64) -> i64 => v",
            "x + a<b>(c) * y",
            "i64",
            &["add_(x, a<b>(c) * y)", "mul_(a<b>(c), y)", "a(c)"][..],
        ),
        (
            "const a: i64 = 1\nimpl const fn gt_(lhs: bool, rhs: i64) -> bool => lhs",
            "x + a<b>(c) * y",
            "bool",
            &[
                "gt_(x + a<b, (c) * y)",
                "lt_(x + a, b)",
                "add_(x, a)",
                "mul_(c, y)",
            ][..],
        ),
    ] {
        let checked = module(&format!(
            "const b: i64 = 2\nconst c: i64 = 3\n{declarations}\nconst fn read(x: i64, y: i64, d: i64) -> {result} => {source}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        let [decision] = checked.program.module("m").unwrap().decisions.as_slice() else {
            panic!("one choice")
        };
        assert_eq!(decision.constructor, Some(result == "i64"));
        let file = checked.sources.file(decision.at.file);
        assert_eq!(
            file.slice(decision.at.span),
            if source.starts_with('f') {
                "a<b,c>(d)"
            } else {
                "a<b>(c)"
            }
        );
        let mut calls = Vec::new();
        walk_statement_nodes(&common::body(&checked, "read").statements, &mut |node| {
            let Node::Expression(expr) = node else { return };
            let ExprKind::Call {
                callee, arguments, ..
            } = &expr.kind
            else {
                return;
            };
            let (Callee::Function {
                module,
                declaration,
                ..
            }
            | Callee::Candidate {
                module,
                declaration,
                ..
            }) = callee
            else {
                panic!("concrete callee")
            };
            let name = &checked.program.modules[*module].declarations[*declaration].name;
            let values = arguments
                .iter()
                .map(|arg| file.slice(arg.value.at.span))
                .collect::<Vec<_>>()
                .join(", ");
            calls.push(format!("{name}({values})"));
        });
        assert_eq!(calls, expected, "{source}");
    }
}

/// GEN-14: the losing arm contributes neither a lookup nor a type error.
#[test]
fn angle_reading_diagnostics() {
    let checked =
        module("const fn a<T>(v: T) -> T => v\nconst fn bad(x:i64) -> i64 => x + a<3>(x) * x\n");
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:37 type/generic.argument_kind GEN-14"],
        "{}",
        checked.report
    );
    let checked = module(
        "const fn f(l:bool,r:bool) -> bool => l && r\nconst fn bad(a:i64,c:i64,d:i64) -> bool => f(a<missing,c>(d))\n",
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].primary, "missing");
    assert_eq!(checked.findings[0].code, "name/name.unknown");
}

/// GEN-14, EXPR-2: shared nested choices resolve once. Two independent
/// comma boundaries can also change the same call.
#[test]
fn angle_reading_nested_and_sibling_choices() {
    for (call, count) in [
        ("f(a<b,c>(id<1>(d)))", 2),
        ("id<1>(f(a<b,c>(d)))", 2),
        ("g(a<b,c>(d),a<b,c>(d))", 2),
        ("(a<b,c>(d)) == (true, false)", 1),
        ("(id<1>(d)) == d", 1),
        ("h<1>(a<b,c>(d))", 2),
        ("f(a<b,c>(d)) && f(a<b,c>(d))", 2),
    ] {
        let checked = module(&format!(
            "const fn id<const N: i64,T>(value:T) -> T => value\nconst fn f(l:bool,r:bool) -> bool => l && r\nconst fn h<const N:i64>(p:bool,q:bool) -> bool => p && q\nconst fn g(p:bool,q:bool,r:bool,s:bool) -> bool => p && q && r && s\nconst fn read(a:i64,b:i64,c:i64,d:i64) -> bool => {call}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{call}\n{}", checked.report);
        assert_eq!(
            checked.program.module("m").unwrap().decisions.len(),
            count,
            "{call}"
        );
    }
}

/// GEN-14, condition 2: a generic call directly inside a chosen
/// comparison is checked as it is with spaces around the comparison.
#[test]
fn angle_reading_checks_a_generic_call_inside_a_comparison() {
    let summary = |call: &str| {
        let checked = module(&format!(
            "struct V {{ n: i64 }}\n\
             const fn one<T>(x: T) -> i64 => 1\n\
             const fn pick<T>(x: T, y: i64) -> i64 => y\n\
             const fn only<T>(x: T) -> i64 requires T in {{i64}} => 1\n\
             const fn both(a: bool, b: bool) -> bool => a && b\n\
             const fn read(a: i64, b: V, c: i64) -> bool => {call}\n"
        ));
        checked
            .findings
            .iter()
            .map(|finding| format!("{} {}", finding.code, finding.primary))
            .collect::<Vec<_>>()
    };
    for call in [
        "a<one<V>(b) && c>(a)",
        "a<1 + one<V>(b) && c>(a)",
        "both(a<one<V>(b), c>(a))",
        "a<(one<V>(b)) && c>(a)",
    ] {
        assert_eq!(summary(call), NONE, "{call}");
    }
    for (call, spaced, code) in [
        (
            "a<pick<V>(b, \"no\") && c>(a)",
            "a < pick<V>(b, \"no\") && c > (a)",
            "type/type.mismatch \"no\"",
        ),
        (
            "a<pick<V>(b, 2, 3) && c>(a)",
            "a < pick<V>(b, 2, 3) && c > (a)",
            "type/argument.unexpected 3",
        ),
        (
            "a<only<V>(b) && c>(a)",
            "a < only<V>(b) && c > (a)",
            "constraint/requires.unmet only<V>(b)",
        ),
    ] {
        assert_eq!(summary(call), [code], "{call}");
        assert_eq!(summary(spaced), [code], "{spaced}");
    }
}

/// GEN-14, EXPR-1, EXPR-2, EXPR-8, EXPR-9: the inner split can
/// change the outermost call, tuple or list.
#[test]
fn angle_reading_exposes_a_nested_comma() {
    for (expr, result, count) in [
        ("g(a<b<c,d>(e)>(f))", "bool", 2),
        ("(a<b<c,d>(e)>(f))", "tuple<bool,bool>", 2),
        ("[a<b<c,d>(e)>(f)]", "list<bool>", 2),
        // Independent entries survive both enclosing replacements.
        ("[a<b,c>(d), a<b<c,d>(e)>(f), a<b,c>(d)]", "list<bool>", 4),
    ] {
        let checked = module(&format!(
            "impl const fn gt_(l:bool,r:i64) -> bool => l\n\
             impl const fn lt_(l:bool,r:i64) -> bool => l\n\
             const fn g(x:bool,y:bool) -> bool => x && y\n\
             const fn read(a:i64,b:i64,c:i64,d:i64,e:i64,f:i64) -> {result} => {expr}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        let decisions = &checked.program.module("m").unwrap().decisions;
        assert_eq!(decisions.len(), count);
        assert!(decisions.iter().all(|d| d.constructor == Some(false)));
    }
}

/// GEN-14, CTRL-10, EXPR-9, FN-10 and FN-14: both brace readings
/// and a lambda parameter whose scope ends at the exposed comma.
#[test]
fn angle_reading_selects_a_set_block_or_shorter_arrow() {
    let checked = module(
        "const fn make(a:i64,b:i64,c:i64,d:i64) -> set<bool> => { a<b,c>(d) }\n\
         const fn build<const B:i64,const C:i64>(d:i64) -> i64 => d\n\
         const fn block(d:i64) -> i64 => { build<1,2>(d) }\n\
         const fn apply(f:const fn(i64) -> bool, rhs:bool) -> bool => f(1) && rhs\n\
         const fn call(b:i64,c:i64,d:i64) -> bool => apply(fn(x) => x<b,c>(d))\n",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let decisions: Vec<_> = checked
        .program
        .module("m")
        .unwrap()
        .decisions
        .iter()
        .map(|d| d.constructor)
        .collect();
    assert_eq!(decisions, [Some(false), Some(true), Some(false)]);
}

/// GEN-14, TYPE-16, EXPR-16 and GEN-3: no bare comparison fits.
#[test]
fn angle_reading_cannot_bypass_a_required_label_or_additive_bound() {
    for source in [
        "struct Row { flag:bool }\nconst fn foo(a:i64,b:i64,c:i64,d:i64) -> delta<Row> => delta<Row>(flag:a<b,c>(d))",
        "fn foo(a:i64,b:i64,c:i64) { for i in 0..<a<b>(c) {} }",
        "fn foo(a:i64,b:i64,c:i64) { for i in a<b>(c)..<10 {} }",
        "fn foo<T>(a:i64,b:i64,c:i64) requires a<b>(c) == true {}",
    ] {
        let checked = module(source);
        assert!(checked.program.module("m").unwrap().decisions.is_empty());
        assert!(
            checked
                .findings
                .iter()
                .any(|f| f.code == "type/type.not_a_type" && f.primary == "a"),
            "{}",
            checked.report
        );
    }
}

/// UNIT-10, GEN-14, FN-14: losing the binding of a run loses neither
/// surrounding names nor the type error on a sibling argument.
#[test]
fn angle_reading_keeps_unrelated_diagnostics_in_order() {
    let checked = module(
        "const fn good(x:i64,y:i64) -> bool => true\n\
         const fn call() -> bool => good(\"bad\",unknown_a<b,c>(d))\n\
         const fn callee() -> bool => missing_fn(\"bad\",unknown_a<b,c>(d))\n\
         const fn binary() -> bool => missing_x + unknown_a<b>(c) * missing_y\n\
         const fn captures(b:i64,c:i64) -> bool {\n\
             var x = 1\nvar y = 2\nlet f = fn() => x + y<b>(c)\nreturn true\n}\n",
    );
    let reports: Vec<_> = checked
        .findings
        .iter()
        .map(|f| (f.primary.as_str(), f.code.as_str()))
        .collect();
    assert_eq!(
        reports,
        [
            ("\"bad\"", "type/type.mismatch"),
            ("unknown_a", "name/name.unknown"),
            ("missing_fn", "name/name.unknown"),
            ("unknown_a", "name/name.unknown"),
            ("missing_x", "name/name.unknown"),
            ("unknown_a", "name/name.unknown"),
            ("missing_y", "name/name.unknown"),
            ("fn() => x + y<b>(c)", "type/function.value"),
            ("x", "name/name.captured"),
            ("y", "name/name.captured"),
            (">", "operator/operator.no_candidate"),
        ],
        "{}",
        checked.report
    );
}

/// GEN-10, GEN-17, FN-19: a moved selection preserves the domain's
/// contextual call, including the arity after comparison selection.
#[test]
fn angle_reading_keeps_contextual_domains() {
    for (body, codes) in [
        (
            "requires each U in types(a<b,c>(d)) { U == T } {}",
            &["type/type.mismatch"][..],
        ),
        (
            "requires each U in field_types(a<b,c>(d)) { U == T } {}",
            &["type/field_types.form"][..],
        ),
        (
            "{ for i in arg_keys(a<b,c>(d)) {} }",
            &["type/type.mismatch"][..],
        ),
        (
            "{ let names = {for k in arg_keys(a<b,c>(d)): 1} }",
            &["type/type.mismatch"][..],
        ),
    ] {
        let checked = module(&format!("fn foo<T>(a:i64,b:i64,c:i64,d:i64) {body}\n"));
        assert_eq!(
            checked
                .findings
                .iter()
                .map(|f| f.code.as_str())
                .collect::<Vec<_>>(),
            codes,
            "{}",
            checked.report
        );
        let decisions = &checked.program.module("m").unwrap().decisions;
        assert_eq!(decisions.len(), 1);
        assert_eq!(decisions[0].constructor, Some(false));
    }
}

/// GEN-14: the implementation limit rejects one overlapping expression
/// and resets for the next. No guessed arm supplies a diagnostic.
#[test]
fn angle_reading_limit_is_local_to_the_expression() {
    let list = ["a<b,c>(d)"; 24].join(" + ");
    let checked = module(&format!(
        "const fn foo(a:i64,b:i64,c:i64,d:i64) -> bool {{\nlet many = [{list}]\nreturn (a<b,c>(d)) == (true,true)\n}}\n"
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:12 local:type/generic.choice_limit GEN-14"],
        "{}",
        checked.report
    );
    assert_eq!(checked.program.module("m").unwrap().decisions.len(), 1);
}

/// GEN-14: independent runs in a comma list are settled by their own
/// names, including calls with multiple value arguments (#2198).
#[test]
fn angle_reading_takes_a_long_list_of_independent_runs() {
    let calls = |count: usize, label: &str| -> String {
        let written: Vec<String> = (0..count)
            .map(|at| {
                let label = label.replace('#', &at.to_string());
                format!("{label}make<Key, Val>({at})")
            })
            .collect();
        written.join(", ")
    };
    let labelled: Vec<String> = (0..9).map(|at| format!("a{at}: i64")).collect();
    let checked = module(&format!(
        "struct Key {{ k: i64 }}\nstruct Val {{ v: i64 }}\n\
         const fn make<T, U>(x: i64) -> i64 requires T in struct && U in struct => x\n\
         const fn conv<T, U>(x:i64, y:i64) -> i64 => x + y\n\
         const fn sum({}) -> i64 => a0 + a8\n\
         const fn table() -> list<i64> => [{}]\n\
         const fn pairs() -> list<i64> => [{}]\n\
         const fn braced() -> set<i64> => {{{}}}\n\
         const fn grouped() -> i64 => ({})[8]\n\
         const fn named() -> i64 => sum({})\n\
         const fn placed() -> i64 => sum({})\n\
         const fn mixed(a:i64,b:i64,c:i64,d:i64) -> bool => ({}, a<b, c>(d))[10]\n",
        labelled.join(", "),
        calls(200, ""),
        ["conv<Key, Val>(1, 2)"; 8].join(", "),
        calls(9, ""),
        calls(9, ""),
        calls(9, "a#: "),
        calls(9, ""),
        calls(9, ""),
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let decisions = &checked.program.module("m").unwrap().decisions;
    assert_eq!(decisions.len(), 200 + 8 + 9 * 5 + 1);
    let comparisons = decisions.iter().filter(|d| d.constructor == Some(false));
    assert_eq!(comparisons.count(), 1);
}

/// GEN-14, EXPR-2, FN-10: the chosen entries stand in written order.
/// Tuple indexing and argument binding see their final positions.
#[test]
fn angle_reading_puts_the_chosen_entries_in_the_list() {
    let make = "const fn make<T, U>(x: i64) -> i64 => x\n";
    let names = "a:i64,b:i64,c:i64,d:i64,e:str";
    for (before, body, expected) in [
        ("", format!("({names}) -> str => (a<b, c>(d), e)[2]"), ""),
        (
            "",
            format!("({names}) -> tuple<bool, bool, str> => (a<b, c>(d), e)"),
            "",
        ),
        (
            "",
            format!("({names}) -> str => (a<b, c>(d), e)[3]"),
            "index",
        ),
        (
            "const fn g(h:const fn(i64) -> bool,y:bool) -> bool => y\n",
            format!("({names}) -> bool => g(fn(x) => x<b, c>(d))"),
            "",
        ),
        (
            "const fn g(x:bool) -> bool => x\n",
            format!("({names}) -> bool => g(a<b, c>(d))"),
            "argument",
        ),
        (
            "const fn make<T, U>(x: bool) -> bool => x\n",
            format!("({names}) -> list<bool> => [make<i64, str>(true), a<b, c>(d)]"),
            "",
        ),
        // A group and a tuple keep their choice on the parentheses.
        (
            "",
            format!("({names}) -> tuple<bool, bool> => (a<b, c>(d))"),
            "",
        ),
        (make, "() -> i64 => (make<i64, str>(0))".into(), ""),
        (
            make,
            "() -> tuple<str, i64> => (\"x\", make<i64, str>(0))".into(),
            "",
        ),
        (
            "const fn make<T, U>(x: i64, y: i64) -> i64 => x\n",
            "() -> list<i64> => [make<i64, str>(make<i64, str>(1, 2), make<str, str>(3, 4)), 5]"
                .into(),
            "",
        ),
        // A local make gives the labelled call four arguments.
        (
            "const fn g(a0:bool,a1:bool) -> bool => a0\n",
            "(make:i64,Key:i64,Val:i64) -> bool => g(a0: make<Key, Val>(0), a1: make<Key, Val>(1))"
                .into(),
            "argument",
        ),
    ] {
        let checked = module(&format!("{before}const fn f{body}\n"));
        let summary = checked.summary();
        if expected.is_empty() {
            assert_eq!(summary, NONE, "{body}\n{}", checked.report);
        } else {
            assert!(
                !summary.is_empty() && summary[0].contains(expected),
                "{body}\n{}",
                checked.report
            );
        }
    }
}

/// GEN-14: an independent run leaves the overlap limit unchanged.
#[test]
fn angle_reading_overlap_keeps_its_limit_beside_an_independent_run() {
    let limit = |before: &str| {
        (4..24).find(|&count| {
            let runs = vec!["a<b,c>(d)"; count].join(" + ");
            module(&format!(
                "const fn f(a:i64,b:i64,c:i64,d:i64) -> i64 {{\nlet x = [{before}{runs}]\nreturn 1\n}}\n"
            ))
            .report
            .contains("choice_limit")
        })
    };
    let alone = limit("a < b, c > (d),");
    assert!(alone.is_some());
    assert_eq!(limit("a<b,c>(d),"), alone);
}

/// FN-10, FN-14, GEN-14: the second guard stands outside the arrow
/// after the first comparison exposes the enclosing argument separator.
#[test]
fn angle_reading_guard_uses_the_selected_arrow_scope() {
    let apply = "const fn apply(cb:const fn(i64) -> bool, rhs:bool) -> bool => cb(1) && rhs\n";
    let call = "const fn foo(a:i64,b:i64,c:i64) -> bool => apply(fn(x) => a<b,c>(1) + x<1,2>(3))\n";
    let missing = module(&format!("{apply}{call}"));
    assert!(
        missing
            .findings
            .iter()
            .any(|f| f.primary == "x" && f.code == "name/name.unknown"),
        "{}",
        missing.report
    );
    let generic = module(&format!(
        "{apply}const fn x<const A:i64,const B:i64>(e:i64) -> i64 => e\n{call}"
    ));
    let local = module(
        "const fn three(cb:const fn(i64) -> bool, p:bool, q:bool) -> bool => cb(1) && p && q\n\
         impl const fn lt_(l:bool,r:i64) -> bool => l\n\
         const fn foo(a:i64,b:i64,c:i64) -> bool {\nvar v = 1\nreturn three(fn(x) => a<b,c>(1) + v<1,2>(3))\n}\n",
    );
    for (checked, decision) in [
        (&missing, None),
        (&generic, Some(true)),
        (&local, Some(false)),
    ] {
        if decision.is_some() {
            assert_eq!(checked.summary(), NONE, "{}", checked.report);
        }
        let decisions = &checked.program.module("m").unwrap().decisions;
        assert_eq!(
            decisions.iter().map(|d| d.constructor).collect::<Vec<_>>(),
            [Some(false), decision]
        );
    }
}

/// EXPR-9, GEN-14: each key and value holds a single expression.
/// The nested generic call keeps its own comma.
#[test]
fn angle_reading_pairs_admit_a_nested_generic_comma() {
    for (expr, ty) in [
        ("{1:a<b<1,2>(e)>(f)}", "dict<i64,bool>"),
        ("{a<b<1,2>(e)>(f):1}", "dict<bool,i64>"),
    ] {
        let checked = module(&format!(
            "impl const fn gt_(l:bool,r:i64) -> bool => l\n\
             const fn b<const C:i64,const D:i64>(e:i64) -> i64 => e\n\
             const fn foo(a:i64,e:i64,f:i64) -> {ty} => {expr}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        let decisions = &checked.program.module("m").unwrap().decisions;
        assert_eq!(decisions.len(), 1);
        assert_eq!(decisions[0].constructor, Some(false));
    }
}

/// UNIT-10, GEN-14: skip the arguments of an unresolved application,
/// including a selection hoisted from an argument onto the call itself.
#[test]
fn angle_reading_skips_hidden_guards() {
    for prefix in ["", "1 + "] {
        let checked = module(&format!(
            "const fn foo(inner:i64) -> bool => {prefix}unknown<1>(inner<1,2>(3))\n"
        ));
        let m = checked.program.module("m").unwrap();
        assert!(m.uses.is_empty(), "{:?}", m.uses);
        assert_eq!(m.decisions.len(), 1);
        assert_eq!(m.decisions[0].constructor, None);
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].primary, "unknown");
    }
}

/// GEN-14, GEN-17, FN-19: a limited application must reach dispatch
/// before the loop inspects its arguments. Its body still resolves.
#[test]
fn angle_reading_limit_precedes_pack_domain_classification() {
    let overlap = ["a<b,c>(d)"; 24].join(" + ");
    let domain = format!("arg_keys(a<b,c>(d), [{overlap}])");
    for body in [
        format!("for k in {domain} {{ let x = missing(k) }}"),
        format!("let xs = {{for k in {domain}: missing(k)}}"),
    ] {
        let source = format!("fn foo(a:i64,b:i64,c:i64,d:i64) {{ {body} }}\n");
        let checked = module(&source);
        assert_eq!(checked.findings.len(), 2, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "local:type/generic.choice_limit");
        assert_eq!(checked.findings[1].code, "name/name.unknown");
        assert_eq!(checked.findings[1].primary, "missing");
        let m = checked.program.module("m").unwrap();
        assert!(m.decisions.is_empty());
        assert!(m.uses.iter().any(|u| u.name == "k"));
    }
}

/// UNIT-10, GEN-14: a rejected domain leaves its binders and body.
#[test]
fn angle_reading_limit_preserves_loop_body_resolution() {
    let list = ["a<b,c>(d)"; 24].join(" + ");
    let checked = module(&format!(
        "const fn foo(a:i64,b:i64,c:i64,d:i64) {{ for item in [{list}] {{ let value = missing(item) }} }}\n"
    ));
    assert_eq!(checked.findings.len(), 2, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "local:type/generic.choice_limit");
    assert_eq!(checked.findings[1].code, "name/name.unknown");
    assert_eq!(checked.findings[1].primary, "missing");
    assert!(
        checked
            .program
            .module("m")
            .unwrap()
            .uses
            .iter()
            .any(|u| u.name == "item")
    );
}

/// GEN-14c, EXPR-16, GEN-3: the parenthesized constant comparison
/// in a generic argument is independent of the outer additive slot.
#[test]
fn angle_reading_in_a_generic_argument_survives_additive_restrictions() {
    let checked = module(
        "const A:i64 = 1\n\
         const fn outer<T,const P:bool>(n:i64) -> i64 => n\n\
         fn bounds() { for i in 0 ..< outer<i64,(A<1>(false))>(3) {} }\n\
         fn constraint<const N:i64>() requires outer<i64,(A<1>(false))>(N) == 3 {}\n",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let decisions = &checked.program.module("m").unwrap().decisions;
    assert_eq!(
        decisions.iter().map(|d| d.constructor).collect::<Vec<_>>(),
        [Some(false), Some(false)]
    );
}

/// UNIT-7, UNIT-8, FN-8 and LEX-17: a parameter, field or generic default
/// after a type closed by a glued `>=` is still a default, and reads and
/// orders as it does after the spaced `> =` spelling (#1655). Each case
/// lists the findings of the spaced and the glued spelling; the columns
/// differ by the two characters the glued form saves.
#[test]
fn a_default_after_a_glued_type_close_keeps_its_boundary() {
    let cases: [(&str, &str, &[&str], &[&str]); 16] = [
        // UNIT-7: the default reads no parameter, so `xs` is not the
        // parameter itself.
        (
            "parameter",
            "const fn f(xs: list<i64{C}xs) -> i64 => 1\n",
            &["m.hgl:2:28 name/default.formal_argument UNIT-7"],
            &["m.hgl:2:26 name/default.formal_argument UNIT-7"],
        ),
        // UNIT-7: nor does a field default read an instance field.
        (
            "field",
            "struct S2 { xs: list<i64{C}xs }\n",
            &["m.hgl:2:29 name/default.formal_argument UNIT-7"],
            &["m.hgl:2:27 name/default.formal_argument UNIT-7"],
        ),
        // UNIT-8: the glued default makes `a` omissible.
        (
            "order",
            "const fn f(a: list<i64{C}[], b: i64) -> i64 => 1\n",
            &["m.hgl:2:31 type/default.order UNIT-8"],
            &["m.hgl:2:29 type/default.order UNIT-8"],
        ),
        // UNIT-8: a `var` parameter is always given, so it is no
        // exception after a default.
        (
            "var after default",
            "const fn f(a: list<i64{C}[], var b: i64) -> i64 => 1\n",
            &["m.hgl:2:35 type/default.order UNIT-8"],
            &["m.hgl:2:33 type/default.order UNIT-8"],
        ),
        // A `var` parameter takes no default, in either spelling
        // (the parser rejects the `=`), so it reads no parameter list.
        (
            "var parameter",
            "const fn f(var xs: list<i64{C}xs, b: i64) -> i64 => 1\n",
            &[],
            &[],
        ),
        // FN-8: a pack has no default, reported at the assignment.
        (
            "pack",
            "const fn f(xs: ...list<i64{C}[]) -> i64 => 1\n",
            &["m.hgl:2:29 type/pack.default FN-8"],
            &["m.hgl:2:27 type/pack.default FN-8"],
        ),
        (
            "const pack",
            "const fn f(const xs: ...list<i64{C}[]) -> i64 => 1\n",
            &[
                "m.hgl:2:12 type/pack.const FN-8",
                "m.hgl:2:35 type/pack.default FN-8",
            ],
            &[
                "m.hgl:2:12 type/pack.const FN-8",
                "m.hgl:2:33 type/pack.default FN-8",
            ],
        ),
        // UNIT-7: a generic default reads no formal argument either; the
        // finding shows the default is read at all.
        (
            "generic",
            "const fn f<const N: list<i64{C}xs>(xs: list<i64>) -> i64 => 1\n",
            &["m.hgl:2:33 name/default.formal_argument UNIT-7"],
            &["m.hgl:2:31 name/default.formal_argument UNIT-7"],
        ),
        // LEX-9: a field named `var` takes its default; `var` is no
        // parameter modifier there.
        (
            "field named var",
            "struct S2 {\n    xs: list<i64>\n    var: list<i64{C}xs\n}\n",
            &["m.hgl:4:22 name/default.formal_argument UNIT-7"],
            &["m.hgl:4:20 name/default.formal_argument UNIT-7"],
        ),
        // The default may begin on the next line, as after `> =`.
        (
            "field on the next line",
            "struct S2 {\n    xs: list<i64{C}\n        xs\n}\n",
            &["m.hgl:4:9 name/default.formal_argument UNIT-7"],
            &["m.hgl:4:9 name/default.formal_argument UNIT-7"],
        ),
        (
            "local on the next line",
            "const fn f() -> i64 {\n    let xs: list<i64{C}\n        xs\n    return 1\n}\n",
            &["m.hgl:4:9 name/name.used_before_declaration UNIT-6"],
            &["m.hgl:4:9 name/name.used_before_declaration UNIT-6"],
        ),
        // GEN-10: a `{` after the glued `>=` begins the default, not a
        // cardinality.
        (
            "pack default in braces",
            "const fn f(xs: ...list<i64{C}{1}) -> i64 => 1\n",
            &[
                "m.hgl:2:29 type/pack.default FN-8",
                "m.hgl:2:32 type/type.mismatch EXPR-5",
            ],
            &[
                "m.hgl:2:27 type/pack.default FN-8",
                "m.hgl:2:30 type/type.mismatch EXPR-5",
            ],
        ),
        // The parser reads no default after a function-typed parameter,
        // so it stays required and follows the omissible one.
        (
            "callback",
            "const fn f(a: i64 = 1, cb: fn(i64) -> list<i64{C}[]) -> i64 => 1\n",
            &["m.hgl:2:24 type/default.order UNIT-8"],
            &["m.hgl:2:24 type/default.order UNIT-8"],
        ),
        // A parameter with a glued default may be omitted, as may a
        // field.
        (
            "omitted argument",
            "const fn f(xs: list<i64{C}[]) -> i64 => 1\nconst fn g() -> i64 => f()\n",
            &[],
            &[],
        ),
        (
            "omitted field",
            "struct S2 { xs: list<i64{C}[] }\nconst fn h() -> S2 => S2()\n",
            &[],
            &[],
        ),
        // Without a default the same omission is rejected.
        (
            "no default",
            "const fn f(xs: list<i64>) -> i64 => 1\nconst fn g() -> i64 => f()\n",
            &["m.hgl:3:24 type/argument.missing EXPR-2"],
            &["m.hgl:3:24 type/argument.missing EXPR-2"],
        ),
    ];
    for (name, source, spaced, glued) in cases {
        let run = |close: &str, expected: &[&str], errors: usize| {
            let text = format!("module m\n{}", source.replace("{C}", close));
            let checked = common::check_broken(&[("m.hgl", &text)]);
            assert_eq!(checked.front_end_errors, errors, "{name} `{close}`");
            assert_eq!(checked.summary(), expected, "{name} `{close}`");
        };
        // The glued spelling is a front-end error (LEX-17); the spaced
        // one is not, but for the rejected default of a `var` or callback parameter.
        let spaced_errors = usize::from(matches!(name, "var parameter" | "callback"));
        let glued_errors = spaced_errors + usize::from(source.contains("{C}"));
        run("> = ", spaced, spaced_errors);
        run(">=", glued, glued_errors);
    }
}
