//! Arguments and call operands retained through trials and deferred reads.
//! They share the immutable store, so cloning one never copies a subtree.
//! The borrowed view is the same Written used by the direct readers.

use std::collections::HashMap;
use std::sync::Arc;

use hgl_diagnostics::Location;
use hgl_source::Span;

use super::{Typer, Written};
use crate::body::terms::{
    Aggregate, CoreName, Head, Literal, Match, NameKey, Operand, Primitive, Role,
};
use crate::body::{BodyStore, OwnerBody, OwnerId, Site, Slot, Term, TermId, TokenSite, Use, walk};
use crate::program::{Binding, Declaration, DeclarationKind, Program};

/// The role of a typed expression whose source a later check still needs.
/// A capture shares its report location with the call it covers (ERR-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Read {
    /// ERR-7: an operation awaiting its concrete phase.
    Capture,
    /// FN-19: a pack selection in a temporal read.
    Pack,
    /// EXPR-7: the key of a collection projection.
    Key,
    /// TYPE-7: a constructor waiting for a concrete operand type.
    EnumInput,
    /// GEN-12: an argument that needs a settled parameter type.
    Contextual,
    /// GEN-13: a named call whose dependent defaults can be omitted.
    Defaults,
    /// FN-1: a projected value read with substituted const inputs.
    Projection,
    /// CTRL-16: the selected branch can replace a written argument.
    Branch,
    /// TIME-8, FMT-3: a call checked again after graph inference.
    Checked,
    /// GEN-7: an operand of a graph symbol awaiting its candidate.
    Symbol,
    /// EXPR-10: an option of a graph symbol awaiting its candidate.
    Option,
    /// GEN-7, EXPR-6: a Boolean operation awaiting its operands.
    Logic,
    /// GEN-7, EXPR-2: the argument list of a deferred named operator call.
    Operator,
    /// TYPE-7, TYPE-14, EXPR-9: a leaf that can take its type from its
    /// place later: an implied member, an empty collection or `null`.
    Leaf,
    /// CTRL-10, EXPR-2: such a leaf as a tail, below the statement or
    /// argument wrapper that shares its span. Read from the leaf's record.
    Tail,
    /// FN-19, TIME-9: a pack selection an endpoint reads, wrapper included.
    /// Read from the pack read's record.
    Selection,
    /// EXPR-15: an assignment whose place a later check reports.
    Assignment,
    /// GEN-8: a call written with explicit generic arguments.
    Generics,
}

impl Read {
    /// The record this role reads: two roles share their reader's record.
    fn stored(self) -> Self {
        match self {
            Self::Tail => Self::Leaf,
            Self::Selection => Self::Pack,
            role => role,
        }
    }

    /// A sparse role records only some reads. Its absence is an answer.
    fn sparse(self) -> bool {
        matches!(self, Self::Leaf | Self::Tail | Self::Generics)
    }
}

/// These HIR roles lack a separate identity after cloning.
type ReadKey = (OwnerId, Read, Location);

/// The sources retained by one body reading. HIR clones keep their typed
/// location and role. Only the typer keeps the corresponding use. A trial
/// can fill this table without rollback because the site depends solely
/// on the written occurrence, never on the selected type or candidate.
#[derive(Clone, Debug, Default)]
pub(crate) struct ReadSources {
    // Allocate only for a read with deferred operands. A graph instance
    // shares the lexical records until it reads another operand.
    records: Option<Arc<HashMap<ReadKey, Site>>>,
}

impl ReadSources {
    /// Whether the lexical graph needs to pass anything to its instances.
    pub(super) fn is_empty(&self) -> bool {
        self.records.is_none()
    }
}

impl<'a> Typer<'a> {
    /// Retain the occurrence as the typed operand is made.
    pub(super) fn retain_read(&mut self, role: Read, at: Location, node: Written<'_>) {
        debug_assert_eq!(node.at(), at);
        self.retain_site(role, at, node.site());
    }

    /// Retain a written occurrence that has no term of its own, such as
    /// an argument list (EXPR-2).
    pub(super) fn retain_site(&mut self, role: Read, at: Location, site: Site) {
        let key = (site.owner, role, at);
        let records = self.sources.records.get_or_insert_default();
        let saved = Arc::make_mut(records).entry(key).or_insert(site);
        debug_assert_eq!(*saved, site);
    }

