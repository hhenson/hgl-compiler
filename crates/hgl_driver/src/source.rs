//! Discovers source inputs, then snapshots and parses them with core.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

pub use hgl_analyser::CoreBase;
use hgl_analyser::core_base::read_core;
use hgl_analyser::{Kept, ParsedFile, Program};
use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};
use hgl_parser::ast::{self, AstNode};
use hgl_parser::{Entry, HasSpan, Limits, parse_file};
use hgl_source::SourceMap;
use hgl_stamp_and_path::resolve_path;
use walkdir::WalkDir;

use crate::EXIT_FAILED;
use crate::progress::{self, Phase};
use crate::tree::{SourcePath, SourceTrees, Tree, closeness, depth_over};

/// The local code of a module outside the names its manifest gives it, or in
/// those of a library of the build (LIB-16). The specification catalogues
/// none: the library rules are not its own.
pub const MODULE_OWNER: &str = "module.owner";

/// The local code of a `use` of a library's module where the manifest of the
/// file does not name the library (LIB-12). The specification catalogues
/// none, as for [`MODULE_OWNER`].
pub const IMPORT_UNDECLARED_LIBRARY: &str = "import.undeclared_library";

/// The path of core's module (UNIT-11).
pub const CORE_MODULE: &str = Program::CORE;

/// Read the original bytes. The lexer diagnoses non-UTF-8 source (LEX-16).
pub fn read_source(path: &Path) -> Result<Vec<u8>, ExitCode> {
    fs::read(path).map_err(|error| {
        progress::end();
        eprintln!("hgl: cannot read {}: {error}", path.display());
        ExitCode::from(EXIT_FAILED)
    })
}

/// The source files of a program: each explicit file root, and every
/// `.hgl` file under each root that is a directory.
///
/// The compiler finds a module by the `module` line of its files, so the
/// names and the layout of the files mean nothing to it (owner decision,
/// 2026-11-13). The files come back in a fixed order, by name within each
/// directory, so that a run prints the same thing on every machine; the
/// analyser's result does not depend on the order (UNIT-1).
fn find_sources(roots: &[SourcePath]) -> Result<Vec<SourcePath>, ExitCode> {
    discover_sources(roots, |_, _, _| {})
}

/// Visits every way a file is reached and returns each source once. The
/// visitor gets the written path, canonical identity and first path used
/// for that source, so a path selector can match an alternate spelling.
/// Each source has the tree of the root that reached it; of several, the
/// tree that holds the file most closely. Every root is checked before the
/// first is read (LIB-6).
pub fn discover_sources(
    roots: &[SourcePath],
    visit: impl FnMut(&Path, &Path, &Path),
) -> Result<Vec<SourcePath>, ExitCode> {
    discover(roots, &BTreeSet::new(), visit)
}

/// [`discover_sources`] without the files of `libraries`, the canonical
/// directories of other trees. Such a directory may be inside a root. It is
/// not entered, and no link that lies in it is followed, also where a link
/// outside leads there. So nothing in it can fail the search, and what only
/// its links lead to is not found. A path is a library's where that directory
/// holds it more closely than the directory of the root's own tree does.
pub fn discover_own_sources(
    roots: &[SourcePath],
    libraries: &BTreeSet<PathBuf>,
) -> Result<Vec<SourcePath>, ExitCode> {
    discover(roots, libraries, |_, _, _| {})
}

