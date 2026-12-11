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
//! * of a callable parameter, the static function the caller supplied
//!   where the body invokes it (FN-17);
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

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet, VecDeque};

use hgl_diagnostics::{Category, Code, Diagnostics, Location};
use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode};
use hgl_source::{FileId, Span};
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::NodeFiltered;

use crate::hir::{Callee, Expr, ExprKind, Value, walk_statements};
use crate::program::{Binding, DeclarationKind, Program, Role};
use crate::syntax::{bare_struct_generic_defaults, default_of, parameters, type_child};
use crate::syntax::{child, name_node_for_span, pack_key_branches, tokens};
use crate::syntax::{is_unevaluated_type_query_use, literal};
use crate::types::{Detail, NamedKind, Type};
use crate::values::{
    ForwardingInstance, ParameterDefaultRead, has_forwarded_calls, reread_parameter_default,
};
use crate::{codes, error};
use callbacks::CallbackUses;

/// Reports cyclic constants at their names and cyclic defaults at their
/// expressions. It reads the typed program, after the pass that types it.
pub(crate) fn check(program: &Program, diagnostics: &mut Diagnostics) {
    let has_constant = program.modules.iter().any(|module| {
        module
            .declarations
            .iter()
            .any(|declaration| declaration.kind == DeclarationKind::Constant)
    });
    let has_default = program
        .modules
        .iter()
        .any(|module| module.defaults.iter().flatten().any(Option::is_some));
    if has_constant || has_default {
        cycles(program, diagnostics, has_constant, has_default);
    }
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
    /// A struct's declaration, including the types of its fields and parents.
    Struct(Declared),
    /// The type written for one of a struct's own fields, by its declared
    /// position. `type(L.field)` reads it without the rest of the struct
    /// (TYPE-18).
    FieldType(Declared, usize),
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
            | Part::Default(declaration, _)
            | Part::Struct(declaration)
            | Part::FieldType(declaration, _)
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
    guarded_constants: HashMap<(Declared, Location), Vec<Part>>,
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
        ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    ..
                }
                | Callee::Candidate {
                    module,
                    declaration,
                    ..
                },
            arguments,
            ..
        } => {
            let called = (*module, *declaration);
            let body = packs.body_of(program, called, visited);
            let mut callback_reads = Vec::new();
            for (target, supplied) in callbacks.of_call(called, arguments) {
                if let Some(target) = target.declaration() {
                    callback_reads.push(Part::Body(target));
                    read_callback_defaults(program, target, supplied, &mut callback_reads);
                } else if let Callee::Anonymous(function) = target {
                    walk_statements(&function.body.statements, &mut |value| {
                        reads_of(program, value, callbacks, packs, &mut callback_reads);
                    });
                }
            }
            reads.push(packs.bound_body(called, body, callback_reads));
            read_parameter_defaults(
                program,
                called,
                |position| {
                    arguments
                        .iter()
                        .any(|argument| argument.parameter == Some(position))
                },
                reads,
            );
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
            callee: Callee::Unread | Callee::UnreadWithConnection,
            ..
        } => {
            // UNIT-8: a directly invoked anonymous function, read through
            // its kept body, including a branch that never runs.
            for statements in callbacks.direct_bodies(program, visited.at) {
                walk_statements(statements, &mut |value| {
                    reads_of(program, value, callbacks, packs, reads);
                });
            }
        }
        ExprKind::Construct {
            module,
            declaration,
            arguments,
            ..
        } => {
            reads.push(Part::Struct((*module, *declaration)));
            let Some(Detail::Struct(structure)) =
                program.modules[*module].details.get(*declaration)
            else {
                return;
            };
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
        _ => {}
    }
}

/// FN-18: a callback invocation supplies only ordinary parameters. Map
/// its argument slots to the declaration positions used by UNIT-8 defaults.
fn read_callback_defaults(
    program: &Program,
    called: Declared,
    supplied: &[usize],
    reads: &mut Vec<Part>,
) {
    let Some(Detail::Callable(signature)) = program.modules[called.0].details.get(called.1) else {
        return;
    };
    let ordinary = signature
        .parameters
        .iter()
        .enumerate()
        .filter(|(_, parameter)| !parameter.configuration);
    let supplied_positions: Vec<_> = ordinary
        .enumerate()
        .filter_map(|(slot, (position, _))| supplied.contains(&slot).then_some(position))
        .collect();
    read_parameter_defaults(
        program,
        called,
        |position| supplied_positions.contains(&position),
        reads,
    );
}

