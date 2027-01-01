//! The builder: the one reader of the parser's tree in the analyser.
//!
//! It works in two steps for each tree, a file's or a file's examples'.
//!
//! 1. **Walk.** One preorder walk gives every rowan node one written
//!    origin, in the table of the owner it belongs to, or of the file
//!    header for what belongs to no owner. It counts each node's
//!    descendants on the way out, records its direct tokens, and finds
//!    the outermost written scope above it.
//! 2. **Lower.** Each owner's node is lowered to core terms
//!    (`lower`), reading the origins the walk made.
//!
//! The builder resolves no name and decides no type.

mod angles;
mod declarations;
mod expressions;
mod return_labels;
mod statements;
mod types;

use std::borrow::Borrow;
use std::collections::HashMap;

use std::sync::Arc;

use hgl_parser::documentation::attached;
use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode, SyntaxToken};
use hgl_source::Span;
use rowan::WalkEvent;

use super::BodyStore;
use super::origin::{Origin, OriginId, TokenRole, TokenSite, WrittenForm};
use super::owner::{
    Descriptor, Documented, ExampleTarget, FileHeader, OwnerBody, OwnerId, OwnerRole, SourceOwner,
};
use super::sites::{Site, SiteIndex};
use super::terms::{Literal, ReturnScope, Term, TermId, Use};
use crate::ParsedFile;

/// Builds the store for `files`, in their order, each
/// file's examples after its own owners.
pub(super) fn build(files: &[impl Borrow<ParsedFile>]) -> Arc<BodyStore> {
    let mut builder = Builder::default();
    for (index, parsed) in files.iter().enumerate() {
        let parsed = parsed.borrow();
        // UNIT-11: analysis puts supplied files first. Other callers (such
        // as the body dump) can pass them in a different order.
        if parsed.file.supplied_index() == Some(index)
            && let Some(core) = parsed.unchanged_core()
        {
            let first = builder.owners.len();
            let built = core.built.get_or_init(|| {
                builder.file(index as u32, parsed);
                BuiltFile {
                    first,
                    header: builder.files.pop().expect("one header just built"),
                    owners: builder.owners.split_off(first),
                }
            });
            // The site index stores the file id, and every owner embeds
            // its header index and preorder id. A different prefix can
            // shift those ids even when this file itself is unchanged.
            if built.header.file == parsed.file && built.first == first {
                builder.files.push(built.header.clone());
                builder.owners.extend_from_slice(&built.owners);
                continue;
            }
        }
        builder.file(index as u32, parsed);
    }
    Arc::new(BodyStore {
        files: builder.files,
        owners: builder.owners,
    })
}

/// Unbound output of one unchanged bundled file, before GEN-14
/// selection or TST-13 restoration changes any owner in a program.
#[derive(Debug)]
pub(super) struct BuiltFile {
    first: usize,
    header: FileHeader,
    owners: Vec<Arc<OwnerBody>>,
}

/// The builder's state across files.
#[derive(Default)]
struct Builder {
    files: Vec<FileHeader>,
    owners: Vec<Arc<OwnerBody>>,
    /// Scratch for this file's header and owners, discarded as they lower.
    header_nodes: Vec<SyntaxNode>,
    written: Vec<Vec<SyntaxNode>>,
    /// The owner each owner node opens, for an example's parent.
    owner_nodes: HashMap<SyntaxNode, OwnerId>,
}

/// Which origin table a node's origin goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Table {
    Header,
    Owner(OwnerId),
}

/// A node being walked.
struct Frame {
    table: Table,
    origin: OriginId,
    /// The descendants counted so far, the node itself included.
    count: u32,
    /// The outermost scope form within the current owner, if any.
    scope: Option<OriginId>,
    /// The owners opened directly inside this node's owner so far.
    ordinal: u32,
}

