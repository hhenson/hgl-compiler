//! Run Core formatting and output through the ordinary C++ SDK driver.

#[cfg(feature = "nightly")]
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::Command;

use super::{argument, hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = r#"module demo.formatting

const fn display<const Pattern: str>(value: f64) -> str => format(Pattern, value)
const fn display_value<const Pattern: str, T>(value: T) -> str =>
    format("value " + Pattern, value)
const fn hex_prefix() -> str { return "{:" }
const HEX: str = hex_prefix() + "x}"
const fn positional(const pattern: str, value: f64) -> str => format(pattern, value)
operator configured{const pattern: str = "{}"}(value: f64) -> str
impl const fn configured{const pattern: str}(value: f64) -> str => format(pattern, value)
const fn display_typed<T>(const pattern: str, value: T) -> str => format(pattern, value)
const fn relay_display<T>(const pattern: str, value: T) -> str => display_typed(pattern, value)
operator show_variant<T>{const pattern: str}(value: T) -> str
impl const fn show_variant{const pattern: str}(value: f64) -> str => format(pattern, value)
impl const fn show_variant{const pattern: str}(value: i64) -> str => pattern
const fn choose_variant<T>(const pattern: str, value: T) -> str
    requires T in {f64, i64} => show_variant{pattern: pattern}(value)
operator required_format<T>{const pattern: str = "<{}>"}(value: T) -> str
impl const fn required_format{const pattern: str}(value: f64) -> str => format(pattern, value)
impl const fn required_format{const pattern: str}(value: i64) -> str => pattern
const fn required_variant<T>(const pattern: str, value: T) -> str
    requires required_format(T) -> str => required_format{pattern: pattern}(value)
# GEN-16, GEN-17b: pack_member names its key, even for a fixed position.
const FIRST: i64 = 0
const fn indexed_variant<...As{1:*}>(const pattern: str, values: ...As) -> str
    requires required_format(As[FIRST]) -> str =>
    required_format{pattern: pattern}(values[0])
operator packed_format<T>{const pattern: str = "<{}>"}(value: T) -> str
impl const fn packed_format{const pattern: str}(value: f64) -> str => format(pattern, value)
impl const fn packed_format{const pattern: str}(value: i64) -> str => format(pattern, value)
const fn indexed_format<...As{1:*}>(const pattern: str, values: ...As) -> str
    requires packed_format(As[FIRST]) -> str =>
    packed_format{pattern: pattern}(values[0])
const fn repeat_variant<T>(const pattern: str, value: T, turns: i64) -> str
    requires T in {f64, i64} {
    if turns == 0 { return choose_variant(pattern, value) }
    return repeat_variant(pattern + "x", value, turns - 1)
}
const fn identity_text(value: str) -> str => value
const UNREAD_PATTERN: str = identity_text("{:x}")
const fn apply_format(f: const fn(f64) -> str) -> str => f(1.5)
const fn captured_pattern(const pattern: str) -> str => apply_format(fn(value) => format(pattern, value))
const fn apply_typed_format<T>(f: const fn(T) -> str, value: T) -> str => f(value)
const fn capture_typed_pattern<T>(const pattern: str, value: T) -> str =>
    apply_typed_format(fn(item) => format(pattern, item), value)

struct FormatMember { number: i64 }
impl const fn convert(value: FormatMember) -> str => convert<str>(value.number)
impl const fn convert<N>(value: list<FormatMember, N>) -> str => "specific members"

fn counted(value: i64) -> i64 {
    when {
        write(format("tick {}\n", value), flush: true)
        write("handler\n", .err)
        return value + 1
    }
}

test stream_bytes {
    write("ab")
    write("cd\n\u{00}ef", .out, flush: true)
    write("ij", .err)
    write("kl\n", .err, flush: true)
    assert eval counted(value: [7]) == [8]
}

test typed_formats {
    assert format("{:5}", true) == "true "
    assert format("{:>5}", true) == " true"
    assert format("{:0>5}", true) == "0true"
    assert display_typed("{:05}", 42) == "00042"
    assert display<"{:.2f}">(1.25) == "1.25"
    assert display_value<"{:x}">(42) == "value 2a"
    assert format(HEX, 255) == "ff"
    assert positional("{:.2f}", 1.5) == "1.50"
    assert configured(1.5) == "1.5"
    assert configured{pattern: "{:.2f}"}(1.5) == "1.50"
    let least = -9223372036854775807us - 1us
    assert format("{:%[S].9}", least) == "-9223372036854.775808000"
    let boundary = @0001-01-01T19:59:05.224192Z
    assert format("{:%T.9}", boundary) == "19:59:05.224192000"
}

# FMT-4 and FMT-5: character layout uses Unicode code points, and a
# width-only float field pads its default text.
test text_layout {
    assert format("{:>4}", "日") == "   日"
    assert format("{:.2}", "日日日") == "日日"
    assert format("{:界^4.2s}", "日🙂!") == "界日🙂界"
    assert format("{:.0}", "é日") == ""
    assert format("{:>4}", "é") == "   é"
    assert format("{:>5%H時}", @00:00:00) == "  00時"
    assert format("{:<5%H時}", @00:00:00) == "00時  "
    assert format("{:^5%H時}", @00:00:00) == " 00時 "
    assert format("{:^6%H時}", @00:00:00) == " 00時  "
    assert format("{:日>5%H時}", @00:00:00) == "日日00時"
    assert format("{:日^6%H時}", @00:00:00) == "日00時日日"
    assert format("{:>%H時}", @00:00:00) == "00時"
    assert format("{:>7%Y年}", @2026-11-22) == "  2026年"
    assert format("{:<6%H時%M}", @2026-11-22T09:30:00Z) == "09時30 "
    assert format("{:日^6%H時}", 1h) == "日01時日日"
    assert format("{:日>10}", @00:00:00) == "日日00:00:00"
    assert format("{:>6}", 3.0) == "   3.0"
    assert format("{:9}", -0.0) == "     -0.0"
    assert format("{:*^7}", 3.0) == "**3.0**"
    assert format("{:>8}", 1e21) == "    1e21"
    assert format("{:+6}", 3.0) == "  +3.0"
    assert format("{:*> 6}", 3.0) == "** 3.0"
    assert format("{:06}", -3.0) == "-003.0"
    assert format("{:+06}", 3.0) == "+003.0"
    assert format("{:>06}", 3.0) == "   3.0"
    let infinity = 1.0 / 0.0
    assert format("{:06}", infinity) == "   inf"
    assert format("{:0>6}", infinity) == "000inf"
    assert format("{:0^7}", infinity) == "00inf00"
    assert format("{:0<6}", infinity) == "inf000"
    assert format("{:>6.1f}", 3.0) == "   3.0"
    assert format("{:.0000000001f}", 0.5) == "0.5"
}

# FMT-4 and OPS-6: a sign or zero flag applies to the default f64
# text even without a field width.
test default_float_signs {
    assert format("{:+}", 3.0) == "+3.0"
    assert format("{:-}", 3.0) == "3.0"
    assert format("{: }", 3.0) == " 3.0"
    assert format("{:0}", 3.0) == "3.0"
    assert format("{:+}", -0.0) == "-0.0"
    assert format("{:+}", 1.0e21) == "+1e21"
    let infinity = 1.0 / 0.0
    let nan = infinity - infinity
    assert format("{:+}", nan) == "+nan"
    assert format("{:-}", nan) == "nan"
    assert format("{: }", nan) == " nan"
    assert format("{:+8}", 3.0) == "    +3.0"
    assert format("{:+.2f}", 3.0) == "+3.00"
}

const fn show_nullable<T>(value: T?) -> str => format("{}", value)

# FMT-5 and GEN-7: value formatting selects the payload's conversion.
test nullable_formats {
    let members: list<str> = ["日"]
    assert show_nullable<i64>(42) == "42"
    assert show_nullable<i64>(null) == "null"
    assert show_nullable<str>("日") == "日"
    assert show_nullable<str>(null) == "null"
    assert show_nullable<list<str>>(members) == "[\"日\"]"
    assert show_nullable<list<str>>(null) == "null"
    assert show_nullable<FormatMember>(FormatMember(number: 7)) == "7"
    assert show_nullable<FormatMember>(null) == "null"
}

test selected_converters {
    let members: list<FormatMember, 1> = [FormatMember(number: 7)]
    let nested: list<list<FormatMember, 1>> = [members]
    let marked = Marked<list<list<FormatMember, 1>>>(value: nested, ticked: true)
    assert convert<str>(nested) == "[specific members]"
    assert format("{}", nested) == "[specific members]"
    assert format("{*}", marked) == "*[specific members]"
    assert display_value<"{}">(nested) == "value [specific members]"
}

test deferred_patterns {
    assert display_typed("{:x}", 255) == "ff"
    assert display_typed("{:x}", true) == format("{:x}", true)
    assert relay_display("{:.2f}", 1.5) == "1.50"
    assert choose_variant("{:.1f}", 1.25) == "1.2"
    assert choose_variant("{:.2f}", 1.25) == "1.25"
    assert choose_variant(UNREAD_PATTERN, 1) == "{:x}"
    assert repeat_variant("", 1, 3) == "xxx"
    assert captured_pattern("[{:.2f}]") == "[1.50]"
    assert captured_pattern("<{:.2f}>") == "<1.50>"
    assert capture_typed_pattern("{:x}", 255) == "ff"
    assert capture_typed_pattern("<{}>", 7) == "<7>"
    assert capture_typed_pattern("<{}>", 1.5) == "<1.5>"
}

# FMT-3, FN-19 and GEN-7: the named requirement and indexed pack
# resolve their candidates before deciding which const values are read.
test selected_operator_patterns {
    assert required_variant("{:.1f}", 1.5) == "1.5"
    assert required_variant("<{:.2f}>", 1.5) == "<1.50>"
    assert required_variant(UNREAD_PATTERN, 7) == "{:x}"
    assert indexed_variant(UNREAD_PATTERN, 7) == "{:x}"
    assert indexed_format("{:.1f}", 1.5) == "1.5"
    assert indexed_format("<{:.2f}>", 1.5) == "<1.50>"
    assert indexed_format("{:x}", 15) == "f"
}
"#;

/// FMT-3, #695: the target needs the analyser's checked pattern text.
#[cfg(feature = "nightly")]
#[test]
fn rejects_invalid_module_helper_patterns_before_emission() {
    let root = scratch("unresolved-format-constants");
    let cases = [
        (
            "constant_from_input",
            "const fn pattern(s: str) -> str => s\nconst P: str = pattern(\"{:x}\")",
            "format(P, 1.5)",
        ),
        (
            "constant_from_block",
            "const fn pattern() -> str {\n    let s = \"{:x}\"\n    return s\n}\nconst P: str = pattern()",
            "format(P, 1.5)",
        ),
    ];
    for (name, declaration, call) in cases {
        let source = format!("module {name}\n{declaration}\ntest t {{ assert {call} == \"\" }}\n");
        let file = write(&root, &format!("{name}.hgl"), &source);
        let checked = hgl_in(&["check", &file], &[], &[]);
        assert_eq!(checked.status.code(), Some(1), "{}", text(&checked.stderr));
        assert!(text(&checked.stderr).contains("type/format.specifier"));
        let output = root.join(name);
        let emitted = emit_format_program(&file, &output);
        assert_eq!(emitted.status.code(), Some(1));
        assert!(text(&emitted.stderr).contains("type/format.specifier"));
        assert!(!output.exists());
    }
}

/// FMT-3 and UNIT-13: the helper extension does not preempt an older
/// memoized source fold when the typed helper body is already available.
#[cfg(feature = "nightly")]
#[test]
fn module_helper_fallback_preserves_legacy_cross_module_source_folds() {
    let root = scratch("legacy-module-helper-pattern");
    let mut helper = "module legacy.helper\nconst fn p0() -> str => \"a\"\n".to_string();
    for level in 1..=14 {
        writeln!(
            helper,
            "const fn p{level}() -> str => p{}() + p{}()",
            level - 1,
            level - 1
        )
        .unwrap();
    }
    helper.push_str("export const fn pattern() -> str => p14() + \"{}\"\n");
    let a = write(&root, "a.hgl", &helper);
    let b = write(
        &root,
        "b.hgl",
        "module legacy.user\nuse legacy.helper::{pattern}\nconst P: str = pattern()\ntest t { assert format(P, 1.5) != \"\" }\n",
    );
    for (index, files) in [[&a, &b], [&b, &a]].iter().enumerate() {
        let emitted = hgl_in(
            &[
                "emit",
                files[0],
                files[1],
                "--target",
                "hgraph",
                "--out",
                &argument(&root.join(format!("cpp-{index}"))),
            ],
            &[],
            &[],
        );
        assert!(emitted.status.success(), "{}", text(&emitted.stderr));
    }
}

/// FMT-3, UNIT-13: the older const-input reader's zero-argument
/// sole-return helpers keep their accepted inputs and branch behavior.
#[cfg(feature = "nightly")]
#[test]
fn module_helper_extension_preserves_legacy_const_input_reads() {
    let root = scratch("legacy-const-input-helper");
    let file = write(
        &root,
        "legacy.hgl",
        "module legacy.const_input\nconst fn pattern() -> str => if true { \"{}\" } else { convert<str>([1, 2]) }\nconst P: str = pattern()\nconst fn show(const p: str, value: i64) -> str => format(p, value)\ntest t { assert show(P, 1) == \"1\" }\n",
    );
    let emitted = emit_format_program(&file, &root.join("cpp"));
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
}

/// FN-1 and FMT-3: equivalent option values share a compiled body.
#[cfg(feature = "nightly")]
#[test]
fn format_options_key_instances_by_value() {
    let root = scratch("format-option-instance-keys");
    let file = write(
        &root,
        "keys.hgl",
        r#"module format_option_keys
const P: str = "{}"
const fn show{const pattern: str = "{}"}(value: f64) -> str => format(pattern, value)
test t {
    assert show(1.5) == "1.5"
    assert show{pattern: P}(1.5) == "1.5"
    assert show{pattern: "{}"}(1.5) == "1.5"
    assert show{pattern: "{:.2f}"}(1.5) == "1.50"
}
"#,
    );
    let output = root.join("cpp");
    let emitted = emit_format_program(&file, &output);
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
    let module = fs::read_to_string(output.join("modules/mod-format_option_keys.cpp")).unwrap();
    assert_eq!(
        module
            .lines()
            .filter(|line| *line == "namespace i_::show_hgl")
            .count(),
        2,
        "{module}"
    );
}

const KEYED_DICTIONARY_SOURCE: &str = hgl_test_paths::fixture!(
    "crates/hgl_cli/tests/hgraph/fixtures/full/formatting/keyed_format.hgl"
);

/// FMT-1, FN-1, EXPR-7 and EXPR-9: a constant dictionary supplies a format
/// pattern through a module constant, a const parameter and a dictionary-valued
/// key whose entries are written in another order (#761).
#[test]
fn keyed_dictionary_format_patterns_emit() {
    let root = scratch("keyed-dictionary-format-emit");
    let file = write(&root, "keyed_format.hgl", KEYED_DICTIONARY_SOURCE);
    let emitted = emit_format_program(&file, &root.join("cpp"));
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
}

/// FMT-2, GEN-13, UNIT-13: a chain of 70 module constants gives a pattern, and
/// the text a pattern gives has a limit. Keys count the decoded text.
#[cfg(feature = "nightly")]
#[test]
fn bounds_const_format_pattern_reads() {
    let root = scratch("const-format-pattern-budget");
    let chain = constant_chain();
    let relay = |pattern: &str| {
        format!("{chain}const fn relay(const pattern: str) -> str => show({pattern}, 1.5)\n")
    };
    let deep_left = relay("C70 + pattern");
    let deep_right = relay("pattern + C70");
    let short_right = relay("pattern + C60");
    let cases = [
        (
            "long",
            "",
            format!("show(\"{{}}{}\", 1.5)", "a".repeat(69_998)),
            false,
        ),
        (
            "escaped",
            "",
            format!("show(\"{{}}{}\", 1.5)", "\\n".repeat(33_000)),
            true,
        ),
        (
            "deep",
            chain.as_str(),
            "show(C70 + \"{}\", 1.5)".to_owned(),
            true,
        ),
        (
            "shallow",
            chain.as_str(),
            "show(C60 + \"{}\", 1.5)".to_owned(),
            true,
        ),
        (
            "relay_left",
            deep_left.as_str(),
            "relay(\"{}\")".to_owned(),
            true,
        ),
        (
            "relay_right",
            deep_right.as_str(),
            "relay(\"{}\")".to_owned(),
            true,
        ),
        (
            "relay_shallow",
            short_right.as_str(),
            "relay(\"{}\")".to_owned(),
            true,
        ),
    ];
    for (name, declarations, call, supported) in cases {
        let source = format!(
            "module {name}\n{declarations}\n\
             const fn show(const pattern: str, value: f64) -> str => format(pattern, value)\n\
             test t {{ assert {call} != \"\" }}\n"
        );
        let file = write(&root, &format!("{name}.hgl"), &source);
        let checked = hgl_in(&["check", &file], &[], &[]);
        assert!(
            checked.status.success(),
            "{name}: {}",
            text(&checked.stderr)
        );
        let output = root.join(name);
        let emitted = emit_format_program(&file, &output);
        let stderr = text(&emitted.stderr);
        if supported {
            assert!(emitted.status.success(), "{name}: {stderr}");
        } else {
            assert_eq!(emitted.status.code(), Some(1), "{name}: {stderr}");
            assert!(
                stderr.contains("build/target.unsupported"),
                "{name}: {stderr}"
            );
            assert!(!output.exists());
        }
    }
}

/// The constant `C0`, the text `<`, and seventy more, each the one before it.
fn constant_chain() -> String {
    let links = (1..=70).map(|level| format!("const C{level}: str = C{}\n", level - 1));
    "const C0: str = \"<\"\n".to_owned() + &links.collect::<String>()
}

/// FMT-2, FMT-3, GEN-13, UNIT-13: what the patterns of a long chain of module
/// constants print, given directly and joined to a `const` parameter.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn patterns_of_a_long_constant_chain_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let source = format!(
        "module demo.constant_chain\n{}{}",
        constant_chain(),
        r#"const fn show(const pattern: str, value: f64) -> str => format(pattern, value)
const fn before(const pattern: str) -> str => show(C70 + pattern, 1.5)
const fn after(const pattern: str) -> str => show(pattern + C70, 1.5)
test direct { assert show(C70 + "{}", 1.5) == "<1.5" }
test left { assert before("{}") == "<1.5" }
test right { assert after("{}") == "1.5<" }
"#
    );
    let _ = printed_cases("constant-chain", "demo.constant_chain", &source, 3);
}

