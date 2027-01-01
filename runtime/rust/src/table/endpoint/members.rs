//! A set as the dictionary of its members, each the entry of its own key (MAP-2): what
//! [`Wiring::members`](crate::Wiring::members) writes. It goes from the table of the one to
//! that of the other, so a change of one member allocates nothing once both have grown.

use super::{Dict, Key};
use crate::table::set::{KeyChange, Set};
use crate::views::{In, Out};

impl<K: Key> Out<'_, Dict<K, K>> {
    /// Does what the latest evaluation of the set did. An entry ticks as its member
    /// enters, and not where that stays.
    ///
    /// A graph may be walked again at one time. What an earlier walk did is here already,
    /// so only the latest counts, and not the net change of the cycle (CTRL-13).
    pub(crate) fn follow_members(&mut self, input: In<'_, Set<K>>) {
        let Some(set) = input.value() else {
            return self.invalidate();
        };
        // CTRL-2. A reader that is new to the set takes it as it is.
        let whole = input.first_seen() || !self.valid();
        let now = self.now();
        let dict = self.edit();
        // An empty set gives an empty dictionary, which has a value (TIME-9).
        dict.table.wrote = true;
        if whole {
            for at in 0..dict.table.slots() {
                if dict.table.held(at) && !set.has(dict.table.key(at)) {
                    dict.table.leave(at);
                }
            }
            for key in set.members() {
                if dict.table.find(&key).is_none() {
                    dict.set_endpoint(key.clone(), key);
                }
            }
        } else {
            for change in set.keys(now).latest() {
                match change {
                    KeyChange::Added(key) if dict.table.find(key).is_none() => {
                        dict.set_endpoint(key.clone(), key.clone());
                    }
                    KeyChange::Added(_) => {}
                    KeyChange::Removed(key) => {
                        dict.remove(key);
                    }
                }
            }
        }
        self.settle();
    }
}

/// What the dictionary holds after each walk of a set.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::collections::SetDelta;
    use crate::memory::Stamped;
    use crate::piece::Place;
    use crate::views::{Evaluation, Time};

    const AT: Place = Place {
        file: "m.hgl",
        line: 1,
    };

    /// One walk at `now` of a set and of the dictionary after it. Gives the keys that
    /// this has, in order.
    fn walk(
        set: &mut Stamped<Set<i64>>,
        dict: &mut Stamped<Dict<i64, i64>>,
        now: Time,
        (added, removed): (Vec<i64>, Vec<i64>),
    ) -> Vec<i64> {
        let delta = SetDelta { added, removed };
        Evaluation::new(set, now).apply(delta, AT).unwrap();
        Evaluation::new(dict, now).follow_members(In::new(set, now));
        let mut keys: Vec<_> = In::new(dict, now).keys().collect();
        keys.sort_unstable();
        keys
    }

    /// CTRL-13, TIME-2: a second walk takes back a member that the first one added.
    #[test]
    fn a_later_walk_counts_alone() {
        let mut set = Stamped::never(Set::default());
        let mut dict = Stamped::never(Dict::default());
        assert_eq!(walk(&mut set, &mut dict, 1, (vec![1], vec![])), [1]);
        assert_eq!(walk(&mut set, &mut dict, 2, (vec![2], vec![])), [1, 2]);
        assert_eq!(walk(&mut set, &mut dict, 2, (vec![3], vec![2])), [1, 3]);
        assert_eq!(walk(&mut set, &mut dict, 3, (vec![], vec![1, 3])), [0; 0]);
        assert!(In::new(&dict, 3).valid());
    }

    /// MAP-2: a member that stays does not tick.
    #[test]
    fn a_member_that_stays_is_silent() {
        let mut set = Stamped::never(Set::default());
        let mut dict = Stamped::never(Dict::default());
        walk(&mut set, &mut dict, 1, (vec![1], vec![]));
        walk(&mut set, &mut dict, 2, (vec![1, 2], vec![]));
        let updated: Vec<_> = In::new(&dict, 2).updated().map(|(key, _)| key).collect();
        assert_eq!(updated, [2]);
    }
}
