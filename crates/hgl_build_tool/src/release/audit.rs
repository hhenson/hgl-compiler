//! Audit release and debug trees against the platform's packaging contract.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use super::NATIVE_LIBRARIES;
use super::licenses::is_notice;
use crate::{Result, Target};

mod binary;
mod paths;

const SDK: &str = "libexec/hgraph-sdk";
const DEPS: &str = "libexec/hgraph-deps";
const DEBUG: &str = "libexec/hgraph-debug";
const DEBUG_SOURCES: &str = "libexec/hgraph-debug/hgraph-source";
const PREFIX_LAYOUT: [&str; 2] = ["include", "lib"];
/// The hgraph tag the release's SDKs must be built from (`HGRAPH_TAG`).
const HGRAPH_TAG: &str = include_str!("../../../../HGRAPH_TAG").trim_ascii();
/// The commit that tag is locked to (`HGRAPH_COMMIT`).
const HGRAPH_COMMIT: &str = include_str!("../../../../HGRAPH_COMMIT").trim_ascii();

/// Check the stamp of the SDK as installed in the release tree.
fn pinned_stamp(sdk: &Path, build: &str) -> Result<()> {
    let path = sdk.join("hgl-sdk.txt");
    let stamp = hgl_stamp_and_path::Stamp::read(&path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    stamp
        .verify(HGRAPH_TAG, HGRAPH_COMMIT, Some(build))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if build == "Debug" {
        stamp.require("dependencies", Some("../hgraph-deps"))?;
    }
    Ok(())
}

static MACOS_DEP_LIBRARY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^lib(?:fmt|spdlog|simdjson)(?:\.[0-9]+)*\.dylib$")
        .expect("macOS dependency library name")
});
static LINUX_DEP_LIBRARY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^lib(?:fmt|spdlog|simdjson)\.so(?:\.[0-9]+)*$")
        .expect("Linux dependency library name")
});
static LINUX_SPLIT_LIBRARY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\.so(?:\.[0-9]+)*$").expect("Linux shared library name"));

fn entries(directory: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths: Vec<_> = fs::read_dir(directory)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<_>>()?;
    paths.sort_unstable();
    Ok(paths)
}

fn entries_if_present(directory: &Path) -> io::Result<Vec<PathBuf>> {
    match entries(directory) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        result => result,
    }
}

fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn libraries(sdk: &Path, deps: &Path, macos: bool) -> Result<(Vec<PathBuf>, BTreeSet<String>)> {
    let libraries: Vec<_> = entries_if_present(&sdk.join("lib"))?
        .into_iter()
        .chain(entries_if_present(&deps.join("lib"))?)
        .filter(|library| {
            let name = name(library);
            if macos {
                name.ends_with(".dylib")
            } else {
                name.contains(".so")
            }
        })
        .collect();
    let names = libraries.iter().map(|library| name(library)).collect();
    Ok((libraries, names))
}

fn require_files(root: &Path, paths: &[PathBuf]) -> Result<()> {
    for path in paths {
        if !nonempty_file(path) {
            return Err(format!("missing or empty {}", path.strip_prefix(root)?.display()).into());
        }
    }
    Ok(())
}

fn nonempty_file(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0)
}

/// The notices of what `hgl` itself carries: its own, the pins' and those of
/// the sources built into it. `scripts/package-release.sh` copies them.
const PROGRAM_NOTICES: [&str; 7] = [
    "hgl-compiler.txt",
    "hgl-core.txt",
    "hgl-spec.txt",
    "abseil.txt",
    "katex.txt",
    "mermaid.txt",
    "mermaid-third-party.txt",
];

/// Requires the program and each of its notices.
fn require_program(root: &Path, hgl: &Path, licenses: &Path) -> Result<()> {
    let mut required = vec![hgl.to_path_buf()];
    required.extend(PROGRAM_NOTICES.map(|file| licenses.join(file)));
    require_files(root, &required)
}

fn require_headers(root: &Path, directory: &Path) -> Result<()> {
    let has_header = walkdir::WalkDir::new(directory)
        .follow_links(true)
        .min_depth(1)
        .into_iter()
        .filter_map(std::result::Result::ok)
        .any(|entry| {
            let path = entry.path();
            path.extension()
                .is_some_and(|ext| ext == "h" || ext == "hpp")
                && nonempty_file(path)
        });
    if !has_header {
        return Err(format!(
            "missing or empty headers in {}",
            directory.strip_prefix(root)?.display()
        )
        .into());
    }
    Ok(())
}

