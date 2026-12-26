//! Writes what a hook reads of its endpoints and its capabilities: the
//! payload of a temporal input, core's operations on an endpoint, and
//! the properties of a capability. Part of the transpiler, the last
//! stage; a family of the dispatch point (`forms`).
//!
//! | HGL | C++ |
//! | --- | --- |
//! | A `signal` or `signal?` input (TYPE-12, TYPE-14) | hgraph's payload-free `SIGNAL` |
//! | `price`, a temporal input read in a hook (TIME-1) | its temporal form's checked read of the view, `::hglrt::checked_value(price)` for a scalar |
//! | `key`, a `const` parameter read in a hook | `key.value()`, the node's `hgraph::Scalar` |
//! | `valid(a)`, `valid(a, b)`, `valid()`, `valid([])` (END-1) | `::hglrt::fn_valid(a)`, each of them, every temporal input, `true` |
//! | `modified(a)`, `modified(a, b)`, `modified()` (END-2) | `::hglrt::fn_modified(a)`, any of them, any temporal input |
//! | `delta_value(a)` (END-3, ERR-14) | the plain read, or the read whose place takes a `result` where the analyser recorded it so ([`ExprKind::CheckedDelta`]): `::hglrt::fn_delta_value(a)`, `fn_delta_value_checked(a)` for a scalar |
//! | `last_modified(a)` (END-6) | `::hglrt::fn_last_modified(a)` |
//! | `invalidate(out)` (END-4) | `::hglrt::fn_invalidate(out_)`, marked in `invalidated_` where a handler also writes `out` (TIME-7, `nodes`) |
//! | `invalidate(out.bid)`, `invalidate(out[i])` (END-11) | `::hglrt::invalidate_part(out_, {0}, where)`, the field or position at each step, or `invalidated_.part(...)` where a handler also writes `out` |
//! | `is_active(a)`, an `endpoint<T>` argument of a native (TIME-9, TYPE-12) | `::hglrt::fn_is_active(a)`: the view itself, which the natives take as it is |
//! | `inject buffer_pool` (TIME-13) | `::hglrt::run_pools::own()`, the pool of the run under way, which hgraph has no view of |
//! | `clock.evaluation_time`, a property of a capability (CAP-1) | `clock.evaluation_time()`: the library's capability, made at the top of the hook |
//!
//! `is_active`, `activate` and `passivate` of an input are the `activity`
//! family's, `scheduled()` and `modified([])` read as a value in a
//! handler the `scheduling` family's, and `all_valid` of a window the
//! `windows` family's. Any other `all_valid`, and `modified([])` read as a
//! value elsewhere, are not written yet, and are reported.

use hgl_analyser::hir::{EndpointOperation, Expr, ExprKind, Local, LocalId, Stmt, Value};
use hgl_analyser::{DeclarationKind, Detail, Injectable, NamedKind, Program, Type};

use super::Emitter;
use super::forms::Family;
use super::names::temporary;
use super::nodes::{Kind, OUT, Role};
use super::statements::Scope;
use super::structs::endpoint_type;
use super::values::INDENT;
use crate::runtime;

/// The capability an `inject` binds (TIME-8), as the hook's hgraph
/// view of it and the library's type made from that (`capabilities.h`).
/// The borrowed logger and clock views supply CAP-2 and CAP-3.
/// `None` for `scheduler` and `alarm`, which the timers' work writes, for
/// `buffer_pool`, which has no view, and for any other capability.
pub(super) fn capability(injected: Injectable) -> Option<(&'static str, &'static str)> {
    Some(match injected {
        Injectable::Clock => ("::hgraph::EvaluationClockView", "::hglrt::Clock"),
        Injectable::Logger => ("::hgraph::LoggerView", "::hglrt::Logger"),
        Injectable::GlobalState => ("::hgraph::GlobalStateView", "::hglrt::GlobalState"),
        _ => return None,
    })
}

/// True for the name of core's type of the id of a client or a request
/// (CSVC-23).
pub(super) fn is_id(name: &str) -> bool {
    matches!(name, "requestor_id" | "request_id")
}

