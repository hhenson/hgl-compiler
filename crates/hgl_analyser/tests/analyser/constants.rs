//! The analyser against the rule on module constants (UNIT-13), and the
//! rules that name a constant: FN-1, GEN-8, TYPE-10. Each test cites its
//! rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::check;
use hgl_analyser::hir::ExprKind;

/// No lines.
const NONE: [&str; 0] = [];

/// UNIT-13: "A constant, `const name: T = expression`, names one
/// ordinary value of the type T. Its expression is a const expression
/// (EXPR-5) checked against T: of literals, enum members, constructors,
/// other constants, and calls of value functions and operators on
/// those ... It is referenced forward as any module declaration is
/// (UNIT-6)".
#[test]
fn a_constant_names_one_value_of_its_type() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "enum Side { buy, sell }\n",
            "struct Quote { bid: f64 }\n",
            "const fn doubled(value: i64) -> i64 => value * 2\n",
            "export const scale: i64 = 2\n",
            // Another constant, written after this one; an operator.
            "const first: i64 = 3 * late + 1\n",
            "const late: i64 = scale\n",
            "const side: Side = .buy\n",
            "const quote: Quote = Quote(bid: 1.0)\n",
            "const twice: i64 = doubled(scale)\n",
            "const wide: f64 = 1\n",
            "const pace: duration = 5m\n",
            "const names: list<str> = [\"a\", \"b\"]\n",
            "const none: i64? = null\n",
        ),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let module = checked.program.module("m").unwrap();
    // Each constant has the type it is written with, and its expression
    // read as a value of that type.
    let typed: Vec<String> = module
        .declarations
        .iter()
        .zip(&module.constants)
        .filter_map(|(declaration, value)| {
            let value = &value.as_ref()?.value;
            Some(format!("{}: {}", declaration.name, value.ty))
        })
        .collect();
    assert_eq!(
        typed,
        [
            "scale: i64",
            "first: i64",
            "late: i64",
            "side: Side",
            "quote: Quote",
            "twice: i64",
            "wide: f64",
            "pace: duration",
            "names: list<str>",
            "none: i64?",
        ]
    );
    // `late` is read by its name: a constant, of this module.
    let late = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == "late")
        .unwrap();
    let scale = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == "scale")
        .unwrap();
    assert!(matches!(
        module.constants[late].as_ref().unwrap().value.kind,
        ExprKind::Constant { declaration, .. } if declaration == scale
    ));
    // UNIT-3: it is private unless exported.
    assert!(module.declarations[scale].exported);
    assert!(!module.declarations[late].exported);
}