/// Each declaration doubles its predecessor's text without doubling the
/// analyser's work. Programs beyond the reader's budget still check cleanly.
#[cfg(feature = "nightly")]
#[test]
fn bounds_doubling_format_patterns() {
    let root = scratch("doubling-format-patterns");
    for (name, depth, use_functions) in [
        ("readable", 14, true),
        ("large_function", 20, true),
        ("larger_function", 24, true),
        ("large_constant", 24, false),
    ] {
        let mut source = format!("module {name}\n");
        let mut expression = "\"x\"".to_string();
        for level in 0..=depth {
            let declaration = format!("p{level}");
            if use_functions {
                writeln!(source, "const fn {declaration}() -> str => {expression}").unwrap();
                expression = format!("{declaration}()");
            } else {
                writeln!(source, "const {declaration}: str = {expression}").unwrap();
                expression = declaration;
            }
            if level != depth {
                expression = format!("{expression} + {expression}");
            }
        }
        writeln!(source, "test t {{ assert format({expression}) != \"\" }}").unwrap();
        let file = write(&root, &format!("{name}.hgl"), &source);
        let output = root.join(name);
        if name == "readable" {
            let emitted = emit_format_program(&file, &output);
            assert!(emitted.status.success(), "{}", text(&emitted.stderr));
        } else {
            assert_target_declines_pattern(&file, &output);
        }
    }
}

