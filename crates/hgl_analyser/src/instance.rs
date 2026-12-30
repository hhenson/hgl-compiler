//! A generic declaration for the types of one call of it (GEN-2,
//! GEN-16).
//!
//! A generic declaration is typed once, with each generic parameter
//! standing for itself: the `T` of
//!
//! ```text
//! fn sum<T>(a: T, b: T) -> T requires add_(T, T) -> T => add_(a, b)
//! ```
//!
//! is the type of `a`, and the body's `add_(a, b)` is recorded as an
//! operation the declaration requires, with no candidate
//! ([`Callee::Required`]). A call says what `T` is there, and what
//! answers the requirement ([`Answer`]).
//!
//! A target with no generics of its own writes such a declaration once
//! for each set of types it is called with. [`Program::make_instance`]
//! gives it what to write, once for each instance
//! ([`crate::instance_set`]): the signature and the body with each generic
//! parameter replaced by what it stands for at one call, and each
//! required operation replaced by the call of the candidate that
//! answers it there. `sum(1.5, 2.5)` gives
//!
//! ```text
//! fn sum(a: f64, b: f64) -> f64 => <core's add_(f64, f64)>(a, b)
//! ```
//!
//! The body was checked under its stated requirements (GEN-7), and
//! each call recorded the candidates that meet them: this puts the two
//! together. One call is read again: a call of an operator that a
//! membership the declaration states authorises, `requires T in {i64,
//! f64}`, is the call of the candidate it selects with the instance's
//! types (GEN-7: "Each instance then selects its own candidate";
//! [`crate::values::Selecting`]).

use crate::const_inputs::ConstInputs;
use crate::constant::ConstantLiterals;
use crate::layout_queries::LayoutChecks;
use crate::obligations::ObligationReading;
use crate::obligations::ObligationReads;
use crate::obligations::Obligations;
use crate::substitution::Specialization;
use crate::values::ContextualPacks;
use crate::values::OperatorDefaultReads;
use easy_ext::ext;
use std::cell::RefCell;
use std::collections::HashSet;

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

pub(crate) use crate::declared::placed;
use crate::declared::substitute_within;
use crate::hir::{
    AnonymousFunction, Answer, Body, Callee, ConfigurationRead, DefaultExpr, Expectations, Expr,
    ExprKind, Local, Node, NodeMut, PackInput, Stmt, TypePackArgument, Value, ValueCategory,
    walk_statement_nodes, walk_statement_nodes_mut, walk_statements, walk_statements_mut,
};
use crate::program::{LocalKind, Phase, Program, Role};
use crate::types::{Argument, Constant, ConstantValue, Detail, Parameter, Scalar, Signature, Type};

/// Where each generic parameter of a declaration is declared, with what
/// it stands for at one call.
type Map<'a> = [(Location, &'a Argument)];

use crate::values::PackTypes;

pub use crate::instance_set::InstanceInputs;
pub(crate) use crate::instance_set::{CheckedInstance, ResultUseChecks};

/// The enclosing declaration and the arguments common to its body and
/// any anonymous bodies written inside it.
pub(crate) struct InstanceArguments<'a> {
    program: &'a Program,
    declaration: (usize, usize),
    generics: &'a [Argument],
    types: &'a Map<'a>,
    packs: &'a PackTypes<'a>,
    type_packs: &'a [TypePackArgument],
    pack_inputs: &'a [PackInput],
    constants: &'a [crate::ConstInput],
    test_candidates: Option<crate::TestCandidateScope>,
    requirements: &'a [Answer],
    /// The calls of what is placed that each instance selects for itself
    /// (GEN-7): the body's, or its `expect` lines' (FN-20).
    selections: &'a [crate::values::Selecting],
    /// Whether nothing else reports what `selections` reject: the calls of a
    /// default are in no body (GEN-7e).
    unwalked: bool,
    diagnostics: &'a RefCell<Diagnostics>,
    changed_results: RefCell<Vec<Location>>,
    parameter_sites: RefCell<Vec<Location>>,
}

impl InstanceArguments<'_> {
    /// EXPR-34: contextual arguments may rely on an enclosing proof.
    fn project_argument_facts(&self, kind: &mut ExprKind) {
        let contextual = match kind {
            ExprKind::Call {
                callee: Callee::Function { contextual, .. },
                ..
            } => Some(contextual),
            ExprKind::Construct { pending, .. } => Some(&mut pending.contextual),
            _ => None,
        };
        if let Some(arguments) = contextual {
            for fact in arguments
                .iter_mut()
                .flat_map(|argument| &mut argument.facts)
            {
                if let crate::hir::ArgumentFact::Struct(_, ty) = fact {
                    *ty = self.project(ty);
                }
            }
        }
    }

    fn project(&self, ty: &Type) -> Type {
        if ty.any_part(
            &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
            &|constant| constant.value.key().is_none(),
        ) {
            self.program
                .resolve_instance_type(self.packs.project(ty, self.types).unwrap_or(Type::Unknown))
        } else {
            // A reread can already supply a concrete type. Substitution's
            // growth bound applies only when there is something to place.
            ty.clone()
        }
    }
}

/// Defaults with an instance's arguments in place.
#[ext(InstanceDefaults)]
impl Program {
    /// Places the operator's generic arguments in a checked configuration default.
    /// Its declaration references still name the operator's defining scope (UNIT-7).
    /// The selected configuration parameter gives the default its type (UNIT-8).
    pub fn specialize_operator_default(
        &self,
        default: &DefaultExpr,
        operator: (usize, usize),
        generics: &[Argument],
        type_packs: &[TypePackArgument],
        parameter: &Parameter,
        diagnostics: &mut Diagnostics,
    ) -> DefaultExpr {
        let packs = self.operator_default_packs(operator, generics, type_packs);
        self.specialize_parameter_default(
            default,
            operator,
            generics,
            &packs,
            parameter,
            diagnostics,
        )
    }

    /// GEN-6g: the operator's default that a call of the candidate `callee`
    /// gives `parameter`, at `slot` and of the type this call gives it, where
    /// it is left out. `None` for a `T?` that does not admit it, which has
    /// the `null` it has of itself (UNIT-8).
    pub fn inherited_default(
        &self,
        callee: &Callee,
        slot: usize,
        parameter: &Parameter,
    ) -> Option<&DefaultExpr> {
        let default = self.operators_default(callee, slot)?;
        if let Callee::Candidate {
            operator,
            operator_generics,
            operator_type_packs,
            ..
        } = callee
            && matches!(parameter.ty, Type::Nullable(_))
        {
            let mut reports = Diagnostics::new();
            self.specialize_operator_default(
                default,
                *operator,
                operator_generics,
                operator_type_packs,
                parameter,
                &mut reports,
            );
            // A default that fails in another way is of a type the
            // parameter admits: `null` does not stand for it.
            let refused = |report: &Diagnostic| report.category == Category::Type;
            if reports.has_errors() && reports.as_slice().iter().all(refused) {
                return None;
            }
        }
        Some(default)
    }

