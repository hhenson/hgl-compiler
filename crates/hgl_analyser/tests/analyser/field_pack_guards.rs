//! Analyser coverage for pack membership guards in struct field passes.

/// CTRL-16, GEN-7j: only the field passes selected by the concrete pack
/// keys and the current field name check the nested type-test branch.
#[test]
fn field_passes_select_negated_and_compound_pack_guards() {
    crate::common::as_annotated(
        "field_pack_guards.hgl",
        include_str!("fixtures/field_pack_guards.hgl"),
    );
}
