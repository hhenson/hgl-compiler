//! What a value is in a graph: a connection, or an ordinary value known
//! while the graph is built, and the places that take no connection
//! (FN-3, FN-6, CTRL-14, EXPR-14). Part of the typing pass ([`super`]).

pub(super) use crate::constant::sequence_element;
use crate::layout_queries::LayoutChecks;
use crate::values::deltas::DeltaProperties;
use crate::values::operands::SourceOperands;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use super::SourceUse;
use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

use super::callback_bindings::{map_bindings, native_collection_callback, splits};
use super::fit::{nullable, open, whole};
use super::forms::{atomic_payload, index_result, indexed_payload, iterates, received_type};
use super::held::held_type;
use super::{CapturedOutput, Typer, non_null_read};
use crate::declared::names_parameter;
use crate::hir::{
    AnonymousFunction, Argument as CallArgument, BinaryOperator, Body, Callee, Expr, ExprKind,
    Form, IfInference, LabelValue, Local, LocalId, Node, NodeMut, Raise, Run, Stmt, Value,
    ValueCategory, walk_statement_nodes, walk_statement_nodes_mut, walk_statements_mut,
};
use crate::program::{DeclarationKind, INTERFACE_PATH, LocalKind, Program, Role};
use crate::types::{Argument, Constant, ConstantValue, Detail, NamedKind, Type};
use crate::{codes, error};

/// Immutable values known while checking an immediate call or counting channel sites.
#[derive(Clone, Copy)]
pub(crate) struct ImmediateValues<'a> {
    program: &'a Program,
    generics: &'a [(Location, Argument)],
    locals: &'a [(LocalId, Rc<Expr>)],
    ranges: &'a [(LocalId, Range<i64>)],
    range_aliases: Option<&'a HashMap<LocalId, LocalId>>,
    call_categories: Option<&'a HashMap<Location, ValueCategory>>,
}

/// Categories established along the reached paths of an immediate call.
/// An absent local keeps the category given by the typing pass.
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct ReachedLocals {
    connections: HashSet<LocalId>,
    ordinary: HashSet<LocalId>,
}

impl ReachedLocals {
    /// Captures belong to the calling scope; the callee owns later IDs.
    pub(super) fn keep_before(&mut self, first: LocalId) {
        self.connections.retain(|local| *local < first);
        self.ordinary.retain(|local| *local < first);
    }

    /// A fresh lexical binding has no facts from a prior reached pass.
    pub(super) fn clear(&mut self, local: LocalId) {
        self.connections.remove(&local);
        self.ordinary.remove(&local);
    }

    /// A reached write, or a loop binding from a reached collection.
    pub(super) fn set(&mut self, local: LocalId, category: ValueCategory) {
        self.clear(local);
        match category {
            ValueCategory::Connection => {
                self.connections.insert(local);
            }
            ValueCategory::Value => {
                self.ordinary.insert(local);
            }
            ValueCategory::Unsettled => {}
        }
    }

    /// A connection can arrive from either path. An ordinary override
    /// must hold on every path that can reach the next read.
    pub(super) fn join(&mut self, other: &Self) {
        self.connections.extend(&other.connections);
        self.ordinary.retain(|local| other.ordinary.contains(local));
    }

    fn category(&self, local: LocalId) -> Option<ValueCategory> {
        if self.connections.contains(&local) {
            Some(ValueCategory::Connection)
        } else if self.ordinary.contains(&local) {
            Some(ValueCategory::Value)
        } else {
            None
        }
    }
}

/// What is known beside the locals where a category is asked.
#[derive(Clone, Copy, Default)]
struct CategoryFacts<'a> {
    /// The functions given for the function parameters (FN-17).
    functions: &'a [(usize, Callee)],
    /// What the captures of each are together.
    callback_captures: &'a [ValueCategory],
    evaluated: Option<ImmediateValues<'a>>,
    reached: Option<&'a ReachedLocals>,
    /// The deferred pack reads known to be connections
    /// ([`Typer::pack_connections`]).
    pack_connections: Option<&'a HashSet<Location>>,
}

impl<'a> ImmediateValues<'a> {
    /// Both the written generic arguments and local bindings are lexical.
    pub(crate) fn new(
        program: &'a Program,
        generics: &'a [(Location, Argument)],
        locals: &'a [(LocalId, Rc<Expr>)],
    ) -> Self {
        Self {
            program,
            generics,
            locals,
            ranges: &[],
            range_aliases: None,
            call_categories: None,
        }
    }

    /// The remaining iteration values where a fixed range was too large to walk.
    pub(super) fn with_ranges(
        mut self,
        ranges: &'a [(LocalId, Range<i64>)],
        aliases: &'a HashMap<LocalId, LocalId>,
    ) -> Self {
        self.ranges = ranges;
        self.range_aliases = Some(aliases);
        self
    }

    /// Results of direct calls evaluated by this immediate flow.
    pub(super) fn with_call_categories(
        mut self,
        calls: &'a HashMap<Location, ValueCategory>,
    ) -> Self {
        self.call_categories = Some(calls);
        self
    }

    /// A checked ordinary expression reduced by the bounded const reader.
    pub(crate) fn read(self, expression: &Expr) -> Option<Expr> {
        crate::known_constants::immediate_value(
            self.program,
            expression,
            self.generics,
            self.locals,
        )
        .ok()
    }

    /// A known selector already in the representation of a `switch` label.
    pub(super) fn selector(self, expression: &Expr) -> Option<LabelValue> {
        Self::as_selector(self.read(expression)?)
    }

    /// CTRL-6: use the same label representation for an already evaluated selector.
    pub(crate) fn as_selector(value: Expr) -> Option<LabelValue> {
        match value.kind {
            ExprKind::Literal(Value::Bool(value)) => Some(LabelValue::Bool(value)),
            ExprKind::Literal(Value::Int(value)) => Some(LabelValue::Int(value)),
            ExprKind::Literal(Value::Str(value)) => Some(LabelValue::Str(value)),
            ExprKind::EnumMember { member, .. } => Some(LabelValue::Member(member)),
            _ => None,
        }
    }

    /// A known Boolean condition of an immediate call.
    pub(super) fn condition(self, expression: &Expr) -> Option<bool> {
        if let Some(LabelValue::Bool(value)) = self.selector(expression) {
            return Some(value);
        }
        if self.ranges.is_empty() {
            return None;
        }
        let (operator, left, right) = self.builtin_binary(expression)?;
        if matches!(operator, BinaryOperator::And | BinaryOperator::Or) {
            let left = self.condition(left)?;
            return if left == (operator == BinaryOperator::Or) {
                Some(left)
            } else {
                self.condition(right)
            };
        }
        let (min, max) = self.integer_bounds(left)?;
        let (right_min, right_max) = self.integer_bounds(right)?;
        use BinaryOperator::{Equal, Greater, GreaterEqual, Less, LessEqual, NotEqual};
        if self.range_bounds(left).is_some() && self.range_local(left) == self.range_local(right) {
            return match operator {
                Equal | LessEqual | GreaterEqual => Some(true),
                NotEqual | Less | Greater => Some(false),
                _ => None,
            };
        }
        let (always, never) = match operator {
            Equal | NotEqual => {
                let equal = min == max && right_min == right_max && min == right_min;
                let different = max < right_min || right_max < min;
                if operator == Equal {
                    (equal, different)
                } else {
                    (different, equal)
                }
            }
            Less => (max < right_min, min >= right_max),
            LessEqual => (max <= right_min, min > right_max),
            Greater => (min > right_max, max <= right_min),
            GreaterEqual => (min >= right_max, max < right_min),
            _ => return None,
        };
        (always || never).then_some(always)
    }

    /// A known threshold compared with this range's binding or an alias.
    pub(super) fn comparison_boundary(self, expression: &Expr, binding: LocalId) -> Option<i64> {
        use BinaryOperator::{Equal, Greater, GreaterEqual, Less, LessEqual, NotEqual};
        let (operator, left, right) = self.builtin_binary(expression)?;
        if !matches!(
            operator,
            Equal | NotEqual | Less | LessEqual | Greater | GreaterEqual
        ) {
            return None;
        }
        let other = match (self.range_local(left), self.range_local(right)) {
            (Some(local), _) if local == binding => right,
            (_, Some(local)) if local == binding => left,
            _ => return None,
        };
        let LabelValue::Int(value) = self.selector(other)? else {
            return None;
        };
        Some(value)
    }

    fn builtin_binary(self, expression: &Expr) -> Option<(BinaryOperator, &Expr, &Expr)> {
        let binary = expression.kind.binary()?;
        crate::known_constants::builtin_operation(self.program, expression).then_some(binary)
    }

    /// The lexical local, following direct immutable copies to their source.
    pub(super) fn range_local(self, expression: &Expr) -> Option<LocalId> {
        let (ExprKind::Local(local) | ExprKind::Narrowed(local)) = expression.kind else {
            return None;
        };
        Some(
            self.range_aliases
                .and_then(|aliases| aliases.get(&local))
                .copied()
                .unwrap_or(local),
        )
    }

    /// Inclusive integer bounds of an active range binding.
    pub(super) fn range_bounds(self, expression: &Expr) -> Option<(i64, i64)> {
        let local = self.range_local(expression)?;
        let (_, range) = self.ranges.iter().find(|(id, _)| *id == local)?;
        // Only nonempty ranges are installed, so end - 1 cannot overflow.
        Some((range.start, range.end - 1))
    }

    /// Inclusive integer bounds of a known value or an active range binding.
    fn integer_bounds(self, expression: &Expr) -> Option<(i64, i64)> {
        if let Some(bounds) = self.range_bounds(expression) {
            return Some(bounds);
        }
        let LabelValue::Int(value) = self.selector(expression)? else {
            return None;
        };
        Some((value, value))
    }
}

impl<'a> Typer<'a> {
    /// Reads with a graph's `locals` in scope, then puts the reader's own back.
    fn with_graph_locals<R>(
        &mut self,
        locals: &mut Vec<Local>,
        read: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.flow.swap_locals(locals);
        let result = read(self);
        self.flow.swap_locals(locals);
        result
    }

    /// The category of a graph's `var` against that of a value assigned
    /// to it.
    ///
    /// CTRL-14: "A `var` keeps the category of its first value
    /// (EXPR-3): a connection assigned to one that holds an ordinary
    /// value, or the reverse, rejects (EXPR-4). Under a temporal
    /// condition a `var` declared before the `if` is assigned in a
    /// branch only where it is a connection: one that holds an ordinary
    /// value would have its value chosen at runtime, and the assignment
    /// rejects." A `var` declared with no value takes the category of
    /// the first value it is assigned, and what is not settled is not
    /// judged.
    ///
    /// `given` is the category of what is assigned, and where it is
    /// written. `inside` is true for an assignment into a place of the
    /// `var` (EXPR-15). The `var` is then rebound to itself with one
    /// place another value: a connection stays one whatever the place
    /// is given, an ordinary value wired there as a constant (FN-3),
    /// and an ordinary value given a connection, or a place a
    /// connection selects, would become one.
    pub(super) fn assigned_category(
        &mut self,
        local: LocalId,
        (given, at): (ValueCategory, Location),
        inside: bool,
    ) {
        let binding = &self.flow.locals()[local];
        let unsettled = binding.category == ValueCategory::Unsettled;
        // FN-19: a `var` whose first value is a pack read known to be a
        // connection keeps that category, though an instance settles it.
        let connected = unsettled && self.pack_connections.contains(&binding.at);
        if unsettled && !inside && !(connected && given == ValueCategory::Value) {
            self.flow.settle_category(local, given);
        }
        let mut binding = Cow::Borrowed(&self.flow.locals()[local]);
        if connected {
            binding.to_mut().category = ValueCategory::Connection;
        }
        // Declared before the nearest `if` selected at runtime.
        let chosen_at_runtime = self.flow.temporal().is_some_and(|outside| local < outside);
        if let Some(report) = assignment_category(&binding, (given, at), inside, chosen_at_runtime)
        {
            self.results.diagnostics.emit(report);
        }
    }

