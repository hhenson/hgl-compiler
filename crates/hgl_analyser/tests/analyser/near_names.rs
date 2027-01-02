//! The note that names what was probably meant, on a report of an unknown
//! name (#5507).

use crate::common;

use common::{Checked, Finding, check};

/// The one report at the name `written`.
fn report_of<'c>(checked: &'c Checked, written: &str) -> &'c Finding {
    let mut at = (checked.findings.iter()).filter(|finding| finding.primary == written);
    match (at.next(), at.next()) {
        (Some(found), None) => found,
        _ => panic!("one report at `{written}`:\n{}", checked.report),
    }
}

/// Checks that the last note of the report at each name of module `m` is the
/// one given, and that the report with `None` has no note.
fn notes(source: &str, expected: &[(&str, Option<&str>)]) {
    let checked = check(&[("m.hgl", &format!("module m\n{source}"))]);
    for &(written, note) in expected {
        let found = report_of(&checked, written);
        let last = found.notes.last().map(String::as_str);
        assert_eq!(last, note, "{}", checked.report);
    }
}

/// The program of the issue.
#[test]
fn a_field_and_a_function() {
    let source = r#"module m

struct Quote {
    bid: f64
    quantity: i64
}

const fn worth(q: Quote) -> f64 => q.bdi

const fn total(a: i64, b: i64) -> i64 => totl(a, b)
"#;
    let checked = check(&[("m.hgl", source)]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:38 name/member.unknown EXPR-7",
            "m.hgl:10:42 name/name.unknown UNIT-10",
        ],
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[0].notes, ["`Quote` has a field `bid`"]);
    assert_eq!(
        checked.findings[1].notes,
        ["`total` is declared in this module, at line 10"]
    );
}

/// UNIT-10: a parameter, a constant and a written type.
#[test]
fn names_in_scope() {
    notes(
        "const fn doubled(value: i64) -> i64 => vaule * 2\n\
         const depth: i64 = 3\n\
         const fn deep() -> i64 => dpeth\n\
         struct Quote { bid: f64 }\n\
         const fn kept(q: Qoute) -> i64 => 1\n\
         const fn half(x: f46) -> i64 => 1\n",
        &[
            ("vaule", Some("`value` is a parameter, at line 2")),
            (
                "dpeth",
                Some("`depth` is declared in this module, at line 3"),
            ),
            (
                "Qoute",
                Some("`Quote` is declared in this module, at line 5"),
            ),
            ("f46", Some("`f64` is a type of the language")),
        ],
    );
}

/// TYPE-5, EXPR-2, EXPR-10: a field at a construction, a named argument and
/// an option in braces.
#[test]
fn names_of_arguments() {
    notes(
        "struct Quote {\n\
         bid: f64\n\
         quantity: i64\n\
         }\n\
         const fn made() -> Quote => Quote(bdi: 1.0, quantity: 2)\n\
         const fn less(first: i64, second: i64) -> i64 => first - second\n\
         const fn called() -> i64 => less(first: 1, secnod: 2)\n\
         const fn scaled{factor: i64 = 2}(x: i64) -> i64 => x * factor\n\
         const fn configured() -> i64 => scaled{facotr: 3}(1)\n",
        &[
            ("bdi", Some("`Quote` has a field `bid`")),
            ("secnod", Some("`less` has a parameter `second`")),
            ("facotr", Some("`scaled` has an option `factor`")),
        ],
    );
}

/// A name that the call gives elsewhere cannot be given again.
#[test]
fn a_name_already_given_is_no_candidate() {
    notes(
        "const fn less(first: i64, second: i64 = 1) -> i64 => first - second\n\
         const fn called() -> i64 => less(first: 1, fisrt: 2)\n",
        &[("fisrt", None)],
    );
}

/// EXPR-2, EXPR-10: an argument with no name takes the first parameter, which
/// no name then gives, in the parentheses or in the braces.
#[test]
fn a_parameter_given_in_position_is_no_candidate() {
    notes(
        "const fn less(first: i64, second: i64 = 1) -> i64 => first - second\n\
         const fn called() -> i64 => less(1, fisrt: 2)\n\
         const fn braced() -> i64 => less{frist: 2}(1)\n\
         const fn free() -> i64 => less(1, secnod: 2)\n",
        &[
            ("fisrt", None),
            ("frist", None),
            ("secnod", Some("`less` has a parameter `second`")),
        ],
    );
}

