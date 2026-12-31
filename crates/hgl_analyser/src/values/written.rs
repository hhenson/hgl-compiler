//! A typing operand and its owner. Carry the use, including a group's
//! origin, across calls to other readers and candidate trials.

use easy_ext::ext;
use hgl_diagnostics::Location;
use hgl_source::Span;

use super::Typer;
use crate::body::terms::{
    Aggregate, CollectionMode, CoreName, Head, Input, Literal, Match, NameKey, Operand, Primitive,
    Role,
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

/// The parts of a slice as they are written, in brackets or in a call.
#[derive(Clone, Copy)]
pub(super) struct WrittenSlice<'w> {
    /// The whole slice.
    pub(super) node: Written<'w>,
    /// What is sliced.
    pub(super) base: Written<'w>,
    pub(super) begin: Option<Written<'w>>,
    pub(super) end: Option<Written<'w>>,
    pub(super) step: Option<Written<'w>>,
    /// The option `closed`, which a written call alone gives.
    pub(super) closed: Option<Written<'w>>,
}

impl<'w> WrittenSlice<'w> {
    /// The parts of `x[a:b:c]`, `None` where `x` is missing.
    pub(super) fn brackets(node: Written<'w>) -> Option<Self> {
        Some(Self {
            node,
            base: node.operand(Operand::Base)?,
            begin: node.operand(Operand::Begin),
            end: node.operand(Operand::End),
            step: node.operand(Operand::Step),
            closed: None,
        })
    }

    /// Whether `part` is the step, which is an `i64`, and not an end, which
    /// is an `i64?` (EXPR-35).
    pub(super) fn is_step(&self, part: Written<'_>) -> bool {
        self.step.is_some_and(|step| step.site() == part.site())
    }
}

