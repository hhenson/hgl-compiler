//! A typing operand and its owner. Carry the use, including a group's
//! origin, across calls to other readers and candidate trials.

use hgl_diagnostics::Location;
use hgl_source::Span;

use super::Typer;
use crate::body::terms::{
    Aggregate, CollectionMode, Head, Input, Literal, Match, NameKey, Operand, Primitive, Role,
};
use crate::body::{BodyStore, OwnerBody, OwnerId, Site, Term, TokenSite, Use, walk};
use crate::program::Program;

/// One use in the immutable store. Its IDs only have meaning in this owner.
#[derive(Clone, Copy)]
pub(super) struct Written<'a> {
    /// Shared so a deferred call can retain this occurrence.
    pub(super) store: &'a std::sync::Arc<BodyStore>,
    /// The containing declaration or other owner.
    pub(super) owner: OwnerId,
    /// The term and the origin of this edge.
    pub(super) used: Use,
}

impl Program {
    /// Read a term without borrowing any of the typer's mutable results.
    pub(super) fn operand_use(&self, owner: OwnerId, used: Use) -> Written<'_> {
        Written {
            store: &self.body_tree,
            owner,
            used,
        }
    }

    /// A site such as a binder or an argument list may have no term.
    pub(super) fn at_site(&self, site: Site) -> Option<Written<'_>> {
        let used = self.body_tree.owner(site.owner).use_at(site.origin)?;
        Some(self.operand_use(site.owner, used))
    }
}

impl<'a> Typer<'a> {
    /// EXPR-2: omit the callable already supplied by a capture.
    pub(super) fn supplied<'b>(
        &self,
        call: Written<'b>,
    ) -> impl Iterator<Item = (Option<&'b TokenSite>, Written<'b>)> + use<'b> {
        let callable = self.modes.callable;
        call.arguments()
            .filter(move |(_, value)| callable != Some(value.site()))
    }

    /// Preserve equal-span wrappers (EXPR-2, CTRL-10) until the readers
    /// distinguish them from the nested operation (#1617). In preorder,
    /// a wrapper with the same extent immediately precedes its child.
    pub(super) fn carried_site(&self, source: Option<Site>, at: Location) -> Option<Site> {
        let root = self.env.read_root();
        let site = source.map(|mut site| {
            let body = self.env.tree().owner(site.owner);
            while site != root && site.origin.index() > 0 {
                let previous = crate::body::OriginId(site.origin.0 - 1);
                let outer = body.origin(previous);
                if outer.span != body.origin(site.origin).span || !outer.is_written() {
                    break;
                }
                site.origin = previous;
            }
            site
        });
        self.env.tree().assert_read_site(root, at, site);
        site
    }

    /// The first written occurrence at this location in the current read.
    pub(super) fn operand_at(&self, at: Location) -> Option<Written<'a>> {
        self.env.program.at_site(self.site_at(at)?)
    }
    /// ERR-7, TIME-1: only read children when the outermost occurrence
    /// is the operation itself. An argument or statement can have exactly
    /// the same span, but it has no argument list or base of its own.
    pub(super) fn operation_at(&self, at: Location) -> Option<Written<'a>> {
        self.operation(self.site_at(at)?)
    }

    /// The operation at an exact written occurrence, without unwrapping it.
    pub(super) fn operation(&self, site: Site) -> Option<Written<'a>> {
        let value = self.env.program.at_site(site)?.own();
        (value.body().term_site(value.used.term) == site.origin).then_some(value)
    }
}

impl<'a> Written<'a> {
    /// Keep a use in a trial or deferred selection beyond this borrow.
    pub(super) fn retain(self) -> super::SourceUse {
        super::SourceUse {
            store: self.store.clone(),
            owner: self.owner,
            used: self.used,
        }
    }

