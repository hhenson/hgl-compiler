//! Writes core's structural `==` of a value whose part has an equality
//! the program declares, part by part, as C++. Part of the transpiler,
//! the last stage.
//!
//! OPS-2: "Two lists, and two tuples, are equal when they are of one
//! length and each position is equal; two dictionaries when they have
//! the same keys and each value is equal ... A field, a position, and a
//! value is equal as `==` of its own type has it, at every depth: by the
//! candidate selected for that type". C++'s `==` of a tuple, an
//! optional, a vector, a map and a struct the target writes compares
//! each part by the part's C++ `==`, which is not a candidate a program
//! declares. So where a part's type has one, the analyser's record of
//! what `==` selects for it ([`Program::equality`]) says what to call, and
//! the comparison is written here as a lambda over the two values:
//!
//! ```text
//! (Grade, i64)       [](const auto& lhs_0, const auto& rhs_0) -> bool {
//!                        return (eq_..Grade..(::std::get<0>(lhs_0), ::std::get<0>(rhs_0))
//!                            && (::std::get<1>(lhs_0) == ::std::get<1>(rhs_0))); }
//! ```
//!
//! Where no part at any depth has one, C++'s `==` is OPS-2's, and the
//! comparison is written as before.

use hgl_analyser::hir::Answer;
use hgl_analyser::{DeclarationKind, Detail, Program, Role, TestCandidateScope, Type};
use hgl_diagnostics::Location;

use super::Emitter;
use super::names;
use super::reasons;

/// How `==` of two values of a part's type is written.
enum Part {
    /// C++'s `==`: a candidate of core's, and none the program declares,
    /// is selected for the type.
    Plain,
    /// Core's structural `==` again: part by part.
    Structural,
    /// A candidate the program declares, or core's default `==` over a
    /// `compare_` the program declares (OPS-12).
    Declared(Answer),
}

/// What [`Emitter::structural_equality`] writes.
pub(super) enum Written {
    /// No part has an equality the program declares: C++'s `==` is
    /// OPS-2's, and the caller writes it.
    Same,
    /// The lambda that compares two values.
    Lambda(String),
    /// The comparison is not written; the reason has been reported.
    Refused,
}

