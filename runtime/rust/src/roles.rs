//! What the engine and the writer of generated code have to agree on: how many
//! inputs, settings and dictionaries a node takes, and which scalars have which role.
//!
//! It is plain data and one macro. `crates/hgl_rust` compiles this same file for its
//! limits, so it names nothing of the engine.

/// The most inputs of a node: the engine has them as a tuple (`piece.rs`).
pub const MOST_INPUTS: usize = 12;

/// The most settings where the key of a shared call is a tuple (FN-3): Rust compares and
/// hashes none that is longer. The key is one for a node or a source with a text or a list
/// among its settings, and for each lifted call. Any other node or source has an array, of
/// any length.
#[allow(
    dead_code,
    reason = "the engine takes any key: only generated code counts"
)]
pub const MOST_SETTINGS: usize = 12;

/// The most dictionaries that a host splits, the one of explicit keys among them
/// (MAP-5). The bits of the engine's `Up::valid` and `Member` have room for these.
pub const MOST_SPLITS: usize = 4;

/// The scalars and their roles. `roles!(role)` calls the macro `role!` of the caller
/// with each pair, as in `role!(i64 frame)`. That macro writes the `impl` for the roles
/// it knows and nothing for the others. The caller has the types in scope by these names.
///
/// | Role | What the type may be |
/// | --- | --- |
/// | `frame` | What lies in a frame and moves between the members of a mesh |
/// | `setting` | A setting in the identity of a shared call (FN-3) |
/// | `select` | What a `switch` selects by (CTRL-15) |
/// | `branch` | The result of a branch (CTRL-13) |
/// | `record` | What a test records and compares (TST-4) |
/// | `null` | Its nullable is a result of a branch and is recorded too (TYPE-14) |
///
/// `Str` and `Member` lie in frames as well. They are registered where they are
/// declared, as only that checks their fields.
#[doc(hidden)]
#[macro_export]
macro_rules! roles {
    (@each $each_role:ident $($ty:tt: $($role:ident)+;)+) => {
        $($($each_role! { $ty $role })+)+
    };
    ($each_role:ident) => {
        $crate::roles! { @each $each_role
            (): frame setting branch record;
            CmpResult: frame setting select branch record;
            bool: frame setting select branch record null;
            i64: frame setting select branch record null;
            f64: frame setting branch record null;
            Str: select branch record null;
            Member: setting select branch record null;
            Date: frame setting branch record null;
            Time: frame setting branch record null;
            DateTime: frame setting branch record null;
            CivilDateTime: frame setting branch record null;
            Duration: frame setting branch record null;
            Tenor: frame;
        }
    };
}
