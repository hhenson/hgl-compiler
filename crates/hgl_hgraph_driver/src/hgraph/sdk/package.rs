//! Whether a directory of hgraph's libraries built for debugging can be
//! linked whole, before a debug build takes it ([`super::choice::choose`]).
//!
//! A debug build configures from four CMake packages and links what they
//! import: hgraph's in the SDK, and fmt's, spdlog's and simdjson's in the
//! dependency prefix. A package that is missing, or a library one imports
//! that is missing or cut short, would fail the build, or let CMake find the
//! package in another prefix and link a second copy of a library beside the
//! first; a library that needs one of the others under a name neither
//! prefix holds, or holds as another library, would build a program that
//! cannot start, or starts with the wrong one. So every one of them is
//! looked at first, and the SDK's `hgl-sdk.txt` must say it was built for
//! debugging.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use hgl_stamp_and_path::Stamp;
use object::read::elf::{ElfFile, FileHeader};
use object::read::macho::{LoadCommandVariant, MachHeader, MachOFile};
use object::{FileKind, Object, ObjectSection, ObjectSegment, ReadRef};

use super::choice::DEBUG_HOLDS;

/// Each prefix, package, installed export stem and required library
/// targets of the pinned SDK (`runtime/hgraph/CMakeLists.txt`).
const PACKAGES: [(&str, &str, &str, &[&str]); 4] = [
    (
        "hgraph-sdk",
        "hgraph",
        "hgraphTargets",
        &["hgraph::runtime", "hgraph::wiring"],
    ),
    ("hgraph-deps", "fmt", "fmt-targets", &["fmt::fmt"]),
    (
        "hgraph-deps",
        "spdlog",
        "spdlogConfigTargets",
        &["spdlog::spdlog"],
    ),
    (
        "hgraph-deps",
        "simdjson",
        "simdjsonTargets",
        &["simdjson::simdjson"],
    ),
];

/// The libraries of hgraph's own package that a build links.
const HGRAPH_LIBRARIES: [&str; 2] = ["libhgraph_runtime", "libhgraph_wiring"];

/// The start of the name of each library of the four packages, which one
/// of them needs from the two prefixes, whatever its build calls it
/// (`libfmtd` for a debug build of fmt).
const FAMILY: [&str; 4] = ["libhgraph", "libfmt", "libspdlog", "libsimdjson"];

/// The directories of the two prefixes the libraries are in.
const LIBRARY_DIRECTORIES: [&str; 2] = ["hgraph-sdk/lib", "hgraph-deps/lib"];

/// The hgl version the archive's debug libraries and symbol files belong to.
pub(super) const VERSION_STAMP: &str = "hgl-debug.txt";

/// Whether this package belongs to the release of hgl using it.
pub(super) fn version_matches(directory: &Path) -> Result<(), String> {
    let text = match fs::read_to_string(directory.join(VERSION_STAMP)) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("cannot read its `{VERSION_STAMP}`: {error}")),
    };
    let version = text.trim();
    let hgl = env!("CARGO_PKG_VERSION");
    if version.is_empty() {
        return Err(format!(
            "holds no `{VERSION_STAMP}` identifying its hgl version"
        ));
    }
    if version != hgl {
        return Err(format!(
            "is for hgl {}, and this hgl is {hgl}",
            version.escape_debug()
        ));
    }
    Ok(())
}

