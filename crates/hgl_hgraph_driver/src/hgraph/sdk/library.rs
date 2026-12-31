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

use super::key::dependency_library;
use super::toolchain::Toolchain;
use crate::hgraph::build::quoted;
use crate::hgraph::stamp::file_digest;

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
    pub(super) fn of(toolchain: &Toolchain, cache: &Path) -> Option<Kept> {
        let store = std::env::var_os(LIBRARIES).filter(|named| !named.is_empty())?;
        let place = std::path::absolute(store)
            .map_err(|error| format!("{LIBRARIES}: {error}"))
            .and_then(|store| {
                Ok(Kept::at(
                    &store,
                    &key(
                        toolchain,
                        hgl_hgraph::runtime::FILES,
                        super::entry::toolchains_root(cache)?.as_deref(),
                    )?,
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
pub(super) fn key(
    toolchain: &Toolchain,
    runtime: &[(&str, &[u8])],
    toolchains_root: Option<&Path>,
) -> Result<String, String> {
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
    dependency_headers(&mut hash, deps, toolchains_root)?;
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
pub(super) fn dependency_headers(
    hash: &mut blake3::Hasher,
    deps: &Path,
    toolchains_root: Option<&Path>,
) -> Result<(), String> {
    for part in [
        "include",
        "lib/cmake/fmt",
        "lib/cmake/spdlog",
        "lib/cmake/simdjson",
    ] {
        field(hash, part.as_bytes());
        let root = deps.join(part);
        if root
            .try_exists()
            .map_err(|error| format!("{}: {error}", root.display()))?
        {
            for (path, digest) in
                crate::hgraph::providers::dependency_files(deps, &root, toolchains_root)?
            {
                let relative = path.strip_prefix(&root).unwrap_or(&path);
                field(hash, relative.as_os_str().as_encoded_bytes());
                field(hash, digest.as_bytes());
            }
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::super::choice::Build;
    use super::super::fixtures::{lay_out, toolchain};
    use super::super::identity::HGRAPH_TAG;
    use super::Toolchain;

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

    #[cfg(unix)]
    #[test]
    fn both_keys_notice_header_edits_beside_a_back_link() {
        let root = tempfile::tempdir().unwrap();
        let tool = library_inputs(root.path());
        let include = tool.hgraph.deps.join("include");
        std::os::unix::fs::symlink(".", include.join("back")).unwrap();
        let shared = || super::key(&tool, hgl_hgraph::runtime::FILES, None).unwrap();
        let local_before = tool.key();
        let shared_before = shared();
        let other_root = tempfile::tempdir().unwrap();
        let other = library_inputs(other_root.path());
        std::os::unix::fs::symlink(".", other.hgraph.deps.join("include/back")).unwrap();
        assert_eq!(
            shared_before,
            super::key(&other, hgl_hgraph::runtime::FILES, None).unwrap()
        );
        fs::write(include.join("fmt/format.h"), "second").unwrap();
        assert_ne!(local_before, tool.key());
        assert_ne!(shared_before, shared());
    }

    /// #4136: a run with the same inputs in another directory finds the
    /// library that this one kept, and a changed input never does.
    #[test]
    fn a_kept_library_is_keyed_by_contents_and_by_no_path() {
        use super::key;

        let files = hgl_hgraph::runtime::FILES;
        let [here, there] = [(); 2].map(|()| tempfile::tempdir().unwrap());
        let tool = library_inputs(here.path());
        let original = key(&tool, files, None).unwrap();
        assert_eq!(
            original,
            key(&library_inputs(there.path()), files, None).unwrap()
        );

        for path in LIBRARY_INPUTS {
            let path = here.path().join(path);
            fs::write(&path, "second").unwrap();
            assert_ne!(
                original,
                key(&tool, files, None).unwrap(),
                "{}",
                path.display()
            );
            fs::write(&path, "first").unwrap();
            assert_eq!(original, key(&tool, files, None).unwrap());
        }
        // The same bytes under another name are another header.
        let header = here.path().join(LIBRARY_INPUTS[1]);
        fs::rename(&header, header.with_file_name("other.h")).unwrap();
        assert_ne!(original, key(&tool, files, None).unwrap());
        fs::rename(header.with_file_name("other.h"), &header).unwrap();
        // The library does not link the prefix's other packages.
        fs::write(tool.hgraph.deps.join("lib/libother.so"), "").unwrap();
        assert_eq!(original, key(&tool, files, None).unwrap());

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
            assert_ne!(
                original,
                key(&changed, files, None).unwrap(),
                "change {index}"
            );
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
            assert_eq!(
                original == key(&tool, &files, None).unwrap(),
                same,
                "{name}"
            );
        }

        fs::remove_file(&tool.compiler).unwrap();
        assert!(key(&tool, files, None).is_err());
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
        let kept = super::Kept::at(&store, "key");
        let taken = root.path().join("cache/runtime");
        assert!(!kept.take(&taken));

        kept.keep(&built).unwrap();
        fs::create_dir_all(&taken).unwrap();
        fs::write(taken.join("stale"), "").unwrap();
        assert!(kept.take(&taken));
        assert!(!taken.join("stale").exists());
        let library = "lib/libhglrt.so";
        assert_eq!(fs::read_to_string(taken.join(library)).unwrap(), "library");
        assert!(!super::Kept::at(&store, "other").take(&taken));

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
            let at = |key: &str| super::Kept::at(&store, key);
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
                super::add_run_paths(&mut link, &directories);
                assert_eq!(link[written.len()..], added, "{written:?}");
            }
        }
    }
}
