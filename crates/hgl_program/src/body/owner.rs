//! File headers, source owners and their descriptors.
//!
//! A *source owner* is a declaration, a named test (a runnable
//! documentation example included), a test context, an application's run
//! or store statement, a `bind`, or an `instantiate` item. Each has one immutable
//! tree of core terms and its own origin table; [`TermId`](super::TermId)s and
//! [`OriginId`]s are local to it. Owner IDs follow file order and lexical
//! preorder, before module assembly. A descriptor carries the
//! declaration's data, names, modifiers and binders, and refers to roots
//! by [`Slot`]; it holds no executable syntax.

use std::sync::Arc;

use hgl_source::{FileId, Span};

use super::origin::{Origin, OriginId, TokenRole, TokenSite};
use super::sites::SiteIndex;
use super::terms::{Binder, Term, Use};

/// An owner's position in the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OwnerId(pub u32);

impl OwnerId {
    /// The position as an index.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// One parsed file: its module line, imports, top-level owners and the
/// origins of what belongs to no owner.
#[derive(Debug, Clone)]
pub struct FileHeader {
    /// The file.
    pub file: FileId,
    /// The file's text and line table: the caller's, or else one made
    /// from the parsed tree's text (`ParsedFile::source`).
    pub source: Arc<hgl_source::SourceFile>,
    /// Where a supplied `inject run_config` starts
    /// (`ParsedFile::supplied_configuration`).
    pub(crate) supplied_configuration: Option<u32>,
    /// The compiler gives this file with every program, as it does Core's
    /// (`ParsedFile::compiler_supplied`).
    pub compiler_supplied: bool,
    /// The starts of written anonymous functions in lexical order (FN-17).
    /// Positions locate the functions, while their indices name them.
    pub(crate) anonymous_starts: Vec<u32>,
    /// The origin of the file's root, a `SourceFile` or a `Fragment`.
    pub root: OriginId,
    /// The `module` or `application` line, when one is written.
    pub module: Option<ModuleHeader>,
    /// The file's `use` lines, in order.
    pub imports: Vec<ImportDescriptor>,
    /// The file's top-level owners, in order.
    pub items: Vec<OwnerId>,
    /// The file's runnable documentation examples (SDOC-9), in order.
    pub(crate) examples: Vec<OwnerId>,
    /// SDOC-9: each test's start and mapped spelling, in file order.
    /// Markdown margins occupy whitespace in this text.
    pub(crate) example_text: Vec<(u32, Box<str>)>,
    /// What each example of `examples` documents, by its owner, in
    /// order. The declarations an example's block holds document nothing.
    pub(crate) example_targets: Vec<(OwnerId, ExampleTarget)>,
    /// The origin of the synthetic `Fragment` that holds the examples'
    /// trees, when the file has any.
    pub(crate) fence_root: Option<OriginId>,
    /// The origins of the root, the module line, the imports and any
    /// recovered tokens between items.
    pub(crate) origins: Vec<Origin>,
    /// The documentation comment attached to an origin of the header
    /// (SDOC-1), by origin, in order.
    pub(crate) comments: Vec<(OriginId, TokenSite)>,
}

impl FileHeader {
    /// SDOC-9: report the original range but quote the code the parser
    /// saw, including for declarations nested inside a runnable fence.
    pub fn spelling(&self, owner: OwnerId, span: Span) -> &str {
        if self.examples.binary_search(&owner).is_ok() {
            let end = self
                .example_text
                .partition_point(|(start, _)| *start <= span.start);
            let (start, text) = &self.example_text[end - 1];
            return &text[(span.start - start) as usize..(span.end - start) as usize];
        }
        &self.source.text()[span.start as usize..span.end as usize]
    }

    /// The origin `id`.
    pub fn origin(&self, id: OriginId) -> &Origin {
        &self.origins[id.index()]
    }

