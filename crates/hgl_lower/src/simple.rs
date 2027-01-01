//! The ordinary values that a target can write without reading the typed
//! tree: a literal, a literal with a minus, and a local. Part of lowering.
//!
//! ```text
//! Operand, Ordinary --[simple]--> Simple --> (hgl_rust prints)
//! a trace's Cell --[literal, micros]--> Simple, its time
//! ```
//!
//! The hgl-rust target reads no expression of the analyser's. Slice N3 of
//! `docs/design/hgl-rust/PLAN.md` lowers every ordinary value to a `Value` of
//! the node IR and takes this module away.

use hgl_analyser::hir::{
    Argument, Expr, ExprKind, Form, LocalId, Node, Stmt, UnaryOperator, Value,
};
use hgl_analyser::{ConstantValue, NamedKind, Program, Type};

use crate::statement::Ordinary;
use crate::types::{fields_of, fixed_list_size, parts_of};
use crate::wire::Operand;

/// An ordinary value that is evaluated by naming it: it cannot fail, and it
/// is the same wherever it is written (EXPR-2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Simple {
    /// An `i64` literal, its minus included: the least `i64` too (LEX-7).
    Int(i64),
    /// An `f64` literal, its minus included. It is finite.
    Float(f64),
    /// `true` or `false`.
    Bool(bool),
    /// The literal `null` (TYPE-14).
    Null,
    /// A local of the body the value stands in.
    Local(LocalId),
}

impl Ordinary {
    /// This value, where it is simple.
    pub fn simple(&self) -> Option<Simple> {
        simple(&self.value)
    }
}

/// `value`, where it is a literal or a local.
pub(crate) fn simple(value: &Expr) -> Option<Simple> {
    local(value).or_else(|| literal(value))
}

/// `value`, where it is a local read as it is declared, with no conversion.
pub fn local(value: &Expr) -> Option<Simple> {
    match value.kind {
        ExprKind::Local(local) if !value.widened => Some(Simple::Local(local)),
        _ => None,
    }
}

/// TST-5, TYPE-14. The payload of a nullable scalar cell in either spelling.
/// A published null has no payload. The caller handles an absent cell separately.
pub fn nullable_payload(value: &Expr) -> Option<Expr> {
    let value = match &value.kind {
        ExprKind::Delta { arguments } => &arguments.first()?.value,
        _ => value,
    };
    (!null(value)).then(|| payload(value))
}

/// TYPE-14. `value` as its own type has it, where its place takes a nullable of that.
pub fn payload(value: &Expr) -> Expr {
    Expr {
        widened: false,
        ..value.clone()
    }
}

/// TST-3, TST-5, TST-7. A value of a trace, or the time of a cell, as value code of the
/// test or the graph whose `locals` those are: for one that is no literal. The cell keeps the typed
/// expression beside it.
pub fn worked_out(
    lowered: &crate::Lowered,
    locals: &[hgl_analyser::hir::Local],
    value: &Expr,
) -> (Vec<crate::nodes::Local>, crate::code::Value) {
    let body = hgl_analyser::hir::Body {
        locals: locals.to_vec(),
        // UNIT-12. What a `switch` in a block of it binds is looked for here.
        statements: vec![Stmt::Expr(value.clone())],
    };
    crate::code::isolated(lowered, &body, value)
}

/// The V that a cell of the trace of a nullable set, list, dictionary or struct publishes,
/// whole or as its change, or `None` for a null (TYPE-16g). Unlike a scalar's, the change of
/// such a V is a delta of its own, which can stand where that of the nullable does.
pub fn composite_payload(value: &Expr) -> Option<Expr> {
    if let ExprKind::Widen(inner) | ExprKind::NullableValue(inner) = &value.kind {
        return composite_payload(inner);
    }
    match &value.ty {
        Type::Delta(of) if !matches!(**of, Type::Nullable(_)) => Some(value.clone()),
        _ => nullable_payload(value),
    }
}

