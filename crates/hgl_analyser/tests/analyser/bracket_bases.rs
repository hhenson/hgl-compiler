//! EXPR-7 bracket reads with known base types.

use crate::common;

use common::{check, module};

/// EXPR-7 admits an element of a list, a tuple or a `str` and a dictionary
/// value. The base of each other read below is known where the body is
/// checked. An element of a `str` is a `str`, and no `i64` (EXPR-5). A struct
/// is a program's own type, which only a candidate reads (GEN-19).
#[test]
fn known_noncollections_reject_bracket_reads() {
    let checked = module(concat!(
        "struct Point { x: i64 }\n",
        "const fn on_bool(value: bool) -> i64 => value[0]\n",
        "const fn on_int(value: i64) -> i64 => value[0]\n",
        "const fn on_float(value: f64) -> i64 => value[0]\n",
        "const fn on_text(value: str) -> i64 => value[0]\n",
        "const fn on_struct(value: Point) -> i64 => value[0]\n",
        "const fn on_set(value: set<i64>) -> i64 => value[0]\n",
        "fn on_input(value: bool) -> i64 { when { return value[0] } }\n",
        "const fn on_list(value: list<i64>) -> i64 => value[0]\n",
        "const fn on_tuple(value: tuple<i64, str>) -> i64 => value[0]\n",
        "const fn on_dict(value: dict<str, i64>) -> i64 => value[\"key\"]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:41 type/type.mismatch EXPR-7",
            "m.hgl:4:39 type/type.mismatch EXPR-7",
            "m.hgl:5:41 type/type.mismatch EXPR-7",
            "m.hgl:6:40 type/type.mismatch EXPR-5",
            "m.hgl:7:44 operator/operator.no_candidate GEN-19",
            "m.hgl:8:44 type/type.mismatch EXPR-7",
            "m.hgl:9:49 type/type.mismatch EXPR-7",
        ]
    );
}

/// GEN-7b, GEN-19, EXPR-7: `value[0]` is a call of `getitem_`, so a bracket on
/// a type parameter that nothing bounds rejects where it is declared (#677).
/// A call neither excuses it nor is needed, and adds no report.
#[test]
fn a_bracket_on_a_bare_type_parameter_rejects_where_it_is_declared() {
    let declared = concat!(
        "const fn direct<T>(value: T) -> i64 => value[0]\n",
        "const fn nullable<T>(value: T?) -> i64 => value[0]\n",
        "const fn captured<T>(value: T) -> i64 => (fn(i: i64) => value[i])(0)\n",
        "const fn written<T>(value: T) -> i64 {\n",
        "    var kept = value\n",
        "    kept[0] = 1\n",
        "    return 1\n",
        "}\n",
        "fn graph<T>(value: T) -> i64 => value[0]\n",
        "fn node<T>(value: T) -> i64 { when { return value[0] } }\n",
        "const fn structs<T>(value: T) -> i64 requires T in struct => value[0]\n",
        "const fn one_lacks_it<T>(value: T) -> i64 requires T in {list<i64>, bool} => value[0]\n",
        "const fn one_key<T>(value: T) -> i64 requires T in {list<i64>, dict<str, i64>} => value[0]\n",
        "const fn either<T>(value: T) -> i64 requires T in {list<i64>} || T in struct => value[0]\n",
        "const fn other_key<T>(value: T) -> i64 requires getitem_(T, str) -> i64 => value[0]\n",
    );
    let calls = "test calls {\n    direct([1])\n    direct(true)\n}\n";
    for source in [declared.to_string(), format!("{declared}{calls}")] {
        let checked = module(&source);
        let rejected = |line: usize, column: usize| {
            format!("m.hgl:{line}:{column} operator/operator.no_candidate GEN-7, GEN-19")
        };
        assert_eq!(
            checked.summary(),
            [
                rejected(2, 40),
                rejected(3, 43),
                rejected(4, 57),
                "m.hgl:7:5 operator/operator.no_candidate GEN-7, GEN-20".to_string(),
                rejected(10, 33),
                rejected(11, 45),
                rejected(12, 62),
                rejected(13, 78),
                rejected(14, 83),
                rejected(15, 81),
                rejected(16, 76),
            ],
            "{}",
            checked.report
        );
    }
}

