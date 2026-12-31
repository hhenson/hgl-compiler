//! FN-3, ERR-15, hgl-compiler#2156: a result taken whole in one place and as
//! a nullable in another is one call's. The trace of a run is the same with
//! two nodes, so these cases count the lines that the producer prints.

use super::formatting::run_test_case;
use super::{argument, hgl_in, scratch, sdk_named, text, write};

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
fn read_back(p: i64?, r: result<i64, error>) -> i64 {
    when {
        if is_err(r) && p == null { return -1 }
        if is_ok(r) && p != null && r.value == p { return p }
        return -2
    }
}

fn direct(x: i64) -> i64 => read(quote(x), quote(x))
fn reversed(x: i64) -> i64 => read_back(quote(x), quote(x))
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
    assert eval separate([5, -1, -1, 0, 7, 8], [5, -1, -1, 0, 7, 8]) == [5, -1, -1, _, 7, 8]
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
fn lifted_back(x: i64) -> i64 => read_back(priced(x), priced(x))
fn lifted_apart(x: i64, y: i64) -> i64 => read(priced(x), priced(y))
test lifted_case { assert eval lifted([5, -1, -1, 7]) == [5, -1, -1, 7] }
test lifted_back_case { assert eval lifted_back([5, -1, -1, 7]) == [5, -1, -1, 7] }
test lifted_apart_case { assert eval lifted_apart([5, -1], [5, -1]) == [5, -1] }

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
    let root = scratch("shared_results");
    let file = write(&root, "probe.results.hgl", SOURCE);
    let kept = root.join("build");
    let kept_at = argument(&kept);
    let output = hgl_in(
        &["test", &file, "--target", "hgraph", "--keep", &kept_at],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    assert!(
        stdout.contains("executable cases: 13 passed, 0 failed, 0 not run\n"),
        "{stdout}{stderr}"
    );

    let results = root.join("results");
    let run = |case: &str| {
        let out = run_test_case(&kept, &results, "probe.results", case);
        assert!(out.status.success(), "{case}: {}", text(&out.stderr));
        text(&out.stdout)
    };
    let once = "open\ncheck 5\ncheck -1\ncheck -1\ncheck 0\ncheck 7\ncheck 8\nclose\n";
    for case in ["direct_case", "reversed_case", "saved_case", "mixed_case"] {
        assert_eq!(run(case), once, "{case}");
    }
    let twice: String = once
        .lines()
        .flat_map(|line| [line, "\n", line, "\n"])
        .collect();
    assert_eq!(run("separate_case"), twice);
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
        "price 5\nprice 5\nprice -1\nprice -1\n"
    );

    for case in ["told_case", "told_saved_case"] {
        let printed = run(case);
        assert_eq!(printed.matches("tell\n").count(), 2, "{case}:\n{printed}");
        assert_eq!(printed.matches("check").count(), 2, "{case}:\n{printed}");
    }

    assert_eq!(run("same_limit_case"), "limit 0\n");
    let printed = run("other_limit_case");
    let mut lines: Vec<&str> = printed.lines().collect();
    lines.sort_unstable();
    assert_eq!(lines, ["limit 0", "limit 1"]);
}