    /// The documentation comment attached to origin `id` (SDOC-1).
    pub fn comment(&self, id: OriginId) -> Option<&TokenSite> {
        comment_of(&self.comments, id)
    }
}

/// What a runnable documentation example documents (SDOC-9): the written
/// node whose comment holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExampleTarget {
    /// The documented node: an origin of the file's header (its module
    /// line) or of an owner.
    pub(crate) documents: Documented,
    /// The documented node's span.
    pub(crate) span: Span,
    /// An empty span at the example's opening fence, in the comment.
    pub(crate) fence: Span,
    /// The example's position among its comment's `Examples:` fences,
    /// from one (SDOC-9).
    pub(crate) position: u32,
}

/// Where a documented node is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Documented {
    /// An origin of the file header: the module or application line.
    Header(OriginId),
    /// An origin of an owner: the declaration, or a member of it.
    Owner(OwnerId, OriginId),
}

/// A file's `module` or `application` line (UNIT-1, UNIT-14).
#[derive(Debug, Clone)]
pub struct ModuleHeader {
    /// True for `application`.
    pub application: bool,
    /// The path's segments, as written.
    pub(crate) path: Vec<TokenSite>,
    /// The part name, `part bootstrap`, when one is written.
    pub(crate) part: Option<TokenSite>,
    /// True when `part` was written without a part name (`syntax.expected_token`),
    /// so the file is not an unnamed module file.
    pub(crate) missing_part: bool,
    /// Where the line is written.
    pub at: OriginId,
    /// Where the path is written, when one is.
    pub path_at: Option<OriginId>,
}

/// One `use` line (UNIT-2).
#[derive(Debug, Clone)]
pub struct ImportDescriptor {
    /// The module path's segments, as written.
    pub(crate) path: Vec<TokenSite>,
    /// The names of `::{a, b}`, as written.
    pub(crate) names: Vec<TokenSite>,
    /// The alias of `as pc`, when one is written.
    pub(crate) alias: Option<TokenSite>,
    /// True when the caller left the line out (`ParsedFile::omit`).
    pub(crate) omitted: bool,
    /// Where the line is written.
    pub at: OriginId,
    /// Where the path is written, when one is.
    pub(crate) path_at: Option<OriginId>,
    /// The bytes of the line's first token, a documentation comment
    /// included; empty at its start when it has none.
    pub(crate) first_token: Span,
}

/// Where an owner sits in its source: no two owners of a store have
/// one key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourceOwner {
    /// The position of its file in [`super::BodyStore::files`].
    pub file: u32,
    /// The owner it is written inside: a test context, a test, or the
    /// declaration whose documentation holds an example.
    pub(crate) parent: Option<OwnerId>,
    /// Its position among its parent's (or its file's) owners, from
    /// zero; an example's, among its file's examples, from zero.
    pub(crate) ordinal: u32,
    /// True for a runnable documentation example (SDOC-9), whose ordinal
    /// counts its file's examples and not its parent's children.
    pub(crate) example: bool,
}

/// GEN-14 alternate preorder. Contiguous origins in a shared subtree
/// need just one range even when many outer choices refer to it.
#[derive(Debug, Clone, Default)]
pub(super) struct ComparisonOrder {
    pub(super) ranges: Vec<std::ops::Range<u32>>,
    /// Commas exposed by a comparison that replaces one entry with several.
    pub(super) separators: Vec<(TokenRole, TokenSite)>,
}

impl ComparisonOrder {
    pub(super) fn push(&mut self, id: OriginId) {
        if let Some(last) = self.ranges.last_mut()
            && last.end == id.0
        {
            last.end += 1;
        } else {
            self.ranges.push(id.0..id.0 + 1);
        }
    }

    pub(super) fn ids(&self) -> impl DoubleEndedIterator<Item = OriginId> + '_ {
        self.ranges
            .iter()
            .flat_map(|range| range.clone().map(OriginId))
    }
}

/// CTRL-6: a `return` that takes the name `case` before a label on its
/// line, and could end before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelReturn {
    /// The name it returns.
    pub name: Span,
    /// The label that follows, as it stands: `case -1:`.
    pub label: String,
    /// From the `return` to the colon of that label: what reads otherwise.
    pub read: Span,
    /// That label as it stands uses nothing that is declared.
    pub plain: bool,
    /// The outermost `switch` or anonymous function around the `return`.
    pub within: Span,
}

