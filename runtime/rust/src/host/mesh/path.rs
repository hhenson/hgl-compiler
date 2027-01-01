//! MESH-5. The way between a member of a mesh and the selections inside it, also
//! those in a branch, a captured part or a `map` of that member.
//!
//! No graph on that way knows of it: what a member sees of its host ([`Up`]) says
//! nothing of a mesh. A selection finds the mesh among the splits around it, and
//! notes where the frames between them lie. They do not move. Only when it is first
//! woken are the numbers of the nodes and the slots looked up, and then kept.

use super::Access;
use crate::flow::Job;
use crate::memory::{FrameMut, Lower};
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
    /// The address of the child's frame. That of a selection has no use.
    child: usize,
    slot: Option<u32>,
}

pub(crate) type Path = Vec<Hop>;

impl Hop {
    /// The slot of the child, which `find` looks up by the address of its frame.
    pub(crate) fn slot(&mut self, find: impl FnOnce(usize) -> Option<u32>) -> u32 {
        let found = || find(self.child).expect("the child of a live selection");
        *self.slot.get_or_insert_with(found)
    }
}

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
            node: At::Offset(up.host.split_at()),
            child: frame.address(),
            slot: None,
        });
        frame = up.host;
    }
}

/// Mark each host on the path and the actual selection in the last frame.
pub(crate) fn wake(plan: &Plan, mut frame: FrameMut<'_>, path: &mut [Hop]) {
    #[cfg(test)]
    crate::trial::count(|counts| counts.mesh += 1);
    let hop = &mut path[0];
    let node = match hop.node {
        At::Seq(seq) => seq,
        At::Offset(offset) => plan.holder(offset),
    };
    hop.node = At::Seq(node);
    plan.levels.add(frame.due(), node);
    if path.len() > 1 {
        plan.records.call(node, Job::Mesh(frame, path));
    }
}
