//! Values numbered in the order met, each once.

use std::collections::HashMap;
use std::hash::Hash;

use crate::work::{Work, note};

/// Values by their numbers. Two are one where they are equal, and only those
/// under one key are compared: a key is what is cheap to tell them apart by,
/// as the place of a call is.
pub(crate) struct Numbered<K, V> {
    values: Vec<V>,
    /// The numbers of the values under each key, in the order met.
    by_key: HashMap<K, Vec<usize>>,
}

// Not derived: `derive(Default)` would ask `Default` of `K` and `V` too.
impl<K, V> Default for Numbered<K, V> {
    fn default() -> Self {
        Self {
            values: Vec::new(),
            by_key: HashMap::new(),
        }
    }
}

impl<K: Hash + Eq, V: PartialEq> Numbered<K, V> {
    /// The number of `value`, the next one where it has none yet. Equal values
    /// have equal keys. Each comparison is a unit of `compared`.
    pub(crate) fn number(&mut self, key: K, value: V, compared: Work) -> usize {
        let there = self.by_key.entry(key).or_default();
        let known = there.iter().find(|&&number| {
            note(compared);
            self.values[number] == value
        });
        if let Some(&number) = known {
            return number;
        }
        let number = self.values.len();
        there.push(number);
        self.values.push(value);
        number
    }
}

impl<K, V> Numbered<K, V> {
    /// Each value, at its number.
    pub(crate) fn values(&self) -> &[V] {
        &self.values
    }

    /// [`Numbered::values`], given up.
    pub(crate) fn into_values(self) -> Vec<V> {
        self.values
    }
}
