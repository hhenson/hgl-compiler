//! Collection operations slice 2a (`COLL-1` to `COLL-5`, hgl-compiler#1337):
//! native value candidates of `len`, `has` of a dictionary and of a set, and
//! `remove`, their lifted forms in a graph, `remove` on a node `state`, and
//! their required source rejections, executed on the hgraph C++ SDK.
//!
//! The pinned core does not yet carry `hgl/native/collection_operations.hgl`
//! (`hgl_core#281`) or `add_(bytes, bytes)` (`hgl_core#821`), so this test
//! supplies the bundled core with those declarations added.

use std::path::Path;

use super::{hgl_in, scratch, sdk_named, text, write};

/// Stand-in declarations matching `hgl_core#281`'s `hgl/native/collection_operations.hgl`.
const COLLECTION_OPERATIONS: &str = r#"module core part collection_operations

export operator len<C>(values: C) -> i64
native impl const fn len<T>(values: list<T>) -> i64
native impl const fn len<T>(values: set<T>) -> i64
native impl const fn len<K, V>(values: dict<K, V>) -> i64
native impl const fn len(values: str) -> i64
native impl const fn len(values: bytes) -> i64

native impl const fn has<K, V>(store: dict<K, V>, key: K) -> bool
native impl const fn has<T>(store: set<T>, key: T) -> bool

export operator remove<C, K>(values: C, key: K)
native impl const fn remove<K, V>(var values: dict<K, V>, key: K)
native impl const fn remove<T>(var values: set<T>, key: T)
"#;

const NATIVE_OPERATORS: &str = "<core>/native/scalar_operators.hgl";
const TEXT_ADD: &str = "native impl const fn add_(lhs: str, rhs: str) -> str\n";
const BYTES_ADD: &str = "native impl const fn add_(lhs: bytes, rhs: bytes) -> bytes\n";

/// Writes the bundled core under `root/core`, adding `collection_operations.hgl`
/// and `add_(bytes, bytes)` where not already present.
fn write_core(root: &Path) {
    let mut patched_bytes_add = false;
    for (name, source) in hgl_analyser::CORE_FILES {
        let path = name
            .strip_prefix("<core>/")
            .expect("core's files are named under <core>/");
        let mut source = source.replace("\r\n", "\n");
        if name == NATIVE_OPERATORS {
            if !source.contains(BYTES_ADD) {
                source = source.replace(TEXT_ADD, &format!("{TEXT_ADD}{BYTES_ADD}"));
            }
            patched_bytes_add = true;
        }
        write(root, &format!("core/{path}"), &source);
    }
    assert!(
        patched_bytes_add,
        "core declares its native scalar operators in {NATIVE_OPERATORS}"
    );
    write(
        root,
        "core/native/collection_operations.hgl",
        COLLECTION_OPERATIONS,
    );
}

const SOURCE: &str = r#"module audit.collection_operations

const fn without_dict(limits: dict<str, i64>, name: str) -> dict<str, i64> {
    var rest = limits
    remove(rest, name)
    return rest
}

const fn without_set(days: set<str>, day: str) -> set<str> {
    var rest = days
    remove(rest, day)
    return rest
}

fn listed(limits: dict<str, i64>, name: str) -> bool => has(limits, name)

fn set_member(days: set<str>, day: str) -> bool => has(days, day)

fn dict_count(limits: dict<str, i64>) -> i64 => len(limits)

fn bytes_count(data: bytes) -> i64 => len(data)

fn fixed_count(xs: list<i64, 3>) -> i64 => len(xs)

fn list_count(xs: list<i64>) -> i64 => len(xs)

fn set_count(xs: set<str>) -> i64 => len(xs)

fn str_count(text: str) -> i64 => len(text)

fn drop_from_state(key: str) -> i64 {
    state held: dict<str, i64> = {"ask": 101, "bid": 100}
    when {
        remove(held, key)
        return len(held)
    }
}

fn drop_from_set_state(day: str) -> i64 {
    state held: set<str> = {"sat", "sun"}
    when {
        remove(held, day)
        return len(held)
    }
}

