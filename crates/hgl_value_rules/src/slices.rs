//! What a slice of a row takes (IDX-10, EXPR-35): the natives of core's operator `slice`.
//!
//! ```text
//! the row's length, the step, the ends --[walk_of]--> the first position, how many
//! ```
//!
//! [`slice_str`] and [`slice_bytes`] then copy the elements taken, and [`slice_walk`]
//! gives the walk itself, from which core takes the entries of a list. The cases and their
//! order are those of `walk_of` in `runtime/hgraph/src/slices.cpp`.

use crate::Fault;

/// Core's enum `ClosedEnds`, in its order: which of the elements at the two ends a slice
/// takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosedEnds {
    /// The element at `begin` alone: the default.
    Begin,
    /// The element at `end` alone.
    End,
    /// Both.
    Both,
    /// Neither.
    Neither,
}

/// The positions that a slice takes: `first`, `first + step` and on, `count` of them. Each
/// is in the row. Of an empty slice both are 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Walk {
    first: i64,
    count: i64,
}

/// The walk of a slice of a row of `size` elements (EXPR-35, conditions 2 to 4). Any `i64`
/// is an end, and any but 0 a step. A step of 0 is a fault, of an empty row too.
fn walk_of(
    size: usize,
    step: i64,
    closed: ClosedEnds,
    begin: Option<i64>,
    end: Option<i64>,
) -> Result<Walk, Fault> {
    if step == 0 {
        return Err(Fault::OutOfRange);
    }
    let length = i64::try_from(size).map_err(|_| Fault::OutOfRange)?;
    if length == 0 {
        return Ok(Walk::default());
    }
    let up = step > 0;
    let takes_begin = matches!(closed, ClosedEnds::Begin | ClosedEnds::Both);
    let takes_end = matches!(closed, ClosedEnds::End | ClosedEnds::Both);
    // A sum of two numbers of opposite signs is in range.
    let from_start = |position: i64| {
        if position < 0 {
            position.wrapping_add(length)
        } else {
            position
        }
    };

    // Where the walk begins, and whether it leaves that element out: the one at the
    // position written alone.
    let mut first = if up { 0 } else { length - 1 };
    let mut leaves_out = false;
    if let Some(begin) = begin {
        let written = from_start(begin);
        let before = if up {
            written < 0
        } else {
            written > length - 1
        };
        if !before {
            first = written;
            leaves_out = !takes_begin;
        }
    }
    // The last position the walk may take. An end outside the row on the way back takes
    // nothing, and one beyond the way on is as none.
    let mut last = if up { length - 1 } else { 0 };
    if let Some(end) = end {
        let written = from_start(end);
        let nothing = if up {
            written < 0
        } else {
            written > length - 1
        };
        if nothing {
            return Ok(Walk::default());
        }
        let nearer = if up { written <= last } else { written >= last };
        if nearer {
            // It is in the row, so one step from it is in range.
            last = match (takes_end, up) {
                (true, _) => written,
                (false, true) => written.wrapping_sub(1),
                (false, false) => written.wrapping_add(1),
            };
        }
    }
    let none = if up { first > last } else { first < last };
    if none {
        return Ok(Walk::default());
    }
    // Both are in the row or one beyond it, so what is between them is in range, and so is
    // each position counted. The least `i64` has a size too, which no `i64` holds.
    let between = first.abs_diff(last);
    // Less than the length of the row, so one more is at most that.
    let mut count = ((between / step.unsigned_abs()) as i64).wrapping_add(1);
    if leaves_out {
        count -= 1;
        if count == 0 {
            return Ok(Walk::default());
        }
        // A second position is taken, so this is it, and it is in the row.
        first = first.wrapping_add(step);
    }
    Ok(Walk { first, count })
}

/// `slice_walk` of a list of `size` entries: the first position taken and how many are,
/// both 0 where none is.
pub fn slice_walk(
    size: usize,
    step: i64,
    closed: ClosedEnds,
    begin: Option<i64>,
    end: Option<i64>,
) -> Result<(i64, i64), Fault> {
    let walk = walk_of(size, step, closed, begin, end)?;
    Ok((walk.first, walk.count))
}

/// The positions of `walk`, in its order. None overflows: each is in the row.
fn positions(walk: Walk, step: i64) -> impl Iterator<Item = usize> {
    (0..walk.count).map(move |nth| walk.first.wrapping_add(nth.wrapping_mul(step)) as usize)
}

/// `slice_bytes`: the octets taken.
pub fn slice_bytes(
    data: &[u8],
    step: i64,
    closed: ClosedEnds,
    begin: Option<i64>,
    end: Option<i64>,
) -> Result<Vec<u8>, Fault> {
    let walk = walk_of(data.len(), step, closed, begin, end)?;
    if step == 1 {
        let first = walk.first as usize;
        return Ok(data[first..first + walk.count as usize].to_vec());
    }
    Ok(positions(walk, step).map(|at| data[at]).collect())
}

/// `slice_str`: the characters taken. A position counts Unicode scalar values.
pub fn slice_str(
    text: &str,
    step: i64,
    closed: ClosedEnds,
    begin: Option<i64>,
    end: Option<i64>,
) -> Result<String, Fault> {
    // Where each character is one octet, a position is where it is.
    if text.is_ascii() {
        let taken = slice_bytes(text.as_bytes(), step, closed, begin, end)?;
        return Ok(taken.into_iter().map(char::from).collect());
    }
    let walk = walk_of(text.chars().count(), step, closed, begin, end)?;
    if walk.count == 0 {
        return Ok(String::new());
    }
    let (first, count) = (walk.first as usize, walk.count as usize);
    // A stride beyond what a `usize` holds takes one character alone.
    let stride = usize::try_from(step.unsigned_abs()).unwrap_or(usize::MAX);
    if step > 0 {
        let from = text.chars().skip(first);
        return Ok(from.step_by(stride).take(count).collect());
    }
    // The first character taken is as many from the end as come after it.
    let after = text.chars().count() - 1 - first;
    let back = text.chars().rev().skip(after);
    Ok(back.step_by(stride).take(count).collect())
}
