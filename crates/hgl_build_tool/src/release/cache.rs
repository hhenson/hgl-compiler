//! Keep the native libraries, relative links and notices together across builds.

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write;
use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::{Result, Target};

const NATIVE_DIRECTORIES: [&str; 5] = [
    "libexec/hgraph-sdk",
    "libexec/hgraph-deps",
    "licenses/fmt",
    "licenses/spdlog",
    "licenses/simdjson",
];
const DEBUG_DIRECTORY: &str = "libexec";
const DEBUG_CACHE: &str = "debug/libexec";

/// Hash the native recipe and the toolchain that built the cached libraries.
pub(crate) fn native_key(target: Target) -> Result<String> {
    let recipe = [
        "Cargo.lock",
        "Cargo.toml",
        "HGRAPH_TAG",
        "HGRAPH_COMMIT",
        "HGRAPH_SOURCE_TREE",
        "rust-toolchain.toml",
        "scripts/hgraph-dependencies.sh",
        "scripts/gather-dsyms.sh",
        "scripts/keep-lto-objects.sh",
        "scripts/provision-hgraph-sdk.sh",
        "scripts/package-release.sh",
        "crates/hgl_build_tool/Cargo.toml",
        "crates/hgl_build_tool/check-sdk-stamp",
        // The audit's path walk, which `hgl prepare` shares.
        "crates/resolve_path.rs",
    ];
    let environment = ["CC", "CXX", "CFLAGS", "CXXFLAGS", "LDFLAGS"];
    let platform: &[&str] = match target {
        Target::Macos => &["DEVELOPER_DIR", "SDKROOT", "MACOSX_DEPLOYMENT_TARGET"],
        Target::Linux => &[],
    };
    let mut inputs = BTreeMap::from([("target".to_string(), target.triple().to_string())]);
    for &key in environment.iter().chain(platform) {
        inputs.insert(key.to_string(), env::var(key).unwrap_or_default());
    }

    match target {
        Target::Macos => {
            for (key, command) in [
                (
                    "compiler",
                    compiler("CXX", "/usr/bin/clang++").arg("--version"),
                ),
                (
                    "sdk",
                    Command::new("/usr/bin/xcrun").args(["--sdk", "macosx", "--show-sdk-version"]),
                ),
            ] {
                let value = probe(command).unwrap_or_else(|| "unavailable".to_string());
                inputs.insert(key.to_string(), value);
            }
        }
        Target::Linux => {
            // The Linux libraries and split debug symbols depend on the
            // system toolchain. A missing probe cannot identify their cache.
            for (key, command) in [
                ("cc", compiler("CC", "gcc-15").arg("--version")),
                ("compiler", compiler("CXX", "g++-15").arg("--version")),
                ("glibc", Command::new("getconf").arg("GNU_LIBC_VERSION")),
                ("cmake", Command::new("cmake").arg("--version")),
                ("ninja", Command::new("ninja").arg("--version")),
                ("ld", Command::new("ld").arg("--version")),
                ("objcopy", Command::new("objcopy").arg("--version")),
            ] {
                let value = probe(command).ok_or_else(|| format!("cannot fingerprint {key}"))?;
                inputs.insert(key.to_string(), value);
            }
        }
    }
    if let Some(file) = env::var_os("CMAKE_TOOLCHAIN_FILE").filter(|file| !file.is_empty()) {
        inputs.insert(
            "CMAKE_TOOLCHAIN_FILE".into(),
            toolchain_key(Path::new(&file))?,
        );
    }
    // hgraph already has HGRAPH_SOURCE_TREE. The other staged sources
    // are checked only by version, which can outlive a notice or header.
    for library in super::NATIVE_LIBRARIES.into_iter().chain(["date"]) {
        let key = format!("HGL_RELEASE_SOURCE_{}", library.to_ascii_uppercase());
        if let Some(root) = env::var_os(&key).filter(|root| !root.is_empty()) {
            inputs.insert(key, staged_key(Path::new(&root))?);
        }
    }
    for path in recipe {
        inputs.insert(path.to_string(), sha256(fs::read(path)?));
    }
    // Shared command and audit modules also affect cache validation.
    for entry in WalkDir::new("crates/hgl_build_tool/src") {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type().is_file()
            && path.extension().is_some_and(|extension| extension == "rs")
        {
            let key = path.to_str().ok_or("non-UTF-8 build tool source path")?;
            inputs.insert(key.to_string(), sha256(fs::read(path)?));
        }
    }
    Ok(sha256(serde_json::to_vec(&inputs)?))
}

// A toolchain can refer to its own directory. Keep both the name and the
// contents, including edits made without moving the file (#3411).
fn toolchain_key(path: &Path) -> Result<String> {
    // CMake resolves relative names in each dependency's build or source
    // directory. Reading a namesake in the compiler checkout would be wrong.
    if !path.is_absolute() {
        return Err("native-key requires an absolute CMAKE_TOOLCHAIN_FILE".into());
    }
    let bytes = fs::read(path).map_err(|error| {
        format!(
            "cannot read CMAKE_TOOLCHAIN_FILE {}: {error}",
            path.display()
        )
    })?;
    Ok(format!(
        "{}:{}",
        sha256(path.as_os_str().as_encoded_bytes()),
        sha256(bytes)
    ))
}