impl Builder {
    fn file(&mut self, index: u32, parsed: &ParsedFile) {
        // A caller that gives no source text gets one made from the
        // tree's, which is the file's text (the tree is lossless).
        let source = parsed.source.clone().unwrap_or_else(|| {
            Arc::new(
                hgl_source::SourceFile::from_verbatim("", parsed.root.text().to_string())
                    .expect("parsed syntax tree text fits in u32"),
            )
        });
        // Count even omitted declarations so a surviving test keeps its
        // callback names when other declarations are restored (TST-13).
        let mut anonymous_starts: Vec<_> = parsed
            .root
            .descendants()
            .chain(
                parsed
                    .examples
                    .iter()
                    .flat_map(|example| example.test.descendants()),
            )
            .filter(|node| node.kind() == SyntaxKind::FnExpr)
            .map(|node| node.span().start)
            .collect();
        anonymous_starts.sort_unstable();
        anonymous_starts.dedup();
        let header = FileHeader {
            file: parsed.file,
            source,
            supplied_configuration: parsed.supplied_configuration,
            compiler_supplied: parsed.compiler_supplied,
            anonymous_starts,
            root: OriginId(0),
            module: None,
            imports: Vec::new(),
            items: Vec::new(),
            examples: Vec::new(),
            example_text: parsed
                .examples
                .iter()
                .map(|example| {
                    let test = &example.test;
                    (test.span().start, test.text().to_string().into_boxed_str())
                })
                .collect(),
            example_targets: Vec::new(),
            fence_root: None,
            origins: Vec::new(),
            comments: Vec::new(),
        };
        self.files.push(header);
        self.owner_nodes.clear();
        self.header_nodes.clear();
        let first = self.owners.len();
        // Keep scratch indexed by OwnerId even after skipping cached files.
        self.written.resize_with(first, Vec::new);
        self.walk(index, &parsed.root, &parsed.omit, None);
        let examples = self.owners.len();
        if let Some(fence) = parsed
            .examples
            .first()
            .and_then(|example| example.test.parent())
        {
            // Each example's parent is the owner whose comment holds it;
            // none where the comment documents what is no owner. Its
            // ordinal is its index among the file's examples: two
            // members of one declaration may each hold a first example.
            let parents: HashMap<SyntaxNode, (Option<OwnerId>, u32)> = parsed
                .examples
                .iter()
                .enumerate()
                .map(|(index, example)| {
                    let parent = example
                        .owner
                        .ancestors()
                        .find_map(|node| self.owner_nodes.get(&node).copied());
                    (example.test.clone(), (parent, index as u32))
                })
                .collect();
            let targets: HashMap<SyntaxNode, ExampleTarget> = parsed
                .examples
                .iter()
                .map(|example| (example.test.clone(), self.target(example)))
                .collect();
            self.walk(index, &fence, &[], Some(&parents));
            let header = &mut self.files[index as usize];
            // Only an example's own owner documents something: the
            // declarations its block holds are its children.
            header.example_targets = (examples..self.owners.len())
                .filter(|&owner| self.owners[owner].declaration.role == OwnerRole::Example)
                .filter_map(|owner| {
                    let node = self.written[owner].first()?;
                    Some((OwnerId(owner as u32), *targets.get(node)?))
                })
                .collect();
        }
        let header = &mut self.files[index as usize];
        for (offset, body) in self.owners[first..].iter().enumerate() {
            let owner = first + offset;
            if owner >= examples {
                header.examples.push(OwnerId(owner as u32));
            } else if body.key.parent.is_none() {
                header.items.push(OwnerId(owner as u32));
            }
        }
        declarations::header(
            &mut self.files[index as usize],
            &self.header_nodes,
            &parsed.omit,
        );
        for owner in first..self.owners.len() {
            let comparisons = if owner < examples {
                &parsed.comparisons
            } else {
                let mut parent = OwnerId(owner as u32);
                while !self.owners[parent.index()].key.example {
                    parent = self.owners[parent.index()]
                        .key
                        .parent
                        .expect("example owner");
                }
                &parsed.examples[self.owners[parent.index()].key.ordinal as usize].comparisons
            };
            self.lower(OwnerId(owner as u32), comparisons);
        }
        for owner in (first..self.owners.len()).rev() {
            self.index(OwnerId(owner as u32));
        }
    }

