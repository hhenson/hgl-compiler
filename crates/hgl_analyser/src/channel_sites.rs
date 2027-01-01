//! One call site for each channel an adaptor's body calls (SVC-13 item 2,
//! SVC-40 items 1 and 2).
//!
//! ```text
//! typed bodies --[check]--> a second site of one channel, where it is
//!                           written
//! ```
//!
//! "The calls counted are those composed." A temporal `if` or `switch`
//! composes each of its branches, so its sites are counted together. One
//! over an ordinary value composes the branch selected when the graph is
//! built. Check each possible branch for duplicates and keep the calls
//! that every choice makes. A loop counts once per pass where its length
//! is known. What only the building of the graph shows fails its construction
//! (hgl-compiler#1997).

use easy_ext::ext;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use hgl_diagnostics::{Category, Diagnostics, Location};

use crate::hir::{
    Body, Callee, Case, Expr, ExprKind, Local, LocalId, Node, ServiceMember, Stmt, Value,
    ValueCategory, walk_block_nodes_if,
};
use crate::program::{DeclarationKind, InterfaceKind, LocalKind, Program};
use crate::services::kind_of;
use crate::types::{ConstantValue, Type};
use crate::values::{CaseLabels, ImmediateValues, Knows, judge_switch};
use crate::{codes, local_error};

/// A channel: its module and its declaration there.
type Id = (usize, usize);

/// Calls and member reads guaranteed on every path through a block.
#[derive(Default)]
struct Sites {
    channel_calls: BTreeMap<Id, Location>,
    reads: BTreeMap<Id, Location>,
}

/// Reports duplicate sites and reads without a possible call (SVC-13).
pub(crate) fn check(program: &Program, diagnostics: &mut Diagnostics) {
    for unit in &program.modules {
        for (declaration, body) in unit.declarations.iter().zip(&unit.bodies) {
            if declaration.kind == DeclarationKind::Adaptor
                && let Some(body) = body
            {
                count_body(program, &declaration.name, body, true, diagnostics);
            }
        }
    }
}

/// The channel sites of an adaptor's instances.
#[ext(ChannelSiteChecks)]
impl Program {
    /// Reports each second site of a channel in `body`, an instance of the
    /// generic adaptor `adaptor`: its generic arguments may write how many
    /// passes a loop has (SVC-13 item 2).
    pub fn check_channel_sites(
        &self,
        adaptor: (usize, usize),
        body: &Body,
        diagnostics: &mut Diagnostics,
    ) {
        let name = &self.modules[adaptor.0].declarations[adaptor.1].name;
        count_body(self, name, body, false, diagnostics);
    }

    /// CTRL-10, CTRL-15: read a guard using the same composed operand
    /// results as the site check. Wiring still evaluates the whole guard.
    pub fn composed_guard(
        &self,
        condition: &Expr,
        locals: &[Local],
        known: &[(LocalId, Rc<Expr>)],
    ) -> Option<bool> {
        let mut count = Count::new(self, locals, Purpose::Guard);
        count.known_locals.extend_from_slice(known);
        count
            .evaluated(condition, &mut Sites::default())
            .as_ref()
            .and_then(boolean)
    }

    /// SVC-13, CTRL-15: the channels called on every path, independently
    /// of how often each site runs. Lowering supplies its proof that a
    /// sequence has at least one pass, including known immutable bounds.
    pub fn guaranteed_channels(
        &self,
        body: &Body,
        has_pass: impl Fn(&Expr, &[(LocalId, Rc<Expr>)]) -> bool,
    ) -> BTreeSet<(usize, usize)> {
        let mut count = Count::new(self, &body.locals, Purpose::Presence(&has_pass));
        count
            .apart(&body.statements, None)
            .channel_calls
            .into_keys()
            .collect()
    }
}

