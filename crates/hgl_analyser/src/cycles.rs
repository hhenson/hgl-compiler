//! Constants and defaults that depend on themselves (UNIT-8, UNIT-13).
//!
//! > It is referenced forward as any module declaration is (UNIT-6), and
//! > its value depends on no constant that depends on it.
//!
//! What a constant's value depends on is what working it out reads: the
//! constants its expression names, the functions it calls, and what each
//! of those reads in turn. That is asked of the typed program, where
//! every call has the definition it selected:
//!
//! * of a temporal and a value definition of one name, the one the call
//!   chose (FN-4);
//! * of an operator's candidates, the one the operands selected, whether
//!   the operator is called by name or written as a symbol (OPS-2);
//! * of a function's parameter defaults, those of the parameters the
//!   call leaves out (UNIT-8);
//! * of a function's `expect` lines, what each condition reads, as a
//!   call checks them (FN-20);
//! * of a callable parameter, the static function the caller supplied
//!   where the body invokes it (FN-17);
//! * of an operator the function requires, the candidate that answers it
//!   at this call, where the body calls it (GEN-16);
//! * of a struct's field defaults, the default selected for each field
//!   the constructor leaves out, using the concrete keys of a forwarded
//!   argument pack (TYPE-5, FN-19).
//!
//! Each such thing is a node of a graph, with an edge to every other it
//! reads, and a constant depends on itself when it is in a cycle of that
//! graph. A default that needs itself without relying on a constant
//! is reported at its expression. The graph is of the whole program.
//! Modules do not import one another (UNIT-3), and a value may still
//! be worked out through one that does not import it back. An operator's
//! candidates are found wherever they are declared (GEN-5), so a function
//! of one module may select a candidate of a module that imports it.
//!
//! A constant is also read where the typed program has only its value:
//! in a type, as a size or a generic value argument, given in angle
//! brackets or by name. So every name that is bound to a constant is an
//! edge to it too, from the part it is written in.
//!
//! An anonymous argument contributes its call dependencies where a body
//! invokes it. Its written constant names are also read by UNIT-13.
//!
//! A directly invoked anonymous function leaves no callee in the typed
//! call. Its checked body is kept in `Module::direct_anonymous` and read
//! where the call is reached, so a call in a callable the callee never
//! invokes adds nothing (UNIT-8).

mod callbacks;
mod graphs;
mod tests_view;

use crate::layout_queries::LayoutChecks;
use crate::values::{BranchTables, HeaderConstants};
use std::cell::LazyCell;
use std::collections::{HashMap, HashSet, VecDeque};

use crate::body::terms::{Aggregate, CoreName, Head, Operand, Primitive, Role as InputRole};
use crate::body::{OwnerBody, OwnerId, Slot, Term, TermKey, Use, WrittenForm, walk};
use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};
use hgl_source::Span;
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::NodeFiltered;

use crate::constant::is_unevaluated_type_query_use;
use crate::constant_terms::bare_struct_generic_defaults;
use crate::hir::{
    Answer, Argument, Callee, Expr, ExprKind, TypePackArgument, Value, constructions_at,
    walk_statements,
};
use crate::program::{Binding, DeclarationKind, Program, Role};
use crate::types::{Detail, NamedKind, Type};
use crate::values::forwarding_walk::ForwardingInstance;
use crate::values::{
    OperatorDefaultReads, ParameterDefaultRead, has_forwarded_calls, reread_parameter_default,
};
use crate::{codes, error};
use callbacks::CallbackUses;

/// Reports cyclic constants at their names and cyclic defaults at their
/// expressions. It reads the typed program, after the pass that types it.
/// The defaults are judged again with the candidates of each module's tests
/// ([`tests_view`]).
/// Then reports the graphs that always call themselves ([`graphs`]).
pub(crate) fn check(program: &Program, headers: &HeaderConstants, diagnostics: &mut Diagnostics) {
    let has_constant = !headers.is_empty()
        || program.modules.iter().any(|module| {
            module
                .declarations
                .iter()
                .any(|declaration| declaration.kind == DeclarationKind::Constant)
        });
    let has_default = !headers.is_empty()
        || program
            .modules
            .iter()
            .any(|module| module.defaults.iter().flatten().any(Option::is_some));
    if has_constant || has_default {
        let callbacks = CallbackUses::of(program);
        cycles(
            program,
            headers,
            &callbacks,
            diagnostics,
            has_constant,
            has_default,
        );
        if has_default {
            tests_view::check(program, &callbacks, diagnostics);
        }
    }
    graphs::check(program, diagnostics);
}

/// A declaration of the program: the position of its module, and its
/// position among that module's declarations.
type Declared = (usize, usize);

/// A node of the graph: something a value may be worked out through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Part {
    /// The value of a constant.
    Constant(Declared),
    /// The declared type of a constant (`type(C)` reads this without
    /// evaluating `C`'s value, TYPE-18).
    ConstantType(Declared),
    /// The body of a function.
    Body(Declared),
    /// The body of a function under one caller's concrete pack shape.
    PackBody(Declared, usize),
    /// The body of a function with its called arguments' dependencies.
    BoundBody(Declared, usize),
    /// The default of a parameter of a function: the function, and the
    /// parameter's position.
    Default(Declared, usize),
    /// UNIT-8: a parameter default under one call's requirement answers.
    BoundDefault(Declared, usize, usize),
    /// A struct's declaration, including the types of its fields and parents.
    Struct(Declared),
    /// The type written for one of a struct's own fields, by its declared
    /// position. `type(L.field)` reads it without the rest of the struct
    /// (TYPE-18).
    FieldType(Declared, usize),
    /// GEN-2d: one generic argument selected by omission.
    GenericDefault(Declared, usize),
    /// TYPE-7: the number of a single enum member.
    Number(Declared, usize),
    /// The omitted generic value defaults of a struct declaration (GEN-2).
    StructDefaults(Declared),
    /// The default of a field a struct writes, by its declared position.
    FieldDefault(Declared, usize),
}

impl Part {
    /// The declaration the part belongs to.
    fn declaration(self) -> Declared {
        match self {
            Part::Constant(declaration)
            | Part::ConstantType(declaration)
            | Part::Body(declaration)
            | Part::PackBody(declaration, _)
            | Part::BoundBody(declaration, _)
            | Part::BoundDefault(declaration, _, _)
            | Part::Default(declaration, _)
            | Part::Struct(declaration)
            | Part::FieldType(declaration, _)
            | Part::Number(declaration, _)
            | Part::GenericDefault(declaration, _)
            | Part::StructDefaults(declaration)
            | Part::FieldDefault(declaration, _) => declaration,
        }
    }
}

