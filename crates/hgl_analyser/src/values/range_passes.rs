//! The passes of a graph's loop over a range whose bounds are compile-time
//! constants: which passes there are, whether the body needs them one by one,
//! and what the name is in each (CTRL-16, EXPR-16). Part of the typing pass
//! ([`super`]).
//!
//! ```text
//! for i in 0..<2 { ... i ... } --[range_passes]--> [i = 0, i = 1], or each instance's
//! ```
//!
//! In a pass the name is a constant. A body that reads it only as an ordinary
//! value is the same in every pass, and stays one loop, which the target
//! unrolls. A body that uses it where a constant decides something, a tuple's
//! index, a generic argument, a type's size, a `switch` label or the condition
//! of an `if`, is read once for each pass by [`super::control`]. Where a bound names a
//! generic value parameter, the passes are each instance's (GEN-7j).

use hgl_diagnostics::{Category, Location};

use super::constants::{INTEGER, RangePasses, integer, is_range};
use super::forms::{atomic_payload, indexed_payload, iterates};
use super::operands::{SourceOperands, SourceUse, ungrouped};
use super::read_flow::RangeDomain;
use super::read_results::Reports;
use super::{BOOL, Typer};
use crate::body::{
    Use,
    terms::{
        CollectionMode, CoreName, Head, Match, Operand, Predicate, Primitive, ReadMode, Role, Term,
        TypeConstructor,
    },
    walk,
};
use crate::hir::{Expr, LocalId, PackKey, ValueCategory};
use crate::program::{Binding, LocalKind};
use crate::program_tables::Entry;
use crate::types::{Argument, Constant, ConstantValue, Detail, GenericKind, Type};
use crate::{codes, error, local_error};

/// How many passes are looked at for one index of a loop that is read once.
/// Each only works the index out, and reads nothing else.
const INDEX_PASSES: usize = 1 << 20;

/// Where the loops stood before a pass, for [`Typer::leave_range_pass`].
struct RangePass(super::read_flow::LoopMark);

/// What an index comes to over the passes that reach it.
enum RangeIndex {
    /// It is within the list in each pass, or is not known.
    Within,
    /// In a pass it is this, outside the list.
    Outside(i64),
    /// Each instance knows.
    InInstance,
    /// There are more passes than are looked at ([`INDEX_PASSES`]).
    TooMany,
}

