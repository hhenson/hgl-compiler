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
fn change(c: i64, x: i64?) -> bool {
    var y = c
    return x != null && ({
        y = c + 1
        x > y
    })
}
fn change_field(q: Quote, x: i64?) -> bool {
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
test rebind { assert eval change(c: [1], x: [5]) == [true] }
test write_field { assert eval change_field(q: [Quote(bid: 1)], x: [5]) == [true] }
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

/// TYPE-9, TIME-9, GEN-21h (#3935): a field, a position and a slice of a nullable
/// connection are selected from it, as those of a plain one are. None makes a
/// node, and nothing evaluates.
#[test]
fn a_part_of_a_nullable_connection_makes_no_node() {
    let program = concat!(
        "module m\n",
        "struct Quote {\n    bid: i64\n    name: str\n}\n",
        "fn field(quote: Quote?) -> str => quote.name\n",
        "fn direct(row: tuple<i64, str, i64>?) -> str => row[1]\n",
        "fn sliced(row: tuple<i64, str, i64>?) -> tuple<str, i64> => row[1:]\n",
        "fn proved(quote: Quote?) -> i64 => if quote != null { quote.bid } else { 0 }\n",
    );
    let emitted = emit_with(&[("m.hgl", program)], &hgl_hgraph::runtime::provides);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let files = &emitted.output.files;
    let unit = files.iter().find(|file| file.path == "modules/mod-m.cpp");
    let unit = &unit.expect("the module").text;
    for selected in [
        "::hglrt::held_port(quote_hgl)",
        "::hglrt::held_port(row_hgl)",
    ] {
        assert!(unit.contains(selected), "{selected} in\n{unit}");
    }
    for made in ["ProjectNullablePayload", "static void eval("] {
        assert!(!unit.contains(made), "{made} in\n{unit}");
    }
}
