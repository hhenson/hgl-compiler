//! Select Cargo targets before linking an automatic pull request's pack (#4900).
//! Cargo supplies the roots, including explicit test targets. Follow modules
//! from every root, since a path can name a file in another package.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::punctuated::Punctuated;
use syn::visit::Visit;

use super::{Result, changed, doc_tests, list_checks, sdk_fixtures};
use crate::workspace::{Target, Workspace};

/// The test programs that hold unit tests which left their crate's `src`, so
/// that an edit of a test does not compile the crate again (#5592): the crate's
/// folder and the program's root. A change of the crate's source selects them
/// with its library (#5601), and no other integration program.
const UNIT_PROGRAMS: &[(&str, &str)] = &[("crates/hgl_lower", "tests/lower/main.rs")];

/// Whether the program at `root` of the crate in `folder` holds unit tests of
/// the crate's source. Each path may be absolute.
pub(super) fn holds_unit_tests(folder: &Path, root: &Path) -> bool {
    // `ends_with` compares whole parts of a path.
    UNIT_PROGRAMS
        .iter()
        .any(|(krate, program)| folder.ends_with(krate) && root.ends_with(program))
}

/// Each command holds only the switches for its packages and targets.
pub(super) struct Plan {
    /// Cargo invocations with compatible target switches.
    pub(super) commands: Vec<Vec<String>>,
    /// Archive names to check against Cargo's actual output.
    pub(super) expected: BTreeSet<String>,
}

/// What a pull request's pack holds.
pub(super) struct Choice {
    /// The programs to build, or why it has to be the whole workspace's: the
    /// error names the file that caused it.
    pub(super) programs: Result<Plan>,
    /// The changed packages that have documentation tests, or none where the
    /// changes are not known.
    pub(super) docs: Option<Vec<String>>,
}

impl Choice {
    /// Everything, because of `reason`.
    pub(super) fn whole(reason: impl Into<Box<dyn std::error::Error>>) -> Self {
        Self {
            programs: Err(reason.into()),
            docs: None,
        }
    }
}

/// Choose from what differs between `base` and the checkout, before any links start.
pub(super) fn choose(source: &Path, base: &str, workspace: &Workspace) -> Choice {
    // Include removals, mode changes and both ends of a rename, unlike
    // the changed-case plan which only needs surviving edited lines.
    let diff = crate::output(Command::new("git").args([
        "diff",
        "--name-only",
        "-z",
        "--no-renames",
        base,
        "HEAD",
        "--",
    ]));
    choose_from(source, base, diff.map(|diff| diff.stdout), workspace)
}

fn choose_from(source: &Path, base: &str, diff: Result<Vec<u8>>, workspace: &Workspace) -> Choice {
    let diff = match diff.and_then(names) {
        Ok(diff) => diff,
        Err(error) => return Choice::whole(error),
    };
    Choice {
        programs: list_checks::pack_programs(source, base).and_then(|required| {
            let crate_tests = changed::case_limit()? != 0;
            workspace.plan(source, &diff, required, |file| {
                Ok(crate_tests && changed::edits_source(source, base, file)?)
            })
        }),
        docs: Some(workspace.documented(source, &diff)),
    }
}

/// The changed paths, each of which ends with a NUL.
fn names(diff: Vec<u8>) -> Result<String> {
    for name in diff.split(|&byte| byte == 0) {
        if std::str::from_utf8(name).is_err() {
            let shown = String::from_utf8_lossy(name);
            return Err(format!("a path that is not UTF-8: {shown}").into());
        }
    }
    Ok(String::from_utf8(diff)?)
}

/// The programs that the changed files need whatever Rust modules they are.
fn readers(diff: &str) -> BTreeSet<String> {
    let mut programs = BTreeSet::new();
    for name in diff.split_terminator('\0') {
        // STATIC already uses the SDK harness. Keep the fixture consumer
        // independent of that overlap if the list checks move.
        if name.starts_with("crates/hgl_cli/tests/hgraph/fixtures/")
            || sdk_fixtures::is_read_by_a_document(name)
        {
            programs.insert("hgl_cli-test-hgraph".into());
        }
        programs.extend(list_checks::runtime_programs(name));
    }
    // The tests that read a program in HGL while they run (#5637).
    let tests = changed::inputs::readers(diff.as_bytes());
    programs.extend(tests.map(|reader| reader.program.into()));
    programs
}

fn changed_sources(source: &Path, diff: &str) -> Result<BTreeSet<PathBuf>> {
    let mut files = BTreeSet::new();
    let pins = list_checks::pin_paths()?;
    for name in diff.split_terminator('\0') {
        let path = Path::new(name);
        if matches!(
            path.file_name().and_then(|s| s.to_str()),
            Some("Cargo.toml" | "Cargo.lock" | "build.rs")
        ) {
            return Err(format!("build input changed: {name}").into());
        }
        let parts: Vec<_> = name.split('/').collect();
        match parts.as_slice() {
            ["crates", _, "src" | "tests", ..] | ["runtime", "rust", ..]
                if name.ends_with(".rs") =>
            {
                let file = source.join(path);
                if file.is_symlink() || !file.is_file() {
                    return Err(format!("cannot place {name}").into());
                }
                files.insert(file.canonicalize()?);
            }
            ["docs", "releases", ..] => return Err(format!("release cut: {name}").into()),
            ["README.md"] | ["docs" | "examples", ..] => {}
            _ if pins.iter().any(|input| match input.strip_suffix("/**") {
                Some(dir) => path.starts_with(dir),
                None => input == name,
            }) => {}
            ["crates", _, "tests", ..] if !name.ends_with(".rs") => {}
            // `readers` gives the programs that take it in (#5379).
            ["runtime", ..] if !list_checks::runtime_programs(name).is_empty() => {}
            _ => return Err(format!("unknown input: {name}").into()),
        }
    }
    Ok(files)
}

// Only skip a production file after its owner is known. An item macro
// or an unfamiliar attribute might generate tests, even without #[test].
#[derive(Default)]
struct PossibleTests(bool);

impl<'ast> Visit<'ast> for PossibleTests {
    fn visit_item_macro(&mut self, _: &'ast syn::ItemMacro) {
        self.0 = true;
    }

    fn visit_attribute(&mut self, attr: &'ast syn::Attribute) {
        if ![
            "doc", "allow", "deny", "warn", "expect", "forbid", "cfg", "path", "inline", "must_use",
        ]
        .iter()
        .any(|name| attr.path().is_ident(*name))
        {
            self.0 = true;
        }
    }
}

fn may_hold_tests(source: &Path, file: &Path) -> Result<bool> {
    let relative = file.strip_prefix(source)?;
    // A crate of the runtime lies deeper than one of `crates/`.
    let mut folders = relative.iter();
    if folders.find(|dir| *dir == "src" || *dir == "tests") != Some("src".as_ref()) {
        return Ok(true);
    }
    let mut tests = PossibleTests::default();
    let syntax = syn::parse_file(&fs::read_to_string(file)?)
        .map_err(|error| format!("{}: {error}", relative.display()))?;
    tests.visit_file(&syntax);
    Ok(tests.0)
}