    /// Use only when the caller has HIR alone. The current owner distinguishes
    /// an instance's source from any operand supplied by another declaration.
    pub(super) fn retained_operand(&self, role: Read, at: Location) -> Option<Written<'a>> {
        let root = self.env.read_root();
        let site = self
            .sources
            .records
            .as_ref()
            .and_then(|records| records.get(&(root.owner, role.stored(), at)).copied());
        if site.is_none() && role.sparse() {
            #[cfg(debug_assertions)]
            self.assert_unrecorded(role, at);
            return None;
        }
        let site = self.carried_site(site, at)?;
        match role {
            // ERR-7, TIME-1: an equal-span argument or statement has no
            // operation of its own. Preserve that distinction until #1617.
            Read::Pack | Read::Capture => self.operation(site),
            // EXPR-6: Boolean settlement keeps its operation-only lookup.
            Read::Logic => self.operation(site),
            // EXPR-2: the list leads back to the application it belongs to.
            Read::Operator => {
                let origin = self.env.tree().origin(site).application?;
                self.env.program.at_site(Site { origin, ..site })
            }
            Read::Tail => self
                .env
                .program
                .at_site(unwrapped_tail(self.env.tree(), site)?),
            _ => self.env.program.at_site(site),
        }
    }

    /// Migration check for #1645: a sparse role leaves unrecorded only
    /// what its readers would not act on.
    #[cfg(debug_assertions)]
    fn assert_unrecorded(&self, role: Read, at: Location) {
        let found = self.operand_at(at);
        let found = match role {
            Read::Tail => found.and_then(|node| {
                let site = Site {
                    owner: node.owner,
                    origin: node.used.at,
                };
                let site = unwrapped_tail(self.env.tree(), site)?;
                self.env.program.at_site(site)
            }),
            _ => found,
        };
        let Some(node) = found else {
            return;
        };
        match role {
            Read::Leaf | Read::Tail => {
                debug_assert!(
                    !contextual_leaf(&node.retain()),
                    "unrecorded leaf at {at:?}"
                );
            }
            Read::Generics => debug_assert!(
                self.env
                    .call_of(node.owner, node.used)
                    .is_none_or(|call| call.arguments.is_empty()),
                "unrecorded generics at {at:?}"
            ),
            _ => {}
        }
    }
}

/// TYPE-7, TYPE-14, EXPR-9: a written leaf whose place can give its type.
pub(super) fn contextual_leaf(node: &SourceUse) -> bool {
    let leaf = node.clone().ungrouped();
    (leaf.direct() && leaf.implied()) || leaf.empty_collection() || leaf.view().null()
}

/// CTRL-10, EXPR-2: a tail or positional payload can share its wrapper's span.
fn unwrapped_tail(store: &BodyStore, site: Site) -> Option<Site> {
    let origin = store.origin(site);
    if matches!(
        origin.form,
        crate::body::WrittenForm::Expr | crate::body::WrittenForm::Arg
    ) {
        return Some(Site {
            origin: origin.wrapped?,
            ..site
        });
    }
    Some(site)
}

/// An operand whose lifetime can outlast the typer that first read it.
#[derive(Clone)]
pub(crate) struct SourceUse {
    /// The analysis this occurrence belongs to.
    pub(super) store: Arc<BodyStore>,
    /// The owner of both indices in the use.
    pub(crate) owner: OwnerId,
    /// The term and its written occurrence, including grouping.
    pub(crate) used: Use,
}

impl PartialEq for SourceUse {
    fn eq(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.used == other.used
            && Arc::ptr_eq(&self.store, &other.store)
    }
}

impl std::fmt::Debug for SourceUse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.site().fmt(f)
    }
}

impl Declaration {
    /// The complete written declaration, including any annotations.
    pub(super) fn extent(&self, program: &Program) -> Span {
        let body = program.body_tree.owner(self.typing_owner());
        body.origin(body.at).span
    }

    /// A declaration operand in its own file and lexical environment.
    pub(super) fn source_root(&self, program: &Program, slot: Slot) -> Option<SourceUse> {
        let owner = self.typing_owner();
        let root = program.body_tree.owner(owner).root(slot)?;
        Some(program.operand_use(owner, root).retain())
    }

    /// GEN-3: the predicate of the declaration's requires clause.
    pub(super) fn requirement(&self, program: &Program) -> Option<SourceUse> {
        self.source_root(program, Slot::Requires)
    }
}

