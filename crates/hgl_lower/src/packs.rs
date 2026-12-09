//! Concrete parameter lists for instances with packs or function
//! parameters (FN-8, GEN-10, FN-17), as the analyser's monomorphisation
//! pass gives them ([`hgl_analyser::pack_slots`]). A configuration
//! parameter keeps its own slot, as the separator does when Core's
//! `join` pieces are expanded (FN-18, OPS-11).

pub(crate) use hgl_analyser::pack_slots::{Captures, Slot};
