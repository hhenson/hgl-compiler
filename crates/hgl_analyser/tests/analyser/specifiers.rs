//! FMT-4: the analyser admits a specifier exactly where `hgl_value_rules`,
//! which writes the value on the Rust target, reads one.

use hgl_analyser::Scalar;
use hgl_analyser::formatting::{ChronoPart, chrono_specifier, scalar_specifier};
use hgl_value_rules::format::{Of, Spec};
use hgl_value_rules::pattern::{self, Part, Pattern};

/// Every specifier of up to one choice for each part, in order and with the
/// parts that no type admits together, is judged the same by both. Beside a
/// width or a precision `?` is left out: the specification is open there
/// (hgl_core#150), so the crate reads none.
#[test]
fn the_analyser_and_the_value_rules_admit_the_same_specifiers() {
    const PARTS: [&[&str]; 7] = [
        &["", "<", "*^", "日>", "<<"],
        &["", "+", "-", " "],
        &["", "#"],
        &["", "0", "00"],
        &["", "7", "2147483647", "2147483648"],
        &[
            "",
            ".",
            ".0",
            ".12",
            ".0000000001",
            ".00000000001",
            ".2147483648",
        ],
        &[
            "", "d", "x", "X", "o", "b", "B", "e", "E", "f", "F", "g", "G", "a", "A", "s", "?",
            "c", "L", "%", "dd",
        ],
    ];
    let mut specifiers = vec![String::new()];
    for choices in PARTS {
        specifiers = specifiers
            .iter()
            .flat_map(|before| choices.iter().map(move |part| format!("{before}{part}")))
            .collect();
    }
    let mut admitted = 0;
    for text in &specifiers {
        for (scalar, of) in [
            (Scalar::I64, Of::I64),
            (Scalar::F64, Of::F64),
            (Scalar::Bool, Of::Bool),
            (Scalar::Str, Of::Str),
        ] {
            if text.ends_with('?') && text != "?" {
                continue;
            }
            let read = Spec::read(text, of).is_some();
            assert_eq!(scalar_specifier(scalar, text), read, "`{text}` of {of:?}");
            admitted += u32::from(read);
        }
    }
    assert!(admitted > 1000, "only {admitted} were admitted");
}

/// The same for a date, a time, an instant and a duration, with each letter
/// after a `%` and two directives one after the other. Both split a specifier
/// into the same parts.
#[test]
fn the_analyser_and_the_value_rules_admit_the_same_directives() {
    let mut directives: Vec<String> = ('\0'..='\u{7f}')
        .map(|letter| format!("%{letter}"))
        .collect();
    directives.extend(
        [
            "", "%", "%日", "%[H]", "%[M]", "%[S]", "%[T]", "%[H", "%[]", "%[H]]", "%Ey", "x",
            "日", ".3",
        ]
        .map(str::to_owned),
    );
    for second in ["%S", "%T", "%[S]", "%M", "%%"] {
        directives.extend(
            [
                ".", ".0", ".1", ".3", ".6", ".9", ".33", ".3x", ".x", ".3.6", ".日",
            ]
            .map(|precision| format!("{second}{precision}")),
        );
    }
    let mut admitted = 0;
    for before in [
        "",
        "<",
        "*^",
        "日>",
        "%<",
        "%>",
        "+",
        "#",
        "0",
        "7",
        "07",
        "<07",
        "0<7",
        ">2147483647",
        ">2147483648",
        ">00000000001",
        ".3",
        " ",
    ] {
        for first in &directives {
            for second in ["", "%H", "%F", "-%T.3", "%", "%j%S."] {
                let text = format!("{before}{first}{second}");
                for (scalar, of) in [
                    (Scalar::Date, pattern::Of::Date),
                    (Scalar::Time, pattern::Of::Time),
                    (Scalar::Datetime, pattern::Of::DateTime),
                    (Scalar::Duration, pattern::Of::Duration),
                ] {
                    let texts = Pattern::read(&text, of).map(|read| {
                        let texts = read.parts.iter().map(|part| match part {
                            Part::Text(text) => Some(*text),
                            _ => None,
                        });
                        texts.collect::<Vec<_>>()
                    });
                    let expected = chrono_specifier(scalar, &text).map(|read| {
                        let texts = read.parts.iter().map(|part| match part {
                            ChronoPart::Text(text) => Some(*text),
                            ChronoPart::Directive { .. } => None,
                        });
                        texts.collect::<Vec<_>>()
                    });
                    assert_eq!(texts, expected, "`{text}` of {of:?}");
                    admitted += u32::from(texts.is_some());
                }
            }
        }
    }
    assert!(admitted > 1000, "only {admitted} were admitted");
}
