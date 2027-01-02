//! The analyser against the rules on named operator requirements: what
//! a declaration requires of its generic parameters is callable in its
//! body, and is tested where a call selects it. Each test cites its
//! rule.
//!
//! A finding is written `file:line:column category/code rule`.

mod core_comparison;
mod cycles;
mod equated_sizes;
mod memberships;
mod named_operators;
mod packs_and_keys;
mod reflected_members;
mod refused_fields;
mod result_arrows;
mod sides;

use crate::common;

use common::{Checked, body, check, locals, module, selected_in_instances};
use hgl_analyser::Detail;
use hgl_analyser::hir::{
    Answer, BinaryOperator, Body, Callee, Expr, ExprKind, Stmt, ValueCategory,
};
use hgl_analyser::limits::{Limit, Limits};

/// No lines.
const NONE: [&str; 0] = [];

const UNORDERED_COMPARISON: &str = "
struct Account { id: i64 }
impl const fn compare_{ordered: false}(lhs: Account, rhs: Account) -> CmpResult =>
    if lhs.id == rhs.id { .equivalent } else { .unordered }
";

/// GEN-44 and GEN-46: the four ordering operators reject, including the
/// named form and a callback. The declaration is reported as related evidence.
#[test]
fn a_comparison_without_order_refuses_ordering() {
    let checked = module(&format!(
        "{UNORDERED_COMPARISON}
const fn below(a: Account, b: Account) -> bool => a < b
const fn at_most(a: Account, b: Account) -> bool => a <= b
const fn above(a: Account, b: Account) -> bool => a > b
const fn at_least(a: Account, b: Account) -> bool => ge_(a, b)
const fn apply(a: Account, b: Account, f: const fn(Account, Account) -> bool) -> bool => f(a, b)
const fn callback(a: Account, b: Account) -> bool => apply(a, b, lt_)
"
    ));
    let operators: Vec<_> = checked
        .findings
        .iter()
        .filter(|finding| finding.code == "operator/operator.unordered")
        .map(|finding| finding.primary.as_str())
        .collect();
    assert_eq!(
        operators,
        ["<", "<=", ">", "ge_", "lt_"],
        "{}",
        checked.report
    );
    assert_eq!(
        checked
            .findings
            .iter()
            .filter(|finding| {
                let [related] = finding.related.as_slice() else {
                    return false;
                };
                order_related_at(&checked, related, "compare_")
                    && related.message == "this `compare_` candidate has no order"
            })
            .count(),
        5,
        "{}",
        checked.report
    );
}

