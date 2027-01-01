//! Account for every case reported by the C++ core conformance runs (TST-14, TST-15).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

use hgl_driver::case_outcome::Status;
use hgl_driver::case_results::{CaseResult, Cause};
use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;
use hgl_runner::{CaseKind, CaseSite, Place};
use serde::Deserialize;

use crate::Result;
use crate::core_target::CoreTarget;

/// TST-14: run each suite root alone, without selecting the real-time tier.
struct Suite {
    pack: &'static str,
    module: &'static str,
    required: CaseKind,
}

const SUITES: [Suite; 4] = [
    Suite {
        pack: "language",
        module: "conformance.language.rejected",
        required: CaseKind::Rejection,
    },
    Suite {
        pack: "language",
        module: "conformance.language.accepted",
        required: CaseKind::Executable,
    },
    Suite {
        pack: "runtime",
        module: "conformance.runtime",
        required: CaseKind::Executable,
    },
    Suite {
        pack: "core_conformance",
        module: "core_conformance",
        required: CaseKind::Executable,
    },
];

/// Each Core root can be checked independently in a packed step.
pub(crate) fn modules() -> impl Iterator<Item = &'static str> {
    SUITES.iter().map(|suite| suite.module)
}

#[derive(Deserialize)]
struct KnownGaps {
    #[serde(default)]
    rejections: BTreeMap<String, Vec<String>>,
    /// Executable cases whose written trace is not yet the one the pinned
    /// specification gives, under the issue that corrects them in core.
    #[serde(default)]
    differences: BTreeMap<String, Vec<String>>,
    #[serde(flatten)]
    executable: BTreeMap<String, Vec<String>>,
}

type Gaps<'a> = BTreeMap<&'a str, Cause>;

fn listed_cases(list: &KnownGaps) -> Result<Gaps<'_>> {
    let mut gaps = BTreeMap::new();
    let missing = list
        .rejections
        .values()
        .flatten()
        .map(|name| (name, Cause::Missing));
    let differences = list
        .differences
        .values()
        .flatten()
        .map(|name| (name, Cause::Difference));
    let unsupported = list.executable.iter().flat_map(|(form, names)| {
        names
            .iter()
            .map(move |name| (name, Cause::Unsupported(form.clone())))
    });
    for (name, cause) in missing.chain(differences).chain(unsupported) {
        let module = name.split_once("::").map(|(module, _)| module);
        if !SUITES.iter().any(|suite| Some(suite.module) == module)
            || gaps.insert(name.as_str(), cause).is_some()
        {
            return Err(
                format!("duplicate or unknown case in unsupported_cases.toml: {name}").into(),
            );
        }
    }
    Ok(gaps)
}

/// What a walk for sources finds.
#[derive(Default)]
pub(crate) struct Sources {
    pub(crate) files: Vec<SourcePath>,
    /// The directory of the walk, and each link to a directory that it
    /// followed: a new file in one of them with the name of a source is one.
    pub(crate) trees: Vec<PathBuf>,
    /// The links to nothing, by any name: one can lead to a directory later.
    pub(crate) dangling: Vec<PathBuf>,
}

/// Whether a file at `path` has the name of a source.
pub(crate) fn names_source(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "hgl")
}

/// Adds each source under `directory` by name, also behind a link, as the
/// runner's own walk does. `linked` has the links being followed, by target.
/// `check` is given each link that leads somewhere, before it is followed, and
/// its error ends the walk.
///
/// `WalkDir` can follow links itself. To find a loop it then opens each
/// directory, which macOS can refuse although the directory may be listed.
fn add_sources(
    directory: &Path,
    linked: &mut Vec<PathBuf>,
    found: &mut Sources,
    check: &mut dyn FnMut(&Path) -> Result<()>,
) -> Result<()> {
    found.trees.push(directory.to_path_buf());
    for entry in walkdir::WalkDir::new(directory).sort_by_file_name() {
        let entry = entry?;
        let mut kind = entry.file_type();
        // `WalkDir` enters its root also where that is a link.
        let link = entry.depth() > 0 && kind.is_symlink();
        let path = entry.into_path();
        if link {
            kind = match fs::metadata(&path) {
                Ok(target) => target.file_type(),
                // A link to nothing, such as an editor's lock, is no source.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    found.dangling.push(path);
                    continue;
                }
                Err(error) => return Err(format!("{}: {error}", path.display()).into()),
            };
            check(&path)?;
            if kind.is_dir() {
                let target = path.canonicalize()?;
                if linked.contains(&target) {
                    return Err(format!("{}: its link is a loop", path.display()).into());
                }
                linked.push(target);
                add_sources(&path, linked, found, check)?;
                linked.pop();
            }
        }
        if kind.is_file() && names_source(&path) {
            found.files.push(SourcePath::given(path));
        }
    }
    Ok(())
}

