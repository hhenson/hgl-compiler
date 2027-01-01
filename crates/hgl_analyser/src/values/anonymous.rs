//! Checks anonymous function bodies with the types they write or get
//! from a direct call (FN-7) and the lexical context of their captures
//! (FN-14). Part of the typing pass ([`super`]).

use crate::values::operands::SourceOperands;
use std::collections::HashSet;
use std::rc::Rc;

use super::SourceUse;
use crate::body::{Term, TokenSite, terms::Head};
use hgl_diagnostics::Location;

use super::Typer;
use super::fit::whole;
use super::lifting::ImmediateValues;
use super::read_state::{Anonymous, AnonymousFlow, ChildLift, ImmediateCall, LiftedChild};
use super::slots::{Slot, Takes, takes_any_size};
use crate::hir::{
    AnonymousFunction, AnonymousSpecialization, Argument, BinaryOperator, Body, Callee,
    EndpointOperation, Expr, ExprKind, Form, Hook, LocalId, Node, PackKey, Value, ValueCategory,
    walk_statement_nodes, walk_statements, walk_statements_mut,
};
use crate::program::LocalKind;
use crate::types::{FunctionParameter, FunctionType, Type};

mod flow;

pub(super) struct AnonymousDefinition {
    pub(super) body: Body,
    pub(super) captures: Vec<LocalId>,
    pub(super) pack_captures: Vec<(usize, PackKey)>,
    /// The reads of an enclosing hook's children, where a direct call is,
    /// that its body is given after its other inputs (TIME-1).
    pub(super) lifted: Vec<LiftedChild>,
}

/// An anonymous body as it was read.
struct CheckedAnonymous {
    /// The closed body, where it can stand as a callee.
    definition: Option<AnonymousDefinition>,
    /// The result it gives: its place's or its text's, and what that
    /// leaves unknown as the body gives it (FN-17c).
    result: Option<Type>,
    /// True where it still needs pack inputs (CTRL-16).
    needs_pack_inputs: bool,
    /// True where a graph's direct call gives a connection.
    live_result: bool,
}

