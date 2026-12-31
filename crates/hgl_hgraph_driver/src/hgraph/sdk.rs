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
//! ([`choose`]): those `HGL_HGRAPH_DEBUG` names, or those the optional
//! `hgl-debug` package installs in the release's `libexec`. The
//! compiler is of the platform's family (`docs/hgraph-target.md`): GCC 15
//! or later on Linux, Apple clang 21 or later on macOS; the one `CXX`
//! names, or else the first of the family's on the `PATH`. What the
//! driver does differently for a family is said by [`Family`] alone.
//! `HGL_CPP_FLAGS` adds flags to every compile and link, the runtime
//! library's too: `-O2`, `-g`, or the sanitizers.
//!
//! What is made for a toolchain is kept under the cache, in a directory
//! named by a hash of everything it depends on: which build of hgraph's
//! libraries it links, the SDK's headers and libraries, the dependency
//! libraries, the compiler's file, build banner and environment, the
//! selected fast linker's version, the flags, and the runtime sources.
//! It is made once, under a lock, by CMake:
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
//!    with, written to `description.json`;
//! 3. unless disabled, the runtime library's header is precompiled
//!    with those flags.

use std::ffi::OsString;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use hgl_driver::target::Optimisation;
use serde_json::Value;
use walkdir::WalkDir;

use super::build::{
    Interrupt, lock, native_command, native_tool_command, quoted, write_if_changed, write_text,
};
use super::providers::sdk_headers;
use super::stamp::file_digest;

mod library;
mod package;
#[path = "../../../hgl_build_tool/src/sdk_stamp.rs"]
mod sdk_stamp;
use sdk_stamp::Stamp;

/// The variable that names hgraph's C++ SDK.
pub(super) const SDK: &str = "HGL_HGRAPH_SDK";

/// The variable that names the SDK's dependency prefix.
pub(super) const DEPS: &str = "HGL_HGRAPH_DEPS";

/// The variable that names hgraph's libraries built for debugging, which
/// a debug build links: a directory laid out as a release's `libexec`,
/// with the SDK in `hgraph-sdk` and its dependency prefix in
/// `hgraph-deps`.
pub(super) const DEBUG: &str = "HGL_HGRAPH_DEBUG";

/// The directory of a release's `libexec` that the `hgl-debug` package
/// installs hgraph's libraries built for debugging in, laid out as
/// [`DEBUG`] names one.
const BUNDLED_DEBUG: &str = "hgraph-debug";

/// What a directory of hgraph's libraries holds, as [`DEBUG`] names one
/// and [`BUNDLED_DEBUG`] is: the SDK's CMake package and the dependency
/// prefix's two directories.
const DEBUG_HOLDS: [&str; 3] = [
    "hgraph-sdk/lib/cmake/hgraph/hgraphConfig.cmake",
    "hgraph-deps/include",
    "hgraph-deps/lib",
];

/// The hgraph tag this `hgl` writes C++ for (`HGRAPH_TAG`).
const HGRAPH_TAG: &str = env!("HGL_HGRAPH_TAG");

/// The commit [`HGRAPH_TAG`] is locked to (`HGRAPH_COMMIT`): an SDK of the
/// tag built from another commit is not this `hgl`'s.
const HGRAPH_COMMIT: &str = env!("HGL_HGRAPH_COMMIT");

/// The variable that allows `build`, `test` and `run` to continue when
/// the resolved SDK's `hgl-sdk.txt` tag is missing or differs from
/// [`HGRAPH_TAG`], or its commit from [`HGRAPH_COMMIT`].
pub(super) const ALLOW_TAG_MISMATCH: &str = "HGL_HGRAPH_ALLOW_TAG_MISMATCH";

/// The variable whose flags are added to every compile and link.
pub(super) const FLAGS: &str = "HGL_CPP_FLAGS";

/// The file a prepared toolchain's description is kept in. It is
/// written last: a directory that holds it is ready.
const DESCRIPTION: &str = "description.json";

/// The shared settings before a program's precompiled header is built.
const BASE_DESCRIPTION: &str = "base-description.json";

const TOOLCHAINS: &str = "toolchains";
const TOOLCHAIN_MARKER: &str = ".hgl-toolchain";
const TOOLCHAIN_MARK: &str = "HGL hgraph toolchain cache\n";

/// The entry reserved for the toolchain selected for this build.
pub(super) fn toolchain_directory(cache: &Path, key: &str) -> PathBuf {
    cache.join(TOOLCHAINS).join(key)
}

/// Whether a locked directory holds a toolchain cache entry. The marker
/// covers preparation in progress, and the description covers older entries.
pub(super) fn owns_toolchain(directory: &Path, toolchains_root: Option<&Path>) -> bool {
    let Some(parent) = directory.parent() else {
        return false;
    };
    // A linked cache directory can have a different name at its destination.
    if (parent.file_name() != Some(TOOLCHAINS.as_ref()) && Some(parent) != toolchains_root)
        || !directory
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|key| {
                key.len() == 16
                    && key
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            })
    {
        return false;
    }
    marked_toolchain(&directory.join(TOOLCHAIN_MARKER)) || cached_description(directory).is_some()
}

fn marked_toolchain(marker: &Path) -> bool {
    local_regular_file(marker)
        && fs::read_to_string(marker).is_ok_and(|text| text == TOOLCHAIN_MARK)
}

fn local_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
}

/// The flags that confine every CMake configure of a toolchain to the SDK
/// and the dependency prefix it names (`CMAKE_PREFIX_PATH`): no package is
/// looked for through `PATH`, the environment, the system's prefixes or a
/// package registry, and hgraph's package does not fetch one it misses.
/// One program can then never link fmt, spdlog or simdjson twice, the
/// prefix's and another's.
const CONFINED: [&str; 7] = [
    "-DCMAKE_FIND_USE_PACKAGE_ROOT_PATH=OFF",
    "-DCMAKE_FIND_USE_CMAKE_ENVIRONMENT_PATH=OFF",
    "-DCMAKE_FIND_USE_SYSTEM_ENVIRONMENT_PATH=OFF",
    "-DCMAKE_FIND_USE_CMAKE_SYSTEM_PATH=OFF",
    "-DCMAKE_FIND_USE_PACKAGE_REGISTRY=OFF",
    "-DCMAKE_FIND_USE_SYSTEM_PACKAGE_REGISTRY=OFF",
    "-DHGRAPH_FETCH_MISSING_DEPENDENCIES=OFF",
];

/// The variables of the environment CMake reads for itself in finding
/// packages, choosing its generator, compilers and flags, and placing what
/// it installs, which are taken out of the environment of every CMake
/// `hgl` runs ([`cmake_command`]): what they would change is given on the command
/// line, or is not to change at all, and the toolchain's hash holds none
/// of them. `CMAKE_FIND_ROOT_PATH` and `CMAKE_MODULE_PATH` are no
/// variables of CMake's environment, and are taken out all the same. Kept:
/// `PATH`, which finds no package ([`CONFINED`]); `MACOSX_DEPLOYMENT_TARGET`
/// and `SDKROOT`, which the hash holds ([`Family::environment`]); and
/// `CMAKE_BUILD_PARALLEL_LEVEL`, how many jobs, which changes nothing made.
const CMAKE_READS: [&str; 33] = [
    "CMAKE_TOOLCHAIN_FILE",
    "CMAKE_PREFIX_PATH",
    "CMAKE_FRAMEWORK_PATH",
    "CMAKE_APPBUNDLE_PATH",
    "CMAKE_INCLUDE_PATH",
    "CMAKE_LIBRARY_PATH",
    "CMAKE_PROGRAM_PATH",
    "CMAKE_FIND_ROOT_PATH",
    "CMAKE_MODULE_PATH",
    "CMAKE_GENERATOR",
    "CMAKE_GENERATOR_INSTANCE",
    "CMAKE_GENERATOR_PLATFORM",
    "CMAKE_GENERATOR_TOOLSET",
    "CMAKE_BUILD_TYPE",
    "CMAKE_CONFIGURATION_TYPES",
    "CMAKE_CONFIG_TYPE",
    "CMAKE_CROSSCOMPILING_EMULATOR",
    "CMAKE_C_COMPILER_LAUNCHER",
    "CMAKE_CXX_COMPILER_LAUNCHER",
    "CMAKE_C_LINKER_LAUNCHER",
    "CMAKE_CXX_LINKER_LAUNCHER",
    "CMAKE_CXX_IMPLICIT_LINK_DIRECTORIES_EXCLUDE",
    "CMAKE_OSX_ARCHITECTURES",
    "CMAKE_APPLE_SILICON_PROCESSOR",
    "CMAKE_INSTALL_PREFIX",
    "CMAKE_INSTALL_MODE",
    "CMAKE_POLICY_VERSION_MINIMUM",
    "DESTDIR",
    "CC",
    "CXX",
    "CFLAGS",
    "CXXFLAGS",
    "LDFLAGS",
];

/// The packages a configure of a toolchain finds, whose `<Package>_DIR`,
/// `<Package>_ROOT` and `<PACKAGE>_ROOT` CMake reads from the environment
/// too, and which are taken out with [`CMAKE_READS`].
const FOUND_PACKAGES: [&str; 6] = ["hgraph", "fmt", "spdlog", "simdjson", "Threads", "doctest"];

/// `cmake`, to be run with none of what [`CMAKE_READS`] and
/// [`FOUND_PACKAGES`] name in its environment.
fn cmake_command(program: &Path, held: &fs::File) -> Result<Command, String> {
    let mut command = native_command(program, held)?;
    for variable in CMAKE_READS {
        command.env_remove(variable);
    }
    for package in FOUND_PACKAGES {
        let upper = package.to_uppercase();
        for variable in [
            format!("{package}_DIR"),
            format!("{package}_ROOT"),
            format!("{upper}_DIR"),
            format!("{upper}_ROOT"),
        ] {
            command.env_remove(variable);
        }
    }
    Ok(command)
}

/// CMake on macOS passes stdin to Ninja but closes extra descriptors.
/// Duplicate the lock again before Ninja opens /dev/null over jobs' stdin.
#[cfg(target_os = "macos")]
fn cmake_ninja(ninja: &Path, directory: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::PermissionsExt as _;

    let launcher = directory.join("ninja-with-lock");
    let script = format!(
        "#!/bin/sh\nexec 3<&0\nexec {} \"$@\"\n",
        quoted(&ninja.display().to_string())
    );
    write_if_changed(&launcher, &script)?;
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).map_err(|error| {
        format!(
            "{} could not be made executable: {error}",
            launcher.display()
        )
    })?;
    Ok(launcher)
}

#[cfg(not(target_os = "macos"))]
fn cmake_ninja(ninja: &Path, _: &Path) -> Result<PathBuf, String> {
    Ok(ninja.to_path_buf())
}

/// A version of what is made for a toolchain: raised when what this
/// driver makes changes, so that what an older `hgl` made is not used.
const FORMAT: u32 = 10;

/// The compiler flag for a generated program's optimisation level.
fn optimisation_flag(level: Optimisation) -> String {
    match level {
        Optimisation::None => "-O0",
        Optimisation::Normal => "-O2",
        Optimisation::Full => "-O3",
    }
    .to_string()
}

/// The family of compilers a platform builds the hgraph target with
/// (`docs/hgraph-target.md`): GCC on Linux, Apple clang on macOS. Each way
/// the driver differs between them is one of its methods, and is said
/// nowhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Family {
    /// GCC, with its libstdc++: the compiler on Linux.
    Gcc,
    /// Apple clang, with the system's libc++: the compiler on macOS.
    AppleClang,
}

impl Family {
    /// The family of the platform `hgl` was built for.
    fn of_platform() -> Family {
        if cfg!(target_os = "macos") {
            Family::AppleClang
        } else {
            Family::Gcc
        }
    }

    /// The family's name, as a message says it.
    fn name(self) -> &'static str {
        match self {
            Family::Gcc => "GCC",
            Family::AppleClang => "Apple clang",
        }
    }

    /// The family's word in a description's JSON.
    fn word(self) -> &'static str {
        match self {
            Family::Gcc => "gcc",
            Family::AppleClang => "apple-clang",
        }
    }

    /// The family a description's JSON names by [`Family::word`].
    fn from_word(word: &str) -> Option<Family> {
        [Family::Gcc, Family::AppleClang]
            .into_iter()
            .find(|family| family.word() == word)
    }

    /// The oldest major version the target is built with: GCC 15, whose
    /// libstdc++ the SDK's libraries need; Apple clang 21, the oldest
    /// the SDK has been built and tested with.
    fn oldest(self) -> u32 {
        match self {
            Family::Gcc => 15,
            Family::AppleClang => 21,
        }
    }

    /// The compilers looked for on the `PATH` when `CXX` names none, the
    /// newest first.
    fn candidates(self) -> &'static [&'static str] {
        match self {
            Family::Gcc => &["g++-17", "g++-16", "g++-15", "g++"],
            Family::AppleClang => &["clang++"],
        }
    }

    /// The family and version that a compiler's predefined macros, as
    /// `-dM -E` prints them, say it is: `15.2.0` for GCC; for Apple clang
    /// its version and Apple's build, `21.0.0 (21000401)`. `None` for a
    /// compiler of neither family: clang defines `__GNUC__` too, and an
    /// upstream clang is not Apple's.
    fn identify(defines: &str) -> Option<(Family, String)> {
        let value = |name: &str| {
            defines.lines().find_map(|line| {
                let rest = line.strip_prefix("#define ")?.strip_prefix(name)?;
                rest.strip_prefix(' ').map(str::trim)
            })
        };
        let version = |major: &str, minor: &str, patch: &str| {
            Some(format!(
                "{}.{}.{}",
                value(major)?,
                value(minor)?,
                value(patch)?
            ))
        };
        if let Some(build) = value("__apple_build_version__") {
            let version = version("__clang_major__", "__clang_minor__", "__clang_patchlevel__")?;
            return Some((Family::AppleClang, format!("{version} ({build})")));
        }
        if value("__clang__").is_none() && value("__GNUC__").is_some() {
            let version = version("__GNUC__", "__GNUC_MINOR__", "__GNUC_PATCHLEVEL__")?;
            return Some((Family::Gcc, version));
        }
        None
    }

    /// The variables of the environment a compiler of the family reads,
    /// which change what it builds, and so the toolchain: Apple clang,
    /// and CMake for it, take the oldest macOS to build for and the SDK
    /// from them.
    fn environment(self) -> &'static [&'static str] {
        match self {
            Family::Gcc => &[],
            Family::AppleClang => &["MACOSX_DEPLOYMENT_TARGET", "SDKROOT"],
        }
    }

    /// True where the family links with `ld.lld` when it is on the
    /// `PATH`: GCC, whose own `ld` is slower. Apple's linker is the one
    /// macOS builds with, and as fast.
    fn links_with_lld(self) -> bool {
        self == Family::Gcc
    }

    /// Let the linker discard unused definitions even within one module
    /// object (#3789). Mach-O already has symbol-level subdivisions.
    /// RUN-1: the debugger needs addresses even for unwired functions.
    fn section_flags(self, debug: bool) -> &'static [&'static str] {
        match self {
            Family::Gcc if !debug => &["-ffunction-sections", "-fdata-sections"],
            Family::Gcc | Family::AppleClang => &[],
        }
    }

    /// The flags a link takes beyond those CMake describes.
    fn link_flags(self, lld: bool, debug: bool) -> Vec<String> {
        match self {
            // An `RPATH` of the program's, which the loader reads for
            // what it loads where that has no `RUNPATH` of its own, so
            // that an executable run by hand finds what it can.
            Family::Gcc => {
                let mut flags = vec!["-Wl,--disable-new-dtags".to_string()];
                if !debug {
                    flags.push("-Wl,--gc-sections".to_string());
                }
                if lld {
                    flags.push("-fuse-ld=lld".to_string());
                }
                flags
            }
            Family::AppleClang if debug => Vec::new(),
            Family::AppleClang => vec!["-Wl,-dead_strip".to_string()],
        }
    }

    /// The extension of a precompiled header beside the header, which
    /// `-include` of the header reads in its place: GCC's `.gch`,
    /// clang's `.pch`.
    pub(super) fn precompiled_extension(self) -> &'static str {
        match self {
            Family::Gcc => "h.gch",
            Family::AppleClang => "h.pch",
        }
    }

    /// The variable the platform's loader reads directories of
    /// libraries from, which an executable is run with: `LD_LIBRARY_PATH`
    /// on Linux, where the runtime library and the SDK's own find what
    /// they need by their own `RUNPATH`s, which do not name the
    /// dependencies' directory, and a `RUNPATH` stops the loader reading
    /// the executable's `RPATH` for what they load. None on macOS, where
    /// the run paths find everything, and where `DYLD_LIBRARY_PATH`
    /// naming the dependency prefix would load conda-forge's libc++ in
    /// place of the system's.
    fn library_variable(self) -> Option<&'static str> {
        match self {
            Family::Gcc => Some("LD_LIBRARY_PATH"),
            Family::AppleClang => None,
        }
    }
}

/// Which build of hgraph's SDK and of its dependencies a toolchain links.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Build {
    /// The build a release ships: optimised, with no debug information.
    Optimised,
    /// The build for debugging: no optimisation, debug information.
    Debug,
}

impl Build {
    /// The build's word, as a message and a description's JSON say it.
    pub(super) fn word(self) -> &'static str {
        match self {
            Build::Optimised => "optimised",
            Build::Debug => "debug",
        }
    }
}

/// hgraph's SDK and its dependency prefix, as [`choose`] chose them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Hgraph {
    /// Which build they are.
    pub(super) build: Build,
    /// The SDK's install prefix.
    pub(super) sdk: PathBuf,
    /// The dependency prefix.
    pub(super) deps: PathBuf,
    /// Source root supplied by the selected debug package, if present.
    pub(super) debug_sources: Option<PathBuf>,
    /// Where they were found and, for a debug build that links the
    /// optimised ones, why: what `hgl` prints of a debug build.
    pub(super) found: String,
    /// One-line notice when [`ALLOW_TAG_MISMATCH`] allowed an SDK whose
    /// `hgl-sdk.txt` tag is missing or differs from [`HGRAPH_TAG`].
    pub(super) tag_mismatch: Option<String>,
}

impl Hgraph {
    /// What `hgl` prints of the libraries a debug build links.
    pub(super) fn said(&self) -> String {
        format!(
            "a debug build, with hgraph's {} libraries {}",
            self.build.word(),
            self.found
        )
    }