/// ERR-4: each part of an `error` is given once.
#[test]
fn a_part_of_an_error_is_named_once() {
    notes(
        "const fn failed() -> result<i64, error> => err(error(mesage: \"late\"))\n\
         const fn again() -> result<i64, error> => err(error(message: \"late\", messgae: \"x\"))\n",
        &[
            ("mesage", Some("`error` has a parameter `message`")),
            ("messgae", None),
        ],
    );
}

/// GEN-6, UNIT-10: an operator is called as a function is, and an option that
/// a candidate alone declares is one of its names. Two instances read the
/// call, and it is one report.
#[test]
fn an_operator_and_an_option_of_its_candidate() {
    let checked = check(&[(
        "m.hgl",
        "module m\n\
         operator merged(left: i64, right: i64) -> i64\n\
         impl const fn merged(left: i64, right: i64, scale: i64 = 1, offset: i64 = 0) -> i64 =>\n\
         left * scale + right + offset\n\
         const fn called() -> i64 => mregd(1, 2)\n\
         const fn twice<T>(x: T) -> i64 => merged(1, 2, scael: 3)\n\
         const fn both() -> i64 => twice(1) + twice(\"a\")\n",
    )]);
    let callee = report_of(&checked, "mregd");
    assert_eq!(callee.code, "name/name.unknown");
    assert_eq!(callee.rule, "UNIT-10");
    assert_eq!(
        callee.notes,
        ["`merged` is declared in this module, at line 2"],
        "{}",
        checked.report
    );
    let option = report_of(&checked, "scael");
    assert_eq!(option.code, "name/argument.unknown");
    assert_eq!(option.notes, ["`merged` has a parameter `scale`"]);
}

/// GEN-6f: an argument with no name takes one option of a candidate, and
/// leaves the others.
#[test]
fn an_option_given_in_position_leaves_the_others() {
    notes(
        "operator merged(left: i64, right: i64) -> i64\n\
         impl const fn merged(left: i64, right: i64, scale: i64 = 1, offset: i64 = 0) -> i64 =>\n\
         left * scale + right + offset\n\
         const fn free() -> i64 => merged(1, 2, 3, offest: 4)\n\
         const fn taken() -> i64 => merged(1, 2, 3, scael: 4)\n",
        &[
            ("offest", Some("`merged` has a parameter `offset`")),
            ("scael", None),
        ],
    );
}

/// FN-4: of a pair, the function that the call chose has the parameter.
#[test]
fn a_parameter_of_the_chosen_function_of_a_pair() {
    notes(
        "const fn pick(price: i64) -> i64 => price\n\
         fn pick(stream: i64) -> i64 { when { return stream } }\n\
         const fn called() -> i64 => pick(prcie: 1)\n",
        &[("prcie", Some("`pick` has a parameter `price`"))],
    );
}

/// GEN-8: a generic argument that the call writes gives its own parameter.
#[test]
fn a_generic_value_that_the_call_leaves_is_a_candidate() {
    notes(
        "const fn sized<T, const width: i64 = 1>(value: T) -> i64 => width\n\
         const fn free() -> i64 => sized<i64>(1, widht: 2)\n\
         const fn taken() -> i64 => sized<i64, 3>(1, wdith: 2)\n",
        &[
            ("widht", Some("`sized` has a parameter `width`")),
            ("wdith", None),
        ],
    );
}

/// FN-19: what a call writes binds before the entries of a pack, and a name
/// that the pack gives is none to write. An instance reads the calls, as it has
/// the entries.
#[test]
fn a_name_beside_a_spread() {
    let checked = check(&[(
        "m.hgl",
        "module m\n\
         const fn less(first: i64, second: i64 = 1) -> i64 => first - second\n\
         const fn through<...Ts>(rest: ...Ts) -> i64 => less(...rest, secnod: 2)\n\
         const fn named<...Ks>(rest: ...{Ks}) -> i64 => less(...rest, secodn: 2)\n\
         const fn used() -> i64 => through(1) + named(first: 1, second: 2)\n",
    )]);
    let notes = |written: &str| {
        let word = format!("`{written}`");
        let mut reports = checked.findings.iter();
        let found = reports.find(|finding| finding.message.contains(&word));
        &found.unwrap_or_else(|| panic!("{}", checked.report)).notes
    };
    let near = "`less` has a parameter `second`".to_string();
    assert!(notes("secnod").contains(&near), "{}", checked.report);
    assert!(!notes("secodn").contains(&near), "{}", checked.report);
}