/// Value bodies that can reach a call awaiting concrete pack inputs.
/// Follow callers in reverse so an ordinary generic wrapper is included.
fn forwarding_bodies(program: &Program) -> HashSet<Declared> {
    let value_bodies = program
        .modules
        .iter()
        .enumerate()
        .flat_map(|(module, unit)| {
            unit.bodies
                .iter()
                .enumerate()
                .filter_map(move |(declaration, body)| {
                    let body = body.as_ref()?;
                    (unit.declarations[declaration].kind.role() == Some(Role::Value))
                        .then_some(((module, declaration), body))
                })
        });
    let mut forwarding: HashSet<_> = value_bodies
        .clone()
        .filter_map(|(owner, body)| has_forwarded_calls(body).then_some(owner))
        .collect();
    if forwarding.is_empty() {
        return forwarding;
    }
    let mut callers = HashMap::<Declared, Vec<Declared>>::new();
    for (owner, body) in value_bodies {
        walk_statements(&body.statements, &mut |value| {
            if let ExprKind::Call { callee, .. } = &value.kind
                && let Some(called) = callee.declaration()
            {
                callers.entry(called).or_default().push(owner);
            }
        });
    }
    let mut waiting: Vec<_> = forwarding.iter().copied().collect();
    while let Some(called) = waiting.pop() {
        for &owner in callers.get(&called).into_iter().flatten() {
            if forwarding.insert(owner) {
                waiting.push(owner);
            }
        }
    }
    forwarding
}

/// Concrete bodies are separate graph nodes. A default read by one pack
/// shape must not become a dependency of another shape of the same call.
#[derive(Default)]
struct PackBodies {
    forwarding: HashSet<Declared>,
    instances: HashMap<Declared, Vec<ForwardingInstance>>,
    waiting: VecDeque<(Declared, usize)>,
    bound: HashMap<Declared, Vec<Vec<Part>>>,
    bound_defaults: Vec<(Part, Vec<Part>)>,
    guarded_constants: HashMap<(Declared, Location), Vec<Part>>,
    /// UNIT-8: what the kept readings of the directly invoked anonymous
    /// function written at a location read, worked out once and without
    /// repeats. What a reading reads does not depend on where it is
    /// reached from, so a nested reading, one for each pass of a CTRL-12
    /// field loop, is walked once, not once for each path to it.
    direct_reads: HashMap<Location, Vec<Part>>,
}

impl PackBodies {
    fn body_of(&mut self, program: &Program, called: Declared, expression: &Expr) -> Part {
        if !self.forwarding.contains(&called) {
            return Part::Body(called);
        }
        let Some(instance) = ForwardingInstance::of(program, expression) else {
            return Part::Body(called);
        };
        let instances = self.instances.entry(called).or_default();
        if let Some(index) = instances.iter().position(|known| known == &instance) {
            return Part::PackBody(called, index);
        }
        let index = instances.len();
        instances.push(instance);
        self.waiting.push_back((called, index));
        Part::PackBody(called, index)
    }

    fn bound_body(&mut self, called: Declared, body: Part, mut reads: Vec<Part>) -> Part {
        if reads.is_empty() {
            return body;
        }
        reads.push(body);
        reads.sort_unstable();
        reads.dedup();
        let bodies = self.bound.entry(called).or_default();
        if let Some(index) = bodies.iter().position(|known| *known == reads) {
            return Part::BoundBody(called, index);
        }
        let index = bodies.len();
        bodies.push(reads);
        Part::BoundBody(called, index)
    }

    fn add_parts(
        &mut self,
        program: &Program,
        callbacks: &CallbackUses,
        parts: &mut Vec<(Part, Vec<Part>)>,
    ) {
        while let Some((declaration, index)) = self.waiting.pop_front() {
            // Keep the declaration's folded constant references, and use
            // the checked body for edges that depend on the pack shape.
            let mut reads = vec![Part::Body(declaration)];
            if let Some(instance) = self.instances[&declaration][index].body(program) {
                for branch in instance.selected_pack_branches {
                    reads.extend(
                        self.guarded_constants
                            .get(&(declaration, branch))
                            .into_iter()
                            .flatten()
                            .copied(),
                    );
                }
                walk_statements(&instance.body.statements, &mut |visited| {
                    reads_of(program, visited, callbacks, self, &mut reads);
                });
            }
            parts.push((Part::PackBody(declaration, index), reads));
        }
        parts.append(&mut self.bound_defaults);
        for (declaration, bodies) in self.bound.drain() {
            for (index, reads) in bodies.into_iter().enumerate() {
                parts.push((Part::BoundBody(declaration, index), reads));
            }
        }
    }
}

/// Adds to `reads` each part of `program` that working out the
/// expression `visited` reads directly.
fn reads_of(
    program: &Program,
    visited: &Expr,
    callbacks: &CallbackUses,
    packs: &mut PackBodies,
    reads: &mut Vec<Part>,
) {
    match &visited.kind {
        ExprKind::Constant {
            module,
            declaration,
        } => reads.push(Part::Constant((*module, *declaration))),
        ExprKind::EnumMember {
            module,
            declaration,
            member,
        } => {
            reads.push(Part::Number((*module, *declaration), *member));
        }
        ExprKind::EnumFrom {
            module,
            declaration,
            ..
        } => {
            // TYPE-7, UNIT-13: a dynamic name can select any member's
            // number too. A statically known member was handled above.
            let Some(Detail::Enum(enumeration)) =
                program.modules[*module].details.get(*declaration)
            else {
                return;
            };
            reads.extend(
                (0..enumeration.members.len())
                    .map(|member| Part::Number((*module, *declaration), member)),
            );
        }
        ExprKind::Call {
            callee:
                callee @ (Callee::Function {
                    module,
                    declaration,
                    ..
                }
                | Callee::Candidate {
                    module,
                    declaration,
                    ..
                }),
            arguments,
            ..
        } => {
            let called = (*module, *declaration);
            let body = packs.body_of(program, called, visited);
            let mut callback_reads = Vec::new();
            let supplied = callbacks::supplied_slots(arguments);
            read_call_defaults(
                packs,
                program,
                callbacks,
                called,
                callee,
                &supplied,
                &mut callback_reads,
            );
            // TST-1: a module function called in a view with test candidates
            // selects among them, so whether it invokes a function given is
            // read from its instance in `tests_view`, not its written body.
            let in_tests_view = callee
                .test_candidates()
                .is_some_and(|view| view.has_test_candidates(program))
                && program.modules[called.0].declarations[called.1]
                    .test_owner
                    .is_none();
            if !in_tests_view {
                for (target, supplied) in callbacks.of_call(called, arguments) {
                    if let Some(declared) = target.declaration() {
                        callback_reads.push(Part::Body(declared));
                        let slots = callback_slots(program, declared, supplied);
                        read_call_defaults(
                            packs,
                            program,
                            callbacks,
                            declared,
                            target,
                            &slots,
                            &mut callback_reads,
                        );
                    } else if let Callee::Anonymous(function) = target {
                        walk_statements(&function.body.statements, &mut |value| {
                            reads_of(program, value, callbacks, packs, &mut callback_reads);
                        });
                    }
                }
            }
            reads.push(packs.bound_body(called, body, callback_reads));
        }
        ExprKind::Call {
            callee: Callee::Anonymous(function),
            ..
        } => {
            walk_statements(&function.body.statements, &mut |value| {
                reads_of(program, value, callbacks, packs, reads);
            });
        }
        ExprKind::Call {
            callee:
                Callee::Unread
                | Callee::UnreadWithConnection
                | Callee::UnreadWithoutResult
                | Callee::DeferredPackCall,
            ..
        } => {
            // UNIT-8: a directly invoked anonymous function, read through
            // its kept bodies, including a branch that never runs.
            if !packs.direct_reads.contains_key(&visited.at) {
                let mut found = Vec::new();
                for statements in callbacks.direct_bodies(program, visited.at) {
                    walk_statements(statements, &mut |value| {
                        reads_of(program, value, callbacks, packs, &mut found);
                    });
                }
                found.sort_unstable();
                found.dedup();
                packs.direct_reads.insert(visited.at, found);
            }
            reads.extend(packs.direct_reads[&visited.at].iter().copied());
        }
        ExprKind::Construct {
            module,
            declaration,
            arguments,
            defaulted,
            ..
        } => read_constructor_defaults(
            program,
            (*module, *declaration),
            &visited.ty,
            arguments,
            defaulted,
            reads,
        ),
        _ => {}
    }
}

