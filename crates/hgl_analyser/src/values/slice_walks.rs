//! The walk of a slice, `x[a:b:c]` (EXPR-35): which positions its ends and
//! its step take. Part of the typing pass ([`super`]). It types nothing and
//! reports nothing: [`super::slices`] does for a value, and
//! [`super::pack_slices`] reads the entries of a pack.

/// Which ends of a slice are taken (GEN-19f, condition 4): core's
/// `ClosedEnds`. Brackets take the begin alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Closed {
    /// The element at the written begin is taken.
    begin: bool,
    /// The element at the written end is taken.
    end: bool,
}

impl Closed {
    /// What brackets take, and the option's default.
    pub(super) const BRACKETS: Self = Self {
        begin: true,
        end: false,
    };

    /// The value of core's enum member `name`.
    pub(super) fn member(name: &str) -> Option<Self> {
        let (begin, end) = match name {
            "begin" => (true, false),
            "end" => (false, true),
            "both" => (true, true),
            "neither" => (false, false),
            _ => return None,
        };
        Some(Self { begin, end })
    }
}

/// The constant ends and step of a slice. An end that is left out or null
/// is `None` (EXPR-35, condition 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Walk {
    pub(super) begin: Option<i64>,
    pub(super) end: Option<i64>,
    /// Never 0: a constant 0 rejects before the walk (condition 4).
    pub(super) step: i64,
    pub(super) closed: Closed,
}

/// The positions a walk takes of one row: `count` of them, from `first` on,
/// each `step` after the one before. All of them are in the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Taken {
    /// 0 where none is taken.
    pub(super) first: i64,
    /// 1 where no more than one is taken, whatever is written.
    pub(super) step: i64,
    pub(super) count: i64,
}

impl Taken {
    /// Each position, in the order of the walk.
    pub(super) fn positions(self) -> impl Iterator<Item = i64> {
        (0..self.count).map(move |index| self.first + index * self.step)
    }
}

impl Walk {
    /// EXPR-35, conditions 2 and 3: the positions taken of a row of
    /// `length` elements, in the order of the walk. None is written out, so
    /// a caller can refuse a row that is too long before it does.
    ///
    /// Places are counted along the walk, 0 for the first element on its
    /// way, so that a walk back is read as one forward. They are `i128`,
    /// which holds the sum of any `i64` and any length.
    pub(super) fn taken(self, length: i64) -> Taken {
        let count = i128::from(length);
        let on_the_way = move |position: i128| {
            if self.step > 0 {
                position
            } else {
                count - 1 - position
            }
        };
        let place = |written: i64| {
            let written = i128::from(written);
            on_the_way(if written < 0 {
                written + count
            } else {
                written
            })
        };
        // A begin before the row moves to its first element, which is not
        // the position written, so an open begin leaves nothing out there.
        let begin = self.begin.map(place).filter(|place| *place >= 0);
        let past = self.end.map_or(count, |end| {
            count.min(place(end) + i128::from(self.closed.end))
        });
        let step = i128::from(self.step).abs().max(1);
        let open = begin.is_some() && !self.closed.begin;
        let first = begin.unwrap_or(0) + if open { step } else { 0 };
        // `step` is 1 at least, so these are no more than `length`, and each
        // position of theirs is in the row: every number here is an `i64`.
        let count = i64::try_from((past - first + step - 1) / step).map_or(0, |count| count.max(0));
        let first = if count > 0 { on_the_way(first) } else { 0 };
        Taken {
            first: i64::try_from(first).unwrap_or_default(),
            step: if count > 1 { self.step } else { 1 },
            count,
        }
    }

