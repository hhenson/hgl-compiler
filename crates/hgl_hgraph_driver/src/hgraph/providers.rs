//! The providers of the program's own native functions in a build
//! (LIB-15, NATIVE-4, NATIVE-7): the header and the source a library's author keeps
//! under `native/hgraph/` beside its manifest.
//!
//! The transpiler says what each header has to hold and writes the calls
//! (`hgl_hgraph::Native`). This module holds the author's files to it, in
//! two steps. Before any C++ is compiled, each header is compared byte for
//! byte with what the declarations give (LIB-15f). Before anything is linked, each
//! source's object is asked for the functions the header declares, so that
//! what is missing is said of the HGL declaration and not in the linker's
//! words. Nothing here writes outside the build's workspace.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use hgl_diagnostics::Location;
use hgl_driver::tree::{SourceTrees, Tree, TreeKind};
use hgl_hgraph::provider::{FORMAT, Function, marked, no_provider};
use hgl_hgraph::{GENERATED_HEADER, Native, Output};
use hgl_source::SourceMap;
use object::{Object as _, ObjectSymbol as _};
use walkdir::WalkDir;

use super::build::write_if_changed;
use super::prepare::DIRECTORY;
use super::stamp::file_digest;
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

/// The files under the provider directory of each tree a program is read
/// from, with a digest of each. An edit to any may change what is built.
#[derive(Default, PartialEq, Eq)]
pub(super) struct Files {
    roots: BTreeSet<PathBuf>,
    /// The digest of each file, or why it has none: an editor's dangling
    /// lock file is no reason to stop, and what cannot be opened here cannot
    /// be compiled. A link to a directory has one of where it leads.
    digests: BTreeMap<PathBuf, String>,
}

impl Files {
    /// The files of the trees in `trees`, as they are now. It fails where
    /// a file could be compiled from and not be seen here: a build that did
    /// not know it would be reused after an edit to it.
    pub(super) fn of(trees: &SourceTrees) -> Result<Self, String> {
        Self::read(trees.all().map(directory).collect())
    }

    fn read(roots: BTreeSet<PathBuf>) -> Result<Self, String> {
        let unread = |path: &Path, error: &dyn std::fmt::Display| {
            format!(
                "{} may hold a provider's files and cannot be read: {error}",
                path.display()
            )
        };
        let mut digests = BTreeMap::new();
        for root in roots.iter().filter(|root| root.is_dir()) {
            // A link is followed, as the compiler follows it.
            for entry in WalkDir::new(root).follow_links(true) {
                let (path, digest) = match entry {
                    // `link/../a.hpp` is found from where the link leads,
                    // which its files, read under the link, do not say.
                    Ok(entry) if entry.file_type().is_dir() && entry.path_is_symlink() => {
                        let digest =
                            led_to(entry.path()).map_err(|error| unread(entry.path(), &error))?;
                        (entry.into_path(), digest)
                    }
                    Ok(entry) if entry.file_type().is_dir() => continue,
                    // To open a pipe waits for its writer.
                    Ok(entry) if !entry.file_type().is_file() => {
                        (entry.into_path(), "not a regular file".to_string())
                    }
                    Ok(entry) => {
                        let digest = match file_digest(entry.path()) {
                            Ok(hash) => hash.to_string(),
                            Err(error) if unopened(&error) => error.kind().to_string(),
                            Err(error) => return Err(unread(entry.path(), &error)),
                        };
                        (entry.into_path(), digest)
                    }
                    Err(error) => {
                        let path = error.path().unwrap_or(root).to_path_buf();
                        let digest = match error.io_error() {
                            // A link to a directory above it, whose files
                            // are read there and not again under the link.
                            None => led_to(&path).map_err(|error| unread(&path, &error))?,
                            // A directory that is there and is not listed
                            // may hold files the compiler finds by name.
                            Some(error)
                                if path.is_dir()
                                    || !(unopened(error) || leads_nowhere(&path, error)) =>
                            {
                                return Err(unread(&path, error));
                            }
                            Some(error) => error.kind().to_string(),
                        };
                        (path, digest)
                    }
                };
                digests.insert(path, digest);
            }
        }
        Ok(Self { roots, digests })
    }

    /// Whether nothing has changed since these were read.
    pub(super) fn unchanged(&self) -> Result<bool, String> {
        Ok(*self == Self::read(self.roots.clone())?)
    }

    /// Each file and its digest, in a fixed order.
    pub(super) fn digests(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.digests
            .iter()
            .map(|(path, digest)| (path.as_path(), digest.as_str()))
    }
}

/// Whether `error` says a path leads to nothing, or to nothing this user
/// may open. The compiler, which is run by the same user, fails on it too.
fn unopened(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{NotFound, PermissionDenied};
    matches!(error.kind(), NotFound | PermissionDenied)
}

/// Whether `path` is a link that `error`, of following it, says can lead to
/// no file: it leads to itself, or on through a file. Any other error may
/// pass, and the compiler then find what was not seen here.
fn leads_nowhere(path: &Path, error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{InvalidFilename, NotADirectory};
    path.is_symlink()
        && (matches!(error.kind(), NotADirectory | InvalidFilename) || is_link_loop(error))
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

/// What stands for the link to a directory at `path` among the digests:
/// where it leads, through every link on the way.
fn led_to(path: &Path) -> std::io::Result<String> {
    let directory = fs::canonicalize(path)?;
    // Hashed, as a path need not be text.
    let hash = blake3::hash(directory.as_os_str().as_encoded_bytes());
    Ok(format!("a link to the directory {hash}"))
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
    /// header declares. `object` gives the path of an object by its
    /// source's.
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
                if let Some(what) = lacking(function, &needed, &given) {
                    wrong.push(format!(
                        "{at}: the native function `{}` {what} {}. Its header declares\n    {}",
                        function.name,
                        planned.native.source(),
                        function.prototype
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
                        function.name, function.prototype
                    ));
                }
            }
        }
        said
    }
}

/// Why `function` cannot be linked, where `given` lacks what `needed` asks
/// of it.
fn lacking(function: &Function, needed: &Symbols, given: &Symbols) -> Option<&'static str> {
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
    /// The first native function the provider is for, and how many more, as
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
            ", and is for the native function `{}` of {at}{more}",
            function.name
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
        let lines: BTreeSet<&str> = text.lines().collect();
        let differs = provider
            .functions
            .iter()
            .zip(&self.places)
            .find(|(function, _)| !lines.contains(function.prototype.as_str()));
        if let Some((function, at)) = differs {
            return format!(
                "does not declare the native function `{}` of {at} as `{}`",
                function.name, function.prototype
            );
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
            name: name.to_string(),
            at: Location::new(file, Span::new(0, 0)),
            prototype: format!("int {name}_hgl();"),
            identifier: format!("{name}_hgl"),
            symbol: format!("_ZN1m{}{name}_hgl", name.len() + 4),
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

    /// The name in the object is matched whole: up to its `E`, after the
    /// tag GCC gives a function whose result holds a `std::string`.
    #[test]
    fn a_function_is_known_by_its_name_in_the_object() {
        let planned = planned("");
        let trim = &planned.native.provider.functions[0];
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
        assert_eq!(files.digests().count(), links.len() + 1);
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
            files.digests().collect::<Vec<_>>(),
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
            library: Some("far".to_string()),
            release: Some("1.2.0".to_string()),
            kind: TreeKind::Fetched,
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
                library: None,
                release: None,
                kind,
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
