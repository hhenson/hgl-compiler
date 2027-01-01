//! GEN-6 declaration warnings reuse the candidate choice made by real calls.

use crate::common;

use common::{Checked, check, module, selected};

const CROSS: &str = "operator amb<A, B>(a: A, b: B) -> i64\n\
impl const fn amb<B>(a: i64, b: B) -> i64 => 1\n\
impl const fn amb<A>(a: A, b: i64) -> i64 => 2\n";
const PAINT: &str = concat!(
    "operator paint<A, B>{scale: i64}(x: A, y: B) -> i64\n",
    "impl const fn paint<B>{scale: i64 = 1, raw: bool = false}(x: i64, y: B) -> i64 => 4\n",
    "impl const fn paint<A>{raw: bool = false, scale: i64 = 2}(x: A, y: i64) -> i64 => 5\n",
    "impl const fn paint{raw: bool, scale: i64}(x: i64, y: i64) -> i64 => scale\n",
);

fn warnings(checked: &Checked) -> Vec<&str> {
    checked
        .findings
        .iter()
        .filter(|finding| finding.code == "warning/operator.candidates_tie")
        .map(|finding| finding.at.rsplit_once(':').unwrap().0)
        .collect()
}

/// GEN-6: incomparable signatures warn even without a call. A concrete
/// third candidate can take the witness and remove the warnings.
#[test]
fn concrete_overlap_warns_until_a_more_specific_candidate_takes_it() {
    let checked = module(CROSS);
    assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
    assert!(!checked.rejected, "{}", checked.report);
    let checked = module(&format!("{CROSS}const fn use_pair() -> i64 => amb(1, 1)"));
    assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "operator/operator.ambiguous"),
        "{}",
        checked.report
    );

    let checked = module(&format!(
        "{CROSS}impl const fn amb(a: i64, b: i64) -> i64 => 3\n\
         const fn use_pair() -> i64 => amb(1, 1)\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-6 and FN-18: a shared required configuration option can witness
/// a tie. Options with different names cannot be supplied to both candidates.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn required_configuration_can_witness_a_tie() {
    let definitions = concat!(
        "operator choose<T>(x: T) -> i64\n",
        "impl const fn choose{extra: bool}(x: i64) -> i64 => 1\n",
        "impl const fn choose{extra: bool}(x: i64) -> i64 => 2\n",
    );
    let checked = module(definitions);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);
    let checked = module(&format!(
        "{definitions}test tied {{ assert choose{{extra: true}}(1) == 1 }}"
    ));
    assert_ambiguous(&checked);

    let checked = module(&definitions.replacen("extra: bool", "other: bool", 1));
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let checked = module(concat!(
        "operator choose<T, C>{flag: C}(x: T) -> i64 requires C in {bool}\n",
        "impl const fn choose{flag: bool, extra: i64}(x: i64) -> i64 => 1\n",
        "impl const fn choose{extra: i64, flag: bool}(x: i64) -> i64 => 2\n",
        "test tied { assert choose{flag: true, extra: 0}(1) == 1 }\n",
    ));
    assert_ambiguous(&checked);
}

/// FN-18: a candidate default cannot make it legal to omit a required
/// public configuration argument. Supplying it can admit a concrete winner.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_candidate_default_does_not_replace_required_public_configuration() {
    let crossed = concat!(
        "operator amb<A, B>{flag: bool}(a: A, b: B) -> i64\n",
        "impl const fn amb<B>{flag: bool = true}(a: i64, b: B) -> i64 => 1\n",
        "impl const fn amb<A>{flag: bool = true}(a: A, b: i64) -> i64 => 2\n",
    );
    let definitions =
        format!("{crossed}impl const fn amb{{flag: bool}}(a: i64, b: i64) -> i64 => 3\n");
    let checked = module(&definitions);
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let checked = module(&format!(
        "{definitions}test omitted {{ assert amb(1, 1) == 3 }}"
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/argument.missing");

    let checked = module(&format!(
        "{definitions}test supplied {{ assert amb{{flag: true}}(1, 1) == 3 }}"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let defaults = crossed.replacen("flag: bool}", "flag: bool = true}", 1);
    assert_ambiguous(&module(&format!(
        "{defaults}test defaults {{ assert amb(1, 1) == 1 }}"
    )));
}

/// FN-18 and GEN-6: supplying required public configuration can witness
/// a tie while an optional candidate-only option is omitted.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn public_configuration_can_witness_a_tie_with_candidate_defaults() {
    let definitions = PAINT;
    let checked = module(definitions);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);

    let checked = module(&format!(
        "{definitions}test tied {{ assert paint{{scale: 9}}(1, 2) == 4 }}"
    ));
    assert_ambiguous(&checked);

    let checked = module(&format!(
        "{definitions}test winner {{ assert paint{{raw: true, scale: 9}}(1, 2) == 9 }}"
    ));
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);

    let checked = module(&format!(
        "{definitions}test omitted {{ assert paint(1, 2) == 4 }}"
    ));
    assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
    assert_eq!(checked.findings.len(), 3, "{}", checked.report);
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "type/argument.missing"),
        "{}",
        checked.report
    );

    let required_raw = definitions.replace("raw: bool = false", "raw: bool");
    let checked = module(&format!(
        "{required_raw}test winner {{ assert paint{{raw: true, scale: 9}}(1, 2) == 9 }}"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let checked = module(&format!(
        "{required_raw}test omitted_raw {{ assert paint{{scale: 9}}(1, 2) == 4 }}"
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
}

/// GEN-6: a candidate that narrows an optional public option cannot
/// inherit its written null default, so the witness must supply a value.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn narrowed_configuration_requires_a_value_instead_of_a_null_default() {
    let declarations = PAINT
        .replacen("scale: i64}", "scale: i64? = (null)}", 1)
        .replace("scale: i64 = 1", "scale: i64")
        .replace("scale: i64 = 2", "scale: i64");
    let checked = module(&declarations);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);

    let tied = "test tied { assert paint{scale: 9}(1, 2) == 4 }";
    assert_ambiguous(&module(&format!("{declarations}{tied}")));

    let omitted = "test omitted { assert paint(1, 2) == 4 }";
    let checked = module(&format!("{declarations}{omitted}"));
    assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
    assert_eq!(checked.findings.len(), 3, "{}", checked.report);
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "operator/operator.no_candidate"),
        "{}",
        checked.report
    );

    let winner = "test winner { assert paint{raw: true, scale: 9}(1, 2) == 9 }";
    let checked = module(&format!("{declarations}{winner}"));
    assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
    assert!(!checked.rejected, "{}", checked.report);

    let defaulted = declarations.replace("(null)", "7");
    assert_ambiguous(&module(&format!("{defaulted}{omitted}")));
}

/// GEN-6: a structured witness can use the exact list type. A more specific
/// candidate for the complete call still prevents a declaration warning.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn structured_inputs_can_witness_a_tie() {
    let definitions = concat!(
        "operator choose<T>(x: T) -> i64\n",
        "impl const fn choose(x: list<i64, 2>) -> i64 => 1\n",
        "impl const fn choose(x: list<i64, 2>) -> i64 => 2\n",
    );
    let checked = module(definitions);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);
    let checked = module(&format!(
        "{definitions}test tied {{ let fixed: list<i64, 2> = [7, 9]\nassert choose(fixed) == 1 }}"
    ));
    assert_ambiguous(&checked);

    let crossed = concat!(
        "operator select_pair<A, B>(a: A, b: B) -> i64\n",
        "impl const fn select_pair<B>(a: list<i64, 2>, b: B) -> i64 => 1\n",
        "impl const fn select_pair<A>(a: A, b: tuple<bool, str>) -> i64 => 2\n",
    );
    let checked = module(crossed);
    assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
    let checked = module(&format!(
        "{crossed}impl const fn select_pair(a: list<i64, 2>, b: tuple<bool, str>) -> i64 => 3"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-6: the all-default call is a witness even when the full
/// signatures cannot take the same pair of ordinary arguments.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn omitted_arguments_can_tie_candidates_with_different_types() {
    let definitions = "operator select_pair<A, B>(a: A, b: B) -> i64\n\
        impl const fn select_pair(a: i64 = 1, b: i64 = 1) -> i64 => 1\n\
        impl const fn select_pair(a: f64 = 1.0, b: f64 = 2.0) -> i64 => 2\n";
    let checked = module(definitions);
    assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
    assert!(!checked.rejected, "{}", checked.report);
    let checked = module(&format!(
        "{definitions}const fn use_pair() -> i64 => select_pair()\n"
    ));
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "operator/operator.ambiguous"),
        "{}",
        checked.report
    );

    let required = definitions.replace("a: f64 = 1.0", "a: f64");
    let checked = module(&required);
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let generic = concat!(
        "operator choice<A, B>(a: A, b: B) -> i64\n",
        "impl const fn choice<A>(a: A = 1, b: i64 = 1) -> i64 => 1\n",
        "impl const fn choice<B>(a: i64 = 1, b: B = 1) -> i64 => 2\n",
    );
    let checked = module(generic);
    assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
    let checked = module(&format!(
        "{generic}impl const fn choice(a: i64 = 1, b: i64 = 1) -> i64 => 3\n\
         const fn use_choice() -> i64 => choice()\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-6 and ERR-10: candidates in different modules can tie. An
/// acknowledgement on one declaration suppresses only its own warning.
#[test]
fn candidates_in_two_modules_acknowledge_warnings_independently() {
    let public = "module public_api\nexport operator amb<A, B>(a: A, b: B) -> i64\n";
    let left = "module left_candidate\nuse public_api::{amb}\n\
                impl const fn amb<B>(a: i64, b: B) -> i64 => 1\n";
    let right = "module right_candidate\nuse public_api::{amb}\n\
                 impl const fn amb<A>(a: A, b: i64) -> i64 => 2\n";
    let checked = check(&[
        ("public.hgl", public),
        ("left.hgl", left),
        ("right.hgl", right),
    ]);
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        warnings(&checked),
        ["left.hgl:3", "right.hgl:3"],
        "{}",
        checked.report
    );

    let left = left.replace(
        "impl const fn",
        "@suppress_warning(\"operator.candidates_tie\")\nimpl const fn",
    );
    let checked = check(&[
        ("public.hgl", public),
        ("left.hgl", &left),
        ("right.hgl", right),
    ]);
    assert_eq!(warnings(&checked), ["right.hgl:3"], "{}", checked.report);
}

/// GEN-5 and FN-4: equal parameter types in different callable roles
/// are resolved by the call's context.
#[test]
fn value_and_temporal_candidates_do_not_warn_for_equal_inputs() {
    let checked = module(concat!(
        "operator select_role(value: i64) -> i64\n",
        "impl const fn select_role(value: i64) -> i64 => 1\n",
        "impl fn select_role(value: i64) -> i64 => value\n",
        "const fn scalar() -> i64 => select_role(2)\n",
        "fn temporal(value: i64) -> i64 => select_role(value)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

const REF_TIE: &str = concat!(
    "operator flagged<T>(value: T) -> str\n",
    "impl fn flagged(ref value: f64) -> str {\n",
    "    when modified(value) { return \"ref\" }\n",
    "}\n",
    "impl fn flagged(value: f64) -> str {\n",
    "    when { return \"ordinary\" }\n",
    "}\n",
);

/// GEN-6h, FN-16 and GEN-12 (#1366): `ref` gives a temporal candidate no
/// priority, so candidates that differ only by `ref` warn at both
/// declarations, with or without a call.
#[test]
fn temporal_candidates_that_differ_only_by_ref_warn() {
    let checked = module(REF_TIE);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:6"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);

    let checked = module(&format!(
        "{REF_TIE}fn observe(price: f64) -> str => flagged(price)\n"
    ));
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:6"],
        "{}",
        checked.report
    );
    assert_ambiguous(&checked);
}

/// GEN-6h and FN-16: two crossed `ref` candidates warn at both
/// declarations; a concrete third candidate takes the witness.
#[test]
fn crossed_ref_candidates_warn_until_a_more_specific_candidate_takes_it() {
    let crossed = concat!(
        "operator pair<A, B>(a: A, b: B) -> i64\n",
        "impl fn pair<B>(ref a: i64, b: B) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
        "impl fn pair<A>(a: A, ref b: i64) -> i64 {\n",
        "    when { return 2 }\n",
        "}\n",
    );
    let checked = module(crossed);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:6"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);

    let checked = module(&format!(
        "{crossed}impl fn pair(ref a: i64, ref b: i64) -> i64 {{\n    when {{ return 3 }}\n}}\n\
         fn observe(a: i64, b: i64) -> i64 => pair(a, b)\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-6h, GEN-6i and ERR-10: a more specific candidate, or a value
/// candidate beside a temporal `ref` one, is no tie; an acknowledgement
/// suppresses only its own declaration's warning.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn ref_candidates_without_a_tie_do_not_warn() {
    let checked = module(concat!(
        "operator watch<T>(value: T) -> i64\n",
        "impl fn watch<T>(ref value: T) -> i64 {\n",
        "    when { return 1 }\n",
        "}\n",
        "impl fn watch(value: i64) -> i64 {\n",
        "    when { return 2 }\n",
        "}\n",
        "fn watched(value: i64) -> i64 => watch(value)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let checked = module(concat!(
        "operator flagged<T>(value: T) -> str\n",
        "impl const fn flagged(value: f64) -> str => \"value\"\n",
        "impl fn flagged(ref value: f64) -> str {\n",
        "    when modified(value) { return \"ref\" }\n",
        "}\n",
    ));
    assert!(warnings(&checked).is_empty(), "{}", checked.report);
    assert!(!checked.rejected, "{}", checked.report);

    let acknowledged = REF_TIE.replacen(
        "impl fn flagged(ref",
        "@suppress_warning(\"operator.candidates_tie\")\nimpl fn flagged(ref",
        1,
    );
    let checked = module(&acknowledged);
    assert_eq!(warnings(&checked), ["m.hgl:7"], "{}", checked.report);
}

/// TST-1 and GEN-6: a declaration witness sees the module's test
/// candidates both for the operator it checks and through requirements.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn declaration_witnesses_resolve_requirements_in_the_test_view() {
    let declarations = concat!(
        "operator choose<A, B>(a: A, b: B) -> i64\n",
        "operator helper<X>(x: X) -> i64\n",
    );
    let crossed = concat!(
        "impl const fn choose<T>(a: i64, b: T) -> i64 => 1\n",
        "impl const fn choose<T>(a: T, b: i64) -> i64 => 2\n",
    );
    let concrete = "impl const fn choose(a: i64, b: i64) -> i64 requires helper(i64) -> i64 => 3\n";
    let checked = module(&format!(
        "{declarations}test local {{\n\
         impl const fn helper(x: i64) -> i64 => 99\n\
         {crossed}{concrete}assert choose(1, 1) == 3\n}}\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let checked = module(&format!(
        "{declarations}test local {{\n\
         impl const fn helper(x: str) -> i64 => 99\n\
         {crossed}{concrete}assert choose(1, 1) == 1\n}}\n"
    ));
    assert_ambiguous(&checked);

    let guarded = crossed.replace("-> i64 =>", "-> i64 requires helper(T) -> i64 =>");
    let checked = module(&format!(
        "{declarations}test local {{\n\
         impl const fn helper(x: i64) -> i64 => 99\n\
         {guarded}assert choose(1, 1) == 1\n}}\n"
    ));
    assert_ambiguous(&checked);
}

fn assert_ambiguous(checked: &Checked) {
    assert_eq!(warnings(checked).len(), 2, "{}", checked.report);
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "operator/operator.ambiguous"),
        "{}",
        checked.report
    );
}

/// TST-1: a test view can supply requirement evidence even when all
/// candidates of the operator being checked are production declarations.
#[test]
fn test_only_requirement_candidates_supply_a_view_for_production_candidates() {
    let definitions = concat!(
        "operator helper<T>(value: T) -> i64\n",
        "operator choose<A, B>(a: A, b: B) -> i64\n",
        "impl const fn choose<T>(a: i64, b: T) -> i64 requires helper(T) -> i64 => 1\n",
        "impl const fn choose<T>(a: T, b: i64) -> i64 requires helper(T) -> i64 => 2\n",
    );
    let checked = module(definitions);
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let checked = module(&format!(
        "{definitions}test local {{\n\
         impl const fn helper(value: i64) -> i64 => value\n\
         assert choose(1, 1) == 1\n}}\n"
    ));
    assert_ambiguous(&checked);
}

/// TST-1: a helper candidate from a different module's test can prove a
/// tie only where that test module can name the operator.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn test_requirement_evidence_respects_operator_visibility() {
    let helper = "module witness.base\nexport operator enabled<T>(x: T) -> i64\n";
    let owner = concat!(
        "module witness.owner\nuse witness.base::{enabled}\n",
        "operator choose<A, B>(a: A, b: B) -> i64\n",
        "impl const fn choose<T>(a: i64, b: T) -> i64 requires enabled(T) -> i64 => 1\n",
        "impl const fn choose<T>(a: T, b: i64) -> i64 requires enabled(T) -> i64 => 2\n",
    );
    let observer = "module witness.observer\nuse witness.base::{enabled}\n";
    let test = "test local {\nimpl const fn enabled(x: i64) -> i64 => x\n";
    let isolated_test = format!("{observer}{test}assert true\n}}\n");
    let check_view = |owner: &str, test: &str| {
        check(&[
            ("base.hgl", helper),
            ("owner.hgl", owner),
            ("test.hgl", test),
        ])
    };
    let checked = check_view(owner, &isolated_test);
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let bridge = format!(
        "{owner}impl const fn choose<T, U>(a: T, b: U) -> i64 => 3\n\
         export const fn drive(a: i64, b: i64) -> i64 => choose(a, b)\n"
    );
    let uses_bridge =
        format!("{observer}use witness.owner::{{drive}}\n{test}assert drive(1, 1) == 3\n}}\n");
    assert_ambiguous(&check_view(&bridge, &uses_bridge));
    let skips_bridge = uses_bridge.replace("drive(1, 1) == 3", "true");
    let checked = check_view(&bridge, &skips_bridge);
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let owner = owner.replace("operator choose", "export operator choose");
    let checked = check_view(&owner, &isolated_test);
    assert!(checked.findings.is_empty(), "{}", checked.report);

    for (import, function) in [
        ("use witness.owner::{choose}", "choose"),
        ("use witness.owner as selected", "selected::choose"),
    ] {
        let test = format!("{observer}{import}\n{test}assert {function}(1, 1) == 1\n}}\n");
        assert_ambiguous(&check_view(&owner, &test));
    }
}

/// GEN-3 and GEN-6: two candidates do not tie through an argument pair
/// excluded by the public operator's requirement.
#[test]
fn declaration_witnesses_honour_the_public_requirement() {
    let definitions = concat!(
        "operator pair<A, B>(a: A, b: B) -> i64 requires A == B\n",
        "impl const fn pair<T>(a: i64, b: T) -> i64 => 1\n",
        "impl const fn pair<T>(a: T, b: bool) -> i64 => 2\n",
    );
    let checked = module(&format!(
        "{definitions}const fn integers() -> i64 => pair(1, 2)\n\
         const fn booleans() -> i64 => pair(true, false)\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let admitted = definitions.replace("b: bool", "b: i64");
    let checked = module(&admitted);
    assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
}

/// GEN-6: each admitted candidate's default supplies the omitted type
/// when checking the public requirement.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn declaration_witnesses_check_the_public_requirement_after_defaults() {
    let own_defaults = concat!(
        "operator quote<T>(size: T) -> i64 requires T in {bool, str}\n",
        "impl const fn quote(size: bool = true) -> i64 => 17\n",
        "impl const fn quote(size: str = \"lot\") -> i64 => 23\n",
    );
    let checked = module(&format!(
        "{own_defaults}test omitted {{ assert quote() == 17 }}\n"
    ));
    assert_ambiguous(&checked);
    let only_one_admitted = own_defaults.replace("{bool, str}", "{bool, i64}");
    let checked = module(&only_one_admitted);
    assert!(warnings(&checked).is_empty(), "{}", checked.report);
    assert_eq!(checked.findings[0].code, "operator/impl.requires");

    let checked = module(concat!(
        "operator quote<T>(size: T = 1) -> i64 requires T in {i64, f64}\n",
        "impl const fn quote(size: i64) -> i64 => 17\n",
        "impl const fn quote(size: f64) -> i64 => 23\n",
        "test omitted { assert quote() == 17 }\n",
    ));
    assert_ambiguous(&checked);
}

/// GEN-6 and GEN-8: a declaration witness takes public generic
/// defaults before checking whether the operator's requirement holds.
#[test]
fn declaration_witnesses_resolve_public_generic_defaults() {
    let definitions = concat!(
        "operator fee<A, B, const allowed: bool = true>(qty: A, price: B) -> i64 requires allowed\n",
        "impl const fn fee<T>(qty: T, price: i64) -> i64 => 7\n",
        "impl const fn fee<T>(qty: i64, price: T) -> i64 => 11\n",
    );
    let checked = module(&format!(
        "{definitions}const fn call_fee() -> i64 => fee(8, 13)\n"
    ));
    assert_ambiguous(&checked);
    let disabled = definitions.replace("bool = true", "bool = false");
    let checked = module(&disabled);
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-6 and UNIT-8: ordinary omitted-argument admission uses the
/// operator's default even when candidates declare none of their own.
#[test]
fn an_inherited_public_default_is_a_tie_witness() {
    let checked = module(concat!(
        "operator choose<T>(x: T = 1) -> i64\n",
        "impl const fn choose(x: i64) -> i64 => 1\n",
        "impl const fn choose(x: f64) -> i64 => 2\n",
        "const fn use_pair() -> i64 => choose()\n",
    ));
    assert_ambiguous(&checked);
}

/// GEN-6 and GEN-5: unused tied concrete `convert` candidates warn at both
/// declarations for core and program enums, and matching calls remain
/// ambiguous, matching the user-defined operator control.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn tied_concrete_convert_candidates_warn_for_core_and_program_enums() {
    let core_enum = concat!(
        "impl const fn convert(value: CmpResult) -> i64 => 0\n",
        "impl const fn convert(value: CmpResult) -> i64 => 1\n",
    );
    let checked = module(core_enum);
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:2", "m.hgl:3"],
        "{}",
        checked.report
    );
    let checked = module(&format!(
        "{core_enum}const fn use_cmp() -> i64 => convert<i64>(CmpResult.less)\n"
    ));
    assert_ambiguous(&checked);

    let single = "impl const fn convert(value: CmpResult) -> i64 => 0\n\
                  const fn use_cmp() -> i64 => convert<i64>(CmpResult.less)\n";
    let checked = module(single);
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let program_enum = concat!(
        "enum Side { buy, sell }\n",
        "impl const fn convert(value: Side) -> i64 => 0\n",
        "impl const fn convert(value: Side) -> i64 => 1\n",
    );
    let checked = module(program_enum);
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    let checked = module(&format!(
        "{program_enum}const fn use_side() -> i64 => convert<i64>(Side.buy)\n"
    ));
    assert_ambiguous(&checked);

    let control = concat!(
        "operator pick(x: i64) -> i64\n",
        "impl const fn pick(x: i64) -> i64 => 0\n",
        "impl const fn pick(x: i64) -> i64 => 1\n",
    );
    let checked = module(control);
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    let checked = module(&format!("{control}const fn use_pick() -> i64 => pick(1)\n"));
    assert_ambiguous(&checked);
}

/// GEN-6: solving an unbound public type parameter against `requires`
/// witnesses valid result-wrapped ties and still rejects impossible bounds.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn result_constrained_public_requires_solves_or_rejects_unbound_generics() {
    let checked = module(concat!(
        "impl const fn convert(value: CmpResult) -> result<i64, error> => ok(0)\n",
        "impl const fn convert(value: CmpResult) -> result<i64, error> => ok(1)\n",
    ));
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:2", "m.hgl:3"],
        "{}",
        checked.report
    );

    let operator = "operator cast_num<T, V, O>(value: V) -> O \
                    requires O in {T, result<T, error>} && T in {i64, f64}\n";
    let impossible = format!(
        "{operator}impl const fn cast_num(value: CmpResult) -> str => \"a\"\n\
         impl const fn cast_num(value: CmpResult) -> str => \"b\"\n"
    );
    let checked = module(&impossible);
    assert!(warnings(&checked).is_empty(), "{}", checked.report);

    let admitted = format!(
        "{operator}impl const fn cast_num(value: CmpResult) -> i64 => 0\n\
         impl const fn cast_num(value: CmpResult) -> i64 => 1\n"
    );
    let checked = module(&admitted);
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
}

