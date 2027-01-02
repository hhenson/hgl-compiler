//! Ordinary sets and dictionaries in generated value code. Keep the dense sequence
//! for iteration and borrow it as a slice for comparison. Only the operations here
//! can change keys, so the position map stays in step with the sequence.

use std::hash::Hash;

use crate::numbers::ByNumber;
use crate::stored::registered;
use crate::types::Str;
use crate::{CapturedError, Outcome};

/// A set of ordinary values (COLL-3).
pub type Members<K> = Indexed<K, K>;
/// A dictionary of ordinary values (COLL-2).
pub type Entries<K, V> = Indexed<K, (K, V)>;

/// The index owns its keys so a move or a snapshot needs no pointer repair.
#[derive(Clone, Debug)]
pub struct Indexed<K, E> {
    items: Vec<E>,
    positions: ByNumber<K, usize>,
}

registered! {
    [K: 'static + Send + Sync, E: 'static + Send + Sync] Indexed<K, E> {
        Self { items, positions }
    }
}

impl<K, E> Default for Indexed<K, E> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            positions: ByNumber::default(),
        }
    }
}

impl<K, E> std::ops::Deref for Indexed<K, E> {
    type Target = [E];

    fn deref(&self) -> &[E] {
        &self.items
    }
}

impl<K, E> IntoIterator for Indexed<K, E> {
    type Item = E;
    type IntoIter = std::vec::IntoIter<E>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter()
    }
}

impl<K, E> Indexed<K, E> {
    /// Drop the index when publishing a whole value or a delta (TIME-7).
    pub fn into_vec(self) -> Vec<E> {
        self.items
    }
}

impl<K: Eq + Hash, E> Indexed<K, E> {
    /// COLL-2, COLL-3. A key is present even if its value is null.
    pub fn has(&self, key: &K) -> bool {
        self.positions.contains_key(key)
    }

    // COLL-4. Neither collection promises an order. Only the last item can move.
    fn discard(&mut self, key: &K, key_of: fn(&E) -> &K) {
        if let Some(i) = self.positions.remove(key) {
            self.items.swap_remove(i);
            if let Some(moved) = self.items.get(i) {
                *self.positions.get_mut(key_of(moved)).unwrap() = i;
            }
        }
    }
}

// OPS-2, COLL-11. Atomic records compare members and entries independently
// of insertion order. The index already has every key exactly once.
impl<K: Eq + Hash> PartialEq for Members<K> {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().all(|key| other.has(key))
    }
}

impl<K: Eq + Hash, V: PartialEq> PartialEq for Entries<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .iter()
                .all(|(key, value)| entry(other, key) == Some(value))
    }
}

impl<K: Eq + Hash> Members<K> {
    /// COLL-4. Remove a member if present.
    pub fn remove_member(&mut self, key: &K) {
        self.discard(key, |member| member);
    }
}

impl<K: Eq + Hash, V> Entries<K, V> {
    /// COLL-4. Remove an entry if present.
    pub fn remove_entry(&mut self, key: &K) {
        self.discard(key, |entry| &entry.0);
    }
}

impl<K: Eq + Hash + Clone> FromIterator<K> for Members<K> {
    fn from_iter<I: IntoIterator<Item = K>>(iter: I) -> Self {
        let mut result = Self::default();
        for key in iter {
            insert_set_member(&mut result, key);
        }
        result
    }
}

impl<K: Eq + Hash + Clone, V> FromIterator<(K, V)> for Entries<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut result = Self::default();
        for (key, value) in iter {
            put(&mut result, key, value);
        }
        result
    }
}

/// COLL-7. Keep the first occurrence of each member.
pub fn set<K: Eq + Hash + Clone>(written: Vec<K>) -> Members<K> {
    written.into_iter().collect()
}

/// COLL-8, COLL-11. A repeated member leaves the original in place.
pub fn insert_set_member<K: Eq + Hash + Clone>(members: &mut Members<K>, member: K) {
    if let std::collections::hash_map::Entry::Vacant(place) =
        members.positions.entry(member.clone())
    {
        place.insert(members.items.len());
        members.items.push(member);
    }
}

/// COLL-7. The last value written for each key wins.
pub fn dict<K: Eq + Hash + Clone, V>(written: Vec<(K, V)>) -> Entries<K, V> {
    written.into_iter().collect()
}

