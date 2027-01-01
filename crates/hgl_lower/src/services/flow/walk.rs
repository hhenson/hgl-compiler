//! The walk over a graph's statements and expressions.

use std::collections::BTreeMap;

use hgl_analyser::ConstInputs;
use hgl_analyser::hir::{
    Argument, BinaryOperator, Case, Expr, ExprKind, LabelValue, LocalId, ServiceMember, Stmt, Value,
};
use hgl_analyser::{ConstantValue, Detail, NamedKind, Type};
use hgl_diagnostics::Location;

use super::Flows;
use super::generics::Generics;
use super::shape::{Child, Construct, Flow, Join, Shape, Source};
use super::state::{Known, Path, State};
use crate::references::passes::{PassCount, pass_count};
use crate::types::fixed_list_size;
use crate::work::{Work, note_all};

/// A way through a selection, walked from the point it starts at.
pub(super) type Arm<'b, 'a> = Box<dyn FnMut(&mut Flows<'a>, &mut Path) -> Shape + 'b>;

/// What a composition loop goes over.
struct Members {
    /// What reaches them.
    shape: Shape,
    /// The first of a range, and the bound that says it.
    first: Option<(i64, Expr)>,
    /// The values of the names at each member, where they are known.
    values: Vec<Vec<Option<Known>>>,
}

/// One level of a place, by what an assignment there replaces of the
/// connection it is a level of.
enum Level {
    /// The child at `index`, of `count` that structure tells apart.
    Child { index: usize, count: usize },
    /// One such child, where which one is not known.
    SomeChild,
    /// A part of what is one connection, or one at an index that is a
    /// connection, which this is: a node gives the whole again.
    Part(Flow),
}

/// What the passes of a loop gave.
enum Passes {
    /// Each pass, in order.
    Each(Vec<Shape>),
    /// Any one of them.
    Any(Shape),
}

impl<'a> Flows<'a> {
    pub(super) fn statements(&mut self, statements: &[Stmt], path: &mut Path) {
        for statement in statements {
            if path.state.is_none() {
                return;
            }
            self.statement(statement, path);
        }
    }

    fn statement(&mut self, statement: &Stmt, path: &mut Path) {
        match statement {
            Stmt::Output {
                interface, value, ..
            } => {
                let flow = self.expression(value, path).whole();
                if let Some(state) = &mut path.state {
                    let flow = flow.with(&state.gate);
                    state
                        .record
                        .outputs
                        .entry(*interface)
                        .or_default()
                        .add(&flow);
                }
            }
            // SVC-49 item 7: a status that is set is no step of a cycle.
            // What its expression calls is composed all the same.
            Stmt::ChannelStatus { value, .. } | Stmt::Expr(value) => {
                self.expression(value, path);
            }
            Stmt::Declare { local, value } => {
                let (shape, known) = self.bound(value.as_ref(), path);
                if let Some(state) = &mut path.state {
                    state.bind(*local, shape, known);
                }
            }
            Stmt::Assign { local, value, .. } => {
                let (shape, known) = self.bound(Some(value), path);
                if let Some(state) = &mut path.state {
                    state.assign(*local, shape, known);
                }
            }
            Stmt::AssignPlace {
                place,
                operator,
                value,
                ..
            } => self.assign_place(place, operator.is_some(), value, path),
            Stmt::Return { value, at } => {
                let result = value.as_ref().map(|value| self.expression(value, path));
                path.leave(result, Some(*at));
            }
            Stmt::For {
                names,
                sequence,
                body,
                ..
            } => {
                self.passes(names, sequence, path, &mut |flows, path| {
                    flows.statements(body, path);
                    Shape::default()
                });
            }
            Stmt::While {
                condition, body, ..
            } => self.repeated(condition.as_ref(), body, path),
            Stmt::Switch {
                selector,
                cases,
                default,
                at,
                ..
            } => self.switch(selector, (cases, default.as_deref()), *at, path),
            // A node's, a source's or a test's: a graph has none.
            Stmt::Assert { .. }
            | Stmt::AssertRaises { .. }
            | Stmt::Bind(_)
            | Stmt::Hook { .. }
            | Stmt::Inject { .. }
            | Stmt::Yield { .. }
            | Stmt::Unread { .. } => {}
        }
    }

    /// EXPR-15: `place = value` rebinds the root of the place to what it
    /// was, with `value` at the place. An ordinary value is assigned so
    /// too: nothing reaches it, and what it holds is not known afterwards.
    ///
    /// GEN-21e: the indices are read first, then the value, then the
    /// connection that the place is in. A `compound` assignment has read
    /// that one before the right operand, and writes back to what it read.
    fn assign_place(&mut self, place: &Expr, compound: bool, value: &Expr, path: &mut Path) {
        let mut levels = Vec::new();
        self.levels(place, &mut levels, path);
        let root = root(place);
        let mut held = root.filter(|_| compound).map(|local| read(local, path));
        let given = self.expression(value, path);
        if let Some(local) = root {
            let held = held.take().unwrap_or_else(|| read(local, path));
            let shape = replaced(held, &levels, given, path);
            if let Some(state) = &mut path.state {
                state.assign(local, shape, None);
            }
        }
    }

    /// Adds the levels of `place` to `levels`, the root's first, and reads
    /// each index on the way.
    fn levels(&mut self, place: &Expr, levels: &mut Vec<Level>, path: &mut Path) {
        match &place.kind {
            ExprKind::Field { base, member } => {
                self.levels(base, levels, path);
                levels.push(match self.fields(&base.ty) {
                    Some(count) => Level::Child {
                        index: *member,
                        count,
                    },
                    None => Level::Part(Flow::default()),
                });
            }
            ExprKind::Index { base, index } => {
                self.levels(base, levels, path);
                let known = self.known(index, path.state.as_ref());
                let by = self.expression(index, path).whole();
                let resolved = self.generics.resolve_type(&base.ty);
                let level = if index.is_connection() {
                    Level::Part(by)
                } else if let Some(count) = positions(&resolved) {
                    match position(known, count) {
                        Some(index) => Level::Child { index, count },
                        None => Level::SomeChild,
                    }
                } else if element(&resolved) {
                    Level::SomeChild
                } else {
                    Level::Part(by)
                };
                levels.push(level);
            }
            // GEN-21c.7: a place in a `T?` is one in the T.
            ExprKind::NullRead { value, .. } => self.levels(value, levels, path),
            _ => {}
        }
    }

    /// The number of fields of `ty`, where each is a child selected by
    /// structure (TYPE-9).
    fn fields(&self, ty: &Type) -> Option<usize> {
        let resolved = self.generics.resolve_type(ty);
        let Type::Named {
            kind: NamedKind::Struct,
            module,
            declaration,
            ..
        } = resolved.as_ref()
        else {
            return None;
        };
        match self.program.modules[*module].details.get(*declaration) {
            Some(Detail::Struct(read)) => Some(read.members.len()),
            _ => None,
        }
    }

    /// What a local is bound to by `value`.
    fn bound(&mut self, value: Option<&Expr>, path: &mut Path) -> (Shape, Option<Known>) {
        let Some(value) = value else {
            return Default::default();
        };
        let known = self.known(value, path.state.as_ref());
        (self.expression(value, path), known)
    }

    /// The value of the ordinary `value` at `state`, where it is known
    /// before the graph is built.
    pub(super) fn known(&self, value: &Expr, state: Option<&State>) -> Option<Known> {
        self.known_with(value, state, &self.generics)
    }

    /// [`Flows::known`] with explicit `generics` substitutions in scope.
    pub(super) fn known_with(
        &self,
        value: &Expr,
        state: Option<&State>,
        generics: &Generics,
    ) -> Option<Known> {
        if value.is_connection() {
            return None;
        }
        let locals = state.map(State::known_locals).unwrap_or_default();
        let value = generics.substitute_expr(self.program, value);
        self.known_as(self.program.known_value(&value, &locals)?)
    }

    fn known_as(&self, value: Expr) -> Option<Known> {
        Some(Known {
            key: self.program.collection_key(&value, &[])?,
            value: value.into(),
        })
    }

    fn known_bool(&self, value: &Expr, path: &Path) -> Option<bool> {
        match self.known(value, path.state.as_ref())?.value.kind {
            ExprKind::Literal(Value::Bool(value)) => Some(value),
            _ => None,
        }
    }

    /// CTRL-1: composes one of `arms`, as a value decides that is not known.
    /// Where the arms are `scoped`, what one declares ends with it. The case
    /// of a `switch` leaves its locals to what follows.
    pub(super) fn choose(
        &mut self,
        path: &mut Path,
        arms: Vec<Arm<'_, 'a>>,
        scoped: bool,
    ) -> Shape {
        let start = Path {
            state: path.state.take(),
            ..Path::default()
        };
        let walked = arms.into_iter().map(|mut arm| {
            let mut path = start.clone();
            let entry = start.state.as_ref().map(|state| &state.bindings);
            note_all(Work::ArmBinding, entry.map_or(0, BTreeMap::len));
            let given = arm(self, &mut path);
            if scoped && let (Some(state), Some(entry)) = (&mut path.state, entry) {
                state.bindings.retain(|local, _| entry.contains_key(local));
            }
            (given, path)
        });
        let walked = walked.collect();
        path.chosen(walked)
    }

    /// CTRL-2: composes every one of `arms`, the children `child` that
    /// `selector` selects among and that read `reads` too.
    pub(super) fn select(
        &mut self,
        child: Child,
        selector: &Flow,
        reads: &Flow,
        path: &mut Path,
        arms: Vec<Arm<'_, 'a>>,
    ) -> Shape {
        let Some(entered) = path.select(selector, reads, child) else {
            return Shape::default();
        };
        let walked = arms.into_iter().map(|mut arm| {
            let mut path = Path::at(entered.start.clone());
            let given = arm(self, &mut path);
            (given, path)
        });
        let walked = walked.collect();
        path.selected(entered, walked)
    }

    /// The `switch` written at `at`.
    fn switch(
        &mut self,
        selector: &Expr,
        (cases, default): (&[Case], Option<&[Stmt]>),
        at: Location,
        path: &mut Path,
    ) {
        let known = self.known(selector, path.state.as_ref());
        let flow = self.expression(selector, path).whole();
        // CTRL-6: with no default a value that no label has fails, so
        // nothing is composed after it.
        if let Some(label) = known.and_then(|known| LabelValue::of(&known.value))
            && cases.iter().all(|case| case.value.is_some())
        {
            let case = cases
                .iter()
                .find(|case| case.value.as_ref() == Some(&label));
            match case.map(|case| case.body.as_slice()).or(default) {
                Some(body) => self.statements(body, path),
                None => path.state = None,
            }
            return;
        }
        let bodies = cases.iter().map(|case| case.body.as_slice()).chain(default);
        let arms = bodies.map(|body| -> Arm<'_, 'a> {
            Box::new(move |flows, path| {
                flows.statements(body, path);
                Shape::default()
            })
        });
        let arms = arms.collect();
        if selector.is_connection() {
            let child = Child {
                construct: Construct::Switch,
                at,
            };
            self.select(child, &flow, &Flow::default(), path, arms);
        } else {
            self.choose(path, arms, false);
        }
    }

    /// CTRL-1, CTRL-2, EXPR-6: an absent arm leaves the path as it
    /// stands after evaluating the condition. The choice is written at `at`.
    fn branch(
        &mut self,
        condition: &Expr,
        (then, otherwise): (Option<&Expr>, Option<&Expr>),
        at: Location,
        path: &mut Path,
    ) -> Shape {
        let known = self.known_bool(condition, path);
        let flow = self.expression(condition, path).whole();
        let one = |flows: &mut Self, arm: Option<&Expr>, path: &mut Path| match arm {
            Some(arm) => flows.expression(arm, path),
            None => Shape::default(),
        };
        if let Some(holds) = known {
            return one(self, if holds { then } else { otherwise }, path);
        }
        let arms = [then, otherwise]
            .map(|arm| -> Arm<'_, 'a> { Box::new(move |flows, path| one(flows, arm, path)) });
        if condition.is_connection() {
            let child = Child {
                construct: Construct::If,
                at,
            };
            self.select(child, &flow, &Flow::default(), path, arms.into())
        } else {
            self.choose(path, arms.into(), true)
        }
    }

    pub(super) fn expression(&mut self, value: &Expr, path: &mut Path) -> Shape {
        if path.state.is_none() {
            return Shape::default();
        }
        match &value.kind {
            ExprKind::Local(local)
            | ExprKind::Narrowed(local)
            | ExprKind::EndpointOf(local)
            | ExprKind::BoundChild(local)
            | ExprKind::DeferredPresent(local) => read(*local, path),
            ExprKind::ServiceMember {
                interface, member, ..
            } => match member {
                ServiceMember::Keys | ServiceMember::Requests | ServiceMember::Sent => {
                    source(Source::Input(*interface), path)
                }
                // SVC-39 item 1: what comes from what serves a channel is
                // an arrival.
                ServiceMember::Status | ServiceMember::Error => Shape::default(),
            },
            ExprKind::Block {
                statements, value, ..
            } => {
                self.statements(statements, path);
                match value {
                    Some(value) => self.expression(value, path),
                    None => Shape::default(),
                }
            }
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                let arms = (Some(&**then), otherwise.as_deref());
                self.branch(condition, arms, value.at, path)
            }
            ExprKind::Call { .. } => self.invoke(value, path),
            ExprKind::Capture { call, restart, .. } => {
                // ERR-8: the parent evaluates restart before the inputs.
                if let Some(option) = restart {
                    self.expression(option, path);
                }
                self.capture(call, value.at, path)
            }
            ExprKind::Captured { capture, error } => {
                self.expression(capture, path).part(usize::from(*error))
            }
            ExprKind::Receive {
                max_burst, call, ..
            } => {
                if let Some(limit) = max_burst {
                    self.expression(limit, path);
                }
                self.expression(call, path)
            }
            ExprKind::Field { base, member } => {
                let from = self.parent(base, path);
                let resolved = self.generics.resolve_type(&base.ty);
                match resolved.as_ref() {
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    } => from.part(*member),
                    _ => node(from.whole(), path),
                }
            }
            ExprKind::Index { base, index } => self.index(base, index, path),
            ExprKind::Tuple(entries) => {
                let entries = entries.iter();
                Shape::parts(entries.map(|entry| self.expression(entry, path)).collect())
            }
            ExprKind::Sequence(entries) => {
                let entries = entries.iter();
                let entries = entries.map(|entry| self.expression(entry, path)).collect();
                let resolved = self.generics.resolve_type(&value.ty);
                assembled(entries, &resolved)
            }
            ExprKind::Construct { arguments, .. } => self.constructed(arguments, value, path),
            ExprKind::ListComprehension {
                names,
                sequence,
                entry,
                ..
            } => {
                let passes = self.passes(names, sequence, path, &mut |flows, path| {
                    flows.expression(entry, path)
                });
                let resolved = self.generics.resolve_type(&value.ty);
                match passes {
                    Passes::Each(entries) => assembled(entries, &resolved),
                    Passes::Any(entry) if element(&resolved) => Shape::each(entry),
                    Passes::Any(entry) => Shape::Leaf(entry.whole()),
                }
            }
            // EXPR-6, FN-15: only the arm that evaluates the right
            // operand can change a place passed to a call there.
            ExprKind::Binary {
                operator: BinaryOperator::And,
                left,
                right,
                ..
            } if !value.is_connection() => {
                self.branch(left, (Some(&**right), None), value.at, path)
            }
            ExprKind::Binary {
                operator: BinaryOperator::Or,
                left,
                right,
                ..
            } if !value.is_connection() => {
                self.branch(left, (None, Some(&**right)), value.at, path)
            }
            ExprKind::PresentChild(inner) | ExprKind::ProvedStruct(inner) => {
                self.expression(inner, path)
            }
            ExprKind::Eval { call, .. } => self.expression(call, path),
            // GEN-7: only a body that no graph composes holds one.
            ExprKind::DeferredMember { base, .. } => {
                let from = self.expression(base, path).whole();
                Shape::Leaf(from.possible())
            }
            ExprKind::DeferredEnumFrom(inner) => {
                let from = self.expression(inner, path).whole();
                Shape::Leaf(from.possible())
            }
            ExprKind::DeferredNegation { operand, .. } => {
                let from = self.expression(operand, path).whole();
                Shape::Leaf(from.possible())
            }
            ExprKind::DeferredBinary { left, right, .. } => {
                let from = self.joined([&**left, right], path);
                Shape::Leaf(from.possible())
            }
            ExprKind::Endpoint { inputs, .. } => {
                let mut taken = Flow::default();
                for local in inputs.iter().flatten() {
                    taken.add(&read(*local, path).whole());
                }
                node(taken, path)
            }
            ExprKind::PackedEndpoint { inputs, .. } => self.node(inputs, path),
            ExprKind::Unary { operand: inner, .. }
            | ExprKind::Widen(inner)
            | ExprKind::NullableValue(inner)
            | ExprKind::ParentList(inner)
            | ExprKind::EnumFrom { value: inner, .. }
            | ExprKind::Tagged { payload: inner, .. }
            | ExprKind::TagTest { value: inner, .. }
            | ExprKind::StructTest { value: inner, .. }
            | ExprKind::StructCast { value: inner, .. }
            | ExprKind::CastPresence { value: inner, .. }
            | ExprKind::Payload { result: inner, .. }
            | ExprKind::ErrorPart { base: inner, .. }
            | ExprKind::Raised { result: inner, .. }
            | ExprKind::OrNull { result: inner, .. }
            | ExprKind::NullRead { value: inner, .. }
            | ExprKind::ChildEndpoint { child: inner, .. }
            | ExprKind::ChildEndpointOf(inner)
            | ExprKind::CheckedChild { read: inner, .. }
            | ExprKind::CheckedWindow(inner)
            | ExprKind::CheckedWhole(inner)
            | ExprKind::CheckedDelta(inner)
            | ExprKind::Publications(inner) => self.node([&**inner], path),
            ExprKind::Binary { left, right, .. }
            | ExprKind::Range {
                lower: left,
                upper: right,
            } => self.node([&**left, right], path),
            ExprKind::TraceCompare {
                left,
                within,
                right,
                ..
            } => {
                let options = within.iter().map(|entry| &entry.value);
                let parts = std::iter::once(&**left).chain(options).chain([&**right]);
                self.node(parts, path)
            }
            ExprKind::Delta { arguments } => {
                self.node(arguments.iter().map(|argument| &argument.value), path)
            }
            ExprKind::Error { message, code } => {
                self.node(std::iter::once(&**message).chain(code.as_deref()), path)
            }
            // A dictionary is one connection.
            ExprKind::Pairs(entries) => {
                let entries = entries.iter().flat_map(|(key, value)| [key, value]);
                Shape::Leaf(self.joined(entries, path))
            }
            ExprKind::Literal(_)
            | ExprKind::StaticCallable(_)
            | ExprKind::Constant { .. }
            | ExprKind::PackEntry { .. }
            | ExprKind::DeferredPackRead
            | ExprKind::DeferredPackKeyLoop
            | ExprKind::DeferredPackCondition
            | ExprKind::GenericValue { .. }
            | ExprKind::EnumMember { .. }
            | ExprKind::Trace(_)
            | ExprKind::Unread => Shape::default(),
        }
    }

    /// What reaches any of `values`, read in order.
    fn joined<'e>(&mut self, values: impl IntoIterator<Item = &'e Expr>, path: &mut Path) -> Flow {
        let mut all = Flow::default();
        for value in values {
            all.add(&self.expression(value, path).whole());
        }
        all
    }

    /// A node that takes `values`.
    fn node<'e>(&mut self, values: impl IntoIterator<Item = &'e Expr>, path: &mut Path) -> Shape {
        let taken = self.joined(values, path);
        node(taken, path)
    }

    /// What a child is selected of. GEN-19e: a child of a connection of a
    /// `T?` is selected through it, and no node reads the whole.
    fn parent(&mut self, base: &Expr, path: &mut Path) -> Shape {
        match &base.kind {
            ExprKind::NullRead { value, .. } if base.is_connection() => {
                self.expression(value, path)
            }
            _ => self.expression(base, path),
        }
    }

    /// EXPR-7: an element of a tuple or a fixed list at a position that
    /// composition settles is selected by structure. Any other is a node's.
    fn index(&mut self, base: &Expr, index: &Expr, path: &mut Path) -> Shape {
        let from = self.parent(base, path);
        let known = self.known(index, path.state.as_ref());
        let by = self.expression(index, path).whole();
        let resolved = self.generics.resolve_type(&base.ty);
        if !index.is_connection() {
            if let Some(count) = positions(&resolved) {
                return match position(known, count) {
                    Some(position) => from.part(position),
                    None => from.some_part(),
                };
            }
            if element(&resolved) {
                // EXPR-7: a fixed list whose size is still symbolic selects one
                // element by structure rather than joining every element as
                // certain. A non-negative constant index names its slot; any
                // negative or unknown index selects some element.
                return match non_negative_position(known) {
                    Some(position) => from.part(position),
                    None => from.some_part(),
                };
            }
        }
        node(from.whole().with(&by), path)
    }

    /// TYPE-9: a struct of connections is assembled with no node.
    fn constructed(&mut self, arguments: &[Argument], value: &Expr, path: &mut Path) -> Shape {
        let Some(count) = self.fields(&value.ty) else {
            return self.node(arguments.iter().map(|argument| &argument.value), path);
        };
        let mut parts = vec![Shape::default(); count];
        for argument in arguments {
            let given = self.expression(&argument.value, path);
            if let Some(part) = argument.parameter.and_then(|field| parts.get_mut(field)) {
                *part = given;
            }
        }
        Shape::parts(parts)
    }

    /// Composes `body` once for each pass over `sequence` (CTRL-7,
    /// CTRL-15, EXPR-17).
    fn passes(
        &mut self,
        names: &[LocalId],
        sequence: &Expr,
        path: &mut Path,
        body: &mut dyn FnMut(&mut Self, &mut Path) -> Shape,
    ) -> Passes {
        let Some(state) = &path.state else {
            return Passes::Each(Vec::new());
        };
        let locals = state.known_locals();
        let bound = |bound: &Expr| {
            let bound = self.generics.substitute_expr(self.program, bound);
            self.program.range_bound(&bound, &locals)
        };
        let count = pass_count(sequence, &bound, &|key| {
            let key = self.generics.substitute_expr(self.program, key);
            self.program.collection_key(&key, &locals)
        })
        .or_else(|| {
            let resolved = self.generics.resolve_type(&sequence.ty);
            let Type::List { size, .. } = resolved.as_ref() else {
                return None;
            };
            let ConstantValue::Int(count) = fixed_list_size(size.as_ref())?.value else {
                return None;
            };
            u64::try_from(count).ok().map(PassCount::exact)
        });
        let first = match &sequence.kind {
            ExprKind::Range { lower, .. } => bound(lower).map(|first| (first, (**lower).clone())),
            _ => None,
        };
        let known = self.known(sequence, path.state.as_ref());
        let shape = self.expression(sequence, path);
        let settled = count.filter(|count| count.optional == 0);
        let values = match known.map(|known| known.value.kind.clone()) {
            Some(ExprKind::Sequence(members)) => members.into_iter().map(|one| vec![one]).collect(),
            Some(ExprKind::Pairs(entries)) => entries
                .into_iter()
                .map(|(key, value)| vec![key, value])
                .collect(),
            _ => Vec::new(),
        };
        // EXPR-9: two entries with one key are one member.
        let values = match settled {
            Some(count) if count.required == values.len() as u64 => values
                .into_iter()
                .map(|names| names.into_iter().map(|one| self.known_as(one)).collect())
                .collect(),
            _ => Vec::new(),
        };
        let members = Members {
            shape,
            first,
            values,
        };
        let mut pass = |flows: &mut Self, number: Option<u64>, path: &mut Path| {
            flows.bind(names, &members, number, path);
            body(flows, path)
        };
        let PassCount { required, optional } = count.unwrap_or(PassCount {
            required: 0,
            optional: u64::MAX,
        });
        if optional == 0 && required <= self.room {
            let room = self.room;
            self.room /= required.max(1);
            let given = (0..required).map(|number| pass(self, Some(number), path));
            let given = given.collect();
            self.room = room;
            return Passes::Each(given);
        }
        let mut given: Option<Shape> = None;
        if required > 0 {
            // The first pass is there whatever the number.
            given = Some(pass(self, None, path));
        }
        self.any_number(path, &mut |flows, path| {
            let one = pass(flows, None, path);
            let before = given.take().unwrap_or_default();
            given = Some(Join::Choice.shape(before, one));
        });
        Passes::Any(given.unwrap_or_default())
    }

    /// Binds `names` to the one of `members` at `number`, or to any.
    fn bind(&self, names: &[LocalId], members: &Members, number: Option<u64>, path: &mut Path) {
        let Some(state) = &mut path.state else {
            return;
        };
        let number = number.and_then(|number| usize::try_from(number).ok());
        for (place, &name) in names.iter().enumerate() {
            let shape = match number {
                Some(number) => members.shape.part(number),
                None => members.shape.some_part(),
            };
            let known = number.and_then(|number| match &members.first {
                Some((first, bound)) => {
                    let value = first.checked_add(i64::try_from(number).ok()?)?;
                    self.known_as(Expr {
                        kind: ExprKind::Literal(Value::Int(value)),
                        ..bound.clone()
                    })
                }
                None => members.values.get(number)?.get(place)?.clone(),
            });
            state.bind(name, shape, known);
        }
    }

    /// Composes `pass` any number of times, none among them: until one
    /// more adds nothing to what may be.
    fn any_number(&mut self, path: &mut Path, pass: &mut dyn FnMut(&mut Self, &mut Path)) {
        loop {
            let before = path.clone();
            pass(self, path);
            let joined = before.clone().choice(std::mem::take(path));
            let settled = joined == before;
            *path = joined;
            if settled || path.state.is_none() {
                return;
            }
        }
    }

    /// CTRL-15: a `while` of a graph composes its body while an ordinary
    /// condition holds. `None` is one that always does.
    fn repeated(&mut self, condition: Option<&Expr>, body: &[Stmt], path: &mut Path) {
        let room = self.room;
        let turns = room.min(KNOWN_TURNS);
        self.room /= turns.max(1);
        for _ in 0..turns {
            let holds = match condition {
                Some(condition) => {
                    let holds = self.known_bool(condition, path);
                    self.expression(condition, path);
                    holds
                }
                None => Some(true),
            };
            match holds {
                Some(true) => self.statements(body, path),
                Some(false) => {}
                None => break,
            }
            if holds == Some(false) || path.state.is_none() {
                self.room = room;
                return;
            }
        }
        self.room = room;
        self.any_number(path, &mut |flows, path| {
            flows.statements(body, path);
            if let Some(condition) = condition {
                flows.expression(condition, path);
            }
        });
    }
}

