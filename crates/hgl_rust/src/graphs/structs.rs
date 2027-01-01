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
//! A struct is carried where each field is a scalar or such a struct. A node gets
//! the wires of its fields ([`given_apart`]), and what a node gives is put
//! together from its parts ([`put_together`]). A tuple or a fixed list has no leaf
//! to keep, so it is a Rust value of wires (`composites`). A part of an `atomic` is
//! read by a node, at each publication of the whole (TYPE-9). No value function is
//! lifted over one of these yet.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use hgl_analyser::hir::{Cell, Expr};
use hgl_analyser::{Detail, NamedKind, Program, Type};
use hgl_diagnostics::Location;
use hgl_lower::Lowered;
use hgl_lower::choice::Choice;
use hgl_lower::runs::{Replayed, Trace};
use hgl_lower::selection::{Form, Key};
use hgl_lower::simple::{self, Leaf, Leaves, Simple};
use hgl_lower::types::{ancestors, field_of, fields_of};
use hgl_lower::wire::condition::{Carried, Condition};
use hgl_lower::wire::shape::abstract_type;
use hgl_lower::wire::{Follow, Operand, Parts, Position, Selector, StructOp, Wired};

use super::test_body::{TraceUse, timed};
use super::{Piece, Writer, indent, keyword, scalar_type};
use crate::collections::{Entries, Keyed, listed, nested};
use crate::composites::{
    self, PATH, Shape, nullable_keyed, nullable_scalar, nullable_shape, or_null, together,
};
use crate::names::ProgramNames;
use crate::natives;
use crate::program::place;

/// What is said of a connection made of an ordinary value that is not written out.
const ORDINARY: &str = "an ordinary value as a connection";

/// The edit of a trace that publishes a null in place of a collection.
pub(super) const NULL: &str = "::hgl_engine::collections::NullEdit::Null";

/// What is said of a cell whose value is not written out.
const NO_LITERAL: &str = "a cell of a trace that is no literal";