/// UNIT-13: "A constant is read by its name wherever an ordinary value
/// is. It is a constant expression where a `const` parameter requires
/// one (FN-1), and a compile-time constant where a generic value
/// argument (GEN-8) ... requires one." TYPE-10: a list's size is one
/// too. UNIT-2: an exported constant is imported as any declaration is.
#[test]
fn a_constant_is_read_wherever_a_value_or_a_constant_is() {
    let checked = check(&[
        (
            "m.hgl",
            concat!(
                "module m\n",
                "export const scale: i64 = 2\n",
                "export const size: i64 = scale + 1\n",
                "const hidden: i64 = 7\n",
            ),
        ),
        (
            "n.hgl",
            concat!(
                "module n\n",
                "use m::{scale, size}\n",
                "use m as other\n",
                // In a value function, and as a default.
                "const fn scaled(value: i64, by: i64 = scale) -> i64 => value * by * other::scale\n",
                // A list's size, and a generic value argument.
                "const fn sized(values: list<i64, size>) -> i64 => 1\n",
                "const fn count<const N: i64>(value: i64) -> i64 => value + N\n",
                "const fn uses() -> i64 => sized([1, 2, 3]) + count<size>(1)\n",
                // A generic value argument by name, and a tuple's index.
                "const fn kept<const N: i64>(values: list<i64, N>) -> i64 => 1\n",
                "const fn named() -> i64 => kept([1, 2, 3], N: size)\n",
                "const fn second(pair: tuple<str, i64>) -> i64 => pair[size - scale]\n",
                // What a `const` parameter takes, in a graph.
                "fn node(value: i64, const factor: i64) -> i64 {\n",
                "    when { return value * factor }\n",
                "}\n",
                "fn wired(value: i64) -> i64 => node(value, scale)\n",
                "test read {\n",
                "    assert scaled(1) == 4\n",
                "    assert eval wired(value: [1]) == [2]\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);

    let wrong = check(&[
        (
            "m.hgl",
            concat!(
                "module m\n",
                "export const size: i64 = 3\n",
                "const hidden: i64 = 7\n",
            ),
        ),
        (
            "n.hgl",
            concat!(
                "module n\n",
                "use m::{size}\n",
                // UNIT-2, UNIT-3: a constant that is not exported.
                "use m::{hidden}\n",
                "const fn sized(values: list<i64, size>) -> i64 => 1\n",
                // The size is the constant's value: 3.
                "const fn short() -> i64 => sized([1, 2])\n",
                // A constant is a value, and no type.
                "const fn typed(value: size) -> i64 => 1\n",
                // By name the size is 3 too, and a tuple's index is the
                // constant's value: 3 is past a pair's end.
                "const fn kept<const N: i64>(values: list<i64, N>) -> i64 => 1\n",
                "const fn named() -> i64 => kept([1, 2], N: size)\n",
                "const fn past(pair: tuple<str, i64>) -> i64 => pair[size]\n",
            ),
        ),
    ]);
    assert_eq!(
        wrong.summary(),
        [
            "n.hgl:3:9 module/import.private UNIT-2",
            "n.hgl:5:34 type/type.mismatch TYPE-10",
            "n.hgl:6:23 type/type.not_a_type UNIT-10",
            "n.hgl:8:33 type/type.mismatch TYPE-10",
            "n.hgl:9:53 type/tuple.index EXPR-7",
        ],
        "{}",
        wrong.report
    );
}

/// UNIT-13, GEN-6: a constant given as an operator's option is the
/// value a candidate's condition compares, as the same value written
/// out is.
#[test]
fn a_constant_given_as_an_option_selects_as_its_value_does() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const policy: ZeroPolicy = .error\n",
            "const fail: ZeroPolicy = .fail\n",
            // `.error` selects the candidate that gives a result, and
            // `.fail` the one that gives the number.
            "const fn checked(a: f64, b: f64) -> result<f64, error> => a /{zero: policy} b\n",
            "const fn failing(a: f64, b: f64) -> f64 => a /{zero: fail} b\n",
            // ERR-15: the f64 place takes the selected candidate's value
            // and raises its error, for either spelling of the policy.
            "const fn plain(a: f64, b: f64) -> f64 => a /{zero: policy} b\n",
            "const fn written(a: f64, b: f64) -> f64 => a /{zero: .error} b\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// UNIT-13: the expression is "checked against T ... It reads no
/// parameter, local, temporal value, or capability." The type is an
/// ordinary value type.
#[test]
fn a_constant_written_wrong_is_reported() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "fn beats() -> i64 => 1\n",
            // Another type than the one written.
            "const text: i64 = \"a\"\n",
            // A temporal value.
            "const temporal: i64 = beats()\n",
            // No ordinary value type: its expression is held to none.
            "const shaped: signal = 1\n",
            // A name nothing in a constant's scope binds.
            "const fn of(value: i64) -> i64 => value\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:19 type/type.mismatch EXPR-5",
            "m.hgl:4:23 function-kind/call.role FN-3",
            "m.hgl:5:15 type/type.not_ordinary TYPE-12",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-13: a constant is "a compile-time constant where a generic
/// value argument (GEN-8) ... requires one". Each constant is folded
/// once, however many name it: thirty that each name the last twice are
/// thirty folds, and not two to the thirtieth.
#[test]
fn a_constant_many_others_name_is_folded_once() {
    let mut source = String::from("module m\nconst c0: i64 = 1\n");
    for index in 1..=30 {
        let last = index - 1;
        source.push_str(&format!("const c{index}: i64 = c{last} - c{last} + 1\n"));
    }
    // Each comes to 1, so the size is 1.
    source.push_str("const fn sized(values: list<i64, c30>) -> i64 => 1\n");
    source.push_str("const fn right() -> i64 => sized([1])\n");
    source.push_str("const fn wrong() -> i64 => sized([1, 2])\n");
    let checked = check(&[("m.hgl", &source)]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:35:34 type/type.mismatch TYPE-10"],
        "{}",
        checked.report
    );

    // A chain of constants is followed however long it is: each is
    // worked out once, the ones it names first (UNIT-13). `d40` and
    // `d3` are each 2, so a list of one is given to neither.
    let mut chain = String::from("module m\nconst d0: i64 = 2\n");
    for index in 1..=40 {
        chain.push_str(&format!("const d{index}: i64 = d{}\n", index - 1));
    }
    chain.push_str("const fn far(values: list<i64, d40>) -> i64 => 1\n");
    chain.push_str("const fn near(values: list<i64, d3>) -> i64 => 1\n");
    chain.push_str("const fn uses() -> i64 => far([1]) + near([1])\n");
    let checked = check(&[("m.hgl", &chain)]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:45:31 type/type.mismatch TYPE-10",
            "m.hgl:45:43 type/type.mismatch TYPE-10",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-13: "its value depends on no constant that depends on it."
/// `constant.cycle`: "Constant whose value depends on itself; name".
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_constant_whose_value_depends_on_itself_is_reported() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            // Itself.
            "const own: i64 = own + 1\n",
            // Two of one another.
            "const left: i64 = right\n",
            "const right: i64 = left\n",
            // Through a function its expression calls, and through the
            // default of a struct it makes.
            "const looped: i64 = through()\n",
            "const fn through() -> i64 => looped\n",
            "const made: i64 = Held().value\n",
            "struct Held { value: i64 = made }\n",
            // A function that calls itself is no constant's cycle, and
            // one that reads a constant makes none.
            "const depth: i64 = 3\n",
            "const fn down(value: i64) -> i64 => if value > depth { down(value - 1) } else { value }\n",
            "const reached: i64 = down(9)\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:7 name/constant.cycle UNIT-13",
            "m.hgl:3:7 name/constant.cycle UNIT-13",
            "m.hgl:4:7 name/constant.cycle UNIT-13",
            "m.hgl:5:7 name/constant.cycle UNIT-13",
            "m.hgl:7:7 name/constant.cycle UNIT-13",
        ],
        "{}",
        checked.report
    );
    // FN-4: of a temporal and a value definition of one name, a
    // constant's expression calls the value one. The temporal one may
    // read the constant.
    let paired = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const answer: i64 = choose()\n",
            "const fn choose() -> i64 => 1\n",
            "fn choose() -> i64 => answer\n",
        ),
    )]);
    assert_eq!(paired.summary(), NONE, "{}", paired.report);

    // UNIT-8: a call reads the default of a parameter where it leaves
    // the parameter out, and of no other. What a default names is a
    // dependence of the calls that use it.
    let defaults = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            // Given by position, and by name: the default is not read.
            "const answer: i64 = choose(1)\n",
            "const fn choose(value: i64 = answer) -> i64 => value\n",
            "const named: i64 = pick(value: 1)\n",
            "const fn pick(value: i64 = named) -> i64 => value\n",
            // Left out: it is.
            "const left: i64 = take()\n",
            "const fn take(value: i64 = left) -> i64 => value\n",
            "const second: i64 = two(1)\n",
            "const fn two(first: i64, other: i64 = second) -> i64 => first + other\n",
            // A default that calls on, with its own argument left out.
            "const far: i64 = outer(1)\n",
            "const fn outer(value: i64, more: i64 = inner()) -> i64 => value + more\n",
            "const fn inner(value: i64 = far) -> i64 => value\n",
        ),
    )]);
    assert_eq!(
        defaults.summary(),
        [
            "m.hgl:6:7 name/constant.cycle UNIT-13",
            "m.hgl:8:7 name/constant.cycle UNIT-13",
            "m.hgl:10:7 name/constant.cycle UNIT-13",
        ],
        "{}",
        defaults.report
    );

    // OPS-2: a call of an operator, by its name or as a symbol, is of
    // the candidate its operands select. That candidate is what the
    // value is worked out through, and no other.
    let candidates = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "operator choose<T>(value: T) -> T\n",
            "impl const fn choose(value: i64) -> i64 => answer\n",
            "impl const fn choose(value: str) -> str => value\n",
            // The `i64` candidate reads `answer`: a cycle. The `str`
            // one does not, though it is of the same operator.
            "const answer: i64 = choose(1)\n",
            "const label: str = choose(\"a\")\n",
            // A symbol selects a candidate too.
            "struct Money { cents: i64 }\n",
            "impl const fn add_(lhs: Money, rhs: Money) -> Money => Money(cents: lhs.cents + total.cents)\n",
            "const total: Money = Money(cents: 1) + Money(cents: 2)\n",
            // `1 + 2` selects core's candidate, and not the one above.
            "const three: i64 = 1 + 2\n",
        ),
    )]);
    assert_eq!(
        candidates.summary(),
        [
            "m.hgl:5:7 name/constant.cycle UNIT-13",
            "m.hgl:9:7 name/constant.cycle UNIT-13",
        ],
        "{}",
        candidates.report
    );

    // GEN-8: a constant given as a generic value argument is read to
    // give it, in angle brackets or by name, and one written as a size
    // is read to have the type.
    let generic = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn identity<const N: i64>() -> i64 => N\n",
            "const fn kept<const N: i64>(values: list<i64, N>) -> i64 => N\n",
            "const bracketed: i64 = identity<bracketed>()\n",
            "const by_name: i64 = kept([1], N: by_name)\n",
            // The size of the parameter's type is the constant that the
            // call of the function is to give.
            "const fn sized(values: list<i64, wide>) -> i64 => 1\n",
            "const wide: i64 = sized([1])\n",
            // Given another constant, there is no cycle.
            "const plain: i64 = 2\n",
            "const fine: i64 = identity<plain>()\n",
        ),
    )]);
    assert_eq!(
        generic.summary(),
        [
            "m.hgl:4:7 name/constant.cycle UNIT-13",
            "m.hgl:5:7 name/constant.cycle UNIT-13",
            "m.hgl:7:7 name/constant.cycle UNIT-13",
        ],
        "{}",
        generic.report
    );

    // A size that names such a constant is not followed round it.
    let sized = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const left: i64 = right\n",
            "const right: i64 = left\n",
            "const fn sized(values: list<i64, left>) -> i64 => 1\n",
        ),
    )]);
    assert_eq!(
        sized.summary(),
        [
            "m.hgl:2:7 name/constant.cycle UNIT-13",
            "m.hgl:3:7 name/constant.cycle UNIT-13",
        ],
        "{}",
        sized.report
    );

    // GEN-5: an operator's candidates are found wherever they are
    // declared. So a value is worked out through a module that does not
    // import the constant's: `ops` imports nothing, and its `through`
    // selects the candidate `m` declares, which reads `answer`.
    let across = check(&[
        (
            "ops.hgl",
            concat!(
                "module ops\n",
                "export operator choose<T>(value: T) -> T\n",
                "export const fn through() -> i64 => choose(1)\n",
                // Read by `m` and reading nothing of it: no cycle.
                "export const base: i64 = 1\n",
            ),
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                // UNIT-3: an exported operator is public, and GEN-4: a candidate
                // binds it through a selective import.
                "use ops::{base, choose, through}\n",
                "impl const fn choose(value: i64) -> i64 => answer\n",
                "const answer: i64 = through()\n",
                "const above: i64 = base + 1\n",
            ),
        ),
    ]);
    assert_eq!(
        across.summary(),
        ["m.hgl:4:7 name/constant.cycle UNIT-13"],
        "{}",
        across.report
    );
    assert!(
        across.report.contains(
            "the value of `answer` depends on itself, through `choose` and `through` of `ops`"
        ),
        "{}",
        across.report
    );
}
/// UNIT-13 and TYPE-5: a constructor follows the selected defaults of
/// omitted fields when checking constant dependencies.
#[test]
fn only_omitted_fields_contribute_constructor_default_dependencies() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Own {\n    value: i64 = supplied\n    other: i64 = 9\n}\n",
            "const supplied: i64 = Own(value: 4).value\n",
            "abstract struct Parent { value: i64 = inherited }\n",
            "struct Child : Parent {}\n",
            "const inherited: i64 = Child(value: 5).value\n",
            "abstract struct Base { value: i64 = overridden }\n",
            "struct Override : Base { value = 11 }\n",
            "const overridden: i64 = Override().value\n",
            "struct Cycle { value: i64 = omitted }\n",
            "const omitted: i64 = Cycle().value\n",
            "abstract struct CycleBase { value: i64 = inherited_cycle }\n",
            "struct CycleChild : CycleBase {}\n",
            "const inherited_cycle: i64 = CycleChild().value\n",
            "abstract struct OverrideBase { value: i64 = 8 }\n",
            "struct OverrideCycle : OverrideBase { value = override_cycle }\n",
            "const override_cycle: i64 = OverrideCycle().value\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:7 name/constant.cycle UNIT-13",
            "m.hgl:17:7 name/constant.cycle UNIT-13",
            "m.hgl:20:7 name/constant.cycle UNIT-13",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-13, TYPE-5, FN-19: each concrete constructor call reads the