/// EXPR-3. Assign an entry, inserting it if absent.
pub fn put<K: Eq + Hash + Clone, V>(entries: &mut Entries<K, V>, key: K, value: V) {
    let i = *entries
        .positions
        .entry(key.clone())
        .or_insert(entries.items.len());
    match entries.items.get_mut(i) {
        Some(entry) => entry.1 = value,
        None => entries.items.push((key, value)),
    }
}

/// EXPR-7. Borrow an entry without copying the dictionary.
pub fn entry<'a, K: Eq + Hash, V>(entries: &'a Entries<K, V>, key: &K) -> Option<&'a V> {
    Some(&entries.items[*entries.positions.get(key)?].1)
}

/// EXPR-3. A nested write can change the value alone.
pub fn entry_mut<'a, K: Eq + Hash, V>(
    entries: &'a mut Entries<K, V>,
    key: &K,
) -> Option<&'a mut V> {
    Some(&mut entries.items[*entries.positions.get(key)?].1)
}

/// IDX-4. Copy only the selected value.
pub fn get<K: Eq + Hash, V: Clone>(entries: &Entries<K, V>, key: K, fallback: V) -> V {
    entry(entries, &key).cloned().unwrap_or(fallback)
}

/// IDX-4, ERR-6. Copy only the selected value, a held null too. A key that is not there
/// is a failure as data, as hgraph makes it.
pub fn get_result<K: Eq + Hash, V: Clone>(entries: &Entries<K, V>, key: &K) -> Outcome<V> {
    found(entry(entries, key))
}

/// What `get` gives for the entry `held`. A bracket, which fails for a key that is not
/// there, has a message of its own.
pub(super) fn found<V: Clone>(held: Option<&V>) -> Outcome<V> {
    match held {
        Some(value) => Outcome::Ok(value.clone()),
        None => {
            let message = Str::from("the dictionary has no value for the key");
            let code = Str::from("value.missing_key");
            Outcome::Err(CapturedError::made(message, Some(code)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// IDX-4, ERR-4, ERR-6: a held null is a success, and a key that is not there has
    /// hgraph's message. A change has the same read.
    #[test]
    fn a_read_as_a_result_tells_null_from_absent() {
        let book = dict(vec![("held", None), ("count", Some(7))]);
        assert_eq!(get_result(&book, &"held"), Outcome::Ok(None));
        assert_eq!(get_result(&book, &"count"), Outcome::Ok(Some(7)));
        let absent = get_result(&book, &"absent");
        assert_eq!(absent, super::super::delta_get_result(&book, &"absent"));
        let error = absent.proved_error();
        assert_eq!(error.code().as_deref(), Some("value.missing_key"));
        let message = error.message();
        assert_eq!(message.as_str(), "the dictionary has no value for the key");
    }

    /// COLL-2 to COLL-4, COLL-8, COLL-11, EXPR-3. Count comparisons to catch
    /// a scan on insertion or lookup without a machine-dependent time limit.
    #[test]
    fn growth_and_lookup_do_not_scan_the_collection() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static COMPARISONS: AtomicUsize = AtomicUsize::new(0);
        #[derive(Clone, Eq)]
        struct Key(usize);

        impl PartialEq for Key {
            fn eq(&self, other: &Self) -> bool {
                COMPARISONS.fetch_add(1, Ordering::Relaxed);
                self.0 == other.0
            }
        }

        impl Hash for Key {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                self.0.hash(state);
            }
        }

        let n = if cfg!(miri) { 128 } else { 4096 };
        let mut book = Entries::default();
        let mut members = Members::default();
        for i in 0..n {
            put(&mut book, Key(i), i);
            insert_set_member(&mut members, Key(i));
        }
        let before = book.clone();
        for i in (0..n).step_by(2) {
            book.remove_entry(&Key(i));
            members.remove_member(&Key(i));
            members.remove_member(&Key(i));
        }
        for i in 0..n {
            assert_eq!(entry(&before, &Key(i)), Some(&i));
            assert_eq!(members.has(&Key(i)), i % 2 == 1);
            assert_eq!(get(&book, Key(i), n), if i % 2 == 1 { i } else { n });
            put(&mut book, Key(i), i + 1);
            insert_set_member(&mut members, Key(i));
            assert_eq!(entry(&book, &Key(i)), Some(&(i + 1)));
        }
        assert_eq!(book.len(), n);
        assert_eq!(members.len(), n);
        assert!(COMPARISONS.load(Ordering::Relaxed) < 40 * n);
    }
}
