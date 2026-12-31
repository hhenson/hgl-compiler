//! The order the header and phase passes report in, once they read the
//! body tree (#1439): `forms`, then `phases`' checks, then `signatures`
//! with the law checks, each in written order. A declaration the parser recovered is
//! held to every pass that can still read it.

use hgl_analyser::analyse;
use hgl_diagnostics::Diagnostics;
use hgl_source::SourceMap;

/// The analyser's diagnostics for `text`, as `line:column code rule`, in
/// the order the passes emit them: the front end's are left out.
fn emitted(text: &str) -> Vec<String> {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let parsed = crate::common::with_core(&mut sources, text, &mut diagnostics);
    let front_end = diagnostics.len();
    analyse(&parsed, &mut diagnostics);
    diagnostics.as_slice()[front_end..]
        .iter()
        .map(|diagnostic| {
            let source = sources.file(diagnostic.primary.file);
            format!(
                "{} {} {}",
                source.line_col(diagnostic.primary.span.start),
                diagnostic.code.as_str(),
                diagnostic.rule.unwrap_or("-")
            )
        })
        .collect()
}

/// A recovered temporal declaration and a value function, each with
/// faults for `forms` (FN-18, FN-8, LEX-7), `phases` (SOURCE-1, TIME-5,
/// RUN-6, FN-1) and `signatures` (FN-16), and an operator and a function
/// with faults for the law checks (GEN-9, GEN-18): each pass reports in
/// written order, and the passes in the order analysis runs them, after
/// resolution (UNIT-10).
#[test]
fn the_header_and_phase_passes_keep_their_order() {
    let text = concat!(
        "module m\n",
        "fn bad<...Ts>{ref c: i64}(xs: ...{Nope} = 1, y: i64, ref s: signal) -> i64 {\n",
        "    state n: i64 = 9223372036854775808\n",
        "    start {}\n",
        "    let z = (9223372036854775808\n",
        "    start {}\n",
        "    when s { yield 1s: 1 }\n",
        "    inject run_config\n",
        "}\n",
        "const fn pure(var v: i64, ref w: i64) -> i64 {\n",
        "    state k: i64 = -9223372036854775808\n",
        "    let f = fn(q) => { state inner: i64 = 0\n q }\n",
        "    v + 1\n",
        "}\n",
        "operator combine<T>(a: T, b: T) -> T properties<i64, i64> { associative, associative }\n",
        "const fn lawful(f: const fn(i64, i64) -> i64, n: i64) -> i64 requires associative(n) => f(n, n)\n",
    );
    assert_eq!(
        emitted(text),
        [
            // Resolution.
            "2:35 name.unknown UNIT-10",
            // `forms`.
            "2:41 pack.default FN-8",
            "2:35 pack.undeclared FN-8",
            "2:46 pack.order FN-8",
            "2:58 pack.order FN-8",
            "2:15 parameter.configuration FN-18",
            "3:20 number.integer_range LEX-7",
            "5:14 number.integer_range LEX-7",
            // `phases`' checks.
            "2:15 source.input SOURCE-1",
            "2:27 source.input SOURCE-1",
            "2:46 source.input SOURCE-1",
            "2:54 source.input SOURCE-1",
            "7:5 source.when SOURCE-1",
            "5:5 source.statement SOURCE-1",
            "6:5 node.duplicate_hook TIME-5",
            "8:5 node.declaration_order TIME-5",
            "8:12 inject.position RUN-6",
            "11:5 node.in_value_function FN-1",
            "12:24 node.in_value_function FN-1",
            // `signatures`: the law checks, then the marks.
            "17:71 type.mismatch GEN-18",
            "16:54 property.duplicate GEN-9",
            "16:74 property.duplicate GEN-9",
            "2:54 ref.position FN-16",
            "10:27 ref.position FN-16",
            // The bodies.
            "12:13 function.value FN-17",
        ]
    );
}
