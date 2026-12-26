//! [`stored!`](crate::stored!): how generated code gets a struct that may lie in
//! a frame. What it writes is the one use of `unsafe` outside `memory`.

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
    };
}
