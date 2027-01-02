//! Decides whether the type packs that a list of arguments spreads have
//! lengths for which the list fits (GEN-10d, condition 4).
//!
//! Part of the declaration reader. `applications.rs` counts and places the
//! arguments of a generic type. Here a list is only a number of arguments
//! and how often it spreads each pack, so that each question becomes: may
//! these sums, of one length for each pack, have these values? The types a
//! channel carries ask the same of all their applications at once
//! ([`crate::ordinary`]).

/// How many there are of something: the fewest and the most, where `None`
/// is no limit.
pub(crate) type Range = (u64, Option<u64>);

/// How many tries that fit nothing one application may take. Sums of this
/// kind can state hard puzzles, so a list made for it could take a search
/// without an end in sight. It counts tries, not time, so that every
/// machine gives the same answer.
const LIMIT: u32 = 10_000;

/// The third answer, beside fits and does not fit: the search passed its
/// limit before it could tell. As an error it ends every search it is in,
/// since `?` passes it on.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Undecided;

/// The tries of one application that fitted nothing, counted over all its
/// checks, and what those checks have told of it.
#[derive(Default)]
pub(crate) struct Tries {
    failed: u32,
    /// Whether some lengths give the application as many arguments as it
    /// takes, once a search has told: its count needs no second one.
    pub(crate) counted: Option<bool>,
    /// Where among the reports are those of its arguments of the wrong kind.
    /// They stand only where no search is stopped.
    pub(crate) misplaced: Vec<usize>,
}

impl Tries {
    /// Counts one more, and stops the search where it is past the limit.
    pub(crate) fn fail(&mut self) -> Result<(), Undecided> {
        self.failed += 1;
        if self.past() { Err(Undecided) } else { Ok(()) }
    }

    /// True once a search has been stopped.
    pub(crate) fn past(&self) -> bool {
        self.failed > LIMIT
    }
}

/// A stretch of a list, and how many arguments it must be.
#[derive(Clone, PartialEq)]
pub(crate) struct Stretch {
    /// How many arguments in it are no expansion.
    pub(crate) single: u64,
    /// How often it spreads each pack, in the order of the packs' lengths.
    pub(crate) times: Vec<u64>,
    /// How many arguments it must be.
    pub(crate) takes: Range,
}

/// A sum of the packs' lengths, each `times` over, from `least` to `most`.
struct Sum {
    times: Vec<u128>,
    least: u128,
    most: u128,
}

/// Whether some length for each pack, within `lengths`, gives every
/// stretch a number of arguments it must be. A pack has the same length in
/// every stretch and each time it is spread.
///
/// An answer is exact, and there is none past the limit of `tries`. Each
/// length tried narrows the others first, which settles a written list at
/// once: only a list made for it reaches the limit.
pub(crate) fn some_lengths_fit(
    lengths: &[Range],
    stretches: &[Stretch],
    tries: &mut Tries,
) -> Result<bool, Undecided> {
    // A length above every bound does no more than one at the greatest
    // bound, so a pack without a limit is given that one. `u128` holds any
    // sum of `u64` lengths that a list can write.
    let bound = |(least, most): Range| u128::from(most.unwrap_or(least));
    let greatest = stretches.iter().map(|stretch| bound(stretch.takes)).max();
    let greatest = greatest.unwrap_or(0);

    // Packs spread equally often in each stretch only count together, so
    // they are one: thirteen packs before and after an argument are one
    // length, not thirteen.
    let mut columns: Vec<(Vec<u128>, (u128, u128))> = Vec::new();
    for (pack, &(least, most)) in lengths.iter().enumerate() {
        let times: Vec<u128> = stretches
            .iter()
            .map(|stretch| u128::from(stretch.times[pack]))
            .collect();
        let least = u128::from(least);
        let most = most.map_or(greatest.max(least), u128::from);
        match columns.iter_mut().find(|(other, _)| *other == times) {
            Some((_, together)) => {
                together.0 += least;
                together.1 += most;
            }
            None => columns.push((times, (least, most))),
        }
    }

    let mut sums = Vec::new();
    for (row, stretch) in stretches.iter().enumerate() {
        let single = u128::from(stretch.single);
        let most = match stretch.takes.1 {
            Some(most) => match u128::from(most).checked_sub(single) {
                Some(most) => most,
                None => return Ok(false),
            },
            None => u128::MAX,
        };
        sums.push(Sum {
            times: columns.iter().map(|(times, _)| times[row]).collect(),
            least: u128::from(stretch.takes.0).saturating_sub(single),
            most,
        });
    }
    let ranges = columns.into_iter().map(|(_, range)| range).collect();
    solve(ranges, &sums, tries)
}

/// Whether some choice within `ranges` meets every sum.
fn solve(
    mut ranges: Vec<(u128, u128)>,
    sums: &[Sum],
    tries: &mut Tries,
) -> Result<bool, Undecided> {
    if !narrow(&mut ranges, sums) {
        return Ok(false);
    }
    // The fewest choices first. With none open, `narrow` has checked the
    // sums themselves.
    let open = (0..ranges.len()).filter(|&at| ranges[at].0 < ranges[at].1);
    let Some(at) = open.min_by_key(|&at| ranges[at].1 - ranges[at].0) else {
        return Ok(true);
    };
    let (least, most) = ranges[at];
    for length in least..=most {
        let mut chosen = ranges.clone();
        chosen[at] = (length, length);
        if solve(chosen, sums, tries)? {
            return Ok(true);
        }
        tries.fail()?;
    }
    Ok(false)
}

