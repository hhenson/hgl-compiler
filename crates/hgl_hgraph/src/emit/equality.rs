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
//!                        const auto equal_0 = [&](const auto& lhs, const auto& rhs) -> bool {
//!                            return (eq_..Grade..(::std::get<0>(lhs), ::std::get<0>(rhs))
//!                                && (::std::get<1>(lhs) == ::std::get<1>(rhs))); };
//!                        return equal_0(lhs_0, rhs_0); }
//! ```
//!
//! Each type compared part by part has one helper lambda, defined once
//! before the comparison and called wherever a value of that type is a
//! part, so a type met at many places is written once.
//!
//! Where no part at any depth has one, C++'s `==` is OPS-2's, and the
//! comparison is written as before.
//!
//! The order of two values of an abstract struct (OPS-14) is the library's
//! `compare__S_S`, which sees the struct each holds as the program runs. The
//! program's own `compare_` or `==` for a type it can reach is given to it,
//! by that type ([`Emitter::parent_order`]).

use std::collections::{BTreeMap, BTreeSet};

use hgl_analyser::PartEqualities;
use hgl_analyser::hir::{Answer, Callee, Expr, ExprKind};
use hgl_analyser::{
    DeclarationKind, Detail, NamedKind, PartEquality, PartOrdering, Program, Role,
    TestCandidateScope, Type,
};
use hgl_diagnostics::Location;
use hgl_lower::pieces::Used;

use super::Emitter;
use super::names;
use super::reasons;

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

/// One comparison being written: the test candidates in view (TST-1),
/// where it is, and what has been found and written for it so far.
struct Comparison {
    /// The test candidates in view.
    scope: Option<TestCandidateScope>,
    /// The comparison, where a refusal is reported.
    at: Location,
    /// Each type whose parts have been looked at, with whether a part
    /// of it, at any depth, has an equality the program declares.
    declares: Vec<(Type, bool)>,
    /// Each helper written: the type it compares, its name and its
    /// definition, a part's helper before the helper that calls it.
    helpers: Vec<(Type, String, String)>,
    /// The types whose helpers are being written.
    writing: Vec<Type>,
}

impl Comparison {
    fn new(scope: Option<TestCandidateScope>, at: Location) -> Self {
        Self {
            scope,
            at,
            declares: Vec::new(),
            helpers: Vec::new(),
            writing: Vec::new(),
        }
    }

    /// A lambda of two values, `lhs_0` and `rhs_0`, that defines the
    /// helpers and gives `body`.
    fn lambda(&self, body: &str) -> String {
        let helpers: String = self
            .helpers
            .iter()
            .map(|(_, _, definition)| format!("{definition} "))
            .collect();
        format!("[](const auto& lhs_0, const auto& rhs_0) -> bool {{ {helpers}return {body}; }}")
    }
}

impl Emitter<'_> {
    /// TYPE-5, TYPE-8, FN-17, FN-20, UNIT-8, TYPE-4: a callback, guard
    /// or applied default can construct a leaf absent from the enclosing
    /// body. Record it on the piece that builds the value or connection.
    /// TIME-9a.1: a graph can wire an `ordinary` value as a constant, also of
    /// a struct with no parameters (`struct_constants`).
    pub(super) fn note_constructed_leaf(&mut self, ty: &Type, ordinary: bool) {
        if let Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } = ty
            && let Detail::Struct(read) = &self.program.modules[*module].details[*declaration]
            && !read.parents.is_empty()
            && (ordinary || !read.generics.is_empty())
            && let Some(key) = ty.identity()
        {
            if ordinary {
                self.piece.constants.made(&key, ty);
            }
            if read.generics.is_empty() {
                return;
            }
            self.piece
                .constructed_leaves
                .entry(key)
                .or_insert_with(|| ty.clone());
        }
    }

    /// TYPE-8, OPS-2: a box erases the selection for its whole value
    /// and every part. Copying an existing box erases nothing further.
    pub(super) fn check_boxed_equality(&mut self, ty: &Type, at: Location) -> bool {
        *ty == Type::Scalar(hgl_analyser::Scalar::Any) || self.check_erased_equality(ty, at)
    }

    /// [`Self::check_boxed_equality`], asked of an `any` too: one that is
    /// compared, and not one that is copied.
    fn check_erased_equality(&mut self, ty: &Type, at: Location) -> bool {
        let view = View {
            scope: if self.program.modules[self.module].application || self.test.is_some() {
                self.candidate_scope
            } else {
                self.candidate_scope.or(self.equality.shared)
            },
            module: self.module,
            test: self.test,
            reached: None,
            constructed: &[],
        };
        if let Some(reason) = self.equality.box_refusal(ty, view) {
            self.report_unsupported(at, reason);
            return false;
        }
        self.piece.boxes.push((at, ty.clone()));
        true
    }

    /// GEN-8, TYPE-8: true where the analyser made this comparison of two
    /// boxes from a compile-time argument. Both operands then stand at the
    /// argument's one place, which two written operands never do. It carries
    /// no candidate view, as every caller of the instance shares it.
    pub(super) fn compares_argument_boxes(left: &Expr, right: &Expr) -> bool {
        let boxed = |ty: &Type| {
            *ty == Type::Scalar(hgl_analyser::Scalar::Any) || hgl_lower::types::is_nullable_any(ty)
        };
        left.at == right.at && boxed(&left.ty) && boxed(&right.ty)
    }

    /// OPS-2, TST-1, UNIT-14: whether such a comparison may be the box's own
    /// `==`: no candidate in view is declared for the type compared. That is
    /// `any` for two required boxes. Otherwise it is `any?`, whose payload is
    /// compared by the `==` of `any`. Each entry that reaches it asks again
    /// in its own view, as it does for a box.
    pub(super) fn check_argument_boxes(&mut self, left: &Expr, right: &Expr) -> bool {
        let any = Type::Scalar(hgl_analyser::Scalar::Any);
        let compared = if left.ty == any && right.ty == any {
            any
        } else {
            Type::Nullable(Box::new(any))
        };
        self.check_erased_equality(&compared, left.at)
    }
}

