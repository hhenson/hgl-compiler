//! Integration regressions for hgraph 0.9.36, run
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

/// TIME-7, END-3 through END-5, SET-1: keep direct scalar add/remove
/// cancellation quiet. Staging protects nested restore (#1070), atomic
/// dictionary invalidation and whole writes (hgraph#2198, hgraph#2199)
/// and set cancellation (hgraph#2188).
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

# TIME-7, END-3, END-4: cancel inside a held child, then withdraw and
# replace it. Only the replacement removes 10. A cycle after an invalidation
# starts afresh.
fn nested(step: i64) -> dict<i64, dict<i64, i64>> {
    inject out
    when {
        if step == 1 { return [1: [10: 100], 2: []] }
        let add = delta<dict<i64, dict<i64, i64>>>(updated: [1: delta<dict<i64, i64>>(updated: [12: 200])])
        if step == 2 {
            out = add
            out = delta<dict<i64, dict<i64, i64>>>(updated: [1: delta<dict<i64, i64>>(removed: [12])])
        }
        if step == 3 {
            out = delta<dict<i64, dict<i64, i64>>>(removed: [1])
            out = add
        }
        if step == 4 {
            out = add
            invalidate(out)
        }
        if step == 5 { out = [1: [12: 200], 2: []] }
    }
}

test nested_writes_publish_only_the_net_change {
    assert eval nested(step: [1, 2, 3, 4, 5]) == [
        [1: [10: 100], 2: []],
        _,
        delta<dict<i64, dict<i64, i64>>>(updated: [1: delta<dict<i64, i64>>(updated: [12: 200], removed: [10])]),
        _,
        [1: [12: 200], 2: []],
    ]
}

# TYPE-16: an atomic entry's delta is the whole fill. Observe every wake
# through a scalar, which ticks where a trace of equal deltas could hide one.
struct Fill {
    quantity: i64
}

fn fills(step: i64) -> dict<i64, atomic<Fill>> {
    inject out
    when {
        if step == 1 { return delta<dict<i64, atomic<Fill>>>(updated: [1: Fill(quantity: 10)]) }
        if step == 2 {
            let add = delta<dict<i64, atomic<Fill>>>(updated: [8: Fill(quantity: 80)])
            out = add
            out = delta<dict<i64, atomic<Fill>>>(removed: [8])
        }
        if step == 3 {
            out = delta<dict<i64, atomic<Fill>>>(updated: [1: Fill(quantity: 11)])
        }
    }
}

fn observe(fills: dict<i64, atomic<Fill>>) -> i64 {
    when {
        if valid(fills[1]) { return fills[1].quantity + delta_value(fills).updated[1].quantity }
        return -1
    }
}

fn quantities(step: i64) -> i64 => observe(fills(step))

test atomic_entries_cancel_and_republish {
    assert eval quantities(step: [1, 2, 3]) == [20, _, 22]
}

# END-4, END-5, SET-1: observe every wake, even when the final output is
# invalid. Only published validity and membership changes wake keys.
fn invalidating(step: i64) -> dict<i64, atomic<Fill>> {
    inject out
    when {
        if step == 0 {
            out = delta<dict<i64, atomic<Fill>>>(updated: [8: Fill(quantity: 80)])
            invalidate(out)
            return
        }
        out = delta<dict<i64, atomic<Fill>>>(updated: [1: Fill(quantity: step)])
    }
}

fn awake(fills: dict<i64, atomic<Fill>>) -> bool {
    when valid([]) { return valid(fills) }
}

fn key_wake(members: set<i64>) -> bool {
    when valid([]) { return valid(members) }
}

fn dictionary_wakes(step: i64) -> bool => awake(invalidating(step))
fn membership_wakes(step: i64) -> bool => key_wake(keys(invalidating(step)))

test unset_stays_quiet {
    assert eval dictionary_wakes(step: [0, 1, 2, 0, 1]) == [_, true, true, false, true]
}

test same_keys_stay_quiet {
    assert eval membership_wakes(step: [1, 2, 0, 1]) == [true, _, false, true]
}

# TIME-7, END-3, END-5, SET-1: the order of a whole write and a delta
# matters. Observe every wake of the completed book and of its keys.
fn seed(step: i64) -> dict<i64, atomic<Fill>> {
    when { return delta<dict<i64, atomic<Fill>>>(updated: [1: Fill(quantity: 10)]) }
}

fn whole_book(step: i64, seed_book: dict<i64, atomic<Fill>>) -> dict<i64, atomic<Fill>> {
    inject out
    when {
        if step == 0 { return {:} }
        if step == 1 {
            out = seed_book
            return delta<dict<i64, atomic<Fill>>>(removed: [1])
        }
        if step == 2 { return seed_book }
        if step == 3 {
            out = {:}
            return delta<dict<i64, atomic<Fill>>>(updated: [1: Fill(quantity: 11)])
        }
        if step == 5 {
            out = delta<dict<i64, atomic<Fill>>>(removed: [1])
            return seed_book
        }
        out = delta<dict<i64, atomic<Fill>>>(updated: [1: Fill(quantity: 12)])
        return {:}
    }
}

fn amount(book: dict<i64, atomic<Fill>>) -> i64 {
    when valid([]) {
        if valid(book[1]) { return book[1].quantity }
        return 0
    }
}

fn whole_amount(step: i64) -> i64 => amount(whole_book(step, seed(step)))
fn whole_keys(step: i64) -> bool => key_wake(keys(whole_book(step, seed(step))))

test whole_then_remove_is_silent {
    assert eval whole_amount(step: [0, 1, 4, 2]) == [0, _, _, 10]
}

test cancelled_whole_writes_leave_keys_quiet {
    assert eval whole_keys(step: [0, 1, 4, 2]) == [true, _, _, true]
}

test whole_clear_then_restore_updates_the_entry {
    assert eval whole_amount(step: [2, 3, 5]) == [10, 11, 10]
}

test whole_clear_then_restore_leaves_keys_quiet {
    assert eval whole_keys(step: [2, 3, 5]) == [true, _, _]
}

