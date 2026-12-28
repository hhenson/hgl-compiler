//! The bounded numbering that wiring makes for what may refer to itself: the
//! instances of a mesh (MESH-9) and the layouts of a dispatch (GEN-39g.6),
//! which share their bound and their failure (GEN-40).

use std::collections::HashMap;
use std::hash::Hash;

/// Wiring failed at the call or ask that exceeded the bound.
#[derive(Debug, PartialEq, Eq)]
pub struct Limit {
    /// Catalogued diagnostic (GEN-42).
    pub code: &'static str,
    /// Call site supplied by the wiring.
    pub at: &'static str,
}

/// The number of `name`, and whether this is the first call to ask for it. A
/// new one is numbered by `next` before anything is wired for it, so that a
/// recursive call finds it. A known one is found at the bound too. The call
/// at `at` fails where `known` holds `bound` names already.
pub(crate) fn reserve<K: Eq + Hash, N: Copy>(
    known: &mut HashMap<K, N>,
    bound: usize,
    name: K,
    at: &'static str,
    next: impl FnOnce() -> N,
) -> Result<(N, bool), Limit> {
    if let Some(&number) = known.get(&name) {
        return Ok((number, false));
    }
    if known.len() >= bound {
        return Err(Limit {
            code: "graph.instance_limit",
            at,
        });
    }
    let number = next();
    known.insert(name, number);
    Ok((number, true))
}
