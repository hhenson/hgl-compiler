//! Everything the hgraph target builds with ([`Toolchain`]), put together
//! from the libraries chosen, the environment and the `PATH`.

use std::path::{Path, PathBuf};

use hgl_driver::target::Optimisation;

use super::choice::{Build, Hgraph};
use super::compiler::{Family, compiler, linker_version, optimisation_flag};
use crate::hgraph::build::Interrupt;

/// The variable whose flags are added to every compile and link.
pub(super) const FLAGS: &str = "HGL_CPP_FLAGS";

/// Everything the hgraph target builds with, as it was found.
#[derive(Debug, Clone)]
pub(in crate::hgraph) struct Toolchain {
    /// hgraph's SDK and its dependencies.
    pub(super) hgraph: Hgraph,
    /// The C++ compiler.
    pub(super) compiler: PathBuf,
    /// Its family, the platform's.
    pub(super) family: Family,
    /// Its version, as [`Family::identify`] gives it.
    pub(super) version: String,
    /// The version line printed by the compiler's verbose probe.
    pub(super) banner: Option<String>,
    /// `ninja`.
    pub(super) ninja: Option<PathBuf>,
    /// The selected `ld.lld`'s version, empty if it reports none.
    pub(super) lld: Option<String>,
    /// What `HGL_CPP_FLAGS` adds, preceded by the flags of a debug build.
    pub(super) flags: Vec<String>,
    /// True for a debug build: generated units and the runtime library
    /// are built for debugging, whichever build of hgraph's libraries
    /// [`choose`](super::choice::choose) gave.
    pub(super) debug: bool,
    /// Skip both the header build and its use in module compilations.
    pub(super) no_pch: bool,
}

impl Toolchain {
    /// Builds a toolchain description around `hgraph`, probing the
    /// platform's C++ compiler and tools as the environment says.
    pub(in crate::hgraph) fn from_hgraph(
        hgraph: Hgraph,
        debug: bool,
        no_pch: bool,
        interrupt: &Interrupt,
    ) -> Result<Toolchain, String> {
        let mut toolchain = Toolchain::with(hgraph, no_pch, interrupt)?;
        if debug {
            toolchain.flags.splice(
                ..0,
                [optimisation_flag(Optimisation::None), "-g".to_string()],
            );
            toolchain.debug = true;
        }
        Ok(toolchain)
    }

    /// hgraph's libraries this toolchain links.
    pub(in crate::hgraph) fn hgraph(&self) -> &Hgraph {
        &self.hgraph
    }

    /// The toolchain that links `hgraph`, with the compiler and the
    /// tools found as the environment says.
    fn with(hgraph: Hgraph, no_pch: bool, interrupt: &Interrupt) -> Result<Toolchain, String> {
        let family = Family::of_platform();
        let (compiler, version, banner) = compiler(family, interrupt)?;
        let ninja = which::which("ninja").ok();
        let lld = if family.links_with_lld() {
            which::which("ld.lld")
                .ok()
                .map(|path| linker_version(&path, interrupt))
        } else {
            None
        };
        let flags = std::env::var(FLAGS)
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        Ok(Toolchain {
            hgraph,
            compiler,
            family,
            version,
            banner,
            ninja,
            lld,
            flags,
            debug: false,
            no_pch,
        })
    }

    /// CMake's build type of the runtime library and of the description of
    /// a program, which picks the configuration of what a package imports
    /// where it imports more than one: the libraries' own, `Debug` for
    /// hgraph's libraries built for debugging and `Release` for the
    /// optimised ones, so that a program links the build of fmt and spdlog
    /// hgraph's libraries were built against.
    pub(super) fn build_type(&self) -> &'static str {
        match self.hgraph.build {
            Build::Debug => "Debug",
            Build::Optimised => "Release",
        }
    }

    /// Which compiler can precompile generated headers for this build.
    pub(in crate::hgraph) fn pch_family(&self) -> Option<Family> {
        (!self.no_pch).then_some(self.family)
    }

    /// Ninja is needed on a build miss, after reuse has been considered.
    pub(in crate::hgraph) fn ninja(&self) -> Result<&Path, String> {
        self.ninja.as_deref().ok_or_else(|| {
            "`ninja` is not on the PATH: the hgraph target builds with it (https://ninja-build.org)"
                .to_string()
        })
    }
}
