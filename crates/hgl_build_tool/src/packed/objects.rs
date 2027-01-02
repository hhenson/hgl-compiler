//! Object reuse for the packed SDK gate, within a run and, where the tester
//! offers a directory for it, from earlier runs ([`reuse`]). Ninja still owns
//! each workspace's outputs and reads a dependency file even on a hit.
use std::collections::HashSet;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use blake3::Hasher;
use hgl_driver::digest::field;

use crate::Result;

pub(super) mod reuse;
mod survey;
use reuse::Reuse;
use survey::Key;
pub(crate) use survey::compare_logs;
pub(super) use survey::report;

/// The compiler and PCH can be large. Memoize their content digests for
/// unchanged files in this run, including inode change time for replacements.
fn digest(store: &Path, path: &Path) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    let memo = store.join(format!(
        "digest-{}-{}-{}-{}-{}",
        meta.dev(),
        meta.ino(),
        meta.ctime(),
        meta.ctime_nsec(),
        meta.len()
    ));
    if let Ok(bytes) = fs::read(&memo) {
        return Ok(bytes);
    }
    let mut hash = Hasher::new();
    hash.update_reader(file)?;
    let bytes = hash.finalize().as_bytes().to_vec();
    let mut temp = tempfile::NamedTempFile::new_in(store)?;
    temp.write_all(&bytes)?;
    temp.persist(memo)?;
    Ok(bytes)
}

/// Keep the step root in the key, but count a move separately from
/// changes to paths within the unpacked tree.
struct Paths {
    root: Option<OsString>,
    step: Hasher,
    names: Hasher,
}

impl Paths {
    fn add(&mut self, bytes: &[u8]) {
        // The relocated tree and SDK are siblings. Match the tree first
        // so its random basename also belongs to the step digest.
        let tree = self.root.as_deref().map(Path::new);
        let pack = tree
            .and_then(Path::parent)
            .filter(|dir| dir.file_name().is_some());
        for root in tree.into_iter().chain(pack) {
            let root = root.as_os_str().as_encoded_bytes();
            if root.is_empty() {
                continue;
            }
            let Some(at) = bytes
                .windows(root.len())
                .enumerate()
                .find_map(|(at, part)| {
                    (part == root && matches!(bytes.get(at + root.len()), None | Some(b'/')))
                        .then_some(at)
                })
            else {
                continue;
            };
            self.names.update(&[1]);
            field(&mut self.names, &bytes[..at]);
            field(&mut self.names, &bytes[at + root.len()..]);
            field(&mut self.step, root);
            return;
        }
        self.names.update(&[0]);
        field(&mut self.names, bytes);
    }
}

/// The emitter writes literal sibling includes for module and type headers.
/// Angle includes come from the fixed SDK and runtime. A provider can have
/// arbitrary includes, so leave those compilations to the native compiler.
fn generated(
    path: &Path,
    seen: &mut HashSet<PathBuf>,
    hash: &mut Hasher,
    paths: &mut Paths,
    source: Option<&mut Hasher>,
) -> io::Result<bool> {
    if !seen.insert(path.to_owned()) {
        return Ok(true);
    }
    let text = fs::read_to_string(path)?;
    paths.add(path.as_os_str().as_encoded_bytes());
    if let Some(source) = source {
        field(source, text.as_bytes());
    } else {
        field(hash, text.as_bytes());
    }
    for line in text.lines() {
        let Some(include) = line.strip_prefix("#include ") else {
            continue;
        };
        if include.starts_with('<') {
            continue;
        }
        let Some(name) = include.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
            return Ok(false);
        };
        if name.contains('/')
            || !(name.starts_with("mod-") || name.starts_with("type-"))
            || !generated(&path.with_file_name(name), seen, hash, paths, None)?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Makes GCC name the files that a precompiled header was made of in the
/// dependency file. Without it a unit does not show that it read them.
const PCH_DEPS: &str = "-fpch-deps";

/// The run-local key, with the digest of the generated text that it covers and
/// the files of that text.
fn key(
    store: &Path,
    command: &[OsString],
    source: &Path,
) -> io::Result<Option<(Key, blake3::Hash, HashSet<PathBuf>)>> {
    let mut flags = Hasher::new();
    let mut paths = Paths {
        root: env::var_os("HGL_TEST_ROOT"),
        step: Hasher::new(),
        names: Hasher::new(),
    };
    let mut environment = Hasher::new();
    let mut headers = Hasher::new();
    let mut pch = Hasher::new();
    let mut text = Hasher::new();
    // Keep every argument in order, including paths observable via __FILE__
    // and Ninja. A marker in the flags preserves the positions of paths.
    for arg in command {
        let bytes = arg.as_encoded_bytes();
        if bytes.contains(&b'/') {
            flags.update(&[1]);
            paths.add(bytes);
        } else {
            flags.update(&[0]);
            field(&mut flags, bytes);
        }
    }
    for variable in ["MACOSX_DEPLOYMENT_TARGET", "SDKROOT"] {
        if let Some(value) = env::var_os(variable) {
            environment.update(&[1]);
            field(&mut environment, value.as_encoded_bytes());
        } else {
            environment.update(&[0]);
        }
    }
    let compiler = digest(store, Path::new(&command[0]))?;
    let mut seen = HashSet::new();
    if !generated(source, &mut seen, &mut headers, &mut paths, Some(&mut text))? {
        return Ok(None);
    }
    for pair in command.windows(2).filter(|args| args[0] == "-include") {
        let header = Path::new(&pair[1]);
        if !generated(header, &mut seen, &mut headers, &mut paths, None)? {
            return Ok(None);
        }
        for suffix in [".gch", ".pch"] {
            let mut path = header.as_os_str().to_owned();
            path.push(suffix);
            if Path::new(&path).is_file() {
                field(&mut pch, suffix.as_bytes());
                field(&mut pch, &digest(store, Path::new(&path))?);
            }
        }
    }
    let mut contents = Hasher::new();
    contents.update(text.finalize().as_bytes());
    contents.update(headers.finalize().as_bytes());
    let key = Key::new(
        text,
        [paths.step, paths.names, flags, environment, headers, pch],
        &compiler,
    );
    Ok(Some((key, contents.finalize(), seen)))
}

/// Tell the step's timing report what became of a unit, where it has one.
fn note(lines: &str) {
    let Some(dir) = env::var_os("HGL_PACKED_SDK_TIMING").filter(|dir| !dir.is_empty()) else {
        return;
    };
    let write = || -> io::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        writeln!(file, "{lines}")?;
        file.keep().map_err(|error| error.error)?;
        Ok(())
    };
    if let Err(error) = write() {
        eprintln!("SDK timing: {error}");
    }
}

