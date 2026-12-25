//! EXPR-7, EXPR-3, GEN-17a, FN-19, TIME-4 (hgl-compiler#2934): C++ emission
//! for negative indices on tuples, positional packs, guards, `state`, `out`,
//! and `atomic<tuple<...>>`.

use super::emit;

#[test]
fn negative_tuple_and_pack_indices_emit_non_negative_positions() {
    let emitted = emit(&[(
        "m.hgl",
        "module m
const fn swapped(pair: tuple<i64, str>) -> tuple<i64, str> {
    var next = pair
    next[-2] += 1
    next[-1] = \"b\"
    return next
}
const fn shifted(pair: tuple<i64, str>) -> i64 => pair[1 - 3]
fn name_of(price: f64, name: str) -> str => (price, name)[-1]
fn renamed(pair: tuple<i64, str>, name: str) -> tuple<i64, str> {
    var next = pair
    next[-1] = name
    return next
}
fn last_change(pair: tuple<i64, i64>) -> i64 {
    when modified(pair[-1]) { return pair[1] }
}
fn on_state(v: str) -> str {
    state seen: tuple<i64, str> = (0, \"\")
    when {
        seen[-1] = v
        return seen[-1]
    }
}
fn on_out(v: str) -> tuple<i64, str> {
    inject out
    when {
        out[-1] = v
    }
}
fn atomic_last(pair: atomic<tuple<i64, str>>) -> str => pair[-1]
const fn latest(values: ...i64) -> i64 => values[-1]
const fn run_latest() -> i64 => latest(4, 5)
",
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let module = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;

    // Value code tuple places and reads fold to non-negative positions.
    assert!(module.contains("::std::get<0>("), "{module}");
    assert!(module.contains("::std::get<1>("), "{module}");
    assert!(module.contains("::hglrt::tuple_position<0>("), "{module}");
    assert!(
        !module.contains("tuple_position<-") && !module.contains("std::get<-"),
        "negative tuple position leaked to C++:\n{module}"
    );
    // Node `out[-1] = v` and `modified(pair[-1])` use non-negative child<1>.
    assert!(module.contains("::hglrt::child<1>("), "{module}");
    assert!(
        !module.contains("::hglrt::child<-"),
        "negative child position leaked to C++:\n{module}"
    );
    // `name_of(price, name) => (price, name)[-1]` selects child port 1 (`name`).
    let compose = module
        .find("namespace n_::name_of_hgl")
        .unwrap_or_else(|| panic!("no `namespace n_::name_of_hgl`: {module}"));
    let compose_body = &module[compose..];
    let compose_body = &compose_body[..compose_body
        .find("\n}  // namespace n_::name_of_hgl")
        .unwrap_or(compose_body.len())];
    assert!(
        compose_body.contains("::hglrt::field_port<1>("),
        "{compose_body}"
    );
    // `atomic_last` projects position 1 of `atomic<tuple<i64, str>>`.
    assert!(
        module.contains("::hglrt::atomic_field<1, ::hgraph::TS<::hgraph::Str>>(wiring_, pair_hgl)"),
        "{module}"
    );
    // `latest(4, 5)` resolves `values[-1]` to the second positional pack slot.
    assert!(module.contains("return pack_0_1_hgl;"), "{module}");
}
