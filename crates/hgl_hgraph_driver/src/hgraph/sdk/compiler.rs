//! The C++ compiler and the linker: the family of the platform with its
//! flags ([`Family`]), and the program found for it ([`compiler`]).

use std::path::{Path, PathBuf};

use hgl_driver::target::Optimisation;

use crate::hgraph::build::{Interrupt, native_tool_command};

/// The compiler flag for a generated program's optimisation level.
pub(super) fn optimisation_flag(level: Optimisation) -> String {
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
pub(in crate::hgraph) enum Family {
    /// GCC, with its libstdc++: the compiler on Linux.
    Gcc,
    /// Apple clang, with the system's libc++: the compiler on macOS.
    AppleClang,
}

impl Family {
    /// The family of the platform `hgl` was built for.
    pub(super) fn of_platform() -> Family {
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
    pub(super) fn word(self) -> &'static str {
        match self {
            Family::Gcc => "gcc",
            Family::AppleClang => "apple-clang",
        }
    }

    /// The family a description's JSON names by [`Family::word`].
    pub(super) fn from_word(word: &str) -> Option<Family> {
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
    pub(super) fn environment(self) -> &'static [&'static str] {
        match self {
            Family::Gcc => &[],
            Family::AppleClang => &["MACOSX_DEPLOYMENT_TARGET", "SDKROOT"],
        }
    }

    /// True where the family links with `ld.lld` when it is on the
    /// `PATH`: GCC, whose own `ld` is slower. Apple's linker is the one
    /// macOS builds with, and as fast.
    pub(super) fn links_with_lld(self) -> bool {
        self == Family::Gcc
    }

    /// Let the linker discard unused definitions even within one module
    /// object (#3789). Mach-O already has symbol-level subdivisions.
    /// RUN-1: the debugger needs addresses even for unwired functions.
    pub(super) fn section_flags(self, debug: bool) -> &'static [&'static str] {
        match self {
            Family::Gcc if !debug => &["-ffunction-sections", "-fdata-sections"],
            Family::Gcc | Family::AppleClang => &[],
        }
    }

    /// The flags a link takes beyond those CMake describes.
    pub(super) fn link_flags(self, lld: bool, debug: bool) -> Vec<String> {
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
    pub(in crate::hgraph) fn precompiled_extension(self) -> &'static str {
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
    pub(super) fn library_variable(self) -> Option<&'static str> {
        match self {
            Family::Gcc => Some("LD_LIBRARY_PATH"),
            Family::AppleClang => None,
        }
    }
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
pub(super) fn linker_version(linker: &Path, interrupt: &Interrupt) -> String {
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
pub(super) fn compiler(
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::super::choice::Build;
    use super::super::fixtures::{release, toolchain};
    use super::Family;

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
