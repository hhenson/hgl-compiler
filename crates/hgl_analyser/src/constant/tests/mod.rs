//! Tests for how constants are read, combined and compared.

use super::*;
use crate::hir::{CalendarDate, ClockTime, Temporal};
use crate::type_facts::{from_instant, same_temporal};

/// EXPR-9, GEN-7l: canonical ordering can put the symbolic key first
/// even when it was written last. Substitution must respect source order.
#[test]
fn a_local_key_keeps_the_last_written_value_after_substitution() {
    use ConstantValue::{Int, Parameter, Tuple};

    let mut sources = hgl_source::SourceMap::new();
    let file = sources.add("m.hgl", "M 1 x").unwrap();
    let at = |start| Location::new(file, hgl_source::Span::new(start, start + 1));
    let parameter = Parameter {
        name: "M".into(),
        at: at(0),
    };
    let fixed = Tuple(vec![Int(1), Int(9)]);
    let local = Tuple(vec![parameter, Int(7)]);
    for (entries, first_local, last) in [
        (vec![fixed.clone(), local.clone()], false, 7),
        (vec![local, fixed], true, 9),
    ] {
        let origins = vec![
            EntryOrigin {
                at: at(2),
                local: first_local,
            },
            EntryOrigin {
                at: at(4),
                local: !first_local,
            },
        ];
        let pending = Keyed::Key.collection(entries, origins, None);
        let given = |slot| (slot == at(0)).then_some(Int(1));
        assert!(!fails_when_given(&pending, &given));
        let placed = pending.substituted(&given);
        let expected = ConstantValue::dictionary(vec![Tuple(vec![Int(1), Int(last)])], Vec::new());
        assert_eq!(placed.same(&expected), Some(true), "{placed:?}");
    }
}

/// EXPR-7, EXPR-9, UNIT-13: worked-out octets permit both duplicate
/// resolution and lookup without a textual key for the payload.
#[test]
fn a_dictionary_with_octets_settles_and_can_be_read() {
    use ConstantValue::{Int, Tuple};

    let mut sources = hgl_source::SourceMap::new();
    let file = sources.add("m.hgl", "x 1").unwrap();
    let origin = |start| EntryOrigin {
        at: Location::new(file, hgl_source::Span::new(start, start + 1)),
        local: start == 0,
    };
    let data = parts::with_octets(
        ConstantValue::Named {
            module: 0,
            declaration: 0,
            offset_left_out: false,
            shape: None,
            nullable: false,
            alias: None,
        },
        crate::octets::Octets::of("PING"),
    );
    let entry = Tuple(vec![Int(1), data.clone()]);
    let dict = Keyed::Key.collection(
        vec![entry.clone(), entry.clone()],
        vec![origin(0), origin(2)],
        None,
    );
    let expected = ConstantValue::dictionary(vec![entry], Vec::new());
    assert_eq!(dict.entries().count(), 1);
    assert_eq!(dict.same(&expected), Some(true));
    assert!(
        matches!(dict.entry(&Int(1)), parts::Selected::Value(value) if value.same(&data) == Some(true))
    );
}

/// EXPR-9, UNIT-13: a pending set has no write order. Its size can
/// still change, so comparison with a singleton waits for substitution.
#[test]
fn pending_sets_can_match_before_their_size_is_known() {
    use ConstantValue::{Int, Parameter};

    let mut sources = hgl_source::SourceMap::new();
    let file = sources.add("m.hgl", "M x 1").unwrap();
    let at = |start| Location::new(file, hgl_source::Span::new(start, start + 1));
    let member = Parameter {
        name: "M".into(),
        at: at(0),
    };
    let set = |x, one| {
        Keyed::Member.collection(
            vec![member.clone(), Int(1)],
            vec![
                EntryOrigin {
                    at: at(x),
                    local: true,
                },
                at(one).into(),
            ],
            None,
        )
    };
    let left = set(2, 4);
    let right = set(4, 2);
    assert_eq!(left.same(&right), Some(true));
    assert_eq!(left.equals(&right), Some(true));
    let single = ConstantValue::set(vec![Int(1)], Vec::new());
    assert_eq!(left.same(&single), None);
    assert_eq!(single.equals(&left), None);
    assert_eq!(
        left.substituted(&|_| Some(Int(1))).same(&single),
        Some(true)
    );
    assert_eq!(
        left.substituted(&|_| Some(Int(2))).same(&single),
        Some(false)
    );
}

