//! Assemble the field-loop fixtures for the CLI tests and the packed fixture check.

pub(super) fn without_annotations(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("# expect-error("))
        .collect::<Vec<_>>()
        .join("\n")
}

/// CTRL-12, CTRL-16, TYPE-18, FN-10, FN-17: insert the same annotated loop steps into a
/// fixed and a reflected callback. Only the receiver and its type vary.
pub(super) fn comparisons() -> String {
    let mut source =
        hgl_test_paths::fixture!("crates/hgl_cli/tests/hgraph/part_equality/comparisons.hgl")
            .to_owned();
    let single = hgl_test_paths::fixture!("crates/hgl_cli/tests/hgraph/part_equality/single.hgl");
    let mark = [
        single,
        hgl_test_paths::fixture!("crates/hgl_cli/tests/hgraph/part_equality/requirements.hgl"),
    ]
    .concat();
    let clean = without_annotations(single);
    for (name, ty, steps) in [
        (
            "both",
            "Pair<Grade, Mark>",
            hgl_test_paths::fixture!("crates/hgl_cli/tests/hgraph/part_equality/both.hgl"),
        ),
        ("mark", "Pair<Clear, Mark>", &mark),
        ("grade", "Pair<Grade, Clear>", single),
        // OPS-2: a repeated part is reported once per site (#1789).
        ("repeated", "Pair<Grade, Grade>", single),
        ("clean", "Pair<Clear, Clear>", &clean),
        (
            "pack",
            "Packed",
            hgl_test_paths::fixture!("crates/hgl_cli/tests/hgraph/part_equality/pack.hgl"),
        ),
    ] {
        let fixed = format!("fixed_{name}");
        source.push_str(&format!(
            "\nconst fn {fixed}(f: const fn({ty}) -> bool, x: {ty}) -> bool => f(x)\n"
        ));
        for (kind, receiver) in [("fixed", fixed.as_str()), ("reflected", "reflected")] {
            source.push_str(&format!(
                "export const fn {name}_{kind}(x: {ty}) -> bool => {receiver}(fn(p: {ty}) -> bool {{
    var hit = false
    for k, item in p {{
{steps}
    }}
    return hit
}}, x)\n"
            ));
        }
    }
    source
}
