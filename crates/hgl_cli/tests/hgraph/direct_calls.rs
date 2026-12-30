//! Directly invoked anonymous functions in value code, `(fn(b) => ...)(x)`,
//! through `hgl emit` and the hgraph SDK driver (FN-7, FN-10, FN-14,
//! CTRL-12, #1884).

use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// The struct the field loops below visit: three fields of three types.
const MIXED: &str = "struct Mixed {\n    a: tuple<i64, i64>\n    b: str\n    c: i64\n}\n";

/// FN-7, FN-10, CTRL-12: `hgl emit --target hgraph` writes a direct
/// anonymous call in value code: #1884's, in a field loop of a lambda
/// given to a fixed receiver, and the same call in a value function, in
/// a field loop of one, in such a lambda with no loop, with a written
/// input type, in a generic function (GEN-2), nested, and capturing a
/// parameter (FN-14). The analyser accepted each; the target said
/// "does not write this call yet". A graph's direct call is written where a
/// connection reaches it (#1587); one given ordinary values alone is not
/// closed and stays declined, `build/target.unsupported` (FN-7's "Left").
#[test]
fn a_direct_anonymous_call_in_value_code_is_written() {
    let root = scratch("direct-anonymous-calls");
    let fixed = "const fn fixed(f: const fn(Mixed) -> bool, x: Mixed) -> bool => f(x)\n";
    let declined = "error[build/target.unsupported]: \
                    the hgraph target does not write this call yet";
    for (name, declarations, refused) in [
        (
            "issue",
            format!(
                "{fixed}export const fn probe(x: Mixed) -> bool => fixed(fn(p: Mixed) -> bool {{\n\
                 var hit = false\n\
                 for k, item in p {{\n\
                 hit = (fn(b) -> bool => true)(item) && hit\n\
                 }}\n\
                 return hit\n\
                 }}, x)\n"
            ),
            None,
        ),
        (
            "plain",
            "export const fn probe(x: i64) -> bool => (fn(b) -> bool => true)(x)\n".to_string(),
            None,
        ),
        (
            "loop",
            "export const fn probe(p: Mixed) -> bool {\n\
             var hit = false\n\
             for k, item in p {\n\
             hit = (fn(b) -> bool => true)(item) || hit\n\
             }\n\
             return hit\n\
             }\n"
            .to_string(),
            None,
        ),
        (
            "lambda",
            format!(
                "{fixed}export const fn probe(x: Mixed) -> bool => \
                 fixed(fn(p: Mixed) -> bool => (fn(b) -> bool => true)(p.a), x)\n"
            ),
            None,
        ),
        (
            "written",
            format!(
                "{fixed}export const fn probe(x: Mixed) -> bool => fixed(fn(p: Mixed) -> bool {{\n\
                 var hit = false\n\
                 for k, item in p {{\n\
                 hit = (fn(b: str) -> bool => b == \"b\")(k) || hit\n\
                 }}\n\
                 return hit\n\
                 }}, x)\n"
            ),
            None,
        ),
        (
            "generic",
            "export const fn probe(x: i64) -> i64 => same(x)\n\
             const fn same<T>(x: T) -> T => (fn(b: T) -> T => b)(x)\n"
                .to_string(),
            None,
        ),
        (
            "nested",
            "export const fn probe(n: i64) -> i64 => \
             (fn(m) -> i64 => (fn(q: i64) -> i64 => q + n)(m) * 2)(n)\n"
                .to_string(),
            None,
        ),
        // FN-17c: with no result written or expected, the body gives it,
        // or none (#1587, #2206).
        (
            "inferred",
            "export const fn probe(x: i64) -> bool {\n\
             (fn(b: i64) { let c = b })(x)\n\
             let r = (fn(b) { if b > 0 { return 1 }\nb })(x)\n\
             return (fn(b) => b + 1)(r) == 2\n\
             }\n"
            .to_string(),
            None,
        ),
        // CTRL-10: a null among the returns makes the result a `T?` (#2222).
        (
            "null",
            "const fn apply<R>(f: const fn(i64) -> R, x: i64) -> R => f(x)\n\
             export const fn probe(x: i64) -> bool {\n\
             let r = apply(fn(v) { if v > 0 { return v }\nreturn null }, x)\n\
             let s = (fn(v) { if v < 0 { return null }\nreturn v })(x)\n\
             return r == s\n\
             }\n"
            .to_string(),
            None,
        ),
        (
            "graph",
            "export fn probe(x: i64) -> i64 => (fn(b) => b + 1)(x)\n".to_string(),
            None,
        ),
        (
            "graph_ordinary",
            "export fn probe() -> i64 => (fn(b) => b + 1)(7)\n".to_string(),
            Some(declined),
        ),
    ] {
        let file = write(
            &root,
            &format!("{name}/src/review.hgl"),
            &format!("module review\n{MIXED}{declarations}"),
        );
        let out = root.join(name).join("out");
        let output = hgl_in(
            &[
                "emit",
                &file,
                "--target",
                "hgraph",
                "--out",
                &argument(&out),
            ],
            &[],
            &[],
        );
        let stderr = text(&output.stderr);
        match refused {
            None => {
                assert_eq!(output.status.code(), Some(0), "{name}: {stderr}");
                assert!(!stderr.contains("error["), "{name}: {stderr}");
            }
            Some(refusal) => {
                assert_eq!(output.status.code(), Some(1), "{name}: {stderr}");
                assert!(stderr.contains(refusal), "{name}: {stderr}");
            }
        }
    }
}

