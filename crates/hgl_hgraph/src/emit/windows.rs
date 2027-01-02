//! The temporal form of a window, `rolling_window<V, Max, Min>` (TYPE-11;
//! core's END-9): the family of the dispatch point (`forms`) that writes a
//! window of a tick count as hgraph's `TSW` and one of a duration as
//! hgraph's `TSWDuration`, and the reads of one that the runtime library's
//! `windows.h` makes. Part of the transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `rolling_window<i64, 3, 2>`; `rolling_window<i64, 3us, 1us>`; `rolling_window<Side, 2>` of an enum, `rolling_window<Quote, 2>` of a struct TYPE-9 holds as a bundle | `::hgraph::TSW<::hgraph::Int, 3, 2>`; `::hgraph::TSWDuration<::hgraph::Int, 3, 1>`, its bounds in microseconds |
//! | `rolling_window<f64?, 3>` of a nullable enum or scalar other than `timezone?` and `zoned_time?`; `rolling_window<set<i64>, 3>` of a collection or a tuple | `::hgraph::TSW<::std::optional<::hgraph::Float>, 3, 3>`; `::hgraph::TSW<::hglrt::set<::hgraph::Int>, 3, 3>`: each value held whole, as an `atomic<V>` holds it (`wholes`). A null is a value that arrives (TYPE-11) |
//! | `return value`, `out = value` to a window result in a node's `when` (TIME-7, END-5) | `arrival_.hold(value);`: the node's `eval` runs its handlers in `::hglrt::WindowArrival::run`, which holds the last value written in the evaluation and then pushes it, the cycle's one arrival (TYPE-11) |
//! | A source's `yield` to a window (TIME-7) | `::hglrt::publish(view, value);`: the V arrives |
//! | A read of a window's value in a hook or a lifted call's node (TYPE-11) | `::hglrt::checked_whole(view)`, a `list<V>` oldest first, which fails with `value.unset_read` before the window is all valid; where its place takes a `result` ([`ExprKind::CheckedWindow`]), `::hglrt::checked_whole<::hglrt::read_as::result>(view)` |
//! | `readings[0]`, an index of a window's value read in a hook (TYPE-11, ERR-14) | `::hglrt::item(::hglrt::borrow_window(view), 0)` for a direct input, owning just the selected sample |
//! | `invalidate(out)` (END-4) | discard its pending arrival and retained samples, then withdraw the window |
//! | `all_valid(window)` (END-9) | `::hglrt::fn_all_valid(view)` |
//! | `delta_value(window)` (END-3, END-9, ERR-14) | `::hglrt::fn_delta_value(view)`, or `fn_delta_value_checked` where its place takes a `result`: the value that arrived |
//! | `removed_value(window)`, read only where its place takes a `result` (END-9, ERR-14) | `::hglrt::fn_removed_value_checked(view)` |
//! | A direct window input to a list reader (FN-12, TYPE-11) | `borrow_window(view)` supplies the live samples for iteration, indexing and length, including through other such readers |
//! | A window given to a lifted call (FN-11, FN-12) | the helper given the window's `list<V>` (`hgl_lower::wire::lifted`), and not called where the window is valid and not all valid (`lifting`) |
//! | A trace of a window, a source of one (TST-16, TIME-7) | a trace of its V, each cell the V that arrives; the trace of a V whose own delta is by parts, a struct's, a collection's or a tuple's, is of `::hglrt::atomic_trace<V>`, whose delta is the whole V; a source's payload a V |
//!
//! `valid` of a node's own window asks its pending arrival directly. Reads of
//! its window use a detached preview through `WindowArrival::observe` (TIME-7,
//! END-9). What it publishes in the cycle is not read (TIME-9).
//! The target reports windows of `timezone?` and `zoned_time?`, of nullable
//! composites and native types, of `any` and of unbundled
//! structs, a tuple, a list or a dictionary in a struct's field that holds a window
//! of a nullable, a collection or a tuple ([`held_apart`]), windows whose bounds are unknown, handlers that
//! need their own window's pending arrival in a guard, a native call borrowing that window in a
//! `when`, and a window given whole inside another value ([`refuses_whole`], hgl-compiler#2417).

use std::collections::{BTreeMap, BTreeSet};

