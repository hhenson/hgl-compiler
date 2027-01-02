//! Existential pack constraints and compile-time operator laws (GEN-3,
//! GEN-9, GEN-10, GEN-18, UNIT-7, UNIT-8).

use crate::common;

use common::{Checked, check, check_broken};

/// What a check reports of a program it accepts.
const NONE: [&str; 0] = [];

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn any_accepts_a_matching_member_and_rejects_empty_or_nonmatching_packs() {
    // GEN-10: an existential over none is false; a later match suffices.
    let declarations = "module m\nconst fn present<...Ts>(xs: ...Ts) -> i64\n    requires any T in types(Ts) { T == i64 } => 1\n";
    let accepted = check(&[(
        "m.hgl",
        &format!("{declarations}const fn good() -> i64 => present(\"x\", 7)\n"),
    )]);
    assert!(!accepted.rejected, "{}", accepted.report);
    for arguments in ["", "\"x\", true"] {
        let rejected = check(&[(
            "m.hgl",
            &format!("{declarations}const fn bad() -> i64 => present({arguments})\n"),
        )]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "constraint/requires.unmet"),
            "{}",
            rejected.report
        );
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn any_binds_the_first_matching_type_and_preserves_explicit_bindings() {
    // GEN-3, GEN-10: failed trials cannot bind U; the first success does.
    let declarations = concat!(
        "module m\n",
        "native const fn first<U, ...Ts>(xs: ...Ts) -> U\n",
        "    requires any T in types(Ts) { T == list<U> }\n",
    );
    for body in [
        "const fn good() -> i64 { let selected = first(true, [1], [\"x\"])\n return selected }",
        "const fn good() -> str => first<str>([1], [\"x\"])",
    ] {
        let accepted = check(&[("m.hgl", &format!("{declarations}{body}\n"))]);
        assert!(!accepted.rejected, "{}", accepted.report);
    }
    let rejected = check(&[(
        "m.hgl",
        &format!(
            "{declarations}const fn bad() -> str {{ let selected = first([1], [\"x\"])\n return selected }}\n"
        ),
    )]);
    assert!(rejected.rejected, "the first split list fixes U as i64");
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_grouped_pack_view_preserves_existential_binding_inference() {
    // GEN-3, GEN-10, EXPR-1: inference and checking accept the same grouped view.
    for view in ["types(Ts)", "(types(Ts))", "((types((Ts))))"] {
        let source = format!(
            "module m\nnative const fn first<U, ...Ts>(xs: ...Ts) -> U requires any T in {view} {{ T == list<U> }}\nconst fn good() -> i64 {{ let selected = first(true, [1], [\"later\"])\n return selected }}\n"
        );
        let accepted = check(&[("m.hgl", &source)]);
        assert!(!accepted.rejected, "{view}: {}", accepted.report);
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn any_infers_a_generic_list_length_from_either_equality_operand() {
    // GEN-3, GEN-10: a const generic nested in a type is unresolved
    // data too; the concrete pack member is the known side in either order.
    for equality in ["T == list<i64, N>", "list<i64, N> == T"] {
        let declarations = format!(
            "module m\nconst fn arity<const N: i64, ...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) {{ {equality} }} => N\n"
        );
        let accepted = check(&[(
            "m.hgl",
            &format!("{declarations}const fn good(pair: list<i64, 2>) -> i64 => arity(pair)\n"),
        )]);
        assert!(!accepted.rejected, "{equality}: {}", accepted.report);
        let rejected = check(&[(
            "m.hgl",
            &format!("{declarations}const fn bad(pair: list<i64, 2>) -> i64 => arity<3>(pair)\n"),
        )]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "constraint/requires.unmet"),
            "{equality}: {}",
            rejected.report
        );
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn an_unmatched_binding_any_rejects_before_reporting_an_unresolved_result() {
    // GEN-3, GEN-10: a known shape mismatch settles the existential,
    // even though its missing binding also leaves the result unknown.
    let declarations = concat!(
        "module m\n",
        "native const fn first<U, ...Ts>(xs: ...Ts) -> U requires any T in types(Ts) { T == list<U> }\n",
        "operator inspect<T>(x: T) -> i64\n",
        "impl const fn inspect<T>(x: T) -> i64 => 1\n",
    );
    for body in [
        "const fn bad() -> i64 { let selected = first(true, 1)\n return 1 }",
        "const fn bad() -> i64 { let selected = first()\n return 1 }",
        "const fn bad() -> i64 => inspect(first(true, 1))",
    ] {
        let rejected = check(&[("m.hgl", &format!("{declarations}{body}\n"))]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "constraint/requires.unmet"),
            "{}",
            rejected.report
        );
        assert!(
            !rejected
                .findings
                .iter()
                .any(|finding| finding.code == "type/generic.unresolved"),
            "{}",
            rejected.report
        );
        assert!(
            !rejected.report.contains("cannot judge"),
            "{}",
            rejected.report
        );
    }
}

#[test]
fn the_keyed_example_reports_an_unmatched_existential_at_the_call() {
    // GEN-10's keyed illustration: neither scalar argument can be dict<K, V>.
    let declarations = concat!(
        "module m\n",
        "const fn keyed<K, R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> dict<K, R>\n",
        " requires any arg in arg_keys(As) { As[arg] == dict<K, Ps[arg]> }\n",
        " && each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>} } => {:}\n",
        "const fn scaled(price: f64, factor: f64) -> f64 => price * factor\n",
    );
    let rejected = check(&[(
        "m.hgl",
        &format!(
            "{declarations}const fn bad() -> i64 {{ let selected = keyed(scaled, 1.0, 2.0)\n return 1 }}\n"
        ),
    )]);
    assert!(
        rejected
            .findings
            .iter()
            .any(|finding| finding.code == "constraint/requires.unmet"),
        "{}",
        rejected.report
    );
    assert!(
        !rejected
            .findings
            .iter()
            .any(|finding| finding.code == "type/generic.unresolved"),
        "{}",
        rejected.report
    );
    assert!(
        !rejected.report.contains("cannot judge"),
        "{}",
        rejected.report
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_bool_generic_is_a_requirement_term_in_functions_and_candidates() {
    // GEN-3: bare values compose by !, && and ||, and false rejects a call.
    let declarations =
        "module m\nconst fn gated<const A: bool, const B: bool>() -> i64 requires A && !B => 1\n";
    let accepted = check(&[(
        "m.hgl",
        &format!("{declarations}const fn good() -> i64 => gated<true, false>()\n"),
    )]);
    assert!(!accepted.rejected, "{}", accepted.report);
    for arguments in ["false, false", "true, true"] {
        let rejected = check(&[(
            "m.hgl",
            &format!("{declarations}const fn bad() -> i64 => gated<{arguments}>()\n"),
        )]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "constraint/requires.unmet"),
            "{}",
            rejected.report
        );
    }
    let rejected = check(&[(
        "m.hgl",
        "module m\nconst fn bad<const N: i64>() -> i64 requires N => 1\n",
    )]);
    assert!(
        rejected
            .findings
            .iter()
            .any(|finding| finding.rule == "GEN-3"),
        "{}",
        rejected.report
    );
}

const LAWS: &str = concat!(
    "module m\n",
    "operator plus<T>(a: T, b: T) -> T properties<i64> { associative, commutative }\n",
    "impl const fn plus(a: i64, b: i64) -> i64 => a + b\n",
    "impl const fn plus(a: f64, b: f64) -> f64 => a + b\n",
    "const fn ordinary(a: i64, b: i64) -> i64 => a + b\n",
    "operator fold<V, const law: bool = associative(f)>(f: const fn(V, V) -> V, a: V, b: V) -> V\n",
    "impl const fn fold<V, const law: bool = associative(f)>(f: const fn(V, V) -> V, a: V, b: V) -> V requires law => f(a, b)\n",
);

#[test]
fn a_law_is_asked_of_the_operands_and_not_of_the_configuration() {
    // GEN-18 condition 2, FN-18: an option of the operator, or of its
    // candidate alone, is no operand of the function given (#2270).
    let asks = "const fn asks<T>(f: const fn(T, T) -> T, a: T) -> T requires associative(f) => f(a, a)\n\
                const fn lacks<T>(f: const fn(T, T) -> T, a: T) -> T requires !associative(f) => f(a, a)\n";
    for (option, candidate) in [
        ("{hi: bool = true}", "{hi: bool}"),
        ("", "{hi: bool = true}"),
    ] {
        let source = format!(
            "module m\n\
             operator pick<T>{option}(a: T, b: T) -> T properties<i64> {{ associative }}\n\
             impl const fn pick{candidate}(a: i64, b: i64) -> i64 => a + b\n\
             {asks}"
        );
        let accepted = check(&[(
            "m.hgl",
            &format!("{source}const fn good() -> i64 => asks(pick, 2)\n"),
        )]);
        assert!(!accepted.rejected, "{candidate}: {}", accepted.report);
        let rejected = check(&[(
            "m.hgl",
            &format!("{source}const fn bad() -> i64 => lacks(pick, 2)\n"),
        )]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "constraint/requires.unmet"),
            "{candidate}: {}",
            rejected.report
        );
    }
}

#[test]
fn a_general_candidate_takes_a_function_whose_law_the_body_does_not_state() {
    // GEN-7b condition 2, GEN-18b condition 1: a candidate that asks a law
    // the body does not state, or its absence, is not admitted there, and
    // one that takes every function is (#2274).
    let generic = "operator red<T>(f: const fn(T, T) -> T, a: T) -> str\n";
    let plain = "operator red(f: const fn(i64, i64) -> i64, a: i64) -> str\n";
    let any = "impl const fn red<T>(f: const fn(T, T) -> T, a: T) -> str => \"any\"\n";
    // GEN-6b: a candidate of `plain` writes the types that `plain` does.
    let any_plain = "impl const fn red(f: const fn(i64, i64) -> i64, a: i64) -> str => \"any\"\n";
    let law = |asked: &str| {
        format!(
            "impl const fn red(f: const fn(i64, i64) -> i64, a: i64) -> str requires {asked} => \"law\"\n"
        )
    };
    let relay = "const fn relay(f: const fn(i64, i64) -> i64, a: i64) -> str => red(f, a)\n";
    let other =
        "const fn relay<X>(f: const fn(i64, i64) -> i64, a: i64, x: X) -> str => red(f, a)\n";
    for (operator, every, body) in [
        (generic, any, relay),
        (generic, any, other),
        (plain, any_plain, relay),
    ] {
        for asked in ["associative(f)", "!associative(f)", "!(commutative(f))"] {
            let source = format!("module m\n{operator}{every}{}{body}", law(asked));
            let accepted = check(&[("m.hgl", &source)]);
            assert!(!accepted.rejected, "{source}: {}", accepted.report);
        }
    }
    // Between them the last two take every function, and neither takes
    // every one (GEN-18b condition 3).
    let both = law("associative(f)") + &law("!associative(f)");
    for candidates in [law("associative(f)"), law("!associative(f)"), both] {
        for body in [relay, other] {
            let source = format!("module m\n{generic}{candidates}{body}");
            let rejected = check(&[("m.hgl", &source)]);
            assert!(
                rejected
                    .findings
                    .iter()
                    .any(|finding| finding.code == "operator/operator.no_candidate"),
                "{source}: {}",
                rejected.report
            );
        }
    }
}

#[test]
fn a_law_default_has_no_value_where_the_body_states_no_law() {
    // GEN-18b condition 5: an operator's call rejects, also where a
    // candidate takes every value of the parameter, and so does a
    // function's (#2407). The report names the ways out.
    let declared = "module m\n\
        operator red<T, const law: bool = associative(f)>(f: const fn(T, T) -> T, a: T) -> str\n\
        impl const fn red<T, const law: bool = associative(f)>(f: const fn(T, T) -> T, a: T) -> str => \"any\"\n\
        impl const fn red<const law: bool = associative(f)>(f: const fn(i64, i64) -> i64, a: i64) -> str requires law => \"law\"\n\
        const fn inner<T, const law: bool = associative(f), ...Ts>(f: const fn(T, T) -> T, a: T, xs: ...{Ts}) -> bool => law\n";
    let no_candidate = "operator/operator.no_candidate";
    let unresolved = "type/generic.unresolved";
    let plain = "(f: const fn(i64, i64) -> i64, a: i64)";
    let generic = "<T>(f: const fn(T, T) -> T, a: T)";
    let pack = "<T, ...Ts>(f: const fn(T, T) -> T, a: T, xs: ...{Ts})";
    let spread = "inner(f, a, ...{for k in arg_keys(Ts): xs[k]})";
    for (head, result, call, code) in [
        (plain, "str", "red(f, a)", no_candidate),
        (generic, "str", "red(f, a)", no_candidate),
        (plain, "bool", "inner(f, a)", unresolved),
        (generic, "bool", "inner(f, a)", unresolved),
        (pack, "bool", spread, unresolved),
    ] {
        let rejected = check(&[(
            "m.hgl",
            &format!("{declared}const fn bare{head} -> {result} => {call}\n"),
        )]);
        let codes: Vec<_> = rejected
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(codes, [code], "{head} {call}: {}", rejected.report);
        assert!(
            rejected.report.contains("state the law or its absence"),
            "{head} {call}: {}",
            rejected.report
        );
        for stated in ["associative(f)", "!associative(f)"] {
            let accepted = check(&[(
                "m.hgl",
                &format!("{declared}const fn told{head} -> {result} requires {stated} => {call}\n"),
            )]);
            assert!(
                !accepted.rejected,
                "{head} {stated}: {call}: {}",
                accepted.report
            );
        }
        let given = check(&[(
            "m.hgl",
            &format!(
                "{declared}const fn gives{head} -> {result} => {}\n",
                call.replacen('(', "{law: false}(", 1)
            ),
        )]);
        assert!(!given.rejected, "{head} {call}: {}", given.report);
    }
}

#[test]
fn a_member_no_candidate_takes_names_the_ways_out_of_a_law_default() {
    // GEN-3, GEN-7, GEN-18b condition 5: a call judged for each member of a
    // stated membership rejects with the same note (#2407).
    let declared = "module m\n\
        operator red<T, const law: bool = associative(f)>(f: const fn(T, T) -> T, a: T) -> str\n\
        impl const fn red<T, const law: bool = associative(f)>(f: const fn(T, T) -> T, a: T) -> str => \"any\"\n\
        const fn relay<T>(f: const fn(T, T) -> T, a: T) -> str requires T in {i64, f64}";
    let rejected = check(&[("m.hgl", &format!("{declared} => red(f, a)\n"))]);
    let codes: Vec<_> = rejected
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        rejected.report
    );
    for part in [
        "state the law or its absence",
        "which the declaration's `requires` admits",
    ] {
        assert!(rejected.report.contains(part), "{}", rejected.report);
    }
}

#[test]
fn a_law_default_is_last_of_what_a_call_leaves_open() {
    // GEN-8d, GEN-18b condition 5: a default is last of all. The place, an
    // argument an instance types, a spread or an equality of the `requires`
    // may still settle the parameter, and the call does not reject before.
    let declared = "module m\n\
        struct Box<const b: bool> { x: i64 }\n\
        operator wrap<T, R>(x: T) -> R\n\
        impl const fn wrap(x: i64) -> Box<true> => Box<true>(x: 1)\n\
        impl const fn wrap(x: str) -> Box<true> => Box<true>(x: 2)\n\
        const fn tell<U>(a: U, b: U) -> i64 => 1\n\
        const fn inner<T, K, const law: bool = associative(f)>(f: const fn(T, T) -> T, a: T, y: list<K>) -> tuple<Box<law>, list<K>> => (Box<law>(x: 1), y)\n\
        const fn boxed<T, const law: bool = associative(f), ...Ts>(f: const fn(T, T) -> T, a: T, b: Box<law>, xs: ...{Ts}) -> bool => law\n\
        const fn equal<T, const law: bool = associative(f), ...Ts>(f: const fn(T, T) -> T, a: T, xs: ...{Ts}) -> bool requires law == true => law\n\
        const fn follows<T, const k: bool = true, const law: bool = associative(f), ...Ts>(f: const fn(T, T) -> T, a: T, xs: ...{Ts}) -> bool requires law == k => law\n\
        const fn plain<T, const law: bool = associative(f), ...Ts>(f: const fn(T, T) -> T, a: T, xs: ...{Ts}) -> bool => law\n\
        const fn entries<T, const law: bool = associative(f)>(f: const fn(T, T) -> T, a: T, b: list<Box<law>>) -> bool => law\n\
        fn late<const law: bool = associative(f)>(f: const fn(i64, i64) -> i64, b: Box<law>) -> bool => law\n\
        fn other<K, const law: bool = associative(f)>(f: const fn(i64, i64) -> i64, b: K) -> bool => law\n";
    let value = "const fn outer(f: const fn(i64, i64) -> i64, a: i64)";
    let generic = "const fn outer<T>(f: const fn(T, T) -> T, a: T)";
    let pack = "const fn outer<T, ...Ts>(f: const fn(T, T) -> T, a: T, xs: ...{Ts})";
    let graph = "fn outer<T>(f: const fn(i64, i64) -> i64, x: T)";
    let spread = "...{for k in arg_keys(Ts): xs[k]}";
    let member = "bool requires T in {i64, str}";
    let placed = "tell(inner(f, a, []), (Box<true>(x: 1), [1]))";
    for (head, result, call) in [
        (value, "i64", placed.to_string()),
        (generic, "i64", placed.to_string()),
        (pack, "bool", format!("boxed(f, a, {spread})")),
        (pack, "bool", format!("equal(f, a, {spread})")),
        (pack, "bool", format!("follows{{k: true}}(f, a, {spread})")),
        (graph, member, "late(f, wrap(x))".to_string()),
    ] {
        let source = format!("{declared}{head} -> {result} => {call}\n");
        let accepted = check(&[("m.hgl", &source)]);
        assert!(!accepted.rejected, "{call}: {}", accepted.report);
    }
    // Nothing still open names the parameter in these.
    for (head, result, call) in [
        (value, "bool", "entries(f, a, [])".to_string()),
        // GEN-2d.2: k's default cannot supply the law.
        (pack, "bool", format!("follows(f, a, {spread})")),
        (pack, "bool", format!("plain(f, a, {spread})")),
        (graph, member, "other(f, wrap(x))".to_string()),
    ] {
        let source = format!("{declared}{head} -> {result} => {call}\n");
        let rejected = check(&[("m.hgl", &source)]);
        let codes: Vec<_> = rejected
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            codes,
            ["type/generic.unresolved"],
            "{call}: {}",
            rejected.report
        );
    }
}

#[test]
fn a_law_default_waits_for_an_argument_an_instance_types_and_for_what_it_follows() {
    // GEN-7, GEN-8d, GEN-18b condition 5: `wrap(x)` has a type in each
    // instance alone, a value function's too and inside a tuple or a list.
    // GEN-3: a law that an equality makes follow another parameter waits for
    // whatever may still settle that one.
    let declared = "module m\n\
        struct Box<const b: bool> { x: i64 }\n\
        operator plus<T>(a: T, b: T) -> T properties<i64> { associative }\n\
        impl const fn plus(a: i64, b: i64) -> i64 => a + b\n\
        operator wrap<T, R>(x: T) -> R\n\
        impl const fn wrap(x: i64) -> Box<true> => Box<true>(x: 1)\n\
        impl const fn wrap(x: str) -> Box<false> => Box<false>(x: 2)\n\
        const fn tell<U>(a: U, b: U) -> i64 => 1\n";
    let law = "const law: bool = associative(f)";
    let plain = "f: const fn(i64, i64) -> i64";
    let member = format!("outer<T>({plain}, x: T) -> bool requires T in {{i64, str}}");
    let mut accepted = Vec::new();
    let mut rejected = Vec::new();
    for kind in ["const fn", "fn"] {
        let late =
            |given: &str| format!("{kind} late<{law}>({plain}, b: {given}) -> bool => law\n");
        let outer = format!("{kind} {member}");
        for (given, call) in [
            ("Box<law>", "late(f, wrap(x))"),
            ("tuple<i64, Box<law>>", "late(f, (1, wrap(x)))"),
            ("list<Box<law>>", "late(f, [wrap(x)])"),
        ] {
            accepted.push(format!("{}{outer} => {call}\n", late(given)));
        }
        accepted.push(format!(
            "{kind} follows<const k: bool, {law}>({plain}, b: Box<k>) -> bool requires law == k => law\n\
             {outer} => follows(f, wrap(x))\n"
        ));
        // These wait for no instance: their place alone types them.
        for (given, call) in [
            ("list<Box<law>>", "late(f, [])"),
            ("tuple<i64, list<Box<law>>>", "late(f, (1, []))"),
            ("Box<law>?", "late(f, null)"),
        ] {
            rejected.push(format!("{}{outer} => {call}\n", late(given)));
        }
    }
    // The argument settles the law where the place never does.
    accepted.push(format!(
        "const fn late<{law}>({plain}, b: list<Box<law>>) -> Box<law> => b[0]\n\
         const fn {} => tell(late(f, [wrap(x)]), late(f, [wrap(x)])) == 1\n",
        member
    ));
    // GEN-2d.2: both defaults are taken together, even with a known law1.
    rejected.push(format!(
        "const fn both<K, const law1: bool = associative(g), const law2: bool = associative(f)>(g: const fn(i64, i64) -> i64, {plain}, b: list<K>) -> tuple<bool, list<K>> requires law2 == law1 => (law2, b)\n\
         const fn outer({plain}) -> i64 => tell(both(plus, f, []), (true, [1]))\n"
    ));
    for (more, condition) in [
        ("", "law == k"),
        ("", "k == law"),
        ("", "law == !k"),
        ("const j: bool, ", "law == j && j == k"),
    ] {
        accepted.push(format!(
            "const fn by_place<T, K, const k: bool, {more}{law}>(f: const fn(T, T) -> T, a: T, y: list<K>) -> tuple<Box<k>, list<K>> requires {condition} => (Box<k>(x: 1), y)\n\
             const fn outer({plain}, a: i64) -> i64 => tell(by_place(f, a, []), (Box<true>(x: 1), [1]))\n"
        ));
        // The same where each argument has its type and the place alone waits.
        accepted.push(format!(
            "const fn by_place<T, K, const k: bool, {more}{law}>(f: const fn(T, T) -> T, a: T, y: list<K>) -> tuple<Box<k>, list<K>> requires {condition} => (Box<k>(x: 1), y)\n\
             const fn outer({plain}, a: i64) -> i64 => tell(by_place(f, a, [1]), (Box<true>(x: 1), [1]))\n"
        ));
        accepted.push(format!(
            "const fn by_place<T, const k: bool, {more}{law}>(f: const fn(T, T) -> T, a: T) -> Box<k> requires {condition} => Box<k>(x: 1)\n\
             const fn outer({plain}, a: i64) -> i64 => tell(by_place(f, a), Box<true>(x: 1))\n"
        ));
    }
    accepted.push(format!(
        "const fn spread<T, const k: bool, {law}, ...Ts>(f: const fn(T, T) -> T, a: T, b: Box<k>, xs: ...{{Ts}}) -> bool requires law == k => law\n\
         const fn outer<T, ...Ts>(f: const fn(T, T) -> T, a: T, xs: ...{{Ts}}) -> bool => spread(f, a, ...{{for k in arg_keys(Ts): xs[k]}})\n"
    ));
    // An equality of another parameter settles nothing of the law.
    rejected.push(format!(
        "const fn apart<const k: bool, {law}>({plain}) -> Box<k> requires k == true => Box<k>(x: 1)\n\
         const fn outer({plain}) -> i64 => tell(apart(f), Box<true>(x: 1))\n"
    ));
    rejected.push(format!(
        "const fn apart<K, const k: bool = true, {law}>({plain}, y: list<K>) -> tuple<Box<k>, list<K>> requires k == true => (Box<k>(x: 1), y)\n\
         const fn outer({plain}) -> i64 => tell(apart(f, []), (Box<true>(x: 1), [1]))\n"
    ));
    for source in accepted {
        let checked = check(&[("m.hgl", &format!("{declared}{source}"))]);
        assert!(!checked.rejected, "{source}: {}", checked.report);
    }
    for source in rejected {
        let checked = check(&[("m.hgl", &format!("{declared}{source}"))]);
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
    }
}

#[test]
fn one_property_clause_gives_both_laws_and_a_typed_identity_to_each_domain() {
    // GEN-9, GEN-18: one clause supplies both operand types. EXPR-5
    // admits the integer literal where the identity must be an f64.
    let declarations = LAWS.replace(
        "properties<i64> { associative, commutative }",
        "properties<i64, f64> { associative, commutative, identity = 0 }",
    );
    let accepted = check(&[(
        "m.hgl",
        &format!(
            "{declarations}\
             operator float_only(a: f64, b: f64) -> f64 properties<f64> {{ identity = 0 }}\n\
             const fn both<V>(f: const fn(V, V) -> V, a: V, b: V) -> V requires associative(f) && commutative(f) => f(a, b)\n\
             const fn ints() -> i64 => both(plus, 1, 2)\n\
             const fn floats() -> f64 => both(plus, 1.0, 2.0)\n"
        ),
    )]);
    assert!(!accepted.rejected, "{}", accepted.report);
}

#[test]
fn property_identities_take_context_from_each_domain_at_declaration() {
    // GEN-9: each list domain supplies the element type of `[]`. A
    // disjoint clause can give the same properties to `bool`.
    let accepted = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "operator gather<T>(a: T, b: T) -> T\n",
            "    properties<list<i64>, list<str>> { associative, identity = [] }\n",
            "    properties<bool> { associative, identity = false }\n",
        ),
    )]);
    assert!(accepted.findings.is_empty(), "{}", accepted.report);
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_property_identity_must_fit_every_domain() {
    // GEN-9, EXPR-5: the identity is rejected at its value, even if
    // an earlier or later domain in the same clause admits it.
    for (domains, identity, column) in [
        ("i64", "\"zero\"", 34),
        ("i64, f64", "0.5", 39),
        ("bool, str", "false", 40),
    ] {
        let rejected = check(&[(
            "m.hgl",
            &format!(
                "module m\noperator seal<T>(a: T, b: T) -> T\n    properties<{domains}> {{ identity = {identity} }}\n"
            ),
        )]);
        assert!(rejected.rejected, "{domains}");
        assert_eq!(
            rejected.summary(),
            [format!("m.hgl:3:{column} type/type.mismatch EXPR-5")],
            "{}",
            rejected.report
        );
        assert_eq!(rejected.findings[0].primary, identity);
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_later_property_clause_cannot_repeat_an_earlier_domain() {
    // GEN-9: the later clause rejects at its repeated domain, including
    // when either clause gives the law to more than one type.
    for (earlier, later, repeated, column) in [
        ("i64", "i64", "i64", 16),
        ("i64, f64", "f64", "f64", 16),
        ("list<bool>, str", "i64, list<bool>", "list<bool>", 21),
    ] {
        let rejected = check(&[(
            "m.hgl",
            &format!(
                "module m\noperator manifest<T>(a: T, b: T) -> T\n    properties<{earlier}> {{ associative }}\n    properties<{later}> {{ commutative }}\n"
            ),
        )]);
        assert!(rejected.rejected, "{earlier}; {later}");
        assert_eq!(
            rejected.summary(),
            [format!(
                "m.hgl:4:{column} operator/property.duplicate GEN-9"
            )],
            "{}",
            rejected.report
        );
        assert_eq!(rejected.findings[0].primary, repeated);
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_property_clause_cannot_repeat_a_domain_or_property() {
    // GEN-9: the diagnostic points at the later domain or property.
    for (clause, repeated) in [
        ("properties<i64, i64> { associative }", "i64"),
        (
            "properties<list<str>, bool, list<str>> { commutative }",
            "list<str>",
        ),
        (
            "properties<i64> { associative, associative }",
            "associative",
        ),
        (
            "properties<i64> { identity = 11, associative, identity = 12 }",
            "identity",
        ),
    ] {
        let rejected = check(&[(
            "m.hgl",
            &format!("module m\noperator combine<T>(a: T, b: T) -> T\n    {clause}\n"),
        )]);
        let column = clause.rfind(repeated).unwrap() + 5;
        assert!(rejected.rejected, "{clause}");
        assert_eq!(
            rejected.summary(),
            [format!(
                "m.hgl:3:{column} operator/property.duplicate GEN-9"
            )],
            "{}",
            rejected.report
        );
        assert_eq!(rejected.findings[0].primary, repeated);
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_law_default_queries_the_public_operator_and_allows_a_caller_override() {
    // GEN-9, GEN-18: metadata belongs to the operator and concrete domain.
    for call in [
        "fold(plus, 1, 2)",
        "fold{law: true}(ordinary, 1, 2)",
        "fold{law: true}(fn(a, b) => a + b, 1, 2)",
    ] {
        let accepted = check(&[(
            "m.hgl",
            &format!("{LAWS}const fn good() -> i64 => {call}\n"),
        )]);
        assert!(!accepted.rejected, "{call}: {}", accepted.report);
    }
    for (ty, call) in [
        ("i64", "fold(ordinary, 1, 2)"),
        ("i64", "fold(fn(a, b) => a + b, 1, 2)"),
        ("i64", "fold{law: false}(plus, 1, 2)"),
        ("f64", "fold(plus, 1.0, 2.0)"),
    ] {
        let rejected = check(&[(
            "m.hgl",
            &format!("{LAWS}const fn bad() -> {ty} => {call}\n"),
        )]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "operator/operator.no_candidate"),
            "{call}: {}",
            rejected.report
        );
    }
}

#[test]
fn a_direct_law_requirement_uses_the_function_given_at_the_call() {
    // GEN-18: both law predicates are constraint calls of a formal function.
    let declarations = format!(
        "{LAWS}const fn both<V>(f: const fn(V, V) -> V, a: V, b: V) -> V requires associative(f) && commutative(f) => f(a, b)\n"
    );
    let accepted = check(&[(
        "m.hgl",
        &format!("{declarations}const fn good() -> i64 => both(plus, 1, 2)\n"),
    )]);
    assert!(!accepted.rejected, "{}", accepted.report);
    let rejected = check(&[(
        "m.hgl",
        &format!("{declarations}const fn bad() -> i64 => both(ordinary, 1, 2)\n"),
    )]);
    assert!(
        rejected
            .findings
            .iter()
            .any(|finding| finding.code == "constraint/requires.unmet"),
        "{}",
        rejected.report
    );
}

#[test]
fn a_selected_zero_operand_operator_declares_neither_law() {
    // GEN-18 conditions 2–4, GEN-9 condition 4: a selected operator with
    // no property clauses gives a definite false for either predicate.
    let source = |law, negation| {
        format!(
            "module m\n\
             operator g<T>() -> i64 requires T == i64\n\
             impl const fn g<T>() -> i64 => 1\n\
             const fn query(f: const fn() -> i64) -> i64 requires {negation}{law}(f) => f()\n\
             const fn use_law() -> i64 => query(g<i64>)\n"
        )
    };
    for law in ["associative", "commutative"] {
        let accepted = check(&[("m.hgl", &source(law, "!"))]);
        assert!(!accepted.rejected, "{law}: {}", accepted.report);
        let rejected = check(&[("m.hgl", &source(law, ""))]);
        assert_eq!(
            rejected.summary(),
            ["m.hgl:5:30 constraint/requires.unmet GEN-3"],
            "{law}: {}",
            rejected.report
        );
    }
}

#[test]
fn a_law_default_is_a_bool_and_other_defaults_cannot_read_formal_arguments() {
    // GEN-18, UNIT-7, UNIT-8: only the specified law default has this scope.
    let rejected = check(&[(
        "m.hgl",
        "module m\nconst fn bad<const law: i64 = associative(f)>(f: const fn(i64, i64) -> i64) -> i64 => law\n",
    )]);
    assert!(
        rejected
            .findings
            .iter()
            .any(|finding| finding.rule == "GEN-18"),
        "{}",
        rejected.report
    );
    let rejected = check(&[(
        "m.hgl",
        "module m\nconst fn bad<const n: i64 = value>(value: i64) -> i64 => n\n",
    )]);
    assert!(rejected.rejected, "ordinary defaults still exclude formals");
}

#[test]
fn a_grouped_recovered_law_default_keeps_its_gen18_report() {
    // GEN-18, GEN-15, ERR-9: grouping and recovery are followed to the
    // predicate; the report keeps the whole default's span (#1527).
    for default in ["(associative(f) junk)", "((associative(f) junk))"] {
        let rejected = check_broken(&[(
            "m.hgl",
            &format!(
                "module m\nconst fn bad<const law: i64 = {default}>(f: const fn(i64, i64) -> i64) -> i64 => law\n"
            ),
        )]);
        assert_eq!(rejected.front_end_errors, 1, "{}", rejected.report);
        let laws: Vec<_> = rejected
            .findings
            .iter()
            .filter(|finding| finding.rule == "GEN-18")
            .collect();
        assert_eq!(laws.len(), 1, "{default}: {}", rejected.report);
        let finding = laws[0];
        assert_eq!(finding.code, "type/type.mismatch");
        assert_eq!(finding.rule, "GEN-18");
        assert_eq!(
            finding.message,
            "a law predicate gives `bool`, and the generic value parameter `law` is `i64`"
        );
        assert_eq!(finding.at, "m.hgl:2:31", "{}", rejected.report);
        assert_eq!(finding.primary, default);
    }
}

#[test]
fn a_configured_law_call_uses_the_ordinary_default_scope() {
    // UNIT-7, GEN-18: only the plain law predicate may read a formal.
    let declarations = concat!(
        "module m\n",
        "const fn associative{extra: i64}(f: const fn(i64, i64) -> i64) -> bool => f(extra, extra) == 0\n",
    );
    let check_default = |default: &str| {
        check(&[(
            "m.hgl",
            &format!(
                "{declarations}const fn probe<const law: bool = {default}>(f: const fn(i64, i64) -> i64, n: i64) -> bool => law\n"
            ),
        )])
    };
    let accepted = check_default("associative(f)");
    assert!(!accepted.rejected, "{}", accepted.report);

    let rejected = check_default("associative{extra: n}(f)");
    assert!(rejected.rejected, "{}", rejected.report);
    let hidden: Vec<_> = rejected
        .findings
        .iter()
        .map(|finding| {
            (
                finding.code.as_str(),
                finding.rule,
                finding.primary.as_str(),
            )
        })
        .collect();
    assert_eq!(
        hidden,
        [
            ("name/default.formal_argument", "UNIT-7", "n"),
            ("name/default.formal_argument", "UNIT-7", "f")
        ],
        "{}",
        rejected.report
    );
}

#[test]
fn an_empty_configuration_keeps_a_law_named_call_in_the_default_scope() {
    // EXPR-10 rejects empty braces. UNIT-7 still applies to the recovered
    // call because GEN-18 grants the exception only to a plain predicate.
    let rejected = check_broken(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn associative{extra: i64}(f: const fn(i64, i64) -> i64) -> bool => f(extra, extra) == 0\n",
            "const fn probe<const law: bool = associative{}(f)>(f: const fn(i64, i64) -> i64) -> bool => law\n",
        ),
    )]);
    assert_eq!(rejected.front_end_errors, 1, "{}", rejected.report);
    assert!(
        rejected.report.contains("= rule EXPR-10"),
        "{}",
        rejected.report
    );
    assert_eq!(
        rejected.summary(),
        ["m.hgl:3:48 name/default.formal_argument UNIT-7"],
        "{}",
        rejected.report
    );
    assert_eq!(rejected.findings[0].primary, "f");
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_configured_call_with_a_law_name_checks_its_arguments_in_the_defining_scope() {
    // UNIT-7, GEN-18, EXPR-5: ordinary call typing checks the defining scope.
    let source = |default: &str| {
        format!(
            concat!(
                "module m\n",
                "const operand: i64 = 2\n",
                "const fn associative{{extra: i64}}(value: i64) -> bool => value == extra\n",
                "const fn probe<const law: bool = {default}>() -> bool => law\n",
            ),
            default = default
        )
    };
    let accepted = check(&[("m.hgl", &source("associative{extra: 2}(operand)"))]);
    assert!(!accepted.rejected, "{}", accepted.report);

    for (default, at) in [
        ("associative{extra: \"bad\"}(operand)", "m.hgl:4:53"),
        ("associative{extra: 2}(\"bad\")", "m.hgl:4:56"),
        ("(associative{extra: \"bad\"}(operand))", "m.hgl:4:54"),
        ("(associative{extra: 2}(\"bad\"))", "m.hgl:4:57"),
    ] {
        let rejected = check(&[("m.hgl", &source(default))]);
        assert_eq!(
            rejected.summary(),
            [format!("{at} type/type.mismatch EXPR-5")],
            "{}",
            rejected.report
        );
        assert_eq!(rejected.findings[0].primary, "\"bad\"");
    }
}

#[test]
fn a_configured_law_default_uses_its_declared_result_type() {
    // GEN-2: the default's declared type supplies the call's result inference.
    let accepted = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const operand: i64 = 2\n",
            "const fn associative<T>{extra: i64}(value: i64) -> list<T> => []\n",
            "const fn probe<const items: list<i64> = associative{extra: 2}(operand)>() -> i64 => 0\n",
        ),
    )]);
    assert!(!accepted.rejected, "{}", accepted.report);
}

