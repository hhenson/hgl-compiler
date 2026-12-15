//! Programs that hgraph 0.9.36 first refused to build or wire, run
//! through the C++ emitter and native runtime (hgl-compiler#1775).

use super::{hgl_in, scratch, sdk_named, text, write};

/// FN-14 and RED-5: an ordered fold's callback captures a connection and a
/// value. hgraph 0.9.36 maps a `std::tuple` to its native tuple value
/// (hgraph#2000), which a connection has none of, so the captures are held
/// in the library's own `hglrt::captures`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn ordered_reduction_captures_a_connection_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("ordered-captures");
    let file = write(
        &root,
        "demo.ordered_captures.hgl",
        r#"module demo.ordered_captures

fn biased(values: list<i64>, scale: i64) -> i64 {
    let bias = 1
    return reduce(fn(acc: i64, member: i64) => acc + member * scale + bias, values, 0)
}

test a_fold_captures_a_connection_and_a_value {
    assert eval biased(values: [[1, 2], _], scale: [2, 3]) == [8, 11]
}
"#,
    );
    let tested = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&tested.stdout);
    assert_eq!(
        tested.status.code(),
        Some(0),
        "{stdout}{}",
        text(&tested.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 1 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// TYPE-14 and CTRL-2: a temporal `if` whose branch gives a connection of
/// `i64` where `i64?` is taken. hgraph 0.9.36 checks a switch branch's
/// terminal schema against the switch's output and not the widened view
/// (hgraph#2189), so the widened result gets a child-owned terminal: one
/// widened in the branch, one widened by a called graph whose result is a
/// view of its `i64` producer, and one held by a local first.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_switch_branch_widens_its_result_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("widened-branch");
    let file = write(
        &root,
        "demo.widened_branch.hgl",
        r#"module demo.widened_branch

fn plus_one(x: i64) -> i64 => x + 1

fn pick(flag: bool, b: i64, a: i64?) -> i64? => if flag { a } else { plus_one(b) }

fn widen(x: i64) -> i64? => plus_one(x)

fn pick_widened(flag: bool, b: i64, a: i64?) -> i64? => if flag { a } else { widen(b) }

fn pick_held(flag: bool, b: i64, a: i64?) -> i64? {
    if flag { a } else {
        let held: i64? = plus_one(b)
        held
    }
}

test a_branch_widens_its_result {
    assert eval pick(flag: [true, false, _], b: [1, _, 2], a: [delta<i64?>(), _, _]) ==
        [delta<i64?>(), 2, 3]
}

test a_called_graph_widens_a_branch_result {
    assert eval pick_widened(flag: [true, false, _], b: [1, _, 2], a: [delta<i64?>(), _, _]) ==
        [delta<i64?>(), 2, 3]
}

test a_local_holds_a_widened_branch_result {
    assert eval pick_held(flag: [true, false, _], b: [1, _, 2], a: [delta<i64?>(), _, _]) ==
        [delta<i64?>(), 2, 3]
}
"#,
    );
    let tested = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&tested.stdout);
    assert_eq!(
        tested.status.code(),
        Some(0),
        "{stdout}{}",
        text(&tested.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 3 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// TIME-7, END-3: a dictionary of scalars written directly stays quiet where
/// an evaluation's writes cancel, read through `all_valid`, `delta_value`
/// and two handlers (hgraph#2005); a set's staged writes stay quiet too
/// (hgraph#2188).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn cancelled_keyed_writes_stay_quiet_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("cancelled-keyed-writes");
    let file = write(
        &root,
        "demo.cancelled_keyed.hgl",
        r#"module demo.cancelled_keyed

fn observes_all_valid(step: i64) -> dict<i64, i64> {
    inject out
    when {
        if step == 1 { return [5: 1] }
        out = delta<dict<i64, i64>>(updated: [8: step])
        if all_valid(out) { out = delta<dict<i64, i64>>(removed: [8]) }
    }
}

fn observes_delta(step: i64) -> dict<i64, i64> {
    inject out
    when {
        if step == 1 { return [5: 1] }
        let change = delta<dict<i64, i64>>(updated: [8: step])
        out = change
        if delta_value(out) == change { out = delta<dict<i64, i64>>(removed: [8]) }
    }
}

fn two_handlers(step: i64) -> dict<i64, i64> {
    inject out
    when {
        if step == 1 { return [5: 1] }
        if step == 2 { out = delta<dict<i64, i64>>(updated: [8: 1]) }
    }
    when {
        if step == 2 { out = delta<dict<i64, i64>>(removed: [8]) }
    }
}

fn sequenced(step: i64) -> set<i64> {
    inject out
    when {
        if step == 1 { return [5] }
        if step == 2 {
            out = delta<set<i64>>(removed: [8])
            out = delta<set<i64>>(added: [8])
            out = delta<set<i64>>(removed: [8])
        }
    }
}

test all_valid_reads_a_direct_write { assert eval observes_all_valid(step: [1, 2]) == [[5: 1], _] }
test delta_value_reads_a_direct_write { assert eval observes_delta(step: [1, 2]) == [[5: 1], _] }
test two_handlers_cancel_quietly { assert eval two_handlers(step: [1, 2]) == [[5: 1], _] }
test a_set_stays_staged { assert eval sequenced(step: [1, 2]) == [[5], _] }
"#,
    );
    let tested = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&tested.stdout);
    assert_eq!(
        tested.status.code(),
        Some(0),
        "{stdout}{}",
        text(&tested.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 4 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// The runtime library's project takes the SDK of the pinned tag and commit
/// (`HGRAPH_TAG`, `HGRAPH_COMMIT`) built without Arrow, and refuses one of
/// the tag at another commit or built with Arrow, before it looks for
/// hgraph's package (hgl-compiler#1775).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_runtime_takes_only_the_sdk_of_the_locked_commit() {
    if !sdk_named() {
        return;
    }
    let sdk = std::path::PathBuf::from(std::env::var_os("HGL_HGRAPH_SDK").unwrap());
    let deps = std::path::PathBuf::from(
        std::env::var_os("HGL_HGRAPH_DEPS").expect("HGL_HGRAPH_DEPS names the SDK's dependencies"),
    );
    let tool = |name: &str| {
        let own = deps.join("bin").join(name);
        if own.exists() {
            own
        } else {
            std::path::PathBuf::from(name)
        }
    };
    let root = scratch("runtime-sdk-identity");
    let configure = |name: &str, sdk: &std::path::Path| {
        std::process::Command::new(tool("cmake"))
            .arg("-S")
            .arg(crate::common::workspace().join("runtime/hgraph"))
            .arg("-B")
            .arg(root.join(format!("build-{name}")))
            .args(["-G", "Ninja", "-DBUILD_TESTING=OFF"])
            .arg(format!("-DCMAKE_MAKE_PROGRAM={}", tool("ninja").display()))
            .arg(format!("-DHGL_HGRAPH_SDK={}", sdk.display()))
            .arg(format!("-DHGL_HGRAPH_DEPS={}", deps.display()))
            .output()
            .expect("CMake runs")
    };
    let tag = crate::common::HGRAPH_TAG;
    let commit = crate::common::HGRAPH_COMMIT;
    for (name, stamp, missing) in [
        (
            "other-commit",
            format!("tag={tag}\ncommit=07ec1072b4e9cd2ba3a74f4ebf93c3c286e2d274\narrow=off\n"),
            format!("commit={commit}"),
        ),
        (
            "arrow",
            format!("tag={tag}\ncommit={commit}\narrow=on\n"),
            "arrow=off".to_string(),
        ),
    ] {
        let stub = root.join(name);
        std::fs::create_dir_all(&stub).unwrap();
        std::fs::write(stub.join("hgl-sdk.txt"), stamp).unwrap();
        let output = configure(name, &stub);
        let said = text(&output.stderr);
        assert!(!output.status.success(), "{said}");
        assert!(said.contains(&format!("has no `{missing}`")), "{said}");
    }
    let output = configure("pinned", &sdk);
    assert!(output.status.success(), "{}", text(&output.stderr));
}