/// GEN-6 and GEN-5: disjoint concrete convert declarations for the core enum
/// and a program enum do not warn and calls select each without ambiguity.
#[test]
fn disjoint_concrete_convert_candidates_do_not_warn() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "impl const fn convert(value: CmpResult) -> i64 => 3\n",
        "impl const fn convert(value: Side) -> i64 => 7\n",
        "const fn read_cmp() -> i64 => convert<i64>(CmpResult.less)\n",
        "const fn read_side() -> i64 => convert<i64>(Side.buy)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-6 and GEN-5: unbound Boolean, category, negated equality and large
/// finite intersections witness declaration ties regardless of member order.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn unbound_boolean_category_negated_and_intersected_requires_witness_ties() {
    for (clause, call_arg) in [("!B", "false"), ("B", "true"), ("!(B == true)", "false")] {
        let definitions = format!(
            "operator pick<const B: bool>(x: i64) -> i64 requires {clause}\n\
             impl const fn pick(x: i64) -> i64 => 0\n\
             impl const fn pick(x: i64) -> i64 => 1\n"
        );
        let checked = module(&definitions);
        assert!(!checked.rejected, "{}", checked.report);
        assert_eq!(
            warnings(&checked),
            ["m.hgl:3", "m.hgl:4"],
            "{}",
            checked.report
        );
        let checked = module(&format!(
            "{definitions}const fn call_it() -> i64 => pick<{call_arg}>(1)\n"
        ));
        assert_ambiguous(&checked);
    }

    for (prelude, clause, call_arg) in [
        ("enum Side { buy, sell }\n", "T in enum", "Side"),
        ("struct Box { value: i64 }\n", "T in struct", "Box"),
        ("", "!(T == str)", "i64"),
        ("", "T != str", "i64"),
    ] {
        let definitions = format!(
            "{prelude}\
             operator pick<T>(x: i64) -> i64 requires {clause}\n\
             impl const fn pick<T>(x: i64) -> i64 => 0\n\
             impl const fn pick<T>(x: i64) -> i64 => 1\n"
        );
        let checked = module(&definitions);
        assert!(!checked.rejected, "{}", checked.report);
        assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
        let checked = module(&format!(
            "{definitions}const fn call_it() -> i64 => pick<{call_arg}>(1)\n"
        ));
        assert_ambiguous(&checked);
    }

    let enums: String = (0..33).map(|i| format!("enum E{i} {{ a }}\n")).collect();
    let names: Vec<String> = (0..33).map(|i| format!("E{i}")).collect();
    let set = names.join(", ");
    let definitions = format!(
        "{enums}\
         operator pick<T>(x: i64) -> i64 requires T in {{{set}}} && T == E32\n\
         impl const fn pick<T>(x: i64) -> i64 => 0\n\
         impl const fn pick<T>(x: i64) -> i64 => 1\n"
    );
    let checked = module(&definitions);
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
    let checked = module(&format!(
        "{definitions}const fn call_it() -> i64 => pick<E32>(1)\n"
    ));
    assert_ambiguous(&checked);
}

/// GEN-6 and GEN-5: non-binding set members preserve the unconstrained
/// alternative across intersections, and explicit choices survive disjunctions.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn nonbinding_set_alternatives_and_disjoined_explicit_choices_witness_ties() {
    for (generics, clause, call_args) in [
        ("<T>", "i64 in {T, i64} && T == str", "<str>"),
        ("<T>", "T == str && i64 in {T, i64}", "<str>"),
        ("<T>", "T == list<i64> || i64 == str", "<list<i64>>"),
        ("<T>", "i64 == str || T == list<i64>", "<list<i64>>"),
        ("<T, U>", "T == list<i64> || U == str", "<list<i64>, i64>"),
        ("<const N: i64>", "!(N in {0, 1, 2})", "<3>"),
        (
            "<U, T>",
            "T in {U, list<i64>} && T != U",
            "<str, list<i64>>",
        ),
    ] {
        // GEN-6: a candidate declares the type parameters that only the call says.
        let own = if generics.starts_with("<const") {
            ""
        } else {
            generics
        };
        let definitions = format!(
            "operator pick{generics}(x: i64) -> i64 requires {clause}\n\
             impl const fn pick{own}(x: i64) -> i64 => 0\n\
             impl const fn pick{own}(x: i64) -> i64 => 1\n"
        );
        let checked = module(&definitions);
        assert!(!checked.rejected, "{}", checked.report);
        assert_eq!(
            warnings(&checked),
            ["m.hgl:3", "m.hgl:4"],
            "{}",
            checked.report
        );
        let checked = module(&format!(
            "{definitions}const fn call_it() -> i64 => pick{call_args}(1)\n"
        ));
        assert_ambiguous(&checked);
    }
}

const WEAVE: &str = concat!(
    "operator weave_score<A,B>{gate:bool? = null}(x:A,y:B)->i64\n",
    "impl const fn weave_score<B>{gate:bool, red:i64 = 0, blue:bool = false}(x:i64,y:B)->i64 => 11\n",
    "impl const fn weave_score<A>{blue:bool = false, red:i64 = 0, gate:bool}(x:A,y:i64)->i64 => 22\n",
    "impl const fn weave_score{gate:bool}(x:i64,y:i64)->i64 => 33\n",
    "impl const fn weave_score{red:i64,blue:bool,gate:bool}(x:i64,y:i64)->i64 => 44\n",
);

/// GEN-6: a tie that needs only some of the optional names still warns.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn intermediate_optional_subsets_can_witness_a_tie() {
    let checked = module(WEAVE);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    for call in ["gate:true,red:4", "gate:true,blue:true"] {
        let checked = module(&format!(
            "{WEAVE}test tied {{ assert weave_score{{{call}}}(1,2) == 33 }}"
        ));
        assert_ambiguous(&checked);
        assert_eq!(
            warnings(&checked),
            ["m.hgl:3", "m.hgl:4"],
            "{}",
            checked.report
        );
    }
    let checked = module(&format!(
        "{WEAVE}test price {{ assert weave_score{{gate:true}}(1,2) == 33 }}"
    ));
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);
    let checked = module(&format!(
        "{WEAVE}test all {{ assert weave_score{{gate:true,red:4,blue:true}}(1,2) == 44 }}"
    ));
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);
}

const REQUIRED_PLUS_ONE_ONLY: &str = concat!(
    "operator pick_plus_one<A,B,C>{gate:bool? = null}(x:A,y:B,z:C)->i64 requires C in {i64}\n",
    "impl const fn pick_plus_one<B,C>{gate:bool, a:i64 = 0, b:i64 = 0, c:i64 = 0}(x:i64,y:B,z:C)->i64 => 11\n",
    "impl const fn pick_plus_one<A,C>{gate:bool, a:i64 = 0, b:i64 = 0, c:i64 = 0}(x:A,y:i64,z:C)->i64 => 22\n",
    "impl const fn pick_plus_one<C>{gate:bool}(x:i64,y:i64,z:C)->i64 => 33\n",
    "impl const fn pick_plus_one<C>{gate:bool, a:i64, b:i64, c:i64 = 0}(x:i64,y:i64,z:C)->i64 => 44\n",
    "impl const fn pick_plus_one<C>{gate:bool, a:i64, c:i64, b:i64 = 0}(x:i64,y:i64,z:C)->i64 => 55\n",
    "impl const fn pick_plus_one<C>{gate:bool, b:i64, c:i64, a:i64 = 0}(x:i64,y:i64,z:C)->i64 => 66\n",
    "impl const fn pick_plus_one{gate:bool, a:i64, b:i64, c:i64}(x:i64,y:i64,z:i64)->i64 => 77\n",
);

const FULL_MINUS_ONE_ONLY: &str = concat!(
    "operator pick_minus_one<A,B>{gate:bool? = null}(x:A,y:B)->i64\n",
    "impl const fn pick_minus_one<B>{gate:bool, a:i64 = 0, b:i64 = 0, c:i64 = 0}(x:i64,y:B)->i64 => 11\n",
    "impl const fn pick_minus_one<A>{gate:bool, a:i64 = 0, b:i64 = 0, c:i64 = 0}(x:A,y:i64)->i64 => 22\n",
    "impl const fn pick_minus_one{gate:bool}(x:i64,y:i64)->i64 => 33\n",
    "impl const fn pick_minus_one{gate:bool, a:i64}(x:i64,y:i64)->i64 => 44\n",
    "impl const fn pick_minus_one{gate:bool, b:i64}(x:i64,y:i64)->i64 => 55\n",
    "impl const fn pick_minus_one{gate:bool, c:i64}(x:i64,y:i64)->i64 => 66\n",
    "impl const fn pick_minus_one{gate:bool, a:i64, b:i64, c:i64}(x:i64,y:i64)->i64 => 77\n",
);

/// GEN-6: with three shared optional names, required-plus-one witnesses a
/// tie that neither required-only, full-minus-one, nor full can reach.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn required_plus_one_can_witness_a_tie_with_three_optionals() {
    let checked = module(REQUIRED_PLUS_ONE_ONLY);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    for call in ["gate:true,a:1", "gate:true,b:2", "gate:true,c:3"] {
        let checked = module(&format!(
            "{REQUIRED_PLUS_ONE_ONLY}test tied {{ assert pick_plus_one{{{call}}}(1,2,3) == 11 }}"
        ));
        assert_ambiguous(&checked);
        assert_eq!(
            warnings(&checked),
            ["m.hgl:3", "m.hgl:4"],
            "{}",
            checked.report
        );
    }
    for (call, expected) in [
        ("gate:true", 33),
        ("gate:true,a:1,b:2", 44),
        ("gate:true,a:1,c:3", 55),
        ("gate:true,b:2,c:3", 66),
        ("gate:true,a:1,b:2,c:3", 77),
    ] {
        let checked = module(&format!(
            "{REQUIRED_PLUS_ONE_ONLY}test clear {{ assert pick_plus_one{{{call}}}(1,2,3) == {expected} }}"
        ));
        assert!(!checked.rejected, "{}", checked.report);
        assert_eq!(
            warnings(&checked),
            ["m.hgl:3", "m.hgl:4"],
            "{}",
            checked.report
        );
    }
}

/// GEN-6: with three shared optional names, full-minus-one witnesses a tie
/// that neither required-only, required-plus-one, nor full can reach.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn full_minus_one_can_witness_a_tie_with_three_optionals() {
    let checked = module(FULL_MINUS_ONE_ONLY);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    for call in [
        "gate:true,a:1,b:2",
        "gate:true,a:1,c:3",
        "gate:true,b:2,c:3",
    ] {
        let checked = module(&format!(
            "{FULL_MINUS_ONE_ONLY}test tied {{ assert pick_minus_one{{{call}}}(1,2) == 11 }}"
        ));
        assert_ambiguous(&checked);
        assert_eq!(
            warnings(&checked),
            ["m.hgl:3", "m.hgl:4"],
            "{}",
            checked.report
        );
    }
    for (call, expected) in [
        ("gate:true", 33),
        ("gate:true,a:1", 44),
        ("gate:true,b:2", 55),
        ("gate:true,c:3", 66),
        ("gate:true,a:1,b:2,c:3", 77),
    ] {
        let checked = module(&format!(
            "{FULL_MINUS_ONE_ONLY}test clear {{ assert pick_minus_one{{{call}}}(1,2) == {expected} }}"
        ));
        assert!(!checked.rejected, "{}", checked.report);
        assert_eq!(
            warnings(&checked),
            ["m.hgl:3", "m.hgl:4"],
            "{}",
            checked.report
        );
    }
}

const FOUR_OPTIONALS_MIDDLE_ONLY: &str = concat!(
    "operator pick_mid_four<A,B>{gate:bool? = null}(x:A,y:B)->i64\n",
    "impl const fn pick_mid_four<B>{gate:bool, a:i64 = 0, b:i64 = 0, c:i64 = 0, d:i64 = 0}(x:i64,y:B)->i64 => 11\n",
    "impl const fn pick_mid_four<A>{gate:bool, a:i64 = 0, b:i64 = 0, c:i64 = 0, d:i64 = 0}(x:A,y:i64)->i64 => 22\n",
    "impl const fn pick_mid_four{gate:bool, a:i64, b:i64 = 0, c:i64 = 0, d:i64 = 0}(x:i64,y:i64)->i64 => 31\n",
    "impl const fn pick_mid_four{gate:bool, b:i64, c:i64 = 0, d:i64 = 0}(x:i64,y:i64)->i64 => 32\n",
    "impl const fn pick_mid_four{gate:bool, d:i64 = 0}(x:i64,y:i64)->i64 => 33\n",
    "impl const fn pick_mid_four{gate:bool, c:i64}(x:i64,y:i64)->i64 => 34\n",
);

const SIX_OPTIONALS_MIDDLE_ONLY: &str = concat!(
    "operator pick_mid_six<A,B>{gate:bool? = null}(x:A,y:B)->i64\n",
    "impl const fn pick_mid_six<B>{gate:bool, a:i64 = 0, b:i64 = 0, c:i64 = 0, d:i64 = 0, e:i64 = 0, f:i64 = 0}(x:i64,y:B)->i64 => 11\n",
    "impl const fn pick_mid_six<A>{gate:bool, a:i64 = 0, b:i64 = 0, c:i64 = 0, d:i64 = 0, e:i64 = 0, f:i64 = 0}(x:A,y:i64)->i64 => 22\n",
    "impl const fn pick_mid_six{gate:bool, b:i64 = 0, c:i64 = 0, d:i64 = 0, e:i64 = 0, f:i64 = 0}(x:i64,y:i64)->i64 => 31\n",
    "impl const fn pick_mid_six{gate:bool, a:i64, c:i64 = 0, d:i64 = 0, e:i64 = 0, f:i64 = 0}(x:i64,y:i64)->i64 => 32\n",
    "impl const fn pick_mid_six{gate:bool, a:i64, b:i64, d:i64 = 0, e:i64 = 0, f:i64 = 0}(x:i64,y:i64)->i64 => 33\n",
    "impl const fn pick_mid_six{gate:bool, a:i64, b:i64, c:i64, d:i64, e:i64 = 0, f:i64 = 0}(x:i64,y:i64)->i64 => 34\n",
    "impl const fn pick_mid_six{gate:bool, a:i64, b:i64, c:i64, e:i64, f:i64 = 0}(x:i64,y:i64)->i64 => 35\n",
    "impl const fn pick_mid_six{gate:bool, a:i64, b:i64, c:i64, f:i64}(x:i64,y:i64)->i64 => 36\n",
);

/// GEN-6: with four shared optional names, a tie only at `{gate, c, d}`
/// (distance 2 from both required-only and full) still warns, and adding a
/// concrete winner for `{gate, c, d}` clears all warnings.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn subset_two_from_both_endpoints_can_witness_a_tie() {
    let checked = module(FOUR_OPTIONALS_MIDDLE_ONLY);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);

    let checked = module(&format!(
        "{FOUR_OPTIONALS_MIDDLE_ONLY}test tied {{ assert pick_mid_four{{gate:true,c:3,d:4}}(1,2) == 11 }}"
    ));
    assert_ambiguous(&checked);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );

    for (call, expected) in [
        ("gate:true", 33),
        ("gate:true,a:1", 31),
        ("gate:true,b:2", 32),
        ("gate:true,c:3", 34),
        ("gate:true,d:4", 33),
        ("gate:true,a:1,b:2,c:3,d:4", 31),
    ] {
        let checked = module(&format!(
            "{FOUR_OPTIONALS_MIDDLE_ONLY}test clear {{ assert pick_mid_four{{{call}}}(1,2) == {expected} }}"
        ));
        assert!(!checked.rejected, "{}", checked.report);
        assert_eq!(
            warnings(&checked),
            ["m.hgl:3", "m.hgl:4"],
            "{}",
            checked.report
        );
    }

    let covered = format!(
        "{FOUR_OPTIONALS_MIDDLE_ONLY}impl const fn pick_mid_four{{gate:bool, c:i64, d:i64}}(x:i64,y:i64)->i64 => 56\n\
         test clear {{ assert pick_mid_four{{gate:true,c:3,d:4}}(1,2) == 56 }}\n"
    );
    let checked = module(&covered);
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-6: with six shared optional names partitioned by six concrete winners,
/// a tie only at `{gate, a, b, c}` (distance 3 from both endpoints) warns at
/// both tied declarations while preserving all call-site winners.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn subset_three_from_both_endpoints_can_witness_a_tie() {
    let checked = module(SIX_OPTIONALS_MIDDLE_ONLY);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);

    let checked = module(&format!(
        "{SIX_OPTIONALS_MIDDLE_ONLY}test tied {{ assert pick_mid_six{{gate:true,a:1,b:2,c:3}}(1,2) == 11 }}"
    ));
    assert_ambiguous(&checked);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );

    for (call, expected) in [
        ("gate:true", 31),
        ("gate:true,a:1", 32),
        ("gate:true,a:1,b:2", 33),
        ("gate:true,a:1,b:2,c:3,d:4", 34),
        ("gate:true,a:1,b:2,c:3,e:5", 35),
        ("gate:true,a:1,b:2,c:3,f:6", 36),
        ("gate:true,a:1,b:2,c:3,d:4,e:5,f:6", 34),
    ] {
        let checked = module(&format!(
            "{SIX_OPTIONALS_MIDDLE_ONLY}test clear {{ assert pick_mid_six{{{call}}}(1,2) == {expected} }}"
        ));
        assert!(!checked.rejected, "{}", checked.report);
        assert_eq!(
            warnings(&checked),
            ["m.hgl:3", "m.hgl:4"],
            "{}",
            checked.report
        );
    }

    let covered = format!(
        "{SIX_OPTIONALS_MIDDLE_ONLY}impl const fn pick_mid_six{{gate:bool, a:i64, b:i64, c:i64}}(x:i64,y:i64)->i64 => 37\n\
         test clear {{ assert pick_mid_six{{gate:true,a:1,b:2,c:3}}(1,2) == 37 }}\n"
    );
    let checked = module(&covered);
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-6: two blockers tying at the required-only subset must not stop the
/// search from finding a deeper optional subset where another pair ties.
#[test]
fn tied_blockers_do_not_hide_a_deeper_configuration_tie() {
    let definitions = format!(
        "{FOUR_OPTIONALS_MIDDLE_ONLY}impl const fn pick_mid_four{{gate:bool, d:i64 = 0}}(x:i64,y:i64)->i64 => 35\n"
    );
    let checked = module(&definitions);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4", "m.hgl:7", "m.hgl:9"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);
}

const TEN_GENERIC_SLOTS: &str = concat!(
    "operator pick<A,B>(x:A,y:B)->i64\n",
    "impl const fn pick<T>{p00:T = 0, p01:T, p02:T, p03:T, p04:T, p05:T, p06:T, p07:T, p08:T, p09:T}(x:i64,y:T)->i64 => 1\n",
    "impl const fn pick<T>{p00:T = 0, p01:T, p02:T, p03:T, p04:T, p05:T, p06:T, p07:T, p08:T, p09:T}(x:T,y:i64)->i64 => 2\n",
    "impl const fn pick{p00:i64, p01:i64, p02:i64, p03:i64, p04:i64, p05:i64, p06:i64, p07:i64, p08:i64, p09:i64}(x:i64,y:i64)->i64 => 3\n",
);

/// GEN-6: ten bare generic configuration slots where only `p00` is defaulted
/// must warn at both crossed declarations when `T` binds to `i64`, while
/// supplying all ten selects the concrete blocker without ambiguity.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn generic_configuration_slots_preserve_full_minus_one_witness() {
    let checked = module(TEN_GENERIC_SLOTS);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);

    let checked = module(&format!(
        "{TEN_GENERIC_SLOTS}test tied {{ assert pick{{p01:1,p02:1,p03:1,p04:1,p05:1,p06:1,p07:1,p08:1,p09:1}}(1,2) == 1 }}"
    ));
    assert_ambiguous(&checked);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );

    let checked = module(&format!(
        "{TEN_GENERIC_SLOTS}test clear {{ assert pick{{p00:1,p01:1,p02:1,p03:1,p04:1,p05:1,p06:1,p07:1,p08:1,p09:1}}(1,2) == 3 }}"
    ));
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
}

