//! The body of a node and of a source: what each declares, its hooks,
//! what a `when` header subscribes to and admits, a hook's reads of its
//! temporal inputs, and what the node publishes (FN-2, SOURCE-1, TIME-1,
//! TIME-3, TIME-5, TIME-7). Part of the typing pass ([`super`]).

use crate::near_names::among_names;
use std::collections::HashMap;

use super::read_state::Step;
use super::written::OperandUses;
use super::{SourceUse, Written};
use crate::body::{
    Slot, Term, TokenSite,
    terms::{Head, Hook as BodyHook, Operand, Policy, Primitive, Role},
    walk,
};
use crate::declared::{same_type, substitute_within};
use crate::layout_queries::LayoutChecks;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use easy_ext::ext;
use hgl_diagnostics::{Category, Location};

use super::arguments::endpoint_argument;
use super::control::ValueUse;
use super::fit::{open, whole};
use super::modes::{Initializer, Modes};
use super::operands::ungrouped;
use super::symbols::symbol_span;
use super::{Fact, Typer, children, invalidated};
use crate::RUN_CONFIG;
use crate::hir::{
    self, Body, ConfigEntry, EndpointOperation, Expr, ExprKind, Hook, LocalId, Publication, Stmt,
    Value, ValueCategory,
};
use crate::program::{Binding, Injectable, LocalKind};
use crate::types::{Argument, ConstantValue, Detail, Scalar, Type};
use crate::{codes, error, warning};

impl<'a> Typer<'a> {
    /// The body of a node: its declarations and then its hooks (FN-2).
    /// A statement that is neither has been reported by `phases`, and
    /// is not read.
    pub(super) fn node_body(mut self) -> Option<Body> {
        let block = self
            .env
            .declaration
            .source_root(self.env.program, Slot::Body)
            .filter(SourceUse::block)?;
        let mut statements = Vec::new();
        for statement in block.statements() {
            // Each declaration and hook has its own allowance of rereads
            // (`Typer::begin_construct`).
            self.begin_construct(statement.site());
            match statement.term() {
                Term::Bind { binder } if matches!(binder.policy, Policy::State | Policy::Cache) => {
                    // TIME-5: "State initializers cannot read current
                    // temporal inputs." TIME-1: nor can a cache's.
                    let initializer = if binder.policy == Policy::State {
                        Initializer::State
                    } else {
                        Initializer::Cache
                    };
                    statements.push(self.read_initializer(&statement, Some(initializer)));
                }
                Term::Apply {
                    head: Head::Primitive(Primitive::Capability),
                    ..
                } => statements.extend(self.inject(&statement)),
                Term::Apply {
                    head: Head::Primitive(Primitive::Hook(_)),
                    ..
                } => {
                    statements.push(self.hook(&statement));
                }
                _ => statements.push(self.unread(&statement)),
            }
        }
        // TIME-3: `modified([])` subscribes to no input: the node's
        // scheduler or alarm is then what wakes the handler. "Where the
        // node injects neither, or uses the one it injects neither in
        // `start` nor in a handler whose header subscribes to an input
        // and has no `scheduled()` alone or as a top-level conjunct,
        // nothing wakes the handler of an empty selection: that handler
        // is dormant, and the selector is warned of
        // (`node.no_activation`, ERR-10) ... A node that has a dormant
        // handler by design acknowledges the warning."
        if !self.flow.driven() && !self.acknowledges(codes::NODE_NO_ACTIVATION) {
            for selector in self.flow.take_undriven() {
                self.results.diagnostics.emit(
                    warning(
                        Category::Phase,
                        codes::NODE_NO_ACTIVATION,
                        selector,
                        format!(
                            "`modified([])` subscribes to no input, and nothing else wakes \
                             this handler of `{}`: it is dormant",
                            self.env.declaration.name
                        ),
                        "TIME-3",
                    )
                    .with_note(
                        "a scheduler or an alarm the node injects wakes it, used in `start`, \
                         `start { schedule(scheduler, delay) }`, or in a handler that an \
                         input's tick runs and that does not wait for `scheduled()`",
                    )
                    .with_note(
                        "a node with a handler that is dormant by design says so: \
                         `@suppress_warning(\"node.no_activation\")` before the function",
                    ),
                );
            }
        }
        self.plain_cycle_reads(&statements);
        // TIME-7, END-4: an instance may settle which positions overlap.
        if let (Some(out), Some(result)) = (self.flow.out(), &self.env.signature.result) {
            // Keep type arguments until the pass has identified the
            // declared endpoint. Value arguments already fix its shape.
            let (values, types): (Vec<_>, Vec<_>) = self
                .env
                .instance()
                .iter()
                .map(|(at, arg)| (*at, arg))
                .partition(|(_, arg)| matches!(arg, Argument::Constant(_)));
            let mut inputs = self.invalidation_inputs(&values);
            let held = self.held_entry_inputs(&inputs);
            inputs.extend(held);
            // TYPE-16, END-11: projected keys must share one pool across
            // invalidations, direct writes and delta updates.
            let keys = std::cell::RefCell::new(super::collection_constants::KeyPool::new(
                super::part_equalities::compare_constants,
            ));
            // One slot per concrete key throughout this handler analysis,
            // including both arms of a branch and repeated loop passes.
            let slots = std::cell::RefCell::new(HashMap::new());
            let node = invalidated::Node {
                key: &|ty, index| {
                    let written = self.index_source(index, None)?;
                    let mut keys = keys.borrow_mut();
                    keys.enter_pass(self.pass_keys(written, index)?);
                    let value = self.constant_key(written, ty, Some(index), &mut keys)?;
                    let slot = value.key().and_then(|key| {
                        let mut slots = slots.borrow_mut();
                        let next = i64::try_from(slots.len()).ok()?;
                        Some(*slots.entry(key).or_insert(next))
                    });
                    Some(super::list_extent::Key { value, slot })
                },
                fields: &|ty| self.env.program.field_types(ty),
                omission_removed: &|ty| super::omission_removed(self.env.program, ty).clone(),
                locals: self.flow.locals(),
                typed_lets: self.flow.typed_lets(),
                out,
                result,
                reference: self.env.signature.reference,
                inputs: &inputs,
                relay_matches: &|input, place| {
                    let input = if types.is_empty() {
                        input
                    } else {
                        substitute_within(&input, &types)
                    };
                    // TIME-7: an unresolved element may still match, but it
                    // cannot turn a list into an atomic list.
                    let may_match = |ty: &Type| same_type(&input, ty) != Some(false);
                    may_match(place)
                        || matches!(place, Type::Nullable(payload) if may_match(payload))
                },
                entry: &|read| self.entry_input(read, &inputs),
                constants: &self.delta_constants,
                position: &|of, index| match self.step(of, index) {
                    Some(Step::Position(position) | Step::DependentPosition(position)) => {
                        Some(position)
                    }
                    _ => None,
                },
                tuple_length: &|elements| {
                    super::pack_lengths::exact_tuple_length(self.env.program, elements)
                        .and_then(|count| i64::try_from(count).ok())
                },
            };
            for report in invalidated::writes_after_invalidate(node, &statements) {
                self.results.diagnostics.emit(report);
            }
        }
        Some(Body {
            locals: self.flow.take_locals(),
            statements,
        })
    }