/// FN-17, FN-19: a name that a spread gives to a function type is unknown to it
/// as a written one is. The entries of a call with an unknown name are not read,
/// so they add no report.
#[test]
fn a_spread_beside_an_unknown_input() {
    let checked = check(&[(
        "m.hgl",
        "module m\n\
         const fn twice(price: i64) -> i64 => price * 2\n\
         const fn give<...Ks>(f: const fn(price: i64) -> i64, rest: ...{Ks}) -> i64 => f(...rest)\n\
         const fn used() -> i64 => give(twice, prcie: 1)\n",
    )]);
    let mut reports = checked.findings.iter();
    let found = reports.find(|finding| finding.message.contains("`prcie`"));
    let found = found.unwrap_or_else(|| panic!("{}", checked.report));
    let near = "`f` has a parameter `price`".to_string();
    assert!(found.notes.contains(&near), "{}", checked.report);

    let computed = check(&[(
        "m.hgl",
        "module m\n\
         const fn twice(price: i64) -> i64 => price * 2\n\
         const fn give<...Ks>(f: const fn(price: i64) -> i64, rest: ...{Ks}) -> i64 =>\n\
         f(...{for key in arg_keys(Ks): rest[key] + \"a\"}, prcie: 1)\n\
         const fn used() -> i64 => give(twice, other: 1)\n",
    )]);
    let messages: Vec<&str> = (computed.findings.iter())
        .map(|one| one.message.as_str())
        .collect();
    assert!(
        matches!(messages.as_slice(), [only] if only.contains("`prcie`")),
        "{}",
        computed.report
    );
}

/// GEN-8b: the types that a call writes are a pack's, and leave the value
/// parameter after it.
#[test]
fn a_generic_value_after_a_pack_is_a_candidate() {
    notes(
        "const fn sized<...Ts, const width: i64 = 1>(args: ...Ts) -> i64 => width\n\
         const fn plain() -> i64 => sized<i64>(1, wdith: 2)\n",
        &[("wdith", Some("`sized` has a parameter `width`"))],
    );
}

/// FN-19: a pack is no value, and brackets read an entry of it.
#[test]
fn a_pack_is_a_candidate_where_it_is_indexed() {
    notes(
        "const fn indexed<...Ts>(values: ...Ts) -> i64 => vlaues[0]\n\
         const fn plain<...Ts>(values: ...Ts) -> i64 => vaules + 1\n",
        &[
            ("vlaues", Some("`values` is a parameter, at line 2")),
            ("vaules", None),
        ],
    );
}

/// FN-17, EXPR-10: braces can name an input of a function type.
#[test]
fn an_input_of_a_function_type() {
    notes(
        "const fn named(callback: const fn(price: i64) -> i64) -> i64 => callback(prcie: 1)\n\
         const fn braced(callback: const fn(price: i64) -> i64) -> i64 => callback{pirce: 1}()\n",
        &[
            ("prcie", Some("`callback` has a parameter `price`")),
            ("pirce", Some("`callback` has a parameter `price`")),
        ],
    );
}

/// TYPE-12: only an input is a `signal`, and only a native value function
/// takes an `endpoint<T>`.
#[test]
fn a_form_of_an_input() {
    let signal = Some("`signal` is a type of the language");
    let endpoint = Some("`endpoint` is a type of the language");
    notes(
        "fn ticked(x: singal) -> i64 { when { return 1 } }\n\
         const fn held(x: sginal) -> i64 => 1\n\
         native const fn watched(x: endpiont<i64>) -> bool\n\
         const fn plain(x: endpoitn<i64>) -> i64 => 1\n\
         fn several(x: ...singla) -> i64 { when { return 1 } }\n",
        &[
            ("singal", signal),
            ("sginal", None),
            ("endpiont", endpoint),
            ("endpoitn", None),
            ("singla", signal),
        ],
    );
}

