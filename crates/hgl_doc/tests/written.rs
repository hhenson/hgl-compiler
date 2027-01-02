//! Check the published SDOC-4 view against independent parser inputs.
//! Only this integration test keeps the inputs alongside the program.

use std::collections::HashMap;
use std::path::Path;

use hgl_analyser::core_base::supply_core;
use hgl_analyser::written::{WrittenSlice, WrittenUnclassified, WrittenView};
use hgl_analyser::{
    CORE_FILES, Declaration, Kept, ModuleFile, ParsedFile, Program, analyse, analyse_with, written,
};
use hgl_diagnostics::{Diagnostics, Location};
use hgl_parser::ast::{AstNode, SourceFile, TestDecl};
use hgl_parser::documentation::{attached, parse_examples};
use hgl_parser::{Entry, HasSpan, Limits, SyntaxKind as K, SyntaxNode};
use hgl_source::{FileId, SourceMap, Span};

fn children(parent: &SyntaxNode, kind: K) -> impl Iterator<Item = SyntaxNode> {
    parent.children().filter(move |item| item.kind() == kind)
}

fn child(parent: &SyntaxNode, kind: K) -> Option<SyntaxNode> {
    children(parent, kind).next()
}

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

// SDOC-4: the signature starts after trivia and ends before a body
// or member list. Compare the original bytes before LEX-15 normalization.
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
    let header = node
        .children_with_tokens()
        .skip_while(|element| element.kind().is_trivia())
        .take_while(|element| {
            !matches!(
                (node.kind(), element.kind()),
                (
                    K::FnDecl | K::NativeFnDecl | K::TestDecl,
                    K::ArrowBody | K::Block | K::NativeContractBody
                ) | (K::StructDecl | K::EnumDecl | K::NativeTypeDecl, K::LBrace)
            )
        })
        .map(|element| element.to_string())
        .collect::<String>();
    assert_eq!(slice(item.header), header, "{original}");
    // Include plain identifiers and every part of qualified names.
    // TYPE-7's special enum member `error` is a keyword.
    let tokens: Vec<_> = node
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .take_while(|token| token.span().start < item.header.end)
        .filter(|token| !token.kind().is_trivia())
        .collect();
    let identifiers: Vec<_> = tokens
        .iter()
        .filter(|token| token.kind() == K::Ident)
        .map(|token| token.span())
        .collect();
    if identifiers.contains(&binding) {
        assert!(
            item.names
                .iter()
                .any(|name| name.span == binding && name.class == written::NameClass::Binder),
            "{original}"
        );
    }
    let stored: Vec<_> = item
        .names
        .iter()
        .flat_map(|name| name.parts.iter().step_by(2).copied())
        .collect();
    assert_eq!(stored, identifiers, "{original}");
    for name in &item.names {
        assert!(item.header.start <= name.span.start && name.span.end <= item.header.end);
        assert_eq!(name.span.start, name.parts.first().unwrap().start);
        assert_eq!(name.span.end, name.parts.last().unwrap().end);
        let first = tokens.partition_point(|token| token.span().start < name.span.start);
        let parts: Vec<_> = tokens[first..]
            .iter()
            .take_while(|token| token.span().end <= name.span.end)
            .map(|token| token.span())
            .collect();
        assert_eq!(name.parts, parts, "{original}");
    }
}

