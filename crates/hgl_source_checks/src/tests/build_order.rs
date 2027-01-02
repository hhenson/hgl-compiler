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
    let source = steps
        .iter()
        .filter(|step| step["name"].as_str() == Some("source-checks"))
        .collect::<Vec<_>>();
    assert_eq!(source.len(), 1, "one source-checks");
    let source = source[0];
    // A step whose need did not run does not run either, so source-checks has no
    // path or platform filter. During the 2 January 2027 pause `on` keeps it off
    // single changes and landing groups; remove `on` afterwards.
    for filter in ["paths", "platforms"] {
        assert!(source.get(filter).is_none(), "source-checks has `{filter}`");
    }
    let paused = source.get("on").is_some();
    if paused {
        let on = names(source, "on");
        for trigger in ["main", "nightly", "release", "workflow-dispatch"] {
            assert!(on.contains(&trigger), "source-checks omits `{trigger}`");
        }
        for trigger in ["pull-request", "train"] {
            assert!(!on.contains(&trigger), "source-checks runs on `{trigger}`");
        }
    }
    let run = source["run"].as_str().expect("a command");
    // A landing group only checks the format and runs clippy.
    let (before, _) = run.split_once("cargo ").expect("a Cargo command");
    assert!(
        before.contains("^Batch: merge #"),
        "source-checks tests a group"
    );

    let mut waiting = Vec::new();
    for step in steps {
        let name = step["name"].as_str().expect("a name");
        let run = step["run"].as_str().expect("a command");
        if name == "source-checks" {
            continue;
        }
        let needs_source = names(step, "needs").contains(&"step:source-checks");
        if name == "clippy" {
            if paused {
                // While source-checks has `on`, clippy must not wait on it or
                // pull requests and landing groups would skip clippy too.
                assert!(!needs_source, "clippy waits on paused source-checks");
            } else {
                assert!(needs_source, "clippy does not wait for source-checks");
                waiting.push(name);
            }
        } else if ["cargo clippy", "cargo test", "-p hgl_build_tool"]
            .iter()
            .any(|command| run.contains(command))
        {
            assert!(needs_source, "{name} does not wait for source-checks");
            waiting.push(name);
        }
    }
    for name in ["test-programs", "test-full-programs", "pr-test-programs"] {
        assert!(waiting.contains(&name), "{name} is not among {waiting:?}");
    }
    if !paused {
        assert!(
            waiting.contains(&"clippy"),
            "clippy is not among {waiting:?}"
        );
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