    /// What a value read in a graph is (FN-3), as [`category`] says,
    /// with the locals read so far.
    pub(super) fn category(&self, value: &Expr) -> ValueCategory {
        let known = self
            .anonymous_flow
            .as_ref()
            .filter(|_| !self.modes.type_query())
            .and_then(|body| body.immediate_values.as_deref())
            .map(|locals| ImmediateValues::new(self.env.program, self.env.instance(), locals));
        self.category_with_reached_locals(self.flow.locals(), value, known, None)
    }

    /// Classify an immediately invoked result with the reached writes in
    /// its discarded body. The additional categories belong to that call.
    pub(super) fn category_with_reached_locals(
        &self,
        locals: &[Local],
        value: &Expr,
        known: Option<ImmediateValues<'_>>,
        reached: Option<&ReachedLocals>,
    ) -> ValueCategory {
        let facts = CategoryFacts {
            functions: self.env.inputs.pack_functions,
            callback_captures: &self.selection.callback_captures,
            evaluated: known,
            reached,
            pack_connections: None,
        };
        category_with_facts(self.env.program, locals, value, facts)
    }

    /// What `value` is where a constant is required (FN-3). A read of a
    /// temporal pack awaits its instance, and [`Typer::category`] leaves it
    /// unsettled, as its type and its call can be. That it is a connection
    /// is known all the same, whatever entries the pack is given (FN-19).
    pub(super) fn constant_place_category(&self, value: &Expr) -> ValueCategory {
        let facts = CategoryFacts {
            pack_connections: Some(&self.pack_connections),
            ..CategoryFacts::default()
        };
        category_with_facts(self.env.program, self.flow.locals(), value, facts)
    }

    /// Records whether what is written at `at`, a call that gives a pack or
    /// a local's name, is a connection whatever the pack holds. A later
    /// reading of the same place, as of an anonymous function's body with
    /// other inputs, replaces what an earlier one said.
    pub(super) fn record_pack_connection(&mut self, at: Location, connects: bool) {
        if connects {
            self.pack_connections.insert(at);
        } else {
            self.pack_connections.remove(&at);
        }
    }

    /// FN-3: "Where a constant is required ... a `const` parameter's
    /// argument ... a connection rejects." A connection has no value
    /// while the graph is built. TIME-2: "Composition describes a typed
    /// graph without reading live payloads."
    pub(super) fn constants_of(&mut self, kind: &ExprKind) {
        check_const_arguments(
            self.env.program,
            self.flow.locals(),
            kind,
            Some(&self.pack_connections),
            self.results.diagnostics,
        );
    }

    /// True when `value` is a connection of a graph's body: what a
    /// temporal input or a graph's result is given in composition.
    pub(super) fn composes(&self, value: &Expr) -> bool {
        self.in_composition() && self.category(value) == ValueCategory::Connection
    }

    /// True while a graph's composition is read, where a place expects a
    /// connection (FN-3).
    pub(super) fn in_composition(&self) -> bool {
        self.modes.graph() && !self.env.testing() && self.modes.hook().is_none()
    }
}

/// FN-4 and GEN-5 prefer the role the operands can call directly.
/// In composition an unsettled operand keeps the temporal preference
/// until its category can be determined.
pub(super) fn preferred_call_role(
    composing: bool,
    operands: impl IntoIterator<Item = ValueCategory>,
) -> Role {
    if composing
        && operands
            .into_iter()
            .any(|operand| operand != ValueCategory::Value)
    {
        Role::Temporal
    } else {
        Role::Value
    }
}

/// A connection decides the category of combined operands. With no
/// connection, an unsettled operand keeps the combination unsettled.
pub(super) fn join_categories(one: ValueCategory, other: ValueCategory) -> ValueCategory {
    use ValueCategory::{Connection, Unsettled, Value};
    match (one, other) {
        (Connection, _) | (_, Connection) => Connection,
        (Unsettled, _) | (_, Unsettled) => Unsettled,
        _ => Value,
    }
}

/// What the captures of `function` are together (FN-17), `of` giving the
/// category of each binding. A member of an interface that its body reads
/// is a connection (SVC-10), and counts before `member_captures` has made
/// it a capture: the statements of an adaptor's body are read before that.
pub(super) fn captured_category(
    function: &AnonymousFunction,
    of: impl Fn(LocalId) -> ValueCategory,
) -> ValueCategory {
    let captured = function
        .captures
        .iter()
        .map(|&local| of(local))
        .fold(ValueCategory::Value, join_categories);
    if captured != ValueCategory::Connection && function.reads_member() {
        return ValueCategory::Connection;
    }
    captured
}

/// The same CTRL-14 comparison, once the categories of both sides are known.
pub(super) fn assignment_category(
    binding: &Local,
    (given, at): (ValueCategory, Location),
    inside: bool,
    chosen_at_runtime: bool,
) -> Option<Diagnostic> {
    use ValueCategory::{Connection, Value};
    let name = &binding.name;
    let message = match (binding.category, given) {
        (Value, Connection) => format!(
            "`{name}` holds an ordinary value, and this is a connection: a `var` keeps \
             the category of its first value"
        ),
        (Connection, Value) if !inside => format!(
            "`{name}` is a connection, and this is an ordinary value: a `var` keeps the \
             category of its first value"
        ),
        (Value, Value) if chosen_at_runtime => format!(
            "`{name}` holds an ordinary value, and this branch is selected at runtime: \
             its value would not be known while the graph is built"
        ),
        _ => return None,
    };
    Some(
        error(
            Category::Type,
            codes::BINDING_CATEGORY,
            at,
            message,
            "CTRL-14",
        )
        .with_related(binding.at, "declared here"),
    )
}

/// FN-15, GEN-5b.3: a changing function or operator needs ordinary values.
pub(super) fn var_connection(callee: &str, at: Location) -> Diagnostic {
    error(
        Category::Phase,
        codes::CONNECTION_AS_CONSTANT,
        at,
        format!(
            "`{callee}` has a `var` parameter and is not lifted: this is a connection, and it takes an ordinary value"
        ),
        "FN-15",
    )
}

/// SVC-3a, MESH-9: a configured function fixes its options at wiring time,
/// including when only a generic instance reveals a connection (GEN-7).
pub(super) fn reference_connection(name: &str, mesh: bool, word: &str, at: Location) -> Diagnostic {
    error(
        Category::Phase,
        codes::CONNECTION_AS_CONSTANT,
        at,
        format!(
            "the option `{word}` of `{name}` is fixed when the graph is built, and this \
             is a connection"
        ),
        if mesh {
            "MESH-9"
        } else if word == INTERFACE_PATH {
            "SVC-3"
        } else {
            "SVC-7"
        },
    )
}

/// FN-3: checks the const inputs of a call using its current graph categories.
fn check_const_arguments(
    program: &Program,
    locals: &[Local],
    kind: &ExprKind,
    pack_connections: Option<&HashSet<Location>>,
    diagnostics: &mut Diagnostics,
) {
    let facts = CategoryFacts {
        pack_connections,
        ..CategoryFacts::default()
    };
    let category = |value: &Expr| category_with_facts(program, locals, value, facts);
    // GEN-7, SVC-3a, MESH-9: check each option at its source. The copies
    // passed as hidden arguments have no slot in the declared signature.
    if let ExprKind::StaticCallable(callee) = kind
        && let Callee::Function {
            module,
            declaration,
            options: Some(options),
            ..
        } = &**callee
    {
        let target = &program.modules[*module].declarations[*declaration];
        let mesh = target.kind == DeclarationKind::Mesh;
        let mut check = |name: &str, option: &Expr| {
            if category(option) == ValueCategory::Connection {
                diagnostics.emit(reference_connection(&target.name, mesh, name, option.at));
            }
        };
        if let Some(timeout) = &options.timeout {
            check(crate::program::REQUEST_TIMEOUT, timeout);
        }
        for (name, option) in &options.mesh {
            check(name, option);
        }
    }
    // ERR-8: repeat the check when a generic instance settles the category.
    if let ExprKind::Capture {
        restart: Some(option),
        ..
    } = kind
        && category(option) == ValueCategory::Connection
    {
        diagnostics.emit(error(
            Category::Phase,
            codes::CONNECTION_AS_CONSTANT,
            option.at,
            "the restart option of `capture` needs a wiring-time bool".to_string(),
            "ERR-8",
        ));
    }
    let ExprKind::Call {
        callee, arguments, ..
    } = kind
    else {
        return;
    };
    let (module, declaration) = match callee {
        Callee::Function {
            module,
            declaration,
            ..
        }
        | Callee::Candidate {
            module,
            declaration,
            ..
        } => (*module, *declaration),
        // An operation the body requires: the operator's own
        // signature says which of its parameters is `const`
        // (GEN-4).
        Callee::Required {
            operator: (module, declaration),
            ..
        } => (*module, *declaration),
        Callee::Parameter { .. }
        | Callee::Anonymous(_)
        | Callee::DeferredOperator(_)
        | Callee::DeferredPackCall
        | Callee::DeferredValue
        | Callee::UnreadWithConnection
        | Callee::UnreadWithoutResult
        | Callee::Unread => {
            return;
        }
    };
    let Some(Detail::Callable(signature)) = program.modules[module].details.get(declaration) else {
        return;
    };
    check_map_constants(program, callee, arguments, category, diagnostics);
    for argument in arguments {
        let parameter = argument
            .parameter
            .and_then(|index| signature.parameters.get(index));
        let Some(parameter) = parameter else {
            continue;
        };
        // What is not settled is not judged: it may be a value.
        if parameter.constant && category(&argument.value) == ValueCategory::Connection {
            diagnostics.emit(error(
                Category::Phase,
                codes::CONNECTION_AS_CONSTANT,
                argument.value.at,
                format!(
                    "`{}` is a `const` parameter, and this is a connection: it has no \
                     value while the graph is built",
                    parameter.name
                ),
                "FN-3",
            ));
        }
    }
}

/// MAP-2, MAP-7, FN-1: a keyed map, or one over a list that grows, has no body that
/// calls its callback. Its arguments are held here to what the callback's `const`
/// parameters take.
fn check_map_constants(
    program: &Program,
    callee: &Callee,
    arguments: &[CallArgument],
    category: impl Fn(&Expr) -> ValueCategory,
    diagnostics: &mut Diagnostics,
) {
    let Some((map, callback, _)) = native_collection_callback(program, callee, arguments, "map")
    else {
        return;
    };
    let Type::Function(function) = &callback.ty else {
        return;
    };
    let Some(bindings) = map_bindings(map, &function.parameters, arguments) else {
        return;
    };
    for binding in bindings {
        let Some(parameter) = binding.item.declared().filter(|item| item.constant) else {
            continue;
        };
        let Some((_, argument)) = binding.given else {
            continue;
        };
        let name = &parameter.name;
        let given = &argument.value;
        let message = if category(given) == ValueCategory::Connection {
            format!(
                "the `map` gives this to `{name}`, a `const` parameter, and it is a \
                 connection: it has no value while the graph is built"
            )
        } else if splits(&parameter.ty, &given.ty) {
            // An entry is a connection, whatever the collection is.
            format!(
                "the `map` splits this for `{name}`, a `const` parameter: each child \
                 has its entry when it starts, after the graph is built"
            )
        } else {
            continue;
        };
        diagnostics.emit(
            error(
                Category::Phase,
                codes::CONNECTION_AS_CONSTANT,
                given.at,
                message,
                "FN-3",
            )
            .with_related(
                parameter.at,
                "this `const` parameter needs a fixed value (FN-1)",
            ),
        );
    }
}

