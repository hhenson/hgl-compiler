//! The analyser boundary (#1443). Every Rust file of this crate and of
//! `hgl_program` outside its `body` is checked, including integration tests and new files.
//! Parser and rowan names are checked as tokens, including renamed imports
//! and re-exports. The only exceptions are exact lines for comment text,
//! the reading of bundled core in `core_base.rs`, test parsing in `tests/analyser/common/mod.rs` and test stack sizing.
//! The check also covers `hgl_doc/src`, allowing only text-based SDOC
//! layout helpers. The former accessors stay forbidden even through type
//! inference (#1653). The lexical reader checks (#1553) apply to every
//! file of either `src` but those in [`TABLE_READERS`] ([`asks_by_use`]).
//! In a checked file, the test `only_the_builder_reads_the_syntax_tree`
//! also allows named tables to the few files that provide them.
//!
//! A reader selects on the term and its head, and reads the
//! written form only for a rule that judges it (body-tree design, rule 7;
//! #1552). [`WRITTEN_FORMS`] counts each file's `WrittenForm::`
//! reads, and its test holds every file to its row exactly, or to zero
//! where it has none, so a new file is held with no list edited. The count
//! reads the file's tokens (`proc-macro2`), so spacing, line breaks and
//! comments do not move it, and no file outside the builder may hide a
//! tag from it: by importing a tag, renaming or aliasing the type,
//! holding a tag in a constant or implementing the type. That check
//! reads the file's items as `syn` parses them ([`hidden_forms`]).
//! The count is a measure, not a proof: a predicate the builder defines
//! on `WrittenForm` is outside it, and review still holds each read to
//! rule 7. Macro bodies are tokens. Paths still count and literal imports
//! and renames are checked, but aliases inside macros are left to review
//! (#1592, option b).

/// The files of either `src`, outside the builder, that are exempt as a whole from the
/// lexical table check, as [`row`] names them: relative to the crate's `src`, those of
/// `hgl_program` after its name. Every other file there, a new one included, is checked. Of those,
/// `hgl_program/lookup.rs`, `read.rs`, `values/env.rs` and `values/tables.rs` may read
/// the tables that `only_the_builder_reads_the_syntax_tree` names for each, and no other.
const TABLE_READERS: &[&str] = &[
    "cycles/graphs.rs",
    "expected_calls.rs",
    "formatting.rs",
    "hgl_program/program.rs",
    "pipeline.rs",
    "typed_dump.rs",
];

/// The `WrittenForm::` reads of each file's code, counted by
/// [`written_forms`] over its tokens (body-tree design, rule 7; #1552).
/// Only a file that has some is listed: every other file outside the
/// builder, a new one included, has a count of zero. The test fails on a
/// count above its row, and on one below it until the row is lowered, so
/// the table stays exact. A row of zero, or for a file that is gone, fails.
/// A change that lowers a count lowers its row. A change that raises one
/// raises its row in view of the reviewer, and its pull request names the
/// rule that judges the written form there (the design's "Rule and origin
/// evidence" column).
const WRITTEN_FORMS: &[(&str, usize)] = &[
    // EXPR-9: braces with pairs are a dictionary where its type,
    // `dict<K, V>`, is expected (#2266).
    // CTRL-10, OPS-1, NUM-1: keep the intermediate operand types of
    // written unary and binary chains when typing a conditional arm.
    // UNIT-13, TYPE-10, TYPE-14: check the written list lengths of
    // named constants, including present children of a nullable list.
    ("constant.rs", 50),
    // TYPE-18: `type(e)` does not evaluate `e`. TYPE-5: a constructor
    // evaluates the defaults it leaves out.
    ("constant/left_out.rs", 2),
    // TYPE-5, UNIT-13: detect keyed struct literals when recording folded
    // constants, including when an enclosing expression groups the braces.
    // TYPE-9, TYPE-14: a part is found through the written type of its place.
    // EXPR-7, GEN-3: a `requires` reads an entry of a literal written there.
    ("constant/parts.rs", 25),
    // TYPE-7: a construction of a member is a call with one argument.
    // FN-8, EXPR-9: brackets with a pair in them are no set of names.
    ("constant/written_out.rs", 3),
    ("constant_terms.rs", 1),
    ("cycles.rs", 2),
    ("declared.rs", 2),
    ("documentation.rs", 1),
    ("forms.rs", 1),
    ("hgl_program/assemble.rs", 1),
    ("hgl_program/declare.rs", 6),
    // FN-15, UNIT-12 (#4878): a written var parameter stays mutable and
    // does not trigger the local-declaration hiding warning.
    ("hgl_program/resolve.rs", 31),
    ("phases.rs", 2),
    // GEN-17: the synthetic domain call shares the origin of a pack-key test.
    // UNIT-13: a size admits no written `if`, and other forms select too.
    // GEN-16g: a modifier is written before a requirement's argument.
    ("read.rs", 4),
    // GEN-14: a rejected application is the first comparison of a
    // written run, stopping at a grouped operand.
    ("read/applications.rs", 4),
    ("read/declarations.rs", 2),
    ("read/forms.rs", 2),
    ("read/packs.rs", 1),
    ("read/scan.rs", 5),
    ("signatures.rs", 3),
    ("values/defaults.rs", 2),
    ("values/endpoints.rs", 1),
    ("values/evals.rs", 1),
    // EXPR-1: each grouping passes its fit and use through one layer.
    ("values/expression_reader.rs", 1),
    ("values/expressions.rs", 1),
    ("values/members.rs", 1),
    ("values/operands.rs", 4),
    ("values/statements.rs", 1),
    // CTRL-16, GEN-17c: an `if` a pack membership guards, as written, and
    // whether a condition asks for a pack key.
    ("values/tables.rs", 3),
    ("values/written.rs", 2),
    // GEN-16g: the modifier written before a requirement's argument.
    ("written_use.rs", 1),
];

/// The type whose paths [`WRITTEN_FORMS`] counts.
const WRITTEN_FORM: &str = "WrittenForm";

/// Exact counts of TokenSite predicates (#1648). Every other Rust
/// file outside the builder, including a new file, has a count of zero.
const TOKEN_READS: &[(&str, usize)] = &[
    ("hgl_program/src/assemble.rs", 1),
    ("hgl_program/src/declare.rs", 3),
    ("hgl_program/src/error_codes.rs", 1),
    ("hgl_program/src/resolve.rs", 6),
    ("src/constant.rs", 3),
    ("src/constant/parts.rs", 1),
    ("src/constant/written_out.rs", 1),
    ("src/forms.rs", 7),
    ("src/laws.rs", 2),
    ("src/phases.rs", 2),
    ("src/read/applications.rs", 1),
    ("src/read/declarations.rs", 2),
    ("src/read/packs.rs", 2),
    ("src/read/scan.rs", 2),
    ("src/services.rs", 1),
    ("src/signatures.rs", 4),
    ("src/values/call_reads.rs", 1),
    ("src/values/endpoints.rs", 1),
    ("src/values/evals.rs", 2),
    ("src/values/expectations.rs", 1),
    ("src/values/operands.rs", 1),
    // GEN-16g: the `var` or `const` before a requirement's argument.
    ("src/values/requirements/options.rs", 2),
    ("src/values/results.rs", 1),
    ("src/values/written.rs", 1),
    ("src/written_use.rs", 4),
];

/// Collect the predicate names from the implementation so adding a
/// predicate also makes its uses count. The token scan counts method
/// calls and associated paths, including inside macros and via aliases.
fn token_predicates() -> std::collections::HashSet<String> {
    let file = syn::parse_file(include_str!("../../../hgl_program/src/body/origin.rs"))
        .expect("origin.rs parses");
    let mut names = std::collections::HashSet::new();
    for item in file.items {
        if let syn::Item::Impl(block) = item
            && let syn::Type::Path(ty) = &*block.self_ty
            && ty.path.is_ident("TokenSite")
        {
            for item in block.items {
                if let syn::ImplItem::Fn(method) = item {
                    let name = method.sig.ident.to_string();
                    if name.starts_with("is_") {
                        names.insert(name);
                    }
                }
            }
        }
    }
    names
}

fn token_reads(text: &str, predicates: &std::collections::HashSet<String>) -> usize {
    tokens(text)
        .windows(2)
        .filter(|pair| {
            matches!(pair[0].text.as_str(), "." | "::")
                && predicates.contains(pair[1].text.trim_start_matches("r#"))
        })
        .count()
}

/// Parser types and entry points. Matching identifiers also catches
/// imports under another name and re-exports.
const FORBIDDEN: &[&str] = &[
    "SyntaxNode",
    "SyntaxKind",
    "SyntaxToken",
    "SyntaxElement",
    "AstNode",
    "HasSpan",
    "rowan",
    "hgl_parser",
    "HglLanguage",
    "ParsedFile",
];

/// No caller may restore a syntax accessor or migration adapter.
/// Match even raw identifiers and paths split across lines.
const FORBIDDEN_TOKENS: &[&str] = &[
    "is_type_form",
    "binder_has",
    "syntax_node",
    "node_of_site",
    "locate_node",
    "locate_site",
    "node_of_use",
    "site_of",
    "site_in_file",
    "use_of",
    "written_node",
    "written_site",
    "node_at",
    "syntax_of",
    "use_in_read",
    "dispatch_node",
    "dispatch_list",
    "dispatch_name",
    "call_callee",
    // Temporary offset joins and the old binding reader (#1553).
    "binding_at",
    "written_key",
    "sites_in",
];

/// Exact-span lookups from typed HIR back to the tree (#1645), forbidden
/// in every file, the builder's included. A reader with HIR alone asks
/// the typer's records (`retained_operand`).
const EXACT_SPAN_TOKENS: &[&str] = &[
    "source_at",
    "operation_at",
    "site_at",
    "declaration_operand",
];

