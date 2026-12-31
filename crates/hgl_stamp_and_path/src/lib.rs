//! Two readings that the hgraph driver and the build tool must make alike:
//! an SDK's stamp, `hgl-sdk.txt` ([`Stamp`]), and the links of a path
//! ([`resolve_path()`]). It is a support crate, outside the compiler's stages.
//!
//! Keep it std-only, in edition 2021 syntax: a standalone CMake build
//! compiles it with `rustc`, without Cargo
//! (`crates/hgl_build_tool/check-sdk-stamp`).

mod resolve_path;
mod sdk_stamp;

pub use resolve_path::resolve_path;
pub use sdk_stamp::Stamp;