/// The sources under `directory`, as [`add_sources`] finds them.
pub(crate) fn sources(directory: &Path) -> Result<Sources> {
    checked_sources(directory, |_| Ok(()))
}

/// [`sources`], where `check` can refuse a link below `directory`, also one
/// behind another link. It is not asked of a link to nothing.
pub(crate) fn checked_sources(
    directory: &Path,
    mut check: impl FnMut(&Path) -> Result<()>,
) -> Result<Sources> {
    let mut found = Sources::default();
    add_sources(directory, &mut Vec::new(), &mut found, &mut check)?;
    Ok(found)
}

/// TST-14, TST-15: what [`problems_in`] finds for the sources under `directory`.
pub(crate) fn inventory_problems(directory: &Path, cases: &[CaseResult]) -> Result<Vec<String>> {
    // UNIT-1, #2685: a file missed by the runner's directory walk must
    // still contribute its cases to the gate.
    problems_in(&sources(directory)?.files, cases)
}

/// TST-14, TST-15: account for every selected source location exactly once, and
/// for the name that the source gives the case there. A result under another
/// name, such as an earlier one, is none of the case that is written.
pub(crate) fn problems_in(files: &[SourcePath], cases: &[CaseResult]) -> Result<Vec<String>> {
    let parsed = parse_program_as_written(files, Default::default(), true)
        .map_err(|_| "cannot parse core suite")?;
    let mut inventory: HashMap<(CaseKind, Place), CaseSite> =
        hgl_runner::inventory(&parsed.sources, &parsed.files, &parsed.diagnostics, false)
            .into_iter()
            .map(|(kind, site)| ((kind, site.place.clone()), site))
            .collect();
    let mut problems = Vec::new();
    for case in cases {
        let site = &case.site;
        let Place { file, line, column } = &site.place;
        match inventory.remove(&(case.kind, site.place.clone())) {
            None => problems.push(format!(
                "unexpected or duplicate case at {file}:{line}:{column}"
            )),
            Some(written) if written != *site => problems.push(format!(
                "the case at {file}:{line}:{column} is {}::{}, and its result is of {}::{}",
                written.module, written.name, site.module, site.name
            )),
            Some(_) => {}
        }
    }
    for (kind, at) in inventory.into_keys() {
        problems.push(format!(
            "missing {kind:?} case at {}:{}:{}",
            at.file, at.line, at.column
        ));
    }
    Ok(problems)
}

/// Runs `hgl test` on `directory` and gives its exit status and the rows that
/// it wrote to `json`, a file not there yet (TST-15). Its record goes to
/// `record` where that is given. What the results mean is for the caller.
pub(crate) fn run_tests(
    hgl: &Path,
    directory: &Path,
    target: &str,
    json: &Path,
    record: Option<&Path>,
) -> io::Result<(ExitStatus, io::Result<Vec<CaseResult>>)> {
    let mut command = Command::new(hgl);
    command
        .arg("test")
        .arg(directory)
        .args(["--target", target])
        .arg("--results-json")
        .arg(json);
    if let Some(record) = record {
        command.arg("--record").arg(record);
    }
    let status = command.status()?;
    let results =
        fs::read(json).and_then(|bytes| serde_json::from_slice(&bytes).map_err(io::Error::other));
    Ok((status, results))
}

/// The exit status of an `hgl test` that reports `cases` (TST-15).
pub(crate) fn exit_code(cases: &[CaseResult]) -> i32 {
    let has = |status| cases.iter().any(|case| case.outcome == status);
    if has(Status::Failed) {
        1
    } else if has(Status::NotRun) {
        2
    } else {
        0
    }
}

