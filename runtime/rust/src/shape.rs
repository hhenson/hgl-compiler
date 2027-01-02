//! The struct that a connection carries while a graph is built (TIME-9a).
//!
//! A graph passes on the connection it is given, so a leaf keeps all its
//! fields under a parameter of its abstract parent. [`StructWire`] is such a
//! connection: a name for each field and the wire that gives it. It makes no
//! node, and nothing of it is left once the graph has its [`Plan`](crate::Plan).
//!
//! [`StructWire::is`] answers here, and not in the compiler, because one graph
//! function takes connections of several structs. The rule is the one that
//! lowering asks too, [`structs::is`].

use std::any::{Any, TypeId};
use std::rc::Rc;

use hgl_value_rules::structs;
pub use hgl_value_rules::structs::UnknownStruct;

use crate::composite::Both;
use crate::memory::Stored;
use crate::piece::{Fault, NodeDesc, Place};
use crate::wiring::{Bring, Connection, NodeId, Reads, Wire, Wiring};
use crate::{Failure, Phase};

/// A struct type as graph construction asks of it (TYPE-3). Two are the same
/// struct where their names are equal, in whatever order each lists its parents.
#[derive(Debug)]
pub struct StructType {
    /// Its identity in the program, generic arguments included.
    pub name: &'static str,
    /// Whether it is an `abstract struct`.
    pub open: bool,
    /// The identities of all it inherits from, at any depth.
    pub parents: &'static [&'static str],
}

impl PartialEq for StructType {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for StructType {}

/// What is done with the wire of a field, by the type that its node gives.
#[derive(Clone, Copy)]
pub struct Within {
    /// Brings it into a branch.
    bring: fn(Bring, &mut Wiring, NodeId) -> NodeId,
    reads: Reads,
}

/// What is done with the wires of a field that is a tuple or a list, by their type.
#[derive(Clone, Copy)]
pub struct Apart {
    bring: fn(Bring, &mut Wiring, &dyn Any) -> Rc<dyn Any>,
    nodes: fn(&dyn Any, &mut dyn FnMut(NodeId, Reads)),
}

/// One field of a [`StructWire`].
#[derive(Clone)]
pub enum StructPart {
    /// The wire of a node, with the type that the node gives.
    Wire(NodeId, TypeId, Within),
    /// A field that is a struct itself.
    Struct(StructWire),
    /// A field that is a tuple or a list of a fixed length: the value of its wires, as
    /// a graph has those of any other.
    Parts(Rc<dyn Any>, Apart),
}

impl StructPart {
    fn parts<C: Connection + 'static>(wires: C) -> Self {
        fn held<C: 'static>(wires: &dyn Any) -> &C {
            wires.downcast_ref().expect("made with these wires")
        }
        let apart = Apart {
            bring: |how, wiring, wires| Rc::new(held::<C>(wires).bring(wiring, how)),
            nodes: |wires, each| held::<C>(wires).nodes(each),
        };
        Self::Parts(Rc::new(wires), apart)
    }
}

impl<C: Connection + 'static, const N: usize> From<[C; N]> for StructPart {
    fn from(wires: [C; N]) -> Self {
        Self::parts(wires)
    }
}

impl<A: Connection + 'static, B: Connection + 'static> From<Both<A, B>> for StructPart {
    fn from(wires: Both<A, B>) -> Self {
        Self::parts(wires)
    }
}

impl<T: Stored> From<Wire<T>> for StructPart {
    fn from(wire: Wire<T>) -> Self {
        let within = Within {
            bring: Bring::wire::<T>,
            reads: Reads::of::<T>(),
        };
        Self::Wire(wire.node(), TypeId::of::<T>(), within)
    }
}

impl From<StructWire> for StructPart {
    fn from(part: StructWire) -> Self {
        Self::Struct(part)
    }
}

/// A connection of a struct or of its nullable. A copy names the same
/// endpoints. The default is the null of a cast that failed (EXPR-34.9).
#[derive(Clone, Default)]
pub struct StructWire {
    held: Option<Held>,
    /// TYPE-9. What says that a nullable holds a null, where its connection can: a wire
    /// with a value while it does. A cast, a field and a write see the struct alone.
    null: Option<Wire<bool>>,
}