/// The C++ type of the native type `declaration` of `module`, where it
/// is one of core's capabilities (CAP-1) or the id of a client or a
/// request of a service (CSVC-23): the library's own, `::hglrt::Clock`.
/// `None` for any other.
pub(super) fn capability_type(
    program: &Program,
    module: usize,
    declaration: usize,
) -> Option<String> {
    let declared = &program.modules[module].declarations[declaration];
    let core = Some(module) == program.core();
    let known = [
        "Logger",
        "Clock",
        "Scheduler",
        "Alarm",
        "GlobalState",
        "RunConfig",
        BUFFER_POOL,
        "requestor_id",
        "request_id",
    ]
    .contains(&declared.name.as_str());
    (core && known && declared.kind == DeclarationKind::NativeType)
        .then(|| format!("::{}::{}", runtime::NAMESPACE, declared.name))
}

/// The name of core's type of a buffer pool, the library's too.
const BUFFER_POOL: &str = "BufferPool";

/// True where `ty` is core's `BufferPool` (TIME-13).
pub(super) fn pool(program: &Program, ty: &Type) -> bool {
    matches!(ty, Type::Named { module, declaration, .. }
        if program.modules[*module].declarations[*declaration].name == BUFFER_POOL
            && capability_type(program, *module, *declaration).is_some())
}

/// The endpoints' family.
pub(super) struct Endpoints;

/// One step of a place in a node's `out`.
enum PlaceStep<'e> {
    /// The field at this place in its struct.
    Field(usize),
    /// The part at `index` of a value of the type `of`.
    Index { of: &'e Type, index: &'e Expr },
}

/// The local that `place` is in, and each step from there to it, the outermost
/// first; none where it is no place of fields and indices alone.
fn place_steps(place: &Expr) -> Option<(LocalId, Vec<PlaceStep<'_>>)> {
    let (base, step) = match &place.kind {
        ExprKind::Field { base, member } => (base, PlaceStep::Field(*member)),
        ExprKind::Index { base, index } => (
            base,
            PlaceStep::Index {
                of: &base.ty,
                index,
            },
        ),
        _ => return Some((place.local_read()?, Vec::new())),
    };
    let (root, mut steps) = place_steps(base)?;
    steps.push(step);
    Some((root, steps))
}

/// The position of each field or tuple position on the way from a local to
/// `place`, a part of it; none where a step is any other.
pub(super) fn constant_path(place: &Expr) -> Option<Vec<usize>> {
    let (_, steps) = place_steps(place)?;
    steps
        .into_iter()
        .map(|step| match step {
            PlaceStep::Field(member) => Some(member),
            PlaceStep::Index {
                of: Type::Tuple(_),
                index,
            } => match index.kind {
                ExprKind::Literal(Value::Int(position)) => usize::try_from(position).ok(),
                _ => None,
            },
            PlaceStep::Index { .. } => None,
        })
        .collect()
}

/// EXPR-2, IDX-2: a written getitem_ can give the key before the
/// parent. Endpoint paths keep both operands in their original spans
/// so that a binding can capture each selector in written order.
pub(super) fn key_before_parent(base: &Expr, index: &Expr) -> bool {
    base.at.file == index.at.file && index.at.span.end <= base.at.span.start
}

