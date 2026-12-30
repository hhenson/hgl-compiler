//! Writes the struct connections of a graph (TYPE-5, TIME-9a, EXPR-34). Part
//! of the hgl-rust transpiler.
//!
//! ```text
//! Wired::{Made, Child, View, Struct, ..}, Choice --[Writer]--> hgl_engine::StructWire
//! ```
//!
//! A connection of a struct is a `StructWire`: the leaf struct it carries and
//! a wire for each field. It is made and taken apart while the graph is
//! built, so a parameter of an abstract parent keeps the leaf's fields, and a
//! cast or a presence check is a Rust condition there. It makes no node.
//!
//! A struct is carried where each field is an `i64`, `f64`, `bool`, `str` or
//! such a struct. Nodes and value functions take none yet.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use hgl_analyser::{Detail, NamedKind, Program, Type};
use hgl_diagnostics::Location;
use hgl_lower::choice::Choice;
use hgl_lower::runs::{Replayed, Trace};
use hgl_lower::selection::{Form, Key};
use hgl_lower::simple::{self, Leaf, Leaves, Simple};
use hgl_lower::types::{ancestors, field_of, fields_of};
use hgl_lower::wire::condition::{Carried, Condition};
use hgl_lower::wire::shape::abstract_type;
use hgl_lower::wire::{Operand, Parts, Position, ReadKind, Selector, StructOp, Wired};

use super::test_body::TraceUse;
use super::{Writer, indent, keyword, scalar_type};
use crate::names;
use crate::program::place;

/// The Rust type of a struct's connection.
pub(super) const WIRE: &str = "::hgl_engine::StructWire";

/// The struct of a connection of `ty`, a struct or the nullable of one.
/// The null of the second is known as the graph is built: only a cast, an
/// ordinary `null` or a missing `else` makes one here (TIME-9a.1).
pub(super) fn struct_of(ty: &Type) -> Option<&Type> {
    let ty = match ty {
        Type::Nullable(inner) => inner,
        ty => ty,
    };
    let kind = NamedKind::Struct;
    matches!(ty, Type::Named { kind: named, .. } if *named == kind).then_some(ty)
}

/// Why a connection of the struct at `declaration` is not written, if it is
/// not: its generic parameters, or the first field of another type.
pub(crate) fn uncarried(program: &Program, declaration: (usize, usize)) -> Option<String> {
    first_uncarried(program, declaration, &mut HashSet::new())
}

/// [`uncarried`] of a struct that is not among those `seen`, each asked once.
fn first_uncarried(
    program: &Program,
    declaration: (usize, usize),
    seen: &mut HashSet<(usize, usize)>,
) -> Option<String> {
    if !seen.insert(declaration) {
        return None;
    }
    let (module, index) = declaration;
    let name = &program.modules[module].declarations[index].name;
    let Detail::Struct(read) = &program.modules[module].details[index] else {
        return Some(format!("the struct `{name}`"));
    };
    if !read.generics.is_empty() {
        return Some(format!("the generic struct `{name}`"));
    }
    read.members.iter().find_map(|member| match &member.ty {
        Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } => first_uncarried(program, (*module, *declaration), seen),
        ty if scalar_type(ty).is_some() => None,
        ty => Some(format!(
            "the field `{}: {ty}` of the struct `{name}`",
            member.name
        )),
    })
}