    /// The libraries, as a debug build's JSON description gives them.
    pub(super) fn json(&self) -> Value {
        serde_json::json!({
            "libraries": self.build.word(),
            "sdk": self.sdk.display().to_string(),
            "dependencies": self.deps.display().to_string(),
        })
    }
}

/// Everything the hgraph target builds with, as it was found.
#[derive(Debug, Clone)]
pub(super) struct Toolchain {
    /// hgraph's SDK and its dependencies.
    hgraph: Hgraph,
    /// The C++ compiler.
    compiler: PathBuf,
    /// Its family, the platform's.
    family: Family,
    /// Its version, as [`Family::identify`] gives it.
    version: String,
    /// The version line printed by the compiler's verbose probe.
    banner: Option<String>,
    /// `ninja`.
    ninja: Option<PathBuf>,
    /// The selected `ld.lld`'s version, empty if it reports none.
    lld: Option<String>,
    /// What `HGL_CPP_FLAGS` adds, preceded by the flags of a debug build.
    flags: Vec<String>,
    /// True for a debug build: generated units and the runtime library
    /// are built for debugging, whichever build of hgraph's libraries
    /// [`choose`] gave.
    debug: bool,
    /// Skip both the header build and its use in module compilations.
    no_pch: bool,
}

/// How a generated unit is compiled and an executable linked, for one
/// toolchain: what `prepare` works out once and keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Description {
    /// The compiler's family.
    pub(super) family: Family,
    /// The compiler.
    pub(super) compiler: String,
    /// The flags of a compile, each as the shell reads it: the
    /// standard, the defines and the include directories.
    pub(super) compile: Vec<String>,
    /// The flags of a link, as the shell reads them: the libraries, in
    /// order, and where the executable finds them as it runs.
    pub(super) link: Vec<String>,
    /// The forced include, if any. Its precompiled form is beside it.
    pub(super) header: Option<String>,
    /// The directories an executable's libraries are loaded from: the
    /// runtime library's, the SDK's and its dependencies'. An executable
    /// is run with them in the family's [`Family::library_variable`],
    /// where it has one ([`library_path`]).
    pub(super) libraries: Vec<String>,
}

impl Description {
    /// Publishes the finished settings as a local regular file. The cache
    /// may hold a symlink to a description with exactly the same bytes.
    fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::json!({
            "family": self.family.word(),
            "compiler": self.compiler,
            "compile": self.compile,
            "link": self.link,
            "header": self.header,
            "libraries": self.libraries,
        });
        write_text(path, &json.to_string())
    }
}

impl Toolchain {
    /// Builds a toolchain description around `hgraph`, probing the
    /// platform's C++ compiler and tools as the environment says.
    pub(super) fn from_hgraph(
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
    pub(super) fn hgraph(&self) -> &Hgraph {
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
    fn build_type(&self) -> &'static str {
        match self.hgraph.build {
            Build::Debug => "Debug",
            Build::Optimised => "Release",
        }
    }

    /// `reason`, a configure's failure, said of this toolchain's prefixes
    /// where hgraph's package found no package of a dependency: the prefix
    /// is incomplete. hgraph's own message asks for its package's fetching,
    /// which every configure here turns off ([`CONFINED`]).
    fn incomplete(&self, reason: String) -> String {
        match missing_package(&reason) {
            Some(package) => format!(
                "the dependency prefix {} is incomplete: it holds no CMake package of {package}, \
                 which hgraph's package needs",
                self.hgraph.deps.display()
            ),
            None => reason,
        }
    }

    /// Which compiler can precompile generated headers for this build.
    pub(super) fn pch_family(&self) -> Option<Family> {
        (!self.no_pch).then_some(self.family)
    }

    /// Ninja is needed on a build miss, after reuse has been considered.
    pub(super) fn ninja(&self) -> Result<&Path, String> {
        self.ninja.as_deref().ok_or_else(|| {
            "`ninja` is not on the PATH: the hgraph target builds with it (https://ninja-build.org)"
                .to_string()
        })
    }

    /// The name of the directory what is made for this toolchain is
    /// kept in: a hash of all it depends on. The hash is the standard
    /// library's, which may change with Rust's release: a cache made by
    /// an `hgl` built with another is then made again.
    /// Refuse a partial scan before reuse and when checking a finished build.
    pub(super) fn try_key(&self, cache: &Path) -> Result<String, String> {
        self.key_with_runtime(cache, hgl_hgraph::runtime::FILES)
    }

    /// The same SDK may serve different revisions of the embedded runtime.
    fn key_with_runtime(&self, cache: &Path, runtime: &[(&str, &[u8])]) -> Result<String, String> {
        let mut hash = DefaultHasher::new();
        FORMAT.hash(&mut hash);
        self.hgraph.build.hash(&mut hash);
        for path in [&self.hgraph.sdk, &self.hgraph.deps, &self.compiler] {
            path.hash(&mut hash);
        }
        self.family.hash(&mut hash);
        self.version.hash(&mut hash);
        self.banner.hash(&mut hash);
        hash_file(&self.compiler, &mut hash);
        for variable in self.family.environment() {
            std::env::var_os(variable).hash(&mut hash);
        }
        self.lld.hash(&mut hash);
        self.flags.hash(&mut hash);
        self.debug.hash(&mut hash);
        self.no_pch.hash(&mut hash);
        // The SDK's own files: one rebuilt in place is another SDK. A
        // shared library is `.so` on Linux, `.dylib` on macOS.
        let suffix = std::env::consts::DLL_SUFFIX;
        for file in [
            "lib/cmake/hgraph/hgraphConfigVersion.cmake".to_string(),
            format!("lib/libhgraph_runtime{suffix}"),
            format!("lib/libhgraph_wiring{suffix}"),
        ] {
            hash_file(&self.hgraph.sdk.join(file), &mut hash);
        }
        // #2543: the header scan sees canonical paths through every alias.
        // On a cold build the cache may not exist until preparation.
        let toolchains = cache.join(TOOLCHAINS);
        let root = match fs::canonicalize(&toolchains) {
            Ok(path) => Some(path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("{}: {error}", toolchains.display())),
        };
        sdk_headers(&self.hgraph.sdk.join("include"), root)?.hash(&mut hash);
        let mut headers = blake3::Hasher::new();
        library::dependency_headers(&mut headers, &self.hgraph.deps)?;
        headers.finalize().as_bytes().hash(&mut hash);
        hash_dependency_libraries(&self.hgraph.deps.join("lib"), &mut hash);
        runtime.hash(&mut hash);
        Ok(format!("{:016x}", hash.finish()))
    }

    /// The description of this toolchain, made under `cache` the first
    /// time it is asked for and read from there after (see the head of
    /// this file). `jobs` is how many jobs a build may run at once, as
    /// `ninja -j` takes it; `None` for the build's own choice.
    pub(super) fn prepare(
        &self,
        cache: &Path,
        key: &str,
        jobs: Option<&str>,
        interrupt: &Interrupt,
    ) -> Result<Description, String> {
        if !hgl_hgraph::runtime::available() {
            return Err(
                "this hgl was built without the C++ runtime library: `runtime/hgraph` was not in \
                 its source tree"
                    .to_string(),
            );
        }
        // The phase holds the wait for another run making the library,
        // and the check that it is made, as well as its build.
        hgl_driver::progress::begin(hgl_driver::progress::Phase::Runtime);
        let directory = toolchain_directory(cache, key);
        fs::create_dir_all(&directory)
            .map_err(|error| format!("{} could not be made: {error}", directory.display()))?;
        // Two runs that both find the toolchain unprepared make it once.
        let held = lock(&directory)?;
        let described = directory.join(if self.no_pch {
            DESCRIPTION
        } else {
            BASE_DESCRIPTION
        });
        if runtime_ready(&directory)
            && let Some(description) = read_cached_description(&described)
        {
            return Ok(description);
        }
        let cmake = which::which("cmake").map_err(|_| {
            "`cmake` is not on the PATH: the hgraph target builds its runtime library with it once \
             for each SDK (https://cmake.org)"
                .to_string()
        })?;
        // A provider's include path can reach this cache before it is ready.
        mark_toolchain(&directory)?;
        let clock = super::timing::Timing::start();
        // Invalidate all PCH descriptions before replacing their input headers.
        // An interrupted repair must leave no usable description.
        for path in [
            directory.join(RUNTIME_DIGEST),
            directory.join(BASE_DESCRIPTION),
            directory.join(DESCRIPTION),
            directory
                .join(Optimisation::Normal.name())
                .join(DESCRIPTION),
            directory.join(Optimisation::Full.name()).join(DESCRIPTION),
        ] {
            if let Err(error) = fs::remove_file(&path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                return Err(format!("{} could not be removed: {error}", path.display()));
            }
        }
        let kept = library::Kept::of(self);
        let installed = directory.join("runtime");
        let taken = kept.as_ref().is_some_and(|kept| kept.take(&installed));
        let runtime = if taken {
            self.check_runtime_sdk()?;
            installed
        } else {
            let movable = kept.is_some();
            let built = self.build_runtime(&cmake, &directory, jobs, movable, &held, interrupt)?;
            // An input that changed meanwhile would leave the library under
            // the key of another, for every run to take.
            if let Some(kept) = &kept
                && library::Kept::of(self).as_ref() == Some(kept)
                && let Err(reason) = kept.keep(&built)
            {
                eprintln!("hgl: the runtime library is not kept for other runs: {reason}");
            }
            built
        };
        if let Some(clock) = clock {
            clock.library(taken);
        }
        let mut description = self.describe(&cmake, &directory, &runtime, &held, interrupt)?;
        if kept.is_some() {
            library::add_run_paths(&mut description.link, &description.libraries);
        }
        write_text(
            &directory.join(RUNTIME_DIGEST),
            &library::tree_digest(&runtime)?,
        )?;
        description.save(&described)?;
        Ok(description)
    }

    /// Reads a toolchain that has already been prepared. Its description
    /// is published by an atomic rename after preparation succeeds.
    pub(super) fn prepared(&self, cache: &Path, key: &str) -> Option<Description> {
        self.prepared_in(&toolchain_directory(cache, key), Optimisation::None)
    }

    /// Reads the settings used to build a cached program.
    pub(super) fn prepared_program(
        &self,
        cache: &Path,
        key: &str,
        level: Optimisation,
    ) -> Option<Description> {
        if !self.no_pch && level != Optimisation::None {
            return self.prepared_in(&toolchain_directory(cache, key), level);
        }
        let mut description = self.prepared(cache, key)?;
        if level != Optimisation::None {
            *description.compile.first_mut()? = optimisation_flag(level);
        }
        Some(description)
    }

    /// Read the description only if its precompiled header is ready too.
    fn prepared_in(&self, root: &Path, level: Optimisation) -> Option<Description> {
        if !runtime_ready(root) {
            return None;
        }
        let description = if level == Optimisation::None {
            cached_description(root)?
        } else {
            cached_description(&root.join(level.name()))?
        };
        match &description.header {
            None if self.no_pch => Some(description),
            Some(header) if !self.no_pch => {
                let path = Path::new(header);
                let pch = path.with_extension(self.family.precompiled_extension());
                (path.is_file() && pch.is_file()).then_some(description)
            }
            _ => None,
        }
    }

    /// The flags every CMake configure of this toolchain is given.
    fn configure_flags(&self, directory: &Path) -> Result<Vec<String>, String> {
        let ninja = cmake_ninja(self.ninja()?, directory)?;
        let mut flags = vec![
            "-G".to_string(),
            "Ninja".to_string(),
            format!("-DCMAKE_MAKE_PROGRAM={}", ninja.display()),
            format!("-DCMAKE_CXX_COMPILER={}", self.compiler.display()),
            // The flags are these and no others: CMake would otherwise
            // take `CXXFLAGS` and `LDFLAGS` from the environment, which
            // the toolchain's hash does not hold.
            format!("-DCMAKE_CXX_FLAGS={}", self.flags.join(" ")),
            "-DCMAKE_EXE_LINKER_FLAGS=".to_string(),
            "-DCMAKE_SHARED_LINKER_FLAGS=".to_string(),
            format!("-D{SDK}={}", self.hgraph.sdk.display()),
            format!("-D{DEPS}={}", self.hgraph.deps.display()),
        ];
        flags.extend(CONFINED.iter().map(|flag| flag.to_string()));
        Ok(flags)
    }

    /// An installed driver has no checkout or rustc. Enforce the standalone
    /// project's pins here unless an actual mismatch was accepted (#1775).
    fn check_runtime_sdk(&self) -> Result<(), String> {
        if self.hgraph.tag_mismatch.is_some() {
            return Ok(());
        }
        let path = self.hgraph.sdk.join("hgl-sdk.txt");
        let stamp = Stamp::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        stamp.verify(HGRAPH_TAG, HGRAPH_COMMIT, None)
    }

    /// Writes out the runtime library's sources under `directory`, and
    /// configures, builds and installs them; gives the prefix it is
    /// installed under. A `movable` library names no directory of the SDK
    /// or of its dependencies ([`library`]).
    fn build_runtime(
        &self,
        cmake: &Path,
        directory: &Path,
        jobs: Option<&str>,
        movable: bool,
        held: &fs::File,
        interrupt: &Interrupt,
    ) -> Result<PathBuf, String> {
        let source = directory.join("runtime-source");
        let build = directory.join("runtime-build");
        let installed = directory.join("runtime");
        for made in [&source, &build, &installed] {
            if made.exists() {
                fs::remove_dir_all(made)
                    .map_err(|error| format!("{} could not be removed: {error}", made.display()))?;
            }
        }
        for (path, bytes) in hgl_hgraph::runtime::FILES {
            let file = path
                .split('/')
                .fold(source.clone(), |file, part| file.join(part));
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("{} could not be made: {error}", parent.display()))?;
            }
            fs::write(&file, bytes)
                .map_err(|error| format!("{} could not be written: {error}", file.display()))?;
        }
        self.check_runtime_sdk()?;
        let mut configure = cmake_command(cmake, held)?;
        configure
            .arg("-S")
            .arg(&source)
            .arg("-B")
            .arg(&build)
            .args(self.configure_flags(directory)?)
            .arg(format!("-DCMAKE_BUILD_TYPE={}", self.build_type()))
            // A debug build's runtime library is built for debugging, with
            // the toolchain's `-O0 -g` alone: a Release build's own `-O3
            // -DNDEBUG` would follow them.
            .args(
                self.debug
                    .then(|| {
                        let configuration = self.build_type().to_uppercase();
                        [
                            format!("-DCMAKE_CXX_FLAGS_{configuration}="),
                            format!("-DCMAKE_SHARED_LINKER_FLAGS_{configuration}="),
                        ]
                    })
                    .into_iter()
                    .flatten(),
            )
            .arg(format!("-DCMAKE_INSTALL_PREFIX={}", installed.display()))
            // The library is installed in `lib` on every system, where the
            // description's program finds it.
            .arg("-DCMAKE_INSTALL_LIBDIR=lib")
            .arg("-DBUILD_TESTING=OFF")
            .args(movable.then_some("-DCMAKE_SKIP_INSTALL_RPATH=ON"));
        run(
            "the runtime library's configuration",
            &mut configure,
            interrupt,
        )
        .map_err(|reason| self.incomplete(reason))?;
        let mut built = cmake_command(cmake, held)?;
        built.arg("--build").arg(&build);
        if let Some(jobs) = jobs {
            built.arg("--parallel").arg(jobs);
        }
        let clock = super::timing::Timing::start();
        let result = run("the runtime library's build", &mut built, interrupt);
        if let Some(clock) = clock {
            clock.ninja(&build.join(".ninja_log"), &[], true);
        }
        result?;
        run(
            "the runtime library's installation",
            cmake_command(cmake, held)?.arg("--install").arg(&build),
            interrupt,
        )?;
        Ok(installed)
    }

    /// Configures this driver's own small CMake project, a program
    /// linked with the runtime library installed under `runtime`, and
    /// reads from CMake's file API how CMake compiles and links it.
    fn describe(
        &self,
        cmake: &Path,
        directory: &Path,
        runtime: &Path,
        held: &fs::File,
        interrupt: &Interrupt,
    ) -> Result<Description, String> {
        let source = directory.join("probe-source");
        let build = directory.join("probe-build");
        if build.exists() {
            fs::remove_dir_all(&build)
                .map_err(|error| format!("{} could not be removed: {error}", build.display()))?;
        }
        write_if_changed(&source.join("CMakeLists.txt"), PROBE)?;
        write_if_changed(&source.join("probe.cpp"), "int main() { return 0; }\n")?;
        // A file under `.cmake/api/v1/query` asks CMake to describe the
        // build; an empty one named `codemodel-v2` asks for the targets.
        write_if_changed(&build.join(".cmake/api/v1/query/codemodel-v2"), "")?;
        let mut configure = cmake_command(cmake, held)?;
        configure
            .arg("-S")
            .arg(&source)
            .arg("-B")
            .arg(&build)
            .args(self.configure_flags(directory)?)
            // The runtime library's build type, so that where a package
            // imports a library of each configuration the program links
            // the one the runtime library does; and none of its flags, so
            // that a generated unit is compiled with the toolchain's alone.
            .arg(format!("-DCMAKE_BUILD_TYPE={}", self.build_type()))
            .arg(format!(
                "-DCMAKE_CXX_FLAGS_{}=",
                self.build_type().to_uppercase()
            ))
            .arg(format!(
                "-DCMAKE_EXE_LINKER_FLAGS_{}=",
                self.build_type().to_uppercase()
            ))
            .arg(format!("-DHGL_RUNTIME={}", runtime.display()));
        run(
            "the description of a build against the SDK",
            &mut configure,
            interrupt,
        )
        .map_err(|reason| self.incomplete(reason))?;
        let target = probe_target(&build.join(".cmake/api/v1/reply"))?;
        let mut description = description_of(&target, self.family, &self.compiler)?;
        description.compile.extend(
            self.family
                .section_flags(self.debug)
                .iter()
                .map(|flag| flag.to_string()),
        );
        description
            .link
            .extend(self.family.link_flags(self.lld.is_some(), self.debug));
        description.libraries = [
            runtime.join("lib"),
            self.hgraph.sdk.join("lib"),
            self.hgraph.deps.join("lib"),
        ]
        .iter()
        .map(|directory| directory.display().to_string())
        .collect();
        // Put defaults before CMake's flags, which include the expert overrides.
        description.compile.splice(
            ..0,
            [
                optimisation_flag(Optimisation::None),
                "-ffp-contract=off".to_string(),
            ],
        );
        Ok(description)
    }

    /// Selects the generated program's flags and the matching runtime header.
    /// The SDK description and linked runtime library are shared across levels.
    pub(super) fn optimised_description(
        &self,
        cache: &Path,
        key: &str,
        mut description: Description,
        level: Optimisation,
        interrupt: &Interrupt,
    ) -> Result<Description, String> {
        if level != Optimisation::None {
            let flag = description.compile.first_mut().ok_or_else(|| {
                "the cached C++ toolchain description has no optimisation setting".to_string()
            })?;
            *flag = optimisation_flag(level);
        }
        if self.no_pch {
            return Ok(description);
        }
        let root = toolchain_directory(cache, key);
        // Serialize every PCH publication with runtime repair.
        let held = lock(&root)?;
        let mut directory = root.clone();
        if level != Optimisation::None {
            directory.push(level.name());
        }
        fs::create_dir_all(&directory)
            .map_err(|error| format!("{} could not be made: {error}", directory.display()))?;
        if let Some(cached) = self.prepared_in(&root, level) {
            return Ok(cached);
        }
        description.header = self.precompile(&directory, &description, &held, interrupt)?;
        description.save(&directory.join(DESCRIPTION))?;
        Ok(description)
    }

    /// Precompiles the runtime library's header with `description`'s
    /// flags, and gives the header units are compiled with: the compiler
    /// takes the precompiled form beside it in its place, `hgl_pch.h.gch`
    /// for GCC and `hgl_pch.h.pch` for clang.
    fn precompile(
        &self,
        directory: &Path,
        description: &Description,
        held: &fs::File,
        interrupt: &Interrupt,
    ) -> Result<Option<String>, String> {
        if self.no_pch {
            return Ok(None);
        }
        let header = directory.join("pch").join("hgl_pch.h");
        write_if_changed(
            &header,
            &format!("#include <{}>\n", hgl_hgraph::runtime::HEADER),
        )?;
        // The flags are as the shell reads them, as `ninja` gives them
        // to the shell for every unit: the header is compiled by the
        // shell too, so that it reads them the same.
        let command = format!(
            "{} {} -x c++-header {} -o {}",
            description.compiler,
            description.compile.join(" "),
            quoted(&header.display().to_string()),
            quoted(
                &header
                    .with_extension(self.family.precompiled_extension())
                    .display()
                    .to_string()
            )
        );
        let mut shell = native_command(Path::new("/bin/sh"), held)?;
        shell.arg("-c").arg(command);
        let clock = super::timing::Timing::start();
        let result = run("the precompiled header", &mut shell, interrupt);
        if let Some(clock) = clock {
            clock.header();
        }
        result?;
        Ok(Some(header.display().to_string()))
    }
}

