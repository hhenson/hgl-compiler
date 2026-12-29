//! HGraph reports unsupported mesh asks at their source sites (MESH-1).

use super::{CALLABLE_LIMITS, analysed, emit, provides, transpile_for};

/// MESH-1: the declaration needs no wiring until there is an ask.
#[test]
fn a_mesh_ask_is_declined_at_the_call() {
    let made = emit(&[(
        "m.hgl",
        "module m
mesh price(id: i64) -> result<i64, error>
fn quote(id: i64) -> result<i64, error> =>
    price(id)
",
    )]);
    assert!(
        made.reported
            .iter()
            .any(|report| report.contains("m.hgl:4:") && report.contains("mesh")),
        "{:?}",
        made.reported
    );
}

/// MESH-1.5, MESH-9: the mapped ask is at the function reference,
/// including when the mesh carries its own configuration.
#[test]
fn a_configured_mesh_is_declined_at_the_map_callback() {
    let source = r#"module m
mesh price{rate: f64 = 0.0}(id: str) -> result<f64, error>
fn quotes(ids: list<str>) -> list<result<f64, error>> =>
    map(price{rate: 0.02}, ids)
"#;
    let (_, program, mut diagnostics) = analysed(&[("m.hgl", source)]);
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let _ = transpile_for(&lowered, &provides, None, &mut diagnostics);
    let start = source.find("price{rate: 0.02}").unwrap();
    assert!(
        diagnostics.as_slice().iter().any(|report| {
            report.code.as_str() == "target.unsupported"
                && report.primary.span.start as usize == start
                && report.message.contains("mesh")
        }),
        "{:?}",
        diagnostics.as_slice()
    );
}