/// GEN-2d, TYPE-5: a constructor reads the struct layout and the
/// generic and field defaults selected by this application.
fn read_constructor_defaults(
    program: &Program,
    declared: Declared,
    ty: &Type,
    arguments: &[Argument],
    defaulted: &[usize],
    reads: &mut Vec<Part>,
) {
    reads.push(Part::Struct(declared));
    let Some(Detail::Struct(structure)) = program.modules[declared.0].details.get(declared.1)
    else {
        return;
    };
    // GEN-10: a pack before a value parameter changes the
    // argument index kept by the constructor.
    if !defaulted.is_empty() {
        let count = match ty {
            Type::Named { arguments, .. } => arguments.len(),
            _ => structure.generics.len(),
        };
        for slot in 0..structure.generics.len() {
            if structure
                .taken(slot, count)
                .any(|index| defaulted.contains(&index))
            {
                reads.push(Part::GenericDefault(declared, slot));
            }
        }
    }
    // TYPE-5: a constructor reads the selected default for each
    // omitted field, including a default it takes from a parent.
    for (position, member) in structure.members.iter().enumerate() {
        if let Some(default) = member.default
            && !arguments
                .iter()
                .any(|argument| argument.parameter == Some(position))
        {
            reads.push(Part::FieldDefault(
                (default.module, default.declaration),
                default.field,
            ));
        }
    }
}

/// GEN-2d, FN-17: a direct call and an invoked static callback both
/// carry the generic omissions of their own selection.
fn read_call_defaults(
    packs: &mut PackBodies,
    program: &Program,
    callbacks: &CallbackUses,
    called: Declared,
    callee: &Callee,
    supplied: &[usize],
    reads: &mut Vec<Part>,
) {
    if !matches!(callee, Callee::Function { .. } | Callee::Candidate { .. }) {
        return;
    }
    for (taken, slots) in omitted_generics(callee) {
        read_generics(taken.owner, slots, reads);
    }
    let public = match callee {
        Callee::Candidate {
            operator_generics, ..
        } => Some(operator_generics.as_slice()),
        _ => None,
    };
    AnswerReads {
        program,
        callbacks,
        packs,
    }
    .read(
        called,
        callee.generics(),
        callee.requirements(),
        supplied,
        public,
        reads,
    );
}

/// The function or the operator whose generic defaults a call takes, with what
/// the call gives its generic parameters (GEN-2).
#[derive(Clone, Copy)]
struct Application<'c> {
    owner: Declared,
    generics: &'c [crate::types::Argument],
    type_packs: &'c [TypePackArgument],
    /// GEN-6g: whether it is the operator of the candidate called.
    inherited: bool,
}

/// GEN-2d, GEN-6g: the generic parameters that the selection `callee` leaves to
/// their defaults, by position: its own, and those it has of its operator.
fn omitted_generics(callee: &Callee) -> impl Iterator<Item = (Application<'_>, &[usize])> {
    let (own, inherited) = match callee {
        Callee::Function { defaulted, .. } => (Some(defaulted.as_slice()), None),
        Callee::Candidate {
            operator,
            operator_defaulted,
            operator_generics,
            operator_type_packs,
            defaulted,
            ..
        } => {
            let operator = Application {
                owner: *operator,
                generics: operator_generics,
                type_packs: operator_type_packs,
                inherited: true,
            };
            (
                Some(defaulted.as_slice()),
                Some((operator, &operator_defaulted[..])),
            )
        }
        _ => (None, None),
    };
    let own = callee.declaration().zip(own).map(|(owner, slots)| {
        let own = Application {
            owner,
            generics: callee.generics(),
            type_packs: callee.type_packs(),
            inherited: false,
        };
        (own, slots)
    });
    own.into_iter().chain(inherited)
}

fn read_generics(owner: Declared, slots: &[usize], reads: &mut Vec<Part>) {
    reads.extend(slots.iter().map(|&slot| Part::GenericDefault(owner, slot)));
}

/// GEN-16: only requirements invoked by the body or an omitted default
/// read their answers. Recurse through the selected candidate's evidence.
struct AnswerReads<'a> {
    program: &'a Program,
    callbacks: &'a CallbackUses,
    packs: &'a mut PackBodies,
}

