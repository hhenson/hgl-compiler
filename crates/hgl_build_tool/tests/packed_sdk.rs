//! Process lifetime and log replay in the packed SDK gate (#3791).
//! Only Linux runs the documentation examples after Core.
#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

fn script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn gate(jobs: usize, sdk: &str, core: &str, hgl: &str) -> Output {
    let tree = tempfile::tempdir().unwrap();
    let root = tree.path();
    let debug = root.join("target/debug");
    fs::create_dir_all(&debug).unwrap();
    fs::create_dir(root.join("scripts")).unwrap();
    script(&root.join("scripts/check-hgraph-sdk.sh"), sdk);
    script(&debug.join("hgl_build_tool"), core);
    script(&debug.join("hgl"), hgl);

    // A relocated pack has its own build tool above the test programs.
    let exe = std::env::current_exe().unwrap();
    let packed = exe.parent().unwrap().join("../hgl_build_tool");
    let tool = if packed.is_file() {
        packed
    } else {
        env!("CARGO_BIN_EXE_hgl_build_tool").into()
    };
    Command::new(tool)
        .current_dir(root)
        .env("CMAKE_BUILD_PARALLEL_LEVEL", jobs.to_string())
        .env("FIXTURE", root)
        .args(["packed-sdk", "gate"])
        .output()
        .unwrap()
}

#[test]
fn docs_wait_for_the_build_left_by_a_dead_core_leader() {
    let output = gate(
        1,
        "exit 0",
        r#"echo $$ > "$FIXTURE/leader"
           "$2" build
           exit 1"#,
        r#"if [ "$1" = build ]; then
               echo $$ > "$FIXTURE/worker"
               kill -KILL "$(cat "$FIXTURE/leader")"
               exec sleep 15
           fi
           worker=$(cat "$FIXTURE/worker")
           if kill -0 "$worker" 2>/dev/null; then
               kill "$worker" || :
               echo 'still running'
           else
               echo 'slot clear'
           fi
           echo '[{"module":"m","name":"example","kind":"executable","place":{"file":"m.hgl","line":5,"column":1},"outcome":"passed","reason":null,"cause":null}]' > "$6""#,
    );
    let log = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1));
    assert!(log.contains("slot clear"), "{log}");
    assert!(log.contains("executable m::example"), "{log}");
}

#[test]
fn cancellation_during_the_sdk_wait_keeps_completed_core_and_doc_results() {
    let output = gate(
        2,
        // The launcher removes the work directory after reading the JSON.
        r#"i=0
           while [ ! -s work ] || [ -d "$(cat work)" ]; do
               i=$((i+1))
               [ "$i" -lt 500 ] || exit 1
               sleep 0.01
           done
           kill -TERM "$PPID"
           exec sleep 10"#,
        "echo 'stale Core gap' >&2; exit 1",
        r#"echo "$PWD" > "$FIXTURE/work"
           echo '[{"module":"m","name":"example","kind":"executable","place":{"file":"m.hgl","line":5,"column":1},"outcome":"failed","reason":"broken example","cause":null}]' > "$6"
           exit 1"#,
    );
    let log = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(143), "{output:?}");
    assert!(log.contains("stale Core gap"), "{log}");
    assert!(log.contains("executable m::example"), "{log}");
    assert!(log.contains("broken example"), "{log}");
}
