//! Guards on the entries of a pack, and the reads each one admits.

use super::NONE;
use crate::common::module;

/// FN-19, TIME-1 and TIME-4: validity facts name the selected entry.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn temporal_pack_guards_do_not_admit_unselected_payloads() {
    for (source, hint) in [
        (
            "fn read(items: ...i64) -> i64 {\n\
             when valid(items[0]) { return items[1] }\n\
             }",
            "if valid(items[1])",
        ),
        (
            "fn read<...As>(items: ...{As}) -> i64 {\n\
             when valid(items[\"left\"]) { return items[\"right\"] }\n\
             }",
            "if valid(items[\"right\"])",
        ),
        (
            "fn read(items: ...i64) -> i64 {\n\
             when modified(items[0], items[1]) && valid([]) { return items[0] }\n\
             }",
            "if valid(items[0])",
        ),
        (
            "fn read(tick: signal, items: ...i64) -> i64 {\n\
             when modified(tick) && valid([]) { return items[0] }\n\
             }",
            "if valid(items[0])",
        ),
        // TIME-7: returned at once, the entry would be passed on.
        (
            "fn read(items: ...list<i64, 2>) -> list<i64, 2> {\n\
             when valid(items[0]) { var held = items[0]\nreturn held }\n\
             }",
            "when all_valid(items[0])",
        ),
        (
            "fn read(items: ...list<i64, 2>) -> list<i64, 2> {\n\
             when valid(items[0]) { return items[1] }\n\
             }",
            "if valid(items[1])",
        ),
        (
            "fn choose<const Key: i64>(items: ...i64) -> i64 {\n\
             when valid(items[Key]) { return items[0] }\n\
             }\n\
             fn read(a: i64, b: i64) -> i64 => choose<1>(a, b)",
            "if valid(items[0])",
        ),
    ] {
        let checked = module(source);
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "phase/payload.unguarded");
        assert!(checked.report.contains(hint), "{}", checked.report);
    }
}

/// FN-19, TIME-4 and TIME-7: a fixed-list entry returned to a result of its
/// type is passed on, and its own `valid` admits that.
#[test]
fn an_entry_passed_on_needs_its_own_guard_alone() {
    let checked = module(
        "fn read(items: ...list<i64, 2>) -> list<i64, 2> {\n\
         when valid(items[0]) { return items[0] }\n\
         }",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7 and TIME-1: the actual key must admit the read in the instance.
#[test]
fn deferred_all_valid_does_not_admit_another_pack_entry() {
    for handler in [
        "when all_valid(items[K]) { return items[0][0] }",
        "when valid([]) { if all_valid(items[K]) { return items[0][0] } }",
    ] {
        let checked = module(&format!(
            "fn read<const K: i64>(items: ...list<i64, 2>) -> i64 {{\n\
             {handler}\n\
             }}\n\
             fn wrong(first: list<i64, 2>, other: list<i64, 2>) -> i64 => read<1>(first, other)"
        ));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "phase/payload.unguarded");
        assert!(
            checked.report.contains("read<1>(first, other)"),
            "{}",
            checked.report
        );
    }
}

/// TIME-5 and TIME-9: a packed input has the ordinary lifecycle and
/// a scalar fails the same all-valid shape check as a direct input.
#[test]
fn temporal_pack_endpoints_keep_shape_and_lifecycle_checks() {
    let checked = module(
        r#"fn manage(items: ...i64) -> i64 {
    start { let active = is_active(items[0]) }
    when all_valid(items[0]) { return 1 }
    stop {
        activate(items[0])
        passivate(items[0])
    }
}"#,
    );
    let codes: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        codes,
        [
            "phase/input.lifecycle",
            "phase/endpoint.argument",
            "phase/input.lifecycle",
            "phase/input.lifecycle",
        ],
        "{}",
        checked.report,
    );
}

/// TIME-9 and GEN-7: a written type must still match the fitted endpoint.
#[test]
fn packed_activity_checks_its_written_endpoint_type() {
    let checked = module(
        r#"fn selected<...As>(items: ...As) -> bool {
    when modified(items[0]) && valid([]) { return is_active<str>(items[0]) }
}
fn probe(input: i64) -> bool => selected(input)"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
    assert!(
        checked.report.contains("selected(input)"),
        "{}",
        checked.report
    );
}