    /// Places a default in its defining callable's scope and fits it
    /// against the selected parameter type (UNIT-7, UNIT-8). A cold type
    /// query or pack-key guard receives the call's bound type packs
    /// (GEN-10, TYPE-18, CTRL-16).
    pub fn specialize_parameter_default(
        &self,
        default: &DefaultExpr,
        operator: (usize, usize),
        generics: &[Argument],
        type_packs: &[TypePackArgument],
        parameter: &Parameter,
        diagnostics: &mut Diagnostics,
    ) -> DefaultExpr {
        let Detail::Callable(signature) = &self.modules[operator.0].details[operator.1] else {
            return default.clone();
        };
        let types: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(generics)
            .collect();
        let mut uses = Vec::new();
        default.value.walk(&mut |value| match &value.kind {
            ExprKind::Call { callee, .. } => required_uses(callee, value.at, &mut uses),
            ExprKind::StaticCallable(callee) => required_uses(callee, value.at, &mut uses),
            _ => {}
        });
        // UNIT-8, EXPR-5: a literal's declaration-time type is provisional
        // when the omitted parameter was generic. Read its default root again
        // once the selected parameter supplies a concrete context.
        // GEN-7l: a default that names a generic value parameter is read
        // again too, since the argument can decide what a rule asks of it.
        // EXPR-7: keep settled packs even when placing the default without
        // a second reading. They supply the length for a tuple index.
        // GEN-16: a call that the declaration's `requires` answers keeps
        // that answer, which a second reading would select anew.
        let named = |given: &dyn Fn(&crate::GenericParameter) -> bool| -> Vec<Location> {
            (signature.generics.iter().filter(|generic| given(generic)))
                .map(|generic| generic.at)
                .collect()
        };
        let own = named(&|_| true);
        let values = named(&|generic| matches!(generic.kind, crate::GenericKind::Value(_)));
        // GEN-7r: the callee may have left a whole conjunct to this
        // instance, even when it has no direct operator answer to pass on.
        let deferred = || {
            let owner = self.modules[operator.0].declarations[operator.1].typing_owner();
            let at = default.value.at;
            self.deferred_in(owner).iter().any(|use_| {
                use_.entry == crate::obligations::Entry::Select
                    && use_.at.file == at.file
                    && at.span.start <= use_.at.span.start
                    && use_.at.span.end <= at.span.end
            })
        };
        let packs = named(&|generic| matches!(generic.kind, crate::GenericKind::Pack { .. }));
        let settled = crate::values::default_arguments_settled(default, &own, generics, type_packs);
        let names_packs = settled && default.names_generic_parameter(&packs);
        let reread = default.needs_contextual_specialization(&parameter.ty)
            || settled
                && (uses.is_empty() && (default.names_generic_parameter(&values) || names_packs)
                    || deferred());
        let type_packs = if reread || names_packs {
            type_packs
        } else {
            &[]
        };
        let reports = RefCell::new(Diagnostics::new());
        let requirements = if uses.is_empty() {
            Vec::new()
        } else {
            crate::values::operator_default_answers(
                self,
                operator,
                generics,
                &uses,
                &mut reports.borrow_mut(),
            )
        };
        let packs = PackTypes::new(&signature.generics, type_packs);
        let instance = InstanceArguments {
            program: self,
            declaration: operator,
            generics,
            types: &types,
            packs: &packs,
            type_packs,
            pack_inputs: &[],
            constants: &[],
            test_candidates: None,
            requirements: &requirements,
            selections: self.modules[operator.0]
                .default_selecting
                .get(operator.1)
                .map_or(&[], Vec::as_slice),
            unwalked: true,
            diagnostics: &reports,
            changed_results: RefCell::new(Vec::new()),
            parameter_sites: RefCell::new(Vec::new()),
        };
        // UNIT-7: a default has no formal parameters in scope. Run the
        // same membership-based selection here as in a specialized body.
        // GEN-6g, UNIT-8, EXPR-5: also reread when a non-generic operator's
        // aggregate-literal default (such as `any? = [1]`) or an unbound
        // operator parameter receives a concrete candidate parameter type.
        // GEN-6b.4, TYPE-8: skip rereading a non-generic operator's default
        // when the candidate only boxes it into `any` / `any?`, preserving
        // the operator's concrete aggregate type (e.g. `list<i64> = []`,
        // `list<f64> = [1]`).
        let boxes_any = matches!(&parameter.ty, Type::Scalar(Scalar::Any))
            || matches!(
                &parameter.ty,
                Type::Nullable(inner) if matches!(**inner, Type::Scalar(Scalar::Any))
            );
        let mut body = if reread && (!generics.is_empty() || !boxes_any) {
            crate::values::reread_parameter_default(
                self,
                operator,
                default,
                crate::values::ParameterDefaultRead::Specialization {
                    arguments: generics,
                    type_packs,
                    expected: &parameter.ty,
                    project: &|ty| instance.project(ty),
                },
                &mut reports.borrow_mut(),
            )
            .unwrap_or_else(|| default.clone())
        } else {
            default.clone()
        }
        .into_body();
        self.place_body(&mut body, &instance, &[]);
        crate::values::record(self, &mut body, false);
        let mut default = DefaultExpr::from_body(body);
        let reports = reports.into_inner();
        for report in reports.as_slice() {
            if !diagnostics.as_slice().contains(report) {
                diagnostics.emit(report.clone());
            }
        }
        if !reports.has_errors() {
            default.value = crate::values::fit_operator_default(
                self,
                operator,
                default.value,
                parameter,
                diagnostics,
            );
        }
        default
    }
}

