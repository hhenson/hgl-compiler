//! The calls of a body that forward a pack (FN-19): which of them wait for
//! an instance, and what they pass to it. `pack_entries` expands the spreads
//! into entries; `arguments` and `operators` place them. What a callee requires
//! of a call that waits is judged by [`pending_requires`], and what the
//! candidates of an operator ask of its functions by [`pending_operators`].

mod pending_operators;
mod pending_requires;
mod witnesses;

use super::pack_entries::{ForwardedInput, pack_operand, spread_operands};
use crate::body::{
    Term,
    terms::{CoreName, Head, Operand, Policy, Predicate, Primitive},
};
pub(crate) use crate::instance_set::has_forwarded_calls;
pub(super) use crate::instance_set::{statements_need_pack_inputs, walk_nested_calls};
use crate::values::operands::SourceOperands;
use crate::values::{SourceUse, operands::ungrouped};
use easy_ext::ext;
use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Category, Code, Diagnostics, Location};

use super::modes::Modes;
use super::read_state::{BoundPack, ExpressionFit};
use super::{Typer, Written};
use crate::constant::Fault;
use crate::declared::{names_parameter, substitute_within};
use crate::hir::{
    BinaryOperator, Callee, Expr, ExprKind, Form, Local, PACK_ENTRY_LOCAL_PREFIX, PackInput, Stmt,
    ValueCategory,
};
use crate::program::{Binding, DeclarationKind, LocalKind, Role};
use crate::types::{Argument, Constant, ConstantValue, Pack, Parameter, Scalar, Type};
use crate::{codes, error};

/// TYPE-25.7: type arguments by callee parameter, shared by calls
/// retained in the body and those read only in a spread argument trial.
pub(super) fn call_key_arguments<'a>(
    program: &'a crate::Program,
    call: &'a Expr,
) -> Option<impl Iterator<Item = (Location, &'a Type)>> {
    let ExprKind::Call {
        callee:
            Callee::Function {
                module,
                declaration,
                generics,
                ..
            },
        ..
    } = &call.kind
    else {
        return None;
    };
    let crate::types::Detail::Callable(callee) = &program.modules[*module].details[*declaration]
    else {
        return None;
    };
    Some(
        callee
            .generics
            .iter()
            .zip(generics)
            .filter_map(|(generic, argument)| match argument {
                Argument::Type(ty) => Some((generic.at, ty)),
                _ => None,
            }),
    )
}