fn require_sdk(root: &Path, sdk: &Path, deps: &Path) -> Result<()> {
    require_files(
        root,
        &[
            sdk.join("hgl-sdk.txt"),
            sdk.join("lib/cmake/hgraph/hgraphConfig.cmake"),
            deps.join("include/simdjson.h"),
        ],
    )?;
    for directory in ["include/fmt", "include/spdlog"] {
        require_headers(root, &deps.join(directory))?;
    }
    Ok(())
}

fn notices(licenses: &Path, description: &str) -> Result<()> {
    for library in NATIVE_LIBRARIES {
        let files = entries_if_present(&licenses.join(library))?;
        if !files
            .iter()
            .any(|path| nonempty_file(path) && is_notice(path.file_name().unwrap_or_default()))
        {
            return Err(
                format!("missing or empty license notice for {description}{library}").into(),
            );
        }
    }
    Ok(())
}

fn require_libraries(names: &BTreeSet<String>, required: &[&str], description: &str) -> Result<()> {
    for prefix in required {
        if !names.iter().any(|name| name.starts_with(prefix)) {
            return Err(format!("missing {description}{prefix} shared library").into());
        }
    }
    Ok(())
}

fn canonical_libraries(libraries: &[PathBuf]) -> io::Result<BTreeSet<PathBuf>> {
    libraries.iter().map(|path| path.canonicalize()).collect()
}

/// Check the release's layout, architecture, relocatability and system libraries.
pub(crate) fn verify(bundle: &Path, forbidden: &[PathBuf], target: Target) -> Result<()> {
    let bundle = bundle.canonicalize()?;
    let hgl = bundle.join("bin/hgl");
    let sdk = bundle.join(SDK);
    let deps = bundle.join(DEPS);
    let licenses = bundle.join("licenses");
    require_sdk(&bundle, &sdk, &deps)?;
    require_program(&bundle, &hgl, &licenses)?;
    pinned_stamp(&sdk, "Release")?;
    notices(&licenses, "")?;

    let macos = matches!(target, Target::Macos);
    let (libraries, names) = libraries(&sdk, &deps, macos)?;
    require_libraries(
        &names,
        &[
            "libhgraph_runtime",
            "libhgraph_wiring",
            "libfmt",
            "libspdlog",
            "libsimdjson",
        ],
        "",
    )?;
    if entries(&deps)?
        .iter()
        .map(|path| name(path))
        .ne(PREFIX_LAYOUT)
    {
        return Err("unexpected dependency prefix contents".into());
    }
    let library_name = if macos {
        &MACOS_DEP_LIBRARY
    } else {
        &LINUX_DEP_LIBRARY
    };
    for library in entries(&deps.join("lib"))? {
        let name = name(&library);
        if name != "cmake" && !library_name.is_match(&name) {
            return Err(format!("unexpected dependency library: {name}").into());
        }
    }
    if !macos
        && binary::LINUX_SYSTEM_LIBRARIES
            .iter()
            .any(|name| names.contains(*name))
    {
        return Err("system C or C++ runtime bundled on Linux".into());
    }

    paths::verify_paths(&bundle, forbidden, None)?;
    let libraries = canonical_libraries(&libraries)?;
    for binary in std::iter::once(&hgl).chain(&libraries) {
        if macos {
            binary::verify_macos(&bundle, binary, &names)?;
        } else {
            binary::verify_elf(&bundle, binary, &names)?;
        }
    }
    for library in &libraries {
        binary::verify_split(&bundle, library, macos)?;
    }
    println!("Verified {}", name(&bundle));
    Ok(())
}

fn release_inputs(release: &Path, macos: bool) -> Result<Vec<(&'static str, Vec<PathBuf>)>> {
    let mut inputs = Vec::new();
    let mut failures = Vec::new();
    for (directory, required) in [
        (
            "libexec/hgraph-sdk/lib",
            &["libhgraph_runtime", "libhgraph_wiring"][..],
        ),
        (
            "libexec/hgraph-deps/lib",
            &["libfmt", "libspdlog", "libsimdjson"][..],
        ),
    ] {
        let libraries: Vec<_> = entries_if_present(&release.join(directory))?
            .into_iter()
            .filter(|path| {
                let file = name(path);
                !path.is_symlink()
                    && path.is_file()
                    && if macos {
                        file.ends_with(".dylib")
                    } else {
                        LINUX_SPLIT_LIBRARY.is_match(&file)
                    }
            })
            .collect();
        let names = libraries.iter().map(|path| name(path)).collect();
        if let Err(error) =
            require_libraries(&names, required, &format!("Release input in {directory}: "))
        {
            failures.push(error.to_string());
        }
        inputs.push((directory, libraries));
    }
    if !failures.is_empty() {
        return Err(failures.join("\n").into());
    }
    Ok(inputs)
}