/// Calls to the typer's sparse HIR reader and to the readers that still go
/// from typed HIR to the store by location after typing (#1645, #1744).
/// An unlisted file has zero calls. Only HIR without a use needs
/// `retained_operand`; the other three columns fall with #1744.
const SOURCE_READS: &[(&str, [usize; 4])] = &[
    // retained_operand, term_key_at, local_binding, store_binding
    ("const_inputs.rs", [0, 3, 2, 0]),
    ("key_types.rs", [0, 1, 0, 0]),
    ("known_constants.rs", [0, 0, 0, 1]),
    ("hgl_program/lookup.rs", [0, 2, 0, 0]),
    ("store_keys.rs", [0, 0, 0, 1]),
    ("values.rs", [0, 2, 0, 0]),
    ("values/attribute_reads.rs", [3, 0, 0, 0]),
    ("values/call_checks.rs", [3, 0, 0, 0]),
    ("values/calls/settling.rs", [3, 0, 0, 0]),
    ("values/children.rs", [4, 0, 0, 0]),
    ("values/constants.rs", [2, 0, 0, 0]),
    ("values/format_calls.rs", [0, 1, 0, 0]),
    // TYPE-7 replays a case label. EXPR-18 locates the read of a compound place.
    ("values/graph_instance.rs", [2, 0, 0, 0]),
    ("values/lifting.rs", [1, 0, 0, 0]),
    // GEN-7, GEN-19: kept brackets and a kept member are read again at their use.
    ("values/members.rs", [2, 0, 0, 0]),
    // ERR-12: a test proves its fact of the name its typed operand was read by.
    ("values/operands.rs", [1, 0, 0, 0]),
    // `x[i]` and a written call of `getitem_` select one callee, and only the
    // first is a place.
    ("values/places.rs", [1, 0, 0, 0]),
    ("values/provisional_types.rs", [2, 0, 0, 0]),
    ("values/requirements/branch_types.rs", [1, 0, 0, 0]),
    ("values/results.rs", [1, 0, 0, 0]),
    ("values/symbols.rs", [2, 0, 0, 0]),
    ("values/type_queries.rs", [2, 0, 0, 0]),
];

/// Names forbidden as a call or a definition only (#1645), generic ones
/// included. The typed HIR keeps a field `operand_at`
/// (`ExprKind::DeferredNegation`), which is no lookup.
const FORBIDDEN_CALLS: &[&str] = &["operand_at"];

/// Lexical tables a reader outside [`TABLE_READERS`] must ask about by owner and use
/// (#1553, #1644). Their producers still populate them and roll back trials.
/// Any field read or struct pattern (#1615) can give a reference to a table.
/// The check therefore allows only the operations used to publish and roll
/// back records (`len` and `truncate` on `written` and `calls` only). An
/// `insert` is one only where its result is dropped ([`discarded_inserts`]).
/// A local named `written` can also be a walk of the written origins.
const FORBIDDEN_TABLES: &[&str] = &[
    "bindings",
    "written",
    "calls",
    "decided",
    "uses",
    "call_arguments",
    "decisions",
    "annotation_slots",
    "annotations",
    "applications",
    // Side tables re-keyed by owner and term or site (#1644).
    "contextual_type_reports",
    "default_type_reports",
    "paired_default_names",
    "field_name_arguments",
    "hidden_callables",
    "hidden_callable_sites",
    "pack_key_loops",
    "runtime_store_keys",
    "unplanned_module_patterns",
    "pack_branch_reports",
    "inferred_key_exprs",
];

/// SDOC-2, SDOC-3: the comment layout reader works on text.
const ALLOWED: &[&str] = &["use hgl_parser::documentation::Comment;"];

// SDOC-2, SDOC-7: one comment type and two functions that read text.
const DOC_LAYOUT: &str =
    "use hgl_parser::documentation::{Comment, fenced_lines, markdown_examples};";

const COMMON: &str = "tests/analyser/common/mod.rs";

/// The pass order, which takes the parser's files only to hand them on.
const PIPELINE: &str = "src/pipeline.rs";

/// #1958: exact lines of the entry points' signatures and their import.
/// A field read inside the file is still a violation.
const ENTRIES: &[&str] = &[
    "use crate::ParsedFile;",
    "pub fn analyse(files: &[ParsedFile], diagnostics: &mut Diagnostics) -> Program {",
    "pub fn analyse_with(files: &[ParsedFile], kept: &Kept, diagnostics: &mut Diagnostics) -> Program {",
    "pub fn check_file_errors(&self, files: &[ParsedFile], diagnostics: &mut Diagnostics) -> bool {",
    "files: &[ParsedFile],",
    "files: &'a [ParsedFile],",
];

/// The reading of bundled core, run before any pass.
const CORE_BASE: &str = "src/core_base.rs";

/// UNIT-11: exact lines that read core's files, and that find core's tests to
/// leave out (TST-14).
/// Core's trees go only to `CoreInput::new` and `ParsedFile::new`.
const CORE_PARSING: &[&str] = &[
    "use hgl_parser::ast::{AstNode, TestDecl};",
    "use hgl_parser::{Entry, HasSpan, Limits, SyntaxNode, parse_file};",
    "use crate::{CORE_FILES, CoreInput, ParsedFile};",
    "let omit = supplied_omissions(&tree.syntax());",
    "pub fn attach(&self, sources: &mut SourceMap) -> Vec<ParsedFile> {",
    ") -> Result<Vec<ParsedFile>, SourceError> {",
    "let mut parsed = ParsedFile::new(file, &tree).with_source(sources.file(file).clone());",
    "fn supplied_omissions(root: &SyntaxNode) -> Vec<Span> {",
    ".map(|test| test.syntax().span())",
];

/// Exact lines of the test input adapter. Its root goes only to
/// `ParsedFile::new`, the SDOC-9 example parser, and TST-12/13 test metadata.
const PARSING: &[&str] = &[
    "use hgl_analyser::{Detail, Kept, ParsedFile, Program, analyse_production, analyse_with};",
    "use hgl_parser::documentation::{documented_comment_spans, owner_line_spans, parse_examples};",
    "use hgl_parser::{Entry, Limits};",
    ") -> ParsedFile {",
    ") -> Vec<ParsedFile> {",
    "fn supplied_core(sources: &mut SourceMap, diagnostics: &mut Diagnostics) -> Vec<ParsedFile> {",
    "pub fn clean_file(name: &str, text: &str) -> Option<ParsedFile> {",
    "fn clean(name: &str, text: &str, entry: Entry) -> Option<ParsedFile> {",
    "pub fn clean_parse(name: &str, text: &str) -> Option<ParsedFile> {",
    "let tree = hgl_parser::parse_file(",
    "let tree = hgl_parser::parse_file(&sources, file, entry, Limits::default(), &mut diagnostics);",
    "let mut parsed = ParsedFile::new(file, &tree);",
    "let parsed_root = tree.syntax();",
    "let examples = parse_examples(&sources, file, &parsed_root, limits, &mut diagnostics);",
    "let mut parsed = ParsedFile::new(file, &tree).with_source(sources.file(file).clone());",
    "parsed.examples = examples;",
    "documented_comment_spans(source, &parsed_root)",
    "owner_line_spans(sources.file(file), &parsed_root)",
];

/// Other integration tests need limits only to size their stack.
const STACK: &[&str] = &[
    ".stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))",
    "let limits = hgl_parser::Limits::default();",
];

/// One token of Rust code and the line it starts on: an identifier or
/// keyword, a `::`, or one other punctuation character. Comments,
/// literals, lifetimes and whitespace make no token.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    text: String,
    line: usize,
    column: usize,
}

impl Token {
    /// True for the name `WrittenForm`, written raw (`r#WrittenForm`) or
    /// not. A keyword is matched on the text as written: `r#use` is no
    /// keyword.
    fn is_written_form(&self) -> bool {
        self.text.strip_prefix("r#").unwrap_or(&self.text) == WRITTEN_FORM
    }
}

/// The tokens of a file's code, as Rust lexes them. `proc-macro2` does
/// the lexing. A file that does not lex fails the test.
fn tokens(text: &str) -> Vec<Token> {
    let stream: proc_macro2::TokenStream = text
        .parse()
        .unwrap_or_else(|error| panic!("the file does not lex as Rust: {error:?}"));
    stream_tokens(stream)
}

/// The tokens of a lexed stream: its token trees flattened, a `::`
/// joined, literals and lifetimes dropped.
fn stream_tokens(stream: proc_macro2::TokenStream) -> Vec<Token> {
    use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};

    // Appends the tokens of `stream`, a group's delimiters around its
    // own tokens.
    fn flatten(stream: TokenStream, found: &mut Vec<Token>) {
        let mut trees = stream.into_iter().peekable();
        while let Some(tree) = trees.next() {
            let proc_macro2::LineColumn { line, column } = tree.span().start();
            match tree {
                TokenTree::Group(group) => {
                    let (open, close) = match group.delimiter() {
                        Delimiter::Parenthesis => ("(", ")"),
                        Delimiter::Brace => ("{", "}"),
                        Delimiter::Bracket => ("[", "]"),
                        Delimiter::None => ("", ""),
                    };
                    let push = |found: &mut Vec<Token>, text: &str, at: proc_macro2::LineColumn| {
                        if !text.is_empty() {
                            found.push(Token {
                                text: text.to_owned(),
                                line: at.line,
                                column: at.column,
                            });
                        }
                    };
                    push(found, open, group.span_open().start());
                    flatten(group.stream(), found);
                    push(found, close, group.span_close().start());
                }
                TokenTree::Ident(ident) => found.push(Token {
                    text: ident.to_string(),
                    line,
                    column,
                }),
                TokenTree::Punct(punct) => {
                    let joined = |next: &Option<&TokenTree>, c| matches!(next, Some(TokenTree::Punct(p)) if p.as_char() == c);
                    match punct.as_char() {
                        // A lifetime or label: its name is no keyword.
                        '\'' if punct.spacing() == Spacing::Joint => {
                            trees.next();
                        }
                        ':' if punct.spacing() == Spacing::Joint && joined(&trees.peek(), ':') => {
                            trees.next();
                            found.push(Token {
                                text: "::".to_owned(),
                                line,
                                column,
                            });
                        }
                        c => found.push(Token {
                            text: c.to_string(),
                            line,
                            column,
                        }),
                    }
                }
                TokenTree::Literal(_) => {}
            }
        }
    }

    let mut found = Vec::new();
    flatten(stream, &mut found);
    found
}

/// The number of `WrittenForm::` reads in one file's code: the type's
/// name followed by a path separator, whatever the spacing between them.
fn written_forms(text: &str) -> usize {
    let tokens = tokens(text);
    tokens
        .windows(2)
        .filter(|pair| pair[0].is_written_form() && pair[1].text == "::")
        .count()
}

