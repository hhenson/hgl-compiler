//! Runtime libraries kept ready-made for other runs (#4136).
//!
//! A toolchain's own cache entry is named by a key that holds the paths of
//! the SDK, its dependencies and the compiler, so a run with those in
//! another directory compiles `libhglrt` again. Where [`LIBRARIES`] names a
//! directory, the installed library is also kept there, under a key of
//! contents alone: `KEY/runtime` as CMake installed it, and `KEY/digest`,
//! the digest of those files. [`super::Toolchain::prepare`] takes a copy of
//! it, and compiles the library and leaves it there when the key is new.
//!
//! The description and the precompiled header are not kept. Both name the
//! headers by their absolute paths, and clang refuses a precompiled header
//! whose inputs are not where it read them. They are made for each cache.
//!
//! The library is kept without run paths, which would name the SDK of the
//! run that made it. A program that links it gets them ([`add_run_paths`]).
//! The debug information and the assertions of a kept library still name
//! the sources where they were compiled.

use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use super::{Toolchain, dependency_library, file_digest, quoted};

/// The variable that names the directory of the kept libraries. Nothing
/// is kept where it is not set.
const LIBRARIES: &str = "HGL_NATIVE_LIBRARIES";

/// A version of how a kept library is built and laid out: raised when
/// either changes, so that what an older `hgl` kept is not taken.
const FORMAT: u32 = 2;

/// The installed library, in an entry.
const RUNTIME: &str = "runtime";

/// The digest of the files under [`RUNTIME`], in an entry.
const DIGEST: &str = "digest";

/// A file in the directory of the libraries by which no run adds to it. The
/// packed SDK steps mark theirs so: what the build packed stays as it was,
/// and is removed as any other directory is.
const READ_ONLY: &str = ".read-only";

/// The place of one toolchain's library among the kept ones.
#[derive(PartialEq, Eq)]
pub(super) struct Kept {
    /// The entry, which is there once the library has been kept.
    entry: PathBuf,
}

impl Kept {
    /// The place of `toolchain`'s library, or `None` where none is kept.
    /// Inputs that cannot be read give no key: the library is then built
    /// for this cache alone.
    pub(super) fn of(toolchain: &Toolchain) -> Option<Kept> {
        let store = std::env::var_os(LIBRARIES).filter(|named| !named.is_empty())?;
        let place = std::path::absolute(store)
            .map_err(|error| format!("{LIBRARIES}: {error}"))
            .and_then(|store| {
                Ok(Kept::at(
                    &store,
                    &key(toolchain, hgl_hgraph::runtime::FILES)?,
                ))
            });
        match place {
            Ok(kept) => Some(kept),
            Err(reason) => {
                eprintln!("hgl: the runtime library is not kept for other runs: {reason}");
                None
            }
        }
    }

    /// The entry of `key` in `store`.
    pub(super) fn at(store: &Path, key: &str) -> Kept {
        Kept {
            entry: store.join(key),
        }
    }

    /// Copies the kept library to `installed`, in place of what is there.
    /// False where there is none, or the copy is not what was kept: the
    /// caller then builds the library.
    pub(super) fn take(&self, installed: &Path) -> bool {
        let Ok(digest) = fs::read_to_string(self.entry.join(DIGEST)) else {
            return false;
        };
        if installed.exists() && fs::remove_dir_all(installed).is_err() {
            return false;
        }
        copy_tree(&self.entry.join(RUNTIME), installed).is_ok()
            && tree_digest(installed).is_ok_and(|found| found == digest)
    }

