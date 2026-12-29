//! The calls of a body that forward a pack (FN-19): which of them wait for
//! an instance, and their check there. `pack_entries` expands the spreads
//! into entries; `arguments` and `operators` place them.

use super::pack_entries::{ForwardedInput, pack_operand, spread_operands};
use crate::body::{
    Term,
    terms::{CoreName, Head, Operand, Policy, Predicate, Primitive, Role},
};
use crate::const_inputs::ConstInputReads;
use crate::instance::InstanceReads;
pub(crate) use crate::instance_set::has_forwarded_calls;
pub(super) use crate::instance_set::{
    statements_need_pack_inputs, visit_anonymous_bodies, walk_nested_calls,
};
use crate::values::instance_requests::InstanceRequests;
use crate::values::operands::SourceOperands;
use crate::values::{SourceUse, operands::ungrouped};
use easy_ext::ext;
use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Category, Code, Diagnostics, Location};

use super::Typer;
use super::read_state::BoundPack;
use super::requirements::{IndependentSourceBodies, PACK_GROWTH, PackShape};
use crate::constant::Fault;
use crate::declared::{names_parameter, substitute_within};
use crate::hir::{
    BinaryOperator, Callee, Expr, ExprKind, Form, Local, PACK_ENTRY_LOCAL_PREFIX, PackInput,
    PackKey, Stmt, ValueCategory, needs_pack_inputs,
};
use crate::instance_set::called_or_referenced;
use crate::program::{Binding, LocalKind};
use crate::types::{Argument, Constant, ConstantValue, GenericKind, Pack, Scalar, Type};
use crate::{codes, error};

/// Bound the number of full cache-key comparisons per forwarding root.
const COMPLETED_WALKS_PER_DECLARATION: usize = 16;

/// Binding and written-type passes still record source information for
/// both arms. Keep their diagnostics with the innermost CTRL-16 arm.
pub(crate) fn defer_pack_branch_reports(
    program: &mut crate::Program,
    diagnostics: &mut Diagnostics,
    start: usize,
) {
    if diagnostics.len() == start {
        return;
    }
    let files: HashSet<_> = diagnostics.as_slice()[start..]
        .iter()
        .map(|report| report.primary.file)
        .collect();
    let mut branches = HashMap::<_, Vec<_>>::new();
    let store = &program.body_tree;
    for file in store.files.iter().filter(|file| files.contains(&file.file)) {
        let found: Vec<_> = file
            .items
            .iter()
            .flat_map(|&owner| super::selected_branches(program, owner))
            .map(|branch| (store.origin(branch).span, branch))
            .collect();
        if !found.is_empty() {
            branches.insert(file.file, found);
        }
    }
    if branches.is_empty() {
        return;
    }
    let reports = diagnostics.as_slice()[start..].to_vec();
    diagnostics.truncate(start);
    for report in reports {
        // UNIT-7 excludes formal bindings from every written default
        // arm, even where CTRL-16 defers the arm's type checks.
        if report.code == Code::Catalogued(codes::DEFAULT_FORMAL_ARGUMENT) {
            diagnostics.emit(report);
            continue;
        }
        let at = report.primary;
        let branch = branches.get(&at.file).and_then(|branches| {
            branches
                .iter()
                .filter(|(span, _)| span.start <= at.span.start && at.span.end <= span.end)
                .min_by_key(|(span, _)| span.end - span.start)
                .map(|&(_, site)| site)
        });
        if let Some(site) = branch {
            program.record_pack_branch_report(site, report);
        } else {
            diagnostics.emit(report);
        }
    }
}

impl<'a> Typer<'a> {
    /// A form that does not implement pack forwarding must not discard
    /// the spread and emit a call using only its written arguments.
    pub(super) fn unread_pack_call(&mut self, list: &SourceUse) -> Option<(ExprKind, Type)> {
        let mut spreads = spread_operands(list).peekable();
        spreads.peek()?;
        let before = self.results.diagnostics.len();
        for spread in spreads.map(ungrouped) {
            if spread.pack_comprehension() {
                self.check_pack_comprehension(&spread);
            }
        }
        if self.results.diagnostics.len() != before {
            return Some((ExprKind::Unread, Type::Unknown));
        }
        Some(self.unread_call(list))
    }

    /// Checks that a spread names a pack and preserves its call until the
    /// pack's concrete argument types and keys are available (FN-19).
    pub(super) fn defer_pack_call(
        &mut self,
        list: &SourceUse,
        result: Option<&Type>,
        expected: Option<&Type>,
    ) -> Option<(ExprKind, Type)> {
        self.defer_pack_call_with(list, result, expected, |typer| typer.unread_call(list).0)
    }