impl Typer<'_> {
    /// Keep an immutable value that later direct calls can read. A graph
    /// with no such call needs no additional constant evaluation.
    pub(super) fn remember_immediate_local(&mut self, local: LocalId, value: &Expr) {
        if !self.modes.graph()
            || self.modes.type_query()
            || self.flow.locals()[local].category == ValueCategory::Connection
        {
            return;
        }
        let known = match self
            .anonymous_flow
            .as_mut()
            .and_then(|scope| scope.immediate_values.as_mut())
        {
            Some(known) => Some(known),
            None => {
                self.graph_immediate_values.get_or_init(|| {
                    let body = self.env.tree().owner(self.env.read_root().owner);
                    body.terms
                        .iter()
                        .any(|term| {
                            let Term::Apply {
                                head: Head::Callable(callee),
                                ..
                            } = term
                            else {
                                return false;
                            };
                            matches!(
                                body.term(crate::body::walk::own(body, *callee).term),
                                Term::Lambda { .. }
                            )
                        })
                        .then(Vec::new)
                });
                self.graph_immediate_values
                    .get_mut()
                    .and_then(Option::as_mut)
            }
        };
        if let Some(known) = known
            && let Some(value) =
                ImmediateValues::new(self.env.program, self.env.instance(), known).read(value)
        {
            known.push((local, Rc::new(value)));
        }
    }

    /// FN-7: an explicit result supplies the body's context.
    pub(super) fn anonymous_result(&mut self, function: &SourceUse) -> Option<Type> {
        let Term::Lambda {
            result: Some(result),
            ..
        } = function.term()
        else {
            return None;
        };
        self.anonymous_type(function, *result)
    }

    /// The body of the anonymous function, read where it is written,
    /// with its own parameters and result (FN-7).
    ///
    /// FN-14 gives the body its own scope with access to the enclosing
    /// parameters and immutable bindings. A captured input is read
    /// under the admission where the function is written (TIME-1,
    /// TIME-4, TIME-5). Endpoint operations also retain that context,
    /// but a parameter declared inside this function is no node input
    /// (TIME-9).
    ///
    /// A written type or one supplied by the accepting form guides this
    /// check. Missing types stay unknown. A direct call waits for any
    /// pack inputs the body still needs (CTRL-16).
    pub(super) fn anonymous_body(
        &mut self,
        function: &SourceUse,
        parameters: Vec<(TokenSite, Option<Type>)>,
        result: &Type,
    ) -> bool {
        self.checked_anonymous(function, parameters, (Some(result), false), None, None)
            .needs_pack_inputs
    }

    /// Read a static anonymous argument in the phase supplied by FN-17,
    /// with the result it gives.
    pub(super) fn anonymous_definition(
        &mut self,
        function: &SourceUse,
        parameters: Vec<(TokenSite, Option<Type>)>,
        result: (Option<&Type>, bool),
        temporal: bool,
    ) -> Option<(AnonymousDefinition, Option<Type>)> {
        let checked = self.checked_anonymous(function, parameters, result, Some(temporal), None);
        Some((checked.definition?, checked.result))
    }

    /// Reads the body of `function` with `parameters` and `result`.
    /// `specialization` is `Some(temporal)` for a static argument read in
    /// the phase FN-17 gives it, and `direct_call` the site and arguments
    /// of a direct call (FN-7). Either is given its closed definition; a
    /// direct call's only where it is value code ([`Self::closes_direct`])
    /// or a graph composes it ([`Self::composes_direct`]).
    fn checked_anonymous(
        &mut self,
        function: &SourceUse,
        parameters: Vec<(TokenSite, Option<Type>)>,
        (result, infer_result): (Option<&Type>, bool),
        specialization: Option<bool>,
        direct_call: Option<(Location, &[Argument])>,
    ) -> CheckedAnonymous {
        let composed = direct_call.is_some_and(|(_, arguments)| self.composes_direct(arguments));
        let temporal = specialization == Some(true) || composed;
        let closes =
            specialization.is_some() || composed || (direct_call.is_some() && self.closes_direct());
        // CTRL-5: a return belongs to this function alone.
        let keyed = self.check_capability_captures(function);
        let record_keys = !keyed.is_empty() && self.results.capture_key_reads().is_none();
        if record_keys {
            self.results.audit_capture_keys();
        }
        let mut mark = self.mark();
        let selections_before = self.results.selections().len();
        let capture_keys_before = self.results.capture_key_reads().map_or(0, <[_]>::len);
        let first_local = mark.flow.locals().len();
        let immediate_values = direct_call
            .filter(|_| !composed && self.modes.graph() && !self.modes.type_query())
            .map(|(_, arguments)| {
                let mut known = self
                    .anonymous_flow
                    .as_ref()
                    .and_then(|outer| outer.immediate_values.as_ref())
                    .or_else(|| self.graph_immediate_values.get().and_then(Option::as_ref))
                    .cloned()
                    .unwrap_or_default();
                for argument in arguments {
                    if let Some(parameter) = argument.parameter
                        && let Some(value) =
                            ImmediateValues::new(self.env.program, self.env.instance(), &known)
                                .read(&argument.value)
                    {
                        known.push((first_local + parameter, Rc::new(value)));
                    }
                }
                known
            });
        let env = super::Env {
            anonymous: Some(Anonymous {
                result: result.cloned(),
                infer_result,
                first_local,
            }),
            ..(*self.env).clone()
        };
        // TIME-1: a direct call in a hook is given the children it reads.
        let lift = (direct_call.is_some() && closes && self.reads_children()).then(|| ChildLift {
            facts: self.flow.present().to_vec(),
            reads: Vec::new(),
        });
        let outer_flow = self.anonymous_flow.replace(AnonymousFlow {
            direct_only: direct_call.is_some() && !closes,
            immediate_values,
            immediate_calls: Vec::new(),
            lift,
        });
        let outer_knows_values = outer_flow
            .as_ref()
            .is_some_and(|scope| scope.immediate_values.is_some());
        // FN-20: a graph's condition's own reports start here.
        let reported = self.results.diagnostics.len();
        let (checked, nested_call) = self.with_env(env, |typer| {
            typer.flow.enter_function();
            let count = parameters.len();
            for (name, ty) in parameters {
                let at = Location::new(typer.env.file, name.span);
                let local = typer.declare(
                    name.text.as_ref(),
                    at,
                    LocalKind::Parameter,
                    ty.unwrap_or(Type::Unknown),
                    true,
                );
                if temporal {
                    typer.flow.settle_category(local, ValueCategory::Connection);
                }
            }
            let checked = match function.term() {
                Term::Lambda { body, .. } => typer.check_body(
                    &function.to(*body),
                    result,
                    function.at(),
                    "this anonymous function",
                ),
                _ => None,
            };
            let (mut statements, result) = match checked {
                Some((statements, result)) => (Some(statements), result),
                None => (None, result.cloned()),
            };
            if let Some(body) = statements.as_deref()
                && direct_call.is_some()
            {
                typer.fixed_body(body, reported);
            }
            // FN-7: what a composed call gives is a connection, whatever
            // its body returns.
            let live_result = composed
                || typer.modes.graph()
                    && !typer.modes.type_query()
                    && typer
                        .anonymous_flow
                        .as_ref()
                        .zip(statements.as_deref())
                        .is_some_and(|(scope, body)| {
                            scope.immediate_values.as_deref().is_some_and(|known| {
                                flow::result_is_live(typer, body, known, &scope.immediate_calls)
                            })
                        });
            typer.check_keyed_captures(keyed, capture_keys_before);
            if record_keys {
                typer.results.finish_capture_keys(&mark.results);
            }
            let needs_pack_inputs = specialization.is_none()
                && statements
                    .as_deref()
                    .is_some_and(super::forwarded_packs::statements_need_pack_inputs);
            // UNIT-8: a call not closed into a callee keeps none, so keep
            // the body for the cycle check. A dependency in an arm that never runs counts.
            // FN-7, GEN-13d: an operand whose place is not known keeps
            // no callable in the expression tree. Retain its checked body
            // where it is written so the instance walk can follow its calls.
            if typer.modes.holding_function() == Some(function.at())
                && direct_call.is_none()
                && specialization.is_none()
                && let Some(statements) = &statements
            {
                typer.results.record_direct_body(
                    function.at(),
                    statements,
                    &typer.flow.locals()[first_local..],
                );
            }
            if let Some((at, _)) = direct_call
                && let Some(statements) = &statements
            {
                // UNIT-12: the prefix belongs to the enclosing body.
                typer.results.record_direct_body(
                    at,
                    statements,
                    &typer.flow.locals()[first_local..],
                );
                // OPS-2: each body read while part checks wait is kept
                // for them, as each of a field loop's typed readings of
                // one call (CTRL-12); one read with them on has made them.
                typer.keep_deferred_body(at, statements);
            }
            let nested_call = direct_call
                .filter(|_| {
                    !composed
                        && !needs_pack_inputs
                        && typer.modes.graph()
                        && !typer.modes.type_query()
                        && outer_knows_values
                })
                .and_then(|(at, _)| {
                    let body = ImmediateCall {
                        first_local,
                        locals: typer.flow.locals().to_vec(),
                        statements: statements.take()?,
                        nested_calls: std::mem::take(
                            &mut typer.anonymous_flow.as_mut()?.immediate_calls,
                        ),
                    };
                    Some((at, Rc::new(body)))
                });
            let lifted = typer
                .anonymous_flow
                .as_mut()
                .and_then(|scope| scope.lift.take())
                .map(|lift| lift.reads)
                .unwrap_or_default();
            let output = statements
                .filter(|_| closes && !needs_pack_inputs)
                .map(|statements| {
                    // GEN-7: a deferred selection survives closing over its
                    // lexical scope. Diagnostics still use the local IDs from
                    // the first reading, before close renumbers them.
                    typer
                        .results
                        .record_selection_scope(selections_before, typer.flow.locals());
                    let body = Body {
                        locals: typer.flow.locals().to_vec(),
                        statements,
                    };
                    close(
                        body,
                        (first_local, count),
                        &lifted,
                        Around {
                            value: !temporal,
                            out: typer.flow.out(),
                            stopping: typer.modes.hook() == Some(Hook::Stop),
                        },
                        &|pack, key| typer.packed_input_type(pack, Some(key)).cloned(),
                        &|read| typer.reads_child_alone(read),
                    )
                })
                // FN-7: a direct call whose closed body is not typed is
                // not its callee; what its body selected is taken back.
                .filter(|definition| {
                    direct_call.is_none() || typed(result.as_ref(), &definition.body)
                });
            if output.is_none() {
                typer.results.discard_selections(&mark.results);
            }
            typer.restore_read(&mut mark, false);
            let checked = CheckedAnonymous {
                definition: output,
                result,
                needs_pack_inputs,
                live_result,
            };
            (checked, nested_call)
        });
        self.anonymous_flow = outer_flow;
        if let Some((call, scope)) = nested_call.zip(self.anonymous_flow.as_mut()) {
            scope.immediate_calls.push(call);
        }
        checked
    }

    /// Whether a direct call's body is closed into a callee: in value
    /// code, not a graph's composition or a `type(...)` query's cold
    /// operand (FN-7, TYPE-18).
    fn closes_direct(&self) -> bool {
        !self.modes.graph() && !self.modes.type_query()
    }

    /// Whether a direct call given `arguments` composes a `fn`: "A direct
    /// call in composition gives the anonymous function kind `fn`" (FN-7),
    /// whatever it is given. An expression that must be a compile-time
    /// constant is no composition (UNIT-13), and nor is a condition, which
    /// reads only what is fixed (FN-20). In either, a connection among the
    /// arguments is still read as one, so that it is reported.
    fn composes_direct(&self, arguments: &[Argument]) -> bool {
        self.in_composition()
            && !self.modes.type_query()
            && (!(self.modes.compile_time() || self.modes.expecting())
                || arguments
                    .iter()
                    .any(|argument| self.category(&argument.value) == ValueCategory::Connection))
    }

    /// The direct call `(fn(x) => x + 1)(7)` supplies the parameter
    /// and result context for types the function leaves unwritten
    /// (FN-7). Its result is an ordinary value, or a connection where a
    /// graph gives it one, with no type representing the function itself.
    pub(super) fn call_anonymous(
        &mut self,
        function: &SourceUse,
        keyword: &TokenSite,
        list: &SourceUse,
        expected: Option<&Type>,
        at: Location,
    ) -> (ExprKind, Type) {
        // FN-7: "A direct call in composition gives the anonymous function
        // kind `fn`. Elsewhere it gives it kind `const fn`."
        let value = !self.modes.graph() || self.modes.compile_time();
        self.callback_constructs(function, value);
        if let Some(unread) = self.unread_pack_call(list) {
            // FN-19: a composed call gives a connection even where the pack
            // it waits for turns out to be empty.
            if self.composes_direct(&[]) {
                self.record_pack_connection(list.at(), true);
            }
            return unread;
        }
        let mut parameters = self.anonymous_parameters(function);
        let slots: Vec<_> = parameters
            .iter()
            .map(|(name, ty)| Slot {
                configuration: false,
                constant: false,
                name: name.text.as_ref(),
                ty: ty.clone().unwrap_or(Type::Unknown),
                // UNIT-8: an omitted argument of a written nullable type is null.
                required: !matches!(ty, Some(Type::Nullable(_))),
                pack: None,
                pack_bounds: (0, None),
                written_out: None,
                type_pack: None,
                listed: false,
                omits_null: false,
                any_size: ty.as_ref().is_some_and(takes_any_size),
            })
            .collect();
        let mut arguments = self.bind(keyword, list, &slots, Takes::Parameters);
        // FN-7, TYPE-12: check the value before inferring its parameter.
        for argument in &mut arguments {
            if !self.modes.graph() && self.reject_window_value(&argument.value) {
                argument.value.ty = Type::Unknown;
            }
            if let Some(index) = argument.parameter {
                parameters[index]
                    .1
                    .get_or_insert_with(|| argument.value.ty.clone());
            }
        }
        let written = self.anonymous_result(function);
        // FN-7, FN-17c: with none written and none its place says, the body
        // gives the result, or none.
        let infer_result = written.is_none() && expected.is_none_or(|ty| *ty == Type::Unknown);
        let result = written
            .or_else(|| expected.cloned())
            .unwrap_or(Type::Unknown);
        let composed = self.composes_direct(&arguments);
        let mut template = FunctionType {
            value: !composed,
            parameters: parameters
                .iter()
                .map(|(name, ty)| FunctionParameter::Fixed {
                    name: Some(name.text.as_ref().to_string()),
                    ty: ty.clone().unwrap_or(Type::Unknown),
                })
                .collect(),
            named_pack: None,
            result: None,
            result_admits_none: false,
            reference: false,
        };
        let CheckedAnonymous {
            definition,
            result,
            needs_pack_inputs,
            live_result,
        } = self.checked_anonymous(
            function,
            parameters,
            (Some(&result), infer_result),
            None,
            Some((at, &arguments)),
        );
        template.result.clone_from(&result);
        // FN-7, FN-14: value code calls the body it closed, with its
        // captures, as it calls a static function argument (FN-17). A
        // later instance must still check a body that waits for pack
        // inputs, even though the direct anonymous call then has no
        // representation (CTRL-16).
        let callee = if needs_pack_inputs {
            if composed {
                self.record_pack_connection(at, true);
            }
            Callee::DeferredPackCall
        } else if live_result && result.is_some() && definition.is_none() {
            // FN-7, FN-17c: a bare return is read as live while the result
            // is open, and gives no connection once it is known absent.
            Callee::UnreadWithConnection
        } else if let Some(definition) = definition {
            let AnonymousDefinition {
                mut body,
                captures,
                pack_captures,
                lifted,
            } = definition;
            // TIME-1: the body's other inputs are the children it reads.
            for child in lifted {
                // A call in a direct call that is given its children is
                // given them by that call in turn, not the whole input.
                let value = match self.lift_child(&child.path, child.whole, &child.read) {
                    Some(input) => Expr {
                        kind: ExprKind::Local(input),
                        ..child.read
                    },
                    None => child.read,
                };
                template.parameters.push(FunctionParameter::Fixed {
                    name: None,
                    ty: value.ty.clone(),
                });
                arguments.push(Argument {
                    parameter: Some(template.parameters.len() - 1),
                    pack: None,
                    value,
                });
            }
            super::record(self.env.program, &mut body, composed);
            Callee::Anonymous(Box::new(AnonymousFunction {
                at: function.at(),
                template,
                body,
                captures,
                pack_captures,
                specialization: AnonymousSpecialization {
                    pack_pass_keys: self.anonymous_pass_keys(),
                    ..Default::default()
                },
                given: false,
            }))
        } else if result.is_none() {
            // FN-7, FN-17c: a graph's call that keeps no callee still
            // says that its body gives no result.
            Callee::UnreadWithoutResult
        } else {
            Callee::Unread
        };
        let kind = ExprKind::Call {
            callee,
            arguments,
            form: Form::Named,
            text: None,
            braced: Vec::new(),
            lifted: false,
        };
        (kind, result.unwrap_or(Type::Unknown))
    }
}

