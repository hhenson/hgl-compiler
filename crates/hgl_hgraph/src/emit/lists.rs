//! The temporal form of a list: the family of the dispatch point
//! (`forms`) that writes a temporal value of `list<V>` and `list<V, N>`, a
//! child of one read or wired, and what one publishes. Part of the
//! transpiler, the last stage. A tuple is the `structs` family's.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | A temporal `list<V>` (TYPE-9, TYPE-10) | hgraph's growing `TSL<S>`, S the temporal form of V |
//! | A temporal `list<V, N>` | `TSL<S, N>`, including zero (TYPE-10) |
//! | A read of one in a hook (TIME-1); what a lifted helper is given (FN-12) | `::hglrt::checked_whole(view)`: a growing list needs `valid`, a gap read as TIME-1's table has it; a fixed list needs `all_valid` |
//! | `return value`, `out = value` (TIME-7) | `::hglrt::publish(view, value);`, a whole value or a delta, as its C++ type says |
//! | `delta_value(view)` (END-3, TYPE-16) | `::hglrt::fn_delta_value(view)`, `fn_delta_value_checked` where its place takes a `result` (ERR-14), the delta read from hgraph's; a fixed list's input also takes its designation observer, `fn_delta_value(view, observer)` (TIME-10, `nodes`) |
//! | `all_valid(view)` (TIME-9, END-7) | `::hglrt::fn_all_valid(view)` |
//! | `values[i]`, a child named in a hook (TIME-1, END-8) | `::hglrt::child(view, i)`: an endpoint whether or not it is valid, given to `valid`, `modified`, `delta_value`, `last_modified`, `all_valid` |
//! | `values[i]` read where it is checked when it runs (ERR-14) | `::hglrt::checked_whole(child)`, or `checked_whole_result` where its place takes a `result` |
//! | `values[0]`, an admitted read of an optional child (TIME-9) | `::hglrt::admitted_value(child)`: null where the child is not valid |
//! | `pair[0]`, a child of a connection of a graph (TIME-9) | `::hglrt::element_port(port, 0)` |
//! | `items[idx]`, a child of a fixed list at a live index (EXPR-7) | `::hglrt::element_port(port, idx)`, a node of its own |
//! | `values[i]` of a growing list connection, `i` a connection, a constant below zero, or no constant lowering can read, a `const` parameter among them, one below zero counted from the list's current end (EXPR-7, GEN-21, TIME-10) | a node of its own whose `REF` result designates the child, `::hglrt::select_element`, given as a connection of the element |
//! | A fixed list made of connections (EXPR-9, EXPR-17) | A structural port whose children are the entries in order |
//! | An ordinary list wired as a constant (FN-3) | `::hglrt::constant<T, S>` publishes the positions in one cycle |
//! | A cell of a trace of one (TST-5) | `::hglrt::testing::Cell<T>`, of a `Whole<T>` or of a delta |
//!
//! A part is read and published through its own form (TYPE-9): a scalar,
//! a result, an error, a nullable, a list, a window, a struct or a tuple (the
//! `structs` family's), a set, a dictionary (`keyed`), and an atomic (`structs`,
//! `wholes`). FN-11 gives a lifted helper a fixed list only where it
//! is `all_valid`, which the lifted call's node asks first (`lifting`).

use hgl_analyser::hir::{EndpointOperation, Expr, ExprKind, Publication};
use hgl_analyser::{ConstantValue, NamedKind, Type};
use hgl_lower::each::{Each, Over};
use hgl_lower::types::fixed_list_size;

use super::Emitter;
use super::endpoints::{checked_reader, key_before_parent, optional_child};
use super::forms::Family;
use super::graphs::{HeldInputs, Printer, WIRING};
use super::names;
use super::nodes::{Kind, OUT, Role};
use super::reasons;
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;
use hgl_diagnostics::Location;
use hgl_lower::wire::{Operand, Unwritten};

/// The lists' family.
pub(super) struct Lists;

