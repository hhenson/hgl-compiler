//! Finding hgraph's SDK and its dependency prefix: the libraries that the
//! environment names, those of the `hgl-debug` package, or the release's
//! own ([`choose`]).

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use hgl_stamp_and_path::Stamp;
use serde_json::Value;

use super::identity::{HGRAPH_COMMIT, HGRAPH_TAG, allows_tag_mismatch, check_sdk_tag};
use super::package;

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
pub(super) const DEBUG_HOLDS: [&str; 3] = [
    "hgraph-sdk/lib/cmake/hgraph/hgraphConfig.cmake",
    "hgraph-deps/include",
    "hgraph-deps/lib",
];

/// Which build of hgraph's SDK and of its dependencies a toolchain links.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::hgraph) enum Build {
    /// The build a release ships: optimised, with no debug information.
    Optimised,
    /// The build for debugging: no optimisation, debug information.
    Debug,
}

impl Build {
    /// The build's word, as a message and a description's JSON say it.
    pub(in crate::hgraph) fn word(self) -> &'static str {
        match self {
            Build::Optimised => "optimised",
            Build::Debug => "debug",
        }
    }
}

/// hgraph's SDK and its dependency prefix, as [`choose`] chose them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::hgraph) struct Hgraph {
    /// Which build they are.
    pub(in crate::hgraph) build: Build,
    /// The SDK's install prefix.
    pub(in crate::hgraph) sdk: PathBuf,
    /// The dependency prefix.
    pub(in crate::hgraph) deps: PathBuf,
    /// Source root supplied by the selected debug package, if present.
    pub(in crate::hgraph) debug_sources: Option<PathBuf>,
    /// Where they were found and, for a debug build that links the
    /// optimised ones, why: what `hgl` prints of a debug build.
    pub(in crate::hgraph) found: String,
    /// One-line notice when
    /// [`ALLOW_TAG_MISMATCH`](super::identity::ALLOW_TAG_MISMATCH) allowed an
    /// SDK whose `hgl-sdk.txt` tag is missing or differs from [`HGRAPH_TAG`].
    pub(in crate::hgraph) tag_mismatch: Option<String>,
}

impl Hgraph {
    /// What `hgl` prints of the libraries a debug build links.
    pub(in crate::hgraph) fn said(&self) -> String {
        format!(
            "a debug build, with hgraph's {} libraries {}",
            self.build.word(),
            self.found
        )
    }

    /// The libraries, as a debug build's JSON description gives them.
    pub(in crate::hgraph) fn json(&self) -> Value {
        serde_json::json!({
            "libraries": self.build.word(),
            "sdk": self.sdk.display().to_string(),
            "dependencies": self.deps.display().to_string(),
        })
    }
}

/// What [`SDK`] names, as a message says it.
const WHAT_SDK: &str =
    "the install prefix of hgraph's C++ SDK, the directory that holds `lib/cmake/hgraph`";

/// What [`DEPS`] names, as a message says it.
const WHAT_DEPS: &str = "the prefix of the libraries hgraph's C++ SDK was built against, which holds `include` and `lib`";

/// What [`DEBUG`] names, as a message says it.
const WHAT_DEBUG: &str = "the directory of hgraph's libraries built for debugging, which holds the SDK in `hgraph-sdk` and its dependencies in `hgraph-deps`";

/// The variables of the environment, read by name: what [`choose`]
/// reads them through, so that a test can give its own.
pub(super) type Variables<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// The directory a release unpacks to, which the resolved executable is
/// in as `bin/hgl`; `None` where the executable cannot be resolved.
fn bundle() -> Option<PathBuf> {
    let executable = fs::canonicalize(std::env::current_exe().ok()?).ok()?;
    Some(executable.parent()?.parent()?.to_path_buf())
}

/// [`choose`] with this process's environment and the release this
/// executable is in.
pub(in crate::hgraph) fn chosen(debug: bool) -> Result<Hgraph, String> {
    choose(debug, &|name| std::env::var_os(name), bundle().as_deref())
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
/// in its `hgl-sdk.txt`, unless
/// [`ALLOW_TAG_MISMATCH`](super::identity::ALLOW_TAG_MISMATCH) is set.
///
/// Both forms of debug package must name this hgl version in their version
/// stamp. A version problem uses the optimised libraries, with its reason.
pub(super) fn choose(
    debug: bool,
    variables: Variables,
    bundle: Option<&Path>,
) -> Result<Hgraph, String> {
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::super::fixtures::{SUFFIX, chosen_with, lay_out_debug, real, release};
    use super::super::identity::{HGRAPH_COMMIT, HGRAPH_TAG};
    use super::Build;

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
}
