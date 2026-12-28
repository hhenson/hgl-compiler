//! Runtime order of joined meshes (mesh.md §3). Only the host owns ranks.
//! A slot has one edge per selection, even when two keys coincide.

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashSet};

use super::super::MemberOrder;

#[derive(Default)]
pub(super) struct Ranked(BinaryHeap<Reverse<(i64, u32)>>);

impl MemberOrder for Ranked {
    fn next_member(&mut self) -> Option<u32> {
        self.0.pop().map(|Reverse((_, slot))| slot)
    }
}

#[derive(Default)]
pub(super) struct Links {
    pub(super) rank: i64,
    pub(super) inputs: Vec<u32>,
    pub(super) readers: BTreeSet<(u32, usize)>,
    /// All members of a circle name its leader. Only the leader has the list.
    pub(super) leader: Option<u32>,
    pub(super) group: Box<[u32]>,
    queued: bool,
}

pub(super) fn wake_readers(links: &mut [Links], i: usize, due: &mut Ranked) {
    let readers = std::mem::take(&mut links[i].readers);
    for &(r, _) in &readers {
        links[r as usize].queue(r, due);
    }
    links[i].readers = readers;
}

impl Links {
    pub(super) fn members<'a>(&'a self, root: &'a u32) -> &'a [u32] {
        if self.leader.is_some() {
            &self.group
        } else {
            std::slice::from_ref(root)
        }
    }

    pub(super) fn queue(&mut self, slot: u32, due: &mut Ranked) {
        if !self.queued {
            self.queued = true;
            due.0.push(Reverse((self.rank, slot)));
        }
    }

    pub(super) fn taken(&mut self) {
        self.queued = false;
    }
}

/// Rediscover strongly connected components only above changed reads.
/// Removing a read inside a circle may split it. Adding one that points
/// uphill may close a circle. Both changes can affect only the reader and
/// those that reach it by today's reads. Even in a split, every old part
/// can reach some changed reader (follow old edges until the first edit).
///
/// Kosaraju's two walks, iterative for long alias chains. Following readers
/// first puts inputs before readers on the second walk. Unvisited inputs
/// already have their final ranks.
pub(super) fn reorder(links: &mut [Links], changed: &[u32], wake: &mut Vec<u32>) -> Vec<u32> {
    let mut reached = HashSet::new();
    let mut finished = Vec::new();
    let mut stack = Vec::new();
    for &root in changed {
        stack.push((root, false));
        while let Some((s, leaving)) = stack.pop() {
            if leaving {
                finished.push(s);
            } else if reached.insert(s) {
                stack.push((s, true));
                stack.extend(links[s as usize].readers.iter().map(|&(r, _)| (r, false)));
            }
        }
    }

    let mut pending = Vec::new();
    let mut component = Vec::new();
    for &root in finished.iter().rev() {
        if !reached.remove(&root) {
            continue;
        }
        component.clear();
        pending.push(root);
        while let Some(s) = pending.pop() {
            component.push(s);
            for &input in &links[s as usize].inputs {
                if reached.remove(&input) {
                    pending.push(input);
                }
            }
        }
        let circle = component.len() > 1 || links[root as usize].inputs.contains(&root);
        let leader = circle.then_some(root);
        for &s in &component {
            let link = &mut links[s as usize];
            if link.leader.is_some() != circle {
                wake.push(s);
            }
            link.leader = leader;
            // A former leader must not retain the old circle's allocation.
            link.group = if leader == Some(s) {
                component.as_slice().into()
            } else {
                Box::default()
            };
        }
        let rank = component
            .iter()
            .flat_map(|&s| &links[s as usize].inputs)
            .map(|&i| &links[i as usize])
            .filter(|input| !circle || input.leader != leader)
            .map(|input| input.rank + 1)
            .max()
            .unwrap_or(0);
        for &s in &component {
            links[s as usize].rank = rank;
        }
    }
    finished
}