/// A body read again for the arguments of one call.
#[ext(InstanceReads)]
impl Program {
    /// Instantiate a body and report any configuration that fails to fit
    /// the selected candidate (FN-18, GEN-16). Collect new body reports
    /// separately so the instance walk can point them at its caller (GEN-7).
    /// Only [`Program::make_instance`] calls this: every other stage reads
    /// the instance it made.
    pub(crate) fn checked_instance(
        &self,
        (module, declaration): (usize, usize),
        generics: &[Argument],
        requirements: &[Answer],
        inputs: InstanceInputs<'_>,
        diagnostics: &RefCell<Diagnostics>,
        body_diagnostics: &mut Diagnostics,
    ) -> Option<CheckedInstance> {
        let declared = self.modules.get(module)?;
        let Some(Detail::Callable(signature)) = declared.details.get(declaration) else {
            return None;
        };
        let body = declared.bodies.get(declaration)?.as_ref()?;
        let map: Vec<(Location, &Argument)> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(generics)
            .collect();
        let packs = PackTypes::new(&signature.generics, inputs.type_packs);
        let project = |ty: &Type| {
            self.resolve_instance_type(packs.project(ty, &map).unwrap_or(Type::Unknown))
        };
        let mut taken = Signature {
            generics: Vec::new(),
            parameters: signature
                .parameters
                .iter()
                .map(|parameter| Parameter {
                    ty: project(&parameter.ty),
                    ..parameter.clone()
                })
                .collect(),
            result: signature.result_at_call(generics).map(project),
            reference: signature.reference,
        };
        let mut body = body.clone();
        let temporal = declared.declarations[declaration].kind.role() == Some(Role::Temporal);
        let functions = hidden_captures(self, inputs.functions, &mut taken, &mut body, temporal);
        let pending_forwards = inputs
            .pack_inputs
            .filter(|_| crate::values::has_forwarded_calls(&body));
        let arguments = InstanceArguments {
            program: self,
            declaration: (module, declaration),
            generics,
            types: &map,
            packs: &packs,
            type_packs: inputs.type_packs,
            pack_inputs: pending_forwards.unwrap_or_default(),
            constants: inputs.constants,
            test_candidates: inputs.test_candidates,
            requirements,
            selections: selecting(self, (module, declaration)),
            unwalked: false,
            diagnostics,
            changed_results: RefCell::new(Vec::new()),
            parameter_sites: RefCell::new(Vec::new()),
        };
        let graph = declared.phases.get(declaration) == Some(&Some(Phase::Graph));
        let mut reread_sources = None;
        let mut reread_body = false;
        let mut dropped = Vec::new();
        let mut selected_pack_branches = Vec::new();
        let mut branch_types = Vec::new();
        let reread_inputs = InstanceInputs {
            functions: &functions,
            pack_inputs: pending_forwards,
            ..inputs
        };
        // GEN-7, steps 2 and 3 of hgl-compiler#1040: the instance reads
        // its body again where the declaration recorded an obligation
        // that needs a reading with these inputs, and only there.
        let given = crate::obligations::Given {
            generics,
            inputs: &inputs,
            functions: !functions.is_empty(),
            pack_entries: pending_forwards.is_some(),
            signature: &taken,
        };
        if self
            .obligations((module, declaration))
            .iter()
            .any(|obligation| obligation.needs_reading(self, (module, declaration), &given))
            && let Some(reread) = crate::values::reread_instance_body(
                self,
                (module, declaration),
                (&taken, &map),
                reread_inputs,
                &project,
                body_diagnostics,
            )
        {
            body = reread.body;
            arguments.parameter_sites.replace(reread.parameter_sites);
            reread_sources = Some(reread.sources);
            dropped = reread.dropped;
            selected_pack_branches = reread.branches;
            branch_types = reread.branch_types;
            reread_body = true;
        }
        let recheck = graph
            && (inputs.test_candidates.is_some()
                || !declared.selecting[declaration].is_empty()
                || self.has_contextual_pack((module, declaration))
                || !requirements.is_empty()
                || pending_forwards.is_some()
                || declared.graph_return_checks[declaration].is_some()
                // ERR-7, FN-17: what the instance is given for a function
                // parameter decides whether its captured call is temporal.
                || (!functions.is_empty() && crate::instance_set::captures_function_parameter(&body)));
        let pending = |body: &Body, sources: Option<crate::values::ReadSources>| {
            recheck.then(|| {
                let sources = sources
                    .or_else(|| {
                        self.graph_sources
                            .get(&declared.declarations[declaration].typing_owner())
                            .cloned()
                    })
                    .unwrap_or_default();
                crate::values::GraphDestinations::pending(body, sources)
            })
        };
        let mut destinations = pending(&body, reread_sources);
        let mut result_uses = None;
        let before = diagnostics.borrow().len();
        self.place_body(&mut body, &arguments, &functions);
        let changed_results = std::mem::take(&mut *arguments.changed_results.borrow_mut());
        if !changed_results.is_empty() {
            // GEN-7: the original body used the admitting candidate's
            // result. Read its uses with the selected type in place,
            // including inferred locals and the calls that consume them.
            let mut reports = Diagnostics::new();
            if let Some(reread) = crate::values::reread_instance_body(
                self,
                (module, declaration),
                (&taken, &map),
                reread_inputs,
                &project,
                &mut reports,
            ) {
                diagnostics.borrow_mut().truncate(before);
                body = reread.body;
                reread_sources = Some(reread.sources);
                dropped = reread.dropped;
                selected_pack_branches = reread.branches;
                branch_types = reread.branch_types;
                reread_body = true;
                destinations = pending(&body, reread_sources);
                arguments.parameter_sites.replace(reread.parameter_sites);
                self.place_body(&mut body, &arguments, &functions);
            }
            result_uses = Some(ResultUseChecks {
                changed_results,
                reports,
            });
        }
        // CTRL-6: populate switch case values resolved by placement before
        // instance return-coverage checks and lowering read them (GEN-13).
        if !reread_body {
            crate::values::resolve_placed_switch_labels(self, &mut body);
        }
        // FN-3, FN-6: what each expression is, and which calls are
        // lifted, with the candidates in place, which the generic body
        // could not say of an operation it requires or a pack it forwards.
        if let Some(destinations) = destinations {
            destinations.settle(
                self,
                (module, declaration),
                (&taken, &map, inputs.test_candidates),
                &mut body,
                body_diagnostics,
                &|expression| self.place(expression, &arguments, &functions),
            );
        } else {
            crate::values::record(self, &mut body, graph);
        }
        // TIME-7, TYPE-16: a `yield` of a body kept from the generic
        // reading has the publication that reading gave it, from types
        // that were then `T`: `delta<atomic<T>>` is a delta there and the
        // whole at `T = Quote`. Decided again with the instance's types.
        // A reread read each yield with them already.
        if !reread_body && let Some(result) = &taken.result {
            walk_statement_nodes_mut(&mut body.statements, &mut |node| {
                if let NodeMut::Statement(Stmt::Yield {
                    value, publication, ..
                }) = node
                {
                    *publication = crate::values::republished(self, result, &value.ty);
                }
            });
        }
        // CTRL-6: labels a generic pass could not judge (a generic value
        // parameter, CTRL-12) come to the value the call gives them once
        // placed (GEN-13); two of one value reject in the instance. A
        // reread judged the labels from the store with the concrete
        // values already, and reported them with the body's other checks.
        let mut label_reports = Diagnostics::new();
        if !reread_body {
            crate::values::check_instance_switch_labels(self, &body, &mut label_reports);
        }
        // FN-20, GEN-7: the `expect` lines, read again with the
        // instance's types and inputs and then placed as the body is.
        // What only the instance decides is judged there: the type a
        // selected candidate gives (I3), a result's failure type
        // (`result.propagation_type`), a dependent pattern (FMT-3), the
        // labels of a `switch` (CTRL-6), and a pack's entries (FN-8,
        // FN-19), which the lines read whether or not the body does.
        let has_lines = declared
            .expectations
            .get(declaration)
            .is_some_and(|lines| !lines.lines.is_empty());
        let expectations = has_lines
            .then(|| {
                crate::values::reread_instance_expectations(
                    self,
                    (module, declaration),
                    (&taken, &map),
                    InstanceInputs {
                        functions: &functions,
                        ..inputs
                    },
                    &project,
                    body_diagnostics,
                    &mut dropped,
                )
            })
            .flatten()
            .and_then(|lines| {
                // The lines' own pack entries, which an anonymous
                // function written in them carries (FN-17, FN-19), and
                // not the body's: the body may forward none.
                let placing = InstanceArguments {
                    selections: declared
                        .expect_selecting
                        .get(declaration)
                        .map_or(&[], Vec::as_slice),
                    pack_inputs: inputs.pack_inputs.unwrap_or_default(),
                    changed_results: RefCell::new(Vec::new()),
                    parameter_sites: RefCell::new(Vec::new()),
                    ..arguments
                };
                self.placed_expectations(&lines, &placing, &functions)
            });
        Some(CheckedInstance {
            signature: taken,
            body,
            parameter_sites: arguments.parameter_sites.into_inner(),
            expectations,
            reread_body,
            dropped,
            selected_pack_branches,
            branch_types,
            result_uses,
            label_reports,
        })
    }

    /// Specialize one lexical body using its own local table. A call
    /// a generic candidate or membership authorizes is selected with
    /// the instance's types in place (GEN-5 and GEN-7), including in an
    /// anonymous body.
    pub(crate) fn place_body(
        &self,
        body: &mut Body,
        instance: &InstanceArguments<'_>,
        functions: &[(usize, Callee)],
    ) {
        for local in &mut body.locals {
            local.ty = instance.project(&local.ty);
        }
        walk_statements_mut(&mut body.statements, &mut |expression| {
            self.place(expression, instance, functions);
        });
        let changed = crate::values::select_in_instance(
            self,
            instance.declaration,
            instance.generics,
            instance.packs,
            instance.test_candidates,
            instance.selections,
            body,
            instance.unwalked.then_some(instance.diagnostics),
            &|call| call.walk_mut(&mut |inner| self.place(inner, instance, functions)),
        );
        instance.changed_results.borrow_mut().extend(changed);
        let (module, declaration) = instance.declaration;
        let node = self.modules[module].phases.get(declaration) == Some(&Some(Phase::Node));
        // ERR-12: a read a test proved not null is the payload of its
        // local's type. Where the instance's types make the two one, as a
        // `V?` of a `V` that is itself `i64?` is, the test narrowed
        // nothing and the read is the local's.
        let locals = &body.locals;
        walk_statements_mut(&mut body.statements, &mut |expression| {
            // EXPR-7, GEN-13: the first walk visits an index before its
            // operands. Only now has a generic position become a literal.
            if let ExprKind::Index { base, index } = &mut expression.kind {
                self.place_tuple_index(base, index);
            }
            if let ExprKind::Narrowed(local) = expression.kind
                && crate::values::non_null_read(&locals[local].ty).as_deref()
                    != Some(&expression.ty)
            {
                expression.kind = ExprKind::Local(local);
            }
            if node {
                place_hook_read(self, locals, expression);
            } else {
                place_connection_read(self, expression);
            }
        });
    }

    /// Writes out the `path` a service is given with where only the
    /// instance knows it, `quotes{path: P}` (SVC-3 item 2, SVC-3a item 3).
    pub(crate) fn place_path(
        &self,
        callee: &mut Callee,
        instance: &InstanceArguments<'_>,
        functions: &[(usize, Callee)],
    ) {
        let path = callee
            .service_options_mut()
            .and_then(|options| options.path.as_mut());
        if let Some(path) = path
            && !matches!(path.kind, ExprKind::Literal(_))
        {
            path.walk_mut(&mut |inner| self.place(inner, instance, functions));
            if let Some(text) = self.constant_text(path) {
                path.kind = ExprKind::Literal(Value::Str(text));
            }
        }
    }

    /// FN-20: a declaration's `expect` `lines` as one instance reads
    /// them (`values::reread_instance_expectations`), placed as its body
    /// is ([`Program::place_body`]): each call a membership authorises
    /// with the candidate the instance selects (GEN-7), and each call of
    /// a function parameter the function given (FN-17).
    ///
    /// `None` for a declaration with no line, and where a condition is
    /// still left with a part the instance does not decide
    /// ([`open_part`]): a target declines the instance then, and no line
    /// is left unchecked.
    pub(crate) fn placed_expectations(
        &self,
        lines: &Expectations,
        instance: &InstanceArguments<'_>,
        functions: &[(usize, Callee)],
    ) -> Option<Expectations> {
        if lines.lines.is_empty() {
            return None;
        }
        let mut body = lines.as_body();
        self.place_body(&mut body, instance, functions);
        // A condition is value code, in a graph too (FN-20).
        crate::values::record(self, &mut body, false);
        let mut open = false;
        walk_within(&body.statements, true, &mut |expression, discarded| {
            open |= open_part(expression, discarded);
        });
        (!open).then(|| lines.with_body(body))
    }

