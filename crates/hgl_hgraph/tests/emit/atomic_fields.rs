//! The hgraph target's form for a struct's field of an atomic struct
//! (TYPE-9, #2433). The SDK case lives in `hgl_cli`'s `atomic_struct_dict`.

use super::emit_with;

/// TYPE-9, TIME-1, TIME-7: `atomic<Order>` in a struct is one endpoint of
/// the whole struct. It is set and read whole, and `q` is a member of the
/// value read, never a child endpoint, through a `let` too. A write of a
/// part of it is reported.
#[test]
fn a_field_of_an_atomic_struct_is_read_and_written_whole() {
    let emitted = emit_with(
        &[(
            "demo.held.hgl",
            concat!(
                "module demo.held\n",
                "struct Order { q: i64 }\n",
                "struct Held { tag: i64\n    order: atomic<Order> }\n",
                "fn assigned(v: i64) -> Held { inject out\n",
                "    when { out.order = Order(q: v) } }\n",
                "fn member(d: Held) -> i64 { when valid(d.order) { return d.order.q } }\n",
                "fn bound(d: Held) -> i64 { when valid(d.order) { let o = d.order\n",
                "    return o.q } }\n",
                "fn inside(v: i64) -> Held { inject out\n",
                "    when { out.order.q = v } }\n",
            ),
        )],
        &|_| true,
    );
    assert_eq!(
        emitted.reported,
        [
            "demo.held.hgl:11:12 the hgraph target does not write an assignment to a part of `out` yet"
        ]
    );
    let unit: String = emitted
        .output
        .files
        .iter()
        .filter(|file| file.path.starts_with("modules/mod-demo-held"))
        .map(|file| file.text.as_str())
        .collect();
    for written in [
        "::hglrt::publish(::hglrt::child<1>(out_), ",
        "(::hglrt::checked_whole(::hglrt::child<1>(d_hgl))).q_hgl",
        "(::hglrt::read_bound_child(::hglrt::checked_whole<::hglrt::read_as::result>(o_hgl(",
    ] {
        assert!(unit.contains(written), "no `{written}` in\n{unit}");
    }
    assert!(!unit.contains("::hglrt::child<0>("), "{unit}");
}