/// The passes of a `while` that are walked one by one.
const KNOWN_TURNS: u64 = 64;

/// What reaches `local`.
pub(super) fn read(local: LocalId, path: &mut Path) -> Shape {
    let Some(state) = &mut path.state else {
        return Shape::default();
    };
    let shape = state.bindings.get(&local).cloned().unwrap_or_default();
    state.read(&shape.whole());
    shape
}

/// A connection that is `source`.
pub(super) fn source(source: Source, path: &mut Path) -> Shape {
    let flow = Flow::of(source);
    if let Some(state) = &mut path.state {
        state.read(&flow);
    }
    Shape::Leaf(flow)
}

/// What a node gives that takes `taken`: all of it reaches the whole.
pub(super) fn node(taken: Flow, path: &mut Path) -> Shape {
    if let Some(state) = &mut path.state {
        state.record.taken.add(&taken);
    }
    Shape::Leaf(taken)
}

/// The local that `place` is one of or is in (EXPR-3), through a `T?` too
/// (GEN-20g).
pub(super) fn root(place: &Expr) -> Option<LocalId> {
    let mut root = place;
    while let ExprKind::Field { base, .. }
    | ExprKind::Index { base, .. }
    | ExprKind::NullRead { value: base, .. } = &root.kind
    {
        root = base;
    }
    root.local_read()
}