    /// The walk. `examples` is given for a file's fence tree: each
    /// example's test node, with its parent owner and position.
    fn walk(
        &mut self,
        file: u32,
        root: &SyntaxNode,
        omit: &[Span],
        examples: Option<&HashMap<SyntaxNode, (Option<OwnerId>, u32)>>,
    ) {
        let mut stack: Vec<Frame> = Vec::new();
        let mut order = 0u32;
        let mut file_ordinal = 0u32;
        for event in root.preorder() {
            match event {
                WalkEvent::Enter(node) => {
                    // A copy of what the walk needs of the parent frame,
                    // so that the stack can change below.
                    let parent = stack
                        .last()
                        .map(|frame| (frame.table, frame.scope, frame.ordinal));
                    let opens = is_owner_node(&node);
                    let table = if opens {
                        let (parent_owner, ordinal) = match (examples, parent) {
                            (_, Some((Table::Owner(owner), _, ordinal))) => (Some(owner), ordinal),
                            (Some(examples), _) => {
                                examples.get(&node).copied().unwrap_or((None, 0))
                            }
                            (None, _) => {
                                file_ordinal += 1;
                                (None, file_ordinal - 1)
                            }
                        };
                        if let Some(frame) = stack.last_mut() {
                            frame.ordinal += 1;
                        }
                        // An example names the declaration whose comment holds
                        // it, but is written in no node of it: it is no child.
                        let nested = matches!(parent, Some((Table::Owner(_), ..)));
                        let id = self.open_owner(file, parent_owner, nested, ordinal, &node, omit);
                        if examples.is_some() && matches!(parent, Some((Table::Header, ..))) {
                            let body = self.fresh(id);
                            body.declaration.role = OwnerRole::Example;
                            body.key.example = true;
                        }
                        Table::Owner(id)
                    } else {
                        parent.map_or(Table::Header, |(table, ..)| table)
                    };
                    let form = form_of(&node);
                    let id = self.next_origin(table, file);
                    // The outermost scope form within the owner: an owner's
                    // own node starts afresh.
                    let inherited = match (opens, parent) {
                        (false, Some((_, scope, _))) => scope,
                        _ => None,
                    };
                    let scope = inherited
                        .or_else(|| (form.is_scope() && table != Table::Header).then_some(id));
                    let enclosing_scope = match table {
                        Table::Header => None,
                        Table::Owner(owner) => {
                            // An owner's own origin is its first.
                            Some(scope.unwrap_or(if opens {
                                id
                            } else {
                                self.owners[owner.index()].at
                            }))
                        }
                    };
                    // EXPR-2: keep the list even when it has no inputs.
                    let application = if node.kind() == SyntaxKind::ArgList
                        && let Some(parent) = stack.last()
                    {
                        self.origin_mut(parent.table, file, parent.origin).arguments = Some(id);
                        Some(parent.origin)
                    } else {
                        None
                    };
                    let origin = Origin {
                        form,
                        span: node.span(),
                        tokens: tokens(&node)
                            .map(|token| {
                                (
                                    TokenRole::of(token.kind(), node.kind()),
                                    TokenSite::of(&token),
                                )
                            })
                            .collect(),
                        written_node_count: 0,
                        source_order: order,
                        wrapped: None,
                        has_configuration: false,
                        arguments: None,
                        application,
                        enclosing_scope,
                        written: true,
                    };
                    order += 1;
                    if let Some(comment) = attached(&node) {
                        let comment = (id, TokenSite::of(&comment));
                        match table {
                            Table::Header => self.files[file as usize].comments.push(comment),
                            Table::Owner(owner) => self.fresh(owner).comments.push(comment),
                        }
                    }
                    self.push_origin(table, origin, node.clone(), file, examples.is_some());
                    stack.push(Frame {
                        table,
                        origin: id,
                        count: 1,
                        scope,
                        ordinal: 0,
                    });
                }
                WalkEvent::Leave(_) => {
                    let frame = stack.pop().expect("every leave follows its enter");
                    self.origin_mut(frame.table, file, frame.origin)
                        .written_node_count = frame.count;
                    if let Some(parent) = stack.last_mut() {
                        parent.count = parent.count.saturating_add(frame.count);
                    }
                }
            }
        }
    }