/// One owner's body: its descriptor, roots, terms and origins.
#[derive(Debug, Clone)]
pub struct OwnerBody {
    /// Where the owner sits.
    pub key: SourceOwner,
    /// What the owner declares.
    pub declaration: Descriptor,
    /// Callable header tokens, without trivia or the body.
    pub(crate) callable_header: String,
    /// The owner's own origin.
    pub at: OriginId,
    /// The roots, in slot order (written order).
    pub roots: Vec<(Slot, Use)>,
    /// Length of the lossless tree's written prefix in the origin table.
    pub primary: usize,
    /// GEN-14: the written preorder of each alternate subtree by selection.
    pub(super) comparisons: Vec<(super::TermId, ComparisonOrder)>,
    /// GEN-14 choices whose expansion exhausted the enclosing expression's allowance.
    pub(crate) limited_choices: Vec<super::TermId>,
    /// CTRL-6: its `return`s with a second reading, nested owners' left out.
    pub label_returns: Vec<LabelReturn>,
    /// Written preorder after resolution when a comparison was selected.
    pub(super) order: Vec<OriginId>,
    /// The terms. A parent's ID is reserved before its children's.
    pub terms: Vec<Term>,
    /// RUN-6: the braces of each injection binder and run form. Empty
    /// configurations have an origin even when they supply no inputs.
    pub run_configurations: std::collections::BTreeMap<super::terms::TermId, OriginId>,
    /// The incoming edge and occurrence for each reachable term, indexed
    /// once after lowering so every reader uses the same parent traversal.
    pub parents: super::walk::Parents,
    /// For each term, the origin it was made at: its written node, or the
    /// source operation a generated term is blamed on.
    pub term_sites: Vec<OriginId>,
    /// The lossless tree's origins in preorder, followed by synthetic
    /// origins and the additional written nodes of GEN-14 alternatives.
    pub origins: Vec<Origin>,
    /// The owners written inside this one, in order: a test context's
    /// items, a test's helpers. An example is no child of the
    /// declaration whose comment holds it.
    pub children: Vec<OwnerId>,
    /// The site index: written spans to origins, nested owners included.
    pub sites: SiteIndex,
    /// The use lowered at each written origin. A binder, argument list
    /// or owner has no use of its own.
    pub(super) uses: Vec<Option<Use>>,
    /// The documentation comment attached to an origin (SDOC-1), by
    /// origin, in order.
    pub(crate) comments: Vec<(OriginId, TokenSite)>,
    /// The bytes of the owner's first token, a documentation comment
    /// included; empty at its start when it has none.
    pub(crate) first_token: Span,
}

impl OwnerBody {
    /// The entire declaration, statement or test, including its nested owners.
    pub fn span(&self) -> Span {
        self.origin(self.at).span
    }

    /// The origin `id`.
    pub fn origin(&self, id: OriginId) -> &Origin {
        &self.origins[id.index()]
    }

    /// GEN-14: a selected comparison may reuse an origin in a new
    /// position. Nested owners also leave gaps in source order.
    pub(super) fn written_position(&self, id: OriginId) -> usize {
        if self.order.is_empty() {
            return id.index();
        }
        let order = self.origin(id).source_order;
        self.order
            .partition_point(|&id| self.origin(id).source_order < order)
    }

    /// The origin at a position in this owner's selected preorder.
    pub(super) fn written_id(&self, position: usize) -> OriginId {
        if self.order.is_empty() {
            OriginId(position as u32)
        } else {
            self.order[position]
        }
    }

    /// Written origins in this owner's part of the subtree, root first.
    /// The preorder counts include nested owners, whose origins are in
    /// separate tables. Stop at the preorder limit even on equal spans.
    pub fn written_subtree(&self, root: OriginId) -> impl Iterator<Item = (OriginId, &Origin)> {
        let origin = self.origin(root);
        let end = origin
            .source_order
            .saturating_add(origin.written_node_count);
        let limit = if self.order.is_empty() {
            self.primary
        } else {
            self.order.len()
        };
        (self.written_position(root)..limit)
            .map(move |index| {
                let id = self.written_id(index);
                (id, self.origin(id))
            })
            .take_while(move |(_, item)| item.source_order < end)
    }