/// Whether a debug build can take `directory` as hgraph's libraries built
/// for debugging: what the check could not read of it, each as a note for
/// the line `hgl` prints; or what is wrong with it, as words that follow
/// "which". The first wrong thing found is said, of a path relative to
/// `directory`.
pub(super) fn usable(
    directory: &Path,
    stamp: &std::io::Result<Stamp>,
) -> Result<Vec<String>, String> {
    if let Some(part) = DEBUG_HOLDS
        .iter()
        .find(|part| !directory.join(part).exists())
    {
        return Err(format!("holds no `{part}`"));
    }
    let stamp = stamp.as_ref().map_err(|problem| {
        if problem.kind() == ErrorKind::NotFound {
            "holds no `hgraph-sdk/hgl-sdk.txt`, which says how the SDK was built".to_owned()
        } else {
            format!("cannot read `hgraph-sdk/hgl-sdk.txt` ({problem})")
        }
    })?;
    match stamp.value("build-type") {
        Some("Debug") => {}
        Some(other) => {
            return Err(format!(
                "is not built for debugging: its `hgraph-sdk/hgl-sdk.txt` says `build-type={}`",
                other.escape_debug()
            ));
        }
        None => {
            return Err(
                "is not built for debugging: its `hgraph-sdk/hgl-sdk.txt` names no build type, \
                 as an optimised build's does"
                    .to_string(),
            );
        }
    }
    // Every package and the files it imports are looked for before any
    // library is read: what is missing is said before what is cut short.
    let mut libraries = Vec::new();
    for (prefix, name, export, targets) in PACKAGES {
        libraries.extend(package(directory, prefix, name, export, targets)?);
    }
    let imports = libraries
        .into_iter()
        .map(|file| (file.shown, read(&file.path)));
    let [sdk, deps] = LIBRARY_DIRECTORIES.map(|part| {
        directory
            .join(part)
            .canonicalize()
            .map_err(|error| format!("cannot resolve `{part}`: {error}"))
    });
    let dirs = [sdk?, deps?];
    check_libraries(imports, &|name| {
        for (part, dir) in LIBRARY_DIRECTORIES.iter().zip(&dirs) {
            let candidate = dir.join(name);
            if !candidate.is_file() {
                continue;
            }
            // The first file wins even if it is a link. Its destination
            // must be in one of the two library directories (#3454).
            let shown = format!("{part}/{name}");
            let path = candidate
                .canonicalize()
                .map_err(|error| format!("cannot resolve `{shown}`: {error}"))?;
            if !dirs.iter().any(|dir| path.parent() == Some(dir)) {
                return Err(format!(
                    "holds a loader link `{shown}` which resolves outside both library directories"
                ));
            }
            return Ok(Some((shown, read(&path))));
        }
        Ok(None)
    })
}

/// Where a needed name's library is in one of the prefixes, as it is
/// shown, and what reading it gave.
type Found<'a> = &'a dyn Fn(&str) -> Result<Option<(String, Read)>, String>;

/// Check each import and follow the files the loader will actually open.
/// A loader name can denote a separate file with the same name in its
/// headers but different dependencies (#3454). Look up each name once,
/// even in a cycle, without skipping any of the original imports.
fn check_libraries(
    imports: impl IntoIterator<Item = (String, Read)>,
    found: Found,
) -> Result<Vec<String>, String> {
    let mut imports = imports.into_iter();
    let mut pending = VecDeque::new();
    let mut checked = HashSet::new();
    let mut notes = Vec::new();
    while let Some((shown, library)) = pending.pop_front().or_else(|| imports.next()) {
        let names = match library {
            Read::Whole(names) => names,
            Read::Unread => {
                let note = format!("`{shown}` is of a form this check does not read");
                if !notes.contains(&note) {
                    notes.push(note);
                }
                continue;
            }
            Read::Broken(why) => {
                return Err(format!(
                    "holds `{shown}`, which is not a whole library: {why}"
                ));
            }
        };
        let loaded = names.own.iter().map(|name| (name, "a program loads as"));
        let needed = names.needed.iter().map(|name| (name, "needs"));
        for (name, what) in loaded.chain(needed) {
            if !FAMILY.iter().any(|family| name.starts_with(family))
                || !checked.insert(name.clone())
            {
                continue;
            }
            let Some((path, library)) = found(name)? else {
                return Err(format!(
                    "holds `{shown}`, which {what} `{name}`, and neither `{}` nor `{}` holds it",
                    LIBRARY_DIRECTORIES[0], LIBRARY_DIRECTORIES[1]
                ));
            };
            match &library {
                Read::Broken(why) => {
                    return Err(format!(
                        "holds `{shown}`, which {what} `{name}`, and `{path}` is not a whole library: {why}"
                    ));
                }
                Read::Whole(Names { own: Some(own), .. }) if own != name => {
                    return Err(format!(
                        "holds `{shown}`, which {what} `{name}`, and `{path}` is `{own}`"
                    ));
                }
                _ => pending.push_back((path, library)),
            }
        }
    }
    Ok(notes)
}

