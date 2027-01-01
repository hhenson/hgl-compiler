//! The providers of the program's own native functions and adaptors in a build
//! (LIB-15, NATIVE-4, NATIVE-7): the header and the source a library's author keeps
//! under `native/hgraph/` beside its manifest.
//!
//! The transpiler says what each header has to hold and writes the calls
//! (`hgl_hgraph::Native`). This module holds the author's files to it, in
//! two steps. Before any C++ is compiled, each header is compared byte for
//! byte with what the declarations give (LIB-15f). Before anything is linked, each
//! source's object is asked for the functions its author defines, so that
//! what is missing is said of the HGL declaration and not in the linker's
//! words. Nothing here writes outside the build's workspace.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use hgl_diagnostics::Location;
use hgl_driver::tree::{SourcePath, SourceTrees, Tree, TreeKind};
use hgl_hgraph::provider::{Committed, Defined, FORMAT, Function, marked, no_provider};
use hgl_hgraph::{GENERATED_HEADER, Native, Output};
use hgl_source::SourceMap;
use object::{Object as _, ObjectSymbol as _};
use walkdir::WalkDir;

use super::build::{LOCK, write_if_changed};
use super::clean::is_output;
use super::prepare::DIRECTORY;
use super::sdk;
use super::stamp::{PreviousBuild, file_digest};
use crate::case_outcome::place;

/// The directory of this target's providers in `tree`, as an absolute path:
/// the generated code names it from another directory.
fn directory(tree: &Tree) -> PathBuf {
    let tree = std::path::absolute(&tree.directory).unwrap_or_else(|_| tree.directory.clone());
    DIRECTORY.iter().fold(tree, |path, part| path.join(part))
}

/// Where the provider of a native function declared at `at` is kept, or why
/// it has none (`hgl_hgraph::provider::ProviderRoot`).
pub(super) fn root(trees: &SourceTrees, at: Location) -> Root {
    trees.tree(at.file).map_or_else(|| no_provider(at), kept)
}

/// [`root`] for a declaration in `tree`.
fn kept(tree: &Tree) -> Root {
    // `hgl prepare` reads the roots a build reads, so nothing writes a
    // header for one of these.
    if tree.kind == TreeKind::Tests {
        return Err("declared under the manifest's `tests`, for which no provider is prepared");
    }
    directory(tree)
        .into_os_string()
        .into_string()
        .ok()
        // C++ has no escape for either in the name of an included file.
        .filter(|path| !path.contains(['"', '\n']))
        .ok_or("kept in a directory whose name C++ cannot include")
}

/// What stands at `header`, the path of a provider's header, which
/// [`Providers::check_headers`] then compares
/// (`hgl_hgraph::provider::ProviderFiles`).
pub(super) fn committed(header: &str) -> Committed {
    if fs::symlink_metadata(header).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    {
        return Committed::Missing;
    }
    // Only a regular file is read: to read a pipe waits for its writer.
    regular(header)
        .ok()
        .and_then(|()| fs::read(header).ok())
        .and_then(|text| marked(&text))
        .map_or(Committed::Other, Committed::Format)
}

/// Where the provider of a source file's natives is kept, or why it has
/// none.
pub(super) type Root = Result<String, &'static str>;

/// The [`Root`] of each source file in order: a part of the build key, as
/// the manifest can change it and leave every file as it was.
pub(super) fn roots(trees: &SourceTrees) -> impl Iterator<Item = Root> {
    trees
        .by_file()
        .map(|tree| tree.map_or(Err("no manifest"), kept))
}

/// LIB-12, LIB-16: the manifest inputs to import and ownership checks.
/// A transitive library can reserve a prefix even with no source files.
pub(super) struct Names<'a> {
    /// Owner of a library module, where the tree is a library.
    pub(super) library: Option<&'a str>,
    /// Ordinary dependencies, applicable test dependencies and reserved prefixes.
    pub(super) sets: [&'a BTreeSet<String>; 3],
}

/// Keep the scopes aligned with sources, including files outside a manifest.
pub(super) fn names(trees: &SourceTrees) -> impl Iterator<Item = Names<'_>> {
    static NONE: BTreeSet<String> = BTreeSet::new();
    trees.paths().iter().map(|file| match &file.tree {
        None => Names {
            library: None,
            sets: [&NONE; 3],
        },
        Some(tree) => Names {
            library: tree.library.as_deref(),
            sets: [
                &tree.names,
                if file.tests { &tree.test_names } else { &NONE },
                &tree.uses,
            ],
        },
    })
}

/// The files under the provider directory of each tree a program is read
/// from, with a digest of each. An edit to any may change what is built.
/// What a build writes is no part of them, however a link leads to it.
#[derive(Default, PartialEq, Eq)]
pub(super) struct Files {
    roots: BTreeSet<PathBuf>,
    toolchain: Option<PathBuf>,
    scanned: ScannedFiles,
}

#[derive(Default, PartialEq, Eq)]
struct ScannedFiles {
    /// Shared library inputs use locations relative to the dependency tree.
    relative_to: Option<PathBuf>,
    /// The digest of each file, or why it has none: an editor's dangling
    /// lock file is no reason to stop, and what cannot be opened here cannot
    /// be compiled. A provider directory and each link to a file or a
    /// directory hold where they lead.
    digests: BTreeMap<PathBuf, String>,
    /// Regular handwritten files, including names reached through links.
    inputs: Vec<SourcePath>,
}

impl Files {
    /// The files of the trees in `trees`, as they are now. It fails where
    /// a file could be compiled from and not be seen here: a build that did
    /// not know it would be reused after an edit to it.
    pub(super) fn of(trees: &SourceTrees, toolchain: PathBuf) -> Result<Self, String> {
        Self::scan(trees.all().map(directory).collect(), Some(toolchain))
    }

    #[cfg(test)]
    pub(super) fn read(roots: BTreeSet<PathBuf>) -> Result<Self, String> {
        Self::scan(roots, None)
    }

    fn scan(roots: BTreeSet<PathBuf>, toolchain: Option<PathBuf>) -> Result<Self, String> {
        let mut scanned = ScannedFiles::default();
        let mut outputs = BuildOutputs::default();
        // Resolve the cache prefix for sibling ownership checks (#2543).
        // A symlink at the selected entry itself must not own its target.
        if let Some(entry) = &toolchain
            && let Some(parent) = entry.parent()
            && let Ok(root) = fs::canonicalize(parent)
        {
            outputs.selected_toolchain = entry.file_name().map(|name| root.join(name));
            outputs.toolchains_root = Some(root);
        }
        for root in roots.iter().filter(|root| root.is_dir()) {
            read_directory(
                root,
                &mut Vec::new(),
                &mut scanned,
                &mut outputs,
                "a provider's files",
            )?;
        }
        scanned
            .inputs
            .sort_by(|left, right| left.path.cmp(&right.path));
        Ok(Self {
            roots,
            toolchain,
            scanned,
        })
    }

    /// Rejects a change to the files used to key this build.
    pub(super) fn validate(&self) -> Result<(), String> {
        if !self.unchanged()? {
            return Err("a provider's files changed during the build: build again".to_string());
        }
        Ok(())
    }

    fn unchanged(&self) -> Result<bool, String> {
        Ok(*self == Self::scan(self.roots.clone(), self.toolchain.clone())?)
    }

    /// The input identities that must be protected before writing outputs.
    pub(super) fn input_paths(&self) -> impl Iterator<Item = &SourcePath> {
        self.scanned.inputs.iter()
    }

    /// Each file and its digest, in a fixed order.
    pub(super) fn digests(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.scanned
            .digests
            .iter()
            .map(|(path, digest)| (path.as_path(), digest.as_str()))
    }
}

/// SDK includes use the same input identities and output ownership as
/// providers. The toolchain key is still being computed, so there is no
/// selected cache entry yet (#2543).
pub(super) fn sdk_headers(
    root: &Path,
    toolchains_root: Option<PathBuf>,
) -> Result<BTreeMap<PathBuf, String>, String> {
    header_files(root, toolchains_root, None)
}

