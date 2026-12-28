//! #4015: the default selection keeps every static check with its program.

use super::{Check, STATIC, packed_name, source_checks};

#[test]
fn all_static_checks_are_selected_once_in_their_own_programs() {
    let selected = source_checks(&[]).unwrap();
    let cases = |check: &Check| {
        let program = packed_name(check);
        check.tests.iter().map(move |name| (program.clone(), name))
    };
    let mut expected: Vec<_> = STATIC.iter().flat_map(cases).collect();
    let mut actual = Vec::new();
    for (package, checks) in selected {
        for check in checks {
            assert_eq!(check.krate, package);
            actual.extend(cases(&check));
        }
    }
    expected.sort();
    actual.sort();
    assert_eq!(actual, expected);
}
