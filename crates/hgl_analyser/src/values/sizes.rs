//! The sizes a generic application gives a list or a window (TYPE-10,
//! TYPE-11). A size written as a constant is held to its rules where it
//! is read (`read`). One that names a generic value parameter, the `N`
//! of `items: list<i64, N>`, is known only where the parameter is given
//! a value: by a struct application written in a type, `Fixed<-1>`, or
//! by a call of a generic function, `sized<-1>(xs)`. Each such size is
//! held to the same rules there, and reported at the application. Part
//! of the typing pass ([`super`]).
//!
//! The sizes inside a generic body, a local's `list<i64, N - 3>`, are
//! held in each instance ([`instance_sizes`]): GEN-7 checks what the body
//! does with a generic argument "as for the same body written with the
//! instance's types", and rejects at the call that makes the instance.
//! Local graph annotations are checked against the body scope as they
//! are read.

use super::Written;
use super::modes::Modes;
use super::operands::Read;
use super::typer::absent_type_argument;
use crate::body::{
    OwnerId, OwnerRole, Slot, Term, Use,
    terms::{Aggregate, CoreName, Head, Literal, Operand, Primitive, ReadMode, TypeConstructor},
    walk,
};
use crate::values::tables::BranchTables;
use crate::values::written::OperandUses;
use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};
use std::collections::HashMap;

use super::{Typer, inference::mentions};
use crate::constant::Fault as ConstantFault;
use crate::declared::{
    MemberBinding, MemberTypes, PATHS, field_types, holds_unknown, packs_of, substitute_within,
};
use crate::hir::ValueCategory;
use crate::program::Program;
use crate::substitution::{Specialization, tests_a_pack_key};
use crate::type_facts::symbolic;
use crate::type_parts::too_large;

use crate::types::{
    Argument, CallArguments, Constant, ConstantValue, Detail, NamedKind, Scalar, Signature, Type,
    WrittenType,
};
use crate::{codes, error};

/// Puts the generic packs of one application, call or instance in place in
/// the types of its declaration (GEN-10, GEN-17c).
#[derive(Clone, Copy)]
struct SizeProjection<'a> {
    /// Where each pack it puts in place is declared.
    packs: &'a [Location],
    /// The type with what is given in place, where it is told.
    place: &'a dyn Fn(&Type) -> Option<Type>,
}

impl<'a> Written<'a> {
    fn constructor(self) -> Option<TypeConstructor> {
        match self.term() {
            Term::Apply {
                head: Head::Primitive(Primitive::Type(kind)),
                ..
            } => Some(*kind),
            _ => None,
        }
    }

    /// TYPE-10, TYPE-11: type arguments and extents share generic slots.
    /// A missing expression and an unbounded list supply no value to check.
    fn extents(self) -> impl Iterator<Item = Self> {
        self.extent_slots().into_iter().flatten()
    }

    /// [`Written::extents`] by slot: one that supplies no value to check
    /// is `None` in its slot, so the extent written after it keeps its own
    /// (a window's `rolling_window<T, , minimum>`, TYPE-11).
    fn extent_slots(self) -> Vec<Option<Self>> {
        self.inputs()
            .iter()
            .filter(|input| input.mode != ReadMode::Type)
            .map(move |input| {
                let value = self.child_use(input.value)?;
                (!matches!(
                    value.term(),
                    Term::Gap { .. } | Term::Atom(Literal::Unbounded)
                ) && value.constructor() != Some(TypeConstructor::Pack))
                .then_some(value)
            })
            .collect()
    }
}

impl<'a> Typer<'a> {
    /// Checks constant size expressions in declaration-level `rolling_window`
    /// and `list` types where `read` could not establish a type, such as an
    /// unsupported operator pairing (`duration // i64`, TYPE-11 / OPS-1), and
    /// checks the resulting type against TYPE-10 / TYPE-11.
    pub(super) fn check_declaration_size_expressions(&mut self) {
        let owner = self.env.declaration.typing_owner();
        let body = self.env.tree().owner(owner);
        let role = body.declaration.role;
        let mut roots = body
            .roots
            .iter()
            .filter(|(slot, _)| match role {
                OwnerRole::Constant => matches!(slot, Slot::Type),
                OwnerRole::Instantiate => true,
                OwnerRole::Struct => matches!(
                    slot,
                    Slot::GenericType(_)
                        | Slot::GenericDefault(_)
                        | Slot::Base(_)
                        | Slot::Requires
                        | Slot::MemberType(_)
                ),
                OwnerRole::NativeType => matches!(slot, Slot::MemberType(_)),
                OwnerRole::Function | OwnerRole::Operator | OwnerRole::NativeFunction => matches!(
                    slot,
                    Slot::GenericType(_)
                        | Slot::ConfigType(_)
                        | Slot::ParamType(_)
                        | Slot::Result
                        | Slot::Requires
                        | Slot::PropertyDomain(_)
                ),
                // SVC-2, SVC-10: the same header, with what is served.
                OwnerRole::Interface | OwnerRole::Adaptor | OwnerRole::NativeAdaptor => matches!(
                    slot,
                    Slot::GenericType(_)
                        | Slot::ConfigType(_)
                        | Slot::ParamType(_)
                        | Slot::Result
                        | Slot::Served(_)
                        | Slot::Requires
                ),
                _ => false,
            })
            .peekable();
        // The stack visits the children of one container last to first.
        // A struct's generics and bases each occupy a single such container.
        while let Some(&(slot, root)) = roots.next() {
            let mut group = vec![self.env.program.operand_use(owner, root)];
            while let Some(&&(next, used)) = roots.peek() {
                if role != OwnerRole::Instantiate
                    && !(role == OwnerRole::Struct
                        && matches!(
                            (slot, next),
                            (
                                Slot::GenericType(_) | Slot::GenericDefault(_),
                                Slot::GenericType(_) | Slot::GenericDefault(_)
                            ) | (Slot::Base(_), Slot::Base(_))
                        ))
                {
                    break;
                }
                roots.next();
                group.push(self.env.program.operand_use(owner, used));
            }
            self.check_size_expressions(group, true, role == OwnerRole::Instantiate);
        }
    }

    /// TYPE-10, TYPE-11: check annotations, leaving constructor expressions
    /// to the reader of their explicit arguments.
    pub(super) fn check_written_size_expressions_at(&mut self, owner: OwnerId, used: Use) {
        let node = self.env.program.operand_use(owner, used);
        if node.constructor().is_some()
            || matches!(
                node.term(),
                Term::Apply {
                    head: Head::Primitive(Primitive::Specialize),
                    ..
                }
            )
        {
            self.check_size_expressions(vec![node], false, false);
        }
    }