fn count_body(
    program: &Program,
    adaptor: &str,
    body: &Body,
    declared: bool,
    diagnostics: &mut Diagnostics,
) {
    let mut count = Count::new(
        program,
        &body.locals,
        Purpose::Check {
            adaptor,
            diagnostics,
        },
    );
    count.declared = declared;
    // SVC-13, SVC-40: a definite member read needs a possible call.
    // Wiring decides when an ordinary choice is still open here.
    for (channel, at) in count.apart(&body.statements, None).reads {
        if !count.possible.contains(&channel) {
            let name = count.name(channel);
            count.report(
                channel,
                at,
                None,
                format!("`{adaptor}` reads a member of `{name}` without a composed call"),
            );
        }
    }
}

/// Planning reuses branch selection without repeating diagnostics.
enum Purpose<'a> {
    Check {
        adaptor: &'a str,
        diagnostics: &'a mut Diagnostics,
    },
    Guard,
    Presence(&'a HasPass<'a>),
}

type HasPass<'a> = dyn Fn(&Expr, &[(LocalId, Rc<Expr>)]) -> bool + 'a;

/// One adaptor's body, being counted.
struct Count<'a> {
    program: &'a Program,
    purpose: Purpose<'a>,
    /// A generic declaration may rely on distinct labels in valid instances.
    declared: bool,
    locals: &'a [Local],
    /// Ordinary `let` values computed from this body's typed statements.
    /// The constant reader shares these values through `Rc`.
    known_locals: Vec<(LocalId, Rc<Expr>)>,
    /// The channels reported in the innermost loop body being counted, or
    /// else in the adaptor's.
    reported: BTreeSet<Id>,
    /// SVC-13: a hoisted member is read where the callback captures it.
    captures: HashMap<LocalId, Id>,
    /// Includes calls on paths that wiring may still select.
    possible: BTreeSet<Id>,
}

impl<'a> Count<'a> {
    fn new(program: &'a Program, locals: &'a [Local], purpose: Purpose<'a>) -> Self {
        Self {
            program,
            purpose,
            declared: false,
            locals,
            known_locals: Vec::new(),
            reported: BTreeSet::new(),
            captures: HashMap::new(),
            possible: BTreeSet::new(),
        }
    }

    /// UNIT-12: a case's statements bind in the surrounding block.
    fn statements(&mut self, statements: &[Stmt], sites: &mut Sites) {
        walk_block_nodes_if(statements, None, &mut |node| self.node(node, sites));
    }

    /// Adds the sites of `statements` and `tail` to `sites`, those that
    /// come before them.
    fn block(&mut self, statements: &[Stmt], tail: Option<&Expr>, sites: &mut Sites) {
        let before = self.known_locals.len();
        walk_block_nodes_if(statements, tail, &mut |node| self.node(node, sites));
        self.known_locals.truncate(before);
    }

    fn expression(&mut self, value: &Expr, sites: &mut Sites) {
        self.block(&[], Some(value), sites);
    }

