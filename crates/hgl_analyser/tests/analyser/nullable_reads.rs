//! GEN-5k (R4) in the analyser: a candidate that takes every `T?` operand
//! whole, beside one that reads the T of one (ERR-12), in a call that
//! reads a `result` too (ERR-15).

use crate::common::{module, selected};

/// `body` in a value function whose `limit` is an `i64?` and whose
/// `looked_up(7)` is a `result<i64, error>`.
fn calls(operators: &str, body: &str) -> crate::common::Checked {
    module(&format!(
        "const fn looked_up(id: i64) -> result<i64, error> => ok(id)\n\
         {operators}\
         const fn calls(limit: i64?) {{\n{body}\n}}\n"
    ))
}

const GENERIC: &str = "operator noted<A, B>(id: A, limit: B) -> str\n\
     impl const fn noted<T>(id: i64, limit: T) -> str => \"whole\"\n\
     impl const fn noted(id: i64, limit: i64) -> str => \"read\"\n";

const NULLABLE: &str = "operator noted<A, B>(id: A, limit: B) -> str\n\
     impl const fn noted(id: i64, limit: i64?) -> str => \"whole\"\n\
     impl const fn noted(id: i64, limit: i64) -> str => \"read\"\n";

/// GEN-5k, condition 1: both candidates read the one `result`, so R1
/// leaves both, and R4 stands before R6.
#[test]
fn a_nullable_taken_whole_outranks_a_read_beside_a_result() {
    let body = "    let a = noted(7, limit)\n    let b = noted(looked_up(7), limit)";
    let checked = calls(GENERIC, body);
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["noted(i64, T)"; 2]);

    let checked = calls(NULLABLE, body);
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["noted(i64, i64?)"; 2]);
}