/// FN-14, TIME-1: a direct call in a hook is given the child it reads,
/// `q.bid`, and not the whole input, which reads every field: the call
/// is `anonymous_00_(7, checked_whole(child<0>(q)))`, as a read of the
/// child in the hook is.
#[test]
fn a_direct_call_in_a_hook_is_given_only_the_child_it_reads() {
    let root = scratch("direct-anonymous-call-child");
    let file = write(
        &root,
        "src/review/shift.hgl",
        concat!(
            "module review.shift\n",
            "struct Quote {\n    bid: i64\n    ask: i64\n}\n",
            "fn child(q: Quote) -> i64 {\n",
            "    when valid(q.bid) { return (fn(b: i64) -> i64 => b + q.bid)(7) }\n",
            "}\n",
            "fn whole(q: Quote) -> i64 {\n",
            "    when all_valid(q) { return (fn(b: i64) -> i64 => b + q.bid + q.ask)(7) }\n",
            "}\n",
        ),
    );
    let out = root.join("out");
    let output = hgl_in(
        &[
            "emit",
            &file,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    let code = std::fs::read_to_string(out.join("modules/mod-review-shift.cpp"))
        .expect("the module is written");
    let calls: Vec<&str> = code
        .lines()
        .filter(|line| line.contains("anonymous_0") && line.contains("(7,"))
        .collect();
    assert_eq!(calls.len(), 2, "{code}");
    // `child`: the child's read, with no whole input.
    assert!(
        calls[0].contains("::hglrt::checked_whole(::hglrt::child<0>(q_hgl))")
            && !calls[0].contains("checked_whole(q_hgl)"),
        "{}",
        calls[0]
    );
    // `whole`: the child `all_valid` of the input admits, read as before.
    assert!(
        calls[1].contains("child<0>(q_hgl)") && calls[1].contains("child<1>(q_hgl)"),
        "{}",
        calls[1]
    );
}

/// FN-14, TIME-1, ERR-14, EXPR-9: the child a direct call reads is given
/// it alone where the read is rewritten and read again (a dictionary
/// literal's keys are inferred and the value read twice), and where the
/// call is inside another direct call. A child read through a `let`
/// alias of the body is the body's: it takes the input's endpoint, and
/// the caller is given no alias.
#[test]
fn a_direct_call_is_given_its_child_through_a_reread_an_alias_and_a_nest() {
    let root = scratch("direct-anonymous-call-child-forms");
    let file = write(
        &root,
        "src/review/forms.hgl",
        concat!(
            "module review.forms\n",
            "struct Quote {\n    bid: i64\n    ask: i64\n}\n",
            "fn looked(q: Quote) -> i64 {\n",
            "    when valid(q.bid) { return (fn() -> i64 => ({\"bid\": q.bid})[\"bid\"])() }\n",
            "}\n",
            "fn aliased(q: Quote) -> i64 {\n",
            "    when valid(q.bid) {\n",
            "        return (fn() -> i64 {\n",
            "            let x = q.bid\n",
            "            return x\n",
            "        })()\n",
            "    }\n",
            "}\n",
            "fn within(q: Quote) -> i64 {\n",
            "    when valid(q.bid) { return (fn() -> i64 => (fn() -> i64 => q.bid)())() }\n",
            "}\n",
        ),
    );
    let out = root.join("out");
    let output = hgl_in(
        &[
            "emit",
            &file,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    let code = std::fs::read_to_string(out.join("modules/mod-review-forms.cpp"))
        .expect("the module is written");
    // The reads are of the child: nothing reads the whole input, and the
    // alias's helper is given the input's endpoint.
    assert!(!code.contains("checked_whole(q_hgl)"), "{code}");
    let calls: Vec<&str> = code
        .split("::hglrt::publish(out_, ")
        .skip(1)
        .map(|output| {
            output
                .lines()
                .find(|line| line.contains("return anonymous_0"))
                .expect("anonymous call supplying the output")
        })
        .collect();
    assert_eq!(calls.len(), 3, "{code}");
    assert!(
        calls[0].contains("checked_whole(::hglrt::child<0>(q_hgl))"),
        "{}",
        calls[0]
    );
    assert!(calls[1].contains("anonymous_01_(q_hgl)"), "{}", calls[1]);
    assert!(
        calls[2].contains("checked_whole(::hglrt::child<0>(q_hgl))"),
        "{}",
        calls[2]
    );
}

/// FN-7, FN-10, FN-14, CTRL-12: the calls are run. #1884's field loop
/// calls its lambda once for each field; a field loop's call reads the
/// name of each field and an immutable local and a parameter it
/// captures; a nested call captures the outer one's parameter; a call
/// with no written result gives its body's. A generic function's call
/// is placed in each instance, an operation it requires answered there
/// (GEN-2, GEN-7); a node's hook calls one that captures its state's
/// snapshot and its input (TIME-1), and one that reads a field of an
/// input whose other field has not ticked. Each such read is wired in a
/// function the eval targets: a trace is an argument of the eval's call
/// and of no call inside it (TST-5).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn direct_anonymous_calls_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("direct-anonymous-calls-sdk");
    let file = write(
        &root,
        "src/review/direct.hgl",
        &format!(
            "module review.direct\n{MIXED}{}",
            concat!(
                "const fn fixed(f: const fn(Mixed) -> bool, x: Mixed) -> bool => f(x)\n",
                "const fn count(f: const fn(Mixed) -> i64, x: Mixed) -> i64 => f(x)\n",
                "const fn probe(x: Mixed) -> bool => fixed(fn(p: Mixed) -> bool {\n",
                "    var hit = false\n",
                "    for k, item in p {\n",
                "        hit = (fn(b) -> bool => true)(item) || hit\n",
                "    }\n",
                "    return hit\n",
                "}, x)\n",
                "const fn fields(x: Mixed, step: i64) -> i64 => count(fn(p: Mixed) -> i64 {\n",
                "    var total = 0\n",
                "    for k, item in p {\n",
                "        let before = total\n",
                "        total = (fn(name: str) -> i64 => before + step + (if name == \"b\" { 1 } else { 0 }))(k)\n",
                "    }\n",
                "    return total\n",
                "}, x)\n",
                "const fn twice(n: i64) -> i64 => (fn(m) -> i64 => (fn(q: i64) -> i64 => q + n)(m) * 2)(n)\n",
                "const fn inferred(n: i64) -> i64 => (fn(m: i64) => m + 1)(n)\n",
                "const fn same<T>(x: T) -> T => (fn(b: T) -> T => b)(x)\n",
                "const fn doubled<T>(x: T) -> T requires add_(T, T) -> T => (fn(b: T) -> T => b + b)(x)\n",
                "fn hooked(x: i64) -> i64 {\n",
                "    state total: i64 = 0\n",
                "    when {\n",
                "        let seen = total\n",
                "        total = (fn(b: i64) -> i64 => b + seen + x)(1)\n",
                "        return total\n",
                "    }\n",
                "}\n",
                "struct Quote {\n",
                "    bid: i64\n",
                "    ask: i64\n",
                "}\n",
                "fn feed(step: i64) -> Quote {\n",
                "    when { return delta<Quote>(bid: step) }\n",
                "}\n",
                "fn read_bid(q: Quote) -> i64 {\n",
                "    when valid(q.bid) { return (fn(b: i64) -> i64 => b + q.bid)(7) }\n",
                "}\n",
                "fn read_looked(q: Quote) -> i64 {\n",
                "    when valid(q.bid) { return (fn() -> i64 => ({\"bid\": q.bid})[\"bid\"])() }\n",
                "}\n",
                "fn read_aliased(q: Quote) -> i64 {\n",
                "    when valid(q.bid) {\n",
                "        return (fn() -> i64 {\n",
                "            let x = q.bid\n",
                "            return x\n",
                "        })()\n",
                "    }\n",
                "}\n",
                "fn read_within(q: Quote) -> i64 {\n",
                "    when valid(q.bid) { return (fn() -> i64 => (fn() -> i64 => q.bid)())() }\n",
                "}\n",
                "fn fed_bid(step: i64) -> i64 => read_bid(feed(step))\n",
                "fn fed_looked(step: i64) -> i64 => read_looked(feed(step))\n",
                "fn fed_aliased(step: i64) -> i64 => read_aliased(feed(step))\n",
                "fn fed_within(step: i64) -> i64 => read_within(feed(step))\n",
                "test the_calls_run {\n",
                "    let x = Mixed(a: (1, 2), b: \"z\", c: 3)\n",
                "    assert probe(x)\n",
                "    assert fields(x, 10) == 31\n",
                "    assert twice(3) == 12\n",
                "    assert inferred(4) == 5\n",
                "}\n",
                "test an_instance_places_the_call {\n",
                "    assert same(4) == 4\n",
                "    assert same(\"s\") == \"s\"\n",
                "    assert doubled(5) == 10\n",
                "    assert doubled(1.5) == 3.0\n",
                "}\n",
                "test a_hook_calls_it {\n",
                "    assert eval hooked(x: [1, 5]) == [2, 8]\n",
                "}\n",
                "test a_hook_reads_only_the_child {\n",
                "    assert eval fed_bid(step: [3, 5]) == [10, 12]\n",
                "    assert eval fed_looked(step: [7]) == [7]\n",
                "    assert eval fed_aliased(step: [7]) == [7]\n",
                "    assert eval fed_within(step: [7]) == [7]\n",
                "}\n",
            )
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  review.direct::the_calls_run\n\
         passed   executable  review.direct::an_instance_places_the_call\n\
         passed   executable  review.direct::a_hook_calls_it\n\
         passed   executable  review.direct::a_hook_reads_only_the_child\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 4 passed, 0 failed, 0 not run\n"
    );
}
