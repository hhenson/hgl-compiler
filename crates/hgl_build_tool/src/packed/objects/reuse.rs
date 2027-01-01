//! Objects of earlier runs (#5595). The tester can offer a step a directory
//! that outlives it, in [`OFFERED`]. It gives each attempt of a step a private
//! copy of all entries, and decides which step's new entry a later one sees.
//!
//! The copy is made whole each time, so a run adds one entry, with only the
//! objects that it had to compile. An entry is a directory that appears by a
//! rename. It holds a file for each object, named by the object's key, and a
//! [`LIST`] of them with their digests. The digest of the list is its name.
//! [`Earlier`] is the gate's part, and [`Reuse`] that of one compilation.
//!
//! Each run has its tree, SDK and caches in other folders. So a key holds
//! fixed names for those folders, and the contents of every directory that
//! the compiler searches, with the compiler's own programs. An object that
//! has a piece of such a folder's path in it would show the path of another
//! run, and is not kept. Where anything here is in doubt, the unit is compiled.

use std::collections::HashSet;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use blake3::{Hash, Hasher};
use hgl_driver::digest::{field, file, tree_digest};
use tempfile::{NamedTempFile, TempDir};
use walkdir::WalkDir;

use super::note;
use crate::Result;

/// What `tests.toml` sets to the tester's directory. `HGL_SDK_OBJECTS` is the
/// switch for all sharing.
const OFFERED: &str = "HGL_SDK_KEPT_OBJECTS";
/// For the launcher: the unfinished entry of this run, inside the directory.
const MADE: &str = "HGL_PACKED_REUSE";
/// For the launcher: the objects of all entries, a line `KEY DIGEST ENTRY`
/// each, in the order of the keys.
const INDEX: &str = "HGL_PACKED_REUSE_INDEX";
/// The length of a line of the index: three digests, each with its separator.
const ROW: usize = 3 * 65;
/// The folders of this step, in the order of [`offer`].
const FOLDERS: &str = "HGL_PACKED_REUSE_FOLDERS";
/// `hgl`'s cache. A test that sets its own can spoil what is in it.
const CACHE: &str = "HGL_NATIVE_CACHE";

/// Raise it when the key or the files of an entry change their meaning.
const FORMAT: &[u8] = b"hgl packed object 1";
/// The list in an entry, and its first line. A line `KEY DIGEST` follows for
/// each object, in the order of the keys.
const LIST: &str = "list";
const LIST_HEAD: &str = "hgl packed objects 1\n";
/// What stands for a folder of the step, before its number.
const MARK: &str = "@hgl-step-";
/// The shortest piece of a path that is looked for in an object. A compiler
/// that copies a text with its instructions does it in pieces of this size.
const PIECE: usize = 8;

/// The tester's directory, where it gave one. Clang lists framework
/// directories, whose headers the key does not cover, so only Linux reuses.
fn offered() -> Option<PathBuf> {
    let directory = PathBuf::from(env::var_os(OFFERED)?);
    (cfg!(target_os = "linux") && directory.is_absolute() && directory.is_dir())
        .then_some(directory)
}

