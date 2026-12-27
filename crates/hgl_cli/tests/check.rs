//! Runs `hgl check` the way a user would.
//!
//! The programs are written by the tests when they run, into a scratch
//! directory of their own each. The last test reads core's conformance
//! cases from the pinned `spec/` directory.

mod common;

use std::fs;
use std::path::Path;

use common::cases::{annotated_cases, sources_below};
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
            Command::new(env!("CARGO_BIN_EXE_hgl"))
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
    let file = write(
        &root,
        "a.hgl",
        "module m\nfn dormant(a: f64) -> f64 {\n    when modified([]) { return a }\n}\n",
    );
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

/// The declarations of core's rejection cases the compiler does not yet
/// reject: the `[rejections]` of `crates/hgl_hgraph/ci/unsupported_cases.toml`,
/// each listed under a reason that names the rule not yet built.
fn unrejected() -> Vec<String> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../hgl_hgraph/ci/unsupported_cases.toml");
    let text = fs::read_to_string(path).expect("the list of unsupported cases");
    text.lines()
        .skip_while(|line| line.trim() != "[rejections]")
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('['))
        .filter_map(|line| {
            let name = line.trim().strip_prefix('"')?.strip_suffix("\",")?;
            Some(name.rsplit_once("::")?.1.to_string())
        })
        .collect()
}

/// Expected warnings in Core's conformance packs (`#1572`), from the list
/// shared with `hgl_analyser/tests/analyser/corpus.rs`.
struct ExpectedWarning {
    file: String,
    declaration: String,
    code: String,
    count: usize,
}

fn expected_warnings() -> Vec<ExpectedWarning> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../hgl_analyser/tests/conformance_warnings.toml");
    let text = fs::read_to_string(path).expect("the list of expected conformance warnings");
    text.lines()
        .filter_map(|line| {
            let entry = line.trim().strip_prefix('"')?.strip_suffix("\",")?;
            let mut parts = entry.split('|').map(str::trim);
            let file = parts.next()?.to_string();
            let declaration = parts.next()?.to_string();
            let code = parts.next()?.to_string();
            let count = parts.next()?.parse().expect("warning count");
            assert!(parts.next().is_none(), "unexpected extra field in {entry}");
            Some(ExpectedWarning {
                file,
                declaration,
                code,
                count,
            })
        })
        .collect()
}

/// Splits `text` into lines at LF, CRLF, or lone CR (LEX-15).
fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            lines.push(&text[start..i]);
            i += if bytes.get(i + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
            start = i;
        } else if bytes[i] == b'\n' {
            lines.push(&text[start..i]);
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < text.len() || lines.is_empty() {
        lines.push(&text[start..]);
    }
    lines
}

/// Every 1-based line range of declarations or tests named `name` in `text`.
fn declaration_ranges(text: &str, name: &str) -> Vec<std::ops::Range<usize>> {
    let lines = split_lines(text);
    let starts = |line: &str| {
        // A declaration of the test scope is indented in its block.
        let line = line.trim_start();
        let line = line.strip_prefix("export ").unwrap_or(line);
        [
            "fn ",
            "const fn ",
            "impl ",
            "struct ",
            "abstract struct ",
            "enum ",
            "native ",
            "operator ",
            "test ",
        ]
        .iter()
        .any(|word| line.starts_with(word))
    };
    let matches_name = |line: &str| {
        let Some((_, rest)) = line.split_once(&format!(" {name}")) else {
            return false;
        };
        rest.is_empty()
            || rest.starts_with('(')
            || rest.starts_with('<')
            || rest.starts_with('{')
            || rest.starts_with(':')
            || rest.starts_with(char::is_whitespace)
    };
    let mut ranges = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        if starts(lines[index]) && matches_name(lines[index]) {
            let end = lines[index + 1..]
                .iter()
                .position(|line| starts(line) || line.starts_with("/**"))
                .map_or(lines.len(), |after| index + 1 + after);
            ranges.push(index + 1..end + 1);
            index = end;
        } else {
            index += 1;
        }
    }
    assert!(!ranges.is_empty(), "no declaration `{name}`");
    ranges
}

