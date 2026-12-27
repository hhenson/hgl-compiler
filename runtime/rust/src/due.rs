//! The set of nodes that are due, by `seq`.
//!
//! One bit a node, and above each 64 words a word that says which of them are
//! not zero, up to a single word. To find the first node reads one word a
//! level: 4 of them for a million nodes, where one flat row has 15,625.

use crate::stored::registered;

/// Six levels hold every `u32`: 64 to the sixth is more than 2^32.
const LEVELS: usize = 6;

/// How the words of a set lie. It is the same for all instances of a graph, so
/// their plan has it, and each frame has the words.
///
/// The words are the only record of what is left to do. They may change at any
/// time between two nodes, so a walk keeps no copy of one.
#[derive(Clone, Copy)]
pub(crate) struct Levels {
    /// Where each level begins in the words, that of the nodes first. The
    /// single word is the first of all.
    begin: [u32; LEVELS],
    /// How many levels there are, 0 for a set of nothing.
    depth: u32,
    words: u32,
}

registered! {
    [] Levels { Self { begin, depth, words } }
}

impl Levels {
    /// The levels of a set for so many nodes.
    pub(crate) fn new(nodes: usize) -> Self {
        // The words of each level.
        let mut begin = [0; LEVELS];
        let (mut depth, mut width) = (0, nodes);
        while width > 1 || (depth == 0 && width == 1) {
            width = width.div_ceil(64);
            begin[depth] = u32::try_from(width).expect("a graph has fewer than 2^32 nodes");
            depth += 1;
        }
        let mut words = 0;
        for level in begin[..depth].iter_mut().rev() {
            words += std::mem::replace(level, words);
        }
        let depth = depth as u32;
        Levels {
            begin,
            depth,
            words,
        }
    }

    /// How many words such a set has.
    pub(crate) fn words(&self) -> u32 {
        self.words
    }

    fn levels(&self) -> &[u32] {
        &self.begin[..self.depth as usize]
    }

    /// ERR-8. Only frames with a permanent stop have a bitmap after
    /// the hierarchy. It dies with the frame, including on member reuse.
    pub(crate) fn retire(&self, words: &mut [u64], node: u32) {
        words[self.words as usize + node as usize / 64] |= 1 << (node % 64);
    }

    /// Makes a node due.
    pub(crate) fn add(&self, words: &mut [u64], node: u32) {
        let mut at = node as usize;
        if words.len() > self.words as usize
            && words[self.words as usize + at / 64] & (1 << (at % 64)) != 0
        {
            return;
        }
        for level in self.levels() {
            let word = word(words, *level as usize + at / 64);
            let before = *word;
            *word |= 1 << (at % 64);
            // Where the word had a bit, the levels above have theirs.
            if before != 0 {
                return;
            }
            at /= 64;
        }
    }

    /// Takes a node out of the set.
    pub(crate) fn remove(&self, words: &mut [u64], node: u32) {
        let mut at = node as usize;
        for level in self.levels() {
            let word = word(words, *level as usize + at / 64);
            *word &= !(1 << (at % 64));
            if *word != 0 {
                return;
            }
            at /= 64;
        }
    }

    /// Takes the first node that is due out of the set.
    pub(crate) fn take(&self, words: &mut [u64]) -> Option<u32> {
        let mut first = 0;
        for level in self.levels().iter().rev() {
            let word = *word(words, *level as usize + first);
            if word == 0 {
                return None;
            }
            first = first * 64 + word.trailing_zeros() as usize;
        }
        // Without a level nothing was read.
        let first = (self.depth > 0).then_some(first as u32)?;
        self.remove(words, first);
        Some(first)
    }
}

/// ERR-8. No walk can enter this frame again. Retire only the root,
/// even with a whole subtree due. Start::frame resets all levels on reuse.
pub(crate) fn end(words: &mut [u64]) {
    if !words.is_empty() {
        *word(words, 0) = 0;
    }
}

/// Whether no node is due in such words.
pub(crate) fn is_empty(words: &[u64]) -> bool {
    words.first().is_none_or(|top| *top == 0)
}

/// One word, counted in a test.
fn word(words: &mut [u64], at: usize) -> &mut u64 {
    #[cfg(test)]
    crate::trial::count(|counts| counts.words += 1);
    &mut words[at]
}

/// Two sets indexed by the same member slots. The first marks members to
/// walk. The second remembers split changes across walks, even after stop.
/// One allocation holds both sets, one bit per slot in each (G2, G4).
pub(crate) struct Due {
    levels: Levels,
    words: Vec<u64>,
    /// How many fit.
    room: usize,
}

registered! {
    [] Due { Self { levels, words, room } }
}

impl Due {
    /// Two empty sets without an allocation.
    pub(crate) fn new() -> Self {
        Due {
            levels: Levels::new(0),
            words: Vec::new(),
            room: 0,
        }
    }

