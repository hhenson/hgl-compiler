//! Validate pack placement and derive the rule-to-case map from source (#5103).

mod cases;
mod rules;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::Result;
use cases::Case;
use rules::Rules;

const ACCEPTED: &str = "language_accepted";
const REJECTED: &str = "language_rejected";
const RUNTIME: &str = "runtime";
const REALTIME: &str = "runtime_realtime";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    sources: Vec<PathBuf>,
    chapters: Vec<PathBuf>,
    revision_root: PathBuf,
    former_map: PathBuf,
    programs: PathBuf,
    suites: BTreeMap<String, Suite>,
}

#[derive(Deserialize)]
struct Suite {
    directory: PathBuf,
    modules: Vec<String>,
}

#[derive(Default)]
struct Programs {
    modules: BTreeMap<String, PathBuf>,
    rejected: BTreeMap<PathBuf, bool>,
}

impl Layout {
    fn placement(
        &self,
        path: &Path,
        module: &str,
        programs: &mut Programs,
        rejection: bool,
    ) -> Result<(&str, bool)> {
        let fixed = self
            .suites
            .iter()
            .find(|(_, s)| s.modules.iter().any(|m| m == module));
        for kind in [ACCEPTED, REJECTED] {
            let base = self.suites[kind].directory.join(&self.programs);
            let Ok(rest) = path.strip_prefix(&base) else {
                continue;
            };
            if rest.components().count() < 2 || fixed.is_some() {
                return Err(format!(
                    "invalid program path or fixed module {module} in {}",
                    path.display()
                )
                .into());
            }
            let program = base.join(rest.components().next().unwrap());
            if let Some(other) = programs.modules.insert(module.into(), program.clone())
                && other != program
            {
                return Err(format!("{module} already belongs to {}", other.display()).into());
            }
            if kind == REJECTED {
                *programs.rejected.entry(program).or_default() |= rejection;
            }
            return Ok((kind, true));
        }
        let (suite, spec) =
            fixed.ok_or_else(|| format!("{}: unknown module {module}", path.display()))?;
        if path.parent() != Some(spec.directory.as_path()) {
            return Err(format!("{module} requires directory {}", spec.directory.display()).into());
        }
        Ok((suite, false))
    }

    fn cases(&self, root: &Path) -> Result<Vec<Case>> {
        let inputs: Vec<_> = self
            .sources
            .iter()
            .map(|path| SourcePath::given(root.join(path)))
            .collect();
        let parsed = parse_program_as_written(&inputs, Default::default(), false)
            .map_err(|_| "cannot read source roots")?;
        let mut owners: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for owner in
            hgl_runner::rejection_sources(&parsed.sources, &parsed.files, &parsed.diagnostics)
                .map_err(|problems| format!("invalid rejection annotations: {problems:?}"))?
        {
            owners.entry(owner.file).or_default().push(owner);
        }
        let mut programs = Programs::default();
        let mut cases = Vec::new();
        for file in parsed.files.iter().filter(|f| !f.compiler_supplied) {
            let source = parsed.sources.file(file.file);
            let path = Path::new(source.name()).strip_prefix(root)?;
            let module =
                cases::module(&file.root).map_err(|e| format!("{}: {e}", path.display()))?;
            let rejected = owners.remove(&file.file).unwrap_or_default();
            let (suite, program) =
                self.placement(path, &module, &mut programs, !rejected.is_empty())?;
            cases.extend(
                cases::read(&file.root, source, &module, suite, program, &rejected)
                    .map_err(|e| format!("{}: {e}", path.display()))?,
            );
        }
        for (program, rejected) in programs.rejected {
            if !rejected {
                return Err(format!("{}: no rejection owner", program.display()).into());
            }
        }
        Ok(cases)
    }
}

fn revision(dir: &Path) -> Result<String> {
    let git = |arg| {
        crate::text(
            Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(["rev-parse", arg]),
        )
    };
    let top = git("--show-toplevel")?;
    let head = git("HEAD")?;
    if !dir.join(".git").exists()
        || Path::new(top.trim()).canonicalize()? != dir.canonicalize()?
        || head.trim().len() != 40
        || !head.trim().bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(format!("cannot verify revision of {}", dir.display()).into());
    }
    Ok(head.trim().into())
}

fn generate(
    mut cases: Vec<Case>,
    mut rules: Rules,
    suites: Vec<String>,
    revision: &str,
) -> Result<Value> {
    let mut counts: BTreeMap<_, usize> = suites.into_iter().map(|s| (s, 0)).collect();
    let mut names = BTreeSet::new();
    let mut allowances = Vec::new();
    cases.sort_by(|a, b| a.name.cmp(&b.name));
    for case in &cases {
        // TST-2: a rejected duplicate may repeat a surviving test's name.
        if !names.insert((&case.suite, &case.name)) {
            return Err(format!("duplicate case {} in {}", case.name, case.suite).into());
        }
        *counts.get_mut(&case.suite).unwrap() += 1;
        if case.value_only {
            allowances.push(case.name.clone());
        }
        for id in case.rules.iter().collect::<BTreeSet<_>>() {
            let rule = rules
                .entries
                .get_mut(id)
                .ok_or_else(|| format!("{}: unknown rule {id}", case.name))?;
            if case.agreed && rule.status == "proposed" {
                return Err(format!("{}: agreed case names proposed rule {id}", case.name).into());
            }
            rule.cases
                .get_mut(&case.suite)
                .unwrap()
                .push(case.name.clone());
        }
    }
    let unnamed: Vec<_> = rules
        .order
        .iter()
        .filter(|id| rules.entries[*id].cases.values().all(Vec::is_empty))
        .collect();
    Ok(json!({
        "generated_by": "hgl_build_tool check-conformance",
        "language_spec_revision": revision,
        "suite_counts": counts,
        "cases_with_more_than_three_rules": cases.iter().filter(|c| c.rules.len() > 3).count(),
        "rules_named_nowhere": unnamed,
        "runtime_tests_without_eval_or_run": allowances,
        "rules": rules.entries,
    }))
}

