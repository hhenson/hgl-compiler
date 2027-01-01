//! What a program does with a buffer pool (TIME-13).
//!
//! ```text
//! typed bodies, constants, defaults and binds --[check]--> each use of a
//!                                                          pool that none may be
//! ```
//!
//! A pool is a capability (TIME-8), and the typing pass holds it to that
//! rule as it does a clock. This pass asks what TIME-13 adds, of the typed
//! program, where a call has the function it selected and a place its type:
//!
//! * what a constant, an option's default or a `bind` gives a place of the
//!   type `BufferPool` ([`Check::root`]), and that the pool it makes has
//!   admitted settings (core's CAP-9, item 5);
//! * that a pool is used by a constant's name in the hooks of a node alone,
//!   and there, as an injected one is, for a property, for a `let`, or for a
//!   parameter of its type ([`Check::node`]).
//!
//! What the typing pass reads and drops is asked the same: the operand of a
//! `type(...)`, which it keeps for this pass ([`Check::cold`]), and the
//! constants of a type and of a `requires`, read here from the body tree
//! ([`Check::settled`]). A branch that a generic declaration leaves to its
//! instances is asked of each of those.

use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Category, Code, Diagnostics, Location};

use crate::body::terms::{Head, Primitive, ReadMode, Term, TypeConstructor, Use};
use crate::body::{OwnerId, Slot, walk};
use crate::expected_calls::evaluated_argument;
use crate::hir::{
    Argument, Bind, Body, Callee, Expr, ExprKind, Local, Node, Stmt, Value, walk_block_nodes_if,
};
use crate::instance_set::Instance;
use crate::known_constants::Outcome;
use crate::program::{Binding, Declaration, DeclarationKind, LocalKind, Program, Role};
use crate::program_tables::Cold;
use crate::services::signature_of;
use crate::types::{Detail, Type};
use crate::{MAKE_BUFFER_POOL, codes, error};

/// Reports each use of a buffer pool that TIME-13 does not admit. Nothing is
/// asked where core declares no `BufferPool`.
pub(crate) fn check(program: &Program, diagnostics: &mut Diagnostics) {
    let Some(pool) = program.buffer_pool_type() else {
        return;
    };
    let mut check = Check {
        program,
        pool,
        reported: diagnostics
            .as_slice()
            .iter()
            .filter(|found| found.code == Code::Catalogued(codes::CAPABILITY_AS_VALUE))
            .flat_map(|found| {
                // An instance's fault is said at the call that makes it, and
                // where it is in the instance's body (GEN-7p).
                let related = found.related.iter().map(|related| related.location);
                std::iter::once(found.primary).chain(related)
            })
            .collect(),
        locals: HashSet::new(),
        diagnostics,
    };
    let mut places = HashMap::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (index, declaration) in unit.declarations.iter().enumerate() {
            if let Some(Some(value)) = unit.constants.get(index) {
                // One of another type, `any` among them, holds no pool.
                let pool = matches!(
                    unit.details.get(index),
                    Some(Detail::Constant(ty)) if *ty == check.pool
                );
                if pool {
                    check.root(&value.value, &value.locals, Given::Constant);
                } else {
                    check.values(&value.value, &value.locals, Place::Elsewhere);
                }
            }
            let adaptor = matches!(
                declaration.kind,
                DeclarationKind::Adaptor
                    | DeclarationKind::NativeAdaptor
                    | DeclarationKind::NativeAdaptorImplementation
            );
            let defaults = unit.defaults.get(index).into_iter().flatten();
            for (parameter, default) in defaults.enumerate() {
                let Some(default) = default else {
                    continue;
                };
                if adaptor && check.option((module, index), Some(parameter)) {
                    check.root(&default.value, &default.locals, Given::Default);
                } else {
                    check.values(&default.value, &default.locals, Place::Elsewhere);
                }
            }
            let place = place_of(program, declaration);
            if let Some(owner) = declaration.owner {
                places.insert(owner, place);
            }
            if let Some(Some(body)) = unit.bodies.get(index) {
                check.body(body, place);
            }
            if let Some(lines) = unit.expectations.get(index) {
                check.body(&lines.as_body(), place);
            }
        }
        let others = unit.test_bodies.iter().chain(&unit.bind_bodies);
        for body in others.flatten().chain(&unit.store_body) {
            check.body(body, Place::Elsewhere);
        }
        if let Some(run) = &unit.run_body {
            check.values(&run.call, &run.locals, Place::Elsewhere);
        }
        for direct in &unit.direct_anonymous {
            // A body whose call has no callee to hold it. Its locals are not
            // kept, and a pool among them is what the call was given.
            check.block(&direct.statements, None, &[], Place::ValueFunction);
        }
    }
    for instance in program.instances().instances() {
        check.instance(instance, &places);
    }
    for operand in program.take_cold_pools() {
        check.cold(&operand, &places);
    }
    check.settled();
}

