//! What every call is held to once each of its arguments is given to its
//! parameter ([`Typer::finished_call`]): the place a `var` parameter
//! takes, a trace, what a `const` parameter takes, a capability, a
//! reference, a call on the global store, and the duration a wake is
//! asked for with (FN-1, FN-9, FN-15, TIME-8, TIME-12, TST-3, TYPE-12). Part of
//! the typing pass ([`super`]).

use super::arguments::CheckedArguments;
use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;
use hgl_diagnostics::{Category, Location};

use super::fit::{placed, whole};
use super::held::holds_trace;
use super::slots::Takes;
use super::{Read, Selected, SourceUse, Typer, Written};
use crate::body::Site;
use crate::declared::substitute_within;
use crate::hir::{Callee, Expr, ExprKind, Form, Hook, LocalId, ValueCategory};
use crate::program::{DeclarationKind, LocalKind, Program, Role};
use crate::types::{Argument, ConstantValue, Detail, NamedKind, Parameter, Scalar, Type};
use crate::{codes, error};

impl<'e> Selected<'e> {
    /// TIME-12, CAP-6: core's operations on the global store take the
    /// capability itself. A user's helper taking it is not an operation.
    pub(super) fn store_signature(&self, program: &Program) -> Option<&'e crate::Signature> {
        let signature = self.signature?;
        let store = program.capability_type("global_state")?;
        (Some(self.module) == program.core()
            && signature
                .parameters
                .iter()
                .any(|parameter| parameter.ty == store))
        .then_some(signature)
    }

    /// The selected callee and the argument slots the call gives it.
    pub(super) fn of(program: &'e Program, kind: &'e ExprKind) -> Option<Self> {
        let ExprKind::Call {
            callee, arguments, ..
        } = kind
        else {
            return None;
        };
        let (module, declaration) = callee.declaration()?;
        Some(Self {
            module,
            declaration,
            generics: callee.generics(),
            signature: match program.modules[module].details.get(declaration) {
                Some(Detail::Callable(signature)) => Some(signature),
                _ => None,
            },
            arguments,
        })
    }
}

impl<'a> Typer<'a> {
    /// What every call is held to once it is built, with each argument
    /// given to its parameter. It is run where a call of a function and
    /// a call of an operator's candidate are built, and so for a call
    /// written by name, with generic arguments, by a symbol, as a link
    /// of a chain `a + b + c`, or by a compound assignment.
    pub(super) fn finished_call(
        &mut self,
        kind: &mut ExprKind,
        evaluating: bool,
        checked: CheckedArguments,
    ) {
        let connected =
            |typer: &Self, value: &Expr| typer.category(value) == ValueCategory::Connection;
        // A call of a function or a candidate: an operation a
        // declaration requires has no candidate here, and a call that
        // is not read no parameters to judge.
        let Some(selected) = Selected::of(self.env.program, kind) else {
            self.store_call(kind, connected);
            return;
        };
        let assigned = self.places_given(&selected);
        // A `var` call assigns ordinary values (FN-15). Its writes in
        // a graph are held to CTRL-14 and CTRL-15, like other assignments.
        if self.modes.graph() {
            for (local, at, inside) in assigned {
                self.assigned_category(local, (ValueCategory::Value, at), inside);
            }
        }
        self.store_call(kind, connected);
        self.configuration_connections(&selected, connected);
        self.capabilities_given(&selected);
        self.fixed_arguments(&selected);
        self.keyed_map_key(&selected);
        self.traces_given(&selected, evaluating);
        self.store_keys(&selected);
        self.check_subscription_key(
            (selected.module, selected.declaration),
            selected.arguments,
            selected.generics,
        );
        let sites = match checked {
            CheckedArguments::Skip => return,
            CheckedArguments::Settled => {
                if !CheckedArguments::settles(
                    self.env.program,
                    selected.module,
                    selected.declaration,
                ) {
                    return;
                }
                let retained = selected.arguments.iter().map(|argument| {
                    self.retained_operand(Read::Checked, argument.value.at)
                        .map(Written::site)
                });
                retained.collect()
            }
            CheckedArguments::Bound(mut sites) => {
                let settles = CheckedArguments::settles(
                    self.env.program,
                    selected.module,
                    selected.declaration,
                );
                // A graph gives a `const` parameter any ordinary value (FN-1).
                if self.modes.graph() && !settles {
                    return;
                }
                let deferred = self.modes.graph()
                    && matches!(
                        kind,
                        ExprKind::Call {
                            callee: crate::hir::Callee::Function { .. },
                            ..
                        }
                    );
                self.fit_sites(&mut sites, selected.arguments, deferred);
                sites
            }
        };
        self.failing_constants(&selected, &sites);
        self.wake_durations(&selected, &sites);
        self.service_options(&selected, &sites);
        if self.reserved_format_keys(kind, &sites) {
            return;
        }
        self.format_arguments(kind, &sites);
    }

    /// Take the source of the fitted value, including prepared arguments
    /// read before candidate selection.
    fn fit_sites(
        &mut self,
        sites: &mut [Option<Site>],
        arguments: &[crate::hir::Argument],
        deferred: bool,
    ) {
        debug_assert_eq!(sites.len(), arguments.len());
        for (site, argument) in sites.iter_mut().zip(arguments) {
            let at = argument.value.at;
            let source = self.fitted_operand(*site, at);
            *site = source.map(Written::site);
            if deferred && let Some(source) = source {
                self.retain_read(Read::Checked, at, source);
            }
        }
    }