    /// What `example` documents: the origin of its documented node, in
    /// the header of the file or in the owner that holds the node.
    fn target(&self, example: &hgl_parser::documentation::RunnableExample) -> ExampleTarget {
        let node = &example.owner;
        let owner = node
            .ancestors()
            .find_map(|ancestor| self.owner_nodes.get(&ancestor).copied());
        let position = |nodes: &[SyntaxNode]| {
            nodes
                .iter()
                .position(|each| each == node)
                .map(|index| OriginId(index as u32))
        };
        let documents = owner
            .and_then(|owner| {
                position(&self.written[owner.index()])
                    .map(|origin| Documented::Owner(owner, origin))
            })
            .or_else(|| position(&self.header_nodes).map(Documented::Header))
            .unwrap_or(Documented::Header(OriginId(0)));
        ExampleTarget {
            documents,
            span: node.span(),
            fence: example.at,
            position: example.position as u32,
        }
    }

    /// The ID the next origin of `table` gets.
    fn next_origin(&self, table: Table, file: u32) -> OriginId {
        match table {
            Table::Header => OriginId(self.files[file as usize].origins.len() as u32),
            Table::Owner(owner) => OriginId(self.owners[owner.index()].origins.len() as u32),
        }
    }

    /// Adds a written origin to `table`, keeping its node until lowering. The
    /// first header origin of a fence tree is the fence root.
    fn push_origin(
        &mut self,
        table: Table,
        origin: Origin,
        node: SyntaxNode,
        file: u32,
        fence: bool,
    ) {
        match table {
            Table::Header => {
                let header = &mut self.files[file as usize];
                let id = OriginId(header.origins.len() as u32);
                if fence && header.fence_root.is_none() {
                    header.fence_root = Some(id);
                }
                header.origins.push(origin);
                self.header_nodes.push(node);
            }
            Table::Owner(owner) => {
                self.fresh(owner).origins.push(origin);
                self.written[owner.index()].push(node);
            }
        }
    }

    /// The origin `id` of `table`.
    fn origin_mut(&mut self, table: Table, file: u32, id: OriginId) -> &mut Origin {
        match table {
            Table::Header => &mut self.files[file as usize].origins[id.index()],
            Table::Owner(owner) => &mut self.fresh(owner).origins[id.index()],
        }
    }

    /// Only the current file is mutable. No other store can hold its
    /// owners until the last site index is complete.
    fn fresh(&mut self, owner: OwnerId) -> &mut OwnerBody {
        Arc::get_mut(&mut self.owners[owner.index()]).expect("owner still under construction")
    }

    /// Opens the owner `node` begins: its ID, its key and its role.
    fn open_owner(
        &mut self,
        file: u32,
        parent: Option<OwnerId>,
        nested: bool,
        ordinal: u32,
        node: &SyntaxNode,
        omit: &[Span],
    ) -> OwnerId {
        let id = OwnerId(self.owners.len() as u32);
        if let (Some(parent), true) = (parent, nested) {
            self.fresh(parent).children.push(id);
        }
        self.owners.push(Arc::new(OwnerBody {
            key: SourceOwner {
                file,
                parent,
                ordinal,
                example: false,
            },
            declaration: Descriptor {
                role: declarations::role(node),
                omitted: omit.contains(&node.span()),
                ..Descriptor::default()
            },
            callable_header: String::new(),
            at: OriginId(0),
            roots: Vec::new(),
            primary: 0,
            comparisons: Vec::new(),
            limited_choices: Vec::new(),
            label_returns: Vec::new(),
            order: Vec::new(),
            terms: Vec::new(),
            parents: Default::default(),
            run_configurations: Default::default(),
            term_sites: Vec::new(),
            origins: Vec::new(),
            children: Vec::new(),
            sites: SiteIndex::default(),
            uses: Vec::new(),
            comments: Vec::new(),
            first_token: first_token_span(node),
        }));
        self.written.push(Vec::new());
        self.owner_nodes.insert(node.clone(), id);
        id
    }

