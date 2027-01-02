//! Writes what a hook reads of its endpoints and its capabilities: the
//! payload of a temporal input, core's operations on an endpoint, and
//! the properties of a capability. Part of the transpiler, the last
//! stage; a family of the dispatch point (`forms`).
//!
//! | HGL | C++ |
//! | --- | --- |
//! | A `signal` or `signal?` input (TYPE-12, TYPE-14) | hgraph's payload-free `SIGNAL` |
//! | `price`, a temporal input read in a hook (TIME-1) | its temporal form's checked read of the view, `::hglrt::checked_whole(price)` for a scalar |
//! | `key`, a `const` parameter read in a hook | `key.value()`, the node's `hgraph::Scalar` |
//! | `valid(a)`, `valid(a, b)`, `valid()`, `valid([])` (END-1) | `::hglrt::fn_valid(a)`, each of them, every temporal input, `true` |
//! | `modified(a)`, `modified(a, b)`, `modified()` (END-2) | `::hglrt::fn_modified(a)`, any of them, any temporal input |
//! | `modified([])` in a handler (TIME-3) | lowered to `true` in the selected body, otherwise no temporal input counts as modified |
//! | `delta_value(a)` (END-3, ERR-14) | the plain read, or the read whose place takes a `result` where the analyser recorded it so ([`ExprKind::CheckedDelta`]): `::hglrt::fn_delta_value(a)`, `fn_delta_value_checked(a)` for a scalar |
//! | `last_modified(a)` (END-6) | `::hglrt::fn_last_modified(a)` |
//! | `invalidate(out)` (END-4) | `::hglrt::fn_invalidate(out_)`, marked in `invalidated_` where a handler also writes `out` (TIME-7, `nodes`) |
//! | `invalidate(out.bid)`, `invalidate(out[i])` (END-11) | `::hglrt::invalidate_part(out_, {0}, where)`, the field or position at each step, or `invalidated_.part(...)` where a handler also writes `out` |
//! | `is_active(a)`, an `endpoint<T>` argument of a native (TIME-9, TYPE-12) | `::hglrt::fn_is_active(a)`: the view itself, which the natives take as it is |
//! | `inject buffer_pool` (TIME-13) | `::hglrt::run_pools::own()`, the pool of the run under way, which hgraph has no view of |
//! | `clock.evaluation_time`, a property of a capability (CAP-1) | `clock.evaluation_time()`: the library's capability, made at the top of the hook |
//!
//! `is_active`, `activate` and `passivate` of an input are the `activity`
//! family's, `scheduled()` read as a value in a
//! handler the `scheduling` family's, and `all_valid` of a window the
//! `windows` family's. Any other `all_valid`, and `modified([])` read as a
//! value elsewhere, are not written yet, and are reported.

use hgl_analyser::hir::{EndpointOperation, Expr, ExprKind, Hook, Local, LocalId, Raise, Stmt};
use hgl_analyser::{DeclarationKind, Detail, Injectable, LocalKind, Program, Type};
use hgl_lower::endpoints::{self, Declared, Read, Root, Selector, bound_local};
pub(super) use hgl_lower::endpoints::{constant_path, key_before_parent};
use hgl_lower::types::is_nullable;

use super::Emitter;
use super::forms::Family;
use super::keyed;
use super::names::temporary;
use super::nodes::{Kind, OUT, Role};
use super::reasons;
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

/// What a path to a child does with a null held by a nullable on the way
/// (TIME-9).
#[derive(Clone, Copy)]
enum Nulls {
    /// The child's value is read, which the null fails (`value.null`).
    Fail,
    /// The child is an endpoint, and is not valid.
    Pass,
    /// A binding of the child, whose use says which (END-8, ERR-14).
    AsUsed,
}