/// What [`discover_sources`] and [`discover_own_sources`] share.
fn discover(
    roots: &[SourcePath],
    libraries: &BTreeSet<PathBuf>,
    mut visit: impl FnMut(&Path, &Path, &Path),
) -> Result<Vec<SourcePath>, ExitCode> {
    let in_library = |root: &SourcePath, canonical: &Path| {
        let depths = libraries.iter().map(|held| depth_over(held, canonical));
        let library = depths.max().unwrap_or(0);
        library > 0 && library > closeness(root.tree.as_deref(), canonical)
    };
    for root in roots {
        root.check_root().map_err(|reason| {
            progress::end();
            eprintln!("hgl: {reason}");
            ExitCode::from(EXIT_FAILED)
        })?;
    }
    let mut found: Vec<SourcePath> = Vec::new();
    // A file reached twice, through two roots or a link, is read once.
    // `canonicalize` gives a file's one true path, whatever path led to it.
    let mut seen = HashMap::new();
    let mut add = |path: PathBuf, root: &SourcePath, found: &mut Vec<SourcePath>| {
        let identity = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        let index = if let Some(&index) = seen.get(&identity) {
            let source: &mut SourcePath = &mut found[index];
            if source.tree != root.tree
                && closeness(root.tree.as_deref(), &identity)
                    > closeness(source.tree.as_deref(), &identity)
            {
                source.tree.clone_from(&root.tree);
            }
            source.tests |= root.tests;
            index
        } else {
            let index = found.len();
            seen.insert(identity.clone(), index);
            found.push(SourcePath {
                path: path.clone(),
                tree: root.tree.clone(),
                tests: root.tests,
            });
            index
        };
        visit(&path, &identity, &found[index].path);
    };
    for root in roots {
        if root.path.is_file() {
            add(root.path.clone(), root, &mut found);
            continue;
        }
        // A root that holds only a library's files is not a mistaken one.
        let mut left_out = false;
        let base = root
            .tree
            .as_ref()
            .map_or(Path::new("."), |tree| &tree.directory);
        let skip = |path: &Path| {
            let skipped = !libraries.is_empty()
                && leads_into(base, path, |canonical| in_library(root, canonical));
            left_out |= skipped;
            skipped
        };
        let contains_source =
            walk(&root.path, skip, |path| add(path, root, &mut found)).map_err(|error| {
                progress::end();
                eprintln!("hgl: cannot read {}: {error}", root.path.display());
                ExitCode::from(EXIT_FAILED)
            })?;
        if !contains_source && !left_out {
            progress::end();
            eprintln!("hgl: no .hgl file under {}", root.path.display());
            return Err(ExitCode::from(EXIT_FAILED));
        }
    }
    Ok(found)
}

/// Whether `path` ends at a place that is `held`, or is reached through a link
/// that lies at one. `canonicalize` gives only the end, so the shared walk
/// shows each link on the way. `held` is asked of canonical paths. The way
/// begins at `base` where that holds `path`. A path that cannot be resolved
/// before it comes to such a place is not one: opening it says what is wrong.
/// One that cannot be followed further at such a place, as in a directory that
/// may not be searched, is one. Where nothing is there the link has no target,
/// which the walk says of it.
fn leads_into(base: &Path, path: &Path, held: impl Fn(&Path) -> bool) -> bool {
    let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let way = match path.strip_prefix(base) {
        Ok(below) => canonical(base).join(below),
        Err(_) => path.to_path_buf(),
    };
    // Where `part` itself lies, not what it leads to. The `..` of a directory
    // has no name, and is looked up in that directory.
    let place = |part: &Path| {
        let directory = canonical(part.parent().unwrap_or(part));
        match part.file_name() {
            Some(name) => directory.join(name),
            None => directory,
        }
    };
    let mut through = false;
    let end = resolve_path(&way, |part| {
        let found = part.symlink_metadata().inspect_err(|error| {
            through = error.kind() != io::ErrorKind::NotFound && held(&place(part));
        })?;
        if !found.is_symlink() {
            return Ok(None);
        }
        through = held(&place(part));
        if through {
            // Nothing after it matters: the error only ends the walk.
            return Err(io::Error::other("a link that is held"));
        }
        part.read_link().map(Some)
    });
    through || end.is_ok_and(|end| held(&canonical(&end)))
}

/// Visit sources in name order, keeping the written path even through a link.
/// Each walker handles ordinary directories. A linked directory gets its own
/// walker so loop detection never needs to open a directory above a root.
pub fn walk_sources(root: &Path, visit: impl FnMut(PathBuf)) -> io::Result<bool> {
    walk(root, |_| false, visit)
}