    /// The explicit generic arguments of a call or callable reference.
    pub(super) fn call_arguments_at(
        &mut self,
        owner: OwnerId,
        used: Use,
    ) -> Option<&'a CallArguments> {
        let call = self.env.call_of(owner, used)?;
        self.check_written_type(owner, used);
        let written = self.env.program.operand_use(owner, used);
        // GEN-8: a provisional projection reads these arguments again.
        if !call.arguments.is_empty() {
            self.retain_read(Read::Generics, written.at(), written);
        }
        // TYPE-10, TYPE-11: check explicit generic type arguments in instances
        // too so a live window size in a selected branch is judged there (#5719).
        if !self.modes.lexical_default_dependencies() {
            // GEN-8, ERR-9: the entries pair with the arguments in order.
            let mut entries = crate::read::generic_entries(written.body(), used).into_iter();
            for (_, argument) in &call.arguments {
                let source = entries.next().map(|entry| written.to(entry).site());
                if matches!(argument, Argument::Type(_))
                    && let Some(site) = self.carried_site(source)
                {
                    self.check_type_size_at(site);
                }
            }
        }
        Some(call)
    }

    /// Check a written use when the body reads it, including in the
    /// selected branch of a concrete pack condition (GEN-1, CTRL-16).
    pub(super) fn check_written_type(&mut self, owner: OwnerId, used: Use) {
        if let Some((at, fault)) = self.env.guarded_fault(owner, used) {
            self.pack_member_fault(*at, fault);
        }
        if let Some(at) = self.env.absent_type(owner, used) {
            self.results.diagnostics.emit(absent_type_argument(at));
        }
    }

    /// Checks a generic type argument at the occurrence selected by the typer.
    pub(super) fn check_type_size_at(&mut self, site: crate::body::Site) {
        if let Some(node) = self.env.program.at_site(site) {
            self.check_size_expressions(vec![node], false, false);
        }
    }

    fn check_size_expressions(
        &mut self,
        mut nodes: Vec<Written<'_>>,
        in_header: bool,
        visit_type_queries: bool,
    ) {
        while let Some(node) = nodes.pop() {
            if !visit_type_queries
                && matches!(
                    node.term(),
                    Term::Apply {
                        head: Head::Primitive(Primitive::TypeQuery),
                        ..
                    }
                )
            {
                continue;
            }
            match node.constructor() {
                Some(TypeConstructor::List) => self.check_list_size_expression(node, in_header),
                Some(TypeConstructor::RollingWindow) => {
                    self.check_window_size_expressions(node, in_header)
                }
                _ => {
                    // EXPR-15: the generated update already contains the
                    // place. Follow it once with the RHS and configuration.
                    if matches!(
                        node.term(),
                        Term::Apply {
                            head: Head::Primitive(Primitive::Store),
                            ..
                        }
                    ) && let Some(update) = node.operand(Operand::Value)
                        && update.site() == node.site()
                    {
                        nodes.push(update);
                        continue;
                    }
                    // TYPE-10, TYPE-11: push siblings in written order.
                    // Core edge order can put an arm before its guard.
                    let mut children = node.term().edges();
                    children.sort_unstable_by_key(|(_, child)| {
                        node.body().origin(child.at).source_order
                    });
                    nodes.extend(children.into_iter().map(|(_, used)| node.to(used)));
                    continue;
                }
            }
            nodes.extend(
                node.inputs()
                    .iter()
                    .filter(|input| input.mode == ReadMode::Type)
                    .map(|input| node.to(input.value)),
            );
        }
    }

    /// Checks one `list<T, size>` size expression when `read` could not give
    /// it a type, enforcing `i64` (TYPE-10) on the resolved expression type.
    fn check_list_size_expression(&mut self, node: Written<'_>, in_header: bool) {
        let Some(size) = node.extents().next() else {
            return;
        };
        let count = Type::Scalar(Scalar::I64);
        let Some(ResolvedSize::Evaluated(ty)) =
            self.resolve_size_expression(size, Some(&count), in_header)
        else {
            return;
        };
        if let Some(report) = list_kind_fault(size.at(), &ty) {
            self.results.diagnostics.emit(report);
        }
    }

    /// Checks `rolling_window<V, max, min>` size expressions when `read` could
    /// not give one a type, enforcing `i64` or `duration` and kind agreement
    /// between maximum and minimum (TYPE-11).
    fn check_window_size_expressions(&mut self, node: Written<'_>, in_header: bool) {
        let mut sizes = node.extent_slots().into_iter();
        // A missing maximum leaves a written minimum to be judged by itself.
        let max_node = sizes.next().flatten();
        let min_node = sizes.next().flatten();
        let max_resolved =
            max_node.and_then(|max| self.resolve_size_expression(max, None, in_header));
        let min_resolved =
            min_node.and_then(|min| self.resolve_size_expression(min, None, in_header));

        let check_kind = |this: &mut Self,
                          size_node: Written<'_>,
                          resolved: Option<&ResolvedSize>|
         -> Option<WindowSizeKind> {
            let resolved = resolved?;
            match window_kind(size_node.at(), resolved.ty()) {
                Ok(kind) => Some(kind),
                Err(report) => {
                    // The constant reader has already reported a size it could
                    // value. One this pass resolved, as a constant expression
                    // or a live connection, says something new here.
                    if !matches!(resolved, ResolvedSize::Constant(_)) {
                        this.results.diagnostics.emit(*report);
                    }
                    None
                }
            }
        };

        let max_kind = max_node.and_then(|max| check_kind(self, max, max_resolved.as_ref()));
        let Some(min_node) = min_node else {
            return;
        };
        let min_kind = check_kind(self, min_node, min_resolved.as_ref());
        // The constant reader has already reported the kinds of the sizes
        // it could value; only a size this pass resolved says something
        // new here.
        let newly_resolved = matches!(
            max_resolved,
            Some(ResolvedSize::Evaluated(_) | ResolvedSize::Connection(_))
        ) || matches!(
            min_resolved,
            Some(ResolvedSize::Evaluated(_) | ResolvedSize::Connection(_))
        );
        if newly_resolved
            && let Some(max_node) = max_node
            && let (Some(max_kind), Some(min_kind)) = (max_kind, min_kind)
            && let Some(problem) = mixed_kinds(max_kind, min_kind)
        {
            self.results.diagnostics.emit(
                error(
                    Category::Type,
                    codes::ROLLING_WINDOW_SIZE_KIND,
                    min_node.at(),
                    problem,
                    "TYPE-11",
                )
                .with_related(max_node.at(), "the maximum"),
            );
        }
    }

    /// Resolves a size expression: returns `Constant` when `crate::constant`
    /// already typed it (already checked in `read`), `Evaluated` when
    /// `self.expression` checked it cleanly here and established a type, or
    /// `Connection` when a graph read is a live connection (TYPE-11: its
    /// type gives its kind, while it is no constant).
    fn resolve_size_expression(
        &mut self,
        size: Written<'_>,
        expected: Option<&Type>,
        in_header: bool,
    ) -> Option<ResolvedSize> {
        // TYPE-7, TYPE-10, TYPE-11: a bare implied member has no receiver,
        // and a bracket literal has no independent collection type.
        let contextual = match size.term() {
            Term::Apply {
                head: Head::Identity(CoreName::GetAttr),
                ..
            } => size.operand(Operand::Base).is_none(),
            Term::Apply {
                head:
                    Head::Primitive(Primitive::Aggregate(Aggregate::Sequence) | Primitive::TypeQuery),
                ..
            } => true,
            _ => false,
        };
        // UNIT-13: `read` has reported a size with a call or an `if` in it.
        if crate::read::no_size_form(size.body(), size.used) {
            return None;
        }
        if size.null() || (contextual && size.used.at == size.body().term_site(size.used.term)) {
            return None;
        }
        match self.typed_value(size, expected) {
            Err(ConstantFault::Reported) => return None,
            Ok(read) => {
                if !read.defers_to_expected_operator(expected)
                    && let Some(ty) = read.ty()
                {
                    return Some(ResolvedSize::Constant(ty.clone()));
                }
            }
            Err(_) => {}
        }
        let evaluate = |this: &mut Self, place: Option<&Type>| {
            let mark = this.mark();
            let was_graph = this.modes.graph();
            let (expr, is_connection) =
                this.with_position(Modes::GRAPH, was_graph && !in_header, |this| {
                    let expr = this.expression_use(size, place);
                    let is_connection =
                        was_graph && this.category(&expr) == ValueCategory::Connection;
                    (expr, is_connection)
                });
            let has_lambda = !in_header
                && was_graph
                && walk::reached(size.body(), [size.used])
                    .iter()
                    .any(|part| matches!(size.body().term(part.term), Term::Lambda { .. }));
            let lambda_phase_only = has_lambda
                && this.results.diagnostics.len() > mark.results.diagnostics
                && this.results.diagnostics.as_slice()[mark.results.diagnostics..]
                    .iter()
                    .all(|d| {
                        matches!(
                            d.code,
                            hgl_diagnostics::Code::Catalogued(
                                codes::BINDING_CATEGORY | codes::CONNECTION_AS_CONSTANT
                            )
                        )
                    });
            (mark, expr, is_connection, lambda_phase_only)
        };
        let (mut mark, mut expr, is_connection, lambda_phase_only) = evaluate(self, expected);
        if lambda_phase_only {
            self.take_back(mark, false);
            return None;
        }
        // A type annotation is no runtime read: the connection is taken
        // back either way. Its type still tells TYPE-11 the kind of a
        // size the constant reader could not value.
        if is_connection {
            let clean = self.take_back(mark, false);
            return clean.then_some(ResolvedSize::Connection(expr.ty));
        }
        // If expecting a specific count type rejected an expression that has a
        // clean non-count candidate (such as Core's `date + tenor -> date`),
        // re-evaluate without expectation so TYPE-10 can report the wrong kind.
        if self.results.diagnostics.len() > mark.results.diagnostics && expected.is_some() {
            self.take_back(mark, false);
            let fallback = evaluate(self, None);
            if fallback.2 || fallback.3 {
                self.take_back(fallback.0, false);
                return None;
            }
            mark = fallback.0;
            expr = fallback.1;
        }
        let clean = self.results.diagnostics.len() == mark.results.diagnostics;
        self.selection.restore_unsettled(mark.selection);
        self.restore_type_queries(mark.type_queries);
        self.results.discard_size_read(&mark.results);
        self.restore_read(&mut mark, false);
        if !clean {
            return None;
        }
        Some(ResolvedSize::Evaluated(expr.ty))
    }

    /// CTRL-16, TYPE-10, TYPE-11: what `size`, which reads a range's name, is
    /// in this pass: the size of a list where `listed`, else of a window.
    /// What reading it reports is left to the check of the written type and
    /// to the constant reader.
    pub(super) fn pass_size(&mut self, size: Written<'_>, listed: bool) -> PassSize {
        let count = Type::Scalar(Scalar::I64);
        let mark = self.mark();
        let resolved = self.resolve_size_expression(size, listed.then_some(&count), false);
        self.take_back(mark, false);
        let Some(resolved) = resolved else {
            return PassSize::Constant;
        };
        let live = matches!(resolved, ResolvedSize::Connection(_));
        if listed {
            let report = if live {
                Some(live_list_size(size.at()))
            } else {
                list_kind_fault(size.at(), resolved.ty())
            };
            return report.map_or(PassSize::Constant, |report| {
                PassSize::Refused(Box::new(report))
            });
        }
        match window_kind(size.at(), resolved.ty()) {
            Err(report) => PassSize::Refused(report),
            Ok(_) if live => PassSize::Live,
            Ok(_) => PassSize::Constant,
        }
    }

    /// TYPE-11: the kind of the window's size `size` by the type of the
    /// constant it is, known also where its value is not worked out (UNIT-13).
    /// `None` where it is no constant of either kind, where its evaluation
    /// fails, and where `read` has reported its form.
    pub(super) fn constant_size_kind(&self, size: Written<'_>) -> Option<WindowSizeKind> {
        if crate::read::no_size_form(size.body(), size.used) {
            return None;
        }
        let read = self.typed_value(size, None).ok()?;
        if read.evaluation_failed() {
            return None;
        }
        window_kind(size.at(), read.ty()?).ok()
    }

    /// TYPE-10 and TIME-2: an annotation in a graph cannot take a
    /// connection as its fixed list size. The type pass cannot classify
    /// the expression until the body has assigned categories to locals.
    pub(super) fn reject_connection_list_size(&mut self, annotation: Written<'_>) -> bool {
        let count = Type::Scalar(Scalar::I64);
        let mut types = vec![annotation];
        while let Some(ty) = types.pop() {
            types.extend(
                ty.inputs()
                    .iter()
                    .filter(|input| input.mode == ReadMode::Type)
                    .map(|input| ty.to(input.value))
                    .filter(|part| {
                        !matches!(
                            part.constructor(),
                            Some(TypeConstructor::Function(_) | TypeConstructor::Pack)
                        )
                    }),
            );
            if ty.constructor() != Some(TypeConstructor::List) {
                continue;
            }
            let Some(size) = ty.extents().next() else {
                continue;
            };
            // UNIT-13: `read` has reported a size with a call or an `if` in it.
            if crate::read::no_size_form(size.body(), size.used) {
                continue;
            }
            if !matches!(
                self.read_value(size, Some(&count)),
                Err(crate::constant::Fault::NotConstant)
            ) {
                continue;
            }
            // Query the category without leaving a runtime read in the
            // body. The annotation itself is still read as a type.
            let mark = self.mark();
            let value = self.expression_use(size, Some(&count));
            let category = self.category(&value);
            self.take_back(mark, false);
            // An instance can give this extent a concrete callback or operator.
            if category == ValueCategory::Unsettled {
                self.results.defer_list_size();
            }
            if category == ValueCategory::Connection {
                // ERR-9: a size that reads a range's name has it already
                // ([`Typer::pass_size`]), and `emit` drops an equal report.
                self.results.diagnostics.emit(live_list_size(size.at()));
                return true;
            }
        }
        false
    }
}

