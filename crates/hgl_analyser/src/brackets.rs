//! Brackets that are read as a set or a dictionary (EXPR-9): the warning at
//! each, and how the literal is written in braces.
//!
//! The specification gives brackets to lists (hgl_spec#699). Until they are
//! refused elsewhere (#4064), this compiler reads them as their place says,
//! and warns. Two readers settle what a literal is: the typing pass, for an
//! expression, and the constant reader (`constant.rs`), for a generic value
//! parameter's default and argument. Both ask here for the report.
//!
//! Both ask here too whether braces round one expression, which are a block
//! (CTRL-10), stand where a set of one member, `{a,}`, may have been meant.

use hgl_diagnostics::{Category, Diagnostic};
use hgl_source::Span;

use crate::body::origin::TokenRole;
use crate::body::terms::{
    Aggregate, CollectionMode, CoreName, Head, Hook, Match, Operand, Predicate, Primitive, Role,
};
use crate::body::walk::{self, Edge, Holder};
use crate::body::{OwnerBody, Term, Use};
use crate::types::Type;
use crate::written_use::Written;
use crate::{codes, local_warning};

/// The text of `node`'s file from `start` to `end`, as the parser saw it
/// (SDOC-9).
fn spelling(node: Written<'_>, start: u32, end: u32) -> &str {
    let file = &node.store.files[node.body().key.file as usize];
    file.spelling(node.owner, Span::new(start, end))
}

/// EXPR-9: an entry `key: value`, and no parentheses around one.
fn colon(entry: Written<'_>) -> bool {
    entry.direct() && entry.pair()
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
fn reads_as_other(node: Written<'_>, ty: &Type) -> bool {
    node.aggregate() == Some(Aggregate::Sequence)
        && match ty {
            Type::Set(_) => !node.entries().any(colon),
            // A place of another type leaves both sides unknown.
            Type::Dict { key, value } => {
                node.entries().all(colon)
                    && (node.entries().next().is_none()
                        || **key != Type::Unknown
                        || **value != Type::Unknown)
            }
            _ => false,
        }
}

/// The warning at the literal `node`, whose final reading is `ty`; `None`
/// where it is no set or dictionary in brackets.
pub(crate) fn warning(node: Written<'_>, ty: &Type) -> Option<Diagnostic> {
    let ty = present(ty);
    let node = node.ungrouped();
    // ERR-9: a literal that does not end is the parser's to report.
    if !reads_as_other(node, ty) || !has(node, TokenRole::Close) {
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
pub(crate) fn in_braces(node: Written<'_>, ty: &Type) -> String {
    let ty = present(ty);
    let node = node.own();
    let span = node.span();
    // ERR-9: a group with nothing in it is its own inside, and stays as it is.
    let inner = node.ungrouped();
    if inner.site() != node.site() {
        return replaced(node, span, vec![(inner.span(), in_braces(inner, ty))]);
    }
    let of = |entry: Written<'_>, ty: &Type| (entry.span(), in_braces(entry, ty));
    let sides = |entry: Written<'_>, types: [&Type; 2]| {
        let sides: Vec<_> = entry.entries().zip(types).collect();
        sides.into_iter().map(|(side, ty)| of(side, ty)).collect()
    };
    let parts: Vec<(Span, String)> = match (node.aggregate(), ty) {
        (Some(Aggregate::Sequence | Aggregate::Braces), Type::Dict { key, value }) => node
            .entries()
            .filter(|entry| colon(*entry))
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
        (Some(sole), None) if matches!(ty, Type::Set(_)) && !has(node, TokenRole::Comma) => {
            let after = (span.end - 1 - sole.span().end) as usize;
            let (entry, rest) = inside.split_at(inside.len() - after);
            format!("{{{entry},{rest}}}")
        }
        _ => format!("{{{inside}}}"),
    }
}

/// The text of `span` with each of `parts`, which stand in it in written
/// order, replaced by its text.
fn replaced(node: Written<'_>, span: Span, parts: Vec<(Span, String)>) -> String {
    let mut text = String::new();
    let mut from = span.start;
    for (part, written) in parts {
        text += spelling(node, from, part.start);
        text += &written;
        from = part.end;
    }
    text + spelling(node, from, span.end)
}

/// EXPR-9, CTRL-10: why a block that stands for a set is no constant, where
/// [`one_member`] finds one.
pub(crate) const BLOCK_FOR_A_SET: &str =
    "braces round one expression are a block, and a set of one member ends in a comma, `{a,}`";

/// EXPR-9: the expression alone in the braces `node`, where they are an
/// argument or an initializer and `ty` is a set, with the type of its members.
/// Such braces are a block, and no place makes them a set. An arm of an `if`
/// and the body of a function are blocks that nobody writes as a set.
pub(crate) fn one_member<'a, 't>(
    node: Written<'a>,
    ty: &'t Type,
) -> Option<(Written<'a>, &'t Type)> {
    let Type::Set(member) = present(ty) else {
        return None;
    };
    let node = node.ungrouped();
    let Term::Region {
        steps,
        tail: Some(tail),
    } = node.term()
    else {
        return None;
    };
    let body = node.body();
    let (parent, edge) = body.parents.parent(node.used.term)?;
    let given = match (body.term(parent.term), edge) {
        (Term::Bind { .. }, Edge::Initializer) => true,
        (Term::Apply { inputs, .. }, Edge::Input(index)) => matches!(
            inputs[index].role,
            Role::Positional | Role::Labelled(_) | Role::Configuration(_) | Role::Generic
        ),
        _ => false,
    };
    (given && steps.is_empty()).then(|| (node.to(*tail), &**member))
}

/// Whether a token of the role `wanted` stands directly in the literal `node`.
fn has(node: Written<'_>, wanted: TokenRole) -> bool {
    let tokens = &node.body().origin(node.own().used.at).tokens;
    tokens.iter().any(|(role, _)| *role == wanted)
}

/// Whether braces that begin with `name:` would be read as a symbol's
/// configuration (EXPR-10).
fn begins_with_a_name(node: Written<'_>) -> bool {
    let key = (node.entries().next())
        .filter(|entry| colon(*entry))
        .and_then(|entry| entry.entries().next());
    // LEX-9: a member name is any word, a reserved one such as `true` too.
    key.is_some_and(|key| {
        let word = |c: char| c == '_' || c.is_alphanumeric();
        key.text().chars().all(word) && !key.text().starts_with(|c: char| c.is_numeric())
    })
}

/// Whether the literal `node`, written in braces where it stands, needs
/// parentheses: after a symbol, where its first key is a name (EXPR-10); in
/// the header of an `if`, `for`, `switch`, `when` or `while`, whose first
/// open brace begins the body (CTRL-9); and in a relation of a `requires`,
/// where a brace opens a set of types or constants (GEN-3).
fn needs_parentheses(node: Written<'_>) -> bool {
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

/// Whether parentheses stand around the occurrence `used` of its term.
fn in_group(body: &OwnerBody, used: Use) -> bool {
    walk::ungrouped(body, used).at != walk::own(body, used).at
}

/// The warning for `node`, a value of `ty`, and for each literal that is a
/// part of it, added to `found`.
pub(crate) fn warn_within(node: Written<'_>, ty: &Type, found: &mut Vec<Diagnostic>) {
    let ty = present(ty);
    let node = node.ungrouped();
    found.extend(warning(node, ty));
    match (node.aggregate(), ty) {
        (Some(Aggregate::Sequence | Aggregate::Braces), Type::Dict { key, value }) => {
            for entry in node.entries().filter(|entry| colon(*entry)) {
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
