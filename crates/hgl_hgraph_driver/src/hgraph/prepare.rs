//! `hgl prepare`: writes the header of each provider the project owes, and
//! its source once where there is none (NATIVE-4, NATIVE-7).
//!
//! `hgl_hgraph::provider` says what the files hold. This module decides
//! what may be written: only under the project's own `native/hgraph/`, and
//! never over a file the author wrote. A library's tree is not written,
//! even where it lies under that directory: a path library is prepared in
//! its own directory, and a fetched one is never changed (LIB-11). No C++
//! compiler and no SDK is needed.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::SystemTime;

use hgl_analyser::Program;
use hgl_diagnostics::{Diagnostic, Diagnostics, Severity};
use hgl_driver::target::PrepareArgs;
use hgl_driver::tree::{SourceTrees, Tree, TreeKind};
use hgl_hgraph::provider::{self, Provider};
use hgl_source::SourceMap;
use walkdir::WalkDir;

use super::build::same_file;
use crate::{EXIT_FAILED, report};

#[path = "../../../resolve_path.rs"]
mod resolve_path;

/// Keep both the configured name for live checks and its destination
/// before the first write (LIB-11).
struct Project<'a> {
    args: &'a PrepareArgs,
    cache: Option<PathBuf>,
}

/// The directory of this target's providers in a tree, by its parts.
pub(super) const DIRECTORY: [&str; 2] = ["native", hgl_hgraph::TARGET];

/// What became of one file.
enum Outcome {
    Written,
    Unchanged,
    /// Left as it was, and why.
    Refused(String),
}

/// Writes the project's providers and prints a line for each file.
/// `diagnostics` holds what checking the accepted program reported.
pub(super) fn run(
    program: &Program,
    sources: &SourceMap,
    trees: &SourceTrees,
    project: &PrepareArgs,
    mut diagnostics: Diagnostics,
) -> ExitCode {
    let mut unwritten = Diagnostics::new();
    let found = provider::providers(program, &mut unwritten);
    // A library's own natives are its author's to prepare. The rest of the
    // project is prepared all the same, so what is not written is a warning.
    for diagnostic in unwritten.as_slice() {
        if owner(trees, diagnostic.primary.file).is_ok() {
            diagnostics.emit(Diagnostic {
                severity: Severity::Warning,
                ..diagnostic.clone()
            });
        }
    }
    let mut mine = Vec::new();
    let mut elsewhere = BTreeSet::new();
    let mut failed = false;
    for provider in found {
        let owners: Vec<_> = provider
            .functions
            .iter()
            .map(|function| owner(trees, function.at.file))
            .collect();
        match (
            owners.iter().find_map(|owner| owner.ok()),
            owners.iter().find_map(|owner| owner.err()),
        ) {
            (Some(_), None) => mine.push(provider),
            (Some(_), Some(_)) => {
                failed = true;
                eprintln!(
                    "hgl: module {} declares natives in the project and in a library: a \
                     provider belongs to one of them",
                    provider.module
                );
            }
            (None, other) => {
                if let Some(Some(tree)) = other
                    && tree.kind == TreeKind::Path
                {
                    elsewhere.insert(&tree.directory);
                }
            }
        }
    }
    for directory in elsewhere {
        eprintln!(
            "hgl: the library in {} has natives of its own: run `hgl prepare` there",
            directory.display()
        );
    }
    // A failed lookup prevents writes, but the stale scan can still
    // report the project's readable headers.
    let resolved = project.cache.as_deref().map(|cache| {
        let cache = cache_path(cache)?;
        let inside = contains(&cache, &project.directory)?;
        Ok::<_, String>((cache, inside))
    });
    let (cache, can_write) = match resolved.transpose() {
        Ok(Some((_, true))) => {
            eprintln!(
                "hgl: {}: a fetched library's tree is never changed (LIB-11)",
                project.directory.display()
            );
            return ExitCode::from(EXIT_FAILED);
        }
        Ok(cache) => (cache.map(|(cache, _)| cache), true),
        Err(error) => {
            eprintln!("hgl: cannot resolve the library cache: {error}");
            failed = true;
            (None, false)
        }
    };
    let project = &Project {
        args: project,
        cache,
    };
    if !mine.is_empty() && can_write {
        failed |= !write(project, &mine, &mut Spellings::default());
    } else if !failed {
        println!("nothing to prepare for {}", hgl_hgraph::TARGET);
    }
    let (unneeded, unread) = unneeded(project, &mine);
    for path in unneeded {
        println!("unneeded   {path}");
        eprintln!(
            "hgl: {path}: its module declares no native this header is written for. It is left \
             in place"
        );
    }
    for error in unread {
        failed = true;
        eprintln!("hgl: looking for headers no module needs: {error}");
    }
    let status = report(sources, diagnostics);
    if failed {
        ExitCode::from(EXIT_FAILED)
    } else {
        status
    }
}