/// How deep the fields of the structs a type applies are followed. A
/// struct may hold another of itself with other arguments, `list<G<N +
/// 1>>` in `G<const N: i64>`, so the structs reached need not end; past
/// this depth nothing more is held.
const DEPTH: usize = 32;

/// How many struct applications one type written, or one call, has
/// followed at most. Two fields that each apply the struct again with
/// other arguments would double the applications at each depth.
const APPLICATIONS: usize = 256;

/// A size that TYPE-10 or TYPE-11 rejects, as an application gives it.
struct Fault {
    /// The field it is in, through the fields of the structs on the
    /// way: `["inner", "items"]`. Empty where the type given is itself
    /// the list or the window.
    path: Vec<String>,
    /// The list or the window, with the size the application gives it:
    /// `list<i64, -1>`. `None` where the check of the field stopped.
    holder: Option<Type>,
    /// The catalogued code: `list.size`, `rolling_window.size_bounds`,
    /// `rolling_window.size_kind`, or `constant.failure` where the size
    /// has no value.
    code: &'static str,
    /// The rule it breaks: TYPE-10 or TYPE-11.
    rule: &'static str,
    /// What is wrong with the size: `a list's size is not negative`.
    problem: String,
}

impl Fault {
    /// The report of this fault at `at`, an application described as
    /// `what` (`` `Fixed<-1>` ``, `this call of \`sized\``) that gives
    /// it to `place` (`items`, `its result`).
    fn report(&self, at: Location, what: &str, place: Option<&str>) -> Diagnostic {
        let field = (!self.path.is_empty()).then(|| format!("`{}`", self.path.join(".")));
        let place = match (place, field) {
            (Some(place), Some(field)) => format!("{place}'s field {field}"),
            (Some(place), None) => place.to_string(),
            (None, Some(field)) => field,
            (None, None) => "a type".to_string(),
        };
        let problem = &self.problem;
        let message = match &self.holder {
            Some(holder) => format!("{what} makes {place} a `{holder}`: {problem}"),
            None => format!("checking {place} of {what} {problem}"),
        };
        error(Category::Type, self.code, at, message, self.rule)
    }
}