/// Concatenated literals do not consume the declaration depth budget.
#[cfg(feature = "nightly")]
#[test]
fn reads_long_format_pattern_expressions() {
    let root = scratch("long-format-pattern-expression");
    let prefix = std::iter::repeat_n("\"a\"", 199)
        .collect::<Vec<_>>()
        .join(" + ");
    let bad_pattern = format!("{prefix} + \"{{:x}}\"");
    let cases = [
        ("inline", String::new(), bad_pattern.clone()),
        (
            "constant",
            format!("const PATTERN: str = {bad_pattern}"),
            "PATTERN".to_string(),
        ),
        (
            "pure_return",
            format!(
                "const fn suffix() -> str => \"{{:x}}\"\nconst PATTERN: str = {prefix} + suffix()"
            ),
            "PATTERN".to_string(),
        ),
    ];
    for (name, declarations, pattern) in cases {
        let source = format!(
            "module {name}\n{declarations}\nconst fn show() -> str => format({pattern}, 1.5)\n"
        );
        let file = write(&root, &format!("{name}.hgl"), &source);
        let checked = hgl_in(&["check", &file], &[], &[]);
        let stderr = text(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{name}: {stderr}");
        assert!(stderr.contains("format.specifier"), "{name}: {stderr}");
    }
    let good = format!("module good\nconst fn show() -> str => format({prefix} + \"{{}}\", 1.5)\n");
    let file = write(&root, "good.hgl", &good);
    let emitted = emit_format_program(&file, &root.join("good"));
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
}

fn emit_format_program(file: &str, output: &Path) -> std::process::Output {
    hgl_in(
        &[
            "emit",
            file,
            "--target",
            "hgraph",
            "--out",
            &argument(output),
        ],
        &[],
        &[],
    )
}

#[cfg(feature = "nightly")]
fn assert_target_declines_pattern(file: &str, output: &Path) {
    let checked = hgl_in(&["check", file], &[], &[]);
    assert!(checked.status.success(), "{}", text(&checked.stderr));
    let emitted = emit_format_program(file, output);
    let stderr = text(&emitted.stderr);
    assert_eq!(emitted.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("does not write a format pattern whose text is not known here yet"),
        "{stderr}"
    );
    assert!(!output.exists());
}

/// OUT-1, OUT-2, FMT-4: keep the process streams independent of the test
/// host's publications, and format clock fractions for a minimum duration
/// and an early instant without converting the whole value to nanoseconds.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn core_format_and_write_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("native-formatting");
    let file = write(&root, "formatting.hgl", SOURCE);
    let kept = root.join("build");
    let report = hgl_in(
        &[
            "test",
            &file,
            "--target",
            "hgraph",
            "--keep",
            &argument(&kept),
        ],
        &[],
        &[],
    );
    let stdout = text(&report.stdout);
    assert!(report.status.success(), "{stdout}{}", text(&report.stderr));
    for test in [
        "stream_bytes",
        "typed_formats",
        "text_layout",
        "default_float_signs",
        "nullable_formats",
        "selected_converters",
        "deferred_patterns",
        "selected_operator_patterns",
    ] {
        assert!(
            stdout.contains(&format!("passed   executable  demo.formatting::{test}")),
            "{stdout}"
        );
    }
    let results = root.join("results");
    let output = run_test_case(&kept, &results, "demo.formatting", "stream_bytes");
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert_eq!(output.stdout, b"abcd\n\0eftick 7\n");
    assert_eq!(output.stderr, b"ijkl\nhandler\n");
    let recorded = fs::read_to_string(results).unwrap();
    assert_eq!(
        recorded.lines().collect::<Vec<_>>(),
        ["start 0", "passed 0"]
    );
}