/// The project's tree where it holds `file`, and otherwise the tree that
/// does, where one does.
fn owner(trees: &SourceTrees, file: hgl_source::FileId) -> Result<&Tree, Option<&Tree>> {
    match trees.tree(file) {
        Some(tree) if tree.kind == TreeKind::Project => Ok(tree),
        other => Err(other),
    }
}

/// Each part of a header's path, and the path to it: `demo` and
/// `demo/text.hpp` for `demo/text.hpp`.
fn prefixes(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/')
        .map(|(end, _)| &path[..end])
        .chain([path])
}

/// Writes `providers` under `project`, and says whether each could be.
fn write(project: &Project<'_>, providers: &[Provider], entries: &mut Spellings) -> bool {
    // Two names that differ in case alone are one file, or one directory,
    // on macOS. A module's path is ASCII.
    let mut spellings: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for part in providers.iter().flat_map(|each| prefixes(&each.header)) {
        spellings
            .entry(part.to_ascii_lowercase())
            .or_default()
            .insert(part);
    }
    let ambiguous =
        |path: &str| prefixes(path).any(|part| spellings[&part.to_ascii_lowercase()].len() > 1);
    let mut good = true;
    let mut say = |path: &str, outcome: Outcome| {
        let word = match &outcome {
            Outcome::Written => "written",
            Outcome::Unchanged => "unchanged",
            Outcome::Refused(_) => "refused",
        };
        println!("{word:<10} {}", shown(path));
        if let Outcome::Refused(why) = outcome {
            eprintln!("hgl: {}: {why}", shown(path));
            good = false;
        }
    };
    let mut staged_header = false;
    let headers: Vec<_> = providers
        .iter()
        .map(|provider| {
            if ambiguous(&provider.header) {
                return Outcome::Refused(
                    "another module's path, or the start of it, differs from this one in case alone, \
                     and the two are one on some systems"
                        .into(),
                );
            }
            place(project, entries, &provider.header)
                .and_then(|path| header(&path, &provider.text, &mut staged_header))
                .unwrap_or_else(Outcome::Refused)
        })
        .collect();
    entries.after_headers(staged_header);

    for (provider, outcome) in providers.iter().zip(headers) {
        let refused = matches!(outcome, Outcome::Refused(_));
        say(&provider.header, outcome);
        // A source for a refused header would include that header.
        if !refused {
            let outcome = place(project, entries, &provider.source)
                .and_then(|path| source(&path, &provider.stub))
                .unwrap_or_else(Outcome::Refused);
            say(&provider.source, outcome);
        }
    }
    good
}

/// A provider's file as it is printed: from the project's directory.
fn shown(path: &str) -> String {
    format!("{}/{path}", DIRECTORY.join("/"))
}

/// `path`, a relative one, with `/` between its parts on every system, as a
/// [`Provider`] names its files. Windows itself writes `\` between them.
fn slashed(path: &Path) -> String {
    let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
    parts.join("/")
}