/// Holds each struct application written in the program's types to the
/// sizes it gives: TYPE-10, "fixed sizes are nonnegative integer
/// constants", and TYPE-11's bounds and kinds of a window's sizes. TYPE-4:
/// a struct's own field has its type "with the arguments the struct is
/// given", and a field from a parent "the type that parent's arguments
/// give it". A fault is reported where the type is written, once for
/// each type written.
pub(super) fn applied_sizes(program: &Program, diagnostics: &mut Diagnostics) {
    let mut unselected = HashMap::new();
    for module in &program.modules {
        for (key, written) in module.keyed_annotations() {
            // CTRL-16: a branch that is not read, or that an instance
            // selects, has its types judged there ([`branch_size`]).
            let branches = unselected
                .entry(key.owner())
                .or_insert_with(|| super::tables::unjudged_branches(program, key.owner()));
            if (branches.iter()).any(|&branch| program.body_tree.contains_term(branch, key)) {
                continue;
            }
            for report in applied_faults(program, written) {
                diagnostics.emit(report);
            }
        }
    }
}

/// The fault of each struct application in `written`, by its own arguments.
pub(super) fn applied_faults(program: &Program, written: &WrittenType) -> Vec<Diagnostic> {
    let mut applications = Vec::new();
    applications_in(&written.ty, &mut applications);
    let faults = applications.into_iter().filter_map(|application| {
        let fault = struct_fault(program, application, &[], 0, &mut Vec::new())?;
        Some(fault.report(written.at, &format!("`{application}`"), None))
    });
    faults.collect()
}

/// The written sizes of the list or the window around the open size `open`:
/// a list's size, or a window's maximum and minimum.
pub(super) fn written_sizes<'a>(
    program: &'a Program,
    open: &super::SourceUse,
) -> Option<[Option<Written<'a>>; 2]> {
    let size = program.operand_use(open.owner, open.used).own();
    let holder = (size.body().parents.ancestors(size.used.term))
        .map(|around| size.to(around))
        .find(|around| {
            matches!(
                around.constructor(),
                Some(TypeConstructor::List | TypeConstructor::RollingWindow)
            )
        })?;
    let mut sizes = holder.extent_slots().into_iter();
    Some([sizes.next().flatten(), sizes.next().flatten()])
}

/// The sizes of a list or a window in a loop's pass: a list's size in the
/// first slot, or a window's maximum and minimum.
pub(super) struct GivenSizes {
    /// Which of them the pass gives.
    pub(super) given: [bool; 2],
    /// The kind of one whose value does not tell it: one that stays live in
    /// the pass, or a constant that is not worked out.
    pub(super) kinds: [Option<WindowSizeKind>; 2],
    /// Where each is written.
    pub(super) places: [Location; 2],
}

/// CTRL-16, TYPE-10, TYPE-11: the fault in the own sizes of `holder`, a list
/// or a window, that `sizes` tells of this pass. It is reported at the size, as
/// one written as a constant is where it is read (`read`).
pub(super) fn pass_fault(holder: &Type, sizes: &GivenSizes) -> Option<Diagnostic> {
    let [first, second] = sizes.places;
    let mut related = None;
    let (at, (code, rule, problem)) = match holder {
        Type::List {
            size: Some(size), ..
        } if sizes.given[0] => {
            let problem = list_size_problem(&size.value)?;
            (first, (codes::LIST_SIZE, "TYPE-10", problem))
        }
        Type::RollingWindow {
            maximum, minimum, ..
        } if sizes.given[0] || sizes.given[1] => {
            let kind = |slot: usize, size: &Constant| match WindowSizeKind::of(&size.value) {
                WindowSizeKind::Unknown => sizes.kinds[slot].unwrap_or(WindowSizeKind::Unknown),
                known => known,
            };
            let mixed = minimum
                .as_ref()
                .and_then(|minimum| mixed_kinds(kind(0, maximum), kind(1, minimum)));
            if let Some(problem) = mixed {
                related = Some(first);
                let code = codes::ROLLING_WINDOW_SIZE_KIND;
                (second, (code, "TYPE-11", problem))
            } else {
                let given = (sizes.given[0], sizes.given[1]);
                let problem = window_problem((maximum, minimum.as_ref()), given)?;
                // What is wrong without the minimum too is the maximum's fault.
                let alone = window_problem((maximum, None), given);
                let at = if alone.as_ref() == Some(&problem) {
                    first
                } else {
                    second
                };
                (at, problem)
            }
        }
        _ => return None,
    };
    let fault = Fault {
        path: Vec::new(),
        holder: Some(holder.clone()),
        code,
        rule,
        problem,
    };
    let report = fault.report(at, "this pass of the loop", Some("this type"));
    Some(match related {
        Some(maximum) => report.with_related(maximum, "the maximum"),
        None => report,
    })
}

/// The first fault in the sizes `declared` has once `given` is put in
/// place of the generic parameters declared at `own`, at any depth.
/// `declared` is a type of a callee's signature, written in its own
/// generic parameters; `given` gives each of them its argument.
fn signature_fault(
    program: &Program,
    declared: &Type,
    own: &[Location],
    given: &[Argument],
    project: SizeProjection<'_>,
) -> Option<Fault> {
    let map: Vec<(Location, &Argument)> = own.iter().copied().zip(given).collect();
    let mut seen = Vec::new();
    fault_in(
        program,
        declared,
        (&map, own),
        (&[], 0),
        &mut seen,
        Some(project),
    )
}

