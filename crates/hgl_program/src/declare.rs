//! Lists what a module declares and builds its scopes.
//!
//! A module has one declaration scope, shared by all its files (UNIT-1),
//! and a test scope made of all its unnamed `test { ... }` contexts. Each
//! named test has its own scope (TST-1). A name is bound once in scope
//! (UNIT-12), with one
//! exception: a temporal function and a value function may share a name
//! (FN-4).
//!
//! It reads the body store (`crate::body`): each file header's `use`
//! lines and top-level owners, and each owner's descriptor, in file and
//! source order.

use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_source::{FileId, Span};

use crate::body::terms::{Head, Primitive, Role as InputRole, Term};
use crate::body::{
    BodyStore, Documented, FileHeader, ImportDescriptor, OwnerBody, OwnerId, OwnerRole, Slot,
    TokenSite, WrittenForm,
};
use crate::hir::EndpointOperation;
use crate::program::{
    BindStatement, Declaration, DeclarationKind, Import, ImportKind, InterfaceKind, Module,
    Program, Role, RunStatement, StoreStatement, Test,
};
use crate::{codes, error};

/// Fills in a module's imports, declarations, tests and scope from its
/// files' headers and owners. `omitted` gives each file's omissions
/// (`ParsedFile::omit`, TST-13), in the order of the store's headers; the
/// pass takes the spans and not the parsed files, whose roots it may not
/// read (#1554).
pub fn declare(
    module: &mut Module,
    store: &BodyStore,
    omitted: &[&[Span]],
    diagnostics: &mut Diagnostics,
) {
    let mut walk = Walk {
        store,
        declarations: Vec::new(),
        test_declarations: Vec::new(),
        tests: Vec::new(),
        instantiations: Vec::new(),
        error_blocks: Vec::new(),
        application: module.application,
        runs: Vec::new(),
        stores: Vec::new(),
        binds: Vec::new(),
        test_binds: Vec::new(),
        diagnostics,
    };
    let mut run_omitted = false;
    for (index, file) in module.files.iter_mut().enumerate() {
        let header = &store.files[file.header];
        // UNIT-2: imports precede declarations. Once a declaration has
        // been seen, an import is out of place.
        let mut declaration_seen = false;
        for item in items(store, header) {
            match item {
                FileItem::Import(import) => {
                    if declaration_seen {
                        walk.diagnostics.emit(
                            error(
                                Category::Module,
                                codes::IMPORT_MISPLACED,
                                Location::new(file.file, import.first_token),
                                "an import stands after a declaration".to_string(),
                                "UNIT-2",
                            )
                            .with_note("a file's imports come before its declarations"),
                        );
                    }
                    // It is bound all the same, so that what uses it is
                    // not reported as well.
                    read_import(header, import, file.file, &mut file.imports);
                }
                // TST-13: what is left out is no part of the program. A
                // run statement left out is still the one its
                // application has: the application is not then one with
                // none.
                FileItem::Owner(owner) if store.owner(owner).declaration.omitted => {
                    run_omitted |= store.owner(owner).declaration.role == OwnerRole::RunItem;
                }
                FileItem::Owner(owner) => {
                    declaration_seen = true;
                    walk.item(index, file.file, owner, false);
                }
            }
        }
        // UNIT-2: diagnostics still iterate the original list in source order.
        for (index, import) in file.imports.iter().enumerate() {
            let binding = file
                .import_indices
                .entry(import.name.clone())
                .or_insert((index, None));
            if import.kind == ImportKind::Alias {
                binding.1.get_or_insert(index);
            }
        }
    }
    walk.examples(module, omitted);
    let places: Vec<(Location, bool)> = walk
        .runs
        .iter()
        .map(|run| (run.statement.at, run.followed))
        .collect();
    check_runs(module, &places, run_omitted, walk.diagnostics);
    // RUN-1: an application runs its run statement: its first, where
    // it writes more.
    if module.application {
        module.run = walk.runs.into_iter().next().map(|run| run.statement);
    }
    // UNIT-14: "Between its declarations and its run statement it may
    // set the run's store ... A module holds none of these." One that
    // stands elsewhere is reported, and sets nothing.
    for item in walk.stores {
        let wrong = if !module.application {
            Some("stands in a module: an application sets its run's store")
        } else if item.late {
            Some("follows the run statement: the store is set before the run")
        } else if item.followed {
            Some("stands before a declaration: the store is set after the declarations")
        } else if !can_set_store(store.owner(item.statement.owner)) {
            Some("cannot set the run's store: use `inject` and calls of `put`")
        } else {
            None
        };
        match wrong {
            Some(why) => {
                walk.diagnostics.emit(error(
                    Category::Phase,
                    codes::APPLICATION_STATEMENT,
                    item.statement.at,
                    format!("this statement {why}"),
                    "UNIT-14",
                ));
            }
            None => module.store.push(item.statement),
        }
    }
    // SVC-11 items 2 and 3: a `bind` stands where a store statement does,
    // or in a test, whose order the parser checks (TST-3).
    module.binds.clear();
    for bind in walk.binds {
        let wrong = if !module.application {
            Some("stands in a module: an application or a test binds an adaptor")
        } else if bind.late {
            Some("follows the run statement: an adaptor is bound before the run")
        } else if bind.followed {
            Some("stands before a declaration: an adaptor is bound after the declarations")
        } else {
            None
        };
        match wrong {
            Some(why) => {
                walk.diagnostics.emit(error(
                    Category::Phase,
                    codes::APPLICATION_STATEMENT,
                    bind.statement.at,
                    format!("this `bind` {why}"),
                    "SVC-11",
                ));
            }
            None => module.binds.push(bind.statement),
        }
    }
    module.binds.extend(walk.test_binds);
    module.declarations = walk.declarations;
    module.declarations.extend(walk.test_declarations);
    module.tests = walk.tests;
    module.instantiations = walk.instantiations;
    module.error_blocks = walk.error_blocks;
    check_reserved_names(module, diagnostics);
    bind_declarations(module, diagnostics);
    bind_native_implementations(module, diagnostics);
    bind_native_candidates(module, diagnostics);
    check_tests(module, diagnostics);
}

