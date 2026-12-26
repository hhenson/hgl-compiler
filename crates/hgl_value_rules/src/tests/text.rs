//! The texts by the table of cases that the C++ library's tests read too, and
//! by examples of what the table leaves out.

use crate::format::{Align, Kind, Of, Sign, Spec, format_bool, format_f64, format_i64, format_str};
use crate::output::put;
use crate::text::{f64_text, i64_text, quoted};

/// The cases shared with `runtime/hgraph/tests/formatting_tests.cpp`. The file
/// says what a row is.
const CASES: &str = include_str!("../../../../runtime/hgraph/tests/text_cases.inc");

/// The number whose bits `text` writes, as `0x` and 16 digits.
fn real(text: &str) -> f64 {
    text.strip_prefix("0x")
        .and_then(|digits| u64::from_str_radix(digits, 16).ok())
        .map(f64::from_bits)
        .unwrap_or_else(|| panic!("`{text}` is not the bits of an f64"))
}

/// The specifier `text` for a value of the type `of`.
fn spec(text: &str, of: Of) -> Spec {
    Spec::read(text, of).unwrap_or_else(|| panic!("`{text}` is no specifier of {of:?}"))
}

/// What a row's value is written as. A text stands before it, which no
/// function may change.
fn written(of: &str, specifier: &str, value: &str) -> String {
    const BEFORE: &str = "日 0.";
    let mut out = String::from(BEFORE);
    match of {
        "i64" => {
            let value = value.parse().expect("a row's i64");
            format_i64(&mut out, value, &spec(specifier, Of::I64));
            if specifier.is_empty() {
                let mut plain = String::from(BEFORE);
                i64_text(&mut plain, value);
                assert_eq!(out, plain, "`{{}}` is the text of the value");
            }
        }
        "f64" => {
            format_f64(&mut out, real(value), &spec(specifier, Of::F64));
            if specifier.is_empty() {
                let mut plain = String::from(BEFORE);
                f64_text(&mut plain, real(value));
                assert_eq!(out, plain, "`{{}}` is the text of the value");
            }
        }
        "bool" => format_bool(&mut out, value == "true", &spec(specifier, Of::Bool)),
        "str" => format_str(&mut out, value, &spec(specifier, Of::Str)),
        "quoted" => {
            let value: String = value
                .split_whitespace()
                .map(|number| u8::from_str_radix(number, 16).expect("a character's number"))
                .map(char::from)
                .collect();
            quoted(&mut out, &value);
        }
        _ => panic!("no type `{of}`"),
    }
    out.strip_prefix(BEFORE)
        .expect("what stood before is as it was")
        .to_string()
}

/// FMT-4, FMT-5, OPS-6: every row of the shared table.
#[test]
fn the_shared_texts_hold() {
    let mut rows = 0;
    let mut wrong = Vec::new();
    for line in CASES.lines() {
        // The lines that make the file a C++ string, comments and blank lines.
        if ["R\"cases(", ")cases\"", ""].contains(&line) || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split(';').collect();
        let [of, specifier, value, text, ""] = fields[..] else {
            panic!("no case in `{line}`")
        };
        rows += 1;
        let found = written(of, specifier, value);
        if found != text {
            wrong.push(format!("{line} found `{found}`"));
        }
    }
    assert!(rows > 500, "only {rows} rows were read");
    assert!(wrong.is_empty(), "wrong rows:\n{}", wrong.join("\n"));
}

/// FMT-4: "A specifier that supplies neither a type letter nor a precision
/// writes an `f64` as its FMT-5 text". A `#` supplies neither.
#[test]
fn a_hash_alone_leaves_the_text_of_an_f64() {
    for (specifier, value, text) in [
        ("#", 3.0, "3.0"),
        ("#", 1e21, "1e21"),
        ("+#8", 1e21, "   +1e21"),
        ("#08", -2.5, "-00002.5"),
    ] {
        let mut out = String::new();
        format_f64(&mut out, value, &spec(specifier, Of::F64));
        assert_eq!(out, text, "`{{:{specifier}}}` of {value}");
    }
}

/// FMT-4: each part of a specifier is read into its own field, a fill that is
/// also an alignment, a sign or a digit among them.
#[test]
fn a_specifier_is_read_by_its_parts() {
    assert_eq!(Spec::read("", Of::F64), Some(Spec::DEFAULT));
    assert_eq!(
        Spec::read("é^+#012.3E", Of::F64),
        Some(Spec {
            fill: 'é',
            align: Some(Align::Centre),
            sign: Sign::Plus,
            alternate: true,
            zero: true,
            width: 12,
            precision: Some(3),
            kind: Kind::Exponent,
            upper: true,
        })
    );
    for (text, fill, align) in [
        ("<<5", '<', Align::Left),
        ("+>5", '+', Align::Right),
        ("0<5", '0', Align::Left),
        (">5", ' ', Align::Right),
    ] {
        let expected = Spec {
            fill,
            align: Some(align),
            width: 5,
            ..Spec::DEFAULT
        };
        assert_eq!(Spec::read(text, Of::I64), Some(expected), "{text}");
    }
}

