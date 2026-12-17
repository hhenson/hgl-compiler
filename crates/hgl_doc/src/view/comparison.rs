//! V1 of #1653. Compare the published store views with the syntax
//! accessors and SDOC-4 signature reader before switching consumers.

use std::path::Path;

use hgl_analyser::{CORE_FILES, ParsedFile, Program, analyse, written};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::lex;
use hgl_parser::ast::TestDecl;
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
    // LEX-17: the parser leaves the glued token in the annotation.
    if matches!(
        node.kind(),
        K::Param | K::GenericParam | K::StructMember | K::ConstantDecl
    ) {
        let mut children = node
            .children()
            .filter(|child| child.kind() != K::WarningAnnotation);
        if children
            .next()
            .and_then(|ty| ty.last_token())
            .is_some_and(|token| token.kind() == K::GtEq)
        {
            return children.next().map(|value| value.span());
        }
    }
    node.children_with_tokens()
        .skip_while(|item| item.kind() != K::Eq)
        .find_map(|item| item.into_node())
        .map(|value| value.span())
}

fn parameter_name(param: &SyntaxNode) -> Option<Span> {
    param
        .children_with_tokens()
        .filter_map(|token| token.into_token())
        .take_while(|token| !matches!(token.kind(), K::Colon | K::Eq))
        .filter(|token| token.kind() == K::Ident)
        .last()
        .map(|name| name.span())
}

// SDOC-9: a runnable example binds the name in its synthetic header.
// The location of the opening fence is reserved for diagnostics.
fn test_binding(test: &Test) -> Span {
    TestDecl::cast(test.syntax_node().clone())
        .unwrap()
        .name()
        .unwrap()
        .span()
}

