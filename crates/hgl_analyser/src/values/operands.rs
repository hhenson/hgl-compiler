//! Arguments and call operands retained through trials and deferred reads.
//! They share the immutable store, so cloning one never copies a subtree.
//! The borrowed view is the same Written used by the direct readers.
//! Context-dependent lookups live here so `written` can inspect a use
//! without depending on the typing state.

use super::read_state::{ExpressionFit, ValueUse};
pub(crate) use crate::program_tables::SourceUse;
use crate::values::written::OperandUses;
use easy_ext::ext;
use std::sync::Arc;

use hgl_diagnostics::Location;
use hgl_source::Span;

use super::{Typer, Written};
use crate::body::terms::{
    Aggregate, CollectionMode, CoreName, Head, Literal, Match, NameKey, Operand, Predicate,
    Primitive, Role,
};
use crate::body::{BodyStore, OwnerBody, Site, Slot, Term, TermId, TokenSite, Use, walk};
use crate::hir::LocalId;
use crate::program::{Binding, Declaration, DeclarationKind, Program};
pub(super) use crate::program_tables::{Read, ReadSources};
use crate::signals::is_signal;
use crate::types::Type;

impl<'a> Typer<'a> {
    /// ERR-7 and ERR-8: this application supplies the boundary's callable
    /// and options. An application nested inside an argument does not.
    pub(super) fn names_captured_call(&self, call: Written<'_>) -> bool {
        self.modes.callable().is_some_and(|site| {
            call.arguments()
                .next()
                .is_some_and(|(_, first)| first.site() == site)
        })
    }

    /// EXPR-2: omit the callable already supplied by a capture.
    pub(super) fn supplied<'b>(
        &self,
        call: Written<'b>,
    ) -> impl Iterator<Item = (Option<&'b TokenSite>, Written<'b>)> + use<'b> {
        let callable = self.modes.callable();
        call.arguments()
            .filter(move |(_, value)| callable != Some(value.site()))
    }

    /// The outermost site with the extent of `source`: the argument or the
    /// statement an expression is the whole of (EXPR-2, CTRL-10). In
    /// preorder it immediately precedes its child. A read of the
    /// expression itself starts at its own site, [`Self::operation`].
    pub(super) fn carried_site(&self, source: Option<Site>) -> Option<Site> {
        let root = self.env.read_root();
        source.map(|site| self.env.tree().outer_site(root, site))
    }
    /// The operation at an exact written occurrence, without unwrapping it.
    /// ERR-7, TIME-1: an argument or statement can have exactly the same
    /// span, but it has no argument list or base of its own.
    pub(super) fn operation(&self, site: Site) -> Option<Written<'a>> {
        let value = self.env.program.at_site(site)?.own();
        (value.body().term_site(value.used.term) == site.origin).then_some(value)
    }
}