/// The parameter of a bound child's selector that says a value is read.
const READS: &str = "reads_";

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

    /// The view of a child whose value is read (ERR-14). At a bound endpoint
    /// the arguments have already been captured. A null held by a nullable on
    /// the way to it fails the read (TIME-9, ERR-12).
    pub(super) fn read_endpoint_view(
        &mut self,
        scope: &mut Scope,
        endpoint: &Expr,
    ) -> Option<String> {
        let at = self.source_location(endpoint.at);
        self.endpoint_view(scope, endpoint, Nulls::Fail, &mut None, &at)
    }

    /// The view of a child that an endpoint operation asks, which reads no
    /// value: a null held on the way leaves the child invalid (TIME-9).
    pub(super) fn asked_endpoint_view(
        &mut self,
        scope: &mut Scope,
        endpoint: &Expr,
    ) -> Option<String> {
        let at = self.source_location(endpoint.at);
        self.endpoint_view(scope, endpoint, Nulls::Pass, &mut None, &at)
    }

    /// `invalidate` of `place`, a part of the node's `out` (END-11).
    pub(super) fn invalidated_part(&mut self, scope: &mut Scope, place: &Expr) -> String {
        let Some(path) = self.part_path(scope, place) else {
            return self.missing_reason(
                place.at,
                reasons::with(&reasons::ENTRY_OPERATION, &[&"invalidate"]),
            );
        };
        scope.acted = true;
        let at = self.source_location(place.at);
        self.invalidate_part(&path, &at)
    }

    /// The field, or the position as C++ gives it, at each step from the node's
    /// `out` to `place`; none through a dictionary's entry.
    fn part_path(&mut self, scope: &mut Scope, place: &Expr) -> Option<Vec<String>> {
        let path = endpoints::path(place)?;
        let Root::Local(root) = path.root else {
            return None;
        };
        if self.role(root) != Role::Out {
            return None;
        }
        path.places()
            .map(|step| match step.part()? {
                Selector::Field(member) => Some(member.to_string()),
                Selector::Index(index) => Some(self.expression(scope, index)),
                Selector::Payload(_) => None,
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
        nulls: Nulls,
        captures: &mut Option<Vec<String>>,
        where_: &str,
    ) -> Option<String> {
        let path = endpoints::read_path(endpoint)?;
        // TYPE-9, TIME-9a: what is held whole has no endpoint of a part.
        if path.through_nullable() && part_of_payload(self, scope, endpoint) {
            return None;
        }
        self.endpoint_steps(scope, path, nulls, captures, where_)
    }

    /// EXPR-2, IDX-2: write the last selection around its parent. A named
    /// key can precede the entire parent, including its own selectors.
    fn endpoint_steps(
        &mut self,
        scope: &mut Scope,
        mut path: endpoints::Path<'_>,
        nulls: Nulls,
        captures: &mut Option<Vec<String>>,
        where_: &str,
    ) -> Option<String> {
        let Some(step) = path.steps.pop() else {
            return match path.root {
                Root::Local(local) => self.view(&scope.body.locals, local),
                // TIME-9, ERR-14: a bound child checks its captured selectors
                // and nulls when read, before any outer selector runs (EXPR-2).
                Root::Bound(local) => {
                    if captures.is_none() {
                        scope.read = true;
                        scope.acted = true;
                    }
                    Some(
                        if matches!(nulls, Nulls::Fail) && takes_reads(scope, local) {
                            format!("{}({where_}, true)", scope.local(local))
                        } else if matches!(nulls, Nulls::AsUsed) && takes_reads(scope, local) {
                            format!("{}({where_}, {READS})", scope.local(local))
                        } else {
                            format!("{}({where_})", scope.local(local))
                        },
                    )
                }
            };
        };
        let lib = runtime::NAMESPACE;
        let read = step.read()?;
        match read {
            Read::Payload(raise) => {
                let parent = self.endpoint_steps(scope, path, nulls, captures, where_)?;
                let view = match (nulls, raise) {
                    (Nulls::Pass, _) | (_, None) => format!("::{lib}::held_view({parent})"),
                    (Nulls::AsUsed, Some(raise)) => {
                        let returns = raise == Raise::Return;
                        format!("::{lib}::used_view<{returns}>({parent}, {READS}, {where_})")
                    }
                    (Nulls::Fail, Some(Raise::Return)) => {
                        if captures.is_none() {
                            scope.read = true;
                            scope.acted = true;
                        }
                        format!("::{lib}::propagate_non_null_view({parent})")
                    }
                    (Nulls::Fail, Some(_)) => {
                        if captures.is_none() {
                            scope.read = true;
                            scope.acted = true;
                        }
                        format!("::{lib}::non_null_view({parent}, {where_})")
                    }
                };
                Some(view)
            }
            Read::Field(member) => {
                let parent = self.endpoint_steps(scope, path, nulls, captures, where_)?;
                Some(format!("::{lib}::child<{member}>({parent})"))
            }
            Read::Tuple(position) => {
                let parent = self.endpoint_steps(scope, path, nulls, captures, where_)?;
                Some(format!("::{lib}::child<{position}>({parent})"))
            }
            Read::Position(index) | Read::Key(index) => {
                let index_at = self.source_location(index.at);
                let select = |parent: &str, position: &str| {
                    if matches!(read, Read::Position(_)) {
                        format!("::{lib}::child({parent}, {position}, {index_at})")
                    } else {
                        format!("::{lib}::keyed_child({parent}, {position})")
                    }
                };
                // TIME-9, EXPR-2: a binding captures selectors now, while
                // a direct read evaluates them in its own expression.
                if captures.is_some() {
                    if key_before_parent(step.base, index) {
                        let selected = temporary("selector", self.temporary());
                        let key = self.expression(scope, index);
                        scope.before.push(format!("const auto {selected} = {key};"));
                        captures.as_mut().expect("checked").push(selected.clone());
                        let parent = self.endpoint_steps(scope, path, nulls, captures, where_)?;
                        return Some(select(&parent, &selected));
                    }
                    let parent = self.endpoint_steps(scope, path, nulls, captures, where_)?;
                    let index_code = self.expression(scope, index);
                    let held = temporary("selector", self.temporary());
                    scope
                        .before
                        .push(format!("const auto {held} = {index_code};"));
                    captures.as_mut().expect("checked").push(held.clone());
                    return Some(select(&parent, &held));
                }
                self.direct_selector(
                    scope,
                    step.base,
                    index,
                    |emitter, scope| emitter.endpoint_steps(scope, path, nulls, &mut None, where_),
                    select,
                )
            }
        }
    }

    /// EXPR-2, EXPR-3, IDX-2: evaluate a direct list or dictionary selector
    /// around its parent in written order and record the fallible barrier
    /// before any outer selector runs.
    pub(super) fn direct_selector(
        &mut self,
        scope: &mut Scope,
        base: &Expr,
        index: &Expr,
        emit_parent: impl FnOnce(&mut Self, &mut Scope) -> Option<String>,
        select: impl Fn(&str, &str) -> String,
    ) -> Option<String> {
        let written = if key_before_parent(base, index) {
            let selected = temporary("selector", self.temporary());
            let key = self.expression(scope, index);
            let parent = emit_parent(self, scope)?;
            let view = select(&parent, &selected);
            format!("[&]() {{ const auto {selected} = {key}; return {view}; }}()")
        } else {
            let parent = emit_parent(self, scope)?;
            let index_code = self.expression(scope, index);
            if self.held_read(scope, base, index) {
                let held = temporary("parent", self.temporary());
                let selected = temporary("selector", self.temporary());
                let view = select(&held, &selected);
                format!(
                    "[&]() {{ const auto& {held} = {parent}; const auto {selected} = {index_code}; return {view}; }}()"
                )
            } else {
                select(&parent, &index_code)
            }
        };
        scope.read = true;
        scope.acted = true;
        Some(written)
    }
}

/// The local that the row `local`, bound in the body `scope` is writing, was
/// taken from, or `None` where `local` is not such a row (END-8).
fn bound_root(scope: &Scope, local: usize) -> Option<usize> {
    hgl_lower::nodes::bound_roots(scope.body)
        .into_iter()
        .find(|&(held, _)| held == local)
        .map(|(_, root)| root)
}

/// Whether the selector of the bound child `local` is told that a value is read
/// (TIME-9): one bound through a nullable, and each that a value helper
/// captured, which cannot say how its caller bound it (FN-14, `BoundChild`).
fn takes_reads(scope: &Scope, local: LocalId) -> bool {
    scope.null_bound.contains(&local)
        || matches!(scope.body.locals[local].kind, LocalKind::Parameter)
}

/// Resolve an input or `out` by role before following the declared path (TIME-9).
fn declared(emitter: &Emitter, scope: &Scope, value: &Expr) -> Option<Declared> {
    let locals = &scope.body.locals;
    endpoints::declared(emitter.program, locals, value, |local| {
        endpoint_type(emitter, locals, local)
    })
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
            _ if bound_local(value).is_some()
                && !matches!(declared(emitter, scope, value), Some(Declared::Payload)) =>
            {
                let view = emitter.read_endpoint_view(scope, value)?;
                let at = emitter.source_location(value.at);
                scope.read = true;
                scope.acted = true;
                // TIME-9: this read is admitted, as one at a selector known
                // when it runs is a `CheckedChild` below (ERR-14).
                let native = checked_reader(emitter, scope, value, true, true);
                Some(format!(
                    "::{lib}::read_bound_child(::{lib}::{native}({view}), {at})"
                ))
            }
            // TIME-9: a native borrows a part of `out` through the view that its
            // writes go to, an entry or an element among them.
            ExprKind::ChildEndpointOf(child)
                if bound_local(child).is_some()
                    || (child.place_root().local_read())
                        .is_some_and(|local| emitter.role(local) == Role::Out) =>
            {
                let view = emitter.asked_endpoint_view(scope, child)?;
                scope.acted = true;
                Some(view)
            }
            // TIME-1, TIME-7: follow the path through the entry to the child
            // the guard admits. Only that child needs a value, including
            // what the hook has written so far.
            ExprKind::Field { .. } | ExprKind::Index { .. }
                if collection_out_child(emitter, locals, value) =>
            {
                match declared(emitter, scope, value) {
                    // TYPE-9: a field of an atomic entry belongs to its value.
                    Some(Declared::Payload) => None,
                    // IDX-8, IDX-9, CAP-1: a property of the value, such as
                    // a date's year, has no endpoint of its own.
                    None if matches!(value.kind, ExprKind::Field { .. }) => None,
                    Some(Declared::Endpoint(_)) if keyed::holds_out_writes(emitter) => {
                        let view = emitter.read_endpoint_view(scope, value)?;
                        let at = emitter.source_location(value.at);
                        scope.read = true;
                        scope.acted = true;
                        let native = checked_reader(emitter, scope, value, true, false);
                        Some(format!("::{lib}::{native}({view}, {at})"))
                    }
                    // Left: an element of a list result.
                    _ => Some(emitter.missing_reason(value.at, &reasons::OUT_READ)),
                }
            }
            ExprKind::ChildEndpoint { operation, child } => {
                let view = emitter.asked_endpoint_view(scope, child)?;
                scope.acted = true;
                let native = operation.name();
                if *operation == EndpointOperation::DeltaValue {
                    let at = emitter.source_location(value.at);
                    if bound_local(child).is_some() {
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
                let bound = bound_local(read).is_some();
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
                Some(format!(
                    "::{lib}::checked_whole<::hglrt::read_as::result>({view})"
                ))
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
                            emitter.missing_reason(value.at, &reasons::NARROWED_INPUT_READ),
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
                // TIME-1, TIME-7, ERR-12: read the current whole output,
                // taking just its payload after a non-null test.
                Role::Out
                    if is_nullable(&locals[*local].ty)
                        || matches!(locals[*local].ty, Type::Scalar(_) | Type::Atomic(_)) =>
                {
                    scope.read = true;
                    scope.acted = true;
                    Some(if value.is_narrowed() {
                        format!("::{lib}::nullable_payload({OUT})")
                    } else {
                        format!("::{lib}::checked_whole({OUT})")
                    })
                }
                // TIME-7: "`inject out` exposes that same result for
                // reads": a set, a dictionary or a list result is read
                // whole, as its temporal form reads an input (TIME-1). What
                // `OUT` names holds what the hook has written so far: the
                // output, or the evaluation that holds its writes (`keyed`).
                Role::Out
                    if matches!(
                        locals[*local].ty,
                        Type::Set(_) | Type::Dict { .. } | Type::List { .. }
                    ) =>
                {
                    scope.read = true;
                    scope.acted = true;
                    Some(emitter.temporal_read(&locals[*local].ty, OUT, value.at))
                }
                Role::Out => Some(emitter.missing_reason(value.at, &reasons::OUT_READ)),
                Role::Plain | Role::Connection => None,
            },
            ExprKind::EndpointOf(local) => match emitter.view(locals, *local) {
                Some(view) => Some(view),
                None => Some(emitter.missing_reason(value.at, &reasons::ENDPOINT_VIEW)),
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
                    let view = emitter.asked_endpoint_view(scope, child)?;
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
                _ => Some(emitter.missing_reason(value.at, &reasons::CHECKED_DELTA_READ)),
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
            // TIME-9: one of a nullable is asked, or read, where it is used.
            let nullable = endpoints::path(child).is_some_and(|path| {
                path.through_nullable()
                    || matches!(path.root, Root::Bound(of) if takes_reads(scope, of))
            });
            let reads = if nullable {
                scope.null_bound.insert(*local);
                format!(", [[maybe_unused]] bool {READS} = false")
            } else {
                String::new()
            };
            let view = emitter.endpoint_view(scope, child, Nulls::AsUsed, &mut captures, &at);
            if let Some(view) = view {
                let captured = captures.expect("a binding records its selectors");
                let captures = if captured.is_empty() {
                    "&".to_string()
                } else {
                    format!("&, {}", captured.join(", "))
                };
                let indent = INDENT.repeat(depth);
                text.push_str(&format!(
                    "{indent}const auto {name} = [{captures}]([[maybe_unused]] ::std::source_location {at}{reads}) {{ return {view}; }};\n"
                ));
            } else {
                emitter.refuse(child.at, &reasons::CHILD_ENDPOINT_BINDING);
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

/// Whether `value` selects an entry or a child of one in a dictionary
/// result, or indexes a list result.
fn collection_out_child(emitter: &Emitter<'_>, locals: &[Local], value: &Expr) -> bool {
    matches!(
        value.place_root().local_read(),
        Some(local)
            if emitter.role(local) == Role::Out
                && (matches!(locals[local].ty, Type::Dict { .. })
                    || matches!(locals[local].ty, Type::List { .. })
                        && matches!(value.kind, ExprKind::Index { .. }))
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
        return emitter.missing_reason(
            value.at,
            reasons::with(&reasons::ENDPOINT_OPERATION, &[&operation.name()]),
        );
    }
    let locals = &scope.body.locals;
    // TIME-3. Lowering folds modified([]) to true in the selected body.
    // Elsewhere in a handler it negates modified(), including samples.
    let none_modified = operation == EndpointOperation::Modified && inputs == Some(&[]);
    if none_modified && emitter.kind() != Some(Kind::Hook(Hook::When)) {
        return emitter.missing_reason(value.at, &reasons::MODIFIED_NONE_VALUE);
    }
    let every: Vec<usize> = (0..locals.len())
        .filter(|&local| emitter.role(local) == Role::Input)
        .collect();
    let named: &[usize] = if none_modified {
        &every
    } else {
        inputs.unwrap_or(&every)
    };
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
        return emitter.missing_reason(
            value.at,
            reasons::with(&reasons::ENDPOINT_OPERAND, &[&operation.name()]),
        );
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
        // at least one of them".
        EndpointOperation::Modified => {
            let tests: Vec<String> = named
                .iter()
                .zip(&views)
                .map(|(&local, view)| emitter.modified_test(local, view))
                .collect();
            match tests.as_slice() {
                [] => none_modified.to_string(),
                _ if none_modified => format!("!({})", tests.join(" || ")),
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
        _ => emitter.missing_reason(
            value.at,
            reasons::with(&reasons::ENDPOINT_OPERATION, &[&operation.name()]),
        ),
    }
}

impl Emitter<'_> {
    /// The arguments that give a read the designation of the observed list
    /// `local` (TIME-10, TYPE-16e.1): its observer, and whether the node held a
    /// designation before this evaluation. `None` where the list is not observed.
    pub(super) fn observation(&self, local: usize) -> Option<String> {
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
        let local = bound_local(child)?;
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
            return self.missing_reason(
                at,
                reasons::with(&reasons::ENDPOINT_OPERAND, &[&"delta_value"]),
            );
        };
        let ty = match self.role(local) {
            Role::Out => match self
                .temporal
                .as_ref()
                .and_then(|context| context.result.clone())
            {
                Some(result) => result,
                None => {
                    return self.missing_reason(
                        at,
                        reasons::with(&reasons::ENDPOINT_OPERAND, &[&"delta_value"]),
                    );
                }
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

/// True where `value` is a part of what an atomic or a window of its path
/// holds, which is read of that value and is no endpoint (TYPE-9, TYPE-11).
pub(super) fn part_of_payload(emitter: &Emitter, scope: &Scope, value: &Expr) -> bool {
    matches!(declared(emitter, scope, value), Some(Declared::Payload))
}

/// The library's reader of a child, in the form of a `result` or as the value
/// (ERR-14). TIME-9: where `all_valid` of its parent admits it, or a guard of
/// its own does (`admitted`), an optional child that is not valid is null: one
/// of a type `T?` or `atomic<T?>` (TYPE-4), or a field whose `?` says that it may
/// be left out (TYPE-14). The child may be a dictionary's own entry: a helper
/// that captured it (FN-14) does not say here whether it is. The library knows,
/// and fails the read of an entry that is not valid (`Child::entry`, TIME-1).
/// Every family chooses the reader of a child here.
pub(super) fn checked_reader(
    emitter: &Emitter,
    scope: &Scope,
    read: &Expr,
    admitted: bool,
    result: bool,
) -> &'static str {
    let declared = declared_child(emitter, scope, read);
    // TYPE-14, FN-14: where `valid` of a captured input proves it given, the read
    // is of what it holds, and no nullable.
    let omitted =
        is_nullable(&read.ty) && declared.as_ref().is_some_and(endpoints::omitted_payload);
    let optional = omitted || declared.as_ref().is_some_and(endpoints::optional_child);
    match (omitted, admitted && optional, result) {
        (true, true, true) => "optional_whole<::hglrt::read_as::admitted_result>",
        (true, true, false) => "optional_whole<::hglrt::read_as::admitted_value>",
        (true, false, true) => "optional_whole<::hglrt::read_as::result>",
        (true, false, false) => "optional_whole",
        (false, true, true) => "checked_whole<::hglrt::read_as::admitted_result>",
        (false, true, false) => "checked_whole<::hglrt::read_as::admitted_value>",
        (false, false, true) => "checked_whole<::hglrt::read_as::result>",
        (false, false, false) => "checked_whole",
    }
}

/// The type the child `value` of an input, of `out` or of a bound child is
/// declared with, through structs, tuples, lists and dictionaries. `None`
/// for a part of what an atomic, a window or a nullable holds, which is no
/// endpoint (TYPE-9, TYPE-11, TYPE-14).
pub(super) fn declared_child(emitter: &Emitter, scope: &Scope, value: &Expr) -> Option<Type> {
    match declared(emitter, scope, value)? {
        Declared::Endpoint(ty) => Some(ty),
        Declared::Payload => None,
    }
}
