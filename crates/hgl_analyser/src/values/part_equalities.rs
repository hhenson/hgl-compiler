//! The equality of each part of a value that core's structural `==`
//! compares (OPS-2), recorded for the transpiler. Part of the typing
//! pass ([`super`]).
//!
//! OPS-2: "Two lists, and two tuples, are equal when they are of one
//! length and each position is equal ... A field, a position, and a
//! value is equal as `==` of its own type has it, at every depth: by the
//! candidate selected for that type, a `compare_` or a more specific
//! `eq_` where it has one, and this structural one again where it has
//! neither." Core's native `eq_<T>`, which `==` selects for a type with
//! no `compare_`, is that structural one. Where it is answered for a
//! type, the candidate `==` selects for each part's type is selected
//! here and recorded with the program ([`Program::equality`]): a target
//! that writes the structural comparison calls it.
//!
//! What `==` selects for a type is what core's `ne_<T>`, "the complement
//! of `==`" (OPS-12), is answered with for it: its one requirement is
//! `eq_(T, T) -> bool`. Where that is the structural candidate again, its
//! own answering records the parts of that part, and so on at every
//! depth. A type met again, as a struct that holds a list of itself, is
//! recorded once.

use hgl_diagnostics::{Category, Diagnostic, Location};

use crate::hir::{self, Answer, Callee, Expr, ExprKind, Form, TypePackArgument, ValueCategory};
use crate::program::Equality;
use crate::types::{Argument, Detail, Type};
use crate::{DeclarationKind, PartEquality, Program, Role, TestCandidateScope, codes, error};

use super::fit::whole;
use super::{Env, Typer};

impl Program {
    /// How `==` compares two values of the part's type `ty`, with the
    /// candidates of `test_candidates` in view (OPS-2, TST-1): see
    /// [`PartEquality`].
    pub fn part_equality(
        &self,
        ty: &Type,
        test_candidates: Option<crate::TestCandidateScope>,
    ) -> PartEquality {
        part_equality(self, ty, test_candidates)
    }

    /// The call of a part's equality `answer` ([`PartEquality::Declared`])
    /// for two values of `ty`, at `at`, as the analyser would have written
    /// it with the candidates of `test_candidates` in view (TST-1): of the
    /// candidate the program declares, or, for core's default `==`, of the
    /// `compare_` it reads (OPS-12). Its arguments are unread values of
    /// `ty`. A stage after the analyser finds the call's instance by it.
    pub fn part_call(
        &self,
        answer: &Answer,
        ty: &Type,
        test_candidates: Option<crate::TestCandidateScope>,
        at: Location,
    ) -> Option<crate::hir::Expr> {
        part_call(self, answer, ty, test_candidates, at)
    }

    /// The calls ([`Program::part_call`]) of each equality a program
    /// declares that `==` of two values of `ty` reaches through its
    /// parts at any depth, with the candidates of `test_candidates` in
    /// view (OPS-2).
    pub fn part_calls(
        &self,
        ty: &Type,
        test_candidates: Option<crate::TestCandidateScope>,
        at: Location,
    ) -> Vec<crate::hir::Expr> {
        part_calls(self, ty, test_candidates, at)
    }

    /// OPS-2: the types of the parts of a value of `ty` that core's
    /// structural `==` compares, each by its own type's `==`: a tuple's
    /// positions, a nullable's payload, a result's value and error, a
    /// list's element, a dictionary's value and a concrete struct's
    /// fields. An empty vector for any other type.
    pub fn equality_parts(&self, ty: &Type) -> Vec<Type> {
        parts(self, ty)
    }

    /// Core's native `eq_<T>(lhs: T, rhs: T) requires !compare_(T, T)`,
    /// OPS-2's structural `==`, as its module and declaration.
    pub fn structural_equality(&self) -> Option<(usize, usize)> {
        structural_equality(self)
    }
}

impl Env<'_> {
    /// OPS-2, GEN-7 (I1), GEN-13: the instance decides a part's equality
    /// for a value argument such as `Tag<N>` or `Tag<N + 1>` just as for
    /// a type parameter or a pack member.
    pub(super) fn dependent_part(&self, ty: &Type) -> bool {
        ty.any_part(
            &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
            &|constant| {
                self.signature
                    .generics
                    .iter()
                    .any(|generic| constant.value.names_one_of(&[generic.at]))
            },
        )
    }
}

