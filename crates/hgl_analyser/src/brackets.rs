//! Brackets that are read as a set or a dictionary (EXPR-9): the warning at
//! each, and how the literal is written in braces.
//!
//! The specification gives brackets to lists (hgl_spec#699). Until they are
//! refused elsewhere (#4064), this compiler reads them as their place says,
//! and warns. Two readers settle what a literal is: the typing pass, for an
//! expression, and the constant reader (`constant.rs`), for a generic value
//! parameter's default and argument. Both ask here for the report.

use hgl_diagnostics::{Category, Diagnostic, Location};
use hgl_source::Span;

use crate::body::origin::TokenRole;
use crate::body::terms::{
    Aggregate, CollectionMode, CoreName, Head, Hook, Match, NameKey, Operand, Predicate, Primitive,
    Role,
};
use crate::body::walk::{self, Edge, Holder};
use crate::body::{BodyStore, OwnerBody, OwnerId, Term, Use, WrittenForm};
use crate::types::Type;
use crate::{codes, local_warning};

/// A written expression: one use of a term, in its owner.
#[derive(Clone, Copy)]
pub(crate) struct Source<'a> {
    store: &'a BodyStore,
    owner: OwnerId,
    used: Use,
}

impl<'a> Source<'a> {
    /// The expression `used` of `owner`.
    pub(crate) fn new(store: &'a BodyStore, owner: OwnerId, used: Use) -> Self {
        Self { store, owner, used }
    }

    fn body(self) -> &'a OwnerBody {
        self.store.owner(self.owner)
    }

    fn to(self, used: Use) -> Self {
        Self { used, ..self }
    }

    fn own(self) -> Self {
        self.to(walk::own(self.body(), self.used))
    }

    fn ungrouped(self) -> Self {
        self.to(walk::ungrouped(self.body(), self.used))
    }

    fn span(self) -> Span {
        self.body().origin(self.own().used.at).span
    }

    fn at(self) -> Location {
        let file = &self.store.files[self.body().key.file as usize];
        Location::new(file.file, self.span())
    }

    /// The text from `start` to `end`, as the parser saw it (SDOC-9).
    fn spelling(self, start: u32, end: u32) -> &'a str {
        let file = &self.store.files[self.body().key.file as usize];
        file.spelling(self.owner, Span::new(start, end))
    }

    fn aggregate(self) -> Option<Aggregate> {
        match self.body().term(self.own().used.term) {
            Term::Apply {
                head: Head::Primitive(Primitive::Aggregate(kind)),
                ..
            } => Some(*kind),
            _ => None,
        }
    }

    /// The written entries of a collection or a tuple, or the two sides of a pair.
    fn entries(self) -> impl Iterator<Item = Self> {
        let inputs = match self.body().term(self.own().used.term) {
            Term::Apply { inputs, .. } => inputs.as_slice(),
            _ => &[],
        };
        inputs
            .iter()
            .map(move |input| self.to(input.value))
            .filter(|entry| entry.body().origin(entry.own().used.at).is_written())
    }

    /// EXPR-9: an entry `key: value`, and no parentheses around one.
    fn pair(self) -> bool {
        !self.grouped()
            && matches!(
                self.body().term(self.own().used.term),
                Term::Apply {
                    head: Head::Primitive(Primitive::Aggregate(Aggregate::Product)),
                    inputs,
                } if inputs.first().is_some_and(|side| side.role == Role::Operand(Operand::Key))
            )
    }

    /// EXPR-1: whether parentheses stand around the expression.
    fn grouped(self) -> bool {
        self.ungrouped().used.at != self.own().used.at
    }
}

/// `ty`, or what it holds where it takes a null too (TYPE-14).
fn present(ty: &Type) -> &Type {
    match ty {
        Type::Nullable(payload) => present(payload),
        ty => ty,
    }
}

/// Whether `node` is brackets that `ty` makes a set or a dictionary. Entries
/// of the other form are reported, and make neither.
fn reads_as_other(node: Source<'_>, ty: &Type) -> bool {
    node.aggregate() == Some(Aggregate::Sequence)
        && match ty {
            Type::Set(_) => !node.entries().any(Source::pair),
            // A place of another type leaves both sides unknown.
            Type::Dict { key, value } => {
                node.entries().all(Source::pair)
                    && (node.entries().next().is_none()
                        || **key != Type::Unknown
                        || **value != Type::Unknown)
            }
            _ => false,
        }
}

