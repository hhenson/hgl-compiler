//! Lowering of declarations to descriptors and roots, and of a file's
//! module line and imports to its header.
//!
//! A descriptor holds what a declaration declares: its name, modifiers,
//! annotations and binders. Every written type, default, requirement and
//! body is a root, lowered in written order, so roots come in slot order
//! and terms in first-visit preorder.

use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode, SyntaxToken};
use hgl_source::Span;

use super::super::origin::{TokenRole, TokenSite};
use super::super::owner::ForbiddenWord;
use super::super::owner::{
    FileHeader, ImportDescriptor, ModuleHeader, OwnerRole, PropertyClause, RecoveredEntry, Slot,
};
use super::super::terms::{Binder, Literal, Passing, Policy, Use};
use super::{Kids, Lower, glued_assign, tokens};

/// The role of an owner node.
pub(super) fn role(node: &SyntaxNode) -> OwnerRole {
    use SyntaxKind as K;
    match node.kind() {
        K::NativeFnDecl => OwnerRole::NativeFunction,
        K::OperatorDecl => OwnerRole::Operator,
        K::StructDecl => OwnerRole::Struct,
        K::EnumDecl => OwnerRole::Enum,
        K::NativeTypeDecl => OwnerRole::NativeType,
        K::ConstantDecl => OwnerRole::Constant,
        K::InterfaceDecl => OwnerRole::Interface,
        K::AdaptorDecl => OwnerRole::Adaptor,
        K::NativeAdaptorDecl => OwnerRole::NativeAdaptor,
        K::BindStmt => OwnerRole::Bind,
        K::ErrorCodesDecl => OwnerRole::ErrorCodes,
        K::InstantiateDecl => OwnerRole::Instantiate,
        K::TestDecl => OwnerRole::Test,
        K::TestContext => OwnerRole::TestContext,
        K::RunStmt => OwnerRole::RunItem,
        K::StoreStmt => OwnerRole::StoreItem,
        _ => OwnerRole::Function,
    }
}

/// Reads a file's module line and `use` lines from its header origins.
/// The module line is the file's first, as `SourceFile::module_decl` and
/// `application_decl` find it: a `module` line before an `application`
/// one (UNIT-1, UNIT-14).
pub(super) fn header(header: &mut FileHeader, nodes: &[SyntaxNode], omit: &[Span]) {
    use hgl_parser::ast::{AstNode, ModuleDecl, ModulePath, UseDecl};
    let origin = |node: &SyntaxNode| {
        nodes
            .iter()
            .position(|each| each == node)
            .map(|index| super::super::origin::OriginId(index as u32))
    };
    let root = nodes
        .first()
        .filter(|root| root.kind() == SyntaxKind::SourceFile);
    let line = root.and_then(|root| {
        let lines = || root.children();
        lines()
            .find(|kid| kid.kind() == SyntaxKind::ModuleDecl)
            .or_else(|| lines().find(|kid| kid.kind() == SyntaxKind::ApplicationDecl))
    });
    if let Some(node) = line
        && let Some(at) = origin(&node)
    {
        let application = node.kind() == SyntaxKind::ApplicationDecl;
        let path = node
            .children()
            .find_map(ModulePath::cast)
            .filter(ModulePath::is_complete)
            .map(|path| path.syntax().clone());
        let part = ModuleDecl::cast(node.clone())
            .and_then(|module| module.part())
            .filter(|_| !application)
            .map(|token| TokenSite::of(&token));
        let has_part_keyword = !application
            && node
                .children_with_tokens()
                .filter_map(|element| element.into_token())
                .any(|token| token.kind() == SyntaxKind::KwPart);
        header.module = Some(ModuleHeader {
            application,
            path: path.as_ref().map(path_words).unwrap_or_default(),
            missing_part: has_part_keyword && part.is_none(),
            part,
            at,
            path_at: path.as_ref().and_then(origin),
        });
    }
    for (index, node) in nodes.iter().enumerate() {
        let at = super::super::origin::OriginId(index as u32);
        let Some(import) = UseDecl::cast(node.clone()) else {
            continue;
        };
        let path = import.path().map(|path| path.syntax().clone());
        let names = import
            .import_set()
            .map(|set| set.names().map(|token| TokenSite::of(&token)).collect())
            .unwrap_or_default();
        header.imports.push(ImportDescriptor {
            path: path.as_ref().map(path_words).unwrap_or_default(),
            names,
            alias: import.alias().map(|token| TokenSite::of(&token)),
            omitted: omit.contains(&node.span()),
            at,
            path_at: path.as_ref().and_then(origin),
            first_token: match node.first_token() {
                Some(token) => token.span(),
                None => Span::empty(node.span().start),
            },
        });
    }
}

