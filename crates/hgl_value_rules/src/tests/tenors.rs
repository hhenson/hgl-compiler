//! The analyser and Rust target's tenor rules against the cases shared with
//! runtime/hgraph/tests/tenor_tests.cpp.

use super::whole;
use crate::Fault;
use crate::compare::CmpResult;
use crate::temporal::Date;
use crate::tenors::{Tenor, moved, same_month, weekend};
use Tenor::{BusinessDays, Moves};

const CASES: &str = include_str!("../../../../runtime/hgraph/tests/tenor_cases.inc");

fn tenor(raw: &str) -> Tenor {
    if let Some(count) = raw.strip_prefix('B') {
        BusinessDays(whole(count))
    } else {
        let (months, days) = raw.split_once(',').unwrap();
        Moves {
            months: whole(months),
            days: whole(days),
        }
    }
}

fn date(raw: &str) -> Date {
    Date::from_days(raw.parse().unwrap()).unwrap()
}

/// Compare raw counts independently of the TEN-9 conversion under test.
fn counts(value: Tenor) -> String {
    match value {
        BusinessDays(n) => format!("B{n}"),
        Moves { months, days } => format!("{months},{days}"),
    }
}

fn result_of(op: &str, a: &str, b: &str) -> Result<String, Fault> {
    Ok(match op {
        "add" => counts(tenor(a).plus(tenor(b))?),
        "sub" => counts(tenor(a).minus(tenor(b))?),
        "neg" => counts(tenor(a).negated()?),
        "mul" => counts(tenor(a).times(whole(b))?),
        // TEN-3, OPS-3: check the same conversion used by the compare_ native.
        "compare" => match CmpResult::from_order(tenor(a).partial_cmp(&tenor(b))) {
            CmpResult::Less => "less",
            CmpResult::Equivalent => "equivalent",
            CmpResult::Greater => "greater",
            CmpResult::Unordered => "unordered",
        }
        .into(),
        "convert" => tenor(a).to_string(),
        "business_days" => match tenor(a).business_days() {
            Some(n) => n.to_string(),
            None => "null".into(),
        },
        "moved" => moved(date(a), tenor(b))?.days().to_string(),
        "weekend" => weekend(date(a)).to_string(),
        "same_month" => same_month(date(a), date(b)).to_string(),
        _ => panic!("no operation `{op}`"),
    })
}

/// TEN-1 to TEN-5, TEN-8, TEN-9: check every operation in both parts of the table.
#[test]
fn the_shared_cases_hold() {
    let rows = super::check_operand_cases(
        CASES,
        &["neg", "convert", "business_days", "weekend"],
        |op, a, b| result_of(op, a, b).unwrap_or_else(|fault| fault.code().into()),
    );
    println!("{rows} shared tenor rows");
}

/// TYPE-17, TEN-3: even the two zeroes differ. The partial order drives all four relations.
#[test]
fn different_forms_and_crossed_counts_are_unordered() {
    let zero = Moves { months: 0, days: 0 };
    for other in [
        BusinessDays(0),
        Moves {
            months: 1,
            days: -1,
        },
    ] {
        assert_ne!(zero, other);
        assert_eq!(
            (zero < other, zero <= other, zero > other, zero >= other),
            (false, false, false, false)
        );
    }
}