    /// Lowers one owner's node to its descriptor, roots and terms, and
    /// records the use at each origin.
    fn lower(&mut self, owner: OwnerId, comparisons: &hgl_parser::Comparisons) {
        let nodes = std::mem::take(&mut self.written[owner.index()]);
        let body =
            Arc::get_mut(&mut self.owners[owner.index()]).expect("owner still under construction");
        body.primary = nodes.len();
        let root = &nodes[0];
        let mut lower = Lower {
            body,
            index: nodes
                .iter()
                .enumerate()
                .map(|(index, node)| (node.clone(), OriginId(index as u32)))
                .collect(),
            owner_nodes: &self.owner_nodes,
            lambdas: Vec::new(),
            uses: vec![None; nodes.len()],
            angles: angles::Angles::new(&nodes, comparisons),
        };
        declarations::owner(&mut lower, root);
        let uses = lower.uses;
        body.callable_header = callable_header(body, root);
        body.parents = super::walk::Parents::of(body);
        body.uses = uses;
    }

    /// Builds the site index of `owner` from its written origins and its
    /// children's indexes. Owners are indexed last first, so a child's
    /// index is ready before its parent's.
    fn index(&mut self, owner: OwnerId) {
        let body = &self.owners[owner.index()];
        let file = self.files[body.key.file as usize].file;
        let mut sites: Vec<(Span, u32, Site)> = body
            .origins
            .iter()
            .enumerate()
            .take(body.primary)
            .map(|(index, origin)| {
                (
                    origin.span,
                    origin.source_order,
                    Site {
                        owner,
                        origin: OriginId(index as u32),
                    },
                )
            })
            .collect();
        for child in &body.children {
            sites.extend(self.owners[child.index()].sites.entries());
        }
        let body = self.fresh(owner);
        body.sites = SiteIndex::new(file, sites);
        // The store is frozen from here: give back what growing left over.
        body.terms.shrink_to_fit();
        body.term_sites.shrink_to_fit();
        body.origins.shrink_to_fit();
        body.roots.shrink_to_fit();
    }
}

/// A callable's overload key uses generic binder positions (GEN-1, GEN-5).
/// The same position stands for the binder and its unqualified references.
fn callable_header(body: &OwnerBody, root: &SyntaxNode) -> String {
    use std::fmt::Write;

    if !matches!(
        body.declaration.role,
        OwnerRole::Function
            | OwnerRole::NativeFunction
            | OwnerRole::Operator
            | OwnerRole::Interface
    ) {
        return String::new();
    }
    let end = root
        .children()
        .find(|node| {
            matches!(
                node.kind(),
                SyntaxKind::ArrowBody | SyntaxKind::Block | SyntaxKind::NativeContractBody
            )
        })
        .map_or(root.span().end, |node| node.span().start);
    let mut header = String::new();
    for token in root
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .take_while(|token| token.span().start < end)
        .filter(|token| !token.kind().is_trivia())
    {
        if !header.is_empty() {
            header.push(' ');
        }
        let generic = body.declaration.generics.iter().position(|binder| {
            binder.name.as_ref().is_some_and(|name| {
                name.span == token.span()
                    || (name.text.as_ref() == token.text()
                        && token.parent().is_some_and(|parent| {
                            use SyntaxKind as K;
                            match parent.kind() {
                                K::NamedType | K::NameExpr | K::ConstraintValue => true,
                                K::PackMemberType | K::PackType => {
                                    tokens(&parent).find(|part| part.kind() == K::Ident)
                                        == Some(token.clone())
                                }
                                _ => false,
                            }
                        }))
            })
        });
        if let Some(slot) = generic {
            write!(header, "${slot}").expect("writing to a string succeeds");
        } else {
            header.push_str(token.text());
        }
    }
    header
}

/// The bytes of a node's first token, whatever its kind: the keyword a
/// declaration starts with, or the documentation comment before it. An
/// empty span at the node's start when it has no token.
fn first_token_span(node: &SyntaxNode) -> Span {
    match node.first_token() {
        Some(token) => token.span(),
        None => Span::empty(node.span().start),
    }
}