/// Builds `source`, the module `module`, in the scratch directory `name`, and
/// checks that its `count` cases pass. What it gives then runs one case by
/// its name and returns the lines that the case prints.
pub(super) fn printed_cases(
    name: &str,
    module: &str,
    source: &str,
    count: usize,
) -> impl Fn(&str) -> String {
    let root = scratch(name);
    let file = write(&root, &format!("{module}.hgl"), source);
    let kept = root.join("build");
    let kept_at = argument(&kept);
    let output = hgl_in(
        &["test", &file, "--target", "hgraph", "--keep", &kept_at],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    assert!(
        stdout.contains(&format!(
            "executable cases: {count} passed, 0 failed, 0 not run\n"
        )),
        "{stdout}{stderr}"
    );

    let results = root.join("results");
    let module = module.to_owned();
    move |case| {
        let output = run_test_case(&kept, &results, &module, case);
        assert!(output.status.success(), "{case}: {}", text(&output.stderr));
        text(&output.stdout)
    }
}

/// Run one case directly so its process streams and result file can
/// be checked independently.
pub(super) fn run_test_case(
    kept: &Path,
    results: &Path,
    module: &str,
    case: &str,
) -> std::process::Output {
    let name = module.replace('.', "-");
    let executable = kept
        .join("bin")
        .join(format!("test-{name}{}", std::env::consts::EXE_SUFFIX));
    let mut run = Command::new(executable);
    run.arg(results).arg(format!("{module}::{case}"));
    if cfg!(windows) {
        let sdk = std::env::var_os("HGL_HGRAPH_SDK").unwrap();
        let deps = std::env::var_os("HGL_HGRAPH_DEPS").unwrap();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let libraries = [
            std::path::Path::new(&sdk).join("bin"),
            std::path::Path::new(&deps).join("bin"),
        ];
        run.env(
            "PATH",
            std::env::join_paths(libraries.into_iter().chain(std::env::split_paths(&path)))
                .unwrap(),
        );
    }
    run.output().unwrap()
}

/// The cases of `file` whose trace core has still to correct: those under
/// `[differences]` in `crates/hgl_hgraph/ci/unsupported_cases.toml`, the list
/// `hgl_build_tool check-core` holds core's suites to.
fn core_differences(file: &str) -> Vec<String> {
    include_str!("../../../hgl_hgraph/ci/unsupported_cases.toml")
        .lines()
        .skip_while(|line| *line != "[differences]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.trim().strip_prefix('"')?.strip_suffix("\","))
        .filter(|name| {
            let case = name.rsplit_once("::").unwrap().1;
            file.lines().any(|line| line == format!("test {case} {{"))
        })
        .map(str::to_owned)
        .collect()
}

/// DBG-1 to DBG-9: the value, graph and trigger candidates
/// write the lines Core records for its cases, byte for byte, outside the
/// host's records.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn value_debug_print_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("value-debug-print");
    let source = hgl_test_paths::fixture!("spec/hgl_core/tests/core_conformance/diagnostics.hgl");
    let file = write(&root, "diagnostics.hgl", source);
    let kept = root.join("build");
    let report = hgl_in(
        &[
            "test",
            &file,
            "--target",
            "hgraph",
            "--keep",
            &argument(&kept),
        ],
        &[],
        &[],
    );
    let stdout = text(&report.stdout);
    let different = core_differences(source);
    assert_eq!(
        report.status.success(),
        different.is_empty(),
        "{stdout}{}",
        text(&report.stderr)
    );
    // Core owns the file and adds cases to it: each one it declares passes,
    // but for those it has still to correct, which give another trace.
    let declared = source
        .lines()
        .filter(|line| line.starts_with("test ") && line.ends_with('{'))
        .count();
    assert_eq!(
        stdout.lines().last(),
        Some(
            format!(
                "executable cases: {} passed, {} failed, 0 not run",
                declared - different.len(),
                different.len()
            )
            .as_str()
        ),
        "{stdout}"
    );
    for name in &different {
        let row = format!("FAILED   executable  {name}");
        assert!(
            stdout
                .lines()
                .skip_while(|line| *line != row)
                .nth(1)
                .is_some_and(|line| line.contains(": the traces differ at ")),
            "{name} did not give another trace:\n{stdout}"
        );
    }
    // The count follows the file, so it does not see a case leave it. Core's
    // record of what each case writes names the cases, but for the one whose
    // line holds the wall-clock year, which is run by name below. The bytes
    // are the case's own, whole: a cycle that writes nothing adds none, and a
    // line that is missing, wrong or written twice fails (#1569).
    let record: serde_json::Value = serde_json::from_str(hgl_test_paths::fixture!(
        "spec/hgl_core/tests/core_conformance/run_output.json"
    ))
    .unwrap();
    let recorded: Vec<(&String, &serde_json::Value)> = record
        .as_object()
        .unwrap()
        .iter()
        .filter(|(name, _)| name.starts_with("core_conformance::debug_print_"))
        .filter(|(name, _)| !different.contains(name))
        .collect();
    assert!(!recorded.is_empty(), "Core records no `debug_print` case");
    let results = root.join("results");
    let run = |case: &str| {
        let output = run_test_case(&kept, &results, "core_conformance", case);
        assert!(output.status.success(), "{case}: {}", text(&output.stderr));
        let outcome = fs::read_to_string(&results).unwrap();
        assert_eq!(
            outcome.lines().collect::<Vec<_>>(),
            ["start 0", "passed 0"],
            "{case}"
        );
        (text(&output.stdout), text(&output.stderr))
    };
    for (name, streams) in recorded {
        let row = format!("passed   executable  {name}");
        assert!(
            stdout.lines().any(|line| line == row),
            "{name} did not pass:\n{stdout}"
        );
        // Each line of the record ends in one line feed.
        let bytes = |stream: &str| {
            let lines = streams[stream].as_array().unwrap();
            lines
                .iter()
                .map(|line| format!("{}\n", line.as_str().unwrap()))
                .collect::<String>()
        };
        let case = name.rsplit_once("::").unwrap().1;
        assert_eq!(run(case), (bytes("stdout"), bytes("stderr")), "{name}");
    }

    let (printed, errors) = run("debug_print_uses_explicit_marks_and_wall_time");
    assert!(errors.is_empty(), "{errors}");
    let year = printed
        .strip_prefix("*7\n7\nwall ")
        .and_then(|text| text.strip_suffix('\n'))
        .unwrap_or_else(|| panic!("{printed:?}"));
    assert!(
        year.len() == 4 && year.bytes().all(|byte| byte.is_ascii_digit()),
        "{printed:?}"
    );
}

/// FN-1, FN-19 and GEN-13: a forwarding body's const input keys its
/// instances only where the instance reads it at compile time: one
/// pattern with one argument shape is one body, and a label read only
/// at run time keys none.
#[cfg(feature = "nightly")]
#[test]
fn forwarded_const_inputs_key_instances_by_demand() {
    let root = scratch("forwarded-const-input-keys");
    let file = write(
        &root,
        "keys.hgl",
        r#"module forwarded_keys
const fn count<...As>(const label: str, args: ...As) -> str => label
const fn relay<...As>(const label: str, args: ...As) -> str => count(label, ...args)
const fn bang(s: str) -> str => s + "!"
const fn called<...As>(const label: str, f: const fn(str) -> str, args: ...As) -> str =>
    f(label) + count(label, ...args)
const fn show<...As>(const p: str, args: ...As) -> str => format(p, ...args)
test t {
    assert relay("x", 1) == "x"
    assert relay("y", 2) == "y"
    assert called("x", bang, 1) == "x!x"
    assert called("y", bang, 1) == "y!y"
    assert show("{:x}", 255) == "ff"
    assert show("{:x}", 16) == "10"
    assert show("<{}>", 1) == "<1>"
}
"#,
    );
    let output = root.join("cpp");
    let emitted = emit_format_program(&file, &output);
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
    let module = fs::read_to_string(output.join("modules/mod-forwarded_keys.cpp")).unwrap();
    let instances = |name: &str| {
        module
            .lines()
            .filter(|line| *line == format!("namespace i_::{name}_hgl"))
            .count()
    };
    // FN-17: what a function parameter is given is read when it runs.
    assert_eq!(
        [
            instances("count"),
            instances("relay"),
            instances("called"),
            instances("show")
        ],
        [1, 1, 1, 2],
        "{module}"
    );
}

/// FN-1, FN-17 and FN-19: a label read only at run time, given to a
/// callback beside forwarded packs, is written whatever its length; a
/// pack entry given to a generic relay of a forwarding body runs.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn runs_run_time_labels_and_relayed_entries_beside_packs() {
    if !sdk_named() {
        return;
    }
    let root = scratch("forwarded-run-time-labels");
    let long = "a".repeat(70_000);
    write(
        &root,
        "labels.hgl",
        &format!(
            r#"module forwarded_labels
const LONG: str = "{long}"
const fn bang(s: str) -> str => s + "!"
const fn count<...As>(const label: str, args: ...As) -> str => label
const fn relay<...As>(const label: str, f: const fn(str) -> str, args: ...As) -> str =>
    f(label) + count(label, ...args)
const fn logline<...As, ...Ks>(const fmt_str: str, args: ...As, kwargs: ...{{Ks}}) -> str
    => format(fmt_str, ...args, ...kwargs) + "\n"
const fn log_one<T>(const fmt_str: str, v: T) -> str => logline(fmt_str, v)
const fn first<...As>(const fmt_str: str, args: ...As) -> str => log_one(fmt_str, args[0])
test long_label {{ assert relay(LONG, bang, 1) == LONG + "!" + LONG }}
test relayed_entry {{ assert first("<{{:.1f}}>", 2.5, "x") == "<2.5>\n" }}
"#
        ),
    );
    super::fixtures::run(&root, false);
}

