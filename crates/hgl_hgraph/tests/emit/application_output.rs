//! The type an application's output is read as (RUN-1, CRUN-8, TST-16,
//! TYPE-16, TYPE-16a; hgl-compiler#1346). The SDK cases live in
//! `hgl_cli`'s `hgraph` tests.

use super::{Emitted, emit_with};

/// The entries of hgl-compiler#1346, and a test that evals each.
const ENTRIES: &str = concat!(
    "module probe.entries\n",
    "export struct Pair {\n",
    "    a: i64\n",
    "    b: i64\n",
    "}\n",
    "export fn pulse() -> i64 {\n",
    "    yield 1us: 4\n",
    "    yield 1us: 5\n",
    "}\n",
    "fn last_two(x: i64) -> rolling_window<i64, 2, 2> {\n",
    "    when { return x }\n",
    "}\n",
    "fn last_span(x: i64) -> rolling_window<i64, 3us, 0us> {\n",
    "    when { return x }\n",
    "}\n",
    "export fn counted() -> rolling_window<i64, 2, 2> => last_two(pulse())\n",
    "export fn timed() -> rolling_window<i64, 3us, 0us> => last_span(pulse())\n",
    "export fn plain() -> Pair {\n",
    "    yield 1us: Pair(a: 4, b: 5)\n",
    "}\n",
    "export fn wrapped() -> atomic<Pair> {\n",
    "    yield 1us: Pair(a: 4, b: 5)\n",
    "}\n",
    "fn latest_pair(x: i64) -> rolling_window<Pair, 2, 1> {\n",
    "    when { return Pair(a: x, b: x + 1) }\n",
    "}\n",
    "export fn paired() -> rolling_window<Pair, 2, 1> => latest_pair(pulse())\n",
    "fn collect(x: i64) -> rolling_window<i64, 2us, 0s> {\n",
    "    when { return x }\n",
    "}\n",
    "fn ticks() -> dict<i64, i64> {\n",
    "    yield 1us: {1: 7}\n",
    "}\n",
    "export fn keyed() -> dict<i64, rolling_window<i64, 2us, 0s>> => map(collect, ticks())\n",
    "test same_entries {\n",
    "    assert eval pulse() == [_, 4, 5]\n",
    "    assert eval counted() == [_, 4, 5]\n",
    "    assert eval timed() == [_, 4, 5]\n",
    "    assert eval plain() == [_, Pair(a: 4, b: 5)]\n",
    "    assert eval wrapped() == [_, Pair(a: 4, b: 5)]\n",
    "    assert eval paired() == [_, Pair(a: 4, b: 5), Pair(a: 5, b: 6)]\n",
    "    assert eval keyed() == [\n",
    "        _,\n",
    "        delta<dict<i64, rolling_window<i64, 2us, 0s>>>(updated: {1: 7}),\n",
    "        _, _,\n",
    "        delta<dict<i64, rolling_window<i64, 2us, 0s>>>(),\n",
    "    ]\n",
    "}\n",
);

/// Each entry and the template arguments its recording is read with.
const READS: [(&str, &str); 7] = [
    ("pulse", "::hgraph::Int"),
    ("counted", "::hgraph::Int"),
    ("timed", "::hgraph::Int"),
    ("plain", PAIR),
    (
        "wrapped",
        "::hglrt::atomic_trace<::hgl::probe_hgl::entries_hgl::m_::Pair_hgl>",
    ),
    (
        "paired",
        "::hglrt::atomic_trace<::hgl::probe_hgl::entries_hgl::m_::Pair_hgl>",
    ),
    (
        "keyed",
        "::hglrt::dict<::hgraph::Int, ::hglrt::list<::hgraph::Int>>, \
         ::hglrt::dict_delta<::hgraph::Int, ::hglrt::list<::hgraph::Int>, ::hgraph::Int>",
    ),
];

/// The C++ type of `probe.entries::Pair`.
const PAIR: &str = "::hgl::probe_hgl::entries_hgl::m_::Pair_hgl";

/// The text of the generated file at `path`.
fn file<'e>(emitted: &'e Emitted, path: &str) -> &'e str {
    &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("no {path}"))
        .text
}

/// The template arguments of the first `call<...>(` in `text`.
fn arguments<'t>(text: &'t str, call: &str) -> &'t str {
    let start = text
        .find(&format!("{call}<"))
        .unwrap_or_else(|| panic!("no `{call}<` in {text}"))
        + call.len()
        + 1;
    let mut depth = 1;
    for (offset, character) in text[start..].char_indices() {
        match character {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth == 0 {
                    return &text[start..start + offset];
                }
            }
            _ => {}
        }
    }
    panic!("unclosed `{call}<` in {text}");
}

/// CRUN-8: "the value under that key once the run has stopped", core's
/// `record` of the result (TST-16), is read with the types test eval
/// reads it with (CEVAL-4): an atomic struct whole, a window by its
/// arrival (TYPE-16, TYPE-16a), and a dictionary of windows with core's
/// delta type (TYPE-11). The exact `store.key_type` check then holds.
#[test]
fn an_applications_output_is_read_as_test_eval_reads_it() {
    for word in ["eval", "run"] {
        for (entry, expected) in READS {
            let application = format!(
                "application probe.entries.{entry}_app\n\
                 use probe.entries::{{{entry}}}\n\
                 {word} {entry}()\n"
            );
            let emitted = emit_with(
                &[
                    ("probe.entries.hgl", ENTRIES),
                    (&format!("probe.entries.{entry}_app.hgl"), &application),
                ],
                &hgl_hgraph::runtime::provides,
            );
            assert_eq!(emitted.reported, Vec::<String>::new(), "{word} {entry}");
            let app = &emitted.output.applications[0];
            assert!(app.blocked.is_none(), "{word} {entry}: {:?}", app.blocked);
            let read = arguments(
                file(
                    &emitted,
                    &format!("modules/mod-probe-entries-{entry}_app.cpp"),
                ),
                "::hglrt::application::run",
            )
            .to_string();
            let evaluated: Vec<&str> = emitted
                .output
                .files
                .iter()
                .flat_map(|file| {
                    file.text
                        .match_indices("testing::evaluate<")
                        .map(|(index, _)| arguments(&file.text[index..], "testing::evaluate"))
                })
                .collect();
            assert!(
                evaluated.contains(&read.as_str()),
                "{word} {entry}: {read} among {evaluated:?}"
            );
            assert_eq!(read, expected, "{word} {entry}");
        }
    }
}
