//! Runs the hidden `hgl dump-lowered`, the printed form of what lowering
//! gives a target (#1949).

mod common;

use common::{argument, hgl, scratch, text, write};

/// Two runs over one program print the same text, which holds each
/// instance lowering makes with its suffix and signature (GEN-2, GEN-8),
/// and then the reader variants.
#[test]
fn the_dump_is_deterministic_and_names_each_instance() {
    let root = scratch("lowered");
    write(
        &root,
        "app.hgl",
        concat!(
            "module app\n",
            "const fn twice<T>(value: T) -> T => value\n",
            "const fn four() -> i64 => twice(2) + twice(2)\n",
            "instantiate twice<str>\n",
        ),
    );
    let first = hgl(&["dump-lowered", &argument(&root)]);
    let second = hgl(&["dump-lowered", &argument(&root)]);
    assert_eq!(text(&first.stderr), "");
    assert_eq!(first.status.code(), Some(0));
    assert_eq!(first.stdout, second.stdout);
    let dump = text(&first.stdout);
    assert!(dump.starts_with("=== instances "), "{dump}");
    // In suffix order: the call's instance, then `instantiate`'s.
    let i64_at = dump.find("    \"i64\"\n").expect("the i64 instance");
    let str_at = dump.find("    \"str\"\n").expect("the str instance");
    assert!(i64_at < str_at, "{dump}");
    assert!(dump.contains(" `twice` @"), "{dump}");
    assert!(dump.contains("\n=== readers\n"), "{dump}");
    let (_, graphs) = dump.split_once("\n=== graphs ").expect("graphs");
    assert!(graphs.contains("\n=== nodes "), "{dump}");
}

/// FN-11, FN-12: a list of pairs is admitted with an invalid position, so
/// its check is not named `all_valid`. A scalar input has no such check.
#[test]
fn a_lifted_input_names_its_recursive_admission() {
    let root = scratch("lowered-admission");
    write(
        &root,
        "app.hgl",
        concat!(
            "module app\n",
            "const fn first(pairs: list<tuple<i64, i64>>) -> i64 => pairs[0][0]\n",
            "const fn same(value: i64) -> i64 => value\n",
            "fn firsts(pairs: list<tuple<i64, i64>>) -> i64 => first(pairs)\n",
            "fn plain(value: i64) -> i64 => same(value)\n",
        ),
    );
    let dumped = hgl(&["dump-lowered", &argument(&root)]);
    assert_eq!(text(&dumped.stderr), "");
    let dump = text(&dumped.stdout);
    assert_eq!(dump.matches(" recursive_admission").count(), 1, "{dump}");
    assert!(!dump.contains(" all_valid"), "{dump}");
}

/// CTRL-5: a graph whose loop returns is written out up to the command's
/// limit, which may be raised past the default.
#[test]
fn the_limit_of_returning_passes_is_the_commands() {
    let root = scratch("lowered-passes");
    write(
        &root,
        "app.hgl",
        concat!(
            "module app\n",
            "fn found(key: bool) -> i64 {\n",
            "    for item in 0..<300 { if key { return item } }\n",
            "    return 0\n",
            "}\n",
        ),
    );
    let root = argument(&root);
    let refused = |limit: &[&str]| {
        let dumped = hgl(&[&["dump-lowered", root.as_str()], limit].concat());
        assert_eq!(text(&dumped.stderr), "");
        assert_eq!(dumped.status.code(), Some(0));
        text(&dumped.stdout).contains("unwritten(PASS_EXPANSION_LIMIT")
    };
    assert!(refused(&[]));
    assert!(refused(&["--returning-passes-limit", "299"]));
    assert!(!refused(&["--returning-passes-limit", "300"]));
}

