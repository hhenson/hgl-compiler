//! How a generated workspace is compiled, as one value.
//!
//! The manifests write it (`manifests`) and the build names it to Cargo
//! (`cargo`), so the two cannot disagree. Each setting that a program's speed or
//! its checks rest on is written, and none of them is left to Cargo's defaults.

use std::fmt::Write as _;

use hgl_driver::target::Optimisation;

/// The settings of a build, for every crate of the workspace. The carried
/// crates have a level of their own in a build that is not a release build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Profile {
    /// The profile of Cargo's that is built with: `dev` or `release`. The two
    /// have directories of their own under `target`.
    pub(crate) name: &'static str,
    pub(crate) opt_level: u8,
    /// Whether the crates are optimised as one when they are linked.
    pub(crate) lto: bool,
    /// Into how many parts a crate is compiled at once. `None` is Cargo's
    /// choice, which only the time of a `dev` build depends on.
    pub(crate) codegen_units: Option<u32>,
    pub(crate) overflow_checks: bool,
    pub(crate) debug_assertions: bool,
}

impl Profile {
    /// The profile that `--optimise` asks for.
    pub(crate) fn of(optimisation: Optimisation) -> Self {
        let dev = |opt_level| Self {
            name: "dev",
            opt_level,
            lto: false,
            codegen_units: None,
            overflow_checks: true,
            debug_assertions: true,
        };
        match optimisation {
            Optimisation::None => dev(0),
            Optimisation::Normal => dev(2),
            Optimisation::Full => Self {
                name: "release",
                opt_level: 3,
                lto: true,
                codegen_units: Some(1),
                // Cargo's own release profile leaves these out.
                overflow_checks: true,
                debug_assertions: false,
            },
        }
    }

    /// Appends the profile's table to the workspace's `manifest`.
    pub(crate) fn write(&self, manifest: &mut String) {
        let Self {
            name,
            opt_level,
            lto,
            codegen_units,
            overflow_checks,
            debug_assertions,
        } = self;
        // Writing to a `String` cannot fail. The engine needs unwinding. With
        // line tables a panic names its lines, and Cargo strips nothing.
        let _ = write!(
            manifest,
            "\n[profile.{name}]\nopt-level = {opt_level}\nlto = {lto}\npanic = \"unwind\"\n\
             overflow-checks = {overflow_checks}\ndebug-assertions = {debug_assertions}\n\
             debug = \"line-tables-only\"\n"
        );
        if let Some(units) = codegen_units {
            let _ = writeln!(manifest, "codegen-units = {units}");
        }
    }
}
