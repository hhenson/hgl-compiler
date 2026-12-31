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

use std::collections::HashSet;

use hgl_diagnostics::{Diagnostics, Location};

use super::part_equalities::{core_candidate, part_call, part_calls, part_equality};
use super::requirements::abstract_struct;
use crate::hir::{Answer, Body, Callee, Expr};
use crate::layout_queries::{LayoutChecks, body_types, program_types, signature_types};
use crate::types::{Argument, NamedKind, Type};
use crate::{DeclarationKind, Detail, PartEquality, Program, Role, Signature, TestCandidateScope};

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
) -> Vec<PartOrder> {
    let single = |kind| matches!(kind, DeclarationKind::Implementation(Role::Value, _));
    // Its one requirement is `compare_(T, T) -> CmpResult` (OPS-12).
    let Some(below) = core_candidate(program, "lt_", single) else {
        return Vec::new();
    };
    let mut walk = Walk {
        program,
        below,
        scope,
        at,
        structs,
        selected: Vec::new(),
        seen: Vec::new(),
        found: Vec::new(),
    };
    walk.held(parent);
    walk.found
}

/// One walk of the types a comparison reaches ([`part_orders`]).
struct Walk<'a> {
    program: &'a Program,
    /// Core's `lt_<T>`, whose requirement asks for `compare_` of a type.
    below: (usize, usize),
    scope: Option<TestCandidateScope>,
    at: Location,
    structs: &'a [Type],
    /// What `compare_` selects for each type asked so far.
    selected: Vec<(Type, Answer)>,
    /// The types reached, each looked at once (TYPE-6).
    seen: Vec<Type>,
    found: Vec<PartOrder>,
}

impl Walk<'_> {
    /// The fields of each concrete struct that a value of `parent` can hold.
    /// Such a struct compares by its fields "whatever candidate of `compare_`
    /// or `eq_` the struct itself has".
    fn held(&mut self, parent: &Type) {
        self.seen.push(parent.clone());
        for held in self.structs {
            if super::fit::is_or_inherits(self.program, held, parent) == Some(true) {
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
    fn select(&mut self, ty: &Type) -> Answer {
        if let Some((_, answer)) = self.selected.iter().find(|(asked, _)| asked == ty) {
            return answer.clone();
        }
        let (module, declaration) = self.below;
        let answer = scoped(self.program, self.below, self.scope, |typer| {
            typer.answers(module, declaration, &[Argument::Type(ty.clone())])
        })
        .into_iter()
        .next()
        .unwrap_or(Answer::Unread);
        self.selected.push((ty.clone(), answer.clone()));
        answer
    }

    /// True where two values of `ty` have an order: a candidate of `compare_`,
    /// or OPS-14's for a collection each of whose parts has one, which core
    /// does not declare yet. `within` are the structs whose fields are being
    /// read, each taken to have one while its other parts decide (TYPE-6).
    fn ordered(&mut self, ty: &Type, within: &mut Vec<Type>) -> bool {
        if within.contains(ty)
            || matches!(ty, Type::Set(_) | Type::Dict { .. })
            || matches!(self.select(ty), Answer::Candidate { .. })
        {
            return true;
        }
        let Some(parts) = self.ordered_parts(ty) else {
            return false;
        };
        within.push(ty.clone());
        let ordered = parts.iter().all(|part| self.ordered(part, within));
        within.pop();
        ordered
    }

    /// Finds what the program declares for a part of the type `ty`.
    fn part(&mut self, ty: &Type) {
        if self.seen.contains(ty) {
            return;
        }
        let program = self.program;
        let answer = self.select(ty);
        if let Answer::Candidate { module, .. } = &answer
            && Some(*module) != program.core()
        {
            self.seen.push(ty.clone());
            if let Some(call) = part_call(program, &answer, ty, self.scope, self.at) {
                self.give(ty, PartOrdering::Compared(Box::new(call)));
            }
        } else if abstract_struct(program, ty) == Some(true) {
            self.held(ty);
        } else {
            self.seen.push(ty.clone());
            let ordered = self.ordered(ty, &mut Vec::new());
            if ordered && !matches!(ty, Type::Dict { .. }) {
                for part in self.ordered_parts(ty).unwrap_or_default() {
                    self.part(&part);
                }
            } else if self.declares_equality(ty) {
                self.give(ty, PartOrdering::Equal);
            }
        }
    }

    /// Keeps what compares two values of `ty`. Not where `ty` names a type of
    /// a test and the comparison is not of its module's test runs alone (TST-1):
    /// an application makes that comparison too, and has no such type. Only a
    /// generic candidate takes one there.
    fn give(&mut self, ty: &Type, by: PartOrdering) {
        let program = self.program;
        let testing = self.scope.is_some_and(|scope| {
            let module = &program.modules[scope.module()];
            TestCandidateScope::of(program, module, true) == Some(scope)
        });
        let of_a_test = ty.any_part(
            &|part| {
                matches!(part, Type::Named { module, declaration, .. }
                    if program.modules[*module].declarations[*declaration].test_only)
            },
            &|_| false,
        );
        if testing || !of_a_test {
            let ty = ty.clone();
            self.found.push(PartOrder { ty, by });
        }
    }

    /// True where `==` of two values of `ty` is, or reaches, one the program
    /// declares (OPS-2).
    fn declares_equality(&self, ty: &Type) -> bool {
        scoped(self.program, self.below, self.scope, |typer| {
            typer.note_equality(ty.clone());
        });
        match part_equality(self.program, ty, self.scope) {
            PartEquality::Declared(_) => true,
            PartEquality::Structural => {
                !part_calls(self.program, ty, self.scope, self.at).is_empty()
            }
            PartEquality::Plain | PartEquality::Unselected => false,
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
        // `any_part` takes a shared closure: the `RefCell` lets it collect.
        let named = std::cell::RefCell::new(Vec::new());
        ty.any_part(
            &|part| {
                if matches!(
                    part,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                ) {
                    named.borrow_mut().push(part.clone());
                }
                false
            },
            &|_| false,
        );
        for ty in named.into_inner() {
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
