//! MESH-5. The way between a member of a mesh and the selections inside it, also
//! those in a branch, a captured part or a `map` of that member.
//!
//! No graph on that way knows of it: what a member sees of its host ([`Up`]) says
//! nothing of a mesh. A selection finds the mesh among the splits around it, and
//! notes where the frames between them lie. They do not move. Only when it is first
//! woken does the mesh's [`Way`] look up the numbers of the nodes and the slots. The
//! selection keeps them as long as it holds any member.

use std::collections::{BTreeMap, HashMap};

use super::Access;
use crate::flow::Job;
use crate::memory::{FrameMut, LayoutId, Lower, Slab};
use crate::outer::Up;
use crate::plan::Plan;

/// Where a node is in the plan of its frame.
enum At {
    /// Its offset in the frame.
    Offset(u32),
    /// Its `seq`.
    Seq(u32),
}

/// One step down from a member: a host, and the frame of its child on the way. The
/// last one is the selection.
pub(crate) struct Hop {
    node: At,
    /// The address of the child's frame, to find `slot` by. It is only compared, and
    /// nothing is read through it. That of a selection has no use.
    child: usize,
    slot: Option<u32>,
}

pub(crate) type Path = Vec<Hop>;

/// The mesh whose member sees that around it.
fn mesh_of<'c>(up: &Up<'c>) -> Option<&'c dyn Access> {
    up.splits[0]?.mesh()
}

/// The mesh whose member a node is in, seen from below that node.
pub(crate) fn around<'c>(lower: &Lower<'c>) -> Option<&'c dyn Access> {
    let mut up = lower.up?;
    loop {
        if let Some(mesh) = mesh_of(up) {
            return Some(mesh);
        }
        up = up.host.up?;
    }
}

/// The same for the selection `seq`, with the way down to it.
pub(crate) fn find<'c>(lower: &Lower<'c>, seq: u32) -> Option<(&'c dyn Access, Path)> {
    let mut frame = *lower;
    let mut path = vec![Hop {
        node: At::Seq(seq),
        child: 0,
        slot: None,
    }];
    loop {
        let up = frame.up?;
        if let Some(mesh) = mesh_of(up) {
            path.reverse();
            return Some((mesh, path));
        }
        path.push(Hop {
            node: At::Offset(up.host.place().1),
            child: frame.place().0,
            slot: None,
        });
        frame = up.host;
    }
}

/// How a mesh goes down to the selections that it wakes, one at a time, with what
/// they share of the lookups.
#[derive(Default)]
pub(crate) struct Way {
    /// The path to the one that is being woken, and how many of its hops were done.
    path: Path,
    done: usize,
    /// The `seq` of each host that was met, by its plan and its offset there.
    seqs: HashMap<(LayoutId, u32), u32>,
    blocks: Blocks,
}

impl Way {
    /// Makes the selection at the end of `path` due, and each host on the way to it.
    pub(crate) fn wake(&mut self, plan: &Plan, frame: FrameMut<'_>, path: &mut Path) {
        std::mem::swap(&mut self.path, path);
        self.done = 0;
        self.down(plan, frame);
        std::mem::swap(&mut self.path, path);
    }

    /// The next hop, in the frame that the last one led to.
    pub(crate) fn down(&mut self, plan: &Plan, mut frame: FrameMut<'_>) {
        #[cfg(test)]
        crate::trial::count(|counts| counts.mesh += 1);
        let hop = &mut self.path[self.done];
        let node = match hop.node {
            At::Seq(seq) => seq,
            At::Offset(offset) => {
                let known = self.seqs.entry((plan.layout.id(), offset));
                *known.or_insert_with(|| plan.holder(offset))
            }
        };
        hop.node = At::Seq(node);
        self.done += 1;
        plan.levels.add(frame.due(), node);
        if self.done < self.path.len() {
            plan.records.call(node, Job::Mesh(frame, self));
        }
    }

    /// For the host of the last hop: the slot in `slab` of the child that is next.
    pub(crate) fn slot(&mut self, slab: &Slab) -> u32 {
        let hop = &mut self.path[self.done - 1];
        let child = hop.child;
        *hop.slot
            .get_or_insert_with(|| self.blocks.find(slab, child))
    }
}

