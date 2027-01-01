//! Writes `map` over split dictionaries and sets, or growing lists (MAP-1, MAP-2).
//! A split set is first made the dictionary of its members, `::hglrt::map_members`.
//! hgraph owns child lifetime, and the order of the members in a cycle, which MAP-12 leaves
//! open. The keyed publisher exposes the children's publications (MAP-7, MAP-10).
//! A map of a function with no result is a statement: hgraph's `map_sink_`.

use hgl_analyser::{Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::services::ChildKind;
use hgl_lower::types::has_key_parts;
use hgl_lower::wire::{KeyedMap, MapSource, Parent};

use super::Emitter;
use super::configuration;
use super::graphs::{Ports, Printer, WIRING};
use super::keyed::{holds_dictionary, holds_selected_keys};
use super::lists::fixed_list;
use super::statements::Scope;
use super::values::INDENT;
use super::{names, reasons};

impl Emitter<'_> {
    /// Wire the split dictionaries and whole arguments to the callback of one child.
    /// Gives the map's result, or for a map with none the call that wires it.
    pub(super) fn keyed_map(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        map: &KeyedMap,
    ) -> String {
        // TIME-9a.2: a key is no child, and a child's own holds whole values.
        if (map.inputs.iter())
            .any(|input| matches!(input.source, MapSource::Key) && self.keeps_given(&input.ty))
        {
            return self.missing_reason(map.at, &reasons::PLAIN_ABSTRACT);
        }
        let split_refs = hgl_hgraph_plan::references::map_split_references(
            self.program,
            self.instances,
            scope.body,
            map,
        );
        // MAP-2, FN-14, FN-16, TIME-10: an argument given whole or a captured
        // connection that reaches a reference input crosses as `REF<S>`, with
        // a value port beside it where the callback also projects it.
        let routes = hgl_hgraph_plan::references::map_references(
            self.program,
            self.instances,
            scope.body,
            map,
        );
        let name = names::temporary("keyed_map", self.temporary());
        let mut parents = Vec::new();
        let mut runtime_parameters = Vec::new();
        let mut scalar_parameters = Vec::new();
        let mut input_ports = Vec::new();
        let mut origins = Vec::new();
        let mut scalars = Vec::new();
        let mut captures = Vec::new();
        let mut key_parameter = None;
        let mut key_name = String::new();
        // TIME-9a.1: the inputs that say in the child what they were given.
        let mut held_given = Vec::new();
        let stop_readers = hgl_hgraph_plan::references::map_stop_readers(
            self.program,
            self.instances,
            scope.body,
            map,
        );
        let mut stop_ports = Vec::new();
        let mut stop_bindings = String::new();
        let mut split = Vec::new();
        // The split arguments as given, ahead of the copies their children read,
        // and whether each is a set.
        let mut originals = Vec::new();
        // MAP-6, MAP-7: keep the SDK list path for a single split. With
        // several, join integer keys separately from the full split values.
        let joined_lists = map.positional
            && map
                .inputs
                .iter()
                .filter(|input| matches!(input.source, MapSource::Split(_)))
                .nth(1)
                .is_some();
        let mut given = Vec::new();
        // The designations of inputs on both routes follow every other
        // input: each one's port, its parameter and what the call is given.
        let mut designations = Vec::new();
        let mut references = Vec::new();
        for (position, input) in map.inputs.iter().enumerate() {
            let ty = &input.ty;
            let at = input.at;
            let child_name = format!("input_{position}_");
            let parent_name = |source| format!("{name}argument_{source}_");
            if map.child.captures.configured.contains(&position) {
                let Some((parameter, written, read)) = self.map_scalar(ty, at, &child_name) else {
                    return "0".to_string();
                };
                let parent = match &input.source {
                    MapSource::Configured(source) => {
                        parents.push((source, written.clone(), position));
                        parent_name(source.position)
                    }
                    MapSource::Captured(capture) => {
                        let parent = format!("{name}capture_{position}_");
                        captures.push((capture, written.clone(), parent.clone(), position));
                        parent
                    }
                    _ => unreachable!("a configuration input"),
                };
                scalars.push(configuration::given(self.program, ty, &written, &parent));
                scalar_parameters.push(parameter);
                given.push((position, read));
                continue;
            }
            let Some(schema) = self.temporal_schema(ty, at) else {
                return "0".to_string();
            };
            let mut parameter = format!("::hgraph::Port<{schema}> {child_name}");
            let mut read = child_name.clone();
            let refs = format!("::hgraph::REF<{schema}>");
            let mut preserved = false;
            if routes.needs_dual_route(position) {
                let designation = format!("ref_{position}_");
                designations.push((
                    self.preserved_port(&schema, &format!("{name}reference_{position}_")),
                    format!("::hgraph::Port<{refs}> {designation}"),
                ));
                references.push((position, format!("{designation}.as<{schema}>()")));
            } else if routes.preserved.contains(&position) {
                parameter = format!("::hgraph::Port<{refs}> {child_name}");
                read = format!("{child_name}.as<{schema}>()");
                preserved = true;
            }
            // MAP-9: hgraph gives the key on one endpoint. A key that has
            // parts or members is taken as an atomic, and given on by them.
            if matches!(input.source, MapSource::Key)
                && let Some(key) = key_of(map).filter(|key| has_key_parts(key))
            {
                // TYPE-25.7: the callback has the plain value that the key holds.
                let Some(held) = self.temporal_schema(key, at) else {
                    return "0".to_string();
                };
                parameter = format!("::hgraph::Port<{held}> {child_name}");
                read = format!("::hglrt::given_key<{schema}>({WIRING}, {child_name})");
            } else if matches!(input.source, MapSource::Key)
                && let Some(whole) = super::keyed::whole_key(self.program, ty)
            {
                let Some(held) = self.temporal_schema(&whole, at) else {
                    return "0".to_string();
                };
                parameter = format!("::hgraph::Port<{held}> {child_name}");
                read = format!("::hglrt::whole_parts<{schema}>({WIRING}, {child_name})");
            }
            // MAP-2, EXPR-7, EXPR-9, EXPR-15: the callback may read a part of
            // a struct, tuple or fixed list given whole. Whether that is made
            // of separate connections is known where the map is wired.
            if matches!(input.source, MapSource::Whole(_) | MapSource::Captured(_))
                && (!routes.preserved.contains(&position) || routes.needs_dual_route(position))
                && (self.structural_parent(ty.omission_removed())
                    || fixed_list(ty.omission_removed()))
            {
                let separate = format!("separate_{position}_");
                scalars.push(format!(
                    "{name}inputs_[{}].is_structural_source()",
                    input_ports.len()
                ));
                scalar_parameters.push(format!(
                    "::hgraph::Scalar<{}, bool> {separate}",
                    names::string(&separate)
                ));
                read = format!(
                    "::hglrt::whole_input<{schema}>({WIRING}, {child_name}, {separate}.value())"
                );
            }
            match &input.source {
                // MAP-4: of the type K that the analyser gave the callback's key.
                MapSource::Key => {
                    key_parameter = Some(parameter);
                    key_name.clone_from(&child_name);
                }
                MapSource::Split(source) | MapSource::Whole(source) => {
                    parents.push((source, "auto".into(), position));
                    let mut port = parent_name(source.position);
                    // MAP-2: a set holds whole values, and no connection was
                    // given for a member.
                    if self.keeps_given(ty) && input.source.split_set().is_none() {
                        held_given.push((position, port.clone(), source.binding.ty.clone()));
                    }
                    origins.push(format!("{port}.erased()"));
                    let split_source = matches!(input.source, MapSource::Split(_));
                    port = match (preserved, split_source) {
                        (true, false) => self.preserved_port(&schema, &port),
                        (true, true) => format!("{port}.as<{refs}>().erased()"),
                        (false, _) => format!("{port}.erased()"),
                    };
                    // MAP-2: a set "reads as the dictionary that has each
                    // member as the entry of its own key". The joins, the keys
                    // and a reference reader take that dictionary.
                    let members = input.source.split_set();
                    if let Some(member) = members {
                        let dictionary = Type::Dict {
                            key: Box::new(member.clone()),
                            value: Box::new(ty.clone()),
                        };
                        let Some(dictionary) = self.temporal_schema(&dictionary, at) else {
                            return "0".to_string();
                        };
                        port = format!("::hglrt::map_members<{dictionary}>({WIRING}, {port})");
                    }
                    if split_source {
                        split.push(input_ports.len());
                        let original = format!("{}.erased()", parent_name(source.position));
                        originals.push((original, members.is_some()));
                        // MAP-7, TIME-5. The original collection can already have
                        // changed when a failure prevents the map from gathering.
                        if stop_readers.contains(&position)
                            && matches!(ty, Type::Scalar(_))
                            && let Some(key) = split_key(self.program, &source.binding.ty)
                        {
                            let Some(book) = self.temporal_schema(&source.binding.ty, at) else {
                                return "0".to_string();
                            };
                            if key_parameter.is_none() && stop_ports.is_empty() {
                                let Some(key) = self.temporal_schema(&key, at) else {
                                    return "0".to_string();
                                };
                                key_name = "stop_key_".to_string();
                                key_parameter = Some(format!("::hgraph::Port<{key}> {key_name}"));
                            }
                            let key_name = map
                                .inputs
                                .iter()
                                .position(|arg| matches!(arg.source, MapSource::Key))
                                .map_or_else(|| "stop_key_".to_string(), |i| format!("input_{i}_"));
                            let whole = format!("stop_book_{position}_");
                            stop_ports.push((
                                format!("{}.erased()", parent_name(source.position)),
                                format!("::hgraph::Port<{book}> {whole}"),
                            ));
                            let direct = if split_refs.contains(&position) {
                                format!(
                                    "::hglrt::split_reference<{schema}>({WIRING}, {child_name}).as<{refs}>()"
                                )
                            } else {
                                child_name.clone()
                            };
                            let reference = split_refs.contains(&position);
                            stop_bindings.push_str(&format!(
                                "{INDENT}{INDENT}::hglrt::Calls::map_entry({direct}.erased(), {whole}.erased(), {key_name}.erased(), {reference});\n"
                            ));
                        }
                        // MAP-2, MAP-5, TIME-10: infer keys and bind children
                        // from the same stable dictionary for each split.
                        if split_refs.contains(&position) {
                            // FN-16, END-10: preserve the original entry's
                            // designation across the child boundary.
                            input_ports
                                .push(format!("::hglrt::map_split_references({WIRING}, {port})"));
                            runtime_parameters.push(format!(
                                "::hgraph::Port<::hgraph::TS<::hgraph::TimeSeriesReference>> {child_name}"
                            ));
                            given.push((
                                position,
                                format!(
                                    "::hglrt::split_reference<{schema}>({WIRING}, {child_name})"
                                ),
                            ));
                            continue;
                        }
                        // MAP-6, TIME-10: a selected list can acquire positions
                        // on a change of designation without a value tick.
                        if map.positional && !preserved {
                            port = format!("::hglrt::map_list_split<{schema}>({WIRING}, {port})");
                        }
                        // The dictionary of a set's members is a node's own.
                        if joined_lists {
                            port = format!("::hglrt::position_entries<{schema}>({WIRING}, {port})");
                        } else if !map.positional && members.is_none() {
                            let entries = match source.binding.ty.omission_removed() {
                                Type::Dict { key, .. } if holds_selected_keys(self.program, ty) => {
                                    Some(Type::Dict {
                                        key: key.clone(),
                                        value: Box::new(ty.clone()),
                                    })
                                }
                                _ => None,
                            };
                            port = if let Some(entries) = entries {
                                // TYPE-25: the copy takes the keys inside an entry too.
                                let Some(entries) = self.temporal_schema(&entries, at) else {
                                    return "0".to_string();
                                };
                                format!("::hglrt::map_keyed_split<{entries}>({WIRING}, {port})")
                            } else if holds_dictionary(self.program, ty) {
                                format!("::hglrt::map_rows_split<{schema}>({WIRING}, {port})")
                            } else {
                                format!("::hglrt::map_split({WIRING}, {port})")
                            };
                        }
                    }
                    runtime_parameters.push(parameter);
                    input_ports.push(port);
                }
                MapSource::Captured(capture) => {
                    let parent = format!("{name}capture_{position}_");
                    captures.push((capture, "auto".into(), parent.clone(), position));
                    if self.keeps_given(ty) {
                        held_given.push((position, parent.clone(), ty.clone()));
                    }
                    runtime_parameters.push(parameter);
                    origins.push(format!("{parent}.erased()"));
                    input_ports.push(if preserved {
                        self.preserved_port(&schema, &parent)
                    } else {
                        format!("{parent}.erased()")
                    });
                }
                MapSource::Configured(_) => unreachable!(),
            }
            given.push((position, read));
        }
        for (port, parameter) in designations.into_iter().chain(stop_ports) {
            origins.push(format!("{name}inputs_[{}]", input_ports.len()));
            input_ports.push(port);
            runtime_parameters.push(parameter);
        }
        // CTRL-7, TIME-9a.1: one child graph serves every key. It takes its own
        // key to read what the connection around it was given there.
        let split_given =
            |position: usize| matches!(map.inputs[position].source, MapSource::Split(_));
        if key_parameter.is_none()
            && let Some((_, _, ty)) = held_given.iter().find(|held| split_given(held.0))
            && let Some(key) = split_key(self.program, ty)
        {
            let Some(key) = self.temporal_schema(&key, map.at) else {
                return "0".to_string();
            };
            key_name = "key_".to_string();
            key_parameter = Some(format!("::hgraph::Port<{key}> {key_name}"));
        }
        let mut held_before = String::new();
        for (position, port, ty) in &held_given {
            let Some(schema) = self.temporal_schema(ty, map.inputs[*position].at) else {
                return "0".to_string();
            };
            let around = format!("around_{position}_");
            scalars.push(format!("::hglrt::around({port})"));
            scalar_parameters.push(format!(
                "::hgraph::Scalar<{}, ::hglrt::Around<{schema}>> {around}",
                names::string(&around)
            ));
            let Some((_, read)) = given.iter_mut().find(|(at, _)| at == position) else {
                unreachable!("every input is given to the callback")
            };
            let made = if split_given(*position) {
                format!("given_member({WIRING}, {read}, {around}.value(), {key_name})")
            } else {
                format!("given_whole({WIRING}, {read}, {around}.value())")
            };
            *read = format!("given_{position}_");
            held_before.push_str(&format!(
                "{INDENT}{INDENT}const auto {read} = ::hglrt::{made};\n"
            ));
        }
        let callback = map.child.call();
        let (before, call) = Printer::callback(self, scope, callback, &given, &references);
        // SVC-13: the clients the children hold, by which their node is named.
        let holds = self.holds(map.at, &[ChildKind::Map]);
        // MAP-10: hgraph's `map_sink_` has no node to name, so children with
        // no result that hold a client are given one that never ticks.
        let gives = map.child.gives.first().map(|output| output.ty(&[]));
        let result = match (gives, &map.gives) {
            (Some(_), Some(gives)) => Some(gives.ty(&[]).clone()),
            _ if holds.any() => Some(nothing_of(map)),
            _ => None,
        };
        // SVC-39, TIME-2: rank the map that hosts the clients. A joined
        // list's writer is downstream of that integer-keyed map.
        let mut list_result = None;
        let host = match &result {
            Some(ty @ Type::List { element, .. }) if joined_lists => {
                if gives.is_some() {
                    let Some(schema) = self.temporal_schema(ty, map.at) else {
                        return "0".to_string();
                    };
                    list_result = Some(schema);
                }
                Some(Type::Dict {
                    key: Box::new(Type::Scalar(Scalar::I64)),
                    value: element.clone(),
                })
            }
            _ => result,
        };
        let result = match host {
            Some(ty) => match self.temporal_schema(&ty, map.at) {
                Some(schema) => Some(schema),
                None => return "0".to_string(),
            },
            None => None,
        };
        let child_result = match gives {
            Some(ty) => match self.temporal_schema(ty, callback.1.at) {
                Some(schema) => format!("::hgraph::Port<{schema}>"),
                None => return "0".to_string(),
            },
            None => "void".to_string(),
        };
        // MAP-8, MAP-10: a child can outlive a split entry or a position's value.
        // TYPE-16c: native list pass-through lost in-place removals up to 0.9.36 (hgraph#2194).
        // TYPE-14: a nullable result may be a widened view of a boundary
        // input or a local field, even through another graph. hgraph checks
        // the physical source at entry, so publish the declared type.
        // SET-1: a child's dictionary can change its keys without a tick. It
        // tells the map's result of that through the entry it writes itself.
        let own_terminal = gives.is_none_or(|ty| {
            map.keys.is_some()
                || split.len() > 1
                || map.positional
                || matches!(ty.omission_removed(), Type::Nullable(_))
                || holds_dictionary(self.program, ty)
        });
        let call = match gives {
            Some(_) => {
                format!("return ::hglrt::keyed_map_child_result<{own_terminal}>({WIRING}, {call})")
            }
            None => call,
        };
        let key_policy = if key_parameter.is_some() {
            "First"
        } else {
            "None"
        };
        let mut parameters = vec![format!("::hgraph::Wiring& {WIRING}")];
        parameters.extend(key_parameter);
        parameters.extend(runtime_parameters);
        parameters.extend(scalar_parameters);
        let Some(context) = self.temporal.as_mut() else {
            return self.missing_reason(map.at, &reasons::MAP_OUTSIDE);
        };
        // The child that is given a result takes the name of this one.
        let label = match gives.is_none() && holds.any() {
            true => format!("{INDENT}static constexpr auto name = \"{name}\";\n"),
            false => String::new(),
        };
        context.lifted.push(format!(
            "// MAP-9: hgraph supplies the key first, whatever its callback slot.\n\
             struct {name}\n{{\n{label}\
             {INDENT}static {child_result} compose({})\n\
             {INDENT}{{\n{stop_bindings}{held_before}{before}{INDENT}{INDENT}{call};\n{INDENT}}}\n}};\n",
            parameters.join(", ")
        ));
        let child = match gives {
            Some(_) => name.clone(),
            None => holds.sink_graph(&name),
        };

        // EXPR-2, MAP-5: evaluate a written join even where the key set
        // depends only on explicit keys or a single split.
        let join = if let Some(join) = &map.join {
            let written = &join.binding;
            let Some(ty) = self.written_type(&written.ty, written.at) else {
                return "0".to_string();
            };
            parents.push((join, ty.clone(), map.inputs.len()));
            let join = join.position;
            let left = names::identifier("left");
            let outer = names::identifier("outer");
            format!(
                "{name}argument_{join}_ == {ty}::{left} ? ::hglrt::MapKeyJoin::Left : \
                 {name}argument_{join}_ == {ty}::{outer} ? ::hglrt::MapKeyJoin::Outer : \
                 ::hglrt::MapKeyJoin::Inner"
            )
        } else {
            "::hglrt::MapKeyJoin::Inner".to_string()
        };
        // MAP-5, MAP-6: the split ports are already in the callback's parameter order.
        let keys = if let Some(keys) = &map.keys {
            parents.push((keys, "auto".into(), map.inputs.len()));
            format!(
                "::hglrt::explicit_map_keys({WIRING}, {name}argument_{}_.erased())",
                keys.position
            )
        } else if split.len() == 1 {
            "::std::nullopt".to_string()
        } else {
            let mut keys =
                format!("::hglrt::joined_map_keys({WIRING}, {name}inputs_, {name}split_, {join})");
            // TYPE-25: values of one key can differ, and the first split argument
            // that has the key as its child starts gives the child's. A set or a
            // struct with such a key in it differs so too.
            if let Some(key) = key_of(map).filter(|key| holds_selected_keys(self.program, key)) {
                let members = Type::Set(Box::new(key.clone()));
                let Some(members) = self.temporal_schema(&members, map.at) else {
                    return "0".to_string();
                };
                for (original, set) in originals.iter().rev() {
                    keys = match set {
                        true => format!(
                            "::hglrt::first_split_members<{members}>({WIRING}, {keys}, {original})"
                        ),
                        false => {
                            format!("::hglrt::first_split_keys({WIRING}, {keys}, {original})")
                        }
                    };
                }
            }
            keys
        };
        // EXPR-2: keys and join are held at their written positions too.
        parents.sort_by_key(|(arg, _, _)| arg.position);
        // MAP-9: the callback's captures follow the written arguments.
        let sources = parents
            .into_iter()
            .map(|(argument, ty, position)| {
                let held = format!("{name}argument_{}_", argument.position);
                (&argument.binding.from, ty, held, position)
            })
            .chain(captures);
        let constants = callback.1.constant_inputs(callback.0);
        for (from, ty, held, position) in sources {
            let Ports { value, reference } = printer.crossing(self, scope, from, &routes, position);
            let value = match from {
                Ok(operand) if constants.contains(&position) => {
                    let Some(written) = self.constant_operand(operand, value) else {
                        return "0".to_string();
                    };
                    written
                }
                _ => value,
            };
            // Options follow the callback slots. A join can run for its effects alone.
            let attribute = if position == map.inputs.len() {
                "[[maybe_unused]] "
            } else {
                ""
            };
            scope
                .before
                .push(format!("{attribute}const {ty} {held} = {value};"));
            if routes.needs_dual_route(position) {
                let reference = reference.unwrap_or(held);
                scope.before.push(format!(
                    "const auto {name}reference_{position}_ = {reference};"
                ));
            }
        }
        // FN-3, FN-9, MAP-7: the child is wired once, here, whether or not a
        // member is ever made. Each member starts from that wiring.
        let origins = format!(
            "::hglrt::Calls::inputs(::std::array<::hgraph::WiringPortRef, {}>{{{}}}, {}, {name}split_)",
            origins.len(),
            origins.join(", "),
            key_policy == "First"
        );
        let compiled = [WIRING.to_string(), origins]
            .into_iter()
            .chain(scalars)
            .collect::<Vec<_>>()
            .join(", ");
        scope.before.push(format!(
            "const ::std::array<::hgraph::WiringPortRef, {}> {name}inputs_{{{}}};\n\
             constexpr ::std::array<::std::size_t, {}> {name}split_{{{}}};",
            input_ports.len(),
            input_ports.join(", "),
            split.len(),
            split
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(", "),
        ));
        let keys = if joined_lists {
            scope
                .before
                .push(format!("const auto {name}positions_ = {keys};"));
            format!("{name}positions_")
        } else {
            keys
        };
        let arguments = format!(
            "{WIRING}, {name}inputs_, {name}split_, ::hglrt::compile_child<{child}>({compiled}), \
             ::hgraph::MapKeyArg::{key_policy}, {keys}"
        );
        let Some(result) = result else {
            return format!("::hgraph::compiled::map_sink_({arguments})");
        };
        let children = format!("{name}children_");
        let mapped = format!("::hgraph::compiled::map_({arguments})");
        scope.before.push(format!(
            "const ::hgraph::Port<{result}> {children}{{{WIRING}, {mapped}}};"
        ));
        if gives.is_none() {
            return holds.sink(&children, &result);
        }
        if holds.any() {
            scope
                .before
                .push(format!("{};", holds.named(children.clone())));
        }
        // FN-3: keep a map whose child holds a sink with one passive
        // no-output reader in the enclosing graph.
        if self.holds_sink_for(&map.child) {
            scope.before.push(format!(
                "::{}::keep({WIRING}, {children});",
                crate::runtime::NAMESPACE
            ));
        }
        // MAP-6, MAP-10: only a returned result needs a list writer.
        if let Some(list) = list_result {
            format!(
                "::hgraph::Port<{list}>{{{WIRING}, ::hglrt::position_list({WIRING}, {children}.erased(), {keys})}}"
            )
        } else if map.positional {
            format!("::hglrt::published_map_positions({WIRING}, {children})")
        } else {
            format!("::hglrt::published_map_entries({WIRING}, {children})")
        }
    }

    fn map_scalar(
        &mut self,
        ty: &Type,
        at: Location,
        name: &str,
    ) -> Option<(String, String, String)> {
        let written = self.written_type(ty, at)?;
        let held = configuration::held(self.program, ty, &written);
        let label = names::string(name);
        let parameter = format!("::hgraph::Scalar<{label}, {held}> {name}");
        let read = configuration::read(self.program, ty, name);
        Some((parameter, written, read))
    }
}

