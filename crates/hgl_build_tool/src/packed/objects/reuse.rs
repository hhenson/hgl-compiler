//! Objects of earlier runs (#5595). The tester can offer a step a directory
//! that outlives it, in [`OFFERED`]. It gives each step a private copy and
//! decides which step's new entries a later one sees. An entry is a directory
//! named by 64 hexadecimal digits, which appears whole by a rename.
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
use std::path::{Path, PathBuf};
use std::process::Command;

use blake3::{Hash, Hasher};
use walkdir::WalkDir;

use super::{field, note};
use crate::Result;

/// The tester's variable.
const OFFERED: &str = "HGL_AI_REUSE_DIR";
/// The same directory for the launcher, set only where the gate shares objects.
const STORE: &str = "HGL_PACKED_REUSE";
/// The folders of this step, in the order of [`offer`].
const FOLDERS: &str = "HGL_PACKED_REUSE_FOLDERS";
/// `hgl`'s cache. A test that sets its own can spoil what is in it.
const CACHE: &str = "HGL_NATIVE_CACHE";

/// Raise it when the key or the files of an entry change their meaning.
const FORMAT: &[u8] = b"hgl packed object 1";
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

/// Say in the step's log whether earlier runs can help it.
pub(in crate::packed) fn announce(mut out: impl Write) -> io::Result<()> {
    match offered() {
        Some(directory) => {
            let entries = fs::read_dir(directory)?.count();
            writeln!(out, "SDK objects of earlier runs: {entries} offered")
        }
        None => writeln!(out, "SDK objects of earlier runs: no directory for them"),
    }
}

/// Hand the directory on to the launchers below `command`, or take it away.
pub(in crate::packed) fn offer(
    command: &mut Command,
    share: bool,
    tree: &Path,
    work: &Path,
) -> Result<()> {
    command.env_remove(STORE).env_remove(FOLDERS);
    let cache = env::var_os(CACHE).filter(|cache| !cache.is_empty());
    let (true, Some(store), Some(cache)) = (share, offered(), cache) else {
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
    command.env(STORE, store).env(FOLDERS, folders);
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

/// The place of one unit among the objects of earlier runs.
pub(super) struct Reuse {
    store: PathBuf,
    entry: PathBuf,
    folders: Folders,
}

impl Reuse {
    /// The place for `command`, whose generated text has the digest
    /// `contents`, or `None` where nothing is to be taken or kept. `run` is
    /// the store of this run, where the digests of its directories stay.
    pub(super) fn open(run: &Path, command: &[OsString], contents: &Hash) -> Option<Self> {
        let store = PathBuf::from(env::var_os(STORE)?);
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
            entry: store.join(key),
            store,
            folders,
        })
    }

    /// Put the kept object and its dependency file in place, if there are any.
    pub(super) fn take(&self, object: &Path, dep: &Path) -> io::Result<bool> {
        let read = |name| fs::read(self.entry.join(name));
        let (Ok(bytes), Ok(deps), Ok(digest)) = (read("object"), read("deps"), read("digest"))
        else {
            return Ok(false);
        };
        if digest != seal(&bytes, &deps).as_bytes() {
            note("warning\ta kept object is damaged");
            return Ok(false);
        }
        let Some(deps) = String::from_utf8(deps)
            .ok()
            .and_then(|deps| self.folders.placed(&deps))
        else {
            return Ok(false);
        };
        fs::write(object, bytes)?;
        fs::write(dep, deps)?;
        Ok(true)
    }

    /// Keep what this run compiled. False where it holds a path of this step.
    pub(super) fn keep(&self, object: &Path, dep: &Path) -> io::Result<bool> {
        // A damaged entry stays. The tester alone removes what it holds.
        if self.entry.exists() {
            return Ok(true);
        }
        let bytes = fs::read(object)?;
        if self.folders.appear_in(&bytes) {
            return Ok(false);
        }
        let Some(deps) = self.folders.portable(&fs::read_to_string(dep)?) else {
            return Ok(false);
        };
        let made = tempfile::Builder::new()
            .prefix(".making-")
            .tempdir_in(&self.store)?;
        fs::write(made.path().join("digest"), seal(&bytes, deps.as_bytes()))?;
        fs::write(made.path().join("object"), bytes)?;
        fs::write(made.path().join("deps"), deps)?;
        match fs::rename(made.path(), &self.entry) {
            Err(error) if !self.entry.exists() => Err(error),
            _ => Ok(true),
        }
    }
}

/// The digest that finds a damaged entry.
fn seal(object: &[u8], deps: &[u8]) -> String {
    let mut hash = Hasher::new();
    field(&mut hash, object);
    field(&mut hash, deps);
    hash.finalize().to_hex().to_string()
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
        let mut file = tempfile::NamedTempFile::new_in(run).ok()?;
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
    contents(&mut hash, Path::new(compiler))?;
    for program in ["cc1plus", "as"] {
        let output = ask(&[&format!("-print-prog-name={program}")])?;
        let path = String::from_utf8(output.stdout)?;
        contents(&mut hash, &found(Path::new(path.trim_end()))?)?;
    }
    let output = ask(&["-E", "-v", "-x", "c++", "/dev/null", "-o", "/dev/null"])?;
    for directory in searched(&String::from_utf8(output.stderr)?)? {
        let name = folders
            .portable(&format!("{directory}/"))
            .ok_or("a directory has a mark in its name")?;
        field(&mut hash, name.as_bytes());
        tree(&mut hash, Path::new(directory))?;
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

fn contents(hash: &mut Hasher, file: &Path) -> Result<()> {
    let mut bytes = Hasher::new();
    File::open(file)
        .and_then(|file| bytes.update_reader(file).map(|_| ()))
        .map_err(|error| format!("{}: {error}", file.display()))?;
    hash.update(bytes.finalize().as_bytes());
    Ok(())
}

/// Every file below `directory` by name and contents, links followed.
fn tree(hash: &mut Hasher, directory: &Path) -> Result<()> {
    for entry in WalkDir::new(directory)
        .follow_links(true)
        .sort_by_file_name()
    {
        let entry = match entry {
            Ok(entry) => entry,
            // A link that leads nowhere gives the compiler no header.
            Err(error)
                if error.depth() > 0
                    && error.io_error().map(io::Error::kind) == Some(io::ErrorKind::NotFound) =>
            {
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        if entry.file_type().is_file() {
            let name = entry.path().strip_prefix(directory)?;
            hash.update(&[1]);
            field(hash, name.as_os_str().as_encoded_bytes());
            contents(hash, entry.path())?;
        }
    }
    hash.update(&[0]);
    Ok(())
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
