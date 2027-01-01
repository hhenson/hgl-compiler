//! The text that `convert<str>` gives a value of more than one part (FMT-5, OPS-4):
//! part by part, each by the conversion that its own type selects. Part of lowering: a
//! target asks it where a call names one of core's conversions to text, and writes the
//! text from its own values.
//!
//! ```text
//! list<i64?>            Each: "[", an entry Nullable(Scalar), ", " between two, "]"
//! dict<str, f64>        Each: "{", an entry Pair(Quoted, ": ", Scalar), .., "}" or ":}"
//! tuple<Side, Point>    Parts: "(", the part 0 Member, ", ", the part 1 Declared, ")"
//! ```
//!
//! Every character that stands between the parts is here (FMT-5, EXPR-8, EXPR-9), as
//! core's own bodies have it, so that a target spells nothing.
//!
//! Core writes these conversions in HGL, and a program can declare one of its own for
//! any type. So nothing is concluded from a type alone: the plan follows the calls of
//! the bodies that the analyser selected, down to each part.

use hgl_analyser::hir::{Body, Expr, ExprKind, walk_statements};
use hgl_analyser::{Detail, NamedKind, Scalar, Type};

use crate::Lowered;
use crate::code::{Call, Instance};

/// How a value is written.
#[derive(Debug, Clone, PartialEq)]
pub enum Text {
    /// As FMT-5 writes a scalar with no specifier.
    Scalar(Scalar),
    /// A `str` that is a part: its literal, in quotes.
    Quoted,
    /// A member of the enum of this type, by its name. The names are in the order of
    /// the declaration (TYPE-7).
    Member(Type, Vec<String>),
    /// The text of the payload, or this one where there is none.
    Nullable(Box<Text>, &'static str),
    /// The entries of a list, a set or a dictionary, in the order that a loop visits.
    Each(Box<Each>),
    /// A tuple: its positions and what stands around them.
    Parts(Vec<Part>),
    /// What a function gives, one that a program declares say.
    Declared(Box<Declared>),
}

/// What is written of a collection.
#[derive(Debug, Clone, PartialEq)]
pub struct Each {
    /// What stands before the first entry.
    pub open: &'static str,
    /// What is written of each.
    pub entry: Entry,
    /// What stands between two.
    pub between: &'static str,
    /// What stands at the end of none, of one and of more.
    pub ends: [&'static str; 3],
}

/// What is written of one entry of a collection.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    /// An element or a member.
    Member(Box<Text>),
    /// A key, what follows it, and its value.
    Pair(Box<Text>, &'static str, Box<Text>),
}

/// A piece of the text of a tuple.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    /// These characters.
    Literal(&'static str),
    /// The position with this number.
    Position(usize, Box<Text>),
}

/// FMT-5. The text of a nullable with no value.
const NULL: &str = "null";
/// What stands between two parts.
const BETWEEN: &str = ", ";

impl Each {
    /// The text of a collection with a comma between two entries.
    fn text(open: &'static str, entry: Entry, ends: [&'static str; 3]) -> Text {
        Text::Each(Box::new(Self {
            open,
            entry,
            between: BETWEEN,
            ends,
        }))
    }
}

/// EXPR-8. A tuple of `positions`. One alone keeps its comma.
fn tuple(positions: Vec<Text>) -> Text {
    let end = if positions.len() == 1 { ",)" } else { ")" };
    let mut parts = vec![Part::Literal("(")];
    for (nth, position) in positions.into_iter().enumerate() {
        if nth > 0 {
            parts.push(Part::Literal(BETWEEN));
        }
        parts.push(Part::Position(nth, Box::new(position)));
    }
    parts.push(Part::Literal(end));
    Text::Parts(parts)
}

/// The function that gives the text of a value.
#[derive(Debug, Clone, PartialEq)]
pub struct Declared {
    /// The type of the value.
    pub ty: Type,
    /// Its module and its position there.
    pub declaration: (usize, usize),
    /// Its instance, as [`Instances::at`](crate::instances::Instances::at) takes it,
    /// where it is written by instance.
    pub instance: Option<usize>,
}

/// A plan, or the type of the first part that has none.
type Planned = Result<Text, Box<Type>>;

/// The function of core that each part of a collection's text comes from.
const MEMBER: &str = "collection_text_member";
/// The one of them that writes a nullable part.
const NULLABLE: &str = "collection_text_nullable";
/// What the names of all of them begin with.
const PARTS: &str = "collection_text_";

/// How `call`, a conversion to text of a value of `ty`, writes it.
pub fn of_call(lowered: &Lowered, call: &Call, ty: &Type) -> Planned {
    let unplanned = || Box::new(ty.clone());
    let declaration = call.declaration.ok_or_else(unplanned)?;
    let instance = match call.instance {
        Instance::Single => None,
        Instance::Made(position) => Some(position),
        Instance::Missing(_) => return Err(unplanned()),
    };
    Reader { lowered }.converted(declaration, instance, ty)
}

/// Follows the conversions of one value.
struct Reader<'a> {
    lowered: &'a Lowered<'a>,
}