/// A file a CMake package imports.
struct Imported {
    /// The target whose generated import check lists the file.
    target: String,
    /// Its path relative to the directory of libraries, `/` between its
    /// parts as the package writes them.
    shown: String,
    /// Its path.
    path: PathBuf,
}

/// Check the package layout before configure. CMake itself checks the
/// version the companion file accepts and evaluates the target properties.
fn package(
    directory: &Path,
    prefix: &str,
    name: &str,
    export: &str,
    targets: &[&str],
) -> Result<Vec<Imported>, String> {
    let relative = format!("{prefix}/lib/cmake/{name}");
    let package = directory.join(&relative);
    let configs = [format!("{name}Config"), format!("{name}-config")];
    let mut present: Vec<_> = configs
        .into_iter()
        .filter(|stem| package.join(format!("{stem}.cmake")).is_file())
        .collect();
    if present.is_empty() {
        return Err(format!("holds no CMake package `{name}` in `{relative}`"));
    }
    // As in runtime/hgraph/CMakeLists.txt, resolve the prefix itself,
    // then compare against the literal directories below it (#3454).
    let lib = directory
        .join(prefix)
        .canonicalize()
        .map_err(|error| format!("cannot resolve `{prefix}`: {error}"))?
        .join("lib");
    if package.canonicalize().as_deref().ok() != Some(&lib.join("cmake").join(name)) {
        return Err(format!(
            "holds a CMake package `{name}` that resolves outside `{relative}`"
        ));
    }
    // A whole package has the version file of the config CMake loads. The
    // runtime and the probe ask for hgraph at no version, so CMake takes the
    // first config and would not miss its version file: this check alone
    // refuses a package cut short there. hgraph's package asks for the
    // dependencies at exact versions, for which CMake takes a config that
    // has a version file.
    if name == "hgraph" {
        present.truncate(1);
    }
    if !present.iter().any(|stem| {
        ["-version", "Version"]
            .iter()
            .any(|suffix| package.join(format!("{stem}{suffix}.cmake")).is_file())
    }) {
        return Err(format!(
            "holds no version file for `{name}` in `{relative}`"
        ));
    }
    if !package.join(format!("{export}.cmake")).is_file() {
        return Err(format!("holds no CMake export `{relative}/{export}.cmake`"));
    }
    let mut imported = export_imports(&package, directory, prefix, export);
    if imported.is_empty() {
        return Err(format!(
            "holds a CMake package `{name}` in `{relative}` that imports no library"
        ));
    }
    // A stray export cannot supply another target's import. Still check
    // all the files listed in the package, including additional targets.
    for &target in targets {
        if !imported.iter().any(|file| file.target == target) {
            return Err(format!(
                "holds a CMake package `{name}` in `{relative}` that imports no library for `{target}`"
            ));
        }
    }
    if name == "hgraph"
        && let Some(missing) = HGRAPH_LIBRARIES.iter().find(|library| {
            !imported.iter().any(|file| {
                file.path
                    .file_name()
                    .is_some_and(|file| file.to_string_lossy().starts_with(*library))
            })
        })
    {
        return Err(format!(
            "holds a CMake package `hgraph` in `{relative}` that imports no `{missing}`"
        ));
    }
    // The pinned simdjson-config.cmake also includes this export when
    // installed. Its fragments alone do not activate it (#3454).
    if name == "simdjson" && package.join("simdjson_staticTargets.cmake").is_file() {
        imported.extend(export_imports(
            &package,
            directory,
            prefix,
            "simdjson_staticTargets",
        ));
    }
    for Imported { shown, path, .. } in &imported {
        if !path.is_file() {
            return Err(format!(
                "lacks `{shown}`, which its CMake package `{name}` imports"
            ));
        }
        if !path
            .canonicalize()
            .is_ok_and(|path| path.parent() == Some(&lib))
        {
            return Err(format!(
                "imports `{shown}`, which resolves outside `{prefix}/lib`"
            ));
        }
    }
    Ok(imported)
}