/// GEN-7: a selected temporal candidate can make a formerly unsettled
/// argument or a loop condition a connection. Check the graph's
/// constant places after recording the instance, and those that read a
/// value they are now given a connection of (ERR-12, ERR-15). ERR-9: a read
/// that `told`, what fitting the body found, has a report of gets no other.
pub(super) fn instance_constants(
    program: &Program,
    body: &Body,
    told: &Diagnostics,
) -> Diagnostics {
    let mut reports = Diagnostics::new();
    walk_statement_nodes(&body.statements, &mut |node| match node {
        Node::Expression(value) => {
            check_const_arguments(program, &body.locals, &value.kind, None, &mut reports);
        }
        Node::Statement(Stmt::While {
            condition: Some(condition),
            ..
        }) => {
            if let Some(report) = while_connection(condition, condition.category) {
                reports.emit(report);
            }
        }
        _ => {}
    });
    let mut reads = Diagnostics::new();
    connection_reads(program, body, &mut reads);
    for report in reads.as_slice() {
        if !type_told(told, report.primary) && !type_told(&reports, report.primary) {
            reports.emit(report.clone());
        }
    }
    reports
}

/// What a graph writes in place of the read, for a report.
pub(super) const WHOLE_TO_A_NODE: &str = "a place does not read a connection: give it whole to a node, whose handler says what a \
     null or a failure does. Core's `not_null` and `ok_value` publish the values alone";

/// Reports each place in `body`, a graph's with its categories recorded,
/// that reads a connection of a `T?` or of a result as its T. One that has
/// a report where it stands gets no other (ERR-9).
///
/// Where the category of a value is known as it is typed, its place takes
/// or rejects it there ([`super::forms`]), and an operator drops the
/// candidate that it does not fit (GEN-5d). What a call gives can become a
/// connection only once the graph settles: in an instance, or where an
/// operator selects a temporal candidate (GEN-7). The place was then typed
/// as one that reads an ordinary value.
///
/// Four forms go through a nullable and stay: a child selected through it
/// (TIME-9), the children that a loop over a fixed list binds (CTRL-15), a
/// part of an error's context, which is no child and is read by a lifted
/// call of its own (ERR-4, FN-6), and a slice of an `atomic` that holds a
/// nullable row, whose lifted call reads the row it is given (GEN-21h).
pub(super) fn connection_reads(program: &Program, body: &Body, reports: &mut Diagnostics) {
    // The bases of children, by their address in the body: the walk visits
    // each parent before its parts.
    let mut selected: HashSet<*const Expr> = HashSet::new();
    walk_statement_nodes(&body.statements, &mut |node| match node {
        Node::Statement(Stmt::For { sequence, .. }) => through_nullable(sequence, &mut selected),
        Node::Statement(_) => {}
        Node::Expression(value) => {
            match &value.kind {
                ExprKind::Field { base, .. } if has_field_children(&base.ty) => {
                    through_nullable(base, &mut selected);
                }
                ExprKind::Index { base, .. } if has_entry_children(&base.ty) => {
                    through_nullable(base, &mut selected);
                }
                ExprKind::ListComprehension { sequence, .. } => {
                    through_nullable(sequence, &mut selected);
                }
                ExprKind::ErrorPart { base, .. } if matches!(base.ty, Type::ErrorContext) => {
                    through_nullable(base, &mut selected);
                }
                ExprKind::Call {
                    callee: Callee::Anonymous(function),
                    ..
                } => connection_reads(program, &function.body, reports),
                ExprKind::StaticCallable(callee) => {
                    if let Callee::Anonymous(function) = &**callee {
                        connection_reads(program, &function.body, reports);
                    }
                }
                _ => {}
            }
            if let Some(given) = read_connection(value)
                // TYPE-14: a `?` that marks omission publishes no null.
                && super::held::omission_removed(program, &given.ty) == &given.ty
                && !(matches!(value.kind, ExprKind::NullRead { .. }) && atomic_row(&given.ty))
                && !selected.contains(&std::ptr::from_ref(value))
                && !type_told(reports, value.at)
            {
                let report = error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    value.at,
                    format!(
                        "this is a connection of `{}`, and its place takes one of `{}`",
                        given.ty, value.ty
                    ),
                    if matches!(value.kind, ExprKind::Raised { .. }) {
                        "ERR-15"
                    } else {
                        "ERR-12"
                    },
                );
                reports.emit(report.with_note(WHOLE_TO_A_NODE));
            }
        }
    });
}

/// Keeps `base` as one that a child is selected through. A result has no
/// child (TYPE-13), so one below it is still a read.
fn through_nullable(base: &Expr, selected: &mut HashSet<*const Expr>) {
    if matches!(base.kind, ExprKind::NullRead { .. }) {
        selected.insert(std::ptr::from_ref(base));
    }
}

/// The connection that `value` reads as its T, as `lifting::record` marks
/// one in composition.
fn read_connection(value: &Expr) -> Option<&Expr> {
    match &value.kind {
        ExprKind::Raised {
            result: given,
            raise: Raise::Reader | Raise::CallNode,
        }
        | ExprKind::NullRead {
            value: given,
            raise: Raise::Reader,
            ..
        } => Some(given),
        _ => None,
    }
}

/// An `atomic` whose nullable row a lifted slice reads, or an `atomic<T>?` of a
/// generic graph, whose instance says what its `?` is (TYPE-9, TYPE-14).
fn atomic_row(ty: &Type) -> bool {
    match ty {
        Type::Nullable(inner) => matches!(**inner, Type::Atomic(_)),
        ty => matches!(ty, Type::Atomic(_)),
    }
}

/// A struct, whose fields are its children (TIME-9).
fn has_field_children(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Named {
            kind: NamedKind::Struct,
            ..
        }
    )
}

/// The types whose elements are children, and no part of one value.
fn has_entry_children(ty: &Type) -> bool {
    matches!(ty, Type::List { .. } | Type::Tuple(_) | Type::Dict { .. })
}

/// Whether a type is already reported as wrong at `at`.
fn type_told(reports: &Diagnostics, at: Location) -> bool {
    (reports.as_slice().iter())
        .any(|report| report.primary == at && report.category == Category::Type)
}

/// Whether the first report tells the second one already at a call.
type ToldAt = fn(&Diagnostic, &Diagnostic, Location) -> bool;

/// Adds to a report the instances that the call at an index makes (GEN-7p).
type NamesInstances<'n> = &'n dyn Fn(Diagnostic, usize) -> Diagnostic;