type Owner = (usize, usize);

/// TST-1, UNIT-14: candidates are shared by a module's tests, but a
/// named test's private structs belong to that test alone.
#[derive(Clone, Copy)]
pub(crate) struct View<'a> {
    /// Candidate selection for this entry.
    pub(crate) scope: Option<TestCandidateScope>,
    /// Module whose private types are visible.
    pub(crate) module: usize,
    /// Lexical test, absent for production.
    pub(crate) test: Option<usize>,
    /// Definitions selected by this entry, known during assembly.
    pub(crate) reached: Option<&'a BTreeSet<Used>>,
    /// Concrete constructors in the root and its selected definitions.
    pub(crate) constructed: &'a [&'a Type],
}

/// GEN-2, TST-1, UNIT-14: even a public generic leaf can have an
/// application known only to one test, application or specialization.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Origin {
    Shared,
    Application(usize),
    Test(usize, Option<usize>),
    Instance(Used),
}

impl Origin {
    fn visible(&self, view: View<'_>) -> bool {
        match self {
            Self::Shared => true,
            Self::Application(module) => *module == view.module,
            Self::Test(module, owner) => {
                *module == view.module
                    && view.test.is_some()
                    && (owner.is_none() || *owner == view.test)
            }
            Self::Instance(used) => view.reached.is_some_and(|reached| reached.contains(used)),
        }
    }
}

type Applications = BTreeMap<Origin, BTreeMap<String, Type>>;

/// TYPE-8: shared selection and layout information for all boxing sites.
pub(crate) struct Boxes<'a> {
    program: &'a Program,
    instances: &'a hgl_lower::instances::Instances,
    lookup: hgl_analyser::EqualityLookup<'a>,
    shared: Option<TestCandidateScope>,
    /// TYPE-3: abstract declarations, including those without known descendants.
    pub(super) parents: std::collections::HashSet<Owner>,
    applications: std::cell::OnceCell<Applications>,
}

impl<'a> Boxes<'a> {
    /// Build the layout index once, before emitting individual modules.
    pub(crate) fn new(lowered: &'a hgl_lower::Lowered<'_>) -> Self {
        let program = lowered.program;
        Self {
            program,
            instances: &lowered.instances,
            lookup: hgl_analyser::EqualityLookup::new(program),
            shared: TestCandidateScope::shared(program),
            parents: super::composites::abstract_structs(program),
            applications: Default::default(),
        }
    }

    /// GEN-8: only boxes that reached an abstract parent during emission
    /// can depend on leaves introduced by a selected definition. That
    /// walk initializes the index for the whole lowered program.
    pub(crate) fn needs_root_check(&self, written: &[super::Written]) -> bool {
        self.applications.get().is_some_and(|applications| {
            applications
                .keys()
                .any(|origin| matches!(origin, Origin::Instance(_)))
                || written.iter().any(|unit| {
                    unit.declarations
                        .iter()
                        .chain(unit.instances.iter().map(|(_, _, piece)| piece))
                        .any(|piece| !piece.constructed_leaves.is_empty())
                })
        })
    }

