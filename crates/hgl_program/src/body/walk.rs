//! Reading an owner's terms by their core edges, for the passes that ask
//! which constructs a body holds and where they stand (slice 3, #1439).
//!
//! The phase passes ask "does this body hold a `state`?", "is this
//! `yield` inside an anonymous function?", "which statements stand in
//! the body itself?". [`reached`] follows every edge from a set of roots
//! ([`super::Term::uses`]), each term once, and says whether a
//! [`super::Term::Lambda`] holds it. [`written`] gives the written
//! origins those terms were made at, each once, in the order their nodes
//! were written, which is the order the passes report in.
//!
//! A node the parser recovered stands under a `Recovered` gap that holds
//! the node's own use first and then the children its grammar had no
//! place for ([`own`] and [`extras`]).

use std::collections::{HashMap, HashSet};

use hgl_lexer::literal::{MAX_INTEGER_MAGNITUDE, decode_integer};

use super::operators::UnaryOperator;
use super::origin::{OriginId, TokenRole, TokenSite, WrittenForm};
use super::owner::{OwnerBody, Slot};
use super::terms::{
    CoreName, Head, Literal, NameKey, Operand, Primitive, Role, Term, TermId, TypeConstructor, Use,
};

/// A term reached from the roots of a walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reached {
    /// The term.
    pub term: TermId,
    /// True when a function expression (FN-14) holds it: it is reached
    /// through a lambda's parameters, result or body.
    pub in_lambda: bool,
}

/// Every term reachable from `roots`, each once: the first time it is
/// met, depth first, in the order of each term's edges.
pub fn reached(body: &OwnerBody, roots: impl IntoIterator<Item = Use>) -> Vec<Reached> {
    reached_short_of(body, roots, |_| false)
}

/// [`reached`], short of every term below a root that `stop` is true of:
/// that term and all it reaches only through it are left out, and the
/// walk goes on with the term's next sibling.
pub fn reached_short_of(
    body: &OwnerBody,
    roots: impl IntoIterator<Item = Use>,
    stop: impl Fn(TermId) -> bool,
) -> Vec<Reached> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    // The stack holds what is left to visit, last first, so the roots
    // and each term's edges are pushed in reverse.
    // Each entry: the use, whether a lambda holds it, whether it is a root.
    let mut stack: Vec<(Use, bool, bool)> =
        roots.into_iter().map(|root| (root, false, true)).collect();
    stack.reverse();
    while let Some((used, in_lambda, at_root)) = stack.pop() {
        if !seen.insert(used.term) {
            continue;
        }
        if !at_root && stop(used.term) {
            continue;
        }
        out.push(Reached {
            term: used.term,
            in_lambda,
        });
        let term = body.term(used.term);
        let inner = in_lambda || matches!(term, Term::Lambda { .. });
        stack.extend(
            term.uses()
                .into_iter()
                .rev()
                .map(|child| (child, inner, false)),
        );
    }
    out
}

/// A written node a walk reached: the origin a term was made at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    /// The node's origin.
    pub site: OriginId,
    /// The first term reached that was made there: the node's own term,
    /// which holds any term generated at it.
    pub term: TermId,
    /// True when a function expression (FN-14) holds it.
    pub in_lambda: bool,
}

/// The written nodes whose terms are reachable from `roots`, each once,
/// in the order they were written. A synthetic origin (a missing child,
/// a recovered wrapper) is left out: it is no written node.
pub fn written(body: &OwnerBody, roots: impl IntoIterator<Item = Use>) -> Vec<Written> {
    written_short_of(body, roots, |_, _| false)
}