/// Whether `name` is a key or a digest: 64 lowercase hexadecimal digits.
fn is_digest(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The objects that `entry` lists, as `(key, digest)`. None for an entry of
/// something else, or one whose list is damaged.
fn listed(entry: &Path, name: &str) -> Option<Vec<(String, String)>> {
    let list = fs::read_to_string(entry.join(LIST)).ok()?;
    if blake3::hash(list.as_bytes()).to_hex().as_str() != name {
        return None;
    }
    list.strip_prefix(LIST_HEAD)?
        .lines()
        .map(|line| {
            let (key, digest) = line.split_once(' ')?;
            (is_digest(key) && is_digest(digest)).then(|| (key.to_owned(), digest.to_owned()))
        })
        .collect()
}

/// The tester's directory during one gate.
pub(in crate::packed) struct Earlier {
    store: PathBuf,
    index: NamedTempFile,
    made: TempDir,
}

impl Earlier {
    /// Read the lists of all entries, and say in the step's log what the
    /// tester gave. `None` where each unit is to be compiled.
    pub(in crate::packed) fn open(mut out: impl Write) -> io::Result<Option<Self>> {
        let Some(store) = offered() else {
            writeln!(out, "SDK objects of earlier runs: no directory for them")?;
            return Ok(None);
        };
        match Self::read(store) {
            Ok((earlier, [entries, bytes, objects])) => {
                writeln!(
                    out,
                    "SDK objects of earlier runs: {entries} entries, {bytes} bytes received, {objects} objects"
                )?;
                Ok(Some(earlier))
            }
            // The gate does not depend on them.
            Err(error) => {
                writeln!(out, "SDK objects of earlier runs: not used: {error}")?;
                Ok(None)
            }
        }
    }

    fn read(store: PathBuf) -> Result<(Self, [u64; 3])> {
        let mut rows = Vec::new();
        let [mut entries, mut bytes] = [0; 2];
        for entry in fs::read_dir(&store)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|name| is_digest(name)) else {
                continue;
            };
            entries += 1;
            for file in WalkDir::new(entry.path()) {
                let file = file?;
                if file.file_type().is_file() {
                    bytes += file.metadata()?.len();
                }
            }
            for (key, digest) in listed(&entry.path(), name).unwrap_or_default() {
                rows.push(format!("{key} {digest} {name}\n"));
            }
        }
        rows.sort_unstable();
        let mut index = NamedTempFile::new()?;
        index.write_all(rows.concat().as_bytes())?;
        // Beside the entries, as a rename cannot leave the file system.
        let made = tempfile::Builder::new()
            .prefix(".making-")
            .tempdir_in(&store)?;
        let earlier = Self { store, index, made };
        Ok((earlier, [entries, bytes, rows.len() as u64]))
    }

    /// Make the entry of a gate that passed, and say in the log what it holds.
    pub(in crate::packed) fn save(&self, mut out: impl Write) -> io::Result<()> {
        match self.publish() {
            Ok((objects, bytes)) => writeln!(
                out,
                "SDK objects for later runs: {objects} objects, {bytes} bytes"
            ),
            Err(error) => writeln!(out, "SDK objects for later runs: not saved: {error}"),
        }
    }

    fn publish(&self) -> io::Result<(usize, usize)> {
        let made = self.made.path();
        let mut lines = Vec::new();
        let mut size = 0;
        for file in fs::read_dir(made)? {
            let file = file?;
            match file.file_name().to_str().filter(|name| is_digest(name)) {
                Some(key) => {
                    let bytes = fs::read(file.path())?;
                    size += bytes.len();
                    lines.push(format!("{key} {}\n", blake3::hash(&bytes).to_hex()));
                }
                // A launcher that was stopped leaves an unfinished file.
                None => fs::remove_file(file.path())?,
            }
        }
        if lines.is_empty() {
            return Ok((0, 0));
        }
        lines.sort_unstable();
        let list = format!("{LIST_HEAD}{}", lines.concat());
        fs::write(made.join(LIST), &list)?;
        let name = blake3::hash(list.as_bytes()).to_hex();
        let entry = self.store.join(name.as_str());
        match fs::rename(made, &entry) {
            Ok(()) => Ok((lines.len(), size)),
            // A damaged file of it was compiled again. The tester keeps the
            // entry that it has, so this run adds none.
            Err(_) if entry.exists() => Ok((0, 0)),
            Err(error) => Err(error),
        }
    }
}

/// Hand the objects on to the launchers below `command`, or take them away.
pub(in crate::packed) fn offer(
    command: &mut Command,
    earlier: Option<&Earlier>,
    tree: &Path,
    work: &Path,
) -> Result<()> {
    for name in [OFFERED, MADE, INDEX, FOLDERS] {
        command.env_remove(name);
    }
    let cache = env::var_os(CACHE).filter(|cache| !cache.is_empty());
    let (Some(earlier), Some(cache)) = (earlier, cache) else {
        return Ok(());
    };
    let sdk = env::var_os("HGL_HGRAPH_SDK").unwrap_or_default();
    // The pack is unpacked beside its tree, and the SDK too.
    let pack = tree.parent().filter(|pack| pack.file_name().is_some());
    let folders = env::join_paths([
        cache.as_os_str(),
        tree.as_os_str(),
        pack.map_or(OsStr::new(""), Path::as_os_str),
        sdk.as_os_str(),
        work.as_os_str(),
    ])?;
    command
        .env(MADE, earlier.made.path())
        .env(INDEX, earlier.index.path())
        .env(FOLDERS, folders);
    Ok(())
}

