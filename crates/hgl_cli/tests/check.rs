//! Runs `hgl check` the way a user would.
//!
//! The programs are written by the tests when they run, into a scratch
//! directory of their own each. One test reads core's conformance
//! cases from the pinned `spec/` directory.

mod common;

use std::fs;

use common::{argument, hgl, scratch, text, write};

/// UNIT-1: a program is every `.hgl` file under its source roots, and a
/// file belongs to the module its `module` line names, wherever it is.
#[test]
fn a_program_is_found_under_its_roots_and_listed() {
    let root = scratch("listed");
    let app = write(
        &root,
        "zebra.hgl",
        concat!(
            "module app\n",
            "use lib::{shared, add}\n",
            "use lib as l\n",
            "impl fn add(left: i64, right: i64) -> i64 => left\n",
            "fn main() {}\n",
            "test smoke { assert true }\n",
        ),
    );
    let part = write(
        &root,
        "deep/er/anything.hgl",
        "module app part helpers\ntest {\n    fn helper() {}\n}\n",
    );
    let lib = write(
        &root,
        "deep/library.hgl",
        concat!(
            "module lib\n",
            "export fn shared() {}\n",
            "export operator add(left: i64, right: i64) -> i64\n",
        ),
    );
    // Not source: another extension, and a directory named like a file.
    write(&root, "notes.txt", "module wrong\n");
    write(&root, "deep/not_source.hgl.bak", "module wrong\n");
    fs::create_dir_all(root.join("directory.hgl")).unwrap();

    let output = hgl(&["check", &argument(&root), "--modules"]);
    assert_eq!(text(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0));
    let expected = format!(
        concat!(
            "module app\n",
            "  file {app}\n",
            "  file {part} part helpers\n",
            "  use lib::{{shared}}\n",
            "  use lib::{{add}}\n",
            "  use lib as l\n",
            "  temporal operator implementation add(left: i64, right: i64) -> i64 of lib\n",
            "  temporal function main()\n",
            "  test temporal function helper()\n",
            "  test smoke\n",
            "module lib\n",
            "  file {lib}\n",
            "  export temporal function shared()\n",
            "  export operator add(left: i64, right: i64) -> i64\n",
            "checked 3 files in 2 modules: no errors\n",
            "modules, declarations, imports, names, written types and the bodies of value functions, nodes, sources, graphs and tests are checked; no test is run\n",
        ),
        app = app,
        part = part,
        lib = lib,
    );
    assert_eq!(text(&output.stdout), expected);

    // Without `--modules`, the summary alone.
    let quiet = hgl(&["check", &argument(&root)]);
    assert_eq!(quiet.status.code(), Some(0));
    assert_eq!(
        text(&quiet.stdout),
        concat!(
            "checked 3 files in 2 modules: no errors\n",
            "modules, declarations, imports, names, written types and the bodies of value functions, nodes, sources, graphs and tests are checked; no test is run\n",
        )
    );
}

/// UNIT-5: both locations belong to app, even when a different file's
/// UTF-8 name is the lossy spelling of app's path.
#[cfg(target_os = "linux")]
#[test]
fn check_distinguishes_non_utf8_source_path_from_literal_replacement_character() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    use std::process::Command;

    let root = scratch("non-utf8-path");
    let ordinary = OsStr::new("pkg/app.hgl");
    let invalid = OsStr::from_bytes(b"pkg/x\xff.hgl");
    let explicit = OsStr::from_bytes(b"x\xff.hgl");
    let invalid_label = format!("<non-UTF-8 path {invalid:?}>");
    let escaped = format!("<non-UTF-8 path {explicit:?}>");
    let alternate = format!("{escaped}>");
    for (path, clean, label, roots) in [
        (
            ordinary,
            "pkg/x�.hgl",
            "pkg/app.hgl",
            vec![OsStr::new("pkg")],
        ),
        (
            invalid,
            "pkg/x�.hgl",
            invalid_label.as_str(),
            vec![OsStr::new("pkg")],
        ),
        (
            explicit,
            escaped.as_str(),
            alternate.as_str(),
            vec![explicit, OsStr::new(&escaped)],
        ),
    ] {
        write(&root, clean, "module lib\nfn scale() {}\n");
        fs::write(
            root.join(path),
            "module app\nfn scale() {}\nfn scale() {}\n",
        )
        .unwrap();
        let check = |mode| {
            Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
                .current_dir(&root)
                .args(["check", "--progress", "off", mode])
                .args(&roots)
                .output()
                .unwrap()
        };
        let listed = check("--modules");
        assert_eq!(listed.status.code(), Some(1));
        let modules = text(&listed.stdout);
        assert!(
            modules.contains(&format!("module app\n  file {label}\n")),
            "{modules}"
        );
        assert!(
            modules.contains(&format!("module lib\n  file {clean}\n")),
            "{modules}"
        );
        let stderr = text(&listed.stderr);
        assert!(!stderr.contains(&format!("{clean}:")), "{stderr}");
        assert!(stderr.contains(&format!("{label}:3:")), "{stderr}");
        assert!(stderr.contains("first declared here"), "{stderr}");

        let json = check("--json");
        assert_eq!(json.status.code(), Some(1));
        let report: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
        let items = report["diagnostics"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{report}");
        assert_eq!(items[0]["rule"], "UNIT-5");
        assert_eq!(items[0]["primary"]["file"], label);
        assert_eq!(items[0]["related"][0]["location"]["file"], label);
        fs::remove_file(root.join(path)).unwrap();
    }
}

/// UNIT-14: an application is a unit of its own. It is listed under
/// its own word, and counted apart from the modules.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn an_application_is_listed_and_counted_as_one() {
    let root = scratch("application");
    write(
        &root,
        "lib.hgl",
        "module lib\nexport fn beat() -> i64 => 1\n",
    );
    let live = write(
        &root,
        "live.hgl",
        "application lib.live\nuse lib::{beat}\nrun beat()\n",
    );
    let output = hgl(&["check", &argument(&root), "--modules"]);
    assert_eq!(text(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0));
    let listed = text(&output.stdout);
    assert!(
        listed.contains(&format!(
            "application lib.live\n  file {live}\n  use lib::{{beat}}\n"
        )),
        "{listed}"
    );
    assert!(
        listed.contains("checked 2 files in 1 module and 1 application: no errors\n"),
        "{listed}"
    );
}

/// A rejected program exits with status 1 and reports each error, from
/// every stage, with the place it points at and the related one.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_rejected_program_reports_each_error_and_exits_one() {
    let root = scratch("rejected");
    let first = write(&root, "a.hgl", "module m\nfn scale() {}\n");
    let second = write(
        &root,
        "b.hgl",
        "module m part second\nfn scale() {}\nfn broken() -> {}\n",
    );
    let output = hgl(&["check", &argument(&root)]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        concat!(
            "checked 2 files in 1 module: 2 errors\n",
            "modules, declarations, imports, names, written types and the bodies of value functions, nodes, sources, graphs and tests are checked; no test is run\n",
        )
    );
    let stderr = text(&output.stderr);
    // UNIT-5, from the analyser, with both places.
    assert!(
        stderr.contains(
            "error[name/name.duplicate]: module `m` has two temporal functions named `scale`"
        ),
        "{stderr}"
    );
    assert!(stderr.contains(&format!("{second}:2:4")), "{stderr}");
    assert!(stderr.contains(&format!("{first}:2:4")), "{stderr}");
    assert!(stderr.contains("first declared here"), "{stderr}");
    assert!(stderr.contains("rule UNIT-5"), "{stderr}");
    // Both codes are the catalogue's.
    assert!(!stderr.contains("compiler-local code"), "{stderr}");
    // And the parser's, for the same run.
    assert!(
        stderr.contains("error[parse/syntax.expected_token]"),
        "{stderr}"
    );
    assert!(stderr.contains(&format!("{second}:3:16")), "{stderr}");
}

/// ERR-1: "A warning does not reject valid source." A program with a
/// warning and no error exits with status 0; the warning is printed by
/// its code, which has no category, and counted after the errors.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_warning_is_reported_and_does_not_reject() {
    let root = scratch("warned");
    let function = "fn dormant(a: f64) -> f64 {\n    when modified([]) { return a }\n}\n";
    let file = write(&root, "a.hgl", &format!("module m\n{function}"));
    let output = hgl(&["check", &argument(&root)]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stdout),
        concat!(
            "checked 1 file in 1 module: no errors, 1 warning\n",
            "modules, declarations, imports, names, written types and the bodies of value functions, nodes, sources, graphs and tests are checked; no test is run\n",
        )
    );
    let stderr = text(&output.stderr);
    // TIME-3, at the selector.
    assert!(
        stderr.contains("warning[node.no_activation]: `modified([])` subscribes to no input"),
        "{stderr}"
    );
    assert!(stderr.contains(&format!("{file}:3:10")), "{stderr}");
    assert!(stderr.contains("rule TIME-3"), "{stderr}");
    assert!(!stderr.contains("error["), "{stderr}");
    // --modules must keep both locations and the plural warning total.
    let second = function.replace("dormant", "idle");
    write(&root, "a.hgl", &format!("module m\n{function}{second}"));
    let output = hgl(&["check", "--modules", &argument(&root)]);
    assert!(output.status.success());
    let stdout = text(&output.stdout);
    assert!(
        stdout
            .lines()
            .any(|line| line == "checked 1 file in 1 module: no errors, 2 warnings"),
        "{stdout}"
    );
    let stderr = text(&output.stderr);
    assert_eq!(
        stderr.matches("warning[node.no_activation]").count(),
        2,
        "{stderr}"
    );
    for line in [3, 6] {
        assert!(stderr.contains(&format!("{file}:{line}:10")), "{stderr}");
    }
}