/// The places in a file's code that would let it read a written-form tag
/// without the counted path, with their line numbers: a `use` that
/// imports a tag (`WrittenForm::Paren`, `WrittenForm::*`,
/// `WrittenForm::{…}`), a rename (`WrittenForm as F`), a type alias of
/// the type (an associated type and a trait's default included), a
/// constant or static whose type names it (a trait's constant with a
/// default included), and an `impl` whose self type is it, where
/// `Self::` would name a tag. `syn` parses the file, so these are its
/// items as Rust reads them, nested ones included. A macro's body is
/// tokens to `syn`: its literal imports and renames are found by
/// [`macro_forms`]. Aliases in macros are outside the check (#1592).
/// A file that does not parse fails the test.
fn hidden_forms(text: &str) -> Vec<(usize, &'static str)> {
    use syn::ext::IdentExt;
    use syn::visit::{self, Visit};
    use syn::{Ident, Type, UseTree};

    fn is_written_form(ident: &Ident) -> bool {
        ident.unraw() == WRITTEN_FORM
    }

    fn line(ident: &Ident) -> usize {
        ident.span().start().line
    }

    /// The `WrittenForm` a type is, through parentheses: a path that
    /// ends in it. A type that only holds it, `(WrittenForm,)` or
    /// `Vec<WrittenForm>`, is not it.
    fn written_form_type(ty: &Type) -> Option<&Ident> {
        match ty {
            Type::Paren(inner) => written_form_type(&inner.elem),
            Type::Group(inner) => written_form_type(&inner.elem),
            Type::Path(path) if path.qself.is_none() => path
                .path
                .segments
                .last()
                .map(|segment| &segment.ident)
                .filter(|ident| is_written_form(ident)),
            _ => None,
        }
    }

    /// Every `WrittenForm` a type names, at any depth.
    #[derive(Default)]
    struct Named(Vec<usize>);

    impl<'ast> Visit<'ast> for Named {
        fn visit_path_segment(&mut self, segment: &'ast syn::PathSegment) {
            if is_written_form(&segment.ident) {
                self.0.push(line(&segment.ident));
            }
            visit::visit_path_segment(self, segment);
        }
    }

    /// The hidden reads found in the items visited.
    #[derive(Default)]
    struct Finder(Vec<(usize, &'static str)>);

    impl Finder {
        fn import(&mut self, tree: &UseTree) {
            match tree {
                UseTree::Path(path) if is_written_form(&path.ident) => {
                    self.0
                        .push((line(&path.ident), "an import of a `WrittenForm` tag"));
                }
                UseTree::Path(path) => self.import(&path.tree),
                UseTree::Rename(rename) if is_written_form(&rename.ident) => {
                    self.0
                        .push((line(&rename.ident), "a rename of `WrittenForm`"));
                }
                UseTree::Group(group) => group.items.iter().for_each(|tree| self.import(tree)),
                UseTree::Name(_) | UseTree::Rename(_) | UseTree::Glob(_) => {}
            }
        }

        fn alias(&mut self, ty: &Type) {
            if let Some(ident) = written_form_type(ty) {
                self.0.push((line(ident), "an alias of `WrittenForm`"));
            }
        }

        fn constant(&mut self, ty: &Type) {
            let mut named = Named::default();
            named.visit_type(ty);
            let what = "a constant naming `WrittenForm`";
            self.0.extend(named.0.into_iter().map(|line| (line, what)));
        }
    }

    impl<'ast> Visit<'ast> for Finder {
        fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
            self.import(&item.tree);
        }

        fn visit_item_type(&mut self, item: &'ast syn::ItemType) {
            self.alias(&item.ty);
            visit::visit_item_type(self, item);
        }

        // An associated type is an alias too: `<T as Tags>::Form::Paren`.
        fn visit_impl_item_type(&mut self, item: &'ast syn::ImplItemType) {
            self.alias(&item.ty);
            visit::visit_impl_item_type(self, item);
        }

        fn visit_trait_item_type(&mut self, item: &'ast syn::TraitItemType) {
            if let Some((_, ty)) = &item.default {
                self.alias(ty);
            }
            visit::visit_trait_item_type(self, item);
        }

        // A trait's constant with a default holds a tag, read as `T::P`.
        fn visit_trait_item_const(&mut self, item: &'ast syn::TraitItemConst) {
            if item.default.is_some() {
                self.constant(&item.ty);
            }
            visit::visit_trait_item_const(self, item);
        }

        // A macro's body is tokens to `syn`; its literal imports, renames
        // are found in them.
        fn visit_macro(&mut self, mac: &'ast syn::Macro) {
            self.0
                .extend(macro_forms(&stream_tokens(mac.tokens.clone())));
            visit::visit_macro(self, mac);
        }

        fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
            self.constant(&item.ty);
            visit::visit_item_const(self, item);
        }

        fn visit_item_static(&mut self, item: &'ast syn::ItemStatic) {
            self.constant(&item.ty);
            visit::visit_item_static(self, item);
        }

        fn visit_impl_item_const(&mut self, item: &'ast syn::ImplItemConst) {
            self.constant(&item.ty);
            visit::visit_impl_item_const(self, item);
        }

        fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
            if let Some(ident) = written_form_type(&item.self_ty) {
                self.0.push((line(ident), "an `impl` of `WrittenForm`"));
            }
            visit::visit_item_impl(self, item);
        }
    }

    let file = syn::parse_file(text)
        .unwrap_or_else(|error| panic!("the file does not parse as Rust: {error}"));
    let mut finder = Finder::default();
    finder.visit_file(&file);
    finder.0.sort();
    finder.0
}

/// The imports and renames written literally in a macro's tokens, which
/// `syn` does not parse: `WrittenForm` followed by `as` (a rename), or by
/// `::` inside a `use` (an import of a tag).
fn macro_forms(tokens: &[Token]) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    let mut item: Option<&str> = None;
    for (index, token) in tokens.iter().enumerate() {
        let next = tokens.get(index + 1).map(|token| token.text.as_str());
        match token.text.as_str() {
            ";" => item = None,
            "use" => item = Some("use"),
            _ if token.is_written_form() => {
                let what = match (item, next) {
                    (_, Some("as")) => Some("a rename of `WrittenForm`"),
                    (Some("use"), Some("::")) => Some("an import of a `WrittenForm` tag"),
                    _ => None,
                };
                found.extend(what.map(|what| (token.line, what)));
            }
            _ => {}
        }
    }
    found
}

/// Every Rust file of the analyser and of `hgl_program` that may not read the syntax
/// tree: its name, and where it is. Integration tests are included.
fn outside_builder() -> Vec<(String, std::path::PathBuf)> {
    let mut files = both_crates();
    files.retain(|(file, _)| !reads_syntax(file));
    files
}

/// Every Rust file of both crates, by a name no two share: its path in the analyser, or
/// `hgl_program/` and its path in that crate.
fn both_crates() -> Vec<(String, std::path::PathBuf)> {
    let analyser = hgl_test_paths::path!("CARGO_MANIFEST_DIR");
    let mut files = Vec::new();
    for (root, crate_name) in [
        (analyser.to_path_buf(), ""),
        (analyser.join("../hgl_program"), "hgl_program/"),
    ] {
        for file in rust_files(&root) {
            files.push((format!("{crate_name}{file}"), root.join(&file)));
        }
    }
    files.sort();
    files
}

/// Whether `file` reads what the builder reads: the builder module of `hgl_program`, and
/// in the analyser this check, the tests of the tree and the source views.
fn reads_syntax(file: &str) -> bool {
    let of = |module: &str| {
        file.strip_prefix(module)
            .is_some_and(|rest| rest == ".rs" || rest.starts_with('/'))
    };
    of("hgl_program/src/body")
        || of("src/written")
        || matches!(file, "src/boundary/mod.rs" | "src/tests/mod.rs")
}

/// The name of `file` in the tables of rows: without its `src/`.
fn row(file: &str) -> std::borrow::Cow<'_, str> {
    match file.strip_prefix("hgl_program/src/") {
        Some(path) => format!("hgl_program/{path}").into(),
        None => file.strip_prefix("src/").unwrap_or(file).into(),
    }
}

/// Whether `file` must ask the lexical tables by owner and use: a file of either `src`
/// that is not in [`TABLE_READERS`]. The tables allowed to one file by name are left to
/// the test. Integration tests and `hgl_doc` are outside it.
fn asks_by_use(file: &str) -> bool {
    (file.starts_with("src/") || file.starts_with("hgl_program/src/"))
        && !TABLE_READERS.contains(&row(file).as_ref())
}

/// Every Rust file of a crate relative to its manifest directory,
/// including integration tests.
fn rust_files(root: &std::path::Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let entries = std::fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("{} cannot be read: {error}", directory.display()));
        for entry in entries {
            let path = entry.expect("a directory entry").path();
            let relative = path
                .strip_prefix(root)
                .expect("under the root")
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                pending.push(path);
            } else if relative.ends_with(".rs") {
                files.push(relative);
            }
        }
    }
    files.sort();
    files
}