/// CMake's `file(GLOB)` folds both the pattern and the name on macOS
/// and Windows, even on case-sensitive volumes. Export names are ASCII.
fn matches_fragment(name: &str, prefix: &str, ignore_case: bool) -> bool {
    let matches = |name: &str, prefix: &str| name.starts_with(prefix) && name.ends_with(".cmake");
    if ignore_case {
        matches(&name.to_ascii_lowercase(), &prefix.to_ascii_lowercase())
    } else {
        matches(name, prefix)
    }
}

/// The installed `<export>.cmake` loads only `<export>-*.cmake`. An
/// unrelated backup cannot supply an import or invalidate one (#3454).
fn export_imports(package: &Path, directory: &Path, prefix: &str, export: &str) -> Vec<Imported> {
    let fragment = format!("{export}-");
    let ignore_case = cfg!(any(target_os = "macos", windows));
    let mut files: Vec<PathBuf> = fs::read_dir(package)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name().is_some_and(|name| {
                matches_fragment(&name.to_string_lossy(), &fragment, ignore_case)
            })
        })
        .collect();
    files.sort();
    let mut imported = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).unwrap_or_default();
        for line in text.lines() {
            // CMake 3.24 and later write the first; earlier, the second.
            let line = line.trim_start();
            let Some((target, paths)) = line
                .strip_prefix("list(APPEND _cmake_import_check_files_for_")
                .or_else(|| line.strip_prefix("list(APPEND _IMPORT_CHECK_FILES_FOR_"))
                .and_then(|rest| rest.split_once(char::is_whitespace))
            else {
                continue;
            };
            for quoted in paths.split('"').skip(1).step_by(2) {
                if let Some(relative) = quoted.strip_prefix("${_IMPORT_PREFIX}/") {
                    let path = relative
                        .split('/')
                        .fold(directory.join(prefix), |path, part| path.join(part));
                    imported.push(Imported {
                        target: target.to_string(),
                        shown: format!("{prefix}/{relative}"),
                        path,
                    });
                }
            }
        }
    }
    imported
}

/// What a library's headers say of it: the name it is loaded by and the
/// names it needs loaded beside it, ELF's `DT_SONAME` and `DT_NEEDED`, or
/// the last parts of Mach-O's `LC_ID_DYLIB` and dylib load commands'.
#[derive(Debug, Default, PartialEq, Eq)]
struct Names {
    /// The name it is loaded by.
    own: Option<String>,
    /// The names it needs.
    needed: Vec<String>,
}

/// What became of reading a library.
#[derive(Debug, PartialEq, Eq)]
enum Read {
    /// It is an ELF or Mach-O shared library whose headers parse whole,
    /// none of its sections or segments running past its end.
    Whole(Names),
    /// It is of a form this check knows and does not read, a static archive
    /// or a universal Mach-O: a build may link it all the same.
    Unread,
    /// It cannot be linked: empty, of no form known, or ELF or Mach-O cut
    /// short, with why.
    Broken(String),
}

