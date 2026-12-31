//! The C++ toolchain the hgraph target builds with: hgraph's C++ SDK and
//! its dependencies, the compiler, `ninja`, `cmake`, and a fast linker
//! where there is one; and what is made once for each of them and kept:
//! the runtime library, a description of how a generated unit is
//! compiled and an executable linked, and optionally a precompiled header.
//!
//! `HGL_HGRAPH_SDK` and `HGL_HGRAPH_DEPS` name the SDK's install
//! prefix and its dependency prefix. Either can also come from the
//! release's `libexec` alongside the resolved executable. A debug build
//! links hgraph's libraries built for debugging where they are given
//! ([`choice`]): those `HGL_HGRAPH_DEBUG` names, or those the optional
//! `hgl-debug` package installs in the release's `libexec`. The
//! compiler is of the platform's family (`docs/hgraph-target.md`): GCC 15
//! or later on Linux, Apple clang 21 or later on macOS; the one `CXX`
//! names, or else the first of the family's on the `PATH`. What the
//! driver does differently for a family is said by [`Family`] alone.
//! `HGL_CPP_FLAGS` adds flags to every compile and link, the runtime
//! library's too: `-O2`, `-g`, or the sanitizers.
//!
//! What is made for a toolchain is kept under the cache, in a directory
//! named by a hash of everything it depends on ([`key`]): which build of hgraph's
//! libraries it links, the SDK's headers and libraries, the dependency
//! headers, CMake packages and libraries, the compiler's file, build banner
//! and environment, the selected fast linker's version, the flags, and
//! the runtime sources.
//! It is made once, under a lock, by CMake ([`preparation`]):
//!
//! 1. the runtime library's project (`runtime/hgraph`, carried by `hgl`)
//!    is configured, built and installed, as `libhglrt`, or the copy
//!    that another run left is taken, where `HGL_NATIVE_LIBRARIES` names
//!    a directory of them ([`library`]);
//! 2. a small project of this driver's own, a program that links the
//!    runtime library, is configured, and CMake's file API describes how
//!    CMake would compile and link it: the flags, defines and include
//!    directories hgraph's CMake package asks for, and the libraries in
//!    order. That is the description every generated unit is compiled
//!    with, written to `description.json` ([`description`]);
//! 3. unless disabled, the runtime library's header is precompiled
//!    with those flags.

mod choice;
mod cmake;
mod compiler;
mod description;
mod entry;
#[cfg(test)]
mod fixtures;
mod identity;
mod key;
mod library;
mod package;
mod preparation;
mod toolchain;

#[cfg(test)]
pub(super) use choice::Build;
pub(super) use choice::{Hgraph, chosen};
pub(super) use cmake::last_lines;
pub(super) use compiler::Family;
pub(super) use description::{Description, library_path};
pub(super) use entry::{owns_toolchain, toolchain_directory};
pub(super) use toolchain::Toolchain;