/// True where a direct call's closed body can stand as its callee: its
/// result, if it gives one, and every local of the closed body, its inputs
/// and captures among them, have a known type (FN-7). One that names a generic
/// parameter is placed in each instance, as a static function argument
/// is (GEN-2, FN-17).
fn typed(result: Option<&Type>, body: &Body) -> bool {
    result.is_none_or(whole) && body.locals.iter().all(|local| whole(&local.ty))
}

/// What an anonymous function is written in, as closing it reads it.
#[derive(Clone, Copy)]
struct Around {
    /// It is a value function, and not a graph.
    value: bool,
    /// The enclosing node's `out`.
    out: Option<LocalId>,
    /// It stands in `stop`.
    stopping: bool,
}

/// ERR-14, FN-14, TIME-9: a checked read or a child operation needs the
/// parent's endpoint. A plain read of a child has no checked wrapper, but
/// taking its parent by value would read the children not asked for too.
fn child_capture_root<'a>(
    expression: &'a Expr,
    first: LocalId,
    out: Option<LocalId>,
    checked_projection: &dyn Fn(&Expr) -> bool,
) -> Option<&'a ExprKind> {
    match &expression.kind {
        ExprKind::ChildEndpoint { child, .. }
        | ExprKind::ChildEndpointOf(child)
        | ExprKind::CheckedChild { read: child, .. }
        | ExprKind::CheckedWhole(child)
        | ExprKind::CheckedWindow(child) => Some(&child.place_root().kind),
        ExprKind::Field { .. } | ExprKind::Index { .. } => {
            let root = expression.place_root();
            // FN-19: keep the entry key so the call borrows only that
            // packed input, even when the body reads its child as a value.
            let local = match root.kind {
                ExprKind::Local(local) | ExprKind::Narrowed(local) => local,
                ExprKind::PackEntry { pack, .. } => pack,
                _ => return None,
            };
            (local < first && Some(local) != out && checked_projection(expression))
                .then_some(&root.kind)
        }
        _ => None,
    }
}

