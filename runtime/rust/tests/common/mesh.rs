//! The book of independent chains, whole plans in three joined meshes. The
//! bench times it (`benches/graph/mesh.rs`), and the counts pin its memory.

use hgl_engine::mesh::{Graphs, InstanceKey, Instances};
use hgl_engine::{Wire, Wiring};

/// For each key a chain of three members: `top` asks `middle`, and that `leaf`.
pub struct Book {
    /// The host of the three meshes, with no member yet.
    pub host: Graphs<i64>,
    /// The mesh whose members ask nobody.
    pub leaf: InstanceKey,
    /// The mesh whose members each ask the leaf of their key.
    pub middle: InstanceKey,
    /// The mesh whose members each ask the middle of their key.
    pub top: InstanceKey,
    /// The bytes of a frame: of a leaf without a timer, a middle and a top.
    pub frames: [u64; 3],
}

/// A leaf gives its key. That of key 0 gives 1, 2, ... instead, one a cycle:
/// `ticks` more after the first. MESH-5: the instances share one order.
pub fn book(ticks: i64) -> Book {
    book_of(ticks, |w, below, key| w.ask(below, key, |v: &i64| v + 1))
}

/// That book with another node in place of the two asks. `above` adds it, given
/// the mesh below and the key of the member.
pub fn book_of(
    ticks: i64,
    above: impl Fn(&mut Wiring, InstanceKey, Wire<i64>) -> Wire<i64>,
) -> Book {
    let mut names = Instances::new(3);
    let [leaf, middle, top] =
        [0, 1, 2].map(|level| names.intern("chain", "", level, "book").unwrap().0);
    let mut host = Graphs::new(move |instance, key: &i64| {
        if instance == leaf {
            usize::from(*key != 0)
        } else if instance == middle {
            2
        } else {
            3
        }
    });
    host.implementation(
        Wiring::mesh_plan::<i64, _>(|w, _| w.replay((0..=ticks).map(|n| (n, n + 1)).collect())),
        |_| -1_i64,
    );
    let plans = [
        Wiring::mesh_plan::<i64, _>(|_, key| key),
        Wiring::mesh_plan::<i64, _>(|w, key| above(w, leaf, key)),
        Wiring::mesh_plan::<i64, _>(|w, key| above(w, middle, key)),
    ];
    let frames = plans.each_ref().map(|plan| plan.frame_bytes());
    for plan in plans {
        host.implementation(plan, |_| -1_i64);
    }
    Book {
        host,
        leaf,
        middle,
        top,
        frames,
    }
}
