//! The texts by the table of cases that the C++ library's tests read too, and
//! by examples of what the table leaves out.

use crate::bytes::{self, ByteOrder, IntegerConversionError};
use crate::compare::CmpResult;
use crate::format::{Align, Kind, Of, Sign, Spec, format_bool, format_f64, format_i64, format_str};
use crate::output::{put, time_of};
use crate::pattern::{
    self, Fraction, Part, Pattern, format_date, format_datetime, format_duration, format_time,
};
use crate::temporal::{CivilDateTime, Date, DateTime, Duration, Time};
use crate::text::{
    self, civil_datetime_literal, date_literal, date_text, datetime_literal, datetime_text,
    duration_text, f64_text, i64_text, quoted, time_literal, time_text,
};

/// The cases shared with `runtime/hgraph/tests/formatting_tests.cpp`. The file
/// says what a row is.
const CASES: &str = include_str!("../../../../runtime/hgraph/tests/text_cases.inc");

/// The text and byte operands shared with the C++ native tests.
const BYTE_CASES: &str = include_str!("../../../../runtime/hgraph/tests/bytes_cases.inc");

/// The octets a row writes in hex.
fn octets(word: &str) -> Vec<u8> {
    if word == "-" {
        return Vec::new();
    }
    assert_eq!(word.len() % 2, 0, "odd number of hex digits");
    (0..word.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&word[at..at + 2], 16).expect("a row's octet"))
        .collect()
}

/// A row's UTF-8 text, in hex to allow NUL and whitespace.
fn utf8(word: &str) -> String {
    String::from_utf8(octets(word)).expect("a row's UTF-8")
}

/// The octet order and signedness a row asks for (OPS-8).
fn mode(word: &str) -> (ByteOrder, bool) {
    match word {
        "bu" => (ByteOrder::Big, false),
        "bs" => (ByteOrder::Big, true),
        "lu" => (ByteOrder::Little, false),
        "ls" => (ByteOrder::Little, true),
        _ => panic!("no byte mode {word}"),
    }
}

/// The ordering and equality outcome a row expects (OPS-2, OPS-3, OPS-12).
fn check_order(order: CmpResult, equal: bool, expected: &str) {
    let named = match order {
        CmpResult::Less => "less",
        CmpResult::Equivalent => "equivalent",
        CmpResult::Greater => "greater",
        CmpResult::Unordered => "unordered",
    };
    assert_eq!(named, expected);
    assert_eq!(equal, order == CmpResult::Equivalent);
}

/// A conversion's exact value or its ordinary error code (OPS-7, OPS-8).
fn check_integer<T: std::fmt::Debug + PartialEq>(
    result: Result<T, IntegerConversionError>,
    expected: &str,
    parse: impl FnOnce(&str) -> T,
) {
    if expected == "convert.invalid" {
        assert_eq!(result.unwrap_err().code(), expected);
    } else {
        assert_eq!(result.unwrap(), parse(expected));
    }
}