    /// The owner whose term and origin indices this operand uses.
    pub(super) fn body(self) -> &'a OwnerBody {
        self.store.owner(self.owner)
    }

    /// A child reached along an edge never changes its owner.
    pub(super) fn to(self, used: Use) -> Self {
        Self { used, ..self }
    }

    /// Skip the wrapper retaining extra children after recovery.
    pub(super) fn own(self) -> Self {
        self.to(walk::own(self.body(), self.used))
    }

    /// Select the enclosed expression through transparent grouping (EXPR-1).
    pub(super) fn ungrouped(self) -> Self {
        self.to(walk::ungrouped(self.body(), self.used))
    }

    /// The operation at this use, common to all its groups.
    pub(super) fn term(self) -> &'a Term {
        self.body().term(self.own().used.term)
    }

    /// Whether a lexical fact belongs to this subtree, including its root.
    pub(super) fn contains_term(self, key: crate::body::TermKey) -> bool {
        self.store.contains_term(self.site(), key)
    }

    /// The exact written occurrence including parentheses.
    pub(super) fn site(self) -> Site {
        Site {
            owner: self.owner,
            origin: self.own().used.at,
        }
    }

    /// The range used in source reports.
    pub(super) fn span(self) -> Span {
        self.store.origin(self.site()).span
    }

    /// The location in the file of this owner.
    pub(super) fn at(self) -> Location {
        Location::new(
            self.store.files[self.body().key.file as usize].file,
            self.span(),
        )
    }

    /// Preserve the spelling, including interior comments, in reports.
    pub(super) fn text(self) -> &'a str {
        let file = &self.store.files[self.body().key.file as usize];
        file.spelling(self.owner, self.span())
    }

    /// The identifier written here, including a qualified reference.
    pub(super) fn name(self) -> Option<&'a TokenSite> {
        walk::name(self.body(), self.used)
    }

    /// Ordered inputs of an application, empty for other terms.
    pub(super) fn inputs(self) -> &'a [Input] {
        match self.term() {
            Term::Apply { inputs, .. } => inputs,
            _ => &[],
        }
    }

    /// Read a named operand of a primitive or Core identity.
    pub(super) fn operand(self, slot: Operand) -> Option<Self> {
        let input = self
            .inputs()
            .iter()
            .find(|i| i.role == Role::Operand(slot))?;
        self.child_use(input.value)
    }

    /// A missing input has an insertion site but no expression to read.
    pub(super) fn child_use(self, used: Use) -> Option<Self> {
        let value = self.to(used);
        self.store
            .origin(value.site())
            .is_written()
            .then_some(value)
    }

    /// EXPR-2: labels and values in argument order. Configuration, generic
    /// arguments and spreads are separate inputs.
    pub(super) fn arguments(self) -> impl Iterator<Item = (Option<&'a TokenSite>, Self)> {
        self.inputs().iter().filter_map(move |input| {
            let label = match &input.role {
                Role::Labelled(name) => Some(name),
                Role::Positional => None,
                _ => return None,
            };
            // EXPR-2: skip tokens recovered outside an argument.
            if self.body().origin(input.at).form != crate::body::WrittenForm::Arg {
                return None;
            }
            Some((label, self.child_use(input.value)?))
        })
    }

    /// The construction shared by the contextual collection readers.
    pub(super) fn aggregate(self) -> Option<Aggregate> {
        match self.term() {
            Term::Apply {
                head: Head::Primitive(Primitive::Aggregate(kind)),
                ..
            } => Some(*kind),
            _ => None,
        }
    }

    /// EXPR-9: a colon entry has key and value slots, a tuple positional ones.
    pub(super) fn pair(self) -> bool {
        self.aggregate() == Some(Aggregate::Product)
            && self
                .inputs()
                .first()
                .is_some_and(|i| i.role == Role::Operand(Operand::Key))
    }

    /// The written components of an aggregate, in order.
    pub(super) fn entries(self) -> impl Iterator<Item = Self> {
        self.inputs()
            .iter()
            .filter_map(move |input| self.child_use(input.value))
    }

    /// A null literal through grouping (TYPE-14).
    pub(super) fn null(self) -> bool {
        matches!(self.ungrouped().term(), Term::Atom(Literal::Null))
    }

    /// EXPR-17 and CTRL-10: only these values inherit a collection context.
    pub(super) fn contextual_values(self) -> impl Iterator<Item = Self> {
        let mut one = None;
        let mut branches = &[][..];
        match self.term() {
            Term::Iterate {
                collect: CollectionMode::List,
                body,
                ..
            } => one = self.child_use(*body),
            Term::Region {
                tail: Some(tail), ..
            } => {
                // CTRL-10: a block tail wraps the expression in a statement.
                // Follow that edge before EXPR-1 strips any parentheses.
                let mut value = self.to(*tail).own().used;
                if let Some(inner) = self.body().origin(value.at).wrapped {
                    value.at = inner;
                }
                one = self.child_use(value);
            }
            Term::Select { arms, .. }
                if arms
                    .first()
                    .is_some_and(|arm| matches!(arm.test, Match::Boolean(_))) =>
            {
                branches = arms
            }
            _ => {}
        }
        one.into_iter().chain(
            branches
                .iter()
                .filter_map(move |arm| self.child_use(arm.body)),
        )
    }

    /// EXPR-9 and TYPE-5 distinguish keyed braces from an explicit set.
    pub(super) fn keyed(self) -> bool {
        self.aggregate() == Some(Aggregate::Braces)
            && walk::form(self.body(), self.used) == crate::body::WrittenForm::Keyed
    }

    /// ERR-13: only an unqualified, ungrouped tag selects the result side.
    pub(super) fn tagged_payload(self) -> Option<(bool, Self)> {
        let Term::Apply {
            head: Head::Callable(callee),
            ..
        } = self.term()
        else {
            return None;
        };
        if walk::written_callee(self.body(), self.used).is_some() {
            return None;
        }
        let callee = self.to(*callee).own();
        if callee.used.at != self.body().term_site(callee.used.term) {
            return None;
        }
        let Term::Ref(NameKey::Lexical(path)) = callee.term() else {
            return None;
        };
        let [tag] = path.as_slice() else { return None };
        let success = match tag.text.as_ref() {
            "ok" => true,
            "err" => false,
            _ => return None,
        };
        let mut arguments = self.arguments();
        let (name, payload) = arguments.next()?;
        (name.is_none() && arguments.next().is_none()).then_some((success, payload))
    }
}

impl Typer<'_> {
    /// UNIT-10, FN-14: use the resolved reference. A forbidden capture
    /// has already been reported and supplies no local value.
    pub(super) fn local_use(&self, node: Written<'_>) -> Option<crate::hir::LocalId> {
        let crate::program::Binding::Local { at, kind } =
            self.env.program.binding_of(node.owner, node.used)?
        else {
            return None;
        };
        self.flow.declared.get(at).copied().filter(|&local| {
            !self.is_capture(local) || (kind.capture_allowed() && !self.is_capability(local))
        })
    }
}
