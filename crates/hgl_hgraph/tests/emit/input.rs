//! The emit tests' front end and wiring checks for shared input fixtures.

use std::sync::{Arc, OnceLock};

use hgl_analyser::core_base::supply_core;
use hgl_analyser::{CORE_FILES, ParsedFile, Program, analyse};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, Limits, Parse, parse};
use hgl_source::{FileId, SourceMap};

use super::emit_with;

type Parsed = (SourceMap, Vec<ParsedFile>, Diagnostics);

/// Check explicit files with the unchanged bundled core (UNIT-11).
pub(super) fn read_bundled_program(files: &[(&str, &str)]) -> (SourceMap, Program, Diagnostics) {
    let (sources, parsed, mut diagnostics) = parse_files(files);
    let program = analyse(&parsed, &mut diagnostics);
    (sources, program, diagnostics)
}

/// Check the complete list as written, including any patched core.
pub(super) fn read_program<'a>(
    files: impl Iterator<Item = (&'a str, &'a str)>,
) -> (SourceMap, Program, Diagnostics) {
    let (sources, parsed, mut diagnostics) = parse_fresh_files(files);
    let program = analyse(&parsed, &mut diagnostics);
    (sources, program, diagnostics)
}

/// UNIT-1, UNIT-11: parse explicit files afresh in the supplied order,
/// then attach the shared bundled core at its supplied file IDs. If core
/// reports anything, it is read here, so the reports reach this caller.
pub(super) fn parse_files(files: &[(&str, &str)]) -> Parsed {
    let (mut sources, mut parsed, mut diagnostics) = parse_fresh_files(files.iter().copied());
    parsed.extend(supply_core(&mut sources, &mut diagnostics).unwrap());
    (sources, parsed, diagnostics)
}

/// Parse exactly the supplied files, including any patched core.
fn parse_fresh_files<'a>(files: impl Iterator<Item = (&'a str, &'a str)>) -> Parsed {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut parsed = Vec::new();
    for (name, text) in files {
        let file = sources.add(name, text).unwrap();
        parsed.push(parse_fresh_file(&sources, file, &mut diagnostics));
    }
    (sources, parsed, diagnostics)
}

fn parse_fresh_file(
    sources: &SourceMap,
    file: FileId,
    diagnostics: &mut Diagnostics,
) -> ParsedFile {
    let source = sources.file(file);
    let tree = parse_file(sources, file, diagnostics);
    let mut parsed = ParsedFile::new(file, &tree).with_source(source.clone());
    parsed.compiler_supplied = source.name().starts_with("<core>/");
    parsed
}

fn parse_file(sources: &SourceMap, file: FileId, diagnostics: &mut Diagnostics) -> Parse {
    let tokens = lex(sources, file, diagnostics);
    literal::validate_literals(sources, file, &tokens, diagnostics);
    parse(
        sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::default(),
        diagnostics,
    )
}

/// UNIT-1, UNIT-11: sharing the bundled input preserves each call's IDs,
/// reports and file order. Custom core still goes through the fresh path.
#[test]
fn bundled_core_reuses_inputs_across_calls() {
    let (_, first, rejected) = parse_files(&[("m.hgl", "module \n")]);
    let explicit = [("a.hgl", "module a\n"), ("m.hgl", "module m\n")];
    let (sources, second, diagnostics) = parse_files(&explicit);
    let (fresh_sources, fresh, fresh_diagnostics) =
        parse_fresh_files(explicit.into_iter().chain(CORE_FILES));
    assert!(rejected.has_errors());
    assert!(diagnostics.is_empty());
    assert_eq!(diagnostics, fresh_diagnostics);
    assert_eq!(second.len(), fresh.len());

    for (index, (shared, original)) in second.iter().zip(&fresh).enumerate() {
        let source = sources.file(shared.file);
        let fresh_source = fresh_sources.file(original.file);
        assert_eq!(
            (source.name(), source.text()),
            (fresh_source.name(), fresh_source.text())
        );
        assert_eq!(shared.compiler_supplied, original.compiler_supplied);
        assert!(shared.omit.is_empty());
        assert!(!original.shares_core());
        if index < explicit.len() {
            assert_eq!(shared.file, original.file);
            assert!(!shared.shares_core());
            continue;
        }
        // The first call has one fewer explicit file. Core keeps its IDs.
        let prior = &first[index - 1];
        let position = index - explicit.len();
        assert_eq!(shared.file.supplied_index(), Some(position));
        assert_eq!(prior.file, shared.file);
        assert!(prior.shares_core() && shared.shares_core());
        assert!(Arc::ptr_eq(
            prior.source.as_ref().unwrap(),
            shared.source.as_ref().unwrap()
        ));
        assert!(std::ptr::eq(prior.root.green(), shared.root.green()));
    }

    let custom = "module core part replacement\nexport struct Custom {}\n";
    let (sources, files, diagnostics) = parse_fresh_files([(CORE_FILES[0].0, custom)].into_iter());
    assert!(diagnostics.is_empty());
    assert_eq!(sources.file(files[0].file).text(), custom);
    assert!(files[0].compiler_supplied);
    assert!(!files[0].shares_core());
}