/// Reports each of `reports`, what an instance's graph is rejected for, at
/// each call in `from` that makes the instance. `message` labels the place
/// in the body. ERR-9: `told_at` says whether an existing report tells a
/// fault at a call already, as the walk of forwarded instances may have,
/// and it is not told there again.
pub(super) fn report_instance_checks(
    reports: &Diagnostics,
    from: &[Location],
    diagnostics: &mut Diagnostics,
    message: &str,
    (told_at, named): (ToldAt, NamesInstances<'_>),
) {
    for report in reports.as_slice() {
        if diagnostics.as_slice().contains(report)
            || crate::key_types::call_key_already_reported(report, diagnostics)
        {
            continue;
        }
        for (index, &root) in from.iter().enumerate() {
            let told = |existing: &Diagnostic| told_at(existing, report, root);
            if diagnostics.as_slice().iter().any(told) {
                continue;
            }
            let mut here = report.clone().with_related(report.primary, message);
            here.primary = root;
            // GEN-7p, condition 3: two instances that one call leads to can
            // have the same fault. It is told once, naming both routes.
            let repeats = |existing: &Diagnostic| {
                (&existing.code, existing.rule) == (&here.code, here.rule)
                    && (existing.primary, &existing.message) == (here.primary, &here.message)
                    && existing.related.starts_with(&here.related)
                    && existing.notes.starts_with(&here.notes)
            };
            let repeated = diagnostics.as_slice().iter().position(repeats);
            if let Some(index) = repeated {
                here = diagnostics.remove(index);
            }
            diagnostics.emit(named(here, index));
        }
    }
}

/// True when an expression gives a value where it stands. A block gives
/// the one it ends in (CTRL-10), and none when it ends in a `return` or
/// any other statement; an `if` gives one where a branch does.
fn gives_a_value(value: &Expr) -> bool {
    match value.kind.branch_values() {
        Some(values) => values.into_iter().any(gives_a_value),
        None => true,
    }
}

/// What `value` is (FN-3), its locals being `locals`: "There a temporal
/// parameter, and the result of a temporal or lifted call, is a
/// connection: the argument of a call, the operand of a symbol, a
/// condition, a bound local, or what is returned." So a connection is a
/// temporal parameter, a local given one, the result of a temporal
/// function or candidate, and what a call given one gives, which is
/// lifted (FN-6); a symbol is the call of its identity, `&&`, `||` and
/// `!` among them (the generics chapter's table), and a construction,
/// a result form, an element or a field of a connection is one too.
/// Any other is an ordinary value, known while the graph is built, but
/// for what an operation the graph requires gives (GEN-7): which
/// candidate that is is selected where the generic parameters are
/// known, and in composition it may be a temporal one (GEN-5), so with
/// no connection among its arguments what it gives is not settled here.
///
/// This is the one place the rule is written: the typing pass asks it
/// as it reads ([`Typer::category`]), and [`record`] writes its answer
/// on each expression for the stages after the analyser.
pub(crate) fn category(program: &Program, locals: &[Local], value: &Expr) -> ValueCategory {
    category_with_facts(program, locals, value, CategoryFacts::default())
}

fn skips_right(operator: BinaryOperator, left: &Expr, known: ImmediateValues<'_>) -> bool {
    matches!(
        (operator, known.condition(left)),
        (BinaryOperator::And, Some(false)) | (BinaryOperator::Or, Some(true))
    )
}

fn category_with_facts(
    program: &Program,
    locals: &[Local],
    value: &Expr,
    facts: CategoryFacts<'_>,
) -> ValueCategory {
    use ValueCategory::{Connection, Unsettled, Value};
    let CategoryFacts {
        functions,
        callback_captures,
        evaluated,
        reached,
        pack_connections,
    } = facts;
    let category = |value: &Expr| category_with_facts(program, locals, value, facts);
    // FN-19: a pack read that awaits its instance, or a local bound to one.
    let pack_read = |at: Location| match pack_connections {
        Some(connections) if connections.contains(&at) => Connection,
        _ => Unsettled,
    };
    let local_category = |id| {
        reached
            .and_then(|reached| reached.category(id))
            .unwrap_or_else(|| match locals.get(id) {
                Some(local) if local.category == Unsettled => pack_read(local.at),
                Some(local) => local.category,
                None => Value,
            })
    };
    // EXPR-6, EXPR-20: a configured link is a call. Its configuration
    // and right operand both count even when the left is known.
    if let Some(known) = evaluated
        && let ExprKind::Binary { operator, left, .. } = &value.kind
        && skips_right(*operator, left, known)
    {
        return category(left);
    }
    let join = join_categories;
    let all = |values: &mut dyn Iterator<Item = &Expr>| values.map(category).fold(Value, join);
    match &value.kind {
        // A default and a constant are read with no local in scope
        // (UNIT-7, UNIT-13).
        ExprKind::Local(local)
        | ExprKind::Narrowed(local)
        | ExprKind::DeferredPresent(local) => local_category(*local),
        // MAP-7, FN-1: a fixed map passes an ordinary const input through its pack.
        ExprKind::PackEntry { ordinary: true, .. } => Value,
        ExprKind::PackEntry { pack, .. } => local_category(*pack),
        // FMT-6, FMT-9: the cycle clock makes the selected value call
        // temporal even when the user supplied only scalar arguments.
        ExprKind::Call { text: Some(plan), .. } if plan.needs_cycle => Connection,
        ExprKind::DeferredPackRead => pack_read(value.at),
        ExprKind::DeferredPackCondition => Unsettled,
        // EXPR-16: a range has ordinary bounds. Its loop variable does
        // not become a connection even when a bound was reported.
        ExprKind::Range { .. } => Value,
        // EXPR-17: either the iterable or an entry can make the
        // composed list a connection.
        ExprKind::ListComprehension {
            composition: true,
            sequence,
            entry,
            ..
        } => join(category(sequence), category(entry)),
        ExprKind::ListComprehension {
            composition: false, ..
        } => Value,
        ExprKind::StaticCallable(callee) => match &**callee {
            Callee::Anonymous(function) => captured_category(function, local_category),
            _ => Value,
        },
        ExprKind::Call {
            callee, arguments, ..
        } => {
            let given = all(&mut arguments.iter().map(|argument| &argument.value));
            if matches!(
                callee,
                Callee::Unread | Callee::UnreadWithConnection | Callee::UnreadWithoutResult
            ) && let Some(category) = evaluated
                    .and_then(|known| known.call_categories)
                    .and_then(|categories| categories.get(&value.at))
            {
                return join(given, *category);
            }
            // FN-17: the binding of a value formal supplies the actual
            // callback's role and its captures for the FN-6 category below.
            let (callee, given) = if let Callee::Parameter {
                parameter,
                temporal: false,
                ..
            } = callee
            {
                let target = functions
                    .iter()
                    .find(|(slot, _)| slot == parameter)
                    .map_or(callee, |(_, target)| target);
                // The trial category belongs to the receiving slot, even if
                // the target names a different slot in the forwarding call.
                let captured = match callback_captures.get(*parameter) {
                    Some(&category) => category,
                    None if matches!(target, Callee::Parameter { .. }) => Unsettled,
                    None => Value,
                };
                (target, join(given, captured))
            } else {
                (callee, given)
            };
            match callee {
                Callee::Function {
                    module,
                    declaration,
                    ..
                } if matches!(
                    program.modules[*module].declarations[*declaration].kind,
                    DeclarationKind::Function(Role::Temporal) | DeclarationKind::Mesh | DeclarationKind::Dispatch
                        | DeclarationKind::NativeFunction(Role::Temporal)
                        | DeclarationKind::Interface(_)
                ) =>
                {
                    Connection
                }
                Callee::Candidate {
                    module,
                    declaration,
                    ..
                } if matches!(
                    program.modules[*module].declarations[*declaration]
                        .kind
                        .candidate(),
                    Some((Role::Temporal, _))
                ) =>
                {
                    Connection
                }
                Callee::Anonymous(function) if !function.template.value => Connection,
                Callee::Anonymous(function) => {
                    join(given, captured_category(function, local_category))
                }
                Callee::Parameter { temporal: true, .. } | Callee::UnreadWithConnection => {
                    Connection
                }
                // A direct anonymous call given a pack is not read either (FN-7).
                Callee::DeferredPackCall | Callee::Unread => join(given, pack_read(value.at)),
                // An operation awaiting selection may choose a temporal candidate.
                Callee::Required { .. }
                | Callee::DeferredOperator(_)
                | Callee::UnreadWithoutResult => join(given, Unsettled),
                _ => given,
            }
        }
        ExprKind::Construct { arguments, .. } | ExprKind::Delta { arguments } => {
            all(&mut arguments.iter().map(|argument| &argument.value))
        }
        ExprKind::Unary { operand, .. } => category(operand),
        ExprKind::DeferredNegation {
            configuration,
            operand,
            ..
        } => {
            let given = all(&mut configuration
                .iter()
                .filter_map(|entry| entry.value.as_ref()));
            join(join(given, category(operand)), Unsettled)
        }
        ExprKind::Binary { left, right, .. } => join(category(left), category(right)),
        ExprKind::DeferredBinary {
            left,
            configuration,
            right,
            ..
        } => {
            let given = all(&mut configuration
                .iter()
                .filter_map(|entry| entry.value.as_ref()));
            join(
                join(join(category(left), given), category(right)),
                Unsettled,
            )
        }
        ExprKind::Widen(inner) | ExprKind::NullableValue(inner) => category(inner),
        // OPS-6: the list converted is what it is given, lifted
        // over a connection as a conversion is (FN-6).
        ExprKind::ParentList(inner) => category(inner),
        ExprKind::Field { base, .. } | ExprKind::DeferredMember { base, .. } => category(base),
        // An enum constructed from a connection is lifted (FN-6).
        ExprKind::EnumFrom { value, .. } | ExprKind::DeferredEnumFrom(value) => category(value),
        // A result form over a connection is lifted, as a value
        // function's call is (FN-6, ERR-3): what it gives is what it
        // is given.
        ExprKind::Tagged { payload, .. } => category(payload),
        ExprKind::CastPresence { .. } => Value,
        // EXPR-34.8: the graph can ask the struct without reading a tick.
        ExprKind::StructTest { value, .. } if super::held::plain_struct(&value.ty) => Value,
        ExprKind::TagTest { value, .. }
        | ExprKind::StructCast { value, .. }
        | ExprKind::StructTest { value, .. } => category(value),
        ExprKind::Payload { result, .. } => category(result),
        ExprKind::ErrorPart { base, .. } => category(base),
        // ERR-15, ERR-12: a result's form and a `T?` read are what the
        // value they take is: a connection of the form where it is one.
        ExprKind::Raised { result: inner, .. }
        | ExprKind::OrNull { result: inner, .. }
        | ExprKind::NullRead { value: inner, .. }
        | ExprKind::ProvedStruct(inner)
        | ExprKind::PresentChild(inner) => category(inner),
        // ERR-7: a capture is a temporal boundary, and what is read
        // of it a connection.
        ExprKind::Capture { .. }
        | ExprKind::Captured { .. }
        // SVC-10: an adaptor reads the collected keys and requests.
        | ExprKind::ServiceMember { .. }
        // SVC-16: what a channel call receives.
        | ExprKind::Receive { .. } => Connection,
        ExprKind::Error { message, code } => code
            .iter()
            .fold(category(message), |given, code| join(given, category(code))),
        ExprKind::Index { base, index } => join(category(base), category(index)),
        ExprKind::Tuple(entries) | ExprKind::Sequence(entries) => all(&mut entries.iter()),
        ExprKind::Pairs(entries) => all(&mut entries.iter().flat_map(|(key, value)| [key, value])),
        ExprKind::Block {
            statements,
            value: Some(value), .. } => {
            // EXPR-17: an expanded field comprehension holds the iterable
            // once. Its connection counts even if every entry is a name.
            if let [Stmt::Declare { local, value: Some(receiver) }] = statements.as_slice()
                && matches!(value.kind, ExprKind::Sequence(_))
                && locals.get(*local).is_some_and(|local| local.name.starts_with(crate::hir::FIELD_LOOP_LOCAL_PREFIX))
            {
                join(category(receiver), category(value))
            } else {
                category(value)
            }
        }
        // CTRL-13: "It is a connection when its condition is one or
        // either branch's value is". CTRL-10: "A branch that returns
        // from the function gives the `if` no value and takes no
        // part in its type (CTRL-5)", and so none in what it is. An
        // `if` no branch of which gives a value has none itself.
        ExprKind::If {
            condition,
            then,
            otherwise,
            ..
        } => {
            if let Some(known) = evaluated
                && let Some(selected) = known.condition(condition)
            {
                return if selected {
                    category(then)
                } else {
                    otherwise.as_deref().map_or(Value, category)
                };
            }
            let mut branches = value
                .kind
                .branch_values()
                .into_iter()
                .flatten()
                .filter(|branch| gives_a_value(branch))
                .map(category);
            match branches.next() {
                Some(first) => join(category(condition), branches.fold(first, join)),
                None => Value,
            }
        }
        _ => Value,
    }
}

/// True where `callee`, given a connection in composition, is lifted
/// (FN-6): "A selected value helper, a `const fn` or a value candidate
/// of an operator", a native one among them, that marks no parameter
/// `var` (FN-15: "A function or a candidate that declares one is not
/// lifted"). An operation the declaration requires is not known here
/// (GEN-7), and a temporal function or candidate is the node or the
/// graph itself.
fn lifts(program: &Program, callee: &Callee) -> bool {
    if let Callee::Anonymous(function) = callee {
        return function.template.value;
    }
    let Some((module, declaration)) = callee.declaration() else {
        return false;
    };
    let declared = &program.modules[module];
    let places = match declared.details.get(declaration) {
        Some(Detail::Callable(signature)) => {
            signature.parameters.iter().any(|parameter| parameter.var)
        }
        _ => false,
    };
    declared.declarations[declaration].kind.role() == Some(Role::Value) && !places
}

/// Records on every expression of `body` what it is ([`Expr::category`])
/// and on every call whether it is lifted (the `lifted` of
/// [`ExprKind::Call`]), as [`category`] says with the body's locals.
/// `composition` is true for a graph's body, where FN-6 lifts: "A
/// selected value helper ... with temporal arguments in composition is
/// lifted". A node's hooks, a value function and a test lift nothing
/// (a test's eval wires its target itself, TST-8).
///
/// A local that is not settled waits for its first value (EXPR-3), or
/// for the sequence of the `for` that binds it (CTRL-15). In an
/// instance ([`Program::make_instance`]), each operation the declaration
/// requires is the call of the candidate that answers it, a temporal
/// one or a value one, so what it gives is known. A value may read a
/// local declared inside it, `let s = { let t = add_(k, k); t }`, which
/// a walk meets after the declaration it is in, so the walk is made
/// again until it settles no more: each walk but the last settles one
/// category or fills a hole in an inferred type. In a graph this
/// includes a no-else `if` whose type depends on the categories (CTRL-13).
pub(crate) fn record(program: &Program, body: &mut Body, composition: bool) {
    record_with(program, body, composition, None, None);
}

/// FN-14, ERR-7: placement can visit a closure before the enclosing
/// graph knows whether a captured local is a connection. Revisit only
/// bodies whose ordinary lexical captures have just settled.
fn settle_captures(program: &Program, locals: &[Local], value: &mut Expr) {
    // Inspect shared references before making a private copy for placement.
    let Some(Callee::Anonymous(function)) = crate::instance_set::called_or_referenced(value) else {
        return;
    };
    if function.given || function.template.value || function.captures.is_empty() {
        return;
    }
    let start = function.template.parameters.len();
    let mut settled = Vec::new();
    for (offset, &outer) in function.captures.iter().enumerate() {
        let slot = start + offset;
        if function.body.locals[slot].category == ValueCategory::Unsettled
            && function.capture_pack_key(offset).is_none()
            && locals[outer].category != ValueCategory::Unsettled
        {
            settled.push((slot, locals[outer].category));
        }
    }
    if settled.is_empty() {
        return;
    }
    let target = match &mut value.kind {
        ExprKind::Call { callee, .. } => callee,
        ExprKind::StaticCallable(target) => std::sync::Arc::make_mut(target),
        _ => unreachable!(),
    };
    let Callee::Anonymous(function) = target else {
        unreachable!()
    };
    for (slot, category) in settled {
        function.body.locals[slot].category = category;
    }
    record(program, &mut function.body, true);
}

/// True for a construction with fields, or tails of them, still to read
/// again (GEN-2b, GEN-2e).
fn pending_fields(kind: &ExprKind) -> bool {
    matches!(kind, ExprKind::Construct { pending, .. } if pending.rereads())
}

/// GEN-8, EXPR-9: an unread entry of a list, a set or a dictionary, kept for
/// the type that its siblings settle as, offers no type of its own. The settled
/// type must read it once.
pub(super) fn waiting_entry(entry: &Expr) -> bool {
    matches!(entry.kind, ExprKind::Unread) && entry.ty == Type::Unknown
}

/// GEN-7, EXPR-9: whether the source of `entry` is kept for the instance to read
/// again (`Typer::retain_entry`).
fn kept_entry(typer: &Typer<'_>, entry: &Expr) -> bool {
    (typer.sources.entries.as_ref())
        .is_some_and(|kept| kept.contains_key(&(typer.env.read_root().owner, entry.at)))
}

/// EXPR-9: whether a key or value of a dictionary differs from its settled
/// column type, or an entry of a settled list or set still waits for it.
fn pending_entries(typer: &Typer<'_>, collection: &Expr) -> bool {
    if let ExprKind::Sequence(entries) = &collection.kind {
        let waits = |entry: &Expr| waiting_entry(entry) && kept_entry(typer, entry);
        return whole(&collection.ty) && entries.iter().any(waits);
    }
    let (ExprKind::Pairs(entries), Type::Dict { key, value }) = (&collection.kind, &collection.ty)
    else {
        return false;
    };
    if !whole(&collection.ty) {
        return false;
    }
    let key = key.without_key_parts();
    let needs =
        |entry: &Expr, place: &Type| waiting_entry(entry) || whole(&entry.ty) && entry.ty != *place;
    entries
        .iter()
        .any(|(k, v)| needs(k, &key) || needs(v, value))
}

/// CTRL-10, CTRL-13: whether `value` is an `if`, in a block or not, that takes
/// its type from two branches of which one has no whole type yet.
pub(super) fn branch_is_open(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Block {
            value: Some(tail),
            returns: false,
            ..
        } => branch_is_open(tail),
        ExprKind::If {
            then,
            otherwise: Some(otherwise),
            inference: IfInference::Both,
            ..
        } => [then, otherwise]
            .into_iter()
            .any(|branch| !whole(&branch.ty) || branch_is_open(branch)),
        _ => false,
    }
}