test all_valid_reads_a_direct_write { assert eval observes_all_valid(step: [1, 2]) == [[5: 1], _] }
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
        stdout.ends_with("executable cases: 11 passed, 0 failed, 0 not run\n"),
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
/// does an SDK and dependencies whose paths hold `=`, and the libraries it
/// links are the checked SDK's own, even where another SDK is below it.
/// A library another configuration imports or maps to, NOCONFIG's where no
/// build type is given among them, is refused at configure, and a library
/// linked to another SDK's since the last build is refused when the runtime
/// links again; a versioned library's link in its own `lib` is selected
/// with a build type, without one, and by a multi-config generator.
/// A path is resolved as the system follows it: `..` after the link before
/// it, and a leading `~` as part of a name (hgl-compiler#1847).
/// Each SDK it configures from is a private copy, and the caller's SDK,
/// named through a symlink, is left as it was. Ninja is the dependency
/// prefix's, or else the one CMake finds (hgl-compiler#1775).
#[cfg(unix)]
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
    // Each configure also writes, by a project include, for each build
    // configuration, the library file each hgraph target the runtime links
    // resolves to, one path a line, as CMake resolves it:
    // `$<TARGET_FILE:...>`; and the runtime library's own file.
    let probe = root.join("linked-probe.cmake");
    std::fs::write(
        &probe,
        "cmake_language(DEFER DIRECTORY \"${CMAKE_SOURCE_DIR}\" CALL file GENERATE\n\
         \x20   OUTPUT \"${CMAKE_BINARY_DIR}/hgraph-linked-$<CONFIG>.txt\"\n\
         \x20   CONTENT \"$<TARGET_FILE:hgraph::runtime>\\n$<TARGET_FILE:hgraph::wiring>\\n\")\n\
         cmake_language(DEFER DIRECTORY \"${CMAKE_SOURCE_DIR}\" CALL file GENERATE\n\
         \x20   OUTPUT \"${CMAKE_BINARY_DIR}/hglrt-file-$<CONFIG>.txt\"\n\
         \x20   CONTENT \"$<TARGET_FILE:hglrt>\")\n",
    )
    .unwrap();
    // A `-G` in `extra` takes the place of Ninja. The build type and the
    // configurations are those `extra` gives, none where it gives none:
    // CMake's own variables of those names in the environment, which it
    // would otherwise take, are not passed on.
    let configure =
        |name: &str, sdk: &std::path::Path, deps: &std::path::Path, extra: &[String]| {
            std::process::Command::new(&cmake)
                .arg("-S")
                .arg(crate::common::workspace().join("runtime/hgraph"))
                .arg("-B")
                .arg(root.join(format!("build-{name}")))
                .args(
                    (!extra.iter().any(|arg| arg.starts_with("-G")))
                        .then_some(["-G", "Ninja"])
                        .into_iter()
                        .flatten(),
                )
                .arg("-DBUILD_TESTING=OFF")
                .args(
                    ninja
                        .iter()
                        .map(|ninja| format!("-DCMAKE_MAKE_PROGRAM={}", ninja.display())),
                )
                .arg(format!("-DHGL_HGRAPH_SDK={}", sdk.display()))
                .arg(format!("-DHGL_HGRAPH_DEPS={}", deps.display()))
                .arg(format!("-DCMAKE_PROJECT_INCLUDE={}", probe.display()))
                .args(extra)
                .env_remove("CMAKE_BUILD_TYPE")
                .env_remove("CMAKE_CONFIGURATION_TYPES")
                .output()
                .expect("CMake runs")
        };

    // The resolver those checks use, given a source directory that is not
    // where CMake is launched: a link's target `~current` is a name and not
    // an absolute path, and a relative path is the source directory's, a
    // leading `~` in it or not (hgl-compiler#1847).
    let source = root.join("paths");
    std::fs::create_dir_all(source.join("actual")).unwrap();
    for (link, target) in [
        ("~current", "actual"),
        ("plain", "actual"),
        ("to-tilde", "~current"),
    ] {
        std::os::unix::fs::symlink(target, source.join(link)).unwrap();
    }
    let source = std::fs::canonicalize(&source).unwrap();
    let resolve = root.join("resolve.cmake");
    std::fs::write(
        &resolve,
        "include(\"${PATHS}\")\nset(CMAKE_CURRENT_SOURCE_DIR \"${SOURCE}\")\n\
         _hglrt_real_path(\"${GIVEN}\" resolved)\nmessage(\"${resolved}\")\n",
    )
    .unwrap();
    let paths = crate::common::workspace().join("runtime/hgraph/cmake/hglrtPaths.cmake");
    let absolute = source.join("to-tilde").display().to_string();
    for given in [absolute.as_str(), "~current", "plain"] {
        let output = std::process::Command::new(&cmake)
            .current_dir(&root)
            .arg(format!("-DPATHS={}", paths.display()))
            .arg(format!("-DSOURCE={}", source.display()))
            .arg(format!("-DGIVEN={given}"))
            .arg("-P")
            .arg(&resolve)
            .output()
            .expect("CMake runs");
        assert!(output.status.success(), "{given}: {}", text(&output.stderr));
        assert_eq!(
            text(&output.stderr).trim_end(),
            source.join("actual").display().to_string(),
            "{given}"
        );
    }

    let tag = crate::common::HGRAPH_TAG;
    let commit = crate::common::HGRAPH_COMMIT;
    let other = "07ec1072b4e9cd2ba3a74f4ebf93c3c286e2d274";
    let pinned = format!("tag={tag}\ncommit={commit}\narrow=off\n");

    // The caller's SDK is only read. It is named here, as a caller may name
    // it, through a symlink to a tree of symlinks: each of its entries an
    // absolute symlink to the SDK's own, its stamp and hgraph's package
    // files included, but the directories down to that package, `lib`,
    // `lib/cmake` and `lib/cmake/hgraph`, which are directories of such
    // symlinks; and `unused-links`, a directory of links nothing uses: one
    // leading nowhere and two to that directory itself. The links, and the files they lead to, must be
    // byte for byte as they were at the end.
    let referent = std::fs::canonicalize(&sdk).unwrap();
    let linked_tree = root.join("caller-links");
    let mut levels = vec![(referent.clone(), linked_tree.clone())];
    for part in ["lib", "cmake", "hgraph", ""] {
        let (from, to) = levels.pop().unwrap();
        std::fs::create_dir(&to).unwrap();
        for entry in std::fs::read_dir(&from).unwrap() {
            let entry = entry.unwrap().path();
            let name = entry.file_name().unwrap();
            if name == part {
                levels.push((entry.clone(), to.join(name)));
            } else {
                std::os::unix::fs::symlink(&entry, to.join(name)).unwrap();
            }
        }
        if part.is_empty() {
            break;
        }
    }
    let docs = linked_tree.join("unused-links");
    std::fs::create_dir(&docs).unwrap();
    std::os::unix::fs::symlink(root.join("no-such-doc"), docs.join("dangling")).unwrap();
    std::os::unix::fs::symlink(&docs, docs.join("self")).unwrap();
    std::os::unix::fs::symlink(".", docs.join("here")).unwrap();
    // The stamp, hgraph's targets file and each build type's part of it the
    // SDK has (`hgraphTargets-release.cmake`, `-debug`, ...) are links.
    let package = linked_tree.join("lib/cmake/hgraph");
    let mut linked = vec![
        linked_tree.join("hgl-sdk.txt"),
        package.join("hgraphTargets.cmake"),
    ];
    for entry in std::fs::read_dir(&package).unwrap() {
        let entry = entry.unwrap().path();
        let name = entry.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("hgraphTargets-") && name.ends_with(".cmake") {
            linked.push(entry);
        }
    }
    assert!(
        linked.len() > 2,
        "hgraph's package has no build type's targets"
    );
    for linked in linked {
        let link = std::fs::read_link(&linked).unwrap();
        assert!(link.is_absolute(), "{}", linked.display());
    }
    let caller = root.join("caller-sdk");
    std::os::unix::fs::symlink(&linked_tree, &caller).unwrap();
    let before = (tree_contents(&caller), tree_contents(&referent));
    // A private SDK in `to`, a new directory: a copy of each of the caller's
    // SDK's entries but its stamp, its links kept as they are, and a stamp
    // of `stamp` of its own, a new regular file. hgraph's two libraries the
    // runtime links are made the copy's own (`private_file`), as is each
    // file the test later writes, renames or touches, before it does.
    let private_sdk = |to: &std::path::Path, stamp: &str| {
        let from = std::fs::canonicalize(&caller).unwrap();
        std::fs::create_dir(to).unwrap();
        for entry in std::fs::read_dir(&from).unwrap() {
            let entry = entry.unwrap().path();
            let name = entry.file_name().unwrap();
            if name == "hgl-sdk.txt" {
                continue;
            }
            copy(&entry, to);
        }
        for library in ["libhgraph_runtime", "libhgraph_wiring"] {
            private_file(
                to,
                &format!("lib/{library}{}", std::env::consts::DLL_SUFFIX),
            );
        }
        std::fs::write(to.join("hgl-sdk.txt"), stamp).unwrap();
        assert!(
            std::fs::symlink_metadata(to.join("hgl-sdk.txt"))
                .unwrap()
                .is_file()
        );
        std::fs::canonicalize(to).unwrap()
    };

    // Of the shared cases (`scripts/tests/sdk-stamps.txt`), the project
    // refuses those that break the tag, the commit, Arrow or the bytes
    // before it looks for a package, and takes the others, whatever their
    // build type, which it does not read: those are put in a private SDK,
    // which it configures from.
    let cases =
        std::fs::read_to_string(crate::common::workspace().join("scripts/tests/sdk-stamps.txt"))
            .unwrap();
    let stamped = private_sdk(&root.join("stamped-sdk"), &pinned);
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

    // A build directory's cached build type.
    let cached_build_type = |name: &str| {
        let cache =
            std::fs::read_to_string(root.join(format!("build-{name}/CMakeCache.txt"))).unwrap();
        cache
            .lines()
            .find_map(|line| line.strip_prefix("CMAKE_BUILD_TYPE:STRING="))
            .expect("a cached build type")
            .to_string()
    };
    // The package a build directory's cache names, as its real path.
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
    // The directories of the hgraph library files a build directory links,
    // in any of its configurations, as CMake resolved them (each path
    // whole, spaces and all).
    let linked = |name: &str| {
        let mut directories = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(root.join(format!("build-{name}"))).unwrap() {
            let entry = entry.unwrap().path();
            let file = entry.file_name().unwrap().to_string_lossy().into_owned();
            if file.starts_with("hgraph-linked-") && file.ends_with(".txt") {
                directories.extend(
                    std::fs::read_to_string(&entry)
                        .unwrap()
                        .lines()
                        .map(|line| std::path::Path::new(line).parent().unwrap().to_path_buf()),
                );
            }
        }
        assert!(!directories.is_empty(), "{name} links no hgraph library");
        directories
    };
    // Only the relink check needs a real build. Leave parallelism to the
    // caller (Ninja jobserver or CMAKE_BUILD_PARALLEL_LEVEL).
    let build = || {
        std::process::Command::new(&cmake)
            .arg("--build")
            .arg(root.join("build-relinked"))
            .args(["--target", "hglrt"])
            .output()
            .expect("CMake runs")
    };
    // The runtime library a single-config build directory builds.
    let hglrt_file = |name: &str, build_type: &str| {
        std::path::PathBuf::from(
            std::fs::read_to_string(root.join(format!("build-{name}/hglrt-file-{build_type}.txt")))
                .unwrap(),
        )
    };

    // The checked SDK, and two others stamped as it is, as a build
    // directory may have been configured for or a package directory named:
    // one beside it and one below it. Each is found where it is named, and,
    // configured again for the checked SDK or given to a fresh configure of
    // it, gives way to the checked SDK's own package and libraries.
    // A space in its path is kept whole.
    let checked = private_sdk(&root.join("checked sdk"), &pinned);
    let own_package = checked.join("lib/cmake/hgraph");
    let own_libraries = std::collections::BTreeSet::from([checked.join("lib")]);
    for (name, stale) in [
        ("beside", private_sdk(&root.join("stale-sdk"), &pinned)),
        ("nested", private_sdk(&checked.join("old"), &pinned)),
    ] {
        let reconfigured = format!("{name}-reconfigured");
        let output = configure(&reconfigured, &stale, &deps, &[]);
        assert!(output.status.success(), "{name}: {}", text(&output.stderr));
        assert_eq!(
            found_package(&reconfigured, "hgraph"),
            stale.join("lib/cmake/hgraph")
        );
        assert_eq!(
            linked(&reconfigured),
            std::collections::BTreeSet::from([stale.join("lib")])
        );
        let output = configure(&reconfigured, &checked, &deps, &[]);
        assert!(output.status.success(), "{name}: {}", text(&output.stderr));
        assert_eq!(
            found_package(&reconfigured, "hgraph"),
            own_package,
            "{name}"
        );
        assert_eq!(linked(&reconfigured), own_libraries, "{name}");

        let given = format!("{name}-given");
        let output = configure(
            &given,
            &checked,
            &deps,
            &[format!(
                "-Dhgraph_DIR={}",
                stale.join("lib/cmake/hgraph").display()
            )],
        );
        assert!(output.status.success(), "{name}: {}", text(&output.stderr));
        assert_eq!(found_package(&given, "hgraph"), own_package, "{name}");
        assert_eq!(linked(&given), own_libraries, "{name}");
    }

    // The checked SDK's `lib` a symlink to another SDK's, nested or beside
    // it, is refused: the package and libraries found through it resolve
    // outside the checked SDK's own `lib`.
    let refused = |name: &str, sdk: &std::path::Path, extra: &[String]| {
        let output = configure(name, sdk, &deps, extra);
        let said = text(&output.stderr)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!output.status.success(), "{name}: {said}");
        assert!(
            said.contains("not in") || said.contains("not a library in"),
            "{name}: {said}"
        );
    };
    for (name, target) in [
        ("lib-to-nested", "old/lib"),
        ("lib-to-beside", "../stale-sdk/lib"),
    ] {
        let linked_sdk = private_sdk(&root.join(name), &pinned);
        if target.starts_with("old/") {
            private_sdk(&linked_sdk.join("old"), &pinned);
        }
        std::fs::remove_dir_all(linked_sdk.join("lib")).unwrap();
        std::os::unix::fs::symlink(target, linked_sdk.join("lib")).unwrap();
        refused(name, &linked_sdk, &[]);
    }

    // A library imported for a build configuration the package does not
    // list, from another SDK below the checked one, is refused when that
    // configuration is configured, as it would be linked.
    let listed_elsewhere = private_sdk(&root.join("debug-elsewhere"), &pinned);
    private_sdk(&listed_elsewhere.join("old"), &pinned);
    let targets = private_file(&listed_elsewhere, "lib/cmake/hgraph/hgraphTargets.cmake");
    let mut config = std::fs::read_to_string(&targets).unwrap();
    config.push_str(&format!(
        "set_target_properties(hgraph::runtime PROPERTIES IMPORTED_LOCATION_DEBUG \"{}\")\n",
        listed_elsewhere
            .join("old/lib")
            .join(format!("libhgraph_runtime{}", std::env::consts::DLL_SUFFIX))
            .display()
    ));
    std::fs::write(&targets, config).unwrap();
    refused(
        "debug-elsewhere",
        &listed_elsewhere,
        &["-DCMAKE_BUILD_TYPE=Debug".to_string()],
    );
    // So is one NOCONFIG maps to, from a configuration the package does
    // not list, when no build type is given: CMake takes NOCONFIG then.
    let mapped_elsewhere = private_sdk(&root.join("noconfig-elsewhere"), &pinned);
    private_sdk(&mapped_elsewhere.join("old"), &pinned);
    let targets = private_file(&mapped_elsewhere, "lib/cmake/hgraph/hgraphTargets.cmake");
    let mut config = std::fs::read_to_string(&targets).unwrap();
    config.push_str(&format!(
        "set_target_properties(hgraph::runtime PROPERTIES MAP_IMPORTED_CONFIG_NOCONFIG SIDE\n\
         \x20   IMPORTED_LOCATION_SIDE \"{}\")\n",
        mapped_elsewhere
            .join("old/lib")
            .join(format!("libhgraph_runtime{}", std::env::consts::DLL_SUFFIX))
            .display()
    ));
    std::fs::write(&targets, config).unwrap();
    refused("noconfig-elsewhere", &mapped_elsewhere, &[]);

    // A versioned library's relative link in the checked SDK's own `lib`
    // is taken, and the link is what is linked.
    let suffix = std::env::consts::DLL_SUFFIX;
    // Each of hgraph's two libraries in `sdk`'s `lib` made a relative link
    // to a versioned file beside it.
    let version_links = |sdk: &std::path::Path| {
        for library in ["libhgraph_runtime", "libhgraph_wiring"] {
            let file = private_file(sdk, &format!("lib/{library}{suffix}"));
            let real = format!("{library}.0.9.36{suffix}");
            std::fs::rename(&file, sdk.join("lib").join(&real)).unwrap();
            std::os::unix::fs::symlink(&real, &file).unwrap();
        }
    };
    let versioned = private_sdk(&root.join("versioned"), &pinned);
    version_links(&versioned);
    // Check the exact files used by PRE_LINK, including the selected
    // configuration of the multi-config generator (#3259).
    let expected = format!(
        "{0}/lib/libhgraph_runtime{suffix}\n{0}/lib/libhgraph_wiring{suffix}\n",
        versioned.display()
    );
    for (name, extra, config) in [
        ("versioned-none", vec![], ""),
        (
            "versioned-Release",
            vec!["-DCMAKE_BUILD_TYPE=Release".to_string()],
            "Release",
        ),
        (
            "versioned-Debug",
            vec!["-DCMAKE_BUILD_TYPE=Debug".to_string()],
            "Debug",
        ),
        (
            "versioned-multi",
            vec!["-GNinja Multi-Config".to_string()],
            "Release",
        ),
    ] {
        let output = configure(name, &versioned, &deps, &extra);
        assert!(output.status.success(), "{name}: {}", text(&output.stderr));
        if extra.is_empty() {
            assert_eq!(cached_build_type(name), "", "{name}");
        }
        assert_eq!(
            linked(name),
            std::collections::BTreeSet::from([versioned.join("lib")]),
            "{name}"
        );
        let files = root.join(format!("build-{name}/hgraph-linked-{config}.txt"));
        assert_eq!(std::fs::read_to_string(files).unwrap(), expected, "{name}");
    }

    // A NOCONFIG mapping to a configuration whose name CMake's `if` takes as
    // false is followed as any other, with no build type: one of hgraph's
    // libraries imported for it from another SDK below the checked one is
    // refused, and both imported for it from the checked SDK's own `lib`,
    // each through its versioned link, are taken and linked.
    let false_like = private_sdk(&root.join("false-like"), &pinned);
    private_sdk(&false_like.join("old"), &pinned);
    version_links(&false_like);
    let targets = private_file(&false_like, "lib/cmake/hgraph/hgraphTargets.cmake");
    let original = std::fs::read_to_string(&targets).unwrap();
    for configuration in ["OFF", "FALSE", "NO", "N", "IGNORE", "NOTFOUND", "0"] {
        let name = format!("false-like-{configuration}");
        let mapping = |target: &str, location: &std::path::Path| {
            format!(
                "set_target_properties(hgraph::{target} PROPERTIES\n\
                 \x20   MAP_IMPORTED_CONFIG_NOCONFIG {configuration}\n\
                 \x20   IMPORTED_LOCATION_{configuration} \"{}\")\n",
                location.display()
            )
        };

        // Leave the foreign configuration unlisted. Only following the
        // NOCONFIG mapping can expose its library to the SDK check.
        let foreign = false_like.join(format!("old/lib/libhgraph_runtime{suffix}"));
        std::fs::write(&targets, original.clone() + &mapping("runtime", &foreign)).unwrap();
        refused(&name, &false_like, &[]);

        // With a Release export on macOS, CMake needs the mapped configuration
        // listed to generate the link (#1806). Give its links distinct names
        // so falling back to Release cannot pass the target-file probe.
        let mut config = original.clone();
        let mut expected = String::new();
        for target in ["runtime", "wiring"] {
            let link = false_like.join(format!("lib/libhgraph_{target}_{configuration}{suffix}"));
            std::os::unix::fs::symlink(format!("libhgraph_{target}{suffix}"), &link).unwrap();
            config.push_str(&format!(
                "set_property(TARGET hgraph::{target} APPEND PROPERTY IMPORTED_CONFIGURATIONS {configuration})\n"
            ));
            config.push_str(&mapping(target, &link));
            expected.push_str(&format!("{}\n", link.display()));
        }
        std::fs::write(&targets, config).unwrap();
        let output = configure(&name, &false_like, &deps, &[]);
        assert!(output.status.success(), "{name}: {}", text(&output.stderr));
        assert_eq!(cached_build_type(&name), "", "{name}");
        assert_eq!(
            std::fs::read_to_string(root.join(format!("build-{name}/hgraph-linked-.txt"))).unwrap(),
            expected,
            "{name}"
        );
    }
    // Refused too: a foreign library for a configuration listed in mixed
    // case, which nothing maps to and CMake reads in upper case; and one
    // reached by `lib/jump/..`, which is the foreign `lib` that `jump` leads
    // into, though as text it is the checked SDK's own.
    let runtime_file = format!("libhgraph_runtime{suffix}");
    std::fs::create_dir(false_like.join("old/lib/below")).unwrap();
    std::os::unix::fs::symlink("../old/lib/below", false_like.join("lib/jump")).unwrap();
    for (name, property, location) in [
        (
            "mixed-case",
            "APPEND PROPERTY IMPORTED_CONFIGURATIONS OtherCfg)\n\
             set_property(TARGET hgraph::runtime PROPERTY IMPORTED_LOCATION_OTHERCFG",
            false_like.join("old/lib").join(&runtime_file),
        ),
        (
            "link-and-parent",
            "PROPERTY IMPORTED_LOCATION_RELEASE",
            false_like.join("lib/jump/..").join(&runtime_file),
        ),
    ] {
        let given = format!(
            "set_property(TARGET hgraph::runtime {property} \"{}\")\n",
            location.display()
        );
        std::fs::write(&targets, original.clone() + &given).unwrap();
        refused(name, &false_like, &[]);
    }
    std::fs::write(&targets, &original).unwrap();

    // Built, then built again once its library is gone, the runtime links;
    // with a library linked since to an older one in another SDK below the
    // checked one, the runtime, linked again, is refused: the library is
    // checked each time it is linked, not only when it changes.
    let relinked = private_sdk(&root.join("relinked"), &pinned);
    private_sdk(&relinked.join("old"), &pinned);
    version_links(&relinked);
    let debug = ["-DCMAKE_BUILD_TYPE=Debug".to_string()];
    let output = configure("relinked", &relinked, &deps, &debug);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let output = build();
    assert!(output.status.success(), "{}", text(&output.stdout));
    let runtime = hglrt_file("relinked", "Debug");
    std::fs::remove_file(&runtime).unwrap();
    let output = build();
    assert!(output.status.success(), "again: {}", text(&output.stdout));
    // The script each link runs takes the SDK's own library, and refuses
    // another SDK's that `lib/jump/..` leads to.
    std::fs::create_dir(relinked.join("old/lib/below")).unwrap();
    std::os::unix::fs::symlink("../old/lib/below", relinked.join("lib/jump")).unwrap();
    for (directory, own) in [("lib", true), ("lib/jump/..", false)] {
        let output = std::process::Command::new(&cmake)
            .arg(format!(
                "-DLIBRARIES={}",
                relinked.join(directory).join(&runtime_file).display()
            ))
            .arg(format!("-DDIRECTORY={}", relinked.join("lib").display()))
            .arg("-P")
            .arg(root.join("build-relinked/hglrt-check-linked.cmake"))
            .output()
            .expect("CMake runs");
        let said = text(&output.stderr);
        assert_eq!(output.status.success(), own, "{directory}: {said}");
        assert!(
            own || said.contains("the runtime links"),
            "{directory}: {said}"
        );
    }
    let library = relinked.join(format!("lib/libhgraph_runtime{suffix}"));
    std::fs::remove_file(&library).unwrap();
    std::os::unix::fs::symlink(format!("../old/lib/libhgraph_runtime{suffix}"), &library).unwrap();
    let older = std::process::Command::new("touch")
        .args(["-t", "200001010000"])
        .arg(private_file(
            &relinked,
            &format!("old/lib/libhgraph_runtime{suffix}"),
        ))
        .status()
        .unwrap();
    assert!(older.success());
    std::fs::remove_file(&runtime).unwrap();
    let output = build();
    let said = text(&output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(!output.status.success(), "relinked: {said}");
    assert!(
        said.contains("the runtime links") && said.contains("not a library in"),
        "relinked: {said}"
    );

    // An SDK and dependencies under paths holding `=` are found there, whole,
    // configured fresh and again.
    let equals_sdk = private_sdk(&root.join("sdk=0.9.36"), &pinned);
    let equals_deps = root.join("deps=v1");
    std::fs::create_dir_all(&equals_deps).unwrap();
    for part in ["include", "lib"] {
        copy(
            &std::fs::canonicalize(deps.join(part)).unwrap(),
            &equals_deps,
        );
    }
    let equals_deps = std::fs::canonicalize(&equals_deps).unwrap();
    for round in ["fresh", "again"] {
        let output = configure("equals", &equals_sdk, &equals_deps, &[]);
        assert!(output.status.success(), "{round}: {}", text(&output.stderr));
        assert_eq!(
            found_package("equals", "hgraph"),
            equals_sdk.join("lib/cmake/hgraph"),
            "{round}"
        );
        assert_eq!(
            found_package("equals", "fmt"),
            equals_deps.join("lib/cmake/fmt"),
            "{round}"
        );
        assert_eq!(
            linked("equals"),
            std::collections::BTreeSet::from([equals_sdk.join("lib")]),
            "{round}"
        );
    }

    assert!(
        (tree_contents(&caller), tree_contents(&referent)) == before,
        "the caller's SDK changed"
    );
}