// Hash the copy that packaging builds, including the modes inherited by
// installed notices. Encode names as bytes since Unix paths need not be UTF-8.
fn staged_key(root: &Path) -> Result<String> {
    let root = root.canonicalize()?;
    if !root.is_dir() {
        return Err(format!("expected a staged source directory: {}", root.display()).into());
    }
    let mut tree = Vec::new();
    for entry in WalkDir::new(&root).min_depth(1).sort_by_file_name() {
        let entry = entry?;
        let path = entry.path();
        let name = path.strip_prefix(&root)?.as_os_str().as_encoded_bytes();
        let permissions = entry.metadata()?.permissions();
        #[cfg(unix)]
        let mode = std::os::unix::fs::PermissionsExt::mode(&permissions);
        #[cfg(not(unix))]
        let mode = permissions.readonly();
        let kind = entry.file_type();
        let contents = if kind.is_file() {
            sha256(fs::read(path)?)
        } else if kind.is_symlink() {
            // Internal targets have their own entries. If a link is dangling
            // or escapes the snapshot, packaging can still build uncached.
            let target = fs::read_link(path)?;
            if target.is_absolute() || !path.canonicalize()?.starts_with(&root) {
                return Err(format!("link outside staged source: {}", path.display()).into());
            }
            format!("link:{}", sha256(target.as_os_str().as_encoded_bytes()))
        } else if kind.is_dir() {
            String::new()
        } else {
            return Err(format!("cannot fingerprint special file {}", path.display()).into());
        };
        tree.push((name.to_vec(), mode, contents));
    }
    Ok(sha256(serde_json::to_vec(&tree)?))
}

fn compiler(variable: &str, default: &str) -> Command {
    Command::new(
        env::var_os(variable)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| default.into()),
    )
}

fn probe(command: &mut Command) -> Option<String> {
    crate::text(command.stderr(Stdio::null())).ok()
}

fn sha256(bytes: impl AsRef<[u8]>) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").expect("writing to a string succeeds");
    }
    hex
}

/// Restore native dependencies, retaining their symlinks and file modes.
pub(crate) fn copy_native(source: &Path, destination: &Path, debug: Option<&Path>) -> Result<()> {
    for directory in NATIVE_DIRECTORIES {
        copy_tree(&source.join(directory), &destination.join(directory), false)?;
    }
    if let Some(debug) = debug {
        copy_tree(
            &source.join(DEBUG_CACHE),
            &debug.join(DEBUG_DIRECTORY),
            true,
        )?;
    }
    Ok(())
}

/// Publish validated native contents by rename on the cache's filesystem.
pub(crate) fn save_native(bundle: &Path, cache: &Path, debug: Option<&Path>) -> Result<()> {
    let parent = cache
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let scratch = tempfile::Builder::new()
        .prefix(".hgl-native-")
        .tempdir_in(parent)?;
    let staged = scratch.path().join("native");
    copy_native(bundle, &staged, None)?;
    if let Some(debug) = debug {
        copy_tree(
            &debug.join(DEBUG_DIRECTORY),
            &staged.join(DEBUG_CACHE),
            false,
        )?;
    }
    if let Err(error) = fs::rename(&staged, cache) {
        // A competing build may have published the same verified tree.
        let complete = NATIVE_DIRECTORIES
            .iter()
            .all(|path| cache.join(path).is_dir())
            && (debug.is_none() || cache.join(DEBUG_CACHE).is_dir());
        if !matches!(
            error.kind(),
            io::ErrorKind::AlreadyExists | io::ErrorKind::DirectoryNotEmpty
        ) || !complete
        {
            return Err(error.into());
        }
    }
    Ok(())
}

fn copy_tree(source: &Path, destination: &Path, merge: bool) -> Result<()> {
    let metadata = fs::metadata(source)?;
    if merge {
        fs::create_dir_all(destination)?;
    } else {
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir(destination)?;
    }
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let to = destination.join(entry.file_name());
        let from = entry.path();
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            copy_link(&from, &to)?;
        } else if kind.is_dir() {
            copy_tree(&from, &to, merge)?;
        } else if kind.is_file() {
            copy_file(&from, &to)?;
        } else {
            return Err(format!("cannot copy special file {}", from.display()).into());
        }
    }
    fs::set_permissions(destination, metadata.permissions())?;
    set_times(destination, &metadata, false)?;
    Ok(())
}

/// Copy ordinary contents and their timestamps, following any source link.
pub(super) fn copy_file(source: &Path, destination: &Path) -> Result<()> {
    let metadata = fs::metadata(source)?;
    fs::copy(source, destination)?;
    set_times(destination, &metadata, false)?;
    Ok(())
}

/// Copy an entire directory to a new path.
pub(super) fn copy_directory(source: &Path, destination: &Path) -> Result<()> {
    copy_tree(source, destination, false)
}