impl AnswerReads<'_> {
    fn read(
        &mut self,
        called: Declared,
        arguments: &[crate::types::Argument],
        answers: &[Answer],
        supplied: &[usize],
        public: Option<&[crate::types::Argument]>,
        reads: &mut Vec<Part>,
    ) {
        let callbacks = self.callbacks;
        for (answer, used) in callbacks.of_answers(called, answers, supplied) {
            self.invocation(called, arguments, answer, used, reads);
        }
        self.parameters(called, supplied, public, reads);
    }

    // UNIT-8: wrap the selected answer in each initializer that needs it.
    fn invocation(
        &mut self,
        called: Declared,
        arguments: &[crate::types::Argument],
        answer: &Answer,
        used: &callbacks::Required,
        reads: &mut Vec<Part>,
    ) {
        let placed = used.placed(self.program, called, arguments);
        let initializers = self.callbacks.initializers(used);
        if initializers.is_empty() {
            self.answer(answer, &used.supplied, &placed, reads);
            return;
        }
        let mut dependencies = Vec::new();
        self.answer(answer, &used.supplied, &placed, &mut dependencies);
        if dependencies.is_empty() {
            return;
        }
        let bound = &mut self.packs.bound_defaults;
        // Each site reaches this answer. Only membership in the cyclic
        // component matters for reporting, so bind each distinct site once.
        for (owner, slot) in initializers {
            let part = Part::BoundDefault(owner, slot, bound.len());
            bound.push((part, dependencies));
            dependencies = vec![part];
        }
        reads.extend(dependencies);
    }

    fn answer(
        &mut self,
        answer: &Answer,
        given: &[usize],
        public: &[crate::types::Argument],
        reads: &mut Vec<Part>,
    ) {
        let Answer::Candidate {
            operator,
            module,
            declaration,
            generics,
            defaulted,
            operator_defaulted,
            requirements,
            ..
        } = answer
        else {
            return;
        };
        let target = (*module, *declaration);
        reads.push(Part::Body(target));
        read_generics(target, defaulted, reads);
        read_generics(*operator, operator_defaulted, reads);
        let slots = answer_slots(self.program, *operator, target, given);
        self.read(target, generics, requirements, &slots, Some(public), reads);
    }

    /// UNIT-8: follow omitted parameters to the declaration writing the default.
    fn parameters(
        &mut self,
        called: Declared,
        supplied: &[usize],
        public: Option<&[crate::types::Argument]>,
        reads: &mut Vec<Part>,
    ) {
        let program = self.program;
        let unit = &program.modules[called.0];
        let declaration = &unit.declarations[called.1];
        let Some(defaults) = unit.defaults.get(called.1) else {
            return;
        };
        for (position, default) in defaults.iter().enumerate() {
            if supplied.contains(&position) {
                continue;
            }
            if default
                .as_ref()
                .is_some_and(|value| declaration.declares_default(value))
            {
                reads.push(Part::Default(called, position));
            } else if let Some((_, Some(owner))) = declaration.kind.candidate() {
                let operator = (owner.module, owner.declaration);
                if let Some((slot, initializer)) = program
                    .operator_parameter_default(operator, called, position, false)
                    .given()
                {
                    reads.push(Part::Default(operator, slot));
                    if let Some(arguments) = public {
                        self.inherited(operator, slot, initializer.value.at, arguments, reads);
                    }
                }
            }
        }
    }

    /// GEN-6g, GEN-16: an inherited expression calls the operator's
    /// requirements with its public bindings, not the candidate's.
    fn inherited(
        &mut self,
        operator: Declared,
        slot: usize,
        at: Location,
        arguments: &[crate::types::Argument],
        reads: &mut Vec<Part>,
    ) {
        let callbacks = self.callbacks;
        let uses: Vec<_> = callbacks
            .default_uses(operator, slot)
            .map(|used| (used.slot, at))
            .collect();
        if uses.is_empty() {
            return;
        }
        let _apart = self.program.read_apart();
        let answers = crate::values::operator_default_answers(
            self.program,
            (operator, None),
            arguments,
            &uses,
            &mut Diagnostics::new(),
        );
        for used in callbacks.default_uses(operator, slot) {
            if let Some(answer) = answers.get(used.slot) {
                self.invocation(operator, arguments, answer, used, reads);
            }
        }
    }
}

/// GEN-6: an invocation of a requirement gives the public operator's slots.
fn answer_slots(
    program: &Program,
    operator: Declared,
    target: Declared,
    given: &[usize],
) -> Vec<usize> {
    let (Some(Detail::Callable(public)), Some(Detail::Callable(candidate))) = (
        program.modules[operator.0].details.get(operator.1),
        program.modules[target.0].details.get(target.1),
    ) else {
        return Vec::new();
    };
    public
        .candidate_parameters(candidate)
        .enumerate()
        .filter_map(|(slot, position)| position.filter(|_| given.contains(&slot)))
        .collect()
}

/// FN-18: callback slots count only ordinary parameters.
fn callback_slots(program: &Program, called: Declared, supplied: &[usize]) -> Vec<usize> {
    let Some(Detail::Callable(signature)) = program.modules[called.0].details.get(called.1) else {
        return Vec::new();
    };
    signature
        .parameters
        .iter()
        .enumerate()
        .filter(|(_, parameter)| !parameter.configuration)
        .enumerate()
        .filter_map(|(slot, (position, _))| supplied.contains(&slot).then_some(position))
        .collect()
}

/// TYPE-18 and UNIT-13: the field types a cold query of `constant`
/// reads through the members it selects. `type(L.items)` is the
/// declared type of `items`, so it reads the constants written in that
/// field's type as well as `L`'s declared type, and an index on the way
/// selects an element type: `type(L.boxes[0].items)` reads the type of
/// `items` too. `type(L)` reads no field.
/// `node` is the name of `constant` in the query's operand.
fn queried_field_types(
    program: &Program,
    constant: Declared,
    body: &OwnerBody,
    node: Use,
) -> Vec<Part> {
    let Some(Detail::Constant(declared)) = program.modules[constant.0].details.get(constant.1)
    else {
        return Vec::new();
    };
    let mut ty = declared.clone();
    let mut reads = Vec::new();
    // ERR-9: a recovered group or index still supplies its primary
    // term as the base. Follow only that edge through the wrapper.
    let mut base = node;
    while let Some((parent, walk::Edge::Input(index))) =
        body.parents.parent(walk::outer_term(body, base.term))
    {
        let Term::Apply {
            head: Head::Identity(head),
            inputs,
        } = body.term(parent.term)
        else {
            break;
        };
        if inputs[index].role != InputRole::Operand(Operand::Base) {
            break;
        }
        match head {
            CoreName::GetAttr => {
                // LEX-9: the last word can be a reserved member name.
                let Some(name) = walk::tokens(body, parent).last() else {
                    break;
                };
                let Type::Named {
                    module,
                    declaration,
                    kind: NamedKind::Struct,
                    ..
                } = &ty
                else {
                    break;
                };
                let Some(Detail::Struct(structure)) =
                    program.modules[*module].details.get(*declaration)
                else {
                    break;
                };
                let Some(position) = structure
                    .members
                    .iter()
                    .position(|member| member.name == name.text.as_ref())
                else {
                    break;
                };
                reads.extend(declaring_field(program, structure.members[position].at));
                // The member's type with the arguments `ty` gives (TYPE-4).
                let Some(next) = program
                    .field_types(&ty)
                    .and_then(|types| types.into_iter().nth(position))
                else {
                    break;
                };
                ty = next;
            }
            // `base[index]`: the element type a list, dictionary or tuple
            // declares (TYPE-10, EXPR-7). An index reads no field, but a
            // member selected after it does: `type(L.boxes[0].items)`.
            CoreName::GetItem => {
                let Some(next) = indexed_type(&ty, body, parent) else {
                    break;
                };
                ty = next;
            }
            // `base[a:b]`: a list's slice has its elements (EXPR-35).
            CoreName::Slice if matches!(ty, Type::List { .. }) => {}
            _ => break,
        }
        base = parent;
    }
    reads
}

