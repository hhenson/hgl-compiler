//! The engine of the hgl-rust runtime: the library that a Rust program
//! generated from HGL runs on.
//!
//! It is no stage of the compiler, and nothing in the compiler uses it. The
//! design is in `docs/design/hgl-rust/`, `DESIGN.md` first. So far it has
//! one part, [`memory`]: the values of a graph in one block of memory, and
//! the views through which a node reads and writes them. It runs no node yet.
//!
//! `unsafe` stands in `memory` and in what [`stored!`] writes, and nowhere
//! else. The crate denies it, and generated code forbids it.

// `expect` and not `allow`: once the engine uses all of the module, the
// compiler asks for this line to go.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the plan and the walk, its users, are not written"
    )
)]
#[allow(
    unsafe_code,
    reason = "the one module that sees bytes of a block as values"
)]
pub mod memory;
#[cfg(doctest)]
mod refused;
mod stored;
