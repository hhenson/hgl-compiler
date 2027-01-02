//! Programs with services, and what lowering reports of them. Tests of the
//! plans, of the meshes and of the timing of services share them.

use hgl_analyser::Program;
use hgl_diagnostics::Diagnostics;

use super::{PASSES, analysed};
use hgl_lower::instances::CallableLimits;

/// The limits that programs with services are lowered under (FN-17).
pub(crate) const LIMITS: CallableLimits = CallableLimits {
    size: 1000,
    total: usize::MAX,
    depth: 64,
    growth: 4,
};

/// The model of a market: its services and the adaptors that serve them.
pub(crate) const MARKET: (&str, &str) = (
    "market.hgl",
    include_str!("../../../src/tests/fixtures/services/market.hgl"),
);
/// The application that runs [`MARKET`].
pub(crate) const LIVE: (&str, &str) = (
    "live.hgl",
    include_str!("../../../src/tests/fixtures/services/live.hgl"),
);
/// The specification's example of a desk, whose tests bind its services.
pub(crate) const DESK: (&str, &str) = (
    "desk.hgl",
    include_str!("../../../../hgl_cli/tests/hgraph/fixtures/services/examples.services.desk.hgl"),
);

/// A module whose `N` and `M` are constants supplied by a native provider
/// (NATIVE-7), so the compiler does not work them out. A graph or an adaptor
/// called with `N` has an instance, which reads it, and one called with
/// `N + 1` has none (GEN-2, UNIT-13).
pub(crate) const UNMADE: &str = r#"module m
native const fn unknown_i64() -> i64
const N: i64 = unknown_i64()
const M: i64 = unknown_i64()
subscribe quotes(symbol: str) -> f64
subscribe lots<const K: i64>(symbol: str) -> f64
subscribe second<const K: i64>(symbol: str) -> f64
channel wire(send: i64) -> i64
operator score<T>(value: T, s: str) -> f64
impl fn score(value: i64, s: str) -> f64 => quotes(s)
fn all(keys: set<str>) -> dict<str, f64> { when { } }
operator opened<A, R>(value: A) -> R
impl const fn opened(value: i64) -> i64 => value
fn summed<T, const K: i64>(value: T) -> f64 requires opened(T) {
    let sum = opened(value) + opened(value)
    1.0 * K
}
fn negated<T, const K: i64>(value: T) -> f64 requires opened(T) {
    let less = -opened(value)
    1.0 * K
}
fn send<T>(event: T) { audit(1.0) }
fn sum<T>(a: T, b: T) -> T {
    audit(1.0)
    return a
}
const LIVE: bool = false
fn optional<const K: i64>(s: str) -> f64 => if LIVE { quotes(s) } else { 1.0 * K }
fn early<const K: i64>(s: str) -> f64 {
    if !LIVE { return 1.0 * K }
    return quotes(s)
}
fn times<const K: i64>(s: str) -> f64 => quotes(s) * K
fn outer<const K: i64>(s: str) -> f64 => times<K>(s)
fn plain<const K: i64>(s: str) -> f64 => 1.0 * K
fn lot<const K: i64>(s: str) -> f64 => lots<K>(s)
impl fn score<T>(value: T, s: str) -> f64 => 1.0
struct Lot { size: f64 }
publish audit(event: f64)
impl fn add_(lhs: Lot, rhs: Lot) -> f64 => quotes("a")
impl fn neg_(value: Lot) -> f64 => quotes("a")
operator pick<A, R>(value: A) -> R
impl fn pick(value: i64) -> i64 => value
impl fn pick<T>(value: T) -> str => "a"
fn scored<const K: i64>(s: str) -> f64 => score(7, s) * K
fn chosen<T, const K: i64>(value: T, s: str) -> f64 => score(pick(value), s) * K
fn once(f: fn(str) -> f64, s: str) -> f64 => f(s)
fn often<const K: i64>(f: fn(str) -> f64, s: str) -> f64 => f(s) * K
fn beside(f: fn(str) -> f64, s: str) -> f64 => f(s) + quotes(s)
fn picked(on: bool, s: str) -> f64 => if on { times<N + 1>(s) } else { 0.0 }
adaptor fix serves quotes { quotes = all(quotes.keys) }
adaptor log serves audit { }
adaptor fix_lots<const K: i64> serves lots<K> { lots = all(lots.keys) }
adaptor pair<const K: i64> serves lots<K>, second<K> {
    lots = all(lots.keys)
    second = all(second.keys)
}
adaptor pair_client<const K: i64> serves lots<K>, second<K> {
    let got = quotes("a")
    lots = all(lots.keys)
    second = all(second.keys)
}
adaptor fix_second<const K: i64> serves second<K> { second = all(second.keys) }
adaptor client<const K: i64> serves lots<K> {
    let got = quotes("a")
    lots = all(lots.keys)
}
adaptor sent<const K: i64> serves lots<K> {
    let got = wire(7)
    lots = all(lots.keys)
}
"#;

/// Each report of the admission of `files`: its code, its rule, the source
/// text it is at, and its message.
pub(crate) fn failures(files: &[(&str, &str)]) -> Vec<String> {
    reported(files, |program, diagnostics| {
        hgl_lower::admit(program, LIMITS, diagnostics);
    })
}

/// [`failures`], of the lowering of `files`.
pub(crate) fn reports(files: &[(&str, &str)]) -> Vec<String> {
    reported(files, |program, diagnostics| {
        hgl_lower::lower(program, LIMITS, PASSES, diagnostics);
    })
}

/// The reports that `stage` makes of `files`, each as [`failures`] gives it.
pub(crate) fn reported(
    files: &[(&str, &str)],
    stage: impl FnOnce(&Program, &mut Diagnostics),
) -> Vec<String> {
    let (sources, program) = analysed(files);
    let mut diagnostics = Diagnostics::new();
    stage(&program, &mut diagnostics);
    diagnostics
        .as_slice()
        .iter()
        .map(|report| {
            let at = report.primary;
            let written = sources.file(at.file).slice(at.span);
            let written = written.split_whitespace().collect::<Vec<_>>().join(" ");
            format!(
                "{} {} `{written}`: {}",
                report.code.as_str(),
                report.rule.unwrap_or("no rule"),
                report.message
            )
        })
        .collect()
}

/// `file` with `from` written as `to`.
pub(crate) fn with(file: (&'static str, &str), from: &str, to: &str) -> (&'static str, String) {
    assert_eq!(file.1.matches(from).count(), 1, "`{from}` once");
    (file.0, file.1.replace(from, to))
}
