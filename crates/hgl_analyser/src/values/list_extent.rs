//! How many positions each list of a node's result may have since an
//! `invalidate` of it or of a part of it (TYPE-16e), place by place: what `super::invalidated`
//! must know to say whether an empty delta gives the result a value.

use crate::types::ConstantValue;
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
    /// Whether this place may already hold a value, independent of its size.
    may_hold_value: bool,
    /// The maximum size when paths may disagree on the exact size.
    upper: Option<i64>,
    /// The parts that differ from [`Extent::rest`], by position or by a
    /// field's place in its struct, or by dictionary key slot. A `BTreeMap` keeps them in order, so
    /// two that say the same compare equal.
    parts: BTreeMap<i64, Extent>,
    /// Whether nothing is known of a part that `parts` does not name; it
    /// is empty where this is false.
    open: bool,
}

/// A step from a place to a part of it.
#[derive(Clone)]
pub(super) enum Step {
    /// A position or field, and whether a list grows to hold it (TYPE-16e).
    Position { part: Option<i64>, grows: bool },
    /// END-11: a dictionary entry, by its collection key where known.
    Dictionary(Option<Key>),
}

/// END-11: compare keys by collection equality. Only a concrete key can
/// have a separate slot, since symbolic keys may coincide in an instance.
#[derive(Clone)]
pub(super) struct Key {
    /// The fitted value used to compare two paths.
    pub(super) value: ConstantValue,
    /// The child in the enclosing dictionary's extent, when known.
    pub(super) slot: Option<i64>,
}

impl Step {
    /// A dictionary uses the same per-child storage as a tuple. Its
    /// slots never imply list growth or indexing from the end.
    fn slot(&self) -> Option<(i64, bool)> {
        match self {
            Self::Position {
                part: Some(at),
                grows,
            } if *at >= 0 => Some((*at, *grows)),
            Self::Dictionary(Some(key)) => Some((key.slot?, false)),
            _ => None,
        }
    }
}

impl Extent {
    /// What `invalidate(out)` leaves: no list has a position.
    pub(super) fn empty() -> Extent {
        Extent {
            size: Some(0),
            may_hold_value: false,
            upper: Some(0),
            parts: BTreeMap::new(),
            open: false,
        }
    }

    /// Any list here may have any positions.
    pub(super) fn unknown() -> Extent {
        Extent {
            size: None,
            may_hold_value: true,
            upper: None,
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
        self.merge(other, false)
    }

    /// Joins successive loop heads and forgets a changing bound so that
    /// the analysis reaches a fixed point without counting loop passes.
    pub(super) fn widen(&self, other: &Extent) -> Extent {
        self.merge(other, true)
    }

    fn merge(&self, other: &Extent, widen: bool) -> Extent {
        let mut met = Extent {
            size: self.size.filter(|_| self.size == other.size),
            may_hold_value: self.may_hold_value || other.may_hold_value,
            upper: self
                .upper
                .zip(other.upper)
                .filter(|(one, other)| !widen || one == other)
                .map(|(one, other)| one.max(other)),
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
            met.put(at, self.part(Some(at)).merge(&other.part(Some(at)), widen));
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
        self.upper = size;
        match size {
            // `retain` keeps the entries that the closure is true of.
            Some(size) => self.parts.retain(|at, _| *at < size),
            None => self.may_drop(),
        }
    }

    /// Drops a tail of length `-count`, clamping the size at zero (TYPE-16e). Not named
    /// `reduce`, which the layer guard would take an iterator's for.
    pub(super) fn shorten(&mut self, count: i64) {
        let reduce = |size: i64| size.saturating_add(count).max(0);
        let upper = self.upper.map(reduce);
        self.resize(self.size.map(reduce).or(upper.filter(|&upper| upper == 0)));
        self.upper = upper;
        if let Some(upper) = upper {
            self.parts.retain(|at, _| *at < upper);
        }
    }

    /// Gives the list here positions up to `last`, where the program shows
    /// it, and drops none (TYPE-16e).
    pub(super) fn grow(&mut self, last: Option<i64>) {
        let grow = |size: Option<i64>| {
            size.zip(last)
                .map(|(size, last)| size.max(last.saturating_add(1)))
        };
        self.size = grow(self.size);
        self.upper = grow(self.upper);
    }

    /// Any part may have been dropped, and be empty.
    pub(super) fn may_drop(&mut self) {
        for (at, part) in std::mem::take(&mut self.parts) {
            self.put(at, part.join(&Extent::empty()));
        }
    }

    /// A removal may clear a value at this position. An unset position
    /// keeps its tracked extent (TYPE-16h.6).
    pub(super) fn may_remove(&mut self, at: i64) {
        if let Some(part) = self.parts.get(&at).filter(|part| part.may_hold_value) {
            self.put(at, part.join(&Extent::empty()));
        }
    }

    /// A removal with an unknown index may clear any child that may hold a value.
    pub(super) fn may_remove_any(&mut self) {
        let candidates: Vec<_> = self.parts.keys().copied().collect();
        for at in candidates {
            self.may_remove(at);
        }
    }

    /// A list stays known unset after a delta if it was known unset before,
    /// its size is known to be nonzero, and every position is known unset
    /// (TYPE-16e, TIME-9).
    pub(super) fn after_list_delta(mut self, size: Option<i64>) -> Extent {
        self.may_hold_value |= size.is_none_or(|size| size == 0)
            || self.open
            || self.parts.values().any(|part| part.may_hold_value);
        self
    }

    /// Conservatively records that a delta of another type may give a value.
    pub(super) fn after_other_delta(mut self) -> Extent {
        self.may_hold_value = true;
        self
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
        let Some((at, grows)) = step.slot() else {
            *self = Extent::unknown();
            return;
        };
        let mut part = self.part(Some(at));
        part.set(rest, written);
        self.may_hold_value = true;
        if grows {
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
        let Some((at, grows)) = step.slot() else {
            *self = Extent::unknown();
            return;
        };
        if grows && self.size.is_some_and(|size| at >= size) {
            return;
        }
        let mut part = self.part(Some(at));
        part.clear(rest);
        self.put(at, part);
    }

    /// What is known of the place that `steps` lead to from here.
    pub(super) fn at(&self, steps: &[Step]) -> Extent {
        steps.iter().fold(self.clone(), |here, step| match step {
            Step::Dictionary(Some(key)) if key.slot.is_some() => here.part(key.slot),
            Step::Dictionary(_) => Extent::unknown(),
            Step::Position { part, .. } => here.part(*part),
        })
    }
}
