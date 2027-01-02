//! Writes the connections of a graph that have parts (TYPE-5, TIME-9a, EXPR-34):
//! structs, tuples and lists of a fixed length. Part of the hgl-rust transpiler.
//!
//! ```text
//! Wired::{Made, Child, View, Struct, ..}, Choice --[Writer]--> hgl_engine::StructWire
//!                                                         or --> a wire for each part
//! ```
//!
//! A connection of a struct is a `StructWire`: the leaf struct it carries and
//! a wire for each field. It is made and taken apart while the graph is
//! built, so a parameter of an abstract parent keeps the leaf's fields, and a
//! cast or a presence check is a Rust condition there. It makes no node.
//!
//! A struct is carried where each field is a scalar, an enum, the nullable of one, or
//! such a struct, or a tuple or a fixed list of those. A node gets the wires of its
//! fields ([`given_apart`]), and what a node gives is put together from its parts
//! ([`put_together`]). A tuple or a fixed list has no leaf to keep, so it is a Rust value
//! of wires (`composites`), also as a field of a `StructWire`. A struct in one is its
//! wires too, and a `StructWire` again where it is read. A part of an `atomic` is
//! read by a node, at each publication of the whole (TYPE-9).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use hgl_analyser::hir::{Cell, Expr};
use hgl_analyser::{Argument, ConstantValue, Detail, NamedKind, PartEqualities, Program, Type};
use hgl_diagnostics::Location;
use hgl_lower::Lowered;
use hgl_lower::choice::Choice;
use hgl_lower::runs::{Replayed, Trace};
use hgl_lower::selection::{Form, Key};
use hgl_lower::simple::{self, Leaf, Simple, Written};
use hgl_lower::types::{
    applied_ancestors, field_of, fields_of, fixed_list_size, parts_of, recursive_struct,
};
use hgl_lower::wire::condition::{Carried, Condition};
use hgl_lower::wire::shape::abstract_type;
use hgl_lower::wire::{Follow, Operand, Parts, Position, Selector, StructOp, Wired};

use super::constants::own_type;
use super::test_body::{TraceUse, timed};
use super::{Piece, Writer, indent, keyword, scalar_type};
use crate::collections::{Entries, Keyed, PATH as COLLECTIONS, hashed, listed, nested};
use crate::composites::{
    self, Held, PATH, Shape, atomic_type, is_signal, leaf_type, nullable_keyed, nullable_scalar,
    nullable_shape, or_null, together, wire_type,
};
use crate::names::ProgramNames;
use crate::natives;
use crate::nodes::ordinary_type;
use crate::program::place;

/// What is said of a connection made of an ordinary value that is not written out.
const ORDINARY: &str = "an ordinary value as a connection";

/// The edit of a trace that publishes a null in place of a collection.
pub(super) const NULL: &str = "::hgl_engine::collections::NullEdit::Null";

/// What is said of a cell whose value is not written out.
const NO_LITERAL: &str = "a cell of a trace that is no literal";

/// The Rust of each leaf that a cell gives, with the way that leads to it. `None` stands for
/// one that it takes away (TYPE-16i).
type Leaves = Vec<(Vec<String>, Option<String>)>;

/// A composite trace cell with its publication form and the Rust of its time.
struct PartCell {
    time: String,
    at: Location,
    leaves: Leaves,
    delta: bool,
}

/// A node with one input that gives something of each value of it.
pub(super) struct Projection<'a> {
    /// What the name of its Rust type begins with.
    pub(super) name: &'a str,
    /// The Rust type of what the input carries.
    pub(super) from: &'a str,
    /// That of what it gives.
    pub(super) to: &'a str,
    /// The Rust of what it gives of `whole`, a reference to the input's value.
    pub(super) value: &'a str,
    /// The Rust of what it does where the input has no value.
    pub(super) lost: &'a str,
    /// What two equal ones have in common.
    pub(super) key: &'a str,
}

/// The Rust type of a struct's connection.
pub(crate) const WIRE: &str = "::hgl_engine::StructWire";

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

/// TYPE-9, TYPE-11. Whether a window is a part of a connection of `ty`, at any depth. A
/// window by itself is none.
pub(super) fn holds_window(program: &Program, ty: &Type) -> bool {
    fn part(program: &Program, ty: &Type, seen: &mut HashSet<String>) -> bool {
        matches!(ty, Type::RollingWindow { .. }) || within(program, ty, seen)
    }
    fn within(program: &Program, ty: &Type, seen: &mut HashSet<String>) -> bool {
        match ty {
            Type::Nullable(of) => within(program, of, seen),
            Type::List { element: of, .. } | Type::Dict { value: of, .. } => {
                part(program, of, seen)
            }
            Type::Tuple(positions) => positions.iter().any(|ty| part(program, ty, seen)),
            // Each struct is asked once: one can hold itself (TYPE-6).
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => {
                seen.insert(identity(program, ty))
                    && fields_of(program, ty)
                        .is_some_and(|fields| fields.iter().any(|(_, ty)| part(program, ty, seen)))
            }
            _ => false,
        }
    }
    within(program, ty, &mut HashSet::new())
}

/// Why no connection of the struct at `declaration` is written, if none is: its first
/// field of another type. Of a generic one each application is asked where it stands
/// ([`first_uncarried`]), and there is nothing to say of the declaration.
pub(crate) fn uncarried(program: &Program, declaration: (usize, usize)) -> Option<String> {
    let (module, index) = declaration;
    let name = &program.modules[module].declarations[index].name;
    let Detail::Struct(read) = &program.modules[module].details[index] else {
        return Some(format!("the struct `{name}`"));
    };
    if !read.generics.is_empty() {
        return None;
    }
    let endless = hgl_lower::types::holds_itself(program, declaration);
    let fields = read.members.iter().map(|member| (&member.name, &member.ty));
    uncarried_field(program, name, endless, fields, &mut HashSet::new())
}

/// Why a connection of `ty`, a struct with its arguments in place, is not written, if it is
/// not. Each struct is asked once: `seen` has those that were.
fn first_uncarried(program: &Program, ty: &Type, seen: &mut HashSet<String>) -> Option<String> {
    if !seen.insert(identity(program, ty)) {
        return None;
    }
    let Some(fields) = fields_of(program, ty) else {
        return Some(format!("the struct `{ty}`"));
    };
    let fields = fields.iter().map(|(field, ty)| (&field.name, ty));
    let endless = recursive_struct(program, ty);
    uncarried_field(program, &ty.to_string(), endless, fields, seen)
}

/// The first of the `fields` of the struct `name` whose connection is not written.
/// `endless` says that the struct holds itself (TYPE-6).
fn uncarried_field<'f>(
    program: &Program,
    name: &str,
    endless: bool,
    mut fields: impl Iterator<Item = (&'f String, &'f Type)>,
    seen: &mut HashSet<String>,
) -> Option<String> {
    fields.find_map(|(field, ty)| match ty {
        ty if wire_type(program, ty).is_some() => None,
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } if endless => Some(format!("the struct `{name}`, which holds itself")),
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => first_uncarried(program, ty, seen),
        // The wires of a position do not say which struct it is, so none is abstract.
        ty if Shape::of(program, ty).is_some() => None,
        ty => Some(format!("the field `{field}: {ty}` of the struct `{name}`")),
    })
}

/// TYPE-5, TIME-9a: the Rust that takes the connection `name` of the composite
/// `ty` apart, into the wires that a node is given. A struct that is not there is
/// one whose fields never tick.
pub(crate) fn given_apart(
    lowered: &Lowered<'_>,
    names: &ProgramNames,
    module: usize,
    (name, ty, at): (&str, &Type, Location),
) -> Piece {
    let mut writer = Writer::new(lowered, names, module);
    writer.piece.text = writer.wires_of(name.to_owned(), ty, at);
    writer.piece
}

/// TYPE-5: the connection of the composite `ty` whose parts are the wires of
/// `name`, those of a node's output.
pub(crate) fn put_together(
    lowered: &Lowered<'_>,
    names: &ProgramNames,
    module: usize,
    (name, ty, at): (&str, &Type, Location),
) -> Piece {
    let mut writer = Writer::new(lowered, names, module);
    writer.piece.text = writer.joined(name, ty, at);
    writer.piece
}