/// The type `index` selects from a value of type `ty`: a list's element,
/// a dictionary's value, or the tuple element a literal position names.
/// `None` for anything else, which ends a cold query's member walk.
fn indexed_type(ty: &Type, body: &OwnerBody, index: Use) -> Option<Type> {
    match ty {
        Type::List { element, .. } => Some(element.as_ref().clone()),
        Type::Dict { value, .. } => Some(value.as_ref().clone()),
        Type::Tuple(elements) => {
            let Term::Apply { inputs, .. } = body.term(index.term) else {
                return None;
            };
            let key = inputs
                .iter()
                .find(|input| input.role == InputRole::Operand(Operand::Key))?
                .value;
            let Term::Atom(atom) = body.term(key.term) else {
                return None;
            };
            // EXPR-7: this dependency walk follows only a direct literal.
            if key.at != body.term_site(key.term) {
                return None;
            }
            let (Value::Int(position), _) = crate::constant::literal(atom)? else {
                return None;
            };
            elements.get(usize::try_from(position).ok()?).cloned()
        }
        _ => None,
    }
}

/// The field type part of the struct field whose name is written at `at`:
/// a member's own struct or the parent that declares it (TYPE-4).
fn declaring_field(program: &Program, at: Location) -> Option<Part> {
    program
        .modules
        .iter()
        .enumerate()
        .find_map(|(index, module)| {
            module
                .details
                .iter()
                .enumerate()
                .find_map(|(position, detail)| {
                    let Detail::Struct(structure) = detail else {
                        return None;
                    };
                    let field = structure
                        .fields
                        .iter()
                        .position(|field| field.at == at && field.ty.is_some())?;
                    Some(Part::FieldType((index, position), field))
                })
        })
}

/// Where module `index` of `program` constructs a struct.
fn constructions(program: &Program, index: usize, headers: &HeaderConstants) -> HashSet<Location> {
    let module = &program.modules[index];
    // GEN-8, TYPE-5: even nested folded literals have their own site.
    let mut found = module.folded_structs.clone();
    let mut visit = |expression: &Expr| {
        constructions_at(expression, &mut |at| {
            found.insert(at);
        });
    };
    for (_, value) in headers.range(((index, 0), 0)..((index + 1, 0), 0)) {
        value.walk(&mut visit);
    }
    let constants = module.constants.iter().flatten();
    let defaults = module.defaults.iter().flatten().flatten();
    for value in constants.chain(defaults) {
        value.value.walk(&mut visit);
    }
    for lines in &module.expectations {
        for line in &lines.lines {
            line.condition.walk(&mut visit);
        }
    }
    for body in module.bodies.iter().flatten() {
        walk_statements(&body.statements, &mut visit);
    }
    for call in &module.direct_anonymous {
        walk_statements(&call.statements, &mut visit);
    }
    found
}

/// The braces of the keyed literal that `node` is a key of (EXPR-9).
fn keyed_literal(body: &OwnerBody, node: Use) -> Option<Span> {
    let holder = |used: Use| {
        let (parent, walk::Edge::Input(index)) = body.parents.parent(used.term)? else {
            return None;
        };
        let Term::Apply {
            head: Head::Primitive(Primitive::Aggregate(kind)),
            inputs,
        } = body.term(parent.term)
        else {
            return None;
        };
        Some((parent, kind, &inputs[index].role))
    };
    let (pair, _, role) = holder(node)?;
    let (literal, kind, _) = holder(pair)?;
    // A group or a block around the literal is another site of its term.
    (*role == InputRole::Operand(Operand::Key) && *kind == Aggregate::Braces)
        .then(|| body.origin(body.term_site(literal.term)).span)
}

/// The part of `declared` that `slot` of its `body` is written in. `None` is a
/// name that no term holds, which is the declaration's own.
fn part_at(program: &Program, declared: Declared, body: &OwnerBody, slot: Option<Slot>) -> Part {
    let (index, position) = declared;
    let module = &program.modules[index];
    // TYPE-4, TYPE-7: only named members occupy a checked slot.
    let member = |n: u32| {
        body.declaration.members[..n as usize]
            .iter()
            .filter(|member| member.name.is_some())
            .count()
    };
    if let Some(Slot::GenericDefault(n)) = slot {
        Part::GenericDefault(declared, n as usize)
    } else if let Some(Slot::MemberValue(n)) = slot
        && module.declarations[position].kind == DeclarationKind::Enum
    {
        Part::Number(declared, member(n))
    } else if module.declarations[position].kind == DeclarationKind::Constant {
        match slot {
            Some(Slot::Type) => Part::ConstantType(declared),
            _ => Part::Constant(declared),
        }
    } else if let Some(Detail::Struct(_)) = module.details.get(position) {
        match slot {
            Some(Slot::MemberValue(n)) => Part::FieldDefault(declared, member(n)),
            Some(Slot::MemberType(n)) => Part::FieldType(declared, member(n)),
            Some(Slot::GenericType(_))
                if bare_struct_generic_defaults(program, index, position).is_some() =>
            {
                Part::StructDefaults(declared)
            }
            _ => Part::Struct(declared),
        }
    } else {
        // UNIT-8: configuration parameters precede ordinary parameters.
        match slot {
            Some(Slot::ConfigDefault(n)) => Part::Default(declared, n as usize),
            Some(Slot::ParamDefault(n)) => {
                Part::Default(declared, body.declaration.configuration.len() + n as usize)
            }
            _ => Part::Body(declared),
        }
    }
}

fn is_named_type(body: &OwnerBody, node: Use) -> bool {
    walk::form(body, node) == WrittenForm::NamedType
}

/// What the name of `constant` at `node` of `owner` reads of it.
///
/// TYPE-18, UNIT-13: only a name in a cold operand reads the constant's
/// declared type. A reference made for a constructor head keeps its value
/// dependency. A GEN-14 comparison uses names.
fn constant_reads(
    program: &Program,
    owner: OwnerId,
    body: &OwnerBody,
    (node, constant): (Option<Use>, Declared),
) -> Vec<Part> {
    if let Some(node) = node
        && (is_named_type(body, node) || walk::form(body, node) == WrittenForm::Name)
        && is_unevaluated_type_query_use(program, owner, body, node)
    {
        let mut reads = vec![Part::ConstantType(constant)];
        reads.extend(queried_field_types(program, constant, body, node));
        reads
    } else {
        vec![Part::Constant(constant)]
    }
}

