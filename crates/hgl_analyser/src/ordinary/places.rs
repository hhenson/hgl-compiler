//! Sets of places in a list of arguments whose length is not known.
//!
//! Part of [`super`]. An argument of a list stands at a place: how many
//! stand in front of it and how many behind it. `Us[2]` shows the place
//! with two in front, whatever is behind, and `tuple<...Us>` shows every
//! place the pack has. A set of places is a list of rectangles of such
//! pairs, so it is exact for lists of any length, and none is written out.

/// Whole numbers from the first to the second, both among them, where
/// [`END`] as the second is no limit.
pub(super) type Run = (u64, u64);

/// No limit.
pub(super) const END: u64 = u64::MAX;

/// Every number.
pub(super) const ALL: Run = (0, END);

/// The numbers in both runs, if there are any.
pub(super) fn common(one: Run, other: Run) -> Option<Run> {
    let both = (one.0.max(other.0), one.1.min(other.1));
    (both.0 <= both.1).then_some(both)
}

/// The numbers of `run` that are not in `other`: those below it, and those
/// above it.
fn outside(run: Run, other: Run) -> impl Iterator<Item = Run> {
    let below = (run.0 < other.0).then(|| (run.0, run.1.min(other.0 - 1)));
    let above = (run.1 > other.1).then(|| (run.0.max(other.1 + 1), run.1));
    below.into_iter().chain(above)
}

/// The run of both, where they overlap or one follows the other.
fn joined(one: Run, other: Run) -> Option<Run> {
    let touches = one.0 <= other.1.saturating_add(1) && other.0 <= one.1.saturating_add(1);
    touches.then(|| (one.0.min(other.0), one.1.max(other.1)))
}

/// A set of numbers of arguments: runs that do not touch.
#[derive(Clone, Default)]
pub(super) struct Runs(Vec<Run>);

impl Runs {
    /// The set of the numbers in `run`.
    pub(super) fn of(run: Run) -> Self {
        Self(vec![run])
    }

    /// The runs of the set.
    pub(super) fn iter(&self) -> impl Iterator<Item = Run> + '_ {
        self.0.iter().copied()
    }

    /// True where no number is in the set.
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The numbers in both sets.
    pub(super) fn both(&self, other: &Runs) -> Self {
        let mut both = Self::default();
        for run in other.iter().flat_map(|run| self.within(run).0) {
            both.add(run);
        }
        both
    }

    /// The numbers of the set that are not in `other`.
    pub(super) fn without(&self, other: &Runs) -> Self {
        let mut left = self.clone();
        for run in other.iter() {
            left.remove(run);
        }
        left
    }

    /// Adds the numbers in `run`. True where one of them is new.
    pub(super) fn add(&mut self, mut run: Run) -> bool {
        if self.0.iter().any(|own| own.0 <= run.0 && run.1 <= own.1) {
            return false;
        }
        self.0.retain(|&own| match joined(own, run) {
            Some(both) => {
                run = both;
                false
            }
            None => true,
        });
        self.0.push(run);
        true
    }

    /// Takes the numbers in `run` away.
    pub(super) fn remove(&mut self, run: Run) {
        self.0 = self.iter().flat_map(|own| outside(own, run)).collect();
    }

    /// The numbers of the set that are in `run`.
    pub(super) fn within(&self, run: Run) -> Self {
        Self(self.iter().filter_map(|own| common(own, run)).collect())
    }
}

/// The places with so many in front and so many behind.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Area {
    /// How many arguments stand in front.
    pub(super) front: Run,
    /// How many stand behind.
    pub(super) back: Run,
}

impl Area {
    /// The places of this area that are not in `other`.
    fn outside(self, other: Area) -> Vec<Area> {
        let Some(front) = common(self.front, other.front) else {
            return vec![self];
        };
        let beside = outside(self.front, other.front).map(|front| Area { front, ..self });
        let behind = outside(self.back, other.back).map(|back| Area { front, back });
        beside.chain(behind).collect()
    }

    /// The area of both, where it is one.
    fn joined(self, other: Area) -> Option<Area> {
        if self.back == other.back {
            let front = joined(self.front, other.front)?;
            return Some(Area { front, ..self });
        }
        if self.front == other.front {
            let back = joined(self.back, other.back)?;
            return Some(Area { back, ..self });
        }
        None
    }

    /// The lengths of the lists that have a place in the area.
    pub(super) fn counts(self) -> Run {
        let sum = |one: u64, other: u64| one.saturating_add(other).saturating_add(1);
        (
            sum(self.front.0, self.back.0),
            sum(self.front.1, self.back.1),
        )
    }
}