impl Emitter<'_> {
    /// The typed locator passed to a value helper that captures a
    /// bound child (ERR-14, FN-14). A copy still refers to the same endpoint.
    pub(super) fn bound_child_type(
        &mut self,
        ty: &Type,
        at: hgl_diagnostics::Location,
    ) -> Option<String> {
        let schema = self.temporal_schema(ty, at)?;
        self.note_types(ty);
        Some(format!("::{}::BoundChild<{schema}>", runtime::NAMESPACE))
    }

    /// The view chosen by an ERR-14 read or metadata operation. At a
    /// bound endpoint the arguments have already been captured.
    pub(super) fn read_endpoint_view(
        &mut self,
        scope: &mut Scope,
        endpoint: &Expr,
    ) -> Option<String> {
        let at = self.source_location(endpoint.at);
        self.endpoint_view(scope, endpoint, &mut None, &at)
    }

    /// `invalidate` of `place`, a part of the node's `out` (END-11).
    pub(super) fn invalidated_part(&mut self, scope: &mut Scope, place: &Expr) -> String {
        let Some(path) = self.part_path(scope, place) else {
            return self.missing(place.at, "`invalidate` of a dictionary's entry");
        };
        scope.acted = true;
        let at = self.source_location(place.at);
        self.invalidate_part(&path, &at)
    }

    /// The field, or the position as C++ gives it, at each step from the node's
    /// `out` to `place`; none through a dictionary's entry.
    fn part_path(&mut self, scope: &mut Scope, place: &Expr) -> Option<Vec<String>> {
        let (root, steps) = place_steps(place)?;
        if self.role(root) != Role::Out {
            return None;
        }
        steps
            .into_iter()
            .map(|step| match step {
                PlaceStep::Field(member) => Some(member.to_string()),
                PlaceStep::Index {
                    of: Type::List { .. } | Type::Tuple(_),
                    index,
                } => Some(self.expression(scope, index)),
                PlaceStep::Index { .. } => None,
            })
            .collect()
    }

    /// Walk an endpoint path. At a binding every variable position or
    /// key is evaluated immediately and captured by value. The view is
    /// resolved at use with that use's location for a bounds failure.
    fn endpoint_view(
        &mut self,
        scope: &mut Scope,
        endpoint: &Expr,
        captures: &mut Option<Vec<String>>,
        where_: &str,
    ) -> Option<String> {
        let lib = runtime::NAMESPACE;
        match &endpoint.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                self.view(&scope.body.locals, *local)
            }
            ExprKind::BoundChild(local) => {
                let name = scope.local(*local);
                Some(format!("{name}({where_})"))
            }
            ExprKind::Field { base, member }
                if matches!(
                    base.ty,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                ) =>
            {
                let parent = self.endpoint_view(scope, base, captures, where_)?;
                Some(format!("::{lib}::child<{member}>({parent})"))
            }
            ExprKind::Index { base, index } => {
                if matches!(base.ty, Type::Tuple(_)) {
                    let parent = self.endpoint_view(scope, base, captures, where_)?;
                    let ExprKind::Literal(Value::Int(position)) = index.kind else {
                        return None;
                    };
                    return Some(format!("::{lib}::child<{position}>({parent})"));
                }
                if !matches!(base.ty, Type::List { .. } | Type::Dict { .. }) {
                    return None;
                }
                let path = |parent: &str, position: &str| match base.ty {
                    Type::List { .. } => format!("::{lib}::child({parent}, {position}, {where_})"),
                    Type::Dict { .. } => format!("::{lib}::keyed_child({parent}, {position})"),
                    _ => unreachable!("an index into a list or dictionary"),
                };
                // TIME-9, EXPR-2: a binding captures selectors now, while
                // a direct read evaluates them in its own expression.
                if key_before_parent(base, index) {
                    let selected = temporary("selector", self.temporary());
                    let key = self.expression(scope, index);
                    let declaration = format!("const auto {selected} = {key};");
                    if let Some(names) = captures {
                        scope.before.push(declaration);
                        names.push(selected.clone());
                        let parent = self.endpoint_view(scope, base, captures, where_)?;
                        return Some(path(&parent, &selected));
                    }
                    let parent = self.endpoint_view(scope, base, captures, where_)?;
                    let view = path(&parent, &selected);
                    return Some(format!("[&]() {{ {declaration} return {view}; }}()"));
                }
                let parent = self.endpoint_view(scope, base, captures, where_)?;
                let index_code = self.expression(scope, index);
                if let Some(captures) = captures {
                    let held = temporary("selector", self.temporary());
                    scope
                        .before
                        .push(format!("const auto {held} = {index_code};"));
                    captures.push(held.clone());
                    return Some(path(&parent, &held));
                }
                // EXPR-2: the parent is written first here.
                if self.held_read(base, index) {
                    let held = temporary("parent", self.temporary());
                    let selected = temporary("selector", self.temporary());
                    let view = path(&held, &selected);
                    return Some(format!(
                        "[&]() {{ const auto& {held} = {parent}; const auto {selected} = {index_code}; return {view}; }}()"
                    ));
                }
                Some(path(&parent, &index_code))
            }
            _ => None,
        }
    }
}

/// True where a child is a previously bound endpoint, or derives from
/// one through another projection. Existing direct reads use their families.
/// The local that the row `local`, bound in the body `scope` is writing, was
/// taken from, or `None` where `local` is not such a row (END-8).
fn bound_root(scope: &Scope, local: usize) -> Option<usize> {
    hgl_lower::nodes::bound_roots(scope.body)
        .into_iter()
        .find(|&(held, _)| held == local)
        .map(|(_, root)| root)
}

fn bound_child(value: &Expr) -> bool {
    matches!(value.place_root().kind, ExprKind::BoundChild(_))
}

/// True where `value` is a part of what an atomic or a window holds, `o.q`
/// after `let o = book["a"]`: a member of that value and no endpoint (TYPE-9,
/// TYPE-11).
fn part_of_payload(emitter: &Emitter, scope: &Scope, value: &Expr) -> bool {
    let mut part = value;
    while let ExprKind::Field { base, .. } | ExprKind::Index { base, .. } = &part.kind {
        if matches!(
            declared_child(emitter, scope, base),
            Some(Type::Atomic(_) | Type::RollingWindow { .. })
        ) {
            return true;
        }
        part = base;
    }
    false
}