/// UNIT-10: "A name that none of these binds rejects (`name.unknown`)":
/// a parameter's name spelled wrongly is no name. GEN-4: an `impl` of
/// an operator nothing declares is `impl.unknown_operator`. The program
/// is rejected: status 1.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_name_nothing_binds_is_rejected() {
    let root = scratch("unknown");
    write(
        &root,
        "m.hgl",
        concat!(
            "module m\n",
            "const fn doubled(value: i64) -> i64 => vaule\n",
            "impl fn add(left: i64, right: i64) -> i64 => left\n",
        ),
    );
    let output = hgl(&["check", &argument(&root)]);
    assert_eq!(output.status.code(), Some(1));
    let said = text(&output.stderr);
    assert!(
        said.contains("error[name/name.unknown]: nothing binds `vaule` here"),
        "{said}"
    );
    assert!(
        said.contains(
            "error[operator/impl.unknown_operator]: nothing declares an operator `add`, so \
             nothing can implement it"
        ),
        "{said}"
    );
    assert_eq!(
        text(&output.stdout),
        concat!(
            "checked 1 file in 1 module: 2 errors\n",
            "modules, declarations, imports, names, written types and the bodies of value functions, nodes, sources, graphs and tests are checked; no test is run\n",
        )
    );
}

/// A root may be a file, and several roots make one program. A file
/// reached through two roots is read once.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn roots_may_be_files_and_may_overlap() {
    let root = scratch("roots");
    let lib = write(&root, "lib/lib.hgl", "module lib\nexport fn shared() {}\n");
    let app = write(&root, "app/app.hgl", "module app\nuse lib::{shared}\n");

    // The application alone: its import names a module no root holds.
    let alone = hgl(&["check", &app]);
    assert_eq!(alone.status.code(), Some(1));
    assert!(
        text(&alone.stderr).contains("error[module/import.unknown_module]"),
        "{}",
        text(&alone.stderr)
    );

    // With the library's root, and each file named twice over.
    let together = hgl(&[
        "check",
        &app,
        &argument(&root.join("lib")),
        &lib,
        &argument(&root),
    ]);
    assert_eq!(text(&together.stderr), "");
    assert_eq!(together.status.code(), Some(0));
    assert!(
        text(&together.stdout).starts_with("checked 2 files in 2 modules: no errors\n"),
        "{}",
        text(&together.stdout)
    );
}

/// A command that cannot run exits with status 2 and says why.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_root_with_no_source_is_an_error() {
    let root = scratch("empty");
    write(&root, "notes.txt", "nothing here\n");

    let empty = hgl(&["check", &argument(&root)]);
    assert_eq!(empty.status.code(), Some(2));
    assert_eq!(text(&empty.stdout), "");
    assert!(
        text(&empty.stderr).contains("no .hgl file under"),
        "{}",
        text(&empty.stderr)
    );

    let missing = hgl(&["check", &argument(&root.join("missing"))]);
    assert_eq!(missing.status.code(), Some(2));
    assert!(
        text(&missing.stderr).starts_with("hgl: cannot read"),
        "{}",
        text(&missing.stderr)
    );

    let no_roots = hgl(&["check"]);
    assert_eq!(no_roots.status.code(), Some(2));
}

/// The compiler's limits apply to every file of the program.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn the_limits_options_apply() {
    let root = scratch("limits");
    write(
        &root,
        "m.hgl",
        "module m\nconst fn deep() -> i64 => ((((((1))))))\n",
    );
    let within = hgl(&["check", &argument(&root)]);
    assert_eq!(within.status.code(), Some(0));
    let past = hgl(&["check", &argument(&root), "--nesting-limit", "4"]);
    assert_eq!(past.status.code(), Some(1));
    assert!(
        text(&past.stderr).contains("error[parse/syntax.nesting_limit]"),
        "{}",
        text(&past.stderr)
    );
}

/// FN-17, SVC-11 item 7: a run is admitted under the command's limits. A
/// graph past them has no instance, so what it subscribes to is not known.
#[test]
fn the_limits_of_lowering_apply() {
    let root = scratch("lowering-limits");
    write(
        &root,
        "m.hgl",
        concat!(
            "module m\n",
            "subscribe quotes(symbol: str) -> f64\n",
            "fn all(keys: set<str>) -> dict<str, f64> { when { } }\n",
            "adaptor fix serves quotes { quotes = all(quotes.keys) }\n",
            "fn plain(s: str) -> f64 => 1.0\n",
            "fn beside(f: fn(str) -> f64, s: str) -> f64 => f(s) + quotes(s)\n",
            "fn entry(s: str) -> f64 => beside(plain, s)\n",
            "test t {\n",
            "    bind fix\n",
            "    let seen = eval entry([\"x\"])\n",
            "}\n",
        ),
    );
    let root = argument(&root);
    let within = hgl(&["check", &root]);
    assert_eq!(within.status.code(), Some(0), "{}", text(&within.stderr));
    let past = hgl(&["check", &root, "--instance-size-limit", "1"]);
    let stderr = text(&past.stderr);
    assert_eq!(past.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("admission.graph_unmade"), "{stderr}");
}

/// FN-17, SVC-11: the weather station's README shows what the check prints
/// under the default limits, and what it and `hgl emit` for a target print
/// under one that leaves a graph no instance.
#[test]
fn the_weather_station_shows_a_limit_of_lowering() {
    let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..");
    let example = root.join("examples/weather-station");
    let readme = fs::read_to_string(example.join("README.md")).unwrap();
    let example = argument(&example);
    let written = scratch("weather-station-limit").join("written");
    let out = argument(&written);
    let limit = ["--instance-size-limit", "1"];
    let emit = ["emit", &example, "--target", "hgraph", "--out", &out];
    for (line, status, shown) in [
        (vec!["check", &example], 0, "$ hgl check .\n"),
        (
            [&["check", example.as_str()], &limit[..]].concat(),
            1,
            "$ hgl check . --instance-size-limit 1\n? 1\n",
        ),
        (
            [&emit[..], &limit].concat(),
            1,
            "$ hgl emit . --target hgraph --out written --instance-size-limit 1\n? 1\n",
        ),
    ] {
        let output = hgl(&line);
        let (stdout, stderr) = (text(&output.stdout), text(&output.stderr));
        assert_eq!(output.status.code(), Some(status), "{stdout}{stderr}");
        assert!(
            readme.contains(&format!("{shown}{stdout}```")),
            "{stdout}{stderr}"
        );
        assert_eq!(
            stderr.contains("admission.graph_unmade"),
            status == 1,
            "{stderr}"
        );
    }
    assert!(!written.exists());
}

/// The modules of core's conformance packs other than the language pack's
/// rejected root, each with its directory under `tests/conformance/`, one
/// of its parts and one of its tests.
const PACK_MODULES: [(&str, &str, &str, &str); 3] = [
    (
        "conformance.language.accepted",
        "language/accepted",
        "generic_resolution",
        "a_nullable_place_leaves_a_bare_result_to_the_arguments",
    ),
    (
        "conformance.runtime",
        "runtime",
        "scalar_eval",
        "runs_are_independent",
    ),
    (
        "conformance.runtime.realtime",
        "runtime/realtime",
        "host_clock",
        "a_run_stops_at_its_configurations_end",
    ),
];

/// UNIT-1, CONF-3: check the CLI listing of each accepted pack. The
/// analyser's corpus tests check warnings and the core gate checks each
/// rejection against its source position.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn each_conformance_pack_is_its_own_module() {
    let core =
        hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../spec/hgl_core/tests/conformance");
    assert!(
        core.is_dir(),
        "no conformance cases; run `git submodule update --init`"
    );
    for (module, directory, part, test) in PACK_MODULES {
        // The module's own files, as they are, and none from below them.
        let source = core.join(directory);
        let cases = scratch(&module.replace('.', "_"));
        for entry in fs::read_dir(&source).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension == "hgl") {
                fs::copy(&path, cases.join(path.file_name().unwrap())).unwrap();
            }
        }
        let output = hgl(&["check", &argument(&cases), "--modules"]);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{module}: {}",
            text(&output.stderr)
        );
        let stdout = text(&output.stdout);
        assert!(
            stdout.starts_with(&format!("module {module}\n")),
            "{stdout}"
        );
        assert_eq!(stdout.matches("\nmodule ").count(), 0, "{stdout}");
        assert!(stdout.contains(&format!(" part {part}\n")), "{stdout}");
        assert!(stdout.contains(&format!("\n  test {test}\n")), "{stdout}");
        assert!(stdout.contains(" in 1 module: no errors"), "{stdout}");
    }
}