/// One item of a file: a `use` line or a top-level owner.
enum FileItem<'a> {
    Import(&'a ImportDescriptor),
    Owner(OwnerId),
}

/// A file's `use` lines and top-level owners, in source order; those the
/// caller left out (`ParsedFile::omit`) are owners still, marked omitted,
/// and are no `use` lines.
fn items<'a>(store: &BodyStore, header: &'a FileHeader) -> Vec<FileItem<'a>> {
    let mut items: Vec<(u32, FileItem<'a>)> = header
        .imports
        .iter()
        .filter(|import| !import.omitted)
        .map(|import| {
            (
                header.origin(import.at).span.start,
                FileItem::Import(import),
            )
        })
        .collect();
    items.extend(header.items.iter().map(|&owner| {
        let body = store.owner(owner);
        (body.origin(body.at).span.start, FileItem::Owner(owner))
    }));
    // A stable sort keeps the store's order for what starts together.
    items.sort_by_key(|(start, _)| *start);
    items.into_iter().map(|(_, item)| item).collect()
}

/// UNIT-10 reserves activation function names; TYPE-18 reserves the descriptor
/// spelling only on declarations that introduce a type.
fn check_reserved_names(module: &Module, diagnostics: &mut Diagnostics) {
    let name = EndpointOperation::Scheduled.name();
    for declaration in &module.declarations {
        if declaration.name == "Type"
            && matches!(
                declaration.kind,
                DeclarationKind::Struct | DeclarationKind::Enum | DeclarationKind::NativeType
            )
        {
            diagnostics.emit(error(
                Category::Name,
                codes::NAME_RESERVED,
                declaration.at,
                "the type name `Type` is reserved for the descriptor type".to_string(),
                "TYPE-18",
            ));
        }
        // UNIT-10, TYPE-18: a call written `type(x)` always queries a type.
        if declaration.name == "type"
            && matches!(
                declaration.kind,
                DeclarationKind::Function(_)
                    | DeclarationKind::NativeFunction(_)
                    | DeclarationKind::Operator
            )
        {
            diagnostics.emit(error(
                Category::Name,
                codes::NAME_RESERVED,
                declaration.at,
                "the name `type` is reserved for the type query `type(x)`".to_string(),
                "UNIT-10",
            ));
        }
        if declaration.name == name && declaration.kind.binding_role().is_some() {
            diagnostics.emit(error(
                Category::Name,
                codes::NAME_RESERVED,
                declaration.at,
                format!(
                    "the function name `{name}` is reserved for the activation form `{name}()`"
                ),
                "UNIT-10",
            ));
        }
    }
}

/// The declaration label in a documentation test selector: what the
/// comment that holds the example documents.
fn documented_name(
    store: &BodyStore,
    header: &FileHeader,
    documents: Documented,
    part: Option<&str>,
) -> String {
    let (origin, owner) = match documents {
        Documented::Header(origin) => {
            // SDOC-9: a file header names the module or part in the selector.
            let origin = header.origin(origin);
            if matches!(
                origin.form,
                WrittenForm::ModuleDecl | WrittenForm::ApplicationDecl
            ) {
                return match part {
                    None => "[module]".to_string(),
                    Some(part) => format!("[part {part}]"),
                };
            }
            return first_identifier(&origin.tokens)
                .map_or_else(|| "[declaration]".to_string(), |name| name.text.to_string());
        }
        Documented::Owner(owner, origin) => (origin, store.owner(owner)),
    };
    let written = owner.origin(origin);
    // A member's name is its first token: a struct field, enum member or
    // native property may be named by a reserved word (LEX-9).
    if matches!(
        written.form,
        WrittenForm::StructMember | WrittenForm::EnumMember | WrittenForm::NativeProperty
    ) && let Some((_, member)) = written.tokens.first()
    {
        let parent = owner_name(owner, owner.at);
        return format!("{parent}.{}", member.text);
    }
    // SDOC-1, SDOC-9: a code in an `errors` block is identified by its code
    // string, matching `[module]` and `[part name]`.
    if owner.declaration.role == OwnerRole::ErrorCodes
        && let Some((_, literal)) = written.tokens.first()
        && literal.is_string()
        && let Ok(code) = hgl_lexer::literal::decode_string(&literal.text)
    {
        // `@` separates a timeout from a test name in the native host,
        // and control characters would split a listing line.
        let safe: String = code
            .chars()
            .map(|ch| {
                if ch == '@' || ch.is_control() {
                    '_'
                } else {
                    ch
                }
            })
            .collect();
        return format!("[error {safe}]");
    }
    owner_name(owner, origin)
}