    /// Puts the instance's arguments in place in an expression's type,
    /// in what it calls, and where it reads a generic value parameter.
    pub(crate) fn place(
        &self,
        expression: &mut Expr,
        instance: &InstanceArguments<'_>,
        functions: &[(usize, Callee)],
    ) {
        expression.ty = instance.project(&expression.ty);
        settle_widened(self, expression);
        // TYPE-18: a generic query holds the instance's operand type,
        // even though the literal's own type is always `Type`.
        if let ExprKind::Literal(Value::Type(ty)) = &mut expression.kind {
            **ty = instance.project(ty);
        }
        // EXPR-34: "S ... may name a generic parameter".
        if let ExprKind::StructTest { of, .. } | ExprKind::StructCast { of, .. } =
            &mut expression.kind
        {
            *of = instance.project(of);
        }
        instance.project_argument_facts(&mut expression.kind);
        // ERR-14 and ERR-15: the generic child can look nonnullable
        // before placement. A nullable child compares its own payload
        // with null and still fails if the endpoint is unset.
        if let ExprKind::OrNull {
            result,
            reader: false,
        } = &expression.kind
            && let ExprKind::CheckedChild {
                read,
                result: true,
                admitted,
            } = &result.kind
            && let Type::Result { value, .. } = instance.project(&result.ty)
            && matches!(*value, Type::Nullable(_))
        {
            expression.ty = *value;
            expression.kind = ExprKind::CheckedChild {
                read: read.clone(),
                result: false,
                admitted: *admitted,
            };
        }
        let (at, placed_type) = (expression.at, expression.ty.clone());
        // GEN-39g.2–3: a deferred branch may first expose a callback here.
        // Preserve its origin before replacing the parameter in either form.
        if matches!(
            crate::instance_set::called_or_referenced(expression),
            Some(Callee::Parameter { .. })
        ) {
            instance.parameter_sites.borrow_mut().push(at);
        }
        match &mut expression.kind {
            // GEN-13: a generic value parameter read as a value is the
            // constant the call gives it.
            ExprKind::GenericValue { at, .. } => {
                let given = instance
                    .types
                    .iter()
                    .find_map(|(declared, argument)| match argument {
                        Argument::Constant(given) if declared == at => Some(given),
                        _ => None,
                    });
                let read = given
                    .and_then(|given| self.constant(&given.value, &expression.ty, expression.at));
                if let Some(kind) = read {
                    expression.kind = kind;
                }
            }
            ExprKind::Call {
                callee, arguments, ..
            } => {
                let required = if let Callee::Required { configuration, .. } = callee {
                    Some(configuration.take())
                } else {
                    None
                };
                let callback = matches!(callee, Callee::Parameter { .. });
                self.place_target(callee, instance, functions);
                if callback {
                    self.place_callback_slots(callee, arguments);
                }
                // GEN-7: "In the instance the call is of the type its
                // selected candidate gives". A required call was typed by
                // its requirement, which may write no arrow or a wider
                // one; where its candidate gives another type, the body
                // is read again with that type in place.
                if required.is_some()
                    && let Some(actual) = self.candidate_result(callee)
                    && actual != placed_type
                {
                    instance.changed_results.borrow_mut().push(at);
                }
                if let Some(configuration) = required {
                    if let Callee::Required {
                        configuration: unresolved,
                        ..
                    } = callee
                    {
                        *unresolved = configuration;
                    } else {
                        self.place_required_arguments(callee, arguments, configuration, instance);
                    }
                }
                // GEN-6d, FN-17: materialize the promise at the callback
                // invocation, once its implementation has replaced the parameter.
                if callback
                    && let Some(actual) = self.candidate_result(callee)
                    && actual != placed_type
                {
                    wrap_callback_result(expression, actual);
                }
            }
            ExprKind::DeferredBinary {
                expected: Some(expected),
                ..
            }
            | ExprKind::DeferredNegation {
                expected: Some(expected),
                ..
            } => {
                **expected = substitute_within(expected, instance.types);
            }
            ExprKind::StaticCallable(callee) => {
                let callee = std::sync::Arc::make_mut(callee);
                self.place_target(callee, instance, functions);
                self.place_path(callee, instance, functions);
            }
            _ => {}
        }
    }

    /// FN-18: template slots omit a callback's defaulted configuration,
    /// which still occupies declaration slots once its target is known.
    pub(crate) fn place_callback_slots(
        &self,
        callee: &mut Callee,
        arguments: &mut Vec<crate::hir::Argument>,
    ) {
        let Some((module, declaration)) = callee.declaration() else {
            return;
        };
        let Detail::Callable(signature) = &self.modules[module].details[declaration] else {
            return;
        };
        if !signature
            .parameters
            .iter()
            .any(|parameter| parameter.configuration)
        {
            return;
        }
        let ordinary = signature
            .parameters
            .iter()
            .enumerate()
            .filter(|(_, parameter)| !parameter.configuration);
        for argument in arguments.iter_mut() {
            argument.parameter = argument
                .parameter
                .and_then(|index| ordinary.clone().nth(index).map(|(slot, _)| slot));
        }
        // SVC-3a items 2 and 3: each call of a service given
        // with options is a call that writes them.
        arguments.extend(callee.take_service_options(signature));
    }

    /// EXPR-7: normalize a negative constant tuple index once specialization
    /// fixes the tuple's element count (including in defaults with `GEN-16`
    /// required calls that are placed without rereading).
    pub(crate) fn place_tuple_index(&self, base: &Expr, index: &mut Expr) {
        let ExprKind::Literal(Value::Int(position)) = &mut index.kind else {
            return;
        };
        if *position >= 0 {
            return;
        }
        let payload = match &base.ty {
            Type::Atomic(inner) => inner.as_ref(),
            other => other,
        };
        if let Type::Tuple(elements) = payload
            && let Some(resolved) =
                crate::values::resolved_tuple_position(self, elements, *position)
        {
            *position = resolved;
        }
    }

    /// The result type a candidate gives with its generic arguments and
    /// packs in place: `None` for a callee that is no candidate, one
    /// that gives no result, or one whose result is not fully known.
    pub(crate) fn candidate_result(&self, callee: &Callee) -> Option<Type> {
        let Callee::Candidate {
            module,
            declaration,
            generics,
            type_packs,
            ..
        } = callee
        else {
            return None;
        };
        let Some(Detail::Callable(signature)) = self.modules[*module].details.get(*declaration)
        else {
            return None;
        };
        let map: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(generics)
            .collect();
        let packs = PackTypes::new(&signature.generics, type_packs);
        let result = signature.result_at_call(generics)?;
        let actual = self.resolve_instance_type(packs.project(result, &map).ok()?);
        let open = actual.any_part(
            &|part| {
                matches!(
                    part,
                    Type::Parameter { .. } | Type::PackMember { .. } | Type::Unknown
                )
            },
            &|constant| constant.value.key().is_none(),
        );
        (!open).then_some(actual)
    }

    /// A GEN-16 call records public parameter indices. The chosen
    /// candidate may arrange or add configuration slots (FN-18).
    pub(crate) fn place_required_arguments(
        &self,
        callee: &Callee,
        arguments: &mut [crate::hir::Argument],
        context: Option<Box<ConfigurationRead>>,
        instance: &InstanceArguments<'_>,
    ) {
        let Callee::Candidate {
            operator,
            module,
            declaration,
            generics,
            ..
        } = callee
        else {
            return;
        };
        let Some(Detail::Callable(public)) = self.modules[operator.0].details.get(operator.1)
        else {
            return;
        };
        let Some(Detail::Callable(candidate)) = self.modules[*module].details.get(*declaration)
        else {
            return;
        };
        let slots: Vec<_> = public.candidate_parameters(candidate).collect();
        let map: Vec<_> = candidate
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(generics)
            .collect();
        let context = context.map(|mut context| {
            context.result = context.result.map(|ty| instance.project(&ty));
            context
        });
        for argument in arguments {
            argument.parameter = argument
                .parameter
                .and_then(|index| slots.get(index).copied().flatten());
            let Some(parameter) = argument.parameter.map(|slot| &candidate.parameters[slot]) else {
                continue;
            };
            let Some(context) = context.as_deref().filter(|_| parameter.configuration) else {
                continue;
            };
            // This walk visits the call before each argument. Its type
            // is specialized here, while the expression still records
            // whether it was written as a literal or a generic constant.
            let actual = instance.project(&argument.value.ty);
            let expected = substitute_within(&parameter.ty, &map);
            if actual != expected {
                let mut value = argument.value.clone();
                value.ty = actual;
                argument.value = crate::values::fit_required_configuration(
                    self,
                    instance.declaration,
                    value,
                    &expected,
                    &parameter.name,
                    context,
                    &mut instance.diagnostics.borrow_mut(),
                );
            }
        }
    }

