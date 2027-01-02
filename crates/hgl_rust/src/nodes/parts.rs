//! Rust for the parts of a struct, a tuple or a fixed list in a node (TYPE-5): a
//! read or a question of a part of an input (TIME-1, TIME-9), a value put together
//! (EXPR-8, EXPR-9), and a loop over a list (CTRL-12).
//!
//! A node has a view of each part of an input, and reads a part through that view
//! alone. Writes to a fixed output share one evaluation (TIME-7). The entry
//! of a dictionary has such views too, and its parts are read
//! and written alone (`entries`).

use std::fmt::Write as _;

use hgl_analyser::hir::{EndpointOperation, LocalId, Value as Literal};
use hgl_analyser::{PartEqualities, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{Collection, Constant, Endless, Make, Part, Source, Step, Value, ValueKind};
use hgl_lower::nodes::{Input, Role};
use hgl_lower::types::fields_of;

use super::repr::Repr;
use super::{EXITS, Writer, ordinary_type};
use crate::collections::Keyed;
use crate::composites::{
    Held as Lies, PATH, Shape, atomic_type, converts, member, nullable_shape, or_null, together,
};
use crate::graphs;
use crate::reasons;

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

/// What holds the parent of a nullable part while that is read. Its number is above those of
/// the indices on the way, one for each step of a path that is no deeper than a shape.
const PARENT: &str = "temp100";

/// How a node has the composite that a part is read of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    /// By a view of each part.
    Views,
    /// As an ordinary value, in a local or a cell.
    Plain,
}

/// A part that a read or a question names.
struct Found {
    held: Held,
    /// The Rust that leads to it.
    place: String,
    /// That of the read of a nullable part, which asks the parent too (TIME-9).
    optional: Option<String>,
    shape: Shape,
}