impl Typer<'_> {
    /// Where `(module, declaration)` is core's structural `eq_<T>` and
    /// `generics` gives it a whole type, record what `==` selects for
    /// the type of each of that type's parts (module docs).
    pub(in crate::values) fn note_parts(
        &mut self,
        (module, declaration): (usize, usize),
        generics: &[Argument],
    ) {
        let program = self.env.program;
        if structural_equality(program) != Some((module, declaration)) {
            return;
        }
        let [Argument::Type(ty)] = generics else {
            return;
        };
        if !whole(ty) {
            return;
        }
        let parts = parts(program, ty);
        if parts.iter().any(|part| self.env.dependent_part(part)) {
            // GEN-7 (I1), GEN-16: the equality of a part that names a
            // generic parameter is selected with the instance's arguments,
            // so each instance reads this answer again, to record and
            // check the parts it then has.
            program.defer_body_to_instances(
                self.env.declaration.typing_owner(),
                crate::obligations::Entry::Select,
                self.env.declaration.at,
            );
        }
        for part in parts {
            self.note_equality(part);
        }
    }

    /// Record what `==` selects for two values of `ty` (OPS-2, OPS-12),
    /// once for `ty` and the test candidates in view (TST-1).
    pub(in crate::values) fn note_equality(&mut self, ty: Type) {
        let program = self.env.program;
        // GEN-7, GEN-16: a type that names a generic parameter has the
        // equality its declaration's requirements state; what answers
        // it is known, and recorded, where its instance is read.
        if !whole(&ty) || self.env.dependent_part(&ty) {
            return;
        }
        let Some(complement) = complement(program) else {
            return;
        };
        let scope = self.env.test_candidates;
        {
            let mut recorded = program.equalities.borrow_mut();
            if recorded
                .iter()
                .any(|equality| equality.ty == ty && equality.test_candidates == scope)
            {
                return;
            }
            // Recorded before it is answered, so that a part met again
            // on the way is not answered a second time.
            recorded.push(Equality {
                ty: ty.clone(),
                test_candidates: scope,
                answer: Answer::Unread,
                past_size: false,
            });
        }
        let failures = crate::declared::size_failures();
        let answer = self
            .answers(complement.0, complement.1, &[Argument::Type(ty.clone())])
            .into_iter()
            .next()
            .unwrap_or(Answer::Unread);
        if let Some(equality) = program
            .equalities
            .borrow_mut()
            .iter_mut()
            .find(|equality| equality.ty == ty && equality.test_candidates == scope)
        {
            equality.answer = answer;
            equality.past_size = crate::declared::size_failures() > failures;
        }
    }

    /// OPS-2, GEN-7: reports the errors of the one failed callback trial
    /// of a call, and records once the parts among them as the
    /// declaration's reports, which the trial's `take_back` dropped
    /// ([`Typer::take_back`]).
    pub(in crate::values) fn report_failure(&mut self, failure: super::candidates::Failure) {
        for part in failure.parts {
            self.env.program.record_reported_part(part);
        }
        for diagnostic in failure.diagnostics {
            self.results.diagnostics.emit(diagnostic);
        }
    }

    /// OPS-2, GEN-5: `==` of two values of `compared`, read at `at`,
    /// compares each part by what `==` selects for the part's type. A
    /// part, at any depth, for which no one candidate is selected, none
    /// or two that tie, is reported there, `operator.no_candidate`: the
    /// comparison has no equality for it.
    pub(in crate::values) fn check_parts(&mut self, compared: &Type, at: Location) {
        self.check_roots(std::slice::from_ref(compared), at);
    }

    /// [`Typer::check_parts`] of each type in `roots`, the types one call
    /// compares structurally, in one walk: a part two of them hold, as
    /// the `Grade` of `tuple<Grade, i64>` and of `tuple<Grade, Grade>`,
    /// is reported once, naming the first that holds it. A part, by its
    /// type, already reported at `at` is not reported again, as where a
    /// field loop reads its body for two fields of one type (CTRL-12,
    /// #1789); another type there is, a same-named one of another module
    /// included (UNIT-4).
    fn check_roots(&mut self, roots: &[Type], at: Location) {
        let program = self.env.program;
        // Shared across the roots: each type is walked once, and each
        // unselected part is found once.
        let mut walk = PartWalk::default();
        for compared in roots {
            let before = walk.found.len();
            self.unselected_parts(compared, &mut walk);
            for part in &walk.found[before..] {
                // GEN-7: a part the declaration reported at this site where
                // it was read is not reported again by each instance.
                let owner = self.env.declaration.typing_owner();
                let key = (owner, at, part.clone());
                let declaration = self.env.instance().is_empty();
                if !declaration && program.reported_parts.borrow().contains(&key) {
                    continue;
                }
                let report = part_report(program, compared, part, at);
                if self.part_reported(&report) {
                    continue;
                }
                if declaration {
                    program.record_reported_part(key);
                }
                self.results.diagnostics.emit(report);
            }
        }
        // GEN-13d: a declared equality that keeps reaching a new type is
        // rejected at the comparison that makes the first of them.
        if let Some(callee) = walk.past {
            super::requirements::past_part_nesting(at, callee, program, self.results.diagnostics);
        }
    }

    /// True where the sink holds a report of the part `report` reports,
    /// at its site, whatever type held it: of the part's type, as its
    /// related places and its note tell it ([`part_report`]).
    fn part_reported(&self, report: &Diagnostic) -> bool {
        let Some(clause) = report
            .message
            .split_once(" compares ")
            .map(|(_, clause)| clause)
        else {
            return false;
        };
        self.results.diagnostics.as_slice().iter().any(|other| {
            other.primary == report.primary
                && is_part_report(other)
                && other.related == report.related
                && other.notes == report.notes
                && other.message.ends_with(clause)
        })
    }

    /// Where `(module, declaration)` is core's structural `eq_<T>`, with
    /// a whole `T` in `generics`, check its parts ([`Typer::check_parts`]).
    /// Where it is another candidate, as core's `ne_<T>` (OPS-12) or a
    /// program's `same<T>(a: T, b: T) requires eq_(T, T) -> bool`, check
    /// the structural `eq_<T>` that answers its `requirements`, at any
    /// depth: that comparison is made for this call, which is where its
    /// types are known (OPS-2, GEN-5, GEN-16). A candidate with
    /// `type_packs` has its requirements answered with them, those it
    /// states of every pack member included (GEN-10,
    /// [`Typer::pack_answers`]).
    pub(in crate::values) fn check_structural(
        &mut self,
        (module, declaration): (usize, usize),
        (generics, type_packs): (&[Argument], &[TypePackArgument]),
        requirements: &[Answer],
        at: Location,
    ) {
        let program = self.env.program;
        if structural_equality(program) == Some((module, declaration)) {
            if let [Argument::Type(ty)] = generics
                && whole(ty)
            {
                self.check_parts(ty, at);
            }
        } else if type_packs.is_empty() {
            self.check_answers(requirements, at);
        } else {
            let answers = self.pack_answers((module, declaration), generics, type_packs);
            self.check_answers(&answers, at);
        }
    }

    /// True where a structural `==` answers one of `answers`, at any
    /// depth: a call with them compares some type part by part.
    pub(in crate::values) fn compares_structurally(&mut self, answers: &[Answer]) -> bool {
        !self.structural_roots(answers).is_empty()
    }

    /// [`Typer::check_structural`] of each candidate in `answers`, the
    /// answers of a call's requirements, at the call `at`, in one walk
    /// ([`Typer::check_roots`]): a part that two requirements' answers
    /// reach, through one compared type, as `eq_(U, U)` and a
    /// `judge(U, U)` that requires it again, or through two, as
    /// `eq_(A, A)` and `eq_(B, B)`, is reported once.
    pub(in crate::values) fn check_answers(&mut self, answers: &[Answer], at: Location) {
        let roots = self.structural_roots(answers);
        self.check_roots(&roots, at);
    }

    /// The parts of `compared`, at any depth, whose `==` selects no one
    /// candidate, each once, in `walk.found`. `walk.seen` holds the types
    /// already looked at: each is looked at once, however many places hold
    /// it, and a type that holds itself ends the walk. A part's declared
    /// equality reaches the parts of each structural `==` that answers its
    /// requirements, a type pack's members' included
    /// ([`Typer::structural_roots`]). GEN-13d: one declared equality is
    /// walked into no more than [`REQUIRING`] times at once, as a
    /// requirement is tested, and none [`GROWING`] times over through a
    /// part each heavier than the last, nor through one heavier than a
    /// type may be (`declared::WEIGHT`), nor to a part whose answer met
    /// that bound: past it, as where each type it
    /// reaches is a new and larger one, `walk.past` names it and the whole
    /// walk ends, before a type that doubles at each step is built.
    ///
    /// [`REQUIRING`]: super::requirement_solver::REQUIRING
    fn unselected_parts(&mut self, compared: &Type, walk: &mut PartWalk) {
        if walk.past.is_some() || walk.seen.contains(compared) {
            return;
        }
        walk.seen.push(compared.clone());
        let program = self.env.program;
        for part in parts(program, compared) {
            if self.env.dependent_part(&part) {
                // Judged where the instance is read (GEN-7, GEN-16).
                continue;
            }
            match part_equality(program, &part, self.env.test_candidates) {
                // GEN-13d: a part reached through a declared equality whose
                // answer met the weight bound is past what is followed, not
                // one no candidate takes: the equality that reached it
                // keeps growing.
                PartEquality::Unselected
                    if !walk.active.is_empty()
                        && program.equality_past_size(&part, self.env.test_candidates) =>
                {
                    walk.past = walk.active.last().map(|(callee, _)| *callee);
                    return;
                }
                PartEquality::Unselected if whole(&part) && !walk.found.contains(&part) => {
                    walk.found.push(part);
                }
                PartEquality::Structural => self.unselected_parts(&part, walk),
                // GEN-16: a declared equality's requirements may be answered
                // by the structural `==` of another type, whose parts this
                // comparison compares as well: those it states of a type
                // pack's members too (GEN-10).
                PartEquality::Declared(Answer::Candidate {
                    module,
                    declaration,
                    generics,
                    type_packs,
                    requirements,
                    ..
                }) => {
                    let callee = (module, declaration);
                    let weight = crate::declared::weight(&part);
                    if walk.keeps_growing(callee, weight) {
                        walk.past = Some(callee);
                        return;
                    }
                    let answers = if type_packs.is_empty() {
                        requirements
                    } else {
                        self.pack_answers(callee, &generics, &type_packs)
                    };
                    walk.active.push((callee, weight));
                    for compared in self.structural_roots(&answers) {
                        self.unselected_parts(&compared, walk);
                    }
                    walk.active.pop();
                }
                _ => {}
            }
        }
    }

    /// The types `T` of each structural `eq_<T>` among `answers` and the
    /// answers of their candidates' requirements, at any depth
    /// ([`structural_answers`]). A candidate with a type pack has its
    /// requirements answered with the pack here, for this check alone,
    /// those over the pack's members included ([`Typer::pack_answers`]).
    /// GEN-13: a candidate met again on the way, with the same arguments,
    /// ends the walk there, and one declaration is walked into no more
    /// than [`REQUIRING`] times at once, as a requirement is tested.
    ///
    /// [`REQUIRING`]: super::requirement_solver::REQUIRING
    fn structural_roots(&mut self, answers: &[Answer]) -> Vec<Type> {
        let mut found = Vec::new();
        self.walk_structural(answers, &mut Vec::new(), &mut found);
        found
    }

    /// One level of [`Typer::structural_roots`]: `walking` holds each
    /// candidate the walk is within.
    fn walk_structural(
        &mut self,
        answers: &[Answer],
        walking: &mut Vec<WalkedCandidate>,
        found: &mut Vec<Type>,
    ) {
        let program = self.env.program;
        for answer in answers {
            let Answer::Candidate {
                module,
                declaration,
                generics,
                type_packs,
                requirements,
                ..
            } = answer
            else {
                continue;
            };
            let callee = (*module, *declaration);
            if structural_equality(program) == Some(callee) {
                found.extend(structural_answers(program, std::slice::from_ref(answer)));
                continue;
            }
            let instances = walking.iter().filter(|walked| walked.0 == callee).count();
            if instances >= super::requirement_solver::REQUIRING
                || walking.iter().any(|walked| {
                    walked.0 == callee && walked.1 == *generics && walked.2 == *type_packs
                })
            {
                continue;
            }
            walking.push((callee, generics.clone(), type_packs.clone()));
            if type_packs.is_empty() {
                self.walk_structural(requirements, walking, found);
            } else {
                let answered = self.pack_answers(callee, generics, type_packs);
                self.walk_structural(&answered, walking, found);
            }
            walking.pop();
        }
    }
}