fn resolved(path: &Path) -> Result<PathBuf> {
    if path.exists() {
        return Ok(path.canonicalize()?);
    }
    let path = std::path::absolute(path)?;
    Ok(path
        .parent()
        .ok_or("missing parent")?
        .canonicalize()?
        .join(path.file_name().ok_or("missing filename")?))
}

/// Read all inputs before writing anything. Validation alone leaves the checkout unchanged.
pub(crate) fn check(
    root: &Path,
    layout: &Path,
    map: Option<&Path>,
    check_map: Option<&Path>,
) -> Result<u8> {
    let root = root.canonicalize()?;
    let layout: Layout = toml::from_str(&fs::read_to_string(layout)?)?;
    let suites: Vec<_> = layout.suites.keys().cloned().collect();
    if [ACCEPTED, REJECTED, RUNTIME, REALTIME]
        .iter()
        .any(|s| !layout.suites.contains_key(*s))
        || layout.chapters.is_empty()
        || layout.sources.is_empty()
    {
        return Err("missing suites, chapters or source roots".into());
    }
    let former = root.join(&layout.former_map);
    let destination = map
        .filter(|p| *p != Path::new("-"))
        .map(resolved)
        .transpose()?;
    if former.exists() || destination.as_ref() == Some(&resolved(&former)?) {
        return Err(format!("{} must remain absent", former.display()).into());
    }
    let revision = match revision(&root.join(&layout.revision_root)) {
        Ok(head) => head,
        Err(error) => {
            eprintln!("{error}");
            return Ok(2);
        }
    };
    let rules = Rules::read(&root, &layout.chapters, &suites)?;
    let document = generate(layout.cases(&root)?, rules, suites, &revision)?;
    if let Some(path) = check_map {
        let existing: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
        if existing != document {
            return Err(format!("stale rule map: {}", path.display()).into());
        }
    }
    if let Some(path) = map {
        let text = serde_json::to_string_pretty(&document)? + "\n";
        if path == Path::new("-") {
            print!("{text}");
            return Ok(0);
        }
        if let Err(error) = fs::write(path, text) {
            eprintln!("cannot write {}: {error}", path.display());
            return Ok(2);
        }
    }
    println!(
        "cases by suite {}\nrules {} ({} named nowhere)",
        document["suite_counts"],
        document["rules"].as_object().unwrap().len(),
        document["rules_named_nowhere"].as_array().unwrap().len()
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_rejection_owners_and_checks_pack_and_rule_status() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let layout: Layout = toml::from_str(
            r#"
            chapters = ["chapters"]
            revision_root = "."
            sources = ["cases"]
            programs = "programs"
            former_map = "old.json"
            [suites]
            language_accepted = { directory = "cases/yes", modules = ["yes"] }
            language_rejected = { directory = "cases/no", modules = ["no"] }
            runtime = { directory = "cases/live", modules = ["live"] }
            runtime_realtime = { directory = "cases/clock", modules = ["clock"] }
        "#,
        )?;
        let suites: Vec<_> = layout.suites.keys().cloned().collect();
        fs::create_dir(root.join("chapters"))?;
        fs::write(
            root.join("chapters/rules.md"),
            "ABC-2 through ABC-3 are reviewed.\n- **ABC-1.** Text. Proposed: More.\n- **ABC-2.** Text.\n- **ABC-3.** Proposed: Next.\n",
        )?;
        let program = root.join("cases/no/programs/sample");
        fs::create_dir_all(&program)?;
        // TST-18: the module annotation makes the entire file one case.
        let file = program.join("part.hgl");
        let text = "# Rules:\n# ABC-1, ABC-1\n# Status:\n# agreed\n# expect-error(module, \"module.duplicate_part\")\nmodule sample part one\ntest inside { assert true }\n";
        fs::write(&file, text)?;
        let read = || {
            let rules = Rules::read(root, &layout.chapters, &suites)?;
            generate(layout.cases(root)?, rules, suites.clone(), "revision")
        };
        let map = read()?;
        assert_eq!(
            map["rules"]["ABC-1"]["cases"][REJECTED],
            json!(["sample::module@6"])
        );
        assert_eq!(map["suite_counts"][ACCEPTED], 0);
        assert_eq!(map["rules"]["ABC-2"]["status"], "reviewed");
        assert_eq!(map["rules_named_nowhere"], json!(["ABC-2", "ABC-3"]));
        fs::write(&file, text.replace("ABC-1", "ABC-3"))?;
        assert!(read().unwrap_err().to_string().contains("proposed rule"));
        fs::write(&file, text.replace("module sample", "module yes"))?;
        assert!(read().unwrap_err().to_string().contains("fixed module"));
        Ok(())
    }
}