/// [`written`], short of every term below a root that `stop` is true of, by
/// itself or by the written form it was made at, and of what it alone reaches
/// ([`reached_short_of`]).
/// A named function the parser recovered inside another owner's body
/// (TST-1) stays in that owner; a walk of the owner's own body stops at
/// it.
pub fn written_short_of(
    body: &OwnerBody,
    roots: impl IntoIterator<Item = Use>,
    stop: impl Fn(TermId, WrittenForm) -> bool,
) -> Vec<Written> {
    let mut seen = HashSet::new();
    let stop = |term| stop(term, body.origin(body.term_site(term)).form);
    let mut out: Vec<Written> = reached_short_of(body, roots, stop)
        .into_iter()
        .filter_map(|reached| {
            let site = body.term_site(reached.term);
            (body.origin(site).written && seen.insert(site)).then_some(Written {
                site,
                term: reached.term,
                in_lambda: reached.in_lambda,
            })
        })
        .collect();
    out.sort_by_key(|written| body.origin(written.site).source_order);
    out
}

/// Every root of `body`, in slot order.
pub fn roots(body: &OwnerBody) -> impl Iterator<Item = Use> + '_ {
    body.roots.iter().map(|(_, root)| *root)
}

/// The use of a node itself where `used` is the `Recovered` gap around
/// it: the gap's first surviving child. Any other use is returned as it
/// is.
pub fn own(body: &OwnerBody, used: Use) -> Use {
    let origin = body.origin(used.at);
    match body.term(used.term) {
        Term::Gap { surviving }
            if origin.form == WrittenForm::Recovered && origin.wrapped.is_some() =>
        {
            surviving.first().copied().unwrap_or(used)
        }
        _ => used,
    }
}

/// The term of the node `term` stands for, through the recovery gaps
/// around it: a group takes the term of what it groups, so a group
/// around a recovered group holds the inner gap, and the node is the
/// gap's first surviving child ([`own`]), as often as that is again one.
pub fn through_recovery(body: &OwnerBody, mut term: TermId) -> TermId {
    while let Term::Gap { surviving } = body.term(term)
        && let origin = body.origin(body.term_site(term))
        && origin.form == WrittenForm::Recovered
        && origin.wrapped.is_some()
        && let Some(node) = surviving.first()
    {
        term = node.term;
    }
    term
}

/// True where `term` is the gap the builder makes around a recovered
/// node, or around the children an owner or a binder has no place for.
pub fn is_recovered(body: &OwnerBody, term: TermId) -> bool {
    matches!(body.term(term), Term::Gap { .. })
        && body.origin(body.term_site(term)).form == WrittenForm::Recovered
}

/// ERR-9: the term occupying the enclosing slot. Only the primary
/// child of a recovery wrapper stands for the whole expression.
pub fn outer_term(body: &OwnerBody, mut term: TermId) -> TermId {
    while let Some((parent, Edge::Surviving(0))) = body.parents.parent(term)
        && is_recovered(body, parent.term)
        && body.origin(body.term_site(parent.term)).wrapped.is_some()
    {
        term = parent.term;
    }
    term
}

/// The children the parser left a recovered node with beyond its
/// grammar, by the origin of the node's own use: the surviving children
/// of each `Recovered` gap after the first.
pub fn extras(body: &OwnerBody) -> HashMap<OriginId, &[Use]> {
    body.terms
        .iter()
        .enumerate()
        .filter_map(|(index, term)| {
            let Term::Gap { surviving } = term else {
                return None;
            };
            let origin = body.origin(body.term_site(TermId(index as u32)));
            let main = origin
                .wrapped
                .filter(|_| origin.form == WrittenForm::Recovered)?;
            Some((main, surviving.get(1..).unwrap_or(&[])))
        })
        .collect()
}

// ---- Reading one written occurrence (slice 4, #1440) ----
//
// The type and constant readers ask of a use what they asked of its
// written node: its form, its tokens, the name it writes, its text, and
// what holds it. Each answer comes from the use's origin and the core
// edges, never from the parser's tree (body-tree design, rules 1 and 3).

/// The written form of the node `used` was made at. Of a `Recovered`
/// gap around a node, the node's own ([`own`]).
pub fn form(body: &OwnerBody, used: Use) -> WrittenForm {
    body.origin(own(body, used).at).form
}