/// Emit a fixture and take its generated module for the wiring checks.
fn emit_fixture(name: &str, source: &str, module: &str) -> String {
    let emitted = emit_with(&[(name, source)], &hgl_hgraph::runtime::provides);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    emitted
        .output
        .files
        .into_iter()
        .find(|file| file.path == module)
        .expect("the module is written")
        .text
}

// Both wiring tests share one emission, including when run in parallel.
fn ordered_bindings() -> &'static str {
    static CODE: OnceLock<String> = OnceLock::new();
    CODE.get_or_init(|| {
        emit_fixture(
            "demo.ordered_bindings.hgl",
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/selection/demo.ordered_bindings.hgl"
            ),
            "modules/mod-demo-ordered_bindings.cpp",
        )
    })
}

fn graph_calls() -> &'static str {
    static CODE: OnceLock<String> = OnceLock::new();
    CODE.get_or_init(|| {
        emit_fixture(
            "demo.graph_calls.hgl",
            include_str!("../../../hgl_cli/tests/fixtures/demo.graph_calls.hgl"),
            "modules/mod-demo-graph_calls.cpp",
        )
    })
}

/// EXPR-2, CTRL-4, CTRL-14: a wiring-time argument can supply a later
/// call's capture. A later assignment cannot supply an earlier capture.
#[test]
fn graph_arguments_capture_only_prior_bindings() {
    let code = ordered_bindings();
    let (ordered, inverse) = code.split_once("namespace n_::inverse_hgl\n").unwrap();
    let (inverse, _) = inverse
        .split_once("namespace n_::left_rebinds_hgl\n")
        .unwrap();
    assert!(ordered.contains("::wire_(wiring_, flag_hgl, other_hgl, current_hgl)"));
    assert!(ordered.contains("inputs_{other_hgl.erased(), current_hgl.erased()}"));
    assert_eq!(
        inverse
            .matches("::wire_(wiring_, flag_hgl, first_hgl, other_hgl)")
            .count(),
        2
    );
    assert!(!inverse.contains("current_hgl.erased()"));
}

/// EXPR-2, CTRL-14: a nullable comparison holds its left port before the
/// right operand reads or rebinds the same `var`.
#[test]
fn comparison_operands_bind_in_written_order() {
    let code = ordered_bindings();
    let (_, rebinds) = code.split_once("namespace n_::left_rebinds_hgl\n").unwrap();
    let (left, right) = rebinds
        .split_once("namespace n_::right_rebinds_hgl\n")
        .unwrap();
    let compare = "::hglrt::shared_node<::hglrt::CompareNullable<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>, true>>(wiring_, left_00_, ";
    assert!(left.contains("const auto left_00_ = [&]()"), "{left}");
    assert!(left.contains(&format!("{compare}current_hgl)")), "{left}");
    assert!(
        right.contains("const auto left_00_ = current_hgl;"),
        "{right}"
    );
    assert!(right.contains(&format!("{compare}[&]()")), "{right}");
}

/// FN-17, EXPR-2, ERR-7: a lift and a capture with a static callback
/// both take the named port of the written argument.
#[test]
fn static_callbacks_preserve_argument_holding() {
    let code = graph_calls();
    assert!(
        code.contains("const auto port_01_ = ::hglrt::shared_node<lifted_00_>(wiring_, n_hgl,")
    );
    assert!(code.contains("return ::hglrt::shared_node<lifted_02_>(wiring_, port_01_);"));
    assert!(
        code.contains("const auto port_02_ = ::hglrt::shared_node<lifted_01_>(wiring_, n_hgl,")
    );
    assert!(
        code.contains("const auto port_05_ = ::hglrt::capture<captured_04_>(wiring_, port_02_);")
    );
    assert!(code.contains("return ::hglrt::captured_value(port_05_);"));
    assert!(!code.contains("[&] { const auto argument_"));
}

/// GEN-2, ERR-12: the same read of two specialized producers has two
/// distinct consumer variants, even when both have the same schema.
#[test]
fn contextual_readers_keep_specialized_operands_distinct() {
    let code = graph_calls();
    for number in [0, 1] {
        let call = format!("::take_hgl_read_{number}_(wiring_,");
        assert_eq!(code.matches(&call).count(), 1, "{call}");
    }
}
