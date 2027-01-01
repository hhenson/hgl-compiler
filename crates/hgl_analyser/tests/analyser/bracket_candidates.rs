//! GEN-19, condition 5: brackets of a type that is none of the language's own
//! select a program's candidate of `getitem_`, as a call by name does (#1283).
//!
//! A source with `#!` comments says what is reported of each line, and
//! nothing else is (`common::marked`).

use super::common::{Checked, marked, selected, selected_in_instances};

/// Each function of `names` selects a candidate of `getitem_`, lifted or not,
/// and all that it selects is what the function `NAME_named` selects, which
/// writes the same read as a call by name.
#[track_caller]
fn assert_selects_as_named(checked: &Checked, names: &[&str]) {
    for name in names {
        let found = selected(checked, name);
        assert!(
            found.iter().any(|call| {
                let call = call.strip_prefix("lifted ").unwrap_or(call);
                call.starts_with("getitem_(")
            }),
            "{name}: {found:?}"
        );
        assert_eq!(found, selected(checked, &format!("{name}_named")), "{name}");
    }
}

/// GEN-19, GEN-5: the brackets select what the call by name selects, by the
/// key's type and where the key takes its type from the candidate. A
/// constant expression is value code too (GEN-19a).
#[test]
fn brackets_select_what_the_call_by_name_selects() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
enum Side { buy, sell }
struct Track { points: list<f64> }
struct Book { bid: f64 }
impl const fn getitem_(container: Track, key: i64) -> f64 => container.points[key]
impl const fn getitem_(container: Track, key: str) -> i64 => len(key)
impl const fn getitem_(container: Book, key: Side) -> f64 => container.bid
const TRACK: Track = Track(points: [1.5, 2.5])
const FIRST: f64 = TRACK[0]
const FIRST_NAMED: f64 = getitem_(TRACK, 0)
const fn number(track: Track) -> f64 => track[0]
const fn number_named(track: Track) -> f64 => getitem_(track, 0)
const fn text(track: Track) -> i64 => track["a"]
const fn text_named(track: Track) -> i64 => getitem_(track, "a")
const fn placed(book: Book) -> f64 => book[.buy]
const fn placed_named(book: Book) -> f64 => getitem_(book, .buy)
const fn maybe(track: Track?) -> f64 => track[0]
const fn maybe_named(track: Track?) -> f64 => getitem_(track, 0)
const fn nested(tracks: list<Track>) -> f64 => tracks[1][-1] + 1.0
"#,
    )]);
    assert_selects_as_named(&checked, &["number", "text", "placed", "maybe"]);
    let nested = selected(&checked, "nested");
    assert!(nested.contains(&"getitem_(Track, i64)".to_string()));
}

/// GEN-2, GEN-2e, GEN-5: a container or a key that takes its type from its
/// place takes it from the candidate, as an argument of the call by name does:
/// `.buy`, a constructor with one in it, and an operator's call whose result
/// only its place says.
#[test]
fn operands_typed_by_the_candidate_select_as_in_the_call_by_name() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
enum Side { buy, sell }
struct Box<T> { value: T }
struct Track { points: list<f64> }
struct Tape { size: i64 }
impl const fn getitem_(container: Side, key: i64) -> i64 => key
impl const fn getitem_(container: Box<Side>, key: i64) -> str => "box"
impl const fn getitem_(container: Track, key: i64) -> f64 => container.points[key]
impl const fn getitem_(container: Tape, key: Box<Side>) -> i64 => container.size
operator chosen<R>() -> R
impl const fn chosen() -> i64 => 0
impl const fn chosen() -> f64 => 8.0
const fn implied() -> i64 => (.buy)[0]
const fn implied_named() -> i64 => getitem_(.buy, 0)
const fn built() -> str => Box(value: .buy)[0]
const fn built_named() -> str => getitem_(Box(value: .buy), 0)
const fn nested(track: Track) -> f64 => track[chosen()]
const fn nested_named(track: Track) -> f64 => getitem_(track, chosen())
const fn built_key(tape: Tape) -> i64 => tape[Box(value: .buy)]
const fn built_key_named(tape: Tape) -> i64 => getitem_(tape, Box(value: .buy))
fn lifted(tape: atomic<Tape>) -> i64 => tape[Box(value: .buy)]
fn lifted_named(tape: atomic<Tape>) -> i64 => getitem_(tape, Box(value: .buy))
const fn a_list() -> i64 => [1, 2][0]
const fn unfit(track: Track) -> f64 => track[.buy] #! operator/operator.no_candidate GEN-19
"#,
    )]);
    assert_selects_as_named(
        &checked,
        &["implied", "built", "nested", "built_key", "lifted"],
    );
    assert!(selected(&checked, "a_list").is_empty());
}