/// FN-8: a named pack is written of a type pack, and of no other type.
#[test]
fn a_type_pack_of_a_named_pack() {
    let checked = check(&[(
        "m.hgl",
        "module m\n\
         const fn near<...Fields>(x: ...{Feilds}) -> i64 => 1\n\
         fn other(x: ...{signla}) -> i64 { when { return 1 } }\n",
    )]);
    // The pack is rejected too, at the same place.
    let notes = |written: &str| {
        let mut reports = checked.findings.iter();
        let unknown = |one: &&Finding| one.primary == written && one.code == "name/name.unknown";
        let found = reports.find(unknown);
        &found.unwrap_or_else(|| panic!("{}", checked.report)).notes
    };
    assert_eq!(
        *notes("Feilds"),
        ["`Fields` is a generic parameter, at line 2"]
    );
    assert!(notes("signla").is_empty(), "{}", checked.report);
}

/// SVC-10: an adaptor assigns through the interface that it serves, and one
/// that it does not serve is no candidate.
#[test]
fn an_interface_of_an_adaptor() {
    notes(
        "feed ticks() -> i64\n\
         feed tocks() -> i64\n\
         adaptor made serves ticks { tikcs = 1 }\n\
         adaptor other serves ticks {\n\
         ticks = 1\n\
         tokcs = 1\n\
         }\n",
        &[
            (
                "tikcs",
                Some("`ticks` is declared in this module, at line 2"),
            ),
            ("tokcs", None),
        ],
    );
}

/// SVC-10, UNIT-2: also through the alias of the interface's module.
#[test]
fn an_interface_of_another_module() {
    let market = "module market\nexport feed ticks() -> i64\nexport feed tocks() -> i64\n";
    let source = "module m\n\
                  use market as venue\n\
                  adaptor made serves venue::ticks { venue::tikcs = 1 }\n\
                  adaptor other serves venue::ticks { venue::tokcs = 1 }\n";
    let checked = check(&[("m.hgl", source), ("market.hgl", market)]);
    assert_eq!(
        report_of(&checked, "tikcs").notes,
        ["module `market` declares `ticks`"]
    );
    assert!(report_of(&checked, "tokcs").notes.is_empty());
}

/// SVC-10 item 4: an output is assigned by the name that `serves` writes, and
/// the other name of its interface is no candidate.
#[test]
fn an_output_has_the_name_that_serves_writes() {
    let market = "module market\nexport feed ticks() -> i64\n";
    let source = "module m\n\
                  use market as venue\n\
                  use market::{ticks}\n\
                  adaptor made serves venue::ticks { tikcs = 1 }\n\
                  adaptor other serves ticks { venue::tciks = 1 }\n\
                  adaptor third serves ticks { tickss = 1 }\n";
    let checked = check(&[("m.hgl", source), ("market.hgl", market)]);
    for written in ["tikcs", "tciks"] {
        let found = report_of(&checked, written);
        assert!(found.notes.is_empty(), "{}", checked.report);
    }
    assert_eq!(
        report_of(&checked, "tickss").notes,
        ["`ticks` is imported from module `market`"]
    );
}

/// SVC-9 item 6, SVC-50 item 3: nothing is assigned for a `publish`, or for a
/// channel with no result type, so neither is a candidate.
#[test]
fn an_interface_without_an_output_is_no_candidate() {
    notes(
        "publish orders(order: i64)\n\
         channel drain(order: i64)\n\
         channel wire(order: i64) -> i64\n\
         adaptor filed serves orders { oredrs = 1 }\n\
         adaptor sunk serves drain { drian = 1 }\n\
         adaptor linked serves wire { wrie = 1 }\n",
        &[
            ("oredrs", None),
            ("drian", None),
            ("wrie", Some("`wire` is declared in this module, at line 4")),
        ],
    );
}

/// FN-8: an argument that reaches a function given to the call. What the
/// pack's `without` keeps from it is no candidate.
#[test]
fn a_parameter_of_a_callback() {
    notes(
        "const fn blast(face: str, depth: i64, charge: i64 = 2) -> i64 => depth * charge\n\
         fn sum<R, ...Ps, ...As, const hold: str = \"face\">(\n\
         f: const fn(...{Ps}) -> R, args: ...{As for f without hold},\n\
         ) -> i64 => args[\"depth\"]\n\
         fn near(x: i64) -> i64 {\n\
         return sum(blast, x, chrage: 1)\n\
         }\n\
         fn kept(x: i64) -> i64 {\n\
         return sum(blast, x, fcae: \"a\")\n\
         }\n",
        &[
            ("chrage", Some("the callback has a parameter `charge`")),
            ("fcae", None),
        ],
    );
}

