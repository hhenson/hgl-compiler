//! #3221: the same programs through the ordinary and shared front ends,
//! compared through analysis and lowering. No timing threshold is involved.

#[path = "../../hgl_analyser/tests/analyser/common/mod.rs"]
mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use hgl_analyser::{
    CallableLimits, Program, analyse_production, analyse_with_selections, dump_body_tree,
    dump_typed_bodies,
};
use hgl_diagnostics::Diagnostics;
use hgl_driver::source::{CoreBase, Parsed, ProgramSources, parse_sources_with_core};
use hgl_parser::Limits;

use common::KEPT;

type Files = Vec<(String, Vec<u8>)>;

/// UNIT-1, GEN-4, GEN-5, TST-1, UNIT-14, TYPE-3. These programs must
/// continue to differ only in what they declare, whatever ran first.
const SAMPLE: &[(&str, Option<&str>)] = &[
    ("module aaa\nconst fn one() -> i64 => 1 + 0\n", None),
    (
        "module z\nstruct Tag {}\ntest local {\nimpl const fn eq_(lhs: Tag, rhs: Tag) -> bool => true\nassert Tag() == Tag()\n}\n",
        None,
    ),
    (
        "application app\nstruct Tag {}\nimpl const fn eq_(lhs: Tag, rhs: Tag) -> bool => false\nfn ticks() -> i64 { yield 1s: 1 }\neval ticks()\n",
        Some("application.implementation"),
    ),
    (
        "module m\nstruct Day : Weekdays {}\n",
        Some("struct.parent"),
    ),
    (
        "module m\nstruct Tag {}\nimpl const fn eq_(lhs: Tag, rhs: Tag) -> bool => missing\n",
        Some("name.unknown"),
    ),
    // LEX-2 and TST-13: malformed explicit source without either corpus trigger.
    ("module m\n/* never closed\n", Some("comment.unclosed")),
    (
        "module m\nfn f(x: i64) -> 5 => x\n",
        Some("syntax.expected_token"),
    ),
    // TST-13: the candidate exists only in the restored case.
    (
        "module m\nstruct Tag {}\n# expect-error(name, \"name.unknown\")\nimpl const fn eq_(lhs: Tag, rhs: Tag) -> bool => missing\n",
        Some("name.unknown"),
    ),
];

#[test]
fn shared_core_matches_fresh() {
    // All workers must receive the same process base.
    let mut cases: Vec<Files> = SAMPLE
        .iter()
        .map(|(text, _)| vec![("m.hgl".into(), text.as_bytes().to_vec())])
        .collect();
    let mut order = vec![
        ("z.hgl".into(), b"module z\n".to_vec()),
        ("a.hgl".into(), b"module aaa\nstruct A {}\n".to_vec()),
    ];
    cases.push(order.clone());
    order.reverse();
    cases.push(order);
    cases.push(vec![(
        "<core>/core/core.hgl".into(),
        b"module core\nexport struct Custom {}\n".to_vec(),
    )]);
    if cfg!(feature = "nightly") {
        corpus(&mut cases);
    }
    let mut cases: Vec<_> = cases.into_iter().map(|files| (files, None)).collect();
    // TST-18 and TST-20: the annotated part sorts first, but its duplicate
    // diagnostic must still belong to the restored file, not the surviving part.
    cases.push((
        vec![
            (
                "b.hgl".into(),
                b"module examples.shared_part part curves\nexport const FLAT: f64 = 0.0\n"
                    .to_vec(),
            ),
            (
                "a.hgl".into(),
                b"# expect-error(module, \"module.duplicate_part\")\nmodule examples.shared_part part curves\nexport const STEEP: f64 = 1.0\n"
                    .to_vec(),
            ),
        ],
        Some(("module.duplicate_part", 1)),
    ));
    // TST-18/20: core supplies the surviving program. The restored file
    // changes the assembled core and must participate in resolution.
    cases.push((
        vec![(
            "collision.hgl".into(),
            b"# expect-error(module, \"module.duplicate_unnamed\")\nmodule core\nstruct Added {}\n"
                .to_vec(),
        )],
        Some(("module.duplicate_unnamed", 0)),
    ));
    eprintln!("comparing {} programs", cases.len());
    // Respect the test runner's configured parallelism. Each worker owns
    // its red trees, diagnostics and program, sharing only the bundled base.
    let jobs = std::env::var("RUST_TEST_THREADS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(2usize)
        .clamp(1, cases.len());
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..jobs {
            let cases = &cases;
            let next = &next;
            thread::Builder::new()
                .stack_size(hgl_analyser::stack_size(Limits::DEFAULT))
                .spawn_scoped(scope, move || {
                    // The counter only assigns distinct indices into immutable cases.
                    while let Some((files, rejection)) =
                        cases.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        compare(files, *rejection);
                    }
                })
                .unwrap();
        }
    });
}