/// Each name of module `index` of `program` that is bound to a
/// constant, of that module or of one it imports: the part it is
/// written in, and the constant.
///
/// A name read as a value is in the typed program already. This adds
/// the ones the typed program has folded to their values: a size, and a
/// generic value argument (GEN-8).
fn named_constants(
    program: &Program,
    headers: &HeaderConstants,
    index: usize,
    packs: &mut PackBodies,
) -> Vec<(Part, Vec<Part>)> {
    let module = &program.modules[index];
    // SDOC-6: a helper declared in an example owns its references even
    // when the example overlaps the containing declaration's comment.
    let store = &program.body_tree;
    let positions: HashMap<_, _> = module
        .declarations
        .iter()
        .enumerate()
        .map(|(position, declaration)| (declaration.typing_owner(), position))
        .collect();
    let mut found = Vec::new();
    let mut branches = HashMap::new();
    let constructed = LazyCell::new(|| constructions(program, index, headers));
    for (owner, reference, used) in module.resolved_names() {
        let Some(&position) = positions.get(&owner) else {
            continue;
        };
        let Binding::Declarations {
            module: bound,
            declarations,
        } = &used.binding
        else {
            continue;
        };
        let constants: Vec<Declared> = declarations
            .iter()
            .filter(|&&declaration| {
                program.modules[*bound].declarations[declaration].kind == DeclarationKind::Constant
            })
            .map(|&declaration| (*bound, declaration))
            .collect();
        let bare_structs: Vec<Part> = declarations
            .iter()
            .filter(|&&declaration| {
                bare_struct_generic_defaults(program, *bound, declaration).is_some()
            })
            .map(|&declaration| Part::StructDefaults((*bound, declaration)))
            .collect();
        if constants.is_empty() && bare_structs.is_empty() {
            continue;
        }
        let body = store.owner(owner);
        let declared = (index, position);
        let slot = reference.and_then(|term| body.parents.root(term));
        let source_part = part_at(program, declared, body, slot);
        let node = reference.map(|term| Use {
            term,
            at: body.term_site(term),
        });
        // UNIT-12, TYPE-5: the key of a keyed literal read as a struct is
        // a field's name, and reads no constant. A dictionary's does.
        if let Some(literal) = node.and_then(|node| keyed_literal(body, node))
            && constructed.contains(&Location::new(used.at.file, literal))
        {
            continue;
        }
        let mut targets: Vec<Part> = (constants.into_iter())
            .flat_map(|constant| constant_reads(program, owner, body, (node, constant)))
            .collect();
        // GEN-2: a bare `NamedType` for a struct with generic value defaults
        // applies those defaults when forming the declared type.
        if !bare_structs.is_empty()
            && let Some(node) = node
            && matches!(body.term(node.term), Term::Ref(_))
            && is_named_type(body, node)
            && body
                .use_at(node.at)
                .is_some_and(|name| name.term == node.term)
            && !matches!(slot, Some(Slot::Requires | Slot::Instantiation(_)))
        {
            targets.extend(bare_structs);
        }
        if targets.is_empty() {
            continue;
        }
        // CTRL-16: a branch that a test of a type does not select is not
        // read, so what it names is no dependency.
        if reference.is_some_and(|term| program.in_skipped_branch(TermKey::new(owner, term))) {
            continue;
        }
        if let Part::Body(declaration @ (_, position)) = source_part
            && packs.forwarding.contains(&declaration)
        {
            let arms = branches
                .entry(position)
                .or_insert_with(|| crate::values::selected_branches(program, owner));
            if let Some(term) = reference
                && let Some(&arm) = arms
                    .iter()
                    .filter(|&&site| store.contains_term(site, TermKey::new(owner, term)))
                    .min_by_key(|&&site| store.origin(site).written_node_count)
            {
                // Folded uses retain the dependency only in the
                // concrete body whose pack selects this arm (CTRL-16).
                packs
                    .guarded_constants
                    .entry((
                        declaration,
                        Location::new(used.at.file, store.origin(arm).span),
                    ))
                    .or_default()
                    .extend(targets);
                continue;
            }
        }
        found.push((source_part, targets));
    }
    found
}

/// Adds to `parts` each part of module `index` of `program`, with the
/// parts it reads.
fn parts_of(
    program: &Program,
    headers: &HeaderConstants,
    index: usize,
    callbacks: &CallbackUses,
    packs: &mut PackBodies,
    parts: &mut Vec<(Part, Vec<Part>)>,
) {
    let module = &program.modules[index];
    // What each expression of a part reads, gathered by walking it.
    let gather = |expressions: &[&Expr], packs: &mut PackBodies| {
        let mut reads = Vec::new();
        for expression in expressions {
            expression
                .walk(&mut |visited| reads_of(program, visited, callbacks, packs, &mut reads));
        }
        reads
    };
    for (&(declared, slot), value) in headers.range(((index, 0), 0)..((index + 1, 0), 0)) {
        let part = if module.declarations[declared.1].kind == DeclarationKind::Enum {
            Part::Number(declared, slot)
        } else {
            Part::GenericDefault(declared, slot)
        };
        parts.push((part, gather(&[value], packs)));
    }
    for position in 0..module.declarations.len() {
        let declared = (index, position);
        if module.declarations[position].kind == DeclarationKind::Constant {
            parts.push((Part::Constant(declared), vec![Part::ConstantType(declared)]));
        }
        if let Some(Some(value)) = module.constants.get(position) {
            parts.push((Part::Constant(declared), gather(&[&value.value], packs)));
        }
        if let Some(Some(body)) = module.bodies.get(position) {
            let mut reads = Vec::new();
            walk_statements(&body.statements, &mut |visited| {
                reads_of(program, visited, callbacks, packs, &mut reads);
            });
            parts.push((Part::Body(declared), reads));
        }
        // FN-20: a call checks the callee's `expect` lines before its
        // body runs, so what a condition reads the call reads.
        if let Some(lines) = module.expectations.get(position)
            && !lines.lines.is_empty()
        {
            let conditions: Vec<&Expr> = lines.lines.iter().map(|line| &line.condition).collect();
            parts.push((Part::Body(declared), gather(&conditions, packs)));
        }
        let defaults = module.defaults.get(position).map_or(&[][..], Vec::as_slice);
        match module.details.get(position) {
            Some(Detail::Enum(_)) => {
                // TYPE-7: an unnumbered member follows the preceding one.
                let body = program
                    .body_tree
                    .owner(module.declarations[position].typing_owner());
                let members = body
                    .declaration
                    .members
                    .iter()
                    .filter(|member| member.name.is_some());
                for (slot, member) in members.enumerate().skip(1) {
                    if member.default.is_none() {
                        parts.push((
                            Part::Number(declared, slot),
                            vec![Part::Number(declared, slot - 1)],
                        ));
                    }
                }
            }
            Some(Detail::Struct(read)) => {
                // The struct still needs its parents' types (TYPE-4).
                let parents = read
                    .parents
                    .iter()
                    .filter_map(|parent| match parent {
                        Type::Named {
                            module,
                            declaration,
                            ..
                        } => Some(Part::Struct((*module, *declaration))),
                        _ => None,
                    })
                    .collect();
                parts.push((Part::Struct(declared), parents));
                let fields = read
                    .fields
                    .iter()
                    .enumerate()
                    .filter(|(_, field)| field.ty.is_some())
                    .map(|(field, _)| Part::FieldType(declared, field))
                    .collect();
                parts.push((Part::Struct(declared), fields));
                if bare_struct_generic_defaults(program, index, position).is_some() {
                    // Only a bare type uses every default. A constructor
                    // records its own omissions in the typed expression.
                    let all = (0..read.generics.len())
                        .map(|slot| Part::GenericDefault(declared, slot))
                        .collect();
                    parts.push((Part::StructDefaults(declared), all));
                }
                for (field, default) in defaults.iter().enumerate() {
                    if let Some(default) = default {
                        parts.push((
                            Part::FieldDefault(declared, field),
                            gather(&[&default.value], packs),
                        ));
                    }
                }
            }
            _ => {
                for (parameter, default) in defaults.iter().enumerate() {
                    if let Some(default) = default
                        && module.declarations[position].declares_default(default)
                    {
                        // CTRL-16 omits unchecked arms from the default's
                        // HIR. UNIT-8 still counts their written calls, so
                        // recover edges without publishing trial reports.
                        let lexical = if default.needs_pack_specialization() {
                            reread_parameter_default(
                                program,
                                declared,
                                default,
                                ParameterDefaultRead::LexicalDependencies,
                                &mut Diagnostics::new(),
                            )
                        } else {
                            None
                        };
                        let value = &lexical.as_ref().unwrap_or(default).value;
                        parts.push((Part::Default(declared, parameter), gather(&[value], packs)));
                    }
                }
            }
        }
    }

    // A constant named where the typed program keeps only its value: in
    // a type, as a size or a generic value argument.
    parts.extend(named_constants(program, headers, index, packs));
}