/// UNIT-11: "every module binds its public declarations without a
/// `use`". Core is the part every program has, so a program is always
/// checked with core's module: the compiler supplies the one it is
/// built with to a program whose source roots hold none. It is not
/// counted or listed: the counts and the listing are of what the roots
/// hold.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn core_is_supplied_when_the_roots_hold_none() {
    let directory = scratch("core_supplied");
    write(
        &directory,
        "use.hgl",
        concat!(
            "module examples.core_use\n",
            "const fn uses(a: f64, b: f64, n: i64) -> result<f64, error> {\n",
            "    let real = convert<f64>(n)\n",
            "    return div_(a, real, zero: .error)\n",
            "}\n",
        ),
    );
    let root = argument(&directory);

    let supplied = hgl(&["check", "--modules", &root]);
    let stdout = text(&supplied.stdout);
    assert!(supplied.status.success(), "{}", text(&supplied.stderr));
    assert!(
        stdout.contains("checked 1 file in 1 module: no errors\n"),
        "{stdout}"
    );
    assert!(stdout.contains("module examples.core_use\n"), "{stdout}");
    assert!(!stdout.contains("module core\n"), "{stdout}");

    // A program that brings its own `module core` is checked with that
    // one, which is then counted and listed with the rest.
    let core = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../spec/hgl_core/hgl");
    let own = hgl(&["check", "--modules", &root, &argument(&core)]);
    let stdout = text(&own.stdout);
    assert!(own.status.success(), "{}", text(&own.stderr));
    let files = hgl_analyser::CORE_FILES.len() + 1;
    assert!(
        stdout.contains(&format!("checked {files} files in 2 modules: no errors\n")),
        "{stdout}"
    );
    assert!(stdout.contains("module core\n"), "{stdout}");
}

/// The limits given to `hgl check` are for the program's own source.
/// Core's module, which the compiler supplies, is read under the default
/// ones: a limit too small for core's files reports nothing of them,
/// and a program the limit cuts down to no module is still counted.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_limit_is_for_the_programs_source_and_not_for_the_core_supplied() {
    let directory = scratch("core_limits");
    write(
        &directory,
        "use.hgl",
        concat!(
            "module examples.core_limits\n",
            "const fn uses(a: f64, b: f64) -> f64 => div_(a, b)\n",
        ),
    );
    let root = argument(&directory);

    // Too small for any file: the program's is not built at all.
    let shallow = hgl(&["check", "--tree-depth-limit", "1", &root]);
    let stdout = text(&shallow.stdout);
    let stderr = text(&shallow.stderr);
    assert_eq!(shallow.status.code(), Some(1), "{stderr}");
    assert!(
        stdout.contains("checked 1 file in 0 modules: 1 error\n"),
        "{stdout}"
    );
    assert!(stderr.contains("syntax.nesting_limit"), "{stderr}");
    assert!(!stderr.contains("<core>"), "{stderr}");

    // Too small for the nesting core's own files have.
    let flat = hgl(&["check", "--nesting-limit", "1", &root]);
    let stderr = text(&flat.stderr);
    assert_eq!(flat.status.code(), Some(1), "{stderr}");
    assert!(!stderr.contains("<core>"), "{stderr}");
}

/// ERR-1, UNIT-5: keep primary and related ranges across files and count
/// an astral character as two UTF-16 units, independent of BOM and CRLF.
#[test]
fn json_preserves_diagnostic_identity_and_editor_ranges() {
    use serde_json::{Value, json};
    let root = scratch("json-related");
    let first = write(&root, "first.hgl", "module m\r\nfn scale() {}\r\n");
    let second = write(
        &root,
        "second.hgl",
        "\u{feff}module m part second\r\n/*😀*/ fn scale() {}\r\n",
    );
    let output = hgl(&["check", "--json", &argument(&root)]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["version"], 1);
    let items = report["diagnostics"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{report}");
    let d = &items[0];
    assert_eq!(d["severity"], "error");
    assert_eq!(d["category"], "name");
    assert_eq!(d["code"], "name.duplicate");
    assert_eq!(d["catalogued"], true);
    assert_eq!(d["rule"], "UNIT-5");
    assert_eq!(
        d["primary"],
        json!({"file": second, "start":{"line":1,"character":10}, "end":{"line":1,"character":15}})
    );
    assert_eq!(
        d["related"][0],
        json!({"message":"first declared here, as a temporal function", "location":{"file":first,"start":{"line":1,"character":3},"end":{"line":1,"character":8}}})
    );
}

/// UNIT-10: the name that was probably meant is a note of the one report.
#[test]
fn json_carries_the_note_of_a_near_name() {
    let root = scratch("json-near-name");
    write(
        &root,
        "m.hgl",
        "module m\nconst fn total(a: i64) -> i64 => totl(a)\n",
    );
    let output = hgl(&["check", "--json", &argument(&root)]);
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let items = report["diagnostics"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{report}");
    assert_eq!(items[0]["code"], "name.unknown");
    assert_eq!(items[0]["rule"], "UNIT-10");
    assert_eq!(
        items[0]["notes"],
        serde_json::json!(["`total` is declared in this module, at line 2"])
    );
}

/// ERR-1: clean and warning-only sources both succeed. I/O failures are distinct.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn json_clean_warning_and_invocation_failure() {
    use serde_json::{Value, json};
    let root = scratch("json-success");
    let file = write(&root, "a.hgl", "module m\n");
    let check = || hgl(&["check", "--json", &file]);
    let clean = check();
    assert!(clean.status.success() && clean.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&clean.stdout).unwrap(),
        json!({"version":1,"diagnostics":[]})
    );
    write(
        &root,
        "a.hgl",
        "module m\nfn dormant(a: f64) -> f64 {\n    when modified([]) { return a }\n}\n",
    );
    let warned = check();
    assert!(warned.status.success() && warned.stderr.is_empty());
    let report: Value = serde_json::from_slice(&warned.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["severity"], "warning");
    assert_eq!(report["diagnostics"][0]["code"], "node.no_activation");
    for failed in [
        hgl(&["check", "--modules", "--json", &file]),
        hgl(&["check", "--json", &argument(&root.join("missing"))]),
    ] {
        assert_eq!(failed.status.code(), Some(2));
        assert!(failed.stdout.is_empty() && !failed.stderr.is_empty());
    }
}

/// #435: the program of the issue, with two calls of core's `debug_print`.
const PRINTS: &str = r#"module demo.log
fn report(x: i64) {
    when valid(x) {
        debug_print("first {}", x)
        debug_print("second {}", x)
    }
}
"#;

/// The line and the character, from zero, at which each
/// `denied.debug_print` of `report` starts.
fn denied_at(report: &serde_json::Value) -> Vec<(u64, u64)> {
    let entries = report["diagnostics"].as_array().unwrap();
    entries
        .iter()
        .filter(|entry| entry["code"] == "denied.debug_print")
        .map(|entry| {
            let start = &entry["primary"]["start"];
            let part = |name: &str| start[name].as_u64().unwrap();
            (part("line"), part("character"))
        })
        .collect()
}

/// #435: `--deny debug-print` is off unless it is given. On, each call is an
/// error at the call, under a code of the compiler's own.
#[test]
fn deny_debug_print_reports_each_call() {
    let root = scratch("deny-each");
    let file = write(&root, "log.hgl", PRINTS);
    let (status, report) = json_check(&[&file]);
    assert_eq!(status, Some(0), "{report}");
    assert_eq!(report["diagnostics"], serde_json::json!([]));

    // A check asked for twice reports once.
    for times in [1, 2] {
        let mut arguments = vec![file.as_str()];
        arguments.extend(["--deny", "debug-print"].repeat(times));
        let (status, report) = json_check(&arguments);
        assert_eq!(status, Some(1), "{report}");
        assert_eq!(report["diagnostics"].as_array().unwrap().len(), 2);
        assert_eq!(denied_at(&report), [(3, 8), (4, 8)]);
        let first = &report["diagnostics"][0];
        assert_eq!(first["severity"], "error");
        assert_eq!(first["catalogued"], false);
        assert_eq!(first["rule"], serde_json::Value::Null);
        assert_eq!(first["primary"], place(&file, (3, 8), (3, 34)));
        let message = first["message"].as_str().unwrap();
        assert!(
            message.contains("core's `debug_print`") && message.contains("--deny debug-print"),
            "{message}"
        );
    }

    let output = hgl(&["check", &file, "--deny", "debug-print"]);
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stdout).contains(": 2 errors\n"));
    assert_eq!(
        stderr
            .matches("error[constraint/denied.debug_print]")
            .count(),
        2,
        "{stderr}"
    );
}

