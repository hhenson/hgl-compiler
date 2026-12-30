//! Select libtest cases by the source module that owns them. Cargo records
//! each harness root, and Rust module declarations link it to its files.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufRead, BufReader, Seek};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use syn::{Attribute, Expr, Item, Lit, Meta, Token, punctuated::Punctuated};

use super::{Pack, Program, Report, Result, children, relocate};

const LIMIT: Duration = Duration::from_secs(180);
const CHANGED_PATHS: &str = "target/debug/changed-test-paths";

/// Record the diff while the packer still has Git. The builder's base
/// takes precedence over the main refs available to an older recipe.
pub(super) fn pack_paths(tree: &Path) -> Result<()> {
    let base = if let Some(base) = env::var_os("HGL_AI_BASE_SHA").filter(|base| base != "none") {
        Some(base)
    } else {
        let mut main = None;
        for candidate in ["refs/remotes/origin/main", "refs/heads/main"] {
            let resolved = Command::new("git")
                .args(["rev-parse", "--verify", "--quiet", candidate])
                .output()?;
            if resolved.status.success() {
                main = Some(candidate.into());
                break;
            }
        }
        main
    };
    let Some(base) = base else {
        // A local pack without main can still run the workspace suite.
        println!("No base SHA or main ref for changed-test selection");
        return Ok(());
    };
    let merge_base = crate::output(Command::new("git").args(["merge-base", "HEAD"]).arg(base))?;
    let merge_base = std::str::from_utf8(&merge_base.stdout)?.trim_end();
    let diff = crate::output(Command::new("git").args([
        "diff",
        "--name-only",
        "-z",
        "--no-renames",
        "--diff-filter=AMT",
        merge_base,
        "HEAD",
        "--",
        "crates",
    ]))?;
    let paths = tree.join(CHANGED_PATHS);
    fs::create_dir_all(paths.parent().expect("path list has a directory"))?;
    fs::write(paths, diff.stdout)?;
    Ok(())
}

struct Module {
    file: PathBuf,
    test_only: bool,
}

type Modules = BTreeMap<String, Module>;

fn requires_test(meta: &Meta) -> bool {
    match meta {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) if list.path.is_ident("all") => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .is_ok_and(|parts| parts.iter().any(requires_test)),
        _ => false,
    }
}

fn test_module(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg") && attr.parse_args::<Meta>().is_ok_and(|m| requires_test(&m))
    })
}

fn explicit_path(attrs: &[Attribute]) -> Option<PathBuf> {
    attrs.iter().find_map(|attr| {
        if let Meta::NameValue(value) = &attr.meta
            && value.path.is_ident("path")
            && let Expr::Lit(expr) = &value.value
            && let Lit::Str(path) = &expr.lit
        {
            return Some(path.value().into());
        }
        None
    })
}

fn read_module(
    file: &Path,
    module_dir: &Path,
    prefix: &str,
    test_only: bool,
    modules: &mut Modules,
) -> Result<()> {
    let syntax = syn::parse_file(&fs::read_to_string(file)?)
        .map_err(|error| format!("{}: {error}", file.display()))?;
    read_items(&syntax.items, file, module_dir, prefix, test_only, modules)
}

fn read_items(
    items: &[Item],
    file: &Path,
    module_dir: &Path,
    prefix: &str,
    test_only: bool,
    modules: &mut Modules,
) -> Result<()> {
    let has_test = items.iter().any(|item| {
        matches!(item, Item::Fn(function) if function.attrs.iter().any(|a| a.path().is_ident("test")))
    });
    modules.insert(
        prefix.into(),
        Module {
            file: file.into(),
            test_only: test_only || has_test,
        },
    );
    for item in items {
        let Item::Mod(module) = item else {
            continue;
        };
        let name = module.ident.to_string();
        let name = name.strip_prefix("r#").unwrap_or(&name);
        let prefix = format!("{prefix}{name}::");
        let test_only = test_only || test_module(&module.attrs);
        let override_path = explicit_path(&module.attrs);
        if let Some((_, items)) = &module.content {
            let directory = module_dir.join(override_path.as_deref().unwrap_or(Path::new(name)));
            read_items(items, file, &directory, &prefix, test_only, modules)?;
            continue;
        }
        let (source, directory) = if let Some(path) = override_path {
            let source = module_dir.join(path);
            let directory = source
                .parent()
                .expect("module path has a parent")
                .to_owned();
            (source, directory)
        } else {
            let directory = module_dir.join(name);
            let flat = directory.with_extension("rs");
            let source = if flat.is_file() {
                flat
            } else {
                directory.join("mod.rs")
            };
            (source, directory)
        };
        // A platform-specific module can be absent in this source pack.
        // Libtest supplies the authoritative list of cases compiled here.
        if source.is_file() {
            read_module(
                &source.canonicalize()?,
                &directory,
                &prefix,
                test_only,
                modules,
            )?;
        }
    }
    Ok(())
}