/// What [`Typer::unselected_parts`] carries through one walk of the
/// parts of the types one call compares.
#[derive(Default)]
struct PartWalk {
    /// The types already looked at, each looked at once.
    seen: Vec<Type>,
    /// The parts found with no one `==`, each once.
    found: Vec<Type>,
    /// The declared equalities the walk is within, each as its declaration
    /// and the weight of the part that reached it (GEN-13d).
    active: Vec<((usize, usize), usize)>,
    /// The declared equality the walk went past the bound in, if any.
    past: Option<(usize, usize)>,
}

/// How many declared parts of one equality, each heavier than the last,
/// the walk follows before it takes the types to grow without end
/// (GEN-13d): a type that is reached again smaller ends the walk where it
/// repeats, so only one that keeps growing goes on.
pub(super) const GROWING: usize = 8;

impl PartWalk {
    /// True where reaching `callee` through a part of `weight` is past a
    /// bound (GEN-13d): the part is heavier than a type may be, `callee`
    /// is walked into [`REQUIRING`] times at once, or the last
    /// [`GROWING`] parts that reached it, this one included, each weighed
    /// more than the one before.
    ///
    /// [`REQUIRING`]: super::requirement_solver::REQUIRING
    fn keeps_growing(&self, callee: (usize, usize), weight: usize) -> bool {
        let reached: Vec<usize> = self
            .active
            .iter()
            .filter(|(active, _)| *active == callee)
            .map(|(_, weight)| *weight)
            .collect();
        let recent = &reached[reached.len().saturating_sub(GROWING - 1)..];
        weight > crate::declared::WEIGHT
            || reached.len() >= super::requirement_solver::REQUIRING
            || (recent.len() == GROWING - 1
                && recent.iter().chain([&weight]).is_sorted_by(|a, b| a < b))
    }
}

