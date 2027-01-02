//! What an untried key and the number of arguments say of each other.
//!
//! Part of [`super`]. An index counts from one end of its pack (GEN-17a), so
//! the key that selects an argument is as many as stand between that argument
//! and the end. With a pack of unknown length there, that is a sum of the
//! pack's length. Each use of one key gives such sums, and no single use says
//! that two of them have no common key. So they are kept as [`Tie`]s, and
//! [`some_offsets_fit`] asks for all of them at once.

use crate::read::lengths::common_divisor;

/// The untried keys are told apart by their place among the trials.
pub(super) type Key = usize;

/// A number that grows evenly with another, `n`: `fixed + times * n`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Even {
    /// What it is where `n` is 0.
    pub(super) fixed: i128,
    /// How much it grows with each one more of `n`.
    pub(super) times: i128,
}

impl Even {
    /// The sum of both. `None` past the greatest number, as for the others.
    pub(super) fn plus(self, other: Even) -> Option<Even> {
        Some(Even {
            fixed: self.fixed.checked_add(other.fixed)?,
            times: self.times.checked_add(other.times)?,
        })
    }

    /// This with `more` added, whatever `n` is.
    pub(super) fn and(self, more: i128) -> Option<Even> {
        self.plus(Even {
            fixed: more,
            times: 0,
        })
    }

    /// This number where its `n` is `inner`, which grows with another.
    pub(super) fn of(self, inner: Even) -> Option<Even> {
        Even {
            fixed: self.times.checked_mul(inner.fixed)?,
            times: self.times.checked_mul(inner.times)?,
        }
        .and(self.fixed)
    }
}

/// An end of a list, from which an index counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Side {
    Front,
    Back,
}

/// The one place of a list that an untried key selects: between it and the
/// end at `side` stand as many as the key's offset, `less` taken away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Selected {
    /// The untried key that selects the place.
    pub(super) key: Key,
    /// The end from which the key counts.
    pub(super) side: Side,
    /// By the number of arguments in the list.
    pub(super) less: Even,
}

/// A bound on the offset of a key, by the number of arguments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Tie {
    /// The untried key whose offset is bounded.
    pub(super) key: Key,
    /// Whether the offset is at least `bound`, or else at most.
    pub(super) least: bool,
    /// The bound, where `n` is the number of arguments in the list.
    pub(super) bound: Even,
}

/// How many ties one choice holds (GEN-13). One left out asks less, so what
/// is ruled out without it is ruled out with it.
const TIES: usize = 16;

/// Adds those of `more` that are not among `ties`.
pub(super) fn tie(ties: &mut Vec<Tie>, more: &[Tie]) {
    for one in more {
        if ties.len() < TIES && !ties.contains(one) {
            ties.push(*one);
        }
    }
}

/// A [`Tie`] by the lengths of the packs that the type names.
#[derive(Clone, PartialEq)]
pub(super) struct Bound {
    /// The untried key whose offset is bounded.
    pub(super) key: Key,
    /// Whether the offset is at least the bound, or else at most.
    pub(super) least: bool,
    /// The bound where each pack is empty.
    pub(super) fixed: i128,
    /// How often each pack's length counts; one past the end counts not.
    pub(super) times: Vec<i128>,
}

/// A sum of the unknowns, each as often as `times` says, is at least `least`.
#[derive(Clone)]
pub(super) struct Row {
    times: Vec<i128>,
    least: i128,
}

/// How many rows are held at once, and how many unknowns a row may have
/// (GEN-13).
const ROWS: usize = 128;

impl Row {
    /// The row with a common divisor of its counts taken out. The unknowns
    /// are whole numbers, so what the sum must reach is rounded up.
    fn new(times: Vec<i128>, least: i128) -> Row {
        let sizes = times.iter().map(|one| one.unsigned_abs());
        // The divisor of counts that are all the least `i128` is no `i128`.
        // Such a row stays as it is, which says the same.
        let divisor = match i128::try_from(sizes.fold(0, common_divisor)) {
            Ok(divisor) if divisor > 1 => divisor,
            _ => return Row { times, least },
        };
        let over = i128::from(least.rem_euclid(divisor) != 0);
        Row {
            times: times.iter().map(|one| one / divisor).collect(),
            least: least.div_euclid(divisor) + over,
        }
    }

    /// The row that `packs` lengths and the offset of a key meet by `bound`,
    /// with `keys` offsets behind the lengths.
    pub(super) fn bound(bound: &Bound, packs: usize, keys: usize) -> Option<Row> {
        let sign = if bound.least { 1 } else { -1 };
        let mut times = vec![0; packs + keys];
        for (own, &count) in times.iter_mut().zip(&bound.times) {
            *own = count.checked_mul(-sign)?;
        }
        *times.get_mut(packs + bound.key)? = sign;
        Some(Row::new(times, bound.fixed.checked_mul(sign)?))
    }