use hgl_analyser::hir::{EndpointOperation, Expr, ExprKind, Hook, Publication, Stmt};
use hgl_analyser::{ConstantValue, DeclarationKind, NamedKind, Program, Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{Call, Endpoint, FunctionId, Instance, Pass, Source};
use hgl_lower::types::fixed_list_size;

use hgl_lower::nodes::When;

use super::Emitter;
use super::forms::Family;
use super::names;
use super::natives::is_native_value;
use super::nodes::{Kind, OUT, Role};
use super::nullables::holds_part;
use super::reasons;
use super::statements::Scope;
use super::structs::{bundled, enumeration};
use super::types::cpp_type;
use super::values::INDENT;
use crate::runtime;

/// The name of what a node's `eval` holds of the arrival it makes at its
/// window result (`::hglrt::WindowArrival`).
const ARRIVAL: &str = "arrival_";

/// The windows' family.
pub(super) struct Windows;

/// The bounds of a window, as hgraph's schema of it takes them.
enum Bounds {
    /// A tick count: the most it holds and the least it is all valid at.
    Ticks(i64, i64),
    /// A duration, in microseconds: the oldest age it holds a value at,
    /// and the span its values make it all valid at.
    Duration(i64, i64),
}

/// A window this family writes: the C++ type of its V and its bounds.
struct Window {
    /// The C++ type of what it holds.
    element: String,
    /// Its bounds.
    bounds: Bounds,
}

/// TIME-7, TYPE-11: reports `given`, a value published to a result or to a
/// part of one, where it is whole and holds a window, and gives whether it
/// did. hgraph replaces the samples of a window it is given whole, all at
/// the present time: no arrival is in its delta, and a window of a duration
/// is not all valid after it. What changed, `delta_value(book)`, is
/// published as the arrival it is. A direct input of the result type passes
/// on that change (#5171). An instance of core's `replay` is not reported: the
/// library gives it the change that each cell of a trace makes (TST-9).
pub(super) fn refuses_whole(emitter: &mut Emitter, given: &Expr) -> bool {
    refuse_window(
        emitter,
        &given.ty,
        given.at,
        gives_window(emitter.program, given),
    )
}

/// TYPE-11. Only a value that can be published can carry a whole window.
pub(super) fn refuses_value(emitter: &mut Emitter, given: &hgl_lower::code::Value) -> bool {
    let holds = given.any_result(&mut |leaf| match &leaf.kind {
        hgl_lower::code::ValueKind::Typed(expr) => gives_window(emitter.program, expr),
        _ => holds_window(emitter.program, &leaf.ty),
    });
    refuse_window(emitter, &given.ty, given.at, holds)
}

fn refuse_window(
    emitter: &mut Emitter,
    ty: &Type,
    at: hgl_diagnostics::Location,
    holds: bool,
) -> bool {
    let replay = emitter
        .temporal
        .as_ref()
        .is_some_and(|context| context.replay);
    let refused = !replay && holds;
    if refused {
        emitter.refuse(at, reasons::with(&reasons::WHOLE_WINDOW, &[ty]));
    }
    refused
}

/// True where the value `given` is whole and holds a window. A delta is a
/// type of its own and holds none, and a window's samples come only from
/// reading an endpoint: nothing constructs a window. So what a literal, a
/// constructor or a branch is made of answers for it: `{"a": {:}}` holds
/// none, whatever type its place gives it.
fn gives_window(program: &Program, given: &Expr) -> bool {
    let gives = |part: &Expr| gives_window(program, part);
    if let Some(values) = given.kind.branch_values() {
        return values.into_iter().any(gives);
    }
    match &given.kind {
        ExprKind::Sequence(items) | ExprKind::Tuple(items) => items.iter().any(gives),
        ExprKind::Pairs(entries) => entries.iter().any(|(_, value)| gives(value)),
        // A field left out takes its default, a constant, which holds none.
        ExprKind::Construct { arguments, .. } => {
            arguments.iter().any(|argument| gives(&argument.value))
        }
        ExprKind::ListComprehension { entry, .. } => gives(entry),
        _ => holds_window(program, &given.ty),
    }
}

/// True where a temporal value of `ty` has a window in it, at any depth
/// ([`holds_part`], TYPE-11).
pub(super) fn holds_window(program: &Program, ty: &Type) -> bool {
    holds_part(
        program,
        ty,
        &|part| matches!(part, Type::RollingWindow { .. }),
        &mut Vec::new(),
    )
}

/// True where `value`, the V of a window, is a nullable, a collection or a
/// tuple: what hgraph holds as a value of the library's own C++ type.
pub(super) fn whole_element(value: &Type) -> bool {
    matches!(
        value,
        Type::Nullable(_) | Type::List { .. } | Type::Set(_) | Type::Dict { .. } | Type::Tuple(_)
    )
}

/// TYPE-9, TYPE-11: true where a window of a nullable, a collection or a
/// tuple stands inside `field`, a field of a struct, in a tuple, a list or a
/// dictionary. The struct's bundle has those samples as hgraph's own
/// `Optional`s, lists and sets (`structs::bundle_field`), where the window
/// holds the library's value of each, and one struct cannot name both. A field
/// `declared` as such a window is in the bundle as the window holds it
/// (`hglrt::window_value`); one that a type argument makes a window is not
/// told from a list in the struct's template. A struct inside `field` answers
/// for its own fields.
pub(super) fn held_apart(declared: &Type, field: &Type) -> bool {
    fn within(part: &Type) -> bool {
        match part {
            Type::RollingWindow { value, .. } => whole_element(value),
            Type::Nullable(inner) => within(inner),
            Type::List { element, .. } => within(element),
            Type::Dict { value, .. } => within(value),
            Type::Tuple(positions) => positions.iter().any(within),
            _ => false,
        }
    }
    !matches!(declared, Type::RollingWindow { .. }) && within(field)
}

/// True where hgraph maps every part of `value`, a tuple or a fixed list,
/// which it holds natively and not as one opaque value: no part is an
/// `any`, or a struct that is not `held` as a TYPE-9 bundle.
fn mapped(program: &Program, value: &Type, held: &dyn Fn(&Type) -> bool) -> bool {
    !holds_part(
        program,
        value,
        &|part| match part {
            Type::Scalar(Scalar::Any) => true,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => !held(part),
            _ => false,
        },
        &mut Vec::new(),
    )
}

/// The C++ type of `value`, the V of a window, where this family writes a
/// window of it, alone or as a struct's field (`structs::member_field`).
/// `held` says whether hgraph holds a struct as a bundle: a caller that is
/// itself part of that check keeps its bound of the depth (TYPE-6).
///
/// Each V is held whole as hgraph's value of its C++ type, as the `TS` of a
/// scalar or of an `atomic<V>` holds it (TYPE-9). A struct whose TYPE-9
/// bundle is declined (an atomic tuple position, for example) is not
/// written, nor is a nullable of a composite.
pub(super) fn sample(
    program: &Program,
    value: &Type,
    held: &dyn Fn(&Type) -> bool,
) -> Option<String> {
    let written = match value {
        Type::Scalar(scalar) => !matches!(scalar, Scalar::Any),
        _ if is_native_value(program, value) => true,
        Type::Named {
            kind: NamedKind::Enum,
            ..
        } => enumeration(program, value),
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => held(value),
        // TYPE-11: "It holds what arrived, a null among them": the
        // optional, whose null is a value of the window as any other is.
        Type::Nullable(inner) => {
            matches!(
                **inner,
                Type::Scalar(scalar)
                    if !matches!(scalar, Scalar::Timezone | Scalar::ZonedTime | Scalar::Any)
            ) || enumeration(program, inner)
        }
        Type::Set(_) | Type::Dict { .. } => true,
        // TYPE-10: a growing list is one opaque value, and a fixed one is
        // mapped as a tuple is.
        Type::List { size, .. } if fixed_list_size(size.as_ref()).is_none() => true,
        Type::List { .. } | Type::Tuple(_) => mapped(program, value, held),
        _ => false,
    };
    written.then(|| cpp_type(program, value)).flatten()
}

/// `ty` as a window this family writes, where it is one: a window of a
/// scalar the scalars' family writes, of an enum, of a nullable of either
/// (other than `timezone?` and `zoned_time?`, which are declined),
/// of a struct TYPE-9 holds as a bundle (`structs::bundled`), or of a
/// collection or a tuple, with bounds known when the program is compiled.
/// TYPE-11: "Omitted minimum equals maximum".
fn window(emitter: &Emitter, ty: &Type) -> Option<Window> {
    let Type::RollingWindow {
        value,
        maximum,
        minimum,
    } = ty
    else {
        return None;
    };
    let program = emitter.program;
    let element = sample(program, value, &|part| bundled(program, part).is_some())?;
    let minimum = minimum.as_ref().unwrap_or(maximum);
    let bounds = match (&maximum.value, &minimum.value) {
        // TYPE-11: "Tick sizes are positive".
        (ConstantValue::Int(most), ConstantValue::Int(least)) if *least > 0 && least <= most => {
            Bounds::Ticks(*most, *least)
        }
        // TYPE-11: "duration maximum is positive and minimum may be
        // zero".
        (ConstantValue::Duration(most), ConstantValue::Duration(least))
            if *most > 0 && *least >= 0 && least <= most =>
        {
            Bounds::Duration(*most, *least)
        }
        _ => return None,
    };
    Some(Window { element, bounds })
}

/// The type of the endpoint `local` of `locals` names, where it is a
/// window: a temporal input's own, and `out`'s the node's result
/// (TIME-7).
fn window_type(
    emitter: &Emitter,
    locals: &[hgl_analyser::hir::Local],
    local: usize,
) -> Option<Type> {
    let ty = match emitter.role(local) {
        Role::Input => locals.get(local)?.ty.omission_removed().clone(),
        Role::Out => emitter
            .temporal
            .as_ref()
            .and_then(|context| context.result.clone())?,
        _ => return None,
    };
    matches!(ty, Type::RollingWindow { .. }).then_some(ty)
}

/// FN-12: declarations and concrete instances reached by a borrowed list.
pub(super) type Readers = BTreeSet<(FunctionId, Vec<usize>)>;

/// Write only requested overloads. A caller can follow its callee or be
/// in another module, so the set is complete only after all calls are written.
pub(crate) fn add_window_overloads(modules: &mut [super::Written]) {
    let readers: Readers = modules
        .iter_mut()
        .flat_map(|module| std::mem::take(&mut module.window_readers))
        .collect();
    for (id, slots) in readers {
        let (module, index) = id.declaration;
        let module = &mut modules[module];
        let piece = match id.instance {
            None => &mut module.declarations[index],
            Some(suffix) => {
                let Some((_, _, piece)) = module
                    .instances
                    .iter_mut()
                    .find(|(id, name, _)| *id == index && *name == suffix)
                else {
                    continue;
                };
                piece
            }
        };
        if let Some(overload) = &piece.window_overload {
            let (prototype, definition) = overload.render(&slots);
            piece.declaration.push_str(&prototype);
            piece.text.push('\n');
            piece.text.push_str(&definition);
        }
    }
}

impl Emitter<'_> {
    /// TYPE-11, EXPR-7: direct inputs are stable through index evaluation.
    /// Other operands, including writable outputs, retain ordinary reads.
    pub(super) fn index_operand(
        &mut self,
        scope: &mut Scope,
        base: &hgl_lower::code::Value,
    ) -> String {
        let locals = &scope.body.locals;
        if reads_endpoints(self.kind())
            && let Some(local) = base.local()
            && self.role(local) == Role::Input
            && self.input_reader(local).is_none()
            && let Some(ty) = window_type(self, locals, local)
            && window(self, &ty).is_some()
            && let Some(view) = self.observation_view(locals, local)
        {
            scope.read = true;
            scope.acted = true;
            return format!("{}({view})", library("borrow_window"));
        }
        self.code_value(scope, base)
    }

    /// FN-12, TYPE-11: plan direct inputs by parameter. The call printer
    /// still binds and sequences each argument in the usual order.
    pub(super) fn borrowed_arguments(
        &mut self,
        scope: &Scope,
        call: &Call,
    ) -> BTreeMap<usize, String> {
        let mut views = BTreeMap::new();
        let Some(declaration) = call.declaration else {
            return views;
        };
        if !reads_endpoints(self.kind()) || call.stop.is_some() {
            return views;
        }
        let instance = match call.instance {
            Instance::Single => None,
            Instance::Made(position) => self.instances.at(position).map(|i| i.suffix.clone()),
            Instance::Missing(_) => return views,
        };
        let root = FunctionId {
            declaration,
            instance,
        };
        let locals = &scope.body.locals;
        for arg in &call.arguments {
            if matches!(arg.source, Source::Written)
                && matches!(arg.pass, Pass::Value | Pass::Refer)
                && let Some(local) = arg.value.local()
                && self.role(local) == Role::Input
                && self.input_reader(local).is_none()
                && let Some(ty) = window_type(self, locals, local)
                && window(self, &ty).is_some()
                && let Type::RollingWindow { value, .. } = ty
                && self.reads_samples(&root, arg.parameter, &value)
                && let Some(view) = self.observation_view(locals, local)
            {
                let read = format!("{}({view})", library("borrow_window"));
                views.insert(arg.parameter, read);
            }
        }
        if !views.is_empty() {
            let Some(readers) = self.plan_readers(root, views.keys().copied().collect()) else {
                return BTreeMap::new();
            };
            self.window_readers.extend(readers);
        }
        views
    }

    /// COLL-1: core's length operation takes the view directly.
    fn list_length(&self, id: &FunctionId) -> bool {
        let (module, index) = id.declaration;
        Some(module) == self.program.core()
            && names::provider(self.program, self.operations, module, index)
                .is_some_and(|(name, _)| name == "len_list_T_")
    }

    /// FN-12: an escaping parameter does not prevent borrowing another.
    fn reads_samples(&self, root: &FunctionId, parameter: usize, value: &Type) -> bool {
        let mut pending = vec![(root, parameter)];
        let mut seen = BTreeSet::new();
        while let Some((id, slot)) = pending.pop() {
            if !seen.insert((id, slot)) || self.list_length(id) {
                continue;
            }
            let suffix = id.instance.as_deref();
            let Some(function) = self.functions.get(id.declaration, suffix) else {
                return false;
            };
            let Some(Some(calls)) = function.list_calls.get(slot) else {
                return false;
            };
            let Type::List { element, .. } = &function.locals[slot].ty else {
                return false;
            };
            if element.as_ref() != value {
                return false;
            }
            pending.extend(calls.iter().map(|call| (&call.function, call.parameter)));
        }
        true
    }

    /// A recursive call can rotate and replace slots, reaching every subset
    /// of borrowed parameters. Bound the complete plan for each root before
    /// publishing any overloads. Counting even previously requested readers
    /// makes the fallback independent of the order in which callers are seen.
    fn plan_readers(&self, root: FunctionId, slots: Vec<usize>) -> Option<Readers> {
        const MAX_OVERLOADS_PER_CALL: usize = 64;
        let mut readers = Readers::new();
        let mut pending = vec![(root, slots)];
        while let Some((id, mut slots)) = pending.pop() {
            slots.sort_unstable();
            slots.dedup();
            let reader = (id.clone(), slots.clone());
            if self.list_length(&id) || !readers.insert(reader) {
                continue;
            }
            if readers.len() > MAX_OVERLOADS_PER_CALL {
                return None;
            }
            let function = self
                .functions
                .get(id.declaration, id.instance.as_deref())
                .expect("checked list reader");
            let mut forwarded: BTreeMap<_, Vec<usize>> = BTreeMap::new();
            for slot in slots {
                for call in function.list_calls[slot].iter().flatten() {
                    let key = (call.site, call.function.clone());
                    forwarded.entry(key).or_default().push(call.parameter);
                }
            }
            for ((_, callee), parameters) in forwarded {
                pending.push((callee, parameters));
            }
        }
        Some(readers)
    }
}