/// A leaf of a composite that is written out: a part of a scalar type, an enum or the
/// nullable of one.
#[derive(Debug, Clone, PartialEq)]
pub enum Leaf<'a> {
    /// A number or a truth value, fitted to the part's type (EXPR-5).
    Simple(Simple),
    /// A `str` literal, escapes decoded (LEX-8).
    Text(&'a str),
    /// A value that the test works out: that of a scalar part, or of a part that has
    /// parts itself, whose way then leads to the whole of it ([`worked_out`]).
    Computed(&'a Expr),
    /// A member of an enum, or a literal of another scalar type (TYPE-7, LEX-11).
    Written(Box<Expr>),
    /// TYPE-14. A publication of a nullable part, null or not, or computed:
    /// [`nullable_payload`] has its value.
    Nullable(&'a Expr),
    /// TYPE-5. The null of an optional field that the constructor leaves out.
    LeftOut,
    /// TYPE-16d, TYPE-16i. The part loses its value: a change names it in `removed`, or
    /// names there what it is a part of.
    Lost,
}

/// The most leaves that one cell takes away by the names of what they are parts of. A
/// struct can hold another twice at each of many depths.
const LOST: usize = 1024;

/// The leaves of one cell, each with the way that leads to it, the outermost
/// step first: a field by its name, and a position of a tuple or a list by its
/// number.
pub type Leaves<'a> = Vec<(Vec<String>, Leaf<'a>)>;

/// A written composite cell, including updates with no leaf to carry them.
#[derive(Debug, Default)]
pub struct CellLeaves<'a> {
    /// The path and value of each scalar update.
    pub paths: Leaves<'a>,
    /// The first explicitly present child without any leaf updates (TST-5).
    pub empty_child: Option<hgl_diagnostics::Location>,
}

impl<'a> CellLeaves<'a> {
    /// Those of a whole value that the test works out: its own way is empty.
    fn computed(value: &'a Expr) -> Self {
        Self {
            paths: vec![(Vec::new(), Leaf::Computed(value))],
            empty_child: None,
        }
    }
}

/// Whether `value` can be null only as the test runs.
fn unsettled_null(value: &Expr) -> bool {
    matches!(value.ty, Type::Nullable(_))
        && !matches!(value.kind, ExprKind::Delta { .. })
        && !null(value)
}

/// The leaves that `value`, a cell of the trace of a struct, a tuple or a fixed
/// list, publishes. `of` is the type of the trace. A whole value gives every leaf
/// of `of`, and the fields of its own struct beside them (TIME-9a.1, TYPE-5), and
/// a delta those that it names (TYPE-16), what it takes away after what it gives. A part
/// that is no literal is a [`Leaf::Computed`], and so is a whole `value` that is none,
/// whose way is empty. `None` for a delta that has a computed value that can be null or
/// takes away a computed part, and for a null where a scalar is.
pub fn leaves<'a>(program: &Program, of: &Type, value: &'a Expr) -> Option<CellLeaves<'a>> {
    let parts: Vec<Part<'a>> = match (&value.kind, of) {
        (ExprKind::Tuple(entries), Type::Tuple(positions)) if entries.len() == positions.len() => {
            let entries = entries.iter().zip(positions).enumerate();
            entries
                .map(|(place, (entry, ty))| (place.to_string(), ty.clone(), Some(entry)))
                .collect()
        }
        (ExprKind::Sequence(entries), Type::List { element, size }) => {
            fixed_list_size(size.as_ref())?;
            let entries = entries.iter().enumerate();
            entries
                .map(|(place, entry)| (place.to_string(), (**element).clone(), Some(entry)))
                .collect()
        }
        (ExprKind::Delta { arguments }, Type::List { element, size }) => {
            fixed_list_size(size.as_ref())?;
            let mut updated = Vec::new();
            let slot = removed_slot(program, of);
            for argument in arguments.iter().filter(|given| given.parameter != slot) {
                // TYPE-16: `updated` is the first property of a list's delta.
                let (Some(0), ExprKind::Pairs(entries)) =
                    (argument.parameter, &argument.value.kind)
                else {
                    return None;
                };
                for (place, entry) in entries {
                    let Simple::Int(place @ 0..) = literal(place)? else {
                        return None;
                    };
                    updated.push((place.to_string(), (**element).clone(), Some(entry)));
                }
            }
            updated
        }
        (ExprKind::Delta { arguments }, Type::Tuple(positions)) => {
            let entries = updated_positions(arguments)?;
            let entries = entries.iter().zip(positions).enumerate();
            entries
                .filter(|(_, (entry, _))| !null(entry))
                .map(|(place, (entry, ty))| (place.to_string(), ty.clone(), Some(entry)))
                .collect()
        }
        (ExprKind::Construct { arguments, .. }, _) => {
            // TYPE-5: a default that a whole value takes is evaluated, not written.
            match constructed(program, value, arguments) {
                Some(parts) => parts,
                None => return Some(CellLeaves::computed(value)),
            }
        }
        (ExprKind::Delta { arguments }, _) => {
            // TYPE-16c. Null in a struct delta means no update to that field.
            let slot = removed_slot(program, of);
            let given = arguments.iter().filter(|given| given.parameter != slot);
            let mut fields = named(fields_of(program, of)?, given)?;
            fields.retain(|(_, _, field)| !field.is_some_and(null));
            fields
        }
        _ if null(value) => return None,
        _ => return Some(CellLeaves::computed(value)),
    };
    let change = matches!(value.kind, ExprKind::Delta { .. });
    let mut found = CellLeaves::default();
    for (name, ty, given) in parts {
        if composite(&ty) {
            let given = given?;
            let child = leaves(program, &ty, given)?;
            if found.empty_child.is_none() {
                found.empty_child = child
                    .empty_child
                    .or_else(|| child.paths.is_empty().then_some(given.at));
            }
            for (mut path, leaf) in child.paths {
                path.insert(0, name.clone());
                found.paths.push((path, leaf));
            }
            continue;
        }
        let leaf = match given {
            None => Leaf::LeftOut,
            // TYPE-16c, TYPE-16g. Whether a computed null is an update is not known here.
            Some(given) if change && unsettled_null(given) => return None,
            Some(given) if matches!(ty, Type::Nullable(_)) => Leaf::Nullable(given),
            Some(given) => match &given.kind {
                ExprKind::Literal(Value::Str(text)) => Leaf::Text(text),
                // TYPE-16i: a delta takes a field's value as a nullable.
                _ => {
                    let original = given;
                    let given = payload(given);
                    match scalar(&given) {
                        Some(leaf) => leaf,
                        None if fitted_literal(&given) == Some(Simple::Null) => return None,
                        None => Leaf::Computed(original),
                    }
                }
            },
        };
        found.paths.push((vec![name], leaf));
    }
    if let ExprKind::Delta { arguments } = &value.kind {
        let mut left = LOST;
        for (name, ty) in removed_parts(program, of, arguments)? {
            lost_leaves(program, &ty, &mut vec![name], &mut found.paths, &mut left)?;
        }
    }
    Some(found)
}

