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
//! index, a generic argument, a `switch` label or the condition of an `if`,
//! is read once for each pass by [`super::control`]. Where a bound names a
//! generic value parameter, the passes are each instance's (GEN-7j).

use std::ops::Range;

use hgl_diagnostics::{Category, Location};

use super::constants::INTEGER;
use super::forms::{atomic_payload, indexed_payload};
use super::operands::{SourceOperands, SourceUse, ungrouped};
use super::{BOOL, Typer};
use crate::body::{
    terms::{CollectionMode, CoreName, Head, Match, Operand, Predicate, Primitive, Role, Term},
    walk,
};
use crate::hir::{Expr, ExprKind, Form, LocalId, PackKey, ValueCategory};
use crate::program::{Binding, DeclarationKind, LocalKind};
use crate::program_tables::Entry;
use crate::types::{Argument, Constant, ConstantValue, Type};
use crate::{codes, error};

/// The passes of a loop whose body needs them one by one.
pub(super) enum RangePasses {
    /// The value of the name in each.
    Known(Range<i64>),
    /// A bound names a generic value parameter, or the name of a loop whose
    /// passes are the instance's (GEN-7 I6).
    InInstance,
}

/// Where the loops stood before a pass, for [`Typer::leave_range_pass`].
pub(super) struct RangePass(super::read_flow::LoopMark);

/// What an index comes to over the passes that reach it.
enum RangeIndex {
    /// It is within the list in each pass, or is not known.
    Within,
    /// In a pass it is this, outside the list.
    Outside(i64),
    /// Each instance knows.
    InInstance,
}

/// True where `node` is a range, `a..<b`.
fn is_range(node: &SourceUse) -> bool {
    matches!(
        ungrouped(node.clone()).term(),
        Term::Apply {
            head: Head::Primitive(Primitive::Range),
            ..
        }
    )
}