    /// TST-1, UNIT-14: replay the conversion in the calling entry's
    /// view. A test can introduce leaves even without a new candidate.
    pub(crate) fn refusal(
        &self,
        piece: &super::Piece,
        view: View<'_>,
    ) -> Option<hgl_diagnostics::Diagnostic> {
        piece.boxes.iter().find_map(|(at, ty)| {
            self.box_refusal(ty, view)
                .map(|reason| super::unsupported(*at, reason))
        })
    }

    fn box_refusal(&self, ty: &Type, view: View<'_>) -> Option<String> {
        let mut waiting = vec![(ty.clone(), hgl_analyser::EqualityPath::default())];
        let mut seen = Vec::new();
        while let Some((part, mut path)) = waiting.pop() {
            if seen.contains(&part) {
                continue;
            }
            if self.lookup.needs_equality_check(&part, view.scope) {
                // An `any` or an `any?` is never boxed whole: it is
                // compared (`check_argument_boxes`).
                if *ty == Type::Scalar(hgl_analyser::Scalar::Any)
                    || hgl_lower::types::is_nullable_any(ty)
                {
                    return Some(reasons::with(&reasons::COMPARED_BOXES, &[&part]).to_string());
                }
                return Some(reasons::with(&reasons::BOXED_EQUALITY, &[ty, &part]).to_string());
            }
            let children = if let Type::Named {
                module,
                declaration,
                ..
            } = &part
                && self.parents.contains(&(*module, *declaration))
            {
                // TYPE-6, GEN-13d: exact cycles end at seen. A different
                // application still needs all its descendants. Refuse if
                // growth prevents checking them, even on an implicit path.
                if !path.enter((*module, *declaration), &part) {
                    return Some(
                        reasons::with(&reasons::STORED_GENERIC_TYPE_LIMIT, &[]).to_string(),
                    );
                }
                self.leaves(&part, view)
            } else {
                boxed_parts(self.program, &part)
            };
            seen.push(part);
            waiting.extend(children.into_iter().map(|child| (child, path.clone())));
        }
        None
    }

    fn visible_name(&self, (module, declaration): Owner, view: View<'_>) -> bool {
        let declared = &self.program.modules[module].declarations[declaration];
        if declared.test_only {
            return Origin::Test(module, declared.test_owner).visible(view);
        }
        !self.program.modules[module].application || view.module == module
    }

    /// TST-1, GEN-13: a nested type argument or an enum member can
    /// name a private declaration even when the leaf itself is public.
    fn visible_type(&self, ty: &Type, view: View<'_>) -> bool {
        !ty.names_declaration(&|declared| !self.visible_name(declared, view))
    }

    /// TYPE-3: infer through every ancestor. Also include applications
    /// whose parameters are fixed only at use, absent from the parent.
    fn leaves(&self, parent: &Type, view: View<'_>) -> Vec<Type> {
        let applied = self.applications.get_or_init(|| self.struct_applications());
        let program = self.program;
        let mut leaves = Vec::new();
        for leaf in applied
            .iter()
            .filter(|(origin, _)| origin.visible(view))
            .flat_map(|(_, types)| types.values())
            .chain(view.constructed.iter().copied())
        {
            if let Type::Named {
                module,
                declaration,
                ..
            } = leaf
                && !self.parents.contains(&(*module, *declaration))
                && self.visible_type(leaf, view)
                && hgl_lower::types::inherits(program, leaf, parent)
            {
                leaves.push(leaf.clone());
            }
        }
        for (module, unit) in program.modules.iter().enumerate() {
            for (declaration, detail) in unit.details.iter().enumerate() {
                let owner = (module, declaration);
                if !matches!(detail, Detail::Struct(_))
                    || self.parents.contains(&owner)
                    || !self.visible_name(owner, view)
                {
                    continue;
                }
                for pattern in hgl_lower::types::ancestors(program, owner) {
                    if let Some(leaf) =
                        hgl_analyser::infer_struct_from_parent(program, owner, &pattern, parent)
                        && self.visible_type(&leaf, view)
                    {
                        leaves.push(leaf);
                    }
                }
            }
        }
        leaves
    }