/// The warning at the literal `node`, whose final reading is `ty`; `None`
/// where it is no set or dictionary in brackets.
pub(crate) fn warning(node: Source<'_>, ty: &Type) -> Option<Diagnostic> {
    let ty = present(ty);
    let node = node.ungrouped();
    if !reads_as_other(node, ty) {
        return None;
    }
    let kind = match ty {
        Type::Set(_) => "set",
        _ => "dictionary",
    };
    let text = in_braces(node, ty);
    let text = if needs_parentheses(node) {
        format!("({text})")
    } else {
        text
    };
    Some(
        local_warning(
            Category::Type,
            codes::local::SEQUENCE_BRACES_EXPECTED,
            node.at(),
            format!("brackets are read as a `{ty}` here: write the {kind} in braces"),
            "EXPR-9",
        )
        .with_note(format!("write `{text}`")),
    )
}

/// The text of `node`, a value of `ty`, with each set and each dictionary that
/// it writes in brackets written in braces. What a nested call or block gives
/// is left as it is: its own literals have their own warnings.
pub(crate) fn in_braces(node: Source<'_>, ty: &Type) -> String {
    let ty = present(ty);
    let node = node.own();
    let span = node.span();
    if node.grouped() {
        let inner = node.ungrouped();
        return replaced(node, span, vec![(inner.span(), in_braces(inner, ty))]);
    }
    let of = |entry: Source<'_>, ty: &Type| (entry.span(), in_braces(entry, ty));
    let sides = |entry: Source<'_>, types: [&Type; 2]| {
        let sides: Vec<_> = entry.entries().zip(types).collect();
        sides.into_iter().map(|(side, ty)| of(side, ty)).collect()
    };
    let parts: Vec<(Span, String)> = match (node.aggregate(), ty) {
        (Some(Aggregate::Sequence | Aggregate::Braces), Type::Dict { key, value }) => node
            .entries()
            .filter(|entry| entry.pair())
            .flat_map(|entry| -> Vec<_> { sides(entry, [key, value]) })
            .collect(),
        (Some(Aggregate::Sequence | Aggregate::Braces), Type::Set(element))
        | (Some(Aggregate::Sequence), Type::List { element, .. }) => {
            node.entries().map(|entry| of(entry, element)).collect()
        }
        (Some(Aggregate::Product), Type::Tuple(types)) => (node.entries().zip(types))
            .map(|(entry, ty)| of(entry, ty))
            .collect(),
        _ => Vec::new(),
    };
    let text = replaced(node, span, parts);
    let brackets = text
        .strip_prefix('[')
        .and_then(|text| text.strip_suffix(']'));
    let Some(inside) = brackets.filter(|_| reads_as_other(node, ty)) else {
        return text;
    };
    let mut entries = node.entries();
    match (entries.next(), entries.next()) {
        (None, _) if matches!(ty, Type::Set(_)) => "{,}".to_string(),
        (None, _) => "{:}".to_string(),
        // EXPR-9: `{a}` is a block, and `{a,}` the set of one member.
        (Some(sole), None) if matches!(ty, Type::Set(_)) && !has_comma(node) => {
            let after = (span.end - 1 - sole.span().end) as usize;
            let (entry, rest) = inside.split_at(inside.len() - after);
            format!("{{{entry},{rest}}}")
        }
        _ => format!("{{{inside}}}"),
    }
}

/// The text of `span` with each of `parts`, which stand in it in written
/// order, replaced by its text.
fn replaced(node: Source<'_>, span: Span, parts: Vec<(Span, String)>) -> String {
    let mut text = String::new();
    let mut from = span.start;
    for (part, written) in parts {
        text += node.spelling(from, part.start);
        text += &written;
        from = part.end;
    }
    text + node.spelling(from, span.end)
}

/// Whether a comma stands directly in the literal `node`.
fn has_comma(node: Source<'_>) -> bool {
    let tokens = &node.body().origin(node.own().used.at).tokens;
    tokens.iter().any(|(role, _)| *role == TokenRole::Comma)
}

/// Whether braces that begin with `name:` would be read as a symbol's
/// configuration (EXPR-10).
fn begins_with_a_name(node: Source<'_>) -> bool {
    let Some(key) = node
        .entries()
        .next()
        .filter(|entry| entry.pair())
        .and_then(|entry| entry.entries().next())
    else {
        return false;
    };
    !key.grouped()
        && matches!(
            key.body().term(key.own().used.term),
            Term::Ref(NameKey::Lexical(path)) if path.len() == 1
        )
}