/// `path` in `root` made `root`'s own, a regular file in directories of
/// `root`'s own that its owner may write, so that writing it writes
/// nothing else: each part of it below `root` that is a symlink is
/// replaced by a copy of what it leads to, a directory by a new directory
/// of its entries copied as `copy` does, and a file by a new file of its
/// bytes. Only `path` is followed: links elsewhere in `root` are left as
/// they are, used or not (hgl-compiler#1775).
#[cfg(unix)]
pub(super) fn private_file(root: &std::path::Path, path: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let mut at = root.to_path_buf();
    for part in std::path::Path::new(path).components() {
        at.push(part);
        if std::fs::symlink_metadata(&at)
            .unwrap()
            .file_type()
            .is_symlink()
        {
            let resolved = std::fs::canonicalize(&at).unwrap();
            std::fs::remove_file(&at).unwrap();
            if resolved.is_dir() {
                std::fs::create_dir(&at).unwrap();
                for entry in std::fs::read_dir(&resolved).unwrap() {
                    copy(&entry.unwrap().path(), &at);
                }
            } else {
                std::fs::copy(&resolved, &at).unwrap();
            }
        }
        let metadata = std::fs::metadata(&at).unwrap();
        let mut permissions = metadata.permissions();
        permissions.set_mode(permissions.mode() | if metadata.is_dir() { 0o700 } else { 0o600 });
        std::fs::set_permissions(&at, permissions).unwrap();
    }
    for part in at.ancestors().take_while(|part| part.starts_with(root)) {
        let kind = std::fs::symlink_metadata(part).unwrap().file_type();
        assert!(!kind.is_symlink(), "{} is a symlink", part.display());
    }
    assert!(std::fs::symlink_metadata(&at).unwrap().is_file());
    at
}