/// FN-17: a parameter of a function type is called, and is no value.
#[test]
fn a_function_is_a_candidate_only_where_it_is_called() {
    notes(
        "const fn called(callback: const fn(x: i64) -> i64) -> i64 => callbcak(1)\n\
         const fn read(callback: const fn(x: i64) -> i64) -> i64 => callbak + 1\n",
        &[
            ("callbcak", Some("`callback` is a parameter, at line 2")),
            ("callbak", None),
        ],
    );
}

/// GEN-2, TYPE-18: a struct with no generic parameters takes no arguments, and
/// a type pack is no one type. `Type` names a type of the language.
#[test]
fn a_type_fits_its_arguments() {
    notes(
        "struct Quote { bid: f64 }\n\
         struct Holder<T> { value: T }\n\
         const fn plain(x: Qoute<i64>) -> i64 => 1\n\
         const fn bare(x: Hodler) -> i64 => 1\n\
         const fn applied(x: Holdre<i64>) -> i64 => 1\n\
         const fn packed<...Items>(x: Itmes, rest: ...Items) -> i64 => 1\n\
         const fn described(x: Tyep) -> i64 => 1\n",
        &[
            ("Qoute", None),
            ("Hodler", None),
            (
                "Holdre",
                Some("`Holder` is declared in this module, at line 3"),
            ),
            ("Itmes", None),
            ("Tyep", Some("`Type` is a type of the language")),
        ],
    );
}

/// GEN-8: `instantiate` takes a function or an operator, and no struct and
/// no interface (#5930).
#[test]
fn an_instantiate_names_a_callable() {
    notes(
        "struct Portfolio<T> { entry: T }\n\
         const fn echoed<T>(x: T) -> T => x\n\
         instantiate Portfoloi<i64>\n\
         instantiate ehcoed<i64>\n\
         subscribe quotes(symbol: str) -> i64\n\
         instantiate qoutes<i64>\n",
        &[
            ("Portfoloi", None),
            ("qoutes", None),
            (
                "ehcoed",
                Some("`echoed` is declared in this module, at line 3"),
            ),
        ],
    );
}

/// GEN-2d: a struct whose generic parameters all have defaults may stand bare,
/// and one with a parameter that has none may not. GEN-2a: so may one whose only
/// parameter is a pack that may hold none (#5930).
#[test]
fn a_bare_type_can_take_its_defaults() {
    notes(
        "struct Portfolio<const N: i64 = 1> { entry: i64 }\n\
         const fn first(x: Portfoloi) -> i64 => x.entry\n\
         struct Holding<const N: i64 = 1, const M: i64> { entry: i64 }\n\
         const fn second(x: Holdnig) -> i64 => x.entry\n\
         struct Mixture<const N: i64 = 1, ...Ts> { entry: i64 }\n\
         const fn third(x: Mixtrue) -> i64 => x.entry\n\
         struct Columns<...Ts> { entry: i64 }\n\
         const fn fourth(x: Colunms) -> i64 => x.entry\n\
         struct Bounded<...Ts{0:2}> { entry: i64 }\n\
         const fn fifth(x: Boudned) -> i64 => x.entry\n\
         struct Required<...Ts{1:*}> { entry: i64 }\n\
         const fn sixth(x: Reqiured) -> i64 => x.entry\n\
         struct TwoPacks<...As, ...Bs> { entry: i64 }\n\
         const fn seventh(x: TwoPaks) -> i64 => x.entry\n",
        &[
            (
                "Portfoloi",
                Some("`Portfolio` is declared in this module, at line 2"),
            ),
            ("Holdnig", None),
            ("Mixtrue", None),
            (
                "Colunms",
                Some("`Columns` is declared in this module, at line 8"),
            ),
            (
                "Boudned",
                Some("`Bounded` is declared in this module, at line 10"),
            ),
            ("Reqiured", None),
            ("TwoPaks", None),
        ],
    );
}