impl Writer<'_> {
    /// The shape of `ty`, where that has parts.
    pub(super) fn shape(&self, ty: &Type) -> Option<Shape> {
        Shape::of(self.lowered.program, ty)
    }

    /// That of a value of `ty` that is read and written whole.
    fn whole_shape(&self, ty: &Type) -> Option<Shape> {
        Shape::whole(self.lowered.program, ty)
    }

    /// TYPE-9, TYPE-11. The shape of the part `of` of an input or of the result. `None` for a
    /// part of an ordinary value, and where there is none.
    pub(super) fn part_shape(&self, of: &Part) -> Option<Shape> {
        if let Some(window) = self.held_window(of.root) {
            return of.path.is_empty().then_some(window);
        }
        let root = &self.bindings[of.root];
        if !matches!(root.role, Role::Input | Role::Out) {
            return None;
        }
        let (mut shape, path) = match (of.path.as_slice(), self.entries(&root.ty)) {
            ([Step::Key(_), path @ ..], Some(entries)) => (entries.shape, path),
            (path, _) => (self.shape(&root.ty)?, path),
        };
        for step in path {
            shape = match (shape, step) {
                (Shape::Members(mut members), Step::Member(nth)) if *nth < members.len() => {
                    members.swap_remove(*nth)
                }
                (Shape::List(element, _), Step::Position(_)) => *element,
                _ => return None,
            };
        }
        Some(shape)
    }

    /// The Rust that leads to the view of the part `of`. `None` where it is declined.
    pub(super) fn part_place(&mut self, of: &Part, at: Location, depth: usize) -> Option<String> {
        self.found(of, at, depth).map(|found| found.place)
    }

    /// A fixed result whose leaves support changes (TIME-7).
    pub(super) fn edited(&self) -> Option<Shape> {
        self.shape(&self.node?.output.as_ref()?.ty)
            .filter(Shape::is_kept)
    }

    /// TIME-7, END-11. Evaluate the entire change before borrowing the output.
    pub(super) fn edit(
        &mut self,
        shape: &Shape,
        path: &[Step],
        value: Option<&Value>,
        at: Location,
        depth: usize,
    ) -> String {
        let mut text = String::from("{\n");
        if let Some(change) = self.part_change(shape, path, value, at, depth, &mut text) {
            let call = if value.is_some() {
                let site = crate::program::place(self.lowered, self.module, at);
                format!("publish({change}, {site})?")
            } else {
                format!("clear({change})")
            };
            let tab = super::indent(depth + 1);
            let _ = writeln!(text, "{tab}temp0.{call};");
            if shape.timed() {
                let _ = writeln!(text, "{tab}{EXITS}");
            }
            text.push_str(&super::indent(depth));
        }
        text.push('}');
        text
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
        if let Some(shape) = nullable_shape(self.lowered.program, &input.ty) {
            let given = (name.as_str(), &input.ty, at);
            let apart = graphs::given_apart(self.lowered, self.names, self.module, given);
            let apart = self.piece.expression(apart);
            // The null is the first leaf, and the parts of the V come after it.
            let null = format!("{name}.first.node()");
            let leaves = shape.leaves().into_iter();
            let leaves = leaves.map(|leaf| format!("{name}.rest{leaf}.node()"));
            return Port {
                parameter: graphs::STRUCT_WIRE.to_owned(),
                ty: format!("{PATH}::Group<{}>", or_null(&shape.places())),
                apart: Some(apart),
                endpoints: std::iter::once(null).chain(leaves).collect(),
            };
        }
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

    /// TIME-1, TIME-9. A part of an input, of `out` or of the value in a
    /// local, read or asked where it is needed. `composite` says that one with parts of
    /// its own is wanted in the engine's form. A read through a nullable fails first where
    /// that holds a null.
    pub(super) fn part(
        &mut self,
        of: &Part,
        value: &Value,
        composite: bool,
        depth: usize,
    ) -> String {
        let guard = self.null_guard(of, value.at);
        let part = self.part_held(of, value, composite, depth);
        if guard.is_empty() {
            part
        } else {
            format!("{{ {guard}{part} }}")
        }
    }

    /// The same for a nullable that holds no null.
    fn part_held(&mut self, of: &Part, value: &Value, composite: bool, depth: usize) -> String {
        let at = value.at;
        let root = self.part_root(of);
        if of.nullable && self.bindings[of.root].role == Role::Out {
            return self.missing_for(at, &reasons::OUTPUT_PART, None);
        }
        if of.asks == Some(EndpointOperation::Invalidate) {
            let Some(shape) = self.edited() else {
                return self.missing_for(at, &reasons::OUTPUT_INVALIDATE, None);
            };
            return self.edit(&shape, &of.path, None, at, depth);
        }
        if let [Step::Key(key)] = of.path.as_slice() {
            let key_ty = match Keyed::of(self.lowered.program, &root) {
                Some(Keyed::Dict(key_ty, _)) => Some(key_ty),
                // These two ask each part of the entry.
                _ if matches!(of.asks, None | Some(EndpointOperation::AllValid)) => None,
                _ => self.entries(&root).map(|entries| entries.key),
            };
            if let Some(key_ty) = key_ty {
                return self.entry(of, (&**key, key_ty), at, depth);
            }
        }
        if let [Step::Position(index)] = of.path.as_slice()
            && self.endpoint(of.root)
            && matches!(Keyed::of(self.lowered.program, &root), Some(Keyed::List(_)))
        {
            return self.position(of, index, at, depth);
        }
        if let Type::Atomic(whole) = &self.bindings[of.root].ty
            && !self.plain(of.root)
        {
            return self.atomic_part(of, whole, value, composite, depth);
        }
        let found = self.found(of, at, depth);
        let Some(Found {
            held,
            place,
            optional,
            shape,
        }) = found
        else {
            return String::new();
        };
        let method = match of.asks {
            None if shape.is_leaf() => {
                // ERR-14. A part without a value fails the read.
                let read = match (held, optional) {
                    (Held::Plain, _) => return format!("{place}.clone()"),
                    (Held::Views, Some(read)) => read,
                    (Held::Views, None) => format!("{place}.value().cloned()"),
                };
                return self.take(read, "value.unset_read", at);
            }
            // TYPE-11, ERR-14. A window is read as the list that it holds.
            None if matches!(shape, Shape::Rolling(..)) => {
                return match held {
                    Held::Plain => format!("{place}.clone()"),
                    Held::Views => self.window_values(&place, at),
                };
            }
            None if shape.holds_window() && self.converts(&value.ty) => {
                return self.missing_for(at, &reasons::PART_WINDOW_READ, None);
            }
            None => {
                // TIME-1. The read of a composite takes each of its parts.
                let read = match held {
                    Held::Plain => format!("{place}.clone()"),
                    Held::Views if shape.is_kept() => {
                        let read = format!("{}::read(&{place})", shape.entry_parts());
                        self.take(read, "value.unset_read", at)
                    }
                    _ => return self.missing_for(at, &reasons::PART_READ, None),
                };
                return match shape {
                    _ if composite || self.one_form(&value.ty) => read,
                    shape if shape.is_leaf_list() => format!("({read}).0.to_vec()"),
                    _ if self.converts(&value.ty) => self.to_ordinary(&value.ty, read),
                    _ => self.missing_for(at, &reasons::PART_READ, None),
                };
            }
            Some(_) if held != Held::Views => {
                return self.missing_for(at, &reasons::PART_LOCAL_QUESTION, None);
            }
            Some(EndpointOperation::Valid) => "valid",
            Some(EndpointOperation::AllValid) => "all_valid",
            Some(EndpointOperation::Modified) => "modified",
            Some(asked) => {
                return self.missing_for(at, &reasons::PART_QUESTION, Some(asked.name()));
            }
        };
        format!("{PATH}::{method}(&{place})")
    }

    /// The Rust that leads to the part `of`. `None` where it is declined.
    fn found(&mut self, of: &Part, at: Location, depth: usize) -> Option<Found> {
        if let Some(shape) = self.held_window(of.root).filter(|_| of.path.is_empty()) {
            return Some(Found {
                held: Held::Views,
                place: self.locals[of.root].clone(),
                optional: None,
                shape,
            });
        }
        let bindings = self.bindings;
        let binding = &bindings[of.root];
        let ty = &self.part_root(of);
        let mut view = if self.plain(of.root) {
            self.name(of.root)
        } else {
            self.view(of.root).to_owned()
        };
        // TYPE-9. The parts of the V come after the null.
        if of.nullable && self.null_shape(of.root).is_some() {
            view.push_str(".rest");
        }
        let entries = self.entries(ty);
        let (held, mut place, mut shape, path) =
            if let ([Step::Key(key), path @ ..], Some(entries)) = (of.path.as_slice(), entries) {
                // END-8. The parts of a key that is not there have no value.
                let key = self.fitted(key, Some(&Repr::Scalar(entries.key)), depth);
                let place = if binding.role == Role::Out {
                    format!("{view}.parts(&({key}))")
                } else {
                    format!("{view}.parts({key})")
                };
                (Held::Views, place, entries.shape, path)
            } else {
                let (held, place, whole) = match ty {
                    _ if self.plain(of.root) => (Held::Plain, view, ty),
                    _ if binding.role == Role::Out => {
                        if self.edited().is_none() {
                            self.decline_for(at, &reasons::OUTPUT_PART, None);
                            return None;
                        }
                        (Held::Views, format!("{view}.parts()"), ty)
                    }
                    _ => (Held::Views, view, ty),
                };
                let shape = self.shape(whole);
                // A list of scalars in a local is an ordinary one.
                let shape = shape.filter(|_| held != Held::Plain || self.through_engine(of));
                let Some(shape) = shape else {
                    let role = if held == Held::Plain {
                        "local"
                    } else {
                        "input"
                    };
                    let name = &binding.name;
                    let whole = format!("{role} `{name}` of the type `{ty}`");
                    self.decline_for(at, &reasons::PART_TYPE, Some(&whole));
                    return None;
                };
                (held, place, shape, of.path.as_slice())
            };
        // EXPR-2, TIME-7. A selector can itself write out. Check each
        // position in path order before borrowing any of the output views.
        let fixed_out = binding.role == Role::Out && self.edited().is_some();
        let mut selectors = String::new();
        let mut parent = String::new();
        // The last step, from a parent that `PARENT` holds.
        let mut last = String::new();
        for (nth, step) in path.iter().enumerate() {
            parent.clone_from(&place);
            shape = match (shape, step) {
                (Shape::Members(mut members), Step::Member(nth)) if *nth < members.len() => {
                    place.push_str(&member(*nth));
                    last = format!("{PARENT}{}", member(*nth));
                    members.swap_remove(*nth)
                }
                (Shape::List(element, length), Step::Position(index)) => {
                    // TIME-9. A question of an element that is not there has no
                    // answer that this target writes.
                    if of.asks.is_some() && !literal(index) {
                        self.decline_for(at, &reasons::PART_INDEX_QUESTION, None);
                        return None;
                    }
                    // EXPR-7. An index outside the list fails the read.
                    let index = self.value(index, depth);
                    place = if held == Held::Plain || fixed_out {
                        let found = format!("{PATH}::place_of({length}, {index})");
                        let found = self.take(found, "value.index_out_of_range", at);
                        if fixed_out {
                            let slot = nth + 5;
                            let _ = write!(selectors, "let temp{slot}: usize = {found}; ");
                            last = format!("{PARENT}[temp{slot}]");
                            format!("{place}[temp{slot}]")
                        } else {
                            format!("{place}.0[{found}]")
                        }
                    } else {
                        let found = |of: &str| {
                            let found = format!("{PATH}::position(&{of}, {index})");
                            self.take(found, "value.index_out_of_range", at)
                        };
                        last = found(PARENT);
                        found(&place)
                    };
                    *element
                }
                _ => {
                    self.decline_for(at, &reasons::INPUT_PART, None);
                    return None;
                }
            };
        }
        let mut optional = None;
        // TIME-1, TIME-9. Only a guard makes a null of a part that is not valid. Without one
        // the read fails, also where the parent is all valid as it runs.
        let admitted = of.admitted && of.asks.is_none();
        if matches!(shape, Shape::Nullable(_)) && held == Held::Views && admitted {
            // EXPR-2. The way to the parent can have a key or an index that changes a value.
            optional = Some(format!(
                "{{ {selectors}let {PARENT} = {parent}; {PATH}::optional(&{PARENT}, {last}) }}"
            ));
        }
        if !selectors.is_empty() {
            place = format!("{{ {selectors}{place} }}");
        }
        Some(Found {
            held,
            place,
            optional,
            shape,
        })
    }

    /// TYPE-9. A part of the one value that `of` names in an `atomic` of `whole`, as
    /// `value` has it.
    fn atomic_part(
        &mut self,
        of: &Part,
        whole: &Type,
        value: &Value,
        composite: bool,
        depth: usize,
    ) -> String {
        let at = value.at;
        if of.asks.is_some() {
            return self.missing_for(at, &reasons::ATOMIC_QUESTION, None);
        }
        let program = self.lowered.program;
        let Some((_, lies)) = atomic_type(program, whole) else {
            return self.missing_for(at, &reasons::ATOMIC_TYPE, Some(&whole.to_string()));
        };
        let mut place = String::from("temp3");
        let mut ty = whole.clone();
        let mut indices = String::new();
        for (nth, step) in of.path.iter().enumerate() {
            let part = match (step, &ty) {
                (Step::Member(nth), Type::Tuple(positions)) => {
                    place.push_str(&member(*nth));
                    positions.get(*nth).cloned()
                }
                (Step::Member(nth), ty) => {
                    place.push_str(&member(*nth));
                    let fields = fields_of(program, ty).unwrap_or_default();
                    let mut fields = fields.into_iter();
                    fields
                        .nth(*nth)
                        .map(|(_, ty)| program.equality_field_type(&ty))
                }
                (Step::Position(index), Type::List { element, .. }) => {
                    // EXPR-7. An index outside the list fails the read.
                    let row = if lies == Lies::Engine { ".0" } else { "" };
                    let index = self.value(index, depth);
                    let found = format!("{PATH}::place_of({place}{row}.len(), {index})");
                    let found = self.take(found, "value.index_out_of_range", at);
                    let slot = nth + 4;
                    let _ = write!(indices, "let temp{slot}: usize = {found}; ");
                    let _ = write!(place, "{row}[temp{slot}]");
                    Some((**element).clone())
                }
                _ => None,
            };
            let Some(part) = part else {
                return self.missing_for(at, &reasons::ATOMIC_PART, None);
            };
            ty = part;
        }
        let view = self.view(of.root).to_owned();
        let read = if indices.is_empty() {
            let read = format!("{view}.value().map(|temp3| {place}.clone())");
            self.take(read, "value.unset_read", at)
        } else {
            let held = self.take(format!("{view}.value()"), "value.unset_read", at);
            format!("{{ let temp3 = {held}; {indices}{place}.clone() }}")
        };
        let shape = self.whole_shape(&ty);
        match (lies, shape) {
            (Lies::Engine, Some(_)) if composite => read,
            (Lies::Engine, Some(shape)) if shape.is_leaf_list() => {
                format!("({read}).0.to_vec()")
            }
            (Lies::Engine, Some(_)) if self.one_form(&ty) => read,
            (Lies::Engine, Some(_)) if self.converts(&ty) => self.to_ordinary(&ty, read),
            (Lies::Engine, Some(_)) => self.missing_for(at, &reasons::PART_READ, None),
            (Lies::Ordinary, Some(shape)) if composite => {
                format!("{PATH}::engine::<{}, _>({read})", shape.value())
            }
            // A node has no local in the ordinary form of some tuples and lists.
            _ if ordinary_type(program, &ty) == self.repr(&ty).map(|repr| repr.text()) => read,
            _ => self.missing_for(at, &reasons::PART_READ, None),
        }
    }

    /// Whether a value of `ty`, a composite or a dictionary of some, has another form in an
    /// endpoint than in this node's value code.
    pub(super) fn converts(&self, ty: &Type) -> bool {
        let of = match ty {
            Type::Dict { value, .. } if self.entries(ty).is_some() => value,
            ty => ty,
        };
        self.node.is_some() && converts(self.lowered.program, of)
    }

    /// Whether `value`, of a type that converts, is written in the form of the endpoint at
    /// once: it is put together, or an endpoint has it, on each path.
    pub(super) fn engines(&self, value: &Value) -> bool {
        let endpoint = |of: &Part| !self.plain(of.root);
        value.make().is_some()
            || value.part().is_some_and(endpoint)
            || matches!(
                value.kind,
                ValueKind::If(..) | ValueKind::Do(..) | ValueKind::Read(_)
            )
    }

    /// The Rust types of a value of `ty` in an endpoint and in value code, where it
    /// converts. Those of a nullable are each an `Option` of what its V has (TYPE-14).
    fn forms(&self, ty: &Type) -> Option<[String; 2]> {
        if let Type::Nullable(held) = ty {
            let forms = self.forms(held)?;
            return Some(forms.map(|form| format!("::std::option::Option<{form}>")));
        }
        if !self.converts(ty) {
            return None;
        }
        let program = self.lowered.program;
        // TYPE-10. Convert the values in the endpoint sequence before building an
        // index on read, and after dropping it on publication.
        if let Type::Dict { value, .. } = ty {
            let value = ordinary_type(program, value)?;
            return Some(self.entries(ty)?.sequences(&value));
        }
        Some([self.shape(ty)?.value(), ordinary_type(program, ty)?])
    }

    /// `value`, of the type `ty` and in the form of an endpoint, as value code has it.
    pub(super) fn to_ordinary(&self, ty: &Type, value: String) -> String {
        match self.forms(ty) {
            Some([engine, plain]) => format!("{PATH}::ordinary::<{engine}, {plain}>({value})"),
            None => value,
        }
    }

    /// The other way.
    pub(super) fn to_engine(&self, ty: &Type, value: String) -> String {
        if let Some(Shape::List(element, length)) = self.shape(ty)
            && element.is_leaf()
        {
            return format!("{PATH}::row::<{}, {length}>(&{value})", element.value());
        }
        let value = if matches!(ty, Type::Dict { .. }) {
            format!("({value}).into_vec()")
        } else {
            value
        };
        match self.forms(ty) {
            Some([engine, plain]) => format!("{PATH}::engine::<{engine}, {plain}>({value})"),
            None => value,
        }
    }

    /// TYPE-5, TYPE-10. The same for a field default, which is ordinary value code. A node
    /// keeps a tuple or a list of no more than tuples, lists and scalars in the engine's form,
    /// so [`Self::to_engine`] leaves those as they are. A default has each of them in a `Vec`.
    pub(super) fn default_to_engine(&self, ty: &Type, value: String) -> String {
        let plain = ordinary_type(self.lowered.program, ty);
        match (self.shape(ty), plain) {
            (Some(shape), Some(plain)) if !shape.is_leaf_list() && shape.value() != plain => {
                format!("{PATH}::engine::<{}, {plain}>({value})", shape.value())
            }
            _ => self.to_engine(ty, value),
        }
    }

    /// TIME-7. The part of an input that `value` names, where that has parts itself: an
    /// input passed on, as far as the place that it is written to has its type.
    pub(super) fn passed_part<'v>(&self, value: &'v Value) -> Option<&'v Part> {
        let of = value.part()?;
        let named = of.asks.is_none();
        // TYPE-9. One of an `atomic` is a value of its own.
        let root = &self.bindings[of.root];
        let input = root.role == Role::Input && !matches!(root.ty, Type::Atomic(_));
        (named && input && self.shape(&value.ty).is_some()).then_some(of)
    }

    /// The views of the part `of` of an input, which has parts itself. `None` where it
    /// is declined.
    pub(super) fn part_views(&mut self, of: &Part, at: Location, depth: usize) -> Option<String> {
        let Found {
            held, place, shape, ..
        } = self.found(of, at, depth)?;
        if held == Held::Views && shape.is_kept() {
            return Some(place);
        }
        self.decline_for(at, &reasons::PART_PASSED_ON, None);
        None
    }

    /// Whether the result of the node is a composite, or an `atomic` one.
    pub(super) fn publishes_parts(&self) -> bool {
        let output = self.node.and_then(|node| node.output.as_ref());
        output.is_some_and(|output| match &output.ty {
            Type::Atomic(whole) => self.whole_shape(whole).is_some(),
            Type::RollingWindow { value, .. } => {
                matches!(self.whole_shape(value), Some(Shape::Members(_)))
            }
            ty => self.shape(ty).is_some(),
        })
    }

    /// Whether `value` can be written in the engine's form of a composite: one that
    /// is put together, or read whole, on each path that gives a value.
    pub(super) fn composes(&self, value: &Value) -> bool {
        match &value.kind {
            _ if value.make().is_some() || value.part().is_some() => true,
            ValueKind::If(arms, _) => arms.otherwise.is_some(),
            _ if self.converts(&value.ty) => true,
            ValueKind::Do(..) | ValueKind::Read(_) => true,
            // EXPR-7, FN-1. A part of a local and what a function gives.
            ValueKind::Call(_) => self.one_form(&value.ty),
            _ => {
                // END-3. An `atomic` publishes its whole value.
                let received = matches!(value.collection(), Some(Collection::Received(_)));
                (value.member().is_some() || received) && self.one_form(&value.ty)
            }
        }
    }

    /// Whether an ordinary value of `ty` has the engine's form of the composite. One
    /// that holds a fixed list has not: that is a `Vec` in value code.
    pub(super) fn one_form(&self, ty: &Type) -> bool {
        let engines = self.shape(ty).map(|shape| shape.value());
        engines.is_some() && engines == self.repr(ty).map(|repr| repr.text())
    }

    /// Whether the part `of` is read through the engine's form of what it is a part of:
    /// of an endpoint, and of a local that a node holds so.
    pub(super) fn through_engine(&self, of: &Part) -> bool {
        let root = &self.bindings[of.root];
        !self.plain(of.root) || self.repr(&root.ty).is_none() || self.one_form(&root.ty)
    }

    /// TYPE-9. The whole of `local` in the engine's form, for a result. An `atomic`
    /// holds that, and so does a local.
    pub(super) fn whole(&mut self, local: LocalId, at: Location) -> String {
        let binding = &self.bindings[local];
        if self.plain(local) {
            let name = self.name(local);
            match (self.repr(&binding.ty), self.shape(&binding.ty)) {
                (None, _) => return format!("{name}.clone()"),
                _ if self.converts(&binding.ty) => {
                    return self.to_engine(&binding.ty, format!("{name}.clone()"));
                }
                // TYPE-10. A list of a fixed length is an ordinary one in a local.
                (Some(Repr::Elements(ty)), Some(Shape::List(element, length)))
                    if element.is_leaf() =>
                {
                    return format!("{PATH}::row::<{}, {length}>(&{name})", ty.text());
                }
                _ => {}
            }
        }
        if !matches!(binding.role, Role::Input | Role::Out) {
            let held = self.plain(local) || binding.role == Role::Setting;
            if held && self.one_form(&binding.ty) {
                return self.read(local, at);
            }
            return self.missing_for(at, &reasons::LOCAL_RESULT, Some(&binding.name));
        }
        if let Some(shape) = self.shape(&binding.ty).filter(Shape::is_kept) {
            return self.read_parts(local, &shape, at);
        }
        if !matches!(binding.ty, Type::Atomic(_)) {
            return self.read(local, at);
        }
        let read = format!("{}.value().cloned()", self.view(local));
        self.take(read, "value.unset_read", at)
    }

    /// TIME-1. A whole read needs every leaf, including those below a field.
    fn read_parts(&self, local: LocalId, shape: &Shape, at: Location) -> String {
        let view = self.view(local);
        let parts = if self.bindings[local].role == Role::Out {
            ".parts()"
        } else {
            ""
        };
        self.take(
            format!("{}::read(&{view}{parts})", shape.entry_parts()),
            "value.unset_read",
            at,
        )
    }

    /// TIME-1, TYPE-9. A read of the whole of `local`, an input or the result, as an
    /// ordinary value. An `atomic` list of scalars gives a list, as a window does, and an
    /// `atomic` struct or tuple the value it holds. `None` where it has no parts.
    pub(super) fn read_composite(&mut self, local: LocalId, at: Location) -> Option<String> {
        let binding = &self.bindings[local];
        let shape = match &binding.ty {
            Type::Atomic(whole) => match self.whole_shape(whole) {
                Some(shape) => shape,
                None => return self.ordinary_whole(local, whole, at),
            },
            ty => self.shape(ty)?,
        };
        if matches!(binding.ty, Type::Atomic(_)) && shape.is_leaf_list() {
            let read = format!("{}.value().map(|temp3| temp3.0.to_vec())", self.view(local));
            return Some(self.take(read, "value.unset_read", at));
        }
        if let Type::Atomic(whole) = &binding.ty
            && (self.one_form(whole) || self.converts(whole))
        {
            let read = format!("{}.value().cloned()", self.view(local));
            let read = self.take(read, "value.unset_read", at);
            return Some(self.to_ordinary(whole, read));
        }
        let other = shape.holds_window() && self.converts(&binding.ty);
        if !matches!(binding.ty, Type::Atomic(_)) && shape.is_kept() && !other {
            let read = self.read_parts(local, &shape, at);
            if shape.is_leaf_list() {
                return Some(format!("({read}).0.to_vec()"));
            }
            return Some(self.to_ordinary(&binding.ty, read));
        }
        Some(match binding.role {
            Role::Out => self.missing_for(at, &reasons::RESULT_READ, None),
            _ => self.missing_for(at, &reasons::INPUT_READ, Some(&binding.name)),
        })
    }

    /// The same of an `atomic` of `whole` that has no form of the engine's (TYPE-9). `None`
    /// where it is not written at all.
    fn ordinary_whole(&mut self, local: LocalId, whole: &Type, at: Location) -> Option<String> {
        let (text, _) = atomic_type(self.lowered.program, whole)?;
        if self.repr(whole).map(|repr| repr.text()) != Some(text) {
            let name = &self.bindings[local].name;
            return Some(self.missing_for(at, &reasons::INPUT_READ, Some(name)));
        }
        let read = format!("{}.value().cloned()", self.view(local));
        Some(self.take(read, "value.unset_read", at))
    }

    /// TYPE-5, EXPR-2. A composite put together for a result, its parts evaluated
    /// in the order written.
    pub(super) fn make(&mut self, make: &Make, value: &Value, depth: usize) -> String {
        let parts: Vec<_> = match self.shape(&value.ty) {
            Some(Shape::Members(members)) => members,
            Some(Shape::List(element, length)) => vec![*element; length],
            _ => {
                let ty = value.ty.to_string();
                return self.missing_for(value.at, &reasons::MADE_TYPE, Some(&ty));
            }
        };
        let forms: Vec<_> = parts
            .iter()
            .map(|shape| (Repr::part(shape), shape.value()))
            .collect();
        let row = matches!(value.ty, Type::List { .. });
        let assemble = |parts: Vec<String>| {
            if row {
                format!("{PATH}::Row([{}])", parts.join(", "))
            } else {
                together(parts.into_iter())
            }
        };
        self.assembled(make, &forms, assemble, depth)
    }

    /// EXPR-2, TYPE-5. The parts of `make`, each evaluated once in the order written, with the
    /// fields left out after them. Each is bound by its place, and all are then put together by `assemble` in the order of the type. `forms` has
    /// what is expected of each place and its Rust type.
    pub(super) fn assembled(
        &mut self,
        make: &Make,
        forms: &[(Repr, String)],
        assemble: impl FnOnce(Vec<String>) -> String,
        depth: usize,
    ) -> String {
        let mut text = String::from("{ ");
        for (place, part) in &make.parts {
            let Some((repr, ty)) = forms.get(*place) else {
                return self.missing_for(part.at, &reasons::MADE_PART, None);
            };
            let from = self.fitted(part, Some(repr), depth);
            let _ = write!(text, "let temp{}: {ty} = {from}; ", place + 3);
        }
        // TYPE-5, UNIT-7. Then each field left out. A default has a scope of its own.
        for field in &make.left_out {
            let (place, at) = (field.place, field.value.at);
            let Some((repr, ty)) = forms.get(place) else {
                return self.missing_for(at, &reasons::MADE_PART, None);
            };
            if let Some(endless) = field.endless {
                let reason = match endless {
                    Endless::Itself => &reasons::RECURSIVE_DEFAULT,
                    Endless::Count => &reasons::NESTED_DEFAULTS,
                };
                return self.missing_for(at, reason, None);
            }
            // A field that is null for want of a default has nothing written out in it.
            let counted = matches!(field.source, Source::Default(_));
            if counted && !self.defaults.enter() {
                return self.missing_for(at, &reasons::NESTED_DEFAULTS, None);
            }
            let from = self.sourced((&field.value, &field.source), repr, depth);
            if counted {
                self.defaults.leave();
            }
            let _ = write!(text, "let temp{}: {ty} = {from}; ", place + 3);
        }
        let parts = (0..forms.len()).map(|place| format!("temp{}", place + 3));
        text + &assemble(parts.collect()) + " }"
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
            let ty = value.ty.to_string();
            return self.missing_for(value.at, &reasons::RESULT_VALUE_TYPE, Some(&ty));
        }
        // TIME-7. It is published as the change it received, and not whole.
        if self.passed_part(value).is_some() {
            return self.missing_for(value.at, &reasons::RESULT_INPUT_PART, None);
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
pub(super) fn literal(index: &Value) -> bool {
    matches!(
        index.kind,
        ValueKind::Literal(Constant::Written(Literal::Int(_)))
    )
}