/// What a type this family writes the temporal form of is.
enum Shape<'t> {
    /// `list<V>`, of its element.
    Growing(&'t Type),
    /// `list<V, N>`, of its element and size.
    Fixed(&'t Type, i64),
}

/// Keep the fixed container conversion guarded even when the analyser
/// could not compare the extents. The loop itself always visits its source.
fn check_extent(items: &str, count: i64) -> String {
    format!(
        "if ({items}.size() != ::std::size_t{{{count}}}) throw ::std::logic_error(\"list comprehension extent does not match its result type\");\n"
    )
}

/// The fixed list's structural port, made from its wired children. It
/// names its type so a held `const auto` declaration can take it.
/// `given` where an element keeps what it was given (TIME-9a.1).
fn structural_list_port(schema: &str, children: &str, given: bool) -> String {
    if given {
        return format!(
            "::{}::detail::structural<{schema}>({WIRING}, ::std::move({children}))",
            runtime::NAMESPACE
        );
    }
    format!(
        "::hgraph::Port<{schema}>{{&{WIRING}, ::hgraph::WiringPortRef::structural_source(::hgraph::schema_descriptor<{schema}>::ts_meta(), ::std::move({children}))}}"
    )
}

/// The shape written by this family (TYPE-10): a growing list or a fixed
/// list of a nonnegative size.
fn shape(ty: &Type) -> Option<Shape<'_>> {
    let Type::List { element, size } = ty else {
        return None;
    };
    match fixed_list_size(size.as_ref()).map(|size| &size.value) {
        None => Some(Shape::Growing(element)),
        Some(ConstantValue::Int(count)) if *count >= 0 => Some(Shape::Fixed(element, *count)),
        _ => None,
    }
}

/// True where `ty` is a list of a fixed size, whose connection can be a
/// structural port (EXPR-9).
pub(super) fn fixed_list(ty: &Type) -> bool {
    matches!(shape(ty), Some(Shape::Fixed(..)))
}

/// True where the library reads and publishes a part of type `ty` of a
/// list through the part's own form (TYPE-9; endpoints.h, `whole` and
/// `publisher`): a scalar or an enum, which publishes whole, a nullable
/// one, a window, a list of such parts, and a struct or a tuple whose form the
/// `structs` family writes, a bundle (structs.h). The part's form is the
/// dispatch point's to give, asked of its own family.
fn supported(emitter: &mut Emitter, ty: &Type) -> bool {
    match ty {
        Type::Scalar(_)
        | Type::RollingWindow { .. }
        | Type::Error
        | Type::Result { .. }
        | Type::Named {
            kind: NamedKind::Enum | NamedKind::Native,
            ..
        } => true,
        Type::Nullable(inner) => matches!(
            **inner,
            Type::Scalar(_)
                | Type::Error
                | Type::Result { .. }
                | Type::Named {
                    kind: NamedKind::Enum | NamedKind::Native,
                    ..
                }
        ),
        Type::Tuple(_)
        | Type::Named {
            kind: NamedKind::Struct,
            ..
        } => emitter
            .temporal_schema_of(ty)
            .is_some_and(|schema| bundle(&schema)),
        Type::Atomic(_) | Type::Set(_) | Type::Dict { .. } => {
            emitter.temporal_schema_of(ty).is_some()
        }
        _ => match shape(ty) {
            Some(Shape::Growing(element) | Shape::Fixed(element, _)) => supported(emitter, element),
            None => false,
        },
    }
}

/// True where `schema` is hgraph's bundle, a struct's or a tuple's form
/// (`structs`): `NativeTSB`, `NominalTSB` or `UnNamedTSB`.
fn bundle(schema: &str) -> bool {
    [
        "::hgraph::NativeTSB<",
        "::hgraph::NominalTSB<",
        "::hgraph::UnNamedTSB<",
    ]
    .iter()
    .any(|form| schema.starts_with(form))
}

/// The library's function of the operation `operation` on an endpoint,
/// as `endpoints.h` names it, where it is one a child is given.
fn native(operation: EndpointOperation) -> Option<&'static str> {
    Some(match operation {
        EndpointOperation::Valid => "fn_valid",
        EndpointOperation::AllValid => "fn_all_valid",
        EndpointOperation::Modified => "fn_modified",
        EndpointOperation::DeltaValue => "fn_delta_value",
        EndpointOperation::LastModified => "fn_last_modified",
        _ => return None,
    })
}