    pub(crate) fn place_target(
        &self,
        callee: &mut Callee,
        instance: &InstanceArguments<'_>,
        functions: &[(usize, Callee)],
    ) {
        if let Callee::Anonymous(function) = callee {
            let functions = inherited_functions(function, functions);
            let template = Type::Function(Box::new(function.template.clone()));
            if let Type::Function(template) = instance.project(&template) {
                function.template = *template;
            }
            let specialization = &mut function.specialization;
            // A type pack's slot holds a placeholder. Keep its concrete
            // type sequence and keys separately.
            let type_pack = |index| {
                instance
                    .type_packs
                    .iter()
                    .any(|pack| pack.parameter == index)
            };
            specialization.generics.extend(
                instance
                    .types
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| !type_pack(*index))
                    .map(|(_, (_, value))| (*value).clone()),
            );
            specialization
                .type_packs
                .extend_from_slice(instance.type_packs);
            specialization
                .pack_inputs
                .extend_from_slice(instance.pack_inputs);
            specialization.const_inputs.extend(
                instance
                    .constants
                    .iter()
                    .map(|input| (input.slot, input.key.clone())),
            );
            self.place_body(&mut function.body, instance, &functions);
            crate::values::record(self, &mut function.body, !function.template.value);
        } else {
            place_callee(callee, instance, functions);
            if let Callee::Function { type_packs, .. } | Callee::Candidate { type_packs, .. } =
                callee
            {
                for pack in type_packs {
                    instance.packs.place_forwarded(pack);
                }
            }
        }
    }

    /// OPS-2, ERR-12: reconstruct a box read at its own type before
    /// comparison or conversion to a forwarded parameter's type.
    pub(crate) fn box_operand(&self, value: &ConstantValue, at: Location) -> Option<Expr> {
        let (required, source) = match value {
            ConstantValue::BoxRead(required, source) => (*required, source.as_ref()),
            _ => (false, value),
        };
        let mut ty = Type::Scalar(Scalar::Any);
        if !required {
            ty = Type::Nullable(Box::new(ty));
        }
        Some(Expr {
            kind: self.constant(source, &ty, at)?,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        })
    }

    /// TYPE-14: lift a named nullable before deciding whether the
    /// destination also requires a null read (ERR-12).
    pub(crate) fn lifted_box(
        &self,
        payload: &Type,
        value: &ConstantValue,
        at: Location,
    ) -> Option<Expr> {
        let source = self.declared_constant(value, at)?;
        if !matches!(&source.ty, Type::Nullable(inner) if **inner == *payload) {
            return None;
        }
        Some(Expr {
            kind: ExprKind::NullableValue(Box::new(source)),
            ty: Type::Nullable(Box::new(Type::Scalar(Scalar::Any))),
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        })
    }

    /// A constant a generic value parameter is given, `value` of type
    /// `ty`, as the expression that reads it, written at `at`: `None`
    /// for one whose value is not held. A list, string set and tuple
    /// have each element as its own expression.
    pub(crate) fn constant(
        &self,
        value: &ConstantValue,
        ty: &Type,
        at: Location,
    ) -> Option<ExprKind> {
        // UNIT-13: retain the declaration's type when reading a name,
        // field or entry. TYPE-14, GEN-8: a payload becomes a nullable
        // value at the generic parameter's type.
        let read = match value {
            ConstantValue::Named { .. }
            | ConstantValue::Field(..)
            | ConstantValue::Entry(..)
            | ConstantValue::Octets { .. } => Some(self.declared_constant(value, at)?),
            ConstantValue::BoxRead(..) => Some(self.box_operand(value, at)?),
            ConstantValue::Boxed(payload, value, true) => self.lifted_box(payload, value, at),
            _ => None,
        };
        if let Type::Nullable(payload) = ty {
            let inner = match read {
                Some(read) if read.ty == *ty => return Some(read.kind),
                Some(read) if read.ty == **payload => read,
                Some(_) => return None,
                None if matches!(value, ConstantValue::Null) => Expr {
                    kind: ExprKind::Literal(Value::Null),
                    ty: ty.clone(),
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                },
                None => Expr {
                    kind: self.constant(value, payload, at)?,
                    ty: (**payload).clone(),
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                },
            };
            return Some(ExprKind::NullableValue(Box::new(inner)));
        }
        if let Some(read) = read {
            // ERR-12: a call can supply a present or absent optional box.
            if *ty == Type::Scalar(Scalar::Any)
                && matches!(&read.ty, Type::Nullable(inner) if **inner == *ty)
            {
                return Some(ExprKind::NullRead {
                    value: Box::new(read),
                    raise: crate::hir::Raise::Execution,
                    code: crate::hir::NULL_READ_CODE,
                });
            }
            return (read.ty == *ty).then_some(read.kind);
        }
        let element = |value: &ConstantValue, ty: &Type| -> Option<Expr> {
            Some(Expr {
                kind: self.constant(value, ty, at)?,
                ty: ty.clone(),
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            })
        };
        match value {
            ConstantValue::Binary(..) if *ty == Type::Scalar(Scalar::Bool) => {
                let (operator, left, right) = value.boxed_comparison(self)?;
                Some(ExprKind::Binary {
                    operator,
                    left: Box::new(self.box_operand(left, at)?),
                    right: Box::new(self.box_operand(right, at)?),
                    test_candidates: None,
                })
            }
            // TYPE-8, GEN-5k: reconstruct the typed payload before boxing
            // it. In particular a nullable needs its own NullableValue.
            ConstantValue::Boxed(payload, value, _) if *ty == Type::Scalar(Scalar::Any) => {
                Some(ExprKind::Widen(Box::new(element(value, payload)?)))
            }
            // TYPE-7: a member is known by its name, and the enum is
            // the parameter's type.
            ConstantValue::Member(named) => {
                let Type::Named {
                    module,
                    declaration,
                    ..
                } = ty
                else {
                    return None;
                };
                let Some(Detail::Enum(read)) = self.modules.get(*module)?.details.get(*declaration)
                else {
                    return None;
                };
                let member = read
                    .members
                    .iter()
                    .position(|member| member.name == named.name)?;
                Some(ExprKind::EnumMember {
                    module: *module,
                    declaration: *declaration,
                    member,
                })
            }
            ConstantValue::List(values) => {
                let Type::List { element: of, .. } = ty else {
                    return None;
                };
                values
                    .iter()
                    .map(|value| element(value, of))
                    .collect::<Option<Vec<Expr>>>()
                    .map(ExprKind::Sequence)
            }
            ConstantValue::StringSet(_) | ConstantValue::Set(_, _) | ConstantValue::Dict(_, _) => {
                self.keyed_constant(value, ty, at)
            }
            ConstantValue::Tuple(values) => {
                let Type::Tuple(elements) = ty else {
                    return None;
                };
                if elements.len() != values.len() {
                    return None;
                }
                values
                    .iter()
                    .zip(elements)
                    .map(|(value, of)| element(value, of))
                    .collect::<Option<Vec<Expr>>>()
                    .map(ExprKind::Tuple)
            }
            // A literal's value: an integer, a float, a string.
            value => value.literal().map(ExprKind::Literal),
        }
    }

    /// [`Self::constant`] of a set or a dictionary (EXPR-9): its members, or
    /// its entries, each as a value of what `of` says of it.
    pub(crate) fn keyed_constant(
        &self,
        value: &ConstantValue,
        of: &Type,
        at: Location,
    ) -> Option<ExprKind> {
        let part = |value: &ConstantValue, ty: &Type| -> Option<Expr> {
            Some(Expr {
                kind: self.constant(value, ty, at)?,
                ty: ty.clone(),
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            })
        };
        // Under `any`, each part says its own type.
        let other = matches!(of, Type::Scalar(Scalar::Any)).then_some(of);
        value.collection(of, other, &part)
    }

    /// The expression, at `at`, that reads a constant held by its name
    /// (UNIT-13), or a field or an entry of one: `settings`, `outer.inner`,
    /// `DATA[0]`. `None` for any other, and for one that is no compile-time
    /// constant (LEX-12).
    pub(crate) fn declared_constant(&self, value: &ConstantValue, at: Location) -> Option<Expr> {
        let (kind, ty) = match value {
            ConstantValue::Octets { read, .. } => return self.declared_constant(read, at),
            ConstantValue::Named {
                module,
                declaration,
                offset_left_out: false,
                ..
            } => {
                let Detail::Constant(ty) = self.modules.get(*module)?.details.get(*declaration)?
                else {
                    return None;
                };
                let (module, declaration) = (*module, *declaration);
                (
                    ExprKind::Constant {
                        module,
                        declaration,
                    },
                    ty.clone(),
                )
            }
            ConstantValue::Field(of, name, _) => {
                let base = self.declared_constant(of, at)?;
                // TYPE-2: a property of a date that a call computes.
                if let Type::Scalar(scalar) = base.ty {
                    let (member, property) = scalar.property(name)?;
                    let base = Box::new(base);
                    return Some(Expr {
                        kind: ExprKind::Field { base, member },
                        ty: property.ty(),
                        at,
                        category: ValueCategory::Unsettled,
                        widened: false,
                    });
                }
                let Type::Named {
                    module,
                    declaration,
                    ..
                } = &base.ty
                else {
                    return None;
                };
                let Detail::Struct(read) = self.modules.get(*module)?.details.get(*declaration)?
                else {
                    return None;
                };
                let member = read.members.iter().position(|field| field.name == *name)?;
                let ty = self.field_types(&base.ty)?.get(member)?.clone();
                let base = Box::new(base);
                (ExprKind::Field { base, member }, ty)
            }
            // EXPR-7: the value it is read from is not worked out, so an
            // index outside it fails where the read is evaluated.
            ConstantValue::Entry(of, key, _) => {
                let base = self.declared_constant(of, at)?;
                let (index, ty) = self.declared_entry(&base.ty, key, at)?;
                let (base, index) = (Box::new(base), Box::new(index));
                (ExprKind::Index { base, index }, ty)
            }
            _ => return None,
        };
        Some(Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        })
    }

    /// The index or key `key` of a constant of type `of`, written at `at`,
    /// and the type of the entry there (EXPR-7). A position of a tuple is
    /// given from its start.
    pub(crate) fn declared_entry(
        &self,
        of: &Type,
        key: &ConstantValue,
        at: Location,
    ) -> Option<(Expr, Type)> {
        let whole = Type::Scalar(Scalar::I64);
        let from_start;
        let mut key = key;
        let (key_type, entry) = match of {
            Type::List { element, .. } => (&whole, (**element).clone()),
            Type::Scalar(Scalar::Str) => (&whole, of.clone()),
            Type::Scalar(Scalar::Bytes) => (&whole, whole.clone()),
            Type::Dict { key, value } => (key.as_ref(), (**value).clone()),
            // The position selects the element's type.
            Type::Tuple(elements) => {
                let ConstantValue::Int(index) = *key else {
                    return None;
                };
                let position = crate::constant::position(index, elements.len())?;
                from_start = ConstantValue::Int(i64::try_from(position).ok()?);
                key = &from_start;
                (&whole, elements[position].clone())
            }
            _ => return None,
        };
        let key = Expr {
            kind: self.constant(key, key_type, at)?,
            ty: key_type.clone(),
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        };
        Some((key, entry))
    }
}