/// GEN-7, TIME-4 and TIME-5: the declaration checks an unfitted entry's
/// admission even when there are no calls to read its body again.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn an_uncalled_pack_declaration_checks_a_projected_entrys_admission() {
    for (source, rule) in [
        (
            r#"fn read<...As>(items: ...As) -> i64 {
    when valid([]) { return items[0][1] }
}"#,
            "TIME-4",
        ),
        (
            r#"fn read<...As>(items: ...As) -> i64 {
    state seen: i64 = 0
    when valid([]) { return 1 }
    stop { seen = items[0][1] }
}"#,
            "TIME-5",
        ),
        (
            r#"fn read<...As>(items: ...As) -> i64 {
    when modified(items[1]) && valid([]) { return items[0].bid }
}"#,
            "TIME-4",
        ),
        (
            r#"fn read<...As>(items: ...As) -> i64 {
    when valid([]) {
        if modified(items[1][0]) { return items[0][0] }
    }
}"#,
            "TIME-4",
        ),
    ] {
        let checked = module(source);
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "phase/payload.unguarded");
        assert!(checked.report.contains(rule), "{}", checked.report);
        assert!(checked.report.contains("`items[0]`"), "{}", checked.report);
    }
}

/// TIME-1, GEN-7 (#806): a guard on one child of an unfitted entry admits
/// that child alone. No shape admits its sibling, so the declaration
/// rejects the read with no call of it.
#[test]
fn a_guard_on_an_unfitted_child_admits_no_sibling() {
    let checked = module(
        r#"fn listed<...As>(items: ...As) -> i64 {
    when valid([]) {
        if valid(items[0][0]) { return items[0][1] }
        return 0
    }
}
fn stopped<...As>(items: ...As) -> i64 {
    state seen: i64 = 0
    when valid([]) { return 1 }
    stop { if valid(items[0][0]) { seen = items[0][1] } }
}
fn field<...As>(items: ...{As}) -> i64 {
    when valid(items["q"].bid) && valid([]) { return items["q"].ask }
}
fn admitted<...As>(items: ...As) -> i64 {
    when {
        if valid(items[0][0]) { return items[0][1] }
        return 0
    }
}
fn nested<...As>(items: ...As) -> i64 {
    when valid([]) {
        if valid(items[0]["a"][0]) { return items[0]["b"][0] }
        return 0
    }
}
fn running<...As>(at: i64, items: ...As) -> i64 {
    when valid(at) {
        if valid(items[0][at]) { return items[0][1] }
        return 0
    }
}"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:40 phase/payload.unguarded TIME-1",
            "m.hgl:11:43 phase/payload.unguarded TIME-1",
            "m.hgl:14:54 phase/payload.unguarded TIME-1",
            "m.hgl:18:40 phase/payload.unguarded TIME-1",
            "m.hgl:24:45 phase/payload.unguarded TIME-1",
            "m.hgl:30:41 phase/payload.unguarded TIME-1",
        ],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("`items[0][1]` may not be valid"),
        "{}",
        checked.report
    );
}

/// GEN-19b, GEN-8c, TIME-1: under a guard on a child of an unfitted entry
/// the written member read is judged as the dot is. A name each instance
/// gives can be the guarded child's, so its instance judges it.
#[test]
fn a_guard_on_an_unfitted_child_judges_a_written_member_read() {
    let checked = module(
        r#"struct Quote {
    bid: i64
    ask: i64
}
fn same<...As>(items: ...{As}) -> i64 {
    when valid(items["q"].bid) && valid([]) { return getattr_(items["q"], "bid") }
}
fn other<...As>(items: ...{As}) -> i64 {
    when valid(items["q"].bid) && valid([]) { return getattr_(items["q"], "ask") }
}
fn named<const f: str, ...As>(items: ...{As}) -> i64 {
    when valid(items["q"].bid) && valid([]) { return getattr_(items["q"], f) }
}
fn wired(x: Quote) -> i64 => named<"bid">(q: x)"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:54 phase/payload.unguarded TIME-1"],
        "{}",
        checked.report
    );
}