/// TYPE-16d. The place of `removed` among the properties of the delta of `of`, a struct, a
/// tuple or a list. A struct has it after its fields.
pub(crate) fn removed_slot(program: &Program, of: &Type) -> Option<usize> {
    match of {
        Type::Tuple(_) | Type::List { .. } => Some(1),
        _ => fields_of(program, of).map(|fields| fields.len()),
    }
}

/// TYPE-16i. The fields or the positions that a change of `of` takes away, each with its
/// type. `None` where one of them is not written out.
fn removed_parts(
    program: &Program,
    of: &Type,
    arguments: &[Argument],
) -> Option<Vec<(String, Type)>> {
    let slot = removed_slot(program, of);
    let Some(removed) = arguments.iter().find(|given| given.parameter == slot) else {
        return Some(Vec::new());
    };
    let ExprKind::Sequence(names) = &removed.value.kind else {
        return None;
    };
    let parts = few_parts(program, of)?;
    let part = |name: &Expr| {
        let name = match scalar_literal(name) {
            Some(Value::Str(name)) => name.clone(),
            _ => match literal(name)? {
                Simple::Int(place) => place.to_string(),
                _ => return None,
            },
        };
        parts.iter().find(|(part, _)| *part == name).cloned()
    };
    names.iter().map(part).collect()
}

/// The parts of the composite `of` ([`parts_of`]). `None` for a list of more than [`LOST`]
/// elements.
fn few_parts(program: &Program, of: &Type) -> Option<Vec<(String, Type)>> {
    if let Type::List { size, .. } = of {
        let ConstantValue::Int(length) = fixed_list_size(size.as_ref())?.value else {
            return None;
        };
        usize::try_from(length)
            .ok()
            .filter(|length| *length <= LOST)?;
    }
    parts_of(program, of)
}

/// Each leaf of a part of the type `ty`, to which `path` leads, as lost. `None` where there
/// are more than are `left`.
fn lost_leaves(
    program: &Program,
    ty: &Type,
    path: &mut Vec<String>,
    found: &mut Leaves<'_>,
    left: &mut usize,
) -> Option<()> {
    *left = left.checked_sub(1)?;
    if !composite(ty) {
        found.push((path.clone(), Leaf::Lost));
        return Some(());
    }
    for (name, ty) in few_parts(program, ty)? {
        path.push(name);
        lost_leaves(program, &ty, path, found, left)?;
        path.pop();
    }
    Some(())
}