impl Family for Endpoints {
    fn schema(&self, _emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        // TYPE-12: a signal only observes ticks. TYPE-14: the optional mark
        // affects omission and leaves the schema unchanged.
        matches!(ty.omission_removed(), Type::Signal).then(|| "::hgraph::SIGNAL".to_string())
    }

    fn expression(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        let locals = &scope.body.locals;
        let lib = runtime::NAMESPACE;
        match &value.kind {
            ExprKind::BoundChild(_) | ExprKind::Field { .. } | ExprKind::Index { .. }
                if bound_child(value) && !part_of_payload(emitter, scope, value) =>
            {
                let view = emitter.read_endpoint_view(scope, value)?;
                let at = emitter.source_location(value.at);
                scope.read = true;
                scope.acted = true;
                // TIME-9: this read is admitted, as one at a selector known
                // when it runs is a `CheckedChild` below (ERR-14).
                let native = if optional_child(emitter, scope, value) {
                    "admitted_result"
                } else {
                    "checked_whole_result"
                };
                Some(format!(
                    "::{lib}::read_bound_child(::{lib}::{native}({view}), {at})"
                ))
            }
            ExprKind::ChildEndpointOf(child) if bound_child(child) => {
                let view = emitter.read_endpoint_view(scope, child)?;
                scope.acted = true;
                Some(view)
            }
            // TIME-1: an entry or an element of `out`, `out["a"]` or
            // `out[0]`, is a child endpoint, read under its own admission:
            // not written yet, though `out` itself is read whole below.
            ExprKind::Index { .. } if collection_out_child(emitter, locals, value) => {
                Some(emitter.missing(value.at, "a read of `out`"))
            }
            ExprKind::ChildEndpoint { operation, child } => {
                let view = emitter.read_endpoint_view(scope, child)?;
                scope.acted = true;
                let native = operation.name();
                if *operation == EndpointOperation::DeltaValue {
                    let at = emitter.source_location(value.at);
                    if bound_child(child) {
                        // A bound child reads with the designation of the
                        // list it was taken from (TIME-10, END-8).
                        let checked = emitter.checked_delta(scope, child, &view);
                        Some(format!("::{lib}::read_bound_child({checked}, {at})"))
                    } else if let Some(observed) = emitter.observation_of(child) {
                        // TIME-10: a position of an observed list is read
                        // with the designation of the list.
                        Some(format!("::{lib}::fn_delta_value({view}, {observed}, {at})"))
                    } else {
                        Some(format!("::{lib}::fn_delta_value({view}, {at})"))
                    }
                } else if *operation == EndpointOperation::Modified
                    && let Some(observed) = emitter.observation_of(child)
                {
                    // TIME-10: a valid position of a list given to the reader
                    // is modified for it, quiet as it may be.
                    Some(format!("::{lib}::fn_modified({view}, {observed})"))
                } else if *operation == EndpointOperation::Modified
                    && let Some(taking) = emitter.helper_taking(scope, child)
                {
                    // FN-14, TIME-10: a helper reads a bound row with the
                    // standing its caller took at the capture.
                    Some(format!(
                        "::{lib}::fn_modified_sampled({view}, {taking} != ::{lib}::detail::taking::kept)"
                    ))
                } else {
                    Some(format!("::{lib}::fn_{native}({view})"))
                }
            }
            ExprKind::CheckedChild {
                read,
                result,
                admitted,
            } => {
                let view = emitter.read_endpoint_view(scope, read)?;
                scope.read = true;
                scope.acted = true;
                let bound = bound_child(read);
                let native = checked_reader(emitter, scope, read, *admitted, *result || bound);
                if *result {
                    Some(format!("::{lib}::{native}({view})"))
                } else {
                    let at = emitter.source_location(value.at);
                    if bound {
                        Some(format!(
                            "::{lib}::read_bound_child(::{lib}::{native}({view}), {at})"
                        ))
                    } else {
                        Some(format!("::{lib}::{native}({view}, {at})"))
                    }
                }
            }
            ExprKind::CheckedWhole(read) => {
                let view = emitter.read_endpoint_view(scope, read)?;
                scope.read = true;
                scope.acted = true;
                Some(format!("::{lib}::checked_whole_result({view})"))
            }
            ExprKind::Local(local) | ExprKind::Narrowed(local) => match emitter.role(*local) {
                // TIME-1: a payload read, as the input's temporal form
                // reads it.
                Role::Input => {
                    scope.read = true;
                    scope.acted = true;
                    let declared = &locals[*local];
                    let view = scope.local(*local);
                    if value.is_narrowed() {
                        return Some(
                            emitter.missing(value.at, "a read of an input narrowed by a test"),
                        );
                    }
                    Some(emitter.temporal_read(&declared.ty, &view, value.at))
                }
                // FN-1: the value as the node's `hgraph::Scalar` holds it
                // (`configuration`); ERR-12: "a binding a test has proved is
                // not null is read as its payload's type there".
                Role::Config => {
                    scope.read = true;
                    let declared = &locals[*local];
                    let read = super::configuration::read(
                        emitter.program,
                        &declared.ty,
                        &scope.local(*local),
                    );
                    Some(if value.is_narrowed() {
                        format!("(*{read})")
                    } else {
                        read
                    })
                }
                // TIME-7: scalar writes update the output view used by the hook.
                Role::Out if matches!(locals[*local].ty, Type::Scalar(_)) => {
                    scope.read = true;
                    scope.acted = true;
                    Some(format!("::{lib}::checked_whole({OUT})"))
                }
                // TIME-7: "`inject out` exposes that same result for
                // reads": a dictionary or a list result is read whole, as
                // its temporal form reads an input (TIME-1). A read of `out`
                // keeps the keyed result's writes unstaged (`keyed`), so
                // the view holds what the hook has written so far.
                Role::Out if matches!(locals[*local].ty, Type::Dict { .. } | Type::List { .. }) => {
                    scope.read = true;
                    scope.acted = true;
                    Some(emitter.temporal_read(&locals[*local].ty, OUT, value.at))
                }
                Role::Out => Some(emitter.missing(value.at, "a read of `out`")),
                Role::Plain | Role::Connection => None,
            },
            ExprKind::EndpointOf(local) => match emitter.view(locals, *local) {
                Some(view) => Some(view),
                None => Some(emitter.missing(value.at, "this endpoint")),
            },
            ExprKind::Endpoint { operation, inputs } => Some(endpoint(
                emitter,
                scope,
                value,
                *operation,
                inputs.as_deref(),
            )),
            // ERR-14: the analyser records where the place of a
            // `delta_value` takes a `result`.
            ExprKind::CheckedDelta(read) => match &read.kind {
                ExprKind::ChildEndpoint { child, .. } => {
                    let view = emitter.read_endpoint_view(scope, child)?;
                    scope.acted = true;
                    Some(emitter.checked_delta(scope, child, &view))
                }
                ExprKind::Endpoint {
                    operation: EndpointOperation::DeltaValue,
                    inputs: Some(inputs),
                } if inputs.len() == 1 => {
                    scope.acted = true;
                    Some(emitter.delta_value(locals, inputs[0], true, read.at))
                }
                _ => Some(emitter.missing(value.at, "this read of a delta into a `result`")),
            },
            // CAP-1: "A property is read as an ordinary value": a member
            // function of the library's capability, of the property's
            // name.
            ExprKind::Field { base, member } => {
                let Type::Named {
                    module,
                    declaration,
                    ..
                } = &base.ty
                else {
                    return None;
                };
                let Some(Detail::Native(native)) =
                    emitter.program.modules[*module].details.get(*declaration)
                else {
                    return None;
                };
                // NATIVE-6: a type of the program's own is its provider's.
                if Some(*module) != emitter.program.core() {
                    let read = emitter.expression(scope, base);
                    scope.acted = true;
                    return Some(emitter.native_property_read(&base.ty, *member, &read, value.at));
                }
                capability_type(emitter.program, *module, *declaration)?;
                // The library names each capability method directly as core
                // names the property (`evaluation_time`, `start`, `end`, `length`).
                let property = &native.properties.get(*member)?.name;
                let base = emitter.expression(scope, base);
                scope.acted = true;
                Some(format!("({base}).{property}()"))
            }
            _ => None,
        }
    }