    /// CTRL-16, GEN-17: each loop name over `arg_keys(Ps)` in the key
    /// `written`, with what it is in the pass that `index` was read in.
    /// The passes are over by now, and the source names the same binding in
    /// each. The expression holds the key of its own pass, as a literal.
    /// `None` where it does not say which key that is: the run then checks
    /// the write (TIME-7).
    fn pass_keys(
        &self,
        written: Written<'_>,
        index: &Expr,
    ) -> Option<Vec<(Location, ConstantValue)>> {
        let program = self.env.program;
        let mut keys: Vec<(Location, ConstantValue)> = Vec::new();
        for read in walk::references(written.body(), written.used) {
            let Some(Binding::Local {
                at: name,
                kind: LocalKind::PackIterationKey,
            }) = program.binding_of(written.owner, read)
            else {
                continue;
            };
            let at = program.operand_use(written.owner, read).at();
            let mut found = Vec::new();
            index.walk(&mut |part| {
                if part.at == at {
                    match &part.kind {
                        ExprKind::Literal(Value::Int(key)) => found.push(ConstantValue::Int(*key)),
                        ExprKind::Literal(Value::Str(key)) => {
                            found.push(ConstantValue::Str(key.clone()));
                        }
                        _ => {}
                    }
                }
            });
            let key = found.pop()?;
            // A loop inside the index has several keys at one place.
            if found.iter().any(|other| other.equals(&key) != Some(true)) {
                return None;
            }
            keys.push((*name, key));
        }
        Some(keys)
    }

    /// TIME-7, GEN-7q.5: keep ordinary type parameters symbolic throughout
    /// an input, including its children and nullable payload. Substitute
    /// value arguments and expand packs so list sizes and tuple positions
    /// agree with the instance's result (TYPE-10, GEN-10, EXPR-7).
    /// A heterogeneous argument pack has no common type here. Its selected
    /// entry supplies the type instead (FN-19).
    fn invalidation_inputs(&self, values: &[(Location, &Argument)]) -> HashMap<LocalId, Type> {
        let declared = self.env.inputs.arguments.as_ref().and_then(|_| {
            match self.env.module.details.get(self.env.declaration_index()?)? {
                Detail::Callable(signature) => Some(signature),
                _ => None,
            }
        });
        let signature = declared.unwrap_or(self.env.signature);
        self.temporal_inputs()
            .into_iter()
            .filter_map(|local| {
                let input = &self.env.signature.parameters[local];
                let parameter = signature
                    .parameters
                    .get(local)
                    .filter(|p| p.at == input.at)
                    .unwrap_or(input);
                if parameter.type_pack(&signature.generics).is_some() {
                    return None;
                }
                let ty = match self.env.inputs.type_packs {
                    Some(packs) if !packs.bindings().is_empty() => packs
                        .project(&parameter.ty, values)
                        .unwrap_or(Type::Unknown),
                    _ if !values.is_empty() => substitute_within(&parameter.ty, values),
                    _ => parameter.ty.clone(),
                };
                Some((local, ty))
            })
            .collect()
    }