/// The project whose build CMake describes: a program that links the
/// runtime library, as an executable of generated tests does. The
/// library is an imported target over its installed files; it carries
/// hgraph's `runtime` and `wiring` libraries with their own
/// dependencies, and nothing of hgraph's standard library.
const PROBE: &str = r#"# Written by hgl: a program linked as the hgraph target's are, which
# CMake's file API describes. It is configured and never built.
cmake_minimum_required(VERSION 3.28)
project(hgl_describe LANGUAGES CXX)
list(APPEND CMAKE_PREFIX_PATH "${HGL_HGRAPH_SDK}" "${HGL_HGRAPH_DEPS}")
find_package(hgraph CONFIG REQUIRED)
add_library(hglrt SHARED IMPORTED)
set_target_properties(hglrt PROPERTIES
  IMPORTED_LOCATION "${HGL_RUNTIME}/lib/${CMAKE_SHARED_LIBRARY_PREFIX}hglrt${CMAKE_SHARED_LIBRARY_SUFFIX}"
  INTERFACE_INCLUDE_DIRECTORIES "${HGL_RUNTIME}/include"
  INTERFACE_LINK_LIBRARIES "hgraph::runtime;hgraph::wiring")
add_executable(hgl_probe probe.cpp)
target_compile_features(hgl_probe PRIVATE cxx_std_23)
# Strict C++23, not GNU's dialect: generated code is written for any
# platform's compiler and headers.
set_target_properties(hgl_probe PROPERTIES CXX_EXTENSIONS OFF)
target_link_libraries(hgl_probe PRIVATE hglrt)
"#;

/// What [`SDK`] names, as a message says it.
const WHAT_SDK: &str =
    "the install prefix of hgraph's C++ SDK, the directory that holds `lib/cmake/hgraph`";

/// What [`DEPS`] names, as a message says it.
const WHAT_DEPS: &str = "the prefix of the libraries hgraph's C++ SDK was built against, which holds `include` and `lib`";

/// What [`DEBUG`] names, as a message says it.
const WHAT_DEBUG: &str = "the directory of hgraph's libraries built for debugging, which holds the SDK in `hgraph-sdk` and its dependencies in `hgraph-deps`";

/// The variables of the environment, read by name: what [`choose`]
/// reads them through, so that a test can give its own.
type Variables<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// The directory a release unpacks to, which the resolved executable is
/// in as `bin/hgl`; `None` where the executable cannot be resolved.
fn bundle() -> Option<PathBuf> {
    let executable = fs::canonicalize(std::env::current_exe().ok()?).ok()?;
    Some(executable.parent()?.parent()?.to_path_buf())
}

/// [`choose`] with this process's environment and the release this
/// executable is in.
pub(super) fn chosen(debug: bool) -> Result<Hgraph, String> {
    choose(debug, &|name| std::env::var_os(name), bundle().as_deref())
}

/// Whether `variables` enables [`ALLOW_TAG_MISMATCH`].
fn allows_tag_mismatch(variables: Variables) -> bool {
    variables(ALLOW_TAG_MISMATCH).is_some_and(|value| !value.is_empty() && value != "0")
}

/// Refuse a missing or mismatched SDK identity, or warn under the explicit override.
fn check_sdk_tag(
    sdk: &Path,
    stamp: &std::io::Result<Stamp>,
    allow_mismatch: bool,
) -> Result<Option<String>, String> {
    let problem = match stamp {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            "holds no `hgl-sdk.txt`".into()
        }
        Err(error) => format!("cannot read `hgl-sdk.txt` ({error})"),
        Ok(stamp) => match (stamp.value("tag"), stamp.value("commit")) {
            (Some(HGRAPH_TAG), Some(HGRAPH_COMMIT)) => return Ok(None),
            (Some(HGRAPH_TAG), commit) => format!(
                "is hgraph {HGRAPH_TAG} at {}",
                commit.unwrap_or("no one commit").escape_debug()
            ),
            (Some(tag), _) => format!("is hgraph {}'s", tag.escape_debug()),
            (None, _) => "has no one `tag` line in `hgl-sdk.txt`".to_string(),
        },
    };
    let reason = format!(
        "the hgraph SDK in {} {problem}, and this hgl writes for hgraph {HGRAPH_TAG} at {HGRAPH_COMMIT}",
        sdk.display()
    );
    if allow_mismatch {
        Ok(Some(format!(
            "{reason} (continuing because {ALLOW_TAG_MISMATCH} is set)"
        )))
    } else {
        Err(format!(
            "{reason}: set {ALLOW_TAG_MISMATCH}=1 to continue anyway"
        ))
    }
}

/// hgraph's SDK and dependency prefix that a build links, with the
/// environment's `variables` and the release unpacked in `bundle`.
///
/// An ordinary build links the optimised libraries, always: those
/// `HGL_HGRAPH_SDK` and `HGL_HGRAPH_DEPS` name, or else the release's
/// own. A debug build links the libraries built for debugging where they
/// are given, and the optimised ones otherwise:
///
/// 1. those `HGL_HGRAPH_DEBUG` names, which must be whole and built for
///    debugging (`package::usable`), or it is an error;
/// 2. else, where neither `HGL_HGRAPH_SDK` nor `HGL_HGRAPH_DEPS` names
///    libraries of the user's own, those the `hgl-debug` package
///    installs in the release's `libexec/hgraph-debug`, where they are
///    whole, built for debugging and of the hgraph tag and commit this `hgl` writes
///    for;
/// 3. else the optimised ones, saying why.
///
/// Every selected SDK must also match [`HGRAPH_TAG`] and [`HGRAPH_COMMIT`]
/// in its `hgl-sdk.txt`, unless [`ALLOW_TAG_MISMATCH`] is set.
///
/// Both forms of debug package must name this hgl version in their version
/// stamp. A version problem uses the optimised libraries, with its reason.
fn choose(debug: bool, variables: Variables, bundle: Option<&Path>) -> Result<Hgraph, String> {
    let libexec = bundle.map(|bundle| bundle.join("libexec"));
    let allow_mismatch = allows_tag_mismatch(variables);
    let optimised = |why: String| -> Result<Hgraph, String> {
        // Check `hgl-sdk.txt` early when `HGL_HGRAPH_SDK` names a directory
        // that already holds it, so a stub directory reaches the tag check.
        let mut checked = None;
        if let Some(named) = variables(SDK).filter(|named| !named.is_empty()) {
            let path = PathBuf::from(named);
            if path.join("hgl-sdk.txt").symlink_metadata().is_ok() {
                let resolved = fs::canonicalize(&path).unwrap_or(path);
                let stamp = Stamp::read(&resolved.join("hgl-sdk.txt"));
                checked = Some(check_sdk_tag(&resolved, &stamp, allow_mismatch)?);
            }
        }
        let sdk = prefix(
            SDK,
            variables(SDK),
            libexec.as_deref(),
            "hgraph-sdk",
            WHAT_SDK,
            &["lib/cmake/hgraph/hgraphConfig.cmake"],
        )?;
        let tag_mismatch = match checked {
            Some(warning) => warning,
            None => check_sdk_tag(&sdk, &Stamp::read(&sdk.join("hgl-sdk.txt")), allow_mismatch)?,
        };
        let deps = prefix(
            DEPS,
            variables(DEPS),
            libexec.as_deref(),
            "hgraph-deps",
            WHAT_DEPS,
            &["include", "lib"],
        )?;
        Ok(Hgraph {
            build: Build::Optimised,
            debug_sources: None,
            found: format!("in {}{why}", sdk.display()),
            tag_mismatch,
            sdk,
            deps,
        })
    };
    let incompatible = |reason: String| {
        optimised(format!(": {reason}")).map_err(|error| format!("{reason}. {error}"))
    };
    if !debug {
        return optimised(String::new());
    }
    if let Some(named) = variables(DEBUG) {
        if named.is_empty() {
            return Err(format!(
                "{DEBUG} is empty: set it to {WHAT_DEBUG}, or unset it"
            ));
        }
        let directory = PathBuf::from(named);
        let debug_sdk = directory.join("hgraph-sdk");
        let path = debug_sdk.join("hgl-sdk.txt");
        let stamp = Stamp::read(&path);
        let warning = if path.symlink_metadata().is_ok() {
            let resolved = fs::canonicalize(&debug_sdk).unwrap_or(debug_sdk);
            check_sdk_tag(&resolved, &stamp, allow_mismatch)?
        } else {
            None
        };
        let notes = package::usable(&directory, &stamp).map_err(|problem| {
            format!(
                "{DEBUG} names {}, which {problem}: set it to {WHAT_DEBUG}",
                directory.display()
            )
        })?;
        if let Err(problem) = package::version_matches(&directory) {
            return incompatible(format!(
                "{DEBUG} names {}, which {problem}",
                directory.display()
            ));
        }
        let mut hgraph = debug_libraries(&directory, &format!("named by {DEBUG}"), &notes)?;
        hgraph.tag_mismatch = warning;
        return Ok(hgraph);
    }
    if let Some(own) = [SDK, DEPS]
        .into_iter()
        .find(|name| variables(name).is_some())
    {
        return optimised(format!(
            ": {own} names them, and {DEBUG} names no debug libraries"
        ));
    }
    let beside = libexec.as_ref().map(|libexec| libexec.join(BUNDLED_DEBUG));
    let Some(beside) = beside.filter(|beside| beside.exists()) else {
        return optimised(format!(
            ": the `hgl-debug` package is not installed beside hgl, and {DEBUG} is not set"
        ));
    };
    let stamp = Stamp::read(&beside.join("hgraph-sdk/hgl-sdk.txt"));
    let notes = match package::usable(&beside, &stamp) {
        Ok(notes) => notes,
        Err(problem) => {
            return optimised(format!(
                ": the `hgl-debug` package beside hgl, in {}, {problem}",
                beside.display()
            ));
        }
    };
    if let Err(problem) = package::version_matches(&beside) {
        return incompatible(format!(
            "the `hgl-debug` package beside hgl, in {}, {problem}",
            beside.display()
        ));
    }
    let stamp = stamp.map_err(|error| error.to_string())?;
    let tag = stamp.value("tag");
    let commit = stamp.value("commit");
    if tag != Some(HGRAPH_TAG) || commit != Some(HGRAPH_COMMIT) {
        return optimised(format!(
            ": those installed beside hgl, in {}, are hgraph {} at {}, and this hgl writes for \
             hgraph {HGRAPH_TAG} at {HGRAPH_COMMIT}",
            beside.display(),
            tag.unwrap_or("no one tag").escape_debug(),
            commit.unwrap_or("no one commit").escape_debug()
        ));
    }
    debug_libraries(&beside, "installed beside hgl", &notes)
}

/// The libraries built for debugging in `directory`, which
/// `package::usable` finds nothing wrong with, found as `how` says, with
/// what the check could not read of them, `notes`.
fn debug_libraries(directory: &Path, how: &str, notes: &[String]) -> Result<Hgraph, String> {
    let resolved = |path: PathBuf| {
        fs::canonicalize(&path).map_err(|error| format!("{}: {error}", path.display()))
    };
    let directory = resolved(directory.to_path_buf())?;
    let sources = directory.join("hgraph-source");
    let debug_sources =
        (sources.join("src").is_dir() && sources.join("include").is_dir()).then_some(sources);
    Ok(Hgraph {
        build: Build::Debug,
        sdk: resolved(directory.join("hgraph-sdk"))?,
        deps: resolved(directory.join("hgraph-deps"))?,
        debug_sources,
        found: format!(
            "in {}, {how}{}",
            directory.display(),
            notes
                .iter()
                .map(|note| format!("; {note}"))
                .collect::<String>()
        ),
        tag_mismatch: None,
    })
}

/// The prefix `named`, the value of `variable`, names; or, where it is
/// not set, the one `bundled` names in the release's `libexec`. Each
/// file or directory of `holds` must be in it.
fn prefix(
    variable: &str,
    named: Option<OsString>,
    libexec: Option<&Path>,
    bundled: &str,
    what: &str,
    holds: &[&str],
) -> Result<PathBuf, String> {
    let valid = |path: &Path| holds.iter().all(|part| path.join(part).exists());
    let Some(named) = named else {
        return libexec
            .map(|libexec| libexec.join(bundled))
            .filter(|path| valid(path))
            .ok_or_else(|| {
                format!(
                    "{variable} is not set and the executable has no bundled `../libexec/{bundled}`: set it to {what}"
                )
            });
    };
    if named.is_empty() {
        return Err(format!(
            "{variable} is empty: set it to {what} or unset it to use the bundle"
        ));
    }
    let path = PathBuf::from(named);
    for part in holds {
        if !path.join(part).exists() {
            return Err(format!(
                "{variable} names {}, which holds no `{part}`: set it to {what}",
                path.display()
            ));
        }
    }
    fs::canonicalize(&path).map_err(|error| format!("{variable} names {}: {error}", path.display()))
}

/// Add the bytes of this file to the toolchain identity, following links.
fn hash_file(path: &Path, hash: &mut DefaultHasher) {
    let digest = file_digest(path).ok();
    digest.as_ref().map(blake3::Hash::as_bytes).hash(hash);
}

/// Only libraries directly under `lib` are inputs, including file links.
fn hash_dependency_libraries(directory: &Path, hash: &mut DefaultHasher) {
    for entry in WalkDir::new(directory)
        .max_depth(1)
        .sort_by_file_name()
        .into_iter()
        .flatten()
    {
        if dependency_library(entry.path()) && entry.path().is_file() {
            entry.path().hash(hash);
            hash_file(entry.path(), hash);
        }
    }
}

/// The dependency prefix can hold other packages too. Include the libraries
/// hgraph links, including debug builds and versioned library names.
fn dependency_library(path: &Path) -> bool {
    let Some((name, suffix)) = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.split_once('.'))
    else {
        return false;
    };
    matches!(
        name,
        "libfmt" | "libfmtd" | "libspdlog" | "libspdlogd" | "libsimdjson"
    ) && (matches!(suffix, "so" | "dylib" | "a")
        || suffix.starts_with("so.")
        || suffix.ends_with(".dylib"))
}

/// The stable version line from the preprocessor's verbose output. The
/// macros establish the compiler family even when a wrapper omits its banner.
fn probe_compiler(
    driver: &Path,
    interrupt: &Interrupt,
) -> Option<(Family, String, Option<String>)> {
    let output = interrupt
        .output(
            native_tool_command(driver)
                .args(["-dM", "-E", "-v", "-x", "c++", "/dev/null"])
                .env("LC_ALL", "C"),
        )
        .ok()
        .filter(|output| output.status.success())?;
    let (family, version) = Family::identify(&String::from_utf8_lossy(&output.stdout))?;
    let prefix = match family {
        Family::Gcc => "gcc version ",
        Family::AppleClang => "Apple clang version ",
    };
    let banner = String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with(prefix))
        .map(str::to_owned);
    Some((family, version, banner))
}