/// True for an item node that opens an owner: a declaration, test, test
/// context, `instantiate`, a `bind`, or an application's run or store
/// statement, standing in a file, in a test context or in a test's block.
pub(super) fn is_owner_node(node: &SyntaxNode) -> bool {
    use SyntaxKind as K;
    let item = matches!(
        node.kind(),
        K::FnDecl
            | K::StructDecl
            | K::EnumDecl
            | K::OperatorDecl
            | K::InstantiateDecl
            | K::NativeTypeDecl
            | K::ConstantDecl
            | K::ErrorCodesDecl
            | K::NativeFnDecl
            | K::InterfaceDecl
            | K::AdaptorDecl
            | K::NativeAdaptorDecl
            | K::BindStmt
            | K::TestDecl
            | K::TestContext
            | K::RunStmt
            | K::StoreStmt
    );
    item && node.parent().is_some_and(|parent| match parent.kind() {
        K::SourceFile | K::Fragment | K::TestContext => true,
        K::Block => parent
            .parent()
            .is_some_and(|test| test.kind() == K::TestDecl),
        _ => false,
    })
}

/// The written form of a node.
pub(super) fn form_of(node: &SyntaxNode) -> WrittenForm {
    if node.kind() == SyntaxKind::Literal {
        return tokens(node)
            .next()
            .and_then(|token| WrittenForm::of_literal(token.kind(), token.text()))
            .unwrap_or(WrittenForm::Recovered);
    }
    WrittenForm::of_kind(node.kind()).unwrap_or(WrittenForm::Recovered)
}

/// The tokens directly inside `node`, without whitespace and comments.
pub(super) fn tokens(node: &SyntaxNode) -> impl Iterator<Item = SyntaxToken> {
    node.children_with_tokens()
        .filter_map(|element| element.into_token())
        .filter(|token| !token.kind().is_trivia())
}

/// One owner's lowering: its body under construction, the node of each
/// written origin and back.
pub(super) struct Lower<'a> {
    pub(super) body: &'a mut OwnerBody,
    index: HashMap<SyntaxNode, OriginId>,
    owner_nodes: &'a HashMap<SyntaxNode, OwnerId>,
    angles: angles::Angles<'a>,
    /// The function expressions being lowered, innermost last: the
    /// target of a `return` inside one.
    pub(super) lambdas: Vec<TermId>,
    /// The use each written node lowered to, by its origin.
    uses: Vec<Option<Use>>,
}

/// How deep the builder may call itself before it asks for more stack.
const RED_ZONE: usize = 128 * 1024;
/// How much more stack it asks for at a time.
const STACK_GROWTH: usize = 4 * 1024 * 1024;