    /// GEN-2, TYPE-3: a constructor may infer its arguments, or acquire
    /// them only in a generic function's instance.
    fn struct_applications(&self) -> Applications {
        let mut applications = Applications::new();
        let mut note = |origin: &Origin, ty: &Type| {
            hgl_lower::types::walk_types(ty, &mut |part| {
                if let Type::Named {
                    kind: NamedKind::Struct,
                    module,
                    declaration,
                    arguments,
                    ..
                } = part
                    && !arguments.is_empty()
                    && !self.parents.contains(&(*module, *declaration))
                    && let Some(key) = part.identity()
                {
                    applications
                        .entry(origin.clone())
                        .or_default()
                        .entry(key)
                        .or_insert_with(|| part.clone());
                }
            });
        };
        for (module, unit) in self.program.modules.iter().enumerate() {
            let ordinary = if unit.application {
                Origin::Application(module)
            } else {
                Origin::Shared
            };
            let mut owners = BTreeMap::new();
            let mut bodies = Vec::new();
            for (index, declaration) in unit.declarations.iter().enumerate() {
                let origin = if declaration.test_only {
                    Origin::Test(module, declaration.test_owner)
                } else {
                    ordinary.clone()
                };
                if let Some(owner) = declaration.owner {
                    owners.insert(owner, origin.clone());
                }
                for default in unit.constants[index]
                    .iter()
                    .chain(unit.defaults[index].iter().flatten())
                {
                    for local in &default.locals {
                        note(&origin, &local.ty);
                    }
                    default.value.walk(&mut |expr| note(&origin, &expr.ty));
                }
                if let Some(body) = &unit.bodies[index] {
                    bodies.push((origin, body));
                }
                for instance in self.instances.declared(module, index) {
                    let used = (module, index, Some(instance.suffix.clone()));
                    bodies.push((Origin::Instance(used), &instance.body));
                }
            }
            for (index, test) in unit.tests.iter().enumerate() {
                let origin = Origin::Test(module, Some(index));
                owners.insert(test.owner, origin.clone());
                if let Some(body) = &unit.test_bodies[index] {
                    bodies.push((origin, body));
                }
            }
            for (bind, body) in unit.binds.iter().zip(&unit.bind_bodies) {
                let origin = bind
                    .test
                    .map_or_else(|| ordinary.clone(), |test| Origin::Test(module, Some(test)));
                owners.insert(bind.owner, origin.clone());
                if let Some(body) = body {
                    bodies.push((origin, body));
                }
            }
            for (key, applied) in &unit.struct_applications {
                note(owners.get(&key.owner()).unwrap_or(&ordinary), &applied.ty);
            }
            if let Some(run) = &unit.run_body {
                for local in &run.locals {
                    note(&ordinary, &local.ty);
                }
                run.call.walk(&mut |expr| note(&ordinary, &expr.ty));
            }
            if let Some(body) = &unit.store_body {
                bodies.push((ordinary, body));
            }
            for (origin, body) in bodies {
                for local in &body.locals {
                    note(&origin, &local.ty);
                }
                hgl_analyser::hir::walk_statements(&body.statements, &mut |expr| {
                    note(&origin, &expr.ty)
                });
            }
        }
        applications
    }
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
        let mut comparison = Comparison::new(scope, at);
        if !self.declares_part(ty, &mut comparison) {
            return Written::Same;
        }
        match self.helper(ty, &mut comparison) {
            Some(helper) => Written::Lambda(comparison.lambda(&format!("{helper}(lhs_0, rhs_0)"))),
            None => Written::Refused,
        }
    }

    /// `left == right` where one is a `T?` and the other a `T` or a `T?`
    /// (TYPE-14, OPS-2): equal where both are null or both hold equal
    /// values, the payloads compared by what `==` selects for `T` with
    /// `scope`'s test candidates in view (TST-1). A lambda of the two
    /// where `T`'s `==` is, or reaches, one the program declares;
    /// [`Written::Same`] where C++'s comparison of optionals is OPS-2's.
    pub(super) fn nullable_structural_equality(
        &mut self,
        (left, right): (&Type, &Type),
        payload: &Type,
        (scope, at): (Option<TestCandidateScope>, Location),
    ) -> Written {
        let nullable = |ty: &Type| matches!(ty, Type::Nullable(_));
        let compared = Type::Nullable(Box::new(payload.clone()));
        let mut comparison = Comparison::new(scope, at);
        if !self.declares_part(&compared, &mut comparison) {
            return Written::Same;
        }
        let body = match (nullable(left), nullable(right)) {
            (true, true) => self
                .helper(&compared, &mut comparison)
                .map(|helper| format!("{helper}(lhs_0, rhs_0)")),
            (true, false) => self
                .part_equal(payload, ("(*lhs_0)", "rhs_0"), &mut comparison)
                .map(|equal| format!("(lhs_0.has_value() && {equal})")),
            _ => self
                .part_equal(payload, ("lhs_0", "(*rhs_0)"), &mut comparison)
                .map(|equal| format!("(rhs_0.has_value() && {equal})")),
        };
        match body {
            Some(body) => Written::Lambda(comparison.lambda(&body)),
            None => Written::Refused,
        }
    }

    /// OPS-14: `name`, the library's comparison of two values typed as the
    /// abstract struct `parent`, given what the program declares for the types
    /// that it reaches, with `scope`'s test candidates in view (TST-1): a
    /// lambda of the two. `name` itself where it declares nothing for them.
    /// `None` where one is not written, reported at `at`.
    pub(super) fn parent_order(
        &mut self,
        name: String,
        parent: &Type,
        scope: Option<TestCandidateScope>,
        at: Location,
    ) -> Option<String> {
        let instances = self.instances;
        let mut declared = Vec::new();
        for part in instances.part_orders(parent, scope) {
            let ty = &part.ty;
            let Some(named) = self.named_type(ty) else {
                self.refuse(at, reasons::with(&reasons::VALUE_TYPE, &[ty]));
                return None;
            };
            let library = crate::runtime::NAMESPACE;
            declared.push(match &part.by {
                PartOrdering::Compared(call) => {
                    let compared = self.unread_call(call, ty, ("lhs", "rhs"))?;
                    format!(
                        "::{library}::ordered_by<{named}>([](const auto& lhs, const auto& rhs) {{ return {compared}; }})"
                    )
                }
                PartOrdering::Equal => {
                    let mut comparison = Comparison::new(scope, at);
                    let equal = self.part_equal(ty, ("lhs_0", "rhs_0"), &mut comparison)?;
                    format!("::{library}::equal_by<{named}>({})", comparison.lambda(&equal))
                }
            });
        }
        if declared.is_empty() {
            return Some(name);
        }
        let library = crate::runtime::NAMESPACE;
        Some(format!(
            "[](const auto& lhs, const auto& rhs) {{ static const ::{library}::declared_order declared[] = {{{}}}; return {name}(lhs, rhs, declared); }}",
            declared.join(", ")
        ))
    }

    /// True where a part of `ty`, at any depth, has an equality the
    /// program declares, or none that is selected. One walk visits each
    /// type reachable from `ty` once, a type that holds itself included
    /// (a `Link` whose `tail: Link?` comes before its `grade: Grade`).
    /// Where none is found, none is reachable from any type visited, so
    /// each is kept as a negative; a positive is kept for `ty` alone.
    fn declares_part(&self, ty: &Type, comparison: &mut Comparison) -> bool {
        let mut reads = 0;
        parts_declare(
            self.program,
            self.instances,
            comparison.scope,
            ty,
            &mut comparison.declares,
            &mut reads,
        )
    }

    /// `==` of the values `left` and `right` of the part's type `ty`, as
    /// C++: by the candidate its type selects (OPS-2). `None` where none
    /// is selected, or it is not written, reported at the comparison.
    fn part_equal(
        &mut self,
        ty: &Type,
        (left, right): (&str, &str),
        comparison: &mut Comparison,
    ) -> Option<String> {
        match self.program.part_equality(ty, comparison.scope) {
            PartEquality::Structural if self.declares_part(ty, comparison) => {
                let helper = self.helper(ty, comparison)?;
                Some(format!("{helper}({left}, {right})"))
            }
            // OPS-2, OPS-14: the held fields need the same candidates as
            // a direct comparison of the two abstract values.
            PartEquality::Plain if !self.instances.part_orders(ty, comparison.scope).is_empty() => {
                let call =
                    self.program
                        .parent_equality_call(ty, comparison.scope, comparison.at)?;
                self.unread_call(&call, ty, (left, right))
            }
            PartEquality::Plain | PartEquality::Structural => Some(format!("({left} == {right})")),
            PartEquality::Declared(answer) => {
                self.declared_call(&answer, ty, (left, right), comparison)
            }
            PartEquality::Unselected => {
                self.refuse(
                    comparison.at,
                    reasons::with(&reasons::UNSELECTED_PART_EQUALITY, &[ty]),
                );
                None
            }
        }
    }

    /// The name of the helper that compares two values of `ty` part by
    /// part, written once for the comparison. `None` where it is not
    /// written, reported at the comparison: a type that holds itself.
    fn helper(&mut self, ty: &Type, comparison: &mut Comparison) -> Option<String> {
        if let Some((_, name, _)) = comparison.helpers.iter().find(|(seen, ..)| seen == ty) {
            return Some(name.clone());
        }
        if comparison.writing.contains(ty) {
            self.refuse(
                comparison.at,
                reasons::with(&reasons::RECURSIVE_EQUALITY, &[ty]),
            );
            return None;
        }
        comparison.writing.push(ty.clone());
        let body = self.by_parts(ty, comparison);
        comparison.writing.pop();
        let body = body?;
        let name = format!("equal_{}", comparison.helpers.len());
        let definition = format!(
            "const auto {name} = [&](const auto& lhs, const auto& rhs) -> bool {{ return {body}; }};"
        );
        comparison
            .helpers
            .push((ty.clone(), name.clone(), definition));
        Some(name)
    }

    /// Core's structural `==` of `lhs` and `rhs`, values of `ty`, part by
    /// part (OPS-2): the body of its helper. `None` where a part is not
    /// written, reported at the comparison.
    fn by_parts(&mut self, ty: &Type, comparison: &mut Comparison) -> Option<String> {
        let written = match ty {
            Type::Tuple(positions) => {
                let mut each = Vec::new();
                for (index, position) in positions.iter().enumerate() {
                    let left = format!("::std::get<{index}>(lhs)");
                    let right = format!("::std::get<{index}>(rhs)");
                    each.push(self.part_equal(position, (&left, &right), comparison)?);
                }
                all(&each)
            }
            // TYPE-14: both null, or both hold equal values.
            Type::Nullable(payload) => {
                let equal = self.part_equal(payload, ("(*lhs)", "(*rhs)"), comparison)?;
                format!("(lhs.has_value() ? (rhs.has_value() && {equal}) : !rhs.has_value())")
            }
            // ERR-2: both successes with equal values, or both failures
            // with equal errors, each by its own type's `==`.
            Type::Result { value, error } => {
                let held = self.part_equal(value, ("(*lhs)", "(*rhs)"), comparison)?;
                let failed = self.part_equal(error, ("lhs.error()", "rhs.error()"), comparison)?;
                format!(
                    "(lhs.has_value() == rhs.has_value() && (lhs.has_value() ? {held} : {failed}))"
                )
            }
            // Of one length, each position equal.
            Type::List { element, .. } => {
                let equal = self.part_equal(element, ("lhs_each", "rhs_each"), comparison)?;
                format!(
                    "::std::ranges::equal(lhs, rhs, [&](const auto& lhs_each, const auto& rhs_each) {{ return {equal}; }})"
                )
            }
            // The same keys, each value equal.
            Type::Dict { value, .. } => {
                let equal =
                    self.part_equal(value, ("entry.second", "found->second"), comparison)?;
                format!(
                    "(lhs.size() == rhs.size() && ::std::ranges::all_of(lhs, [&](const auto& entry) {{ const auto found = rhs.find(entry.first); return found != rhs.end() && {equal}; }}))"
                )
            }
            // Each field equal.
            Type::Named { .. } => {
                let fields = hgl_analyser::call_inputs::fields_of(self.program, ty)?;
                let mut each = Vec::new();
                for (member, field) in fields {
                    // OPS-2, TYPE-9: use the type the analyser selected equality for.
                    let field = self.program.equality_field_type(&field);
                    let name = names::identifier(&member.name);
                    let (left, right) = (format!("lhs.{name}"), format!("rhs.{name}"));
                    each.push(self.part_equal(&field, (&left, &right), comparison)?);
                }
                all(&each)
            }
            _ => "(lhs == rhs)".to_string(),
        };
        Some(written)
    }

    /// A call of the part's equality `answer`, with `left` and `right`,
    /// values of `ty`: of the candidate the program declares, or of the
    /// `compare_` core's default `==` reads (OPS-12), in the instance
    /// the comparison's test candidates make of it (TST-1). Each value is
    /// given as the candidate's parameter takes it: a fixed-size list's
    /// entries as a list (TYPE-10). `None` where the target does not
    /// write it, reported at the comparison: a candidate with options.
    fn declared_call(
        &mut self,
        answer: &Answer,
        ty: &Type,
        (left, right): (&str, &str),
        comparison: &mut Comparison,
    ) -> Option<String> {
        let program = self.program;
        let at = comparison.at;
        let Answer::Candidate {
            module,
            declaration,
            ..
        } = answer
        else {
            return None;
        };
        let Some(call) = program.part_call(answer, ty, comparison.scope, at) else {
            return self.declined_part(*module, *declaration, at);
        };
        let called = self.unread_call(&call, ty, (left, right))?;
        if Some(*module) == program.core() {
            // OPS-12: core's default `==` "reads the outcome" of the
            // `compare_` it requires, here one the program declares.
            return Some(format!("({called} == ::hglrt::CmpResult::equivalent)"));
        }
        Some(called)
    }

    /// The call `call` of a candidate the program declares, with `left` and
    /// `right`, values of `ty`, for its two unread arguments. `None` where the
    /// target does not write it, reported at the call.
    fn unread_call(
        &mut self,
        call: &Expr,
        ty: &Type,
        (left, right): (&str, &str),
    ) -> Option<String> {
        let (program, at) = (self.program, call.at);
        let ExprKind::Call {
            callee, arguments, ..
        } = &call.kind
        else {
            return None;
        };
        let called = self.part_candidate(callee, arguments, at)?;
        let (called_module, called_declaration) = callee.declaration()?;
        let Some(Detail::Callable(signature)) = program.modules[called_module]
            .details
            .get(called_declaration)
        else {
            return None;
        };
        let mut given = Vec::new();
        for (parameter, value) in signature.parameters.iter().zip([left, right]) {
            given.push(match self.entries_list(&parameter.ty, ty) {
                None => value.to_string(),
                Some(Ok(list)) => from_entries(&list, value, ty),
                Some(Err(list)) => {
                    self.refuse(at, reasons::with(&reasons::VALUE_TYPE, &[&list]));
                    return None;
                }
            });
        }
        Some(format!("{called}({})", given.join(", ")))
    }

    /// The C++ name of the value candidate `callee` calls, which takes
    /// two values and nothing more: its instance where it is written by instance
    /// (GEN-2) or the call's test candidates make one (TST-1).
    /// `None` for any other, reported at `at`.
    fn part_candidate(
        &mut self,
        callee: &Callee,
        arguments: &[hgl_analyser::hir::Argument],
        at: Location,
    ) -> Option<String> {
        let program = self.program;
        let (module, declaration) = callee.declaration()?;
        let declared = &program.modules[module].declarations[declaration];
        let two = matches!(
            program.modules[module].details.get(declaration),
            Some(Detail::Callable(signature)) if signature.parameters.len() == 2
        );
        if !two
            || !matches!(
                declared.kind,
                DeclarationKind::Implementation(Role::Value, _)
            )
        {
            return self.declined_part(module, declaration, at);
        }
        if !self.instances.instanced_call(program, callee) {
            self.piece.reach.uses.insert((module, declaration, None));
            return Some(names::function(program, module, declaration, None));
        }
        let instances = self.instances;
        let Some(instance) = instances.find_call(program, callee, arguments) else {
            self.refuse(at, &reasons::VALUE_CALL_INSTANCE);
            return None;
        };
        self.piece
            .reach
            .uses
            .insert((module, declaration, Some(instance.suffix.clone())));
        Some(names::function(
            program,
            module,
            declaration,
            Some(&instance.suffix),
        ))
    }

    /// Reports that the part's equality `(module, declaration)` is not
    /// written yet.
    fn declined_part(&mut self, module: usize, declaration: usize, at: Location) -> Option<String> {
        let name = &self.program.modules[module].declarations[declaration].name;
        self.refuse(at, reasons::with(&reasons::PART_EQUALITY, &[name]));
        None
    }
}

