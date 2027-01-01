//! What the labels of a `switch` cover and which repeat (CTRL-6), and the
//! value of each label. Part of the typing pass ([`super`]).
//!
//! [`judge_switch`] is the one judge. The reader of a `switch`, the checks of
//! a placed body and the count of channel sites all ask it. It reads typed
//! cases and reports nothing: its caller says what an answer means.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use easy_ext::ext;
use hgl_diagnostics::{Diagnostics, Location};

use super::children;
use super::operator_defaults::FieldDefaultReads;
use crate::hir::{self, Expr, ExprKind, LabelValue as Label};
use crate::program::Program;
use crate::type_facts::{mentions_any, type_has_instance_query};
use crate::types::{Argument, ConstantValue, Detail, MemberOf, Scalar, Type};

/// Where the judged `switch` stands, which says what is known of its labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Knows {
    /// In a declaration, where a label can wait for its value (GEN-7 I8).
    Declaration,
    /// In an instance, whose placed labels have their values (GEN-13).
    Instance,
}

/// Whether the labels of a `switch` leave a value of its selector out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Coverage {
    /// The values of the labels name every value of the selector.
    Covered,
    /// They leave values out.
    NotCovered {
        /// How many; `None` where no number of labels covers the selector,
        /// or there is no label.
        left: Option<usize>,
    },
    /// They cover it in each instance that gives the labels still without a
    /// value distinct ones, as a valid instance must (GEN-7 I8).
    Waits,
}

impl Coverage {
    /// The coverage of labels that leave `left` values out, beside `waiting`
    /// labels that an instance gives their values.
    pub(super) fn of(left: usize, waiting: usize) -> Coverage {
        if left == 0 {
            Coverage::Covered
        } else if waiting >= left {
            Coverage::Waits
        } else {
            Coverage::NotCovered { left: Some(left) }
        }
    }

    /// Whether the labels cover the selector, here or in each valid instance.
    pub(crate) fn may_cover(self) -> bool {
        !matches!(self, Coverage::NotCovered { .. })
    }
}

/// What [`judge_switch`] finds.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Judgement {
    /// Each label that repeats the value of an earlier one, with the first
    /// label of that value, in the order written.
    pub(crate) repeats: Vec<(Location, Location)>,
    /// What the labels cover. A `default` has no part in it: a caller that
    /// has one asks whether it can be reached.
    pub(crate) coverage: Coverage,
}

/// CTRL-6: judges the labels of a `switch` by their resolved values. A label
/// with no value repeats none; in a declaration it can still cover one.
pub(crate) fn judge_switch(
    program: &Program,
    selector: &Expr,
    cases: &[hir::Case],
    knows: Knows,
) -> Judgement {
    let boolean = selector.ty == Type::Scalar(Scalar::Bool);
    let size = if cases.is_empty() {
        // A switch of a `default` alone has no covering labels, even over
        // an enum with no members.
        None
    } else if boolean {
        Some(2)
    } else {
        enum_members(program, &selector.ty)
    };
    let mut first = HashMap::new();
    let mut repeats = Vec::new();
    let mut covered = HashSet::new();
    let mut waiting = 0;
    for case in cases {
        // A configured label can already have a value even if a skipped
        // operand names a parameter. Only unresolved cases can add to it.
        let Some(value) = case.resolved_label(program, knows) else {
            if knows == Knows::Declaration && settled_by_instance(case) {
                waiting += 1;
            }
            continue;
        };
        match value {
            Label::Bool(side) if boolean => {
                covered.insert(usize::from(side));
            }
            Label::Member(member)
                if case.label.ty == selector.ty && size.is_some_and(|size| member < size) =>
            {
                covered.insert(member);
            }
            _ => {}
        }
        match first.get(&value) {
            Some(at) => repeats.push((case.label.at, *at)),
            None => {
                first.insert(value, case.label.at);
            }
        }
    }
    let coverage = match size {
        Some(size) => Coverage::of(size - covered.len(), waiting),
        None => Coverage::NotCovered { left: None },
    };
    Judgement { repeats, coverage }
}

/// GEN-7 I8: how many of `cases` have a label that each instance gives its value.
pub(super) fn settled_labels(cases: &[hir::Case]) -> usize {
    (cases.iter())
        .filter(|case| settled_by_instance(case))
        .count()
}

/// How many members the enum `ty` has; `None` for a type that is no enum.
pub(super) fn enum_members(program: &Program, ty: &Type) -> Option<usize> {
    let Type::Named {
        module,
        declaration,
        ..
    } = ty
    else {
        return None;
    };
    match program.modules[*module].details.get(*declaration) {
        Some(Detail::Enum(read)) => Some(read.members.len()),
        _ => None,
    }
}

