//! Clean a locked program workspace, including outputs left by older compilers.
//! Generated C++ sources are identified by their header, while compiled objects,
//! executables and optional files require a matching digest in the workspace stamps.
//! The build directory can also contain user files or the other build profile.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use super::build::{
    COMPILE_COMMANDS, LOCK, MANIFEST, MANIFEST_HEADERS, NINJA_FILES, SourceIndex, Workspace,
};
use super::stamp::{PreviousBuild, STAMP_FILES};

/// The caller holds the workspace lock until the replacement build completes.
pub(super) fn workspace(
    workspace: &Workspace,
    previous: Option<&PreviousBuild>,
) -> Result<(), String> {
    let failed = |error| format!("cannot clean {}: {error}", workspace.directory.display());
    // #3476: validate the outer inventory before deleting anything from
    // the other one. A source may alias an output in either directory.
    let paths = removals(&workspace.directory, previous, &workspace.inputs).map_err(failed)?;
    for tests in [false, true] {
        if let Some(other) = workspace.other(tests, false)? {
            let failed = |error| format!("cannot clean {}: {error}", other.directory.display());
            let inventory = PreviousBuild::read_checked(&other.directory).map_err(failed)?;
            let paths =
                removals(&other.directory, inventory.as_ref(), &other.inputs).map_err(failed)?;
            // Keep only the ownership header. Empty output directories and
            // edited files may survive a clean, and a lock alone proves nothing.
            let manifest = other.manifest();
            if let Some((last, products)) = paths.split_last()
                && last == &manifest
            {
                remove_files(products).map_err(failed)?;
                other.empty_manifest()?;
            } else {
                remove_files(&paths).map_err(failed)?;
            }
        }
    }
    workspace.inputs.validate()?;
    remove_files(&paths).map_err(failed)
}

fn has_header(path: &Path, header: &str) -> io::Result<bool> {
    has_any_header(path, &[header])
}

/// True where the file's first line is exactly one of `headers`.
fn has_any_header(path: &Path, headers: &[&str]) -> io::Result<bool> {
    let longest = headers.iter().map(|header| header.len()).max().unwrap_or(0);
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take((longest + 1) as u64)
        .read_to_end(&mut bytes)?;
    let first_line = bytes.split(|byte| *byte == b'\n').next().unwrap_or(&[]);
    let whole_line = bytes.len() > first_line.len();
    Ok(whole_line && headers.iter().any(|header| first_line == header.as_bytes()))
}

fn is_canonical_index(text: &str) -> bool {
    text == "0"
        || (!text.is_empty()
            && !text.starts_with('0')
            && text.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The part of `name` after the driver's object stem prefix in `dir`, if any.
fn object_stem<'a>(dir: &str, name: &'a str) -> Option<&'a str> {
    match dir {
        "obj/modules" => ["mod-", "test-mod-", "prov-", "check-"]
            .iter()
            .find_map(|prefix| name.strip_prefix(prefix)),
        "obj/tests" => name.strip_prefix("test-"),
        "obj/applications" => name.strip_prefix("app-"),
        _ => None,
    }
}

fn is_recorded_product_name(dir: &str, name: &str) -> bool {
    match dir {
        "modules" => {
            name != "mod-core.pch.h" && name.starts_with(super::build::CORE_PRODUCT_PREFIX)
        }
        // Objects (`.o`) and any compiler side products (`-fdump-*`, `.dwo`,
        // `.gcno`, etc.) recorded in the workspace stamps; clean() still
        // requires an exact digest match in the stamps before deleting.
        "obj/modules" | "obj/tests" | "obj/applications" => {
            object_stem(dir, name).is_some_and(|rest| {
                rest.split_once('.')
                    .is_some_and(|(stem, ext)| !stem.is_empty() && !ext.is_empty())
            })
        }
        "bin" => name.starts_with("test-") && name.ends_with(std::env::consts::EXE_SUFFIX),
        "run" => name.starts_with("app-") && name.ends_with(std::env::consts::EXE_SUFFIX),
        "results" => {
            name.strip_suffix(".txt")
                .and_then(|s| s.rsplit_once('.'))
                .is_some_and(|(stem, position)| {
                    stem.starts_with("test-") && is_canonical_index(position)
                })
                || (name.starts_with("app-") && name.ends_with(".run.txt"))
        }
        "debug-sources" | "debug-sources/native" => name.ends_with(".hgl.source"),
        _ => false,
    }
}

/// Whether `name`, in the workspace's directory `dir`, is one of a
/// generated C++ source or of a provider's `.inputs`.
fn is_generated_source_name(dir: &str, name: &str) -> bool {
    match dir {
        "applications" => name.starts_with("app-") && name.ends_with(".cpp"),
        "tests" => name.starts_with("test-") && name.ends_with(".cpp"),
        "modules" => {
            (name.starts_with("mod-") && (name.ends_with(".h") || name.ends_with(".cpp")))
                || (name.starts_with("test-mod-") && name.ends_with(".cpp"))
                || (name.starts_with("test-leaves-") && name.ends_with(".h"))
                || (name.starts_with("type-") && name.ends_with(".h"))
                || (name.starts_with("prov-") && name.ends_with(".inputs"))
                || (name.starts_with("check-") && name.ends_with(".cpp"))
        }
        _ => false,
    }
}