/// True where `kind` reads endpoints: a node's hook, or a lifted call's
/// node.
fn reads_endpoints(kind: Option<Kind>) -> bool {
    matches!(kind, Some(Kind::Hook(_) | Kind::Lifted))
}

/// True where what is written is a node's `when`, whose writes to its
/// window result `out` are held until its evaluation ends (END-5).
fn holding(emitter: &Emitter, view: &str) -> bool {
    emitter.kind() == Some(Kind::Hook(Hook::When)) && view == OUT
}

/// END-5, TYPE-11: a window result takes one arrival at the end of
/// evaluation. A pending write replaces the previous one.
pub(super) fn pending_arrival(
    emitter: &Emitter,
    ty: &Type,
    view: &str,
    value: &str,
) -> Option<String> {
    (holding(emitter, view) && matches!(ty, Type::RollingWindow { .. }))
        .then(|| format!("{ARRIVAL}.hold({value});"))
}

/// True where `local` is the current node's staged window result.
fn own_window(emitter: &Emitter, locals: &[hgl_analyser::hir::Local], local: usize) -> bool {
    emitter.role(local) == Role::Out
        && emitter.kind() == Some(Kind::Hook(Hook::When))
        && window_type(emitter, locals, local).is_some()
}

impl Emitter<'_> {
    /// The retained window, including a preview of its staged arrival
    /// where the node reads its own result (TIME-7, END-9).
    pub(super) fn observation_view(
        &self,
        locals: &[hgl_analyser::hir::Local],
        local: usize,
    ) -> Option<String> {
        if own_window(self, locals, local) {
            Some(format!("{ARRIVAL}.observe()"))
        } else {
            self.view(locals, local)
        }
    }

    /// Reports a call that is given the node's own staged window. TIME-9 gives
    /// a native the endpoint itself; the detached view serves the direct window
    /// observations implemented here.
    pub(super) fn refuses_own_window(
        &mut self,
        scope: &Scope,
        call: &Call,
        at: Location,
    ) -> Option<String> {
        let given = |argument: &hgl_lower::code::Argument| match argument.pass {
            Pass::Endpoint(lent) => match lent.of {
                Endpoint::Whole(local) => own_window(self, &scope.body.locals, local),
                _ => false,
            },
            _ => false,
        };
        call.arguments
            .iter()
            .any(given)
            .then(|| self.missing_reason(at, &reasons::OWN_WINDOW_ARGUMENT))
    }

    /// The argument of a read that is not of the value, as `valid` (END-1).
    /// A node's staged window answers directly from its arrival.
    pub(super) fn metadata_view(
        &self,
        locals: &[hgl_analyser::hir::Local],
        local: usize,
    ) -> Option<String> {
        if own_window(self, locals, local) {
            Some(ARRIVAL.to_string())
        } else {
            self.view(locals, local)
        }
    }
}

