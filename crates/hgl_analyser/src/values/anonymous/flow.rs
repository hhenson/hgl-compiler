//! The category of a reached return in an immediate anonymous call.
//! The call's typed body is discarded after this check (TIME-2, TYPE-10).

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::rc::Rc;

use hgl_diagnostics::Location;

use super::super::Typer;
use super::super::forms::iterates;
use super::super::forms::received_type;
use super::super::lifting::{ImmediateValues, ReachedLocals};
use super::super::lifting::{bound_by_loop, fixed_list_extent};
use super::super::read_state::{ImmediateBindings, ImmediateCall};
use crate::hir::ValueCategory::{Connection, Value as Ordinary};
use crate::hir::{
    Argument, BinaryOperator, Callee, Case, Expr, ExprKind, LabelValue, Local, LocalId, Node, Stmt,
    Value, ValueCategory, walk_statement_nodes,
};
use crate::program::LocalKind;
use crate::types::{ConstantValue, Scalar, Type};

// The calls we classify here have value bodies, with no composition unroll.
// Share one limit between all their fixed ranges, including nested loops.
const RANGE_PASSES: u64 = 128;
// Comparison and case boundaries also share one limit across nested ranges.
const RANGE_SPLITS: usize = 128;
// Deeper calls and later iterations draw from the same replay allowance.
const NESTED_CALLS: usize = 128;

#[derive(Clone, Copy)]
struct Fuel {
    range_passes: u64,
    range_splits: usize,
    replays: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Return {
    Ordinary,
    Connection,
}

/// Which reached writes can make a later read depend on a connection.
struct Flow<'a, 'p> {
    typer: &'a Typer<'p>,
    locals: &'a [Local],
    nested_calls: &'a [(Location, Rc<ImmediateCall>)],
    call_categories: HashMap<Location, ValueCategory>,
    replaying: bool,
    locals_in_scope: ImmediateBindings,
    enclosing_bindings: usize,
    ranges: Vec<(LocalId, Range<i64>)>,
    range_aliases: HashMap<LocalId, LocalId>,
    fuel: Fuel,
    reached: ReachedLocals,
}

pub(super) fn result_is_live(
    typer: &Typer<'_>,
    body: &[Stmt],
    known: &[(LocalId, Rc<Expr>)],
    nested_calls: &[(Location, Rc<ImmediateCall>)],
) -> bool {
    let mut range_aliases = HashMap::new();
    remember_range_aliases(body, typer.flow.locals(), &mut range_aliases);
    let mut flow = Flow {
        typer,
        locals: typer.flow.locals(),
        nested_calls,
        call_categories: HashMap::new(),
        replaying: false,
        locals_in_scope: known.to_vec(),
        enclosing_bindings: known.len(),
        ranges: Vec::new(),
        range_aliases,
        fuel: Fuel {
            range_passes: RANGE_PASSES,
            range_splits: RANGE_SPLITS,
            replays: NESTED_CALLS,
        },
        reached: ReachedLocals::default(),
    };
    flow.statements(body, false) == Err(Return::Connection)
}

fn remember_range_aliases(
    body: &[Stmt],
    locals: &[Local],
    range_aliases: &mut HashMap<LocalId, LocalId>,
) {
    walk_statement_nodes(body, &mut |node| {
        if let Node::Statement(Stmt::Declare {
            local,
            value:
                Some(Expr {
                    kind: ExprKind::Local(source) | ExprKind::Narrowed(source),
                    ..
                }),
        }) = node
            && locals[*local].kind == LocalKind::Let
        {
            // These are lexical IDs. A direct immutable copy carries an
            // iteration binding's bounds even when its value varies by pass.
            let source = range_aliases.get(source).copied().unwrap_or(*source);
            range_aliases.insert(*local, source);
        }
    });
}

impl Flow<'_, '_> {
    fn known(&self) -> ImmediateValues<'_> {
        ImmediateValues::new(
            self.typer.env.program,
            self.typer.env.instance(),
            &self.locals_in_scope,
        )
        .with_ranges(&self.ranges, &self.range_aliases)
        .with_call_categories(&self.call_categories)
    }

