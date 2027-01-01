//! The text that `convert<str>` gives a value of more than one part (FMT-5, OPS-4):
//! part by part, each by the conversion that its own type selects. Part of lowering: a
//! target asks it where a call names one of core's conversions to text, and writes the
//! text from its own values.
//!
//! ```text
//! list<i64?>            Each: "[", an entry Nullable(Scalar), ", " between two, "]"
//! dict<str, f64>        Each: "{", an entry Pair(Quoted, ": ", Scalar), .., "}", or "{:}"
//! tuple<Side, Point>    Parts: "(", the part 0 Member, ", ", the part 1 Declared, ")"
//! ```
//!
//! The characters between the parts are the literals of core's bodies, which the hgraph
//! target writes as they are (FMT-5, EXPR-8, EXPR-9). So they have one definition, in core.
//! A body with another number of them than is known here has no plan.
//!
//! Core writes these conversions in HGL, and a program can declare one of its own for
//! any type. So nothing is concluded from a type alone: the plan follows the calls of
//! the bodies that the analyser selected, down to each part.

use hgl_analyser::hir::{Body, Expr, ExprKind, Value, walk_statements};
use hgl_analyser::{Detail, NamedKind, Scalar, Type};
use hgl_diagnostics::Location;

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
    Nullable(Box<Text>, String),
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
    /// What is written where it has no entry.
    pub empty: String,
    /// What stands before the first entry.
    pub open: String,
    /// What is written of each.
    pub entry: Entry,
    /// What stands between two.
    pub between: String,
    /// What stands at the end of one alone.
    pub one: String,
    /// What stands at the end of more.
    pub more: String,
}

/// What is written of one entry of a collection.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    /// An element or a member.
    Member(Box<Text>),
    /// A key, what follows it, and its value.
    Pair(Box<Text>, String, Box<Text>),
}

/// A piece of the text of a tuple.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    /// These characters.
    Literal(String),
    /// The position with this number.
    Position(usize, Box<Text>),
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
/// The ones that put the parts of a set and those of a dictionary together.
const SET: &str = "collection_text_set_parts";
const DICT: &str = "collection_text_dict_parts";