test coll_1_len_all_candidates {
    let empty_list: list<i64> = []
    let three: list<i64> = [10, 20, 30]
    let fixed: list<i64, 3> = [1, 2, 3]
    let empty_fixed: list<i64, 0> = []
    let empty_set: set<str> = {,}
    let weekend: set<str> = {"sat", "sun"}
    let empty_dict: dict<str, i64> = {:}
    let limits: dict<str, i64> = {"ask": 101, "bid": 100}
    let unset: dict<str, i64?> = {"ask": null}

    assert len(empty_list) == 0
    assert len(three) == 3
    assert len(fixed) == 3
    assert len(empty_fixed) == 0
    assert len(empty_set) == 0
    assert len(weekend) == 2
    assert len(empty_dict) == 0
    assert len(limits) == 2
    assert len(unset) == 1

    # UTF-8 code points (COLL-1, FMT-4)
    assert len("") == 0
    assert len("abc") == 3
    assert len("日本") == 2
    assert len("e\u{301}") == 2
    assert len("\u{1F600}") == 1

    # bytes: empty, single-block, and multi-block
    let empty_bytes: bytes = convert<bytes>("")
    let single: bytes = convert<bytes>("PING")
    let half: bytes = convert<bytes>("a" * 600)
    let multi: bytes = half + half
    assert !multi.is_contiguous
    assert len(empty_bytes) == 0
    assert len(single) == 4
    assert len(multi) == 1200
}

test coll_2_and_3_has_dict_and_set {
    let limits: dict<str, i64> = {"ask": 101, "bid": 100}
    let unset: dict<str, i64?> = {"ask": null}
    let holidays: set<date> = {@2026-12-25,}

    assert has(limits, "bid")
    assert !has(limits, "mid")
    assert has(unset, "ask")
    assert !has(unset, "bid")

    assert has(holidays, @2026-12-25)
    assert !has(holidays, @2026-12-26)
}

test coll_4_remove_value_and_state {
    let limits: dict<str, i64> = {"ask": 101, "bid": 100}
    assert without_dict(limits, "bid") == {"ask": 101}
    assert without_dict(limits, "mid") == limits
    assert len(limits) == 2

    var book = limits
    let before_book = book
    remove(book, "bid")
    assert book == {"ask": 101}
    assert before_book == limits
    remove(book, "mid")
    assert book == {"ask": 101}

    let weekend: set<str> = {"sat", "sun"}
    let sun: set<str> = {"sun",}
    assert without_set(weekend, "sat") == sun
    assert without_set(weekend, "mon") == weekend
    assert len(weekend) == 2

    var days = weekend
    let before_days = days
    remove(days, "sat")
    assert days == sun
    assert before_days == weekend
    remove(days, "mon")
    assert days == sun

    assert eval drop_from_state(key: ["mid", "bid", "bid", "ask"]) == [2, 1, 1, 0]
    assert eval drop_from_set_state(day: ["mon", "sat", "sun"]) == [2, 1, 0]
}

# TYPE-1: an unstable key fails alike in a container never filled, one that
# `remove` emptied, which equals it, and one with an entry (hgl-compiler#3134).
# The key is a struct that holds the `any`: a call of a native candidate with an
# `any` of its own is not written yet.
struct Key {
    held: any
}

const fn stable() -> Key => Key(held: "a")

const fn unstable() -> Key => Key(held: 1.5)

const fn removed(values: dict<Key, i64>, key: Key) -> dict<Key, i64> {
    var rest = values
    remove(rest, key)
    return rest
}

const fn removed_member(values: set<Key>, key: Key) -> set<Key> {
    var rest = values
    remove(rest, key)
    return rest
}

const fn bumped_key(values: dict<Key, i64>, key: Key) -> dict<Key, i64> {
    var rest = values
    rest[key] += 1
    return rest
}

const fn written_key(values: dict<Key, i64>, key: Key) -> dict<Key, i64> {
    var rest = values
    rest[key] = 1
    return rest
}

const fn get_result_key(values: dict<Key, i64>, key: Key) -> result<i64, error> => get(values, key)