/// COLL-1, TYPE-1, TYPE-24, OPS-1 to OPS-3, OPS-6 to OPS-8, OPS-12, OPS-16.
#[test]
fn the_shared_byte_and_text_operands_hold() {
    let mut rows = 0;
    for line in BYTE_CASES.lines() {
        let words: Vec<_> = line.split_whitespace().collect();
        match words[..] {
            [] | ["R\"cases("] | [")cases\""] => continue,
            [first, ..] if first.starts_with('#') => continue,
            ["str_len", value, expected] => {
                assert_eq!(text::len(&utf8(value)), super::whole(expected), "{line}")
            }
            ["bytes_len", value, expected] => {
                assert_eq!(bytes::len(&octets(value)), super::whole(expected), "{line}")
            }
            ["str_add", left, right, expected] => assert_eq!(
                text::concat(&utf8(left), &utf8(right)),
                utf8(expected),
                "{line}"
            ),
            ["bytes_add", left, right, expected] => assert_eq!(
                bytes::concat(&octets(left), &octets(right)),
                octets(expected),
                "{line}"
            ),
            ["str_mul", value, count, expected] => {
                match text::repeat(&utf8(value), super::whole(count)) {
                    Ok(value) => assert_eq!(value, utf8(expected), "{line}"),
                    Err(fault) => assert_eq!(fault.code(), expected, "{line}"),
                }
            }
            ["str_cmp", left, right, expected] => {
                let (left, right) = (utf8(left), utf8(right));
                check_order(text::compare(&left, &right), left == right, expected);
            }
            ["bytes_cmp", left, right, expected] => {
                let (left, right) = (octets(left), octets(right));
                check_order(bytes::compare(&left, &right), left == right, expected);
            }
            ["i64_str", value, expected] => {
                assert_eq!(text::str_of_i64(super::whole(value)), expected, "{line}")
            }
            ["f64_str", bits, expected] => {
                let value =
                    f64::from_bits(u64::from_str_radix(bits, 16).expect("a row's f64 bits"));
                assert_eq!(text::str_of_f64(value), expected, "{line}");
            }
            ["bool_str", value, expected] => assert_eq!(
                text::str_of_bool(value.parse().unwrap()),
                expected,
                "{line}"
            ),
            ["encode", value, expected] => {
                assert_eq!(bytes::encode_utf8(&utf8(value)), octets(expected), "{line}")
            }
            // Both policy rows use this primitive. The emitter controls propagation.
            ["decode_error" | "decode_fail", value, expected] => {
                match bytes::decode_utf8(&octets(value)) {
                    Ok(value) => assert_eq!(value, utf8(expected), "{line}"),
                    Err(fault) => assert_eq!(fault.code(), expected, "{line}"),
                }
            }
            ["contiguous", value, expected] => {
                let value = octets(value);
                let allocation = value.as_ptr();
                let contiguous = bytes::contiguous(value);
                assert_eq!(contiguous, octets(expected), "{line}");
                assert_eq!(contiguous.as_ptr(), allocation, "{line}");
            }
            ["int_in_bytes", value, flags, expected] => {
                let (order, signed) = mode(flags);
                check_integer(
                    bytes::int_in_bytes(&octets(value), order, signed),
                    expected,
                    super::whole,
                );
            }
            ["bytes_of_int", value, size, flags, expected] => {
                let (order, signed) = mode(flags);
                check_integer(
                    bytes::bytes_of_int(super::whole(value), super::whole(size), order, signed),
                    expected,
                    octets,
                );
            }
            _ => panic!("no text or byte case in {line}"),
        }
        rows += 1;
    }
    assert!(rows > 0);
    println!("{rows} shared text and byte operands");
}

/// OPS-7: the message identifies which integer conversion failed and why.
#[test]
fn invalid_integer_conversions_name_the_cause() {
    let big = ByteOrder::Big;
    for (data, reason) in [(&[][..], "bytes hold 0"), (&[0; 9], "bytes hold 9")] {
        let error = bytes::int_in_bytes(data, big, false).unwrap_err();
        assert!(error.message().contains(reason), "{error:?}");
    }
    for (value, size, signed, reason) in [
        (0, -3, false, "size` is -3"),
        (-1, 1, false, "-1 is below zero"),
        (256, 1, false, "256 does not fit in a `size` of 1"),
        (-129, 1, true, "-129 does not fit in a `size` of 1, signed"),
    ] {
        let error = bytes::bytes_of_int(value, size, big, signed).unwrap_err();
        assert!(error.message().contains(reason), "{error:?}");
    }
}

/// OPS-7, OPS-8: pinned core's number_bytes cases require this exact message
/// for an unsigned octet sequence whose value exceeds i64.
#[test]
fn unsigned_integer_overflow_has_cores_message() {
    for (data, order) in [
        (i64::MIN.to_be_bytes(), ByteOrder::Big),
        (i64::MIN.to_le_bytes(), ByteOrder::Little),
        ([0xff; 8], ByteOrder::Big),
    ] {
        let error = bytes::int_in_bytes(&data, order, false).unwrap_err();
        assert_eq!(error.code(), "convert.invalid");
        assert_eq!(
            error.message(),
            "the number in these 8 octets is outside `i64`"
        );
    }
}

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

/// The pattern `text` for a value of the type `of`.
fn pattern(text: &str, of: pattern::Of) -> Pattern<'_> {
    Pattern::read(text, of).unwrap_or_else(|| panic!("`{text}` is no specifier of {of:?}"))
}

