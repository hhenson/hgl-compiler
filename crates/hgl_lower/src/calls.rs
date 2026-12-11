//! What a call gives what it does not write, as the language says it:
//! the default or the null a parameter left out takes, and a field's
//! default (UNIT-7, UNIT-8, TYPE-5). The analyser works these out
//! ([`hgl_analyser::call_inputs`]); a transpiler writes each call with
//! them. Values supplied in configuration braces keep their parameter
//! slots in the written order (FN-18, EXPR-10: `runtime_arguments`).
//! A keyed map's selected result carries the split dictionary's key type
//! (MAP-4: `keyed_map_call`).

pub use hgl_analyser::call_inputs::*;