/// TYPE-12, TYPE-14: true where the `?` of a `ty?` can only mark omission,
/// as `ty` is no ordinary value type.
pub(crate) fn never_nullable(program: &Program, ty: &Type) -> bool {
    let optional = Type::Nullable(Box::new(ty.clone()));
    *crate::values::omission_removed(program, &optional) != optional
}

/// TYPE-14: a `T` marked widened to a `T?` is no `T` where the instance makes
/// `T` a nullable itself. Nor is one where it makes that `?` a mark of
/// omission, which is no part of what the place takes.
fn settle_widened(program: &Program, expression: &mut Expr) {
    let ty = &expression.ty;
    if expression.widened && (matches!(ty, Type::Nullable(_)) || never_nullable(program, ty)) {
        expression.widened = false;
    }
}

/// TYPE-14, ERR-12: a generic graph reads a `list<T>?` given where a `list<T>`
/// is taken. Where the instance makes that `?` a mark of omission the
/// connection publishes no null, and is given on as it is. A type whose `?`
/// marks omission is that of a connection alone (TYPE-12).
fn place_connection_read(program: &Program, expression: &mut Expr) {
    while let ExprKind::NullRead { value, .. } = &mut expression.kind
        && crate::values::omission_removed(program, &value.ty) != &value.ty
    {
        // The read's operand takes the read's place, and a unit its own.
        let read = std::mem::replace(&mut value.kind, ExprKind::Unread);
        *expression = Expr {
            kind: read,
            ty: value.ty.clone(),
            at: value.at,
            category: value.category,
            widened: value.widened,
        };
    }
}

/// TYPE-14: only the instance may know that an input's `?` marks omission.
/// The walk visits a use before its operands, so adjust the enclosing read
/// while its operand still has the generic body's projected type.
fn place_hook_read(program: &Program, locals: &[Local], expression: &mut Expr) {
    use crate::hir::BinaryOperator::{Equal, NotEqual};

    let omitted = |value: &Expr| {
        let local = value.local_read()?;
        let declared = &locals[local].ty;
        let published = crate::values::omission_removed(program, declared);
        (published != declared && (value.ty == *declared || value.ty == *published))
            .then_some((local, published))
    };
    match &mut expression.kind {
        // ERR-12: the implicit read of V? as V has no nullable layer
        // to take. A nullable payload inside an atomic belongs to V.
        ExprKind::NullRead { value, .. } => {
            if let Some((local, published)) = omitted(value)
                && expression.ty == *published
            {
                expression.kind = ExprKind::Local(local);
                expression.ty = crate::values::held_type(program, published);
            }
        }
        ExprKind::Binary {
            operator: Equal | NotEqual,
            left,
            right,
            ..
        } => {
            let tested = if matches!(left.kind, ExprKind::Literal(Value::Null)) {
                right
            } else if matches!(right.kind, ExprKind::Literal(Value::Null)) {
                left
            } else {
                return;
            };
            let Some((_, published)) = omitted(tested) else {
                return;
            };
            // ERR-14, ERR-15: as in compared_with_null, an incomplete
            // window or collection gives null instead of raising.
            let kind = match published {
                Type::RollingWindow { .. } => ExprKind::CheckedWindow(tested.clone()),
                Type::Dict { .. } | Type::List { size: None, .. } => {
                    ExprKind::CheckedWhole(tested.clone())
                }
                _ => return,
            };
            let held = crate::values::held_type(program, published);
            let result = Expr {
                kind,
                ty: Type::Result {
                    value: Box::new(held.clone()),
                    error: Box::new(Type::Error),
                },
                at: tested.at,
                category: tested.category,
                widened: false,
            };
            tested.kind = ExprKind::OrNull {
                result: Box::new(result),
                reader: false,
            };
            tested.ty = Type::Nullable(Box::new(held));
        }
        // TYPE-9, TYPE-11: keep the declaration for endpoint questions
        // and wiring, but read the value held in the hook.
        ExprKind::Local(_) => {
            if let Some((_, published)) = omitted(expression) {
                expression.ty = crate::values::held_type(program, published);
            }
        }
        _ => {}
    }
}