/// TST-14, TST-15: compare the selected source positions with the results,
/// including passed cases. Only the reviewed failure for each name is allowed.
fn verify(
    suite: &Suite,
    directory: &Path,
    cases: &[CaseResult],
    status: Option<i32>,
    gaps: &Gaps<'_>,
    found: &mut BTreeMap<String, String>,
    regenerate_list: bool,
) -> Result<Vec<String>> {
    let mut problems = inventory_problems(directory, cases)?;
    if !cases.iter().any(|case| case.kind == suite.required) {
        problems.push(format!("no {:?} case in {}", suite.required, suite.module));
    }
    // Only this suite can account for its listed failures, even if a
    // different root declares a case with the same qualified name.
    let prefix = format!("{}::", suite.module);
    let mut expected: BTreeMap<_, _> = gaps
        .iter()
        .filter_map(|(&name, cause)| {
            let replaced = regenerate_list && matches!(cause, Cause::Unsupported(_));
            (name.starts_with(&prefix) && !replaced).then_some((name, cause))
        })
        .collect();
    let mut names = HashSet::new();
    for case in cases {
        let site = &case.site;
        let file = &site.place.file;
        let relative = Path::new(file).strip_prefix(directory)?;
        let name = match case.kind {
            CaseKind::Executable => format!("{}::{}", site.module, site.name),
            CaseKind::Rejection => format!(
                "{}::{}::{}",
                suite.module,
                relative.to_string_lossy().replace('\\', "/"),
                site.name
            ),
        };
        // TST-17: a case that lost its marker also occurs in the inventory.
        if site.module == "conformance.runtime.realtime"
            || (suite.module == "conformance.runtime" && relative.starts_with("realtime"))
        {
            problems.push(format!("a real-time case is in the normal run: {name}"));
        }
        if case.kind == CaseKind::Executable && !names.insert(name.clone()) {
            problems.push(format!("duplicate executable: {name}"));
        }
        match (case.kind, case.outcome, &case.cause) {
            (_, Status::Passed, None) => continue,
            (CaseKind::Rejection, Status::Failed, Some(Cause::Missing))
            | (CaseKind::Executable, Status::Failed, Some(Cause::Difference)) => {}
            (CaseKind::Executable, Status::NotRun, Some(Cause::Unsupported(form)))
                if site.module == suite.module =>
            {
                found.insert(name.clone(), form.clone());
                if regenerate_list && !expected.contains_key(name.as_str()) {
                    continue;
                }
            }
            _ => {
                problems.push(format!("unexpected {:?}: {name}", case.outcome));
                continue;
            }
        }
        if expected.remove(name.as_str()) != case.cause.as_ref() {
            problems.push(format!("unexpected {:?}: {name}", case.cause));
        }
    }
    problems.extend(
        expected
            .keys()
            .map(|name| format!("listed case passed or is missing: {name}")),
    );
    let code = exit_code(cases);
    if status != Some(code) {
        problems.push(format!(
            "unexpected runner exit status {status:?}, expected {code}"
        ));
    }
    Ok(problems)
}

fn toml_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn write_list(path: &Path, text: &str, gaps: &BTreeMap<String, String>) -> Result<()> {
    let lines: Vec<_> = text.lines().collect();
    let header = lines
        .iter()
        .take_while(|line| line.starts_with('#'))
        .count();
    // The tables of failing cases are kept as they are, with their comments.
    let table = lines
        .iter()
        .position(|line| line.starts_with('['))
        .unwrap_or(lines.len());
    let above = lines[header..table]
        .iter()
        .rev()
        .take_while(|line| line.starts_with('#'))
        .count();

    let mut by_reason = BTreeMap::<_, Vec<_>>::new();
    for (name, reason) in gaps {
        by_reason.entry(reason).or_default().push(name);
    }
    let mut written: Vec<_> = lines[..header].iter().map(ToString::to_string).collect();
    written.push(String::new());
    for (reason, names) in by_reason {
        written.push(format!("{} = [", toml_string(reason)));
        written.extend(
            names
                .into_iter()
                .map(|name| format!("    {},", toml_string(name))),
        );
        written.push("]".into());
    }
    written.push(String::new());
    written.extend(lines[table - above..].iter().map(ToString::to_string));
    fs::write(path, written.join("\n") + "\n")?;
    Ok(())
}