test type_1_unstable_keys_fail_in_an_empty_container {
    let none: dict<Key, i64> = {:}
    let one: dict<Key, i64> = {stable(): 1}
    let emptied = removed(one, stable())
    assert emptied == none
    assert !has(none, stable())
    assert has(one, stable())
    assert raises("key.unstable") { has(none, unstable()) }
    assert raises("key.unstable") { has(emptied, unstable()) }
    assert raises("key.unstable") { has(one, unstable()) }
    assert raises("key.unstable") { removed(none, unstable()) }
    assert raises("key.unstable") { removed(emptied, unstable()) }
    assert raises("key.unstable") { removed(one, unstable()) }

    # TYPE-1, IDX-4, ERR-6 (hgl-compiler#3182): indexing, compound assignment,
    # assignment, and `get` reject unstable keys alike on empty and filled dicts.
    assert get(none, stable()) == null
    assert get(none, stable(), 0) == 0
    assert raises("value.missing_key") { none[stable()] }
    assert raises("value.missing_key") { bumped_key(none, stable()) }
    assert raises("key.unstable") { get(none, unstable()) }
    assert raises("key.unstable") { get(emptied, unstable()) }
    assert raises("key.unstable") { get(one, unstable()) }
    assert raises("key.unstable") { get(none, unstable(), 0) }
    assert raises("key.unstable") { get(emptied, unstable(), 0) }
    assert raises("key.unstable") { get(one, unstable(), 0) }
    assert raises("key.unstable") { get_result_key(none, unstable()) }
    assert raises("key.unstable") { get_result_key(emptied, unstable()) }
    assert raises("key.unstable") { get_result_key(one, unstable()) }
    assert raises("key.unstable") { none[unstable()] }
    assert raises("key.unstable") { emptied[unstable()] }
    assert raises("key.unstable") { one[unstable()] }
    assert raises("key.unstable") { bumped_key(none, unstable()) }
    assert raises("key.unstable") { bumped_key(emptied, unstable()) }
    assert raises("key.unstable") { bumped_key(one, unstable()) }
    assert raises("key.unstable") { written_key(none, unstable()) }
    assert raises("key.unstable") { written_key(emptied, unstable()) }
    assert raises("key.unstable") { written_key(one, unstable()) }

    let no_members: set<Key> = {,}
    let member: set<Key> = {stable(),}
    let cleared = removed_member(member, stable())
    assert cleared == no_members
    assert raises("key.unstable") { has(no_members, unstable()) }
    assert raises("key.unstable") { has(cleared, unstable()) }
    assert raises("key.unstable") { has(member, unstable()) }
    assert raises("key.unstable") { removed_member(no_members, unstable()) }
    assert raises("key.unstable") { removed_member(cleared, unstable()) }
    assert raises("key.unstable") { removed_member(member, unstable()) }
}

test coll_5_lifted_len_and_has {
    # COLL-5: both traces of `listed`
    assert eval listed(
        limits: [{"bid": 100}, _, delta<dict<str, i64>>(removed: {"bid",})],
        name: ["bid", "ask", _],
    ) == [true, false, false]
    assert eval listed(limits: [{"bid": 100}, _], name: [_, "bid"]) == [_, true]

    # COLL-5: lifted len of a dictionary publishes an equal answer on value update
    assert eval dict_count(
        limits: [{"bid": 100}, _, delta<dict<str, i64>>(updated: {"bid": 101})],
    ) == [1, _, 1]

    # Lifted len of bytes (including multi-block)
    let half: bytes = convert<bytes>("b" * 600)
    let multi: bytes = half + half
    assert !multi.is_contiguous
    assert eval bytes_count(data: [convert<bytes>(""), half, multi]) == [0, 600, 1200]

    # Lifted len of fixed list, growing list, set, str; and lifted has of set
    assert eval fixed_count(xs: [[1, 2, 3], [4, 5, 6]]) == [3, 3]
    assert eval list_count(xs: [[], [1, 2]]) == [0, 2]
    assert eval set_count(xs: [{"a",}, delta<set<str>>(added: {"b",})]) == [1, 2]
    assert eval str_count(text: ["", "日本", "e\u{301}"]) == [0, 2, 2]
    assert eval set_member(
        days: [{"sat",}, _, delta<set<str>>(removed: {"sat",})],
        day: ["sat", "sun", _],
    ) == [true, false, false]
}

# expect-error(operator, "operator.no_candidate")
const fn has_on_list(values: list<i64>) -> bool => has(values, 1)

const fn remove_from_let() {
    let fixed: dict<str, i64> = {"a": 1}
    # expect-error(name, "binding.immutable")
    remove(fixed, "a")
}

const fn remove_from_literal() {
    # expect-error(type, "argument.place")
    remove({"a": 1}, "a")
}

fn remove_connection(limits: dict<str, i64>, const name: str) {
    # expect-error(phase, "connection.as_constant")
    remove(limits, name)
}
"#;

/// COLL-1 to COLL-5: all nine native value candidates, lifted `len` and `has`,
/// `remove` on a `state` in a node, and all four source rejections pass on the
/// hgraph C++ SDK.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn collection_operations_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("collection-operations-sdk");
    write_core(&root);
    let program = write(&root, "audit.collection_operations.hgl", SOURCE);
    let output = hgl_in(
        &[
            "test",
            &root.display().to_string(),
            "--test-path",
            &program,
            "--target",
            "hgraph",
        ],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with(
            "rejection cases: 4 passed, 0 failed\nexecutable cases: 5 passed, 0 failed, 0 not run\n"
        ),
        "{stdout}"
    );
}