/// `cp -a FROM INTO/`: `from`, which is not followed where it is a
/// symlink, copied into the directory `into`.
#[cfg(unix)]
fn copy(from: &std::path::Path, into: &std::path::Path) {
    let status = std::process::Command::new("cp")
        .arg("-a")
        .arg(from)
        .arg(format!("{}/", into.display()))
        .status()
        .expect("cp runs");
    assert!(
        status.success(),
        "{} into {}",
        from.display(),
        into.display()
    );
}

/// Every entry below `directory`, which is followed where it is a symlink,
/// with its contents: a file's bytes, a symlink's target, or nothing for a
/// directory.
#[cfg(unix)]
fn tree_contents(directory: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let root = std::fs::canonicalize(directory).unwrap();
    let mut entries = Vec::new();
    let mut pending = vec![root.clone()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            let kind = std::fs::symlink_metadata(&path).unwrap().file_type();
            let contents = if kind.is_symlink() {
                std::fs::read_link(&path)
                    .unwrap()
                    .into_os_string()
                    .into_encoded_bytes()
            } else if kind.is_dir() {
                pending.push(path.clone());
                Vec::new()
            } else {
                std::fs::read(&path).unwrap()
            };
            entries.push((path.strip_prefix(&root).unwrap().to_path_buf(), contents));
        }
    }
    entries.sort();
    entries
}

