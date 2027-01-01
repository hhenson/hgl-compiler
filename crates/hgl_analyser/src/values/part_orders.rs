//! The order of each part of a value typed as an abstract struct that core's
//! `compare_` of two such values compares (OPS-14), for the transpiler. Part
//! of the typing pass ([`super`]), asked by the instance pass once the types a
//! program makes are known.
//!
//! OPS-14: "Two of one concrete struct compare field by field as the table has
//! that struct", whose row asks for "`compare_` of each field's type"; "a
//! field whose type has no value candidate of `compare_` counts by its `==`".
//! The candidate selected for a field's type can be one the program declares.
//! Core's candidate for the parent compares at run time and is native, so it
//! cannot select one: what the program declares for each type that the
//! comparison can reach is found here, and a target gives it to the native.
//!
//! The types reached are those of the fields of each concrete struct that a
//! value of the parent can hold, and their parts at any depth: a list's
//! element, a tuple's positions, a concrete struct's fields, and again the
//! structs that a parent among them can hold. A type with a candidate the
//! program declares is compared by it whole, and its parts are not looked at.
//!
//! A type that candidates take, with no one of them selected, is not one that
//! has none: the comparison is rejected (GEN-5).

use std::collections::HashSet;

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

use super::part_equalities::{complement, core_candidate, part_call, part_calls, part_equality};
use super::requirements::abstract_struct;
use crate::hir::{Answer, Body, Callee, Expr};
use crate::layout_queries::{
    LayoutChecks, body_types, program_types, signature_types, struct_applications,
};
use crate::types::{Argument, NamedKind, Type};
use crate::{
    DeclarationKind, Detail, PartEquality, Program, Role, Signature, TestCandidateScope, codes,
    error,
};

use super::PartEqualities;

/// A type that a comparison of two values of an abstract struct reaches, and
/// what the program declares that compares two values of it (OPS-14).
#[derive(Clone, Debug, PartialEq)]
pub struct PartOrder {
    /// The type of the part.
    pub ty: Type,
    /// What compares two values of it.
    pub by: PartOrdering,
}

/// What compares two values of a part that core's order alone does not
/// ([`PartOrder`]).
#[derive(Clone, Debug, PartialEq)]
pub enum PartOrdering {
    /// This call of the `compare_` the program declares for it, with two
    /// unread values.
    Compared(Box<Expr>),
    /// Its `==` (OPS-2), which is or reaches one the program declares: it has
    /// no `compare_`, or is a dictionary, whose values count by their `==`.
    Equal,
}

/// What the program declares for one comparison of two values of an abstract
/// struct ([`part_orders`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PartOrders {
    /// What it declares for each type reached.
    pub(crate) declared: Vec<PartOrder>,
    /// Structural equalities whose only calls are core's default equality
    /// of these parents. Request them even before their orders are known.
    pub(crate) indirect: Vec<(PartOrder, Vec<Type>)>,
    /// The report, at the comparison, of each type reached that candidates
    /// take with no one of them selected (GEN-5).
    pub(crate) faults: Vec<Diagnostic>,
}

/// The abstract struct whose two values `callee` compares, where it is core's
/// `compare_<S>(lhs: S, rhs: S) requires S in abstract struct` (OPS-14).
pub fn compared_parent<'c>(program: &Program, callee: &'c Callee) -> Option<&'c Type> {
    let (module, declaration) = callee.declaration()?;
    let declared = &program.modules[module].declarations[declaration];
    let [Argument::Type(parent)] = callee.generics() else {
        return None;
    };
    (Some(module) == program.core()
        && declared.name == "compare_"
        && matches!(
            declared.kind,
            DeclarationKind::NativeCandidate(Role::Value, _)
        )
        && abstract_struct(program, parent) == Some(true))
    .then_some(parent)
}

/// What the program declares for the types that a comparison at `at` of two
/// values typed as the abstract struct `parent` reaches, with the candidates
/// of `scope` in view (TST-1). `structs` are the concrete structs of the
/// program, each generic one with its arguments. Empty where core's order is
/// the whole of it.
pub(crate) fn part_orders(
    program: &Program,
    parent: &Type,
    (scope, at): (Option<TestCandidateScope>, Location),
    structs: &[Type],
) -> PartOrders {
    let Some(below) = ordered_by(program) else {
        return PartOrders::default();
    };
    let mut walk = Walk {
        program,
        parent,
        below,
        scope,
        at,
        structs,
        selected: Vec::new(),
        seen: Vec::new(),
        found: PartOrders::default(),
    };
    walk.held(parent);
    walk.found
}

