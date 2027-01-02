//! Operator admission in the analyser, before ranking (GEN-5).

use crate::common::{check, module};

/// GEN-5d, GEN-16: add the two proposed Core conversions to the pinned
/// text helpers, separately and together. Neither can manufacture a delta.
#[test]
fn text_requires_an_existing_optional_delta() {
    let plain = "impl const fn convert<T>(value: delta<T?>) -> str
    requires delta_text_member(delta<T>) -> str =>
    delta_text_nullable(convert<str>(type(value)), value.value)\n";
    let atomic = "impl const fn convert<T>(value: delta<atomic<T?>>) -> str
    requires delta_text_member(T) -> str =>
    delta_text_nullable(convert<str>(type(value)), value.value)\n";
    for extra in [
        plain.to_owned(),
        atomic.to_owned(),
        format!("{plain}{atomic}"),
    ] {
        let mut files = hgl_analyser::CORE_FILES.to_vec();
        let part = files
            .iter_mut()
            .find(|(name, _)| name.ends_with("/delta_text.hgl"))
            .unwrap();
        let extended = format!("{}\n{extra}", part.1);
        part.1 = &extended;
        let mut source = String::from(
            "module m
const fn needs<D>(x: D) -> str requires convert(D) -> str => convert<str>(x)
const fn literal() -> str => convert<str>(\"a\")
const fn literal_indirect() -> str => needs(\"a\")
",
        );
        for (i, ty) in [
            "str",
            "str?",
            "date?",
            "time?",
            "datetime?",
            "duration?",
            "delta<str>",
        ]
        .iter()
        .enumerate()
        {
            source.push_str(&format!(
                "const fn direct{i}(x: {ty}) -> str => convert<str>(x)
const fn indirect{i}(x: {ty}) -> str => needs(x)\n"
            ));
        }
        if extra.contains(plain) && extra.contains(atomic) {
            source.push_str(
                r#"struct Row { label: str? }
const fn as_change(s: str) -> delta<str?> => s
const fn atomic_text(change: delta<atomic<list<i64>?>>) -> tuple<str, str> =>
    (convert<str>(change), needs(change))
const fn missing() -> delta<Row> => delta<Row>()
const fn cleared() -> delta<Row> => delta<Row>(label: delta<str?>())
const fn written() -> delta<Row> => delta<Row>(label: "a")
const fn explicit() -> delta<Row> => delta<Row>(label: delta<str?>(value: "a"))
const fn updated() -> delta<list<str?>> => delta<list<str?>>(updated: {0: "a"})
test changes {
    assert convert<str>(delta<str?>()) == "delta<str?>()"
    assert needs(delta<str?>()) == "delta<str?>()"
    assert convert<str>(as_change("a")) == "delta<str?>(value: \"a\")"
    assert needs(as_change("a")) == "delta<str?>(value: \"a\")"
    assert convert<str>(delta<date?>()) == "delta<date?>()"
    assert needs(delta<date?>()) == "delta<date?>()"
    let expected = "delta<atomic<list<i64>?>>(value: [1, 2])"
    assert atomic_text([1, 2]) == (expected, expected)
    let number: i64? = 7
    let items: list<i64>? = [1, 2]
    assert convert<str>(number) == "7"
    assert convert<str>(items) == "[1, 2]"
    assert convert<str>([1, 2]) == "[1, 2]"
}
"#,
            );
        }
        files.push(("m.hgl", &source));
        let checked = check(&files);
        // The bare list can also trigger the local sequence warning.
        let codes: Vec<_> = checked
            .findings
            .iter()
            .map(|f| f.code.as_str())
            .filter(|code| *code != "local:warning/operator.sequence_reading")
            .collect();
        assert_eq!(
            codes,
            [
                "operator/operator.no_candidate",
                "constraint/requires.unmet"
            ]
            .repeat(8),
            "{extra} {}",
            checked.report
        );
    }
}

/// GEN-13a.4, GEN-6f: a plain parameter can take a value. Its type
/// participates in the candidate's own requirement, including when the
/// operator is given by explicit reference (FN-17d.5).
#[test]
fn a_plain_generic_takes_a_written_constant() {
    for guard in ["", " requires type(N) in {i64}"] {
        let checked = module(&format!(
            "operator wide<N>(x: f64) -> i64
impl const fn wide<N>(x: f64) -> i64{guard} => 1
const fn loose<N>(x: f64) -> i64 => 1
const fn apply(f: const fn(f64) -> i64) -> i64 => f(1.0)
test values {{
    assert wide<4>(1.0) == 1
    assert apply(wide<4>) == 1
    assert loose<4>(1.0) == 1
}}"
        ));
        assert!(checked.findings.is_empty(), "{}", checked.report);
    }
    let refused = module(
        "operator wide<N>(x: f64) -> i64
impl const fn wide<N>(x: f64) -> i64 requires type(N) in {i64} => 1
const fn bad() -> i64 => wide<\"four\">(1.0)
const fn apply(f: const fn(f64) -> i64) -> i64 => f(1.0)
const fn bad_ref() -> i64 => apply(wide<\"four\">)",
    );
    assert_eq!(
        refused.summary(),
        [
            "m.hgl:4:26 operator/operator.no_candidate GEN-5",
            "m.hgl:6:36 operator/operator.no_candidate FN-17",
        ],
        "{}",
        refused.report
    );
}

/// GEN-5c: only name results in the intersection of the public lists.
#[test]
fn a_refusal_lists_only_possible_results() {
    for (other, suffix) in [("str", ""), ("f64", " and gives `f64`")] {
        let checked = module(&format!(
            "operator choose<A, B, R>(x: i64) -> R requires R in {{i64, f64}} && R in {{A, bool}}
impl const fn choose<B>(x: i64) -> f64 => 2.5
test t {{ let a = choose<{other}, f64>(true) }}"
        ));
        let refusal = checked
            .findings
            .iter()
            .find(|f| f.code == "operator/operator.no_candidate")
            .unwrap_or_else(|| panic!("{}", checked.report));
        assert_eq!(
            refusal.message,
            format!("no candidate of operator `choose` takes `bool`{suffix}")
        );
    }
}