/// `value` as a leaf, where it is a literal or a member of an enum and no null.
fn scalar(value: &Expr) -> Option<Leaf<'static>> {
    if let Some(simple) = fitted_literal(value) {
        return (simple != Simple::Null).then_some(Leaf::Simple(simple));
    }
    let written = scalar_literal(value).is_some() || enum_member(value).is_some();
    written.then(|| Leaf::Written(Box::new(value.clone())))
}

/// TYPE-5. The fields of the constructor `value`, each with what is written for it, and
/// after those the optional ones that it leaves out, with nothing. `None` where a field
/// takes its default: that is evaluated, not written.
fn constructed<'a>(
    program: &Program,
    value: &Expr,
    arguments: &'a [Argument],
) -> Option<Vec<Part<'a>>> {
    let fields = fields_of(program, &value.ty)?;
    let written = |place| {
        let mut arguments = arguments.iter();
        arguments.any(|argument| argument.parameter == Some(place))
    };
    let mut left_out = Vec::new();
    for (place, (field, ty)) in fields.iter().enumerate() {
        if written(place) {
            continue;
        }
        if field.has_default || !matches!(ty, Type::Nullable(_)) {
            return None;
        }
        left_out.push((field.name.clone(), ty.clone(), None));
    }
    let mut parts = named(fields, arguments)?;
    parts.append(&mut left_out);
    Some(parts)
}

/// A whole ordinary value that is written out, part by part: what an `atomic` of a
/// struct, a tuple or a list publishes (TYPE-9).
#[derive(Debug, Clone, PartialEq)]
pub enum Written {
    /// A literal of a scalar type, or a member of an enum.
    Scalar(Box<Expr>),
    /// The null of a nullable (TYPE-14).
    Null,
    /// The value of a nullable that is not null.
    Present(Box<Written>),
    /// Each field of a struct in the order of its declaration, or each position of a
    /// tuple.
    Members(Vec<Written>),
    /// The elements of a list, of a fixed length or not.
    Elements(Vec<Written>),
    /// A set.
    Set {
        /// Its type.
        of: Type,
        /// Where it is written.
        at: hgl_diagnostics::Location,
        /// Its members, as written: one can be there twice (COLL-7).
        members: Vec<Written>,
    },
    /// A dictionary.
    Dict {
        /// Its type.
        of: Type,
        /// Where it is written.
        at: hgl_diagnostics::Location,
        /// Each key with its value, as written: a key can be there twice (COLL-7).
        entries: Vec<(Written, Written)>,
    },
}

/// `value`, a value of the type `of`, part by part. `None` where a part of it is not
/// written out.
pub fn written(program: &Program, of: &Type, value: &Expr) -> Option<Written> {
    if let Type::Nullable(payload) = of {
        return Some(match nullable_payload(value) {
            None => Written::Null,
            Some(value) => Written::Present(Box::new(written(program, payload, &value)?)),
        });
    }
    if let Type::Atomic(whole) = of {
        return written(program, whole, value);
    }
    match (&value.kind, of) {
        (ExprKind::Tuple(entries), Type::Tuple(positions)) if entries.len() == positions.len() => {
            let entries = entries.iter().zip(positions);
            let entries = entries.map(|(entry, ty)| written(program, ty, entry));
            Some(Written::Members(entries.collect::<Option<_>>()?))
        }
        (ExprKind::Sequence(entries), Type::List { element, .. }) => {
            let entries = entries.iter().map(|entry| written(program, element, entry));
            Some(Written::Elements(entries.collect::<Option<_>>()?))
        }
        (ExprKind::Sequence(members), Type::Set(member)) => {
            let members = members.iter().map(|value| written(program, member, value));
            Some(Written::Set {
                of: of.clone(),
                at: value.at,
                members: members.collect::<Option<_>>()?,
            })
        }
        (ExprKind::Pairs(entries), Type::Dict { key, value: held }) => {
            let entries = entries.iter().map(|(at, value)| {
                let at = written(program, key, at)?;
                Some((at, written(program, held, value)?))
            });
            Some(Written::Dict {
                of: of.clone(),
                at: value.at,
                entries: entries.collect::<Option<_>>()?,
            })
        }
        (ExprKind::Construct { arguments, .. }, _) => {
            let given = constructed(program, value, arguments)?;
            let members = fields_of(program, &value.ty)?
                .into_iter()
                .map(|(field, _)| {
                    let mut given = given.iter();
                    let (_, ty, value) = given.find(|(name, _, _)| *name == field.name)?;
                    match value {
                        Some(value) => written(program, ty, value),
                        None => Some(Written::Null),
                    }
                });
            Some(Written::Members(members.collect::<Option<_>>()?))
        }
        _ => {
            let literal = scalar(value).is_some();
            literal.then(|| Written::Scalar(Box::new(value.clone())))
        }
    }
}