    /// A computed pack leaves its entries unread. A known callee can
    /// still supply the types for the arguments the call writes (FN-19).
    pub(super) fn defer_pack_call_with(
        &mut self,
        list: &SourceUse,
        result: Option<&Type>,
        expected: Option<&Type>,
        read_written: impl FnOnce(&mut Self) -> ExprKind,
    ) -> Option<(ExprKind, Type)> {
        let mut spreads = spread_operands(list).peekable();
        spreads.peek()?;
        let before = self.results.diagnostics.len();
        // FN-19d: what is wrong with a slice may turn on the instance.
        for spread in spread_operands(list) {
            if self.slices_a_pack(spread.view()) {
                self.check_pack_slice(spread.view());
            }
        }
        if self.results.diagnostics.len() != before {
            return Some((ExprKind::Unread, Type::Unknown));
        }
        let computed = self.deferred_computed_spread(list);
        if self.env.inputs.pack_inputs.is_some() && !computed {
            return None;
        }
        for spread in spreads {
            let operand = spread.ungrouped();
            if operand.pack_comprehension() {
                self.check_pack_comprehension(&operand);
                continue;
            }
            if self.pack_named(operand.view()).is_none() {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    spread.at(),
                    "a spread argument needs a pack".to_string(),
                    "FN-19",
                ));
            }
        }
        if self.results.diagnostics.len() != before {
            return Some((ExprKind::Unread, Type::Unknown));
        }
        let ty = result
            .filter(|ty| !names_parameter(ty))
            .or(expected)
            .cloned()
            .unwrap_or(Type::Unknown);
        if computed {
            // GEN-7: keep the written arguments, but reread the spread
            // and the call after the enclosing instance supplies its keys.
            let mut kind = read_written(self);
            if let ExprKind::Call { callee, .. } = &mut kind {
                *callee = Callee::DeferredPackCall;
            }
            return Some((kind, ty));
        }
        let written = self
            .call_arguments(list)
            .into_iter()
            .map(|(_, value)| value);
        self.name_tests(written, |typer, value| {
            typer.read_source(value, None);
        });
        Some((
            ExprKind::Call {
                callee: Callee::DeferredPackCall,
                arguments: Vec::new(),
                form: Form::Named,
                text: None,
                braced: Vec::new(),
                lifted: false,
            },
            ty,
        ))
    }

    /// Check the declaration-time shape and bindings of a pack comprehension.
    /// Its generic passes and their branch values stay unread (FN-19).
    pub(super) fn check_pack_comprehension(&mut self, node: &SourceUse) {
        self.check_pack_iterable(node);
        let Some(entry) = node.iteration_body() else {
            return;
        };
        self.check_pack_conditions(entry.ungrouped());
        self.check_pack_entry(&entry, &mut HashSet::new());
        if let Some(key) = node.name() {
            self.name_pass_tests(&key, Some(entry), |typer, entry| {
                typer.read_source(entry, None);
            });
        }
    }

    /// FN-19: a `let` names an existing pack or holds each selected
    /// entry of a comprehension in its own local.
    pub(super) fn bind_let_pack(
        &mut self,
        declaration: &SourceUse,
        statements: &mut Vec<Stmt>,
    ) -> bool {
        let Term::Bind { binder } = declaration.term() else {
            return false;
        };
        if binder.policy != Policy::Let {
            return false;
        }
        let Some(pack) = binder
            .default
            .map(|value| declaration.to(value).ungrouped())
        else {
            return false;
        };
        let sliced = self.slices_a_pack(pack.view());
        let source = if pack.is_name() {
            self.source_local(&pack)
                .filter(|&local| self.names_pack(local))
        } else {
            None
        };
        if source.is_none() && !sliced && !pack.pack_comprehension() {
            return false;
        }
        let Some(name) = &binder.name else {
            return false;
        };
        let outer = self.begin_construct(declaration.site());
        if let Some(annotation) = binder.annotation.map(|used| declaration.to(used)) {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                annotation.at(),
                "a pack binding does not take an ordinary value type".to_string(),
                "FN-19",
            ));
        }
        let binding = match source {
            Some(source) => BoundPack::Alias(self.pack_origin(source)),
            // FN-19d, condition 3. One that is rejected binds a pack still,
            // so that its uses are not reported too.
            None if sliced => match self.check_pack_slice(pack.view()) {
                true => {
                    (self.sliced_pack(pack.view())).map_or(BoundPack::Deferred, BoundPack::Slice)
                }
                false => BoundPack::Deferred,
            },
            None => self.computed_pack_binding(&pack, statements),
        };
        let local = self.declare(
            name.text.as_ref(),
            Location::new(self.env.file, name.span),
            LocalKind::Let,
            Type::Unknown,
            true,
        );
        self.flow.record_pack(local, binding);
        self.end_construct(outer);
        true
    }

    fn computed_pack_binding(
        &mut self,
        comprehension: &SourceUse,
        statements: &mut Vec<Stmt>,
    ) -> BoundPack {
        if self.computed_spread_ready(comprehension) {
            let mut entries = Vec::new();
            self.computed_arguments(comprehension, &mut entries);
            let mut locals = Vec::with_capacity(entries.len());
            for entry in entries {
                let local = self.flow.locals().len();
                let category = if self.modes.graph() {
                    self.category(&entry.value)
                } else {
                    ValueCategory::Value
                };
                self.flow.declare_unnamed(Local {
                    name: format!("{PACK_ENTRY_LOCAL_PREFIX}{local}"),
                    at: entry.value.at,
                    kind: LocalKind::Let,
                    ty: entry.value.ty.clone(),
                    category,
                });
                statements.push(Stmt::Declare {
                    local,
                    value: Some(entry.value),
                });
                locals.push((entry.key, local));
            }
            BoundPack::Entries(locals)
        } else {
            self.check_pack_comprehension(comprehension);
            statements.push(Stmt::Expr(Expr {
                kind: ExprKind::DeferredPackRead,
                ty: Type::Unknown,
                at: comprehension.at(),
                category: ValueCategory::Unsettled,
                widened: false,
            }));
            BoundPack::Deferred
        }
    }

    /// The FN-19 `total` example iterates a homogeneous positional parameter
    /// pack. Its concrete entries make the loop sequence in this instance.
    pub(super) fn homogeneous_pack_iterable(&mut self, node: &SourceUse) -> Option<Expr> {
        let slice = self.sliced_pack(node.view());
        let pack = self.pack_entries_of(node.view())?;
        let parameter = self.parameter_pack(pack)?;
        if parameter.pack != Some(Pack::Positional)
            || super::unification::type_pack(parameter, &self.env.signature.generics).is_some()
        {
            return None;
        }
        let at = node.at();
        if self.slices_a_pack(node.view()) && !self.check_pack_slice(node.view()) {
            return Some(Expr {
                kind: ExprKind::Unread,
                ty: Type::Unknown,
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            });
        }
        let input = self.is_temporal_input(pack);
        let local_category = self.flow.locals()[pack].category;
        // FN-20: and so in a node's condition (FN-12).
        let reads_payload = self.modes.hook().is_some() || self.node_condition();
        let payload = |ty: &Type| {
            if input && reads_payload {
                super::held::held_type(self.env.program, ty.omission_removed())
            } else {
                ty.clone()
            }
        };
        let element = payload(&parameter.ty);
        let Some(inputs) = self.env.inputs.pack_inputs else {
            return Some(Expr {
                kind: ExprKind::DeferredPackRead,
                ty: Type::list(element, None),
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            });
        };
        // FN-19d: the entries taken, in the order of the walk.
        let taken: Option<Vec<_>> =
            (slice.as_ref()).map(|slice| slice.entries(inputs.values).collect());
        let given: Vec<&PackInput> = match &taken {
            Some(taken) => taken.iter().map(|(_, entry)| *entry).collect(),
            None => (inputs.values.iter())
                .filter(|input| input.parameter == pack)
                .collect(),
        };
        let entries: Vec<_> = given
            .into_iter()
            .map(|entry| Expr {
                kind: ExprKind::PackEntry {
                    pack,
                    key: entry.key.clone(),
                },
                ty: payload(&entry.ty),
                at,
                category: local_category,
                widened: false,
            })
            .collect();
        if input && let Some(taken) = taken {
            // FN-19d, condition 4: a slice reads the entries it takes alone,
            // each admitted as an entry that is spread is (TIME-4). What the
            // first is refused for is told once for the loop.
            let reported = self.results.diagnostics.len();
            for ((key, of), value) in taken.iter().zip(&entries) {
                let read = ForwardedInput {
                    pack,
                    key: of.key.clone(),
                    raw: of.ty.clone(),
                };
                self.read_forwarded_entry(&read, key, value, node);
                if self.results.diagnostics.len() != reported {
                    break;
                }
            }
        } else if input && !entries.is_empty() {
            self.input_read(
                pack,
                at,
                super::children::read_whole_all_valid(&parameter.ty),
            );
            self.signal_read(pack, at, Some((&element, node.text())));
        }
        // CTRL-15: a graph composes a pass for each fitted entry. The
        // pack's membership is fixed before any of its connections tick.
        let size = self
            .modes
            .graph()
            .then(|| i64::try_from(entries.len()).ok())
            .flatten()
            .map(|count| Constant {
                text: count.to_string(),
                value: ConstantValue::Int(count),
            });
        Some(Expr {
            kind: ExprKind::Sequence(entries),
            ty: Type::list(element, size),
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        })
    }

    fn check_pack_entry(&mut self, node: &SourceUse, seen: &mut HashSet<crate::body::TermId>) {
        // EXPR-15: a compound update shares the place it reads and writes.
        if !seen.insert(node.used.term) {
            return;
        }
        let node = &node.ungrouped();
        match node.term() {
            Term::Iterate { .. } if node.pack_comprehension() => {
                return self.check_pack_comprehension(node);
            }
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(Predicate::Membership)),
                ..
            } => {
                self.pack_key_membership(node);
                return;
            }
            Term::Apply {
                head: Head::Identity(CoreName::GetItem),
                ..
            } if self.is_pack_member_type_argument(node) => return,
            // FN-19: only a value expression reads the pack. A name
            // in an annotation or a generic type argument is a type.
            Term::Ref(_) if !node.type_input() => self.check_pack_entry_name(node),
            Term::Apply {
                head: Head::Primitive(Primitive::Store),
                ..
            } => self.check_pack_key_assignment(node),
            _ => {}
        }
        for part in node.parts() {
            self.check_pack_entry(&part, seen);
        }
    }

    /// GEN-17: the parser keeps a bare projection in generic arguments
    /// as an index until the base's binding tells whether it names a type.
    fn is_pack_member_type_argument(&self, node: &SourceUse) -> bool {
        let bare = |slot| {
            node.operand(slot)
                .filter(|part| part.is_name() && !part.qualified())
        };
        node.parent().is_some_and(|parent| {
            parent
                .view()
                .inputs()
                .iter()
                .any(|input| input.role == Role::Generic && input.value == node.used)
        }) && bare(Operand::Key).is_some()
            && bare(Operand::Base)
                .and_then(|base| self.binding(&base))
                .is_some_and(|binding| self.is_type_pack(binding))
    }

    fn check_pack_iterable(&mut self, node: &SourceUse) {
        let Some(iterable) = node.iteration_domain().map(ungrouped) else {
            return;
        };
        // The resolver checks the required iterable syntax (FN-19).
        if !iterable.callee().is_some_and(|callee| {
            callee.is_name()
                && !callee.qualified()
                && callee
                    .name()
                    .is_some_and(|name| name.text.as_ref() == "arg_keys")
        }) {
            return;
        }
        if let Some(pack) = pack_operand(&iterable).filter(|_| {
            !iterable.configured()
                && iterable
                    .view()
                    .arguments()
                    .next()
                    .is_some_and(|(label, _)| label.is_none())
        }) {
            self.check_key_pack(&pack);
        } else {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                iterable.at(),
                "`arg_keys` takes a single type pack name".to_string(),
                "GEN-17",
            ));
        }
    }

    /// The pack's condition chain reads fixed values only (FN-19). A
    /// condition that depends on a pack pass stays symbolic here.
    fn check_pack_conditions(&mut self, mut entry: SourceUse) {
        while entry.conditional() {
            if let Some(condition) = entry.guard()
                && self.reads_runtime_binding(&condition)
            {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    condition.at(),
                    "a pack loop condition must be constant".to_string(),
                    "FN-19",
                ));
            }
            // CTRL-1: only the default arm continues an else-if chain.
            // The guard can itself be a conditional.
            let Some(next) = entry.branch(false) else {
                break;
            };
            entry = next;
        }
    }

    /// Follow value operands, including fields, indices and call arguments.
    /// Type inputs and the symbolic key of a pack pass can stay unresolved.
    fn reads_runtime_binding(&self, expression: &SourceUse) -> bool {
        let expression = expression.ungrouped();
        if expression.type_input() || self.is_pack_member_type_argument(&expression) {
            return false;
        }
        match expression.term() {
            Term::Ref(_) => self.is_runtime_guard_name(&expression),
            Term::Apply {
                head: Head::Identity(CoreName::Binary(_)),
                ..
            } => [Operand::Left, Operand::Right].into_iter().any(|slot| {
                expression
                    .operand(slot)
                    .is_some_and(|operand| self.reads_runtime_binding(&operand))
            }),
            Term::Apply {
                head: Head::Identity(CoreName::Unary(_)),
                ..
            } => expression
                .operand(Operand::Sole)
                .is_some_and(|operand| self.reads_runtime_binding(&operand)),
            Term::Apply {
                head: Head::Identity(CoreName::GetItem | CoreName::GetAttr | CoreName::Slice),
                ..
            } => expression
                .parts()
                .any(|part| self.reads_runtime_binding(&part)),
            Term::Apply {
                head: Head::Callable(_),
                ..
            } => expression
                .view()
                .arguments()
                .any(|(_, argument)| self.reads_runtime_binding(&argument.retain())),
            // In particular, a cold type query reads no value (TYPE-18).
            _ => false,
        }
    }

    fn is_runtime_guard_name(&self, expression: &SourceUse) -> bool {
        let Some(Binding::Local { kind, .. }) = self.binding(expression) else {
            return false;
        };
        let local = self.source_local(expression);
        match kind {
            LocalKind::Parameter => !local
                .and_then(|local| self.env.signature.parameters.get(local))
                .is_some_and(|parameter| parameter.constant),
            // A loop without a known iterable is judged where it is
            // written. Its iteration binding does not settle a guard.
            LocalKind::Iteration => local.is_some_and(|local| {
                self.flow.locals()[local].ty != Type::Unknown
                    && !self.flow.unrolled_range_bindings().contains(&local)
            }),
            LocalKind::Let
            | LocalKind::Var
            | LocalKind::State
            | LocalKind::Cache
            | LocalKind::Inject(_) => true,
            _ => false,
        }
    }

    /// Names in a deferred entry still have the declaration's binding.
    fn check_pack_entry_name(&mut self, node: &SourceUse) {
        let Some(name) = node.name() else {
            return;
        };
        if let Some(binding) = self.binding(node)
            && self.is_type_pack(binding)
        {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                node.at(),
                format!(
                    "`{}` is a type pack and cannot be read as a value",
                    name.text.as_ref()
                ),
                "FN-19",
            ));
        } else if let Some(local) = self.source_local(node) {
            self.reject_function_value(local, node.at(), Some(node));
        }
    }

    /// EXPR-3: an iteration binding is read-only before it has a key.
    fn check_pack_key_assignment(&mut self, assignment: &SourceUse) {
        let Some(mut place) = assignment.operand(Operand::Place).map(ungrouped) else {
            return;
        };
        let at = place.at();
        while matches!(
            place.term(),
            Term::Apply {
                head: Head::Identity(CoreName::GetAttr | CoreName::GetItem),
                ..
            }
        ) {
            let Some(base) = place.operand(Operand::Base).map(ungrouped) else {
                return;
            };
            place = base;
        }
        if place.is_name()
            && let Some(name) = place.name()
            && let Some(Binding::Local {
                at: key,
                kind: LocalKind::PackIterationKey,
            }) = self.binding(&place)
        {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::BINDING_IMMUTABLE,
                    at,
                    format!(
                        "`{}` is a pack key and cannot be assigned",
                        name.text.as_ref()
                    ),
                    "EXPR-3",
                )
                .with_related(*key, "declared here"),
            );
        }
    }

    /// A membership test uses only compile-time keys (GEN-17, CTRL-16).
    pub(super) fn pack_key_membership(&mut self, node: &SourceUse) -> (ExprKind, Type) {
        let boolean = Type::Scalar(Scalar::Bool);
        let (Some(key), Some(pack)) = (
            node.operand(Operand::Element),
            node.operand(Operand::Domain)
                .and_then(|domain| domain.view().entries().next().map(super::Written::retain)),
        ) else {
            return (ExprKind::Unread, boolean);
        };
        let is_pass_key = self.binding(&key).is_some_and(|binding| {
            matches!(
                binding,
                Binding::Local {
                    kind: LocalKind::PackKey | LocalKind::PackIterationKey,
                    ..
                }
            )
        });
        let key_valid = match self.typed_value(key.view(), None) {
            Ok(read)
                if read.ty().map_or(is_pass_key, |ty| {
                    matches!(ty, Type::Unknown | Type::Scalar(Scalar::I64 | Scalar::Str))
                }) =>
            {
                true
            }
            Err(Fault::Reported | Fault::Failed) => false,
            _ => {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    key.at(),
                    "a pack membership key needs an `i64` index or a `str` name known at compile time".to_string(),
                    "CTRL-16",
                ));
                false
            }
        };
        let pack_valid = self.check_key_pack(&pack);
        let kind = if key_valid && pack_valid {
            self.read_pack_condition(node, None)
                .map_or(ExprKind::DeferredPackCondition, |selected| {
                    ExprKind::Literal(crate::hir::Value::Bool(selected))
                })
        } else {
            ExprKind::Unread
        };
        (kind, boolean)
    }

    pub(super) fn check_key_pack(&mut self, pack: &SourceUse) -> bool {
        let (Some(name), Some(binding)) = (pack.name(), self.binding(pack)) else {
            return false;
        };
        let valid = self.is_type_pack(binding);
        if !valid {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                Location::new(self.env.file, name.span),
                format!(
                    "`arg_keys` needs a type pack, and `{}` is not one",
                    name.text.as_ref()
                ),
                "GEN-17",
            ));
        }
        valid
    }

    fn is_type_pack(&self, binding: &Binding) -> bool {
        matches!(binding, Binding::Local { at, kind: LocalKind::GenericParameter }
            if self.env.signature.generics.iter().any(|generic| generic.at == *at
                && matches!(generic.kind, GenericKind::Pack { .. })))
    }

    /// CTRL-16 also applies to a constant condition nested in an entry.
    pub(super) fn active_pack_condition(&self, node: &SourceUse) -> Option<bool> {
        if self.flow.pack_passes().is_empty() {
            return None;
        }
        self.read_pack_condition(node, None).ok()
    }

    /// GEN-17: keep a pass key's comparison with a constant of the other
    /// kind, also inside a nested body that captures that key (FN-14).
    pub(super) fn pack_pass_key_comparison(
        &self,
        operator: BinaryOperator,
        left: &SourceUse,
        right: &SourceUse,
    ) -> Option<bool> {
        if self.flow.bound().is_empty()
            || !matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual)
        {
            return None;
        }
        let (key, other) = self
            .pack_iteration_key(left)
            .map(|key| (key, right))
            .or_else(|| self.pack_iteration_key(right).map(|key| (key, left)))?;
        let other_type = Type::Scalar(match key {
            ConstantValue::Int(_) => Scalar::Str,
            ConstantValue::Str(_) => Scalar::I64,
            _ => return None,
        });
        let other = self.pack_pass_constant(other, &other_type, None).ok()?;
        crate::constant::different_pack_key_kinds(key, &other)
            .then_some(operator == BinaryOperator::NotEqual)
    }

    fn pack_iteration_key(&self, node: &SourceUse) -> Option<&ConstantValue> {
        let node = node.ungrouped();
        if !node.is_name() {
            return None;
        }
        let Binding::Local {
            at,
            kind: LocalKind::PackIterationKey,
        } = self.binding(&node)?
        else {
            return None;
        };
        self.bound_pack_key(*at)
    }

    /// The lexical constant for a key bound while reading a concrete pass.
    pub(super) fn bound_pack_key(&self, declared: Location) -> Option<&ConstantValue> {
        self.flow
            .bound()
            .iter()
            .find_map(|(at, argument)| match argument {
                Argument::Constant(constant) if *at == declared => Some(&constant.value),
                _ => None,
            })
    }
}