/// The parts reached by C++ equality inside an erased box (TYPE-8).
fn boxed_parts(program: &Program, ty: &Type) -> Vec<Type> {
    match ty {
        Type::Set(key) => vec![(**key).clone()],
        Type::Dict { key, value } => vec![(**key).clone(), (**value).clone()],
        Type::Delta(of) => hgl_lower::types::delta_properties(program, of)
            .into_iter()
            .flatten()
            .map(|slot| slot.ty)
            .collect(),
        _ => program.equality_parts(ty),
    }
}

/// A worklist that schedules each reachable type once, even in cycles.
struct PartWalk {
    /// Types already scheduled, including those already expanded.
    visited: Vec<Type>,
    /// Types whose outgoing edges are still to be read.
    waiting: Vec<Type>,
}

impl PartWalk {
    fn new(root: &Type) -> Self {
        Self {
            visited: vec![root.clone()],
            waiting: vec![root.clone()],
        }
    }

    fn visit(&mut self, ty: Type) {
        if !self.visited.contains(&ty) {
            self.visited.push(ty.clone());
            self.waiting.push(ty);
        }
    }
}

/// The comparisons `each`, all of which hold.
fn all(each: &[String]) -> String {
    if each.is_empty() {
        "true".to_string()
    } else {
        format!("({})", each.join(" && "))
    }
}