impl Emitter<'_> {
    /// CTRL-17, EXPR-17: evaluate an ordinary iterable once. The same
    /// bindings supply an ordinary entry and an entry that wires a port.
    fn ordinary_comprehension_header(
        &mut self,
        scope: &mut Scope,
        bindings: &[usize],
        sequence: &Expr,
    ) -> String {
        let names: Vec<_> = bindings.iter().map(|&local| scope.local(local)).collect();
        let source = self.expression(scope, sequence);
        // CTRL-12: a dictionary that is a place is visited where it
        // is, as `for` visits it, not in a copy: copying a dictionary
        // can change its order of traversal on some libraries. A
        // snapshot is held only where a name could change it.
        let in_place = matches!(sequence.ty, Type::Dict { .. })
            && !bindings.iter().any(|&local| scope.copies.copied(local))
            && self.refers(sequence);
        let source_value = if in_place {
            source
        } else {
            let held = names::temporary("comprehension_source", self.temporary());
            scope.before.push(format!("const auto {held} = {source};"));
            held
        };
        // CTRL-12: a dictionary's key and value bind as a `for`
        // statement's do, by a structured binding.
        let bound = match names.as_slice() {
            [name] => name.clone(),
            _ => format!("[{}]", names.join(", ")),
        };
        format!("for ([[maybe_unused]] const auto& {bound} : {source_value}) {{")
    }

    /// Write the evaluation of an ordinary list comprehension (EXPR-17).
    /// Collect its entries before making a fixed array so even its
    /// elements with no default construction can be built in order.
    pub(super) fn list_comprehension(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        (bindings, sequence, entry): (&[usize], &Expr, &Expr),
    ) -> String {
        let Type::List { element, size } = &value.ty else {
            return self.missing_reason(value.at, &reasons::VALUE_LIST_COMPREHENSION);
        };
        if !self.check_any_conversion(element, entry) {
            return "0".to_string();
        }
        let Some(result) = self.written_type(&value.ty, value.at) else {
            return "0".to_string();
        };
        let fixed = if let Some(size) = fixed_list_size(size.as_ref()) {
            let ConstantValue::Int(count) = size.value else {
                return self.missing_reason(value.at, &reasons::LIST_COMPREHENSION_SIZE);
            };
            let Some(element) = self.written_type(element, value.at) else {
                return "0".to_string();
            };
            Some((count, element))
        } else {
            None
        };
        let collection = fixed.as_ref().map_or_else(
            || result.clone(),
            |(_, element)| format!("::std::vector<{element}>"),
        );
        let items = names::temporary("comprehension_items", self.temporary());
        let saved = std::mem::take(&mut scope.before);
        scope.conditional += 1;
        let header =
            if let (ExprKind::Range { lower, upper }, [binding]) = (&sequence.kind, bindings) {
                self.range_header(scope, lower, upper, &scope.local(*binding))
            } else {
                self.ordinary_comprehension_header(scope, bindings, sequence)
            };
        let begin = std::mem::take(&mut scope.before).join("\n");
        let entry = self.expression(scope, entry);
        let before_entry = std::mem::replace(&mut scope.before, saved).join("\n");
        scope.conditional -= 1;
        scope.acted = true;
        let (check, output) = if let Some((count, _)) = fixed {
            let check = check_extent(&items, count);
            let output = format!(
                "[&]<::std::size_t... I>(::std::index_sequence<I...>) {{ return {result}{{::std::move({items}[I])...}}; }}(::std::make_index_sequence<{count}>{{}})"
            );
            (check, output)
        } else {
            (String::new(), items.clone())
        };
        format!(
            "[&]() -> {result} {{\n{begin}\n{collection} {items};\n{header}\n{before_entry}\n{items}.emplace_back({entry});\n}}\n{check}return {output};\n}}()"
        )
    }

    /// Compose one connection per pass and combine them into the fixed
    /// list's structural port (EXPR-17). Only a list connection supplies
    /// child connections. Ordinary iterables supply values.
    /// Core's fixed map uses the range position to fit each child's
    /// arguments (MAP-1, MAP-2, MAP-6, MAP-9). The structural result
    /// keeps the child ports and their publications (MAP-7, MAP-10).
    pub(super) fn list_comprehension_port(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        each: &Each,
    ) -> String {
        let entry = each.entry.as_ref().expect("a comprehension gives a list");
        let count = entry.count;
        let ty = entry.gives.ty(&[]);
        let Some(schema) = self.temporal_schema(ty, each.at) else {
            return "0".to_string();
        };
        let bindings = &each.names;
        let children = names::temporary("comprehension_children", self.temporary());
        let saved = std::mem::take(&mut scope.before);
        scope.conditional += 1;
        let header = match &each.over {
            Over::Positions { .. } | Over::While(_) => {
                unreachable!("a statement loop gives no list")
            }
            Over::Values(sequence) => self.with_inside(&sequence.inside, |emitter| {
                emitter.ordinary_comprehension_header(scope, bindings, &sequence.value)
            }),
            Over::Range { lower, upper } => {
                let inside = [lower.inside.as_slice(), &upper.inside].concat();
                let name = scope.local(bindings[0]);
                self.with_inside(&inside, |emitter| {
                    emitter.range_header(scope, &lower.value, &upper.value, &name)
                })
            }
            Over::Children {
                list,
                count: input_count,
            } => {
                let name = scope.local(bindings[0]);
                let cursor = names::temporary("comprehension_position", self.temporary());
                // CTRL-2, TIME-10, FN-16: pull the structural route through
                // the source before selecting its children (EXPR-17).
                let source = printer.projection_parent(self, scope, list);
                let source_port = names::temporary("comprehension_source", self.temporary());
                scope
                    .before
                    .push(format!("const auto {source_port} = {source};"));
                format!(
                    "for (::hgraph::Int {cursor} = 0; {cursor} < {input_count}; ++{cursor}) {{ [[maybe_unused]] const auto {name} = ::{}::element_port({source_port}, {cursor});",
                    runtime::NAMESPACE
                )
            }
        };
        let begin = std::mem::take(&mut scope.before).join("\n");
        // TIME-7: a constant publishes the empty fixed list, which has no
        // child to tick it. The loop header still evaluates the sequence.
        let (before_entry, pushed) = if count == Some(0) {
            scope.before = saved;
            (String::new(), String::new())
        } else {
            let Some((last, leading)) = each.pass.split_last() else {
                unreachable!("a pass gives its entry")
            };
            if !leading.is_empty() {
                let mut body = String::new();
                self.body(scope, leading, 0, &mut body);
                scope.before.push(body);
            }
            // MAP-7: only the callback pass of core's fixed map is a child.
            if each.map_position {
                scope.before.push(
                    "::hglrt::Calls position_calls_{::hglrt::Calls::Position{}};".to_string(),
                );
            }
            let entry = Printer::run(&last.steps, HeldInputs::default())
                .operand(self, scope, &entry.from)
                .unwrap_or_else(|| "0".into());
            let before_entry = std::mem::replace(&mut scope.before, saved).join("\n");
            (
                before_entry,
                format!("{children}.push_back({});", self.element_source(ty, &entry)),
            )
        };
        scope.conditional -= 1;
        scope.acted = true;
        // EXPR-17: the count of a `list<T>` is whatever the loop makes.
        let reserve = count.map_or_else(String::new, |count| {
            format!("{children}.reserve({count});\n")
        });
        let check = count.map_or_else(String::new, |count| check_extent(&children, count));
        let (source, given) = self.element_sources(ty);
        let port = if count.is_none() {
            self.growing_list_port(ty, &children)
                .unwrap_or_else(|| "0".into())
        } else if count == Some(0) {
            let Some(written) = super::types::cpp_type(self.program, ty) else {
                return self.missing_reason(each.at, reasons::with(&reasons::VALUE_TYPE, &[ty]));
            };
            format!(
                "::{}::constant<{written}, {schema}>({WIRING}, {written}{{}})",
                runtime::NAMESPACE
            )
        } else {
            structural_list_port(&schema, &children, given)
        };
        format!(
            "[&]() -> ::hgraph::Port<{schema}> {{\n{begin}\n::std::vector<{source}> {children};\n{reserve}{header}\n{before_entry}\n{pushed}\n}}\n{check}return {port};\n}}()"
        )
    }

    /// Compose each entry of a fixed list literal once (EXPR-9, EXPR-2).
    pub(super) fn list_literal_port(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        at: Location,
        ty: &Type,
        entries: &[Result<Operand, Unwritten>],
    ) -> String {
        let Some(schema) = self.temporal_schema(ty, at) else {
            return "0".to_string();
        };
        scope.acted = true;
        let count = entries.len();
        let growing = !fixed_list(ty);
        // TIME-7: an empty literal needs an initial publication too.
        if count == 0 {
            let Some(list) = super::types::cpp_type(self.program, ty) else {
                return self.missing_reason(at, reasons::with(&reasons::VALUE_TYPE, &[ty]));
            };
            return format!(
                "::{}::constant<{list}, {schema}>({WIRING}, {list}{{}})",
                runtime::NAMESPACE
            );
        }
        let children = names::temporary("list_children", self.temporary());
        let (source, given) = self.element_sources(ty);
        scope
            .before
            .push(format!("::std::vector<{source}> {children};"));
        scope.before.push(format!("{children}.reserve({count});"));
        for entry in entries {
            let port = printer.supply(self, scope, entry);
            let source = self.element_source(ty, &port);
            scope
                .before
                .push(format!("{children}.push_back({source});"));
        }
        if growing {
            return self
                .growing_list_port(ty, &children)
                .unwrap_or_else(|| "0".into());
        }
        structural_list_port(&schema, &children, given)
    }

    /// The C++ type of the source of an element of a list of `ty` made of
    /// connections, and whether it says what the element was given.
    fn element_sources(&self, ty: &Type) -> (String, bool) {
        let given = matches!(ty, Type::List { element, .. } if self.keeps_given(element));
        let source = if given {
            format!("::{}::GivenSource", runtime::NAMESPACE)
        } else {
            "::hgraph::WiringPortRef".to_string()
        };
        (source, given)
    }

    /// The source of `port`, an element of a list of `ty` made of connections.
    fn element_source(&mut self, ty: &Type, port: &str) -> String {
        let Type::List { element, .. } = ty else {
            return format!("({port}).erased()");
        };
        let schema = self.temporal_schema_of(element).unwrap_or_default();
        self.child_source(element, &schema, port)
    }

    /// The source of `port` as the child of the type `ty` and the form `schema`
    /// of a connection made in a graph. TIME-9a.1: a part has the struct "of the
    /// connection given for the part".
    pub(super) fn child_source(&self, ty: &Type, schema: &str, port: &str) -> String {
        if self.keeps_given(ty) {
            format!(
                "::{}::own_source(::hgraph::Port<{schema}>{{{port}}})",
                runtime::NAMESPACE
            )
        } else {
            format!("({port}).erased()")
        }
    }

    /// EXPR-9, EXPR-17: the connection of the unsized list `ty` whose
    /// elements are `children`, a C++ vector of ports.
    fn growing_list_port(&mut self, ty: &Type, children: &str) -> Option<String> {
        let Shape::Growing(element) = shape(ty)? else {
            return None;
        };
        let child = self.temporal_schema_of(element)?;
        Some(format!(
            "::{}::made_list<{child}>({WIRING}, ::std::move({children}))",
            runtime::NAMESPACE
        ))
    }

    /// TYPE-9: the target must support the parent's element form.
    pub(super) fn list_parent(&mut self, ty: &Type) -> bool {
        shape(ty).is_some() && supported(self, ty)
    }

    /// EXPR-15: the target makes a connection of `ty` again with one part
    /// replaced: a struct's, a tuple's or a fixed list's.
    pub(super) fn rebound_parent(&mut self, ty: &Type) -> bool {
        self.structural_parent(ty) || (fixed_list(ty) && self.list_parent(ty))
    }

    /// EXPR-7, GEN-21, TIME-10: emit the node following a live index into a
    /// growing list, or an offset from its moving end. Return its name and the schema its readers see.
    pub(super) fn selected_element(
        &mut self,
        at: Location,
        parent: &Type,
        index: &Type,
        index_at: Location,
    ) -> Option<(String, String)> {
        let namespace = runtime::NAMESPACE;
        let Shape::Growing(element) = shape(parent)? else {
            return None;
        };
        let list = self.temporal_schema_of(parent)?;
        let element = self.temporal_schema(element, at)?;
        let keyed = self.temporal_schema(index, index_at)?;
        // A node of an eval's entry is written ahead of the test, at the
        // scope of the test's namespace, and named by where it is, as a
        // lifted call's is (`lifting`).
        let name = if self.kind() == Some(Kind::Entry) {
            self.entry_name("selected", at)
        } else {
            names::temporary("selected", self.temporary())
        };
        let line = self.line_of(at);
        let graph = &self.program.modules[self.module].path;
        let text = format!(
            "// The child of a growing list its index names at the current length, on line {line}: a\n\
             // designation of it (EXPR-7, GEN-21, TIME-10).\n\
             struct {name}\n\
             {{\n\
             {INDENT}static constexpr auto name = {};\n\
             {INDENT}static void eval(::hgraph::In<\"list\", {list}, ::hgraph::InputValidity::Unchecked> list_, ::hgraph::In<\"index\", {keyed}, ::hgraph::InputValidity::Unchecked> index_, ::hgraph::Out<::hgraph::REF<{element}>> {OUT})\n\
             {INDENT}{{\n\
             {INDENT}{INDENT}::{namespace}::select_element(list_, index_, {OUT});\n\
             {INDENT}}}\n\
             }};\n",
            names::string(&format!("{graph}:element"))
        );
        if let Some(context) = self.temporal.as_mut() {
            context.lifted.push(text);
        }
        Some((name, element))
    }

    /// The endpoint of `child`, a child of a temporal input that is a
    /// list, an element at any depth (TIME-1: "A
    /// child of a collection ... is an endpoint whether or not it is
    /// valid"), as the library's `Child` of it: `None` where it is no
    /// child of an input of a form of this family's. A child of `out` is
    /// not written yet: a read of `out` is reported (`endpoints`).
    fn child_endpoint(&mut self, scope: &mut Scope, child: &Expr) -> Option<String> {
        let ExprKind::Index { base, index } = &child.kind else {
            return None;
        };
        // TYPE-11: a window's value is read as an ordinary `list<V>` it
        // holds, no list whose children are endpoints: an index of it
        // reads that ordinary list (`windows`, `expressions`), and is no
        // child of an input of this family's form. TYPE-9: nor is an element
        // of the list that an atomic holds (`wholes`).
        let input = base.local_read().filter(|local| {
            self.role(*local) == Role::Input
                && !matches!(
                    scope.body.locals[*local].ty.omission_removed(),
                    Type::RollingWindow { .. } | Type::Atomic(_)
                )
        });
        let parent = match (&base.kind, input) {
            (_, Some(local)) => self.view(&scope.body.locals, local)?,
            (ExprKind::Index { .. }, None) => self.child_endpoint(scope, base)?,
            _ => return None,
        };
        let namespace = runtime::NAMESPACE;
        let shape = shape(&base.ty)?;
        match shape {
            // IDX-2, EXPR-2: C++ leaves argument order open. Hold the
            // selector written first whenever evaluation can be observed.
            Shape::Growing(_) | Shape::Fixed(..) if self.held_read(base, index) => {
                let held = names::temporary("parent", self.temporary());
                let at = names::temporary("index", self.temporary());
                let key_first = key_before_parent(base, index);
                let index = self.expression(scope, index);
                // An input's view, which hgraph does not copy, is named by
                // reference; a child of one is the value the library made.
                let kept = if base.local_read().is_some() {
                    "const auto&"
                } else {
                    "const auto"
                };
                let parent = format!("{kept} {held} = {parent};");
                let key = format!("const ::hgraph::Int {at} = {index};");
                let (first, second) = if key_first {
                    (key, parent)
                } else {
                    (parent, key)
                };
                Some(format!(
                    "[&]() {{ {first} {second} return ::{namespace}::child({held}, {at}); }}()"
                ))
            }
            Shape::Growing(_) | Shape::Fixed(..) => {
                let index = self.expression(scope, index);
                Some(format!("::{namespace}::child({parent}, {index})"))
            }
        }
    }

    /// The type of the endpoint `local` of a hook: an input's own, or the
    /// node's result for `out`.
    fn endpoint_type(&self, scope: &Scope, local: usize) -> Option<Type> {
        match self.role(local) {
            Role::Input => Some(scope.body.locals[local].ty.omission_removed().clone()),
            Role::Out => self
                .temporal
                .as_ref()
                .and_then(|context| context.result.clone()),
            _ => None,
        }
    }
}