/// Scan dependency inputs with the same cycle pruning as SDK includes.
/// The shared library key must survive relocation of the prefix (#4136).
pub(super) fn dependency_files(
    prefix: &Path,
    root: &Path,
    toolchains_root: Option<&Path>,
) -> Result<BTreeMap<PathBuf, String>, String> {
    let base =
        fs::canonicalize(prefix).map_err(|error| format!("{}: {error}", prefix.display()))?;
    header_files(root, toolchains_root.map(Path::to_owned), Some(base))
}

fn header_files(
    root: &Path,
    toolchains_root: Option<PathBuf>,
    relative_to: Option<PathBuf>,
) -> Result<BTreeMap<PathBuf, String>, String> {
    let mut scanned = ScannedFiles {
        relative_to,
        ..ScannedFiles::default()
    };
    if !fs::symlink_metadata(root).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        read_directory(
            root,
            &mut Vec::new(),
            &mut scanned,
            &mut BuildOutputs {
                toolchains_root,
                ..BuildOutputs::default()
            },
            "SDK headers",
        )?;
    }
    Ok(scanned.digests)
}

/// Directories one inside the other, from the first to the second, by their
/// own paths with no link in them.
type Inside = (PathBuf, PathBuf);

/// A link above a root can lead back to it by ordinary descent too.
/// Only prune the current path, so each sibling alias is still scanned.
fn active(through: &[Inside], target: &Path) -> bool {
    through
        .iter()
        .any(|(from, to)| target.starts_with(from) && to.starts_with(target))
}

/// Scans what is under `directory`, which may be a link. `through`
/// is how it was reached: the directories passed before each link on the way.
///
/// A link is followed, as the compiler follows it. That is done here and not
/// by `walkdir`, which opens every directory above the first one to look for
/// a loop: it fails where one of those cannot be listed, and takes a link to
/// one for a loop, though nothing has read what is there.
fn read_directory(
    directory: &Path,
    through: &mut Vec<Inside>,
    scanned: &mut ScannedFiles,
    outputs: &mut BuildOutputs,
    what: &str,
) -> Result<(), String> {
    // An unlistable directory may hold files the compiler finds by name.
    let unseen = |path: &Path, error: &dyn std::fmt::Display| {
        format!(
            "{} may hold {what} and cannot be read: {error}",
            path.display()
        )
    };
    let real = |path: &Path| fs::canonicalize(path).map_err(|error| unseen(path, &error));
    let first = real(directory)?;
    if through.is_empty() {
        // A relative include can change when a link moves the whole root.
        scanned.digests.insert(
            directory.to_owned(),
            format!("the directory {}", scanned.location(&first)),
        );
    }
    let mut walk = WalkDir::new(directory).into_iter();
    while let Some(entry) = walk.next() {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                let path = error.path().unwrap_or(directory);
                match error.io_error() {
                    // It is gone, or in a directory nothing can be opened in.
                    Some(error) if unopened(error) && !path.is_dir() => {
                        scanned
                            .digests
                            .insert(path.to_path_buf(), error.kind().to_string());
                        continue;
                    }
                    Some(error) => return Err(unseen(path, error)),
                    // A loop, which there is none of with no link followed.
                    None => return Err(unseen(path, &error)),
                }
            }
        };
        let path = entry.path();
        // The directory itself comes first.
        if entry.depth() == 0 {
            continue;
        }
        // No link is followed below `directory`, so this is its own path.
        let resolved = first.join(path.strip_prefix(directory).unwrap_or(path));
        if entry.file_type().is_dir() {
            if active(through, &resolved) {
                walk.skip_current_dir();
            }
            continue;
        }
        if outputs.contains(&resolved) {
            continue;
        }
        let kind = if entry.path_is_symlink() {
            match fs::metadata(path) {
                Ok(found) => found.file_type(),
                Err(error) if unopened(&error) || leads_nowhere(&error) => {
                    scanned
                        .digests
                        .insert(path.to_path_buf(), error.kind().to_string());
                    continue;
                }
                Err(error) => return Err(unseen(path, &error)),
            }
        } else {
            entry.file_type()
        };
        let digest = if kind.is_dir() {
            let target = real(path)?;
            through.push((first.clone(), real(path.parent().unwrap_or(directory))?));
            if !active(through, &target) {
                read_directory(path, through, scanned, outputs, what)?;
            }
            through.pop();
            // `link/../a.hpp` is found from where the link leads, which the
            // files under it do not say.
            format!("a link to the directory {}", scanned.location(&target))
        } else if kind.is_file() {
            let content = |path: &Path| match file_digest(path) {
                Ok(hash) => Ok(hash.to_string()),
                Err(error) if unopened(&error) => Ok(error.kind().to_string()),
                Err(error) => Err(unseen(path, &error)),
            };
            if entry.path_is_symlink() {
                // A compiler may know a file by where it is and not by what
                // it holds: `#pragma once` reads two alike both.
                let target = real(path)?;
                let held = if outputs.contains(&target) {
                    // It follows from what the key holds already, and a
                    // provider's `.inputs` would take in its own digest.
                    "written by hgl".to_string()
                } else {
                    scanned.inputs.push(SourcePath::given(path.to_path_buf()));
                    content(path)?
                };
                format!("a link to the file {}, {held}", scanned.location(&target))
            } else {
                scanned.inputs.push(SourcePath::given(path.to_path_buf()));
                content(path)?
            }
        } else {
            // To open a pipe waits for its writer.
            "not a regular file".to_string()
        };
        scanned.digests.insert(path.to_path_buf(), digest);
    }
    Ok(())
}

impl ScannedFiles {
    /// Hash the location because a path need not be text.
    fn location(&self, path: &Path) -> blake3::Hash {
        let location = self
            .relative_to
            .as_ref()
            .and_then(|root| path.strip_prefix(root).ok())
            .unwrap_or(path);
        blake3::hash(location.as_os_str().as_encoded_bytes())
    }
}

/// Ownership evidence read once per locked directory during an input scan.
#[derive(Default)]
struct BuildOutputs {
    selected_toolchain: Option<PathBuf>,
    /// The configured cache's resolved `toolchains` directory, if present.
    toolchains_root: Option<PathBuf>,
    toolchains: HashMap<PathBuf, bool>,
    stamps: HashMap<PathBuf, Option<PreviousBuild>>,
}

impl BuildOutputs {
    fn previous(&mut self, directory: &Path) -> Option<&PreviousBuild> {
        self.stamps
            .entry(directory.to_path_buf())
            .or_insert_with(|| PreviousBuild::read_dir(directory))
            .as_ref()
    }

    /// Detects native build output at a canonical path. A link above a
    /// provider directory can reach a workspace or a toolchain cache.
    /// Including those outputs would make a build depend on its own products.
    fn contains(&mut self, real: &Path) -> bool {
        // An interrupted build from an older compiler can leave this entry
        // without a description or marker. Preparation will claim it, so both
        // scans use the selected cache path from the start.
        if self
            .selected_toolchain
            .as_ref()
            .is_some_and(|entry| real.starts_with(entry))
        {
            return true;
        }
        real.ancestors()
            .skip(1)
            .enumerate()
            .any(|(above, directory)| {
                if !directory.join(LOCK).is_file() {
                    return false;
                }
                if *self
                    .toolchains
                    .entry(directory.to_path_buf())
                    .or_insert_with(|| {
                        sdk::owns_toolchain(directory, self.toolchains_root.as_deref())
                    })
                {
                    return true;
                }
                // The deepest of a workspace's outputs is `obj/modules/a.o`.
                if above >= 3 {
                    return false;
                }
                let Ok(relative) = real.strip_prefix(directory) else {
                    return false;
                };
                is_output(real, relative, |relative| {
                    self.previous(directory)
                        .is_some_and(|build| build.matches_artifact(directory, relative))
                }) || relative == Path::new(super::build::CORE_WRAPPER)
                    && fs::symlink_metadata(real).is_ok_and(|entry| entry.is_file())
                    && self
                        .previous(directory)
                        .is_some_and(PreviousBuild::wrote_core_wrapper)
            })
    }
}