/// One concrete specialization reached by a call with a forwarding path.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ForwardingInstance {
    pub(super) declaration: (usize, usize),
    pub(super) generics: Vec<crate::Argument>,
    pub(super) requirements: Vec<crate::hir::Answer>,
    pub(super) functions: Vec<(usize, Callee)>,
    pub(super) type_packs: Vec<crate::hir::TypePackArgument>,
    pub(super) pack_inputs: Vec<crate::hir::PackInput>,
    /// The ordinary const inputs a check in the body reads (FN-1, FMT-3),
    /// carried with the entries so the instance is read with both.
    pub(super) constants: crate::program_tables::ReadInputs,
    /// The module's test candidates remain visible through a pack call (TST-1).
    pub(super) test_candidates: Option<crate::TestCandidateScope>,
}

/// GEN-7, FN-17/19: inputs that can change a forwarding body's checks.
/// Runtime copies of an already checked anonymous source are not new
/// generic arguments. Keep their typed source graph instead of their
/// recursively substituted bodies. The complete HIR remains in the instance.
#[derive(PartialEq)]
struct ForwardingCheck {
    declaration: (usize, usize),
    generics: Vec<crate::Argument>,
    requirements: Vec<crate::hir::Answer>,
    functions: Vec<(usize, CallableCheck)>,
    type_packs: Vec<crate::hir::TypePackArgument>,
    pack_inputs: Vec<crate::hir::PackInput>,
    constants: crate::program_tables::ReadInputs,
    test_candidates: Option<crate::TestCandidateScope>,
    body_calls: Option<Vec<CheckedCall>>,
    body_reports: Vec<hgl_diagnostics::Diagnostic>,
}