/// #435, UNIT-10: a call is found by what its name is bound to: through an
/// alias of core and a selective import, in a generic function that nothing
/// calls, in a graph and in a test.
#[test]
fn deny_debug_print_follows_the_name_to_core() {
    let root = scratch("deny-names");
    for (name, source, wanted) in [
        (
            "alias.hgl",
            r#"module demo.alias
use core as c
const fn shown(x: i64) { c::debug_print("{}", x) }
"#,
            vec![(2, 25)],
        ),
        (
            "import.hgl",
            r#"module demo.selective
use core::{debug_print}
const fn shown(x: i64) { debug_print("{}", x) }
"#,
            vec![(2, 25)],
        ),
        (
            "places.hgl",
            r#"module demo.places
const fn shown<T>(x: T) { debug_print("generic") }
fn wired(x: i64) { debug_print{sample: 2}("{}", x) }
test prints { debug_print("test") }
"#,
            vec![(1, 26), (2, 19), (3, 14)],
        ),
    ] {
        let file = write(&root, name, source);
        let (status, report) = json_check(&[&file]);
        assert_eq!(status, Some(0), "{report}");
        let (status, report) = json_check(&[&file, "--deny", "debug-print"]);
        assert_eq!(status, Some(1), "{report}");
        assert_eq!(denied_at(&report), wanted, "{report}");
    }
}

/// #435, FN-17: a function given to a call is reported where its body calls
/// `debug_print`, once, whether or not what receives it calls it. Nothing is
/// reported where the function is handed over.
#[test]
fn deny_debug_print_reports_the_call_in_a_callback() {
    let root = scratch("deny-callbacks");
    let file = write(
        &root,
        "callbacks.hgl",
        r#"module demo.callbacks
const fn apply(f: const fn(i64), x: i64) { f(x) }
const fn unused(f: const fn(i64)) -> i64 => 1
const fn shown(x: i64) { debug_print("{}", x) }
const fn named() { apply(shown, 1) }
const fn anonymous() { apply(fn(x) { debug_print("{}", x) }, 1) }
const fn uncalled() -> i64 => unused(shown)
const fn uncalled_anonymous() -> i64 => unused(fn(x) { debug_print("{}", x) })
const fn grouped() { (debug_print)("a") }
"#,
    );
    let (status, report) = json_check(&[&file]);
    assert_eq!(status, Some(0), "{report}");
    let (status, report) = json_check(&[&file, "--deny", "debug-print"]);
    assert_eq!(status, Some(1), "{report}");
    let wanted = [(3, 25), (5, 37), (7, 55), (8, 21)];
    assert_eq!(denied_at(&report), wanted, "{report}");

    // No function type has the `const` parameter of `debug_print`, so none of
    // its candidates fits one (FN-17), and nothing calls it.
    let given = write(
        &root,
        "given.hgl",
        "module demo.given\nconst fn unused(f: const fn(str)) -> i64 => 1\nconst fn given() -> i64 => unused(debug_print)\n",
    );
    for deny in [&[][..], &["--deny", "debug-print"]] {
        let (status, report) = json_check(&[&[given.as_str()], deny].concat());
        assert_eq!(status, Some(1), "{report}");
        let entries = report["diagnostics"].as_array().unwrap();
        assert_eq!(entries.len(), 1, "{report}");
        assert_eq!(entries[0]["code"], "operator.no_candidate", "{report}");
    }
}

/// #435: `--format json` is `--json`.
#[test]
fn check_writes_json_by_either_option() {
    let root = scratch("deny-format");
    let file = write(&root, "log.hgl", PRINTS);
    let check = |form: &[&str]| {
        let output = hgl(&[&["check", &file, "--deny", "debug-print"], form].concat());
        assert_eq!(output.status.code(), Some(1));
        text(&output.stdout)
    };
    let json = check(&["--format", "json"]);
    assert_eq!(json, check(&["--json"]));
    let report = serde_json::from_str(&json).expect("the report is JSON");
    assert_eq!(denied_at(&report), [(3, 8), (4, 8)]);
    assert_eq!(check(&["--format", "text"]), check(&[]));
}

/// #435, RUN-2: a call that a replacement writes is reported too, in the
/// application as it is read with the replacement.
#[test]
fn deny_debug_print_reads_the_replacements() {
    let root = scratch("deny-replacements");
    let source = argument(&root.join("source"));
    write(
        &root,
        "source/app.hgl",
        r#"application demo.app
const fn apply(f: const fn(i64), x: i64) -> i64 {
    f(x)
    return x
}
fn entry(const n: i64) -> i64 => n
eval entry(n: 1)
"#,
    );
    let out = argument(&root.join("out"));
    for (command, said) in [
        (
            ["run", &source, "--keep", &out],
            "not run: the program is rejected with the replacements given\n",
        ),
        (["build", &source, "--out", &out], ""),
    ] {
        let replaced = r#"n=apply(fn(x) { debug_print("{}", x) }, 3)"#;
        let asked = ["--arg", replaced, "--deny", "debug-print"];
        let output = hgl(&[&command[..], &asked[..]].concat());
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{command:?}: {stderr}");
        assert_eq!(text(&output.stdout), said, "{command:?}");
        let headers = stderr.matches("error[").count();
        assert_eq!(headers, 1, "{command:?}: {stderr}");
        assert!(
            stderr.contains("error[constraint/denied.debug_print]")
                && stderr.contains("app.hgl:7:"),
            "{command:?}: {stderr}"
        );
    }
}

/// #435, TST-14: `hgl test` reports each call beside what else stops the
/// run: an error of the source, and a name no test has.
#[test]
fn deny_debug_print_is_reported_beside_what_stops_a_test_run() {
    let root = scratch("deny-prevented");
    let print = "const fn a() { debug_print(\"a\") }\ntest ok { assert true }\n";
    let wrong = write(
        &root,
        "wrong.hgl",
        &format!("module demo.wrong\n{print}const fn b() -> i64 => \"no\"\n"),
    );
    let sound = write(&root, "sound.hgl", &format!("module demo.sound\n{print}"));
    for (arguments, other) in [
        (vec!["test", &wrong], "error[type/type.mismatch]"),
        (
            vec!["test", &sound, "--test", "nope"],
            "no test is named `nope`",
        ),
    ] {
        let output = hgl(&[arguments.as_slice(), &["--deny", "debug-print"]].concat());
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}: {stderr}");
        assert_eq!(text(&output.stdout), "no case was run\n");
        for wanted in ["error[constraint/denied.debug_print]", other] {
            assert_eq!(stderr.matches(wanted).count(), 1, "{arguments:?}: {stderr}");
        }
    }
}

/// #435: the cheat sheet's row and the example's README say what the check
/// does to their sources.
#[test]
fn deny_debug_print_on_the_documents_sources() {
    let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..");
    let options = root.join("docs/cheat-sheet/options.hgl");
    let source = fs::read_to_string(&options).unwrap();
    // The call stands under the comment that says what rejects it.
    let line = source
        .lines()
        .position(|line| line.contains("`hgl check --deny debug-print` rejects this call"))
        .expect("the source says what the check does") as u64
        + 1;
    // So are those with no connection, each on a line of its own (DBG-2).
    let calls = source.lines().zip(0_u64..);
    let calls: Vec<_> = calls
        .filter(|(text, _)| text.starts_with("    debug_print"))
        .map(|(_, line)| (line, 4))
        .collect();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0], (line, 4));
    let (status, report) = json_check(&[&argument(&options), "--deny", "debug-print"]);
    assert_eq!(status, Some(1), "{report}");
    assert_eq!(denied_at(&report), calls, "{report}");

    let example = argument(&root.join("examples/backtest-and-live"));
    let (status, report) = json_check(&[&example, "--deny", "debug-print"]);
    assert_eq!(status, Some(0), "{report}");
}

/// #435, UNIT-12: a function of the program's own that a parameter named
/// `debug_print` holds is another function. A module (UNIT-12) or a named
/// test (TST-2) may not declare the name, with the option or without it.
#[test]
fn deny_debug_print_leaves_a_function_of_the_same_name() {
    let root = scratch("deny-own");
    let own = write(
        &root,
        "own.hgl",
        r#"module demo.own
const fn twice(x: i64) -> i64 => x + x
const fn apply(debug_print: const fn(i64) -> i64) -> i64 => debug_print(1)
const fn used() -> i64 => apply(twice)
"#,
    );
    let (status, report) = json_check(&[&own, "--deny", "debug-print"]);
    assert_eq!(status, Some(0), "{report}");
    assert!(denied_at(&report).is_empty(), "{report}");

    for (name, source) in [
        (
            "module.hgl",
            "module demo.taken\nconst fn debug_print(x: i64) -> i64 => x\n",
        ),
        (
            "helper.hgl",
            "module demo.helper\ntest t {\n    const fn debug_print(x: i64) -> i64 => x\n    assert true\n}\n",
        ),
    ] {
        let taken = write(&root, name, source);
        for deny in [&[][..], &["--deny", "debug-print"]] {
            let (status, report) = json_check(&[&[taken.as_str()], deny].concat());
            assert_eq!(status, Some(1), "{report}");
            let entries = report["diagnostics"].as_array().unwrap();
            assert_eq!(entries.len(), 1, "{report}");
            assert_eq!(entries[0]["code"], "name.duplicate", "{report}");
        }
    }
}