/// The name a documentation selector gives origin `origin` of `owner`:
/// a declaration's or a test's name, or else the first name written
/// directly in it, or `[declaration]`.
fn owner_name(owner: &OwnerBody, origin: crate::body::OriginId) -> String {
    let named = origin == owner.at
        && matches!(
            owner.declaration.role,
            OwnerRole::Function
                | OwnerRole::Struct
                | OwnerRole::Enum
                | OwnerRole::Operator
                | OwnerRole::NativeType
                | OwnerRole::Constant
                | OwnerRole::NativeFunction
                | OwnerRole::Interface
                | OwnerRole::Adaptor
                | OwnerRole::NativeAdaptor
                | OwnerRole::Test
        );
    let name = if named {
        owner.declaration.name.as_ref()
    } else {
        first_identifier(&owner.origin(origin).tokens)
    };
    name.map_or_else(|| "[declaration]".to_string(), |name| name.text.to_string())
}

/// The first identifier among an origin's tokens.
fn first_identifier(tokens: &[(crate::body::TokenRole, TokenSite)]) -> Option<&TokenSite> {
    tokens
        .iter()
        .map(|(_, token)| token)
        .find(|token| token.is_identifier())
}

/// UNIT-14: an application holds "one run statement (RUN-1), which
/// follows its declarations. A module holds none." `runs` is where the
/// word of each run statement of the unit is written, in file order and
/// then source order, and whether a declaration follows it.
/// `run_omitted` is true when a run statement of the unit is left out
/// of the program (TST-13).
fn check_runs(
    module: &Module,
    runs: &[(Location, bool)],
    run_omitted: bool,
    diagnostics: &mut Diagnostics,
) {
    if !module.application {
        for &(at, _) in runs {
            diagnostics.emit(
                error(
                    Category::Phase,
                    codes::RUN_POSITION,
                    at,
                    "a run statement stands in a module".to_string(),
                    "UNIT-14",
                )
                .with_note("an application runs an entry: a file headed `application name`"),
            );
        }
        return;
    }
    for &(at, followed) in runs {
        if followed {
            diagnostics.emit(error(
                Category::Phase,
                codes::RUN_POSITION,
                at,
                "a declaration follows this run statement".to_string(),
                "UNIT-14",
            ));
        }
    }
    let runs: Vec<Location> = runs.iter().map(|&(at, _)| at).collect();
    match runs.as_slice() {
        // The one it has is left out (TST-13).
        [] if run_omitted => {}
        [] => {
            // "the application's path": where its file writes it.
            if let Some(at) = module.application_at() {
                diagnostics.emit(error(
                    Category::Module,
                    codes::APPLICATION_RUN_COUNT,
                    at,
                    format!("application `{}` has no run statement", module.path),
                    "UNIT-14",
                ));
            }
        }
        [first, later @ ..] => {
            for &at in later {
                diagnostics.emit(
                    error(
                        Category::Module,
                        codes::APPLICATION_RUN_COUNT,
                        at,
                        format!("application `{}` has a second run statement", module.path),
                        "UNIT-14",
                    )
                    .with_related(*first, "the first is here"),
                );
            }
        }
    }
}

/// Records the names one `use` line binds.
fn read_import(
    header: &FileHeader,
    import: &ImportDescriptor,
    file: FileId,
    imports: &mut Vec<Import>,
) {
    // A `use` line the parser could not read whole binds what it can.
    let Some(path_at) = import.path_at else {
        return;
    };
    let from = import
        .path
        .iter()
        .filter(|word| word.is_identifier())
        .map(|word| &*word.text)
        .collect::<Vec<_>>()
        .join(".");
    let from_at = Location::new(file, header.origin(path_at).span);
    // `|token, kind|` is a closure, a function written in place, which
    // can use `from` and `from_at` from around it.
    let mut bind = |token: &TokenSite, kind: ImportKind| {
        imports.push(Import {
            name: token.text.to_string(),
            at: Location::new(file, token.span),
            kind,
            from: from.clone(),
            from_at,
            module: None,
        });
    };
    for name in &import.names {
        bind(name, ImportKind::Selective);
    }
    if let Some(alias) = &import.alias {
        bind(alias, ImportKind::Alias);
    }
}

/// Walks a module's owners and lists its declarations and tests.
struct Walk<'a> {
    store: &'a BodyStore,
    declarations: Vec<Declaration>,
    /// Kept after ordinary declarations so a test cannot change their identities (TST-2).
    test_declarations: Vec<Declaration>,
    tests: Vec<Test>,
    /// Each `instantiate` item, with the position of its file (GEN-8).
    instantiations: Vec<(usize, OwnerId)>,
    /// Each `errors` block, with the position of its file (ERR-16).
    error_blocks: Vec<(usize, OwnerId)>,
    /// True when the unit walked is an application (UNIT-14).
    application: bool,
    /// Each run statement, in file order and then source order.
    runs: Vec<WalkedRun>,
    /// Each statement that sets the run's store, in the same order.
    stores: Vec<WalkedStore>,
    /// Each `bind` among a file's items, in the same order.
    binds: Vec<WalkedBind>,
    /// Each `bind` of a named test, in the same order.
    test_binds: Vec<BindStatement>,
    diagnostics: &'a mut Diagnostics,
}

/// A `bind` among a file's items, which the walk has met.
struct WalkedBind {
    /// The statement, as written.
    statement: BindStatement,
    /// True when a declaration of its file follows it (UNIT-14).
    followed: bool,
    /// True when a run statement of its file stands before it.
    late: bool,
}

/// A statement that sets the run's store, which the walk has met.
struct WalkedStore {
    /// The statement, as written.
    statement: StoreStatement,
    /// True when a declaration of its file follows it (UNIT-14).
    followed: bool,
    /// True when a run statement of its file stands before it.
    late: bool,
}

/// A run statement the walk has met.
struct WalkedRun {
    /// The statement, as written.
    statement: RunStatement,
    /// True when a declaration of its file follows it (UNIT-14).
    followed: bool,
}