impl ForwardingCheck {
    fn of(program: &crate::Program, instance: &ForwardingInstance) -> Self {
        Self {
            declaration: instance.declaration,
            generics: instance.generics.clone(),
            requirements: instance.requirements.clone(),
            functions: instance
                .functions
                .iter()
                .map(|(slot, callee)| (*slot, CallableCheck::of(program, callee)))
                .collect(),
            type_packs: instance.type_packs.clone(),
            pack_inputs: instance.pack_inputs.clone(),
            constants: instance.constants.clone(),
            test_candidates: instance.test_candidates,
            body_calls: None,
            body_reports: Vec::new(),
        }
    }
}

/// One callable's validation graph. Edges retain selected identities and
/// demanded constants; anonymous vertices retain their complete type context.
struct CallableCheck {
    root: CallableSource,
    bodies: Vec<AnonymousCheck>,
}

impl PartialEq for CallableCheck {
    fn eq(&self, other: &Self) -> bool {
        self.root == other.root
            && self.bodies.len() == other.bodies.len()
            && self.bodies.iter().all(|body| other.bodies.contains(body))
    }
}

#[derive(PartialEq)]
enum CallableSource {
    Selected(Callee),
    Anonymous {
        at: Location,
        // Boxing the template keeps every call/source key compact.
        template: Box<crate::types::FunctionType>,
        specialization: crate::hir::AnonymousSpecialization,
        captures: Vec<(Location, Type, ValueCategory, Option<PackKey>)>,
    },
}

impl CallableSource {
    fn of(callee: &Callee) -> Self {
        let Callee::Anonymous(function) = callee else {
            return Self::Selected(callee.clone());
        };
        Self::Anonymous {
            at: function.at,
            template: Box::new(function.template.clone()),
            specialization: function.specialization.clone(),
            captures: (0..function.captures.len())
                .map(|index| {
                    let local = &function.body.locals[function.template.parameters.len() + index];
                    (
                        local.at,
                        local.ty.clone(),
                        local.category,
                        function.capture_pack_key(index).cloned(),
                    )
                })
                .collect(),
        }
    }
}

#[derive(PartialEq)]
struct AnonymousCheck {
    source: CallableSource,
    calls: Vec<CheckedCall>,
}

/// A selected call and the ordinary values its compile-time checks read.
type CheckedCall = (Location, CallableSource, crate::program_tables::ReadInputs);

fn checked_calls(program: &crate::Program, body: &crate::hir::Body) -> Vec<CheckedCall> {
    let mut calls = Vec::new();
    crate::hir::walk_statements(&body.statements, &mut |value| {
        let Some((callee, constants)) = program.made_const_inputs(value) else {
            return;
        };
        calls.push((value.at, CallableSource::of(callee), constants));
    });
    calls
}

impl CallableCheck {
    fn of(program: &crate::Program, callee: &Callee) -> Self {
        let mut bodies = Vec::new();
        let mut waiting = vec![callee];
        while let Some(callee) = waiting.pop() {
            let Callee::Anonymous(function) = callee else {
                continue;
            };
            let mut calls = Vec::new();
            // Use the explicit-lifetime node walker so pending callees borrow
            // their HIR. Following anonymous bodies needs no recursive clone.
            crate::hir::walk_statement_nodes(&function.body.statements, &mut |node| {
                let crate::hir::Node::Expression(value) = node else {
                    return;
                };
                let Some((target, constants)) = program.made_const_inputs(value) else {
                    return;
                };
                calls.push((value.at, CallableSource::of(target), constants));
                waiting.push(target);
            });
            let body = AnonymousCheck {
                source: CallableSource::of(callee),
                calls,
            };
            if !bodies.contains(&body) {
                bodies.push(body);
            }
        }
        Self {
            root: CallableSource::of(callee),
            bodies,
        }
    }
}

/// What a call passes to a pack.
#[ext(CallPackInputs)]
impl crate::Program {
    /// The type and source key of each pack entry bound to a call (FN-8,
    /// FN-19). A concrete parameter type takes precedence over the type
    /// of the argument read at the call. For a trace that supplies an
    /// independently typed entry, use its replay payload (TST-5).
    pub(crate) fn call_pack_inputs(
        &self,
        callee: &Callee,
        signature: &crate::Signature,
        arguments: &[crate::hir::Argument],
    ) -> Vec<PackInput> {
        let mut counts = vec![0; signature.parameters.len()];
        let bindings: Vec<_> = signature
            .generics
            .iter()
            .map(|parameter| parameter.at)
            .zip(callee.generics())
            .collect();
        arguments
            .iter()
            .filter_map(|argument| {
                let parameter = argument.parameter?;
                let key = argument.pack.as_ref()?;
                let declared = &signature.parameters[parameter];
                let index = &mut counts[parameter];
                let expected = super::unification::type_pack(declared, &signature.generics)
                    .and_then(|generic| {
                        callee
                            .type_packs()
                            .iter()
                            .find(|pack| pack.parameter == generic)
                    })
                    .and_then(|pack| pack.types.get(*index))
                    .cloned()
                    .unwrap_or_else(|| substitute_within(&declared.ty, &bindings));
                *index += 1;
                let unresolved = expected.any_part(
                    &|part| {
                        matches!(
                            part,
                            Type::Unknown
                                | Type::Parameter { .. }
                                | Type::PackMember { .. }
                                | Type::Trace { .. }
                                | Type::Function(_)
                        )
                    },
                    &|constant| constant.value.key().is_none(),
                );
                let ty = if matches!(declared.ty, Type::Endpoint(_)) {
                    argument.value.ty.clone()
                } else if unresolved {
                    argument
                        .value
                        .ty
                        .trace_payload()
                        .unwrap_or_else(|| argument.value.ty.clone())
                } else {
                    expected
                };
                Some(PackInput {
                    parameter,
                    key: key.clone(),
                    ty,
                })
            })
            .collect()
    }
}

