//! The build of `recipe.toml` and the jobs of GitHub's CI compile nothing of the
//! compiler before these checks have passed (#5594).

use toml::Value;

/// The names of `step`'s array `key`; none where it has no such array.
fn names<'a>(step: &'a Value, key: &str) -> Vec<&'a str> {
    let values = step.get(key).and_then(Value::as_array);
    values
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

#[test]
fn compiler_work_waits_for_the_source_checks() {
    let text = std::fs::read_to_string(crate::workspace("recipe.toml")).expect("recipe.toml");
    let recipe: Value = toml::from_str(&text).expect("recipe.toml is TOML");
    let steps = recipe["step"].as_array().expect("the steps");
    let named = |step: &&Value| step["name"].as_str() == Some("source-checks");
    assert_eq!(steps.iter().filter(named).count(), 1, "one source-checks");
    let mut waiting = Vec::new();
    for step in steps {
        let name = step["name"].as_str().expect("a name");
        let run = step["run"].as_str().expect("a command");
        if name == "source-checks" {
            // A step whose need did not run does not run either.
            for filter in ["on", "paths", "platforms"] {
                assert!(step.get(filter).is_none(), "{name} has `{filter}`");
            }
            // A landing group only checks the format and runs clippy.
            let (before, _) = run.split_once("cargo ").expect("a Cargo command");
            assert!(before.contains("^Batch: merge #"), "{name} tests a group");
        } else if ["cargo clippy", "cargo test", "-p hgl_build_tool"]
            .iter()
            .any(|command| run.contains(command))
        {
            assert!(
                names(step, "needs").contains(&"step:source-checks"),
                "{name} does not wait for source-checks"
            );
            waiting.push(name);
        }
    }
    for name in ["clippy", "test-programs", "pr-test-programs"] {
        assert!(waiting.contains(&name), "{name} is not among {waiting:?}");
    }
}

#[test]
fn each_ci_job_that_builds_the_compiler_checks_the_sources_first() {
    let text = include_str!("../../../../.github/workflows/ci.yml");
    let (_, text) = text.split_once("\njobs:\n").expect("the jobs");
    // The commands of each job: its name is two spaces in, and its text further.
    let mut jobs: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
        match line.strip_prefix("  ").and_then(|l| l.strip_suffix(':')) {
            Some(name) if !name.starts_with(' ') => jobs.push((name, Vec::new())),
            _ => jobs.last_mut().expect("a job").1.push(line),
        }
    }
    let mut building = Vec::new();
    for (name, lines) in jobs {
        let first = lines.iter().find(|line| {
            [
                "cargo build",
                "cargo clippy",
                "cargo run",
                "cargo test",
                "test-workspace.sh",
                "check-hgraph-sdk.sh",
            ]
            .iter()
            .any(|command| line.contains(command))
        });
        if let Some(first) = first {
            assert_eq!(
                first.trim(),
                "- run: cargo test --locked -p hgl_source_checks",
                "the first build of the job {name}"
            );
            building.push(name);
        }
    }
    assert_eq!(building, ["lint", "test", "hgraph"]);
}