/// CTRL-10, CTRL-13 (#2152): an `if` that had a type while a branch still
/// waited, `if c { [1.5] } else { [chosen] }`, took it from the other branch.
/// Each such `if`, at a location in `open`, has its branches held to one type
/// now that both have settled. A call that read it again in its place has
/// judged it there.
fn judge_late_branches(typer: &mut Typer<'_>, statements: &mut [Stmt], open: &HashSet<Location>) {
    let from = typer.results.diagnostics.len();
    walk_statements_mut(statements, &mut |value| {
        if !open.contains(&value.at) {
            return;
        }
        let ExprKind::If {
            then,
            otherwise: Some(otherwise),
            inference: IfInference::Both,
            ..
        } = &mut value.kind
        else {
            return;
        };
        let told = |report: &Diagnostic| report.primary == otherwise.at;
        if !whole(&then.ty)
            || !whole(&otherwise.ty)
            || typer.results.diagnostics.as_slice()[from..]
                .iter()
                .any(told)
        {
            return;
        }
        let (mut first, mut second) = (then.clone(), otherwise.clone());
        // Keep the branches as they are where the type that the `if` already
        // gave its users would change.
        if typer.one_type(&mut first, &mut second) == value.ty {
            (*then, *otherwise) = (first, second);
        }
    });
}

/// Settle a concrete graph with source branch and field inference available.
pub(super) fn record_with(
    program: &Program,
    body: &mut Body,
    composition: bool,
    mut typer: Option<&mut Typer<'_>>,
    place_required: Option<&dyn Fn(&mut Expr)>,
) {
    use ValueCategory::Unsettled;
    let Body { locals, statements } = body;
    let mut first = first_values(locals, statements);
    let mut capture_types = HashMap::new();
    let mut open_branches = HashSet::new();
    let mut settling = true;
    while settling {
        settling = false;
        walk_statement_nodes_mut(statements, &mut |node| {
            if composition
                && typer.is_some()
                && let NodeMut::Expression(value) = &node
                && matches!(value.kind, ExprKind::If { .. })
                && whole(&value.ty)
                && branch_is_open(value)
            {
                open_branches.insert(value.at);
            }
            let (local, value, at, declares) = match node {
                NodeMut::Statement(Stmt::Declare {
                    local,
                    value: Some(value),
                }) => (*local, value, locals[*local].at, true),
                NodeMut::Statement(Stmt::Assign {
                    local, value, at, ..
                }) => (*local, value, *at, false),
                NodeMut::Statement(Stmt::For {
                    names, sequence, ..
                }) if composition => {
                    settling |= settle_loop_bindings(program, locals, sequence, names);
                    return;
                }
                NodeMut::Expression(Expr {
                    kind:
                        ExprKind::ListComprehension {
                            composition: true,
                            names,
                            sequence,
                            entry,
                            ordinary_size,
                            collection_size,
                        },
                    ty,
                    ..
                }) => {
                    settling |= settle_loop_bindings(program, locals, sequence, names);
                    match ty {
                        Type::Unknown | Type::Hole => {
                            let over = category(program, locals, sequence);
                            let result = join_categories(over, category(program, locals, entry));
                            if result == Unsettled {
                                return;
                            }
                            let size = if result == ValueCategory::Connection {
                                let source = received_type(&sequence.ty, iterates);
                                match composed_extent(source, over, collection_size.as_deref()) {
                                    Some(extent) => Some(extent.clone()),
                                    // EXPR-17: a count known only when the
                                    // graph is built gives `list<T>`.
                                    None if counted_when_built(sequence, over) => None,
                                    None => return,
                                }
                            } else {
                                ordinary_size.clone()
                            };
                            *ty = Type::List {
                                element: Box::new(entry.ty.clone()),
                                size,
                            };
                            settling = true;
                        }
                        Type::List { element, .. } if !whole(element) => {
                            settling |= fill_type(element, entry.ty.clone());
                        }
                        _ => {}
                    }
                    return;
                }
                NodeMut::Expression(value)
                    if composition
                        && matches!(
                            value.kind,
                            ExprKind::DeferredBinary { .. } | ExprKind::DeferredNegation { .. }
                        ) =>
                {
                    if let Some(typer) = typer.as_deref_mut() {
                        // The normal call checks read the concrete local
                        // scope, including iteration bindings settled here.
                        let selected = typer
                            .with_graph_locals(locals, |typer| typer.settle_symbol(&value.kind));
                        if let Some((kind, ty)) = selected {
                            value.kind = kind;
                            value.ty = ty;
                            settling = true;
                        }
                    }
                    return;
                }
                NodeMut::Expression(Expr { kind, ty, .. })
                    if composition && matches!(kind, ExprKind::DeferredEnumFrom(_)) =>
                {
                    if let ExprKind::DeferredEnumFrom(value) = kind
                        && let Some(typer) = typer.as_deref_mut()
                    {
                        let constructor = typer
                            .with_graph_locals(locals, |typer| typer.settle_enum_from(ty, value));
                        if let Some(constructor) = constructor {
                            *kind = constructor;
                            settling = true;
                        }
                    }
                    return;
                }
                NodeMut::Expression(value)
                    if composition
                        && (pending_function_inference(&value.kind)
                            // TYPE-5, CTRL-10: so for the fields, and the tails of
                            // fields, kept with a construction.
                            || pending_fields(&value.kind)
                            // EXPR-9: and for the entries kept with a collection.
                            || typer.as_deref().is_some_and(|typer| {
                                typer.sources.entries.is_some() && pending_entries(typer, value)
                            })) =>
                {
                    if let Some(typer) = typer.as_deref_mut() {
                        // Inference and admission use the concrete locals
                        // of the graph, as ordinary call checking does.
                        // GEN-10b: replay can be the first reading with
                        // concrete pack entries and a witness search.
                        match typer.with_witness_limit(value.at, |typer| {
                            typer.with_graph_locals(locals, |typer| {
                                typer.settle_function_call(value)
                            })
                        }) {
                            Some(changed) => settling |= changed,
                            None => {
                                value.kind = ExprKind::Unread;
                                value.ty = Type::Unknown;
                            }
                        }
                    }
                    return;
                }
                NodeMut::Expression(value)
                    if composition
                        && matches!(
                            value.kind,
                            ExprKind::Call {
                                callee: Callee::DeferredOperator(_),
                                ..
                            }
                        ) =>
                {
                    if let Some(typer) = typer.as_deref_mut() {
                        let selected = typer
                            .with_witness_limit(value.at, |typer| {
                                typer
                                    .with_graph_locals(locals, |typer| typer.settle_operator(value))
                            })
                            .unwrap_or(Some((ExprKind::Unread, Type::Unknown)));
                        if let Some((kind, ty)) = selected {
                            value.kind = kind;
                            value.ty = ty;
                            // GEN-16: a requirement found on replay uses
                            // the evidence supplied to the enclosing instance.
                            if let Some(place) = place_required
                                && matches!(
                                    value.kind,
                                    ExprKind::Call {
                                        callee: Callee::Required { .. },
                                        ..
                                    }
                                )
                            {
                                place(value);
                            }
                            settling = true;
                        }
                    }
                    return;
                }
                NodeMut::Expression(value) if composition && !whole(&value.ty) => {
                    if let ExprKind::DeferredPresent(local) = value.kind {
                        let binding = &locals[local];
                        if binding.category != Unsettled && whole(&binding.ty) {
                            // ERR-12, TYPE-9: a late connection keeps the same
                            // proof and atomic boundary as a known one.
                            if let Some(read) = non_null_read(&binding.ty) {
                                value.ty = read.into_owned();
                                value.kind = ExprKind::Narrowed(local);
                            } else {
                                value.ty = binding.ty.clone();
                                value.kind = ExprKind::Local(local);
                            }
                            settling = true;
                        }
                        return;
                    }
                    let brackets = matches!(value.kind, ExprKind::Index { .. });
                    if (brackets
                        || matches!(
                            value.kind,
                            ExprKind::DeferredMember {
                                instance_name: None,
                                ..
                            }
                        ))
                        && let Some(typer) = typer.as_deref_mut()
                    {
                        let read =
                            typer.with_graph_locals(locals, |typer| typer.settle_projection(value));
                        let settled = read.is_some();
                        if let Some((kind, ty)) = read {
                            value.kind = kind;
                            value.ty = ty;
                            settling = true;
                        }
                        // The language's own brackets settle by type below.
                        if settled || !brackets {
                            return;
                        }
                    }
                    if let Some(ty) =
                        settled_type(program, locals, &capture_types, value, typer.as_deref_mut())
                    {
                        settling |= settle_type(value, ty);
                    }
                    return;
                }
                _ => return,
            };
            if first.get(local).copied().flatten() == Some(at)
                && locals[local].category == Unsettled
            {
                let given = category(program, locals, value);
                if given != Unsettled {
                    locals[local].category = given;
                    settling = true;
                }
            }
            if composition && declares && !whole(&locals[local].ty) {
                settling |= fill_type(&mut locals[local].ty, value.ty.clone());
            }
            // ERR-7: the boundary stays separate from its output. Keep
            // the output only for the definite capture bindings source recognizes.
            if composition
                && declares
                && let Some(call) = captured_binding(locals[local].kind, value)
                && let CapturedOutput::Of(ty) = captured_output(program, locals, call)
                && whole(&ty)
                && capture_types.get(&local) != Some(&ty)
            {
                capture_types.insert(local, ty);
                settling = true;
            }
        });
        // A contextual symbol option can introduce locals in its block
        // when its candidate is selected. Include them in the next pass.
        if first.len() != locals.len() {
            first = first_values(locals, statements);
        }
    }
    if let Some(typer) = typer
        && !open_branches.is_empty()
    {
        judge_late_branches(typer, statements, &open_branches);
    }
    walk_statements_mut(statements, &mut |value| {
        if composition {
            settle_captures(program, locals, value);
        }
        recorded(program, locals, composition, value);
    });
}