impl Family for Lists {
    // TYPE-9: "Temporalization recursively maps tuples/structs to child
    // fields, lists to child positions". TYPE-10: "`list<T>` denotes a
    // growing shape; fixed sizes are nonnegative integer constants ... A
    // tuple retains positional identity and is not a fixed list alias":
    // hgraph's `TSL` of a child for each position, each of a form of its
    // own; a tuple's bundle is the `structs` family's.
    fn schema(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        // A list's form alone: a part's is asked of the dispatch point,
        // which asks this family again of no other type (`supported`).
        shape(ty)?;
        if !supported(emitter, ty) {
            return None;
        }
        match shape(ty)? {
            Shape::Growing(element) => {
                let child = emitter.temporal_schema_of(element)?;
                Some(format!("::hgraph::TSL<{child}>"))
            }
            Shape::Fixed(element, size) => {
                let child = emitter.temporal_schema_of(element)?;
                Some(format!("::hgraph::TSL<{child}, {size}>"))
            }
        }
    }

    // FN-3: a list wired as a constant publishes its whole value once,
    // through the list's own temporal shape (TIME-7), an empty growing one
    // among them, which is valid.
    fn constant(&self, emitter: &mut Emitter<'_>, ty: &Type, value: &str) -> Option<String> {
        let schema = self.schema(emitter, ty)?;
        let written = super::types::cpp_type(emitter.program, ty)?;
        Some(format!(
            "::{}::constant<{written}, {schema}>({WIRING}, {value})",
            runtime::NAMESPACE
        ))
    }

