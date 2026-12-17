//! V1 of #1653. Compare the published store views with the syntax
//! accessors and SDOC-4 signature reader before switching consumers.

use std::path::Path;

use hgl_analyser::{CORE_FILES, ParsedFile, analyse, written};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::lex;
use hgl_parser::documentation::{attached, parse_examples};
use hgl_parser::{Entry, Limits, SyntaxKind as K, parse};
use hgl_source::{FileId, SourceMap};

use super::*;

#[derive(Default, Debug)]
struct Counts {
    files: usize,
    declarations: usize,
    members: usize,
    parameters: usize,
    tests: usize,
    examples: usize,
    codes: usize,
}

fn comment_span(node: &SyntaxNode) -> Option<Span> {
    attached(node).map(|token| token.span())
}

fn default_span(node: &SyntaxNode) -> Option<Span> {
    node.children_with_tokens()
        .skip_while(|item| item.kind() != K::Eq)
        .find_map(|item| item.into_node())
        .map(|value| value.span())
}

// SDOC-4: compare every byte of the retained signature and the positions,
// lookup spellings and displayed text of all possible links.
fn check_item(node: &SyntaxNode, binding: Span, item: &written::Item) {
    assert_eq!(item.comment, comment_span(node));
    assert_eq!(item.initializer, default_span(node));
    let original = node.text().to_string();
    let slice = |span: Span| {
        let base = node.span().start;
        &original[(span.start - base) as usize..(span.end - base) as usize]
    };
    let mut expected = String::new();
    let mut references = Vec::new();
    for part in signature::read(node, binding) {
        match part {
            SignaturePart::Text(text) => expected.push_str(&text),
            SignaturePart::Reference { name, text } => {
                references.push((expected.len(), name, text.clone()));
                expected.push_str(&text);
            }
        }
    }
    assert_eq!(
        line_endings(slice(item.header).trim()),
        expected,
        "{original}"
    );
    // Include the plain names too. Qualified names retain each identifier.
    let identifiers: Vec<_> = node
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .filter(|token| token.kind() == K::Ident && token.span().start < item.header.end)
        .map(|token| token.span())
        .collect();
    let stored: Vec<_> = item
        .names
        .iter()
        .flat_map(|name| name.parts.iter().step_by(2).copied())
        .collect();
    assert_eq!(stored, identifiers, "{original}");
    let mut actual = Vec::new();
    for name in &item.names {
        assert!(item.header.start <= name.span.start && name.span.end <= item.header.end);
        assert_eq!(name.span.start, name.parts.first().unwrap().start);
        assert_eq!(name.span.end, name.parts.last().unwrap().end);
        if name.class == written::NameClass::Reference {
            let prefix = slice(Span::new(item.header.start, name.span.start));
            actual.push((
                line_endings(prefix.trim_start()).len(),
                name.parts.iter().copied().map(slice).collect::<String>(),
                line_endings(slice(name.span)),
            ));
        }
    }
    assert_eq!(actual, references, "{original}");
}

fn check_declaration(decl: &Declaration, view: written::Declaration, counts: &mut Counts) {
    let node = decl.syntax_node();
    check_item(node, decl.at.span, &view.item);
    let span = |kind| child(node, kind).map(|child| child.span());
    assert_eq!(view.result, span(K::ReturnType));
    assert_eq!(view.requires, span(K::RequiresClause));
    assert_eq!(
        view.properties,
        children(node, K::OperatorProperties)
            .map(|p| p.span())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        view.abstract_struct,
        node.children_with_tokens()
            .any(|part| part.kind() == K::KwAbstract)
    );
    for (list, kind, parameters) in [
        (K::GenericParams, K::GenericParam, view.generics),
        (K::ConfigParamList, K::Param, view.configuration),
        (K::ParamList, K::Param, view.parameters),
    ] {
        let nodes = child(node, list).map_or_else(Vec::new, |list| children(&list, kind).collect());
        assert_eq!(nodes.len(), parameters.len());
        for (param, written) in nodes.iter().zip(parameters) {
            let name = param
                .children_with_tokens()
                .filter_map(|token| token.into_token())
                .take_while(|token| !matches!(token.kind(), K::Colon | K::Eq))
                .filter(|token| token.kind() == K::Ident)
                .last()
                .unwrap();
            assert_eq!(written.at, Location::new(decl.at.file, name.span()));
            assert_eq!(written.span, param.span());
            assert_eq!(written.default, default_span(param));
            counts.parameters += 1;
        }
    }
    let mut members = node.children().filter(|m| {
        matches!(
            m.kind(),
            K::StructMember | K::EnumMember | K::NativeProperty
        )
    });
    for member in view.members {
        let node = members.next().unwrap();
        let name = node
            .children_with_tokens()
            .find(|t| !t.kind().is_trivia())
            .unwrap()
            .into_token()
            .unwrap();
        assert_eq!(member.at, Location::new(decl.at.file, name.span()));
        assert_eq!(member.span, node.span());
        check_item(&node, name.span(), &member.item);
        counts.members += 1;
    }
    assert!(members.next().is_none());
    counts.declarations += 1;
}

fn check_file(file: &ModuleFile, view: written::ModuleFile, counts: &mut Counts) {
    let root = file.syntax_node();
    assert_eq!(view.path, module_file(file).0);
    let line = child(root, K::ModuleDecl).or_else(|| child(root, K::ApplicationDecl));
    assert_eq!(view.comment, line.as_ref().and_then(comment_span));
    // SDOC-1, ERR-16: a code comment belongs to the literal in this part.
    let mut codes = view.error_codes.into_iter();
    for block in children(root, K::ErrorCodesDecl) {
        for entry in children(&block, K::ErrorCode) {
            let code = codes.next().unwrap();
            let literal = entry
                .children_with_tokens()
                .filter_map(|t| t.into_token())
                .find(|t| t.kind() == K::Str)
                .unwrap();
            assert_eq!(code.at, Location::new(file.file, literal.span()));
            assert_eq!(code.comment, comment_span(&entry));
            counts.codes += 1;
        }
    }
    assert!(codes.next().is_none());
    counts.files += 1;
}