/// A composite trace cell with its publication form and resolved time.
struct PartCell<'a> {
    time: i64,
    at: Location,
    leaves: Leaves<'a>,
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
    let text = if struct_of(ty).is_some() {
        let silent = writer.silent_struct(ty, at);
        let fields = writer.apart("whole", ty);
        format!("{{ let whole = {name}.or_silent(|| {silent}); {fields} }}")
    } else {
        name.to_owned()
    };
    writer.piece.text = text;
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
            .map(|(field, ty)| match scalar_type(&ty) {
                Some(leaf) => format!(
                    "{whole}.field_or_silent::<{leaf}>({:?}, wiring)",
                    field.name
                ),
                None => self.apart(&format!("{whole}.struct_field({:?})", field.name), &ty),
            })
            .collect();
        together(fields.into_iter())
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
            // TYPE-9: the connection of a V is one of its `V?`, which never holds a null.
            Wired::View { of, ty, .. } if nullable_keyed(ty).is_some() => of,
            // TYPE-14: the publications of a T as those of a `T?`, which are never null.
            Wired::View { of, ty, .. } if nullable_scalar(ty).is_some() => {
                return Ok(format!("wiring.nullable({})", self.taken(of, at)));
            }
            Wired::View { .. } => return Err(TAKEN),
            Wired::Read { .. } => return Err("a read of a connection"),
            // TIME-9: no guard need have proved it, and a child of a null is
            // invalid.
            Wired::Child { parent, of, by, .. } if matches!(**by, Selector::Payload) => {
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
                    ty,
                } if struct_of(parent) == Some(parent) => {
                    let of = self.taken(of, at);
                    let name = self.member(parent, *index);
                    return Ok(match struct_of(ty) {
                        Some(_) => format!("{of}.struct_field({name:?})"),
                        None => format!(
                            "{of}.field_or_silent::<{}>({name:?}, wiring)",
                            self.scalar(ty, at)
                        ),
                    });
                }
                // TIME-10, IDX-6: whichever entry the key has. A tick of another entry
                // wakes no reader of this one.
                Selector::Followed {
                    by: Follow::Key,
                    key,
                    ..
                } if matches!(Keyed::of(parent), Some(Keyed::Dict(..))) => {
                    let of = self.taken(of, at);
                    let key = self.taken(key, at);
                    return Ok(format!("wiring.select({of}, {key})"));
                }
                // TYPE-9, TIME-1: a connection for each part of the entry, which ticks
                // as that part does.
                Selector::Followed {
                    by: Follow::Key,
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
                return self.made_of_wires(parts, at);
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
            Wired::Constant { value, ty, .. } => return self.constant(value, ty, at),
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
        let (whole, atomic) = match parent {
            Type::Atomic(whole) => (&**whole, true),
            parent => (parent, false),
        };
        let shape = Shape::of(self.lowered.program, whole).ok_or(PART)?;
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
                let Shape::Members(members) = &shape else {
                    return Err(PART);
                };
                let place = composites::member(*index);
                let part = members.get(*index).ok_or(PART)?;
                let of = base();
                if !atomic {
                    return Ok(of + &place);
                }
                let Shape::Leaf(leaf) = part else {
                    return Err("a part of an `atomic` that has parts itself");
                };
                Ok(self.part_node(&of, &shape.value(), (place.as_str(), *leaf), at))
            }
            Selector::At {
                save_parent: false,
                index,
            } if !atomic => {
                let Shape::List(_, length) = shape else {
                    return Err(PART);
                };
                let index = match index.simple() {
                    Some(Simple::Int(index)) => index,
                    // FN-3, CTRL-15: a value of the graph, such as the name of a loop.
                    Some(Simple::Local(local)) => {
                        let of = base();
                        return Ok(self.part_at(&of, length, local, at));
                    }
                    _ => return Err("a part of a connection at an index that is no literal"),
                };
                let length = i64::try_from(length).map_err(|_| PART)?;
                let place = if index < 0 { index + length } else { index };
                if !(0..length).contains(&place) {
                    return Err("a part of a connection at an index outside the list");
                }
                Ok(format!("{}[{place}]", base()))
            }
            _ => Err(PART),
        }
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

    /// TYPE-9: the node that publishes a part of the connection `of` at each
    /// publication of the whole. Two reads of one part are one node (FN-3).
    fn part_node(
        &mut self,
        of: &str,
        whole: &str,
        (place, leaf): (&str, &str),
        at: Location,
    ) -> String {
        self.projection(
            of,
            &Projection {
                name: "Part",
                from: whole,
                to: leaf,
                value: &format!("whole{place}.clone()"),
                lost: "out.invalidate()",
                key: &format!("part{place}"),
            },
            at,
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
        self.piece.engine.extend(natives::ENGINE);
        let at = place_of(self, at);
        let n = self.node_count;
        self.node_count += 1;
        let said = name.to_lowercase();
        let _ = writeln!(
            self.nodes,
            "    stored! {{ struct {name}{n} {{}} }}
    impl Piece for {name}{n} {{
        const DESC: &'static NodeDesc = &NodeDesc {{ name: {said:?}, at: {at} }};
        type Consts = ();
        type In = ({from},);
        type Out = {to};
        fn init(_: &Self::Consts) -> Result<Self, Fault> {{ Ok(Self {{}}) }}
        fn run(&mut self, _: &Self::Consts, (whole,): (In<'_, {from}>,), out: &mut Out<'_, Self::Out>, _: &mut Cx<'_>) -> Result<(), Fault> {{
            match whole.value() {{
                Some(whole) => out.write({value}),
                None => {lost},
            }}
            Ok(())
        }}
    }}"
        );
        format!("wiring.value_call::<{name}{n}, _, _>({key:?}, (), ({of},), [{of}.node()], ())")
    }

    /// EXPR-8, EXPR-9: a tuple or a fixed list of the connections given. Each is a
    /// name, so where it is written changes nothing.
    fn made_of_wires(&mut self, parts: &Parts, at: Location) -> Result<String, &'static str> {
        match parts {
            Parts::Members(members) => {
                let mut wires = vec![String::new(); members.len()];
                for member in members {
                    let from = self.taken(&member.from, at);
                    *wires
                        .get_mut(member.index)
                        .ok_or("a connection made of parts")? = from;
                }
                Ok(together(wires.into_iter()))
            }
            Parts::Entries(entries) => {
                let entries: Vec<_> = entries.iter().map(|from| self.taken(from, at)).collect();
                Ok(format!("[{}]", entries.join(", ")))
            }
            _ => Err("a write of a part of a connection"),
        }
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
            None if listed(ty).is_some() || nullable_keyed(ty).is_some() => {
                format!("wiring.silent::<{}>()", self.port(ty, at))
            }
            None if let Some(keyed) = Keyed::of(ty) => {
                format!("wiring.replay_edits::<{}>(vec![])", keyed.endpoint())
            }
            None if let Some(entries) = Entries::of(self.lowered.program, ty) => {
                entries_replay(&entries, "")
            }
            None if let Some(nested) = nested(ty) => format!("wiring.silent::<{nested}>()"),
            None => format!("wiring.replay::<{}>(vec![])", self.port(ty, at)),
        }
    }

    /// FN-3: an ordinary value as a connection publishes once, at the start.
    fn constant(
        &mut self,
        value: &Operand,
        ty: &Type,
        at: Location,
    ) -> Result<String, &'static str> {
        // RED-6: the `zero` of a dictionary is marked as taken for a `V?`, and its
        // connection is one of the `V`.
        if !matches!(ty, Type::Nullable(_))
            && let Some(plain) = value.payload()
        {
            return self.constant(&plain, ty, at);
        }
        let literal = match value {
            Operand::Value { value, .. } => hgl_lower::simple::scalar_literal(&value.value),
            Operand::Default { value, .. } => hgl_lower::simple::scalar_literal(&value.value),
            _ => None,
        };
        if let Operand::Value { value, .. } = value
            && let Some(member) = self.member_literal(&value.value)
            && let Some(ty) = super::single_type(ty)
        {
            return Ok(format!("wiring.replay::<{ty}>(vec![(0, {member})])"));
        }
        if let Some(value) = literal.and_then(super::scalar_literal)
            && let Some(ty) = scalar_type(ty)
        {
            return Ok(format!("wiring.replay::<{ty}>(vec![(0, {value})])"));
        }
        // TYPE-15: a null that is written out is published.
        if let (Type::Nullable(held), true) = (ty, is_null(value)) {
            if let Some(keyed) = Keyed::of(held) {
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
            && nullable_scalar(ty).is_some()
            && let Some(scalar) = super::single_type(payload)
        {
            if is_null(value) {
                let none = format!("::std::option::Option::<{scalar}>::None");
                return Ok(format!("wiring.replay(vec![(0, {none})])"));
            }
            let plain = value.payload();
            let made = self.constant(plain.as_ref().unwrap_or(value), payload, at)?;
            return Ok(format!("{{ let value = {made}; wiring.nullable(value) }}"));
        }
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
                published.entry(path).or_default().push((time, leaf));
            }
        }
        self.replayed(ty, at, &mut Vec::new(), &published)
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
        let (nulls, cells) = without_nulls(cells);
        let nulls = self.null_times(&nulls, start).into_iter();
        let mut changes: Vec<_> = nulls
            .map(|time| (time, format!("{PATH}::null::<{places}>()")))
            .collect();
        for cell in self.cells_of(&cells, held, start, TraceUse::Replay) {
            let leaves = cell.leaves.into_iter().collect();
            let change = self.moved(held, &mut Vec::new(), &leaves, cell.at);
            changes.push((cell.time, format!("{PATH}::present::<{places}>({change})")));
        }
        changes.sort_by_key(|(time, _)| *time);
        let (whole, cells) = (or_null(&places), timed(&changes));
        let joined = self.joined("parts", ty, at);
        format!("{{ let parts = wiring.replay_parts::<{whole}>(vec![{cells}]); {joined} }}")
    }

    /// The times of the cells of a trace that publish a null, each of which has the place
    /// that [`without_nulls`] gives beside it.
    pub(super) fn null_times(&mut self, nulls: &[(i64, &Cell)], start: i64) -> Vec<i64> {
        let times = nulls.iter();
        times
            .filter_map(|(place, cell)| self.cell_time(cell, *place, start))
            .collect()
    }

    /// TST-5. The cells that a result of the nullable of the struct `held` is held to.
    pub(super) fn expected_or_null(&mut self, cells: &[Cell], held: &Type, start: i64) -> String {
        const NULLABLE: &str = "::hgl_engine::composite::PartsOrNull";
        let (nulls, cells) = without_nulls(cells);
        let nulls = self.null_times(&nulls, start).into_iter();
        let mut written: Vec<_> = nulls
            .map(|time| (time, format!("{NULLABLE}::null()")))
            .collect();
        let held = self.expected_part_cells(&cells, held, start).into_iter();
        written.extend(held.map(|(time, cell)| (time, format!("{NULLABLE}::of({cell})"))));
        written.sort_by_key(|(time, _)| *time);
        timed(&written)
    }

    /// CEVAL-1. Only written traces can supply replay wires.
    fn replay_cells<'t>(
        &mut self,
        replayed: &'t Replayed,
        ty: &Type,
        start: i64,
    ) -> Vec<PartCell<'t>> {
        let Trace::Cells(cells) = &replayed.trace else {
            self.decline(replayed.at, "a trace that is not written out");
            return Vec::new();
        };
        self.cells_of(cells, ty, start, TraceUse::Replay)
    }

    /// TST-4, TST-5. Replay needs only the published leaves. An expectation
    /// must also distinguish an empty child update from an omitted child.
    fn trace_leaves<'t>(
        &mut self,
        ty: &Type,
        value: &'t Expr,
        usage: TraceUse,
    ) -> Option<Leaves<'t>> {
        let leaves = simple::leaves(self.lowered.program, ty, value)?;
        if matches!(usage, TraceUse::Expected)
            && let Some(at) = leaves.empty_child
        {
            self.decline(at, "an empty nested delta in a trace expectation");
            return None;
        }
        Some(leaves.paths)
    }

    /// TST-5 to TST-7. Skip holes and resolve each written publication once.
    fn cells_of<'t>(
        &mut self,
        cells: &'t [Cell],
        ty: &Type,
        start: i64,
        usage: TraceUse,
    ) -> Vec<PartCell<'t>> {
        let mut published = Vec::new();
        for (index, cell) in (0..).zip(cells) {
            let Some(value) = &cell.value else {
                continue;
            };
            let Some(time) = self.cell_time(cell, index, start) else {
                continue;
            };
            match self.trace_leaves(ty, value, usage) {
                Some(leaves) => published.push(PartCell {
                    time,
                    leaves,
                    at: value.at,
                    delta: cell.publication.is_delta(),
                }),
                None => self.decline(value.at, NO_LITERAL),
            }
        }
        published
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

    /// CEVAL-1, TYPE-9: the trace of an `atomic` composite, whose cells each publish
    /// a whole value.
    pub(super) fn atomic_replay(
        &mut self,
        replayed: &Replayed,
        whole: &Type,
        start: i64,
    ) -> String {
        let ty = self.port(&replayed.ty, replayed.at);
        let mut written = String::new();
        for PartCell {
            time, leaves, at, ..
        } in self.replay_cells(replayed, whole, start)
        {
            let leaves = leaves.into_iter().collect();
            match self.plain(whole, &mut Vec::new(), &leaves, at) {
                Some(text) => {
                    let _ = write!(written, "({time}, {text}), ");
                }
                None => self.decline(at, NO_LITERAL),
            }
        }
        format!("wiring.replay::<{ty}>(vec![{written}])")
    }

    /// The plain value of the composite `ty` whose `leaves` those are, where `path`
    /// leads to it. `None` where one of them is missing.
    fn plain(
        &mut self,
        ty: &Type,
        path: &mut Vec<String>,
        leaves: &HashMap<Vec<String>, Leaf<'_>>,
        at: Location,
    ) -> Option<String> {
        let mut parts = Vec::new();
        for (name, ty) in self.parts_of(ty) {
            path.push(name);
            let part = if scalar_type(&ty).is_some() {
                let leaf = leaves.get(path)?;
                self.leaf(leaf, at)
            } else {
                self.plain(&ty, path, leaves, at)?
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
    ) -> Vec<(i64, String)> {
        const EDIT: &str = "::hgl_engine::collections::EntriesEdit";
        let Some(held) = Entries::held(self.lowered.program, ty) else {
            unreachable!("the caller asked what its entries are");
        };
        self.edits(cells, ty, start, |writer, entries, whole| {
            let mut given = Vec::new();
            for (key, value) in entries.changed {
                let key = writer.held_literal(key);
                let value = value.expect("a key of a dictionary has a value");
                let leaves = writer.trace_leaves(held, value, usage);
                let entry = leaves.and_then(|leaves| {
                    let leaves = leaves.into_iter().collect();
                    let path = &mut Vec::new();
                    if whole {
                        writer.plain(held, path, &leaves, value.at)
                    } else {
                        Some(writer.moved(held, path, &leaves, value.at))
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
            let removed = writer.removed_keys(entries.removed);
            format!(
                "{EDIT}::Delta(::hgl_engine::collections::DictDelta {{ updated: vec![{given}], \
                 removed: {removed} }})"
            )
        })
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
        leaves: &HashMap<Vec<String>, Leaf<'_>>,
        at: Location,
    ) -> String {
        let mut parts = Vec::new();
        for (name, ty) in self.parts_of(ty) {
            path.push(name);
            let part = if scalar_type(&ty).is_none() {
                self.moved(&ty, path, leaves, at)
            } else if let Some(leaf) = leaves.get(path) {
                let leaf = self.leaf(leaf, at);
                format!("{PATH}::Moved::Given({leaf})")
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
        timed(&self.expected_part_cells(cells, ty, start))
    }

    /// The same, each with its time.
    fn expected_part_cells(&mut self, cells: &[Cell], ty: &Type, start: i64) -> Vec<(i64, String)> {
        let mut written = Vec::new();
        for PartCell {
            time,
            leaves,
            at,
            delta,
        } in self.cells_of(cells, ty, start, TraceUse::Expected)
        {
            let leaves = leaves.into_iter().collect();
            let mut path = Vec::new();
            let (kind, data) = if delta {
                ("delta", self.moved(ty, &mut path, &leaves, at))
            } else if let Some(whole) = self.plain(ty, &mut path, &leaves, at) {
                ("whole", whole)
            } else {
                self.decline(at, NO_LITERAL);
                continue;
            };
            written.push((time, format!("{PATH}::PartsRecord::{kind}({data})")));
        }
        written
    }

    /// The names in the text of a value of `ty`, for the engine.
    fn names_of(&self, ty: &Type) -> String {
        let (kind, parts) = match ty {
            _ if scalar_type(ty).is_some() => ("Scalar", Vec::new()),
            Type::Tuple(_) => {
                let positions = self.parts_of(ty).into_iter();
                (
                    "Tuple",
                    positions.map(|(_, ty)| (String::new(), ty)).collect(),
                )
            }
            Type::List { element, .. } => ("List", vec![(String::new(), (**element).clone())]),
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
                kind: NamedKind::Struct,
                ..
            } => {
                let unit = &self.lowered.program.modules[*module];
                format!("{}::{}", unit.path, unit.declarations[*declaration].name)
            }
            Type::Tuple(positions) => {
                let positions = positions.iter();
                let positions: Vec<_> = positions.map(|ty| self.recorded_name(ty)).collect();
                format!("tuple<{}>", positions.join(", "))
            }
            Type::List { element, .. } => {
                let length = self.parts_of(ty).len();
                format!("list<{}, {length}>", self.recorded_name(element))
            }
            ty => ty.to_string(),
        }
    }

    /// The parts of a composite, each with its step in a path of [`Leaves`].
    fn parts_of(&self, ty: &Type) -> Vec<(String, Type)> {
        match ty {
            Type::Tuple(positions) => {
                let positions = positions.iter().enumerate();
                positions
                    .map(|(place, ty)| (place.to_string(), ty.clone()))
                    .collect()
            }
            Type::List { element, .. } => {
                let Some(Shape::List(_, length)) = Shape::of(self.lowered.program, ty) else {
                    return Vec::new();
                };
                (0..length)
                    .map(|place| (place.to_string(), (**element).clone()))
                    .collect()
            }
            _ => {
                let fields = fields_of(self.lowered.program, ty).unwrap_or_default();
                fields
                    .into_iter()
                    .map(|(field, ty)| (field.name.clone(), ty))
                    .collect()
            }
        }
    }

    /// A literal of a trace.
    fn leaf(&mut self, leaf: &Leaf<'_>, at: Location) -> String {
        match leaf {
            Leaf::Simple(value) => self.value(Some(*value), at),
            Leaf::Text(text) => format!("{text:?}.into()"),
        }
    }

    /// The replay of the composite `ty`, to which `path` leads in the trace's.
    fn replayed(
        &mut self,
        ty: &Type,
        at: Location,
        path: &mut Vec<String>,
        published: &Columns<'_>,
    ) -> String {
        // Paths with the same prefix are adjacent in the ordered map.
        let first = published.range(path.clone()..).next();
        let structure = struct_of(ty).is_some();
        if !first.is_some_and(|(of, _)| of.starts_with(path)) {
            return if structure {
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
            let from = if scalar_type(&ty).is_none() {
                self.replayed(&ty, at, path, published)
            } else {
                let mut cells = Vec::new();
                if let Some(column) = published.get(path) {
                    for (time, leaf) in column {
                        let value = self.leaf(leaf, at);
                        cells.push(format!("({time}, {value})"));
                    }
                }
                let leaf = self.scalar(&ty, at);
                format!("wiring.replay::<{leaf}>(vec![{}])", cells.join(", "))
            };
            path.pop();
            parts.push((name, from));
        }
        let wires = parts.iter().map(|(_, from)| from.clone());
        match ty {
            Type::Tuple(_) => together(wires),
            Type::List { .. } => format!("[{}]", wires.collect::<Vec<_>>().join(", ")),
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

/// Whether `value` is a null that is written out, also as the value of a block (TYPE-14).
fn is_null(value: &Operand) -> bool {
    match value {
        Operand::Value { value, .. } => simple::nullable_payload(&value.value).is_none(),
        Operand::Default { value, .. } => simple::nullable_payload(&value.value).is_none(),
        _ => false,
    }
}

/// The cells of the trace of a nullable composite that publish a null, each with its place,
/// and all its cells with what each publishes of the V: there those are holes (TYPE-16g).
pub(super) fn without_nulls(cells: &[Cell]) -> (Vec<(i64, &Cell)>, Vec<Cell>) {
    let mut nulls = Vec::new();
    let cells = (0..).zip(cells).map(|(place, cell)| {
        let held = cell.value.as_ref().map(simple::composite_payload);
        if matches!(held, Some(None)) {
            nulls.push((place, cell));
        }
        Cell {
            value: held.flatten(),
            ..cell.clone()
        }
    });
    let cells = cells.collect();
    (nulls, cells)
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
        Shape::Leaf(leaf) => format!("wiring.replay::<{leaf}>(vec![])"),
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

/// TST-7. Each scalar path and the cells that publish it, in trace order.
type Columns<'a> = BTreeMap<Vec<String>, Vec<(i64, Leaf<'a>)>>;