/// Scan Rust tokens so that comments, strings and spacing cannot mask a
/// read. Restrict exceptions to the whole line and the intended file.
fn violations_in(file: &str, text: &str) -> Vec<(usize, &'static str)> {
    // The analyser's own integration tests have exemptions. Those of either crate are
    // checked for an inferred input.
    let own_tests = file.starts_with("tests/");
    let integration = own_tests || file.starts_with("hgl_program/tests/");
    let lines: Vec<_> = text.lines().map(str::trim).collect();
    let lexical = asks_by_use(file);
    let stream = tokens(text);
    let name = |index: usize| {
        stream.get(index).map_or("", |token| {
            token.text.strip_prefix("r#").unwrap_or(&token.text)
        })
    };
    let mut found = Vec::new();
    // Read once, and only for a file that inserts into a table.
    let mut discarded = None;
    for (index, token) in stream.iter().enumerate() {
        let word = name(index);
        let previous = index.checked_sub(1).map_or("", name);
        let code = lines[token.line - 1];
        let allowed = file == "src/documentation.rs" && ALLOWED.contains(&code)
            || file == "hgl_doc/src/view/comment.rs" && code == DOC_LAYOUT
            || file == COMMON && PARSING.contains(&code)
            || own_tests && STACK.contains(&code)
            || file == PIPELINE && ENTRIES.contains(&code)
            || file == CORE_BASE && CORE_PARSING.contains(&code);
        if !allowed {
            if let Some(&item) = FORBIDDEN.iter().find(|&&item| item == word) {
                found.push((token.line, item));
            }
            if word == "syntax" {
                if previous == "." {
                    found.push((token.line, ".syntax"));
                }
                if name(index + 1) == "::" {
                    found.push((token.line, "syntax::"));
                }
            }
            // A test, or the pass order, can infer a parsed input's type
            // without naming it.
            if (integration || file == PIPELINE)
                && previous == "."
                && matches!(word, "root" | "examples")
            {
                found.push((token.line, "parsed input field"));
            }
            if file == COMMON && matches!(word, "parse" | "tree" | "parse_examples" | "parsed_root")
            {
                found.push((token.line, "test parser input"));
            }
        }
        if let Some(&forbidden) = FORBIDDEN_TOKENS.iter().find(|&&item| item == word) {
            found.push((token.line, forbidden));
        }
        if !lexical {
            continue;
        }
        let Some(&table) = FORBIDDEN_TABLES.iter().find(|&&item| item == word) else {
            continue;
        };
        // ERR-10: the descriptor's warning annotations are not a type table.
        if word == "annotations"
            && (index.saturating_sub(4)..index)
                .map(name)
                .eq(["body", ".", "declaration", "."])
        {
            continue;
        }
        let field = index > 0 && name(index - 1) == ".";
        // Resolution passes its unfinished table directly to the same
        // lookup as a published module. No alias escapes that call.
        const LOOKUP: &[&str] = &[
            "crate",
            "::",
            "lookup",
            "::",
            "binding_of",
            "(",
            "&",
            "self",
            ".",
        ];
        let resolver_lookup = word == "bindings"
            && name(index + 1) == ","
            && (index.saturating_sub(LOOKUP.len())..index)
                .map(name)
                .eq(LOOKUP.iter().copied());
        // Check the field itself. A copy of a shared reference needs
        // no `&`, and a later lookup can use any local name (#1553).
        // Rollback length/truncation is restricted to `written` and `calls` (#1615).
        let direct = match name(index + 1) {
            "(" => false, // A method such as `module.decided(owner, used)`.
            "=" if !matches!(name(index + 2), "=" | ">") => false,
            "." if field && name(index + 2) == "insert" => !discarded
                .get_or_insert_with(|| discarded_inserts(text))
                .contains(&(token.line, token.column)),
            "." if name(index + 3) == "("
                && (matches!(name(index + 2), "push" | "insert")
                    || matches!(word, "written" | "calls")
                        && matches!(name(index + 2), "len" | "truncate")) =>
            {
                false
            }
            _ if field => !resolver_lookup,
            "[" => true,
            "." => matches!(
                name(index + 2),
                "get" | "get_mut" | "contains_key" | "get_key_value" | "entry" | "index"
            ),
            _ => false,
        };
        if direct {
            found.push((token.line, table));
        }
    }
    if lexical {
        found.extend(pattern_tables(file, text));
    }
    found.extend(exact_span_reads(&stream));
    found.sort();
    found.dedup();
    found
}

/// The line and column of each field of `text` whose `insert` is a whole statement,
/// `self.bindings.insert(key, value);`. What it returns, the entry it replaces, is then
/// dropped. Anywhere else the call reads the table. `syn` says what a statement is: the
/// `}` before `[at]` ends one in `{ stop(); } [at]`, and none in `let p = { ps }[at]`.
/// A macro's arguments are tokens to `syn`, so an `insert` there counts as a read.
fn discarded_inserts(text: &str) -> Vec<(usize, usize)> {
    use syn::ext::IdentExt;
    use syn::visit::{self, Visit};

    struct Inserts(Vec<(usize, usize)>);

    impl<'ast> Visit<'ast> for Inserts {
        fn visit_stmt(&mut self, statement: &'ast syn::Stmt) {
            if let syn::Stmt::Expr(syn::Expr::MethodCall(call), Some(_)) = statement
                && call.method.unraw() == "insert"
                && let syn::Expr::Field(field) = &*call.receiver
                && let syn::Member::Named(name) = &field.member
            {
                let at = name.span().start();
                self.0.push((at.line, at.column));
            }
            visit::visit_stmt(self, statement);
        }
    }

    let mut inserts = Inserts(Vec::new());
    // A snippet of a unit test can be bare statements. Read without a wrapper, they
    // keep their columns.
    if let Ok(file) = syn::parse_file(text) {
        inserts.visit_file(&file);
    } else if let Ok(statements) = syn::parse::Parser::parse_str(syn::Block::parse_within, text) {
        for statement in &statements {
            inserts.visit_stmt(statement);
        }
    }
    inserts.0
}

/// The exact-span lookups of #1645 in `stream`: any use of a retired name,
/// and a call or definition of a name the HIR keeps as a field
/// (`operand_at(`, `operand_at::<T>(`, `fn operand_at<T>(`). A comparison
/// such as `operand_at < end` is no call.
fn exact_span_reads(stream: &[Token]) -> Vec<(usize, &'static str)> {
    let name = |index: usize| {
        stream.get(index).map_or("", |token| {
            token.text.strip_prefix("r#").unwrap_or(&token.text)
        })
    };
    let mut found = Vec::new();
    for (index, token) in stream.iter().enumerate() {
        let word = name(index);
        if let Some(&forbidden) = EXACT_SPAN_TOKENS.iter().find(|&&item| item == word) {
            found.push((token.line, forbidden));
        }
        let defined = index.checked_sub(1).map(name) == Some("fn");
        let called = name(index + 1) == "(" || (name(index + 1) == "::" && name(index + 2) == "<");
        if let Some(&forbidden) = FORBIDDEN_CALLS.iter().find(|&&item| item == word)
            && (defined || called)
        {
            found.push((token.line, forbidden));
        }
    }
    found
}

/// Whether `field` of a pattern of the struct `path` is one that `apart.rs` names only to
/// leave it: `Program { runtime_store_keys: _, .. }`. Its pattern names each field of
/// `Program`, and `_` reads none.
fn discarded(file: &str, path: &syn::Path, field: &syn::FieldPat) -> bool {
    file == "hgl_program/src/apart.rs"
        && path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "Program")
        && matches!(*field.pat, syn::Pat::Wild(_))
}