    // TIME-1: "A read of a struct, a tuple or a fixed list whole ...
    // requires `all_valid` of it ... A dictionary and an unsized list hold
    // what they hold: a read of one whole requires its `valid` and no
    // more", checked when it runs.
    fn read(&self, emitter: &mut Emitter<'_>, ty: &Type, view: &str) -> Option<String> {
        // A list's form alone: a part's is asked of the dispatch point,
        // which asks this family again of no other type (`supported`).
        shape(ty)?;
        if !supported(emitter, ty) {
            return None;
        }
        shape(ty)?;
        Some(format!("::{}::checked_whole({view})", runtime::NAMESPACE))
    }

    // TIME-7: "`return value` and `out = value` take a complete value of
    // the result's type T, published whole, or a `delta<T>` (TYPE-16),
    // published as that change": the library tells the two by their C++
    // types.
    fn publish(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        value: &str,
    ) -> Option<String> {
        // A list's form alone: a part's is asked of the dispatch point,
        // which asks this family again of no other type (`supported`).
        shape(ty)?;
        if !supported(emitter, ty) {
            return None;
        }
        shape(ty)?;
        Some(format!(
            "::{}::publish({view}, {value});",
            runtime::NAMESPACE
        ))
    }

    // END-3: "`delta_value(x)` gives what `x` published in the current
    // cycle"; its form taken from its place (ERR-14).
    fn delta(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        checked: bool,
    ) -> Option<String> {
        // A list's form alone: a part's is asked of the dispatch point,
        // which asks this family again of no other type (`supported`).
        shape(ty)?;
        if !supported(emitter, ty) {
            return None;
        }
        shape(ty)?;
        let native = if checked {
            "fn_delta_value_checked"
        } else {
            "fn_delta_value"
        };
        Some(format!("::{}::{native}({view})", runtime::NAMESPACE))
    }