/// Takes from `ranges` the lengths that some sum rules out, until none
/// does. False where a sum has none left.
fn narrow(ranges: &mut [(u128, u128)], sums: &[Sum]) -> bool {
    loop {
        let mut changed = false;
        for sum in sums {
            let (mut fewest, mut greatest, mut step) = (0, 0, 0);
            for (&times, &(least, most)) in sum.times.iter().zip(&*ranges) {
                fewest += times * least;
                greatest += times * most;
                if least < most {
                    step = common_divisor(step, times);
                }
            }
            if greatest < sum.least || fewest > sum.most {
                return false;
            }
            // Nothing open is in this sum, and it is met.
            if step == 0 {
                continue;
            }
            // The sum moves from its fewest in steps of what the times
            // share: two packs each spread twice add an even number.
            let from = fewest + sum.least.saturating_sub(fewest).div_ceil(step) * step;
            let to = fewest + (sum.most.min(greatest) - fewest) / step * step;
            if from > to {
                return false;
            }
            for (&times, range) in sum.times.iter().zip(&mut *ranges) {
                let (least, most) = *range;
                if times == 0 || least == most {
                    continue;
                }
                // With every other length at its fewest, and at its most.
                let most_left = most.min(least + (to - fewest) / times);
                let least_left = least.max(most - ((greatest - from) / times).min(most));
                if least_left > most_left {
                    return false;
                }
                changed |= (least_left, most_left) != (least, most);
                *range = (least_left, most_left);
            }
        }
        if !changed {
            return true;
        }
    }
}

/// The greatest number that divides both; `0` leaves the other as it is.
pub(crate) fn common_divisor(mut one: u128, mut other: u128) -> u128 {
    while other != 0 {
        (one, other) = (other, one % other);
    }
    one
}

#[cfg(test)]
mod tests {
    use super::{Range, Stretch, Tries, Undecided, some_lengths_fit};

    /// The answer for a list by itself.
    fn answer(lengths: &[Range], stretches: &[Stretch]) -> Result<bool, Undecided> {
        some_lengths_fit(lengths, stretches, &mut Tries::default())
    }

    /// Every choice of lengths up to `limit`, tried one by one.
    fn tried(lengths: &[Range], stretches: &[Stretch], limit: u64) -> bool {
        fn each(lengths: &[Range], chosen: &mut Vec<u64>, limit: u64, all: &[Stretch]) -> bool {
            let Some(&(least, most)) = lengths.get(chosen.len()) else {
                return all.iter().all(|stretch| {
                    let spread = stretch.times.iter().zip(&*chosen);
                    let count = stretch.single + spread.map(|(a, b)| a * b).sum::<u64>();
                    count >= stretch.takes.0 && stretch.takes.1.is_none_or(|most| count <= most)
                });
            };
            (least..=most.unwrap_or(limit)).any(|length| {
                chosen.push(length);
                let fits = each(lengths, chosen, limit, all);
                chosen.pop();
                fits
            })
        }
        each(lengths, &mut Vec::new(), limit, stretches)
    }

    /// GEN-10d, condition 4: the answer is the one that trying every
    /// length gives, for many small lists, none of which reaches the limit.
    #[test]
    fn the_answer_is_that_of_trying_every_length() {
        // A fixed sequence of numbers that look random: a linear
        // congruential generator, so each run tests the same lists.
        let mut state: u64 = 1;
        let mut below = |limit: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % limit
        };
        let mut fitting = 0;
        for _ in 0..20_000 {
            let packs = 1 + below(4);
            let lengths: Vec<Range> = (0..packs)
                .map(|_| {
                    let least = below(3);
                    (least, (below(4) > 0).then(|| least + below(4)))
                })
                .collect();
            let stretches: Vec<Stretch> = (0..1 + below(3))
                .map(|_| {
                    let least = below(9);
                    Stretch {
                        single: below(3),
                        times: (0..packs).map(|_| below(4)).collect(),
                        takes: (least, (below(4) > 0).then(|| least + below(2))),
                    }
                })
                .collect();
            let expected = tried(&lengths, &stretches, 12);
            fitting += usize::from(expected);
            assert_eq!(
                answer(&lengths, &stretches),
                Ok(expected),
                "{lengths:?} {:?}",
                stretches
                    .iter()
                    .map(|one| (one.single, &one.times, one.takes))
                    .collect::<Vec<_>>()
            );
        }
        // Both answers are tested.
        assert!((2_000..18_000).contains(&fitting), "{fitting}");
    }

    /// GEN-10c: a cardinality is any integer literal, so the longest packs
    /// are answered as the shortest are.
    #[test]
    fn the_longest_packs_are_answered_at_once() {
        let twice = |takes| Stretch {
            single: 0,
            times: vec![2, 2],
            takes,
        };
        let any = [(0, Some(u64::MAX)), (0, None)];
        assert_eq!(answer(&any, &[twice((8, Some(8)))]), Ok(true));
        let odd = twice((u64::MAX, Some(u64::MAX)));
        assert_eq!(answer(&any, &[odd]), Ok(false));
        assert_eq!(answer(&any, &[twice((u64::MAX, None))]), Ok(true));
    }
}