impl Walk<'_> {
    /// UNIT-14, UNIT-16, UNIT-17: an application's file declares no candidate,
    /// and no operator, dispatch or mesh, in a test there too. Reports one
    /// declared at `at`.
    ///
    /// Gives whether the declaration is left out of the program. A candidate
    /// is: no call selects it, and its report "goes before every other fault
    /// of the candidate" and is the one reported. What a call names stays.
    fn refused_in_application(&mut self, at: Location, name: &str, kind: DeclarationKind) -> bool {
        if !self.application {
            return false;
        }
        let (code, message, rule, note) = match kind {
            DeclarationKind::Implementation(..)
            | DeclarationKind::NativeCandidate(..)
            | DeclarationKind::NativeCandidateImplementation(_) => (
                codes::APPLICATION_IMPLEMENTATION,
                format!("an application declares an implementation of `{name}`"),
                "UNIT-16",
                "move it into a module, or pass the difference as a setting of the entry",
            ),
            DeclarationKind::Operator | DeclarationKind::Dispatch | DeclarationKind::Mesh => (
                codes::APPLICATION_OPERATOR,
                format!("`{name}` is declared in an application, where nothing can implement it"),
                "UNIT-17",
                "move it into a module",
            ),
            _ => return false,
        };
        self.diagnostics
            .emit(error(Category::Operator, code, at, message, rule).with_note(note));
        code == codes::APPLICATION_IMPLEMENTATION
    }

    /// TST-1, SVC-2 item 7: declarations in both kinds of test are private.
    fn check_test_export(&mut self, file: FileId, name: &TokenSite, export: Option<&TokenSite>) {
        if let Some(export) = export {
            self.diagnostics.emit(error(
                Category::Module,
                codes::TEST_EXPORT,
                Location::new(file, export.span),
                format!(
                    "`{}` is declared for tests and cannot be exported",
                    name.text
                ),
                "TST-1",
            ));
        }
    }

    /// Records a named test and the declarations private to its block
    /// (TST-1): the owners its block holds, but those `left_out` says
    /// the caller left out.
    fn test(&mut self, test: Test, left_out: impl Fn(&OwnerBody) -> bool) {
        let owner = self.tests.len();
        let store = self.store;
        for &child in &store.owner(test.owner).children {
            let body = store.owner(child);
            if left_out(body) {
                continue;
            }
            // SVC-11 item 2: it binds for the runs of this test.
            if body.declaration.role == OwnerRole::Bind {
                self.test_binds.push(BindStatement {
                    at: Location::new(test.at.file, body.first_token),
                    file: test.file,
                    test: Some(owner),
                    span: body.span(),
                    owner: child,
                });
                continue;
            }
            let Some((name, kind, export)) = declaration(body) else {
                continue;
            };
            let at = Location::new(test.at.file, name.span);
            if self.refused_in_application(at, &name.text, kind) {
                continue;
            }
            self.check_test_export(test.at.file, name, export);
            self.test_declarations.push(Declaration {
                name: name.text.to_string(),
                at,
                kind,
                exported: false,
                test_only: true,
                test_owner: Some(owner),
                file: test.file,
                span: body.span(),
                owner: Some(child),
            });
        }
        self.tests.push(test);
    }

    /// Adds SDOC-9 tests after authored tests, preserving their indices.
    fn examples(&mut self, module: &Module, omitted: &[&[Span]]) {
        let store = self.store;
        let mut owners = HashMap::new();
        for (index, file) in module.files.iter().enumerate() {
            let header = &store.files[file.header];
            let omit = omitted[file.header];
            let part = file.part.as_deref();
            let mut previous = None;
            let mut label = String::new();
            for &(owner, target) in &header.example_targets {
                let span = target.span;
                if store.owner(owner).declaration.omitted {
                    continue;
                }
                if omit
                    .iter()
                    .any(|left| left.start <= span.start && span.end <= left.end)
                {
                    continue;
                }
                if previous != Some(span) {
                    label = documented_name(store, header, target.documents, part);
                    let occurrence = owners.entry(label.clone()).or_insert(0);
                    *occurrence += 1;
                    if *occurrence > 1 {
                        // `@` separates a timeout from a test name in the native host.
                        label.push_str(&format!("~{occurrence}"));
                    }
                    previous = Some(span);
                }
                let position = target.position;
                self.test(
                    Test {
                        name: format!("{label}#example-{position}"),
                        documentation_example: true,
                        integration: false,
                        timeout: None,
                        at: Location::new(header.file, target.fence),
                        file: index,
                        span: store.owner(owner).span(),
                        owner,
                        scope: HashMap::new(),
                    },
                    |helper| omit.contains(&helper.origin(helper.at).span),
                );
            }
        }
    }

    /// Records one owner of file number `index`. `in_test` is true for
    /// an owner of an unnamed test context.
    fn item(&mut self, index: usize, file: FileId, owner: OwnerId, in_test: bool) {
        let store = self.store;
        let body = store.owner(owner);
        let role = body.declaration.role;
        // UNIT-14: the run statement "follows its declarations". A
        // declaration of the file after one is marked against it.
        if !in_test
            && !matches!(
                role,
                OwnerRole::RunItem | OwnerRole::StoreItem | OwnerRole::Bind
            )
        {
            for run in &mut self.runs {
                run.followed = true;
            }
            for store in &mut self.stores {
                store.followed = true;
            }
            for bind in &mut self.binds {
                bind.followed = true;
            }
        }
        // Each arm gives the item's name, what it is, and its `export`
        // token when it has one. An item without a name is one the
        // parser could not read and has reported; it declares nothing.
        let (name, kind, export) = match role {
            // RUN-1: a run statement declares nothing. Its word is kept
            // for the count of them (UNIT-14). One in a test context
            // has been rejected by the parser (TST-1).
            OwnerRole::RunItem => {
                if !in_test {
                    let span = run_word(body).unwrap_or(body.first_token);
                    self.runs.push(WalkedRun {
                        statement: RunStatement {
                            at: Location::new(file, span),
                            file: index,
                            span: body.span(),
                            owner,
                        },
                        followed: false,
                    });
                }
                return;
            }
            // UNIT-14: a statement that sets the run's store declares
            // nothing. One in a test context has been rejected by the
            // parser (TST-1).
            OwnerRole::StoreItem => {
                if !in_test {
                    self.stores.push(WalkedStore {
                        statement: StoreStatement {
                            at: Location::new(file, body.first_token),
                            file: index,
                            span: body.span(),
                            owner,
                            supplied: self.store.files[body.key.file as usize]
                                .supplied_configuration
                                == Some(body.first_token.start),
                        },
                        followed: false,
                        late: !self.runs.is_empty(),
                    });
                }
                return;
            }
            // SVC-11: a `bind` declares nothing. One in a test context has
            // been rejected by the parser (TST-1).
            OwnerRole::Bind => {
                if !in_test {
                    self.binds.push(WalkedBind {
                        statement: BindStatement {
                            at: Location::new(file, body.first_token),
                            file: index,
                            test: None,
                            span: body.span(),
                            owner,
                        },
                        followed: false,
                        late: !self.runs.is_empty(),
                    });
                }
                return;
            }
            // GEN-8: `instantiate` requests candidates and declares
            // nothing. It is kept for the names it uses. One in a test
            // context has been rejected by the parser (TST-1).
            OwnerRole::Instantiate => {
                if !in_test {
                    self.instantiations.push((index, owner));
                }
                return;
            }
            // ERR-16: a block declares codes, which are no names. One in
            // a test context has been rejected by the parser (TST-1).
            OwnerRole::ErrorCodes => {
                if !in_test {
                    self.error_blocks.push((index, owner));
                }
                return;
            }
            OwnerRole::TestContext => {
                // TST-1: contexts make no namespace of their own, so one
                // inside another, which the parser has reported, adds to
                // the same test scope.
                for &inner in &body.children {
                    if !store.owner(inner).declaration.omitted {
                        self.item(index, file, inner, true);
                    }
                }
                return;
            }
            OwnerRole::Test | OwnerRole::Example => {
                if let Some(name) = &body.declaration.name {
                    self.test(
                        Test {
                            name: name.text.to_string(),
                            documentation_example: false,
                            integration: body.declaration.integration,
                            timeout: body.declaration.timeout.as_ref().and_then(|written| {
                                hgl_lexer::literal::decode_duration(&written.text).ok()
                            }),
                            at: Location::new(file, name.span),
                            file: index,
                            span: body.span(),
                            owner,
                            scope: HashMap::new(),
                        },
                        |helper| helper.declaration.omitted,
                    );
                }
                return;
            }
            _ => {
                let Some(declaration) = declaration(body) else {
                    return;
                };
                declaration
            }
        };
        let at = Location::new(file, name.span);
        if self.refused_in_application(at, &name.text, kind) {
            return;
        }

        if in_test {
            // TST-1: a context contributes private helpers and
            // unexported types, and no operator implementation.
            self.check_test_export(file, name, export);
            if matches!(kind, DeclarationKind::Implementation(..)) {
                self.diagnostics.emit(error(
                    Category::Operator,
                    codes::TEST_IMPLEMENTATION,
                    at,
                    format!(
                        "an implementation of operator `{}` stands in a test context",
                        name.text
                    ),
                    "TST-1",
                ));
            }
        }
        // UNIT-14: "Its declarations are private: an application
        // exports nothing".
        if self.application
            && !in_test
            && let Some(export) = &export
        {
            self.diagnostics.emit(error(
                Category::Module,
                codes::APPLICATION_EXPORT,
                Location::new(file, export.span),
                format!(
                    "`{}` is declared in an application, which exports nothing",
                    name.text
                ),
                "UNIT-14",
            ));
        }
        self.declarations.push(Declaration {
            name: name.text.to_string(),
            at,
            kind,
            exported: export.is_some() && !in_test && !self.application,
            test_only: in_test,
            test_owner: None,
            file: index,
            span: body.span(),
            owner: Some(owner),
        });
    }
}