/// #435: every command that judges a program takes the option. It rejects
/// before anything is written, built or run.
#[test]
fn deny_debug_print_rejects_in_every_command() {
    let error = "error[constraint/denied.debug_print]";
    rejects_in_every_command("deny-commands", PRINTS, "debug-print", error, 2);
}

/// Asserts that `--deny check` rejects a program holding `module`, in each
/// command that takes the option, with `count` times `error` and nothing
/// written. `name` is the test's scratch directory.
fn rejects_in_every_command(name: &str, module: &str, check: &str, error: &str, count: usize) {
    let root = scratch(name);
    let source = root.join("source");
    write(&source, "log.hgl", module);
    write(
        &source,
        "app.hgl",
        "application demo.app\nfn entry() -> i64 => 1\neval entry()\n",
    );
    write(
        &source,
        "cases.hgl",
        "module demo.cases\ntest holds { assert true }\n",
    );
    let source = argument(&source);
    let out = root.join("out");
    let written = argument(&out);
    let test = "no case was run\n";
    for (command, said) in [
        (
            vec!["emit", &source, "--out", &written],
            "nothing written: the program is rejected\n",
        ),
        (vec!["test", &source], test),
        (
            vec!["test", &source, "--target", "hgraph", "--keep", &written],
            test,
        ),
        (vec!["build", &source, "--out", &written], ""),
        (
            vec!["run", &source, "--keep", &written],
            "not run: the program is rejected\n",
        ),
    ] {
        let output = hgl(&[command.as_slice(), &["--deny", check]].concat());
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{command:?}: {stderr}");
        assert_eq!(text(&output.stdout), said, "{command:?}");
        let reported = stderr.matches(error).count();
        assert_eq!(reported, count, "{command:?}: {stderr}");
        assert!(!out.join("modules").exists(), "{command:?}");
    }
}

/// #459: what each `denied.missing_docs` of `report` marks in `source`.
fn undocumented<'a>(report: &serde_json::Value, source: &'a str) -> Vec<&'a str> {
    let lines: Vec<&str> = source.lines().collect();
    let entries = report["diagnostics"].as_array().unwrap();
    entries
        .iter()
        .filter(|entry| entry["code"] == "denied.missing_docs")
        .map(|entry| {
            assert_eq!(entry["severity"], "error");
            assert_eq!(entry["catalogued"], false);
            assert_eq!(entry["rule"], serde_json::Value::Null);
            let part =
                |end: &str, name: &str| entry["primary"][end][name].as_u64().unwrap() as usize;
            assert_eq!(part("start", "line"), part("end", "line"));
            // The sources here are ASCII: a character is a byte.
            &lines[part("start", "line")][part("start", "character")..part("end", "character")]
        })
        .collect()
}

/// #459, SDOC-1, SDOC-10: `--deny missing-docs` is off unless it is given.
/// On, each kind of exported declaration without a comment, and each such
/// field, enum member and native property, is an error at its name.
#[test]
fn deny_missing_docs_reports_each_kind() {
    let root = scratch("deny-docs-kinds");
    let source = r#"module demo.bare
export const fn doubled(x: i64) -> i64 => x + x
export fn wired(x: i64) -> i64 => x
export operator joined<T>(a: T, b: T) -> T
export struct Lot {
    size: i64
    price: f64
}
export enum Side { buy, sell }
export const LIMIT: i64 = 3
export native type Handle { level: i64 }
export native const fn opened(level: i64) -> Handle
export feed ticks() -> i64
export adaptor steady serves ticks { ticks = 3 }
export abstract struct Item { strike: f64 }
export dispatch worth(what: atomic<Item>, spot: f64) -> f64 { return spot }
export mesh known(n: i64) -> result<i64, error> { return ok(n) }
"#;
    let file = write(&root, "bare.hgl", source);
    let (status, report) = json_check(&[&file]);
    assert_eq!(status, Some(0), "{report}");
    assert_eq!(report["diagnostics"], serde_json::json!([]));

    // A check asked for twice reports once.
    for times in [1, 2] {
        let mut arguments = vec![file.as_str()];
        arguments.extend(["--deny", "missing-docs"].repeat(times));
        let (status, report) = json_check(&arguments);
        assert_eq!(status, Some(1), "{report}");
        let wanted = [
            "doubled", "wired", "joined", "Lot", "size", "price", "Side", "buy", "sell", "LIMIT",
            "Handle", "level", "opened", "ticks", "steady", "Item", "strike", "worth", "known",
        ];
        assert_eq!(undocumented(&report, source), wanted, "{report}");
        let entries = report["diagnostics"].as_array().unwrap();
        assert_eq!(entries.len(), wanted.len(), "{report}");
        for (entry, what) in [(0, "value function `doubled`"), (4, "field `Lot.size`")] {
            let message = entries[entry]["message"].as_str().unwrap();
            assert!(
                message.contains(what) && message.contains("--deny missing-docs"),
                "{message}"
            );
        }
    }
}

/// #459, SDOC-4: nothing is reported of what has its comment, of a private
/// declaration, a candidate, a test, or a new default for an inherited field
/// (TYPE-4). An ordinary comment documents nothing (SDOC-1), and a comment on
/// the declaration is none on its member.
#[test]
fn deny_missing_docs_leaves_what_needs_no_comment() {
    let root = scratch("deny-docs-clean");
    let source = r#"module demo.documented
/** Twice `x`. */
export const fn doubled(x: i64) -> i64 => x + x
/** Joins two values. */
export operator joined<T>(a: T, b: T) -> T
impl const fn joined(a: i64, b: i64) -> i64 => a + b
/** What each lot has. */
export abstract struct Sized {
    /** How many. */
    size: i64 = 1
}
/** Two of them. */
export struct Pair: Sized { size = 2 }
/** A side. */
export enum Side {
    /** To buy. */
    buy,
    /** To sell. */
    sell
}
const fn hidden(x: i64) -> i64 => x
struct Inner { size: i64 }
enum Mode { on, off }
const LIMIT: i64 = 3
test holds {
    const fn helper(x: i64) -> i64 => x
    assert helper(1) == 1
}
"#;
    let file = write(&root, "documented.hgl", source);
    let (status, report) = json_check(&[&file, "--deny", "missing-docs"]);
    assert_eq!(status, Some(0), "{report}");
    assert_eq!(report["diagnostics"], serde_json::json!([]));

    let source = r#"module demo.partly
# Only an ordinary comment.
export const LIMIT: i64 = 3
/** A side. */
export enum Side {
    /** To buy. */
    buy,
    sell
}
"#;
    let file = write(&root, "partly.hgl", source);
    let (status, report) = json_check(&[&file, "--deny", "missing-docs"]);
    assert_eq!(status, Some(1), "{report}");
    assert_eq!(undocumented(&report, source), ["LIMIT", "sell"], "{report}");
}

/// #459: both checks may be asked for, and each finds its own. Every command
/// that takes the option rejects by this check too.
#[test]
fn deny_missing_docs_joins_debug_print_in_every_command() {
    let root = scratch("deny-docs-both");
    let source = PRINTS.replace("fn report", "export fn report");
    let file = write(&root, "log.hgl", &source);
    let both = ["--deny", "debug-print", "--deny", "missing-docs"];
    let (status, report) = json_check(&[&[file.as_str()], &both[..]].concat());
    assert_eq!(status, Some(1), "{report}");
    assert_eq!(report["diagnostics"].as_array().unwrap().len(), 3);
    assert_eq!(denied_at(&report), [(3, 8), (4, 8)]);
    assert_eq!(undocumented(&report, &source), ["report"], "{report}");

    let error = "error[constraint/denied.missing_docs]";
    rejects_in_every_command("deny-docs-commands", &source, "missing-docs", error, 1);
}

/// #459: the cheat sheet's source is accepted without the check, which rejects
/// only the export under the comment that says so. The example's sources pass
/// both checks.
#[test]
fn deny_missing_docs_on_the_documents_sources() {
    let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..");
    let sheet = root.join("docs/cheat-sheet/documented.hgl");
    let source = fs::read_to_string(&sheet).unwrap();
    let sheet = argument(&sheet);
    let (status, report) = json_check(&[&sheet]);
    assert_eq!(status, Some(0), "{report}");
    let (status, report) = json_check(&[&sheet, "--deny", "missing-docs"]);
    assert_eq!(status, Some(1), "{report}");
    assert_eq!(undocumented(&report, &source), ["ODD_LOTS"], "{report}");

    let example = argument(&root.join("examples/backtest-and-live"));
    let both = ["--deny", "debug-print", "--deny", "missing-docs"];
    let (status, report) = json_check(&[&[example.as_str()], &both[..]].concat());
    assert_eq!(status, Some(0), "{report}");
}