/// `held` with `given` at the place that `levels` lead to (EXPR-15).
fn replaced(held: Shape, levels: &[Level], given: Shape, path: &mut Path) -> Shape {
    let Some((level, inside)) = levels.split_first() else {
        return given;
    };
    match level {
        Level::Child { index, count } => {
            let before = held.part(*index);
            let after = replaced(before.clone(), inside, given, path);
            if after == before {
                held
            } else {
                held.with_part(*index, *count, after)
            }
        }
        Level::SomeChild => {
            held.with_some_part(&mut |child| replaced(child, inside, given.clone(), path))
        }
        Level::Part(by) => {
            let whole = held.whole().with(by);
            let part = replaced(Shape::Leaf(whole.clone()), inside, given, path);
            node(whole.with(&part.whole()), path)
        }
    }
}

/// The number of positions of `ty`, where each is a child selected by
/// structure (EXPR-7): a tuple's and a fixed list's.
fn positions(ty: &Type) -> Option<usize> {
    match ty {
        Type::Tuple(parts) => Some(parts.len()),
        Type::List { size, .. } => match fixed_list_size(size.as_ref())?.value {
            ConstantValue::Int(size) => usize::try_from(size).ok(),
            _ => None,
        },
        _ => None,
    }
}

/// The position among `count` that `index` names. One below zero counts
/// from the end (EXPR-7). One outside has no child, and rejects where it
/// is a constant.
fn position(index: Option<Known>, count: usize) -> Option<usize> {
    let ExprKind::Literal(Value::Int(index)) = index?.value.kind else {
        return None;
    };
    let from_start = match usize::try_from(index) {
        Ok(index) => Some(index),
        Err(_) => usize::try_from(index.unsigned_abs())
            .ok()
            .and_then(|back| count.checked_sub(back)),
    };
    Some(from_start.unwrap_or(usize::MAX))
}

/// A non-negative constant index into a fixed list whose length is still
/// symbolic (EXPR-7). Negative or unknown indices return `None`.
fn non_negative_position(index: Option<Known>) -> Option<usize> {
    let ExprKind::Literal(Value::Int(index)) = index?.value.kind else {
        return None;
    };
    usize::try_from(index).ok()
}

/// EXPR-9: a fixed list of connections is assembled by element. Any other
/// collection is one connection.
fn assembled(entries: Vec<Shape>, ty: &Type) -> Shape {
    if element(ty) {
        return Shape::parts(entries);
    }
    let mut whole = Flow::default();
    entries.iter().for_each(|entry| whole.add(&entry.whole()));
    Shape::Leaf(whole)
}

/// True where an element of `ty` is a child selected by structure.
fn element(ty: &Type) -> bool {
    matches!(ty, Type::List { size, .. } if fixed_list_size(size.as_ref()).is_some())
}