    /// The rows of a sum that is from `least` to `most`, of `unknowns`.
    pub(super) fn between(
        counts: &[u64],
        unknowns: usize,
        least: i128,
        most: Option<i128>,
    ) -> Vec<Row> {
        let row = |sign: i128, least: i128| {
            let mut times = vec![0; unknowns];
            for (own, &count) in times.iter_mut().zip(counts) {
                *own = sign * i128::from(count);
            }
            Row::new(times, least)
        };
        let mut rows = vec![row(1, least)];
        rows.extend(most.map(|most| row(-1, -most)));
        rows
    }

    /// What both rows say with the unknown at `at` taken out, which counts
    /// for it in this one and against it in `other`.
    fn without(&self, other: &Row, at: usize) -> Option<Row> {
        let (one, two) = (other.times[at].checked_neg()?, self.times[at]);
        let sum =
            |own: i128, others: i128| one.checked_mul(own)?.checked_add(two.checked_mul(others)?);
        let times = self.times.iter().zip(&other.times);
        let times: Option<Vec<i128>> = times.map(|(&own, &others)| sum(own, others)).collect();
        Some(Row::new(times?, sum(self.least, other.least)?))
    }
}

/// False where no numbers meet all of `rows`.
///
/// Each unknown is taken out in turn: what is at least one sum and at most
/// another says that the first is at most the second (Fourier and Motzkin).
/// The offset of a key counts once in each tie, so it goes before a length
/// that counts more often: what is then left is still rounded.
/// True says only that none of this rules the rows out: between whole numbers
/// there may be none, and past the limit nothing is told. The concrete
/// instance then checks its key (GEN-13). The `rows` are read one by one, so
/// none is made once the limit is passed.
pub(super) fn some_offsets_fit(rows: impl IntoIterator<Item = Row>) -> bool {
    let mut held: Vec<Row> = Vec::new();
    for row in rows {
        if row.times.len() > ROWS {
            return true;
        }
        if !hold(&mut held, row) {
            return false;
        }
        if held.len() > ROWS {
            return true;
        }
    }
    loop {
        let Some(unknowns) = held.first().map(|row| row.times.len()) else {
            return true;
        };
        let pairs = |at: usize| {
            let (up, down) = (
                held.iter().filter(|row| row.times[at] > 0).count(),
                held.iter().filter(|row| row.times[at] < 0).count(),
            );
            // Nothing is lost between whole numbers where the unknown counts
            // once in each row of one side, so such a one is first.
            let exact = held.iter().all(|row| row.times[at] <= 1)
                || held.iter().all(|row| row.times[at] >= -1);
            (up + down > 0).then_some((!exact, up * down, at))
        };
        let Some((_, _, at)) = (0..unknowns).filter_map(pairs).min() else {
            return true;
        };
        let (with, mut left): (Vec<Row>, Vec<Row>) =
            held.into_iter().partition(|row| row.times[at] != 0);
        let (up, down): (Vec<Row>, Vec<Row>) = with.into_iter().partition(|row| row.times[at] > 0);
        for one in &up {
            for other in &down {
                let Some(row) = one.without(other, at) else {
                    return true;
                };
                if !hold(&mut left, row) {
                    return false;
                }
                if left.len() > ROWS {
                    return true;
                }
            }
        }
        held = left;
    }
}