/// TYPE-25: a part of a key is a field of its struct.
#[test]
fn a_part_of_a_key() {
    notes(
        "struct Bond {\n\
         code: str\n\
         rate: f64\n\
         }\n\
         fn kept(x: set<Bond with key {.cdoe}>) {}\n",
        &[("cdoe", Some("`Bond` has a field `code`"))],
    );
}

/// UNIT-12, UNIT-3: a `use` binds a name once, and closes no cycle. UNIT-7: a
/// parameter hides an alias in a default.
#[test]
fn what_a_use_cannot_name_is_no_candidate() {
    let pricing = "module pricing\n\
                   use m::{own}\n\
                   export const fn shared() -> i64 => 1\n";
    let other = "module other\n\
                 use pricing::{shared, shraed}\n\
                 use pricing as prices\n\
                 const fn hidden(prices: i64 = prcies::shared()) -> i64 => prices\n";
    let source = "module m\n\
                  use pricng::{shared}\n\
                  export const fn own() -> i64 => 1\n";
    let checked = check(&[
        ("m.hgl", source),
        ("other.hgl", other),
        ("pricing.hgl", pricing),
    ]);
    assert!(report_of(&checked, "shraed").notes.is_empty());
    for (written, near) in [("pricng", "`pricing`"), ("prcies", "`prices`")] {
        let notes = &report_of(&checked, written).notes;
        assert!(notes.iter().all(|note| !note.contains(near)), "{notes:?}");
    }
}

/// TYPE-7: a member of an enum, and the enum itself as the receiver.
#[test]
fn members_of_an_enum() {
    notes(
        "enum Side { buy, sell }\n\
         const fn named() -> Side => Side.sel\n\
         const fn of_enum() -> Side => Sdie.buy\n",
        &[
            ("sel", Some("`Side` has a member `sell`")),
            ("Sdie", Some("`Side` is declared in this module, at line 2")),
        ],
    );
}

/// UNIT-2: a name in a `use`, a module, an alias and a name after one. What
/// is private to another module is no candidate (UNIT-3).
#[test]
fn modules_and_their_exports() {
    let pricing = "module pricing\n\
                   export const fn shared() -> i64 => 1\n\
                   const fn hidden() -> i64 => 2\n";
    let source = "module m\n\
                  use pricing::{shraed}\n\
                  use pricing::{hiddne}\n\
                  use pricng::{other}\n\
                  use pricing as prices\n\
                  const fn aliased() -> i64 => prcies::shared()\n\
                  const fn qualified() -> i64 => prices::sharde()\n\
                  const fn secret() -> i64 => prices::hidedn()\n";
    let checked = check(&[("m.hgl", source), ("pricing.hgl", pricing)]);
    for (written, note) in [
        ("shraed", Some("module `pricing` declares `shared`")),
        ("hiddne", None),
        ("pricng", Some("a source file declares module `pricing`")),
        ("prcies", Some("`prices` is an alias of module `pricing`")),
        ("sharde", Some("module `pricing` declares `shared`")),
        ("hidedn", None),
    ] {
        let found = report_of(&checked, written);
        let last = found.notes.last().map(String::as_str);
        assert_eq!(last, note, "{}", checked.report);
    }
}

/// UNIT-10, TST-2: what is not in scope, or cannot stand there, is no
/// candidate: a parameter of another function, a test's helper, and a
/// function where a type is written.
#[test]
fn a_name_out_of_scope_is_no_candidate() {
    notes(
        "const fn first(quotation: i64) -> i64 => quotation\n\
         const fn second() -> i64 => quotatoin\n\
         test t {\n\
         const fn assistant() -> i64 => 1\n\
         assert assistant() == 1\n\
         }\n\
         const fn third() -> i64 => assistnat()\n\
         const fn surcharge(x: i64) -> i64 => x\n\
         const fn fourth(x: surchrage) -> i64 => 1\n",
        &[
            ("quotatoin", None),
            ("assistnat", None),
            ("surchrage", None),
        ],
    );
}

