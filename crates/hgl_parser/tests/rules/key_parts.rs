//! Parser coverage of key parts on nested types and interface inputs.

use super::{Entry, declarations, rejected, statements};

/// TYPE-25.9, GEN-2b, GEN-40, SVC-42. A key can occupy a nested value position.
#[test]
fn key_parts_follow_only_key_positions_and_generic_arguments() {
    let tree =
        declarations("fn prices(x: dict<tuple<str, Bond? with key {type, .what.id,}>, i64>) {}");
    assert!(tree.contains("KeyedType[NullableType[NamedType"));
    declarations("fn f(x: set<list<result<dict<i64, Bond with key {.type}>, error>>>) {}");
    declarations("subscribe prices(key: atomic<Bond> with key {.id}) -> i64");
    declarations("mesh price(key: atomic<Bond> with key {type, .id}) -> result<f64, error>");
    // GEN-40: a candidate, a dispatch and a mesh's option do not take the parts.
    for head in [
        "impl fn price(key: atomic<Bond> with key {.id})",
        "dispatch price(key: atomic<Bond> with key {.id})",
        "mesh price{by: Bond with key {.id}}(key: str)",
    ] {
        rejected(
            Entry::Declarations,
            &format!("{head} -> result<f64, error>"),
        );
    }
    statements("let listed = members<Bond with key {.id}>(held)");
    for ty in [
        "Bond with key {.id}",
        "list<tuple<str, Bond with key {.id}>>",
        "dict<i64, Bond with key {.id}>",
        "set<Bond with key {}>",
        "set<Bond with key {id}>",
        "set<Bond with key {.what.}>",
    ] {
        rejected(Entry::Declarations, &format!("fn f(x: {ty}) {{}}"));
    }
}