/// Adds `row` to those `held`, of two with one sum the one that asks more.
/// False where the row has no unknown and does not hold.
fn hold(held: &mut Vec<Row>, row: Row) -> bool {
    if row.times.iter().all(|&count| count == 0) {
        return row.least <= 0;
    }
    match held.iter_mut().find(|own| own.times == row.times) {
        Some(own) => own.least = own.least.max(row.least),
        None => held.push(row),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{Bound, Even, ROWS, Row, some_offsets_fit};

    /// A bound on the offset of the only key.
    fn bound(least: bool, fixed: i128, times: &[i128]) -> Bound {
        Bound {
            key: 0,
            least,
            fixed,
            times: times.to_vec(),
        }
    }

    /// The rows of `bounds` on one key, with `packs` lengths of any size.
    fn rows(bounds: &[Bound], packs: usize) -> Vec<Row> {
        let mut rows: Vec<Row> = bounds
            .iter()
            .map(|bound| Row::bound(bound, packs, 1).expect("the numbers are small"))
            .collect();
        for at in 0..=packs {
            let mut counts = vec![0; packs + 1];
            counts[at] = 1;
            rows.extend(Row::between(&counts, packs + 1, 0, None));
        }
        rows
    }

    /// GEN-17a: one key is not both the length of a pack and one more.
    #[test]
    fn a_key_has_one_offset_whatever_the_length() {
        let exactly = |fixed| [true, false].map(|least| bound(least, fixed, &[1]));
        assert!(some_offsets_fit(rows(&exactly(0), 1)));
        let both = [exactly(0), exactly(1)].concat();
        assert!(!some_offsets_fit(rows(&both, 1)));
        // Twice a length is even, and one more than twice another is odd.
        let even = [true, false].map(|least| bound(least, 0, &[2, 0]));
        let odd = [true, false].map(|least| bound(least, 1, &[0, 2]));
        assert!(!some_offsets_fit(rows(&[even, odd].concat(), 2)));
    }

    /// What is ruled out has no numbers: none is found by trying them.
    #[test]
    fn nothing_that_fits_is_ruled_out() {
        // Numbers that look random and are the same in each run.
        let mut state: u64 = 1;
        let mut below = |limit: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            i128::from((state >> 33) % limit)
        };
        let mut ruled_out = 0;
        for _ in 0..5_000 {
            let bounds: Vec<Bound> = (0..2 + below(4))
                .map(|_| {
                    let least = below(2) == 0;
                    bound(least, below(9) - 4, &[below(4) - 1, below(4) - 1])
                })
                .collect();
            if some_offsets_fit(rows(&bounds, 2)) {
                continue;
            }
            ruled_out += 1;
            let meets = |offset: i128, one: i128, two: i128| {
                bounds.iter().all(|bound| {
                    let sum = bound.fixed + bound.times[0] * one + bound.times[1] * two;
                    if bound.least {
                        offset >= sum
                    } else {
                        offset <= sum
                    }
                })
            };
            let found =
                (0..30).any(|offset| (0..8).any(|one| (0..8).any(|two| meets(offset, one, two))));
            assert!(!found);
        }
        assert!(ruled_out > 100, "{ruled_out}");
    }

    /// GEN-10c: a row at the ends of `i128` is rounded as any other is.
    #[test]
    fn a_row_at_the_ends_of_the_numbers_is_rounded() {
        let told = |times: &[i128], least| {
            let row = Row::new(times.to_vec(), least);
            (row.times, row.least)
        };
        let (min, max) = (i128::MIN, i128::MAX);
        assert_eq!(told(&[0, 2], min), (vec![0, 1], min / 2));
        assert_eq!(told(&[0, -2], min + 1), (vec![0, -1], min / 2 + 1));
        assert_eq!(told(&[0, 2], max), (vec![0, 1], max / 2 + 1));
        assert_eq!(told(&[min, 6], 3), (vec![min / 2, 3], 2));
        assert_eq!(told(&[min, -1], min), (vec![min, -1], min));
        assert_eq!(told(&[-1, min], min), (vec![-1, min], min));
        // What divides these is past the greatest number.
        assert_eq!(told(&[min, 0], 1), (vec![min, 0], 1));
        assert_eq!(told(&[min, min], min), (vec![min, min], min));

        // The first unknown is taken out, and leaves twice the second.
        let rows = [Row::new(vec![1, 2], min), Row::new(vec![-1, 0], 0)];
        assert!(some_offsets_fit(rows));
    }

    /// GEN-13: the reading ends where too many rows are held, or one is too wide.
    #[test]
    fn rows_past_the_limit_are_not_told() {
        // These have no end, so the answer shows that the reading has.
        assert!(some_offsets_fit((0..).map(|n| Row::new(vec![1, n], 0))));
        // A sum is at least 1 and at most 0.
        let conflict = |unknowns: usize| {
            let row = |sign: i128, least| Row::new(vec![sign; unknowns], least);
            [row(1, 1), row(-1, 0)]
        };
        assert!(!some_offsets_fit(conflict(ROWS)));
        assert!(some_offsets_fit(conflict(ROWS + 1)));
        // The same conflict, behind as many others as are held with it.
        let behind = |others: i128| {
            let others = (0..others).map(|n| Row::new(vec![1, n + 2], 0));
            others.chain(conflict(2))
        };
        let most = i128::try_from(ROWS).expect("the limit is small");
        assert!(!some_offsets_fit(behind(8)));
        assert!(some_offsets_fit(behind(most)));
    }

    /// GEN-10c: a number too great to hold is no answer.
    #[test]
    fn numbers_past_the_greatest_are_not_told() {
        let one = Even { fixed: 1, times: 2 };
        let inner = Even { fixed: 3, times: 4 };
        assert_eq!(one.of(inner), Some(Even { fixed: 7, times: 8 }));
        let most = Even {
            fixed: 0,
            times: i128::MAX,
        };
        assert_eq!(most.of(inner), None);
        assert_eq!(most.plus(one), None);
    }
}