/// Binding and written-type passes still record source information for
/// both arms. Keep their diagnostics with the innermost CTRL-16 arm.
pub(crate) fn defer_pack_branch_reports(
    program: &mut crate::Program,
    blocks: &mut [crate::read::SetBlock],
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
    let mut block_places: HashMap<usize, Vec<usize>> = HashMap::new();
    for (index, block) in blocks.iter().enumerate() {
        if let Some(place) = diagnostics.index_of(block.report)
            && place >= start
        {
            block_places.entry(place).or_default().push(index);
        }
    }
    let mut sites = Vec::new();
    let deferred = diagnostics.take_from(start, |place, report| {
        // UNIT-7 excludes formal bindings from every written default
        // arm, even where CTRL-16 defers the arm's type checks.
        if report.code == Code::Catalogued(codes::DEFAULT_FORMAL_ARGUMENT) {
            return false;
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
            sites.push(site);
            if let Some(matched) = block_places.get(&place) {
                for &index in matched {
                    blocks[index].branch = Some(site);
                }
            }
        }
        branch.is_some()
    });
    for (site, report) in sites.into_iter().zip(deferred) {
        program.record_pack_branch_report(site, report);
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
        let connects = self.spread_connects(list);
        self.record_pack_connection(list.at(), connects);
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
        let keys = self.deferred_key_mark();
        let call = self.defer_pack_call_with(list, result, expected, false, |typer| {
            typer.unread_call(list).0
        })?;
        if self.deferred_key_mark() == keys {
            self.record_argument_keys(list);
        }
        Some(call)
    }

    /// A computed pack leaves its entries unread. A known callee can
    /// still supply the types for the arguments the call writes (FN-19).
    pub(super) fn defer_pack_call_with(
        &mut self,
        list: &SourceUse,
        result: Option<&Type>,
        expected: Option<&Type>,
        check_written: bool,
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
        // The call below keeps the arguments it reads, or drops them.
        let keeps = computed || check_written;
        let connects = self.spread_connects(list) || !keeps && self.written_connects(list);
        self.record_pack_connection(list.at(), connects);
        if keeps {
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

    /// The parameter behind the pack that `node` names or slices, where each
    /// of its entries is a connection of the graph being read (FN-3, FN-19).
    /// `None` for a pack a loop makes, whose entries can be ordinary values,
    /// and for one declared for a function (FN-8b), left to the instance.
    pub(super) fn connected_pack(&self, node: Written<'_>) -> Option<&'a Parameter> {
        if !self.in_composition() {
            return None;
        }
        let pack = self.pack_entries_of(node)?;
        let parameter = self.parameter_pack(pack)?;
        (self.is_temporal_input(pack)
            && !self.env.module.dependent_packs.contains_key(&parameter.at))
        .then_some(parameter)
    }

    /// Whether the call `list` gives a connection whatever entries its
    /// spreads have: a temporal function's result is one (FN-3), and so is
    /// that of any call given a pack, or a slice of one, that cannot be empty
    /// (FN-6, GEN-10, FN-19d). The arguments it writes beside them count
    /// where the call keeps them, or by [`Typer::written_connects`].
    fn spread_connects(&self, list: &SourceUse) -> bool {
        if !self.in_composition() {
            return false;
        }
        let callee = list.callee();
        // FN-17: a function parameter's template says what a call of it gives.
        let template = callee
            .as_ref()
            .and_then(|callee| self.source_local(callee))
            .is_some_and(
                |local| matches!(&self.flow.locals()[local].ty, Type::Function(of) if !of.value),
            );
        let named = callee
            .and_then(|callee| self.named_declarations(&callee))
            // GEN-8: a call that writes generic arguments has its own name.
            .or_else(|| self.named_declarations(list));
        // FN-4: of a pair, the operands decide which definition is called.
        let temporal = named.is_some_and(|(module, declarations)| {
            let unit = &self.env.program.modules[module];
            !declarations.is_empty()
                && declarations
                    .iter()
                    .all(|&index| unit.declarations[index].kind.role() == Some(Role::Temporal))
        });
        template
            || temporal
            || spread_operands(list).any(|spread| {
                self.connected_pack(spread.view()).is_some_and(|pack| {
                    let generics = &self.env.signature.generics;
                    let (least, _) = self.sliced_pack(spread.view()).map_or_else(
                        || super::unification::pack_bounds(pack, generics, None),
                        |slice| slice.extent,
                    );
                    least > 0
                })
            })
    }

    /// Whether an argument that the call `list` writes beside its spreads is
    /// a connection (FN-6), for a call that does not keep what it reads. Each
    /// is read as any expression is, so that [`Typer::category`] says it, and
    /// the reading is taken back, as [`Typer::pending_call_requires`] takes
    /// its own of the same arguments: it reports nothing, judges no test and
    /// no branch for the instances (EXPR-34, CTRL-16), and spends none of the
    /// construct's allowance (EXPR-5).
    fn written_connects(&mut self, list: &SourceUse) -> bool {
        if !self.in_composition() {
            return false;
        }
        let program = self.env.program;
        self.call_entries(list).into_iter().any(|(_, _, value)| {
            if let Some(connects) = self.known_connects(&value) {
                return connects;
            }
            let mark = self.mark();
            let rejected = program.rejected_instances.borrow().len();
            let allowance = (self.rereads, self.spent);
            let read = self.with_position(Modes::JUDGING_NOTHING, true, |typer| {
                typer.trial_reading(&value, &Type::Unknown, ExpressionFit::Value)
            });
            let connects = read.is_some_and(|(read, _)| {
                self.constant_place_category(&read) == ValueCategory::Connection
            });
            self.take_back(mark, false);
            self.keep_rejected(rejected);
            (self.rereads, self.spent) = allowance;
            connects
        })
    }

    /// Whether `value` is a connection, where that is known with no reading,
    /// and so with no copy of the locals to take one back: a literal and a
    /// module's constant are none, and a local is what it was declared as.
    fn known_connects(&self, value: &SourceUse) -> Option<bool> {
        let node = value.ungrouped();
        // EXPR-13: a configured symbol is a call, and an option can connect it.
        let signed = |node: &SourceUse| {
            !node.configured()
                && matches!(
                    node.term(),
                    Term::Apply {
                        head: Head::Identity(CoreName::Unary(_)),
                        ..
                    }
                )
                && (node.operand(Operand::Sole)).is_some_and(|part| part.ungrouped().literal())
        };
        if node.literal() || signed(&node) {
            return Some(false);
        }
        if !node.is_name() {
            return None;
        }
        let Some(local) = self.source_local(&node) else {
            let (module, declarations) = self.named_declarations(&node)?;
            let unit = &self.env.program.modules[module];
            return (declarations.iter())
                .all(|&index| unit.declarations[index].kind == DeclarationKind::Constant)
                .then_some(false);
        };
        let read = &self.flow.locals()[local];
        if self.names_pack(local) || matches!(read.ty, Type::Function(_)) {
            return None;
        }
        Some(match read.category {
            ValueCategory::Connection => true,
            ValueCategory::Unsettled => self.pack_connections.contains(&read.at),
            ValueCategory::Value => false,
        })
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
                true => (self.sliced_pack(pack.view()))
                    .map_or(BoundPack::Deferred(None), BoundPack::Slice),
                false => BoundPack::Deferred(None),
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
                    holds: None,
                });
                // FN-19a. Keep the typed initializer for later constant reads.
                locals.push((entry.key, local, std::rc::Rc::new(entry.value.clone())));
                statements.push(Stmt::Declare {
                    local,
                    value: Some(entry.value),
                });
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
            BoundPack::Deferred(Some(comprehension.clone()))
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
                let program = self.env.program;
                super::held::held_type(program, super::held::omission_removed(program, ty))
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
                kind: entry.read(pack),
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
                && self.reads_runtime_binding(&condition, &[])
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
                    matches!(
                        ty,
                        Type::Unknown | Type::Hole | Type::Scalar(Scalar::I64 | Scalar::Str)
                    )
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

/// What a call passes to a pack.
#[ext(CallPackInputs)]
impl crate::Program {
    /// The type and source key of each pack entry bound to a call (FN-8,
    /// FN-19). A concrete parameter type takes precedence over the type
    /// of the argument read at the call. For a trace that supplies an
    /// independently typed entry, use its replay payload (TST-5).
    /// `generics` is what the generic parameters of `callee` stand for: its
    /// own arguments, or those with each open default completed (GEN-2d).
    pub(crate) fn call_pack_inputs(
        &self,
        callee: &Callee,
        generics: &[Argument],
        signature: &crate::Signature,
        arguments: &[crate::hir::Argument],
    ) -> Vec<PackInput> {
        let types = super::shared_packs::entry_types(signature, callee.type_packs(), arguments);
        let bindings: Vec<_> = signature
            .generics
            .iter()
            .map(|parameter| parameter.at)
            .zip(generics)
            .collect();
        // MAP-2, MAP-7, FN-1: an ordinary argument given to a fixed map's
        // const callback parameter must remain ordinary in each composed call.
        let ordinary = super::callback_bindings::fixed_map_bindings(self, callee, arguments)
            .into_iter()
            .flat_map(|(_, bindings)| bindings)
            .filter(|binding| binding.is_constant())
            .filter_map(|binding| {
                let (index, argument) = binding.given?;
                (argument.value.category == ValueCategory::Value).then_some(index)
            })
            .collect::<HashSet<_>>();
        arguments
            .iter()
            .enumerate()
            .filter_map(|(position, argument)| {
                let parameter = argument.parameter?;
                let key = argument.pack.as_ref()?;
                let declared = &signature.parameters[parameter];
                let expected = types[position]
                    .cloned()
                    .unwrap_or_else(|| substitute_within(&declared.ty, &bindings));
                let unresolved = expected.any_part(
                    &|part| {
                        matches!(
                            part,
                            Type::Unknown
                                | Type::Hole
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
                let ordinary = ordinary.contains(&position);
                // Retain only the normalized value, with no caller-local
                // references, for child calls that need it during specialization.
                let constant = ordinary
                    .then(|| {
                        use crate::known_constants::{INPUT_DEPTH, Reader, input_key};
                        let value = Reader::new(self)
                            .read_input(&argument.value, INPUT_DEPTH, &[])
                            .ok()?;
                        let key = input_key(&value).ok()?;
                        Some(Box::new((key, value)))
                    })
                    .flatten();
                Some(PackInput {
                    parameter,
                    key: key.clone(),
                    ty,
                    ordinary,
                    constant,
                    function: match &argument.value.kind {
                        ExprKind::StaticCallable(function) => Some(function.clone()),
                        _ => None,
                    },
                })
            })
            .collect()
    }
}