/// Whether `error` says a path leads to nothing, or to nothing this user
/// may open. The compiler, which is run by the same user, fails on it too.
fn unopened(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{NotFound, PermissionDenied};
    matches!(error.kind(), NotFound | PermissionDenied)
}

/// Whether `error`, of following a link, says that it can lead to no file:
/// it leads to itself, or on through a file, or to a name no file can have.
/// Any other error may pass, and the compiler then find what was not seen.
fn leads_nowhere(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{InvalidFilename, NotADirectory};
    matches!(error.kind(), NotADirectory | InvalidFilename) || is_link_loop(error)
}

/// Whether `error` is of links that lead to each other. The standard
/// library's name for it, `ErrorKind::FilesystemLoop`, is not stable yet.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn is_link_loop(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(nix::errno::Errno::ELOOP as i32)
}

/// No other system's number for it is known here: the scan stops on it.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn is_link_loop(_: &std::io::Error) -> bool {
    false
}

/// One provider of a build.
struct Planned {
    native: Native,
    /// Where each function is declared, as it is printed.
    places: Vec<String>,
    /// The fetched library it is part of, as a sentence begins with it.
    fetched: Option<String>,
    /// What to do about a header or source that is not right.
    advice: String,
}

/// The providers of a build, in the order of [`Output::providers`].
#[derive(Default)]
pub(super) struct Providers {
    planned: Vec<Planned>,
}

impl Providers {
    /// The providers `output` needs. `sources` and `trees` are the
    /// program's.
    pub(super) fn new(output: &Output, sources: &SourceMap, trees: &SourceTrees) -> Self {
        let planned = output
            .providers
            .iter()
            .map(|native| {
                let functions = &native.provider.functions;
                let tree = functions
                    .first()
                    .and_then(|function| trees.tree(function.at.file));
                Planned {
                    places: functions
                        .iter()
                        .map(|function| place(sources, function.at))
                        .collect(),
                    fetched: tree.and_then(fetched),
                    advice: advice(tree),
                    native: native.clone(),
                }
            })
            .collect();
        Self { planned }
    }

    /// Holds each committed header to what the program's declarations give,
    /// and looks for each source. Compiles nothing.
    pub(super) fn check_headers(&self) -> Result<(), String> {
        let mut wrong = Vec::new();
        for planned in &self.planned {
            let provider = &planned.native.provider;
            let header = planned.native.header();
            let mut say = |path: &str, what: &str, advice: &str| {
                wrong.push(format!(
                    "the provider of module {}: {path} {what}. {advice}",
                    provider.module
                ));
            };
            // LIB-15f: a fault is said of a declaration, the first where it
            // is of no one of them.
            let whose = planned.whose();
            match regular(&header).and_then(|()| fs::read(&header).map_err(|error| unread(&error)))
            {
                Err(what) => say(&header, &(what + &whose), &planned.advice),
                Ok(found) if found == provider.text.as_bytes() => {}
                Ok(found) => match marked(&found) {
                    Some(format) if format > FORMAT => say(
                        &header,
                        &format!("has format {format}, and this hgl writes format {FORMAT}{whose}"),
                        &later_format(planned.fetched.as_deref()),
                    ),
                    _ => say(&header, &planned.difference(&found), &planned.advice),
                },
            }
            let source = planned.native.source();
            if let Err(what) = regular(&source) {
                say(&source, &(what + &whose), &planned.advice);
            }
        }
        if wrong.is_empty() {
            Ok(())
        } else {
            Err(wrong.join("\n"))
        }
    }

    /// Writes for each provider a digest of what its
    /// object is compiled from. The object depends on it, so a file put back
    /// with an earlier time is compiled again all the same.
    pub(super) fn write_inputs(&self, workspace: &Path, files: &Files) -> Result<(), String> {
        let sources: BTreeSet<PathBuf> = self
            .planned
            .iter()
            .map(|planned| PathBuf::from(planned.native.source()))
            .collect();
        for planned in &self.planned {
            let own = PathBuf::from(planned.native.source());
            let mut hash = blake3::Hasher::new();
            for (path, digest) in files.digests() {
                // Another provider's source is no part of this one.
                let other = path != own && sources.contains(path);
                if path.starts_with(&planned.native.root) && !other {
                    hash.update(path.as_os_str().as_encoded_bytes());
                    hash.update(&[0]);
                    hash.update(digest.as_bytes());
                    hash.update(&[0]);
                }
            }
            write_if_changed(
                &workspace.join(inputs_path(&planned.native)),
                &format!("{GENERATED_HEADER}\n{}\n", hash.finalize()),
            )?;
        }
        Ok(())
    }

    /// Asks the object of each provider at `chosen` for the functions its
    /// author defines: an adaptor's is its `make` (SVC-30). `object` gives the
    /// path of an object by its source's.
    pub(super) fn check_objects(
        &self,
        chosen: &BTreeSet<usize>,
        object: impl Fn(&str) -> PathBuf,
    ) -> Result<(), String> {
        let mut wrong = Vec::new();
        for planned in chosen.iter().filter_map(|&index| self.planned.get(index)) {
            let needed = Symbols::read(&object(&planned.native.check))?;
            let given = Symbols::read(&object(&provider_source(&planned.native)))?;
            let functions = &planned.native.provider.functions;
            for (function, at) in functions.iter().zip(&planned.places) {
                for defined in &function.defined {
                    let Some(what) = lacking(defined, &needed, &given) else {
                        continue;
                    };
                    // A native type has several, each with a name of its own.
                    let part = defined.part.as_ref();
                    let part = part.map_or(String::new(), |part| format!("`{part}` of "));
                    wrong.push(format!(
                        "{at}: {part}the native {} `{}` {what} {}. Its header declares\n    {}",
                        function.kind,
                        function.name,
                        planned.native.source(),
                        defined.prototype
                    ));
                }
            }
        }
        if wrong.is_empty() {
            Ok(())
        } else {
            Err(wrong.join("\n"))
        }
    }

    /// `reason`, a failed build's, with the HGL declarations a provider's
    /// failed compile names.
    pub(super) fn explain(&self, reason: String) -> String {
        let mut said = reason.clone();
        for planned in &self.planned {
            if !reason.contains(&format!("/{}.o", planned.native.stem)) {
                continue;
            }
            said.push_str(&format!(
                "\n{} is the provider of module {}",
                planned.native.source(),
                planned.native.provider.module
            ));
            let functions = &planned.native.provider.functions;
            for (function, at) in functions.iter().zip(&planned.places) {
                if reason.contains(&function.identifier) {
                    said.push_str(&format!(
                        "\n{at}: `{}` is declared in its header as\n    {}",
                        function.name,
                        prototypes(function)
                    ));
                }
            }
        }
        said
    }
}

/// The prototypes of what the author defines for `function`, a line each.
fn prototypes(function: &Function) -> String {
    let defined: Vec<&str> = function
        .defined
        .iter()
        .map(|defined| defined.prototype.as_str())
        .collect();
    defined.join("\n    ")
}

/// Why `function` cannot be linked, where `given` lacks what `needed` asks
/// of it.
fn lacking(function: &Defined, needed: &Symbols, given: &Symbols) -> Option<&'static str> {
    // The ABI ends the name with `E`, after a tag of its result's type
    // where that has one: `trim_hgl` is not the start of `trim_hgl2`.
    let named = |symbol: &&String| {
        symbol
            .strip_prefix(&function.symbol)
            .is_some_and(|rest| rest.starts_with(['E', 'B']))
    };
    match needed.undefined.iter().find(named) {
        Some(symbol) if given.defined.contains(symbol) => None,
        _ if given.defined.iter().any(|symbol| named(&symbol)) => {
            Some("is defined with another signature in")
        }
        _ => Some("is not defined in"),
    }
}