/// Reads the library at `path`: its headers and tables, and nothing of
/// its code.
fn read(path: &Path) -> Read {
    let opened = fs::File::open(path).and_then(|file| Ok((file.metadata()?.len(), file)));
    let (length, file) = match opened {
        Ok(opened) => opened,
        Err(error) => return Read::Broken(error.to_string()),
    };
    if length == 0 {
        return Read::Broken("it is empty".to_string());
    }
    // A `ReadCache` reads the file where the parser asks, and keeps it.
    let cache = object::ReadCache::new(file);
    match FileKind::parse(&cache) {
        Ok(FileKind::Elf32 | FileKind::Elf64 | FileKind::MachO32 | FileKind::MachO64) => {}
        Ok(_) => return Read::Unread,
        // Too short to say what it is, or no form known: cut short, say.
        Err(error) => return Read::Broken(format!("its form is not known: {error}")),
    }
    let parsed = match object::File::parse(&cache) {
        Ok(parsed) => parsed,
        Err(error) => return Read::Broken(error.to_string()),
    };
    let past_end =
        |(offset, size): (u64, u64)| offset.checked_add(size).is_none_or(|end| end > length);
    let cut_short = parsed
        .sections()
        .filter_map(|section| section.file_range())
        .chain(parsed.segments().map(|segment| segment.file_range()))
        .any(past_end);
    if cut_short {
        return Read::Broken(format!("it ends at byte {length}, before its last section"));
    }
    let names = match &parsed {
        object::File::Elf32(file) => elf_names(file),
        object::File::Elf64(file) => elf_names(file),
        object::File::MachO32(file) => macho_names(file),
        object::File::MachO64(file) => macho_names(file),
        _ => return Read::Unread,
    };
    match names {
        Ok(names) => Read::Whole(names),
        Err(error) => Read::Broken(error.to_string()),
    }
}

/// The names of an ELF library's dynamic section.
fn elf_names<'data, Elf: FileHeader, R: ReadRef<'data>>(
    file: &ElfFile<'data, Elf, R>,
) -> object::Result<Names> {
    let table = file
        .elf_section_table()
        .dynamic_table(file.endian(), file.data())?;
    let mut names = Names::default();
    for entry in &table {
        let text = || -> object::Result<String> {
            Ok(String::from_utf8_lossy(table.string(entry)?).into_owned())
        };
        if entry.tag == object::elf::DT_NEEDED {
            names.needed.push(text()?);
        } else if entry.tag == object::elf::DT_SONAME {
            names.own = Some(text()?);
        }
    }
    Ok(names)
}