    /// CTRL-10: read the result after visiting its declarations, while
    /// their bindings are still visible to the bounded constant reader.
    fn evaluated(&mut self, value: &Expr, sites: &mut Sites) -> Option<Expr> {
        if let Some((stop, left, right)) = ordinary_link(value) {
            return self.logical(stop, left, right, sites);
        }
        let before = self.known_locals.len();
        let result = match &value.kind {
            ExprKind::Block {
                statements, value, ..
            } => {
                self.statements(statements, sites);
                value
                    .as_deref()
                    .and_then(|tail| self.evaluated(tail, sites))
            }
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } if condition.category != ValueCategory::Connection => {
                self.branch(condition, then, otherwise.as_deref(), sites)
            }
            _ => {
                let mut results = HashMap::new();
                walk_block_nodes_if(&[], Some(value), &mut |node| {
                    if let Node::Expression(part) = node
                        && (matches!(part.kind, ExprKind::Block { .. })
                            || matches!(&part.kind, ExprKind::If { condition, .. }
                                if condition.category != ValueCategory::Connection)
                            || ordinary_link(part).is_some())
                    {
                        // EXPR-7: keep selected entries for the projection
                        // reader, visiting each composed operand only once.
                        if let Some(result) = self.evaluated(part, sites) {
                            results.insert(std::ptr::from_ref(part), result);
                        }
                        return false;
                    }
                    self.node(node, sites)
                });
                crate::known_constants::composed_value(
                    self.program,
                    value,
                    &self.known_locals,
                    &results,
                )
            }
        };
        self.known_locals.truncate(before);
        result
    }

    /// EXPR-6, EXPR-20: an unknown prefix makes the right operand
    /// optional, but a decisive right operand still ends the chain.
    fn logical(
        &mut self,
        stop: bool,
        left: &Expr,
        right: &Expr,
        sites: &mut Sites,
    ) -> Option<Expr> {
        let left = self.evaluated(left, sites);
        match left.as_ref().and_then(boolean) {
            Some(value) if value == stop => left,
            Some(_) => self.evaluated(right, sites),
            None => self
                .evaluated(right, &mut Sites::default())
                .filter(|value| boolean(value) == Some(stop)),
        }
    }

    /// Adds the sites of `node`. True where the walk goes on inside it.
    fn node(&mut self, node: Node<'_>, sites: &mut Sites) -> bool {
        if let Node::Statement(statement) = node
            && let Some((local, value)) = statement.channel_capture(self.locals)
            && let ExprKind::ServiceMember { interface, .. } = value.kind
        {
            self.captures.insert(local, interface);
            return false;
        }
        match node {
            Node::Expression(value) => match &value.kind {
                ExprKind::ServiceMember {
                    interface,
                    member: ServiceMember::Status | ServiceMember::Error,
                    ..
                } if kind_of(self.program, *interface) == Some(InterfaceKind::Channel) => {
                    sites.reads.entry(*interface).or_insert(value.at);
                    true
                }
                ExprKind::StaticCallable(callee) => {
                    self.capture_reads(callee, sites);
                    true
                }
                ExprKind::Call { callee, .. } => {
                    self.capture_reads(callee, sites);
                    self.site(callee, value.at, sites);
                    true
                }
                ExprKind::If {
                    condition,
                    then,
                    otherwise,
                    ..
                } if condition.category != ValueCategory::Connection => {
                    self.branch(condition, then, otherwise.as_deref(), sites);
                    false
                }
                ExprKind::ListComprehension {
                    sequence, entry, ..
                } => {
                    self.expression(sequence, sites);
                    self.passes(sequence, &[], Some(entry), sites);
                    false
                }
                _ => {
                    if let Some((stop, left, right)) = ordinary_link(value) {
                        self.logical(stop, left, right, sites);
                        return false;
                    }
                    true
                }
            },
            Node::Statement(Stmt::Declare {
                local,
                value: Some(value),
            }) => {
                // EXPR-3: only an immutable ordinary binding keeps its
                // initializer's value.
                let binding = &self.locals[*local];
                if binding.kind != LocalKind::Let || binding.category != ValueCategory::Value {
                    return true;
                }
                if let Some(value) = self.evaluated(value, sites) {
                    self.known_locals.push((*local, Rc::new(value)));
                }
                false
            }
            Node::Statement(Stmt::Switch {
                selector,
                cases,
                default,
                ..
            }) if selector.category != ValueCategory::Connection => {
                self.switch(selector, cases, default.as_deref(), sites);
                false
            }
            Node::Statement(Stmt::For { sequence, body, .. }) => {
                self.expression(sequence, sites);
                self.passes(sequence, body, None, sites);
                false
            }
            Node::Statement(Stmt::While {
                condition: Some(condition),
                body,
                ..
            }) => {
                // CTRL-15, SVC-13 item 2: the first test always runs.
                // Only a known true test guarantees a first pass. Further
                // passes are counted when the graph is built.
                match self.evaluated(condition, sites).as_ref().and_then(boolean) {
                    Some(true) => self.block(body, None, sites),
                    Some(false) => {}
                    None => self.possible_calls(body, None),
                }
                false
            }
            Node::Statement(_) => true,
        }
    }

    /// CTRL-1, CTRL-13: a known choice composes just that arm. Otherwise
    /// only sites common to both arms are guaranteed.
    fn branch(
        &mut self,
        condition: &Expr,
        then: &Expr,
        otherwise: Option<&Expr>,
        sites: &mut Sites,
    ) -> Option<Expr> {
        if let Some(taken) = self.evaluated(condition, sites).as_ref().and_then(boolean) {
            let selected = if taken { then } else { otherwise? };
            self.evaluated(selected, sites)
        } else {
            let then = self.apart(&[], Some(then));
            let otherwise = self.apart(&[], otherwise);
            self.selected([then, otherwise], sites);
            None
        }
    }

    /// CTRL-15, SVC-13 item 2: exclude impossible cases before counting
    /// even within a branch, since that count can itself report a duplicate.
    fn switch(
        &mut self,
        selector: &Expr,
        cases: &[Case],
        default: Option<&[Stmt]>,
        sites: &mut Sites,
    ) {
        let known = self
            .evaluated(selector, sites)
            .and_then(ImmediateValues::as_selector);
        let knows = if self.declared {
            Knows::Declaration
        } else {
            Knows::Instance
        };
        let mut possible = Vec::new();
        for case in cases {
            // CTRL-6: use the cached label. Only an instance can settle
            // generic labels. An opaque candidate remains a possible match.
            if let Some(value) = &known
                && let Some(label) = case.resolved_label(self.program, knows)
            {
                if *value == label {
                    self.statements(&case.body, sites);
                    return;
                }
                continue;
            }
            possible.push(case.body.as_slice());
        }

        // CTRL-6: only uncovered values can reach the default or go unmatched.
        if !judge_switch(self.program, selector, cases, knows)
            .coverage
            .may_cover()
        {
            possible.push(default.unwrap_or_default());
        }
        // UNIT-12, CTRL-11: each let has just one declaration. Its binding
        // is definite only if that case is the sole possible path.
        if let [body] = possible.as_slice() {
            self.statements(body, sites);
            return;
        }
        let branches: Vec<_> = possible
            .into_iter()
            .map(|body| self.apart(body, None))
            .collect();
        self.selected(branches, sites);
    }

    /// The sites of what is composed or not by itself.
    fn apart(&mut self, statements: &[Stmt], tail: Option<&Expr>) -> Sites {
        let mut sites = Sites::default();
        self.block(statements, tail, &mut sites);
        sites
    }

    /// Adds what every one of `branches` calls: one of them is composed,
    /// and which is known when the graph is built.
    fn selected(&mut self, branches: impl IntoIterator<Item = Sites>, sites: &mut Sites) {
        let mut branches = branches.into_iter();
        let mut all = branches.next().unwrap_or_default();
        for branch in branches {
            all.channel_calls
                .retain(|channel, _| branch.channel_calls.contains_key(channel));
            all.reads
                .retain(|channel, _| branch.reads.contains_key(channel));
        }
        sites.reads.extend(all.reads);
        for (channel, at) in all.channel_calls {
            self.add(channel, at, sites);
        }
    }

    /// Adds the sites of a loop's body, "one for each pass the loop is
    /// unrolled to". A loop whose number of passes is not written here is
    /// counted when it is unrolled.
    fn passes(
        &mut self,
        sequence: &Expr,
        statements: &[Stmt],
        tail: Option<&Expr>,
        sites: &mut Sites,
    ) {
        let adaptor = match &self.purpose {
            Purpose::Guard => return,
            Purpose::Presence(has_pass) => {
                if has_pass(sequence, &self.known_locals) {
                    self.block(statements, tail, sites);
                }
                return;
            }
            Purpose::Check { adaptor, .. } => *adaptor,
        };
        let Some(passes) = passes(sequence) else {
            self.possible_calls(statements, tail);
            return;
        };
        if passes <= 0 {
            return;
        }
        // ERR-9: a body that calls one twice says so once. What it says of
        // one channel says nothing of another.
        let around = std::mem::take(&mut self.reported);
        let body = self.apart(statements, tail);
        let within = std::mem::replace(&mut self.reported, around);
        self.reported.extend(&within);
        sites.reads.extend(body.reads);
        for (channel, at) in body.channel_calls {
            if passes > 1
                && !within.contains(&channel)
                && !sites.channel_calls.contains_key(&channel)
            {
                let name = self.name(channel);
                self.report(
                    channel,
                    at,
                    None,
                    format!(
                        "this loop calls the channel `{name}` {passes} times, and `{adaptor}` calls it \
                         at one place"
                    ),
                );
            }
            self.add(channel, at, sites);
        }
    }

    /// An uncertain loop may execute, but guarantees neither calls nor reads.
    fn possible_calls(&mut self, statements: &[Stmt], tail: Option<&Expr>) {
        if matches!(self.purpose, Purpose::Check { .. }) {
            walk_block_nodes_if(statements, tail, &mut |node| {
                if let Node::Expression(value) = node
                    && let ExprKind::Call { callee, .. } = &value.kind
                    && let Some(channel) = self.channel(callee)
                {
                    self.possible.insert(channel);
                }
                true
            });
        }
    }

    /// FN-17, SVC-13: selection may discard the entire callback.
    fn capture_reads(&self, callee: &Callee, sites: &mut Sites) {
        if let Callee::Anonymous(function) = callee {
            for local in &function.captures {
                if let Some(&channel) = self.captures.get(local) {
                    // Several callbacks can share a single hoisted binding.
                    sites.reads.entry(channel).or_insert(function.at);
                }
            }
        }
    }

    fn channel(&self, callee: &Callee) -> Option<Id> {
        let Callee::Function {
            module,
            declaration,
            ..
        } = callee
        else {
            return None;
        };
        let id = (*module, *declaration);
        (kind_of(self.program, id) == Some(InterfaceKind::Channel)).then_some(id)
    }

    /// Adds the call of `callee` at `at`, where it is a channel's.
    fn site(&mut self, callee: &Callee, at: Location, sites: &mut Sites) {
        if let Some(channel) = self.channel(callee) {
            self.possible.insert(channel);
            self.add(channel, at, sites);
        }
    }

    /// Adds one site of `channel`, and reports a second.
    fn add(&mut self, channel: Id, at: Location, sites: &mut Sites) {
        let Some(&first) = sites.channel_calls.get(&channel) else {
            sites.channel_calls.insert(channel, at);
            return;
        };
        let Purpose::Check { adaptor, .. } = &self.purpose else {
            return;
        };
        let name = self.name(channel);
        let message = format!(
            "`{adaptor}` calls the channel `{name}` at a second place, and calls it at one"
        );
        self.report(channel, at, Some(first), message);
    }

    fn name(&self, (module, declaration): Id) -> String {
        self.program.modules[module].declarations[declaration]
            .name
            .clone()
    }

    fn report(&mut self, channel: Id, at: Location, first: Option<Location>, message: String) {
        self.reported.insert(channel);
        let report = local_error(
            Category::Type,
            codes::local::CHANNEL_CALL,
            at,
            message,
            "SVC-13",
        );
        let Purpose::Check { diagnostics, .. } = &mut self.purpose else {
            return;
        };
        diagnostics.emit(match first {
            Some(first) => report
                .with_related(first, "first called here")
                .with_note("two branches of one `if` or `switch` over a connection are two places"),
            None => report,
        });
    }
}

