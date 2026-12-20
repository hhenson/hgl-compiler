//! Manifest, release and lock tests for hgl-compiler#1900 and #1927.

mod edit;
mod lock;
mod manifest;
mod release;
mod resolve;

use std::path::Path;

use crate::{Manifest, Parsed};

/// A manifest read from `text` as if it were `/p/hgl.toml`.
pub(crate) fn parse(text: &str) -> Result<Parsed, crate::Error> {
    Manifest::parse(Path::new("/p/hgl.toml"), text)
}

/// A manifest that must read without a warning.
pub(crate) fn manifest(text: &str) -> Manifest {
    let parsed = parse(text).expect("the manifest reads");
    assert_eq!(parsed.warnings, []);
    parsed.manifest
}

/// A commit id of forty `digit`s.
pub(crate) fn commit(digit: char) -> String {
    digit.to_string().repeat(40)
}