/// Publish both files with one rename, for the other programs of this run.
fn share(store: &Path, entry: &Path, object: &Path, dep: &Path) -> io::Result<()> {
    let temp = tempfile::tempdir_in(store)?;
    fs::copy(object, temp.path().join("object"))?;
    fs::copy(dep, temp.path().join("deps"))?;
    fs::rename(temp.path(), entry)
}

/// Serialize one key across Ninja processes. Publish both files with one
/// rename so interruption or compiler failure cannot leave a partial hit.
pub(crate) fn compile(command: &[OsString]) -> Result<u8> {
    let [compiler, args @ ..] = command else {
        return Err("missing compiler".into());
    };
    let run = |extra: Option<&str>| -> Result<u8> {
        let status = Command::new(compiler).args(extra).args(args).status()?;
        Ok(crate::test_pack::exit_code(status))
    };
    let survey = env::var_os("HGL_PACKED_OBJECT_SURVEY").map(PathBuf::from);
    let bypass = || {
        survey::record(survey.as_deref(), None)?;
        run(None)
    };
    let [.., md, mf, dep, c, source, o, object] = args else {
        return bypass();
    };
    if md != "-MD"
        || mf != "-MF"
        || c != "-c"
        || o != "-o"
        || args.iter().any(|a| a == "-g")
        || env::var_os("HGL_CPP_FLAGS").is_some_and(|flags| !flags.is_empty())
    {
        return bypass();
    }
    let store = PathBuf::from(env::var_os("HGL_PACKED_OBJECTS").ok_or("missing object store")?);
    let Ok(Some((key, contents, texts))) = key(&store, command, Path::new(source)) else {
        return bypass();
    };
    survey::record(survey.as_deref(), Some(&key))?;
    let entry = store.join(key.id());
    let lock = File::options()
        .create(true)
        .append(true)
        .open(entry.with_extension("lock"))?;
    lock.lock()?;
    if entry.is_dir() {
        fs::copy(entry.join("object"), object)?;
        fs::copy(entry.join("deps"), dep)?;
        note("hit");
        return Ok(0);
    }
    let (object, dep) = (Path::new(object), Path::new(dep));
    let reuse = Reuse::open(&store, command, &contents, texts);
    if let Some(reuse) = &reuse
        && reuse.take(object, dep)?
    {
        share(&store, &entry, object, dep)?;
        note("hit\nearlier");
        return Ok(0);
    }
    // Only GCC has the programs that a key of earlier runs asks for.
    let code = run(reuse.is_some().then_some(PCH_DEPS))?;
    if code == 0 {
        share(&store, &entry, object, dep)?;
        if let Some(reuse) = &reuse {
            match reuse.keep(object, dep) {
                Ok(None) => {}
                Ok(Some(why)) => note(why),
                // The unit is built. Only a later run misses it.
                Err(error) => note(&format!("warning\tobject not kept: {error}")),
            }
        }
    }
    Ok(code)
}

#[test]
fn moving_the_step_changes_only_the_root_digest() {
    let digests = |pack: &str, tree: &str, argument: &str| {
        let mut paths = Paths {
            root: Some(format!("{pack}/{tree}").into()),
            step: Hasher::new(),
            names: Hasher::new(),
        };
        paths.add(argument.as_bytes());
        (paths.step.finalize(), paths.names.finalize())
    };
    let (step, names) = digests("/first", "tree-a", "-I/first/sdk/include");
    let (moved, same) = digests("/second", "tree-b", "-I/second/sdk/include");
    assert_ne!(step, moved);
    assert_eq!(names, same);
    assert_ne!(names, digests("/first", "tree-a", "-I/first/sdk/other").1);
    let (step, names) = digests("/first", "tree-a", "/first/tree-a/header");
    let (moved, same) = digests("/first", "tree-b", "/first/tree-b/header");
    assert_ne!(step, moved);
    assert_eq!(names, same);
}
