//! The values of the labels of a typed `switch` (CTRL-6, GEN-13), as
//! [`super::switch_judge`] takes them. Part of the typing pass ([`super`]).
//!
//! Working out a label can read the default of a field, and so type it. That
//! is done here, before the judge has the label.

use std::cell::RefCell;
use std::collections::HashMap;

use easy_ext::ext;
use hgl_diagnostics::{Diagnostics, Location};

use super::children;
use super::operator_defaults::FieldDefaultReads;
use super::switch_judge::{Coverage, Domain, Named, Observed, enum_members, judge_switch};
use crate::hir::{self, Expr, ExprKind, LabelValue as Label};
use crate::program::Program;
use crate::type_facts::{mentions_any, type_has_instance_query};
use crate::types::{Argument, ConstantValue, Detail, MemberOf, Type};

/// Where the `switch` stands, which says what is known of its labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Knows {
    /// In a declaration, where a label can wait for its value (GEN-7 I8).
    Declaration,
    /// In an instance, whose placed labels have their values (GEN-13).
    Instance,
}

/// The labels of `cases` for the judge, each with its value worked out. A
/// member of another enum than the selector's, or past its last, covers nothing.
pub(super) fn observed_labels<'a>(
    program: &'a Program,
    selector: &'a Expr,
    cases: &'a [hir::Case],
    knows: Knows,
) -> impl Iterator<Item = Observed<Label>> + 'a {
    let members = enum_members(program, &selector.ty).unwrap_or(0);
    cases.iter().map(move |case| {
        // A configured label can already have a value even if a skipped
        // operand names a parameter. Only one without a value waits.
        let value = case.resolved_label(program, knows);
        let named = match &value {
            Some(Label::Bool(side)) => Some(Named::Side(*side)),
            Some(Label::Member(member)) if *member < members && case.label.ty == selector.ty => {
                Some(Named::Member)
            }
            _ => None,
        };
        let waits = knows == Knows::Declaration && settled_by_instance(&case.label, value.as_ref());
        Observed {
            at: case.label.at,
            value,
            named,
            waits,
        }
    })
}

/// CTRL-6: what the labels of `cases` cover of the selector. Works out no
/// label where no number of them covers its type.
pub(crate) fn switch_coverage(
    program: &Program,
    selector: &Expr,
    cases: &[hir::Case],
    knows: Knows,
) -> Coverage {
    let Some(domain) = Domain::of(program, &selector.ty) else {
        return Coverage::NotCovered { left: None };
    };
    judge_switch(observed_labels(program, selector, cases, knows)).coverage(Some(domain))
}

/// CTRL-12, GEN-8: whether an instance gives `label` its value, where `value`
/// is what is known of it here. It does where that is nothing and the label
/// names a generic value parameter, itself or in a constant expression,
/// or asks for a type that names a generic parameter or that each instance
/// selects, `type(input) == type(0)` (TYPE-18). A constant whose value is
/// not worked out names none (UNIT-13), and is no better known in an
/// instance (GEN-7a).
pub(super) fn settled_by_instance(label: &Expr, value: Option<&Label>) -> bool {
    let mut names = false;
    label.walk(&mut |part| {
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
    names && value.is_none()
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
    use crate::types::{EnumMember, EnumType, NamedKind, Scalar};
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

    fn covered(program: &Program, ty: &Type, cases: &[hir::Case], knows: Knows) -> Coverage {
        switch_coverage(program, &expression(ExprKind::Unread, ty, 0), cases, knows)
    }

    fn coverage(program: &Program, ty: &Type, labels: &[Option<Label>], knows: Knows) -> Coverage {
        covered(program, ty, &cases(ty, labels), knows)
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
        assert_eq!(
            covered(&program, &BOOL, &cases, Knows::Declaration),
            left(1)
        );
    }

    /// CTRL-12: a label of another enum covers no member of the selector's.
    #[test]
    fn a_label_of_another_enum_covers_nothing() {
        let program = enums(&[2, 2]);
        let mut cases = cases(&of(0), &[Some(Label::Member(0)), Some(Label::Member(1))]);
        cases[1].label.ty = of(1);
        assert_eq!(covered(&program, &of(0), &cases, Knows::Instance), left(1));
    }

    /// CTRL-6: a position past the last member names none, so it does not
    /// stand for the member left out.
    #[test]
    fn a_position_past_the_last_member_covers_nothing() {
        let program = enums(&[2]);
        let labels = [Some(Label::Member(0)), Some(Label::Member(2))];
        for knows in [Knows::Declaration, Knows::Instance] {
            assert_eq!(coverage(&program, &of(0), &labels, knows), left(1));
        }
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
        let selector = expression(ExprKind::Unread, &BOOL, 0);
        let judged = |knows| judge_switch(observed_labels(&program, &selector, &cases, knows));
        let placed = judged(Knows::Instance);
        assert_eq!(placed.coverage(Some(Domain::Bool)), Coverage::Covered);
        assert_eq!(placed.repeats(), [(at(3), at(1))]);
        let declared = judged(Knows::Declaration);
        assert_eq!(declared.coverage(Some(Domain::Bool)), left(1));
        assert!(declared.repeats().is_empty());
    }
}