/// EXPR-9, TYPE-1, UNIT-13: compare the writes in source order,
/// independently of where each sequence starts.
#[test]
fn opposite_writes_do_not_prove_a_duplicate_set_member() {
    use ConstantValue::{Int, Parameter, Tuple};

    let mut sources = hgl_source::SourceMap::new();
    let file = sources.add("m.hgl", "M x x x x").unwrap();
    let at = |start| Location::new(file, hgl_source::Span::new(start, start + 1));
    let key = Parameter {
        name: "M".into(),
        at: at(0),
    };
    let dict = |first, last, start| {
        Keyed::Key.collection(
            vec![
                Tuple(vec![key.clone(), Int(first)]),
                Tuple(vec![key.clone(), Int(last)]),
            ],
            vec![
                EntryOrigin {
                    at: at(start),
                    local: true,
                },
                EntryOrigin {
                    at: at(start + 2),
                    local: true,
                },
            ],
            None,
        )
    };
    let left = dict(7, 9, 2);
    let identical = dict(7, 9, 6);
    assert_eq!(left.same(&identical), Some(true));
    assert_eq!(left.equals(&identical), Some(true));
    let right = dict(9, 7, 6);
    assert_eq!(left.same(&right), None);
    assert_eq!(left.equals(&right), None);
    let set = Keyed::Member.told_apart(vec![left, right], Vec::new(), None);
    let placed = set.substituted(&|_| Some(Int(1)));
    assert!(
        matches!(placed, ConstantValue::Set(values, _) if values.len() == 2 && values[0].same(&values[1]) == Some(false))
    );
}