/// GEN-5d, FN-6: in composition a candidate that would read a connection is
/// no candidate, whether the call gives a result beside it or not.
#[test]
fn a_nullable_connection_is_taken_whole_beside_a_result() {
    let checked = module(&format!(
        "{GENERIC}fn calls(id: i64, limit: i64?) -> str => noted(id, limit)\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["lifted noted(i64, T)"]);
}

/// GEN-5f: R1 stands before R4. The candidate that takes the `result`
/// whole is selected, though it reads the `i64?`.
#[test]
fn fewer_result_reads_stand_before_a_nullable_taken_whole() {
    let checked = calls(
        "operator noted<A, B>(id: A, limit: B) -> str\n\
         impl const fn noted(id: result<i64, error>, limit: i64) -> str => \"one\"\n\
         impl const fn noted(id: i64, limit: i64?) -> str => \"two\"\n",
        "    let a = noted(looked_up(7), limit)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["noted(result<i64, error>, i64)"]
    );
}

/// GEN-5k: "Between two that each read one, this step prefers neither",
/// however many each reads: R6 then ties the crossed pair, and prefers
/// the concrete candidate that reads both.
#[test]
fn candidates_that_each_read_a_nullable_are_not_parted_by_it() {
    let declared = |second: &str| {
        format!(
            "operator noted<I, A, B>(id: I, a: A, b: B) -> str\n\
             impl const fn noted<T>(id: i64, a: i64, b: T) -> str => \"first\"\n\
             impl const fn noted{second} -> str => \"second\"\n"
        )
    };
    let body = "    let a = noted(looked_up(7), limit, limit)";
    let checked = calls(&declared("<T>(id: i64, a: T, b: i64)"), body);
    let errors: Vec<_> = (checked.findings.iter())
        .map(|found| found.code.as_str())
        .filter(|code| !code.starts_with("warning/"))
        .collect();
    assert_eq!(
        errors,
        ["operator/operator.ambiguous"],
        "{}",
        checked.report
    );

    let checked = calls(&declared("(id: i64, a: i64, b: i64)"), body);
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["noted(i64, i64, i64)"]);
}

/// GEN-5k, GEN-2: a candidate's own parameters bind the `T?` whole where
/// it can take it so, though another of them binds what the `result` holds.
#[test]
fn a_generic_candidate_keeps_a_nullable_whole_beside_a_result() {
    for (requires, second, arguments) in [
        ("", "d: T", "limit, limit"),
        (" requires C != str", "d: i64", "limit, 1"),
    ] {
        let checked = calls(
            &format!(
                "operator noted<A, B, C, D>(a: A, b: B, c: C, d: D) -> str{requires}\n\
                 impl const fn noted<S, T>(a: S, b: S, c: T, {second}) -> str => \"whole\"\n\
                 impl const fn noted(a: i64, b: i64, c: i64, d: i64) -> str => \"read\"\n"
            ),
            &format!("    let a = noted(looked_up(7), 7, {arguments})"),
        );
        assert!(checked.findings.is_empty(), "{}", checked.report);
        let last = &second[3..];
        assert_eq!(
            selected(&checked, "calls"),
            [format!("noted(S, S, T, {last})")]
        );
    }
}

/// GEN-5e: R4 stands before R5. Widening the `T?` to `any` takes it
/// whole, and outranks a read of it whatever R5 would prefer elsewhere.
#[test]
fn a_nullable_widened_to_any_outranks_a_read() {
    let checked = calls(
        "operator noted<A, B>(id: A, limit: B) -> str\n\
         impl const fn noted(id: any, limit: any) -> str => \"whole\"\n\
         impl const fn noted(id: i64, limit: i64) -> str => \"read\"\n\
         operator kept<A, B>(id: A, limit: B) -> str\n\
         impl const fn kept(id: i64, limit: any) -> str => \"whole\"\n\
         impl const fn kept(id: i64, limit: i64) -> str => \"read\"\n",
        "    let a = noted(7, limit)\n    let b = kept(looked_up(7), limit)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["noted(any, any)", "kept(i64, any)"]
    );
}

/// GEN-5k: R4 asks whether every `T?` is taken whole, and no more, so a
/// parameter more does not double the readings tried. Each of the nine is
/// used twice, and the `result` is read in every reading of the call.
#[test]
fn many_nullables_are_kept_whole_beside_a_result() {
    let list = |write: &dyn Fn(usize) -> String| (0..9).map(write).collect::<String>();
    let public = list(&|n| format!(", A{n}, B{n}"));
    let inputs = list(&|n| format!(", a{n}: A{n}, b{n}: B{n}"));
    let own = list(&|n| format!(", T{n}"));
    let pairs = list(&|n| format!(", a{n}: T{n}, b{n}: T{n}"));
    let types = list(&|n| format!(", T{n}, T{n}"));
    let given = list(&|_| ", limit, limit".to_string());
    // A declared type reads the `result`, or the other argument of its own
    // parameter does. In the last call that argument is read too.
    for (first, second) in [("i64", "7"), ("S", "7"), ("S", "limit")] {
        let checked = calls(
            &format!(
                "operator lots<R, Q{public}>(r: R, q: Q{inputs}) -> str\n\
                 impl const fn lots<S{own}>(r: {first}, q: S{pairs}) -> str => \"\"\n"
            ),
            &format!("    let a = lots(looked_up(7), {second}{given})"),
        );
        assert!(checked.findings.is_empty(), "{}", checked.report);
        assert_eq!(
            selected(&checked, "calls"),
            [format!("lots({first}, S{types})")]
        );
    }
}

/// GEN-5k, ERR-15, CTRL-10: reading the result still leaves both
/// inline conditionals whole, just like the equivalent local bindings.
#[test]
fn inline_nullables_are_kept_whole_beside_a_result() {
    let checked = module(
        r#"operator combine<U, V, T>(r: U, v: V, a: T, b: T) -> T
impl const fn combine<U, V, T>(r: U, v: V, a: T, b: T) -> T requires U == V => a
const fn calls(r: result<i64, error>, extra: bool) {
    let x = if extra { 1 }
    let y = if extra { 2 }
    let named = combine(r, 10, x, y)
    let inline = combine(r, 10, if extra { 1 }, if extra { 2 })
}
"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let locals = crate::common::locals(&checked, "calls");
    assert!(
        locals.ends_with(&["named: i64?".to_string(), "inline: i64?".to_string()]),
        "{locals:?}"
    );
}