/// A value of an unsized list's C++ type `list`, built from the
/// entries of `value`, a fixed-size list (TYPE-10).
pub(super) fn from_entries(list: &str, value: &str, source: &Type) -> String {
    if matches!(source, Type::Nullable(_)) {
        // GEN-5d: evaluate the optional once, with no read of a missing payload.
        return format!(
            "[](const auto& entries_) -> {list} {{ if (!entries_) return ::std::nullopt; return {list}(::std::in_place, entries_->begin(), entries_->end()); }}({value})"
        );
    }
    format!(
        "[](const auto& entries_) {{ return {list}(entries_.begin(), entries_.end()); }}({value})"
    )
}

/// [`Emitter::declares_part`]'s walk: whether a part of `ty`, at any
/// depth, has an equality the program declares, or none that is
/// selected, with the candidates of `scope` in view. `declares` keeps
/// each answer found for a type, and `reads` counts the types whose
/// parts are read: each type `ty` reaches at most once, however many
/// paths reach it and whether or not it holds itself.
fn parts_declare(
    program: &Program,
    instances: &hgl_lower::instances::Instances,
    scope: Option<TestCandidateScope>,
    ty: &Type,
    declares: &mut Vec<(Type, bool)>,
    reads: &mut usize,
) -> bool {
    if let Some((_, found)) = declares.iter().find(|(seen, _)| seen == ty) {
        return *found;
    }
    let mut walk = PartWalk::new(ty);
    let mut found = false;
    // `'walk:` labels the loop, so `break 'walk` leaves it from inside the `for`.
    'walk: while let Some(next) = walk.waiting.pop() {
        *reads += 1;
        for part in program.equality_parts(&next) {
            match program.part_equality(&part, scope) {
                PartEquality::Plain if instances.part_orders(&part, scope).is_empty() => {}
                PartEquality::Plain | PartEquality::Declared(_) | PartEquality::Unselected => {
                    found = true;
                    break 'walk;
                }
                PartEquality::Structural => match declares.iter().find(|(seen, _)| *seen == part) {
                    Some((_, true)) => {
                        found = true;
                        break 'walk;
                    }
                    Some((_, false)) => {}
                    None => walk.visit(part),
                },
            }
        }
    }
    if found {
        declares.push((ty.clone(), true));
    } else {
        declares.extend(walk.visited.into_iter().map(|seen| (seen, false)));
    }
    found
}

