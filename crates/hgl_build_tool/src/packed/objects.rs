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

/// The emitter writes literal sibling includes for module and type headers.
/// Angle includes come from the fixed SDK and runtime. A provider can have
/// arbitrary includes, so leave those compilations to the native compiler.
fn generated(path: &Path, seen: &mut HashSet<PathBuf>, hash: &mut Hasher) -> io::Result<bool> {
    if !seen.insert(path.to_owned()) {
        return Ok(true);
    }
    let text = fs::read_to_string(path)?;
    field(hash, path.as_os_str().as_encoded_bytes());
    field(hash, text.as_bytes());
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
            || !generated(&path.with_file_name(name), seen, hash)?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn key(store: &Path, command: &[OsString], source: &Path) -> io::Result<Option<PathBuf>> {
    let mut hash = Hasher::new();
    // The driver uses workspace-relative source, object and depfile names.
    // Keep them: __FILE__ and Ninja dependencies must agree on a hit.
    for arg in command {
        field(&mut hash, arg.as_encoded_bytes());
    }
    for variable in ["MACOSX_DEPLOYMENT_TARGET", "SDKROOT"] {
        field(
            &mut hash,
            env::var_os(variable).unwrap_or_default().as_encoded_bytes(),
        );
    }
    hash.update(&digest(store, Path::new(&command[0]))?);
    let mut seen = HashSet::new();
    if !generated(source, &mut seen, &mut hash)? {
        return Ok(None);
    }
    for pair in command.windows(2).filter(|args| args[0] == "-include") {
        let header = Path::new(&pair[1]);
        if !generated(header, &mut seen, &mut hash)? {
            return Ok(None);
        }
        for suffix in [".gch", ".pch"] {
            let mut path = header.as_os_str().to_owned();
            path.push(suffix);
            if Path::new(&path).is_file() {
                field(&mut hash, suffix.as_bytes());
                hash.update(&digest(store, Path::new(&path))?);
            }
        }
    }
    Ok(Some(store.join(hash.finalize().to_hex().as_str())))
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
    let [.., md, mf, dep, c, source, o, object] = args else {
        return run();
    };
    if md != "-MD"
        || mf != "-MF"
        || c != "-c"
        || o != "-o"
        || args.iter().any(|a| a == "-g")
        || env::var_os("HGL_CPP_FLAGS").is_some_and(|flags| !flags.is_empty())
    {
        return run();
    }
    let store = PathBuf::from(env::var_os("HGL_PACKED_OBJECTS").ok_or("missing object store")?);
    let Ok(Some(entry)) = key(&store, command, Path::new(source)) else {
        return run();
    };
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
