//! Real analysed programs for the tests of lowering, and what reads them.
//!
//! Two crates compile this folder: the test program `lower`, and the unit tests
//! in `src/tests/`, which need private items. It names lowering `hgl_lower` in
//! both, so it uses only what every crate may see.

use hgl_analyser::core_base::{read_core, supply_core};
use hgl_analyser::hir::{Body, Expr, Stmt};
use hgl_analyser::{
    CORE_FILES, Detail, Kept, Module, ParsedFile, Program, Signature, analyse_with,
};
use hgl_diagnostics::{Diagnostics, render};
use hgl_parser::{Entry, Limits, parse_file};
use hgl_source::SourceMap;

use hgl_lower::instances::CallableLimits;

/// Names for core's declarations in a golden.
pub(crate) mod names;
/// Programs with services, and what lowering reports of them.
pub(crate) mod services;

/// Analyse the fixtures with the pinned prelude, as the compiler does.
///
/// Every file's CRLF pairs are made `\n` first (a lone CR stays). Core's files
/// come from the `spec/hgl_core` submodule, which this repository's
/// `.gitattributes` does not reach, so a Windows checkout may hold them with
/// CRLF. LEX-15 counts a CRLF as one line break, so line numbers hold, but the
/// goldens keep byte offsets into those files and each CRLF would shift every
/// later offset by a byte (#2044). Only such a checkout reads core in each
/// case: the others share one parse of it, as the compiler does (UNIT-11).
pub(crate) fn program(files: &[(&str, &str)]) -> Program {
    analysed(files).1
}

/// [`program`], with its sources.
pub(crate) fn analysed(files: &[(&str, &str)]) -> (SourceMap, Program) {
    analysed_with(files, true)
}

/// Core resolved once for the programs of these tests (UNIT-11).
static KEPT: Kept = Kept::new();

/// [`analysed`], with core only where `core` says so.
pub(crate) fn analysed_with(files: &[(&str, &str)], core: bool) -> (SourceMap, Program) {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut parsed = Vec::new();
    for &(name, text) in files {
        let text = text.replace("\r\n", "\n");
        let file = sources.add(name, text).expect("a distinct fixture path");
        let tree = parse_file(
            &sources,
            file,
            Entry::SourceFile,
            Limits::default(),
            &mut diagnostics,
        );
        parsed.push(ParsedFile::new(file, &tree).with_source(sources.file(file).clone()));
    }
    let supplied = if !core {
        Ok(Vec::new())
    } else if CORE_FILES.iter().any(|(_, text)| text.contains("\r\n")) {
        let core = CORE_FILES.map(|(name, text)| (name, text.replace("\r\n", "\n")));
        let core = core.each_ref().map(|(name, text)| (*name, text.as_str()));
        read_core(&core, &mut sources, &mut diagnostics)
    } else {
        supply_core(&mut sources, &mut diagnostics)
    };
    parsed.extend(supplied.expect("core fits in the map"));
    let program = analyse_with(&parsed, &KEPT, &mut diagnostics);
    assert!(
        !diagnostics.has_errors(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    (sources, program)
}

/// The instances `program` asks for, as the analyser's
/// monomorphisation pass makes them under `limits` (GEN-2, FN-17), named
/// for a target. The pass reports nothing for a fixture that checks.
pub(crate) fn typed(program: &Program, limits: CallableLimits) -> hgl_lower::instances::Instances {
    let mut diagnostics = Diagnostics::new();
    let made = hgl_analyser::monomorphise(program, limits, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    hgl_lower::instances::Instances::of(program, made)
}

/// The passes a graph's returning loops may be written out as (CTRL-5).
pub(crate) const PASSES: usize = 128;

/// Limits that no small fixture reaches (GEN-2).
pub(crate) const LIMITS: CallableLimits = CallableLimits {
    size: 128,
    total: usize::MAX,
    depth: 16,
    growth: 16,
};

/// The declaration index in a fixture with one declaration of this name.
pub(crate) fn declaration(module: &Module, name: &str) -> usize {
    module
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .unwrap_or_else(|| panic!("fixture declaration {name}"))
}

/// Return the body of a named fixture function.
pub(crate) fn body<'p>(program: &'p Program, path: &str, name: &str) -> &'p Body {
    let module = program.module(path).expect("fixture module");
    module.bodies[declaration(module, name)]
        .as_ref()
        .expect("fixture function has a body")
}

/// Return the signature of a named fixture function.
pub(crate) fn signature<'p>(program: &'p Program, path: &str, name: &str) -> &'p Signature {
    let module = program.module(path).expect("fixture module");
    let Detail::Callable(signature) = &module.details[declaration(module, name)] else {
        panic!("{name} is a function");
    };
    signature
}

/// The instance called by a fixture's return expression (FN-17).
pub(crate) fn returned_instance<'a>(
    program: &Program,
    instances: &'a hgl_lower::instances::Instances,
    body: &Body,
) -> &'a hgl_lower::instances::Instance {
    let hgl_analyser::hir::ExprKind::Call {
        callee, arguments, ..
    } = &returned(body).kind
    else {
        panic!("expected a call")
    };
    instances.find_call(program, callee, arguments).unwrap()
}

/// The value of the fixture's final return statement.
pub(crate) fn returned(body: &Body) -> &Expr {
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = body.statements.last()
    else {
        panic!("fixture body returns a value");
    };
    value
}