    /// The declared type of the temporal input that `read`, a read of an entry of
    /// an argument pack, names (FN-19). `inputs` has the packs of one type.
    fn entry_input(&self, read: &Expr, inputs: &HashMap<LocalId, Type>) -> Option<Type> {
        self.pack_endpoint_selection(read)
            .and_then(|entry| inputs.get(&entry.pack).cloned())
            .or_else(|| self.packed_input(read))
    }

    /// TIME-7, FN-19: each `let` that holds a whole entry of a pack, with the
    /// type of that input. Once an instance fits the pack, no statement declares
    /// the `let` (`holds_fitted_entry`), so the pass is told of it here.
    fn held_entry_inputs(&self, inputs: &HashMap<LocalId, Type>) -> Vec<(LocalId, Type)> {
        let locals = self.flow.locals().iter().enumerate();
        locals
            .filter_map(|(local, binding)| {
                let read = self.entry_endpoint(local, binding.at)?;
                Some((local, self.entry_input(&read, inputs)?))
            })
            .collect()
    }

    /// The body of a source (SOURCE-1): "a node that produces its
    /// output and has no temporal parameters ... It declares `cache`
    /// and `state` (TIME-6), which are what it keeps from one `yield` to
    /// the next ... A source with no declaration and no hook has a body
    /// of statements, `yield` among them. One with an `inject`, a
    /// `cache`, a `state`, a `start`, or a `stop` has its declarations,
    /// then `start`, then one block that holds every `yield`, then
    /// `stop`".
    ///
    /// Its declarations and its hooks are read as a node's are. Every
    /// other statement is one that yields, or stands with those that
    /// do: it is read as value code is (FN-3: "A runtime body calls only
    /// value functions"). Which statements may stand where is the phase
    /// pass's to say.
    pub(super) fn source(mut self) -> Option<Body> {
        let block = self
            .env
            .declaration
            .source_root(self.env.program, Slot::Body)
            .filter(SourceUse::block)?;
        let mut statements = Vec::new();
        for statement in block.statements() {
            self.begin_construct(statement.site());
            match statement.term() {
                Term::Bind { binder } if matches!(binder.policy, Policy::State | Policy::Cache) => {
                    let initializer =
                        (binder.policy == Policy::State).then_some(Initializer::State);
                    statements.push(self.read_initializer(&statement, initializer));
                }
                Term::Apply {
                    head: Head::Primitive(Primitive::Capability),
                    ..
                } => statements.extend(self.inject(&statement)),
                Term::Apply {
                    head: Head::Primitive(Primitive::Hook(BodyHook::Start | BodyHook::Stop)),
                    ..
                } => statements.push(self.hook(&statement)),
                // "A source has no `when`": it is reported, and not
                // read.
                Term::Apply {
                    head: Head::Primitive(Primitive::Hook(BodyHook::When)),
                    ..
                } => statements.push(self.unread(&statement)),
                _ => {
                    // Each pass of the source begins here: nothing has
                    // returned.
                    self.flow.begin_path();
                    self.modes.enter_pass();
                    self.append_statement(&statement, &mut statements);
                    self.modes.leave_pass();
                }
            }
        }
        Some(Body {
            locals: self.flow.take_locals(),
            statements,
        })
    }

    /// `yield time: value` (SOURCE-1): it "writes its output and sets
    /// its next evaluation". The value is of the source's result type.
    pub(super) fn yield_statement(&mut self, node: &SourceUse) -> Stmt {
        let at = node.at();
        let (Some(time), Some(value)) = (node.operand(Operand::Time), node.operand(Operand::Value))
        else {
            return self.unread(node);
        };
        let time = self.yield_time(&time);
        let result = self.env.signature.result.clone();
        let mut publication = Publication::Whole;
        let value = match &result {
            // TIME-7: "A `ref` result takes no value", and a source has
            // no temporal parameters (SOURCE-1), so a `yield` to one
            // names no endpoint: "A value that names no endpoint rejects
            // there (`type.mismatch`)" (FN-16).
            Some(result) if self.env.signature.reference => self.designation(&value, result),
            Some(result) => {
                let (value, form) = self.published(&value, result, "the source's result");
                publication = form;
                value
            }
            // A source with no result has nothing for a value to be:
            // it is read for what it reports itself.
            None => self.expression(&value, Some(&Type::Unknown)),
        };
        Stmt::Yield {
            time,
            value,
            publication,
            at,
        }
    }