/// FMT-4: what a type does not admit, and what is no specifier.
#[test]
fn a_specifier_of_another_type_is_none() {
    for (of, refused) in [
        // No precision, no letter of an `f64` or a `str`, and not `c`.
        (Of::I64, &[".2", "f", "s", "c", "?", "a"][..]),
        (Of::F64, &["d", "x", "s", "c", "?", ".f", "."]),
        // No sign and no zeros.
        (Of::Bool, &["+", " ", "05", ".2", "c", "f", "?"]),
        (Of::Str, &["+", "#", "05", "d", "."]),
    ] {
        for text in refused {
            assert_eq!(Spec::read(text, of), None, "`{text}` of {of:?}");
        }
    }
    // The locale's form, a second zero, a width above the library's, parts
    // out of their order, and a letter after the last.
    for text in [
        "L",
        "00",
        "005",
        "2147483648",
        ".2147483648f",
        // Eleven digits, which the library refuses whatever they say.
        ".00000000001f",
        "#+",
        "5#",
        "dd",
        "日",
    ] {
        assert_eq!(Spec::read(text, Of::F64), None, "`{text}`");
        assert_eq!(Spec::read(text, Of::I64), None, "`{text}`");
    }
    assert_eq!(Spec::read(".00000000001", Of::Str), None);
    // Open in the specification (hgl_core#150).
    assert_eq!(Spec::read(">5?", Of::Str), None);
}

/// FMT-4 sets no bound on a precision, and Rust's own form does: digits past
/// the last an `f64` can have are zeros. The fmt library gives fewer of them
/// (`formatting_tests.cpp`), so the shared table has no such row.
#[test]
fn a_precision_past_the_last_digit_adds_zeros() {
    let of = |specifier: &str, value: f64| {
        let mut out = String::new();
        format_f64(&mut out, value, &spec(specifier, Of::F64));
        out
    };
    for places in [767, 768, 800] {
        for (value, text) in [(0.5, "0.5"), (1.5, "1.5"), (5.0, "5.0")] {
            assert_eq!(
                of(&format!(".{places}f"), value),
                format!("{text}{}", "0".repeat(places - 1))
            );
        }
    }
    assert_eq!(of("#.768g", 0.5), format!("0.5{}", "0".repeat(767)));
    assert_eq!(of(".70000f", 0.5), format!("0.5{}", "0".repeat(69_999)));
    assert_eq!(of(".70000e", 0.5), format!("5.{}e-01", "0".repeat(70_000)));
    assert_eq!(of("#.70000g", 5.0), format!("5.{}", "0".repeat(69_999)));
    assert_eq!(of(".70000g", 0.5), "0.5");
    assert_eq!(of(".70000a", 1.0), format!("0x1.{}p+0", "0".repeat(70_000)));
    // The least one has all of its 1074 digits.
    let least = of(".1080f", f64::from_bits(1));
    assert!(
        least.ends_with("5625000000") && least.len() == 1082,
        "{least}"
    );
}

/// A stream that counts its flushes.
#[derive(Default)]
struct Seen {
    bytes: Vec<u8>,
    flushes: u32,
}

impl std::io::Write for Seen {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.flushes += 1;
        Ok(())
    }
}

/// OUT-1, OUT-2: the characters as they are, no line end, and a flush only
/// where one is asked for.
#[test]
fn write_adds_nothing_and_flushes_when_asked() {
    let mut seen = Seen::default();
    put(&mut seen, "日\r\n", false);
    assert_eq!(
        (seen.bytes.as_slice(), seen.flushes),
        ("日\r\n".as_bytes(), 0)
    );
    put(&mut seen, "", true);
    put(&mut seen, "b", true);
    assert_eq!(
        (seen.bytes.as_slice(), seen.flushes),
        ("日\r\nb".as_bytes(), 2)
    );
}

/// OUT-1, OUT-2: a stream that fails after a part of the text is no failure,
/// as `write` gives no result, and is flushed all the same: it holds that part
/// and what came before.
#[test]
fn a_stream_that_fails_is_flushed_all_the_same() {
    /// It has room for a few more bytes, and holds them until its flush.
    struct Full {
        room: usize,
        held: Vec<u8>,
        seen: Vec<u8>,
    }
    impl std::io::Write for Full {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let taken = bytes.len().min(self.room);
            if taken == 0 {
                return Err(std::io::ErrorKind::BrokenPipe.into());
            }
            self.room -= taken;
            self.held.extend_from_slice(&bytes[..taken]);
            Ok(taken)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.seen.append(&mut self.held);
            Ok(())
        }
    }
    let mut full = Full {
        room: 5,
        held: Vec::new(),
        seen: Vec::new(),
    };
    put(&mut full, "abc", false);
    assert_eq!(full.seen, b"");
    put(&mut full, "defg", true);
    assert_eq!(full.seen, b"abcde");
}