/// The names of a Mach-O library's dylib load commands: each install
/// name's last part, as its file is named beside the others.
fn macho_names<'data, Mach: MachHeader, R: ReadRef<'data>>(
    file: &MachOFile<'data, Mach, R>,
) -> object::Result<Names> {
    let endian = file.endian();
    let last = |name: &[u8]| {
        let name = String::from_utf8_lossy(name);
        name.rsplit('/').next().unwrap_or_default().to_string()
    };
    let mut names = Names::default();
    let mut commands = file.macho_load_commands()?;
    while let Some(command) = commands.next()? {
        match command.variant()? {
            LoadCommandVariant::IdDylib(dylib) => {
                names.own = Some(last(command.string(endian, dylib.dylib.name)?));
            }
            LoadCommandVariant::Dylib(dylib) => {
                names
                    .needed
                    .push(last(command.string(endian, dylib.dylib.name)?));
            }
            _ => {}
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::super::choice::Build;
    use super::super::fixtures::{SUFFIX, chosen_with, library, real, release};
    use super::super::identity::{HGRAPH_COMMIT, HGRAPH_TAG};
    use super::{Found, Names, Read, check_libraries, read};

    #[test]
    fn cmake_glob_case_applies_to_both_ends_of_the_fragment_name() {
        for (name, sensitive, insensitive) in [
            ("simdjsonTargets-debug.cmake", true, true),
            ("SIMDJSONtargets-debug.cmake", false, true),
            ("simdjsonTargets-debug.CMAKE", false, true),
            ("simdjsonTargets.cmake", false, false),
            ("simdjsonTargets-debug.cmake.bak", false, false),
        ] {
            let matches =
                |ignore_case| super::matches_fragment(name, "simdjsonTargets-", ignore_case);
            assert_eq!(matches(false), sensitive, "{name}");
            assert_eq!(matches(true), insensitive, "{name}");
        }
    }

    fn needs_problem(shown: &str, names: Names, found: Found) -> Option<String> {
        check_libraries([(shown.to_string(), Read::Whole(names))], found).err()
    }

    /// What reading a whole library loaded by `own` gives.
    fn named(own: &str) -> Read {
        Read::Whole(Names {
            own: Some(own.to_string()),
            needed: Vec::new(),
        })
    }

    #[test]
    fn a_library_needing_one_whose_file_is_broken_cannot_start() {
        // `libfmtd.so.12.1.0` whole, and `libfmtd.so.12`, which the
        // loader loads, cut short.
        let found = |name: &str| {
            let read = if name == "libfmtd.so.12" {
                Read::Broken("it is empty".to_string())
            } else {
                named(name)
            };
            Ok(Some((format!("hgraph-deps/lib/{name}"), read)))
        };
        assert_eq!(
            needs_problem("hgraph-sdk/lib/libhgraph_runtime.so", runtime(), &found),
            Some(
                "holds `hgraph-sdk/lib/libhgraph_runtime.so`, which needs `libfmtd.so.12`, and \
                 `hgraph-deps/lib/libfmtd.so.12` is not a whole library: it is empty"
                    .to_string()
            )
        );
    }

    /// The names of a library of the runtime, needing two of the
    /// dependencies and the system's C library.
    fn runtime() -> Names {
        Names {
            own: Some("libhgraph_runtime.so".to_string()),
            needed: ["libfmtd.so.12", "libspdlogd.so.1.17", "libc.so.6"]
                .map(str::to_string)
                .to_vec(),
        }
    }

    #[test]
    fn a_loader_lookup_does_not_replace_the_import_check_or_vice_versa() {
        // #3454: runtime loads spdlog before we reach spdlog's own import.
        // Either file can need a missing fmt despite the same SONAME.
        let spdlog = "libspdlogd.so.1.17";
        let library = |fmt: &str| {
            Read::Whole(Names {
                own: Some(spdlog.to_string()),
                needed: vec![fmt.to_string()],
            })
        };
        let installed = "libfmtd.so.12";
        let missing = "libfmtd.so.11";
        for (loaded, imported, broken) in [
            (missing, installed, spdlog),
            (installed, missing, "libspdlogd.so.1.17.0"),
        ] {
            let imports = [
                ("runtime".to_string(), Read::Whole(runtime())),
                (format!("hgraph-deps/lib/{spdlog}.0"), library(imported)),
            ];
            let found = |name: &str| {
                if name == missing {
                    return Ok(None);
                }
                let read = if name == spdlog {
                    library(loaded)
                } else {
                    named(name)
                };
                Ok(Some((format!("hgraph-deps/lib/{name}"), read)))
            };
            let error = check_libraries(imports, &found).unwrap_err();
            assert!(
                error.contains(&format!(
                    "`hgraph-deps/lib/{broken}`, which needs `{missing}`"
                )),
                "{error}"
            );
        }
    }

    #[test]
    fn a_library_needing_one_neither_prefix_holds_cannot_start() {
        // The debug SDK beside the release's optimised dependencies.
        let found = |name: &str| {
            Ok((name != "libfmtd.so.12").then(|| (format!("hgraph-deps/lib/{name}"), named(name))))
        };
        assert_eq!(
            needs_problem("hgraph-sdk/lib/libhgraph_runtime.so", runtime(), &found),
            Some(
                "holds `hgraph-sdk/lib/libhgraph_runtime.so`, which needs `libfmtd.so.12`, and \
                 neither `hgraph-sdk/lib` nor `hgraph-deps/lib` holds it"
                    .to_string()
            )
        );
    }

    #[test]
    fn a_library_needing_one_another_library_stands_in_for_is_found_out() {
        // `libfmtd.so.12` a link to an optimised fmt.
        let found = |name: &str| {
            let own = if name == "libfmtd.so.12" {
                "libfmt.so.12"
            } else {
                name
            };
            Ok(Some((format!("hgraph-deps/lib/{name}"), named(own))))
        };
        assert_eq!(
            needs_problem("hgraph-sdk/lib/libhgraph_runtime.so", runtime(), &found),
            Some(
                "holds `hgraph-sdk/lib/libhgraph_runtime.so`, which needs `libfmtd.so.12`, and \
                 `hgraph-deps/lib/libfmtd.so.12` is `libfmt.so.12`"
                    .to_string()
            )
        );
        // The system's libraries are the loader's to find.
        let whole = |name: &str| {
            Ok((name != "libc.so.6").then(|| (format!("hgraph-deps/lib/{name}"), named(name))))
        };
        assert_eq!(needs_problem("x", runtime(), &whole), None);
        // A debug fmt's file a link to an optimised one: a program linking
        // it would load the optimised fmt beside the debug one.
        let linked = Names {
            own: Some("libfmt.so.12".to_string()),
            needed: vec!["libc.so.6".to_string()],
        };
        let debug_only = |name: &str| {
            Ok(name
                .starts_with("libfmtd")
                .then(|| (format!("hgraph-deps/lib/{name}"), named(name))))
        };
        assert_eq!(
            needs_problem("hgraph-deps/lib/libfmtd.so.12.1.0", linked, &debug_only),
            Some(
                "holds `hgraph-deps/lib/libfmtd.so.12.1.0`, which a program loads as \
                 `libfmt.so.12`, and neither `hgraph-sdk/lib` nor `hgraph-deps/lib` holds it"
                    .to_string()
            )
        );
    }

    #[test]
    fn a_form_the_check_does_not_read_is_said_so_and_an_unknown_one_is_broken() {
        let directory = tempfile::tempdir().unwrap();
        // A static archive's magic and its first member's header.
        let archive = directory.path().join("libfmtd.a");
        let mut bytes = b"!<arch>\n".to_vec();
        bytes.extend([b' '; 60]);
        fs::write(&archive, &bytes).unwrap();
        assert_eq!(read(&archive), Read::Unread);
        let empty = directory.path().join("libfmtd.so");
        fs::write(&empty, b"").unwrap();
        assert_eq!(read(&empty), Read::Broken("it is empty".to_string()));
        // A library cut to a few bytes, too few to say what it is.
        let fragment = directory.path().join("libfmtd.so.12");
        fs::write(&fragment, b"\x7fELF\x02").unwrap();
        assert!(matches!(read(&fragment), Read::Broken(_)));
        let unknown = directory.path().join("libfmtd.so.12.1.0");
        fs::write(&unknown, b"no library at all, of no form").unwrap();
        assert!(
            matches!(read(&unknown), Read::Broken(why) if why.starts_with("its form is not known"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_library_is_read_whole_with_the_names_it_needs_and_not_when_cut_short() {
        // This test's own executable needs the system's C library.
        let executable = std::env::current_exe().unwrap();
        let Read::Whole(names) = read(&executable) else {
            panic!("{executable:?} is not read whole");
        };
        assert!(
            names
                .needed
                .iter()
                .any(|name| name.starts_with("libc.so") || name.starts_with("libSystem")),
            "{names:?}"
        );
        let directory = tempfile::tempdir().unwrap();
        let short = directory.path().join("short");
        let whole = fs::read(&executable).unwrap();
        fs::write(&short, &whole[..whole.len() / 2]).unwrap();
        assert!(matches!(read(&short), Read::Broken(_)));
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

    /// A version problem passes over the package from either source, even
    /// when the rest of the package matches the current hgraph tag.
    fn check_debug_version_fallback(update_stamp: impl FnOnce(&Path), reason: &str) {
        let bundle = release(Some(HGRAPH_TAG));
        let named = bundle.path().join("libexec/hgraph-debug");
        update_stamp(&named.join(super::VERSION_STAMP));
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
}