/// GEN-8c, UNIT-13: the cheat sheet and the sized-batches example each give a
/// generic value that a generic function computes, and both sources are
/// accepted (#4908). The example's `list<f64, 5>` holds only for that value.
/// `hgraph/documents.rs` runs the two documents.
#[test]
fn a_generic_call_computes_a_generic_value_in_the_documents_sources() {
    let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..");
    for (path, case) in [
        (
            "docs/cheat-sheet/values.hgl",
            "sized_by<kept_count<i64>(4)>(3) == 12",
        ),
        (
            "examples/sized-batches/sized_batches.hgl",
            "list<f64, 5> = flat_batch<with_reserve<f64>(readings_for(VENUES))>(2.5)",
        ),
    ] {
        let source = root.join(path);
        assert!(
            fs::read_to_string(&source).unwrap().contains(case),
            "{path}"
        );
        let (status, report) = json_check(&[&argument(&source)]);
        assert_eq!(status, Some(0), "{path}: {report}");
    }
}

/// #461: everything the pinned core exports has its documentation comment
/// (SDOC-1, SDOC-10). Core is given as a source root here, as the check does
/// not ask the core that the compiler supplies. The count of files shows that
/// it was read as the program's own. This guards the pin alone: the check in
/// core's own repository is #5428.
#[test]
fn deny_missing_docs_accepts_the_pinned_core() {
    let core = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../spec/hgl_core/hgl");
    let output = hgl(&["check", &argument(&core), "--deny", "missing-docs"]);
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let files = hgl_analyser::CORE_FILES.len();
    assert!(
        stdout.contains(&format!("checked {files} files in 1 module: no errors\n")),
        "{stdout}"
    );
}

/// #435: a name no check has is an error of the command line, which lists
/// the names there are. No source is read.
#[test]
fn deny_lists_its_names_for_an_unknown_one() {
    for command in ["check", "test", "run", "emit", "build"] {
        let output = hgl(&[command, "missing.hgl", "--deny", "print"]);
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{stderr}");
        assert!(output.stdout.is_empty());
        assert!(
            stderr.contains("invalid value 'print' for '--deny <NAME>'")
                && stderr.contains("debug-print")
                && stderr.contains("missing-docs"),
            "{stderr}"
        );
    }
}

/// CORE-11, GEN-5m, GEN-5l: each widening alone gives status 1.
#[test]
fn open_calls_reports_callback_and_member_widenings() {
    let root = scratch("open-call-widenings");
    for (operator, library) in [
        (
            "visit",
            "export operator visit<T, R>(f: const fn(T) -> R, a: T) -> i64
impl const fn visit(f: const fn(i64), a: i64) -> i64 => 1
export const fn drop_it() -> i64 => visit(fn(v) => v + 1, 10)",
        ),
        (
            "run_cb",
            "export operator run_cb<F>(f: F) -> i64
impl const fn run_cb(f: const fn(i64)) -> i64 => 1
export const fn drop_open() -> i64 => run_cb(fn(v) => v + 1)",
        ),
        (
            "shared",
            "export operator shared<R, F>(f: const fn(F) -> i64, x: R) -> i64
impl const fn shared(f: const fn(i64?) -> i64, x: i64) -> i64 => f(x)
export const fn widen(x: i64) -> i64 => shared(fn(v) => 3, x)",
        ),
        (
            "shade",
            "export enum Color { red, green }
export operator shade<T>(value: T) -> i64
impl const fn shade(value: list<Color?, 1>) -> i64 => 1
export const fn paint() -> i64 => shade([.red])",
        ),
    ] {
        write(&root, "lib.hgl", &format!("module lib\n{library}\n"));
        // ERR-10: dropping the callback result can already warn in an
        // ordinary check. Listing open calls must preserve diagnostics.
        let ordinary = hgl(&["check", &argument(&root)]);
        assert_eq!(ordinary.status.code(), Some(0), "{operator}");
        let output = hgl(&["check", "--open-calls", &argument(&root)]);
        // The list fails the check, whose last line names `hgl explain`.
        let reports = format!(
            "{}`hgl explain CODE` shows the rule\n",
            text(&ordinary.stderr)
        );
        assert_eq!(text(&output.stderr), reports, "{operator}");
        assert_eq!(output.status.code(), Some(1), "{operator}");
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let calls = report["calls"].as_array().unwrap();
        assert!(
            calls
                .iter()
                .any(|call| call["operator"] == operator && call["finding"] == "open"),
            "{report}"
        );
    }
}