/// Struct patterns that bind a published lexical table field (#1615): both
/// named (`Module { bindings: table, .. }`) and shorthand (`Module { bindings, .. }`),
/// including borrowed and nested patterns, `matches!` under any name a `use`
/// gives it, and the left side of an assignment. Producer buffer
/// destructures in `read.rs` (`Reader`) and `resolve.rs` (`Resolver`), and
/// `EnumOf { written, .. }` (an enum's written name, not a table), stay legal.
/// So does a field that `apart.rs` discards by name ([`discarded`]).
fn pattern_tables(file: &str, text: &str) -> Vec<(usize, &'static str)> {
    use syn::ext::IdentExt;
    use syn::visit::{self, Visit};

    fn allowed_struct_field(file: &str, path: &syn::Path, field: &str) -> bool {
        let type_name = path
            .segments
            .last()
            .map(|segment| segment.ident.unraw().to_string());
        match (file, type_name.as_deref(), field) {
            (
                "src/read.rs",
                Some("Reader"),
                "written" | "calls" | "field_name_arguments" | "paired_default_names",
            ) => true,
            (
                "hgl_program/src/resolve.rs",
                Some("Resolver"),
                "uses"
                | "decisions"
                | "bindings"
                | "pack_key_loops"
                | "decided"
                | "hidden_callables"
                | "hidden_callable_sites"
                | "contextual_type_reports"
                | "default_type_reports",
            ) => true,
            // Non-table struct/enum fields that share a name (#1615).
            (_, Some("EnumOf"), "written") => true,
            (_, Some("InstanceTypeQuery"), "bindings") => true,
            ("src/values/function_arguments.rs", Some("Operator"), "written") => true,
            ("src/values/reports.rs", Some("Requested"), "written") => true,
            _ => false,
        }
    }

    /// The names `matches!` has: its own and those a `use ... as` gives it.
    struct MatchesNames(Vec<String>);

    impl<'ast> Visit<'ast> for MatchesNames {
        fn visit_use_rename(&mut self, rename: &'ast syn::UseRename) {
            if rename.ident.unraw() == "matches" {
                self.0.push(rename.rename.unraw().to_string());
            }
        }
    }

    struct PatternFinder<'a> {
        file: &'a str,
        matches: Vec<String>,
        found: Vec<(usize, &'static str)>,
    }

    impl PatternFinder<'_> {
        /// Whether `name` is `matches`, or what a `use` calls it.
        fn is_matches(&self, name: &syn::Ident) -> bool {
            let name = name.unraw().to_string();
            self.matches.contains(&name)
        }

        /// A field that a struct pattern, or the struct on the left of an
        /// assignment, takes out.
        fn field(&mut self, path: &syn::Path, member: &syn::Member) {
            if let syn::Member::Named(ident) = member {
                let word = ident.unraw().to_string();
                if let Some(&table) = FORBIDDEN_TABLES.iter().find(|&&item| item == word)
                    && !allowed_struct_field(self.file, path, table)
                {
                    self.found.push((ident.span().start().line, table));
                }
            }
        }

        /// The left side of an assignment: `Module { bindings: t, .. } = m`
        /// takes a table out, and is written as an expression.
        fn assigned(&mut self, target: &syn::Expr) {
            match target {
                syn::Expr::Struct(target) => {
                    for field in &target.fields {
                        self.field(&target.path, &field.member);
                        self.assigned(&field.expr);
                    }
                }
                syn::Expr::Tuple(target) => {
                    target.elems.iter().for_each(|each| self.assigned(each));
                }
                syn::Expr::Array(target) => {
                    target.elems.iter().for_each(|each| self.assigned(each));
                }
                // `Some(target)`: a tuple struct's fields.
                syn::Expr::Call(target) => {
                    target.args.iter().for_each(|each| self.assigned(each));
                }
                syn::Expr::Paren(target) => self.assigned(&target.expr),
                _ => {}
            }
        }

        /// Parse `matches!(expr, pat [if guard])` and visit its expression,
        /// pattern and guard so none can hide a struct pattern (#1615).
        fn visit_matches_tokens(&mut self, tokens: proc_macro2::TokenStream) {
            let parser = |input: syn::parse::ParseStream<'_>| -> syn::Result<(
                syn::Expr,
                syn::Pat,
                Option<syn::Expr>,
            )> {
                let expr: syn::Expr = input.parse()?;
                let _comma: syn::Token![,] = input.parse()?;
                let pat = syn::Pat::parse_multi_with_leading_vert(input)?;
                let guard = if input.peek(syn::Token![if]) {
                    let _if: syn::Token![if] = input.parse()?;
                    Some(input.parse::<syn::Expr>()?)
                } else {
                    None
                };
                let _ = input.parse::<Option<syn::Token![,]>>();
                Ok((expr, pat, guard))
            };
            if let Ok((expr, pat, guard)) = syn::parse::Parser::parse2(parser, tokens.clone()) {
                self.visit_expr(&expr);
                self.visit_pat(&pat);
                if let Some(guard) = guard {
                    self.visit_expr(&guard);
                }
            } else {
                self.visit_macro_tokens(tokens);
            }
        }

        /// Descend into arbitrary macro arguments (such as `debug_assert!`,
        /// `assert!`, `vec!` or custom macros) so nested `matches!` and
        /// struct patterns inside expressions, statements or groups are checked.
        fn visit_macro_tokens(&mut self, tokens: proc_macro2::TokenStream) {
            use proc_macro2::{Delimiter, TokenTree};

            let expr_list =
                syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated;
            if let Ok(exprs) = syn::parse::Parser::parse2(expr_list, tokens.clone()) {
                for expr in &exprs {
                    self.visit_expr(expr);
                }
                return;
            }
            if let Ok(stmts) = syn::parse::Parser::parse2(syn::Block::parse_within, tokens.clone())
            {
                for stmt in &stmts {
                    self.visit_stmt(stmt);
                }
                return;
            }
            if let Ok(file) = syn::parse2::<syn::File>(tokens.clone()) {
                self.visit_file(&file);
                return;
            }
            let mut trees = tokens.into_iter().peekable();
            while let Some(tree) = trees.next() {
                match tree {
                    TokenTree::Ident(ident) if self.is_matches(&ident) => {
                        let bang =
                            matches!(trees.peek(), Some(TokenTree::Punct(p)) if p.as_char() == '!');
                        if bang {
                            trees.next();
                            if let Some(TokenTree::Group(group)) = trees.next() {
                                self.visit_matches_tokens(group.stream());
                            }
                        }
                    }
                    TokenTree::Group(group) => {
                        if group.delimiter() == Delimiter::Brace
                            && let Ok(stmts) =
                                syn::parse::Parser::parse2(syn::Block::parse_within, group.stream())
                        {
                            for stmt in &stmts {
                                self.visit_stmt(stmt);
                            }
                        } else {
                            self.visit_macro_tokens(group.stream());
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    impl<'ast> Visit<'ast> for PatternFinder<'_> {
        fn visit_pat_struct(&mut self, pat: &'ast syn::PatStruct) {
            for field in &pat.fields {
                if !discarded(self.file, &pat.path, field) {
                    self.field(&pat.path, &field.member);
                }
            }
            visit::visit_pat_struct(self, pat);
        }

        fn visit_expr_assign(&mut self, assignment: &'ast syn::ExprAssign) {
            self.assigned(&assignment.left);
            visit::visit_expr_assign(self, assignment);
        }

        fn visit_macro(&mut self, mac: &'ast syn::Macro) {
            let is_matches = mac
                .path
                .segments
                .last()
                .is_some_and(|segment| self.is_matches(&segment.ident));
            if is_matches {
                self.visit_matches_tokens(mac.tokens.clone());
            } else {
                self.visit_macro_tokens(mac.tokens.clone());
            }
            visit::visit_macro(self, mac);
        }
    }

    // Real files parse directly; unit-test snippets may be bare statements
    // or expressions, which keep their exact line numbers inside a wrapper.
    let parsed = syn::parse_file(text)
        .or_else(|_| syn::parse_file(&format!("fn _snippet() {{{text}\n}}")))
        .unwrap_or_else(|error| panic!("{file} does not parse as Rust: {error}"));
    let mut names = MatchesNames(vec!["matches".to_string()]);
    names.visit_file(&parsed);
    let mut finder = PatternFinder {
        file,
        matches: names.0,
        found: Vec::new(),
    };
    finder.visit_file(&parsed);
    finder.found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn violations(text: &str) -> Vec<(usize, &'static str)> {
        violations_in("src/documentation.rs", text)
    }

    /// #1653: the documentation stage consumes only the written view.
    /// Parser inputs used as an independent oracle live in integration tests.
    #[test]
    fn documentation_reads_no_syntax() {
        let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../hgl_doc/src");
        for path in rust_files(&root) {
            let text = std::fs::read_to_string(root.join(&path)).unwrap();
            let file = format!("hgl_doc/src/{path}");
            let found = violations_in(&file, &text);
            assert!(found.is_empty(), "{file}: {found:?}");
        }
        let reader = "hgl_doc/src/view/comment.rs";
        assert!(violations_in(reader, DOC_LAYOUT).is_empty());
        assert!(!violations_in("hgl_doc/src/lib.rs", DOC_LAYOUT).is_empty());
        for code in [
            "use hgl_parser::documentation::{Comment, attached};",
            "use hgl_parser::ast::SourceFile as Input;",
            "let node = statement.syntax_node();",
            "pub use rowan as tree;",
        ] {
            assert!(!violations_in(reader, code).is_empty(), "{code}");
        }
    }

    /// What the scan of the repository reports of `file`: its violations, less the
    /// tables that its row may read.
    fn reported_in(file: &str, text: &str) -> Vec<(usize, &'static str)> {
        let mut found = violations_in(file, text);
        found.retain(|(_, word)| {
            // #1442: only a table's provider reads the raw records.
            // Syntax and the former offset joins stay forbidden there.
            !matches!(
                (row(file).as_ref(), *word),
                (
                    "hgl_program/lookup.rs",
                    "bindings"
                    | "decided"
                    | "uses"
                    // Keep the GEN-14 publication list with its keyed table
                    // when freezing and installing a core scope (#3221).
                    | "decisions"
                    | "written"
                    | "call_arguments"
                    | "annotation_slots"
                    | "contextual_type_reports"
                    | "default_type_reports"
                    | "paired_default_names"
                    | "field_name_arguments"
                    | "hidden_callables"
                    | "hidden_callable_sites"
                    | "pack_key_loops"
                    | "runtime_store_keys"
                    | "unplanned_module_patterns"
                    | "pack_branch_reports"
                    | "inferred_key_exprs"
                ) | ("read.rs", "annotation_slots")
                    | (
                        "values/env.rs" | "values/tables.rs",
                        "annotations" | "applications"
                    )
            )
        });
        found
    }

    /// #1443: discover files independently of the lists of exceptions.
    #[test]
    fn only_the_builder_reads_the_syntax_tree() {
        let files = outside_builder();
        let mut report = Vec::new();
        for reader in TABLE_READERS {
            if !files.iter().any(|(file, _)| row(file) == *reader) {
                report.push(format!("{reader}: a table reader that is not there"));
            }
        }
        for (file, path) in files {
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("{file} cannot be read: {error}"));
            for (line, word) in reported_in(&file, &text) {
                report.push(format!("{file}:{line}: {word}"));
            }
        }
        assert!(report.is_empty(), "{}", report.join("\n"));
        // #3748: a file is exempt in its own crate alone. The source views are the
        // analyser's, the builder is the lower crate's.
        for file in [
            "src/written.rs",
            "src/written/names.rs",
            "hgl_program/src/body.rs",
        ] {
            assert!(reads_syntax(file), "{file}");
        }
        for file in [
            "hgl_program/src/written.rs",
            "src/body.rs",
            "src/body/new.rs",
        ] {
            assert!(!reads_syntax(file), "{file}");
            let read = violations_in(file, "use hgl_parser::SyntaxNode;");
            assert!(!read.is_empty(), "{file}");
        }
    }

    /// #1645: include qualified calls and macro bodies. A definition is
    /// not a call.
    fn source_reads(text: &str) -> [usize; 4] {
        let mut counts = [0; 4];
        let names = [
            "retained_operand",
            "term_key_at",
            "local_binding",
            "store_binding",
        ];
        let code = tokens(text);
        for (i, pair) in code.windows(2).enumerate() {
            if pair[1].text != "(" || (i > 0 && code[i - 1].text == "fn") {
                continue;
            }
            let word = pair[0].text.trim_start_matches("r#");
            if let Some(index) = names.iter().position(|&name| name == word) {
                counts[index] += 1;
            }
        }
        counts
    }

    #[test]
    fn source_reads_match_their_rows() {
        let mut rows = std::collections::BTreeMap::from_iter(SOURCE_READS.iter().copied());
        assert_eq!(rows.len(), SOURCE_READS.len());
        let files = both_crates();
        assert!(
            files
                .iter()
                .any(|(file, _)| file == "hgl_program/src/body.rs")
        );
        let mut report = Vec::new();
        for (file, path) in files {
            let expected = rows.remove(row(&file).as_ref()).unwrap_or_default();
            let text = std::fs::read_to_string(&path).unwrap();
            let count = source_reads(&text);
            if count != expected {
                report.push(format!("{file}: {count:?}, and its row says {expected:?}"));
            }
        }
        assert!(report.is_empty(), "{}", report.join("\n"));
        assert!(rows.is_empty(), "missing readers {rows:?}");
    }

    #[test]
    fn source_reads_count_calls_only() {
        let code = r#"fn term_key_at() { use_it!(x.r#term_key_at ()); }
            Program::local_binding(x, at); x.retained_operand(role, at); // x.store_binding()
            let store_binding = "local_binding()";"#;
        assert_eq!(source_reads(code), [1, 1, 1, 0]);
    }

    /// #1645: the exact-span helpers stay gone. `operand_at` is forbidden
    /// as a call or a definition only, so the HIR field stays legal.
    #[test]
    fn exact_span_helpers_are_forbidden() {
        let file = "src/values/expressions.rs";
        assert_eq!(
            violations_in(file, "let site = typer.site_at(at);"),
            [(1, "site_at")]
        );
        assert_eq!(
            violations_in(file, "self.source_at(at).map(ungrouped)"),
            [(1, "source_at")]
        );
        assert_eq!(
            violations_in(file, "fn operand_at(&self) {}\nx.operand_at (at);"),
            [(1, "operand_at"), (2, "operand_at")]
        );
        assert_eq!(
            violations_in(file, "fn operand_at<T>(&self) {}\nx.operand_at::<T>(at);"),
            [(1, "operand_at"), (2, "operand_at")]
        );
        assert!(violations_in(file, "DeferredNegation { operand_at, .. }").is_empty());
        assert!(violations_in(file, "let operand_at = negation.operand_at;").is_empty());
        assert!(
            violations_in(
                file,
                "fn before(operand_at: usize, end: usize) -> bool { operand_at < end }"
            )
            .is_empty()
        );
        assert!(violations_in(file, "value.operand_at < end").is_empty());
        assert_eq!(
            violations_in(file, "program.declaration_operand(at)"),
            [(1, "declaration_operand")]
        );
    }

    /// #1645: the builder keeps no exact-span lookup either. Its own
    /// syntax-tree reads stay outside [`violations_in`]'s scope.
    #[test]
    fn no_file_reads_by_exact_span() {
        let files = both_crates();
        assert!(
            files
                .iter()
                .any(|(file, _)| file == "hgl_program/src/body.rs")
        );
        let mut report = Vec::new();
        for (file, path) in files {
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("{file} cannot be read: {error}"));
            for (line, word) in exact_span_reads(&tokens(&text)) {
                report.push(format!("{file}:{line}: {word}"));
            }
        }
        assert!(report.is_empty(), "{}", report.join("\n"));
        let builder = "impl BodyStore {\n    fn site_at(&self, at: Location) {}\n}";
        assert_eq!(exact_span_reads(&tokens(builder)), [(2, "site_at")]);
    }

    /// Every file outside the builder reads the written form exactly as
    /// often as its row says, and never without a row (rule 7, #1552).
    #[test]
    fn written_form_counts_match_their_rows() {
        let files: std::collections::BTreeMap<_, _> = outside_builder()
            .into_iter()
            .map(|(file, path)| (row(&file).into_owned(), path))
            .collect();
        assert_eq!(
            files.len(),
            outside_builder().len(),
            "two files share a row"
        );
        assert_ne!(row("src/resolve.rs"), row("hgl_program/src/resolve.rs"));
        let mut report = Vec::new();
        let mut rows = std::collections::BTreeMap::from_iter(WRITTEN_FORMS.iter().copied());
        assert_eq!(rows.len(), WRITTEN_FORMS.len(), "a file has two rows");
        for (file, path) in &files {
            let listed = rows.remove(file.as_str());
            if listed == Some(0) {
                report.push(format!("{file}: a row of zero; remove the row"));
            }
            let row = listed.unwrap_or_default();
            let text = std::fs::read_to_string(path)
                .unwrap_or_else(|error| panic!("{file} cannot be read: {error}"));
            let count = written_forms(&text);
            if count > row {
                report.push(format!(
                    "{file}: {count} `{WRITTEN_FORM}::` reads, above its row of {row}; \
                     select on the term, or raise the row and name the rule that \
                     judges the written form"
                ));
            } else if count < row {
                report.push(format!(
                    "{file}: {count} `{WRITTEN_FORM}::` reads, below its row of {row}; \
                     lower the row, or remove it at zero"
                ));
            }
        }
        for file in rows.keys() {
            report.push(format!("{file}: has a row and is not there"));
        }
        assert!(report.is_empty(), "{}", report.join("\n"));
    }

    #[test]
    fn token_reads_match_their_rows() {
        let predicates = token_predicates();
        let mut actual = Vec::new();
        for (file, path) in outside_builder() {
            let text = std::fs::read_to_string(&path).expect("read Rust source");
            let count = token_reads(&text, &predicates);
            if count != 0 {
                actual.push((file, count));
            }
        }
        let expected: Vec<_> = TOKEN_READS
            .iter()
            .map(|(file, n)| (file.to_string(), *n))
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn token_reads_count_methods_and_paths_in_macros() {
        let predicates = token_predicates();
        let sample = r#"inspect!(t . r#is_ref (), Site :: is_var, "x.is_fn()"); // t.is_ref()
            fn is_var() {}"#;
        assert_eq!(token_reads(sample, &predicates), 2);
        for old in ["r#is_type_form", "binder_has"] {
            assert_eq!(violations(old).len(), 1);
        }
    }

    /// No file outside the builder hides a written-form tag from the
    /// count (rule 7, #1552).
    #[test]
    fn no_file_hides_a_written_form() {
        let mut report = Vec::new();
        for (file, path) in outside_builder() {
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("{file} cannot be read: {error}"));
            for (line, what) in hidden_forms(&text) {
                report.push(format!("{file}:{line}: {what}"));
            }
        }
        assert!(report.is_empty(), "{}", report.join("\n"));
    }

    /// The count reads code and leaves comments out.
    #[test]
    fn the_count_reads_code_only() {
        assert_eq!(
            written_forms("WrittenForm::Paren | WrittenForm::Call => x,"),
            2
        );
        assert_eq!(
            written_forms("let f = WrittenForm::Paren; // WrittenForm::Call"),
            1
        );
        assert_eq!(written_forms("// WrittenForm::Paren"), 0);
        assert_eq!(written_forms("form: WrittenForm,"), 0);
        assert_eq!(written_forms("/* WrittenForm::Paren /* nested */ */ x"), 0);
        assert_eq!(written_forms(r#"let s = "WrittenForm::Paren";"#), 0);
        assert_eq!(
            written_forms(r#"let s = (b"WrittenForm::Paren", b'"'); WrittenForm::Call"#),
            1
        );
        assert_eq!(written_forms(r##"let s = r#"WrittenForm::Paren"#;"##), 0);
        assert_eq!(written_forms("let c = '\"'; WrittenForm::Paren"), 1);
        assert_eq!(
            written_forms("fn f<'a>(x: &'a WrittenForm) { WrittenForm::Paren }"),
            1
        );
    }

    /// A raw identifier and a Unicode comment are read as Rust reads
    /// them: neither hides the code after it (#1561 review).
    #[test]
    fn the_count_reads_raw_identifiers_and_unicode() {
        let text = "fn f() { let r#type = 0; }\nconst r#match: u8 = { WrittenForm::Paren; 0 };\nuse crate::body::WrittenForm as Form;";
        assert_eq!(written_forms(text), 1);
        assert_eq!(hidden_forms(text), [(3, "a rename of `WrittenForm`")]);
        let text =
            "/* café — naïve */ fn f() { WrittenForm::Paren; }\n// ünïcode\ntype F = WrittenForm;";
        assert_eq!(written_forms(text), 1);
        assert_eq!(hidden_forms(text), [(3, "an alias of `WrittenForm`")]);
        assert_eq!(
            written_forms("let s = \"é\"; let c = 'é'; WrittenForm::Paren"),
            1
        );
    }

    /// A raw identifier names the type as its plain name does, so
    /// `r#WrittenForm` is counted and guarded; a raw keyword is no
    /// keyword (#1561 review).
    #[test]
    fn the_count_reads_a_raw_written_form() {
        assert_eq!(written_forms("let f = r#WrittenForm::Paren;"), 1);
        assert_eq!(written_forms("crate::body::r#WrittenForm :: Paren"), 1);
        assert_eq!(
            hidden_forms("use crate::body::r#WrittenForm as Form;"),
            [(1, "a rename of `WrittenForm`")]
        );
        assert_eq!(
            hidden_forms("use crate::body::r#WrittenForm::Paren;"),
            [(1, "an import of a `WrittenForm` tag")]
        );
        assert!(hidden_forms("fn f() { let r#use = r#WrittenForm::Paren; }").is_empty());
    }

    /// Spacing and line breaks do not hide a read from the count.
    #[test]
    fn the_count_reads_paths_across_spacing() {
        assert_eq!(written_forms("WrittenForm :: Paren"), 1);
        assert_eq!(written_forms("WrittenForm\n    ::Paren"), 1);
        assert_eq!(written_forms("WrittenForm:: /* tag */ Paren"), 1);
        assert_eq!(written_forms("crate::body::WrittenForm::Paren"), 1);
        assert_eq!(written_forms("MyWrittenForm::Paren"), 0);
    }

    /// An import of a tag, a rename, an alias, a constant or an `impl`
    /// is found however it is spaced or grouped.
    #[test]
    fn the_check_finds_a_hidden_written_form() {
        let tag = "an import of a `WrittenForm` tag";
        let rename = "a rename of `WrittenForm`";
        assert_eq!(hidden_forms("use crate::body::WrittenForm::*;"), [(1, tag)]);
        assert_eq!(
            hidden_forms("use crate::body::WrittenForm::{Paren, Call};"),
            [(1, tag)]
        );
        assert_eq!(
            hidden_forms("use crate::body::WrittenForm::Paren;"),
            [(1, tag)]
        );
        assert_eq!(
            hidden_forms("use crate::body::{\n    Term,\n    WrittenForm :: Paren,\n};"),
            [(3, tag)]
        );
        assert_eq!(
            hidden_forms("use crate::body::WrittenForm as Form;"),
            [(1, rename)]
        );
        assert_eq!(
            hidden_forms("use crate::body::WrittenForm\n    as Form;"),
            [(1, rename)]
        );
        assert_eq!(
            hidden_forms("use crate::body::{Term, WrittenForm as Form};"),
            [(1, rename)]
        );
        assert_eq!(
            hidden_forms("type Form = crate::body::WrittenForm;"),
            [(1, "an alias of `WrittenForm`")]
        );
        assert_eq!(
            hidden_forms("const PAREN: WrittenForm = WrittenForm::Paren;"),
            [(1, "a constant naming `WrittenForm`")]
        );
        assert_eq!(
            hidden_forms("impl Trait for\nWrittenForm {}"),
            [(2, "an `impl` of `WrittenForm`")]
        );
        assert_eq!(
            hidden_forms("impl crate::body::WrittenForm { fn f(self) {} }"),
            [(1, "an `impl` of `WrittenForm`")]
        );
        assert_eq!(
            hidden_forms("#[allow(x)]\nimpl<T: Into<u8>> From<T> for r#WrittenForm {}"),
            [(2, "an `impl` of `WrittenForm`")]
        );
        // `impl Trait` and `*const T` in a type mention the type and
        // read no tag; nor does an impl for another type (#1561 review).
        assert!(hidden_forms("fn consume(_: impl Iterator<Item = WrittenForm>) {}").is_empty());
        assert!(hidden_forms("fn make() -> impl Fn(WrittenForm) -> WrittenForm { f }").is_empty());
        assert!(hidden_forms("impl From<WrittenForm> for Tag {}").is_empty());
        assert!(hidden_forms("impl Trait for Vec<WrittenForm> {}").is_empty());
        assert!(hidden_forms("fn f(p: *const WrittenForm) {}").is_empty());
        assert!(hidden_forms("struct S<const N: usize>(WrittenForm);").is_empty());
        // The self type is parsed: a `;` in a trait's arguments does not
        // end the header, and a tuple holding the type is not the type
        // (#1561 review).
        assert_eq!(
            hidden_forms(
                "impl From<[u8; 4]> for WrittenForm {\n    fn from(_: [u8; 4]) -> Self { Self::Paren }\n}"
            ),
            [(1, "an `impl` of `WrittenForm`")]
        );
        assert!(hidden_forms("impl Marker for (WrittenForm,) {}").is_empty());
        // An associated type, a trait constant with a default and a
        // macro's literal import or rename hide a tag too (#1561 review).
        assert_eq!(
            hidden_forms("impl Tags for T {\n    type Form = WrittenForm;\n}"),
            [(2, "an alias of `WrittenForm`")]
        );
        assert_eq!(
            hidden_forms("trait Tags {\n    type Form = WrittenForm;\n}"),
            [(2, "an alias of `WrittenForm`")]
        );
        assert_eq!(
            hidden_forms("trait Tags {\n    const P: WrittenForm = WrittenForm::Paren;\n}"),
            [(2, "a constant naming `WrittenForm`")]
        );
        assert!(hidden_forms("trait Tags { const P: WrittenForm; }").is_empty());
        assert_eq!(
            hidden_forms(
                "macro_rules! tags {\n    () => { use crate::body::WrittenForm as F; };\n}"
            ),
            [(2, "a rename of `WrittenForm`")]
        );
        assert_eq!(
            hidden_forms("macro_rules! tags {\n    () => { use crate::body::WrittenForm::*; };\n}"),
            [(2, "an import of a `WrittenForm` tag")]
        );
        // #1592(b): review holds rule 7 for aliases in macro bodies.
        for ty in ["WrittenForm", "(WrittenForm)", "fn() -> WrittenForm", "$t"] {
            let text = format!("macro_rules! tags {{ ($t:ty) => {{ type F = {ty}; }} }}");
            assert!(hidden_forms(&text).is_empty());
        }
        assert_eq!(written_forms("tags! { WrittenForm::Paren }"), 1);
        assert!(
            hidden_forms("fn f(x: WrittenForm) -> bool { matches!(x, WrittenForm::Paren) }")
                .is_empty()
        );
        assert_eq!(
            hidden_forms("fn f() {\n    impl Trait for (WrittenForm) {}\n}"),
            [(2, "an `impl` of `WrittenForm`")]
        );
        assert_eq!(
            hidden_forms("impl T { const P: &[WrittenForm] = &[]; }"),
            [(1, "a constant naming `WrittenForm`")]
        );
        assert!(hidden_forms("use crate::body::{Term, WrittenForm};").is_empty());
        assert!(
            hidden_forms("fn f(form: WrittenForm) -> bool { form == WrittenForm::Paren }")
                .is_empty()
        );
        assert!(hidden_forms("const fn f() -> WrittenForm { WrittenForm::Paren }").is_empty());
        assert!(hidden_forms("// use crate::body::WrittenForm::*;").is_empty());
        assert!(
            hidden_forms("fn name(self) -> &'static str { x }\nfn f() -> WrittenForm { y }")
                .is_empty()
        );
    }

    /// #1553: the check covers both generations of tables, including
    /// line breaks and raw identifiers. Publication and rollback stay legal.
    #[test]
    fn converted_readers_must_use_lexical_lookups() {
        for table in FORBIDDEN_TABLES {
            assert_eq!(
                violations(&format!("let alias = &self.env.{table};")),
                [(1, *table)]
            );
            for access in ["[key]", ".get(&key)", ".contains_key(&key)", ".iter()"] {
                let text = format!("env.\n r#{table} /* split */ {access}");
                assert_eq!(violations(&text), [(2, *table)], "{text}");
            }
        }
        assert!(violations("crate::lookup::binding_of(&self.bindings, owner, used)").is_empty());
        assert_eq!(violations("modules.flat_map(|m| &m.uses)"), [(1, "uses")]);
        assert_eq!(violations("bindings.get(&key)"), [(1, "bindings")]);
        assert_eq!(
            violations("let table = &module.bindings; table.get(&key)"),
            [(1, "bindings")]
        );
        assert_eq!(
            violations("for (key, choice) in &module.decided {}"),
            [(1, "decided")]
        );
        assert!(
            violations("self.bindings.insert(key, value); self.decided.insert(key, choice);")
                .is_empty()
        );
        assert_eq!(
            violations("self.binding_at(file, start)"),
            [(1, "binding_at")]
        );
        assert!(violations("module.decided(owner, used); module.bindings = bindings;").is_empty());
        assert!(violations("self.written.truncate(n); self.calls.push(call);").is_empty());
        assert!(violations("// module.uses.iter()\nlet s = \"calls.get(x)\";").is_empty());
    }

    /// #1553: Env already stores references. A field read can copy one
    /// without a borrow token, and a mutable borrow can also iterate.
    #[test]
    fn converted_readers_cannot_alias_lexical_tables() {
        for table in FORBIDDEN_TABLES {
            for access in [
                "for ty in &mut module.TABLE { consume(ty); }",
                "let table = self.env.TABLE; table.get(&key)",
                "let alias = &mut self.env.r#TABLE;",
            ] {
                let text = access.replace("TABLE", table);
                assert_eq!(violations(&text), [(1, *table)], "{text}");
            }
        }
        assert!(violations("module.written = written; module.call_arguments = calls;").is_empty());
        assert!(violations("let n = self.written.len(); self.written.truncate(n);").is_empty());
        assert!(violations("let n = self.calls.len(); self.calls.truncate(n);").is_empty());
    }

    /// #1615: `len` and `truncate` are restricted to the producer's rollback
    /// buffers (`written` and `calls`); other tables reject them.
    #[test]
    fn rollback_methods_only_pass_for_written_and_calls() {
        assert_eq!(
            violations("let n = module.decisions.len();"),
            [(1, "decisions")]
        );
        assert_eq!(violations("module.uses.truncate(0);"), [(1, "uses")]);
        assert_eq!(
            violations("let n = module.bindings.len();"),
            [(1, "bindings")]
        );
        assert_eq!(
            violations("module.pack_key_loops.len();"),
            [(1, "pack_key_loops")]
        );
        assert!(violations("let n = self.written.len(); self.written.truncate(n);").is_empty());
        assert!(violations("let n = self.calls.len(); self.calls.truncate(n);").is_empty());
    }

    /// #1615, #1644: struct patterns (named, shorthand, borrowed, nested,
    /// raw identifiers and `matches!`) cannot extract lexical tables.
    /// Producer buffer destructures and `EnumOf { written, .. }` stay legal.
    #[test]
    fn converted_readers_cannot_destructure_lexical_tables() {
        for table in FORBIDDEN_TABLES {
            for pattern in [
                "let Module { TABLE: table, .. } = module; table.get(&key);",
                "let Module { TABLE, .. } = module;",
                "let &Module { ref TABLE, .. } = module;",
                "let Module { r#TABLE: t, .. } = module;",
                "if let Some(crate::Module { TABLE: t, .. }) = opt {}",
                "fn read(Module { TABLE, .. }: &Module) {}",
                "let _ = matches!(module, Module { TABLE: _, .. });",
                "let _ = std::matches!(module, Module { TABLE: t, .. } if t.contains_key(&key));",
                "let _ = core::matches!(module, Module { TABLE: t, .. });",
                "debug_assert!(matches!(module, Module { TABLE: t, .. }));",
                "debug_assert!(std::matches!(module, Module { TABLE: t, .. } if t.is_empty()));",
                "let _ = matches!({ let Module { TABLE: t, .. } = module; t.is_empty() }, true);",
                "let _ = matches!(flag, true if { let Module { TABLE: t, .. } = module; t.is_empty() });",
                "custom_macro!(tag => std::matches!(module, Module { TABLE: t, .. }));",
                "custom_macro!(tag => { let Module { TABLE: t, .. } = module; t.is_empty() });",
                "use std::matches as selected; let _ = selected!(r, Ok(Module { TABLE: t, .. }) if t.is_empty());",
                "use std::{matches as selected}; debug_assert!(selected!(r, Ok(Module { TABLE: t, .. })));",
                "let t; Module { TABLE: t, .. } = r.unwrap(); let _ = t.is_empty();",
                "let (a, t); (a, Some(Module { TABLE: t, .. })) = r; let _ = t.is_empty();",
            ] {
                let text = pattern.replace("TABLE", table);
                assert_eq!(violations(&text), [(1, *table)], "{text}");
            }
        }
        assert_eq!(
            violations(
                "let _ = std::matches!(module, Module { bindings: t, .. } if { let Module { calls: c, .. } = module; t.len() == c.len() });"
            ),
            [(1, "bindings"), (1, "calls")]
        );
        // Making a value takes no table out of one, on the right of an
        // assignment too.
        for made in [
            "let m = Module { bindings: t };",
            "m = Module { bindings: t };",
            "m.at(Module { bindings: t }).x = 1;",
        ] {
            assert!(violations(made).is_empty(), "{made}");
        }
        // Producer buffer destructures stay legal only in their own files.
        assert!(
            violations_in(
                "src/read.rs",
                "let Reader { written, calls, field_name_arguments, paired_default_names, .. } = reader;"
            )
            .is_empty()
        );
        assert_eq!(
            violations_in(
                "src/values/expressions.rs",
                "let Reader { written, .. } = reader;"
            ),
            [(1, "written")]
        );
        assert_eq!(
            violations_in("src/read.rs", "let Reader { bindings, .. } = reader;"),
            [(1, "bindings")]
        );
        assert!(
            violations_in(
                "hgl_program/src/resolve.rs",
                "let Resolver { uses, decisions, bindings, pack_key_loops, decided, hidden_callables, hidden_callable_sites, contextual_type_reports, default_type_reports, .. } = resolver;"
            )
            .is_empty()
        );
        assert_eq!(
            violations_in(
                "src/values/expressions.rs",
                "let Resolver { bindings, .. } = resolver;"
            ),
            [(1, "bindings")]
        );
        // `EnumOf { written, .. }` is an enum's written name, not a table.
        assert!(
            violations_in(
                "src/constant.rs",
                "if let Some(EnumOf { written, .. }) = of {}"
            )
            .is_empty()
        );
        assert!(
            violations_in(
                "src/type_values.rs",
                "if let Some(crate::EnumOf { written, .. }) = of {}"
            )
            .is_empty()
        );
        assert_eq!(
            violations_in(
                "src/constant.rs",
                "if let Some(EnumOf { bindings, .. }) = of {}"
            ),
            [(1, "bindings")]
        );
    }

    /// #5629: `apart.rs` names each field of `Program`. It may discard a table
    /// there, and not read one. Asked of the scan's own filter, which once let
    /// each read of four tables pass.
    #[test]
    fn a_reading_apart_only_discards_tables() {
        let apart = "hgl_program/src/apart.rs";
        for table in FORBIDDEN_TABLES {
            let discards = format!("let Program {{ journal, {table}: _, .. }} = self;");
            assert!(reported_in(apart, &discards).is_empty(), "{table}");
            let elsewhere = reported_in("src/values/expressions.rs", &discards);
            assert_eq!(elsewhere, [(1, *table)]);
            for read in [
                "let keys = &self.TABLE;",
                "let Program { TABLE, .. } = self;",
                "let Program { TABLE: keys, .. } = self;",
                "let Program { TABLE: _, .. } = self; let keys = &self.TABLE;",
                "let Module { TABLE: _, .. } = module;",
                // An `insert` gives the entry it replaces (#5733).
                "let old = p.TABLE.insert((0, 0), Vec::new());",
                "return p.TABLE.insert((0, 0), Vec::new());",
                "drop(p.TABLE.insert((0, 0), Vec::new()));",
                "p.TABLE.insert((0, 0), Vec::new()).unwrap();",
                "{ p.TABLE.insert((0, 0), Vec::new()) }",
                "let old = (p).TABLE.insert((0, 0), Vec::new());",
                "return (p).TABLE.insert((0, 0), Vec::new());",
                "drop((p).TABLE.insert((0, 0), Vec::new()));",
                // A `}` before the receiver's group or index ends no statement here.
                "let old = { programs }[at].TABLE.insert((0, 0), Vec::new());",
                "let old = { part }(p).TABLE.insert((0, 0), Vec::new());",
                "let old = if on { a } else { b }[at].TABLE.insert((0, 0), Vec::new());",
                "let old = p.TABLE.r#insert((0, 0), Vec::new());",
            ] {
                let text = read.replace("TABLE", table);
                assert_eq!(reported_in(apart, &text), [(1, *table)], "{text}");
            }
            for write in [
                "let k = (0, 0); p.TABLE.insert(k, made(k));",
                "(p).TABLE.insert((0, 0), Vec::new());",
                "let k = (0, 0); (*p).TABLE.insert(k, made(k));",
                "if on { stop(); } ((p).inner).TABLE.insert((0, 0), Vec::new());",
                "p.part(0)[at].TABLE.insert((0, 0), Vec::new());",
                "if on { stop(); } [p][0].TABLE.insert((0, 0), Vec::new());",
                "let k = (0, 0);\n    p\n        .TABLE\n        .insert(k, made(k));",
                "p.TABLE.r#insert((0, 0), Vec::new());",
                "p.r#TABLE.r#insert((0, 0), Vec::new());",
            ] {
                let write = write.replace("TABLE", table);
                assert!(reported_in(apart, &write).is_empty(), "{write}");
            }
        }
    }

    /// #1958: the pass order may name `ParsedFile` only on its entry
    /// points' lines, and reads no tree field of one.
    #[test]
    fn pipeline_names_parsed_files_only_in_its_entry_points() {
        for line in ENTRIES {
            // A signature line opens a body; close it so the text lexes.
            let text = if line.ends_with('{') {
                format!("{line}\n}}")
            } else {
                line.to_string()
            };
            assert!(violations_in(PIPELINE, &text).is_empty(), "{line}");
            // A listed table reader: these lines alone do not parse as a file.
            assert!(
                !violations_in("src/typed_dump.rs", &text).is_empty(),
                "{line}"
            );
        }
        for text in [
            "fn peek(file: &ParsedFile) {}",
            "use crate::{ParsedFile, Program};",
            "let token = files[0].root.first_token();",
            "let example = file.examples[0].test.clone();",
        ] {
            assert!(!violations_in(PIPELINE, text).is_empty(), "{text}");
        }
        assert!(violations_in(PIPELINE, "let omitted = file.omit.as_slice();").is_empty());
    }

    /// UNIT-11: only core's own reader may parse, on its exact lines,
    /// and each of those lines is still there.
    #[test]
    fn core_is_parsed_on_exact_lines_of_its_own_file() {
        let text = include_str!("../core_base.rs");
        for line in CORE_PARSING {
            assert!(text.lines().any(|code| code.trim() == *line), "{line}");
        }
        for file in ["src/new.rs", "hgl_program/src/core_base.rs", PIPELINE] {
            assert!(!violations_in(file, text).is_empty(), "{file}");
        }
        for text in [
            "use hgl_parser::ast::FnDecl;",
            "fn peek(file: &ParsedFile) {}",
            "let root = tree.syntax();",
        ] {
            assert!(!violations_in(CORE_BASE, text).is_empty(), "{text}");
        }
    }

    /// #1443: exemptions are scoped to files and lines. Token matching
    /// includes aliases, re-exports, raw identifiers and inferred inputs.
    #[test]
    fn parser_exceptions_are_local_to_the_input_adapter() {
        for line in PARSING.iter().filter(|line| line.starts_with("use ")) {
            assert!(violations_in(COMMON, line).is_empty());
            for file in [
                "tests/analyser/new.rs",
                "hgl_program/tests/analyser/common/mod.rs",
            ] {
                assert!(!violations_in(file, line).is_empty(), "{file}");
            }
        }
        for line in STACK {
            assert!(violations_in("tests/new.rs", line).is_empty());
            for file in [PIPELINE, "hgl_program/tests/new.rs"] {
                assert!(!violations_in(file, line).is_empty(), "{file}");
            }
        }
        for text in [
            "pub use r#hgl_parser as p;",
            "extern crate rowan as green;",
            "pub use hgl_parser :: ast :: *;",
            "use hgl_parser::documentation::Comment;",
            "let s = \"//\"; use r#rowan as r;",
            "let token = input . r#root.first_token();",
            "let _ = core.attach(id).root.first_token();",
            "let example = input.examples[0].test.clone();",
            "let node = test.syntax_node();",
        ] {
            for file in ["tests/new.rs", "hgl_program/tests/new.rs"] {
                assert!(!violations_in(file, text).is_empty(), "{file}: {text}");
            }
        }
        for text in [
            "tree.syntax().text()",
            "let alias = parsed_root;",
            "let read = parse;",
        ] {
            assert!(!violations_in(COMMON, text).is_empty(), "{text}");
        }
    }

    /// The check finds what it looks for: a name, a path and a renamed
    /// import, and not a longer name or a comment.
    #[test]
    fn the_check_finds_a_syntax_read() {
        assert_eq!(violations("let node: SyntaxNode = x;"), [(1, "SyntaxNode")]);
        assert_eq!(
            violations("use hgl_parser::ast::Item as Thing;"),
            [(1, "hgl_parser")]
        );
        assert_eq!(
            violations("let s = declaration.syntax.span();"),
            [(1, ".syntax")]
        );
        assert_eq!(violations("use crate::syntax::child;"), [(1, "syntax::")]);
        assert_eq!(
            violations("let used = tree.bridge.use_of(owner, &node);"),
            [(1, "use_of")]
        );
        for reader in [
            "dispatch_node",
            "dispatch_list",
            "dispatch_name",
            "call_callee",
        ] {
            assert_eq!(
                violations(&format!("let inferred = {reader}(input);")),
                [(1, reader)]
            );
        }
        // The bridge's and the mixed typer's node readers are found as
        // tokens, called as methods or by path, across spaces and lines
        // (#1554 review).
        assert_eq!(
            violations(
                "let site = crate::body::Site { owner, origin: store.owner(owner).at };\n\
                 let node = Bridge::node_of_site(bridge, site).unwrap();"
            ),
            [(2, "node_of_site")]
        );
        assert_eq!(
            violations("let node = bridge\n    .node_of_site\n    (site);"),
            [(2, "node_of_site")]
        );
        assert_eq!(
            violations("let node = Typer::written_node(self, site);"),
            [(1, "written_node")]
        );
        assert_eq!(
            violations("let node = self . node_at (at);"),
            [(1, "node_at")]
        );
        assert_eq!(
            violations("let at = <Typer<'_>>::syntax_of(self, expression);"),
            [(1, "syntax_of")]
        );
        assert_eq!(
            violations("fn declare(inputs: &[crate::ParsedFile]) {}"),
            [(1, "ParsedFile")]
        );
        // The former handle accessor stays forbidden however it is called
        // (#1554 review).
        let reader = "syntax_node";
        assert_eq!(
            violations("let node = entries.pop().unwrap().1.syntax_node();"),
            [(1, reader)]
        );
        assert_eq!(
            violations(
                "let Declaration { syntax: handle, .. } = d;\nhandle.syntax_node().descendants();"
            ),
            [(2, reader)]
        );
        assert_eq!(
            violations(
                "let node = crate::body::ParseHandle::syntax_node(&module.instantiations[0].1);"
            ),
            [(1, reader)]
        );
        assert_eq!(
            violations("let node = ParseHandle::<SourceFile>::syntax_node(&file.syntax);"),
            [(1, ".syntax"), (1, reader)]
        );
        assert_eq!(
            violations("let node = handle.syntax_node ();"),
            [(1, reader)]
        );
        assert_eq!(
            violations("let node = handle\n    .syntax_node\n    ();"),
            [(2, reader)]
        );
        assert_eq!(
            violations("let node = handle.r#syntax_node();"),
            [(1, reader)]
        );
        assert_eq!(
            violations("let open = ParseHandle::syntax_node;\nlet node = open(&h);"),
            [(1, reader)]
        );
        // The line check reads up to the first `//`, even one in a
        // string; the token check reads the whole line.
        assert_eq!(
            violations("let url = \"a//b\"; let node = handle.syntax_node();"),
            [(1, reader)]
        );
        assert!(violations("let s = \"syntax_node\"; /* syntax_node */").is_empty());
        assert!(violations("let syntax_free = MySyntaxNodes;").is_empty());
        assert!(violations("// SyntaxNode in a comment").is_empty());
        assert!(violations("use hgl_parser::documentation::Comment;").is_empty());
    }
}