/// UNIT-14: a store statement is an `inject` or a call, whose grammar has
/// no generic arguments. Core's `put` takes no configuration (CAP-6), but
/// a value passed to it may itself contain a configured call. A gap is
/// syntax the parser has reported.
fn can_set_store(body: &OwnerBody) -> bool {
    let Some(root) = body.root(Slot::Body) else {
        return true;
    };
    match body.term(root.term) {
        Term::Apply {
            head: Head::Callable(_),
            inputs,
        } => !inputs
            .iter()
            .any(|input| matches!(input.role, InputRole::Generic | InputRole::Configuration(_))),
        Term::Apply {
            head: Head::Primitive(Primitive::Capability),
            ..
        }
        | Term::Gap { .. } => true,
        _ => false,
    }
}

/// The word of a run statement, `run` or `eval`: the first token of the
/// form it holds (RUN-3). `None` where it holds none.
fn run_word(body: &OwnerBody) -> Option<hgl_source::Span> {
    let form = body.root(Slot::Body)?;
    let mut origin = body.origin(form.at);
    // A form the parser could not read whole is under a recovered
    // origin, which stands around its written one.
    if origin.form == WrittenForm::Recovered
        && let Some(wrapped) = origin.wrapped
    {
        origin = body.origin(wrapped);
    }
    origin.tokens.first().map(|(_, token)| token.span)
}