impl Typer<'_> {
    /// Those of `passes` in which `body` is to be read, of a loop over a
    /// constant range that binds the name declared at `name` (CTRL-16). `None`
    /// where one reading stands for all of them.
    ///
    /// Loops within one another are read in no more passes in all than one
    /// call makes instances ([`crate::INSTANCES`]), so that the compiler's
    /// work is bounded.
    pub(super) fn range_passes(
        &mut self,
        mut passes: RangePasses,
        name: Location,
        body: &SourceUse,
    ) -> Option<RangePasses> {
        if let RangePasses::Known(values) = &passes
            && self.past_pass_limit(values)
        {
            passes = RangePasses::TooMany;
        }
        // CTRL-16, EXPR-7: past the limit, check a mixed guard when
        // reading the actual field pass, so other indexes stay checked.
        let speculate = !matches!(passes, RangePasses::TooMany);
        self.needs_passes(body, name, speculate).then_some(passes)
    }

    /// Whether reading each pass would exceed the nested loop budget.
    fn past_pass_limit(&self, values: &std::ops::Range<i64>) -> bool {
        let count = i128::from(values.end) - i128::from(values.start);
        let around: i128 = (self.flow.range_counts().iter())
            .map(|&count| count as i128)
            .product();
        count * around > crate::INSTANCES as i128
    }

    /// Reads one of `count` passes, in which `name` is `value`.
    pub(super) fn in_range_pass<R>(
        &mut self,
        name: (&str, Location),
        value: i64,
        count: usize,
        read: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let queries = self.type_query_locations.len();
        let observed = self.results.reports().map_or(0, Reports::len);
        let outer = self.enter_range_pass(name, value, count);
        let result = read(self);
        self.leave_range_pass(outer);
        // TYPE-18: a query can have another type in the next pass.
        self.restore_type_queries(queries);
        // CORE-11: each pass has calls of its own, at the same sites.
        if let Some(reports) = (self.results.reports()).filter(|reports| reports.every_call()) {
            reports.list_cases(observed);
        }
        result
    }

    /// Reads the passes that `read` does. A fault that several have is
    /// reported once (ERR-9).
    pub(super) fn telling_once<R>(&mut self, read: impl FnOnce(&mut Self) -> R) -> R {
        let reported = self.results.diagnostics.len();
        let result = read(self);
        self.results
            .retract_diagnostics(reported, |report, earlier| {
                earlier[reported..].contains(report)
            });
        result
    }

    /// Reports the loop over the range at `at`, which has more passes than
    /// this compiler does one by one for `what`.
    pub(super) fn report_pass_limit(&mut self, at: Location, what: &str, limit: usize) {
        self.results.diagnostics.emit(
            local_error(
                Category::Type,
                codes::local::RANGE_PASSES,
                at,
                format!("this compiler {what} in at most {limit} passes, and there are more"),
                "CTRL-16",
            )
            .with_note("in a shorter range the name is a constant in each pass"),
        );
    }

    /// Enters the pass in which the name written as `text` at `at` is `value`,
    /// one of `count` passes.
    fn enter_range_pass(
        &mut self,
        (text, at): (&str, Location),
        value: i64,
        count: usize,
    ) -> RangePass {
        let local = self.declare(text, at, LocalKind::Iteration, INTEGER.clone(), true);
        self.flow.settle_category(local, ValueCategory::Value);
        let outer = self.flow.loop_mark();
        self.flow.bind_range(&[local]);
        self.flow.enter_range_pass(at, integer(value), count);
        RangePass(outer)
    }

    /// Leaves the pass [`Typer::enter_range_pass`] entered.
    fn leave_range_pass(&mut self, RangePass(outer): RangePass) {
        self.flow.leave_range_pass();
        self.flow.leave_loop(outer);
    }

    /// CTRL-16, GEN-7j, condition 2: whether `condition`, in a pass of a
    /// range, is a constant expression that only an instance works out. It is
    /// then left to each instance, with the branch it selects.
    pub(super) fn leaves_range_condition(&self, condition: &SourceUse) -> bool {
        if self.flow.range_counts().is_empty() && self.flow.pending_ranges().is_empty()
            || Self::holds_pack_membership(condition)
        {
            return false;
        }
        let left = self
            .source_constant(condition, Some(&BOOL))
            .is_ok_and(|value| self.left_to_instances(&value));
        if left && self.env.inputs.arguments.is_none() {
            self.defer_use(condition, Entry::Pass, condition.at());
        }
        left
    }

    /// What tells an anonymous function written in a pass from the one that
    /// the same source is in another pass (FN-14): the key of each pack pass
    /// around it, and the value of each range's.
    pub(super) fn anonymous_pass_keys(&self) -> Vec<PackKey> {
        let packs = self.flow.pack_passes().iter().map(|(_, key)| key.clone());
        let ranges = (self.flow.field_passes().iter()).filter_map(|(_, given)| match given {
            Argument::Constant(Constant {
                value: ConstantValue::Int(value),
                ..
            }) => Some(PackKey::Name(value.to_string())),
            _ => None,
        });
        packs.chain(ranges).collect()
    }

    // ---- Whether a body needs its passes ----

    /// Whether `body` uses the name declared at `name` where a constant
    /// decides what is composed, or how it is typed (CTRL-16).
    fn needs_passes(&mut self, body: &SourceUse, name: Location, speculate: bool) -> bool {
        // GEN-14: `f<i>(x)` is also two comparisons until it is decided, and
        // both readings stand at one place. Each term is looked at.
        let parts: Vec<SourceUse> = walk::reached(body.body(), [body.used])
            .into_iter()
            .map(|reached| {
                body.to(Use {
                    term: reached.term,
                    at: body.body().term_site(reached.term),
                })
            })
            .collect();
        // The names that are constants in a pass of this loop: those of the
        // ranges around it, its own, and those of the ranges in its body.
        let mut names: Vec<Location> = (self.flow.unrolled_range_bindings().iter())
            .map(|&local| self.flow.locals()[local].at)
            .collect();
        names.push(name);
        // CTRL-16, EXPR-17: the first binder of a nested loop may
        // name a field. Only the actual pass knows whether it does.
        let mut fields = Vec::new();
        if speculate {
            fields.extend(self.flow.field_passes().iter().map(|(at, _)| *at));
        }
        for part in &parts {
            let Term::Iterate { binders, .. } = part.term() else {
                continue;
            };
            let ([first] | [first, _]) = binders.as_slice() else {
                continue;
            };
            let Some(binder) = &first.name else {
                continue;
            };
            let at = Location::new(self.env.file, binder.span);
            let Some(domain) = part.iteration_domain() else {
                continue;
            };
            if is_range(&domain) {
                names.push(at);
            } else if speculate
                && self.known_type(&domain).is_none_or(|ty| {
                    let ty = atomic_payload(indexed_payload(&ty));
                    !iterates(ty) && !matches!(ty, Type::Tuple(_))
                })
            {
                fields.push(at);
            }
        }
        parts
            .iter()
            .any(|part| self.needs_constant(part, name, &names, &fields, speculate))
    }

    /// CTRL-16: every local must be constant in a pass. Planning
    /// allows possible field names, while a diagnostic uses actual passes.
    fn pass_constant(&self, node: &SourceUse, iteration: impl Fn(Location) -> bool) -> bool {
        walk::references(node.body(), node.used).all(|used| {
            let Some(Binding::Local { at, kind }) = self.env.program.binding_of(node.owner, used)
            else {
                return true;
            };
            match kind {
                LocalKind::GenericParameter | LocalKind::PackKey | LocalKind::PackIterationKey => {
                    true
                }
                LocalKind::Iteration => iteration(*at),
                _ => false,
            }
        })
    }

    /// Whether `part` itself asks for the name at `name` as a constant.
    /// Possible field names matter only for a guard that uses this range.
    fn needs_constant(
        &mut self,
        part: &SourceUse,
        name: Location,
        names: &[Location],
        fields: &[Location],
        speculate: bool,
    ) -> bool {
        let program = self.env.program;
        let uses = |node: &SourceUse| {
            walk::references(node.body(), node.used).any(|used| {
                matches!(program.binding_of(node.owner, used), Some(Binding::Local { at, .. }) if *at == name)
            })
        };
        let constant = |node: &SourceUse, possible_fields: &[Location]| {
            self.pass_constant(node, |at| {
                names.contains(&at) || possible_fields.contains(&at)
            })
        };
        if let Some(guard) = part.guard() {
            let reads_range = uses(&guard);
            if constant(&guard, if reads_range { fields } else { &[] })
                && (reads_range || self.is_constant_guard(&guard))
            {
                return true;
            }
        }
        match part.term() {
            Term::Select { arms, .. } => arms.iter().any(|arm| match arm.test {
                Match::Label(label) => part.child(label).is_some_and(|label| uses(&label)),
                _ => false,
            }),
            Term::Bind { binder } => {
                (binder.annotation).is_some_and(|annotation| uses(&part.to(annotation)))
            }
            // The passes of a loop within this one, and how many entries a
            // list it makes has, are this pass's where a bound names it.
            Term::Iterate {
                binders, collect, ..
            } => {
                let Some(domain) = part.iteration_domain() else {
                    return false;
                };
                if !is_range(&domain) || !uses(&domain) || !constant(&domain, &[]) {
                    return false;
                }
                if *collect == CollectionMode::List {
                    return true;
                }
                match (binders.as_slice(), part.iteration_body()) {
                    ([binder], Some(body)) => binder.name.as_ref().is_some_and(|inner| {
                        self.needs_passes(
                            &body,
                            Location::new(self.env.file, inner.span),
                            speculate,
                        )
                    }),
                    _ => false,
                }
            }
            Term::Apply { head, inputs } => {
                // TYPE-10, TYPE-11: the sizes of a type, wherever it is written.
                let sized = matches!(
                    head,
                    Head::Primitive(Primitive::Type(
                        TypeConstructor::List | TypeConstructor::RollingWindow
                    ))
                );
                if inputs.iter().any(|input| {
                    let generic = match &input.role {
                        Role::Generic => true,
                        Role::Labelled(label) | Role::Configuration(label) => {
                            self.labels_generic(part, &label.text)
                        }
                        _ => false,
                    };
                    let size = sized && input.mode != ReadMode::Type;
                    (generic || size) && uses(&part.to(input.value))
                }) {
                    return true;
                }
                let slice = matches!(head, Head::Identity(CoreName::Slice));
                if !slice && !matches!(head, Head::Identity(CoreName::GetItem)) {
                    return false;
                }
                let base = part.operand(Operand::Base);
                let places: Vec<SourceUse> = part
                    .parts()
                    .filter(|input| {
                        base.as_ref()
                            .is_none_or(|base| base.used.term != input.used.term)
                    })
                    .collect();
                places.iter().any(uses)
                    && places.iter().all(|place| constant(place, &[]))
                    && base.is_none_or(|base| self.place_decides_type(&base, slice))
            }
            _ => false,
        }
    }

    /// GEN-8c: whether `label`, of an argument that `call` gives by name, names
    /// a generic value parameter of what it calls, and no parameter.
    fn labels_generic(&self, call: &SourceUse, label: &str) -> bool {
        let program = self.env.program;
        let Some(Binding::Declarations {
            module,
            declarations,
        }) = (call.callee()).and_then(|callee| program.binding_of(callee.owner, callee.used))
        else {
            return false;
        };
        declarations.iter().any(|&declaration| {
            let Detail::Callable(signature) = &program.modules[*module].details[declaration] else {
                return false;
            };
            (signature.generics.iter()).any(|generic| {
                matches!(generic.kind, GenericKind::Value(_)) && generic.name == label
            }) && !(signature.parameters.iter()).any(|parameter| parameter.name == label)
        })
    }

    /// Whether `guard`, which names no local value, is of generic value
    /// parameters, constants of a module (UNIT-13) and literals: it calls
    /// nothing. No range's pass is needed for a test of a type or of a pack's key, which
    /// selects its branch in any body, nor for a guard on the key that a pack's
    /// own pass binds, `if arg == key` (FN-19).
    fn is_constant_guard(&self, guard: &SourceUse) -> bool {
        let program = self.env.program;
        let selects_anywhere =
            |predicate: Predicate| matches!(predicate, Predicate::Is | Predicate::Membership);
        if (guard.operations())
            .any(|part| part.callee().is_some() || part.predicate().is_some_and(selects_anywhere))
        {
            return false;
        }
        !walk::references(guard.body(), guard.used).any(|used| {
            matches!(
                program.binding_of(guard.owner, used),
                Some(Binding::Local {
                    kind: LocalKind::PackKey | LocalKind::PackIterationKey,
                    ..
                })
            )
        })
    }

    /// Whether the place read in `base` decides what the read is: an element
    /// of a tuple or of a pack, or, of a `slice`, how many elements of a list
    /// of a fixed size. True where the type of `base` is not known yet.
    fn place_decides_type(&mut self, base: &SourceUse, slice: bool) -> bool {
        let named = ungrouped(base.clone());
        if named.is_name()
            && let Some(local) = self.source_local(&named)
            && self.names_pack(local)
        {
            return true;
        }
        self.known_type(base)
            .is_none_or(|ty| match atomic_payload(indexed_payload(&ty)) {
                Type::Tuple(_) => true,
                Type::List { size, .. } => slice && size.is_some(),
                _ => false,
            })
    }

    /// The type of `node` before the body around it is read: `None` where it
    /// names what that body declares.
    fn known_type(&mut self, node: &SourceUse) -> Option<Type> {
        let node = ungrouped(node.clone());
        if node.is_name()
            && let Some(local) = self.source_local(&node)
        {
            return Some(self.flow.locals()[local].ty.clone());
        }
        if matches!(
            node.term(),
            Term::Apply {
                head: Head::Identity(CoreName::GetItem),
                ..
            }
        ) && let Some(base) = node.operand(Operand::Base)
            && let Some(of) = self.known_type(&base)
        {
            match atomic_payload(indexed_payload(&of)) {
                Type::List { element, .. } => return Some((**element).clone()),
                Type::Dict { value, .. } => return Some((**value).clone()),
                _ => {}
            }
        }
        let program = self.env.program;
        let declared = walk::references(node.body(), node.used).all(|used| {
            match program.binding_of(node.owner, used) {
                Some(Binding::Local { at, kind }) => {
                    *kind == LocalKind::GenericParameter || self.flow.declared().contains_key(at)
                }
                _ => true,
            }
        });
        declared.then(|| {
            let mark = self.mark();
            let read = self.read_source(&node, None);
            self.take_back(mark, false);
            read.ty
        })
    }

    // ---- An index in a loop that is read once ----

    /// EXPR-7, CTRL-16: `index`, written as `node`, is an index of a list of
    /// `length` elements that a range's name decides. It is a constant index in
    /// each pass, and one outside the list rejects. Where a generic value
    /// parameter decides a pass, each instance judges it (GEN-7i).
    pub(super) fn check_range_index(&mut self, index: &Expr, node: &SourceUse, length: i64) {
        let ranges = self.flow.range_domains().to_vec();
        let named = self.locals_named(node);
        let bound = |local: &LocalId| ranges.iter().any(|(range, _)| range == local);
        let in_pass = |local: &LocalId| {
            let at = self.flow.locals()[*local].at;
            self.flow.field_passes().iter().any(|(pass, _)| *pass == at)
        };
        if !named.iter().any(bound)
            || !named.iter().all(|local| bound(local) || in_pass(local))
            || !self.answered_by_core(index)
        {
            return;
        }
        let mut allowance = INDEX_PASSES;
        match self.range_index(&ranges, node, length, &mut allowance) {
            RangeIndex::Within => {}
            RangeIndex::Outside(position) => self.report_list_index(node.at(), position, length),
            RangeIndex::TooMany => {
                self.report_pass_limit(node.at(), "checks a list's index", INDEX_PASSES);
            }
            RangeIndex::InInstance => {
                if self.env.inputs.arguments.is_none() {
                    self.defer_use(node, Entry::ConstantIndex, node.at());
                }
            }
        }
    }

    /// The locals that `node` names.
    fn locals_named(&self, node: &SourceUse) -> Vec<LocalId> {
        walk::references(node.body(), node.used)
            .filter_map(|used| self.source_local(&node.to(used)))
            .collect()
    }

    /// CTRL-16, EXPR-17: the locals of a guard that reads an actual
    /// field name. An ordinary collection element supplies no such name.
    fn field_guard_names(&self, guard: &SourceUse) -> Vec<LocalId> {
        let passes = self.flow.field_passes();
        if passes.is_empty()
            || !self.pass_constant(guard, |at| {
                passes.iter().any(|(pass, _)| *pass == at)
                    || self
                        .flow
                        .unrolled_range_bindings()
                        .iter()
                        .any(|&local| self.flow.locals()[local].at == at)
            })
        {
            return Vec::new();
        }
        // Range passes share this stack with fields, but carry integers.
        let field = |local: &LocalId| {
            let at = self.flow.locals()[*local].at;
            passes.iter().any(|(name, value)| {
                *name == at
                    && matches!(
                        value,
                        Argument::Constant(Constant {
                            value: ConstantValue::Str(_),
                            ..
                        })
                    )
            })
        };
        let names = self.locals_named(guard);
        if names.iter().any(field) {
            names
        } else {
            Vec::new()
        }
    }

    /// CTRL-16: a range whose pass limit left this field guard to
    /// ordinary checking. Only a rejection in this conditional needs
    /// the explanation, even when the enclosing loop has other errors.
    pub(super) fn limited_field_range(&self, guard: &SourceUse) -> Option<Location> {
        let names = self.field_guard_names(guard);
        for (local, range) in self.flow.range_domains() {
            let values = range
                .passes
                .clone()
                .or_else(|| match self.range_bounds(&range.domain) {
                    Some(RangePasses::Known(values)) => Some(values),
                    _ => None,
                });
            if names.contains(local)
                && let Some(values) = values
                && self.past_pass_limit(&values)
            {
                return Some(range.domain.at());
            }
        }
        None
    }

    /// CTRL-16, EXPR-7: a guard protects only an index that depends
    /// on the guarded name, directly or through inner range bounds.
    fn field_guarded_index(
        &self,
        node: &SourceUse,
        range: LocalId,
        inner: &[(LocalId, RangeDomain)],
    ) -> bool {
        if self.flow.field_passes().is_empty() {
            return false;
        }
        // Walk from the subscript outwards. A bound can only name
        // earlier binders, so a single reverse pass finds the whole chain.
        let mut dependencies = self.locals_named(node);
        for (local, range) in inner.iter().rev() {
            if dependencies.contains(local) {
                dependencies.extend(self.locals_named(&range.domain));
            }
        }
        dependencies.contains(&range)
            && std::iter::successors(node.parent_edge(), |(part, _)| part.parent_edge())
                .filter(|(_, edge)| matches!(edge, walk::Edge::ArmBody(_)))
                .filter_map(|(part, _)| part.guard())
                .any(|guard| self.field_guard_names(&guard).contains(&range))
    }

    /// The first pass of `ranges`, the outermost first, that is composed and
    /// in which `node` is outside a list of `length` elements. A range whose
    /// count is not known, `None`, may compose nothing. `allowance` bounds the
    /// passes looked at.
    fn range_index(
        &mut self,
        ranges: &[(LocalId, RangeDomain)],
        node: &SourceUse,
        length: i64,
        allowance: &mut usize,
    ) -> RangeIndex {
        let Some(((local, range), inner)) = ranges.split_first() else {
            return match self.source_constant(node, Some(INTEGER)) {
                Ok(ConstantValue::Int(position)) if !(-length..length).contains(&position) => {
                    RangeIndex::Outside(position)
                }
                Ok(value) if self.left_to_instances(&value) => RangeIndex::InInstance,
                _ => RangeIndex::Within,
            };
        };
        let mut values = match range
            .passes
            .clone()
            .map(RangePasses::Known)
            .or_else(|| self.range_bounds(&range.domain))
        {
            Some(RangePasses::Known(values)) => values,
            Some(RangePasses::InInstance) => return RangeIndex::InInstance,
            Some(RangePasses::TooMany) | None => return RangeIndex::Within,
        };
        // Every pass of a range that decides neither the index nor the passes
        // within it is as the first: that there is one is all it says.
        let decides = self.locals_named(node).contains(local)
            || inner
                .iter()
                .any(|(_, range)| self.locals_named(&range.domain).contains(local));
        // CTRL-16: the guard also limits an index through the bounds
        // of an inner range, as in j over 0..<i under a guard on i.
        if decides && self.past_pass_limit(&values) && self.field_guarded_index(node, *local, inner)
        {
            return RangeIndex::Within;
        }
        if !decides && !values.is_empty() {
            values.end = values.start + 1;
        }
        let at = self.flow.locals()[*local].at;
        for value in values {
            let Some(left) = allowance.checked_sub(1) else {
                return RangeIndex::TooMany;
            };
            *allowance = left;
            self.flow.enter_field_pass(at, integer(value));
            let found = self.range_index(inner, node, length, allowance);
            self.flow.leave_field_pass();
            if !matches!(found, RangeIndex::Within) {
                return found;
            }
        }
        RangeIndex::Within
    }

    /// EXPR-7, GEN-33: a constant index outside a list of a fixed size.
    pub(super) fn report_list_index(&mut self, at: Location, position: i64, length: i64) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::LIST_INDEX,
            at,
            format!("the index {position} is outside a list of length {length}"),
            "EXPR-7",
        ));
    }
}
