//! Rust for the parts of a struct, a tuple or a fixed list in a node (TYPE-5): a
//! read or a question of a part of an input (TIME-1, TIME-9), a value put together
//! (EXPR-8, EXPR-9), and a loop over a list (CTRL-12).
//!
//! A node has a view of each part of an input, and reads a part through that view
//! alone. Its result is written whole, each part evaluated once before the first
//! is written (TIME-7). A read of a whole input and a write of a part are not
//! written yet.

use std::fmt::Write as _;

use hgl_analyser::Type;
use hgl_analyser::hir::{EndpointOperation, LocalId, Value as Literal};
use hgl_diagnostics::Location;
use hgl_lower::code::{Constant, Make, Part, Step, Value, ValueKind};
use hgl_lower::nodes::{Input, Role};

use super::Writer;
use super::values::Repr;
use crate::collections::Keyed;
use crate::composites::{PATH, Shape, member, together};
use crate::graphs;

/// How a node takes one input: the type and the Rust of its connection.
pub(super) struct Port {
    /// The type of the parameter of the wiring function.
    pub(super) parameter: String,
    /// Its entry in the node's `In`.
    pub(super) ty: String,
    /// What takes the connection apart before it is wired, if it has parts.
    pub(super) apart: Option<String>,
    /// The Rust of each node that the input reads, from the connections.
    pub(super) endpoints: Vec<String>,
}

