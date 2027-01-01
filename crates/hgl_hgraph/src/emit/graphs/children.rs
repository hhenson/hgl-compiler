//! Print the child selections and structural ports in a graph run.
//! Lowering chose the selector and put each conversion before its use.

use hgl_analyser::{Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::reasons::{WIRE_CHILD, WIRE_PLACE};
use hgl_lower::statement::Ordinary;
use hgl_lower::wire::shape::IndexSource;
use hgl_lower::wire::{Follow, Member, Operand, Parts, Position, Selector, Unwritten, Wire};

use super::{Emitter, Printer, Scope, WIRING, reasons, runtime};
use crate::emit::given::Given;
use crate::emit::lists::fixed_list;

/// GEN-21e: where a part is in the connection an assignment rebinds.
pub(in crate::emit) enum Slot {
    /// GEN-21c.7: the V of a `V?`, beside its null mark.
    Payload,
    /// A field of a struct or a position of a tuple.
    Field(usize),
    /// A fixed list index and its location for both read and writeback.
    Element {
        /// The C++ of the index, evaluated once already.
        index: String,
        /// ERR-17.3: the optional source location argument of the index.
        site: String,
    },
    /// GEN-21g: the saved key connection and its build-time source set.
    Indexed {
        /// The saved port of the key.
        key: String,
        /// The ordinary key pointer and the source set.
        args: String,
        /// ERR-17.3: the optional index location for a failing write.
        site: String,
        /// The parent schema for an intermediate bracket read.
        collection: Box<Type>,
        /// GEN-21a.2: the type of the saved key connection.
        key_ty: Box<Type>,
        /// The selector's source location.
        at: Location,
    },
}

impl Slot {
    /// The part of the connection `parent` that this is.
    fn read(&self, emitter: &mut Emitter, parent: &str) -> Option<String> {
        let ns = runtime::NAMESPACE;
        Some(match self {
            Self::Payload => format!("::{ns}::held_port({parent})"),
            Self::Field(index) => format!("::{ns}::field_port<{index}>({parent})"),
            // IDX-7: a fixed list has each of its positions from the start.
            Self::Indexed {
                key,
                site,
                collection,
                ..
            } if fixed_list(collection) => {
                format!("::{ns}::element_port({parent}, {key}{site})")
            }
            Self::Indexed {
                key: port,
                args,
                collection,
                key_ty,
                at,
                ..
            } => {
                // GEN-21e.2: descend with the same reader as a bracket expression.
                let (node, _) = match collection.as_ref() {
                    Type::Dict { .. } => emitter.selected_entry(*at, collection, (key_ty, *at)),
                    _ => {
                        let index = Type::Scalar(Scalar::I64);
                        emitter.selected_element(*at, collection, &index, *at)
                    }
                }?;
                format!("::{ns}::indexed_child<{node}>({parent}, {port}, {args})")
            }
            Self::Element { index, site } => {
                format!("::{ns}::element_port({parent}, {index}{site})")
            }
        })
    }

    /// EXPR-15: the connection that is `parent` with this part from `part`.
    fn replaced(self, parent: &str, part: &str) -> String {
        let ns = runtime::NAMESPACE;
        match self {
            Self::Payload => format!("::{ns}::replaced_held({parent}, {part})"),
            Self::Field(index) => format!("::{ns}::replaced_field<{index}>({parent}, {part})"),
            Self::Indexed {
                key, args, site, ..
            } => {
                format!("::{ns}::replaced_index({parent}, {key}, {args}, {part}{site})")
            }
            Self::Element { index, site } => {
                format!("::{ns}::replaced_element({parent}, {index}, {part}{site})")
            }
        }
    }
}

/// TIME-9a.1: reads and writes resolve an ordinary offset the same way.
fn source_name(source: IndexSource) -> &'static str {
    match source {
        IndexSource::Fixed => "fixed",
        IndexSource::Moving => "moving",
        IndexSource::AtBuild => "at_build",
    }
}