/// Where the body of `declaration` stands, outside its hooks.
fn place_of(program: &Program, declaration: &Declaration) -> Place {
    match declaration.kind.role() {
        Some(Role::Value) => Place::ValueFunction,
        _ if crate::phases::is_source(program, declaration) => Place::Source,
        _ => Place::Elsewhere,
    }
}

/// Where a pool is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// A hook of a node: "A node uses such a constant in its hooks".
    Hook,
    /// The body of a value function, which "uses only a pool that it is
    /// given, and none by a constant's name".
    ValueFunction,
    /// A source, whose own hooks use none either.
    Source,
    /// Anywhere else: a constant's expression, the body of a graph or of an
    /// adaptor, a node's declarations, a statement of an application or a
    /// test.
    Elsewhere,
}

/// What gives a place of a pool's type its value (TIME-13, condition 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Given {
    /// A constant (UNIT-13).
    Constant,
    /// An option's default (UNIT-8).
    Default,
    /// An option in a `bind` (SVC-11).
    Bind,
}

struct Check<'a> {
    program: &'a Program,
    /// The type `BufferPool`.
    pool: Type,
    /// Where a capability is said to be retained, by the typing pass and then
    /// by this one (ERR-9: one report for one fault).
    reported: HashSet<Location>,
    /// Where each local that is a pool is declared, of the bodies checked.
    locals: HashSet<Location>,
    diagnostics: &'a mut Diagnostics,
}