const MAP_BOUNDARIES: &str = include_str!("../fixtures/demo.map_boundaries.hgl");

/// MAP-7, MAP-8, MAP-10, TYPE-16c: a pass-through needs a writer if
/// the child can survive the loss of its input value.
#[cfg(feature = "nightly")]
#[test]
fn map_child_forwarding_depends_on_the_split() {
    let root = scratch("map-boundaries-emit");
    let file = write(&root, "demo.map_boundaries.hgl", MAP_BOUNDARIES);
    let out = root.join("cpp");
    let emitted = hgl_in(&["emit", &file, "--out", &super::argument(&out)], &[], &[]);
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
    let cpp = std::fs::read_to_string(out.join("modules/mod-demo-map_boundaries.cpp")).unwrap();
    for (graph, forwarded) in [
        ("by_entry", false),
        ("echoed", true),
        ("selected", true),
        ("outer_keys", true),
    ] {
        let start = format!("namespace n_::{graph}_hgl");
        let (_, body) = cpp.split_once(&start).unwrap();
        let (body, _) = body.split_once("}  // namespace n_::").unwrap();
        assert!(body.contains("::hgraph::compiled::map_("), "{body}");
        assert!(
            body.contains(&format!("boundary_.preserve_terminal = {};", !forwarded)),
            "{body}"
        );
        assert!(
            body.contains(&format!("::hglrt::keyed_map_child_result<{forwarded}>(")),
            "{body}"
        );
    }
}