/// CORE-11: `--open-calls` lists the calls a program could redirect, in place
/// of the summary. Findings give exit status 1 and ordinary diagnostics
/// still go to standard error.
#[test]
fn open_calls_are_listed_beside_the_ordinary_check() {
    use serde_json::{Value, json};
    let root = scratch("open-calls");
    let file = root.join("lib.hgl");
    let check = |lines: &str| {
        let head = "module lib\nexport operator plus_one<T>(value: T) -> i64\n";
        write(&root, "lib.hgl", &format!("{head}{lines}"));
        hgl(&["check", "--open-calls", &argument(&root)])
    };
    let read = |stdout: &[u8]| serde_json::from_slice::<Value>(stdout).unwrap();
    let call = "export const fn use_it(x: i64) -> i64 => plus_one(x)\n";

    let closed = "impl const fn plus_one(value: i64) -> i64 => 1\n";
    let output = check(&format!("{closed}{call}"));
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), "");
    assert_eq!(read(&output.stdout), json!({"version": 1, "calls": []}));

    let generic = "impl const fn plus_one<T>(value: T) -> i64 => 1\n";
    let output = check(&format!("{generic}{call}"));
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stderr), "`hgl explain CODE` shows the rule\n");
    let at = |line: u32, from: u32, to: u32| place(&argument(&file), (line, from), (line, to));
    let reason = "the candidate is generic: one for these types alone outranks it (GEN-5n)";
    let entry = json!({
        "finding": "open",
        "reason": reason,
        "operator": "plus_one",
        "rule": null,
        "location": at(3, 41, 52),
        "operands": ["i64"],
        "requested": "i64",
        "candidate": at(2, 14, 22),
    });
    assert_eq!(
        read(&output.stdout),
        json!({"version": 1, "calls": [entry]})
    );

    // GEN-9: the request shown is that of the domain the finding is of,
    // whichever comes last.
    for domains in ["f64, i64", "i64, f64"] {
        let law = format!(
            "export operator unit_of<T>(by: str) -> T
impl const fn unit_of(by: str) -> i64 => 0
impl const fn unit_of(by: any) -> f64 => 0.0
export operator merged<T>(x: T, y: T) -> T
    properties<{domains}> {{ identity = unit_of(\"0\") }}
"
        );
        let calls = read(&check(&law).stdout)["calls"].take();
        assert_eq!(calls.as_array().unwrap().len(), 1, "{calls}");
        assert_eq!(calls[0]["requested"], "f64");
        assert_eq!(calls[0]["candidate"], at(4, 14, 21));
    }

    // FMT-5: a call no name shows says which rule makes it.
    let output = check("export const fn text(xs: list<i64>) -> str => format(\"{}\", xs)\n");
    let calls = read(&output.stdout)["calls"].take();
    let rules: Vec<_> = calls
        .as_array()
        .unwrap()
        .iter()
        .map(|call| &call["rule"])
        .collect();
    assert_eq!(rules, [&json!(null), &json!("FMT-5")], "{calls}");

    // GEN-19f: a client can redirect either spelling for a dictionary.
    // A list uses core's candidates, which clients cannot replace.
    let output = check(
        "impl const fn slice<T>{closed: ClosedEnds = .begin}(sequence: T, begin: i64? = null, end: i64? = null, step: i64 = 1) -> i64 => 1
export const fn bracket(x: dict<str, i64>) -> i64 => x[1:]
export const fn named(x: dict<str, i64>) -> i64 => slice(x, 1)
export const fn tail(xs: list<i64>) -> list<i64> => slice(xs, 1)
export const fn tail_bracket(xs: list<i64>) -> list<i64> => xs[1:]
",
    );
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    let calls = read(&output.stdout)["calls"].take();
    assert_eq!(calls.as_array().unwrap().len(), 2, "{calls}");
    for call in calls.as_array().unwrap() {
        assert_eq!(call["operator"], "slice");
        assert_eq!(call["finding"], "open");
    }
    assert_eq!(calls[0]["location"], at(3, 53, 58));
    assert_eq!(calls[1]["location"], at(4, 51, 62));

    let output = check("export const fn tail(xs: list<i64>) -> list<i64> => slice(xs, 1)\n");
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(read(&output.stdout), json!({"version": 1, "calls": []}));

    // GEN-7j, GEN-19f: a client can choose the receiver of a bracket slice.
    let output = check("export const fn generic_tail<T>(x: T) -> T => x[1:]\n");
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    let calls = read(&output.stdout)["calls"].take();
    assert_eq!(calls.as_array().unwrap().len(), 1, "{calls}");
    assert_eq!(calls[0]["operator"], "slice");
    assert_eq!(calls[0]["finding"], "undecided");

    // GEN-5o, FN-6: the instance determines whether the operand is live.
    let output = check(
        "export operator both<T>(a: T, b: T) -> i64
impl fn both(a: i64, b: i64) -> i64 { when { return 1 } }
operator either<T>(const x: T) -> i64
impl const fn either<T>(const x: T) -> i64 requires T != i64 => 5
impl fn either<T>(const x: T) -> i64 requires T == i64 { yield 0us: 10 }
export fn uncertain<X>(x: i64, const y: X) -> i64 requires X in {i64, str} => both(either(y), either(y))
",
    );
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    let calls = read(&output.stdout)["calls"].take();
    assert_eq!(calls.as_array().unwrap().len(), 1, "{calls}");
    assert_eq!(calls[0]["finding"], "undecided");

    // A warning goes to standard error, beside the list.
    let warned = "fn dormant(a: f64) -> f64 {\n    when modified([]) { return a }\n}\n";
    let output = check(&format!("{generic}{call}{warned}"));
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("node.no_activation"));
    assert_eq!(read(&output.stdout)["calls"].as_array().unwrap().len(), 1);

    // A program with an error has no list.
    let output = check(&format!("{generic}{call}const fn wrong() -> i64 => true\n"));
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(text(&output.stderr).contains("type.mismatch"));

    for other in ["--json", "--modules"] {
        let output = hgl(&["check", "--open-calls", other, &argument(&root)]);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
}

/// TYPE-11: "Its maximum and minimum have one constant kind: tick count
/// or duration." A local annotation's minimum read as a live `i64`
/// connection is a tick count under the duration maximum, so the check
/// rejects it (`rolling_window.size_kind`) at that minimum. The pinned
/// issue's literal and duration controls are window tests in the
/// analyser.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn json_rejects_a_runtime_local_as_a_duration_windows_minimum() {
    let root = scratch("json-window-runtime-minimum");
    let file = write(
        &root,
        "local.hgl",
        concat!(
            "module audit.window_min\n",
            "fn local_min(width: i64) -> i64 {\n",
            "    let local = width\n",
            "    var w: rolling_window<i64, 3us, local>\n",
            "    return 0\n",
            "}\n",
        ),
    );
    let (status, report) = json_check(&[&file]);
    assert_eq!(status, Some(1));
    let items = report["diagnostics"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{report}");
    assert_eq!(items[0]["severity"], "error");
    assert_eq!(items[0]["category"], "type");
    assert_eq!(items[0]["code"], "rolling_window.size_kind");
    assert_eq!(items[0]["rule"], "TYPE-11");
    assert_eq!(items[0]["primary"], place(&file, (3, 36), (3, 41)));
    assert_eq!(
        items[0]["related"][0],
        serde_json::json!({
            "message": "the maximum",
            "location": place(&file, (3, 31), (3, 34)),
        })
    );
}

/// TYPE-11: "Its maximum and minimum have one constant kind: tick count
/// or duration." A local annotation's size read as a live `str`
/// connection is neither, so the check rejects it
/// (`rolling_window.size_kind`) at that operand, as the maximum and as
/// the minimum. The pinned issue's tick-count and duration constant
/// controls still check cleanly.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn json_rejects_a_live_str_connection_as_a_window_size() {
    let root = scratch("json-window-live-str");
    let file = write(
        &root,
        "live_str.hgl",
        concat!(
            "module audit.window_kind\n",
            "fn live_max(width: str) -> i64 {\n",
            "    let local = width\n",
            "    var w: rolling_window<i64, local>\n",
            "    return 0\n",
            "}\n",
            "fn live_min(width: str) -> i64 {\n",
            "    let local = width\n",
            "    var w: rolling_window<i64, 3, local>\n",
            "    return 0\n",
            "}\n",
        ),
    );
    let (status, report) = json_check(&[&file]);
    assert_eq!(status, Some(1));
    let items = report["diagnostics"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{report}");
    for (item, primary) in items.iter().zip([
        place(&file, (3, 31), (3, 36)),
        place(&file, (8, 34), (8, 39)),
    ]) {
        assert_eq!(item["severity"], "error");
        assert_eq!(item["category"], "type");
        assert_eq!(item["code"], "rolling_window.size_kind");
        assert_eq!(item["rule"], "TYPE-11");
        assert_eq!(item["primary"], primary);
        assert_eq!(
            item["message"],
            "a window's size is a tick count or a duration, and this is a string"
        );
    }

    let control = write(
        &root,
        "control.hgl",
        concat!(
            "module audit.window_kind_control\n",
            "fn tick_control(width: i64) -> i64 {\n",
            "    var w: rolling_window<i64, 3, 1>\n",
            "    return 0\n",
            "}\n",
            "fn duration_control(width: i64) -> i64 {\n",
            "    var w: rolling_window<i64, 3us, 1us>\n",
            "    return 0\n",
            "}\n",
        ),
    );
    let (status, report) = json_check(&[&control]);
    assert_eq!(status, Some(0), "{report}");
    assert_eq!(report["diagnostics"].as_array().unwrap().len(), 0);
}

/// GEN-1/8 and EXPR-5: an ordinary call holds a written literal to its
/// parameter's type once the call supplies all its generics, whatever
/// order they are written in. The pinned issue's reproducer rejects the
/// `str` at `"bid"` in both orders, and the matching `str` cases check
/// cleanly.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn json_rejects_a_literal_against_a_later_generic_type() {
    let root = scratch("json-literal-later-type");
    let file = write(
        &root,
        "written_value.hgl",
        concat!(
            "module example.written_value\n",
            "const fn later<const Key: T, T>(weight: T) -> T => weight\n",
            "const fn earlier<T, const Key: T>(weight: T) -> T => weight\n",
            "test wrong_later { assert later<\"bid\", i64>(4) == 4 }\n",
            "test wrong_earlier { assert earlier<i64, \"bid\">(4) == 4 }\n",
            "test right_later { assert later<\"bid\", str>(\"bid\") == \"bid\" }\n",
            "test right_earlier { assert earlier<str, \"bid\">(\"bid\") == \"bid\" }\n",
        ),
    );
    let (status, report) = json_check(&[&file]);
    assert_eq!(status, Some(1));
    let items = report["diagnostics"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{report}");
    for (item, (primary, message)) in items.iter().zip([
        (
            place(&file, (3, 32), (3, 37)),
            "this is `str`, and the generic value parameter `Key` is `i64`",
        ),
        (
            place(&file, (4, 41), (4, 46)),
            "this is a `str`, and `Key` of `earlier` is `i64`",
        ),
    ]) {
        assert_eq!(item["severity"], "error");
        assert_eq!(item["category"], "type");
        assert_eq!(item["code"], "type.mismatch");
        assert_eq!(item["rule"], "EXPR-5");
        assert_eq!(item["primary"], primary);
        assert_eq!(item["message"], message);
    }
}

/// Runs `hgl check --json` on `roots`, and gives its exit status and
/// the report it wrote. It writes nothing else: standard error is empty.
fn json_check(roots: &[&str]) -> (Option<i32>, serde_json::Value) {
    let output = hgl(&[&["check", "--json"], roots].concat());
    assert_eq!(text(&output.stderr), "");
    let report = serde_json::from_slice(&output.stdout).expect("the report is JSON");
    (output.status.code(), report)
}

/// A place as the report writes it: the file, and the line and the
/// character of each end of the range.
fn place(file: &str, start: (u32, u32), end: (u32, u32)) -> serde_json::Value {
    serde_json::json!({
        "file": file,
        "start": {"line": start.0, "character": start.1},
        "end": {"line": end.0, "character": end.1},
    })
}

/// ERR-1: "Distinguish source rejection, execution failure, ...". A
/// syntax error rejects the source: it is in the report, and the check
/// exits with status 1. Both of the file's errors are there: the `{`
/// where a parameter is missing, and what is missing at the end of the
/// file, which is after its last line break: line 2, character 0.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn json_reports_a_syntax_error_and_exits_one() {
    let root = scratch("json-syntax");
    let file = write(&root, "a.hgl", "module m\nfn scale( {}\n");
    let (status, report) = json_check(&[&file]);
    assert_eq!(status, Some(1));
    let items = report["diagnostics"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{report}");
    for item in items {
        assert_eq!(item["severity"], "error", "{report}");
        assert_eq!(item["category"], "parse", "{report}");
        assert_eq!(item["code"], "syntax.expected_token", "{report}");
    }
    assert_eq!(items[0]["primary"], place(&file, (1, 10), (1, 11)));
    assert_eq!(items[1]["primary"], place(&file, (2, 0), (2, 0)));
}

/// LEX-16: "One U+FEFF at the start of a source is ignored." A column
/// of the first line counts from after it: `1bad` is characters 7 to 11
/// of line 0, as it is in the file without the mark.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn json_columns_of_the_first_line_count_after_a_byte_order_mark() {
    let root = scratch("json-bom");
    let file = write(&root, "a.hgl", "\u{feff}module 1bad\n");
    let (status, report) = json_check(&[&file]);
    assert_eq!(status, Some(1));
    let items = report["diagnostics"].as_array().unwrap();
    assert!(!items.is_empty(), "{report}");
    for item in items {
        assert_eq!(item["primary"], place(&file, (0, 7), (0, 11)), "{report}");
    }
}

/// LEX-15: "A line break is a line feed, a carriage return immediately
/// followed by a line feed, or a carriage return alone." In a file whose
/// lines end in a carriage return alone, the second `scale` (UNIT-5) is
/// on line 2, and the first, the related place, on line 1.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn json_counts_lines_that_end_in_a_lone_carriage_return() {
    let root = scratch("json-cr");
    let file = write(&root, "a.hgl", "module m\rfn scale() {}\rfn scale() {}\r");
    let (status, report) = json_check(&[&file]);
    assert_eq!(status, Some(1));
    let items = report["diagnostics"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{report}");
    assert_eq!(items[0]["code"], "name.duplicate");
    assert_eq!(items[0]["rule"], "UNIT-5");
    assert_eq!(items[0]["primary"], place(&file, (2, 3), (2, 8)));
    assert_eq!(
        items[0]["related"][0]["location"],
        place(&file, (1, 3), (1, 8))
    );
}

/// What is missing at the end of a file with no line break after its
/// last line is at the end of that line: line 1, character 9.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn json_places_an_error_at_the_end_of_a_file_with_no_final_newline() {
    let root = scratch("json-eof");
    let file = write(&root, "a.hgl", "module m\nfn scale(");
    let (status, report) = json_check(&[&file]);
    assert_eq!(status, Some(1));
    let items = report["diagnostics"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{report}");
    assert_eq!(items[0]["code"], "syntax.expected_token");
    assert_eq!(items[0]["primary"], place(&file, (1, 9), (1, 9)));
}

/// LEX-16: "Source that is not well-formed UTF-8 is a source error."
/// The file is reported once, as `syntax.invalid_encoding`, with a range
/// of no width at the first byte that is not UTF-8: line 1, character 0.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn json_reports_a_file_that_is_not_utf8_once() {
    let root = scratch("json-encoding");
    let path = root.join("a.hgl");
    fs::write(&path, b"module m\n\xff\n").unwrap();
    let file = argument(&path);
    let (status, report) = json_check(&[&file]);
    assert_eq!(status, Some(1));
    let items = report["diagnostics"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{report}");
    assert_eq!(items[0]["category"], "parse");
    assert_eq!(items[0]["code"], "syntax.invalid_encoding");
    assert_eq!(items[0]["rule"], "LEX-16");
    assert_eq!(items[0]["primary"], place(&file, (1, 0), (1, 0)));
}

/// UNIT-12: "outside core's mandatory module neither a declaration nor
/// an import alias takes a prelude name". A program that declares a
/// function core's module has is rejected, and core's declaration is
/// the related place. That is in the core the compiler supplies, which
/// was read from no path: its file is the compiler's display name for it.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn json_names_a_file_of_the_supplied_core_by_its_display_name() {
    let root = scratch("json-core");
    let file = write(
        &root,
        "a.hgl",
        "module m\nexport const fn log_debug(logger: Logger, message: str) {\n}\n",
    );
    let (status, report) = json_check(&[&file]);
    assert_eq!(status, Some(1));
    let items = report["diagnostics"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{report}");
    assert_eq!(items[0]["code"], "name.duplicate");
    assert_eq!(items[0]["rule"], "UNIT-12");
    assert_eq!(items[0]["primary"]["file"], file.as_str());
    assert_eq!(
        items[0]["related"][0]["location"]["file"],
        "<core>/core/core.hgl"
    );
}

/// UNIT-5: "Duplicate ordinary functions of the same name/role ... in
/// one scope are rejected." Two source roots given together are one
/// program, with one report: the second `scale` is in one root's file
/// and the first, the related place, in the other's, each named by its
/// path under the root it was found in.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn json_reports_two_source_roots_together() {
    let root = scratch("json-roots");
    let first = write(&root, "one/a.hgl", "module m\nfn scale() {}\n");
    let second = write(&root, "two/b.hgl", "module m part second\nfn scale() {}\n");
    let (status, report) =
        json_check(&[&argument(&root.join("one")), &argument(&root.join("two"))]);
    assert_eq!(status, Some(1));
    let items = report["diagnostics"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{report}");
    assert_eq!(items[0]["code"], "name.duplicate");
    assert_eq!(items[0]["primary"], place(&second, (1, 3), (1, 8)));
    assert_eq!(
        items[0]["related"][0]["location"],
        place(&first, (1, 3), (1, 8))
    );
}

/// RUN-2, SVC-11 items 7 and 8, SVC-28: `hgl check` admits the services of
/// each application and of each run of a test, and reports what fails with
/// the status of a rejected program. One that is admitted checks.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn the_services_of_each_run_are_admitted() {
    let module = concat!(
        "module m\n",
        "export feed ticks() -> i64\n",
        "channel wire(send: i64) -> i64\n",
        "export adaptor listener serves ticks { ticks = wire(7) }\n",
        "export native adaptor socket{host: str} serves wire\n",
        "export adaptor echo serves wire { wire = wire.send }\n",
        "export fn entry() -> i64 => ticks()\n",
    );
    let checked = |name: &str, binds: &str, run: &str| {
        let root = scratch(name);
        write(&root, "m.hgl", module);
        let application = format!("application a\nuse m as m\n{binds}{run} m::entry()\n");
        write(&root, "a.hgl", &application);
        let output = hgl(&["check", &argument(&root)]);
        (output.status.code(), text(&output.stderr))
    };
    let live = "bind m::listener\nbind m::socket{host: \"h\"}\n";
    let (status, reports) = checked("services-admitted", live, "run");
    assert_eq!((status, reports.as_str()), (Some(0), ""));
    let (status, reports) = checked("services-unbound", "bind m::listener\n", "run");
    assert_eq!(status, Some(1), "{reports}");
    assert!(
        reports.contains("error[phase/admission.not_bound]")
            && reports.contains("the default instance of `wire` is called"),
        "{reports}"
    );
    let (status, reports) = checked("services-simulated", live, "eval");
    assert_eq!(status, Some(1), "{reports}");
    assert!(
        reports.contains("error[phase/admission.native_simulated]"),
        "{reports}"
    );
    let twice = "bind m::listener\nbind m::echo\nbind m::echo\n";
    let (status, reports) = checked("services-twice", twice, "eval");
    assert_eq!(status, Some(1), "{reports}");
    assert!(
        reports.contains("error[phase/admission.bound_twice]"),
        "{reports}"
    );
    // SVC-39: a cycle through two adaptors.
    let module = module.replace("wire(7)", "wire(sent())")
        + "export feed sent() -> i64\n\
           export adaptor spy serves wire, sent {\n    wire = 0\n    sent = wire.send\n}\n";
    let root = scratch("services-cycle");
    write(&root, "m.hgl", &module);
    let application = "application a\nuse m as m\nbind m::listener\nbind m::spy\neval m::entry()\n";
    write(&root, "a.hgl", application);
    let output = hgl(&["check", &argument(&root)]);
    let reports = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{reports}");
    assert!(
        reports.contains("error[phase/admission.connection_cycle]"),
        "{reports}"
    );
}

