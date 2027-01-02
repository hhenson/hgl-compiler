//! Rust for the `ref` inputs and the `ref` result of a node (FN-16, TIME-10, END-10). Part
//! of the writer of nodes.
//!
//! ```text
//! ref low: i64            an input `Named<i64>`, of which the body asks the reference alone
//! -> ref i64              an output `Ref<i64>`, and a caller gets what `follow` gives of it
//! return low              temp0.name(low.get()), which samples the reference
//! return price            price is an ordinary input. The node is given its connection once
//!                         more, as `follows_0: Named<i64>`, and keeps that it follows it
//! return items[idx]       the same, with one more input for each position
//! return quote.bid        the same, of the field
//! return book[key]        book is given once more as a `Keyed`, and the engine follows the key
//! ```
//!
//! What is named by a path is followed: where its own designation changes, the node gives
//! the new one on. It wakes for that and runs no handler, so the handlers of such a node
//! run only where an input of the program, or a timer, woke it.

use std::fmt::Write as _;

use hgl_analyser::hir::LocalId;
use hgl_analyser::{Program, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::Value;
use hgl_lower::nodes::{Input, Node};
use hgl_lower::references::follow::{Path, field_path_type};

use super::capabilities::{INPUT_WOKE, TIMER_WOKE};
use super::parts::Port;
use super::repr::Repr;
use super::{CLEARED, Writer, indent};
use crate::collections::Keyed;
use crate::composites::{PATH, member, nullable_scalar};
use crate::graphs::{CMP, single_type, text_payload};
use crate::names;
use crate::program::place;
use crate::roles::MOST_INPUTS;

/// The field of a piece that says which of its followed inputs the result names, by the
/// number of that input from 1. It is 0 where the result names something else, or nothing.
pub(super) const FOLLOWS: &str = "_follows";

/// TYPE-14. A reference to a `T` given where one to a `T?` is asked for.
const OTHER_TYPE: &str = "a designation of an endpoint of another type";

/// A connection that a node is given once more, to name it.
pub(super) struct Followed {
    local: LocalId,
    path: Path,
    /// The name of the view.
    pub(super) name: String,
    /// The type of the input.
    pub(super) ty: String,
    /// The Rust of the connection, in the wiring function.
    pub(super) wire: String,
    /// It is a dictionary, whose entries the engine follows by key.
    pub(super) keyed: bool,
    /// Where it is named first.
    pub(super) at: Location,
}

/// The Rust of the values that a reference can lead to: a scalar, an enum, or a nullable
/// of one that is no text. `None` for any other type.
fn target(program: &Program, ty: &Type) -> Option<String> {
    if let Some(single) = single_type(program, ty) {
        return (single != CMP).then(|| single.to_owned());
    }
    nullable_scalar(program, ty).filter(|_| !text_payload(program, ty))
}

/// The type of an input for a reference to the values `of`.
fn named(of: &str) -> String {
    format!("::hgl_engine::Named<{of}>")
}

impl Writer<'_> {
    /// TIME-10. How the node takes the `ref` parameter `input`, which is at `at`: with an
    /// ordinary connection.
    pub(super) fn reference_input(&mut self, input: &Input, at: Location) -> Port {
        let name = self.locals[input.local].clone();
        let ty = target(self.lowered.program, &input.ty).unwrap_or_else(|| {
            let name = &self.bindings[input.local].name;
            let what = format!("the `ref` input `{name}` of the type `{}`", input.ty);
            self.decline(at, what);
            String::new()
        });
        Port {
            parameter: format!("Wire<{ty}>"),
            ty: named(&ty),
            apart: None,
            endpoints: vec![format!("{name}.node()")],
        }
    }

    /// The values that the `ref` result of the type `ty` leads to.
    pub(super) fn reference_result(&mut self, ty: &Type, at: Location) -> String {
        target(self.lowered.program, ty).unwrap_or_else(|| {
            self.decline(at, format_args!("a `ref` result of the type `{ty}`"));
            String::new()
        })
    }

    /// FN-16. What the node is given once more: an ordinary input, or the parts of one, that
    /// its result can name.
    pub(super) fn follow(&mut self, node: &Node) -> Vec<Followed> {
        let mut followed: Vec<Followed> = Vec::new();
        let Some(result) = node.output.as_ref().filter(|output| output.reference) else {
            return followed;
        };
        // `reference_result` says what is not written of it.
        let Some(result) = target(self.lowered.program, &result.ty) else {
            return followed;
        };
        let program = self.lowered.program;
        for designation in &node.designates {
            let (local, at) = (designation.local, designation.at);
            let binding = &self.bindings[local];
            let wire = &self.locals[local];
            // The wire of each endpoint and its type, or what is not written.
            let found = match &designation.path {
                // TIME-10. The parameter has the reference itself. `reference_input` says
                // where its own type is not written.
                Path::Sample => {
                    if target(self.lowered.program, &binding.ty).is_some_and(|ty| ty != result) {
                        self.decline(at, OTHER_TYPE);
                    }
                    continue;
                }
                _ if node
                    .inputs
                    .iter()
                    .any(|input| input.local == local && input.reference) =>
                {
                    Err("a designation of a part of a `ref` input")
                }
                Path::Whole => Ok((vec![wire.clone()], Some(binding.ty.clone()))),
                Path::Field(members) => {
                    let steps = members.iter().map(|&nth| member(nth));
                    let wire = format!("{wire}{}", steps.collect::<String>());
                    let ty = field_path_type(program, &binding.ty, members);
                    Ok((vec![wire], ty))
                }
                Path::Position { extent, .. } => match (extent, &binding.ty) {
                    (Some(extent), Type::List { element, .. }) => {
                        let wires = (0..*extent).map(|nth| format!("{wire}[{nth}]"));
                        // One more than a node can have is enough to refuse it.
                        Ok((
                            wires.take(MOST_INPUTS + 1).collect(),
                            Some((**element).clone()),
                        ))
                    }
                    _ => Err("a designation of a position of this list"),
                },
                Path::Key(()) => match &binding.ty {
                    Type::Dict { value, .. } => Ok((vec![wire.clone()], Some((**value).clone()))),
                    _ => Err("a designation of an entry of this input"),
                },
                Path::Element(()) => Err("a designation of a position of a list that grows"),
            };
            let (wires, ty) = match found {
                Ok((wires, ty)) => (
                    wires,
                    ty.as_ref().and_then(|ty| target(self.lowered.program, ty)),
                ),
                Err(what) => {
                    self.decline(at, what);
                    continue;
                }
            };
            let Some(ty) = ty.filter(|ty| *ty == result) else {
                self.decline(at, OTHER_TYPE);
                continue;
            };
            let keyed = matches!(designation.path, Path::Key(()));
            let ty = match Keyed::of(self.lowered.program, &binding.ty) {
                Some(Keyed::Dict(key, _)) if keyed => format!("::hgl_engine::Keyed<{key}, {ty}>"),
                _ if keyed => {
                    self.decline(at, "a designation of an entry of this dictionary");
                    continue;
                }
                _ => named(&ty),
            };
            for wire in wires {
                followed.push(Followed {
                    local,
                    path: designation.path.clone(),
                    name: names::followed(followed.len()),
                    ty: ty.clone(),
                    wire,
                    keyed,
                    at,
                });
            }
        }
        // END-5. The engine asks of each input alone whether it woke such a node.
        if let Some(first) = followed.iter().find(|followed| !followed.keyed)
            && node
                .inputs
                .iter()
                .any(|input| input.switched || input.paused)
        {
            let at = first.at;
            self.decline(at, "a designated input beside one that is switched");
        }
        followed
    }

    /// Whether the node keeps which input its result follows.
    pub(super) fn keeps_path(&self) -> bool {
        self.followed.iter().any(|followed| !followed.keyed)
    }

    /// FN-16: "Readers follow a later rebinding of that endpoint without waking the node for
    /// it". What an evaluation does before its handlers: it gives the new designation of
    /// the input that the result follows on, and ends where nothing else woke it.
    pub(super) fn refresh(&self, node: &Node) -> String {
        let mut text = String::new();
        if !self.keeps_path() {
            return text;
        }
        for (nth, followed) in self.followed.iter().enumerate() {
            if !followed.keyed {
                let (name, number) = (&followed.name, nth + 1);
                let _ = writeln!(
                    text,
                    "            if self.{FOLLOWS} == {number} && {PATH}::Seen::changed(&{name}) \
                     {{ temp0.name({name}.get()); }}"
                );
            }
        }
        let woken = match node.timer {
            Some(_) => format!("{INPUT_WOKE} || {TIMER_WOKE}"),
            None => self.input_woke(node),
        };
        let _ = writeln!(text, "            if !({woken}) {{ return Ok(()); }}");
        text
    }

    /// FN-16, TIME-7. The statement at `at` that names `path` of the input `local`, and
    /// leaves the hook where it `leaves`. An index or a key is evaluated first.
    pub(super) fn designate(
        &mut self,
        (local, path): (LocalId, &Path<Box<Value>>),
        leaves: bool,
        at: Location,
        depth: usize,
    ) -> String {
        let tab = indent(depth);
        // The first of those that stand for the path.
        let same = |kept: &Path| match (path, kept) {
            (Path::Position { .. }, Path::Position { .. })
            | (Path::Key(_), Path::Key(()))
            | (Path::Whole, Path::Whole) => true,
            (Path::Field(members), Path::Field(kept)) => members == kept,
            _ => false,
        };
        let mut places = self.followed.iter().enumerate();
        let found = places.find(|(_, followed)| followed.local == local && same(&followed.path));
        let found = found.map(|(nth, followed)| (nth, followed.name.clone()));
        let mut before = String::new();
        let (number, name) = match (path, found) {
            (Path::Sample, _) => ("0".to_owned(), format!("{}.get()", self.view(local))),
            (Path::Whole | Path::Field(_), Some((nth, name))) => {
                ((nth + 1).to_string(), format!("{name}.get()"))
            }
            (Path::Position { index, .. }, Some((first, _))) => {
                let all: Vec<_> = self
                    .followed
                    .iter()
                    .filter(|followed| followed.local == local && same(&followed.path))
                    .map(|followed| followed.name.clone())
                    .collect();
                // EXPR-7, ERR-17.3. An index outside the list fails where it is written.
                let site = index.at;
                let index = self.value(index, depth);
                let found = format!("{PATH}::place_of({}, {index})", all.len());
                let found = self.take(found, "value.index_out_of_range", site);
                let _ = writeln!(before, "{tab}    let temp3: usize = {found};");
                let arms: String = all
                    .iter()
                    .enumerate()
                    .map(|(nth, name)| format!("{nth} => {name}.get(), "))
                    .collect();
                (
                    format!("{} + temp3 as i64", first + 1),
                    format!("match temp3 {{ {arms}_ => unreachable!() }}"),
                )
            }
            (Path::Key(key), Some((_, name))) => {
                let of = match Keyed::of(self.lowered.program, &self.bindings[local].ty) {
                    Some(Keyed::Dict(key, _)) => Some(Repr::Scalar(key)),
                    _ => None,
                };
                let key = self.fitted(key, of.as_ref(), depth);
                let _ = writeln!(before, "{tab}    let temp3 = {key};");
                ("0".to_owned(), format!("{name}.at(temp3)"))
            }
            // `follow` has declined it.
            _ => return self.missing(at, "a designation of this child"),
        };
        let mut text = format!("{tab}{{\n{before}");
        if self.clears {
            // END-4. It fails at the write, once the selector is evaluated.
            let site = place(self.lowered, self.module, at);
            let _ = writeln!(
                text,
                "{tab}    if {CLEARED}.get() {{ return Err(::hgl_engine::Fault::new(\"value.write_after_invalidate\", {site})); }}"
            );
        }
        if self.keeps_path() {
            let _ = writeln!(text, "{tab}    self.{FOLLOWS} = {number};");
        }
        let _ = writeln!(text, "{tab}    temp0.name({name});");
        if leaves {
            let _ = writeln!(text, "{tab}    return {};", self.leaves);
        }
        let _ = writeln!(text, "{tab}}}");
        text
    }
}
