//! The build of `recipe.toml` compiles nothing of the compiler before the step
//! `source-checks` has passed (#5594).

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