/// What a cell of the trace of a set or a dictionary publishes, where that is
/// written out.
#[derive(Debug, Default)]
pub struct Entries<'a> {
    /// What the cell gives: each member of a set, or each key of a dictionary with
    /// its value.
    pub changed: Vec<(&'a Expr, Option<&'a Expr>)>,
    /// What a change takes away.
    pub removed: Vec<&'a Expr>,
    /// EXPR-2. That is written before what comes.
    pub removed_first: bool,
}

/// The entries of `value`, a cell of the trace of the set or the dictionary `of`: a
/// whole value or a change (TST-5, TYPE-16). `None` where it is not written out.
pub fn entries<'a>(of: &Type, value: &'a Expr) -> Option<Entries<'a>> {
    let changed = |value: &'a Expr| match (&value.kind, of) {
        (ExprKind::Sequence(members), Type::Set(_)) => {
            Some(members.iter().map(|member| (member, None)).collect())
        }
        (ExprKind::Pairs(entries), Type::Dict { .. }) => {
            let entries = entries.iter().map(|(key, value)| (key, Some(value)));
            Some(entries.collect())
        }
        _ => None,
    };
    let ExprKind::Delta { arguments } = &value.kind else {
        return Some(Entries {
            changed: changed(value)?,
            ..Entries::default()
        });
    };
    let mut entries = Entries {
        removed_first: arguments
            .first()
            .is_some_and(|first| first.parameter == Some(1)),
        ..Entries::default()
    };
    for argument in arguments {
        // TYPE-16c: what came is the first property of either delta, and what left
        // the second.
        match (argument.parameter?, &argument.value.kind) {
            (0, _) => entries.changed = changed(&argument.value)?,
            (1, ExprKind::Sequence(keys)) => entries.removed = keys.iter().collect(),
            _ => return None,
        }
    }
    Some(entries)
}

/// What a cell of the trace of a list that grows publishes, where that is written out.
#[derive(Debug)]
pub enum Positions<'a> {
    /// The list of these elements.
    Whole(Vec<&'a Expr>),
    /// A change (TYPE-16e).
    Delta {
        /// The positions that come, each with its value.
        updated: Vec<(&'a Expr, &'a Expr)>,
        /// Those that lose their value.
        removed: Vec<&'a Expr>,
        /// The new size, or below zero a count to reduce the list by.
        size: Option<Box<Expr>>,
        /// EXPR-2. Which of these three are written, by their place here, in that order.
        order: Vec<usize>,
    },
}

/// The same as [`entries`] for a list whose size is not in its type: a whole value or a
/// change. `None` where it is not written out.
pub fn positions(value: &Expr) -> Option<Positions<'_>> {
    let arguments = match &value.kind {
        ExprKind::Sequence(elements) => return Some(Positions::Whole(elements.iter().collect())),
        ExprKind::Delta { arguments } => arguments,
        _ => return None,
    };
    let (mut updated, mut removed, mut size) = (Vec::new(), Vec::new(), None);
    for argument in arguments {
        // TYPE-16c: the properties of a list's delta, in their order.
        match (argument.parameter?, &argument.value.kind) {
            (0, ExprKind::Pairs(entries)) => {
                updated = entries.iter().map(|(at, element)| (at, element)).collect();
            }
            (1, ExprKind::Sequence(positions)) => removed = positions.iter().collect(),
            // A null says that the size stays. The property is an `i64?`, and the count that
            // is written for it an `i64` (TYPE-14).
            (2, ExprKind::Literal(Value::Null)) => {}
            (2, _) => {
                size = Some(Box::new(Expr {
                    widened: false,
                    ..argument.value.clone()
                }));
            }
            _ => return None,
        }
    }
    Some(Positions::Delta {
        updated,
        removed,
        size,
        order: arguments.iter().filter_map(|of| of.parameter).collect(),
    })
}