impl SourceUse {
    /// Borrow the operand without changing its use or owner.
    pub(super) fn view(&self) -> Written<'_> {
        Written {
            store: &self.store,
            owner: self.owner,
            used: self.used,
        }
    }

    /// Reach another term in this owner.
    pub(super) fn to(&self, used: Use) -> Self {
        self.view().to(used).retain()
    }

    /// The owner of the origin and term.
    pub(crate) fn body(&self) -> &OwnerBody {
        self.view().body()
    }

    /// The operation, beneath any recovered wrapper.
    pub(crate) fn term(&self) -> &Term {
        self.view().term()
    }

    /// Origin of the written operand.
    pub(crate) fn site(&self) -> Site {
        self.view().site()
    }

    /// Range to report, grouping included.
    pub(crate) fn span(&self) -> Span {
        self.view().span()
    }

    /// Location in the operand's defining file.
    pub(crate) fn at(&self) -> Location {
        self.view().at()
    }

    /// The spelling retained for diagnostics and constant arguments.
    pub(super) fn text(&self) -> &str {
        self.view().text()
    }

    /// UNIT-10: the identifier of a bare, unqualified lexical reference.
    pub(super) fn bare_name(&self) -> Option<&str> {
        self.view().bare_name()
    }

    /// EXPR-1: take off transparent parentheses.
    pub(super) fn ungrouped(&self) -> Self {
        self.view().ungrouped().retain()
    }

    /// The name written by a reference or a construction.
    pub(super) fn name(&self) -> Option<TokenSite> {
        self.view().name().cloned()
    }

    /// Direct tokens including the names of binders.
    pub(super) fn tokens(&self) -> impl Iterator<Item = &TokenSite> {
        walk::tokens(self.body(), self.used)
    }

    /// Whether this use is at its own term, outside any erased group.
    pub(super) fn direct(&self) -> bool {
        self.site().origin == self.body().term_site(self.view().own().used.term)
    }

    /// A lexical reference written as an expression (UNIT-10).
    pub(super) fn is_name(&self) -> bool {
        self.direct() && matches!(self.term(), Term::Ref(NameKey::Lexical(_)))
    }

    /// UNIT-8: a qualified path cannot denote an intrinsic spelling.
    pub(super) fn qualified(&self) -> bool {
        walk::written_path(self.body(), self.used)
            .is_some_and(|path| path.iter().any(TokenSite::is_qualifier))
    }

    /// FN-17: an explicit specialization without an invocation.
    pub(super) fn reference(&self) -> bool {
        self.direct()
            && matches!(
                self.term(),
                Term::Apply {
                    head: Head::Primitive(Primitive::Specialize),
                    ..
                }
            )
    }

    /// FN-14: a static anonymous function.
    pub(super) fn lambda(&self) -> bool {
        matches!(self.term(), Term::Lambda { .. })
    }

    /// EXPR-2: the callable of an ordinary invocation, distinct from
    /// the name made at a generic construction.
    pub(super) fn callee(&self) -> Option<Self> {
        let Term::Apply {
            head: Head::Callable(callee),
            ..
        } = self.term()
        else {
            return None;
        };
        if !self.direct() || walk::written_callee(self.body(), self.used).is_some() {
            return None;
        }
        self.view().child_use(*callee).map(Written::retain)
    }

    /// GEN-14: only the constructor arm supplies inputs. Resolution
    /// and generic argument lookup stay at the original run.
    pub(super) fn construction(&self) -> Self {
        if let Term::Select { arms, .. } = self.term()
            && let Some(arm) = arms.first()
            && matches!(
                arm.test,
                Match::Static(crate::body::terms::StaticChoice::Constructor { .. })
            )
        {
            return self.to(arm.body);
        }
        self.clone()
    }

    /// EXPR-2: argument list origin, including its parentheses.
    pub(super) fn list_site(&self) -> Option<Site> {
        let site = self.site();
        Some(Site {
            origin: self.store.origin(site).arguments?,
            ..site
        })
    }

    /// Where the argument list is written for scope and diagnostic checks.
    pub(super) fn list_at(&self) -> Location {
        self.list_site().map_or_else(
            || self.at(),
            |site| Location::new(self.at().file, self.store.origin(site).span),
        )
    }

    /// EXPR-10: includes an empty configuration during recovery.
    pub(super) fn configured(&self) -> bool {
        self.store.origin(self.site()).has_configuration
    }

    /// The configuration inputs of this call in written order.
    pub(super) fn configuration(&self) -> impl Iterator<Item = (TokenSite, Self)> {
        self.view().inputs().iter().filter_map(|input| {
            let Role::Configuration(label) = &input.role else {
                return None;
            };
            Some((label.clone(), self.view().child_use(input.value)?.retain()))
        })
    }

    /// FN-19: spread operands before any expansion.
    pub(super) fn spreads(&self) -> impl Iterator<Item = Self> {
        self.view()
            .inputs()
            .iter()
            .filter(|i| i.role == Role::Spread)
            .filter_map(|input| self.view().child_use(input.value).map(Written::retain))
    }

    /// Walk written operations once in source order, including this one.
    pub(super) fn operations(&self) -> impl Iterator<Item = Self> {
        walk::written(self.body(), [self.used])
            .into_iter()
            .map(|w| {
                self.to(Use {
                    term: w.term,
                    at: w.site,
                })
            })
    }

    /// Visit in written order, skipping the descendants of a use when
    /// the visitor returns false. EXPR-15 shares the place of a compound
    /// update with its operator, so a tree walk could revisit a whole
    /// nested index block at each incoming edge.
    pub(super) fn visit(&self, mut descend: impl FnMut(&Self) -> bool) {
        let mut seen = std::collections::HashSet::new();
        let mut pending = vec![self.clone()];
        while let Some(node) = pending.pop() {
            if seen.insert(node.view().own().used.term) && descend(&node) {
                let start = pending.len();
                pending.extend(node.parts());
                pending[start..].reverse();
            }
        }
    }

    /// A direct operand in written order. Generated uses at the same
    /// origin are operations, so callers decide which edges to follow.
    pub(super) fn parts(&self) -> impl Iterator<Item = Self> + use<> {
        let mut edges = self.term().edges();
        edges.sort_by_key(|(_, u)| self.body().origin(u.at).source_order);
        let root = self.clone();
        edges
            .into_iter()
            .filter_map(move |(_, u)| root.view().child_use(u).map(Written::retain))
    }

    /// A named input of an operation.
    pub(super) fn operand(&self, slot: Operand) -> Option<Self> {
        self.view().operand(slot).map(Written::retain)
    }

    /// FN-19: a type input names a type even though both forms of
    /// lexical reference lower to Ref.
    pub(super) fn type_input(&self) -> bool {
        use crate::body::{terms::ReadMode, walk::Edge};
        let Some((parent, edge)) = self.body().parents.parent(self.used.term) else {
            return false;
        };
        match edge {
            Edge::Annotation | Edge::ParamAnnotation(_) | Edge::Result => true,
            Edge::Input(index) => self.view().to(parent).inputs()[index].mode == ReadMode::Type,
            _ => false,
        }
    }

    /// Follow a named edge only if its value was written.
    pub(super) fn child(&self, used: Use) -> Option<Self> {
        self.view().child_use(used).map(Written::retain)
    }

    /// FN-19: the sequence or pack whose keys the loop visits.
    pub(super) fn iteration_domain(&self) -> Option<Self> {
        let Term::Iterate { domain, .. } = self.term() else {
            return None;
        };
        self.child(*domain)
    }

    /// FN-19: the expression collected on each pass.
    pub(super) fn iteration_body(&self) -> Option<Self> {
        let Term::Iterate { body, .. } = self.term() else {
            return None;
        };
        self.child(*body)
    }

    /// CTRL-1: the guard of an if, excluding static selections.
    pub(super) fn guard(&self) -> Option<Self> {
        let Term::Select { arms, .. } = self.term() else {
            return None;
        };
        let Match::Boolean(test) = arms.first()?.test else {
            return None;
        };
        self.child(test)
    }

    /// CTRL-1: the body of the selected Boolean branch, if written.
    pub(super) fn branch(&self, yes: bool) -> Option<Self> {
        let Term::Select { arms, .. } = self.term() else {
            return None;
        };
        let arm = arms.iter().find(|arm| {
            matches!(
                (&arm.test, yes),
                (Match::Boolean(_), true) | (Match::Default, false)
            )
        })?;
        self.child(arm.body)
    }

    /// GEN-3: membership uses element and domain. Other relations and
    /// connectives use the left and right slots.
    pub(super) fn predicate_pair(&self) -> Option<(Self, Self)> {
        let (left, right) = match self.predicate()? {
            crate::body::terms::Predicate::Membership => (Operand::Element, Operand::Domain),
            _ => (Operand::Left, Operand::Right),
        };
        Some((self.operand(left)?, self.operand(right)?))
    }

    /// The term in the enclosing slot. Only the primary use of a
    /// recovery gap stands for the whole expression, never an extra.
    pub(super) fn outer_term(&self) -> TermId {
        walk::outer_term(self.body(), self.used.term)
    }

    /// The enclosing operation and the role this occurrence plays in it.
    pub(super) fn parent_edge(&self) -> Option<(Self, walk::Edge)> {
        let (parent, edge) = self.body().parents.parent(self.outer_term())?;
        let used = Use {
            term: parent.term,
            at: self.body().term_site(parent.term),
        };
        Some((self.to(used), edge))
    }

    /// The enclosing operation through parentheses and recovery.
    pub(super) fn parent(&self) -> Option<Self> {
        self.parent_edge().map(|(parent, _)| parent)
    }

    /// CTRL-10: the tail value of a block without its statement wrapper.
    pub(super) fn tail(&self) -> Option<Self> {
        let Term::Region {
            tail: Some(tail), ..
        } = self.term()
        else {
            return None;
        };
        let at = self.body().origin(tail.at).wrapped.unwrap_or(tail.at);
        Some(self.to(Use { at, ..*tail }))
    }

    /// EXPR-9: the empty sequence and brace literals need an expected type.
    pub(super) fn empty_collection(&self) -> bool {
        matches!(
            self.view().aggregate(),
            Some(Aggregate::Sequence | Aggregate::Braces)
        ) && self.view().inputs().is_empty()
    }

    /// EXPR-5: literals exclude the absent entry and generated member names.
    pub(super) fn literal(&self) -> bool {
        matches!(self.term(),Term::Atom(l) if !matches!(l, Literal::Absent|Literal::Member(_)|Literal::Unbounded|Literal::Category(_)))
    }

    /// TYPE-7: a member without a receiver.
    pub(super) fn implied(&self) -> bool {
        matches!(
            self.term(),
            Term::Apply {
                head: Head::Identity(CoreName::GetAttr),
                ..
            }
        ) && self.operand(Operand::Base).is_none()
    }

    /// CTRL-10: blocks can affect local flow even in a tentative read.
    pub(super) fn block(&self) -> bool {
        // CTRL-10: a braced block and an arrow both lower to a region.
        matches!(self.term(), Term::Region { .. })
            && self.store.origin(self.site()).form == crate::body::WrittenForm::Block
    }

    /// CTRL-10: only blocks consisting of literal expressions are replayable.
    pub(super) fn ordered_block(&self) -> bool {
        self.operations()
            .filter(Self::block)
            .any(|b| b.parts().any(|part| !part.literal()))
    }

    /// CTRL-10: an expression conditional, excluding static alternatives.
    pub(super) fn conditional(&self) -> bool {
        matches!(self.term(), Term::Select {arms,..} if arms.first().is_some_and(|arm|matches!(arm.test, Match::Boolean(_))))
    }

    /// ERR-13: an unqualified ok or err callee.
    pub(super) fn result_tag(&self) -> Option<bool> {
        let callee = self.callee()?;
        if !callee.is_name() || callee.qualified() {
            return None;
        }
        match callee.name()?.text.as_ref() {
            "ok" => Some(true),
            "err" => Some(false),
            _ => None,
        }
    }

    /// TYPE-14 and ERR-2: an operand without an independent type.
    pub(super) fn needs_place(&self) -> bool {
        self.view().null() || self.implied() || self.ungrouped().result_tag().is_some()
    }
}