const TEN_DEFAULTED_GENERIC_SLOTS: &str = concat!(
    "operator pick_all_opt<A,B>(x:A,y:B)->i64\n",
    "impl const fn pick_all_opt<T>{p00:T = 0, p01:T = 0, p02:T = 0, p03:T = 0, p04:T = 0, p05:T = 0, p06:T = 0, p07:T = 0, p08:T = 0, p09:T = 0}(x:i64,y:T)->i64 => 1\n",
    "impl const fn pick_all_opt<T>{p00:T = 0, p01:T = 0, p02:T = 0, p03:T = 0, p04:T = 0, p05:T = 0, p06:T = 0, p07:T = 0, p08:T = 0, p09:T = 0}(x:T,y:i64)->i64 => 2\n",
    "impl const fn pick_all_opt{p00:i64, p01:i64 = 0, p02:i64 = 0, p03:i64 = 0, p04:i64 = 0, p05:i64 = 0, p06:i64 = 0, p07:i64 = 0, p08:i64 = 0, p09:i64 = 0}(x:i64,y:i64)->i64 => 10\n",
    "impl const fn pick_all_opt{p02:i64 = 0, p03:i64 = 0, p04:i64 = 0, p05:i64 = 0, p06:i64 = 0, p07:i64 = 0, p08:i64 = 0, p09:i64 = 0}(x:i64,y:i64)->i64 => 11\n",
    "impl const fn pick_all_opt{p01:i64, p03:i64 = 0, p04:i64 = 0, p05:i64 = 0, p06:i64 = 0, p07:i64 = 0, p08:i64 = 0, p09:i64 = 0}(x:i64,y:i64)->i64 => 12\n",
    "impl const fn pick_all_opt{p01:i64, p02:i64, p04:i64 = 0, p05:i64 = 0, p06:i64 = 0, p07:i64 = 0, p08:i64 = 0, p09:i64 = 0}(x:i64,y:i64)->i64 => 13\n",
    "impl const fn pick_all_opt{p01:i64, p02:i64, p03:i64, p05:i64 = 0, p06:i64 = 0, p07:i64 = 0, p08:i64 = 0, p09:i64 = 0}(x:i64,y:i64)->i64 => 14\n",
    "impl const fn pick_all_opt{p01:i64, p02:i64, p03:i64, p04:i64, p06:i64 = 0, p07:i64 = 0, p08:i64 = 0, p09:i64 = 0}(x:i64,y:i64)->i64 => 15\n",
    "impl const fn pick_all_opt{p01:i64, p02:i64, p03:i64, p04:i64, p05:i64, p07:i64 = 0, p08:i64 = 0, p09:i64 = 0}(x:i64,y:i64)->i64 => 16\n",
    "impl const fn pick_all_opt{p01:i64, p02:i64, p03:i64, p04:i64, p05:i64, p06:i64, p08:i64 = 0, p09:i64 = 0}(x:i64,y:i64)->i64 => 17\n",
    "impl const fn pick_all_opt{p01:i64, p02:i64, p03:i64, p04:i64, p05:i64, p06:i64, p07:i64, p09:i64 = 0}(x:i64,y:i64)->i64 => 18\n",
    "impl const fn pick_all_opt{p01:i64, p02:i64, p03:i64, p04:i64, p05:i64, p06:i64, p07:i64, p08:i64}(x:i64,y:i64)->i64 => 19\n",
);

/// GEN-6: even when all ten bare generic configuration slots are genuinely
/// optional (defaulted), boundary subset preservation still finds the unique
/// full-minus-one tie at `{p01..p09}` out of 1024 subsets.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn ten_defaulted_generic_configuration_slots_preserve_full_minus_one_boundary() {
    let checked = module(TEN_DEFAULTED_GENERIC_SLOTS);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
    assert!(!checked.rejected, "{}", checked.report);

    let checked = module(&format!(
        "{TEN_DEFAULTED_GENERIC_SLOTS}test tied {{ assert pick_all_opt{{p01:1,p02:1,p03:1,p04:1,p05:1,p06:1,p07:1,p08:1,p09:1}}(1,2) == 1 }}"
    ));
    assert_ambiguous(&checked);

    let checked = module(&format!(
        "{TEN_DEFAULTED_GENERIC_SLOTS}test clear {{ assert pick_all_opt{{p00:1,p01:1,p02:1,p03:1,p04:1,p05:1,p06:1,p07:1,p08:1,p09:1}}(1,2) == 10 }}"
    ));
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        warnings(&checked),
        ["m.hgl:3", "m.hgl:4"],
        "{}",
        checked.report
    );
}

/// A struct for the pairs below: one candidate takes it first and
/// anything second, and another takes anything first.
const GRADE: &str = "struct Grade {\n    label: str\n}\n";

/// Two `eq_` candidates that tie on a `Grade` beside a `str?`.
const TIED_EQ: &str = "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => true\n\
     impl const fn eq_<T>(lhs: T, rhs: str?) -> bool => false\n";

/// An operator of the module's own whose candidates tie on a `Grade`
/// beside a `str?`, and `describe`, whose candidates each test gives.
const TIED_MARK: &str = "operator marked<A, B>(a: A, b: B) -> bool\n\
     operator describe<T>(value: T) -> bool\n\
     impl const fn marked<T>(a: Grade, b: T) -> bool => true\n\
     impl const fn marked<T>(a: T, b: str?) -> bool => false\n";

/// Whether `checked` rejected with `code`.
fn rejected_with(checked: &Checked, code: &str) -> bool {
    checked.rejected && checked.findings.iter().any(|finding| finding.code == code)
}

/// Whether `checked` rejected a call for want of a candidate.
fn no_candidate(checked: &Checked) -> bool {
    rejected_with(checked, "operator/operator.no_candidate")
}

/// UNIT-8, GEN-6f, GEN-6g: a bare generic parameter stays required
/// when another argument binds its type to a nullable type.
#[test]
fn a_nullable_binding_does_not_make_a_bare_parameter_optional() {
    let operator = "operator choice_tag<A>(xs: A) -> i64\n";
    let narrow = "impl const fn choice_tag<T>(xs: list<T>, extra: T) -> i64 => 1\n";
    let fallback = "impl const fn choice_tag<U>(xs: U) -> i64 => 2\n";
    let call = "const fn use_it(xs: list<i64?>) -> i64 => choice_tag(xs)\n";

    let checked = module(&format!("{operator}{narrow}{fallback}{call}"));
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "use_it"),
        ["choice_tag(U)"],
        "{}",
        checked.report
    );

    let checked = module(&format!("{operator}{narrow}{call}"));
    assert!(no_candidate(&checked), "{}", checked.report);

    let optional = narrow.replace("extra: T", "extra: i64?");
    let checked = module(&format!("{operator}{optional}{call}"));
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "use_it"),
        ["choice_tag(list<T>, i64?)"],
        "{}",
        checked.report
    );
}

/// GEN-5, GEN-16: `ne_`'s `eq_(L, R)` has no one answer where two
/// candidates tie on a nullable argument, so the call has no candidate.
/// The `T?` is not read to find a `T` that one candidate takes alone.
#[test]
fn a_requirement_tied_on_a_nullable_argument_has_no_answer() {
    let tied = module(&format!(
        "{GRADE}{TIED_EQ}\
         const fn complement(lhs: Grade, rhs: str?) -> bool => ne_(lhs, rhs)\n\
         test t {{\n    assert complement(Grade(label: \"a\"), \"b\")\n}}\n"
    ));
    assert!(no_candidate(&tied), "{}", tied.report);

    // The nullable on the other side of the pair.
    let crossed = module(&format!(
        "{GRADE}impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
         impl const fn eq_<T>(lhs: str?, rhs: T) -> bool => false\n\
         const fn complement(lhs: str?, rhs: Grade) -> bool => ne_(lhs, rhs)\n"
    ));
    assert!(no_candidate(&crossed), "{}", crossed.report);
}

/// GEN-5, GEN-16: with one candidate the requirement has its answer,
/// the nullable whole or as the `str` it holds.
#[test]
fn a_requirement_one_candidate_answers_on_a_nullable_argument_holds() {
    for rhs in ["str?", "str"] {
        let checked = module(&format!(
            "{GRADE}impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => true\n\
             const fn complement(lhs: Grade, rhs: {rhs}) -> bool => ne_(lhs, rhs)\n"
        ));
        assert!(!checked.rejected, "{}", checked.report);
    }
}

/// GEN-5, GEN-16: a tie with no nullable in it gives no answer either.
#[test]
fn a_requirement_tied_on_a_required_argument_has_no_answer() {
    let checked = module(&format!(
        "{GRADE}impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => true\n\
         impl const fn eq_<T>(lhs: T, rhs: i64) -> bool => false\n\
         const fn complement(lhs: Grade, rhs: i64) -> bool => ne_(lhs, rhs)\n"
    ));
    assert!(no_candidate(&checked), "{}", checked.report);
}

/// GEN-5: the tied pair is ambiguous called by name and as `==`; `!=`
/// asks it as a requirement and has no candidate (GEN-16).
#[test]
fn a_nullable_tie_is_reported_by_name_and_by_symbol() {
    for body in ["eq_(lhs, rhs)", "lhs == rhs"] {
        let checked = module(&format!(
            "{GRADE}{TIED_EQ}const fn same(lhs: Grade, rhs: str?) -> bool => {body}\n"
        ));
        assert!(
            rejected_with(&checked, "operator/operator.ambiguous"),
            "{body}: {}",
            checked.report
        );
    }
    let differs = module(&format!(
        "{GRADE}{TIED_EQ}const fn differs(lhs: Grade, rhs: str?) -> bool => lhs != rhs\n"
    ));
    assert!(no_candidate(&differs), "{}", differs.report);
}

