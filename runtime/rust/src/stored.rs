//! [`stored!`](crate::stored!): how generated code gets a struct that may lie in
//! a frame. `registered!` checks the engine's own types. This file and
//! `memory` are the only places that write `unsafe` in the engine.

use std::marker::PhantomData;

use hgl_value_rules::compare::CmpResult;
use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time};
use hgl_value_rules::tenors::Tenor;

use crate::memory::{Frame, Link, Slab, Stored};
use crate::numbers::ByNumber;

/// Writes a struct and its [`Stored`](crate::memory::Stored), and refuses
/// one with a field that is not `Stored`.
///
/// Generated code forbids `unsafe`, so it cannot write the `impl` itself.
/// The compiler does not apply that lint to what another crate's macro
/// writes.
///
/// ```no_run,standalone_crate
/// #![forbid(unsafe_code)]
/// use hgl_engine::memory::Stamped;
///
/// hgl_engine::stored! {
///     /// A node that counts, with its output.
///     pub struct Count {
///         seen: i64,
///         out: Stamped<i64>,
///     }
/// }
/// let count = Count { seen: 0, out: Stamped::never(0) };
/// ```
#[macro_export]
macro_rules! stored {
    (
        $(#[$attribute:meta])*
        $visible:vis struct $name:ident {
            $($(#[$field_attribute:meta])* $field_visible:vis $field:ident: $type:ty),* $(,)?
        }
    ) => {
        $(#[$attribute])*
        $visible struct $name {
            $($(#[$field_attribute])* $field_visible $field: $type,)*
        }

        // The pattern names every field, or it does not compile: so what is
        // checked is the struct as it is, after any attribute changed it.
        const _: fn(&$name) = |value| {
            fn stored<T: $crate::memory::Stored>(_: &T) {}
            let $name { $($field),* } = value;
            $(stored($field);)*
        };

        // SAFETY: every field is `Stored`, by the check above.
        unsafe impl $crate::memory::Stored for $name {}
        impl $crate::mesh::Moving for $name {}
    };
}

/// What may be a field of an engine type in a frame.
///
/// # Safety
///
/// A part must meet the safety requirements of [`Stored`].
pub(crate) unsafe trait Part: 'static + Send + Sync {}

/// Claims for types whose fields the registration macro cannot check.
macro_rules! given {
    (scalars: $($ty:ty),*) => {
        given!(Stored: $($ty),*);
        $(impl crate::mesh::Moving for $ty {})*
    };
    ($of:ident: $($name:ty),*) => {$(
        // SAFETY: these values change only through `&mut`, and any owned
        // allocation has a destructor.
        unsafe impl $of for $name {}
    )*};
}

// TYPE-2. Calendar values contain only an integer. Like the other scalars,
// they can move between frames without retaining a reference to either.
// TYPE-17. A tenor has two integers. No connection carries one: a node keeps it.
given!(scalars: (), CmpResult, bool, i64, f64, Date, DateTime, CivilDateTime, Time, Duration, Tenor);
given!(Part: u8, u16, u32, u64, usize, Frame, Slab, std::sync::Arc<str>, &'static str,
    std::sync::Arc<dyn crate::refs::AnyKey>, std::collections::BTreeSet<(i64, u32)>);

// SAFETY: the same requirements as `Stored`.
unsafe impl<T: Stored> Part for T {}
// SAFETY: the elements lie behind a pointer and are dropped by the collection.
unsafe impl<T: 'static + Send + Sync> Stored for Vec<T> {}
// SAFETY: as for `Vec`. A downstream crate could implement `Stored` for
// `Box` of its own type, so a separate `Part` impl would overlap.
unsafe impl<T: 'static + Send + Sync + ?Sized> Stored for Box<T> {}
// SAFETY: the entries lie in the map's allocation and are dropped by it.
// Its hasher is stateless.
unsafe impl<K: 'static + Send + Sync, V: 'static + Send + Sync> Part for ByNumber<K, V> {}
// SAFETY: one `Part` or none.
unsafe impl<T: Part> Stored for Option<T> {
    const OPTIONAL: bool = true;
}
// SAFETY: both fields are `Part`.
unsafe impl<A: Part, B: Part> Part for (A, B) {}
// SAFETY: all elements are `Part`.
unsafe impl<T: Part, const N: usize> Part for [T; N] {}
// SAFETY: the marker holds no value of `T`.
unsafe impl<T: 'static> Part for PhantomData<fn(T) -> T> {}
// SAFETY: offsets and a marker.
unsafe impl<T: 'static> Part for Link<T> {}

/// Checks every field of an engine type before implementing [`Stored`].
/// For example, `registered! { [] Alarm { Self { wakes, drops } } }`.
/// The brackets hold the generic parameters. The exhaustive match requires
/// every variant and field, and each field must be a [`Part`].
/// The usual form registers a whole value for moving mesh readers.
/// In-place collections use `@checked` and supply their own snapshot.
macro_rules! registered {
    ([$($of:tt)*] $name:ty { $($fields:tt)* }) => {
        $crate::stored::registered! { @checked [$($of)*] $name { $($fields)* } }
        impl<$($of)*> $crate::mesh::Moving for $name {}
    };
    (@checked [$($of:tt)*] $name:ty {
        $(Self $(::$variant:ident)? $(($($at:ident),* $(,)?))? $({ $($field:ident),* $(,)? })?),* $(,)?
    } $( $method:item )*) => {
        const _: () = {
            #[allow(dead_code, reason = "a type with no field has none to check")]
            fn part<T: $crate::stored::Part>(_: &T) {}

            #[allow(dead_code, reason = "only the type check is needed")]
            trait Checked {
                fn check(&self);
            }

            impl<$($of)*> Checked for $name {
                fn check(&self) {
                    match self {
                        $(Self $(::$variant)? $(($($at),*))? $({ $($field),* })? => {
                            $($(part($at);)*)?
                            $($(part($field);)*)?
                        })*
                    }
                }
            }
        };

        // SAFETY: the exhaustive match checks that every field is a `Part`.
        #[allow(unsafe_code, reason = "each field is checked")]
        unsafe impl<$($of)*> $crate::memory::Stored for $name {
            $( $method )*
        }
    };
}
pub(crate) use registered;
