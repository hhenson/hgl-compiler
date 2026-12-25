//! The law of a body's own function parameter, in the body's instances
//! (GEN-18b, GEN-7b).

use super::{body, called, instance_called_by, module};

/// GEN-18b: a law the body does not state of its own function parameter
/// neither holds nor fails there, so a candidate that asks it, or its
/// absence, is not admitted, in the body and in each instance whatever
/// function it is given (#2365, #2274). A stated law admits it, and so
/// does a condition that another term settles.
#[test]
fn an_instance_selects_by_the_laws_its_body_states() {
    let checked = module(concat!(
        "operator red<T>(f: const fn(T, T) -> T, a: T) -> str\n",
        "impl const fn red<T>(f: const fn(T, T) -> T, a: T) -> str => \"any\"\n",
        "impl const fn red(f: const fn(i64, i64) -> i64, a: i64) -> str requires associative(f) => \"law\"\n",
        "operator tie<A, B>(f: const fn(i64, i64) -> i64, a: A, b: B) -> i64\n",
        "impl const fn tie<A, B>(f: const fn(i64, i64) -> i64, a: A, b: B) -> i64 => 1\n",
        "impl const fn tie<B>(f: const fn(i64, i64) -> i64, a: i64, b: B) -> i64 requires !associative(f) => 2\n",
        "impl const fn tie<A>(f: const fn(i64, i64) -> i64, a: A, b: i64) -> i64 => 3\n",
        "operator turn<U>(f: const fn(i64, i64) -> i64, a: U) -> i64\n",
        "impl const fn turn<U>(f: const fn(i64, i64) -> i64, a: U) -> i64 => 1\n",
        "impl const fn turn<U>(f: const fn(i64, i64) -> i64, a: list<U>) -> i64 requires associative(f) || !commutative(f) || U == i64 => 2\n",
        "operator each_of<...Ts>(f: const fn(i64, i64) -> i64, xs: ...Ts) -> i64\n",
        "impl const fn each_of<...Ts>(f: const fn(i64, i64) -> i64, xs: ...Ts) -> i64 => 1\n",
        "impl const fn each_of<...Us>(f: const fn(i64, i64) -> i64, xs: ...Us) -> i64 requires associative(f) && each U in types(Us) { U == i64 } => 2\n",
        "const fn sub(a: i64, b: i64) -> i64 => a - b\n",
        "const fn turned<U>(f: const fn(i64, i64) -> i64, a: list<U>) -> i64 => turn(f, a)\n",
        "const fn quantified<T>(f: const fn(i64, i64) -> i64, a: T) -> i64 => each_of(f, a, 2)\n",
        "const fn from_turned() -> i64 => turned(add_, [1])\n",
        "const fn from_other() -> i64 => turned(add_, [\"a\"])\n",
        "const fn from_quantified() -> i64 => quantified(add_, 1)\n",
        "const fn generic<T>(f: const fn(T, T) -> T, a: T) -> str => red(f, a)\n",
        "const fn stated<T>(f: const fn(T, T) -> T, a: T) -> str requires associative(f) => red(f, a)\n",
        "const fn plain(f: const fn(i64, i64) -> i64, a: i64) -> str => red(f, a)\n",
        "const fn tied<A, B>(f: const fn(i64, i64) -> i64, a: A, b: B) -> i64 => tie(f, a, b)\n",
        "const fn from_generic() -> str => generic(add_, 1)\n",
        "const fn from_stated() -> str => stated(add_, 1)\n",
        "const fn from_tied() -> i64 => tied(sub, 1, 1)\n",
    ));
    let rejected: Vec<_> = checked
        .summary()
        .into_iter()
        .filter(|finding| !finding.contains("candidates_tie"))
        .collect();
    assert_eq!(rejected, [""; 0], "{}", checked.report);
    for (caller, selected) in [
        ("from_generic", "red(const fn(T, T) -> T, T) <i64>"),
        ("from_stated", "red(const fn(i64, i64) -> i64, i64)"),
        ("from_tied", "tie(const fn(i64, i64) -> i64, A, i64) <i64>"),
        (
            "from_turned",
            "turn(const fn(i64, i64) -> i64, list<U>) <i64>",
        ),
        (
            "from_other",
            "turn(const fn(i64, i64) -> i64, U) <list<str>>",
        ),
        (
            "from_quantified",
            "each_of(const fn(i64, i64) -> i64, Ts) <_>",
        ),
    ] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        assert_eq!(called(&checked, &instance), [selected], "{caller}");
    }
    assert_eq!(
        called(&checked, body(&checked, "plain")),
        ["red(const fn(T, T) -> T, T) <i64>"]
    );
}