/// CTRL-16, FN-19: a comprehension gives only the keys that its guard selects,
/// and the others are left to write.
#[test]
fn a_key_that_a_comprehension_omits_is_a_candidate() {
    let checked = check(&[(
        "m.hgl",
        "module m\n\
         const fn twice(price: i64) -> i64 => price * 2\n\
         const fn omit<...Ks>(f: const fn(price: i64) -> i64, rest: ...{Ks}) -> i64 =>\n\
         f(...{for key in arg_keys(Ks): if key != \"price\" { rest[key] }}, prcie: 1)\n\
         const fn pass<...Ks>(f: const fn(price: i64) -> i64, rest: ...{Ks}) -> i64 =>\n\
         f(...{for key in arg_keys(Ks): if key == \"price\" { rest[key] }}, pirce: 1)\n\
         const fn used() -> i64 => omit(twice, price: 1) + pass(twice, price: 1)\n",
    )]);
    // Each is reported at the call that makes the instance.
    let notes = |written: &str| {
        let word = format!("`{written}`");
        let mut reports = checked.findings.iter();
        let found = reports.find(|finding| finding.message.contains(&word));
        &found.unwrap_or_else(|| panic!("{}", checked.report)).notes
    };
    let near = "`f` has a parameter `price`".to_string();
    assert!(notes("prcie").contains(&near), "{}", checked.report);
    assert!(!notes("pirce").contains(&near), "{}", checked.report);
}

/// TYPE-16: a delta's constructor is given each property once.
#[test]
fn a_property_already_given_is_no_candidate() {
    let checked = check(&[(
        "m.hgl",
        "module m\n\
         const fn both() -> delta<set<i64>> => delta<set<i64>>(added: {1,}, aded: {2,})\n\
         const fn one() -> delta<set<i64>> => delta<set<i64>>(addde: {2,})\n",
    )]);
    let near = "`delta<set<i64>>` has a property `added`".to_string();
    let notes = |written: &str| &report_of(&checked, written).notes;
    assert!(!notes("aded").contains(&near), "{}", checked.report);
    assert!(notes("addde").contains(&near), "{}", checked.report);
}

#[test]
fn two_names_as_near_give_no_note() {
    notes(
        "const quantity1: i64 = 1\n\
         const quantity2: i64 = 2\n\
         const fn read() -> i64 => quantity3\n\
         struct Level {\n\
         price1: i64\n\
         price2: i64\n\
         }\n\
         const fn field(level: Level) -> i64 => level.price3\n",
        &[("quantity3", None), ("price3", None)],
    );
}

/// EXPR-9: a label of a struct literal is looked up as a name too, and that
/// report is dropped. A dictionary's key is a name, and its report is kept.
#[test]
fn a_key_of_a_dictionary_is_a_name_in_scope() {
    notes(
        "const fn keyed(price: i64) -> dict<i64, i64> => {prcie: 1}\n",
        &[("prcie", Some("`price` is a parameter, at line 2"))],
    );
    let accepted = check(&[(
        "m.hgl",
        "module m\n\
         struct Quote { bid: f64 }\n\
         const fn made(bdi: f64) -> Quote => {bid: bdi}\n",
    )]);
    assert!(accepted.findings.is_empty(), "{}", accepted.report);
}

/// The searches of one analysis share an allowance, so that many unknown
/// names cost no more than it. Each is reported all the same.
#[test]
fn many_unknown_names_are_all_reported() {
    let count = 10_000;
    let mut source = String::from("module m\n");
    for index in 0..count {
        source += &format!("const fn name{index:05}() -> i64 => nmae{index:05}()\n");
    }
    let checked = check(&[("m.hgl", &source)]);
    assert_eq!(checked.findings.len(), count);
    assert_eq!(
        checked.findings[0].notes,
        ["`name00000` is declared in this module, at line 2"]
    );
    let noted = (checked.findings.iter()).filter(|finding| !finding.notes.is_empty());
    let noted = noted.count();
    assert!((1..1_000).contains(&noted), "{noted}");
}

/// So do calls with an unknown argument: a report holds no copy of the
/// callee's names.
#[test]
fn many_unknown_arguments_are_all_reported() {
    let parameters: Vec<String> = (0..500)
        .map(|index| format!("parameter{index:04}: i64 = 1"))
        .collect();
    let mut source = format!(
        "module m\nconst fn wide({}) -> i64 => parameter0000\n",
        parameters.join(", ")
    );
    let count = 1_000;
    for index in 0..count {
        source += &format!("const fn call{index:04}() -> i64 => wide(paramteer0001: 1)\n");
    }
    let checked = check(&[("m.hgl", &source)]);
    assert_eq!(checked.findings.len(), count);
    let first = &checked.findings[0];
    assert_eq!(first.notes, ["`wide` has a parameter `parameter0001`"]);
    let last = &checked.findings[count - 1];
    assert!(last.notes.is_empty(), "{:?}", last.notes);
}