fn owner<'a>(modules: &'a Modules, mut name: &str) -> Option<&'a Module> {
    while let Some((module, _)) = name.rsplit_once("::") {
        if let Some(entry) = modules.get(&name[..module.len() + 2]) {
            return Some(entry);
        }
        name = module;
    }
    modules.get("")
}

fn test_path(path: &Path) -> bool {
    path.components().any(|part| part.as_os_str() == "tests")
}

fn changed_files(tree: &Path, paths: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut files = BTreeSet::new();
    for entry in fs::read(paths)?.split(|&byte| byte == 0) {
        let path = Path::new(OsStr::from_bytes(entry));
        if path.starts_with("crates")
            && path.extension().is_some_and(|ext| ext == "rs")
            && tree.join(path).is_file()
        {
            files.insert(tree.join(path).canonicalize()?);
        }
    }
    Ok(files)
}

fn inventory(tree: &Path, pack: &Pack, files: &BTreeSet<PathBuf>) -> Result<Vec<Modules>> {
    pack.programs
        .iter()
        .map(|program| {
            let mut modules = Modules::new();
            let krate = tree.join(&program.crate_dir);
            if !files.iter().any(|file| file.starts_with(&krate)) {
                return Ok(modules);
            }
            let source = if program.kind == "test" {
                program.label.as_str()
            } else if program.kind == "lib"
                || (program.kind == "bin"
                    && !pack
                        .programs
                        .iter()
                        .any(|other| other.kind == "lib" && other.crate_dir == program.crate_dir))
            {
                program
                    .label
                    .strip_prefix("unittests ")
                    .ok_or("missing unit-test root")?
            } else {
                return Ok(modules);
            };
            let source = krate.join(source);
            let directory = source.parent().ok_or("harness has no source directory")?;
            read_module(&source, directory, "", false, &mut modules)?;
            Ok(modules)
        })
        .collect()
}

fn command(tree: &Path, program: &Program) -> Command {
    let mut command = Command::new(tree.join(&program.path));
    command
        .current_dir(tree.join(&program.crate_dir))
        .arg("--color=never");
    command
}

fn list(
    tree: &Path,
    program: &Program,
    ignored: bool,
    deadline: Instant,
) -> Result<Option<BTreeSet<String>>> {
    let mut command = command(tree, program);
    command.args(["--list", "--format=terse"]);
    if ignored {
        command.arg("--ignored");
    }
    let mut log = Report::capture(&mut command)?;
    let Some(status) = children::wait_until(children::spawn(&mut command)?, deadline)? else {
        return Ok(None);
    };
    log.rewind()?;
    if !status.success() {
        io::copy(&mut log, &mut io::stderr().lock())?;
        return Err(format!("could not list {}: {status}", program.label).into());
    }
    let mut tests = BTreeSet::new();
    for line in BufReader::new(log).lines() {
        if let Some(name) = line?.strip_suffix(": test") {
            tests.insert(name.to_owned());
        }
    }
    Ok(Some(tests))
}

fn select(
    tree: &Path,
    programs: &[(&Program, Modules)],
    files: &BTreeSet<PathBuf>,
    deadline: Instant,
) -> Result<Vec<(usize, String)>> {
    let mut selected = Vec::new();
    for (index, (program, modules)) in programs.iter().enumerate() {
        let lists = || -> Result<_> {
            let Some(tests) = list(tree, program, false, deadline)? else {
                return Ok(None);
            };
            Ok(list(tree, program, true, deadline)?.map(|ignored| (tests, ignored)))
        };
        let Some((tests, ignored)) = lists()? else {
            for (program, modules) in &programs[index..] {
                for (prefix, module) in modules {
                    if files.contains(&module.file) {
                        println!(
                            "Deferred: {} {prefix} (test names unavailable)",
                            program.label
                        );
                    }
                }
            }
            break;
        };
        for name in tests.difference(&ignored) {
            if owner(modules, name).is_some_and(|module| files.contains(&module.file)) {
                selected.push((index, name.clone()));
            }
        }
    }
    Ok(selected)
}

fn run_selected(
    tree: &Path,
    programs: &[(&Program, Modules)],
    files: &BTreeSet<PathBuf>,
) -> Result<u8> {
    children::watch()?;
    let start = Instant::now();
    let deadline = start + LIMIT;
    let selected = select(tree, programs, files, deadline)?;
    let mut failed = false;
    let mut expired = false;
    for (index, name) in selected {
        let program = programs[index].0;
        if expired || Instant::now() >= deadline {
            println!("Deferred: {} {name}", program.label);
            continue;
        }
        let mut command = command(tree, program);
        command.args(["--exact", "--", &name]);
        let mut log = Report::capture(&mut command)?;
        let status = children::wait_until(children::spawn(&mut command)?, deadline)?;
        println!("     Running {} ({name})", program.label);
        log.rewind()?;
        io::copy(&mut log, &mut io::stdout().lock())?;
        if let Some(status) = status {
            if !status.success() {
                failed = true;
                println!("error: {} {name} failed ({status})", program.label);
            }
        } else {
            expired = true;
            println!(
                "Deferred: {} {name} (interrupted at time limit)",
                program.label
            );
        }
    }
    println!(
        "Changed Rust tests took {:.2?} after relocation",
        start.elapsed()
    );
    Ok(u8::from(failed))
}