/// GEN-8, GEN-18b condition 5: an unstated law gives no value to a
/// parameter that the `requires` equates with it, and takes none back from
/// it. The call rejects for both, with the ways out of the law, whether its
/// place is known, waits or a spread is still computed (#3051).
#[test]
fn an_unstated_law_equated_with_an_unresolved_parameter_leaves_both() {
    let plain = "op: const fn(i64, i64) -> i64, a: i64";
    let pack = "<T, ...Ts>(op: const fn(T, T) -> T, a: T, xs: ...{Ts})";
    let spread = "f(op, a, ...{for key in arg_keys(Ts): xs[key]})";
    for condition in ["law == k", "k == law"] {
        let declared = format!(
            "const fn tell<U>(a: U, b: U) -> i64 => 1\n\
             const fn f<T, const k: bool, const law: bool = associative(op), ...Ts>(op: const fn(T, T) -> T, a: T, xs: ...{{Ts}}) -> T requires {condition} => a\n"
        );
        for (head, result, call) in [
            (format!("({plain})"), "i64", "f(op, a)"),
            (format!("({plain})"), "i64", "tell(f(op, a), 1)"),
            (pack.to_string(), "T", spread),
        ] {
            let source = format!("{declared}const fn outer{head} -> {result} => {call}\n");
            let checked = module(&source);
            let codes: Vec<_> = checked
                .findings
                .iter()
                .map(|finding| finding.code.as_str())
                .collect();
            assert_eq!(
                codes,
                ["type/generic.unresolved"],
                "{source}: {}",
                checked.report
            );
            for part in [
                "leaves `k`, `law` unresolved",
                "`law` is left to its default, `associative(op)`",
            ] {
                assert!(
                    checked.report.contains(part),
                    "{source}: {}",
                    checked.report
                );
            }
            // What gives either of the two a value settles both.
            let mut source = declared.clone();
            for (index, (written, requires)) in [
                ("f{k: true}(", ""),
                ("f{law: false}(", ""),
                ("f(", " requires associative(op)"),
                ("f(", " requires !associative(op)"),
            ]
            .into_iter()
            .enumerate()
            {
                let call = call.replacen("f(", written, 1);
                source += &format!("const fn outer{index}{head} -> {result}{requires} => {call}\n");
            }
            let checked = module(&source);
            assert!(checked.findings.is_empty(), "{source}: {}", checked.report);
        }
    }
}

/// GEN-3, GEN-8, GEN-18b condition 5: the same through a chain, a negation
/// or another default. What the place may still settle is waited for, with
/// what follows it, and is not rejected (#3051).
#[test]
fn what_follows_an_unstated_law_waits_only_where_the_law_does() {
    let declared = "struct Box<const b: bool> { x: i64 }\n\
        const fn tell<U>(a: U, b: U) -> i64 => 1\n";
    let law = "const law: bool = associative(op)";
    let rest = "op: const fn(i64, i64) -> i64";
    let outer = |generics: &str, requires: &str, (result, value, placed): (&str, &str, &str)| {
        format!(
            "{declared}const fn f<{generics}>({rest}) -> {result}{requires} => {value}\n\
             const fn outer({rest}) -> i64 => tell(f(op), {placed})\n"
        )
    };
    let chain = format!("const k: bool, const j: bool, {law}");
    let negated = format!("const k: bool, {law}");
    let default = format!("{law}, const k: bool = law");
    let chained = " requires law == j && j == k";
    for (generics, requires, names) in [
        (&chain, chained, "`k`, `j`, `law`"),
        (&negated, " requires k == !law", "`k`, `law`"),
        (&default, "", "`law`, `k`"),
        (&default, " requires law == k", "`law`, `k`"),
    ] {
        let source = outer(generics, requires, ("i64", "1", "1"));
        let checked = module(&source);
        let codes: Vec<_> = checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            codes,
            ["type/generic.unresolved"],
            "{source}: {}",
            checked.report
        );
        assert!(
            checked
                .report
                .contains(&format!("leaves {names} unresolved")),
            "{source}: {}",
            checked.report
        );
    }
    let placed = ("Box<law>", "Box<law>(x: 1)", "Box<true>(x: 1)");
    for (generics, requires) in [(&chain, chained), (&negated, " requires k == !law")] {
        let source = outer(generics, requires, placed);
        let checked = module(&source);
        assert!(checked.findings.is_empty(), "{source}: {}", checked.report);
    }
}