    // TST-5: a cell is "written as a `return` is (TIME-7) ... a T,
    // published whole, or a `delta<T>`", the one compared with the value
    // the result holds once its cycle has published, the other with the
    // delta it published.
    fn cell(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        ty: &Type,
        value: &Expr,
        publication: Publication,
    ) -> Option<String> {
        // A list's form alone: a part's is asked of the dispatch point,
        // which asks this family again of no other type (`supported`).
        shape(ty)?;
        if !supported(emitter, ty) {
            return None;
        }
        shape(ty)?;
        let Some(written) = emitter.written_type(ty, value.at) else {
            return Some("0".to_string());
        };
        // TST-5, TYPE-11: the cell's delta is the trace's (`trace_types`).
        let types = emitter.held_and_delta(ty, written.clone(), value.at)?;
        let cell = emitter.expression(scope, value);
        let library = super::names::testing("");
        let library = library.trim_end_matches("::");
        if !publication.is_delta() {
            Some(format!(
                "{library}::Cell<{types}>{{{library}::Whole<{written}>{{{cell}}}}}"
            ))
        } else {
            Some(format!(
                "{library}::Cell<{types}>{{::std::in_place_index<0>, {cell}}}"
            ))
        }
    }

    fn expression(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        if !matches!(emitter.kind(), Some(Kind::Hook(_) | Kind::Lifted)) {
            return None;
        }
        let namespace = runtime::NAMESPACE;
        match &value.kind {
            // END-7: `all_valid` of an input or of `out` of this family's
            // form.
            ExprKind::Endpoint {
                operation: EndpointOperation::AllValid,
                inputs: Some(inputs),
            } if inputs.len() == 1 => {
                let ty = emitter.endpoint_type(scope, inputs[0])?;
                shape(&ty)?;
                let view = emitter.view(&scope.body.locals, inputs[0])?;
                Some(format!("::{namespace}::fn_all_valid({view})"))
            }
            // TIME-9: an operation on a child, `valid(values[2])`.
            ExprKind::ChildEndpoint { operation, child } => {
                let endpoint = emitter.child_endpoint(scope, child)?;
                scope.read = true;
                scope.acted = true;
                // TIME-10: a position of an observed list is read with the
                // designation of the list.
                let observed = if matches!(
                    *operation,
                    EndpointOperation::DeltaValue | EndpointOperation::Modified
                ) {
                    emitter.observation_of(child)
                } else {
                    None
                };
                match native(*operation) {
                    Some(native) => Some(match observed {
                        Some(observed) => {
                            format!("::{namespace}::{native}({endpoint}, {observed})")
                        }
                        None => format!("::{namespace}::{native}({endpoint})"),
                    }),
                    None => Some(emitter.missing_reason(
                        value.at,
                        reasons::with(&reasons::CHILD_OPERATION, &[&operation.name()]),
                    )),
                }
            }
            // TIME-9: a child given to an `endpoint<T>` parameter.
            ExprKind::ChildEndpointOf(child) => {
                let endpoint = emitter.child_endpoint(scope, child)?;
                scope.acted = true;
                Some(endpoint)
            }
            // ERR-14: "a child that is not valid fails the read with
            // `value.unset_read`. Where `result` is true the place expects
            // a `result<T, error>`".
            ExprKind::CheckedChild {
                read,
                result,
                admitted,
            } => {
                let endpoint = emitter.child_endpoint(scope, read)?;
                scope.read = true;
                scope.acted = true;
                let native = checked_reader(emitter, scope, read, *admitted, *result);
                Some(format!("::{namespace}::{native}({endpoint})"))
            }
            // ERR-14: `delta_value` of a child where its place takes a
            // `result`.
            ExprKind::CheckedDelta(read) => match &read.kind {
                ExprKind::ChildEndpoint {
                    operation: EndpointOperation::DeltaValue,
                    child,
                } => {
                    let endpoint = emitter.child_endpoint(scope, child)?;
                    scope.acted = true;
                    Some(emitter.checked_delta(scope, child, &endpoint))
                }
                _ => None,
            },
            // TIME-1: a child read at a constant index, which the analyser
            // has proved admitted, read as its form reads it, and checked
            // again when it runs.
            ExprKind::Index { .. } => {
                let endpoint = emitter.child_endpoint(scope, value)?;
                scope.read = true;
                scope.acted = true;
                // TIME-9: an optional child that is not valid is null.
                let native = if optional_child(emitter, scope, value) {
                    "admitted_value"
                } else {
                    "checked_whole"
                };
                Some(format!("::{namespace}::{native}({endpoint})"))
            }
            _ => None,
        }
    }
}