fn collect(root: &Path, sources: &mut SourceMap, files: &mut Vec<FileId>) {
    if root.is_dir() {
        for entry in std::fs::read_dir(root).unwrap() {
            collect(&entry.unwrap().path(), sources, files);
        }
    } else if root.extension().is_some_and(|ext| ext == "hgl") {
        files.push(
            sources
                .add(
                    root.to_str().unwrap(),
                    std::fs::read_to_string(root).unwrap(),
                )
                .unwrap(),
        );
    }
}

fn compare(label: &str, sources: &SourceMap, files: &[FileId], supplied: &[FileId]) {
    assert!(!files.is_empty());
    let mut diagnostics = Diagnostics::new();
    let parsed: Vec<_> = files
        .iter()
        .chain(supplied)
        .map(|&file| {
            let tokens = lex(sources, file, &mut diagnostics);
            let tree = parse(
                sources,
                file,
                &tokens,
                Entry::SourceFile,
                Limits::DEFAULT,
                &mut diagnostics,
            );
            let mut input = ParsedFile::new(file, &tree);
            input.compiler_supplied = supplied.contains(&file);
            if !input.compiler_supplied {
                input.examples = parse_examples(
                    sources,
                    file,
                    &input.root,
                    Limits::DEFAULT,
                    &mut diagnostics,
                );
            }
            input
        })
        .collect();
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let program = analyse(&parsed, &mut diagnostics);
    // TST-13: include mixed_currencies and its expected type mismatch.
    let errors: Vec<_> = diagnostics
        .as_slice()
        .iter()
        .filter(|d| d.severity == hgl_diagnostics::Severity::Error)
        .map(|d| d.code.as_str())
        .collect();
    let expected: &[&str] = if label == "examples" {
        &["type.mismatch"]
    } else {
        &[]
    };
    assert_eq!(errors, expected, "{label}: {diagnostics:?}");
    let mut counts = Counts::default();
    for module in &program.modules {
        if supplied.contains(&module.files[0].file) {
            continue;
        }
        for file in &module.files {
            check_file(file, file.written(&program), &mut counts);
        }
        for declaration in &module.declarations {
            check_declaration(declaration, declaration.written(&program), &mut counts);
        }
        for test in &module.tests {
            check_item(
                test.syntax_node(),
                test.at.span,
                &test.written(&program).item,
            );
            counts.tests += 1;
            counts.examples += usize::from(test.documentation_example);
        }
    }
    assert_eq!(counts.files, files.len());
    eprintln!("{label}: {counts:?}");
}

#[test]
fn written_interfaces_match_syntax() {
    let mut sources = SourceMap::new();
    let core: Vec<_> = CORE_FILES
        .into_iter()
        .map(|(name, text)| sources.add(name, text).unwrap())
        .collect();
    compare("Core", &sources, &core, &[]);
    let mut examples = Vec::new();
    collect(Path::new("../../examples"), &mut sources, &mut examples);
    compare("examples", &sources, &examples, &core);
    let mut other = Vec::new();
    for path in [
        "../hgl_cli/tests/fixtures/test_local_declarations.hgl",
        "../hgl_hgraph/tests/fixtures/demo.counterfoil.hgl",
    ] {
        collect(Path::new(path), &mut sources, &mut other);
    }
    compare("other doc fixtures", &sources, &other, &core);
    // Two independent fixture sets both declare guide.api and guide.types.
    for entry in std::fs::read_dir("../hgl_cli/tests/fixtures").unwrap() {
        let path = entry.unwrap().path();
        let label = path.file_name().unwrap().to_str().unwrap();
        if label.starts_with("doc") {
            let mut files = Vec::new();
            collect(&path, &mut sources, &mut files);
            compare(label, &sources, &files, &core);
        }
    }
    let codes = sources
        .add(
            "codes.hgl",
            "module orders\nerrors { /** A lot. */ \"order.lot\", \"order.price\" }\n",
        )
        .unwrap();
    compare("ERR-16", &sources, &[codes], &core);
}

/// SDOC-4: labels and implied members stay plain alongside a reference.
#[test]
fn header_name_classes() {
    use written::NameClass::{Binder, Label, Member, Reference};
    let source = "module m\nenum Side { buy, sell }\nstruct Order { side: Side }\nconst order: Order = Order(side: .buy)\n";
    let mut sources = SourceMap::new();
    let file = sources.add("m.hgl", source).unwrap();
    let mut diagnostics = Diagnostics::new();
    let tokens = lex(&sources, file, &mut diagnostics);
    let tree = parse(
        &sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::DEFAULT,
        &mut diagnostics,
    );
    let program = analyse(&[ParsedFile::new(file, &tree)], &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let declaration = &program.modules[0].declarations[2];
    let item = declaration.written(&program).item;
    check_item(declaration.syntax_node(), declaration.at.span, &item);
    let names: Vec<_> = item
        .names
        .iter()
        .map(|name| (&source[name.span.range()], name.class))
        .collect();
    assert_eq!(
        names,
        [
            ("const", Reference),
            ("order", Binder),
            ("Order", Reference),
            ("Order", Reference),
            ("side", Label),
            ("buy", Member),
        ]
    );
}