    /// EXPR-1 removes a group unless the place takes the group
    /// itself (TIME-9). CTRL-16 can leave only a selected branch.
    pub(super) fn fitted_operand(&self, site: Option<Site>, at: Location) -> Option<Written<'a>> {
        let node = self.env.program.at_site(site?)?;
        let node = if node.at() == at {
            node
        } else {
            node.ungrouped()
        };
        if node.at() == at {
            Some(node)
        } else {
            self.retained_operand(Read::Branch, at)
        }
    }

    /// The bound operand for a check, preserving equal-span wrappers.
    pub(super) fn checked_operand(
        &self,
        sites: &[Option<Site>],
        index: usize,
    ) -> Option<SourceUse> {
        let site = self.carried_site(sites.get(index).copied().flatten())?;
        Some(self.env.program.at_site(site)?.retain())
    }

    /// MAP-9 gives a keyed map's callback a connection for the child's
    /// key. A `const` parameter needs a value known when the graph is
    /// built (FN-1), before the keyed child starts. A map of a function
    /// that gives no result has none itself, and gives its key alike (MAP-10).
    fn keyed_map_key(&mut self, selected: &Selected) {
        let &Selected {
            module,
            declaration,
            generics,
            signature,
            arguments,
        } = selected;
        let Some(signature) = signature else {
            return;
        };
        let declared = &self.env.program.modules[module].declarations[declaration];
        if declared.name != "map"
            || !matches!(
                declared.kind,
                DeclarationKind::NativeCandidate(Role::Temporal, _)
            )
            || Some(module) != self.env.program.core()
            || !matches!(
                signature.result,
                None | Some(Type::Dict { .. } | Type::List { size: None, .. })
            )
        {
            return;
        }
        let Some(Argument::Constant(key)) = signature
            .generics
            .iter()
            .zip(generics)
            .find_map(|(parameter, value)| (parameter.name == "key").then_some(value))
        else {
            return;
        };
        let ConstantValue::Str(key) = &key.value else {
            return;
        };
        let Some(callback) = arguments.iter().find(|argument| {
            argument
                .parameter
                .and_then(|slot| signature.parameters.get(slot))
                .is_some_and(|parameter| parameter.name == "f")
        }) else {
            return;
        };
        let Type::Function(function) = &callback.value.ty else {
            return;
        };
        if let Some(parameter) = function
            .ordinary_parameters()
            .filter_map(|parameter| parameter.declared())
            .find(|parameter| parameter.name == *key && parameter.constant)
        {
            self.results.diagnostics.emit(
                error(
                    Category::Phase,
                    codes::CONNECTION_AS_CONSTANT,
                    callback.value.at,
                    format!("the keyed map gives `{key}` a connection when its child starts"),
                    "MAP-9",
                )
                .with_related(
                    parameter.at,
                    "this `const` parameter needs a fixed value (FN-1)",
                ),
            );
        }
    }

    /// EXPR-14: in composition, a value function's declared configuration
    /// binds at graph construction. The selected slot decides for both
    /// call spellings. A `const` argument is checked under FN-3.
    pub(super) fn configuration_connections(
        &mut self,
        selected: &Selected,
        connected: impl Fn(&Self, &Expr) -> bool,
    ) {
        let declared =
            &self.env.program.modules[selected.module].declarations[selected.declaration];
        let Some(signature) = selected.signature else {
            return;
        };
        if !self.modes.graph() || declared.kind.role() != Some(Role::Value) {
            return;
        }
        for argument in selected.arguments {
            let Some(parameter) = argument
                .parameter
                .and_then(|slot| signature.parameters.get(slot))
            else {
                continue;
            };
            if parameter.configuration && !parameter.constant && connected(self, &argument.value) {
                self.results.diagnostics.emit(error(
                    Category::Phase,
                    codes::CONNECTION_AS_CONSTANT,
                    argument.value.at,
                    format!(
                        "`{}` configures `{}`, which binds it where the graph is built, and this is a connection",
                        parameter.name, declared.name,
                    ),
                    "EXPR-14",
                ));
            }
        }
    }

    /// TIME-8: "A wake asked for with a `duration` takes one more than
    /// zero, but in `start`, which takes zero too: `schedule(scheduler,
    /// 0s)` there asks for a wake at the start, the node's first
    /// evaluation. A duration that is not admitted, a negative one in
    /// `start` included, rejects where the compiler sees its value, a
    /// literal or a constant (UNIT-13), with `schedule.duration_bounds`,
    /// and elsewhere fails the call as the program runs, with
    /// `schedule.non_positive_duration`." Core's CAP-5 holds the alarm to
    /// the same.
    ///
    /// A wake is asked by a call of one of core's candidates of
    /// `schedule`, given the scheduler or the alarm. The duration the
    /// compiler sees is a compile-time constant, of literals and
    /// constants; any other, an input, a local or a `const` parameter,
    /// is checked as the program runs. A value function given the
    /// capability is no hook: a negative duration is admitted in none,
    /// and rejects there too, but whether a zero there is "in `start`"
    /// the rule does not say, and it is left to the target.
    fn wake_durations(&mut self, selected: &Selected, sites: &[Option<Site>]) {
        let &Selected {
            module,
            declaration,
            arguments,
            ..
        } = selected;
        let Some(signature) = selected.signature else {
            return;
        };
        let program = self.env.program;
        if Some(module) != program.core()
            || program.modules[module].declarations[declaration].name != "schedule"
        {
            return;
        }
        // The capability it is given, the scheduler or the alarm.
        let timer = ["scheduler", "alarm"]
            .iter()
            .filter_map(|capability| program.capability_type(capability))
            .any(|timer| {
                signature
                    .parameters
                    .first()
                    .is_some_and(|parameter| parameter.ty == timer)
            });
        if !timer {
            return;
        }
        let duration = Type::Scalar(Scalar::Duration);
        let given = arguments.iter().enumerate().find(|(_, argument)| {
            argument
                .parameter
                .and_then(|index| signature.parameters.get(index))
                .is_some_and(|parameter| parameter.ty == duration)
        });
        let Some((index, given)) = given else {
            return;
        };
        // TIME-8: the innermost exact-span reading, a qualified constant included.
        let written = self.checked_operand(sites, index);
        let Some((node, value)) = written.and_then(|node| {
            let value = self.source_constant(&node, Some(&duration)).ok()?;
            Some((node, value))
        }) else {
            return;
        };
        let ConstantValue::Duration(micros) = value else {
            // GEN-7l: a duration a generic argument decides is judged in
            // the instance.
            self.defer_value_check(&value, node.view());
            return;
        };
        let starting = self.modes.hook() == Some(Hook::Start);
        let admitted = micros > 0 || (micros == 0 && (starting || self.modes.hook().is_none()));
        if admitted {
            return;
        }
        let message = if micros < 0 {
            "a wake is asked for with a duration more than zero, or zero in `start`: this one is \
             less than zero"
        } else {
            "a wake is asked for with a duration more than zero outside `start`: this one is zero"
        };
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::SCHEDULE_DURATION_BOUNDS,
                given.value.at,
                message.to_string(),
                "TIME-8",
            )
            .with_note("`schedule(scheduler, 0s)` in `start` asks for a wake at the start"),
        );
    }

    /// FN-9: "A graph injects `global_state` and no other, and uses it
    /// where the graph is built: each call on it is evaluated once
    /// then ... and is given no connection (`connection.as_constant`)."
    /// A call on the store is one given the capability the graph
    /// injects: it is run where the graph is built, when a connection
    /// has no value. The instance reports only arguments that became
    /// connections there, leaving the source's direct checks in place.
    pub(super) fn store_call(&mut self, kind: &ExprKind, connected: impl Fn(&Self, &Expr) -> bool) {
        if !self.modes.graph() || self.env.testing() {
            return;
        }
        let ExprKind::Call { arguments, .. } = kind else {
            return;
        };
        // The capability itself, or a `let` it is bound to: `let store =
        // global_state` and then `put(store, ...)` is a call on it too.
        let on_store = arguments
            .iter()
            .any(|argument| self.capability_of(&argument.value).is_some());
        if !on_store {
            return;
        }
        for argument in arguments {
            if connected(self, &argument.value) {
                self.results.diagnostics.emit(
                    error(
                        Category::Phase,
                        codes::CONNECTION_AS_CONSTANT,
                        argument.value.at,
                        "a call on the store a graph injects is run where the graph is built: \
                         this is a connection, and it takes a value known then"
                            .to_string(),
                        "FN-9",
                    )
                    .with_note(
                        "a constant or a `const` parameter is known where the graph is built",
                    ),
                );
            }
        }
    }

    /// FN-15: "A call gives a `var` parameter a place, as the left of an
    /// assignment is (EXPR-3): a `var`, a `state`, or a `cache`, or a
    /// place inside one, that holds an ordinary value ... What is
    /// read-only rejects, a `let`, a parameter that is not `var`, a
    /// constant, or an iteration binding (`binding.immutable`); so does
    /// what is no place, a literal or what a call gives
    /// (`argument.place`)." And "A function that declares one is not
    /// lifted (FN-6) ... No argument of such a call is a connection
    /// (`connection.as_constant`)".
    pub(super) fn places_given(&mut self, selected: &Selected) -> Vec<(LocalId, Location, bool)> {
        let &Selected {
            module,
            declaration,
            generics,
            arguments,
            ..
        } = selected;
        let program = self.env.program;
        let Some(signature) = selected.signature else {
            return Vec::new();
        };
        if !signature.parameters.iter().any(|parameter| parameter.var) {
            return Vec::new();
        }
        let callee = &program.modules[module].declarations[declaration].name;
        // What a parameter's type is at this call, the callee's generic
        // parameters in place.
        let own: Vec<Location> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect();
        let map: Vec<(Location, &Argument)> = own.iter().copied().zip(generics).collect();
        let mut reports = Vec::new();
        // The places the call assigns: the local each is rooted in,
        // where it is written, and whether it is inside the local's
        // value.
        let mut assigned: Vec<(LocalId, Location, bool)> = Vec::new();
        for argument in arguments {
            let Some(parameter) = argument
                .parameter
                .and_then(|index| signature.parameters.get(index))
            else {
                continue;
            };
            let at = argument.value.at;
            // FN-15: an endpoint is no connection that the call is given
            // (TIME-9), and a `var` one is an output and no place of a
            // value.
            if matches!(parameter.ty, Type::Endpoint(_)) {
                if parameter.var {
                    self.output_given(&argument.value, (parameter.name.as_str(), callee.as_str()));
                }
                continue;
            }
            // GEN-20: a place that is read-only is `binding.immutable`
            // before it is a connection: a capture's `.value` is one.
            let read_only = parameter.var && self.read_only_inside(&argument.value).is_some();
            if !read_only && self.category(&argument.value) == ValueCategory::Connection {
                reports.push(super::lifting::var_connection(callee, at));
                continue;
            }
            if !parameter.var {
                continue;
            }
            // The root of the place: `book` of `book.orders[0]`.
            // An error's part, a result's payload and a nullable read
            // are read through, as a field is (ERR-4, GEN-20).
            let root = if read_only {
                Self::root_through_parts(&argument.value)
            } else {
                argument.value.place_root()
            };
            if read_only
                && matches!(
                    root.kind,
                    ExprKind::Local(_)
                        | ExprKind::Narrowed(_)
                        | ExprKind::DeferredPresent(_)
                        | ExprKind::Constant { .. }
                        | ExprKind::PackEntry { .. }
                )
            {
                self.retract_unproven_reads(self.construct_reported, &argument.value);
            }
            if let Some(report) = self.candidate_member_place(&argument.value) {
                reports.push(report);
                continue;
            }
            let takes = format!("the `var` parameter `{}` of `{callee}`", parameter.name);
            // "that holds an ordinary value of the parameter's type":
            // the call gives the place what the parameter holds, so
            // the two are one type. A place of `i64` takes no `i64?`
            // back, though an `i64` is a value of `i64?`.
            let taken = placed(substitute_within(&parameter.ty, &map), &own);
            let held = &argument.value.ty;
            // GEN-20: what is read-only is `binding.immutable`, whatever
            // type the place holds.
            let assignable = !read_only
                && matches!(
                    &root.kind,
                    ExprKind::Local(local) | ExprKind::Narrowed(local) if matches!(
                        self.flow.locals()[*local].kind,
                        LocalKind::Var | LocalKind::State | LocalKind::Cache
                    )
                );
            if assignable && whole(&taken) && whole(held) && *held != taken {
                reports.push(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    at,
                    format!(
                        "this place is `{held}`, and {takes} is `{taken}`: the call gives \
                             the place what the parameter holds, so the two are one type"
                    ),
                    "FN-15",
                ));
                continue;
            }
            match &root.kind {
                ExprKind::Local(local) | ExprKind::Narrowed(local) | ExprKind::DeferredPresent(local) => {
                    let declared = &self.flow.locals()[*local];
                    if !matches!(
                        declared.kind,
                        LocalKind::Var | LocalKind::State | LocalKind::Cache
                    ) {
                        reports.push(
                            error(
                                Category::Name,
                                codes::BINDING_IMMUTABLE,
                                at,
                                format!(
                                    "`{}` is {} and cannot be assigned, as {takes} is: only a `var`, a `state` or a `cache` can",
                                    declared.name,
                                    declared.kind.describe()
                                ),
                                "FN-15",
                            )
                            .with_related(declared.at, "declared here"),
                        );
                    } else if let Some((what, rule)) = self.read_only_inside(&argument.value) {
                        // NATIVE-6, TYPE-16: a property of a native
                        // value or of a delta is read-only whatever
                        // holds the value, as an assignment has it.
                        reports.push(error(
                            Category::Name,
                            codes::BINDING_IMMUTABLE,
                            at,
                            format!(
                                "this is a property of {what}, and a property is read and not assigned, as {takes} is"
                            ),
                            rule,
                        ));
                    } else {
                        // The call assigns the place, and is held to
                        // what an assignment there is.
                        let inside = !matches!(&argument.value.kind, ExprKind::Local(_) | ExprKind::Narrowed(_));
                        assigned.push((*local, at, inside));
                    }
                }
                ExprKind::PackEntry { pack, .. } => {
                    let declared = &self.flow.locals()[*pack];
                    reports.push(
                        error(
                            Category::Name,
                            codes::BINDING_IMMUTABLE,
                            at,
                            format!("an entry of the pack `{}` cannot be assigned, as {takes} is", declared.name),
                            "FN-15",
                        )
                        .with_related(declared.at, "declared here"),
                    );
                }
                ExprKind::Constant { .. } => reports.push(error(
                    Category::Name,
                    codes::BINDING_IMMUTABLE,
                    at,
                    format!("a constant cannot be assigned, as {takes} is"),
                    "FN-15",
                )),
                // What is unread says nothing sure (ERR-9).
                ExprKind::Unread => {}
                _ => reports.push(
                    error(
                        Category::Type,
                        codes::ARGUMENT_PLACE,
                        at,
                        format!("{takes} takes a place, and this is none"),
                        "FN-15",
                    )
                    .with_note(
                        "a place is a `var`, a `state` or a `cache`, or a field or an element of one",
                    ),
                ),
            }
        }
        for report in reports {
            self.results.diagnostics.emit(report);
        }
        assigned
    }

    /// What the `var` `endpoint<T>` parameter `name` of `callee` is given.
    ///
    /// FN-15: it "takes `out`, or a place in it, in a `when` (TIME-7) ...
    /// An input given to a `var` endpoint parameter rejects, as what is
    /// read-only does (`binding.immutable`), and a call that gives `out` to
    /// one stands in a `when` (`out.lifecycle`, TIME-7)". What is no
    /// endpoint, and an endpoint used in `start`, is reported where the
    /// argument is read.
    fn output_given(&mut self, value: &Expr, (name, callee): (&str, &str)) {
        let (root, inside) = match &value.kind {
            ExprKind::EndpointOf(local) => (Some(*local), false),
            ExprKind::ChildEndpointOf(child) => (child.place_root().local_read(), true),
            // What is unread says nothing sure (ERR-9).
            _ => return,
        };
        let at = value.at;
        let takes = format!("the `var` parameter `{name}` of `{callee}`");
        let Some(out) = root.filter(|root| Some(*root) == self.flow.out()) else {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::BINDING_IMMUTABLE,
                    at,
                    format!("{takes} is written, and a temporal input is read-only"),
                    "FN-15",
                )
                .with_note("it takes the node's own `out`, or a place in it"),
            );
            return;
        };
        match self.modes.hook() {
            Some(Hook::Stop) => self.out_lifecycle(
                at,
                format!("`out` is written only in a `when`, and {takes} writes it in `stop`"),
            ),
            // FN-16: a `ref` result takes a designation and no value.
            Some(Hook::When) if self.designates(out) => {
                let what = if inside {
                    "a part of `out` of a `ref` result"
                } else {
                    "`out` of a `ref` result"
                };
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::BINDING_IMMUTABLE,
                        at,
                        format!("{what} takes a designation and no value, and {takes} writes one"),
                        "FN-16",
                    )
                    .with_note("`out = items[idx]` or `return items[idx]` designates an endpoint"),
                );
            }
            _ => {}
        }
    }

    /// The global store (TIME-12b): "The key `"run.output"` is the run's own,
    /// where it keeps its output: a program that names it rejects
    /// (`store.reserved_key`)." TIME-15: it rejects in source where the
    /// program's text fixes the key.
    ///
    /// A key is the `key` of one of the store's operations: core's own
    /// `get`, `has` and `put` (CAP-6), which are the candidates of core
    /// that take the store. A function of a program that is given the
    /// store reads and writes it through those, so its own parameters
    /// are no keys. The same check reads keys known in a concrete instance.
    fn store_keys(&mut self, selected: &Selected) {
        let Some(signature) = selected.store_signature(self.env.program) else {
            return;
        };
        let arguments = selected.arguments;
        let reserved: Vec<Location> = arguments
            .iter()
            .filter(|argument| {
                argument
                    .parameter
                    .and_then(|index| signature.parameters.get(index))
                    .is_some_and(|parameter| parameter.constant && parameter.name == "key")
            })
            .filter(|argument| {
                crate::known_constants::known_store_key_in(
                    self.env.program,
                    Some(self.env.read_root().owner),
                    &argument.value,
                )
                .as_deref()
                    == Some(RUN_OUTPUT_KEY)
            })
            .map(|argument| argument.value.at)
            .collect();
        for at in reserved {
            self.results.diagnostics.emit(
                error(
                    Category::Injectable,
                    codes::STORE_RESERVED_KEY,
                    at,
                    format!(
                        "the key `\"{RUN_OUTPUT_KEY}\"` is the run's own: its output is kept there"
                    ),
                    "TIME-15",
                )
                .with_note("a program's own values go under another key"),
            );
        }
    }

    /// TST-3: a trace "is bound with `let`, compared ..., and given to
    /// a `const fn` as an argument. It is not a temporal argument
    /// outside an eval". `evaluating` is true for the call an `eval`
    /// stands for, whose temporal parameters take traces (TST-5).
    ///
    /// A value that holds a trace at any depth, `[seen]`, is held to
    /// the same: wrapping a trace does not take it where it may not go.
    /// A trace a `const fn` is given is the list of its publications
    /// there (TST-16), and is held to the parameter's type where the
    /// argument is read: see `publications`. A value that holds one,
    /// `[seen]`, is given as it is and not held to the parameter's type.
    fn traces_given(&mut self, selected: &Selected, evaluating: bool) {
        let &Selected {
            module,
            declaration,
            arguments,
            signature,
            ..
        } = selected;
        // FN-1: a value function, or a value candidate.
        let value = matches!(
            self.env.program.modules[module].declarations[declaration]
                .kind
                .role(),
            Some(Role::Value)
        );
        if value {
            return;
        }
        let constant = |index: usize| {
            signature.is_some_and(|signature| {
                signature
                    .parameters
                    .get(index)
                    .is_some_and(|parameter| parameter.constant)
            })
        };
        let escaped: Vec<Location> = arguments
            .iter()
            .filter(|argument| holds_trace(&argument.value))
            .filter(|argument| {
                // An eval's own trace, given to a parameter that takes
                // one.
                let taken = evaluating
                    && matches!(argument.value.ty, Type::Trace { .. })
                    && argument.parameter.is_some_and(|index| !constant(index));
                !taken
            })
            .map(|argument| argument.value.at)
            .collect();
        for at in escaped {
            self.trace_escape(at, Takes::Parameters);
        }
    }

    /// FN-1: "a `const` parameter takes what is fixed when the graph is
    /// built. In composition that is any ordinary value. In a hook and
    /// in a value function it is a constant expression: of literals,
    /// enum members, constants (UNIT-13), generic value parameters, and
    /// the enclosing function's own `const` parameters." It also admits
    /// field and constant-index reads from the stated fixed values. What
    /// a constant may be computed by may be written in its place: a call of
    /// a value function, a constructor and an `if` (UNIT-13; the owner's
    /// answer O1 on hgl-compiler#2233).
    ///
    /// A graph's own rule, that a `const` parameter is given no
    /// connection, is `constants_of`'s. This is the other half: where
    /// values are those of one evaluation, in a hook, a source or a
    /// value function. Value code, a test's outside an `eval` or a `run`
    /// and an application's statements, is evaluated once, before the
    /// run's graph is built (TST-3, UNIT-14): what it gives is fixed.
    fn fixed_arguments(&mut self, selected: &Selected) {
        if self.modes.graph() || self.modes.value_code() {
            return;
        }
        let &Selected {
            arguments,
            signature,
            ..
        } = selected;
        let Some(signature) = signature else {
            return;
        };
        // FMT-1: a format's pattern is read where the program is compiled,
        // so it takes no expression that this compiler does not read there.
        let core = Some(selected.module) == self.env.program.core();
        let constant = |parameter: &Parameter, value: &Expr| {
            if core && parameter.name == "fmt_str" {
                self.is_fixed(value, &[])
            } else {
                self.is_constant_expression(value)
            }
        };
        let given: Vec<(Location, String)> = arguments
            .iter()
            .filter_map(|argument| {
                let parameter = signature.parameters.get(argument.parameter?)?;
                // What was not read has been reported, or is for a
                // later part (ERR-9).
                let judged = parameter.constant
                    && !matches!(argument.value.kind, ExprKind::Unread)
                    && !constant(parameter, &argument.value);
                judged.then(|| (argument.value.at, parameter.name.clone()))
            })
            .collect();
        for (at, parameter) in given {
            self.results.diagnostics.emit(
                error(
                    Category::Type,
                    codes::ARGUMENT_CONSTANT,
                    at,
                    format!(
                        "`{parameter}` is a `const` parameter, and takes what is fixed when the \
                         graph is built: this is a value of one evaluation"
                    ),
                    "FN-1",
                )
                .with_note(
                    "a literal or an enum member is fixed, as is a constant, a generic value \
                     parameter, or a `const` parameter of the enclosing function, including \
                     fields and entries at constant indexes of the last three, and what a value \
                     function, a constructor or an `if` makes of those",
                ),
            );
        }
    }

    /// ERR-9: "Required constant failures reject where specified": what a
    /// call gives a `const` parameter outside composition is one, and is
    /// reported where evaluating it fails whatever the call is made with. One
    /// that names a generic value parameter is judged in each instance
    /// (GEN-7l). One that reads the enclosing function's `const` parameter,
    /// or a value only a run finds (LEX-12), fails as it runs.
    fn failing_constants(&mut self, selected: &Selected, sites: &[Option<Site>]) {
        if self.modes.graph() || self.modes.value_code() {
            return;
        }
        let &Selected {
            arguments,
            generics,
            signature: Some(signature),
            ..
        } = selected
        else {
            return;
        };
        let map: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(generics)
            .collect();
        for (index, argument) in arguments.iter().enumerate() {
            let Some(parameter) = argument
                .parameter
                .and_then(|slot| signature.parameters.get(slot))
                .filter(|parameter| parameter.constant)
            else {
                continue;
            };
            if matches!(
                argument.value.kind,
                ExprKind::Literal(_)
                    | ExprKind::EnumMember { .. }
                    | ExprKind::Constant { .. }
                    | ExprKind::Local(_)
                    | ExprKind::Unread
            ) {
                continue;
            }
            let Some(source) = self
                .carried_site(sites.get(index).copied().flatten())
                .and_then(|site| self.env.program.at_site(site))
            else {
                continue;
            };
            let expected = substitute_within(&parameter.ty, &map);
            let what = format!("what the `const` parameter `{}` is given", parameter.name);
            self.report_failed_computation(source, &expected, argument.value.at, &what);
        }
    }

    /// Whether `value` is a constant expression where a constant is
    /// required of a call (FN-1, UNIT-13): a fixed value ([`Self::is_fixed`]),
    /// or what a value function, a constructor or an `if` makes of such.
    fn is_constant_expression(&self, value: &Expr) -> bool {
        if self.is_fixed(value, &[]) {
            return true;
        }
        let constant = |part: &Expr| self.is_constant_expression(part);
        match &value.kind {
            ExprKind::Call {
                callee, arguments, ..
            } => {
                self.calls_a_value_function(callee)
                    && arguments.iter().all(|argument| constant(&argument.value))
            }
            // A function given by its name; one written in place can read
            // what is around it.
            ExprKind::StaticCallable(callee) => self.calls_a_value_function(callee),
            // ERR-2, UNIT-13: ok and err construct a result.
            ExprKind::Tagged { payload, .. } => constant(payload),
            ExprKind::Construct { arguments, .. } => {
                arguments.iter().all(|argument| constant(&argument.value))
            }
            ExprKind::If {
                condition,
                then,
                otherwise: Some(otherwise),
                ..
            } => constant(condition) && constant(then) && constant(otherwise),
            ExprKind::Block {
                statements,
                value: Some(value),
                ..
            } => statements.is_empty() && constant(value),
            ExprKind::Widen(inner) => constant(inner),
            ExprKind::EnumFrom { value, .. } | ExprKind::NullRead { value, .. } => constant(value),
            ExprKind::Raised { result, .. } | ExprKind::OrNull { result, .. } => constant(result),
            ExprKind::Unary { operand, .. } => constant(operand),
            ExprKind::Binary { left, right, .. } => constant(left) && constant(right),
            ExprKind::Tuple(entries) | ExprKind::Sequence(entries) => entries.iter().all(constant),
            ExprKind::Pairs(entries) => entries
                .iter()
                .all(|(key, value)| constant(key) && constant(value)),
            ExprKind::Field { .. } | ExprKind::Index { .. } => self.is_constant_read(value),
            _ => false,
        }
    }

    /// Whether `value` is a read FN-1 admits: of a field or a part of a time
    /// of, or of an entry at a constant index of, a named fixed value or such
    /// a read. What is written in place is no base of one, `[1][0]`.
    fn is_constant_read(&self, value: &Expr) -> bool {
        let admitted = Projection {
            // A native type's property is the runtime's to give (NATIVE-6).
            field: &|of| {
                !matches!(
                    of,
                    Type::Named {
                        kind: NamedKind::Native,
                        ..
                    }
                )
            },
            index: &|index| self.is_constant_expression(index),
            name: &|base| self.is_fixed_name(base, &[]),
        };
        admitted.admits(value)
    }

    /// Whether `callee` is a value function or a value candidate.
    fn calls_a_value_function(&self, callee: &Callee) -> bool {
        // GEN-16b: outside graph composition only value candidates
        // answer a requirement. FN-1 checks fixed arguments here.
        matches!(callee, Callee::Required { .. })
            || callee.declaration().is_some_and(|(module, declaration)| {
                let declared = &self.env.program.modules[module].declarations[declaration];
                declared.kind.role() == Some(Role::Value)
            })
    }

    /// True when `value` is a constant expression (FN-1): "of literals,
    /// enum members, constants (UNIT-13), generic value parameters, and
    /// the enclosing function's own `const` parameters." CTRL-16 also
    /// supplies constants from active unrolled passes to range bounds.
    pub(super) fn is_fixed(&self, value: &Expr, range_bindings: &[LocalId]) -> bool {
        fixed_expression(value, &|read| self.is_fixed_name(read, range_bindings))
    }

    /// True when `read` is a name that is fixed: one of `range_bindings`, or a
    /// `const` parameter of the enclosing function.
    fn is_fixed_name(&self, read: &Expr, range_bindings: &[LocalId]) -> bool {
        if let ExprKind::Local(local) | ExprKind::Narrowed(local) = read.kind {
            return range_bindings.contains(&local)
                || self
                    .env
                    .signature
                    .parameters
                    .get(local)
                    .is_some_and(|parameter| parameter.constant);
        }
        // A reread substitutes the aggregate at the const parameter's
        // use. Its lexical binding still identifies that fixed base.
        !self.env.inputs.const_inputs.is_empty()
            && self
                .retained_operand(Read::Projection, read.at)
                .map(Written::retain)
                .filter(|node| node.is_name())
                .and_then(|node| self.source_local(&node))
                .is_some_and(|local| {
                    self.env
                        .inputs
                        .const_inputs
                        .iter()
                        .any(|(parameter, _)| *parameter == self.flow.locals()[local].at)
                })
    }

    /// TIME-8: "giving one to a parameter of its type [is a use]". A
    /// parameter written as a generic parameter or `any` is of no one
    /// type: it takes any, and what the function does with its
    /// argument, keep it in a list say, it would do with the
    /// capability. Such a parameter takes none (owner's decision of
    /// 2026-11-16 on hhenson/hgl_spec#73, question 5).
    ///
    /// The call is read, so each argument is known for the parameter it
    /// is given to: of a function, or of the candidate an operator's
    /// call or a symbol selected. A capability given to a parameter of
    /// another type written out does not fit it, and is reported as any
    /// value is (EXPR-5).
    fn capabilities_given(&mut self, selected: &Selected) {
        let &Selected {
            arguments,
            signature,
            ..
        } = selected;
        let Some(signature) = signature else {
            return;
        };
        let mut given: Vec<(Location, String, String)> = Vec::new();
        for argument in arguments {
            let (Some(parameter), Some(capability)) = (
                argument
                    .parameter
                    .and_then(|index| signature.parameters.get(index)),
                self.capability_of(&argument.value),
            ) else {
                continue;
            };
            // `T?` and `any?` take what `T` and `any` take, or null.
            let mut written = &parameter.ty;
            while let Type::Nullable(inner) = written {
                written = inner;
            }
            let open = match written {
                Type::Parameter { .. } => "a generic parameter",
                Type::Scalar(Scalar::Any) => "`any`",
                _ => continue,
            };
            given.push((
                argument.value.at,
                self.flow.locals()[capability].name.clone(),
                format!("`{}` is written as {open}", parameter.name),
            ));
        }
        for (at, capability, parameter) in given {
            self.results.diagnostics.emit(
                error(
                    Category::Injectable,
                    codes::CAPABILITY_AS_VALUE,
                    at,
                    format!(
                        "`{capability}` is a capability, and is given only to a parameter of \
                         its type: {parameter}"
                    ),
                    "TIME-8",
                )
                .with_note("a parameter that takes any type takes no capability"),
            );
        }
    }
}