impl Check<'_> {
    fn body(&mut self, body: &Body, place: Place) {
        self.block(&body.statements, None, &body.locals, place);
    }

    fn values(&mut self, value: &Expr, locals: &[Local], place: Place) {
        self.block(&[], Some(value), locals, place);
    }

    /// Checks the body of a concrete instance, which holds the branches its
    /// declaration leaves to its arguments (GEN-7). One made with a pool for
    /// a type that its declaration does not write so is left out: the call
    /// that gives it one is what is reported (ERR-9).
    fn instance(&mut self, instance: &Instance, places: &HashMap<OwnerId, Place>) {
        let (module, declaration) = instance.key().declaration;
        let Some(declared) = signature_of(self.program, (module, declaration)) else {
            return;
        };
        let given = |ty: &Type| ty.any_part(&|part| *part == self.pool, &|_| false);
        let made = instance.signature();
        let mut pairs = made.parameters.iter().zip(&declared.parameters);
        if pairs.any(|(made, declared)| made.ty != declared.ty && given(&made.ty))
            || (made.result != declared.result && made.result.as_ref().is_some_and(given))
        {
            return;
        }
        let place = self.program.modules[module].declarations[declaration]
            .owner
            .and_then(|owner| places.get(&owner));
        let place = place.copied().unwrap_or(Place::Elsewhere);
        self.body(instance.body(), place);
        if let Some(lines) = instance.expectations() {
            self.body(&lines.as_body(), place);
        }
    }

    /// Checks the operand of a `type(...)`, where the query stands: in a
    /// hook, in an anonymous function, or in what its owner is.
    fn cold(&mut self, operand: &Cold, places: &HashMap<OwnerId, Place>) {
        let (owner, query) = operand.query;
        let body = self.program.body_tree.owner(owner);
        let around = places.get(&owner).copied().unwrap_or(Place::Elsewhere);
        let place = body
            .parents
            .ancestors(query.term)
            .find_map(|above| match body.term(above.term) {
                Term::Lambda { .. } => Some(Place::ValueFunction),
                Term::Apply {
                    head: Head::Primitive(Primitive::Hook(_)),
                    ..
                } if around != Place::Source => Some(Place::Hook),
                _ => None,
            })
            .unwrap_or(around);
        self.values(&operand.value, &operand.locals, place);
    }

    /// Reports each pool named in what is settled before a run: a list's or
    /// a window's size (TYPE-10, TYPE-11), and a `requires` (GEN-3). No hook
    /// holds one, wherever it is written.
    fn settled(&mut self) {
        let store = &self.program.body_tree;
        for (owner, body) in (0..).map(OwnerId).zip(&store.owners) {
            let mut settled: Vec<Use> = body
                .roots
                .iter()
                .filter(|(slot, _)| *slot == Slot::Requires)
                .map(|(_, root)| *root)
                .collect();
            for reached in walk::reached(body, walk::roots(body)) {
                if let Term::Apply {
                    head:
                        Head::Primitive(Primitive::Type(
                            TypeConstructor::List | TypeConstructor::RollingWindow,
                        )),
                    inputs,
                } = body.term(reached.term)
                {
                    let sizes = inputs.iter().filter(|input| input.mode != ReadMode::Type);
                    settled.extend(sizes.map(|input| input.value));
                }
            }
            for used in settled
                .into_iter()
                .flat_map(|root| walk::references(body, root))
            {
                let local = match self.program.binding_of(owner, used) {
                    Some(Binding::Local { at, .. }) => self.locals.contains(at),
                    _ => false,
                };
                if !local && !self.program.names_pool(owner, used, &self.pool) {
                    continue;
                }
                let file = store.files[body.key.file as usize].file;
                let at = Location::new(file, body.origin(used.at).span);
                self.report(
                    at,
                    format!(
                        "`{}` is of a buffer pool, which has nothing to read before its run",
                        walk::text(body, used)
                    ),
                    "a size in a type and a `requires` are settled as the program is checked",
                );
            }
        }
    }

    /// Checks `statements` and `tail`, whose locals are `locals`.
    fn block(&mut self, statements: &[Stmt], tail: Option<&Expr>, locals: &[Local], place: Place) {
        let pools = locals.iter().filter(|local| self.is_pool(&local.ty));
        let pools: Vec<_> = pools.map(|local| local.at).collect();
        self.locals.extend(pools);
        // The expressions met in a place that takes a pool, by their address
        // in the tree: a parent is walked before its children.
        let mut taken = HashSet::new();
        walk_block_nodes_if(statements, tail, &mut |node| {
            self.node(node, locals, place, &mut taken)
        });
    }

    /// Checks `node`, and notes in `taken` each expression in it whose place
    /// takes a pool. True where the walk goes on inside it.
    fn node(
        &mut self,
        node: Node<'_>,
        locals: &[Local],
        place: Place,
        taken: &mut HashSet<*const Expr>,
    ) -> bool {
        let value = match node {
            Node::Statement(Stmt::Hook {
                condition, body, ..
            }) => {
                let place = match place {
                    Place::Source => Place::Source,
                    _ => Place::Hook,
                };
                self.block(body, condition.as_ref(), locals, place);
                return false;
            }
            Node::Statement(Stmt::Bind(bind)) => {
                self.bind(bind, locals);
                return false;
            }
            // "binds the pool to a `let`"
            Node::Statement(Stmt::Declare {
                local,
                value: Some(value),
            }) => {
                // One of the type `any` would keep the pool as any value.
                if locals.get(*local).is_some_and(|local| {
                    local.kind == LocalKind::Let
                        && (local.ty == self.pool || local.ty == Type::Unknown)
                }) {
                    taken.insert(std::ptr::from_ref(value));
                }
                return true;
            }
            Node::Statement(_) => return true,
            Node::Expression(value) => value,
        };
        let admitted = taken.contains(&std::ptr::from_ref(value));
        match &value.kind {
            // "it reads a property"
            ExprKind::Field { base, .. } => {
                taken.insert(std::ptr::from_ref(&**base));
            }
            ExprKind::Call {
                callee, arguments, ..
            } => {
                if self.makes_pool(callee) {
                    self.made(value.at);
                    return false;
                }
                // An instance that keeps the pool it is given is reported
                // at its call, and its argument is that fault (ERR-9).
                let told = self.reported.contains(&value.at);
                // "gives it to a parameter of its type"
                for argument in arguments {
                    if told || self.takes_pool(callee, argument) {
                        taken.insert(std::ptr::from_ref(&argument.value));
                    }
                }
                self.anonymous(callee);
            }
            // Given as a function, it is called by what takes it (FN-17).
            ExprKind::StaticCallable(callee) if self.makes_pool(callee) => self.made(value.at),
            ExprKind::StaticCallable(callee) => self.anonymous(callee),
            _ if !self.is_pool(&value.ty) => {}
            ExprKind::Constant {
                module,
                declaration,
            } => {
                let name = self.program.modules[*module].declarations[*declaration]
                    .name
                    .clone();
                self.used(value.at, &name, true, admitted, place);
            }
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                if let Some(local) = locals.get(*local) {
                    self.used(value.at, &local.name, false, admitted, place);
                }
            }
            // A block and an `if` hand their value on to what takes it.
            kind if admitted => {
                for branch in kind.branch_values().into_iter().flatten() {
                    taken.insert(std::ptr::from_ref(branch));
                }
            }
            _ => {}
        }
        true
    }

    /// Checks the body of `callee`, where it is an anonymous function.
    fn anonymous(&mut self, callee: &Callee) {
        if let Callee::Anonymous(function) = callee {
            let place = if function.template.value {
                Place::ValueFunction
            } else {
                Place::Elsewhere
            };
            self.body(&function.body, place);
        }
    }

    /// Reports core's `make_buffer_pool` at `at`, where it gives no constant
    /// and no option.
    fn made(&mut self, at: Location) {
        self.report(
            at,
            format!(
                "`{MAKE_BUFFER_POOL}` makes a buffer pool, and is called only as what a constant \
                 or an adaptor's option of the type `{}` is given",
                self.pool
            ),
            "an option is given one by its default or in a `bind`",
        );
    }

    /// True for `BufferPool`, and for the `BufferPool?` of an option.
    fn is_pool(&self, ty: &Type) -> bool {
        ty.is_or_admits(&self.pool)
    }

    /// True where the parameter `index` of the adaptor `adaptor` is written
    /// with the type `BufferPool` or `BufferPool?`.
    fn option(&self, adaptor: (usize, usize), index: Option<usize>) -> bool {
        signature_of(self.program, adaptor)
            .zip(index)
            .and_then(|(signature, index)| signature.parameters.get(index))
            .is_some_and(|option| self.is_pool(&option.ty))
    }

    /// Reports the pool `name`, read at `at`, unless `place` uses it so.
    /// `constant` is true for the name of a constant, and `admitted` where
    /// what holds it takes a pool.
    fn used(&mut self, at: Location, name: &str, constant: bool, admitted: bool, place: Place) {
        let within = match place {
            Place::Hook => true,
            Place::ValueFunction => !constant,
            Place::Source | Place::Elsewhere => false,
        };
        if within && admitted {
            return;
        }
        if within {
            self.report(
                at,
                format!(
                    "`{name}` is a buffer pool, and is read for a property, bound to a `let`, \
                     or given to a parameter of the type `{}`",
                    self.pool
                ),
                "a parameter that takes any type takes no pool",
            );
        } else {
            self.report(
                at,
                format!(
                    "`{name}` is a buffer pool, and is used only in the hooks of a node that is \
                     no source"
                ),
                "a node gives it from there to a value function, as an argument",
            );
        }
    }

    /// Checks the options `bind` gives, each what a pool's place is given
    /// where its type is one, and the other values it holds.
    fn bind(&mut self, bind: &Bind, locals: &[Local]) {
        let bounds = bind.max_pending.iter().chain(&bind.max_status_pending);
        for value in bounds.chain(&bind.path) {
            self.values(value, locals, Place::Elsewhere);
        }
        let ExprKind::Call { arguments, .. } = &bind.call.kind else {
            return self.values(&bind.call, locals, Place::Elsewhere);
        };
        for argument in arguments {
            if self.option(bind.adaptor, argument.parameter) {
                self.root(&argument.value, locals, Given::Bind);
            } else {
                self.values(&argument.value, locals, Place::Elsewhere);
            }
        }
    }

    /// Checks `value`, which a constant, a default or a `bind` gives. Of a
    /// pool, it "is a call of `make_buffer_pool`, the name of a constant that
    /// is a pool, or, for an option of the type `BufferPool?`, `null`".
    fn root(&mut self, value: &Expr, locals: &[Local], given: Given) {
        if value.ty != self.pool {
            // A null, or what is no pool at all, which is reported.
            self.values(value, locals, Place::Elsewhere);
            return;
        }
        match &value.kind {
            ExprKind::Constant { .. } | ExprKind::Unread => {}
            ExprKind::Call {
                callee, arguments, ..
            } if self.makes_pool(callee) => {
                for argument in arguments {
                    self.values(&argument.value, locals, Place::Elsewhere);
                }
                self.settings(callee, arguments, value.at, given);
            }
            _ => {
                let null = if given == Given::Constant {
                    ""
                } else {
                    ", or, for the type `BufferPool?`, `null`"
                };
                self.report(
                    value.at,
                    format!(
                        "what gives a buffer pool here is a call of `{MAKE_BUFFER_POOL}` or the \
                         name of a constant that is a pool{null}"
                    ),
                    "nothing chooses between two pools as a program runs",
                );
            }
        }
    }

    /// Reports the pool that a call of core's `make_buffer_pool` makes with
    /// `arguments`, where its settings are known and fail the call: core's
    /// CAP-9, item 5, "A `buffer_size` below 1, a mark below zero, and a low
    /// mark above the high one". One left out has the default core declares.
    fn settings(&mut self, callee: &Callee, arguments: &[Argument], at: Location, given: Given) {
        let Some((module, declaration)) = callee.declaration() else {
            return;
        };
        let Some(signature) = signature_of(self.program, (module, declaration)) else {
            return;
        };
        let defaults = &self.program.modules[module].defaults[declaration];
        let read = |name: &str| {
            let index = signature
                .parameters
                .iter()
                .position(|parameter| parameter.name == name)?;
            let value = arguments
                .iter()
                .find(|argument| argument.parameter == Some(index))
                .map(|argument| &argument.value)
                .or_else(|| Some(&defaults.get(index)?.as_ref()?.value))?;
            let Outcome::Value(value) = evaluated_argument(self.program, value) else {
                return None;
            };
            match value.kind {
                ExprKind::Literal(Value::Int(value)) => Some(value),
                _ => None,
            }
        };
        let [size, low, high] = ["buffer_size", "low_water_mark", "high_water_mark"].map(read);
        let fault = if size.is_some_and(|size| size < 1) {
            "a `buffer_size` is 1 or more".to_string()
        } else if low.is_some_and(|low| low < 0) || high.is_some_and(|high| high < 0) {
            "a mark is zero or more".to_string()
        } else if let (Some(low), Some(high)) = (low, high)
            && low > high
        {
            format!("the `low_water_mark`, {low}, is above the `high_water_mark`, {high}")
        } else {
            return;
        };
        let rule = match given {
            Given::Constant => "UNIT-13",
            Given::Default => "UNIT-8",
            Given::Bind => "ERR-9",
        };
        self.diagnostics.emit(
            error(
                Category::Type,
                codes::CONSTANT_FAILURE,
                at,
                format!("evaluating this call of `{MAKE_BUFFER_POOL}` fails: {fault}"),
                rule,
            )
            .with_note("the call fails with `numeric.out_of_range` (core's CAP-9)"),
        );
    }

    /// True where `callee` is core's `make_buffer_pool`.
    fn makes_pool(&self, callee: &Callee) -> bool {
        callee
            .declaration()
            .is_some_and(|callee| self.program.makes_buffer_pool(callee))
    }

    /// True where the parameter of `callee` that takes `argument` is written
    /// with the type `BufferPool`.
    fn takes_pool(&self, callee: &Callee, argument: &Argument) -> bool {
        let Some(index) = argument.parameter else {
            return false;
        };
        let ty = match callee {
            Callee::Anonymous(function) => function
                .template
                .parameters
                .get(index)
                .map(crate::types::FunctionParameter::ty),
            _ => callee
                .declaration()
                .and_then(|callee| signature_of(self.program, callee))
                .and_then(|signature| signature.parameters.get(index))
                .map(|parameter| &parameter.ty),
        };
        ty == Some(&self.pool)
    }

    fn report(&mut self, at: Location, message: String, note: &str) {
        if self.reported.insert(at) {
            self.diagnostics.emit(
                error(
                    Category::Injectable,
                    codes::CAPABILITY_AS_VALUE,
                    at,
                    message,
                    "TIME-13",
                )
                .with_note(note),
            );
        }
    }
}