/// EXPR-6: only an ordinary link short-circuits. A connection composes
/// both inputs, including when the left operand is a literal.
fn ordinary_link(value: &Expr) -> Option<(bool, &Expr, &Expr)> {
    if value.category == ValueCategory::Value
        && let ExprKind::Binary {
            operator,
            left,
            right,
            ..
        } = &value.kind
    {
        return Some((crate::constant::skipping(*operator)?, left, right));
    }
    None
}

fn boolean(value: &Expr) -> Option<bool> {
    match value.kind {
        ExprKind::Literal(Value::Bool(value)) => Some(value),
        _ => None,
    }
}

/// How many passes a loop over `sequence` is unrolled to, where that is
/// written: a range of two literals, or a list of a fixed size.
fn passes(sequence: &Expr) -> Option<i64> {
    let literal = |bound: &Expr| match bound.kind {
        ExprKind::Literal(Value::Int(value)) => Some(value),
        _ => None,
    };
    if let ExprKind::Range { lower, upper } = &sequence.kind {
        return Some(literal(upper)?.saturating_sub(literal(lower)?));
    }
    match &sequence.ty {
        Type::List {
            size: Some(size), ..
        } => match size.value {
            ConstantValue::Int(size) => Some(size),
            _ => None,
        },
        _ => None,
    }
}