/// A candidate [`Typer::walk_structural`] is within, by its declaration,
/// generic arguments and type packs.
type WalkedCandidate = ((usize, usize), Vec<Argument>, Vec<TypePackArgument>);

/// The rules cited by the report of a part with no one `==`
/// ([`Typer::check_parts`]).
const PART_RULE: &str = "OPS-2, GEN-5";

/// The report that `==` of `compared`, at `at`, compares `part` by an
/// `==` that selects no one candidate. Two types can be shown alike, as
/// `Grade` of two modules (UNIT-4): the report names, as related
/// places, the declaration of each named type in `part`, and, where two
/// named types in it are shown alike, notes `part` with each named type
/// written with its module's path, so that it is told by its type, by a
/// reader and by [`Typer::part_reported`].
fn part_report(program: &Program, compared: &Type, part: &Type, at: Location) -> Diagnostic {
    let mut report = error(
        Category::Operator,
        codes::OPERATOR_NO_CANDIDATE,
        at,
        format!(
            "`==` of `{compared}` compares its part of `{part}` by `==`, which selects no one candidate"
        ),
        PART_RULE,
    );
    // `any_part` takes a shared closure: the `RefCell` lets it collect.
    let named = std::cell::RefCell::new(Vec::new());
    part.any_part(
        &|ty| {
            if let Type::Named {
                name,
                module,
                declaration,
                ..
            } = ty
            {
                let mut named = named.borrow_mut();
                if !named
                    .iter()
                    .any(|(m, d, _)| (m, d) == (module, declaration))
                {
                    named.push((*module, *declaration, name.clone()));
                }
            }
            false
        },
        &|_| false,
    );
    let named = named.into_inner();
    for (module, declaration, name) in &named {
        let declared = program.modules[*module].declarations[*declaration].at;
        report = report.with_related(declared, format!("`{name}` is declared here"));
    }
    let alike = named
        .iter()
        .enumerate()
        .any(|(index, (_, _, name))| named[..index].iter().any(|(_, _, other)| other == name));
    if alike {
        let mut qualified = part.clone();
        qualify(program, &mut qualified);
        report = report.with_note(format!("the part's type is `{qualified}`"));
    }
    report
}

