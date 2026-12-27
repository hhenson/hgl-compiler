//! The pending wakes of one [`Scheduler`](crate::Scheduler), by their tag and by
//! their time.
//!
//! An order node may have a wake for each of its orders. So nothing here goes
//! through all of them: each step reads a few entries for every doubling of their
//! number. What a wake leaves is used by the next one, with the room of its tag:
//! once this has grown, it allocates nothing.
//!
//! A `BinaryHeap` cannot take out or move a wake in its middle, and a `BTreeSet`
//! allocates as wakes come and go. So the order by time is a binary heap of our
//! own, in which each wake knows its place.

use std::hash::{DefaultHasher, Hasher};

use crate::numbers::ByNumber;
use crate::views::Time;

/// No slot, or the end of a list of them.
const NONE: u32 = u32::MAX;

/// A wake, or the free place of one.
struct Slot {
    /// Its tag. One without a tag, or a free one, keeps the text of the last tag
    /// here, for its room.
    tag: String,
    tagged: bool,
    /// What it is found by: see [`name`].
    name: u64,
    /// The next one with that name, or the next free one.
    next: u32,
    /// Where it is in its heap.
    place: u32,
}

/// Wakes by their time: no entry is earlier than the one at half its place.
pub(crate) type Heap = Vec<(Time, u32)>;

/// Each wake or group of hints records its place for direct removal.
pub(crate) trait Indexed {
    fn set_place(&mut self, place: u32);
}

impl Indexed for Slot {
    fn set_place(&mut self, place: u32) {
        self.place = place;
    }
}

/// See the module.
pub(crate) struct Pending {
    slots: Vec<Slot>,
    /// The first free slot.
    free: u32,
    /// The first slot of each [`name`]. It is only looked up and never walked.
    named: ByNumber<u64, u32>,
    tagged: Heap,
    untagged: Heap,
}

impl Default for Pending {
    fn default() -> Self {
        Pending {
            slots: Vec::new(),
            free: NONE,
            named: ByNumber::default(),
            tagged: Heap::new(),
            untagged: Heap::new(),
        }
    }
}

/// A number to find a wake by: that of its tag, or its time where it has none.
/// Two may have the same, so the slots are compared too. Without a seed two runs
/// of a program do the same.
fn name(time: Time, tag: Option<&str>) -> u64 {
    let Some(tag) = tag else {
        return time.cast_unsigned();
    };
    let mut hasher = DefaultHasher::new();
    hasher.write(tag.as_bytes());
    hasher.finish()
}

/// Counts an entry that is read, in a test.
fn read() {
    #[cfg(test)]
    crate::trial::count(|counts| counts.wakes += 1);
}

impl Pending {
    /// The time of the earliest.
    pub(crate) fn first(&self) -> Option<Time> {
        let firsts = [&self.tagged, &self.untagged].map(|heap| heap.first());
        firsts.into_iter().flatten().map(|(time, _)| *time).min()
    }

    /// Adds a wake, or moves that of the tag.
    pub(crate) fn ask(&mut self, time: Time, tag: Option<&str>) {
        let name = name(time, tag);
        if let Some(slot) = self.find(name, time, tag) {
            // Without a tag it is the same wake.
            if tag.is_some() {
                let place = self.slots[slot as usize].place as usize;
                self.tagged[place].0 = time;
                settle(&mut self.tagged, &mut self.slots, place);
            }
            return;
        }
        let slot = self.free_slot();
        let of = &mut self.slots[slot as usize];
        of.tagged = tag.is_some();
        if let Some(tag) = tag {
            of.tag.clear();
            of.tag.push_str(tag);
        }
        of.name = name;
        of.next = self.named.insert(name, slot).unwrap_or(NONE);
        let heap = if of.tagged {
            &mut self.tagged
        } else {
            &mut self.untagged
        };
        heap.push((time, slot));
        let last = heap.len() - 1;
        settle(heap, &mut self.slots, last);
    }