/// `used` with the parentheses around it taken off (EXPR-1: `((a))` is
/// `a`): the occurrence a group's origin wraps, its term the group's. A
/// `Recovered` gap is first taken off ([`own`]).
pub fn ungrouped(body: &OwnerBody, used: Use) -> Use {
    let mut used = own(body, used);
    loop {
        let origin = body.origin(used.at);
        match (origin.form, origin.wrapped) {
            // ERR-9: an empty, unfinished group has no written child.
            // Keep its span instead of reporting the insertion site.
            (WrittenForm::Paren, Some(inner)) => {
                let next = own(
                    body,
                    Use {
                        term: used.term,
                        at: inner,
                    },
                );
                if !body.origin(next.at).is_written() {
                    return used;
                }
                used = next;
            }
            _ => return used,
        }
    }
}

/// The tokens written directly in the node of `used`, without trivia,
/// as the node's origin keeps them.
pub fn tokens(body: &OwnerBody, used: Use) -> impl Iterator<Item = &TokenSite> {
    body.origin(own(body, used).at)
        .tokens
        .iter()
        .map(|(_, token)| token)
}

/// The symbol of the operation `used`, `-` or `+` (EXPR-10).
pub fn operator_token(body: &OwnerBody, used: Use) -> Option<&TokenSite> {
    body.origin(own(body, used).at)
        .tokens
        .iter()
        .find(|(role, _)| *role == TokenRole::Operator)
        .map(|(_, token)| token)
}

/// Whether the unary or binary operation `used` is given configuration,
/// `-{twice: true} x`: an option may change what it computes.
/// An empty `{}` is configuration too: its written
/// node stands among the operation's own, before its last operand.
pub fn configured(body: &OwnerBody, used: Use) -> bool {
    let Term::Apply { inputs, .. } = body.term(used.term) else {
        return false;
    };
    if inputs
        .iter()
        .any(|input| matches!(input.role, Role::Configuration(_)))
    {
        return true;
    }
    // The configuration stands after the operator and before the
    // operand it comes before.
    let Some(operator) = operator_token(body, used) else {
        return false;
    };
    let Some(after) = inputs.last() else {
        return false;
    };
    let before = body.origin(after.at).span.start;
    written_within(body, used, operator.span.end, before)
        .any(|origin| origin.form == WrittenForm::OperatorConfig)
}

/// The value of an integer literal, an `i64` (TYPE-1). `None` for another
/// literal, and for one that the lexer has reported.
pub fn integer(atom: &Literal) -> Option<i64> {
    match atom {
        Literal::Integer(text) => decode_integer(text)
            .ok()
            .and_then(|value| i64::try_from(value).ok()),
        _ => None,
    }
}

/// The fewest and the most a pack holds (GEN-10): `{n}` is exactly n,
/// `{n:*}` n or more, `{n:m}` from n to m, and no cardinality any
/// number. `written` is the cardinality's node, when one is written.
pub fn cardinality(body: &OwnerBody, written: Option<OriginId>) -> (u64, Option<u64>) {
    let Some(written) = written else {
        return (0, None);
    };
    let tokens = &body.origin(written).tokens;
    let bounds: Vec<u64> = tokens
        .iter()
        .map(|(_, token)| token)
        .filter(|token| token.is_integer())
        .filter_map(|token| decode_integer(&token.text).ok())
        .collect();
    let colon = tokens.iter().any(|(_, token)| token.is_colon());
    // `as_slice` lets the `match` look at how many there are and what
    // they are in one step.
    match (bounds.as_slice(), colon) {
        ([exact], false) => (*exact, Some(*exact)),
        ([minimum], true) => (*minimum, None),
        ([minimum, maximum], _) => (*minimum, Some(*maximum)),
        _ => (0, None),
    }
}

/// True when `used`, written in `body`, is the integer literal 2^63.
/// LEX-7: "Minus is an operator, not part of a numeric literal", and the
/// least `i64` is written as a minus before 2^63, the one magnitude
/// that is an integer only there.
pub fn is_least_magnitude(body: &OwnerBody, used: Use) -> bool {
    let used = own(body, used);
    // A literal the lexer rejected has been reported there.
    body.origin(used.at).form == WrittenForm::Integer
        && matches!(
            body.term(used.term),
            Term::Atom(Literal::Integer(text)) if decode_integer(text) == Ok(MAX_INTEGER_MAGNITUDE)
        )
}