/// The folders of this step, each with its number, the longest first.
struct Folders(Vec<(usize, String)>);

impl Folders {
    /// `given` is in the order of [`offer`]. The toolchain in the cache has a
    /// name made of this step's paths, so it is a folder too, with number 0.
    fn of(given: &[PathBuf], command: &[&str]) -> Option<Self> {
        let toolchains = format!("{}/toolchains/", given.first()?.to_str()?);
        let toolchain = command.iter().find_map(|argument| {
            let (_, rest) = argument.split_once(&toolchains)?;
            Some(format!("{toolchains}{}", rest.split_once('/')?.0))
        });
        let mut folders: Vec<_> = toolchain.into_iter().map(|path| (0, path)).collect();
        for (index, path) in given.iter().enumerate() {
            let path = path.to_str()?;
            if !path.is_empty() {
                folders.push((index + 1, path.to_owned()));
            }
        }
        // Ninja's dependency files escape other characters, and a short
        // path cannot be looked for in an object.
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"/._+-".contains(&byte);
        if !folders.iter().all(|(_, path)| {
            path.starts_with('/')
                && !path.ends_with('/')
                && path.len() >= PIECE
                && path.bytes().all(plain)
        }) {
            return None;
        }
        folders.sort_by_key(|(_, path)| std::cmp::Reverse(path.len()));
        Some(Self(folders))
    }

    /// `text` with a fixed name for each folder. Two texts never give the
    /// same one: [`Self::placed`] undoes it, and a text with a mark has none.
    fn portable(&self, text: &str) -> Option<String> {
        if text.contains(MARK) {
            return None;
        }
        let mut text = text.to_owned();
        for (number, path) in &self.0 {
            text = text.replace(&format!("{path}/"), &format!("{MARK}{number}/"));
        }
        Some(text)
    }

    /// A portable text with the folders of this step.
    fn placed(&self, text: &str) -> Option<String> {
        let mut text = text.to_owned();
        for (number, path) in self.0.iter().rev() {
            text = text.replace(&format!("{MARK}{number}/"), &format!("{path}/"));
        }
        (!text.contains(MARK)).then_some(text)
    }

    /// Whether `object` has a piece of a folder's path in it.
    fn appear_in(&self, object: &[u8]) -> bool {
        let pieces: HashSet<&[u8]> = self
            .0
            .iter()
            .flat_map(|(_, path)| path.as_bytes().windows(PIECE))
            .collect();
        // Most places of an object fail on their first two bytes.
        let mut starts = vec![false; 1 << 16];
        let start = |piece: &[u8]| usize::from(u16::from_le_bytes([piece[0], piece[1]]));
        for piece in &pieces {
            starts[start(piece)] = true;
        }
        object
            .windows(PIECE)
            .any(|piece| starts[start(piece)] && pieces.contains(piece))
    }
}

/// One unit, with its key among the objects of earlier runs.
pub(super) struct Reuse {
    made: PathBuf,
    index: PathBuf,
    key: String,
    folders: Folders,
}

impl Reuse {
    /// The key for `command`, whose generated text has the digest
    /// `contents`, or `None` where nothing is to be taken or kept. `run` is
    /// the store of this run, where the digests of its directories stay.
    pub(super) fn open(run: &Path, command: &[OsString], contents: &Hash) -> Option<Self> {
        let made = PathBuf::from(env::var_os(MADE)?);
        let index = PathBuf::from(env::var_os(INDEX)?);
        let given: Vec<_> = env::split_paths(&env::var_os(FOLDERS)?).collect();
        if env::var_os(CACHE)? != *given.first()? {
            return None;
        }
        let command: Vec<_> = command
            .iter()
            .map(|argument| argument.to_str())
            .collect::<Option<_>>()?;
        let folders = Folders::of(&given, &command)?;
        let key = key(run, &folders, &command, contents)?;
        Some(Self {
            made,
            index,
            key,
            folders,
        })
    }

