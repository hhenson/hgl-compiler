//! C++ emission of guarded nullable reads in graph Boolean operands.

use super::emit_with;

/// EXPR-6, ERR-12, CTRL-14: a read under a field can be selected.
/// A write in that same operand, including through a var parameter (FN-15),
/// cannot be made conditional.
#[test]
fn guarded_projections_and_writes_in_graph_operands() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
struct Quote { bid: i64 }
fn above(q: Quote?) -> bool => q != null && q.bid > 3
fn change(x: i64?, c: i64) -> bool {
    var y = c
    return x != null && ({
        y = c + 1
        x > y
    })
}
fn change_field(x: i64?, q: Quote) -> bool {
    var y = q
    return x == null || ({
        y.bid = q.bid + 1
        x > y.bid
    })
}
const fn mark(var flag: bool) -> bool {
    flag = true
    return true
}
fn write_through_call(q: Quote?) -> bool {
    var flag = false
    return q != null && ({
        let seen = mark(flag)
        seen && q.bid > 3
    })
}
test projection { assert eval above(q: [null, Quote(bid: 5)]) == [false, true] }
test var_call { assert eval write_through_call(q: [Quote(bid: 5)]) == [true] }
test rebind { assert eval change(x: [5], c: [1]) == [true] }
test write_field { assert eval change_field(x: [5], q: [Quote(bid: 1)]) == [true] }
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("projection"), None);
    for name in ["rebind", "write_field", "var_call"] {
        let reason = emitted.blocked(name).expect("the write prevents selection");
        assert!(
            reason.contains("assignment in a Boolean operand"),
            "{reason}"
        );
    }
}