/// GEN-44 and GEN-45: the generic order condition does not gate compare_
/// itself. A named requirement can distinguish the two instantiations.
#[test]
fn generic_order_is_tested_with_the_arguments_of_the_comparison() {
    let checked = module(&format!("{UNORDERED_COMPARISON}
struct Boxed<T> {{ item: T }}
impl const fn compare_<T>{{ordered: requires lt_(T, T) -> bool}}(lhs: Boxed<T>, rhs: Boxed<T>) -> CmpResult
    requires compare_(T, T) -> CmpResult => lhs.item <=> rhs.item
const fn no_order<T>(a: T, b: T) -> bool requires !lt_(T, T) -> bool && eq_(T, T) -> bool => a == b
const fn yes_order<T>(a: T, b: T) -> bool requires lt_(T, T) -> bool => a < b
const fn good(a: Boxed<i64>, b: Boxed<i64>) -> bool => yes_order(a, b)
const fn equal(a: Boxed<Account>, b: Boxed<Account>) -> bool => no_order(a, b)
const fn rejected(a: Boxed<Account>, b: Boxed<Account>) -> bool => a < b
"));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(
        checked.findings[0].code, "operator/operator.unordered",
        "{}",
        checked.report
    );
    let [declaration, condition] = checked.findings[0].related.as_slice() else {
        panic!("{}", checked.report);
    };
    assert!(
        order_related_at(&checked, declaration, "compare_<T>")
            && order_related_at(&checked, condition, "lt_(T, T) -> bool}"),
        "{}",
        checked.report
    );
    assert_eq!(condition.message, "this order requirement does not hold");
}

/// Check that the label starts at the expected occurrence in the user source.
fn order_related_at(checked: &Checked, related: &hgl_diagnostics::Related, written: &str) -> bool {
    let source = checked.sources.file(related.location.file);
    source.name() == "m.hgl"
        && source.text().find(written) == Some(related.location.span.start as usize)
}

/// GEN-47.2: a guard-dependent repeat in an inner order condition is
/// replayed from the call that started the outer order test.
#[test]
fn a_nested_guard_repeat_can_remove_the_outer_order() {
    let source = "
abstract struct Sized { size: i64 }
struct Ring<T> : Sized { item: T }
impl const fn compare_(lhs: Sized, rhs: Sized) -> CmpResult => lhs.size <=> rhs.size
impl const fn compare_<T>{ordered: false}(lhs: Ring<T>, rhs: Ring<T>) -> CmpResult
    requires T in {str} && lt_(Ring<T>, Ring<T>) -> bool => lhs.size <=> rhs.size
struct Wrapped { size: i64 }
impl const fn compare_{ordered: requires lt_(Ring<str>, Ring<str>) -> bool}(lhs: Wrapped, rhs: Wrapped) -> CmpResult =>
    lhs.size <=> rhs.size
const fn below(a: Wrapped, b: Wrapped) -> bool => a < b
";
    for prefix in ["", "!"] {
        // GEN-45: `Wrapped` states an order condition and no `requires` (#5218).
        let text = source.replace(
            "ordered: requires lt_",
            &format!("ordered: requires {prefix}lt_"),
        );
        let checked = module(&text);
        assert!(
            checked.findings.iter().any(|finding| {
                finding.code == "constraint/requires.cycle" && finding.primary == "<"
            }),
            "{}",
            checked.report
        );
    }
}

/// GEN-44b.3: a singleton bound gives no ordering evidence for a type
/// whose comparison is unordered.
#[test]
fn a_singleton_generic_bound_does_not_prove_order() {
    let checked = module(&format!(
        "{UNORDERED_COMPARISON}
const fn below<T>(a: T, b: T) -> bool requires T in {{Account}} => a < b
"
    ));
    assert!(
        checked.findings.iter().any(|finding| {
            finding.code == "operator/operator.no_candidate" && finding.primary == "<"
        }),
        "{}",
        checked.report
    );
}

/// GEN-44a.2: an exact generic comparison beats a concrete one that
/// widens both operands to their parent before R6 compares signatures.
#[test]
fn exact_order_candidate_wins_before_structural_specificity() {
    let checked = module(
        "
abstract struct Market { id: i64 }
struct Exchange : Market {}
impl const fn compare_{ordered: false}(lhs: Market, rhs: Market) -> CmpResult => .unordered
impl const fn compare_<T>(lhs: T, rhs: T) -> CmpResult requires T in {Exchange} => .less
const fn before(a: Exchange, b: Exchange) -> bool => a < b
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-45 and GEN-46: the metadata belongs only to compare_, appears
/// once, and cannot come from a call option.
#[test]
fn order_statement_checks_its_declaration_and_options() {
    let checked = module("
struct Account { id: i64 }
const fn ordinary{ordered: false}(n: i64) -> i64 => n
impl const fn compare_{ordered: false, ordered: false, required: bool}(lhs: Account, rhs: Account) -> CmpResult => .equivalent
");
    assert_eq!(
        checked
            .findings
            .iter()
            .filter(|finding| finding.code == "function-kind/parameter.configuration")
            .count(),
        3,
        "{}",
        checked.report,
    );
}

/// GEN-13d: a doubled type can exhaust substitution before the depth limit.
#[test]
fn tuple_growth_in_a_requirement_reports_the_instance_limit() {
    let checked = module(concat!(
        "operator grow<T>(v: T) -> i64\n",
        "impl const fn grow<T>(v: T) -> i64 requires grow(tuple<T, T>) -> i64 => 1\n",
        "const fn call_grow() -> i64 => grow(1)\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/generic.instance_limit");
}

/// GEN-13d, GEN-16: the field doubles the argument past the bound.
/// The written Wide application and both calls that need the requirement
/// report the limit. Neither polarity can use exhaustion as proof.
#[test]
fn a_listed_field_past_the_bound_leaves_both_requirements_unknown() {
    let label = "x".repeat(Limits::DEFAULT.of(Limit::ArgumentText) / 2);
    let checked = module(&format!(
        "struct Labels<const A: str, const B: str> {{ value: i64 }}\n\
         struct Wide<const S: str> {{ field: Labels<S, S> }}\n\
         operator pick<T, O>(x: T) -> O requires O in {{Wide<\"{label}\">, T}}\n\
         impl const fn pick<T>(x: T) -> T => x\n\
         const fn positive<T>(x: T) -> T requires pick(T) -> T => x\n\
         const fn negative<T>(x: T) -> T requires !pick(T) -> T => x\n\
         const fn yes() -> i64 => positive(1)\n\
         const fn no() -> i64 => negative(1)\n"
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:4:47 type/generic.instance_limit GEN-13",
            "m.hgl:8:26 type/generic.instance_limit GEN-13",
            "m.hgl:9:25 type/generic.instance_limit GEN-13",
        ]
    );
}

#[test]
fn a_type_inequality_tests_the_resolved_argument() {
    // GEN-3: `T != f64` tests a known type as `!(T == f64)` and binds nothing.
    let declaration = "const fn non_float<T>(value: T) -> T requires T != f64 => value\n";
    let accepted = module(&format!(
        "{declaration}const fn good() -> i64 => non_float(7)\n"
    ));
    assert_eq!(accepted.summary(), NONE);

    let rejected = module(&format!(
        "{declaration}const fn bad() -> f64 => non_float(1.0)\n"
    ));
    assert!(
        rejected
            .findings
            .iter()
            .any(|finding| finding.code == "constraint/requires.unmet"),
        "{}",
        rejected.report
    );
}

/// What each statement of `name` that holds a call calls: the name of
/// the operator a requirement names, `candidate` for a candidate
/// selected, and `none` for a call with no callee.
fn callees(checked: &Checked, name: &str) -> Vec<String> {
    fn of(checked: &Checked, value: &Expr, found: &mut Vec<String>) {
        if let ExprKind::Call { callee, .. } = &value.kind {
            found.push(match callee {
                Callee::Required {
                    operator: (module, declaration),
                    ..
                } => checked.program.modules[*module].declarations[*declaration]
                    .name
                    .clone(),
                Callee::Candidate { .. } => "candidate".to_string(),
                Callee::Function { .. } => "function".to_string(),
                Callee::Parameter { .. }
                | Callee::Anonymous(_)
                | Callee::DeferredOperator(_)
                | Callee::DeferredPackCall
                | Callee::DeferredValue
                | Callee::UnreadWithConnection
                | Callee::UnreadWithoutResult
                | Callee::Unread => "none".to_string(),
            });
        }
    }
    let mut found = Vec::new();
    for statement in &body(checked, name).statements {
        match statement {
            Stmt::Declare {
                value: Some(value), ..
            }
            | Stmt::Return {
                value: Some(value), ..
            }
            | Stmt::Expr(value) => of(checked, value, &mut found),
            Stmt::Hook { body, .. } => {
                for statement in body {
                    if let Stmt::Return {
                        value: Some(value), ..
                    } = statement
                    {
                        of(checked, value, &mut found);
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// The source of each candidate of this module selected in `name`.
fn selected_sources(checked: &Checked, name: &str) -> Vec<String> {
    let mut found = Vec::new();
    hgl_analyser::hir::walk_statements(&body(checked, name).statements, &mut |value| {
        let ExprKind::Call {
            callee:
                Callee::Candidate {
                    module,
                    declaration,
                    ..
                },
            ..
        } = &value.kind
        else {
            return;
        };
        let declared = &checked.program.modules[*module].declarations[*declaration];
        if checked.sources.file(declared.at.file).name() == "m.hgl" {
            let text = checked
                .program
                .source(declared.at.file)
                .expect("analysed file has source text")
                .slice(declared.span());
            found.push(text.to_string());
        }
    });
    found
}

/// An answer as a test reads it: the candidate as `name(types)`, with
/// what answers its own requirements after it in brackets; `stated N`
/// for the enclosing declaration's requirement N; `unread`.
fn answer(checked: &Checked, answer: &Answer) -> String {
    match answer {
        Answer::Candidate {
            module,
            declaration,
            requirements,
            ..
        } => {
            let declared = &checked.program.modules[*module];
            let Some(Detail::Callable(signature)) = declared.details.get(*declaration) else {
                panic!("a candidate has a signature");
            };
            let types: Vec<String> = signature
                .parameters
                .iter()
                .map(|parameter| parameter.ty.to_string())
                .collect();
            let name = &declared.declarations[*declaration].name;
            let own: Vec<String> = requirements
                .iter()
                .map(|own| self::answer(checked, own))
                .collect();
            if own.is_empty() {
                format!("{name}({})", types.join(", "))
            } else {
                format!("{name}({}) [{}]", types.join(", "), own.join(", "))
            }
        }
        Answer::Stated(index) => format!("stated {index}"),
        Answer::Unread => "unread".to_string(),
    }
}

/// What answers the requirements of the callee of each call in `name`,
/// in the order the calls are met; and for a call of what the
/// declaration requires, `requirement N`.
fn answers(checked: &Checked, name: &str) -> Vec<String> {
    answers_in(checked, body(checked, name))
}

fn answers_in(checked: &Checked, body: &Body) -> Vec<String> {
    let mut found = Vec::new();
    hgl_analyser::hir::walk_statements(&body.statements, &mut |value| {
        let ExprKind::Call { callee, .. } = &value.kind else {
            return;
        };
        match callee {
            Callee::Function { requirements, .. } | Callee::Candidate { requirements, .. } => {
                let each: Vec<String> = requirements
                    .iter()
                    .map(|one| answer(checked, one))
                    .collect();
                found.push(each.join(", "));
            }
            Callee::Required { requirement, .. } => {
                found.push(format!("requirement {requirement}"))
            }
            Callee::Parameter { .. }
            | Callee::Anonymous(_)
            | Callee::DeferredOperator(_)
            | Callee::DeferredPackCall
            | Callee::DeferredValue
            | Callee::UnreadWithConnection
            | Callee::UnreadWithoutResult
            | Callee::Unread => found.push("none".to_string()),
        }
    });
    found
}

/// GEN-2 and GEN-3: a positive conjunctive equality supplies an otherwise
/// unresolved generic value at a call. Conjuncts are revisited so a known
/// value can pass through another generic. Explicit arguments still decide
/// first, a default remains a fallback, and negation or disjunction only tests
/// an already-resolved value.
#[test]
fn a_positive_value_equality_binds_a_calls_generic() {
    let checked = module(concat!(
        "const fn pinned<const N: i64 = 4>() -> i64 requires N == 3 => N\n",
        "const fn chained<const N: i64, const M: i64>() -> bool requires N == M && M == 3 => true\n",
        "const fn negated<const N: i64>() -> bool requires !(N == 3) => true\n",
        "const fn either<const N: i64>() -> bool requires N == 3 || N == 4 => true\n",
        "test inferred {\n",
        "    assert pinned() == 3\n",
        "    assert chained()\n",
        "}\n",
        "test explicit { assert pinned<3>() == 3 }\n",
        "test rejected { assert pinned<4>() == 3 }\n",
        "test not_negated { assert negated() }\n",
        "test not_either { assert either() }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:24 constraint/requires.unmet GEN-3",
            "m.hgl:12:27 type/generic.unresolved GEN-8",
            "m.hgl:13:26 type/generic.unresolved GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3 and GEN-7: a singleton positive type equality also checks the
/// declaration's body and the inferred result of its call.
#[test]
fn a_positive_type_equality_checks_the_declaration_body() {
    let checked = module(concat!(
        "const fn fixed<T>() -> T requires T == i64 => 7\n",
        "test bound {\n",
        "    let inferred = fixed()\n",
        "    assert type(inferred) == type(0)\n",
        "    assert inferred == 7\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2: positive equalities propagate fallback values and decide a generic
/// before a default does. GEN-8d: a default is "the last thing tried", so
/// what the entries of a written list say of `N` stands before it.
#[test]
fn positive_value_equalities_resolve_default_interactions() {
    let checked = module(concat!(
        "const fn linked<const N: i64, const M: i64 = 3>() -> i64 requires N == M => N\n",
        "const fn sized<const N: i64 = 2>(items: list<i64, N>) -> i64 requires N == 3 => N\n",
        "test linked { assert linked() == 3 }\n",
        "test sized { assert sized([1, 2, 3]) == 3 }\n",
        "test rejected { assert sized([1, 2]) == 2 }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-2d.4, GEN-3c, GEN-7c: an equality copies a symbolic Boolean default.
#[test]
fn equality_binds_from_a_symbolic_boolean_default() {
    let checked = module(concat!(
        "struct Box<const flag: bool> { x: i64 }\n",
        "const fn f<const m: bool, const j: bool, const k: bool = if m { true } else { false }>(x: Box<m>) -> i64 requires j == k => 1\n",
        "const fn known<const m: bool>(x: Box<m>) -> i64 => f(x)\n",
        "const fn inverse<const m: bool, const j: bool, const k: bool = if m { false } else { true }>(x: Box<m>) -> i64 requires j == k => 1\n",
        "const fn known_inverse<const m: bool>(x: Box<m>) -> i64 => inverse(x)\n",
        "const fn negated<const m: bool, const j: bool, const k: bool = if !m { true } else { false }>(x: Box<m>) -> i64 requires j == k => 1\n",
        "const fn known_negated<const m: bool>(x: Box<m>) -> i64 => negated(x)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2 and GEN-3: defaults of generic value parameters are taken together
/// and last of all, so declared order never changes whether a call is
/// admitted or what it resolves. Two defaults an equality ties reject in
/// either declared order, equal defaults resolve a parameter nothing else
/// gives, and a struct type written bare takes its defaults together too.
#[test]
fn generic_value_defaults_are_taken_together_and_last_of_all() {
    let checked = module(concat!(
        "const fn both<const N: i64 = 2, const M: i64 = 3>() -> i64 requires N == M => N\n",
        "const fn swapped<const M: i64 = 3, const N: i64 = 2>() -> i64 requires N == M => N\n",
        "const fn three<const N: i64, const M: i64 = 3, const K: i64 = 4>() -> i64 requires N == M && N == K => N\n",
        "const fn agreed<const N: i64, const M: i64 = 3, const K: i64 = 3>() -> i64 requires N == M && N == K => N\n",
        "struct Pair<const N: i64 = 2, const M: i64 = 3> requires N == M { value: i64 }\n",
        "const fn takes(pair: Pair) -> i64 => pair.value\n",
        "test written { assert both<4>() == 4 }\n",
        "test written_swapped { assert swapped<4>() == 4 }\n",
        "test rejected_both { assert both() == 2 }\n",
        "test rejected_swapped { assert swapped() == 3 }\n",
        "test rejected_three { assert three() == 3 }\n",
        "test defaults_agree { assert agreed() == 3 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:22 constraint/requires.unmet GEN-3",
            "m.hgl:10:29 constraint/requires.unmet GEN-3",
            "m.hgl:11:32 constraint/requires.unmet GEN-3",
            "m.hgl:12:30 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2: equality-resolved values are propagated through dependent defaults
/// before contextual arguments take their types.
#[test]
fn positive_value_equalities_recompute_dependent_defaults() {
    let checked = module(concat!(
        "const fn dependent<const N: i64, const M: i64 = N>() -> i64 requires N == 3 => M\n",
        "const fn sized_dependent<const N: i64 = 2, const M: i64 = N>(items: list<i64, M>) -> i64 requires N == 3 => M\n",
        "test dependent { assert dependent() == 3 }\n",
        "test sized { assert sized_dependent([1, 2, 3]) == 3 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-8d, EXPR-9: a written list says what `M` is, and the dependent
/// default the equality resolves is not taken.
#[test]
fn a_written_list_decides_a_dependent_size_before_its_default() {
    let checked = module(concat!(
        "const fn sized<const N: i64 = 2, const M: i64 = N>(items: list<i64, M>) -> i64 requires N == 3 => M\n",
        "test shorter { assert sized([1, 2]) == 2 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-8d, EXPR-9: the same where the default follows an equality chain.
#[test]
fn a_written_list_decides_a_chained_size_before_its_default() {
    let checked = module(concat!(
        "const fn chained<const N: i64 = 2, const K: i64, const M: i64 = N>(items: list<i64, M>) -> i64 requires N == K && K == 3 => M\n",
        "test accepted { assert chained([1, 2, 3]) == 3 }\n",
        "test shorter { assert chained([1, 2]) == 2 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-8d, EXPR-9: each of two written lists says what its own size is.
#[test]
fn each_written_list_decides_its_own_size_before_a_default() {
    let checked = module(concat!(
        "const fn pair<const N: i64 = 2, const M: i64 = N>(a: list<i64, N>, b: list<i64, M>) -> i64 requires N == 3 => M\n",
        "test shorter { assert pair([1, 2, 3], [1, 2]) == 2 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3: "A call of a function whose `requires` does not hold with
/// the generic arguments the call resolves is rejected". The condition
/// is a membership of a type, a comparison of a generic value
/// parameter, given or left to its default, or a named operator
/// requirement (GEN-16), and it is reported at the call. Nothing
/// answers the requirement of such a call.
#[test]
fn a_call_that_does_not_meet_its_callees_requires_is_rejected() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "const fn twice<T>(value: T) -> T requires add_(T, T) -> T => value + value\n",
        "const fn numeric<T>(value: T) -> T requires T in {i64, f64} => value\n",
        "const fn exact<T>(value: T) -> T requires T == i64 => value\n",
        "const fn pick<const mode: Mode = .fast>(value: i64) -> i64\n",
        "    requires mode == .fast => value\n",
        "const fn eager<const mode: Mode = .slow>(value: i64) -> i64\n",
        "    requires mode == .fast => value\n",
        // Each holds.
        "const fn fine() -> i64 =>\n",
        "    twice(2) + numeric(3) + exact(4) + pick(5) + pick(6, mode: .fast) + eager(7, mode: .fast)\n",
        "const fn real() -> f64 => numeric(1.5)\n",
        // No value `add_` takes two `bool`.
        "const fn neither() -> bool => twice(true)\n",
        "const fn text() -> str => numeric(\"x\")\n",
        "const fn inexact() -> f64 => exact(1.5)\n",
        "const fn slow() -> i64 => pick(1, mode: .slow)\n",
        // The equality decides before the conflicting fallback default.
        "const fn defaulted() -> i64 => eager(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:31 constraint/requires.unmet GEN-3",
            "m.hgl:14:27 constraint/requires.unmet GEN-3",
            "m.hgl:15:30 constraint/requires.unmet GEN-3",
            "m.hgl:16:27 constraint/requires.unmet GEN-3",
        ]
    );
    assert_eq!(answers(&checked, "neither"), ["unread"]);
}

/// GEN-3: "and so is an application of a struct whose `requires` does
/// not hold with its arguments": where the struct is constructed, its
/// arguments written or found from its fields (GEN-2), and where a type
/// that applies it is written, at any depth.
#[test]
fn an_application_that_does_not_meet_a_structs_requires_is_rejected() {
    let checked = module(concat!(
        "struct Sized<T> requires T in {i64, f64} { value: T }\n",
        "struct Summed<T> requires add_(T, T) -> T { value: T }\n",
        "const fn made() -> Sized<i64> => Sized(value: 1)\n",
        "const fn written() -> Sized<f64> => Sized<f64>(value: 1.5)\n",
        "const fn summed() -> Summed<i64> => Summed(value: 1)\n",
        "const fn found() -> bool {\n",
        "    let held = Sized(value: \"x\")\n",
        "    return true\n",
        "}\n",
        "const fn given() -> bool {\n",
        "    let held = Sized<str>(value: \"x\")\n",
        "    return true\n",
        "}\n",
        "const fn taken(held: Sized<str>) -> bool => true\n",
        "const fn nested(held: list<Sized<bool>>) -> bool => true\n",
        // A named operator requirement is told where the struct is
        // constructed.
        "const fn unsummed() -> bool {\n",
        "    let held = Summed(value: true)\n",
        "    return true\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:16 constraint/requires.unmet GEN-3",
            "m.hgl:12:16 constraint/requires.unmet GEN-3",
            "m.hgl:15:22 constraint/requires.unmet GEN-3",
            "m.hgl:16:23 constraint/requires.unmet GEN-3",
            "m.hgl:18:16 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-7: "A generic body is checked under its stated requirements". A
/// call there whose types name the body's own generic parameter leaves a
/// named operator requirement of its callee to each instance, whether or
/// not the body states it (GEN-7c, condition 6). A membership the body does
/// not state is not known to hold, and the call rejects where the body is
/// declared
/// (GEN-7: "It is judged once, where it is declared, by what its
/// `requires` states"; hhenson/hgl_spec#144).
#[test]
fn a_call_in_a_generic_body_meets_what_the_body_states() {
    let checked = module(concat!(
        "const fn twice<T>(value: T) -> T requires add_(T, T) -> T => value + value\n",
        "const fn numeric<T>(value: T) -> T requires T in {i64, f64} => value\n",
        "const fn stated<U>(value: U) -> U requires add_(U, U) -> U => twice(value)\n",
        "const fn unstated<U>(value: U) -> U => twice(value)\n",
        "const fn member<U>(value: U) -> U => numeric(value)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            // GEN-16i: `stated` states what `twice` uses.
            "m.hgl:4:44 warning/requires.unused GEN-16i",
            "m.hgl:6:38 constraint/requires.unmet GEN-7",
        ]
    );
}

/// GEN-8: "A call may supply its generic arguments as a generic
/// constructor does ... The value a call gives a generic value
/// parameter is a compile-time constant: a literal, an enum member
/// however it is written (TYPE-7), `Zero.nan` or `.nan`, a constant
/// (UNIT-13) ... or a constant expression of those". GEN-3: a
/// `requires` is held to the value however it is written and wherever
/// it is given: after the callee's name or by name, in a call, a
/// construction and a type.
#[test]
fn a_requires_is_held_to_a_generic_value_however_it_is_written() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "const SLOW: Mode = .slow\n",
        "const OFF: bool = false\n",
        "const fn pick<const enabled: bool>(value: i64) -> i64 requires enabled == true => value\n",
        "const fn moded<const mode: Mode = .fast>(value: i64) -> i64\n",
        "    requires mode == .fast => value\n",
        "const fn sized<const size: i64>(value: i64) -> i64 requires size in {2, 3} => value\n",
        "const fn named<const label: str>(value: i64) -> i64 requires label == \"a\" => value\n",
        "const fn real<const scale: f64>(value: i64) -> i64 requires scale == 1.5 => value\n",
        "struct Flag<const on: bool> requires on == true { value: i64 }\n",
        "struct Moded<const mode: Mode> requires mode == .fast { value: i64 }\n",
        // Line 13: each of these does not hold.
        "const fn a() -> i64 => pick<false>(1)\n",
        "const fn b() -> i64 => pick(1, enabled: false)\n",
        "const fn c() -> i64 => moded<.slow>(1)\n",
        "const fn d() -> i64 => moded<Mode.slow>(1)\n",
        "const fn e() -> i64 => moded<SLOW>(1)\n",
        "const fn f() -> i64 => moded(1, mode: SLOW)\n",
        "const fn g() -> i64 => sized<4>(1)\n",
        "const fn h() -> i64 => sized<1 + 3>(1)\n",
        "const fn i() -> i64 => named<\"b\">(1)\n",
        "const fn j() -> i64 => real<2.5>(1)\n",
        "const fn k() -> i64 => real(1, scale: 2.5)\n",
        "const fn l() -> i64 => pick<OFF>(1)\n",
        "const fn m(held: Flag<false>) -> i64 => 1\n",
        "const fn n(held: Moded<.slow>) -> i64 => 1\n",
        "const fn o(held: Moded<Mode.slow>) -> i64 => 1\n",
        "const fn p(held: list<Flag<false>>) -> i64 => 1\n",
        "const fn q(held: Moded<SLOW>) -> i64 => 1\n",
        "const fn r() -> i64 {\n",
        "    let held = Flag<false>(value: 1)\n",
        "    return 1\n",
        "}\n",
        "const fn s() -> i64 {\n",
        "    let held = Moded<SLOW>(value: 1)\n",
        "    return 1\n",
        "}\n",
        // Each of these holds.
        "const fn fine(x: Flag<true>, y: Moded<.fast>, z: Moded<Mode.fast>) -> i64 =>\n",
        "    pick<true>(1) + moded<.fast>(1) + moded<Mode.fast>(1) + moded(1) + sized<2>(1)\n",
        "    + named<\"a\">(1) + real<1.5>(1) + Flag<true>(value: 1).value\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:24 constraint/requires.unmet GEN-3",
            "m.hgl:14:24 constraint/requires.unmet GEN-3",
            "m.hgl:15:24 constraint/requires.unmet GEN-3",
            "m.hgl:16:24 constraint/requires.unmet GEN-3",
            "m.hgl:17:24 constraint/requires.unmet GEN-3",
            "m.hgl:18:24 constraint/requires.unmet GEN-3",
            "m.hgl:19:24 constraint/requires.unmet GEN-3",
            "m.hgl:20:24 constraint/requires.unmet GEN-3",
            "m.hgl:21:24 constraint/requires.unmet GEN-3",
            "m.hgl:22:24 constraint/requires.unmet GEN-3",
            "m.hgl:23:24 constraint/requires.unmet GEN-3",
            "m.hgl:24:24 constraint/requires.unmet GEN-3",
            "m.hgl:25:18 constraint/requires.unmet GEN-3",
            "m.hgl:26:18 constraint/requires.unmet GEN-3",
            "m.hgl:27:18 constraint/requires.unmet GEN-3",
            "m.hgl:28:18 constraint/requires.unmet GEN-3",
            "m.hgl:29:18 constraint/requires.unmet GEN-3",
            "m.hgl:31:16 constraint/requires.unmet GEN-3",
            "m.hgl:35:16 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-3: a function, and a struct, with no generic parameter may
/// state a `requires` of types it names itself, and a call, a
/// construction and a written type are held to it.
#[test]
fn a_requires_with_no_generic_parameter_is_held_too() {
    let checked = module(concat!(
        "const fn blocked(value: i64) -> i64 requires add_(bool, bool) -> bool => value\n",
        "const fn open(value: i64) -> i64 requires add_(i64, i64) -> i64 => value + value\n",
        "fn node_blocked(value: i64) -> i64 requires add_(bool, bool) -> bool {\n",
        "    when { return value }\n",
        "}\n",
        "struct Shut requires add_(bool, bool) -> bool { value: i64 }\n",
        "struct Ajar requires add_(i64, i64) -> i64 { value: i64 }\n",
        // Line 9.
        "const fn a() -> i64 => blocked(1)\n",
        "const fn b() -> i64 => open(1)\n",
        "fn c(value: i64) -> i64 => node_blocked(value)\n",
        "const fn d() -> i64 => Shut(value: 1).value\n",
        "const fn e() -> i64 => Ajar(value: 1).value\n",
        "const fn f(held: Shut, other: Ajar) -> i64 => 1\n",
        "test g {\n",
        "    let seen = eval node_blocked(value: [1])\n",
        "}\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:9:24 constraint/requires.unmet GEN-3",
            "m.hgl:11:28 constraint/requires.unmet GEN-3",
            "m.hgl:12:24 constraint/requires.unmet GEN-3",
            "m.hgl:14:18 constraint/requires.unmet GEN-3",
            "m.hgl:16:21 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-3, GEN-5, GEN-7b, GEN-7c, GEN-16: no `list<U>` is an `i64` or a `str`,
/// whatever U is. So a call of an operator that asks for one of them has no
/// candidate where the body is declared, and a requirement that nothing
/// answers it holds (#2783).
#[test]
fn a_type_built_from_the_bodys_parameter_is_told_apart_from_another() {
    for asked in ["T in {i64, str}", "T == i64", "i64 == T"] {
        let checked = module(&format!(
            "operator mark<T>(v: T) -> i64 requires {asked}\n\
             impl const fn mark<T>(v: T) -> i64 => 1\n\
             const fn need<T>(v: T) -> i64 requires !(mark(T) -> i64) => 1\n\
             const fn bare<U>(v: list<U>) -> i64 => mark(v)\n\
             const fn relay<U>(v: list<U>) -> i64 => need(v)\n\
             const fn used() -> i64 => relay([1])\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:5:40 operator/operator.no_candidate GEN-5"],
            "{asked}: {}",
            checked.report
        );
    }
}

/// GEN-3, GEN-7c: a relation is told false of a caller's type only where no
/// instance makes the two one type: `delta<U>` and the delta of a window of U
/// may each be an `i64` (TYPE-16), and a pack may hold any number of types
/// (GEN-10, GEN-30) (#2783).
#[test]
fn a_type_that_an_instance_can_make_the_other_is_not_told_apart() {
    let source = |other: &str, generics: &str, ty: &str| {
        format!(
            "const fn need<T>(v: T) -> i64 requires T != {other} => 1\n\
             const fn relay<{generics}>(v: {ty}) -> i64 => need(v)\n"
        )
    };
    for (other, generics, ty) in [
        ("i64", "U", "U"),
        ("i64", "U", "delta<U>"),
        ("i64", "U", "delta<rolling_window<U, 5>>"),
        ("list<i64>", "U", "list<U>"),
        ("tuple<i64, str>", "U, V", "tuple<U, V>"),
        ("tuple<i64, str>", "...Us", "tuple<...Us>"),
        ("tuple<list<i64>, str>", "...Us", "tuple<...list<Us>>"),
    ] {
        let checked = module(&source(other, generics, ty));
        let codes: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            codes,
            ["constraint/requires.unmet"],
            "{ty} and {other}: {}",
            checked.report
        );
    }
    for (other, generics, ty) in [
        ("i64", "U", "list<U>"),
        ("i64", "U", "U?"),
        ("i64", "U", "delta<set<U>>"),
        ("list<i64>", "U", "list<list<U>>"),
        ("tuple<i64, str>", "U", "tuple<bool, U>"),
        ("list<i64>", "...Us", "tuple<...Us>"),
    ] {
        let checked = module(&source(other, generics, ty));
        assert!(!checked.rejected, "{ty} and {other}: {}", checked.report);
    }
}

/// GEN-7b, GEN-7c: a recursive generic candidate keeps substituted compound
/// types that mention its own generic parameters when checking its `requires`
/// (`!=`, `!(==)`, `==`, and alongside option guards) (#3063).
#[test]
fn a_recursive_candidate_requires_keeps_substituted_compound_types() {
    for guard in ["Box<V> != i64", "!(Box<V> == i64)"] {
        let checked = module(&format!(
            "struct Box<X> {{ value: X }}\n\
             operator depth<V>(value: V, n: i64) -> i64\n\
             impl const fn depth<V>(value: V, n: i64) -> i64 requires {guard} {{\n\
                 if n <= 0 {{ return 1 }}\n\
                 return depth(Box(value: value), n - 1)\n\
             }}\n"
        ));
        assert!(!checked.rejected, "{guard}: {}", checked.report);
    }

    let step = module(concat!(
        "operator step<A, B>(a: A, b: B, n: i64) -> i64\n",
        "impl const fn step<A, B>(a: A, b: B, n: i64) -> i64 requires A == list<B> {\n",
        "    if n <= 0 { return 1 }\n",
        "    let xs: list<B> = [b]\n",
        "    return step(xs, b, n - 1)\n",
        "}\n",
        "const fn used() -> i64 => step([1], 1, 2)\n",
    ));
    assert!(!step.rejected, "{}", step.report);

    // Shadowed parameter name in a non-recursive caller and option guard alongside
    // a recursive compound-type `requires` both remain accepted.
    let combined = module(concat!(
        "enum Mode { fast, slow }\n",
        "struct Box<X> { value: X }\n",
        "operator non_int<V>(value: V) -> i64\n",
        "impl const fn non_int<V>(value: V) -> i64 requires Box<V> != i64 => 1\n",
        "const fn caller<V>(value: V) -> i64 => non_int(value)\n",
        "operator opt_depth<V, const mode: Mode = .fast>(value: V, n: i64) -> i64\n",
        "impl const fn opt_depth<V, const mode: Mode = .fast>(value: V, n: i64) -> i64\n",
        "    requires mode == .fast && Box<V> != i64\n",
        "{\n",
        "    if n <= 0 { return 1 }\n",
        "    return opt_depth(Box(value: value), n - 1)\n",
        "}\n",
    ));
    assert!(!combined.rejected, "{}", combined.report);
}

/// GEN-5, GEN-7b, GEN-7c: preserving symbolic compound types in recursive
/// candidate admission does not admit unmet `requires`, types that an instance
/// can still equate, shadowed unstated parameters, or unsupplied (`NoResult`)
/// parameters (#3063).
#[test]
fn a_recursive_candidate_requires_still_rejects_unmet_and_unsupplied() {
    let unmet_eq = module(concat!(
        "struct Box<X> { value: X }\n",
        "operator bad_eq<V>(value: V, n: i64) -> i64\n",
        "impl const fn bad_eq<V>(value: V, n: i64) -> i64 requires Box<V> == i64 {\n",
        "    if n <= 0 { return 1 }\n",
        "    return bad_eq(Box(value: value), n - 1)\n",
        "}\n",
    ));
    assert_eq!(
        unmet_eq.summary(),
        ["m.hgl:6:12 operator/operator.no_candidate GEN-5"],
        "{}",
        unmet_eq.report
    );

    let unmet_step = module(concat!(
        "operator bad_step<A, B>(a: A, b: B, n: i64) -> i64\n",
        "impl const fn bad_step<A, B>(a: A, b: B, n: i64) -> i64 requires A == list<B> {\n",
        "    if n <= 0 { return 1 }\n",
        "    let xs: list<A> = [a]\n",
        "    return bad_step(xs, b, n - 1)\n",
        "}\n",
    ));
    assert_eq!(
        unmet_step.summary(),
        ["m.hgl:6:12 operator/operator.no_candidate GEN-5"],
        "{}",
        unmet_step.report
    );

    // `list<V>` can still meet `list<i64>` (when `V = i64`), so `V != list<i64>`
    // does not prove `list<V> != list<i64>`.
    let may_meet = module(concat!(
        "operator bad_list<V>(value: V, n: i64) -> i64\n",
        "impl const fn bad_list<V>(value: V, n: i64) -> i64 requires V != list<i64> {\n",
        "    if n <= 0 { return 1 }\n",
        "    return bad_list([value], n - 1)\n",
        "}\n",
    ));
    assert_eq!(
        may_meet.summary(),
        ["m.hgl:5:12 operator/operator.no_candidate GEN-5"],
        "{}",
        may_meet.report
    );

    // Truly unsupplied callee generic parameter in a recursive self-call
    // must stay unknown rather than being confused with the caller's own `U`.
    let unsupplied = module(concat!(
        "operator make<T, U>(x: T, n: i64) -> U?\n",
        "impl const fn make<T, U>(x: T, n: i64) -> U? requires U != i64 {\n",
        "    if n <= 0 { return null }\n",
        "    let ignored = make(x, n - 1)\n",
        "    return null\n",
        "}\n",
    ));
    assert_eq!(
        unsupplied.summary(),
        ["m.hgl:5:19 operator/operator.no_candidate GEN-5"],
        "{}",
        unsupplied.report
    );

    // Shadowed parameter name in a non-recursive caller without stating the bound.
    let shadowed = module(concat!(
        "operator non_int<V>(value: V) -> i64\n",
        "impl const fn non_int<V>(value: V) -> i64 requires V != i64 => 1\n",
        "const fn caller<V>(value: V) -> i64 => non_int(value)\n",
    ));
    assert_eq!(
        shadowed.summary(),
        ["m.hgl:4:40 operator/operator.no_candidate GEN-5"],
        "{}",
        shadowed.report
    );
}

/// GEN-7c, TYPE-9, TYPE-14: a nullable atomic payload can become the
/// same nullable type as the other operand.
#[test]
fn a_nullable_atomic_payload_can_meet_a_nullable_type() {
    for (ty, rejects) in [("i64?", true), ("list<i64>?", false)] {
        for condition in ["A != B?", "B? != A"] {
            let checked = module(&format!(
                "fn keep<A, B>(b: B, a: A) -> i64 requires {condition} => 1\n\
                 fn outer<U>(xs: atomic<U?>, n: {ty}) -> i64 => keep<{ty}, atomic<U?>>(xs, n)\n"
            ));
            assert_eq!(
                checked.findings.len(),
                if rejects { 1 } else { 0 },
                "{}",
                checked.report
            );
            if rejects {
                assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
            }
        }

        let checked = module(&format!(
            "operator keep<A, B>(b: B, a: A) -> i64\n\
             impl fn keep<A, B>(b: B, a: A) -> i64 requires !(A in {{B?, str}}) => 1\n\
             fn outer<U>(xs: atomic<U?>, n: {ty}) -> i64 => keep<{ty}, atomic<U?>>(xs, n)\n"
        ));
        assert_eq!(
            checked.findings.len(),
            if rejects { 1 } else { 0 },
            "{}",
            checked.report
        );
        if rejects {
            assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
        }
    }
}

/// GEN-7c, TYPE-9, TYPE-14: inferring A and B from the operands must
/// preserve the possible overlap in both kinds of const call.
#[test]
fn inferred_nullable_atomic_arguments_do_not_prove_disjointness() {
    let checked = module(concat!(
        "const fn keep_fn<A, B>(a: A, b: B) -> i64 requires A != B? => 1\n",
        "const fn outer_fn<U>(xs: atomic<U?>, n: i64?) -> i64 => keep_fn(n, xs)\n",
        "operator keep_op<A, B>(a: A, b: B) -> i64\n",
        "impl const fn keep_op<A, B>(a: A, b: B) -> i64 requires !(A in {B?, str}) => 1\n",
        "const fn outer_op<U>(xs: atomic<U?>, n: i64?) -> i64 => keep_op(n, xs)\n",
    ));
    // FN-1 also rejects the atomic input in a value function. Check that
    // the inferred call itself is rejected during declaration checking.
    for (line, code) in [
        ("m.hgl:3:", "constraint/requires.unmet"),
        ("m.hgl:6:", "operator/operator.no_candidate"),
    ] {
        assert!(
            checked
                .findings
                .iter()
                .any(|finding| finding.at.starts_with(line) && finding.code == code),
            "{}",
            checked.report
        );
    }
}

/// GEN-2: "a generic value parameter that nothing says anything of
/// takes its default". A positive equality supplies a named call's value
/// first, a construction's and a bare type's (GEN-2d, #1117), even
/// when the default names a constant or computes one (UNIT-13).
#[test]
fn a_requires_is_held_to_a_default_that_names_a_constant() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "const SLOW: Mode = .slow\n",
        "const OFF: bool = false\n",
        "const ON: bool = true\n",
        "const TWO: i64 = 2\n",
        "const fn pick<const enabled: bool = OFF>(value: i64) -> i64\n",
        "    requires enabled == true => value\n",
        "const fn keep<const enabled: bool = ON>(value: i64) -> i64\n",
        "    requires enabled == true => value\n",
        "const fn moded<const mode: Mode = SLOW>(value: i64) -> i64\n",
        "    requires mode == .fast => value\n",
        "const fn plus<const size: i64 = TWO + 1>(value: i64) -> i64 requires size == 2 => value\n",
        "struct Flag<const on: bool = OFF> requires on == true { value: i64 }\n",
        "struct Lit<const on: bool = ON> requires on == true { value: i64 }\n",
        "struct Wide<const size: i64 = TWO + 1> requires size == 2 { value: i64 }\n",
        "struct Exact<const size: i64> requires size == 2 { value: i64 }\n",
        // Line 18: these equalities decide before the call defaults.
        "const fn a() -> i64 => pick(1)\n",
        "const fn b() -> i64 => moded(1)\n",
        "const fn c() -> i64 => plus(1)\n",
        // These supplied arguments do not hold. Lines 23 and 24 are the
        // `Flag<true>` and the `Wide<2>` that their `requires` binds.
        "const fn d() -> i64 => plus<TWO + 2>(1)\n",
        "const fn e() -> i64 => plus(1, size: TWO * 2)\n",
        "const fn f() -> i64 => Flag(value: 1).value\n",
        "const fn g() -> i64 => Wide(value: 1).value\n",
        "const fn h() -> i64 => Exact<TWO + 1>(value: 1).value\n",
        "const fn i(held: Flag) -> i64 => 1\n",
        "const fn j(held: Wide) -> i64 => 1\n",
        "const fn k(held: Exact<TWO + 1>) -> i64 => 1\n",
        "struct Holder { held: Flag }\n",
        // Each of these holds.
        "const fn fine(held: Lit, exact: Exact<TWO>, sum: Exact<1 + 1>) -> i64 =>\n",
        "    keep(1) + pick(1, enabled: true) + pick<ON>(1) + plus<TWO>(1) + plus(1, size: TWO)\n",
        "    + Lit(value: 1).value + Flag<ON>(value: 1).value\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:21:24 constraint/requires.unmet GEN-3",
            "m.hgl:22:24 constraint/requires.unmet GEN-3",
            "m.hgl:25:24 constraint/requires.unmet GEN-3",
            "m.hgl:28:18 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-2: "A struct application supplies all or none". A type that
/// writes a struct's generic value is held to what it writes, however
/// that is spelled, and never to the parameter's default; one that
/// writes none uses an equality before the default. Each application is
/// read for itself.
#[test]
fn a_written_argument_of_a_type_is_not_taken_for_the_default() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "const SLOW: Mode = .slow\n",
        "const FAST: Mode = .fast\n",
        "const TWO: i64 = 2\n",
        "struct Pick<const mode: Mode = SLOW> requires mode == .fast { value: i64 }\n",
        "struct Wide<const size: i64 = TWO + 1> requires size == 2 { value: i64 }\n",
        // Each of these holds: what is written is what counts.
        "const fn a(held: Pick<Mode.fast>) -> i64 => 1\n",
        "const fn b(held: Pick<.fast>) -> i64 => 1\n",
        "const fn c(held: Pick<FAST>) -> i64 => 1\n",
        "const fn d(held: Wide<TWO>) -> i64 => 1\n",
        "const fn e(held: tuple<Pick<FAST>, Wide<2>>) -> i64 => 1\n",
        // GEN-2d: bare Pick and Wide take the equality's value. The
        // written arguments below contradict it.
        "const fn f(held: Pick) -> i64 => 1\n",
        "const fn g(held: Pick<Mode.slow>) -> i64 => 1\n",
        "const fn h(held: Pick<SLOW>) -> i64 => 1\n",
        "const fn i(held: Wide) -> i64 => 1\n",
        "const fn j(held: Wide<TWO + 1>) -> i64 => 1\n",
        "const fn k(held: tuple<Pick<FAST>, Pick>) -> i64 => 1\n",
        "const fn l(held: tuple<Pick, Pick<FAST>>) -> i64 => 1\n",
        // TYPE-7: an enum's member "however it is written", its
        // constructor among the ways.
        "const fn m(held: Pick<Mode(\"slow\")>) -> i64 => 1\n",
        "const fn n(held: Pick<Mode(1)>) -> i64 => 1\n",
        "const fn o(held: Pick<(Mode.slow)>) -> i64 => 1\n",
        "const fn p(held: list<Pick<Mode(\"slow\")>>) -> i64 => 1\n",
        "const fn q() -> i64 => Pick<Mode(\"slow\")>(value: 1).value\n",
        "const fn fine(held: Pick<Mode(\"fast\")>, other: Pick<Mode(0)>) -> i64 =>\n",
        "    Pick<Mode(\"fast\")>(value: 1).value\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:18 constraint/requires.unmet GEN-3",
            "m.hgl:15:18 constraint/requires.unmet GEN-3",
            "m.hgl:17:18 constraint/requires.unmet GEN-3",
            "m.hgl:20:18 constraint/requires.unmet GEN-3",
            "m.hgl:21:18 constraint/requires.unmet GEN-3",
            "m.hgl:22:18 constraint/requires.unmet GEN-3",
            "m.hgl:23:18 constraint/requires.unmet GEN-3",
            "m.hgl:24:24 constraint/requires.unmet GEN-3",
        ]
    );
}

/// UNIT-13: a constant "names one ordinary value". TYPE-7: an enum's
/// member is one "however it is written". A constant of an enum is the
/// member its expression names, read where the constant is declared:
/// `Mode.slow`, `Mode("slow")`, `Mode(1)`, or another constant, which
/// is followed. GEN-3: a `requires` is held to it wherever the constant
/// is given.
#[test]
fn a_requires_is_held_to_a_constant_however_its_value_is_written() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "const A: Mode = Mode.slow\n",
        "const B: Mode = Mode(\"slow\")\n",
        "const C: Mode = Mode(1)\n",
        "const D: Mode = A\n",
        "const E: Mode = (Mode.slow)\n",
        "const OFF: bool = false\n",
        "const STILL_OFF: bool = OFF\n",
        "const F1: Mode = Mode.fast\n",
        "const F2: Mode = Mode(\"fast\")\n",
        "const F3: Mode = F1\n",
        "const fn pick<const mode: Mode = .fast>(value: i64) -> i64\n",
        "    requires mode == .fast => value\n",
        "const fn flag<const on: bool>(value: i64) -> i64 requires on == true => value\n",
        "struct Pick<const mode: Mode = A> requires mode == .fast { value: i64 }\n",
        // Line 17: each of these does not hold.
        "const fn a() -> i64 => pick<A>(1)\n",
        "const fn b() -> i64 => pick<B>(1)\n",
        "const fn c() -> i64 => pick<C>(1)\n",
        "const fn d() -> i64 => pick<D>(1)\n",
        "const fn e() -> i64 => pick(1, mode: E)\n",
        "const fn f() -> i64 => flag<STILL_OFF>(1)\n",
        "const fn g(held: Pick<B>) -> i64 => 1\n",
        // Each of these holds.
        "const fn h(held: Pick) -> i64 => 1\n",
        "const fn fine(held: Pick<F2>) -> i64 => pick<F1>(1) + pick<F2>(1) + pick(1, mode: F3)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:17:24 constraint/requires.unmet GEN-3",
            "m.hgl:18:24 constraint/requires.unmet GEN-3",
            "m.hgl:19:24 constraint/requires.unmet GEN-3",
            "m.hgl:20:24 constraint/requires.unmet GEN-3",
            "m.hgl:21:24 constraint/requires.unmet GEN-3",
            "m.hgl:22:24 constraint/requires.unmet GEN-3",
            "m.hgl:23:18 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-13: a requirement whose types grow at each step, `text(T)`
/// requiring `text(list<T>)`, is followed to the analyser's bound and
/// no further. Whatever is left unjudged for it reports the bound, and
/// is not accepted: a call that selects by it, a function's and a
/// struct's `requires` that state it, at a call, a construction, a
/// written type and a generic instance. One another candidate settles
/// is clean. FMT-5's conversion reports the bound too, and not that no
/// candidate exists (#711).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_requirement_that_grows_without_end_reports_the_bound() {
    let checked = module(concat!(
        "operator text<T>(value: T) -> str\n",
        "impl const fn text(value: str) -> str => value\n",
        "impl const fn text<T>(value: T) -> str requires text(list<T>) -> str => \"grow\"\n",
        "const fn frame<T>(x: T) -> str requires text(T) -> str => \"accepted\"\n",
        "struct Box<T> requires text(T) -> str { x: T }\n",
        "const fn outer<T>(x: T) -> str requires text(T) -> str => frame(x)\n",
        "struct Wrap<T> { x: T }\n",
        "impl const fn convert<T>(value: Wrap<T>) -> str\n",
        "    requires convert(Wrap<list<T>>) -> str => \"w\"\n",
        // Line 11.
        "const fn grow(value: i64) -> str => text(value)\n",
        "const fn exact(value: str) -> str => text(value)\n",
        "const fn framed() -> str => frame(1)\n",
        "const fn boxed() -> i64 => Box<i64>(x: 1).x\n",
        "const fn held(b: Box<i64>) -> i64 => b.x\n",
        // Line 16.
        "const fn relayed() -> str => outer(1)\n",
        "test wrapped { assert format(\"{}\", Wrap<i64>(x: 1)) == \"w\" }\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:11:37 type/generic.instance_limit GEN-13",
            "m.hgl:13:29 type/generic.instance_limit GEN-13",
            "m.hgl:14:28 type/generic.instance_limit GEN-13",
            "m.hgl:15:18 type/generic.instance_limit GEN-13",
            "m.hgl:16:30 type/generic.instance_limit GEN-13",
            "m.hgl:17:36 type/generic.instance_limit GEN-13",
        ],
        "{}",
        checked.report
    );
}

/// The growing `text` of the bound's tests: `text(T)` requires
/// `text(list<T>)`, which never ends.
const GROWING: &str = concat!(
    "operator text<T>(value: T) -> str\n",
    "impl const fn text<T>(value: T) -> str requires text(list<T>) -> str => \"grow\"\n",
);

/// GEN-3, GEN-7 and GEN-13: the bound is reported where the instance
/// that passes it is made, and not where it is written with the
/// declaration's own parameters. `Only<T>?`, a field of `Outer<T>`, is
/// judged for each instance: `Outer<i64>` reports the bound where
/// `Only<i64>` needs the growing `text(i64)`, as `Only<i64>?` written
/// out does, and holds where another candidate answers `text(i64)`.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_requirement_past_the_bound_is_judged_for_each_instance() {
    let shape = concat!(
        "struct Outer<T> {\n",
        "    x: T\n",
        "    held: Only<T>?\n",
        "}\n",
        "const fn made() -> i64 => Outer<i64>(x: 1, held: null).x\n",
        "const fn written(held: Only<i64>?) -> i64 => 1\n",
    );
    let past = module(&format!(
        "{GROWING}operator checkit<T>(x: T) -> str\n\
         impl const fn checkit<T>(x: T) -> str requires T == str => \"s\"\n\
         impl const fn checkit(x: i64) -> str requires text(i64) -> str => \"i\"\n\
         struct Only<T> requires checkit(T) -> str {{ v: T }}\n{shape}"
    ));
    assert_eq!(
        past.summary(),
        [
            "m.hgl:12:27 type/generic.instance_limit GEN-13",
            "m.hgl:13:24 type/generic.instance_limit GEN-13",
        ],
        "{}",
        past.report
    );
    let held = module(&format!(
        "{GROWING}impl const fn text(value: i64) -> str => \"i64\"\n\
         struct Only<T> requires text(T) -> str {{ v: T }}\n{shape}"
    ));
    assert_eq!(held.summary(), NONE, "{}", held.report);
}

/// GEN-3, GEN-13 and GEN-17: the instances a test's written type makes
/// are judged as a function's are, `let held: Outer<i64>? = null`; and a
/// struct applied with a reflected pack member, `Only<Ps[key]>?`, is
/// judged with the pack a call gives, `Only<i64>` for `subject(item:
/// i64)`. Each reports the bound, and holds where another candidate
/// answers `text(i64)`.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_requirement_past_the_bound_is_judged_in_tests_and_packs() {
    let shape = concat!(
        "struct Outer<T> {\n",
        "    x: T\n",
        "    held: Only<T>?\n",
        "}\n",
        "test local {\n",
        "    let held: Outer<i64>? = null\n",
        "    assert held == null\n",
        "}\n",
        "const key: str = \"item\"\n",
        "const fn subject(item: i64) -> i64 => item\n",
        "const fn relay<...Ps>(f: const fn(...{Ps}) -> i64, held: Only<Ps[key]>?) -> i64 => 1\n",
        "const fn relayed() -> i64 => relay(subject, null)\n",
    );
    let past = module(&format!(
        "{GROWING}struct Only<T> requires text(T) -> str {{ v: T }}\n{shape}"
    ));
    assert_eq!(
        past.summary(),
        [
            "m.hgl:10:15 type/generic.instance_limit GEN-13",
            "m.hgl:16:30 type/generic.instance_limit GEN-13",
        ],
        "{}",
        past.report
    );
    let held = module(&format!(
        "{GROWING}impl const fn text(value: i64) -> str => \"i64\"\n\
         struct Only<T> requires text(T) -> str {{ v: T }}\n{shape}"
    ));
    assert_eq!(held.summary(), NONE, "{}", held.report);
    // GEN-3: a `requires` that does not hold for the instance is unmet
    // there too, the bound aside.
    let unmet = module(&format!(
        "{GROWING}struct Only<T> requires T == str {{ v: T }}\n{shape}"
    ));
    assert_eq!(
        unmet.summary(),
        [
            "m.hgl:10:15 constraint/requires.unmet GEN-3",
            "m.hgl:16:30 constraint/requires.unmet GEN-3",
        ],
        "{}",
        unmet.report
    );
}

/// TST-1, GEN-7 and GEN-13: a test's own candidates answer the
/// instances its statements make: `text(i64)` written in the test holds
/// `Outer<i64>?`, `relay(subject, null)` and `Only<i64>?` there. A
/// generic function written in a test is judged per instance, as one
/// written in the module is: its `Outer<T>?` is not, and `helper(1,
/// null)` holds where `text(i64)` does. Without that candidate each
/// instance reports the bound.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_test_judges_its_instances_with_its_own_candidates() {
    let prefix = concat!(
        "struct Only<T> requires text(T) -> str { v: T }\n",
        "struct Outer<T> {\n",
        "    x: T\n",
        "    held: Only<T>?\n",
        "}\n",
        "const key: str = \"item\"\n",
        "const fn subject(item: i64) -> i64 => item\n",
        "const fn relay<...Ps>(f: const fn(...{Ps}) -> i64, held: Only<Ps[key]>?) -> i64 => 1\n",
    );
    let unconditional = "impl const fn text(value: i64) -> str => \"i64\"\n";
    let helper = concat!(
        "test helped {\n",
        "    const fn helper<T>(value: T, held: Outer<T>?) -> i64 => 3\n",
        "    assert helper(1, null) == 3\n",
        "}\n",
    );
    let local = |candidate: &str| {
        format!(
            "test local {{\n{candidate}    let held: Outer<i64>? = null\n    \
             assert held == null\n    assert relay(subject, null) == 1\n    \
             let direct: Only<i64>? = null\n}}\n"
        )
    };
    let held = module(&format!("{GROWING}{prefix}{unconditional}{helper}"));
    assert_eq!(held.summary(), NONE, "{}", held.report);
    let held = module(&format!(
        "{GROWING}{prefix}{}",
        local(&format!("    {unconditional}"))
    ));
    assert_eq!(held.summary(), NONE, "{}", held.report);
    let past = module(&format!("{GROWING}{prefix}{helper}"));
    assert_eq!(
        past.summary(),
        ["m.hgl:14:12 type/generic.instance_limit GEN-13"],
        "{}",
        past.report
    );
    let past = module(&format!("{GROWING}{prefix}{}", local("")));
    assert_eq!(
        past.summary(),
        [
            "m.hgl:13:15 type/generic.instance_limit GEN-13",
            "m.hgl:15:12 type/generic.instance_limit GEN-13",
            "m.hgl:16:17 type/generic.instance_limit GEN-13",
        ],
        "{}",
        past.report
    );
}

/// UNIT-1, GEN-3 and GEN-13: a test's annotation is judged whatever
/// the module's other files hold. A declaration in another part whose
/// offsets happen to cover the annotation is not the test's own, with or
/// without a comment that moves it.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_test_annotation_is_judged_beside_another_part() {
    let test = concat!(
        "module m\n",
        "test sample {\n",
        "    let held: Outer<i64>? = null\n",
        "    assert held == null\n",
        "}\n",
    );
    for (requires, code) in [
        ("T == str", "constraint/requires.unmet GEN-3"),
        ("text(T) -> str", "type/generic.instance_limit GEN-13"),
    ] {
        for comment in ["", "/* Ordinary helper. */\n"] {
            let defs = format!(
                "module m part defs\n{comment}{GROWING}\
                 struct Only<T> requires {requires} {{ v: T }}\n\
                 struct Outer<T> {{ held: Only<T>? }}\n"
            );
            let checked = check(&[("m.hgl", test), ("defs.hgl", &defs)]);
            assert_eq!(
                checked.summary(),
                [format!("m.hgl:3:15 {code}")],
                "{requires} {comment:?}\n{}",
                checked.report
            );
        }
    }
}

/// GEN-3, GEN-16 and TYPE-10: a requirement keeps the growing list between
/// the two fixed lists and each size on the list it describes.
#[test]
fn a_requirement_keeps_nested_list_sizes_in_order() {
    let checked = module(concat!(
        "operator text<T>(value: T) -> str\n",
        "impl const fn text(value: list<list<list<i64, 2>>, 3>) -> str => \"ok\"\n",
        "const fn frame<T>(x: T) -> str requires text(T) -> str => text(x)\n",
        "const fn fits(x: list<list<list<i64, 2>>, 3>) -> str => frame(x)\n",
        "const fn reversed(x: list<list<list<i64, 3>>, 2>) -> str => frame(x)\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:6:61 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-7r and GEN-13: a call that makes an instance whose callee's
/// requirement the bound leaves untold reports the bound, as a call of the
/// callee itself does, and not that the `requires` is unmet.
#[test]
fn a_member_past_the_bound_reports_the_bound() {
    let checked = module(&format!(
        "{GROWING}const fn frame<T>(x: T) -> str requires text(T) -> str => \"f\"\n\
         const fn relay<T>(x: T) -> str requires T in {{i64}} => frame(x)\n\
         const fn direct() -> str => frame(1)\n\
         const fn through() -> str => relay(1)\n"
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:6:29 type/generic.instance_limit GEN-13",
            "m.hgl:7:30 type/generic.instance_limit GEN-13",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13 bounds the instances of one declaration, and not how long a
/// chain of distinct ones is: each `opN(i64)` has one candidate, which
/// requires `opN+1(i64)`, and the last none. Two hundred of them, more
/// than the bound, hold. The test runs on the test harness's stack: the
/// analyser takes more where testing a requirement runs low.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_chain_of_distinct_requirements_is_not_bounded() {
    let links = 200;
    let mut text = String::new();
    for link in 0..=links {
        text.push_str(&format!("operator op{link}(x: i64) -> bool\n"));
    }
    for link in 0..links {
        let next = link + 1;
        text.push_str(&format!(
            "impl const fn op{link}(x: i64) -> bool requires op{next}(i64) -> bool => true\n"
        ));
    }
    text.push_str(&format!(
        "impl const fn op{links}(x: i64) -> bool => true\n"
    ));
    text.push_str("const fn go() -> bool => op0(1)\n");
    let checked = module(&text);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3 and GEN-13: a condition another conjunct settles is not what
/// the bound leaves untold. `Wrap<T>`'s only conversion requires `T in
/// {str}` and a `text(T)` that grows without end: for `Wrap<i64>` the
/// membership fails, so no candidate takes it, formatted (FMT-5) or
/// named, in either order of the conjuncts. Each test also meets Core's
/// nullable converter requiring the payload, back to itself: the
/// candidate is left out, and the report names the cycle (GEN-16).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_condition_settled_otherwise_reports_no_candidate() {
    for condition in [
        "T in {str} && text(T) -> str",
        "text(T) -> str && T in {str}",
    ] {
        let checked = module(&format!(
            "operator text<T>(value: T) -> str\n\
             impl const fn text<T>(value: T) -> str requires text(list<T>) -> str => \"grow\"\n\
             struct Wrap<T> {{ x: T }}\n\
             impl const fn convert<T>(x: Wrap<T>) -> str requires {condition} => \"w\"\n\
             const fn formatted() -> str => format(\"{{}}\", Wrap<i64>(x: 1))\n\
             const fn named() -> str => convert<str>(Wrap<i64>(x: 1))\n"
        ));
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:6:45 operator/operator.no_candidate FMT-5, GEN-16",
                "m.hgl:7:28 operator/operator.no_candidate GEN-5, GEN-16",
            ],
            "{condition}\n{}",
            checked.report
        );
    }
}

fn check_nested_list_text_depths(depths: &[usize]) {
    let depths = depths.to_vec();
    let deep = std::thread::Builder::new()
        .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
        .spawn(move || {
            for depth in depths {
                let list = format!("{}1{}", "[".repeat(depth), "]".repeat(depth));
                let checked = module(&format!(
                    "test nested {{ assert format(\"{{}}\", {list}) == \"{list}\" }}\n"
                ));
                assert_eq!(checked.summary(), NONE, "{depth}\n{}", checked.report);
            }
        })
        .expect("a thread starts");
    // `join` waits; a panic in the thread carries on here.
    deep.join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
}

/// FMT-5 and GEN-13: a list's text requires its element's, one
/// requirement of `convert` deeper for each list, and the specification
/// sets no depth at which a list has none (#711). Seven, eight and nine
/// deep were the old bound's edge; twenty checks well past it in the
/// ordinary suite (#2406).
#[test]
fn a_list_nested_deep_has_a_text() {
    check_nested_list_text_depths(&[7, 8, 9, 20]);
}

/// FMT-5 and GEN-13: deeper nested lists, up to ninety near the parser's
/// limit (`hgl_parser::Limits`), read on the stack the compiler gives the
/// analyser for that (`hgl_analyser::stack_size`) (#711, #2406).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_list_nested_very_deep_has_a_text() {
    check_nested_list_text_depths(&[40, 90]);
}

/// GEN-3: a false surviving operand settles a recovered conjunction.
#[test]
fn recovered_conjunction_can_reject_a_call() {
    let checked = common::check_broken(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn checked<T>(x: T) -> bool requires && T in {i64} => true\n",
            "const fn caller() -> bool => checked(1.5)\n",
        ),
    )]);
    assert_eq!(checked.front_end_errors, 1);
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:30 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-13: a constant compared by `!=` is held to the type of the
/// generic value parameter where it is written, as one compared by `==` is.
#[test]
fn a_constant_after_not_equal_is_of_the_parameters_type() {
    let mut cases = Vec::new();
    for (condition, code) in [
        ("mode {} .nothing", "name/member.unknown"),
        ("mode {} 1", "type/type.mismatch"),
        ("1 {} mode", "type/type.mismatch"),
        ("n {} \"a\"", "type/type.mismatch"),
        ("!(n {} \"a\")", "type/type.mismatch"),
        ("n {} 1 && mode {} .slow", ""),
    ] {
        for declaration in [
            "const fn f<const mode: Mode, const n: i64>() -> i64 requires {} => 1",
            "struct S<const mode: Mode, const n: i64> requires {} { v: i64 }",
            "operator f<const mode: Mode, const n: i64>(v: i64) -> i64 requires {}",
            "operator f<const mode: Mode, const n: i64>(v: i64) -> i64\n\
             impl const fn f<const mode: Mode, const n: i64>(v: i64) -> i64 requires {} => 1",
        ] {
            // Each declaration has its own private module on the original first line.
            let pair = [("equal", "=="), ("unequal", "!=")].map(|(name, relation)| {
                let name = format!("{name}_{}", cases.len());
                let condition = condition.replace("{}", relation);
                let declaration = declaration.replace("{}", &condition);
                let source = format!("module {name}\nenum Mode {{ slow, fast }}\n{declaration}\n");
                (format!("{name}.hgl"), source)
            });
            cases.push((pair, code));
        }
    }
    let files: Vec<_> = cases
        .iter()
        .flat_map(|(pair, _)| pair)
        .map(|(name, source)| (name.as_str(), source.as_str()))
        .collect();
    let checked = check(&files);
    // Group by file, retaining the rest of each summary in diagnostic order.
    let mut summaries = std::collections::BTreeMap::new();
    for finding in &checked.findings {
        let (file, position) = finding.at.split_once(':').expect("file:line:column");
        summaries.entry(file).or_insert_with(Vec::new).push((
            position,
            finding.code.as_str(),
            finding.rule,
        ));
    }
    for (pair, code) in cases {
        let [equal, unequal] = pair
            .each_ref()
            .map(|(name, _)| summaries.remove(name.as_str()).unwrap_or_default());
        let source = &pair[1].1;
        assert_eq!(unequal, equal, "{source}");
        let codes: Vec<_> = unequal.iter().map(|&(_, code, _)| code).collect();
        let expected: Vec<_> = [code].into_iter().filter(|code| !code.is_empty()).collect();
        assert_eq!(codes, expected, "{source}");
    }
    assert!(
        summaries.is_empty(),
        "unexpected diagnostics: {summaries:?}"
    );
}

/// GEN-3, GEN-15: an equality or a membership of a computed or grouped
/// operand is worked out with the call's values. Each row is a condition,
/// the generic parameters, and arguments that do not and do fit.
#[test]
fn a_requires_of_computed_operands_is_judged_at_the_call() {
    let rows = [
        ("const n: i64", "n + 1 == 3", "5", "2"),
        ("const n: i64", "3 == n + 1", "5", "2"),
        ("const n: i64", "-n == 3", "5", "-3"),
        ("const n: i64", "n + 1 in {3}", "5", "2"),
        ("const n: i64", "n + 1 != 3", "2", "5"),
        ("const n: i64", "!(n + 1 == 3)", "2", "5"),
        ("const n: i64, const m: i64", "n == m + 1", "5, 5", "6, 5"),
        ("const n: i64, const m: i64", "n in {m + 1}", "5, 5", "6, 5"),
        ("const n: i64", "(n) == 3", "5", "3"),
        ("T", "(T) == i64", "str", "i64"),
        ("T", "((T)) in {i64}", "str", "i64"),
        ("const n: i64", "(n > 2) == true", "1", "3"),
        ("const n: i64", "(n > 2) in {true}", "1", "3"),
        ("const n: i64", "(n > 2 && n < 5) != false", "7", "4"),
        (
            "const n: i64, const k: bool",
            "k == (n > 2)",
            "1, true",
            "3, true",
        ),
        ("const n: i64", "n + 1 == 4 || n == 7", "1", "3"),
        ("const s: str", "s + \"a\" == \"ba\"", "\"c\"", "\"b\""),
        ("const x: f64", "x * 2 == 3", "1.0", "1.5"),
    ];
    let mut text = String::new();
    let mut unmet = Vec::new();
    for (index, (generics, condition, unfit, fit)) in rows.into_iter().enumerate() {
        text += &format!(
            "const fn f{index}<{generics}>() -> i64 requires {condition} => 1\n\
             struct S{index}<{generics}> requires {condition} {{ v: i64 }}\n\
             const fn fit{index}() -> i64 => f{index}<{fit}>() + S{index}<{fit}>(v: 1).v\n"
        );
        for call in [
            format!("f{index}<{unfit}>()"),
            format!("S{index}<{unfit}>(v: 1).v"),
        ] {
            // `module` writes the module's line above the text.
            let line = text.lines().count() + 2;
            let before = format!("const fn unfit{line}() -> i64 => ");
            text += &format!("{before}{call}\n");
            unmet.push(format!(
                "m.hgl:{line}:{} constraint/requires.unmet GEN-3",
                before.len() + 1
            ));
        }
    }
    let checked = module(&text);
    assert_eq!(checked.summary(), unmet, "{}", checked.report);
    assert!(
        (checked.findings.iter()).all(|finding| finding.message.contains("does not hold")),
        "{}",
        checked.report
    );
}

/// GEN-3: a condition of constants alone is judged, and one this compiler
/// cannot work out is not taken to hold, though every argument is known.
#[test]
fn a_requires_that_is_not_told_for_known_arguments_is_refused() {
    let checked = module(concat!(
        "const A: i64 = 1\n",
        "const F: str = format(\"{}\", 1)\n",
        "const fn constant<T>(x: T) -> i64 requires A == 2 => 1\n",
        "const fn computed<const s: str>() -> i64 requires s == F => 1\n",
        "const fn a() -> i64 => constant(1)\n",
        "const fn b() -> i64 => computed<\"1\">()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:24 constraint/requires.unmet GEN-3",
            "m.hgl:7:24 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
    assert!(checked.findings[0].message.contains("does not hold"));
    assert!(checked.findings[1].message.contains("not known to hold"));
}

/// GEN-3, GEN-18: a call with no type pack that a graph instance completes
/// is judged with the laws of the function it gives. A law the function has
/// not, or the body does not state, is not met.
#[test]
fn a_law_is_judged_where_a_graph_instance_completes_the_call() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "operator plus<T>(a: T, b: T) -> T properties<i64> { associative }\n",
        "impl const fn plus(a: i64, b: i64) -> i64 => a + b\n",
        "const fn minus(a: i64, b: i64) -> i64 => a - b\n",
        "const fn keep<U>(value: U, f: const fn(i64, i64) -> i64) -> U requires associative(f) => value\n",
        "fn known<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let kept = keep(chosen, plus)\n",
        "    return kept\n",
        "}\n",
        "fn stated<T>(const input: T, f: const fn(i64, i64) -> i64) -> i64 requires associative(f) {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let kept = keep(chosen, f)\n",
        "    return kept\n",
        "}\n",
        "fn lacks<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let kept = keep(chosen, minus)\n",
        "    return kept\n",
        "}\n",
        "fn unstated<T>(const input: T, f: const fn(i64, i64) -> i64) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let kept = keep(chosen, f)\n",
        "    return kept\n",
        "}\n",
        "fn holds() -> i64 => known(3) + stated(3, plus)\n",
        "fn fails() -> i64 => lacks(3) + unstated(3, plus)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:30:22 constraint/requires.unmet GEN-3",
            "m.hgl:30:33 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-13b: `type(N)` is the type the parameter is declared with,
/// or else that of the value it is given, a list, a tuple or a module's
/// constant too, by `==`, `!=` and `in`, for a function, a struct and a
/// candidate. An empty list alone has no type, so nothing of it is known.
#[test]
fn a_requires_reads_the_type_of_a_list_or_a_tuple() {
    let checked = module(concat!(
        "const XS: list<i64> = [1, 2]\n",
        "const fn whole<N>() -> bool requires type(N) == list<i64> => true\n",
        "const fn other<N>() -> bool requires type(N) != i64 => true\n",
        "const fn among<N>() -> bool requires type(N) in {list<i64>, tuple<i64, str>} => true\n",
        "const fn typed<const N: list<i64>>() -> bool requires type(N) == list<i64> => true\n",
        "struct W<N> requires type(N) == list<i64> { v: i64 }\n",
        "operator pick(v: i64) -> i64\n",
        "impl const fn pick<const m: list<i64>>(v: i64) -> i64 requires type(m) == list<i64> => 1\n",
        "const fn a() -> bool => whole<[1, 2]>() && whole<XS>() && typed<[]>()\n",
        "const fn b() -> bool => other<[1, 2]>() && other<(1, \"a\")>()\n",
        "const fn c() -> bool => among<[1]>() && among<(1, \"a\")>()\n",
        "const fn d(w: W<[1]>) -> i64 => pick(1, m: [1]) + pick(1, m: [])\n",
        // Line 14: none of these holds.
        "const fn e() -> bool => whole<[\"a\"]>()\n",
        "const fn f() -> bool => other<3>()\n",
        "const fn g() -> bool => among<[1.5]>()\n",
        "const fn h(w: W<[\"a\"]>) -> i64 => 1\n",
        "const fn i() -> bool => other<[]>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:25 constraint/requires.unmet GEN-3",
            "m.hgl:15:25 constraint/requires.unmet GEN-3",
            "m.hgl:16:25 constraint/requires.unmet GEN-3",
            "m.hgl:17:15 constraint/requires.unmet GEN-3",
            "m.hgl:18:25 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-5 (A6), GEN-6: a candidate's computed condition, its
/// operator's, and the check of a candidate's declared types against it.
#[test]
fn a_computed_requires_of_a_candidate_or_its_operator_is_judged() {
    let checked = module(concat!(
        "operator only<const n: i64>(v: list<i64, n>) -> i64\n",
        "impl const fn only<const n: i64>(v: list<i64, n>) -> i64 requires n * 2 == 6 => 1\n",
        "operator even<const n: i64>(v: list<i64, n>) -> i64 requires n % 2 == 0\n",
        "impl const fn even<const n: i64>(v: list<i64, n>) -> i64 => 1\n",
        "const fn a(v: list<i64, 3>) -> i64 => only(v)\n",
        "const fn b(v: list<i64, 4>) -> i64 => only(v)\n",
        "const fn c(v: list<i64, 4>) -> i64 => even(v)\n",
        "const fn d(v: list<i64, 3>) -> i64 => even(v)\n",
        "operator pair<const n: i64>(v: list<i64, n>) -> i64 requires n + 1 == 3\n",
        "impl const fn pair(v: list<i64, 3>) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:39 operator/operator.no_candidate GEN-5",
            "m.hgl:9:39 operator/operator.no_candidate GEN-5",
            "m.hgl:11:15 operator/impl.requires GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3, TYPE-18: a type is a value, so a generic value parameter of
/// `Type` is compared with a type written out or with a type parameter.
#[test]
fn a_type_value_is_compared_with_a_type() {
    for (condition, met, unmet) in [
        ("K == i64", "1", "\"s\""),
        ("i64 == K", "1", "\"s\""),
        ("K != i64", "\"s\"", "1"),
        ("!(K == i64)", "\"s\"", "1"),
        ("K in {i64, f64}", "1.0", "\"s\""),
        ("K == list<i64>", "[1]", "[\"s\"]"),
        ("K == INTEGER", "1", "\"s\""),
        ("T == K", "1", "\"s\""),
        ("K == T", "1", "\"s\""),
        ("T in {K, str}", "1", "1.0"),
        ("type(N) == K", "1", "\"s\""),
    ] {
        let checked = module(&format!(
            "const INTEGER: Type = type(1)\n\
             const fn f<const K: Type, T, const N: i64>() -> i64 requires {condition} => 1\n\
             operator op<const K: Type, T, const N: i64>(x: T) -> i64\n\
             impl const fn op<const K: Type, T, const N: i64>(x: T) -> i64 requires {condition} => 1\n\
             const fn a() -> i64 => f<type({met}), i64, 1>() + op{{K: type({met}), N: 1}}(1)\n\
             const fn b() -> i64 => f<type({unmet}), i64, 1>()\n\
             const fn c() -> i64 => op{{K: type({unmet}), N: 1}}(1)\n"
        ));
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:7:24 constraint/requires.unmet GEN-3",
                "m.hgl:8:24 operator/operator.no_candidate GEN-5",
            ],
            "{condition}\n{}",
            checked.report
        );
        assert!(!checked.report.contains("not known to hold"), "{condition}");
    }
}

/// GEN-7c: `calls` in a generic body, each with whether the body makes the
/// callee's `requires` hold. A refusal is one `requires.unmet`.
fn assert_body_calls(cases: &[(String, bool)]) {
    for (text, accepted) in cases {
        let checked = module(text);
        let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
        if *accepted {
            assert!(codes.is_empty(), "{text}\n{}", checked.report);
        } else {
            assert_eq!(codes, ["constraint/requires.unmet"], "{text}");
        }
    }
}

/// GEN-7c: a type of the caller's is one type with itself, whatever it is,
/// and is not known to be another, or to differ from it.
#[test]
fn a_callers_type_equals_itself() {
    let pair = |condition: &str, caller: &str| {
        format!("const fn inner<A, B>(a: A, b: B) -> i64 requires {condition} => 1\n{caller}\n")
    };
    let one = "const fn outer<U>(x: U, y: U) -> i64 => inner(x, y)";
    assert_body_calls(&[
        (pair("A == B", one), true),
        (pair("A in {i64, B}", one), true),
        (pair("A != B", one), false),
        (pair("!(A == B)", one), false),
        (
            pair(
                "A == B",
                "const fn outer<U, V>(x: U, y: V) -> i64 => inner(x, y)",
            ),
            false,
        ),
        (
            pair(
                "A != B",
                "const fn outer<U, V>(x: U, y: V) -> i64 => inner(x, y)",
            ),
            false,
        ),
        (
            pair(
                "A == B",
                "const fn outer<U>(x: list<U>, y: U) -> i64 => inner(x, y)",
            ),
            false,
        ),
        (
            "struct Box<T> { v: T }\n\
             const fn inner<T, U>(x: T, y: U) -> i64 requires T == Box<U> => 1\n\
             const fn outer<U>(b: Box<U>, u: U) -> i64 => inner(b, u)\n"
                .to_string(),
            true,
        ),
        // Beside a condition a membership has to settle.
        (
            "const fn inner<A, B, C>(a: A, b: B, c: C) -> i64 \
             requires A == B && C in {i64, f64} => 1\n\
             const fn outer<U, V>(x: U, y: U, z: V) -> i64 \
             requires V in {i64, f64} => inner(x, y, z)\n"
                .to_string(),
            true,
        ),
        // The callee's parameters are the caller's where it calls itself.
        (
            "const fn f<A, B>(a: A, b: B) -> i64 requires A == B => f(a, a)\n".to_string(),
            true,
        ),
        (
            "const fn f<A, B, C>(a: A, b: B, c: C) -> i64 requires A == B => f(a, c, b)\n"
                .to_string(),
            false,
        ),
    ]);
}

/// GEN-7c: a condition the caller states as the callee does holds for
/// everything the caller admits, whatever its form.
#[test]
fn a_condition_the_caller_states_holds_for_the_callee() {
    let relay = |generics: &str, inputs: &str, call: &str, inner: &str, outer: &str| {
        format!(
            "enum M {{ a, b, c }}\n\
             const fn inner{generics}({inputs}) -> i64 requires {inner} => 1\n\
             const fn outer{generics}({inputs}) -> i64 requires {outer} => {call}\n"
        )
    };
    let one = |inner: &str, outer: &str| relay("<T>", "x: T", "inner(x)", inner, outer);
    let two = |inner: &str, outer: &str| relay("<A, B>", "a: A, b: B", "inner(a, b)", inner, outer);
    let mode =
        |inner: &str, outer: &str| relay("<const m: M>", "x: i64", "inner<m>(x)", inner, outer);
    let count = |inner: &str, call: &str| relay("<const n: i64>", "x: i64", call, inner, "n != 0");
    let same =
        |build: &dyn Fn(&str, &str) -> String, condition: &str| (build(condition, condition), true);
    let numbers = "each T in field_types(S) { T in {i64, f64} }";
    let fields = |outer: &str| relay("<S>", "x: S", "inner(x)", numbers, outer);
    assert_body_calls(&[
        same(&one, "T in {i64, f64} || T == str"),
        same(&one, "T != i64"),
        same(&one, "strip_null(T) in {i64, f64}"),
        same(&two, "A == B"),
        same(&two, "A in struct && !(A == B)"),
        same(&mode, "m != .c"),
        (count("n != 0", "inner<n>(x)"), true),
        (fields(numbers), true),
        (fields("each Q in field_types(S) { Q in {i64, f64} }"), true),
        (two("A == B", "B == A"), true),
        (two("A == B || A == i64", "A == B"), true),
        // Another condition, or the same of another argument.
        (one("T != str", "T != i64"), false),
        (one("!(T != i64)", "T != i64"), false),
        (two("A == B", "A == B || A == i64"), false),
        (mode("m != .c", "m != .b"), false),
        (count("n != 0", "inner<n - 1>(x)"), false),
        (fields("any T in field_types(S) { T in {i64, f64} }"), false),
        (
            fields("each T in field_types(S) { T in {i64, str} }"),
            false,
        ),
        (
            "const fn inner<A, B>(a: A, b: B) -> i64 requires A == B => 1\n\
             const fn outer<A, B, C>(a: A, b: B, c: C) -> i64 requires A == B => inner(a, c)\n"
                .to_string(),
            false,
        ),
        (
            "const fn f<A, B>(a: A, b: B) -> i64 requires A != i64 => f(a, a)\n".to_string(),
            true,
        ),
        (
            "const fn f<A, B>(a: A, b: B) -> i64 requires A != i64 => f(b, a)\n".to_string(),
            false,
        ),
        // GEN-13: an equality of the types of two values (#1696).
        (
            "const fn inner<A, B>() -> bool requires type(A) == type(B) => true\n\
             const fn outer<N, M>() -> bool requires type(N) == type(M) => inner<N, M>()\n"
                .to_string(),
            true,
        ),
    ]);
}

/// UNIT-10, GEN-7c: a condition is compared by what its names stand for,
/// not by their spelling, where the two are in different modules.
#[test]
fn a_stated_condition_is_compared_by_what_it_names() {
    let across = |callee: &str| {
        check(&[
            (
                "a.hgl",
                "module a\nexport struct P { v: i64 }\n\
                 export const fn inner<T>(x: T) -> i64 requires T != P => 1\n",
            ),
            (
                "m.hgl",
                &format!(
                    "module m\nuse a as a\nstruct P {{ v: i64 }}\n\
                     const fn outer<T>(x: T) -> i64 requires T != {callee} => a::inner(x)\n"
                ),
            ),
        ])
    };
    let one = across("a::P");
    assert_eq!(one.summary(), NONE, "{}", one.report);
    let other = across("P");
    let codes: Vec<_> = other.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["constraint/requires.unmet"], "{}", other.report);
}

/// GEN-3, GEN-17a, UNIT-13: a condition that compares a generic value
/// parameter or a pack's key with a constant this compiler does not work
/// out is reported, and not taken to hold.
#[test]
fn a_requires_of_a_constant_not_worked_out_is_refused() {
    for (generics, condition, call) in [
        ("const w: str", "w == F", "f<\"v\">()"),
        ("const w: str", "w in {F}", "f<\"v\">()"),
        ("...Ps", "any k in arg_keys(Ps) { k == F }", "f(b: 1)"),
        ("...Ps", "any k in arg_keys(Ps) { k in {F} }", "f(b: 1)"),
    ] {
        let taken = if generics == "...Ps" {
            "named: ...{Ps}"
        } else {
            ""
        };
        let checked = module(&format!(
            "const F: str = format(\"{{}}\", 1)\n\
             const fn f<{generics}>({taken}) -> i64 requires {condition} => 1\n\
             const fn uses() -> i64 => {call}\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:4:27 constraint/requires.unmet GEN-3"],
            "{condition}\n{}",
            checked.report
        );
        assert!(checked.findings[0].message.contains("not known to hold"));
    }
}

/// GEN-3: a `requires` "reads no value a program computes as it runs": a
/// parameter inside an expression is rejected as one named alone is. A
/// generic value parameter, a constant and `type(x)` stand (GEN-13).
#[test]
fn a_requires_that_reads_a_parameter_in_an_expression_is_rejected() {
    let checked = module(concat!(
        "struct Quote { size: i64 }\n",
        "const K: i64 = 1\n",
        "const fn a(quote: Quote) -> i64 requires quote.size == 1 => 1\n",
        "const fn b(x: i64) -> i64 requires 1 == x + 1 => 1\n",
        "fn c(x: i64) -> i64 requires x + 1 == 1 => x\n",
        "const fn d(xs: list<i64>) -> i64 requires xs[0] == 1 => 1\n",
        "const fn e(x: i64) -> i64 requires (x) in {1} => 1\n",
        "const fn g(x: i64) -> i64 requires 1 in {x + 1} => 1\n",
        "const fn h<const n: i64>() -> i64 requires strip_null(n) == i64 => 1\n",
        "const fn i(x: i64) -> i64 requires x == 1 => 1\n",
        "const fn j<const n: i64>() -> i64 requires n + K == 3 => 1\n",
        "const fn k<T>(x: T) -> i64 requires strip_null(T) == i64 && type(x) == i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:42 type/type.not_a_type GEN-3",
            "m.hgl:5:41 type/type.not_a_type GEN-3",
            "m.hgl:6:30 type/type.not_a_type GEN-3",
            "m.hgl:7:43 type/type.not_a_type GEN-3",
            "m.hgl:8:37 type/type.not_a_type GEN-3",
            "m.hgl:9:42 type/type.not_a_type GEN-3",
            "m.hgl:10:55 type/type.not_a_type GEN-13",
            "m.hgl:11:36 type/type.not_a_type UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3: a struct applied in the generic arguments of a call, or of a
/// function given by name, is held to its `requires` at that argument.
#[test]
fn a_struct_applied_in_a_generic_argument_is_held_to_its_requires() {
    let checked = module(concat!(
        "struct Price<T> requires T in {i64, f64} { value: T }\n",
        "struct W<const n: i64> requires n in {1, 2} { v: i64 }\n",
        "struct Box<T> { v: T? }\n",
        "const fn count<T>(n: i64) -> i64 => n\n",
        "const fn apply(by: const fn(i64) -> i64) -> i64 => by(1)\n",
        "fn mk<T>(x: i64) -> i64 => x\n",
        "const fn a() -> i64 => count<Price<str>>(1)\n",
        "const fn b() -> i64 => count<list<Price<str>>>(1)\n",
        "fn c(x: i64) -> i64 => mk<Price<str>>(x)\n",
        "const fn d() -> i64 => apply(count<Price<str>>)\n",
        "const fn e() -> i64 => count<W<9>>(1)\n",
        "const fn f() -> i64 => count<Price<i64>>(1) + count<W<2>>(1)\n",
        "const fn g() -> bool => Box<Price<str>>(v: null).v == null\n",
        "const fn generic<U>() -> i64 => count<Price<U>>(1)\n",
        "const fn h() -> i64 => generic<i64>() + generic<str>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:30 constraint/requires.unmet GEN-3",
            "m.hgl:9:30 constraint/requires.unmet GEN-3",
            "m.hgl:10:27 constraint/requires.unmet GEN-3",
            "m.hgl:11:36 constraint/requires.unmet GEN-3",
            "m.hgl:12:30 constraint/requires.unmet GEN-3",
            "m.hgl:14:25 constraint/requires.unmet GEN-3",
            "m.hgl:15:39 constraint/requires.unmet GEN-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7b, GEN-7c: a candidate's condition on a value the body passes on
/// holds where the body states the same of it, whether the body declares the
/// type of the value or not. One that states another, or states it under a
/// disjunction, does not make the candidate known (#778).
#[test]
fn a_candidates_condition_the_body_states_holds() {
    for (stated, expected) in [
        (
            "<const N: i64>(items: list<i64, N>) -> i64 requires N != 0",
            None,
        ),
        ("<N>(items: list<i64, N>) -> i64 requires N != 0", None),
        (
            "<N>(items: list<i64, N>) -> i64 requires 0 != N && N != 7",
            None,
        ),
        ("<N>(items: list<i64, N>) -> i64", Some(())),
        ("<N>(items: list<i64, N>) -> i64 requires N != 1", Some(())),
        (
            "<N>(items: list<i64, N>) -> i64 requires N != 0 || N == 0",
            Some(()),
        ),
        (
            "<N, M>(items: list<i64, N>, more: list<i64, M>) -> i64 requires M != 0",
            Some(()),
        ),
    ] {
        for declared in [
            // One candidate that is a graph, called in a graph.
            format!(
                "operator first_of<C>(items: C) -> i64\n\
                 impl fn first_of<N>(items: list<i64, N>) -> i64 requires N != 0 => items[0]\n\
                 fn total{stated} => first_of(items)\n"
            ),
            // One value candidate, whose `N` declares its type.
            format!(
                "operator pick<C>(items: C) -> i64\n\
                 impl const fn pick<const N: i64>(items: list<i64, N>) -> i64 requires N != 0 => 1\n\
                 const fn total{stated} => pick(items)\n"
            ),
        ] {
            let checked = module(&declared);
            // The second takes no `N` whose type the body leaves open.
            if declared.starts_with("operator pick") && !stated.starts_with("<const") {
                continue;
            }
            let codes: Vec<_> = checked
                .summary()
                .iter()
                .filter(|line| line.contains("operator/operator.no_candidate GEN-5"))
                .map(|_| ())
                .collect();
            assert_eq!(
                codes,
                Vec::from_iter(expected),
                "{declared}: {}",
                checked.report
            );
            assert_eq!(checked.summary().len(), codes.len(), "{}", checked.report);
        }
    }
}

/// GEN-7c: a part of a callee's `requires` fails for everything the caller
/// admits where the caller states its opposite, so the whole is told from
/// it. A caller that states less is rejected where it is declared (#5244).
#[test]
fn a_part_the_caller_states_the_opposite_of_fails_in_a_direct_call() {
    const SIZES: &str = "<const N: i64, const M: i64>(xs: list<i64, N>, ys: list<i64, M>)";
    const KIND: &str = "<T>(x: T)";
    let either = "!(T in struct || T in abstract struct)";
    for (parameters, arguments, condition, stated, met) in [
        (SIZES, "xs, ys", "!(N == 0 && M == 0)", "N != 0", true),
        (SIZES, "xs, ys", "!(N == 0 && M == 0)", "!(M == 0)", true),
        (
            SIZES,
            "xs, ys",
            "!(N == 0 || M == 0)",
            "N != 0 && M != 0",
            true,
        ),
        (SIZES, "xs, ys", "!(N == 0 && M == 0)", "N != 1", false),
        (SIZES, "xs, ys", "!(N == 0 || M == 0)", "N != 0", false),
        (SIZES, "xs, ys", "N == 0", "N != 0", false),
        // GEN-3: the two memberships are also asked as one.
        (
            KIND,
            "x",
            either,
            "!(T in struct) && !(T in abstract struct)",
            true,
        ),
        (KIND, "x", either, "!(T in struct)", false),
    ] {
        let checked = module(&format!(
            "const fn callee{parameters} -> i64 requires {condition} => 1\n\
             const fn caller{parameters} -> i64 requires {stated} => callee({arguments})\n"
        ));
        let errors: Vec<_> = (checked.judging())
            .map(|finding| finding.code.as_str())
            .collect();
        let expected: &[&str] = if met {
            &[]
        } else {
            &["constraint/requires.unmet"]
        };
        assert_eq!(
            errors, expected,
            "{condition} under {stated}: {}",
            checked.report
        );
    }
}

/// GEN-3, ERR-9: the second application of the annotation is rejected for
/// a constant this compiler does not work out, `C`, as it is alone: its
/// report is left out as a repeat, and it makes no instance. One that takes
/// the parameters of the declaration around it is left to each instance
/// (#1740).
#[test]
fn a_second_application_not_told_for_a_constant_makes_no_instance() {
    let gate = concat!(
        "# A call of more steps than a read may take.\n",
        "const C: f64 = two(2.0)\n",
        "struct Gate<T, const N: f64> requires T != i64 && N != C { value: delta<T>? }\n",
    );
    for (annotations, expected) in [
        ("Gate<i64, 1.0>, Gate<Type, 1.0>", "m.hgl:5:23"),
        ("Gate<Type, 1.0>, Gate<i64, 1.0>", "m.hgl:5:23"),
        ("Gate<Type, 1.0>, i64", "m.hgl:5:23"),
    ] {
        let checked = module(&format!(
            "{gate}const fn check(value: tuple<{annotations}>) {{}}\n\
             const fn two(x: f64) -> f64 {{\n\
             var last = x\n\
             for i in 0..<100_000 {{ last = x }}\n\
             return last\n\
             }}\n"
        ));
        assert_eq!(
            checked.summary(),
            [format!("{expected} constraint/requires.unmet GEN-3")],
            "{annotations}: {}",
            checked.report,
        );
    }
    let deferred = module(concat!(
        "struct Gate<T> requires T != i64 { value: T? }\n",
        "const fn check<U>(value: tuple<Gate<i64>, Gate<U>>?) -> i64 => 1\n",
        "const fn call() -> i64 => check<str>(null)\n",
    ));
    assert_eq!(
        deferred.summary(),
        ["m.hgl:3:26 constraint/requires.unmet GEN-3"],
        "{}",
        deferred.report,
    );
}