impl<'a> Typer<'a> {
    /// UNIT-10: resolve a name in its original owner.
    pub(super) fn binding(&self, node: &SourceUse) -> Option<&'a Binding> {
        self.env.program.binding_of(node.owner, node.used)
    }

    /// Declarations named by an operand.
    pub(super) fn named_declarations(&self, node: &SourceUse) -> Option<(usize, &'a [usize])> {
        match self.binding(node)? {
            Binding::Declarations {
                module,
                declarations,
            } => Some((*module, declarations)),
            Binding::Local { .. } => None,
        }
    }

    /// UNIT-13: the module constant an operand names, if it names one,
    /// with the type it is written with. A constant is no `var`, so
    /// neither it nor a place inside it is assigned (EXPR-3, EXPR-18,
    /// GEN-20).
    pub(super) fn module_constant(
        &self,
        node: &SourceUse,
    ) -> Option<(&'a Declaration, Option<&'a crate::types::Type>)> {
        let (module, declarations) = self.named_declarations(node)?;
        let module = &self.env.program.modules[module];
        let (declaration, position) = declarations.iter().find_map(|&position| {
            let declaration = &module.declarations[position];
            (declaration.kind == DeclarationKind::Constant).then_some((declaration, position))
        })?;
        // TYPE-14: the type the constant is written with is what the
        // assigned expression is read against.
        let ty = match module.details.get(position) {
            Some(crate::types::Detail::Constant(ty)) => Some(ty),
            _ => None,
        };
        Some((declaration, ty))
    }
}