/// The binding of a graph loop takes its concrete type and category from
/// the range or collection, for statements and comprehensions alike.
fn settle_loop_bindings(
    program: &Program,
    locals: &mut [Local],
    sequence: &Expr,
    names: &[LocalId],
) -> bool {
    use ValueCategory::{Connection, Unsettled};
    let mut changed = false;
    let ty = received_type(&sequence.ty, iterates);
    if let Some(types) = iteration_types(ty, names.len()) {
        for (&local, given) in names.iter().zip(types) {
            if !whole(&locals[local].ty) {
                changed |= fill_type(&mut locals[local].ty, given.without_key_parts());
            }
        }
    }
    if names
        .iter()
        .all(|&local| locals[local].category != Unsettled)
    {
        return changed;
    }
    let over = category(program, locals, sequence);
    // A connection still needs its collection kind to say what it binds.
    if over == Unsettled || over == Connection && open(ty) {
        return changed;
    }
    let categories = bound_by_loop(over, ty, names.len());
    for (&local, given) in names.iter().zip(categories) {
        if locals[local].category == Unsettled && given != Unsettled {
            locals[local].category = given;
            changed = true;
        }
    }
    changed
}

/// EXPR-3: the initializer takes precedence, or the first assignment
/// of a `var` with no initializer. A write inside an assignment's
/// right-hand side completes before the enclosing write.
fn first_values(locals: &[Local], statements: &[Stmt]) -> Vec<Option<Location>> {
    let mut first: Vec<Option<Location>> = vec![None; locals.len()];
    walk_statement_nodes(statements, &mut |node| match node {
        Node::Statement(Stmt::Declare {
            local,
            value: Some(_),
        }) => {
            first[*local] = Some(locals[*local].at);
        }
        Node::Statement(Stmt::Assign { local, at, .. })
            if first[*local].is_none_or(|before| at.span.end < before.span.end) =>
        {
            first[*local] = Some(*at);
        }
        _ => {}
    });
    first
}

/// EXPR-3 and EXPR-9: each pass fills holes in a type, preserving all
/// previously known positions, including members typed by an annotation.
pub(super) fn fill_type(current: &mut Type, inferred: Type) -> bool {
    match (current, inferred) {
        (current @ (Type::Unknown | Type::Hole), inferred) if inferred != Type::Unknown => {
            *current = inferred;
            true
        }
        (Type::Nullable(current), Type::Nullable(inferred))
        | (Type::Set(current), Type::Set(inferred))
        | (Type::Atomic(current), Type::Atomic(inferred))
        | (Type::Delta(current), Type::Delta(inferred)) => fill_type(current, *inferred),
        // TYPE-11, GEN-2, FN-17: a temporal callback can supply part of
        // the window's element type. Keep the bounds from the template.
        (
            Type::RollingWindow { value, .. },
            Type::RollingWindow {
                value: inferred, ..
            },
        ) => fill_type(value, *inferred),
        // TYPE-9: a payload that settles to a whole publication can
        // lose its provisional atomic wrapper.
        (current @ Type::Atomic(_), inferred) => {
            let Type::Atomic(payload) = current else {
                unreachable!();
            };
            if !fill_type(payload, inferred) {
                return false;
            }
            *current = Type::atomic((**payload).clone());
            true
        }
        (
            Type::Result { value, error },
            Type::Result {
                value: inferred_value,
                error: inferred_error,
            },
        ) => {
            let value_changed = fill_type(value, *inferred_value);
            let error_changed = fill_type(error, *inferred_error);
            value_changed || error_changed
        }
        (
            Type::Dict { key, value },
            Type::Dict {
                key: inferred_key,
                value: inferred_value,
            },
        ) => {
            let key_changed = fill_type(key, *inferred_key);
            let value_changed = fill_type(value, *inferred_value);
            key_changed || value_changed
        }
        (
            Type::List {
                element: current,
                size,
            },
            Type::List {
                element: inferred,
                size: inferred_size,
            },
        ) => {
            // EXPR-9, GEN-7: a provisional list can learn its length
            // together with its element type when an entry settles as
            // a connection. Keep a size already fixed by the place.
            if size.is_none() && inferred_size.is_some() && !whole(current) {
                *size = inferred_size;
                fill_type(current, *inferred);
                true
            } else {
                *size == inferred_size && fill_type(current, *inferred)
            }
        }
        (Type::Tuple(current), Type::Tuple(inferred)) if current.len() == inferred.len() => {
            let mut changed = false;
            for (current, inferred) in current.iter_mut().zip(inferred) {
                changed |= fill_type(current, inferred);
            }
            changed
        }
        // GEN-10d, GEN-2b: a struct whose type pack was read in part takes
        // the width that decides the pack too.
        (
            current @ Type::Named { .. },
            Type::Named {
                widths,
                name,
                module,
                declaration,
                arguments,
                kind,
            },
        ) if matches!(&*current, Type::Named { module: known, declaration: own, arguments: given, widths: previous, .. }
                if (*known, *own) == (module, declaration) && (given.len() != arguments.len() || previous != &widths))
            && !whole(current) =>
        {
            let inferred = Type::Named {
                widths,
                name,
                module,
                declaration,
                arguments,
                kind,
            };
            let decided = whole(&inferred);
            if decided {
                *current = inferred;
            }
            decided
        }
        (
            Type::Named {
                module,
                declaration,
                arguments,
                widths,
                ..
            },
            Type::Named {
                module: new_module,
                declaration: new_declaration,
                arguments: inferred,
                widths: new_widths,
                ..
            },
        ) if (*module, *declaration) == (new_module, new_declaration)
            && *widths == new_widths
            && arguments.len() == inferred.len() =>
        {
            let mut changed = false;
            for (current, inferred) in arguments.iter_mut().zip(inferred) {
                if let (Argument::Type(current), Argument::Type(inferred)) = (current, inferred) {
                    changed |= fill_type(current, inferred);
                }
            }
            changed
        }
        _ => false,
    }
}

/// Gives `value` the type its settled parts have. One read where only a
/// part of its place was known (GEN-2), as beside a tuple whose `list<_>`
/// had yet to settle, can be of another type: it then has its own, which
/// the settled place judges (EXPR-5).
pub(super) fn settle_type(value: &mut Expr, inferred: Type) -> bool {
    if whole(&value.ty) {
        return false;
    }
    let own = whole(&inferred).then(|| inferred.clone());
    let changed = fill_type(&mut value.ty, inferred);
    if let Some(own) = own
        && !whole(&value.ty)
    {
        value.ty = own;
        return true;
    }
    changed
}

/// Visits `value` and the parts whose types it can still wait for (GEN-7).
/// ERR-7: a whole capture is a value of no type, and so is the `let` that
/// binds one. Neither ever settles, so once `.value` or `.error` has its type
/// the capture that it is read of is passed over.
pub(super) fn walk_settling(value: &Expr, visit: &mut dyn FnMut(&Expr)) {
    let _: Result<(), ()> = value.walk_nodes_at(1, &mut |node, _| {
        let Node::Expression(part) = node else {
            return Ok(true);
        };
        visit(part);
        Ok(!(matches!(part.kind, ExprKind::Captured { .. }) && whole(&part.ty)))
    });
}

/// True when a contextual operand's children have more type information
/// than its stored type. Settlement visits the outer call before these
/// children, so its replay must wait for the next type update.
pub(super) fn contextual_type_is_pending(typer: &Typer<'_>, value: &Expr) -> bool {
    if whole(&value.ty) {
        return false;
    }
    let Some(inferred) = contextual_type(value, Some(typer)) else {
        return false;
    };
    whole(&inferred) || fill_type(&mut value.ty.clone(), inferred)
}

fn contextual_type(value: &Expr, typer: Option<&Typer<'_>>) -> Option<Type> {
    let inferred = match &value.kind {
        ExprKind::Block {
            value: Some(tail), ..
        } => tail.ty.clone(),
        // Tuple entries each have their own position and type (EXPR-9).
        ExprKind::Tuple(entries) => {
            Type::Tuple(entries.iter().map(|entry| entry.ty.clone()).collect())
        }
        ExprKind::Sequence(entries) => match &value.ty {
            Type::List { element, size } => Type::List {
                element: Box::new(contextual_part(&mut entries.iter(), element, typer)?),
                size: size.clone(),
            },
            Type::Set(element) => Type::Set(Box::new(contextual_part(
                &mut entries.iter(),
                element,
                typer,
            )?)),
            _ => return None,
        },
        // EXPR-9: the keys and the values of a dictionary settle apart.
        ExprKind::Pairs(entries) => {
            let Type::Dict { key, value } = &value.ty else {
                return None;
            };
            let keys = contextual_part(&mut entries.iter().map(|(key, _)| key), key, typer);
            let values = contextual_part(&mut entries.iter().map(|(_, value)| value), value, typer);
            if keys.is_none() && values.is_none() {
                return None;
            }
            Type::Dict {
                key: Box::new(keys.unwrap_or(Type::Unknown)),
                value: Box::new(values.unwrap_or(Type::Unknown)),
            }
        }
        _ => return None,
    };
    Some(inferred)
}

/// EXPR-9: the type the `entries` of a collection give a part of it, which
/// is `known` so far. A `null`, an unread `.member` and a retained
/// entry waiting for its result type take it instead (GEN-8).
fn contextual_part(
    entries: &mut dyn Iterator<Item = &Expr>,
    known: &Type,
    typer: Option<&Typer<'_>>,
) -> Option<Type> {
    let typed: Vec<&Type> = entries
        .filter(|entry| {
            let tail = block_tail(entry);
            !matches!(tail.kind, ExprKind::Literal(Value::Null))
                && !typer.is_some_and(|typer| {
                    contextual_member(typer, tail).is_some()
                        || waiting_entry(entry) && kept_entry(typer, entry)
                })
        })
        .map(|entry| &entry.ty)
        .collect();
    settled_element(&typed, matches!(known, Type::Nullable(_)))
}