/// GEN-3, GEN-7b, GEN-16: a bracket is admitted where each type that the
/// `requires` leaves has it, and where a named requirement states its call.
#[test]
fn a_bracket_is_admitted_where_each_type_left_has_it() {
    let checked = module(concat!(
        "const fn listed<T>(value: T) -> i64 requires T in {list<i64>, tuple<i64, str>} => value[0]\n",
        "const fn equal<T>(value: T) -> i64 requires T == list<i64> => value[0]\n",
        "const fn of_another<T, U>(value: T, like: U) -> U requires T == list<U> => value[0]\n",
        "const fn joined<T, U>(value: T, like: U) -> i64 requires T == U && U in {list<i64>, list<i64, 2>} => value[0]\n",
        "const fn ruled_out<T>(value: T) -> i64 requires T in {list<i64>, bool} && T != bool => value[0]\n",
        "const fn either<T>(value: T) -> i64 requires T in {list<i64>} || T == tuple<i64> => value[0]\n",
        "const fn stated<T>(value: T) -> i64 requires getitem_(T, i64) -> i64 => value[0]\n",
        "test calls {\n",
        "    assert listed([7]) == 7\n",
        "    assert listed((8, \"x\")) == 8\n",
        "    assert equal([7]) == 7\n",
        "    assert of_another([7], 1) == 7\n",
        "    assert ruled_out([7]) == 7\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// GEN-7b, GEN-3b: a type that a condition says is a wrapper of itself, or of
/// a parameter whose own condition leads back to it, tells nothing of what it
/// has. The declaration rejects with no call of it. The types of another
/// parameter are followed.
#[test]
fn a_type_bound_to_its_own_wrapper_makes_no_part_known() {
    let checked = module(concat!(
        "struct Plain { name: str }\n",
        "const fn own<T>(value: T) -> i64 requires T == T? => value[0]\n",
        "const fn named<T>(value: T) -> str requires T == T? => value.name\n",
        "const fn mutual<T, U>(value: T, like: U) -> i64 requires T == U? && U == T? => value[0]\n",
        "const fn known<T, U>(value: T, like: U) -> i64 requires T == U? && U in {list<i64>} => value[0]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:54 operator/operator.no_candidate GEN-7, GEN-19",
            "m.hgl:4:62 operator/operator.no_candidate GEN-7, GEN-19",
            "m.hgl:5:80 operator/operator.no_candidate GEN-7, GEN-19",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3b.5, GEN-7b.2, GEN-19: denying both exclusions lists two receivers.
/// A missing member rejects only if its receiver survives the whole requirement.
#[test]
fn a_member_must_exist_on_both_remaining_types() {
    let checked = module(concat!(
        "struct Depot { code: str }\n",
        "struct Port { code: str }\n",
        "struct Other { size: i64 }\n",
        "const fn route<T>(x: T) -> str requires !(T != Depot && T != Port) => x.code\n",
        "const fn bad<T>(x: T) -> str requires !(T != Depot && T != Other) => x.code\n",
        "const fn depot<T>(x: T) -> str requires !(T != Depot && T != Other) && T != Other => x.code\n",
        "const fn port<T>(x: T) -> str requires T != Other && !(T != Other && T != Port) => x.code\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert!(
        checked.findings[0].at.starts_with("m.hgl:6:"),
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
}

/// GEN-19: a struct category cannot hide a missing field on a type
/// established by a denied inequality, directly or through U.
#[test]
fn a_struct_bound_does_not_hide_a_missing_member() {
    for bound in ["!(T != Other)", "T == U && !(U != Other)"] {
        let checked = module(&format!(
            "struct Other {{ size: i64 }}\n\
             const fn read<T, U>(x: T, other: U) -> str requires T in struct && {bound} => x.code\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{bound}: {}", checked.report);
        assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
    }
}

/// GEN-7b.2, GEN-16: each side can establish the read in a different way.
#[test]
fn a_named_getter_can_cover_the_other_alternative() {
    let checked = module(concat!(
        "const fn direct<T>(x: T) -> i64 requires !(T != list<i64>) || getitem_(T, i64) -> i64 => x[0]\n",
        "const fn linked<T, U>(x: T, other: U) -> i64 requires (T == U && !(U != list<i64>)) || getitem_(T, i64) -> i64 => x[0]\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-10, GEN-19: the quantified subject names the element under either
/// spelling of the equality.
#[test]
fn a_denied_inequality_can_establish_a_pack_elements_brackets() {
    for bound in ["A == list<i64>", "!(A != list<i64>)"] {
        let checked = module(&format!(
            "const fn first<...As{{1:*}}>(xs: tuple<...As>) -> i64 requires each A in types(As) {{ {bound} }} => xs[0][0]\n"
        ));
        assert!(checked.findings.is_empty(), "{bound}: {}", checked.report);
    }
}

/// GEN-7b, condition 2: each side of `||` is asked in turn, so many sides that
/// each hold for several reasons are read in the time of their number.
#[test]
fn many_alternatives_are_read_one_by_one() {
    let sides = |side: &str| vec![side; 25].join(" || ");
    let checked = module(&format!(
        "struct Plain {{ name: str }}\nstruct Other {{ size: i64 }}\n\
         const fn read<T>(value: T) -> str requires {} => value.name\n\
         const fn lacks<T>(value: T) -> str requires {} => value.name\n\
         const fn open<T>(value: T) -> str requires {} => value.name\n",
        sides("(T == Plain && T is Plain)"),
        sides("(T in struct && T in {Other})"),
        sides("(T in struct && T in struct)"),
    ));
    let summary = checked.summary();
    assert_eq!(summary.len(), 1, "{}", checked.report);
    assert!(
        summary[0].starts_with("m.hgl:5:")
            && summary[0].ends_with("operator/operator.no_candidate GEN-7, GEN-19"),
        "{}",
        checked.report
    );
}

/// GEN-7b.2, GEN-19: dropping alternatives at the expansion limit must
/// not hide Other behind the general struct bound. Check both a product
/// of 128 and 64 arms and a nested disjunction of 4096 arms plus one.
#[test]
fn incomplete_alternatives_cannot_hide_a_missing_member() {
    let structs = ["(T in struct || T in struct)"; 7].join(" && ");
    let choices = ["(T == Depot || T == Other)"; 6].join(" && ");
    let nested = format!("T in struct && (({choices} && {choices}) || T == Depot)");
    // GEN-7b.2: the outer equalities still fix T. With choices on U
    // alone, the direct check of T sees only the struct bound.
    let linked = "T == U && !(U != Other)";
    let through_u = nested.replace("T == ", "U == ");
    for (inputs, condition) in [
        ("<T>(x: T)", format!("({structs}) && ({choices})")),
        ("<T>(x: T)", nested.clone()),
        ("<T, U>(x: T, other: U)", format!("{linked} && {nested}")),
        ("<T, U>(x: T, other: U)", format!("{linked} && {through_u}")),
    ] {
        let checked = module(&format!(
            "struct Depot {{ code: str }}\n\
             struct Other {{ size: i64 }}\n\
             const fn read{inputs} -> str requires {condition} => x.code\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{condition}: {}", checked.report);
        assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
        assert_eq!(checked.findings[0].rule, "GEN-7, GEN-19");
    }
}

/// GEN-7b, GEN-19: the key of an element is read once for each type that the
/// element is tried as, however deep keys nest. A second reading of a key by
/// each level would take 2^30 readings here, and the test would not end.
#[test]
fn nested_keys_are_read_in_the_time_of_their_number() {
    let nested = (0..30).fold("0".to_string(), |key, _| format!("v[{key}]"));
    let in_tuples = (0..30).fold("(0, 1)".to_string(), |key, _| format!("(v[{key}], 1)"));
    let checked = module(&format!(
        "const fn stated<T>(v: T) -> i64 requires getitem_(T, i64) -> i64 => {nested}\n\
         const fn listed<T>(v: T) -> i64 requires T in {{list<i64>, dict<i64, i64>}} => {nested}\n\
         const fn keyed<T>(v: T) -> i64 requires T in {{dict<tuple<i64, i64>, i64>}} => v[{in_tuples}]\n"
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// GEN-7b: a type that several conditions lead to is asked for once, also
/// where the answer is that it lacks the part. Each link is stated twice, so
/// asking again for each would take 2^25 trials, and the test would not end.
/// In the last two the chain leads back to its start.
#[test]
fn a_chain_of_wrapped_types_is_followed_once() {
    let links = 25;
    let generics = (0..=links).map(|link| format!("T{link}"));
    let generics = generics.collect::<Vec<_>>().join(", ");
    let likes = (1..=links).map(|link| format!(", like{link}: T{link}"));
    let likes: String = likes.collect();
    let chain = (0..links)
        .map(|link| {
            let next = link + 1;
            format!("(T{link} == T{next}? && T{link} == T{next}?)")
        })
        .collect::<Vec<_>>()
        .join(" && ");
    let read = |name: &str, last: &str, result: &str, part: &str| {
        format!(
            "const fn {name}<{generics}>(v: T0{likes}) -> {result} requires {chain} && T{links} == {last} => v{part}\n"
        )
    };
    let bodies = [
        read("element", "bool", "i64", "[0]"),
        read("member", "bool", "str", ".name"),
        read("element_back", "T0?", "i64", "[0]"),
        read("member_back", "T0?", "str", ".name"),
    ];
    let checked = module(&bodies.concat());
    let expected: Vec<String> = (bodies.iter().zip(2..))
        .map(|(body, line)| {
            // A bracket reports at its base, and a member at its name.
            let name = body.find("=> v.").map(|at| at + 6);
            let column = name.or(body.find("=> v[").map(|at| at + 4)).unwrap();
            format!("m.hgl:{line}:{column} operator/operator.no_candidate GEN-7, GEN-19")
        })
        .collect();
    assert_eq!(checked.summary(), expected, "{}", checked.report);
}

/// GEN-7b, GEN-20b: each link wraps the next type in two ways, so the chain
/// gives 2^20 types that only read their elements. They are not listed one by
/// one, or the test would not end. The open `V` leaves the types unsettled.
#[test]
fn a_chain_of_distinct_wrappers_of_a_read_only_type_is_not_listed_whole() {
    let links = 20;
    let generics: String = (0..=links).map(|link| format!("T{link}, ")).collect();
    let likes: String = (1..=links)
        .map(|link| format!(", like{link}: T{link}"))
        .collect();
    let chain: String = (0..links)
        .map(|link| {
            let next = link + 1;
            format!("T{link} in {{result<T{next}, error>, result<T{next}?, error>, V}} && ")
        })
        .collect();
    let checked = module(&format!(
        "const fn chained<{generics}V>(v: T0{likes}, other: V) -> i64 requires {chain}T{links} == bytes {{ var kept = v\n    kept[0] += 1\n    return 1 }}\n"
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:5 operator/operator.no_candidate GEN-7, GEN-20"],
        "{}",
        checked.report
    );
}

/// GEN-7b, condition 4: the result that a named requirement states is the type
/// of the read, and one that writes none says nothing of it. Two that write
/// different results say nothing either (condition 7).
#[test]
fn a_stated_part_has_the_result_that_the_requirement_writes() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "impl const fn getattr_(value: Side, const name: str) -> str => name\n",
        "const fn flag<T>(v: T) -> i64 requires getitem_(T, i64) -> bool => v[0] + 1\n",
        "const fn label<T>(v: T) -> i64 requires getattr_(T, str) -> bool => v.name + 1\n",
        "const fn count<T>(v: T) -> i64 requires getitem_(T, i64) -> i64 => v[0] + 1\n",
        "const fn text<T>(v: T) -> str requires getattr_(T, str) -> str => v.name + \"x\"\n",
        "const fn silent<T>(v: T) -> i64 requires getitem_(T, i64) => v[0] + 1\n",
        "const fn two<T>(v: T) -> i64 requires getitem_(T, i64) -> i64 && getitem_(T, i64) -> bool => v[0] + 1\n",
        "test calls {\n",
        "    assert text(Side.buy) == \"namex\"\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:73 operator/operator.no_candidate OPS-1",
            "m.hgl:5:76 operator/operator.no_candidate OPS-1",
        ],
        "{}",
        checked.report
    );
}

/// GEN-19c, GEN-20a, GEN-20e: an assignment to a part calls the setter alone,
/// with the value that it gives. The part that holds the place is read, and so
/// is the place of a compound assignment. A part that is only read takes
/// neither (GEN-20b).
#[test]
fn an_assigned_part_asks_for_the_setter() {
    let body = |name: &str, bound: &str, change: &str| {
        format!(
            "const fn {name}<T>(value: T) -> i64{bound} {{ var kept = value\n    {change}\n    return 1 }}\n"
        )
    };
    // The other types that `T` may be are open, or come from `U`.
    let open = |name: &str, bound: &str| {
        format!(
            "const fn {name}<T, U, V>(value: T, like: U, other: V) -> i64 requires {bound} && getitem_(T, i64) -> i64 {{ var kept = value\n    kept[0] += 1\n    return 1 }}\n"
        )
    };
    // An entry of a pack, whose types an `each` over the pack lists.
    let entry = |name: &str, bound: &str, beside: &str| {
        format!(
            "const fn {name}<U, ...As{{1:*}}>(like: U, xs: tuple<...As>) -> i64 requires each A in types(As) {{ {bound} && getitem_(A, i64) -> i64 }}{beside} {{ var kept = xs[0]\n    kept[0] += 1\n    return 1 }}\n"
        )
    };
    // 89 ways lead from `U0` to the one type `bytes`, more than are listed.
    let ways = |name: &str, bound: &str| {
        let generics: String = (0..=10).map(|at| format!("U{at}, ")).collect();
        let likes: String = (0..=10).map(|at| format!("like{at}: U{at}, ")).collect();
        let links: String = (0..9)
            .map(|at| format!("U{at} in {{U{}, U{}, V}} && ", at + 1, at + 2))
            .collect();
        format!(
            "const fn {name}<T, {generics}V>(value: T, {likes}other: V) -> i64 requires T in {{U0, V}} && {links}U9 in {{U10, V}} && U10 == bytes{bound} && getitem_(T, i64) -> i64 {{ var kept = value\n    kept[0] += 1\n    return 1 }}\n"
        )
    };
    let bodies = [
        body(
            "read_only",
            " requires getitem_(T, i64) -> i64",
            "kept[0] = 1",
        ),
        body("text", " requires T in {str}", "kept[0] = \"a\""),
        body(
            "member",
            " requires getattr_(T, str) -> str",
            "kept.name = \"a\"",
        ),
        body(
            "listed",
            " requires T in {list<i64>, tuple<i64, str>}",
            "kept[0] = 1",
        ),
        body("field", " requires T in {Plain}", "kept.name = \"a\""),
        body("within", "", "kept[0][1] = 1"),
        body("compound", "", "kept[0] += 1"),
        body("stated", " requires setitem_(T, i64, i64)", "kept[0] = 1"),
        body(
            "other_value",
            " requires setitem_(T, i64, i64)",
            "kept[0] = \"a\"",
        ),
        body(
            "stated_member",
            " requires setattr_(T, str, str)",
            "kept.name = \"a\"",
        ),
        body(
            "other_key",
            " requires setitem_(T, str, i64)",
            "kept[0] = 1",
        ),
        body(
            "neither_value",
            " requires setitem_(T, i64, i64) && setitem_(T, i64, str)",
            "kept[0] = true",
        ),
        body(
            "either_value",
            " requires setitem_(T, i64, i64) && setitem_(T, i64, str)",
            "kept[0] = 1\n    kept[0] = \"a\"",
        ),
        body(
            "literal_value",
            " requires setitem_(T, i64, f64)",
            "kept[0] = 1",
        ),
        body("day", " requires T == date", "kept.month = 2"),
        body("later_day", " requires T == date", "kept.month += 1"),
        body("longer_text", " requires T in {str}", "kept[0] += \"a\""),
        body("native", " requires T in {Symbol}", "kept.text = \"a\""),
        body(
            "of_result",
            " requires T == result<list<i64>, error>",
            "kept[0] = 1",
        ),
        body(
            "read_octet",
            " requires T == bytes && getitem_(T, i64) -> i64",
            "kept[0] += 1",
        ),
        body(
            "read_day",
            " requires getattr_(T, str) -> i64 && T == date",
            "kept.month += 1",
        ),
        body(
            "set_text",
            " requires T in {list<str>, str} && setitem_(T, i64, str)",
            "kept[0] = \"a\"",
        ),
        body(
            "ruled_out",
            " requires T in {list<i64>, bytes} && T != bytes && getitem_(T, i64) -> i64",
            "kept[0] += 1",
        ),
        open("wrapped", "T == U? && U == bytes"),
        open("beside_open", "T in {bytes, U}"),
        open("either_open", "(T == bytes || T == U)"),
        open("open_ruled_out", "T in {list<i64>, bytes, U} && T != bytes"),
        open("through_another", "T in {U, V} && U == bytes"),
        open(
            "through_ruled_out",
            "T in {U, V} && U == bytes && T != bytes",
        ),
        entry(
            "entry_ruled_out",
            "A in {list<i64>, bytes, U} && A != bytes",
            "",
        ),
        entry(
            "entry_through",
            "A in {list<i64>, U} && A != bytes",
            " && U == bytes",
        ),
        entry("entry_left", "A in {list<i64>, bytes, U}", ""),
        ways("ways_ruled_out", " && T != bytes"),
        ways("ways_left", ""),
    ]
    .concat();
    let declared = format!(
        "module m\nstruct Plain {{ name: str }}\n{bodies}\
         native type Symbol {{ text: str }}\n"
    );
    // The pinned core has no setter identity. Supply them in a core part.
    let identities = "module core part test_part_writes\n\
                      export operator setitem_<C, K, V>(container: C, key: K, value: V)\n\
                      export operator setattr_<S, V>(value: S, const name: str, given: V)\n";
    let summary = |source: &str| {
        let mut files = vec![("m.hgl", source), ("test_part_writes.hgl", identities)];
        files.extend(hgl_analyser::CORE_FILES);
        let checked = common::check(&files);
        (checked.summary(), checked.report)
    };
    let (reports, report) = summary(&declared);
    assert_eq!(
        reports,
        [
            "m.hgl:4:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:7:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:10:10 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:19:5 operator/operator.no_candidate GEN-7, GEN-19",
            "m.hgl:22:5 operator/operator.no_candidate GEN-7, GEN-19",
            "m.hgl:28:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:34:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:37:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:47:10 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:50:10 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:53:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:56:10 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:59:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:62:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:65:10 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:68:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:74:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:77:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:80:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:86:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:98:5 operator/operator.no_candidate GEN-7, GEN-20",
            "m.hgl:104:5 operator/operator.no_candidate GEN-7, GEN-20",
        ],
        "{report}"
    );
    // A candidate that only sets takes every type, and answers no read.
    let setter = "module m\n\
                  impl const fn setitem_<C>(var container: C, key: i64, value: i64) {}\n";
    let written = body("written", "", "kept[0] = 1");
    let (reports, report) = summary(&format!("{setter}{written}"));
    assert_eq!(reports, Vec::<String>::new(), "{report}");
    let read = "const fn read<T>(value: T) -> i64 => value[0]\n";
    let (reports, report) = summary(&format!("{setter}{read}"));
    assert_eq!(
        reports,
        ["m.hgl:3:38 operator/operator.no_candidate GEN-7, GEN-19"],
        "{report}"
    );
}

/// GEN-7b, condition 2, GEN-19: a candidate that takes every type makes the
/// read known, as it does the call written out. One for another type does not.
#[test]
fn a_part_read_is_admitted_where_a_candidate_takes_every_type() {
    let source = |container: &str, value: &str| {
        module(&format!(
            "enum Side {{ buy, sell }}\n\
             struct Track {{ size: i64 }}\n\
             impl const fn getitem_{container}, key: i64) -> i64 => 0\n\
             impl const fn getattr_{value}, const name: str) -> i64 => 0\n\
             const fn second<C>(xs: C) -> i64 => xs[1]\n\
             const fn named<C>(xs: C) -> i64 => xs.size\n\
             test calls {{\n    assert second([4, 5]) == 5\n    assert named(Side.buy) == 0\n}}\n"
        ))
    };
    let every = source("<C>(container: C", "<C>(value: C");
    assert_eq!(every.summary(), Vec::<String>::new(), "{}", every.report);
    let other = source("(container: Track", "(value: Side");
    assert_eq!(
        other.summary(),
        [
            "m.hgl:6:37 operator/operator.no_candidate GEN-7, GEN-19",
            "m.hgl:7:39 operator/operator.no_candidate GEN-7, GEN-19",
        ],
        "{}",
        other.report
    );
}

/// GEN-7p, condition 3, ERR-9 (#5549, #5809): one call leads through two
/// wrappers to two instances with the same fault, or to one instance. It is
/// reported once, naming both routes.
#[test]
fn a_graph_fault_reached_by_two_routes_names_both() {
    for (given, sinks) in [
        (
            "str",
            &[("sink<list<bool>, i64>", 1), ("sink<list<bool>, str>", 1)][..],
        ),
        ("i64", &[("sink<list<bool>, i64>", 2)][..]),
    ] {
        let checked = module(&format!(
            "operator build<T>() -> T\n\
             impl const fn build<T>() -> list<bool> requires T == list<bool> => [false]\n\
             fn sink<T, U>(i: i64) -> i64 requires T == list<bool> => build<T>()[i]\n\
             fn left<T>(i: i64) -> i64 requires T == list<bool> => sink<T, i64>(i)\n\
             fn right<T>(i: i64) -> i64 requires T == list<bool> => sink<T, {given}>(i)\n\
             fn both<T>(i: i64) -> i64 requires T == list<bool> => left<T>(i) + right<T>(i)\n\
             fn probe(i: i64) -> i64 => both<list<bool>>(i)\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:8:28 type/type.mismatch EXPR-5"],
            "{}",
            checked.report
        );
        let wrappers = ["both", "left", "right"].map(|name| (format!("{name}<list<bool>>"), 1));
        let sinks = sinks.iter().map(|&(sink, calls)| (sink.to_owned(), calls));
        for (instance, calls) in wrappers.into_iter().chain(sinks) {
            let named = format!("this call makes the instance `{instance}`");
            assert_eq!(
                checked.report.matches(&named).count(),
                calls,
                "{instance}: {}",
                checked.report
            );
        }
    }
}

/// CTRL-6, GEN-7e, GEN-10, GEN-19 (#5809): a call whose own arguments are
/// settled is checked where the body is declared, whatever else in the body
/// waits for an instance. It is told once where an instance is made too.
#[test]
fn a_bracket_hides_no_settled_call_of_its_body() {
    let pick = "const fn pick<const K: i64, ...Ts>(x: i64, t: tuple<...Ts>) -> i64 {\n\
                switch x {\ncase K: return 1\ncase 0: return 2\ndefault: return 3\n}\n}\n\
                const fn count<...Vs>(vs: ...Vs) -> i64 => 0\n";
    let sized = "const fn outer<const N: i64>(xs: list<i64, N>, x: i64) -> i64";
    let used = "const fn user(xs: list<i64, 2>) -> i64 => outer<2>(xs, 0)\n";
    let open = "const fn outer<T>(xs: T, x: i64) -> i64 requires T in {list<i64>}";
    let forwards = "const fn outer<...Us>(x: i64, us: ...Us) -> i64";
    for (header, body, bad) in [
        (sized, "=> pick<0>(x, (1,)) + 0", "pick<0>(x, (1,))"),
        (sized, "=> pick<0>(x, (1,)) + xs[0]", "pick<0>(x, (1,))"),
        (
            sized,
            "{\nlet first = xs[0]\nreturn pick<0>(x, (1,)) + first\n}",
            "pick<0>(x, (1,))",
        ),
        (
            sized,
            "{\nif x > 0 { return xs[0] }\nreturn pick<0>(x, (1,))\n}",
            "pick<0>(x, (1,))",
        ),
        (
            sized,
            "{\nif x > 0 { return pick<0>(x, (1,)) }\nreturn xs[0]\n}",
            "pick<0>(x, (1,))",
        ),
        (sized, "=> pick<0>(xs[0], (1,))", "pick<0>(xs[0], (1,))"),
        (sized, "=> pick<0>(x, (xs[0],))", "pick<0>(x, (xs[0],))"),
        (open, "=> pick<0>(x, (1,)) + xs[0]", "pick<0>(x, (1,))"),
        (
            forwards,
            "=> pick<0>(x, (1,)) + count(...us)",
            "pick<0>(x, (1,))",
        ),
    ] {
        for user in ["", used] {
            if header != sized && !user.is_empty() {
                continue;
            }
            let rejected = module(&format!("{pick}{header} {body}\n{user}"));
            let found: Vec<_> = (rejected.findings.iter())
                .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
                .collect();
            assert_eq!(
                found,
                [("type/switch.duplicate_label", bad)],
                "{header} {body}: {}",
                rejected.report
            );
            let valid = body.replace("pick<0>", "pick<1>");
            let valid = module(&format!("{pick}{header} {valid}\n{user}"));
            assert!(valid.findings.is_empty(), "{}", valid.report);
        }
    }
}

/// CTRL-6, GEN-7, ERR-9 (#6023): a settled call inside a reread generic body is
/// already an independent root and is not re-walked through its caller, whether
/// the body rereads for formatting or indexing, with or without a type pack.
#[test]
fn a_reread_body_does_not_repeat_a_settled_two_hop_failure() {
    let leaf = "const fn leaf<const K: i64>(x: i64) -> i64 {\n\
                switch x {\ncase K: return 1\ncase 0: return 2\ndefault: return 3\n}\n}\n";
    for (body, bad) in [
        (
            "const fn mid<const K: i64, ...Ts>(x: i64, t: tuple<...Ts>) -> i64 => leaf<K>(x)\n\
             const fn outer<const P: str>(x: i64) -> str => format(P, x) + format(\"{}\", mid<0>(x, (1,)))\n\
             const fn user(x: i64) -> str => outer<\"{}\">(x)\n",
            "mid<0>(x, (1,))",
        ),
        (
            "const fn mid<const K: i64>(x: i64) -> i64 => leaf<K>(x)\n\
             const fn outer<const N: i64>(xs: list<i64, N>, x: i64) -> i64 => xs[0] + mid<0>(x)\n\
             const fn user() -> i64 => outer<2>([1, 2], 0)\n",
            "mid<0>(x)",
        ),
    ] {
        let rejected = module(&format!("{leaf}{body}"));
        let found: Vec<_> = (rejected.findings.iter())
            .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
            .collect();
        assert_eq!(
            found,
            [("type/switch.duplicate_label", bad)],
            "{body}: {}",
            rejected.report
        );
        let valid = module(&format!("{leaf}{}", body.replace("mid<0>", "mid<1>")));
        assert!(valid.findings.is_empty(), "{}", valid.report);
    }
}

/// GEN-7e, GEN-7p, GEN-19: a call given an element of a `T` has its type in
/// each instance, and no instance is made where it is declared. One with no
/// candidate rejects at the call outside, naming both instances (#5549).
#[test]
fn a_call_given_an_element_is_checked_with_the_type_of_the_instance() {
    let source = |last: &str| {
        module(&format!(
            "operator items_of<T, C>(value: T) -> C\n\
             impl const fn items_of<T>(value: T) -> list<i64, 2> => [1, 2]\n\
             impl const fn items_of(value: i64) -> list<i64, 3> => [value, value, value]\n\
             impl const fn items_of(value: bool) -> bool => value\n\
             const fn first_of<T>(value: T) -> i64 => items_of(value)[0]\n\
             const fn from_index<T>(values: T) -> i64 requires T in {{list<i64>, list<str>, list<bool>}} => first_of(values[0])\n\
             test calls {{\n    from_index([5])\n    from_index([\"a\"])\n{last}}}\n"
        ))
    };
    let valid = source("");
    assert_eq!(valid.summary(), Vec::<String>::new(), "{}", valid.report);
    let rejected = source("    from_index([true])\n");
    assert_eq!(rejected.findings.len(), 1, "{}", rejected.report);
    assert_eq!(rejected.findings[0].primary, "from_index([true])");
    for named in ["`first_of<bool>`", "`from_index<list<bool>>`"] {
        assert!(rejected.report.contains(named), "{}", rejected.report);
    }
}

/// EXPR-7, GEN-7: what each instance makes of an element is judged there,
/// at the making call, direct and forwarded. A type outside the bound is one
/// that the `requires` does not admit.
#[test]
fn generic_bracket_bases_check_direct_and_forwarded_instances() {
    let rejected = module(concat!(
        "const fn direct<T>(value: T) -> i64 requires T in {list<i64>, list<bool>, str} => value[0]\n",
        "const fn forwarded<U>(value: U) -> i64 requires U in {list<i64>, list<bool>, str} => direct(value)\n",
        "fn node_direct<T>(value: T) -> i64 requires T in {list<i64>, list<bool>} { when all_valid(value) { return value[0] } }\n",
        "fn graph_forwarded<U>(value: U) -> i64 requires U in {list<i64>, list<bool>} => node_direct(value)\n",
        "test calls {\n",
        "    direct([true])\n",
        "    direct(\"text\")\n",
        "    direct(1)\n",
        "    forwarded([true])\n",
        "    forwarded(\"text\")\n",
        "    assert eval node_direct(value: [[true]]) == [1]\n",
        "    assert eval graph_forwarded(value: [[true]]) == [1]\n",
        "}\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:7:5 type/type.mismatch EXPR-5",
            "m.hgl:8:5 type/type.mismatch EXPR-5",
            "m.hgl:9:5 constraint/requires.unmet GEN-3",
            "m.hgl:10:5 type/type.mismatch EXPR-5",
            "m.hgl:11:5 type/type.mismatch EXPR-5",
            "m.hgl:12:12 type/type.mismatch EXPR-5",
            "m.hgl:13:12 type/type.mismatch EXPR-5",
        ],
        "{}",
        rejected.report
    );
    for expected in [
        "this call makes the instance `direct<list<bool>>`",
        "this call makes the instance `forwarded<list<bool>>`",
        "this call makes the instance `node_direct<list<bool>>`",
        "this call makes the instance `graph_forwarded<list<bool>>`",
    ] {
        assert!(
            rejected.report.contains(expected),
            "missing `{expected}` in:\n{}",
            rejected.report
        );
    }

    let valid = module(concat!(
        "const fn at_zero<T>(value: T) -> i64 requires T in {list<i64>, tuple<i64, str>} => value[0]\n",
        "const fn forwarded_zero<U>(value: U) -> i64 requires U in {list<i64>, tuple<i64, str>} => at_zero(value)\n",
        "const fn at_key<T>(value: T) -> i64 requires T in {dict<str, i64>} => value[\"k\"]\n",
        "const fn forwarded_key<U>(value: U) -> i64 requires U in {dict<str, i64>} => at_key(value)\n",
        "test calls {\n",
        "    assert at_zero([7]) == 7\n",
        "    assert forwarded_zero([8]) == 8\n",
        "    assert at_zero((9, \"x\")) == 9\n",
        "    assert forwarded_zero((10, \"y\")) == 10\n",
        "    let book: dict<str, i64> = {\"k\": 11}\n",
        "    assert at_key(book) == 11\n",
        "    assert forwarded_key(book) == 11\n",
        "}\n",
    ));
    assert_eq!(valid.summary(), Vec::<String>::new(), "{}", valid.report);
}

/// EXPR-7, GEN-7, TYPE-9, ERR-12, ERR-15, TIME-1: wrapped generic bracket bases
/// (`T?`, `result<T?, error>`, `atomic<T>` in graphs, nested `list<T?>`,
/// nullable struct fields, nullable `var` places, and function references)
/// are rechecked in each concrete instance.
#[test]
fn wrapped_generic_bracket_bases_check_concrete_instances() {
    let rejected = module(concat!(
        "struct Point { x: i64 }\n",
        "struct Box<T> { item: T? }\n",
        "const fn opt_idx<T>(value: T?) -> i64 requires T in {list<i64>, list<bool>} => value[0]\n",
        "const fn opt_forwarded<U>(value: U?) -> i64 requires U in {list<i64>, list<bool>} => opt_idx(value)\n",
        "const fn res_opt_idx<T>(value: result<T?, error>) -> i64 requires T in {list<i64>, list<bool>} => value[0]\n",
        "const fn nested_opt_idx<T>(value: list<T?>) -> i64 requires T in {list<i64>, list<bool>} => value[0][0]\n",
        "const fn field_opt_idx<T>(box: Box<T>) -> i64 requires T in {list<i64>, list<bool>} => box.item[0]\n",
        "const fn place_opt_idx<T>(value: T?) -> T? requires T in {list<i64>, list<bool>} {\n",
        "    var kept = value\n",
        "    kept[0] = 1\n",
        "    return kept\n",
        "}\n",
        "const fn apply_opt(f: const fn(list<bool>?) -> i64, x: list<bool>?) -> i64 => f(x)\n",
        "fn node_opt<T>(value: T?) -> i64 requires T in {list<i64>, list<bool>} { when all_valid(value) { return value[0] } }\n",
        "fn graph_opt<T>(value: T?) -> i64 requires T in {list<i64>, list<bool>} => value[0]\n",
        "fn graph_atomic<T>(value: atomic<T>) -> i64 requires T in {list<i64>, list<bool>} => value[0]\n",
        "test calls {\n",
        "    let flag: list<bool>? = [true]\n",
        "    opt_idx(flag)\n",
        "    opt_forwarded(flag)\n",
        "    let wrapped: result<list<bool>?, error> = ok([true])\n",
        "    res_opt_idx(wrapped)\n",
        "    let flags: list<list<bool>?> = [[true]]\n",
        "    nested_opt_idx(flags)\n",
        "    field_opt_idx(Box<list<bool>>(item: [true]))\n",
        "    place_opt_idx(flag)\n",
        "    apply_opt(opt_idx<list<bool>>, flag)\n",
        "    assert eval node_opt(value: [[true]]) == [1]\n",
        "    assert eval graph_opt(value: [[true]]) == [1]\n",
        "    assert eval graph_atomic<list<bool>>(value: [[true]]) == [1]\n",
        "}\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:20:5 type/type.mismatch EXPR-5",
            "m.hgl:21:5 type/type.mismatch EXPR-5",
            "m.hgl:23:5 type/type.mismatch EXPR-5",
            "m.hgl:25:5 type/type.mismatch EXPR-5",
            "m.hgl:26:5 type/type.mismatch EXPR-5",
            "m.hgl:27:5 type/type.mismatch EXPR-5",
            "m.hgl:28:15 type/type.mismatch EXPR-5",
            "m.hgl:29:12 type/type.mismatch EXPR-5",
            "m.hgl:30:12 type/type.mismatch EXPR-5",
            "m.hgl:31:12 type/type.mismatch EXPR-5",
        ],
        "{}",
        rejected.report
    );

    let valid = module(concat!(
        "const fn opt_zero<T>(value: T?) -> i64 requires T in {list<i64>, tuple<i64, str>} => value[0]\n",
        "const fn opt_forwarded<U>(value: U?) -> i64 requires U in {list<i64>, tuple<i64, str>} => opt_zero(value)\n",
        "const fn opt_key<T>(value: T?) -> i64 requires T in {dict<str, i64>} => value[\"k\"]\n",
        "const fn res_opt_zero<T>(value: result<T?, error>) -> i64 requires T in {list<i64>} => value[0]\n",
        "fn node_opt<T>(value: T?) -> i64 requires T in {list<i64>} { when all_valid(value) { return value[0] } }\n",
        "test calls {\n",
        "    let xs: list<i64>? = [7]\n",
        "    assert opt_zero(xs) == 7\n",
        "    assert opt_forwarded(xs) == 7\n",
        "    let pair: tuple<i64, str>? = (8, \"ok\")\n",
        "    assert opt_zero(pair) == 8\n",
        "    let book: dict<str, i64>? = {\"k\": 9}\n",
        "    assert opt_key(book) == 9\n",
        "    let wrapped: result<list<i64>?, error> = ok([10])\n",
        "    assert res_opt_zero(wrapped) == 10\n",
        "    assert eval node_opt(value: [[11]]) == [11]\n",
        "}\n",
    ));
    assert_eq!(valid.summary(), Vec::<String>::new(), "{}", valid.report);
}

/// EXPR-7, GEN-7, FN-7: generic bracket bases inside direct anonymous calls
/// and anonymous functions given to a parameter are rechecked in concrete instances,
/// while nongeneric, uninstantiated, unrelated/concrete, and no-index controls
/// behave identically without spurious or duplicate diagnostics.
#[test]
fn anonymous_generic_bracket_bases_check_concrete_instances() {
    let rejected = module(concat!(
        "const fn nongeneric_close(src: bool?) -> i64 => (fn(i: i64) => src[i])(0)\n",
        "const fn nongeneric_unused(src: bool?) -> i64 {\n",
        "    let f = apply_one(fn(i: i64) => src[i], 0)\n",
        "    return 0\n",
        "}\n",
        "const fn close_over<T>(src: T?) -> i64 requires T in {list<i64>, list<bool>} => (fn(i: i64) => src[i])(0)\n",
        "const fn passed_arg<T>(src: T?) -> i64 requires T in {list<i64>, list<bool>} => (fn(p) => p[0])(src)\n",
        "const fn forwarded_close<U>(src: U?) -> i64 requires U in {list<i64>, list<bool>} => close_over(src)\n",
        "const fn nested_close<T>(src: T?) -> i64 requires T in {list<i64>, list<bool>} => (fn(i: i64) => (fn(j: i64) => src[i + j])(0))(0)\n",
        "const fn unused_closure<T>(src: T?) -> i64 requires T in {list<i64>, list<bool>} {\n",
        "    let f = apply_one(fn(i: i64) -> i64 => src[i], 0)\n",
        "    return 0\n",
        "}\n",
        "const fn typed_param<T>(x: T) -> i64 requires T in {list<i64>, list<bool>} {\n",
        "    let f = (fn(p: T?) -> i64 => p[0])(x)\n",
        "    return 0\n",
        "}\n",
        "const fn place_close<T>(src: T?) -> T? requires T in {list<i64>, list<bool>} => (fn(i: i64) -> T? {\n",
        "    var kept = src\n",
        "    kept[i] = 1\n",
        "    return kept\n",
        "})(0)\n",
        "fn node_close<T>(src: T?) -> i64 requires T in {list<i64>, list<bool>} { when { return (fn(i: i64) => src[i])(0) } }\n",
        "fn graph_close<T>(src: T?) -> i64 requires T in {list<i64>, list<bool>} => (fn(i: i64) => src[i])(0)\n",
        "fn graph_passed<T>(src: T?) -> i64 requires T in {list<i64>, list<bool>} => (fn(p) => p[0])(src)\n",
        "fn graph_nested<T>(src: T?) -> i64 requires T in {list<i64>, list<bool>} => (fn(i: i64) => (fn(j: i64) => src[i + j])(0))(0)\n",
        "fn graph_forwarded_close<U>(src: U?) -> i64 requires U in {list<i64>, list<bool>} => graph_close(src)\n",
        "const fn static_bad<T>(x: T) -> i64 => (fn(b: bool) => b[0])(true)\n",
        "const fn never_called<T>(src: T?) -> i64 requires T in {list<i64>, list<bool>} => (fn(i: i64) => src[i])(0)\n",
        "test probe {\n",
        "    let flag: list<bool>? = [true]\n",
        "    close_over(flag)\n",
        "    passed_arg(flag)\n",
        "    forwarded_close(flag)\n",
        "    nested_close(flag)\n",
        "    unused_closure(flag)\n",
        "    typed_param([true])\n",
        "    place_close(flag)\n",
        "    assert eval node_close(src: [[true]]) == [1]\n",
        "    assert eval graph_close(src: [[true]]) == [1]\n",
        "    assert eval graph_passed(src: [[true]]) == [1]\n",
        "    assert eval graph_nested(src: [[true]]) == [1]\n",
        "    assert eval graph_forwarded_close(src: [[true]]) == [1]\n",
        "    static_bad(1)\n",
        "    static_bad(\"two\")\n",
        "}\n",
        "const fn apply_one(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:2:64 type/type.mismatch EXPR-7",
            "m.hgl:4:37 type/type.mismatch EXPR-7",
            "m.hgl:29:56 type/type.mismatch EXPR-7",
            "m.hgl:33:5 type/type.mismatch EXPR-5",
            "m.hgl:34:5 type/type.mismatch EXPR-5",
            "m.hgl:35:5 type/type.mismatch EXPR-5",
            "m.hgl:36:5 type/type.mismatch EXPR-5",
            "m.hgl:37:5 type/type.mismatch EXPR-5",
            "m.hgl:38:5 type/type.mismatch EXPR-5",
            "m.hgl:39:5 type/type.mismatch EXPR-5",
            "m.hgl:40:12 type/type.mismatch EXPR-5",
            "m.hgl:41:12 type/type.mismatch EXPR-5",
            "m.hgl:42:12 type/type.mismatch EXPR-5",
            "m.hgl:43:12 type/type.mismatch EXPR-5",
            "m.hgl:44:12 type/type.mismatch EXPR-5",
        ],
        "{}",
        rejected.report
    );
    for expected in [
        "this call makes the instance `close_over<list<bool>>`",
        "this call makes the instance `passed_arg<list<bool>>`",
        "this call makes the instance `forwarded_close<list<bool>>`",
        "this call makes the instance `nested_close<list<bool>>`",
        "this call makes the instance `unused_closure<list<bool>>`",
        "this call makes the instance `typed_param<list<bool>>`",
        "this call makes the instance `place_close<list<bool>>`",
        "this call makes the instance `node_close<list<bool>>`",
        "this call makes the instance `graph_close<list<bool>>`",
        "this call makes the instance `graph_passed<list<bool>>`",
        "this call makes the instance `graph_nested<list<bool>>`",
        "this call makes the instance `graph_forwarded_close<list<bool>>`",
        "src[i]",
    ] {
        assert!(
            rejected.report.contains(expected),
            "missing `{expected}` in:\n{}",
            rejected.report
        );
    }

    let valid = module(concat!(
        "const fn close_over<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(i: i64) => src[i])(0)\n",
        "const fn passed_arg<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(p) => p[0])(src)\n",
        "const fn forwarded_close<U>(src: U?) -> i64 requires U in {list<i64>} => close_over(src)\n",
        "const fn nested_close<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(i: i64) => (fn(j: i64) => src[i + j])(0))(0)\n",
        "const fn unused_closure<T>(src: T?) -> i64 requires T in {list<i64>} {\n",
        "    let f = apply_one(fn(i: i64) => src[i], 0)\n",
        "    return 0\n",
        "}\n",
        "const fn unused_concrete<T>(x: T, xs: list<i64>) -> i64 {\n",
        "    let f = apply_one(fn(i: i64) => xs[i], 0)\n",
        "    return 0\n",
        "}\n",
        "const fn unused_untyped<T>(x: T) -> i64 {\n",
        "    let f = (fn(p) => p[0])([x])\n",
        "    return 0\n",
        "}\n",
        "const fn unrelated_concrete<T>(x: T, xs: list<i64>) -> i64 => (fn(i: i64) => xs[i])(0)\n",
        "const fn apply_one(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "const fn retained_concrete<T>(x: T, xs: list<i64>) -> i64 => apply_one(fn(i: i64) => xs[i], 0)\n",
        "const fn no_index<T>(src: T?) -> i64 => (fn(i: i64) => i)(0)\n",
        "const fn close_tuple<T>(src: T?) -> i64 requires T in {list<i64>, tuple<i64, str>} => (fn(_unused: i64) => src[0])(0)\n",
        "const fn close_key<T>(src: T?) -> i64 requires T in {dict<str, i64>} => (fn(k: str) => src[k])(\"k\")\n",
        "fn node_close<T>(src: T?) -> i64 requires T in {list<i64>} { when { return (fn(i: i64) => src[i])(0) } }\n",
        "fn graph_close<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(i: i64) => src[i])(0)\n",
        "fn graph_passed<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(p) => p[0])(src)\n",
        "fn graph_nested<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(i: i64) => (fn(j: i64) => src[i + j])(0))(0)\n",
        "fn graph_forwarded_close<U>(src: U?) -> i64 requires U in {list<i64>} => graph_close(src)\n",
        "const fn uninstantiated<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(i: i64) => src[i])(0)\n",
        "test probe {\n",
        "    let xs: list<i64>? = [7]\n",
        "    close_over(xs)\n",
        "    passed_arg(xs)\n",
        "    forwarded_close(xs)\n",
        "    nested_close(xs)\n",
        "    unused_closure(xs)\n",
        "    let flag: bool? = true\n",
        "    unused_concrete(flag, [1])\n",
        "    unused_untyped(flag)\n",
        "    unrelated_concrete(flag, [1])\n",
        "    retained_concrete(flag, [1])\n",
        "    no_index(flag)\n",
        "    let pair: tuple<i64, str>? = (8, \"ok\")\n",
        "    close_tuple(pair)\n",
        "    let book: dict<str, i64>? = {\"k\": 9}\n",
        "    close_key(book)\n",
        "    assert eval node_close(src: [[11]]) == [11]\n",
        "    assert eval graph_close(src: [[11]]) == [11]\n",
        "    assert eval graph_passed(src: [[11]]) == [11]\n",
        "    assert eval graph_nested(src: [[11]]) == [11]\n",
        "    assert eval graph_forwarded_close(src: [[11]]) == [11]\n",
        "}\n",
    ));
    assert_eq!(valid.summary(), Vec::<String>::new(), "{}", valid.report);
}

/// UNIT-1, EXPR-7, GEN-7: multi-file module parts recheck concrete generic
/// bracket bases (including direct anonymous calls and live connection
/// markers) across files without cross-file span collisions.
#[test]
fn multi_file_part_generic_bracket_bases_check_concrete_instances() {
    let rejected = check(&[
        (
            "m.hgl",
            concat!(
                "module m\n",
                "const fn concrete_anon<T>(x: T, xs: list<i64>) -> i64 => (fn(i: i64) => xs[i])(0)\n",
                "fn main_graph_passed<T>(src: T?) -> i64 requires T in {list<i64>, list<bool>} => (fn(p) => p[0])(src)\n",
                "test from_main {\n",
                "    let flag: list<bool>? = [true]\n",
                "    concrete_anon(flag, [1])\n",
                "    part_close(flag)\n",
                "    part_typed_param([true])\n",
                "    assert eval part_graph_close(src: [[true]]) == [1]\n",
                "}\n",
            ),
        ),
        (
            "extra.hgl",
            concat!(
                "module m part extra\n",
                "const fn part_close<T>(src: T?) -> i64 requires T in {list<i64>, list<bool>} => (fn(i: i64) => src[i])(0)\n",
                "const fn part_typed_param<T>(x: T) -> i64 requires T in {list<i64>, list<bool>} {\n",
                "    let f = (fn(p: T?) -> i64 => p[0])(x)\n",
                "    return 0\n",
                "}\n",
                "fn part_graph_close<T>(src: T?) -> i64 requires T in {list<i64>, list<bool>} => (fn(i: i64) => src[i])(0)\n",
                "test from_part {\n",
                "    assert eval main_graph_passed(src: [[true]]) == [1]\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(
        rejected.summary(),
        [
            "extra.hgl:9:12 type/type.mismatch EXPR-5",
            "m.hgl:7:5 type/type.mismatch EXPR-5",
            "m.hgl:8:5 type/type.mismatch EXPR-5",
            "m.hgl:9:12 type/type.mismatch EXPR-5",
        ],
        "{}",
        rejected.report
    );

    let valid = check(&[
        (
            "m.hgl",
            concat!(
                "module m\n",
                "const fn concrete_anon<T>(x: T, xs: list<i64>) -> i64 => (fn(i: i64) => xs[i])(0)\n",
                "fn main_graph_passed<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(p) => p[0])(src)\n",
                "test from_main {\n",
                "    let xs: list<i64>? = [7]\n",
                "    concrete_anon(true, [1])\n",
                "    part_close(xs)\n",
                "    assert eval part_graph_close(src: [[11]]) == [11]\n",
                "}\n",
            ),
        ),
        (
            "extra.hgl",
            concat!(
                "module m part extra\n",
                "const fn part_close<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(i: i64) => src[i])(0)\n",
                "fn part_graph_close<T>(src: T?) -> i64 requires T in {list<i64>} => (fn(i: i64) => src[i])(0)\n",
                "test from_part {\n",
                "    assert eval main_graph_passed(src: [[13]]) == [13]\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(valid.summary(), Vec::<String>::new(), "{}", valid.report);
}

/// EXPR-7, GEN-7, GEN-8: an explicitly generic producing call (`build<T>()`
/// or an ordinary nullable generic producer `make_opt<T>()`) inside a reached
/// immediate anonymous function rechecks the bracket base in concrete
/// instances, matching the direct form's primary/related locations while
/// accepting valid collections.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn explicit_generic_call_produced_bracket_bases_check_concrete_instances() {
    let direct_rejected = module(concat!(
        "operator build<T>() -> T\n",
        "impl const fn build<T>() -> list<bool> requires T == list<bool> => [false]\n",
        "fn select_slot<T>(i: i64) -> i64 requires T == list<bool> => build<T>()[i]\n",
        "fn probe(i: i64) -> i64 => select_slot<list<bool>>(i)\n",
    ));
    let wrapped_rejected = module(concat!(
        "operator build<T>() -> T\n",
        "impl const fn build<T>() -> list<bool> requires T == list<bool> => [false]\n",
        "fn select_slot<T>(i: i64) -> i64 requires T == list<bool> => (fn() -> i64 => build<T>()[i])()\n",
        "fn probe(i: i64) -> i64 => select_slot<list<bool>>(i)\n",
    ));
    assert_eq!(
        direct_rejected.summary(),
        ["m.hgl:5:28 type/type.mismatch EXPR-5"],
        "{}",
        direct_rejected.report
    );
    assert!(
        direct_rejected
            .report
            .contains("this destination in the generic graph is checked for this instance"),
        "{}",
        direct_rejected.report
    );
    assert!(
        direct_rejected.report.contains("build<T>()[i]"),
        "{}",
        direct_rejected.report
    );
    assert_eq!(
        wrapped_rejected.summary(),
        ["m.hgl:5:28 type/type.mismatch EXPR-5"],
        "{}",
        wrapped_rejected.report
    );
    // GEN-7p, condition 2: the report names the instance and the expression in
    // the body, in the direct form and in the wrapped one alike.
    assert!(
        wrapped_rejected
            .report
            .contains("this destination in the generic graph is checked for this instance"),
        "{}",
        wrapped_rejected.report
    );
    assert!(
        direct_rejected
            .report
            .contains("this call makes the instance `select_slot<list<bool>>`"),
        "{}",
        direct_rejected.report
    );
    assert!(
        wrapped_rejected
            .report
            .contains("this call makes the instance `select_slot<list<bool>>`"),
        "{}",
        wrapped_rejected.report
    );
    assert!(
        wrapped_rejected.report.contains("build<T>()[i]"),
        "{}",
        wrapped_rejected.report
    );

    let nested_wrapped_rejected = module(concat!(
        "operator build<T>() -> T\n",
        "impl const fn build<T>() -> list<bool> requires T == list<bool> => [false]\n",
        "fn select_slot<T>(i: i64) -> i64 requires T == list<bool> => (fn() -> i64 => (fn() -> i64 => build<T>()[i])())()\n",
        "fn probe(i: i64) -> i64 => select_slot<list<bool>>(i)\n",
    ));
    assert_eq!(
        nested_wrapped_rejected.summary(),
        ["m.hgl:5:28 type/type.mismatch EXPR-5"],
        "{}",
        nested_wrapped_rejected.report
    );
    assert!(
        nested_wrapped_rejected
            .report
            .contains("this call makes the instance `select_slot<list<bool>>`"),
        "{}",
        nested_wrapped_rejected.report
    );

    let valid_operator = module(concat!(
        "operator build<T>() -> T\n",
        "impl const fn build<T>() -> list<i64> requires T == list<i64> => [7]\n",
        "fn select_slot<T>(i: i64) -> i64 requires T == list<i64> => (fn() -> i64 => build<T>()[i])()\n",
        "fn probe(i: i64) -> i64 => select_slot<list<i64>>(i)\n",
    ));
    assert_eq!(
        valid_operator.summary(),
        Vec::<String>::new(),
        "{}",
        valid_operator.report
    );

    let nullable_rejected = module(concat!(
        "const fn make_opt<T>() -> T? => null\n",
        "const fn wrap_value<T>() -> i64 requires T in {list<i64>, list<bool>} => (fn() -> i64 => make_opt<T>()[0])()\n",
        "fn wrap_graph<T>(i: i64) -> i64 requires T in {list<i64>, list<bool>} => (fn() -> i64 => make_opt<T>()[i])()\n",
        "const fn forwarded_wrap<U>() -> i64 requires U in {list<i64>, list<bool>} => wrap_value<U>()\n",
        "test probe {\n",
        "    wrap_value<list<bool>>()\n",
        "    forwarded_wrap<list<bool>>()\n",
        "    assert eval wrap_graph<list<bool>>(i: [0]) == [1]\n",
        "}\n",
    ));
    assert_eq!(
        nullable_rejected.summary(),
        [
            "m.hgl:7:5 type/type.mismatch EXPR-5",
            "m.hgl:8:5 type/type.mismatch EXPR-5",
            "m.hgl:9:12 type/type.mismatch EXPR-5",
        ],
        "{}",
        nullable_rejected.report
    );
    for expected in [
        "this call makes the instance `wrap_value<list<bool>>`",
        "this call makes the instance `forwarded_wrap<list<bool>>`",
        "this call makes the instance `wrap_graph<list<bool>>`",
        "make_opt<T>()[0]",
        "make_opt<T>()[i]",
    ] {
        assert!(
            nullable_rejected.report.contains(expected),
            "missing `{expected}` in:\n{}",
            nullable_rejected.report
        );
    }

    let nullable_valid = module(concat!(
        "const fn make_opt<T>() -> T? => null\n",
        "const fn wrap_value<T>() -> i64 requires T in {list<i64>, tuple<i64, str>} => (fn() -> i64 => make_opt<T>()[0])()\n",
        "fn wrap_graph<T>(i: i64) -> i64 requires T in {list<i64>} => (fn() -> i64 => make_opt<T>()[i])()\n",
        "const fn forwarded_wrap<U>() -> i64 requires U in {list<i64>, tuple<i64, str>} => wrap_value<U>()\n",
        "const fn concrete_generic_call<T>(x: T) -> i64 => (fn() -> i64 => make_opt<list<i64>>()[0])()\n",
        "test probe {\n",
        "    wrap_value<list<i64>>()\n",
        "    forwarded_wrap<tuple<i64, str>>()\n",
        "    assert eval wrap_graph<list<i64>>(i: [0]) == [1]\n",
        "    concrete_generic_call(true)\n",
        "}\n",
    ));
    assert_eq!(
        nullable_valid.summary(),
        Vec::<String>::new(),
        "{}",
        nullable_valid.report
    );
}

/// EXPR-1, EXPR-7, GEN-7: grouping a discarded callback preserves
/// the bracket check in a concrete instance. One bound to a local or
/// standing alone is also read as a value (FN-17).
#[test]
fn grouped_unused_callback_checks_its_instance() {
    for (binding, as_value) in [
        ("let f = ", "m.hgl:3:10 type/function.value FN-17"),
        ("", "m.hgl:3:2 type/function.value FN-17"),
    ] {
        let checked = module(&format!(
            "const fn grouped_unused<T>(src: T?) -> i64 requires T in {{list<i64>, list<bool>}} {{\n\
                 {binding}(fn(i: i64) -> i64 => src[i])\n\
                 return 0\n\
             }}\n\
             test probe {{\n    let flags: list<bool>? = [true]\n    grouped_unused(flags)\n}}\n"
        ));
        assert_eq!(
            checked.summary(),
            [as_value, "m.hgl:8:5 type/type.mismatch EXPR-5"],
            "{}",
            checked.report
        );
        assert!(checked.report.contains("grouped_unused<list<bool>>"));
    }
}

/// EXPR-7, GEN-21 and GEN-33: constant reads and writes reject at the
/// index in value code and composition, including an atomic payload.
#[test]
fn fixed_list_index_rejects_at_the_index() {
    let checked = module(concat!(
        "const End: i64 = 3\n",
        "fn sixth(xs: list<i64, 3>) -> i64 => xs[5]\n",
        "const fn value(xs: list<i64, 3>) -> i64 => xs[5]\n",
        "fn below(xs: list<i64, 3>) -> i64 => xs[-4]\n",
        "fn of_atomic(xs: atomic<list<i64, 3>>) -> i64 => xs[5]\n",
        "const fn folded(xs: list<i64, 3>) -> i64 => xs[End + 0]\n",
        "const fn replaced(xs: list<i64, 3>) -> list<i64, 3> {\n",
        "    var changed = xs\n",
        "    changed[5] = 1\n",
        "    return changed\n",
        "}\n",
        "fn update(xs: list<i64, 3>, price: i64) -> list<i64, 3> {\n",
        "    var row = xs\n",
        "    row[5] = price\n",
        "    return row\n",
        "}\n",
        "fn atomic_update(xs: atomic<list<i64, 3>>) -> atomic<list<i64, 3>> {\n",
        "    var row = xs\n",
        "    row[-4] = 1\n",
        "    return row\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:41 type/list.index EXPR-7",
            "m.hgl:4:47 type/list.index EXPR-7",
            "m.hgl:5:41 type/list.index EXPR-7",
            "m.hgl:6:53 type/list.index EXPR-7",
            "m.hgl:7:48 type/list.index EXPR-7",
            "m.hgl:10:13 type/list.index EXPR-7",
            "m.hgl:15:9 type/list.index EXPR-7",
            "m.hgl:20:9 type/list.index EXPR-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7i, EXPR-7: a generic size or position is checked only in the
/// instance, including arithmetic on a generic value parameter.
#[test]
fn fixed_list_index_checks_each_instance_at_its_call() {
    let checked = module(concat!(
        "fn head<T, N>(xs: list<T, N>) -> T => xs[0]\n",
        "fn sixth<T, N>(xs: list<T, N>) -> T => xs[5]\n",
        "const fn at<const I: i64>(xs: list<i64, 3>) -> i64 => xs[I]\n",
        "fn next<const I: i64>(xs: list<i64, 3>) -> i64 => xs[I + 1]\n",
        "fn first_of_none(xs: list<i64, 0>) -> i64 => head(xs)\n",
        "fn of_three(xs: list<i64, 3>) -> i64 => sixth(xs)\n",
        "const fn before(xs: list<i64, 3>) -> i64 => at<-4>(xs)\n",
        "fn after(xs: list<i64, 3>) -> i64 => next<2>(xs)\n",
        "fn one(xs: list<i64, 1>) -> i64 => head(xs)\n",
        "fn six(xs: list<i64, 6>) -> i64 => sixth(xs)\n",
        "const fn first(xs: list<i64, 3>) -> i64 => at<-3>(xs)\n",
        "fn last(xs: list<i64, 3>) -> i64 => next<1>(xs)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:46 type/list.index EXPR-7",
            "m.hgl:7:41 type/list.index EXPR-7",
            "m.hgl:8:45 type/list.index EXPR-7",
            "m.hgl:9:38 type/list.index EXPR-7",
        ],
        "{}",
        checked.report
    );
    for instance in ["head<i64, 0>", "sixth<i64, 3>", "at<-4>", "next<2>"] {
        assert!(
            checked
                .report
                .contains(&format!("this call makes the instance `{instance}`")),
            "{}",
            checked.report
        );
    }
}

/// EXPR-7 and GEN-21: both ends are reachable. A dynamic index or
/// a growing list has no compile-time bounds failure.
#[test]
fn fixed_list_index_accepts_endpoints_and_runtime_indices() {
    let checked = module(concat!(
        "fn first(xs: list<i64, 3>) -> i64 => xs[-3]\n",
        "const fn last(xs: list<i64, 3>) -> i64 => xs[-1]\n",
        "fn high(xs: atomic<list<i64, 3>>) -> i64 => xs[2]\n",
        "fn live(xs: list<i64, 3>, i: i64) -> i64 => xs[i]\n",
        "const fn dynamic(xs: list<i64, 0>, i: i64) -> i64 => xs[i]\n",
        "fn growing(xs: list<i64>) -> i64 => xs[5]\n",
        "const fn grow(xs: list<i64>) -> i64 => xs[-4]\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-7i, FN-7: a computed size and a generic index in an anonymous
/// function both wait for the making call.
#[test]
fn fixed_list_index_rechecks_computed_sizes_and_captures() {
    let checked = module(concat!(
        "fn third<const N: i64>(xs: list<i64, N + 1>) -> i64 => xs[2]\n",
        "fn small(xs: list<i64, 2>) -> i64 => third<1>(xs)\n",
        "fn enough(xs: list<i64, 3>) -> i64 => third<2>(xs)\n",
        "fn pick<const I: i64>(xs: list<i64, 3>) -> i64 => (fn() -> i64 => xs[I])()\n",
        "fn bad(xs: list<i64, 3>) -> i64 => pick<3>(xs)\n",
        "fn good(xs: list<i64, 3>) -> i64 => pick<2>(xs)\n",
        "fn empty<N>(xs: list<i64, N>) -> i64 => (fn() -> i64 => xs[0])()\n",
        "fn zero(xs: list<i64, 0>) -> i64 => empty(xs)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:38 type/list.index EXPR-7",
            "m.hgl:6:36 type/list.index EXPR-7",
            "m.hgl:9:37 type/list.index EXPR-7",
        ],
        "{}",
        checked.report
    );
    for instance in ["third<1>", "pick<3>", "empty<0>"] {
        assert!(
            checked
                .report
                .contains(&format!("this call makes the instance `{instance}`")),
            "{}",
            checked.report
        );
    }
}

/// GEN-21a: "A key or an index may itself be a connection". A dictionary's
/// key is one whole value, which is what a connection of `atomic<K>`
/// carries, so in composition it reads and writes an entry
/// (hgl-compiler#2393). GEN-21e: "A key that is a connection may stand at
/// any level."
#[test]
fn an_atomic_connection_is_a_key_of_a_dictionary_in_a_graph() {
    let checked = module(concat!(
        "struct Pair { a: i64\nb: i64 }\n",
        "struct Keyed { key: atomic<Pair> }\n",
        "fn entry(d: dict<Pair, i64>, k: atomic<Pair>) -> i64 => d[k]\n",
        "fn paired(d: dict<tuple<i64, i64>, i64>, k: atomic<tuple<i64, i64>>) -> i64 => d[k]\n",
        "fn named(d: dict<Pair, i64>, k: atomic<Pair>) -> i64 {\n",
        "    let key = k\n",
        "    return d[key]\n",
        "}\n",
        "fn omitted(d: dict<Pair, i64>, k: atomic<Pair>?) -> i64 => d[k]\n",
        "fn of_field(d: dict<Pair, i64>, keyed: Keyed) -> i64 => d[keyed.key]\n",
        "fn nested(d: dict<Pair, dict<Pair, i64>>, k: atomic<Pair>) -> i64 => d[k][k]\n",
        "fn whole(d: atomic<dict<Pair, i64>>, k: atomic<Pair>) -> i64 => d[k]\n",
        "fn written(d: dict<Pair, i64>, k: atomic<Pair>, v: i64) -> dict<Pair, i64> {\n",
        "    var next = d\n",
        "    next[k] = v\n",
        "    next[k] += v\n",
        "    return next\n",
        "}\n",
        "fn handled(d: dict<Pair, i64>, k: atomic<Pair>) -> i64 { when { return d[k] } }\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-21a, GEN-7: the same key where a graph's instance settles the
/// dictionary's type, the key's, or both. An optional atomic key stays
/// atomic under a membership of structs (TYPE-9, TYPE-14, GEN-7d).
#[test]
fn an_atomic_connection_is_a_key_in_a_generic_graphs_instance() {
    let checked = module(concat!(
        "struct Pair { a: i64\nb: i64 }\n",
        "fn both<K, V>(d: dict<K, V>, k: atomic<K>) -> V => d[k]\n",
        "fn of_dictionary<D>(d: D, k: atomic<Pair>) -> i64 requires D in {dict<Pair, i64>} => d[k]\n",
        "fn packed(d: dict<Pair, i64>, ks: ...atomic<Pair>) -> i64 => d[ks[0]]\n",
        "fn each<K>(f: fn(K) -> i64, k: K) -> i64 => f(k)\n",
        "fn use_both(d: dict<Pair, i64>, k: atomic<Pair>) -> i64 => both(d, k)\n",
        "fn use_scalar(d: dict<i64, i64>, k: i64) -> i64 => both(d, k)\n",
        "fn use_dictionary(d: dict<Pair, i64>, k: atomic<Pair>) -> i64 => of_dictionary(d, k)\n",
        "fn use_packed(d: dict<Pair, i64>, k: atomic<Pair>) -> i64 => packed(d, k)\n",
        "fn use_callback(d: dict<Pair, i64>, k: atomic<Pair>) -> i64 => each(fn(p) => d[p], k)\n",
        "abstract struct Shape {}\n",
        "struct Quote: Shape { bid: i64 }\n",
        "struct Trade: Shape { size: i64 }\n",
        "fn optional<K>(d: dict<K, i64>, k: atomic<K>?) -> i64 requires K in {Quote, Trade} => d[k]\n",
        "fn use_quote(d: dict<Quote, i64>, k: atomic<Quote>) -> i64 => optional(d, k)\n",
        "fn use_trade(d: dict<Trade, i64>, k: atomic<Trade>) -> i64 => optional(d, k)\n",
        "fn category<K>(d: dict<K, i64>, k: atomic<K>?) -> i64 requires K in struct => d[k]\n",
        "fn inherits<K>(d: dict<K, i64>, k: atomic<K>?) -> i64 requires K is Shape => d[k]\n",
        "fn use_category(d: dict<Quote, i64>, k: atomic<Quote>) -> i64 => category(d, k)\n",
        "fn use_bound(d: dict<Trade, i64>, k: atomic<Trade>) -> i64 => inherits(d, k)\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// EXPR-7: an atomic of another type is no key, and no list or tuple takes
/// one as its index. Omission (TYPE-14) gives no additional key type.
#[test]
fn an_atomic_of_another_type_is_no_index() {
    let checked = module(concat!(
        "struct Pair { a: i64\nb: i64 }\n",
        "struct Other { a: i64 }\n",
        "fn entry(d: dict<Pair, i64>, k: atomic<Other>) -> i64 => d[k]\n",
        "fn at(xs: list<i64>, k: atomic<Pair>) -> i64 => xs[k]\n",
        "fn of_dictionary<D>(d: D, k: atomic<Other>) -> i64 requires D in {dict<Pair, i64>} => d[k]\n",
        "fn use_dictionary(d: dict<Pair, i64>, k: atomic<Other>) -> i64 => of_dictionary(d, k)\n",
        "struct Quote { bid: i64 }\n",
        "struct Trade { size: i64 }\n",
        "fn wrong<K>(d: dict<Quote, i64>, k: atomic<K>?) -> i64 requires K in {Quote, Trade} => d[k]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:60 type/type.mismatch EXPR-5",
            "m.hgl:6:52 type/type.mismatch EXPR-5",
            // GEN-7, GEN-19: no dictionary it lists has an `Other` for a key.
            "m.hgl:7:87 operator/operator.no_candidate GEN-7, GEN-19",
            "m.hgl:11:90 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-7, EXPR-5, FN-3 (#2067): an atomic is indexed as its payload is, so
/// its element's type, its index's and a tuple's bounds are the payload's.
#[test]
fn an_atomic_is_indexed_as_its_payload() {
    let rejected = module(concat!(
        "fn wrong(pair: atomic<tuple<i64, str>>) -> bool => pair[0]\n",
        "fn field(pair: atomic<tuple<i64, str>>) -> i64 => pair[1]\n",
        "fn position(pair: atomic<tuple<i64, str>>) -> i64 => pair[2]\n",
        "fn below(pair: atomic<tuple<i64, str>>) -> i64 => pair[-1]\n",
        "fn too_low(pair: atomic<tuple<i64, str>>) -> i64 => pair[-3]\n",
        "fn live(pair: atomic<tuple<i64, str>>, i: i64) -> i64 => pair[i]\n",
        "fn wrong_fixed(xs: atomic<list<i64, 2>>) -> str => xs[0]\n",
        "fn wrong_index(xs: atomic<list<i64, 2>>) -> i64 => xs[\"a\"]\n",
        "fn wrong_book(xs: atomic<dict<str, i64>>) -> str => xs[\"a\"]\n",
        "fn wrong_key(xs: atomic<dict<str, i64>>) -> i64 => xs[4]\n",
        "fn past(xs: atomic<list<i64, 2>>) -> i64 => xs[2]\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:2:52 type/type.mismatch EXPR-5",
            "m.hgl:3:51 type/type.mismatch EXPR-5",
            "m.hgl:4:59 type/tuple.index EXPR-7",
            "m.hgl:5:51 type/type.mismatch EXPR-5",
            "m.hgl:6:58 type/tuple.index EXPR-7",
            "m.hgl:7:63 phase/connection.as_constant FN-3",
            "m.hgl:8:52 type/type.mismatch EXPR-5",
            "m.hgl:9:55 type/type.mismatch EXPR-5",
            "m.hgl:10:53 type/type.mismatch EXPR-5",
            "m.hgl:11:55 type/type.mismatch EXPR-5",
            "m.hgl:12:48 type/list.index EXPR-7",
        ],
        "{}",
        rejected.report
    );
    let accepted = module(concat!(
        "fn price(pair: atomic<tuple<i64, str>>) -> i64 => pair[0]\n",
        "fn field(pair: atomic<tuple<i64, str>>) -> str => pair[1]\n",
        "fn plus(pair: atomic<tuple<i64, str>>) -> str => pair[0 + 1]\n",
        "fn from_end(pair: atomic<tuple<i64, str>>) -> str => pair[-1]\n",
        "fn first_from_end(pair: atomic<tuple<i64, str>>) -> i64 => pair[-2]\n",
        "fn last(xs: atomic<list<i64, 2>>) -> i64 => xs[-1]\n",
        "fn first(xs: atomic<list<i64, 2>>) -> i64 => xs[-2]\n",
        "fn live(xs: atomic<list<i64, 2>>, i: i64) -> i64 => xs[i]\n",
        "fn amount(xs: atomic<dict<str, i64>>) -> i64 => xs[\"a\"]\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);
}

/// EXPR-7, GEN-7 (#2067): the same where the atomic settles in an instance.
#[test]
fn an_atomic_that_settles_is_indexed_as_its_payload() {
    let checked = module(concat!(
        "fn first<T>(value: T) -> i64 requires T in {atomic<tuple<i64, str>>, atomic<tuple<str, i64>>} => value[0]\n",
        "fn third<T>(value: T) -> i64 requires T in {atomic<list<i64>>} => value[2]\n",
        "fn entry<T>(value: T) -> i64 requires T in {atomic<dict<str, i64>>} => value[\"a\"]\n",
        "fn good(pair: atomic<tuple<i64, str>>) -> i64 => first(pair)\n",
        "fn listed(xs: atomic<list<i64>>) -> i64 => third(xs)\n",
        "fn keyed(xs: atomic<dict<str, i64>>) -> i64 => entry(xs)\n",
        "fn outside<T>(value: T) -> i64 requires T in {atomic<tuple<i64, str>>} => value[2]\n",
        "fn mistyped(pair: atomic<tuple<str, i64>>) -> i64 => first(pair)\n",
        "fn no_key<T>(value: T) -> i64 requires T in {atomic<list<i64>>} => value[\"a\"]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            // GEN-7b: the listed atomic has no such element, whatever is given.
            "m.hgl:8:75 operator/operator.no_candidate GEN-7, GEN-19",
            "m.hgl:9:54 type/type.mismatch EXPR-5",
            "m.hgl:10:68 operator/operator.no_candidate GEN-7, GEN-19",
        ],
        "{}",
        checked.report
    );
}