/// A set of places: areas that share none.
#[derive(Clone, Default)]
pub(super) struct Places(Vec<Area>);

impl Places {
    /// The areas of the set.
    pub(super) fn iter(&self) -> impl Iterator<Item = Area> + '_ {
        self.0.iter().copied()
    }

    /// How many areas the set is made of.
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    /// True where no place is in the set.
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Adds the places of `area`. True where one of them is new.
    pub(super) fn add(&mut self, area: Area) -> bool {
        let mut fresh = vec![area];
        for &own in &self.0 {
            fresh = fresh
                .into_iter()
                .flat_map(|part| part.outside(own))
                .collect();
            if fresh.is_empty() {
                return false;
            }
        }
        for mut part in fresh {
            // Areas that make one are held as one, so that a set that
            // grows place by place stays small.
            while let Some((at, both)) = self
                .0
                .iter()
                .enumerate()
                .find_map(|(at, own)| Some((at, own.joined(part)?)))
            {
                self.0.swap_remove(at);
                part = both;
            }
            self.0.push(part);
        }
        true
    }
}

/// A sum that must be in `run`: `fixed`, and as often as `front` and `back`
/// say what is in front of a place and what is behind it.
pub(super) struct Line {
    /// What the sum has whatever the place; it may be below zero.
    pub(super) fixed: i128,
    /// How often the number in front counts.
    pub(super) front: u64,
    /// How often the number behind counts.
    pub(super) back: u64,
    /// What the sum must be.
    pub(super) run: Run,
}

/// The least whole number that is at least `one / other`.
fn above(one: i128, other: i128) -> i128 {
    -(-one).div_euclid(other)
}

/// The numbers `n` of `among` for which `fixed + times * n` is in `run`.
fn narrowed(among: Run, fixed: i128, times: u64, run: Run) -> Option<Run> {
    let reaches = i128::from(run.0) - fixed;
    let room = (run.1 != END).then(|| i128::from(run.1) - fixed);
    if times == 0 {
        return (reaches <= 0 && room.is_none_or(|room| room >= 0)).then_some(among);
    }
    let times = i128::from(times);
    let least = above(reaches, times).max(i128::from(among.0));
    let most = room.map_or(i128::from(among.1), |room| {
        room.div_euclid(times).min(i128::from(among.1))
    });
    // Both are between the ends of `among`, so each is a `u64`.
    (least <= most).then_some((least as u64, most as u64))
}