/// Reports the first fault [`signature_fault`] finds in a call's
/// parameters or result: the call written at `at` of `callee`, which
/// gives the generic parameters declared at `own` the arguments `given`.
/// GEN-2: a call resolves its callee's generics from what it writes, its
/// place, its arguments, or a default; TYPE-10 and TYPE-11 hold of the
/// types the callee's signature has with them in place.
pub(super) fn call_sizes(
    program: &Program,
    (at, callee): (Location, &str),
    signature: &Signature,
    (own, given, type_packs): (&[Location], &[Argument], &[crate::hir::TypePackArgument]),
    diagnostics: &mut Diagnostics,
) {
    // A pack that is still to be completed has no known number of types. It
    // stays as it is written, and what the others give is put in place.
    let settled: Vec<_> = (type_packs.iter())
        .filter(|pack| !pack.infer_from_arguments && pack.forwarded_from.is_none())
        .cloned()
        .collect();
    let packs = crate::pack_types::PackTypes::new(&signature.generics, &settled);
    let places: Vec<Location> = packs.bindings().iter().map(|(at, _)| *at).collect();
    let open: Vec<Location> = (packs_of(&signature.generics).into_iter())
        .filter(|at| !places.contains(at))
        .collect();
    let map: Vec<_> = (own.iter().copied().zip(given))
        .filter(|(at, _)| !open.contains(at))
        .collect();
    let place = |ty: &Type| packs.project(ty, &map).ok();
    let project = SizeProjection {
        packs: &places,
        place: &place,
    };
    let what = format!("this call of `{callee}`");
    for parameter in &signature.parameters {
        if let Some(fault) = signature_fault(program, &parameter.ty, own, given, project) {
            let place = format!("its parameter `{}`", parameter.name);
            diagnostics.emit(fault.report(at, &what, Some(&place)));
            return;
        }
    }
    if let Some(result) = &signature.result
        && let Some(fault) = signature_fault(program, result, own, given, project)
    {
        diagnostics.emit(fault.report(at, &what, Some("its result")));
    }
}

/// GEN-7l, TYPE-10, TYPE-11: a call that forwards a constant can
/// settle a signature size even if the callee has no body to check.
pub(super) fn forwarded_size(
    program: &Program,
    (module, declaration): (usize, usize),
    at: Location,
    given: &[Argument],
    packs: &[crate::hir::TypePackArgument],
) -> Option<Diagnostic> {
    if !given
        .iter()
        .any(|argument| matches!(argument, Argument::Constant(_)))
    {
        return None;
    }
    let unit = &program.modules[module];
    let Detail::Callable(signature) = unit.details.get(declaration)? else {
        return None;
    };
    let mut diagnostics = Diagnostics::new();
    call_sizes(
        program,
        (at, &unit.declarations[declaration].name),
        signature,
        (&generic_places(signature), given, packs),
        &mut diagnostics,
    );
    diagnostics.as_slice().first().cloned()
}

/// Where each generic parameter of `signature` is declared. An instance's
/// generic arguments are aligned with every generic of the signature, a pack
/// keeping a placeholder, so a value parameter declared after a pack, given by
/// name or by default (GEN-8), has its own place as it does at the call
/// ([`call_sizes`]).
fn generic_places(signature: &Signature) -> Vec<Location> {
    (signature.generics.iter())
        .map(|generic| generic.at)
        .collect()
}

/// The signature of the generic callable at `callee`, with the types
/// written in its body: a local's `list<i64, N - 3>`. The types of
/// its signature are held at each call by [`call_sizes`].
fn body_types(
    program: &Program,
    (module, declaration): (usize, usize),
) -> Option<(&Signature, impl Iterator<Item = &WrittenType>)> {
    let unit = program.modules.get(module)?;
    let Some(Detail::Callable(signature)) = unit.details.get(declaration) else {
        return None;
    };
    if signature.generics.is_empty() {
        return None;
    }
    let declared = unit.declarations.get(declaration)?;
    let owner = declared.typing_owner();
    let root = program.body_tree.owner(owner).root(Slot::Body)?;
    let written = program.annotations_in(owner, root);
    Some((signature, written))
}

/// GEN-7j, condition 2: holds a type written in a branch that a test of a
/// type has selected to TYPE-10 and TYPE-11, with what `given` gives the
/// generic parameters of `name`, the declaration it is written in.
pub(super) fn branch_size(
    program: &Program,
    written: &WrittenType,
    given: &[(Location, &Argument)],
    name: &str,
) -> Option<Diagnostic> {
    if let Some(report) = applied_faults(program, written).into_iter().next() {
        return Some(report);
    }
    let own: Vec<Location> = given.iter().map(|(at, _)| *at).collect();
    let mut seen = Vec::new();
    let fault = fault_in(
        program,
        &written.ty,
        (given, &own),
        (&[], 0),
        &mut seen,
        None,
    )?;
    let what = format!("this instance of `{name}`");
    Some(fault.report(written.at, &what, Some("this type")))
}

/// GEN-7l, ERR-9: the first fault in `written`, a type that a call of the
/// operator `name` at `at` gives as a generic argument, with what `given` gives
/// the generic parameters of the declaration that the call is written in.
pub(super) fn argument_size(
    program: &Program,
    written: &Type,
    given: &[(Location, &Argument)],
    (at, name): (Location, &str),
) -> Option<Diagnostic> {
    let own: Vec<Location> = given.iter().map(|(at, _)| *at).collect();
    let mut seen = Vec::new();
    let fault = fault_in(program, written, (given, &own), (&[], 0), &mut seen, None)?;
    let what = format!("this call of `{name}`");
    Some(fault.report(at, &what, Some("a generic argument")))
}

/// Generic callables with a type written in the body whose list or
/// window size names one of their generic parameters, directly or
/// through a struct application: each instance gives those sizes a value
/// to be held to (GEN-7, TYPE-10, TYPE-11). Fed to the instance walk.
pub(crate) fn instance_declarations(program: &Program) -> Vec<(usize, usize)> {
    let mut declarations = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for declaration in 0..unit.declarations.len() {
            let Some((signature, mut written)) = body_types(program, (module, declaration)) else {
                continue;
            };
            let own = generic_places(signature);
            if written.any(|written| sized_by(&written.ty, &own)) {
                declarations.push((module, declaration));
            }
        }
    }
    declarations
}

/// True when a list's size, a window's size, or a struct application
/// in `ty` names one of the generic parameters declared at `own`.
fn sized_by(ty: &Type, own: &[Location]) -> bool {
    match ty {
        Type::List {
            size: Some(size), ..
        } if size.value.names_one_of(own) => true,
        Type::RollingWindow {
            maximum, minimum, ..
        } if maximum.value.names_one_of(own)
            || minimum
                .as_ref()
                .is_some_and(|minimum| minimum.value.names_one_of(own)) =>
        {
            true
        }
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } if mentions(ty, own) => true,
        _ => parts(ty).into_iter().any(|part| sized_by(part, own)),
    }
}

