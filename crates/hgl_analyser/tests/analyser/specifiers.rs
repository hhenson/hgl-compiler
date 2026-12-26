//! FMT-4: the analyser admits a specifier exactly where `hgl_value_rules`,
//! which writes the value on the Rust target, reads one.

use hgl_analyser::Scalar;
use hgl_analyser::formatting::scalar_specifier;
use hgl_value_rules::format::{Of, Spec};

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