/// Where `path` goes under `project`: every directory on the way is the
/// project's own, and nothing there is spelled in another case.
fn place(project: &Project<'_>, entries: &mut Spellings, path: &str) -> Result<PathBuf, String> {
    let mut at = project.args.directory.clone();
    let parts: Vec<_> = DIRECTORY.into_iter().chain(path.split('/')).collect();
    let (name, directories) = parts.split_last().expect("a provider's file has a name");
    for part in directories {
        entries.check(&at, part)?;
        at.push(part);
        if let Some(why) = foreign(project, &at)? {
            return Err(why);
        }
    }
    entries.check(&at, name)?;
    Ok(at.join(name))
}

/// LIB-11: only a missing component may be assumed safe to append.
fn cache_path(cache: &Path) -> Result<PathBuf, String> {
    resolve_path::resolve_path(cache, |part| match part.symlink_metadata() {
        Ok(entry) if entry.is_symlink() => part.read_link().map(Some),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    })
    .map_err(|error| format!("{}: {error}", cache.display()))
}

/// The part of `path` that exists, and the missing rest of it. `None`
/// where not even its root exists, as on an absent Windows drive.
fn split(path: &Path) -> Result<Option<(&Path, &Path)>, String> {
    for existing in path.ancestors() {
        match fs::metadata(existing) {
            Ok(_) => {
                let missing = path
                    .strip_prefix(existing)
                    .expect("an ancestor is a prefix");
                return Ok(Some((existing, missing)));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", existing.display())),
        }
    }
    Ok(None)
}

/// Whether two names lead, or would once made, to one directory. The
/// names of what exists prove nothing: a casefolded parent or a second
/// mount gives one directory several. Those of what does not exist yet
/// are compared by the case rule of [`Spellings::check`].
fn same_place(left: &Path, right: &Path) -> Result<bool, String> {
    let (Some((left, left_missing)), Some((right, right_missing))) = (split(left)?, split(right)?)
    else {
        return Ok(false);
    };
    Ok(left_missing
        .as_os_str()
        .eq_ignore_ascii_case(right_missing.as_os_str())
        && same_file(left, right)?)
}

/// Whether `directory` is `cache` or lies below it.
fn contains(cache: &Path, directory: &Path) -> Result<bool, String> {
    for parent in directory.ancestors() {
        if same_place(parent, cache)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Why `directory`, which is below the project's, is no part of the
/// project, where it is not: what it leads to is another's, or it is the
/// tree of a library, which its own manifest heads, or it is the library
/// cache (LIB-11). An error where that cannot be found out.
fn foreign(project: &Project<'_>, directory: &Path) -> Result<Option<String>, String> {
    let shown = directory.display();
    if fs::symlink_metadata(directory).is_ok_and(|found| found.is_symlink()) {
        return Ok(Some(format!(
            "{shown} is a link, and only the project's own directory is written"
        )));
    }
    let manifest = directory.join(project.args.manifest);
    match fs::symlink_metadata(&manifest) {
        Ok(_) => {
            return Ok(Some(format!(
                "{shown} has its own {}, and only this project's directory is written",
                project.args.manifest
            )));
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", manifest.display())),
    }
    let (Some(resolved), Some(configured)) = (&project.cache, &project.args.cache) else {
        return Ok(None);
    };
    // Recheck the configured path too, since an earlier write may have
    // made it live.
    let same =
        same_place(directory, resolved)? || matches!(same_file(directory, configured), Ok(true));
    Ok(same.then(|| format!("{shown} is the library cache, which is never written here (LIB-11)")))
}

type DirectoryNames = BTreeMap<OsString, BTreeSet<OsString>>;

struct DirectoryListing {
    modified: Option<SystemTime>,
    names: DirectoryNames,
}

/// Reuse directory entries during placement while the modification time
/// matches. Start source placement with fresh listings after header writes.
#[derive(Default)]
struct Spellings {
    directories: BTreeMap<PathBuf, DirectoryListing>,
    #[cfg(test)]
    visited: usize,
}

impl Spellings {
    /// Refuses names that differ in ASCII case alone. Such names can open
    /// the same entry on macOS and name different entries on Linux.
    fn check(&mut self, directory: &Path, name: &str) -> Result<(), String> {
        let modified = Self::modified(directory);
        if modified.is_none()
            || self
                .directories
                .get(directory)
                .is_none_or(|listing| listing.modified != modified)
        {
            if self.directories.contains_key(directory)
                && modified.is_some()
                && missing_in_every_case(directory, name)?
            {
                return Ok(());
            }
            self.directories.remove(directory);
            let unread = |error| format!("{} cannot be read: {error}", directory.display());
            let entries = match fs::read_dir(directory) {
                Ok(entries) => entries,
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(unread(error)),
            };
            let mut names = DirectoryNames::new();
            for entry in entries {
                let spelling = entry.map_err(unread)?.file_name();
                #[cfg(test)]
                {
                    self.visited += 1;
                }
                names
                    .entry(spelling.to_ascii_lowercase())
                    .or_default()
                    .insert(spelling);
            }
            self.directories.insert(
                directory.to_path_buf(),
                DirectoryListing { modified, names },
            );
        }
        let folded = name.to_ascii_lowercase();
        if let Some(other) = self.directories[directory]
            .names
            .get(OsStr::new(&folded))
            .and_then(|names| {
                names
                    .iter()
                    .find(|spelling| spelling.as_os_str() != OsStr::new(name))
            })
        {
            return Err(format!(
                "{} differs from it in case alone, and the two are one on some systems. Rename \
                 or remove it, then run `hgl prepare` again",
                directory.join(other).display()
            ));
        }
        Ok(())
    }

    fn modified(directory: &Path) -> Option<SystemTime> {
        fs::metadata(directory)
            .and_then(|metadata| metadata.modified())
            .ok()
    }

    fn after_headers(&mut self, staged_header: bool) {
        if staged_header {
            // Staging can change several directories, even if a write
            // fails. The timestamp cannot distinguish our changes from
            // those of another writer.
            self.directories.clear();
        }
    }
}

/// A short, absent name can be checked directly when a listing is stale.
/// Keep the number of probes bounded. If any spelling exists, scan to
/// learn its actual spelling, since some filesystems match several probes
/// to the same entry.
fn missing_in_every_case(directory: &Path, name: &str) -> Result<bool, String> {
    let letters: Vec<_> = name
        .bytes()
        .enumerate()
        .filter_map(|(index, byte)| byte.is_ascii_alphabetic().then_some(index))
        .collect();
    if letters.len() > 6 || !name.is_ascii() {
        return Ok(false);
    }

    let mut candidate = name.to_ascii_lowercase().into_bytes();
    // Open the directory to preserve the read-permission check even when
    // search permission would allow all the individual probes.
    fs::read_dir(directory)
        .map_err(|error| format!("{} cannot be read: {error}", directory.display()))?;
    for mask in 0..(1 << letters.len()) {
        for (bit, &index) in letters.iter().enumerate() {
            candidate[index] = if mask & (1 << bit) == 0 {
                candidate[index].to_ascii_lowercase()
            } else {
                candidate[index].to_ascii_uppercase()
            };
        }
        let path = directory.join(std::str::from_utf8(&candidate).expect("the spelling is ASCII"));
        match fs::symlink_metadata(&path) {
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }
    Ok(true)
}

/// Writes a header where there is none, or where a marked one differs.
fn header(path: &Path, text: &str, staged_header: &mut bool) -> Result<Outcome, String> {
    match fs::symlink_metadata(path) {
        Ok(found) if !found.is_file() => {
            return Err(
                "it is not a regular file. Move it, then run `hgl prepare` again".to_string(),
            );
        }
        Ok(_) => {}
        // A file that appears after this look is not replaced.
        Err(error) if error.kind() == ErrorKind::NotFound => {
            *staged_header = true;
            return match staged(path, text)?.persist_noclobber(path) {
                Ok(_) => Ok(Outcome::Written),
                Err(error) => Err(unwritable(&error.error)),
            };
        }
        Err(error) => return Err(unreadable(&error)),
    }
    let found = fs::read(path).map_err(|error| unreadable(&error))?;
    if found == text.as_bytes() {
        return Ok(Outcome::Unchanged);
    }
    if provider::marked(&found).is_none() {
        return Err(
            "hgl prepare did not write this file. Move it, then run `hgl prepare` again".into(),
        );
    }
    *staged_header = true;
    staged(path, text)?
        .persist(path)
        .map_err(|error| unwritable(&error.error))?;
    Ok(Outcome::Written)
}

/// Creates a provider's source where there is none. A file that is there,
/// or appears meanwhile, is the author's: it is kept, and not opened.
fn source(path: &Path, text: &str) -> Result<Outcome, String> {
    if fs::symlink_metadata(path).is_err_and(|error| error.kind() == ErrorKind::NotFound) {
        match staged(path, text)?.persist_noclobber(path) {
            Ok(_) => return Ok(Outcome::Written),
            Err(error) if error.error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(unwritable(&error.error)),
        }
    }
    // An author may link a source from elsewhere, so a link is followed.
    match fs::metadata(path) {
        Ok(found) if found.is_file() => Ok(Outcome::Unchanged),
        Ok(_) => Err("it is not a file. Move it, then run `hgl prepare` again".into()),
        Err(error) => Err(unreadable(&error)),
    }
}

/// `text` in a new file beside `path`, to be renamed to it, so that a run
/// that stops leaves no half of a file.
fn staged(path: &Path, text: &str) -> Result<tempfile::NamedTempFile, String> {
    let parent = path.parent().expect("a provider's file has a directory");
    fs::create_dir_all(parent).map_err(|error| unwritable(&error))?;
    let mut builder = tempfile::Builder::new();
    builder.prefix(".hgl-prepare-");
    // A temporary file is private to its owner. A source file is as open as
    // the user's mask, which the system applies, makes any other.
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    let mut file = builder
        .tempfile_in(parent)
        .map_err(|error| unwritable(&error))?;
    file.write_all(text.as_bytes())
        .map_err(|error| unwritable(&error))?;
    Ok(file)
}

fn unwritable(error: &std::io::Error) -> String {
    format!("it cannot be written: {error}")
}

fn unreadable(error: &std::io::Error) -> String {
    format!("it cannot be read: {error}")
}

/// The marked headers of `project` that no provider of `written` has, and
/// what could not be read on the way. A directory that is not the
/// project's own is not looked into.
fn unneeded(project: &Project<'_>, written: &[Provider]) -> (Vec<String>, Vec<String>) {
    let mut root = project.args.directory.clone();
    for part in DIRECTORY {
        root.push(part);
        match foreign(project, &root) {
            Ok(None) => {}
            Ok(Some(_)) => return (Vec::new(), Vec::new()),
            Err(error) => return (Vec::new(), vec![error]),
        }
        match root.try_exists() {
            Ok(true) => {}
            Ok(false) => return (Vec::new(), Vec::new()),
            Err(error) => return (Vec::new(), vec![format!("{}: {error}", root.display())]),
        }
    }
    // A header refused for its spelling has been named already.
    let needed: BTreeSet<_> = written
        .iter()
        .map(|provider| provider.header.to_ascii_lowercase())
        .collect();
    let mut found = Vec::new();
    let mut unread = Vec::new();
    let mut ownership_errors = Vec::new();
    let entries = WalkDir::new(&root)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| {
            if !entry.file_type().is_dir() {
                return true;
            }
            match foreign(project, entry.path()) {
                Ok(None) => true,
                Ok(Some(_)) => false,
                Err(error) => {
                    ownership_errors.push(error);
                    false
                }
            }
        });
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                unread.push(error.to_string());
                continue;
            }
        };
        let path = entry.path();
        if !entry.file_type().is_file() || path.extension().is_none_or(|ext| ext != "hpp") {
            continue;
        }
        let inside = slashed(path.strip_prefix(&root).unwrap_or(path));
        if needed.contains(&inside.to_ascii_lowercase()) {
            continue;
        }
        match fs::read(path) {
            Ok(text) if provider::marked(&text).is_some() => found.push(shown(&inside)),
            Ok(_) => {}
            Err(error) => unread.push(format!("{}: {error}", path.display())),
        }
    }
    unread.extend(ownership_errors);
    (found, unread)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider_fixture(
        count: usize,
        module_name: impl Fn(usize) -> String,
    ) -> (tempfile::TempDir, PrepareArgs, Vec<Provider>) {
        let scratch = tempfile::tempdir().unwrap();
        let args = PrepareArgs {
            directory: scratch.path().to_path_buf(),
            manifest: "hgl.toml",
            cache: None,
        };
        let providers = (0..count)
            .map(|i| {
                let module = module_name(i);
                let path = module.replace('.', "/");
                let leaf = module.rsplit('.').next().unwrap();
                Provider {
                    header: format!("{path}.hpp"),
                    source: format!("{path}.cpp"),
                    stub: format!("#include \"{leaf}.hpp\"\n"),
                    text: format!("// header {i}\n"),
                    module,
                    namespace: String::new(),
                    functions: Vec::new(),
                }
            })
            .collect();
        (scratch, args, providers)
    }

    /// Restoring stubs visits each original directory entry once (#2488).
    #[test]
    fn restoring_sources_scans_siblings_once() {
        for count in [32, 64] {
            let (_scratch, args, providers) = provider_fixture(count, |i| format!("demo.m{i}"));
            let project = Project {
                args: &args,
                cache: None,
            };
            let target = args.directory.join("native/hgraph");
            let directory = target.join("demo");
            fs::create_dir_all(&directory).unwrap();
            for provider in &providers {
                fs::write(target.join(&provider.header), &provider.text).unwrap();
            }

            let mut entries = Spellings::default();
            assert!(write(&project, &providers, &mut entries));
            assert_eq!(entries.visited, count + 3);
            assert_eq!(fs::read_dir(directory).unwrap().count(), 2 * count);
            for provider in &providers {
                assert_eq!(
                    fs::read(target.join(&provider.header)).unwrap(),
                    provider.text.as_bytes()
                );
                assert_eq!(
                    fs::read(target.join(&provider.source)).unwrap(),
                    provider.stub.as_bytes()
                );
            }
        }
    }

    /// Creating fresh nested providers does not repeatedly scan their siblings.
    #[test]
    fn creating_nested_providers_visits_entries_linearly() {
        for count in [32, 64] {
            let (_scratch, args, providers) =
                provider_fixture(count, |i| format!("demo.m{i}.tick"));
            let project = Project {
                args: &args,
                cache: None,
            };
            let mut entries = Spellings::default();
            assert!(write(&project, &providers, &mut entries));
            // At most four entries during header placement, then
            // three ancestors, N child directories and N headers.
            assert!(entries.visited <= 2 * count + 7, "{}", entries.visited);
            let target = args.directory.join("native/hgraph");
            for provider in &providers {
                assert!(target.join(&provider.header).is_file());
                assert!(target.join(&provider.source).is_file());
            }
        }
    }

    /// A later header is checked after an earlier write.
    #[cfg(unix)]
    #[test]
    fn a_later_header_detects_a_new_spelling() {
        let (_scratch, args, providers) = provider_fixture(2, |i| format!("demo.m{i}"));
        let project = Project {
            args: &args,
            cache: None,
        };
        let directory = args.directory.join("native/hgraph/demo");
        fs::create_dir_all(&directory).unwrap();
        fs::File::open(&directory)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
        let mut entries = Spellings::default();
        let first = place(&project, &mut entries, &providers[0].header).unwrap();
        let mut staged_header = false;
        assert!(matches!(
            header(&first, &providers[0].text, &mut staged_header),
            Ok(Outcome::Written)
        ));
        let other = directory.join("M1.hpp");
        fs::write(&other, "author header").unwrap();

        let error = place(&project, &mut entries, &providers[1].header).unwrap_err();
        assert!(error.contains("M1.hpp differs from it in case alone"));
        assert_eq!(fs::read_to_string(other).unwrap(), "author header");
    }

    /// Changes during header writes remain visible to source placement,
    /// even when the directory timestamp is unchanged.
    #[cfg(unix)]
    #[test]
    fn header_writes_invalidate_the_source_spelling_lookup() {
        let scratch = tempfile::tempdir().unwrap();
        let directory = scratch.path();
        let handle = fs::File::open(directory).unwrap();
        let stamp = std::time::UNIX_EPOCH;
        handle.set_modified(stamp).unwrap();
        let mut entries = Spellings::default();
        entries.check(directory, "text.hpp").unwrap();

        let other = directory.join("Text.cpp");
        fs::write(&other, "int mine;").unwrap();
        let mut staged_header = false;
        assert!(matches!(
            header(&directory.join("text.hpp"), "// header", &mut staged_header),
            Ok(Outcome::Written)
        ));
        handle.set_modified(stamp).unwrap();
        entries.after_headers(staged_header);
        let error = entries.check(directory, "text.cpp").unwrap_err();
        assert!(error.contains("Text.cpp differs from it in case alone"));
        assert_eq!(fs::read_to_string(other).unwrap(), "int mine;");
    }

    /// Another writer can add a case-only name after the index was filled.
    #[cfg(unix)]
    #[test]
    fn a_changed_directory_is_scanned_again() {
        let scratch = tempfile::tempdir().unwrap();
        let directory = scratch.path();
        // Start with an old timestamp so the test works on coarse clocks.
        fs::File::open(directory)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
        let mut entries = Spellings::default();
        entries.check(directory, "text.hpp").unwrap();

        let other = directory.join("Text.cpp");
        fs::write(&other, "int mine;").unwrap();
        let error = entries.check(directory, "text.cpp").unwrap_err();
        assert!(error.contains("Text.cpp differs from it in case alone"));
        assert_eq!(fs::read_to_string(other).unwrap(), "int mine;");
    }

    /// A link to the project stands in for the second name that a
    /// casefolded parent or another mount gives it: no lookup turns either
    /// name into the other. Neither file has a place in the cache, whichever
    /// of its directories exist (LIB-11, #3706).
    #[cfg(unix)]
    #[test]
    fn a_cache_under_a_second_name_of_the_project_is_not_written() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path().canonicalize().unwrap();
        let directory = root.join("demo");
        fs::create_dir(&directory).unwrap();
        let other = root.join("other");
        std::os::unix::fs::symlink("demo", &other).unwrap();
        // The project lies in a cache that has another name for it.
        assert_eq!(contains(&other, &directory), Ok(true));
        assert_eq!(contains(&other.join("native"), &directory), Ok(false));
        for existing in ["", "native", "native/hgraph", "native/hgraph/demo"] {
            fs::create_dir_all(directory.join(existing)).unwrap();
            for (cache, refused) in [("demo", true), ("demos", false)] {
                let cache = other.join("native/hgraph").join(cache);
                let args = PrepareArgs {
                    directory: directory.clone(),
                    manifest: "hgl.toml",
                    cache: Some(cache.clone()),
                };
                let project = Project {
                    args: &args,
                    cache: Some(cache),
                };
                for file in ["demo/text.hpp", "demo/text.cpp"] {
                    let placed = place(&project, &mut Spellings::default(), file);
                    assert_eq!(placed.is_err(), refused, "{existing}: {placed:?}");
                }
            }
        }
    }
}