impl Lower<'_> {
    /// The written origin of `node`, one of this owner's.
    pub(super) fn origin(&self, node: &SyntaxNode) -> OriginId {
        self.index[node]
    }

    /// True when `node` opens an owner of its own: it is not lowered here.
    pub(super) fn is_owner(&self, node: &SyntaxNode) -> bool {
        self.owner_nodes.contains_key(node) && !self.index.contains_key(node)
    }

    /// Reserves a term made at `site`, before its children are lowered.
    pub(super) fn reserve(&mut self, site: OriginId) -> TermId {
        let id = TermId(self.body.terms.len() as u32);
        self.body.terms.push(Term::Gap {
            surviving: Vec::new(),
        });
        self.body.term_sites.push(site);
        id
    }

    /// Fills a reserved term.
    pub(super) fn set(&mut self, id: TermId, term: Term) {
        self.body.terms[id.index()] = term;
    }

    /// A term with no children, made at `site`, used there.
    pub(super) fn leaf(&mut self, term: Term, site: OriginId) -> Use {
        // GEN-14: a name can be a callee or type in one arm and an
        // expression in the other. Both edges name one occurrence.
        if self.angles.active
            && let Term::Ref(super::terms::NameKey::Lexical(path)) = &term
            && let Some(first) = path.first()
        {
            let next = TermId(self.body.terms.len() as u32);
            let shared = *self.angles.names.entry(first.span).or_insert(next);
            if shared != next {
                return Use {
                    term: shared,
                    at: site,
                };
            }
        }
        let id = self.reserve(site);
        self.set(id, term);
        Use { term: id, at: site }
    }

    /// An atom made at `site`.
    pub(super) fn atom(&mut self, literal: Literal, site: OriginId) -> Use {
        self.leaf(Term::Atom(literal), site)
    }

    /// Adds a synthetic origin.
    pub(super) fn synthetic(
        &mut self,
        form: WrittenForm,
        span: Span,
        tokens: Vec<(TokenRole, TokenSite)>,
        like: OriginId,
        count: u32,
    ) -> OriginId {
        let id = OriginId(self.body.origins.len() as u32);
        let like = self.body.origin(like).clone();
        self.body.origins.push(Origin {
            form,
            span,
            tokens,
            written_node_count: count,
            source_order: like.source_order,
            wrapped: None,
            has_configuration: false,
            arguments: None,
            application: None,
            enclosing_scope: like.enclosing_scope,
            written: false,
        });
        id
    }

    /// A missing required child of `node`, at an empty span at `at`: an
    /// empty gap with zero written nodes.
    pub(super) fn missing(&mut self, node: &SyntaxNode, at: u32) -> Use {
        let parent = self.origin(node);
        let site = self.synthetic(WrittenForm::Missing, Span::empty(at), Vec::new(), parent, 0);
        self.leaf(
            Term::Gap {
                surviving: Vec::new(),
            },
            site,
        )
    }

    /// The insertion site for a child missing from `node`: just after
    /// the last token of kind `after`, or else the node's end.
    pub(super) fn insertion(&self, node: &SyntaxNode, after: &[SyntaxKind]) -> u32 {
        tokens(node)
            .filter(|token| after.contains(&token.kind()))
            .last()
            .map_or(node.span().end, |token| token.span().end)
    }

    /// The use of `inner`'s term at `outer`, an erased wrapper around it:
    /// `(e)` for `e`.
    pub(super) fn wrap(&mut self, outer: OriginId, inner: Use) -> Use {
        self.body.origins[outer.index()].wrapped = Some(inner.at);
        Use {
            term: inner.term,
            at: outer,
        }
    }

    /// Records that origin `outer` stands around `inner` without being
    /// its use: a `-> T` around its type.
    pub(super) fn note_wrapped(&mut self, outer: OriginId, inner: Use) {
        self.body.origins[outer.index()].wrapped = Some(inner.at);
    }

    /// Gives the token at `span` in origin `origin` the role `role`.
    pub(super) fn retag(&mut self, origin: OriginId, span: Span, role: TokenRole) {
        if let Some(token) = self.body.origins[origin.index()]
            .tokens
            .iter_mut()
            .find(|(_, site)| site.span == span)
        {
            token.0 = role;
        }
    }

    /// The return target of a `return` here.
    pub(super) fn return_scope(&self) -> ReturnScope {
        self.lambdas
            .last()
            .map_or(ReturnScope::Owner, |lambda| ReturnScope::Lambda(*lambda))
    }

    /// Lowers any node, asking for more stack first when the nesting is
    /// deep, and records the use it lowered to.
    pub(super) fn lower(&mut self, node: &SyntaxNode) -> Use {
        if let Some(used) = self.uses[self.origin(node).index()] {
            return used;
        }
        let used = stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || self.reading(node));
        self.record(node, used);
        used
    }

    /// Records that `node` lowered to `used`, for written-site lookups
    /// ([`OwnerBody::use_at`]).
    pub(super) fn record(&mut self, node: &SyntaxNode, used: Use) {
        if let Some(origin) = self.index.get(node) {
            self.uses[origin.index()] = Some(used);
        }
    }

    /// Wraps `main` in a `Recovered` gap with the children of `node` it
    /// did not read, when there are any (a recovered subtree keeps its
    /// extent, count and readable children).
    pub(super) fn finish(&mut self, node: &SyntaxNode, main: Use, kids: Kids) -> Use {
        let rest: Vec<SyntaxNode> = kids.rest().filter(|kid| !self.is_owner(kid)).collect();
        if rest.is_empty() {
            return main;
        }
        self.recovered(node, Some(main), &rest)
    }

    /// A `Recovered` gap over `node`, holding `main` and then `rest`, the
    /// children its grammar has no place for, each lowered.
    pub(super) fn recovered(
        &mut self,
        node: &SyntaxNode,
        main: Option<Use>,
        rest: &[SyntaxNode],
    ) -> Use {
        let own = self.origin(node);
        let count = self.body.origin(own).written_node_count;
        let site = self.synthetic(WrittenForm::Recovered, node.span(), Vec::new(), own, count);
        self.body.origins[site.index()].wrapped = main.map(|main| main.at);
        let gap = self.reserve(site);
        let mut surviving: Vec<Use> = main.into_iter().collect();
        surviving.extend(rest.iter().map(|kid| self.lower(kid)));
        self.set(gap, Term::Gap { surviving });
        Use {
            term: gap,
            at: site,
        }
    }

    /// A gap at `node`'s own origin holding its children, each lowered:
    /// what an `Error` node and a node the builder has no reading for
    /// give.
    pub(super) fn gap(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let children: Vec<SyntaxNode> = node.children().filter(|kid| !self.is_owner(kid)).collect();
        let surviving = children.iter().map(|kid| self.lower(kid)).collect();
        self.set(id, Term::Gap { surviving });
        Use { term: id, at: site }
    }
}