impl Writer<'_> {
    /// The shape of `ty`, where that has parts.
    fn shape(&self, ty: &Type) -> Option<Shape> {
        Shape::of(self.lowered.program, ty)
    }

    /// The composite that the input `local` is.
    pub(super) fn composite(&self, local: LocalId) -> Option<Shape> {
        let local = &self.bindings[local];
        let composite = || self.shape(&local.ty);
        (local.role == Role::Input).then(composite).flatten()
    }

    /// How the node takes `input`, whose parameter is at `at`.
    pub(super) fn input(&mut self, input: &Input, at: Location, role: &str) -> Port {
        let name = self.locals[input.local].clone();
        let Some(shape) = self.shape(&input.ty) else {
            let ty = self.port(&input.ty, at, role);
            return Port {
                parameter: format!("Wire<{ty}>"),
                ty,
                apart: None,
                endpoints: vec![format!("{name}.node()")],
            };
        };
        let given = (name.as_str(), &input.ty, at);
        let apart = graphs::given_apart(self.lowered, self.names, self.module, given);
        let apart = self.piece.expression(apart);
        let leaves = shape.leaves().into_iter();
        Port {
            parameter: connection(&input.ty, &shape),
            ty: format!("{PATH}::Group<{}>", shape.places()),
            apart: (apart != name).then_some(apart),
            endpoints: leaves.map(|leaf| format!("{name}{leaf}.node()")).collect(),
        }
    }

    /// The type of the node's connection, and what makes it of the output `temp0`,
    /// for a result of the type `ty` at `at` with the shape `shape`.
    pub(super) fn result_parts(&mut self, ty: &Type, shape: &Shape, at: Location) -> [String; 2] {
        let made = graphs::put_together(self.lowered, self.names, self.module, ("temp0", ty, at));
        let made = self.piece.expression(made);
        [connection(ty, shape), made]
    }

    /// TIME-1, TIME-9. A part of an input, read or asked where it is needed.
    pub(super) fn part(&mut self, of: &Part, value: &Value, depth: usize) -> String {
        let at = value.at;
        let binding = &self.bindings[of.root];
        let ty = &binding.ty;
        if let ([Step::Key(key)], Some(Keyed::Dict(key_ty, _))) =
            (of.path.as_slice(), Keyed::of(ty))
        {
            return self.entry(of, (&**key, key_ty), at, depth);
        }
        // TYPE-9. A part of an `atomic` is a part of the one value it holds.
        let held = match ty {
            Type::Atomic(whole) => Some(&**whole),
            _ => None,
        };
        let Some(mut shape) = self.shape(held.unwrap_or(ty)) else {
            let what = format!("a part of the input `{}` of the type `{ty}`", binding.name);
            return self.missing(at, what);
        };
        let atomic = held.is_some();
        let view = self.view(of.root).to_owned();
        let mut place = if atomic {
            "temp3".to_owned()
        } else {
            view.clone()
        };
        for step in &of.path {
            shape = match (shape, step) {
                (Shape::Members(mut members), Step::Member(nth)) if *nth < members.len() => {
                    place.push_str(&member(*nth));
                    members.swap_remove(*nth)
                }
                (Shape::List(element, _), Step::Position(index)) if !atomic => {
                    // TIME-9. A question of an element that is not there has no
                    // answer that this target writes.
                    if of.asks.is_some() && !literal(index) {
                        return self.missing(at, "a question of a part at a computed index");
                    }
                    // EXPR-7. An index outside the list fails the read.
                    let index = self.value(index, depth);
                    let found = format!("{PATH}::position(&{place}, {index})");
                    place = self.take(found, "value.index_out_of_range", at);
                    *element
                }
                _ => return self.missing(at, "this part of an input"),
            };
        }
        let method = match of.asks {
            None => {
                if !matches!(shape, Shape::Leaf(_)) {
                    return self.missing(at, "a read of a part that has parts itself");
                }
                // ERR-14. A part without a value fails the read.
                let read = if atomic {
                    format!("{view}.value().map(|temp3| {place}.clone())")
                } else {
                    format!("{place}.value().cloned()")
                };
                return self.take(read, "value.unset_read", at);
            }
            Some(_) if atomic => return self.missing(at, "a question of a part of an `atomic`"),
            Some(EndpointOperation::Valid) => "valid",
            Some(EndpointOperation::AllValid) => "all_valid",
            Some(EndpointOperation::Modified) => "modified",
            Some(asked) => {
                let what = format!("the `{}` endpoint question of a part", asked.name());
                return self.missing(at, what);
            }
        };
        format!("{PATH}::{method}(&{place})")
    }

    /// Whether the result of the node is a composite, or an `atomic` one.
    pub(super) fn publishes_parts(&self) -> bool {
        let output = self.node.and_then(|node| node.output.as_ref());
        output.is_some_and(|output| match &output.ty {
            Type::Atomic(whole) => self.shape(whole).is_some(),
            ty => self.shape(ty).is_some(),
        })
    }

    /// Whether `value` can be written in the engine's form of a composite: one that
    /// is put together, or read whole, on each path that gives a value.
    pub(super) fn composes(&self, value: &Value) -> bool {
        match &value.kind {
            ValueKind::If(arms, _) => arms.otherwise.is_some(),
            ValueKind::Do(..) | ValueKind::Read(_) => true,
            ValueKind::Typed(_) => value.make.is_some(),
            _ => false,
        }
    }

    /// TYPE-9. The whole of `local` in the engine's form, for a result. Only an
    /// `atomic` holds that.
    pub(super) fn whole(&mut self, local: LocalId, at: Location) -> String {
        let binding = &self.bindings[local];
        if !matches!(binding.role, Role::Input | Role::Out) {
            let what = format!("the local `{}` as a result with parts", binding.name);
            return self.missing(at, what);
        }
        if !matches!(binding.ty, Type::Atomic(_)) {
            return self.read(local, at);
        }
        let read = format!("{}.value().cloned()", self.view(local));
        self.take(read, "value.unset_read", at)
    }

    /// TIME-1, TYPE-9. A read of the whole of `local`, an input or the result, as an
    /// ordinary value. An `atomic` list of scalars gives a list, as a window does. No
    /// other composite has a form in a local. `None` where it has no parts.
    pub(super) fn read_composite(&mut self, local: LocalId, at: Location) -> Option<String> {
        let binding = &self.bindings[local];
        let shape = match &binding.ty {
            Type::Atomic(whole) => self.shape(whole),
            ty => self.shape(ty),
        }?;
        if let (Type::Atomic(_), Shape::List(element, _)) = (&binding.ty, &shape)
            && matches!(**element, Shape::Leaf(_))
        {
            let read = format!("{}.value().map(|temp3| temp3.0.to_vec())", self.view(local));
            return Some(self.take(read, "value.unset_read", at));
        }
        let what = match binding.role {
            Role::Out => "a read of the whole of the result".to_owned(),
            _ => format!("a read of the whole of the input `{}`", binding.name),
        };
        Some(self.missing(at, what))
    }

    /// EXPR-9. A list of scalars put together as an ordinary value. No other
    /// composite has a form outside a result.
    pub(super) fn make_list(&mut self, make: &Make, value: &Value, depth: usize) -> String {
        let element = match self.shape(&value.ty) {
            Some(Shape::List(element, _)) => match *element {
                Shape::Leaf(ty) => Some(ty),
                _ => None,
            },
            // TYPE-10. One that grows has no shape.
            _ => match Repr::of(&value.ty) {
                Some(Repr::Elements(ty)) => Some(ty),
                _ => None,
            },
        };
        let Some(ty) = element else {
            let what = format!("a value of the type `{}` outside a result", value.ty);
            return self.missing(value.at, what);
        };
        // EXPR-2. The entries of a list are written in the order of its positions.
        let entries: Vec<_> = make
            .parts
            .iter()
            .map(|(_, part)| self.fitted(part, Some(Repr::Scalar(ty)), depth))
            .collect();
        format!("::std::vec::Vec::<{ty}>::from([{}])", entries.join(", "))
    }

    /// TYPE-5, EXPR-2. A composite put together for a result, its parts evaluated
    /// in the order written.
    pub(super) fn make(&mut self, make: &Make, value: &Value, depth: usize) -> String {
        let parts: Vec<_> = match self.shape(&value.ty) {
            Some(Shape::Members(members)) => members,
            Some(Shape::List(element, length)) => vec![*element; length],
            _ => {
                let what = format!("a value of the type `{}`", value.ty);
                return self.missing(value.at, what);
            }
        };
        let mut text = String::from("{ ");
        for (place, part) in &make.parts {
            let Some(shape) = parts.get(*place) else {
                return self.missing(part.at, "this part of a value");
            };
            let repr = match shape {
                Shape::Leaf(ty) => Repr::Scalar(ty),
                _ => Repr::Composite,
            };
            let from = self.fitted(part, Some(repr), depth);
            let _ = write!(text, "let temp{}: {} = {from}; ", place + 3, shape.value());
        }
        let parts = (0..parts.len()).map(|place| format!("temp{}", place + 3));
        let made = match value.ty {
            Type::List { .. } => {
                format!("{PATH}::Row([{}])", parts.collect::<Vec<_>>().join(", "))
            }
            _ => together(parts),
        };
        text + &made + " }"
    }

    /// TIME-7. What the output is written with, for the value `written` that is
    /// published: its parts where the result has some.
    pub(super) fn written(&mut self, value: &Value, written: String) -> String {
        let Some(output) = self.node.and_then(|node| node.output.as_ref()) else {
            return written;
        };
        let shape = self.shape(&output.ty);
        if shape.is_none() {
            return written;
        }
        // TIME-9a. A value of another struct would lose its own fields here.
        if self.shape(&value.ty) != shape {
            let what = format!("a value of the type `{}` as the result", value.ty);
            return self.missing(value.at, what);
        }
        format!("{PATH}::InPlace::of({written})")
    }

    /// CTRL-12, CTRL-17. The head of a loop over the fixed list that an input is,
    /// whose elements are scalars: `for` with the binding of `name`. `None` for any
    /// other sequence.
    pub(super) fn each_part(&mut self, over: &Value, name: &str, tab: &str) -> Option<String> {
        let (ValueKind::Read(local) | ValueKind::Proved(local)) = over.kind else {
            return None;
        };
        let Shape::List(element, _) = self.composite(local)? else {
            return None;
        };
        let Shape::Leaf(ty) = *element else {
            return None;
        };
        let view = self.view(local).to_owned();
        let read = self.take("temp3.value().cloned()".into(), "value.unset_read", over.at);
        Some(format!(
            "{tab}for temp3 in {view} {{\n{tab}    let {name}: {ty} = {read};\n"
        ))
    }
}

/// The type of a connection of the composite `ty`.
fn connection(ty: &Type, shape: &Shape) -> String {
    match ty {
        Type::Named { .. } => graphs::STRUCT_WIRE.to_owned(),
        _ => shape.wires(),
    }
}

/// Whether `index` is written out.
fn literal(index: &Value) -> bool {
    matches!(
        index.kind,
        ValueKind::Literal(Constant::Written(Literal::Int(_)))
    )
}