/// So do reads beside a long name, which is no near one: counting its
/// characters is charged too (#5930).
#[test]
fn many_unknown_reads_beside_a_long_name_are_all_reported() {
    let long = "x".repeat(1 << 20);
    let mut source = format!("module m\nstruct Quote {{\n{long}: i64\ntotal: i64\n}}\n");
    let count = 1_000;
    for index in 0..count {
        source += &format!("const fn read{index:04}(q: Quote) -> i64 => q.totl\n");
    }
    let checked = check(&[("m.hgl", &source)]);
    assert_eq!(checked.findings.len(), count);
    let first = &checked.findings[0];
    assert_eq!(first.notes, ["`Quote` has a field `total`"]);
    let last = &checked.findings[count - 1];
    assert!(last.notes.is_empty(), "{:?}", last.notes);
}

/// One call with many unknown names is read once, whatever its callee has.
#[test]
fn many_unknown_names_of_one_call_are_all_reported() {
    let count = 2_000;
    let parameters: Vec<String> = (0..500)
        .map(|index| format!("parameter{index:04}: i64 = 1"))
        .collect();
    let arguments: Vec<String> = (0..count)
        .map(|index| format!("unheard{index:04}: 1"))
        .collect();
    let source = format!(
        "module m\nconst fn wide({}) -> i64 => parameter0000\n\
         const fn called() -> i64 => wide(paramteer0001: 1, {})\n",
        parameters.join(", "),
        arguments.join(", ")
    );
    let checked = check(&[("m.hgl", &source)]);
    assert_eq!(checked.findings.len(), count + 1);
    assert_eq!(
        checked.findings[0].notes,
        ["`wide` has a parameter `parameter0001`"]
    );
}

/// The reports of one call share what its spreads give.
#[test]
fn many_unknown_names_beside_a_wide_spread_are_all_reported() {
    let given: Vec<String> = (0..500)
        .map(|index| format!("given{index:04}: 1"))
        .collect();
    let unheard: Vec<String> = (0..1_000)
        .map(|index| format!("unheard{index:04}: 1"))
        .collect();
    let source = format!(
        "module m\n\
         const fn less(first: i64, second: i64 = 1) -> i64 => first - second\n\
         const fn through<...Ks>(rest: ...{{Ks}}) -> i64 => less(...rest, {})\n\
         const fn used() -> i64 => through({})\n",
        unheard.join(", "),
        given.join(", ")
    );
    let checked = check(&[("m.hgl", &source)]);
    let reports = checked.findings.iter();
    let unknown = reports.filter(|one| one.message.contains("`unheard"));
    assert_eq!(unknown.count(), 1_000);
}

/// A construction with many fields and many unknown labels near to them is read
/// once too.
#[test]
fn many_unknown_fields_of_one_construction_are_all_reported() {
    let count = 500;
    let lines = |line: &dyn Fn(usize) -> String| (0..count).map(line).collect::<Vec<_>>();
    let fields = lines(&|index| format!("field{index:04}: i64"));
    let given = lines(&|index| format!("field{index:04}: 1"));
    let unknown = lines(&|index| format!("feild{index:04}: 1"));
    let source = format!(
        "module m\nstruct Wide {{\n{}\nlast: i64\n}}\n\
         const fn made() -> Wide => Wide(lsat: 1, {}, {})\n",
        fields.join("\n"),
        given.join(", "),
        unknown.join(", ")
    );
    let checked = check(&[("m.hgl", &source)]);
    let notes = |written: &str| &report_of(&checked, written).notes;
    assert!(
        notes("lsat").contains(&"`Wide` has a field `last`".to_string()),
        "{:?}",
        notes("lsat")
    );
    assert!(notes("feild0001").is_empty(), "{:?}", notes("feild0001"));
    let labels = checked.findings.iter();
    let labels = labels.filter(|one| one.primary.starts_with("feild"));
    assert_eq!(labels.count(), count);
}