#[cfg(test)]
mod tests {
    use hgl_analyser::{CORE_FILES, NamedKind, ParsedFile, Type, analyse};
    use hgl_diagnostics::{Diagnostics, render};
    use hgl_lexer::lex;
    use hgl_parser::{Entry, Limits, parse};
    use hgl_source::SourceMap;

    use super::parts_declare;

    /// OPS-2: `S21`'s shared `list<S20>` parts reach `S0`, whose `tail`
    /// holds `S0`, by 2^21 paths. No part declares an equality, and the
    /// walk reads each type once: `S21` to `S1`, each `list<S0>` to
    /// `list<S20>`, `S0` and `S0?`, 44 in all. Asked again, of any type
    /// it read, it reads none (r23 3).
    #[test]
    fn a_shared_part_that_holds_itself_is_read_once() {
        let mut source =
            String::from("module m\nstruct S0 {\n    v: i64\n    tail: S0? = null\n}\n");
        for level in 1..=21 {
            let below = level - 1;
            source.push_str(&format!(
                "struct S{level} {{\n    a: list<S{below}>\n    b: list<S{below}>\n}}\n"
            ));
        }
        source.push_str("const fn same(x: S21, y: S21) -> bool => x == y\n");
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let mut trees = Vec::new();
        for (name, text) in std::iter::once(("m.hgl", source.as_str())).chain(CORE_FILES) {
            let file = sources.add(name, text).expect("add a file");
            let tokens = lex(&sources, file, &mut diagnostics);
            let tree = parse(
                &sources,
                file,
                &tokens,
                Entry::SourceFile,
                Limits::default(),
                &mut diagnostics,
            );
            trees.push((file, tree));
        }
        let parsed: Vec<ParsedFile> = trees
            .iter()
            .map(|(file, tree)| {
                ParsedFile::new(*file, tree).with_source(sources.file(*file).clone())
            })
            .collect();
        let program = analyse(&parsed, &mut diagnostics);
        assert!(
            !diagnostics.has_errors(),
            "{}",
            render::to_string(&sources, &diagnostics)
        );
        let (module, found) = program
            .modules
            .iter()
            .enumerate()
            .find(|(_, module)| module.path == "m")
            .expect("module m");
        let named = |name: &str| Type::Named {
            widths: None,
            module,
            declaration: found
                .declarations
                .iter()
                .position(|declaration| declaration.name == name)
                .expect("a struct"),
            name: name.to_string(),
            arguments: Vec::new(),
            kind: NamedKind::Struct,
        };
        let mut declares = Vec::new();
        let mut reads = 0;
        assert!(!parts_declare(
            &program,
            &Default::default(),
            None,
            &named("S21"),
            &mut declares,
            &mut reads
        ));
        assert_eq!(reads, 44);
        for name in ["S20", "S1", "S0"] {
            assert!(!parts_declare(
                &program,
                &Default::default(),
                None,
                &named(name),
                &mut declares,
                &mut reads
            ));
        }
        assert_eq!(reads, 44);
    }
}