    // END-4: `invalidate(out)` stands as a statement of its own.
    fn statement(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) -> bool {
        if let Stmt::Declare {
            local,
            value:
                Some(Expr {
                    kind: ExprKind::ChildEndpointOf(child),
                    ..
                }),
        } = statement
            && matches!(scope.body.locals[*local].ty, Type::Endpoint(_))
        {
            let name = scope.local(*local);
            let mut captures = Some(Vec::new());
            let at = temporary("read_at", emitter.temporary());
            if let Some(view) = emitter.endpoint_view(scope, child, &mut captures, &at) {
                let captured = captures.expect("a binding records its selectors");
                let captures = if captured.is_empty() {
                    "&".to_string()
                } else {
                    format!("&, {}", captured.join(", "))
                };
                let indent = INDENT.repeat(depth);
                text.push_str(&format!(
                    "{indent}const auto {name} = [{captures}]([[maybe_unused]] ::std::source_location {at}) {{ return {view}; }};\n"
                ));
            } else {
                emitter.unsupported(child.at, "this child endpoint binding");
            }
            return true;
        }
        let Stmt::Expr(
            value @ Expr {
                kind:
                    ExprKind::Endpoint {
                        operation: EndpointOperation::Invalidate,
                        ..
                    }
                    | ExprKind::ChildEndpoint {
                        operation: EndpointOperation::Invalidate,
                        ..
                    },
                ..
            },
        ) = statement
        else {
            return false;
        };
        let written = emitter.expression(scope, value);
        text.push_str(&format!("{}{written};\n", INDENT.repeat(depth)));
        true
    }
}

