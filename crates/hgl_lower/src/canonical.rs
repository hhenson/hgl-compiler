//! Canonical text of a type and of a generic argument, as the analyser
//! writes it ([`hgl_analyser::canonical`]). Part of lowering's interface:
//! a transpiler names what it writes for a type's application with it.

pub use hgl_analyser::canonical::{canonical, canonical_argument};