/// An absent version leaves the linker's selection unchanged.
fn linker_version(linker: &Path, interrupt: &Interrupt) -> String {
    interrupt
        .output(
            native_tool_command(linker)
                .arg("--version")
                .env("LC_ALL", "C"),
        )
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// The compiler `CXX` names, or the first of `family`'s candidates on
/// the `PATH`, with its version and build banner; or why there is none
/// of the family at its oldest version or later.
fn compiler(
    family: Family,
    interrupt: &Interrupt,
) -> Result<(PathBuf, String, Option<String>), String> {
    let named = std::env::var_os("CXX").filter(|named| !named.is_empty());
    let candidates: Vec<PathBuf> = match &named {
        Some(named) => vec![which::which(named).map_err(|_| {
            format!(
                "CXX names {}, which is not a program",
                PathBuf::from(named).display()
            )
        })?],
        None => family
            .candidates()
            .iter()
            .filter_map(|name| which::which(name).ok())
            .collect(),
    };
    let mut seen = Vec::new();
    for candidate in candidates {
        let major = |version: &str| {
            version
                .split('.')
                .next()
                .and_then(|major| major.parse::<u32>().ok())
        };
        let probed = probe_compiler(&candidate, interrupt);
        interrupt.check()?;
        match probed {
            // The path as found, and not where a link leads: a wrapper
            // such as `ccache` linked as `g++` knows the compiler by it.
            Some((of, version, banner))
                if of == family
                    && major(&version).is_some_and(|major| major >= family.oldest()) =>
            {
                return Ok((candidate, version, banner));
            }
            Some((of, version, _)) => {
                seen.push(format!("{} ({} {version})", candidate.display(), of.name()))
            }
            None => seen.push(format!(
                "{} (neither GCC nor Apple clang)",
                candidate.display()
            )),
        }
    }
    let found = if seen.is_empty() {
        "none was found".to_string()
    } else {
        format!("found {}", seen.join(", "))
    };
    Err(format!(
        "the hgraph target needs {} {} or later here, named by CXX or on the PATH as one of {}: \
         {found}",
        family.name(),
        family.oldest(),
        family.candidates().join(", ")
    ))
}

/// What an executable built with `description` is run with so that it
/// finds its libraries: the family's [`Family::library_variable`], and
/// as its value the description's directories before those it already
/// names. `None` where the family has no such variable.
pub(super) fn library_path(description: &Description) -> Option<(&'static str, OsString)> {
    let variable = description.family.library_variable()?;
    let inherited = std::env::var_os(variable).filter(|value| !value.is_empty());
    let paths = description.libraries.iter().map(PathBuf::from).chain(
        inherited
            .as_deref()
            .into_iter()
            .flat_map(std::env::split_paths),
    );
    // A directory with a `:` in it cannot be named in the list; it is
    // then left to the executable's run path.
    std::env::join_paths(paths)
        .ok()
        .or(inherited)
        .filter(|value| !value.is_empty())
        .map(|value| (variable, value))
}

/// The dependency hgraph's CMake package found no package of, where a
/// configure's output says so: `Missing NAME; install its CMake package`.
fn missing_package(printed: &str) -> Option<&str> {
    printed.lines().find_map(|line| {
        line.trim()
            .strip_prefix("Missing ")?
            .split_once("; install its CMake package")
            .map(|(name, _)| name)
    })
}

/// Runs `command` to its end; `what` names it in the reason it failed,
/// with the last lines it printed.
fn run(what: &str, command: &mut Command, interrupt: &Interrupt) -> Result<(), String> {
    let output = interrupt.output(command);
    interrupt.check()?;
    let output = output.map_err(|error| format!("{what} could not be started: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let mut printed = String::from_utf8_lossy(&output.stdout).into_owned();
    printed.push_str(&String::from_utf8_lossy(&output.stderr));
    Err(format!(
        "{what} failed ({}):\n{}",
        output.status,
        last_lines(&printed, 20)
    ))
}

/// The last `count` lines of `text` that are not empty.
pub(super) fn last_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

/// The file-API description of the probe's target, from the reply
/// directory `reply`: the newest index, its code model, and the target
/// `hgl_probe` in it.
fn probe_target(reply: &Path) -> Result<Value, String> {
    let unreadable = |what: &str| format!("CMake's description of the build has no {what}");
    let read = |path: &Path| -> Result<Value, String> {
        let text = fs::read_to_string(path)
            .map_err(|error| format!("{} could not be read: {error}", path.display()))?;
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
    };
    // Index files are named by when they were written: the last in
    // order is the newest.
    let mut indexes: Vec<PathBuf> = fs::read_dir(reply)
        .map_err(|_| unreadable("reply"))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("index-"))
        })
        .collect();
    indexes.sort();
    let index = read(indexes.last().ok_or_else(|| unreadable("index"))?)?;
    let model = index["reply"]["codemodel-v2"]["jsonFile"]
        .as_str()
        .ok_or_else(|| unreadable("code model"))?;
    let model = read(&reply.join(model))?;
    let targets = model["configurations"][0]["targets"]
        .as_array()
        .ok_or_else(|| unreadable("targets"))?;
    let file = targets
        .iter()
        .find(|target| target["name"] == "hgl_probe")
        .and_then(|target| target["jsonFile"].as_str())
        .ok_or_else(|| unreadable("program"))?;
    read(&reply.join(file))
}

/// The description a file-API target gives: its one group of compile
/// flags, defines and include directories, and its link's fragments.
fn description_of(target: &Value, family: Family, compiler: &Path) -> Result<Description, String> {
    let missing = || "CMake's description of the build has no compile flags".to_string();
    let group = &target["compileGroups"][0];
    let mut compile: Vec<String> = Vec::new();
    for fragment in group["compileCommandFragments"]
        .as_array()
        .ok_or_else(missing)?
    {
        compile.extend(fragment["fragment"].as_str().map(str::to_string));
    }
    for define in group["defines"].as_array().into_iter().flatten() {
        if let Some(define) = define["define"].as_str() {
            compile.push(quoted(&format!("-D{define}")));
        }
    }
    for include in group["includes"].as_array().into_iter().flatten() {
        if let Some(path) = include["path"].as_str() {
            let flag = if include["isSystem"] == true {
                "-isystem"
            } else {
                "-I"
            };
            compile.push(format!("{flag} {}", quoted(path)));
        }
    }
    let link = target["link"]["commandFragments"]
        .as_array()
        .ok_or_else(|| "CMake's description of the build has no link".to_string())?
        .iter()
        .filter_map(|fragment| fragment["fragment"].as_str())
        .filter(|fragment| !fragment.is_empty())
        .map(str::to_string)
        .collect();
    Ok(Description {
        family,
        compiler: quoted(&compiler.display().to_string()),
        compile,
        link,
        header: None,
        libraries: Vec::new(),
    })
}

/// Publishes ownership before preparation writes files into the cache.
/// The caller holds the entry lock. A foreign file at the marker path survives.
fn mark_toolchain(directory: &Path) -> Result<(), String> {
    let marker = directory.join(TOOLCHAIN_MARKER);
    if marked_toolchain(&marker) {
        return Ok(());
    }
    let failed =
        |error: std::io::Error| format!("{} could not be written: {error}", marker.display());
    let mut temporary = tempfile::NamedTempFile::new_in(directory).map_err(failed)?;
    temporary
        .write_all(TOOLCHAIN_MARK.as_bytes())
        .map_err(failed)?;
    temporary
        .persist_noclobber(&marker)
        .map_err(|error| failed(error.error))?;
    Ok(())
}

/// Written only after installation and configuration have succeeded.
const RUNTIME_DIGEST: &str = "runtime.digest";

fn runtime_ready(directory: &Path) -> bool {
    let path = directory.join(RUNTIME_DIGEST);
    local_regular_file(&path)
        && fs::read_to_string(path).is_ok_and(|expected| {
            library::tree_digest(&directory.join("runtime")).is_ok_and(|actual| actual == expected)
        })
}

/// Reads a finished description from a regular file in the cache entry.
fn cached_description(directory: &Path) -> Option<Description> {
    read_cached_description(&directory.join(DESCRIPTION))
}

/// Reads a cached description without following a link to another file.
fn read_cached_description(path: &Path) -> Option<Description> {
    if !local_regular_file(path) {
        return None;
    }
    read_description(&fs::read_to_string(path).ok()?)
}