// Cargo applies the union of target switches to all named packages.
// Batch links together unless that would build a target we left out
// (e.g. another package's test of the same name).
#[derive(Default)]
struct Batch {
    packages: Vec<String>,
    selected: BTreeSet<Vec<String>>,
    excluded: BTreeSet<Vec<String>>,
}

impl Batch {
    fn command(self) -> Vec<String> {
        self.packages
            .into_iter()
            .chain(self.selected.into_iter().flatten())
            .collect()
    }
}

impl Workspace {
    /// An error here requests a workspace build.
    fn plan(
        &self,
        source: &Path,
        diff: &str,
        mut required: BTreeSet<String>,
        edits_source: impl Fn(&Path) -> Result<bool>,
    ) -> Result<Plan> {
        let mut others = String::new();
        for name in diff.split_terminator('\0') {
            let programs = self.rebuilt(source, name)?;
            if programs.is_empty() {
                others.extend([name, "\0"]);
            }
            required.extend(programs);
        }
        let mut files = changed_sources(source, &others)?;
        // A test that embeds a changed program needs its own program in the pack (#5927).
        files.extend(changed::embedded::readers(source, diff.as_bytes())?.into_keys());
        // A non-`.rs` file can still be compiled via a literal `include!` (#6064).
        // Pass surviving candidates to `select_with` without requiring an owner
        // for files that no target includes.
        let mut optional = BTreeSet::new();
        for name in others.split_terminator('\0') {
            if name.ends_with(".rs") {
                continue;
            }
            if let Ok(file) = source.join(name).canonicalize()
                && file.is_file()
            {
                optional.insert(file);
            }
        }
        required.extend(readers(diff));
        self.select_with(source, &files, &optional, required, edits_source)
    }

    /// The test programs that Cargo builds by the changed file `name`, where
    /// that is the manifest or the build script of a runtime package: those of
    /// the package and of each one that depends on it through normal or build
    /// dependencies, together with the tests of any package that lists one of
    /// those under `[dev-dependencies]` without propagating further.
    fn rebuilt(&self, source: &Path, name: &str) -> Result<BTreeSet<String>> {
        let mut folders = BTreeSet::new();
        if name.starts_with("runtime/") {
            let file = source.join(name);
            for package in &self.packages {
                let folder = package.folder()?;
                if file == package.manifest_path || file == folder.join("build.rs") {
                    folders.insert(folder);
                }
            }
        }
        let mut known = 0;
        while known < folders.len() {
            known = folders.len();
            for package in &self.packages {
                let mut uses = package
                    .dependencies
                    .iter()
                    .filter(|used| used.kind.as_deref() != Some("dev"));
                if uses.any(|used| {
                    used.path
                        .as_deref()
                        .is_some_and(|dir| folders.contains(dir))
                }) {
                    folders.insert(package.folder()?);
                }
            }
        }
        let mut development = BTreeSet::new();
        for package in &self.packages {
            let folder = package.folder()?;
            if package.dependencies.iter().any(|used| {
                used.kind.as_deref() == Some("dev")
                    && used
                        .path
                        .as_deref()
                        .is_some_and(|dir| folders.contains(dir))
            }) {
                development.insert(folder);
            }
        }
        let mut programs = BTreeSet::new();
        for package in &self.packages {
            let folder = package.folder()?;
            if folders.contains(folder) || development.contains(folder) {
                for target in package.targets.iter().filter(|target| target.test) {
                    programs.insert(package.program(target)?);
                }
            }
        }
        Ok(programs)
    }

    /// The packages with documentation tests of whose library a source, or a file
    /// that its documentation includes, is changed (#5379).
    fn documented(&self, source: &Path, diff: &str) -> Vec<String> {
        let changed: Vec<_> = diff
            .split_terminator('\0')
            .map(|name| source.join(name))
            .collect();
        let mut packages = Vec::new();
        for package in &self.packages {
            let mut targets = package.targets.iter();
            let Some(library) = targets.find(|target| target.doctest && target.kind == ["lib"])
            else {
                continue;
            };
            let Some(src) = library.src_path.parent() else {
                continue;
            };
            let folder = package.manifest_path.parent().unwrap_or(src);
            let script = folder.join("build.rs");
            // Where the sources cannot all be found, any change can be one.
            let files = library_files(source, library, src).ok();
            let included = files
                .as_ref()
                .and_then(|files| doc_tests::included(folder, files));
            let touched = changed.iter().any(|file| {
                file.starts_with(src)
                    || *file == script
                    || *file == package.manifest_path
                    || files.as_ref().is_none_or(|files| files.contains(file))
                    || included.as_ref().is_none_or(|files| files.contains(file))
            });
            let any = |files| doc_tests::any_of_files(folder, files);
            if touched && files.as_ref().is_none_or(any) {
                packages.push(package.name.clone());
            }
        }
        packages
    }

    /// A file for which `edits_source` holds also selects the library or binary
    /// that owns it, for the unit tests near the change (#5287), and the
    /// programs of `UNIT_PROGRAMS` in that crate.
    #[cfg(test)]
    fn select(
        &self,
        source: &Path,
        files: &BTreeSet<PathBuf>,
        expected: BTreeSet<String>,
        edits_source: impl Fn(&Path) -> Result<bool>,
    ) -> Result<Plan> {
        self.select_with(source, files, &BTreeSet::new(), expected, edits_source)
    }

