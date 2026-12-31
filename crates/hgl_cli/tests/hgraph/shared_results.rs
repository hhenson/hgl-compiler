//! FN-3, ERR-15, hgl-compiler#2156, hgl-compiler#4585, hgl-compiler#4826: a
//! result taken whole in one place and as a nullable in another is one call's.
//! The trace of a run is the same with two nodes, so these cases count the
//! lines that the producer and the consumer print.

use super::formatting::printed_cases;
use super::sdk_named;

const SOURCE: &str = r#"module probe.results

# Zero withdraws the price, and a price below zero is an error.
fn quote(x: i64) -> result<i64, error> {
    inject out
    start { debug_print("open") }
    when modified(x) {
        debug_print("check {}", x)
        if x == 0 { invalidate(out) }
        else if x < 0 { return err(error(message: "negative price")) }
        else { return ok(x) }
    }
    stop { debug_print("close") }
}

# -2 where the two forms disagree.
fn read(r: result<i64, error>, p: i64?) -> i64 {
    when {
        if is_err(r) && p == null { return -1 }
        if is_ok(r) && p != null && r.value == p { return p }
        return -2
    }
}

fn direct(x: i64) -> i64 => read(quote(x), quote(x))
fn reversed(x: i64) -> i64 => read(p: quote(x), r: quote(x))
fn saved(x: i64) -> i64 {
    let r = quote(x)
    return read(r, r)
}
fn mixed(x: i64) -> i64 {
    let r = quote(x)
    return read(r, quote(x))
}
fn separate(x: i64, y: i64) -> i64 => read(quote(x), quote(y))

test direct_case { assert eval direct([5, -1, -1, 0, 7, 8]) == [5, -1, -1, _, 7, 8] }
test reversed_case { assert eval reversed([5, -1, -1, 0, 7, 8]) == [5, -1, -1, _, 7, 8] }
test saved_case { assert eval saved([5, -1, -1, 0, 7, 8]) == [5, -1, -1, _, 7, 8] }
test mixed_case { assert eval mixed([5, -1, -1, 0, 7, 8]) == [5, -1, -1, _, 7, 8] }
test separate_case {
    assert eval separate([5, -1, -1, 0, 7, 8], [5, -1, -1, 0, 7, 9]) == [5, -1, -1, _, 7, -2]
}

# END-4: a withdrawn result leaves neither form with a value.
fn watch(x: i64, r: result<i64, error>, p: i64?) -> str {
    when modified(x) && valid(x) {
        if valid(r) && valid(p) { return "both" }
        if valid(r) || valid(p) { return "one" }
        return "none"
    }
}
fn watched(x: i64) -> str => watch(x, quote(x), quote(x))
test withdrawn_case {
    assert eval watched([5, 0, -1, 0, 7]) == ["both", "none", "both", "none", "both"]
}

# FN-6: a lifted call is such a call too.
const fn priced(x: i64) -> result<i64, error> {
    debug_print("price {}", x)
    if x < 0 { return err(error(message: "negative price")) }
    return ok(x)
}
fn lifted(x: i64) -> i64 => read(priced(x), priced(x))
fn lifted_back(x: i64) -> i64 => read(p: priced(x), r: priced(x))
fn lifted_apart(x: i64, y: i64) -> i64 => read(priced(x), priced(y))
test lifted_case { assert eval lifted([5, -1, -1, 7]) == [5, -1, -1, 7] }
test lifted_back_case { assert eval lifted_back([5, -1, -1, 7]) == [5, -1, -1, 7] }
test lifted_apart_case { assert eval lifted_apart([5, -1], [5, -2]) == [5, -1] }

