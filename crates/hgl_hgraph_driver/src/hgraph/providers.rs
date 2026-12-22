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
pub(super) fn root(trees: &SourceTrees, at: Location) -> Result<String, &'static str> {
    match trees.tree(at.file) {
        None => no_provider(at),
        // `hgl prepare` reads the roots a build reads, so nothing writes a
        // header for one of these.
        Some(tree) if tree.kind == TreeKind::Tests => {
            Err("declared under the manifest's `tests`, for which no provider is prepared")
        }
        Some(tree) => directory(tree)
            .into_os_string()
            .into_string()
            .ok()
            // C++ has no escape for either in the name of an included file.
            .filter(|path| !path.contains(['"', '\n']))
            .ok_or("kept in a directory whose name C++ cannot include"),
    }
}

/// The files under the provider directory of each tree a program is read
/// from, with a digest of each. An edit to any may change what is built.
#[derive(Default, PartialEq, Eq)]
pub(super) struct Files {
    roots: BTreeSet<PathBuf>,
    /// The digest of each file, or what kept it from being read: an
    /// editor's dangling lock file is no reason to stop.
    digests: BTreeMap<PathBuf, String>,
}

impl Files {
    /// The files of the trees in `trees`, as they are now.
    pub(super) fn of(trees: &SourceTrees) -> Self {
        Self::read(trees.all().map(directory).collect())
    }

    fn read(roots: BTreeSet<PathBuf>) -> Self {
        let mut digests = BTreeMap::new();
        for root in roots.iter().filter(|root| root.is_dir()) {
            // A link is followed, as the compiler follows it.
            for entry in WalkDir::new(root).follow_links(true) {
                let (path, digest) = match entry {
                    Ok(entry) if entry.file_type().is_dir() => continue,
                    Ok(entry) => {
                        let digest = file_digest(entry.path())
                            .map_or_else(|error| error.kind().to_string(), |hash| hash.to_string());
                        (entry.into_path(), digest)
                    }
                    Err(error) => (
                        error.path().unwrap_or(root).to_path_buf(),
                        error
                            .io_error()
                            .map_or("a loop".into(), |error| error.kind().to_string()),
                    ),
                };
                digests.insert(path, digest);
            }
        }
        Self { roots, digests }
    }

    /// Whether nothing has changed since these were read.
    pub(super) fn unchanged(&self) -> bool {
        *self == Self::read(self.roots.clone())
    }

    /// Each file and its digest, in a fixed order.
    pub(super) fn digests(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.digests
            .iter()
            .map(|(path, digest)| (path.as_path(), digest.as_str()))
    }
}

/// One provider of a build.
struct Planned {
    native: Native,
    /// Where each function is declared, as it is printed.
    places: Vec<String>,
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
            match fs::read(&header) {
                Err(error) => say(&header, &(unread(&error) + &whose), &planned.advice),
                Ok(found) if found == provider.text.as_bytes() => {}
                Ok(found) => match marked(&found) {
                    Some(format) if format > FORMAT => say(
                        &header,
                        &format!("has format {format}, and this hgl writes format {FORMAT}{whose}"),
                        "Use the hgl that wrote it, or a later one",
                    ),
                    _ => say(&header, &planned.difference(&found), &planned.advice),
                },
            }
            let source = planned.native.source();
            match fs::metadata(&source) {
                Ok(found) if found.is_file() => {}
                Ok(_) => say(&source, &format!("is not a file{whose}"), &planned.advice),
                Err(error) => say(&source, &(unread(&error) + &whose), &planned.advice),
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
    match tree {
        Some(tree) if tree.kind == TreeKind::Fetched => format!(
            "It is part of the library `{}`{}, and only its author can repair it: use another \
             release",
            tree.library.as_deref().unwrap_or("?"),
            tree.release
                .as_ref()
                .map_or(String::new(), |release| format!(" at {release}"))
        ),
        Some(tree) if tree.kind == TreeKind::Path => format!(
            "Run `hgl prepare` in {}, and commit the result",
            tree.directory.display()
        ),
        _ => "Run `hgl prepare`, and commit the result".to_string(),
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
        let read = || Files::read(roots.clone());
        let files = read();
        assert!(files.unchanged());
        fs::write(root.join("help/a.hpp"), "b").unwrap();
        assert!(!files.unchanged());
        let files = read();
        fs::write(root.join("b.cpp"), "").unwrap();
        assert!(!files.unchanged());
        fs::remove_file(root.join("b.cpp")).unwrap();
        assert!(files.unchanged());
        fs::remove_file(root.join("help/a.hpp")).unwrap();
        assert!(!files.unchanged());
    }
}