/// Check debug builds and match the released optimised binary's symbol files.
pub(crate) fn verify_debug(
    tree: &Path,
    release: &Path,
    forbidden: &[PathBuf],
    target: Target,
) -> Result<()> {
    let tree = tree.canonicalize()?;
    let release = release.canonicalize()?;
    let macos = matches!(target, Target::Macos);
    let release_libraries = release_inputs(&release, macos)?;
    let debug = tree.join(DEBUG);
    let sdk = debug.join("hgraph-sdk");
    let deps = debug.join("hgraph-deps");
    let sources = tree.join(DEBUG_SOURCES);
    require_sdk(&tree, &sdk, &deps)?;
    require_files(
        &tree,
        &[
            sdk.join("share/licenses/hgraph/LICENSE"),
            sources.join("src/hgraph/runtime/node.cpp"),
        ],
    )?;
    require_headers(&tree, &sources.join("include/hgraph"))?;
    pinned_stamp(&sdk, "Debug")?;
    notices(&debug.join("licenses"), "the debug ")?;
    if entries(&deps)?
        .iter()
        .map(|path| name(path))
        .ne(PREFIX_LAYOUT)
    {
        return Err("unexpected debug dependency prefix contents".into());
    }

    let (libraries, names) = libraries(&sdk, &deps, macos)?;
    require_libraries(
        &names,
        &[
            "libhgraph_runtime",
            "libhgraph_wiring",
            "libfmtd",
            "libspdlogd",
            "libsimdjson",
        ],
        "the debug ",
    )?;
    let mut failures = Vec::new();
    for library in canonical_libraries(&libraries)? {
        let relative = library.strip_prefix(&tree)?;
        let linked = if macos {
            binary::verify_load_paths(&tree, &library, &names)
        } else {
            binary::verify_elf(&tree, &library, &names)
        };
        if let Err(error) = linked {
            failures.push(error.to_string());
        }
        if macos {
            let directory = library.parent().ok_or("missing library directory")?;
            if let Some(dsym) = binary::dsym_of(&library, directory)? {
                failures.extend(binary::dsym_problems(&dsym, &tree)?);
            } else {
                failures.push(format!("{} has no dSYM of its UUID", relative.display()));
            }
        } else {
            failures.extend(binary::elf_debug_problems(&library, relative)?);
        }
    }
    for (directory, libraries) in release_libraries {
        for library in libraries {
            let relative = library.strip_prefix(&release)?.display();
            if macos {
                if let Some(dsym) = binary::dsym_of(&library, &tree.join(directory))? {
                    failures.extend(binary::dsym_problems(&dsym, &tree)?);
                } else {
                    failures.push(format!("no dSYM of {relative}'s UUID"));
                }
                continue;
            }
            let Some(link) = binary::debug_link(&library)? else {
                failures.push(format!("no symbol file for {relative}"));
                continue;
            };
            let symbols = tree.join(directory).join(".debug").join(link);
            if !symbols.is_file() {
                failures.push(format!("no symbol file for {relative}"));
                continue;
            }
            let symbol_path = symbols.strip_prefix(&tree)?;
            if binary::build_id(&symbols)? != binary::build_id(&library)? {
                failures.push(format!(
                    "{} is not {relative}'s build",
                    symbol_path.display()
                ));
            }
            failures.extend(binary::elf_debug_problems(&symbols, symbol_path)?);
        }
    }
    if let Err(error) = paths::verify_paths(&tree, forbidden, Some(Path::new(DEBUG_SOURCES))) {
        failures.push(error.to_string());
    }
    if !failures.is_empty() {
        return Err(failures.join("\n").into());
    }
    println!("Verified the debug tree of {}", name(&tree));
    Ok(())
}

#[test]
fn sdk_fields_are_single_literal_lines() {
    let sdk = tempfile::tempdir().unwrap();
    let check = |suffix: &str, build| {
        let text = format!("tag={HGRAPH_TAG}\ncommit={HGRAPH_COMMIT}\narrow=off\n{suffix}");
        fs::write(sdk.path().join("hgl-sdk.txt"), text).unwrap();
        pinned_stamp(sdk.path(), build).is_ok()
    };
    assert!(check("note=a;b=c", "Release"));
    for invalid in [
        "note=\0",
        "note=\r\n",
        "tag=",
        "commit=other",
        "arrow=off",
        "build-type=",
        "build-type=Release",
    ] {
        assert!(!check(invalid, "Release"), "{invalid:?}");
    }
    let debug = "dependencies=../hgraph-deps\nbuild-type=Debug";
    assert!(check(debug, "Debug"));
    assert!(!check(&format!("{debug} "), "Debug"));
    assert!(!check(&format!("{debug}\nbuild-type="), "Debug"));
}