/// CTRL-12, GEN-8: whether an instance gives the label of `case` its value:
/// it names a generic value parameter, itself or in a constant expression,
/// or asks for a type that names a generic parameter or that each instance
/// selects, `type(input) == type(0)` (TYPE-18). A constant whose value is
/// not worked out names none (UNIT-13), and is no better known in an
/// instance (GEN-7a).
pub(super) fn settled_by_instance(case: &hir::Case) -> bool {
    let mut names = false;
    case.label.walk(&mut |part| {
        names |= match &part.kind {
            ExprKind::GenericValue { .. } => true,
            ExprKind::Literal(hir::Value::Type(ty)) => {
                mentions_any(ty)
                    || type_has_instance_query(ty)
                    || ty.any_part(&|part| matches!(part, Type::Unknown), &|_| false)
            }
            _ => false,
        };
    });
    names && case.value.is_none()
}

/// CTRL-6, TYPE-5, UNIT-8: typing a default can itself check a switch
/// label with a fresh reader. Leave nested speculative reads to the
/// ordinary defaults pass and its cycle check. Once typing returns, the
/// original reader follows further defaults with its own dependency stack.
fn early_label_default(
    program: &Program,
    field: crate::types::FieldRef,
    ty: &Type,
) -> Option<crate::hir::DefaultExpr> {
    thread_local! {
        static SPECIALIZING: RefCell<()> = const { RefCell::new(()) };
    }
    SPECIALIZING.with(|active| {
        // The borrow spans specialization and is released even on unwinding.
        let _guard = active.try_borrow_mut().ok()?;
        program.read_field_default(field, &[], None, ty, &mut Diagnostics::new())
    })
}

/// EXPR-13, CTRL-6: convert the selected implementation's result just
/// like a literal or enum member supplied by placement.
pub(super) fn configured_label(
    program: &Program,
    label: &Expr,
    instance: &[(Location, Argument)],
) -> Option<ConstantValue> {
    let result =
        crate::known_constants::configured_label(program, label, instance, early_label_default)?;
    placed_label_constant(program, &result, 0, &mut HashMap::new())
}

/// The label of a case.
#[ext(CaseLabels)]
impl hir::Case {
    /// CTRL-6, GEN-13: matching, coverage and duplicate checks use one
    /// value. Configured calls can be inside a named constant even at declaration.
    pub(crate) fn resolved_label(&self, program: &Program, knows: Knows) -> Option<Label> {
        if let Some(value) = &self.value {
            return Some(value.clone());
        }
        if knows == Knows::Instance
            && let Some(value) = placed_label_value(program, &self.label)
        {
            return Some(value);
        }
        configured_label(program, &self.label, &[])
            .and_then(|constant| children::label(program, &constant, &self.label.ty))
    }
}

/// The value of a label expression the instance's placement gave its
/// value (GEN-13): the constant the placed expression comes to, read
/// as the constant reader reads one (GEN-8): a literal, an enum
/// member, a module constant by its value (UNIT-13), or a constant
/// expression of those, which the reader's combiners fold. `None` for
/// one the instance still does not resolve, which stays unjudged
/// (CTRL-6, "compared by resolved value").
fn placed_label_value(program: &Program, label: &Expr) -> Option<Label> {
    placed_label_constant(program, label, 0, &mut HashMap::new())
        .and_then(|constant| children::label(program, &constant, &label.ty))
}

/// How many module constants one placed label's value is followed
/// through before it is left unjudged. The reader follows a chain of
/// constants however long, each read once, and reports a cycle as
/// `constant.cycle`; one past this many links in one label is not
/// read again here.
const LABEL_CONSTANT_LINKS: usize = 256;

