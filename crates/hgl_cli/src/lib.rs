//! Library surface of `hgl_cli`, sharing project-root resolution with the
//! binary (`src/main.rs`) and its integration tests (`tests/`).
//!
//! This crate sits at the entry of the pipeline: it turns a directory's
//! `hgl.toml` and `hgl.lock` into the [`hgl_driver::tree::SourcePath`] roots
//! that source discovery reads.

pub mod project_roots;
