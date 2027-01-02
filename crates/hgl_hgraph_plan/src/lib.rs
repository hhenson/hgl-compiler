//! The analyses that the hgraph target alone needs of an analysed program.
//!
//! ```text
//! (hgl_lower) --> `Lowered` --[hgl_hgraph]--> C++
//!                                  |
//!                                  asks hgl_hgraph_plan
//! ```
//!
//! This crate sits between lowering (`hgl_lower`) and the C++ emitter
//! (`hgl_hgraph`). The emitter names these analyses here; no other target
//! uses them. Their code is still in `hgl_lower`, and this crate passes on
//! its two modules:
//!
//! * [`references`]: which connections may flow to a reference input or a
//!   whole-parameter follower (CTRL-2, TIME-10, FN-16);
//! * [`writes`]: whether a node can act on its result more than once in an
//!   evaluation, and so holds the net change (TIME-7, END-5).

// `pub use` of a module makes it part of this crate's interface, under the
// same name: `hgl_hgraph_plan::references` is `hgl_lower::references`.
pub use hgl_lower::{references, writes};