    /// GEN-14: a written node of a retained comparison trial.
    pub(crate) fn comparison_origin(&self, id: OriginId) -> bool {
        id.index() >= self.primary && self.origin(id).written
    }

    /// The use written at this exact site, including an erased wrapper.
    pub fn use_at(&self, at: OriginId) -> Option<Use> {
        self.uses.get(at.index()).copied().flatten()
    }

    /// GEN-14: the arms and replacement inputs of a list entry choice.
    pub(crate) fn entry_choice(
        &self,
        id: super::terms::TermId,
    ) -> Option<(&[super::terms::Arm], &[super::terms::Input])> {
        use super::terms::{Head, Primitive, Term};
        let Term::Select { arms, .. } = self.term(id) else {
            return None;
        };
        let [_, comparison] = arms.as_slice() else {
            return None;
        };
        match self.term(comparison.body.term) {
            Term::Apply {
                head: Head::Primitive(Primitive::Entries),
                inputs,
            } => Some((arms, inputs)),
            _ => None,
        }
    }

    /// The term `id`.
    pub fn term(&self, id: super::terms::TermId) -> &Term {
        &self.terms[id.index()]
    }

    /// The origin term `id` was made at.
    pub fn term_site(&self, id: super::terms::TermId) -> OriginId {
        self.term_sites[id.index()]
    }

    /// The root of `slot`, when the owner has one.
    pub fn root(&self, slot: Slot) -> Option<Use> {
        self.roots
            .iter()
            .find(|(each, _)| *each == slot)
            .map(|(_, root)| *root)
    }

    /// The documentation comment attached to origin `id` (SDOC-1).
    pub fn comment(&self, id: OriginId) -> Option<&TokenSite> {
        comment_of(&self.comments, id)
    }
}

/// The comment of `id` in a sorted comment table.
fn comment_of(comments: &[(OriginId, TokenSite)], id: OriginId) -> Option<&TokenSite> {
    comments
        .binary_search_by_key(&id, |(origin, _)| *origin)
        .ok()
        .map(|index| &comments[index].1)
}

/// What an owner declares.
#[derive(Debug, Clone, Default)]
pub struct Descriptor {
    /// What sort of owner it is.
    pub role: OwnerRole,
    /// Its name as written, when it has one.
    pub name: Option<TokenSite>,
    /// Its modifier words, in order: `export`, `const`, `impl`, `native`,
    /// `abstract`, `integration_test`, and an operator's name after `impl`.
    pub(crate) modifiers: Vec<TokenSite>,
    /// Its `export` word (UNIT-3), when it has one.
    pub(crate) export: Option<TokenSite>,
    /// True for `const fn` and `native const fn` (FN-1, NATIVE-1).
    pub(crate) constant: bool,
    /// True for `impl fn` and `native impl fn` (GEN-4, NATIVE-1).
    pub(crate) implementation: bool,
    /// GEN-39a: a function declared with `dispatch`.
    pub(crate) dispatch: bool,
    /// MESH-1: a function declared with `mesh`.
    pub(crate) mesh: bool,
    /// True for an `abstract struct` (TYPE-6).
    pub abstract_struct: bool,
    /// True for `integration_test` (TST-17).
    pub(crate) integration: bool,
    /// The duration of a test's `@timeout(...)` (TST-17), when written.
    pub(crate) timeout: Option<TokenSite>,
    /// Its annotations (`@suppress_warning`, `@timeout`), by origin.
    pub(crate) annotations: Vec<OriginId>,
    /// Its generic parameters (GEN-1, GEN-13, GEN-17).
    pub generics: Vec<Binder>,
    /// Where its generic parameter list `<…>` is written, when it has
    /// one, an empty one included.
    pub generic_list: Option<OriginId>,
    /// Its configuration parameters (FN-18).
    pub configuration: Vec<Binder>,
    /// GEN-45 order statements, by their written `ordered` token.
    pub order_statements: Vec<TokenSite>,
    /// The entries of its configuration list that the grammar has no
    /// parameter for, in written order (FN-18, ERR-9).
    pub recovered_configuration: Vec<RecoveredEntry>,
    /// Its parameters (FN-5).
    pub parameters: Vec<Binder>,
    /// True for an interface whose parameters, options or result type the
    /// parser could not read whole: that is reported, and its shape is
    /// not judged (SVC-2, ERR-9).
    pub unread_shape: bool,
    /// Its fields, enum members, native properties or operator
    /// properties.
    pub members: Vec<Binder>,
    /// An operator's `properties<…> { … }` clauses (GEN-9), in order.
    pub properties: Vec<PropertyClause>,
    /// True for `-> ref T` (FN-15).
    pub reference_result: bool,
    /// Where the result's `-> T` is written, which holds its `ref`
    /// (FN-16), when one is.
    pub result_at: Option<OriginId>,
    /// True when the caller left the owner out (`ParsedFile::omit`).
    pub(crate) omitted: bool,
}

