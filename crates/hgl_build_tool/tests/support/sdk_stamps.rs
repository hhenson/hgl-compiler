//! Shared SDK stamp fixture decoder for the release audit and script tests.

/// The commit of hgraph's release before, which the tag never names.
pub(super) const OTHER_COMMIT: &str = "07ec1072b4e9cd2ba3a74f4ebf93c3c286e2d274";

/// Decodes `scripts/tests/sdk-stamps.txt` in file order. The broken field,
/// build type and name borrow from the fixture. The expanded stamp is owned.
pub(super) fn stamp_cases<'a>(
    text: &'a str,
    tag: &str,
    commit: &str,
) -> Vec<(&'a str, &'a str, &'a str, String)> {
    text.lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|line| {
            let parts: Vec<&str> = line.splitn(4, '|').map(str::trim).collect();
            let [broken, build, name, stamp] = parts[..] else {
                panic!("a stamp case is BROKEN | BUILD | NAME | STAMP: {line}");
            };
            let stamp = stamp
                .replace("{long}", &"x".repeat(100_000))
                .replace("{tag-dashed}", &tag.replace('.', "-"))
                .replace("{tag}", tag)
                .replace("{commit}", commit)
                .replace("{other}", OTHER_COMMIT)
                .replace("\\n", "\n")
                .replace("\\r", "\r")
                .replace("\\0", "\0");
            (broken, build, name, stamp)
        })
        .collect()
}
