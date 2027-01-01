//! Which enum a name stands for: the runtime library's, for core's own that
//! the library declares, and one the target writes for any other (TYPE-7).

use super::{fs, unlisted_natives::emitted};

/// TYPE-7: a program's enum is its own, though the library has a private one
/// of the name. Core's `ZeroPolicy` is still the library's.
#[test]
fn an_enum_of_a_program_is_not_a_private_one_of_the_library() {
    let unit = super::module(
        "module m
enum Action { go, stop }
enum Kind { first, second }
const fn action(kind: Kind) -> Action => if kind == .first { .go } else { .stop }
const fn divided(a: f64, b: f64) -> f64 => a /{zero: .nan} b
test named { assert action(.first) == .go && divided(1.0, 2.0) == 0.5 }
",
    );
    assert!(unit.contains("Action_hgl::go") && unit.contains("Kind_hgl::first"));
    assert!(!unit.contains("::hglrt::Action") && !unit.contains("::hglrt::Kind"));
    assert!(unit.contains("::hglrt::ZeroPolicy::nan"), "{unit}");
}

/// TST-1: an enum that a test of core declares is that test's, as the
/// `Action` of an example of core's `last_modified` is (#5341).
#[test]
fn an_enum_of_a_test_of_core_is_the_tests() {
    let (text, reported) = emitted(
        &[],
        "test acts {
    enum Action { go, stop }
    const fn next(action: Action) -> Action => if action == .go { .stop } else { .go }
    assert next(.go) == .stop
}",
        "module m\n",
        &[],
    );
    assert_eq!(reported, Vec::<String>::new());
    assert!(text.contains("// enum Action (TYPE-7)\nenum class "));
    assert!(!text.contains("::hglrt::Action"));
}

/// UNIT-12: a module takes no name that core exports. Where a core has no
/// public `Stream`, an enum of that name is still its declarer's, and not the
/// one that the library declares: a module's, one private to core, or one of
/// a test or of the test scope of core (TST-1).
#[test]
fn an_enum_with_a_listed_name_is_the_librarys_only_as_cores_own() {
    let renamed = [("Stream", "Sink")];
    let test = "test streams {
    enum Stream { out, err }
    assert Stream.out != Stream.err
}";
    let user = "module m
enum Stream { out, err }
test streams { assert Stream.out != Stream.err }
";
    let private = "enum Stream { up, down }
test streams { assert Stream.up != Stream.down }";
    let scope = "test {
    enum Stream { up, down }
    test streams { assert Stream.up != Stream.down }
}";
    let none = "module m\n";
    for (extra, user) in [("", user), (test, none), (private, none), (scope, none)] {
        let (text, reported) = emitted(&renamed, extra, user, &[]);
        assert_eq!(reported, Vec::<String>::new());
        assert!(text.contains("// enum Stream (TYPE-7)\nenum class "));
        assert!(!text.contains("::hglrt::Stream"));
    }
}

/// TYPE-7: the C++ compiler checks that each enum taken for the library's
/// stands in the library's own namespace, so an SDK fixture names them all.
#[test]
fn the_sdk_fixture_names_each_enum_of_the_library() {
    let fixture = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("../hgl_cli/tests/hgraph/fixtures/values/demo.library_enums.hgl");
    let fixture = fs::read_to_string(fixture).unwrap();
    let mut listed = 0;
    for (_, source) in hgl_analyser::CORE_FILES {
        for line in source.lines() {
            let Some(rest) = line.strip_prefix("export enum ") else {
                continue;
            };
            let name = rest.split(' ').next().unwrap();
            if hgl_hgraph::runtime::declares_enum(name) {
                listed += 1;
                assert!(fixture.contains(&format!("() -> {name} => .")), "{name}");
            }
        }
    }
    assert!(listed > 0);
}
