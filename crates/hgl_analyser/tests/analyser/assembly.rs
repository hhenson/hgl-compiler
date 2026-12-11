//! Assembly (UNIT-1, UNIT-14): each file's source text and line table
//! reach the program, from the caller's source or, without one, from the
//! parsed tree's text (`ParsedFile::source`).

use hgl_diagnostics::{Diagnostics, Location};
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, Limits, parse};
use hgl_source::SourceMap;

use hgl_analyser::{ParsedFile, analyse};

fn parse_one(sources: &mut SourceMap, name: &str, text: &str, attach: bool) -> ParsedFile {
    let file = sources.add(name, text).unwrap();
    let mut diagnostics = Diagnostics::new();
    let tokens = lex(sources, file, &mut diagnostics);
    literal::validate_literals(sources, file, &tokens, &mut diagnostics);
    let tree = parse(
        sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::default(),
        &mut diagnostics,
    );
    let parsed = ParsedFile::new(file, tree.syntax());
    if attach {
        parsed.with_source(sources.file(file).clone())
    } else {
        parsed
    }
}

#[test]
fn program_exposes_attached_source_lines_and_text() {
    // LEX-15, UNIT-14: mixed line breaks and declaration-free application files
    // resolve lines and slices through `hgl_source`.
    let mut sources = SourceMap::new();
    let lib_text =
        "module demo\r\n\rconst fn one() -> i64 => 1\ntest ok {\n    assert one() == 1\n}\n";
    let app_text = "application demo.app\n\nuse demo::{one}\n\neval one()\n";
    let parsed = [
        parse_one(&mut sources, "demo.hgl", lib_text, true),
        parse_one(&mut sources, "app.hgl", app_text, true),
    ];
    let mut diagnostics = Diagnostics::new();
    let program = analyse(&parsed, &mut diagnostics);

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
    let parsed = [parse_one(&mut sources, "bom.hgl", text, false)];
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