/// MAP-5, MAP-8, MAP-10, TYPE-16c: live children can withdraw and
/// republish. ERR-7, SET-1: captured key sets cross the boundary directly.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn map_and_capture_boundaries_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("map-boundaries");
    let file = write(&root, "demo.map_boundaries.hgl", MAP_BOUNDARIES);
    let tested = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&tested.stdout);
    assert!(tested.status.success(), "{stdout}{}", text(&tested.stderr));
    assert!(
        stdout.ends_with("executable cases: 7 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

const MAP_SWITCHES: &str = include_str!("../fixtures/demo.map_switches.hgl");

/// MAP-2, MAP-5, TIME-10: stabilize only split ports. The explicit map
/// also has a whole pulse, and only the lifecycle reader takes stable keys.
#[test]
fn map_switches_wire_each_split_and_the_explicit_key_reader() {
    let root = scratch("map-switches-emit");
    let file = write(&root, "demo.map_switches.hgl", MAP_SWITCHES);
    let out = root.join("cpp");
    let emitted = hgl_in(&["emit", &file, "--out", &super::argument(&out)], &[], &[]);
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
    // The emitter can split a module over several translation units.
    let mut cpp = String::new();
    for entry in std::fs::read_dir(out.join("modules")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "cpp") {
            cpp.push_str(&std::fs::read_to_string(path).unwrap());
        }
    }
    for (graph, splits, references, explicit) in [
        ("explicit", 1, 0, true),
        ("inferred", 1, 0, false),
        ("by_designation", 0, 1, false),
        ("by_forwarder", 0, 1, true),
        ("by_mixed", 0, 1, false),
        ("by_projection", 0, 1, false),
        ("by_tuple", 0, 1, false),
        ("by_node", 0, 1, false),
        ("by_deep_tuple", 0, 1, false),
        ("by_deep_node", 0, 1, false),
        ("by_deep_mixed", 0, 1, false),
        ("by_nested", 0, 1, false),
        ("inner", 0, 1, false),
        ("fixed_refs", 0, 1, true),
        ("check_presence", 0, 1, true),
        ("fixed_pair", 0, 1, true),
        ("fixed_deep", 0, 1, true),
        ("fixed_deep_presence", 0, 1, true),
        ("outer_deep", 1, 1, false),
        ("outer_deep_presence", 1, 1, false),
        ("fixed_returned", 0, 1, true),
        ("fixed_returned_count", 0, 1, true),
        ("fixed_returned_presence", 0, 1, true),
        ("outer_returned", 1, 1, false),
        ("outer_returned_count", 1, 1, false),
        ("outer_returned_presence", 1, 1, false),
        ("by_left", 2, 0, false),
        ("pair", 2, 0, true),
        ("shared", 1, 0, true),
    ] {
        let start = format!("namespace n_::{graph}_hgl");
        let (_, body) = cpp
            .split_once(&start)
            .unwrap_or_else(|| panic!("missing {graph}"));
        let (body, _) = body.split_once("}  // namespace n_::").unwrap();
        assert_eq!(
            body.matches("::hglrt::map_split(").count(),
            splits,
            "{graph}"
        );
        assert_eq!(
            body.matches("::hglrt::map_split_references(").count(),
            references,
            "{graph}"
        );
        assert_eq!(
            body.matches("::hglrt::split_reference<").count(),
            references,
            "{graph}"
        );
        assert_eq!(
            body.contains("::hglrt::explicit_map_keys("),
            explicit,
            "{graph}"
        );
    }
}

/// MAP-2, MAP-5, MAP-7, TIME-10: observe deferred child lifetimes,
/// individual split ticks and the ordinary reader of a shared key set.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn map_switches_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("map-switches");
    let file = write(&root, "demo.map_switches.hgl", MAP_SWITCHES);
    let tested = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&tested.stdout);
    assert!(tested.status.success(), "{stdout}{}", text(&tested.stderr));
    assert!(
        stdout.ends_with("executable cases: 29 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// FN-9, MAP-7: a mapping's child composes at entry, against the live store.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn live_map_composition_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("live-map");
    let file = write(
        &root,
        "demo.live_map.hgl",
        r#"module demo.live_map

fn at_start(item: i64) -> i64 {
    inject global_state
    state seen: i64 = 0
    start { seen = get<i64>(global_state, "visits") }
    when { return seen + item }
    stop { put(global_state, "stopped", true) }
}

fn visit(item: i64, const step: i64) -> i64 {
    inject global_state
    let previous: i64 = get(global_state, "visits")
    put(global_state, "visits", previous + step)
    # MAP-7: only the first child's stop lets the next key pass through.
    if previous == 15 && has(global_state, "stopped") { return item }
    return at_start(item)
}

fn mapped(items: dict<str, i64>, const step: i64) -> dict<str, i64> {
    inject global_state
    put(global_state, "visits", 10)
    return map(visit, items, step)
}

# FN-9, MAP-7: composition precedes start, update keeps the child,
# removal stops it and re-entry sees the previous composition's write.
test visits_at_entry {
    assert eval mapped(items: [
        {:}, ["a": 1], ["a": 2], delta<dict<str, i64>>(removed: ["a"]),
        ["b": 7], ["b": 7, "a": 3],
    ], step: 5) == [
        {:}, ["a": 16], ["a": 17], delta<dict<str, i64>>(removed: ["a"]),
        ["b": 7], ["b": 7, "a": 28],
    ]
}

fn fail(item: i64) -> i64 {
    let n = 1 // 0
    return item
}
fn fallible(items: list<i64>) -> list<i64> => map(fail, items)

# FN-9, ERR-5: no child is built for the empty collection.
test failure_waits_for_membership {
    assert eval fallible(items: [[], _]) == [[], _]
    assert raises("numeric.division_by_zero") {
        eval fallible(items: [[], [1]])
    }
}

fn fixed_visit(item: i64) -> i64 => visit(item, 5)

# MAP-7, CTRL-15: both fixed positions compose before this graph reads back.
fn fixed(items: list<i64, 2>, pulse: i64) -> i64 {
    inject global_state
    put(global_state, "visits", 10)
    let children = map(fixed_visit, items)
    let count: i64 = get(global_state, "visits")
    return pulse + count
}

test fixed_children_compose_at_wiring {
    assert eval fixed(items: [_], pulse: [1]) == [21]
}

# MAP-7, MAP-10: a local node field has a nonempty output path.
struct Pair {
    first: i64
    second: i64
}

fn pair(member: i64) -> Pair {
    when { return Pair(first: member, second: member + 1) }
}

fn project_field(member: i64) -> i64 => pair(member).first
fn positional(items: list<i64>) -> list<i64> => map(project_field, items)
fn selected(items: dict<i64, i64>) -> dict<i64, i64> => map{keys: [1]}(project_field, items)
fn project_sum(a: i64, b: i64) -> i64 => pair(a + b).first
fn joined(a: dict<i64, i64>, b: dict<i64, i64>) -> dict<i64, i64> => map(project_sum, a, b)

test positional_projection {
    assert eval positional(items: [[], [4], [5]]) == [[], [4], [5]]
}

test explicit_keys_projection {
    assert eval selected(items: [[1: 4], [1: 5]]) == [[1: 4], [1: 5]]
}

test joined_projection {
    assert eval joined(a: [[1: 3], [1: 4]], b: [[1: 1], _]) == [[1: 4], [1: 5]]
}

# MAP-10, EXPR-9: a growing-list projection is backed by a reference.
fn values(member: i64) -> list<i64> {
    when { return [member, member + 1] }
}
fn project_element(member: i64) -> i64 => values(member)[0]
fn by_key(items: dict<i64, i64>) -> dict<i64, i64> => map(project_element, items)

test reference_projection {
    assert eval by_key(items: [{:}, [1: 4], [1: 5]]) == [{:}, [1: 4], [1: 5]]
}

# TYPE-14, FN-9, MAP-10: widen an input or a local field on first entry.
fn visited(member: i64) -> i64? {
    inject global_state
    put(global_state, "seen", true)
    return member
}
fn visited_field(member: i64) -> i64? {
    inject global_state
    put(global_state, "seen", true)
    return pair(member).first
}
fn by_member(items: dict<i64, i64>) -> dict<i64, i64?> => map(visited, items)
fn by_field(items: dict<i64, i64>) -> dict<i64, i64?> => map(visited_field, items)

test widened_input {
    assert eval by_member(items: [{:}, [1: 4]]) == [{:}, [1: 4]]
}
test widened_field {
    assert eval by_field(items: [{:}, [1: 4]]) == [{:}, [1: 4]]
}

# TYPE-14, MAP-10: a member already nullable still publishes a held null.
fn optional_identity(member: i64?) -> i64? => member
fn unchanged(items: dict<i64, i64?>) -> dict<i64, i64?> => map(optional_identity, items)

test nullable_identity {
    assert eval unchanged(items: [{:}, [1: 4], [1: null], [1: 5]]) ==
        [{:}, [1: 4], [1: null], [1: 5]]
}

# FN-9: a graph cannot pass a member connection to a store call.
fn invalid_visit(member: i64) -> i64? {
    inject global_state
    # expect-error(phase, "connection.as_constant")
    put(global_state, "invalid", member)
    return member
}
"#,
    );
    let tested = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&tested.stdout);
    assert!(tested.status.success(), "{stdout}{}", text(&tested.stderr));
    assert!(
        stdout.ends_with(concat!(
            "rejection cases: 1 passed, 0 failed\n",
            "executable cases: 10 passed, 0 failed, 0 not run\n",
        )),
        "{stdout}"
    );
}

