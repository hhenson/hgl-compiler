//! How many positions each list of a node's result may have since an
//! `invalidate` of it or of a part of it (TYPE-16e), place by place: what `super::invalidated`
//! must know to say whether an empty delta gives the result a value.

use std::collections::{BTreeMap, BTreeSet};

/// A constant written in a list's delta, as `super::invalidated` reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ListConstant {
    /// A position or a size.
    Int(i64),
    /// A null, which is as the property left out (TYPE-16d, UNIT-13).
    Null,
}

/// What is known of the lists at one place of the result and below it. A
/// place that holds no list says nothing here.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Extent {
    /// The positions of the list that is here; none where the program does
    /// not show how many.
    size: Option<i64>,
    /// The parts that differ from [`Extent::rest`], by position or by a
    /// field's place in its struct. A `BTreeMap` keeps them in order, so
    /// two that say the same compare equal.
    parts: BTreeMap<i64, Extent>,
    /// Whether nothing is known of a part that `parts` does not name; it
    /// is empty where this is false.
    open: bool,
}

/// A step from a place to a part of it.
#[derive(Clone, Copy)]
pub(super) struct Step {
    /// The position or the field; none where only the run says which.
    pub(super) part: Option<i64>,
    /// Whether it is a position of a list that grows to hold it
    /// (TYPE-16e).
    pub(super) grows: bool,
}

impl Extent {
    /// What `invalidate(out)` leaves: no list has a position.
    pub(super) fn empty() -> Extent {
        Extent {
            size: Some(0),
            parts: BTreeMap::new(),
            open: false,
        }
    }

    /// Any list here may have any positions.
    pub(super) fn unknown() -> Extent {
        Extent {
            size: None,
            parts: BTreeMap::new(),
            open: true,
        }
    }

    /// The positions of the list here, where the program shows them.
    pub(super) fn size(&self) -> Option<i64> {
        self.size
    }

    /// What is known of the part at `at`, or of any part where only the
    /// run says which.
    pub(super) fn part(&self, at: Option<i64>) -> Extent {
        match at {
            Some(at) => self.parts.get(&at).cloned().unwrap_or_else(|| self.rest()),
            None => self
                .parts
                .values()
                .fold(self.rest(), |met, part| met.join(part)),
        }
    }

    /// What is known of a part that `parts` does not name.
    fn rest(&self) -> Extent {
        if self.open {
            Extent::unknown()
        } else {
            Extent::empty()
        }
    }

    /// What is known where either of two may hold: what they agree on.
    pub(super) fn join(&self, other: &Extent) -> Extent {
        let mut met = Extent {
            size: self.size.filter(|_| self.size == other.size),
            parts: BTreeMap::new(),
            open: self.open || other.open,
        };
        // Each place once, though both name it: a second join of the same
        // parts would double the work at each level below.
        let places: BTreeSet<i64> = self
            .parts
            .keys()
            .chain(other.parts.keys())
            .copied()
            .collect();
        for at in places {
            met.put(at, self.part(Some(at)).join(&other.part(Some(at))));
        }
        met
    }

    /// Records `part` at `at`.
    pub(super) fn put(&mut self, at: i64, part: Extent) {
        if part == self.rest() {
            self.parts.remove(&at);
        } else {
            self.parts.insert(at, part);
        }
    }

    /// Gives the list here `size` positions. One that it drops comes back
    /// empty (TYPE-16e); where the size is not known, any may have been.
    pub(super) fn resize(&mut self, size: Option<i64>) {
        self.size = size;
        match size {
            // `retain` keeps the entries that the closure is true of.
            Some(size) => self.parts.retain(|at, _| *at < size),
            None => self.may_drop(),
        }
    }

    /// Gives the list here positions up to `last`, where the program shows
    /// it, and drops none (TYPE-16e).
    pub(super) fn grow(&mut self, last: Option<i64>) {
        self.size = self
            .size
            .zip(last)
            .map(|(size, last)| size.max(last.saturating_add(1)));
    }

    /// Any part may have been dropped, and be empty.
    pub(super) fn may_drop(&mut self) {
        for (at, part) in std::mem::take(&mut self.parts) {
            self.put(at, part.join(&Extent::empty()));
        }
    }

    /// Nothing is known any longer of the parts here.
    pub(super) fn forget_parts(&mut self) {
        self.parts.clear();
        self.open = true;
    }

    /// Records `written` at the place that `steps` lead to from here.
    pub(super) fn set(&mut self, steps: &[Step], written: Extent) {
        let Some((step, rest)) = steps.split_first() else {
            *self = written;
            return;
        };
        let Some(at) = step.part.filter(|at| *at >= 0) else {
            *self = Extent::unknown();
            return;
        };
        let mut part = self.part(Some(at));
        part.set(rest, written);
        if step.grows {
            self.grow(Some(at));
        }
        self.put(at, part);
    }

    /// Records that the place that `steps` lead to from here was
    /// invalidated: no list there has a position. A list that holds the
    /// place keeps its size.
    pub(super) fn clear(&mut self, steps: &[Step]) {
        let Some((step, rest)) = steps.split_first() else {
            *self = Extent::empty();
            return;
        };
        let Some(at) = step.part.filter(|at| *at >= 0) else {
            *self = Extent::unknown();
            return;
        };
        if step.grows && self.size.is_some_and(|size| at >= size) {
            return;
        }
        let mut part = self.part(Some(at));
        part.clear(rest);
        self.put(at, part);
    }

    /// What is known of the place that `steps` lead to from here.
    pub(super) fn at(&self, steps: &[Step]) -> Extent {
        steps
            .iter()
            .fold(self.clone(), |here, step| here.part(step.part))
    }
}
