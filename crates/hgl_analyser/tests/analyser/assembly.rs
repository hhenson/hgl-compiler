//! Assembly (UNIT-1, UNIT-14): each file's source text and line table
//! reach the program, from the caller's source or, without one, from the
//! parsed tree's text (`ParsedFile::source`).

use crate::common::parse_file;
use hgl_analyser::analyse;
use hgl_diagnostics::{Diagnostics, Location};
use hgl_source::SourceMap;

#[test]
fn program_exposes_attached_source_lines_and_text() {
    // LEX-15, UNIT-14: mixed line breaks and declaration-free application files
    // resolve lines and slices through `hgl_source`.
    let mut sources = SourceMap::new();
    let lib_text =
        "module demo\r\n\rconst fn one() -> i64 => 1\ntest ok {\n    assert one() == 1\n}\n";
    let app_text = "application demo.app\n\nuse demo::{one}\n\neval one()\n";
    let parsed = [
        ("demo.hgl", lib_text),
        ("app.hgl", app_text),
        ("part.hgl", "module demo part extra\n"),
    ]
    .map(|(name, text)| {
        let input = parse_file(&mut sources, name, text, &mut Diagnostics::new());
        let source = sources.file(input.file).clone();
        input.with_source(source)
    });
    let mut diagnostics = Diagnostics::new();
    let program = analyse(&parsed, &mut diagnostics);

    // UNIT-1, UNIT-14: the header names the file, independently of the source path.
    assert_eq!(program.file_name(parsed[0].file).as_deref(), Some("demo"));
    assert_eq!(
        program.file_name(parsed[1].file).as_deref(),
        Some("demo.app")
    );
    assert_eq!(
        program.file_name(parsed[2].file).as_deref(),
        Some("demo#extra")
    );
    let outside = sources.add("outside.hgl", "").unwrap();
    assert_eq!(program.file_name(outside), None);

    let demo = program.module("demo").expect("demo module");
    let decl = &demo.declarations[0];
    let test = &demo.tests[0];
    let lib_file = parsed[0].file;
    assert_eq!(program.source(lib_file).unwrap().name(), "demo.hgl");
    assert_eq!(program.source_text(lib_file), Some(lib_text));
    assert_eq!(program.line_of(decl.at), Some(3));
    assert_eq!(
        program.slice(Location::new(lib_file, decl.span())),
        Some("const fn one() -> i64 => 1")
    );
    assert_eq!(program.line_of(test.at), Some(4));
    assert_eq!(
        program.slice(Location::new(lib_file, test.span())),
        Some("test ok {\n    assert one() == 1\n}")
    );

    let app = program.module("demo.app").expect("demo.app application");
    let run = app.run.as_ref().expect("run statement");
    assert!(app.declarations.is_empty());
    assert_eq!(program.line_of(run.at), Some(5));
    assert_eq!(
        program.slice(Location::new(parsed[1].file, run.span())),
        Some("eval one()")
    );
}

#[test]
fn program_indexes_lines_without_attached_source() {
    // LEX-15, LEX-16: callers that pass `ParsedFile::new` without `with_source`
    // still get `hgl_source` line tables matching the parsed offsets.
    let mut sources = SourceMap::new();
    let text = "\u{feff}module demo\r\nconst fn two() -> i64 => 2\rconst fn three() -> i64 => 3\n";
    let parsed = [parse_file(
        &mut sources,
        "bom.hgl",
        text,
        &mut Diagnostics::new(),
    )];
    let mut diagnostics = Diagnostics::new();
    let program = analyse(&parsed, &mut diagnostics);

    let demo = program.module("demo").expect("demo module");
    assert_eq!(program.line_of(demo.declarations[0].at), Some(2));
    assert_eq!(program.line_of(demo.declarations[1].at), Some(3));
    assert_eq!(
        program.source_text(parsed[0].file),
        Some(sources.file(parsed[0].file).text())
    );
}