/// The operand of `used` where that is core's own minus, with no
/// configuration.
pub fn negated(body: &OwnerBody, used: Use) -> Option<Use> {
    let used = ungrouped(body, used);
    let term = body.term(used.term);
    let minus = matches!(
        term,
        Term::Apply {
            head: Head::Identity(CoreName::Unary(UnaryOperator::Negate)),
            ..
        }
    );
    (minus && !configured(body, used))
        .then(|| term.operand(Operand::Sole))
        .flatten()
        .map(|input| input.value)
}

/// The references under one use (UNIT-10). Walk terms, since several
/// references can share a written origin, as in a dependent pack.
pub fn references(body: &OwnerBody, root: Use) -> impl Iterator<Item = Use> + '_ {
    reached(body, [root]).into_iter().filter_map(|entry| {
        let term = entry.term;
        matches!(body.term(term), Term::Ref(_)).then(|| Use {
            term,
            at: body.term_site(term),
        })
    })
}

/// GEN-30: the type pack that an expansion of `pattern` is of: the first that
/// the pattern names, in written order, where a type stands, and not inside an
/// expansion of its own (condition 2). `pack_of` gives the pack that a lone
/// name means, if it means one. `None` where the pattern names none.
pub fn pattern_pack<T>(
    body: &OwnerBody,
    pattern: Use,
    pack_of: impl Fn(Use) -> Option<T>,
) -> Option<T> {
    let mut waiting = vec![pattern];
    let mut found: Option<(u32, T)> = None;
    while let Some(used) = waiting.pop() {
        let used = own(body, used);
        match body.term(used.term) {
            Term::Ref(NameKey::Lexical(path)) if !path.iter().any(TokenSite::is_qualifier) => {
                if let Some(pack) = pack_of(used) {
                    let start = body.origin(used.at).span.start;
                    if found.as_ref().is_none_or(|(first, _)| start < *first) {
                        found = Some((start, pack));
                    }
                }
            }
            // `Ps[arg]` is one type and `...{T for f}` an element of a
            // pack: neither writes its pack where a type stands.
            Term::Apply {
                head:
                    Head::Primitive(Primitive::Type(
                        TypeConstructor::PackMember | TypeConstructor::Pack,
                    )),
                ..
            } => {}
            Term::Apply { inputs, .. } => {
                let own = inputs.iter().filter(|input| !input.is_expansion());
                waiting.extend(own.map(|input| input.value));
            }
            _ => {}
        }
    }
    found.map(|(_, pack)| pack)
}

/// The identifier a reference uses: of `alias::name` the one after the
/// `::`, otherwise its first identifier. Resolution reports the reference there.
pub fn path_name(path: &[TokenSite]) -> Option<&TokenSite> {
    let mut identifiers = path.iter().filter(|token| token.is_identifier());
    if path.iter().any(TokenSite::is_qualifier) {
        identifiers.nth(1)
    } else {
        identifiers.next()
    }
}

/// The name the node of `used` writes, as the parser's tree gives it:
/// a reference's ([`path_name`]), the callee's of a construction, a
/// specialization or a constraint call, and of any other node its
/// first identifier. Of a wrapper, `(x)`, the wrapper's own tokens:
/// it writes no name.
pub fn name(body: &OwnerBody, used: Use) -> Option<&TokenSite> {
    let used = own(body, used);
    if body.term_site(used.term) == used.at
        && let Some(path) = written_path(body, used)
    {
        return path_name(path);
    }
    body.origin(used.at)
        .tokens
        .iter()
        .map(|(_, token)| token)
        .find(|token| token.is_identifier())
}

/// EXPR-9, TYPE-5, LEX-9: a keyed struct field label is a single bare
/// word, including reserved words and the literal spellings of bool and null.
pub fn field_name(body: &OwnerBody, used: Use) -> Option<&TokenSite> {
    let used = own(body, used);
    if body.term_site(used.term) != used.at {
        return None;
    }
    match body.term(used.term) {
        Term::Ref(NameKey::Lexical(path)) => match path.as_slice() {
            [name] if !name.is_qualifier() => Some(name),
            _ => None,
        },
        Term::Atom(Literal::Bool(_) | Literal::Null) => tokens(body, used).next(),
        _ => None,
    }
}