/// The cycles of `program`.
fn cycles(
    program: &Program,
    headers: &HeaderConstants,
    callbacks: &CallbackUses,
    diagnostics: &mut Diagnostics,
    has_constant: bool,
    has_default: bool,
) {
    let mut packs = PackBodies::default();
    // The value pass has already bounded this instantiation walk. Do not
    // repeat a walk that it rejected for exceeding the instance limit.
    if !diagnostics
        .as_slice()
        .iter()
        .any(|d| d.code == Code::Catalogued(codes::INSTANCE_LIMIT))
    {
        packs.forwarding = forwarding_bodies(program);
    }
    // Each part of each module, with the parts it reads.
    let mut parts: Vec<(Part, Vec<Part>)> = Vec::new();
    for index in 0..program.modules.len() {
        parts_of(program, headers, index, callbacks, &mut packs, &mut parts);
    }
    packs.add_parts(program, callbacks, &mut parts);

    // A node for each part, made when it is first met: a part nothing
    // was gathered for, a function with no body say, reads nothing.
    let mut graph: DiGraph<Part, ()> = DiGraph::new();
    let mut nodes: HashMap<Part, NodeIndex> = HashMap::new();
    let mut node = |graph: &mut DiGraph<Part, ()>, part: Part| -> NodeIndex {
        *nodes.entry(part).or_insert_with(|| graph.add_node(part))
    };
    for (part, reads) in &parts {
        let from = node(&mut graph, *part);
        for read in reads {
            let target = node(&mut graph, *read);
            // `update_edge` adds the edge once however often it is read.
            graph.update_edge(from, target, ());
        }
    }

    if has_constant {
        report_constants(program, &graph, diagnostics);
    }
    if has_default {
        report_defaults(program, headers, &graph, diagnostics);
    }
}

/// A one-node component cycles only when it has an edge to itself.
fn cyclic<N>(graph: &DiGraph<N, ()>, group: &[NodeIndex]) -> bool {
    group.len() > 1 || graph.contains_edge(group[0], group[0])
}

/// Each cycle among the connected `groups` of `graph`, with the declarations
/// on it, in declaration order. `declaration` gives that of a node.
fn cycles_in<'a, N>(
    graph: &'a DiGraph<N, ()>,
    groups: Vec<Vec<NodeIndex>>,
    declaration: impl Fn(&N) -> Declared + 'a,
) -> impl Iterator<Item = (Vec<NodeIndex>, Vec<Declared>)> + 'a {
    groups
        .into_iter()
        .filter(|group| cyclic(graph, group))
        .map(move |group| {
            let mut declarations: Vec<_> = group
                .iter()
                .map(|&node| declaration(&graph[node]))
                .collect();
            declarations.sort_unstable();
            declarations.dedup();
            (group, declarations)
        })
}

/// UNIT-8: the default of `name` in the declaration `owner`, which is at `at`,
/// depends on itself through the others of `declarations`.
fn default_cycle(
    program: &Program,
    owner: Declared,
    name: &str,
    at: Location,
    declarations: &[Declared],
) -> Diagnostic {
    let declared = &program.modules[owner.0].declarations[owner.1].name;
    let subject = format!("the default of `{name}` in `{declared}`");
    error(
        Category::Name,
        codes::DEFAULT_CYCLE,
        at,
        cycle_message(program, subject, owner, declarations),
        "UNIT-8",
    )
}

/// Name the other declarations on the path. Give an imported
/// declaration's module when its name is outside the subject's module.
fn cycle_message(
    program: &Program,
    subject: String,
    own: Declared,
    declarations: &[Declared],
) -> String {
    let through: Vec<_> = declarations
        .iter()
        .filter(|&&other| other != own)
        .map(|&(module, declaration)| {
            let other = &program.modules[module];
            let name = &other.declarations[declaration].name;
            if module == own.0 {
                format!("`{name}`")
            } else {
                format!("`{name}` of `{}`", other.path)
            }
        })
        .collect();
    if through.is_empty() {
        format!("{subject} depends on itself")
    } else {
        format!(
            "{subject} depends on itself, through {}",
            through.join(" and ")
        )
    }
}