/// The names of an object file that other objects can see.
#[derive(Default)]
struct Symbols {
    defined: BTreeSet<String>,
    undefined: BTreeSet<String>,
}

impl Symbols {
    fn read(path: &Path) -> Result<Self, String> {
        let failed = |error: String| format!("{} could not be read: {error}", path.display());
        let bytes = fs::read(path).map_err(|error| failed(error.to_string()))?;
        let file = object::File::parse(&*bytes).map_err(|error| failed(error.to_string()))?;
        // Mach-O puts a `_` before every C and C++ name.
        let prefix = match file.format() {
            object::BinaryFormat::MachO => "_",
            _ => "",
        };
        let mut symbols = Self::default();
        for symbol in file.symbols() {
            let Some(name) = symbol
                .name()
                .ok()
                .and_then(|name| name.strip_prefix(prefix))
            else {
                continue;
            };
            if symbol.is_undefined() {
                symbols.undefined.insert(name.to_string());
            } else if symbol.is_global() {
                symbols.defined.insert(name.to_string());
            }
        }
        Ok(symbols)
    }
}

impl Planned {
    /// The first native declaration the provider is for, and how many more, as
    /// it follows what is wrong with one of its files.
    fn whose(&self) -> String {
        let functions = &self.native.provider.functions;
        let Some((function, at)) = functions.iter().zip(&self.places).next() else {
            return String::new();
        };
        let more = match functions.len() - 1 {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        format!(
            ", and is for the native {} `{}` of {at}{more}",
            function.kind, function.name
        )
    }

    /// How `found` is not the header the declarations give: the first
    /// declaration that differs, where one does.
    fn difference(&self, found: &[u8]) -> String {
        let provider = &self.native.provider;
        if marked(found).is_none() {
            return format!("was not written by hgl prepare{}", self.whose());
        }
        let text = String::from_utf8_lossy(found);
        // Each part is whole lines, wherever they stand.
        let lines = format!("\n{}", text.replace("\r\n", "\n"));
        let lacks = |part: &&String| !lines.contains(&format!("\n{part}"));
        let functions = provider.functions.iter().zip(&self.places);
        for (function, at) in functions {
            if let Some(part) = function.declared.iter().find(lacks) {
                // An adaptor's part is a class or a type, whose line comes
                // after its namespace's where it is another module's.
                let line = part
                    .lines()
                    .find(|line| line.starts_with("struct ") || line.starts_with("enum "));
                let (kind, name) = (function.kind, &function.name);
                return match line {
                    Some(line) => format!(
                        "does not declare `{line}` as the native {kind} `{name}` of {at} gives it"
                    ),
                    None => format!(
                        "does not declare the native {kind} `{name}` of {at} as `{}`",
                        prototypes(function)
                    ),
                };
            }
        }
        // Every declaration is there: it has more, or something else differs.
        let line = text
            .lines()
            .zip(provider.text.lines())
            .take_while(|(found, wanted)| found == wanted)
            .count();
        if text.lines().eq(provider.text.lines()) {
            return format!("has other line ends than hgl prepare wrote{}", self.whose());
        }
        format!(
            "is not what hgl prepare writes for the module, from line {}{}",
            line + 1,
            self.whose()
        )
    }
}

/// What the user of a program can do about a provider in `tree`.
fn advice(tree: Option<&Tree>) -> String {
    if let Some(library) = tree.and_then(fetched) {
        return format!("{library}, and only its author can repair it: use another release");
    }
    match tree {
        Some(tree) if tree.kind == TreeKind::Path => format!(
            "Run `hgl prepare` in {}, and commit the result",
            tree.directory.display()
        ),
        _ => "Run `hgl prepare`, and commit the result".to_string(),
    }
}

/// What the user can do about a header of a later format, in the library
/// `fetched` names where it is in one.
fn later_format(fetched: Option<&str>) -> String {
    match fetched {
        Some(library) => {
            format!("{library}: use the hgl that wrote it, or a later one, or another release")
        }
        None => "Use the hgl that wrote it, or a later one".to_string(),
    }
}

/// The library of `tree` and its release, where it is fetched: its user
/// can change nothing in it (LIB-15f).
fn fetched(tree: &Tree) -> Option<String> {
    let release = tree.release.as_ref();
    (tree.kind == TreeKind::Fetched).then(|| {
        format!(
            "It is part of the library `{}`{}",
            tree.library.as_deref().unwrap_or("?"),
            release.map_or(String::new(), |release| format!(" at {release}"))
        )
    })
}

/// Why `path` is no regular file, where it is not: to read a pipe waits
/// for its writer.
fn regular(path: &str) -> Result<(), String> {
    match fs::metadata(path) {
        Ok(found) if found.is_file() => Ok(()),
        Ok(_) => Err("is not a file".to_string()),
        Err(error) => Err(unread(&error)),
    }
}

fn unread(error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        "is missing".to_string()
    } else {
        format!("cannot be read: {error}")
    }
}

/// The digest of what a provider's object is compiled from, in the
/// workspace.
pub(super) fn inputs_path(native: &Native) -> String {
    format!("modules/{}.inputs", native.stem)
}

/// The name that gives a provider's object its place in the workspace, as a
/// generated unit's source gives its object's.
pub(super) fn provider_source(native: &Native) -> String {
    format!("modules/{}.cpp", native.stem)
}

#[cfg(test)]
mod tests {
    use hgl_source::Span;
    use tempfile::tempdir;

    use super::*;

    const LIBRARY: &str = "/lib/native/hgraph";

    /// A provider of `trim` and `keep`, whose header is `text`.
    fn planned(text: &str) -> Planned {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl".to_string(), "module m\n");
        let file = file.unwrap_or_else(|_| panic!("the source is read"));
        let function = |name: &str| Function {
            kind: "function",
            name: name.to_string(),
            at: Location::new(file, Span::new(0, 0)),
            declared: vec![format!("int {name}_hgl();\n")],
            identifier: format!("{name}_hgl"),
            defined: vec![Defined {
                part: None,
                prototype: format!("int {name}_hgl();"),
                name: format!("{name}_hgl"),
                symbol: format!("_ZN1m{}{name}_hgl", name.len() + 4),
            }],
        };
        Planned {
            native: Native {
                provider: hgl_hgraph::provider::Provider {
                    module: "m".to_string(),
                    namespace: "m".to_string(),
                    header: "m.hpp".to_string(),
                    text: text.to_string(),
                    source: "m.cpp".to_string(),
                    stub: String::new(),
                    functions: vec![function("trim"), function("keep")],
                },
                root: LIBRARY.to_string(),
                stem: "prov-m".to_string(),
                check: "modules/check-m.cpp".to_string(),
            },
            places: vec!["m.hgl:2:1".to_string(), "m.hgl:3:1".to_string()],
            fetched: None,
            advice: String::new(),
        }
    }

    /// LIB-15f: the first declaration a header lacks is named, and where
    /// it lacks none, the first line that differs.
    #[test]
    fn what_differs_in_a_header_is_named() {
        let mark = "// Written by hgl prepare, format 1: the provider of module m for hgraph. Do \
                    not edit.";
        let right = format!("{mark}\nint trim_hgl();\nint keep_hgl();\n");
        let planned = planned(&right);
        for (found, wanted) in [
            (
                right.replace("int trim", "long trim"),
                "`trim` of m.hgl:2:1",
            ),
            (
                right.replace("int keep_hgl();\n", ""),
                "`keep` of m.hgl:3:1",
            ),
            (
                right.replace("int keep", "// mine\nint keep"),
                "from line 3",
            ),
            (format!("{right}\n"), "from line 4"),
            (right.replace('\n', "\r\n"), "other line ends"),
            (
                format!("\n{right}"),
                "not written by hgl prepare, and is for the native function `trim` of m.hgl:2:1 \
                 and 1 more",
            ),
        ] {
            let said = planned.difference(found.as_bytes());
            assert!(said.contains(wanted), "{wanted:?} in {said:?}");
        }
    }