/// Writes each named type in `ty`, at any depth, with its module's path,
/// and its test's where it is a test's (UNIT-4, TST-1), as
/// [`part_report`] notes a part: `first::Grade`.
fn qualify(program: &Program, ty: &mut Type) {
    let inner = |ty: &mut Type| qualify(program, ty);
    match ty {
        Type::Named {
            name,
            module,
            declaration,
            arguments,
            ..
        } => {
            let unit = &program.modules[*module];
            let owner = unit.declarations[*declaration].test_owner;
            *name = unit.qualified_declaration_name(name, owner);
            for argument in arguments {
                if let Argument::Type(argument) = argument {
                    inner(argument);
                }
            }
        }
        Type::Tuple(elements) => elements.iter_mut().for_each(inner),
        Type::List { element: one, .. }
        | Type::Set(one)
        | Type::Endpoint(one)
        | Type::Atomic(one)
        | Type::Delta(one)
        | Type::Trace { cell: one, .. }
        | Type::Nullable(one)
        | Type::StripNull(one)
        | Type::RollingWindow { value: one, .. } => inner(one),
        Type::Dict { key, value } => {
            inner(key);
            inner(value);
        }
        Type::Result { value, error } => {
            inner(value);
            inner(error);
        }
        // A function's type is not compared part by part.
        _ => {}
    }
}

