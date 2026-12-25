//! The set of nodes that are due, by `seq`.
//!
//! One bit a node, and above each 64 words a word that says which of them are
//! not zero, up to a single word. To find the first node reads one word a
//! level: 4 of them for a million nodes, where one flat row has 15,625.

/// Six levels hold every `u32`: 64 to the sixth is more than 2^32.
const LEVELS: usize = 6;

/// The nodes that are due.
///
/// It is the only record of what is left to do. It may change at any time
/// between two nodes, so a walk keeps no copy of a word.
pub(crate) struct Due {
    /// All levels in one block, the single word first.
    words: Box<[u64]>,
    /// Where each level begins in `words`, that of the nodes first.
    levels: [usize; LEVELS],
    /// How many levels there are, 0 for a graph with no node.
    depth: usize,
}

impl Due {
    /// A set for so many nodes, none of them due.
    pub(crate) fn new(nodes: usize) -> Self {
        // The words of each level.
        let mut levels = [0; LEVELS];
        let (mut depth, mut width) = (0, nodes);
        while width > 1 || (depth == 0 && width == 1) {
            width = width.div_ceil(64);
            levels[depth] = width;
            depth += 1;
        }
        let mut end = 0;
        for level in levels[..depth].iter_mut().rev() {
            end += std::mem::replace(level, end);
        }
        Due {
            words: vec![0; end].into(),
            levels,
            depth,
        }
    }

    /// Makes a node due.
    pub(crate) fn add(&mut self, node: u32) {
        let mut at = node as usize;
        for level in &self.levels[..self.depth] {
            let word = &mut self.words[level + at / 64];
            let before = *word;
            *word |= 1 << (at % 64);
            // Where the word had a bit, the levels above have theirs.
            if before != 0 {
                return;
            }
            at /= 64;
        }
    }

    /// Whether no node is due.
    pub(crate) fn is_empty(&self) -> bool {
        self.words.first().is_none_or(|top| *top == 0)
    }

    /// Takes all nodes out of the set.
    pub(crate) fn clear(&mut self) {
        self.words.fill(0);
    }

    /// Takes the first node that is due out of the set.
    pub(crate) fn take(&mut self) -> Option<u32> {
        let levels = &self.levels[..self.depth];
        let mut first = 0;
        for level in levels.iter().rev() {
            let word = self.words[level + first];
            if word == 0 {
                return None;
            }
            first = first * 64 + word.trailing_zeros() as usize;
        }
        let mut at = first;
        for level in levels {
            let word = &mut self.words[level + at / 64];
            *word &= !(1 << (at % 64));
            if *word != 0 {
                break;
            }
            at /= 64;
        }
        // Without a level nothing was read.
        (self.depth > 0).then_some(first as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::Due;

    /// Takes all that is due.
    fn all(due: &mut Due) -> Vec<u32> {
        std::iter::from_fn(|| due.take()).collect()
    }

    #[test]
    fn nodes_come_in_order_at_every_size() {
        for nodes in [1, 2, 63, 64, 65, 4096, 4097, 300_000] {
            let mut due = Due::new(nodes as usize);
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
            assert!(due.is_empty());
            due.add(nodes - 1);
            assert!(!due.is_empty());
            due.clear();
            assert_eq!((due.is_empty(), due.take()), (true, None));
        }
    }

    #[test]
    fn a_set_of_no_node_is_empty() {
        let mut due = Due::new(0);
        due.clear();
        assert_eq!((due.is_empty(), due.take()), (true, None));
    }

    /// One word a level.
    #[test]
    fn a_million_nodes_have_four_levels() {
        assert_eq!(Due::new(1_000_000).depth, 4);
        assert_eq!(Due::new(64).depth, 1);
    }

    /// A node that is added while others are taken, before or after them, is
    /// found.
    #[test]
    fn a_node_added_between_two_is_taken() {
        let mut due = Due::new(5000);
        due.add(100);
        due.add(4000);
        assert_eq!(due.take(), Some(100));
        due.add(3999);
        due.add(5);
        assert_eq!(all(&mut due), [5, 3999, 4000]);
    }
}