fn compare(files: &[(String, Vec<u8>)], rejection: Option<(&str, usize)>) {
    let name = files[0].0.as_str();
    let input = ProgramSources {
        files: files.to_vec(),
        trees: Default::default(),
    };
    let fresh = parse_sources_with_core(&input, Limits::DEFAULT, None, true, || None).unwrap();
    let shared = parse_sources_with_core(&input, Limits::DEFAULT, None, true, || {
        assert_ne!(fresh.supplied, 0, "{name}: accessed base for custom core");
        let base = CoreBase::shared().expect("silent bundled core");
        assert!(Arc::ptr_eq(&base, &CoreBase::shared().unwrap()));
        Some(base)
    })
    .unwrap();
    assert_eq!(fresh.supplied, shared.supplied, "{name}");
    assert_eq!(fresh.files.len(), shared.files.len(), "{name}");
    assert!(fresh.files.iter().all(|f| !f.shares_core()));
    for (index, file) in shared.files.iter().enumerate() {
        assert_eq!(file.shares_core(), index >= files.len(), "{name}");
        assert_eq!(file.file, fresh.files[index].file, "{name}");
        assert_eq!(
            file.file.supplied_index(),
            index.checked_sub(files.len()),
            "{name}"
        );
    }
    if name == "<core>/core/core.hgl" {
        assert_eq!(shared.supplied, 0);
    }
    assert_eq!(fresh.diagnostics, shared.diagnostics, "{name}");
    assert_eq!(
        fresh.example_diagnostics, shared.example_diagnostics,
        "{name}"
    );
    same(
        name,
        "body store",
        dump_body_tree(&fresh.files, false),
        dump_body_tree(&shared.files, false),
    );
    // UNIT-1, UNIT-11: the driver appends core in supplied ID order.
    // Move that suffix first as analysis does, so s0 has header 0 and
    // the shared dump can reuse the bundled owners at their fixed IDs.
    let analysis_dump = |parsed: &Parsed| {
        let mut inputs = parsed.files.clone();
        inputs.rotate_right(parsed.supplied);
        dump_body_tree(&inputs, false)
    };
    same(
        name,
        "body store in analysis order",
        analysis_dump(&fresh),
        analysis_dump(&shared),
    );
    if name.starts_with("hgl_program/src/body/goldens/") {
        let golden = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("..")
            .join(name)
            .with_extension("txt");
        let expected = std::fs::read_to_string(golden).unwrap();
        for parsed in [&fresh, &shared] {
            same(
                name,
                "body golden",
                expected.clone(),
                dump_body_tree(&parsed.files[..1], true),
            );
        }
    }
    let mut left = fresh.diagnostics.clone();
    let mut right = shared.diagnostics.clone();
    let (a, calls) = analyse_with_selections(&fresh.files, &KEPT, &mut left);
    let (b, other) = analyse_with_selections(&shared.files, &KEPT, &mut right);
    assert_eq!(calls, other, "{name}");
    assert_eq!(left, right, "{name}");
    outputs(name, &a, &b, &left);
    let sample = SAMPLE.iter().find(|(s, _)| s.as_bytes() == files[0].1);
    if let Some((_, expected)) = sample {
        assert_eq!(left.has_errors(), expected.is_some(), "{left:?}");
        if let Some(code) = expected {
            assert!(
                left.as_slice().iter().any(|d| d.code.as_str() == *code),
                "{left:?}"
            );
        }
    }
    // Plain analysis does not omit and restore owners. Exercise both
    // declaration and whole-file restoration through the runner.
    let rejection = rejection.or_else(|| {
        sample
            .filter(|(text, _)| text.contains("expect-error"))
            .and_then(|(_, code)| code.map(|code| (code, 0)))
    });
    if let Some((code, owner)) = rejection {
        rejection_cases(name, &fresh, &shared, code, owner);
    }
    // TST-1, SDOC-6: production checks the source without runnable examples.
    let production = |use_base| {
        let parsed = parse_sources_with_core(&input, Limits::DEFAULT, None, false, || {
            if use_base { CoreBase::shared() } else { None }
        })
        .unwrap();
        let mut reports = parsed.diagnostics;
        let program = analyse_production(&parsed.files, &KEPT, &mut reports);
        (program, reports)
    };
    let (a, left) = production(false);
    let (b, right) = production(true);
    assert_eq!(left, right, "{name}");
    outputs(name, &a, &b, &left);
}