/// The words of a module path, without its dots.
fn path_words(path: &SyntaxNode) -> Vec<TokenSite> {
    tokens(path)
        .filter(|token| token.kind() != SyntaxKind::Dot)
        .map(|token| TokenSite::of(&token))
        .collect()
}

/// Lowers an owner's node: its descriptor, roots and terms.
pub(super) fn owner(lower: &mut Lower<'_>, root: &SyntaxNode) {
    use SyntaxKind as K;
    let site = lower.origin(root);
    lower.body.at = site;
    let mut kids = Kids::of(root);
    lower.descriptor_words(root);
    lower.item_words(root);
    for annotation in
        kids.all(|kid| matches!(kid.kind(), K::WarningAnnotation | K::TimeoutAnnotation))
    {
        let at = lower.origin(&annotation);
        // `@timeout(…)`: the word after `@` names the annotation's form.
        if let Some(word) = tokens(&annotation).find(|token| token.kind() == K::Ident) {
            lower.retag(at, word.span(), TokenRole::Keyword);
        }
        lower.body.declaration.annotations.push(at);
    }
    match root.kind() {
        K::FnDecl
        | K::NativeFnDecl
        | K::OperatorDecl
        | K::InterfaceDecl
        | K::AdaptorDecl
        | K::NativeAdaptorDecl => {
            lower.callable(root, &mut kids);
        }
        K::StructDecl => {
            if let Some(generics) = kids.kind(K::GenericParams) {
                lower.generics(&generics);
            }
            if let Some(bases) = kids.kind(K::StructBases) {
                let bases: Vec<SyntaxNode> = bases.children().collect();
                for (index, base) in bases.iter().enumerate() {
                    let root = lower.lower(base);
                    lower.root(Slot::Base(index as u32), root);
                }
            }
            // GEN-3: a generic struct's requirements.
            if let Some(requires) = kids.kind(K::RequiresClause) {
                let requires = lower.lower(&requires);
                lower.root(Slot::Requires, requires);
            }
            let members = kids.all(|kid| kid.kind() == K::StructMember);
            for member in members {
                lower.member(&member, Policy::Field);
            }
        }
        K::EnumDecl => {
            let members = kids.all(|kid| kid.kind() == K::EnumMember);
            for member in members {
                lower.member(&member, Policy::Member);
            }
        }
        K::NativeTypeDecl => {
            let members = kids.all(|kid| kid.kind() == K::NativeProperty);
            for member in members {
                lower.member(&member, Policy::Property);
            }
        }
        K::ConstantDecl => {
            let equals = tokens(root)
                .find(|token| token.kind() == K::Eq)
                .map_or(u32::MAX, |token| token.span().start);
            if let Some(ty) = kids.take(|kid| kid.span().end <= equals) {
                let ty = lower.lower(&ty);
                lower.root(Slot::Type, ty);
            }
            let value = match kids.take(|_| true) {
                Some(value) => lower.lower(&value),
                None => lower.missing(root, root.span().end),
            };
            lower.root(Slot::Value, value);
        }
        K::ErrorCodesDecl => {
            // ERR-16: each code a string atom at its own origin.
            let codes = kids.all(|kid| kid.kind() == K::ErrorCode);
            for (index, code) in codes.iter().enumerate() {
                let at = lower.origin(code);
                let root = match tokens(code).find(|token| token.kind() == K::Str) {
                    Some(text) => lower.atom(Literal::String(text.text().into()), at),
                    None => lower.missing(code, code.span().end),
                };
                lower.record(code, root);
                lower.root(Slot::ErrorCode(index as u32), root);
            }
        }
        K::InstantiateDecl => {
            let items = kids.all(|kid| kid.kind() == K::Instantiation);
            for (index, item) in items.iter().enumerate() {
                let root = lower.lower(item);
                lower.root(Slot::Instantiation(index as u32), root);
            }
        }
        K::TestDecl => {
            let body = match kids.kind(K::Block) {
                Some(body) => lower.lower(&body),
                None => lower.missing(root, root.span().end),
            };
            lower.root(Slot::Body, body);
        }
        K::BindStmt => {
            // SVC-11: `bind` is a name with a meaning only here (LEX-10).
            if let Some(word) = tokens(root).find(|token| token.kind() == K::Ident) {
                lower.retag(site, word.span(), TokenRole::Keyword);
            }
            let body = lower.bind(root, &mut kids);
            lower.root(Slot::Body, body);
        }
        K::RunStmt | K::StoreStmt => {
            let body = match kids.take(|_| true) {
                Some(body) => lower.lower(&body),
                None => lower.missing(root, root.span().end),
            };
            lower.note_wrapped(site, body);
            lower.root(Slot::Body, body);
        }
        _ => {}
    }
    // What the declaration's grammar has no place for keeps its readable
    // children, under a recovered root.
    let rest: Vec<SyntaxNode> = kids.rest().filter(|kid| !lower.is_owner(kid)).collect();
    if !rest.is_empty() {
        let gap = lower.recovered(root, None, &rest);
        lower.root(Slot::Recovered, gap);
    }
}