/// Put the anonymous function's inputs and captures first in its own
/// local table. Every outer reference then has an explicit input.
/// `packed_type` gives the endpoint's type of an entry of an enclosing pack
/// of temporal inputs.
fn close(
    mut body: Body,
    (first, parameters): (LocalId, usize),
    lifted: &[LiftedChild],
    Around {
        value,
        out,
        stopping,
    }: Around,
    packed_type: &dyn Fn(LocalId, &PackKey) -> Option<Type>,
    checked_projection: &dyn Fn(&Expr) -> bool,
) -> AnonymousDefinition {
    super::held_entries::read_held_entries(&mut body.statements, &body.locals);
    let mut captures = Vec::new();
    let mut packed: Vec<(LocalId, PackKey, Type)> = Vec::new();
    // An entry read as an endpoint anywhere in the body is captured as one,
    // whichever of its reads is met first.
    let mut capture_entry = |pack: LocalId, key: &PackKey, ty: &Type| {
        if pack >= first {
            return;
        }
        match packed
            .iter_mut()
            .find(|(outer, entry, _)| *outer == pack && entry == key)
        {
            Some((_, _, held)) if matches!(ty, Type::Endpoint(_)) => held.clone_from(ty),
            Some(_) => {}
            None => packed.push((pack, key.clone(), ty.clone())),
        }
    };
    let mut endpoints = HashSet::new();
    let mut asks_entry = false;
    let mut captured = |local: LocalId| {
        if local < first && !captures.contains(&local) {
            captures.push(local);
        }
    };
    walk_statement_nodes(&body.statements, &mut |node| {
        let Node::Expression(expression) = node else {
            return;
        };
        match &expression.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) | ExprKind::BoundChild(local) => {
                captured(*local);
            }
            ExprKind::EndpointOf(local) => {
                captured(*local);
                // FN-14, TIME-9: a native endpoint<T> argument borrows the
                // input even when no operation such as valid names it.
                if value
                    && *local < first
                    && Some(*local) != out
                    && matches!(expression.ty, Type::Endpoint(_))
                {
                    endpoints.insert(*local);
                }
            }
            ExprKind::PackEntry { pack, key, .. } => capture_entry(*pack, key, &expression.ty),
            ExprKind::Endpoint {
                inputs: Some(locals),
                ..
            } => {
                locals.iter().copied().for_each(&mut captured);
                // FN-14, TIME-9: an operation on a captured input asks its
                // endpoint, and a read it guards waits for the answer.
                if value {
                    let inputs = locals.iter().filter(|&&local| Some(local) != out);
                    endpoints.extend(inputs.filter(|&&local| local < first));
                }
            }
            // FN-14, TIME-9: an operation that names an entry of a pack asks
            // the endpoint of each of its inputs.
            ExprKind::PackedEndpoint { inputs, .. } if value => {
                for input in inputs {
                    match &input.kind {
                        ExprKind::EndpointOf(local) if *local < first && Some(*local) != out => {
                            endpoints.insert(*local);
                        }
                        ExprKind::PackEntry { pack, key, .. } => {
                            asks_entry = true;
                            capture_entry(*pack, key, &Type::Endpoint(Box::new(input.ty.clone())));
                        }
                        _ => {}
                    }
                }
            }
            _ if value => match child_capture_root(expression, first, out, checked_projection) {
                Some(ExprKind::Local(local) | ExprKind::Narrowed(local)) if *local < first => {
                    endpoints.insert(*local);
                }
                Some(ExprKind::PackEntry { pack, key, .. }) => {
                    if let Some(ty) = packed_type(*pack, key) {
                        capture_entry(*pack, key, &Type::Endpoint(Box::new(ty)));
                    }
                }
                _ => {}
            },
            _ => {}
        }
        let target = match &expression.kind {
            ExprKind::Call { callee, .. } => Some(callee),
            ExprKind::StaticCallable(callee) => Some(&**callee),
            _ => None,
        };
        if let Some(Callee::Anonymous(function)) = target {
            for (index, &local) in function.captures.iter().enumerate() {
                if let Some(key) = function.capture_pack_key(index) {
                    capture_entry(local, key, function.capture_type(index));
                    continue;
                }
                captured(local);
                if value
                    && local < first
                    && matches!(function.capture_type(index), Type::Endpoint(_))
                {
                    endpoints.insert(local);
                }
            }
        }
    });
    if asks_entry || !endpoints.is_empty() {
        read_as_endpoints(&mut body, &endpoints, stopping);
    }
    let ordinary_locals = body.locals.len();
    let ordinary_captures = captures.len();
    let pack_captures = materialize_pack_captures(&mut body, &mut captures, &packed);
    inputs_first(
        &mut body,
        (first, parameters, ordinary_locals),
        lifted,
        &captures[..ordinary_captures],
        &endpoints,
    );
    AnonymousDefinition {
        body,
        captures,
        pack_captures,
        lifted: lifted.to_vec(),
    }
}