    /// Grow the bits every other doubling of the host's lists. This pays
    /// for the two extra list growths when the host staggers them (G4).
    pub(crate) fn grow(&mut self, members: usize) {
        if members <= self.room {
            return;
        }
        let room = members.max(4 * self.room).next_multiple_of(64);
        let levels = Levels::new(room);
        let width = levels.words() as usize;
        let mut words = vec![0; 2 * width];
        let (due, changed) = words.split_at_mut(width);
        while let Some(member) = self.take() {
            levels.add(due, member);
        }
        while let Some(member) = self.take_changed() {
            levels.add(changed, member);
        }
        *self = Due {
            levels,
            words,
            room,
        };
    }

    fn sets(&mut self) -> (&Levels, &mut [u64], &mut [u64]) {
        let (due, changed) = self.words.split_at_mut(self.levels.words() as usize);
        (&self.levels, due, changed)
    }

    pub(crate) fn add(&mut self, member: u32) {
        let (levels, due, _) = self.sets();
        levels.add(due, member);
    }

    pub(crate) fn remove(&mut self, member: u32) {
        let (levels, due, _) = self.sets();
        levels.remove(due, member);
    }

    pub(crate) fn take(&mut self) -> Option<u32> {
        let (levels, due, _) = self.sets();
        levels.take(due)
    }

    /// A split lost a key or changed validity. One bit covers all splits and walks.
    pub(crate) fn mark_changed(&mut self, slot: u32) {
        let (levels, _, changed) = self.sets();
        levels.add(changed, slot);
    }

    /// The next slot to advance at the cycle boundary (CTRL-13).
    pub(crate) fn take_changed(&mut self) -> Option<u32> {
        let (levels, _, changed) = self.sets();
        levels.take(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::{Due, Levels, is_empty};

    /// Takes all that is due.
    fn all(due: &mut Due) -> Vec<u32> {
        std::iter::from_fn(|| due.take()).collect()
    }

    fn room(members: usize) -> Due {
        let mut due = Due::new();
        due.grow(members);
        due
    }

    #[test]
    fn nodes_come_in_order_at_every_size() {
        for nodes in [1, 2, 63, 64, 65, 4096, 4097, 300_000] {
            let mut due = room(nodes as usize);
            assert_eq!(due.take(), None);
            let mut some = [nodes - 1, nodes / 2, nodes / 3, 0];
            for node in some {
                due.add(node);
                due.add(node);
            }
            some.sort_unstable();
            let mut some = some.to_vec();
            some.dedup();
            assert_eq!(all(&mut due), some, "of {nodes}");
            assert_eq!(due.words.iter().sum::<u64>(), 0);
            assert!(is_empty(&due.words));
            due.add(nodes - 1);
            assert!(!is_empty(&due.words));
            due.add(0);
            due.remove(nodes - 1);
            due.remove(nodes / 2);
            assert_eq!(due.take(), (nodes > 1).then_some(0));
        }
    }

    #[test]
    fn a_set_of_no_node_is_empty() {
        assert_eq!((is_empty(&[]), Due::new().take()), (true, None));
    }

    /// One word a level.
    #[test]
    fn a_million_nodes_have_four_levels() {
        assert_eq!(Levels::new(1_000_000).depth, 4);
        assert_eq!(Levels::new(64).depth, 1);
    }

    /// A node that is added while others are taken, before or after them, is
    /// found.
    #[test]
    fn a_node_added_between_two_is_taken() {
        let mut due = room(5000);
        due.add(100);
        due.add(4000);
        assert_eq!(due.take(), Some(100));
        due.add(3999);
        due.add(5);
        assert_eq!(all(&mut due), [5, 3999, 4000]);
    }

    /// What is due stays so while the set grows, to more levels too.
    #[test]
    fn a_set_that_grows_keeps_what_is_due() {
        let mut due = room(3);
        due.add(2);
        due.grow(65);
        due.add(64);
        due.grow(5000);
        due.add(4999);
        assert_eq!(all(&mut due), [2, 64, 4999]);
    }

    /// CTRL-13. Stopping a member removes its wake but keeps its split history.
    #[test]
    fn split_changes_and_wakes_survive_growth_independently() {
        let mut due = room(64);
        due.add(4);
        due.add(63);
        due.mark_changed(63);
        due.mark_changed(2);
        due.grow(65);
        due.remove(63);
        due.mark_changed(2);
        due.mark_changed(64);
        due.add(64);
        due.grow(4097);
        due.add(4096);
        due.mark_changed(4095);
        assert_eq!(due.take_changed(), Some(2));
        assert_eq!(all(&mut due), [4, 64, 4096]);
        let changed: Vec<_> = std::iter::from_fn(|| due.take_changed()).collect();
        assert_eq!(changed, [63, 64, 4095]);
        assert!(due.words.iter().all(|&word| word == 0));
    }
}