#[test]
fn law_queries_and_defaults_follow_a_forwarded_function_identity() {
    // GEN-18, FN-17: the given operator identity follows a callback through
    // a generic body; a named function or an anonymous one has no law.
    let declarations = format!(
        "{LAWS}const fn forward<V>(f: const fn(V, V) -> V, a: V, b: V) -> V requires associative(f) => fold(f, a, b)\n"
    );
    let accepted = check(&[(
        "m.hgl",
        &format!("{declarations}const fn good() -> i64 => forward(plus, 1, 2)\n"),
    )]);
    assert!(!accepted.rejected, "{}", accepted.report);
    let rejected = check(&[(
        "m.hgl",
        &format!("{declarations}const fn bad() -> i64 => forward(ordinary, 1, 2)\n"),
    )]);
    assert!(
        rejected.rejected,
        "a forwarded ordinary function has no law"
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn keyed_any_binds_the_first_split_key_and_each_checks_the_rest() {
    // GEN-10, GEN-17: the specification's keyed fragment resolves K
    // from the first split argument, and rejects a different key later.
    let declarations = concat!(
        "module m\n",
        "fn scaled(price: f64, factor: f64) -> f64 => price * factor\n",
        "operator keyed<K, R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> dict<K, R>\n",
        "native impl fn keyed<K, R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> dict<K, R>\n",
        "    requires any arg in arg_keys(As) { As[arg] == dict<K, Ps[arg]> }\n",
        "          && each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>} }\n",
    );
    let accepted = check(&[(
        "m.hgl",
        &format!(
            "{declarations}fn good(prices: dict<str, f64>, two: f64) -> dict<str, f64> {{\n let selected = keyed(scaled, prices, two)\n return selected\n}}\n"
        ),
    )]);
    assert!(!accepted.rejected, "{}", accepted.report);
    for (parameters, arguments) in [
        ("one: f64, two: f64", "one, two"),
        (
            "prices: dict<str, f64>, by_id: dict<i64, f64>",
            "prices, by_id",
        ),
    ] {
        let rejected = check(&[(
            "m.hgl",
            &format!(
                "{declarations}fn bad({parameters}) -> dict<str, f64> => keyed(scaled, {arguments})\n"
            ),
        )]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "operator/operator.no_candidate"),
            "{}",
            rejected.report
        );
    }
}

#[test]
fn a_negated_or_disjunctive_any_only_tests_supplied_bindings() {
    // GEN-3, GEN-10: only a positive conjunct can infer one generic.
    for condition in [
        "!any T in types(Ts) { T == list<U> }",
        "any T in types(Ts) { T == list<U> } || U == str",
    ] {
        let source = format!(
            "module m\nnative const fn selected<U, ...Ts>(xs: ...Ts) -> U requires {condition}\nconst fn bad() -> i64 {{\n let value = selected([1])\n return value\n}}\n"
        );
        let rejected = check(&[("m.hgl", &source)]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "type/generic.unresolved"),
            "{}",
            rejected.report
        );
    }
}

#[test]
fn a_law_dependent_wrapper_is_judged_at_its_declaration() {
    // GEN-7, GEN-18; maintainer's #367 ruling, cases 1 through 4.
    let missing = check(&[(
        "m.hgl",
        &format!(
            "{LAWS}const fn forward<V>(f: const fn(V, V) -> V, a: V, b: V) -> V => fold(f, a, b)\n"
        ),
    )]);
    assert!(
        missing
            .findings
            .iter()
            .any(|finding| finding.code == "operator/operator.no_candidate"),
        "{}",
        missing.report
    );
    let exhaustive = format!(
        "{LAWS}impl const fn fold<V, const law: bool = associative(f)>(f: const fn(V, V) -> V, a: V, b: V) -> V requires !law => f(b, a)\nconst fn forward<V>(f: const fn(V, V) -> V, a: V, b: V) -> V => fold(f, a, b)\nconst fn yes() -> i64 => forward(plus, 1, 2)\nconst fn no() -> i64 => forward(ordinary, 1, 2)\n"
    );
    let rejected = check(&[("m.hgl", &exhaustive)]);
    assert!(
        rejected
            .findings
            .iter()
            .any(|finding| finding.code == "operator/operator.no_candidate"),
        "{}",
        rejected.report
    );
}

#[test]
fn quantifier_types_are_bound_inside_nested_type_expressions() {
    // GEN-10: the bound type is a type wherever the predicate writes it.
    let accepted = check(&[(
        "m.hgl",
        "module m\nconst fn nested<...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) { list<T> == list<i64> } => 1\nconst fn good() -> i64 => nested(true, 2)\n",
    )]);
    assert!(!accepted.rejected, "{}", accepted.report);
    let rejected = check(&[(
        "m.hgl",
        "module m\noperator bad<T>(a: T, b: T) -> T properties<T> { associative }\n",
    )]);
    assert!(
        rejected
            .findings
            .iter()
            .any(|finding| finding.rule == "GEN-9"),
        "{}",
        rejected.report
    );
}

#[test]
fn a_nested_property_domain_cannot_name_a_generic_parameter() {
    // GEN-9: a nested type parameter makes the whole domain non-concrete.
    let rejected = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "operator file_under<Entry>(a: Entry, b: Entry) -> Entry\n",
            "    properties<dict<str, list<Entry>>> { commutative }\n",
        ),
    )]);
    assert!(rejected.rejected, "{}", rejected.report);
    let [finding] = rejected.findings.as_slice() else {
        panic!("expected one diagnostic:\n{}", rejected.report);
    };
    assert_eq!(finding.at, "m.hgl:3:16");
    // The catalogue promotion in #1312 only removes the `local:` prefix.
    assert_eq!(
        finding.code.trim_start_matches("local:"),
        "type/property.domain"
    );
    assert_eq!(finding.rule, "GEN-9");
    assert_eq!(finding.primary, "dict<str, list<Entry>>");
}

#[test]
fn a_bool_requirement_authorizes_forwarding_that_option() {
    // GEN-3, GEN-6, GEN-7: a bare bool requirement binds true in the body.
    let source = format!(
        "{LAWS}const fn stated<V, const enabled: bool>(f: const fn(V, V) -> V, a: V, b: V) -> V requires enabled => fold{{law: enabled}}(f, a, b)\nconst fn good() -> i64 => stated{{enabled: true}}(ordinary, 1, 2)\n"
    );
    let accepted = check(&[("m.hgl", &source)]);
    assert!(!accepted.rejected, "{}", accepted.report);
}