/// Run only non-ignored cases owned by the changed Rust test sources.
pub(super) fn run(root: &Path, pack: &Pack) -> Result<u8> {
    let tree = root.join("tree").canonicalize()?;
    let paths = tree.join(CHANGED_PATHS);
    if !paths.is_file() {
        return Err("test pack has no changed-path list: build base unavailable".into());
    }
    let mut files = changed_files(&tree, &paths)?;
    if files.is_empty() {
        println!("No changed Rust files");
        return Ok(0);
    }
    let modules = inventory(&tree, pack, &files)?;
    // Shared helpers can be reached by several harnesses. A source also
    // needs a test module or an integration-test location to select cases.
    retain_test_files(&tree, &mut files, &modules);
    let programs: Vec<_> = pack
        .programs
        .iter()
        .zip(modules)
        .filter(|(_, modules)| modules.values().any(|module| files.contains(&module.file)))
        .collect();
    if programs.is_empty() {
        println!("No changed Rust test files");
        return Ok(0);
    }
    run_selected(&relocate(root, pack)?, &programs, &files)
}

fn retain_test_files(tree: &Path, files: &mut BTreeSet<PathBuf>, inventories: &[Modules]) {
    files.retain(|file| {
        let mut owners = inventories
            .iter()
            .filter(|modules| modules.values().any(|module| &module.file == file));
        owners.next().is_some_and(|modules| {
            (file.strip_prefix(tree).is_ok_and(test_path)
                || modules.values().any(|m| &m.file == file && m.test_only))
                && owners.next().is_none()
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integration_modules_use_the_declared_name_and_file() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let tree = temp.path().canonicalize()?;
        let tests = tree.join("tests");
        fs::create_dir_all(tests.join("suite"))?;
        let root = tests.join("suite.rs");
        let cases = tests.join("suite/cases.rs");
        let helper = tests.join("suite/helper.rs");
        fs::write(
            &root,
            r#"
                #[path = "suite/cases.rs"]
                mod named;
                #[path = "suite/helper.rs"]
                mod shared;
            "#,
        )?;
        fs::write(&cases, "#[test] fn works() {}")?;
        fs::write(&helper, "#[test] fn helper_test() {}")?;
        let other = tests.join("other.rs");
        fs::write(&other, "#[path = \"suite/helper.rs\"] mod other_name;")?;
        let mut integration = Modules::new();
        let mut second = Modules::new();
        read_module(&root, &tests, "", false, &mut integration)?;
        read_module(&other, &tests, "", false, &mut second)?;
        assert_eq!(owner(&integration, "named::works").unwrap().file, cases);
        assert_eq!(
            owner(&integration, "shared::helper_test").unwrap().file,
            helper
        );
        let mut changed = BTreeSet::from([cases.clone(), helper]);
        retain_test_files(&tree, &mut changed, &[integration, second]);
        assert_eq!(changed, BTreeSet::from([cases]));
        Ok(())
    }

    #[test]
    fn unit_tests_follow_inline_and_external_module_ownership() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let tree = temp.path().canonicalize()?;
        let src = tree.join("src");
        fs::create_dir_all(src.join("ordinary/tests"))?;
        let root = src.join("lib.rs");
        let cases = src.join("ordinary/tests/cases.rs");
        let production = src.join("production.rs");
        fs::write(
            &root,
            r#"
                mod production;
                mod ordinary {
                    #[cfg(test)]
                    mod tests {
                        #[test] fn inline() {}
                        mod cases;
                    }
                }
            "#,
        )?;
        fs::write(&cases, "#[test] fn external() {}")?;
        fs::write(&production, "fn ordinary() {}")?;
        let mut modules = Modules::new();
        read_module(&root, &src, "", false, &mut modules)?;
        let inline = owner(&modules, "ordinary::tests::inline").unwrap();
        assert!(inline.test_only);
        assert_eq!(inline.file, root);
        assert_eq!(
            owner(&modules, "ordinary::tests::cases::external")
                .unwrap()
                .file,
            cases
        );
        let mut changed = BTreeSet::from([root.clone(), cases.clone(), production]);
        retain_test_files(&tree, &mut changed, &[modules]);
        assert_eq!(changed, BTreeSet::from([root, cases]));
        Ok(())
    }
}