/// UNIT-13: a constant may not depend on itself, even through a default.
fn report_constants(program: &Program, graph: &DiGraph<Part, ()>, diagnostics: &mut Diagnostics) {
    // Parts that read one another are a strongly connected group of the
    // graph. The findings are gathered and then given in the order the
    // constants are declared, whatever order the groups are found in.
    let mut findings = Vec::new();
    for (group, declarations) in cycles_in(graph, kosaraju_scc(graph), |part| part.declaration()) {
        // TYPE-7: when no named constant is involved, report the
        // cyclic number at the member that declares it.
        if !group
            .iter()
            .any(|&part| matches!(graph[part], Part::Constant(_)))
        {
            for &part in &group {
                if let Part::Number(member, slot) = graph[part]
                    && let Detail::Enum(enumeration) = &program.modules[member.0].details[member.1]
                {
                    let number = &enumeration.members[slot];
                    let subject = format!("the number of `{}`", number.name);
                    let message = cycle_message(program, subject, member, &declarations);
                    findings.push((member, slot, number.at, message));
                }
            }
        }
        for &part in &group {
            let Part::Constant(member) = graph[part] else {
                continue;
            };
            let name = &program.modules[member.0].declarations[member.1].name;
            let message = cycle_message(
                program,
                format!("the value of `{name}`"),
                member,
                &declarations,
            );
            findings.push((
                member,
                0,
                program.modules[member.0].declarations[member.1].at,
                message,
            ));
        }
    }
    findings.sort_by_key(|&(member, slot, ..)| (member, slot));
    for (_, _, at, message) in findings {
        diagnostics.emit(error(
            Category::Name,
            codes::CONSTANT_CYCLE,
            at,
            message,
            "UNIT-13",
        ));
    }
}

/// UNIT-8: a default may not require itself. Follow the default's
/// dependencies independently of named-constant cycles (UNIT-13).
fn report_defaults(
    program: &Program,
    headers: &HeaderConstants,
    graph: &DiGraph<Part, ()>,
    diagnostics: &mut Diagnostics,
) {
    let defaults = NodeFiltered::from_fn(graph, |part| {
        !matches!(
            graph[part],
            Part::Constant(_) | Part::ConstantType(_) | Part::Number(..)
        )
    });
    let mut findings = Vec::new();
    for (group, declarations) in
        cycles_in(graph, kosaraju_scc(&defaults), |part| part.declaration())
    {
        for part in group {
            let (member, position) = match graph[part] {
                Part::GenericDefault(member, position) => {
                    let module = &program.modules[member.0];
                    let generics = match &module.details[member.1] {
                        Detail::Callable(signature) => &signature.generics,
                        Detail::Struct(structure) => &structure.generics,
                        _ => continue,
                    };
                    let Some(value) = headers.get(&(member, position)) else {
                        continue;
                    };
                    let name = &generics[position].name;
                    let report = default_cycle(program, member, name, value.at, &declarations);
                    findings.push((member, position, report));
                    continue;
                }
                Part::BoundDefault(member, position, _)
                | Part::Default(member, position)
                | Part::FieldDefault(member, position) => (member, position),
                _ => continue,
            };
            let module = &program.modules[member.0];
            let Some(default) = module
                .defaults
                .get(member.1)
                .and_then(|defaults| defaults.get(position))
                .and_then(Option::as_ref)
            else {
                continue;
            };
            let name = match module.details.get(member.1) {
                Some(Detail::Callable(signature)) => signature
                    .parameters
                    .get(position)
                    .map(|parameter| &parameter.name),
                Some(Detail::Struct(structure)) => {
                    structure.fields.get(position).map(|field| &field.name)
                }
                _ => None,
            };
            let Some(name) = name else { continue };
            let report = default_cycle(program, member, name, default.value.at, &declarations);
            findings.push((member, position, report));
        }
    }
    findings.sort_by_key(|&(member, position, ..)| (member, position));
    findings.dedup_by_key(|entry| entry.2.primary);
    for (_, _, report) in findings {
        diagnostics.emit(report);
    }
}

#[cfg(test)]
mod tests {
    use super::{CallbackUses, PackBodies, parts_of};
    use crate::tests::analyse_files;
    use hgl_diagnostics::Diagnostics;
    use hgl_source::SourceMap;

    /// UNIT-8, FN-17, CTRL-12 (#1879): nested direct anonymous calls in a
    /// field loop keep one reading for each field at each level. Each
    /// reading is walked once for each pass of the callback summary and
    /// once for the cycle graph, not once for each path to it, which
    /// would be `FIELDS ^ (DEPTH - 1)`. A call whose body gives a bare
    /// `null` is not closed into a callee (FN-7), so the kept body is what the
    /// checks read; the counts are above zero so that a closed call, which
    /// they never visit, cannot pass them (#1923).
    #[test]
    fn nested_direct_readings_in_a_field_loop_are_walked_once() {
        const FIELDS: usize = 8;
        const DEPTH: usize = 6;
        let fields: String = (0..FIELDS)
            .map(|field| format!("    f{field}: i64 = {field}\n"))
            .collect();
        let mut condition = "{ f(seed())\nnull }".to_owned();
        for level in 0..DEPTH {
            condition = format!("(fn(v{level}: i64) => {condition})(field)");
        }
        let text = format!(
            "module m\nerrors {{ \"order.lot\" }}\nstruct Row {{\n{fields}}}\n\
             const fn seed(n: i64 = 0) -> i64 => n\n\
             const fn apply(row: Row, f: const fn(i64) -> bool) -> bool\n\
             \x20   expect {{\n\
             \x20       for name, field in row {{\n\
             \x20           {condition}\n\
             \x20       }}\n\
             \x20       true\n\
             \x20   }} raises \"order.lot\"\n\
             => true\n"
        );
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let mut files: Vec<_> = crate::CORE_FILES
            .iter()
            .map(|&(name, text)| sources.add(name, text).unwrap())
            .collect();
        files.push(sources.add("m.hgl", &text).unwrap());
        let program = analyse_files(&sources, &files, &mut diagnostics);
        // The untyped `null` alone is reported (TYPE-14).
        assert!(
            diagnostics
                .as_slice()
                .iter()
                .all(|found| found.code.as_str() == "null.context_type"),
            "{diagnostics:?}"
        );
        let module = program
            .modules
            .iter()
            .position(|module| module.path == "m")
            .expect("the module");
        let readings = program.modules[module].direct_anonymous.len();
        // Each level but the innermost captures `field`, so keeps one
        // reading for each field; the innermost reads none, and keeps one.
        assert_eq!(readings, FIELDS * (DEPTH - 1) + 1);

        let callbacks = CallbackUses::of(&program);
        let summary = callbacks.direct_walks.get();
        // One declaration with a callable parameter, read until nothing
        // changes: a pass that finds the invocation and one that confirms.
        assert!(summary > 0, "no kept body was walked");
        assert!(summary <= 2 * readings, "{summary} walks of {readings}");
        let mut packs = PackBodies::default();
        let mut parts = Vec::new();
        for index in 0..program.modules.len() {
            parts_of(
                &program,
                &Default::default(),
                index,
                &callbacks,
                &mut packs,
                &mut parts,
            );
        }
        let graph = callbacks.direct_walks.get() - summary;
        assert!(graph > 0, "no kept body was walked");
        assert!(graph <= readings, "{graph} walks of {readings}");
    }
}