impl Lower<'_> {
    /// Adds a root.
    fn root(&mut self, slot: Slot, root: Use) {
        self.body.roots.push((slot, root));
    }

    /// The declaration's own words: its name and modifiers, with their
    /// roles.
    fn descriptor_words(&mut self, root: &SyntaxNode) {
        use SyntaxKind as K;
        let site = self.origin(root);
        let words: Vec<SyntaxToken> = tokens(root).collect();
        // `errors { … }` (ERR-16): its word is the form's, and it has no
        // name.
        if root.kind() == K::ErrorCodesDecl {
            if let Some(word) = words.iter().find(|word| word.kind() == K::Ident) {
                self.retag(site, word.span(), TokenRole::Keyword);
            }
            return;
        }
        // GEN-39a, MESH-1: the contextual word occupies the function keyword's slot.
        use hgl_parser::ast::{AstNode, FnDecl};
        if let Some(function) = FnDecl::cast(root.clone()) {
            self.body.declaration.dispatch = function.is_dispatch();
            self.body.declaration.mesh = function.is_mesh();
        }
        // The keyword that the name follows, where the form has one.
        let keyword = match root.kind() {
            K::FnDecl if self.body.declaration.dispatch || self.body.declaration.mesh => {
                Some(K::Ident)
            }
            K::FnDecl | K::NativeFnDecl => Some(K::KwFn),
            K::OperatorDecl => Some(K::KwOperator),
            K::StructDecl => Some(K::KwStruct),
            K::EnumDecl => Some(K::KwEnum),
            K::TestDecl => Some(K::KwTest),
            _ => None,
        };
        let name = match root.kind() {
            // `native type Name`, `native adaptor name`: both words are
            // identifiers (LEX-10).
            K::NativeTypeDecl | K::NativeAdaptorDecl => {
                words.iter().filter(|word| word.kind() == K::Ident).nth(2)
            }
            // A `bind` declares no name.
            K::BindStmt => None,
            // `const name`: `const` is an identifier.
            K::ConstantDecl => words.iter().filter(|word| word.kind() == K::Ident).nth(1),
            // `feed name`, `adaptor name`: the word before the name is
            // an identifier too (LEX-10).
            K::InterfaceDecl | K::AdaptorDecl => {
                words.iter().filter(|word| word.kind() == K::Ident).nth(1)
            }
            // `integration_test name`.
            K::TestDecl if !words.iter().any(|word| word.kind() == K::KwTest) => {
                words.iter().filter(|word| word.kind() == K::Ident).nth(1)
            }
            _ => keyword.and_then(|keyword| {
                words
                    .iter()
                    .skip_while(|word| word.kind() != keyword)
                    .nth(1)
                    .filter(|word| word.kind() == K::Ident)
            }),
        };
        let name = name.cloned();
        let before = name.as_ref().map_or(u32::MAX, |name| name.span().start);
        for word in &words {
            if word.span().start >= before {
                break;
            }
            let modifier = matches!(word.kind(), K::KwExport | K::KwAbstract | K::KwImpl)
                || word.kind() == K::Ident;
            if modifier {
                self.body.declaration.abstract_struct |= word.kind() == K::KwAbstract;
                self.retag(site, word.span(), TokenRole::Modifier);
                self.body.declaration.modifiers.push(TokenSite::of(word));
            }
        }
        if let Some(name) = &name {
            self.retag(site, name.span(), TokenRole::Name);
        }
        self.body.declaration.name = name.as_ref().map(TokenSite::of);
    }

    /// The words the parser's item reads give the declaration: its name,
    /// `export`, `const` and `impl`, and a test's integration word and
    /// timeout. The parser's AST decides these, so the descriptor and the
    /// item agree on every tree, a recovered one included.
    fn item_words(&mut self, root: &SyntaxNode) {
        use hgl_parser::ast::Item;
        let Some(item) = Item::cast(root.clone()) else {
            return;
        };
        let declaration = &mut self.body.declaration;
        let site = |token: SyntaxToken| TokenSite::of(&token);
        let (name, export) = match &item {
            Item::Function(function) => {
                declaration.constant = function.is_const();
                declaration.implementation = function.is_impl();
                (function.name(), function.export())
            }
            Item::NativeFunction(function) => {
                declaration.constant = function.is_const();
                declaration.implementation = function.is_impl();
                (function.name(), function.export())
            }
            Item::Struct(item) => (item.name(), item.export()),
            Item::Enum(item) => (item.name(), item.export()),
            Item::Operator(item) => (item.name(), item.export()),
            Item::NativeType(item) => (item.name(), item.export()),
            Item::Constant(item) => (item.name(), item.export()),
            Item::Interface(item) => (item.name(), item.export()),
            Item::Adaptor(item) => (item.name(), item.export()),
            Item::NativeAdaptor(item) => (item.name(), item.export()),
            Item::Test(test) => {
                declaration.integration = test.is_integration();
                declaration.timeout = test.timeout().map(site);
                (test.name(), None)
            }
            _ => return,
        };
        declaration.name = name.map(site);
        declaration.export = export.map(site);
    }

    /// A function's, a native function's, an operator's, an interface's
    /// or an adaptor's signature, requirements, properties and body, in
    /// written order. An interface has no body (SVC-2), and an adaptor
    /// writes what it serves where a function writes its parameters
    /// (SVC-10).
    fn callable(&mut self, root: &SyntaxNode, kids: &mut Kids) {
        use SyntaxKind as K;
        if let Some(generics) = kids.kind(K::GenericParams) {
            self.generics(&generics);
        }
        if let Some(config) = kids.kind(K::ConfigParamList) {
            self.parameters(&config, Policy::Configuration);
            for entry in config
                .children()
                .filter(|entry| entry.kind() == K::OrderStatement)
            {
                let first = self.body.declaration.order_statements.is_empty();
                if let Some(word) = tokens(&entry).find(|token| token.kind() == K::Ident) {
                    self.body
                        .declaration
                        .order_statements
                        .push(TokenSite::of(&word));
                }
                if first
                    && let Some(condition) = entry
                        .children()
                        .find(|node| node.kind() == K::RequiresClause)
                {
                    let condition = self.lower(&condition);
                    self.root(Slot::OrderCondition, condition);
                }
            }
        }
        if let Some(params) = kids.kind(K::ParamList) {
            self.parameters(&params, Policy::Parameter);
        }
        if let Some(result) = kids.kind(K::ReturnType) {
            self.body.declaration.reference_result =
                tokens(&result).any(|token| token.kind() == K::KwRef);
            self.body.declaration.result_at = Some(self.origin(&result));
            let result = self.lower(&result);
            self.root(Slot::Result, result);
        }
        if root.kind() == K::InterfaceDecl {
            self.body.declaration.unread_shape = root.children().any(|part| match part.kind() {
                K::ConfigParamList | K::ParamList => {
                    part.children().any(|entry| entry.kind() == K::Error)
                }
                K::ReturnType => part.children().next().is_none(),
                _ => false,
            });
        }
        if let Some(serves) = kids.kind(K::ServesClause) {
            self.serves(&serves);
        }
        if let Some(requires) = kids.kind(K::RequiresClause) {
            let requires = self.lower(&requires);
            self.root(Slot::Requires, requires);
        }
        // FN-20: any number of `expect` lines, in the order written. The
        // parser reads one on an operator's or a native declaration only
        // to report it; the analyser has none to read there.
        let clauses = kids.all(|kid| kid.kind() == K::ExpectClause);
        if root.kind() == K::FnDecl {
            for (index, clause) in clauses.iter().enumerate() {
                self.expect_clause(index as u32, clause);
            }
        }
        // GEN-9: an operator may write several clauses, one per domain.
        for properties in kids.all(|kid| kid.kind() == K::OperatorProperties) {
            self.properties(&properties);
        }
        if let Some(contract) = kids.kind(K::NativeContractBody) {
            let contract = self.lower(&contract);
            self.root(Slot::Contract, contract);
        }
        if matches!(root.kind(), K::FnDecl | K::AdaptorDecl) {
            let body = match kids.take(|kid| matches!(kid.kind(), K::ArrowBody | K::Block)) {
                Some(body) => self.lower(&body),
                // GEN-39a: absence of a default is a complete declaration.
                None if self.body.declaration.dispatch || self.body.declaration.mesh => return,
                None => self.missing(root, root.span().end),
            };
            self.root(Slot::Body, body);
        }
    }

    /// `serves ticks, latest<T>` (SVC-10): each interface a root.
    fn serves(&mut self, clause: &SyntaxNode) {
        let at = self.origin(clause);
        // LEX-10: `serves` is a name with a meaning only here.
        if let Some(word) = tokens(clause).find(|token| token.kind() == SyntaxKind::Ident) {
            self.retag(at, word.span(), TokenRole::Keyword);
        }
        let mut kids = Kids::of(clause);
        let served = kids.all(|kid| kid.kind() == SyntaxKind::Served);
        for (index, served) in served.iter().enumerate() {
            let root = self.lower(served);
            self.root(Slot::Served(index as u32), root);
        }
        let rest: Vec<SyntaxNode> = kids.rest().collect();
        if !rest.is_empty() {
            let gap = self.recovered(clause, None, &rest);
            self.root(Slot::Recovered, gap);
        }
    }

    /// FN-20: `expect condition raises "code"`. The condition is a root
    /// read where the declaration is (`Slot::Expect`), and the code a
    /// string atom at the clause's origin (`Slot::ExpectCode`), as a code
    /// of an `errors` block is (ERR-16). A part the parser could not read
    /// is a missing gap.
    fn expect_clause(&mut self, index: u32, clause: &SyntaxNode) {
        use SyntaxKind as K;
        let at = self.origin(clause);
        // LEX-10: `expect` is a name with a meaning only here.
        if let Some(word) = tokens(clause).find(|token| token.kind() == K::Ident) {
            self.retag(at, word.span(), TokenRole::Keyword);
        }
        let condition = match clause.children().find(|kid| !self.is_owner(kid)) {
            Some(condition) => self.lower(&condition),
            None => self.missing(clause, self.insertion(clause, &[K::Ident])),
        };
        self.root(Slot::Expect(index), condition);
        // The clause's origin is the code's use only when the code is
        // written there; a missing code is a gap at its own origin.
        let code = match tokens(clause).find(|token| token.kind() == K::Str) {
            Some(text) => {
                let code = self.atom(Literal::String(text.text().into()), at);
                self.record(clause, code);
                code
            }
            None => self.missing(clause, clause.span().end),
        };
        self.root(Slot::ExpectCode(index), code);
    }

    /// `<T, ...Rest, const N: i64 = 3>`: generic binders, each value
    /// parameter's type and each default a root (GEN-1, GEN-13, GEN-17).
    fn generics(&mut self, list: &SyntaxNode) {
        use SyntaxKind as K;
        self.body.declaration.generic_list = Some(self.origin(list));
        let params: Vec<SyntaxNode> = list
            .children()
            .filter(|kid| kid.kind() == K::GenericParam)
            .collect();
        for param in params {
            let index = self.body.declaration.generics.len() as u32;
            let site = self.origin(&param);
            let pack = tokens(&param).any(|token| token.kind() == K::Ellipsis);
            let value = tokens(&param).any(|token| token.kind() == K::Colon);
            let policy = match (pack, value) {
                (true, _) => Policy::GenericPack,
                (false, true) => Policy::GenericValue,
                (false, false) => Policy::GenericType,
            };
            let (name, modifiers) = self.binder_words(&param);
            let (annotation, default, assign, cardinality) = self.binder_children(
                &param,
                Slot::GenericType(index),
                Slot::GenericDefault(index),
            );
            self.body.declaration.generics.push(Binder {
                name,
                at: site,
                policy,
                passing: passing(&modifiers),
                modifiers,
                annotation,
                default,
                assign,
                cardinality,
            });
        }
    }

    /// A parameter list's binders, each type and default a root (FN-5,
    /// FN-8, FN-18, FN-19).
    fn parameters(&mut self, list: &SyntaxNode, policy: Policy) {
        use SyntaxKind as K;
        let params: Vec<SyntaxNode> = list
            .children()
            .filter(|kid| kid.kind() == K::Param)
            .collect();
        if policy == Policy::Configuration {
            // FN-18, ERR-9: an entry the list recovered keeps its origin.
            let recovered: Vec<_> = list
                .children()
                .filter(|kid| !matches!(kid.kind(), K::Param | K::OrderStatement))
                .map(|kid| RecoveredEntry {
                    at: self.origin(&kid),
                    forbidden: tokens(&kid).find_map(|token| {
                        let word = match token.kind() {
                            K::Ellipsis => ForbiddenWord::Pack,
                            K::KwRef => ForbiddenWord::Ref,
                            K::KwVar => ForbiddenWord::Var,
                            _ => return None,
                        };
                        Some((token.span(), word))
                    }),
                })
                .collect();
            self.body.declaration.recovered_configuration = recovered;
        }
        for param in params {
            let configuration = policy == Policy::Configuration;
            let index = if configuration {
                self.body.declaration.configuration.len()
            } else {
                self.body.declaration.parameters.len()
            } as u32;
            let site = self.origin(&param);
            let pack = tokens(&param).any(|token| token.kind() == K::Ellipsis);
            let (name, modifiers) = self.binder_words(&param);
            let (ty, default) = if configuration {
                (Slot::ConfigType(index), Slot::ConfigDefault(index))
            } else {
                (Slot::ParamType(index), Slot::ParamDefault(index))
            };
            let (annotation, default, assign, cardinality) =
                self.binder_children(&param, ty, default);
            let binder = Binder {
                name,
                at: site,
                policy: if pack { Policy::Pack } else { policy },
                passing: passing(&modifiers),
                modifiers,
                annotation,
                default,
                assign,
                cardinality,
            };
            if configuration {
                self.body.declaration.configuration.push(binder);
            } else {
                self.body.declaration.parameters.push(binder);
            }
        }
    }

    /// A function expression's parameters: `x` or `x: i64`.
    pub(super) fn lambda_params(&mut self, list: &SyntaxNode) -> Vec<Binder> {
        let params: Vec<SyntaxNode> = list.children().collect();
        params
            .iter()
            .map(|param| {
                let site = self.origin(param);
                // FN-7, FN-17: keep recovered children and their sites, but
                // a stray word between parameters introduces no binding.
                let (name, modifiers) = if param.kind() == SyntaxKind::LambdaParam {
                    self.binder_words(param)
                } else {
                    (None, Vec::new())
                };
                let annotation = param.children().next().map(|ty| self.lower(&ty));
                Binder {
                    name,
                    at: site,
                    policy: Policy::Lambda,
                    passing: passing(&modifiers),
                    modifiers,
                    annotation,
                    default: None,
                    assign: None,
                    cardinality: None,
                }
            })
            .collect()
    }

    /// The name of a binder, the last word before its colon (or its only
    /// word), and the modifier words before the name, retagged.
    fn binder_words(&mut self, node: &SyntaxNode) -> (Option<TokenSite>, Vec<TokenSite>) {
        use SyntaxKind as K;
        let site = self.origin(node);
        let stop = tokens(node)
            .find(|token| matches!(token.kind(), K::Colon | K::Eq))
            .map_or(u32::MAX, |token| token.span().start);
        let words: Vec<SyntaxToken> = tokens(node)
            .filter(|token| token.span().start < stop && is_word(token))
            .collect();
        let Some((name, modifiers)) = words.split_last() else {
            return (None, Vec::new());
        };
        for modifier in modifiers {
            self.retag(site, modifier.span(), TokenRole::Modifier);
        }
        self.retag(site, name.span(), TokenRole::Name);
        (
            Some(TokenSite::of(name)),
            modifiers.iter().map(TokenSite::of).collect(),
        )
    }

    /// A binder's written type (before its `=`), its default (after it)
    /// and its cardinality, the first two as roots of `ty` and `default`.
    fn binder_children(
        &mut self,
        node: &SyntaxNode,
        ty: Slot,
        default: Slot,
    ) -> (
        Option<Use>,
        Option<Use>,
        Option<TokenSite>,
        Option<super::super::origin::OriginId>,
    ) {
        use SyntaxKind as K;
        let equals = tokens(node).find(|token| token.kind() == K::Eq);
        let split = equals.as_ref().map_or(u32::MAX, |token| token.span().start);
        let mut kids = Kids::of(node);
        let cardinality = kids
            .kind(K::Cardinality)
            .map(|cardinality| self.origin(&cardinality));
        let annotation_node = kids.take(|kid| kid.span().end <= split);
        // LEX-17: a glued `>=` closing the type stands for `> =`, so the
        // default starts after it as it does after a direct `=`.
        // The parser reads no default after a `var` parameter, a
        // function-typed one or a native property (NATIVE-6), so a glued
        // `>=` there closes the type and nothing more.
        let default_barred = (node.kind() == K::Param
            && tokens(node).any(|token| token.kind() == K::KwVar))
            || node.kind() == K::NativeProperty
            || annotation_node
                .as_ref()
                .is_some_and(|annotation| annotation.kind() == K::FunctionType);
        let assign = equals.or_else(|| {
            annotation_node
                .as_ref()
                .filter(|_| !default_barred)
                .and_then(glued_assign)
        });
        let annotation = annotation_node.map(|annotation| {
            let annotation = self.lower(&annotation);
            self.root(ty, annotation);
            annotation
        });
        let value = assign.as_ref().map(|assign| {
            let value = match kids.after(assign.span().end, |_| true) {
                Some(value) => self.lower(&value),
                None => self.missing(node, assign.span().end),
            };
            self.root(default, value);
            value
        });
        let rest: Vec<SyntaxNode> = kids.rest().collect();
        if !rest.is_empty() {
            let gap = self.recovered(node, None, &rest);
            self.root(Slot::Recovered, gap);
        }
        (
            annotation,
            value,
            assign.as_ref().map(TokenSite::of),
            cardinality,
        )
    }

    /// A struct field, an enum member or a native property: a member
    /// binder, its type and value roots (TYPE-3, TYPE-4, TYPE-7,
    /// NATIVE-6).
    fn member(&mut self, node: &SyntaxNode, policy: Policy) {
        let index = self.body.declaration.members.len() as u32;
        let site = self.origin(node);
        let name = tokens(node).next();
        if let Some(name) = &name {
            self.retag(site, name.span(), TokenRole::Name);
        }
        let typed = tokens(node).any(|token| token.kind() == SyntaxKind::Colon);
        let policy = if policy == Policy::Field && !typed {
            Policy::Override
        } else {
            policy
        };
        let (annotation, default, assign, _) =
            self.binder_children(node, Slot::MemberType(index), Slot::MemberValue(index));
        self.body.declaration.members.push(Binder {
            name: name.as_ref().map(TokenSite::of),
            at: site,
            policy,
            passing: Default::default(),
            modifiers: Vec::new(),
            annotation,
            default,
            assign,
            cardinality: None,
        });
    }

    /// `properties<i64, f64> { associative, identity = 0 }`: one clause,
    /// each domain type a root and each property a member binder
    /// (GEN-9).
    fn properties(&mut self, node: &SyntaxNode) {
        let site = self.origin(node);
        if let Some(word) = tokens(node).next() {
            self.retag(site, word.span(), TokenRole::Keyword);
        }
        let mut kids = Kids::of(node);
        let first_domain = self.property_domains();
        let brace = tokens(node)
            .find(|token| token.kind() == SyntaxKind::LBrace)
            .map_or(u32::MAX, |token| token.span().start);
        let domains =
            kids.all(|kid| kid.span().end <= brace && kid.kind() != SyntaxKind::OperatorProperty);
        for (offset, domain) in domains.iter().enumerate() {
            let domain = self.lower(domain);
            self.root(Slot::PropertyDomain(first_domain + offset as u32), domain);
        }
        let first_member = self.body.declaration.members.len() as u32;
        let properties = kids.all(|kid| kid.kind() == SyntaxKind::OperatorProperty);
        for property in properties {
            self.member(&property, Policy::OperatorProperty);
        }
        self.body.declaration.properties.push(PropertyClause {
            at: site,
            domain: first_domain..first_domain + domains.len() as u32,
            members: first_member..self.body.declaration.members.len() as u32,
        });
        let rest: Vec<SyntaxNode> = kids.rest().collect();
        if !rest.is_empty() {
            let gap = self.recovered(node, None, &rest);
            self.root(Slot::Recovered, gap);
        }
    }

    /// How many property domain roots the clauses so far have.
    fn property_domains(&self) -> u32 {
        self.body
            .declaration
            .properties
            .last()
            .map_or(0, |clause| clause.domain.end)
    }
}

/// True for a name or a reserved word: a word that can name a binder
/// (LEX-9) or modify one (`const`, `var`, `ref`).
fn is_word(token: &SyntaxToken) -> bool {
    token
        .text()
        .chars()
        .next()
        .is_some_and(|first| first.is_alphabetic() || first == '_')
        && token
            .text()
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_')
}

/// FN-5, FN-15, FN-16: only a word preceding the name is a modifier.
/// In particular, the name in `const: i64` has ordinary passing mode.
fn passing(modifiers: &[TokenSite]) -> Passing {
    match modifiers.first() {
        Some(token) if token.is_var() => Passing::Var,
        Some(token) if token.is_ref() => Passing::Ref,
        Some(token) if &*token.text == "const" => Passing::Const,
        _ => Passing::Ordinary,
    }
}