// FMT-6, FMT-9, UNIT-13, GEN-5: a helper-supplied clock needs a cycle,
// and its tick selects the graph formatter for the marked place.
const OPENING: &str = r#"module opening
const fn pat(s: str) -> str => s
const P: str = pat("{engine_time}")
fn opened() -> str => format(P)
const LABEL: str = pat("{engine_time:%H:%M} {} {engine_time:%S}")
fn labelled() -> str {
    let stamp = format(LABEL, 7)
    return format("at {*}", stamp)
}
fn escaped() -> str => format("{{engine_time}}")
test opening_time {
    assert eval{start: @2026-01-05T09:30:08Z} opened() == ["2026-01-05T09:30:08Z"]
    assert eval{start: @2026-01-05T10:20:03Z} labelled() == ["at *10:20 7 03"]
    assert eval escaped() == ["{engine_time}"]
}
"#;

#[test]
fn graph_clock_schedules_only_calls_that_need_a_cycle() {
    let root = scratch("opening-clock");
    let file = write(&root, "opening.hgl", OPENING);
    let target = root.join("cpp");
    let emitted = emit_format_program(&file, &target);
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
    let module = fs::read_to_string(target.join("modules/mod-opening.cpp")).unwrap();
    // FMT-2, FMT-9: the escaped place is literal, the repeated clock is read once.
    assert_eq!(
        module.matches("schedule_on_start = true").count(),
        2,
        "{module}"
    );
    assert_eq!(module.matches(".evaluation_time()").count(), 2, "{module}");
}