impl Typer<'_> {
    /// The passes of a loop over the range `domain`, both of whose bounds are
    /// compile-time constants (EXPR-16, GEN-8c). `None` where this compiler
    /// does not work a bound out.
    fn range_bounds(&self, domain: &SourceUse) -> Option<RangePasses> {
        let domain = ungrouped(domain.clone());
        let bound = |slot| {
            self.given_constant(&domain.operand(slot)?, Some(INTEGER))
                .ok()
        };
        let (lower, upper) = (bound(Operand::Lower)?, bound(Operand::Upper)?);
        match (&lower, &upper) {
            (ConstantValue::Int(lower), ConstantValue::Int(upper)) => {
                Some(RangePasses::Known(*lower..(*upper).max(*lower)))
            }
            _ if self.left_to_instances(&lower) || self.left_to_instances(&upper) => {
                Some(RangePasses::InInstance)
            }
            _ => None,
        }
    }

    /// The passes in which `body` is to be read, of a loop that binds the name
    /// declared at `name` over the constant range `domain` (CTRL-16). `None`
    /// where one reading stands for all of them.
    ///
    /// Loops within one another have no more passes in all than one call
    /// makes instances ([`crate::INSTANCES`]). Past that the name is read as
    /// an ordinary value, so that the compiler's work is bounded.
    pub(super) fn range_passes(
        &mut self,
        domain: &SourceUse,
        name: Location,
        body: &SourceUse,
    ) -> Option<RangePasses> {
        let passes = self.range_bounds(domain)?;
        if let RangePasses::Known(values) = &passes {
            let count = i128::from(values.end) - i128::from(values.start);
            let around: i128 = (self.flow.range_counts().iter())
                .map(|&count| count as i128)
                .product();
            if count * around > crate::INSTANCES as i128 {
                return None;
            }
        }
        self.needs_passes(body, name).then_some(passes)
    }

    /// Enters the pass in which the name written as `text` at `at` is `value`,
    /// one of `count` passes.
    pub(super) fn enter_range_pass(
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
    pub(super) fn leave_range_pass(&mut self, RangePass(outer): RangePass) {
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

    /// Whether the operators of `condition`, as it was read, are those that
    /// the constant reader works out. One that a program adds is the
    /// program's own code (GEN-4a), and what it gives is not known here.
    pub(super) fn answered_by_core(&self, condition: &Expr) -> bool {
        let program = self.env.program;
        let mut core = true;
        condition.walk(&mut |part| {
            if matches!(
                part.kind,
                ExprKind::Call {
                    form: Form::Binary(_) | Form::Unary(_),
                    ..
                }
            ) {
                core &= crate::known_constants::builtin_operation(program, part);
            }
        });
        core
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
    fn needs_passes(&mut self, body: &SourceUse, name: Location) -> bool {
        let parts: Vec<SourceUse> = body.operations().collect();
        // The names that are constants in a pass of this loop: those of the
        // ranges around it, its own, and those of the ranges in its body.
        let mut names: Vec<Location> = (self.flow.unrolled_range_bindings().iter())
            .map(|&local| self.flow.locals()[local].at)
            .collect();
        names.push(name);
        for part in &parts {
            names.extend(self.range_name(part));
        }
        parts
            .iter()
            .any(|part| self.needs_constant(part, name, &names))
    }

    /// The name that `part` binds, where it is a loop over a range.
    fn range_name(&self, part: &SourceUse) -> Option<Location> {
        let Term::Iterate { binders, .. } = part.term() else {
            return None;
        };
        let [binder] = binders.as_slice() else {
            return None;
        };
        let name = binder.name.as_ref()?;
        is_range(&part.iteration_domain()?).then(|| Location::new(self.env.file, name.span))
    }

    /// Whether `part` itself asks for the name at `name` as a constant.
    /// `names` are all that are constants in a pass.
    fn needs_constant(&mut self, part: &SourceUse, name: Location, names: &[Location]) -> bool {
        let program = self.env.program;
        let bindings = |node: &SourceUse| -> Vec<(Location, LocalKind)> {
            walk::references(node.body(), node.used)
                .filter_map(|used| match program.binding_of(node.owner, used)? {
                    Binding::Local { at, kind } => Some((*at, *kind)),
                    Binding::Declarations { .. } => None,
                })
                .collect()
        };
        let uses = |node: &SourceUse| bindings(node).iter().any(|(at, _)| *at == name);
        let constant = |node: &SourceUse| {
            bindings(node).iter().all(|(at, kind)| match kind {
                LocalKind::GenericParameter | LocalKind::PackKey | LocalKind::PackIterationKey => {
                    true
                }
                LocalKind::Iteration => names.contains(at),
                _ => false,
            })
        };
        if let Some(guard) = part.guard()
            && constant(&guard)
            && (uses(&guard) || self.names_constant(&guard))
        {
            return true;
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
                if !is_range(&domain) || !uses(&domain) || !constant(&domain) {
                    return false;
                }
                if *collect == CollectionMode::List {
                    return true;
                }
                match (binders.as_slice(), part.iteration_body()) {
                    ([binder], Some(body)) => binder.name.as_ref().is_some_and(|inner| {
                        self.needs_passes(&body, Location::new(self.env.file, inner.span))
                    }),
                    _ => false,
                }
            }
            Term::Apply { head, inputs } => {
                if inputs
                    .iter()
                    .any(|input| input.role == Role::Generic && uses(&part.to(input.value)))
                {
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
                    && places.iter().all(constant)
                    && base.is_none_or(|base| self.place_decides_type(&base, slice))
            }
            _ => false,
        }
    }

    /// Whether `guard`, which names no local value, names a generic value
    /// parameter or a constant of a module (UNIT-13), and calls nothing. No
    /// range's pass is needed for a test of a type or of a pack's key, which
    /// selects its branch in any body, nor for a guard on the key that a pack's
    /// own pass binds, `if arg == key` (FN-19).
    fn names_constant(&self, guard: &SourceUse) -> bool {
        let program = self.env.program;
        let selects_anywhere =
            |predicate: Predicate| matches!(predicate, Predicate::Is | Predicate::Membership);
        if (guard.operations())
            .any(|part| part.callee().is_some() || part.predicate().is_some_and(selects_anywhere))
        {
            return false;
        }
        let mut found = false;
        for used in walk::references(guard.body(), guard.used) {
            found |= match program.binding_of(guard.owner, used) {
                Some(Binding::Local { kind, .. }) => match kind {
                    LocalKind::PackKey | LocalKind::PackIterationKey => return false,
                    kind => *kind == LocalKind::GenericParameter,
                },
                Some(Binding::Declarations {
                    module,
                    declarations,
                }) => declarations.iter().any(|&declaration| {
                    program.modules[*module].declarations[declaration].kind
                        == DeclarationKind::Constant
                }),
                None => false,
            };
        }
        found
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

    /// EXPR-7, CTRL-16: `node`, an index of a list of `length` elements that a
    /// range's name decides, is a constant index in each pass, and one outside
    /// the list rejects. Where a generic value parameter decides a pass, each
    /// instance judges it (GEN-7i).
    pub(super) fn check_range_index(&mut self, node: &SourceUse, length: i64) {
        let ranges = self.flow.range_domains().to_vec();
        let named = |node: &SourceUse| -> Vec<LocalId> {
            walk::references(node.body(), node.used)
                .filter_map(|used| self.source_local(&node.to(used)))
                .collect()
        };
        // The names the index reads, and those their bounds do, the outermost
        // first. A range with no pass composes nothing.
        let mut read = named(node);
        let mut deciding = Vec::new();
        for (local, domain) in ranges.iter().rev() {
            if read.contains(local) {
                read.extend(named(domain));
                deciding.push((*local, domain.clone()));
            } else if matches!(self.range_bounds(domain), Some(RangePasses::Known(values)) if values.is_empty())
            {
                return;
            }
        }
        if deciding.is_empty() {
            return;
        }
        deciding.reverse();
        let mut allowance = crate::INSTANCES;
        match self.range_index(&deciding, node, length, &mut allowance) {
            RangeIndex::Within => {}
            RangeIndex::Outside(position) => self.report_list_index(node.at(), position, length),
            RangeIndex::InInstance => {
                if self.env.inputs.arguments.is_none() {
                    self.defer_use(node, Entry::ConstantIndex, node.at());
                }
            }
        }
    }

    /// The first pass of `ranges`, the outermost first, in which `node` is
    /// outside a list of `length` elements. `allowance` bounds the passes
    /// looked at.
    fn range_index(
        &mut self,
        ranges: &[(LocalId, SourceUse)],
        node: &SourceUse,
        length: i64,
        allowance: &mut usize,
    ) -> RangeIndex {
        let Some(((local, domain), inner)) = ranges.split_first() else {
            return match self.source_constant(node, Some(INTEGER)) {
                Ok(ConstantValue::Int(position)) if !(-length..length).contains(&position) => {
                    RangeIndex::Outside(position)
                }
                Ok(value) if self.left_to_instances(&value) => RangeIndex::InInstance,
                _ => RangeIndex::Within,
            };
        };
        let values = match self.range_bounds(domain) {
            Some(RangePasses::Known(values)) => values,
            Some(RangePasses::InInstance) => return RangeIndex::InInstance,
            None => return RangeIndex::Within,
        };
        let at = self.flow.locals()[*local].at;
        for value in values {
            if *allowance == 0 {
                break;
            }
            *allowance -= 1;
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

/// The constant `value` as the name of a pass is given it.
fn integer(value: i64) -> Argument {
    Argument::Constant(Constant {
        text: value.to_string(),
        value: ConstantValue::Int(value),
    })
}
