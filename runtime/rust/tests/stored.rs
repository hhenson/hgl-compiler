//! `stored!` as a generated crate uses it: from outside the engine, with
//! `unsafe` forbidden. What it refuses is in the engine's `src/refused.rs`.

#![forbid(unsafe_code)]

use hgl_engine::memory::{Stamped, Stored};

hgl_engine::stored! {
    /// Its attributes stay.
    #[derive(Clone, Debug, PartialEq)]
    struct Pair {
        /// A field's too.
        bid: f64,
        ask: f64,
    }
}

hgl_engine::stored! {
    /// A struct of the macro is a field of another, and a stamped one.
    pub struct Node {
        seen: i64,
        /// The last pair read.
        pub last: Pair,
        out: Stamped<Pair>,
        open: bool
    }
}

hgl_engine::stored! {
    /// A node with nothing to keep.
    struct Empty {}
}

/// Compiles for a stored type only.
fn is_stored<T: Stored>(_: &T) {}

#[test]
fn the_macro_writes_the_struct_and_its_stored() {
    let pair = Pair { bid: 1.0, ask: 2.0 };
    let node = Node {
        seen: 3,
        last: pair.clone(),
        out: Stamped::never(pair.clone()),
        open: true,
    };
    is_stored(&node);
    is_stored(&node.out);
    is_stored(&Empty {});
    assert_eq!((node.seen, &node.last, node.open), (3, &pair, true));
}