/// What a row's date, time or duration is written as, after what is in `out`.
/// The specifier `@` stands for its literal.
fn write_temporal(out: &mut String, of: &str, specifier: &str, value: &str) {
    let count: i64 = value.parse().expect("a row's count");
    let mut plain = out.clone();
    match (of, specifier) {
        ("date", _) => {
            let days = count.try_into().expect("a row's days");
            let value = Date::from_days(days).expect("a row's date");
            if specifier == "@" {
                return date_literal(out, value);
            }
            let Pattern { layout, parts } = pattern(specifier, pattern::Of::Date);
            format_date(out, value, &layout, &parts);
            date_text(&mut plain, value);
        }
        ("time", _) => {
            let value = Time::from_micros(count).expect("a row's time");
            if specifier == "@" {
                return time_literal(out, value);
            }
            let Pattern { layout, parts } = pattern(specifier, pattern::Of::Time);
            format_time(out, value, &layout, &parts);
            time_text(&mut plain, value);
        }
        ("datetime", _) => {
            let value = DateTime::from_micros(count).expect("a row's instant");
            if specifier == "@" {
                return datetime_literal(out, value);
            }
            let Pattern { layout, parts } = pattern(specifier, pattern::Of::DateTime);
            format_datetime(out, value, &layout, &parts);
            datetime_text(&mut plain, value);
        }
        ("duration", _) => {
            let value = Duration::from_micros(count);
            let Pattern { layout, parts } = pattern(specifier, pattern::Of::Duration);
            format_duration(out, value, &layout, &parts);
            duration_text(&mut plain, value);
        }
        ("civil_datetime", "@") => {
            let value = CivilDateTime::from_micros(count).expect("a row's local time");
            return civil_datetime_literal(out, value);
        }
        _ => panic!("no type `{of}`"),
    }
    if specifier.is_empty() {
        assert_eq!(*out, plain, "`{{}}` is the text of the value");
    }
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
        _ => write_temporal(&mut out, of, specifier, value),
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
        // The lines that make the file C++ strings, comments and blank lines.
        if ["R\"cases(", ")cases\",", ")cases\"", ""].contains(&line) || line.starts_with('#') {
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

/// FMT-4: the parts of a pattern, in the order written.
#[test]
fn a_pattern_is_read_by_its_parts() {
    let read = pattern("%^9%%%H.%S.3.%T.0 %[S].9%[M].3", pattern::Of::Duration);
    assert_eq!(
        read.layout,
        Spec {
            fill: '%',
            align: Some(Align::Centre),
            width: 9,
            ..Spec::DEFAULT
        }
    );
    assert_eq!(
        read.parts,
        [
            Part::Percent,
            Part::Hour,
            Part::Text("."),
            Part::Second(Fraction::Millis),
            Part::Text("."),
            Part::Clock(Fraction::None),
            Part::Text(" "),
            Part::AllSeconds(Fraction::Nanos),
            // Minutes have no fraction, so this is text.
            Part::AllMinutes,
            Part::Text(".3"),
        ]
    );
    // `%j` is of a day for a date, and of all of a duration.
    for (of, part) in [
        (pattern::Of::Date, Part::DayOfYear),
        (pattern::Of::DateTime, Part::DayOfYear),
        (pattern::Of::Duration, Part::Days),
    ] {
        assert_eq!(pattern("%j", of).parts, [part]);
    }
}

/// FMT-4: what a type does not admit, and what is no pattern.
#[test]
fn a_pattern_of_another_type_is_none() {
    use pattern::Of;
    for (of, refused) in [
        (Of::Date, &["%H", "%p", "%S", "%T", "%[H]"][..]),
        (Of::Time, &["%Y", "%F", "%j", "%a", "%[S]"]),
        (Of::DateTime, &["%[H]", "%[M]", "%[S]"]),
        (Of::Duration, &["%Y", "%d", "%F", "%[d]", "%[H", "%[]"]),
    ] {
        for text in refused {
            assert_eq!(Pattern::read(text, of), None, "`{text}` of {of:?}");
        }
    }
    for text in [
        // A sign, `#`, zeros, a type letter, or text where the directives begin.
        "+",
        "#%T",
        "012%T",
        "<012",
        "d",
        "12s",
        " %T",
        ".3",
        // No directive, or not whole.
        "%",
        "%T%",
        "%L",
        "%Ez",
        "%日",
        // A precision of another number of digits, or of another one.
        "%S.1",
        "%S.33",
        "%T.60",
        "2147483648%T",
    ] {
        for of in [Of::Time, Of::DateTime, Of::Duration] {
            assert_eq!(Pattern::read(text, of), None, "`{text}` of {of:?}");
        }
    }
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

/// FMT-9, TYPE-2: the clock of a text is cut down to the microsecond, also before 1970. One
/// outside the years of a datetime gives none.
#[test]
fn a_clock_is_a_datetime_or_a_fault() {
    use crate::Fault;
    use std::time::{Duration, UNIX_EPOCH};

    let before = UNIX_EPOCH - Duration::from_micros(1) - Duration::from_nanos(100);
    assert_eq!(time_of(before), Ok(DateTime::from_micros(-2).unwrap()));
    let after = UNIX_EPOCH + Duration::from_micros(1) + Duration::from_nanos(100);
    assert_eq!(time_of(after), Ok(DateTime::from_micros(1).unwrap()));
    // Past the year 9999, which the clock of every host can hold.
    let years = |count: u64| Duration::from_secs(count * 366 * 86_400);
    assert_eq!(time_of(UNIX_EPOCH + years(8_100)), Err(Fault::OutOfRange));
}
