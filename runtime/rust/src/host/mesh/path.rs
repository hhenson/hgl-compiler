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

/// The way from that member down to the selection `seq`, seen from there.
pub(crate) fn path_to(lower: &Lower<'_>, seq: u32) -> Path {
    let mut frame = *lower;
    let mut path = vec![Hop {
        node: At::Seq(seq),
        child: 0,
        slot: None,
    }];
    while let Some(up) = frame.up
        && mesh_of(up).is_none()
    {
        path.push(Hop {
            node: At::Offset(up.host.place().1),
            child: frame.place().0,
            slot: None,
        });
        frame = up.host;
    }
    path.reverse();
    path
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

    /// For the host of the last hop: the slot of the child that is next. `find` gives
    /// that of the frame at an address, and is asked once for a hop.
    pub(crate) fn slot(&mut self, find: impl FnOnce(usize) -> u32) -> u32 {
        let hop = &mut self.path[self.done - 1];
        let child = hop.child;
        *hop.slot.get_or_insert_with(|| find(child))
    }
}

/// The blocks of one slab: where each begins, and the slot that is its first. The host
/// of the slab keeps it, so it goes when the slab goes. A block never moves and is not
/// freed before that, so each is listed once, however many selections are woken and when.
#[derive(Default)]
pub(crate) struct Blocks {
    begins: BTreeMap<usize, u32>,
    /// How many slots the listed blocks have.
    slots: u32,
}

impl Blocks {
    /// The slot of the frame at `address`, which is one of the slab's. It is always the
    /// same slab.
    pub(crate) fn find(&mut self, slab: &Slab, address: usize) -> u32 {
        self.list(slab);
        #[cfg(test)]
        crate::trial::count(|counts| counts.probes += 1);
        let block = self.begins.range(..=address).next_back();
        let (begin, first) = block.expect("the child lies in a block");
        let slot = first + ((address - begin) / slab.stride() as usize) as u32;
        assert_eq!(slab.address(slot), Some(address), "the child has a slot");
        slot
    }

    /// Lists the blocks that the slab got since the last time.
    fn list(&mut self, slab: &Slab) {
        while let Some(begin) = slab.address(self.slots) {
            #[cfg(test)]
            {
                crate::trial::count(|counts| counts.probes += 1);
                crate::trial::blocks(1);
            }
            let block = self.begins.len() as u32;
            self.begins.insert(begin, self.slots);
            self.slots += slab.slots_in_block(block);
        }
    }
}

#[cfg(test)]
impl Drop for Blocks {
    fn drop(&mut self) {
        crate::trial::blocks(-(self.begins.len() as isize));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::Blocks;
    use crate::config::Settings;
    use crate::memory::{Layout, Off, Slab};
    use crate::trial;

    /// Puts a frame in each of these slots.
    fn fill(slab: &mut Slab, value: Off<i64>, slots: std::ops::Range<u32>) {
        for slot in slots {
            let made = slab.start(slot, 1, |start| {
                // A later frame is a copy of the first, with this value in it.
                if !start.copied() {
                    start.make(value, 0);
                }
                Ok::<_, ()>(())
            });
            made.unwrap();
        }
    }

    /// MESH-5. Each frame leads to its slot, also in a block that came after the last
    /// look, and each block is listed once as the slab grows.
    #[test]
    fn an_address_leads_to_its_slot() {
        let mut layout = Layout::new(Settings::default());
        let value = layout.place::<i64>();
        let mut slab = Slab::new(Arc::new(layout));
        let mut blocks = Blocks::default();
        let mut filled = 0;
        for frames in [1, 9, 200] {
            fill(&mut slab, value, filled..frames);
            filled = frames;
            let before = blocks.begins.len();
            trial::counts();
            for slot in 0..frames {
                let address = slab.read(slot).place().0;
                assert_eq!(blocks.find(&slab, address), slot);
            }
            let added = blocks.begins.len() - before;
            assert!(added > 0, "each step adds at least one block");
            assert_eq!(
                trial::counts().probes,
                frames as usize + added,
                "only the new blocks are listed"
            );
            assert_eq!(slab.address(blocks.slots), None, "all are listed");
        }
    }
}