/// The `>=` token that closed an angle-bracketed type and stood in for
/// `> =` under LEX-17 recovery, when `annotation` ends with one.
pub(super) fn glued_assign(annotation: &SyntaxNode) -> Option<SyntaxToken> {
    use SyntaxKind as K;
    let first = annotation.first_token()?;
    let mut token = annotation.last_token()?;
    let last = loop {
        if !token.kind().is_trivia() {
            break token;
        }
        if token == first {
            return None;
        }
        token = token.prev_token()?;
    };
    if last.kind() != K::GtEq {
        return None;
    }
    let owner = last.parent()?;
    matches!(
        owner.kind(),
        K::GenericArgs
            | K::TupleType
            | K::ListType
            | K::SetType
            | K::DictType
            | K::RollingWindowType
            | K::EndpointType
            | K::AtomicType
            | K::ResultType
            | K::DeltaType
    )
    .then_some(last)
}

/// Takes, in order, every one of `nodes` not yet `taken` that `wanted`
/// accepts, in one pass: [`Kids::take`] in a loop would start from the first
/// for each one it takes.
pub(super) fn take_all<T: Clone>(
    nodes: &[T],
    taken: &mut [bool],
    wanted: impl Fn(&T) -> bool,
) -> Vec<T> {
    let mut out = Vec::new();
    for (node, taken) in nodes.iter().zip(taken) {
        if !*taken && wanted(node) {
            *taken = true;
            out.push(node.clone());
        }
    }
    out
}

/// The child nodes of a node, each read at most once.
pub(super) struct Kids {
    nodes: Vec<SyntaxNode>,
    taken: Vec<bool>,
}

impl Kids {
    /// The child nodes of `node`.
    pub(super) fn of(node: &SyntaxNode) -> Kids {
        let nodes: Vec<SyntaxNode> = node.children().collect();
        let taken = vec![false; nodes.len()];
        Kids { nodes, taken }
    }

    /// Takes the first child not yet read that `wanted` accepts.
    pub(super) fn take(&mut self, wanted: impl Fn(&SyntaxNode) -> bool) -> Option<SyntaxNode> {
        let index = (0..self.nodes.len())
            .find(|&index| !self.taken[index] && wanted(&self.nodes[index]))?;
        self.taken[index] = true;
        Some(self.nodes[index].clone())
    }

    /// Takes the first child not yet read of kind `kind`.
    pub(super) fn kind(&mut self, kind: SyntaxKind) -> Option<SyntaxNode> {
        self.take(|node| node.kind() == kind)
    }

    /// Takes every child not yet read that `wanted` accepts, in order.
    pub(super) fn all(&mut self, wanted: impl Fn(&SyntaxNode) -> bool) -> Vec<SyntaxNode> {
        take_all(&self.nodes, &mut self.taken, wanted)
    }

    /// Takes the first child not yet read that starts after `offset`
    /// and that `wanted` accepts.
    pub(super) fn after(
        &mut self,
        offset: u32,
        wanted: impl Fn(&SyntaxNode) -> bool,
    ) -> Option<SyntaxNode> {
        self.take(|node| node.span().start >= offset && wanted(node))
    }

    /// The children not read.
    pub(super) fn rest(self) -> impl Iterator<Item = SyntaxNode> {
        self.nodes
            .into_iter()
            .zip(self.taken)
            .filter(|(_, taken)| !taken)
            .map(|(node, _)| node)
    }
}