/// GEN-19a, FN-6: in composition the brackets select the temporal candidate,
/// or lift the value one where the type declares no other. A hook reads the
/// container whole (TIME-1).
#[test]
fn brackets_of_a_connection_select_what_the_call_by_name_selects() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
struct Track { points: list<f64> }
struct Dual { offset: i64 }
impl const fn getitem_(container: Track, key: i64) -> f64 => container.points[key]
impl const fn getitem_(container: Dual, key: i64) -> i64 => container.offset + key
impl fn getitem_(container: Dual, key: i64) -> i64 => key
fn lifted(track: Track, key: i64) -> f64 => track[key]
fn lifted_named(track: Track, key: i64) -> f64 => getitem_(track, key)
fn whole(track: atomic<Track>) -> f64 => track[0]
fn whole_named(track: atomic<Track>) -> f64 => getitem_(track, 0)
fn dual(box: Dual, key: i64) -> i64 => box[key]
fn dual_named(box: Dual, key: i64) -> i64 => getitem_(box, key)
fn hook(track: Track) -> f64 { when all_valid(track) { return track[0] } }
fn hook_named(track: Track) -> f64 { when all_valid(track) { return getitem_(track, 0) } }
"#,
    )]);
    assert_eq!(
        selected(&checked, "lifted"),
        ["lifted getitem_(Track, i64)"]
    );
    assert_selects_as_named(&checked, &["lifted", "whole", "dual", "hook"]);
}

/// GEN-19, condition 5: a read that no candidate admits is
/// `operator.no_candidate`, and the language's own types keep EXPR-7's code,
/// with a candidate declared or none.
#[test]
fn brackets_that_no_candidate_takes_reject() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Plain { x: i64 }
const fn plain(value: Plain) -> i64 => value[0] #! operator/operator.no_candidate GEN-19
const fn number(value: i64) -> i64 => value[0] #! type/type.mismatch EXPR-7
"#,
    )]);
    marked(&[(
        "m.hgl",
        r#"module m
struct Plain { x: i64 }
struct Track { points: list<f64> }
impl const fn getitem_(container: Track, key: i64) -> f64 => container.points[key]
const fn plain(value: Plain) -> i64 => value[0] #! operator/operator.no_candidate GEN-19
const fn wrong_key(track: Track) -> f64 => track[true] #! operator/operator.no_candidate GEN-19
const fn wrong_result(track: Track) -> str => track[0] #! operator/operator.no_candidate GEN-19
const fn number(value: i64) -> i64 => value[0] #! type/type.mismatch EXPR-7
const fn members(value: set<i64>) -> i64 => value[0] #! type/type.mismatch EXPR-7
"#,
    )]);
}

/// GEN-20d, GEN-20e: what a candidate reads is a value. Core declares no
/// `setitem_`, so no write into such a place has a candidate. A plain
/// assignment reads nothing.
#[test]
fn a_place_that_a_candidate_reads_is_not_assigned() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Track { points: list<f64> }
struct Shelf { tracks: list<Track> }
impl const fn getitem_(container: Track, key: i64) -> f64 => container.points[key]
impl const fn getitem_(container: Shelf, key: i64) -> Track => container.tracks[key]
const fn scale(var value: f64, by: f64) { value *= by }
const fn writes(given: Track, shelf: Shelf) -> f64 {
    var track = given
    var held = shelf
    track[0] = 1.0 #! operator/operator.no_candidate GEN-20
    track[0] += 1.0 #! operator/operator.no_candidate GEN-20
    scale(track[0], 2.0) #! operator/operator.no_candidate GEN-20
    held[0][1] = 0.0 #! operator/operator.no_candidate GEN-20
    held[0].points[1] = 0.0 #! operator/operator.no_candidate GEN-20
    track.points[0] = 2.0
    return track[0]
}
"#,
    )]);
}

/// GEN-7b, GEN-7e: a type that the `requires` lists has brackets by its
/// candidate, and each instance selects the candidate of its own type.
#[test]
fn a_type_parameter_has_the_brackets_of_a_candidate() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
struct Track { points: list<f64> }
impl const fn getitem_(container: Track, key: i64) -> f64 => container.points[key]
const fn listed<T>(value: T) -> f64 requires T in {Track, list<f64>} => value[0]
const fn stated<T>(value: T) -> f64 requires getitem_(T, i64) -> f64 => value[0]
const fn lacks<T>(value: T) -> f64 requires T in {Track, bool} => value[0] #! operator/operator.no_candidate GEN-7, GEN-19
fn graph<T>(value: T) -> f64 requires T in {Track} => value[0]
const fn uses(track: Track, row: list<f64>) -> f64 => listed(track) + listed(row) + stated(track)
fn used(track: Track) -> f64 => graph(track)
"#,
    )]);
    for name in ["listed", "stated", "graph"] {
        let found = selected_in_instances(&checked, name);
        assert!(
            found
                .iter()
                .any(|call| call.contains("getitem_<>(Track, i64)")),
            "{name}: {found:?}"
        );
    }
}

