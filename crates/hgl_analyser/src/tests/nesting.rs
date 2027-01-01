//! Programs that nest one form many levels deep (#5298). The unit tests count
//! their readings, and the integration test `reread_budget` checks their
//! findings; it includes this file too, so it names nothing of either crate.

/// `text` with `NESTED` as `depth` levels of `level`, in which `HELD` is the
/// level inside, around `innermost`.
pub(crate) fn nested(text: &str, (level, innermost): (&str, &str), depth: usize) -> String {
    let nested = (0..depth).fold(innermost.to_string(), |held, _| {
        level.replace("HELD", &held)
    });
    text.replace("NESTED", &nested)
}

/// Calls through a pack declared for a function (FN-8), whose last entry is an
/// `entry`.
pub(crate) fn dependent_calls(entry: &str) -> String {
    format!(
        "const fn pick<R, ...Ps, ...As>(g: const fn(...{{Ps}}) -> R, args: ...{{As for g}}) -> R \
         => g(...args)\n\
         const fn taken(f: i64, x: {entry}) -> i64 => f\n\
         const fn nested(x: i64) -> i64 => NESTED\n"
    )
}

/// A value that `late` is part of, which settles in the instance of a generic
/// graph (EXPR-9, GEN-7). `k` is a connection that a level can have as its key
/// (EXPR-33).
pub(crate) const LATE_VALUE: &str = "operator predicate<T>(input: T) -> bool\n\
    impl const fn predicate<T>(input: T) -> bool => true\n\
    impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n\
    fn wrapper<T>(const input: T, k: i64) -> bool {\n\
    let late = if predicate(input) { 1.5 }\n\
    let kept = NESTED\n\
    return true\n}\n\
    fn run_it(k: i64) -> bool => wrapper(1, k)\n";
