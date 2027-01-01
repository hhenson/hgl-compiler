//! The walk of a slice, by the cases of `runtime/hgraph/tests/slices_tests.cpp`.

use crate::Fault;
use crate::slices::ClosedEnds::{self, Begin, Both, End, Neither};
use crate::slices::{slice_bytes, slice_str, slice_walk};

const ALL: [ClosedEnds; 4] = [Begin, End, Both, Neither];
const LEAST: i64 = i64::MIN;
const MOST: i64 = i64::MAX;

/// The ends and the steps around a row and at the limits of an `i64`.
const FAR_ENDS: [Option<i64>; 12] = [
    None,
    Some(LEAST),
    Some(LEAST + 1),
    Some(-7),
    Some(-6),
    Some(-1),
    Some(0),
    Some(5),
    Some(6),
    Some(7),
    Some(MOST - 1),
    Some(MOST),
];
const FAR_STEPS: [i64; 8] = [LEAST, LEAST + 1, -2, -1, 1, 2, MOST - 1, MOST];
const NEAR_STEPS: [i64; 6] = [-3, -2, -1, 1, 2, 3];

type Ends = (Option<i64>, Option<i64>);

/// The row 10, 11 and on, of `size` elements.
fn row_of(size: usize) -> Vec<i64> {
    (10..).take(size).collect()
}

/// The slice of a list as core's loop makes it. A position outside the row panics.
fn taken(row: &[i64], (begin, end): Ends, step: i64, closed: ClosedEnds) -> Vec<i64> {
    let (first, count) = slice_walk(row.len(), step, closed, begin, end).unwrap();
    (0..count)
        .map(|nth| row[usize::try_from(first + nth * step).unwrap()])
        .collect()
}

/// The rule in its plainest form, a step at a time and in numbers that cannot overflow.
fn walked(row: &[i64], (begin, end): Ends, step: i64, closed: ClosedEnds) -> Vec<i64> {
    let (size, up) = (row.len() as i128, step > 0);
    let from_start = |position: i64| {
        let position = i128::from(position);
        if position < 0 {
            position + size
        } else {
            position
        }
    };
    let mut at = if up { 0 } else { size - 1 };
    let mut skip = false;
    if let Some(begin) = begin.map(from_start) {
        at = if up {
            begin.max(0)
        } else {
            begin.min(size - 1)
        };
        skip = !matches!(closed, Begin | Both) && at == begin;
    }
    let mut out = Vec::new();
    while (0..size).contains(&at) {
        if let Some(stop) = end.map(from_start) {
            let passed = if up { at > stop } else { at < stop };
            if passed || (at == stop && !matches!(closed, End | Both)) {
                break;
            }
        }
        if !std::mem::take(&mut skip) {
            out.push(row[usize::try_from(at).unwrap()]);
        }
        at += i128::from(step);
    }
    out
}

/// The slices of rows of these sizes, by every pair of ends and every step, as one number.
fn number_of(
    sizes: &[usize],
    ends: &[Option<i64>],
    steps: &[i64],
    slice: impl Fn(&[i64], Ends, i64) -> Vec<i64>,
) -> i64 {
    const MODULUS: i64 = 1_000_003;
    let mut number = 7;
    for &size in sizes {
        for &begin in ends {
            for &end in ends {
                for &step in steps {
                    let part = slice(&row_of(size), (begin, end), step);
                    number = (number * 31 + part.len() as i64 + 1) % MODULUS;
                    for value in part {
                        number = (number * 31 + value) % MODULUS;
                    }
                }
            }
        }
    }
    number
}

/// The ends -6 to 6, and null first.
fn near_ends() -> Vec<Option<i64>> {
    std::iter::once(None).chain((-6..=6).map(Some)).collect()
}

/// EXPR-35, conditions 2 and 3: each number is what Python 3 gives for its own slices of the
/// same rows, in the same order.
#[test]
fn every_slice_takes_what_pythons_takes() {
    let slice = |row: &[i64], ends: Ends, step| taken(row, ends, step, Begin);
    let near = number_of(&[0, 1, 2, 3, 4, 5], &near_ends(), &NEAR_STEPS, slice);
    assert_eq!(near, 824_143);
    assert_eq!(number_of(&[0, 1, 6], &FAR_ENDS, &FAR_STEPS, slice), 184_489);
}