/// Holds the types written in the body of the instance of `callee` that
/// `given` makes to TYPE-10 and TYPE-11. GEN-7: what the body does with
/// a generic argument "is checked there, as for the same body written
/// with the instance's types", and an instance in which it does not hold
/// "rejects at the call that makes the instance". The report is at the
/// type written; the instance walk moves it to the making call. One
/// fault rejects the instance (ERR-9), so only the first is reported.
pub(crate) fn instance_sizes(
    program: &Program,
    callee: (usize, usize),
    given: &[Argument],
    place: &dyn Fn(&Type) -> Option<Type>,
    diagnostics: &mut Diagnostics,
) {
    let Some((signature, written)) = body_types(program, callee) else {
        return;
    };
    let (own, packs) = (generic_places(signature), packs_of(&signature.generics));
    let project = SizeProjection {
        packs: &packs,
        place,
    };
    let map: Vec<(Location, &Argument)> = own.iter().copied().zip(given).collect();
    for written in written {
        let mut seen = Vec::new();
        if let Some(fault) = fault_in(
            program,
            &written.ty,
            (&map, &own),
            (&[], 0),
            &mut seen,
            Some(project),
        ) {
            let name = &program.modules[callee.0].declarations[callee.1].name;
            let what = format!("this instance of `{name}`");
            diagnostics.emit(fault.report(written.at, &what, Some("this type")));
            return;
        }
    }
}

/// Every struct application in `ty`, at any depth: `Fixed<-1>` in
/// `list<Fixed<-1>>`.
fn applications_in<'t>(ty: &'t Type, found: &mut Vec<&'t Type>) {
    if let Type::Named {
        kind: NamedKind::Struct,
        ..
    } = ty
    {
        found.push(ty);
    }
    for part in parts(ty) {
        applications_in(part, found);
    }
}

/// The types directly inside `ty`: a list's element, a struct's type
/// arguments, a tuple's elements.
pub(super) fn parts(ty: &Type) -> Vec<&Type> {
    match ty {
        // TYPE-10, TYPE-11, GEN-10c: a forwarded pack still supplies these type arguments.
        Type::PackMember {
            sequence: Some(types),
            ..
        } => types.iter().collect(),
        Type::Named { arguments, .. } => arguments
            .iter()
            .filter_map(|argument| match argument {
                Argument::Type(ty) => Some(ty),
                Argument::Constant(_) | Argument::NoResult => None,
            })
            .collect(),
        Type::Tuple(elements) => elements.iter().collect(),
        Type::List { element, .. } => vec![element],
        Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::Keyed(inner, _)
        | Type::StripNull(inner)
        | Type::Expansion { pattern: inner, .. }
        | Type::RollingWindow { value: inner, .. } => vec![inner],
        Type::Dict { key, value } => vec![key, value],
        Type::Result { value, error } => vec![value, error],
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown
        | Type::Hole => Vec::new(),
        Type::Function(function) => function.types().collect(),
    }
}

/// TYPE-10, TYPE-11: use the same check for an inferred application as
/// for one written in a type annotation.
pub(super) fn valid_struct_sizes(program: &Program, application: &Type) -> bool {
    struct_fault(program, application, &[], 0, &mut Vec::new()).is_none()
}

/// The first fault in the fields of the struct `application` names,
/// with the arguments it gives in place of the struct's parameters.
/// `path` is the field the application is the type of, through the
/// fields above it.
fn struct_fault(
    program: &Program,
    application: &Type,
    path: &[String],
    depth: usize,
    seen: &mut Vec<Type>,
) -> Option<Fault> {
    let Type::Named {
        module,
        declaration,
        arguments,
        widths,
        kind: NamedKind::Struct,
        ..
    } = application
    else {
        return None;
    };
    if depth >= DEPTH || seen.len() >= APPLICATIONS || seen.contains(application) {
        return None;
    }
    // Below the type written, a struct is followed only where its
    // arguments are known. One that still names a generic parameter
    // gives no size that is known, and putting its arguments in place
    // again would grow them at each depth: `Grow<N + N>` in the fields of
    // `Grow<const N: i64>` would double.
    if depth > 0 && (names_a_parameter(application) || too_large(application)) {
        return None;
    }
    seen.push(application.clone());
    let Some(Detail::Struct(read)) = program.modules.get(*module)?.details.get(*declaration) else {
        return None;
    };
    // GEN-10d, GEN-17c: a pack takes a sequence of the arguments, which
    // says which of its keys it has.
    let binding = MemberBinding::of(read, arguments, widths.as_deref())?;
    let at = (path, depth);
    read.members.iter().find_map(|member| {
        let name = member.name.as_str();
        // TYPE-4: a field has each type that a path of inheritance gives it.
        let fault = field_types(read, name)
            .filter(|ty| !holds_unknown(ty))
            .find_map(|ty| member_fault(program, &binding, (name, ty), at, seen));
        if fault.is_some() {
            return fault;
        }
        // GEN-10d: one that its struct leaves unknown is held in each parent
        // that has its type, as these arguments apply it.
        let Some(deferred) = program.deferred_fields(&binding, name) else {
            // GEN-13: reported where the first struct past the bound is named.
            let mut path = path.to_vec();
            path.push(name.to_string());
            return (!program.parent_exceeds_paths(read, name)).then(|| Fault {
                path,
                holder: None,
                code: codes::INSTANCE_LIMIT,
                rule: "GEN-13",
                problem: format!("exceeds the compiler's bound of {PATHS} applied parents"),
            });
        };
        deferred.iter().find_map(|deferred| {
            deferred.types.iter().find_map(|ty| {
                let field = (name, *ty);
                let fault = member_fault(program, &deferred.applied()?, field, at, seen)?;
                // One that the parent has as it is written is reported there.
                let written = deferred.declared().and_then(|written| {
                    member_fault(program, &written, field, at, &mut Vec::new())
                });
                written.is_none().then_some(fault)
            })
        })
    })
}

/// The first fault in the type `ty` of the field `name` of the struct that
/// `binding` applies, which is the type of the field `path` leads to, `depth`
/// structs down.
fn member_fault(
    program: &Program,
    binding: &MemberBinding<'_>,
    (name, ty): (&str, &Type),
    (path, depth): (&[String], usize),
    seen: &mut Vec<Type>,
) -> Option<Fault> {
    // A pack passed on past the struct's own leaves open what each takes: that
    // is held once an instance or a call gives its types. What the application
    // tells all the same is held here: a child has it as a plain size, which
    // names no parameter to hold it by.
    let map = if binding.split(program) {
        binding.told_singles(program)
    } else {
        binding.singles().to_vec()
    };
    let told = !binding.leaves_open(program, ty);
    let packs = if told {
        binding.pack_places()
    } else {
        Vec::new()
    };
    let own: Vec<Location> = (map.iter().map(|(at, _)| *at))
        .chain(packs.iter().copied())
        .collect();
    let place = |ty: &Type| Some(program.specialize_member(binding, ty));
    let project = told.then_some(SizeProjection {
        packs: &packs,
        place: &place,
    });
    let mut path = path.to_vec();
    path.push(name.to_string());
    fault_in(program, ty, (&map, &own), (&path, depth + 1), seen, project)
}