/// Reads a declaration's name, kind and export mark from its descriptor.
/// The caller places it in the module or in a test's own scope.
fn declaration(body: &OwnerBody) -> Option<(&TokenSite, DeclarationKind, Option<&TokenSite>)> {
    let descriptor = &body.declaration;
    let role = || {
        if descriptor.constant {
            Role::Value
        } else {
            Role::Temporal
        }
    };
    let kind = match descriptor.role {
        // GEN-4: "An `impl fn` is a temporal candidate of the operator
        // it names and an `impl const fn` a value candidate."
        OwnerRole::Function if descriptor.implementation => {
            DeclarationKind::Implementation(role(), None)
        }
        OwnerRole::Function if descriptor.mesh => DeclarationKind::Mesh,
        OwnerRole::Function if descriptor.dispatch => DeclarationKind::Dispatch,
        OwnerRole::Function => DeclarationKind::Function(role()),
        // NATIVE-3: a body makes an implementation; none, a
        // declaration. NATIVE-1: with `impl`, the declaration is a
        // candidate of an operator. NATIVE-7: "Checking an interface
        // needs no executable provider loading." The role is the one
        // written here, and every later pass checks a call against what
        // the declaration says: nothing a provider supplies is read, and
        // a declaration with no implementation part keeps its role.
        // NATIVE-1: a native function that is no candidate "is private
        // unless exported, as a function is".
        OwnerRole::NativeFunction => {
            match (
                descriptor.implementation,
                body.root(Slot::Contract).is_some(),
            ) {
                (false, false) => DeclarationKind::NativeFunction(role()),
                (false, true) => DeclarationKind::NativeImplementation(role()),
                (true, false) => DeclarationKind::NativeCandidate(role(), None),
                (true, true) => DeclarationKind::NativeCandidateImplementation(role()),
            }
        }
        // UNIT-3, GEN-4: record an operator's export mark.
        OwnerRole::Operator => DeclarationKind::Operator,
        OwnerRole::Struct => DeclarationKind::Struct,
        OwnerRole::Enum => DeclarationKind::Enum,
        OwnerRole::NativeType => DeclarationKind::NativeType,
        // UNIT-13: a constant is a declaration of its module, private
        // unless exported (UNIT-3).
        OwnerRole::Constant => DeclarationKind::Constant,
        // SVC-2: the word before the name says which kind it is.
        OwnerRole::Interface => {
            DeclarationKind::Interface(InterfaceKind::of(&descriptor.modifiers.last()?.text)?)
        }
        OwnerRole::Adaptor => DeclarationKind::Adaptor,
        // SVC-30 items 2 and 3: the declaration has no body, and the
        // part's implementation one that lists the hooks.
        OwnerRole::NativeAdaptor => {
            if body.root(Slot::Contract).is_some() {
                DeclarationKind::NativeAdaptorImplementation
            } else {
                DeclarationKind::NativeAdaptor
            }
        }
        _ => return None,
    };
    Some((descriptor.name.as_ref()?, kind, descriptor.export.as_ref()))
}

/// Builds the module's scope from its declarations and rejects a name
/// declared twice.
///
/// The module's own declarations are bound first and its test helpers
/// after them, so that of a helper and a declaration with one name it is
/// the helper that is reported (TST-2: "A test-only helper or type takes
/// no name of a production declaration"). Within each group the order is
/// the order of the module's files and then of the source, and the first
/// declaration keeps the name.
fn bind_declarations(module: &mut Module, diagnostics: &mut Diagnostics) {
    let declarations = &module.declarations;
    let binders = |test_only: bool| {
        // `move` lets the closure keep its own copy of `test_only`.
        (0..declarations.len()).filter(move |&index| {
            let declaration = &declarations[index];
            declaration.test_owner.is_none()
                && declaration.kind.binds_name()
                && declaration.test_only == test_only
        })
    };
    let mut scope: HashMap<String, Vec<usize>> = HashMap::new();
    for index in binders(false).chain(binders(true)) {
        let declaration = &declarations[index];
        let bound = scope.entry(declaration.name.clone()).or_default();
        let clash = bound
            .iter()
            .map(|&other| &declarations[other])
            .find(|other| {
                // TST-2: a helper takes no name of the module at all, not
                // even to pair a value function with a temporal one. Two
                // helpers may pair as two declarations may.
                clashes(other.kind, declaration.kind) || (declaration.test_only && !other.test_only)
            });
        match clash {
            Some(first) => {
                diagnostics.emit(duplicate(&module.path, first, declaration));
            }
            None => bound.push(index),
        }
    }
    module.scope = scope;
}

