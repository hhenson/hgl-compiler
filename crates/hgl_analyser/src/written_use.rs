//! A written operand and its owner: one use of a term in the body store, as
//! the constant reader's helpers (`brackets`), the signature pass and the
//! typing pass read it.
//! What only the typing pass asks of one is in `values/written`.

use easy_ext::ext;
use hgl_diagnostics::Location;
use hgl_source::Span;

use crate::body::terms::{
    Aggregate, Head, Input, Literal, NameKey, Operand, Predicate, Primitive, Role,
};
use crate::body::{BodyStore, OwnerBody, OwnerId, Site, Term, TokenSite, Use, WrittenForm, walk};
use crate::program::Program;

/// One use in the immutable store. Its IDs only have meaning in this owner.
#[derive(Clone, Copy)]
pub(crate) struct Written<'a> {
    /// Shared so a deferred call can retain this occurrence.
    pub(crate) store: &'a std::sync::Arc<BodyStore>,
    /// The containing declaration or other owner.
    pub(crate) owner: OwnerId,
    /// The term and the origin of this edge.
    pub(crate) used: Use,
}

/// A use in the body tree as an operand.
#[ext(OperandUses)]
impl Program {
    /// Read a term without borrowing any of the typer's mutable results.
    pub(crate) fn operand_use(&self, owner: OwnerId, used: Use) -> Written<'_> {
        Written {
            store: &self.body_tree,
            owner,
            used,
        }
    }

    /// A site such as a binder or an argument list may have no term.
    pub(crate) fn at_site(&self, site: Site) -> Option<Written<'_>> {
        let used = self.body_tree.owner(site.owner).use_at(site.origin)?;
        Some(self.operand_use(site.owner, used))
    }
}

impl<'a> Written<'a> {
    /// The owner whose term and origin indices this operand uses.
    pub(crate) fn body(self) -> &'a OwnerBody {
        self.store.owner(self.owner)
    }

    /// A child reached along an edge never changes its owner.
    pub(crate) fn to(self, used: Use) -> Self {
        Self { used, ..self }
    }

    /// Skip the wrapper retaining extra children after recovery.
    pub(crate) fn own(self) -> Self {
        self.to(walk::own(self.body(), self.used))
    }

    /// Select the enclosed expression through transparent grouping (EXPR-1).
    pub(crate) fn ungrouped(self) -> Self {
        self.to(walk::ungrouped(self.body(), self.used))
    }

    /// The operation at this use, common to all its groups.
    pub(crate) fn term(self) -> &'a Term {
        self.body().term(self.own().used.term)
    }

    /// The exact written occurrence including parentheses.
    pub(crate) fn site(self) -> Site {
        Site {
            owner: self.owner,
            origin: self.own().used.at,
        }
    }

    /// The range used in source reports.
    pub(crate) fn span(self) -> Span {
        self.store.origin(self.site()).span
    }

    /// The location in the file of this owner.
    pub(crate) fn at(self) -> Location {
        Location::new(
            self.store.files[self.body().key.file as usize].file,
            self.span(),
        )
    }

    /// Preserve the spelling, including interior comments, in reports.
    pub(crate) fn text(self) -> &'a str {
        let file = &self.store.files[self.body().key.file as usize];
        file.spelling(self.owner, self.span())
    }

    /// Ordered inputs of an application, empty for other terms.
    pub(crate) fn inputs(self) -> &'a [Input] {
        match self.term() {
            Term::Apply { inputs, .. } => inputs,
            _ => &[],
        }
    }

    /// Read a named operand of a primitive or Core identity.
    pub(crate) fn operand(self, slot: Operand) -> Option<Self> {
        let input = self
            .inputs()
            .iter()
            .find(|i| i.role == Role::Operand(slot))?;
        self.child_use(input.value)
    }

    /// A missing input has an insertion site but no expression to read.
    pub(crate) fn child_use(self, used: Use) -> Option<Self> {
        let value = self.to(used);
        self.store
            .origin(value.site())
            .is_written()
            .then_some(value)
    }

    /// The construction shared by the contextual collection readers.
    pub(crate) fn aggregate(self) -> Option<Aggregate> {
        match self.term() {
            Term::Apply {
                head: Head::Primitive(Primitive::Aggregate(kind)),
                ..
            } => Some(*kind),
            _ => None,
        }
    }

    /// EXPR-9: a colon entry has key and value slots, a tuple positional ones.
    pub(crate) fn pair(self) -> bool {
        self.aggregate() == Some(Aggregate::Product)
            && self
                .inputs()
                .first()
                .is_some_and(|i| i.role == Role::Operand(Operand::Key))
    }

    /// The written components of an aggregate, in order.
    pub(crate) fn entries(self) -> impl Iterator<Item = Self> {
        self.inputs()
            .iter()
            .filter_map(move |input| self.child_use(input.value))
    }

    /// Whether this occurrence is the operation itself and not a wrapper.
    pub(crate) fn direct(self) -> bool {
        self.site().origin == self.body().term_site(self.own().used.term)
    }

    /// GEN-3: what `T in struct` asks of, where this is a membership of a
    /// category.
    pub(crate) fn category_membership(self) -> Option<Self> {
        let Term::Apply {
            head: Head::Primitive(Primitive::Predicate(Predicate::Membership)),
            ..
        } = self.term()
        else {
            return None;
        };
        let category = self.operand(Operand::Domain)?;
        matches!(category.term(), Term::Atom(Literal::Category(_)))
            .then(|| self.operand(Operand::Element))
            .flatten()
    }
}

/// Compare two operands by their lowered terms and lexical name paths,
/// ignoring source spans, spacing and interior comments (GEN-3).
pub(crate) fn same_operand(left: Written<'_>, right: Written<'_>) -> bool {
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
                        && modifier(left.body(), a).map(|word| word.is_var())
                            == modifier(right.body(), b).map(|word| word.is_var())
                        && same_operand(left.to(a.value), right.to(b.value))
                })
        }
        _ => false,
    }
}

/// GEN-16g: the `var` or `const` written before the type that `input` gives
/// a requirement. Such an argument has a node of its own, which starts with
/// the word.
pub(crate) fn modifier<'b>(body: &'b OwnerBody, input: &Input) -> Option<&'b TokenSite> {
    let origin = body.origin(input.at);
    (origin.form == WrittenForm::ConstraintArg)
        .then(|| origin.tokens.first().map(|(_, word)| word))
        .flatten()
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