/// Gives each `null` and unread `.member` among `entries` the `element` type
/// the others settled (EXPR-9, TYPE-7, TYPE-14).
fn resolve_entries(
    entries: &mut dyn Iterator<Item = &mut Expr>,
    element: &Type,
    mut typer: Option<&mut Typer<'_>>,
) {
    for entry in entries {
        let tail = block_tail(entry);
        if matches!(tail.kind, ExprKind::Literal(Value::Null))
            && matches!(element, Type::Nullable(_))
        {
            // EXPR-9 and TYPE-14: a null takes the list's
            // inferred nullable element type through its blocks.
            resolve_contextual_tail(entry, (ExprKind::Literal(Value::Null), element.clone()));
        } else if let Some(typer) = typer.as_deref_mut()
            && let Some(node) = contextual_member(typer, tail)
        {
            resolve_contextual_tail(entry, typer.implied_member(node.view(), Some(element)));
        }
    }
}

/// EXPR-9: join a collection's informative entries only when all
/// are settled. A later entry can still cause numeric widening.
pub(super) fn settled_element(typed: &[&Type], nullable: bool) -> Option<Type> {
    if !typed.iter().all(|ty| whole(ty)) {
        return None;
    }
    sequence_element(typed, nullable)
}

/// CTRL-10: nested blocks take their value and type from their tail.
pub(super) fn block_tail(mut entry: &Expr) -> &Expr {
    while let ExprKind::Block {
        value: Some(tail), ..
    } = &entry.kind
    {
        entry = tail;
    }
    entry
}

/// TYPE-7: an unread `.member` takes its type from the list. Other
/// unread expressions may still need to settle before the list has a type.
fn contextual_member(typer: &Typer<'_>, tail: &Expr) -> Option<SourceUse> {
    if !matches!(tail.kind, ExprKind::Unread) || whole(&tail.ty) {
        return None;
    }
    let node = contextual_tail_use(typer, tail)?;
    (node.direct() && node.implied()).then_some(node)
}

/// The contextual expression retained at a tail's location (TYPE-5,
/// TYPE-7, TYPE-14, EXPR-9).
pub(super) fn contextual_tail_use(typer: &Typer<'_>, tail: &Expr) -> Option<SourceUse> {
    typer
        .retained_operand(super::Read::Tail, tail.at)
        .map(super::Written::retain)
}

/// Replace only the contextual tail, keeping any statements already
/// checked in the block's own scope.
pub(super) fn resolve_contextual_tail(entry: &mut Expr, resolved: (ExprKind, Type)) {
    if let ExprKind::Block {
        value: Some(tail), ..
    } = &mut entry.kind
    {
        resolve_contextual_tail(tail, resolved);
        entry.ty = tail.ty.clone();
    } else {
        (entry.kind, entry.ty) = resolved;
    }
}

/// EXPR-33, FN-12: a member, a key, and a value beside a key that is a
/// connection, is what lifting passes: of an `atomic<V>` its V. `inferred` is
/// the type that the entries of `literal`, now settled, give it. While a key
/// is unsettled, a value type that turns on it stays open (GEN-7).
fn pass_entries(program: &Program, locals: &[Local], literal: &Expr, inferred: &mut Type) {
    match (inferred, &literal.kind) {
        (Type::Set(element), _) => **element = held_type(program, element),
        (Type::Dict { key, value }, ExprKind::Pairs(entries)) => {
            **key = held_type(program, key);
            let keys = (entries.iter()).map(|(key, _)| category(program, locals, key));
            let turns = |(_, held): &(Expr, Expr)| held_type(program, &held.ty) != held.ty;
            match keys.fold(ValueCategory::Value, join_categories) {
                ValueCategory::Connection => **value = held_type(program, value),
                ValueCategory::Unsettled if entries.iter().any(turns) => **value = Type::Unknown,
                _ => {}
            }
        }
        _ => {}
    }
}

/// CTRL-13: decide a no-else expression's type once its categories
/// settle. A block tail or a read of an inferred local also takes its
/// type from the value once that type is known.
fn settled_type(
    program: &Program,
    locals: &[Local],
    capture_types: &HashMap<LocalId, Type>,
    value: &mut Expr,
    typer: Option<&mut Typer<'_>>,
) -> Option<Type> {
    let ty = match &mut value.kind {
        ExprKind::If {
            then,
            otherwise: Some(otherwise),
            inference: IfInference::Both,
            ..
        } if whole(&then.ty) && whole(&otherwise.ty) => typer?.one_type(then, otherwise),
        ExprKind::If {
            then,
            inference: IfInference::Then,
            ..
        } => then.ty.clone(),
        ExprKind::If {
            otherwise: Some(otherwise),
            inference: IfInference::Otherwise,
            ..
        } => otherwise.ty.clone(),
        ExprKind::If {
            condition,
            then,
            otherwise: None,
            ..
        } if gives_a_value(then) => no_else_type(
            then.ty.clone(),
            category(program, locals, condition),
            category(program, locals, then),
        ),
        ExprKind::Sequence(_) | ExprKind::Pairs(_) => {
            let mut typer = typer;
            let mut inferred = contextual_type(value, typer.as_deref())?;
            pass_entries(program, locals, value, &mut inferred);
            // EXPR-9: a list read before selection can acquire a
            // connected entry only now. Count every position as at source.
            if let (Type::List { size, .. }, ExprKind::Sequence(entries)) =
                (&mut inferred, &value.kind)
                && size.is_none()
                && entries
                    .iter()
                    .any(|entry| category(program, locals, entry) == ValueCategory::Connection)
            {
                *size = super::fit::entry_count(entries.len());
            }
            match (&inferred, &mut value.kind) {
                (Type::List { element, .. } | Type::Set(element), ExprKind::Sequence(entries)) => {
                    resolve_entries(&mut entries.iter_mut(), element, typer);
                }
                (Type::Dict { key, value }, ExprKind::Pairs(entries)) => {
                    let (keys, values): (Vec<_>, Vec<_>) =
                        entries.iter_mut().map(|(key, value)| (key, value)).unzip();
                    for (part, ty) in [(keys, key), (values, value)] {
                        if **ty != Type::Unknown {
                            resolve_entries(&mut part.into_iter(), ty, typer.as_deref_mut());
                        }
                    }
                }
                _ => {}
            }
            inferred
        }
        ExprKind::Block { .. } | ExprKind::Tuple(_) => contextual_type(value, None)?,
        ExprKind::Local(local) => locals.get(*local)?.ty.clone(),
        // ERR-12, GEN-7: complete the proved payload, not its nullable binding.
        ExprKind::Narrowed(local) => non_null_read(&locals.get(*local)?.ty)?.into_owned(),
        // ERR-12: a read keeps the operand's payload type as it settles,
        // with its original null failure still recorded on the read.
        ExprKind::NullRead { value, .. } => match &value.ty {
            Type::Nullable(payload) => (**payload).clone(),
            _ => return None,
        },
        // ERR-7: capture already checked the field. The call's output
        // may have settled after that read, directly or through a `let`.
        ExprKind::Captured {
            capture,
            error: false,
        } => match &capture.kind {
            ExprKind::Local(local)
            | ExprKind::Narrowed(local)
            | ExprKind::DeferredPresent(local) => capture_types.get(local)?.clone(),
            ExprKind::Capture { call, .. } => match captured_output(program, locals, call) {
                CapturedOutput::Of(ty) => ty,
                CapturedOutput::None => return None,
            },
            _ => return None,
        },
        // The base may have acquired an element type after a conditional
        // inside a list or tuple settled. Keep the existing projection.
        ExprKind::Index { base, index } => {
            let ty = atomic_payload(indexed_payload(&base.ty));
            if matches!(ty, Type::Tuple(_))
                && whole(&index.ty)
                && let Some(typer) = typer
            {
                typer.tuple_index(ty, index, None, false)
            } else {
                let position = match index.kind {
                    ExprKind::Literal(Value::Int(position)) => Some(position),
                    _ => None,
                };
                index_result(ty, position)?.clone()
            }
        }
        ExprKind::Construct {
            arguments,
            infer_types: true,
            pending,
            ..
        } => typer?.infer_settled_fields(value.ty.clone(), (arguments, &pending.contextual))?,
        // EXPR-7: the member's position was checked where it was read.
        // Recover its type using the settled base, keeping TYPE-9's
        // atomic normalization and TYPE-16's delta properties.
        ExprKind::Field { base, member } => match &base.ty {
            Type::Atomic(of) => Type::atomic(program.field_types(of)?.get(*member)?.clone()),
            Type::Delta(of) => program.delta_properties(of)?.into_iter().nth(*member)?.1,
            // TYPE-2, TYPE-24: a property of a scalar.
            Type::Scalar(scalar) => scalar.properties().get(*member)?.ty(),
            ty => {
                let field = program.field_types(ty)?.get(*member)?.clone();
                let held = held_type(program, &field);
                if held != field {
                    match category(program, locals, base) {
                        ValueCategory::Unsettled => return None,
                        ValueCategory::Value => held,
                        ValueCategory::Connection => field,
                    }
                } else {
                    field
                }
            }
        },
        _ => return None,
    };
    (ty != Type::Unknown).then_some(ty)
}

/// Records what `value` is and, for a call, whether it is lifted, as
/// [`record`] does for one expression of a body with `locals`.
fn recorded(program: &Program, locals: &[Local], composition: bool, value: &mut Expr) {
    if let ExprKind::Call {
        callee, arguments, ..
    } = &mut value.kind
        && let Some((module, declaration)) = callee.declaration()
        && let Some(Detail::Callable(signature)) = program.modules[module].details.get(declaration)
    {
        function_capture_arguments(locals, arguments, signature.parameters.len());
    }
    value.category = category(program, locals, value);
    if composition {
        written_out(program, locals, value);
        formed_in_composition(program, locals, value);
    }
    if let ExprKind::Call { callee, lifted, .. } = &mut value.kind {
        *lifted =
            composition && lifts(program, callee) && value.category == ValueCategory::Connection;
    }
}

/// EXPR-33: a set or a dictionary that was read as the call of its identity
/// is the literal again where core's candidate is selected, which is lifted
/// over its parts, a key and its value apart (FN-11), and where no entry is a
/// connection, which makes it EXPR-9's ordinary value. A generic declaration's
/// own types are known only in an instance, which selects again (GEN-7). A
/// connection beside ordinary keys makes no call, so only the members and the
/// keys are asked, and a call is kept while one of them is unsettled.
fn written_out(program: &Program, locals: &[Local], value: &mut Expr) {
    let ExprKind::Call {
        callee: Callee::Candidate {
            operator, module, ..
        },
        arguments,
        form: Form::Written,
        ..
    } = &mut value.kind
    else {
        return;
    };
    if names_parameter(&value.ty) {
        return;
    }
    let keyed = matches!(value.ty, Type::Dict { .. });
    let asked = arguments.iter().map(|argument| {
        let entry = match &argument.value.kind {
            ExprKind::Tuple(parts) if keyed => parts.first().unwrap_or(&argument.value),
            _ => &argument.value,
        };
        category(program, locals, entry)
    });
    let entries = asked.fold(ValueCategory::Value, join_categories);
    let core = *module == operator.0;
    if !core && entries != ValueCategory::Value {
        for argument in arguments.iter_mut().filter(|_| keyed) {
            restore_lifted_parts(program, locals, &mut argument.value);
        }
        return;
    }
    let pair = |argument: &crate::hir::Argument| matches!(&argument.value.kind, ExprKind::Tuple(parts) if parts.len() == 2);
    let literal = match &value.ty {
        Type::Set(_) => {
            let entries = std::mem::take(arguments).into_iter();
            ExprKind::Sequence(entries.map(|argument| argument.value).collect())
        }
        Type::Dict { .. } if arguments.iter().all(pair) => {
            let parts = std::mem::take(arguments)
                .into_iter()
                .filter_map(|argument| {
                    let ExprKind::Tuple(parts) = argument.value.kind else {
                        return None;
                    };
                    let [key, held] = <[Expr; 2]>::try_from(parts).ok()?;
                    Some((key, held))
                });
            ExprKind::Pairs(parts.collect())
        }
        _ => return,
    };
    value.kind = literal;
}