    /// The fewest and the most elements the walk takes of a row whose own
    /// length is in `row`, with no most where the row has none.
    ///
    /// An end stands still or moves with the length of the row, until it
    /// meets an edge of the row, at a length next to the number written. So
    /// between two such lengths what is taken only rises or only falls, and
    /// the lengths around each, with the shortest and the longest row, give
    /// the bounds.
    pub(super) fn extent(self, row: (u64, Option<u64>)) -> (u64, Option<u64>) {
        /// The longest row there is: a length is an `i64`.
        const LONGEST: u64 = i64::MAX.unsigned_abs();
        let (least, most) = row;
        let ends = || [self.begin, self.end].into_iter().flatten();
        // In a row longer than both ends together the begin is before the
        // end or after it as in every longer one, so what is taken never
        // falls from there on: that length stands for the longer ones.
        let settled = ends().fold(1, |sum: u64, end| sum.saturating_add(end.unsigned_abs()));
        let last = most.unwrap_or(settled.max(least)).min(LONGEST);
        let taken = ends()
            .map(i64::unsigned_abs)
            .flat_map(|edge| edge.saturating_sub(2)..=edge.saturating_add(2))
            .chain([least, last])
            .filter(|length| (least..=last).contains(length))
            .filter_map(|length| i64::try_from(length).ok())
            .map(|length| self.taken(length).count.unsigned_abs());
        let fewest = taken.clone().min().unwrap_or(0);
        (fewest, most.and_then(|_| taken.max()))
    }
}

#[cfg(test)]
mod tests {
    use super::{Closed, Walk};

    fn taken(begin: Option<i64>, end: Option<i64>, step: i64, closed: Closed) -> Vec<i64> {
        let walk = Walk {
            begin,
            end,
            step,
            closed,
        };
        walk.taken(6).positions().collect()
    }

    /// The positions a walk takes by its definition (EXPR-35, conditions 2
    /// and 3): one position at a time, each kept where it is in the row.
    /// The begin is first moved to the row, as condition 3 says.
    fn stepped(length: i64, begin: Option<i64>, end: Option<i64>, step: i64) -> Vec<i64> {
        let place = |end: i64| if end < 0 { end + length } else { end };
        let up = step > 0;
        let mut at = match begin.map(place) {
            None if up => 0,
            None => length - 1,
            Some(begin) if up => begin.max(0),
            Some(begin) => begin.min(length - 1),
        };
        let stop = match end.map(place) {
            None if up => length,
            None => -1,
            Some(end) if up => end.min(length),
            Some(end) => end.max(-1),
        };
        let mut taken = Vec::new();
        while if up { at < stop } else { at > stop } {
            taken.push(at);
            at += step;
        }
        taken
    }

    /// EXPR-35, conditions 2 and 3: every small row, end and step.
    #[test]
    fn a_walk_takes_what_its_definition_takes() {
        let ends = || std::iter::once(None).chain((-7..=7).map(Some));
        for length in 0..=5 {
            for (begin, end) in ends().flat_map(|begin| ends().map(move |end| (begin, end))) {
                for step in [-7, -3, -2, -1, 1, 2, 3, 7] {
                    let walk = Walk {
                        begin,
                        end,
                        step,
                        closed: Closed::BRACKETS,
                    };
                    assert_eq!(
                        walk.taken(length).positions().collect::<Vec<_>>(),
                        stepped(length, begin, end, step),
                        "[{begin:?}:{end:?}:{step}] of {length}"
                    );
                }
            }
        }
    }