/// A configuration list entry the parser could not read as a parameter,
/// such as the ellipsis of a pack (FN-18, ERR-9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveredEntry {
    /// Where it is written.
    pub(crate) at: OriginId,
    /// The first word in it that no configuration parameter may carry,
    /// by its span.
    pub forbidden: Option<(Span, ForbiddenWord)>,
}

/// A word no configuration parameter may carry (FN-18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForbiddenWord {
    /// The `...` of a pack.
    Pack,
    /// `ref`.
    Ref,
    /// `var`.
    Var,
}

/// One `properties<i64, f64> { associative, identity = 0 }` clause of
/// an operator (GEN-9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyClause {
    /// Where the clause is written.
    pub at: OriginId,
    /// Its domain types: the roots `Slot::PropertyDomain(n)` for each
    /// `n` of the range.
    pub domain: std::ops::Range<u32>,
    /// Its properties: the positions in [`Descriptor::members`] of the
    /// range.
    pub members: std::ops::Range<u32>,
}

/// What sort of owner it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OwnerRole {
    /// `fn`, `const fn` or `impl fn`.
    #[default]
    Function,
    /// `native fn`, with or without a contract body.
    NativeFunction,
    /// `operator`.
    Operator,
    /// `struct`.
    Struct,
    /// `enum`.
    Enum,
    /// `native type`.
    NativeType,
    /// `const name: T = value`.
    Constant,
    /// `instantiate`.
    Instantiate,
    /// `feed`, `subscribe`, `request`, `publish` or `channel` (SVC-2). Which
    /// one is its word, the last of the descriptor's modifiers.
    Interface,
    /// `adaptor name serves a, b { … }` (SVC-10).
    Adaptor,
    /// `native adaptor name serves c`, with or without a contract body
    /// (SVC-30).
    NativeAdaptor,
    /// `errors { … }` (ERR-16).
    ErrorCodes,
    /// `test name { … }` or `integration_test name { … }`.
    Test,
    /// A runnable documentation example (SDOC-9).
    Example,
    /// `test { … }`.
    TestContext,
    /// An application's run statement (RUN-1).
    RunItem,
    /// An application's store statement (UNIT-14).
    StoreItem,
    /// A `bind`, an application's or a test's (SVC-11).
    Bind,
}

impl OwnerRole {
    /// The role's name, as dumps print it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            OwnerRole::Function => "function",
            OwnerRole::NativeFunction => "native_function",
            OwnerRole::Operator => "operator",
            OwnerRole::Struct => "struct",
            OwnerRole::Enum => "enum",
            OwnerRole::NativeType => "native_type",
            OwnerRole::Constant => "constant",
            OwnerRole::Instantiate => "instantiate",
            OwnerRole::Interface => "interface",
            OwnerRole::Adaptor => "adaptor",
            OwnerRole::NativeAdaptor => "native_adaptor",
            OwnerRole::ErrorCodes => "error_codes",
            OwnerRole::Test => "test",
            OwnerRole::Example => "example",
            OwnerRole::TestContext => "test_context",
            OwnerRole::RunItem => "run",
            OwnerRole::StoreItem => "store",
            OwnerRole::Bind => "bind",
        }
    }
}