/// Core's `lt_<T>`, whose one requirement is `compare_(T, T) -> CmpResult`
/// (OPS-12).
fn ordered_by(program: &Program) -> Option<(usize, usize)> {
    core_candidate(program, "lt_", |kind| {
        matches!(kind, DeclarationKind::Implementation(Role::Value, _))
    })
}

/// OPS-14: whether a part of the type `ty` is compared by an order, its own or
/// that of its parts, and not by its `==`. `None` where candidates take it, or
/// a part of it, with no one of them selected (GEN-5). The pipeline gives it to
/// the program, where the comparison of two constants asks it.
pub(crate) fn has_order(
    program: &Program,
    ty: &Type,
    scope: Option<TestCandidateScope>,
) -> Option<bool> {
    let _apart = program.read_apart();
    let below = ordered_by(program)?;
    let mut walk = Walk {
        program,
        parent: ty,
        below,
        scope,
        at: program.modules[below.0].declarations[below.1].at,
        structs: &[],
        selected: Vec::new(),
        seen: Vec::new(),
        found: PartOrders::default(),
    };
    match walk.failed_order(ty, &mut Vec::new()) {
        Some(failed) => failed.is_empty().then_some(true),
        None => Some(false),
    }
}

/// What an operator selects for two values of a type, with the most specific
/// candidates that take them, each by its module and declaration. With no
/// answer, they tell a failed selection from a type with no candidate.
type Selection = (Answer, Vec<(usize, usize)>);

/// One walk of the types a comparison reaches ([`part_orders`]).
struct Walk<'a> {
    program: &'a Program,
    /// The abstract struct whose values are compared.
    parent: &'a Type,
    /// Core's `lt_<T>`, whose requirement asks for `compare_` of a type.
    below: (usize, usize),
    scope: Option<TestCandidateScope>,
    at: Location,
    structs: &'a [Type],
    /// What `compare_` selects for each type asked so far.
    selected: Vec<(Type, Selection)>,
    /// The types reached, each looked at once (TYPE-6).
    seen: Vec<Type>,
    found: PartOrders,
}