# FN-3: two uses of one result in the same form are one endpoint, so the
# calls that take them are equal.
fn tell(p: i64?) -> i64 {
    when {
        debug_print("tell")
        if p == null { return -1 }
        return p
    }
}
fn told(x: i64) -> i64 => tell(quote(x)) + tell(quote(x))
fn told_saved(x: i64) -> i64 {
    let r = quote(x)
    let a: i64? = r
    let b: i64? = r
    return tell(a) + tell(b)
}
test told_case { assert eval told([5, -1]) == [10, -2] }
test told_saved_case { assert eval told_saved([5, -1]) == [10, -2] }

# FN-3: a saved result read as its nullable is the connection that a call
# taking the nullable is given, also through a graph.
fn told_beside(x: i64) -> i64 {
    let r = quote(x)
    return tell(quote(x)) + tell(r)
}
fn told_before(x: i64) -> i64 {
    let r = quote(x)
    return tell(r) + tell(quote(x))
}
fn relayed(r: result<i64, error>) -> i64 => tell(r)
fn told_relayed(x: i64) -> i64 => tell(quote(x)) + relayed(quote(x))
fn told_lifted(x: i64) -> i64 {
    let r = priced(x)
    return tell(priced(x)) + tell(r)
}
fn told_apart(x: i64, y: i64) -> i64 {
    let r = quote(y)
    return tell(quote(x)) + tell(r)
}
test told_beside_case { assert eval told_beside([1, -1]) == [2, -2] }
test told_before_case { assert eval told_before([1, -1]) == [2, -2] }
test told_relayed_case { assert eval told_relayed([1, -1]) == [2, -2] }
test told_lifted_case { assert eval told_lifted([1, -1]) == [2, -2] }
test told_apart_case { assert eval told_apart([1, -1], [1, -2]) == [2, -2] }

# FN-3, FN-6: a lifted consumer is one call too, whichever form is first.
const fn say(p: i64?) -> i64 {
    debug_print("say")
    if p == null { return -1 }
    return p
}
fn said_beside(x: i64) -> i64 {
    let r = quote(x)
    return say(quote(x)) + say(r)
}
fn said_before(x: i64) -> i64 {
    let r = quote(x)
    return say(r) + say(quote(x))
}
fn said_lifted(x: i64) -> i64 {
    let r = priced(x)
    return say(priced(x)) + say(r)
}
fn said_apart(x: i64, y: i64) -> i64 {
    let r = quote(y)
    return say(quote(x)) + say(r)
}
test said_beside_case { assert eval said_beside([1, -1]) == [2, -2] }
test said_before_case { assert eval said_before([1, -1]) == [2, -2] }
test said_lifted_case { assert eval said_lifted([1, -1]) == [2, -2] }
test said_apart_case { assert eval said_apart([1, -1], [1, -2]) == [2, -2] }

# FN-11, END-4: a withdrawn result binds null, saved or not.
fn said_saved(x: i64) -> i64 {
    let r = quote(x)
    return say(r)
}
fn said_direct(x: i64) -> i64 => say(quote(x))
test said_saved_case { assert eval said_saved([5, 0, 7]) == [5, -1, 7] }
test said_direct_case { assert eval said_direct([5, 0, 7]) == [5, -1, 7] }

# GEN-21h: a withdrawn bound is no bound, saved or not.
fn cut_direct(s: str, x: i64) -> str => s[quote(x):]
fn cut_saved(s: str, x: i64) -> str {
    let r = quote(x)
    return s[r:]
}
test cut_direct_case { assert eval cut_direct(["abc"], [1, 0, 2]) == ["bc", "abc", "c"] }
test cut_saved_case { assert eval cut_saved(["abc"], [1, 0, 2]) == ["bc", "abc", "c"] }

# END-4: the saved nullable is withdrawn with the result.
fn watched_saved(x: i64) -> str {
    let r = quote(x)
    return watch(x, r, r)
}
test withdrawn_saved_case {
    assert eval watched_saved([5, 0, -1, 0, 7]) == ["both", "none", "both", "none", "both"]
}

