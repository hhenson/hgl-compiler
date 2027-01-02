//! What the tests of several parts lay out: SDKs, releases and packages in
//! temporary directories, and the toolchains that use them.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use super::choice::{Build, Hgraph, choose};
use super::compiler::Family;
use super::identity::{HGRAPH_COMMIT, HGRAPH_TAG};
use super::toolchain::Toolchain;

/// Install a small runtime with its digest for cache readiness tests.
pub(super) fn install_fixture(directory: &Path) {
    let runtime = directory.join("runtime");
    fs::create_dir_all(runtime.join("lib")).unwrap();
    fs::write(runtime.join("lib/library"), "library").unwrap();
    fs::write(
        directory.join(super::preparation::RUNTIME_DIGEST),
        hgl_driver::digest::tree_digest(&runtime).unwrap(),
    )
    .unwrap();
}

/// The suffix of a shared library on this platform.
pub(super) const SUFFIX: &str = std::env::consts::DLL_SUFFIX;

/// Lays out in `directory` an SDK in `hgraph-sdk`, stamped as an
/// optimised build of `tag`, and a dependency prefix in `hgraph-deps`,
/// as a release's `libexec` holds them: what the choice looks for of
/// optimised libraries.
pub(super) fn lay_out(directory: &Path, tag: &str) {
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
pub(super) fn library(path: &Path, own: &str, needed: &[&str]) {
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
pub(super) fn lay_out_debug(directory: &Path, tag: &str) {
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
pub(super) fn release(debug: Option<&str>) -> tempfile::TempDir {
    let bundle = tempfile::tempdir().unwrap();
    let libexec = bundle.path().join("libexec");
    lay_out(&libexec, HGRAPH_TAG);
    if let Some(tag) = debug {
        lay_out_debug(&libexec.join("hgraph-debug"), tag);
    }
    bundle
}

/// `path` resolved, as the choice gives its paths.
pub(super) fn real(path: PathBuf) -> PathBuf {
    fs::canonicalize(path).unwrap()
}

/// The choice with only `set` in the environment, and the release
/// unpacked in `bundle`, resolved as [`super::choice::bundle`] gives it.
pub(super) fn chosen_with(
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

impl Toolchain {
    /// The key for a test fixture whose inputs are all accessible.
    pub(super) fn key(&self) -> String {
        self.try_key(&self.hgraph.sdk.with_file_name("cache"))
            .unwrap()
    }
}

/// A toolchain of `build`'s libraries in `libexec`, for a debug build
/// where `debug` says.
pub(super) fn toolchain(libexec: &Path, build: Build, debug: bool) -> Toolchain {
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