/// The blocks of the slabs that were looked into: where each begins, and the slot that
/// is its first. So a slab is gone through once, and not once a selection or a turn.
///
/// A slab can go, and its blocks stay here until others lie in their place. They do no
/// harm, as the slab at hand confirms each slot. No two begin at one address, so there
/// are never more than the heap had room for.
#[derive(Default)]
struct Blocks(BTreeMap<usize, u32>);

impl Blocks {
    /// The slot of the frame at `address`, which is one of the slab's.
    fn find(&mut self, slab: &Slab, address: usize) -> u32 {
        if let Some(slot) = self.known(slab, address) {
            return slot;
        }
        // A slab only grows at its end. So the new blocks come first, and behind one
        // that is listed all are, unless that entry is left from another slab.
        let (blocks, mut first) = slab.extent();
        for block in (0..blocks).rev() {
            #[cfg(test)]
            crate::trial::count(|counts| counts.probes += 1);
            let slots = slab.slots_in_block(block);
            first -= slots;
            let begin = slab.address(first).expect("a slot of the slab");
            let end = begin + slots as usize * slab.stride() as usize;
            let listed = self.0.get(&begin) == Some(&first);
            // What else began in here is gone.
            while let Some((&old, _)) = self.0.range(begin..end).next() {
                self.0.remove(&old);
            }
            self.0.insert(begin, first);
            if listed && let Some(slot) = self.known(slab, address) {
                return slot;
            }
        }
        let found = self.known(slab, address);
        found.expect("the child of a live selection")
    }

    /// The same, if that block is here. The slab itself confirms the slot.
    fn known(&self, slab: &Slab, address: usize) -> Option<u32> {
        #[cfg(test)]
        crate::trial::count(|counts| counts.probes += 1);
        let (begin, first) = self.0.range(..=address).next_back()?;
        let nth = u32::try_from((address - begin) / slab.stride() as usize).ok()?;
        let slot = first.checked_add(nth)?;
        (slab.address(slot) == Some(address)).then_some(slot)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::Blocks;
    use crate::config::Settings;
    use crate::memory::{Layout, Slab};

    /// A slab with a frame in each of so many slots, and what `each` does as one is made.
    fn grown(frames: u32, mut each: impl FnMut(&Slab, u32)) -> Slab {
        let mut layout = Layout::new(Settings::default());
        let value = layout.place::<i64>();
        let mut slab = Slab::new(Arc::new(layout));
        for slot in 0..frames {
            let made = slab.start(slot, 1, |start| {
                // A later frame is a copy of the first, with this value in it.
                if !start.copied() {
                    start.make(value, 0);
                }
                Ok::<_, ()>(())
            });
            made.unwrap();
            each(&slab, slot);
        }
        slab
    }

    fn slab(frames: u32) -> Slab {
        grown(frames, |_, _| {})
    }

    /// Each frame leads to its slot, whichever slab was looked into before, and
    /// whatever lay there then.
    #[test]
    fn an_address_leads_to_its_slot() {
        let mut blocks = Blocks::default();
        let slabs = [slab(1), slab(200), slab(9)];
        for slot in [0, 3, 4, 8, 63, 64, 199] {
            for slab in slabs.iter().filter(|slab| slab.holds(slot)) {
                let address = slab.read(slot).place().0;
                assert_eq!(blocks.find(slab, address), slot);
            }
        }
        // As if another slab had lain in the same bytes.
        let [_, slab, _] = &slabs;
        let address = slab.read(100).place().0;
        blocks.0.insert(address, 7);
        blocks.0.insert(address - 1, 7);
        assert_eq!(blocks.find(slab, address), 100);
    }
    /// One new frame at a time is looked up in a slab that grows: a new block is listed
    /// without the ones before it.
    #[test]
    fn a_slab_that_grows_is_listed_once() {
        let frames = if cfg!(miri) { 200 } else { 4_000 };
        let mut blocks = Blocks::default();
        crate::trial::counts();
        let slab = grown(frames, |slab, slot| {
            let address = slab.read(slot).place().0;
            assert_eq!(blocks.find(slab, address), slot);
        });
        // One for each frame, and for a new block: it, the one before and the result.
        let most = frames as usize + 3 * slab.extent().0 as usize;
        let probes = crate::trial::counts().probes;
        assert!(probes <= most, "{probes} for {frames} frames");
    }
}