/// True where `report` is the report of a part with no one `==`
/// ([`Typer::check_parts`]), not another rejection.
pub(in crate::values) fn is_part_report(report: &Diagnostic) -> bool {
    report.code == hgl_diagnostics::Code::Catalogued(codes::OPERATOR_NO_CANDIDATE)
        && report.rule == Some(PART_RULE)
}

/// The types `T` of each structural `eq_<T>` among `answers` and the
/// answers of their candidates' requirements, at any depth.
fn structural_answers(program: &Program, answers: &[Answer]) -> Vec<Type> {
    let mut found = Vec::new();
    for answer in answers {
        let Answer::Candidate {
            module,
            declaration,
            generics,
            requirements,
            ..
        } = answer
        else {
            continue;
        };
        if structural_equality(program) == Some((*module, *declaration)) {
            if let [Argument::Type(ty)] = generics.as_slice()
                && whole(ty)
            {
                found.push(ty.clone());
            }
        } else {
            found.extend(structural_answers(program, requirements));
        }
    }
    found
}

/// How `==` compares two values of the part's type `ty` (OPS-2), as
/// recorded with `scope`'s test candidates in view: [`PartEquality`].
pub(crate) fn part_equality(
    program: &Program,
    ty: &Type,
    scope: Option<TestCandidateScope>,
) -> PartEquality {
    let Some(answer) = program.equality(ty, scope) else {
        return PartEquality::Unselected;
    };
    let Answer::Candidate {
        module,
        declaration,
        requirements,
        ..
    } = &answer
    else {
        return PartEquality::Unselected;
    };
    if structural_equality(program) == Some((*module, *declaration)) {
        PartEquality::Structural
    } else if of_core(program, *module, requirements) {
        PartEquality::Plain
    } else {
        PartEquality::Declared(answer)
    }
}

/// True where the candidate is core's, and so is each that answers its
/// requirements.
pub(in crate::values) fn of_core(
    program: &Program,
    module: usize,
    requirements: &[Answer],
) -> bool {
    Some(module) == program.core()
        && requirements.iter().all(|answer| match answer {
            Answer::Candidate {
                module,
                requirements,
                ..
            } => of_core(program, *module, requirements),
            Answer::Stated(_) | Answer::Unread => true,
        })
}

/// The call of the part's equality `answer` for two values of `ty`
/// ([`Program::part_call`]): of the candidate a program declares, or of
/// the `compare_` that core's default `==` reads (OPS-12).
pub(crate) fn part_call(
    program: &Program,
    answer: &Answer,
    ty: &Type,
    scope: Option<TestCandidateScope>,
    at: Location,
) -> Option<Expr> {
    let Answer::Candidate {
        module,
        requirements,
        ..
    } = answer
    else {
        return None;
    };
    let called = if Some(*module) == program.core() {
        match requirements.as_slice() {
            [compare @ Answer::Candidate { .. }] => compare,
            _ => return None,
        }
    } else {
        answer
    };
    let Answer::Candidate {
        operator,
        module,
        declaration,
        generics,
        type_packs,
        requirements,
    } = called
    else {
        return None;
    };
    // The two values compared, read where the comparison is.
    let value = || Expr {
        kind: ExprKind::Unread,
        ty: ty.clone(),
        at,
        category: ValueCategory::Value,
        widened: false,
    };
    let (lhs, rhs) = (value(), value());
    let argument = |position: usize, value: Expr| hir::Argument {
        parameter: Some(position),
        pack: None,
        value,
    };
    Some(Expr {
        kind: ExprKind::Call {
            callee: Callee::Candidate {
                operator: *operator,
                operator_generics: Vec::new(),
                operator_type_packs: Vec::new(),
                module: *module,
                declaration: *declaration,
                generics: generics.clone(),
                type_packs: type_packs.clone(),
                requirements: requirements.clone(),
                test_candidates: scope,
            },
            arguments: vec![argument(0, lhs), argument(1, rhs)],
            form: Form::Named,
            text: None,
            braced: Vec::new(),
            lifted: false,
        },
        ty: Type::Unknown,
        at,
        category: ValueCategory::Value,
        widened: false,
    })
}