/// Whether `value` is an entry or an element, at any depth, of `out` of
/// a dictionary or a list result, as `out["a"]` or `out[0]`.
fn collection_out_child(emitter: &Emitter<'_>, locals: &[Local], value: &Expr) -> bool {
    matches!(
        value.place_root().kind,
        ExprKind::Local(local) | ExprKind::Narrowed(local)
            if emitter.role(local) == Role::Out
                && matches!(locals[local].ty, Type::Dict { .. } | Type::List { .. })
    )
}

/// The operation `operation` on `inputs`, `value` as the analyser read
/// it (TIME-9; core's END-1 to END-10), in a hook.
fn endpoint(
    emitter: &mut Emitter<'_>,
    scope: &mut Scope<'_>,
    value: &Expr,
    operation: EndpointOperation,
    inputs: Option<&[usize]>,
) -> String {
    if !matches!(emitter.kind(), Some(Kind::Hook(_) | Kind::Lifted)) {
        return emitter.missing(value.at, &format!("`{}` here", operation.name()));
    }
    let locals = &scope.body.locals;
    // With no argument, every temporal input (TIME-3).
    let every: Vec<usize> = (0..locals.len())
        .filter(|&local| emitter.role(local) == Role::Input)
        .collect();
    let named: &[usize] = inputs.unwrap_or(&every);
    let views: Option<Vec<String>> = named
        .iter()
        .map(|&local| {
            if operation == EndpointOperation::Invalidate {
                emitter.view(locals, local)
            } else {
                emitter.metadata_view(locals, local)
            }
        })
        .collect();
    let Some(views) = views else {
        return emitter.missing(value.at, &format!("`{}` of this", operation.name()));
    };
    let native = |name: &str, view: &str| format!("::{}::{name}({view})", runtime::NAMESPACE);
    match operation {
        // END-1: "valid(x)" of each named; `valid([])` requires none.
        EndpointOperation::Valid => match views.as_slice() {
            [] => "true".to_string(),
            [one] => native("fn_valid", one),
            several => format!(
                "({})",
                several
                    .iter()
                    .map(|view| native("fn_valid", view))
                    .collect::<Vec<_>>()
                    .join(" && ")
            ),
        },
        // END-2, TIME-3: "`modified(a, b)` ... requires a publication on
        // at least one of them". `modified([])` read as a value is the
        // timers' work (TIME-3).
        EndpointOperation::Modified => {
            let tests: Vec<String> = named
                .iter()
                .zip(&views)
                .map(|(&local, view)| emitter.modified_test(local, view))
                .collect();
            match tests.as_slice() {
                [] => emitter.missing(value.at, "`modified([])` as a value"),
                [one] => one.clone(),
                several => format!("({})", several.join(" || ")),
            }
        }
        EndpointOperation::DeltaValue if named.len() == 1 => {
            scope.acted = true;
            emitter.delta_value(locals, named[0], false, value.at)
        }
        EndpointOperation::LastModified if views.len() == 1 => emitter
            .own_last_modified(named[0])
            .unwrap_or_else(|| native("fn_last_modified", &views[0])),
        EndpointOperation::Invalidate
            if views.len() == 1 && emitter.role(named[0]) == Role::Out =>
        {
            scope.acted = true;
            let invalidation = emitter
                .invalidate_result()
                .unwrap_or_else(|| native("fn_invalidate", &views[0]));
            emitter.marked(invalidation)
        }
        _ => emitter.missing(value.at, &format!("`{}` here", operation.name())),
    }
}