/// FN-12: a pair that a program's candidate takes was matched at its column's
/// `V?`. The connection of an `atomic<V>` or a window is given to the lifted
/// helper as it is, so its own type is the part's.
fn restore_lifted_parts(program: &Program, locals: &[Local], pair: &mut Expr) {
    let (ExprKind::Tuple(parts), Type::Tuple(types)) = (&pair.kind, &mut pair.ty) else {
        return;
    };
    for (part, ty) in parts.iter().zip(types) {
        let held = held_type(program, super::held::omission_removed(program, &part.ty));
        if held != part.ty
            && category(program, locals, part) == ValueCategory::Connection
            && matches!(&*ty, Type::Nullable(payload) if **payload == held)
        {
            *ty = part.ty.clone();
        }
    }
}

/// A function given as an argument contributes runtime parameters only for
/// what it carries: the captures of an anonymous function (FN-14), and the
/// options a service or mesh is given with (SVC-3a item 3, MESH-9, FN-17).
/// Reserve their slots
/// in declaration order and pass their values alongside the static argument
/// in source order, so that each is evaluated once, where the function is
/// given.
fn function_capture_arguments(
    locals: &[Local],
    arguments: &mut Vec<crate::hir::Argument>,
    original: usize,
) {
    let mut captured: Vec<_> = arguments
        .iter()
        .filter_map(|argument| Some((argument.parameter?, carried(locals, argument)?.len())))
        .collect();
    if captured.iter().all(|&(_, count)| count == 0) {
        return;
    }
    captured.sort_by_key(|(parameter, _)| *parameter);
    // The slots of each parameter start where those before it end. A pack
    // can hold several functions, whose slots follow in the entries' order.
    let mut next = original;
    let mut starts = vec![None; original];
    for (parameter, count) in captured {
        starts[parameter].get_or_insert(next);
        next += count;
    }
    // An instance may already carry captures from its uninstantiated
    // body. Rebuild them from the now concrete arguments.
    let written = std::mem::take(arguments);
    for argument in written {
        if argument
            .parameter
            .is_some_and(|parameter| parameter >= original)
        {
            continue;
        }
        let holds = argument.parameter.zip(carried(locals, &argument));
        arguments.push(argument);
        if let Some((parameter, values)) = holds {
            let slots = starts[parameter]
                .as_mut()
                .expect("capture slots were reserved");
            let start = *slots;
            *slots += values.len();
            arguments.extend(values.into_iter().enumerate().map(|(offset, value)| {
                crate::hir::Argument {
                    parameter: Some(start + offset),
                    pack: None,
                    value,
                }
            }));
        }
    }
}

/// The values the function given as `argument` carries, in the order of
/// the parameters its instance has for them. `None` for an argument that
/// is no such function.
fn carried(locals: &[Local], argument: &crate::hir::Argument) -> Option<Vec<Expr>> {
    let ExprKind::StaticCallable(callee) = &argument.value.kind else {
        return None;
    };
    if let Callee::Anonymous(function) = &**callee {
        let values = function.captures.iter().enumerate();
        return Some(
            values
                .map(|(offset, &local)| {
                    let binding = &locals[local];
                    function.capture_value(offset, binding, binding.at)
                })
                .collect(),
        );
    }
    let options = callee.service_options()?;
    Some(options.captured_values().cloned().collect())
}

/// Where the form a place in a graph's body takes of `value` is made
/// (ERR-15, ERR-12), now that what `value` holds is known to be a
/// connection or an ordinary value. ERR-15: "A call that is evaluated
/// where the graph is built and gives no connection (FN-6, FN-9) takes its
/// form as value code does." A connection of a result taken as a `T?` is
/// made one in the node of the call that gives it, or, held by a binding,
/// in the node that reads it. A connection has no T form: the marks of one
/// are what [`connection_reads`] rejects, but where a child is
/// selected through a nullable (TIME-9).
fn formed_in_composition(program: &Program, locals: &[Local], value: &mut Expr) {
    let connection = |inner: &Expr| category(program, locals, inner) == ValueCategory::Connection;
    let of_call = |inner: &Expr| matches!(inner.kind, ExprKind::Call { .. });
    match &mut value.kind {
        ExprKind::Raised { result, raise } => {
            *raise = match (connection(result), of_call(result)) {
                (true, true) => Raise::CallNode,
                (true, false) => Raise::Reader,
                (false, _) => Raise::Build,
            };
        }
        ExprKind::OrNull { result, reader } => {
            *reader = connection(result) && !of_call(result);
        }
        ExprKind::NullRead { value, raise, .. } => {
            *raise = if connection(value) {
                Raise::Reader
            } else {
                Raise::Build
            };
        }
        _ => {}
    }
}

/// [`record`] for a module constant's expression (UNIT-13). It has
/// no enclosing body and does not compose a graph.
pub(crate) fn record_value(program: &Program, value: &mut Expr) {
    value.walk_mut(&mut |inner| recorded(program, &[], false, inner));
}

/// An application's entry arguments are value code with `run_config`
/// in scope when injected (UNIT-14, RUN-6).
pub(super) fn record_run(program: &Program, run: &mut Run) {
    run.call
        .walk_mut(&mut |inner| recorded(program, &run.locals, false, inner));
}

/// CTRL-13: a graph's no-else `if` has its branch's type where it is a
/// connection and a nullable branch type where it is an ordinary value.
/// A deferred category leaves the type open until instance selection.
pub(super) fn no_else_type(ty: Type, condition: ValueCategory, branch: ValueCategory) -> Type {
    use ValueCategory::{Connection, Unsettled, Value};
    match (condition, branch) {
        (Connection, _) | (_, Connection) => ty,
        (Value, Value) => nullable(ty),
        (Unsettled, _) | (_, Unsettled) => Type::Unknown,
    }
}

/// CTRL-15 and FN-3: a graph tests its `while` condition when it is
/// built, so the condition cannot be a connection.
pub(super) fn while_connection(condition: &Expr, category: ValueCategory) -> Option<Diagnostic> {
    (category == ValueCategory::Connection).then(|| {
        error(
            Category::Phase,
            codes::CONNECTION_AS_CONSTANT,
            condition.at,
            "the condition of a `while` is tested while the graph is built, and this is \
             a connection"
                .to_string(),
            "FN-3",
        )
    })
}

/// The number of iterations of a fixed-size list (EXPR-17).
pub(super) fn fixed_list_extent(ty: &Type) -> Option<&Constant> {
    let Type::List {
        size: Some(size), ..
    } = ty
    else {
        return None;
    };
    (!matches!(size.value, ConstantValue::Unbounded)).then_some(size)
}

/// EXPR-17: a graph instance may recover a fixed list type, or use
/// the count proved by the constant reader. A connection can only use
/// its type. An arbitrary sequence's written length is no such proof.
pub(super) fn composed_extent<'a>(
    ty: &'a Type,
    over: ValueCategory,
    collection_size: Option<&'a Constant>,
) -> Option<&'a Constant> {
    fixed_list_extent(ty)
        .filter(|extent| crate::constant::worked_out(&extent.value))
        .or_else(|| collection_size.filter(|_| over == ValueCategory::Value))
}

/// EXPR-17: "Any other ordinary iterable has a count known only when the
/// graph is built, among them a range with a bound that is no compile-time
/// constant, a `const` parameter of `list<T>`, `set<T>`, or `dict<K, V>`
/// and a call of a value function that gives one but is no compile-time constant".
/// A constant (UNIT-13) or a generic value parameter is a compile-time
/// constant (GEN-8c): a count the constant reader cannot prove for one
/// stays `list.size`. A range's bounds are judged where it is written, and
/// its type then has a size unless the count is known only when built.
/// A connection whose members change rejects before it is counted
/// ([`super::control::changing_sequence`]). A nullable or result iterable is read as the
/// collection it gives (ERR-12, ERR-15).
pub(super) fn counted_when_built(sequence: &Expr, over: ValueCategory) -> bool {
    over == ValueCategory::Value
        && iterates(received_type(&sequence.ty, iterates))
        && !matches!(
            sequence.kind,
            ExprKind::Constant { .. } | ExprKind::GenericValue { .. }
        )
        && (!matches!(sequence.kind, ExprKind::Range { .. })
            || matches!(sequence.ty, Type::List { size: None, .. }))
}

/// What a loop binds, by what it loops over (CTRL-15).
///
/// "`for item in items` over an ordinary list, set, or dictionary
/// composes its body once for each element, with ordinary values bound
/// ... Over a connection of `list<T, N>` it composes its body `N` times,
/// `item` a connection of `T`". A connection whose members change, or of
/// a tuple, has rejected ([`super::control::changing_sequence`]): its names stay unsettled,
/// so that the body adds no report.
pub(super) fn bound_by_loop(over: ValueCategory, ty: &Type, names: usize) -> Vec<ValueCategory> {
    use ValueCategory::{Connection, Unsettled, Value};
    let bound = match over {
        Connection if fixed_list_extent(ty).is_some() => Connection,
        Connection if iterates(ty) || matches!(ty, Type::Tuple(_)) => Unsettled,
        // What is looped over is not settled: neither is what is bound.
        Unsettled => Unsettled,
        _ => Value,
    };
    vec![bound; names]
}

/// The types of the loop bindings in order, for the supported shape.
pub(super) fn iteration_types(ty: &Type, names: usize) -> Option<Vec<&Type>> {
    match (ty, names) {
        (Type::List { element, .. } | Type::Set(element), 1) => Some(vec![element]),
        (Type::Dict { key, value }, 2) => Some(vec![key, value]),
        _ => None,
    }
}

/// GEN-10, EXPR-9: a named call can still need inference or a
/// contextual argument's place from a newly collected value pack.
pub(super) fn pending_function_inference(kind: &ExprKind) -> bool {
    matches!(kind, ExprKind::Call { callee: Callee::Function { generics, type_packs, contextual, .. }, .. }
        if !contextual.is_empty() && !type_packs.is_empty()
            || type_packs.iter().any(|pack| pack.infer_from_arguments && !pack.types.iter().all(whole))
            || generics.iter().enumerate().any(|(index, argument)|
                matches!(argument, Argument::Type(Type::Unknown))
                    && !type_packs.iter().any(|pack| pack.parameter == index)))
}

/// ERR-7: a `let` initialized by a capture names its boundary.
pub(super) fn captured_binding(kind: LocalKind, value: &Expr) -> Option<&Expr> {
    match &value.kind {
        ExprKind::Capture { call, .. } if kind == LocalKind::Let => Some(call),
        _ => None,
    }
}

/// ERR-7: `.value` keeps the call's normal output, when it has one.
/// `locals` are those of the body that holds the capture: the type of a
/// function parameter it covers says whether the call gives a result (FN-17).
pub(super) fn captured_output(program: &Program, locals: &[Local], call: &Expr) -> CapturedOutput {
    match &call.kind {
        ExprKind::Call {
            callee: Callee::Parameter { parameter, .. },
            ..
        } if locals.get(*parameter).is_some_and(
            |local| matches!(&local.ty, Type::Function(template) if template.result.is_none()),
        ) =>
        {
            CapturedOutput::None
        }
        ExprKind::Call { callee, .. } if callee.has_result(program) == Some(false) => {
            CapturedOutput::None
        }
        _ => CapturedOutput::Of(call.ty.clone()),
    }
}
