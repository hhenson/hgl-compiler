//! Build selected native tests, then isolate each case to compare both streams (#5167).

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;
use hgl_parser::ast::{AstNode, ModuleDecl, TestDecl};
use serde::Deserialize;

use crate::{Result, packed::children};

/// Paths for building cases or replaying an existing build.
#[derive(clap::Args)]
pub(crate) struct Options {
    expectations: PathBuf,
    #[arg(required_unless_present = "no_build")]
    directories: Vec<PathBuf>,
    #[arg(long, required_unless_present = "no_build")]
    core_dir: Option<PathBuf>,
    #[arg(long, default_value = "hgl")]
    hgl: PathBuf,
    #[arg(long)]
    keep: Option<PathBuf>,
    #[arg(long, requires = "keep")]
    no_build: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Group {
    Line(String),
    Pair([String; 2]),
}

impl Group {
    fn lines(&self) -> &[String] {
        match self {
            Self::Line(s) => std::slice::from_ref(s),
            Self::Pair(lines) => lines,
        }
    }
}

#[derive(Deserialize)]
struct Streams(#[serde(deserialize_with = "crate::unique::read")] BTreeMap<String, Vec<Group>>);

#[derive(Deserialize)]
struct Cases(#[serde(deserialize_with = "crate::unique::read")] BTreeMap<String, Streams>);

fn load(bytes: &[u8]) -> Result<BTreeMap<String, Streams>> {
    let Cases(cases) = serde_json::from_slice(bytes)?;
    if cases.is_empty() {
        return Err("no output cases".into());
    }
    for (name, Streams(streams)) in &cases {
        let Some((module, test)) = name.split_once("::") else {
            return Err(format!("expected module::test, got {name}").into());
        };
        if module.is_empty()
            || module.contains('/')
            || test.is_empty()
            || test.contains("::")
            || streams.len() != 2
            || !streams.contains_key("stdout")
            || !streams.contains_key("stderr")
            || streams
                .values()
                .flatten()
                .flat_map(Group::lines)
                .any(|line| line.contains(['\r', '\n']))
        {
            return Err(format!("invalid output expectations for {name}").into());
        }
    }
    Ok(cases)
}

// Only a pair at the current byte offset can swap its lines.
fn expected(groups: &[Group], actual: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for group in groups {
        if let Group::Pair([a, b]) = group {
            let reversed = format!("{b}\n{a}\n");
            if actual
                .get(bytes.len()..)
                .is_some_and(|rest| rest.starts_with(reversed.as_bytes()))
            {
                bytes.extend_from_slice(reversed.as_bytes());
                continue;
            }
        }
        for line in group.lines() {
            bytes.extend_from_slice(line.as_bytes());
            bytes.push(b'\n');
        }
    }
    bytes
}

// UNIT-1, TST-1: select the parts declaring the requested tests, even when
// several files have the same module name. Other parts need not link.
fn sources(dirs: &[PathBuf], cases: &BTreeMap<String, Streams>) -> Result<Vec<PathBuf>> {
    let mut inputs = Vec::new();
    for dir in dirs {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|s| s == "hgl") {
                inputs.push(SourcePath::given(path));
            }
        }
    }
    let parsed = parse_program_as_written(&inputs, Default::default(), false)
        .map_err(|_| "cannot parse test sources")?;
    let mut selected = Vec::new();
    for file in parsed.files.iter().filter(|f| !f.compiler_supplied) {
        let path = parsed.sources.file(file.file).name();
        let module = file
            .root
            .first_child()
            .and_then(ModuleDecl::cast)
            .and_then(|m| m.path())
            .filter(|p| p.is_complete())
            .ok_or_else(|| format!("{path}: missing module"))?
            .dotted();
        if file
            .root
            .descendants()
            .filter_map(TestDecl::cast)
            .filter_map(|t| t.name())
            .any(|name| cases.contains_key(&format!("{module}::{}", name.text())))
        {
            selected.push(PathBuf::from(path));
        }
    }
    selected.sort();
    Ok(selected)
}

fn run_case(keep: &Path, name: &str, streams: &Streams) -> Result<()> {
    let module = name.split_once("::").unwrap().0;
    // UNIT-1, UNIT-2. Use the same case-preserving encoding as the emitter.
    let binary = keep.join("bin").join(hgl_hgraph::test_stem(module));
    let scratch = tempfile::tempdir()?;
    let results = scratch.path().join("results");
    // Files let both streams drain independently even when the child times out.
    let mut cmd = Command::new(&binary);
    cmd.arg(&results)
        .arg(name)
        .stdin(Stdio::null())
        .stdout(File::create(scratch.path().join("stdout"))?)
        .stderr(File::create(scratch.path().join("stderr"))?);
    let start = Instant::now();
    let child = children::spawn(&mut cmd).map_err(|e| format!("{}: {e}", binary.display()))?;
    let status = children::wait_until(child, || start.elapsed() >= Duration::from_secs(120))?
        .ok_or("did not end within 120s")?;
    let record = fs::read_to_string(results)?;
    if !status.success() || !record.lines().eq(["start 0", "passed 0"]) {
        return Err(format!("{status}, did not pass: {record:?}").into());
    }
    for (stream, groups) in &streams.0 {
        let actual = fs::read(scratch.path().join(stream))?;
        let wanted = expected(groups, &actual);
        if wanted != actual {
            return Err(format!(
                "{stream}: expected {}, got {}",
                wanted.escape_ascii(),
                actual.escape_ascii()
            )
            .into());
        }
    }
    Ok(())
}

impl Options {
    /// Distinguish invalid inputs (2) from failed builds and cases (1).
    pub(crate) fn check(self) -> Result<u8> {
        let cases = match fs::read(&self.expectations)
            .map_err(Into::into)
            .and_then(|b| load(&b))
        {
            Ok(cases) => cases,
            Err(e) => {
                eprintln!("{}: {e}", self.expectations.display());
                return Ok(2);
            }
        };
        children::watch()?;
        let temporary = tempfile::tempdir()?;
        let keep = self.keep.as_deref().unwrap_or(temporary.path());
        if !self.no_build {
            let mut cmd = Command::new(self.hgl);
            cmd.arg("test")
                .arg(self.core_dir.unwrap())
                .args(sources(&self.directories, &cases)?)
                .args(["--target", "hgraph", "--keep"])
                .arg(keep);
            for name in cases.keys() {
                cmd.arg("--test").arg(name);
            }
            let status = children::wait(children::spawn(&mut cmd)?)?;
            if !status.success() {
                eprintln!("hgl test exited with {status}");
                return Ok(1);
            }
        }
        let mut failed = 0;
        for (name, streams) in &cases {
            match run_case(keep, name, streams) {
                Ok(()) => println!("passed   {name}"),
                Err(e) => {
                    println!("FAILED   {name}\n    {e}");
                    failed += 1;
                }
            }
        }
        println!(
            "run output cases: {} passed, {failed} failed",
            cases.len() - failed
        );
        Ok(u8::from(failed != 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expectations_reject_duplicates_and_non_lines() {
        for bad in [
            r#"{}"#,
            r#"{"m::x":{"stdout":[],"stderr":[]},"m::x":{"stdout":[],"stderr":[]}}"#,
            r#"{"m::x":{"stdout":[],"stderr":[],"stdout":[]}}"#,
            r#"{"m::x":{"stdout":[]}}"#,
            r#"{"m::x":{"stdout":["a\nb"],"stderr":[]}}"#,
            r#"{"m::x":{"stdout":[["a"]],"stderr":[]}}"#,
            r#"{"m::x":{"stdout":[],"stderr":[],"other":[]}}"#,
            r#"{"m":{"stdout":[],"stderr":[]}}"#,
        ] {
            assert!(load(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    // UNIT-1, UNIT-2. The two modules must replay different executables.
    #[test]
    fn replay_case_distinct_modules() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;

        let fixtures = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../hgl_hgraph/tests/fixtures/module-stems/case")
            .canonicalize()?;
        let keep = tempfile::tempdir()?;
        for (case, file, stem) in [
            (
                "tm.Pricing.App::upper_price",
                "upper.hgl",
                "test-tm-+pricing-+app",
            ),
            (
                "tm.pricing.app::lower_price",
                "lower.hgl",
                "test-tm-pricing-app",
            ),
        ] {
            let json = serde_json::json!({(case): {"stdout": [case], "stderr": []}});
            let cases = load(&serde_json::to_vec(&json)?)?;
            assert_eq!(
                sources(std::slice::from_ref(&fixtures), &cases)?,
                [fixtures.join(file)]
            );
            let script =
                format!("#!/bin/sh\necho '{case}'\nprintf 'start 0\\npassed 0\\n' > \"$1\"\n");
            crate::executable::publish_executable(
                &keep.path().join("bin").join(stem),
                script.as_bytes(),
                fs::Permissions::from_mode(0o755),
            );
            run_case(keep.path(), case, &cases[case])?;
        }
        Ok(())
    }

    // UNIT-1, TST-1. A name in a comment or another named part is no match.
    #[test]
    fn select_only_owning_parts() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let selected = dir.path().join("one.hgl");
        fs::write(&selected, "module m part one\ntest x { assert true }\n")?;
        fs::write(
            dir.path().join("two.hgl"),
            "module m part two\n# test x {}\ntest y { assert true }\n",
        )?;
        let cases = load(br#"{"m::x":{"stdout":[],"stderr":[]}}"#)?;
        assert_eq!(sources(&[dir.path().to_owned()], &cases)?, [selected]);
        Ok(())
    }
}