/// A part of a composite: its step in a path, its type, and what is written for it.
type Part<'a> = (String, Type, Option<&'a Expr>);

/// The fields that `arguments` give, each with its name and its type.
fn named<'a>(
    fields: Vec<(&hgl_analyser::Member, Type)>,
    arguments: impl IntoIterator<Item = &'a Argument>,
) -> Option<Vec<Part<'a>>> {
    let given = arguments.into_iter().map(|argument| {
        let (field, ty) = fields.get(argument.parameter?)?;
        Some((field.name.clone(), ty.clone(), Some(&argument.value)))
    });
    given.collect()
}

/// What a tuple's change gives for each position, null where it has no update
/// (TYPE-16c). `None` where that is not written out. What the change takes away is its
/// other property.
pub(crate) fn updated_positions(arguments: &[Argument]) -> Option<&[Expr]> {
    // TYPE-16d: `updated` is the first property.
    let mut given = arguments.iter();
    let Some(updated) = given.find(|argument| argument.parameter == Some(0)) else {
        return Some(&[]);
    };
    match &updated.value.kind {
        ExprKind::Tuple(entries) => Some(entries),
        _ => None,
    }
}

/// Whether `value` is a null that is written out.
fn null(value: &Expr) -> bool {
    matches!(value.kind.placed_literal(), Some(Value::Null))
}

/// Whether a part of the type `ty` has parts of its own in a trace.
fn composite(ty: &Type) -> bool {
    match ty {
        Type::Named { kind, .. } => *kind == NamedKind::Struct,
        Type::Tuple(_) => true,
        Type::List { size, .. } => fixed_list_size(size.as_ref()).is_some(),
        _ => false,
    }
}

impl Operand {
    /// This operand, where it is an ordinary value that is simple. `None`
    /// for a connection, for the null of a parameter left out, and for a
    /// default that is no literal: its locals are its own (UNIT-7).
    pub fn simple(&self) -> Option<Simple> {
        match self {
            Operand::Value { value } => value.simple(),
            Operand::Default { value, .. } => literal(&value.value),
            _ => None,
        }
    }

    /// TYPE-14: the `T` itself, where this ordinary `T` is taken as a `T?`. `None` for
    /// any other operand.
    pub fn payload(&self) -> Option<Operand> {
        let mut payload = self.clone();
        let value = match &mut payload {
            Operand::Value { value } => &mut value.value,
            Operand::Default { value, .. } => &mut value.value,
            _ => return None,
        };
        // `take` leaves `false` and gives what the flag was.
        std::mem::take(&mut value.widened).then_some(payload)
    }

    /// A literal option after numeric fitting (EXPR-5).
    pub fn fitted_literal(&self) -> Option<Simple> {
        match self {
            Operand::Value { value } => fitted_literal(&value.value),
            Operand::Default { value, .. } => fitted_literal(&value.value),
            _ => None,
        }
    }
}

/// RUN-6: a literal bound, in microseconds or explicitly null. A
/// configuration field can widen a literal to its nullable type.
pub fn bound(operand: &Operand) -> Option<Option<i64>> {
    let Operand::Value { value } = operand else {
        return None;
    };
    match &value.value.kind {
        ExprKind::Literal(Value::Null) => Some(None),
        ExprKind::Literal(Value::Duration(time)) => Some(Some(*time)),
        ExprKind::Literal(Value::Temporal(parts)) => parts.epoch_micros().map(Some),
        _ => None,
    }
}

/// `time`, the time of a cell of a timed trace (TST-7), as microseconds from the
/// run's start, where it is a duration offset or a datetime literal.
pub fn micros(time: &Expr, start: i64) -> Option<i64> {
    match time.kind {
        ExprKind::Literal(Value::Duration(micros)) if !time.widened => Some(micros),
        ExprKind::Literal(Value::Temporal(ref parts)) if !time.widened => {
            parts.epoch_micros()?.checked_sub(start)
        }
        _ => None,
    }
}

