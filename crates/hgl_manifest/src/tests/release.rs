//! Releases (LIB-8, FND-12; item 5).

use super::manifest;
use crate::{Release, compiler_release};

fn release(text: &str) -> Release {
    Release::parse(text).expect("a release")
}

#[test]
fn releases_compare_number_by_number() {
    // LIB-8
    assert!(release("2026.12.10") > release("2026.12.9"));
    assert!(release("2027.1.1") > release("2026.12.99"));
    assert!(release("2026.12.9") == release("2026.12.9"));
}

#[test]
fn a_release_is_three_numbers() {
    // LIB-8
    for bad in [
        "2026.12",
        "2026.12.1.1",
        "2026.12.x",
        "2026..1",
        "2026.12.-1",
        "2026.07.1",
        "",
    ] {
        assert!(Release::parse(bad).is_err(), "{bad:?}");
    }
    assert_eq!(release("2026.12.7").to_string(), "2026.12.7");
}

#[test]
fn the_compiler_release_is_the_workspace_version() {
    // FND-12
    assert_eq!(compiler_release().to_string(), env!("CARGO_PKG_VERSION"));
}

#[test]
fn a_library_that_needs_a_later_compiler_is_told_by_one_function() {
    // FND-12
    let own = release("2026.12.7");
    let library = |compiler: &str| manifest(&format!("[library]\nname = \"a\"\n{compiler}"));
    assert!(library("compiler = \"2026.12.10\"").needs_later_compiler(&own));
    assert!(!library("compiler = \"2026.12.7\"").needs_later_compiler(&own));
    assert!(!library("compiler = \"2026.12.6\"").needs_later_compiler(&own));
    // No `compiler` key: used as given.
    assert!(!library("").needs_later_compiler(&own));
    // And two digits against one: 10 is later than 9.
    assert!(library("compiler = \"2026.12.10\"").needs_later_compiler(&release("2026.12.9")));
}

#[test]
fn a_month_outside_one_to_twelve_or_a_zero_count_is_refused_naming_the_key() {
    // LIB-8
    for bad in ["2026.13.0", "2026.13.1", "2026.0.1", "2026.12.0"] {
        let text = format!("[dependencies]\nstd = \"{bad}\"\n");
        let message = super::parse(&text).expect_err("refused").to_string();
        assert!(
            message.contains("`dependencies.std`") && message.contains(bad),
            "{message}"
        );
    }
    let message = super::parse("[library]\nname = \"a\"\ncompiler = \"2026.13.1\"\n")
        .expect_err("refused")
        .to_string();
    assert!(message.contains("`library.compiler`"), "{message}");
    assert!(Release::parse("2026.1.1").is_ok() && Release::parse("2026.12.1").is_ok());
}