impl Emitter<'_> {
    /// The arguments that give a read the designation of the observed list
    /// `local` (TIME-10, TYPE-16e.1): its observer, and whether the node held a
    /// designation before this evaluation. `None` where the list is not observed.
    fn observation(&self, local: usize) -> Option<String> {
        self.temporal
            .as_ref()
            .is_some_and(|context| context.observed.contains(&local))
            .then(|| {
                format!(
                    "{}, {}",
                    super::names::input_observer(local),
                    super::names::input_held(local)
                )
            })
    }

    /// `modified` of the whole input `local`, read through `view`: a list
    /// the node observes is modified too where it was given another one that
    /// has something valid (TIME-3, TIME-10, END-10).
    pub(super) fn modified_test(&self, local: usize, view: &str) -> String {
        let lib = runtime::NAMESPACE;
        match self.observation(local) {
            Some(observed) => format!("::{lib}::fn_modified({view}, {observed})"),
            None => format!("::{lib}::fn_modified({view})"),
        }
    }

    /// The standing, as a C++ expression, that a value helper was given for
    /// the list of the bound row `child` it reads (`list.taking()`, TIME-10,
    /// END-8), or `None` where the read is a node's own (it has its observer,
    /// or reads the plain view) and not a helper's. A row the helper binds
    /// itself (`let item = q[0]`) reads with the standing of the parameter it
    /// was taken from.
    pub(super) fn helper_taking(&self, scope: &Scope, child: &Expr) -> Option<String> {
        if self.temporal.is_some() {
            return None;
        }
        let ExprKind::BoundChild(local) = child.place_root().kind else {
            return None;
        };
        let parameter = bound_root(scope, local).unwrap_or(local);
        Some(format!("{}.taking()", scope.local(parameter)))
    }

    /// `fn_delta_value_checked` of the view `view` of the child `child` (ERR-14),
    /// with the designation of its list where the node observes it, or the
    /// standing a helper was given (TIME-10, END-3, END-8), or plain.
    pub(super) fn checked_delta(&self, scope: &Scope, child: &Expr, view: &str) -> String {
        let lib = runtime::NAMESPACE;
        if let Some(observed) = self.observation_of(child) {
            format!("::{lib}::fn_delta_value_checked({view}, {observed})")
        } else if let Some(taking) = self.helper_taking(scope, child) {
            format!("::{lib}::fn_delta_value_checked_as({view}, {taking})")
        } else {
            format!("::{lib}::fn_delta_value_checked({view})")
        }
    }

    /// The standing, as a C++ expression, to give a value helper with `local`,
    /// a row (`let row = q[0]`) or a list it is given the endpoint of, or
    /// `None` where `local` carries its standing already or has none
    /// (TIME-10, FN-14, END-8). A node says it of a list it observes; a helper
    /// says it of a row it bound itself, whose selector does not hold it.
    pub(super) fn taking_for(&self, scope: &Scope, local: usize) -> Option<String> {
        let Some(context) = self.temporal.as_ref() else {
            let parameter = bound_root(scope, local)?;
            return Some(format!("{}.taking()", scope.local(parameter)));
        };
        let root = context
            .bound_roots
            .iter()
            .find(|(held, _)| *held == local)
            .map_or(local, |&(_, root)| root);
        let observed = self.observation(root)?;
        Some(format!("::{}::fn_taking({observed})", runtime::NAMESPACE))
    }

    /// [`Self::observation`] of the list a child path `child` (`q[0]`) is
    /// rooted at.
    pub(super) fn observation_of(&self, child: &Expr) -> Option<String> {
        let bound = self
            .temporal
            .as_ref()
            .map_or(&[][..], |context| context.bound_roots.as_slice());
        self.observation(hgl_lower::nodes::child_root(child, bound)?)
    }

    /// `delta_value` of `local`, of `locals` (END-3), in the form its
    /// place takes: the plain read, or, where `checked`, the read whose
    /// place takes `result<delta<T>, error>` (ERR-14), as the analyser
    /// records it with [`ExprKind::CheckedDelta`]. This is the one place
    /// the form is chosen; the endpoint's temporal form writes each.
    pub(super) fn delta_value(
        &mut self,
        locals: &[Local],
        local: usize,
        checked: bool,
        at: hgl_diagnostics::Location,
    ) -> String {
        let Some(view) = self.metadata_view(locals, local) else {
            return self.missing(at, "`delta_value` of this");
        };
        let ty = match self.role(local) {
            Role::Out => match self
                .temporal
                .as_ref()
                .and_then(|context| context.result.clone())
            {
                Some(result) => result,
                None => return self.missing(at, "`delta_value` of this"),
            },
            _ => locals[local].ty.clone(),
        };
        if let Some(form) = self.input_reader(local).cloned() {
            let underlying = &form.reads[0];
            let value = self.temporal_read(&underlying.input, &view, at);
            let value = self.apply_reader_chain(&form.reads, &value);
            let delta = Type::delta(ty);
            let Some(written) = self.written_type(&delta, at) else {
                return "0".to_string();
            };
            let library = runtime::NAMESPACE;
            let missing = "\"the delta of an endpoint that has none in the cycle is read\"";
            let held = format!("{written}{{{value}}}");
            return if checked {
                format!(
                    "[&]() -> ::{library}::result<{written}> {{ if (!::{library}::has_delta({view})) return ::std::unexpected(::{library}::make_error({missing}, ::std::string{{::{library}::codes::unset_read}})); return {held}; }}()"
                )
            } else {
                format!(
                    "[&]() -> {written} {{ if (!::{library}::has_delta({view})) ::{library}::unset_read({missing}); return {held}; }}()"
                )
            };
        }
        // TIME-10, TYPE-16e.1: a fixed list's delta is read with the
        // observer of the list it designates.
        let view = if let Some(observed) = self.observation(local) {
            format!("{view}, {observed}")
        } else {
            view
        };
        self.temporal_delta(&ty, &view, checked, at)
    }
}