/// A description as `prepare` wrote it, or `None` for text that is not
/// one.
fn read_description(text: &str) -> Option<Description> {
    let json: Value = serde_json::from_str(text).ok()?;
    let strings = |value: &Value| -> Option<Vec<String>> {
        value
            .as_array()?
            .iter()
            .map(|item| item.as_str().map(str::to_string))
            .collect()
    };
    Some(Description {
        family: Family::from_word(json["family"].as_str()?)?,
        compiler: json["compiler"].as_str()?.to_string(),
        compile: strings(&json["compile"])?,
        link: strings(&json["link"])?,
        header: match json.get("header")? {
            Value::Null => None,
            header => Some(header.as_str()?.to_string()),
        },
        libraries: strings(&json["libraries"])?,
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::{
        Build, CONFINED, Family, HGRAPH_COMMIT, HGRAPH_TAG, Hgraph, Toolchain, choose,
        cmake_command, read_description,
    };

    /// The suffix of a shared library on this platform.
    const SUFFIX: &str = std::env::consts::DLL_SUFFIX;

    /// RUN-1: keep breakpoint addresses with either linker on Linux and on macOS.
    #[test]
    fn only_ordinary_builds_discard_unused_definitions() {
        assert_eq!(
            Family::Gcc.section_flags(false),
            ["-ffunction-sections", "-fdata-sections"]
        );
        assert!(Family::Gcc.section_flags(true).is_empty());
        for lld in [false, true] {
            let mut ordinary = vec!["-Wl,--disable-new-dtags", "-Wl,--gc-sections"];
            let mut debug = vec!["-Wl,--disable-new-dtags"];
            if lld {
                ordinary.push("-fuse-ld=lld");
                debug.push("-fuse-ld=lld");
            }
            assert_eq!(Family::Gcc.link_flags(lld, false), ordinary);
            assert_eq!(Family::Gcc.link_flags(lld, true), debug);
        }
        assert!(Family::AppleClang.section_flags(false).is_empty());
        assert!(Family::AppleClang.section_flags(true).is_empty());
        assert_eq!(
            Family::AppleClang.link_flags(false, false),
            ["-Wl,-dead_strip"]
        );
        assert!(Family::AppleClang.link_flags(false, true).is_empty());
    }

    /// Lays out in `directory` an SDK in `hgraph-sdk`, stamped as an
    /// optimised build of `tag`, and a dependency prefix in `hgraph-deps`,
    /// as a release's `libexec` holds them: what the choice looks for of
    /// optimised libraries.
    fn lay_out(directory: &Path, tag: &str) {
        let package = directory.join("hgraph-sdk/lib/cmake/hgraph");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("hgraphConfig.cmake"), "").unwrap();
        fs::write(
            directory.join("hgraph-sdk/hgl-sdk.txt"),
            format!("tag={tag}\ncommit={HGRAPH_COMMIT}\n"),
        )
        .unwrap();
        for part in ["include", "lib"] {
            fs::create_dir_all(directory.join("hgraph-deps").join(part)).unwrap();
        }
    }

    /// A local Mach-O header with the install name and load commands the
    /// driver reads. The imported file and the loader's file can differ.
    fn library(path: &Path, own: &str, needed: &[&str]) {
        use object::macho;

        let mut commands = Vec::new();
        let id = (macho::LC_ID_DYLIB, own);
        let loads = needed.iter().map(|name| (macho::LC_LOAD_DYLIB, *name));
        for (kind, name) in std::iter::once(id).chain(loads) {
            // Six words, then the NUL-terminated name, padded to eight bytes.
            let size = (24 + name.len() + 1).next_multiple_of(8);
            let end = commands.len() + size;
            commands.extend(
                [kind.0, size as u32, 24, 0, 0, 0]
                    .into_iter()
                    .flat_map(u32::to_le_bytes),
            );
            commands.extend(name.as_bytes());
            commands.resize(end, 0);
        }
        let header = [
            macho::MH_MAGIC_64,
            macho::CPU_TYPE_X86_64.0,
            macho::CPU_SUBTYPE_X86_64_ALL.0,
            macho::MH_DYLIB.0,
            1 + needed.len() as u32,
            commands.len() as u32,
            0,
            0,
        ];
        let mut bytes: Vec<_> = header.into_iter().flat_map(u32::to_le_bytes).collect();
        bytes.extend(commands);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    /// Lays out in `directory` hgraph's libraries built for debugging, of
    /// `tag`, as the `hgl-debug` package installs them: the SDK, stamped
    /// as a Debug build, and the dependency prefix, each CMake package with
    /// the libraries it imports.
    fn lay_out_debug(directory: &Path, tag: &str) {
        lay_out(directory, tag);
        fs::write(
            directory.join(super::package::VERSION_STAMP),
            concat!(env!("CARGO_PKG_VERSION"), "\n"),
        )
        .unwrap();
        fs::write(
            directory.join("hgraph-sdk/hgl-sdk.txt"),
            format!("tag={tag}\ncommit={HGRAPH_COMMIT}\nbuild-type=Debug\n"),
        )
        .unwrap();
        let packages: [(&str, &str, &str, &str, &[&str]); 4] = [
            (
                "hgraph-sdk",
                "hgraph",
                "Config",
                "hgraphTargets",
                &["libhgraph_runtime", "libhgraph_wiring"],
            ),
            ("hgraph-deps", "fmt", "-config", "fmt-targets", &["libfmtd"]),
            (
                "hgraph-deps",
                "spdlog",
                "Config",
                "spdlogConfigTargets",
                &["libspdlogd"],
            ),
            (
                "hgraph-deps",
                "simdjson",
                "-config",
                "simdjsonTargets",
                &["libsimdjson"],
            ),
        ];
        for (prefix, name, config, export, libraries) in packages {
            let package = directory.join(prefix).join("lib/cmake").join(name);
            fs::create_dir_all(&package).unwrap();
            fs::write(package.join(format!("{name}{config}.cmake")), "").unwrap();
            let version = if config == "Config" {
                "Version"
            } else {
                "-version"
            };
            fs::write(package.join(format!("{name}{config}{version}.cmake")), "").unwrap();
            let mut targets = String::new();
            for file in libraries {
                let target = file.strip_prefix("libhgraph_").unwrap_or(name);
                let file = format!("{file}{SUFFIX}");
                library(&directory.join(prefix).join("lib").join(&file), &file, &[]);
                targets.push_str(&format!(
                    "list(APPEND _cmake_import_check_files_for_{name}::{target} \
                     \"${{_IMPORT_PREFIX}}/lib/{file}\" )\n"
                ));
            }
            fs::write(package.join(format!("{export}.cmake")), "").unwrap();
            fs::write(package.join(format!("{export}-debug.cmake")), targets).unwrap();
        }
    }

    /// A release unpacked in a new directory, with its optimised
    /// libraries; and, where `debug` gives a tag, the `hgl-debug`
    /// package's libraries of that tag installed beside them.
    fn release(debug: Option<&str>) -> tempfile::TempDir {
        let bundle = tempfile::tempdir().unwrap();
        let libexec = bundle.path().join("libexec");
        lay_out(&libexec, HGRAPH_TAG);
        if let Some(tag) = debug {
            lay_out_debug(&libexec.join("hgraph-debug"), tag);
        }
        bundle
    }

    /// `path` resolved, as the choice gives its paths.
    fn real(path: PathBuf) -> PathBuf {
        fs::canonicalize(path).unwrap()
    }

    /// The choice with only `set` in the environment, and the release
    /// unpacked in `bundle`, resolved as [`super::bundle`] gives it.
    fn chosen_with(
        debug: bool,
        set: &[(&str, &Path)],
        bundle: Option<&Path>,
    ) -> Result<Hgraph, String> {
        let variables = |name: &str| {
            set.iter()
                .find(|(named, _)| *named == name)
                .map(|(_, value)| OsString::from(value))
        };
        let bundle = bundle.map(|bundle| real(bundle.to_path_buf()));
        choose(debug, &variables, bundle.as_deref())
    }

    /// The choice of a debug build of a release with the `hgl-debug`
    /// package beside it, after `damage` is done to the package: the
    /// optimised libraries, and why.
    fn passed_over(damage: impl Fn(&Path)) -> String {
        let bundle = release(Some(HGRAPH_TAG));
        let beside = bundle.path().join("libexec/hgraph-debug");
        damage(&beside);
        let hgraph = chosen_with(true, &[], Some(bundle.path())).unwrap();
        assert_eq!(hgraph.build, Build::Optimised, "{}", hgraph.said());
        assert_eq!(hgraph.sdk, real(bundle.path().join("libexec/hgraph-sdk")));
        let said = hgraph.said();
        let prefix = format!(
            "a debug build, with hgraph's optimised libraries in {}: the `hgl-debug` package beside \
             hgl, in {}, ",
            hgraph.sdk.display(),
            real(beside).display()
        );
        said.strip_prefix(&prefix)
            .unwrap_or_else(|| panic!("{said}"))
            .to_string()
    }

    #[test]
    fn an_ordinary_build_links_the_optimised_libraries_whatever_else_is_given() {
        let bundle = release(Some(HGRAPH_TAG));
        let named = tempfile::tempdir().unwrap();
        lay_out_debug(named.path(), HGRAPH_TAG);
        let hgraph = chosen_with(
            false,
            &[("HGL_HGRAPH_DEBUG", named.path())],
            Some(bundle.path()),
        )
        .unwrap();
        assert_eq!(hgraph.build, Build::Optimised);
        assert_eq!(hgraph.sdk, real(bundle.path().join("libexec/hgraph-sdk")));
        assert_eq!(hgraph.deps, real(bundle.path().join("libexec/hgraph-deps")));
    }

    #[cfg(unix)]
    #[test]
    fn a_debug_build_links_the_libraries_hgl_hgraph_debug_names() {
        let bundle = release(Some(HGRAPH_TAG));
        let named = tempfile::tempdir().unwrap();
        lay_out_debug(named.path(), HGRAPH_TAG);
        let own = release(None);
        let own_sdk = own.path().join("libexec/hgraph-sdk");
        let hgraph = chosen_with(
            true,
            &[
                ("HGL_HGRAPH_DEBUG", named.path()),
                ("HGL_HGRAPH_SDK", &own_sdk),
            ],
            Some(bundle.path()),
        )
        .unwrap();
        assert_eq!(hgraph.build, Build::Debug);
        assert_eq!(hgraph.sdk, real(named.path().join("hgraph-sdk")));
        assert_eq!(hgraph.deps, real(named.path().join("hgraph-deps")));
        assert_eq!(hgraph.tag_mismatch, None);
        assert_eq!(
            hgraph.said(),
            format!(
                "a debug build, with hgraph's debug libraries in {}, named by HGL_HGRAPH_DEBUG",
                real(named.path().to_path_buf()).display()
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_sdk_with_another_missing_or_empty_tag_is_refused_unless_overridden() {
        let bundle = release(None);
        let own = release(None);
        let sdk = own.path().join("libexec/hgraph-sdk");
        let deps = own.path().join("libexec/hgraph-deps");
        let mismatched = "0.0.1";

        // HGL_HGRAPH_SDK with another tag stops and names both tags, the
        // SDK path, and the override variable.
        fs::write(sdk.join("hgl-sdk.txt"), format!("tag={mismatched}\n")).unwrap();
        let error = chosen_with(
            false,
            &[("HGL_HGRAPH_SDK", &sdk), ("HGL_HGRAPH_DEPS", &deps)],
            None,
        )
        .unwrap_err();
        assert!(error.contains(mismatched), "{error}");
        assert!(error.contains(HGRAPH_TAG), "{error}");
        assert!(
            error.contains(&real(sdk.clone()).display().to_string()),
            "{error}"
        );
        assert!(error.contains(super::ALLOW_TAG_MISMATCH), "{error}");

        // Setting the override to empty or "0" does not override the check.
        for off in [Path::new(""), Path::new("0")] {
            let error = chosen_with(
                false,
                &[
                    ("HGL_HGRAPH_SDK", &sdk),
                    ("HGL_HGRAPH_DEPS", &deps),
                    (super::ALLOW_TAG_MISMATCH, off),
                ],
                None,
            )
            .unwrap_err();
            assert!(error.contains(mismatched), "{error}");
        }

        // With the override set, choose succeeds with a warning naming both tags.
        let allowed = chosen_with(
            false,
            &[
                ("HGL_HGRAPH_SDK", &sdk),
                ("HGL_HGRAPH_DEPS", &deps),
                (super::ALLOW_TAG_MISMATCH, Path::new("1")),
            ],
            None,
        )
        .unwrap();
        let warning = allowed.tag_mismatch.unwrap();
        assert!(warning.contains(mismatched), "{warning}");
        assert!(warning.contains(HGRAPH_TAG), "{warning}");
        assert!(
            warning.contains(&real(sdk.clone()).display().to_string()),
            "{warning}"
        );

        // An SDK with no `tag` line or no `hgl-sdk.txt` stops the same way.
        fs::write(sdk.join("hgl-sdk.txt"), "commit=abc\n").unwrap();
        let no_tag = chosen_with(
            false,
            &[("HGL_HGRAPH_SDK", &sdk), ("HGL_HGRAPH_DEPS", &deps)],
            None,
        )
        .unwrap_err();
        assert!(
            no_tag.contains("has no one `tag` line in `hgl-sdk.txt`"),
            "{no_tag}"
        );
        assert!(no_tag.contains(HGRAPH_TAG), "{no_tag}");
        assert!(no_tag.contains(super::ALLOW_TAG_MISMATCH), "{no_tag}");

        fs::remove_file(sdk.join("hgl-sdk.txt")).unwrap();
        let no_file = chosen_with(
            false,
            &[("HGL_HGRAPH_SDK", &sdk), ("HGL_HGRAPH_DEPS", &deps)],
            None,
        )
        .unwrap_err();
        assert!(no_file.contains("holds no `hgl-sdk.txt`"), "{no_file}");
        assert!(no_file.contains(HGRAPH_TAG), "{no_file}");
        assert!(no_file.contains(super::ALLOW_TAG_MISMATCH), "{no_file}");

        // A stub directory with `hgl-sdk.txt` alone reaches the tag check.
        let stub = tempfile::tempdir().unwrap();
        fs::write(
            stub.path().join("hgl-sdk.txt"),
            format!("tag={mismatched}\n"),
        )
        .unwrap();
        let stub_err = chosen_with(false, &[("HGL_HGRAPH_SDK", stub.path())], None).unwrap_err();
        assert!(stub_err.contains(mismatched), "{stub_err}");
        assert!(stub_err.contains(HGRAPH_TAG), "{stub_err}");

        // A bundled SDK with another tag stops too, and passes with override.
        let bundled_sdk = bundle.path().join("libexec/hgraph-sdk");
        fs::write(
            bundled_sdk.join("hgl-sdk.txt"),
            format!("tag={mismatched}\n"),
        )
        .unwrap();
        let bundled_err = chosen_with(false, &[], Some(bundle.path())).unwrap_err();
        assert!(bundled_err.contains(mismatched), "{bundled_err}");
        assert!(bundled_err.contains(HGRAPH_TAG), "{bundled_err}");
        let bundled_ok = chosen_with(
            false,
            &[(super::ALLOW_TAG_MISMATCH, Path::new("1"))],
            Some(bundle.path()),
        )
        .unwrap();
        assert!(bundled_ok.tag_mismatch.is_some());

        // `HGL_HGRAPH_DEBUG` of another tag stops unless overridden.
        let debug_dir = tempfile::tempdir().unwrap();
        lay_out_debug(debug_dir.path(), mismatched);
        let debug_err = chosen_with(
            true,
            &[("HGL_HGRAPH_DEBUG", debug_dir.path())],
            Some(bundle.path()),
        )
        .unwrap_err();
        assert!(debug_err.contains(mismatched), "{debug_err}");
        assert!(debug_err.contains(HGRAPH_TAG), "{debug_err}");
        let debug_ok = chosen_with(
            true,
            &[
                ("HGL_HGRAPH_DEBUG", debug_dir.path()),
                (super::ALLOW_TAG_MISMATCH, Path::new("1")),
            ],
            Some(bundle.path()),
        )
        .unwrap();
        assert_eq!(debug_ok.build, Build::Debug);
        assert!(debug_ok.tag_mismatch.is_some());
    }

    #[cfg(unix)]
    #[test]
    fn debug_launch_maps_only_the_selected_packages_engine_sources() {
        use crate::hgraph::application::DebugLaunch;

        let bundle = release(Some(HGRAPH_TAG));
        let bundled = bundle.path().join("libexec/hgraph-debug/hgraph-source");
        let named = tempfile::tempdir().unwrap();
        let named_sources = named.path().join("hgraph-source");
        lay_out_debug(named.path(), HGRAPH_TAG);

        let launch = |variables: &[(&str, &Path)]| {
            let hgraph = chosen_with(true, variables, Some(bundle.path())).unwrap();
            let description =
                DebugLaunch::new(Path::new("program"), vec![], &None, &hgraph).unwrap();
            serde_json::to_value(description).unwrap()
        };
        assert!(launch(&[]).get("sourceMap").is_none());
        fs::create_dir_all(bundled.join("src")).unwrap();
        assert!(launch(&[]).get("sourceMap").is_none());
        fs::create_dir(bundled.join("include")).unwrap();
        const MAPPED_PREFIX: &str = "/hgl-release/hgraph";
        assert_eq!(
            launch(&[])["sourceMap"][MAPPED_PREFIX],
            real(bundled).to_str().unwrap()
        );

        for directory in ["src", "include"] {
            fs::create_dir_all(named_sources.join(directory)).unwrap();
        }
        let override_package = [("HGL_HGRAPH_DEBUG", named.path())];
        assert_eq!(
            launch(&override_package)["sourceMap"][MAPPED_PREFIX],
            real(named_sources).to_str().unwrap()
        );
        fs::write(named.path().join("hgl-debug.txt"), "0.0.0\n").unwrap();
        let fallback = launch(&override_package);
        assert_eq!(fallback["hgraph"]["libraries"], "optimised");
        assert!(fallback.get("sourceMap").is_none());
    }

    #[test]
    fn hgl_hgraph_debug_names_whole_libraries_built_for_debugging() {
        let bundle = release(Some(HGRAPH_TAG));
        let named = |damage: &dyn Fn(&Path)| {
            let directory = tempfile::tempdir().unwrap();
            lay_out_debug(directory.path(), HGRAPH_TAG);
            damage(directory.path());
            let reason = chosen_with(
                true,
                &[("HGL_HGRAPH_DEBUG", directory.path())],
                Some(bundle.path()),
            )
            .unwrap_err();
            let prefix = format!(
                "HGL_HGRAPH_DEBUG names {}, which ",
                directory.path().display()
            );
            let suffix = ": set it to the directory of hgraph's libraries built for debugging, \
                          which holds the SDK in `hgraph-sdk` and its dependencies in `hgraph-deps`";
            reason
                .strip_prefix(&prefix)
                .and_then(|rest| rest.strip_suffix(suffix))
                .unwrap_or_else(|| panic!("{reason}"))
                .to_string()
        };
        let empty = chosen_with(
            true,
            &[("HGL_HGRAPH_DEBUG", Path::new(""))],
            Some(bundle.path()),
        );
        assert!(
            empty
                .unwrap_err()
                .starts_with("HGL_HGRAPH_DEBUG is empty: ")
        );
        assert_eq!(
            named(&|directory| fs::remove_dir(directory.join("hgraph-deps/include")).unwrap()),
            "holds no `hgraph-deps/include`"
        );
        // The optimised libraries, named as debug ones.
        assert_eq!(
            named(&|directory| {
                fs::write(
                    directory.join("hgraph-sdk/hgl-sdk.txt"),
                    format!("tag={HGRAPH_TAG}\ncommit={HGRAPH_COMMIT}\n"),
                )
                .unwrap()
            }),
            "is not built for debugging: its `hgraph-sdk/hgl-sdk.txt` names no build type, as an \
             optimised build's does"
        );
        assert_eq!(
            named(&|directory| {
                fs::remove_file(directory.join(format!("hgraph-deps/lib/libspdlogd{SUFFIX}")))
                    .unwrap()
            }),
            format!(
                "lacks `hgraph-deps/lib/libspdlogd{SUFFIX}`, which its CMake package `spdlog` imports"
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_debug_build_links_the_package_installed_beside_hgl() {
        let bundle = release(Some(HGRAPH_TAG));
        let hgraph = chosen_with(true, &[], Some(bundle.path())).unwrap();
        let beside = real(bundle.path().join("libexec/hgraph-debug"));
        assert_eq!(hgraph.build, Build::Debug);
        assert_eq!(hgraph.sdk, beside.join("hgraph-sdk"));
        assert_eq!(hgraph.deps, beside.join("hgraph-deps"));
        assert_eq!(
            hgraph.said(),
            format!(
                "a debug build, with hgraph's debug libraries in {}, installed beside hgl",
                beside.display()
            )
        );
    }

    #[test]
    fn a_debug_build_with_no_package_links_the_optimised_libraries_and_says_why() {
        let bundle = release(None);
        let hgraph = chosen_with(true, &[], Some(bundle.path())).unwrap();
        assert_eq!(hgraph.build, Build::Optimised);
        assert_eq!(
            hgraph.said(),
            format!(
                "a debug build, with hgraph's optimised libraries in {}: the `hgl-debug` package \
                 is not installed beside hgl, and HGL_HGRAPH_DEBUG is not set",
                real(bundle.path().join("libexec/hgraph-sdk")).display()
            )
        );
    }

    /// A version problem passes over the package from either source, even
    /// when the rest of the package matches the current hgraph tag.
    fn check_debug_version_fallback(update_stamp: impl FnOnce(&Path), reason: &str) {
        let bundle = release(Some(HGRAPH_TAG));
        let named = bundle.path().join("libexec/hgraph-debug");
        update_stamp(&named.join(super::package::VERSION_STAMP));
        for variables in [vec![], vec![("HGL_HGRAPH_DEBUG", named.as_path())]] {
            let hgraph = chosen_with(true, &variables, Some(bundle.path())).unwrap();
            assert_eq!(hgraph.build, Build::Optimised, "{}", hgraph.said());
            assert_eq!(hgraph.sdk, real(bundle.path().join("libexec/hgraph-sdk")));
            assert_eq!(hgraph.deps, real(bundle.path().join("libexec/hgraph-deps")));
            assert!(hgraph.said().ends_with(reason), "{}", hgraph.said());
        }
    }

    #[test]
    fn a_debug_package_of_another_hgl_version_is_passed_over() {
        check_debug_version_fallback(
            |stamp| fs::write(stamp, "0.0.1\n").unwrap(),
            concat!(
                "is for hgl 0.0.1, and this hgl is ",
                env!("CARGO_PKG_VERSION")
            ),
        );
    }

    #[test]
    fn a_debug_package_with_no_hgl_version_stamp_is_passed_over() {
        check_debug_version_fallback(
            |stamp| fs::remove_file(stamp).unwrap(),
            "holds no `hgl-debug.txt` identifying its hgl version",
        );
    }

    #[test]
    fn a_package_beside_hgl_laid_out_wrongly_says_what_is_wrong() {
        assert_eq!(
            passed_over(|beside| fs::remove_dir(beside.join("hgraph-deps/include")).unwrap()),
            "holds no `hgraph-deps/include`"
        );
        assert_eq!(
            passed_over(|beside| fs::remove_dir_all(beside.join("hgraph-sdk")).unwrap()),
            "holds no `hgraph-sdk/lib/cmake/hgraph/hgraphConfig.cmake`"
        );
    }

    #[test]
    fn a_package_beside_hgl_not_built_for_debugging_is_passed_over() {
        assert_eq!(
            passed_over(|beside| fs::remove_file(beside.join("hgraph-sdk/hgl-sdk.txt")).unwrap()),
            "holds no `hgraph-sdk/hgl-sdk.txt`, which says how the SDK was built"
        );
        assert_eq!(
            passed_over(|beside| {
                fs::write(
                    beside.join("hgraph-sdk/hgl-sdk.txt"),
                    format!("tag={HGRAPH_TAG}\ncommit={HGRAPH_COMMIT}\nbuild-type=Release\n"),
                )
                .unwrap()
            }),
            "is not built for debugging: its `hgraph-sdk/hgl-sdk.txt` says `build-type=Release`"
        );
    }

    #[test]
    fn a_package_beside_hgl_missing_a_library_is_passed_over() {
        assert_eq!(
            passed_over(|beside| {
                fs::remove_file(beside.join(format!("hgraph-sdk/lib/libhgraph_runtime{SUFFIX}")))
                    .unwrap()
            }),
            format!(
                "lacks `hgraph-sdk/lib/libhgraph_runtime{SUFFIX}`, which its CMake package \
                 `hgraph` imports"
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_package_beside_hgl_with_a_library_cut_short_is_passed_over() {
        let said = passed_over(|beside| {
            let library = beside.join(format!("hgraph-deps/lib/libfmtd{SUFFIX}"));
            let whole = fs::read(&library).unwrap();
            fs::remove_file(&library).unwrap();
            fs::write(&library, &whole[..whole.len() / 2]).unwrap();
        });
        assert!(
            said.starts_with(&format!(
                "holds `hgraph-deps/lib/libfmtd{SUFFIX}`, which is not a whole library: "
            )),
            "{said}"
        );
    }

    #[test]
    fn a_package_beside_hgl_missing_a_cmake_package_is_passed_over() {
        // A debug build would otherwise find spdlog's package in another
        // prefix, one on the `PATH` say, and link two spdlogs.
        assert_eq!(
            passed_over(|beside| {
                fs::remove_dir_all(beside.join("hgraph-deps/lib/cmake/spdlog")).unwrap()
            }),
            "holds no CMake package `spdlog` in `hgraph-deps/lib/cmake/spdlog`"
        );
        assert_eq!(
            passed_over(|beside| {
                fs::write(
                    beside.join("hgraph-deps/lib/cmake/fmt/fmt-targets-debug.cmake"),
                    "",
                )
                .unwrap()
            }),
            "holds a CMake package `fmt` in `hgraph-deps/lib/cmake/fmt` that imports no library"
        );
    }

    /// #3454: the same damage selects optimised libraries beside hgl and
    /// stops an explicit request. A usable set may still carry a notice.
    fn check_debug_choice(bundle: &Path, expected: Result<&str, &str>) {
        let beside = bundle.join("libexec/hgraph-debug");
        let bundled = chosen_with(true, &[], Some(bundle)).unwrap();
        let named = chosen_with(true, &[("HGL_HGRAPH_DEBUG", &beside)], Some(bundle));
        match expected {
            Err(reason) => {
                assert_eq!(bundled.build, Build::Optimised, "{}", bundled.said());
                assert!(bundled.said().contains(reason), "{}", bundled.said());
                let error = named.unwrap_err();
                assert!(
                    error.contains("HGL_HGRAPH_DEBUG") && error.contains(reason),
                    "{error}"
                );
            }
            Ok(notice) => {
                for chosen in [bundled, named.unwrap()] {
                    assert_eq!(chosen.build, Build::Debug, "{}", chosen.said());
                    let said = chosen.said();
                    if notice.is_empty() {
                        assert!(!said.contains("this check does not read"), "{said}");
                    } else {
                        assert_eq!(said.matches(notice).count(), 1, "{said}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_stray_export_does_not_supply_fmts_import() {
        let bundle = release(Some(HGRAPH_TAG));
        let cmake = bundle
            .path()
            .join("libexec/hgraph-debug/hgraph-deps/lib/cmake");
        let fmt = cmake.join("fmt/fmt-targets-debug.cmake");
        let original = fs::read_to_string(&fmt).unwrap();
        fs::copy(
            cmake.join("spdlog/spdlogConfigTargets-debug.cmake"),
            cmake.join("fmt/fmt-targets-stray.cmake"),
        )
        .unwrap();
        fs::write(&fmt, "").unwrap();
        check_debug_choice(
            bundle.path(),
            Err(
                "package `fmt` in `hgraph-deps/lib/cmake/fmt` that imports no library for `fmt::fmt`",
            ),
        );
        fs::write(
            &fmt,
            original.replace("_cmake_import_check_files_for_", "_IMPORT_CHECK_FILES_FOR_"),
        )
        .unwrap();
        check_debug_choice(bundle.path(), Ok(""));
    }

    #[test]
    fn only_fragments_loaded_by_the_export_count() {
        let bundle = release(Some(HGRAPH_TAG));
        let lib = bundle.path().join("libexec/hgraph-debug/hgraph-deps/lib");
        let fmt = lib.join("cmake/fmt");
        let fragment = fmt.join("fmt-targets-debug.cmake");
        let backup = fmt.join("backup.cmake");
        let original = fs::read_to_string(&fragment).unwrap();
        let name = format!("libfmtd{SUFFIX}");
        fs::create_dir(lib.join("old")).unwrap();
        fs::copy(lib.join(&name), lib.join("old").join(&name)).unwrap();
        fs::write(&backup, original.replace("/lib/", "/lib/old/")).unwrap();
        check_debug_choice(bundle.path(), Ok(""));

        fs::remove_file(&backup).unwrap();
        fs::rename(fragment, backup).unwrap();
        check_debug_choice(
            bundle.path(),
            Err("package `fmt` in `hgraph-deps/lib/cmake/fmt` that imports no library"),
        );
    }

    #[test]
    fn debug_fragments_follow_the_hosts_cmake_glob_case_rules() {
        let bundle = release(Some(HGRAPH_TAG));
        let fmt = bundle
            .path()
            .join("libexec/hgraph-debug/hgraph-deps/lib/cmake/fmt");
        let original = fmt.join("fmt-targets-debug.cmake");
        let contents = fs::read(&original).unwrap();
        fs::remove_file(original).unwrap();
        for spelling in ["FMT-targets-debug.cmake", "fmt-targets-debug.CMAKE"] {
            let fragment = fmt.join(spelling);
            fs::write(&fragment, &contents).unwrap();
            if cfg!(any(target_os = "macos", windows)) {
                check_debug_choice(bundle.path(), Ok(""));
            } else {
                check_debug_choice(
                    bundle.path(),
                    Err("package `fmt` in `hgraph-deps/lib/cmake/fmt` that imports no library"),
                );
            }
            fs::remove_file(fragment).unwrap();
        }
    }

    #[test]
    fn simdjson_checks_the_static_archive_only_when_the_export_is_included() {
        let bundle = release(Some(HGRAPH_TAG));
        let lib = bundle.path().join("libexec/hgraph-debug/hgraph-deps/lib");
        let package = lib.join("cmake/simdjson");
        fs::write(
            package.join("simdjson_staticTargets-debug.cmake"),
            "list(APPEND _cmake_import_check_files_for_simdjson::simdjson_static \
             \"${_IMPORT_PREFIX}/lib/libsimdjson_static.a\" )\n",
        )
        .unwrap();
        // An orphan fragment is never included by simdjson-config.cmake.
        check_debug_choice(bundle.path(), Ok(""));
        fs::write(package.join("simdjson_staticTargets.cmake"), "").unwrap();
        check_debug_choice(
            bundle.path(),
            Err(
                "lacks `hgraph-deps/lib/libsimdjson_static.a`, which its CMake package `simdjson` imports",
            ),
        );

        let mut archive = b"!<arch>\n".to_vec();
        archive.extend([b' '; 60]);
        fs::write(lib.join("libsimdjson_static.a"), archive).unwrap();
        check_debug_choice(
            bundle.path(),
            Ok("`hgraph-deps/lib/libsimdjson_static.a` is of a form this check does not read"),
        );
    }

    #[test]
    fn debug_fragments_need_their_export_entry_file() {
        let bundle = release(Some(HGRAPH_TAG));
        let debug = bundle.path().join("libexec/hgraph-debug");
        for export in [
            "hgraph-sdk/lib/cmake/hgraph/hgraphTargets.cmake",
            "hgraph-deps/lib/cmake/fmt/fmt-targets.cmake",
            "hgraph-deps/lib/cmake/spdlog/spdlogConfigTargets.cmake",
            "hgraph-deps/lib/cmake/simdjson/simdjsonTargets.cmake",
        ] {
            fs::remove_file(debug.join(export)).unwrap();
            check_debug_choice(bundle.path(), Err(export));
            fs::write(debug.join(export), "").unwrap();
        }
        check_debug_choice(bundle.path(), Ok(""));
    }

    #[test]
    fn the_first_hgraph_config_needs_its_own_version_file() {
        let bundle = release(Some(HGRAPH_TAG));
        let package = bundle
            .path()
            .join("libexec/hgraph-debug/hgraph-sdk/lib/cmake/hgraph");
        fs::write(package.join("hgraph-config.cmake"), "").unwrap();
        let version = package.join("hgraphConfigVersion.cmake");
        fs::rename(&version, package.join("hgraph-config-version.cmake")).unwrap();
        check_debug_choice(bundle.path(), Err("no version file for `hgraph`"));
        fs::write(version, "").unwrap();
        check_debug_choice(bundle.path(), Ok(""));
    }

    #[test]
    fn each_debug_config_needs_its_own_version_file() {
        let bundle = release(Some(HGRAPH_TAG));
        let debug = bundle.path().join("libexec/hgraph-debug");
        for (prefix, name, version) in [
            ("hgraph-sdk", "hgraph", "ConfigVersion"),
            ("hgraph-deps", "fmt", "-config-version"),
            ("hgraph-deps", "spdlog", "ConfigVersion"),
            ("hgraph-deps", "simdjson", "-config-version"),
        ] {
            let file = debug.join(format!("{prefix}/lib/cmake/{name}/{name}{version}.cmake"));
            fs::remove_file(&file).unwrap();
            check_debug_choice(bundle.path(), Err(&format!("no version file for `{name}`")));
            fs::write(file, "").unwrap();
        }
        let fmt = debug.join("hgraph-deps/lib/cmake/fmt");
        // A version file for a missing config cannot satisfy the lookup.
        fs::rename(
            fmt.join("fmt-config-version.cmake"),
            fmt.join("fmtConfigVersion.cmake"),
        )
        .unwrap();
        check_debug_choice(bundle.path(), Err("no version file for `fmt`"));
        fs::rename(
            fmt.join("fmtConfigVersion.cmake"),
            fmt.join("fmt-configVersion.cmake"),
        )
        .unwrap();
        // Unlike hgraph, the initial exact lookup can skip an unversioned config.
        fs::write(fmt.join("fmtConfig.cmake"), "").unwrap();
        check_debug_choice(bundle.path(), Ok(""));
    }

    #[cfg(unix)]
    #[test]
    fn debug_packages_and_their_imports_must_resolve_in_place() {
        use std::os::unix::fs::symlink;

        let bundle = release(Some(HGRAPH_TAG));
        let lib = bundle.path().join("libexec/hgraph-debug/hgraph-deps/lib");
        let fmt = lib.join("cmake/fmt");
        let moved = lib.join("cmake/other");
        fs::rename(&fmt, &moved).unwrap();
        symlink(&moved, &fmt).unwrap();
        check_debug_choice(
            bundle.path(),
            Err("package `fmt` that resolves outside `hgraph-deps/lib/cmake/fmt`"),
        );
        fs::remove_file(&fmt).unwrap();
        fs::rename(moved, fmt).unwrap();

        let imported = lib.join(format!("libfmtd{SUFFIX}"));
        let outside = bundle.path().join("other-fmt");
        fs::rename(&imported, &outside).unwrap();
        symlink(&outside, &imported).unwrap();
        check_debug_choice(bundle.path(), Err("resolves outside `hgraph-deps/lib`"));
        fs::remove_file(&imported).unwrap();
        let versioned = lib.join("libfmtd.so.12.1.0");
        fs::rename(outside, &versioned).unwrap();
        symlink(versioned, imported).unwrap();
        check_debug_choice(bundle.path(), Ok(""));
    }

    #[cfg(unix)]
    #[test]
    fn a_loader_link_must_stay_in_one_of_the_two_library_directories() {
        use std::os::unix::fs::symlink;

        let bundle = release(Some(HGRAPH_TAG));
        let debug = bundle.path().join("libexec/hgraph-debug");
        let lib = debug.join("hgraph-deps/lib");
        let name = "libspdlogd.so.1.17";
        let imported = lib.join(format!("libspdlogd{SUFFIX}"));
        library(&imported, name, &[]);
        let outside = bundle.path().join("other-spdlog");
        fs::copy(&imported, &outside).unwrap();
        let loaded = lib.join(name);
        symlink(outside, &loaded).unwrap();
        check_debug_choice(
            bundle.path(),
            Err("`hgraph-deps/lib/libspdlogd.so.1.17` which resolves outside"),
        );
        fs::remove_file(&loaded).unwrap();
        symlink(imported, &loaded).unwrap();
        check_debug_choice(bundle.path(), Ok(""));
        // A loader name in the SDK can also lead to the dependency prefix.
        symlink(loaded, debug.join("hgraph-sdk/lib").join(name)).unwrap();
        check_debug_choice(bundle.path(), Ok(""));
    }

    #[test]
    fn the_loader_file_can_have_its_own_dependencies_or_a_form_we_do_not_read() {
        let bundle = release(Some(HGRAPH_TAG));
        let lib = bundle.path().join("libexec/hgraph-debug/hgraph-deps/lib");
        let imported = lib.join(format!("libspdlogd{SUFFIX}"));
        let name = "libspdlogd.so.1.17";
        let loaded = lib.join(name);
        let fmt = format!("libfmtd{SUFFIX}");
        library(&imported, name, &[&fmt]);
        library(&loaded, name, &["libfmtd.so.11"]);
        check_debug_choice(
            bundle.path(),
            Err("`hgraph-deps/lib/libspdlogd.so.1.17`, which needs `libfmtd.so.11`"),
        );

        // A complete cycle through the file the loader actually opens.
        library(&loaded, name, &[&fmt]);
        library(&lib.join(&fmt), &fmt, &[name]);
        check_debug_choice(bundle.path(), Ok(""));

        // A universal Mach-O, reached only by loader name.
        let mut universal = [0; 32];
        universal[..4].copy_from_slice(&object::macho::FAT_MAGIC.to_be_bytes());
        fs::write(loaded, universal).unwrap();
        check_debug_choice(
            bundle.path(),
            Ok("`hgraph-deps/lib/libspdlogd.so.1.17` is of a form this check does not read"),
        );
    }

    #[test]
    fn a_debug_build_against_the_users_own_sdk_does_not_take_the_package() {
        let bundle = release(Some(HGRAPH_TAG));
        let own = release(None);
        let sdk = own.path().join("libexec/hgraph-sdk");
        let deps = own.path().join("libexec/hgraph-deps");
        for set in [
            vec![
                ("HGL_HGRAPH_SDK", sdk.as_path()),
                ("HGL_HGRAPH_DEPS", deps.as_path()),
            ],
            vec![("HGL_HGRAPH_DEPS", deps.as_path())],
        ] {
            let hgraph = chosen_with(true, &set, Some(bundle.path())).unwrap();
            assert_eq!(hgraph.build, Build::Optimised);
            assert_eq!(hgraph.deps, real(deps.clone()));
            assert!(
                hgraph.said().ends_with(&format!(
                    ": {} names them, and HGL_HGRAPH_DEBUG names no debug libraries",
                    set[0].0
                )),
                "{}",
                hgraph.said()
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_package_of_another_hgraph_is_not_taken() {
        let bundle = release(Some("0.0.1"));
        let hgraph = chosen_with(true, &[], Some(bundle.path())).unwrap();
        assert_eq!(hgraph.build, Build::Optimised);
        assert!(
            hgraph.said().ends_with(&format!(
                "are hgraph 0.0.1 at {HGRAPH_COMMIT}, and this hgl writes for hgraph {HGRAPH_TAG} \
                 at {HGRAPH_COMMIT}"
            )),
            "{}",
            hgraph.said()
        );
    }

    /// A commit of hgraph's tag other than the one `HGRAPH_COMMIT` locks it
    /// to: that of the release before, which an SDK cached under the tag
    /// may have been built from.
    #[cfg(unix)]
    const OTHER_COMMIT: &str = "07ec1072b4e9cd2ba3a74f4ebf93c3c286e2d274";

    #[cfg(unix)]
    #[test]
    fn a_package_of_the_tag_at_another_commit_is_not_taken() {
        let bundle = release(Some(HGRAPH_TAG));
        let stamp = bundle
            .path()
            .join("libexec/hgraph-debug/hgraph-sdk/hgl-sdk.txt");
        fs::write(
            &stamp,
            format!("tag={HGRAPH_TAG}\ncommit={OTHER_COMMIT}\nbuild-type=Debug\n"),
        )
        .unwrap();
        let hgraph = chosen_with(true, &[], Some(bundle.path())).unwrap();
        assert_eq!(hgraph.build, Build::Optimised);
        assert!(
            hgraph.said().ends_with(&format!(
                "are hgraph {HGRAPH_TAG} at {OTHER_COMMIT}, and this hgl writes for hgraph \
                 {HGRAPH_TAG} at {HGRAPH_COMMIT}"
            )),
            "{}",
            hgraph.said()
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_sdk_of_the_tag_at_another_or_no_commit_is_refused_unless_overridden() {
        let bundle = release(None);
        let own = release(None);
        let sdk = own.path().join("libexec/hgraph-sdk");
        let deps = own.path().join("libexec/hgraph-deps");
        let named = [
            ("HGL_HGRAPH_SDK", sdk.as_path()),
            ("HGL_HGRAPH_DEPS", deps.as_path()),
        ];

        // HGL_HGRAPH_SDK of the tag at another commit, or at none, stops and
        // names both identities and the override variable.
        for (stamp, said) in [
            (
                format!("tag={HGRAPH_TAG}\ncommit={OTHER_COMMIT}\narrow=off\n"),
                OTHER_COMMIT,
            ),
            (format!("tag={HGRAPH_TAG}\narrow=off\n"), "no one commit"),
        ] {
            fs::write(sdk.join("hgl-sdk.txt"), stamp).unwrap();
            let error = chosen_with(false, &named, None).unwrap_err();
            assert!(
                error.contains(&format!("is hgraph {HGRAPH_TAG} at {said}")),
                "{error}"
            );
            assert!(error.contains(HGRAPH_COMMIT), "{error}");
            assert!(error.contains(super::ALLOW_TAG_MISMATCH), "{error}");
        }
        let mut allowed = named.to_vec();
        allowed.push((super::ALLOW_TAG_MISMATCH, Path::new("1")));
        let warning = chosen_with(false, &allowed, None)
            .unwrap()
            .tag_mismatch
            .unwrap();
        assert!(warning.contains(HGRAPH_COMMIT), "{warning}");

        // The bundled SDK at another commit stops the same way.
        fs::write(
            bundle.path().join("libexec/hgraph-sdk/hgl-sdk.txt"),
            format!("tag={HGRAPH_TAG}\ncommit={OTHER_COMMIT}\n"),
        )
        .unwrap();
        let bundled = chosen_with(false, &[], Some(bundle.path())).unwrap_err();
        assert!(bundled.contains(OTHER_COMMIT), "{bundled}");

        // As does `HGL_HGRAPH_DEBUG` naming a Debug SDK at another commit.
        let debug_dir = tempfile::tempdir().unwrap();
        lay_out_debug(debug_dir.path(), HGRAPH_TAG);
        fs::write(
            debug_dir.path().join("hgraph-sdk/hgl-sdk.txt"),
            format!("tag={HGRAPH_TAG}\ncommit={OTHER_COMMIT}\nbuild-type=Debug\n"),
        )
        .unwrap();
        let debug = chosen_with(true, &[("HGL_HGRAPH_DEBUG", debug_dir.path())], None).unwrap_err();
        assert!(debug.contains(OTHER_COMMIT), "{debug}");
        assert!(debug.contains(HGRAPH_COMMIT), "{debug}");
    }

    impl Toolchain {
        /// The key for a test fixture whose inputs are all accessible.
        fn key(&self) -> String {
            self.try_key(&self.hgraph.sdk.with_file_name("cache"))
                .unwrap()
        }
    }

    /// A toolchain of `build`'s libraries in `libexec`, for a debug build
    /// where `debug` says.
    fn toolchain(libexec: &Path, build: Build, debug: bool) -> Toolchain {
        Toolchain {
            hgraph: Hgraph {
                build,
                sdk: libexec.join("hgraph-sdk"),
                deps: libexec.join("hgraph-deps"),
                debug_sources: None,
                found: String::new(),
                tag_mismatch: None,
            },
            compiler: PathBuf::from("g++"),
            family: Family::Gcc,
            version: "15.2.0".to_string(),
            banner: None,
            ninja: Some(PathBuf::from("ninja")),
            lld: None,
            flags: Vec::new(),
            debug,
            no_pch: false,
        }
    }

    fn install_fixture(directory: &Path) {
        let runtime = directory.join("runtime");
        fs::create_dir_all(runtime.join("lib")).unwrap();
        fs::write(runtime.join("lib/library"), "library").unwrap();
        fs::write(
            directory.join(super::RUNTIME_DIGEST),
            super::library::tree_digest(&runtime).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn an_edited_runtime_misses_the_shared_installation() {
        let cache = tempfile::tempdir().unwrap();
        let root = cache.path();
        let mut tool = toolchain(root, Build::Optimised, false);
        tool.no_pch = true;
        let key = tool.try_key(root).unwrap();
        let mut files = hgl_hgraph::runtime::FILES.to_vec();
        assert_eq!(key, tool.key_with_runtime(root, &files).unwrap());
        let directory = super::toolchain_directory(root, &key);
        fs::create_dir_all(&directory).unwrap();
        install_fixture(&directory);
        let description = read_description(
            r#"{"family":"gcc","compiler":"g++","compile":[],"link":[],"header":null,"libraries":[]}"#,
        )
        .unwrap();
        description
            .save(&directory.join(super::DESCRIPTION))
            .unwrap();
        assert_eq!(
            tool.prepared(root, &tool.try_key(root).unwrap()),
            Some(description)
        );

        let installed = directory.join("runtime/lib/library");
        fs::write(&installed, "changed").unwrap();
        assert!(tool.prepared(root, &key).is_none());
        fs::remove_file(installed).unwrap();
        assert!(tool.prepared(root, &key).is_none());
        install_fixture(&directory);

        // Change one byte of the actual embedded header, keeping its name and size.
        let (_, header) = files
            .iter_mut()
            .find(|(path, _)| *path == "include/hglrt/hglrt.h")
            .unwrap();
        let mut edited = header.to_vec();
        edited[0] ^= 1;
        *header = &edited;
        let changed = tool.key_with_runtime(root, &files).unwrap();
        assert!(tool.prepared(root, &changed).is_none());
    }

    /// Lays out in `root` a toolchain with a file of each kind that the
    /// runtime library is built from.
    fn library_inputs(root: &Path) -> Toolchain {
        let libexec = root.join("libexec");
        lay_out(&libexec, HGRAPH_TAG);
        let mut tool = toolchain(&libexec, Build::Optimised, false);
        tool.compiler = root.join("bin/g++");
        for path in LIBRARY_INPUTS {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "first").unwrap();
        }
        tool
    }

    /// A file of the compiler, of the SDK and of its dependencies.
    const LIBRARY_INPUTS: [&str; 7] = [
        "bin/g++",
        "libexec/hgraph-sdk/include/hgraph/version.h",
        "libexec/hgraph-sdk/lib/libhgraph_runtime.so",
        "libexec/hgraph-sdk/lib/cmake/hgraph/hgraphConfig.cmake",
        "libexec/hgraph-deps/include/fmt/format.h",
        "libexec/hgraph-deps/lib/libfmt.so.12",
        "libexec/hgraph-deps/lib/cmake/fmt/fmt-config.cmake",
    ];

    /// #4136: a run with the same inputs in another directory finds the
    /// library that this one kept, and a changed input never does.
    #[test]
    fn a_kept_library_is_keyed_by_contents_and_by_no_path() {
        use super::library::key;

        let files = hgl_hgraph::runtime::FILES;
        let [here, there] = [(); 2].map(|()| tempfile::tempdir().unwrap());
        let tool = library_inputs(here.path());
        let original = key(&tool, files).unwrap();
        assert_eq!(original, key(&library_inputs(there.path()), files).unwrap());

        for path in LIBRARY_INPUTS {
            let path = here.path().join(path);
            fs::write(&path, "second").unwrap();
            assert_ne!(original, key(&tool, files).unwrap(), "{}", path.display());
            fs::write(&path, "first").unwrap();
            assert_eq!(original, key(&tool, files).unwrap());
        }
        // The same bytes under another name are another header.
        let header = here.path().join(LIBRARY_INPUTS[1]);
        fs::rename(&header, header.with_file_name("other.h")).unwrap();
        assert_ne!(original, key(&tool, files).unwrap());
        fs::rename(header.with_file_name("other.h"), &header).unwrap();
        // The library does not link the prefix's other packages.
        fs::write(tool.hgraph.deps.join("lib/libother.so"), "").unwrap();
        assert_eq!(original, key(&tool, files).unwrap());

        let changes: [fn(&mut Toolchain); 5] = [
            |tool| tool.flags.push("-fsanitize=address".to_string()),
            |tool| tool.debug = true,
            |tool| tool.hgraph.build = Build::Debug,
            |tool| tool.version = "15.3.0".to_string(),
            |tool| tool.banner = Some("gcc version 15.2.0 (Test build)".to_string()),
        ];
        for (index, change) in changes.iter().enumerate() {
            let mut changed = tool.clone();
            change(&mut changed);
            assert_ne!(original, key(&changed, files).unwrap(), "change {index}");
        }

        for (name, same) in [
            ("include/hglrt/hglrt.h", false),
            ("src/scalar.cpp", false),
            ("CMakeLists.txt", false),
            ("tests/main.cpp", true),
        ] {
            let mut files = files.to_vec();
            let (_, bytes) = files.iter_mut().find(|(path, _)| *path == name).unwrap();
            let mut edited = bytes.to_vec();
            edited[0] ^= 1;
            *bytes = &edited;
            assert_eq!(original == key(&tool, &files).unwrap(), same, "{name}");
        }

        fs::remove_file(&tool.compiler).unwrap();
        assert!(key(&tool, files).is_err());
    }

    /// #4136: a copy is taken whole or not at all, and a damaged one is
    /// kept anew.
    #[test]
    fn a_kept_library_is_taken_only_as_it_was_kept() {
        let root = tempfile::tempdir().unwrap();
        let built = root.path().join("built");
        for (path, text) in [
            ("lib/libhglrt.so", "library"),
            ("include/hglrt.h", "header"),
        ] {
            let path = built.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let store = root.path().join("store");
        let kept = super::library::Kept::at(&store, "key");
        let taken = root.path().join("cache/runtime");
        assert!(!kept.take(&taken));

        kept.keep(&built).unwrap();
        fs::create_dir_all(&taken).unwrap();
        fs::write(taken.join("stale"), "").unwrap();
        assert!(kept.take(&taken));
        assert!(!taken.join("stale").exists());
        let library = "lib/libhglrt.so";
        assert_eq!(fs::read_to_string(taken.join(library)).unwrap(), "library");
        assert!(!super::library::Kept::at(&store, "other").take(&taken));

        let damaged = store.join("key/runtime").join(library);
        fs::write(&damaged, "lib").unwrap();
        assert!(!kept.take(&taken));
        kept.keep(&built).unwrap();
        assert!(kept.take(&taken));
        // Another run with the same new key was first.
        kept.keep(&built).unwrap();
        assert!(kept.take(&taken));
        let names: Vec<_> = fs::read_dir(&store)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["key"]);
    }

    /// #4138: a run takes a whole library from a directory that is marked
    /// read-only, or that it may only read. It leaves a new or a damaged one
    /// as it is, and that is no error.
    #[cfg(unix)]
    #[test]
    fn a_store_that_may_only_be_read_is_used_and_not_written() {
        use std::os::unix::fs::PermissionsExt as _;

        for marked in [true, false] {
            let root = tempfile::tempdir().unwrap();
            let built = root.path().join("built");
            fs::create_dir_all(built.join("lib")).unwrap();
            fs::write(built.join("lib/libhglrt.so"), "library").unwrap();
            let store = root.path().join("store");
            let at = |key: &str| super::library::Kept::at(&store, key);
            at("whole").keep(&built).unwrap();
            at("damaged").keep(&built).unwrap();
            let damaged = store.join("damaged/runtime/lib/libhglrt.so");
            fs::write(&damaged, "lib").unwrap();

            let writable = fs::metadata(&store).unwrap().permissions();
            if marked {
                fs::write(store.join(".read-only"), "").unwrap();
            } else {
                fs::set_permissions(&store, fs::Permissions::from_mode(0o500)).unwrap();
                // Permissions do not hold for root.
                if fs::write(store.join("probe"), "").is_ok() {
                    continue;
                }
            }
            let taken = root.path().join("cache/runtime");
            let whole = at("whole").take(&taken);
            let refused = [at("damaged").take(&taken), at("new").take(&taken)];
            let kept = [at("damaged").keep(&built), at("new").keep(&built)];
            fs::set_permissions(&store, writable).unwrap();
            assert!(whole, "marked: {marked}");
            assert_eq!(refused, [false, false], "marked: {marked}");
            assert_eq!(kept, [Ok(()), Ok(())], "marked: {marked}");
            assert_eq!(fs::read_to_string(&damaged).unwrap(), "lib");
            assert!(!store.join("new").exists(), "marked: {marked}");
            let entries = fs::read_dir(&store).unwrap().count();
            assert_eq!(entries, 2 + usize::from(marked), "marked: {marked}");
        }
    }

    /// #4136: `written` are link flags as CMake writes them, and `missing`
    /// what is added for the directories they do not name.
    #[test]
    fn a_program_gets_each_run_path_that_a_kept_library_lacks_once() {
        let cases: [(&[&str], &[&str], &[&str]); 7] = [
            (
                &["-Wl,-rpath,/sdk/lib:/sdk/library", "/deps/lib/libfmt.so"],
                &["/sdk/lib", "/deps/lib", "/sdk"],
                &["/deps/lib", "/sdk"],
            ),
            // CMake quotes a path with a space after the comma, or whole.
            (
                &[r#"-Wl,-rpath,"/empty cache/lib:/sdk/lib""#],
                &["/empty cache/lib", "/sdk/lib"],
                &[],
            ),
            (
                &["'-Wl,-rpath,/empty cache/lib'"],
                &["/empty cache/lib"],
                &[],
            ),
            (
                &[r"-Wl,-rpath,/empty\ cache/lib"],
                &["/empty cache/lib"],
                &[],
            ),
            // A directory that starts as another one does.
            (
                &[r#""-Wl,-rpath,/work/lib 2/lib""#],
                &["/work/lib", "/work/lib 2/lib"],
                &["/work/lib"],
            ),
            (
                &[
                    "-Wl,-rpath -Wl,/a",
                    "-Xlinker -rpath=/b",
                    "-Wl,-O1,-rpath,/c",
                ],
                &["/a", "/b", "/c"],
                &[],
            ),
            (&[], &["/a,b", "/c d", "/a,b"], &["/a,b", "'/c d'"]),
        ];
        for (written, directories, missing) in cases {
            let mut link: Vec<String> = written.iter().map(|flag| flag.to_string()).collect();
            let directories: Vec<String> =
                directories.iter().map(|path| path.to_string()).collect();
            let added: Vec<String> = missing
                .iter()
                .map(|path| format!("-Xlinker -rpath -Xlinker {path}"))
                .collect();
            // What was added is read again as a run path.
            for _ in 0..2 {
                super::library::add_run_paths(&mut link, &directories);
                assert_eq!(link[written.len()..], added, "{written:?}");
            }
        }
    }

    #[test]
    fn the_toolchains_hash_covers_its_libraries_and_whether_it_builds_for_debugging() {
        let bundle = release(None);
        let libexec = bundle.path().join("libexec");
        let ordinary = toolchain(&libexec, Build::Optimised, false).key();
        assert_eq!(ordinary, toolchain(&libexec, Build::Optimised, false).key());
        assert_ne!(ordinary, toolchain(&libexec, Build::Debug, false).key());
        // A debug build that links the optimised libraries builds its
        // runtime library for debugging all the same.
        assert_ne!(ordinary, toolchain(&libexec, Build::Optimised, true).key());
    }

    #[test]
    fn cache_ownership_is_published_before_the_toolchain_is_ready() {
        let cache = tempfile::tempdir().unwrap();
        let directory = cache.path().join("toolchains/0123456789abcdef");
        fs::create_dir_all(&directory).unwrap();
        let _held = super::lock(&directory).unwrap();
        assert!(!super::owns_toolchain(&directory, None));

        let marker = directory.join(super::TOOLCHAIN_MARKER);
        fs::write(&marker, "a file of the user's own").unwrap();
        assert!(super::mark_toolchain(&directory).is_err());
        assert_eq!(
            fs::read_to_string(&marker).unwrap(),
            "a file of the user's own"
        );

        fs::remove_file(marker).unwrap();
        super::mark_toolchain(&directory).unwrap();
        super::mark_toolchain(&directory).unwrap();
        assert!(super::owns_toolchain(&directory, None));
        assert!(super::cached_description(&directory).is_none());
    }

    /// Republishing an equal no-PCH description repairs its entry without
    /// writing through the symlink to the saved copy.
    #[cfg(unix)]
    #[test]
    fn publishing_a_description_replaces_an_equal_symlink() {
        let root = tempfile::tempdir().unwrap();
        let mut plain = toolchain(root.path(), Build::Optimised, false);
        plain.no_pch = true;
        let key = plain.key();
        let entry = super::toolchain_directory(root.path(), &key);
        fs::create_dir_all(&entry).unwrap();
        install_fixture(&entry);
        let description = read_description(
            r#"{"family":"gcc","compiler":"g++","compile":[],"link":[],"header":null,"libraries":[]}"#,
        )
        .unwrap();
        let saved = entry.join("saved.json");
        description.save(&saved).unwrap();
        let original = fs::read(&saved).unwrap();
        let path = entry.join(super::DESCRIPTION);
        std::os::unix::fs::symlink(&saved, &path).unwrap();
        assert!(plain.prepared(root.path(), &key).is_none());

        description.save(&path).unwrap();
        assert!(fs::symlink_metadata(&path).unwrap().is_file());
        assert_eq!(fs::read(&saved).unwrap(), original);
        assert_eq!(plain.prepared(root.path(), &key), Some(description));
    }

    #[test]
    fn the_header_choice_keys_the_toolchain_and_controls_readiness() {
        for family in [Family::Gcc, Family::AppleClang] {
            let cache = tempfile::tempdir().unwrap();
            let root = cache.path();
            let mut normal = toolchain(root, Build::Optimised, false);
            normal.family = family;
            let mut plain = normal.clone();
            plain.no_pch = true;
            assert_ne!(normal.key(), plain.key());

            let key = plain.key();
            let directory = root.join("toolchains").join(&key);
            fs::create_dir_all(&directory).unwrap();
            install_fixture(&directory);
            let described = directory.join(super::DESCRIPTION);
            let mut json = serde_json::json!({
                "family": family.word(), "compiler": "c++",
                "compile": [], "link": [], "libraries": [],
            });
            // Missing data is not an intentional request to omit the header.
            fs::write(&described, json.to_string()).unwrap();
            assert!(plain.prepared(root, &key).is_none());
            json["header"] = serde_json::Value::Null;
            fs::write(&described, json.to_string()).unwrap();
            let description = plain.prepared(root, &key).unwrap();
            assert!(normal.prepared(root, &key).is_none());
            let held = super::lock(&directory).unwrap();
            let interrupt = super::Interrupt::default();
            assert_eq!(
                plain
                    .precompile(&directory, &description, &held, &interrupt)
                    .unwrap(),
                None
            );
            assert!(!directory.join("pch").exists());

            let header = directory.join("hgl_pch.h");
            json["header"] = serde_json::json!(header);
            fs::write(&described, json.to_string()).unwrap();
            fs::write(&header, "").unwrap();
            assert!(normal.prepared(root, &key).is_none());
            fs::write(header.with_extension(family.precompiled_extension()), "").unwrap();
            assert!(normal.prepared(root, &key).is_some());
            assert!(plain.prepared(root, &key).is_none());
            let optimised = directory.join("normal");
            fs::create_dir(&optimised).unwrap();
            fs::rename(&described, optimised.join(super::DESCRIPTION)).unwrap();
            assert!(normal.prepared(root, &key).is_none());
            assert!(
                normal
                    .prepared_program(root, &key, super::Optimisation::Normal)
                    .is_some()
            );
            fs::remove_file(&header).unwrap();
            assert!(
                normal
                    .prepared_program(root, &key, super::Optimisation::Normal)
                    .is_none()
            );
        }
    }

    #[cfg(unix)]
    fn executable(path: &Path, script: &str) {
        use std::os::unix::fs::PermissionsExt as _;

        crate::test_executable::publish_executable(
            path,
            script.as_bytes(),
            fs::Permissions::from_mode(0o700),
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_compilers_build_banner_is_probed_with_its_macros_and_keys_the_toolchain() {
        let bundle = release(None);
        let root = bundle.path();
        let mut toolchain = toolchain(&root.join("libexec"), Build::Optimised, false);
        toolchain.compiler = root.join("g++");
        executable(
            &toolchain.compiler,
            "#!/bin/sh\n\
             cd \"$(dirname \"$0\")\" || exit 2\n\
             [ \"$1\" = -dM ] && [ \"$2\" = -E ] && [ \"$3\" = -v ] || exit 3\n\
             echo probe >> invocations\n\
             cat defines\n\
             cat banner >&2\n",
        );
        fs::write(root.join("defines"), GCC).unwrap();
        fs::write(root.join("banner"), "gcc version 15.2.0 (Test build 1)\n").unwrap();
        let interrupt = super::Interrupt::default();
        let (family, version, banner) =
            super::probe_compiler(&toolchain.compiler, &interrupt).unwrap();
        assert_eq!(family, Family::Gcc);
        assert_eq!(version, toolchain.version);
        toolchain.banner = banner;
        let original = toolchain.key();

        let (_, same_version, same_banner) =
            super::probe_compiler(&toolchain.compiler, &interrupt).unwrap();
        assert_eq!(same_version, toolchain.version);
        assert_eq!(same_banner, toolchain.banner);
        assert_eq!(original, toolchain.key());

        fs::write(root.join("banner"), "gcc version 15.2.0 (Test build 2)\n").unwrap();
        let (_, same_version, new_banner) =
            super::probe_compiler(&toolchain.compiler, &interrupt).unwrap();
        assert_eq!(same_version, toolchain.version);
        toolchain.banner = new_banner;
        assert_ne!(original, toolchain.key());
        assert_eq!(
            fs::read_to_string(root.join("invocations")).unwrap(),
            "probe\n".repeat(3)
        );
    }

    #[test]
    fn replacing_the_compiler_driver_in_place_changes_the_toolchain_key() {
        let bundle = release(None);
        let root = bundle.path();
        let mut toolchain = toolchain(&root.join("libexec"), Build::Optimised, false);
        toolchain.compiler = root.join("g++");
        fs::write(&toolchain.compiler, "original compiler").unwrap();
        let original = toolchain.key();

        fs::write(&toolchain.compiler, "replacement compiler").unwrap();
        assert_ne!(original, toolchain.key());
    }

    #[cfg(unix)]
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
    #[test]
    fn the_selected_lld_version_changes_the_toolchain_key() {
        let bundle = release(None);
        let root = bundle.path();
        let mut toolchain = toolchain(&root.join("libexec"), Build::Optimised, false);
        let linker = root.join("ld.lld");
        executable(
            &linker,
            "#!/bin/sh\n\
             [ \"$1\" = --version ] || exit 2\n\
             cat \"$(dirname \"$0\")/version\"\n",
        );
        fs::write(root.join("version"), "LLD 21.0.0\n").unwrap();
        let interrupt = super::Interrupt::default();
        toolchain.lld = Some(super::linker_version(&linker, &interrupt));
        let original = toolchain.key();
        assert_eq!(original, toolchain.key());

        fs::write(root.join("version"), "LLD 21.0.1\n").unwrap();
        toolchain.lld = Some(super::linker_version(&linker, &interrupt));
        assert_ne!(original, toolchain.key());
    }

    #[test]
    fn replacing_a_dependency_library_in_place_changes_the_toolchain_key() {
        let bundle = release(None);
        let libexec = bundle.path().join("libexec");
        let toolchain = toolchain(&libexec, Build::Optimised, false);
        for name in ["libfmt.so.12", "libspdlogd.1.17.dylib", "libsimdjson.a"] {
            let library = toolchain.hgraph.deps.join("lib").join(name);
            fs::write(&library, "original library").unwrap();
            let original = toolchain.key();
            assert_eq!(original, toolchain.key());

            fs::write(&library, "replacement library").unwrap();
            assert_ne!(original, toolchain.key(), "{name}");
        }
    }

    #[test]
    fn dependency_headers_and_packages_key_the_local_toolchain() {
        let bundle = release(None);
        let tool = toolchain(&bundle.path().join("libexec"), Build::Optimised, false);
        for name in ["include/fmt/format.h", "lib/cmake/fmt/fmt-config.cmake"] {
            let path = tool.hgraph.deps.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "before").unwrap();
            let before = tool.key();
            fs::write(&path, "edited").unwrap();
            assert_ne!(before, tool.key(), "{name}");
        }
    }

    #[test]
    fn editing_an_sdk_header_in_place_changes_the_toolchain_key() {
        let bundle = release(None);
        let libexec = bundle.path().join("libexec");
        let toolchain = toolchain(&libexec, Build::Optimised, false);
        let headers = toolchain.hgraph.sdk.join("include/hgraph/types");
        fs::create_dir_all(&headers).unwrap();
        let header = headers.join("version.h");
        fs::write(&header, "#define SDK_VERSION 1").unwrap();
        let original = toolchain.key();
        assert_eq!(original, toolchain.key());

        fs::write(&header, "#define SDK_VERSION 2").unwrap();
        assert_ne!(original, toolchain.key());
    }

    /// #2543: the compiler can reach the linked header by name without
    /// listing any directory above the SDK.
    #[cfg(unix)]
    #[test]
    fn a_linked_sdk_header_keys_the_toolchain_under_a_search_only_parent() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};

        let bundle = release(None);
        let libexec = bundle.path().join("libexec");
        let toolchain = toolchain(&libexec, Build::Optimised, false);
        let include = toolchain.hgraph.sdk.join("include");
        fs::create_dir(&include).unwrap();
        let headers = bundle.path().join("headers");
        fs::create_dir(&headers).unwrap();
        symlink(&headers, include.join("hgraph")).unwrap();
        let header = headers.join("version.h");
        fs::write(&header, "#define SDK_VERSION 1").unwrap();
        let original = toolchain.key();

        let permissions = fs::metadata(&libexec).unwrap().permissions();
        fs::set_permissions(&libexec, fs::Permissions::from_mode(0o100)).unwrap();
        let unchanged = toolchain.key();
        fs::write(&header, "#define SDK_VERSION 2").unwrap();
        let changed = toolchain.key();
        fs::set_permissions(&libexec, permissions).unwrap();
        assert_ne!(unchanged, changed);
        assert_eq!(original, unchanged);
        assert_eq!(changed, toolchain.key());
    }

    /// #2543: a link above include reaches a file link as well as a loop
    /// back through include itself.
    #[cfg(unix)]
    #[test]
    fn a_linked_sdk_header_above_include_keys_the_toolchain() {
        let bundle = release(None);
        let toolchain = toolchain(&bundle.path().join("libexec"), Build::Optimised, false);
        let include = toolchain.hgraph.sdk.join("include");
        fs::create_dir(&include).unwrap();
        std::os::unix::fs::symlink("..", include.join("up")).unwrap();
        let header = bundle.path().join("version.h");
        std::os::unix::fs::symlink(&header, toolchain.hgraph.sdk.join("version.h")).unwrap();
        fs::write(&header, "#define SDK_VERSION 1").unwrap();
        let original = toolchain.key();
        assert_eq!(original, toolchain.key());
        fs::write(&header, "#define SDK_VERSION 2").unwrap();
        assert_ne!(original, toolchain.key());
    }

    /// #2543: the compiler can open a known file in a search-only directory.
    /// A scan that cannot enumerate that directory must not give a reuse key.
    #[cfg(unix)]
    #[test]
    fn sdk_ancestor_that_cannot_be_listed_refuses_a_key() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};

        let bundle = release(None);
        let toolchain = toolchain(&bundle.path().join("libexec"), Build::Optimised, false);
        let sdk = &toolchain.hgraph.sdk;
        let include = sdk.join("include");
        fs::create_dir(&include).unwrap();
        symlink("..", include.join("up")).unwrap();
        let header = sdk.join("version.h");
        fs::write(&header, "before").unwrap();
        let cache = bundle.path().join("cache");
        let original = toolchain.try_key(&cache).unwrap();
        let permissions = fs::metadata(sdk).unwrap().permissions();
        fs::set_permissions(sdk, fs::Permissions::from_mode(0o100)).unwrap();
        let listed = fs::read_dir(sdk).is_ok();
        let before = toolchain.try_key(&cache);
        fs::write(&header, "after").unwrap();
        let visible = fs::read_to_string(include.join("up/version.h")).unwrap();
        let after = toolchain.try_key(&cache);
        fs::set_permissions(sdk, permissions).unwrap();
        assert_eq!(visible, "after");
        if listed {
            // A privileged test runner can still list the directory.
            assert_ne!(before.unwrap(), after.unwrap());
        } else {
            for key in [before, after] {
                let error = key.unwrap_err();
                assert!(error.contains("up may hold SDK headers"), "{error}");
            }
        }
        assert_ne!(original, toolchain.try_key(&cache).unwrap());
    }

    /// #2543: a walk back through an ordinary directory stops at the
    /// active include root. Both sibling aliases still contribute paths.
    #[cfg(unix)]
    #[test]
    fn sdk_ancestor_prunes_active_directories_and_keeps_aliases() {
        use std::os::unix::fs::symlink;

        let sdk = tempfile::tempdir().unwrap();
        let include = sdk.path().join("include");
        fs::create_dir(&include).unwrap();
        fs::write(include.join("inside.h"), "inside").unwrap();
        fs::write(sdk.path().join("outside.h"), "outside").unwrap();
        for alias in ["a", "b"] {
            symlink("..", include.join(alias)).unwrap();
        }
        let visited = super::sdk_headers(&include, None).unwrap();
        let expected = ["", "a", "a/outside.h", "b", "b/outside.h", "inside.h"];
        assert_eq!(
            visited.into_keys().collect::<Vec<_>>(),
            expected.map(|name| include.join(name))
        );
    }

    /// #2543: an ancestor link sees the workspace and cache grow between
    /// the first key and the check before publishing a successful build.
    #[cfg(unix)]
    #[test]
    fn sdk_ancestor_keeps_cold_and_warm_keys_equal_across_outputs() {
        check_ancestor_outputs(false);
    }

    /// #2543: the same entries are visible via cache/toolchains and store.
    #[cfg(unix)]
    #[test]
    fn sdk_ancestor_keeps_keys_stable_with_a_linked_toolchains_directory() {
        check_ancestor_outputs(true);
    }

    #[cfg(unix)]
    fn check_ancestor_outputs(linked: bool) {
        use crate::hgraph::{Stamp, Workspace};

        let project = tempfile::tempdir().unwrap();
        let mut toolchain = toolchain(project.path(), Build::Optimised, false);
        toolchain.no_pch = true;
        let include = toolchain.hgraph.sdk.join("include");
        fs::create_dir_all(&include).unwrap();
        std::os::unix::fs::symlink("../..", include.join("up")).unwrap();
        let cache = project.path().join("cache");
        if linked {
            fs::create_dir(&cache).unwrap();
            fs::create_dir(project.path().join("store")).unwrap();
            std::os::unix::fs::symlink("../store", cache.join(super::TOOLCHAINS)).unwrap();
        }
        let out = project.path().join("build");
        let workspace = Workspace::open(
            Some(&out),
            &[],
            &cache,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        let header = out.join("version.h");
        fs::write(&header, "first").unwrap();
        let key = || toolchain.try_key(&cache).unwrap();
        let cold = key();
        assert!(toolchain.prepared(&cache, &cold).is_none());

        let entry = super::toolchain_directory(&cache, &cold);
        fs::create_dir_all(&entry).unwrap();
        let _held = super::lock(&entry).unwrap();
        super::mark_toolchain(&entry).unwrap();
        fs::write(entry.join("runtime.a"), "runtime").unwrap();
        assert_eq!(cold, key());
        if linked {
            // With a different cache, "store" has no special meaning.
            let other = project.path().join("other-cache");
            assert_ne!(cold, toolchain.try_key(&other).unwrap());
        }
        install_fixture(&entry);
        let description = read_description(
            r#"{"family":"gcc","compiler":"g++","compile":[],"link":[],"header":null,"libraries":[]}"#,
        )
        .unwrap();
        description.save(&entry.join(super::DESCRIPTION)).unwrap();
        // A prepared entry from an older build can lack the marker.
        fs::remove_file(entry.join(super::TOOLCHAIN_MARKER)).unwrap();
        assert_eq!(cold, key());

        fs::write(out.join("build.ninja"), "generated").unwrap();
        fs::create_dir(out.join("run")).unwrap();
        fs::write(out.join("run/app-demo"), "executable").unwrap();
        Stamp::record_previous_optional(&workspace, &["run/app-demo".to_string()]).unwrap();
        assert_eq!(cold, key());
        fs::write(out.join("build.ninja"), "regenerated").unwrap();
        let warm = key();
        assert_eq!(cold, warm);
        assert_eq!(toolchain.prepared(&cache, &warm), Some(description));
        fs::write(&header, "second").unwrap();
        let edited = key();
        assert_ne!(warm, edited);
        assert!(toolchain.prepared(&cache, &edited).is_none());

        if linked {
            // A lock and a key-shaped name do not establish ownership.
            let sibling = project.path().join("store/0123456789abcdef");
            fs::create_dir(&sibling).unwrap();
            let _other = super::lock(&sibling).unwrap();
            let handwritten = sibling.join("config.h");
            fs::write(&handwritten, "first").unwrap();
            let first = key();
            fs::write(&handwritten, "second").unwrap();
            assert_ne!(first, key());
        }
    }

    /// #2543: a different include root, directory or file can change relative
    /// includes or #pragma once even when the visible bytes stay the same.
    #[cfg(unix)]
    #[test]
    fn sdk_retargeting_identical_headers_changes_the_key() {
        use std::os::unix::fs::symlink;

        let bundle = release(None);
        let toolchain = toolchain(&bundle.path().join("libexec"), Build::Optimised, false);
        let include = toolchain.hgraph.sdk.join("include");
        let [one, two] = ["one", "two"].map(|name| {
            let base = bundle.path().join(name);
            let dir = base.join("inc");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("h.h"), "#pragma once\n#include \"../value.h\"").unwrap();
            fs::write(base.join("value.h"), name).unwrap();
            dir
        });
        let retarget = |link: &Path, first: &Path, second: &Path| {
            symlink(first, link).unwrap();
            let key = toolchain.key();
            fs::remove_file(link).unwrap();
            symlink(second, link).unwrap();
            assert_ne!(key, toolchain.key(), "{}", link.display());
            fs::remove_file(link).unwrap();
        };
        retarget(&include, &one, &two);
        fs::create_dir(&include).unwrap();
        retarget(&include.join("pick"), &one, &two);
        retarget(&include.join("pick.h"), &one.join("h.h"), &two.join("h.h"));
    }

    /// #2543: the dependency scan stays shallow, even for directory links.
    /// A file link at the top level still names a library to hash.
    #[cfg(unix)]
    #[test]
    fn only_direct_dependency_library_links_key_the_toolchain() {
        use std::os::unix::fs::symlink;

        let bundle = release(None);
        let toolchain = toolchain(&bundle.path().join("libexec"), Build::Optimised, false);
        let lib = toolchain.hgraph.deps.join("lib");
        let other = bundle.path().join("other");
        fs::create_dir(&other).unwrap();
        symlink(&other, lib.join("nested")).unwrap();
        let library = other.join("libfmt.a");
        let original = toolchain.key();
        fs::write(&library, "first").unwrap();
        assert_eq!(original, toolchain.key());
        symlink(&library, lib.join("libfmt.a")).unwrap();
        let linked = toolchain.key();
        assert_ne!(original, linked);
        fs::write(&library, "second").unwrap();
        assert_ne!(linked, toolchain.key());
    }

    #[test]
    fn a_dependency_prefix_lacking_a_package_is_said_to_be_incomplete() {
        let printed = "CMake Error at .../HgraphFetchDependencies.cmake:36 (message):\n  \
                       Missing spdlog; install its CMake package or enable\n  \
                       HGRAPH_FETCH_MISSING_DEPENDENCIES\n";
        assert_eq!(super::missing_package(printed), Some("spdlog"));
        assert_eq!(super::missing_package("-- Configuring done"), None);
        let said = toolchain(Path::new("libexec"), Build::Optimised, false).incomplete(format!(
            "the runtime library's configuration failed:\n{printed}"
        ));
        assert_eq!(
            said,
            format!(
                "the dependency prefix {} is incomplete: it holds no CMake package of spdlog, \
                 which hgraph's package needs",
                Path::new("libexec").join("hgraph-deps").display()
            )
        );
    }

    #[test]
    fn a_configure_takes_the_build_type_of_the_libraries_it_links() {
        let libexec = Path::new("libexec");
        assert_eq!(toolchain(libexec, Build::Debug, true).build_type(), "Debug");
        // A debug build that links the optimised libraries picks what a
        // package imports as they were built against.
        assert_eq!(
            toolchain(libexec, Build::Optimised, true).build_type(),
            "Release"
        );
        assert_eq!(
            toolchain(libexec, Build::Optimised, false).build_type(),
            "Release"
        );
    }

    #[test]
    fn runtime_checks_the_stamp_again_unless_a_mismatch_was_accepted() {
        let bundle = release(None);
        let mut tool = toolchain(&bundle.path().join("libexec"), Build::Optimised, false);
        let path = tool.hgraph.sdk.join("hgl-sdk.txt");
        let pins = format!("tag={HGRAPH_TAG}\ncommit={HGRAPH_COMMIT}\narrow=off\n");
        fs::write(&path, &pins).unwrap();
        tool.check_runtime_sdk().unwrap();
        fs::write(&path, pins.replace("off", "on")).unwrap();
        assert!(tool.check_runtime_sdk().is_err());
        fs::write(&path, pins.replace(HGRAPH_COMMIT, "other")).unwrap();
        assert!(tool.check_runtime_sdk().is_err());
        tool.hgraph.tag_mismatch = Some("allowed".into());
        tool.check_runtime_sdk().unwrap();
    }

    #[test]
    fn every_configure_finds_packages_in_the_two_prefixes_alone() {
        let libexec = Path::new("libexec");
        let directory = tempfile::tempdir().unwrap();
        for (build, debug) in [
            (Build::Debug, true),
            (Build::Optimised, true),
            (Build::Optimised, false),
        ] {
            let flags = toolchain(libexec, build, debug)
                .configure_flags(directory.path())
                .unwrap();
            assert!(
                CONFINED
                    .iter()
                    .all(|flag| flags.iter().any(|given| given == flag)),
                "{flags:?}"
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
    #[test]
    fn cmake_ninja_launcher_passes_a_copy_of_stdin_to_jobs() {
        use std::os::unix::fs::PermissionsExt as _;
        use std::process::{Command, Stdio};

        let directory = tempfile::tempdir().unwrap();
        let ninja = directory.path().join("fake ninja");
        fs::write(
            &ninja,
            "#!/bin/sh\nexec </dev/null\nread -r line <&3\ntest \"$line\" = lock\n",
        )
        .unwrap();
        fs::set_permissions(&ninja, fs::Permissions::from_mode(0o700)).unwrap();
        let inherited = directory.path().join("lock");
        fs::write(&inherited, "lock\n").unwrap();
        let launcher = super::cmake_ninja(&ninja, directory.path()).unwrap();
        assert!(
            Command::new(launcher)
                .stdin(Stdio::from(fs::File::open(inherited).unwrap()))
                .status()
                .unwrap()
                .success()
        );
    }

    #[test]
    fn cmake_runs_with_none_of_its_own_variables_of_the_environment() {
        let held = tempfile::tempfile().unwrap();
        let command = cmake_command(Path::new("cmake"), &held).unwrap();
        let removed: Vec<String> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        // Windows knows a variable's name whatever its case, and keeps
        // one spelling of `spdlog_ROOT` and `SPDLOG_ROOT`.
        let same = |name: &str, variable: &str| {
            if cfg!(windows) {
                name.eq_ignore_ascii_case(variable)
            } else {
                name == variable
            }
        };
        for variable in [
            "CMAKE_TOOLCHAIN_FILE",
            "CMAKE_PREFIX_PATH",
            "CMAKE_GENERATOR",
            "CMAKE_BUILD_TYPE",
            "DESTDIR",
            "fmt_DIR",
            "spdlog_ROOT",
            "SPDLOG_ROOT",
            "hgraph_DIR",
        ] {
            assert!(
                removed.iter().any(|name| same(name, variable)),
                "{variable}: {removed:?}"
            );
        }
        assert!(
            !removed
                .iter()
                .any(|name| same(name, "PATH") || same(name, "SDKROOT"))
        );
    }

    /// Some of what GCC 15.2 defines, as `-dM -E` prints it.
    const GCC: &str = "#define __cplusplus 201703L\n#define __GNUC__ 15\n\
                       #define __GNUC_MINOR__ 2\n#define __GNUC_PATCHLEVEL__ 0\n";

    /// Some of what Apple clang 21 defines: `__GNUC__` too.
    const APPLE_CLANG: &str = "#define __GNUC__ 4\n#define __GNUC_MINOR__ 2\n\
                               #define __GNUC_PATCHLEVEL__ 1\n#define __apple_build_version__ 21000401\n\
                               #define __clang__ 1\n#define __clang_major__ 21\n\
                               #define __clang_minor__ 0\n#define __clang_patchlevel__ 0\n";

    /// Some of what an upstream clang defines: no Apple build.
    const CLANG: &str = "#define __GNUC__ 4\n#define __GNUC_MINOR__ 2\n\
                         #define __GNUC_PATCHLEVEL__ 1\n#define __clang__ 1\n\
                         #define __clang_major__ 20\n#define __clang_minor__ 1\n\
                         #define __clang_patchlevel__ 8\n";

    #[test]
    fn a_description_that_is_not_whole_is_none() {
        assert_eq!(read_description("{}"), None);
        assert_eq!(read_description("not json"), None);
    }

    #[test]
    fn a_compiler_is_known_by_the_macros_it_defines() {
        assert_eq!(
            Family::identify(GCC),
            Some((Family::Gcc, "15.2.0".to_string()))
        );
        assert_eq!(
            Family::identify(APPLE_CLANG),
            Some((Family::AppleClang, "21.0.0 (21000401)".to_string()))
        );
        assert_eq!(Family::identify(CLANG), None);
        assert_eq!(Family::identify(""), None);
    }

    #[test]
    fn a_family_is_written_and_read_by_its_word() {
        for family in [Family::Gcc, Family::AppleClang] {
            assert_eq!(Family::from_word(family.word()), Some(family));
        }
        assert_eq!(Family::from_word("msvc"), None);
    }
}