/// The key of the global store under which a run keeps its output
/// (core's CRUN-8).
const RUN_OUTPUT_KEY: &str = "run.output";

/// Whether a typed expression of fixed bindings meets FN-1.
pub(crate) fn fixed_expression(value: &Expr, fixed_binding: &dyn Fn(&Expr) -> bool) -> bool {
    let fixed = |operand: &Expr| fixed_expression(operand, fixed_binding);
    match &value.kind {
        ExprKind::Literal(_)
        | ExprKind::EnumMember { .. }
        | ExprKind::GenericValue { .. }
        | ExprKind::Constant { .. } => true,
        ExprKind::Local(_) | ExprKind::Narrowed(_) => fixed_binding(value),
        ExprKind::Field { .. } | ExprKind::Index { .. } => fixed_read(value, fixed_binding),
        ExprKind::Widen(inner) => fixed(inner),
        // ERR-12 and ERR-15 read the argument's existing value.
        ExprKind::Raised { result, .. } | ExprKind::OrNull { result, .. } => fixed(result),
        ExprKind::NullRead { value, .. } => fixed(value),
        // `Side(N)`, of what is fixed: the member is fixed too.
        ExprKind::EnumFrom { value, .. } | ExprKind::DeferredEnumFrom(value) => fixed(value),
        ExprKind::Unary { operand, .. } => fixed(operand),
        ExprKind::Binary { left, right, .. } => fixed(left) && fixed(right),
        ExprKind::DeferredNegation {
            configuration,
            operand,
            ..
        } => {
            fixed(operand)
                && configuration
                    .iter()
                    .all(|entry| entry.value.as_ref().is_some_and(fixed))
        }
        ExprKind::DeferredBinary {
            left,
            configuration,
            right,
            ..
        } => {
            fixed(left)
                && fixed(right)
                && configuration
                    .iter()
                    .all(|entry| entry.value.as_ref().is_some_and(fixed))
        }
        // A symbol over constants: `-1`, `1 + 2`.
        ExprKind::Call {
            arguments,
            form: Form::Binary(_) | Form::Unary(_),
            ..
        } => arguments.iter().all(|argument| fixed(&argument.value)),
        ExprKind::Tuple(entries) | ExprKind::Sequence(entries) => entries.iter().all(fixed),
        ExprKind::Pairs(entries) => entries
            .iter()
            .all(|(key, value)| fixed(key) && fixed(value)),
        _ => false,
    }
}