    /// FN-19d: the extent holds for every length of the row, whichever ends
    /// are taken, and however far from the row an end is written.
    #[test]
    fn an_extent_bounds_each_length() {
        let ends = || (-4..=4).map(Some).chain([None]);
        for (least, most) in [(0, None), (2, None), (2, Some(2)), (1, Some(30))] {
            for begin in ends() {
                for end in ends() {
                    for (step, closed) in [-3, -1, 1, 2].into_iter().flat_map(|step| {
                        ["begin", "end", "both", "neither"].map(|closed| (step, closed))
                    }) {
                        let walk = Walk {
                            begin,
                            end,
                            step,
                            closed: Closed::member(closed).expect("a member"),
                        };
                        let longest = most.unwrap_or(40);
                        let counts = (least..=longest).map(|length| {
                            let length = i64::try_from(length).expect("a short row");
                            walk.taken(length).count.unsigned_abs()
                        });
                        let (fewest, greatest) = walk.extent((least, most));
                        let shown =
                            format!("[{begin:?}:{end:?}:{step}] {closed} of {least}..{most:?}");
                        assert_eq!(counts.clone().min(), Some(fewest), "{shown}");
                        assert_eq!(greatest, most.and(counts.max()), "{shown}");
                    }
                }
            }
        }
        let far = |begin, end, step| Walk {
            begin,
            end,
            step,
            closed: Closed::BRACKETS,
        };
        let last = far(Some(-1000), None, 1);
        assert_eq!(last.extent((2, None)), (2, None));
        assert_eq!(last.extent((2, Some(5000))), (2, Some(1000)));
        assert_eq!(far(None, Some(-1000), 1).extent((2, None)), (0, None));
        assert_eq!(far(None, Some(-1000), 1).extent((1002, None)), (2, None));
        assert_eq!(far(Some(1000), None, -1).extent((2, None)), (2, None));
        assert_eq!(far(Some(i64::MIN), None, 1).extent((2, None)), (2, None));
        assert_eq!(far(Some(i64::MAX), None, 1).extent((2, None)), (0, None));
    }

    /// EXPR-35, condition 3: "any `i64` is an end, and any but 0 a step".
    #[test]
    fn a_walk_admits_every_i64() {
        const LEAST: i64 = i64::MIN;
        const MOST: i64 = i64::MAX;
        let bracket = |begin, end, step| taken(begin, end, step, Closed::BRACKETS);
        assert_eq!(bracket(Some(LEAST), Some(MOST), 1), [0, 1, 2, 3, 4, 5]);
        assert_eq!(bracket(Some(MOST), Some(LEAST), -1), [5, 4, 3, 2, 1, 0]);
        assert_eq!(bracket(Some(MOST), Some(LEAST), LEAST), [5]);
        assert_eq!(bracket(Some(2), None, MOST), [2]);
        assert_eq!(bracket(Some(2), None, LEAST), [2]);
        assert_eq!(bracket(Some(MOST), None, 1), [0; 0]);
        assert_eq!(bracket(Some(LEAST), None, -1), [0; 0]);
        assert_eq!(bracket(None, Some(LEAST), 1), [0; 0]);
        assert_eq!(bracket(None, Some(MOST), -1), [0; 0]);
        let both = Closed::member("both").expect("a member");
        assert_eq!(taken(Some(LEAST), Some(MOST), MOST, both), [0]);
        assert_eq!(taken(Some(MOST), Some(LEAST), LEAST, both), [5]);
    }

    /// GEN-19f, condition 4: an end is taken or left out only at the
    /// position written, so one moved to the row leaves nothing out.
    #[test]
    fn a_walk_takes_the_ends_that_closed_names() {
        let row = |begin, end, step, closed| {
            taken(begin, end, step, Closed::member(closed).expect("a member"))
        };
        assert_eq!(row(Some(2), Some(4), 1, "begin"), [2, 3]);
        assert_eq!(row(Some(2), Some(4), 1, "end"), [3, 4]);
        assert_eq!(row(Some(2), Some(4), 1, "both"), [2, 3, 4]);
        assert_eq!(row(Some(2), Some(4), 1, "neither"), [3]);
        assert_eq!(row(Some(4), Some(2), -1, "both"), [4, 3, 2]);
        assert_eq!(row(Some(4), Some(2), -1, "neither"), [3]);
        assert_eq!(row(Some(1), Some(5), 2, "neither"), [3]);
        assert_eq!(row(Some(1), Some(5), 2, "both"), [1, 3, 5]);
        assert_eq!(row(Some(2), Some(2), 1, "both"), [2]);
        assert_eq!(row(Some(2), Some(2), 1, "end"), [0; 0]);
        assert_eq!(row(None, None, 1, "neither"), [0, 1, 2, 3, 4, 5]);
        assert_eq!(row(Some(-9), Some(9), 1, "neither"), [0, 1, 2, 3, 4, 5]);
        assert_eq!(row(Some(9), Some(-9), -1, "neither"), [5, 4, 3, 2, 1, 0]);
        assert_eq!(Closed::member("half"), None);
    }
}