/// Orders the locals of `body` as its callers give them: the `parameters`
/// from `first`, the children `lifted`, the captures of whole bindings and
/// those of pack entries, whose locals start at `ordinary_locals`, and then
/// its own. A capture in `endpoints` is declared as one (FN-14, TIME-1).
fn inputs_first(
    body: &mut Body,
    (first, parameters, ordinary_locals): (LocalId, usize, usize),
    lifted: &[LiftedChild],
    captures: &[LocalId],
    endpoints: &HashSet<LocalId>,
) {
    let mut remapped = vec![0; body.locals.len()];
    // TIME-1: the children a direct call is given follow its parameters.
    let given = |local: &LocalId| lifted.iter().any(|child| child.input == *local);
    let order = (first..first + parameters)
        .chain(lifted.iter().map(|child| child.input))
        .chain(captures.iter().copied())
        .chain(ordinary_locals..body.locals.len())
        .chain((first + parameters..ordinary_locals).filter(|local| !given(local)))
        // ERR-14: an enclosing `let` that holds a captured input, whose name
        // an instance may read here again.
        .chain((0..first).filter(|&local| {
            let Some(crate::hir::Held::Input(at)) = &body.locals[local].holds else {
                return false;
            };
            captures.iter().any(|&held| body.locals[held].at == *at)
        }));
    body.locals = order
        .enumerate()
        .map(|(new, old)| {
            remapped[old] = new;
            let mut local = body.locals[old].clone();
            if endpoints.contains(&old) && !matches!(local.ty, Type::Endpoint(_)) {
                local.ty = Type::Endpoint(Box::new(local.ty));
            }
            local
        })
        .collect();
    remap_locals(body, &remapped);
}