/// END-6, END-9: true where the header needs the window's current state.
/// `last_modified(out)` uses the timestamp from before the evaluation.
fn selects(handler: &When, out: usize) -> bool {
    if handler.header.required().any(|id| id == out) {
        return true;
    }
    let tested: Vec<Stmt> = handler
        .conditions
        .iter()
        .map(|condition| Stmt::Expr((*condition).clone()))
        .collect();
    super::nodes::reads_out(
        &tested,
        |id| id == out,
        |operation| operation != EndpointOperation::LastModified,
    )
}

/// True where the delta of `ty`, the V of a window, is by parts and no whole
/// V (TYPE-16): a struct's, a collection's and a tuple's.
fn by_parts(ty: &Type) -> bool {
    matches!(
        ty,
        Type::List { .. }
            | Type::Set(_)
            | Type::Dict { .. }
            | Type::Tuple(_)
            | Type::Named {
                kind: NamedKind::Struct,
                ..
            }
    )
}

/// The library's function `name`, qualified.
fn library(name: &str) -> String {
    format!("::{}::{name}", runtime::NAMESPACE)
}

impl Family for Windows {
    // TYPE-11: "Its maximum and minimum have one constant kind: tick count
    // or duration"; hgraph's `TSW` takes a tick count and `TSWDuration`
    // microseconds.
    fn schema(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        let Window { element, bounds } = window(emitter, ty)?;
        if let Type::RollingWindow { value, .. } = ty {
            emitter.note_types(value);
        }
        Some(match bounds {
            Bounds::Ticks(most, least) => format!("::hgraph::TSW<{element}, {most}, {least}>"),
            Bounds::Duration(most, least) => {
                format!("::hgraph::TSWDuration<{element}, {most}, {least}>")
            }
        })
    }

