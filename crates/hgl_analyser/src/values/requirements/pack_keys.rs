//! The keys that a quantifier over `arg_keys(Ps)` visits where the call gives
//! `Ps` a pack of the generic body it is written in (GEN-7c, GEN-10a). That
//! pack stands as one entry, whatever number of types an instance gives it, so
//! its keys are as many as its bounds guarantee, and then one not known.

use crate::hir::{PackKey, TypePackArgument};
use crate::program::Program;
use crate::types::ConstantValue;
use crate::values::inference::unsaid;
use crate::values::pack_lengths::pack_lengths;

/// One pass of the quantifier.
pub(super) struct Pass {
    /// The position in the pack of the entry that has the type of this key.
    pub(super) entry: usize,
    /// The key, `Unknown` where instances differ in it.
    pub(super) value: ConstantValue,
    /// Whether every instance has this key.
    pub(super) exists: bool,
}

/// The key that `key` writes. `None` for a position no `i64` holds.
pub(super) fn value(key: &PackKey) -> Option<ConstantValue> {
    Some(match key {
        PackKey::Name(name) => ConstantValue::Str(name.clone()),
        PackKey::Position(position) => ConstantValue::Int(i64::try_from(*position).ok()?),
    })
}

/// The passes over the keys of `pack`, in its order.
pub(super) fn passes(program: &Program, pack: &TypePackArgument) -> Vec<Pass> {
    let unknown = || unsaid().value;
    // GEN-32 (proposed): the keys that named arguments gave the pack are as
    // many as its types, though one entry stands for several of those.
    if pack.keys.iter().any(|key| matches!(key, PackKey::Name(_))) {
        let written = pack.keys.iter().enumerate();
        return written
            .map(|(entry, key)| Pass {
                entry,
                value: value(key).unwrap_or_else(unknown),
                exists: true,
            })
            .collect();
    }
    // The position of the next entry, until a pack of no one length moves it.
    let mut next = Some(0i64);
    let mut passes = Vec::new();
    for (entry, ty) in pack.types.iter().enumerate().take(pack.keys.len()) {
        let source = pack.element_source(ty).0;
        let (minimum, maximum) = source.map_or((1, Some(1)), |at| {
            pack_lengths(program, at).unwrap_or((0, None))
        });
        // Past the limit on instances the guaranteed keys stand as one.
        let told = usize::try_from(minimum).is_ok_and(|count| count <= crate::INSTANCES);
        for _ in 0..if told { minimum } else { 0 } {
            let value = next.map_or_else(unknown, ConstantValue::Int);
            next = next.and_then(|at| at.checked_add(1));
            passes.push(Pass {
                entry,
                value,
                exists: true,
            });
        }
        if !told || maximum != Some(minimum) {
            next = None;
            passes.push(Pass {
                entry,
                value: unknown(),
                exists: !told,
            });
        }
    }
    passes
}