/// True when `ty` names a generic parameter, as a type or in a
/// constant: `Grow<N + N>`, `Box<T>`.
fn names_a_parameter(ty: &Type) -> bool {
    ty.any_part(
        &|part| matches!(part, Type::Parameter { .. }),
        &|constant| symbolic(&constant.value),
    )
}

/// The first fault in the sizes of `declared`, a type written in the
/// generic parameters declared at `own`, once `map` puts each one's
/// argument in its place. Only a size that names one of them is held:
/// one written as a constant has been held where it is written, and so
/// has a struct applied with arguments that name none of them.
fn fault_in(
    program: &Program,
    declared: &Type,
    (map, own): (&[(Location, &Argument)], &[Location]),
    (path, depth): (&[String], usize),
    seen: &mut Vec<Type>,
    project: Option<SizeProjection<'_>>,
) -> Option<Fault> {
    let projected = || {
        // GEN-10d: an application's own packs take the types of these.
        let applies = matches!(declared, Type::Named { .. });
        if let Some(SizeProjection { packs, place }) = project
            && (tests_a_pack_key(declared) || applies && mentions(declared, packs))
            && let Some(ty) = place(declared)
        {
            return program.resolve_instance_type(ty);
        }
        substitute_within(declared, map)
    };
    let fault = |holder: Type, (code, rule, problem): (&'static str, &'static str, String)| Fault {
        path: path.to_vec(),
        holder: Some(counted(holder)),
        code,
        rule,
        problem,
    };
    // ERR-9, GEN-7l, condition 2: a size is a required constant, and one
    // whose evaluation fails with these arguments has no value to hold.
    let fails = |size: &Constant| {
        let given = |at: Location| {
            map.iter()
                .find(|(own, _)| *own == at)
                .and_then(|(_, argument)| match argument {
                    Argument::Constant(constant) => Some(constant.value.clone()),
                    Argument::Type(_) | Argument::NoResult => None,
                })
        };
        // GEN-8c: after substitution a field or entry can still
        // refer to its module constant by name. Read that part before
        // judging the operation, leaving pending reads alone.
        let known = (program, &crate::constant::Constants::default());
        // OPS-12: a guard in it may compare by a candidate of the program.
        let select = program.comparisons.compare;
        let unvalued = crate::constant::unvalued_when_given(&size.value, &given, known, select);
        // EXPR-9: braces in it that repeat a member or a key fail too.
        matches!(
            unvalued,
            Some(crate::constant::Unvalued::Fails | crate::constant::Unvalued::Repeats(_))
        )
    };
    let failure =
        |what: &str, size: &Constant| format!("evaluating {what}, `{}`, fails", size.text);
    match declared {
        Type::List {
            size: Some(size), ..
        } if size.value.names_one_of(own) => {
            let holder = projected();
            if fails(size)
                || matches!(&holder, Type::List { size: Some(given), .. }
                    if crate::constant::fails_when_given(&given.value, &|_| None))
            {
                let problem = failure("a list's size", size);
                return Some(fault(holder, (codes::CONSTANT_FAILURE, "TYPE-10", problem)));
            }
            if let Type::List {
                size: Some(given), ..
            } = &holder
                && let Some(problem) = list_size_problem(&given.value)
            {
                return Some(fault(holder, (codes::LIST_SIZE, "TYPE-10", problem)));
            }
        }
        Type::RollingWindow {
            maximum, minimum, ..
        } => {
            let named = (
                maximum.value.names_one_of(own),
                minimum
                    .as_ref()
                    .is_some_and(|minimum| minimum.value.names_one_of(own)),
            );
            if named.0 || named.1 {
                let holder = projected();
                let projected_sizes = match &holder {
                    Type::RollingWindow {
                        maximum, minimum, ..
                    } => [Some(maximum), Some(minimum.as_ref().unwrap_or(maximum))],
                    _ => [None, None],
                };
                let evaluation_failure = [(Some(maximum), named.0), (minimum.as_ref(), named.1)]
                    .into_iter()
                    .zip(projected_sizes)
                    .find_map(|((size, named), projected)| {
                        size.filter(|size| {
                            named
                                && (fails(size)
                                    || projected.is_some_and(|size| {
                                        crate::constant::fails_when_given(&size.value, &|_| None)
                                    }))
                        })
                    })
                    .map(|size| failure("a window's size", size));
                if let Some(problem) = evaluation_failure {
                    return Some(fault(holder, (codes::CONSTANT_FAILURE, "TYPE-11", problem)));
                }
                if let Type::RollingWindow {
                    maximum, minimum, ..
                } = &holder
                    && let Some(problem) = window_problem((maximum, minimum.as_ref()), named)
                {
                    return Some(fault(holder, problem));
                }
            }
        }
        // A struct applied with arguments that name a parameter being
        // put in place: its fields have the sizes those arguments give.
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } if mentions(declared, own) => {
            if let Some(found) = parts(declared)
                .into_iter()
                .find_map(|part| fault_in(program, part, (map, own), (path, depth), seen, project))
            {
                return Some(found);
            }
            let application = projected();
            return struct_fault(program, &application, path, depth, seen);
        }
        _ => {}
    }
    parts(declared)
        .into_iter()
        .find_map(|part| fault_in(program, part, (map, own), (path, depth), seen, project))
}

/// `holder`, a list or a window, with each size that is a count written
/// as the count it comes to: `list<i64, -2>`, and not `list<i64, N - 3>`
/// as its declaration writes it.
fn counted(holder: Type) -> Type {
    let count = |size: Constant| match size.value {
        ConstantValue::Int(count) => Constant {
            text: count.to_string(),
            value: size.value,
        },
        _ => size,
    };
    match holder {
        Type::List { element, size } => Type::List {
            element,
            size: size.map(count),
        },
        Type::RollingWindow {
            value,
            maximum,
            minimum,
        } => Type::RollingWindow {
            value,
            maximum: count(maximum),
            minimum: minimum.map(count),
        },
        other => other,
    }
}

/// What TYPE-10 rejects of a list's size `size`, where it is known:
/// "fixed sizes are nonnegative integer constants".
fn list_size_problem(size: &ConstantValue) -> Option<String> {
    match size {
        ConstantValue::Int(count) if *count < 0 => {
            Some("a list's size is not negative".to_string())
        }
        other => {
            kind_words(other).map(|wrong| format!("a list's size is a count, and this is {wrong}"))
        }
    }
}

/// The kind of a size that is no count and no duration, in words: `a
/// string`. `None` for a count, a duration, `unbounded`, and what is not
/// known.
fn kind_words(value: &ConstantValue) -> Option<&'static str> {
    Some(match value {
        ConstantValue::Float(_) => "a float",
        ConstantValue::Bool(_) => "a bool",
        ConstantValue::Str(_) => "a string",
        ConstantValue::Null => "null",
        ConstantValue::Duration(_) => "a duration",
        ConstantValue::Tenor(_) => "a tenor",
        ConstantValue::Temporal(_) => "a date or time",
        ConstantValue::Member(_) => "a member of an enum",
        ConstantValue::List(_) => "a list",
        ConstantValue::Tuple(_) => "a tuple",
        ConstantValue::Set(_, _) | ConstantValue::StringSet(_) => "a set",
        ConstantValue::Dict(_, _) => "a dictionary",
        _ => return None,
    })
}

