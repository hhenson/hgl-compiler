//! Where the code being read stands (layer 7, typing: state).
//!
//! [`Modes`](super::modes::Modes) keeps that in seven flags. [`Place::of`]
//! lists the combinations they may have, each a place of its own. In a debug
//! build the setters of `Modes` refuse any other. Readers still ask for a flag.

use super::modes::Initializer;
use crate::hir::Hook;

/// Where the code being read stands. `graph` is true where it composes there
/// (FN-3), as an `eval`'s call and a temporal callback do in any place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// A value function, a default or a constant. The flags are the same at
    /// the top of a node, and of a source between its passes.
    Value,
    /// A graph's body (FN-3).
    Composition,
    /// Value code that selects among all candidates: a test, a `bind` or a
    /// run statement (TST-3, SVC-11, UNIT-14).
    Code { graph: bool },
    /// A statement that sets an application's store (UNIT-14).
    Store { graph: bool },
    /// The block of a hook (TIME-3).
    Hook { hook: Hook, graph: bool },
    /// The condition of a `when` (TIME-3). `hook` is false in what leaves
    /// the hook there: a `type(...)` (TYPE-18) or a temporal callback.
    Header { hook: bool, graph: bool },
    /// The initializer of a `state` or a `cache` (TIME-1, TIME-5).
    Initializer { of: Initializer, graph: bool },
    /// A statement of a source that can yield (SOURCE-1).
    Pass { graph: bool },
    /// The condition of an `expect` line (FN-20).
    Expect { graph: bool },
}

/// The flags of `Modes` that say where the code stands.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Flags {
    pub(super) graph: bool,
    pub(super) value_code: bool,
    pub(super) hook: Option<Hook>,
    pub(super) header: bool,
    pub(super) initializer: Option<Initializer>,
    pub(super) generating: bool,
    pub(super) expecting: bool,
}

impl Place {
    /// The place that `flags` mean; `None` where no code stands so.
    pub(super) fn of(flags: Flags) -> Option<Self> {
        let graph = flags.graph;
        let phase = (flags.value_code, flags.generating, flags.expecting);
        Some(match (phase, flags.hook, flags.header, flags.initializer) {
            ((false, false, false), None, false, None) if graph => Self::Composition,
            ((false, false, false), None, false, None) => Self::Value,
            ((true, false, false), None, false, None) => Self::Code { graph },
            ((true, false, false), Some(Hook::Start), false, None) => Self::Store { graph },
            ((false, false, false), Some(hook), false, None) => Self::Hook { hook, graph },
            ((false, false, false), None | Some(Hook::When), true, None) => Self::Header {
                hook: flags.hook.is_some(),
                graph,
            },
            ((false, false, false), None, false, Some(of)) => Self::Initializer { of, graph },
            ((false, true, false), None, false, None) => Self::Pass { graph },
            ((false, false, true), None, false, None) => Self::Expect { graph },
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_listed_combination_of_flags_has_its_own_place() {
        let none = Flags::default();
        #[rustfmt::skip]
        let listed: [(Flags, fn(bool) -> Place); 12] = [
            (none, |graph| if graph { Place::Composition } else { Place::Value }),
            (Flags { value_code: true, ..none }, |graph| Place::Code { graph }),
            (Flags { value_code: true, hook: Some(Hook::Start), ..none }, |graph| Place::Store { graph }),
            (Flags { hook: Some(Hook::Start), ..none }, |graph| Place::Hook { hook: Hook::Start, graph }),
            (Flags { hook: Some(Hook::When), ..none }, |graph| Place::Hook { hook: Hook::When, graph }),
            (Flags { hook: Some(Hook::Stop), ..none }, |graph| Place::Hook { hook: Hook::Stop, graph }),
            (Flags { hook: Some(Hook::When), header: true, ..none }, |graph| Place::Header { hook: true, graph }),
            (Flags { header: true, ..none }, |graph| Place::Header { hook: false, graph }),
            (Flags { initializer: Some(Initializer::State), ..none }, |graph| Place::Initializer { of: Initializer::State, graph }),
            (Flags { initializer: Some(Initializer::Cache), ..none }, |graph| Place::Initializer { of: Initializer::Cache, graph }),
            (Flags { generating: true, ..none }, |graph| Place::Pass { graph }),
            (Flags { expecting: true, ..none }, |graph| Place::Expect { graph }),
        ];
        for (flags, place) in listed {
            for graph in [false, true] {
                assert_eq!(Place::of(Flags { graph, ..flags }), Some(place(graph)));
            }
        }
        // Of all 384 combinations no other has a place, and no two share one.
        let mut places = Vec::new();
        for bits in 0..32_u8 {
            let bit = |at: u8| bits & (1 << at) != 0;
            for hook in [None, Some(Hook::Start), Some(Hook::When), Some(Hook::Stop)] {
                for initializer in [None, Some(Initializer::State), Some(Initializer::Cache)] {
                    #[rustfmt::skip]
                    let flags = Flags {
                        graph: bit(0), value_code: bit(1), header: bit(2),
                        generating: bit(3), expecting: bit(4), hook, initializer,
                    };
                    places.extend(Place::of(flags));
                }
            }
        }
        assert_eq!(places.len(), 2 * listed.len());
        while let Some(place) = places.pop() {
            assert!(!places.contains(&place), "{place:?} is shared");
        }
    }
}