    /// LIB-15f, SVC-30: an adaptor is declared by many lines, and by those of
    /// the types it names. The class or type that differs is named.
    #[test]
    fn what_differs_in_an_adaptor_is_named() {
        let mark = "// Written by hgl prepare, format 1: the provider of module m for hgraph. Do \
                    not edit.";
        let row = "namespace m_::a::t_\n{\nstruct Row\n{\n    int a;\n};\n}\n";
        let class = "struct wire\n{\n};\n";
        let right = format!("{mark}\n{row}\n{class}");
        let mut planned = planned(&right);
        let functions = &mut planned.native.provider.functions;
        functions.truncate(1);
        functions[0].kind = "adaptor";
        functions[0].declared = vec![row.to_string(), class.to_string()];
        let whose = "as the native adaptor `trim` of m.hgl:2:1 gives it";
        for (found, wanted) in [
            (
                right.replace("int a", "long a"),
                format!("does not declare `struct Row` {whose}"),
            ),
            (
                right.replace("wire\n{", "wire {"),
                format!("does not declare `struct wire` {whose}"),
            ),
            (right.replace('\n', "\r\n"), "other line ends".to_string()),
        ] {
            let said = planned.difference(found.as_bytes());
            assert!(said.contains(&wanted), "{wanted:?} in {said:?}");
        }
    }

    /// The name in the object is matched whole: up to its `E`, after the
    /// tag GCC gives a function whose result holds a `std::string`.
    #[test]
    fn a_function_is_known_by_its_name_in_the_object() {
        let planned = planned("");
        let trim = &planned.native.provider.functions[0].defined[0];
        let symbols = |defined: &[&str], undefined: &[&str]| Symbols {
            defined: defined.iter().map(|name| name.to_string()).collect(),
            undefined: undefined.iter().map(|name| name.to_string()).collect(),
        };
        for name in ["_ZN1m8trim_hglEv", "_ZN1m8trim_hglB5cxx11Ev"] {
            let needed = symbols(&[], &["_ZN1m8keep_hglEv", name]);
            assert_eq!(lacking(trim, &needed, &symbols(&[name], &[])), None);
            assert_eq!(
                lacking(trim, &needed, &symbols(&["_ZN1m8trim_hglEd"], &[])),
                Some("is defined with another signature in")
            );
            for other in ["_ZN1m9trim_hgl2Ev", "_ZN1n8trim_hglEv", "_ZN1m8keep_hglEv"] {
                assert_eq!(
                    lacking(trim, &needed, &symbols(&[other], &[name])),
                    Some("is not defined in")
                );
            }
        }
    }