impl Writer<'_> {
    /// The wires of the fields of `whole`, a `StructWire` of the struct `ty`. Those of a
    /// nullable come after the wire of its null (TYPE-9).
    pub(super) fn apart(&self, whole: &str, ty: &Type) -> String {
        if let Type::Nullable(held) = ty {
            let (null, fields) = (
                format!("{whole}.null_or_silent(wiring)"),
                self.apart(whole, held),
            );
            return format!("{PATH}::Both {{ first: {null}, rest: {fields} }}");
        }
        let fields = fields_of(self.lowered.program, ty).unwrap_or_default();
        let fields: Vec<_> = fields
            .into_iter()
            .map(|(field, ty)| {
                if struct_of(&ty).is_some() {
                    self.apart(&format!("{whole}.struct_field({:?})", field.name), &ty)
                } else {
                    self.field(whole, &field.name, &ty)
                }
            })
            .collect();
        together(fields.into_iter())
    }

    /// The connection of the field `name` of `whole`, of the type `ty`, which is no struct.
    /// That of an absent struct never ticks (TIME-9).
    fn field(&self, whole: &str, name: &str, ty: &Type) -> String {
        if let Some(leaf) = wire_type(self.lowered.program, ty) {
            return format!("{whole}.field_or_silent::<{leaf}>({name:?}, wiring)");
        }
        // `carries` declines a struct with a field of any other type.
        let shape = Shape::of(self.lowered.program, ty);
        let silent = shape.as_ref().map(silent_wires).unwrap_or_default();
        format!("{whole}.parts({name:?}, || {silent})")
    }

    /// The connection `from` of `ty` as the wires of its parts, where it is a struct. Any
    /// other is that already. A struct that is not there has fields that never tick.
    pub(super) fn wires_of(&mut self, from: String, ty: &Type, at: Location) -> String {
        if struct_of(ty).is_none() {
            return from;
        }
        let silent = self.silent_struct(ty, at);
        let fields = self.apart("whole", ty);
        format!("{{ let whole = {from}.or_silent(|| {silent}); {fields} }}")
    }

    /// The position at `place` of a tuple or a list, of the type `ty`, as a connection. Of a
    /// struct there are its wires.
    fn position(&mut self, place: String, ty: &Type, at: Location) -> String {
        if struct_of(ty).is_none() {
            return place;
        }
        let whole = self.joined("whole", ty, at);
        format!("{{ let whole = &{place}; {whole} }}")
    }

    /// The other way: a struct from the wires `parts`. A composite of another
    /// kind is its wires.
    pub(super) fn joined(&mut self, parts: &str, ty: &Type, at: Location) -> String {
        if struct_of(ty).is_none() {
            return parts.to_owned();
        }
        if let Type::Nullable(held) = ty {
            let whole = self.joined(&format!("{parts}.rest"), held, at);
            return format!("{whole}.with_null({parts}.first)");
        }
        let struct_type = self.struct_type(ty, at);
        let mut fields = String::new();
        let declared = fields_of(self.lowered.program, ty).unwrap_or_default();
        for (place, (field, ty)) in declared.into_iter().enumerate() {
            let part = self.joined(&format!("{parts}{}", composites::member(place)), &ty, at);
            let _ = write!(fields, "({:?}, {part}.into()), ", field.name);
        }
        format!("{WIRE}::new({struct_type}, [{fields}])")
    }

    /// Declines, at `at`, a struct whose connection is not written.
    pub(super) fn carries(&mut self, ty: &Type, at: Location) {
        if !matches!(ty, Type::Named { .. }) {
            return self.decline(at, format!("the type `{ty}`"));
        }
        if let Some(what) = first_uncarried(self.lowered.program, ty, &mut HashSet::new()) {
            self.decline(at, what);
        }
    }

    /// The engine's description of the struct `ty` (TYPE-3), a constant.
    fn struct_type(&mut self, ty: &Type, at: Location) -> String {
        self.carries(ty, at);
        let program = self.lowered.program;
        // TYPE-3. Each parent has the arguments that `ty` gives it.
        let parents: Vec<_> = applied_ancestors(program, ty)
            .map(|parent| identity(program, &parent))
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
            // TYPE-9: the connection of a V is one of its `V?`, which never holds a null.
            Wired::View { of, ty, .. } if nullable_keyed(self.lowered.program, ty).is_some() => of,
            // TYPE-14: the publications of a T as those of a `T?`, which are never null.
            Wired::View { of, ty, .. } if nullable_scalar(self.lowered.program, ty).is_some() => {
                return Ok(format!("wiring.nullable({})", self.taken(of, at)));
            }
            // TYPE-12: that it ticks, and no more.
            Wired::View { of, ty, .. } if is_signal(ty) => {
                return Ok(format!("wiring.signal(&{})", self.taken(of, at)));
            }
            Wired::View { .. } => return Err(TAKEN),
            Wired::Unsized { .. } => {
                return Err("a fixed-size list given to an unsized `list<T>` input");
            }
            // TIME-9: no guard need have proved it, and a child of a null is
            // invalid.
            Wired::Child { parent, of, by, .. } if matches!(**by, Selector::Payload { .. }) => {
                let Some(ty) = struct_of(parent) else {
                    return Err("a read of a connection");
                };
                let of = self.taken(of, at);
                let silent = self.silent_struct(ty, at);
                return Ok(format!("{of}.or_silent(|| {silent})"));
            }
            Wired::Child { parent, of, by, .. } => match &**by {
                Selector::Member {
                    save_parent: false,
                    index,
                    ..
                } if struct_of(parent) == Some(parent) => {
                    self.carries(parent, at);
                    let of = self.taken(of, at);
                    let name = self.member(parent, *index);
                    let ty = self.part_type(parent, *index);
                    return Ok(match ty.as_ref().filter(|ty| struct_of(ty).is_none()) {
                        Some(ty) => self.field(&of, &name, ty),
                        None => format!("{of}.struct_field({name:?})"),
                    });
                }
                // TIME-10, IDX-6: whichever entry the key has. A tick of another entry
                // wakes no reader of this one.
                Selector::Followed {
                    by: Follow::Key(_),
                    key,
                    ..
                } if matches!(
                    Keyed::of(self.lowered.program, parent),
                    Some(Keyed::Dict(..))
                ) =>
                {
                    let of = self.taken(of, at);
                    let key = self.taken(key, at);
                    return Ok(format!("wiring.select({of}, {key})"));
                }
                // TYPE-9, TIME-1: a connection for each part of the entry, which ticks
                // as that part does.
                Selector::Followed {
                    by: Follow::Key(_),
                    key,
                    ..
                } if let Some(value) = Entries::held(self.lowered.program, parent) => {
                    let of = self.taken(of, at);
                    let key = self.taken(key, at);
                    let entry = self.joined("entry", value, at);
                    return Ok(format!(
                        "{{ let entry = wiring.select_parts({of}, {key}); {entry} }}"
                    ));
                }
                by => return self.part(parent, of, by, at),
            },
            Wired::Made { ty, parts, .. } if struct_of(ty).is_some() => {
                return self.made(ty, parts, at);
            }
            Wired::Made { ty, parts, .. } if Shape::of(self.lowered.program, ty).is_some() => {
                return self.made_of_wires(ty, parts, at);
            }
            Wired::Made { .. } => return Err("a connection made of parts"),
            Wired::Silent { ty, .. } => return Ok(self.silent(ty, at)),
            // UNIT-8: a null default of a `T?` leaves the connection without a value.
            Wired::Constant {
                value,
                ty,
                silent_null: true,
                ..
            } if is_null(value) => {
                return Ok(self.silent(ty, at));
            }
            Wired::Constant {
                value,
                ty,
                silent_null,
                ..
            } => return self.constant(value, ty, *silent_null, at),
            _ => return Err("this connection"),
        };
        Ok(self.taken(operand, at))
    }

    /// EXPR-7, TYPE-9: a position of a tuple or of a fixed list, or a part of the
    /// whole value that an `atomic` publishes.
    fn part(
        &mut self,
        parent: &Type,
        of: &Result<Operand, hgl_lower::wire::Unwritten>,
        by: &Selector,
        at: Location,
    ) -> Result<String, &'static str> {
        const PART: &str = "a part of a connection";
        if let Type::Atomic(whole) = parent {
            return self.atomic_part(whole, of, by, at);
        }
        let shape = Shape::of(self.lowered.program, parent).ok_or(PART)?;
        // Rust follows references for field access and indexing (EXPR-7).
        let mut base = || match of {
            Ok(operand) if let Some(name) = self.borrowed_name(operand) => name,
            _ => self.taken(of, at),
        };
        match by {
            Selector::Member {
                save_parent: false,
                index,
                ..
            } => {
                if !matches!(shape, Shape::Members(_)) {
                    return Err(PART);
                }
                let place = base() + &composites::member(*index);
                let ty = self.part_type(parent, *index).ok_or(PART)?;
                Ok(self.position(place, &ty, at))
            }
            Selector::At {
                save_parent: false,
                index,
            } => {
                let (Shape::List(_, length), Type::List { element, .. }) = (shape, parent) else {
                    return Err(PART);
                };
                let index = match index.simple() {
                    Some(Simple::Int(index)) => index,
                    // FN-3, CTRL-15: a value of the graph, such as the name of a loop.
                    Some(Simple::Local(local)) => {
                        let of = base();
                        let place = self.part_at(&of, length, local, at);
                        return Ok(self.position(place, element, at));
                    }
                    _ => return Err("a part of a connection at an index that is no literal"),
                };
                let place = format!("{}[{}]", base(), placed(length, index)?);
                Ok(self.position(place, element, at))
            }
            _ => Err(PART),
        }
    }

    /// TYPE-9: a part of the value that the connection `of` publishes, an `atomic` of
    /// `whole`, by a node that gives it at each publication of that. Two reads of one part
    /// are one node (FN-3). A field that has parts itself is an `atomic` again. An element of
    /// a list has the type that the list names (EXPR-7): one with parts is a connection for
    /// each of them, and the whole that is written publishes each (TIME-7).
    fn atomic_part(
        &mut self,
        whole: &Type,
        of: &Result<Operand, hgl_lower::wire::Unwritten>,
        by: &Selector,
        at: Location,
    ) -> Result<String, &'static str> {
        const PART: &str = "a part of an `atomic`";
        let program = self.lowered.program;
        let (from, held) = atomic_type(program, whole).ok_or(PART)?;
        // The way to the part in the value `whole`, that as Rust, its type there, and that of
        // its connection.
        let (way, lies, ty, given) = match (by, whole) {
            (
                Selector::Member {
                    save_parent: false,
                    index,
                    ty: given,
                },
                _,
            ) => {
                let ty = self.part_type(whole, *index).ok_or(PART)?;
                let way = composites::member(*index);
                let lies = format!("whole{way}.clone()");
                (way, lies, ty, given)
            }
            (
                Selector::At {
                    save_parent: false,
                    index,
                },
                Type::List { element, size },
            ) => {
                let Some(Simple::Int(index)) = index.simple() else {
                    return Err("a part of an `atomic` at an index that is no literal");
                };
                let row = if held == Held::Engine { ".0" } else { "" };
                let (way, lies) = if let Some(length) = length(size.as_ref()) {
                    let way = format!("{row}[{}]", placed(length, index)?);
                    let lies = format!("whole{way}.clone()");
                    (way, lies)
                } else {
                    // EXPR-7. Each publication has a length of its own.
                    let fault = format!(
                        "Fault::new(\"value.index_out_of_range\", {})",
                        place_of(self, at)
                    );
                    let lies = format!(
                        "{{ let nth = {PATH}::place_of(whole.len(), {index}).ok_or_else(|| {fault})?; \
                         whole[nth].clone() }}"
                    );
                    (format!("[{index}]"), lies)
                };
                (way, lies, (**element).clone(), &**element)
            }
            _ => return Err(PART),
        };
        // What lies there is in the form of the whole, and a connection of it has its own.
        let ty = program.equality_field_type(&ty);
        let shape = Shape::whole(program, &ty);
        let (to, form) = atomic_type(program, &ty)
            .or_else(|| Some((leaf_type(self.lowered.program, &ty)?, held)))
            .ok_or("this part of an `atomic`")?;
        // One connection, or one for each part.
        let apart = match (given.omission_removed(), &shape) {
            (Type::Atomic(_), _) => None,
            (given, _) if leaf_type(self.lowered.program, given).is_some() => None,
            (_, Some(shape)) => Some(format!("{PATH}::InPlace<{}>", shape.places())),
            _ => return Err("this part of an `atomic`"),
        };
        let value = if form == held || shape.is_none() {
            lies
        } else {
            let plain = crate::nodes::ordinary_type(program, &ty).ok_or(PART)?;
            format!("{PATH}::engine::<{to}, {plain}>({lies})")
        };
        let of = match of {
            Ok(operand) if let Some(name) = self.borrowed_name(operand) => name,
            _ => self.taken(of, at),
        };
        let parts = apart.is_some();
        let (to, value, key) = match apart {
            Some(places) => {
                let value = format!("{PATH}::InPlace::of({value})");
                (places, value, format!("parts{way}"))
            }
            None => (to, value, format!("part{way}")),
        };
        let part = self.projection(
            &of,
            &Projection {
                name: "Part",
                from: &from,
                to: &to,
                value: &value,
                lost: "out.invalidate()",
                key: &key,
            },
            at,
        );
        if !parts {
            return Ok(part);
        }
        let whole = self.joined("parts", &ty, at);
        Ok(format!(
            "{{ let part = {part}; let parts = wiring.parts(part); {whole} }}"
        ))
    }

    /// EXPR-3, EXPR-7: the element of `of`, a list of `length` connections, at the index
    /// that `local` holds as the graph is built. One outside the list fails that.
    fn part_at(&mut self, of: &str, length: usize, local: usize, at: Location) -> String {
        self.piece.engine.insert("Place");
        let (index, at) = (self.locals[local].clone(), place_of(self, at));
        format!(
            "{of}[match {PATH}::place_of({length}, {index}) {{ Some(place) => place, None => {{ \
             wiring.fail(::hgl_engine::Fault::new(\"value.index_out_of_range\", {at})); {} }} }}]",
            self.abort
        )
    }

    /// The node at `at` that publishes what `made` says of each publication of the
    /// connection `of`. Two of one key over one connection are one node (FN-3).
    pub(super) fn projection(&mut self, of: &str, made: &Projection<'_>, at: Location) -> String {
        let Projection {
            name,
            from,
            to,
            value,
            lost,
            key,
        } = made;
        let body = format!(
            "            match whole.value() {{
                Some(whole) => out.write({value}),
                None => {lost},
            }}"
        );
        self.stateless(name, &[("whole", from, of)], (to, &body), key, at)
    }

    /// A node at `at` with no state, which runs `body` at each tick and each loss of its
    /// `inputs` and gives a `to`. Each of these has the name by which the body reads it, the
    /// Rust type of what it carries, and the connection. Two nodes of one `key` over the
    /// same connections are one (FN-3).
    pub(super) fn stateless(
        &mut self,
        name: &str,
        inputs: &[(&str, &str, &str)],
        (to, body): (&str, &str),
        key: &str,
        at: Location,
    ) -> String {
        self.piece.engine.extend(natives::ENGINE);
        let at = place_of(self, at);
        let n = self.node_count;
        self.node_count += 1;
        let said = name.to_lowercase();
        let tuple = |part: &dyn Fn(&(&str, &str, &str)) -> String| {
            let parts: Vec<_> = inputs.iter().map(part).collect();
            format!("({},)", parts.join(", "))
        };
        let names = tuple(&|(name, ..)| (*name).to_owned());
        let types = tuple(&|(_, ty, _)| (*ty).to_owned());
        let views = tuple(&|(_, ty, _)| format!("In<'_, {ty}>"));
        let wires = tuple(&|(.., wire)| (*wire).to_owned());
        let nodes: Vec<_> = inputs
            .iter()
            .map(|(.., wire)| format!("{wire}.node()"))
            .collect();
        let _ = writeln!(
            self.nodes,
            "    stored! {{ struct {name}{n} {{}} }}
    impl Piece for {name}{n} {{
        const DESC: &'static NodeDesc = &NodeDesc {{ name: {said:?}, at: {at} }};
        type Consts = ();
        type In = {types};
        type Out = {to};
        fn init(_: &Self::Consts) -> Result<Self, Fault> {{ Ok(Self {{}}) }}
        fn run(&mut self, _: &Self::Consts, {names}: {views}, out: &mut Out<'_, Self::Out>, _: &mut Cx<'_>) -> Result<(), Fault> {{
{body}
            Ok(())
        }}
    }}"
        );
        format!(
            "wiring.value_call::<{name}{n}, _, _>({key:?}, (), {wires}, [{}], ())",
            nodes.join(", ")
        )
    }

    /// EXPR-8, EXPR-9: a tuple or a fixed list of the connections given. Each is a
    /// name, so where it is written changes nothing.
    fn made_of_wires(
        &mut self,
        ty: &Type,
        parts: &Parts,
        at: Location,
    ) -> Result<String, &'static str> {
        match parts {
            Parts::Members(members) => {
                let mut wires = vec![String::new(); members.len()];
                for member in members {
                    let mut from = self.taken(&member.from, at);
                    if let Some(ty) = self.part_type(ty, member.index) {
                        from = self.wires_of(from, &ty, at);
                    }
                    *wires
                        .get_mut(member.index)
                        .ok_or("a connection made of parts")? = from;
                }
                Ok(together(wires.into_iter()))
            }
            Parts::Entries(entries) => {
                let element = self.part_type(ty, 0).unwrap_or(Type::Unknown);
                let entries = entries.iter().map(|from| {
                    let from = self.taken(from, at);
                    self.wires_of(from, &element, at)
                });
                Ok(format!("[{}]", entries.collect::<Vec<_>>().join(", ")))
            }
            _ => Err("a write of a part of a connection"),
        }
    }

    /// An operand, or nothing where lowering refused it.
    pub(super) fn taken(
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
                    // A list that the graph has by reference is copied (FN-3).
                    let from = if from.starts_with('*') {
                        format!("({from})")
                    } else {
                        from
                    };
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
                    // GEN-21g.5: this target has no null that comes and goes.
                    if matches!(position, Position::Payload) {
                        return Err("a write of a part of a nullable connection");
                    }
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
                let silent = self.silent_struct(ty, at);
                Ok(format!(
                    "{root}.with_or_silent(&{path:?}, {part}, || {silent})"
                ))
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
        match Shape::of(self.lowered.program, ty) {
            Some(shape) => silent_wires(&shape),
            None if listed(self.lowered.program, ty).is_some()
                || nullable_keyed(self.lowered.program, ty).is_some() =>
            {
                format!("wiring.silent::<{}>()", self.port(ty, at))
            }
            None if let Some(keyed) = Keyed::of(self.lowered.program, ty) => {
                format!("wiring.replay_edits::<{}>(vec![])", keyed.endpoint())
            }
            None if let Some(entries) = Entries::of(self.lowered.program, ty) => {
                entries_replay(&entries, "")
            }
            None if let Some(nested) = nested(self.lowered.program, ty) => {
                format!("wiring.silent::<{nested}>()")
            }
            None => format!("wiring.replay::<{}>(vec![])", self.port(ty, at)),
        }
    }

    /// FN-3: an ordinary value as a connection publishes once, at the start.
    fn constant(
        &mut self,
        value: &Operand,
        ty: &Type,
        silent: bool,
        at: Location,
    ) -> Result<String, &'static str> {
        // RED-6: the `zero` of a dictionary is marked as taken for a `V?`, and its
        // connection is one of the `V`.
        if !matches!(ty, Type::Nullable(_))
            && let Some(plain) = value.payload()
        {
            return self.constant(&plain, ty, silent, at);
        }
        let literal = match value {
            Operand::Value { value, .. } => hgl_lower::simple::scalar_literal(&value.value),
            Operand::Default { value, .. } => hgl_lower::simple::scalar_literal(&value.value),
            _ => None,
        };
        if let Operand::Value { value, .. } = value
            && let Some(member) = self.member_literal(&value.value)
            && let Some(ty) = super::single_type(self.lowered.program, ty)
        {
            return Ok(format!("wiring.replay::<{ty}>(vec![(0, {member})])"));
        }
        if let Some(value) = literal.and_then(super::scalar_literal)
            && let Some(ty) = scalar_type(self.lowered.program, ty)
        {
            return Ok(format!("wiring.replay::<{ty}>(vec![(0, {value})])"));
        }
        // TYPE-15: a null that is written out is published.
        if let (Type::Nullable(held), true) = (ty, is_null(value)) {
            if let Some(keyed) = Keyed::of(self.lowered.program, held) {
                let (endpoint, edit) = (keyed.endpoint(), keyed.value("Edit"));
                return Ok(format!(
                    "wiring.replay_nullable::<{endpoint}, {edit}>(vec![(0, {NULL})])"
                ));
            }
            if struct_of(held).is_some() {
                let silent = self.silent(ty, at);
                return Ok(format!(
                    "{{ let null = wiring.replay(vec![(0, true)]); {silent}.with_null(null) }}"
                ));
            }
        }
        // EXPR-9: a set or a dictionary that is written out, also where its nullable is
        // taken (TYPE-14).
        let held = match ty {
            Type::Nullable(held) => held,
            ty => ty,
        };
        if let Operand::Value { value, .. } = value
            && let Some(made) = self.keyed_constant(&value.value, held)
        {
            return Ok(made);
        }
        let given = value.fitted_literal().or_else(|| value.simple());
        // TYPE-14: an ordinary `T` where a connection of a `T?` is taken.
        if let Type::Nullable(payload) = ty
            && nullable_scalar(self.lowered.program, ty).is_some()
            && let Some(scalar) = super::single_type(self.lowered.program, payload)
        {
            if is_null(value) {
                let none = format!("::std::option::Option::<{scalar}>::None");
                return Ok(format!("wiring.replay(vec![(0, {none})])"));
            }
            // A `T?` that is worked out, or a local of one, says itself whether it is null.
            if matches!(own_type(value), Some(Type::Nullable(_)))
                && matches!(given, None | Some(Simple::Local(_)))
                && let Some(made) = self.published(value, ty, silent, at)
            {
                return Ok(made);
            }
            let plain = value.payload();
            let made = self.constant(plain.as_ref().unwrap_or(value), payload, false, at)?;
            return Ok(format!("{{ let value = {made}; wiring.nullable(value) }}"));
        }
        if struct_of(ty).is_some() {
            return match given {
                Some(Simple::Null) => Ok(self.silent(ty, at)),
                _ => self.published(value, ty, silent, at).ok_or(ORDINARY),
            };
        }
        match (scalar_type(self.lowered.program, ty), given) {
            (Some(ty), Some(given)) if given != Simple::Null => {
                let value = self.value(Some(given), at);
                Ok(format!("wiring.replay::<{ty}>(vec![(0, {value})])"))
            }
            _ => self.published(value, ty, silent, at).ok_or(ORDINARY),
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
        let condition = match &condition {
            Condition::And(both) => self.both(both, "&&"),
            Condition::Or(both) => self.both(both, "||"),
            condition => self.condition(condition),
        };
        // TIME-2. What the condition always asks is read whichever arm is composed.
        let read = self.noted(depth);
        let mut arms = [String::new(), String::new()];
        // Rust takes the arms' values as the function's only where both have one.
        let ends = ends && choice.arms.len() == 2;
        for arm in &choice.arms {
            let Key::Condition(holds) = arm.key else {
                unreachable!("an `if` has an arm for true and one for false");
            };
            let mut body = self.statements(&arm.body, depth + 1, ends);
            if let Some(gives) = &arm.gives {
                let given = self.scope_tail(gives, choice.at, choice.gives.as_ref());
                body.push_str(&self.noted(depth + 1));
                let _ = writeln!(body, "{tab}    {given}");
            }
            arms[usize::from(!holds)] = body;
        }
        let [then, other] = arms;
        let mut text = format!("if {condition} {{\n{then}{tab}}}");
        if !other.is_empty() {
            let _ = write!(text, " else {{\n{other}{tab}}}");
        }
        let text = if choice.gives.is_some() {
            self.scope_result(choice.gives.as_ref(), text, depth, ends)
        } else {
            format!("{tab}{text}\n")
        };
        read + &text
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
    ///
    /// EXPR-6, FN-3: the right one may be skipped, and then reads nothing. So what it
    /// reads is told in a block of its own, and what the left one reads is left to the
    /// condition around both.
    fn both(&mut self, both: &[Condition<'_>; 2], operator: &str) -> String {
        let [left, right] = both;
        let left = self.condition(left);
        let always = std::mem::take(&mut self.reads);
        let mut right = self.condition(right);
        let read = self.noted(0).replace('\n', " ");
        if !read.is_empty() {
            right = format!("{{ {read}{right} }}");
        }
        self.reads = always;
        format!("{left} {operator} {right}")
    }

    fn carried(&mut self, of: &Carried<'_>) -> String {
        match of {
            Carried::Local(local) => self.read(*local).to_owned(),
            Carried::Cast { of, ty, at } => {
                let of = match &**of {
                    Carried::Local(local) => format!("{}.clone()", self.read(*local)),
                    of => self.carried(of),
                };
                self.cast(&of, ty, *at)
            }
        }
    }

    /// CEVAL-1, TIME-9a.1: the trace of a composite is one of each part that its
    /// declared type has. A cell gives each part that it names, at one time.
    pub(super) fn parts_replay(&mut self, replayed: &Replayed, start: i64) -> String {
        let (ty, at) = (&replayed.ty, replayed.at);
        if let Type::Nullable(held) = ty {
            return self.nullable_replay(replayed, held, start);
        }
        // TST-7, TYPE-16. Transpose once in time order. A missing path
        // in a delta contributes no event to that wire.
        let mut published = Columns::new();
        for PartCell { time, leaves, .. } in self.replay_cells(replayed, ty, start) {
            for (path, leaf) in leaves {
                published
                    .entry(path)
                    .or_default()
                    .push((time.clone(), leaf));
            }
        }
        self.replayed((ty, at), &mut Vec::new(), &published, false)
    }

    /// TYPE-9, TYPE-16g. The trace of the nullable of the struct `held`. At a null each part
    /// loses its value, so one source gives them all.
    fn nullable_replay(&mut self, replayed: &Replayed, held: &Type, start: i64) -> String {
        let (ty, at) = (&replayed.ty, replayed.at);
        let (Some(shape), Trace::Cells(cells)) =
            (nullable_shape(self.lowered.program, ty), &replayed.trace)
        else {
            self.decline(at, format!("the type `{ty}`"));
            return String::new();
        };
        let places = shape.places();
        let mut changes = Vec::new();
        for (time, cell) in self.cells_or_null(cells, held, start, TraceUse::Replay) {
            let change = if let Some(cell) = cell {
                let leaves = cell.leaves.into_iter().collect();
                let change = self.moved(held, &mut Vec::new(), &leaves);
                format!("{PATH}::present::<{places}>({change})")
            } else {
                format!("{PATH}::null::<{places}>()")
            };
            changes.push((time, change));
        }
        let (whole, cells) = (or_null(&places), timed(&changes));
        let joined = self.joined("parts", ty, at);
        format!("{{ let parts = wiring.replay_parts::<{whole}>(vec![{cells}]); {joined} }}")
    }

    /// TST-5. The cells that a result of the nullable of the struct `held` is held to.
    pub(super) fn expected_or_null(&mut self, cells: &[Cell], held: &Type, start: i64) -> String {
        const NULLABLE: &str = "::hgl_engine::composite::PartsOrNull";
        let mut written = Vec::new();
        for (time, cell) in self.cells_or_null(cells, held, start, TraceUse::Expected) {
            let cell = match cell {
                None => format!("{NULLABLE}::null()"),
                Some(cell) => match self.expected_part(held, cell) {
                    Some(cell) => format!("{NULLABLE}::of({cell})"),
                    None => continue,
                },
            };
            written.push((time, cell));
        }
        timed(&written)
    }

    /// CEVAL-1. Only written traces can supply replay wires.
    fn replay_cells(&mut self, replayed: &Replayed, ty: &Type, start: i64) -> Vec<PartCell> {
        let Trace::Cells(cells) = &replayed.trace else {
            self.decline(replayed.at, "a trace that is not written out");
            return Vec::new();
        };
        self.cells_of(cells, ty, start, TraceUse::Replay)
    }

    /// TST-4, TST-5. Replay needs only the published leaves. An expectation
    /// must also distinguish an empty child update from an omitted child.
    fn trace_leaves(&mut self, ty: &Type, value: &Expr, usage: TraceUse) -> Option<Leaves> {
        let value_at = value.at;
        let leaves = simple::leaves(self.lowered.program, ty, value)?;
        if matches!(usage, TraceUse::Expected)
            && let Some(at) = leaves.empty_child
        {
            self.decline(at, "an empty nested delta in a trace expectation");
            return None;
        }
        // TYPE-16i. A loss inside a part is that of the part where nothing else of it has a
        // value, which the cell alone does not say.
        let inside =
            |(path, leaf): &(Vec<String>, Leaf<'_>)| matches!(leaf, Leaf::Lost) && path.len() > 1;
        if matches!(usage, TraceUse::Expected) && leaves.paths.iter().any(inside) {
            self.decline(
                value_at,
                "a loss inside a part that has parts itself in a trace expectation",
            );
            return None;
        }
        let mut written = Leaves::new();
        for (mut path, leaf) in leaves.paths {
            let text = match leaf {
                Leaf::Lost => {
                    written.push((path, None));
                    continue;
                }
                Leaf::Simple(value) => self.value(Some(value), value_at),
                Leaf::Text(text) => format!("{text:?}.into()"),
                Leaf::Written(value) => self.held_literal(&value),
                Leaf::Nullable(value) => self.nullable_cell(value),
                Leaf::LeftOut => "None".to_owned(),
                Leaf::Computed(given) => {
                    let given = simple::payload(given);
                    self.sized(&given.ty)?;
                    // EXPR-2. It is evaluated once, however many parts it has.
                    let name = self.worked_out(&given, &given.ty)?;
                    if leaf_type(self.lowered.program, &given.ty).is_none() {
                        self.spread(&given.ty, name, &mut path, &mut written)?;
                        continue;
                    }
                    name
                }
            };
            written.push((path, Some(text)));
        }
        Some(written)
    }

    /// Whether the parts of an ordinary value of `ty` are written one by one: it is one wire,
    /// or its [`Shape`] holds it to a size. A struct can hold another twice at each of many
    /// depths, so this is asked before any part is.
    fn sized(&self, ty: &Type) -> Option<()> {
        let sized = leaf_type(self.lowered.program, ty).is_some()
            || Shape::of(self.lowered.program, ty).is_some();
        sized.then_some(())
    }

    /// The engine's form of the ordinary value `name` of the composite `ty`, a fixed list in
    /// a `Row` (TYPE-10).
    fn in_engine_form(&self, ty: &Type, name: &str) -> Option<String> {
        self.sized(ty)?;
        let mut leaves = Leaves::new();
        self.spread(ty, name.to_owned(), &mut Vec::new(), &mut leaves)?;
        self.plain(ty, &mut Vec::new(), &leaves.into_iter().collect())
    }

    /// TYPE-5. The Rust of each leaf of an ordinary value of `ty`, in `found`: `path` leads
    /// to the value in the cell, and `way` is its Rust. `None` for a type that is no leaf
    /// and has no such parts. The caller asks for its size first ([`sized`](Self::sized)).
    fn spread(
        &self,
        ty: &Type,
        way: String,
        path: &mut Vec<String>,
        found: &mut Leaves,
    ) -> Option<()> {
        if leaf_type(self.lowered.program, ty).is_some() {
            found.push((path.clone(), Some(format!("{way}.clone()"))));
            return Some(());
        }
        let parts = match ty {
            Type::Tuple(_)
            | Type::List { .. }
            | Type::Named {
                kind: NamedKind::Struct,
                ..
            } => self.parts_of(ty),
            _ => return None,
        };
        if parts.is_empty() {
            return None;
        }
        for (place, (name, part)) in parts.into_iter().enumerate() {
            let step = match ty {
                // A fixed list is a `Vec` in value code.
                Type::List { .. } => format!("[{place}]"),
                _ => composites::member(place),
            };
            path.push(name);
            self.spread(&part, format!("{way}{step}"), path, found)?;
            path.pop();
        }
        Some(())
    }

    /// TST-5 to TST-7. Skip holes and resolve each written publication once.
    fn cells_of(
        &mut self,
        cells: &[Cell],
        ty: &Type,
        start: i64,
        usage: TraceUse,
    ) -> Vec<PartCell> {
        let cells = (0..).zip(cells);
        cells
            .filter_map(|(index, cell)| self.part_cell((cell, index), ty, start, usage))
            .collect()
    }

    /// The same for the nullable of the struct `held`, each with its time. A cell that
    /// publishes a null has no parts (TYPE-16g). It keeps its turn among the others, whose
    /// times and values can be worked out (EXPR-2, TST-7).
    fn cells_or_null(
        &mut self,
        cells: &[Cell],
        held: &Type,
        start: i64,
        usage: TraceUse,
    ) -> Vec<(String, Option<PartCell>)> {
        let mut published = Vec::new();
        for (index, cell) in (0..).zip(cells) {
            let Some(value) = &cell.value else {
                continue;
            };
            let Some(value) = simple::composite_payload(value) else {
                let time = self.cell_time(cell, index, start);
                published.extend(time.map(|time| (time, None)));
                continue;
            };
            let cell = Cell {
                value: Some(value),
                ..cell.clone()
            };
            let cell = self.part_cell((&cell, index), held, start, usage);
            published.extend(cell.map(|cell| (cell.time.clone(), Some(cell))));
        }
        published
    }

    /// What `cell`, at the place `index` of a trace of the composite `ty`, publishes.
    fn part_cell(
        &mut self,
        (cell, index): (&Cell, i64),
        ty: &Type,
        start: i64,
        usage: TraceUse,
    ) -> Option<PartCell> {
        let value = cell.value.as_ref()?;
        let time = self.cell_time(cell, index, start)?;
        let Some(leaves) = self.trace_leaves(ty, value, usage) else {
            self.decline(value.at, NO_LITERAL);
            return None;
        };
        Some(PartCell {
            time,
            leaves,
            at: value.at,
            delta: cell.publication.is_delta(),
        })
    }

    /// TIME-9: a struct `ty` whose fields never tick. A struct that it holds more
    /// than once, at any depth, is made once, and each place has a copy.
    pub(super) fn silent_struct(&mut self, ty: &Type, at: Location) -> String {
        let ty = struct_of(ty).unwrap_or(ty);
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
        names: &mut HashMap<String, usize>,
        made: &mut String,
    ) -> String {
        let struct_type = self.struct_type(ty, at);
        if self.piece.reach.broken.is_some() {
            return String::new();
        }
        let mut fields = String::new();
        for (field, ty) in fields_of(self.lowered.program, ty).unwrap_or_default() {
            let from = if struct_of(&ty).is_some() {
                let held = identity(self.lowered.program, &ty);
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

    /// CEVAL-1, TYPE-9: the trace of an `atomic` composite, whose cells each publish
    /// a whole value.
    pub(super) fn atomic_replay(
        &mut self,
        replayed: &Replayed,
        whole: &Type,
        start: i64,
    ) -> String {
        let ty = self.port(&replayed.ty, replayed.at);
        let Trace::Cells(cells) = &replayed.trace else {
            self.decline(replayed.at, "a trace that is not written out");
            return String::new();
        };
        let mut written = String::new();
        for (time, text) in self.atomic_cells(cells, whole, start) {
            let _ = write!(written, "({time}, {text}), ");
        }
        format!("wiring.replay::<{ty}>(vec![{written}])")
    }

    /// The values that the cells of a trace of an `atomic` of `whole` publish, each with
    /// its time.
    fn atomic_cells(&mut self, cells: &[Cell], whole: &Type, start: i64) -> Vec<(String, String)> {
        let program = self.lowered.program;
        let held = atomic_type(program, whole).map_or(Held::Ordinary, |(_, held)| held);
        let plain = ordinary_type(program, whole);
        self.each_cell(
            (cells, plain.as_deref()),
            start,
            |value| simple::written(program, whole, value),
            |writer, value, _| writer.written_out(&value, held),
            |writer, name| match held {
                Held::Engine => writer.in_engine_form(whole, name),
                Held::Ordinary => Some(name.to_owned()),
            },
        )
    }

    /// TST-4. What a test expects of an `atomic` of `whole`.
    pub(super) fn expected_atomic(&mut self, cells: &[Cell], whole: &Type, start: i64) -> String {
        let cells = self.atomic_cells(cells, whole, start);
        let cells = cells
            .iter()
            .map(|(time, value)| format!("({time}, {PATH}::AtomicRecord::new({value}))"));
        cells.collect::<Vec<_>>().join(", ")
    }

    /// The Rust type of what a test records of an `atomic` of `whole` (TST-16). `None`
    /// where a part of it has no text here.
    pub(super) fn atomic_record(&mut self, whole: &Type) -> Option<String> {
        let (value, _) = atomic_type(self.lowered.program, whole)?;
        if !told(self.lowered.program, whole) {
            return None;
        }
        let name = self.describe(whole);
        Some(format!("{PATH}::AtomicRecord<{value}, {name}>"))
    }

    /// COLL-7. Declines, at `at`, a set or a dictionary `of` that is written out, where the
    /// engine cannot find two equal members or keys of it.
    fn found_by_hash(&mut self, of: &Type, at: Location) {
        if !hashed(of) {
            self.decline(at, format!("a `{of}` written out in a trace"));
        }
    }

    /// The Rust of `value` in the form `held`.
    fn written_out(&mut self, value: &Written, held: Held) -> String {
        match value {
            Written::Scalar(value) => self.held_literal(value),
            Written::Null => "None".to_owned(),
            Written::Present(value) => format!("Some({})", self.written_out(value, held)),
            Written::Members(parts) => {
                let parts = parts.iter().map(|part| self.written_out(part, held));
                together(parts.collect::<Vec<_>>().into_iter())
            }
            Written::Elements(parts) => {
                let parts = parts.iter().map(|part| self.written_out(part, held));
                let parts = parts.collect::<Vec<_>>().join(", ");
                match held {
                    Held::Engine => format!("{PATH}::Row([{parts}])"),
                    Held::Ordinary => format!("::std::vec![{parts}]"),
                }
            }
            // COLL-7. Each member and each key once.
            Written::Set { of, at, members } => {
                self.found_by_hash(of, *at);
                let members = members.iter().map(|part| self.written_out(part, held));
                let members = members.collect::<Vec<_>>().join(", ");
                format!("{COLLECTIONS}::set(::std::vec![{members}])")
            }
            Written::Dict { of, at, entries } => {
                self.found_by_hash(of, *at);
                let entries = entries.iter().map(|(key, value)| {
                    let key = self.written_out(key, held);
                    format!("({key}, {})", self.written_out(value, held))
                });
                let entries = entries.collect::<Vec<_>>().join(", ");
                format!("{COLLECTIONS}::dict(::std::vec![{entries}])")
            }
        }
    }

    /// The plain value of the composite `ty` whose `leaves` those are, where `path`
    /// leads to it. `None` where one of them is missing.
    fn plain(
        &self,
        ty: &Type,
        path: &mut Vec<String>,
        leaves: &HashMap<Vec<String>, Option<String>>,
    ) -> Option<String> {
        let mut parts = Vec::new();
        for (name, ty) in self.parts_of(ty) {
            path.push(name);
            let part = if leaf_type(self.lowered.program, &ty).is_some() {
                leaves.get(path)?.clone()?
            } else {
                self.plain(&ty, path, leaves)?
            };
            path.pop();
            parts.push(part);
        }
        Some(match ty {
            Type::List { .. } => format!("{PATH}::Row([{}])", parts.join(", ")),
            _ => together(parts.into_iter()),
        })
    }

    /// TST-5, TYPE-16. The cells of a trace of the dictionary `ty` whose entries have
    /// parts, each with its time: a whole value, or a change that gives the parts of an
    /// entry that it names.
    pub(super) fn entry_cells(
        &mut self,
        cells: &[Cell],
        ty: &Type,
        start: i64,
        usage: TraceUse,
    ) -> Vec<(String, String)> {
        const EDIT: &str = "::hgl_engine::collections::EntriesEdit";
        let Some(held) = Entries::held(self.lowered.program, ty) else {
            unreachable!("the caller asked what its entries are");
        };
        let plain = ordinary_type(self.lowered.program, ty);
        // TYPE-10. A fixed list in an entry has another form in value code.
        let same = Entries::of(self.lowered.program, ty).map(|entries| entries.value()) == plain;
        let made = |writer: &Self, whole: &str| {
            if same {
                // COLL-2. Value code holds an index beside them, and the edit does not.
                return Some(format!("{EDIT}::Whole({whole}.into_vec())"));
            }
            let entry = writer.in_engine_form(held, "held")?;
            Some(format!(
                "{EDIT}::Whole({whole}.into_iter().map(|(key, held)| (key, {entry})).collect())"
            ))
        };
        let cells = (cells, plain.as_deref());
        let edit = |writer: &mut Self, mut entries: simple::Entries<'_>, whole: bool| {
            let mut given = Vec::new();
            let removed = writer.removed_before(&mut entries);
            for (key, value) in entries.changed {
                let key = writer.held_literal(key);
                let value = value.expect("a key of a dictionary has a value");
                let leaves = writer.trace_leaves(held, value, usage);
                let entry = leaves.and_then(|leaves| {
                    let leaves = leaves.into_iter().collect();
                    let path = &mut Vec::new();
                    if whole {
                        writer.plain(held, path, &leaves)
                    } else {
                        Some(writer.moved(held, path, &leaves))
                    }
                });
                match entry {
                    Some(entry) => given.push(format!("({key}, {entry})")),
                    None => {
                        let what = format!("this entry of the type `{}` in a trace", value.ty);
                        writer.decline(value.at, what);
                    }
                }
            }
            let given = given.join(", ");
            if whole {
                return format!("{EDIT}::Whole(vec![{given}])");
            }
            let removed = removed.unwrap_or_else(|| writer.removed_keys(entries.removed));
            format!(
                "{EDIT}::Delta(::hgl_engine::collections::DictDelta {{ updated: vec![{given}], \
                 removed: {removed} }})"
            )
        };
        self.edits(cells, ty, start, edit, made)
    }

    /// The replay of such a trace.
    pub(super) fn entries_trace(
        &mut self,
        (cells, entries): (&[Cell], &Entries),
        ty: &Type,
        start: i64,
    ) -> String {
        let cells = self.entry_cells(cells, ty, start, TraceUse::Replay);
        let cells = cells.iter().map(|(time, edit)| format!("({time}, {edit})"));
        let cells: Vec<_> = cells.collect();
        entries_replay(entries, &cells.join(", "))
    }

    /// The change of the composite `ty` that gives those `leaves`, where `path` leads to
    /// it (TYPE-16c).
    fn moved(
        &mut self,
        ty: &Type,
        path: &mut Vec<String>,
        leaves: &HashMap<Vec<String>, Option<String>>,
    ) -> String {
        let mut parts = Vec::new();
        for (name, ty) in self.parts_of(ty) {
            path.push(name);
            let part = if leaf_type(self.lowered.program, &ty).is_none() {
                self.moved(&ty, path, leaves)
            } else if let Some(leaf) = leaves.get(path) {
                moved_leaf(leaf.as_deref())
            } else {
                format!("{PATH}::Moved::Kept")
            };
            path.pop();
            parts.push(part);
        }
        match ty {
            Type::List { .. } => format!("{PATH}::Row([{}])", parts.join(", ")),
            _ => together(parts.into_iter()),
        }
    }

    /// The Rust type of what a test records of the dictionary `ty`, whose entries have
    /// parts. The test has a type of its own for their names.
    pub(super) fn entries_record(&mut self, entries: &Entries, ty: &Type) -> String {
        let Some(value) = Entries::held(self.lowered.program, ty) else {
            unreachable!("the caller asked what its entries are");
        };
        let name = self.describe(value);
        format!(
            "::hgl_engine::collections::EntriesRecord<{}, {}, {name}>",
            entries.key,
            entries.shape.places()
        )
    }

    /// A local type carries field names into a test's record (TST-16).
    pub(super) fn describe(&mut self, value: &Type) -> String {
        let name = format!("Entry{}", self.node_count);
        self.node_count += 1;
        let names = self.names_of(value);
        let _ = writeln!(
            self.described,
            "        struct {name};
        impl {PATH}::Described for {name} {{
            const NAMES: &'static {PATH}::Names = &{names};
        }}"
        );
        name
    }

    /// TST-5. Whole expectations read every part, deltas only the ones named.
    pub(super) fn expected_parts(&mut self, cells: &[Cell], ty: &Type, start: i64) -> String {
        let mut written = Vec::new();
        for cell in self.cells_of(cells, ty, start, TraceUse::Expected) {
            let time = cell.time.clone();
            written.extend(self.expected_part(ty, cell).map(|cell| (time, cell)));
        }
        timed(&written)
    }

    /// What one of those cells holds the result to.
    fn expected_part(&mut self, ty: &Type, cell: PartCell) -> Option<String> {
        let leaves = cell.leaves.into_iter().collect();
        let mut path = Vec::new();
        let (kind, data) = if cell.delta {
            ("delta", self.moved(ty, &mut path, &leaves))
        } else if let Some(whole) = self.plain(ty, &mut path, &leaves) {
            ("whole", whole)
        } else {
            self.decline(cell.at, NO_LITERAL);
            return None;
        };
        Some(format!("{PATH}::PartsRecord::{kind}({data})"))
    }

    /// The names in the text of a value of `ty`, for the engine.
    fn names_of(&self, ty: &Type) -> String {
        let (kind, parts) = match ty {
            _ if leaf_type(self.lowered.program, ty).is_some() => ("Scalar", Vec::new()),
            // TYPE-9. Within an ordinary value, whose text is that of what it holds.
            Type::Nullable(of) | Type::Atomic(of) => return self.names_of(of),
            Type::Tuple(_) => {
                let positions = self.parts_of(ty).into_iter();
                (
                    "Tuple",
                    positions.map(|(_, ty)| (String::new(), ty)).collect(),
                )
            }
            Type::List { element, .. } => ("List", vec![(String::new(), (**element).clone())]),
            Type::Set(member) => ("Set", vec![(String::new(), (**member).clone())]),
            Type::Dict { key, value } => {
                let parts = [key, value].map(|ty| (String::new(), (**ty).clone()));
                ("Dict", parts.to_vec())
            }
            _ => ("Struct", self.parts_of(ty)),
        };
        let parts = parts.into_iter();
        let parts: Vec<_> = parts
            .map(|(name, ty)| format!("({name:?}, {})", self.names_of(&ty)))
            .collect();
        format!(
            "{PATH}::Names {{ ty: {:?}, kind: {PATH}::Kind::{kind}, parts: &[{}] }}",
            self.recorded_name(ty),
            parts.join(", ")
        )
    }

    /// A type as a record names it (`docs/architecture/runner.md`).
    fn recorded_name(&self, ty: &Type) -> String {
        match ty {
            Type::Named {
                module,
                declaration,
                kind: NamedKind::Struct | NamedKind::Enum,
                arguments,
                ..
            } => {
                let unit = &self.lowered.program.modules[*module];
                let declared = &unit.declarations[*declaration];
                let name = unit.qualified_declaration_name(&declared.name, declared.test_owner);
                if arguments.is_empty() {
                    return name;
                }
                // TYPE-3. Each argument as it is written, a type with its module.
                let arguments = arguments.iter().map(|argument| match argument {
                    Argument::Type(ty) => self.recorded_name(ty),
                    argument => argument.to_string(),
                });
                format!("{name}<{}>", arguments.collect::<Vec<_>>().join(", "))
            }
            Type::Nullable(of) => format!("{}?", self.recorded_name(of)),
            Type::Atomic(of) => format!("atomic<{}>", self.recorded_name(of)),
            Type::Set(member) => format!("set<{}>", self.recorded_name(member)),
            Type::Dict { key, value } => {
                let [key, value] = [key, value].map(|ty| self.recorded_name(ty));
                format!("dict<{key}, {value}>")
            }
            Type::Tuple(positions) => {
                let positions = positions.iter();
                let positions: Vec<_> = positions.map(|ty| self.recorded_name(ty)).collect();
                format!("tuple<{}>", positions.join(", "))
            }
            Type::List { element, size } => {
                let element = self.recorded_name(element);
                match length(size.as_ref()) {
                    Some(length) => format!("list<{element}, {length}>"),
                    None => format!("list<{element}>"),
                }
            }
            ty => ty.to_string(),
        }
    }

    /// The parts of a composite, each with its step in a path of [`Leaves`]. A list that has
    /// no [`Shape`], which holds it to a size, has none.
    fn parts_of(&self, ty: &Type) -> Vec<(String, Type)> {
        let program = self.lowered.program;
        if matches!(ty, Type::List { .. }) && Shape::of(program, ty).is_none() {
            return Vec::new();
        }
        parts_of(program, ty).unwrap_or_default()
    }

    /// The type of the field or the position at `place` of `ty`.
    fn part_type(&self, ty: &Type, place: usize) -> Option<Type> {
        match ty {
            Type::Tuple(positions) => positions.get(place).cloned(),
            Type::List { element, .. } => Some((**element).clone()),
            ty => {
                let fields = fields_of(self.lowered.program, ty)?;
                fields.into_iter().nth(place).map(|(_, ty)| ty)
            }
        }
    }

    /// The replay of the composite `ty`, to which `path` leads in the trace's. `position` says
    /// that it lies in a tuple or a list, where a struct is its wires.
    fn replayed(
        &mut self,
        (ty, at): (&Type, Location),
        path: &mut Vec<String>,
        published: &Columns,
        position: bool,
    ) -> String {
        // Paths with the same prefix are adjacent in the ordered map.
        let first = published.range(path.clone()..).next();
        let structure = struct_of(ty).is_some() && !position;
        if !first.is_some_and(|(of, _)| of.starts_with(path)) {
            let shape = Shape::of(self.lowered.program, ty).filter(|_| position);
            return if let Some(shape) = shape {
                silent_wires(&shape)
            } else if structure {
                self.silent_struct(ty, at)
            } else {
                self.silent(ty, at)
            };
        }
        let struct_type = if structure {
            self.struct_type(ty, at)
        } else {
            String::new()
        };
        if self.piece.reach.broken.is_some() {
            return String::new();
        }
        let mut parts = Vec::new();
        for (name, ty) in self.parts_of(ty) {
            path.push(name.clone());
            let from = if let Some(leaf) = leaf_type(self.lowered.program, &ty) {
                let column = published.get(path).map_or(&[][..], Vec::as_slice);
                // TYPE-16i. Only a trace that takes the leaf away says so of each cell.
                let loses = column.iter().any(|(_, given)| given.is_none());
                let cells = column.iter().map(|(time, given)| match given {
                    Some(given) if !loses => format!("({time}, {given})"),
                    given => format!("({time}, {})", moved_leaf(given.as_deref())),
                });
                let cells = cells.collect::<Vec<_>>().join(", ");
                let method = if loses { "replay_moves" } else { "replay" };
                format!("wiring.{method}::<{leaf}>(vec![{cells}])")
            } else {
                self.replayed((&ty, at), path, published, !structure)
            };
            path.pop();
            parts.push((name, from));
        }
        let wires = parts.iter().map(|(_, from)| from.clone());
        match ty {
            Type::List { .. } => format!("[{}]", wires.collect::<Vec<_>>().join(", ")),
            _ if !structure => together(wires),
            _ => {
                let mut fields = String::new();
                for (name, from) in &parts {
                    let _ = write!(fields, "({name:?}, {from}.into()), ");
                }
                format!("{WIRE}::new({struct_type}, [{fields}])")
            }
        }
    }
}

/// The length of a list with this size, where its type has one.
fn length(size: Option<&hgl_analyser::Constant>) -> Option<usize> {
    match &fixed_list_size(size)?.value {
        ConstantValue::Int(length) => usize::try_from(*length).ok(),
        _ => None,
    }
}

/// EXPR-7. The place of `index` in a list of this length, from its end where that is below
/// zero.
fn placed(length: usize, index: i64) -> Result<usize, &'static str> {
    let length = i64::try_from(length).unwrap_or(i64::MAX);
    let place = if index < 0 { index + length } else { index };
    let place = Some(place).filter(|place| (0..length).contains(place));
    let place = place.and_then(|place| usize::try_from(place).ok());
    place.ok_or("a part of a connection at an index outside the list")
}

/// Whether the text of an ordinary value of `ty` is written here. A `bytes` has none of its
/// own yet.
fn told(program: &Program, ty: &Type) -> bool {
    let of = |ty: &Type| told(program, ty);
    match ty {
        Type::Nullable(inner) | Type::Atomic(inner) | Type::Set(inner) => of(inner),
        Type::List { element, .. } => of(element),
        Type::Dict { key, value } => of(key) && of(value),
        Type::Tuple(positions) => positions.iter().all(of),
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => fields_of(program, ty).is_some_and(|fields| fields.iter().all(|(_, field)| of(field))),
        ty => leaf_type(program, ty).is_some_and(|name| name != super::CMP),
    }
}

/// Whether `value` is a null that is written out, also as the value of a block (TYPE-14).
fn is_null(value: &Operand) -> bool {
    match value {
        Operand::Value { value, .. } => simple::nullable_payload(&value.value).is_none(),
        Operand::Default { value, .. } => simple::nullable_payload(&value.value).is_none(),
        _ => false,
    }
}

/// The replay of the `cells` of a dictionary whose entries have parts (CEVAL-1).
fn entries_replay(entries: &Entries, cells: &str) -> String {
    let (key, parts) = (entries.key, entries.shape.places());
    format!("wiring.replay_entries::<{key}, {parts}>(vec![{cells}])")
}

/// The place of `at`, as the text of the piece at hand names it.
fn place_of(writer: &Writer<'_>, at: Location) -> String {
    place(writer.lowered, writer.module, at)
}

/// TIME-9: the wires of a composite whose parts never tick.
pub(super) fn silent_wires(shape: &Shape) -> String {
    match shape {
        Shape::Leaf(_) | Shape::Nullable(_) => {
            format!("wiring.replay::<{}>(vec![])", shape.value())
        }
        Shape::Rolling(window, _) => format!("wiring.silent::<{}>()", window.text()),
        Shape::Members(members) => together(members.iter().map(silent_wires)),
        // The length is written, as a `default` that no value reaches drops what it
        // returns, and then nothing else says it.
        Shape::List(element, length) => format!(
            "::std::array::from_fn::<_, {length}, _>(|_| {})",
            silent_wires(element)
        ),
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

/// What a change does to a leaf that it names: it gives the Rust `given`, or takes it away.
fn moved_leaf(given: Option<&str>) -> String {
    match given {
        Some(given) => format!("{PATH}::Moved::Given({given})"),
        None => format!("{PATH}::Moved::Lost"),
    }
}

/// TST-7. Each scalar path and the cells that publish it or take it away, in trace order.
type Columns = BTreeMap<Vec<String>, Vec<(String, Option<String>)>>;
