//! OPS-14. Check how hgraph emits a comparison of abstract parents.

use super::{hgl_in, scratch, text, write};

/// OPS-14: the hgraph target writes a call of core's native candidate for
/// two values typed as one abstract struct as the library's provider,
/// `hglrt::compare__S_S`, given the parent (NATIVE-7), and does not report
/// it as a candidate it does not write.
#[test]
fn the_abstract_parent_candidate_is_written_as_its_provider() {
    let root = scratch("parent-order-emit");
    write(
        &root,
        "audit.parent_order.hgl",
        hgl_test_paths::fixture!(
            "crates/hgl_cli/tests/hgraph/fixtures/full/types/audit.parent_order.hgl"
        ),
    );
    let out = root.join("out");
    let output = hgl_in(
        &[
            "emit",
            "--target",
            "hgraph",
            "--out",
            &out.display().to_string(),
            &root.display().to_string(),
        ],
        &[],
        &[],
    );
    assert!(
        output.status.success(),
        "{}{}",
        text(&output.stdout),
        text(&output.stderr)
    );
    let unit = std::fs::read_to_string(out.join("modules/mod-audit-parent_order.cpp"))
        .expect("the module's unit is written");
    assert!(
        unit.contains("return ::hglrt::compare__S_S<::hgl::audit_hgl::parent_order_hgl::m_::Leg_hgl>(lhs_hgl, rhs_hgl);"),
        "{unit}"
    );
}
