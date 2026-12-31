//! GEN-4, GEN-5, TST-1: hgraph refuses one state name for two types, so
//! each candidate of an operator and each test's helper registers its
//! state under a name of its own (hgl-compiler#2220). The SDK cases live
//! in `hgl_cli`'s `same_state`.

use super::emit_with;

/// The names under which `text`'s module registers node state, in every
/// unit, sorted; core's own nodes are left out.
fn registered(text: &str) -> Vec<String> {
    let emitted = emit_with(&[("demo.same_state.hgl", text)], &|_| true);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let mut names: Vec<String> = emitted
        .output
        .files
        .iter()
        .flat_map(|file| file.text.lines())
        .filter(|line| line.contains("register_scalar<") && line.contains("state_type_>"))
        .map(|line| line.split('"').nth(1).expect("a name").to_string())
        .filter(|name| name.starts_with("hgl:demo.same_state::"))
        .collect();
    names.sort();
    names
}

/// Checks that `text` registers `count` states, each under its own name.
fn distinct(text: &str, count: usize) {
    let names = registered(text);
    assert_eq!(names.len(), count, "{names:#?}");
    let mut unique = names.clone();
    unique.dedup();
    assert_eq!(unique, names);
}

/// GEN-4, GEN-5: two nodes, two generic candidates at one type argument,
/// and two sources.
#[test]
fn candidates_of_one_operator_register_their_own_state() {
    distinct(
        r#"module demo.same_state
operator counted<T>(v: T) -> i64
impl fn counted(v: i64) -> i64 { state n: i64 = 0
    when { n += 1
        return n } }
impl fn counted(v: str) -> i64 { state n: i64 = 0
    when { n += 10
        return n } }
fn both(x: i64, y: str) -> i64 => counted(x) + counted(y)
"#,
        2,
    );
    distinct(
        r#"module demo.same_state
operator sized<T>(v: T) -> i64
impl fn sized<T>(v: list<T>) -> i64 { state n: i64 = 0
    when { n += 1
        return n } }
impl fn sized<T>(v: tuple<T, T>) -> i64 { state n: i64 = 0
    when { n += 10
        return n } }
fn both(x: list<i64>, y: tuple<i64, i64>) -> i64 => sized(x) + sized(y)
"#,
        2,
    );
    distinct(
        r#"module demo.same_state
operator beat<T>(const v: T) -> i64
impl fn beat(const v: i64) -> i64 { yield 1us: v }
impl fn beat(const v: str) -> i64 { yield 1us: 7 }
fn both() -> i64 => beat(3) + beat("a")
"#,
        2,
    );
}

/// ERR-15: a candidate's reader variant, for a result it is given as its
/// `T?`, holds a state beside the candidate's own.
#[test]
fn reader_variants_of_candidates_register_their_own_state() {
    distinct(
        r#"module demo.same_state
operator counted<T>(v: T) -> i64
impl fn counted(v: i64?) -> i64 { state n: i64 = 0
    when { n += 1
        return n } }
impl fn counted(v: str?) -> i64 { state n: i64 = 0
    when { n += 10
        return n } }
fn both(x: result<i64, error>, y: result<str, error>) -> i64 => counted(x) + counted(y)
"#,
        4,
    );
}

/// TST-1: "another test may declare one of the same name".
#[test]
fn helpers_of_two_tests_register_their_own_state() {
    distinct(
        r#"module demo.same_state
test first {
    fn keep(v: i64) -> i64 { state n: i64 = 0
        when { n += v
            return n } }
    fn tick() -> i64 { yield 1us: 1 }
    assert eval keep(v: [1, 2]) == [1, 3]
    assert eval tick() == [_, 1]
}
test second {
    fn keep(v: i64) -> i64 { state n: i64 = 0
        when { n += v
            return n } }
    fn tick() -> i64 { yield 1us: 1 }
    assert eval keep(v: [1, 2]) == [1, 3]
    assert eval tick() == [_, 1]
}
"#,
        4,
    );
}

/// ERR-4: a function that is neither keeps the name its node reports.
#[test]
fn a_plain_function_registers_under_its_display_name() {
    assert_eq!(
        registered(
            r#"module demo.same_state
fn counted(v: i64) -> i64 { state n: i64 = 0
    when { n += 1
        return n } }
"#
        ),
        ["hgl:demo.same_state::counted.state"]
    );
}