impl SourceUse {
    /// EXPR-9: only a single unquoted word can stand for a field.
    pub(super) fn field_name(&self) -> Option<TokenSite> {
        if !self.direct() || self.qualified() {
            return None;
        }
        match self.term() {
            Term::Ref(_) => self.name(),
            Term::Atom(Literal::Bool(_) | Literal::Null) => self.tokens().next().cloned(),
            _ => None,
        }
    }

    /// EXPR-9: a bracket literal.
    pub(super) fn sequence(&self) -> bool {
        self.view().aggregate() == Some(Aggregate::Sequence)
    }

    /// FN-19: a computed pack.
    pub(super) fn pack_comprehension(&self) -> bool {
        matches!(
            self.term(),
            Term::Iterate {
                collect: crate::body::terms::CollectionMode::Pack,
                ..
            }
        )
    }
}

/// EXPR-1: the expression inside grouping.
pub(super) fn ungrouped(node: SourceUse) -> SourceUse {
    node.ungrouped()
}

/// TYPE-14: the null literal.
pub(super) fn written_null(node: &SourceUse) -> bool {
    node.view().null()
}

/// CTRL-10: a block with state to replay.
pub(super) fn has_ordered_block(node: &SourceUse) -> bool {
    node.ordered_block()
}

/// TYPE-14, ERR-2: an operand that needs its place.
pub(super) fn takes_its_type(node: &SourceUse) -> bool {
    node.needs_place()
}