impl<'a> Reader<'a> {
    /// A value of `ty` by the conversion `declaration`.
    fn converted(
        &self,
        declaration: (usize, usize),
        instance: Option<usize>,
        ty: &Type,
    ) -> Planned {
        let (module, index) = declaration;
        if self.lowered.operations.get(module, index).is_some() {
            return self.native(ty);
        }
        let unplanned = || Box::new(ty.clone());
        if self.lowered.program.core() == Some(module) {
            let body = self.body(declaration, instance).ok_or_else(unplanned)?;
            match ty {
                Type::List { element, .. } => {
                    let entry = Entry::Member(Box::new(self.part(body, element)?));
                    return Ok(Each::text("[", entry, ["]"; 3]));
                }
                // EXPR-9. The comma tells `{1,}` and `{,}` from a block, and the colon
                // `{:}` from a set.
                Type::Set(member) => {
                    let entry = Entry::Member(Box::new(self.part(body, member)?));
                    return Ok(Each::text("{", entry, [",}", ",}", "}"]));
                }
                Type::Dict { key, value } => {
                    let (key, value) = (self.part(body, key)?, self.part(body, value)?);
                    let entry = Entry::Pair(Box::new(key), ": ", Box::new(value));
                    return Ok(Each::text("{", entry, [":}", "}", "}"]));
                }
                Type::Tuple(positions) => {
                    let parts = positions.iter().map(|ty| self.part(body, ty));
                    return Ok(tuple(parts.collect::<Result<_, _>>()?));
                }
                Type::Nullable(payload) => {
                    let inner = find(body, |expr| {
                        self.core_name(expr) == Some("convert") && given(expr) == Some(&**payload)
                    });
                    let inner = inner.ok_or_else(unplanned)?;
                    let text = self.conversion(&inner, payload)?;
                    return Ok(Text::Nullable(Box::new(text), NULL));
                }
                _ => {}
            }
        }
        Ok(Text::Declared(Box::new(Declared {
            ty: ty.clone(),
            declaration,
            instance,
        })))
    }

    /// A value of `ty` by core's native conversion.
    fn native(&self, ty: &Type) -> Planned {
        match ty {
            Type::Scalar(scalar @ (Scalar::I64 | Scalar::F64 | Scalar::Bool | Scalar::Tenor)) => {
                Ok(Text::Scalar(*scalar))
            }
            Type::Named {
                module,
                declaration,
                kind: NamedKind::Enum,
                ..
            } if let Detail::Enum(read) =
                &self.lowered.program.modules[*module].details[*declaration] =>
            {
                let names = read.members.iter().map(|member| member.name.clone());
                Ok(Text::Member(ty.clone(), names.collect()))
            }
            _ => Err(Box::new(ty.clone())),
        }
    }

    /// A part of the type `ty` of the value whose text `body` writes.
    fn part(&self, body: &Body, ty: &Type) -> Planned {
        let call = find(body, |expr| {
            self.core_name(expr) == Some(MEMBER) && given(expr) == Some(ty)
        });
        self.shown(&call.ok_or_else(|| Box::new(ty.clone()))?, ty)
    }

