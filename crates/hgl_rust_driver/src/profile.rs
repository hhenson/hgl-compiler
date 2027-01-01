//! How a generated workspace is compiled, as one value.
//!
//! The manifests write it (`manifests`) and the build hands it to Cargo
//! (`cargo`), so the two cannot disagree. Each setting that a program's speed or
//! its checks rest on is written, and none of them is left to Cargo's defaults.

use std::fmt::Write as _;

use hgl_driver::target::Optimisation;

/// The level of the carried crates: they are called in every cycle.
pub(crate) const CARRIED_LEVEL: u8 = 3;

/// The settings of a build, for every crate of the workspace. The carried
/// crates have a level of their own in a build that is not a release build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Profile {
    /// The profile of Cargo's that is built with: `dev` or `release`. The two
    /// have directories of their own under `target`.
    pub(crate) name: &'static str,
    /// Cargo's `opt-level`, from 0 to 3, of each crate with no level of its own.
    pub(crate) opt_level: u8,
    /// Whether the crates are optimised as one when they are linked.
    pub(crate) lto: bool,
    /// Into how many parts a crate is compiled at once. `None` is Cargo's
    /// choice, which only the time of a `dev` build depends on.
    pub(crate) codegen_units: Option<u32>,
    /// Whether Rust's own integer arithmetic panics where it overflows.
    pub(crate) overflow_checks: bool,
    /// Whether `debug_assert!` checks, which the carried crates have.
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

    /// Each setting that a program's speed or its checks rest on, by its name
    /// in Cargo and its value in TOML.
    fn settings(&self) -> Vec<(&'static str, String)> {
        let mut settings = vec![
            ("opt-level", self.opt_level.to_string()),
            ("lto", self.lto.to_string()),
            // The engine needs unwinding.
            ("panic", "\"unwind\"".to_string()),
            ("overflow-checks", self.overflow_checks.to_string()),
            ("debug-assertions", self.debug_assertions.to_string()),
        ];
        if let Some(units) = self.codegen_units {
            settings.push(("codegen-units", units.to_string()));
        }
        settings
    }

    /// Appends the profile's table to the workspace's `manifest`, for a build
    /// by hand too.
    pub(crate) fn write(&self, manifest: &mut String) {
        // Writing to a `String` cannot fail.
        let _ = writeln!(manifest, "\n[profile.{}]", self.name);
        for (setting, value) in self.settings() {
            let _ = writeln!(manifest, "{setting} = {value}");
        }
        // With line tables a panic names its lines, and Cargo strips nothing.
        // No check rests on them, so the user's environment may change them.
        manifest.push_str("debug = \"line-tables-only\"\n");
    }

    /// Cargo's options that choose the profile and hold it to its settings. A
    /// Cargo configuration file or a variable such as `CARGO_PROFILE_DEV_LTO`
    /// goes before a manifest, and `--config` before both.
    pub(crate) fn arguments(&self) -> Vec<String> {
        let mut arguments = vec!["--profile".to_string(), self.name.to_string()];
        for (setting, value) in self.settings() {
            arguments.push("--config".to_string());
            arguments.push(format!("profile.{}.{setting}={value}", self.name));
        }
        arguments
    }

    /// The compiler's flags that hold each crate to what all of them share, for
    /// `CARGO_ENCODED_RUSTFLAGS`. Cargo takes a package's own settings in the
    /// user's configuration before [`Self::arguments`], and a package can be
    /// named there in many ways. The flags come after all of them, and the
    /// compiler takes the last.
    pub(crate) fn flags(&self) -> String {
        let on = |on| if on { "on" } else { "off" };
        let mut flags = vec![
            format!("-Coverflow-checks={}", on(self.overflow_checks)),
            format!("-Cdebug-assertions={}", on(self.debug_assertions)),
        ];
        // Below it the carried crates have another level than the generated.
        if self.opt_level == CARRIED_LEVEL {
            flags.push(format!("-Copt-level={}", self.opt_level));
        }
        if let Some(units) = self.codegen_units {
            flags.push(format!("-Ccodegen-units={units}"));
        }
        // Cargo separates the flags by this character.
        flags.join("\x1f")
    }
}