/// True where an admitted read of the child `value` is null while the child is
/// not valid, and is written as `::hglrt::admitted_value` (TIME-9): its type
/// is `T?` or `atomic<T?>` (TYPE-4). The mark of a signal's or a window's type
/// affects omission alone (TYPE-14). This may be a dictionary's own entry: a
/// helper that captured the child (FN-14) does not say here whether it is.
/// The library knows, and fails the read of an entry that is not valid
/// (`Child::entry`, TIME-1).
pub(super) fn optional_child(emitter: &Emitter, scope: &Scope, value: &Expr) -> bool {
    match declared_child(emitter, scope, value) {
        Some(Type::Nullable(held)) => !matches!(*held, Type::Signal | Type::RollingWindow { .. }),
        Some(Type::Atomic(held)) => matches!(*held, Type::Nullable(_)),
        _ => false,
    }
}

/// The library's reader of a child whose read is checked when it runs
/// (ERR-14), in the form of a `result` or as the value. TIME-9: where
/// `all_valid` of its parent admits it, an optional child that is not valid
/// is null.
pub(super) fn checked_reader(
    emitter: &Emitter,
    scope: &Scope,
    read: &Expr,
    admitted: bool,
    result: bool,
) -> &'static str {
    match (admitted && optional_child(emitter, scope, read), result) {
        (true, true) => "admitted_result",
        (true, false) => "admitted_value",
        (false, true) => "checked_whole_result",
        (false, false) => "checked_whole",
    }
}

/// The type the child `value` of an input, of `out` or of a bound child is
/// declared with, through structs, tuples, lists and dictionaries. `None`
/// for a part of what an atomic, a window or a nullable holds, which is no
/// endpoint (TYPE-9, TYPE-11, TYPE-14).
pub(super) fn declared_child(emitter: &Emitter, scope: &Scope, value: &Expr) -> Option<Type> {
    let locals = &scope.body.locals;
    if let Some(local) = value.local_read() {
        return endpoint_type(emitter, locals, local);
    }
    match &value.kind {
        ExprKind::BoundChild(local) => match &locals[*local].ty {
            // TYPE-14: a `?` that says the input may be left out is no part of
            // the endpoint's type.
            Type::Endpoint(declared) => Some(declared.omission_removed().clone()),
            _ => None,
        },
        ExprKind::Field { base, member } => emitter
            .program
            .field_types(&declared_child(emitter, scope, base)?)?
            .get(*member)
            .cloned(),
        ExprKind::Index { base, index } => match declared_child(emitter, scope, base)? {
            Type::List { element: child, .. } | Type::Dict { value: child, .. } => Some(*child),
            Type::Tuple(positions) => {
                let ExprKind::Literal(Value::Int(position)) = index.kind else {
                    return None;
                };
                positions.get(usize::try_from(position).ok()?).cloned()
            }
            _ => None,
        },
        _ => None,
    }
}