/// defaults of the fields its written and forwarded arguments leave out.
#[test]
fn packed_constructors_follow_omitted_field_defaults() {
    let checked = check(&[
        (
            "direct.hgl",
            concat!(
                "module direct\n",
                "struct Pt {\n    a: i64 = A\n    b: i64 = 0\n}\n",
                "const fn make<...Vs>(values: ...{Vs}) -> i64 => Pt(...values).a\n",
                "const A: i64 = make(b: 1)\n",
            ),
        ),
        (
            "forwarded.hgl",
            concat!(
                "module forwarded\n",
                "struct Pt {\n    a: i64 = A\n    b: i64 = 0\n}\n",
                "const fn make<...Vs>(values: ...{Vs}) -> i64 => Pt(...values).a\n",
                "const fn relay<...Vs>(values: ...{Vs}) -> i64 => make(...values)\n",
                "const A: i64 = relay(b: 2)\n",
            ),
        ),
        (
            "mixed.hgl",
            concat!(
                "module mixed\n",
                "struct Trio {\n    a: i64 = 8\n    b: i64 = B\n    c: i64 = 0\n}\n",
                "const fn choose<...Vs>(values: ...{Vs}) -> i64 => Trio(a: 1, ...values).b\n",
                "const fn relay<T>(value: T) -> i64 => choose(c: value)\n",
                "const B: i64 = relay(3)\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "direct.hgl:7:7 name/constant.cycle UNIT-13",
            "forwarded.hgl:8:7 name/constant.cycle UNIT-13",
            "mixed.hgl:9:7 name/constant.cycle UNIT-13",
        ],
        "{}",
        checked.report
    );
    for path in [
        "through `Pt` and `make`",
        "through `Pt` and `make` and `relay`",
        "through `Trio` and `choose` and `relay`",
    ] {
        assert!(checked.report.contains(path), "{}", checked.report);
    }
}

/// CTRL-16 and UNIT-13: only the selected pack arm contributes dependencies.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_constant_depends_only_on_the_selected_pack_arm() {
    let branch = "if Key in arg_keys(Ps) { items[Key] } else { Value }";
    let anonymous = format!("(fn() -> i64 => {branch})()");
    for body in [branch, anonymous.as_str()] {
        let source = |arguments| {
            format!(
                "module m\n\
                 const Key: i64 = 0\n\
                 const Value: i64 = pick({arguments})\n\
                 const fn pick<...Ps>(items: ...Ps) -> i64 => {body}\n"
            )
        };
        let present = check(&[("m.hgl", &source("7"))]);
        assert_eq!(present.summary(), NONE, "{}", present.report);
        let absent = check(&[("m.hgl", &source(""))]);
        assert_eq!(
            absent.summary(),
            ["m.hgl:3:7 name/constant.cycle UNIT-13"],
            "{}",
            absent.report
        );
    }
}

/// TYPE-5: giving a field bypasses its default even when another call of
/// the same function uses that default through a different pack shape.
#[test]
fn a_supplied_field_keeps_its_pack_shape_away_from_the_default() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Pt {\n    a: i64 = Provided\n    b: i64 = 0\n}\n",
            "const fn make<...Vs>(values: ...{Vs}) -> i64 => Pt(...values).a\n",
            "const Provided: i64 = make(a: 5, b: 1)\n",
            "const UsesDefault: i64 = make(b: 2)\n",
        ),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-8: a parameter or field default that needs itself is rejected at