/// A read of what is fixed that is written with literals, names and symbols.
fn fixed_read(value: &Expr, fixed_binding: &dyn Fn(&Expr) -> bool) -> bool {
    let admitted = Projection {
        // Native properties also use Field in HIR (NATIVE-6). Those of a
        // scalar are the language's own (TYPE-2, TYPE-24).
        field: &|of| {
            matches!(
                of,
                Type::Named {
                    kind: NamedKind::Struct,
                    ..
                }
            ) || !of.scalar_properties().is_empty()
        },
        index: &|index| fixed_expression(index, fixed_binding),
        name: fixed_binding,
    };
    admitted.admits(value)
}

/// FN-1 restricts the base of a projection to a named fixed value or an
/// admitted read. An index is itself a constant expression.
struct Projection<'a> {
    /// Whether a field or a property of a value of this type is admitted.
    field: &'a dyn Fn(&Type) -> bool,
    /// Whether this is a constant index.
    index: &'a dyn Fn(&Expr) -> bool,
    /// Whether this names what is fixed.
    name: &'a dyn Fn(&Expr) -> bool,
}

impl Projection<'_> {
    /// Whether `value` is a name that is fixed, or an admitted read of one.
    fn admits(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::Constant { .. } | ExprKind::GenericValue { .. } => true,
            ExprKind::Field { base, .. } => {
                let payload = match &base.ty {
                    Type::Atomic(payload) => &**payload,
                    other => other,
                };
                (self.field)(payload) && self.admits(base)
            }
            ExprKind::Index { base, index } => self.admits(base) && (self.index)(index),
            ExprKind::Raised { result, .. } | ExprKind::OrNull { result, .. } => {
                self.admits(result)
            }
            ExprKind::NullRead { value, .. } => self.admits(value),
            _ => (self.name)(value),
        }
    }
}