/// GEN-5, GEN-7b: a listed type is asked for the part with the type that the
/// place expects, by brackets and by a dot. Two places ask twice.
#[test]
fn a_listed_type_is_asked_for_the_result_of_the_place() {
    marked(&[(
        "m.hgl",
        r#"module m
enum Side { buy, sell }
struct Pair { x: i64 }
impl const fn getitem_(container: Pair, key: i64) -> i64 => container.x
impl const fn getitem_(container: Pair, key: i64) -> str => "x"
impl const fn getattr_(value: Side, const name: str) -> i64 => 1
impl const fn getattr_(value: Side, const name: str) -> str => name
const fn text<T>(x: T) -> str requires T in {Pair} => x[0]
const fn number<T>(x: T) -> i64 requires T in {Pair} => x[0]
const fn both<T>(x: T) -> str requires T in {Pair} {
    let whole: i64 = x[0]
    let written: str = x[0]
    return written
}
const fn dot<T>(x: T) -> str requires T in {Side} => x.label
const fn neither<T>(x: T) -> bool requires T in {Pair} => x[0] #! operator/operator.no_candidate GEN-7, GEN-19
const fn uses(pair: Pair, side: Side) -> str => text(pair) + both(pair) + dot(side)
const fn counted(pair: Pair) -> i64 => number(pair)
"#,
    )]);
}

/// GEN-7, GEN-5: where a container or a key gains its type from a selection
/// that the graph's instance makes, the brackets select there: a key that
/// takes its type from the candidate, and a result that the place asks for.
#[test]
fn brackets_select_once_a_graph_instance_settles_them() {
    const SETUP: &str = r#"module m
enum Side { buy, sell }
struct Track { points: list<f64> }
struct Book { bid: f64 }
struct Pair { x: i64 }
struct Box<T> { value: T }
struct Tape { size: i64 }
impl const fn getitem_(container: Tape, key: Box<Side>) -> i64 => container.size
operator chosen<R>() -> R
impl const fn chosen() -> i64 => 0
impl const fn chosen() -> f64 => 8.0
impl const fn getitem_(container: Track, key: i64) -> f64 => container.points[key]
impl const fn getitem_(container: Book, key: Side) -> f64 => container.bid
impl const fn getitem_(container: Pair, key: i64) -> i64 => container.x
impl const fn getitem_(container: Pair, key: i64) -> str => "x"
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
"#;
    let accepted = format!(
        "{SETUP}{}",
        r#"fn container<T>(const input: T, const track: Track) -> f64 {
    let held = if predicate(input) { track }
    return held[0]
}
fn key<T>(const input: T, const track: Track) -> f64 {
    let at = if predicate(input) { 0 }
    return track[at]
}
fn placed<T>(const input: T, const book: Book) -> f64 {
    let held = if predicate(input) { book }
    return held[.sell]
}
fn asked<T>(const input: T, const pair: Pair) -> str {
    let held = if predicate(input) { pair }
    return held[0]
}
fn built<T>(const input: T, const tape: Tape) -> i64 {
    let held = if predicate(input) { tape }
    return held[Box(value: .sell)]
}
fn nested<T>(const input: T, const track: Track) -> f64 {
    let held = if predicate(input) { track }
    return held[chosen()]
}
fn use_built(const tape: Tape) -> i64 => built(1, tape)
fn use_nested(const track: Track) -> f64 => nested(1, track)
fn use_container(const track: Track) -> f64 => container(1, track)
fn use_key(const track: Track) -> f64 => key(1, track)
fn use_placed(const book: Book) -> f64 => placed(1, book)
fn use_asked(const pair: Pair) -> str => asked(1, pair)
"#
    );
    marked(&[("m.hgl", &accepted)]);
    let rejected = format!(
        "{SETUP}{}",
        r#"fn wrong_key<T>(const input: T, const track: Track) -> f64 {
    let held = if predicate(input) { track }
    return held["a"]
}
fn number<T>(const input: T) -> i64 {
    let held = if predicate(input) { 5 }
    let item = held[0]
    return 1
}
fn use_wrong_key(const track: Track) -> f64 => wrong_key(1, track) #! operator/operator.no_candidate GEN-19
fn use_number() -> i64 => number(1) #! type/type.mismatch EXPR-7
"#
    );
    marked(&[("m.hgl", &rejected)]);
}