    /// Put the kept object and its dependency file in place, if there are any.
    pub(super) fn take(&self, object: &Path, dep: &Path) -> io::Result<bool> {
        let (Ok(rows), Some(store)) = (indexed(&self.index, &self.key), self.made.parent()) else {
            return Ok(false);
        };
        // Two entries can hold one key, so a damaged one is no end.
        for row in rows {
            let Some((digest, entry)) = row.split_once(' ') else {
                continue;
            };
            let file = fs::read(store.join(entry).join(&self.key)).unwrap_or_default();
            if blake3::hash(&file).to_hex().as_str() != digest {
                note("warning\ta kept object is damaged");
                continue;
            }
            let Some((deps, bytes)) = unpacked(&file) else {
                continue;
            };
            let Some(deps) = self.folders.placed(deps) else {
                continue;
            };
            fs::write(object, bytes)?;
            fs::write(dep, deps)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Keep what this run compiled. False where it holds a path of this step.
    pub(super) fn keep(&self, object: &Path, dep: &Path) -> io::Result<bool> {
        let bytes = fs::read(object)?;
        if self.folders.appear_in(&bytes) {
            return Ok(false);
        }
        let Some(deps) = self.folders.portable(&fs::read_to_string(dep)?) else {
            return Ok(false);
        };
        // A rename, so that the entry never gets a part of a file.
        let mut file = NamedTempFile::new_in(&self.made)?;
        file.write_all(&packed(&deps, &bytes))?;
        file.persist(self.made.join(&self.key))?;
        Ok(true)
    }
}

/// `DIGEST ENTRY` of each line of `index` that has `key`. Every launcher asks
/// for one key, so it seeks the first such line and reads no others.
fn indexed(index: &Path, key: &str) -> io::Result<Vec<String>> {
    let index = File::open(index)?;
    let row = |at: u64| -> io::Result<String> {
        let mut row = [0; ROW];
        index.read_exact_at(&mut row, at * ROW as u64)?;
        Ok(String::from_utf8_lossy(&row).into_owned())
    };
    let end = index.metadata()?.len() / ROW as u64;
    let (mut from, mut to) = (0, end);
    while from < to {
        let middle = from + (to - from) / 2;
        // A line starts with its key, so it sorts after the key alone.
        if row(middle)?.as_str() < key {
            from = middle + 1;
        } else {
            to = middle;
        }
    }
    let mut found = Vec::new();
    for at in from..end {
        let row = row(at)?;
        let Some(rest) = row.strip_prefix(key) else {
            break;
        };
        found.push(rest.trim().to_owned());
    }
    Ok(found)
}

/// The file of an object in an entry: the length of the dependency file in
/// eight bytes, that file, then the object.
fn packed(deps: &str, object: &[u8]) -> Vec<u8> {
    let length = (deps.len() as u64).to_le_bytes();
    [&length[..], deps.as_bytes(), object].concat()
}

/// The dependency file and the object of [`packed`].
fn unpacked(file: &[u8]) -> Option<(&str, &[u8])> {
    let (length, rest) = file.split_first_chunk()?;
    let length = usize::try_from(u64::from_le_bytes(*length)).ok()?;
    let (deps, object) = rest.split_at_checked(length)?;
    Some((std::str::from_utf8(deps).ok()?, object))
}

/// A key of contents alone, or `None` for a command it cannot cover.
fn key(run: &Path, folders: &Folders, command: &[&str], contents: &Hash) -> Option<String> {
    // These read files or settings of the host that the key does not hold.
    let uncovered = |argument: &&str| {
        argument.ends_with("=native")
            || ["@", "-B", "-specs", "-fplugin", "-fprofile", "-imacros"]
                .iter()
                .any(|start| argument.starts_with(start))
    };
    if command.iter().any(uncovered) {
        return None;
    }
    let mut hash = Hasher::new();
    field(&mut hash, FORMAT);
    field(&mut hash, env::consts::ARCH.as_bytes());
    for variable in [
        "CPATH",
        "CPLUS_INCLUDE_PATH",
        "GCC_EXEC_PREFIX",
        "COMPILER_PATH",
        "SOURCE_DATE_EPOCH",
    ] {
        let value = env::var_os(variable);
        hash.update(&[u8::from(value.is_some())]);
        field(&mut hash, value.unwrap_or_default().as_encoded_bytes());
    }
    hash.update(&(command.len() as u64).to_le_bytes());
    for argument in command {
        field(&mut hash, folders.portable(argument)?.as_bytes());
    }
    // A precompiled header is made of files that the key covers, by the same
    // compiler. Its own bytes differ from run to run.
    for pair in command.windows(2).filter(|pair| pair[0] == "-include") {
        let precompiled = Path::new(&format!("{}.gch", pair[1])).is_file();
        hash.update(&[u8::from(precompiled)]);
    }
    field(&mut hash, contents.as_bytes());
    field(&mut hash, toolchain(run, folders, command)?.as_bytes());
    Some(hash.finalize().to_hex().to_string())
}

/// The digest of the compiler and of all directories it searches with these
/// flags. They stay as they are within a step, so the first unit works it
/// out and leaves it in the store of this run. An empty file says it failed.
fn toolchain(run: &Path, folders: &Folders, command: &[&str]) -> Option<String> {
    let (compiler, arguments) = command.split_first()?;
    let mut flags = Vec::new();
    let mut arguments = arguments.iter().take_while(|argument| **argument != "-MD");
    while let Some(&argument) = arguments.next() {
        match argument {
            "-include" => _ = arguments.next(),
            "-Winvalid-pch" => {}
            _ => flags.push(argument),
        }
    }
    let mut name = Hasher::new();
    for argument in [compiler].into_iter().chain(&flags) {
        field(&mut name, argument.as_bytes());
    }
    let memo = run.join(format!("toolchain-{}", name.finalize().to_hex()));
    let read = || fs::read_to_string(&memo).ok();
    let lock = File::options()
        .create(true)
        .append(true)
        .open(memo.with_extension("lock"))
        .ok()?;
    lock.lock().ok()?;
    let digest = read().or_else(|| {
        let digest = inputs(folders, compiler, &flags).unwrap_or_else(|error| {
            note(&format!("warning\tno objects of earlier runs: {error}"));
            String::new()
        });
        let mut file = NamedTempFile::new_in(run).ok()?;
        file.write_all(digest.as_bytes()).ok()?;
        file.persist(&memo).ok()?;
        Some(digest)
    })?;
    (!digest.is_empty()).then_some(digest)
}

fn inputs(folders: &Folders, compiler: &str, flags: &[&str]) -> Result<String> {
    let ask = |arguments: &[&str]| -> Result<std::process::Output> {
        let output = Command::new(compiler)
            .args(flags)
            .args(arguments)
            .env("LC_ALL", "C")
            .output()?;
        if !output.status.success() {
            return Err(format!("{compiler} {}: {}", arguments.join(" "), output.status).into());
        }
        Ok(output)
    };
    let mut hash = Hasher::new();
    file(&mut hash, Path::new(compiler))?;
    for program in ["cc1plus", "as"] {
        let output = ask(&[&format!("-print-prog-name={program}")])?;
        let path = String::from_utf8(output.stdout)?;
        file(&mut hash, &found(Path::new(path.trim_end()))?)?;
    }
    let output = ask(&["-E", "-v", "-x", "c++", "/dev/null", "-o", "/dev/null"])?;
    for directory in searched(&String::from_utf8(output.stderr)?)? {
        let name = folders
            .portable(&format!("{directory}/"))
            .ok_or("a directory has a mark in its name")?;
        field(&mut hash, name.as_bytes());
        field(&mut hash, tree_digest(Path::new(directory))?.as_bytes());
    }
    Ok(hash.finalize().to_hex().to_string())
}

/// A program as the shell finds it. GCC names one of its own by its path.
fn found(program: &Path) -> Result<PathBuf> {
    if program.components().count() > 1 {
        return Ok(program.to_owned());
    }
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path)
        .map(|directory| directory.join(program))
        .find(|file| file.is_file())
        .ok_or_else(|| format!("no {} on the PATH", program.display()).into())
}

/// The directories that `-v` lists, in the order of the search.
fn searched(said: &str) -> Result<Vec<&str>> {
    let (_, list) = said
        .split_once("#include \"...\" search starts here:\n")
        .ok_or("the compiler lists no directories")?;
    let (list, _) = list
        .split_once("End of search list.")
        .ok_or("the compiler's list has no end")?;
    let directories: Vec<_> = list
        .lines()
        .filter_map(|line| line.strip_prefix(' '))
        .collect();
    if directories.is_empty() || directories.iter().any(|line| line.ends_with(')')) {
        return Err("the compiler searches places that are no plain directories".into());
    }
    Ok(directories)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(step: &str, toolchain: &str) -> Folders {
        let given = ["native-cache", "tree-x", "", "sdk", "tmp/work"]
            .map(|name| PathBuf::from(format!("{step}/{name}").trim_end_matches('/')));
        let flag = format!("-I{step}/native-cache/toolchains/{toolchain}/runtime/include");
        Folders::of(&given, &["c++", &flag]).unwrap()
    }

    #[test]
    fn a_text_moves_from_one_step_to_another() {
        let first = folders("/runs/first", "0123");
        let second = folders("/runs/second", "4567");
        let deps = |step: &str, toolchain: &str| {
            format!(
                "unit.o: modules/a.cpp {step}/sdk/include/a.h \\\n \
                 {step}/native-cache/toolchains/{toolchain}/pch/hgl_pch.h.gch /usr/include/b.h\n"
            )
        };
        let portable = first.portable(&deps("/runs/first", "0123")).unwrap();
        assert!(!portable.contains("/runs/"), "{portable}");
        assert_eq!(
            second.placed(&portable).unwrap(),
            deps("/runs/second", "4567")
        );
        // A folder is a whole name, and a mark in a text is not ours.
        assert_eq!(first.portable("/runs/firsts/a").unwrap(), "/runs/firsts/a");
        assert!(first.portable("@hgl-step-1/a").is_none());
        assert!(second.placed("@hgl-step-9/a").is_none());
    }

    #[test]
    fn the_index_gives_every_line_of_a_key() {
        let digest = |byte: u8| blake3::hash(&[byte]).to_hex().to_string();
        // Key 3 is in two entries, and no line has key 9.
        let mut rows: Vec<_> = [(0, 20), (1, 20), (2, 21), (3, 20), (3, 21), (4, 21)]
            .map(|(key, entry)| format!("{} {} {}\n", digest(key), digest(10), digest(entry)))
            .into();
        rows.sort_unstable();
        let mut index = NamedTempFile::new().unwrap();
        index.write_all(rows.concat().as_bytes()).unwrap();
        let found = |key| indexed(index.path(), &digest(key)).unwrap();
        let line = |entry| format!("{} {}", digest(10), digest(entry));
        for (key, entry) in [(0, 20), (1, 20), (2, 21), (4, 21)] {
            assert_eq!(found(key), [line(entry)], "{key}");
        }
        let mut both = [line(20), line(21)];
        both.sort_unstable();
        assert_eq!(found(3), both);
        assert!(found(9).is_empty());
        let empty = NamedTempFile::new().unwrap();
        assert!(indexed(empty.path(), &digest(0)).unwrap().is_empty());
    }

    #[test]
    fn an_object_keeps_its_dependency_file() {
        let file = packed("unit.o: a.cpp\n", b"\x7fELF\0");
        assert_eq!(
            unpacked(&file),
            Some(("unit.o: a.cpp\n", &b"\x7fELF\0"[..]))
        );
        assert!(unpacked(&file[..12]).is_none());
        assert!(unpacked(b"short").is_none());
    }

    #[test]
    fn a_folder_with_a_name_that_make_escapes_is_refused() {
        let given = [PathBuf::from("/runs/with space/cache")];
        assert!(Folders::of(&given, &["c++"]).is_none());
        assert!(Folders::of(&[PathBuf::from("/runs")], &["c++"]).is_none());
    }

    #[test]
    fn a_piece_of_a_path_is_found_in_an_object() {
        let folders = folders("/runs/first", "0123");
        assert!(folders.appear_in(b"\x7fELF\0/runs/first/sdk/include/a.h\0"));
        // As a compiler stores it that copies the text by instructions.
        assert!(folders.appear_in(b"\x48\xb8/runs/fi\x48\xba"));
        assert!(!folders.appear_in(b"\x7fELF\0tests/hgraph/fixtures/calls/a.hgl\0"));
        assert!(!folders.appear_in(b"short"));
    }

    #[test]
    fn the_search_list_is_read_whole_or_refused() {
        let said = "ignoring x\n#include \"...\" search starts here:\n /q\n\
                    #include <...> search starts here:\n /a\n /b\nEnd of search list.\n /c\n";
        assert_eq!(searched(said).unwrap(), ["/q", "/a", "/b"]);
        let apple = said.replace(" /b", " /b (framework directory)");
        assert!(searched(&apple).is_err());
        assert!(searched("").is_err());
    }
}