/// SVC-11 item 7, CTRL-7, FN-17: admission sees services reached through a
/// specialized callback even when there is no lowering adapter for the child.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn native_collection_callbacks_are_checked_for_service_bindings() {
    let cases = [
        (
            "tree-reduce",
            r#"fn combine<T>(a: T, b: T) -> T {
    audit(1.0)
    return a
}
fn entry(xs: dict<str, f64>) -> f64 =>
    reduce{associative: true, commutative: true}(
        fn(a: f64, b: f64) => combine<f64>(a, b), xs, 0.0)
"#,
            r#"entry([{"a": 1.0}])"#,
        ),
        (
            "two-list-map",
            r#"fn record_pair<T>(first: T, second: T) {
    audit(1.0)
}
fn entry(first: list<f64>, second: list<f64>) -> f64 {
    map{join: .outer}(record_pair<f64>, first, second)
    return 0.0
}
"#,
            "entry([[1.0]], [[2.0]])",
        ),
    ];
    for (name, functions, call) in cases {
        let root = scratch(name);
        let source = |binding| {
            format!(
                "module m\npublish audit(event: f64)\nfeed seen() -> f64\n\
                 adaptor journal serves audit, seen {{ seen = 0.0 }}\n\
                 {functions}test t {{\n{binding}    let total = eval {call}\n}}\n"
            )
        };
        let file = write(&root, "m.hgl", &source(""));
        let output = hgl(&["check", &file]);
        let reports = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{name}: {reports}");
        assert!(
            reports.contains("error[phase/admission.not_bound]")
                && reports.contains("the default instance of `audit` is called"),
            "{name}: {reports}"
        );

        write(&root, "m.hgl", &source("    bind journal\n"));
        let output = hgl(&["check", &file]);
        let reports = text(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{name}: {reports}");
    }
}