/// RUN-4, CRUN-6, FN-9, CTRL-2: uncaught failures while building a deferred
/// child preserve graph identity, `construction` phase, selection time, code,
/// raise site, and no successful output across both `composer` callers
/// (`selection` and `keyed_map`), while moving the failure into `when` still
/// reports `evaluate` and unselected/valid controls succeed.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn deferred_child_construction_reports_phase_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("deferred-construction");

    // 1. Successful controls and raising tests matching #2046.
    let controls = write(
        &root,
        "audit.construction.hgl",
        concat!(
            "module audit.construction\n",
            "\n",
            "fn scale(n: i64, const k: i64) -> i64 { when { return n * k } }\n",
            "const fn factor(d: i64) -> i64 => 6 // d\n",
            "fn late(b: bool, n: i64, const d: i64) -> i64 {\n",
            "    if b { scale(n, factor(d)) } else { n }\n",
            "}\n",
            "test unselected { assert eval late(b: [false], n: [7], d: 0) == [7] }\n",
            "test valid { assert eval late(b: [false, true], n: [7, 8], d: 3) == [7, 16] }\n",
            "test selected { assert raises(\"numeric.division_by_zero\") { eval late(b: [false, true], n: [7, 8], d: 0) } }\n",
        ),
    );
    let tested = hgl_in(&["test", &controls, "--target", "hgraph"], &[], &[]);
    let stdout = text(&tested.stdout);
    assert!(tested.status.success(), "{stdout}{}", text(&tested.stderr));
    assert!(
        stdout.ends_with("executable cases: 3 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );

    // 2. Both composer callers plus the evaluate control as applications:
    // verify exit 1, empty stdout (no published output), phase, identity, time,
    // code, and HGL raise site.
    let run_case = |dir: &str, name: &str, body: &str, expect_site: Option<usize>| -> String {
        let case_root = root.join(dir);
        let file = write(&case_root, name, body);
        let output = hgl_in(
            &["run", &super::argument(&case_root), "--target", "hgraph"],
            &[],
            &[],
        );
        assert_eq!(
            output.status.code(),
            Some(1),
            "{dir}: {}{}",
            text(&output.stdout),
            text(&output.stderr)
        );
        assert!(output.stdout.is_empty(), "{dir}: {}", text(&output.stdout));
        let stderr = text(&output.stderr);
        let last = stderr.lines().last().unwrap_or("").to_string();
        assert!(last.contains("numeric.division_by_zero"), "{dir}: {stderr}");
        if let Some(line) = expect_site {
            assert!(
                last.ends_with(&format!(", raised at {file}:{line}")),
                "{dir}: {stderr}"
            );
        }
        last
    };

    let selected = run_case(
        "app_selected",
        "audit.selected.hgl",
        concat!(
            "application audit.selected\n",
            "\n",
            "fn scale(n: i64, const k: i64) -> i64 { when { return n * k } }\n",
            "const fn factor(d: i64) -> i64 => 6 // d\n",
            "fn late(b: bool, n: i64, const d: i64) -> i64 {\n",
            "    if b { scale(n, factor(d)) } else { n }\n",
            "}\n",
            "fn flags() -> bool {\n",
            "    yield 1us: false\n",
            "    yield 1us: true\n",
            "}\n",
            "fn nums() -> i64 {\n",
            "    yield 1us: 7\n",
            "    yield 1us: 8\n",
            "}\n",
            "fn entry() -> i64 => late(flags(), nums(), 0)\n",
            "eval entry()\n",
        ),
        Some(4),
    );
    assert!(
        selected.contains(
            "audit.selected:if on line 6:branch 0, construction, at 1970-01-01T00:00:00.000003)"
        ),
        "{selected}"
    );

    let mapped = run_case(
        "app_map",
        "audit.mapped.hgl",
        concat!(
            "application audit.mapped\n",
            "\n",
            "fn scale(n: i64, const k: i64) -> i64 { when { return n * k } }\n",
            "const fn factor(d: i64) -> i64 => 6 // d\n",
            "fn item(n: i64) -> i64 => scale(n, factor(0))\n",
            "fn items() -> list<i64> {\n",
            "    yield 1us: []\n",
            "    yield 1us: [1]\n",
            "}\n",
            "fn entry() -> list<i64> => map(item, items())\n",
            "eval entry()\n",
        ),
        Some(4),
    );
    assert!(
        mapped.contains("audit.mapped:map on line 10:keyed_map_"),
        "{mapped}"
    );
    assert!(
        mapped.contains(", construction, at 1970-01-01T00:00:00.000003)"),
        "{mapped}"
    );

    let evaluated = run_case(
        "app_eval_phase",
        "audit.eval_phase.hgl",
        concat!(
            "application audit.eval_phase\n",
            "\n",
            "fn scale(n: i64, const d: i64) -> i64 { when { return n * factor(d) } }\n",
            "const fn factor(d: i64) -> i64 => 6 // d\n",
            "fn late(b: bool, n: i64, const d: i64) -> i64 {\n",
            "    if b { scale(n, d) } else { n }\n",
            "}\n",
            "fn flags() -> bool {\n",
            "    yield 1us: false\n",
            "    yield 1us: true\n",
            "}\n",
            "fn nums() -> i64 {\n",
            "    yield 1us: 7\n",
            "    yield 1us: 8\n",
            "}\n",
            "fn entry() -> i64 => late(flags(), nums(), 0)\n",
            "eval entry()\n",
        ),
        None,
    );
    assert!(
        evaluated.contains(", evaluate, at 1970-01-01T00:00:00.000003)"),
        "{evaluated}"
    );
    assert!(!evaluated.contains("construction"), "{evaluated}");
}