impl Writer<'_> {
    /// Declines, at `at`, a struct whose connection is not written.
    pub(super) fn carries(&mut self, ty: &Type, at: Location) {
        let Type::Named {
            module,
            declaration,
            ..
        } = ty
        else {
            return self.decline(at, format!("the type `{ty}`"));
        };
        if let Some(what) = uncarried(self.lowered.program, (*module, *declaration)) {
            self.decline(at, what);
        }
    }

    /// The engine's description of the struct `ty` (TYPE-3), a constant.
    fn struct_type(&mut self, ty: &Type, at: Location) -> String {
        self.carries(ty, at);
        let program = self.lowered.program;
        let Type::Named {
            module,
            declaration,
            ..
        } = ty
        else {
            return String::new();
        };
        let above = ancestors(program, (*module, *declaration));
        let parents: Vec<_> = above
            .iter()
            .map(|parent| identity(program, parent))
            .collect();
        format!(
            "&::hgl_engine::StructType {{ name: {:?}, open: {}, parents: &{parents:?} }}",
            identity(program, ty),
            abstract_type(program, ty),
        )
    }

    /// The Rust of a step that makes, selects or asks a struct's connection, or
    /// that offers an ordinary scalar. `Err` names any other form.
    pub(super) fn structural(
        &mut self,
        wired: &Wired,
        at: Location,
    ) -> Result<String, &'static str> {
        const TAKEN: &str = "a connection taken as another type";
        let operand = match wired {
            Wired::Struct {
                of, ty, operation, ..
            } => match operation {
                StructOp::LiftedTest => return Err("a struct test of each value of a connection"),
                StructOp::LiftedCast => return Err("a struct cast of each value of a connection"),
                StructOp::Proved => of,
                StructOp::Cast => {
                    let Ok(of) = of else {
                        return Ok(self.taken(of, at));
                    };
                    let of = self.operand(of, at);
                    return Ok(self.cast(&of, ty, at));
                }
                // A choice prints its whole condition ([`Condition`]).
                StructOp::Test | StructOp::Presence(_) => {
                    return Err("a question of a struct outside an `if`'s condition");
                }
            },
            // TYPE-14: the same connection. ERR-12: a guard proved it present.
            Wired::View { of, ty, .. } if struct_of(ty).is_some() => of,
            Wired::View { .. } => return Err(TAKEN),
            // TIME-9: no guard need have proved it, and a child of a null is
            // invalid.
            Wired::Read { of, reads, .. } => match reads.as_slice() {
                [read] if read.kind == ReadKind::Present => match struct_of(&read.input) {
                    Some(ty) => {
                        let of = self.taken(of, at);
                        let silent = self.silent_struct(ty, at);
                        return Ok(format!("{of}.or_silent(|| {silent})"));
                    }
                    None => return Err("a read of a connection"),
                },
                _ => return Err("a read of a connection"),
            },
            Wired::Child { parent, of, by, .. } => match &**by {
                Selector::Member {
                    save_parent: false,
                    index,
                    ty,
                } if struct_of(parent) == Some(parent) => {
                    let of = self.taken(of, at);
                    let name = self.member(parent, *index);
                    return Ok(match struct_of(ty) {
                        Some(_) => format!("{of}.struct_field({name:?})"),
                        None => format!("{of}.field::<{}>({name:?})", self.scalar(ty, at)),
                    });
                }
                _ => return Err("a part of a connection"),
            },
            Wired::Made { ty, parts, .. } if struct_of(ty).is_some() => {
                return self.made(ty, parts, at);
            }
            Wired::Made { .. } => return Err("a connection made of parts"),
            Wired::Silent { ty, .. } => return Ok(self.silent(ty, at)),
            Wired::Constant { value, ty, .. } => return self.constant(value, ty, at),
            _ => return Err("this connection"),
        };
        Ok(self.taken(operand, at))
    }

    /// An operand, or nothing where lowering refused it.
    fn taken(
        &mut self,
        operand: &Result<Operand, hgl_lower::wire::Unwritten>,
        at: Location,
    ) -> String {
        match operand {
            Ok(operand) => self.operand(operand, at),
            Err(unwritten) => {
                self.refuse(unwritten);
                String::new()
            }
        }
    }

    /// The name of the field at `index` of the struct `ty`.
    fn member(&self, ty: &Type, index: usize) -> String {
        let field = field_of(self.lowered.program, ty, index);
        field.expect("the analyser found the field").name.clone()
    }

    /// EXPR-34.9: `of as ty`, which fails the build where the answer is open.
    fn cast(&mut self, of: &str, ty: &Type, at: Location) -> String {
        let target = self.struct_type(ty, at);
        self.piece.engine.insert("Place");
        let at = place(self.lowered, self.module, at);
        format!("{of}.cast(wiring, {target}, {at})")
    }

    /// TYPE-5, GEN-21c: a struct put together, or one with a field replaced.
    fn made(&mut self, ty: &Type, parts: &Parts, at: Location) -> Result<String, &'static str> {
        match parts {
            Parts::Members(members) => {
                let struct_type = self.struct_type(ty, at);
                let mut fields = String::new();
                for member in members {
                    let from = self.taken(&member.from, at);
                    let name = self.member(ty, member.index);
                    let _ = write!(fields, "({name:?}, {from}.into()), ");
                }
                Ok(format!("{WIRE}::new({struct_type}, [{fields}])"))
            }
            Parts::Replaced { place, part } => {
                let place = match place {
                    Ok(place) => place,
                    Err(unwritten) => {
                        self.refuse(unwritten);
                        return Ok(String::new());
                    }
                };
                let mut path = Vec::new();
                let mut parent = ty;
                let mut levels = place.path.iter().map(|(_, ty)| ty);
                for position in place.positions() {
                    let Position::Member(index) = position else {
                        return Err("a write at an index or a key of a connection");
                    };
                    if struct_of(parent) != Some(parent) {
                        return Err("a write of a part of a connection");
                    }
                    path.push(self.member(parent, *index));
                    if let Some(next) = levels.next() {
                        parent = next;
                    }
                }
                let root = self.operand(&place.root, at);
                let part = self.taken(part, at);
                Ok(format!("{root}.with(&{path:?}, {part})"))
            }
            _ => Err("a compound write of a part of a connection"),
        }
    }

    /// CTRL-13, UNIT-8: a connection that never ticks. That of a struct is a
    /// null, which offers no struct (TIME-9a.1).
    pub(super) fn silent(&mut self, ty: &Type, at: Location) -> String {
        if let Some(held) = struct_of(ty) {
            self.carries(held, at);
            return format!("{WIRE}::default()");
        }
        format!("wiring.replay::<{}>(vec![])", self.scalar(ty, at))
    }

    /// FN-3: an ordinary value as a connection publishes once, at the start.
    fn constant(
        &mut self,
        value: &Operand,
        ty: &Type,
        at: Location,
    ) -> Result<String, &'static str> {
        const ORDINARY: &str = "an ordinary value as a connection";
        let literal = match value {
            Operand::Value { value, .. } => hgl_lower::simple::scalar_literal(&value.value),
            Operand::Default { value, .. } => hgl_lower::simple::scalar_literal(&value.value),
            _ => None,
        };
        if let Some(value) = literal.and_then(super::scalar_literal)
            && let Some(ty) = scalar_type(ty)
        {
            return Ok(format!("wiring.replay::<{ty}>(vec![(0, {value})])"));
        }
        let given = value.fitted_literal().or_else(|| value.simple());
        if struct_of(ty).is_some() {
            return match given {
                Some(Simple::Null) => Ok(self.silent(ty, at)),
                _ => Err(ORDINARY),
            };
        }
        match (scalar_type(ty), given) {
            (Some(ty), Some(given)) if given != Simple::Null => {
                let value = self.value(Some(given), at);
                Ok(format!("wiring.replay::<{ty}>(vec![(0, {value})])"))
            }
            _ => Err(ORDINARY),
        }
    }

    /// CTRL-1, CTRL-15, EXPR-34: an `if` over an ordinary value composes one
    /// arm as the graph is built. `ends` as for the statements around it.
    pub(super) fn choice(&mut self, choice: &Choice, depth: usize, ends: bool) -> String {
        let condition = match choice.form {
            Form::If => choice.on.condition(),
            _ => None,
        };
        let Some(condition) = condition else {
            self.decline(choice.at, format!("{} in a graph", keyword(choice.form)));
            return String::new();
        };
        let tab = indent(depth);
        let mut arms = [String::new(), String::new()];
        // Rust takes the arms' values as the function's only where both have one.
        let ends = ends && choice.arms.len() == 2;
        for arm in &choice.arms {
            let Key::Condition(holds) = arm.key else {
                unreachable!("an `if` has an arm for true and one for false");
            };
            let mut body = self.statements(&arm.body, depth + 1, ends);
            if let Some(gives) = &arm.gives {
                let given = self.operand(gives, choice.at);
                let _ = writeln!(body, "{tab}    {given}");
            }
            arms[usize::from(!holds)] = body;
        }
        let condition = match &condition {
            Condition::And(both) => self.both(both, "&&"),
            Condition::Or(both) => self.both(both, "||"),
            condition => self.condition(condition),
        };
        let [then, other] = arms;
        let mut text = format!("if {condition} {{\n{then}{tab}}}");
        if !other.is_empty() {
            let _ = write!(text, " else {{\n{other}{tab}}}");
        }
        match choice.gives.as_ref().and_then(|output| match output {
            hgl_lower::selection::Output::Value { name, .. } => Some(name.0),
            _ => None,
        }) {
            Some(name) => format!("{tab}let {} = {text};\n", names::temporary(name)),
            None => format!("{tab}{text}\n"),
        }
    }

    /// EXPR-6, EXPR-34: a condition decided once as the graph is built.
    fn condition(&mut self, condition: &Condition<'_>) -> String {
        match condition {
            Condition::Value(Simple::Bool(value)) => value.to_string(),
            Condition::Value(Simple::Local(local)) => self.locals[*local].clone(),
            Condition::Value(_) => unreachable!("a condition is a `bool`"),
            Condition::Present(of) => format!("{}.present()", self.carried(of)),
            Condition::Is { of, ty, at } => {
                let of = self.carried(of);
                let target = self.struct_type(ty, *at);
                self.piece.engine.insert("Place");
                let at = place(self.lowered, self.module, *at);
                format!("{of}.holds(wiring, {target}, {at})")
            }
            Condition::Not(of) => format!("!{}", self.condition(of)),
            Condition::And(both) => format!("({})", self.both(both, "&&")),
            Condition::Or(both) => format!("({})", self.both(both, "||")),
        }
    }

    /// Two conditions joined, with no parentheses: Rust warns of those around the
    /// whole condition of an `if`.
    fn both(&mut self, both: &[Condition<'_>; 2], operator: &str) -> String {
        let [left, right] = both.each_ref().map(|side| self.condition(side));
        format!("{left} {operator} {right}")
    }

    fn carried(&mut self, of: &Carried<'_>) -> String {
        match of {
            Carried::Local(local) => self.locals[*local].clone(),
            Carried::Cast { of, ty, at } => {
                let of = match &**of {
                    Carried::Local(local) => format!("{}.clone()", self.locals[*local]),
                    of => self.carried(of),
                };
                self.cast(&of, ty, *at)
            }
        }
    }

    /// CEVAL-1, TIME-9a.1: the trace of a struct is one of each field that its
    /// declared type has. A cell gives each field that it names, at one time.
    pub(super) fn struct_replay(&mut self, replayed: &Replayed, start: i64) -> String {
        let (ty, at) = (&replayed.ty, replayed.at);
        if matches!(ty, Type::Nullable(_)) {
            self.decline(at, format!("the type `{ty}`"));
            return String::new();
        }
        let Trace::Cells(cells) = &replayed.trace else {
            self.decline(at, "a trace that is not written out");
            return String::new();
        };
        let mut published = Vec::new();
        for (index, cell) in (0..).zip(cells) {
            let Some(value) = &cell.value else {
                continue;
            };
            let Some(time) = self.cell_time(cell, index, start, TraceUse::Replay) else {
                continue;
            };
            match simple::struct_leaves(self.lowered.program, ty, value) {
                Some(leaves) => published.push((time, leaves)),
                None => self.decline(value.at, "a cell of a trace that is no literal"),
            }
        }
        self.replayed(ty, at, &mut Vec::new(), &published)
    }

    /// TIME-9: a struct `ty` whose fields never tick. A struct that it holds more
    /// than once, at any depth, is made once, and each place has a copy.
    fn silent_struct(&mut self, ty: &Type, at: Location) -> String {
        let mut made = String::new();
        let silent = self.silent_parts(ty, at, &mut HashMap::new(), &mut made);
        if made.is_empty() {
            silent
        } else {
            format!("{{ {made}{silent} }}")
        }
    }

    /// The struct of [`silent_struct`](Self::silent_struct). `made` binds those
    /// that it holds, and `names` has the number in the name of each.
    fn silent_parts(
        &mut self,
        ty: &Type,
        at: Location,
        names: &mut HashMap<(usize, usize), usize>,
        made: &mut String,
    ) -> String {
        let struct_type = self.struct_type(ty, at);
        if self.piece.reach.broken.is_some() {
            return String::new();
        }
        let mut fields = String::new();
        for (field, ty) in fields_of(self.lowered.program, ty).unwrap_or_default() {
            let from = if let Type::Named {
                module,
                declaration,
                kind: NamedKind::Struct,
                ..
            } = &ty
            {
                let held = (*module, *declaration);
                let name = if let Some(name) = names.get(&held) {
                    *name
                } else {
                    let silent = self.silent_parts(&ty, at, names, made);
                    let name = names.len();
                    let _ = write!(made, "let silent{name} = {silent}; ");
                    names.insert(held, name);
                    name
                };
                format!("silent{name}.clone()")
            } else {
                self.silent(&ty, at)
            };
            let _ = write!(fields, "({:?}, {from}.into()), ", field.name);
        }
        format!("{WIRE}::new({struct_type}, [{fields}])")
    }

    /// The replay of the struct `ty`, to which `path` leads in the trace's.
    fn replayed(
        &mut self,
        ty: &Type,
        at: Location,
        path: &mut Vec<String>,
        published: &[(i64, Leaves<'_>)],
    ) -> String {
        let mut leaves = published.iter().flat_map(|(_, leaves)| leaves);
        if !leaves.any(|(of, _)| of.starts_with(path)) {
            return self.silent_struct(ty, at);
        }
        let struct_type = self.struct_type(ty, at);
        if self.piece.reach.broken.is_some() {
            return String::new();
        }
        let mut fields = String::new();
        for (field, ty) in fields_of(self.lowered.program, ty).unwrap_or_default() {
            path.push(field.name.clone());
            let from = if struct_of(&ty).is_some() {
                self.replayed(&ty, at, path, published)
            } else {
                let mut cells = Vec::new();
                for (time, leaves) in published {
                    if let Some((_, leaf)) = leaves.iter().find(|(of, _)| of == path) {
                        let value = match leaf {
                            Leaf::Simple(value) => self.value(Some(*value), at),
                            Leaf::Text(text) => format!("{text:?}.into()"),
                        };
                        cells.push(format!("({time}, {value})"));
                    }
                }
                let leaf = self.scalar(&ty, at);
                format!("wiring.replay::<{leaf}>(vec![{}])", cells.join(", "))
            };
            path.pop();
            let _ = write!(fields, "({:?}, {from}.into()), ", field.name);
        }
        format!("{WIRE}::new({struct_type}, [{fields}])")
    }
}

/// What names a struct among those of a program: its module's path and its
/// name, and the arguments of a generic parent.
fn identity(program: &Program, ty: &Type) -> String {
    match ty {
        Type::Named {
            module,
            declaration,
            arguments,
            ..
        } => {
            let unit = &program.modules[*module];
            let name = format!("{}.{}", unit.path, unit.declarations[*declaration].name);
            match arguments.as_slice() {
                [] => name,
                _ => format!("{name} {}", ty.identity().unwrap_or_default()),
            }
        }
        ty => ty.to_string(),
    }
}