    /// A part of the type `ty` by `call`, one of core's functions for a part or the
    /// `format` that one of them ends in.
    fn shown(&self, call: &Expr, ty: &Type) -> Planned {
        let unplanned = || Box::new(ty.clone());
        let ExprKind::Call { callee, text, .. } = &call.kind else {
            return Err(unplanned());
        };
        if let Some(text) = text {
            let conversion = text.conversions.iter().flatten().next();
            return match (text.pattern.as_str(), conversion, ty) {
                ("{:?}", None, Type::Scalar(Scalar::Str)) => Ok(Text::Quoted),
                ("{}", None, Type::Scalar(scalar)) => Ok(Text::Scalar(*scalar)),
                ("{}", Some(conversion), _) => self.conversion(conversion, ty),
                _ => Err(unplanned()),
            };
        }
        let declaration = callee.declaration().ok_or_else(unplanned)?;
        let instance = self.instance(call).ok_or_else(unplanned)?;
        let body = self.body(declaration, instance).ok_or_else(unplanned)?;
        let next = find(body, |expr| {
            matches!(&expr.kind, ExprKind::Call { text: Some(_), .. })
                || self
                    .core_name(expr)
                    .is_some_and(|name| name.starts_with(PARTS))
        });
        let next = next.ok_or_else(unplanned)?;
        match ty {
            Type::Nullable(payload) if self.core_name(call) == Some(NULLABLE) => {
                Ok(Text::Nullable(Box::new(self.shown(&next, payload)?), NULL))
            }
            _ => self.shown(&next, ty),
        }
    }

    /// A value of `ty` by `call`, the conversion that the analyser selected for it.
    fn conversion(&self, call: &Expr, ty: &Type) -> Planned {
        let unplanned = || Box::new(ty.clone());
        let ExprKind::Call { callee, .. } = &call.kind else {
            return Err(unplanned());
        };
        let declaration = callee.declaration().ok_or_else(unplanned)?;
        let instance = self.instance(call).ok_or_else(unplanned)?;
        self.converted(declaration, instance, ty)
    }

    /// The instance that `call` names: `Some(None)` where its declaration is written
    /// once, and `None` where there is none.
    fn instance(&self, call: &Expr) -> Option<Option<usize>> {
        let ExprKind::Call {
            callee, arguments, ..
        } = &call.kind
        else {
            return None;
        };
        let (program, instances) = (self.lowered.program, &self.lowered.instances);
        if !instances.instanced_call(program, callee) {
            return Some(None);
        }
        instances.position(program, callee, arguments).map(Some)
    }

    fn body(&self, (module, index): (usize, usize), instance: Option<usize>) -> Option<&'a Body> {
        match instance {
            Some(position) => Some(&self.lowered.instances.at(position)?.body),
            None => self.lowered.program.modules[module]
                .bodies
                .get(index)?
                .as_ref(),
        }
    }

    /// The name of the declaration of core that `expr` calls, if it is such a call.
    fn core_name(&self, expr: &Expr) -> Option<&'a str> {
        let ExprKind::Call { callee, .. } = &expr.kind else {
            return None;
        };
        let (module, index) = callee.declaration()?;
        let program = self.lowered.program;
        (program.core() == Some(module))
            .then(|| program.modules[module].declarations[index].name.as_str())
    }
}

/// The type of the first argument of the call `expr`.
fn given(expr: &Expr) -> Option<&Type> {
    match &expr.kind {
        ExprKind::Call { arguments, .. } => arguments.first().map(|argument| &argument.value.ty),
        _ => None,
    }
}

/// The first expression of `body` that `wanted` holds of.
fn find(body: &Body, wanted: impl Fn(&Expr) -> bool) -> Option<Expr> {
    let mut found = None;
    walk_statements(&body.statements, &mut |expr| {
        if found.is_none() && wanted(expr) {
            found = Some(expr.clone());
        }
    });
    found
}