// SDOC-4: compare every byte of the retained signature and the positions,
// lookup spellings and displayed text of all possible links.
fn check_item<'a>(
    node: &SyntaxNode,
    binding: Span,
    item: &written::Item,
    slice: impl Fn(Span) -> &'a str + Copy,
) {
    assert_eq!(item.comment, comment_span(node));
    assert_eq!(item.initializer, default_span(node));
    let original = node.text().to_string();
    assert_eq!(slice(node.span()), original);
    let offset =
        |start| line_endings(slice(Span::new(item.header.start, start)).trim_start()).len();
    // The syntax reader leaves unannotated generic binders for SDOC-8
    // link resolution to exclude. The store marks the binder site itself.
    let mut generic_binders = Vec::new();
    if let Some(list) = child(node, K::GenericParams) {
        for param in children(&list, K::GenericParam) {
            if let Some(name) = parameter_name(&param) {
                generic_binders.push(offset(name.start));
            }
        }
    }
    let mut expected = String::new();
    let mut references = Vec::new();
    for part in signature::read(node, binding) {
        match part {
            SignaturePart::Text(text) => expected.push_str(&text),
            SignaturePart::Reference { name, text } => {
                if !generic_binders.contains(&expected.len()) {
                    references.push((expected.len(), name, text.clone()));
                }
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
            actual.push((
                offset(name.span.start),
                name.parts.iter().copied().map(slice).collect::<String>(),
                line_endings(slice(name.span)),
            ));
        }
    }
    assert_eq!(actual, references, "{original}");
}

fn check_declaration(program: &Program, decl: &Declaration, counts: &mut Counts) {
    let view = decl.written(program);
    let slice = |span| decl.written_slice(program, span).unwrap();
    let node = decl.syntax_node();
    check_item(node, decl.at.span, &view.item, slice);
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
        // ERR-9: recovery may leave a modifier without an identifier.
        let nodes: Vec<_> = child(node, list)
            .iter()
            .flat_map(|list| children(list, kind))
            .filter_map(|param| Some((parameter_name(&param)?, param)))
            .collect();
        assert_eq!(nodes.len(), parameters.len());
        for ((name, param), written) in nodes.into_iter().zip(parameters) {
            assert_eq!(written.at, Location::new(decl.at.file, name));
            assert!(
                view.item
                    .names
                    .iter()
                    .any(|site| site.span == name && site.class == written::NameClass::Binder)
            );
            assert_eq!(written.span, param.span());
            assert_eq!(written.default, default_span(&param));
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
        check_item(&node, name.span(), &member.item, slice);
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
            check_declaration(&program, declaration, &mut counts);
        }
        for test in &module.tests {
            check_item(
                test.syntax_node(),
                test_binding(test),
                &test.written(&program).item,
                |span| test.written_slice(&program, span).unwrap(),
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

fn fixture(source: &str) -> (Program, Diagnostics) {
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
    let mut input = ParsedFile::new(file, &tree);
    input.examples = parse_examples(
        &sources,
        file,
        &input.root,
        Limits::DEFAULT,
        &mut diagnostics,
    );
    let program = analyse(&[input], &mut diagnostics);
    (program, diagnostics)
}

fn classes<'a>(
    program: &'a Program,
    declaration: &Declaration,
) -> Vec<(&'a str, written::NameClass)> {
    check_declaration(program, declaration, &mut Counts::default());
    declaration
        .written(program)
        .item
        .names
        .iter()
        .map(|name| {
            (
                declaration.written_slice(program, name.span).unwrap(),
                name.class,
            )
        })
        .collect()
}

/// SDOC-4: distinguish binders in all three lists from uses, labels and members.
#[test]
fn header_name_classes() {
    use written::NameClass::{Binder, Label, Member, Reference};
    let (program, diagnostics) = fixture(
        "module m\nenum Side { buy, sell }\nstruct Order { side: Side }\n\
         const order: Order = {\n\
             let buy: Side = .buy\n\
             let side = buy\n\
             Order(side: side)\n\
         }\n\
         fn id<T>{n: i64}(x: T) -> T => x\n\
         const sample: dict<i64, i64> = {\n\
             let key = 1\n\
             [key: 2]\n\
         }\n\
         struct Record { key: i64 }\n\
         const record: Record = {\n\
             let key = 1\n\
             {key: key}\n\
         }\n\
         const entries: dict<i64, i64> = {\n\
             let key = 1\n\
             {key: key}\n\
         }\n",
    );
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let declarations = &program.modules[0].declarations;
    assert_eq!(
        classes(&program, &declarations[2]),
        [
            ("const", Reference),
            ("order", Binder),
            ("Order", Reference),
            ("buy", Binder),
            ("Side", Reference),
            ("buy", Member),
            ("side", Binder),
            ("buy", Binder),
            ("Order", Reference),
            ("side", Label),
            ("side", Binder),
        ]
    );
    assert_eq!(
        classes(&program, &declarations[3]),
        [
            ("id", Binder),
            ("T", Binder),
            ("n", Binder),
            ("x", Binder),
            ("T", Reference),
            ("T", Reference)
        ]
    );
    // EXPR-9: a dictionary key is a value use even before a colon.
    assert_eq!(
        classes(&program, &declarations[4]),
        [
            ("const", Reference),
            ("sample", Binder),
            ("key", Binder),
            ("key", Binder),
        ]
    );
    // EXPR-9, TYPE-5: identical braces can introduce a field label or
    // a dictionary key expression. The value is local in both cases.
    for (index, key_class) in [(6, Label), (7, Binder)] {
        let keys: Vec<_> = classes(&program, &declarations[index])
            .into_iter()
            .filter_map(|(name, class)| (name == "key").then_some(class))
            .collect();
        assert_eq!(keys, [Binder, key_class, Binder]);
    }
}

/// EXPR-9, TYPE-5: only the outer pair names a field in this default.
/// The identical inner pair belongs to a dictionary.
#[test]
fn nested_keyed_default() {
    use written::NameClass::{Binder, Label};
    let (program, diagnostics) = fixture(
        "module m\nstruct Record { key: dict<i64, i64> }\n\
         const fn read(r: Record = {\n\
             let key = 1\n\
             {key: {key: key}}\n\
         }) -> Record => r\n",
    );
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let keys: Vec<_> = classes(&program, &program.modules[0].declarations[1])
        .into_iter()
        .filter_map(|(name, class)| (name == "key").then_some(class))
        .collect();
    assert_eq!(keys, [Binder, Label, Binder, Binder]);
}

/// FN-14, FN-17: an anonymous body in a default has its own typed
/// expressions. EXPR-9 and TYPE-5 still distinguish identical braces.
#[test]
fn keyed_callback_defaults() {
    use written::NameClass::{Binder, Label};
    for (ty, key_class) in [("Record", Label), ("dict<i64, i64>", Binder)] {
        let (program, diagnostics) = fixture(&format!(
            "module m\nstruct Record {{ key: i64 }}\n\
             const fn apply(f: const fn(i64) -> {ty}) -> {ty} => f(1)\n\
             const fn read(r: {ty} = apply(fn(key) => {{key: key}})) -> {ty} => r\n\
             const fn nested(r: {ty} = apply(fn(x) => apply(fn(key) => {{key: key}}))) -> {ty} => r\n\
             const fn direct(r: {ty} = (fn(key: i64) -> {ty} => {{key: key}})(1)) -> {ty} => r\n"
        ));
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let declarations = &program.modules[0].declarations;
        assert_eq!(declarations.len(), 5);
        for declaration in &declarations[2..] {
            let keys: Vec<_> = classes(&program, declaration)
                .into_iter()
                .filter_map(|(name, class)| (name == "key").then_some(class))
                .collect();
            assert_eq!(
                keys,
                [Binder, key_class, Binder],
                "{ty} {}",
                declaration.name
            );
        }
    }
}

/// GEN-14 shortens the FN-14 scope for resolution. SDOC-4 still reads
/// the original signature, where the second use of x is inside the arrow.
#[test]
fn written_scope_precedes_comparison_selection() {
    use hgl_analyser::{Binding, LocalKind};
    use written::NameClass::{Binder, Reference};
    let (program, diagnostics) = fixture(
        "module m\nconst b: i64 = 2\nconst x: i64 = 3\nconst d: i64 = 4\n\
         const fn apply(f:const fn(i64) -> bool, rhs:bool) -> bool => f(1) && rhs\n\
         const fn check(value:bool = apply(fn(x) => x<b,x>(d))) -> bool => value\n",
    );
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let module = &program.modules[0];
    assert_eq!(module.decisions[0].constructor, Some(false));
    let mut uses = module.uses.iter().filter(|usage| usage.name == "x");
    assert!(matches!(
        uses.next().unwrap().binding,
        Binding::Local {
            kind: LocalKind::Parameter,
            ..
        }
    ));
    assert_eq!(
        uses.next().unwrap().binding,
        Binding::Declarations {
            module: 0,
            declarations: vec![1]
        }
    );
    assert!(uses.next().is_none());
    let names = classes(&program, &module.declarations[4]);
    assert_eq!(
        &names[names.len() - 5..],
        [
            ("x", Binder),
            ("x", Binder),
            ("b", Reference),
            ("x", Binder),
            ("d", Reference)
        ]
    );
}

/// SDOC-9: the public spelling must quote the synthetic test header
/// even though the same offsets in the file contain Markdown.
#[test]
fn mapped_example_header() {
    let source = "/** Example.\n\nExamples:\n    ~~~hgl\n    assert true\n    ~~~\n*/\nmodule m\n";
    let (program, diagnostics) = fixture(source);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let test = &program.modules[0].tests[0];
    assert!(test.documentation_example);
    let item = test.written(&program).item;
    let slice = |span| test.written_slice(&program, span).unwrap();
    assert_eq!(
        test.at.span,
        Span::empty(source.find("~~~").unwrap() as u32)
    );
    let binding = test_binding(test);
    assert_eq!(item.names[0].class, written::NameClass::Binder);
    assert_eq!(item.names[0].span, binding);
    check_item(test.syntax_node(), binding, &item, slice);
    assert_eq!(slice(item.header).trim(), "test x");
    let name = item.names[0].span;
    assert_eq!(slice(name), "x");
    assert_ne!(program.slice(Location::new(test.at.file, name)), Some("x"));
}

/// ERR-9: a bare passing modifier has no parameter to document.
#[test]
fn recovered_modifiers_are_not_parameters() {
    let (program, diagnostics) = fixture("module m\nconst fn f{ref}(var, x: i64) -> i64 => x\n");
    assert!(diagnostics.has_errors());
    let decl = &program.modules[0].declarations[0];
    check_declaration(&program, decl, &mut Counts::default());
    let view = decl.written(&program);
    assert!(view.configuration.is_empty());
    assert_eq!(view.parameters.len(), 1);
    assert_eq!(program.slice(view.parameters[0].at), Some("x"));
}

/// LEX-17: recovery splits the closing angle and the assignment.
#[test]
fn recovered_parameter_default() {
    let (program, diagnostics) = fixture("module m\nfn f(xs: list<i64>=[]) -> i64 => 1\n");
    assert!(
        diagnostics
            .as_slice()
            .iter()
            .any(|d| d.rule == Some("LEX-17"))
    );
    let decl = &program.modules[0].declarations[0];
    check_declaration(&program, decl, &mut Counts::default());
    let default = decl.written(&program).parameters[0].default.unwrap();
    assert_eq!(decl.written_slice(&program, default), Some("[]"));
}

/// SDOC-4, GEN-18, ERR-9: the grouped law defaults from #1527 retain
/// the whole source group, even when lowering recovers inside it.
#[test]
fn grouped_recovered_law_default() {
    for default in ["(associative(f) junk)", "((associative(f) junk))"] {
        let (program, diagnostics) = fixture(&format!(
            "module m\nconst fn bad<const law: i64 = {default}>(f: const fn(i64, i64) -> i64) -> i64 => law\n"
        ));
        let decl = &program.modules[0].declarations[0];
        check_declaration(&program, decl, &mut Counts::default());
        let span = decl.written(&program).generics[0].default.unwrap();
        assert_eq!(decl.written_slice(&program, span), Some(default));
        let law = diagnostics
            .as_slice()
            .iter()
            .find(|d| d.rule == Some("GEN-18"))
            .unwrap();
        assert_eq!(law.primary.span, span);
    }
}

/// SDOC-4, ERR-9: a missing expression has only an insertion point.
#[test]
fn missing_parameter_default() {
    let (program, diagnostics) = fixture("module m\nfn f(x: i64 = ) -> i64 => x\n");
    assert!(diagnostics.has_errors());
    let decl = &program.modules[0].declarations[0];
    check_declaration(&program, decl, &mut Counts::default());
    assert_eq!(decl.written(&program).parameters[0].default, None);
}

/// LEX-17, SDOC-4: the assignment can be part of the type's closing
/// token in both a field default and a constant initializer.
#[test]
fn recovered_item_initializers() {
    for value in ["[]", "([] junk)", ""] {
        let (program, diagnostics) = fixture(&format!(
            "module m\nstruct S {{ values: list<i64>={value} }}\nconst values: list<i64>={value}\n"
        ));
        assert_eq!(
            diagnostics
                .as_slice()
                .iter()
                .filter(|d| d.rule == Some("LEX-17"))
                .count(),
            2
        );
        let declarations = &program.modules[0].declarations;
        let field = &declarations[0];
        let constant = &declarations[1];
        for (decl, initializer) in [
            (field, field.written(&program).members[0].item.initializer),
            (constant, constant.written(&program).item.initializer),
        ] {
            check_declaration(&program, decl, &mut Counts::default());
            assert_eq!(
                initializer.map(|span| decl.written_slice(&program, span).unwrap()),
                (!value.is_empty()).then_some(value)
            );
        }
    }
}