/// `value` as a literal, with a minus or without. One that is taken as a `T?`
/// (TYPE-14) or as an `f64` (EXPR-5) is none. A cell of a trace is read by it
/// too: it must be written out.
pub fn literal(value: &Expr) -> Option<Simple> {
    if value.widened {
        return None;
    }
    match &value.kind {
        ExprKind::Literal(Value::Int(value)) => Some(Simple::Int(*value)),
        ExprKind::Literal(Value::Float(value)) if value.is_finite() => Some(Simple::Float(*value)),
        ExprKind::Literal(Value::Bool(value)) => Some(Simple::Bool(*value)),
        ExprKind::Literal(Value::Null) => Some(Simple::Null),
        // A minus is a call of core's candidate for the literal's type
        // (EXPR-13). An option in braces is an argument before the operand.
        ExprKind::Call {
            form: Form::Unary(UnaryOperator::Negate),
            arguments,
            ..
        } => match arguments.as_slice() {
            [operand] => match literal(&operand.value)? {
                Simple::Int(value) => value.checked_neg().map(Simple::Int),
                Simple::Float(value) => Some(Simple::Float(-value)),
                Simple::Bool(_) | Simple::Null | Simple::Local(_) => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// A written literal, including an integer literal fitted to f64 (EXPR-5).
pub fn fitted_literal(value: &Expr) -> Option<Simple> {
    if let ExprKind::Widen(inner) = &value.kind
        && value.ty == Type::Scalar(hgl_analyser::Scalar::F64)
    {
        let Simple::Int(value) = literal(inner)? else {
            return None;
        };
        return Some(Simple::Float(value as f64));
    }
    literal(value)
}

/// LEX-8, LEX-11. Other scalar literals, borrowing the decoded text or calendar parts.
pub fn scalar_literal(expr: &Expr) -> Option<&Value> {
    match &expr.kind {
        ExprKind::Literal(value @ (Value::Str(_) | Value::Temporal(_) | Value::Duration(_)))
            if !expr.widened =>
        {
            Some(value)
        }
        _ => None,
    }
}

/// TYPE-7. The place of the member that `expr` names in its enum, that of its type.
pub fn enum_member(expr: &Expr) -> Option<usize> {
    match expr.kind {
        ExprKind::EnumMember { member, .. } if !expr.widened => Some(member),
        _ => None,
    }
}

/// OPS-3. The member index of a core comparison outcome in an operand or trace.
pub fn comparison_member(program: &Program, expr: &Expr) -> Option<usize> {
    let ExprKind::EnumMember {
        module,
        declaration,
        member,
    } = &expr.kind
    else {
        return None;
    };
    (Some(*module) == program.core()
        && program.modules[*module].declarations[*declaration].name == "CmpResult")
        .then_some(*member)
}

impl Operand {
    /// EXPR-2. How many steps of its run come before this ordinary value in the order
    /// written. `None` for any other operand.
    pub fn after(&self) -> Option<usize> {
        match self {
            Operand::Value { value } => Some(value.after),
            Operand::Default { after, .. } => Some(*after),
            _ => None,
        }
    }

    /// ERR-5. The first read of this default that can raise.
    pub fn default_read(&self) -> Option<crate::code::DefaultRead> {
        match self {
            Operand::Default { value, .. } => crate::code::DefaultRead::of(&value.value),
            _ => None,
        }
    }

    /// UNIT-7. Lower a specialized default in its isolated declaration scope.
    pub fn lowered_default(
        &self,
        lowered: &crate::Lowered,
    ) -> Option<(Vec<crate::nodes::Local>, crate::code::Value)> {
        let Operand::Default { value, .. } = self else {
            return None;
        };
        let (body, value) = crate::code::Pending::default().lower_default(
            lowered.program,
            &lowered.instances,
            &lowered.operations,
            &crate::calls::DefaultValue::Declared(value),
            false,
        );
        Some((crate::code::locals(lowered.program, &body), value))
    }
}

impl crate::statement::Ordinary {
    /// FN-3. The value as value code of its own, which reads the ordinary `locals` of
    /// the graph around it. `None` where a part of it wires or returns from that graph.
    pub fn lowered(
        &self,
        lowered: &crate::Lowered,
        locals: &[hgl_analyser::hir::Local],
    ) -> Option<(Vec<crate::nodes::Local>, crate::code::Value)> {
        let mut returns = false;
        self.value.walk_nodes(&mut |node| {
            returns |= matches!(node, Node::Statement(Stmt::Return { .. }));
        });
        if returns || !self.inside.is_empty() {
            return None;
        }
        Some(worked_out(lowered, locals, &self.value))
    }
}