/// TIME-1, TIME-4 and GEN-7 (#806): each form of guard an instance accepts
/// is accepted where it is declared, with a call of it and with none. An
/// atomic entry has no child, so its element needs no guard of its own.
#[test]
fn a_guard_on_an_unfitted_child_is_accepted_with_and_without_a_call() {
    let declared = r#"struct Quote {
    bid: i64
    ask: i64
}
fn headed<...As>(items: ...As) -> i64 {
    when valid(items[0][0]) && valid([]) { return items[0][0] }
}
fn tested<...As>(items: ...As) -> i64 {
    when valid([]) {
        if valid(items[0][0]) { return items[0][0] }
        return 0
    }
}
fn nested<...As>(items: ...As) -> i64 {
    when all_valid(items[0][0]) && valid([]) { return items[0][0][1] }
}
fn stopped<...As>(items: ...As) -> i64 {
    state seen: i64 = 0
    when valid([]) { return 1 }
    stop { if valid(items[0][0]) { seen = items[0][0] } }
}
fn field<...As>(items: ...{As}) -> i64 {
    when valid([]) {
        if valid(items["q"].bid) { return items["q"].bid }
        return 0
    }
}
fn both<...As>(items: ...As) -> i64 {
    when valid([]) {
        if valid(items[0][0]) && valid(items[0][1]) { return items[0][0] + items[0][1] }
        return 0
    }
}
fn all<...As>(items: ...As) -> i64 {
    when valid([]) {
        if valid(items[0][0]) && all_valid(items[0]) { return items[0][1] }
        return 0
    }
}
fn running<...As>(at: i64, items: ...As) -> i64 {
    when valid(at) {
        if valid(items[0][0]) { return items[0][at] }
        return 0
    }
}
fn keyed<const K: i64, ...As>(items: ...As) -> i64 {
    when valid([]) {
        if valid(items[0][K]) { return items[0][1] }
        return 0
    }
}
fn computed<...As>(items: ...As) -> i64 {
    when valid([]) {
        if valid(items[0][2 - 1]) { return items[0][1] }
        return 0
    }
}
fn bound<...As>(items: ...As) -> i64 {
    when valid([]) {
        if valid(items[0][0][1]) {
            let row = items[0][0]
            return row[1]
        }
        return 0
    }
}
fn whole<...As>(items: ...As) -> i64 {
    when { return items[0][0] }
}
"#;
    let calls = r#"fn c1(x: list<i64>) -> i64 => headed(x)
fn c2(x: list<i64>) -> i64 => tested(x)
fn c3(x: list<list<i64, 2>>) -> i64 => nested(x)
fn c4(x: list<i64>) -> i64 => stopped(x)
fn c5(x: Quote) -> i64 => field(q: x)
fn c6(x: list<i64, 2>) -> i64 => both(x)
fn c7(x: list<i64, 2>) -> i64 => all(x)
fn c8(at: i64, x: list<i64, 2>) -> i64 => running(at, x)
fn c9(x: list<i64, 2>) -> i64 => keyed<1>(x)
fn c10(x: list<i64, 2>) -> i64 => computed(x)
fn c11(x: list<list<i64, 2>, 2>) -> i64 => bound(x)
fn c12(x: atomic<list<i64>>) -> i64 => whole(x)
"#;
    for source in [declared.to_string(), format!("{declared}{calls}")] {
        let checked = module(&source);
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
    }
}