    fn category(&self, value: &Expr) -> ValueCategory {
        self.typer.category_with_reached_locals(
            self.locals,
            value,
            Some(self.known()),
            Some(&self.reached),
        )
    }

    fn reads_live(&self, value: &Expr) -> bool {
        self.category(value) == Connection
    }

    // An error in this walk means control returned from the function.
    fn statements(&mut self, statements: &[Stmt], controlled: bool) -> Result<(), Return> {
        for statement in statements {
            match statement {
                Stmt::Return { value, .. } => {
                    let mut live = controlled;
                    if let Some(value) = value {
                        self.expression(value, controlled)?;
                        live |= self.reads_live(value);
                    } else {
                        // CTRL-14: a result with no value is a connection
                        // that is never valid; no ordinary value is.
                        live |= self.typer.result_type().is_some();
                    }
                    return Err(if live {
                        Return::Connection
                    } else {
                        Return::Ordinary
                    });
                }
                Stmt::Declare {
                    local,
                    value: Some(value),
                }
                | Stmt::Assign { local, value, .. } => {
                    self.expression(value, controlled)?;
                    let category = if controlled {
                        Connection
                    } else {
                        self.category(value)
                    };
                    self.reached.set(*local, category);
                    if category == Ordinary
                        && (self.replaying || self.locals_in_scope.len() > self.enclosing_bindings)
                        && matches!(statement, Stmt::Declare { .. })
                        && self.locals[*local].kind == LocalKind::Let
                        && !self.locals_in_scope.iter().any(|(id, _)| id == local)
                        && let Some(value) = self.known().read(value)
                    {
                        // This immutable initializer can read the known
                        // iteration name. It belongs only to this pass.
                        self.locals_in_scope.push((*local, Rc::new(value)));
                    }
                }
                Stmt::AssignPlace { place, value, .. } => {
                    self.expression(place, controlled)?;
                    self.expression(value, controlled)?;
                    if let Some(local) = place.place_root().local_read()
                        && (controlled || self.reads_live(place) || self.reads_live(value))
                    {
                        self.reached.set(local, Connection);
                    }
                }
                Stmt::Expr(value) => self.expression(value, controlled)?,
                Stmt::Switch {
                    selector,
                    cases,
                    default,
                    ..
                } => {
                    self.switch(selector, cases, default.as_deref(), controlled)?;
                }
                Stmt::While {
                    condition: Some(condition),
                    body,
                    ..
                } => {
                    self.expression(condition, controlled)?;
                    let known = self.known().condition(condition);
                    if known != Some(false) {
                        self.loop_passes(body, None, known.is_none(), |flow| {
                            controlled || flow.reads_live(condition)
                        })?;
                    }
                }
                Stmt::For {
                    names,
                    sequence,
                    body,
                    ..
                } => {
                    self.expression(sequence, controlled)?;
                    for &local in names {
                        // A nested loop can be entered with a different
                        // collection on the next outer pass.
                        self.reached.clear(local);
                    }
                    // A fixed-size connection supplies live items, but its
                    // extent does not choose which passes run (CTRL-15). A
                    // range's bounds do choose them and must be known during
                    // composition (EXPR-16).
                    let controlled = controlled
                        || matches!(&sequence.kind, ExprKind::Range { lower, upper }
                            if self.reads_live(lower) || self.reads_live(upper));
                    if let [binding] = names.as_slice()
                        && let Some(range) = self.fixed_range(sequence)
                    {
                        self.range(*binding, sequence, range, body, controlled)?;
                    } else {
                        let ty = received_type(&sequence.ty, iterates);
                        if iterates(ty) && self.category(sequence) == Ordinary {
                            // A reached ordinary collection keeps its bindings
                            // ordinary, even if typing had considered a live
                            // initializer arm. Connection bindings already
                            // follow the admitted source loop's categories.
                            let categories = bound_by_loop(Ordinary, ty, names.len());
                            for (&local, category) in names.iter().zip(categories) {
                                self.reached.set(local, category);
                            }
                        }
                        let passes = self.passes(sequence);
                        self.loop_passes(body, passes, passes.is_none(), |_| controlled)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn expression(&mut self, value: &Expr, controlled: bool) -> Result<(), Return> {
        value.walk_nodes_at(1, &mut |node, _| {
            let Node::Expression(value) = node else {
                unreachable!("block statements are read by the flow walker");
            };
            match &value.kind {
                ExprKind::Call {
                    callee:
                        Callee::Unread | Callee::UnreadWithConnection | Callee::UnreadWithoutResult,
                    arguments,
                    ..
                } if self.nested_calls.iter().any(|(at, _)| *at == value.at) => {
                    for argument in arguments {
                        self.expression(&argument.value, controlled)?;
                    }
                    self.call_categories.remove(&value.at);
                    if let Some(category) = self.replay_call(value.at, arguments) {
                        self.call_categories.insert(value.at, category);
                    }
                }
                ExprKind::Block {
                    statements, value, ..
                } => {
                    self.statements(statements, controlled)?;
                    self.maybe_expression(value.as_deref(), controlled)?;
                }
                ExprKind::If {
                    condition,
                    then,
                    otherwise,
                    ..
                } => {
                    self.expression(condition, controlled)?;
                    let otherwise = otherwise.as_deref();
                    match self.known().condition(condition) {
                        Some(true) => self.expression(then, controlled)?,
                        Some(false) => self.maybe_expression(otherwise, controlled)?,
                        None => {
                            let controlled = controlled || self.reads_live(condition);
                            self.alternatives([Some(then.as_ref()), otherwise], |flow, arm| {
                                flow.maybe_expression(arm, controlled)
                            })?;
                        }
                    }
                }
                // EXPR-6, EXPR-20: only a scalar link can skip a subtree.
                // Walk calls normally, including the configuration between operands.
                ExprKind::Binary {
                    operator: operator @ (BinaryOperator::And | BinaryOperator::Or),
                    left,
                    right,
                    ..
                } => {
                    self.expression(left, controlled)?;
                    match self.known().condition(left) {
                        Some(value) if value == (*operator == BinaryOperator::And) => {
                            self.expression(right, controlled)?;
                        }
                        Some(_) => {}
                        None => {
                            let controlled = controlled || self.reads_live(left);
                            self.alternatives([Some(right.as_ref()), None], |flow, value| {
                                flow.maybe_expression(value, controlled)
                            })?;
                        }
                    }
                }
                _ => return Ok(true),
            }
            Ok(false)
        })
    }

    fn maybe_expression(&mut self, value: Option<&Expr>, controlled: bool) -> Result<(), Return> {
        value.map_or(Ok(()), |value| self.expression(value, controlled))
    }

    /// Walk a reached inner body in the same bounded analysis. Its own
    /// return and local writes cannot escape into the caller.
    fn replay_call(&mut self, at: Location, arguments: &[Argument]) -> Option<ValueCategory> {
        if self.fuel.replays == 0
            || (!self.replaying
                && self.locals_in_scope.len() == self.enclosing_bindings
                && self.ranges.is_empty()
                && self.reached == ReachedLocals::default())
        {
            return None;
        }
        let mut matches = self.nested_calls.iter().filter(|(site, _)| *site == at);
        let (_, call) = matches.next()?;
        if matches.next().is_some() {
            // A source site can be typed more than once by an expanded
            // statement. Each copy retains its original category.
            return None;
        }
        self.fuel.replays -= 1;
        let first = call.first_local;
        let mut locals_in_scope = self
            .locals_in_scope
            .iter()
            .filter(|(id, _)| *id < first)
            .cloned()
            .collect::<ImmediateBindings>();
        let mut reached = self.reached.clone();
        reached.keep_before(first);
        let mut range_aliases = self.range_aliases.clone();
        range_aliases.retain(|local, _| *local < first);
        let known = self.known();
        for argument in arguments {
            if let Some(parameter) = argument.parameter {
                let local = first + parameter;
                reached.set(local, self.category(&argument.value));
                if let Some(value) = known.read(&argument.value) {
                    locals_in_scope.push((local, Rc::new(value)));
                } else if known.range_bounds(&argument.value).is_some()
                    && let Some(range) = known.range_local(&argument.value)
                {
                    range_aliases.insert(local, range);
                }
            }
        }
        remember_range_aliases(&call.statements, &call.locals, &mut range_aliases);
        let mut flow = Flow {
            typer: self.typer,
            locals: &call.locals,
            nested_calls: &call.nested_calls,
            call_categories: HashMap::new(),
            replaying: true,
            enclosing_bindings: locals_in_scope.len(),
            locals_in_scope,
            ranges: self.ranges.clone(),
            range_aliases,
            fuel: self.fuel,
            reached,
        };
        let returned = flow.statements(&call.statements, false);
        self.fuel = flow.fuel;
        (self.fuel.replays > 0).then_some(match returned {
            Err(Return::Connection) => Connection,
            _ => Ordinary,
        })
    }

    fn switch(
        &mut self,
        selector: &Expr,
        cases: &[Case],
        default: Option<&[Stmt]>,
        controlled: bool,
    ) -> Result<(), Return> {
        self.expression(selector, controlled)?;
        if let Some(value) = self.known().selector(selector)
            && cases.iter().all(|case| case.value.is_some())
        {
            let body = cases
                .iter()
                .find(|case| case.value.as_ref() == Some(&value))
                .map(|case| case.body.as_slice())
                .or(default)
                .unwrap_or_default();
            return self.statements(body, controlled);
        }
        // CTRL-15: the live selector chooses a case's return or assignment.
        let controlled = controlled || self.reads_live(selector);
        let exhaustive = self.typer.enum_members(&selector.ty) == Some(cases.len())
            || (selector.ty == Type::Scalar(Scalar::Bool)
                && [true, false].iter().all(|side| {
                    cases
                        .iter()
                        .any(|case| case.value == Some(LabelValue::Bool(*side)))
                }));
        let bounds = self.known().range_bounds(selector);
        let bodies = cases
            .iter()
            .filter(|case| match (&case.value, bounds) {
                (Some(LabelValue::Int(value)), Some((min, max))) => (min..=max).contains(value),
                _ => true,
            })
            .map(|case| case.body.as_slice());
        let otherwise = default.or_else(|| (!exhaustive).then_some(&[][..]));
        self.alternatives(bodies.chain(otherwise), |flow, body| {
            flow.statements(body, controlled)
        })
    }

    fn fixed_range(&self, sequence: &Expr) -> Option<Range<i64>> {
        let ExprKind::Range { lower, upper } = &sequence.kind else {
            return None;
        };
        let known = self.known();
        let (LabelValue::Int(lower), LabelValue::Int(upper)) =
            (known.selector(lower)?, known.selector(upper)?)
        else {
            return None;
        };
        Some(lower..upper)
    }

    fn range(
        &mut self,
        binding: LocalId,
        sequence: &Expr,
        mut range: Range<i64>,
        body: &[Stmt],
        controlled: bool,
    ) -> Result<(), Return> {
        while self.fuel.range_passes != 0 {
            let Some(value) = range.next() else {
                return Ok(());
            };
            self.fuel.range_passes -= 1;
            self.range_pass(binding, sequence, value, body, controlled)?;
        }
        if range.is_empty() {
            return Ok(());
        }
        // Split the remainder at known source comparisons so an ordinary
        // return still ends the loop before later iterations are considered.
        for upper in self.range_boundaries(binding, &range, body) {
            let Some(remaining) = self.fuel.range_splits.checked_sub(1) else {
                break;
            };
            self.fuel.range_splits = remaining;
            self.range_piece(binding, sequence, range.start..upper, body, controlled)?;
            range.start = upper;
        }
        self.range_piece(binding, sequence, range, body, controlled)
    }

    fn range_pass(
        &mut self,
        binding: LocalId,
        sequence: &Expr,
        value: i64,
        body: &[Stmt],
        controlled: bool,
    ) -> Result<(), Return> {
        let enclosing = self.locals_in_scope.len();
        self.locals_in_scope.push((
            binding,
            Rc::new(Expr {
                kind: ExprKind::Literal(Value::Int(value)),
                at: sequence.at,
                ty: Type::Scalar(Scalar::I64),
                category: Ordinary,
                widened: false,
            }),
        ));
        let checked = self.statements(body, controlled);
        self.locals_in_scope.truncate(enclosing);
        checked
    }

    fn range_piece(
        &mut self,
        binding: LocalId,
        sequence: &Expr,
        range: Range<i64>,
        body: &[Stmt],
        controlled: bool,
    ) -> Result<(), Return> {
        let passes = range.start.abs_diff(range.end);
        if passes == 1 {
            return self.range_pass(binding, sequence, range.start, body, controlled);
        }
        // A pass can see any value in this piece. Join its writes with
        // those of later passes, using the bounds for known comparisons.
        self.ranges.push((binding, range));
        let checked = self.loop_passes(body, Some(passes), false, |_| controlled);
        self.ranges.pop();
        checked
    }

    fn range_boundaries(
        &self,
        binding: LocalId,
        range: &Range<i64>,
        body: &[Stmt],
    ) -> BTreeSet<i64> {
        let mut boundaries = BTreeSet::new();
        if self.fuel.range_splits != 0 {
            let known = self.known();
            let mut insert = |boundary: i64| {
                // Equality and a case label both isolate a single pass.
                for point in [Some(boundary), boundary.checked_add(1)]
                    .into_iter()
                    .flatten()
                {
                    if point > range.start && range.contains(&point) {
                        boundaries.insert(point);
                        if boundaries.len() > self.fuel.range_splits {
                            boundaries.pop_last();
                        }
                    }
                }
            };
            walk_statement_nodes(body, &mut |node| match node {
                Node::Expression(value) => {
                    if let Some(boundary) = known.comparison_boundary(value, binding) {
                        insert(boundary);
                    }
                }
                Node::Statement(Stmt::Switch {
                    selector, cases, ..
                }) if known.range_local(selector) == Some(binding) => {
                    for case in cases {
                        if let Some(LabelValue::Int(value)) = &case.value {
                            insert(*value);
                        }
                    }
                }
                _ => {}
            });
        }
        boundaries
    }

    fn passes(&self, sequence: &Expr) -> Option<u64> {
        match &sequence.kind {
            ExprKind::Range { .. } => self.fixed_range(sequence).map(|range| {
                if range.is_empty() {
                    0
                } else {
                    range.start.abs_diff(range.end)
                }
            }),
            ExprKind::Sequence(entries) => Some(entries.len() as u64),
            ExprKind::Pairs(entries) => Some(entries.len() as u64),
            _ => fixed_list_extent(&sequence.ty).and_then(|size| {
                if let ConstantValue::Int(count) = size.value {
                    u64::try_from(count).ok()
                } else {
                    None
                }
            }),
        }
    }

    /// A later pass can read a binding written by an earlier pass (CTRL-15).
    /// Join the bindings reaching the next pass until no additional binding
    /// is live, or until a known pass count is exhausted.
    fn loop_passes(
        &mut self,
        body: &[Stmt],
        mut remaining: Option<u64>,
        may_skip: bool,
        controlled: impl Fn(&Self) -> bool,
    ) -> Result<(), Return> {
        while remaining != Some(0) {
            let before = self.reached.clone();
            match self.statements(body, controlled(self)) {
                Ok(()) => {}
                Err(Return::Ordinary) if may_skip => {
                    self.reached = before;
                    break;
                }
                Err(returned) => return Err(returned),
            }
            remaining = remaining.map(|count| count - 1);
            if remaining == Some(0) {
                break;
            }
            self.reached.join(&before);
            if self.reached == before {
                break;
            }
        }
        Ok(())
    }

    /// Every possible arm starts with the same bindings. Only arms that
    /// continue can supply a later read. A live return ends the inquiry.
    fn alternatives<A>(
        &mut self,
        arms: impl IntoIterator<Item = A>,
        read: impl Fn(&mut Self, A) -> Result<(), Return>,
    ) -> Result<(), Return> {
        let before = self.reached.clone();
        let mut joined = None;
        for arm in arms {
            self.reached.clone_from(&before);
            match read(self, arm) {
                Ok(()) => joined
                    .get_or_insert_with(|| self.reached.clone())
                    .join(&self.reached),
                Err(Return::Ordinary) => {}
                Err(Return::Connection) => return Err(Return::Connection),
            }
        }
        self.reached = joined.ok_or(Return::Ordinary)?;
        Ok(())
    }
}
