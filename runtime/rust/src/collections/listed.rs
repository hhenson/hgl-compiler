//! What a trace gives of a list that grows and what a test records of it (TST-5,
//! TYPE-16). The list itself is the dictionary of its positions (MAP-6), as
//! `table::endpoint::positions` has it.

use std::fmt::Write as _;

use super::{changed, dict_literal, holding, same_entries, same_members, set_literal};
use crate::memory::Stored;
use crate::piece::{Fault, Place};
use crate::replay::Publishes;
use crate::stored::registered;
use crate::table::endpoint::Dict;
use crate::types::Value;
use crate::views::{In, Out};

/// `delta<list<V>>`, for a V that publishes whole (TYPE-16e).
#[derive(Clone, Debug, PartialEq)]
pub struct ListDelta<V> {
    /// The positions that were published, each with its value.
    pub updated: Vec<(i64, V)>,
    /// The positions that lost their value.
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
        let (mut updated, mut removed) = (delta.updated, delta.removed);
        updated.sort_unstable_by_key(|(position, _)| *position);
        removed.sort_unstable();
        let (before, size) = input.sizes();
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
    /// and a change to its change (TST-5).
    pub fn meets(&self, cell: &ListEdit<V>) -> bool {
        match cell {
            ListEdit::Whole(elements) => self.held.as_ref() == Some(elements),
            ListEdit::Delta(delta) => {
                same_entries(&self.change.updated, &delta.updated)
                    && same_members(&self.change.removed, &delta.removed)
                    && self.change.size_modified == delta.size_modified
            }
        }
    }

    /// The text of a record (`docs/architecture/runner.md`).
    pub fn to_text(&self) -> String {
        let held = self.held.as_ref().map(|held| elements_text(held));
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
            Self::Whole(elements) => elements_text(elements),
            Self::Delta(delta) => delta.to_text(),
        }
    }
}

impl<V: Value> ListDelta<V> {
    fn to_text(&self) -> String {
        // By position, not by text: a list has an order.
        let updated: Vec<_> = self
            .updated
            .iter()
            .map(|(position, value)| {
                let mut text = format!("{position}: ");
                value.write_text(&mut text, true);
                text
            })
            .collect();
        let removed: Vec<_> = self.removed.iter().map(ToString::to_string).collect();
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

/// `[1, 2]`
fn elements_text<V: Value>(elements: &[V]) -> String {
    let mut text = String::from("[");
    for (place, element) in elements.iter().enumerate() {
        if place > 0 {
            text.push_str(", ");
        }
        element.write_text(&mut text, true);
    }
    text.push(']');
    text
}