impl Walk<'_> {
    /// The fields of each concrete struct that a value of `parent` can hold.
    /// Such a struct compares by its fields "whatever candidate of `compare_`
    /// or `eq_` the struct itself has". A struct of a test counts in the runs of
    /// its module's tests alone (TST-1), and one of an application in that
    /// application alone (UNIT-14): each has a view of its own wherever the
    /// program declares a candidate ([`TestCandidateScope::of`]).
    fn held(&mut self, parent: &Type) {
        self.seen.push(parent.clone());
        for held in self.structs {
            if TestCandidateScope::sees_type(self.program, self.scope, held)
                && super::fit::is_or_inherits(self.program, held, parent) == Some(true)
            {
                for field in self.fields(held) {
                    self.part(&field);
                }
            }
        }
    }

    /// The types of the fields of the struct `ty`, each as the value it holds
    /// (TYPE-9).
    fn fields(&self, ty: &Type) -> Vec<Type> {
        let fields = self.program.field_types(ty).unwrap_or_default();
        let held = |field| self.program.equality_field_type(field);
        fields.iter().map(held).collect()
    }

    /// The parts by whose order a value of `ty` is ordered: a list's element,
    /// a tuple's positions and a concrete struct's fields (OPS-14's table).
    /// `None` for any other type.
    fn ordered_parts(&self, ty: &Type) -> Option<Vec<Type>> {
        match ty {
            Type::List { element, .. } => Some(vec![(**element).clone()]),
            Type::Tuple(positions) => Some(positions.clone()),
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } if abstract_struct(self.program, ty) == Some(false) => Some(self.fields(ty)),
            _ => None,
        }
    }

    /// What `compare_` selects for two values of `ty`.
    fn select(&mut self, ty: &Type) -> Selection {
        if let Some((_, selection)) = self.selected.iter().find(|(asked, _)| asked == ty) {
            return selection.clone();
        }
        let selection = self.answer(self.below, ty);
        self.selected.push((ty.clone(), selection.clone()));
        selection
    }

    /// What answers the one requirement of core's `asking` for `ty`, with the
    /// most specific candidates that take it.
    fn answer(&self, asking: (usize, usize), ty: &Type) -> Selection {
        scoped(self.program, self.below, self.scope, |typer| {
            typer.admitted = Some(Vec::new());
            let answers = typer.answers(asking.0, asking.1, &[Argument::Type(ty.clone())]);
            let answer = answers.into_iter().next().unwrap_or(Answer::Unread);
            (answer, typer.admitted.take().unwrap_or_default())
        })
    }

    /// Reports that `operator` selects no one of `admitted`, the candidates
    /// that take two values of the part's type `ty`. Nothing where none does.
    fn fault(&mut self, ty: &Type, operator: &str, admitted: &[(usize, usize)]) {
        if admitted.is_empty() {
            return;
        }
        let (code, fault) = match admitted.len() {
            1 => (
                codes::OPERATOR_NO_CANDIDATE,
                "whose one candidate for it is not selected".to_string(),
            ),
            tied => (
                codes::OPERATOR_AMBIGUOUS,
                format!("which {tied} candidates take equally"),
            ),
        };
        let mut report = error(
            Category::Operator,
            code,
            self.at,
            format!(
                "`compare_` of `{}` compares a part of type `{ty}` by `{operator}`, {fault}",
                self.parent
            ),
            "OPS-14, GEN-5",
        );
        for &(module, declaration) in admitted {
            let candidate = &self.program.modules[module].declarations[declaration];
            report = report.with_related(candidate.at, "this candidate");
        }
        if !self.found.faults.contains(&report) {
            self.found.faults.push(report);
        }
    }

    /// `None` where two values of `ty` have no order: neither a candidate of
    /// `compare_`, nor OPS-14's for a collection each of whose parts has one,
    /// which core does not declare yet. Else the parts whose order candidates
    /// take with no one selected, none where `ty` has its order. A part with no
    /// order decides wherever it stands: `ty` then counts by its `==`, whatever
    /// the order of another part. `within` are the structs whose fields are
    /// being read, each taken to have one while its other parts decide (TYPE-6).
    fn failed_order(&mut self, ty: &Type, within: &mut Vec<Type>) -> Option<Vec<Type>> {
        if within.contains(ty) || matches!(ty, Type::Set(_) | Type::Dict { .. }) {
            return Some(Vec::new());
        }
        match self.select(ty) {
            (Answer::Candidate { .. }, _) => return Some(Vec::new()),
            (_, admitted) if !admitted.is_empty() => return Some(vec![ty.clone()]),
            _ => {}
        }
        let parts = self.ordered_parts(ty)?;
        within.push(ty.clone());
        let failed: Option<Vec<_>> = parts
            .iter()
            .map(|part| self.failed_order(part, within))
            .collect();
        within.pop();
        Some(failed?.concat())
    }

    /// Finds what the program declares for a part of the type `ty`.
    fn part(&mut self, ty: &Type) {
        if self.seen.contains(ty) {
            return;
        }
        let program = self.program;
        let (answer, admitted) = self.select(ty);
        if let Answer::Candidate { module, .. } = &answer
            && Some(*module) != program.core()
        {
            self.seen.push(ty.clone());
            if let Some(call) = part_call(program, &answer, ty, self.scope, self.at) {
                self.keep(ty, PartOrdering::Compared(Box::new(call)));
            }
        } else if !matches!(answer, Answer::Candidate { .. }) && !admitted.is_empty() {
            self.seen.push(ty.clone());
            self.fault(ty, "compare_", &admitted);
        } else if abstract_struct(program, ty) == Some(true) {
            self.held(ty);
        } else {
            self.seen.push(ty.clone());
            let failed = self
                .failed_order(ty, &mut Vec::new())
                .filter(|_| !matches!(ty, Type::Dict { .. }));
            if let Some(failed) = failed {
                for part in failed {
                    let (_, admitted) = self.select(&part);
                    self.fault(&part, "compare_", &admitted);
                }
                for part in self.ordered_parts(ty).unwrap_or_default() {
                    self.part(&part);
                }
            } else {
                self.unselected(ty);
                self.equality(ty);
            }
        }
    }

    /// Keeps what compares two values of `ty`.
    fn keep(&mut self, ty: &Type, by: PartOrdering) {
        let ty = ty.clone();
        self.found.declared.push(PartOrder { ty, by });
    }

    /// Reports each type that `==` of two values of `ty` compares, itself
    /// included, with no one of the candidates that take it selected (OPS-2).
    fn unselected(&mut self, ty: &Type) {
        // Core's `ne_<T>` has the single requirement `eq_(T, T) -> bool`.
        let Some(complement) = complement(self.program) else {
            return;
        };
        let unselected = scoped(self.program, self.below, self.scope, |typer| {
            typer.unselected_equalities(ty)
        });
        for part in unselected {
            let (_, admitted) = self.answer(complement, &part);
            self.fault(&part, "==", &admitted);
            if admitted.is_empty() {
                // OPS-12: core's default `==` reads the `compare_` of the type.
                let (_, admitted) = self.select(&part);
                self.fault(&part, "compare_", &admitted);
            }
        }
    }

    /// OPS-2: keep a declared equality immediately. A comparison through
    /// an abstract part depends on the candidates of its held fields.
    fn equality(&mut self, ty: &Type) {
        scoped(self.program, self.below, self.scope, |typer| {
            typer.note_equality(ty.clone());
        });
        match part_equality(self.program, ty, self.scope) {
            PartEquality::Declared(_) => self.keep(ty, PartOrdering::Equal),
            PartEquality::Structural => {
                let parts = part_calls(self.program, ty, self.scope, self.at);
                if parts.declared {
                    self.keep(ty, PartOrdering::Equal);
                } else if !parts.parents.is_empty() {
                    let order = PartOrder {
                        ty: ty.clone(),
                        by: PartOrdering::Equal,
                    };
                    self.found.indirect.push((order, parts.parents));
                }
            }
            PartEquality::Plain | PartEquality::Unselected => {}
        }
    }
}

