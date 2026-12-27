//! UNIT-1, UNIT-14: only complete header paths take part in assembly.

#[path = "analyser/common/mod.rs"]
mod common;

use common::{check, check_broken};

/// UNIT-1, UNIT-14: a missing identifier after a dot leaves the prefix
/// available to another file. Its declarations stay in their own scope.
#[test]
fn an_incomplete_path_does_not_claim_its_prefix() {
    let unnamed = "module my\nconst C: i64 = 1\n";
    let reserved = "module my.test\nconst A: i64 = 1\n";
    for (broken, valid, at) in [
        (reserved, unnamed, "a.hgl:1:11"),
        ("module my.9\n", unnamed, "a.hgl:1:11"),
        ("module my.", unnamed, "a.hgl:1:11"),
        // The named part would also clash with the first file's declaration.
        (
            reserved,
            "module my part x\nconst A: i64 = 1\n",
            "a.hgl:1:11",
        ),
        (reserved, "module my.other\n", "a.hgl:1:11"),
        ("application my.test\n", unnamed, "a.hgl:1:16"),
        // Recovery can resume after a missing segment and read the next name.
        ("module my..lib\n", "module my.lib\n", "a.hgl:1:11"),
        ("application my..lib\n", "module my.lib\n", "a.hgl:1:16"),
    ] {
        let checked = check_broken(&[("a.hgl", broken), ("c.hgl", valid)]);
        assert_eq!(checked.front_end_findings.len(), 1, "{}", checked.report);
        let error = &checked.front_end_findings[0];
        assert_eq!(error.code, "parse/syntax.expected_token");
        assert_eq!(error.at, at);
        assert!(checked.findings.is_empty(), "{}", checked.report);
        let modules = checked.modules();
        assert_eq!(modules.len(), 1);
        assert_eq!(modules[0].files.len(), 1);
        assert_eq!(
            checked.sources.file(modules[0].files[0].file).name(),
            "c.hgl"
        );
    }
}

/// UNIT-1, UNIT-11: an unfinished header cannot supply core. The sibling
/// can import core and use its prelude, and UNIT-10 still rejects unknown names.
#[test]
fn an_unfinished_core_path_keeps_imports_and_name_checks() {
    let checked = check_broken(&[
        ("broken.hgl", "module core .\n"),
        (
            "probe.hgl",
            "module probe\nuse core as c\nconst fn read(clock: Clock) -> i64 => missing\n",
        ),
    ]);
    assert_eq!(checked.front_end_findings.len(), 1, "{}", checked.report);
    assert_eq!(
        checked.front_end_findings[0].code,
        "parse/syntax.expected_token"
    );
    assert!(checked.core_supplied, "{}", checked.report);
    assert_eq!(
        checked.summary(),
        ["probe.hgl:3:39 name/name.unknown UNIT-10"],
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[0].primary, "missing");
}

/// UNIT-1, UNIT-14: complete paths still collide with the same path.
#[test]
fn complete_paths_still_report_duplicates() {
    for (first, other, expected) in [
        (
            "module my.lib",
            "module my.lib",
            "c.hgl:1:8 module/module.duplicate_unnamed UNIT-1",
        ),
        (
            "module my.lib part x",
            "module my.lib part x",
            "c.hgl:1:20 module/module.duplicate_part UNIT-1",
        ),
        (
            "module my.lib",
            "application my.lib",
            "c.hgl:1:13 module/application.duplicate_path UNIT-14",
        ),
    ] {
        let checked = check(&[("a.hgl", first), ("c.hgl", other)]);
        assert_eq!(checked.summary(), [expected], "{}", checked.report);
    }
}