/// its expression, through the function it calls or directly.
#[test]
fn a_default_which_needs_itself_is_reported_where_declared() {
    let checked = check(&[
        (
            "fields.hgl",
            concat!(
                "module fields\n",
                "struct Pt { a: i64 = make() }\n",
                "const fn make() -> i64 => Pt().a\n",
                "struct Direct { a: i64 = Direct().a }\n",
            ),
        ),
        (
            "parameters.hgl",
            concat!(
                "module parameters\n",
                "const fn first(value: i64 = again()) -> i64 => value\n",
                "const fn again() -> i64 => first()\n",
                "const fn direct(value: i64 = direct()) -> i64 => value\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "fields.hgl:2:22 name/default.cycle UNIT-8",
            "fields.hgl:4:26 name/default.cycle UNIT-8",
            "parameters.hgl:2:29 name/default.cycle UNIT-8",
            "parameters.hgl:4:30 name/default.cycle UNIT-8",
        ],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("the default of `a` in `Pt` depends on itself, through `make`")
    );
    assert!(
        checked
            .report
            .contains("the default of `value` in `first` depends on itself, through `again`")
    );
}

/// UNIT-8 and TYPE-5: a module constant that constructs the struct changes
/// nothing: the default is reported, whether the constructor that leaves
/// the field out is a call or a `{field: value}`, and through two structs
/// too (#2799: looking for an offset left out, LEX-12, never ended).
#[test]
fn a_constant_which_reads_a_cyclic_field_default_ends_in_a_report() {
    let checked = check(&[
        (
            "called.hgl",
            concat!(
                "module called\n",
                "struct Direct { a: i64 = Direct().a }\n",
                "const D: Direct = Direct()\n",
            ),
        ),
        (
            "indirect.hgl",
            concat!(
                "module indirect\n",
                "struct One { a: i64 = Two().b }\n",
                "struct Two { b: i64 = One().a }\n",
                "const D: One = One()\n",
            ),
        ),
        (
            "keyed.hgl",
            concat!(
                "module keyed\n",
                "struct Node {\n    a: i64 = 0\n    next: Node? = {a: 1}\n}\n",
                "const D: Node = {a: 2}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "called.hgl:2:26 name/default.cycle UNIT-8",
            "indirect.hgl:2:23 name/default.cycle UNIT-8",
            "indirect.hgl:3:23 name/default.cycle UNIT-8",
            "keyed.hgl:4:5 type/field.recursive TYPE-6",
            "keyed.hgl:4:19 name/default.cycle UNIT-8",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-8: a supplied field or parameter does not evaluate its default
/// even if the call comes back to its own declaration.
#[test]
fn supplied_arguments_break_the_path_through_a_default() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Kept { a: i64 = filled_field() }\n",
            "const fn filled_field() -> i64 => Kept(a: 9).a\n",
            "const fn defaulted(value: i64 = filled_parameter()) -> i64 => value\n",
            "const fn filled_parameter() -> i64 => defaulted(value: 11)\n",
            "test t {\n    assert Kept().a == 9\n    assert defaulted() == 11\n}\n",
        ),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-8 and TYPE-5: a concrete forwarded pack reads the default of
/// a field only if its keys leave that field out (FN-19).
#[test]
fn a_forwarded_pack_can_omit_a_cyclic_field_default() {
    let source = concat!(
        "module m\n",
        "struct Pt {\n",
        "    a: i64 = make(b: 1)\n",
        "    b: i64 = 0\n",
        "}\n",
        "const fn make<...Vs>(values: ...{Vs}) -> i64 => Pt(...values).a\n",
    );
    let omitted = check(&[("m.hgl", source)]);
    assert_eq!(
        omitted.summary(),
        ["m.hgl:3:14 name/default.cycle UNIT-8"],
        "{}",
        omitted.report
    );

    let filled = source.replace("make(b: 1)", "make(a: 5, b: 1)");
    let supplied = check(&[("m.hgl", &filled)]);
    assert_eq!(supplied.summary(), NONE, "{}", supplied.report);
}

/// UNIT-8 and UNIT-13 read dependencies in the written branches, even
/// when the condition prevents a branch from running.
#[test]
fn written_branches_supply_constant_and_default_dependencies() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const A: i64 = if false { A } else { 1 }\n",
            "struct Point { a: i64 = make() }\n",
            "const fn make() -> i64 => if false { Point().a } else { 1 }\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:7 name/constant.cycle UNIT-13",
            "m.hgl:3:25 name/default.cycle UNIT-8",
        ],
        "{}",
        checked.report
    );
}

/// A default's own cycle still rejects when a constant also depends on
/// itself through that default (UNIT-8, UNIT-13).
#[test]
fn a_default_cycle_can_share_a_dependency_with_a_constant_cycle() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Pt { a: i64 = again() + A }\n",
            "const fn again() -> i64 => Pt().a\n",
            "const A: i64 = Pt().a\n",
        ),
    )]);
    let mut found = checked.summary();
    found.sort();
    assert_eq!(
        found,
        [
            "m.hgl:2:22 name/default.cycle UNIT-8",
            "m.hgl:4:7 name/constant.cycle UNIT-13",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-13, GEN-16: a constant's value reads the candidate that answers
/// a requirement of a function its expression calls, where the body
/// calls it: by symbol or by name, in the function or one it passes the
/// requirement on to, and through that candidate's own requirement
/// (#2204).
#[test]
fn a_constant_cycle_through_a_required_operator_is_reported() {
    let shared = concat!(
        "module m\n",
        "struct S { x: i64 }\n",
        "operator sc<T>{by: i64 = 1}(a: T) -> T\n",
        "impl const fn add_(a: S, b: S) -> S => S(x: a.x + b.x + A)\n",
        "const fn twice<T>(a: T) -> T requires add_(T, T) -> T => a + a\n",
    );
    let through = |rest: &str| check(&[("m.hgl", &format!("{shared}{rest}"))]).judged();
    let independent = shared.replace(" + A)", ")");
    let control = format!("{independent}const A: i64 = twice(S(x: 1)).x\n");
    assert_eq!(check(&[("m.hgl", &control)]).summary(), NONE);
    let cycle = ["m.hgl:6:7 name/constant.cycle UNIT-13"];
    for rest in [
        "const A: i64 = twice(S(x: 1)).x\n",
        // The requirement called by name, and passed on by a relay.
        "const A: i64 = named(S(x: 1)).x\n\
         const fn named<T>(a: T) -> T requires add_(T, T) -> T => add_(a, a)\n",
        "const A: i64 = outer(S(x: 1)).x\n\
         const fn outer<T>(a: T) -> T requires add_(T, T) -> T => twice(a)\n",
        // In an anonymous function, and in a function given as an argument.
        "const A: i64 = inner(S(x: 1)).x\n\
         const fn inner<T>(a: T) -> T requires add_(T, T) -> T => (fn(v: T) => v + v)(a)\n",
        "const A: i64 = apply(twice, S(x: 1)).x\n\
         const fn apply(f: const fn(S) -> S, s: S) -> S => f(s)\n",
        // The candidate's own requirement.
        "const A: i64 = go([S(x: 1)])[0].x\n\
         impl const fn sc<T>{by: i64}(a: list<T>) -> list<T> requires add_(T, T) -> T => [a[0] + a[0]]\n\
         const fn go<T>(a: T) -> T requires sc(T) -> T => sc(a)\n",
        // A default of the candidate that the call leaves out.
        "const A: i64 = go(S(x: 1)).x\n\
         impl const fn sc{by: i64, more: i64 = A}(a: S) -> S => S(x: a.x + more)\n\
         const fn go<T>(a: T) -> T requires sc(T) -> T => sc(a)\n",
    ] {
        assert_eq!(through(rest), cycle, "{rest}");
    }
    for rest in [
        // A requirement that no body calls is not read.
        "const A: i64 = keep(S(x: 1)).x\n\
         const fn keep<T>(a: T) -> T requires add_(T, T) -> T => a\n",
        "const A: i64 = relay(S(x: 1)).x\n\
         const fn relay<T>(a: T) -> T requires add_(T, T) -> T => keep(a)\n\
         const fn keep<T>(a: T) -> T requires add_(T, T) -> T => a\n",
        // Another call of the function reads its own answer.
        "const A: i64 = 1\n\
         const B: i64 = twice(S(x: 1)).x + twice(2)\n",
        // An option the call gives is not read from its default.
        "const A: i64 = go(S(x: 1)).x\n\
         impl const fn sc{by: i64 = A}(a: S) -> S => S(x: a.x + by)\n\
         const fn go<T>(a: T) -> T requires sc(T) -> T => sc{by: 2}(a)\n",
    ] {
        assert_eq!(through(rest), NONE, "{rest}");
    }
}

/// UNIT-12, UNIT-13, TYPE-5: the key of a keyed literal read as a struct
/// names a field, and reads no constant of that name. A dictionary's key
/// does (EXPR-9), and so does a field's value (#2333).
#[test]
fn a_field_label_reads_no_constant() {
    let shared = "module m\nstruct S { a: i64 }\nconst fn f(s: S) -> i64 => s.a\n";
    let findings = |rest: &str| check(&[("m.hgl", &format!("{shared}{rest}"))]).summary();
    for rest in [
        "struct Limits { lot: i64 }\nconst limits: Limits = {lot: 5}\nconst lot: i64 = limits.lot\n",
        // UNIT-11, CORE-11: get is a prelude operator.
        "struct Outer { inner: S }\nconst fn read_inner<const O: Outer>() -> i64 => O.inner.a\nconst a: i64 = read_inner<{inner: {a: 5}}>()\n",
        "const a: S = {a: 1}\n",
        "const a: result<S, error> = ok({a: 1})\n",
        "const a: S = ({a: 1})\n",
        "const s: S = {a: 5}\nconst a: i64 = s.a\n",
        "const a: S = {a: b}\nconst b: i64 = 3\n",
        "const a: i64 = f({a: 1})\n",
        "const a: i64 = g()\nconst fn g() -> i64 {\n    let s: S = {a: 1}\n    return s.a\n}\n",
        "const a: i64 = g()\nconst fn g(s: S = {a: 1}) -> i64 => s.a\n",
        "struct T { s: S = {a: 1} }\nconst a: i64 = T().s.a\n",
        "const a: list<S> = [{a: 1}]\n",
        "const a: tuple<S, i64> = ({a: 1}, 2)\n",
        "const a: dict<str, S> = {\"k\": {a: 1}}\n",
        "const a: S = if true { {a: 1} } else { S(a: 2) }\n",
        "const a: bool = S(a: 1) == ({a: 1})\n",
        "const a: i64 = h(fn() => f({a: 1}))\nconst fn h(g: const fn() -> i64) -> i64 => g()\n",
        "const a: S = S(a: 1)\n",
    ] {
        assert_eq!(findings(rest), NONE, "{rest}");
    }
    let imported = check(&[
        (
            "lib.hgl",
            "module lib\nstruct S { a: i64 }\nexport const fn f() -> i64 {\n    let s: S = {a: 1}\n    return s.a\n}\nexport const a: i64 = f()\n",
        ),
        (
            "m.hgl",
            "module m\nuse lib::{a, f}\nconst value: i64 = a + f()\n",
        ),
    ]);
    assert_eq!(imported.summary(), NONE, "{}", imported.report);
    let cycle = |lines: &[usize]| {
        lines
            .iter()
            .map(|line| format!("m.hgl:{line}:7 name/constant.cycle UNIT-13"))
            .collect::<Vec<_>>()
    };
    for (rest, lines) in [
        // The value is a real read, beside a label that is none.
        ("const a: S = {a: b}\nconst b: i64 = a.a\n", &[4, 5][..]),
        ("const a: dict<str, i64> = {a: 1}\n", &[4]),
        (
            "const a: str = d({a: 1})\nconst fn d(m: dict<str, i64>) -> str => \"x\"\n",
            &[4],
        ),
        (
            "const a: str = d([a: 1])\nconst fn d(m: dict<str, i64>) -> str => \"x\"\n",
            &[4],
        ),
    ] {
        let found = findings(rest);
        for expected in cycle(lines) {
            assert!(found.contains(&expected), "{rest}: {found:?}");
        }
    }
}

/// UNIT-8, GEN-2d, GEN-6: the selected call or construction supplies
/// exactly the defaults it leaves out, including an operator's (#2334).
#[test]
fn a_default_reads_only_omitted_arguments() {
    for (header, omitted, given, location) in [
        (
            "operator scaled(x: i64, by: i64 = first()) -> i64\n\
             impl const fn scaled(x: i64, by: i64) -> i64 => x * by",
            "scaled(1)",
            "scaled(1, 2)",
            "2:35",
        ),
        (
            "operator scaled{by: i64 = first()}(x: i64) -> i64\n\
             impl const fn scaled{by: i64}(x: i64) -> i64 => x * by",
            "scaled(1)",
            "scaled{by: 2}(1)",
            "2:27",
        ),
        (
            "operator op(x: i64) -> i64\n\
             impl const fn op<const n: i64 = first()>(x: i64) -> i64 => n",
            "op(1)",
            "op(1, n: 2)",
            "3:33",
        ),
        (
            "operator op<const n: i64 = first()>(x: i64) -> i64\n\
             impl const fn op<const n: i64>(x: i64) -> i64 => n",
            "op(1)",
            "op<2>(1)",
            "2:28",
        ),
        (
            "operator op<const n: i64 = first()>(x: i64) -> i64\n\
             impl const fn op(x: i64) -> i64 => x",
            "op(1)",
            "op<2>(1)",
            "2:28",
        ),
        (
            "const fn width<const n: i64 = first()>() -> i64 => n",
            "width()",
            "width<2>()",
            "2:31",
        ),
        (
            "struct Box<const n: i64 = first()> { value: i64 = n }",
            "Box().value",
            "Box<2>().value",
            "2:27",
        ),
    ] {
        let findings = |call: &str| {
            let text = format!("module m\n{header}\nconst fn first() -> i64 => {call}\n");
            check(&[("m.hgl", &text)]).summary()
        };
        assert_eq!(
            findings(omitted),
            [format!("m.hgl:{location} name/default.cycle UNIT-8")],
            "{header}"
        );
        assert_eq!(findings(given), NONE, "{header}");
    }
}

/// UNIT-13, TYPE-7: a number can reach a constant through a call, and
/// implicit numbering depends on the preceding member (#2334).
#[test]
fn constants_read_selected_defaults_and_enum_numbers() {
    for rest in [
        "const depth: i64 = scaled(1)\n\
         operator scaled(x: i64, by: i64 = depth) -> i64\n\
         impl const fn scaled(x: i64, by: i64) -> i64 => x * by",
        "const depth: i64 = width()\n\
         const fn width<const n: i64 = first()>() -> i64 => n\n\
         const fn first() -> i64 => depth",
        "const depth: i64 = convert<i64>(Side(identity(\"buy\")))\nenum Side { buy = depth }\nconst fn identity(s: str) -> str => s",
        "const depth: i64 = convert<i64>(Side.buy)\nenum Side { buy = depth, sell }",
        "const depth: i64 = convert<i64>(Side.sell)\nenum Side { buy = first(), sell }\n\
         const fn first() -> i64 => depth",
    ] {
        let checked = check(&[("m.hgl", &format!("module m\n{rest}\n"))]);
        assert_eq!(
            checked.summary(),
            ["m.hgl:2:7 name/constant.cycle UNIT-13"],
            "{rest}"
        );
    }
    for number in ["(convert<i64>(Side.buy))", "first()"] {
        let text = format!(
            "module m\nenum Side {{ buy = {number} }}\n\
             const fn first() -> i64 => convert<i64>(Side.buy)\n"
        );
        assert_eq!(
            check(&[("m.hgl", &text)]).summary(),
            ["m.hgl:2:13 name/constant.cycle UNIT-13"]
        );
    }
    for rest in [
        "const depth: i64 = width<3>()\nconst fn width<const n: i64 = depth>() -> i64 => n",
        "const depth: i64 = convert<i64>(Side.sell) + 1\nenum Side { buy = depth, sell = 2 }",
    ] {
        assert_eq!(
            check(&[("m.hgl", &format!("module m\n{rest}\n"))]).summary(),
            NONE,
            "{rest}"
        );
    }
}

/// GEN-6g: an implementation's own generic default overrides the public one.
#[test]
fn a_candidate_override_does_not_read_the_public_default() {
    let checked = check(&[(
        "m.hgl",
        "module m\n\
        operator op<const n: i64 = first()>(x: i64) -> i64\n\
        impl const fn op<const n: i64 = 3>(x: i64) -> i64 => n\n\
        const fn first() -> i64 => op(1)\n",
    )]);
    assert_eq!(checked.judged(), NONE, "{}", checked.report);
}

/// UNIT-13, GEN-2d, FN-17, GEN-16: retain generic defaults when passing
/// a static callback or selecting an answer, including a nested answer.
#[test]
fn invoked_callbacks_and_answers_read_generic_defaults() {
    for (call, declarations) in [
        (
            "apply(wrapped)",
            "const fn width<const n: i64 = A>() -> i64 => n\n\
             const fn wrapped() -> i64 => width()\n\
             const fn apply(f: const fn() -> i64) -> i64 => f()",
        ),
        (
            "go(S(x: 1))",
            "struct S { x: i64 }\n\
             operator sc<T>(x: T) -> i64\n\
             impl const fn sc<const n: i64 = A>(x: S) -> i64 => n\n\
             const fn go<T>(x: T) -> i64 requires sc(T) -> i64 => sc(x)",
        ),
        (
            "go([S(x: 1)])",
            "struct S { x: i64 }\n\
             operator sc<T>(x: T) -> i64\n\
             impl const fn sc<const n: i64 = A>(x: S) -> i64 => n\n\
             operator outer<T>(x: T) -> i64\n\
             impl const fn outer<T>(x: list<T>) -> i64 requires sc(T) -> i64 => sc(x[0])\n\
             const fn go<T>(x: T) -> i64 requires outer(T) -> i64 => outer(x)",
        ),
    ] {
        let text = format!("module m\nconst A: i64 = {call}\n{declarations}\n");
        let checked = check(&[("m.hgl", &text)]);
        assert_eq!(
            checked.judged(),
            ["m.hgl:2:7 name/constant.cycle UNIT-13"],
            "{}",
            checked.report
        );
        // Passing the same target without invoking it reads no default.
        let independent = text
            .replace("=> f()", "=> 3")
            .replace("=> sc(x)", "=> 3")
            .replace("=> outer(x)", "=> 3");
        let checked = check(&[("m.hgl", &independent)]);
        assert_eq!(checked.judged(), NONE, "{}", checked.report);
    }
}

/// UNIT-8, UNIT-13, GEN-16: the omitted expression uses the same
/// requirement bindings as the body, only when selected.
#[test]
fn only_an_omitted_argument_invokes_its_defaults_requirement() {
    let findings = |call: &str| {
        let text = format!(
            "module m\nconst A: i64 = {call}\n\
            operator make<T>() -> T\n\
            impl const fn make() -> i64 => A\n\
            const fn pick<T>(input: T, fallback: T = make<T>()) -> T requires make() -> T => fallback\n"
        );
        check(&[("m.hgl", &text)]).judged()
    };
    assert_eq!(
        findings("pick(1)"),
        ["m.hgl:2:7 name/constant.cycle UNIT-13"]
    );
    assert_eq!(findings("pick(1, 2)"), NONE);
}

/// GEN-13, GEN-5: the resolved generic slot must accept the default's
/// result even when the constant reader cannot evaluate its calls.
#[test]
fn an_unfolded_generic_default_must_fit_its_place() {
    for value in ["two()", "two() + 1"] {
        let text = format!(
            "module m\n\
            const fn two() -> i64 => 2\n\
            operator hold<V, O>(value: V) -> O\n\
            impl const fn hold<T, const fallback: T = {value}>(value: T) -> T => fallback\n\
            const fn fits() -> i64 => hold(1)\n\
            const fn bad() -> str => hold(\"a\")\n"
        );
        let checked = check(&[("m.hgl", &text)]);
        assert_eq!(
            checked.summary(),
            ["m.hgl:6:26 operator/operator.no_candidate GEN-5"],
            "{}",
            checked.report
        );
    }
}

/// FN-17, GEN-8, UNIT-13: an explicit reference may supply the operator
/// default before selecting its implementation.
#[test]
fn a_callback_reference_keeps_its_public_omissions() {
    let findings = |reference: &str| {
        let text = format!(
            "module m\nconst A: i64 = apply({reference}, 1)\n\
            operator op<T, const n: i64 = A>(x: T) -> i64\n\
            impl const fn op<const n: i64>(x: i64) -> i64 => n\n\
            const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n"
        );
        check(&[("m.hgl", &text)]).judged()
    };
    assert_eq!(
        findings("op<i64>"),
        ["m.hgl:2:7 name/constant.cycle UNIT-13"]
    );
    assert_eq!(findings("op<i64, 2>"), NONE);
}

/// GEN-6g, GEN-16, UNIT-8 and UNIT-13: an omitted default invokes the
/// selected requirement in the scope that wrote it. Its edge belongs to
/// the initializer, so a cycle through only functions still names it.
#[test]
fn required_answers_are_reads_of_the_selected_default() {
    for (pick, supplied) in [
        (
            "const fn pick<T>(input: T, fallback: T = make<T>()) -> T requires make() -> T => fallback",
            "pick(1, 2)",
        ),
        (
            "operator pick<T>{fallback: T = make<T>()}(input: T) -> T requires make() -> T\n\
          impl const fn pick{fallback: i64}(input: i64) -> i64 => fallback",
            "pick{fallback: 2}(1)",
        ),
    ] {
        let findings = |entry: &str, body: &str| {
            let text = format!(
                "module m\noperator make<T>() -> T\nimpl const fn make() -> i64 => {body}\n{pick}\n{entry}\n"
            );
            check(&[("m.hgl", &text)]).judged()
        };
        let line = 5 + pick.matches('\n').count();
        assert_eq!(
            findings("const A: i64 = pick(1)", "A"),
            [format!("m.hgl:{line}:7 name/constant.cycle UNIT-13")],
            "{pick}"
        );
        assert_eq!(
            findings(&format!("const A: i64 = {supplied}"), "A"),
            NONE,
            "{pick}"
        );
        let column = pick.find("make<T>").unwrap() + 1;
        assert_eq!(
            findings("", "pick(1)"),
            [format!("m.hgl:4:{column} name/default.cycle UNIT-8")],
            "{pick}"
        );
        assert_eq!(findings("", supplied), NONE, "{pick}");
    }
}

/// GEN-7, GEN-16, UNIT-8 and UNIT-13: relaying evidence preserves the
/// public arguments and the location of the initializer using it.
#[test]
fn relayed_requirements_keep_default_reads() {
    for (pick, requirement, supplied) in [
        (
            "const fn pick<T>(input: T, fallback: T = make<T>()) -> T requires make() -> T => fallback",
            "make() -> T",
            "pick(v, v)",
        ),
        (
            "operator pick<T>{fallback: T = make<T>()}(input: T) -> T requires make() -> T\nimpl const fn pick{fallback: i64}(input: i64) -> i64 => fallback",
            "pick(T) -> T",
            "pick{fallback: v}(v)",
        ),
    ] {
        let findings = |call: &str, body: &str, entry: &str| {
            let text = format!(
                "module m\noperator make<T>() -> T\nimpl const fn make() -> i64 => {body}\n{pick}\nconst fn relay<T>(v: T) -> T requires {requirement} => {call}\n{entry}\n"
            );
            check(&[("m.hgl", &text)]).judged()
        };
        let entry = "const A: i64 = relay(1)";
        let line = 6 + pick.matches('\n').count();
        assert_eq!(
            findings("pick(v)", "A", entry),
            [format!("m.hgl:{line}:7 name/constant.cycle UNIT-13")],
            "{pick}"
        );
        assert_eq!(findings(supplied, "A", entry), NONE, "{pick}");
        let column = pick.find("make<T>").unwrap() + 1;
        assert_eq!(
            findings("pick(v)", "relay(1)", ""),
            [format!("m.hgl:4:{column} name/default.cycle UNIT-8")],
            "{pick}"
        );
        assert_eq!(findings(supplied, "relay(1)", ""), NONE, "{pick}");
    }
}

/// GEN-13, GEN-6g: an unfolded call sees the types of sibling options.
#[test]
fn unfolded_defaults_read_sibling_types() {
    for inherited in [false, true] {
        let findings = |ty: &str, value: &str| {
            let defaults = format!("<const flag: {ty} = {value}, const n: i64 = take(flag)>");
            let (public, own) = if inherited {
                (defaults, format!("<const flag: {ty}, const n: i64>"))
            } else {
                (String::new(), defaults)
            };
            let text = format!(
                "module m\nconst fn take(x: i64) -> i64 => x\noperator hold{public}(x: i64) -> i64\nimpl const fn hold{own}(x: i64) -> i64 => n\nconst fn use_it() -> i64 => hold(1)\n"
            );
            check(&[("m.hgl", &text)]).judged()
        };
        assert_eq!(findings("i64", "1"), NONE);
        assert_eq!(
            findings("bool", "true"),
            ["m.hgl:5:29 operator/operator.no_candidate GEN-5"]
        );
    }
}

/// GEN-7, GEN-16, UNIT-8: both omitted initializers lie on the path
/// back to the implementation of the forwarded requirement.
#[test]
fn nested_stated_defaults_report_both_initializers() {
    let findings = |outer: &str, inner: &str| {
        let text = format!(
            "module m\noperator make<T>() -> T\n\
            impl const fn make() -> i64 => outer<i64>({outer})\n\
            const fn inner<T>(x: T = make<T>()) -> T requires make() -> T => x\n\
            const fn outer<T>(y: T = inner<T>({inner})) -> T requires make() -> T => y\n"
        );
        check(&[("m.hgl", &text)]).judged()
    };
    assert_eq!(
        findings("", ""),
        [
            "m.hgl:4:26 name/default.cycle UNIT-8",
            "m.hgl:5:26 name/default.cycle UNIT-8"
        ]
    );
    assert_eq!(findings("1", ""), NONE);
    assert_eq!(
        findings("", "make<T>()"),
        ["m.hgl:5:26 name/default.cycle UNIT-8"]
    );
}

/// GEN-8, GEN-13: the explicit argument in a generic default is read
/// with the inferred type of the selected candidate.
#[test]
fn projected_default_calls_use_the_inferred_type() {
    let text = "module m\n\
        const fn identity<T>(x: T) -> T => x\n\
        operator hold<V>(value: V) -> i64\n\
        impl const fn hold<T, const n: i64 = identity<T>(1)>(value: T) -> i64 => n\n\
        const fn fits() -> i64 => hold(1)\n\
        const fn bad() -> i64 => hold(\"a\")\n";
    let checked = check(&[("m.hgl", text)]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:26 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// GEN-16, UNIT-8: a configuration default retains the public options
/// of a required call, even when no concrete call enters the relay.
#[test]
fn open_required_default_in_an_uncalled_relay() {
    let text = "module m\n\
        const fn two() -> i64 => 2\n\
        operator pick<T, const n: i64 = two()>{by: i64 = 1}(v: T) -> T\n\
        const fn relay<T>(v: T) -> T requires pick(T) -> T => pick(v)\n";
    let checked = check(&[("m.hgl", text)]);
    assert_eq!(checked.judged(), NONE, "{}", checked.report);
}

/// UNIT-13, ERR-9, NUM-3/4/9/10/11/12, OPS-1. Only a zero divisor
/// becomes result data. Invalid tolerances fail even on equal inputs.
#[test]
fn required_operator_failures() {
    let checked = common::module(
        r#"const BAD: result<i64, error> = -9223372036854775808 //{zero: .error} -1
const DIV: f64 = 1.0 /{zero: .fail} 0.0
const EQ: bool = 1.0 =={abs: -1.0} 1.0
const NE: bool = 1 !={rel: (1.0 / 0.0)} 2
const S: str = "x" * -1
const T: str = -1 * "x"
const REM: result<i64, error> = -9223372036854775808 %{zero: .error} -1
const ZERO: result<i64, error> = 1 //{zero: .error} 0
const EMPTY: str = "x" * 0
const POLICY: ZeroPolicy = .fail
const NAMED: f64 = 1.0 /{zero: POLICY} -0.0
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:33 type/constant.failure UNIT-13",
            "m.hgl:3:18 type/constant.failure UNIT-13",
            "m.hgl:4:18 type/constant.failure UNIT-13",
            "m.hgl:5:18 type/constant.failure UNIT-13",
            "m.hgl:6:16 type/constant.failure UNIT-13",
            "m.hgl:7:16 type/constant.failure UNIT-13",
            "m.hgl:12:20 type/constant.failure UNIT-13",
        ],
        "{}",
        checked.report
    );
}

/// GEN-8c, NUM-1/12, OPS-2. Each argument must evaluate to true.
#[test]
fn required_operator_values() {
    let checked = common::module(
        "struct Flag<const B: bool> { x: i64 }
const fn flag<const B: bool>() -> bool => B
const fn f() -> bool => flag<((7.0 // 0.0) == (1.0 / 0.0))>()
const fn g() -> bool => flag<(@2024-02-29 < @2024-03-01)>()
const fn a(x: Flag<(@09:30 < @09:31)>) -> Flag<true> => x
const fn b(x: Flag<(@2024-03-01T01:00+02:00 < @2024-03-01T00:00Z)>) -> Flag<true> => x
const fn c(x: Flag<((7.0 % (1.0 / 0.0)) == 7.0)>) -> Flag<true> => x
const fn d(x: Flag<(1.0 =={abs: 0.25} 1.25)>) -> Flag<true> => x
const fn e(x: Flag<(1 !={rel: 0.1} 2)>) -> Flag<true> => x
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-13, EXPR-2, ERR-9. An unused list with an uncomputed string
/// still permits the reader to find an independent failure in the body.
#[test]
fn an_uncomputed_element_does_not_hide_a_call_failure() {
    let checked = common::module(
        r#"const fn supplied(xs: list<str>, n: i64) -> i64 => 1 // n
const fn defaulted(n: i64, xs: list<str> = ["x" * 2]) -> i64 => 1 // n
const fn local(n: i64) -> i64 {
    let xs = ["x" * 2]
    return 1 // n
}
const A: i64 = supplied(["x" * 2], 0)
const B: i64 = defaulted(0)
const C: i64 = local(0)
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:16 type/constant.failure UNIT-13",
            "m.hgl:9:16 type/constant.failure UNIT-13",
            "m.hgl:10:16 type/constant.failure UNIT-13",
        ],
        "{}",
        checked.report
    );
}

/// GEN-8c, EXPR-10, NUM-3: both spellings admit the same computed option.
#[test]
fn a_value_call_supplies_a_division_policy() {
    let checked = common::module(
        "const fn policy() -> ZeroPolicy => .fail\n\
         const fn divide(x: f64, y: f64) -> f64 => x /{zero: policy()} y\n\
         const fn named(x: f64, y: f64) -> f64 => div_(x, y, zero: policy())\n",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// NUM-3, UNIT-13, ERR-9. Evaluate the policy itself before applying it.
#[test]
fn computed_and_failing_zero_policies() {
    let checked = common::module(
        "const fn policy() -> ZeroPolicy => .fail\n\
         const POLICIES: list<ZeroPolicy> = [.fail]\n\
         const A: f64 = 1.0 /{zero: policy()} 0.0\n\
         const B: f64 = 1.0 /{zero: POLICIES[1]} 2.0\n",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:16 type/constant.failure UNIT-13",
            "m.hgl:5:16 type/constant.failure UNIT-13",
        ],
        "{}",
        checked.report
    );
}

/// OPS-1, ERR-9. A negative count fails even without the inner text.
#[test]
fn repetition_checks_the_count_before_materializing_the_text() {
    let checked = common::module(
        "const A: str = (\"x\" * 2) * -1\n\
         const B: str = -1 * (2 * \"x\")\n",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:16 type/constant.failure UNIT-13",
            "m.hgl:3:16 type/constant.failure UNIT-13",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-6, EXPR-20, ERR-9. Only plain connectives skip the right side.
#[test]
fn configured_connectives_evaluate_both_operands() {
    let checked = common::module(
        "impl const fn and_{lenient: bool}(lhs: bool, rhs: bool) -> bool => lhs && rhs\n\
         impl const fn or_{lenient: bool}(lhs: bool, rhs: bool) -> bool => lhs || rhs\n\
         const A: bool = false &&{lenient: true} (1.0 /{zero: .fail} 0.0 > 0.0)\n\
         const B: bool = true ||{lenient: true} (1.0 /{zero: .fail} 0.0 > 0.0)\n\
         const C: bool = false && (1.0 /{zero: .fail} 0.0 > 0.0)\n\
         const D: bool = true || (1.0 /{zero: .fail} 0.0 > 0.0)\n",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:17 type/constant.failure UNIT-13",
            "m.hgl:5:17 type/constant.failure UNIT-13",
        ],
        "{}",
        checked.report
    );
}

/// FN-1, NUM-3, UNIT-13. A field can supply the zero policy.
#[test]
fn division_reads_the_zero_policy_from_a_constant_field() {
    let checked = common::module(
        "struct Settings { policy: ZeroPolicy }\n\
         const S: Settings = Settings(policy: ZeroPolicy.fail)\n\
         const BAD: f64 = 1.0 /{zero: S.policy} 0.0\n",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:18 type/constant.failure UNIT-13"],
        "{}",
        checked.report
    );
}