/// [`walk_sources`] that leaves out each directory and each link for which
/// `skip` is true, the root among them.
fn walk(
    root: &Path,
    mut skip: impl FnMut(&Path) -> bool,
    mut visit: impl FnMut(PathBuf),
) -> io::Result<bool> {
    if skip(root) {
        return Ok(false);
    }
    let entries = |dir: &Path| {
        WalkDir::new(dir)
            .min_depth(1)
            .sort_by_file_name()
            .into_iter()
    };
    let mut walks = vec![(root.canonicalize()?, entries(root))];
    let mut found = false;
    while let Some((_, walk)) = walks.last_mut() {
        let Some(entry) = walk.next() else {
            walks.pop();
            continue;
        };
        let entry = entry?;
        let mut kind = entry.file_type();
        let path = entry.into_path();
        if kind.is_symlink() {
            // First, as a link left out can be no loop and no fault.
            if skip(&path) {
                continue;
            }
            kind = match fs::metadata(&path) {
                Ok(target) => target.file_type(),
                // A link to nothing is no source file: an editor's lock
                // (`.#m.hgl`) is one. A source that was moved is named.
                Err(err) if err.kind() == io::ErrorKind::NotFound => {
                    if is_source_name(&path) {
                        progress::end();
                        eprintln!("hgl: skipped {}: its link has no target", path.display());
                    }
                    continue;
                }
                Err(err) => {
                    return Err(io::Error::new(
                        err.kind(),
                        format!("{}: {err}", path.display()),
                    ));
                }
            };
            if kind.is_dir() {
                let target = path.canonicalize()?;
                let parent = path
                    .parent()
                    .expect("a non-root entry has a parent")
                    .canonicalize()?;
                // The active route includes the source parent of each link crossed.
                // A sibling alias remains eligible after its walker has finished.
                if parent.starts_with(&target)
                    || walks
                        .iter()
                        .any(|(ancestor, _)| ancestor.starts_with(&target))
                {
                    return Err(io::Error::other(format!(
                        "File system loop found: {} points to an ancestor {}",
                        path.display(),
                        target.display()
                    )));
                }
                walks.push((parent, entries(&path)));
            }
        } else if kind.is_dir() && skip(&path) {
            walk.skip_current_dir();
        }
        if kind.is_file() && is_source_name(&path) {
            found = true;
            visit(path);
        }
    }
    Ok(found)
}

/// Whether a directory's entry is named as a source file is.
fn is_source_name(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "hgl")
}

/// A program read for checking.
pub struct Parsed {
    /// Source text for the parsed files and their diagnostics.
    pub sources: SourceMap,
    /// The parsed files: those found under the roots, in the order
    /// found, and then core's when the compiler supplied them.
    pub files: Vec<ParsedFile>,
    /// The resolved core that every analysis of the program shares (UNIT-11):
    /// the surviving source's, its rejection cases' and a run's replacements'.
    pub kept: Kept,
    /// What the lexer and parser reported.
    pub diagnostics: Diagnostics,
    /// What the parser reported for the documentation examples, where
    /// they are read apart ([`parse_sources_examples_apart`]); empty
    /// where they are in `diagnostics` or not read.
    pub example_diagnostics: Diagnostics,
    /// How many of `files` are core's, supplied by the compiler.
    pub supplied: usize,
    /// The tree each of `files` was found in.
    pub trees: SourceTrees,
}

/// Whether documentation examples are parsed (SDOC-9), and where what
/// the parser reports of them goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Examples {
    /// Not parsed.
    Unread,
    /// Parsed, and reported with the rest of the source.
    Read,
    /// Parsed, and reported apart: for a command that builds or writes
    /// the program without them, and checks its rejection cases with
    /// them (SDOC-6, TST-13).
    Apart,
}

impl Examples {
    fn of(documentation_examples: bool) -> Examples {
        if documentation_examples {
            Examples::Read
        } else {
            Examples::Unread
        }
    }
}