impl Printer<'_> {
    /// EXPR-7, TYPE-9: check the target's parent form before taking the
    /// inputs. An unsupported child is diagnosed at the selection.
    pub(super) fn child(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        wire: &Wire,
        parent: &Type,
        of: &Result<Operand, Unwritten>,
        by: &Selector,
    ) -> String {
        let at = wire.at;
        if matches!(parent, Type::List { .. }) && !emitter.list_parent(parent) {
            return emitter.missing_reason(at, &WIRE_CHILD);
        }
        let ns = runtime::NAMESPACE;
        let (key, node, label, key_at, source) = match by {
            // TYPE-9, TIME-9: V's own endpoints, which no node stands before.
            Selector::Payload { save_parent } => {
                // EXPR-34.9: a `let` that holds a cast is the connection
                // itself where a null test proves it.
                if let Some(cast) = super::super::given::held_cast(scope, of) {
                    return format!("{cast}.value()");
                }
                if !super::super::nullables::with_parts(emitter, parent) {
                    return emitter.missing_reason(at, &WIRE_CHILD);
                }
                let port = self.projection_parent(emitter, scope, of);
                // GEN-21e.3: the write back is to the same nullable.
                if *save_parent {
                    let held = Self::hold(emitter, scope, "parent", "auto", port);
                    let child = format!("::{ns}::held_port({held})");
                    self.saved.save(held, Slot::Payload);
                    return child;
                }
                return format!("::{ns}::held_port({port})");
            }
            Selector::Member {
                index,
                ty,
                save_parent,
            } => {
                return emitter
                    .member_port(scope, self, parent, of, *index, ty, at, *save_parent)
                    .unwrap_or_else(|| {
                        let reason = if matches!(parent, Type::Tuple(_))
                            || matches!(parent, Type::Atomic(held) if matches!(**held, Type::Tuple(_)))
                        {
                            &WIRE_CHILD
                        } else {
                            &reasons::FIELD_PORT
                        };
                        emitter.missing_reason(at, reason)
                    });
            }
            // TYPE-9, EXPR-7: the list an atomic holds has no children: a
            // node publishes the element at each whole publication.
            Selector::At { index, .. } if matches!(parent, Type::Atomic(_)) => {
                let Some(element) = emitter.held_element(parent, at) else {
                    return emitter.missing_reason(at, &WIRE_CHILD);
                };
                let mut port = self.projection_parent(emitter, scope, of);
                if wire.sequenced {
                    port = Self::hold(emitter, scope, "list", "auto", port);
                }
                let site = emitter.index_location(&index.value);
                let index = emitter.ordinary(scope, index);
                return format!(
                    "::{ns}::atomic_element<{element}>({WIRING}, {port}, {index}{site})"
                );
            }
            // TYPE-9, GEN-21b.2: nor has the dictionary one holds. A node
            // reads the entry, or a part of it, as the whole or the key ticks.
            Selector::Entry {
                key,
                key_ty,
                at: key_at,
                path,
                ty,
            } => {
                // TIME-9a.2: a key that is a plain abstract struct is read
                // whole, as a lifted call reads one.
                let given = if emitter.plain_abstract(key_ty) {
                    Given::Whole
                } else {
                    Given::AsDeclared
                };
                // TIME-9a: a node's result does not carry the struct of a
                // value, and a key with such a struct inside has no whole
                // value. TYPE-14: the form of a part that may be left out has
                // no place for the null that the value read can hold.
                if emitter.keeps_given(ty)
                    || (given == Given::AsDeclared && emitter.keeps_given(key_ty))
                    || ty.omission_removed() != ty
                    || emitter.temporal_schema_of(parent).is_none()
                {
                    return emitter.missing_reason(at, &WIRE_CHILD);
                }
                let Some(schema) = emitter.temporal_schema(ty, at) else {
                    return "0".into();
                };
                let mut port = self.projection_parent(emitter, scope, of);
                if wire.sequenced && !self.holds(of) {
                    port = Self::hold(emitter, scope, "dictionary", "auto", port);
                }
                let key = self.supply(emitter, scope, key);
                let key = given.wired(emitter, key, *key_at);
                let site = emitter.location_argument(*key_at);
                let path: Vec<_> = path.iter().map(ToString::to_string).collect();
                return format!(
                    "::{ns}::atomic_entry<{schema}, ::std::index_sequence<{}>>({WIRING}, {port}, {key}{site})",
                    path.join(", ")
                );
            }
            Selector::At { index, save_parent } => {
                let port = self.projection_parent(emitter, scope, of);
                // TIME-10: even a literal position can disappear when a growing
                // list shrinks. Its concrete fields follow the bracket reader.
                let followed = !fixed_list(parent) && emitter.keeps_given(parent);
                if wire.sequenced || *save_parent || followed {
                    let held = Self::hold(emitter, scope, "list", "auto", port);
                    let site = emitter.index_location(&index.value);
                    let index = emitter.ordinary(scope, index);
                    let index = Self::hold(emitter, scope, "index", "::hgraph::Int", index);
                    let slot = if followed {
                        let ty = Type::Scalar(Scalar::I64);
                        let key = emitter.temporal_constant(&ty, &index, at);
                        let key = Self::hold(emitter, scope, "selector", "auto", key);
                        Slot::Indexed {
                            key,
                            args: format!("&{index}, ::{ns}::IndexSource::fixed"),
                            site,
                            collection: Box::new(parent.clone()),
                            key_ty: Box::new(ty),
                            at,
                        }
                    } else {
                        Slot::Element { index, site }
                    };
                    let Some(child) = slot.read(emitter, &held) else {
                        return emitter.missing_reason(at, &WIRE_CHILD);
                    };
                    // GEN-21e.3: the write back is at the same parent and key.
                    if *save_parent {
                        self.saved.save(held, slot);
                    }
                    return child;
                }
                let site = emitter.index_location(&index.value);
                let index = emitter.ordinary(scope, index);
                return format!("::{ns}::element_port({port}, {index}{site})");
            }
            Selector::Followed {
                key,
                at: key_at,
                by,
                source,
            } => match by {
                Follow::Position if fixed_list(parent) => (key, None, "list", *key_at, *source),
                // GEN-21, TIME-10: the index and the end of a growing list
                // can both move, so the node resolves one against the other.
                Follow::Position => {
                    let index = Type::Scalar(Scalar::I64);
                    let Some(node) = emitter.selected_element(at, parent, &index, *key_at) else {
                        return emitter.missing_reason(at, &WIRE_CHILD);
                    };
                    (key, Some(node), "list", *key_at, *source)
                }
                Follow::Offset(index) => {
                    let Some(node) = emitter.selected_element(at, parent, index, *key_at) else {
                        return emitter.missing_reason(at, &WIRE_CHILD);
                    };
                    (key, Some(node), "list", *key_at, *source)
                }
                Follow::Key(form) => {
                    let Some(node) = emitter.selected_entry(at, parent, (form, *key_at)) else {
                        return emitter.missing_reason(at, &WIRE_CHILD);
                    };
                    (key, Some(node), "dictionary", *key_at, *source)
                }
            },
        };
        // EXPR-2: hold the parent before evaluating a dependent selector.
        let port = self.projection_parent(emitter, scope, of);
        let port = if wire.sequenced && !self.holds(of) {
            Self::hold(emitter, scope, label, "auto", port)
        } else {
            port
        };
        if emitter.keeps_given(parent)
            && let Some((name, element)) = &node
        {
            return self.given_entry(emitter, scope, parent, (&port, name, element), key, source);
        }
        let key = self.supply(emitter, scope, key);
        match node {
            Some((name, element)) => {
                format!("::hglrt::shared_node<{name}>({WIRING}, {port}, {key}).as<{element}>()")
            }
            None => {
                let site = emitter.location_argument(key_at);
                format!("::{ns}::element_port({port}, {key}{site})")
            }
        }
    }

    /// TIME-9a.1: the entry or the element that `key` selects of a dictionary
    /// or a growing list with a plain abstract struct in it. Lowering says what
    /// it selects from, `source`: the part the graph gave for it, or any part.
    fn given_entry(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        parent: &Type,
        (port, node, element): (&str, &str, &str),
        key: &Result<Operand, Unwritten>,
        source: IndexSource,
    ) -> String {
        let port = Self::hold(emitter, scope, "parent", "auto", port.to_string());
        let native = match parent {
            Type::Dict { .. } => "given_entry",
            _ => "given_element",
        };
        let source = source_name(source);
        let ns = runtime::NAMESPACE;
        let constant = self.constant_value(key);
        let Some((ordinary, key)) = self.selector(emitter, scope, key, constant) else {
            return "0".into();
        };
        format!(
            "::{ns}::{native}({port}, {key}, {ordinary}, ::{ns}::IndexSource::{source}, [&] {{ return ::hglrt::shared_node<{node}>({WIRING}, {port}, {key}).template as<{element}>(); }})"
        )
    }

    /// FN-3, GEN-21e.2: keep the ordinary value for shape selection and
    /// wire it once. A live selector has only its saved connection.
    fn selector(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        key: &Result<Operand, Unwritten>,
        constant: Option<(&Ordinary, &Type, Location)>,
    ) -> Option<(String, String)> {
        let (ordinary, port) = if let Some((value, ty, at)) = constant {
            let written = emitter.written_type(ty, at)?;
            let text = emitter.ordinary(scope, value);
            let held = Self::hold(emitter, scope, "key", &written, text);
            (format!("&{held}"), emitter.temporal_constant(ty, &held, at))
        } else {
            ("nullptr".into(), self.supply(emitter, scope, key))
        };
        let port = Self::hold(emitter, scope, "selector", "auto", port);
        Some((ordinary, port))
    }

    /// EXPR-9, EXPR-15: each entry or changed member owns one producer.
    pub(super) fn made(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        at: Location,
        ty: &Type,
        parts: &Parts,
    ) -> String {
        let replace = |parent: String, slot: Slot, part: String| slot.replaced(&parent, &part);
        match parts {
            Parts::Compound { parents, part } => {
                let part = self.supply(emitter, scope, part);
                std::mem::take(&mut self.saved)
                    .write_back(parents.len(), part, replace)
                    .unwrap_or_else(|| {
                        // NATIVE-7: a refused call can skip all inputs. Only
                        // report the write if a parent itself disallows it.
                        if parents.iter().all(|ty| emitter.rebound_parent(ty)) {
                            "0".into()
                        } else {
                            emitter.missing_reason(at, &WIRE_PLACE)
                        }
                    })
            }
            Parts::Entries(entries) => emitter.list_literal_port(scope, self, at, ty, entries),
            Parts::Members(members) => self.members(emitter, scope, at, ty, members),
            Parts::Keyed(entries) => self.keyed(emitter, scope, at, ty, entries),
            Parts::Replaced { place, part } => {
                // GEN-21e.2: "each key is evaluated once, in written order,
                // then the value assigned".
                let mut slots = Vec::new();
                for (position, parent) in place.iter().flat_map(|place| {
                    let parents = std::iter::once(ty).chain(place.path.iter().map(|(_, ty)| ty));
                    place.positions().zip(parents)
                }) {
                    slots.push(match position {
                        Position::Payload => Slot::Payload,
                        Position::Member(index) => Slot::Field(*index),
                        Position::Indexed {
                            key,
                            key_ty,
                            source,
                            at: key_at,
                        } => {
                            // TIME-9a.1: the structs of a fixed list's positions
                            // are not followed through a write at a live index.
                            if fixed_list(parent) && emitter.keeps_given(parent) {
                                return emitter.missing_reason(at, &WIRE_PLACE);
                            }
                            let ns = runtime::NAMESPACE;
                            let source = source_name(*source);
                            let constant = match key.as_ref() {
                                Ok(Operand::Value { value, .. }) => {
                                    Some((value.as_ref(), &value.value.ty, *key_at))
                                }
                                _ => None,
                            };
                            let selector = self.selector(emitter, scope, key, constant);
                            let Some((ordinary, port)) = selector else {
                                return "0".into();
                            };
                            Slot::Indexed {
                                key: port,
                                args: format!("{ordinary}, ::{ns}::IndexSource::{source}"),
                                site: emitter.location_argument(*key_at),
                                collection: Box::new(parent.clone()),
                                key_ty: key_ty.clone(),
                                at: *key_at,
                            }
                        }
                        Position::At(index) => {
                            let site = emitter.index_location(&index.value);
                            let index = emitter.ordinary(scope, index);
                            let index = Self::hold(emitter, scope, "index", "::hgraph::Int", index);
                            Slot::Element { index, site }
                        }
                    });
                }
                // GEN-21e.2: even an ordinary choice can rebind the root.
                let written = self.supply(emitter, scope, part);
                let part = if matches!(part, Ok(Operand::Temp { .. })) && !self.holds(part) {
                    Self::hold(emitter, scope, "part", "auto", written)
                } else {
                    written
                };
                let place = match place {
                    Ok(place) => place,
                    Err(error) => return emitter.unwritten_wire(error),
                };
                // GEN-21e.2: an unsupported parent stops the replacement
                // before we need the selected root or its index (EXPR-7).
                if !emitter.rebound_parent(ty)
                    || place
                        .path
                        .iter()
                        .any(|(_, parent)| !emitter.rebound_parent(parent))
                {
                    return emitter.missing_reason(at, &WIRE_PLACE);
                }
                let root = self
                    .operand(emitter, scope, &place.root)
                    .unwrap_or_else(|| "0".into());
                // GEN-21e.2: keep each intermediate parent for writeback.
                place
                    .rebuild(
                        root,
                        slots,
                        part,
                        |parent, slot, _| {
                            let child = slot.read(emitter, parent)?;
                            Some(Self::hold(emitter, scope, "parent", "auto", child))
                        },
                        replace,
                    )
                    .unwrap_or_else(|| emitter.missing_reason(at, &WIRE_PLACE))
            }
        }
    }

    /// TYPE-5, EXPR-8: a struct or a tuple made of connections. Its fields
    /// are evaluated as lowering orders them and given in their own order.
    fn members(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        at: Location,
        ty: &Type,
        members: &[Member],
    ) -> String {
        let Some(schema) = emitter.temporal_schema(ty, at) else {
            return "0".into();
        };
        emitter.note_constructed_leaf(ty, false);
        scope.acted = true;
        let mut fields = vec![String::new(); members.len()];
        for member in members {
            fields[member.index] = self.held_part(emitter, scope, &member.from);
        }
        format!(
            "::{}::made<{schema}>({WIRING}, {})",
            runtime::NAMESPACE,
            fields.join(", ")
        )
    }

    /// EXPR-9: a dictionary of ordinary keys whose values are connections.
    fn keyed(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        at: Location,
        ty: &Type,
        entries: &[(Operand, Result<Operand, Unwritten>)],
    ) -> String {
        let Type::Dict { key, value } = ty else {
            return emitter.missing_reason(at, &WIRE_CHILD);
        };
        scope.acted = true;
        if entries.is_empty() {
            let Some(whole) = emitter.written_type(ty, at) else {
                return "0".into();
            };
            return emitter.temporal_constant(ty, &format!("{whole}{{}}"), at);
        }
        let value_ty = (**value).clone();
        let (Some(_), Some(value)) = (
            emitter.temporal_schema(ty, at),
            emitter.temporal_schema(value, at),
        ) else {
            return "0".into();
        };
        let Some(written) = emitter.written_type(key, at) else {
            return "0".into();
        };
        let mut keys = Vec::new();
        let mut children = Vec::new();
        for (key, from) in entries {
            let key = self.operand(emitter, scope, key).unwrap_or_default();
            keys.push(Self::hold(emitter, scope, "key", &written, key));
            let part = self.held_part(emitter, scope, from);
            children.push(emitter.child_source(&value_ty, &value, &part));
        }
        format!(
            "::{}::made_dictionary<{written}, {value}>({WIRING}, {{{}}}, {{{}}})",
            runtime::NAMESPACE,
            keys.join(", "),
            children.join(", ")
        )
    }

    /// EXPR-2: a part as it is where it is written, which a later part's
    /// statements cannot change.
    fn held_part(
        &mut self,
        emitter: &mut Emitter,
        scope: &mut Scope,
        from: &Result<Operand, Unwritten>,
    ) -> String {
        let port = self.supply(emitter, scope, from);
        if self.holds(from) {
            return port;
        }
        Self::hold(emitter, scope, "part", "auto", port)
    }
}