/// Reads each captured input of `endpoints` in `body` as an endpoint: an
/// operation on one asks it, and a read of its value waits until it is reached
/// (FN-14, TIME-9, ERR-14). `stopping` says the function stands in `stop`.
fn read_as_endpoints(body: &mut Body, endpoints: &HashSet<LocalId>, stopping: bool) {
    let locals = &body.locals;
    walk_statements_mut(&mut body.statements, &mut |expression| {
        let asked = match &expression.kind {
            ExprKind::Endpoint {
                operation,
                inputs: Some(inputs),
            } => inputs
                .iter()
                .map(|local| {
                    endpoints
                        .contains(local)
                        .then(|| bound(locals, *local, expression))
                })
                .collect::<Option<Vec<_>>>()
                .map(|children| (*operation, children)),
            // An entry is given its own local, bound to its endpoint, once
            // the captures are known (`materialize_pack_captures`).
            ExprKind::PackedEndpoint { operation, inputs } => inputs
                .iter()
                .map(|input| match &input.kind {
                    ExprKind::EndpointOf(local) => endpoints
                        .contains(local)
                        .then(|| bound(locals, *local, input)),
                    ExprKind::PackEntry { .. } => Some(input.clone()),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
                .map(|children| (*operation, children)),
            _ => None,
        };
        if let Some((operation, children)) = asked
            && !children.is_empty()
        {
            *expression = if stopping && operation == EndpointOperation::IsActive {
                // TIME-5: "Every input is passive in `stop`".
                Expr {
                    kind: ExprKind::Literal(Value::Bool(false)),
                    ..expression.clone()
                }
            } else {
                captured_operation(operation, children, expression)
            };
        }
        match expression.kind {
            // TIME-1, TIME-9: pass the captured endpoint on without
            // reading its payload at the call.
            ExprKind::EndpointOf(local)
                if endpoints.contains(&local) && matches!(expression.ty, Type::Endpoint(_)) =>
            {
                let input = bound(locals, local, expression);
                expression.kind = ExprKind::ChildEndpointOf(Box::new(input));
            }
            ExprKind::Local(local)
                if endpoints.contains(&local) && !matches!(expression.ty, Type::Endpoint(_)) =>
            {
                expression.kind = ExprKind::BoundChild(local);
            }
            // ERR-12: the endpoint is read as it is declared, and then
            // as the payload a test has proved there.
            ExprKind::Narrowed(local)
                if endpoints.contains(&local) && !matches!(expression.ty, Type::Endpoint(_)) =>
            {
                let read = bound(locals, local, expression);
                expression.kind = ExprKind::PresentChild(Box::new(read));
            }
            _ => {}
        }
    });
}

/// The captured input `local`, bound in `locals`, read as an endpoint where
/// `whole` stands (FN-14, ERR-14).
fn bound(locals: &[crate::hir::Local], local: LocalId, whole: &Expr) -> Expr {
    let ty = match &locals[local].ty {
        Type::Endpoint(payload) => payload.as_ref().clone(),
        ty => ty.clone(),
    };
    Expr {
        kind: ExprKind::BoundChild(local),
        ty,
        ..whole.clone()
    }
}

/// `operation` on the captured endpoints `children`, as `whole` has it, asked of
/// each in turn (FN-14, TIME-9). TIME-3: `modified(a, b)` is true
/// where one of them is modified, and any other test where each one holds.
fn captured_operation(operation: EndpointOperation, children: Vec<Expr>, whole: &Expr) -> Expr {
    let asked = |child: Expr| Expr {
        kind: ExprKind::ChildEndpoint {
            operation,
            child: Box::new(child),
        },
        ..whole.clone()
    };
    let joined = match operation {
        EndpointOperation::Modified => BinaryOperator::Or,
        _ => BinaryOperator::And,
    };
    children
        .into_iter()
        .map(asked)
        .reduce(|left, right| Expr {
            kind: ExprKind::Binary {
                operator: joined,
                left: Box::new(left),
                right: Box::new(right),
                test_candidates: Default::default(),
            },
            ..whole.clone()
        })
        .expect("an operation on a captured input names it")
}

/// Give each captured entry its own local inside the closed function, including
/// where the entry is only captured by a more deeply nested anonymous body.
fn materialize_pack_captures(
    body: &mut Body,
    captures: &mut Vec<LocalId>,
    packed: &[(LocalId, PackKey, Type)],
) -> Vec<(usize, PackKey)> {
    if packed.is_empty() {
        return Vec::new();
    }
    let start = body.locals.len();
    let mut pack_captures = Vec::new();
    for (pack, key, ty) in packed {
        let mut name = format!("pack_capture_{}", pack_captures.len());
        while body.locals.iter().any(|local| local.name == name) {
            name.push('_');
        }
        let binding = crate::hir::Local {
            ty: ty.clone(),
            name,
            ..body.locals[*pack].clone()
        };
        body.locals.push(binding);
        pack_captures.push((captures.len(), key.clone()));
        captures.push(*pack);
    }
    let entry = |pack, key: &PackKey| {
        packed
            .iter()
            .position(|(outer, captured, _)| *outer == pack && captured == key)
            .map(|offset| start + offset)
    };
    walk_statements_mut(&mut body.statements, &mut |expression| {
        let callee = match &mut expression.kind {
            ExprKind::PackEntry { pack, key, .. } => {
                if let Some(local) = entry(*pack, key) {
                    let endpoint = matches!(packed[local - start].2, Type::Endpoint(_));
                    expression.kind = if endpoint {
                        ExprKind::BoundChild(local)
                    } else {
                        ExprKind::Local(local)
                    };
                }
                return;
            }
            ExprKind::Call { callee, .. } => callee,
            ExprKind::StaticCallable(callee) => std::sync::Arc::make_mut(callee),
            _ => return,
        };
        if let Callee::Anonymous(function) = callee {
            function.pack_captures.retain(|(index, key)| {
                let local = &mut function.captures[*index];
                if let Some(slot) = entry(*local, key) {
                    *local = slot;
                    false
                } else {
                    true
                }
            });
        }
    });
    // ERR-12: a capture that is a value is narrowed by its name, as any local is.
    walk_statements_mut(&mut body.statements, &mut |expression| {
        if let ExprKind::PresentChild(read) = &expression.kind
            && let ExprKind::Local(local) = read.kind
        {
            expression.kind = ExprKind::Narrowed(local);
        }
    });
    pack_captures
}

/// Remap the body's references after fitting its captures.
pub(crate) fn remap_locals(body: &mut Body, slots: &[LocalId]) {
    crate::hir::remap_locals(&mut body.statements, slots);
}

/// Record the declaration slots used by this anonymous body, including
/// the slots referenced in a nested anonymous argument.
pub(crate) fn used_function_parameters(body: &Body, used: &mut Vec<usize>) {
    walk_statements(&body.statements, &mut |expression| {
        let target = match &expression.kind {
            ExprKind::Call { callee, .. } => callee,
            ExprKind::StaticCallable(callee) => callee,
            _ => return,
        };
        match target {
            Callee::Parameter { parameter, .. } => used.push(*parameter),
            Callee::Anonymous(nested) => used_function_parameters(&nested.body, used),
            _ => {}
        }
    });
}