impl ForwardingInstance {
    /// The declaration and fully known argument shape supplied by a call.
    /// Its const inputs are left out: what the body reads of its constants
    /// is told of the instances [`check_instances`] follows.
    pub(crate) fn of(program: &crate::Program, expression: &Expr) -> Option<Self> {
        let ExprKind::Call {
            callee, arguments, ..
        } = &expression.kind
        else {
            return None;
        };
        Self::from_callee(program, callee, arguments)
    }

    /// A static reference can reach a forwarding body even without its own
    /// pack arguments, through the ordinary calls the referenced body makes.
    /// Each gives the instance its const inputs too (FN-1, GEN-7): a call its
    /// arguments, and a reference its configuration's defaults (FN-18).
    pub(super) fn resolved(program: &crate::Program, expression: &Expr) -> Option<Self> {
        let mut instance = match &expression.kind {
            ExprKind::StaticCallable(callee) => Self::from_callee(program, callee, &[]),
            ExprKind::Call {
                callee, arguments, ..
            } => Self::from_callee(program, callee, arguments),
            _ => None,
        }?;
        (_, instance.constants) = program.made_const_inputs(expression)?;
        Some(instance)
    }

    fn for_check(program: &crate::Program, expression: &Expr) -> Option<Self> {
        let instance = Self::resolved(program, expression)?;
        let (module, declaration) = instance.declaration;
        // FN-19 needs the call's entries. GEN-39d also follows the
        // reference itself, before a callback has received its inputs.
        if matches!(&expression.kind, ExprKind::StaticCallable(_))
            && let crate::Detail::Callable(signature) =
                &program.modules[module].details[declaration]
            && signature.parameters.iter().any(|p| p.pack.is_some())
        {
            return None;
        }
        if let crate::Detail::Callable(signature) = &program.modules[module].details[declaration]
            && signature.generics.is_empty()
            && signature
                .parameters
                .iter()
                .all(|parameter| parameter.pack.is_none())
            && instance.constants.values.is_empty()
            && instance.functions.is_empty()
            && instance.test_candidates.is_none()
        {
            // Concrete bodies supply their own forwarding roots. A call
            // of one does not make those same instances a second time,
            // unless it binds a callback, const inputs or a test candidate scope.
            return None;
        }
        Some(instance)
    }

    /// GEN-7, FN-19: this walk includes concrete pack entries in
    /// the key even where the requirements walk needs none.
    fn record_fit(&self, program: &crate::Program, rejected: bool) {
        let key = program.instance_key(
            self.declaration,
            &self.generics,
            &self.requirements,
            self.inputs(),
        );
        program.record_call_fit(key, rejected);
    }

    fn from_callee(
        program: &crate::Program,
        callee: &Callee,
        arguments: &[crate::hir::Argument],
    ) -> Option<Self> {
        use crate::types::Argument;
        let declaration = callee.declaration()?;
        let crate::Detail::Callable(signature) =
            &program.modules[declaration.0].details[declaration.1]
        else {
            return None;
        };
        let type_packs = callee.type_packs();
        let known = |ty: &Type| super::fit::whole(ty) && !names_parameter(ty);
        if !callee
            .generics()
            .iter()
            .enumerate()
            .all(|(index, given)| match given {
                Argument::Type(ty) => {
                    known(ty) || type_packs.iter().any(|pack| pack.parameter == index)
                }
                Argument::NoResult => true,
                Argument::Constant(constant) => !matches!(
                    constant.value,
                    crate::ConstantValue::Unknown
                        | crate::ConstantValue::Unevaluated
                        | crate::ConstantValue::Parameter { .. }
                        | crate::ConstantValue::Field(..)
                        | crate::ConstantValue::Entry(..)
                        | crate::ConstantValue::Unary(..)
                        | crate::ConstantValue::Binary(..)
                ),
            })
        {
            return None;
        }
        let pack_inputs = program.call_pack_inputs(callee, signature, arguments);
        if pack_inputs.iter().any(|entry| !known(&entry.ty)) {
            return None;
        }
        let functions = arguments
            .iter()
            .filter_map(|argument| match &argument.value.kind {
                ExprKind::StaticCallable(callee) => Some((argument.parameter?, (**callee).clone())),
                _ => None,
            })
            .collect();
        let requirements = match callee {
            Callee::Function { requirements, .. } | Callee::Candidate { requirements, .. } => {
                requirements.clone()
            }
            _ => return None,
        };
        Some(Self {
            declaration,
            generics: callee.generics().to_vec(),
            requirements,
            functions,
            type_packs: type_packs.to_vec(),
            pack_inputs,
            constants: crate::program_tables::ReadInputs::default(),
            test_candidates: callee.test_candidates(),
        })
    }

    /// The checked body with this caller's pack keys bound to arguments.
    pub(crate) fn body(
        &self,
        program: &crate::Program,
    ) -> Option<crate::instance::CheckedInstance> {
        program.checked_instance(
            self.declaration,
            &self.generics,
            &self.requirements,
            self.inputs(),
            &std::cell::RefCell::new(Diagnostics::new()),
            &mut Diagnostics::new(),
        )
    }

    pub(super) fn inputs(&self) -> crate::InstanceInputs<'_> {
        crate::InstanceInputs {
            functions: &self.functions,
            type_packs: &self.type_packs,
            pack_inputs: Some(&self.pack_inputs),
            constants: &self.constants.values,
            test_candidates: self.test_candidates,
        }
    }

    /// GEN-13: a const input that outgrew its text budget makes no instance.
    fn outgrew_its_inputs(&self) -> bool {
        self.constants.outgrown
    }
}

impl PackShape {
    fn of(instance: &ForwardingInstance) -> Self {
        let typed_entries = instance
            .type_packs
            .iter()
            .map(|pack| pack.types_with_prefix().count())
            .sum::<usize>();
        Self {
            declaration: instance.declaration,
            entries: instance.pack_inputs.len() + typed_entries,
        }
    }
}

struct ForwardingParent {
    /// The calls from this instance out to the root, which the calls it
    /// makes share: a path grows by one call at each instance (GEN-7).
    path: std::rc::Rc<super::requirements::MakingPath>,
    parent: Option<usize>,
    shape: PackShape,
}

/// Find declarations that can reach pack or capture checks (FN-19, ERR-7).
fn forwarding_sites(program: &crate::Program) -> HashSet<(usize, usize)> {
    use std::collections::VecDeque;

    let mut forwarding = program.callback_phase_bodies.clone();
    forwarding.extend(&program.deferred_list_sizes);
    let mut callers = HashMap::<_, Vec<_>>::new();
    // GEN-5 and GEN-7: a call whose candidate each instance selects may
    // select one that forwards; keep its operator's candidates and their roles.
    let mut candidates = HashMap::<_, Vec<_>>::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, declared) in unit.declarations.iter().enumerate() {
            if let Some((role, Some(operator))) = declared.kind.candidate() {
                candidates
                    .entry((operator.module, operator.declaration))
                    .or_default()
                    .push((role, (module, declaration)));
            }
        }
    }
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, body) in unit.bodies.iter().enumerate() {
            let Some(body) = body else { continue };
            let owner = (module, declaration);
            // ERR-7: the function each instance is given decides whether
            // the captured call is temporal (FN-6).
            if crate::instance_set::captures_function_parameter(body) {
                forwarding.insert(owner);
            }
            walk_nested_calls(&body.statements, &mut |value| {
                if needs_pack_inputs(value) {
                    forwarding.insert(owner);
                }
                if let Some(called) = called_or_referenced(value).and_then(Callee::declaration) {
                    callers.entry(called).or_default().push(owner);
                }
            });
            for selected in unit.selecting.get(declaration).into_iter().flatten() {
                let operator = (selected.operator.module, selected.operator.declaration);
                for &(role, candidate) in candidates.get(&operator).into_iter().flatten() {
                    // GEN-5: a call outside graph composition can only run a
                    // value candidate. An unrelated temporal pack body cannot
                    // make this declaration a forwarding body.
                    if selected.graph || role == crate::Role::Value {
                        callers.entry(candidate).or_default().push(owner);
                    }
                }
            }
        }
    }
    let mut waiting: VecDeque<_> = forwarding.iter().copied().collect();
    while let Some(called) = waiting.pop_front() {
        for &owner in callers.get(&called).into_iter().flatten() {
            if forwarding.insert(owner) {
                waiting.push_back(owner);
            }
        }
    }
    forwarding
}