/// FMT-6, FMT-9: each graph uses its own start instant.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn graph_clock_at_start_runs_on_the_sdk() {
    if sdk_named() {
        let _ = printed_cases("opening-clock-sdk", "opening", OPENING, 1);
    }
}

/// TIME-9: the borrowed output supplies its previously published, typed
/// payload. The first cycle can render while that output is still invalid.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn graph_formatter_borrows_its_output_and_a_child() {
    if !sdk_named() {
        return;
    }
    let root = scratch("format-borrows-output-child");
    let file = write(
        &root,
        "borrowed.hgl",
        r#"module core part borrowed_formatting_test
fn render_output_history(values: list<i64, 2>) -> str {
    inject clock, out
    when valid(values) {
        return _format{not_valid: "_"}("{old}|{}", clock, values[1], old: out)
    }
}
test describe_previous {
    assert eval render_output_history(values: [[0, 1], [0, 2], [0, 4]]) == ["_|1", "_|1|2", "_|1|2|4"]
}
"#,
    );
    let core = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../spec/hgl_core/hgl");
    let output = hgl_in(
        &[
            "test",
            &argument(&core),
            &file,
            "--target",
            "hgraph",
            "--test-path",
            &file,
        ],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.contains("passed   executable  core::describe_previous"),
        "{stdout}"
    );
}