/// What a root is for. The order of the variants is written order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    /// The written type of generic value parameter `n`.
    GenericType(u32),
    /// The default of generic parameter `n`.
    GenericDefault(u32),
    /// The type of configuration parameter `n`.
    ConfigType(u32),
    /// The default of configuration parameter `n`.
    ConfigDefault(u32),
    /// The type of parameter `n`.
    ParamType(u32),
    /// The default of parameter `n`.
    ParamDefault(u32),
    /// The result type.
    Result,
    /// Interface `n` of an adaptor's `serves` (SVC-10), lowered as an
    /// instantiation is: a name and the generic arguments after it.
    Served(u32),
    /// The condition in a GEN-45 order statement.
    OrderCondition,
    /// The `requires` clause.
    Requires,
    /// The condition of `expect` line `n` (FN-20).
    Expect(u32),
    /// The code `expect` line `n` lists, a string atom (FN-20).
    ExpectCode(u32),
    /// Struct base `n`.
    Base(u32),
    /// The type of member `n`: a field or a native property.
    MemberType(u32),
    /// The value of member `n`: a field default or override, an enum
    /// member's number, an operator property's value.
    MemberValue(u32),
    /// Domain type `n` of an operator's `properties<…>` clauses, counted
    /// across the clauses (GEN-9).
    PropertyDomain(u32),
    /// A constant's type.
    Type,
    /// A constant's value.
    Value,
    /// Instantiation `n` of an `instantiate` item (GEN-8).
    Instantiation(u32),
    /// Code `n` of an `errors` block (ERR-16).
    ErrorCode(u32),
    /// A native implementation's contract body (NATIVE-3, SVC-30).
    Contract,
    /// The body.
    Body,
    /// Children the declaration's grammar has no place for, kept
    /// readable after recovery.
    Recovered,
}

impl Slot {
    /// The slot's name, as dumps print it.
    pub(crate) fn name(self) -> String {
        match self {
            Slot::GenericType(n) => format!("generic_type[{n}]"),
            Slot::GenericDefault(n) => format!("generic_default[{n}]"),
            Slot::ConfigType(n) => format!("config_type[{n}]"),
            Slot::ConfigDefault(n) => format!("config_default[{n}]"),
            Slot::ParamType(n) => format!("param_type[{n}]"),
            Slot::ParamDefault(n) => format!("param_default[{n}]"),
            Slot::Result => "result".to_string(),
            Slot::Served(n) => format!("served[{n}]"),
            Slot::OrderCondition => "order_condition".to_string(),
            Slot::Requires => "requires".to_string(),
            Slot::Expect(n) => format!("expect[{n}]"),
            Slot::ExpectCode(n) => format!("expect_code[{n}]"),
            Slot::Base(n) => format!("base[{n}]"),
            Slot::MemberType(n) => format!("member_type[{n}]"),
            Slot::MemberValue(n) => format!("member_value[{n}]"),
            Slot::PropertyDomain(n) => format!("property_domain[{n}]"),
            Slot::Type => "type".to_string(),
            Slot::Value => "value".to_string(),
            Slot::Instantiation(n) => format!("instantiation[{n}]"),
            Slot::ErrorCode(n) => format!("error_code[{n}]"),
            Slot::Contract => "contract".to_string(),
            Slot::Body => "body".to_string(),
            Slot::Recovered => "recovered".to_string(),
        }
    }

    /// True for a slot a descriptor binder already names: the dump prints
    /// it on the binder's line.
    pub(crate) fn on_binder(self) -> bool {
        matches!(
            self,
            Slot::GenericType(_)
                | Slot::GenericDefault(_)
                | Slot::ConfigType(_)
                | Slot::ConfigDefault(_)
                | Slot::ParamType(_)
                | Slot::ParamDefault(_)
                | Slot::MemberType(_)
                | Slot::MemberValue(_)
        )
    }
}