/// The constant a placed label expression comes to (GEN-8): a literal,
/// an enum member, a module constant by its value (UNIT-13), or a
/// constant expression of those, an operation among them the reader's
/// combiners fold. `links` is how many module constants the value has
/// been followed through. `None` for one that is still not valued, a
/// constant a `const fn` computes among them (#240).
fn placed_label_constant(
    program: &Program,
    label: &Expr,
    links: usize,
    known: &mut HashMap<(usize, usize), Option<ConstantValue>>,
) -> Option<ConstantValue> {
    if links > LABEL_CONSTANT_LINKS {
        return None;
    }
    match &label.kind {
        ExprKind::Literal(hir::Value::Int(value)) => Some(ConstantValue::Int(*value)),
        ExprKind::Literal(hir::Value::Bool(value)) => Some(ConstantValue::Bool(*value)),
        ExprKind::Literal(hir::Value::Str(value)) => Some(ConstantValue::Str(value.clone())),
        ExprKind::Literal(hir::Value::Float(value)) => Some(ConstantValue::Float(*value)),
        ExprKind::EnumMember {
            module,
            declaration,
            member,
        } => {
            let Detail::Enum(read) = program.modules.get(*module)?.details.get(*declaration)?
            else {
                return None;
            };
            Some(ConstantValue::Member(MemberOf {
                of: None,
                name: read.members.get(*member)?.name.clone(),
            }))
        }
        // UNIT-13: a constant of a module has its one value wherever
        // it is read, here the one the module records for it.
        ExprKind::Constant {
            module,
            declaration,
        } => {
            let id = (*module, *declaration);
            if let Some(value) = known.get(&id) {
                return value.clone();
            }
            let value = &program
                .modules
                .get(*module)?
                .constants
                .get(*declaration)?
                .as_ref()?
                .value;
            // UNIT-13: mark an active read to break cycles, then reuse
            // its answer on every path through this label's constants.
            known.insert(id, None);
            let read = placed_label_constant(program, value, links + 1, known);
            known.insert(id, read.clone());
            read
        }
        // A symbol the instance placed among the constants; the
        // reader's own combiners fold it where the operands are valued
        // (NUM-1, NUM-3, OPS-1).
        _ if crate::known_constants::builtin_operation(program, label) => {
            if let Some((operator, left, right)) = label.kind.binary() {
                let left = placed_label_constant(program, left, links, known)?;
                let right = placed_label_constant(program, right, links, known)?;
                Some(crate::constant::combined(operator, &left, &right))
            } else {
                let (operator, operand) = label.kind.unary()?;
                let operand = placed_label_constant(program, operand, links, known)?;
                Some(crate::constant::negated_or_not(operator, &operand))
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::{Value, ValueCategory};
    use crate::types::{EnumMember, EnumType, NamedKind};
    use hgl_source::{FileId, SourceMap, Span};

    const BOOL: Type = Type::Scalar(Scalar::Bool);

    fn file() -> FileId {
        SourceMap::new().add("m.hgl", "").unwrap()
    }

    /// The place of the label written `n`th.
    fn at(n: u32) -> Location {
        Location::new(file(), Span::new(n, n + 1))
    }

    fn expression(kind: ExprKind, ty: &Type, n: u32) -> Expr {
        Expr {
            kind,
            ty: ty.clone(),
            at: at(n),
            category: ValueCategory::Value,
            widened: false,
        }
    }

    /// A program of one module with an enum for each of `sizes`, of that many members.
    fn enums(sizes: &[usize]) -> Program {
        let mut module = crate::assemble::new_module("m".to_string(), false, Vec::new());
        for &size in sizes {
            let members = (0..size)
                .map(|n| EnumMember {
                    name: format!("m{n}"),
                    at: at(0),
                    value: Some(n as i64),
                })
                .collect();
            module.details.push(Detail::Enum(EnumType { members }));
        }
        let mut program = Program::default();
        program.modules.push(module);
        program
    }

    /// The type of the enum declared `declaration`th.
    fn of(declaration: usize) -> Type {
        Type::Named {
            widths: None,
            name: format!("E{declaration}"),
            module: 0,
            declaration,
            arguments: Vec::new(),
            kind: NamedKind::Enum,
        }
    }

    /// The cases of `labels`, each a value the declaration resolved, or
    /// `None` for a label that names a generic value parameter.
    fn cases(ty: &Type, labels: &[Option<Label>]) -> Vec<hir::Case> {
        (1..)
            .zip(labels)
            .map(|(n, value)| {
                let kind = match value {
                    Some(_) => ExprKind::Unread,
                    None => ExprKind::GenericValue {
                        name: format!("N{n}"),
                        at: at(0),
                    },
                };
                hir::Case {
                    label: expression(kind, ty, n),
                    value: value.clone(),
                    body: Vec::new(),
                }
            })
            .collect()
    }

    fn judged(program: &Program, ty: &Type, cases: &[hir::Case], knows: Knows) -> Judgement {
        judge_switch(program, &expression(ExprKind::Unread, ty, 0), cases, knows)
    }

    fn coverage(program: &Program, ty: &Type, labels: &[Option<Label>], knows: Knows) -> Coverage {
        judged(program, ty, &cases(ty, labels), knows).coverage
    }

    const fn left(left: usize) -> Coverage {
        Coverage::NotCovered { left: Some(left) }
    }

    /// CTRL-6: both values of a `bool`, or each member of an enum, cover it.
    /// A value named twice counts once.
    #[test]
    fn labels_cover_a_bool_and_an_enum() {
        let program = enums(&[3]);
        let side = |side| Some(Label::Bool(side));
        let member = |member| Some(Label::Member(member));
        for knows in [Knows::Declaration, Knows::Instance] {
            let read = |ty: &Type, labels: &[_]| coverage(&program, ty, labels, knows);
            assert_eq!(read(&BOOL, &[side(true), side(false)]), Coverage::Covered);
            assert_eq!(read(&BOOL, &[side(true), side(true)]), left(1));
            let all = [member(2), member(0), member(1)];
            assert_eq!(read(&of(0), &all), Coverage::Covered);
            assert_eq!(read(&of(0), &[member(2), member(2)]), left(2));
        }
    }

    /// CTRL-6: no labels cover an `i64` or a `str`, and a switch of a
    /// `default` alone has none, even over an enum with no members.
    #[test]
    fn a_selector_without_countable_values_is_not_covered() {
        let program = enums(&[0]);
        let none = Coverage::NotCovered { left: None };
        for knows in [Knows::Declaration, Knows::Instance] {
            let integer = Type::Scalar(Scalar::I64);
            let labels = [Some(Label::Int(1)), None];
            assert_eq!(coverage(&program, &integer, &labels, knows), none);
            assert_eq!(coverage(&program, &of(0), &[], knows), none);
            assert_eq!(coverage(&program, &BOOL, &[], knows), none);
        }
    }

    /// GEN-7 I8: a declaration waits for labels that an instance settles
    /// where they are enough. An instance that leaves one open does not.
    #[test]
    fn only_a_declaration_waits_for_labels() {
        let program = enums(&[3]);
        let member = |member| Some(Label::Member(member));
        let enough = [member(0), None, None];
        let few = [member(0), None];
        let read = |labels: &[_], knows| coverage(&program, &of(0), labels, knows);
        assert_eq!(read(&enough, Knows::Declaration), Coverage::Waits);
        assert_eq!(read(&few, Knows::Declaration), left(2));
        assert_eq!(read(&enough, Knows::Instance), left(2));
        assert!(Coverage::Waits.may_cover() && Coverage::Covered.may_cover());
        assert!(!left(2).may_cover());
    }

    /// GEN-7a: a label with no value that names no generic parameter is no
    /// better known in an instance, so a declaration does not wait for it.
    #[test]
    fn an_unworked_label_is_not_waited_for() {
        let program = Program::default();
        let mut cases = cases(&BOOL, &[Some(Label::Bool(true)), None]);
        cases[1].label.kind = ExprKind::Unread;
        let found = judged(&program, &BOOL, &cases, Knows::Declaration);
        assert_eq!(found.coverage, left(1));
    }

    /// CTRL-12: a label of another enum covers no member of the selector's.
    #[test]
    fn a_label_of_another_enum_covers_nothing() {
        let program = enums(&[2, 2]);
        let mut cases = cases(&of(0), &[Some(Label::Member(0)), Some(Label::Member(1))]);
        cases[1].label.ty = of(1);
        let found = judged(&program, &of(0), &cases, Knows::Instance);
        assert_eq!(found.coverage, left(1));
    }

    /// CTRL-6: each repeat is told with the first label of its value, in the
    /// order written, and a label with no value repeats none.
    #[test]
    fn repeats_name_the_first_label_of_the_value() {
        let program = Program::default();
        let integer = Type::Scalar(Scalar::I64);
        let value = |value| Some(Label::Int(value));
        let labels = [value(7), None, value(8), value(7), None, value(8), value(7)];
        let found = judged(
            &program,
            &integer,
            &cases(&integer, &labels),
            Knows::Declaration,
        );
        assert_eq!(
            found.repeats,
            [(at(4), at(1)), (at(6), at(3)), (at(7), at(1))]
        );
    }

    /// GEN-13: an instance reads the value of a label from the expression
    /// placed in it, and a declaration keeps to the values it resolved.
    #[test]
    fn an_instance_reads_its_placed_labels() {
        let program = Program::default();
        let mut cases = cases(&BOOL, &[Some(Label::Bool(true)), None, None]);
        for (case, side) in cases[1..].iter_mut().zip([false, true]) {
            case.label.kind = ExprKind::Literal(Value::Bool(side));
        }
        let placed = judged(&program, &BOOL, &cases, Knows::Instance);
        assert_eq!(placed.coverage, Coverage::Covered);
        assert_eq!(placed.repeats, [(at(3), at(1))]);
        let declared = judged(&program, &BOOL, &cases, Knows::Declaration);
        assert_eq!(declared.coverage, left(1));
        assert!(declared.repeats.is_empty());
    }
}