/// The calls of each declared equality that `==` of two values of `ty`
/// reaches through its parts ([`Program::part_calls`]).
pub(crate) fn part_calls(
    program: &Program,
    ty: &Type,
    scope: Option<TestCandidateScope>,
    at: Location,
) -> Vec<Expr> {
    // `seen` holds the types already walked, each walked once.
    fn walk(
        program: &Program,
        ty: &Type,
        (scope, at): (Option<TestCandidateScope>, Location),
        seen: &mut Vec<Type>,
        found: &mut Vec<Expr>,
    ) {
        if seen.contains(ty) {
            return;
        }
        seen.push(ty.clone());
        for part in parts(program, ty) {
            match part_equality(program, &part, scope) {
                PartEquality::Declared(answer) if !seen.contains(&part) => {
                    seen.push(part.clone());
                    found.extend(part_call(program, &answer, &part, scope, at));
                }
                PartEquality::Structural => walk(program, &part, (scope, at), seen, found),
                PartEquality::Declared(_) | PartEquality::Plain | PartEquality::Unselected => {}
            }
        }
    }
    let mut found = Vec::new();
    walk(program, ty, (scope, at), &mut Vec::new(), &mut found);
    found
}

/// The parts of a value of `ty` that core's structural `==` compares,
/// each by its own type's `==` (OPS-2): a tuple's positions, a
/// nullable's payload, a result's value and error (ERR-2), a list's
/// element, a dictionary's value and a concrete struct's fields. A set's members are its keys, and a value
/// typed as an abstract struct is compared by core's `compare_`
/// (OPS-14): neither has parts here.
pub(crate) fn parts(program: &Program, ty: &Type) -> Vec<Type> {
    match ty {
        Type::Tuple(positions) => positions.clone(),
        Type::Nullable(payload) => vec![(**payload).clone()],
        Type::Result { value, error } => vec![(**value).clone(), (**error).clone()],
        Type::List { element, .. } => vec![(**element).clone()],
        Type::Dict { value, .. } => vec![(**value).clone()],
        Type::Named {
            module,
            declaration,
            ..
        } if !abstract_struct(program, (*module, *declaration)) => {
            program.field_types(ty).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// True where the struct `(module, declaration)` is one another inherits
/// from: an abstract struct (TYPE-6).
fn abstract_struct(program: &Program, (module, declaration): (usize, usize)) -> bool {
    program.modules.iter().any(|unit| {
        unit.details.iter().any(|detail| {
            matches!(detail, Detail::Struct(read) if read.parents.iter().any(|parent| matches!(
                parent,
                Type::Named { module: m, declaration: d, .. } if *m == module && *d == declaration
            )))
        })
    })
}

/// Core's native `eq_<T>(lhs: T, rhs: T) requires !compare_(T, T)`: the
/// structural `==` of OPS-2.
pub(crate) fn structural_equality(program: &Program) -> Option<(usize, usize)> {
    core_candidate(program, "eq_", |kind| {
        matches!(kind, DeclarationKind::NativeCandidate(Role::Value, _))
    })
}

/// Core's `ne_<T>(lhs: T, rhs: T) requires eq_(T, T) -> bool` (OPS-12).
fn complement(program: &Program) -> Option<(usize, usize)> {
    core_candidate(program, "ne_", |kind| {
        matches!(kind, DeclarationKind::Implementation(Role::Value, _))
    })
}

/// Core's candidate named `name`, of a kind `kind` admits, with one
/// generic parameter.
fn core_candidate(
    program: &Program,
    name: &str,
    kind: impl Fn(DeclarationKind) -> bool,
) -> Option<(usize, usize)> {
    let core = program.core()?;
    let unit = &program.modules[core];
    unit.declarations
        .iter()
        .enumerate()
        .find(|(index, declared)| {
            declared.name == name
                && kind(declared.kind)
                && matches!(
                    unit.details.get(*index),
                    Some(Detail::Callable(signature)) if signature.generics.len() == 1
                )
        })
        .map(|(index, _)| (core, index))
}