/// A use in the body tree as an operand.
#[ext(OperandUses)]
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

    /// EXPR-35: `x[a:b:c]`, and no grouping around one.
    pub(super) fn slices(self) -> bool {
        self.direct()
            && matches!(
                self.term(),
                Term::Apply {
                    head: Head::Identity(CoreName::Slice),
                    ..
                }
            )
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

    /// UNIT-10: the identifier written by a bare, unqualified lexical
    /// reference at this occurrence (neither grouped, qualified nor applied).
    pub(super) fn bare_name(self) -> Option<&'a str> {
        let own = self.own();
        if own.used.at != self.body().term_site(own.used.term) {
            return None;
        }
        let Term::Ref(NameKey::Lexical(path)) = self.body().term(own.used.term) else {
            return None;
        };
        let [token] = path.as_slice() else {
            return None;
        };
        token.is_identifier().then_some(token.text.as_ref())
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

    /// EXPR-8: placeholders written as sequence entries or as parts of colon entries.
    pub(super) fn sequence_holes(self) -> Vec<Self> {
        let mut holes = Vec::new();
        for entry in self.entries().filter(|entry| entry.direct()) {
            if entry.pair() {
                holes.extend(entry.entries().filter(|part| part.is_placeholder()));
            } else if entry.is_placeholder() {
                holes.push(entry);
            }
        }
        holes
    }

    /// A written placeholder (EXPR-8, TST-7).
    pub(super) fn is_placeholder(self) -> bool {
        self.direct() && matches!(self.term(), Term::Atom(Literal::Absent))
    }

    /// A null literal through grouping (TYPE-14).
    pub(super) fn null(self) -> bool {
        matches!(self.ungrouped().term(), Term::Atom(Literal::Null))
    }

    /// Whether this occurrence is the operation itself and not a wrapper.
    pub(super) fn direct(self) -> bool {
        self.site().origin == self.body().term_site(self.own().used.term)
    }

    /// TYPE-7: a member without a receiver.
    pub(super) fn implied(self) -> bool {
        matches!(
            self.term(),
            Term::Apply {
                head: Head::Identity(CoreName::GetAttr),
                ..
            }
        ) && self.operand(Operand::Base).is_none()
    }

    /// EXPR-9: the empty sequence and brace literals need an expected type.
    pub(super) fn empty_collection(self) -> bool {
        matches!(
            self.aggregate(),
            Some(Aggregate::Sequence | Aggregate::Braces)
        ) && self.inputs().is_empty()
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

    /// ERR-13: an unqualified tag selects the result side through EXPR-1 grouping.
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
        let callee = self.to(*callee).ungrouped();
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
    /// has already been reported and supplies no local value. ERR-14: the
    /// name of a `let` that holds a whole input is that input.
    pub(super) fn local_use(&self, node: Written<'_>) -> Option<crate::hir::LocalId> {
        let local = self.name_use(node)?;
        Some(self.held_input(local).unwrap_or(local))
    }

    /// The temporal input whose endpoint the `let` `local` holds (ERR-14).
    pub(super) fn held_input(&self, local: crate::hir::LocalId) -> Option<crate::hir::LocalId> {
        match self.flow.locals()[local].holds? {
            crate::hir::Held::Input(input) => self.flow.declared().get(&input).copied(),
            crate::hir::Held::Child => None,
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

/// Compare two operands by their lowered terms and lexical name paths,
/// ignoring source spans, spacing and interior comments (GEN-3).
pub(super) fn same_operand(left: Written<'_>, right: Written<'_>) -> bool {
    if !left.store.origin(left.site()).is_written()
        || !right.store.origin(right.site()).is_written()
        || wrap_depth(left) != wrap_depth(right)
    {
        return false;
    }
    let left = left.own();
    let right = right.own();
    match (left.term(), right.term()) {
        (Term::Atom(a), Term::Atom(b)) => a == b,
        (Term::Ref(a), Term::Ref(b)) => same_name_key(a, b),
        (
            Term::Apply {
                head: left_head,
                inputs: left_inputs,
            },
            Term::Apply {
                head: right_head,
                inputs: right_inputs,
            },
        ) => {
            same_head(left, left_head, right, right_head)
                && left_inputs.len() == right_inputs.len()
                && left_inputs.iter().zip(right_inputs).all(|(a, b)| {
                    same_role(&a.role, &b.role)
                        && a.mode == b.mode
                        && same_operand(left.to(a.value), right.to(b.value))
                })
        }
        _ => false,
    }
}

/// Count transparent grouping wrappers so `(T)` does not equal `T`.
fn wrap_depth(mut node: Written<'_>) -> usize {
    let mut depth = 0;
    loop {
        let own = node.own();
        match own.body().origin(own.used.at).wrapped {
            Some(inner) if inner != own.used.at => {
                depth += 1;
                node = own.to(Use {
                    term: own.used.term,
                    at: inner,
                });
            }
            _ => return depth,
        }
    }
}

fn same_name_key(left: &NameKey, right: &NameKey) -> bool {
    match (left, right) {
        (NameKey::Builtin(a), NameKey::Builtin(b)) => a == b,
        (NameKey::Lexical(a), NameKey::Lexical(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(x, y)| x.is_qualifier() == y.is_qualifier() && x.text == y.text)
        }
        _ => false,
    }
}

fn same_head(left: Written<'_>, a: &Head, right: Written<'_>, b: &Head) -> bool {
    match (a, b) {
        (Head::Callable(ca), Head::Callable(cb)) => same_operand(left.to(*ca), right.to(*cb)),
        (Head::Identity(a), Head::Identity(b)) => a == b,
        (Head::Primitive(a), Head::Primitive(b)) => a == b,
        _ => false,
    }
}

fn same_role(left: &Role, right: &Role) -> bool {
    match (left, right) {
        (Role::Positional, Role::Positional)
        | (Role::Spread, Role::Spread)
        | (Role::Generic, Role::Generic)
        | (Role::Binder, Role::Binder) => true,
        (Role::Labelled(a), Role::Labelled(b))
        | (Role::Configuration(a), Role::Configuration(b)) => a.text == b.text,
        (Role::Param(a, _), Role::Param(b, _)) => {
            a.as_ref().map(|token| &token.text) == b.as_ref().map(|token| &token.text)
        }
        (Role::Operand(a), Role::Operand(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{Written, same_operand};
    use crate::body::{OwnerId, Slot};

    /// Rule 3 (#1647): `bare_name` reads `NameKey::Lexical`, excluding
    /// qualified paths, grouped names, and specializations, and
    /// `same_operand` compares lowered terms across interior comments.
    #[test]
    fn bare_name_and_same_operand_ignore_interior_comments() {
        let store = crate::tests::store(concat!(
            "module m\n",
            "const fn f<A, B, ...Ps>(xs: ...{Ps}) -> i64\n",
            "    requires a::Row in struct || a /* c */ :: /* c */ Row in abstract struct\n",
            "        || Pair<A, B> in struct || Pair<A, /* c */ B> in abstract struct\n",
            "        || Ps[0] in struct || Ps[/* c */ 0] in abstract struct\n",
            "        || (A) in struct || A in abstract struct\n",
            "    => 0\n",
        ));
        let owner = OwnerId(0);
        let root = Written {
            store: &store,
            owner,
            used: store.owner(owner).root(Slot::Requires).unwrap(),
        };
        let mut operands = Vec::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if let Some(element) = node.operand(crate::body::terms::Operand::Element) {
                operands.push(element);
            } else {
                for slot in [
                    crate::body::terms::Operand::Right,
                    crate::body::terms::Operand::Left,
                ] {
                    if let Some(child) = node.operand(slot) {
                        stack.push(child);
                    }
                }
            }
        }
        assert_eq!(operands.len(), 8);
        assert_eq!(operands[0].bare_name(), None);
        assert_eq!(operands[2].bare_name(), None);
        assert_eq!(operands[6].bare_name(), None);
        assert_eq!(operands[7].bare_name(), Some("A"));
        assert!(same_operand(operands[0], operands[1]));
        assert!(same_operand(operands[2], operands[3]));
        assert!(same_operand(operands[4], operands[5]));
        assert!(!same_operand(operands[6], operands[7]));
        assert!(!same_operand(operands[0], operands[2]));
    }
}