/// EXPR-9, ERR-9, GEN-8c: braces that repeat a member or a key once a field
/// in them is read fail the comparison around them, unless `||` skips it.
#[test]
fn a_repeat_read_late_is_not_folded_away() {
    use BinaryOperator::{Add, Equal, Or};
    use ConstantValue::{Bool, Int, Str};

    let mut sources = hgl_source::SourceMap::new();
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let source = "module m\nstruct Held {\n    text: str\n    n: i64\n}\n\
                  const H: Held = Held(text: \"x\", n: 1)\n";
    let file = sources.add("m.hgl", source).unwrap();
    let program = crate::tests::analyse_files(&sources, &[file], &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let held = ConstantValue::Named {
        module: 0,
        declaration: program.modules[0].scope["H"][0],
        offset_left_out: false,
        shape: None,
        nullable: false,
        alias: None,
    };
    let field = |name: &str| {
        ConstantValue::Field(Box::new(held.clone()), name.to_string(), Default::default())
    };
    let text = |text: &str| Str(text.to_string());
    let binary =
        |operator, left, right| ConstantValue::Binary(operator, Box::new(left), Box::new(right));
    let braces = |kind: Keyed, parts: Vec<ConstantValue>| {
        let at = |start| Location::new(file, hgl_source::Span::new(start, start + 1));
        let places = (0..)
            .map(at)
            .take(parts.len())
            .map(EntryOrigin::from)
            .collect();
        kind.collection(parts, places, None)
    };
    let set = |parts| braces(Keyed::Member, parts);
    let entry = |key, value| ConstantValue::Tuple(vec![key, Int(value)]);
    let dict = |parts| braces(Keyed::Key, parts);
    let next = || binary(Add, field("n"), Int(1));

    for (repeats, left) in [
        (set(vec![field("text"), text("x")]), set(vec![text("x")])),
        (set(vec![field("n"), Int(1)]), set(vec![Int(1)])),
        (set(vec![next(), Int(2)]), set(vec![Int(2)])),
        (
            dict(vec![entry(field("text"), 1), entry(text("x"), 1)]),
            dict(vec![entry(text("x"), 1)]),
        ),
    ] {
        let compared = binary(Equal, repeats, left);
        let folded =
            fold_instance_operation(compared.clone(), &program, &Constants::default(), None);
        assert!(
            matches!(folded, ConstantValue::Binary(Equal, ..)),
            "{folded:?}"
        );
        let known = (&program, &Constants::default());
        let unvalued = unvalued_when_given(&compared, &|_| None, known, None);
        assert!(matches!(unvalued, Some(Unvalued::Repeats(_))));
        let skipped = binary(Or, Bool(true), compared);
        assert_eq!(
            fold_instance_operation(skipped, &program, &Constants::default(), None)
                .same(&Bool(true)),
            Some(true)
        );
    }
    let apart = binary(
        Equal,
        set(vec![field("text"), text("y")]),
        set(vec![text("x"), text("y")]),
    );
    assert_eq!(
        fold_instance_operation(apart, &program, &Constants::default(), None).same(&Bool(true)),
        Some(true)
    );
}

/// ERR-9, EXPR-9: only the report of the same pair accounts for a repeat, and
/// a repeat that is reported accounts for no other failure.
#[test]
fn a_reported_repeat_hides_no_other_fault() {
    use ConstantValue::{Int, Tuple};

    let mut sources = hgl_source::SourceMap::new();
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let file = sources.add("m.hgl", "module m\n").unwrap();
    let program = crate::tests::analyse_files(&sources, &[file], &mut diagnostics);
    let constants = Constants::default();
    let span = |start, end| Location::new(file, hgl_source::Span::new(start, end));
    let at = |start| span(start, start + 1);
    let argument = span(0, 50);
    let set = |first, again| {
        let origins = vec![at(first).into(), at(again).into()];
        ConstantValue::Set(vec![Int(1), Int(1)], origins)
    };
    let fails = |value: &ConstantValue, reports: &[Diagnostic]| {
        fails_beside_repeats(value, (&program, &constants), None, &|repeated| {
            repeated.reported_in(reports, argument)
        })
    };
    let one = Keyed::Member.report(at(10), at(12));
    let two = Keyed::Member.report(at(20), at(22));

    let pair = Tuple(vec![set(10, 12), set(20, 22)]);
    assert!(fails(&pair, &[]));
    assert!(fails(&pair, std::slice::from_ref(&one)));
    assert!(fails(&pair, std::slice::from_ref(&two)));
    assert!(!fails(&pair, &[one.clone(), two.clone()]));
    let repeats = |value: &ConstantValue, reports: &[Diagnostic]| -> Vec<_> {
        let reported = |repeated: &Repeated| repeated.reported_in(reports, argument);
        (unreported_repeats(value, (&program, &constants), None, &reported).iter())
            .map(|repeated| repeated.places)
            .collect()
    };
    let (first, second) = ((at(10), at(12)), (at(20), at(22)));
    assert_eq!(repeats(&pair, &[]), [first, second]);
    assert_eq!(repeats(&pair, std::slice::from_ref(&one)), [second]);
    // So can two members of one set each repeat another one.
    let origins = [10, 12, 20, 22].map(|start| EntryOrigin::from(at(start)));
    let twice = ConstantValue::Set(vec![Int(1), Int(1), Int(2), Int(2)], origins.to_vec());
    assert_eq!(repeats(&twice, &[]), [first, second]);
    assert_eq!(repeats(&twice, std::slice::from_ref(&one)), [second]);
    assert!(fails(&twice, std::slice::from_ref(&one)));
    assert!(!fails(&twice, &[one.clone(), two.clone()]));

    let division = ConstantValue::Binary(
        BinaryOperator::FloorDivide,
        Box::new(Int(4)),
        Box::new(Int(0)),
    );
    let mixed = Tuple(vec![set(10, 12), division]);
    assert!(fails(&mixed, std::slice::from_ref(&one)));

    // A report of a third entry shares only the first place with this pair.
    let repeated = Repeated {
        kind: Keyed::Member,
        places: (at(10), at(12)),
    };
    let third = Keyed::Member.report(at(10), at(14));
    assert!(!repeated.reported_in(&[third], argument));
    // EXPR-1: the report can name the entry with its grouping.
    let grouped = Keyed::Member.report(at(10), span(11, 14));
    assert!(repeated.reported_in(&[grouped], argument));
    // The form placed at the call names both as related places.
    let (code, why) = Unvalued::Repeats(repeated).for_a_call();
    let call = crate::error(Category::Type, code, span(0, 60), why, "GEN-8");
    assert!(!repeated.reported_in(std::slice::from_ref(&call), argument));
    assert!(repeated.reported_in(&[repeated.placed_in(call.clone())], argument));
    // Of sets in a set, the report of the outer pair is not that of an inner
    // one, whose members both stand in one outer entry, nor the reverse.
    for entries in [(span(9, 14), span(20, 25)), (span(2, 7), span(9, 14))] {
        let outer = Repeated {
            kind: Keyed::Member,
            places: entries,
        };
        for report in [
            outer.placed_in(call.clone()),
            Keyed::Member.report(entries.0, entries.1),
        ] {
            assert!(outer.reported_in(std::slice::from_ref(&report), argument));
            assert!(!repeated.reported_in(&[report], argument));
        }
        for report in [repeated.placed_in(call.clone()), one.clone()] {
            assert!(!outer.reported_in(&[report], argument));
        }
    }
}

/// TYPE-17, TEN-1, TEN-2: each count folds independently, including
/// subtraction of the least count and either order of a scaling.
#[test]
fn tenor_counts_fold() {
    use crate::hir::Tenor::{BusinessDays, Moves};
    use BinaryOperator::{Add, Multiply, Subtract};
    use ConstantValue::{Int, Tenor};

    let moves = |months, days| Tenor(Moves { months, days });
    let by = moves(3, -2);
    let business = Tenor(BusinessDays(i64::MIN));
    for (folded, expected) in [
        (combined(Add, &by, &moves(-4, 7)), moves(-1, 5)),
        (
            combined(Subtract, &business, &business),
            Tenor(BusinessDays(0)),
        ),
        (negated_or_not(UnaryOperator::Negate, &by), moves(-3, 2)),
        (combined(Multiply, &by, &Int(-2)), moves(-6, 4)),
        (
            combined(Multiply, &Int(0), &business),
            Tenor(BusinessDays(0)),
        ),
    ] {
        assert_eq!(folded.same(&expected), Some(true), "{folded:?}");
    }
}

/// TEN-2: mixed forms and overflows have no constant value.
#[test]
fn tenor_faults_stay_unevaluated() {
    use crate::hir::Tenor::{BusinessDays, Moves};
    use BinaryOperator::{Add, Multiply, Subtract};
    use ConstantValue::{Int, Tenor, Unevaluated};

    let by = Tenor(Moves {
        months: 1,
        days: i64::MAX,
    });
    let least = Tenor(BusinessDays(i64::MIN));
    for folded in [
        combined(Add, &by, &least),
        combined(Subtract, &least, &by),
        combined(Add, &by, &by),
        combined(Subtract, &least, &Tenor(BusinessDays(1))),
        negated_or_not(UnaryOperator::Negate, &least),
        combined(Multiply, &by, &Int(2)),
        combined(Multiply, &Int(-1), &least),
    ] {
        assert!(matches!(folded, Unevaluated), "{folded:?}");
    }
}

fn datetime(hour: u8, offset: i16) -> Temporal {
    Temporal {
        date: Some(CalendarDate {
            year: 2024,
            month: 1,
            day: 1,
        }),
        time: Some(ClockTime {
            hour,
            minute: 0,
            second: 0,
            microsecond: 0,
        }),
        offset: Some(offset),
        zone: None,
    }
}

/// TYPE-2: a `datetime` is a UTC instant: one hour at `+01:00` is
/// midnight UTC, and the key says so.
#[test]
fn a_datetime_is_its_instant() {
    let at_one = datetime(1, 60);
    let at_midnight = datetime(0, 0);
    assert_eq!(same_temporal(&at_one, &at_midnight), Some(true));
    assert_eq!(same_temporal(&datetime(1, 0), &at_midnight), Some(false));
    assert_eq!(
        ConstantValue::Temporal(at_one).key(),
        ConstantValue::Temporal(at_midnight).key()
    );
}

/// The instant of a date and back again, across a leap day.
#[test]
fn an_instant_reads_back() {
    let leap = Temporal {
        date: Some(CalendarDate {
            year: 2024,
            month: 2,
            day: 29,
        }),
        time: Some(ClockTime {
            hour: 23,
            minute: 59,
            second: 1,
            microsecond: 7,
        }),
        offset: Some(0),
        zone: None,
    };
    assert_eq!(from_instant(instant(&leap).unwrap()), leap);
    let first = datetime(0, 0);
    assert_eq!(from_instant(instant(&first).unwrap()), first);
}

/// NUM-2: "Mixed numeric comparison must not first round an i64
/// operand to f64": 2^53 + 1 is more than the `f64` 2^53.
#[test]
fn a_mixed_comparison_is_exact() {
    let compare = |operator, whole: i64, real: f64| {
        combined(
            operator,
            &ConstantValue::Int(whole),
            &ConstantValue::Float(real),
        )
        .key()
    };
    let yes = Some("true".to_string());
    let no = Some("false".to_string());
    assert_eq!(
        compare(
            BinaryOperator::Equal,
            9_007_199_254_740_993,
            9_007_199_254_740_992.0
        ),
        no
    );
    assert_eq!(
        compare(
            BinaryOperator::Greater,
            9_007_199_254_740_993,
            9_007_199_254_740_992.0
        ),
        yes
    );
    assert_eq!(compare(BinaryOperator::Equal, 1, 1.0), yes);
    assert_eq!(compare(BinaryOperator::Less, 1, 1.5), yes);
    assert_eq!(compare(BinaryOperator::Less, -2, -1.5), yes);
    assert_eq!(
        compare(BinaryOperator::Less, i64::MAX, 9_223_372_036_854_775_808.0),
        yes
    );
    assert_eq!(
        compare(BinaryOperator::Greater, i64::MIN, f64::NEG_INFINITY),
        yes
    );
    assert_eq!(
        compare(
            BinaryOperator::NotEqual,
            i64::MIN,
            -9_223_372_036_854_775_808.0
        ),
        no
    );
}

/// OPS-10: a duration times or divided by an `f64` is the exact
/// result rounded to the microsecond, a tie to the even one. The
/// cases are those of the runtime library
/// (`runtime/hgraph/tests/temporal_tests.cpp`), so that a constant
/// has the value its expression has when the program runs.
#[test]
fn a_duration_is_scaled_by_a_fraction_exactly() {
    const S: i64 = 1_000_000;
    let tiny = f64::from_bits(1);
    for (count, factor, product) in [
        (10 * S, 0.5, Some(5 * S)),
        (1, 0.5, Some(0)),
        (3, 0.5, Some(2)),
        (5, 0.5, Some(2)),
        (-3, 0.5, Some(-2)),
        (3, -0.5, Some(-2)),
        (-5, -0.5, Some(2)),
        // No tie: the `f64` 0.1 is a little more than a tenth.
        (5, 0.1, Some(1)),
        (S, 1.5, Some(1_500_000)),
        (1, tiny, Some(0)),
        (i64::MIN, tiny, Some(0)),
        (1, -0.0, Some(0)),
        (i64::MIN, 1.0, Some(i64::MIN)),
        (i64::MAX, 1.0, Some(i64::MAX)),
        (1, 2f64.powi(62), Some(1 << 62)),
        (S, f64::INFINITY, None),
        (0, f64::NAN, None),
        (i64::MIN, -1.0, None),
        (1, 2f64.powi(63), None),
        (-1, 2f64.powi(63), Some(i64::MIN)),
        (S, 1e300, None),
    ] {
        assert_eq!(
            scaled_duration(count, factor),
            product,
            "{count} * {factor}"
        );
    }
    for (count, divisor, quotient) in [
        (5 * S, 2.0, Some(2_500_000)),
        (3, 2.0, Some(2)),
        (1, 3.0, Some(0)),
        (1, 1e300, Some(0)),
        (-3, 0.5, Some(-6)),
        (1, 2f64.powi(-62), Some(1 << 62)),
        (i64::MIN, 1.0, Some(i64::MIN)),
        (i64::MAX, 2f64.powi(63), Some(1)),
        (i64::MIN, 2f64.powi(64), Some(0)),
        (0, tiny, Some(0)),
        (1, 2f64.powi(-63), None),
        (S, tiny, None),
        (S, f64::INFINITY, None),
        (S, f64::NAN, None),
        (5 * S, 0.0, None),
        (5 * S, -0.0, None),
    ] {
        assert_eq!(
            divided_duration(count, divisor),
            quotient,
            "{count} / {divisor}"
        );
    }
}

/// NUM-1: floor division rounds toward negative infinity, and the
/// modulo has the divisor's sign. The examples are NUM's own:
/// `-7 // 3` is `-3` and `-7 % 3` is `2`.
#[test]
fn integer_division_floors() {
    let divided = |left: i64, right: i64| {
        (
            combined(
                BinaryOperator::FloorDivide,
                &ConstantValue::Int(left),
                &ConstantValue::Int(right),
            )
            .key(),
            combined(
                BinaryOperator::Modulo,
                &ConstantValue::Int(left),
                &ConstantValue::Int(right),
            )
            .key(),
        )
    };
    let text =
        |quotient: &str, remainder: &str| (Some(quotient.to_string()), Some(remainder.to_string()));
    assert_eq!(divided(-7, 3), text("-3", "2"));
    assert_eq!(divided(7, -3), text("-3", "-2"));
    assert_eq!(divided(-7, -3), text("2", "-1"));
    assert_eq!(divided(7, 3), text("2", "1"));
    assert_eq!(divided(7, 0), (None, None));
    // The least `i64` floor-divided by -1 does not fit; its remainder
    // is 0.
    assert_eq!(divided(i64::MIN, -1), (None, Some("0".to_string())));
}

/// UNIT-13: "The same value is not `==` ...: `-0.0` and `0.0` are
/// two constants, though `-0.0 == 0.0`, and any two NaNs, `0.0 / 0.0`
/// among them, are one constant, though `==` holds for no NaN."
/// GEN-3: "`requires k == 0.0` holds where `k` is `-0.0`."
#[test]
fn the_same_constant_is_not_the_languages_equality() {
    use ConstantValue as V;
    let (zero, minus_zero) = (V::Float(0.0), V::Float(-0.0));
    let (nan, other_nan) = (V::Float(f64::NAN), V::Float(-f64::NAN));
    assert_eq!(zero.same(&minus_zero), Some(false));
    assert_eq!(zero.equals(&minus_zero), Some(true));
    assert_eq!(nan.same(&other_nan), Some(true));
    assert_eq!(nan.equals(&other_nan), Some(false));
    let listed = |value: &V| V::List(vec![value.clone()]);
    assert_eq!(listed(&zero).same(&listed(&minus_zero)), Some(false));
    assert_eq!(listed(&zero).equals(&listed(&minus_zero)), Some(true));
    // One text for one constant, which names its instance.
    assert_ne!(zero.key(), minus_zero.key());
    assert_eq!(nan.key(), other_nan.key());
}

/// TYPE-10, UNIT-13: repeated references to each lower row make a
/// linear number of checks, even with a fixed size at the bottom.
#[test]
fn shared_rows_are_checked_once_per_expected_position() {
    let program = Program::default();
    let named = |declaration, items| ConstantValue::Named {
        module: 0,
        declaration,
        shape: collection_shape(ConstantValue::List(items)),
        offset_left_out: false,
        nullable: false,
        alias: None,
    };
    let list = |element, count: Option<i64>| Type::List {
        element: Box::new(element),
        size: count.map(|n| crate::types::Constant {
            text: n.to_string(),
            value: ConstantValue::Int(n),
        }),
    };
    let leaf = named(0, vec![ConstantValue::Null]);
    let ty = Type::Scalar(Scalar::I64);
    let both = ConstantValue::Tuple(vec![leaf.clone(), leaf.clone()]);
    let different = Type::Tuple(vec![list(ty.clone(), Some(1)), list(ty.clone(), Some(2))]);
    assert!(matches!(
        sizes_hold(&both, &different, &program),
        Err(Fault::Mismatch(_))
    ));

    for count in [None, Some(1)] {
        let mut row = leaf.clone();
        let mut expected = list(ty.clone(), count);
        for level in 1..=30 {
            row = named(level, vec![row.clone(), row]);
            expected = list(expected, None);
        }
        let mut checked = HashSet::new();
        assert!(check_sizes(&row, &expected, &program, &mut checked).is_ok());
        assert_eq!(checked.len(), 31);
    }
}

/// EXPR-6, GEN-13: `key_parameters` follows constant substitution's branch
/// selection, skipping short-circuited operands and unselected `Choice` arms.
#[test]
fn key_parameters_skips_short_circuited_operands_and_unselected_choice_arms() {
    use ConstantValue::{Binary, Bool, Choice, Int, Parameter};

    let mut sources = hgl_source::SourceMap::new();
    let file = sources.add("m.hgl", "N M").unwrap();
    let at_n = Location::new(file, hgl_source::Span::new(0, 1));
    let at_m = Location::new(file, hgl_source::Span::new(2, 3));
    let param_n = Parameter {
        name: "N".into(),
        at: at_n,
    };
    let param_m = Parameter {
        name: "M".into(),
        at: at_m,
    };
    let n_eq_zero = Binary(BinaryOperator::Equal, Box::new(param_n), Box::new(Int(0)));
    let skipped = Choice(Box::new([
        Binary(
            BinaryOperator::And,
            Box::new(Bool(false)),
            Box::new(n_eq_zero.clone()),
        ),
        param_m.clone(),
        Int(0),
    ]));
    assert!(key_parameters(&skipped).is_empty());

    let live = Choice(Box::new([
        Binary(
            BinaryOperator::And,
            Box::new(Bool(true)),
            Box::new(n_eq_zero),
        ),
        param_m,
        Int(0),
    ]));
    assert_eq!(key_parameters(&live), HashSet::from([at_n, at_m]));
}