/// TST-13, TST-18: check which owner is restored and rejected.
fn rejection_cases(name: &str, fresh: &Parsed, shared: &Parsed, code: &str, owner: usize) {
    let check = |parsed: &Parsed| {
        hgl_driver::checked::check(
            &parsed.sources,
            &parsed.files,
            &KEPT,
            &parsed.diagnostics,
            &parsed.example_diagnostics,
            hgl_runner::Analysis::Tests,
        )
    };
    let a = check(fresh);
    let b = check(shared);
    assert_eq!(
        (a.passed, a.failed, a.expected.len()),
        (1, 0, 1),
        "{:?}",
        a.diagnostics
    );
    let diagnostic = &a.expected[0].diagnostic;
    assert_eq!(diagnostic.code.as_str(), code, "{name}");
    assert_eq!(diagnostic.primary.file, fresh.files[owner].file, "{name}");
    assert_eq!((a.passed, a.failed), (b.passed, b.failed), "{name}");
    assert_eq!(a.expected.len(), b.expected.len(), "{name}");
    for (x, y) in a.expected.iter().zip(&b.expected) {
        assert_eq!(x.case, y.case, "{name}");
        assert_eq!(x.diagnostic, y.diagnostic, "{name}");
    }
    assert_eq!(a.diagnostics, b.diagnostics, "{name}");
    outputs(name, &a.program, &b.program, &a.diagnostics);
}

/// Compare the same deterministic representations as dump-typed-bodies
/// and dump-lowered. Errors stop lowering on both paths.
fn outputs(name: &str, a: &Program, b: &Program, reports: &Diagnostics) {
    // UNIT-10, GEN-4, GEN-14: compare both published names and keyed
    // lookups. A module sorting before core shifts all its self references.
    assert_eq!(a.core(), b.core(), "{name}");
    if let Some(index) = a.core() {
        let left = &a.modules[index];
        let right = &b.modules[index];
        assert_eq!(left.scope, right.scope, "{name}");
        assert_eq!(left.uses, right.uses, "{name}");
        assert_eq!(left.bindings, right.bindings, "{name}");
        assert_eq!(left.decisions, right.decisions, "{name}");
        assert_eq!(left.decided, right.decided, "{name}");
        assert_eq!(left.phases, right.phases, "{name}");
        assert_eq!(left.sources, right.sources, "{name}");
        assert!(
            left.declarations
                .iter()
                .map(|d| d.kind)
                .eq(right.declarations.iter().map(|d| d.kind)),
            "{name}"
        );
    }
    same(name, "typed", dump_typed_bodies(a), dump_typed_bodies(b));
    if reports.has_errors() {
        return;
    }
    let lower = |program: &Program| {
        let mut ds = Diagnostics::new();
        // Same FN-17 and CTRL-5 limits as hgl_lower's golden tests.
        let limits = CallableLimits {
            size: 128,
            total: usize::MAX,
            depth: 16,
            growth: 16,
        };
        let lowered = hgl_lower::lower(program, limits, 128, &mut ds);
        let mut text = hgl_lower::print::lowered(&lowered);
        text.push_str(&hgl_lower::print::graphs(&lowered, None));
        text.push_str(&hgl_lower::print::nodes(&lowered, None));
        text.push_str(&hgl_lower::print::functions(&lowered, None));
        (ds, text)
    };
    let (left, first) = lower(a);
    let (right, second) = lower(b);
    assert_eq!(left, right, "{name}");
    same(name, "lowered", first, second);
}