#[test]
fn an_existential_can_test_an_inequality_without_binding() {
    // GEN-3, GEN-10, GEN-17: the pinned constraint grammar includes !=.
    let accepted = check(&[(
        "m.hgl",
        "module m\nconst fn different<...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) { T != i64 } => 1\nconst fn good() -> i64 => different(1, true)\n",
    )]);
    assert!(!accepted.rejected, "{}", accepted.report);
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn an_inequality_requirement_reads_a_named_constant_as_a_value() {
    // GEN-3, GEN-17, UNIT-13: != uses the same constant operands as ==.
    for condition in ["N != LIMIT", "LIMIT != N"] {
        let declarations = format!(
            "module m\nconst LIMIT: i64 = 2\nconst fn gated<const N: i64>() -> i64 requires {condition} => 1\n"
        );
        let accepted = check(&[(
            "m.hgl",
            &format!("{declarations}const fn good() -> i64 => gated<3>()\n"),
        )]);
        assert!(!accepted.rejected, "{}", accepted.report);
        let rejected = check(&[(
            "m.hgl",
            &format!("{declarations}const fn bad() -> i64 => gated<2>()\n"),
        )]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "constraint/requires.unmet"),
            "{}",
            rejected.report
        );
    }
}

#[test]
fn law_queries_and_bare_terms_reject_runtime_formal_values() {
    // GEN-3, GEN-18: only a function formal supplies a law default;
    // a bare bool term names a generic value, not a runtime parameter.
    for source in [
        "module m\nconst fn bad<const law: bool = associative(value)>(value: i64) -> i64 => value\n",
        "module m\nconst fn bad(value: bool) -> bool requires value => value\n",
    ] {
        let rejected = check(&[("m.hgl", source)]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "type/type.mismatch"),
            "{}",
            rejected.report
        );
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_law_requirement_rejects_a_non_function_operand_at_its_declaration() {
    // GEN-18: the operand is a formal parameter that takes a function,
    // just as in a law default; no call is needed to reject the declaration.
    for law in ["associative", "commutative"] {
        for declaration in [
            format!("const fn bad(a: i64) -> i64 requires {law}(a) => a"),
            format!("const fn bad<V>(a: V) -> V requires {law}(V) => a"),
        ] {
            let rejected = check(&[("m.hgl", &format!("module m\n{declaration}\n"))]);
            assert!(
                rejected.findings.iter().any(|finding| finding.rule == "GEN-18" && finding.code == "type/type.mismatch"),
                "{}",
                rejected.report
            );
        }
    }
}

#[test]
fn a_user_operator_named_after_a_law_keeps_its_named_requirement() {
    // GEN-16, UNIT-10: an operator in scope keeps ordinary name resolution.
    let accepted = check(&[(
        "m.hgl",
        "module m\noperator associative<T>(x: T) -> bool\nimpl const fn associative(x: i64) -> bool => true\nconst fn bare<V>(x: V) -> bool requires associative(V) => associative(x)\nconst fn arrow<V>(x: V) -> bool requires associative(V) -> bool => associative(x)\n",
    )]);
    assert!(!accepted.rejected, "{}", accepted.report);
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn an_imported_operator_named_after_a_law_keeps_callability_at_calls() {
    // GEN-16, UNIT-2, UNIT-10: a named requirement asks whether the
    // operator is callable; it does not evaluate that operator's result.
    for law in ["associative", "commutative"] {
        for requirement in [format!("{law}(V)"), format!("{law}(V) -> bool")] {
            let operator = format!(
                "module ops\nexport operator {law}<T>(x: T) -> bool\nimpl const fn {law}(x: i64) -> bool => false\n"
            );
            let functions = format!(
                "module m\nuse ops::{{{law}}}\nconst fn through<V>(x: V) -> bool requires {requirement} => {law}(x)\n"
            );
            let accepted = check(&[
                ("ops.hgl", &operator),
                (
                    "m.hgl",
                    &format!("{functions}const fn good() -> bool => through(1)\n"),
                ),
            ]);
            assert!(!accepted.rejected, "{requirement}: {}", accepted.report);
            let rejected = check(&[
                ("ops.hgl", &operator),
                (
                    "m.hgl",
                    &format!("{functions}const fn bad() -> bool => through(\"no candidate\")\n"),
                ),
            ]);
            assert!(
                rejected
                    .findings
                    .iter()
                    .any(|finding| finding.code == "constraint/requires.unmet"),
                "{requirement}: {}",
                rejected.report
            );
        }
    }
}

#[test]
fn law_branches_require_stated_constraints_or_an_explicit_bool_membership() {
    // GEN-7, GEN-18: corrected ruling in merged specification #224.
    let alternatives = format!(
        "{LAWS}impl const fn fold<V, const law: bool = associative(f)>(f: const fn(V, V) -> V, a: V, b: V) -> V requires !law => f(b, a)\n"
    );
    let source = format!(
        "{alternatives}const fn positive<V>(f: const fn(V, V) -> V, a: V, b: V) -> V requires associative(f) => fold(f, a, b)\nconst fn negative<V>(f: const fn(V, V) -> V, a: V, b: V) -> V requires !associative(f) => fold(f, a, b)\nconst fn both<V, const law: bool = associative(f)>(f: const fn(V, V) -> V, a: V, b: V) -> V requires law in {{true, false}} => fold{{law: law}}(f, a, b)\nconst fn yes() -> i64 => positive(plus, 1, 2)\nconst fn no() -> i64 => negative(ordinary, 1, 2)\nconst fn yes_member() -> i64 => both(plus, 1, 2)\nconst fn no_member() -> i64 => both(ordinary, 1, 2)\n"
    );
    let accepted = check(&[("m.hgl", &source)]);
    assert!(!accepted.rejected, "{}", accepted.report);
    let rejected = check(&[(
        "m.hgl",
        &format!(
            "{alternatives}const fn bare(f: const fn(i64, i64) -> i64) -> i64 => fold(f, 1, 2)\n"
        ),
    )]);
    assert!(
        rejected
            .findings
            .iter()
            .any(|finding| finding.code == "operator/operator.no_candidate"),
        "{}",
        rejected.report
    );
}

#[test]
fn parentheses_inside_a_negated_law_preserve_the_guarantee() {
    // GEN-7, GEN-15, GEN-18: !(law(f)) and !law(f) state the same bound.
    let source = format!(
        "{LAWS}impl const fn fold<V, const law: bool = associative(f)>(f: const fn(V, V) -> V, a: V, b: V) -> V requires !law => f(b, a)\nconst fn grouped<V>(f: const fn(V, V) -> V, a: V, b: V) -> V requires !((associative(f))) => fold(f, a, b)\nconst fn good() -> i64 => grouped(ordinary, 1, 2)\n"
    );
    let accepted = check(&[("m.hgl", &source)]);
    assert!(!accepted.rejected, "{}", accepted.report);
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn parentheses_inside_a_negated_bool_preserve_the_forwarded_binding() {
    // GEN-3, GEN-7, GEN-15: grouping preserves the false bound of !enabled.
    for term in ["!enabled", "!(enabled)", "!((enabled))"] {
        let declarations = format!(
            "{LAWS}impl const fn fold<V, const law: bool = associative(f)>(f: const fn(V, V) -> V, a: V, b: V) -> V requires !law => f(b, a)\nconst fn stated<V, const enabled: bool>(f: const fn(V, V) -> V, a: V, b: V) -> V requires {term} => fold{{law: enabled}}(f, a, b)\n"
        );
        let accepted = check(&[(
            "m.hgl",
            &format!(
                "{declarations}const fn good() -> i64 => stated{{enabled: false}}(ordinary, 1, 2)\n"
            ),
        )]);
        assert!(!accepted.rejected, "{term}: {}", accepted.report);
        let rejected = check(&[(
            "m.hgl",
            &format!(
                "{declarations}const fn bad() -> i64 => stated{{enabled: true}}(ordinary, 1, 2)\n"
            ),
        )]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "constraint/requires.unmet"),
            "{term}: {}",
            rejected.report
        );
    }
}

/// A `need` that asks `asked` and a generic `relay` that states `stated`
/// and gives its function on to it.
fn law_relay(asked: &str, stated: &str) -> String {
    format!(
        "module m\n\
         const fn need<T, const n: i64 = 1>(f: const fn(T, T) -> T, a: T) -> T requires {asked} => f(a, a)\n\
         const fn relay<T, const n: i64 = 1>(f: const fn(T, T) -> T, a: T) -> T requires {stated} => need<T, n>(f, a)\n"
    )
}

#[test]
fn a_stated_law_and_another_stated_condition_are_judged_together() {
    // GEN-7c conditions 1 and 2, GEN-18b condition 2 (#2273).
    for both in [
        "T == i64 && associative(f)",
        "T in {i64, f64} && associative(f)",
        "T == i64 && !associative(f)",
        "n in {1, 2} && associative(f)",
    ] {
        let accepted = check(&[("m.hgl", &law_relay(both, both))]);
        assert!(!accepted.rejected, "{both}: {}", accepted.report);
    }
    let either = check(&[(
        "m.hgl",
        &law_relay("T == f64 || associative(f)", "T == f64"),
    )]);
    assert!(!either.rejected, "{}", either.report);
    for (asked, stated) in [
        (
            "T == i64 && associative(f)",
            "T in {i64, f64} && associative(f)",
        ),
        ("T == i64 && associative(f)", "T == i64"),
        ("T == i64 && associative(f)", "associative(f)"),
        ("T == i64 && associative(f)", "T == i64 && !associative(f)"),
    ] {
        let rejected = check(&[("m.hgl", &law_relay(asked, stated))]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "constraint/requires.unmet"),
            "{asked} under {stated}: {}",
            rejected.report
        );
    }
}

#[test]
fn a_law_stays_known_or_missing_where_a_pack_is_given_on() {
    // GEN-17, GEN-18b: a relay gives a function and its pack on (#2273).
    let each = "each k in arg_keys(As) { As[k] == Ps[k] }";
    let source = |stated: &str, call: &str| {
        format!(
            "{LAWS}\
             const fn need<R, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> R \
             requires associative(f) && {each} => f(...args)\n\
             const fn relay<R, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> R \
             {stated} => need(f, ...args)\n\
             const fn called() -> i64 => relay({call}, 2, 3)\n"
        )
    };
    let law = format!("requires associative(f) && {each}");
    let accepted = check(&[("m.hgl", &source(&law, "plus<i64>"))]);
    assert!(!accepted.rejected, "{}", accepted.report);
    let not = format!("requires !associative(f) && {each}");
    for (stated, call) in [
        (law.as_str(), "ordinary"),
        (not.as_str(), "ordinary"),
        ("", "ordinary"),
        ("", "plus<i64>"),
    ] {
        let rejected = check(&[("m.hgl", &source(stated, call))]);
        assert!(
            rejected
                .findings
                .iter()
                .any(|finding| finding.code == "constraint/requires.unmet"),
            "{stated} {call}: {}",
            rejected.report
        );
    }
}

/// A `need` that asks `asked` and a `relay` that states `stated`, each a
/// `kind` of function, where `relay` gives its function and its pack on.
fn pack_relay(kind: &str, asked: &str, stated: &str) -> String {
    let shape = format!("<R, ...Ps, ...As>(f: {kind}(...{{Ps}}) -> R, args: ...{{As for f}}) -> R");
    let stated = if stated.is_empty() {
        String::new()
    } else {
        format!(" requires {stated}")
    };
    format!(
        "{LAWS}{kind} need{shape} requires {asked} => f(...args)\n\
         {kind} relay{shape}{stated} => need(f, ...args)\n"
    )
}

#[test]
fn a_call_that_gives_a_pack_on_is_judged_where_it_is_declared() {
    // GEN-7c, GEN-18b condition 3 (#2367): no call of `relay` is needed.
    // Only the binding and the fit of an entry wait for one (FN-19b).
    let line = LAWS.lines().count() + 2;
    let each = "each k in arg_keys(As) { As[k] == Ps[k] }";
    let other = "each j in arg_keys(As) { As[j] == Ps[j] }";
    let law = "associative(f)";
    let both = format!("{law} && {each}");
    let both = both.as_str();
    let either = "associative(f) || R == i64";
    let some = "any k in arg_keys(As) { k == k }";
    for (kind, asked, stated) in [
        ("const fn", law, ""),
        ("fn", law, ""),
        ("const fn", "!associative(f)", ""),
        ("const fn", law, each),
        ("const fn", law, "!associative(f)"),
        ("const fn", law, "commutative(f)"),
        // GEN-7c condition 2: `relay` admits a plain function of a `str`.
        ("const fn", either, ""),
        ("const fn", either, "R == str"),
        ("const fn", "R == i64", ""),
        ("const fn", each, ""),
        ("fn", each, ""),
        ("const fn", each, law),
        ("const fn", both, law),
        ("const fn", both, each),
        // The keys of another pack, another condition, and an empty pack.
        (
            "const fn",
            each,
            "each k in arg_keys(Ps) { As[k] == Ps[k] }",
        ),
        ("const fn", each, "each k in arg_keys(As) { As[k] == i64 }"),
        ("const fn", some, ""),
        // GEN-17a: which names the pack has is the caller's to say.
        ("const fn", "each k in arg_keys(As) { k != \"a\" }", ""),
    ] {
        let source = pack_relay(kind, asked, stated);
        let rejected = check(&[("m.hgl", &source)]);
        let summary = rejected.summary();
        assert!(
            matches!(&summary[..], [report] if report.starts_with(&format!("m.hgl:{line}:"))
                && report.contains("constraint/requires.unmet")),
            "{source}: {}",
            rejected.report
        );
    }
    for (kind, asked, stated) in [
        ("const fn", law, law),
        ("fn", law, law),
        ("const fn", "!associative(f)", "!associative(f)"),
        (
            "const fn",
            "associative(f) || commutative(f)",
            "commutative(f)",
        ),
        ("const fn", either, law),
        ("const fn", either, "R == i64"),
        ("const fn", "R in {i64, f64}", "R == i64"),
        ("const fn", each, each),
        ("const fn", each, other),
        ("fn", each, each),
        ("const fn", both, both),
        ("const fn", some, "any j in arg_keys(As) { j == j }"),
    ] {
        let source = pack_relay(kind, asked, stated);
        let accepted = check(&[("m.hgl", &source)]);
        assert!(!accepted.rejected, "{source}: {}", accepted.report);
    }
}

#[test]
fn an_operator_call_that_gives_a_pack_on_is_judged_where_it_is_declared() {
    // GEN-7b, GEN-18b conditions 1 to 3, FN-19b (#2431): no call of `relay` is
    // needed. Which candidate takes the entries still waits for one.
    let source = |kind: &str, public: &str, candidates: &[&str], stated: &str| {
        let shape =
            format!("<R, ...Ps, ...As>(f: {kind}(...{{Ps}}) -> R, args: ...{{As for f}}) -> R");
        let requires = |asked: &str| match asked {
            "" => String::new(),
            _ => format!(" requires {asked}"),
        };
        let candidates: String = (candidates.iter())
            .map(|asked| format!("impl {kind} red{shape}{} => f(...args)\n", requires(asked)))
            .collect();
        format!(
            "{LAWS}operator red{shape}{}\n{candidates}{kind} relay{shape}{} => red(f, ...args)\n",
            requires(public),
            requires(stated)
        )
    };
    let (law, not) = ("associative(f)", "!associative(f)");
    for (kind, public, candidates, stated) in [
        ("const fn", "", &[law][..], ""),
        ("fn", "", &[law], ""),
        ("const fn", "", &[not], ""),
        // Between them they take every function, and neither takes every one.
        ("const fn", "", &[law, not], ""),
        ("const fn", "", &[law], not),
        ("const fn", "", &[law], "commutative(f)"),
        // GEN-3: the operator asks it of every call.
        ("const fn", law, &[""], ""),
        // A candidate that names no law is refused by what the body states.
        ("const fn", "", &[law, "R == i64"], "R == str"),
        // No candidate takes the `f64` that the body lists.
        (
            "const fn",
            "",
            &["associative(f) || R == i64"],
            "R in {i64, f64}",
        ),
    ] {
        let source = source(kind, public, candidates, stated);
        let line = source.lines().count();
        let rejected = check(&[("m.hgl", &source)]);
        assert_eq!(
            codes(&rejected),
            ["operator/operator.no_candidate"],
            "{source}: {}",
            rejected.report
        );
        assert!(
            rejected.summary()[0].starts_with(&format!("m.hgl:{line}:")),
            "{source}: {}",
            rejected.report
        );
    }
    for (kind, public, candidates, stated) in [
        ("const fn", "", &[law][..], law),
        ("fn", "", &[law], law),
        ("const fn", "", &[not], not),
        ("const fn", "", &[law, not], law),
        ("const fn", law, &[""], law),
        // GEN-7b condition 2: one candidate takes every function.
        ("const fn", "", &[law, ""], ""),
        ("const fn", "", &["associative(f) || !associative(f)"], ""),
        ("const fn", "", &["associative(f) || R == i64"], "R == i64"),
        // Each type that the body lists has a candidate.
        (
            "const fn",
            "",
            &["associative(f) || R == i64", "associative(f) || R == f64"],
            "R in {i64, f64}",
        ),
    ] {
        let source = source(kind, public, candidates, stated);
        let accepted = check(&[("m.hgl", &source)]);
        assert!(!accepted.rejected, "{source}: {}", accepted.report);
    }
    // GEN-7b, GEN-15: neither states that `red` takes a call.
    // GEN-3b.5: a list that the body contradicts is no evidence for the call.
    for stated in ["!red(R)", "red(R) || R == str", "R in {i64} && R != i64"] {
        let rejected = check(&[("m.hgl", &source("const fn", "", &[law], stated))]);
        assert!(
            codes(&rejected).contains(&"operator/operator.no_candidate"),
            "{stated}: {}",
            rejected.report
        );
    }
    // GEN-3b.5: a parameter that the call does not name can exclude a choice.
    for (others, admitted) in [("{f64}", true), ("{f64, i64}", false)] {
        let source = source("const fn", "", &["associative(f) || R == i64"], "").replace(
            "relay<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R",
            &format!(
                "relay<R, U, ...Ps, ...As>(u: U, f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> R \
                 requires R in {{i64, f64}} && R != U && U in {others}"
            ),
        );
        let checked = check(&[("m.hgl", &source)]);
        assert!(source.contains("u: U"), "{source}");
        let refused = codes(&checked).contains(&"operator/operator.no_candidate");
        assert_eq!(refused, !admitted, "{source}: {}", checked.report);
        assert_eq!(checked.rejected, !admitted, "{source}: {}", checked.report);
    }
}

#[test]
fn an_operator_call_that_gives_a_pack_on_reads_its_literals_as_the_candidate_does() {
    // GEN-2b, GEN-5j, EXPR-5 (#2431): `1` is an `f64` where the candidate takes
    // one, and the operator's guard reads that type. Else literals are `i64`.
    let source = |generic: &str, inputs: &str, taken: &str, asked: &str, call: &str| {
        let f = "f: const fn(i64, i64) -> i64";
        format!(
            "{LAWS}operator tell<T, ...Ts>({f}, {inputs}, xs: ...{{Ts}}) -> bool requires associative(f) || {asked}\n\
             impl const fn tell<{generic}...Ts>({f}, {taken}, xs: ...{{Ts}}) -> bool => true\n\
             const fn outer<...Ts>({f}, x: f64, s: str, xs: ...{{Ts}}) -> bool => {call}\n"
        )
    };
    let (one, two, pair) = ("a: T", "a: T, b: T", "a: tuple<T, str>");
    for (generic, inputs, taken, asked, call, admitted) in [
        ("", one, "a: f64", "T == f64", "tell(f, 1, ...xs)", true),
        ("", one, "a: f64", "T == str", "tell(f, 1, ...xs)", false),
        ("", one, "a: i64", "T == f64", "tell(f, 1, ...xs)", false),
        ("T, ", two, two, "T == str", "tell(f, 1, 2, ...xs)", false),
        ("T, ", two, two, "T == i64", "tell(f, 1, 2, ...xs)", true),
        ("T, ", two, two, "T == f64", "tell(f, 1, x, ...xs)", true),
        ("T, ", two, two, "T == i64", "tell(f, 1, x, ...xs)", false),
        (
            "T, ",
            pair,
            pair,
            "T == i64",
            "tell(f, (1, s), ...xs)",
            true,
        ),
        (
            "T, ",
            pair,
            pair,
            "T == str",
            "tell(f, (1, s), ...xs)",
            false,
        ),
    ] {
        let source = source(generic, inputs, taken, asked, call);
        let checked = check(&[("m.hgl", &source)]);
        if admitted {
            assert!(!checked.rejected, "{source}: {}", checked.report);
        } else {
            assert!(
                codes(&checked).contains(&"operator/operator.no_candidate"),
                "{source}: {}",
                checked.report
            );
        }
    }
}

#[test]
fn an_operator_call_that_gives_a_pack_on_is_judged_for_each_field_type() {
    // GEN-7b, GEN-10h (#2431): the body lists the types of the field it reads.
    for (types, stated, admitted) in [
        ("i64, str", "", false),
        ("i64", "", true),
        ("i64, str", "associative(f) && ", true),
    ] {
        let source = format!(
            "{LAWS}operator tell<T, ...Ts>(f: const fn(i64, i64) -> i64, a: T, xs: ...{{Ts}}) -> i64\n\
             impl const fn tell<T, ...Ts>(f: const fn(i64, i64) -> i64, a: T, xs: ...{{Ts}}) -> i64 \
             requires associative(f) || T == i64 => 1\n\
             const fn outer<S, ...Ts>(row: S, f: const fn(i64, i64) -> i64, xs: ...{{Ts}}) -> i64\n\
             requires {stated}each F in field_types(S) {{ F in {{{types}}} }} {{\n\
                 var total = 0\n\
                 for name, value in row {{ total += tell(f, value, ...xs) }}\n\
                 return total\n\
             }}\n"
        );
        let checked = check(&[("m.hgl", &source)]);
        let refused = codes(&checked).contains(&"operator/operator.no_candidate");
        assert_eq!(refused, !admitted, "{source}: {}", checked.report);
        assert_eq!(checked.rejected, !admitted, "{source}: {}", checked.report);
    }
}

#[test]
fn an_operator_call_that_gives_a_pack_on_reads_the_declared_type_of_a_constant() {
    // GEN-7b, GEN-13b (#2431): `type(n)` is R, and not the type of the literal.
    for (asked, types, admitted) in [
        ("type(n) == i64", "{i64, f64}", false),
        ("type(n) == i64", "{i64}", true),
        ("type(n) == f64", "{f64}", true),
        ("type(n) in {i64, f64}", "{i64, f64}", true),
    ] {
        let shape =
            "<T, const n: T, ...Ts>(f: const fn(i64, i64) -> i64, a: T, xs: ...{Ts}) -> bool";
        let source = format!(
            "{LAWS}operator tell{shape}\n\
             impl const fn tell{shape} requires associative(f) || {asked} => true\n\
             const fn outer<R, ...Ts>(f: const fn(i64, i64) -> i64, t: R, xs: ...{{Ts}}) -> bool \
             requires R in {types} => tell{{n: 1}}(f, t, ...xs)\n"
        );
        let checked = check(&[("m.hgl", &source)]);
        let refused = codes(&checked).contains(&"operator/operator.no_candidate");
        assert_eq!(refused, !admitted, "{source}: {}", checked.report);
    }
}

#[test]
fn an_operator_call_that_gives_a_pack_on_compares_constants_of_an_open_type() {
    // GEN-3, GEN-13b, GEN-18b (#2431): the body says nothing of R, so `type(n)`
    // is not known. The values are, and can refuse the call without it.
    for (asked, given, admitted) in [
        ("(n == m && type(n) == i64)", "n: 1, m: 2", false),
        ("(type(n) == i64 && n == m)", "n: 1, m: 2", false),
        ("(n == m && i64 == type(n))", "n: 1, m: 2", false),
        ("(n in {m} && type(n) in {i64, f64})", "n: 1, m: 2", false),
        ("(n == m && i64 in {type(n)})", "n: 1, m: 2", false),
        (
            "(n == m && Held<type(1)> == Held<type(n)>)",
            "n: 1, m: 2",
            false,
        ),
        ("(n == m && i64 in {type(n)})", "n: 1, m: 1", true),
        ("(n == m && f64 in {type(n)})", "n: 1, m: 1", true),
        (
            "(n == m && Held<type(1.5)> == Held<type(n)>)",
            "n: 1, m: 1",
            true,
        ),
        ("(n == m && type(n) == i64)", "n: 1, m: 1", true),
        ("(n == m && i64 == type(n))", "n: 1, m: 1", true),
        ("(n != m && type(n) != i64)", "n: 1, m: 2", true),
        ("(n != m && type(n) in {f64})", "n: 1, m: 2", true),
        ("(n == m || type(n) == f64)", "n: 1, m: 2", true),
    ] {
        let shape = "<T, const n: T, const m: T, ...Ts>\
                     (f: const fn(i64, i64) -> i64, a: T, xs: ...{Ts}) -> bool";
        let source = format!(
            "{LAWS}struct Held<const K: Type> {{ v: i64 }}\n\
             operator tell{shape}\n\
             impl const fn tell{shape} requires associative(f) || {asked} => true\n\
             const fn outer<R, ...Ts>(f: const fn(i64, i64) -> i64, t: R, xs: ...{{Ts}}) -> bool \
             => tell{{{given}}}(f, t, ...xs)\n"
        );
        let checked = check(&[("m.hgl", &source)]);
        let refused = codes(&checked).contains(&"operator/operator.no_candidate");
        assert_eq!(refused, !admitted, "{source}: {}", checked.report);
    }
}

#[test]
fn an_operator_call_that_gives_a_pack_on_needs_no_combination_of_a_long_chain() {
    // GEN-3b.5, GEN-7b (#2431, #4574): the choices of `T` alone can prove the
    // call. Where they do not, the report names the limit.
    let mut names = vec!["V".to_string()];
    names.extend((0..hgl_analyser::INSTANCES.ilog2()).map(|index| format!("U{index}")));
    names.push("T".to_string());
    let links = names
        .windows(2)
        .map(|pair| format!("{} in {{{}, f64}}", pair[1], pair[0]));
    let chain = links.collect::<Vec<_>>().join(" && ");
    for (asked, admitted) in [("X == i64", false), ("X in {i64, f64}", true)] {
        let source = format!(
            "{LAWS}operator tell<X, ...Ts>(f: const fn(i64, i64) -> i64, a: X, xs: ...{{Ts}}) -> bool\n\
             impl const fn tell<X, ...Ts>(f: const fn(i64, i64) -> i64, a: X, xs: ...{{Ts}}) -> bool \
             requires associative(f) || {asked} => true\n\
             const fn outer<{}, ...Ts>(f: const fn(i64, i64) -> i64, t: T, xs: ...{{Ts}}) -> bool \
             requires V in {{i64, f64}} && {chain} => tell(f, t, ...xs)\n",
            names.join(", ")
        );
        let checked = check(&[("m.hgl", &source)]);
        let refused = codes(&checked).contains(&"operator/operator.no_candidate");
        assert_eq!(refused, !admitted, "{asked}: {}", checked.report);
        let limited = checked.report.contains("the analyser's limit");
        assert_eq!(limited, !admitted, "{asked}: {}", checked.report);
    }
}

#[test]
fn an_operator_call_that_gives_a_pack_on_keeps_the_types_it_writes() {
    // GEN-2b, GEN-8, EXPR-5 (#2431): a written type goes before what a literal
    // says, and reaches a candidate that names its parameters otherwise.
    let no_candidate = ["operator/operator.no_candidate"];
    let source = |public: &str, candidate: &str, call: &str| {
        let f = "f: const fn(i64, i64) -> i64";
        format!(
            "{LAWS}operator tell<T, ...Ts>({f}, a: T, xs: ...{{Ts}}) -> bool{public}\n\
             impl const fn tell<U, ...Us>({f}, a: U, xs: ...{{Us}}) -> bool{candidate} => true\n\
             const fn outer<...Ts>({f}, xs: ...{{Ts}}) -> bool => {call}\n"
        )
    };
    for (public, candidate) in [
        (" requires associative(f) || T == f64", ""),
        ("", " requires associative(f) || U == f64"),
    ] {
        let accepted = check(&[(
            "m.hgl",
            &source(public, candidate, "tell<f64>(f, 1, ...xs)"),
        )]);
        assert!(!accepted.rejected, "{public}: {}", accepted.report);
        for call in ["tell<i64>(f, 1, ...xs)", "tell(f, 1, ...xs)"] {
            let rejected = check(&[("m.hgl", &source(public, candidate, call))]);
            assert_eq!(
                codes(&rejected),
                no_candidate,
                "{call}: {}",
                rejected.report
            );
        }
    }
    // A constant in a written type leaves the law of `f` as it is.
    let source = |stated: &str| {
        let shape = |own: &str, result: &str| {
            format!(
                "<{own}...Ps, ...As>(f: const fn(...{{Ps}}) -> {result}, args: ...{{As for f}}) -> {result}"
            )
        };
        let (open, fixed) = (shape("R, ", "R"), shape("", "list<i64, 3>"));
        format!(
            "{LAWS}operator red{open}\n\
             impl const fn red{open} requires associative(f) => f(...args)\n\
             const fn relay{fixed}{stated} => red<list<i64, 3>>(f, ...args)\n"
        )
    };
    let rejected = check(&[("m.hgl", &source(""))]);
    assert_eq!(codes(&rejected), no_candidate, "{}", rejected.report);
    let accepted = check(&[("m.hgl", &source(" requires associative(f)"))]);
    assert!(!accepted.rejected, "{}", accepted.report);
}

#[test]
fn an_operator_call_that_gives_a_pack_on_leaves_no_law_to_its_default() {
    // GEN-18b condition 5, GEN-18a condition 3 (#2431): also where a candidate
    // takes every value of the parameter, and for each form of the spread.
    let source = |asked: &str, stated: &str, call: &str| {
        let head = "const law: bool = associative(f), ...Ts>(f: const fn(T, T) -> T, a: T, xs: ...{Ts}) -> bool";
        format!(
            "{LAWS}operator tell<T, {head}\n\
             impl const fn tell<T, {head}{asked} => law\n\
             const fn outer<T, ...Ts>(f: const fn(T, T) -> T, a: T, xs: ...{{Ts}}) -> bool{stated} => {call}\n"
        )
    };
    let (whole, computed) = ("...xs)", "...{for k in arg_keys(Ts): xs[k]})");
    let (law, not) = (" requires associative(f)", " requires !associative(f)");
    for spread in [whole, computed] {
        let call = format!("tell(f, a, {spread}");
        let rejected = check(&[("m.hgl", &source("", "", &call))]);
        let no_candidate = ["operator/operator.no_candidate"];
        assert_eq!(
            codes(&rejected),
            no_candidate,
            "{call}: {}",
            rejected.report
        );
        assert!(
            rejected.report.contains("state the law or its absence"),
            "{call}: {}",
            rejected.report
        );
        // The body states the law, and the candidate asks the other answer.
        let rejected = check(&[("m.hgl", &source(" requires law", not, &call))]);
        assert_eq!(
            codes(&rejected),
            no_candidate,
            "{call}: {}",
            rejected.report
        );
        for (asked, stated, head) in [
            ("", law, "tell("),
            ("", not, "tell("),
            (" requires law", law, "tell("),
            (" requires !law", not, "tell("),
            // The call gives the parameter itself.
            ("", "", "tell{law: false}("),
            (" requires law", not, "tell{law: true}("),
            (" requires law", not, "tell<T, true>("),
        ] {
            let source = source(asked, stated, &format!("{head}f, a, {spread}"));
            let accepted = check(&[("m.hgl", &source)]);
            assert!(!accepted.rejected, "{source}: {}", accepted.report);
        }
    }
}

#[test]
fn a_generic_the_call_leaves_out_does_not_hide_what_else_is_required() {
    // GEN-2d, GEN-7c, FN-18: `need` has a generic with a default beside the
    // pack, and each conjunct is judged by what it names.
    let each = "each k in arg_keys(As) { As[k] == Ps[k] }";
    let source = |generic: &str, asked: &str, stated: &str, call: &str| {
        let shape = "(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R";
        format!(
            "{LAWS}const fn need<R, ...Ps, ...As, const {generic}>{shape} requires {asked} => f(...args)\n\
             const fn relay<R, ...Ps, ...As>{shape}{stated} => {call}\n"
        )
    };
    let states_each = format!(" requires {each}");
    let (one, plain) = ("N: i64 = 1", "need(f, ...args)");
    let law = "law: bool = associative(f)";
    for (generic, asked, stated, call) in [
        (one, format!("N != 2 && {each}"), "", plain),
        (one, format!("{each} && N == 1"), "", plain),
        (one, "N != 1".to_string(), "", plain),
        (one, "N != 2".to_string(), "", "need{N: 2}(f, ...args)"),
        (
            law,
            "law != false".to_string(),
            " requires !associative(f)",
            plain,
        ),
    ] {
        let read = check(&[("m.hgl", &source(generic, &asked, stated, call))]);
        let unmet = ["constraint/requires.unmet"];
        assert_eq!(codes(&read), unmet, "{asked} {call}: {}", read.report);
    }
    for (generic, asked, stated, call) in [
        (
            one,
            format!("N != 2 && {each}"),
            states_each.as_str(),
            plain,
        ),
        // The equality binds `N`, or the law, before its default.
        (law, "law == true".to_string(), "", plain),
        (one, "N == 2".to_string(), "", plain),
        (one, "N == 2".to_string(), "", "need{N: 2}(f, ...args)"),
        // After `f`, a name in the parentheses is the function's own.
        (one, "N != 2".to_string(), "", "need(f, N: 2, ...args)"),
        (
            law,
            "law != false".to_string(),
            " requires associative(f)",
            plain,
        ),
    ] {
        let read = check(&[("m.hgl", &source(generic, &asked, stated, call))]);
        assert_eq!(codes(&read), NONE, "{asked} {call}: {}", read.report);
    }
}

#[test]
fn only_what_can_bind_a_generic_keeps_it_from_its_default() {
    // GEN-2d, GEN-10b: an inequality offers no binding, so `N` is 1, and an
    // empty pack has no witness.
    let source = |asked: &str, bounds: &str| {
        format!(
            "module m\nconst fn need<...Ts, const N: i64 = 1>(xs: ...Ts) -> i64 requires {asked} => 1\n\
             const fn relay<...Us{bounds}>(xs: ...Us) -> i64 => need(...xs)\n"
        )
    };
    let past = |count: usize| {
        let others: String = (0..count).map(|at| format!(" && N != {at}")).collect();
        format!("any k in arg_keys(Ts) {{ k == N }}{others}")
    };
    for (asked, bounds, holds) in [
        ("any k in arg_keys(Ts) { k != N }", "", false),
        ("any k in arg_keys(Ts) { k != N }", "{1:*}", true),
        ("any k in arg_keys(Ts) { k == N }", "{1:*}", true),
        ("any k in arg_keys(Ts) { k == N }", "", false),
        ("any k in arg_keys(Ts) { k == N } && N != 0", "{1:*}", false),
        ("any k in arg_keys(Ts) { k == N } && N != 0", "{2:*}", true),
        // The last position that is sure to be there is the witness.
        (&past(8), "{9}", true),
        (&past(9), "{9}", false),
        (&past(40), "{41:*}", true),
        ("N != 2", "", true),
    ] {
        let read = check(&[("m.hgl", &source(asked, bounds))]);
        assert_eq!(!read.rejected, holds, "{asked}: {}", read.report);
    }
}

#[test]
fn a_witness_is_known_for_every_length_before_its_binding_waits() {
    // GEN-7c, GEN-10b: which entry binds the parameter is the instance's to
    // say. That one does is judged where the body is declared.
    let list = "any T in types(Ts) { T == list<f64, M> }";
    let same = "any X in types(Ts) { X == T }";
    let of_two = "any X in types(Ts) { X == T } && T in {i64, str}";
    for (generic, asked, own, stated, holds) in [
        ("const M: i64", list, "...Us{1:*}", "", false),
        (
            "const M: i64",
            list,
            "...Us",
            " requires any U in types(Us) { U == list<f64, 3> }",
            true,
        ),
        (
            "const M: i64",
            list,
            "...Us, const K: i64",
            " requires any U in types(Us) { U == list<f64, K> }",
            true,
        ),
        ("T", same, "...Us{1:*}", "", true),
        ("T", same, "...Us", "", false),
        ("T", of_two, "...Us{1:*}", "", false),
        (
            "T",
            of_two,
            "...Us",
            " requires any U in types(Us) { U == i64 }",
            true,
        ),
    ] {
        let source = format!(
            "module m\nconst fn need<...Ts, {generic}>(xs: ...Ts) -> i64 requires {asked} => 1\n\
             const fn relay<{own}>(xs: ...Us) -> i64{stated} => need(...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
    // The constant that a type of the body's `requires` holds is a witness.
    for (kind, stated, holds) in [
        ("bool", "Box<true>", true),
        ("bool", "Box<K>", true),
        ("str", "Box<\"x\">", true),
        ("f64", "Box<1.5>", true),
        ("bool", "i64", false),
    ] {
        let source = format!(
            "module m\nstruct Box<const b: {kind}> {{ x: i64 }}\n\
             const fn need<...Ts, const M: {kind}>(xs: ...Ts) -> i64 requires any T in types(Ts) {{ T == Box<M> }} => 1\n\
             const fn relay<...Us, const K: {kind}>(xs: ...Us) -> i64 requires any U in types(Us) {{ U == {stated} }} => need(...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
    // GEN-17a: a name gives a `str`, where the pack has an entry.
    for (kind, bounds, stated, holds) in [
        ("str", "{1:*}", "", true),
        ("str", "", " requires \"a\" in arg_keys(Us)", true),
        ("str", "", "", false),
        ("i64", "{1:*}", "", false),
    ] {
        let source = format!(
            "module m\nconst fn label<const s: {kind}, ...Ts>(xs: ...{{Ts}}) -> {kind} \
             requires any p in arg_keys(Ts) {{ s == p }} => s\n\
             const fn relay<...Us{bounds}>(xs: ...{{Us}}) -> {kind}{stated} => label(...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

#[test]
fn the_entries_written_beside_a_pack_are_known() {
    // GEN-7c, FN-19, FN-19b: written entries bind before those of the pack.
    let keyed = "any k in arg_keys(Ts) { N == k }";
    let all = "each T in types(Ts) { T == i64 }";
    for (asked, stated, call, holds) in [
        (keyed, "", "7, ...xs", true),
        (keyed, "", "...xs, 7", true),
        (keyed, "", "7, ...xs, ...xs", true),
        (keyed, "", "...xs", false),
        (all, "", "7, ...xs", false),
        (
            all,
            " requires each U in types(Us) { U == i64 }",
            "\"a\", ...xs",
            false,
        ),
        ("0 in arg_keys(Ts)", "", "7, ...xs", true),
        ("1 in arg_keys(Ts)", "", "7, ...xs", false),
        ("any T in types(Ts) { T == i64 }", "", "7, ...xs", true),
        ("any T in types(Ts) { T == str }", "", "7, ...xs", false),
    ] {
        let source = format!(
            "module m\nconst fn need<const N: i64 = 0, ...Ts>(xs: ...Ts) -> i64 requires {asked} => 1\n\
             const fn relay<...Us>(xs: ...Us) -> i64{stated} => need({call})\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
    for (asked, holds) in [
        ("any p in arg_keys(Ts) { s == p }", true),
        ("\"currency\" in arg_keys(Ts)", true),
        ("any k in arg_keys(Ts) { k == \"currency\" }", true),
        ("\"other\" in arg_keys(Ts)", false),
        ("each k in arg_keys(Ts) { k == \"currency\" }", false),
        ("each k in arg_keys(Ts) { k != \"currency\" }", false),
        ("each k in arg_keys(Ts) { k != 0 }", true),
    ] {
        let source = format!(
            "module m\nconst fn need<const s: str = \"\", ...Ts>(xs: ...{{Ts}}) -> i64 requires {asked} => 1\n\
             const fn relay<...Us>(xs: ...{{Us}}) -> i64 => need(currency: 7, ...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

#[test]
fn a_statement_of_a_pack_holds_beside_what_the_call_writes() {
    // GEN-7c.2: every `Us` of `i64`s makes `(i64, ...Us)` one too (#5295).
    let each = "each T in types(Ts) { T == i64 }";
    let any = "any T in types(Ts) { T == i64 }";
    let keyed = "each k in arg_keys(Ts) { Ts[k] == i64 }";
    let own = "each U in types(Us) { U == i64 }";
    let own_keyed = "each k in arg_keys(Us) { Us[k] == i64 }";
    let members = "Us[ZERO] == i64 && Us[ONE] == i64";
    let either = "each T in types(Ts) { T in {i64, str} }";
    let alike = "each A in types(Ts) { each B in types(Ts) { A == B } }";
    let mut wrong = Vec::new();
    for (asked, bounds, stated, call, holds) in [
        (each, "", own, "7, ...xs", true),
        (each, "", own, "...xs, 7", true),
        (each, "", own, "...xs, ...xs", true),
        (each, "", own, "7, ...{for k in arg_keys(Us): xs[k]}", true),
        (each, "", own, "\"a\", ...xs", false),
        (
            each,
            "",
            "each U in types(Us) { U == str }",
            "7, ...xs",
            false,
        ),
        (
            each,
            "",
            "any U in types(Us) { U == i64 }",
            "7, ...xs",
            false,
        ),
        // A pattern written for the pack has other types than `Us`.
        (
            each,
            "",
            own,
            "7, ...{for k in arg_keys(Us): [xs[k]]}",
            false,
        ),
        // Either side may visit the keys of its pack.
        (each, "", own_keyed, "7, ...xs", true),
        (keyed, "", own, "7, ...xs", true),
        (keyed, "", own_keyed, "7, ...xs", true),
        (keyed, "", own_keyed, "\"a\", ...xs", false),
        (
            either,
            "",
            "each U in types(Us) { U in {i64, str} }",
            "7, ...xs",
            true,
        ),
        (
            either,
            "",
            "each U in types(Us) { U in {i64, str} }",
            "true, ...xs",
            false,
        ),
        // GEN-10a: one pack with a witness is enough.
        (
            any,
            "",
            "any U in types(Us) { U == i64 }",
            "\"a\", ...xs",
            true,
        ),
        (any, "{1:*}", own, "\"a\", ...xs", true),
        (any, "", own, "\"a\", ...xs", false),
        // GEN-17b: each member is stated by its key, which is a name.
        (each, "{2}", members, "...xs", true),
        (each, "{2}", members, "7, ...xs", true),
        (each, "{2}", "Us[ZERO] == i64", "...xs", false),
        (each, "{3}", members, "...xs", false),
        (
            each,
            "{2}",
            "Us[ZERO] == i64 && Us[ONE] == str",
            "7, ...xs",
            false,
        ),
        (any, "{2}", "Us[ONE] == i64", "\"a\", ...xs", true),
        // Each conjunct of a universal condition is a fact of its own (#5723).
        (
            each,
            "",
            "each U in types(Us) { U == i64 && U != str }",
            "7, ...xs",
            true,
        ),
        (
            each,
            "",
            "each U in types(Us) { U != str && U == i64 }",
            "...xs, 7",
            true,
        ),
        (
            each,
            "",
            "each k in arg_keys(Us) { Us[k] == i64 && k != 9 }",
            "7, ...xs",
            true,
        ),
        (
            each,
            "",
            "each U in types(Us) { U == i64 || U != str }",
            "7, ...xs",
            false,
        ),
        (
            each,
            "",
            "any U in types(Us) { U == i64 && U != str }",
            "7, ...xs",
            false,
        ),
        (
            "each T in types(Ts) { T != str && T == i64 }",
            "",
            "each U in types(Us) { U == i64 } && each V in types(Us) { V != str }",
            "7, ...xs",
            true,
        ),
        (
            "each T in types(Ts) { T == i64 && T in {i64, str} }",
            "",
            "each U in types(Us) { U in {i64, str} }",
            "7, ...xs",
            false,
        ),
        // One entry has to be the witness of all that an `any` asks.
        (
            any,
            "",
            "any U in types(Us) { U == i64 && U != str }",
            "\"a\", ...xs",
            true,
        ),
        (
            "any T in types(Ts) { T == i64 && T != f64 }",
            "",
            "any U in types(Us) { U == i64 } && each V in types(Us) { V != f64 }",
            "\"a\", ...xs",
            true,
        ),
        (
            "any T in types(Ts) { T in {i64, f64} && T in {i64, bool} }",
            "",
            "any U in types(Us) { U in {i64, f64} } && any V in types(Us) { V in {i64, bool} }",
            "\"a\", ...xs",
            false,
        ),
        // What is stated of the pairs in `Us` says nothing of one with `7`.
        (
            alike,
            "",
            "each A in types(Us) { each B in types(Us) { A == B } }",
            "7, ...xs",
            false,
        ),
        // GEN-17: the keys of `Us` are others in `Ts`, where `7` has key 0.
        (
            "each k in arg_keys(Ts) { k == 0 || Ts[k] == str }",
            "",
            "each k in arg_keys(Us) { k == 0 || Us[k] == str }",
            "7, ...xs",
            false,
        ),
    ] {
        let source = format!(
            "module m\nconst ZERO: i64 = 0\nconst ONE: i64 = 1\n\
             const fn need<...Ts>(xs: ...Ts) -> i64 requires {asked} => 1\n\
             const fn relay<...Us{bounds}>(xs: ...Us) -> i64 requires {stated} => need({call})\n"
        );
        let read = check(&[("m.hgl", &source)]);
        if read.rejected == holds {
            wrong.push(format!("{source}: {}", read.report));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // GEN-17a: the names of the entries do not matter to their types.
    for (given, holds) in [("7", true), ("\"a\"", false)] {
        let source = format!(
            "module m\nconst fn need<...Ts>(xs: ...{{Ts}}) -> i64 requires {each} => 1\n\
             const fn relay<...Us>(xs: ...{{Us}}) -> i64 requires {own} => need(a: {given}, ...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

#[test]
fn positions_given_to_a_pack_of_a_function_are_not_no_entries() {
    // GEN-7c, FN-18: which input of `f` an entry with no name is only `f` says.
    // Its type is that of the pack that is given on.
    let of = |pack: &str, ty: &str| format!("each T in types({pack}) {{ T == {ty} }}");
    for (asked, stated, holds) in [
        ("each k in arg_keys(As) { As[k] == str }", "", false),
        ("any k in arg_keys(As) { As[k] == i64 }", "", false),
        (&of("As", "i64"), "", false),
        (&of("As", "i64"), &of("Us", "i64"), true),
        (&of("As", "i64"), &of("Us", "str"), false),
        ("each k in arg_keys(As) { !(k in {0, 1}) }", "", false),
        // FN-8b: each is an input of `f` all the same, and `Ps` names those.
        ("each k in arg_keys(As) { k in arg_keys(Ps) }", "", true),
        ("each k in arg_keys(As) { !(k in arg_keys(Ps)) }", "", false),
        ("each k in arg_keys(Ps) { k in arg_keys(As) }", "", false),
        ("any k in arg_keys(As) { k in arg_keys(Ps) }", "", false),
    ] {
        let stated = if stated.is_empty() {
            String::new()
        } else {
            format!(" requires {stated}")
        };
        let source = format!(
            "module m\nconst fn need<R, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> R requires {asked} => f(...args)\n\
             const fn relay<R, ...Ps, ...Us>(f: const fn(...{{Ps}}) -> R, xs: ...Us) -> R{stated} => need(f, ...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

#[test]
fn what_a_pack_of_a_function_takes_are_inputs_of_the_first_that_names_them() {
    // FN-8b, GEN-17a: `g` may name its inputs otherwise than `f` does.
    let asked = "each k in arg_keys(As) { k in arg_keys(Ps) }";
    let one = ("f: const fn(...{Ps}) -> i64", "f");
    let two = (
        "g: const fn(...{Ps}) -> i64, f: const fn(...{Ps}) -> i64",
        "g, f",
    );
    for ((functions, given), call, holds) in [
        (one, "...xs", true),
        (one, "1, ...xs", true),
        (one, "a: 1, ...xs", true),
        (two, "...xs", false),
        (two, "1, ...xs", false),
        (two, "a: 1, ...xs", false),
    ] {
        let source = format!(
            "module m\nconst fn need<...Ps, ...As>({functions}, args: ...{{As for f}}) -> i64 requires {asked} => f(...args)\n\
             const fn relay<...Ps, ...Us>({functions}, xs: ...Us) -> i64 => need({given}, {call})\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

#[test]
fn a_witness_is_found_in_the_type_of_a_written_entry() {
    // GEN-10b, FN-19b: the written entry is there for every length.
    for (kind, asked, entry, holds) in [
        ("const M: str", "T == Box<M>", "Box<\"x\">(x: 1)", true),
        ("const M: str", "T == Box<M>", "Box<K>(x: 1)", true),
        (
            "const M: str",
            "T == list<Box<M>>",
            "[Box<\"x\">(x: 1)]",
            true,
        ),
        ("M", "T == list<M>", "[Box<\"x\">(x: 1)]", true),
        ("const M: str", "T == Box<M>", "7", false),
    ] {
        let source = format!(
            "module m\nstruct Box<const b: str> {{ x: i64 }}\n\
             const fn need<...Ts, {kind}>(xs: ...Ts) -> i64 requires any T in types(Ts) {{ {asked} }} => 1\n\
             const fn relay<...Us, const K: str>(xs: ...Us) -> i64 => need({entry}, ...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

#[test]
fn an_each_of_a_pack_with_an_entry_states_the_any() {
    // GEN-7c condition 2, GEN-10a: an empty pack has no witness.
    let of = |mode: &str, ty: &str| format!("{mode} T in types(P) {{ T == {ty} }}");
    let pair = |outer: &str, inner: &str| {
        format!("{outer} T in types(P) {{ {inner} X in types(P) {{ X == T }} }}")
    };
    for (asked, stated, bounds, holds) in [
        (of("any", "i64"), of("each", "i64"), "{1:*}", true),
        (of("any", "i64"), of("each", "i64"), "", false),
        (of("any", "str"), of("each", "i64"), "{1:*}", false),
        (of("each", "i64"), of("any", "i64"), "{1:*}", false),
        (
            format!("!({})", of("any", "i64")),
            format!("!({})", of("each", "i64")),
            "{1:*}",
            false,
        ),
        (pair("each", "any"), pair("each", "each"), "{1:*}", true),
        // `(i64, str)` has the second and not the first.
        (
            format!("!({})", pair("each", "any")),
            format!("!({})", pair("each", "each")),
            "{1:*}",
            false,
        ),
        (
            format!("!({})", pair("each", "each")),
            format!("!({})", pair("each", "each")),
            "{1:*}",
            true,
        ),
        (
            "any T in types(P) { !(T == i64) }".to_string(),
            "each T in types(P) { !(T == i64) }".to_string(),
            "{1:*}",
            true,
        ),
    ] {
        for (open, close) in [("", ""), ("{", "}")] {
            let (asked, stated) = (asked.replace("(P)", "(Ts)"), stated.replace("(P)", "(Us)"));
            let source = format!(
                "module m\nconst fn need<...Ts>(xs: ...{open}Ts{close}) -> i64 requires {asked} => 1\n\
                 const fn relay<...Us{bounds}>(xs: ...{open}Us{close}) -> i64 requires {stated} => need(...xs)\n"
            );
            let read = check(&[("m.hgl", &source)]);
            assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
        }
    }
}

#[test]
fn witnesses_that_do_not_depend_on_each_other_are_found_apart() {
    // GEN-3c, GEN-10b: `A` is 1 and the others 0, or as the row says.
    let key = |name: &str| format!("any {name}k in arg_keys(Ts) {{ {name} == {name}k }}");
    let all = [key("A"), key("B"), key("C")].join(" && ");
    for (more, bounds, holds) in [
        ("A != 0", "{16}", true),
        ("C != 0", "{16}", true),
        ("A != 0 && B != 0 && C != 0", "{16}", true),
        ("A == 15 && B == 15 && C == 15", "{16}", true),
        // GEN-3c.3: three keys that differ are not each the first.
        ("A != B && B != C && A != C", "{16}", false),
        ("A != 0 && B != A", "{16}", true),
        ("A != 0 && B != A", "{2:*}", true),
        ("A != 0 && B != 0 && A != B", "{16}", false),
        ("A == B && A != 0", "{16}", true),
        ("A + 1 == 2", "{2:*}", true),
        ("A + 1 == 1 && B != A", "{2}", true),
        ("A + B == 2", "{2}", true),
        // `(0, 2)` and `(2, 0)` come in with a third entry.
        ("A + B == 2", "{2:*}", false),
        ("A != 0 && B == 90 && C != A", "{100}", true),
        ("A == 16", "{16}", false),
        ("C == 16", "{16}", false),
        ("A != B && B != C && A != C", "{2}", false),
        ("A != 0", "{1:*}", false),
    ] {
        let source = format!(
            "module m\nconst fn need<const A: i64, const B: i64, const C: i64, ...Ts>(xs: ...Ts) -> i64 requires {all} && {more} => 1\n\
             const fn relay<...Us{bounds}>(xs: ...Us) -> i64 => need(...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
    // One is found, and which name the other is only an instance says.
    for (bounds, holds) in [("{1:*}", true), ("", false)] {
        let source = format!(
            "module m\nconst fn need<const s: str, T, ...Ts>(xs: ...{{Ts}}) -> i64 \
             requires any k in arg_keys(Ts) {{ s == k }} && any X in types(Ts) {{ X == T }} && T == i64 => 1\n\
             const fn relay<...Us{bounds}>(xs: ...{{Us}}) -> i64 requires each U in types(Us) {{ U == i64 }} => need(...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

#[test]
fn a_witness_is_the_one_that_an_instance_takes() {
    // GEN-3c.3, GEN-10b.5: where the `any`s take different entries, a call binds
    // none. `[i64], ["a"], {"b": "c"}` first gives the pair of `K` below so.
    let one = "any T in types(Ts) { T == dict<K, V> }";
    let two = "any T in types(Ts) { T == list<K> } && any U in types(Ts) { U == dict<K, V> }";
    let stated = " requires any T in types(Us) { T == list<i64> } && any U in types(Us) { U == dict<i64, str> }";
    for (asked, relay, holds) in [
        // GEN-10b.3: an entry binds one parameter.
        (one.to_string(), "...Us|{1: \"a\"}, ...xs", false),
        (
            format!("{one} && K == i64"),
            "...Us|{1: \"a\"}, ...xs",
            true,
        ),
        (two.to_string(), "...Us|[1], {1: \"a\"}, ...xs", true),
        (two.to_string(), "...Us|{1: \"a\"}, [1], ...xs", true),
        (two.to_string(), "...Us|[1], ...xs, {1: \"a\"}", true),
        (
            format!("{two} && V == str"),
            "...Us|[\"b\"], [1], {1: \"a\"}, {\"b\": \"c\"}, ...xs",
            false,
        ),
        (
            format!("{two} && V == str"),
            "...Us|[\"b\"], [1], {\"b\": \"c\"}, {1: \"a\"}, ...xs",
            true,
        ),
    ] {
        let (own, call) = relay.split_once('|').unwrap();
        let source = format!(
            "module m\nconst fn need<K, V, ...Ts>(xs: ...Ts) -> i64 requires {asked} => 1\n\
             const fn relay<{own}>(xs: ...Us) -> i64 => need({call})\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
        // The same call with no pack.
        let call = call.replace(", ...xs", "");
        let source = format!(
            "module m\nconst fn need<K, V, ...Ts>(xs: ...Ts) -> i64 requires {asked} => 1\n\
             const fn used() -> i64 => need({call})\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
    // A member of the body's pack that is first for both.
    for (more, bounds, holds) in [
        ("T == S", "{1:*}", true),
        ("T == S", "", false),
        ("T != S", "{2}", false),
    ] {
        let source = format!(
            "module m\nconst fn need<T, S, ...Ts>(xs: ...Ts) -> i64 requires \
             any X in types(Ts) {{ X == T }} && any Y in types(Ts) {{ Y == S }} && {more} => 1\n\
             const fn relay<...Us{bounds}>(xs: ...Us) -> i64 => need(...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
    // Which list and which table are first only an instance says.
    let asked = two.replace("V", "str");
    let source = format!(
        "module m\nconst fn need<K, ...Ts>(xs: ...Ts) -> i64 requires {asked} => 1\n\
         const fn relay<...Us>(xs: ...Us) -> i64{stated} => need(...xs)\n"
    );
    let read = check(&[("m.hgl", &source)]);
    assert!(read.rejected, "{source}");
    // A written entry is tried before 256 members that may be anything.
    let source = "module m\nstruct Point { x: i64 }\n\
        const fn need<M, ...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) { T == M } && M in struct => 1\n\
        const fn relay<...Us{256}>(xs: ...Us) -> i64 => need(Point(x: 1), ...xs)\n";
    let read = check(&[("m.hgl", source)]);
    assert!(!read.rejected, "{}", read.report);
}

#[test]
fn several_anys_that_take_one_entry_have_a_first() {
    // GEN-10b.5, GEN-17a: the same `any` twice, a key that is stated, and what
    // a filter leaves.
    let twice = "any p in arg_keys(Ts) { s == p } && any q in arg_keys(Ts) { q == s }";
    let tied = "any p in arg_keys(Ts) { s == p } && any q in arg_keys(Ts) { t == q } && s == t";
    let stated = " requires \"a\" in arg_keys(Us)";
    for (asked, bounds, stated, holds) in [
        (twice, "{1}", stated, true),
        (twice, "{1:*}", "", true),
        (twice, "", "", false),
        (tied, "{1}", stated, true),
        // GEN-2d.2: a name of the pack comes before the default of `t`.
        (
            "any q in arg_keys(Ts) { t == q } && s == \"x\"",
            "{1:*}",
            "",
            true,
        ),
        (
            "any q in arg_keys(Ts) { t == q } && s == t",
            "{1}",
            stated,
            true,
        ),
        (
            "any q in arg_keys(Ts) { t == q } && s == \"x\"",
            "",
            "",
            false,
        ),
        // Which key is first is not known.
        (&format!("{tied} && s == \"a\""), "{2}", stated, true),
        (&format!("{twice} && s != \"b\""), "{1}", stated, true),
        (&format!("{twice} && s != \"a\""), "{1}", stated, false),
    ] {
        let source = format!(
            "module m\nconst fn label<const s: str, const t: str = \"\", ...Ts>(xs: ...{{Ts}}) -> str requires {asked} => s\n\
             const fn relay<...Us{bounds}>(xs: ...{{Us}}) -> str{stated} => label(...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
    let one = "any i in arg_keys(Ts) { A == i } && any j in arg_keys(Ts) { j == A }";
    let two = "any i in arg_keys(Ts) { A == i } && any j in arg_keys(Ts) { B == j }";
    for (asked, bounds, holds) in [
        (format!("{one} && A in {{99}}"), "{100}", true),
        (format!("{one} && A in {{100}}"), "{100}", false),
        (format!("{two} && A == B && A in {{99}}"), "{100}", true),
        (
            format!("{two} && A in {{99}} && B in {{98}} && A != B"),
            "{100}",
            true,
        ),
        (
            format!("{two} && A in {{98, 99}} && B in {{98, 99}} && A != B"),
            "{100}",
            false,
        ),
    ] {
        let source = format!(
            "module m\nconst fn need<const A: i64, const B: i64 = 0, ...Ts>(xs: ...Ts) -> i64 requires {asked} => 1\n\
             const fn relay<...Us{bounds}>(xs: ...Us) -> i64 => need(...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

#[test]
fn a_set_binds_only_what_each_of_its_alternatives_names() {
    // GEN-10b.2: with a pack and without one.
    // Another `any` may bind what the set only reads (GEN-3c.3).
    let beside = " && any S in types(Ts) { S == list<K> }";
    for (set, beside, holds) in [
        ("{i64, list<K>}", "", false),
        ("{set<K>, list<K>}", "", true),
        ("{i64, list<K>}", beside, true),
        ("{str, list<K>}", beside, true),
        ("{str, set<K>}", beside, false),
    ] {
        for call in ["7, [1], ...xs", "7, [1]"] {
            let source = format!(
                "module m\nconst fn need<K, ...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) {{ T in {set} }}{beside} => 1\n\
                 const fn relay<...Us>(xs: ...Us) -> i64 => need({call})\n"
            );
            let read = check(&[("m.hgl", &source)]);
            assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
        }
    }
}

#[test]
fn a_call_that_gives_a_pack_on_leaves_no_unstated_law_to_a_default() {
    // GEN-18b condition 5, GEN-8: with a `requires` or none, and once (ERR-9).
    let source = |asked: &str, stated: &str, call: &str, used: &str| {
        let shape = "(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R";
        format!(
            "{LAWS}const fn need<R, ...Ps, ...As, const law: bool = associative(f)>{shape}{asked} => f(...args)\n\
             const fn relay<R, ...Ps, ...As>{shape}{stated} => {call}\n{used}"
        )
    };
    let plain = "need(f, ...args)";
    let used = "const fn used() -> i64 => relay(plus<i64>, 1, 2)\n";
    for asked in ["", " requires law != false"] {
        for used in ["", used] {
            let read = check(&[("m.hgl", &source(asked, "", plain, used))]);
            let unresolved = ["type/generic.unresolved"];
            assert_eq!(codes(&read), unresolved, "{asked}: {}", read.report);
        }
        for (stated, call) in [
            (" requires associative(f)", plain),
            ("", "need{law: true}(f, ...args)"),
        ] {
            let read = check(&[("m.hgl", &source(asked, stated, call, used))]);
            assert_eq!(codes(&read), NONE, "{asked} {call}: {}", read.report);
        }
    }
    // GEN-8d: `null` gives `b` no type, and no entry can reach it.
    for (given, expected) in [
        ("null", &["type/generic.unresolved"][..]),
        ("Box<true>(x: 1)", &NONE[..]),
    ] {
        let source = format!(
            "module m\nstruct Box<const b: bool> {{ x: i64 }}\n\
             const fn late<const law: bool = associative(f), ...Ts>(f: const fn(i64, i64) -> i64, b: Box<law>?, xs: ...Ts) -> bool => law\n\
             const fn outer<...Ts>(f: const fn(i64, i64) -> i64, xs: ...Ts) -> bool => late(f, {given}, ...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(codes(&read), expected, "{given}: {}", read.report);
    }
}

#[test]
fn a_call_rejected_where_declared_is_not_reported_again_in_an_instance() {
    // ERR-9: both calls of `relay` make an instance of its body.
    let relay = pack_relay("const fn", "associative(f)", "");
    let source = format!(
        "{relay}const fn sub(a: i64, b: i64) -> i64 => a - b\n\
         const fn c() -> i64 => relay(sub, 2, 3)\n\
         const fn d() -> i64 => relay(add_<i64>, 2, 3)\n"
    );
    let rejected = check(&[("m.hgl", &source)]);
    assert_eq!(rejected.summary().len(), 1, "{}", rejected.report);
}

#[test]
fn an_entry_given_to_a_fixed_parameter_is_judged_by_its_key() {
    // GEN-7c, FN-19b, GEN-17: `price` gives `T` the type `Ps[price]`.
    for (stated, holds) in [
        ("", false),
        (" requires Ps[price] in {i64, f64, str}", false),
        (" requires Ps[price] in {i64, f64}", true),
        (" requires each k in arg_keys(Ps) { Ps[k] == f64 }", true),
    ] {
        let source = format!(
            "module m\nconst price: str = \"price\"\n\
             const fn scaled<T>(price: T, factor: f64) -> f64 requires T in {{i64, f64}} => factor\n\
             const fn relay<...Ps>(named: ...{{Ps}}) -> f64{stated} => scaled(...named, factor: 3.0)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

#[test]
fn a_set_of_a_type_with_a_boolean_parameter_settles_a_law_default() {
    // GEN-7c condition 2, GEN-8d, GEN-18b condition 5 (#3588): `t` is `true`
    // or `false` without a condition that says so.
    for (admitted, holds) in [
        ("A in {Box<t>}", true),
        ("A in {Box<t>} && t in {true, false}", true),
        ("A in {Box<t>} && t == true", true),
        ("A in {Box<t>, i64}", false),
        ("A in {Box<t>, i64} && t in {true, false}", false),
    ] {
        let source = format!(
            "module m\nstruct Box<const b: bool> {{ x: i64 }}\n\
             operator wrap<T, R>(x: T) -> R\n\
             impl const fn wrap(x: i64) -> Box<true> => Box<true>(x: 1)\n\
             impl const fn wrap(x: str) -> Box<false> => Box<false>(x: 2)\n\
             const fn g<S, const law: bool = associative(op), const k: bool>(op: const fn(i64, i64) -> i64, b: Box<k>, y: S) -> bool \
             requires S == Box<law> => law\n\
             const fn outer<T, A, const t: bool>(op: const fn(i64, i64) -> i64, x: T, z: A) -> bool \
             requires T in {{i64, str}} && {admitted} => g(op, wrap(x), z)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        let expected: &[&str] = if holds {
            &[]
        } else {
            &["type/generic.unresolved"]
        };
        assert_eq!(codes(&read), expected, "{admitted}: {}", read.report);
    }
}

#[test]
fn an_any_binds_the_first_key_of_a_named_and_of_a_positional_pack() {
    // GEN-10b condition 1, GEN-17a (#3588): the result's type has the key.
    let source = |label: &str, position: &str| {
        format!(
            "module m\nstruct Tag<const s: str> {{ x: i64 }}\nstruct At<const n: i64> {{ x: i64 }}\n\
             const fn label<const s: str, ...Ts>(xs: ...{{Ts}}) -> Tag<s> \
             requires any p in arg_keys(Ts) {{ s == p }} => Tag<s>(x: 1)\n\
             const fn first<const n: i64, ...Ts>(xs: ...Ts) -> At<n> \
             requires any p in arg_keys(Ts) {{ n == p }} => At<n>(x: 1)\n\
             const fn a() -> Tag<{label}> {{\n let t = label(currency: \"GBP\", minor: 500)\n return t\n}}\n\
             const fn b() -> At<{position}> {{\n let t = first(7)\n return t\n}}\n"
        )
    };
    let accepted = check(&[("m.hgl", &source("\"currency\"", "0"))]);
    assert_eq!(codes(&accepted), NONE, "{}", accepted.report);
    let rejected = check(&[("m.hgl", &source("\"minor\"", "1"))]);
    let mismatch = "type/type.mismatch";
    assert_eq!(
        codes(&rejected),
        [mismatch, mismatch],
        "{}",
        rejected.report
    );
}

#[test]
fn a_false_condition_rejects_where_a_pack_is_given_on() {
    // GEN-3, GEN-7c, GEN-18b: beside a law the body states, what is false
    // whatever the pack is rejects (#2771).
    let source = |asked: &str, stated: &str| {
        format!(
            "module m\n\
             const fn need<R, T, ...Ps, ...As>(t: T, f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> R \
             requires {asked} => f(...args)\n\
             const fn relay<R, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> R \
             {stated} => need(1, f, ...args)\n\
             const fn used() -> i64 => relay(add_<i64>, 2, 3)\n"
        )
    };
    let law = "requires associative(f)";
    for (asked, stated) in [
        ("associative(f) && T == i64", law),
        (
            "associative(f) && R == i64",
            "requires associative(f) && R == i64",
        ),
        (
            "associative(f) && T == i64 && (each P in types(Ps) { P == i64 })",
            "requires associative(f) && (each P in types(Ps) { P == i64 })",
        ),
        ("T == i64", ""),
    ] {
        let accepted = check(&[("m.hgl", &source(asked, stated))]);
        assert!(!accepted.rejected, "{asked}: {}", accepted.report);
    }
    // GEN-7c condition 1: what the body does not state is not known (#2367).
    for asked in [
        "associative(f) && R == i64",
        "associative(f) && Ps[\"lhs\"] == i64",
        "associative(f) && T == i64 && (each P in types(Ps) { P == i64 })",
    ] {
        let rejected = check(&[("m.hgl", &source(asked, law))]);
        assert_eq!(
            codes(&rejected),
            ["constraint/requires.unmet"],
            "{asked}: {}",
            rejected.report
        );
    }
    for (asked, stated) in [
        ("T == str", ""),
        ("associative(f) && T == str", law),
        ("associative(f) && R == str", law),
        ("associative(f) && !(add_(T, T) -> T)", law),
        (
            "associative(f) && T == str && (each P in types(Ps) { P == i64 })",
            law,
        ),
    ] {
        // It rejects at `need`, and not again at the call of `relay` (ERR-9).
        let rejected = check(&[("m.hgl", &source(asked, stated))]);
        let summary = rejected.summary();
        assert!(
            matches!(&summary[..], [report] if report.starts_with("m.hgl:3:")
                && report.contains("constraint/requires.unmet")),
            "{asked}: {}",
            rejected.report
        );
    }
}

/// A function that asks `asked` of its own parameter `g`, and an operator
/// that gives a function its pack on. `plus` has the law and `minus` has not.
fn given_on(asked: &str, body: &str) -> String {
    format!(
        "module m\n\
         operator plus<T>(a: T, b: T) -> T properties<i64> {{ associative }}\n\
         impl const fn plus(a: i64, b: i64) -> i64 => a + b\n\
         operator minus<T>(a: T, b: T) -> T\n\
         impl const fn minus(a: i64, b: i64) -> i64 => a - b\n\
         const fn twice_by<T>(g: const fn(T, T) -> T, a: T) -> T requires {asked} => g(a, a)\n\
         const fn whole(g: const fn(i64, i64) -> i64, a: i64) -> i64 requires associative(g) => g(a, a)\n\
         operator pass<R, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> R\n\
         impl const fn pass<R, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> R => f(...args)\n\
         const fn count<R, ...Ps>(f: const fn(...{{Ps}}) -> R) -> i64 => 1\n\
         {body}\n"
    )
}

#[test]
fn a_function_given_on_has_its_law_judged_where_its_parameter_is_bound() {
    // GEN-18 condition 2, FN-17e condition 2 (#2790).
    let law = "associative(g)";
    for (asked, call) in [
        (law, "pass(twice_by<i64>, plus, 2)"),
        (law, "pass(twice_by, plus, 2)"),
        (law, "pass(whole, plus, 2)"),
        (law, "pass(twice_by<i64>, g: plus, a: 2)"),
        ("associative(g) && T == i64", "pass(twice_by<i64>, plus, 2)"),
        (
            "associative(g) && plus(T, T) -> T",
            "pass(twice_by<i64>, plus, 2)",
        ),
        ("!associative(g)", "pass(twice_by<i64>, minus, 2)"),
        // No call gives `g` a function, so its law is asked of none.
        (law, "count(twice_by<i64>)"),
    ] {
        let accepted = check(&[(
            "m.hgl",
            &given_on(asked, &format!("const fn top() -> i64 => {call}")),
        )]);
        assert_eq!(
            accepted.judged(),
            NONE,
            "{asked}: {call}: {}",
            accepted.report
        );
    }
}

#[test]
fn a_generic_body_checks_the_law_of_a_function_bound_by_the_pack() {
    // GEN-7c condition 1, GEN-18 condition 2, FN-17e condition 2 (#2792).
    let scalar = "const fn top<T>(a: T) -> T requires T == i64";
    for (with_law, without_law) in [("plus", "minus"), ("plus<T>", "minus<T>")] {
        let accepted = given_on(
            "associative(g)",
            &format!("{scalar} => pass(twice_by<T>, {with_law}, a)"),
        );
        let accepted = check(&[("m.hgl", &accepted)]);
        assert_eq!(accepted.judged(), NONE, "{}", accepted.report);

        let rejected = given_on(
            "associative(g)",
            &format!("{scalar} => pass(twice_by<T>, {without_law}, a)"),
        );
        let rejected = check(&[("m.hgl", &rejected)]);
        assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
        assert_eq!(rejected.findings[0].code, "constraint/requires.unmet");
        assert!(
            rejected.report.contains("does not hold for this call"),
            "{}",
            rejected.report
        );
    }
}

#[test]
fn a_generic_body_uses_nested_operand_types_when_checking_a_pack_function_law() {
    // GEN-7c, GEN-18, FN-17e: the operator's law is on list<i64>.
    let source = given_on(
        "associative(g)",
        concat!(
            "operator take_left<T>(a: T, b: T) -> T properties<list<i64>> { associative }\n",
            "impl const fn take_left(a: list<i64>, b: list<i64>) -> list<i64> => a\n",
            "const fn twice_list<T>(g: const fn(list<T>, list<T>) -> list<T>, a: list<T>) -> list<T> ",
            "requires associative(g) => g(a, a)\n",
            "const fn top<T>(a: list<T>) -> list<T> requires T == i64 => ",
            "pass(twice_list<T>, take_left<list<T>>, a)",
        ),
    );
    let accepted = check(&[("m.hgl", &source)]);
    assert_eq!(accepted.judged(), NONE, "{}", accepted.report);
}

#[test]
fn a_generic_body_uses_stated_types_for_a_written_operator_pack() {
    // GEN-7c, GEN-8b, GEN-18, FN-17e: T supplies a written pack member.
    let source = given_on(
        "associative(g)",
        concat!(
            "operator pack_plus<...Ps>(a: i64, b: i64) -> i64\n",
            "    requires each P in types(Ps) { P == i64 }\n",
            "    properties<i64> { associative }\n",
            "impl const fn pack_plus(a: i64, b: i64) -> i64 => a + b\n",
            "const fn top<T>(a: T) -> T requires T == i64 => pass(twice_by<T>, pack_plus<T>, a)",
        ),
    );
    let accepted = check(&[("m.hgl", &source)]);
    assert_eq!(accepted.judged(), NONE, "{}", accepted.report);
}

#[test]
fn a_function_given_on_without_its_law_is_unmet_at_that_call() {
    // GEN-3, GEN-18 conditions 3 and 4 (#2790): the condition is false, not
    // one this compiler cannot judge.
    let law = "associative(g)";
    for (asked, call) in [
        (law, "pass(twice_by<i64>, minus, 2)"),
        (law, "pass(twice_by, minus, 2)"),
        (law, "pass(whole, minus, 2)"),
        (law, "pass(twice_by<i64>, g: minus, a: 2)"),
        (law, "pass(twice_by<i64>, ordinary, 2)"),
        (
            "associative(g) && T == i64",
            "pass(twice_by<i64>, minus, 2)",
        ),
        ("!associative(g)", "pass(twice_by<i64>, plus, 2)"),
        // False whatever the law is, so also where no call gives `g`.
        ("associative(g) && T == str", "count(twice_by<i64>)"),
    ] {
        let rejected = check(&[(
            "m.hgl",
            &given_on(
                asked,
                &format!(
                    "const fn ordinary(a: i64, b: i64) -> i64 => a + b\nconst fn top() -> i64 => {call}"
                ),
            ),
        )]);
        assert_eq!(
            rejected.findings.len(),
            1,
            "{asked}: {call}: {}",
            rejected.report
        );
        assert_eq!(rejected.findings[0].code, "constraint/requires.unmet");
        assert!(
            rejected.report.contains("does not hold for this call"),
            "{asked}: {call}: {}",
            rejected.report
        );
    }
}

/// The programs of [`given_on`] with an operator `first` that gives a function
/// `plus` for its first parameter `g` itself, and leaves `g` out of the pack
/// that a call of the operator supplies (FN-8d). `first_minus` gives `minus`,
/// and `held` is the same as a plain function.
fn given_without(asked: &str, body: &str) -> String {
    let heads = "<R, G, ...Ps, ...As, const skip: str = \"g\">(f: const fn(g: G, ...{Ps}) -> R, args: ...{As for f without skip}) -> R";
    given_on(
        asked,
        &format!(
            "operator first{heads}\n\
             impl const fn first{heads} => f(plus, ...args)\n\
             operator first_minus{heads}\n\
             impl const fn first_minus{heads} => f(minus, ...args)\n\
             const fn held{heads} => f(minus, ...args)\n\
             const fn both(g: const fn(i64, i64) -> i64, h: const fn(i64, i64) -> i64, a: i64) -> i64 requires associative(g) && associative(h) => g(a, h(a, a))\n\
             const fn packed<T, ...Ts>(g: const fn(T, T) -> T, a: T, rest: ...Ts) -> T requires associative(g) => g(a, a)\n\
             {body}"
        ),
    )
}

/// FN-8d, GEN-2d.3: reflection must omit g before placing 2 at a.
/// The implementation still names the exclusion directly.
#[test]
fn a_reflected_exclusion_follows_its_default_dependencies() {
    let source = given_without(
        "associative(g)",
        "const fn top() -> i64 => first(twice_by<i64>, 2)",
    );
    for defaults in [
        "const key: str = \"g\", const skip: str = key",
        "const skip: str = key, const key: str = \"g\"",
    ] {
        let program = source.replacen("const skip: str = \"g\"", defaults, 1);
        let checked = check(&[("m.hgl", &program)]);
        assert!(checked.findings.is_empty(), "{}", checked.report);
    }
}

#[test]
fn a_law_of_a_parameter_the_pack_leaves_out_is_not_asked_of_the_pack() {
    // GEN-18, FN-8d (#2794): the call binds no function to `g`, and the one
    // that the operator gives has what is asked.
    let law = "associative(g)";
    for (asked, body) in [
        (law, "const fn top() -> i64 => first(twice_by<i64>, 2)"),
        (
            "!associative(g)",
            "const fn top() -> i64 => first_minus(twice_by<i64>, 2)",
        ),
        (
            "!associative(g)",
            "const fn top() -> i64 => held(twice_by<i64>, 2)",
        ),
        (
            "associative(g) && T == i64",
            "const fn top() -> i64 => first(twice_by<i64>, 2)",
        ),
        // The law of `h`, which the pack does bind, is asked and holds.
        (law, "const fn top() -> i64 => first(both, plus, 2)"),
        // The same of a function with a type pack, and of a body's own `T`.
        (law, "const fn top() -> i64 => count(packed<i64, i64>)"),
        (
            "!associative(g)",
            "const fn top() -> i64 => count(twice_by<i64>)",
        ),
        (
            law,
            "const fn top() -> i64 => pass(packed<i64, i64>, plus, 2, 3)",
        ),
        (law, "const fn top<T>(a: T) -> i64 => count(twice_by<T>)"),
    ] {
        let accepted = check(&[("m.hgl", &given_without(asked, body))]);
        assert_eq!(
            accepted.summary(),
            NONE,
            "{asked}: {body}: {}",
            accepted.report
        );
    }
}

/// One `requires.unmet` that does not hold, at `call` alone in `top`.
fn assert_unmet_at(asked: &str, call: &str) -> String {
    let source = given_without(asked, &format!("const fn top() -> i64 => {call}"));
    let rejected = check(&[("m.hgl", &source)]);
    assert_eq!(
        rejected.findings.len(),
        1,
        "{asked}: {call}: {}",
        rejected.report
    );
    assert_eq!(rejected.findings[0].code, "constraint/requires.unmet");
    assert!(
        rejected.report.contains("does not hold for this call"),
        "{asked}: {call}: {}",
        rejected.report
    );
    rejected.report
}

#[test]
fn a_condition_false_whatever_the_left_out_law_is_rejects() {
    // GEN-3, GEN-18, FN-8d (#2794).
    let law = "associative(g)";
    let neither = "associative(g) && !associative(g)";
    for (asked, call) in [
        ("associative(g) && T == str", "first(twice_by<i64>, 2)"),
        ("!associative(g) && T == str", "first(twice_by<i64>, 2)"),
        (
            "(associative(g) && T == str) || T == f64",
            "first(twice_by<i64>, 2)",
        ),
        // One law of one function has one answer (#2809).
        (neither, "first(twice_by<i64>, 2)"),
        (neither, "count(twice_by<i64>)"),
        // `h` is bound to a function without the law.
        (law, "first(both, minus, 2)"),
        (law, "pass(packed<i64, i64>, minus, 2, 3)"),
    ] {
        assert_unmet_at(asked, call);
    }
}

#[test]
fn a_condition_on_many_laws_is_judged_with_one_answer_for_each() {
    // GEN-3, GEN-18 (#2794, #2809): the call binds none of the functions.
    let names: Vec<String> = (0..20).map(|at| format!("g{at}")).collect();
    let source = |condition: &str, top: &str| {
        let parameters: String = names
            .iter()
            .map(|name| format!("{name}: const fn(T, T) -> T, "))
            .collect();
        given_on(
            "associative(g)",
            &format!(
                "const fn many<T>({parameters}x: T) -> T requires {condition} => x\n\
                 {top}"
            ),
        )
    };
    let concrete = "const fn top() -> i64 => count(many<i64>)";
    let each = |of: &dyn Fn(&str) -> String| {
        let terms: Vec<String> = names.iter().map(|name| of(name)).collect();
        terms.join(" && ")
    };
    let both = each(&|g| format!("associative({g}) && commutative({g})"));
    let one = each(&|g| format!("(associative({g}) || commutative({g}))"));
    let only = each(&|g| format!("!associative({g}) && (associative({g}) || commutative({g}))"));
    // The second law, with either answer to the first.
    let second = each(&|g| {
        format!("(associative({g}) || commutative({g})) && (!associative({g}) || commutative({g}))")
    });
    for condition in [&both, &one, &only, &second] {
        let accepted = check(&[("m.hgl", &source(condition, concrete))]);
        assert!(!accepted.rejected, "{condition}: {}", accepted.report);
        // The last law asked can not be both.
        let neither = format!("{condition} && commutative(g19) && !commutative(g19)");
        let rejected = check(&[("m.hgl", &source(&neither, concrete))]);
        assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
        assert_eq!(rejected.findings[0].code, "constraint/requires.unmet");
        assert!(
            rejected.report.contains("does not hold for this call"),
            "{neither}: {}",
            rejected.report
        );
    }
    // GEN-7c: beside a condition that turns on what the body states of `T`.
    let stated = format!("T == i64 && {second}");
    for (states, met) in [(" requires T == i64", true), ("", false)] {
        let top = format!("const fn top<T>(x: T) -> i64{states} => count(many<T>)");
        let checked = check(&[("m.hgl", &source(&stated, &top))]);
        assert_eq!(!checked.rejected, met, "{top}: {}", checked.report);
    }
}

#[test]
fn a_function_the_body_gives_its_parameter_has_the_law_asked_of_it() {
    // GEN-7p, GEN-18 conditions 2 to 4, FN-19b condition 4 (#2794): the
    // instance knows both functions, and rejects at the call that makes it.
    for (asked, call) in [
        ("associative(g)", "first_minus(twice_by<i64>, 2)"),
        ("associative(g)", "held(twice_by<i64>, 2)"),
        ("!associative(g)", "first(twice_by<i64>, 2)"),
    ] {
        let report = assert_unmet_at(asked, call);
        assert!(
            report.contains("the instance's body rejects here"),
            "{asked}: {call}: {report}"
        );
    }
}

#[test]
fn a_law_and_an_operator_requirement_are_judged_together() {
    // GEN-7c, GEN-16, GEN-18b: neither answer stands in for the other
    // (#2273, #2316).
    let takes = "associative(f) && add_(T, T) -> T";
    let lacks = "associative(f) && !(add_(T, T) -> T)";
    for (asked, stated) in [
        (takes, takes),
        (takes, "associative(f) && T in {i64, f64}"),
        (lacks, "associative(f) && T in {bool}"),
        // GEN-7c, condition 6: the body states nothing of what the callee
        // asks of an operator, which each instance judges (GEN-7r).
        (takes, "associative(f)"),
        (lacks, "associative(f)"),
    ] {
        let accepted = check(&[("m.hgl", &law_relay(asked, stated))]);
        assert!(
            !accepted.rejected,
            "{asked} under {stated}: {}",
            accepted.report
        );
    }
    for (asked, stated) in [(takes, "T in {i64, f64}"), (lacks, "T in {bool}")] {
        let rejected = check(&[("m.hgl", &law_relay(asked, stated))]);
        let summary = rejected.judged();
        assert!(
            matches!(&summary[..], [report] if report.starts_with("m.hgl:3:")
                && report.ends_with("constraint/requires.unmet GEN-7")),
            "{asked} under {stated}: {}",
            rejected.report
        );
    }
}

#[test]
fn a_negated_operator_requirement_is_judged_in_each_instance() {
    // GEN-7c, condition 6, GEN-7r: whether `add_` takes a `T` is asked of
    // each instance, also where the body states the type of a value
    // parameter (#2316, #2785).
    let rejected = check(&[(
        "m.hgl",
        "module m\n\
         const fn need<T, N>(v: T) -> i64 requires !(add_(T, T) -> T) && type(N) == i64 => 1\n\
         const fn relay<T, const N: i64>(v: T) -> i64 requires type(N) == i64 => need<T, N>(v)\n\
         const fn lacks() -> i64 => relay<bool, 1>(true)\n\
         const fn takes() -> i64 => relay<i64, 1>(1)\n",
    )]);
    assert_eq!(
        rejected.summary(),
        ["m.hgl:5:28 constraint/requires.unmet GEN-3"],
        "{}",
        rejected.report
    );
}

/// The code of each finding.
fn codes(checked: &Checked) -> Vec<&str> {
    let findings = checked.findings.iter();
    findings.map(|finding| finding.code.as_str()).collect()
}

#[test]
fn a_key_that_only_some_lengths_of_a_pack_given_on_reach_is_not_told() {
    // GEN-7c.1–2, GEN-17c: a callback awaiting reflection does not
    // discharge the requirement on the separate tuple pack (#2786).
    let source = |asked: &str, stated: &str| {
        format!(
            "module m\n\
             const fn need<R, ...Ts, ...Ps>(rest: tuple<...Ts>, f: const fn(...{{Ps}}) -> R) -> i64 \
             requires associative(f) && {asked} => 1\n\
             const fn relay<R, ...Us, ...Ps>(rest: tuple<...Us>, f: const fn(...{{Ps}}) -> R) -> i64 \
             requires associative(f){stated} => need(rest, f)\n"
        )
    };
    for (asked, stated) in [
        ("1 in arg_keys(Ts)", " && 1 in arg_keys(Us)"),
        ("!(0 in arg_keys(Ts))", " && !(0 in arg_keys(Us))"),
        ("!(\"a\" in arg_keys(Ts))", ""),
    ] {
        let accepted = check(&[("m.hgl", &source(asked, stated))]);
        assert!(!accepted.rejected, "{asked}: {}", accepted.report);
    }
    // A possible position is insufficient, as is an impossible one.
    for (asked, stated) in [
        ("\"a\" in arg_keys(Ts)", ""),
        ("-1 in arg_keys(Ts)", ""),
        ("1 in arg_keys(Ts)", ""),
        ("1 in arg_keys(Ts)", " && !(1 in arg_keys(Us))"),
    ] {
        let rejected = check(&[("m.hgl", &source(asked, stated))]);
        assert_eq!(
            codes(&rejected),
            ["constraint/requires.unmet"],
            "{asked}{stated}: {}",
            rejected.report
        );
    }
    // The program of #2786, with the call that gives both packs.
    let issue = "module m\n\
        const fn need<R, ...Ts, ...Ps, ...As>(rest: tuple<...Ts>, f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R \
        requires associative(f) && 1 in arg_keys(Ts) => f(...args)\n\
        const fn relay<R, ...Us, ...Ps, ...As>(rest: tuple<...Us>, f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R \
        requires associative(f) && 1 in arg_keys(Us) => need(rest, f, ...args)\n\
        const fn used() -> i64 => relay((1, 2), add_<i64>, 2, 3)\n";
    let accepted = check(&[("m.hgl", issue)]);
    assert!(!accepted.rejected, "{}", accepted.report);
}

#[test]
fn a_key_of_a_tuple_capture_is_judged_by_the_lengths_the_body_admits() {
    // GEN-7c, GEN-10, GEN-17c: a capture that holds the caller's pack has a
    // position where every length the body admits reaches it (#2786).
    let source = |pack: &str, tuple: &str, asked: &str, stated: &str| {
        format!(
            "module m\n\
             const fn need<...Ts>(rest: tuple<...Ts>) -> i64 requires {asked} => 1\n\
             const fn relay<{pack}>(rest: tuple<{tuple}>) -> i64 {stated} => need(rest)\n"
        )
    };
    let has = "requires 1 in arg_keys(Us)";
    let has_not = "requires !(1 in arg_keys(Us))";
    for (pack, tuple, asked, stated) in [
        ("...Us", "...Us", "1 in arg_keys(Ts)", has),
        ("...Us", "...Us", "0 in arg_keys(Ts)", has),
        ("...Us", "i64, ...Us", "2 in arg_keys(Ts)", has),
        ("...Us", "...Us", "!(1 in arg_keys(Ts))", has_not),
        ("...Us", "...Us, i64", "!(2 in arg_keys(Ts))", has_not),
        ("...Us", "i64, ...Us", "0 in arg_keys(Ts)", ""),
        ("...Us", "...Us, i64", "0 in arg_keys(Ts)", ""),
        ("...Us{1:*}", "...Us", "0 in arg_keys(Ts)", ""),
        ("...Us{1:2}", "...Us", "!(2 in arg_keys(Ts))", ""),
        ("...Us", "...Us", "!(\"a\" in arg_keys(Ts))", ""),
    ] {
        let accepted = check(&[("m.hgl", &source(pack, tuple, asked, stated))]);
        assert!(
            !accepted.rejected,
            "{pack} {tuple} {asked} {stated}: {}",
            accepted.report
        );
    }
    for (pack, tuple, asked, stated) in [
        // Only some of the lengths have the key.
        ("...Us", "...Us", "1 in arg_keys(Ts)", ""),
        ("...Us", "...Us", "0 in arg_keys(Ts)", ""),
        ("...Us", "...Us", "!(1 in arg_keys(Ts))", ""),
        ("...Us", "...Us, i64", "1 in arg_keys(Ts)", ""),
        ("...Us", "...Us", "2 in arg_keys(Ts)", has),
        ("...Us{1:2}", "...Us", "1 in arg_keys(Ts)", ""),
        // None has it.
        ("...Us{1:2}", "...Us", "2 in arg_keys(Ts)", ""),
        ("...Us", "...Us", "1 in arg_keys(Ts)", has_not),
        ("...Us", "...Us", "\"a\" in arg_keys(Ts)", ""),
    ] {
        let rejected = check(&[("m.hgl", &source(pack, tuple, asked, stated))]);
        assert_eq!(
            codes(&rejected),
            ["constraint/requires.unmet"],
            "{pack} {tuple} {asked} {stated}: {}",
            rejected.report
        );
    }
}

#[test]
fn quantified_keys_of_a_forwarded_tuple_pack_use_its_admitted_lengths() {
    // GEN-7c, GEN-10a, GEN-17c: the caller's marker has no key of its own.
    let source = |pack: &str, asked: &str, stated: &str| {
        format!(
            "module m\n\
             const fn need<...Ts>(rest: tuple<...Ts>) -> i64 requires {asked} => 1\n\
             const fn relay<{pack}>(rest: tuple<...Us>) -> i64 {stated} => need(rest)\n"
        )
    };
    for (pack, asked, stated) in [
        (
            "...Us",
            "any k in arg_keys(Ts) { k == 1 }",
            "requires any j in arg_keys(Us) { j == 1 }",
        ),
        ("...Us{2}", "any k in arg_keys(Ts) { 1 == k }", ""),
        ("...Us{0}", "each k in arg_keys(Ts) { k != 0 }", ""),
        ("...Us{0}", "each k in arg_keys(Ts) { !!(k != 0) }", ""),
        (
            "...Us",
            "any k in arg_keys(Ts) { !!(k == 1) }",
            "requires 1 in arg_keys(Us)",
        ),
        (
            "...Us",
            "each k in arg_keys(Ts) { k != 1 }",
            "requires !any j in arg_keys(Us) { j == 1 }",
        ),
        (
            "...Us",
            "1 in arg_keys(Ts)",
            "requires !!!(each j in arg_keys(Us) { j != 1 })",
        ),
    ] {
        let accepted = check(&[("m.hgl", &source(pack, asked, stated))]);
        assert!(!accepted.rejected, "{asked}: {}", accepted.report);
    }
    for (pack, asked) in [
        ("...Us", "any k in arg_keys(Ts) { k == 0 }"),
        ("...Us", "any k in arg_keys(Ts) { !!(k == 0) }"),
        ("...Us{0}", "any k in arg_keys(Ts) { k == 0 }"),
        ("...Us", "each k in arg_keys(Ts) { k != 1 }"),
    ] {
        let rejected = check(&[("m.hgl", &source(pack, asked, ""))]);
        assert_eq!(
            codes(&rejected),
            ["constraint/requires.unmet"],
            "{asked}: {}",
            rejected.report
        );
    }
}

#[test]
fn a_computed_pack_position_uses_the_callees_value_argument() {
    // GEN-3, GEN-7c, GEN-10a, GEN-17b: the default selects position 1.
    // The caller's own M must not change which position is required.
    let source = |pack: &str, condition: &str, stated: &str| {
        format!(
            "module m\n\
             const fn need<...Ts, const M: i64 = 0>(rest: tuple<...Ts>) -> i64\n\
                 requires {condition} => 1\n\
             const fn relay<{pack}>(rest: tuple<...Us>) -> i64 {stated} => need(rest)\n"
        )
    };
    for condition in [
        "any k in arg_keys(Ts) { k == M + 1 }",
        "!(each k in arg_keys(Ts) { M + 1 != k })",
    ] {
        each_is(&[
            (source("...Us{2}", condition, ""), true),
            (source("...Us{1}", condition, ""), false),
            (source("...Us{2}, const M: i64 = 1", condition, ""), true),
            (
                source("...Us", condition, "requires 1 in arg_keys(Us)"),
                true,
            ),
        ]);
    }
}

#[test]
fn nested_key_quantifiers_cannot_use_a_forwarded_marker_as_a_witness() {
    // GEN-7c, GEN-10a, GEN-17c: the outer key is symbolic until its pack
    // supplies an entry. An empty outer pack has no passes at all.
    let source = |outer: &str, us: &str, ws: &str| {
        format!(
            "module m\n\
             const fn need<...Ts, ...Vs>(a: tuple<...Ts>, b: tuple<...Vs>) -> i64\n\
                 requires {outer} j in arg_keys(Vs) {{ any k in arg_keys(Ts) {{ k == j }} }} => 1\n\
             const fn relay<{us}, {ws}>(a: tuple<...Us>, b: tuple<...Ws>) -> i64 => need(a, b)\n"
        )
    };
    for (outer, us) in [("each", "...Us{2}"), ("any", "...Us{1}")] {
        let rejected = check(&[("m.hgl", &source(outer, us, "...Ws"))]);
        assert_eq!(
            codes(&rejected),
            ["constraint/requires.unmet"],
            "{outer}: {}",
            rejected.report
        );
    }
    let accepted = check(&[("m.hgl", &source("each", "...Us{0}", "...Ws{0}"))]);
    assert!(!accepted.rejected, "{}", accepted.report);
}

#[test]
fn an_empty_splice_cannot_prove_a_later_positional_key() {
    // GEN-10a, GEN-17c: the lone fixed element has key 0 after expansion.
    let source = "module m\n\
        const fn need<...Ts>(rest: tuple<...Ts>) -> i64\n\
            requires each k in arg_keys(Ts) { k in {1} } => 1\n\
        const fn relay<...Us{0}>(rest: tuple<...Us, i64>) -> i64 => need(rest)\n";
    let rejected = check(&[("m.hgl", source)]);
    assert_eq!(
        codes(&rejected),
        ["constraint/requires.unmet"],
        "{}",
        rejected.report
    );
}

#[test]
fn a_position_a_named_pack_has_not_bounds_no_length() {
    // GEN-17a, GEN-17c: entries under names have no position, and a tuple of
    // the pack's types has one for each of them (#2786).
    let source = "module m\n\
        const fn need<...Ts>(rest: tuple<...Ts>) -> i64 requires !(1 in arg_keys(Ts)) => 1\n\
        const fn relay<...Us>(rest: tuple<...Us>, named: ...{Us}) -> i64 \
        requires !(1 in arg_keys(Us)) => need(rest)\n";
    let rejected = check(&[("m.hgl", source)]);
    assert_eq!(
        codes(&rejected),
        ["constraint/requires.unmet"],
        "{}",
        rejected.report
    );
}

/// Holds each program to the codes it is refused with, none where accepted.
#[track_caller]
fn each_is(programs: &[(String, bool)]) {
    for (source, accepted) in programs {
        let checked = check(&[("m.hgl", source)]);
        let expected: &[&str] = if *accepted {
            &[]
        } else {
            &["constraint/requires.unmet"]
        };
        assert_eq!(codes(&checked), expected, "{source}\n{}", checked.report);
    }
}

#[test]
fn a_named_pack_a_tuple_given_on_decides_has_the_keys_of_the_call() {
    // GEN-17c, GEN-32: the call gives each of the types its key, so the keys
    // are known though the types are the caller's.
    let program = |length: &str, given: &str, asked: &str| {
        format!(
            "module m\n\
             const fn named<...Ks>(defaults: tuple<...Ks>, kwargs: ...{{Ks}}) -> bool requires {asked} => true\n\
             const fn f<...Us{{{length}}}>(xs: tuple<...Us>) -> bool => named(xs, {given})\n"
        )
    };
    let two = "size: xs[0], side: xs[1]";
    each_is(&[
        (
            program("1", "side: xs[0]", "\"side\" in arg_keys(Ks)"),
            true,
        ),
        (
            program("1", "side: xs[0]", "!(\"other\" in arg_keys(Ks))"),
            true,
        ),
        (program("1", "side: xs[0]", "!(0 in arg_keys(Ks))"), true),
        (
            program("1", "side: xs[0]", "\"other\" in arg_keys(Ks)"),
            false,
        ),
        (program("1", "side: xs[0]", "0 in arg_keys(Ks)"), false),
        (program("2", two, "\"size\" in arg_keys(Ks)"), true),
        (program("2", two, "\"side\" in arg_keys(Ks)"), true),
        (program("2", two, "!(\"other\" in arg_keys(Ks))"), true),
        (program("2", two, "1 in arg_keys(Ks)"), false),
    ]);
}

#[test]
fn a_length_proves_no_position_where_a_function_may_name_the_entries() {
    // GEN-7c, GEN-17a, GEN-17c: `f` gives the entries of `Ts` its names.
    let program = |pack: &str, asked: &str, stated: &str| {
        format!(
            "module m\n\
             const fn need<...Ts>(rest: tuple<...Ts>, f: const fn(...{{Ts}}) -> i64) -> i64 requires {asked} => 1\n\
             const fn relay<{pack}>(rest: tuple<...Us>, f: const fn(...{{Us}}) -> i64) -> i64 {stated} => need(rest, f)\n"
        )
    };
    let at_least = "...Us{2:*}";
    let named = "\"a\" in arg_keys(Ts)";
    each_is(&[
        (program(at_least, "1 in arg_keys(Ts)", ""), false),
        (program(at_least, named, ""), false),
        (program(at_least, "!(\"a\" in arg_keys(Ts))", ""), false),
        // What the body states of its own keys holds of the pack given on.
        (
            program("...Us", "0 in arg_keys(Ts)", "requires 0 in arg_keys(Us)"),
            true,
        ),
        (
            program("...Us", named, "requires \"a\" in arg_keys(Us)"),
            true,
        ),
        (
            program(
                "...Us",
                "!(0 in arg_keys(Ts))",
                "requires !(0 in arg_keys(Us))",
            ),
            true,
        ),
        (
            program("...Us", named, "requires !(\"a\" in arg_keys(Us))"),
            false,
        ),
        // No name makes a position past the most entries.
        (program("...Us{1:2}", "!(2 in arg_keys(Ts))", ""), true),
    ]);
}

#[test]
fn a_length_is_known_by_a_function_type_and_by_the_keys_stated() {
    // GEN-7c, GEN-10, GEN-17: what gives `Us` a least or a most length.
    let program = |inputs: &str, stated: &str, asked: &str| {
        format!(
            "module m\n\
             const fn need<...Ts>(rest: tuple<...Ts>) -> i64 requires {asked} => 1\n\
             const fn relay<...Us>(rest: tuple<...Us>, {inputs}) -> i64 {stated} => need(rest)\n"
        )
    };
    let reflected = |bounds: &str| format!("f: const fn(...{{Us}}{bounds}) -> i64");
    let named = "named: ...{Us}";
    let (first, second) = ("0 in arg_keys(Ts)", "1 in arg_keys(Ts)");
    let a = "requires \"a\" in arg_keys(Us)";
    let two = "requires \"a\" in arg_keys(Us) && \"b\" in arg_keys(Us)";
    let twice = "requires \"a\" in arg_keys(Us) && \"a\" in arg_keys(Us)";
    each_is(&[
        (program(&reflected("{1:*}"), "", first), true),
        (program(&reflected("{1:*}"), "", second), false),
        (
            program(&reflected("{1:2}"), "", "!(2 in arg_keys(Ts))"),
            true,
        ),
        (program(&reflected(""), "", first), false),
        (program(named, a, first), true),
        (program(named, a, second), false),
        (program(named, two, second), true),
        (program(named, twice, second), false),
        (
            program("n: i64", "requires any T in types(Us) { T == i64 }", first),
            true,
        ),
        (
            program("n: i64", "requires any k in arg_keys(Us) { k == 0 }", first),
            true,
        ),
        (
            program("n: i64", "requires each T in types(Us) { T == i64 }", first),
            false,
        ),
    ]);
}

#[test]
fn a_key_of_another_pack_is_asked_of_a_pack_given_on() {
    // GEN-7c, GEN-17c: the keys of `Ps` are known, and `Ts` is the caller's.
    let program = |given: &str, stated: &str| {
        format!(
            "module m\n\
             const fn need<...Ps, ...Ts>(ps: tuple<...Ps>, ts: tuple<...Ts>) -> i64 \
             requires each k in arg_keys(Ps) {{ k in arg_keys(Ts) }} => 1\n\
             const fn relay<...Us>(ts: tuple<...Us>) -> i64 {stated} => need({given}, ts)\n"
        )
    };
    let has = "requires 1 in arg_keys(Us)";
    each_is(&[
        (program("(10, 20)", has), true),
        (program("(10,)", has), true),
        (program("(10, 20, 30)", has), false),
        (program("(10,)", ""), false),
        (program("ts", ""), true),
    ]);
}

#[test]
fn stated_keys_pass_on_only_with_the_function_that_names_them() {
    // GEN-7c, GEN-17a, GEN-17c: the function given names the entries of `Ts`,
    // and of two the first, so what the body states of the keys of `Us` holds
    // of `Ts` only where the function that names `Us` is given on.
    let program = |asked: &str, inputs: &str, stated: &str, given: &str| {
        format!(
            "module m\n\
             const fn g(b: i64) -> i64 => b\n\
             const fn need<...Ts>(rest: tuple<...Ts>, f: const fn(...{{Ts}}) -> i64) -> i64 requires {asked} => 1\n\
             const fn relay<...Us>(rest: tuple<...Us>, {inputs}) -> i64 requires {stated} => need(rest, {given})\n"
        )
    };
    let f = "f: const fn(...{Us}) -> i64";
    let two = "f: const fn(...{Us}) -> i64, h: const fn(...{Us}) -> i64";
    let (has, not) = ("\"a\" in arg_keys(Ts)", "!(\"a\" in arg_keys(Ts))");
    let (states, denies) = ("\"a\" in arg_keys(Us)", "!(\"a\" in arg_keys(Us))");
    // GEN-17a, EXPR-7: rebuilding the entire tuple keeps the keys
    // only when the caller passes its naming callback.
    let rebuilt = |given: &str| {
        program(has, two, states, given)
            .replace("relay<...Us>", "relay<...Us{1}>")
            .replace("need(rest,", "need((rest[0],),")
    };
    each_is(&[
        (program(has, f, states, "f"), true),
        (rebuilt("f"), true),
        (rebuilt("h"), false),
        // GEN-17a: stating the types does not replace the callback's keys.
        (
            program(
                has,
                f,
                &format!("{states} && tuple<...Us> == tuple<i64>"),
                "f",
            ),
            true,
        ),
        (program(not, f, denies, "f"), true),
        (program(has, two, states, "f"), true),
        (program(has, two, states, "h"), false),
        (
            program(has, "f: const fn(...{Us}) -> i64, ys: ...{Us}", states, "f"),
            true,
        ),
    ]);
    // GEN-7a.1 (#1776): the types in `rest` are not known, so `g` is not
    // shown to take them, and is refused before its names are asked for.
    for source in [
        program(has, f, states, "g"),
        program(not, f, denies, "g"),
        program(has, "ys: ...{Us}", states, "g"),
    ] {
        let checked = check(&[("m.hgl", &source)]);
        assert_eq!(
            codes(&checked),
            ["type/type.mismatch"],
            "{source}\n{}",
            checked.report
        );
    }
    // A fixed input of the function takes the first entry of its pack.
    let fixed = |receives: &str, gives: &str| {
        format!(
            "module m\n\
             const fn need<...Ts>(rest: tuple<...Ts>, f: const fn({receives}...{{Ts}}) -> i64) -> i64 requires {has} => 1\n\
             const fn relay<...Us>(rest: tuple<...Us>, f: const fn({gives}...{{Us}}) -> i64) -> i64 requires {states} => need(rest, f)\n"
        )
    };
    each_is(&[(fixed("i64, ", "i64, "), true)]);
    let taken = check(&[("m.hgl", &fixed("i64, ", ""))]);
    assert!(taken.rejected, "{}", taken.report);
    // The first function names the pack at a call too.
    let called = |functions: &str| {
        format!(
            "module m\n\
             const fn a(a: i64) -> i64 => a\n\
             const fn b(b: i64) -> i64 => b\n\
             const fn relay<...Us>(rest: tuple<...Us>, {two}) -> i64 requires {states} => 1\n\
             const fn used() -> i64 => relay((1,), {functions})\n"
        )
    };
    each_is(&[(called("a, b"), true), (called("b, a"), false)]);
}

#[test]
fn a_stated_name_and_position_are_counted_once_each() {
    // GEN-17a: `const fn(a: i64, i64)` has the keys `a` and 1, two entries.
    let program = |stated: &str, asked: &str| {
        format!(
            "module m\n\
             const fn need<...Ts>(rest: tuple<...Ts>) -> i64 requires {asked} => 1\n\
             const fn relay<...Us>(rest: tuple<...Us>, f: const fn(...{{Us}}) -> i64) -> i64 requires {stated} => need(rest)\n"
        )
    };
    let (a, one) = ("\"a\" in arg_keys(Us)", "1 in arg_keys(Us)");
    let zero = "0 in arg_keys(Us)";
    let (second, third) = ("1 in arg_keys(Ts)", "2 in arg_keys(Ts)");
    each_is(&[
        (program(&format!("{a} && {one}"), second), true),
        (program(&format!("{a} && {one}"), third), false),
        (program(&format!("{a} && {zero}"), second), true),
        (program(&format!("{a} && {zero} && {one}"), third), true),
        (program(&format!("{one} && {one}"), third), false),
    ]);
}

#[test]
fn a_pack_with_no_entry_has_no_key() {
    // GEN-10, GEN-17c: the function type admits no entry, or none but those
    // that the body states.
    let program = |bounds: &str, stated: &str, asked: &str| {
        format!(
            "module m\n\
             const fn need<...Ts>(rest: tuple<...Ts>, f: const fn(...{{Ts}}) -> i64) -> i64 requires {asked} => 1\n\
             const fn relay<...Us>(rest: tuple<...Us>, f: const fn(...{{Us}}{bounds}) -> i64) -> i64 {stated} => need(rest, f)\n"
        )
    };
    // GEN-7a.1, GEN-10 (#3011): a sibling callback can also establish
    // that the pack has no entries.
    let empty = |asked: &str| {
        program("", "", asked).replace(
            "(...{Us}) -> i64) -> i64  =>",
            "(...{Us}) -> i64, none: const fn(...{Us}{0}) -> i64) -> i64 =>",
        )
    };
    let not = "!(\"a\" in arg_keys(Ts))";
    let b = "requires \"b\" in arg_keys(Us)";
    each_is(&[
        (program("{0}", "", not), true),
        (empty(not), true),
        (empty("!(0 in arg_keys(Ts))"), true),
        (empty("\"a\" in arg_keys(Ts)"), false),
        (program("{0:1}", "", not), false),
        (program("{1}", b, not), true),
        (program("{0:1}", b, not), true),
        (program("{2}", b, not), false),
    ]);
}

/// GEN-7c, GEN-17a/c: deferred requires checks see the callback's
/// name in the specialized pack, and the placeholder position is absent.
#[test]
fn deferred_requirements_use_placed_callback_keys() {
    let source = r#"module m
const fn one_a(a: i64) -> i64 => a
const fn need<R, ...Ts, ...Ps>(
    rest: tuple<...Ts>, f: const fn(...{Ts}) -> i64, g: const fn(i64, i64, ...{Ps}) -> R
) -> i64 requires associative(g) && KEY in arg_keys(Ts) => 1
const fn relay<R, ...Us, ...Ps>(
    rest: tuple<...Us>, f: const fn(...{Us}) -> i64, g: const fn(i64, i64, ...{Ps}) -> R
) -> i64 requires associative(g) && "a" in arg_keys(Us) => need(rest, f, g)
const fn used() -> i64 => relay((1,), one_a, add_<i64>)
"#;
    let accepted = check(&[("m.hgl", &source.replace("KEY", "\"a\""))]);
    assert!(!accepted.rejected, "{}", accepted.report);
    // GEN-7c: even a concrete use that supplies the key cannot prove
    // the call for all the instances of an unconstrained relay.
    let unstated = source.replace(r#" && "a" in arg_keys(Us)"#, "");
    let missing = check(&[("m.hgl", &unstated.replace("KEY", "\"a\""))]);
    assert_eq!(
        codes(&missing),
        ["constraint/requires.unmet"],
        "{}",
        missing.report
    );
    let rejected = check(&[("m.hgl", &source.replace("KEY", "0"))]);
    assert_eq!(
        codes(&rejected),
        ["constraint/requires.unmet"],
        "{}",
        rejected.report
    );
}

/// GEN-8, GEN-18b, TYPE-18.
#[test]
fn a_type_constant_waits_for_the_callback_law() {
    let checked = common::module(
        r#"struct Flagged<const B: bool> { x: i64 }
operator combine(a: i64, b: i64) -> i64 properties<i64> { associative }
impl const fn combine(a: i64, b: i64) -> i64 => a + b
const fn check_type<const law: bool = associative(op), const k: Type>(
    op: const fn(i64, i64) -> i64,
) -> i64
    requires k == type(Flagged<law>(x: 1)) => 1
test concrete_law_in_type_constant {
    assert check_type(combine) == 1
}
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2, GEN-7c, FN-17: only the selected operator tells mapped its result.
#[test]
fn singleton_operands_keep_the_inferred_callback_result() {
    for (declaration, callback) in [
        ("operator describe(x: i64) -> str", "describe"),
        ("operator describe<U>(x: U) -> str", "describe<T>"),
    ] {
        let checked = common::module(&format!(
            r#"{declaration}
impl const fn describe(x: i64) -> str => "integer"
const fn mapped<A, R>(x: A, f: const fn(A) -> R) -> R => f(x)
const fn label<T>(x: T) -> str requires T == i64 {{
    let y = mapped(x, {callback})
    return y
}}
"#
        ));
        assert_eq!(checked.summary(), NONE, "{callback}: {}", checked.report);
    }
}

/// GEN-2, GEN-7c, FN-17, TYPE-11: restore T in the first tuple position
/// while the selected temporal operator supplies str for R in the second.
#[test]
fn singleton_operands_keep_the_inferred_window_element() {
    let checked = common::module(
        r#"operator recent_pair(x: i64) -> rolling_window<tuple<i64, str>, 3>
impl fn recent_pair(x: i64) -> rolling_window<tuple<i64, str>, 3> {
    when { return (x, "integer") }
}
fn mapped<A, R>(x: A, f: fn(A) -> rolling_window<tuple<A, R>, 3>) -> bool => true
fn caller<T>(x: T) -> bool requires T == i64 => mapped(x, recent_pair)
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7c, GEN-18, FN-17.
#[test]
fn singleton_operands_supply_direct_and_packed_laws() {
    let checked = common::module(
        r#"operator plus<T>(a: T, b: T) -> T properties<i64> { associative }
impl const fn plus(a: i64, b: i64) -> i64 => a + b
operator empty_for<T, R>(a: T, b: T) -> list<R> properties<i64> { commutative }
impl const fn empty_for<R>(a: i64, b: i64) -> list<R> => []
const fn twice_by<T>(g: const fn(T, T) -> T, a: T) -> T requires associative(g) => g(a, a)
const fn both<T, R>(g: const fn(T, T) -> list<R>, a: T) -> list<R>
    requires commutative(g) => g(a, a)
operator pass<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
impl const fn pass<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R => f(...args)
const fn direct_bare<T>(a: T) -> T requires T == i64 => twice_by<T>(plus, a)
const fn direct_ref<T>(a: T) -> T requires T == i64 => twice_by<T>(plus<T>, a)
const fn partial_ref<T, R>(a: T) -> list<R> requires T == i64 =>
    pass(both<T, R>, empty_for<T, R>, a)
const fn symmetric_pack<T>(a: T) -> T requires i64 == T =>
    pass(twice_by<T>, plus, a)
const fn grouped_pack<T>(a: T) -> T requires (T) == i64 => pass(twice_by<T>, plus, a)
const fn linked_pack<T, U>(a: T) -> T requires T == U && U == i64 => pass(twice_by<T>, plus, a)
const fn linked_direct<T, U, V>(a: T) -> T requires V in {i64} && V == U && (T) == U =>
    twice_by<T>(plus<T>, a)
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-8b, GEN-7c: a named pack takes no written argument, so the first one
/// a call writes is the next parameter's.
#[test]
fn a_written_argument_passes_over_a_named_pack_where_a_pack_is_given_on() {
    let law = "const fn need<...As, const law: bool = associative(f)>(\
               f: const fn(i64, i64) -> i64, args: ...{As}) -> bool => law\n\
               const fn relay<...As>(f: const fn(i64, i64) -> i64, args: ...{As}) -> bool => ";
    let bound = "const fn need<A, ...Ks, T>(kwargs: ...{Ks}) -> i64 \
                 requires A == str && T == i64 => 0\n\
                 const fn relay<...Ks>(kwargs: ...{Ks}) -> i64 => ";
    for (declared, call, code) in [
        (law, "need<true>(f, ...args)", None),
        (
            law,
            "need(f, ...args)",
            Some("type/generic.unresolved GEN-8"),
        ),
        (bound, "need<str, i64>(...kwargs)", None),
        (
            bound,
            "need<str, str>(...kwargs)",
            Some("constraint/requires.unmet GEN-3"),
        ),
        (
            bound,
            "need<i64, i64>(...kwargs)",
            Some("constraint/requires.unmet GEN-3"),
        ),
    ] {
        let read = check(&[("m.hgl", &format!("module m\n{declared}{call}\n"))]);
        let found = read.summary();
        assert_eq!(found.len(), usize::from(code.is_some()), "{}", read.report);
        assert!(
            (found.iter().zip(code)).all(|(found, code)| found.ends_with(code)),
            "{}",
            read.report
        );
    }
}

/// GEN-7c, GEN-10, FN-19b: an `each` that lets a key off states its bound of
/// the others.
#[test]
fn what_is_stated_of_some_keys_is_known_of_the_entries_left() {
    let text = "each T in types(Ts) { T == str }";
    for (stated, width, holds) in [
        ("k == 0 || Us[k] == str", 2, true),
        ("Us[k] == str || 0 == k", 3, true),
        ("k in {0, 1} || Us[k] == str", 3, false),
        ("k == 0 || k == 2 || Us[k] == str", 2, true),
        ("k == 0 || k == 2 || Us[k] == str", 3, false),
        ("k != 1 || Us[k] == str", 2, true),
        ("k != 1 || Us[k] == str", 3, false),
        ("k == 0 || Us[k] == i64", 2, false),
        ("k == 1 || Us[k] == str", 2, false),
        ("k == 0 || Us[k] in {str} && Us[k] == str", 2, true),
        ("k == 0 || k != 5 && Us[k] == str", 2, true),
        ("(k == 0 || Us[k] == str) && k != 5", 2, true),
        ("k == 0 && Us[k] == i64 || k == 1 && Us[k] == str", 2, true),
        ("k == 0 || Us[k] in {str, i64} && k != 5", 2, false),
        ("k == 0 || Us[k] == str || k == 1 && Us[k] == i64", 2, false),
        ("k == 0 || Us[0] == i64 || Us[k] == str", 2, false),
    ] {
        let source = format!(
            "module m\nconst fn need<...Ts>(head: i64, rest: ...Ts) -> i64 requires {text} => 1\n\
             const fn relay<...Us{{{width}}}>(xs: ...Us) -> i64 \
             requires each k in arg_keys(Us) {{ {stated} }} => need(...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

/// GEN-10, FN-19b: the width of a pack is known however large it is stated.
#[test]
fn the_entries_left_of_a_wide_pack_are_known() {
    for (asked, widths, given, holds) in [
        ("any k in arg_keys(Ts) { N == k }", "{256}", "...xs", true),
        ("any k in arg_keys(Ts) { N == k }", "{257}", "...xs", true),
        ("255 in arg_keys(Ts)", "{257}", "...xs", true),
        ("256 in arg_keys(Ts)", "{257}", "...xs", false),
        ("513 in arg_keys(Ts)", "{257}", "...xs, ...xs", false),
        ("512 in arg_keys(Ts)", "{257}", "...xs, ...xs", true),
    ] {
        let source = format!(
            "module m\nconst fn need<const N: i64 = 0, ...Ts>(head: i64, rest: ...Ts) -> i64 requires {asked} => 1\n\
             const fn relay<...Us{widths}>(xs: ...Us) -> i64 => need({given})\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

/// GEN-17a, FN-19b: a pack that a function type reads too may have names for
/// keys, so an entry of it is read by its place.
#[test]
fn an_entry_left_of_a_pack_that_a_function_names_is_read_by_place() {
    for (asked, stated, holds) in [
        (
            "each T in types(Ts) { T == str }",
            "each U in types(Us) { U == str }",
            true,
        ),
        (
            "each T in types(Ts) { T == str }",
            "each k in arg_keys(Us) { Us[k] == str }",
            true,
        ),
        (
            "each T in types(Ts) { T == str }",
            "each k in arg_keys(Us) { k == 0 || Us[k] == str }",
            false,
        ),
        (
            "0 in arg_keys(Ts)",
            "each U in types(Us) { U == str }",
            true,
        ),
        (
            "1 in arg_keys(Ts)",
            "each U in types(Us) { U == str }",
            false,
        ),
    ] {
        let source = format!(
            "module m\nconst fn need<H, ...Ts>(head: H, rest: ...Ts) -> bool requires {asked} => true\n\
             const fn relay<...Us{{2}}>(f: const fn(...{{Us}}) -> bool, xs: ...Us) -> bool \
             requires {stated} => need(...xs)\n\
             const fn both(a: str, b: str) -> bool => true\n\
             const fn use_it() -> bool => relay(both, \"x\", \"y\")\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

/// GEN-7c, FN-19b: a pack of a stated number of entries fills the fixed
/// parameters, and the callee's pack has those that are left, from key 0.
#[test]
fn the_entries_a_fixed_parameter_leaves_of_a_pack_are_known() {
    let keyed = "any k in arg_keys(Ts) { N == k }";
    let all = "each T in types(Ts) { T == i64 }";
    let stated = " requires each U in types(Us) { U == i64 }";
    for (asked, width, stated, holds) in [
        (keyed, "2", "", true),
        // `head` takes the one entry.
        (keyed, "1", "", false),
        // How many are left is not stated.
        (keyed, "1:3", "", false),
        ("0 in arg_keys(Ts)", "2", "", true),
        ("1 in arg_keys(Ts)", "2", "", false),
        ("1 in arg_keys(Ts)", "3", "", true),
        ("!(1 in arg_keys(Ts))", "2", "", true),
        (all, "1", "", true),
        (all, "2", stated, true),
        (all, "2", "", false),
    ] {
        let source = format!(
            "module m\nconst fn need<const N: i64 = 0, ...Ts>(head: i64, rest: ...Ts) -> i64 requires {asked} => 1\n\
             const fn relay<...Us{{{width}}}>(xs: ...Us) -> i64{stated} => need(...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
    // Several packs given on are one, in the order written.
    for (key, holds) in [(1, true), (2, false)] {
        let source = format!(
            "module m\nconst fn need<...Ts>(head: i64, rest: ...Ts) -> i64 requires {key} in arg_keys(Ts) => 1\n\
             const fn relay<...Us{{1}}>(xs: ...Us) -> i64 => need(...xs, ...xs, ...xs)\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
    // No entry under a position is one of the named pack.
    for (call, holds) in [("need(...xs, a: 1)", true), ("need(...xs, b: 1)", false)] {
        let source = format!(
            "module m\nconst fn need<...Ts, ...Ks>(head: i64, rest: ...Ts, kw: ...{{Ks}}) -> i64 requires \"a\" in arg_keys(Ks) => 1\n\
             const fn relay<...Us{{1:3}}>(xs: ...Us) -> i64 => {call}\n"
        );
        let read = check(&[("m.hgl", &source)]);
        assert_eq!(!read.rejected, holds, "{source}: {}", read.report);
    }
}

/// GEN-18b, GEN-7c, GEN-15: two negations preserve the caller's law.
#[test]
fn a_twice_negated_law_can_be_forwarded() {
    let checked = common::module(concat!(
        "const fn need(f: const fn(i64, i64) -> i64) -> i64\n",
        "    requires associative(f) => f(1, 2)\n",
        "const fn relay(f: const fn(i64, i64) -> i64) -> i64\n",
        "    requires !(!associative(f)) => need(f)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-9a.3, GEN-13c.2: compare the converted constants, including the sign of zero.
#[test]
fn property_domains_use_constant_identity() {
    let checked = common::module(concat!(
        "struct Scaled<const k: f64> { value: f64 }\n",
        "operator scaled_join<T>(a: T, b: T) -> T\n",
        "    properties<Scaled<1>, Scaled<1.0>> { associative }\n",
        "    properties<Scaled<-0.0>, Scaled<0.0>> { commutative }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:27 operator/property.duplicate GEN-9"],
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[0].primary, "Scaled<1.0>");
}

/// GEN-6f.3, GEN-10b.1: an `any` binds no option of a candidate that has a
/// default. It tests the default, and a value that the call gives.
#[test]
fn an_any_tests_the_default_of_a_candidates_option() {
    let program = |candidate: &str, call: &str| {
        common::module(&format!(
            "operator held<...Ts>(items: ...Ts) -> str\n\
             impl const fn held{candidate} => \"held\"\n\
             const fn f(two: list<i64, 2>, three: list<i64, 3>, names: list<str>) -> str => {call}\n"
        ))
    };
    let equality = "<const n: i64 = 3, ...Ts>(items: ...Ts) -> str requires any T in types(Ts) { T == list<i64, n> }";
    let membership = "<const n: i64 = 3, ...Ts>(items: ...Ts) -> str requires any T in types(Ts) { T in {list<i64, n>, list<f64, n>} }";
    let key =
        "<const n: i64 = 3, ...Ts>(items: ...Ts) -> str requires any k in arg_keys(Ts) { n == k }";
    // The same `any` still binds K, which has no default.
    let beside = "<K, const n: i64 = 3, ...Ts>(items: ...Ts) -> str requires any T in types(Ts) { T == list<K> } && any U in types(Ts) { U == list<i64, n> }";
    // The default of `n` is what `m` takes, and no `any` binds `m` either.
    let linked = "<const m: i64 = 3, const n: i64 = m, ...Ts>(items: ...Ts) -> str requires any T in types(Ts) { T == list<i64, n> }";
    // With no default the `any` binds it.
    let open = "<const n: i64, ...Ts>(items: ...Ts) -> str requires any T in types(Ts) { T == list<i64, n> }";
    for (candidate, call, admitted) in [
        (equality, "held(two)", false),
        (equality, "held(three)", true),
        (equality, "held(two, three)", true),
        (equality, "held{n: 2}(two)", true),
        (equality, "held{n: 2}(three)", false),
        (membership, "held(two)", false),
        (membership, "held(three)", true),
        (membership, "held{n: 2}(two)", true),
        (key, "held(two)", false),
        (key, "held{n: 0}(two)", true),
        (beside, "held(names, two)", false),
        (beside, "held(names, three)", true),
        (beside, "held{n: 2}(names, two)", true),
        (linked, "held(two)", false),
        (linked, "held(three)", true),
        (linked, "held{m: 2}(two)", true),
        (open, "held(two)", true),
    ] {
        let checked = program(candidate, call);
        let wanted: &[&str] = if admitted {
            &[]
        } else {
            &["operator/operator.no_candidate"]
        };
        let found: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(found, wanted, "{candidate}\n{call}\n{}", checked.report);
    }
}

/// GEN-10b.1, GEN-2d.2: a generic value parameter that the operator declares is
/// no option, and neither is a function's: an `any` binds it before its default.
#[test]
fn an_any_binds_a_parameter_that_is_no_option_before_its_default() {
    let checked = common::module(concat!(
        "operator sized<const n: i64 = 3, ...Ts>(items: ...Ts) -> i64\n",
        "impl const fn sized<const n: i64 = 3, ...Ts>(items: ...Ts) -> i64\n",
        "    requires any T in types(Ts) { T == list<i64, n> } => n\n",
        "const fn plain<const n: i64 = 3, ...Ts>(items: ...Ts) -> i64\n",
        "    requires any T in types(Ts) { T == list<i64, n> } => n\n",
        "const fn f(two: list<i64, 2>) -> i64 => sized(two) + plain(two)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// EXPR-5: where two types print the same, a note says what differs: the
/// declarations of one name, also inside a constant argument (TYPE-18).
#[test]
fn a_mismatch_of_types_that_print_the_same_says_what_differs() {
    let library = "module lib\n\
        export struct Price { v: i64 }\n\
        export enum Mode { fast, slow }\n\
        export struct Tag<const K: Type> { v: i64 }\n\
        export struct Held<const K: any> { v: i64 }\n\
        export const fn worth(given: Price) -> i64 => given.v\n\
        export const fn tagged(given: Tag<type(Price(v: 1))>) -> i64 => given.v\n\
        export const fn listed(given: Tag<type([Price(v: 1)])>) -> i64 => given.v\n\
        export const fn moded(given: Held<Mode.fast>) -> i64 => given.v\n";
    for (given, callee, name) in [
        ("Price", "worth", "Price"),
        ("lib::Tag<type(Price(v: 1))>", "tagged", "Price"),
        ("lib::Tag<type([Price(v: 1)])>", "listed", "Price"),
        ("lib::Held<Mode.fast>", "moded", "Mode"),
    ] {
        let text = format!(
            "module m\n\
             use lib as lib\n\
             struct Price {{ v: i64 }}\n\
             enum Mode {{ fast, slow }}\n\
             const fn f(given: {given}) -> i64 => lib::{callee}(given)\n"
        );
        let checked = check(&[("lib.hgl", library), ("m.hgl", &text)]);
        let [finding] = &checked.findings[..] else {
            panic!("one finding for {given}: {}", checked.report);
        };
        assert_eq!(finding.code, "type/type.mismatch", "{}", checked.report);
        let note =
            format!("`{name}` is `m::{name}` in the first type and `lib::{name}` in the second");
        assert!(finding.notes.contains(&note), "{}", checked.report);
    }
}

/// EXPR-5: the same for a size that has no known value. TST-1: the size in the
/// module's type is 2, and the call is to be accepted, which is left: no size
/// that a program's `getitem_` gives is worked out, in a test or outside (#5758).
#[test]
fn a_mismatch_over_a_size_of_no_known_value_says_so() {
    let checked = common::module(concat!(
        "struct Mark<T> { at: T }\n",
        "impl const fn getitem_<T>(container: Mark<T>, key: i64) -> i64 => 2\n",
        "const TOP: Mark<i64> = Mark(at: 7)\n",
        "const fn first(values: list<f64, TOP[0]>) -> f64 => values[0]\n",
        "test own_candidate {\n",
        "    impl const fn getitem_(container: Mark<i64>, key: i64) -> i64 => 1\n",
        "    assert first([1.0, 2.0]) == 1.0\n",
        "}\n",
    ));
    let [finding] = &checked.findings[..] else {
        panic!("one finding: {}", checked.report);
    };
    assert_eq!(
        finding.message,
        "this is `list<f64, TOP[0]>`, and the parameter `values` is `list<f64, TOP[0]>`"
    );
    let note =
        "the value of `TOP[0]` is not known here, so the two types are not known to be the same";
    assert!(
        finding.notes.iter().any(|own| own == note),
        "{}",
        checked.report
    );
}