/// Binds a module's named-test declarations after its imports are known.
/// Those in `import_conflicts` have been reported.
pub(crate) fn bind_test_declarations(
    program: &mut Program,
    index: usize,
    import_conflicts: &HashSet<usize>,
    diagnostics: &mut Diagnostics,
) {
    let core = program.core();
    let module = &program.modules[index];
    let prelude = core
        .filter(|&core| core != index)
        .map(|core| &program.modules[core]);
    let mut scopes = vec![HashMap::<String, Vec<usize>>::new(); module.tests.len()];
    for (position, declaration) in module.declarations.iter().enumerate() {
        let Some(owner) = declaration.test_owner else {
            continue;
        };
        // A candidate is reached through its operator, with no binding of its own.
        if !declaration.kind.binds_name() {
            continue;
        }
        let name = &declaration.name;
        if import_conflicts.contains(&position) {
            // ERR-9: the name is reported at its declaration. It still binds,
            // as a module's own does, so that no use of it is unknown.
            let bound = scopes[owner].entry(name.clone()).or_default();
            if !(bound.iter())
                .any(|&other| clashes(module.declarations[other].kind, declaration.kind))
            {
                bound.push(position);
            }
            continue;
        }
        let test = &module.tests[owner];
        let visible = module.lookup(name).next().or_else(|| {
            prelude?
                .lookup(name)
                .find(|declaration| declaration.is_public())
        });
        if let Some(first) = visible {
            diagnostics.emit(
                error(
                    Category::Name,
                    codes::NAME_DUPLICATE,
                    declaration.at,
                    format!("`{name}` takes a name test `{}` already sees", test.name),
                    "TST-2",
                )
                .with_related(first.at, "this name is already visible to the test"),
            );
            continue;
        }
        // FN-4 permits a value and a temporal function to share a name in this test.
        let bound = scopes[owner].entry(name.clone()).or_default();
        if let Some(first) = bound
            .iter()
            .map(|&other| &module.declarations[other])
            .find(|other| clashes(other.kind, declaration.kind))
        {
            diagnostics.emit(
                error(
                    Category::Name,
                    codes::NAME_DUPLICATE,
                    declaration.at,
                    format!(
                        "test `{}` has two {}s named `{name}`",
                        test.name,
                        declaration.kind.describe()
                    ),
                    "UNIT-5",
                )
                .with_related(first.at, "the first is declared here"),
            );
        } else {
            bound.push(position);
        }
    }
    for (test, scope) in program.modules[index].tests.iter_mut().zip(scopes) {
        test.scope = scope;
    }
}

/// True when two declarations of one name cannot both stand: always,
/// unless they are a temporal function and a value function (FN-4). An
/// interface is neither, and takes a name alone (SVC-2 item 6).
fn clashes(first: DeclarationKind, later: DeclarationKind) -> bool {
    // GEN-39a, MESH-1: a dispatch or mesh cannot form an FN-4 pair either.
    if [first, later].iter().any(|kind| {
        kind.interface().is_some()
            || matches!(kind, DeclarationKind::Dispatch | DeclarationKind::Mesh)
    }) {
        return true;
    }
    match (first.binding_role(), later.binding_role()) {
        (Some(first), Some(later)) => first == later,
        _ => true,
    }
}

/// The diagnostic for `later`, which takes the name `first` has.
fn duplicate(
    module: &str,
    first: &Declaration,
    later: &Declaration,
) -> hgl_diagnostics::Diagnostic {
    let name = &later.name;
    let same_role = first.kind.binding_role().is_some()
        && first.kind.binding_role() == later.kind.binding_role()
        && first.kind.interface() == later.kind.interface();
    let both_native_declarations = matches!(first.kind, DeclarationKind::NativeFunction(_))
        && matches!(later.kind, DeclarationKind::NativeFunction(_));
    let (message, rule) = if later.test_only {
        // TST-2: a helper takes no name of the module, and helpers do
        // not repeat one another.
        (
            format!("test declaration `{name}` takes a name module `{module}` already declares"),
            "TST-2",
        )
    } else if first.kind == DeclarationKind::Mesh || later.kind == DeclarationKind::Mesh {
        // MESH-1.3: the mesh owns its name across both roles.
        (
            format!("mesh `{name}` needs a name of its own in module `{module}`"),
            "UNIT-5",
        )
    } else if first.kind == DeclarationKind::Dispatch || later.kind == DeclarationKind::Dispatch {
        // GEN-39a.5: no declaration shares the name of a dispatch.
        (
            format!("dispatch `{name}` needs a name of its own in module `{module}`"),
            "UNIT-5",
        )
    } else if both_native_declarations {
        (
            format!("native function `{name}` is declared twice in module `{module}`"),
            "NATIVE-2",
        )
    } else if same_role {
        (
            format!(
                "module `{module}` has two {}s named `{name}`",
                later.kind.describe()
            ),
            "UNIT-5",
        )
    } else {
        (
            format!("`{name}` is declared twice in module `{module}`"),
            "UNIT-12",
        )
    };
    let mut diagnostic = error(
        Category::Name,
        codes::NAME_DUPLICATE,
        later.at,
        message,
        rule,
    )
    .with_related(
        first.at,
        format!("first declared here, as a {}", first.kind.describe()),
    );
    if later.test_only && !first.test_only {
        diagnostic = diagnostic.with_note("a test helper or type needs a name of its own");
    } else if !same_role {
        diagnostic = diagnostic
            .with_note("only a temporal function and a value function may share a name (FN-4)");
    }
    diagnostic
}

/// What a native implementation completes: a native function of its role
/// (NATIVE-2), or a native adaptor (SVC-30 item 4). `None` for any other
/// declaration.
fn completed_kind(kind: DeclarationKind) -> Option<DeclarationKind> {
    match kind {
        DeclarationKind::NativeImplementation(role) => Some(DeclarationKind::NativeFunction(role)),
        DeclarationKind::NativeAdaptorImplementation => Some(DeclarationKind::NativeAdaptor),
        _ => None,
    }
}

/// Records resolved native completions for one module (NATIVE-2).
#[derive(Default)]
pub struct NativeCompletions(HashMap<(usize, usize), Location>);