/// The concrete structs whose values a program makes, each generic one with its
/// arguments: what a value of an abstract struct can hold (TYPE-3).
#[derive(Default)]
pub(crate) struct ConcreteStructs {
    /// Each once, in the order found.
    pub(crate) found: Vec<Type>,
    known: HashSet<String>,
    /// True once the program's own declarations have been read.
    declared: bool,
    /// How many of the pass's instances have been read.
    instances: usize,
}

impl ConcreteStructs {
    /// Reads the program, the first time, and each instance of `made`, by its
    /// signature and body, not read yet. True where that found another struct.
    pub(crate) fn grow<'a>(
        &mut self,
        program: &Program,
        made: impl Iterator<Item = (&'a Signature, &'a Body)>,
    ) -> bool {
        let before = self.found.len();
        if !std::mem::replace(&mut self.declared, true) {
            for (module, unit) in program.modules.iter().enumerate() {
                for (declaration, detail) in unit.details.iter().enumerate() {
                    if matches!(detail, Detail::Struct(read) if read.generics.is_empty()) {
                        let declared = &unit.declarations[declaration];
                        self.add(
                            program,
                            &Type::Named {
                                name: declared.name.clone(),
                                module,
                                declaration,
                                kind: NamedKind::Struct,
                                widths: None,
                                arguments: Vec::new(),
                            },
                        );
                    }
                }
            }
            program_types(program, &mut |ty| self.within(program, ty));
        }
        for (signature, body) in made.skip(self.instances) {
            self.instances += 1;
            signature_types(signature, &mut |ty| self.within(program, ty));
            body_types(body, &mut |ty| self.within(program, ty));
        }
        self.found.len() > before
    }

    /// Adds each struct that `ty` names, at any depth.
    fn within(&mut self, program: &Program, ty: &Type) {
        for ty in struct_applications(ty) {
            self.add(program, &ty);
        }
    }

    /// Adds the struct `ty`, unless it names a generic parameter, or is one
    /// that others inherit from, whose values each hold another.
    fn add(&mut self, program: &Program, ty: &Type) {
        if let Some(key) = ty.identity()
            && !self.known.contains(&key)
        {
            self.known.insert(key);
            if abstract_struct(program, ty) == Some(false) {
                self.found.push(ty.clone());
            }
        }
    }
}

/// What `read` gives, read with no parameter in scope at core's `declaration`
/// of `module`, with the candidates of `scope` in view.
fn scoped<T>(
    program: &Program,
    (module, declaration): (usize, usize),
    scope: Option<TestCandidateScope>,
    read: impl FnOnce(&mut super::Typer<'_>) -> T,
) -> T {
    let unit = &program.modules[module];
    let readers = super::tables::BareReaders::new(program, unit);
    // What a requirement does not hold for is no error here.
    let mut diagnostics = Diagnostics::new();
    let mut typer = readers.scoped_reader(&unit.declarations[declaration], scope, &mut diagnostics);
    read(&mut typer)
}
