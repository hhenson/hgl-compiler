//! The question whether a type implements a trait, for the tests of this crate and of
//! the test host. It is exported only for the latter, which is a crate of its own.

/// Whether `$ty` implements `$role`, as in `implements!(i64: Stored)`. The constant of
/// the type itself is there only where the bound holds, and hides the trait's.
#[doc(hidden)]
#[macro_export]
macro_rules! implements {
    ($ty:ty: $role:ident) => {{
        struct Probe<T>(::std::marker::PhantomData<T>);
        #[allow(dead_code, reason = "used only for a type without the role")]
        trait Otherwise {
            const HAS: bool = false;
        }
        impl<T> Otherwise for Probe<T> {}
        #[allow(dead_code, reason = "used only for a type with the role")]
        impl<T: $role> Probe<T> {
            const HAS: bool = true;
        }
        <Probe<$ty>>::HAS
    }};
}