/// The source inputs, read once so a build key and the parser see the
/// same bytes even when a file changes during the build.
pub struct ProgramSources {
    /// Written filenames and their original bytes, in discovery order.
    pub files: Vec<(String, Vec<u8>)>,
    /// The tree each file was found in.
    pub trees: SourceTrees,
}

/// Names shared by diagnostics, test selection and native inventories.
/// Reserve literal names first, including any that look like escaped paths.
pub fn source_names(paths: &[SourcePath]) -> Vec<String> {
    if let Some(names) = paths
        .iter()
        .map(|source| source.path.to_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()
    {
        return names;
    }
    let mut reserved: std::collections::HashSet<_> = paths
        .iter()
        .filter_map(|source| source.path.to_str())
        .map(str::to_owned)
        .collect();
    paths
        .iter()
        .map(|source| {
            if let Some(name) = source.path.to_str() {
                return name.to_owned();
            }
            // OS string debug formatting quotes the path and escapes its bytes.
            let mut escaped = format!("<non-UTF-8 path {:?}>", source.path.as_os_str());
            while !reserved.insert(escaped.clone()) {
                escaped.push('>');
            }
            escaped
        })
        .collect()
}

impl ProgramSources {
    /// Discovers a program's sources and reads their bytes once.
    pub fn read(roots: &[SourcePath]) -> Result<Self, ExitCode> {
        progress::begin(Phase::Reading);
        Self::read_paths(&find_sources(roots)?)
    }

    /// Reads a source list that has already been discovered and ordered.
    pub fn read_paths(paths: &[SourcePath]) -> Result<Self, ExitCode> {
        progress::begin(Phase::Reading);
        let files = paths
            .iter()
            .zip(source_names(paths))
            .map(|(source, name)| Ok((name, read_source(&source.path)?)))
            .collect::<Result<Vec<_>, ExitCode>>()?;
        progress::read(files.len());
        Ok(Self {
            files,
            trees: SourceTrees::of(paths),
        })
    }
}

/// Finds, reads, lexes and parses the source files and the supplied
/// core, for a command that leaves rejection owners out of the program
/// (TST-13): `check`, `doc`, `emit`, `test`, `build` and `run`. Mandatory
/// Core is supplied when every explicit `module core` file owns a
/// rejection case (UNIT-11, TST-18).
pub fn parse_program(
    roots: &[SourcePath],
    limits: Limits,
    documentation_examples: bool,
) -> Result<Parsed, ExitCode> {
    parse_sources(
        &ProgramSources::read(roots)?,
        limits,
        None,
        documentation_examples,
    )
}

/// [`parse_program`], with the documentation examples parsed and what
/// the parser reports of them kept apart, in
/// [`Parsed::example_diagnostics`] (SDOC-6, SDOC-9): for `hgl emit`.
pub fn parse_program_examples_apart(
    roots: &[SourcePath],
    limits: Limits,
) -> Result<Parsed, ExitCode> {
    parse_sources_examples_apart(&ProgramSources::read(roots)?, limits)
}

/// [`parse_sources`], with no replacement, the documentation examples
/// parsed, and what the parser reports of them kept apart, in
/// [`Parsed::example_diagnostics`]: for a command that builds or writes
/// the program without them, and checks its rejection cases with them
/// (SDOC-6, SDOC-9, TST-13).
pub fn parse_sources_examples_apart(
    inputs: &ProgramSources,
    limits: Limits,
) -> Result<Parsed, ExitCode> {
    parse_sources_inner(
        inputs,
        limits,
        None,
        Examples::Apart,
        true,
        CoreBase::shared,
    )
}

/// Finds, reads, lexes and parses the source files and the supplied
/// core, reading every annotation as a comment: for the instrumentation
/// commands, which show the source as written.
pub fn parse_program_as_written(
    roots: &[SourcePath],
    limits: Limits,
    documentation_examples: bool,
) -> Result<Parsed, ExitCode> {
    parse_sources_as_written(
        &ProgramSources::read(roots)?,
        limits,
        documentation_examples,
    )
}

/// Like [`parse_program_as_written`] for an in-memory snapshot. Every
/// file stays in the program, so an annotated core header still supplies
/// core (UNIT-11, TST-18).
pub fn parse_sources_as_written(
    inputs: &ProgramSources,
    limits: Limits,
    documentation_examples: bool,
) -> Result<Parsed, ExitCode> {
    parse_sources_inner(
        inputs,
        limits,
        None,
        Examples::of(documentation_examples),
        false,
        CoreBase::shared,
    )
}

/// Parses the snapshot, with supplied core if the sources have no core
/// module that survives (UNIT-11, TST-18). RUN-2 may substitute the new
/// text of one named file. SDOC-9 examples are parsed only from the
/// explicit inputs and for test analysis.
pub fn parse_sources(
    inputs: &ProgramSources,
    limits: Limits,
    replaced: Option<(&str, &str)>,
    documentation_examples: bool,
) -> Result<Parsed, ExitCode> {
    parse_sources_with_core(
        inputs,
        limits,
        replaced,
        documentation_examples,
        CoreBase::shared,
    )
}

/// As [`parse_sources`], with an explicit source of bundled inputs. The
/// provider is called only if the program needs core (UNIT-11, TST-18).
/// Returning `None` runs the full front end and verification on this check.
pub fn parse_sources_with_core(
    inputs: &ProgramSources,
    limits: Limits,
    replaced: Option<(&str, &str)>,
    documentation_examples: bool,
    core: impl FnOnce() -> Option<Arc<CoreBase>>,
) -> Result<Parsed, ExitCode> {
    parse_sources_inner(
        inputs,
        limits,
        replaced,
        Examples::of(documentation_examples),
        true,
        core,
    )
}

fn parse_sources_inner(
    inputs: &ProgramSources,
    limits: Limits,
    replaced: Option<(&str, &str)>,
    examples: Examples,
    excluding_rejections: bool,
    core: impl FnOnce() -> Option<Arc<CoreBase>>,
) -> Result<Parsed, ExitCode> {
    progress::begin(Phase::Reading);
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut example_diagnostics = Diagnostics::new();
    let mut files = Vec::new();
    for (name, bytes) in &inputs.files {
        let file = match replaced {
            Some((replaced, text)) if replaced == name => sources.add(name, text),
            _ => sources.add_bytes(name, bytes.clone()),
        }
        .map_err(|error| {
            progress::end();
            eprintln!("hgl: {error}");
            ExitCode::from(EXIT_FAILED)
        })?;
        let entry = Entry::SourceFile;
        let tree = parse_file(&sources, file, entry, limits, &mut diagnostics);
        let mut parsed = ParsedFile::new(file, &tree).with_source(sources.file(file).clone());
        if examples != Examples::Unread {
            let sink = match examples {
                Examples::Apart => &mut example_diagnostics,
                _ => &mut diagnostics,
            };
            parsed.examples = hgl_parser::documentation::parse_examples(
                &sources,
                file,
                &parsed.root,
                limits,
                sink,
            );
        }
        files.push(parsed);
    }
    check_owners(&inputs.trees, &files, &mut diagnostics);
    // TST-18: a file that owns a rejection case declares its module for that
    // case alone.
    let owns_case = |file: &ParsedFile| {
        excluding_rejections
            && hgl_runner::file_owns_case(sources.file(file.file), file.file, &file.root)
    };
    check_uses(&inputs.trees, &files, owns_case, &mut diagnostics);
    // A program that brings its own `module core` is checked with that
    // one: this is how core itself is checked. A file whose `module core`
    // line is annotated owns a rejection case and is omitted from the
    // surviving source (TST-18), so it does not supply Core for surviving
    // files (UNIT-11).
    let has_core = files
        .iter()
        .any(|file| declared_module(file).as_deref() == Some(CORE_MODULE) && !owns_case(file));
    progress::parsed(inputs.files.len(), declared_modules(&files));
    let mut supplied = 0;
    if !has_core {
        let core = match core() {
            Some(base) => base.attach(&mut sources),
            None => read_core(&hgl_analyser::CORE_FILES, &mut sources, &mut diagnostics).map_err(
                |error| {
                    progress::end();
                    eprintln!("hgl: {error}");
                    ExitCode::from(EXIT_FAILED)
                },
            )?,
        };
        supplied = core.len();
        files.extend(core);
    }
    Ok(Parsed {
        sources,
        files,
        kept: Kept::new(),
        diagnostics,
        example_diagnostics,
        supplied,
        trees: inputs.trees.clone(),
    })
}

/// LIB-16: a library's modules begin with its name, and a project adds none
/// to those of a library it uses. A file under a root given on the command
/// line has no manifest to be held to (LIB-12).
fn check_owners(trees: &SourceTrees, files: &[ParsedFile], diagnostics: &mut Diagnostics) {
    for file in files {
        let (Some(tree), Some(module)) = (trees.tree(file.file), declared_module(file)) else {
            continue;
        };
        let Err(message) = tree.owns(&module) else {
            continue;
        };
        let path = ast::SourceFile::cast(file.root.clone())
            .and_then(|source| source.module_decl()?.path())
            .expect("a declared module has a path");
        let at = Location::new(file.file, path.syntax().span());
        diagnostics.emit(
            Diagnostic::error(Category::Module, Code::Local(MODULE_OWNER), at, message)
                .with_rule("LIB-16"),
        );
    }
}

/// LIB-12: a `use` names a module of the file's own manifest, of Core, or of
/// a library that manifest names. This is the only check: what an exported
/// declaration reaches is used without an entry, as a file names another
/// module in a `use` only (UNIT-2, UNIT-3). A module that no file declares is
/// the analyser's to report, and so is one of a file that `owns_case`: every
/// other file is read without it. A file under a root given on the command
/// line has no manifest, and is not checked.
fn check_uses(
    trees: &SourceTrees,
    files: &[ParsedFile],
    owns_case: impl Fn(&ParsedFile) -> bool,
    diagnostics: &mut Diagnostics,
) {
    let mut owners: HashMap<String, Vec<&Tree>> = HashMap::new();
    for file in files {
        if let (Some(tree), Some(module)) = (trees.tree(file.file), declared_module(file))
            && !owns_case(file)
        {
            owners.entry(module).or_default().push(tree);
        }
    }
    for file in files {
        let Some(tree) = trees.tree(file.file) else {
            continue;
        };
        let tests = trees.in_tests(file.file);
        let paths = file
            .root
            .children()
            .filter_map(ast::UseDecl::cast)
            .filter_map(|import| import.path())
            .filter(ast::ModulePath::is_complete);
        for path in paths {
            let module = path.dotted();
            let Some(owners) = owners.get(&module) else {
                continue;
            };
            // They differ only where `check_owners` has reported one.
            if module == CORE_MODULE || owners.iter().any(|owner| tree.may_use(owner, tests)) {
                continue;
            }
            let (message, notes) = tree.refusal(&module, owners[0], trees.all());
            let mut refused = Diagnostic::error(
                Category::Module,
                Code::Local(IMPORT_UNDECLARED_LIBRARY),
                Location::new(file.file, path.syntax().span()),
                message,
            )
            .with_rule("LIB-12");
            refused.project_lacks_entry = tree.as_library().is_none();
            diagnostics.emit(notes.into_iter().fold(refused, Diagnostic::with_note));
        }
    }
}

/// UNIT-1, UNIT-11: only a complete path can supply a module to assembly.
/// In particular, a recovered `core.` still needs the bundled core.
fn declared_module(file: &ParsedFile) -> Option<String> {
    ast::SourceFile::cast(file.root.clone())?
        .module_decl()?
        .path()
        .filter(ast::ModulePath::is_complete)
        .map(|path| path.dotted())
}

/// How many modules `files` declare by their `module` lines (UNIT-1):
/// several files of one module count once. For progress only.
fn declared_modules(files: &[ParsedFile]) -> usize {
    files
        .iter()
        .filter_map(declared_module)
        .collect::<std::collections::BTreeSet<_>>()
        .len()
}
