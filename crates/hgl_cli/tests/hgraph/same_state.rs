//! GEN-5, RUN-1. Run an application using two stateful operator candidates on hgraph.

use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// An application whose graph uses both candidates.
const APPLICATION: &str = r#"application probe.both_app

use probe.stateful::{both}

eval both()
"#;

/// The module the application runs.
const MODULE: &str = r#"module probe.stateful

operator counted<T>(v: T) -> i64
impl fn counted(v: i64) -> i64 {
    state n: i64 = 0
    when { n += 1
        return n }
}
impl fn counted(v: str) -> i64 {
    state n: i64 = 0
    when { n += 10
        return n }
}
fn numbers() -> i64 {
    yield 1us: 1
    yield 1us: 2
}
fn words() -> str {
    yield 1us: "a"
    yield 1us: "b"
}
export fn both() -> i64 => counted(numbers()) + counted(words())
"#;

/// GEN-5, RUN-1: an application whose graph uses both candidates runs.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_of_two_stateful_candidates_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("same-state-application");
    write(&root, "stateful.hgl", MODULE);
    write(&root, "both_app.hgl", APPLICATION);
    let output = hgl_in(&["run", &argument(&root), "--target", "hgraph"], &[], &[]);
    assert_eq!(
        (text(&output.stdout), output.status.code()),
        (
            "1970-01-01T00:00:00.000002Z  11\n\
             1970-01-01T00:00:00.000003Z  22\n\
             ran probe.both_app on hgraph: 2 publications\n"
                .to_string(),
            Some(0)
        ),
        "{}",
        text(&output.stderr)
    );
}