    /// Keeps the library installed at `installed`. The entry appears whole,
    /// by a rename. One that another run kept meanwhile stays, and a
    /// damaged one is replaced. A directory that this user may only read,
    /// or that is marked [`READ_ONLY`], is left as it is.
    pub(super) fn keep(&self, installed: &Path) -> Result<(), String> {
        let failed =
            |error: std::io::Error| format!("{} could not be made: {error}", self.entry.display());
        let store = self.entry.parent().unwrap_or(Path::new("."));
        if store.join(READ_ONLY).exists() {
            return Ok(());
        }
        let made = fs::create_dir_all(store).and_then(|()| {
            tempfile::Builder::new()
                .prefix(".making-")
                .tempdir_in(store)
        });
        let made = match made {
            Ok(made) => made,
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem
                ) =>
            {
                return Ok(());
            }
            Err(error) => return Err(failed(error)),
        };
        let entry = made.path().join("entry");
        let runtime = entry.join(RUNTIME);
        copy_tree(installed, &runtime)?;
        fs::write(entry.join(DIGEST), tree_digest(&runtime)?).map_err(failed)?;
        if fs::rename(&entry, &self.entry).is_ok() || self.whole() {
            return Ok(());
        }
        // The damaged entry goes with the temporary directory. Another run
        // can have replaced it first, which serves as well.
        let _ = fs::rename(&self.entry, made.path().join("damaged"));
        match fs::rename(&entry, &self.entry) {
            Err(error) if !self.whole() => Err(failed(error)),
            _ => Ok(()),
        }
    }

    /// Whether the entry holds the files that were kept.
    fn whole(&self) -> bool {
        fs::read_to_string(self.entry.join(DIGEST)).is_ok_and(|digest| {
            tree_digest(&self.entry.join(RUNTIME)).is_ok_and(|found| found == digest)
        })
    }
}

/// The key of `toolchain`'s library built from the sources `runtime`: a
/// digest of the contents of all it is built from. The SDK, its
/// dependencies and the compiler are known by their files, each named by
/// its path in its own prefix, and not by where they are.
pub(super) fn key(toolchain: &Toolchain, runtime: &[(&str, &[u8])]) -> Result<String, String> {
    let mut hash = blake3::Hasher::new();
    let environment: Vec<(&str, Option<OsString>)> = toolchain
        .family
        .environment()
        .iter()
        .map(|name| (*name, std::env::var_os(name)))
        .collect();
    // `Debug` quotes each text, so two lists of flags never read the same.
    let choices = format!(
        "{:?}",
        (
            FORMAT,
            std::env::consts::OS,
            std::env::consts::ARCH,
            toolchain.hgraph.build.word(),
            toolchain.family.word(),
            &toolchain.version,
            &toolchain.banner,
            &toolchain.flags,
            toolchain.debug,
            environment,
        )
    );
    field(&mut hash, choices.as_bytes());
    file(&mut hash, &toolchain.compiler)?;
    // The library is built without its tests.
    for (path, bytes) in runtime
        .iter()
        .filter(|(path, _)| !path.starts_with("tests/"))
    {
        field(&mut hash, path.as_bytes());
        field(&mut hash, bytes);
    }

    let sdk = &toolchain.hgraph.sdk;
    field(&mut hash, b"sdk");
    // An SDK that was accepted without its stamp has none.
    let stamp = fs::read(sdk.join("hgl-sdk.txt")).unwrap_or_default();
    field(&mut hash, &stamp);
    for part in ["include", "lib"] {
        field(&mut hash, part.as_bytes());
        tree(&mut hash, &sdk.join(part))?;
    }

    // The dependency prefix can hold other packages' libraries too.
    let deps = &toolchain.hgraph.deps;
    field(&mut hash, b"dependencies");
    dependency_headers(&mut hash, deps)?;
    let lib = deps.join("lib");
    let mut libraries: Vec<PathBuf> = fs::read_dir(&lib)
        .and_then(|entries| entries.map(|entry| Ok(entry?.path())).collect())
        .map_err(|error| format!("{} could not be read: {error}", lib.display()))?;
    libraries.retain(|path| dependency_library(path) && path.is_file());
    libraries.sort();
    for library in &libraries {
        let name = library.file_name().unwrap_or_default();
        field(&mut hash, name.as_encoded_bytes());
        file(&mut hash, library)?;
    }
    Ok(hash.finalize().to_hex().to_string())
}

/// Both the installed toolchain and the shared library depend on these files.
pub(super) fn dependency_headers(hash: &mut blake3::Hasher, deps: &Path) -> Result<(), String> {
    let include = deps.join("include");
    if include
        .try_exists()
        .map_err(|error| format!("{}: {error}", include.display()))?
    {
        tree(hash, &include)?;
    }
    for package in ["fmt", "spdlog", "simdjson"] {
        let directory = deps.join("lib/cmake").join(package);
        field(hash, package.as_bytes());
        if directory
            .try_exists()
            .map_err(|error| format!("{}: {error}", directory.display()))?
        {
            tree(hash, &directory)?;
        }
    }
    Ok(())
}