/// The key type of the first split dictionary or set (MAP-4). `None` by position.
fn first_split_key(map: &KeyedMap) -> Option<&Type> {
    map.inputs.iter().find_map(|input| match &input.source {
        MapSource::Split(Parent { binding, .. }) => match binding.ty.omission_removed() {
            Type::Dict { key, .. } | Type::Set(key) => Some(&**key),
            _ => None,
        },
        _ => None,
    })
}

/// The key type of a map (MAP-4): that of `keys`, where given, and otherwise
/// that of the first split dictionary or set. `None` by position.
fn key_of(map: &KeyedMap) -> Option<&Type> {
    match &map.keys {
        Some(keys) => match keys.binding.ty.omission_removed() {
            Type::Set(element) => Some(element),
            _ => None,
        },
        None => first_split_key(map),
    }
}

/// MAP-9: a child receives its dictionary key or its zero-based list position.
fn split_key(program: &hgl_analyser::Program, collection: &Type) -> Option<Type> {
    match collection {
        Type::List { .. } => Some(Type::Scalar(Scalar::I64)),
        _ => super::keyed::key_connection(program, collection),
    }
}

/// The type of a map of children that each give `::hglrt::services::Nothing`, a
/// `TS<bool>`: by position, or by the key of a split dictionary or set (MAP-4).
fn nothing_of(map: &KeyedMap) -> Type {
    let nothing = Box::new(Type::Scalar(Scalar::Bool));
    match first_split_key(map) {
        Some(key) => Type::Dict {
            key: Box::new(key.clone()),
            value: nothing,
        },
        None => Type::List {
            element: nothing,
            size: None,
        },
    }
}
