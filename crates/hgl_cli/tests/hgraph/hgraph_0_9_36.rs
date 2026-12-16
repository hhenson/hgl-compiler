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

/// RED-5, TYPE-14: an ordered fold of an `i64?` accumulator whose combiner
/// is a graph giving a widened `i64` connection. The fold step's switch
/// checks the present branch's terminal against its output (hgraph#2189),
/// so the combiner's result gets a child-owned terminal.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_ordered_fold_widens_its_combiner_result_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("widened-fold");
    let file = write(
        &root,
        "demo.fold.hgl",
        r#"module demo.fold

fn plain(x: i64?) -> i64 {
    when { return 5 }
}

fn combine(accumulated: i64?, member: i64?) -> i64? => plain(member)

export fn fold(values: list<i64?>, seed: i64) -> i64? =>
    reduce<i64?, i64?, list<i64?>>(combine, values, seed)

test widened_combiner {
    assert eval fold(values: [[2]], seed: [1]) == [delta<i64?>(value: 5)]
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
/// (`HGRAPH_TAG`, `HGRAPH_COMMIT`) built without Arrow, each on one line of
/// its stamp, and refuses, before it looks for hgraph's package, the shared
/// cases of `scripts/tests/sdk-stamps.txt` that break any of these or hold
/// a NUL or CR byte. The package is the checked SDK's:
/// a build directory configured for another SDK, reconfigured for this one,
/// and a fresh one given another package directory, find it there, as one
/// does an SDK and dependencies whose paths hold `=`. Ninja is the
/// dependency prefix's, or else the one CMake finds (hgl-compiler#1775).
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
    // The dependency prefix's own CMake and Ninja where it has them, else
    // those on `PATH`: CMake is run by name, and finds Ninja itself, as an
    // absolute path (a bare `CMAKE_MAKE_PROGRAM=ninja` is not run from
    // `PATH`).
    let cmake = Some(deps.join("bin/cmake"))
        .filter(|own| own.exists())
        .unwrap_or_else(|| "cmake".into());
    let ninja = Some(deps.join("bin/ninja")).filter(|own| own.exists());
    let root = scratch("runtime-sdk-identity");
    let configure =
        |name: &str, sdk: &std::path::Path, deps: &std::path::Path, extra: &[String]| {
            std::process::Command::new(&cmake)
                .arg("-S")
                .arg(crate::common::workspace().join("runtime/hgraph"))
                .arg("-B")
                .arg(root.join(format!("build-{name}")))
                .args(["-G", "Ninja", "-DBUILD_TESTING=OFF"])
                .args(
                    ninja
                        .iter()
                        .map(|ninja| format!("-DCMAKE_MAKE_PROGRAM={}", ninja.display())),
                )
                .arg(format!("-DHGL_HGRAPH_SDK={}", sdk.display()))
                .arg(format!("-DHGL_HGRAPH_DEPS={}", deps.display()))
                .args(extra)
                .output()
                .expect("CMake runs")
        };
    let tag = crate::common::HGRAPH_TAG;
    let commit = crate::common::HGRAPH_COMMIT;
    let other = "07ec1072b4e9cd2ba3a74f4ebf93c3c286e2d274";
    let pinned = format!("tag={tag}\ncommit={commit}\narrow=off\n");
    // Of the shared cases (`scripts/tests/sdk-stamps.txt`), the project
    // refuses those that break the tag, the commit, Arrow or the bytes
    // before it looks for a package, and takes the others, whatever their
    // build type, which it does not read: those are put in a copy of the
    // SDK, which it configures from.
    let cases =
        std::fs::read_to_string(crate::common::workspace().join("scripts/tests/sdk-stamps.txt"))
            .unwrap();
    let stamped = root.join("stamped-sdk");
    let status = std::process::Command::new("cp")
        .arg("-a")
        .arg(&sdk)
        .arg(&stamped)
        .status()
        .expect("cp runs");
    assert!(status.success());
    let mut counted = 0;
    for line in cases
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
    {
        let parts: Vec<&str> = line.splitn(4, '|').map(str::trim).collect();
        let [broken, _build, name, stamp] = parts[..] else {
            panic!("a stamp case is BROKEN | BUILD | NAME | STAMP: {line}");
        };
        let stamp = stamp
            .replace("{long}", &"x".repeat(100_000))
            .replace("{tag-dashed}", &tag.replace('.', "-"))
            .replace("{tag}", tag)
            .replace("{commit}", commit)
            .replace("{other}", other)
            .replace("\\n", "\n")
            .replace("\\r", "\r")
            .replace("\\0", "\0");
        counted += 1;
        let build = format!("case-{name}");
        if matches!(broken, "-" | "build-type") {
            std::fs::write(stamped.join("hgl-sdk.txt"), stamp).unwrap();
            let output = configure(&build, &stamped, &deps, &[]);
            assert!(output.status.success(), "{name}: {}", text(&output.stderr));
            continue;
        }
        let stub = root.join(&build);
        std::fs::create_dir_all(&stub).unwrap();
        std::fs::write(stub.join("hgl-sdk.txt"), stamp).unwrap();
        let output = configure(&build, &stub, &deps, &[]);
        // CMake wraps a message's lines.
        let said = text(&output.stderr)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!output.status.success(), "{name}: {said}");
        assert!(said.contains("in hgl-sdk.txt, not one"), "{name}: {said}");
    }
    assert!(counted > 30, "{counted} cases");

    // Another SDK, stamped as this one but holding a package of its own
    // that links nothing, as a build directory may have been configured for.
    let stale = root.join("stale-sdk");
    let package = stale.join("lib/cmake/hgraph");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(stale.join("hgl-sdk.txt"), &pinned).unwrap();
    std::fs::write(
        package.join("hgraphConfig.cmake"),
        "foreach(target hgraph::runtime hgraph::wiring fmt::fmt)\n\
         \x20   if(NOT TARGET ${target})\n\
         \x20       add_library(${target} INTERFACE IMPORTED)\n\
         \x20   endif()\n\
         endforeach()\n",
    )
    .unwrap();
    let found_package = |name: &str, package: &str| {
        let cache =
            std::fs::read_to_string(root.join(format!("build-{name}/CMakeCache.txt"))).unwrap();
        let entry = format!("{package}_DIR:PATH=");
        let line = cache
            .lines()
            .find_map(|line| line.strip_prefix(entry.as_str()))
            .unwrap_or_default()
            .to_string();
        std::fs::canonicalize(&line).unwrap_or_else(|_| std::path::PathBuf::from(line))
    };
    let found = |name: &str| found_package(name, "hgraph");
    let real_sdk = std::fs::canonicalize(&sdk).unwrap();
    let output = configure("reconfigured", &stale, &deps, &[]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(found("reconfigured").starts_with(std::fs::canonicalize(&stale).unwrap()));
    let output = configure("reconfigured", &sdk, &deps, &[]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(
        found("reconfigured").starts_with(&real_sdk),
        "{}",
        found("reconfigured").display()
    );
    let output = configure(
        "fresh-stale-package",
        &sdk,
        &deps,
        &[format!("-Dhgraph_DIR={}", package.display())],
    );
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(
        found("fresh-stale-package").starts_with(&real_sdk),
        "{}",
        found("fresh-stale-package").display()
    );

    let output = configure("pinned", &sdk, &deps, &[]);
    assert!(output.status.success(), "{}", text(&output.stderr));

    // An SDK and dependencies under paths holding `=` are found there, whole,
    // configured fresh and again.
    let copy = |from: &std::path::Path, to: &std::path::Path| {
        let status = std::process::Command::new("cp")
            .arg("-a")
            .arg(from)
            .arg(to)
            .status()
            .expect("cp runs");
        assert!(status.success(), "{} to {}", from.display(), to.display());
    };
    let equals_sdk = root.join("sdk=0.9.36");
    copy(&sdk, &equals_sdk);
    let equals_deps = root.join("deps=v1");
    std::fs::create_dir_all(&equals_deps).unwrap();
    for part in ["include", "lib"] {
        copy(&deps.join(part), &equals_deps.join(part));
    }
    let (equals_sdk, equals_deps) = (
        std::fs::canonicalize(&equals_sdk).unwrap(),
        std::fs::canonicalize(&equals_deps).unwrap(),
    );
    for round in ["fresh", "again"] {
        let output = configure("equals", &equals_sdk, &equals_deps, &[]);
        assert!(output.status.success(), "{round}: {}", text(&output.stderr));
        let hgraph = found_package("equals", "hgraph");
        assert!(
            hgraph.starts_with(&equals_sdk),
            "{round}: {}",
            hgraph.display()
        );
        let fmt = found_package("equals", "fmt");
        assert!(fmt.starts_with(&equals_deps), "{round}: {}", fmt.display());
    }
}
