//! Run-local object reuse for the packed SDK gate. Ninja still owns each
//! workspace's outputs and reads a dependency file even on a hit.
use std::collections::HashSet;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use blake3::Hasher;

use crate::Result;

mod survey;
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

fn field(hash: &mut Hasher, bytes: &[u8]) {
    hash.update(&bytes.len().to_le_bytes());
    hash.update(bytes);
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

fn key(store: &Path, command: &[OsString], source: &Path) -> io::Result<Option<Key>> {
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
    Ok(Some(Key::new(
        text,
        [paths.step, paths.names, flags, environment, headers, pch],
        &compiler,
    )))
}

fn record_hit(dir: &Path) -> io::Result<()> {
    let mut hit = tempfile::NamedTempFile::new_in(dir)?;
    writeln!(hit, "hit")?;
    hit.keep().map_err(|error| error.error)?;
    Ok(())
}

/// Serialize one key across Ninja processes. Publish both files with one
/// rename so interruption or compiler failure cannot leave a partial hit.
pub(crate) fn compile(command: &[OsString]) -> Result<u8> {
    let [compiler, args @ ..] = command else {
        return Err("missing compiler".into());
    };
    let run = || -> Result<u8> {
        let status = Command::new(compiler).args(args).status()?;
        Ok(crate::test_pack::exit_code(status))
    };
    let survey = env::var_os("HGL_PACKED_OBJECT_SURVEY").map(PathBuf::from);
    let bypass = || {
        survey::record(survey.as_deref(), None)?;
        run()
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
    let Ok(Some(key)) = key(&store, command, Path::new(source)) else {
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
        if let Some(dir) = env::var_os("HGL_PACKED_SDK_TIMING").filter(|dir| !dir.is_empty())
            && let Err(error) = record_hit(Path::new(&dir))
        {
            eprintln!("SDK timing: {error}");
        }
        return Ok(0);
    }
    let code = run()?;
    if code == 0 {
        let temp = tempfile::tempdir_in(&store)?;
        fs::copy(object, temp.path().join("object"))?;
        fs::copy(dep, temp.path().join("deps"))?;
        fs::rename(temp.path(), entry)?;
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