/// The executable cases that `target` is not to run yet, by its list.
pub(crate) fn pending_cases(target: CoreTarget) -> Result<BTreeSet<String>> {
    parse_pending_cases(target, &fs::read_to_string(target.unsupported_cases())?)
}

fn parse_pending_cases(target: CoreTarget, text: &str) -> Result<BTreeSet<String>> {
    if target == CoreTarget::Hgraph {
        let list: KnownGaps = toml::from_str(text)?;
        // Core checks these tables against structured results. Records only
        // use the unsupported executable cases.
        return Ok(listed_cases(&list)?
            .into_iter()
            .filter(|(_, cause)| matches!(cause, Cause::Unsupported(_)))
            .map(|(name, _)| name.to_owned())
            .collect());
    }
    // A flat map rejects tables, including empty rejection and difference tables.
    let executable: BTreeMap<String, Vec<String>> = toml::from_str(text)?;
    let mut pending = BTreeSet::new();
    for name in executable.into_values().flatten() {
        if !name.split_once("::").is_some_and(|(module, case)| {
            !module.is_empty() && !case.is_empty() && !case.contains("::")
        }) {
            return Err(format!("expected module::case in unsupported_cases.toml: {name}").into());
        }
        if !pending.insert(name.clone()) {
            return Err(format!("duplicate case in unsupported_cases.toml: {name}").into());
        }
    }
    Ok(pending)
}

/// Run and check the pinned core suites on `target` without making core a
/// source root. Each suite's record is kept in `records` where that is given.
pub(crate) fn check(
    hgl: &Path,
    core: &Path,
    target: CoreTarget,
    regenerate_list: bool,
    records: Option<&Path>,
    only: Option<&str>,
) -> Result<bool> {
    check_with_list(
        hgl,
        core,
        target,
        regenerate_list,
        records,
        only,
        &target.unsupported_cases(),
    )
}

fn check_with_list(
    hgl: &Path,
    core: &Path,
    target: CoreTarget,
    regenerate_list: bool,
    records: Option<&Path>,
    only: Option<&str>,
    path: &Path,
) -> Result<bool> {
    if let Some(module) = only
        && (regenerate_list || !modules().any(|m| m == module))
    {
        return Err(format!("invalid single Core suite: {module}").into());
    }
    let hgl = hgl.canonicalize().or_else(|_| std::path::absolute(hgl))?;
    let list_text = fs::read_to_string(path)?;
    let list: KnownGaps = toml::from_str(&list_text)?;
    let gaps = listed_cases(&list)?;
    if let Some(records) = records {
        fs::create_dir_all(records)?;
    }
    let scratch = tempfile::tempdir()?;
    let mut problems = Vec::new();
    let mut found = BTreeMap::new();
    for suite in &SUITES {
        if only.is_some_and(|module| module != suite.module) {
            continue;
        }
        let root = suite.module.replace('.', "/");
        let directory = core.join("tests").join(&root);
        println!("Running the {} pack: {root}", suite.pack);
        io::stdout().flush()?;
        let json = scratch.path().join(format!("{}.json", suite.module));
        let record = records.map(|records| records.join(format!("{}.txt", suite.module)));
        let (status, report) =
            run_tests(&hgl, &directory, target.word(), &json, record.as_deref())?;
        match report {
            Ok(cases) => problems.extend(verify(
                suite,
                &directory,
                &cases,
                status.code(),
                &gaps,
                &mut found,
                regenerate_list,
            )?),
            Err(error) => {
                problems.push(format!(
                    "{}: cannot read test results ({status}): {error}",
                    suite.module
                ));
            }
        }
    }
    // Never replace the list with results from only part of the run.
    if regenerate_list && problems.is_empty() {
        write_list(path, &list_text, &found)?;
        println!("wrote {} cases to {}", found.len(), path.display());
        return Ok(true);
    }
    for problem in &problems {
        eprintln!("{problem}");
    }
    Ok(problems.is_empty())
}

#[cfg(test)]
mod tests;
