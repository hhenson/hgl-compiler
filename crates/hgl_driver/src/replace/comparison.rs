//! Compare RUN-6 sites with the driver's own parsed input on every
//! replacement fixture, including applications without an injection.

use hgl_analyser::written::{ConfigEntry, RunConfig, WrittenView};
use hgl_parser::HasSpan;

use super::*;

/// Check absence too, including an application with no store statements.
pub(super) fn check(program: &Program, path: &str, files: &[ParsedFile]) {
    let module = program.module(path).unwrap();
    let syntax: Vec<_> = module
        .files
        .iter()
        .flat_map(|part| {
            files
                .iter()
                .find(|file| file.file == part.file)
                .unwrap()
                .root
                .children()
        })
        .filter(|node| node.kind() == SyntaxKind::StoreStmt)
        .map(|node| injection(&node))
        .collect();
    let stored: Vec<_> = module
        .store
        .iter()
        .map(|s| s.written(program).run_config)
        .collect();
    assert_eq!(stored, syntax);
}

fn injection(statement: &SyntaxNode) -> Option<RunConfig> {
    let inject = statement
        .children()
        .find(|node| node.kind() == SyntaxKind::InjectDecl)?;
    let mut children = inject
        .children_with_tokens()
        .filter(|item| !item.kind().is_trivia());
    let name = children
        .find(|item| {
            item.as_token().is_some_and(|token| {
                token.kind() == SyntaxKind::Ident && token.text() == RUN_CONFIG
            })
        })?
        .into_token()?;
    let braces = children
        .next()
        .and_then(|item| item.into_node())
        .filter(|node| node.kind() == SyntaxKind::OperatorConfig);
    let entries = braces
        .iter()
        .flat_map(SyntaxNode::children)
        .filter(|entry| entry.kind() == SyntaxKind::ConfigArg)
        .filter_map(|entry| {
            let label = entry
                .children_with_tokens()
                .filter_map(|item| item.into_token())
                .find(|token| !token.kind().is_trivia())?;
            Some(ConfigEntry {
                label: label.span(),
                value: entry.children().next()?.span(),
            })
        })
        .collect();
    Some(RunConfig {
        name_end: name.span().end,
        braces: braces.map(|node| node.span()),
        entries,
    })
}

/// RUN-6, ERR-9: keep the whole grouped value through recovery. A
/// missing expression after the colon contributes no replacement span.
#[test]
fn recovered_configuration_values() {
    for value in ["(2s junk)", "((2s junk))", ""] {
        let mut sources = SourceMap::new();
        let source =
            format!("application demo.app\ninject run_config{{length: {value}}}\neval once()\n");
        let file = sources.add("app.hgl", source).unwrap();
        let mut diagnostics = Diagnostics::new();
        let tokens = hgl_lexer::lex(&sources, file, &mut diagnostics);
        let tree = hgl_parser::parse(
            &sources,
            file,
            &tokens,
            Entry::SourceFile,
            Limits::DEFAULT,
            &mut diagnostics,
        );
        assert!(diagnostics.has_errors());
        let files = [ParsedFile::new(file, &tree)];
        let program = hgl_analyser::analyse(&files, &mut diagnostics);
        check(&program, "demo.app", &files);
        let statement = &program.module("demo.app").unwrap().store[0];
        let config = statement.written(&program).run_config.unwrap();
        if value.is_empty() {
            assert!(config.entries.is_empty());
        } else {
            assert_eq!(config.entries.len(), 1);
            let entry = &config.entries[0];
            assert_eq!(sources.file(file).slice(entry.label), "length");
            assert_eq!(sources.file(file).slice(entry.value), value);
        }
    }
}