    // END-5, TYPE-11: the handlers of a node whose result is a window run
    // while the evaluation holds its one arrival, which is pushed when
    // they have run, a `return` among them.
    fn evaluation(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        selected: &[When<'_>],
        handlers: &str,
    ) -> Option<String> {
        window(emitter, ty)?;
        // A handler whose header names the result is guarded where the
        // node's own guards are written (`nodes`), which would test the
        // result before what the evaluation holds of it arrives.
        let out = emitter
            .temporal
            .as_ref()
            .and_then(|context| context.roles.iter().position(|role| *role == Role::Out));
        if let Some(out) = out {
            for handler in selected {
                if selects(handler, out) {
                    emitter.refuse(
                        handler.header.body.source.at,
                        &reasons::OWN_WINDOW_SELECTION,
                    );
                }
            }
        }
        let indent = INDENT.repeat(2);
        let inner: String = handlers
            .lines()
            .map(|line| {
                if line.is_empty() {
                    "\n".to_string()
                } else {
                    format!("{INDENT}{line}\n")
                }
            })
            .collect();
        Some(format!(
            "{indent}// The cycle's one arrival at the window (TYPE-11, END-5): each write holds\n\
             {indent}// its value in place of the one before, and the last arrives when the\n\
             {indent}// handlers have run.\n\
             {indent}::{}::WindowArrival<decltype({OUT})> {ARRIVAL}{{{OUT}}};\n\
             {indent}{ARRIVAL}.run([&] {{\n{inner}{indent}}});\n",
            runtime::NAMESPACE
        ))
    }

    // END-9: "`delta_value(x)` of a window is the value that arrived in
    // the cycle ... In a cycle in which a value only leaves a window of a
    // duration, the window ticks and has no delta": the library's
    // `endpoint_read` of a window says so, and ERR-14 has the read take
    // its form from its place.
    fn delta(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        checked: bool,
    ) -> Option<String> {
        window(emitter, ty)?;
        let native = if checked {
            "fn_delta_value_checked"
        } else {
            "fn_delta_value"
        };
        Some(format!("{}({view})", library(native)))
    }

    // TST-16: a trace of a window "holds the window's arrivals"; TIME-7:
    // a result of one "takes a V".
    fn payload(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        window(emitter, ty)?;
        let Type::RollingWindow { value, .. } = ty else {
            return None;
        };
        let written = emitter.named_type(value)?;
        // A struct's own delta is field by field, and an arrival at a
        // window is the whole struct (TYPE-11): its trace is one of
        // `atomic_trace<S>`, as an atomic struct's is. So is that of a
        // collection or a tuple. A nullable scalar's is of the optional,
        // whose delta is the window's (`nullable_delta`).
        Some(if by_parts(value) {
            format!("{}<{written}>", library("atomic_trace"))
        } else {
            written
        })
    }

    // TST-5: a cell is "written as a `return` is": a window's is the V
    // that arrives.
    fn cell(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        ty: &Type,
        value: &Expr,
        publication: Publication,
    ) -> Option<String> {
        window(emitter, ty)?;
        let made = emitter.expression(scope, value);
        let Type::RollingWindow { value: held, .. } = ty else {
            return None;
        };
        // TIME-7, TST-5: a nullable's cell is the optional that arrives, or
        // the one that the delta written holds, a null among them.
        if matches!(**held, Type::Nullable(_)) {
            let written = emitter.named_type(held)?;
            return Some(if publication.is_delta() {
                format!("{written}{{({made}).value}}")
            } else {
                format!("{written}{{{made}}}")
            });
        }
        // The cell of a struct's trace is the whole struct (`payload`), and
        // so is a collection's or a tuple's.
        if by_parts(held) {
            let written = emitter.named_type(held)?;
            let testing = names::testing("");
            return Some(format!(
                "{}::Cell<{}<{written}>>{{{made}}}",
                testing.trim_end_matches("::"),
                library("atomic_trace")
            ));
        }
        Some(made)
    }

    fn expression(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        let locals = &scope.body.locals;
        match &value.kind {
            // TYPE-11: a read of a window's value in a hook, as its
            // temporal form reads it. The read is typed as the `list<V>`
            // it gives.
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                let ty = window_type(emitter, locals, *local)?;
                scope.read = true;
                scope.acted = true;
                let view = emitter.observation_view(locals, *local)?;
                Some(emitter.temporal_read(&ty, &view, value.at))
            }
            // END-9: "`all_valid(x)` where it holds at least its minimum".
            ExprKind::Endpoint {
                operation: EndpointOperation::AllValid,
                inputs: Some(inputs),
            } => {
                let [local] = inputs.as_slice() else {
                    return None;
                };
                let ty = window_type(emitter, locals, *local)?;
                if !reads_endpoints(emitter.kind()) {
                    return Some(emitter.missing_reason(
                        value.at,
                        reasons::with(&reasons::ENDPOINT_OPERATION, &[&"all_valid"]),
                    ));
                }
                if window(emitter, &ty).is_none() {
                    return Some(emitter.missing_reason(
                        value.at,
                        reasons::with(&reasons::TEMPORAL_SCHEMA, &[&ty]),
                    ));
                }
                let view = emitter.observation_view(locals, *local)?;
                Some(format!("{}({view})", library("fn_all_valid")))
            }
            // END-4: discard both the pending arrival and retained history.
            ExprKind::Endpoint {
                operation: EndpointOperation::Invalidate,
                inputs: Some(inputs),
            } => {
                let [local] = inputs.as_slice() else {
                    return None;
                };
                window_type(emitter, locals, *local)?;
                scope.acted = true;
                let view = emitter.view(locals, *local)?;
                if holding(emitter, &view) {
                    Some(emitter.marked(format!("{ARRIVAL}.invalidate()")))
                } else {
                    Some(format!("{}({view})", library("window_invalidate")))
                }
            }
            // TYPE-11, ERR-14: the read of a window's value where its place
            // expects `result<list<V>, error>`.
            ExprKind::CheckedWindow(read) => {
                // FN-14: a helper holds the endpoint its caller gave it.
                let bound = matches!(read.place_root().kind, ExprKind::BoundChild(_));
                if !bound && !reads_endpoints(emitter.kind()) {
                    return Some(emitter.missing_reason(value.at, &reasons::CHECKED_WINDOW_READ));
                }
                if let Some(local) = read.local_read()
                    && window_type(emitter, locals, local)
                        .is_none_or(|ty| window(emitter, &ty).is_none())
                {
                    return Some(emitter.missing_reason(value.at, &reasons::CHECKED_WINDOW_READ));
                }
                let view = match read.local_read() {
                    Some(local) => emitter.observation_view(locals, local)?,
                    _ => emitter.read_endpoint_view(scope, read)?,
                };
                scope.read = true;
                scope.acted = true;
                Some(format!(
                    "{}({view})",
                    library("checked_whole<::hglrt::read_as::result>")
                ))
            }
            // END-9: "`removed_value(x)` ... is read only where its place
            // expects a `result<V, error>`, and gives `ok` of that value,
            // or an `err` coded `value.unset_read` where none left".
            ExprKind::CheckedDelta(read) => {
                let ExprKind::Call {
                    callee, arguments, ..
                } = &read.kind
                else {
                    return None;
                };
                let (module, declaration) = callee.declaration()?;
                let program = emitter.program;
                let declared = &program.modules[module].declarations[declaration];
                if Some(module) != program.core()
                    || declared.name != "removed_value"
                    || !matches!(declared.kind, DeclarationKind::NativeFunction(_))
                {
                    return None;
                }
                let [argument] = arguments.as_slice() else {
                    return Some(emitter.missing_reason(value.at, &reasons::REMOVED_VALUE));
                };
                if !reads_endpoints(emitter.kind()) {
                    return Some(emitter.missing_reason(value.at, &reasons::REMOVED_VALUE));
                }
                let view = match &argument.value.kind {
                    ExprKind::EndpointOf(local) => {
                        let ty = window_type(emitter, locals, *local)?;
                        if window(emitter, &ty).is_none() {
                            return Some(emitter.missing_reason(value.at, &reasons::REMOVED_VALUE));
                        }
                        emitter.observation_view(locals, *local)?
                    }
                    ExprKind::ChildEndpointOf(child) => {
                        emitter.asked_endpoint_view(scope, child)?
                    }
                    _ => return Some(emitter.missing_reason(value.at, &reasons::REMOVED_VALUE)),
                };
                scope.acted = true;
                Some(format!("{}({view})", library("fn_removed_value_checked")))
            }
            _ => None,
        }
    }
}