#[test]
fn release_library_sets_are_required_independently() -> Result<()> {
    let release = tempfile::tempdir()?;
    let root = release.path();
    let sdk = root.join(SDK).join("lib");
    let deps = root.join(DEPS).join("lib");
    for (directory, libraries) in [
        (&sdk, &["libhgraph_runtime", "libhgraph_wiring"][..]),
        (&deps, &["libfmt", "libspdlog", "libsimdjson"][..]),
    ] {
        fs::create_dir_all(directory)?;
        for library in libraries {
            fs::write(directory.join(format!("{library}.so.1")), "fixture")?;
        }
    }
    assert_eq!(release_inputs(root, false)?.len(), 2);
    for (index, directory) in [&sdk, &deps].into_iter().enumerate() {
        let moved = root.join(format!("saved-{index}"));
        fs::rename(directory, &moved)?;
        fs::create_dir(directory)?;
        let error = release_inputs(root, false).unwrap_err().to_string();
        assert!(
            error.contains(&*directory.strip_prefix(root)?.to_string_lossy()),
            "{error}"
        );
        fs::remove_dir(directory)?;
        fs::rename(moved, directory)?;
    }
    for directory in [&sdk, &deps] {
        fs::remove_dir_all(directory)?;
        fs::create_dir(directory)?;
    }
    assert!(
        release_inputs(root, false)
            .unwrap_err()
            .to_string()
            .contains("Release input")
    );
    Ok(())
}

/// The release carries the text of both pins, so their licences are as
/// necessary as its own.
#[test]
fn the_program_needs_each_of_its_notices() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let (hgl, licenses) = (root.join("bin/hgl"), root.join("licenses"));
    fs::create_dir_all(root.join("bin"))?;
    fs::create_dir_all(&licenses)?;
    fs::write(&hgl, "fixture")?;
    for file in PROGRAM_NOTICES {
        fs::write(licenses.join(file), "fixture")?;
    }
    require_program(root, &hgl, &licenses)?;
    for file in ["hgl-compiler.txt", "hgl-core.txt", "hgl-spec.txt"] {
        fs::write(licenses.join(file), "")?;
        let error = require_program(root, &hgl, &licenses).unwrap_err();
        assert!(error.to_string().contains(file), "{error}");
        fs::write(licenses.join(file), "fixture")?;
    }
    Ok(())
}

#[test]
fn sdk_sources_and_notices_must_have_contents() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let sdk = root.join(SDK);
    let deps = root.join(DEPS);
    let sdk_files = [
        sdk.join("hgl-sdk.txt"),
        sdk.join("lib/cmake/hgraph/hgraphConfig.cmake"),
        deps.join("include/simdjson.h"),
        deps.join("include/fmt/base.h"),
        deps.join("include/spdlog/spdlog.h"),
    ];
    for path in &sdk_files {
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, "fixture")?;
    }
    for path in &sdk_files {
        require_sdk(root, &sdk, &deps)?;
        fs::write(path, "")?;
        let expected = if path.ends_with("base.h") || path.ends_with("spdlog.h") {
            path.parent().unwrap()
        } else {
            path
        };
        let error = require_sdk(root, &sdk, &deps).unwrap_err().to_string();
        assert!(
            error.contains(&*expected.strip_prefix(root)?.to_string_lossy()),
            "{error}"
        );
        fs::write(path, "fixture")?;
    }
    require_sdk(root, &sdk, &deps)?;
    for relative in [
        "licenses/mermaid-third-party.txt",
        "libexec/hgraph-debug/hgraph-source/src/hgraph/runtime/node.cpp",
    ] {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, "")?;
        let error = require_files(root, std::slice::from_ref(&path))
            .unwrap_err()
            .to_string();
        assert!(error.contains(relative), "{error}");
        fs::write(&path, "fixture")?;
        require_files(root, &[path])?;
    }
    for prefix in [root.join("licenses"), root.join(DEBUG).join("licenses")] {
        for library in NATIVE_LIBRARIES {
            let path = prefix.join(library);
            fs::create_dir_all(&path)?;
            fs::write(path.join("LICENSE"), "fixture")?;
        }
        let fmt = prefix.join("fmt/LICENSE");
        fs::write(&fmt, "")?;
        assert!(
            notices(&prefix, "")
                .unwrap_err()
                .to_string()
                .contains("fmt")
        );
        fs::write(fmt, "fixture")?;
        notices(&prefix, "")?;
    }
    Ok(())
}