/// EXPR-1, TIME-1 (#806): grouping changes neither the child a guard on an
/// unfitted entry names nor the one a read does.
#[test]
fn grouping_keeps_the_child_of_an_unfitted_guard() {
    let handler = |guard: &str, read: &str| {
        module(&format!(
            "fn read<...As>(items: ...{{As}}) -> i64 {{\n\
             when valid([]) {{\n\
             if {guard} {{ {read} }}\n\
             return 0\n\
             }}\n\
             }}"
        ))
    };
    for (guard, read) in [
        (r#"valid((items["q"].bid))"#, r#"return items["q"].bid"#),
        (r#"valid(items["q"].bid)"#, r#"return (items["q"].bid)"#),
        (r#"valid((items["q"])[0])"#, r#"return ((items["q"])[0])"#),
        (
            r#"valid(items["q"][0][1])"#,
            "let row = (items[\"q\"][0])\nreturn row[1]",
        ),
    ] {
        let checked = handler(guard, read);
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
    }
    for (guard, read) in [
        (r#"valid((items["q"].bid))"#, r#"return (items["q"].ask)"#),
        (r#"valid((items["q"][0]))"#, r#"return (items["q"][1])"#),
    ] {
        let checked = handler(guard, read);
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "phase/payload.unguarded");
    }
}

/// TIME-1, TIME-4, TIME-9 and GEN-7: the grouped body guard and the
/// nested collection guard survive until each entry has a shape.
#[test]
fn guards_on_unfitted_pack_children_admit_the_fitted_reads() {
    let checked = module(
        r#"fn read<...As>(trigger: bool, items: ...As) -> i64 {
    when modified(trigger) && valid([]) {
        if modified((items[0])[0]) { return (items[0])[0] }
    }
}
fn read_list(trigger: bool, values: list<i64>) -> i64 => read(trigger, values)

fn nested<...As>(items: ...As) -> i64 {
    when all_valid(items[0][0]) && valid([]) { return items[0][0][0] }
}
fn read_nested(values: list<list<i64>>) -> i64 => nested(values)"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TIME-5: even before fitting, `start` gives no input's child to a guard.
#[test]
fn a_deferred_pack_child_guard_in_start_reports_lifecycle() {
    let checked = module(
        r#"fn read<...As>(items: ...As) -> i64 {
    start { let ready = valid(items[0][0]) }
    when { return 1 }
}"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:25 phase/input.lifecycle TIME-5"],
        "{}",
        checked.report
    );
}

/// TIME-1, TIME-4, GEN-7a (#3605): naming an unfitted pack child for
/// its delta still requires admission at the declaration.
#[test]
fn an_unfitted_pack_child_delta_requires_admission() {
    let checked = module(
        r#"fn read<...Ts>(items: ...Ts) -> i64 {
    when valid([]) { return delta_value(items[0].bid) }
}"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:41 phase/payload.unguarded TIME-1"],
        "{}",
        checked.report
    );

    let checked = module(
        r#"fn read<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[0].bid) { let change = delta_value(items[0].bid) }
        return 0
    }
}"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TIME-1, TIME-4, TIME-9, TYPE-9, GEN-7a (#3605): if the two
/// selectors can agree, their joined guard still proves the parent is
/// a collection. Reading a sibling requires its own admission.
#[test]
fn a_deferred_selector_join_keeps_the_collection_shape() {
    let checked = module(
        r#"struct Quote { bid: i64
    ask: i64 }
struct Book { q: Quote }
fn read<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[K].q.bid) || valid(items[0].q.bid) { return items[K].q.ask }
    }
}"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "phase/payload.unguarded");
    assert_eq!(checked.findings[0].rule, "TIME-1");
    assert!(
        checked.report.contains("`items[K].q.ask`"),
        "{}",
        checked.report
    );
}

/// TIME-1, TIME-4, GEN-7a, GEN-7l/p (#3605): a conditional entry match
/// keeps the same field in a homogeneous or heterogeneous pack. Only
/// an instance where both alternatives guard that field admits it.
#[test]
fn a_deferred_selector_join_keeps_the_fixed_field_until_fitting() {
    for signature in [
        "<const K: i64>(qs: ...Quote)",
        "<const K: i64, ...Ts>(qs: ...Ts)",
    ] {
        let declared = format!(
            r#"struct Quote {{ bid: i64 }}
fn read{signature} -> i64 {{
    when valid([]) {{
        if valid(qs[K].bid) || valid(qs[1].bid) {{ return qs[1].bid }}
    }}
}}
"#
        );
        let checked = module(&declared);
        assert_eq!(checked.summary(), NONE, "{}", checked.report);

        let matching = "fn probe(a: Quote, b: Quote) -> i64 => read<1>(a, b)";
        let checked = module(&format!("{declared}{matching}"));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);

        let mismatching = "fn probe(a: Quote, b: Quote) -> i64 => read<0>(a, b)";
        let checked = module(&format!("{declared}{mismatching}"));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "phase/payload.unguarded");
        assert_eq!(checked.findings[0].rule, "TIME-1");
        assert!(
            checked.summary()[0].starts_with(&format!("m.hgl:{}:", declared.lines().count() + 2)),
            "{}",
            checked.report
        );
    }
}