impl Typer<'_> {
    /// UNIT-10, FN-14: use the resolved reference. A forbidden capture
    /// has already been reported and supplies no local value. ERR-14: the
    /// name of a `let` that holds a whole input is that input.
    pub(super) fn local_use(&self, node: Written<'_>) -> Option<crate::hir::LocalId> {
        let local = self.name_use(node)?;
        Some(self.held_input(local).unwrap_or(local))
    }

    /// The temporal input whose endpoint the `let` `local` holds (ERR-14).
    pub(super) fn held_input(&self, local: crate::hir::LocalId) -> Option<crate::hir::LocalId> {
        match self.flow.locals()[local].holds.as_ref()? {
            crate::hir::Held::Input(input) => self.flow.declared().get(input).copied(),
            crate::hir::Held::Child | crate::hir::Held::Entry(_) => None,
        }
    }

    /// The local whose name is written, a `let` that holds a whole input
    /// among them ([`Typer::held_input`]).
    pub(super) fn name_use(&self, node: Written<'_>) -> Option<crate::hir::LocalId> {
        let crate::program::Binding::Local { at, kind } =
            self.env.program.binding_of(node.owner, node.used)?
        else {
            return None;
        };
        self.flow.declared().get(at).copied().filter(|&local| {
            !self.is_capture(local) || (kind.capture_allowed() && !self.is_capability(local))
        })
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

    /// The name by which `node` reads the temporal input `local`: a `let`
    /// that holds it (ERR-14), or `local` itself. The read is kept, for a
    /// test of it to find that name again ([`Typer::kept_name`]).
    pub(super) fn read_name(&mut self, local: LocalId, node: &SourceUse) -> LocalId {
        let Some(name) = self.holder(local, node.view()) else {
            return local;
        };
        // A group and an argument share the term, and so its one site.
        let own = node.view().own();
        let site = Site {
            owner: own.owner,
            origin: own.body().term_site(own.used.term),
        };
        self.retain_site(Read::Held, node.at(), site);
        name
    }

    /// The name that the read of `local` at `at` was written with.
    pub(super) fn kept_name(&self, local: LocalId, at: Location) -> LocalId {
        self.retained_operand(Read::Held, at)
            .and_then(|node| self.holder(local, node))
            .unwrap_or(local)
    }

    /// The `let` that `node` names, where it holds the input `local`.
    fn holder(&self, local: LocalId, node: Written<'_>) -> Option<LocalId> {
        self.name_use(node)
            .filter(|&name| self.held_input(name) == Some(local))
    }

    /// Use only when the caller has HIR alone. The current owner distinguishes
    /// an instance's source from any operand supplied by another declaration.
    /// A leaf, a tail and generic arguments are recorded only where a later
    /// reader acts on them, so their absence is an answer.
    pub(super) fn retained_operand(&self, role: Read, at: Location) -> Option<Written<'a>> {
        let root = self.env.read_root();
        let site = self
            .sources
            .records
            .as_ref()
            .and_then(|records| records.get(&(root.owner, role.stored(), at)).copied());
        // ERR-7, ERR-14, TIME-1: a pack read or a capture is the operation
        // that was retained, and not a statement or an argument that has
        // the same span and no operation of its own. ERR-14: so is the name
        // that an input is read by.
        if matches!(role, Read::Pack | Read::Capture | Read::Held) {
            return self.operation(site?);
        }
        let site = self.carried_site(site)?;
        match role {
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
}

/// True when a branch's value is `null`, `.member` or another operand
/// that needs its place (TYPE-7, TYPE-14, ERR-2).
pub(super) fn branch_takes_its_type(branch: &SourceUse) -> bool {
    branch_has_tail(branch, takes_its_type)
}

/// True when a branch's value, found as [`branch_takes_its_type`] finds
/// it, is `null`. An `ok(...)` or `err(...)` waits for its place too, and is
/// no null (ERR-2).
pub(super) fn branch_is_null(branch: &SourceUse) -> bool {
    let branch = &ungrouped(branch.clone());
    match branch.term() {
        Term::Region { .. } if branch.block() => {
            branch.tail().is_some_and(|value| branch_is_null(&value))
        }
        Term::Select { .. } if branch.conditional() => [true, false]
            .into_iter()
            .filter_map(|yes| branch.branch(yes))
            .any(|inner| branch_is_null(&inner)),
        _ => written_null(branch),
    }
}

/// ERR-2: true when a branch's value, found as [`branch_takes_its_type`]
/// finds it, is an `ok(...)` or an `err(...)`.
pub(super) fn branch_is_tagged(branch: &SourceUse) -> bool {
    branch_has_tail(branch, |tail| tail.result_tag().is_some())
}

/// TYPE-7, TYPE-14, EXPR-9: a written leaf whose place can give its type.
pub(super) fn contextual_leaf(node: Written<'_>) -> bool {
    let leaf = node.ungrouped();
    (leaf.direct() && leaf.implied()) || leaf.empty_collection() || leaf.null()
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

/// The operands a declaration writes.
#[ext(DeclarationOperands)]
impl Declaration {
    /// The complete written declaration, including any annotations.
    pub(crate) fn extent(&self, program: &Program) -> Span {
        let body = program.body_tree.owner(self.typing_owner());
        body.origin(body.at).span
    }

    /// A declaration operand in its own file and lexical environment.
    pub(crate) fn source_root(&self, program: &Program, slot: Slot) -> Option<SourceUse> {
        let owner = self.typing_owner();
        let root = program.body_tree.owner(owner).root(slot)?;
        Some(program.operand_use(owner, root).retain())
    }

    /// GEN-3: the predicate of the declaration's requires clause.
    pub(crate) fn requirement(&self, program: &Program) -> Option<SourceUse> {
        self.source_root(program, Slot::Requires)
    }

    /// GEN-3: an incomplete requires clause has an insertion site,
    /// but no condition for the solver to test.
    pub(crate) fn written_condition(&self, program: &Program) -> Option<SourceUse> {
        // A cold TYPE-18 query outside a declaration uses an ownerless stand-in.
        self.owner?;
        self.requirement(program)
            .filter(|node| node.store.origin(node.site()).is_written())
    }

    /// GEN-7b, GEN-7c: what the body of this declaration is judged by: its
    /// `requires`, or the one side of an `||` in it that is being tried
    /// ([`Program::assume_side`]). A call of the declaration is held to
    /// [`Self::written_condition`].
    pub(crate) fn stated_condition(&self, program: &Program) -> Option<SourceUse> {
        self.owner?;
        program
            .assumed_side(self.typing_owner())
            .or_else(|| self.written_condition(program))
    }
}

/// NATIVE-2, GEN-3c: expose the plain conjuncts of a requirement.
pub(crate) fn native_relation(
    program: &Program,
    declaration: &Declaration,
    slot: Slot,
) -> Vec<crate::signatures::Relation> {
    use crate::signatures::Relation;

    let Some(condition) = declaration
        .source_root(program, slot)
        .filter(|node| node.store.origin(node.site()).is_written())
    else {
        return Vec::new();
    };
    let mut clauses = Vec::new();
    conjoined_terms(
        &condition,
        &|node| node.predicate() != Some(Predicate::And),
        &mut clauses,
    );
    clauses
        .into_iter()
        .map(|condition| {
            // Preserve the whole condition for folding and written comparisons.
            let used = condition.used;
            let (predicate, relation) = condition.matching_predicate();
            match (predicate, relation.predicate_pair()) {
                (Some(Predicate::Membership), Some((left, right))) => {
                    let right = right.ungrouped();
                    if right.constraint_set() {
                        Relation::Membership(
                            used,
                            left.ungrouped().used,
                            right.parts().map(|part| part.ungrouped().used).collect(),
                        )
                    } else {
                        Relation::Other(used, predicate, None)
                    }
                }
                (Some(op @ (Predicate::Equal | Predicate::NotEqual)), Some((left, right))) => {
                    Relation::Comparison(op, left.ungrouped().used, right.ungrouped().used, used)
                }
                _ => Relation::Other(used, predicate, existential_type_operand(&relation)),
            }
        })
        .collect()
}

/// The type operand in an existential test of the form `any X in types(Ps) { X == T }`.
fn existential_type_operand(condition: &SourceUse) -> Option<Use> {
    if condition.quantifier()? != CollectionMode::Any {
        return None;
    }
    let (view, _) = pack_view(condition.iteration_domain()?)?;
    if view.bare_name()? != "types" {
        return None;
    }
    let bound = condition.quantifier_name()?.text.as_ref();
    let body = condition.iteration_body()?.condition_term();
    if body.predicate()? != Predicate::Equal {
        return None;
    }
    let (left, right) = body.predicate_pair()?;
    let left = left.ungrouped();
    let right = right.ungrouped();
    let names_type = |node: &SourceUse| {
        node.is_name()
            || node.named_type()
            || matches!(
                node.term(),
                Term::Ref(NameKey::Builtin(_))
                    | Term::Apply {
                        head: Head::Primitive(Primitive::Type(_) | Primitive::Specialize),
                        ..
                    }
            )
    };
    if left.bare_name() == Some(bound) && names_type(&right) {
        Some(right.used)
    } else if right.bare_name() == Some(bound) && names_type(&left) {
        Some(left.used)
    } else {
        None
    }
}

/// Select terms only from the condition itself and the sides of `&&`.
pub(super) fn conjoined_terms(
    node: &SourceUse,
    take: &dyn Fn(&SourceUse) -> bool,
    terms: &mut Vec<SourceUse>,
) {
    let node = &node.condition_term();
    if take(node) {
        terms.push(node.clone());
    } else if node.predicate() == Some(Predicate::And) {
        for side in node.parts() {
            conjoined_terms(&side, take, terms);
        }
    }
}

/// The parts of a retained operand, as of a borrowed one.
#[ext(SourceOperands)]
impl SourceUse {
    /// CTRL-5: all statements in a discarded block, including its tail.
    pub(crate) fn statements(&self) -> impl Iterator<Item = SourceUse> {
        let steps = match self.term() {
            Term::Region { steps, tail } => Some(steps.iter().chain(tail.iter())),
            _ => None,
        };
        steps.into_iter().flatten().map(|step| self.to(*step))
    }

    /// TIME-8: a capability declaration.
    pub(crate) fn injection(&self) -> bool {
        matches!(
            self.term(),
            Term::Apply {
                head: Head::Primitive(Primitive::Capability),
                ..
            }
        )
    }

    /// Borrow the operand without changing its use or owner.
    pub(crate) fn view(&self) -> Written<'_> {
        Written {
            store: &self.store,
            owner: self.owner,
            used: self.used,
        }
    }

    /// Reach another term in this owner.
    pub(crate) fn to(&self, used: Use) -> Self {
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
    pub(crate) fn text(&self) -> &str {
        self.view().text()
    }

    /// UNIT-10: the identifier of a bare, unqualified lexical reference.
    pub(crate) fn bare_name(&self) -> Option<&str> {
        self.view().bare_name()
    }

    /// EXPR-1: take off transparent parentheses.
    pub(crate) fn ungrouped(&self) -> Self {
        self.view().ungrouped().retain()
    }

    /// The name written by a reference or a construction.
    pub(crate) fn name(&self) -> Option<TokenSite> {
        self.view().name().cloned()
    }

    /// Direct tokens including the names of binders.
    pub(crate) fn tokens(&self) -> impl Iterator<Item = &TokenSite> {
        walk::tokens(self.body(), self.used)
    }

    /// Whether this use is at its own term, outside any erased group.
    pub(crate) fn direct(&self) -> bool {
        self.view().direct()
    }

    /// A lexical reference written as an expression (UNIT-10).
    pub(crate) fn is_name(&self) -> bool {
        self.direct() && matches!(self.term(), Term::Ref(NameKey::Lexical(_)))
    }

    /// UNIT-8: a qualified path cannot denote an intrinsic spelling.
    pub(crate) fn qualified(&self) -> bool {
        walk::written_path(self.body(), self.used)
            .is_some_and(|path| path.iter().any(TokenSite::is_qualifier))
    }

    /// FN-17: an explicit specialization without an invocation.
    pub(crate) fn reference(&self) -> bool {
        self.direct()
            && matches!(
                self.term(),
                Term::Apply {
                    head: Head::Primitive(Primitive::Specialize),
                    ..
                }
            )
    }

    /// FN-17, SVC-3a: a function given with no generic arguments, by its
    /// name alone or a service with its options in braces,
    /// `quotes{path: "venue.b"}`. What it is given to says what its
    /// generic parameters are.
    pub(crate) fn bare_function(&self) -> bool {
        self.is_name()
            || (self.reference()
                && !self
                    .view()
                    .inputs()
                    .iter()
                    .any(|input| input.role == Role::Generic))
    }

    /// FN-14: a static anonymous function.
    pub(crate) fn lambda(&self) -> bool {
        matches!(self.term(), Term::Lambda { .. })
    }

    /// EXPR-1, EXPR-2: all readers, including instance replay and
    /// candidate probes, see the same callable through grouping.
    pub(crate) fn callee(&self) -> Option<SourceUse> {
        self.written_callable().map(|callee| callee.ungrouped())
    }

    /// The original operand for reading a callee as an expression.
    /// A generic construction has its own name instead (GEN-8).
    pub(crate) fn written_callable(&self) -> Option<SourceUse> {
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
    pub(crate) fn construction(&self) -> Self {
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
    pub(crate) fn list_site(&self) -> Option<Site> {
        let site = self.site();
        Some(Site {
            origin: self.store.origin(site).arguments?,
            ..site
        })
    }

    /// Where the argument list is written for scope and diagnostic checks.
    pub(crate) fn list_at(&self) -> Location {
        self.list_site().map_or_else(
            || self.at(),
            |site| Location::new(self.at().file, self.store.origin(site).span),
        )
    }

    /// EXPR-10: includes an empty configuration during recovery.
    pub(crate) fn configured(&self) -> bool {
        self.store.origin(self.site()).has_configuration
    }

    /// The configuration inputs of this call in written order.
    pub(crate) fn configuration(&self) -> impl Iterator<Item = (TokenSite, SourceUse)> {
        self.view().inputs().iter().filter_map(|input| {
            let Role::Configuration(label) = &input.role else {
                return None;
            };
            Some((label.clone(), self.view().child_use(input.value)?.retain()))
        })
    }

    /// FN-19: spread operands before any expansion.
    pub(crate) fn spreads(&self) -> impl Iterator<Item = SourceUse> {
        self.view()
            .inputs()
            .iter()
            .filter(|i| i.role == Role::Spread)
            .filter_map(|input| self.view().child_use(input.value).map(Written::retain))
    }

    /// Walk written operations once in source order, including this one.
    pub(crate) fn operations(&self) -> impl Iterator<Item = SourceUse> {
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
    pub(crate) fn visit(&self, mut descend: impl FnMut(&Self) -> bool) {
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
    pub(crate) fn parts(&self) -> impl Iterator<Item = SourceUse> {
        let mut edges = self.term().edges();
        edges.sort_by_key(|(_, u)| self.body().origin(u.at).source_order);
        let root = self.clone();
        edges
            .into_iter()
            .filter_map(move |(_, u)| root.view().child_use(u).map(Written::retain))
    }

    /// A named input of an operation.
    pub(crate) fn operand(&self, slot: Operand) -> Option<SourceUse> {
        self.view().operand(slot).map(Written::retain)
    }

    /// FN-19: a type input names a type even though both forms of
    /// lexical reference lower to Ref.
    pub(crate) fn type_input(&self) -> bool {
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
    pub(crate) fn child(&self, used: Use) -> Option<SourceUse> {
        self.view().child_use(used).map(Written::retain)
    }

    /// FN-19: the sequence or pack whose keys the loop visits.
    pub(crate) fn iteration_domain(&self) -> Option<SourceUse> {
        let Term::Iterate { domain, .. } = self.term() else {
            return None;
        };
        self.child(*domain)
    }

    /// FN-19: the expression collected on each pass.
    pub(crate) fn iteration_body(&self) -> Option<SourceUse> {
        let Term::Iterate { body, .. } = self.term() else {
            return None;
        };
        self.child(*body)
    }

    /// CTRL-1: the guard of an if, excluding static selections.
    pub(crate) fn guard(&self) -> Option<SourceUse> {
        let Term::Select { arms, .. } = self.term() else {
            return None;
        };
        let Match::Boolean(test) = arms.first()?.test else {
            return None;
        };
        self.child(test)
    }

    /// CTRL-1: the body of the selected Boolean branch, if written.
    pub(crate) fn branch(&self, yes: bool) -> Option<SourceUse> {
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

    /// GEN-36: match `!(a == b)` as a nonbinding inequality. Only the
    /// operands come from the equality, never its binding predicate.
    pub(crate) fn matching_predicate(self) -> (Option<Predicate>, SourceUse) {
        let predicate = self.predicate();
        if predicate == Some(Predicate::Not)
            && let Some(inner) = self.operand(Operand::Sole)
        {
            let inner = inner.condition_term();
            if inner.predicate() == Some(Predicate::Equal) {
                return (Some(Predicate::NotEqual), inner);
            }
        }
        (predicate, self)
    }

    /// GEN-3: membership uses element and domain. Other relations and
    /// connectives use the left and right slots.
    pub(crate) fn predicate_pair(&self) -> Option<(SourceUse, SourceUse)> {
        let (left, right) = match self.predicate()? {
            Predicate::Membership => (Operand::Element, Operand::Domain),
            _ => (Operand::Left, Operand::Right),
        };
        Some((self.operand(left)?, self.operand(right)?))
    }

    /// The term in the enclosing slot. Only the primary use of a
    /// recovery gap stands for the whole expression, never an extra.
    pub(crate) fn outer_term(&self) -> TermId {
        walk::outer_term(self.body(), self.used.term)
    }

    /// The enclosing operation and the role this occurrence plays in it.
    pub(crate) fn parent_edge(&self) -> Option<(SourceUse, walk::Edge)> {
        let (parent, edge) = self.body().parents.parent(self.outer_term())?;
        let used = Use {
            term: parent.term,
            at: self.body().term_site(parent.term),
        };
        Some((self.to(used), edge))
    }

    /// The name this operand is given under, `name` of `f(name: value)`
    /// (EXPR-2).
    pub(crate) fn label(&self) -> Option<TokenSite> {
        let (parent, edge) = self.parent_edge()?;
        let (Term::Apply { inputs, .. }, walk::Edge::Input(index)) = (parent.term(), edge) else {
            return None;
        };
        match &inputs.get(index)?.role {
            Role::Labelled(label) => Some(label.clone()),
            _ => None,
        }
    }

    /// The enclosing operation through parentheses and recovery.
    pub(crate) fn parent(&self) -> Option<SourceUse> {
        self.parent_edge().map(|(parent, _)| parent)
    }

    /// FN-10: whether this is the operand of an operator, a range or a
    /// projection with no parentheses around it, which the parser rejects
    /// where it is an anonymous function.
    pub(crate) fn bare_operand(&self) -> bool {
        self.parent().is_some_and(|parent| {
            // `g += e` holds a whole value in the slot of an operand: the
            // operator stands where the assignment does.
            let compound = parent.parent().is_some_and(|outer| {
                outer.site() == parent.site()
                    && matches!(
                        outer.term(),
                        Term::Apply {
                            head: Head::Primitive(Primitive::Store),
                            ..
                        }
                    )
            });
            !compound
                && matches!(
                    parent.term(),
                    Term::Apply {
                        head: Head::Identity(_) | Head::Primitive(Primitive::Range),
                        ..
                    }
                )
                && [
                    Operand::Base,
                    Operand::Left,
                    Operand::Right,
                    Operand::Sole,
                    Operand::Lower,
                    Operand::Upper,
                ]
                .into_iter()
                .filter_map(|slot| parent.operand(slot))
                .any(|operand| operand.at() == self.at())
        })
    }

    /// CTRL-10: the tail value of a block without its statement wrapper.
    pub(crate) fn tail(&self) -> Option<SourceUse> {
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
    pub(crate) fn empty_collection(&self) -> bool {
        self.view().empty_collection()
    }

    /// EXPR-5: literals exclude the absent entry and generated member names.
    pub(crate) fn literal(&self) -> bool {
        matches!(self.term(),Term::Atom(l) if !matches!(l, Literal::Absent|Literal::KeyPart(..)|Literal::Member(_)|Literal::Unbounded|Literal::Category(_)))
    }

    /// TYPE-7: a member without a receiver.
    pub(crate) fn implied(&self) -> bool {
        self.view().implied()
    }

    /// EXPR-3: a member or index written directly as a place.
    pub(crate) fn projection(&self) -> bool {
        self.direct()
            && matches!(
                self.term(),
                Term::Apply {
                    head: Head::Identity(CoreName::GetAttr | CoreName::GetItem),
                    ..
                }
            )
            && !self.implied()
    }

    /// CTRL-10: blocks can affect local flow even in a tentative read.
    pub(crate) fn block(&self) -> bool {
        // CTRL-10: a braced block and an arrow both lower to a region.
        matches!(self.term(), Term::Region { .. })
            && self.store.origin(self.site()).form == crate::body::WrittenForm::Block
    }

    /// CTRL-10: only blocks consisting of literal expressions are replayable.
    pub(crate) fn ordered_block(&self) -> bool {
        self.operations()
            .filter(Self::block)
            .any(|b| b.parts().any(|part| !part.literal()))
    }

    /// CTRL-10: a block that does something before its value. Reading it
    /// again would declare or assign again; a block of a value alone would not.
    pub(crate) fn stateful_block(&self) -> bool {
        self.operations()
            .filter(Self::block)
            .any(|block| matches!(block.term(), Term::Region { steps, .. } if !steps.is_empty()))
    }

    /// CTRL-10: an expression conditional, excluding static alternatives.
    pub(crate) fn conditional(&self) -> bool {
        matches!(self.term(), Term::Select {arms,..} if arms.first().is_some_and(|arm|matches!(arm.test, Match::Boolean(_))))
    }

    /// ERR-13: an unqualified ok or err callee.
    pub(crate) fn result_tag(&self) -> Option<bool> {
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
    pub(crate) fn needs_place(&self) -> bool {
        self.view().null() || self.implied() || self.ungrouped().result_tag().is_some()
    }

    /// EXPR-9: only a single unquoted word can stand for a field.
    pub(crate) fn field_name(&self) -> Option<TokenSite> {
        walk::field_name(self.body(), self.used).cloned()
    }

    /// EXPR-9: a bracket literal.
    pub(crate) fn sequence(&self) -> bool {
        self.view().aggregate() == Some(Aggregate::Sequence)
    }

    /// FN-19: a computed pack.
    pub(crate) fn pack_comprehension(&self) -> bool {
        matches!(
            self.term(),
            Term::Iterate {
                collect: crate::body::terms::CollectionMode::Pack,
                ..
            }
        )
    }

    /// GEN-15: test an operation beneath transparent constraint groups.
    pub(crate) fn condition_term(&self) -> Self {
        let term = self.view().own().used.term;
        self.to(crate::body::Use {
            term,
            at: self.body().term_site(term),
        })
    }

    /// GEN-3: an operation in a requirement.
    pub(crate) fn predicate(&self) -> Option<Predicate> {
        match self.term() {
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(p)),
                ..
            } => Some(*p),
            _ => None,
        }
    }

    /// The value of an integer literal as it is written, with no sign.
    pub(crate) fn whole_number(&self) -> Option<u64> {
        match self.term() {
            Term::Atom(Literal::Integer(text)) => text.replace('_', "").parse().ok(),
            _ => None,
        }
    }

    /// GEN-10: a universal or existential test, distinct from a pack loop.
    pub(crate) fn quantifier(&self) -> Option<CollectionMode> {
        match self.term() {
            Term::Iterate {
                collect: mode @ (CollectionMode::All | CollectionMode::Any),
                ..
            } => Some(*mode),
            _ => None,
        }
    }

    /// GEN-10: the name bound on each pass of a quantifier.
    pub(crate) fn quantifier_name(&self) -> Option<&TokenSite> {
        let Term::Iterate { binders, .. } = self.term() else {
            return None;
        };
        binders.first()?.name.as_ref()
    }

    /// GEN-3: a named predicate.
    pub(crate) fn constraint_call(&self) -> bool {
        self.predicate() == Some(Predicate::Call)
    }

    /// EXPR-6: the operands of an `&&` or `||` of two values, after the
    /// left one with which it does not evaluate the right.
    pub(crate) fn value_connective(&self) -> Option<(bool, SourceUse, SourceUse)> {
        let Term::Apply {
            head: Head::Identity(CoreName::Binary(operator)),
            ..
        } = self.term()
        else {
            return None;
        };
        let skips = crate::constant::skipping(*operator)?;
        Some((
            skips,
            self.operand(Operand::Left)?,
            self.operand(Operand::Right)?,
        ))
    }

    /// Whether this node is a symbol with its operands, grouping aside.
    pub(crate) fn is_operation(&self) -> bool {
        matches!(
            self.term(),
            Term::Apply {
                head: Head::Identity(CoreName::Binary(_) | CoreName::Unary(_)),
                ..
            }
        )
    }

    /// A symbol or a named call whose binding may be an operator.
    pub(crate) fn may_select_operator(&self) -> bool {
        self.is_operation() || self.callee().is_some()
    }

    /// Include calls below aggregates and short-circuit connectives.
    pub(crate) fn has_value_operator(&self) -> bool {
        self.operations().any(|node| node.may_select_operator())
    }

    /// GEN-3: generic parameters read in this condition.
    pub(crate) fn generic_reads(&self, program: &Program) -> impl Iterator<Item = Location> {
        crate::constant::generic_reads(program, (self.owner, self.used))
    }

    /// GEN-3: a generic option can occupy a written type name. A lexical
    /// reference alone also represents an expression or a Boolean condition.
    pub(crate) fn named_type(&self) -> bool {
        crate::body::walk::form(self.body(), self.used) == crate::body::WrittenForm::NamedType
    }

    /// GEN-3: a written set of alternatives for membership.
    pub(crate) fn constraint_set(&self) -> bool {
        self.direct() && self.view().aggregate() == Some(Aggregate::Braces)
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

/// EXPR-1: the expression inside grouping.
pub(super) fn ungrouped(node: SourceUse) -> SourceUse {
    node.ungrouped()
}

/// TYPE-14: the null literal.
pub(super) fn written_null(node: &SourceUse) -> bool {
    node.view().null()
}

/// What the place of an argument given to a parameter of type `ty` says of
/// it. TYPE-12: any connection supplies a `signal`, which "is a complete
/// temporal input constraint with no readable payload". So that place says
/// nothing, and an operator, a list or an `if` given to it is judged as
/// where nothing is expected of it. A `null` alone is read against it, as it
/// is no value of a `signal` (TYPE-14).
pub(super) fn argument_place<'t>(ty: &'t Type, node: &SourceUse) -> Option<&'t Type> {
    (!is_signal(ty) || written_null(node)).then_some(ty)
}

/// CTRL-10: a block with state to replay.
pub(super) fn has_ordered_block(node: &SourceUse) -> bool {
    node.ordered_block()
}

/// TYPE-14, ERR-2: an operand that needs its place.
pub(super) fn takes_its_type(node: &SourceUse) -> bool {
    node.needs_place()
}

/// Whether an argument has no complete type without its expected place.
pub(super) fn needs_argument_place(node: &SourceUse) -> bool {
    let node = node.ungrouped();
    takes_its_type(&node) || node.empty_collection()
}

/// CTRL-10: a constructor supplies a block's tail with its field type.
/// Only the contextual leaves that field settlement can replay wait.
pub(super) fn field_needs_argument_place(node: &SourceUse) -> bool {
    let mut tail = node.ungrouped();
    if !tail.block() {
        return needs_argument_place(&tail);
    }
    while let Some(value) = tail.tail() {
        tail = ungrouped(value);
    }
    written_null(&tail) || tail.implied() || tail.empty_collection()
}

/// CTRL-10, EXPR-9, GEN-2: one complete arm or collection entry can
/// supply the type of its siblings. A tuple or pair needs every position.
/// Look through blocks and conditionals at each level of nesting.
pub(super) fn branch_needs_context(branch: &SourceUse) -> bool {
    !branch_has_tail(branch, |tail| {
        let value = tail.view();
        let supplies_type = |entry: Written<'_>| !branch_needs_context(&entry.retain());
        match value.aggregate() {
            Some(Aggregate::Product) => value.entries().all(supplies_type),
            Some(Aggregate::Sequence | Aggregate::Braces) => value.entries().any(supplies_type),
            None => !takes_its_type(tail),
        }
    })
}

/// Looks through grouping, blocks and conditional branches to their values.
pub(super) fn branch_has_tail(
    branch: &SourceUse,
    mut test: impl FnMut(&SourceUse) -> bool,
) -> bool {
    visit_tails(branch, &mut test)
}

/// CTRL-10: share the visitor across both arms and stop on the first match.
fn visit_tails(branch: &SourceUse, test: &mut impl FnMut(&SourceUse) -> bool) -> bool {
    let branch = &ungrouped(branch.clone());
    match branch.term() {
        Term::Region { .. } if branch.block() => {
            branch.tail().is_some_and(|value| visit_tails(&value, test))
        }
        Term::Select { .. } if branch.conditional() => [true, false]
            .into_iter()
            .filter_map(|yes| branch.branch(yes))
            .any(|inner| visit_tails(&inner, test)),
        _ => test(branch),
    }
}

/// The text a call retains for its constant argument.
pub(super) fn constant_text(node: &SourceUse) -> String {
    node.text().trim().to_owned()
}

/// The default a declaration writes for its generic value parameter
/// `generic` (GEN-2).
pub(super) fn written_generic_default<'p>(
    program: &'p Program,
    declaration: &Declaration,
    generic: &crate::types::GenericParameter,
) -> Option<Written<'p>> {
    let owner = declaration.typing_owner();
    let body = program.body_tree.owner(owner);
    let used = crate::signatures::generic_default(body, generic)?;
    Some(program.operand_use(owner, used))
}

/// UNIT-7: match a parameter to its binder before reading the cold default.
pub(super) fn written_default_at<'p>(
    program: &'p Program,
    declaration: &Declaration,
    parameter: &crate::types::Parameter,
) -> Option<Written<'p>> {
    let owner = declaration.typing_owner();
    let body = program.body_tree.owner(owner);
    let binder = body
        .declaration
        .configuration
        .iter()
        .chain(&body.declaration.parameters)
        .find(|binder| {
            binder
                .name
                .as_ref()
                .is_some_and(|name| name.span == parameter.at.span)
        })?;
    let default = program.operand_use(owner, binder.default?);
    default.child_use(default.used)
}

/// GEN-2: keep the default in its own declaration.
pub(super) fn generic_default(
    program: &Program,
    declaration: &Declaration,
    generic: &crate::types::GenericParameter,
) -> Option<SourceUse> {
    written_generic_default(program, declaration, generic).map(Written::retain)
}

/// UNIT-7: a parameter's default in the defining owner.
pub(super) fn default_at(
    program: &Program,
    declaration: &Declaration,
    parameter: &crate::types::Parameter,
) -> Option<SourceUse> {
    written_default_at(program, declaration, parameter).map(Written::retain)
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
        self.read_source_with_fit(node, expected, ExpressionFit::Value)
    }

    /// The same with the fit of the operand around it, as a part of a
    /// literal is read.
    pub(super) fn read_source_with_fit(
        &mut self,
        node: &SourceUse,
        expected: Option<&crate::Type>,
        fit: ExpressionFit,
    ) -> crate::hir::Expr {
        self.read_source_use(node, expected, fit).0
    }

    /// The same, with the source occurrence that produced the value
    /// ([`Typer::expression_with_fit`]). Retained operands, literal parts and
    /// what a form of a lower layer holds are read through here (R1, EXPR-5).
    pub(super) fn read_source_use(
        &mut self,
        node: &SourceUse,
        expected: Option<&crate::Type>,
        fit: ExpressionFit,
    ) -> (crate::hir::Expr, Use) {
        self.expression_with_fit(node, expected, ValueUse::Required, fit)
    }

    /// Dispatch a borrowed operand with the same expected type.
    pub(super) fn expression_use(
        &mut self,
        value: Written<'_>,
        expected: Option<&crate::Type>,
    ) -> crate::hir::Expr {
        self.read_source(&value.retain(), expected)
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

/// EXPR-2, TYPE-5: parentheses supply arguments and keyed braces supply fields.
pub(super) fn arguments_of(call: &SourceUse) -> Vec<(Option<TokenSite>, SourceUse)> {
    if call.view().keyed() {
        return call
            .view()
            .entries()
            .filter_map(|pair| {
                let mut parts = pair.entries();
                let key = parts.next()?.retain();
                let name = key.field_name();
                let value = if name.is_some() {
                    parts.next()?.retain()
                } else {
                    key
                };
                Some((name, value))
            })
            .collect();
    }
    call.view()
        .arguments()
        .map(|(label, value)| (label.cloned(), value.retain()))
        .collect()
}

impl<'a> Typer<'a> {
    /// The arguments of the call `list` is the list of. For the call a
    /// `capture` names, they are what follows the callable's name:
    /// `capture(required, value)` gives `required` the argument
    /// `value` (ERR-7).
    pub(super) fn call_arguments(&self, list: &SourceUse) -> Vec<(Option<TokenSite>, SourceUse)> {
        arguments_of(list)
            .into_iter()
            .filter(|(_, value)| self.modes.callable() != Some(value.site()))
            .collect()
    }

    /// Entries of a call, in written order (EXPR-2, EXPR-10). The flag
    /// says whether the name is in the braces.
    pub(super) fn call_entries(
        &self,
        list: &SourceUse,
    ) -> Vec<(bool, Option<TokenSite>, SourceUse)> {
        // ERR-8: braces on capture belong to the boundary. Only skip
        // them on this application, never on a nested argument call.
        let captured = self.names_captured_call(list.view());
        list.configuration()
            .filter(|_| !captured)
            .map(|(name, value)| (true, Some(name), value))
            .chain(
                self.call_arguments(list)
                    .into_iter()
                    .map(|(name, value)| (false, name, value)),
            )
            .collect()
    }
}

/// The view name and pack name in a `types(Ts)` or `arg_keys(Ps)` form.
pub(super) fn pack_view(source: SourceUse) -> Option<(SourceUse, SourceUse)> {
    let (view, pack) = view_operands(source)?;
    (matches!(view.bare_name(), Some("types" | "arg_keys")) && !pack.qualified())
        .then_some((view, pack))
}

/// GEN-10: a single named operand of a pack or field view.
pub(super) fn view_operands(source: SourceUse) -> Option<(SourceUse, SourceUse)> {
    let source = source.ungrouped();
    let view = source.callee()?;
    // A recovery gap in either list can have a positional role. Count
    // only inputs in the argument list's written preorder range.
    let list = source.store.origin(source.list_site()?);
    let range = list.source_order..list.source_order.saturating_add(list.written_node_count);
    let arity = source
        .view()
        .inputs()
        .iter()
        .filter(|input| range.contains(&source.body().origin(input.at).source_order))
        .take(2)
        .count();
    if !view.is_name() || view.qualified() || arity != 1 {
        return None;
    }
    let subject = source.view().arguments().next()?.1.ungrouped().retain();
    subject.is_name().then_some((view, subject))
}