/// FN-17, CTRL-5: the cheat sheet's source is within the default limits, and
/// past the ones that its comments and its rows say it is past.
#[test]
fn the_cheat_sheets_limits_are_as_it_says() {
    let sheet = common::workspace().join("docs/cheat-sheet/limits.hgl");
    let source = std::fs::read_to_string(&sheet).unwrap();
    let sheet = argument(&sheet);
    let dump = |limit: &[&str]| {
        let dumped = hgl(&[&["dump-lowered", sheet.as_str()], limit].concat());
        assert_eq!(dumped.status.code(), Some(0), "{}", text(&dumped.stderr));
        text(&dumped.stdout)
    };
    let usual = dump(&[]);
    assert!(!usual.contains("unwritten(PASS_EXPANSION_LIMIT"), "{usual}");
    let (option, past) = ("--returning-passes-limit", "2");
    assert!(source.contains(&format!("hgl check {option} {past}")));
    let passes = dump(&[option, past]);
    assert!(
        passes.contains("unwritten(PASS_EXPANSION_LIMIT"),
        "{passes}"
    );
    // One node is too few for any instance, and for all of them.
    for option in ["--instance-size-limit", "--instance-total-limit"] {
        assert!(source.contains(&format!("hgl check {option} 1")));
        assert_ne!(dump(&[option, "1"]), usual, "{option}");
    }
    // FN-17: the first request is past this, and the later one still fits.
    let (option, total) = ("--instance-total-limit", "10");
    assert!(source.contains(&format!("hgl check {option} {total}")));
    let made = |limit: &[&str]| {
        let dumped = hgl(&[&["dump-typed-bodies", sheet.as_str()], limit].concat());
        assert_eq!(dumped.status.code(), Some(0), "{}", text(&dumped.stderr));
        let dumped = text(&dumped.stdout);
        ["applied_four_times", "applied"].map(|name| {
            (dumped.lines()).any(|line| {
                line.starts_with("--- sheet.limits concrete ")
                    && line.contains(&format!(" `{name}` @"))
            })
        })
    };
    assert_eq!(made(&[]), [true, true]);
    assert_eq!(made(&[option, total]), [false, true]);
    // The program has no instance near these.
    for option in ["--instance-depth-limit 512", "--instance-growth-limit 64"] {
        assert!(source.contains(&format!("hgl check {option}")));
        let option: Vec<_> = option.split(' ').collect();
        assert_eq!(dump(&option), usual, "{option:?}");
    }
}

/// A program with errors is not lowered: the dump is empty and the
/// command exits as `hgl check` does.
#[test]
fn a_rejected_program_is_not_lowered() {
    let root = scratch("lowered-rejected");
    write(
        &root,
        "app.hgl",
        "module app\nconst fn bad() -> i64 => \"no\"\n",
    );
    let dumped = hgl(&["dump-lowered", &argument(&root)]);
    assert_eq!(text(&dumped.stdout), "");
    assert_ne!(dumped.status.code(), Some(0));
}

/// A program whose `+` of two `Money` gives another type, so an instance for
/// `Money` that compares a sum with a `Money` rejects. The `==` of its `Held`
/// is one. The analyser's test of structural comparisons reads it too.
const HELD: &str = hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/m.part_equality.hgl");

/// After [`HELD`], a struct that core compares by the `==` of its field.
const PAIR: &str = "struct Pair { held: Held<Money> }\n";

/// GEN-7, OPS-2: check the rejection at the call that makes the instance
/// and return the diagnostic so callers can also check its related labels.
fn rejected_instance(root: &std::path::Path, command: &str, at: &str) -> String {
    let output = hgl(&[command, &argument(root)]);
    let errors = text(&output.stderr);
    assert!(
        errors.contains("operator/operator.no_candidate"),
        "{errors}"
    );
    assert!(errors.contains(at), "{errors}");
    assert_ne!(output.status.code(), Some(0));
    if command == "dump-lowered" {
        assert_eq!(text(&output.stdout), "");
    }
    errors
}

/// GEN-7, GEN-8, OPS-2: the checks alone reject the instance that an
/// `instantiate` or a structural `==` asks for, where it is asked for.
#[test]
fn the_checks_reject_a_requested_and_a_compared_instance() {
    let requested = "\
const fn summed<T>(value: T, zero: T) -> T
    requires add_(T, T)
=> {
    let s = value + zero == value
    value
}
instantiate summed<Money>
";
    let compared = format!(
        "{PAIR}{}",
        "\
test compares_it {
    let pair = Pair(held: Held<Money>(value: Money(cents: 1)))
    assert pair == pair
}
"
    );
    for (name, body, at) in [
        ("requested-instance", requested, "m.hgl:18:13"),
        ("compared-instance", compared.as_str(), "m.hgl:15:12"),
    ] {
        let root = scratch(name);
        write(&root, "m.hgl", &format!("{HELD}{body}"));
        for command in ["check", "dump-typed-bodies"] {
            rejected_instance(&root, command, at);
        }
    }
}

/// GEN-7, GEN-16, OPS-2: the required comparison calls the equality
/// of the field. The analyser rejects its instance at the call of same.
#[test]
fn a_required_structural_comparison_rejects_before_lowering() {
    let root = scratch("required-instance-rejected");
    let entry = "\
const fn same<T>(a: T, b: T) -> bool requires eq_(T, T) => a == b
const fn compares_it(pair: Pair) -> bool => same(pair, pair)
";
    write(&root, "m.hgl", &format!("{HELD}{PAIR}{entry}"));
    for command in ["check", "dump-typed-bodies", "dump-lowered"] {
        let errors = rejected_instance(&root, command, "m.hgl:14:45");
        assert!(
            errors.contains("the instance's body rejects here"),
            "{errors}"
        );
    }
}
