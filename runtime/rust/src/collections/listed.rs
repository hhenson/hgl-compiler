//! What a trace gives of a list that grows and what a test records of it (TST-5,
//! TYPE-16). The list itself is the dictionary of its positions (MAP-6), as
//! `table::endpoint::positions` has it.

use std::fmt::Write as _;

use super::{changed, close_entries, dict_literal, holding, same_members, set_literal};
use crate::memory::Stored;
use crate::piece::{Fault, Place};
use crate::replay::Publishes;
use crate::stored::registered;
use crate::table::endpoint::Dict;
use crate::tolerance::Tolerance;
use crate::types::Value;
use crate::views::{In, Out};

/// `delta<list<V>>`, for a V that publishes whole (TYPE-16e).
#[derive(Clone, Debug, PartialEq)]
pub struct ListDelta<V> {
    /// The positions that were published, each with its value.
    pub updated: Vec<(i64, V)>,
    /// The positions that lost their value, and those that a smaller size drops.
    pub removed: Vec<i64>,
    /// The new size where that changed. As written, one below zero is a count to reduce
    /// the list by.
    pub size_modified: Option<i64>,
}

registered! {
    [V: 'static + Send + Sync] ListDelta<V> { Self { updated, removed, size_modified } }
}

impl<V> Default for ListDelta<V> {
    fn default() -> Self {
        Self {
            updated: Vec::new(),
            removed: Vec::new(),
            size_modified: None,
        }
    }
}

/// What one cell of the trace of such a list publishes, or expects of a result (TST-5).
#[derive(Clone, Debug)]
pub enum ListEdit<V> {
    /// The list of these elements.
    Whole(Vec<V>),
    /// A change.
    Delta(ListDelta<V>),
}

registered! {
    [V: 'static + Send + Sync] ListEdit<V> { Self::Whole(elements), Self::Delta(delta) }
}

impl<V: Stored + Clone> Publishes<Dict<i64, V>> for ListEdit<V> {
    fn publish(&self, out: &mut Out<'_, Dict<i64, V>>, at: Place) -> Result<(), Fault> {
        match self {
            Self::Whole(elements) => out.replace((0..).zip(elements.iter().cloned()).collect(), at),
            Self::Delta(delta) => out.apply_positions(delta.clone(), at),
        }
    }
}

/// What a list published in one cycle: its change, and its elements after it, where a
/// test asks for them and each has a value.
#[derive(Clone, Debug)]
pub struct ListRecord<V> {
    change: ListDelta<V>,
    held: Option<Vec<V>>,
}

registered! {
    [V: 'static + Send + Sync] ListRecord<V> { Self { change, held } }
}

impl<V> Default for ListRecord<V> {
    fn default() -> Self {
        Self {
            change: ListDelta::default(),
            held: None,
        }
    }
}

impl<V: Stored + Clone> ListRecord<V> {
    /// The record of what `input` published in this cycle, if it did.
    pub(crate) fn observe(input: In<'_, Dict<i64, V>>, held: bool) -> Option<Self> {
        let delta = input.delta()?;
        let (updated, mut removed) = (delta.updated, delta.removed);
        removed.sort_unstable();
        let (before, size) = input.sizes();
        // TYPE-16e, item 6. The positions that a shrink drops, also one with no value.
        let lost = removed.partition_point(|position| *position < size);
        if size < before {
            removed.truncate(lost);
            removed.extend(size..before);
        }
        Some(Self {
            change: ListDelta {
                updated,
                removed,
                size_modified: (before != size).then_some(size),
            },
            held: held.then(|| input.elements()).flatten(),
        })
    }
}

impl<V: Value + PartialEq> ListRecord<V> {
    /// Whether it is what `cell` expects: a whole value is held to what the list holds,
    /// and a change to its change (TST-5). Each number of an element is held to the
    /// one expected `within` the tolerance, and a position and a size exactly (TST-4).
    pub fn meets(&self, cell: &ListEdit<V>, within: &mut Tolerance) -> bool {
        match cell {
            ListEdit::Whole(elements) => {
                let held = self.held.as_ref();
                held.is_some_and(|held| held.close(elements, within))
            }
            ListEdit::Delta(delta) => self.changed_by(delta, within),
        }
    }

    /// The record without what is held, as [`Record`](super::Record) has it.
    pub fn change_alone(&self) -> Self {
        Self {
            change: self.change.clone(),
            held: None,
        }
    }

    /// Whether `other`, of another recording, has the same change, each number of an
    /// element `within` the tolerance (TST-4, TST-16).
    pub fn same_change(&self, other: &Self, within: &mut Tolerance) -> bool {
        self.changed_by(&other.change, within)
    }

    fn changed_by(&self, delta: &ListDelta<V>, within: &mut Tolerance) -> bool {
        let (seen, expected) = (&self.change.updated, &delta.updated);
        self.change.size_modified == delta.size_modified
            && same_members(&self.change.removed, &delta.removed)
            && close_entries(seen, expected, within, |position| *position, V::close)
    }

    /// The text of a record (`docs/architecture/runner.md`).
    pub fn to_text(&self) -> String {
        let held = self.held.as_ref().map(Value::literal);
        holding(self.change.to_text(), held)
    }
}

impl<V: Value> ListEdit<V> {
    /// Whether it is held to what the list holds, and not to its change.
    pub fn is_whole(&self) -> bool {
        matches!(self, Self::Whole(_))
    }

    /// Its text in the message of a comparison that fails.
    pub fn to_text(&self) -> String {
        match self {
            Self::Whole(elements) => elements.literal(),
            Self::Delta(delta) => delta.to_text(),
        }
    }
}

impl<V: Value> ListDelta<V> {
    fn to_text(&self) -> String {
        // TST-4. By position, not by text: a list has an order. A trace written out can
        // name its positions in another.
        let mut updated: Vec<_> = self.updated.iter().collect();
        updated.sort_by_key(|(position, _)| *position);
        let updated: Vec<_> = updated
            .into_iter()
            .map(|(position, value)| format!("{position}: {}", value.literal()))
            .collect();
        let mut removed = self.removed.clone();
        removed.sort_unstable();
        let removed: Vec<_> = removed.iter().map(ToString::to_string).collect();
        let updated = (!updated.is_empty()).then(|| dict_literal(&updated));
        let removed = (!removed.is_empty()).then(|| set_literal(&removed));
        let mut text = changed([("updated", updated), ("removed", removed)]);
        if let Some(size) = self.size_modified {
            let comma = if text.is_empty() { "" } else { ", " };
            let _ = write!(text, "{comma}size_modified: {size}");
        }
        format!("delta<list<{}>>({text})", V::NAME)
    }
}

/// What a list records of a change of its size.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::Stamped;
    use crate::views::{Evaluation, Time};

    const AT: Place = Place {
        file: "m.hgl",
        line: 1,
    };

    fn cycle(list: &mut Stamped<Dict<i64, i64>>, now: Time, edit: &ListEdit<i64>) -> String {
        edit.publish(&mut Evaluation::new(list, now), AT).unwrap();
        let record = ListRecord::observe(In::new(list, now), true);
        record.map_or_else(String::new, |record| record.to_text())
    }

    /// TST-4: a change names its positions in the order of their numbers, in whichever it
    /// was written. By text, 10 would come before 9.
    #[test]
    fn a_written_change_names_its_positions_in_order() {
        let delta = ListDelta {
            updated: vec![(10, 1), (9, 2), (0, 3)],
            removed: vec![12, 11, 2],
            size_modified: None,
        };
        assert_eq!(
            ListEdit::Delta(delta).to_text(),
            "delta<list<i64>>(updated: {0: 3, 9: 2, 10: 1}, removed: {2, 11, 12})"
        );
    }

    /// TYPE-16e, item 6: a shrink names each position that it drops, once, whether that
    /// had a value or not. A list with a position that has none is not read whole.
    #[test]
    fn a_shrink_names_the_tail_that_it_drops() {
        let mut list = Stamped::never(Dict::default());
        let sized = |updated, size| {
            ListEdit::Delta(ListDelta {
                updated,
                removed: vec![],
                size_modified: Some(size),
            })
        };
        cycle(&mut list, 1, &ListEdit::Whole(vec![5]));
        assert_eq!(
            cycle(&mut list, 2, &sized(vec![], 3)),
            "delta<list<i64>>(size_modified: 3)"
        );
        assert_eq!(
            cycle(&mut list, 3, &sized(vec![(3, 8)], 4)),
            "delta<list<i64>>(updated: {3: 8}, size_modified: 4)"
        );
        assert_eq!(
            cycle(&mut list, 4, &sized(vec![], 1)),
            "delta<list<i64>>(removed: {1, 2, 3}, size_modified: 1), holding [5]"
        );
    }
}