    /// SOURCE-2: "A duration is relative to current evaluation time; a
    /// datetime is absolute." Either type is taken, reading a result
    /// or nullable's payload as that type (ERR-12, ERR-15). A generic
    /// time keeps its type for the instance where its requirement
    /// admits only those types (GEN-7).
    fn yield_time(&mut self, node: &SourceUse) -> Expr {
        let time = self.expression(node, None);
        if let Some(taken) = [Scalar::Duration, Scalar::Datetime]
            .into_iter()
            .find_map(|scalar| self.taken(&Type::Scalar(scalar), &time.ty))
        {
            return self.take(time, taken);
        }
        if let Type::Parameter { at, .. } = &time.ty
            && let Some(types) = self.yield_time_types(*at)
            && !types.is_empty()
            && types
                .iter()
                .all(|ty| matches!(ty, Type::Scalar(Scalar::Duration | Scalar::Datetime)))
        {
            return time;
        }
        if whole(&time.ty)
            && !open(&time.ty)
            && !matches!(time.ty, Type::Scalar(Scalar::Duration | Scalar::Datetime))
        {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::YIELD_TIME_TYPE,
                time.at,
                format!(
                    "this is `{}`, and a yield time is a `duration` or a `datetime`",
                    time.ty
                ),
                "SOURCE-2",
            ));
        }
        time
    }

    /// `inject name, ...`: each name is a capability of the node
    /// (TIME-8). `out` is its result (TIME-7): "`inject out` exposes
    /// that same result for reads, assignment, and admitted piecewise
    /// mutation." What the others are used for is for a later part.
    ///
    /// RUN-6: an application and an integration test inject
    /// `run_config`, "giving the fields that leaves out their defaults,
    /// `inject run_config{length: 3s}`", whose entries are read here
    /// ([`Typer::run_configuration`]) before the name is bound. Where
    /// `inject run_config` has no place is the phase pass's to report
    /// (`inject.position`). Braces "on an `inject` of any other
    /// capability" reject (`inject.configuration`), and what they hold
    /// is not read (ERR-9).
    pub(super) fn inject(&mut self, node: &SourceUse) -> Vec<Stmt> {
        // RUN-6: each binder owns the inputs up to the next binder. The
        // braces themselves survive even when the configuration is empty.
        let mut inputs = node.view().inputs().iter().peekable();
        let mut statements = Vec::new();
        while let Some(input) = inputs.next() {
            let Term::Bind { binder } = node.body().term(input.value.term) else {
                continue;
            };
            let Some(name) = &binder.name else {
                continue;
            };
            let braces = node
                .body()
                .run_configurations
                .get(&input.value.term)
                .map(|id| node.body().origin(*id));
            let mut entries = Vec::new();
            while let Some(entry) = inputs.next_if(|i| i.role != Role::Binder) {
                if let Role::Configuration(label) = &entry.role
                    && let Some(value) = node.child(entry.value)
                {
                    entries.push((label.clone(), value));
                }
            }
            let at = Location::new(self.env.file, name.span);
            let config = match braces {
                // Where `run_config` has a place: what the phase pass
                // reports elsewhere is not judged again (ERR-9).
                Some(_) if name.text.as_ref() == RUN_CONFIG => {
                    if self.env.applying() || (self.env.integration() && node.leads_test()) {
                        self.run_configuration(entries)
                    } else {
                        Vec::new()
                    }
                }
                Some(braces) => {
                    // An application's `inject` of a capability it
                    // may not inject has been reported itself
                    // (`application.statement`).
                    // And so has any capability but `run_config` in a test
                    // (`test.statement_phase`).
                    if !self.env.testing()
                        && (!self.env.applying() || name.text.as_ref() == "global_state")
                    {
                        self.inject_configuration(braces, name.text.as_ref());
                    }
                    Vec::new()
                }
                None => Vec::new(),
            };
            let injectable = Injectable::of(name.text.as_ref());
            let is_out = injectable == Injectable::Out;
            // TIME-8: "`inject` binds each of the others to a local
            // of its capability's type, which core declares".
            let ty = match (&self.env.signature.result, is_out) {
                (Some(result), true) => result.clone(),
                (_, true) => Type::Unknown,
                (_, false) => self
                    .env
                    .program
                    .capability_type(name.text.as_ref())
                    .unwrap_or(Type::Unknown),
            };
            // TIME-8: "A node injects `alarm` or `scheduler`, not
            // both."
            let other = match injectable {
                Injectable::Alarm => Some((Injectable::Scheduler, "scheduler")),
                Injectable::Scheduler => Some((Injectable::Alarm, "alarm")),
                _ => None,
            };
            let earlier = other.and_then(|(other, written)| {
                self.flow
                    .locals()
                    .iter()
                    .find(|local| local.kind == LocalKind::Inject(other))
                    .map(|local| (written, local.at))
            });
            if let Some((other, first)) = earlier {
                self.results.diagnostics.emit(
                    error(
                        Category::Injectable,
                        codes::INJECT_ALARM_AND_SCHEDULER,
                        at,
                        format!(
                            "a node injects `alarm` or `scheduler`, not both: `{other}` is \
                                 injected already"
                        ),
                        "TIME-8",
                    )
                    .with_related(first, "injected here"),
                );
            }
            let local = self.declare(
                name.text.as_ref(),
                at,
                LocalKind::Inject(injectable),
                ty,
                true,
            );
            if is_out {
                self.flow.record_out(local);
            }
            statements.push(Stmt::Inject { local, config, at });
        }
        statements
    }

    /// Reports the braces `braces` written after `name`, a capability
    /// that is not `run_config` (RUN-6: "and so do braces on an `inject`
    /// of any other capability (`inject.configuration`)"), at the brace.
    fn inject_configuration(&mut self, braces: &crate::body::origin::Origin, name: &str) {
        let at = Location::new(
            self.env.file,
            braces
                .tokens
                .first()
                .map_or(braces.span, |(_, token)| token.span),
        );
        self.results.diagnostics.emit(
            error(
                Category::Injectable,
                codes::INJECT_CONFIGURATION,
                at,
                format!("`{name}` takes no configuration: only `run_config` is injected with one"),
                "RUN-6",
            )
            .with_note("`inject run_config{length: 3s}` gives the run's configuration defaults"),
        );
    }

    /// The entries of a run's configuration, `braces` being the braces
    /// they are written in: after `eval` or `run` in a test, or after
    /// `run_config` in an `inject` (RUN-6).
    ///
    /// RUN-6: "Each entry names a field of the configuration, and its
    /// value is value code of that field's type; a field no entry names
    /// is left out. An entry that names no field is an argument that
    /// names no parameter (`argument.unknown`)." The fields are the
    /// properties of core's `RunConfig` (core's CAP-7). EXPR-10, whose
    /// form the braces have: "Reject empty configuration, duplicate
    /// options": the parser reports empty braces, and a field named
    /// twice is a parameter given twice (`argument.duplicate`). The
    /// entries are read in the order written (EXPR-13).
    pub(super) fn run_configuration(
        &mut self,
        entries_in: impl IntoIterator<Item = (TokenSite, SourceUse)>,
    ) -> Vec<ConfigEntry> {
        let fields: Vec<(String, Type)> = self
            .env
            .program
            .run_config_type()
            .and_then(|ty| match ty {
                Type::Named {
                    module,
                    declaration,
                    ..
                } => match self.env.program.modules[module].details.get(declaration) {
                    Some(Detail::Native(native)) => Some(
                        native
                            .properties
                            .iter()
                            .map(|property| (property.name.clone(), property.ty.clone()))
                            .collect(),
                    ),
                    _ => None,
                },
                _ => None,
            })
            .unwrap_or_default();
        let mut entries: Vec<ConfigEntry> = Vec::new();
        let mut named: Vec<String> = Vec::new();
        let entries_in: Vec<_> = entries_in.into_iter().collect();
        // The fields that no entry names, for one that names none.
        let near = std::cell::OnceCell::new();
        let unnamed = || {
            let named = |field: &str| entries_in.iter().any(|(name, _)| *name.text == *field);
            let names = fields.iter().map(|(name, _)| name);
            among_names(
                "`RunConfig`",
                "a field",
                names.filter(|name| !named(name.as_str())),
            )
        };
        for (name, value) in &entries_in {
            let at = Location::new(self.env.file, name.span);
            let field = name.text.to_string();
            let Some((_, ty)) = fields.iter().find(|(known, _)| *known == field) else {
                // Core not supplied, or its `RunConfig` not read: what
                // the field is is not known, and nothing is judged.
                if !fields.is_empty() {
                    let known: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();
                    self.results.diagnostics.emit(
                        error(
                            Category::Name,
                            codes::ARGUMENT_UNKNOWN,
                            at,
                            format!("a run's configuration has no field `{field}`"),
                            "RUN-6",
                        )
                        .with_note(format!(
                            "its fields are `{}`, core's `RunConfig`'s",
                            known.join("`, `")
                        ))
                        .seeking(&field, near.get_or_init(unnamed).clone()),
                    );
                }
                // The value is read all the same, with nothing expected
                // of it.
                self.expression(value, Some(&Type::Unknown));
                continue;
            };
            if named.contains(&field) {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::ARGUMENT_DUPLICATE,
                    at,
                    format!("the field `{field}` of the run's configuration is given twice"),
                    "EXPR-10",
                ));
                self.expression(value, Some(&Type::Unknown));
                continue;
            }
            named.push(field.clone());
            let read = self.expression(value, Some(ty));
            let value = self.fit(
                read,
                ty,
                &format!("the field `{field}` of the run's configuration"),
            );
            entries.push(ConfigEntry { field, value });
        }
        entries
    }

    fn read_initializer(
        &mut self,
        statement: &SourceUse,
        initializer: Option<Initializer>,
    ) -> Stmt {
        self.with_position(Modes::INITIALIZER, initializer, |typer| {
            typer.local(statement)
        })
    }

    /// `start { ... }`, `when condition { ... }`, `stop { ... }`: a hook
    /// of a node, read as value code (FN-3).
    fn hook(&mut self, node: &SourceUse) -> Stmt {
        let hook = match node.term() {
            Term::Apply {
                head: Head::Primitive(Primitive::Hook(BodyHook::Start)),
                ..
            } => Hook::Start,
            Term::Apply {
                head: Head::Primitive(Primitive::Hook(BodyHook::Stop)),
                ..
            } => Hook::Stop,
            _ => Hook::When,
        };
        // Each hook is run from its beginning: nothing has returned.
        self.flow.begin_path();
        let read = |typer: &mut Self, node: &SourceUse| {
            typer.with_position(Modes::HOOK, Some(hook), |typer| typer.read_hook(node, hook))
        };
        self.name_pack_tests(node, |typer, node| {
            read(typer, node);
        });
        read(self, node)
    }

    fn read_hook(&mut self, node: &SourceUse, hook: Hook) -> Stmt {
        let at = node.at();
        let block = node.operand(Operand::Body);
        // CTRL-9: what stands before the body's `{` is the condition of
        // a `when`, which may have none.
        let header = node.operand(Operand::Guard).filter(|_| hook == Hook::When);
        let frame = self.flow.present().len();
        // TIME-3: "`valid()` requires all temporal inputs to be valid.
        // Omitting either selector uses the same default as its
        // zero-argument form." So a `when` whose header sets no
        // admission of its own runs with every temporal input valid,
        // and one that sets it admits what its `valid` selectors name.
        // Either holds for the whole header, whatever order its
        // conjuncts are written in, and for the body. What the header
        // admits is what the hook's record of it says (`header_of`),
        // which the target follows too: one decision. The condition's
        // own reads are judged by it (TIME-4: "A payload read under
        // manual admission must be dominated by a successful guard"),
        // so the record is learnt first (`header_requires`), and the
        // condition is then read where it stands.
        self.flow.set_input_woken(false);
        if hook == Hook::When {
            let (record, entry_facts) = match &header {
                Some(header) => self.header_requires(header),
                None => self.header_of(None),
            };
            self.admit(&record, entry_facts);
            // TIME-3: "An input's wake checks such a header with no wake
            // of the scheduler or alarm due, so a use under it can ask
            // for the first. The header's selectors alone are read."
            let subscribes = !record.subscribed.is_empty() || !record.subscribed_entries.is_empty();
            self.flow.set_input_woken(subscribes && !record.scheduled);
        }
        let reported = self.results.diagnostics.len();
        let condition = header.map(|condition| self.header_condition(&condition));
        // A header that is itself rejected says nothing sure of what it
        // admits: the reads in its body are then not judged (ERR-9).
        let rejected = self.results.diagnostics.len() != reported;
        let record_and_facts = (hook == Hook::When).then(|| self.header_of(condition.as_ref()));
        // The body is judged by the record of the header as it stands.
        let record = record_and_facts.map(|(record, entry_facts)| {
            self.flow.cut_facts(frame);
            self.admit(&record, entry_facts);
            record
        });
        if rejected {
            let inputs = self.temporal_inputs();
            self.flow.prove(inputs.iter().copied().map(Fact::Valid));
            self.flow
                .prove(inputs.into_iter().map(children::all_valid_fact));
        }
        // ERR-12, TIME-4: the body is reached only where the condition
        // holds.
        if let Some(condition) = &condition {
            let (when_true, _) = self.null_tests(condition);
            self.flow.prove(when_true);
        }
        let body = match block {
            Some(block) => {
                let (mut statements, last) = self.block_head(&block);
                if let Some(last) = last {
                    statements.push(Stmt::Expr(self.flow(&last, None, ValueUse::Discarded).0));
                }
                statements
            }
            None => Vec::new(),
        };
        self.flow.cut_facts(frame);
        // TIME-3: "The empty selection `modified([])` makes every
        // temporal input passive for its handler: it subscribes to none,
        // and selects a wake from the node's scheduler or alarm", where
        // it is a selector: "A selector sets subscription or admission
        // when it stands alone in the header or appears as a top-level
        // conjunct." Each such is judged once the whole node is read
        // (`node.no_activation`). One read "as a bool", in a body or
        // "under a negation or a disjunction", sets no subscription: a
        // handler with none of its header's subscribes to every input,
        // which wakes it. A header that is itself rejected is not judged
        // further (ERR-9): `modified(step)` of a `const` parameter names
        // no input either.
        let selectors = condition.iter().filter(|_| !rejected);
        let empty = selectors.flat_map(Expr::conjuncts).filter(|conjunct| {
            matches!(&conjunct.kind, ExprKind::Endpoint {
                operation: EndpointOperation::Modified,
                inputs: Some(inputs),
            } if inputs.is_empty())
        });
        for selector in empty {
            self.flow.record_undriven(selector.at);
        }
        Stmt::Hook {
            hook,
            condition,
            header: record,
            body,
            at,
        }
    }

    /// What the `when` header `header` requires valid, by its record
    /// (`header_of`), learnt before the header is read where it stands.
    ///
    /// Which conjuncts are selectors is known only once the condition is
    /// typed: a name a declaration other than core's binds is no
    /// selector, `c::valid(a)` through an alias of core is one, and
    /// under a configured `&&{...}` nothing is a top-level conjunct. So
    /// the condition is read once with nothing of it admitted, its
    /// record taken, and that reading taken back: what it reported,
    /// declared and assigned, and what it spent of the hook's
    /// rereads ([`super::REREADS`]), so the reading that stands is the
    /// one there would be without it. A `when` stands only at the top of
    /// a node's body, and is read once there, so this is one more
    /// reading of each header and no more: it needs no bound, and the
    /// judgment of a header's reads never falls back to the default
    /// admission, however many handlers come before it.
    fn header_requires(&mut self, header: &SourceUse) -> (hir::Header, Vec<Fact>) {
        let rereads = self.rereads;
        let mark = self.mark();
        let probe = self.header_condition(header);
        let record = self.header_of(Some(&probe));
        self.take_back(mark, false);
        self.rereads = rereads;
        record
    }

    /// The condition of a `when`, whose Boolean symbols join the forms of
    /// the header and select no candidate (TIME-3).
    fn header_condition(&mut self, header: &SourceUse) -> Expr {
        self.with_position(Modes::HEADER, true, |typer| typer.condition(header))
    }

    /// Holds the temporal inputs among `required`, what a `when`
    /// header's record requires valid, to be valid where the header and
    /// its body are read (TIME-3, TIME-4). `out` among them is not
    /// admitted: the record's own words.
    fn admit(&mut self, header: &hir::Header, entry_facts: Vec<Fact>) {
        let admitted: Vec<LocalId> = header
            .required
            .iter()
            .copied()
            .filter(|local| self.is_temporal_input(*local))
            .collect();
        self.flow.prove(admitted.into_iter().map(Fact::Valid));
        self.flow.prove(entry_facts);
    }

    /// What a `when` header asks of its node, read from its typed
    /// condition for the stages after the analyser: see
    /// [`hir::Header`]. `condition` is `None` for a `when` with no
    /// header.
    ///
    /// TIME-3: "A selector sets subscription or admission when it
    /// stands alone in the header or appears as a top-level conjunct.
    /// Selectors under negation or disjunction leave the default in
    /// place." A selector is an endpoint operation the condition was
    /// typed as (TIME-9): a name a declaration other than core's binds is
    /// a call of that declaration, and no selector, and a configured
    /// `&&{...}` is the call of the candidate its configuration selects,
    /// under which nothing is a top-level conjunct. The handler's reads
    /// are judged by the record too (`Typer::hook`).
    fn header_of(&self, condition: Option<&Expr>) -> (hir::Header, Vec<Fact>) {
        let conjuncts = condition.map(Expr::conjuncts).unwrap_or_default();
        let inputs = self.temporal_inputs();
        // Every selector among the conjuncts adds what it names:
        // `valid(a) && valid(b)` requires both. One with no argument
        // names every input, and `valid([])` none. With no selector of
        // a kind, its default stands.
        let add = |set: &mut Vec<LocalId>, named: &Option<Vec<LocalId>>| {
            for &local in named.as_deref().unwrap_or(&inputs) {
                if !set.contains(&local) {
                    set.push(local);
                }
            }
        };
        let mut subscribed: Option<Vec<LocalId>> = None;
        let mut required: Vec<LocalId> = Vec::new();
        // TIME-3: "`valid(a, b)` requires both named inputs", and
        // "Omitting the validity selector requires all temporal inputs
        // to be valid". Output-only validity stays in condition order
        // (EXPR-6), leaving the default admission in place.
        let mut asks_valid = false;
        let own = |local: LocalId| Some(local) == self.flow.out();
        let mut subscribed_entries = Vec::new();
        let mut required_entries = Vec::new();
        let mut entry_facts = Vec::new();
        let mut conditions = Vec::new();
        let mut scheduled = false;
        // TIME-3: "The empty selection `modified([])` subscribes to no
        // input and selects a wake from the node's scheduler or alarm",
        // and `modified(a)` "requires a publication on" `a`. Where both
        // stand, which of the two runs the handler is not settled.
        let mut empty: Option<Location> = None;
        let mut names = false;
        // TIME-3: "A header that is `scheduled()` alone is the
        // exception: it requires no input to be valid".
        let alone = matches!(
            conjuncts.as_slice(),
            [Expr {
                kind: ExprKind::Endpoint {
                    operation: EndpointOperation::Scheduled,
                    ..
                },
                ..
            }]
        );
        for (position, conjunct) in conjuncts.iter().enumerate() {
            match &conjunct.kind {
                ExprKind::Endpoint {
                    operation: EndpointOperation::Modified,
                    inputs: named,
                } => {
                    add(subscribed.get_or_insert_with(Vec::new), named);
                    // TIME-3: scheduling and modification are distinct.
                    // An explicit guard still checks its publications;
                    // the empty selector listens for a scheduled wake
                    // instead.
                    if named.as_ref().is_some_and(Vec::is_empty) {
                        empty = empty.or(Some(conjunct.at));
                    } else {
                        names = true;
                        conditions.push(position);
                    }
                }
                ExprKind::Endpoint {
                    operation: EndpointOperation::Valid,
                    inputs: named,
                } => {
                    if named.as_deref().is_some_and(|named| {
                        !named.is_empty() && named.iter().all(|&local| own(local))
                    }) {
                        conditions.push(position);
                    } else {
                        asks_valid = true;
                        add(&mut required, named);
                    }
                }
                ExprKind::PackedEndpoint { operation, inputs }
                    if matches!(
                        operation,
                        EndpointOperation::Valid | EndpointOperation::Modified
                    ) =>
                {
                    let (direct, packed) = if *operation == EndpointOperation::Valid {
                        if !inputs.is_empty() && inputs.iter().all(
                            |input| matches!(input.kind, ExprKind::EndpointOf(local) if own(local)),
                        ) {
                            conditions.push(position);
                            continue;
                        }
                        asks_valid = true;
                        (&mut required, &mut required_entries)
                    } else {
                        names = true;
                        conditions.push(position);
                        (
                            subscribed.get_or_insert_with(Vec::new),
                            &mut subscribed_entries,
                        )
                    };
                    for input in inputs {
                        if let ExprKind::EndpointOf(local) = input.kind {
                            if !direct.contains(&local) {
                                direct.push(local);
                            }
                        } else {
                            if *operation == EndpointOperation::Valid {
                                entry_facts.extend(self.direct_pack_guard_facts(*operation, input));
                            }
                            if let Some(entry) = self.pack_endpoint_selection(input)
                                && !packed.contains(&entry)
                            {
                                packed.push(entry);
                            }
                        }
                    }
                }
                // The node says what `scheduled()` is: it depends on
                // which of the scheduler and the alarm it injects.
                ExprKind::Endpoint {
                    operation: EndpointOperation::Scheduled,
                    ..
                } => scheduled = true,
                _ => conditions.push(position),
            }
        }
        if !asks_valid && !alone {
            required.clone_from(&inputs);
        }
        (
            hir::Header {
                selects: subscribed.is_some(),
                subscribed: subscribed.unwrap_or_else(|| inputs.clone()),
                subscribed_entries,
                required,
                required_entries,
                asks_valid,
                scheduled,
                beside: empty.filter(|_| names),
                conditions,
            },
            entry_facts,
        )
    }

    /// What a `return` to a `ref` result of type `result`, or `out =` of
    /// one, is given at `node`. FN-16: "A `return` to a `ref` result is
    /// given an expression that names an endpoint: a temporal input of
    /// the node, `ref` or not, or a child of one, `items[idx]`. The
    /// result designates the logical endpoint that path names ... No
    /// payload is read, so nothing needs admitting (TIME-1), and a child
    /// is an endpoint whether or not it is valid. A value that names no
    /// endpoint rejects there (`type.mismatch`)." TIME-7: "A `ref`
    /// result takes no value". Core's END-10: "A `ref` result designates
    /// the endpoint its `return` names, a child of an input among them,
    /// `items[idx]`, valid or not".
    ///
    /// The endpoint is of the result's type, as what a `return` gives is
    /// (FN-7, EXPR-5). A value is read for what it reports of itself, a
    /// read of a `ref` parameter among them, and is reported as no
    /// endpoint where it reports nothing.
    pub(super) fn designation(&mut self, node: &SourceUse, result: &Type) -> Expr {
        let at = node.at();
        let named = endpoint_argument(node);
        let reported = self.results.diagnostics.len();
        let endpoint = match self.child_endpoint(named.view()) {
            Some(found) => found.map(|child| {
                let ty = child.ty.clone();
                Expr {
                    kind: ExprKind::ChildEndpointOf(Box::new(child)),
                    ty,
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                }
            }),
            None => named
                .is_name()
                .then(|| self.source_local(&named))
                .flatten()
                .filter(|&local| self.is_temporal_input(local))
                .map(|local| Expr {
                    kind: ExprKind::EndpointOf(local),
                    ty: self.flow.locals()[local].ty.omission_removed().clone(),
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                }),
        };
        if let Some(endpoint) = endpoint {
            self.conforms(&endpoint.ty, result, at, "the function's result");
            return endpoint;
        }
        if self.results.diagnostics.len() == reported {
            let source = ungrouped(node.clone());
            let designating = source
                .callee()
                .and_then(|callee| callee.name())
                .map(|name| name.span)
                .or_else(|| symbol_span(&source))
                .map(|span| Location::new(self.env.file, span));
            let value = self.with_position(Modes::DESIGNATING, designating, |typer| {
                typer.expression(node, Some(result))
            });
            if self.results.diagnostics.len() == reported {
                self.results.diagnostics.emit(
                    error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        value.at,
                        format!(
                            "a `ref` result takes an endpoint: a temporal input of `{}`, or a \
                             child of one",
                            self.env.declaration.name
                        ),
                        "FN-16",
                    )
                    .with_note(
                        "the result designates what the `return` names, `return items[idx]`, \
                         and publishes no value",
                    ),
                );
            }
        }
        Expr {
            kind: ExprKind::Unread,
            ty: Type::Unknown,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        }
    }
}

/// The parts of a node's body.
#[ext(NodeSource)]
impl SourceUse {
    /// TST-17: declarations local to a test are separate owners. Its
    /// leading injections are exactly the initial capability steps.
    pub(super) fn leads_test(&self) -> bool {
        let Some(body) = self.body().root(Slot::Body) else {
            return false;
        };
        self.to(body)
            .statements()
            .take_while(Self::injection)
            .any(|step| step == *self)
    }
}