/// Check pack spreads and reads under the concrete shapes that reach them
/// (FN-19). A pack error belongs to the call that supplies its shape.
/// Record the concrete calls it reaches for the ordinary GEN-7 checks.
pub(super) fn check_instances(
    program: &crate::Program,
    discovered: &mut Vec<super::requirements::Made>,
    source: &IndependentSourceBodies,
    store_keys: &mut crate::store_keys::KeyUses,
    diagnostics: &mut hgl_diagnostics::Diagnostics,
) {
    use super::requirements::{
        MakingCall, MakingPath, bounded_instance_key, emit_instance_report, past_pack_growth_limit,
        past_the_limit, rejected_instance,
    };
    use std::collections::VecDeque;

    let forwarding = forwarding_sites(program);
    if forwarding.is_empty() {
        return;
    }
    let mut roots = Vec::new();
    let mut independent = HashMap::<Location, Vec<ForwardingInstance>>::new();
    for (module, unit) in program.modules.iter().enumerate() {
        let mut record = |value: &Expr, in_forwarding_body: bool| {
            if let Some(instance) = ForwardingInstance::for_check(program, value) {
                if in_forwarding_body {
                    independent
                        .entry(value.at)
                        .or_default()
                        .push(instance.clone());
                }
                if forwarding.contains(&instance.declaration) {
                    instance
                        .record_fit(program, super::requirements::rejected_call(program, value));
                    roots.push((instance, value.at));
                }
            }
        };
        for (declaration, body) in unit.bodies.iter().enumerate() {
            let owner = (module, declaration);
            if let Some(body) = source.body(owner).or(body.as_ref()) {
                let in_forwarding_body = forwarding.contains(&owner);
                crate::instance_set::walk_body_calls(body, &mut |value| {
                    record(value, in_forwarding_body)
                });
            }
        }
        for body in unit.statement_bodies() {
            crate::instance_set::walk_body_calls(body, &mut |value| record(value, false));
        }
        if let Some(run) = &unit.run_body {
            run.call
                .walk(&mut |value| visit_anonymous_bodies(value, &mut |part| record(part, false)));
        }
        for constant in unit.constants.iter().flatten() {
            constant
                .value
                .walk(&mut |value| visit_anonymous_bodies(value, &mut |part| record(part, false)));
        }
        for default in unit.defaults.iter().flatten().flatten() {
            default
                .value
                .walk(&mut |value| visit_anonymous_bodies(value, &mut |part| record(part, false)));
        }
    }
    let rejected_pack_calls: HashSet<_> = diagnostics
        .as_slice()
        .iter()
        .filter(|report| report.code == Code::Catalogued(codes::PACK_NAME))
        .map(|report| report.primary)
        .collect();
    // GEN-7: keep completed walks that only discovered ordinary instance
    // roots. Another caller reuses their order and supplies its own path.
    let mut completed = HashMap::<_, VecDeque<(ForwardingCheck, std::ops::Range<usize>)>>::new();
    let mut rejections = program.rejected_instances.borrow().len();
    'roots: for (initial, at) in roots {
        let known_rejections = program.rejected_instances.borrow().len();
        if rejections != known_rejections {
            completed.clear();
            rejections = known_rejections;
        }
        // GEN-3, ERR-9: a call rejected by its own `requires` makes no
        // forwarding instance, and its body is not read for it.
        if rejected_instance(
            program,
            (initial.declaration, at),
            (&initial.generics, &initial.type_packs),
            diagnostics,
        ) {
            continue;
        }
        let root_key = (diagnostics.is_empty()
            && !initial
                .functions
                .iter()
                .any(|(_, callee)| matches!(callee, Callee::Anonymous(_))))
        .then(|| ForwardingCheck::of(program, &initial));
        if let Some(key) = &root_key
            && let Some((_, range)) = completed.get(&key.declaration).and_then(|walks| {
                walks.iter().rev().find(|(checked, _)| {
                    #[cfg(test)]
                    tests::COMPLETED_WALK_COMPARISONS
                        .set(tests::COMPLETED_WALK_COMPARISONS.get() + 1);
                    checked == key
                })
            })
        {
            let mut paths = HashMap::new();
            for index in range.clone() {
                discovered.push(discovered[index].at_forwarding_root(at, &mut paths));
            }
            continue;
        }
        let first_discovery = discovered.len();
        let mut reusable = root_key.is_some();
        let mut waiting = VecDeque::from([(initial, at, None::<usize>)]);
        let mut parents = Vec::<ForwardingParent>::new();
        let mut seen = Vec::new();
        let mut counts = HashMap::new();
        while let Some((instance, written, parent)) = waiting.pop_front() {
            let mut checking = ForwardingCheck::of(program, &instance);
            let anonymous = instance
                .functions
                .iter()
                .any(|(_, callee)| matches!(callee, Callee::Anonymous(_)));
            if !anonymous && seen.contains(&checking) {
                continue;
            }
            let shape = PackShape::of(&instance);
            let ancestors = std::iter::successors(parent, |&index| parents[index].parent)
                .map(|index| parents[index].shape);
            if shape.exceeds_growth(ancestors) {
                past_pack_growth_limit(at, instance.declaration, program, PACK_GROWTH, diagnostics);
                continue 'roots;
            }
            if bounded_instance_key(
                instance.declaration,
                &instance.generics,
                &instance.type_packs,
                &instance.requirements,
            )
            .is_none()
            {
                past_the_limit(&[at], instance.declaration, program, diagnostics);
                continue 'roots;
            }
            // GEN-2: the instance is made once, with what reading it
            // reported; this walk reads the table's entry.
            let made = program
                .make_instance(
                    instance.declaration,
                    &instance.generics,
                    &instance.requirements,
                    instance.inputs(),
                )
                .map(|id| program.instance(id));
            let checked = made.as_deref().map(|made| &made.checked);
            let (reports, graph_reports) = made.as_deref().map_or_else(Default::default, |made| {
                (made.faults().placing.clone(), made.faults().body.clone())
            });
            if anonymous {
                // A callback's computed value can feed a compile-time check
                // in this body. Recheck it before reusing the source graph,
                // and retain those selected calls, values and diagnostics.
                checking.body_calls = checked
                    .as_ref()
                    .map(|checked| checked_calls(program, &checked.body));
                checking.body_reports = graph_reports.as_slice().to_vec();
                checking.body_reports.extend_from_slice(reports.as_slice());
                if let Some(uses) = checked
                    .as_ref()
                    .and_then(|checked| checked.result_uses.as_ref())
                {
                    checking
                        .body_reports
                        .extend_from_slice(uses.reports.as_slice());
                }
                if seen.contains(&checking) {
                    continue;
                }
            }
            #[cfg(test)]
            tests::FORWARDING_VISITS.set(tests::FORWARDING_VISITS.get() + 1);
            let count = counts.entry(instance.declaration).or_insert(0);
            *count += 1;
            if *count > crate::INSTANCES {
                past_the_limit(&[at], instance.declaration, program, diagnostics);
                continue 'roots;
            }
            let here = MakingPath::new(
                MakingCall::new(
                    program,
                    instance.declaration,
                    &instance.generics,
                    &instance.type_packs,
                    written,
                ),
                parent.map(|index| parents[index].path.clone()),
            );
            let path = || here.calls().cloned().collect::<Vec<_>>();
            // Reports can be suppressed at one root and emitted at another.
            reusable &= graph_reports.is_empty();
            for report in graph_reports.as_slice() {
                // A missing member in the written signature rejects the
                // making call already. Its body supplies no second pack
                // diagnostic at the same call (ERR-9).
                if diagnostics.as_slice().contains(report)
                    || (report.code == Code::Catalogued(codes::PACK_NAME)
                        && rejected_pack_calls.contains(&at))
                {
                    continue;
                }
                emit_instance_report(report.clone(), &[path()], diagnostics);
            }
            if let Some(checked) = checked {
                if let Some(result_uses) = &checked.result_uses
                    && !result_uses.reports.is_empty()
                {
                    reusable = false;
                    super::requirements::report_instance_result_uses(
                        program,
                        (
                            instance.declaration,
                            &instance.generics,
                            &instance.type_packs,
                        ),
                        result_uses,
                        &[path()],
                        diagnostics,
                    );
                    if result_uses.reports.has_errors() {
                        seen.push(checking);
                        continue;
                    }
                }
                if !graph_reports.has_errors() {
                    let paths = || vec![path()];
                    reusable &= !store_keys.in_instance(
                        program,
                        instance.declaration,
                        (Some(checked), false),
                        &[],
                        &paths,
                    );
                    super::requirements::made_in_branches(
                        program,
                        (instance.declaration, instance.test_candidates),
                        &checked.branch_types,
                        (at, &here),
                        discovered,
                    );
                }
                let mut link = None;
                let mut outgrown = false;
                checked.walk_calls(&mut |value| {
                    // ERR-9: one rejection of a law, where the function was
                    // given or here, is enough of a report of one call.
                    if let Some(report) = super::requirements::given_law_unmet(
                        program,
                        value,
                        &instance.functions,
                        instance.test_candidates,
                    ) {
                        reusable = false;
                        if !super::requirements::unmet_within(diagnostics, at) {
                            emit_instance_report(report, &[path()], diagnostics);
                        }
                        return;
                    }
                    let Some(child) = ForwardingInstance::for_check(program, value) else {
                        return;
                    };
                    // GEN-3, ERR-9: match the rejection at the written call
                    // before forwarding the child under the outer caller's
                    // location, where the two can no longer be matched.
                    // A body reused without rereading has its rejection
                    // in the declaration's diagnostics instead.
                    let rejected_here = |reports: &Diagnostics| {
                        rejected_instance(
                            program,
                            (child.declaration, value.at),
                            (&child.generics, &child.type_packs),
                            reports,
                        )
                    };
                    if rejected_here(&graph_reports) || rejected_here(diagnostics) {
                        return;
                    }
                    // GEN-13: a const input that grows past its budget
                    // ends the walk, as one past the instance bound does.
                    if child.outgrew_its_inputs() {
                        outgrown = true;
                        return;
                    }
                    let rejected = super::requirements::rejected_call(program, value);
                    // The final body can make new calls wherever the
                    // entries affect a type, including in a callback.
                    if !independent
                        .get(&value.at)
                        .is_some_and(|calls| calls.contains(&child))
                        && let Some(callee) = called_or_referenced(value)
                    {
                        let via = MakingPath::new(
                            MakingCall::new(
                                program,
                                child.declaration,
                                &child.generics,
                                &child.type_packs,
                                value.at,
                            ),
                            Some(here.clone()),
                        );
                        let mut default_reports = hgl_diagnostics::Diagnostics::new();
                        let before_defaults = discovered.len();
                        super::operator_defaults::check_forwarded_default(
                            program,
                            value,
                            discovered,
                            &mut default_reports,
                        );
                        // Default discoveries can have paths of their own.
                        reusable &=
                            before_defaults == discovered.len() && default_reports.is_empty();
                        if !default_reports.is_empty() {
                            let path: Vec<_> = via.calls().cloned().collect();
                            for report in default_reports.as_slice() {
                                emit_instance_report(
                                    report.clone(),
                                    std::slice::from_ref(&path),
                                    diagnostics,
                                );
                            }
                        }
                        super::requirements::made_forwarded_callee(
                            callee,
                            child.constants.clone(),
                            at,
                            via,
                            rejected,
                            discovered,
                        );
                    }
                    if forwarding.contains(&child.declaration) {
                        child.record_fit(program, rejected);
                        let caller = *link.get_or_insert_with(|| {
                            let index = parents.len();
                            parents.push(ForwardingParent {
                                path: here.clone(),
                                parent,
                                shape,
                            });
                            index
                        });
                        waiting.push_back((child, value.at, Some(caller)));
                    }
                });
                if outgrown {
                    past_the_limit(&[at], instance.declaration, program, diagnostics);
                    continue 'roots;
                }
            }
            seen.push(checking);
        }
        if reusable
            && diagnostics.is_empty()
            && program.rejected_instances.borrow().len() == known_rejections
            && let Some(key) = root_key
        {
            let walks = completed.entry(key.declaration).or_default();
            if walks.len() == COMPLETED_WALKS_PER_DECLARATION {
                walks.pop_front();
            }
            walks.push_back((key, first_discovery..discovered.len()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ForwardingInstance, PACK_GROWTH, PackInput, PackKey, PackShape, Scalar, Type};
    use crate::hir::{ReflectedInputs, TypePackArgument};
    use crate::{Argument, Constant, ConstantValue};
    use std::cell::Cell;

    thread_local! {
        /// Concrete instances visited by the forwarding walk during analysis.
        pub(super) static FORWARDING_VISITS: Cell<usize> = const { Cell::new(0) };
        /// Full equality checks made while looking for completed walks.
        pub(super) static COMPLETED_WALK_COMPARISONS: Cell<usize> = const { Cell::new(0) };
    }

    /// FN-19, GEN-7: distinct inputs to one declaration have bounded lookup work.
    #[test]
    fn distinct_pack_roots_have_bounded_lookup_work() {
        use super::COMPLETED_WALKS_PER_DECLARATION;
        use std::fmt::Write;

        let mut body = String::from(concat!(
            "const fn sink<...Ts>(xs: ...Ts) -> i64 => 1\n",
            "const fn top<const N: i64, ...Ts>(xs: ...Ts) -> i64 => N + sink(...xs)\n",
        ));
        let roots = 3 * COMPLETED_WALKS_PER_DECLARATION;
        for index in 0..roots {
            writeln!(
                body,
                "const fn call{index}(a: i64) -> i64 => top<{index}>(a)"
            )
            .unwrap();
        }
        let (diagnostics, comparisons) = crate::tests::analyse_with_core(
            &body,
            || COMPLETED_WALK_COMPARISONS.set(0),
            || COMPLETED_WALK_COMPARISONS.get(),
        );
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let limit = roots * COMPLETED_WALKS_PER_DECLARATION;
        assert!(
            (roots..=limit).contains(&comparisons),
            "{comparisons} comparisons"
        );
    }

    /// FN-19, GEN-7: equal outside calls walk one concrete forwarding graph.
    #[test]
    fn equal_pack_roots_share_their_walk() {
        let chain = concat!(
            "const fn sink<...Ts>(xs: ...Ts) -> i64 => 1\n",
            "const fn leaf<...Ts>(xs: ...Ts) -> i64 => sink(...xs)\n",
            "const fn mid<...Ts>(xs: ...Ts) -> i64 => leaf(...xs)\n",
            "const fn top<...Ts>(xs: ...Ts) -> i64 => mid(...xs)\n",
            "const fn first(a: i64) -> i64 => top(a, 1.0)\n",
        );
        let visits = |body: &str| {
            let (diagnostics, count) = crate::tests::analyse_with_core(
                body,
                || FORWARDING_VISITS.set(0),
                || FORWARDING_VISITS.get(),
            );
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
            count
        };
        let once = visits(chain);
        assert!(once >= 3);
        let equal = format!("{chain}const fn second(a: i64) -> i64 => top(a, 1.0)\n");
        assert_eq!(visits(&equal), once);
        let different = format!("{chain}const fn second(a: f64) -> i64 => top(a, 1.0)\n");
        assert!(visits(&different) > once);
    }

    /// FN-19, GEN-7p, FMT-4: each equal failing root keeps its own report.
    #[test]
    fn equal_failing_pack_roots_keep_their_call_paths() {
        use super::{Code, codes};

        let call = r#"top("{:x}", 1.5)"#;
        let body = concat!(
            "operator lab<T>{const pattern: str = \"<{}>\"}(value: T) -> str\n",
            "impl const fn lab{const pattern: str}(value: f64) -> str => format(pattern, value)\n",
            "impl const fn lab{const pattern: str}(value: i64) -> str => format(pattern, value)\n",
            "const fn top<...As>(const p: str, args: ...As) -> str => lab{pattern: p}(args[0])\n",
            "test first { assert top(\"{:x}\", 1.5) == \"\" }\n",
            "test second { assert top(\"{:x}\", 1.5) == \"\" }\n",
        );
        let (diagnostics, ()) = crate::tests::analyse_with_core(body, || {}, || {});
        let mut roots = Vec::new();
        for report in diagnostics.as_slice() {
            assert_eq!(report.code, Code::Catalogued(codes::FORMAT_SPECIFIER));
            assert!(
                report
                    .notes
                    .iter()
                    .any(|note| { note.contains("this call makes the instance `top<[f64]>`") })
            );
            assert!(
                report
                    .related
                    .iter()
                    .any(|label| { label.message == "the instance's body rejects here" })
            );
            roots.push(report.primary.span.start as usize);
        }
        roots.sort_unstable();
        let expected: Vec<_> = body
            .match_indices(call)
            .map(|(offset, _)| offset + "module m\n".len())
            .collect();
        assert_eq!(roots, expected, "{diagnostics:?}");
    }

    /// FN-4, GEN-3, ERR-9: binding a live callback selects the graph
    /// overload. Its failed requirement stops the walk before the nested
    /// function can apply the constrained struct.
    #[test]
    fn a_rejected_callback_consumer_makes_no_body_instances() {
        use super::{Code, codes};

        let common = r#"
struct Number<T> requires T == i64 { value: i64 }
const fn number<T>() -> i64 requires T == i64 => Number<T>(value: 17).value
"#;
        // The binding selects the rejected call during the graph reread.
        let selected = r#"
const fn pick<T>(x: T) -> i64 => 2
fn pick<T>(x: T) -> i64 requires T == i64 => number<T>()
fn apply(f: const fn(i64) -> str, t: i64) -> i64 => t + pick(f(1))
fn live(t: str) -> i64 => apply(fn(n) => t, 2)
"#;
        // Here apply already rejects pick at declaration time. Binding
        // the callback changes the child without rereading apply.
        let declared = r#"
const fn choose(x: i64) -> i64 => 2
fn choose(x: i64) -> i64 => x
fn pick<T>(x: T, f: const fn(i64) -> i64) -> i64 requires T == i64 =>
    number<T>() + choose(f(1))
fn apply(f: const fn(i64) -> i64) -> i64 => pick("text", f)
fn live(t: i64) -> i64 => apply(fn(n) => t + n)
"#;
        for body in [selected, declared] {
            let source = format!("{common}{body}");
            let (diagnostics, ()) = crate::tests::analyse_with_core(&source, || {}, || {});
            let [report] = diagnostics.as_slice() else {
                panic!("{diagnostics:?}");
            };
            assert_eq!(report.code, Code::Catalogued(codes::REQUIRES_UNMET));
            assert!(report.message.contains("of `pick`"), "{report:?}");
        }
    }

    /// FN-19: a reference in a pack entry can name a type or read a
    /// value. Only the latter is subject to the pack value check.
    #[test]
    fn pack_entry_references_keep_their_input_mode() {
        use crate::body::{OwnerId, Slot};
        use crate::values::operands::SourceOperands;

        let tree = crate::tests::store(
            "module m\nconst fn f<...Ts>(xs: ...Ts) -> i64 =>\n\
             pick(...{for k in arg_keys(Ts): { let a: Ts = Ts\n a }})\n",
        );
        let owner = OwnerId(0);
        let root = super::SourceUse {
            owner,
            used: tree.owner(owner).root(Slot::Body).unwrap(),
            store: tree,
        };
        let modes: Vec<_> = root
            .operations()
            .filter(|node| node.bare_name() == Some("Ts"))
            .map(|node| node.type_input())
            .collect();
        assert_eq!(modes, [false, true, false]);
    }

    /// FN-14/17: three finite copies of one typed callback introduce
    /// only a source edge and its selected leaf. A different leaf still
    /// makes a different validation context. Runtime HIR stays distinct.
    #[test]
    fn callback_copies_share_checks_without_losing_selected_sources() {
        use crate::hir::{
            AnonymousFunction, Body, Callee, Expr, ExprKind, Form, Stmt, ValueCategory,
        };
        use crate::types::FunctionType;

        let mut sources = hgl_source::SourceMap::new();
        let file = sources.add("callback.hgl", "fn() => f()").unwrap();
        let at = hgl_diagnostics::Location::new(file, hgl_source::Span::new(0, 11));
        let named = |declaration| Callee::Function {
            module: 0,
            declaration,
            generics: Vec::new(),
            type_packs: Vec::new(),
            defaulted: Vec::new(),
            requirements: Vec::new(),
            defer_pack_members: false,
            contextual: Vec::new(),
            test_candidates: None,
            options: None,
        };
        let callback = |callee| {
            Callee::Anonymous(Box::new(AnonymousFunction {
                at,
                template: FunctionType {
                    value: true,
                    parameters: Vec::new(),
                    named_pack: None,
                    result: Some(Type::Scalar(Scalar::I64)),
                    result_admits_none: false,
                    reference: false,
                },
                body: Body {
                    locals: Vec::new(),
                    statements: vec![Stmt::Expr(Expr {
                        kind: ExprKind::Call {
                            callee,
                            arguments: Vec::new(),
                            form: Form::Named,
                            text: None,
                            braced: Vec::new(),
                            lifted: false,
                        },
                        ty: Type::Scalar(Scalar::I64),
                        at,
                        category: ValueCategory::Value,
                        widened: false,
                    })],
                },
                captures: Vec::new(),
                pack_captures: Vec::new(),
                specialization: Default::default(),
            }))
        };
        let one = callback(named(0));
        let two = callback(one.clone());
        let three = callback(two.clone());
        let other = callback(callback(named(1)));
        let program = crate::Program::default();
        assert!(two != three);
        assert!(
            super::CallableCheck::of(&program, &two) == super::CallableCheck::of(&program, &three)
        );
        assert!(
            super::CallableCheck::of(&program, &two) != super::CallableCheck::of(&program, &other)
        );
    }

    /// GEN-13: the growth bound follows increasing widths of the same
    /// declaration across a call path. Unchanged and unrelated shapes do
    /// not spend that allowance.
    #[test]
    fn pack_growth_is_bounded_along_one_path() {
        let shape = PackShape {
            declaration: (0, 0),
            entries: PACK_GROWTH + 1,
        };
        let smaller = (0..shape.entries)
            .rev()
            .map(|entries| PackShape { entries, ..shape });
        assert!(!shape.exceeds_growth(smaller.clone().take(PACK_GROWTH)));
        assert!(shape.exceeds_growth(smaller));
        assert!(!shape.exceeds_growth(std::iter::repeat_n(shape, PACK_GROWTH * 2)));
        let other = PackShape {
            declaration: (0, 1),
            entries: 0,
        };
        assert!(!shape.exceeds_growth(std::iter::repeat_n(other, PACK_GROWTH * 2)));
    }

    /// GEN-13 and GEN-17: the shape includes both forwarded arguments and
    /// reflected types, independently of the const arguments beside them.
    #[test]
    fn pack_width_counts_bound_and_reflected_entries() {
        let ty = Type::Scalar(Scalar::I64);
        let mut reflected = TypePackArgument::positional(1, vec![ty.clone()]);
        reflected.reflected = Some(ReflectedInputs {
            fixed: 1,
            prefix: vec![(None, ty.clone())],
            forwarded: None,
        });
        let mut instance = ForwardingInstance {
            declaration: (0, 0),
            generics: vec![Argument::Constant(Constant {
                text: "1".into(),
                value: ConstantValue::Int(1),
            })],
            requirements: Vec::new(),
            functions: Vec::new(),
            type_packs: vec![reflected],
            pack_inputs: vec![PackInput {
                parameter: 0,
                key: PackKey::Position(0),
                ty,
            }],
            constants: Default::default(),
            test_candidates: None,
        };
        assert_eq!(PackShape::of(&instance).entries, 3);
        instance.type_packs.clear();
        assert_eq!(PackShape::of(&instance).entries, 1);
        instance.generics.clear();
        assert_eq!(PackShape::of(&instance).entries, 1);
    }
}