/// Adds `bytes` with their length, so that two fields never read as one.
fn field(hash: &mut blake3::Hasher, bytes: &[u8]) {
    hash.update(&(bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

/// Adds the contents of the file `path`, and not its name.
fn file(hash: &mut blake3::Hasher, path: &Path) -> Result<(), String> {
    let digest = file_digest(path)
        .map_err(|error| format!("{} could not be read: {error}", path.display()))?;
    field(hash, digest.as_bytes());
    Ok(())
}

/// Adds every file under `root`, by its path there and its contents. Links
/// are followed, as the compiler follows them. One that leads nowhere is
/// added by its name, and one that leads back to `root` is an error.
fn tree(hash: &mut blake3::Hasher, root: &Path) -> Result<(), String> {
    let inside = |path: &Path| -> Vec<u8> {
        let inside = path.strip_prefix(root).unwrap_or(path);
        inside.as_os_str().as_encoded_bytes().to_vec()
    };
    for entry in WalkDir::new(root).follow_links(true).sort_by_file_name() {
        match entry {
            Ok(entry) if entry.file_type().is_file() => {
                field(hash, &inside(entry.path()));
                file(hash, entry.path())?;
            }
            Ok(_) => {}
            Err(error) => {
                let gone = error
                    .io_error()
                    .is_some_and(|error| error.kind() == ErrorKind::NotFound);
                match error.path() {
                    Some(path) if gone && error.depth() > 0 => {
                        field(hash, &inside(path));
                        field(hash, b"");
                    }
                    _ => return Err(format!("{} could not be read: {error}", root.display())),
                }
            }
        }
    }
    Ok(())
}

/// The digest of the files under `root`.
pub(super) fn tree_digest(root: &Path) -> Result<String, String> {
    let mut hash = blake3::Hasher::new();
    tree(&mut hash, root)?;
    Ok(hash.finalize().to_hex().to_string())
}

/// Copies the files under `from` to `to`, which is not there yet, each link
/// as the file it leads to.
fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    for entry in WalkDir::new(from).follow_links(true) {
        let entry = entry.map_err(|error| format!("{}: {error}", from.display()))?;
        let inside = entry.path().strip_prefix(from).unwrap_or(entry.path());
        let target = to.join(inside);
        let written = if entry.file_type().is_dir() {
            fs::create_dir_all(&target)
        } else {
            fs::copy(entry.path(), &target).map(|_| ())
        };
        written.map_err(|error| format!("{} could not be written: {error}", target.display()))?;
    }
    Ok(())
}

/// Adds to a program's `link` a run path for each of `directories` that it
/// has none for: a kept library has none of its own to find hgraph's
/// libraries and their dependencies by.
pub(super) fn add_run_paths(link: &mut Vec<String>, directories: &[String]) {
    let mut named = run_paths(link);
    for directory in directories {
        if !named.contains(directory) {
            // `-Wl,` would split a directory at a comma.
            link.push(format!("-Xlinker -rpath -Xlinker {}", quoted(directory)));
            named.push(directory.clone());
        }
    }
}

/// The directories that `link`, flags as the shell reads them, names as run
/// paths: `-rpath DIR` or `-rpath=DIR`, given to the linker by `-Wl,` or by
/// `-Xlinker`. A list of them has `:` between two.
fn run_paths(link: &[String]) -> Vec<String> {
    let words = shlex::split(&link.join(" ")).unwrap_or_default();
    // What the linker is given, in order. The compiler's own flags are left out.
    let mut given = Vec::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if let Some(flags) = word.strip_prefix("-Wl,") {
            given.extend(flags.split(','));
        } else if word == "-Xlinker" {
            given.extend(words.next().map(String::as_str));
        }
    }
    let mut named = Vec::new();
    let mut given = given.into_iter();
    while let Some(flag) = given.next() {
        let list = match flag {
            "-rpath" => given.next(),
            _ => flag.strip_prefix("-rpath="),
        };
        named.extend(list.into_iter().flat_map(|list| list.split(':')));
    }
    named.into_iter().map(str::to_string).collect()
}