    /// A file for which `edits_source` holds also selects the library or binary
    /// that owns it, for the unit tests near the change (#5287), and the
    /// programs of `UNIT_PROGRAMS` in that crate.
    ///
    /// Files in `files` must be claimed by a target; files in `optional` select
    /// any target that includes them without failing when none does (#6064).
    fn select_with(
        &self,
        source: &Path,
        files: &BTreeSet<PathBuf>,
        optional: &BTreeSet<PathBuf>,
        mut expected: BTreeSet<String>,
        edits_source: impl Fn(&Path) -> Result<bool>,
    ) -> Result<Plan> {
        let mut missing = files.clone();
        let mut needed = expected.clone();
        let mut groups = Vec::<Batch>::new();
        for package in &self.packages {
            let src = package.folder()?.join("src");
            let mut batch = Batch::default();
            // The library and the binaries come first: they tell whether the
            // change edits source of the crate.
            let is_unit = |kind: &String| matches!(kind.as_str(), "lib" | "bin");
            let (units, others): (Vec<_>, Vec<_>) = package
                .targets
                .iter()
                .partition(|target| target.kind.iter().any(is_unit));
            let mut source_edited = false;
            for target in units.into_iter().chain(others) {
                let id = package.program(target)?;
                let kind = &target.kind[0];
                let mut selected = needed.remove(&id);
                // Cargo's tests leave these out, and clippy compiles them: a
                // change of one is known and needs no program.
                let untested = !target.test && matches!(kind.as_str(), "bench" | "example");
                if (target.test || untested) && (!files.is_empty() || !optional.is_empty()) {
                    let unit = is_unit(kind);
                    for (path, module) in modules(source, &target.src_path)? {
                        if !files.contains(&path) && !optional.contains(&path) {
                            continue;
                        }
                        missing.remove(&path);
                        let edited =
                            unit && !module.test && path.starts_with(&src) && edits_source(&path)?;
                        source_edited |= edited;
                        selected = selected
                            || target.test
                                && (edited || kind == "test" || may_hold_tests(source, &path)?);
                    }
                    selected |= target.test
                        && source_edited
                        && holds_unit_tests(package.folder()?, &target.src_path);
                }
                let switch = match kind.as_str() {
                    "lib" => vec!["--lib".into()],
                    "bin" | "test" | "example" | "bench" => {
                        vec![format!("--{kind}"), target.name.clone()]
                    }
                    _ if !selected => continue,
                    _ => return Err(format!("unknown target kind {kind}").into()),
                };
                if selected {
                    expected.insert(id);
                    batch.selected.insert(switch);
                } else {
                    batch.excluded.insert(switch);
                }
            }
            if batch.selected.is_empty() {
                continue;
            }
            batch.packages.extend(["-p".into(), package.name.clone()]);
            if let Some(group) = groups.iter_mut().find(|group| {
                group.selected.is_disjoint(&batch.excluded)
                    && group.excluded.is_disjoint(&batch.selected)
            }) {
                group.packages.extend(batch.packages);
                group.selected.extend(batch.selected);
                group.excluded.extend(batch.excluded);
            } else {
                groups.push(batch);
            }
        }
        let missing: Vec<_> = missing
            .iter()
            .map(|file| file.strip_prefix(source).unwrap_or(file))
            .collect();
        if !missing.is_empty() || !needed.is_empty() {
            return Err(
                format!("unplaced sources {missing:?} or missing harnesses {needed:?}").into(),
            );
        }
        let commands = groups.into_iter().map(Batch::command).collect();
        Ok(Plan { commands, expected })
    }
}

/// The Rust files below `src` and the library's modules, one of which can lie elsewhere.
fn library_files(source: &Path, library: &Target, src: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut files: BTreeSet<_> = modules(source, &library.src_path)?.into_keys().collect();
    for entry in walkdir::WalkDir::new(src) {
        let path = entry?.into_path();
        if path.extension().is_some_and(|end| end == "rs") {
            files.insert(path);
        }
    }
    Ok(files)
}

/// A source file's place in its program.
#[derive(Clone, Default)]
pub(crate) struct Module {
    /// The names from the root, as in the path of a test.
    pub(crate) path: Vec<String>,
    /// Whether the module is compiled for tests alone.
    pub(crate) test: bool,
}

impl Module {
    fn child(&self, name: &str, attrs: &[syn::Attribute]) -> Self {
        let mut path = self.path.clone();
        path.push(name.into());
        Self {
            path,
            test: self.test || attrs.iter().any(|attr| cfg_test(&attr.meta)),
        }
    }
}

/// Whether a `cfg` holds only in a test build.
pub(super) fn cfg_test(meta: &syn::Meta) -> bool {
    fn needs_test(condition: &syn::Meta) -> bool {
        let syn::Meta::List(list) = condition else {
            return condition.path().is_ident("test");
        };
        let parts = list
            .parse_args_with(Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated)
            .unwrap_or_default();
        if list.path.is_ident("all") {
            parts.iter().any(needs_test)
        } else {
            list.path.is_ident("any") && !parts.is_empty() && parts.iter().all(needs_test)
        }
    }
    let syn::Meta::List(list) = meta else {
        return false;
    };
    list.path.is_ident("cfg")
        && list
            .parse_args::<syn::Meta>()
            .is_ok_and(|it| needs_test(&it))
}

/// The modules that a walk from a program's root found.
#[derive(Default)]
pub(crate) struct Modules {
    pub(crate) files: BTreeMap<PathBuf, Module>,
    /// The first module that could not be followed. Those beside it are in
    /// `files` all the same.
    pub(crate) error: Option<Box<dyn std::error::Error>>,
}

/// The source files of the program with this root. An error where one of its
/// modules cannot be followed.
fn modules(source: &Path, root: &Path) -> Result<BTreeMap<PathBuf, Module>> {
    let Modules { files, error } = known_modules(source, root);
    error.map_or(Ok(files), Err)
}

/// The source files of the program with this root, as far as they are known.
pub(crate) fn known_modules(source: &Path, root: &Path) -> Modules {
    let mut modules = Modules::default();
    if let Err(error) = collect(source, root, true, Module::default(), &mut modules) {
        modules.error.get_or_insert(error);
    }
    modules
}

/// Where an item file stands when [`collect_in`] walks its children.
#[derive(Clone, Copy)]
enum Scope<'a> {
    /// A module file: `owns_dir` says whether `mod name;` looks beside it.
    Module(bool),
    /// A literal `include!`: `mod` and `#[path]` keep the enclosing module's folders,
    /// while a nested `include!` resolves beside the included file itself.
    Included { dir: &'a Path, path_dir: &'a Path },
}

// Roots, mod.rs and files loaded by #[path] own their containing directory.
// A conventional foo.rs instead looks for children under foo/.
fn collect(
    source: &Path,
    file: &Path,
    owns_dir: bool,
    module: Module,
    modules: &mut Modules,
) -> Result<()> {
    collect_in(source, file, Scope::Module(owns_dir), module, modules)
}

fn collect_in(
    source: &Path,
    file: &Path,
    scope: Scope<'_>,
    module: Module,
    modules: &mut Modules,
) -> Result<()> {
    let file = file
        .canonicalize()
        .map_err(|e| format!("{}: {e}", file.display()))?;
    let ambiguous =
        || -> Box<dyn std::error::Error> { format!("ambiguous module {}", file.display()).into() };
    if !file.starts_with(source) {
        return Err(ambiguous());
    }
    if let Some(known) = modules.files.get(&file) {
        // A file that is a test's in one place and source in another is source.
        if module.test || !known.test {
            return Err(ambiguous());
        }
        modules.error.get_or_insert_with(ambiguous);
    }
    modules.files.insert(file.clone(), module.clone());
    let text = fs::read_to_string(&file)?;
    // Skip leaf files without parsing their function bodies.
    static MODULE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\b(mod|include)\b").unwrap());
    if !MODULE.is_match(&text) {
        return Ok(());
    }
    let parent = file.parent().ok_or("missing module parent")?;
    let owned;
    let (dir, path_dir) = match scope {
        Scope::Module(owns_dir) => {
            owned = if owns_dir {
                parent.to_owned()
            } else {
                file.with_extension("")
            };
            (owned.as_path(), parent)
        }
        Scope::Included { dir, path_dir } => (dir, path_dir),
    };
    // The error of a child names each file from the root to it.
    let named = |error: &dyn std::fmt::Display| {
        let shown = file.strip_prefix(source).unwrap_or(&file);
        format!("{}: {error}", shown.display())
    };
    let syntax = syn::parse_file(&text).map_err(|error| named(&error))?;
    let known = modules.error.is_some();
    children(
        source,
        &syntax.items,
        dir,
        (path_dir, parent),
        &module,
        modules,
    );
    if !known {
        modules.error = modules.error.take().map(|error| named(&error).into());
    }
    Ok(())
}