# FN-3: the options of the call are compared as they were.
fn limited(x: i64, const limit: i64 = 0) -> result<i64, error> {
    when {
        debug_print("limit {}", limit)
        if x < limit { return err(error(message: "low")) }
        return ok(x)
    }
}
fn same_limit(x: i64) -> i64 => read(limited(x), limited(x, limit: 0))
fn other_limit(x: i64) -> i64 => read(limited(x), limited(x, limit: 1))
test same_limit_case { assert eval same_limit([5]) == [5] }
test other_limit_case { assert eval other_limit([5]) == [5] }
"#;

/// FN-3, FN-6, ERR-15, END-4: one start, one check for each price and one
/// stop, in both orders and with a saved result. Two inputs give two of each.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn one_result_in_two_forms_is_one_node_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let run = printed_cases("shared_results", "probe.results", SOURCE, 27);
    let once = "open\ncheck 5\ncheck -1\ncheck -1\ncheck 0\ncheck 7\ncheck 8\nclose\n";
    for case in ["direct_case", "reversed_case", "saved_case", "mixed_case"] {
        assert_eq!(run(case), once, "{case}");
    }
    // Equal traces are one input, so the last prices differ.
    assert_eq!(
        run("separate_case"),
        "open\nopen\ncheck 5\ncheck 5\ncheck -1\ncheck -1\ncheck -1\ncheck -1\n\
         check 0\ncheck 0\ncheck 7\ncheck 7\ncheck 8\ncheck 9\nclose\nclose\n"
    );
    assert_eq!(
        run("withdrawn_case"),
        "open\ncheck 5\ncheck 0\ncheck -1\ncheck 0\ncheck 7\nclose\n"
    );

    for case in ["lifted_case", "lifted_back_case"] {
        assert_eq!(
            run(case),
            "price 5\nprice -1\nprice -1\nprice 7\n",
            "{case}"
        );
    }
    assert_eq!(
        run("lifted_apart_case"),
        "price 5\nprice 5\nprice -1\nprice -2\n"
    );

    for case in ["told_case", "told_saved_case"] {
        let printed = run(case);
        assert_eq!(printed.matches("tell\n").count(), 2, "{case}:\n{printed}");
        assert_eq!(printed.matches("check").count(), 2, "{case}:\n{printed}");
    }

    // The consumer and the producer are counted apart.
    for (case, producer) in [
        ("told_beside_case", "check"),
        ("told_before_case", "check"),
        ("told_relayed_case", "check"),
        ("told_lifted_case", "price"),
    ] {
        let printed = run(case);
        assert_eq!(printed.matches("tell\n").count(), 2, "{case}:\n{printed}");
        assert_eq!(printed.matches(producer).count(), 2, "{case}:\n{printed}");
    }
    for (case, producer) in [
        ("said_beside_case", "check"),
        ("said_before_case", "check"),
        ("said_lifted_case", "price"),
    ] {
        let printed = run(case);
        assert_eq!(printed.matches("say\n").count(), 2, "{case}:\n{printed}");
        assert_eq!(printed.matches(producer).count(), 2, "{case}:\n{printed}");
    }
    let printed = run("said_apart_case");
    assert_eq!(printed.matches("say\n").count(), 4, "{printed}");
    assert_eq!(printed.matches("check").count(), 4, "{printed}");
    assert_eq!(run("said_saved_case"), run("said_direct_case"));
    let printed = run("told_apart_case");
    assert_eq!(printed.matches("tell\n").count(), 4, "{printed}");
    assert_eq!(printed.matches("check").count(), 4, "{printed}");
    assert_eq!(
        run("withdrawn_saved_case"),
        "open\ncheck 5\ncheck 0\ncheck -1\ncheck 0\ncheck 7\nclose\n"
    );

    assert_eq!(run("same_limit_case"), "limit 0\n");
    let printed = run("other_limit_case");
    let mut lines: Vec<&str> = printed.lines().collect();
    lines.sort_unstable();
    assert_eq!(lines, ["limit 0", "limit 1"]);
}