#[derive(Clone)]
struct Held {
    ty: &'static StructType,
    parts: Rc<[(&'static str, StructPart)]>,
}

impl StructWire {
    /// A connection of the struct `ty`, put together from its fields (TYPE-5).
    pub fn new(
        ty: &'static StructType,
        parts: impl IntoIterator<Item = (&'static str, StructPart)>,
    ) -> Self {
        Self {
            held: Some(Held {
                ty,
                parts: parts.into_iter().collect(),
            }),
            null: None,
        }
    }

    /// TYPE-9. The same connection of a nullable, which holds a null while `null` has a
    /// value.
    #[must_use]
    pub fn with_null(self, null: Wire<bool>) -> Self {
        Self {
            null: Some(null),
            ..self
        }
    }

    /// TYPE-9. The wire that has a value while this holds a null. That of a connection
    /// which never does never ticks. It is the same one each time, so that two equal calls of
    /// a node that takes the nullable are one (FN-3).
    pub fn null_or_silent(&self, wiring: &mut Wiring) -> Wire<bool> {
        self.null.unwrap_or_else(|| wiring.shared_silent())
    }

    /// EXPR-34.9: whether there is a struct, asked once as the graph is built.
    pub fn present(&self) -> bool {
        self.held.is_some()
    }

    /// EXPR-34.8: whether the struct is `target` or inherits from it. An
    /// abstract one can still prove its own parents.
    pub fn is(&self, target: &StructType) -> Result<bool, UnknownStruct> {
        let Some(Held { ty, .. }) = self.held else {
            return Ok(false);
        };
        structs::is(
            ty,
            target,
            |ty, parent| ty.parents.contains(&parent.name),
            |ty| ty.open,
        )
    }

    /// `self is target` at `at` (EXPR-34.8). An open answer fails the build of
    /// the graph (`struct.unknown`), and is false.
    pub fn holds(&self, wiring: &mut Wiring, target: &StructType, at: Place) -> bool {
        self.is(target).unwrap_or_else(|UnknownStruct| {
            wiring.fail(Fault::new(UnknownStruct::CODE, at));
            false
        })
    }

    /// `self as target` at `at` (EXPR-34.9): the same connection, or null.
    #[must_use]
    pub fn cast(self, wiring: &mut Wiring, target: &StructType, at: Place) -> Self {
        if self.holds(wiring, target, at) {
            self
        } else {
            Self::default()
        }
    }

    /// TIME-9: the struct that a child of a nullable is read from. For a null it
    /// is `silent`'s, whose fields never tick, so the child is invalid. A null that is
    /// published stays one.
    #[must_use]
    pub fn or_silent(self, silent: impl FnOnce() -> Self) -> Self {
        if self.present() {
            return self;
        }
        Self {
            null: self.null,
            ..silent()
        }
    }

    /// The field `name`, which gives a `T`. Panics if there is none: the
    /// compiler proves the struct before it reads a field.
    pub fn field<T: Stored>(&self, name: &str) -> Wire<T> {
        match self.part(name) {
            Some(StructPart::Wire(node, ty, _)) if *ty == TypeId::of::<T>() => Wire::of_node(*node),
            _ => panic!("the connection has no field `{name}` of this type"),
        }
    }

    /// TIME-9, CTRL-14. A silent graph result has no fields. Make only the
    /// requested wire, leaving the original struct absent for casts.
    pub fn field_or_silent<T: Stored + Clone + Default>(
        &self,
        name: &str,
        wiring: &mut Wiring,
    ) -> Wire<T> {
        if self.present() {
            self.field(name)
        } else {
            wiring.replay(vec![])
        }
    }

    /// The wires of the field `name`, a tuple or a list of a fixed length. Those of an
    /// absent parent are `silent`'s (TIME-9). Panics as [`field`](Self::field).
    pub fn parts<C: Clone + 'static>(&self, name: &str, silent: impl FnOnce() -> C) -> C {
        let wires = match self.part(name) {
            None if !self.present() => return silent(),
            Some(StructPart::Parts(wires, _)) => wires.downcast_ref::<C>(),
            _ => None,
        };
        match wires {
            Some(wires) => wires.clone(),
            None => panic!("the connection has no field `{name}` of these parts"),
        }
    }

    /// TIME-9. A struct field of an absent parent is itself absent. A present
    /// parent must have the declared field, as for [`field`](Self::field).
    #[must_use]
    pub fn struct_field(&self, name: &str) -> Self {
        match self.part(name) {
            None if !self.present() => Self::default(),
            Some(StructPart::Struct(part)) => part.clone(),
            _ => panic!("the connection has no struct field `{name}`"),
        }
    }

    /// GEN-21c, TIME-9. Replace a field even when a bare return left
    /// its parent absent. At the first absent parent, `silent` builds the
    /// entire declared root, including replay wires for its other fields.
    /// Only the missing subtree is taken from that root. Present ancestors
    /// keep their types and all fields outside the replacement path.
    #[must_use]
    pub fn with_or_silent(
        self,
        path: &[&str],
        part: impl Into<StructPart>,
        silent: impl FnOnce() -> Self,
    ) -> Self {
        let mut parent = &self;
        for (depth, name) in path.iter().enumerate() {
            if !parent.present() {
                let (prefix, rest) = path.split_at(depth);
                let mut missing = silent();
                for field in prefix {
                    missing = missing.struct_field(field);
                }
                let changed = missing.with(rest, part);
                return if prefix.is_empty() {
                    changed
                } else {
                    self.with(prefix, changed)
                };
            }
            if let Some(StructPart::Struct(child)) = parent.part(name) {
                parent = child;
            } else {
                break;
            }
        }
        self.with(path, part)
    }

    /// GEN-21c, GEN-21e.2: this struct with the field that `path` leads to
    /// replaced. The other fields and every leaf on the way stay as they
    /// were. Panics as [`field`](Self::field).
    #[must_use]
    pub fn with(self, path: &[&str], part: impl Into<StructPart>) -> Self {
        let (name, inner) = path.split_first().expect("a write names a field");
        let part = if inner.is_empty() {
            part.into()
        } else {
            self.struct_field(name).with(inner, part).into()
        };
        let mut held = self.held.expect("a write of a struct that is there");
        let mut parts = held.parts.to_vec();
        let place = parts.iter_mut().find(|(field, _)| field == name);
        place.expect("the struct has the field").1 = part;
        held.parts = parts.into();
        Self {
            held: Some(held),
            null: self.null,
        }
    }

    /// The same struct inside a branch, with each field of the leaf that it carries
    /// (CTRL-7, TIME-9a). A null stays one.
    pub(crate) fn brought(&self, wiring: &mut Wiring, how: Bring) -> Self {
        let mut bring = |part: &StructPart| match part {
            StructPart::Wire(node, ty, within) => {
                StructPart::Wire((within.bring)(how, wiring, *node), *ty, *within)
            }
            StructPart::Struct(part) => StructPart::Struct(part.brought(wiring, how)),
            StructPart::Parts(wires, apart) => {
                StructPart::Parts((apart.bring)(how, wiring, &**wires), *apart)
            }
        };
        let held = self.held.as_ref().map(|Held { ty, parts }| {
            let parts = parts.iter().map(|(name, part)| (*name, bring(part)));
            let parts = parts.collect();
            Held { ty, parts }
        });
        let null = self.null.map(|null| null.bring(wiring, how));
        Self { held, null }
    }

    /// Shows the node of each field, at any depth.
    pub(crate) fn each_node(&self, each: &mut dyn FnMut(NodeId, Reads)) {
        if let Some(null) = self.null {
            each(null.node(), Reads::of::<bool>());
        }
        for (_, part) in self.held.iter().flat_map(|held| held.parts.iter()) {
            match part {
                StructPart::Wire(node, _, within) => each(*node, within.reads),
                StructPart::Struct(part) => part.each_node(each),
                StructPart::Parts(wires, apart) => (apart.nodes)(&**wires, each),
            }
        }
    }

    fn part(&self, name: &str) -> Option<&StructPart> {
        let held = self.held.as_ref()?;
        let named = held.parts.iter().find(|(field, _)| *field == name);
        named.map(|(_, part)| part)
    }
}

/// The node that a failure of graph construction names: there is none yet.
const GRAPH: &NodeDesc = &NodeDesc {
    name: "graph",
    at: Place {
        file: file!(),
        line: line!(),
    },
};

impl Wiring {
    /// Keeps the first failure of the graph's construction (TIME-9a.2). The
    /// wiring goes on to its end, and then [`failure`](Self::failure) must be
    /// asked: [`plan`](Self::plan) panics for a graph that failed.
    pub fn fail(&mut self, fault: Fault) {
        if self.fault.is_none() {
            self.fault = Some(fault);
            self.late = self.follows;
        }
    }

    /// The first failure of the graph's construction.
    pub fn failure(&self) -> Option<Failure> {
        self.fault
            .clone()
            .map(|fault| Failure::new(fault, GRAPH, Phase::Build))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPE: StructType = StructType {
        name: "Shape",
        open: true,
        parents: &[],
    };
    const FLAT: StructType = StructType {
        name: "Flat",
        open: true,
        parents: &["Shape"],
    };
    const ROUND: StructType = StructType {
        name: "Round",
        open: false,
        parents: &["Shape"],
    };
    const SQUARE: StructType = StructType {
        name: "Square",
        open: false,
        parents: &["Flat", "Shape"],
    };
    const AT: Place = Place {
        file: "m.hgl",
        line: 7,
    };

    /// EXPR-34.8, TIME-9a.2: rows are the struct held, columns the one asked.
    #[test]
    fn an_abstract_struct_answers_only_for_its_parents() {
        let (yes, no, open) = (Ok(true), Ok(false), Err(UnknownStruct));
        let asked = [&SHAPE, &FLAT, &ROUND, &SQUARE];
        let held: [(&'static StructType, _); 4] = [
            (&SHAPE, [yes, open, open, open]),
            (&FLAT, [yes, yes, no, open]),
            (&ROUND, [yes, no, yes, no]),
            (&SQUARE, [yes, yes, no, yes]),
        ];
        for (ty, answers) in held {
            let wire = StructWire::new(ty, []);
            assert_eq!(asked.map(|target| wire.is(target)), answers, "{}", ty.name);
        }
        assert_eq!(
            asked.map(|target| StructWire::default().is(target)),
            [no; 4]
        );
    }

    /// EXPR-34.8–9: the name is a struct's identity, and the order of its parents
    /// says nothing.
    #[test]
    fn the_order_of_the_parents_does_not_matter() {
        const TURNED: StructType = StructType {
            parents: &["Shape", "Flat"],
            ..SQUARE
        };
        let mut wiring = Wiring::new();
        for (held, target) in [(&SQUARE, &TURNED), (&TURNED, &SQUARE)] {
            let wire = StructWire::new(held, []);
            assert_eq!(wire.is(target), Ok(true));
            assert!(wire.cast(&mut wiring, target, AT).present());
        }
        assert_eq!(wiring.failure(), None);
    }

    /// EXPR-34.9, GEN-21c, GEN-21e.2: a cast and a write keep the leaf and
    /// the nodes, also of a struct within.
    #[test]
    fn a_cast_and_a_write_keep_every_other_field() {
        const PAIR: StructType = StructType {
            name: "Pair",
            open: false,
            parents: &[],
        };
        let mut wiring = Wiring::new();
        let radius = wiring.replay::<f64>(vec![(0, 2.0)]);
        let other = wiring.replay::<f64>(vec![(0, 3.0)]);
        let round = StructWire::new(&ROUND, [("radius", radius.into())]);
        let cast = round.clone().cast(&mut wiring, &ROUND, AT);
        assert!(cast.field::<f64>("radius").node() == radius.node());
        let pair = StructWire::new(
            &PAIR,
            [("one", round.clone().into()), ("two", round.clone().into())],
        );
        let changed = pair.with(&["two", "radius"], other);
        let read = |field| changed.struct_field(field).field::<f64>("radius").node();
        assert!(read("one") == radius.node() && read("two") == other.node());
        assert_eq!(changed.struct_field("two").is(&ROUND), Ok(true));
        assert!(!round.cast(&mut wiring, &SQUARE, AT).present());
        assert_eq!(wiring.failure(), None);
    }

    /// TIME-9: the fields of a null are a silent struct's, and those of a struct
    /// its own.
    #[test]
    fn a_null_gives_a_silent_struct() {
        let mut wiring = Wiring::new();
        let radius = wiring.replay::<f64>(vec![(0, 2.0)]);
        let round = StructWire::new(&ROUND, [("radius", radius.into())]);
        let kept = round.clone().or_silent(|| unreachable!());
        assert!(kept.field::<f64>("radius").node() == radius.node());
        let null = round.cast(&mut wiring, &SQUARE, AT);
        let silent = wiring.replay::<f64>(vec![]);
        let read = null.or_silent(|| StructWire::new(&ROUND, [("radius", silent.into())]));
        assert!(read.field::<f64>("radius").node() == silent.node());
    }

    /// TYPE-9, FN-3: each use of a struct as its nullable has one and the same wire for the
    /// null, and one that can hold a null has its own.
    #[test]
    fn a_struct_given_for_its_nullable_has_one_silent_null() {
        let mut wiring = Wiring::new();
        let radius = wiring.replay::<f64>(vec![(0, 2.0)]);
        let round = StructWire::new(&ROUND, [("radius", radius.into())]);
        let first = round.null_or_silent(&mut wiring).node();
        assert!(round.clone().null_or_silent(&mut wiring).node() == first);
        let null = wiring.replay::<bool>(vec![(0, true)]);
        let held = round.with_null(null);
        assert!(held.null_or_silent(&mut wiring).node() == null.node());
    }

    /// TYPE-5, TIME-9: a list and a tuple are fields by the value of their wires. A
    /// write replaces one, and an absent struct gives the silent ones.
    #[test]
    fn a_field_can_have_parts() {
        const BOOK: StructType = StructType {
            name: "Book",
            open: false,
            parents: &[],
        };
        let mut wiring = Wiring::new();
        let [one, two, three] = [1, 2, 3].map(|x| wiring.replay::<i64>(vec![(0, x)]));
        let pair = |first, second| Both {
            first,
            rest: Both {
                first: second,
                rest: (),
            },
        };
        let book = StructWire::new(
            &BOOK,
            [
                ("levels", [one, two].into()),
                ("best", pair(one, two).into()),
            ],
        );
        let levels = |book: &StructWire| {
            let wires = book.parts("levels", || unreachable!());
            <[Wire<i64>; 2]>::map(wires, |wire| wire.node())
        };
        assert!(levels(&book) == [one.node(), two.node()]);
        let best: Both<Wire<i64>, Both<Wire<i64>, ()>> = book.parts("best", || unreachable!());
        assert!(best.rest.first.node() == two.node());
        let mut nodes = Vec::new();
        book.each_node(&mut |node, _| nodes.push(node));
        assert!(nodes == [one, two, one, two].map(Wire::node));
        let changed = book.with(&["levels"], [three, two]);
        assert!(levels(&changed) == [three.node(), two.node()]);
        let silent = StructWire::default().parts("levels", || [three; 2]);
        assert!(silent[0].node() == three.node());
    }

    /// TIME-9a.2: the first open answer is the graph's failure.
    #[test]
    fn an_open_answer_fails_the_build_at_its_place() {
        let mut wiring = Wiring::new();
        let shape = StructWire::new(&SHAPE, []);
        assert!(!shape.clone().cast(&mut wiring, &ROUND, AT).present());
        assert!(!shape.holds(&mut wiring, &ROUND, Place { line: 9, ..AT }));
        let failure = wiring.failure().unwrap();
        assert_eq!((failure.code, failure.at), ("struct.unknown", AT));
        assert_eq!(
            failure.to_string(),
            "m.hgl:7: struct.unknown, in build of `graph`"
        );
    }
}