/// FN-17: a nested function that uses a static parameter also needs the
/// ordinary values its target captures. Relay only the captures used by
/// this scope or its descendants.
fn inherited_functions(
    function: &mut AnonymousFunction,
    enclosing: &[(usize, Callee)],
) -> Vec<(usize, Callee)> {
    if enclosing.is_empty() {
        return Vec::new();
    }
    let mut used = Vec::new();
    used_function_parameters(&function.body, &mut used);
    let mut functions: Vec<_> = enclosing
        .iter()
        .filter(|(slot, _)| used.contains(slot))
        .cloned()
        .collect();
    let inputs = function.template.parameters.len();
    let first_local = inputs + function.captures.len();
    let mut added = Vec::new();
    for (_, target) in &mut functions {
        // SVC-3a item 3 and MESH-9: carried options are now parameters
        // of the enclosing instance ([`hidden_captures`]).
        if let Some(options) = target.service_options_mut() {
            for (name, value) in options.captured_options_mut() {
                let ExprKind::Local(outer) = value.kind else {
                    continue;
                };
                let position = function
                    .captures
                    .iter()
                    .enumerate()
                    .position(|(index, &local)| {
                        local == outer && function.capture_pack_key(index).is_none()
                    });
                let offset = position.unwrap_or_else(|| {
                    function.captures.push(outer);
                    let mut name = format!("{name}_{outer}");
                    while function.body.locals.iter().any(|local| local.name == name) {
                        name.push('_');
                    }
                    added.push(carried_local(value, name));
                    function.captures.len() - 1
                });
                value.kind = ExprKind::Local(inputs + offset);
            }
            continue;
        }
        let Callee::Anonymous(target) = target else {
            continue;
        };
        let target_inputs = target.template.parameters.len();
        for index in 0..target.captures.len() {
            let captured = target.captures[index];
            let key = target.capture_pack_key(index);
            let position = function
                .captures
                .iter()
                .enumerate()
                .position(|(index, outer)| {
                    *outer == captured && function.capture_pack_key(index) == key
                });
            let offset = position.unwrap_or_else(|| {
                let offset = function.captures.len();
                function.captures.push(captured);
                if let Some(key) = key {
                    function.pack_captures.push((offset, key.clone()));
                }
                added.push(target.body.locals[target_inputs + index].clone());
                offset
            });
            target.captures[index] = inputs + offset;
        }
        target.pack_captures.clear();
    }
    if !added.is_empty() {
        let remapped: Vec<_> = (0..function.body.locals.len())
            .map(|local| {
                if local < first_local {
                    local
                } else {
                    local + added.len()
                }
            })
            .collect();
        crate::values::remap_locals(&mut function.body, &remapped);
        function.body.locals.splice(first_local..first_local, added);
    }
    functions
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

/// The calls of the body of `declaration` that each instance selects
/// for itself (GEN-7): none for one the program does not hold.
fn selecting(
    program: &Program,
    (module, declaration): (usize, usize),
) -> &[crate::values::Selecting] {
    program
        .modules
        .get(module)
        .and_then(|unit| unit.selecting.get(declaration))
        .map_or(&[], Vec::as_slice)
}

/// Visits each expression of `statements`, those of an anonymous
/// function's body written in them included, at any depth. `visit`
/// also hears whether the expression's value is discarded: a statement
/// of its own, a resultless call or a pack loop's passes (FN-7, FN-19),
/// and the branches of a discarded `if` and the value of a discarded
/// block (CTRL-10). Where `lines` is true, `statements` are a line's
/// conditions, whose values are not discarded; an anonymous body's own
/// statements are, as its value is a `return` (FN-14).
fn walk_within(statements: &[Stmt], lines: bool, visit: &mut dyn FnMut(&Expr, bool)) {
    // The expressions found discarded, by address: each is visited
    // after the statement or the expression that discards it.
    let mut discarded: HashSet<*const Expr> = HashSet::new();
    walk_statement_nodes(statements, &mut |node| match node {
        // `std::ptr::eq` compares addresses: is this statement one of
        // `statements`?
        Node::Statement(statement @ Stmt::Expr(expression)) => {
            if !(lines && statements.iter().any(|top| std::ptr::eq(top, statement))) {
                discarded.insert(expression);
            }
        }
        Node::Statement(_) => {}
        Node::Expression(expression) => {
            let statement = discarded.contains(&std::ptr::from_ref(expression));
            if statement {
                match &expression.kind {
                    ExprKind::If {
                        then, otherwise, ..
                    } => {
                        discarded.insert(&**then);
                        if let Some(otherwise) = otherwise {
                            discarded.insert(&**otherwise);
                        }
                    }
                    ExprKind::Block {
                        value: Some(value), ..
                    } => {
                        discarded.insert(&**value);
                    }
                    _ => {}
                }
            }
            visit(expression, statement);
            let callee = match &expression.kind {
                ExprKind::Call { callee, .. } => Some(callee),
                ExprKind::StaticCallable(callee) => Some(&**callee),
                _ => None,
            };
            if let Some(Callee::Anonymous(function)) = callee {
                walk_within(&function.body.statements, false, visit);
            }
        }
    });
}

/// True for a block with no value, and for an `if` each of whose
/// branches is such a block or such an `if` (CTRL-10): what they do is
/// in their statements.
fn valueless(expression: &Expr) -> bool {
    match &expression.kind {
        ExprKind::Block { value, .. } => value.is_none(),
        ExprKind::If {
            then, otherwise, ..
        } => valueless(then) && otherwise.as_deref().is_none_or(valueless),
        _ => false,
    }
}

/// True for a part of a placed `expect` condition that the instance
/// does not decide (FN-20, [`Program::placed_expectations`]): a type
/// that names a generic parameter or a pack's member, or that is not
/// known; a form that waits for an instance or a graph's settling, a
/// pack read or loop, a generic value, an unread expression; or a call
/// whose candidate is still to be read. A `discarded` expression, a
/// statement of its own, and a block or an `if` that gives no value
/// ([`valueless`]) have no value to know: the type of one may be
/// `Unknown` (FN-7: a resultless call; FN-19: a pack loop's passes;
/// CTRL-10: an `if` with no `else`), and its parts are still each
/// judged.
fn open_part(expression: &Expr, discarded: bool) -> bool {
    let no_value = discarded || valueless(expression);
    let generic = expression.ty.any_part(
        &|part| match part {
            Type::Parameter { .. } | Type::PackMember { .. } => true,
            Type::Unknown => !no_value,
            _ => false,
        },
        &|constant| constant.value.key().is_none(),
    );
    let waiting = matches!(
        expression.kind,
        ExprKind::DeferredPackRead
            | ExprKind::DeferredPackKeyLoop
            | ExprKind::DeferredPackCondition
            | ExprKind::DeferredPresent(_)
            | ExprKind::DeferredNegation { .. }
            | ExprKind::DeferredBinary { .. }
            | ExprKind::DeferredEnumFrom(_)
            | ExprKind::DeferredMember { .. }
            | ExprKind::GenericValue { .. }
            | ExprKind::Unread
    );
    let callee = match &expression.kind {
        ExprKind::Call { callee, .. } => Some(callee),
        ExprKind::StaticCallable(callee) => Some(&**callee),
        _ => None,
    };
    let unread = callee.is_some_and(|callee| {
        matches!(
            callee,
            Callee::Required { .. }
                | Callee::DeferredOperator(_)
                | Callee::DeferredPackCall
                | Callee::DeferredValue
                | Callee::UnreadWithConnection
                | Callee::UnreadWithoutResult
                | Callee::Unread
        )
    });
    generic || waiting || unread
}

/// The binding of an ordinary value that a function carries, `value`.
fn carried_local(value: &Expr, name: String) -> Local {
    Local {
        name,
        ty: value.ty.clone(),
        kind: LocalKind::Parameter,
        at: value.at,
        category: ValueCategory::Value,
    }
}

/// Carry an anonymous function's immutable environment and the options of
/// a service or mesh (SVC-3a item 3, MESH-9, FN-17) as ordinary parameters
/// of the specialized function. Its compile-time identity is
/// kept separately from the captures supplied by each invocation.
fn hidden_captures(
    program: &Program,
    functions: &[(usize, Callee)],
    signature: &mut Signature,
    body: &mut Body,
    temporal: bool,
) -> Vec<(usize, Callee)> {
    let mut functions = functions.to_vec();
    functions.sort_by_key(|(parameter, _)| *parameter);
    let original = signature.parameters.len();
    let mut locals = Vec::new();
    // Adds the parameter that hands on one value a function carries, and
    // gives its slot. `local` is the binding that takes it.
    let mut hidden = |mut local: Local, slot: usize, index: usize| {
        let mut name = format!("fn_capture_{slot}_{index}");
        while body.locals.iter().any(|other| other.name == name) {
            name.push('_');
        }
        local.name = name.clone();
        local.kind = LocalKind::Parameter;
        signature.parameters.push(Parameter {
            configuration: false,
            name,
            at: local.at,
            constant: temporal && local.category == ValueCategory::Value,
            var: false,
            reference: false,
            ty: local.ty.clone(),
            pack: None,
            pack_bounds: (0, None),
            has_default: false,
        });
        locals.push(local);
        signature.parameters.len() - 1
    };
    for (slot, callee) in &mut functions {
        if let Callee::Function {
            module,
            declaration,
            generics,
            type_packs,
            options: Some(options),
            ..
        } = callee
            && let Detail::Callable(target) = &program.modules[*module].details[*declaration]
        {
            let map: Vec<_> = target
                .generics
                .iter()
                .map(|generic| generic.at)
                .zip(generics.iter())
                .collect();
            let packs = PackTypes::new(&target.generics, type_packs);
            for (index, (name, value)) in options.captured_options_mut().enumerate() {
                // Calls with the same option names share these slots, even
                // where an invocation gives a narrower type (FN-18).
                let parameter = target
                    .parameters
                    .iter()
                    .find(|parameter| parameter.configuration && parameter.name == name)
                    .expect("checked callback option");
                value.ty = program.resolve_instance_type(
                    packs.project(&parameter.ty, &map).unwrap_or(Type::Unknown),
                );
                value.widened = false;
                let local = carried_local(value, String::new());
                value.kind = ExprKind::Local(hidden(local, *slot, index));
            }
            continue;
        }
        let Callee::Anonymous(function) = callee else {
            continue;
        };
        let start = function.template.parameters.len();
        for (index, capture) in function.captures.iter_mut().enumerate() {
            *capture = hidden(function.body.locals[start + index].clone(), *slot, index);
        }
        function.pack_captures.clear();
    }
    if !locals.is_empty() {
        let added = locals.len();
        let remapped = (0..body.locals.len())
            .map(|index| {
                if index < original {
                    index
                } else {
                    index + added
                }
            })
            .collect::<Vec<_>>();
        crate::values::remap_locals(body, &remapped);
        body.locals.splice(original..original, locals);
    }
    functions
}

/// What an expression calls by requiring it directly or passing evidence on.
fn required_uses(callee: &Callee, at: Location, uses: &mut Vec<(usize, Location)>) {
    fn forwarded(answers: &[Answer], at: Location, uses: &mut Vec<(usize, Location)>) {
        for answer in answers {
            match answer {
                Answer::Stated(index) => uses.push((*index, at)),
                Answer::Candidate { requirements, .. } => forwarded(requirements, at, uses),
                Answer::Unread => {}
            }
        }
    }
    match callee {
        Callee::Required { requirement, .. } => uses.push((*requirement, at)),
        Callee::Function { requirements, .. } | Callee::Candidate { requirements, .. } => {
            forwarded(requirements, at, uses);
        }
        Callee::Anonymous(function) => {
            walk_statements(&function.body.statements, &mut |value| match &value.kind {
                ExprKind::Call { callee, .. } => required_uses(callee, value.at, uses),
                ExprKind::StaticCallable(callee) => required_uses(callee, value.at, uses),
                _ => {}
            })
        }
        _ => {}
    }
}

/// Puts what `map` gives in place in what a call calls. A call of an
/// operation the declaration requires becomes the call of the candidate
/// that answers the requirement (GEN-16); one nothing answers is left
/// as it is.
fn place_callee(
    callee: &mut Callee,
    instance: &InstanceArguments<'_>,
    functions: &[(usize, Callee)],
) {
    if let Callee::Parameter { parameter, .. } = callee
        && let Some((_, target)) = functions.iter().find(|(index, _)| index == parameter)
    {
        *callee = target.clone();
        // The argument belongs to the caller's context, which was already placed.
        return;
    }
    // GEN-17: written type arguments can mention a reflected pack
    // member, which needs the enclosing instance's keys and types.
    // An untold member requirement keeps those arguments symbolic.
    let defer_pack_members = matches!(
        callee,
        Callee::Function {
            defer_pack_members: true,
            ..
        }
    );
    let place_type = |ty: &Type| {
        if defer_pack_members {
            substitute_within(ty, instance.types)
        } else {
            instance.project(ty)
        }
    };
    let place = |argument: &Argument| match argument {
        Argument::Type(ty) => Argument::Type(place_type(ty)),
        Argument::Constant(c) if matches!(c.value, ConstantValue::Parameter { .. }) => {
            placed(argument, instance.types)
        }
        Argument::Constant(c) => Argument::Constant(Constant {
            text: c.text.clone(),
            value: instance
                .program
                .specialize_constant(&c.value, instance.types),
        }),
        Argument::NoResult => Argument::NoResult,
    };
    if let Callee::Function { type_packs, .. } | Callee::Candidate { type_packs, .. } = callee {
        for pack in type_packs {
            pack.place_types(place_type);
        }
    }
    if let Callee::Candidate {
        operator_type_packs,
        ..
    }
    | Callee::Required {
        operator_type_packs,
        ..
    } = callee
    {
        for pack in operator_type_packs {
            pack.place_types(place_type);
        }
    }
    if let Callee::Candidate {
        operator_generics, ..
    }
    | Callee::Required {
        operator_generics, ..
    } = callee
    {
        for argument in operator_generics {
            *argument = place(argument);
        }
    }
    match callee {
        Callee::Function {
            generics,
            requirements,
            ..
        }
        | Callee::Candidate {
            generics,
            requirements,
            ..
        } => {
            for argument in generics {
                *argument = place(argument);
            }
            for answer in requirements {
                place_answer(answer, instance);
            }
        }
        Callee::Required {
            requirement,
            operator_generics,
            operator_type_packs,
            ..
        } => {
            if let Some(Answer::Candidate {
                operator,
                module,
                declaration,
                generics,
                type_packs,
                defaulted,
                operator_defaulted,
                requirements,
            }) = instance.requirements.get(*requirement)
            {
                *callee = Callee::Candidate {
                    operator: *operator,
                    operator_generics: std::mem::take(operator_generics),
                    operator_type_packs: std::mem::take(operator_type_packs),
                    module: *module,
                    declaration: *declaration,
                    generics: generics.clone(),
                    type_packs: type_packs.clone(),
                    defaulted: defaulted.clone(),
                    operator_defaulted: operator_defaulted.clone(),
                    requirements: requirements.clone(),
                    test_candidates: instance.test_candidates,
                };
            }
        }
        Callee::Parameter { .. }
        | Callee::Anonymous(_)
        | Callee::DeferredOperator(_)
        | Callee::DeferredPackCall
        | Callee::DeferredValue
        | Callee::UnreadWithConnection
        | Callee::UnreadWithoutResult
        | Callee::Unread => {}
    }
}

/// Places the instance's arguments in an answer, using its caller's
/// evidence for any requirement the enclosing declaration states (GEN-7).
fn place_answer(answer: &mut Answer, instance: &InstanceArguments<'_>) {
    match answer {
        Answer::Stated(index) => {
            *answer = instance
                .requirements
                .get(*index)
                .cloned()
                .unwrap_or(Answer::Unread);
        }
        Answer::Candidate {
            generics,
            type_packs,
            requirements,
            ..
        } => {
            for argument in generics {
                *argument = placed(argument, instance.types);
            }
            for pack in type_packs {
                pack.place_types(|ty| instance.project(ty));
                instance.packs.place_forwarded(pack);
            }
            for own in requirements {
                place_answer(own, instance);
            }
        }
        Answer::Unread => {}
    }
}

/// GEN-6d: use the same success tag and TYPE-14 widening as a direct call.
fn wrap_callback_result(expression: &mut Expr, actual: Type) {
    let (target, nullable) = match &expression.ty {
        Type::Nullable(inner) => (inner.as_ref(), true),
        other => (other, false),
    };
    if nullable && target == &actual {
        expression.ty = actual;
        expression.widened = true;
    } else if let Type::Result { value, error } = target
        && **error == Type::Error
        && (**value == actual || matches!(&**value, Type::Nullable(inner) if **inner == actual))
    {
        let widened = **value != actual;
        expression.ty = target.clone();
        let payload = Expr {
            kind: std::mem::replace(&mut expression.kind, ExprKind::Literal(Value::Null)),
            ty: actual,
            widened,
            at: expression.at,
            category: expression.category,
        };
        expression.kind = ExprKind::Tagged {
            success: true,
            payload: Box::new(payload),
        };
        expression.widened |= nullable;
    }
}
