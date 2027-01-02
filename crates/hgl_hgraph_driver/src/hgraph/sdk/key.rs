//! The name of a toolchain's directory in the cache: a hash of everything
//! that what is made there depends on ([`Toolchain::try_key`]).

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use walkdir::WalkDir;

use super::entry::toolchains_root;
use super::library;
use super::toolchain::Toolchain;
use crate::hgraph::providers::sdk_headers;
use crate::hgraph::stamp::file_digest;

/// A version of what is made for a toolchain: raised when what this
/// driver makes changes, so that what an older `hgl` made is not used.
const FORMAT: u32 = 10;

impl Toolchain {
    /// The name of the directory what is made for this toolchain is
    /// kept in: a hash of all it depends on. The hash is the standard
    /// library's, which may change with Rust's release: a cache made by
    /// an `hgl` built with another is then made again.
    /// Refuse a partial scan before reuse and when checking a finished build.
    pub(in crate::hgraph) fn try_key(&self, cache: &Path) -> Result<String, String> {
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
        let root = toolchains_root(cache)?;
        sdk_headers(&self.hgraph.sdk.join("include"), root.clone())?.hash(&mut hash);
        let mut headers = blake3::Hasher::new();
        library::dependency_headers(&mut headers, &self.hgraph.deps, root.as_deref())?;
        headers.finalize().as_bytes().hash(&mut hash);
        hash_dependency_libraries(&self.hgraph.deps.join("lib"), &mut hash);
        runtime.hash(&mut hash);
        Ok(format!("{:016x}", hash.finish()))
    }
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
pub(super) fn dependency_library(path: &Path) -> bool {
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::super::choice::Build;
    use super::super::description::{DESCRIPTION, read_description};
    use super::super::entry::{TOOLCHAIN_MARKER, TOOLCHAINS, mark_toolchain, toolchain_directory};
    use super::super::fixtures::{install_fixture, release, toolchain};
    use super::sdk_headers;
    use crate::hgraph::build::lock;

    #[test]
    fn an_edited_runtime_misses_the_shared_installation() {
        let cache = tempfile::tempdir().unwrap();
        let root = cache.path();
        let mut tool = toolchain(root, Build::Optimised, false);
        tool.no_pch = true;
        let key = tool.try_key(root).unwrap();
        let mut files = hgl_hgraph::runtime::FILES.to_vec();
        assert_eq!(key, tool.key_with_runtime(root, &files).unwrap());
        let directory = toolchain_directory(root, &key);
        install_fixture(&directory);
        let description = read_description(
            r#"{"family":"gcc","compiler":"g++","compile":[],"link":[],"header":null,"libraries":[]}"#,
        )
        .unwrap();
        description.save(&directory.join(DESCRIPTION)).unwrap();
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
        let visited = sdk_headers(&include, None).unwrap();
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
        check_ancestor_outputs(false, false);
    }

    /// #2543: the same entries are visible via cache/toolchains and store.
    #[cfg(unix)]
    #[test]
    fn sdk_ancestor_keeps_keys_stable_with_a_linked_toolchains_directory() {
        check_ancestor_outputs(true, false);
    }

    #[cfg(unix)]
    #[test]
    fn dependency_ancestor_skips_the_linked_toolchain_store() {
        check_ancestor_outputs(true, true);
    }

    #[cfg(unix)]
    fn check_ancestor_outputs(linked: bool, dependency: bool) {
        use crate::hgraph::{Stamp, Workspace};

        let project = tempfile::tempdir().unwrap();
        let mut toolchain = toolchain(project.path(), Build::Optimised, false);
        toolchain.no_pch = true;
        let (include, ancestor, up) = if dependency {
            (
                toolchain.hgraph.deps.join("include"),
                toolchain.hgraph.deps.as_path(),
                "..",
            )
        } else {
            (
                toolchain.hgraph.sdk.join("include"),
                project.path(),
                "../..",
            )
        };
        fs::create_dir_all(&include).unwrap();
        std::os::unix::fs::symlink(up, include.join("up")).unwrap();
        let cache = project.path().join("cache");
        let store = ancestor.join("store");
        if linked {
            fs::create_dir(&cache).unwrap();
            fs::create_dir(&store).unwrap();
            std::os::unix::fs::symlink(&store, cache.join(TOOLCHAINS)).unwrap();
        }
        let out = ancestor.join("build");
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

        let entry = toolchain_directory(&cache, &cold);
        fs::create_dir_all(&entry).unwrap();
        let _held = lock(&entry).unwrap();
        mark_toolchain(&entry).unwrap();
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
        description.save(&entry.join(DESCRIPTION)).unwrap();
        // A prepared entry from an older build can lack the marker.
        fs::remove_file(entry.join(TOOLCHAIN_MARKER)).unwrap();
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
            let sibling = store.join("0123456789abcdef");
            fs::create_dir(&sibling).unwrap();
            let _other = lock(&sibling).unwrap();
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
}
