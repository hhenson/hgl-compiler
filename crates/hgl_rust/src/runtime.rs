//! The Rust crates that a generated program needs, as `hgl` carries them: the
//! engine, the test host and the arithmetic. No crate of anyone else is among
//! them, so a program is built with no network and nothing vendored.
//!
//! The build script puts their sources in; the build driver writes them out,
//! with manifests of its own.

/// Each carried source and its test fixtures: the path in a generated
/// workspace, with `/` between its parts, and its text, in path order.
pub static FILES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/runtime_files.rs"));

/// The oldest Rust that a generated program is built with: the one this `hgl`
/// was built and tested with (`rust-toolchain.toml`). A newer one is accepted.
pub const OLDEST_RUST: &str = env!("HGL_OLDEST_RUST");

/// A carried crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carried {
    /// Its package.
    pub name: &'static str,
    /// Its directory in a generated workspace.
    pub directory: &'static str,
    /// The packages it depends on, all of them carried too.
    pub uses: &'static [&'static str],
    /// Opt-in Cargo features with no dependencies or implied features.
    pub features: &'static [&'static str],
}

/// The engine.
pub const ENGINE: Carried = Carried {
    name: "hgl_engine",
    directory: "runtime/engine",
    uses: &[VALUE_RULES.name],
    // #3580, #5623: the table benchmark's counters and those of a run's work are
    // off in generated programs.
    features: &["table-reads", "work-counts"],
};

/// The host of a program's tests.
pub const TEST_HOST: Carried = Carried {
    name: "hgl_test_host",
    directory: "runtime/test_host",
    uses: &[ENGINE.name, VALUE_RULES.name],
    features: &[],
};

/// The arithmetic of `i64` and `f64`.
pub const VALUE_RULES: Carried = Carried {
    name: "hgl_value_rules",
    directory: "runtime/value_rules",
    uses: &[],
    features: &[],
};

/// Every carried crate.
pub const CRATES: [Carried; 3] = [ENGINE, TEST_HOST, VALUE_RULES];