    /// The files of a tree are compared by what they hold. One that cannot
    /// be read is no failure of its own.
    #[test]
    fn a_changed_added_or_removed_file_is_seen() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("native/hgraph");
        fs::create_dir_all(root.join("help")).unwrap();
        fs::write(root.join("help/a.hpp"), "a").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("gone", root.join(".#a.hpp")).unwrap();
        let roots = BTreeSet::from([root.clone(), dir.path().join("none")]);
        let read = || Files::read(roots.clone()).unwrap();
        let files = read();
        assert!(files.unchanged().unwrap());
        fs::write(root.join("help/a.hpp"), "b").unwrap();
        assert!(!files.unchanged().unwrap());
        let files = read();
        fs::write(root.join("b.cpp"), "").unwrap();
        assert!(!files.unchanged().unwrap());
        fs::remove_file(root.join("b.cpp")).unwrap();
        assert!(files.unchanged().unwrap());
        fs::remove_file(root.join("help/a.hpp")).unwrap();
        assert!(!files.unchanged().unwrap());
    }

    /// A directory the compiler can open files in and this cannot list is
    /// an error. A link to a directory above it is none.
    #[cfg(unix)]
    #[test]
    fn a_directory_that_cannot_be_listed_stops_the_build() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempdir().unwrap();
        let root = dir.path().join("native/hgraph");
        let hidden = root.join("demo");
        fs::create_dir_all(&hidden).unwrap();
        fs::write(hidden.join("a.cpp"), "a").unwrap();
        std::os::unix::fs::symlink(&root, hidden.join("up")).unwrap();
        let roots = BTreeSet::from([root]);
        let files = Files::read(roots.clone()).unwrap();
        let set = |mode| fs::set_permissions(&hidden, fs::Permissions::from_mode(mode)).unwrap();
        set(0o311);
        // Root lists it all the same.
        let listed = fs::read_dir(&hidden).is_ok();
        let (read, unchanged) = (Files::read(roots), files.unchanged());
        set(0o755);
        if !listed {
            for said in [read.err(), unchanged.err()] {
                let said = said.expect("it is not listed");
                assert!(said.contains("demo may hold a provider's files"), "{said}");
            }
        }
    }

    /// LIB-15, NATIVE-7: a link moved from one directory to another finds
    /// other files through `link/a.hpp` or `link/../a.hpp`, though every
    /// file that is read is as it was.
    #[cfg(unix)]
    #[test]
    fn a_link_that_leads_elsewhere_is_seen() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("native/hgraph");
        for name in ["demo/one", "demo/two/deep"] {
            fs::create_dir_all(root.join(name)).unwrap();
            fs::write(root.join(name).join("same.hpp"), "same").unwrap();
        }
        let link = root.join("demo/pick");
        for (now, then) in [(".", ".."), ("one", "two/deep")] {
            std::os::unix::fs::symlink(now, &link).unwrap();
            let files = Files::read(BTreeSet::from([root.clone()])).unwrap();
            assert!(files.unchanged().unwrap());
            fs::remove_file(&link).unwrap();
            std::os::unix::fs::symlink(then, &link).unwrap();
            assert!(!files.unchanged().unwrap(), "{now} to {then}");
            fs::remove_file(&link).unwrap();
        }
    }

    /// Nothing can be opened in a directory that lists its names and no
    /// more, by the compiler either: it hides nothing.
    #[cfg(unix)]
    #[test]
    fn a_directory_that_cannot_be_entered_is_no_failure() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempdir().unwrap();
        let root = dir.path().join("native/hgraph");
        let closed = root.join("closed");
        fs::create_dir_all(closed.join("inner")).unwrap();
        fs::write(closed.join("a.hpp"), "a").unwrap();
        std::os::unix::fs::symlink("inner", closed.join("pick")).unwrap();
        let set = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode)).unwrap();
        set(0o444);
        let read = Files::read(BTreeSet::from([root]));
        set(0o755);
        assert_eq!(read.err(), None);
    }

    /// A link to a directory that cannot be listed stops the build, and is
    /// what is named: where it leads is not the user's to look for.
    #[cfg(unix)]
    #[test]
    fn a_link_to_a_directory_that_cannot_be_listed_is_named() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempdir().unwrap();
        let (root, hidden) = (dir.path().join("native/hgraph"), dir.path().join("hidden"));
        fs::create_dir_all(root.join("demo")).unwrap();
        fs::create_dir(&hidden).unwrap();
        std::os::unix::fs::symlink(&hidden, root.join("demo/pick")).unwrap();
        let set = |mode| fs::set_permissions(&hidden, fs::Permissions::from_mode(mode)).unwrap();
        set(0o311);
        // Root lists it all the same.
        let listed = fs::read_dir(&hidden).is_ok();
        let read = Files::read(BTreeSet::from([root]));
        set(0o755);
        if !listed {
            let said = read.err().expect("it is not listed");
            assert!(
                said.contains("demo/pick may hold a provider's files"),
                "{said}"
            );
        }
    }

    /// The compiler needs no list of a directory above the providers, so one
    /// that cannot be listed is no reason to stop, with a link here or not.
    #[cfg(unix)]
    #[test]
    fn a_directory_above_the_providers_need_not_be_listed() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempdir().unwrap();
        let above = dir.path().join("above");
        let root = above.join("native/hgraph");
        fs::create_dir_all(root.join("one")).unwrap();
        fs::write(root.join("one/a.hpp"), "a").unwrap();
        std::os::unix::fs::symlink("one", root.join("pick")).unwrap();
        let set = |mode| fs::set_permissions(&above, fs::Permissions::from_mode(mode)).unwrap();
        set(0o311);
        let read = Files::read(BTreeSet::from([root.clone()]));
        set(0o755);
        let files = read.unwrap_or_else(|said| panic!("{said}"));
        let paths: Vec<_> = files.digests().map(|(path, _)| path).collect();
        let wanted = ["", "one/a.hpp", "pick", "pick/a.hpp"].map(|name| root.join(name));
        assert_eq!(paths, wanted);
    }

    /// LIB-15, NATIVE-7: what a link leads to above the provider directory
    /// is read, as the compiler reads it there.
    #[cfg(unix)]
    #[test]
    fn a_file_a_link_leads_to_above_the_providers_is_seen() {
        let dir = tempdir().unwrap();
        let project = dir.path().join("project");
        let root = project.join("native/hgraph");
        fs::create_dir_all(&root).unwrap();
        fs::write(project.join("a.hpp"), "a").unwrap();
        std::os::unix::fs::symlink("../..", root.join("up")).unwrap();
        let files = Files::read(BTreeSet::from([root])).unwrap();
        assert!(files.unchanged().unwrap());
        fs::write(project.join("a.hpp"), "b").unwrap();
        assert!(!files.unchanged().unwrap());
    }

    /// NATIVE-7, #4210: a build may repair its edited wrapper through a
    /// linked workspace. The name alone never claims a handwritten header.
    #[cfg(unix)]
    #[test]
    fn only_a_recorded_wrapper_can_lose_its_generated_header() {
        use super::super::build::{CORE_WRAPPER, Workspace, core_wrapper_text};

        let project = tempdir().unwrap();
        let root = project.path().join("native/hgraph");
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink("../..", root.join("up")).unwrap();
        let workspace = project.path().join("workspace");
        fs::create_dir_all(workspace.join("modules")).unwrap();
        let build = Workspace::open(
            Some(&workspace),
            &[],
            project.path(),
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        let wrapper = workspace.join(CORE_WRAPPER);
        fs::write(&wrapper, "// edited wrapper\n").unwrap();
        let scan = || Files::read(BTreeSet::from([root.clone()])).unwrap();
        let record = |digest: &str| {
            let stamp = serde_json::json!({
                "version": 2, "key": "k", "artifacts": [],
                "program": {"units": [], "applications": [], "tests": null},
                "export_inputs": [{"path": CORE_WRAPPER, "digest": digest}]
            });
            fs::write(workspace.join(".hgl-built.json"), stamp.to_string()).unwrap();
        };
        assert_eq!(scan().input_paths().count(), 1);
        record("unrelated");
        assert_eq!(scan().input_paths().count(), 1);
        let digest = blake3::hash(core_wrapper_text().as_bytes());
        record(digest.to_hex().as_str());
        let files = scan();
        assert_eq!(files.input_paths().count(), 0);
        // A newer stamp may lack the wrapper. Both the initial scan and
        // the scan after withdrawal must still recognize the earlier one.
        fs::rename(
            workspace.join(".hgl-built.json"),
            workspace.join(".hgl-previous-build.json"),
        )
        .unwrap();
        record("unrelated");
        files.validate().unwrap();
        let previous = PreviousBuild::read(&build).unwrap();
        PreviousBuild::invalidate(&build, Some(&previous)).unwrap();
        files.validate().unwrap();
        fs::write(&wrapper, core_wrapper_text()).unwrap();
        files.validate().unwrap();

        // A new link at the output name is itself a provider input.
        fs::remove_file(&wrapper).unwrap();
        let header = project.path().join("handwritten.h");
        fs::write(&header, "#define PICKED 2\n").unwrap();
        std::os::unix::fs::symlink(header, wrapper).unwrap();
        assert_eq!(scan().input_paths().count(), 2);
    }

    /// NATIVE-7, #2544: a link above the providers leads the scan to what
    /// builds write. None of it is read, there yet or not, and every other
    /// file is, a header beside the outputs among them.
    #[cfg(unix)]
    #[test]
    fn what_a_build_writes_is_no_input() {
        let dir = tempdir().unwrap();
        let project = dir.path().join("project");
        let root = project.join("native/hgraph");
        let write = |name: &str, text: &str| {
            let path = project.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        // Workspaces and toolchains share a lock. Only the marked and
        // prepared cache entries own their whole directory (#3477).
        let marked = "cache/toolchains/0123456789abcdef";
        let prepared = "cache/toolchains/fedcba9876543210";
        let ordinary = "toolchains/0000000000000000";
        let old_fake_cache = "cache/toolchains/k";
        for held in ["build", ".", marked, prepared, ordinary, old_fake_cache] {
            write(&format!("{held}/{LOCK}"), "");
        }
        write(
            &format!("{marked}/.hgl-toolchain"),
            "HGL hgraph toolchain cache\n",
        );
        write(
            &format!("{prepared}/description.json"),
            r#"{"family":"gcc","compiler":"g++","compile":[],"link":[],"header":null,"libraries":[]}"#,
        );
        write(&format!("{ordinary}/description.json"), "{}");
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink("../..", root.join("up")).unwrap();
        // A link to an output holds where it leads alone.
        write(
            "build/modules/prov-m.inputs",
            &format!("{GENERATED_HEADER}\nfirst"),
        );
        std::os::unix::fs::symlink("../../build/modules/prov-m.inputs", root.join("inputs"))
            .unwrap();
        let roots = BTreeSet::from([root.clone()]);
        let files = Files::read(roots.clone()).unwrap();
        for output in [
            "build/build.ninja",
            "build/.hgl-built.json",
            "build/.hgl-previous-build.json",
            "build/.ninja_log",
            "build/.ninja_deps",
            "build/compile_commands.json",
            "build/results.txt",
            "build/modules/mod-m.cpp",
            "build/modules/mod-m.2.cpp",
            "build/modules/type-m.h",
            "build/modules/check-m.cpp",
            "build/modules/prov-m.inputs",
            "build/tests/test-m.cpp",
            "build/applications/app-m.cpp",
            "build/debug-results/m.txt",
            "modules/prov-m.inputs",
            "build.ninja",
            &format!("{marked}/hgl_pch.h"),
            &format!("{marked}/runtime-build/deep/er/a.o"),
            &format!("{prepared}/runtime-build/deep/er/a.o"),
        ] {
            if [".cpp", ".h", ".inputs"]
                .iter()
                .any(|suffix| output.ends_with(suffix))
            {
                write(output, &format!("{GENERATED_HEADER}\nsecond"));
            } else {
                write(output, "second");
            }
            assert!(files.unchanged().unwrap(), "{output}");
        }
        // Actual compiled objects and compiler side products (such as `-gsplit-dwarf`
        // `.dwo` and `-fdump-rtl-final` `.cpp.364r.final`) recorded in the workspace
        // stamps are excluded while their digests match.
        let digest = blake3::hash(b"second").to_hex().to_string();
        let recorded = [
            "obj/modules/prov-m.o",
            "obj/modules/prov-m.dwo",
            "obj/modules/mod-m.cpp.364r.final",
            "obj/tests/test-m.o",
            "obj/applications/app-m.o",
            "bin/test-m",
            "run/app-m",
            "results/test-m.0.txt",
            "debug-sources/m.hgl.source",
        ];
        let stamp = serde_json::json!({
            "version": 2,
            "key": "k",
            "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [
                {"path": "obj/modules/prov-m.o", "digest": digest},
                {"path": "obj/tests/test-m.o", "digest": digest},
                {"path": "obj/applications/app-m.o", "digest": digest},
                {"path": "bin/test-m", "digest": digest},
                {"path": "run/app-m", "digest": digest},
            ],
            "retained_artifacts": [
                {"path": "obj/modules/prov-m.dwo", "digest": digest},
                {"path": "obj/modules/mod-m.cpp.364r.final", "digest": digest},
                {"path": "results/test-m.0.txt", "digest": digest},
                {"path": "debug-sources/m.hgl.source", "digest": digest},
            ]
        });
        write("build/.hgl-built.json", &stamp.to_string());
        for output in recorded {
            write(&format!("build/{output}"), "second");
            assert!(files.unchanged().unwrap(), "{output}");
        }
        // Editing a recorded product makes it a user input again.
        let built = Files::read(roots.clone()).unwrap();
        for output in ["build/obj/modules/mod-m.cpp.364r.final", "build/run/app-m"] {
            write(output, "edited");
            assert!(!built.unchanged().unwrap(), "{output}");
            write(output, "second");
            assert!(built.unchanged().unwrap(), "{output}");
        }

        for input in [
            "a.hpp",
            "build/config.hpp",
            "build/modules/own.hpp",
            "build/modules/mod-options.h",
            "build/obj/value.hpp",
            "build/obj/mod-m.o",
            "build/obj/modules/value.hpp",
            "build/obj/modules/prov-m.hpp",
            "build/obj/modules/mod-options.i",
            "build/obj/modules/mod-options.o",
            "build/obj/tests/value.hpp",
            "build/obj/tests/test-m.hpp",
            "build/obj/applications/value.hpp",
            "build/obj/applications/app-m.hpp",
            "build/bin/test-options.h",
            "build/run/app-options.h",
            "modules/own.hpp",
            &format!("{ordinary}/a.hpp"),
            &format!("{old_fake_cache}/toolchain.json"),
            &format!("{old_fake_cache}/runtime-build/deep/er/a.o"),
        ] {
            let files = Files::read(roots.clone()).unwrap();
            write(input, "first");
            assert!(!files.unchanged().unwrap(), "{input}");
            let edited = Files::read(roots.clone()).unwrap();
            write(input, "second");
            assert!(!edited.unchanged().unwrap(), "{input} edit");
        }
    }

    /// A selected, partially prepared legacy cache may gain its marker
    /// during a build. An unselected lock-only entry remains an input.
    #[cfg(unix)]
    #[test]
    fn preparing_the_selected_toolchain_keeps_provider_inputs_stable() {
        let project = tempdir().unwrap();
        let root = project.path().join("native/hgraph");
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink("../..", root.join("up")).unwrap();
        let cache = project.path().join("cache/toolchains/0123456789abcdef");
        fs::create_dir_all(cache.join("runtime-source")).unwrap();
        fs::write(cache.join(LOCK), "").unwrap();
        fs::write(cache.join("runtime-source/CMakeLists.txt"), "partial").unwrap();

        let roots = BTreeSet::from([root]);
        let without_selection = Files::read(roots.clone()).unwrap();
        let selected = Files::scan(roots, Some(cache.clone())).unwrap();
        fs::write(cache.join(".hgl-toolchain"), "HGL hgraph toolchain cache\n").unwrap();
        fs::write(cache.join("runtime-source/CMakeLists.txt"), "prepared").unwrap();

        assert!(!without_selection.unchanged().unwrap());
        assert!(selected.unchanged().unwrap());
    }

    /// NATIVE-7, #2543: another build can prepare a sibling toolchain
    /// between the provider scan and validation, visible through two aliases.
    #[cfg(unix)]
    #[test]
    fn linked_cache_siblings_keep_provider_inputs_stable() {
        use std::os::unix::fs::symlink;

        let project = tempdir().unwrap();
        let root = project.path().join("native/hgraph");
        let cache = project.path().join("cache");
        let store = project.path().join("store");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir(&cache).unwrap();
        fs::create_dir(&store).unwrap();
        symlink("../..", root.join("up")).unwrap();
        symlink("../store", cache.join("toolchains")).unwrap();
        let locked = |key: &str| {
            let entry = store.join(key);
            fs::create_dir(&entry).unwrap();
            fs::write(entry.join(LOCK), "").unwrap();
            entry
        };
        let header = locked("1111111111111111").join("config.h");
        fs::write(&header, "first").unwrap();
        let selected = sdk::toolchain_directory(&cache, "2222222222222222");
        let scan = || Files::scan(BTreeSet::from([root.clone()]), Some(selected.clone())).unwrap();
        let cold = scan();

        let marked = locked("3333333333333333");
        fs::write(
            marked.join(".hgl-toolchain"),
            "HGL hgraph toolchain cache\n",
        )
        .unwrap();
        fs::write(marked.join("runtime.a"), "in progress").unwrap();
        cold.validate().unwrap();
        let prepared = locked("4444444444444444");
        fs::write(
            prepared.join("description.json"),
            r#"{"family":"gcc","compiler":"g++","compile":[],"link":[],"header":null,"libraries":[]}"#,
        )
        .unwrap();
        cold.validate().unwrap();

        let warm = scan();
        let paths: Vec<_> = warm.input_paths().map(|input| &input.path).collect();
        let expected = ["up/cache/toolchains", "up/store"]
            .map(|alias| root.join(alias).join("1111111111111111/config.h"));
        assert_eq!(paths, expected.each_ref());
        fs::write(marked.join("runtime.a"), "finished").unwrap();
        warm.validate().unwrap();
        fs::write(header, "second").unwrap();
        assert!(warm.validate().is_err());
    }

    /// NATIVE-7, #3477: generation rechecks the snapshot after toolchain
    /// preparation, which can span the arrival of another input.
    #[cfg(unix)]
    #[test]
    fn generation_preserves_a_linked_header_added_since_keying() {
        use super::super::build::{BuildPlan, Workspace};
        use super::super::sdk::{Description, Family};

        let project = tempdir().unwrap();
        let root = project.path().join("native/hgraph");
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink("../..", root.join("up")).unwrap();
        let out = project.path().join("build");
        let mut workspace = Workspace::open(
            Some(&out),
            &[],
            project.path(),
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        let files = Files::read(BTreeSet::from([root])).unwrap();
        workspace.inputs.extend(files.input_paths()).unwrap();

        let header = "modules/mod-demo-twice.h";
        let other = "modules/mod-demo-other.h";
        let handwritten = "#define PICKED 2\n";
        fs::create_dir_all(out.join("modules")).unwrap();
        fs::write(out.join(header), handwritten).unwrap();
        let output = Output {
            units: vec![],
            files: [other, header]
                .into_iter()
                .map(|path| hgl_hgraph::File {
                    path: path.to_string(),
                    text: format!("{GENERATED_HEADER}\n"),
                })
                .collect(),
            executables: vec![],
            tests: vec![],
            applications: vec![],
            providers: vec![],
        };
        let description = Description {
            family: Family::Gcc,
            compiler: "g++".to_string(),
            compile: vec![],
            link: vec![],
            header: None,
            libraries: vec![],
        };
        let plan = BuildPlan::program(&output, false);
        let result = workspace.write(
            &output,
            &plan,
            &Providers::default(),
            &files,
            &description,
            false,
        );

        assert_eq!(fs::read(out.join(header)).unwrap(), handwritten.as_bytes());
        assert!(!out.join(other).exists());
        assert_eq!(
            result.unwrap_err(),
            "a provider's files changed during the build: build again"
        );
    }

    /// NATIVE-7, #2800: user headers placed directly under `obj/` or beside
    /// compiled objects in `obj/modules/` (including a colliding `mod-*.i`
    /// name for no compiled module) stay in both `Files` and `.inputs`, while
    /// a stamped compiler dump (`-fdump-rtl-final`) beside them is excluded.
    #[cfg(unix)]
    #[test]
    fn a_user_header_in_obj_stays_a_provider_input() {
        let dir = tempdir().unwrap();
        let project = dir.path().join("project");
        let root = project.join("native/hgraph");
        fs::create_dir_all(project.join("build/obj/modules")).unwrap();
        fs::create_dir_all(&root).unwrap();
        fs::write(project.join(format!("build/{LOCK}")), "").unwrap();
        std::os::unix::fs::symlink("../..", root.join("up")).unwrap();
        let mut planned = planned("");
        planned.native.root = root.to_str().unwrap().to_string();
        let inputs = inputs_path(&planned.native);
        let providers = Providers {
            planned: vec![planned],
        };
        let workspace = project.join("build");
        // A stamped compiler dump beside the user files stays out of `Files`.
        let dump_bytes = b"rtl dump";
        fs::write(
            workspace.join("obj/modules/mod-demo-twice.cpp.364r.final"),
            dump_bytes,
        )
        .unwrap();
        let stamp = serde_json::json!({
            "version": 2,
            "key": "k",
            "program": {"units": [], "applications": [], "tests": null},
            "artifacts": [],
            "retained_artifacts": [{
                "path": "obj/modules/mod-demo-twice.cpp.364r.final",
                "digest": blake3::hash(dump_bytes).to_hex().to_string()
            }]
        });
        fs::write(
            workspace.join(".hgl-previous-build.json"),
            stamp.to_string(),
        )
        .unwrap();

        for header in [
            "build/obj/value.hpp",
            "build/obj/modules/value.hpp",
            "build/obj/modules/mod-options.i",
        ] {
            let path = project.join(header);
            fs::write(&path, "#define PICKED 2\n").unwrap();
            let before = Files::read(BTreeSet::from([root.clone()])).unwrap();
            providers.write_inputs(&workspace, &before).unwrap();
            let inputs_before = fs::read_to_string(workspace.join(&inputs)).unwrap();

            fs::write(&path, "#define PICKED 3\n").unwrap();
            let after = Files::read(BTreeSet::from([root.clone()])).unwrap();
            providers.write_inputs(&workspace, &after).unwrap();
            let inputs_after = fs::read_to_string(workspace.join(&inputs)).unwrap();

            assert!(!before.unchanged().unwrap(), "{header}");
            assert!(before != after, "{header}");
            assert_ne!(inputs_before, inputs_after, "{header}");
        }
    }

    /// NATIVE-7, #2544: `"../a.hpp"` is found from where the provider
    /// directory leads, which the files under it do not say. Both the build's
    /// key and a provider's `.inputs` hold it.
    #[cfg(unix)]
    #[test]
    fn a_provider_directory_that_leads_elsewhere_is_seen() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("native/hgraph");
        fs::create_dir_all(root.parent().unwrap()).unwrap();
        for name in ["one", "two"] {
            fs::create_dir_all(dir.path().join(name).join("inc")).unwrap();
            fs::write(dir.path().join(name).join("inc/m.cpp"), "same").unwrap();
        }
        let mut planned = planned("");
        planned.native.root = root.to_str().unwrap().to_string();
        let inputs = inputs_path(&planned.native);
        let providers = Providers {
            planned: vec![planned],
        };
        let read = |name: &str| {
            let _ = fs::remove_file(&root);
            std::os::unix::fs::symlink(dir.path().join(name).join("inc"), &root).unwrap();
            let files = Files::read(BTreeSet::from([root.clone()])).unwrap();
            assert!(files.unchanged().unwrap());
            let workspace = dir.path().join("workspace");
            providers.write_inputs(&workspace, &files).unwrap();
            let written = fs::read_to_string(workspace.join(&inputs)).unwrap();
            (files, written)
        };
        let (first, first_inputs) = read("one");
        let (second, second_inputs) = read("two");
        assert!(first != second);
        assert_ne!(first_inputs, second_inputs);
        assert!(!first.unchanged().unwrap());
    }

    /// NATIVE-7, #2544: a compiler may know a header by where it is, so a
    /// link moved between two that hold the same is another input.
    #[cfg(unix)]
    #[test]
    fn a_file_link_that_leads_elsewhere_is_seen() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("native/hgraph");
        fs::create_dir_all(&root).unwrap();
        for name in ["a.hpp", "b.hpp"] {
            fs::write(root.join(name), "#pragma once\n+ 1\n").unwrap();
        }
        let link = root.join("pick.hpp");
        std::os::unix::fs::symlink("a.hpp", &link).unwrap();
        let files = Files::read(BTreeSet::from([root])).unwrap();
        assert!(files.unchanged().unwrap());
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink("b.hpp", &link).unwrap();
        assert!(!files.unchanged().unwrap());
    }

    /// A link that can lead to no file hides none, and is no reason to stop.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_link_that_leads_nowhere_is_no_failure() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("native/hgraph");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a.hpp"), "a").unwrap();
        let long = "a".repeat(300);
        let links = [
            ("scratch", "scratch"),
            ("there", "back"),
            ("back", "there"),
            ("through", "a.hpp/b.hpp"),
            ("gone", "gone.hpp"),
            ("long", long.as_str()),
        ];
        for (name, target) in links {
            std::os::unix::fs::symlink(target, root.join(name)).unwrap();
        }
        let files = Files::read(BTreeSet::from([root])).unwrap();
        // And the directory's own, and `a.hpp`.
        assert_eq!(files.digests().count(), links.len() + 2);
        assert!(files.unchanged().unwrap());
    }

    /// A pipe is not opened: that would wait for a writer.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_pipe_is_not_read() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("native/hgraph");
        fs::create_dir_all(&root).unwrap();
        let pipe = root.join("m.hpp");
        nix::unistd::mkfifo(&pipe, nix::sys::stat::Mode::S_IRWXU).unwrap();
        let files = Files::read(BTreeSet::from([root.clone()])).unwrap();
        assert_eq!(
            // The first is the directory's own.
            files.digests().skip(1).collect::<Vec<_>>(),
            [(pipe.as_path(), "not a regular file")]
        );
        let mut planned = planned("");
        planned.native.root = root.to_str().unwrap().to_string();
        let providers = Providers {
            planned: vec![planned],
        };
        let said = providers.check_headers().unwrap_err();
        assert!(said.contains("m.hpp is not a file, and is for"), "{said}");
    }

    /// LIB-15f: the user of a fetched library is told which it is, also
    /// where its header has a later format.
    #[test]
    fn a_later_format_in_a_fetched_library_names_the_library() {
        let mut tree = Tree {
            directory: PathBuf::from("/far"),
            manifest: PathBuf::from("/far/hgl.toml"),
            library: Some("far".to_string()),
            release: Some("1.2.0".to_string()),
            kind: TreeKind::Fetched,
            uses: BTreeSet::new(),
            names: BTreeSet::new(),
            test_names: BTreeSet::new(),
            entry: String::new(),
        };
        assert_eq!(
            later_format(fetched(&tree).as_deref()),
            "It is part of the library `far` at 1.2.0: use the hgl that wrote it, or a later one, \
             or another release"
        );
        tree.kind = TreeKind::Path;
        assert_eq!(
            later_format(fetched(&tree).as_deref()),
            "Use the hgl that wrote it, or a later one"
        );
    }

    /// LIB-12: a root the manifest moves from `source` to `tests` has no
    /// provider, and one in another tree has another.
    #[test]
    fn a_provider_is_kept_by_its_tree() {
        let root = |name: &str, kind| {
            kept(&Tree {
                directory: PathBuf::from(name),
                manifest: Path::new(name).join("hgl.toml"),
                library: None,
                release: None,
                kind,
                uses: BTreeSet::new(),
                names: BTreeSet::new(),
                test_names: BTreeSet::new(),
                entry: String::new(),
            })
        };
        let kept = [
            root("a", TreeKind::Project),
            root("b", TreeKind::Project),
            root("a", TreeKind::Tests),
        ];
        assert!(kept[0].is_ok() && kept[1].is_ok() && kept[2].is_err());
        assert_ne!(kept[0], kept[1]);
    }
}