impl Emitter<'_> {
    /// Core's structural `==` of two values of `ty`, where a part of
    /// `ty` at some depth has an equality the program declares
    /// (module docs), as a lambda of the two; `scope` is the test
    /// candidates in view (TST-1), and `at` the comparison.
    pub(super) fn structural_equality(
        &mut self,
        ty: &Type,
        scope: Option<TestCandidateScope>,
        at: Location,
    ) -> Written {
        if !self.declares_part(ty, scope, &mut Vec::new()) {
            return Written::Same;
        }
        match self.by_parts(ty, ("lhs_0", "rhs_0"), (scope, at), &mut Vec::new()) {
            Some(body) => Written::Lambda(lambda(&body)),
            None => Written::Refused,
        }
    }

    /// `left == right` where one is a `T?` and the other a `T` or a `T?`
    /// (TYPE-14, OPS-2): equal where both are null or both hold equal
    /// values, the payloads compared by what `==` selects for `T`. A
    /// lambda of the two where `T`'s `==` is, or reaches, one the program
    /// declares; [`Written::Same`] where C++'s comparison of optionals is
    /// OPS-2's.
    pub(super) fn nullable_structural_equality(
        &mut self,
        (left, right): (&Type, &Type),
        payload: &Type,
        at: Location,
    ) -> Written {
        let scope = None;
        let needed = match self.part(payload, scope) {
            Part::Plain => false,
            Part::Structural => self.declares_part(payload, scope, &mut Vec::new()),
            Part::Declared(_) => true,
        };
        if !needed {
            return Written::Same;
        }
        let nullable = |ty: &Type| matches!(ty, Type::Nullable(_));
        let body = match (nullable(left), nullable(right)) {
            (true, true) => self.by_parts(
                &Type::Nullable(Box::new(payload.clone())),
                ("lhs_0", "rhs_0"),
                (scope, at),
                &mut Vec::new(),
            ),
            (true, false) => self
                .part_equal(payload, ("(*lhs_0)", "rhs_0"), (scope, at), &mut Vec::new())
                .map(|equal| format!("(lhs_0.has_value() && {equal})")),
            _ => self
                .part_equal(payload, ("lhs_0", "(*rhs_0)"), (scope, at), &mut Vec::new())
                .map(|equal| format!("(rhs_0.has_value() && {equal})")),
        };
        match body {
            Some(body) => Written::Lambda(lambda(&body)),
            None => Written::Refused,
        }
    }

    /// What `==` selects for two values of the part's type `ty`, as the
    /// analyser recorded it.
    fn part(&self, ty: &Type, scope: Option<TestCandidateScope>) -> Part {
        let program = self.program;
        let Some(answer) = program.equality(ty, scope) else {
            return Part::Plain;
        };
        let Answer::Candidate {
            module,
            declaration,
            requirements,
            ..
        } = &answer
        else {
            return Part::Plain;
        };
        if program.structural_equality() == Some((*module, *declaration)) {
            Part::Structural
        } else if of_core(program, *module, requirements) {
            Part::Plain
        } else {
            Part::Declared(answer)
        }
    }

    /// True where a part of `ty`, at any depth, has an equality the
    /// program declares. `open` holds the types whose parts are being
    /// looked at, so that a type that holds itself ends the walk.
    fn declares_part(
        &self,
        ty: &Type,
        scope: Option<TestCandidateScope>,
        open: &mut Vec<Type>,
    ) -> bool {
        if open.contains(ty) {
            return false;
        }
        open.push(ty.clone());
        let found =
            self.program
                .equality_parts(ty)
                .iter()
                .any(|part| match self.part(part, scope) {
                    Part::Plain => false,
                    Part::Structural => self.declares_part(part, scope, open),
                    Part::Declared(_) => true,
                });
        open.pop();
        found
    }

    /// `==` of the values `left` and `right` of the part's type `ty`, as
    /// C++: by the candidate its type selects (OPS-2).
    fn part_equal(
        &mut self,
        ty: &Type,
        (left, right): (&str, &str),
        (scope, at): (Option<TestCandidateScope>, Location),
        open: &mut Vec<Type>,
    ) -> Option<String> {
        match self.part(ty, scope) {
            Part::Structural if self.declares_part(ty, scope, &mut Vec::new()) => {
                self.by_parts(ty, (left, right), (scope, at), open)
            }
            Part::Plain | Part::Structural => Some(format!("({left} == {right})")),
            Part::Declared(answer) => self.declared_call(&answer, (left, right), at),
        }
    }

    /// Core's structural `==` of `left` and `right`, values of `ty`, part
    /// by part (OPS-2). `None` where it is not written, reported at `at`:
    /// a type that holds itself.
    fn by_parts(
        &mut self,
        ty: &Type,
        (left, right): (&str, &str),
        (scope, at): (Option<TestCandidateScope>, Location),
        open: &mut Vec<Type>,
    ) -> Option<String> {
        if open.contains(ty) {
            self.refuse(at, reasons::with(&reasons::RECURSIVE_EQUALITY, &[ty]));
            return None;
        }
        open.push(ty.clone());
        let depth = open.len();
        let both = |left: String, right: String| (left, right);
        let written = match ty {
            Type::Tuple(positions) => {
                let mut each = Vec::new();
                for (index, position) in positions.iter().enumerate() {
                    let (left, right) = both(
                        format!("::std::get<{index}>({left})"),
                        format!("::std::get<{index}>({right})"),
                    );
                    each.push(self.part_equal(position, (&left, &right), (scope, at), open)?);
                }
                all(&each)
            }
            // TYPE-14: both null, or both hold equal values.
            Type::Nullable(payload) => {
                let (held_left, held_right) = both(format!("(*({left}))"), format!("(*({right}))"));
                let equal =
                    self.part_equal(payload, (&held_left, &held_right), (scope, at), open)?;
                format!(
                    "(({left}).has_value() ? (({right}).has_value() && {equal}) : !({right}).has_value())"
                )
            }
            // Of one length, each position equal.
            Type::List { element, .. } => {
                let (each_left, each_right) = both(format!("lhs_{depth}"), format!("rhs_{depth}"));
                let equal =
                    self.part_equal(element, (&each_left, &each_right), (scope, at), open)?;
                format!(
                    "::std::ranges::equal({left}, {right}, [](const auto& {each_left}, const auto& {each_right}) {{ return {equal}; }})"
                )
            }
            // The same keys, each value equal.
            Type::Dict { value, .. } => {
                let entry = format!("entry_{depth}");
                let found = format!("found_{depth}");
                let (held_left, held_right) =
                    both(format!("{entry}.second"), format!("{found}->second"));
                let equal = self.part_equal(value, (&held_left, &held_right), (scope, at), open)?;
                format!(
                    "(({left}).size() == ({right}).size() && ::std::ranges::all_of({left}, [&](const auto& {entry}) {{ const auto {found} = ({right}).find({entry}.first); return {found} != ({right}).end() && {equal}; }}))"
                )
            }
            // Each field equal.
            Type::Named { .. } => {
                let fields = hgl_analyser::call_inputs::fields_of(self.program, ty)?;
                let mut each = Vec::new();
                for (member, field) in fields {
                    let name = names::identifier(&member.name);
                    let (left, right) =
                        both(format!("({left}).{name}"), format!("({right}).{name}"));
                    each.push(self.part_equal(&field, (&left, &right), (scope, at), open)?);
                }
                all(&each)
            }
            _ => format!("({left} == {right})"),
        };
        open.pop();
        Some(written)
    }

    /// A call of the candidate `answer` that `==` selects for a part's
    /// type, with `left` and `right`. `None` where the target does not
    /// write it, reported at `at`: a generic candidate, which would need
    /// an instance of its own, or one with options.
    fn declared_call(
        &mut self,
        answer: &Answer,
        (left, right): (&str, &str),
        at: Location,
    ) -> Option<String> {
        let program = self.program;
        let Answer::Candidate {
            module,
            declaration,
            generics,
            requirements,
            ..
        } = answer
        else {
            return None;
        };
        if Some(*module) == program.core() {
            // OPS-12: core's default `==` "reads the outcome" of the
            // `compare_` it requires, here one the program declares.
            let [
                Answer::Candidate {
                    module: compared_in,
                    declaration: compare,
                    generics: compare_generics,
                    ..
                },
            ] = requirements.as_slice()
            else {
                return self.declined_part(*module, *declaration, at);
            };
            let called = self.part_candidate(*compared_in, *compare, compare_generics, at)?;
            return Some(format!(
                "({called}({left}, {right}) == ::hglrt::CmpResult::equivalent)"
            ));
        }
        let called = self.part_candidate(*module, *declaration, generics, at)?;
        Some(format!("{called}({left}, {right})"))
    }

    /// The C++ name of the value candidate `(module, declaration)` of
    /// the program, which takes two values and nothing more, where it has
    /// no generic parameters and so is written once. `None` for any other,
    /// reported at `at`.
    fn part_candidate(
        &mut self,
        module: usize,
        declaration: usize,
        generics: &[hgl_analyser::Argument],
        at: Location,
    ) -> Option<String> {
        let program = self.program;
        let declared = &program.modules[module].declarations[declaration];
        let two = matches!(
            program.modules[module].details.get(declaration),
            Some(Detail::Callable(signature)) if signature.parameters.len() == 2
        );
        if !generics.is_empty()
            || !two
            || !matches!(
                declared.kind,
                DeclarationKind::Implementation(Role::Value, _)
            )
        {
            return self.declined_part(module, declaration, at);
        }
        self.piece.reach.uses.insert((module, declaration, None));
        Some(names::function(program, module, declaration, None))
    }

    /// Reports that the part's equality `(module, declaration)` is not
    /// written yet.
    fn declined_part(&mut self, module: usize, declaration: usize, at: Location) -> Option<String> {
        let name = &self.program.modules[module].declarations[declaration].name;
        self.refuse(at, reasons::with(&reasons::PART_EQUALITY, &[name]));
        None
    }
}

/// True where the candidate is core's, and so is each that answers its
/// requirements: C++'s `==` of the type is what it selects.
fn of_core(program: &Program, module: usize, requirements: &[Answer]) -> bool {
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

/// The comparisons `each`, all of which hold.
fn all(each: &[String]) -> String {
    if each.is_empty() {
        "true".to_string()
    } else {
        format!("({})", each.join(" && "))
    }
}

/// A lambda of two values, `lhs_0` and `rhs_0`, that gives `body`.
fn lambda(body: &str) -> String {
    format!("[](const auto& lhs_0, const auto& rhs_0) -> bool {{ return {body}; }}")
}
