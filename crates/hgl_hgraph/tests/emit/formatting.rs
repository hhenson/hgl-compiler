//! Temporal format field padding emission checks (FMT-4).

use super::emit;

/// FMT-4: temporal fields with a width pad through `::hglrt::format_text`
/// so wide characters between directives count as one character, not display
/// columns, and widthless alignment appends the formatted text directly.
#[test]
fn temporal_fields_pad_through_format_text() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "\n",
            "const fn right_time(t: time) -> str => format(\"{:>5%H時}\", t)\n",
            "const fn left_time(t: time) -> str => format(\"{:<5%H時}\", t)\n",
            "const fn centre_time(t: time) -> str => format(\"{:^6%H時}\", t)\n",
            "const fn wide_fill(t: time) -> str => format(\"{:日>5%H時}\", t)\n",
            "const fn widthless_time(t: time) -> str => format(\"{:>%H時}\", t)\n",
            "const fn plain_date(d: date) -> str => format(\"{:>12}\", d)\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .expect("the module's unit")
        .text;
    assert!(
        !unit.contains("::fmt::format_to("),
        "temporal padding should not call fmt::format_to:\n{unit}"
    );
    assert_eq!(
        unit.matches("::hglrt::format_text(").count(),
        5,
        "expected five padded temporal fields:\n{unit}"
    );
    for expected in [
        r#"::hglrt::TextPadding{::std::string_view{" ", 1}, 5, '>'}"#,
        r#"::hglrt::TextPadding{::std::string_view{" ", 1}, 5, '<'}"#,
        r#"::hglrt::TextPadding{::std::string_view{" ", 1}, 6, '^'}"#,
        r#"::hglrt::TextPadding{::std::string_view{"\346\227\245", 3}, 5, '>'}"#,
        r#"::hglrt::TextPadding{::std::string_view{" ", 1}, 12, '>'}"#,
    ] {
        assert!(unit.contains(expected), "missing {expected} in:\n{unit}");
    }
}