fn copy_link(source: &Path, destination: &Path) -> Result<()> {
    let target = fs::read_link(source)?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, destination)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::{FileTypeExt, symlink_dir, symlink_file};
        if fs::symlink_metadata(source)?.file_type().is_symlink_dir() {
            symlink_dir(target, destination)?;
        } else {
            symlink_file(target, destination)?;
        }
    }
    set_times(destination, &fs::symlink_metadata(source)?, true)?;
    Ok(())
}

fn set_times(path: &Path, metadata: &fs::Metadata, link: bool) -> io::Result<()> {
    let times = fs::FileTimes::new()
        .set_accessed(metadata.accessed()?)
        .set_modified(metadata.modified()?);
    if link {
        fs::set_times_nofollow(path, times)
    } else {
        fs::set_times(path, times)
    }
}

// Release packaging and the symlink fixtures run on Unix.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn toolchain_key_tracks_the_file_and_its_release_flags() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("toolchain.cmake");
        assert!(toolchain_key(&file).is_err());
        assert!(toolchain_key(Path::new("toolchain.cmake")).is_err());
        fs::write(&file, "set(CMAKE_CXX_FLAGS_RELEASE -O0 CACHE STRING \"\")")?;
        let unoptimized = toolchain_key(&file)?;
        let other = root.path().join("other.cmake");
        fs::copy(&file, &other)?;
        assert_ne!(unoptimized, toolchain_key(&other)?);
        fs::write(&file, "set(CMAKE_CXX_FLAGS_RELEASE -O2 CACHE STRING \"\")")?;
        assert_ne!(unoptimized, toolchain_key(&file)?);
        Ok(())
    }

    // Same staged path and FMT_VERSION, different notice (#3414). Restore
    // both sets of notices from the cache selected after the edit.
    #[test]
    fn revised_fmt_notice_reaches_release_and_debug() -> Result<()> {
        let root = tempfile::tempdir()?;
        let fmt = root.path().join("fmt");
        fs::create_dir_all(fmt.join("include/fmt"))?;
        let header = fmt.join("include/fmt/base.h");
        fs::write(&header, "#define FMT_VERSION 120100")?;
        let bundle = root.path().join("bundle");
        let debug = root.path().join("debug");
        for path in NATIVE_DIRECTORIES {
            fs::create_dir_all(bundle.join(path))?;
        }
        let release_notice = Path::new("licenses/fmt/LICENSE");
        let debug_notice = Path::new("libexec/hgraph-debug").join(release_notice);
        fs::create_dir_all(debug.join(debug_notice.parent().unwrap()))?;
        let cache = || staged_key(&fmt).map(|key| root.path().join(key));
        for notice in ["original", "revised"] {
            fs::write(fmt.join("LICENSE"), notice)?;
            fs::copy(fmt.join("LICENSE"), bundle.join(release_notice))?;
            fs::copy(fmt.join("LICENSE"), debug.join(&debug_notice))?;
            save_native(&bundle, &cache()?, Some(&debug))?;
        }
        let restored = root.path().join("restored");
        let symbols = root.path().join("symbols");
        copy_native(&cache()?, &restored, Some(&symbols))?;
        assert_eq!(fs::read(restored.join(release_notice))?, b"revised");
        assert_eq!(fs::read(symbols.join(debug_notice))?, b"revised");
        fs::write(header, "#define FMT_VERSION 120100\n// revised")?;
        assert!(!cache()?.exists());
        Ok(())
    }

    #[test]
    fn copies_and_reuses_complete_native_caches_with_debug_links() -> Result<()> {
        let root = tempfile::tempdir()?;
        let bundle = root.path().join("bundle");
        let debug = root.path().join("debug-input");
        for path in NATIVE_DIRECTORIES {
            fs::create_dir_all(bundle.join(path))?;
        }
        let sdk = bundle.join(NATIVE_DIRECTORIES[0]);
        fs::write(sdk.join("sdk.1"), "library")?;
        std::os::unix::fs::symlink("sdk.1", sdk.join("sdk"))?;
        fs::create_dir_all(debug.join(DEBUG_DIRECTORY))?;
        fs::write(debug.join(DEBUG_DIRECTORY).join("symbols"), "one")?;
        let cache = root.path().join("cache");
        save_native(&bundle, &cache, Some(&debug))?;
        // A second publisher leaves the existing verified cache unchanged.
        fs::write(debug.join(DEBUG_DIRECTORY).join("symbols"), "two")?;
        save_native(&bundle, &cache, Some(&debug))?;
        let restored = root.path().join("restored");
        let debug_restored = root.path().join("debug-output");
        fs::create_dir_all(debug_restored.join(DEBUG_DIRECTORY))?;
        copy_native(&cache, &restored, Some(&debug_restored))?;
        assert_eq!(
            fs::read_link(restored.join(NATIVE_DIRECTORIES[0]).join("sdk"))?,
            Path::new("sdk.1")
        );
        assert_eq!(
            fs::read_to_string(debug_restored.join(DEBUG_DIRECTORY).join("symbols"))?,
            "one"
        );
        Ok(())
    }
}