/// The texts that a body of core's writes itself.
#[derive(Default)]
struct Spelling {
    /// Those that it joins to others, in the order written.
    texts: Vec<String>,
    /// What its `join` puts between two parts.
    between: Option<String>,
}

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
                    let text = list(self.spelling(body), entry);
                    return text.ok_or_else(unplanned);
                }
                Type::Set(member) => {
                    let entry = Entry::Member(Box::new(self.part(body, member)?));
                    let text = self.helper(body, SET).and_then(|by| set(by, entry));
                    return text.ok_or_else(unplanned);
                }
                Type::Dict { key, value } => {
                    let (key, value) = (self.part(body, key)?, self.part(body, value)?);
                    let text = self.helper(body, DICT).and_then(|by| {
                        let [between] = <[String; 1]>::try_from(self.spelling(body).texts).ok()?;
                        dict(by, Entry::Pair(Box::new(key), between, Box::new(value)))
                    });
                    return text.ok_or_else(unplanned);
                }
                Type::Tuple(positions) => {
                    let parts = positions.iter().map(|ty| self.part(body, ty));
                    let parts = parts.collect::<Result<_, _>>()?;
                    return tuple(self.spelling(body), parts).ok_or_else(unplanned);
                }
                Type::Nullable(payload) => {
                    let inner = find(body, |expr| {
                        self.core_name(expr) == Some("convert") && given(expr) == Some(&**payload)
                    });
                    let inner = inner.ok_or_else(unplanned)?;
                    let text = self.conversion(&inner, payload)?;
                    let none = self.null(body).ok_or_else(unplanned)?;
                    return Ok(Text::Nullable(Box::new(text), none));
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

    /// The texts that `body` writes itself.
    fn spelling(&self, body: &Body) -> Spelling {
        let mut found = Spelling::default();
        let mut separators = Vec::new();
        walk_statements(&body.statements, &mut |expr| {
            if self.core_name(expr) == Some("join")
                && let ExprKind::Call { arguments, .. } = &expr.kind
            {
                let given = arguments.iter().filter_map(|of| literal(&of.value));
                separators.extend(given.map(|(text, at)| (text.clone(), at)));
            }
            // A call is visited before its arguments.
            if let Some((text, at)) = literal(expr)
                && !separators.iter().any(|(_, separator)| *separator == at)
            {
                found.texts.push(text.clone());
            }
        });
        found.between = separators.into_iter().next().map(|(text, _)| text);
        found
    }

    /// The texts of the function `name` of core that `body` gives its parts to.
    fn helper(&self, body: &Body, name: &str) -> Option<Spelling> {
        let call = find(body, |expr| self.core_name(expr) == Some(name))?;
        let ExprKind::Call { callee, .. } = &call.kind else {
            return None;
        };
        let body = self.body(callee.declaration()?, self.instance(&call)?)?;
        Some(self.spelling(body))
    }

    /// FMT-5. What `body`, which writes a nullable, writes where that has no value.
    fn null(&self, body: &Body) -> Option<String> {
        let [none] = <[String; 1]>::try_from(self.spelling(body).texts).ok()?;
        Some(none)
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
                let none = self.null(body).ok_or_else(unplanned)?;
                Ok(Text::Nullable(Box::new(self.shown(&next, payload)?), none))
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

/// `"[" + join(parts) + "]"`
fn list(by: Spelling, entry: Entry) -> Option<Text> {
    let [open, end] = <[String; 2]>::try_from(by.texts).ok()?;
    Some(Text::Each(Box::new(Each {
        empty: format!("{open}{end}"),
        open,
        entry,
        between: by.between?,
        one: end.clone(),
        more: end,
    })))
}

/// EXPR-9. `"{" + join(parts)`, and then `"}"` of more than one and `",}"` of any other.
fn set(by: Spelling, entry: Entry) -> Option<Text> {
    let [open, more, one] = <[String; 3]>::try_from(by.texts).ok()?;
    Some(Text::Each(Box::new(Each {
        empty: format!("{open}{one}"),
        open,
        entry,
        between: by.between?,
        one,
        more,
    })))
}

/// EXPR-9. `"{" + join(parts) + "}"`, and `"{:}"` of none.
fn dict(by: Spelling, entry: Entry) -> Option<Text> {
    let [open, end, empty] = <[String; 3]>::try_from(by.texts).ok()?;
    Some(Text::Each(Box::new(Each {
        empty,
        open,
        entry,
        between: by.between?,
        one: end.clone(),
        more: end,
    })))
}

/// EXPR-8. A tuple of `positions`: one text for none, and else what stands around them.
/// One alone is written with no `join`, and keeps its comma.
fn tuple(by: Spelling, positions: Vec<Text>) -> Option<Text> {
    if positions.is_empty() {
        let [all] = <[String; 1]>::try_from(by.texts).ok()?;
        return Some(Text::Parts(vec![Part::Literal(all)]));
    }
    let [open, end] = <[String; 2]>::try_from(by.texts).ok()?;
    let between = if positions.len() > 1 {
        by.between?
    } else {
        String::new()
    };
    let mut parts = vec![Part::Literal(open)];
    for (nth, position) in positions.into_iter().enumerate() {
        if nth > 0 {
            parts.push(Part::Literal(between.clone()));
        }
        parts.push(Part::Position(nth, Box::new(position)));
    }
    parts.push(Part::Literal(end));
    Some(Text::Parts(parts))
}

/// The text that `expr` is a literal of, and where it is written.
fn literal(expr: &Expr) -> Option<(&String, Location)> {
    match expr.kind.placed_literal() {
        Some(Value::Str(text)) => Some((text, expr.at)),
        _ => None,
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