/// Whether the literal `node`, written in braces where it stands, needs
/// parentheses: after a symbol, where its first key is a name (EXPR-10); in
/// the header of an `if`, `for`, `switch`, `when` or `while`, whose first
/// open brace begins the body (CTRL-9); and in a relation of a `requires`,
/// where a brace opens a set of types or constants (GEN-3).
fn needs_parentheses(node: Source<'_>) -> bool {
    let body = node.body();
    let start = node.span().start;
    let named = begins_with_a_name(node);
    let mut term = node.own().used.term;
    // Each step goes to a term nearer the root: the walk ends.
    for _ in 0..=body.terms.len() {
        let Some((holder, occurrence)) = body.parents.holder(term) else {
            return false;
        };
        if in_group(
            body,
            Use {
                term,
                at: occurrence,
            },
        ) {
            return false;
        }
        let Holder::Term { parent, edge } = holder else {
            return false;
        };
        let first = body.origin(body.term_site(term)).span.start == start;
        match (body.term(parent.term), edge) {
            // A `case` label is no header, and no more is a loop form's list.
            (Term::Select { .. }, Edge::Subject) => return true,
            (Term::Select { arms, .. }, Edge::ArmTest(index)) => {
                return matches!(arms[index].test, Match::Boolean(_));
            }
            (Term::Iterate { collect, .. }, Edge::Domain) => {
                return *collect == CollectionMode::Nothing;
            }
            (Term::Apply { head, inputs }, Edge::Input(index)) => {
                let role = &inputs[index].role;
                match (head, role) {
                    (
                        Head::Primitive(Primitive::Hook(Hook::When)),
                        Role::Operand(Operand::Guard),
                    ) => return true,
                    (
                        Head::Identity(CoreName::Binary(_) | CoreName::Unary(_)),
                        Role::Operand(slot),
                    ) => {
                        let after_symbol = matches!(slot, Operand::Right | Operand::Sole);
                        if named && first && after_symbol {
                            return true;
                        }
                    }
                    // What stands before a suffix, `.` or `[`.
                    (
                        Head::Identity(CoreName::GetItem | CoreName::GetAttr | CoreName::Slice),
                        Role::Operand(Operand::Base),
                    )
                    | (
                        Head::Primitive(
                            Primitive::Range
                            | Primitive::Predicate(Predicate::Is | Predicate::Cast),
                        ),
                        _,
                    ) => {}
                    (
                        Head::Primitive(Primitive::Predicate(
                            Predicate::Equal | Predicate::NotEqual | Predicate::Membership,
                        )),
                        _,
                    ) => return true,
                    _ => return false,
                }
            }
            (Term::Apply { .. }, Edge::Callee) | (Term::Gap { .. }, _) => {}
            _ => return false,
        }
        term = parent.term;
    }
    false
}

/// Whether parentheses stand between the occurrence `used` and its term.
fn in_group(body: &OwnerBody, used: Use) -> bool {
    let site = body.term_site(used.term);
    let mut at = used.at;
    while at != site {
        let origin = body.origin(at);
        if origin.form == WrittenForm::Paren {
            return true;
        }
        let Some(inner) = origin.wrapped else {
            return false;
        };
        at = inner;
    }
    false
}

/// The warning for `node`, a value of `ty`, and for each literal that is a
/// part of it, added to `found`.
pub(crate) fn warn_within(node: Source<'_>, ty: &Type, found: &mut Vec<Diagnostic>) {
    let ty = present(ty);
    let node = node.ungrouped();
    found.extend(warning(node, ty));
    match (node.aggregate(), ty) {
        (Some(Aggregate::Sequence | Aggregate::Braces), Type::Dict { key, value }) => {
            for entry in node.entries().filter(|entry| entry.pair()) {
                for (side, ty) in entry.entries().zip([key, value]) {
                    warn_within(side, ty, found);
                }
            }
        }
        (
            Some(Aggregate::Sequence | Aggregate::Braces),
            Type::Set(element) | Type::List { element, .. },
        ) => {
            for entry in node.entries() {
                warn_within(entry, element, found);
            }
        }
        (Some(Aggregate::Product), Type::Tuple(types)) => {
            for (entry, ty) in node.entries().zip(types) {
                warn_within(entry, ty, found);
            }
        }
        _ => {}
    }
}