/// Parses `(file_name, 1-based line, code)` from `hgl check` stderr warnings
/// and verifies they match `conformance_warnings.toml` for `files`.
fn check_pack_warnings(
    module: &str,
    directory: &str,
    files: &[(String, String)],
    stderr: &str,
) -> usize {
    assert!(!stderr.contains("error["), "{module}:\n{stderr}");
    let mut found: Vec<(String, usize, String)> = Vec::new();
    let mut pending_code: Option<String> = None;
    for line in stderr.lines() {
        if let Some(rest) = line.strip_prefix("warning[") {
            let code = rest
                .split_once(']')
                .unwrap_or_else(|| panic!("{module}: malformed warning line: {line}"))
                .0
                .to_string();
            assert!(
                pending_code.is_none(),
                "{module}: missing location for warning\n{stderr}"
            );
            pending_code = Some(code);
        } else if let Some(loc) = line.trim_start().strip_prefix("┌─ ")
            && let Some(code) = pending_code.take()
        {
            let (path, _rest) = loc.rsplit_once(':').unwrap();
            let (path, line_str) = path.rsplit_once(':').unwrap();
            let file_name = Path::new(path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_string();
            let line_num: usize = line_str.parse().unwrap();
            found.push((file_name, line_num, code));
        }
    }
    assert!(
        pending_code.is_none(),
        "{module}: trailing warning without location\n{stderr}"
    );

    let mut expected_total = 0usize;
    for entry in expected_warnings() {
        let Some(relative) = entry.file.strip_prefix(&format!("{directory}/")) else {
            continue;
        };
        if relative.contains('/') {
            continue;
        }
        let Some((_, text)) = files.iter().find(|(name, _)| name == relative) else {
            // Listed file is not in this pinned pack: skip (#1572).
            continue;
        };
        let ranges = declaration_ranges(text, &entry.declaration);
        let mut matched = 0usize;
        found.retain(|(file_name, line_num, code)| {
            let hits = file_name == relative
                && code == &entry.code
                && ranges.iter().any(|range| range.contains(line_num));
            if hits {
                matched += 1;
                false
            } else {
                true
            }
        });
        assert_eq!(
            matched, entry.count,
            "{module}: expected {} `{}` warning(s) in `{}` of `{}`, found {matched}\n{stderr}",
            entry.count, entry.code, entry.declaration, entry.file
        );
        expected_total += entry.count;
    }
    assert!(
        found.is_empty(),
        "{module}: unexpected warnings: {found:?}\n{stderr}"
    );
    expected_total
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

/// TST-12, TST-18: the count that the pack is held to is of cases, not of
/// annotations: each item or file that owns one (hgl-compiler#2685).
#[test]
fn the_cases_of_a_source_are_counted_by_what_owns_them() {
    let directory = scratch("counted_cases");
    let source = |name: &str, text: &str| write(&directory, name, text);
    source(
        "items.hgl",
        concat!(
            "module m\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn a() -> bool => 1\n",
            "test {\n",
            "    # expect-error(type, \"type.mismatch\")\n",
            "    const fn b() -> bool => 1\n",
            "    test c {\n",
            "        # expect-error(type, \"type.mismatch\")\n",
            "        assert 1\n",
            "        # expect-error(type, \"type.mismatch\")\n",
            "        assert 2\n",
            "    }\n",
            "}\n",
            "# not one: expect-error\n",
            "const fn d() -> bool => true\n",
        ),
    );
    source(
        "file.hgl",
        concat!(
            "# expect-error(name, \"module.duplicate_part\")\n",
            "module m part p\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn e() -> bool => 1\n",
        ),
    );
    // Three items of the first file, and the second file whole.
    assert_eq!(annotated_cases(&sources_below(&directory)), 4);
}

/// UNIT-1, CONF-3: core's conformance packs are modules of named parts,
/// each in its own directory: the language pack's accepted cases, the
/// runtime cases and the real-time tier each assemble alone. The language
/// pack's rejections, `conformance.language.rejected`, are a module of
/// their own, which `hgl test` passes, each case rejected as its
/// annotation says (TST-12, TST-14), but for those listed as not yet
/// rejected (`unrejected`), each of which fails as no other does.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn each_conformance_pack_is_its_own_module() {
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/hgl_core/tests/conformance");
    assert!(
        core.is_dir(),
        "no conformance cases; run `git submodule update --init`"
    );
    let rejections = core.join("language").join("rejected");
    let tested = hgl(&["test", &argument(&rejections), "--rejections-only"]);
    assert_eq!(text(&tested.stderr), "");
    let stdout = text(&tested.stdout);
    let failed: Vec<String> = stdout
        .lines()
        .filter(|line| line.starts_with("FAILED"))
        .filter_map(|line| line.rsplit_once(' ').map(|(_, name)| name.to_string()))
        .collect();
    let listed = unrejected();
    assert_eq!(failed, listed, "{stdout}");
    let code = if listed.is_empty() { 0 } else { 1 };
    assert_eq!(tested.status.code(), Some(code), "{stdout}");
    // Every case the pack annotates is run, whatever the pin holds.
    let annotated = annotated_cases(&sources_below(&rejections));
    assert!(annotated > 0, "the pack annotates no case");
    assert!(
        stdout.contains(&format!(
            "rejection cases: {} passed, {} failed\n",
            annotated - listed.len(),
            listed.len()
        )),
        "{stdout}"
    );

    for (module, directory, part, test) in PACK_MODULES {
        // The module's own files, as they are, and none from below them.
        let source = directory
            .split('/')
            .fold(core.clone(), |path, step| path.join(step));
        let cases = scratch(&module.replace('.', "_"));
        let mut copied = Vec::new();
        for entry in fs::read_dir(&source).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension == "hgl") {
                let name = path.file_name().unwrap().to_str().unwrap().to_string();
                let contents = fs::read_to_string(&path).unwrap();
                write(&cases, &name, &contents);
                copied.push((name, contents));
            }
        }
        let output = hgl(&["check", &argument(&cases), "--modules"]);
        let warnings = check_pack_warnings(module, directory, &copied, &text(&output.stderr));
        assert_eq!(output.status.code(), Some(0), "{module}");
        let stdout = text(&output.stdout);
        assert!(
            stdout.starts_with(&format!("module {module}\n")),
            "{stdout}"
        );
        assert_eq!(stdout.matches("\nmodule ").count(), 0, "{stdout}");
        assert!(stdout.contains(&format!(" part {part}\n")), "{stdout}");
        assert!(stdout.contains(&format!("\n  test {test}\n")), "{stdout}");
        let summary = match warnings {
            0 => " in 1 module: no errors\n".to_string(),
            1 => " in 1 module: no errors, 1 warning\n".to_string(),
            n => format!(" in 1 module: no errors, {n} warnings\n"),
        };
        assert!(stdout.contains(&summary), "{stdout}");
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
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/hgl_core/hgl");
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

/// CORE-11: `--open-calls` lists the calls a program could redirect, in place
/// of the summary. Diagnostics and the exit status are those of `hgl check`.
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
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), "");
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

    // A warning goes to standard error, beside the list.
    let warned = "fn dormant(a: f64) -> f64 {\n    when modified([]) { return a }\n}\n";
    let output = check(&format!("{generic}{call}{warned}"));
    assert_eq!(output.status.code(), Some(0));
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