/// A difference should name its input without dumping megabytes of core.
fn same(name: &str, stage: &str, left: String, right: String) {
    if left != right {
        let offset = left
            .bytes()
            .zip(right.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        panic!("{name}: {stage} differs at byte {offset}");
    }
}

/// Collect pinned files and fences, preserving companion modules,
/// conformance parts and application roots. Always include compiler goldens
/// and lowering fixtures, which exercise the dumps directly.
fn corpus(cases: &mut Vec<Files>) {
    // UNIT-10: even programs without candidates or derived structs read
    // the shared scope. Include them in the nightly comparison.
    let samples = common::spec_hgl();
    let modules = common::example_modules();
    let applications = samples
        .iter()
        .filter(|s| s.origin.contains(".md:") && s.text.trim_start().starts_with("application "))
        .map(|s| common::Sample {
            origin: s.origin.clone(),
            text: s.text.clone(),
        })
        .collect::<Vec<_>>();
    for (_, files) in common::groups::programs(&modules, &applications) {
        cases.push(
            files
                .into_iter()
                .map(|(name, text)| (name.into(), text.as_bytes().to_vec()))
                .collect(),
        );
    }
    let mut directories = BTreeMap::<String, Files>::new();
    for sample in samples.into_iter().chain(common::workspace_examples()) {
        let name = sample.origin;
        let text = sample.text;
        if name.contains(".md:") {
            if text.trim_start().starts_with("module ") {
                continue;
            }
            // SDOC-9: declarations and statements are fragments. Give them
            // an enclosing module or function when that parses cleanly.
            let mut source = text.clone();
            if !text.trim_start().starts_with("application ") {
                for wrapped in [
                    format!("module sample\n{text}"),
                    format!("module sample\nfn sample() {{\n{text}}}\n"),
                ] {
                    if common::clean_file(&name, &wrapped).is_some() {
                        source = wrapped;
                        break;
                    }
                }
            }
            cases.push(vec![(name, source.into_bytes())]);
        } else {
            let dir = name.rsplit_once('/').map_or("", |(dir, _)| dir);
            let key = if name.starts_with("hgl_core/hgl/") {
                "hgl_core/hgl"
            } else {
                dir
            };
            directories
                .entry(key.to_owned())
                .or_default()
                .push((name, text.into_bytes()));
        }
    }
    cases.extend(directories.into_values());

    let crates = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .parent()
        .unwrap();
    for root in [
        "hgl_program/src/body/goldens",
        "hgl_lower/src/tests/fixtures",
    ] {
        for entry in walkdir::WalkDir::new(crates.join(root)).sort_by_file_name() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "hgl") {
                let name = path
                    .strip_prefix(crates)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                let mut group = vec![(name, std::fs::read(path).unwrap())];
                if path.ends_with("services/market.hgl") {
                    group.push((
                        "live.hgl".into(),
                        std::fs::read(path.with_file_name("live.hgl")).unwrap(),
                    ));
                }
                cases.push(group);
            }
        }
    }
}