/// GEN-5, GEN-16: each candidate is judged on its own. One whose
/// requirement ties on the `str?` is left out, and another is still
/// admitted by reading it.
#[test]
fn a_nullable_tie_in_one_candidate_leaves_another_its_read() {
    let checked = module(&format!(
        "{GRADE}{TIED_MARK}\
         impl const fn describe<T>(value: T) -> bool requires marked(Grade, T) => false\n\
         impl const fn describe<T>(value: T) -> bool requires T == str => true\n\
         const fn use_it(value: str?) -> bool => describe(value)\n"
    ));
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-5, ERR-12: where a condition rules out the `str?` without the
/// tied requirement, the candidate still reads it.
#[test]
fn a_nullable_tie_leaves_a_read_the_condition_calls_for() {
    let checked = module(&format!(
        "{GRADE}{TIED_MARK}\
         impl const fn describe<T>(value: T) -> bool requires marked(Grade, T) && T == str => true\n\
         const fn use_it(value: str?) -> bool => describe(value)\n"
    ));
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-5, GEN-16: two candidates that ask the same tied requirement are
/// both left out, though the second reads the first's kept answer.
#[test]
fn a_nullable_tie_holds_for_each_candidate_that_asks_it() {
    let checked = module(&format!(
        "{GRADE}{TIED_MARK}\
         impl const fn describe<T>(value: T) -> bool requires marked(Grade, T) => false\n\
         impl const fn describe<T>(value: T) -> bool requires marked(Grade, T) && T != i64 => true\n\
         const fn use_it(value: str?) -> bool => describe(value)\n"
    ));
    assert!(no_candidate(&checked), "{}", checked.report);
}

/// GEN-5, GEN-16: a requirement with no candidate because of a tie below
/// it has no answer for the same reason.
#[test]
fn a_nullable_tie_below_a_requirement_is_not_read_past() {
    let checked = module(&format!(
        "{GRADE}{TIED_MARK}\
         operator via<T>(value: T) -> bool\n\
         impl const fn via<T>(value: T) -> bool requires marked(Grade, T) => true\n\
         impl const fn describe<T>(value: T) -> bool requires via(T) => false\n\
         const fn use_it(value: str?) -> bool => describe(value)\n"
    ));
    assert!(no_candidate(&checked), "{}", checked.report);
}

/// Two `marked` candidates that tie on a `Grade` beside a `str?`, for the
/// tests that declare a `describe` of their own.
const TIED_PAIR: &str = "operator marked<A, B>(a: A, b: B) -> bool\n\
     impl const fn marked<T>(a: Grade, b: T) -> bool => true\n\
     impl const fn marked<T>(a: T, b: str?) -> bool => false\n";

/// GEN-5, GEN-16, ERR-15: the requirement ties with the result whole, on
/// a `str?` that is whole throughout. Reading the result is no way round
/// the tie, and the requirement of what is read has one answer.
#[test]
fn a_nullable_tie_leaves_the_read_of_another_operand() {
    let checked = module(&format!(
        "{GRADE}operator marked<A, R, B>(a: A, r: R, b: B) -> bool\n\
         impl const fn marked<T>(a: Grade, r: result<i64, error>, b: T) -> bool => true\n\
         impl const fn marked<T>(a: T, r: result<i64, error>, b: str?) -> bool => false\n\
         impl const fn marked<T>(a: Grade, r: i64, b: T) -> bool => true\n\
         operator describe<R, T>(value: R, fixed: T) -> i64\n\
         impl const fn describe<R>(value: R, fixed: str?) -> i64\n    \
             requires marked(Grade, R, str?) => 31\n\
         const fn use_it(value: result<i64, error>, fixed: str?) -> i64 => \
         describe(value, fixed)\n"
    ));
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-5, GEN-15: a disjunct that needs the read still has it, beside
/// one that ties on an operand the read does not touch. The control
/// states that disjunct alone.
#[test]
fn a_nullable_tie_leaves_a_disjunct_its_read() {
    for condition in ["marked(Grade, str?) || fallback(T)", "fallback(T)"] {
        let checked = module(&format!(
            "{GRADE}{TIED_PAIR}\
             operator fallback<T>(value: T) -> bool\n\
             impl const fn fallback(value: i64) -> bool => true\n\
             operator describe<T>(value: T) -> i64\n\
             impl const fn describe<T>(value: T) -> i64 requires {condition} => 31\n\
             const fn use_it(value: i64?) -> i64 => describe(value)\n"
        ));
        assert!(!checked.rejected, "{condition}: {}", checked.report);
    }
}

/// GEN-3, GEN-5, ERR-12: `A == B` rules out a `str?` beside a `str` with
/// no requirement answered, so the read it calls for is taken and the
/// tied requirement is asked of the `str`. The control states the
/// equality alone.
#[test]
fn a_nullable_tie_leaves_a_read_that_an_equality_calls_for() {
    for condition in ["marked(Grade, A) && A == B", "A == B"] {
        let checked = module(&format!(
            "{GRADE}{TIED_PAIR}\
             operator describe<A, B>(left: A, right: B) -> i64\n\
             impl const fn describe<A, B>(left: A, right: B) -> i64 requires {condition} => 31\n\
             const fn use_it(right: str, left: str?) -> i64 => describe(left, right)\n"
        ));
        assert!(!checked.rejected, "{condition}: {}", checked.report);
    }
}

/// GEN-5, GEN-16: an equality that holds of the two `str?` whole calls
/// for no read, so neither tied requirement is answered by reading both.
#[test]
fn a_nullable_tie_holds_where_an_equality_takes_both_whole() {
    let checked = module(&format!(
        "{GRADE}{TIED_PAIR}\
         operator describe<A, B>(left: A, right: B) -> i64\n\
         impl const fn describe<A, B>(left: A, right: B) -> i64\n    \
             requires marked(Grade, A) && marked(Grade, B) && A == B => 31\n\
         const fn use_it(left: str?, right: str?) -> i64 => describe(left, right)\n"
    ));
    assert!(no_candidate(&checked), "{}", checked.report);
}

/// GEN-5, GEN-16: a condition that calls for the read of another binding
/// calls for none of the tied one.
#[test]
fn a_nullable_tie_holds_beside_a_read_of_another_binding() {
    let checked = module(&format!(
        "{GRADE}{TIED_PAIR}\
         operator describe<A, B>(left: A, right: B) -> i64\n\
         impl const fn describe<A, B>(left: A, right: B) -> i64\n    \
             requires marked(Grade, A) && B == i64 => 31\n\
         const fn use_it(left: str?, right: i64?) -> i64 => describe(left, right)\n"
    ));
    assert!(no_candidate(&checked), "{}", checked.report);
}

/// GEN-5, GEN-16, ERR-12: a tie below a requirement whose operand holds
/// the `str?`, as `list<str?>` does, is not escaped by reading it. The
/// control gives a `str`.
#[test]
fn a_nullable_tie_below_a_composite_operand_is_not_read_past() {
    for (value, tied) in [("str?", true), ("str", false)] {
        let checked = module(&format!(
            "{GRADE}{TIED_PAIR}\
             operator via<T>(value: list<T>) -> bool\n\
             impl const fn via<T>(value: list<T>) -> bool requires marked(Grade, T) => true\n\
             operator describe<T>(value: T) -> i64\n\
             impl const fn describe<T>(value: T) -> i64 requires via(list<T>) => 31\n\
             const fn use_it(value: {value}) -> i64 => describe(value)\n"
        ));
        if tied {
            assert!(no_candidate(&checked), "{}", checked.report);
        } else {
            assert!(!checked.rejected, "{}", checked.report);
        }
    }
}

/// GEN-5, GEN-16, ERR-12: the same where the candidates tie on the
/// composite operand itself.
#[test]
fn a_nullable_tie_on_a_composite_operand_is_not_read_past() {
    for (value, tied) in [("str?", true), ("str", false)] {
        let checked = module(&format!(
            "{GRADE}operator marked<A, B>(a: A, b: B) -> bool\n\
             impl const fn marked<T>(a: Grade, b: T) -> bool => true\n\
             impl const fn marked<T>(a: T, b: list<str?>) -> bool => false\n\
             operator describe<T>(value: T) -> i64\n\
             impl const fn describe<T>(value: T) -> i64 requires marked(Grade, list<T>) => 31\n\
             const fn use_it(value: {value}) -> i64 => describe(value)\n"
        ));
        if tied {
            assert!(no_candidate(&checked), "{}", checked.report);
        } else {
            assert!(!checked.rejected, "{}", checked.report);
        }
    }
}

/// GEN-3, GEN-5, GEN-16: `C == D` calls for the read of `C` alone, which
/// leaves `A` and `B` whole and the requirement of `A` tied. The control
/// states the two equalities alone.
#[test]
fn a_nullable_tie_holds_beside_a_relation_of_other_bindings() {
    for (requirement, tied) in [("marked(Grade, A) && ", true), ("", false)] {
        let checked = module(&format!(
            "{GRADE}{TIED_PAIR}\
             operator describe<A, B, C, D>(a: A, b: B, c: C, d: D) -> i64\n\
             impl const fn describe<A, B, C, D>(a: A, b: B, c: C, d: D) -> i64\n    \
                 requires {requirement}A == B && C == D => 31\n\
             const fn use_it(d: i64, a: str?, b: str?, c: i64?) -> i64 => describe(a, b, c, d)\n"
        ));
        if tied {
            assert!(no_candidate(&checked), "{}", checked.report);
        } else {
            assert!(!checked.rejected, "{}", checked.report);
        }
    }
}

/// GEN-3, GEN-5, GEN-16: the requirement names `A` and `B`. `A == D` calls
/// for the read of `A`, and `B` can stay whole, so the requirement is
/// asked of the `str` and the `i64?`. With no `A == D` nothing calls for
/// that read and the tie stays; with no requirement there is none.
#[test]
fn a_nullable_tie_takes_the_read_of_one_of_its_bindings() {
    for (condition, tied) in [
        ("marked(Grade, B, A) && A == D && B == i64?", false),
        ("marked(Grade, B, A) && A == D && B == i64", false),
        ("marked(Grade, B, A) && B == i64?", true),
        ("A == D && B == i64?", false),
    ] {
        let checked = module(&format!(
            "{GRADE}operator marked<X, Y, Z>(x: X, z: Z, y: Y) -> bool\n\
             impl const fn marked<Y, Z>(x: Grade, z: Z, y: Y) -> bool => true\n\
             impl const fn marked<X, Z>(x: X, z: Z, y: str?) -> bool => false\n\
             operator describe<A, B, D>(a: A, b: B, d: D) -> i64\n\
             impl const fn describe<A, B, D>(a: A, b: B, d: D) -> i64 requires {condition} => 31\n\
             const fn use_it(d: str, a: str?, b: i64?) -> i64 => describe(a, b, d)\n"
        ));
        if tied {
            assert!(no_candidate(&checked), "{condition}: {}", checked.report);
        } else {
            assert!(!checked.rejected, "{condition}: {}", checked.report);
        }
    }
}

/// GEN-3, GEN-5, GEN-16: the same where the two bindings are parts of one
/// operand.
#[test]
fn a_nullable_tie_takes_the_read_of_one_part_of_an_operand() {
    for (relation, tied) in [("A == D && ", false), ("", true)] {
        let checked = module(&format!(
            "{GRADE}operator marked<X, Y>(x: X, y: Y) -> bool\n\
             impl const fn marked<T>(x: Grade, y: T) -> bool => true\n\
             impl const fn marked<T>(x: T, y: tuple<str?, i64?>) -> bool => false\n\
             operator describe<A, B, D>(a: A, b: B, d: D) -> i64\n\
             impl const fn describe<A, B, D>(a: A, b: B, d: D) -> i64\n    \
                 requires marked(Grade, tuple<A, B>) && {relation}B == i64? => 31\n\
             const fn use_it(d: str, a: str?, b: i64?) -> i64 => describe(a, b, d)\n"
        ));
        if tied {
            assert!(no_candidate(&checked), "{}", checked.report);
        } else {
            assert!(!checked.rejected, "{}", checked.report);
        }
    }
}

/// GEN-3, GEN-5: `A == D` calls for the read of `A` however many other
/// `T?` bindings the condition names. With `D == D` in its place nothing
/// calls for it, and the tie stays.
#[test]
fn a_nullable_tie_takes_a_read_called_for_beside_many_bindings() {
    for (relation, tied) in [("A == D", false), ("D == D", true)] {
        // More other bindings than could be tried in every combination
        // within the search's bound.
        let others = 0..20;
        let join = |each: &dyn Fn(usize) -> String| others.clone().map(each).collect::<String>();
        let generics = join(&|i| format!(", B{i}"));
        let parameters = join(&|i| format!(", b{i}: B{i}"));
        let conditions = join(&|i| format!(" && B{i} == B{i}"));
        let given = join(&|i| format!(", b{i}: i64?"));
        let passed = join(&|i| format!(", b{i}"));
        let checked = module(&format!(
            "{GRADE}{TIED_PAIR}\
             operator describe<A, D{generics}>(a: A, d: D{parameters}) -> i64\n\
             impl const fn describe<A, D{generics}>(a: A, d: D{parameters}) -> i64\n    \
                 requires marked(Grade, A) && {relation}{conditions} => 31\n\
             const fn use_it(d: str, a: str?{given}) -> i64 => describe(a, d{passed})\n"
        ));
        if tied {
            assert!(no_candidate(&checked), "{}", checked.report);
        } else {
            assert!(!checked.rejected, "{}", checked.report);
        }
    }
}

/// GEN-3, GEN-5, GEN-16: `A == D` calls for the read of `A`, and the tie
/// holds against that of `B`. The held operand is compared as the solver
/// asks it, so `strip_null(C)` of a `bool` is that `bool`, as `C` is. The
/// control gives a `B` that is no `T?`. `fallback(B)`, which no `i64?`
/// meets, calls for the read of `B` too, so no tie refuses it (#1832).
#[test]
fn a_nullable_tie_holds_in_an_operand_written_with_strip_null() {
    for third in ["strip_null(C)", "C"] {
        for (parameters, called_for, tied) in [
            ("d: str, c: bool, a: str?, b: i64?", "", true),
            ("d: str, c: bool, b: i64, a: str?", "", false),
            (
                "d: str, c: bool, a: str?, b: i64?",
                " && fallback(B)",
                false,
            ),
        ] {
            let checked = module(&format!(
                "{GRADE}operator marked<X, Y>(x: X, y: Y) -> bool\n\
                 impl const fn marked<T>(x: Grade, y: T) -> bool => true\n\
                 impl const fn marked<X, T>(x: X, y: tuple<T, i64?, bool>) -> bool => false\n\
                 operator fallback<T>(value: T) -> bool\n\
                 impl const fn fallback(value: i64) -> bool => true\n\
                 operator describe<A, B, C, D>(a: A, b: B, c: C, d: D) -> i64\n\
                 impl const fn describe<A, B, C, D>(a: A, b: B, c: C, d: D) -> i64\n    \
                     requires marked(Grade, tuple<A, B, {third}>) && A == D{called_for} => 31\n\
                 const fn use_it({parameters}) -> i64 => describe(a, b, c, d)\n"
            ));
            if tied {
                assert!(no_candidate(&checked), "{third}: {}", checked.report);
            } else {
                assert!(!checked.rejected, "{third}: {}", checked.report);
            }
        }
    }
}

/// GEN-3, GEN-16: a candidate's requirement is asked of the resolved
/// types while the candidate is admitted, so `strip_null(C)` of a `bool`
/// ties where `C` does.
#[test]
fn a_requirement_operand_written_with_strip_null_is_asked_resolved() {
    for second in ["strip_null(C)", "C"] {
        let checked = module(&format!(
            "{GRADE}operator marked<X, Y>(x: X, y: Y) -> bool\n\
             impl const fn marked<T>(x: Grade, y: T) -> bool => true\n\
             impl const fn marked<X, T>(x: X, y: tuple<T, bool>) -> bool => false\n\
             operator describe<A, C>(a: A, c: C) -> i64\n\
             impl const fn describe<A, C>(a: A, c: C) -> i64\n    \
                 requires marked(Grade, tuple<A, {second}>) => 31\n\
             const fn use_it(c: bool, a: str) -> i64 => describe(a, c)\n"
        ));
        assert!(no_candidate(&checked), "{second}: {}", checked.report);
    }
}

/// GEN-3, GEN-7: a stated requirement is evidence for a query of the
/// same resolved types, whichever of the two is written with
/// `strip_null`.
#[test]
fn a_stated_requirement_and_a_query_of_it_are_compared_resolved() {
    let spellings = ["bool", "strip_null(bool?)"];
    for stated in spellings {
        for queried in spellings {
            for call in ["", "const fn use_it(x: str) -> i64 => relay(x)\n"] {
                let checked = module(&format!(
                    "{GRADE}operator marked<X, Y>(x: X, y: Y) -> bool\n\
                     impl const fn marked(x: str, y: bool) -> bool => true\n\
                     operator select_value<T>(x: T) -> i64\n\
                     impl const fn select_value<T>(x: T) -> i64\n    \
                         requires marked(T, {queried}) -> bool => 31\n\
                     const fn relay<U>(x: U) -> i64\n    \
                         requires marked(U, {stated}) -> bool => select_value(x)\n{call}"
                ));
                assert!(
                    !checked.rejected,
                    "{stated} / {queried} / {call}: {}",
                    checked.report
                );
            }
        }
    }
}

/// GEN-3, GEN-7: the same of an arrow.
#[test]
fn a_stated_arrow_and_a_query_of_it_are_compared_resolved() {
    let spellings = ["bool", "strip_null(bool?)"];
    for stated in spellings {
        for queried in spellings {
            let checked = module(&format!(
                "{GRADE}operator marked<X, Y>(x: X) -> Y\n\
                 impl const fn marked(x: str) -> bool => true\n\
                 operator select_value<T>(x: T) -> i64\n\
                 impl const fn select_value<T>(x: T) -> i64\n    \
                     requires marked(T) -> {queried} => 31\n\
                 const fn relay<U>(x: U) -> i64\n    \
                     requires marked(U) -> {stated} => select_value(x)\n\
                 const fn use_it(x: str) -> i64 => relay(x)\n"
            ));
            assert!(
                !checked.rejected,
                "{stated} / {queried}: {}",
                checked.report
            );
        }
    }
}

/// GEN-3, GEN-7: a part that resolves is compared resolved beside a
/// `strip_null` of a generic parameter, which stays as written.
#[test]
fn a_stated_requirement_resolves_beside_an_unresolved_strip_null() {
    let spellings = ["bool", "strip_null(bool?)"];
    for stated in spellings {
        for queried in spellings {
            let checked = module(&format!(
                "{GRADE}operator marked<X, Y>(x: X, y: Y) -> bool\n\
                 impl const fn marked<X>(x: X, y: tuple<str, bool>) -> bool => true\n\
                 operator select_value<T>(x: T) -> i64\n\
                 impl const fn select_value<T>(x: T) -> i64\n    \
                     requires marked(T, tuple<strip_null(T), {queried}>) => 31\n\
                 const fn relay<U>(x: U) -> i64\n    \
                     requires marked(U, tuple<strip_null(U), {stated}>) => select_value(x)\n"
            ));
            assert!(
                !checked.rejected,
                "{stated} / {queried}: {}",
                checked.report
            );
        }
    }
}

/// GEN-3, GEN-7: a `strip_null` of the candidate's own binding is asked
/// with the binding in place, and a statement of another type is no
/// evidence for it.
#[test]
fn a_query_with_strip_null_of_a_binding_takes_only_its_resolved_evidence() {
    for (stated, admitted) in [
        ("bool", true),
        ("strip_null(bool?)", true),
        ("i64", false),
        ("strip_null(i64?)", false),
    ] {
        let checked = module(&format!(
            "{GRADE}operator marked<X, Y>(x: X, y: Y) -> bool\n\
             impl const fn marked(x: str, y: bool) -> bool => true\n\
             impl const fn marked(x: str, y: i64) -> bool => true\n\
             operator select_value<T, C>(x: T, c: C) -> i64\n\
             impl const fn select_value<T, C>(x: T, c: C) -> i64\n    \
                 requires marked(T, strip_null(C)) -> bool => 31\n\
             const fn relay<U>(x: U, c: bool) -> i64\n    \
                 requires marked(U, {stated}) -> bool => select_value(x, c)\n"
        ));
        if admitted {
            assert!(!checked.rejected, "{stated}: {}", checked.report);
        } else {
            assert!(no_candidate(&checked), "{stated}: {}", checked.report);
        }
    }
}

/// `describe` of an `A` and a `D` with the condition and parameters
/// given, over [`TIED_PAIR`] and a `fallback` that takes only an `i64`.
fn describe_requiring(condition: &str, parameters: &str) -> Checked {
    module(&format!(
        "{GRADE}{TIED_PAIR}\
         operator fallback<T>(x: T) -> bool\n\
         impl const fn fallback(x: i64) -> bool => true\n\
         operator describe<A, D>(a: A, d: D) -> i64\n\
         impl const fn describe<A, D>(a: A, d: D) -> i64 requires {condition} => 31\n\
         const fn use_it({parameters}) -> i64 => describe(a, d)\n"
    ))
}

/// GEN-5, GEN-15, GEN-16: a requirement that the condition comes to only
/// once another operand is read is still asked with its own operand
/// whole, in either order of the conjuncts.
#[test]
fn a_nullable_tie_holds_behind_a_requirement_that_needs_another_read() {
    for condition in [
        "marked(Grade, A)",
        "fallback(D) && marked(Grade, A)",
        "marked(Grade, A) && fallback(D)",
    ] {
        let checked = describe_requiring(condition, "d: i64?, a: str?");
        assert!(no_candidate(&checked), "{condition}: {}", checked.report);
    }
    let control = describe_requiring("fallback(D)", "d: i64?, a: str?");
    assert!(!control.rejected, "{}", control.report);
}

/// GEN-5, GEN-15, GEN-16: two negations leave the requirement positive.
#[test]
fn a_nullable_tie_holds_under_a_double_negation() {
    for (value, tied) in [("str?", true), ("str", false)] {
        let checked = describe_requiring("!(!marked(Grade, A))", &format!("d: str, a: {value}"));
        if tied {
            assert!(no_candidate(&checked), "{}", checked.report);
        } else {
            assert!(!checked.rejected, "{}", checked.report);
        }
    }
    let negated = describe_requiring("!marked(Grade, A)", "d: str, a: str?");
    assert!(!negated.rejected, "{}", negated.report);
}

/// GEN-5, ERR-15: a result read in the same operand does not hide the
/// read of the tied `str?`.
#[test]
fn a_nullable_tie_holds_beside_a_result_read_in_its_operand() {
    for (value, tied) in [("str?", true), ("str", false)] {
        let checked = module(&format!(
            "{GRADE}operator marked<A, B>(a: A, b: B) -> bool\n\
             impl const fn marked<T>(a: Grade, b: T) -> bool => true\n\
             impl const fn marked<T, U>(a: T, b: tuple<str?, U>) -> bool => false\n\
             operator describe<A, D>(a: A, d: D) -> i64\n\
             impl const fn describe<A, D>(a: A, d: D) -> i64\n    \
                 requires marked(Grade, tuple<A, D>) => 31\n\
             const fn use_it(d: result<i64, error>, a: {value}) -> i64 => describe(a, d)\n"
        ));
        if tied {
            assert!(no_candidate(&checked), "{}", checked.report);
        } else {
            assert!(!checked.rejected, "{}", checked.report);
        }
    }
}

/// GEN-5, ERR-12, ERR-15: another binding can satisfy a disjunction by
/// being read through its result to the required value, which leaves
/// the tied binding no read that the condition calls for.
#[test]
fn a_nullable_tie_holds_where_a_result_reads_to_its_required_value() {
    for (condition, result) in [
        (
            "marked(Grade, A) && (A == str || D == i64) && fallback(D)",
            "result<i64?, error>",
        ),
        ("marked(Grade, A) && fallback(D)", "result<i64?, error>"),
        (
            "marked(Grade, A) && (A == str || D == i64) && fallback(D)",
            "result<i64, error>",
        ),
    ] {
        let checked = describe_requiring(condition, &format!("d: {result}, a: str?"));
        assert!(
            no_candidate(&checked),
            "{condition}, {result}: {}",
            checked.report
        );
    }
}

/// GEN-5, GEN-16: a tie below a requirement, on a `str?` that the
/// candidate there writes itself, is no tie on the requirement's operand.
#[test]
fn a_fixed_nullable_tie_below_a_requirement_leaves_the_operand_its_read() {
    for via in [
        "impl const fn via<T>(arg: T) -> bool requires marked(Grade, str?) || fallback(T) => true\n",
        "impl const fn via<T>(arg: T) -> bool requires marked(Grade, str?) => true\n\
         impl const fn via(arg: i64) -> bool => true\n",
    ] {
        let checked = module(&format!(
            "{GRADE}{TIED_PAIR}\
             operator fallback<T>(x: T) -> bool\n\
             impl const fn fallback(x: i64) -> bool => true\n\
             operator via<T>(arg: T) -> bool\n{via}\
             operator describe<A, D>(a: A, d: D) -> i64\n\
             impl const fn describe<A, D>(a: A, d: D) -> i64 requires via(D) => 31\n\
             const fn use_it(a: str, d: i64?) -> i64 => describe(a, d)\n"
        ));
        assert!(!checked.rejected, "{via}: {}", checked.report);
    }
}

/// GEN-4, GEN-5: the operator's and the candidate's conditions are one
/// proof. `A == D` calls for the read of `A` wherever either writes it.
#[test]
fn a_nullable_tie_in_a_public_requirement_takes_a_read_called_for() {
    for (public, candidate, tied) in [
        ("marked(Grade, A) && A == D", "A != i64", false),
        ("A == D && marked(Grade, A)", "A != i64", false),
        ("marked(Grade, A)", "A == D", false),
        ("A == D", "marked(Grade, A)", false),
        ("marked(Grade, A)", "A != i64", true),
        ("A != i64", "marked(Grade, A)", true),
    ] {
        let checked = module(&format!(
            "{GRADE}{TIED_PAIR}\
             operator describe<A, D>(a: A, d: D) -> i64 requires {public}\n\
             impl const fn describe<A, D>(a: A, d: D) -> i64 requires {candidate} => 31\n\
             const fn use_it(d: str, a: str?) -> i64 => describe(a, d)\n"
        ));
        if tied {
            assert!(
                no_candidate(&checked),
                "{public} / {candidate}: {}",
                checked.report
            );
        } else {
            assert!(
                !checked.rejected,
                "{public} / {candidate}: {}",
                checked.report
            );
        }
    }
}

/// GEN-5, GEN-13: an option the call gives takes part in the proof.
#[test]
fn a_nullable_tie_respects_an_option_of_the_call() {
    for (condition, flag, tied) in [
        ("marked(Grade, A) && (A == D || flag)", "false", false),
        ("(A == D || flag) && marked(Grade, A)", "false", false),
        ("marked(Grade, A) && (A == D || flag)", "true", true),
    ] {
        let checked = module(&format!(
            "{GRADE}{TIED_PAIR}\
             operator describe<A, D, const flag: bool>(a: A, d: D) -> i64\n\
             impl const fn describe<A, D, const flag: bool>(a: A, d: D) -> i64\n    \
                 requires {condition} => 31\n\
             const fn use_it(d: str, a: str?) -> i64 => describe{{flag: {flag}}}(a, d)\n"
        ));
        if tied {
            assert!(
                no_candidate(&checked),
                "{condition}, {flag}: {}",
                checked.report
            );
        } else {
            assert!(!checked.rejected, "{condition}, {flag}: {}", checked.report);
        }
    }
}

/// GEN-5, GEN-10: a quantifier over the fields of `Grade` calls for the
/// read of `A` as the equality with its one field type does.
#[test]
fn a_nullable_tie_takes_a_read_that_a_quantifier_calls_for() {
    for (condition, tied) in [
        (
            "marked(Grade, A) && each F in field_types(Grade) { A == F }",
            false,
        ),
        (
            "each F in field_types(Grade) { A == F } && marked(Grade, A)",
            false,
        ),
        (
            "each F in field_types(Grade) { marked(Grade, A) && A == F }",
            false,
        ),
        ("each F in field_types(Grade) { A == F }", false),
        (
            "marked(Grade, A) && each F in field_types(Grade) { F == str }",
            true,
        ),
    ] {
        let checked = describe_requiring(condition, "d: str, a: str?");
        if tied {
            assert!(no_candidate(&checked), "{condition}: {}", checked.report);
        } else {
            assert!(!checked.rejected, "{condition}: {}", checked.report);
        }
    }
}

/// GEN-3, GEN-5: alternatives that are false however their bindings are
/// read change nothing, however many there are.
#[test]
fn a_nullable_tie_takes_a_read_called_for_beside_false_alternatives() {
    for count in [15, 16, 20] {
        for (relation, tied) in [("A == D", false), ("D == D", true)] {
            let join = |each: &dyn Fn(usize) -> String| (0..count).map(each).collect::<String>();
            let generics = join(&|i| format!(", B{i}"));
            let parameters = join(&|i| format!(", b{i}: B{i}"));
            let alternatives = join(&|i| format!(" || B{i} != B{i}"));
            let given = join(&|i| format!(", b{i}: i64?"));
            let passed = join(&|i| format!(", b{i}"));
            let checked = module(&format!(
                "{GRADE}{TIED_PAIR}\
                 operator describe<A, D{generics}>(a: A, d: D{parameters}) -> i64\n\
                 impl const fn describe<A, D{generics}>(a: A, d: D{parameters}) -> i64\n    \
                     requires marked(Grade, A) && ({relation}{alternatives}) => 31\n\
                 const fn use_it(d: str, a: str?{given}) -> i64 => describe(a, d{passed})\n"
            ));
            if tied {
                assert!(no_candidate(&checked), "{count}: {}", checked.report);
            } else {
                assert!(!checked.rejected, "{count}: {}", checked.report);
            }
        }
    }
}

/// GEN-5, GEN-16: a tie is on the operands a requirement supplies. A
/// parameter that only its result arrow names takes its read, at a call
/// and below a requirement. With the parameter as the operand, the tie
/// holds.
#[test]
fn a_result_arrow_is_no_tied_operand() {
    for (condition, value, tied) in [
        ("marked(Grade, str?) -> A", "str?", false),
        ("marked(Grade, str?) -> A", "str", false),
        ("marked(Grade, i64) -> A", "str?", false),
        ("via(A)", "str?", false),
        ("marked(Grade, A) -> str?", "str?", true),
    ] {
        let checked = module(&format!(
            "{GRADE}operator marked<X, Y, R>(a: X, b: Y) -> R\n\
             impl const fn marked<T>(a: Grade, b: T) -> str? => \"left\"\n\
             impl const fn marked<T>(a: T, b: str?) -> str? => null\n\
             impl const fn marked<T>(a: Grade, b: T) -> str => \"plain\"\n\
             operator via<T>(arg: T) -> bool\n\
             impl const fn via<T>(arg: T) -> bool requires marked(Grade, str?) -> T => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires {condition} => 31\n\
             const fn use_it(a: {value}) -> i64 => describe(a)\n"
        ));
        if tied {
            assert!(no_candidate(&checked), "{condition}: {}", checked.report);
        } else {
            assert!(
                !checked.rejected,
                "{condition}, {value}: {}",
                checked.report
            );
        }
    }
}

/// GEN-5: the search for a reading is bounded in the branches it tries,
/// also where each part of the condition has been told before. Each
/// tautology written twice is a parameter two parts name, to be decided
/// in turn beside a contradiction; written once, it is not.
#[test]
fn a_search_for_a_tied_reading_is_bounded_in_its_branches() {
    for (times, limited) in [(1, false), (2, true)] {
        let join = |each: &dyn Fn(usize) -> String| (0..20).map(each).collect::<String>();
        let generics = join(&|i| format!(", B{i}"));
        let parameters = join(&|i| format!(", b{i}: B{i}"));
        let tautologies = join(&|i| format!(" && B{i} == B{i}").repeat(times));
        let given = join(&|i| format!(", b{i}: i64?"));
        let passed = join(&|i| format!(", b{i}"));
        let signature =
            format!("describe<A, D, X, Y{generics}>(a: A, d: D, x: X, y: Y{parameters}) -> i64");
        let checked = module(&format!(
            "{GRADE}{TIED_PAIR}\
             operator {signature}\n\
             impl const fn {signature}\n    \
                 requires marked(Grade, A) && (A == D || (X == Y && X != Y{tautologies})) => 31\n\
             const fn use_it(d: str, a: str?, x: i64?, y: i64?{given}) -> i64 => \
             describe(a, d, x, y{passed})\n"
        ));
        if limited {
            assert!(
                rejected_with(&checked, "type/reading.limit") && !no_candidate(&checked),
                "{}",
                checked.report
            );
        } else {
            assert!(!checked.rejected, "{}", checked.report);
        }
    }
}

/// GEN-3, GEN-5, GEN-16: a tie is on an operand as it is supplied.
/// `strip_null(A)` is the same `str` whether `A` is read or not, so it
/// takes its read as a written `str` does. An operand that is `A` itself
/// holds the tie.
#[test]
fn a_nullable_tie_is_on_the_operand_as_supplied() {
    for (condition, tied) in [
        ("marked(Grade, strip_null(A), str?) -> A", false),
        ("marked(Grade, str, str?) -> A", false),
        ("marked(Grade, strip_null(A), A) -> str?", true),
    ] {
        let checked = module(&format!(
            "{GRADE}operator marked<X, Y, Z, R>(a: X, c: Z, b: Y) -> R\n\
             impl const fn marked<T>(a: Grade, c: str, b: T) -> str? => \"left\"\n\
             impl const fn marked<T>(a: T, c: str, b: str?) -> str? => null\n\
             impl const fn marked<T>(a: Grade, c: str, b: T) -> str => \"plain\"\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires {condition} => 31\n\
             const fn use_it(a: str?) -> i64 => describe(a)\n"
        ));
        if tied {
            assert!(no_candidate(&checked), "{condition}: {}", checked.report);
        } else {
            assert!(!checked.rejected, "{condition}: {}", checked.report);
        }
    }
}

/// GEN-5, GEN-16: below a requirement, a `T?` that a candidate infers
/// from the requested result alone does not come from the operand, and a
/// tie on it leaves the operand its read.
#[test]
fn a_nullable_tie_on_a_type_inferred_from_an_arrow_leaves_the_operand_its_read() {
    for (inner, value) in [("R", "i64?"), ("str?", "i64?"), ("R", "i64")] {
        let checked = module(&format!(
            "{GRADE}{TIED_PAIR}\
             operator via<T, R>(value: T) -> result<R, error>\n\
             impl const fn via<T, R>(value: T) -> result<R, error>\n    \
                 requires marked(Grade, {inner}) => err(error(message: \"unreachable\"))\n\
             impl const fn via(value: i64) -> result<str?, error> => ok(null)\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64\n    \
                 requires via(A) -> result<str?, error> => 31\n\
             const fn use_it(a: {value}) -> i64 => describe(a)\n"
        ));
        assert!(!checked.rejected, "{inner}, {value}: {}", checked.report);
    }
}

/// GEN-5, GEN-10, GEN-16: each pass of a quantifier asks its own
/// requirement. The pass over the `str` field ties, and the pass over
/// the `i64` field takes its read, as the two written out do.
#[test]
fn a_nullable_tie_holds_for_the_quantifier_pass_that_ties() {
    let over = "any F in field_types(Fields) { marked(Grade, tuple<A, F>) }";
    for (fields, condition, tied) in [
        ("first: str\n    second: i64", over, false),
        ("first: i64\n    second: str", over, false),
        ("second: i64", over, false),
        ("first: str", over, true),
        ("first: str\n    second: str", over, true),
        (
            "first: str",
            "marked(Grade, tuple<A, str>) || marked(Grade, tuple<A, i64>)",
            false,
        ),
    ] {
        let checked = module(&format!(
            "{GRADE}struct Fields {{\n    {fields}\n}}\n\
             operator marked<X, Y>(x: X, y: Y) -> bool\n\
             impl const fn marked<T>(x: Grade, y: tuple<T, str>) -> bool => true\n\
             impl const fn marked<X>(x: X, y: tuple<str?, str>) -> bool => false\n\
             impl const fn marked(x: Grade, y: tuple<str, i64>) -> bool => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires {condition} => 31\n\
             const fn use_it(a: str?) -> i64 => describe(a)\n"
        ));
        if tied {
            assert!(no_candidate(&checked), "{fields}: {}", checked.report);
        } else {
            assert!(
                !checked.rejected,
                "{fields}, {condition}: {}",
                checked.report
            );
        }
    }
}

/// GEN-5, GEN-15: where the read of a tied binding is refused, the
/// reading that keeps it whole and reads the others is still tried.
#[test]
fn a_nullable_tie_leaves_the_reading_that_keeps_its_binding_whole() {
    for (condition, parameters, tied) in [
        (
            "(marked(Grade, A) && A == str) || (A == str? && fallback(D))",
            "d: i64?, a: str?",
            false,
        ),
        (
            "(A == str? && fallback(D)) || (marked(Grade, A) && A == str)",
            "d: i64?, a: str?",
            false,
        ),
        ("A == str? && fallback(D)", "d: i64?, a: str?", false),
        (
            "(marked(Grade, A) && A == str) || (A == str? && fallback(D))",
            "d: i64, a: str?",
            false,
        ),
        (
            "marked(Grade, A) && (A == str || (A == str? && fallback(D)))",
            "d: i64?, a: str?",
            true,
        ),
    ] {
        let checked = describe_requiring(condition, parameters);
        if tied {
            assert!(no_candidate(&checked), "{condition}: {}", checked.report);
        } else {
            assert!(
                !checked.rejected,
                "{condition}, {parameters}: {}",
                checked.report
            );
        }
    }
}

/// GEN-5, GEN-10: a conjunct that is false ends the search of its
/// conjunction, in whichever order the parts are written and however
/// many bindings the others name.
#[test]
fn a_false_conjunct_ends_the_search_for_a_tied_reading() {
    for count in [4, 17] {
        for quantifier_first in [false, true] {
            let join = |each: &dyn Fn(usize) -> String| (0..count).map(each).collect::<String>();
            let generics = join(&|i| format!(", B{i}"));
            let parameters = join(&|i| format!(", b{i}: B{i}"));
            let tautologies = join(&|i| format!(" && B{i} == B{i}"));
            let given = join(&|i| format!(", b{i}: i64?"));
            let passed = join(&|i| format!(", b{i}"));
            let each = format!("each F in field_types(Grade) {{ F == str{tautologies} }}");
            let inner = if quantifier_first {
                format!("{each} && A == D")
            } else {
                format!("A == D && {each}")
            };
            let checked = module(&format!(
                "{GRADE}{TIED_PAIR}\
                 operator describe<A, D{generics}>(a: A, d: D{parameters}) -> i64\n\
                 impl const fn describe<A, D{generics}>(a: A, d: D{parameters}) -> i64\n    \
                     requires marked(Grade, A) && ({inner}) => 31\n\
                 const fn use_it(d: str, a: str?{given}) -> i64 => describe(a, d{passed})\n"
            ));
            assert!(
                !checked.rejected,
                "{count}, {quantifier_first}: {}",
                checked.report
            );
        }
    }
}

/// GEN-5, GEN-10, GEN-16: a quantifier's passes can differ in the result
/// arrow alone. The tie with `-> str?` is no tie with `-> i64`, in either
/// order of the fields.
#[test]
fn a_nullable_tie_holds_for_the_result_arrow_that_ties() {
    let check = |fields: &str, condition: &str| {
        module(&format!(
            "{GRADE}struct Fields {{\n{fields}}}\n\
             operator marked<X, Y, R>(x: X, y: Y) -> R\n\
             impl const fn marked<T>(x: Grade, y: T) -> str? => \"left\"\n\
             impl const fn marked<T>(x: T, y: str?) -> str? => null\n\
             impl const fn marked(x: Grade, y: str) -> i64 => 7\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires {condition} => 31\n\
             const fn use_it(a: str?) -> i64 => describe(a)\n"
        ))
    };
    let any = "any F in field_types(Fields) { marked(Grade, A) -> F }";
    for (fields, condition) in [
        ("    first: str?\n    second: i64\n", any),
        ("    first: i64\n    second: str?\n", any),
        ("    second: i64\n", any),
        (
            "    second: i64\n",
            "marked(Grade, A) -> str? || marked(Grade, A) -> i64",
        ),
        (
            "    second: i64\n",
            "marked(Grade, A) -> i64 || marked(Grade, A) -> str?",
        ),
    ] {
        let checked = check(fields, condition);
        assert!(!checked.rejected, "{fields}{condition}: {}", checked.report);
    }
    let tied = check("    first: str?\n", any);
    assert!(no_candidate(&tied), "{}", tied.report);
}

/// GEN-3, GEN-5: a binding that a tied requirement names only under
/// `strip_null` supplies it the same type read or whole, so it is none of
/// the bindings a refusal keeps whole, however many there are.
#[test]
fn a_nullable_tie_refuses_only_the_bindings_that_change_its_operands() {
    let check = |count: usize, part: &dyn Fn(usize) -> String, condition: &str| {
        let join = |each: &dyn Fn(usize) -> String| (0..count).map(each).collect::<String>();
        let parts = (0..count).map(part).collect::<Vec<_>>().join(", ");
        let fixed = vec!["i64"; count].join(", ");
        let generics = join(&|i| format!(", B{i}"));
        let parameters = join(&|i| format!(", b{i}: B{i}"));
        let given = join(&|i| format!(", b{i}: i64?"));
        let passed = join(&|i| format!(", b{i}"));
        let condition = condition.replace("MARKED", &format!("marked(Grade, tuple<{parts}>, A)"));
        module(&format!(
            "{GRADE}operator marked<X, Y, Z>(x: X, z: Z, y: Y) -> bool\n\
             impl const fn marked<T>(x: Grade, z: tuple<{fixed}>, y: T) -> bool => true\n\
             impl const fn marked<T>(x: T, z: tuple<{fixed}>, y: str?) -> bool => false\n\
             operator fallback<T>(x: T) -> bool\n\
             impl const fn fallback(x: i64) -> bool => true\n\
             operator describe<A, D{generics}>(a: A, d: D{parameters}) -> i64\n\
             impl const fn describe<A, D{generics}>(a: A, d: D{parameters}) -> i64\n    \
                 requires {condition} => 31\n\
             const fn use_it(d: i64?, a: str?{given}) -> i64 => describe(a, d{passed})\n"
        ))
    };
    let stripped = |i: usize| format!("strip_null(B{i})");
    let concrete = |_: usize| "i64".to_string();
    let alternative = "(MARKED && A == str) || (A == str? && fallback(D))";
    let parts: [(usize, &dyn Fn(usize) -> String); 3] =
        [(7, &stripped), (8, &stripped), (8, &concrete)];
    for (count, part) in parts {
        let checked = check(count, part, alternative);
        assert!(!checked.rejected, "{count}: {}", checked.report);
    }
    let tied = check(
        8,
        &stripped,
        "MARKED && (A == str || (A == str? && fallback(D)))",
    );
    assert!(no_candidate(&tied), "{}", tied.report);
    assert!(
        !rejected_with(&tied, "type/reading.limit"),
        "{}",
        tied.report
    );
}

/// GEN-3, GEN-5, GEN-10, GEN-16: `strip_null` of a tuple is that tuple, so
/// a requirement that ties is the same requirement with the wrapper, in
/// its result arrow and in an operand, and with a quantifier's name
/// beside the read binding.
#[test]
fn a_nullable_tie_holds_under_strip_null_of_a_quantified_tuple() {
    let arrow = |fields: &str, condition: &str, argument: &str| {
        module(&format!(
            "{GRADE}struct Fields {{\n{fields}}}\n\
             operator marked<X, Y, R>(x: X, y: Y) -> R\n\
             impl const fn marked<T>(x: Grade, y: T) -> tuple<str?, i64> => (\"left\", 1)\n\
             impl const fn marked<T>(x: T, y: str?) -> tuple<str?, i64> => (\"right\", 2)\n\
             impl const fn marked(x: Grade, y: str) -> tuple<str, i64> => (\"plain\", 3)\n\
             impl const fn marked(x: Grade, y: str) -> tuple<str, bool> => (\"plain\", true)\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires {condition} => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n"
        ))
    };
    let operand = |condition: &str, argument: &str| {
        module(&format!(
            "{GRADE}struct Fields {{\n    value: i64\n}}\n\
             operator marked<X, Y>(x: X, y: Y) -> bool\n\
             impl const fn marked<T>(x: Grade, y: T) -> bool => true\n\
             impl const fn marked<T>(x: T, y: tuple<str?, i64>) -> bool => false\n\
             impl const fn marked(x: Grade, y: tuple<str, i64>) -> bool => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires {condition} => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n"
        ))
    };
    let any = |call: &str| format!("any F in field_types(Fields) {{ {call} }}");
    let value = "    value: i64\n";
    for written in [
        "strip_null(tuple<A, F>)",
        "strip_null(strip_null(tuple<A, F>))",
        "tuple<A, F>",
    ] {
        let condition = any(&format!("marked(Grade, A) -> {written}"));
        let tied = arrow(value, &condition, "str?");
        assert!(no_candidate(&tied), "{condition}: {}", tied.report);
        let plain = arrow(value, &condition, "str");
        assert!(!plain.rejected, "{condition}: {}", plain.report);

        let condition = any(&format!("marked(Grade, {written})"));
        let tied = operand(&condition, "str?");
        assert!(no_candidate(&tied), "{condition}: {}", tied.report);
        let plain = operand(&condition, "str");
        assert!(!plain.rejected, "{condition}: {}", plain.report);
    }
    let concrete = arrow(
        value,
        "marked(Grade, A) -> strip_null(tuple<A, i64>)",
        "str?",
    );
    assert!(no_candidate(&concrete), "{}", concrete.report);
    // Nothing ties for `tuple<str?, bool>`, so that pass has its read.
    let condition = any("marked(Grade, A) -> strip_null(tuple<A, F>)");
    for fields in [
        "    other: bool\n",
        "    value: i64\n    other: bool\n",
        "    other: bool\n    value: i64\n",
    ] {
        let checked = arrow(fields, &condition, "str?");
        assert!(!checked.rejected, "{fields}: {}", checked.report);
    }
}

/// GEN-5, GEN-10, GEN-16: a requirement that spells the candidate's
/// inferred type pack ties as the same requirement with the pack's types
/// written out, wherever the pack stands beside the read binding.
#[test]
fn a_nullable_tie_holds_in_a_requirement_that_spells_a_type_pack() {
    let check = |first: &str, rest: &str, condition: &str, argument: &str| {
        module(&format!(
            "{GRADE}operator marked<X, Y>(x: X, y: Y) -> bool\n\
             impl const fn marked<T>(x: Grade, y: T) -> bool => true\n\
             impl const fn marked<T>(x: T, y: tuple<{first}>) -> bool => false\n\
             impl const fn marked(x: Grade, y: tuple<{rest}>) -> bool => true\n\
             operator describe<A, ...Ts>(a: A, rest: tuple<...Ts>) -> i64\n\
             impl const fn describe<A, ...Ts>(a: A, rest: tuple<...Ts>) -> i64\n    \
                 requires {condition} => 31\n\
             const fn use_it(rest: tuple<i64, bool>, a: {argument}) -> i64 => describe(a, rest)\n"
        ))
    };
    let before = ("str?, i64, bool", "str, i64, bool");
    let after = ("i64, bool, str?", "i64, bool, str");
    for ((first, rest), condition) in [
        (before, "marked(Grade, tuple<A, ...Ts>)"),
        (before, "marked(Grade, tuple<A, i64, bool>)"),
        (before, "marked(Grade, strip_null(tuple<A, ...Ts>))"),
        // The binding is beside a later element than it is written as.
        (after, "marked(Grade, tuple<...Ts, A>)"),
    ] {
        let tied = check(first, rest, condition, "str?");
        assert!(no_candidate(&tied), "{condition}: {}", tied.report);
        let plain = check(first, rest, condition, "str");
        assert!(!plain.rejected, "{condition}: {}", plain.report);
    }
}

/// GEN-5, GEN-10, GEN-16: a requirement's candidate that asks with its own
/// inferred type pack ties on what the outer read makes of that pack.
#[test]
fn a_nullable_tie_holds_below_a_requirement_with_a_type_pack() {
    let check = |argument: &str| {
        module(&format!(
            "{GRADE}operator marked<X, Y>(x: X, y: Y) -> bool\n\
             impl const fn marked<T>(x: Grade, y: T) -> bool => true\n\
             impl const fn marked<T>(x: T, y: tuple<str?, i64, bool>) -> bool => false\n\
             impl const fn marked(x: Grade, y: tuple<str, i64, bool>) -> bool => true\n\
             operator via<...Us>(value: tuple<...Us>) -> bool\n\
             impl const fn via<...Us>(value: tuple<...Us>) -> bool\n    \
                 requires marked(Grade, tuple<...Us>) => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires via(tuple<A, i64, bool>) => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n"
        ))
    };
    let tied = check("str?");
    assert!(no_candidate(&tied), "{}", tied.report);
    let plain = check("str");
    assert!(!plain.rejected, "{}", plain.report);
}

/// GEN-10, GEN-16: an operator candidate's requirement that spells its
/// inferred type pack is tested with the pack's types, nullable or not.
#[test]
fn a_requirement_that_spells_a_type_pack_is_tested_at_admission() {
    let check = |supplied: &str| {
        module(&format!(
            "{GRADE}operator marked<X, Y>(x: X, y: Y) -> bool\n\
             impl const fn marked(x: Grade, y: tuple<{supplied}>) -> bool => true\n\
             operator describe<A, ...Ts>(a: A, rest: tuple<...Ts>) -> i64\n\
             impl const fn describe<A, ...Ts>(a: A, rest: tuple<...Ts>) -> i64\n    \
                 requires marked(Grade, tuple<A, ...Ts>) => 31\n\
             const fn use_it(rest: tuple<i64, bool>, a: str) -> i64 => describe(a, rest)\n"
        ))
    };
    let unmet = check("str, str, bool");
    assert!(no_candidate(&unmet), "{}", unmet.report);
    let met = check("str, i64, bool");
    assert!(!met.rejected, "{}", met.report);
}

/// `marked`, with two generic candidates that tie on a `Grade` beside
/// `tied`, and a concrete one that alone takes `read`.
fn marked_tied_on(tied: &str, read: &str) -> String {
    format!(
        "{GRADE}struct Packed<T, ...Ps> {{\n    value: T\n}}\n\
         operator marked<X, Y>(x: X, y: Y) -> bool\n\
         impl const fn marked<T>(x: Grade, y: T) -> bool => true\n\
         impl const fn marked<T>(x: T, y: {tied}) -> bool => false\n\
         impl const fn marked(x: Grade, y: {read}) -> bool => true\n"
    )
}

/// `marked`, with one candidate, which takes `taken`.
fn marked_only(taken: &str) -> String {
    format!(
        "{GRADE}struct Packed<T, ...Ps> {{\n    value: T\n}}\n\
         operator marked<X, Y>(x: X, y: Y) -> bool\n\
         impl const fn marked(x: Grade, y: {taken}) -> bool => true\n"
    )
}

/// A call of `describe`, whose candidate has an inferred type pack and
/// requires `condition`, with `a` of the type `argument`.
fn describe_with_pack(condition: &str, argument: &str) -> String {
    format!(
        "operator describe<A, ...Ts>(a: A, rest: tuple<...Ts>) -> i64\n\
         impl const fn describe<A, ...Ts>(a: A, rest: tuple<...Ts>) -> i64\n    \
             requires {condition} => 31\n\
         const fn use_it(rest: tuple<i64, bool>, a: {argument}) -> i64 => describe(a, rest)\n"
    )
}

/// GEN-10, GEN-16: a requirement outside a quantifier is tested with the
/// pack's types where another conjunct of the condition quantifies over
/// the pack.
#[test]
fn a_pack_requirement_beside_a_quantified_conjunct_is_tested() {
    let tied = marked_tied_on("tuple<str?, i64, bool>", "tuple<str, i64, bool>");
    let unmet = marked_only("tuple<str, i64>");
    let each = "each E in types(Ts) { E in {i64, bool} }";
    for condition in [
        format!("marked(Grade, tuple<A, ...Ts>) && {each}"),
        format!("{each} && marked(Grade, tuple<A, ...Ts>)"),
        format!("marked(Grade, tuple<A, i64, bool>) && {each}"),
    ] {
        let describe = |argument| describe_with_pack(&condition, argument);
        let checked = module(&format!("{tied}{}", describe("str?")));
        assert!(no_candidate(&checked), "{condition}: {}", checked.report);
        let checked = module(&format!("{tied}{}", describe("str")));
        assert!(!checked.rejected, "{condition}: {}", checked.report);
        let checked = module(&format!("{unmet}{}", describe("str")));
        assert!(no_candidate(&checked), "{condition}: {}", checked.report);
    }
}

/// GEN-5, GEN-10, GEN-16: an argument that a requirement's candidate
/// captures in a type pack is that pack's entry, read or not, at any
/// position in the pack.
#[test]
fn a_nullable_tie_holds_below_a_requirement_with_a_variadic_pack() {
    let check = |public: &str, first: &str, read: &str, supplied: &str, argument: &str| {
        module(&format!(
            "{}operator via<...Us>(items: ...Us) -> bool{public}\n\
             impl const fn via<...Us>(items: ...Us) -> bool\n    \
                 requires marked(Grade, tuple<...Us>) => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires via({supplied}) => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n",
            marked_tied_on(&format!("tuple<{first}>"), &format!("tuple<{read}>"))
        ))
    };
    for (first, read, supplied) in [
        ("str?, i64, bool", "str, i64, bool", "A, i64, bool"),
        ("i64, bool, str?", "i64, bool, str", "i64, bool, A"),
    ] {
        // The operator may state the same condition of its own pack.
        for public in ["", " requires marked(Grade, tuple<...Us>)"] {
            let tied = check(public, first, read, supplied, "str?");
            assert!(no_candidate(&tied), "{supplied}{public}: {}", tied.report);
            let plain = check(public, first, read, supplied, "str");
            assert!(!plain.rejected, "{supplied}{public}: {}", plain.report);
        }
    }
}

/// GEN-5, GEN-10, GEN-16: where one operand splits between two type packs
/// only once another operand has decided the first, the outer read still
/// changes the pack it falls in, in either order of the operands.
#[test]
fn a_nullable_tie_holds_in_a_pack_split_by_another_operand() {
    let check = |marked: &str, parameters: &str, operands: &str, argument: &str| {
        module(&format!(
            "{marked}operator via<...Us, ...Vs>({parameters}) -> bool\n\
             impl const fn via<...Us, ...Vs>({parameters}) -> bool\n    \
                 requires marked(Grade, tuple<...Vs>) => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires via({operands}) => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n"
        ))
    };
    let tied = marked_tied_on("tuple<str?, i64, bool>", "tuple<str, i64, bool>");
    let unmet = marked_only("tuple<str, str, bool>");
    for (parameters, operands) in [
        (
            "t: tuple<...Us, ...Vs>, u: tuple<...Us>",
            "tuple<bool, A, i64, bool>, tuple<bool>",
        ),
        (
            "u: tuple<...Us>, t: tuple<...Us, ...Vs>",
            "tuple<bool>, tuple<bool, A, i64, bool>",
        ),
    ] {
        let checked = check(&tied, parameters, operands, "str?");
        assert!(no_candidate(&checked), "{parameters}: {}", checked.report);
        let checked = check(&tied, parameters, operands, "str");
        assert!(!checked.rejected, "{parameters}: {}", checked.report);
        let checked = check(&unmet, parameters, operands, "str");
        assert!(no_candidate(&checked), "{parameters}: {}", checked.report);
    }
}

/// GEN-10d, GEN-16: a type pack expands in a struct application that a
/// requirement supplies, as it does in a tuple.
#[test]
fn a_pack_requirement_expands_in_a_struct_application() {
    let check = |taken: &str, operand: &str| {
        let condition = format!("marked(Grade, {operand})");
        module(&format!(
            "{}{}",
            marked_only(taken),
            describe_with_pack(&condition, "str")
        ))
    };
    let other = "Packed<bool, i64, bool, i64>";
    for operand in ["Packed<bool, ...Ts, A>", "Packed<bool, i64, bool, A>"] {
        let unmet = check(other, operand);
        assert!(no_candidate(&unmet), "{operand}: {}", unmet.report);
        let met = check("Packed<bool, i64, bool, str>", operand);
        assert!(!met.rejected, "{operand}: {}", met.report);
    }
}

/// GEN-10a, GEN-10d, GEN-16: a type pack expands in a struct application
/// inside an `each` as it does outside one, so every iteration asks for
/// its own operand: with `Ts = (i64, bool)`, the `bool` iteration asks for
/// `Packed<bool, i64, bool, str>` (#1843).
#[test]
fn a_pack_requirement_expands_in_a_quantified_struct_application() {
    let check = |marked: &str, operand: &str| {
        let condition = format!("each E in types(Ts) {{ marked(Grade, {operand}) }}");
        module(&format!(
            "{marked}{}",
            describe_with_pack(&condition, "str")
        ))
    };
    let one = marked_only("Packed<i64, i64, bool, str>");
    let both = format!(
        "{one}impl const fn marked(x: Grade, y: Packed<bool, i64, bool, str>) -> bool => true\n"
    );
    for operand in ["Packed<E, ...Ts, A>", "Packed<E, i64, bool, A>"] {
        let unmet = check(&one, operand);
        assert!(no_candidate(&unmet), "{operand}: {}", unmet.report);
        let met = check(&both, operand);
        assert!(!met.rejected, "{operand}: {}", met.report);
    }
}

/// GEN-5, GEN-10, GEN-16, ERR-12: an operator's public requirement that
/// spells an inferred type pack ties on a nullable operand as a
/// candidate's does, in a tuple or a struct application, where the call
/// names the operator and where a requirement does (#1841).
#[test]
fn a_nullable_tie_holds_in_a_public_requirement_that_spells_a_type_pack() {
    let direct = |marked: &str, operand: &str, argument: &str| {
        module(&format!(
            "{marked}operator fine<X>(x: X) -> bool\n\
             impl const fn fine<X>(x: X) -> bool => true\n\
             operator describe<A, ...Ts>(a: A, rest: tuple<...Ts>) -> i64\n    \
                 requires marked(Grade, {operand})\n\
             impl const fn describe<A, ...Ts>(a: A, rest: tuple<...Ts>) -> i64\n    \
                 requires fine(A) => 31\n\
             const fn use_it(rest: tuple<i64, bool>, a: {argument}) -> i64? => describe(a, rest)\n"
        ))
    };
    let nested = |marked: &str, operand: &str, argument: &str| {
        module(&format!(
            "{marked}operator via<A, ...Ts>(a: A, rest: tuple<...Ts>) -> bool\n    \
                 requires marked(Grade, {operand})\n\
             impl const fn via<A, ...Ts>(a: A, rest: tuple<...Ts>) -> bool => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires via(A, tuple<i64, bool>) => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n"
        ))
    };
    for (operand, tied, read) in [
        (
            "tuple<A, ...Ts>",
            "tuple<str?, i64, bool>",
            "tuple<str, i64, bool>",
        ),
        (
            "Packed<A, ...Ts>",
            "Packed<str?, i64, bool>",
            "Packed<str, i64, bool>",
        ),
    ] {
        let marked = marked_tied_on(tied, read);
        for call in [direct, nested] {
            let checked = call(&marked, operand, "str?");
            assert!(no_candidate(&checked), "{operand}: {}", checked.report);
            let checked = call(&marked, operand, "str");
            assert!(!checked.rejected, "{operand}: {}", checked.report);
        }
    }
}

/// GEN-5, GEN-10, GEN-16, GEN-17, ERR-12: an outer read that a requirement
/// passes into a nested operator's tuple-captured pack reaches that
/// operator's public requirement, in a tuple, a struct application, an
/// `each` over the pack's types or over its keys: `via(i64, tuple<A,
/// bool>)` with `A = str?` ties `marked`. `Ts[k]` is the entry the pass's
/// key names, read as the pack is (#1903).
#[test]
fn a_nullable_tie_holds_in_a_nested_public_requirement_through_its_pack() {
    let check = |marked: &str, requirement: &str, argument: &str| {
        module(&format!(
            "{marked}operator via<A, ...Ts>(a: A, rest: tuple<...Ts>) -> bool\n    \
                 requires {requirement}\n\
             impl const fn via<A, ...Ts>(a: A, rest: tuple<...Ts>) -> bool => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires via(i64, tuple<A, bool>) => 31\n\
             const fn use_it(a: {argument}) -> i64? => describe(a)\n"
        ))
    };
    for (requirement, tied, read) in [
        (
            "marked(Grade, tuple<A, ...Ts>)",
            "tuple<i64, str?, bool>",
            "tuple<i64, str, bool>",
        ),
        (
            "marked(Grade, Packed<A, ...Ts>)",
            "Packed<i64, str?, bool>",
            "Packed<i64, str, bool>",
        ),
        ("each E in types(Ts) { marked(Grade, E) }", "str?", "str"),
        (
            "each k in arg_keys(Ts) { marked(Grade, Ts[k]) }",
            "str?",
            "str",
        ),
    ] {
        let marked = marked_tied_on(tied, read);
        let checked = check(&marked, requirement, "str?");
        assert!(no_candidate(&checked), "{requirement}: {}", checked.report);
        let checked = check(&marked, requirement, "str");
        assert!(!checked.rejected, "{requirement}: {}", checked.report);
    }
}

/// GEN-3, GEN-5 A6, GEN-16, GEN-17: `strip_null` of a pack entry asks the
/// entry the read gives, as the `types` form does. `strip_null(list<str?>)`
/// is that `list<str?>`, which ties `marked`, by type and by key (#1903).
#[test]
fn a_nullable_tie_holds_in_a_stripped_pack_entry() {
    let marked = marked_tied_on("list<str?>", "list<str>");
    for requirement in [
        "each E in types(Ts) { marked(Grade, strip_null(E)) }",
        "each k in arg_keys(Ts) { marked(Grade, strip_null(Ts[k])) }",
    ] {
        let check = |argument: &str| {
            module(&format!(
                "{marked}operator via<A, ...Ts>(a: A, rest: tuple<...Ts>) -> bool\n    \
                     requires {requirement}\n\
                 impl const fn via<A, ...Ts>(a: A, rest: tuple<...Ts>) -> bool => true\n\
                 operator describe<A>(a: A) -> i64\n\
                 impl const fn describe<A>(a: A) -> i64 requires via(i64, tuple<list<A>, bool>) => 31\n\
                 const fn use_it(a: {argument}) -> i64? => describe(a)\n"
            ))
        };
        let checked = check("str?");
        assert!(no_candidate(&checked), "{requirement}: {}", checked.report);
        let checked = check("str");
        assert!(!checked.rejected, "{requirement}: {}", checked.report);
    }
}

/// GEN-5, GEN-10, GEN-16, GEN-17, ERR-12: a nested operator's pack keeps
/// the entries the outer reads give it where its candidate splits the
/// tuple into a scalar and a pack of its own. `via(tuple<X, bool>)` fails
/// on `marked(Grade, bool)` whatever the read of `X`, so it does not tie,
/// and `describe(str)` takes the read `str?`. Over the pack's keys, the
/// unchanged `Ts[k]` of the `bool` is that `bool` once read (#1903).
#[test]
fn a_nested_pack_beside_a_candidate_scalar_keeps_its_untied_entries() {
    for each in [
        "each E in types(Ts) { marked(Grade, E) }",
        "each k in arg_keys(Ts) { marked(Grade, Ts[k]) }",
    ] {
        let checked = module(&format!(
            "{GRADE}operator is_str<T>(t: T) -> bool\n\
             impl const fn is_str(t: str?) -> bool => true\n\
             impl const fn is_str(t: str) -> bool => true\n\
             operator marked<X, Y>(x: X, y: Y) -> bool\n\
             impl const fn marked<T>(x: Grade, y: T) -> bool requires is_str(T) => true\n\
             impl const fn marked<T>(x: T, y: str?) -> bool => false\n\
             impl const fn marked(x: Grade, y: str) -> bool => true\n\
             operator via<...Ts>(rest: tuple<...Ts>) -> bool\n    \
                 requires {each}\n\
             impl const fn via<A, ...Us>(rest: tuple<A, ...Us>) -> bool => true\n\
             operator describe<X>(x: X) -> bool\n\
             impl const fn describe<X>(x: X) -> bool requires via(tuple<X, bool>) => true\n\
             impl const fn describe(x: str) -> bool => true\n\
             operator outer<X>(x: X) -> i64\n\
             impl const fn outer<X>(x: X) -> i64 requires describe(X) => 31\n\
             const fn use_it(x: str?) -> i64? => outer(x)\n"
        ));
        assert!(!checked.rejected, "{each}: {}", checked.report);
    }
}

/// GEN-5, GEN-10, GEN-16, ERR-12: a result arrow that the outer read
/// changes binds the nested operator's public pack as read, so the tie on
/// `marked(Grade, tuple<str?, bool>)` reaches the operand it is on, as it
/// does with no arrow. A pack that only the arrow binds is no operand's
/// read, and leaves the operand its read. `str` is the control (#1902).
#[test]
fn a_result_arrow_does_not_mask_a_nullable_tie_through_a_public_pack() {
    let check =
        |(generics, parameter): (&str, &str), (operand, arrow): (&str, &str), argument: &str| {
            module(&format!(
                "{GRADE}operator marked<X, Y>(x: X, y: Y) -> bool\n\
             impl const fn marked<T>(x: Grade, y: T) -> bool => true\n\
             impl const fn marked<T>(x: T, y: tuple<str?, bool>) -> bool => false\n\
             impl const fn marked(x: Grade, y: tuple<str, bool>) -> bool => true\n\
             operator via<{generics}>(t: {parameter}) -> tuple<...Ts>?\n    \
                 requires marked(Grade, tuple<...Ts>)\n\
             impl const fn via<{generics}>(t: {parameter}) -> tuple<...Ts>? => null\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64\n    \
                 requires via({operand}){arrow} => 31\n\
             const fn use_it(a: {argument}) -> i64? => describe(a)\n"
            ))
        };
    let captured = ("...Ts", "tuple<...Ts>");
    let pair = ("tuple<A, bool>", " -> tuple<A, bool>?");
    for asked in [pair, ("tuple<A, bool>", "")] {
        let checked = check(captured, asked, "str?");
        assert!(no_candidate(&checked), "{asked:?}: {}", checked.report);
        let checked = check(captured, asked, "str");
        assert!(!checked.rejected, "{asked:?}: {}", checked.report);
    }
    let checked = check(("T, ...Ts", "T"), ("A", " -> tuple<A, bool>?"), "str?");
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-5, GEN-10, GEN-16: a result arrow that binds a nested operator's
/// public scalar does not hide the tie the read of that scalar meets, as
/// it does not for a public pack (#1902). `via(A) -> Boxed<A>` with
/// `A = str?` ties `marked(Grade, str?)` with or without the arrow, and in
/// the tuple-captured form; a `str` is the accepting control.
#[test]
fn a_result_arrow_does_not_mask_a_nullable_tie_through_a_public_scalar() {
    let check = |via: &str, asked: &str, argument: &str| {
        let marked = marked_tied_on("str?", "str");
        module(&format!(
            "{marked}struct Boxed<T> {{\n    value: T\n}}\n\
             {via}\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires {asked} => 31\n\
             const fn use_it(a: {argument}) -> i64? => describe(a)\n"
        ))
    };
    let scalar = "operator via<T>(t: T) -> Boxed<T> requires marked(Grade, T)\n\
         impl const fn via<T>(t: T) -> Boxed<T> => Boxed(value: t)\n";
    let captured = "operator via<T, ...Ts>(t: tuple<T, ...Ts>) -> tuple<T, ...Ts>?\n    \
             requires marked(Grade, T)\n\
         impl const fn via<T, ...Ts>(t: tuple<T, ...Ts>) -> tuple<T, ...Ts>? => null\n";
    for (via, asked) in [
        (scalar, "via(A) -> Boxed<A>"),
        (scalar, "via(A)"),
        (captured, "via(tuple<A, bool>) -> tuple<A, bool>?"),
        (captured, "via(tuple<A, bool>)"),
    ] {
        let checked = check(via, asked, "str?");
        assert!(no_candidate(&checked), "{asked}: {}", checked.report);
        let checked = check(via, asked, "str");
        assert!(!checked.rejected, "{asked}: {}", checked.report);
    }
}

/// GEN-2, GEN-5 A6, GEN-16: a nested tie leaves the outer read only where
/// the candidate's conditions hold at that read, judged with the generics
/// the read call binds: a result-bound `R` from the read result, and each
/// generic from its first operand in parameter order. `R == str?` is
/// false once read, so no disjunct answers the read and the tie refuses
/// it; `R == str` holds once read and the second disjunct answers it.
/// `via<X>(u: list<X>, t: X)` asked as `via(list<str?>, A)` binds
/// `X = str?` from `u` at the read too, so its tie holds; without the tied
/// disjunct the read is called for and `via(list<str?>, str)` answers it
/// (#1886).
#[test]
fn a_nested_tie_is_judged_with_the_generics_the_read_binds() {
    let marked = marked_tied_on("tuple<str?, i64, bool>", "tuple<str, i64, bool>");
    let check = |via: &str, asked: &str, argument: &str| {
        module(&format!(
            "{marked}operator ok_str<T>(t: T) -> bool\n\
             impl const fn ok_str(t: str) -> bool => true\n\
             {via}\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires {asked} => 31\n\
             const fn use_it(a: {argument}) -> i64? => describe(a)\n"
        ))
    };
    let result_bound = |second: &str, beside: &str| {
        format!(
            "operator via<T, R>(t: T) -> tuple<R>?\n\
             impl const fn via<T, R>(t: T) -> tuple<R>?\n    \
                 requires (R == str? && marked(Grade, tuple<T, i64, bool>)) || ({second} && ok_str(T)) => null\n\
             {beside}"
        )
    };
    let asked = "via(A) -> tuple<A>?";
    let beside = "impl const fn via(t: str) -> tuple<str>? => null\n";
    let checked = check(&result_bound("R == str?", beside), asked, "str?");
    assert!(no_candidate(&checked), "{}", checked.report);
    let checked = check(&result_bound("R == str?", beside), asked, "str");
    assert!(!checked.rejected, "{}", checked.report);
    let checked = check(&result_bound("R == str", ""), asked, "str?");
    assert!(!checked.rejected, "{}", checked.report);
    let ordered = |first: &str| {
        format!(
            "operator via<U, T>(u: U, t: T) -> bool\n\
             impl const fn via<X>(u: list<X>, t: X) -> bool\n    \
                 requires {first}(X == str && ok_str(X)) => true\n\
             impl const fn via(u: list<str?>, t: str) -> bool => true\n"
        )
    };
    let tied = "(X == str? && marked(Grade, tuple<X, i64, bool>)) || ";
    let checked = check(&ordered(tied), "via(list<str?>, A)", "str?");
    assert!(no_candidate(&checked), "{}", checked.report);
    let checked = check(&ordered(""), "via(list<str?>, A)", "str?");
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-5, GEN-10, GEN-16: a requirement that spells a type pack in a
/// struct application ties as it does in a tuple.
#[test]
fn a_nullable_tie_holds_in_a_struct_application_with_a_type_pack() {
    let tied = marked_tied_on(
        "Packed<bool, i64, bool, str?>",
        "Packed<bool, i64, bool, str>",
    );
    let direct = |argument: &str| {
        let describe = describe_with_pack("marked(Grade, Packed<bool, ...Ts, A>)", argument);
        module(&format!("{tied}{describe}"))
    };
    let checked = direct("str?");
    assert!(no_candidate(&checked), "{}", checked.report);
    let checked = direct("str");
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-5, GEN-10, GEN-16: an outer read changes a requirement candidate's
/// type pack wherever the parameter's type captures it: bare, in a
/// generic struct's argument, in a collection of one, and in such an
/// argument that splits between two packs.
#[test]
fn a_nullable_tie_holds_in_a_pack_captured_in_a_named_argument() {
    let check = |marked: &str, parameters: &str, asked: &str, operands: &str, argument: &str| {
        let packs = if asked == "Vs" {
            "...Us, ...Vs"
        } else {
            "...Us"
        };
        module(&format!(
            "{marked}struct Boxed<T> {{\n    value: T\n}}\n\
             operator via<{packs}>({parameters}) -> bool\n\
             impl const fn via<{packs}>({parameters}) -> bool\n    \
                 requires marked(Grade, tuple<...{asked}>) => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires via({operands}) => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n"
        ))
    };
    let tied = marked_tied_on("tuple<str?, i64, bool>", "tuple<str, i64, bool>");
    let unmet = marked_only("tuple<str, str, bool>");
    for (parameters, asked, operands) in [
        ("t: Boxed<tuple<...Us>>", "Us", "Boxed<tuple<A, i64, bool>>"),
        ("t: tuple<...Us>", "Us", "tuple<A, i64, bool>"),
        (
            "t: Boxed<Boxed<tuple<...Us>>>",
            "Us",
            "Boxed<Boxed<tuple<A, i64, bool>>>",
        ),
        (
            "t: Boxed<list<tuple<...Us>>>",
            "Us",
            "Boxed<list<tuple<A, i64, bool>>>",
        ),
        (
            "t: dict<str, Boxed<tuple<...Us>>>",
            "Us",
            "dict<str, Boxed<tuple<A, i64, bool>>>",
        ),
        (
            "u: tuple<...Us>, t: Boxed<tuple<...Us, ...Vs>>",
            "Vs",
            "tuple<bool>, Boxed<tuple<bool, A, i64, bool>>",
        ),
        (
            "t: Boxed<tuple<...Us, ...Vs>>, u: tuple<...Us>",
            "Vs",
            "Boxed<tuple<bool, A, i64, bool>>, tuple<bool>",
        ),
    ] {
        let checked = check(&tied, parameters, asked, operands, "str?");
        assert!(no_candidate(&checked), "{parameters}: {}", checked.report);
        let checked = check(&tied, parameters, asked, operands, "str");
        assert!(!checked.rejected, "{parameters}: {}", checked.report);
        let checked = check(&unmet, parameters, asked, operands, "str");
        assert!(no_candidate(&checked), "{parameters}: {}", checked.report);
    }
}

/// GEN-5, GEN-10, GEN-16: a type pack that the requested result binds
/// leaves the rest of an operand to the other pack, so an outer read of
/// that rest is that pack's, whichever arrow binds it and however much it
/// takes. An arrow that the outer read changes binds its pack as read.
#[test]
fn a_nullable_tie_holds_in_a_pack_split_by_the_requested_result() {
    let check = |marked: &str,
                 parameter: &str,
                 (result, body): (&str, &str),
                 operand: &str,
                 arrow: &str,
                 argument: &str| {
        module(&format!(
            "{marked}operator via<...Us, ...Vs>(t: tuple<{parameter}>) -> {result}\n\
             impl const fn via<...Us, ...Vs>(t: tuple<{parameter}>) -> {result}\n    \
                 requires marked(Grade, tuple<...Vs>) => {body}\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64\n    \
                 requires via(tuple<{operand}>) -> {arrow} => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n"
        ))
    };
    let tied = marked_tied_on("tuple<str?, i64, bool>", "tuple<str, i64, bool>");
    let unmet = marked_only("tuple<i64, i64, bool>");
    let nullable = ("tuple<...Us>?", "null");
    let fallible = ("result<tuple<...Us>, error>", "err(error(message: \"no\"))");
    for (parameter, result, operand, arrow) in [
        (
            "...Us, ...Vs",
            nullable,
            "bool, A, i64, bool",
            "tuple<bool>?",
        ),
        (
            "...Us, ...Vs",
            fallible,
            "bool, A, i64, bool",
            "result<tuple<bool>, error>",
        ),
        ("...Us, ...Vs", nullable, "A, i64, bool", "tuple<>?"),
        (
            "...Vs, ...Us",
            nullable,
            "A, i64, bool, bool",
            "tuple<bool>?",
        ),
        ("...Us, ...Vs", nullable, "A, A, i64, bool", "tuple<A>?"),
    ] {
        let checked = check(&tied, parameter, result, operand, arrow, "str?");
        assert!(no_candidate(&checked), "{arrow}: {}", checked.report);
        let checked = check(&tied, parameter, result, operand, arrow, "str");
        assert!(!checked.rejected, "{arrow}: {}", checked.report);
        let checked = check(&unmet, parameter, result, operand, arrow, "str");
        assert!(no_candidate(&checked), "{arrow}: {}", checked.report);
    }
}

/// GEN-5, GEN-10, GEN-16: a type pack that only the requested result binds
/// is read by no operand, so a tie on it leaves the outer operand its read,
/// as a tie on a scalar result-only parameter does. One that an operand
/// binds beside it is still read.
#[test]
fn a_nullable_tie_on_a_pack_bound_only_by_the_result_leaves_the_operand_its_read() {
    let check = |marked: &str,
                 (generics, parameter): (&str, &str),
                 (result, body): (&str, &str),
                 asked: &str,
                 (operand, arrow): (&str, &str),
                 argument: &str| {
        module(&format!(
            "{marked}operator via<{generics}>(t: {parameter}) -> {result}\n\
             impl const fn via<{generics}>(t: {parameter}) -> {result}\n    \
                 requires marked(Grade, tuple<{asked}, i64, bool>) => {body}\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64\n    \
                 requires via({operand}) -> {arrow} => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n"
        ))
    };
    let tied = marked_tied_on("tuple<str?, i64, bool>", "tuple<str, i64, bool>");
    let unmet = marked_only("tuple<i64, i64, bool>");
    let bare = ("T, ...Us", "T");
    let both = ("...Us, ...Vs", "tuple<...Vs>");
    let nullable = ("tuple<...Us>?", "null");
    let fallible = ("result<tuple<...Us>, error>", "err(error(message: \"no\"))");
    let scalar = ("tuple<R>?", "null");
    let read = ("A", "tuple<A>?");
    for (generics, result, asked, asking, argument) in [
        (bare, nullable, "...Us", read, "str?"),
        (
            bare,
            fallible,
            "...Us",
            ("A", "result<tuple<A>, error>"),
            "str?",
        ),
        (("T, R", "T"), scalar, "R", read, "str?"),
        (bare, nullable, "...Us", read, "str"),
        (bare, nullable, "...Us", ("A", "tuple<str>?"), "str?"),
        (both, nullable, "...Us", ("tuple<A>", "tuple<A>?"), "str?"),
    ] {
        let checked = check(&tied, generics, result, asked, asking, argument);
        assert!(
            !checked.rejected,
            "{asking:?} {argument}: {}",
            checked.report
        );
    }
    let checked = check(
        &tied,
        bare,
        nullable,
        "...Us",
        ("A", "tuple<str?>?"),
        "str?",
    );
    assert!(no_candidate(&checked), "{}", checked.report);
    let checked = check(&unmet, bare, nullable, "...Us", read, "str");
    assert!(no_candidate(&checked), "{}", checked.report);
    let checked = check(
        &tied,
        both,
        nullable,
        "...Vs",
        ("tuple<A>", "tuple<A>?"),
        "str?",
    );
    assert!(no_candidate(&checked), "{}", checked.report);
}

/// GEN-3, GEN-10: a tuple equation in a named type's generic argument is
/// revisited once a later operand decides one of its packs, so
/// `Boxed<tuple<...Us, ...Vs>>` splits whichever operand comes first. With
/// no operand to decide the split, the candidate is not admitted.
#[test]
fn a_named_pack_split_is_inferred_from_the_operand_that_decides_it() {
    let check = |marked: &str, parameters: &str, operands: &str| {
        module(&format!(
            "{marked}struct Boxed<T> {{\n    value: T\n}}\n\
             operator via<...Us, ...Vs>({parameters}) -> bool\n\
             impl const fn via<...Us, ...Vs>({parameters}) -> bool\n    \
                 requires marked(Grade, tuple<...Vs>) => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires via({operands}) => 31\n\
             const fn use_it(a: str) -> i64 => describe(a)\n"
        ))
    };
    let met = marked_only("tuple<str, i64, bool>");
    let unmet = marked_only("tuple<str, str, bool>");
    for (parameters, operands) in [
        (
            "t: Boxed<tuple<...Us, ...Vs>>, u: tuple<...Us>",
            "Boxed<tuple<bool, str, i64, bool>>, tuple<bool>",
        ),
        (
            "u: tuple<...Us>, t: Boxed<tuple<...Us, ...Vs>>",
            "tuple<bool>, Boxed<tuple<bool, str, i64, bool>>",
        ),
    ] {
        let checked = check(&met, parameters, operands);
        assert!(!checked.rejected, "{parameters}: {}", checked.report);
        let checked = check(&unmet, parameters, operands);
        assert!(no_candidate(&checked), "{parameters}: {}", checked.report);
    }
    let undecided = check(
        &met,
        "t: Boxed<tuple<...Us, ...Vs>>",
        "Boxed<tuple<bool, str, i64, bool>>",
    );
    assert!(no_candidate(&undecided), "{}", undecided.report);
}

/// GEN-5, GEN-10, GEN-16: on a pass of `each E in types(Us)` or
/// `any E in types(Us)`, `E` is the entry of the captured pack that the
/// outer read changes, so a tie on it refuses the read as the direct
/// `tuple<...Us, i64, bool>` does.
#[test]
fn a_nullable_tie_holds_on_a_quantifier_pass_over_a_captured_pack() {
    let check = |marked: &str, condition: &str, argument: &str| {
        module(&format!(
            "{marked}struct Boxed<T> {{\n    value: T\n}}\n\
             operator via<...Us>(t: Boxed<tuple<...Us>>) -> bool\n\
             impl const fn via<...Us>(t: Boxed<tuple<...Us>>) -> bool\n    \
                 requires {condition} => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires via(Boxed<tuple<A>>) => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n"
        ))
    };
    let tied = marked_tied_on("tuple<str?, i64, bool>", "tuple<str, i64, bool>");
    let unmet = marked_only("tuple<str, str, bool>");
    for condition in [
        "each E in types(Us) { marked(Grade, tuple<E, i64, bool>) }",
        "any E in types(Us) { marked(Grade, tuple<E, i64, bool>) }",
        "marked(Grade, tuple<...Us, i64, bool>)",
    ] {
        let checked = check(&tied, condition, "str?");
        assert!(no_candidate(&checked), "{condition}: {}", checked.report);
        let checked = check(&tied, condition, "str");
        assert!(!checked.rejected, "{condition}: {}", checked.report);
        let checked = check(&unmet, condition, "str");
        assert!(no_candidate(&checked), "{condition}: {}", checked.report);
    }
}

/// GEN-5, GEN-10, GEN-16: where a quantifier pass ties, a requirement
/// that fails for the whole entry of a pass, or the whole pack, is told
/// so when the conditions are weighed, though once read it is asked with
/// other types. The conditions then fail whole for more than the tie, the
/// read is called for, and no tie refuses it (#1832). Where the other entry
/// holds whole, the tie alone fails the conditions, and refuses the read.
/// An entry no read changes is told too: its failure leaves no tie, so the
/// read is free to find another candidate.
#[test]
fn a_quantifier_pass_tie_leaves_a_read_a_requirement_calls_for() {
    let check_with = |fallback: &str, condition: &str, operand: &str, argument: &str| {
        module(&format!(
            "{GRADE}struct Boxed<T> {{\n    value: T\n}}\n\
             operator marked<X, Y>(x: X, y: Y) -> bool\n\
             impl const fn marked<T>(x: Grade, y: tuple<str?, T, bool>) -> bool => true\n\
             impl const fn marked<T>(x: T, y: tuple<str?, i64, bool>) -> bool => false\n\
             impl const fn marked(x: Grade, y: tuple<str, i64, bool>) -> bool => true\n\
             impl const fn marked(x: Grade, y: tuple<list<str>, i64, bool>) -> bool => true\n\
             impl const fn marked(x: Grade, y: tuple<bool, i64, bool>) -> bool => true\n\
             operator ready<X>(x: X) -> bool\n\
             impl const fn ready(x: str) -> bool => true\n\
             impl const fn ready(x: tuple<str>) -> bool => true\n\
             operator via<...Us>(t: Boxed<tuple<...Us>>) -> bool\n\
             impl const fn via<...Us>(t: Boxed<tuple<...Us>>) -> bool\n    \
                 requires {condition} => true\n\
             {fallback}\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires via({operand}) => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n"
        ))
    };
    let check = |condition: &str, operand: &str, argument: &str| {
        check_with("", condition, operand, argument)
    };
    let marked = "marked(Grade, tuple<E, i64, bool>)";
    let each = format!("each E in types(Us) {{ {marked} }}");
    let ready = format!("each E in types(Us) {{ {marked} && ready(E) }}");
    for (condition, operand) in [
        (each.clone(), "Boxed<tuple<A, list<A>>>"),
        (ready.clone(), "Boxed<tuple<A>>"),
        (
            format!("any E in types(Us) {{ {marked} && ready(E) }}"),
            "Boxed<tuple<A>>",
        ),
        (
            format!("{each} && each E in types(Us) {{ ready(E) }}"),
            "Boxed<tuple<A>>",
        ),
        (format!("{each} && ready(tuple<...Us>)"), "Boxed<tuple<A>>"),
    ] {
        for argument in ["str?", "str"] {
            let checked = check(&condition, operand, argument);
            assert!(
                !checked.rejected,
                "{condition}, {argument}: {}",
                checked.report
            );
        }
    }
    let checked = check(&each, "Boxed<tuple<A, bool>>", "str?");
    assert!(no_candidate(&checked), "{}", checked.report);
    let checked = check(&each, "Boxed<tuple<A, bool>>", "str");
    assert!(!checked.rejected, "{}", checked.report);
    let fallback = "impl const fn via(t: Boxed<tuple<str, bool>>) -> bool => true\n";
    for argument in ["str?", "str"] {
        let checked = check(&ready, "Boxed<tuple<A, bool>>", argument);
        assert!(no_candidate(&checked), "{argument}: {}", checked.report);
        let checked = check_with(fallback, &ready, "Boxed<tuple<A, bool>>", argument);
        assert!(!checked.rejected, "{argument}: {}", checked.report);
    }
}

/// GEN-5 A6, GEN-16, ERR-12: with `T` a `str?`, `marked(Grade, T)` ties
/// and `needs_str(T)` fails too. The read that `needs_str` calls for is
/// no way round the tie: with `T` a `str` each requirement has one
/// candidate, and the call is accepted. Without `needs_str` the tie alone
/// refuses the read; without `marked` the read is free (#1832).
#[test]
fn a_requirement_that_fails_whole_calls_for_a_read_beside_a_tie() {
    let check = |condition: &str| {
        module(&format!(
            "{GRADE}{TIED_PAIR}\
             operator needs_str<T>(value: T) -> bool\n\
             impl const fn needs_str(value: str) -> bool => true\n\
             operator describe<T>(value: T) -> i64\n\
             impl const fn describe<T>(value: T) -> i64\n    \
                 requires {condition} => 31\n\
             const fn use_it(value: str?) -> i64 => describe(value)\n"
        ))
    };
    for condition in ["marked(Grade, T) && needs_str(T)", "needs_str(T)"] {
        let checked = check(condition);
        assert!(!checked.rejected, "{condition}: {}", checked.report);
    }
    let checked = check("marked(Grade, T)");
    assert!(no_candidate(&checked), "{}", checked.report);
}

/// The `marked` candidates of the nested tie tests: two tie on a
/// `str?` first, and one each answers a `str` and a `list<str>` there.
const MARKED_ON_ENTRY: &str = "operator marked<X, Y>(x: X, y: Y) -> bool\n\
     impl const fn marked<T>(x: Grade, y: tuple<str?, T, bool>) -> bool => true\n\
     impl const fn marked<T>(x: T, y: tuple<str?, i64, bool>) -> bool => false\n\
     impl const fn marked(x: Grade, y: tuple<str, i64, bool>) -> bool => true\n\
     impl const fn marked(x: Grade, y: tuple<list<str>, i64, bool>) -> bool => true\n";

/// GEN-5 A6, GEN-16, ERR-12: `via` is asked of `A` whole, and its first
/// disjunct ties on the `str?` while its second has no candidate. Read,
/// the guard rules the first out and the second has one candidate: the
/// read answers `via` without the requirement that tied, so the tie does
/// not refuse it. Where the read holds only by the tied disjunct, the tie
/// refuses it. With `A` a `str` each is accepted (#1886).
#[test]
fn a_nested_tie_on_one_disjunct_leaves_the_read_another_answers() {
    let check = |first: &str, second: &str, argument: &str| {
        module(&format!(
            "{GRADE}{MARKED_ON_ENTRY}struct Boxed<T> {{\n    value: T\n}}\n\
             operator via<T, U>(t: Boxed<tuple<T, U>>) -> bool\n\
             impl const fn via<T, U>(t: Boxed<tuple<T, U>>) -> bool\n    \
                 requires ({first} && marked(Grade, tuple<T, i64, bool>)) \
                 || ({second} && marked(Grade, tuple<U, i64, bool>)) => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires via(Boxed<tuple<A, list<A>>>) => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n"
        ))
    };
    for (first, second) in [("T != str", "U != str"), ("T != i64", "U == str")] {
        let checked = check(first, second, "str");
        assert!(!checked.rejected, "{first}: {}", checked.report);
    }
    let checked = check("T != str", "U != str", "str?");
    assert!(!checked.rejected, "{}", checked.report);
    let checked = check("T != i64", "U == str", "str?");
    assert!(no_candidate(&checked), "{}", checked.report);
}

/// GEN-5 A6, GEN-10, GEN-16: the same with the disjuncts as the passes of
/// an `any` over a captured pack. Read, the pass of `A` is guarded out
/// and that of `list<A>` holds. Where the other entry is guarded out, the
/// read holds only by the pass that tied, and the tie refuses it (#1886).
#[test]
fn a_nested_tie_on_one_any_pass_leaves_the_read_another_answers() {
    let check = |guard: &str, operand: &str, argument: &str| {
        module(&format!(
            "{GRADE}{MARKED_ON_ENTRY}struct Boxed<T> {{\n    value: T\n}}\n\
             operator via<T>(t: T) -> bool\n\
             impl const fn via<...Us>(t: Boxed<tuple<...Us>>) -> bool\n    \
                 requires any E in types(Us) {{ E != {guard} && marked(Grade, tuple<E, i64, bool>) }} \
                 => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires via({operand}) => 31\n\
             const fn use_it(a: {argument}) -> i64 => describe(a)\n"
        ))
    };
    for (guard, operand) in [
        ("str", "Boxed<tuple<A, list<A>>>"),
        ("i64", "Boxed<tuple<A, i64>>"),
    ] {
        let checked = check(guard, operand, "str");
        assert!(!checked.rejected, "{guard}: {}", checked.report);
    }
    let checked = check("str", "Boxed<tuple<A, list<A>>>", "str?");
    assert!(!checked.rejected, "{}", checked.report);
    let checked = check("i64", "Boxed<tuple<A, i64>>", "str?");
    assert!(no_candidate(&checked), "{}", checked.report);
}

/// `marked` tied on `tuple<str?, i64, bool>` and answered at its read,
/// `ok_str` of a `str`, and a call of `describe` that requires `asked`
/// beside `via`, with `a` of the type `argument`.
fn describe_via(via: &str, asked: &str, argument: &str) -> Checked {
    let marked = marked_tied_on("tuple<str?, i64, bool>", "tuple<str, i64, bool>");
    module(&format!(
        "{marked}operator ok_str<T>(t: T) -> bool\n\
         impl const fn ok_str(t: str) -> bool => true\n\
         {via}\
         operator describe<A>(a: A) -> i64\n\
         impl const fn describe<A>(a: A) -> i64 requires {asked} => 31\n\
         const fn use_it(a: {argument}) -> i64 => describe(a)\n"
    ))
}

/// GEN-5 A4, A5, A6, GEN-16: a nested tie leaves the outer read only
/// where the candidate that tied takes the read call. Read, `X` is `str`
/// from `t`, so `via<X>(t: X, u: list<X>)` takes no `list<str?>`, and
/// `via<X>(t: X) -> tuple<str?>` gives no `tuple<str>`; the other
/// candidate answers the read, and the tie refuses it, though the second
/// disjunct holds there (#1886).
#[test]
fn a_nested_tie_holds_where_the_read_call_does_not_admit_its_candidate() {
    let tied = "(X == str? && marked(Grade, tuple<X, i64, bool>)) || (X == str && ok_str(X))";
    let by_operand = format!(
        "operator via<T, U>(t: T, u: U) -> bool\n\
         impl const fn via<X>(t: X, u: list<X>) -> bool\n    requires {tied} => true\n\
         impl const fn via(t: str, u: list<str?>) -> bool => true\n"
    );
    let by_result = format!(
        "operator via<T, R>(t: T) -> tuple<R>\n\
         impl const fn via<X>(t: X) -> tuple<str?>\n    requires {tied} => (null,)\n\
         impl const fn via(t: str) -> tuple<str> => (t,)\n"
    );
    for (via, asked) in [
        (by_operand.as_str(), "via(A, list<str?>)"),
        (by_result.as_str(), "via(A) -> tuple<A>"),
    ] {
        let checked = describe_via(via, asked, "str?");
        assert!(no_candidate(&checked), "{asked}: {}", checked.report);
        let checked = describe_via(via, asked, "str");
        assert!(!checked.rejected, "{asked}: {}", checked.report);
    }
}

/// GEN-5 A6, GEN-13, GEN-16: the replay must fit the omitted default
/// to the type it binds, even if another disjunct answers that reading.
#[test]
fn a_nested_tie_replay_checks_the_resolved_type_of_an_omitted_default() {
    let tied = tied_or("X == str?", "X == str");
    let via = |default_type: &str| {
        format!(
            "operator via<T>(t: T) -> bool\n\
             impl const fn via<X, const fallback: {default_type} = null>(t: X) -> bool\n    \
                 requires {tied} => true\n\
             impl const fn via(t: str) -> bool => true\n"
        )
    };
    let checked = describe_via(&via("X"), "via(A)", "str?");
    assert!(no_candidate(&checked), "{}", checked.report);

    let checked = describe_via(&via("X?"), "via(A)", "str?");
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-5 A6, GEN-8, GEN-13: replay projects explicit type arguments
/// in a default too. Reading X as str makes accept<X>(null) fail.
#[test]
fn a_nested_tie_replay_projects_a_call_in_an_omitted_default() {
    let tied = tied_or("X == str?", "X == str");
    let via = |argument: &str| {
        format!(
            "const fn accept<T>(x: T) -> i64 => 1\n\
             operator via<T>(t: T) -> bool\n\
             impl const fn via<X, const fallback: i64 = accept<{argument}>(null)>(t: X) -> bool\n    \
                 requires {tied} => true\n\
             impl const fn via(t: str) -> bool => true\n"
        )
    };
    let checked = describe_via(&via("X"), "via(A)", "str?");
    assert!(no_candidate(&checked), "{}", checked.report);
    let checked = describe_via(&via("X?"), "via(A)", "str?");
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-3, GEN-5 A6, GEN-16: a parameter that only the candidate's
/// conditions bind, `K` of `K == T`, is bound by them at the read too.
/// Read, `K` is `str` and the second disjunct answers the read without
/// the tie. Where it is `K == i64` instead, the read holds only by the
/// tied `marked`, and the tie refuses it (#1886).
#[test]
fn a_nested_tie_is_judged_with_a_parameter_its_conditions_bind() {
    let via = |second: &str| {
        format!(
            "operator via<U>(t: U) -> bool\n\
             impl const fn via<T, K>(t: T) -> bool\n    \
                 requires K == T && ((T != i64 && marked(Grade, tuple<T, i64, bool>)) \
                 || ({second} && ok_str(K))) => true\n"
        )
    };
    for argument in ["str?", "str"] {
        let checked = describe_via(&via("K == str"), "via(A)", argument);
        assert!(!checked.rejected, "{argument}: {}", checked.report);
    }
    let checked = describe_via(&via("K == i64"), "via(A)", "str?");
    assert!(no_candidate(&checked), "{}", checked.report);
    let checked = describe_via(&via("K == i64"), "via(A)", "str");
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-5 A6, GEN-10, GEN-16: whether a requirement ties below itself
/// turns on the outer reads it is asked with, so a kept answer does not
/// tell it for others. The two passes of `outer_via` ask one `via` whole,
/// once with its result read and once not, and the verdict does not turn
/// on which pass comes first. Read, the pass of `tuple<str?>?` holds
/// without the tie, which answers the `any` (#1886). Under `each`, that
/// pass fails whole and its read answers it; beside `F == tuple<str>?`,
/// the relation fails whole on each pass. Either calls for the read
/// (#1832).
#[test]
fn a_kept_nested_tie_is_told_for_the_outer_reads_it_was_asked_with() {
    let via = |tied: &str| {
        format!(
            "operator via<T, R>(t: T) -> tuple<R>?\n\
             impl const fn via<T, R>(t: T) -> tuple<R>?\n    \
                 requires {tied} || (R == str? && ok_str(T)) => null\n\
             impl const fn via(t: str) -> tuple<str>? => null\n"
        )
    };
    let outer = |tied: &str, condition: &str| {
        format!(
            "{}operator outer_via<X, ...Ts>(x: X, rest: tuple<...Ts>) -> bool\n\
             impl const fn outer_via<X, ...Ts>(x: X, rest: tuple<...Ts>) -> bool\n    \
                 requires {condition} => true\n",
            via(tied)
        )
    };
    let guarded = "(R == str? && marked(Grade, tuple<T, i64, bool>))";
    let bare = "marked(Grade, tuple<T, i64, bool>)";
    for (tied, condition) in [
        (guarded, "any F in types(Ts) { via(X) -> F }"),
        (
            guarded,
            "any F in types(Ts) { via(X) -> F && F == tuple<str>? }",
        ),
        (bare, "each F in types(Ts) { via(X) -> F }"),
    ] {
        for asked in [
            "outer_via(A, tuple<tuple<A>?, tuple<str?>?>)",
            "outer_via(A, tuple<tuple<str?>?, tuple<A>?>)",
        ] {
            let checked = describe_via(&outer(tied, condition), asked, "str?");
            assert!(
                !checked.rejected,
                "{condition}, {asked}: {}",
                checked.report
            );
        }
    }
}

/// GEN-5 A6, GEN-16, GEN-17, ERR-12: a key of one pack can name an entry
/// of another. `Ts[k]` on a pass of `arg_keys(Ps)` is the `A` entry of
/// `Ts` once read, though `Ps` is not read, and its tie refuses the read
/// (#1903).
#[test]
fn a_nullable_tie_holds_in_an_entry_a_key_of_another_pack_names() {
    let marked = marked_tied_on("str?", "str");
    let check = |argument: &str| {
        module(&format!(
            "{marked}operator via<...Ps, ...Ts>(keys_of: tuple<...Ps>, rest: tuple<...Ts>) -> bool\n    \
                 requires each k in arg_keys(Ps) {{ marked(Grade, Ts[k]) }}\n\
             impl const fn via<...Ps, ...Ts>(keys_of: tuple<...Ps>, rest: tuple<...Ts>) -> bool => true\n\
             operator describe<A>(a: A) -> i64\n\
             impl const fn describe<A>(a: A) -> i64 requires via(tuple<i64, i64>, tuple<A, bool>) => 31\n\
             const fn use_it(a: {argument}) -> i64? => describe(a)\n"
        ))
    };
    let checked = check("str?");
    assert!(no_candidate(&checked), "{}", checked.report);
    let checked = check("str");
    assert!(!checked.rejected, "{}", checked.report);
}

/// ERR-15, GEN-5: readings that keep a `T?` whole are tried only while
/// they could read fewer results than one admitted. Ten `str?` read are
/// admitted with no result read, and no other reading is tried; where
/// none is admitted, trying each kept whole passes the compiler's bound
/// on a search for readings, which is reported (`type/reading.limit`).
#[test]
fn a_search_for_readings_kept_whole_is_bounded() {
    let join =
        |each: &dyn Fn(usize) -> String, by: &str| (0..10).map(each).collect::<Vec<_>>().join(by);
    let generics = join(&|i| format!("T{i}"), ", ");
    let parameters = join(&|i| format!("a{i}: T{i}"), ", ");
    let required = join(&|i| format!("fine(T{i})"), " && ");
    let given = join(&|i| format!("a{i}: str?"), ", ");
    let passed = join(&|i| format!("a{i}"), ", ");
    let check = |requirement: &str| {
        module(&format!(
            "operator fine<T>(t: T) -> bool\n\
             impl const fn fine(t: str) -> bool => true\n\
             operator lots<{generics}>({parameters}) -> i64 requires {requirement}\n\
             impl const fn lots<{generics}>({parameters}) -> i64 => 1\n\
             const fn use_it({given}) -> i64 => lots({passed})\n"
        ))
    };
    let checked = check(&required);
    assert!(!checked.rejected, "{}", checked.report);
    let checked = check(&format!("{required} && fine(i64)"));
    assert!(
        rejected_with(&checked, "type/reading.limit"),
        "{}",
        checked.report
    );
}

/// The `requires` of a `via` candidate whose generic is `X`: the first
/// disjunct ties on a `str?`, and `second` with `ok_str` answers once read.
fn tied_or(first: &str, second: &str) -> String {
    format!("({first} && marked(Grade, tuple<X, i64, bool>)) || ({second} && ok_str(X))")
}

/// GEN-5 A3, A5, GEN-6: the read call admits the candidate that
/// tied only where it fits that call as any candidate must. Read, `X` is
/// `str`: a variadic `u: ...list<X>` takes no `list<str?>`. The other
/// candidate answers the read, and the tie refuses it (#1886).
#[test]
fn a_nested_tie_holds_where_the_read_call_leaves_its_candidate_unfit() {
    let tied = tied_or("X == str?", "X == str");
    let via = format!(
        "operator via<T, U>(t: T, u: ...U) -> bool\n\
         impl const fn via<X>(t: X, u: ...list<X>) -> bool\n    requires {tied} => true\n\
         impl const fn via(t: str, u: ...list<str?>) -> bool => true\n"
    );
    let asked = "via(A, list<str?>)";
    let checked = describe_via(&via, asked, "str?");
    assert!(no_candidate(&checked), "{}", checked.report);
    let checked = describe_via(&via, asked, "str");
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-5 A5, TYPE-9, TYPE-10: the read call fits its operands as any
/// call does: a `list<str, 2>` to `list<X>`, an `atomic<str>` to `X`,
/// and an `atomic<tuple<str>>` to `tuple<X>`. Read, the second
/// disjunct answers it without the tie. With `X == i64` there instead, the
/// read holds only by the tied `marked`, and the tie refuses it (#1886).
#[test]
fn a_nested_tie_is_judged_at_a_read_call_that_converts_its_operands() {
    let cases = [
        (
            "operator via<T>(u: list<T>) -> bool\n\
             impl const fn via<X>(u: list<X>) -> bool\n    requires TIED => true\n",
            "via(list<A, 2>)",
        ),
        (
            "operator via<T, U>(t: T, u: U) -> bool\n\
             impl const fn via<X>(t: X, u: X) -> bool\n    requires TIED => true\n",
            "via(A, atomic<A>)",
        ),
        (
            "operator via<T, U>(t: T, u: U) -> bool\n\
             impl const fn via<X>(t: tuple<X>, u: tuple<X>) -> bool\n    requires TIED => true\n",
            "via(tuple<A>, atomic<tuple<A>>)",
        ),
    ];
    for (via, asked) in cases {
        let answered = via.replace("TIED", &tied_or("X != str", "X == str"));
        for argument in ["str?", "str"] {
            let checked = describe_via(&answered, asked, argument);
            assert!(!checked.rejected, "{asked}, {argument}: {}", checked.report);
        }
        let tied = via.replace("TIED", &tied_or("X != str", "X == i64"));
        let checked = describe_via(&tied, asked, "str?");
        assert!(no_candidate(&checked), "{asked}: {}", checked.report);
    }
}

/// GEN-2, GEN-5 A4, GEN-8: a requirement with no arrow asks of its
/// result what the call would, from the operands it is supplied: read,
/// `via(str)` asks for a `list<str>`, not the `list<str?>` of `via(str?)`.
/// The second disjunct answers the read without the tie; with `X == i64`
/// there instead, the tie refuses it (#1886).
#[test]
fn a_nested_tie_is_judged_at_the_result_the_read_call_asks_for() {
    let via = |second: &str| {
        format!(
            "operator via<T, const mode: i64 = 0>(t: T) -> list<T>\n\
             impl const fn via<X>(t: X) -> list<X>\n    requires {} => []\n",
            tied_or("X != str", second)
        )
    };
    for argument in ["str?", "str"] {
        let checked = describe_via(&via("X == str"), "via(A)", argument);
        assert!(!checked.rejected, "{argument}: {}", checked.report);
    }
    let checked = describe_via(&via("X == i64"), "via(A)", "str?");
    assert!(no_candidate(&checked), "{}", checked.report);
}

/// GEN-5, GEN-6, GEN-8: a candidate that gives a `str` is tried for the
/// success of a `result<str, error>` place, or of one made nullable, and
/// judged at the read call so too: its result is the read call's success,
/// with an arrow or without one, and binds `X` from it. Read, the second
/// disjunct answers the read without the tie; with `X == i64` there
/// instead, the tie refuses it. The last example contradicts its public result before
/// any call can supply a witness (GEN-6d).
#[test]
fn a_nested_tie_is_judged_at_the_success_a_result_place_asks_for() {
    let fixed = |second: &str, nullable: &str| {
        format!(
            "operator via<T>(t: T) -> result<str, error>{nullable}\n\
             impl const fn via<X>(t: X) -> str\n    requires {} => \"ok\"\n",
            tied_or("X != str", second)
        )
    };
    let generic = |second: &str, nullable: &str| {
        format!(
            "operator via<T, const mode: i64 = 0>(t: T) -> result<T, error>{nullable}\n\
             impl const fn via<X>(t: X) -> X\n    requires {} => t\n",
            tied_or("X != str", second)
        )
    };
    type Via = fn(&str, &str) -> String;
    for nullable in ["", "?"] {
        for (via, asked) in [
            (fixed as Via, "via(A)".to_string()),
            (fixed, format!("via(A) -> result<str, error>{nullable}")),
            (generic, "via(A)".to_string()),
            (generic, format!("via(A) -> result<A, error>{nullable}")),
        ] {
            for argument in ["str?", "str"] {
                let checked = describe_via(&via("X == str", nullable), &asked, argument);
                assert!(!checked.rejected, "{asked}, {argument}: {}", checked.report);
            }
            let checked = describe_via(&via("X == i64", nullable), &asked, "str?");
            assert!(no_candidate(&checked), "{asked}: {}", checked.report);
        }
    }
    let guaranteed = format!(
        "operator via<T, U>(t: T, u: U) -> result<T, error>\n\
         impl const fn via<X, Y>(t: X, u: Y) -> Y\n    requires {} => u\n\
         impl const fn via<Z>(t: str, u: Z) -> result<Z, error> => ok(u)\n",
        tied_or("X == str?", "X == str")
    );
    let checked = describe_via(&guaranteed, "via(A, str?) -> result<str?, error>", "str?");
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "operator/impl.result"),
        "{}",
        checked.report
    );
}

/// GEN-5 A5, GEN-10: a value pack takes its operands as the read call
/// supplies them, whatever the result asks of it: read, `via<X, ...Us>`
/// takes `Us = (str, str?)`, which gives no `tuple<str, str>?`, and the
/// other candidate answers the read. The tie refuses it, and with `a` a
/// `str` the call is accepted (#1886).
#[test]
fn a_nested_tie_holds_where_a_value_pack_takes_its_operands_as_read() {
    let via = "operator via<R, T, ...Vs>(t: T, items: ...Vs) -> R\n\
         impl const fn via<X, ...Us>(t: X, items: ...Us) -> tuple<...Us>?\n    \
             requires (X == str? && marked(Grade, tuple<X, i64, bool>)) \
             || (X == str && ok_str(X) && each E in types(Us) { E == str }) => null\n\
         impl const fn via<...Ws>(t: str, items: ...Ws) -> tuple<str, str>?\n    \
             requires any E in types(Ws) { E == str? } => null\n";
    let asked = "via(A, A, str?) -> tuple<A, A>?";
    let checked = describe_via(via, asked, "str?");
    assert!(no_candidate(&checked), "{}", checked.report);
    let checked = describe_via(via, asked, "str");
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-5k, TYPE-3, TYPE-14: a nullable struct given to the nullable of a
/// struct it inherits from is taken whole, widened. GEN-5l: a candidate
/// that takes it as the type it is comes first.
#[test]
fn a_nullable_struct_is_taken_whole_as_its_ancestors_nullable() {
    let candidates = [
        (["Dog", "Animal?"], "Animal?"),
        (["Animal", "Animal?"], "Animal?"),
        (["Dog", "any"], "any"),
        (["Animal", "Dog?"], "Dog?"),
        (["Dog?", "Animal?"], "Dog?"),
        (["T", "Animal?"], "T"),
        (["T?", "Animal?"], "T?"),
    ];
    // The first pairs, in which one candidate reads the Dog.
    const READ: usize = 4;
    let mut text = String::from(
        "abstract struct Animal { name: str }\n\
         struct Dog : Animal { age: i64 }\n\
         const fn found() -> result<i64, error> => ok(1)\n",
    );
    let mut body = String::new();
    for (index, ([first, second], _)) in candidates.iter().enumerate() {
        // Each order of declaration, alone; and beside a `result` read where
        // both candidates take the operand whole. Beside one, a candidate
        // that reads it is not outranked yet (GEN-5k, #2327).
        for (order, types) in [[first, second], [second, first]].iter().enumerate() {
            let name = format!("o{index}_{order}");
            text += &format!("operator {name}<N, T>(n: N, value: T) -> str\n");
            for ty in *types {
                let generics = if ty.starts_with('T') { "<T>" } else { "" };
                text += &format!(
                    "impl const fn {name}{generics}(n: i64, value: {ty}) -> str => \"\"\n"
                );
            }
            body += &format!("    let a{index}_{order} = {name}(1, d)\n");
            if index >= READ {
                body += &format!("    let b{index}_{order} = {name}(found(), d)\n");
            }
        }
    }
    let checked = module(&format!("{text}const fn calls(d: Dog?) {{\n{body}}}\n"));
    let wanted: Vec<_> = (candidates.iter().enumerate())
        .flat_map(|(index, (_, ty))| {
            let calls: &[_] = if index < READ { &[0, 1] } else { &[0, 0, 1, 1] };
            (calls.iter()).map(move |order| format!("o{index}_{order}(i64, {ty})"))
        })
        .collect();
    let mut calls = selected(&checked, "calls");
    calls.retain(|call| call.starts_with('o'));
    assert_eq!(calls, wanted, "{}", checked.report);
    assert!(!checked.report.contains("error["), "{}", checked.report);
}

/// GEN-6h, FN-15: a legal constant or mutable place can witness a tie.
#[test]
fn modifiers_and_overlapping_type_guards_allow_tie_witnesses() {
    for text in [
        CROSS.replace(") ->", ", const n: i64) ->"),
        CROSS.replace("fn amb<B>(a:", "fn amb<B>(var a:"),
        "struct Round { radius: f64 }
struct Square { side: f64 }
struct Other { size: i64 }
operator kind<T>(value: T) -> i64
impl const fn kind<T>(value: T) -> i64 requires T in {Round, Square} => 1
impl const fn kind<T>(value: T) -> i64 requires T in {Round, Other} => 2"
            .to_string(),
    ] {
        let checked = module(&text);
        assert!(!checked.rejected, "{}", checked.report);
        assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
    }
}

/// GEN-6e, GEN-6h: the option selecting both candidates is a generic value.
#[test]
fn a_shared_option_value_witnesses_a_tie() {
    let text = "operator p(v: i64) -> i64
impl const fn p<const z: i64>(v: i64) -> i64 requires z in {1, 2} => 1
impl const fn p<const z: i64>(v: i64) -> i64 requires z in {2, 3} => 2";
    let checked = module(text);
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(warnings(&checked).len(), 2, "{}", checked.report);
    assert_ambiguous(&module(&format!(
        "{text}\nconst fn call_it() -> i64 => p(1, z: 2)"
    )));
    let disjoint = module(&text.replace("{2, 3}", "{3, 4}"));
    assert!(disjoint.findings.is_empty(), "{}", disjoint.report);
}

/// GEN-5: a value candidate and a temporal candidate can tie in a graph.
#[test]
fn a_mixed_role_tie_describes_both_as_candidates() {
    let checked = module(
        r#"operator g<T>(value: T) -> str
@suppress_warning("operator.candidates_tie")
impl const fn g(value: tuple<i64?, i64>) -> str => "value"
@suppress_warning("operator.candidates_tie")
impl fn g(value: tuple<i64, i64?>) -> str => "graph"
export fn exact() -> str => g((1, 2))"#,
    );
    let [finding] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(finding.code, "operator/operator.ambiguous");
    assert_eq!(finding.primary, "g");
    assert!(
        finding.message.starts_with("2 candidates of operator"),
        "{}",
        checked.report
    );
}

/// GEN-6e, GEN-6h.2. The declaration warning needs a call that supplies
/// both required generic options together.
#[test]
fn two_required_generic_options_can_tie() {
    for (guard, value) in [("", "false"), (" requires a && b", "true")] {
        check_boolean_tie(
            "const a: bool, const b: bool",
            guard,
            &format!("a: {value}, b: {value}"),
        );
    }
}

const EIGHT_BOOLEAN_OPTIONS: &str = "const a: bool, const b: bool, const c: bool, const d: bool, const e: bool, const f: bool, const g: bool, const h: bool";

/// GEN-6e.4, GEN-6f.3, GEN-6h.2: comparisons with constants test
/// required options. Opposite guards on h cannot tie.
#[test]
fn equality_bound_options_leave_only_one_required_input() {
    let common =
        " requires b == true && c == true && d == true && e == true && f == true && g == true";
    let supplied = "a: false, b: true, c: true, d: true, e: true, f: true, g: true";
    for (one, two) in [(true, false), (false, true)] {
        let declarations = format!(
            "operator pick(x: i64) -> i64\n\
             impl const fn pick<{EIGHT_BOOLEAN_OPTIONS}>(x: i64) -> i64{common} && h == {one} => 1\n\
             impl const fn pick<{EIGHT_BOOLEAN_OPTIONS}>(x: i64) -> i64{common} && h == {two} => 2\n"
        );
        let checked = module(&format!(
            "{declarations}const fn use_pick() -> i64 => pick{{a: false}}(1)\n"
        ));
        assert!(warnings(&checked).is_empty(), "{}", checked.report);
        assert!(no_candidate(&checked), "{}", checked.report);
        let accepted = module(&format!(
            "{declarations}test picks {{\n    assert pick{{{supplied}, h: {one}}}(1) == 1\n    assert pick{{{supplied}, h: {two}}}(1) == 2\n}}\n"
        ));
        assert!(accepted.judged().is_empty(), "{}", accepted.report);
    }
}

/// GEN-3c, GEN-6h.2. Each candidate needs the other's inferred key
/// explicitly. Neither seven-key product can supply both.
#[test]
fn complementary_equalities_can_require_both_keys() {
    for (guard, c) in [("", "false"), (" && c", "true")] {
        let a = format!(" requires a == true{guard}");
        let b = format!(" requires b == true{guard}");
        let left = (EIGHT_BOOLEAN_OPTIONS, a.as_str());
        let right = (EIGHT_BOOLEAN_OPTIONS, b.as_str());
        for (one, two) in [(left, right), (right, left)] {
            check_guarded_tie(
                one,
                two,
                &format!(
                    "a: true, b: true, c: {c}, d: false, e: false, f: false, g: false, h: false"
                ),
            );
        }
    }
}

/// GEN-6h.2. All eight Booleans must be true. The complete set
/// of 256 assignments fits if incomplete calls wait their turn.
#[test]
fn a_tie_can_require_the_last_complete_boolean_assignment() {
    check_boolean_tie(
        EIGHT_BOOLEAN_OPTIONS,
        " requires a && b && c && d && e && f && g && h",
        "a: true, b: true, c: true, d: true, e: true, f: true, g: true, h: true",
    );
}

/// GEN-6h.2. The first 256 binary combinations all leave i false.
#[test]
fn a_late_required_option_can_expose_a_tie() {
    check_boolean_tie(
        "const a: bool, const b: bool, const c: bool, const d: bool, const e: bool, const f: bool, const g: bool, const h: bool, const i: bool",
        " requires i == true",
        "a: false, b: false, c: false, d: false, e: false, f: false, g: false, h: false, i: true",
    );
}

/// GEN-6e.4, GEN-6h.2. All required-only calls fail the guard.
/// An explicit option can override the default on a complete call.
#[test]
fn a_guard_can_require_overriding_a_default_before_the_product_is_exhausted() {
    check_boolean_tie(
        "const a: bool, const b: bool, const c: bool, const d: bool, const e: bool, const f: bool, const g: bool, const h: bool, const z: bool = false",
        " requires z",
        "a: false, b: false, c: false, d: false, e: false, f: false, g: false, h: false, z: true",
    );
}

/// GEN-6h.2. The guard needs two options together, whether i is
/// first in declaration order or beyond the first 256 combinations.
#[test]
fn a_guard_can_require_two_options_in_either_declaration_order() {
    for options in [
        "const i: bool, const a: bool, const b: bool, const c: bool, const d: bool, const e: bool, const f: bool, const g: bool, const h: bool",
        "const a: bool, const b: bool, const c: bool, const d: bool, const e: bool, const f: bool, const g: bool, const h: bool, const i: bool",
    ] {
        check_boolean_tie(
            options,
            " requires i && a",
            "i: true, a: true, b: false, c: false, d: false, e: false, f: false, g: false, h: false",
        );
    }
}

/// GEN-6h.2. A hint that repeats z's default must leave the full
/// 256 trials available for the required options.
#[test]
fn an_existing_default_leaves_room_for_the_last_boolean_assignment() {
    check_boolean_tie(
        "const a: bool, const b: bool, const c: bool, const d: bool, const e: bool, const f: bool, const g: bool, const h: bool, const z: bool = true",
        " requires z && a && b && c && d && e && f && g && (h || !a)",
        "a: true, b: true, c: true, d: true, e: true, f: true, g: true, h: true",
    );
}

/// GEN-6e.4, GEN-6h.2. Either branch supplies the second true option,
/// even when a is outside the first 256 assignments of the first signature.
#[test]
fn a_disjunction_can_supply_a_late_options_partner() {
    let late = "const b: bool, const c: bool, const d: bool, const e: bool, const f: bool, const g: bool, const h: bool, const i: bool, const a: bool";
    let early = "const a: bool, const b: bool, const c: bool, const d: bool, const e: bool, const f: bool, const g: bool, const h: bool, const i: bool";
    for (left, right) in [(late, late), (late, early), (early, late)] {
        check_boolean_tie_orders(
            left,
            right,
            " requires a && (b || c)",
            "a: true, b: true, c: false, d: false, e: false, f: false, g: false, h: false, i: false",
        );
    }
}

/// GEN-6e.4, GEN-6h.2. The required product alone never overrides z or w.
#[test]
fn a_disjunction_can_override_a_default_with_a_required_option() {
    check_boolean_tie(
        "const a: bool, const b: bool, const z: bool = false, const w: bool = false",
        " requires a && (z || w)",
        "a: true, b: false, z: true",
    );
}

/// GEN-6h.2. Repeating the same branch twelve times must leave
/// room for the disjunction that requires an explicit override.
#[test]
fn repeated_branches_keep_the_final_option_choices() {
    for (prefix, branch) in [
        ("", "(a || a)"),
        ("a && ", "(a || (a))"),
        ("a && ", "(((a)) || a)"),
    ] {
        let repeated = [branch; 12].join(" && ");
        check_boolean_tie(
            "const a: bool, const b: bool, const z: bool = false, const w: bool = false",
            &format!(" requires {prefix}{repeated} && (z || w)"),
            "a: true, b: false, z: true",
        );
    }
}

/// GEN-6h.2. Neither disjunction is satisfied by the defaults.
/// One override from each is needed in the same call.
#[test]
fn a_tie_can_require_two_disjunctions_to_override_defaults_together() {
    check_boolean_tie(
        "const a: bool, const b: bool, const z: bool = false, const w: bool = false, const p: bool = false, const q: bool = false",
        " requires a && (z || w) && (p || q)",
        "a: true, b: false, z: true, p: true",
    );
}

/// GEN-6f.3, GEN-6h.2. Each candidate needs an override from a separate
/// guard. Opposite defaults for t must both survive the joint override.
#[test]
fn separate_guards_can_require_joint_overrides() {
    let options = "const z: bool = false, const w: bool = false, const p: bool = false, const q: bool = false";
    let with_true = format!("{options}, const t: bool = true");
    let with_false = format!("{options}, const t: bool = false");
    // GEN-6h.2: these unrelated defaults have 242 nonempty
    // combinations. Leave room for the other pair in either order.
    let unrelated = "const a: bool = false, const b: bool = false, const c: bool = false, const d: bool = false, const e: bool = false";
    let disjoint = [(unrelated, " requires a"), (unrelated, " requires !a")];
    let arguments = "z: true, p: true";
    for [left, right] in [
        [(options, " requires z || w"), (options, " requires p || q")],
        [
            (with_true.as_str(), " requires t && (z || w)"),
            (with_false.as_str(), " requires !t && (p || q)"),
        ],
    ] {
        for (one, two) in [(left, right), (right, left)] {
            check_guarded_tie(one, two, arguments);
        }
        check_tie_with_unrelated_pair([left, right], disjoint, arguments);
    }
}

/// GEN-6h.2. The unrelated joint product has 256 calls, none of which
/// can satisfy both guards. The four z,w calls must still get a turn.
#[test]
fn small_required_product_precedes_unrelated_joint_product() {
    let tied = [("const z: bool, const w: bool", " requires z && w"); 2];
    let options = format!("{EIGHT_BOOLEAN_OPTIONS}, const i: bool, const j: bool");
    let disjoint = [
        (options.as_str(), " requires a == true && c"),
        (options.as_str(), " requires b == true && !c"),
    ];
    check_tie_with_unrelated_pair(tied, disjoint, "z: true, w: true");
}

/// GEN-6h.2. The two opposing guards have 128 alternatives each.
/// Both whole z,w guards must get a turn before those arms exhaust the budget.
#[test]
fn whole_guards_precede_unrelated_alternatives() {
    let tied = [("const z: bool, const w: bool", " requires z && w"); 2];
    let alternatives = ('b'..='h')
        .map(|key| format!("({key} || !{key})"))
        .collect::<Vec<_>>()
        .join(" && ");
    let yes = format!(" requires a && {alternatives}");
    let no = format!(" requires !a && {alternatives}");
    let disjoint = [
        (EIGHT_BOOLEAN_OPTIONS, yes.as_str()),
        (EIGHT_BOOLEAN_OPTIONS, no.as_str()),
    ];
    check_tie_with_unrelated_pair(tied, disjoint, "z: true, w: true");
}

/// GEN-6h.2. The integer seed and its 16 × 16 changes alone exceed
/// the budget. The first Boolean branch supplies both z and w.
#[test]
fn guard_alternatives_share_trials_with_single_key_changes() {
    let tied = [(
        "const z: bool, const w: bool, const y: bool",
        " requires z && (w || y)",
    ); 2];
    let options = (1..=16)
        .map(|index| format!("const k{index}: i64"))
        .collect::<Vec<_>>()
        .join(", ");
    let membership = "k1 in {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16}";
    let yes = format!(" requires {membership}");
    let no = format!(" requires !({membership})");
    let disjoint = [
        (options.as_str(), yes.as_str()),
        (options.as_str(), no.as_str()),
    ];
    check_tie_with_unrelated_pair(tied, disjoint, "z: true, w: true, y: false");
}

/// GEN-6h.2. Both products fit separately, but the 128 unrelated
/// calls would leave too few trials to reach g and h together.
#[test]
fn guard_proposals_precede_competing_required_products() {
    let tied = [(EIGHT_BOOLEAN_OPTIONS, " requires g && h"); 2];
    let options = "const p: bool, const q: bool, const r: bool, const s: bool, const t: bool, const u: bool, const v: bool";
    let disjoint = [(options, " requires p"), (options, " requires !p")];
    check_tie_with_unrelated_pair(
        tied,
        disjoint,
        "a: false, b: false, c: false, d: false, e: false, f: false, g: true, h: true",
    );
}

fn check_tie_with_unrelated_pair(
    tied: [(&str, &str); 2],
    disjoint: [(&str, &str); 2],
    arguments: &str,
) {
    for (first, second, expected) in [
        (disjoint, tied, ["m.hgl:5", "m.hgl:6"]),
        (tied, disjoint, ["m.hgl:3", "m.hgl:4"]),
    ] {
        check_guarded_candidates(first.into_iter().chain(second), arguments, expected);
    }
}

/// GEN-6h.2. Both defaults already satisfy the last disjunction.
/// A failed override must leave room for the last required assignment.
#[test]
fn an_optional_hint_cannot_displace_the_last_required_assignment() {
    check_boolean_tie(
        "const a: bool, const b: bool, const c: bool, const d: bool, const e: bool, const f: bool, const g: bool, const h: bool, const z: bool = false, const w: bool = false",
        " requires a && b && c && d && e && f && g && (h || !a) && (!z || w)",
        "a: true, b: true, c: true, d: true, e: true, f: true, g: true, h: true",
    );
}

/// GEN-6f.3, GEN-6h.2. Each omitted option would exclude one candidate.
#[test]
fn different_defaults_can_require_both_options_to_be_explicit() {
    let left = "const a: bool = true, const b: bool = false";
    let right = "const a: bool = false, const b: bool = true";
    for (first, second) in [(left, right), (right, left)] {
        check_boolean_tie_orders(first, second, " requires a && b", "a: true, b: true");
    }
}

/// GEN-6f.3, GEN-6h.2. Only omission lets each guard read its own z.
/// The required options alone fill the entire 256-call budget.
#[test]
fn opposite_defaults_can_tie_only_when_omitted() {
    let required = EIGHT_BOOLEAN_OPTIONS;
    let guard = "a && b && c && d && e && f && g && h";
    let left = format!("{required}, const z: bool = true");
    let right = format!("{required}, const z: bool = false");
    let positive = format!(" requires z && {guard}");
    let negative = format!(" requires !z && {guard}");
    let first = (left.as_str(), positive.as_str());
    let second = (right.as_str(), negative.as_str());
    for (one, two) in [(first, second), (second, first)] {
        check_guarded_tie(
            one,
            two,
            "a: true, b: true, c: true, d: true, e: true, f: true, g: true, h: true",
        );
    }
}

/// GEN-6h.2. The hints repeat single changes. Counting them twice
/// would exhaust the budget before assignment 236.
#[test]
fn repeated_guard_probes_leave_room_for_a_late_combination() {
    check_boolean_tie(
        "const a: bool, const b: bool, const c: bool, const d: bool, const e: bool, const f: bool, const g: bool, const h: bool, const i: bool",
        " requires (c && d && f && g && h) || (i && a)",
        "a: false, b: false, c: true, d: true, e: false, f: true, g: true, h: true, i: false",
    );
}

fn check_boolean_tie(options: &str, guard: &str, arguments: &str) {
    check_boolean_tie_orders(options, options, guard, arguments);
}

fn check_boolean_tie_orders(left: &str, right: &str, guard: &str, arguments: &str) {
    check_guarded_tie((left, guard), (right, guard), arguments);
}

/// GEN-6h.2. Check the warnings before adding the ambiguous call.
fn check_guarded_tie(left: (&str, &str), right: (&str, &str), arguments: &str) {
    check_guarded_candidates([left, right], arguments, ["m.hgl:3", "m.hgl:4"]);
}

fn check_guarded_candidates<'a>(
    candidates: impl IntoIterator<Item = (&'a str, &'a str)>,
    arguments: &str,
    expected: [&str; 2],
) {
    let mut declarations = String::from("operator pick(x: i64) -> i64\n");
    for (index, (options, guard)) in candidates.into_iter().enumerate() {
        declarations.push_str(&format!(
            "impl const fn pick<{options}>(x: i64) -> i64{guard} => {}\n",
            index + 1
        ));
    }
    let checked = module(&declarations);
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert_eq!(warnings(&checked), expected, "{}", checked.report);
    let called = module(&format!(
        "{declarations}const fn use_pick() -> i64 => pick{{{arguments}}}(1)\n"
    ));
    assert_eq!(called.front_end_errors, 0, "{}", called.report);
    assert_ambiguous(&called);
}