    /// Takes away the wake of a tag, or the earliest without one, if there is one.
    pub(crate) fn cancel(&mut self, tag: Option<&str>) {
        let slot = match tag {
            Some(_) => self.find(name(0, tag), 0, tag),
            None => self.untagged.first().map(|(_, slot)| *slot),
        };
        if let Some(slot) = slot {
            self.remove(slot);
        }
    }

    /// Takes away all that are due at `now`.
    pub(crate) fn take_due(&mut self, now: Time) {
        while let Some(slot) = due(&self.tagged, now).or_else(|| due(&self.untagged, now)) {
            self.remove(slot);
        }
    }

    /// Takes all away.
    pub(crate) fn clear(&mut self) {
        self.named.clear();
        self.tagged.clear();
        self.untagged.clear();
        self.free = NONE;
        for (slot, at) in self.slots.iter_mut().zip(0..) {
            slot.next = std::mem::replace(&mut self.free, at);
        }
    }

    /// The wake of a tag, or the one without a tag for that time.
    fn find(&self, name: u64, time: Time, tag: Option<&str>) -> Option<u32> {
        let mut at = self.named.get(&name).copied().unwrap_or(NONE);
        while at != NONE {
            read();
            let slot = &self.slots[at as usize];
            let same = match tag {
                Some(tag) => slot.tagged && slot.tag == tag,
                None => !slot.tagged && self.untagged[slot.place as usize].0 == time,
            };
            if same {
                return Some(at);
            }
            at = slot.next;
        }
        None
    }

    /// A slot with no wake.
    fn free_slot(&mut self) -> u32 {
        if self.free != NONE {
            let slot = self.free;
            self.free = self.slots[slot as usize].next;
            return slot;
        }
        let slot = u32::try_from(self.slots.len()).ok();
        let slot = slot.filter(|slot| *slot != NONE);
        self.slots.push(Slot {
            tag: String::new(),
            tagged: false,
            name: 0,
            next: NONE,
            place: 0,
        });
        slot.expect("a node has fewer than 2^32 wakes")
    }

    /// Takes the wake of a slot away.
    fn remove(&mut self, slot: u32) {
        let Slot {
            tagged,
            name,
            next,
            place,
            ..
        } = self.slots[slot as usize];
        let first = self.named.get_mut(&name).expect("each wake has a name");
        if *first != slot {
            let mut at = *first;
            while self.slots[at as usize].next != slot {
                read();
                at = self.slots[at as usize].next;
            }
            self.slots[at as usize].next = next;
        } else if next == NONE {
            self.named.remove(&name);
        } else {
            *first = next;
        }
        self.slots[slot as usize].next = std::mem::replace(&mut self.free, slot);

        let heap = if tagged {
            &mut self.tagged
        } else {
            &mut self.untagged
        };
        heap.swap_remove(place as usize);
        if (place as usize) < heap.len() {
            settle(heap, &mut self.slots, place as usize);
        }
    }
}

/// The first of a heap, if it is due.
fn due(heap: &Heap, now: Time) -> Option<u32> {
    let (time, slot) = heap.first()?;
    (*time <= now).then_some(*slot)
}

/// Moves the entry at `at` to where its time belongs, up or down, and notes the
/// place of each that moved.
pub(crate) fn settle(heap: &mut Heap, slots: &mut [impl Indexed], mut at: usize) {
    let mut put = |entry: (Time, u32), at: usize| {
        read();
        // A heap has as many entries as there are slots at most.
        slots[entry.1 as usize].set_place(at as u32);
        entry
    };
    let moves = heap[at];
    while at > 0 {
        let above = (at - 1) / 2;
        read();
        if heap[above].0 <= moves.0 {
            break;
        }
        heap[at] = put(heap[above], at);
        at = above;
    }
    loop {
        let below = 2 * at + 1;
        let two = &heap[heap.len().min(below)..heap.len().min(below + 2)];
        two.iter().for_each(|_| read());
        let least = (below..).zip(two).min_by_key(|(_, (time, _))| *time);
        let Some((below, &entry)) = least.filter(|(_, (time, _))| *time < moves.0) else {
            break;
        };
        heap[at] = put(entry, at);
        at = below;
    }
    heap[at] = put(moves, at);
}

#[cfg(test)]
mod tests;