/// Identifies a generated source or provider digest by both its name and
/// the header the compiler writes. A link with a generated name is kept.
fn owns_generated_source(path: &Path, dir: &str, name: &str) -> io::Result<bool> {
    Ok(is_generated_source_name(dir, name)
        && fs::symlink_metadata(path)?.is_file()
        && has_header(path, hgl_hgraph::GENERATED_HEADER)?)
}

/// Whether `real`, at `relative` within a locked workspace, is output
/// that a provider's input scan should skip. Generated sources and provider
/// digests require the same ownership evidence as cleanup.
///
/// Compiled, linked and recorded optional files require a matching stamp digest.
pub(super) fn is_output(real: &Path, relative: &Path, recorded: impl FnOnce(&str) -> bool) -> bool {
    let Some(parts): Option<Vec<&str>> = relative.iter().map(|part| part.to_str()).collect() else {
        return false;
    };
    let Some((&name, directories)) = parts.split_last() else {
        return false;
    };
    let dir = directories.join("/");
    let dir = dir.as_str();
    match dir {
        "" => {
            // `results.txt` is a debugger's, `build.ninja` Ninja's manifest.
            [LOCK, MANIFEST, COMPILE_COMMANDS, "results.txt"].contains(&name)
                || STAMP_FILES.contains(&name)
                || NINJA_FILES.contains(&name)
        }
        "debug-results" => name.ends_with(".txt"),
        _ => {
            // If ownership cannot be read, the scan handles the path as an input.
            (is_recorded_product_name(dir, name) && recorded(&parts.join("/")))
                || owns_generated_source(real, dir, name).unwrap_or(false)
        }
    }
}

fn remove_files(paths: &[PathBuf]) -> io::Result<()> {
    for path in paths {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                return Err(io::Error::new(e.kind(), format!("{}: {e}", path.display())));
            }
            _ => {}
        }
    }
    Ok(())
}