fn check_declaration(
    program: &Program,
    decl: &Declaration,
    node: &SyntaxNode,
    counts: &mut Counts,
) {
    let mut view = decl.written(program);
    // #2004: the other view differs only in the names it leaves out.
    let mut unclassified = decl.written_unclassified(program);
    let names = |view: &mut written::Declaration| -> Vec<_> {
        std::iter::once(&mut view.item)
            .chain(view.members.iter_mut().map(|member| &mut member.item))
            .map(|item| std::mem::take(&mut item.names))
            .collect()
    };
    assert!(names(&mut unclassified).iter().all(Vec::is_empty));
    let classified = names(&mut view);
    assert_eq!(view, unclassified);
    let items = std::iter::once(&mut view.item)
        .chain(view.members.iter_mut().map(|member| &mut member.item));
    for (item, names) in items.zip(classified) {
        item.names = names;
    }
    let slice = |span| decl.written_slice(program, span).unwrap();
    check_item(node, decl.at.span, &view.item, slice);
    let span = |kind| child(node, kind).map(|child| child.span());
    assert_eq!(view.result, span(K::ReturnType));
    assert_eq!(view.requires, span(K::RequiresClause));
    // FN-20: each `expect` line, in the order written.
    assert_eq!(
        view.expects,
        children(node, K::ExpectClause)
            .map(|line| line.span())
            .collect::<Vec<_>>()
    );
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

fn check_file(
    file: &ModuleFile,
    root: &SyntaxNode,
    view: written::ModuleFile,
    counts: &mut Counts,
) {
    let source = SourceFile::cast(root.clone()).unwrap();
    let path = source
        .module_decl()
        .and_then(|line| line.path())
        .or_else(|| source.application_decl().and_then(|line| line.path()));
    let span = path.map_or_else(|| root.span(), |path| path.syntax().span());
    assert_eq!(view.path, Location::new(file.file, span));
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

fn parse_file(sources: &SourceMap, file: FileId, diagnostics: &mut Diagnostics) -> ParsedFile {
    let tree = hgl_parser::parse_file(
        sources,
        file,
        Entry::SourceFile,
        Limits::DEFAULT,
        diagnostics,
    );
    let mut input = ParsedFile::new(file, &tree);
    input.examples = parse_examples(sources, file, &input.root, Limits::DEFAULT, diagnostics);
    input
}

/// Core resolved once for the programs of these tests (UNIT-11).
static KEPT: Kept = Kept::new();

fn compare(label: &str, sources: &SourceMap, files: &[FileId], supplied: &[ParsedFile]) {
    assert!(!files.is_empty());
    let mut diagnostics = Diagnostics::new();
    let parsed: Vec<_> = files
        .iter()
        .map(|&file| parse_file(sources, file, &mut diagnostics))
        .chain(supplied.iter().cloned())
        .collect();
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let program = analyse_with(&parsed, &KEPT, &mut diagnostics);
    // TST-13: include the examples' rejection cases: the overfull audit row
    // (EXPR-7), mixed_currencies and its type mismatch, and the two rejected
    // order trials (FN-20).
    let errors: Vec<_> = diagnostics
        .as_slice()
        .iter()
        .filter(|d| d.severity == hgl_diagnostics::Severity::Error)
        .map(|d| d.code.as_str())
        .collect();
    let expected: &[&str] = if label == "examples" {
        &["tuple.index", "type.mismatch", "order.minimum", "order.lot"]
    } else {
        &[]
    };
    assert_eq!(errors, expected, "{label}: {diagnostics:?}");
    let counts = check_inputs(&program, &parsed);
    assert_eq!(counts.files, files.len());
    eprintln!("{label}: {counts:?}");
}

fn check_inputs(program: &Program, parsed: &[ParsedFile]) -> Counts {
    let mut counts = Counts::default();
    let mut nodes = HashMap::new();
    for file in parsed.iter().filter(|file| !file.compiler_supplied) {
        // SDOC-9: examples have their own synthetic headers and trees.
        for root in
            std::iter::once(&file.root).chain(file.examples.iter().map(|example| &example.test))
        {
            for node in root.descendants().filter(|n| n.kind() != K::SourceFile) {
                nodes
                    .entry(Location::new(file.file, node.span()))
                    .or_insert(node);
            }
        }
    }
    for module in &program.modules {
        if parsed
            .iter()
            .any(|part| part.compiler_supplied && part.file == module.files[0].file)
        {
            continue;
        }
        for file in &module.files {
            let input = parsed.iter().find(|part| part.file == file.file).unwrap();
            check_file(file, &input.root, file.written(program), &mut counts);
        }
        for declaration in &module.declarations {
            let node = &nodes[&Location::new(declaration.at.file, declaration.span())];
            check_declaration(program, declaration, node, &mut counts);
        }
        for test in &module.tests {
            let node = &nodes[&Location::new(test.at.file, test.span())];
            let binding = TestDecl::cast(node.clone()).unwrap().name().unwrap().span();
            let mut item = test.written_unclassified(program).item;
            assert!(item.names.is_empty());
            item.names = test.written(program).item.names;
            assert_eq!(item, test.written(program).item);
            check_item(node, binding, &item, |span| {
                test.written_slice(program, span).unwrap()
            });
            counts.tests += 1;
            counts.examples += usize::from(test.documentation_example);
        }
    }
    counts
}

#[test]
fn written_interfaces_match_syntax() {
    let mut sources = SourceMap::new();
    let core: Vec<_> = CORE_FILES
        .into_iter()
        .map(|(name, text)| sources.add(name, text).unwrap())
        .collect();
    compare("Core", &sources, &core, &[]);
    // The other programs only use core, so they share one parse (UNIT-11).
    let mut diagnostics = Diagnostics::new();
    let core = supply_core(&mut sources, &mut diagnostics).unwrap();
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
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
    let files = [parse_file(&sources, file, &mut diagnostics)];
    let program = analyse(&files, &mut diagnostics);
    check_inputs(&program, &files);
    (program, diagnostics)
}

fn classes<'a>(
    program: &'a Program,
    declaration: &Declaration,
) -> Vec<(&'a str, written::NameClass)> {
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
             {key: 2}\n\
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
            ("const", Binder),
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
            ("const", Binder),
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

/// SDOC-4, LEX-10, GEN-16g: a modifier refers to nothing, also where the
/// module declares its word as a name.
#[test]
fn a_modifier_is_no_reference() {
    use written::NameClass::{Binder, Reference};
    let (program, diagnostics) = fixture(
        "module m\nexport const const: i64 = 1\n\
         export operator bump<T>(x: T)\n\
         impl const fn bump(const x: i64) { let seen = x }\n\
         export fn f<T>(x: T) -> T requires bump(const T) => x\n\
         const fn apply(f: const fn(i64) -> i64, by: i64 = const) -> i64 => f(by)\n",
    );
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let declarations = &program.modules[0].declarations;
    assert_eq!(
        classes(&program, &declarations[0]),
        [("const", Binder), ("const", Binder)]
    );
    assert_eq!(
        classes(&program, &declarations[2]),
        [
            ("const", Binder),
            ("bump", Binder),
            ("const", Binder),
            ("x", Binder),
        ]
    );
    assert_eq!(
        classes(&program, &declarations[3]),
        [
            ("f", Binder),
            ("T", Binder),
            ("x", Binder),
            ("T", Reference),
            ("T", Reference),
            ("bump", Reference),
            ("const", Binder),
            ("T", Reference),
        ]
    );
    // The default reads the constant, and links to it.
    assert_eq!(
        classes(&program, &declarations[4]),
        [
            ("const", Binder),
            ("apply", Binder),
            ("f", Binder),
            ("const", Binder),
            ("by", Binder),
            ("const", Reference),
        ]
    );
}

/// SDOC-4: "A declaration's `expect` lines (FN-20) are kept with its
/// signature": the header runs to the body, past the lines, and each is
/// given as written.
#[test]
fn expect_lines_are_kept_with_the_signature() {
    let (program, diagnostics) = fixture(
        "module m\n\
         const fn rounded{places: i64 = 2}(value: f64) -> f64\n    \
         expect places >= 0 raises \"numeric.out_of_range\"\n    \
         expect places <= 15 raises \"numeric.out_of_range\"\n\
         {\n    return value\n}\n",
    );
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let declaration = &program.modules[0].declarations[0];
    let view = declaration.written(&program);
    let slice = |span| declaration.written_slice(&program, span).unwrap();
    let lines: Vec<_> = view.expects.iter().map(|&span| slice(span)).collect();
    assert_eq!(
        lines,
        [
            "expect places >= 0 raises \"numeric.out_of_range\"",
            "expect places <= 15 raises \"numeric.out_of_range\"",
        ]
    );
    let header = slice(view.item.header);
    assert!(
        header.trim_end().ends_with(lines[1]),
        "the header is {header:?}"
    );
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
    assert_eq!(item.names[0].class, written::NameClass::Binder);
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
            assert_eq!(
                initializer.map(|span| decl.written_slice(&program, span).unwrap()),
                (!value.is_empty()).then_some(value)
            );
        }
    }
}
