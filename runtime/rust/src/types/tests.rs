//! Count child lookups when the engine writes and checks a layout.

use std::cell::Cell;

use super::{TypeDef, Value, put, view};
use crate::value_struct;

thread_local! {
    // Only the test measuring the walk enables the counter.
    static VISITS: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Stop a recursive walk early if it returns.
pub(super) fn record_visit() {
    if let Some(visits) = VISITS.get() {
        assert!(visits < 64, "repeated child walk");
        VISITS.set(Some(visits + 1));
    }
}

/// A 72-byte value with a shared definition must not expand all 8^10
/// paths. Count calls to the actual child callbacks, including the root's.
#[test]
fn fingerprint_reuses_repeated_children() {
    macro_rules! level {
        ($name:ident, $child:ty) => {
            value_struct! {
                #[derive(Default)]
                struct $name, 1, repeated::$name {
                    a: Vec<$child>, b: Vec<$child>, c: Vec<$child>, d: Vec<$child>,
                    e: Vec<$child>, f: Vec<$child>, g: Vec<$child>, h: Vec<$child>,
                }
            }
        };
    }
    level!(A, i64);
    level!(B, A);
    level!(C, B);
    level!(D, C);
    level!(E, D);
    level!(F, E);
    level!(G, F);
    level!(H, G);
    level!(I, H);
    level!(Root, I);

    VISITS.set(Some(0));
    assert_eq!(Root::PARTS[0].definition().name, "list");
    assert_eq!(VISITS.get(), Some(1));

    VISITS.set(Some(0));
    let mut bytes = Vec::new();
    put(&Root::default(), &mut bytes).unwrap();
    assert_eq!(bytes.len(), 72);
    assert!(view::<Root>(&bytes).is_some());
    let def = TypeDef::of::<Root>();
    assert_eq!(def.fingerprint().to_le_bytes(), bytes[..8]);
    assert!((def.view)(&bytes).is_some());
    assert_eq!(VISITS.take(), Some(0));
}