/// A foreign manifest always wins over a stamp. Without a manifest,
/// require a recognized stamp before treating a directory as ours.
pub(super) fn owns_workspace(
    root: &Path,
    stamped: impl FnOnce() -> io::Result<bool>,
) -> io::Result<bool> {
    let manifest = root.join(MANIFEST);
    match fs::symlink_metadata(&manifest) {
        Ok(info) if info.is_file() && has_any_header(&manifest, &MANIFEST_HEADERS)? => Ok(true),
        Ok(_) => Err(io::Error::other("build.ninja is not an HGL build manifest")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => stamped(),
        Err(e) => Err(e),
    }
}

fn removals(
    root: &Path,
    previous: Option<&PreviousBuild>,
    inputs: &SourceIndex,
) -> io::Result<Vec<PathBuf>> {
    // Check every output directory before inspecting children. Never follow a
    // directory link into a source tree, a shared native cache or another build.
    for dir in [
        "",
        "modules",
        "tests",
        "applications",
        "obj",
        "obj/modules",
        "obj/tests",
        "obj/applications",
        "run",
        "bin",
        "results",
        "debug-results",
        "debug-sources",
        "debug-sources/native",
    ] {
        let path = if dir.is_empty() {
            root.to_owned()
        } else {
            root.join(dir)
        };
        match fs::symlink_metadata(&path) {
            Ok(metadata) if !metadata.is_dir() => {
                return Err(io::Error::other(format!(
                    "{} is not a build directory",
                    path.display()
                )));
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    let owned = owns_workspace(root, || Ok(previous.is_some()))?;
    // A failed first build may leave its directory empty. A foreign workspace
    // with colliding files must never be adopted by a clean.
    if !owned {
        for name in STAMP_FILES
            .into_iter()
            .chain(NINJA_FILES)
            .chain(std::iter::once(COMPILE_COMMANDS))
        {
            let path = root.join(name);
            match fs::symlink_metadata(&path) {
                Ok(_) => {
                    return Err(io::Error::other(format!(
                        "{} has no HGL build manifest",
                        path.display()
                    )));
                }
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
    }

    // Phase 1: compiled objects, executables and optional workspace files whose
    // ownership is proven by an exact digest in the workspace stamps. Remove
    // these before touching stamps so a partial failure never orphans them.
    let mut recorded_products = Vec::new();
    if owned && let Some(previous) = previous {
        for dir in [
            "modules",
            "obj/modules",
            "obj/tests",
            "obj/applications",
            "bin",
            "run",
            "results",
            "debug-sources",
            "debug-sources/native",
        ] {
            let entries = match fs::read_dir(root.join(dir)) {
                Ok(entries) => entries,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            for entry in entries {
                let entry = entry?;
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                if is_recorded_product_name(dir, name)
                    && entry.file_type()?.is_file()
                    && previous.check_artifact(root, &format!("{dir}/{name}"))?
                {
                    recorded_products.push(entry.path());
                }
            }
        }
        if previous.check_artifact(root, COMPILE_COMMANDS)? {
            recorded_products.push(root.join(COMPILE_COMMANDS));
        }
    }

    // Phase 2: generated C++ sources identified by their compiler header, and
    // Ninja's workspace logs once all recorded products are removed.
    let mut generated_sources = Vec::new();
    for dir in ["modules", "tests", "applications"] {
        let entries = match fs::read_dir(root.join(dir)) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let path = entry.path();
            if owns_generated_source(&path, dir, name)? {
                generated_sources.push(path);
            }
        }
    }
    if owned {
        generated_sources.extend(NINJA_FILES.into_iter().map(|p| root.join(p)));
    }

    // Phase 3: ownership and provenance markers are removed last, only after
    // every product and generated source they vouch for has been dealt with.
    let mut markers = Vec::new();
    if owned {
        markers.extend(STAMP_FILES.into_iter().map(|p| root.join(p)));
        markers.push(root.join(MANIFEST));
    }

    inputs.validate().map_err(io::Error::other)?;
    recorded_products.extend(generated_sources);
    recorded_products.extend(markers);
    for path in &recorded_products {
        match fs::symlink_metadata(path) {
            Ok(info) if info.is_dir() => {
                return Err(io::Error::other(format!(
                    "expected a file at {}",
                    path.display()
                )));
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        // Check the entire removal list before deleting even the first
        // verified product. Ninja logs can also be source files (#3476).
        inputs
            .check(path, "clean output")
            .map_err(io::Error::other)?;
    }
    Ok(recorded_products)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(root: &Path, previous: Option<&PreviousBuild>) -> io::Result<()> {
        remove_files(&removals(root, previous, &SourceIndex::default())?)
    }

    fn write_manifest(root: &Path) {
        fs::write(root.join(MANIFEST), format!("{}\n", MANIFEST_HEADERS[0])).unwrap();
    }

    fn write_generated_cpp(root: &Path, relative: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            format!(
                "{}\nint main() {{ return 0; }}\n",
                hgl_hgraph::GENERATED_HEADER
            ),
        )
        .unwrap();
    }

    /// A workspace last built before the target was renamed from `cpp`
    /// (#1262) starts its manifest with the old line: a clean still owns it,
    /// and still refuses a manifest with any other first line.
    #[test]
    fn cleans_a_workspace_whose_manifest_predates_the_rename() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        fs::write(
            root.join(MANIFEST),
            "# Written by hgl: the build of a program written by the cpp target.\nrule cxx\n",
        )
        .unwrap();
        fs::write(root.join(".ninja_log"), "log").unwrap();
        fs::write(root.join(".hgl-built.json"), "{}").unwrap();
        write_generated_cpp(root, "modules/mod-demo.cpp");
        clean(root, None).unwrap();
        assert!(!root.join(".ninja_log").exists());
        assert!(!root.join(".hgl-built.json").exists());
        assert!(!root.join("modules/mod-demo.cpp").exists());

        fs::write(
            root.join(MANIFEST),
            "# Written by hgl: the build of a program written by the other target.\n",
        )
        .unwrap();
        let refused = clean(root, None).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "build.ninja is not an HGL build manifest"
        );
    }

    /// What a build writes for a provider goes with the rest (#2354). A
    /// file of such a name that `hgl` did not write is kept.
    #[test]
    fn cleans_the_files_of_a_provider() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        write_manifest(root);
        let written = ["prov-demo.inputs", "check-demo.cpp"];
        for name in written {
            write_generated_cpp(root, &format!("modules/{name}"));
        }
        fs::write(root.join("modules/check-mine.cpp"), "int mine;\n").unwrap();
        clean(root, None).unwrap();
        for name in written {
            assert!(!root.join("modules").join(name).exists(), "{name}");
        }
        assert!(root.join("modules/check-mine.cpp").exists());
        for name in ["prov-demo.o", "check-demo.o"] {
            assert!(is_recorded_product_name("obj/modules", name), "{name}");
        }
    }

    #[test]
    fn clean_refuses_a_foreign_compilation_database() {
        let workspace = tempfile::tempdir().unwrap();
        let file = workspace.path().join(COMPILE_COMMANDS);
        fs::write(&file, "keep").unwrap();
        assert!(clean(workspace.path(), None).is_err());
        assert_eq!(fs::read_to_string(file).unwrap(), "keep");
    }

    fn check_debug_copies(
        workspace: &Workspace,
        stamp_file: &str,
        key: &str,
        original: &str,
        edited: &str,
    ) {
        let root = &workspace.directory;
        let copies = root.join("debug-sources");
        fs::create_dir(&copies).unwrap();
        fs::write(copies.join("core.hgl.source"), original).unwrap();
        fs::write(copies.join("calendar.hgl.source"), edited).unwrap();
        fs::write(copies.join("notes.hgl.source"), original).unwrap();
        let digest = blake3::hash(original.as_bytes()).to_hex().to_string();
        let stamp = serde_json::json!({
            "version": 2, "key": key, "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [
                {"path":"debug-sources/core.hgl.source", "digest": digest},
                {"path":"debug-sources/calendar.hgl.source", "digest": digest}
            ]
        });
        fs::write(root.join(stamp_file), stamp.to_string()).unwrap();
        let previous = PreviousBuild::read(workspace).unwrap();
        clean(root, Some(&previous)).unwrap();
        assert!(!copies.join("core.hgl.source").exists());
        assert_eq!(
            fs::read_to_string(copies.join("calendar.hgl.source")).unwrap(),
            edited
        );
        assert_eq!(
            fs::read_to_string(copies.join("notes.hgl.source")).unwrap(),
            original
        );
    }

    /// 0.2.9's v2 stamp records the exact bytes of debug copies. Preserve
    /// handwritten neighbours and copies the user has edited since the build.
    #[test]
    fn cleans_only_matching_debug_copies_from_a_v2_workspace() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        check_debug_copies(
            &workspace,
            ".hgl-built.json",
            "old",
            "original",
            "user edit",
        );
    }

    /// A generated source name alone must never establish ownership of its
    /// object or executable in either an emit-only directory or an owned
    /// workspace whose stamps omit or do not match that artifact.
    #[test]
    fn preserves_unrecorded_objects_and_executables_in_emit_and_unrelated_workspaces() {
        let app_exec = format!("run/app-audit-runit{}", std::env::consts::EXE_SUFFIX);
        let test_exec = format!("bin/test-demo-stamped{}", std::env::consts::EXE_SUFFIX);

        // Emit-only directory: no manifest or stamp.
        let emitted = tempfile::tempdir().unwrap();
        let root = emitted.path();
        write_generated_cpp(root, "applications/app-audit-runit.cpp");
        fs::create_dir_all(root.join("run")).unwrap();
        fs::create_dir_all(root.join("obj/applications")).unwrap();
        fs::write(root.join(&app_exec), "#!/bin/sh\necho keep\n").unwrap();
        fs::write(
            root.join("obj/applications/app-audit-runit.o"),
            "foreign obj",
        )
        .unwrap();
        clean(root, None).unwrap();
        assert!(!root.join("applications/app-audit-runit.cpp").exists());
        assert_eq!(
            fs::read_to_string(root.join(&app_exec)).unwrap(),
            "#!/bin/sh\necho keep\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("obj/applications/app-audit-runit.o")).unwrap(),
            "foreign obj"
        );

        // Owned workspace built for another program (stamps omit app-audit-runit
        // and test-demo-stamped, while recording mod-other.o and a replaced launcher).
        let owned = tempfile::tempdir().unwrap();
        let root = owned.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        write_manifest(root);
        write_generated_cpp(root, "modules/mod-other.cpp");
        write_generated_cpp(root, "applications/app-audit-runit.cpp");
        write_generated_cpp(root, "tests/test-demo-stamped.cpp");
        fs::create_dir_all(root.join("obj/modules")).unwrap();
        fs::create_dir_all(root.join("obj/applications")).unwrap();
        fs::create_dir_all(root.join("run")).unwrap();
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(root.join("obj/modules/mod-other.o"), "built obj").unwrap();
        fs::write(
            root.join("obj/applications/app-audit-runit.o"),
            "handwritten obj",
        )
        .unwrap();
        fs::write(root.join(&app_exec), "#!/bin/sh\necho launcher\n").unwrap();
        fs::write(root.join(&test_exec), "replaced binary").unwrap();
        let stamp = serde_json::json!({
            "version": 2, "key": "other", "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [
                {"path": "obj/modules/mod-other.o", "digest": blake3::hash(b"built obj").to_hex().to_string()},
                {"path": test_exec, "digest": blake3::hash(b"original binary").to_hex().to_string()}
            ]
        });
        fs::write(root.join(".hgl-built.json"), stamp.to_string()).unwrap();
        let previous = PreviousBuild::read(&workspace).unwrap();
        clean(root, Some(&previous)).unwrap();
        assert!(!root.join("obj/modules/mod-other.o").exists());
        assert_eq!(
            fs::read_to_string(root.join("obj/applications/app-audit-runit.o")).unwrap(),
            "handwritten obj"
        );
        assert_eq!(
            fs::read_to_string(root.join(&app_exec)).unwrap(),
            "#!/bin/sh\necho launcher\n"
        );
        assert_eq!(
            fs::read_to_string(root.join(&test_exec)).unwrap(),
            "replaced binary"
        );
    }

    /// A 0.2.9 debug build followed by an ordinary release build retains the
    /// debug copy digests in `.hgl-previous-build.json`. Unstamped legacy
    /// debug copies are preserved even when their bytes match bundled Core.
    #[test]
    fn cleans_recorded_previous_debug_copies_and_preserves_unstamped_legacy_copies() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        write_manifest(root);
        let release_stamp = serde_json::json!({
            "version": 2, "key": "release", "program": {"units": [], "applications": [], "tests": null},
            "artifacts": []
        });
        fs::write(root.join(".hgl-built.json"), release_stamp.to_string()).unwrap();
        check_debug_copies(
            &workspace,
            ".hgl-previous-build.json",
            "debug",
            "prior core",
            "edited calendar",
        );

        // Unstamped legacy debug copy: even exact bundled Core bytes are
        // preserved when no workspace stamp vouches for them.
        let legacy = tempfile::tempdir().unwrap();
        let legacy_root = legacy.path();
        write_manifest(legacy_root);
        let legacy_copies = legacy_root.join("debug-sources");
        fs::create_dir(&legacy_copies).unwrap();
        let (_, core_text) = hgl_analyser::CORE_FILES
            .iter()
            .find(|(name, _)| *name == "<core>/core/core.hgl")
            .unwrap();
        fs::write(legacy_copies.join("core.hgl.source"), core_text).unwrap();
        clean(legacy_root, None).unwrap();
        assert_eq!(
            fs::read_to_string(legacy_copies.join("core.hgl.source")).unwrap(),
            *core_text
        );
    }

    /// When a failed debug upgrade records a newer copy digest in
    /// `.hgl-previous-build.json`'s `retained_artifacts` beside the older
    /// successful build's `artifacts`, clean and carry-forward must prefer the
    /// newest writer: remove untouched latest bytes and preserve restored old bytes.
    #[test]
    fn prefers_newest_retained_digest_over_older_artifact_after_failed_debug_upgrade() {
        let old_bytes = b"older release core source";
        let new_bytes = b"newer release core source";
        let old_digest = blake3::hash(old_bytes).to_hex().to_string();
        let new_digest = blake3::hash(new_bytes).to_hex().to_string();
        let previous_stamp = serde_json::json!({
            "version": 2,
            "key": "old-debug",
            "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [
                {"path": "debug-sources/core.hgl.source", "digest": old_digest}
            ],
            "retained_artifacts": [
                {"path": "debug-sources/core.hgl.source", "digest": new_digest}
            ]
        });

        // Remove untouched latest bytes, but keep restored older bytes.
        for (bytes, expected) in [(new_bytes, None), (old_bytes, Some(old_bytes))] {
            let temporary = tempfile::tempdir().unwrap();
            let root = temporary.path();
            let workspace = Workspace::open(
                Some(root),
                &[],
                root,
                false,
                hgl_driver::target::Optimisation::None,
            )
            .unwrap();
            write_manifest(root);
            fs::create_dir(root.join("debug-sources")).unwrap();
            let copy = root.join("debug-sources/core.hgl.source");
            fs::write(&copy, bytes).unwrap();
            fs::write(
                root.join(".hgl-previous-build.json"),
                previous_stamp.to_string(),
            )
            .unwrap();
            let previous = PreviousBuild::read(&workspace).unwrap();
            clean(root, Some(&previous)).unwrap();
            match expected {
                None => assert!(!copy.exists()),
                Some(original) => assert_eq!(fs::read(copy).unwrap(), original),
            }
        }
    }

    /// Invalidating an active stamp must persist still-verified entries from
    /// `.hgl-previous-build.json` before replacing it, preserving last-write
    /// precedence and withdrawing `.hgl-built.json`.
    #[test]
    fn invalidate_persists_earlier_verified_inventory_with_last_write_precedence() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        write_manifest(root);
        fs::create_dir_all(root.join("obj/modules")).unwrap();
        fs::create_dir_all(root.join("debug-sources")).unwrap();
        fs::write(root.join("obj/modules/mod-demo.o"), b"release obj").unwrap();
        fs::write(root.join("debug-sources/core.hgl.source"), b"debug core").unwrap();
        fs::write(
            root.join("debug-sources/calendar.hgl.source"),
            b"edited calendar",
        )
        .unwrap();
        fs::write(root.join("debug-sources/notes.hgl.source"), b"neighbour").unwrap();
        // Restored old bytes at a path whose newer active stamp recorded a different digest.
        fs::write(
            root.join("debug-sources/mapping.hgl.source"),
            b"old mapping",
        )
        .unwrap();

        let earlier_stamp = serde_json::json!({
            "version": 2,
            "key": "debug",
            "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [
                {"path": "debug-sources/core.hgl.source", "digest": blake3::hash(b"debug core").to_hex().to_string()},
                {"path": "debug-sources/calendar.hgl.source", "digest": blake3::hash(b"orig calendar").to_hex().to_string()},
                {"path": "debug-sources/mapping.hgl.source", "digest": blake3::hash(b"old mapping").to_hex().to_string()}
            ]
        });
        let active_stamp = serde_json::json!({
            "version": 2,
            "key": "release",
            "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [
                {"path": "obj/modules/mod-demo.o", "digest": blake3::hash(b"release obj").to_hex().to_string()},
                {"path": "debug-sources/mapping.hgl.source", "digest": blake3::hash(b"new mapping").to_hex().to_string()}
            ]
        });
        fs::write(
            root.join(".hgl-previous-build.json"),
            earlier_stamp.to_string(),
        )
        .unwrap();
        fs::write(root.join(".hgl-built.json"), active_stamp.to_string()).unwrap();

        let previous = PreviousBuild::read(&workspace).unwrap();
        PreviousBuild::invalidate(&workspace, Some(&previous)).unwrap();
        assert!(!root.join(".hgl-built.json").exists());
        assert!(root.join(".hgl-previous-build.json").is_file());

        let after = PreviousBuild::read(&workspace).unwrap();
        clean(root, Some(&after)).unwrap();
        assert!(!root.join("obj/modules/mod-demo.o").exists());
        assert!(!root.join("debug-sources/core.hgl.source").exists());
        assert_eq!(
            fs::read(root.join("debug-sources/calendar.hgl.source")).unwrap(),
            b"edited calendar"
        );
        assert_eq!(
            fs::read(root.join("debug-sources/notes.hgl.source")).unwrap(),
            b"neighbour"
        );
        assert_eq!(
            fs::read(root.join("debug-sources/mapping.hgl.source")).unwrap(),
            b"old mapping"
        );
    }

    /// Optional compilation databases and host-formatted result files are
    /// removed only when unchanged from a recorded stamp digest.
    #[test]
    fn preserves_unrecorded_or_edited_optional_files_even_in_valid_hgl_format() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        write_manifest(root);
        write_generated_cpp(root, "modules/mod-demo.cpp");
        write_generated_cpp(root, "tests/test-demo-stamped.cpp");
        write_generated_cpp(root, "applications/app-demo-app.cpp");
        fs::create_dir(root.join("results")).unwrap();
        fs::create_dir(root.join("debug-results")).unwrap();

        let lookalike_compdb = serde_json::json!([{
            "directory": root.to_str().unwrap(),
            "command": "g++-15 -std=c++23 -Winvalid-pch -include pch.h -MD -MF obj/modules/mod-demo.o.d -c modules/mod-demo.cpp -o obj/modules/mod-demo.o",
            "file": "modules/mod-demo.cpp",
            "output": "obj/modules/mod-demo.o",
        }])
        .to_string();
        let valid_test_result = "start 0\npassed 0\n";
        let valid_app_result = "start\npublished 1970-01-01T00:00:01Z 51\nstopped\n";

        // User-created files in valid HGL/host format with no recorded stamp entry.
        fs::write(root.join(COMPILE_COMMANDS), &lookalike_compdb).unwrap();
        fs::write(
            root.join("results/test-demo-stamped.0.txt"),
            valid_test_result,
        )
        .unwrap();
        fs::write(
            root.join("results/test-demo-stamped.+0.txt"),
            valid_test_result,
        )
        .unwrap();
        fs::write(root.join("results/app-demo-app.run.txt"), valid_app_result).unwrap();
        fs::write(
            root.join("debug-results/test-demo-stamped.txt"),
            valid_test_result,
        )
        .unwrap();
        fs::write(root.join("results.txt"), valid_app_result).unwrap();

        let empty_stamp = serde_json::json!({
            "version": 2, "key": "k", "program": {"units": [], "applications": [], "tests": null},
            "artifacts": []
        });
        fs::write(root.join(".hgl-built.json"), empty_stamp.to_string()).unwrap();
        let previous = PreviousBuild::read(&workspace).unwrap();
        clean(root, Some(&previous)).unwrap();
        assert_eq!(
            fs::read_to_string(root.join(COMPILE_COMMANDS)).unwrap(),
            lookalike_compdb
        );
        assert_eq!(
            fs::read_to_string(root.join("results/test-demo-stamped.0.txt")).unwrap(),
            valid_test_result
        );
        assert_eq!(
            fs::read_to_string(root.join("results/test-demo-stamped.+0.txt")).unwrap(),
            valid_test_result
        );
        assert_eq!(
            fs::read_to_string(root.join("results/app-demo-app.run.txt")).unwrap(),
            valid_app_result
        );
        assert_eq!(
            fs::read_to_string(root.join("debug-results/test-demo-stamped.txt")).unwrap(),
            valid_test_result
        );
        assert_eq!(
            fs::read_to_string(root.join("results.txt")).unwrap(),
            valid_app_result
        );

        // Recorded optional files are cleaned only when their bytes match.
        let recorded = tempfile::tempdir().unwrap();
        let root = recorded.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        write_manifest(root);
        write_generated_cpp(root, "tests/test-demo-stamped.cpp");
        write_generated_cpp(root, "applications/app-demo-app.cpp");
        fs::create_dir(root.join("results")).unwrap();
        fs::write(root.join(COMPILE_COMMANDS), &lookalike_compdb).unwrap();
        fs::write(
            root.join("results/test-demo-stamped.0.txt"),
            valid_test_result,
        )
        .unwrap();
        fs::write(
            root.join("results/test-demo-stamped.1.txt"),
            "edited after test\n",
        )
        .unwrap();
        fs::write(root.join("results/app-demo-app.run.txt"), valid_app_result).unwrap();
        let compdb_digest = blake3::hash(lookalike_compdb.as_bytes())
            .to_hex()
            .to_string();
        let test_digest = blake3::hash(valid_test_result.as_bytes())
            .to_hex()
            .to_string();
        let app_digest = blake3::hash(valid_app_result.as_bytes())
            .to_hex()
            .to_string();
        let stamp = serde_json::json!({
            "version": 2, "key": "k", "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [],
            "retained_artifacts": [
                {"path": COMPILE_COMMANDS, "digest": compdb_digest},
                {"path": "results/test-demo-stamped.0.txt", "digest": test_digest},
                {"path": "results/test-demo-stamped.1.txt", "digest": test_digest},
                {"path": "results/app-demo-app.run.txt", "digest": app_digest}
            ]
        });
        fs::write(root.join(".hgl-built.json"), stamp.to_string()).unwrap();
        let previous = PreviousBuild::read(&workspace).unwrap();
        clean(root, Some(&previous)).unwrap();
        assert!(!root.join(COMPILE_COMMANDS).exists());
        assert!(!root.join("results/test-demo-stamped.0.txt").exists());
        assert!(!root.join("results/app-demo-app.run.txt").exists());
        assert_eq!(
            fs::read_to_string(root.join("results/test-demo-stamped.1.txt")).unwrap(),
            "edited after test\n"
        );
    }

    /// Clean must preserve ownership if either a stamp or its product cannot be read.
    #[cfg(unix)]
    #[test]
    fn unreadable_ownership_can_be_retried() {
        use std::os::unix::fs::PermissionsExt as _;

        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        write_manifest(root);
        fs::create_dir_all(root.join("obj/modules")).unwrap();
        let retired = "obj/modules/mod-retired.o";
        let neighbour = "obj/modules/mod-neighbour.o";
        fs::write(root.join(retired), "original").unwrap();
        fs::write(root.join(neighbour), "edited").unwrap();
        let digest = blake3::hash(b"original").to_hex().to_string();
        let stamp = serde_json::json!({
            "version": 2, "key": "prior", "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [
                {"path": retired, "digest": digest},
                {"path": neighbour, "digest": digest}
            ]
        });
        let active = root.join(".hgl-built.json");
        let previous = root.join(".hgl-previous-build.json");
        fs::write(&active, stamp.to_string()).unwrap();
        fs::write(&previous, stamp.to_string()).unwrap();

        for protected in [root.join(retired), active.clone(), previous.clone()] {
            fs::set_permissions(&protected, fs::Permissions::from_mode(0o000)).unwrap();
            if fs::File::open(&protected).is_ok() {
                // A privileged test process can bypass mode bits.
                fs::set_permissions(&protected, fs::Permissions::from_mode(0o600)).unwrap();
                continue;
            }
            let result = PreviousBuild::read_checked(root)
                .and_then(|inventory| clean(root, inventory.as_ref()));
            fs::set_permissions(&protected, fs::Permissions::from_mode(0o600)).unwrap();
            let error = result.unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
            assert!(error.to_string().contains(protected.to_str().unwrap()));
            assert!(active.is_file());
            assert!(previous.is_file());
            assert!(workspace.manifest().is_file());
            assert!(root.join(retired).is_file());
        }
        let inventory = PreviousBuild::read_checked(root).unwrap();
        clean(root, inventory.as_ref()).unwrap();
        assert!(!root.join(retired).exists());
        assert_eq!(fs::read(root.join(neighbour)).unwrap(), b"edited");
    }

    #[cfg(unix)]
    #[test]
    fn preserves_stamps_through_partial_clean_failure_until_retry_succeeds() {
        use std::os::unix::fs::PermissionsExt as _;

        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        write_manifest(root);
        write_generated_cpp(root, "modules/mod-demo.cpp");
        fs::create_dir_all(root.join("obj/modules")).unwrap();
        fs::create_dir_all(root.join("debug-sources")).unwrap();
        fs::create_dir_all(root.join("results")).unwrap();
        fs::write(root.join("obj/modules/mod-demo.o"), "obj bytes").unwrap();
        fs::write(root.join("debug-sources/core.hgl.source"), "core bytes").unwrap();
        fs::write(root.join("debug-sources/calendar.hgl.source"), "cal bytes").unwrap();
        fs::write(root.join("debug-sources/notes.hgl.source"), "handwritten").unwrap();
        fs::write(root.join("results/test-demo.0.txt"), "start 0\npassed 0\n").unwrap();
        fs::write(root.join("results/test-demo.9.txt"), "start 0\npassed 0\n").unwrap();
        let debug_stamp = serde_json::json!({
            "version": 2, "key": "debug", "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [
                {"path": "debug-sources/core.hgl.source", "digest": blake3::hash(b"core bytes").to_hex().to_string()},
                {"path": "debug-sources/calendar.hgl.source", "digest": blake3::hash(b"cal bytes").to_hex().to_string()}
            ]
        });
        let current_stamp = serde_json::json!({
            "version": 2, "key": "curr", "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [
                {"path": "obj/modules/mod-demo.o", "digest": blake3::hash(b"obj bytes").to_hex().to_string()}
            ],
            "retained_artifacts": [
                {"path": "results/test-demo.0.txt", "digest": blake3::hash(b"start 0\npassed 0\n").to_hex().to_string()}
            ]
        });
        fs::write(
            root.join(".hgl-previous-build.json"),
            debug_stamp.to_string(),
        )
        .unwrap();
        fs::write(root.join(".hgl-built.json"), current_stamp.to_string()).unwrap();

        let obj_modules = root.join("obj/modules");
        fs::set_permissions(&obj_modules, fs::Permissions::from_mode(0o555)).unwrap();
        let previous = PreviousBuild::read(&workspace).unwrap();
        let failed = clean(root, Some(&previous));
        fs::set_permissions(&obj_modules, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(failed.is_err());
        // Both stamps and manifest remain intact so provenance survives the failure.
        assert!(root.join(".hgl-built.json").is_file());
        assert!(root.join(".hgl-previous-build.json").is_file());
        assert!(root.join(MANIFEST).is_file());
        assert!(root.join("debug-sources/core.hgl.source").is_file());
        assert!(root.join("results/test-demo.0.txt").is_file());

        let retry_previous = PreviousBuild::read(&workspace).unwrap();
        clean(root, Some(&retry_previous)).unwrap();
        assert!(!root.join("obj/modules/mod-demo.o").exists());
        assert!(!root.join("debug-sources/core.hgl.source").exists());
        assert!(!root.join("debug-sources/calendar.hgl.source").exists());
        assert!(!root.join("results/test-demo.0.txt").exists());
        assert!(!root.join(".hgl-built.json").exists());
        assert!(!root.join(".hgl-previous-build.json").exists());
        assert!(!root.join(MANIFEST).exists());
        assert_eq!(
            fs::read_to_string(root.join("debug-sources/notes.hgl.source")).unwrap(),
            "handwritten"
        );
        assert_eq!(
            fs::read_to_string(root.join("results/test-demo.9.txt")).unwrap(),
            "start 0\npassed 0\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_stamp_and_preserves_symlinked_optional_files() {
        let workspace = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let stamp = serde_json::json!({
            "version": 2, "key": "other", "program": {"units": [], "applications": [], "tests": null},
            "artifacts": []
        });
        let external_stamp = outside.path().join(".hgl-built.json");
        fs::write(&external_stamp, stamp.to_string()).unwrap();
        std::os::unix::fs::symlink(&external_stamp, workspace.path().join(".hgl-built.json"))
            .unwrap();
        let foreign_db = workspace.path().join(COMPILE_COMMANDS);
        fs::write(&foreign_db, "keep").unwrap();
        let open = Workspace::open(
            Some(workspace.path()),
            &[],
            workspace.path(),
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        let previous = PreviousBuild::read(&open);
        assert!(previous.is_none());
        assert!(clean(workspace.path(), previous.as_ref()).is_err());
        assert_eq!(fs::read_to_string(&foreign_db).unwrap(), "keep");
        assert!(
            fs::symlink_metadata(workspace.path().join(".hgl-built.json"))
                .unwrap()
                .is_symlink()
        );

        // Even if a stamp recorded the path and matching digest, symlinks at
        // optional file slots are never unlinked.
        let owned = tempfile::tempdir().unwrap();
        let root = owned.path();
        let open = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        write_manifest(root);
        write_generated_cpp(root, "tests/test-demo-stamped.cpp");
        fs::create_dir(root.join("results")).unwrap();
        let outside_result = outside.path().join("real.txt");
        fs::write(&outside_result, "start 0\npassed 0\n").unwrap();
        let linked_result = root.join("results/test-demo-stamped.0.txt");
        std::os::unix::fs::symlink(&outside_result, &linked_result).unwrap();
        let outside_db = outside.path().join("db.json");
        fs::write(&outside_db, "[]\n").unwrap();
        let linked_db = root.join(COMPILE_COMMANDS);
        std::os::unix::fs::symlink(&outside_db, &linked_db).unwrap();
        let stamp = serde_json::json!({
            "version": 2, "key": "k", "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [],
            "retained_artifacts": [
                {"path": COMPILE_COMMANDS, "digest": blake3::hash(b"[]\n").to_hex().to_string()},
                {"path": "results/test-demo-stamped.0.txt", "digest": blake3::hash(b"start 0\npassed 0\n").to_hex().to_string()}
            ]
        });
        fs::write(root.join(".hgl-built.json"), stamp.to_string()).unwrap();
        let previous = PreviousBuild::read(&open).unwrap();
        clean(root, Some(&previous)).unwrap();
        assert!(fs::symlink_metadata(&linked_result).unwrap().is_symlink());
        assert!(fs::symlink_metadata(&linked_db).unwrap().is_symlink());
        assert_eq!(
            fs::read_to_string(&outside_result).unwrap(),
            "start 0\npassed 0\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_object_directory_is_rejected_before_deletion() {
        let workspace = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let db = workspace.path().join(COMPILE_COMMANDS);
        write_manifest(workspace.path());
        fs::write(&db, "db").unwrap();
        fs::create_dir(workspace.path().join("obj")).unwrap();
        std::os::unix::fs::symlink(outside.path(), workspace.path().join("obj/modules")).unwrap();
        let sentinel = outside.path().join("mod-demo.o");
        fs::write(&sentinel, "keep").unwrap();
        assert!(clean(workspace.path(), None).is_err());
        assert!(workspace.path().join("build.ninja").is_file());
        assert!(db.is_file());
        assert_eq!(fs::read_to_string(sentinel).unwrap(), "keep");
    }
}