/// UNIT-8: a call reads the default of each parameter it leaves out.
fn read_parameter_defaults(
    program: &Program,
    called: Declared,
    supplied: impl Fn(usize) -> bool,
    reads: &mut Vec<Part>,
) {
    let defaults = program.modules[called.0]
        .defaults
        .get(called.1)
        .into_iter()
        .flatten();
    for (position, default) in defaults.enumerate() {
        if default.is_some() && !supplied(position) {
            reads.push(Part::Default(called, position));
        }
    }
}

/// The members a struct declaration writes, in the order of
/// `StructType::fields`: each `StructMember` that has a name.
fn struct_members(declaration: &SyntaxNode) -> impl Iterator<Item = SyntaxNode> {
    declaration
        .children()
        .filter(|member| member.kind() == SyntaxKind::StructMember)
        .filter(|member| tokens(member).next().is_some())
}

/// TYPE-18 and UNIT-13: the field types a cold query of `constant`
/// reads through the members it selects. `type(L.items)` is the
/// declared type of `items`, so it reads the constants written in that
/// field's type as well as `L`'s declared type, and an index on the way
/// selects an element type: `type(L.boxes[0].items)` reads the type of
/// `items` too. `type(L)` reads no field.
/// `node` is the name of `constant` in the query's operand.
fn queried_field_types(program: &Program, constant: Declared, node: &SyntaxNode) -> Vec<Part> {
    let Some(Detail::Constant(declared)) = program.modules[constant.0].details.get(constant.1)
    else {
        return Vec::new();
    };
    let mut ty = declared.clone();
    let mut reads = Vec::new();
    let mut base = node.clone();
    while let Some(parent) = base.parent() {
        match parent.kind() {
            SyntaxKind::ParenExpr => {}
            // `base.name`, where `base` is the value read so far.
            SyntaxKind::MemberExpr if parent.children().next().as_ref() == Some(&base) => {
                // The member's name is the last token: any word (LEX-9).
                let Some(name) = tokens(&parent).last() else {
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
                    .position(|member| member.name == name.text())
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
            SyntaxKind::IndexExpr if parent.children().next().as_ref() == Some(&base) => {
                let Some(next) = indexed_type(&ty, &parent) else {
                    break;
                };
                ty = next;
            }
            _ => break,
        }
        base = parent;
    }
    reads
}

/// The type `index` selects from a value of type `ty`: a list's element,
/// a dictionary's value, or the tuple element a literal position names.
/// `None` for anything else, which ends a cold query's member walk.
fn indexed_type(ty: &Type, index: &SyntaxNode) -> Option<Type> {
    match ty {
        Type::List { element, .. } => Some(element.as_ref().clone()),
        Type::Dict { value, .. } => Some(value.as_ref().clone()),
        Type::Tuple(elements) => {
            // The position operand: the index node's second child.
            let position = index.children().nth(1)?;
            if position.kind() != SyntaxKind::Literal {
                return None;
            }
            let token = tokens(&position).next()?;
            let (Value::Int(position), _) = literal(&token)? else {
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

/// Each name of module `index` of `program` that is bound to a
/// constant, of that module or of one it imports: the part it is
/// written in, and the constant.
///
/// A name read as a value is in the typed program already. This adds
/// the ones the typed program has folded to their values: a size, and a
/// generic value argument (GEN-8).
fn named_constants(
    program: &Program,
    index: usize,
    packs: &mut PackBodies,
) -> Vec<(Part, Vec<Part>)> {
    let module = &program.modules[index];
    // Within each file, order source ranges separately for ordinary
    // declarations and example-local declarations. An example's code
    // shares the positions of its owner's comment (SDOC-6).
    let mut written = HashMap::new();
    for (position, declaration) in module.declarations.iter().enumerate() {
        let in_example = declaration
            .test_owner
            .is_some_and(|test| module.tests[test].documentation_example);
        written
            .entry((module.files[declaration.file].file, in_example))
            .or_insert_with(Vec::new)
            .push((declaration.syntax.syntax_node().span(), position));
    }
    for declarations in written.values_mut() {
        declarations.sort_unstable();
    }
    // Where each function writes the default of each of its parameters.
    let defaults: Vec<Vec<Option<Span>>> = module
        .declarations
        .iter()
        .map(|declaration| {
            parameters(declaration.syntax.syntax_node())
                .iter()
                .map(|parameter| default_of(parameter).map(|default| default.span()))
                .collect()
        })
        .collect();
    // The part a name at `at` of `file` is written in.
    let owner = |file: FileId, at: u32, in_example: bool| -> Option<Part> {
        let declarations = written.get(&(file, in_example))?;
        // `partition_point` gives how many start at or before `at`: the
        // last of them is the only one that can hold it.
        let before = declarations.partition_point(|&(span, _)| span.start <= at);
        let &(span, position) = declarations.get(before.checked_sub(1)?)?;
        if at >= span.end {
            return None;
        }
        let declared = (index, position);
        if module.declarations[position].kind == DeclarationKind::Constant {
            return Some(Part::Constant(declared));
        }
        if let Some(Detail::Struct(structure)) = module.details.get(position) {
            let field = structure.fields.iter().position(|field| {
                field
                    .default_at
                    .is_some_and(|default| default.span.start <= at && at < default.span.end)
            });
            if let Some(field) = field {
                return Some(Part::FieldDefault(declared, field));
            }
            // A name in a field's written type is read by that field's
            // type, which the struct reads in turn.
            let field = struct_members(module.declarations[position].syntax.syntax_node())
                .position(|member| {
                    type_child(&member).is_some_and(|written| {
                        let span = written.span();
                        span.start <= at && at < span.end
                    })
                });
            return Some(match field {
                Some(field) => Part::FieldType(declared, field),
                None => Part::Struct(declared),
            });
        }
        let default = defaults[position]
            .iter()
            .position(|default| default.is_some_and(|span| span.start <= at && at < span.end));
        Some(match default {
            Some(parameter) => Part::Default(declared, parameter),
            None => Part::Body(declared),
        })
    };

    let mut found = Vec::new();
    let mut branches = HashMap::<usize, Vec<Span>>::new();
    let uses_by_site = OnceCell::<HashMap<(FileId, u32, bool), &Binding>>::new();
    for used in &module.uses {
        let Binding::Declarations {
            module: bound,
            declarations,
        } = &used.binding
        else {
            continue;
        };
        let constants: Vec<Part> = declarations
            .iter()
            .filter(|&&declaration| {
                program.modules[*bound].declarations[declaration].kind == DeclarationKind::Constant
            })
            .map(|&declaration| Part::Constant((*bound, declaration)))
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
        if let Some(part) = owner(used.at.file, used.at.span.start, used.documentation_example) {
            let declaration_syntax = module.declarations[part.declaration().1]
                .syntax
                .syntax_node();
            let in_constant_type = matches!(part, Part::Constant(_))
                && type_child(declaration_syntax).is_some_and(|written| {
                    let span = written.span();
                    span.start <= used.at.span.start && used.at.span.end <= span.end
                });
            let in_struct_generic_defaults = matches!(part, Part::Struct(declared)
                if bare_struct_generic_defaults(program, declared.0, declared.1).is_some())
                && child(declaration_syntax, SyntaxKind::GenericParams).is_some_and(|params| {
                    let span = params.span();
                    span.start <= used.at.span.start && used.at.span.end <= span.end
                });
            let source_part = if in_constant_type {
                Part::ConstantType(part.declaration())
            } else if in_struct_generic_defaults {
                Part::StructDefaults(part.declaration())
            } else {
                part
            };
            let node = name_node_for_span(declaration_syntax, used.at.span);
            let mut targets = if !constants.is_empty() {
                if let Some(node) = &node {
                    let binding = |file: FileId, offset: u32| {
                        let table = uses_by_site.get_or_init(|| {
                            module
                                .uses
                                .iter()
                                .map(|item| {
                                    (
                                        (
                                            item.at.file,
                                            item.at.span.start,
                                            item.documentation_example,
                                        ),
                                        &item.binding,
                                    )
                                })
                                .collect()
                        });
                        table
                            .get(&(file, offset, used.documentation_example))
                            .copied()
                    };
                    // TYPE-18: a cold `type(e)` query reads the operand's declared
                    // type without evaluating its constant value.
                    if is_unevaluated_type_query_use(program, used.at.file, &binding, node) {
                        constants
                            .into_iter()
                            .flat_map(|target| match target {
                                Part::Constant(declared) => {
                                    let mut reads = vec![Part::ConstantType(declared)];
                                    reads.extend(queried_field_types(program, declared, node));
                                    reads
                                }
                                other => vec![other],
                            })
                            .collect()
                    } else {
                        constants
                    }
                } else {
                    constants
                }
            } else {
                Vec::new()
            };
            // GEN-2: a bare `NamedType` for a struct with generic value defaults
            // applies those defaults when forming the declared type.
            if !bare_structs.is_empty()
                && let Some(node) = &node
                && node.kind() == SyntaxKind::NamedType
                && child(node, SyntaxKind::GenericArgs).is_none()
                && !node.ancestors().any(|ancestor| {
                    matches!(
                        ancestor.kind(),
                        SyntaxKind::RequiresClause | SyntaxKind::InstantiateDecl
                    )
                })
            {
                targets.extend(bare_structs);
            }
            if targets.is_empty() {
                continue;
            }
            if let Part::Body(declaration @ (_, position)) = source_part
                && packs.forwarding.contains(&declaration)
            {
                let arms = branches.entry(position).or_insert_with(|| {
                    pack_key_branches(module.declarations[position].syntax.syntax_node())
                        .map(|arm| arm.span())
                        .collect()
                });
                let at = used.at;
                let arm = arms
                    .iter()
                    .filter(|span| span.start <= at.span.start && at.span.end <= span.end)
                    .min_by_key(|span| span.end - span.start);
                if let Some(arm) = arm {
                    // Folded uses retain the dependency only in the
                    // concrete body whose pack selects this arm (CTRL-16).
                    packs
                        .guarded_constants
                        .entry((declaration, Location::new(at.file, *arm)))
                        .or_default()
                        .extend(targets);
                    continue;
                }
            }
            found.push((source_part, targets));
        }
    }
    found
}

/// Adds to `parts` each part of module `index` of `program`, with the
/// parts it reads.
fn parts_of(
    program: &Program,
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
        let defaults = module.defaults.get(position).map_or(&[][..], Vec::as_slice);
        match module.details.get(position) {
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
                    parts.push((Part::Struct(declared), vec![Part::StructDefaults(declared)]));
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
                    if let Some(default) = default {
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
    parts.extend(named_constants(program, index, packs));
}

/// The cycles of `program`.
fn cycles(program: &Program, diagnostics: &mut Diagnostics, has_constant: bool, has_default: bool) {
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
    let callbacks = CallbackUses::of(program);
    let mut parts: Vec<(Part, Vec<Part>)> = Vec::new();
    for index in 0..program.modules.len() {
        parts_of(program, index, &callbacks, &mut packs, &mut parts);
    }
    packs.add_parts(program, &callbacks, &mut parts);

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
        report_defaults(program, &graph, diagnostics);
    }
}

/// A one-node component cycles only when it has an edge to itself.
fn cyclic(graph: &DiGraph<Part, ()>, group: &[NodeIndex]) -> bool {
    group.len() > 1 || graph.contains_edge(group[0], group[0])
}

/// Each declaration on a cycle, in declaration order.
fn declarations_on(graph: &DiGraph<Part, ()>, group: &[NodeIndex]) -> Vec<Declared> {
    let mut declarations: Vec<_> = group
        .iter()
        .map(|&part| graph[part].declaration())
        .collect();
    declarations.sort_unstable();
    declarations.dedup();
    declarations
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
    let mut findings: Vec<(Declared, String)> = Vec::new();
    for group in kosaraju_scc(graph) {
        if !cyclic(graph, &group) {
            continue;
        }
        let declarations = declarations_on(graph, &group);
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
            findings.push((member, message));
        }
    }
    findings.sort();
    for ((module, declaration), message) in findings {
        diagnostics.emit(error(
            Category::Name,
            codes::CONSTANT_CYCLE,
            program.modules[module].declarations[declaration].at,
            message,
            "UNIT-13",
        ));
    }
}

/// UNIT-8: a default may not require itself. Follow the default's
/// dependencies independently of named-constant cycles (UNIT-13).
fn report_defaults(program: &Program, graph: &DiGraph<Part, ()>, diagnostics: &mut Diagnostics) {
    let defaults = NodeFiltered::from_fn(graph, |part| {
        !matches!(
            graph[part],
            Part::Constant(_) | Part::ConstantType(_) | Part::StructDefaults(_)
        )
    });
    let mut findings = Vec::new();
    for group in kosaraju_scc(&defaults) {
        if !cyclic(graph, &group) {
            continue;
        }
        let declarations = declarations_on(graph, &group);
        for part in group {
            let (member, position) = match graph[part] {
                Part::Default(member, position) | Part::FieldDefault(member, position) => {
                    (member, position)
                }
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
            let owner = &module.declarations[member.1].name;
            let subject = format!("the default of `{name}` in `{owner}`");
            let message = cycle_message(program, subject, member, &declarations);
            findings.push((member, position, default.value.at, message));
        }
    }
    findings.sort_by_key(|&(member, position, ..)| (member, position));
    for (_, _, at, message) in findings {
        diagnostics.emit(error(
            Category::Name,
            codes::DEFAULT_CYCLE,
            at,
            message,
            "UNIT-8",
        ));
    }
}