/// IDX-10: each `closed` is the plain walk, near the row and at both limits of `i64`, and a
/// text and octets are sliced as a list of their elements is.
#[test]
fn each_closed_is_the_plain_walk() {
    // A character of each length in UTF-8.
    let characters = ['a', 'é', '€', '😀', 'b', 'ß'];
    for closed in ALL {
        let same = |row: &[i64], ends: Ends, step| {
            let part = taken(row, ends, step, closed);
            assert_eq!(
                part,
                walked(row, ends, step, closed),
                "{row:?} {ends:?} {step}"
            );
            let (begin, end) = ends;
            let text = |row: &[i64]| -> String {
                row.iter()
                    .map(|&value| characters[(value - 10) as usize])
                    .collect()
            };
            let given = slice_str(&text(row), step, closed, begin, end);
            assert_eq!(given, Ok(text(&part)), "{row:?} {ends:?} {step}");
            let octets = |row: &[i64]| -> Vec<u8> { row.iter().map(|&of| of as u8).collect() };
            let given = slice_bytes(&octets(row), step, closed, begin, end);
            assert_eq!(given, Ok(octets(&part)), "{row:?} {ends:?} {step}");
            // Text of one octet to a character has a way of its own.
            let plain = String::from_utf8(octets(row)).unwrap();
            let given = slice_str(&plain, step, closed, begin, end);
            assert_eq!(given.unwrap().into_bytes(), octets(&part));
            part
        };
        number_of(&[0, 1, 2, 3, 4, 5], &near_ends(), &NEAR_STEPS, same);
        number_of(&[0, 1, 6], &FAR_ENDS, &FAR_STEPS, same);
    }
}

/// IDX-10: the element left out is that at the position written, and not the nearest one.
#[test]
fn closed_says_which_ends_are_taken() {
    let row = row_of(7);
    let ends = (Some(0), Some(6));
    for (closed, wanted) in [
        (Begin, vec![10, 12, 14]),
        (End, vec![12, 14, 16]),
        (Both, vec![10, 12, 14, 16]),
        (Neither, vec![12, 14]),
    ] {
        assert_eq!(taken(&row, ends, 2, closed), wanted, "{closed:?}");
    }
    assert_eq!(taken(&row_of(6), (Some(10), None), -2, End), [15, 13, 11]);
    assert_eq!(taken(&row_of(6), (None, None), 1, Neither), row_of(6));
}

/// The first position and the count of an empty slice are 0.
#[test]
fn an_empty_walk_is_two_zeros() {
    for (size, step, closed, begin, end) in [
        (6, 1, Begin, Some(3), Some(1)),
        (6, 1, End, Some(3), Some(3)),
        (6, 1, Begin, Some(99), None),
        (0, -1, Both, None, None),
    ] {
        assert_eq!(slice_walk(size, step, closed, begin, end), Ok((0, 0)));
    }
    assert_eq!(slice_walk(3, -2, Begin, None, None), Ok((2, 2)));
}

/// IDX-10: a step of 0 fails, of an empty row too.
#[test]
fn a_step_of_zero_fails() {
    for closed in ALL {
        for text in ["", "née"] {
            let (size, octets) = (text.chars().count(), text.as_bytes());
            let fault = Fault::OutOfRange;
            assert_eq!(slice_walk(size, 0, closed, None, None), Err(fault));
            assert_eq!(slice_str(text, 0, closed, None, None), Err(fault));
            assert_eq!(slice_bytes(octets, 0, closed, Some(1), Some(1)), Err(fault));
        }
    }
}

/// IDX-10: a position in a text counts characters.
#[test]
fn a_position_in_a_text_counts_characters() {
    for (text, begin, end, step, wanted) in [
        ("abcdef", Some(2), Some(5), 1, "cde"),
        ("abcdef", None, None, -2, "fdb"),
        ("née", None, Some(2), 1, "né"),
        ("a€😀b", Some(1), Some(3), 1, "€😀"),
        ("a€😀b", None, None, -1, "b😀€a"),
        ("a€😀b", None, None, 2, "a😀"),
        ("aé€", None, None, LEAST, "€"),
        ("a\0b", None, None, -1, "b\0a"),
    ] {
        let given = slice_str(text, step, Begin, begin, end);
        assert_eq!(given.as_deref(), Ok(wanted), "{text:?}");
    }
}