/// The text a call retains for its constant argument.
pub(super) fn constant_text(node: &SourceUse) -> String {
    node.text().trim().to_owned()
}

/// GEN-2: keep the default in its own declaration.
pub(super) fn generic_default(
    program: &Program,
    declaration: &Declaration,
    generic: &crate::types::GenericParameter,
) -> Option<SourceUse> {
    super::constants::generic_default(program, declaration, generic).map(Written::retain)
}

/// UNIT-7: a parameter's default in the defining owner.
pub(super) fn default_at(
    program: &Program,
    declaration: &Declaration,
    parameter: &crate::types::Parameter,
) -> Option<SourceUse> {
    super::constants::default_at(program, declaration, parameter).map(Written::retain)
}

impl Typer<'_> {
    /// FN-14: local bindings available to this read.
    pub(super) fn source_local(&self, node: &SourceUse) -> Option<crate::hir::LocalId> {
        self.local_use(node.view())
    }

    /// A retained operand read through ordinary expression dispatch.
    pub(super) fn read_source(
        &mut self,
        node: &SourceUse,
        expected: Option<&crate::Type>,
    ) -> crate::hir::Expr {
        self.expression(node, expected)
    }

    /// A constant argument is read in its own file.
    pub(super) fn source_constant(
        &self,
        node: &SourceUse,
        expected: Option<&crate::Type>,
    ) -> Result<crate::types::ConstantValue, crate::constant::Fault> {
        self.read_value(node.view(), expected)
    }
}

impl SourceUse {
    /// GEN-3: an operation in a requirement.
    pub(super) fn predicate(&self) -> Option<crate::body::terms::Predicate> {
        match self.term() {
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(p)),
                ..
            } => Some(*p),
            _ => None,
        }
    }
    /// GEN-3: a named predicate.
    pub(super) fn constraint_call(&self) -> bool {
        self.predicate() == Some(crate::body::terms::Predicate::Call)
    }
}
impl Typer<'_> {
    /// TIME-9: only unbound names and names from Core denote endpoint forms.
    pub(super) fn language_name(&self, node: &SourceUse) -> bool {
        match self.binding(node) {
            None => true,
            Some(Binding::Declarations { module, .. }) => Some(*module) == self.env.program.core(),
            Some(Binding::Local { .. }) => false,
        }
    }
}

impl SourceUse {
    /// GEN-3: generic parameters read in this condition.
    pub(super) fn generic_reads(&self, program: &Program) -> impl Iterator<Item = Location> {
        walk::references(self.body(), self.used).filter_map(move |used| {
            match program.binding_of(self.owner, used) {
                Some(Binding::Local {
                    at,
                    kind: crate::program::LocalKind::GenericParameter,
                }) => Some(*at),
                _ => None,
            }
        })
    }
}