// A macro can declare a module shared with a different root. Even if
// that other root accounts for the changed file, we cannot drop this one.
// Inline module bodies are safe when their own tokens contain no file modules.
fn unresolved_modules(tokens: TokenStream) -> bool {
    let mut tokens = tokens.into_iter();
    while let Some(token) = tokens.next() {
        match token {
            TokenTree::Group(group) if unresolved_modules(group.stream()) => return true,
            TokenTree::Ident(word) if word == "include" => return true,
            TokenTree::Ident(word) if word == "mod" => {
                let mut name = tokens.next();
                if matches!(&name, Some(TokenTree::Punct(p)) if p.as_char() == '$') {
                    name = tokens.next();
                }
                if !matches!(name, Some(TokenTree::Ident(_))) {
                    return true;
                }
                let Some(TokenTree::Group(body)) = tokens.next() else {
                    return true;
                };
                if body.delimiter() != Delimiter::Brace || unresolved_modules(body.stream()) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// The file that an item macro includes, as the macro names it. None for any other macro,
/// and for an `include!` of a computed path.
fn included(mac: &syn::Macro) -> Option<String> {
    let path: Vec<_> = mac.path.segments.iter().map(|part| &part.ident).collect();
    let known = match path.as_slice() {
        [name] => *name == "include",
        [root, name] => (*root == "std" || *root == "core") && *name == "include",
        _ => false,
    };
    let file = known.then(|| mac.parse_body::<syn::LitStr>().ok())??;
    Some(file.value())
}

/// Follow each module among `items`. One that fails leaves the others known.
/// The two folders are that of a `#[path]` and that of the file itself, which
/// differ within an inline module.
fn children(
    source: &Path,
    items: &[syn::Item],
    dir: &Path,
    (path_dir, file_dir): (&Path, &Path),
    parent: &Module,
    modules: &mut Modules,
) {
    for item in items {
        if let Err(error) = child(source, item, dir, (path_dir, file_dir), parent, modules) {
            modules.error.get_or_insert(error);
        }
    }
}

fn child(
    source: &Path,
    item: &syn::Item,
    dir: &Path,
    (path_dir, file_dir): (&Path, &Path),
    parent: &Module,
    modules: &mut Modules,
) -> Result<()> {
    // The items of an included file stand in this module: `mod` and `#[path]` keep the
    // enclosing module's folders, while a nested `include!` resolves beside the included file.
    if let syn::Item::Macro(item) = item
        && let Some(file) = included(&item.mac)
    {
        let mut module = parent.clone();
        module.test |= item.attrs.iter().any(|attr| cfg_test(&attr.meta));
        return collect_in(
            source,
            &file_dir.join(file),
            Scope::Included { dir, path_dir },
            module,
            modules,
        );
    }
    if let syn::Item::Macro(item) = item
        && (item
            .mac
            .path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "include")
            || unresolved_modules(item.mac.tokens.clone()))
    {
        return Err("macro may load an external module".into());
    }
    let syn::Item::Mod(module) = item else {
        return Ok(());
    };
    let mut explicit = None;
    for attr in &module.attrs {
        if attr.path().is_ident("cfg_attr") {
            return Err("conditional module attributes".into());
        }
        if attr.path().is_ident("path") {
            let syn::Meta::NameValue(value) = &attr.meta else {
                return Err("unknown module path".into());
            };
            let syn::Expr::Lit(literal) = &value.value else {
                return Err("computed module path".into());
            };
            let syn::Lit::Str(path) = &literal.lit else {
                return Err("non-string module path".into());
            };
            explicit = Some(path_dir.join(path.value()));
        }
    }
    let name = module.ident.to_string();
    let place = parent.child(&name, &module.attrs);
    let default = dir.join(name.trim_start_matches("r#"));
    if let Some((_, items)) = &module.content {
        let child = explicit.unwrap_or(default);
        children(source, items, &child, (&child, file_dir), &place, modules);
    } else if let Some(path) = explicit {
        collect(source, &path, true, place, modules)?;
    } else {
        let flat = default.with_extension("rs");
        let nested = default.join("mod.rs");
        match (flat.is_file(), nested.is_file()) {
            (true, false) => collect(source, &flat, false, place, modules)?,
            (false, true) => collect(source, &nested, true, place, modules)?,
            _ => return Err(format!("cannot resolve {}", default.display()).into()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{Dependency, Package};

    /// A path in a temporary test directory, which is no repository input.
    fn temporary_path(directory: &Path, relative: &str) -> PathBuf {
        let mut path = directory.to_path_buf();
        path.push(relative);
        path
    }

    // #4900: use the real roots and shared helper, including the driver's
    // cross-package #[path]. The tester has the sources but no Cargo.
    #[test]
    fn every_root_of_a_shared_module_is_selected() -> Result<()> {
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        let package = |name: &str, paths: &[&str]| {
            let dir = match name {
                "hgl_analyser" => source.join("crates/hgl_analyser"),
                "hgl_driver" => source.join("crates/hgl_driver"),
                _ => unreachable!("a shared-module test package"),
            };
            Package {
                name: name.into(),
                manifest_path: dir.join("Cargo.toml"),
                dependencies: Vec::new(),
                targets: paths
                    .iter()
                    .map(|path| Target {
                        name: Path::new(path)
                            .file_stem()
                            .unwrap()
                            .to_str()
                            .unwrap()
                            .into(),
                        kind: vec!["test".into()],
                        test: true,
                        doctest: false,
                        src_path: dir.join(path),
                    })
                    .collect(),
            }
        };
        let manifest: toml::Value = toml::from_str(&fs::read_to_string(
            source.join("crates/hgl_analyser/Cargo.toml"),
        )?)?;
        let mut roots: Vec<_> = manifest["test"]
            .as_array()
            .unwrap()
            .iter()
            .map(|test| test["path"].as_str().unwrap())
            .collect();
        // Cargo also discovers top-level tests without a manifest entry.
        roots.push("tests/endpoint_capture.rs");
        let analyser = package("hgl_analyser", &roots);
        let mut expected: BTreeSet<_> = analyser
            .targets
            .iter()
            .filter(|target| target.src_path.parent().unwrap().ends_with("analyser"))
            .map(|target| format!("hgl_analyser-test-{}", target.name))
            .collect();
        expected.insert("hgl_analyser-test-endpoint_capture".into());
        expected.insert("hgl_driver-test-shared_core".into());
        let workspace = Workspace {
            packages: vec![analyser, package("hgl_driver", &["tests/shared_core.rs"])],
        };
        for path in ["mod.rs", "groups.rs"] {
            let files = changed_sources(
                &source,
                &format!("crates/hgl_analyser/tests/analyser/common/{path}\0"),
            )?;
            let plan = workspace.select(&source, &files, BTreeSet::new(), |_| Ok(true))?;
            assert_eq!(plan.expected, expected);
        }
        let files = changed_sources(
            &source,
            "crates/hgl_analyser/tests/analyser/aggregate_candidates.rs\0",
        )?;
        let plan = workspace.select(&source, &files, BTreeSet::new(), |_| Ok(true))?;
        assert_eq!(
            plan.expected,
            BTreeSet::from(["hgl_analyser-test-analyser_calls".into()])
        );
        Ok(())
    }

    /// #5379: a runtime file builds what takes it in, and no other program.
    #[test]
    fn a_runtime_file_selects_the_programs_that_take_it_in() -> Result<()> {
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        let header = "runtime/hgraph/include/hglrt/endpoints.h\0";
        assert!(changed_sources(&source, header)?.is_empty());
        let programs = readers(header);
        assert!(programs.contains("hgl_hgraph-lib-hgl_hgraph"));
        for other in ["hgl_analyser", "hgl_lower", "hgl_rust-", "hgl_value_rules"] {
            assert!(!programs.iter().any(|name| name.starts_with(other)));
        }
        let cases = readers("runtime/hgraph/tests/text_cases.inc\0");
        assert!(cases.contains("hgl_value_rules-lib-hgl_value_rules"));
        assert!(cases.contains("hgl_rust-lib-hgl_rust"));
        // #5637: so does a program in HGL that a Rust test reads.
        let pricing = readers("examples/pricing/pricing.hgl\0");
        assert!(pricing.contains("hgl_rust_driver-lib-hgl_rust_driver"));

        // A Rust file is also followed to the targets that have it as a module.
        let engine = source.join("runtime/rust");
        let target = |kind: &str, name: &str, test, path: &str| Target {
            name: name.into(),
            kind: vec![kind.into()],
            test,
            doctest: false,
            src_path: engine.join(path),
        };
        let workspace = Workspace {
            packages: vec![Package {
                name: "hgl_engine".into(),
                manifest_path: engine.join("Cargo.toml"),
                dependencies: Vec::new(),
                targets: vec![
                    target("test", "window", true, "tests/window.rs"),
                    target("bench", "table", true, "benches/table.rs"),
                    target("bench", "decisions", false, "benches/decisions.rs"),
                ],
            }],
        };
        for (path, expected) in [
            ("tests/window.rs", Some("rust-test-window")),
            ("benches/table/updates.rs", Some("rust-bench-table")),
            ("benches/decisions/typed.rs", None),
        ] {
            let files = changed_sources(&source, &format!("runtime/rust/{path}\0"))?;
            let plan = workspace.select(&source, &files, BTreeSet::new(), |_| Ok(true))?;
            let expected: BTreeSet<_> = expected.into_iter().map(str::to_owned).collect();
            assert_eq!(plan.expected, expected, "{path}");
        }
        Ok(())
    }

    /// #5379: what a real change of the runtime builds, with Cargo's own
    /// targets. A manifest is also an input of the packages that depend on it.
    #[test]
    fn a_runtime_change_builds_no_compiler_stage() -> Result<()> {
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        let workspace = Workspace::of_tree(&source)?;
        let header = "runtime/hgraph/include/hglrt/structs.h";
        let plan = workspace.plan(&source, header, BTreeSet::new(), |_| Ok(true))?;
        assert_eq!(plan.expected, list_checks::runtime_programs(header));
        for (path, programs) in [
            (
                "runtime/rust/Cargo.toml",
                [
                    "rust-lib-hgl_engine",
                    "test_host-lib-hgl_test_host",
                    "hgl_build_tool-test-baseline",
                    "hgl_rust-test-runtime",
                ]
                .as_slice(),
            ),
            (
                "runtime/rust/test_host/Cargo.toml",
                &["test_host-lib-hgl_test_host", "hgl_rust-test-runtime"],
            ),
            ("runtime/rust/net/Cargo.toml", &["net_tcp-lib-hgl_net_tcp"]),
        ] {
            let plan = workspace.plan(&source, path, BTreeSet::new(), |_| Ok(true))?;
            for program in programs {
                assert!(plan.expected.contains(*program), "{path}: {program}");
            }
            for stage in ["hgl_analyser-", "hgl_lower-", "hgl_hgraph-", "hgl_cli-lib"] {
                let other = plan.expected.iter().find(|name| name.starts_with(stage));
                assert_eq!(other, None, "{path}");
            }
        }
        for path in [
            "crates/hgl_lower/Cargo.toml",
            "runtime/rust/gone/Cargo.toml",
        ] {
            let error = workspace
                .plan(&source, path, BTreeSet::new(), |_| Ok(true))
                .err();
            let error = error.ok_or("a plan")?.to_string();
            assert!(error.contains(path), "{error}");
        }
        Ok(())
    }

    /// #6122: a `[dev-dependencies]` edge selects that package's own tests
    /// (including when it depends on a transitive normal dependent of the
    /// changed runtime package), and does not propagate to its consumers.
    #[test]
    fn dev_dependencies_of_runtime_packages_do_not_propagate() -> Result<()> {
        let source = Path::new("/workspace");
        let package = |folder: &str, name: &str, dependencies: Vec<Dependency>| Package {
            name: name.into(),
            manifest_path: source.join(folder).join("Cargo.toml"),
            dependencies,
            targets: vec![Target {
                name: name.into(),
                kind: vec!["lib".into()],
                test: true,
                doctest: false,
                src_path: source.join(folder).join("src/lib.rs"),
            }],
        };
        let dep = |folder: &str, kind: Option<&str>| Dependency {
            path: Some(source.join(folder)),
            kind: kind.map(str::to_owned),
        };
        let workspace = Workspace {
            packages: vec![
                package("runtime/engine", "engine", Vec::new()),
                package("runtime/host", "host", vec![dep("runtime/engine", None)]),
                package(
                    "crates/driver",
                    "driver",
                    vec![dep("runtime/host", Some("dev"))],
                ),
                package("crates/cli", "cli", vec![dep("crates/driver", None)]),
                package(
                    "crates/other",
                    "other",
                    vec![dep("crates/driver", Some("dev"))],
                ),
            ],
        };
        let programs = workspace.rebuilt(source, "runtime/engine/Cargo.toml")?;
        let expected = BTreeSet::from([
            "engine-lib-engine".into(),
            "host-lib-host".into(),
            "driver-lib-driver".into(),
        ]);
        assert_eq!(programs, expected);
        Ok(())
    }

    /// #5379: no other change builds documentation tests.
    #[test]
    fn documentation_tests_are_those_of_a_changed_library() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = &root.path().canonicalize()?;
        let mut packages = Vec::new();
        for (name, doctest, text) in [
            ("some", true, "/// ```\n/// f();\n/// ```\npub fn f() {}"),
            ("none", true, "/// Words.\npub fn f() {}"),
            ("unread", true, "fn f( {"),
            ("off", false, "/// ```\n/// f();\n/// ```\npub fn f() {}"),
            ("guided", true, "#![doc = include_str!(\"../guide.md\")]"),
            (
                "given",
                true,
                "macro_rules! m { ($d:expr) => { #[doc = $d] pub fn f() {} } }\n\
                 m!(include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../given.md\")));\n\
                 const OTHER: &str = include_str!(\"other.txt\");",
            ),
            (
                "apart",
                true,
                "#[path = \"../../parts/part.rs\"]\nmod part;",
            ),
        ] {
            let dir = source.join(name);
            fs::create_dir_all(temporary_path(&dir, "src"))?;
            let library = temporary_path(&dir, "src/lib.rs");
            fs::write(&library, text)?;
            packages.push(Package {
                name: name.into(),
                manifest_path: temporary_path(&dir, "Cargo.toml"),
                dependencies: Vec::new(),
                targets: vec![Target {
                    name: name.into(),
                    kind: vec!["lib".into()],
                    test: true,
                    doctest,
                    src_path: library,
                }],
            });
        }
        fs::create_dir(source.join("parts"))?;
        fs::write(
            source.join("parts/part.rs"),
            "/// ```\n/// f();\n/// ```\nfn f() {}",
        )?;
        let guide = source.join("guided/guide.md");
        fs::write(&guide, "A call:\n\n```\nf();\n```\n")?;
        let workspace = Workspace { packages };
        for (diff, expected) in [
            (
                "guided/guide.md\0given/src/other.md\0",
                &["guided", "given"][..],
            ),
            ("given.md\0guide.md\0", &["given"]),
            ("parts/part.rs\0", &["apart"]),
            ("some/src/other.rs\0", &["some"]),
            ("some/Cargo.toml\0unread/build.rs\0", &["some", "unread"]),
            ("none/src/lib.rs\0off/src/lib.rs\0", &[]),
            ("some/tests/all.rs\0some_more/src/lib.rs\0", &[]),
        ] {
            assert_eq!(workspace.documented(source, diff), expected, "{diff}");
        }
        // A guide of words alone has no test, whatever of the package changes.
        fs::write(&guide, "Words.\n\n```text\na --> b\n```\n")?;
        let diff = "guided/guide.md\0guided/src/lib.rs\0";
        assert!(workspace.documented(source, diff).is_empty());
        // That a source cannot be read does not hide why all is built.
        let diff = Ok(b"unread/Cargo.toml\0".to_vec());
        let choice = choose_from(source, "HEAD", diff, &workspace);
        assert!(choice.programs.is_err());
        assert_eq!(choice.docs.as_deref(), Some(&["unread".to_owned()][..]));
        // What the build script writes is not known here, so any change can be it.
        fs::write(
            source.join("guided/src/lib.rs"),
            "#![doc = include_str!(concat!(env!(\"OUT_DIR\"), \"/made.md\"))]",
        )?;
        assert_eq!(workspace.documented(source, "README.md\0"), ["guided"]);
        Ok(())
    }

    /// #5379: where the changes are not known, all is built, and the last line says why.
    #[test]
    fn unknown_changes_build_everything() {
        let workspace = Workspace {
            packages: Vec::new(),
        };
        for (diff, reason) in [
            (Ok(b"a\0docs/\xff.md\0".to_vec()), "docs/"),
            (Err("git: no such commit".into()), "no such commit"),
        ] {
            let choice = choose_from(Path::new("."), "HEAD", diff, &workspace);
            assert!(choice.docs.is_none());
            let error = choice.programs.err().expect("no selection").to_string();
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn a_direct_owner_does_not_hide_a_macro_owner() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        let dir = source.join("crates/sample/tests");
        fs::create_dir_all(&dir)?;
        fs::write(temporary_path(&dir, "shared.rs"), "#[test] fn shared() {}")?;
        fs::write(temporary_path(&dir, "direct.rs"), "mod shared;")?;
        let workspace = Workspace {
            packages: vec![Package {
                name: "sample".into(),
                manifest_path: source.join("crates/sample/Cargo.toml"),
                dependencies: Vec::new(),
                targets: ["direct", "indirect"]
                    .into_iter()
                    .map(|name| Target {
                        name: name.into(),
                        kind: vec!["test".into()],
                        test: true,
                        doctest: false,
                        src_path: temporary_path(&dir, &format!("{name}.rs")),
                    })
                    .collect(),
            }],
        };
        let files = changed_sources(&source, "crates/sample/tests/shared.rs")?;
        for indirect in [
            "macro_rules! load { () => { mod shared; } } load!();",
            r#"include!(concat!("shared", ".rs"));"#,
            r#"macro_rules! load { () => { include!("shared.rs"); } } load!();"#,
            r#"other::include!("shared.rs");"#,
        ] {
            fs::write(temporary_path(&dir, "indirect.rs"), indirect)?;
            let plan = workspace.select(&source, &files, BTreeSet::new(), |_| Ok(true));
            // The pack's last line gives this error, so it names the file.
            let error = plan.err().ok_or(indirect)?.to_string();
            assert!(error.contains("sample/tests/indirect.rs"), "{error}");
        }
        // #5959: a literal `include!` is followed, so it is one more owner.
        for indirect in [
            r#"include!("shared.rs");"#,
            r#"std::include!("shared.rs");"#,
            r#"::core::include!("shared.rs");"#,
            r#"mod inner { include!("shared.rs"); }"#,
        ] {
            fs::write(temporary_path(&dir, "indirect.rs"), indirect)?;
            let plan = workspace.select(&source, &files, BTreeSet::new(), |_| Ok(true))?;
            let both = ["sample-test-direct", "sample-test-indirect"];
            assert_eq!(
                plan.expected,
                BTreeSet::from(both.map(String::from)),
                "{indirect}"
            );
        }
        Ok(())
    }

    /// #5959: what an included file declares is known as the compiler places it:
    /// `mod` and `#[path]` resolve in the enclosing module's folders, while a nested
    /// `include!` resolves beside the included file itself.
    #[test]
    fn the_modules_of_an_included_file_are_followed() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        fs::create_dir_all(source.join("made/nested"))?;
        fs::create_dir_all(source.join("outer/nested"))?;
        for (path, text) in [
            (
                "root.rs",
                "mod outer { include!(\"made/all.inc\"); }\n\
                 #[cfg(test)]\ninclude!(\"made/checks.inc\");",
            ),
            (
                "made/all.inc",
                "pub mod one { pub fn f() {} }\nmod two;\ninclude!(\"more.inc\");",
            ),
            ("outer/two.rs", "pub fn f() {}"),
            ("made/two.rs", "pub fn wrong() {}"),
            ("made/more.inc", "#[path = \"nested/three.rs\"]\nmod three;"),
            ("outer/more.inc", "mod wrong;"),
            ("outer/nested/three.rs", "pub fn f() {}"),
            ("made/nested/three.rs", "pub fn wrong() {}"),
            ("made/checks.inc", "fn f() {}"),
        ] {
            fs::write(source.join(path), text)?;
        }
        let found = modules(&source, &source.join("root.rs"))?;
        let found: Vec<_> = found
            .iter()
            .map(|(file, module)| {
                let file = file.strip_prefix(&source).unwrap().to_str().unwrap();
                (file, module.path.join("::"), module.test)
            })
            .collect();
        let expected = [
            ("made/all.inc", "outer", false),
            ("made/checks.inc", "", true),
            ("made/more.inc", "outer", false),
            ("outer/nested/three.rs", "outer::three", false),
            ("outer/two.rs", "outer::two", false),
            ("root.rs", "", false),
        ];
        assert_eq!(
            found,
            expected.map(|(file, path, test)| (file, path.into(), test))
        );
        Ok(())
    }

    /// #6064: changing only a non-`.rs` file pulled in by a literal `include!`
    /// selects the target that includes it, while an unrelated non-`.rs` file does not.
    #[test]
    fn a_changed_literal_include_selects_the_target_that_includes_it() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        let dir = source.join("crates/sample");
        fs::create_dir_all(temporary_path(&dir, "src"))?;
        fs::create_dir_all(temporary_path(&dir, "tests/made"))?;
        fs::write(temporary_path(&dir, "src/lib.rs"), "pub fn f() {}")?;
        fs::write(
            temporary_path(&dir, "tests/root.rs"),
            "include!(\"made/checks.inc\");\n",
        )?;
        fs::write(
            temporary_path(&dir, "tests/made/checks.inc"),
            "#[test] fn check() {}\n",
        )?;
        fs::write(
            temporary_path(&dir, "tests/made/notes.txt"),
            "not included\n",
        )?;
        let workspace = library(&dir, &["root"]);

        let plan = workspace.plan(
            &source,
            "crates/sample/tests/made/checks.inc\0",
            BTreeSet::new(),
            |_| Ok(true),
        )?;
        assert_eq!(plan.expected, BTreeSet::from(["sample-test-root".into()]));

        let unrelated = workspace.plan(
            &source,
            "crates/sample/tests/made/notes.txt\0",
            BTreeSet::new(),
            |_| Ok(true),
        )?;
        assert!(unrelated.expected.is_empty());
        Ok(())
    }

    /// #5959: one program whose modules cannot be followed makes each Rust edit link the
    /// whole workspace. So every tested root across all workspace members can be, and an
    /// edit of the lexer links one.
    #[test]
    fn an_edit_of_the_lexer_links_its_own_tests_alone() -> Result<()> {
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        let workspace = Workspace::of_tree(&source)?;
        let roots = workspace
            .packages
            .iter()
            .flat_map(|package| &package.targets)
            .filter(|target| target.test);
        let unknown: Vec<_> = roots
            .clone()
            .filter_map(|target| {
                Some((&target.src_path, modules(&source, &target.src_path).err()?))
            })
            .collect();
        assert!(unknown.is_empty(), "{unknown:#?}");
        // Cover included generated graphs and runtime bench/example targets with `test = true`.
        for name in ["printed_once", "listed_enums", "table", "pair", "trial"] {
            assert!(roots.clone().any(|target| target.name == name), "{name}");
        }
        let files = changed_sources(&source, "crates/hgl_lexer/src/lib.rs\0")?;
        let plan = workspace.select(&source, &files, BTreeSet::new(), |_| Ok(true))?;
        assert_eq!(
            plan.expected,
            BTreeSet::from(["hgl_lexer-lib-hgl_lexer".into()])
        );
        // #6064: embedded goldens select both the driver's inventory and the
        // Rust target test that embeds them via `include_str!`.
        for path in [
            "crates/hgl_rust_driver/tests/goldens/candidates/grades.hgl\0",
            "crates/hgl_rust_driver/tests/goldens/book.hgl\0",
        ] {
            let golden = workspace.plan(&source, path, BTreeSet::new(), |_| Ok(true))?;
            assert!(
                golden.expected.contains("hgl_rust-lib-hgl_rust")
                    && golden
                        .expected
                        .contains("hgl_rust_driver-lib-hgl_rust_driver"),
                "{path}: {:?}",
                golden.expected
            );
        }
        println!("{} of {} programs", plan.expected.len(), roots.count());
        Ok(())
    }

    #[test]
    fn production_edits_need_a_harness_only_for_possible_tests() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        let dir = source.join("crates/sample");
        fs::create_dir_all(temporary_path(&dir, "src"))?;
        let file = temporary_path(&dir, "src/lib.rs");
        let workspace = library(&dir, &[]);
        // Without the tests of the changed crate (#5287).
        for (text, needed) in [
            ("//! A comment.\npub fn f() {}", false),
            ("#[cfg(test)] mod tests { #[test] fn f() {} }", true),
            ("generate_tests!();", true),
            ("#[custom] fn f() {}", true),
        ] {
            fs::write(&file, text)?;
            let files = changed_sources(&source, "crates/sample/src/lib.rs")?;
            for (crate_tests, needed) in [(false, needed), (true, true)] {
                let plan =
                    workspace.select(&source, &files, BTreeSet::new(), |_| Ok(crate_tests))?;
                assert_eq!(
                    plan.expected.contains("sample-lib-sample"),
                    needed,
                    "{text}"
                );
            }
        }
        Ok(())
    }

    /// A package `sample` of one library and these integration programs.
    fn library(dir: &Path, tests: &[&str]) -> Workspace {
        let target = |kind: &str, name: &str, path: String| Target {
            name: name.into(),
            kind: vec![kind.into()],
            test: true,
            doctest: false,
            src_path: temporary_path(dir, &path),
        };
        let mut targets = vec![target("lib", "sample", "src/lib.rs".into())];
        targets.extend(
            tests
                .iter()
                .map(|name| target("test", name, format!("tests/{name}.rs"))),
        );
        Workspace {
            packages: vec![Package {
                name: "sample".into(),
                manifest_path: temporary_path(dir, "Cargo.toml"),
                dependencies: Vec::new(),
                targets,
            }],
        }
    }

    // #5287: the unit tests near a changed source file, and no others.
    #[test]
    fn a_source_file_without_tests_selects_its_library_alone() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        let dir = source.join("crates/sample");
        fs::create_dir_all(temporary_path(&dir, "src/values"))?;
        fs::create_dir_all(temporary_path(&dir, "tests"))?;
        for (path, text) in [
            ("src/lib.rs", "mod values;\n#[cfg(test)]\nmod helpers;"),
            ("src/values.rs", "mod calls;"),
            ("src/values/calls.rs", "pub fn f() {}"),
            ("src/helpers.rs", "pub fn help() {}"),
            ("tests/whole.rs", "#[test] fn whole() {}"),
        ] {
            fs::write(temporary_path(&dir, path), text)?;
        }
        let workspace = library(&dir, &["whole"]);
        for (path, crate_tests, expected) in [
            ("src/values/calls.rs", true, Some("sample-lib-sample")),
            ("src/values/calls.rs", false, None),
            ("src/helpers.rs", true, None),
            ("tests/whole.rs", true, Some("sample-test-whole")),
        ] {
            let files = changed_sources(&source, &format!("crates/sample/{path}"))?;
            let plan = workspace.select(&source, &files, BTreeSet::new(), |_| Ok(crate_tests))?;
            assert_eq!(
                plan.expected,
                BTreeSet::from_iter(expected.map(String::from)),
                "{path}"
            );
        }
        // The change removed the file's only test, or some of its source.
        let files = changed_sources(&source, "crates/sample/src/values/calls.rs")?;
        for (removed, expected) in [("-#[test]\n-fn t() {}\n", 0), ("-fn g() {}\n", 1)] {
            let patch = format!("@@ -2,2 +1,0 @@\n{removed}");
            let plan = workspace.select(&source, &files, BTreeSet::new(), |file| {
                changed::patch_edits_source(&fs::read_to_string(file)?, patch.as_bytes())
            })?;
            assert_eq!(plan.expected.len(), expected, "{removed}");
        }
        let modules = modules(&source, &temporary_path(&dir, "src/lib.rs"))?;
        assert_eq!(
            modules[&temporary_path(&dir, "src/values/calls.rs")].path,
            ["values", "calls"]
        );
        Ok(())
    }

    /// #5601: unit tests that left `src` still run for a change of the source.
    #[test]
    fn a_source_file_selects_the_program_that_holds_its_unit_tests() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        for (krate, both) in [("hgl_lower", true), ("sample", false)] {
            let dir = source.join("crates").join(krate);
            fs::create_dir_all(temporary_path(&dir, "src"))?;
            fs::create_dir_all(temporary_path(&dir, "tests/lower"))?;
            fs::write(temporary_path(&dir, "src/lib.rs"), "pub fn f() {}")?;
            for program in ["tests/lower/main.rs", "tests/whole.rs"] {
                fs::write(temporary_path(&dir, program), "#[test] fn whole() {}")?;
            }
            let mut workspace = library(&dir, &["lower/main", "whole"]);
            // The order in which Cargo names the targets does not matter.
            workspace.packages[0].targets.reverse();
            let files = changed_sources(&source, &format!("crates/{krate}/src/lib.rs"))?;
            for source_edited in [true, false] {
                let plan =
                    workspace.select(&source, &files, BTreeSet::new(), |_| Ok(source_edited))?;
                let mut expected = BTreeSet::new();
                if source_edited {
                    expected.insert(format!("{krate}-lib-sample"));
                }
                if source_edited && both {
                    expected.insert(format!("{krate}-test-lower/main"));
                }
                assert_eq!(plan.expected, expected, "{krate} {source_edited}");
            }
        }
        Ok(())
    }

    /// A renamed program would leave the selection without a word.
    #[test]
    fn every_program_of_unit_tests_has_its_source() {
        let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..");
        for (krate, program) in UNIT_PROGRAMS {
            assert!(
                root.join(krate).join(program).is_file(),
                "{krate} {program}"
            );
        }
    }

    /// The tests nearest to a change run first, by the path of its module. So a
    /// module of the program has the path of one of the source, or is below it.
    /// Another name for a nested one would put its tests last (#5601).
    #[test]
    fn a_program_of_unit_tests_names_its_modules_as_the_source_does() -> Result<()> {
        let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        for (krate, program) in UNIT_PROGRAMS {
            let krate = match *krate {
                "crates/hgl_lower" => root.join("crates/hgl_lower"),
                _ => unreachable!("a unit-test crate"),
            };
            let places: BTreeSet<_> = modules(&root, &krate.join("src/lib.rs"))?
                .into_values()
                .filter(|module| !module.test)
                .map(|module| module.path)
                .collect();
            for (file, module) in modules(&root, &krate.join(program))? {
                // The root and the shared helpers hold no test.
                let Some(first) = module.path.first().filter(|name| *name != "support") else {
                    continue;
                };
                let parent = &module.path[..module.path.len() - 1];
                assert!(
                    places.contains(&module.path)
                        || (!parent.is_empty() && places.contains(parent)),
                    "{}: no source for {first}",
                    file.display()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn the_lexer_root_declares_modules_but_no_tests() -> Result<()> {
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        let files = changed_sources(&source, "crates/hgl_lexer/src/lib.rs")?;
        assert!(!may_hold_tests(&source, files.first().unwrap())?);
        Ok(())
    }

    #[test]
    fn pin_data_is_known_without_claiming_a_rust_module() -> Result<()> {
        let pins = "crates/hgl_hgraph/ci/unsupported_cases.toml";
        assert!(changed_sources(Path::new("."), pins)?.is_empty());
        assert!(changed_sources(Path::new("."), "crates/hgl_hgraph/ci/other.toml").is_err());
        Ok(())
    }

    #[test]
    fn unrelated_libraries_and_same_named_tests_stay_out() -> Result<()> {
        let package = |name: &str| Package {
            name: name.into(),
            manifest_path: Path::new(name).join("Cargo.toml"),
            dependencies: Vec::new(),
            targets: [("lib", name), ("test", "shared"), ("test", "other")]
                .into_iter()
                .map(|(kind, name)| Target {
                    name: name.into(),
                    kind: vec![kind.into()],
                    test: true,
                    doctest: false,
                    src_path: PathBuf::new(),
                })
                .collect(),
        };
        let workspace = Workspace {
            packages: vec![package("one"), package("two")],
        };
        let required = BTreeSet::from([
            "one-lib-one".into(),
            "one-test-shared".into(),
            "two-test-other".into(),
        ]);
        let plan = workspace.select(Path::new("."), &BTreeSet::new(), required, |_| Ok(true))?;
        assert_eq!(plan.commands[0], ["-p", "one", "--lib", "--test", "shared"]);
        assert_eq!(plan.commands[1], ["-p", "two", "--test", "other"]);
        Ok(())
    }

    #[test]
    fn uncertain_inputs_require_the_whole_workspace() {
        for path in [
            "Cargo.lock",
            "crates/x/Cargo.toml",
            "crates/x/build.rs",
            "crates/x/tests/missing.rs",
            "unknown",
            "docs/releases/note.md",
            "runtime/new/file.txt",
            "runtime/rust/Cargo.toml",
        ] {
            // The pack's last line gives this error, so it names the file.
            let error = changed_sources(Path::new("."), path).unwrap_err();
            assert!(error.to_string().contains(path), "{path}: {error}");
        }
        let workspace = Workspace { packages: vec![] };
        let files = BTreeSet::from([PathBuf::from("unclaimed.rs")]);
        assert!(
            workspace
                .select(Path::new("."), &files, BTreeSet::new(), |_| Ok(true))
                .is_err()
        );
    }
}