/// The path written as the name of `used`: a reference's, or the callee
/// reference's of an application made at the same node (a generic
/// named type, a construction, a function reference, a constraint
/// call, an instantiation), whose callee the builder makes at the node
/// or at its qualified name.
pub fn written_path(body: &OwnerBody, used: Use) -> Option<&[TokenSite]> {
    match body.term(used.term) {
        Term::Ref(NameKey::Lexical(path)) => Some(path),
        Term::Apply { .. } | Term::Select { .. } => {
            match body.term(written_callee(body, used)?.term) {
                Term::Ref(NameKey::Lexical(path)) => Some(path),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The callee written as the name of the application `used` (see
/// [`written_path`]): a reference made at the node, or at its qualified
/// name. Of an undecided `<…>` run, its constructor reading's. `None`
/// for an ordinary call, whose callee is an expression of its own.
pub fn written_callee(body: &OwnerBody, used: Use) -> Option<Use> {
    let (application, callee) = callee(body, used)?;
    let site = body.term_site(callee.term);
    let named_here = site == application.at
        || site == body.term_site(application.term)
        || body.origin(site).form == WrittenForm::QualifiedName;
    (named_here && matches!(body.term(callee.term), Term::Ref(_))).then_some(callee)
}

/// The callee of the application `used`, wherever its term was made,
/// and that application: of an undecided `<…>` run, its constructor
/// reading's.
pub(super) fn callee(body: &OwnerBody, used: Use) -> Option<(Use, Use)> {
    match body.term(used.term) {
        Term::Apply { head, inputs } => {
            let callee = match head {
                Head::Callable(callee) => *callee,
                _ => {
                    inputs
                        .iter()
                        .find(|input| {
                            matches!(input.role, Role::Operand(Operand::Callee | Operand::Target))
                        })?
                        .value
                }
            };
            Some((used, callee))
        }
        Term::Select { arms, .. } => callee(body, own(body, arms.first()?.body)),
        _ => None,
    }
}

/// Every token written in the node `used` was made at, its descendants'
/// included, in written order. The node's descendants are the written
/// origins after its own in the owner's preorder, up to the first one
/// outside its span.
pub fn subtree_tokens(body: &OwnerBody, used: Use) -> Vec<&TokenSite> {
    let at = own(body, used).at;
    let span = body.origin(at).span;
    let mut tokens: Vec<&TokenSite> = Vec::new();
    for (_, origin) in body.written_subtree(at) {
        if !origin.written || origin.span.start < span.start || origin.span.end > span.end {
            break;
        }
        tokens.extend(origin.tokens.iter().map(|(_, token)| token));
    }
    tokens.sort_by_key(|token| token.span.start);
    tokens
}

/// The text of the node `used` was made at, as written, with one space
/// wherever whitespace or a comment stands between two of its tokens.
/// Each token is kept as written, so the spaces inside a string literal
/// are the literal's own.
pub fn text(body: &OwnerBody, used: Use) -> String {
    let mut text = String::new();
    let mut end = None;
    for token in subtree_tokens(body, used) {
        if end.is_some_and(|end| end != token.span.start) {
            text.push(' ');
        }
        text.push_str(&token.text);
        end = Some(token.span.end);
    }
    text
}

/// The written origins of the nodes inside the node of `used` whose
/// spans lie within `from..to`: a node with no term of its own, such
/// as an empty `{}` of configuration, which the operation it stands in
/// keeps as written. The node's descendants are the written origins
/// after its own in the owner's preorder, up to the first one outside
/// its span.
pub fn written_within(
    body: &OwnerBody,
    used: Use,
    from: u32,
    to: u32,
) -> impl Iterator<Item = &super::origin::Origin> {
    let at = own(body, used).at;
    let span = body.origin(at).span;
    body.written_subtree(at)
        .skip(1)
        .map(|(_, origin)| origin)
        .take_while(move |origin| {
            origin.written && origin.span.start >= span.start && origin.span.end <= span.end
        })
        .filter(move |origin| origin.span.start >= from && origin.span.end <= to)
}

/// What holds a term reached from an owner's roots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    /// A root of the owner, of this slot.
    Root(Slot),
    /// An edge of another term.
    Term {
        /// The use of the term that holds it.
        parent: Use,
        /// Which of the parent's edges it is.
        edge: Edge,
    },
}

/// One edge of a term, as [`Term::edges`] names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// Input `n` of an application.
    Input(usize),
    /// The callable head of an application.
    Callee,
    /// Step `n` of a region.
    Step(usize),
    /// The tail of a region.
    Tail,
    /// A binding's written type.
    Annotation,
    /// A binding's initializer.
    Initializer,
    /// The written type of a lambda's parameter `n`.
    ParamAnnotation(usize),
    /// The default of a lambda's parameter `n`.
    ParamDefault(usize),
    /// A lambda's written result type.
    Result,
    /// A lambda's or an iteration's body.
    Body,
    /// A selection's subject.
    Subject,
    /// The body of arm `n` of a selection.
    ArmBody(usize),
    /// The test of arm `n` of a selection.
    ArmTest(usize),
    /// An iteration's domain.
    Domain,
    /// The value a `return` gives.
    Value,
    /// Surviving child `n` of a gap.
    Surviving(usize),
}

/// What holds each term of an owner: its root slot, or the parent use
/// and edge that first reach it from the roots, depth first. The type
/// readers ask it where a written type stands: a parameter's type, a
/// generic argument, an operand of a constraint.
#[derive(Debug, Clone, Default)]
pub struct Parents {
    /// Indexed by term ID. The origin is the occurrence on the incoming
    /// edge or root, which can be a wrapper around the term's own site.
    holders: Vec<Option<(Holder, OriginId)>>,
}

impl Parents {
    /// The holders of every term reachable from `body`'s roots.
    pub(crate) fn of(body: &OwnerBody) -> Parents {
        let mut holders = vec![None; body.terms.len()];
        let mut stack: Vec<Use> = Vec::new();
        for (slot, root) in body.roots.iter().rev() {
            holders[root.term.index()].get_or_insert((Holder::Root(*slot), root.at));
            stack.push(*root);
        }
        let mut seen = vec![false; body.terms.len()];
        while let Some(used) = stack.pop() {
            if std::mem::replace(&mut seen[used.term.index()], true) {
                continue;
            }
            let edges = body.term(used.term).edges();
            for (edge, child) in edges.iter().rev() {
                holders[child.term.index()].get_or_insert((
                    Holder::Term {
                        parent: used,
                        edge: *edge,
                    },
                    child.at,
                ));
                stack.push(*child);
            }
        }
        Parents { holders }
    }

    /// The holder and the origin of the occurrence it holds, if reachable.
    pub fn holder(&self, term: TermId) -> Option<(Holder, OriginId)> {
        self.holders.get(term.index()).copied().flatten()
    }

    /// The use of the term that holds `term`, when a term does.
    pub fn parent(&self, term: TermId) -> Option<(Use, Edge)> {
        match self.holder(term)?.0 {
            Holder::Term { parent, edge } => Some((parent, edge)),
            Holder::Root(_) => None,
        }
    }

    /// The root slot `term` stands under, through every term above it.
    pub fn root(&self, term: TermId) -> Option<Slot> {
        let mut term = term;
        // Each step goes to a term reached before: the walk ends.
        for _ in 0..=self.holders.len() {
            match self.holder(term)?.0 {
                Holder::Root(slot) => return Some(slot),
                Holder::Term { parent, .. } => term = parent.term,
            }
        }
        None
    }

    /// The uses of the terms above `term`, innermost first.
    pub fn ancestors(&self, term: TermId) -> impl Iterator<Item = Use> + '_ {
        let mut next = term;
        let mut left = self.holders.len();
        std::iter::from_fn(move || {
            left = left.checked_sub(1)?;
            let (parent, _) = self.parent(next)?;
            next = parent.term;
            Some(parent)
        })
    }
}