impl NativeCompletions {
    /// Records an implementation and reports a second completion in the same part.
    pub fn record(
        &mut self,
        declaration: usize,
        implementation: &Declaration,
        diagnostics: &mut Diagnostics,
    ) {
        use std::collections::hash_map::Entry;

        match self.0.entry((declaration, implementation.file)) {
            Entry::Occupied(first) => {
                let what = match implementation.kind {
                    DeclarationKind::NativeAdaptorImplementation => "native adaptor",
                    DeclarationKind::NativeCandidateImplementation(_) => "native candidate",
                    _ => "native function",
                };
                let name = &implementation.name;
                diagnostics.emit(
                    error(
                        Category::Name,
                        codes::NAME_DUPLICATE,
                        implementation.at,
                        format!("{what} `{name}` is implemented twice in one part"),
                        "NATIVE-2",
                    )
                    .with_related(*first.get(), "first implemented here"),
                );
            }
            Entry::Vacant(entry) => {
                entry.insert(implementation.at);
            }
        }
    }
}

/// NATIVE-2, SVC-30 item 4: a native implementation completes exactly one
/// declaration, that of its name and role, and a part implements it once.
fn bind_native_implementations(module: &mut Module, diagnostics: &mut Diagnostics) {
    let mut implemented = NativeCompletions::default();
    for index in 0..module.declarations.len() {
        let implementation = &module.declarations[index];
        let Some(wanted) = completed_kind(implementation.kind) else {
            continue;
        };
        let name = &implementation.name;
        let bound = module.scope.get(name).map(Vec::as_slice).unwrap_or(&[]);
        // The declaration it completes: a native one of its role.
        let completes = bound
            .iter()
            .copied()
            .find(|&other| module.declarations[other].kind == wanted);
        if let Some(declaration) = completes {
            implemented.record(declaration, implementation, diagnostics);
            continue;
        }
        // Something else has the name in this role, or nothing has.
        let other = bound
            .iter()
            .map(|&other| &module.declarations[other])
            .find(|other| clashes(other.kind, wanted));
        let imported = module
            .files
            .iter()
            .flat_map(|file| &file.imports)
            .find(|import| import.name == *name);
        let diagnostic = match (other, imported) {
            (Some(first), _) => error(
                Category::Name,
                codes::NAME_DUPLICATE,
                implementation.at,
                format!(
                    "native implementation `{name}` takes the name of a {}",
                    first.kind.describe()
                ),
                "NATIVE-2",
            )
            .with_related(first.at, "declared here"),
            (None, Some(import)) => error(
                Category::Name,
                codes::NAME_DUPLICATE,
                implementation.at,
                format!("native implementation `{name}` takes an imported name"),
                "NATIVE-2",
            )
            .with_related(import.at, "imported here"),
            (None, None) => error(
                Category::Name,
                codes::NATIVE_MISSING_DECLARATION,
                implementation.at,
                format!(
                    "native implementation `{name}` completes no declaration of module `{}`",
                    module.path
                ),
                "NATIVE-2",
            )
            .with_note(match wanted {
                DeclarationKind::NativeAdaptor => {
                    format!("declare it without a body: `native adaptor {name} serves ...`")
                }
                DeclarationKind::NativeFunction(Role::Value) => {
                    format!("declare it without a body: `native const fn {name}(...)`")
                }
                _ => format!("declare it without a body: `native fn {name}(...)`"),
            }),
        };
        diagnostics.emit(diagnostic);
    }
}

/// NATIVE-2: "Native candidates of one operator that differ in role or
/// parameter types are distinct declarations, and an implementation
/// completes the candidate whose signature it matches."
///
/// A candidate binds no name, so its implementation is looked for among
/// the module's declarations and not in its scope. Signatures are read
/// by a later pass: here an implementation needs a native candidate of
/// its name and role, and which of them it completes is not decided.
fn bind_native_candidates(module: &Module, diagnostics: &mut Diagnostics) {
    for implementation in &module.declarations {
        let DeclarationKind::NativeCandidateImplementation(role) = implementation.kind else {
            continue;
        };
        let name = &implementation.name;
        let declared = module.declarations.iter().any(|other| {
            other.name == *name
                && matches!(other.kind, DeclarationKind::NativeCandidate(of, _) if of == role)
        });
        if declared {
            continue;
        }
        diagnostics.emit(
            error(
                Category::Name,
                codes::NATIVE_MISSING_DECLARATION,
                implementation.at,
                format!(
                    "native implementation `{name}` completes no candidate of module `{}`",
                    module.path
                ),
                "NATIVE-2",
            )
            .with_note(format!(
                "declare it without a body: `native impl {}fn {name}(...)`",
                match role {
                    Role::Temporal => "",
                    Role::Value => "const ",
                }
            )),
        );
    }
}

/// TST-2: test names are unique in a module, across all its files and
/// contexts. A test is not a value (UNIT-6), so its name is in no scope
/// and may match a declaration's.
fn check_tests(module: &Module, diagnostics: &mut Diagnostics) {
    let mut first: HashMap<&str, Location> = HashMap::new();
    for test in &module.tests {
        match first.get(test.name.as_str()) {
            Some(&earlier) => {
                diagnostics.emit(
                    error(
                        Category::Name,
                        codes::TEST_DUPLICATE_NAME,
                        test.at,
                        format!(
                            "module `{}` has two tests named `{}`",
                            module.path, test.name
                        ),
                        "TST-2",
                    )
                    .with_related(earlier, "the other is here"),
                );
            }
            None => {
                first.insert(&test.name, test.at);
            }
        }
    }
}