/// What TYPE-11 rejects of a window's sizes, `maximum` and `minimum`,
/// where they are known: the code and what is wrong. `named` says which
/// of them a generic parameter gives; only those are held, and the two
/// together where either is.
///
/// TYPE-11: "Its maximum and minimum have one constant kind: tick count
/// or duration ... Tick sizes are positive; duration maximum is positive
/// and minimum may be zero ... Minimum cannot exceed maximum."
fn window_problem(
    (maximum, minimum): (&Constant, Option<&Constant>),
    (maximum_named, minimum_named): (bool, bool),
) -> Option<(&'static str, &'static str, String)> {
    let kind = |problem: String| Some((codes::ROLLING_WINDOW_SIZE_KIND, "TYPE-11", problem));
    let bounds = |problem: &str| {
        Some((
            codes::ROLLING_WINDOW_SIZE_BOUNDS,
            "TYPE-11",
            problem.to_string(),
        ))
    };
    // A size of a kind other than a tick count or a duration. A
    // duration is a window's size, so it is not one of these here.
    let wrong = |value: &ConstantValue| match value {
        ConstantValue::Duration(_) => None,
        ConstantValue::Unbounded => Some("`unbounded`"),
        other => kind_words(other),
    };
    for (size, named) in [(Some(maximum), maximum_named), (minimum, minimum_named)] {
        if let Some(size) = size.filter(|_| named)
            && let Some(wrong) = wrong(&size.value)
        {
            return kind(format!(
                "a window's size is a tick count or a duration, and this is {wrong}"
            ));
        }
    }
    if let Some(minimum) = minimum
        && let Some(problem) = mixed_kinds(
            WindowSizeKind::of(&maximum.value),
            WindowSizeKind::of(&minimum.value),
        )
    {
        return kind(problem);
    }
    if maximum_named {
        match maximum.value {
            ConstantValue::Int(ticks) if ticks <= 0 => {
                return bounds("a window holds at least one tick");
            }
            ConstantValue::Duration(length) if length <= 0 => {
                return bounds("a window's duration is more than zero");
            }
            _ => {}
        }
    }
    let minimum = minimum?;
    if minimum_named {
        match minimum.value {
            ConstantValue::Int(ticks) if ticks <= 0 => {
                return bounds("a window's minimum is at least one tick");
            }
            ConstantValue::Duration(length) if length < 0 => {
                return bounds("a window's minimum duration is not negative");
            }
            _ => {}
        }
    }
    match (&maximum.value, &minimum.value) {
        (ConstantValue::Int(maximum), ConstantValue::Int(minimum))
        | (ConstantValue::Duration(maximum), ConstantValue::Duration(minimum))
            if minimum > maximum =>
        {
            bounds("a window's minimum cannot exceed its maximum")
        }
        _ => None,
    }
}

/// The report of a list's size at `at` that is a connection (TYPE-10).
fn live_list_size(at: Location) -> Diagnostic {
    error(
        Category::Type,
        codes::LIST_SIZE,
        at,
        "a list's size is a compile-time count, and this is a connection".to_string(),
        "TYPE-10",
    )
}

/// The report of a list's size at `at` whose type `ty` is no count's (TYPE-10).
fn list_kind_fault(at: Location, ty: &Type) -> Option<Diagnostic> {
    let wrong = resolved_size_mismatch(ty, &[Scalar::I64])?;
    Some(error(
        Category::Type,
        codes::LIST_SIZE,
        at,
        format!("a list's size is a count, and this is {wrong}"),
        "TYPE-10",
    ))
}

/// The kind of a window's size at `at` of type `ty`, or the report of one that
/// is neither a tick count nor a duration (TYPE-11).
fn window_kind(at: Location, ty: &Type) -> Result<WindowSizeKind, Box<Diagnostic>> {
    if let Some(wrong) = resolved_size_mismatch(ty, &[Scalar::I64, Scalar::Duration]) {
        return Err(Box::new(error(
            Category::Type,
            codes::ROLLING_WINDOW_SIZE_KIND,
            at,
            format!("a window's size is a tick count or a duration, and this is {wrong}"),
            "TYPE-11",
        )));
    }
    Ok(match ty {
        Type::Scalar(Scalar::I64) => WindowSizeKind::Ticks,
        Type::Scalar(Scalar::Duration) => WindowSizeKind::Time,
        _ => WindowSizeKind::Unknown,
    })
}

/// What is wrong with a window whose maximum and minimum are of these kinds
/// (TYPE-11). `None` where they agree, and where one is not known.
fn mixed_kinds(maximum: WindowSizeKind, minimum: WindowSizeKind) -> Option<String> {
    matches!(
        (maximum, minimum),
        (WindowSizeKind::Ticks, WindowSizeKind::Time)
            | (WindowSizeKind::Time, WindowSizeKind::Ticks)
    )
    .then(|| {
        format!(
            "a window's sizes are of one kind: the maximum is {} and the minimum is {}",
            maximum.describe(),
            minimum.describe()
        )
    })
}

/// What a size that reads a range's name is in one pass (CTRL-16).
pub(super) enum PassSize {
    /// To be read as a constant, which can still find that it is none.
    Constant,
    /// A window's size that stays a live connection (TYPE-11).
    Live,
    /// No size of a list or a window, for this reason.
    Refused(Box<Diagnostic>),
}

/// The type resolved for a `list` or `rolling_window` size expression.
enum ResolvedSize {
    /// Already typed by `crate::constant` and checked in `read`.
    Constant(Type),
    /// Newly resolved by `Typer::expression` in `values`.
    Evaluated(Type),
    /// A live connection read in a graph: a runtime value whose type gives
    /// its size kind (TYPE-11), though the size is no constant.
    Connection(Type),
}

impl ResolvedSize {
    fn ty(&self) -> &Type {
        match self {
            Self::Constant(ty) | Self::Evaluated(ty) | Self::Connection(ty) => ty,
        }
    }
}

/// The two kinds a window's size may be (TYPE-11), or unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WindowSizeKind {
    Ticks,
    Time,
    Unknown,
}

impl WindowSizeKind {
    /// The kind of a size of this value.
    fn of(value: &ConstantValue) -> Self {
        match value {
            ConstantValue::Int(_) => Self::Ticks,
            ConstantValue::Duration(_) => Self::Time,
            _ => Self::Unknown,
        }
    }

    fn describe(self) -> &'static str {
        match self {
            Self::Ticks => "a tick count",
            Self::Time => "a duration",
            Self::Unknown => "not known",
        }
    }
}

/// Describes a resolved size type that is not one of `kinds`; `None` when
/// it matches or is still unresolved.
fn resolved_size_mismatch(ty: &Type, kinds: &[Scalar]) -> Option<String> {
    match ty {
        Type::Scalar(scalar) if kinds.contains(scalar) => None,
        Type::Unknown | Type::Hole | Type::Parameter { .. } | Type::PackMember { .. } => None,
        other => Some(crate::constant::kind_of(&ConstantValue::Unevaluated, other)),
    }
}