/// The places of `area` for which every one of `lines` holds.
///
/// A line that counts both sides cuts an area into rows, one for each
/// number in front, until the number in front alone settles every line.
/// Past [`crate::INSTANCES`] rows the ones before that are left out: a
/// place not told is one the caller does not judge (GEN-13).
pub(super) fn solved(mut area: Area, lines: &[Line]) -> Vec<Area> {
    let mut tied: Vec<(i128, u64, u64, Run)> = Vec::new();
    for line in lines {
        let (mut fixed, mut front, mut back) = (line.fixed, line.front, line.back);
        // A side that is one number is no unknown.
        if area.front.0 == area.front.1 {
            fixed += i128::from(front) * i128::from(area.front.0);
            front = 0;
        }
        if area.back.0 == area.back.1 {
            fixed += i128::from(back) * i128::from(area.back.0);
            back = 0;
        }
        if front > 0 && back > 0 {
            tied.push((fixed, front, back, line.run));
            continue;
        }
        let side = if back > 0 {
            &mut area.back
        } else {
            &mut area.front
        };
        match narrowed(*side, fixed, front.max(back), line.run) {
            Some(left) => *side = left,
            None => return Vec::new(),
        }
    }
    if tied.is_empty() {
        return vec![area];
    }
    let row = |front: u64| {
        tied.iter()
            .try_fold(area.back, |left, &(fixed, times, back, run)| {
                let fixed = fixed + i128::from(times) * i128::from(front);
                narrowed(left, fixed, back, run)
            })
    };
    // From here on each sum is past its least by the front alone, or past
    // its most.
    let settled = tied.iter().map(|&(fixed, times, _, run)| {
        let past = if run.1 == END {
            i128::from(run.0)
        } else {
            i128::from(run.1) + 1
        };
        above(past - fixed, i128::from(times)).clamp(0, i128::from(END)) as u64
    });
    let (first, last) = area.front;
    let settled = settled.max().unwrap_or(0).max(first);
    let stop = settled
        .min(last.saturating_add(1))
        .min(first.saturating_add(crate::INSTANCES as u64));
    let rows = (first..stop).map(|front| (front, front));
    let rest = (settled <= last).then_some((settled, last));
    let mut found: Vec<Area> = Vec::new();
    for front in rows.chain(rest) {
        let Some(back) = row(front.0) else {
            continue;
        };
        let next = Area { front, back };
        match found.last_mut().filter(|last| last.back == back) {
            Some(last) if last.front.1.checked_add(1) == Some(front.0) => {
                last.front.1 = front.1;
            }
            _ => found.push(next),
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{ALL, Area, END, Line, Places, Run, Runs, solved};

    /// Numbers that look random and are the same in each run.
    fn numbers() -> impl FnMut(u64) -> u64 {
        let mut state: u64 = 1;
        move |limit| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % limit
        }
    }

    fn holds((least, most): Run, number: u64) -> bool {
        (least..=most).contains(&number)
    }

    fn has(areas: impl IntoIterator<Item = Area>, front: u64, back: u64) -> bool {
        areas
            .into_iter()
            .any(|area| holds(area.front, front) && holds(area.back, back))
    }

    /// A run that begins low, and may have no end.
    fn run(below: &mut impl FnMut(u64) -> u64) -> Run {
        let least = below(5);
        (least, if below(3) == 0 { END } else { least + below(5) })
    }

    /// The places are those that testing each one finds.
    #[test]
    fn solved_places_are_those_that_meet_every_line() {
        let mut below = numbers();
        for _ in 0..5_000 {
            let area = Area {
                front: run(&mut below),
                back: run(&mut below),
            };
            let lines: Vec<Line> = (0..1 + below(3))
                .map(|_| Line {
                    fixed: i128::from(below(9)) - 4,
                    front: below(4),
                    back: below(4),
                    run: run(&mut below),
                })
                .collect();
            let found = solved(area, &lines);
            for front in 0..16 {
                for back in 0..16 {
                    let meets = |line: &Line| {
                        let sum = line.fixed
                            + i128::from(line.front * front)
                            + i128::from(line.back * back);
                        sum >= i128::from(line.run.0)
                            && (line.run.1 == END || sum <= i128::from(line.run.1))
                    };
                    let expected = has([area], front, back) && lines.iter().all(meets);
                    assert_eq!(has(found.iter().copied(), front, back), expected);
                }
            }
        }
    }

    /// A set holds what was added, tells what is new, and shares no place
    /// between two of its areas.
    #[test]
    fn a_set_holds_what_is_added_once() {
        let mut below = numbers();
        for _ in 0..1_000 {
            let (mut places, mut runs) = (Places::default(), Runs::default());
            let mut added: Vec<Area> = Vec::new();
            for _ in 0..6 {
                let area = Area {
                    front: run(&mut below),
                    back: run(&mut below),
                };
                let whole = |area: &Area| {
                    (0..12).all(|front| {
                        (0..12).all(|back| {
                            !has([*area], front, back) || has(added.iter().copied(), front, back)
                        })
                    })
                };
                let known = whole(&area);
                if !known {
                    assert!(places.add(area));
                } else if area.front.1 != END && area.back.1 != END {
                    assert!(!places.add(area));
                } else {
                    places.add(area);
                }
                runs.add(area.front);
                added.push(area);
            }
            for front in 0..12 {
                assert_eq!(
                    runs.iter().any(|run| holds(run, front)),
                    added.iter().any(|area| holds(area.front, front))
                );
                for back in 0..12 {
                    let times = places.iter().filter(|area| has([*area], front, back));
                    let expected = has(added.iter().copied(), front, back);
                    assert_eq!(times.count(), usize::from(expected));
                }
            }
        }
    }

    /// GEN-10c: a cardinality is any integer literal, so the longest lists
    /// are answered as the shortest are.
    #[test]
    fn the_longest_lists_are_answered_at_once() {
        let whole = Area {
            front: ALL,
            back: ALL,
        };
        let far = Line {
            fixed: 0,
            front: 1,
            back: 0,
            run: (END - 1, END - 1),
        };
        assert!(has(solved(whole, &[far]), END - 1, 3));
        let twice = Line {
            fixed: 0,
            front: 2,
            back: 1,
            run: (END - 1, END),
        };
        assert!(has(solved(whole, &[twice]), END - 1, 0));
    }
}
