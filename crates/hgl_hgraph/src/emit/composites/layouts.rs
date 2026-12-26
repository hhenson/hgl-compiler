//! Writes struct declarations, templates, layouts and their C++ traits.

use std::collections::{BTreeSet, HashMap};

use hgl_analyser::{
    Argument as GenericArgument, ConstantValue, Detail, GenericKind, GenericParameter, NamedKind,
    Program, Type,
};
use hgl_diagnostics::Location;
use hgl_lower::types::inherited;

use crate::emit::Emitter;
use crate::emit::composites::changes_whole;
use crate::emit::expressions::integer_literal;
use crate::emit::names::{self, identifier, module_namespace};
use crate::emit::reasons;
use crate::emit::types::{Declaring, cpp_type, cpp_type_in, cpp_type_in_with, enum_member};
use crate::emit::values::INDENT;
use crate::runtime;

/// What the types header of a module holds of one struct it declares:
/// what goes where, as `assemble` puts the header together. A struct may
/// name a type declared after it (UNIT-6), and its definition needs the
/// definition of each it holds before it, so the definitions are put in
/// the order of what they hold.
#[derive(Debug, Default)]
pub(crate) struct Layout {
    /// The struct's position among the module's declarations.
    pub(crate) declaration: usize,
    /// Its forward declaration, in the module's namespace, before every
    /// definition.
    pub(crate) forward: String,
    /// Its delta's, in the namespace `d_` of the module's.
    pub(crate) delta_forward: String,
    /// What is said of it at the global namespace before the definitions:
    /// its delta (`hglrt::delta_of`) and the structs it inherits from
    /// (`hglrt::parents`).
    pub(crate) parents: String,
    /// Its definition and its delta's, in the module's namespace.
    pub(crate) definition: String,
    /// What is said of it at the global namespace after every
    /// definition: its fields (`hglrt::fields`) and its hash
    /// (`std::hash`).
    pub(crate) traits: String,
    /// The module's structs its definition needs defined before it: each
    /// it holds, and for an abstract one each it inherits from.
    pub(crate) holds: BTreeSet<usize>,
}

type Decl = (usize, usize);
type KeepsEntry<T> = (Vec<GenericArgument>, T);

/// Shared memo and cycle-tracking state for [`template_keeps`] across
/// recursive type checks and delta probes (#2800).
pub(in crate::emit) struct Keeps {
    /// Final `template_keeps` answers that did not depend on an active
    /// ancestor, grouped by struct declaration `(module, declaration)`.
    results: HashMap<Decl, Vec<KeepsEntry<bool>>>,
    /// Applications currently on the recursion stack, mapped to their stack
    /// depth, grouped by struct declaration.
    active: HashMap<Decl, Vec<KeepsEntry<usize>>>,
    /// Tentative `true` results that assumed an active ancestor at the stored
    /// depth (`dep < depth_when_checked`), reused within the cycle and either
    /// promoted to `results` if the ancestor closes cleanly or discarded if it
    /// fails.
    tentative: HashMap<Decl, Vec<KeepsEntry<usize>>>,
    /// Insertion order of `tentative` entries by declaration, so a frame can
    /// promote or discard the suffix created inside its subtree in O(1) each.
    tentative_stack: Vec<Decl>,
    /// Current recursion depth in `active`.
    depth: usize,
    /// Shallowest active depth depended on by the current frame (including
    /// through nested `cpp_type_in_with` calls), or `usize::MAX` if none.
    dep_depth: usize,
}

impl Default for Keeps {
    fn default() -> Self {
        Self {
            results: HashMap::new(),
            active: HashMap::new(),
            tentative: HashMap::new(),
            tentative_stack: Vec::new(),
            depth: 0,
            dep_depth: usize::MAX,
        }
    }
}

/// The C++ type of the application of the struct `(module, declaration)`
/// to `arguments` (TYPE-3): its name, and the arguments of its template.
/// `within` is as `types::cpp_type_in` has it. `None` where an argument
/// is not written yet.
pub(in crate::emit) fn struct_type(
    program: &Program,
    (module, declaration): (usize, usize),
    arguments: &[GenericArgument],
    within: Option<Declaring>,
    keeps: &mut Keeps,
) -> Option<String> {
    let name = names::declared_type(
        &program.modules[module].declarations[declaration],
        declaration,
    );
    let namespace = module_namespace(&program.modules[module].path);
    Some(format!(
        "{namespace}::{name}{}",
        template_arguments(
            program,
            (module, declaration),
            arguments,
            within,
            false,
            keeps
        )?
    ))
}

/// The C++ type of the delta of the struct `(module, declaration)`
/// applied to `arguments` (TYPE-16): the struct of that name in the
/// namespace `d_` of its module's, which no HGL name gives.
pub(super) fn struct_delta_type(
    program: &Program,
    (module, declaration): (usize, usize),
    arguments: &[GenericArgument],
    within: Option<Declaring>,
    keeps: &mut Keeps,
) -> Option<String> {
    let declared = &program.modules[module].declarations[declaration];
    // TYPE-6, TYPE-16: a struct that holds itself, or reaches a self-holding
    // struct outside `atomic<...>`, has no delta of its own
    // (`struct_declaration`), so one is not written.
    if lacks_delta_for_recursion(program, (module, declaration)) {
        return None;
    }
    if program
        .holds_type_value(&Type::Named {
            name: declared.name.clone(),
            module,
            declaration,
            arguments: arguments.to_vec(),
            kind: hgl_analyser::NamedKind::Struct,
        })
        .ok()?
    {
        return None;
    }
    let name = names::declared_type(
        &program.modules[module].declarations[declaration],
        declaration,
    );
    let namespace = module_namespace(&program.modules[module].path);
    Some(format!(
        "{namespace}::d_::{name}{}",
        template_arguments(
            program,
            (module, declaration),
            arguments,
            within,
            true,
            keeps
        )?
    ))
}

/// True where the struct application `ty` has an emitted C++ delta layout
/// (`hglrt::delta_of<S>`, TYPE-6, TYPE-16, TYPE-18): the struct does not hold
/// itself, neither its declared fields nor this application holds a `Type`
/// value, each declared field's delta property has a C++ type, and the
/// application's C++ delta type is written.
pub(in crate::emit) fn has_delta(program: &Program, ty: &Type) -> bool {
    let Type::Named {
        module,
        declaration,
        arguments,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return false;
    };
    let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
        return false;
    };
    if !read
        .members
        .iter()
        .all(|member| program.holds_type_value(&member.ty) == Ok(false))
    {
        return false;
    }
    let mut keeps = Keeps::default();
    if struct_delta_type(
        program,
        (*module, *declaration),
        arguments,
        None,
        &mut keeps,
    )
    .is_none()
    {
        return false;
    }
    let queries = layout_queries(program, (*module, *declaration));
    let delta = Declaring {
        queries: &queries,
        delta: true,
    };
    read.members.iter().all(|member| {
        cpp_type_in_with(program, &property_type(&member.ty), Some(delta), &mut keeps).is_some()
    })
}

/// `<A, B>` of a struct's generic `arguments`, or nothing for a struct
/// with no generic parameters. `None` where one is not written yet, and
/// where the struct takes a pack the target does not write (`pack_shape`).
/// Each is written in the template's order (`template_order`), the pack's
/// types after the others (GEN-10). `delta` where they are the arguments of
/// the struct's delta ([`delta_argument`]).
fn template_arguments(
    program: &Program,
    struct_of: (usize, usize),
    arguments: &[GenericArgument],
    within: Option<Declaring>,
    delta: bool,
    keeps: &mut Keeps,
) -> Option<String> {
    let queries = within.map(|declaring| declaring.queries);
    let Some(Detail::Struct(read)) = program.modules[struct_of.0].details.get(struct_of.1) else {
        return None;
    };
    if read.generics.is_empty() {
        return Some(String::new());
    }
    let shape = pack_shape(read);
    let fixed = read.generics.len() - usize::from(shape == PackShape::One);
    if shape == PackShape::Unsupported
        || (shape == PackShape::One && arguments.len() < fixed)
        || (shape == PackShape::Plain && arguments.len() != fixed)
        || (shape == PackShape::One && !layout_queries(program, struct_of).is_empty())
    {
        return None;
    }
    if program.splits_pack(read, arguments) || !template_keeps(program, struct_of, arguments, keeps)
    {
        return None;
    }
    // Each of a pack's arguments is a C++ template argument, written as
    // the pack's own parameter would be, and one that is a pack the
    // template passes on is all its types.
    let written: Option<Vec<String>> = template_order(&read.generics)
        .flat_map(|slot| {
            arguments[read.taken(slot, arguments.len())]
                .iter()
                .map(move |argument| (&read.generics[slot], argument))
        })
        .map(|(generic, argument)| match argument {
            GenericArgument::Type(ty) => {
                let written = if delta {
                    delta_argument(program, ty, within, keeps)
                } else {
                    cpp_type_in_with(program, ty, within, keeps)
                }?;
                Some(if within.is_some() && names_pack(program, ty) {
                    format!("{written}...")
                } else {
                    written
                })
            }
            GenericArgument::NoResult => None,
            GenericArgument::Constant(constant) => {
                constant_argument(program, &constant.value, &generic.kind, queries)
            }
        })
        .collect();
    let mut written = written?;
    let bindings = read.single_arguments(arguments);
    for reflected in layout_queries(program, struct_of) {
        let applied = program.checked_layout_query(&reflected, &bindings);
        written.push(type_tag(&applied, queries)?);
    }
    Some(format!("<{}>", written.join(", ")))
}

/// The type argument `ty` of a struct as the template of the struct's delta
/// is given it. TYPE-3, TYPE-9, TYPE-16: a value of `Box<atomic<Quote>>` is
/// one of `Box<Quote>`, and the two deltas differ, as an atomic's is the
/// whole value. An argument that holds an atomic is so given with its own
/// delta, `hglrt::applied_t<V, D>`, which is V where D is V's own: a
/// parameter of the struct being declared may be given either.
fn delta_argument(
    program: &Program,
    ty: &Type,
    within: Option<Declaring>,
    keeps: &mut Keeps,
) -> Option<String> {
    if let Type::Parameter { name, .. } = ty
        && within.is_some()
    {
        return Some(names::template_parameter(name));
    }
    let value = cpp_type_in_with(program, ty, within, keeps)?;
    if !changes_whole(ty) {
        return Some(value);
    }
    Some(format!(
        "::{}::applied_t<{value}, {}>",
        runtime::NAMESPACE,
        cpp_type_in_with(program, &Type::delta(ty.clone()), within, keeps)?
    ))
}

/// True where the C++ template preserves the HGL struct's identity and
/// layout for these `arguments`. The target declines these applications:
///
/// * An argument that holds an atomic, `Box<atomic<Quote>>`, of a struct
///   with the parameter inside a `delta<...>`: the struct's value differs
///   then too, `delta<atomic<Quote>>` being a `Quote`, where its C++
///   template is given the value the atomic holds.
/// * A field written `T?` whose `T` is given an atomic: the `?` then marks
///   a field that may be left out and is no part of its delta (TYPE-16),
///   where the template's delta would be the nullable's.
/// * An argument that holds an atomic, of a struct with a list or a
///   dictionary whose member's delta has no C++ type, `list<Tree<T>>` of a
///   `Tree` that holds itself (TYPE-6): the template takes the library's
///   default there (`member_delta`), which is of the value the atomic holds.
/// * A window in a type argument becomes a list of samples in C++.
///   This loses the window's bounds (TYPE-3, TYPE-11) and gives the
///   template a list delta where HGL requires the arrival (TYPE-16).
/// * A field written `T?`, or one that holds `T` under an `atomic<...>`,
///   whose `T` is given a nullable, `i64?` or `list<i64>?`: HGL keeps one
///   nullable for `T?` (TYPE-14: the suffix makes no nullable of a
///   nullable), and for `atomic<W?>` its delta's property is the optional
///   `delta<atomic<W?>>?` (TYPE-16), where the template's would be an
///   optional of an optional.
/// * A field written `T?` whose `T` is given a struct that holds itself
///   (TYPE-6): the application's field is `hglrt::recursive<S>`, where
///   the template's is an optional of it.
///
/// A field that names another generic struct is checked as that struct's
/// application, its arguments given ours: `keeps` shares completed answers
/// and active applications across delta probes and nested walks (#2800).
fn template_keeps(
    program: &Program,
    struct_of: (usize, usize),
    arguments: &[GenericArgument],
    keeps: &mut Keeps,
) -> bool {
    if let Some(cached) = keeps
        .results
        .get(&struct_of)
        .and_then(|entries| {
            entries
                .iter()
                .find(|(given, _)| given.as_slice() == arguments)
        })
        .map(|(_, kept)| *kept)
    {
        return cached;
    }
    if let Some(depth) = keeps
        .active
        .get(&struct_of)
        .and_then(|entries| {
            entries
                .iter()
                .find(|(given, _)| given.as_slice() == arguments)
        })
        .map(|(_, depth)| *depth)
    {
        keeps.dep_depth = keeps.dep_depth.min(depth);
        return true;
    }
    if let Some(dep) = keeps
        .tentative
        .get(&struct_of)
        .and_then(|entries| {
            entries
                .iter()
                .find(|(given, _)| given.as_slice() == arguments)
        })
        .map(|(_, dep)| *dep)
    {
        keeps.dep_depth = keeps.dep_depth.min(dep);
        return true;
    }
    let my_depth = keeps.depth;
    let outer_dep = keeps.dep_depth;
    let tentative_start = keeps.tentative_stack.len();
    keeps.depth += 1;
    keeps.dep_depth = usize::MAX;
    keeps
        .active
        .entry(struct_of)
        .or_default()
        .push((arguments.to_vec(), my_depth));

    let kept = template_keeps_body(program, struct_of, arguments, keeps);

    if let Some(entries) = keeps.active.get_mut(&struct_of) {
        entries.pop();
    }
    keeps.depth -= 1;
    let my_dep = keeps.dep_depth;
    if !kept {
        // Discard tentative `true` entries created inside this failing frame:
        // they may have assumed this frame succeeded.
        for decl in keeps.tentative_stack.drain(tentative_start..).rev() {
            if let Some(entries) = keeps.tentative.get_mut(&decl) {
                entries.pop();
            }
        }
        keeps
            .results
            .entry(struct_of)
            .or_default()
            .push((arguments.to_vec(), false));
        keeps.dep_depth = outer_dep;
    } else if my_dep >= my_depth {
        // No strict ancestor was assumed: this frame and every tentative entry
        // created inside its closed subgraph are finally `true`.
        for decl in keeps.tentative_stack.drain(tentative_start..).rev() {
            if let Some(entries) = keeps.tentative.get_mut(&decl)
                && let Some((args, _)) = entries.pop()
            {
                keeps.results.entry(decl).or_default().push((args, true));
            }
        }
        keeps
            .results
            .entry(struct_of)
            .or_default()
            .push((arguments.to_vec(), true));
        keeps.dep_depth = outer_dep;
    } else {
        // Retain this tentative `true` while the ancestor at `my_dep` remains
        // active so siblings in the same cycle reuse it in O(1).
        keeps
            .tentative
            .entry(struct_of)
            .or_default()
            .push((arguments.to_vec(), my_dep));
        keeps.tentative_stack.push(struct_of);
        keeps.dep_depth = outer_dep.min(my_dep);
    }
    kept
}

fn template_keeps_body(
    program: &Program,
    struct_of: (usize, usize),
    arguments: &[GenericArgument],
    keeps: &mut Keeps,
) -> bool {
    let Some(Detail::Struct(read)) = program.modules[struct_of.0].details.get(struct_of.1) else {
        return true;
    };
    let members = &read.members;
    // The arguments the parameter declared at `at` takes, a pack's each.
    let given_to = |at: Location| {
        read.generics
            .iter()
            .position(|generic| generic.at == at)
            .map_or(&[][..], |slot| {
                &arguments[read.taken(slot, arguments.len())]
            })
    };
    fn holds_window(ty: &Type) -> bool {
        match ty {
            Type::RollingWindow { .. } => true,
            Type::Delta(of) => holds_window(of),
            Type::Named { arguments, .. } => arguments.iter().any(
                |argument| matches!(argument, GenericArgument::Type(inner) if holds_window(inner)),
            ),
            Type::Nullable(inner)
            | Type::List { element: inner, .. }
            | Type::Set(inner)
            | Type::Atomic(inner) => holds_window(inner),
            Type::Dict { key, value } => holds_window(key) || holds_window(value),
            Type::Tuple(positions) => positions.iter().any(holds_window),
            Type::Result { value, error } => holds_window(value) || holds_window(error),
            _ => false,
        }
    }
    /// The generic parameters `ty` writes `T?` of, at any depth, and each
    /// under an `atomic<...>`: a nullable given `T?` keeps one nullable
    /// (TYPE-14), and one given `atomic<T>` has the atomic's optional
    /// delta (TYPE-16), where the template would hold an optional of an
    /// optional.
    fn made_nullable(ty: &Type, found: &mut Vec<Location>) {
        match ty {
            Type::Nullable(inner) => {
                if let Type::Parameter { at, .. } = &**inner {
                    found.push(*at);
                }
                made_nullable(inner, found);
            }
            Type::Atomic(inner) => {
                let mut every = |part: &Type| {
                    if let Type::Parameter { at, .. } = part {
                        found.push(*at);
                    }
                };
                walk_types(inner, &mut every);
                made_nullable(inner, found);
            }
            Type::Named { arguments, .. } => {
                for argument in arguments {
                    if let GenericArgument::Type(inner) = argument {
                        made_nullable(inner, found);
                    }
                }
            }
            Type::List { element: inner, .. } | Type::Set(inner) | Type::Delta(inner) => {
                made_nullable(inner, found)
            }
            Type::Dict { key, value }
            | Type::Result {
                value: key,
                error: value,
            } => {
                made_nullable(key, found);
                made_nullable(value, found);
            }
            Type::Tuple(positions) => {
                for position in positions {
                    made_nullable(position, found);
                }
            }
            _ => {}
        }
    }
    if arguments
        .iter()
        .any(|argument| matches!(argument, GenericArgument::Type(ty) if holds_window(ty)))
    {
        return false;
    }
    for ty in members.iter().map(|member| &member.ty).chain(&read.parents) {
        let mut kept = true;
        walk_types(ty, &mut |part| match part {
            Type::Nullable(payload) => {
                if let Type::Parameter { at, .. } = &**payload
                    && given_to(*at)
                        .iter()
                        .any(|given| matches!(given, GenericArgument::Type(Type::Atomic(_))))
                {
                    kept = false;
                }
            }
            Type::Delta(of) => walk_types(of, &mut |inner| {
                if let Type::Parameter { at, .. } = inner
                    && given_to(*at).iter().any(
                        |given| matches!(given, GenericArgument::Type(given) if holds_atomic(given)),
                    )
                {
                    kept = false;
                }
            }),
            _ => {}
        });
        if !kept {
            return false;
        }
    }
    if arguments
        .iter()
        .any(|argument| matches!(argument, GenericArgument::Type(ty) if holds_atomic(ty)))
    {
        let queries = layout_queries(program, struct_of);
        let within = Declaring {
            queries: &queries,
            delta: true,
        };
        let mut written = true;
        for member in members {
            walk_types(&member.ty, &mut |part| {
                if !written {
                    return;
                }
                if let Type::List { element: of, .. } | Type::Dict { value: of, .. } = part
                    && changes_whole(of)
                {
                    let delta = Type::delta((**of).clone());
                    written &= cpp_type_in_with(program, &delta, Some(within), keeps).is_some();
                }
            });
            if !written {
                return false;
            }
        }
    }
    // A struct's parents are written in its template too: `Mid<T> :
    // Base<T?>` converts to `Base<T?>`.
    let mut nullable_of = Vec::new();
    for ty in members.iter().map(|member| &member.ty).chain(&read.parents) {
        made_nullable(ty, &mut nullable_of);
    }
    let flattened = nullable_of.iter().any(|at| {
        given_to(*at).iter().any(|argument| match argument {
            GenericArgument::Type(Type::Atomic(held)) => matches!(**held, Type::Nullable(_)),
            argument => matches!(argument, GenericArgument::Type(Type::Nullable(_))),
        })
    });
    if flattened {
        return false;
    }
    // A nullable whose payload is a parameter is written
    // `std::optional<T>` by the template; where the argument is a struct
    // that holds itself, the application's field is `hglrt::recursive<S>`
    // (`types::indirect_payload`), which the template is not (TYPE-6).
    // Such an application is not written yet.
    for ty in members.iter().map(|member| &member.ty).chain(&read.parents) {
        let mut indirect = false;
        walk_types(ty, &mut |part| {
            if let Type::Nullable(payload) = part
                && let Type::Parameter { at, .. } = &**payload
                && given_to(*at).iter().any(|argument| {
                    matches!(argument, GenericArgument::Type(given)
                        if indirect_payload(program, given))
                })
            {
                indirect = true;
            }
        });
        if indirect {
            return false;
        }
    }
    // Each generic struct a field names, applied to what our arguments
    // make of its own.
    let mut nested = Vec::new();
    for ty in members.iter().map(|member| &member.ty).chain(&read.parents) {
        walk_types(ty, &mut |part| {
            if let Type::Named {
                module,
                declaration,
                arguments: given,
                kind: NamedKind::Struct,
                ..
            } = part
                && !given.is_empty()
            {
                nested.push(((*module, *declaration), given.clone()));
            }
        });
    }
    nested.into_iter().all(|(of, given)| {
        let given: Option<Vec<GenericArgument>> = given
            .iter()
            .flat_map(|argument| match argument {
                // The struct's own pack passed on whole, `Base<...Ts>`.
                GenericArgument::Type(Type::Parameter { at, .. }) => {
                    given_to(*at).iter().cloned().map(Some).collect()
                }
                GenericArgument::Type(ty) => vec![
                    program
                        .checked_struct_type(read, arguments, ty)
                        .map(GenericArgument::Type),
                ],
                GenericArgument::Constant(_) | GenericArgument::NoResult => {
                    vec![Some(argument.clone())]
                }
            })
            .collect();
        given.is_some_and(|given| template_keeps(program, of, &given, keeps))
    })
}

/// True where `ty` is an atomic or holds one, at any depth.
fn holds_atomic(ty: &Type) -> bool {
    let mut found = false;
    walk_types(ty, &mut |part| found |= matches!(part, Type::Atomic(_)));
    found
}

/// Calls `visit` with `ty` and each type inside it, at any depth.
fn walk_types(ty: &Type, visit: &mut dyn FnMut(&Type)) {
    visit(ty);
    match ty {
        Type::Named { arguments, .. } => {
            for argument in arguments {
                if let GenericArgument::Type(inner) = argument {
                    walk_types(inner, visit);
                }
            }
        }
        Type::Nullable(inner)
        | Type::List { element: inner, .. }
        | Type::Set(inner)
        | Type::Delta(inner)
        | Type::Atomic(inner) => walk_types(inner, visit),
        Type::Dict { key, value }
        | Type::Result {
            value: key,
            error: value,
        } => {
            walk_types(key, visit);
            walk_types(value, visit);
        }
        Type::Tuple(positions) => {
            for position in positions {
                walk_types(position, visit);
            }
        }
        _ => {}
    }
}

/// A constant generic argument of a struct (GEN-8) as a C++ template
/// argument: an integer, a `bool`, an enum's member, an `f64` (C++ tells
/// `-0.0` from `0.0` as a template argument, as TYPE-3 does an argument
/// by its value, UNIT-13), a compiled `Type` identity (TYPE-18), or a
/// generic value parameter of the struct being declared or an `i64` worked
/// out from one. `kind` is of the parameter that takes it. `None` for any
/// other.
fn constant_argument(
    program: &Program,
    value: &ConstantValue,
    kind: &GenericKind,
    queries: Option<&[ConstantValue]>,
) -> Option<String> {
    let deduced = matches!(kind, GenericKind::Value(Type::Unknown));
    match value {
        ConstantValue::Int(number) => {
            let literal = integer_literal(*number);
            if deduced {
                // GEN-13: an inferred integer value parameter uses `auto` in
                // C++, so pin integer literals to `::hgraph::Int` (`i64`) to
                // match forwarded `const M: i64` arguments and `hglrt::text_of`.
                Some(format!("static_cast<::hgraph::Int>({literal})"))
            } else {
                Some(literal)
            }
        }
        ConstantValue::Bool(flag) => Some(flag.to_string()),
        ConstantValue::Float(number) if number.is_finite() => Some(format!("({number:?})")),
        ConstantValue::Member(member) => {
            let (module, declaration) = member.of.as_ref()?.declared;
            Some(enum_member(program, module, declaration, &member.name))
        }
        ConstantValue::Type(_) | ConstantValue::InstanceTypeQuery { .. } => {
            type_tag(value, queries)
        }
        ConstantValue::Str(_) | ConstantValue::Duration(_) => value_tag(value),
        ConstantValue::Parameter { name, .. } if queries.is_some() => {
            Some(names::template_parameter(name))
        }
        // `Box<N + 1>`, worked out where the template is applied (TYPE-10).
        ConstantValue::Unary(..) | ConstantValue::Binary(..) if queries.is_some() => {
            let integer = *kind == GenericKind::Value(Type::Scalar(hgl_analyser::Scalar::I64))
                || deduced && is_integer(program, value);
            integer
                .then(|| integer_expression(program, value))?
                .map(|written| format!("static_cast<::hgraph::Int>({written})"))
        }
        _ => None,
    }
}

/// An `i64` a struct's template works out from its own generic value
/// parameters, a field's size or an argument (TYPE-10, GEN-13): `N + 1`, as a
/// C++ constant expression. The analyser has worked it out for each
/// application the target writes, so none overflows or divides by zero there.
/// `value` is known to be an `i64`. `None` for a form not written yet.
pub(in crate::emit) fn integer_expression(
    program: &Program,
    value: &ConstantValue,
) -> Option<String> {
    use hgl_analyser::hir::{BinaryOperator, UnaryOperator};
    let part = |value: &ConstantValue| integer_expression(program, value);
    match value {
        ConstantValue::Int(number) => Some(integer_literal(*number)),
        ConstantValue::Parameter { name, .. } => Some(names::template_parameter(name)),
        ConstantValue::Unary(UnaryOperator::Negate, operand) => {
            Some(format!("(-{})", part(operand)?))
        }
        ConstantValue::Binary(operator, left, right) => {
            // An `i64` sum, difference, product or remainder is of two `i64`,
            // and a quotient may be of two durations (NUM-1), which no C++
            // value here is.
            if *operator == BinaryOperator::FloorDivide
                && !is_integer(program, left)
                && !is_integer(program, right)
            {
                return None;
            }
            let (left, right) = (part(left)?, part(right)?);
            let ns = runtime::NAMESPACE;
            Some(match operator {
                BinaryOperator::Add => format!("({left} + {right})"),
                BinaryOperator::Subtract => format!("({left} - {right})"),
                BinaryOperator::Multiply => format!("({left} * {right})"),
                // NUM-1: each rounds down, as the library's does.
                BinaryOperator::FloorDivide => {
                    format!("::{ns}::floordiv__i64_i64({left}, {right})")
                }
                BinaryOperator::Modulo => format!("::{ns}::mod__i64_i64({left}, {right})"),
                _ => return None,
            })
        }
        _ => None,
    }
}

/// True where `value` says itself that it is an `i64`: a literal, a
/// parameter declared `i64`, or arithmetic whose every operand is one. `D *
/// 2` may be a duration, and `F + 1` an `f64`.
fn is_integer(program: &Program, value: &ConstantValue) -> bool {
    use hgl_analyser::hir::{BinaryOperator, UnaryOperator};
    match value {
        ConstantValue::Int(_) => true,
        ConstantValue::Parameter { at, .. } => program.modules.iter().any(|module| {
            module.details.iter().any(|detail| {
                matches!(detail, Detail::Struct(read)
                    if read.generics.iter().any(|generic| generic.at == *at
                        && generic.kind
                            == GenericKind::Value(Type::Scalar(hgl_analyser::Scalar::I64))))
            })
        }),
        ConstantValue::Unary(UnaryOperator::Negate, operand) => is_integer(program, operand),
        ConstantValue::Binary(
            BinaryOperator::Add
            | BinaryOperator::Subtract
            | BinaryOperator::Multiply
            | BinaryOperator::FloorDivide
            | BinaryOperator::Modulo,
            left,
            right,
        ) => is_integer(program, left) && is_integer(program, right),
        _ => false,
    }
}

/// TYPE-18, FMT-5: concrete applications carry the analyser's canonical
/// identity for nominal matching and its canonical spelling for display. A
/// generic layout forwards that same tag as an extra C++ template argument.
fn type_tag(value: &ConstantValue, queries: Option<&[ConstantValue]>) -> Option<String> {
    if let ConstantValue::Type(ty) = value
        && let Some(identity) = ty.identity()
    {
        let spelling = ty.canonical_spelling();
        if spelling == identity {
            return Some(format!(
                "::{}::type_tag{{{}}}",
                runtime::NAMESPACE,
                names::string(&identity)
            ));
        }
        return Some(format!(
            "::{}::type_tag{{{}, {}}}",
            runtime::NAMESPACE,
            names::string(&identity),
            names::string(&spelling)
        ));
    }
    let index = queries?
        .iter()
        .position(|query| query.same(value) == Some(true))?;
    Some(query_parameter(index))
}

/// TYPE-3, TYPE-18, FMT-5: a `str` or `duration` argument has no C++
/// template parameter type of its own, so it is carried as the same
/// structural tag a `Type` is: its identity, `ConstantValue::key`, which
/// tells one value from another, and the text FMT-5 writes in a type's
/// text, `Two<"x, y", "z">` and `Timed<5m>`.
///
/// For an ordinary value only: a temporal value of such a struct is still
/// declined. A `str` is written with Rust's `Debug` escapes, as
/// `ConstantValue::key` does, which differ from HGL's literal writer
/// (U+0000 is `\0`; #1667).
fn value_tag(value: &ConstantValue) -> Option<String> {
    let identity = value.key()?;
    let spelling = value.canonical_spelling()?;
    Some(format!(
        "::{}::type_tag{{{}, {}}}",
        runtime::NAMESPACE,
        names::string(&identity),
        names::string(&spelling)
    ))
}

fn query_parameter(index: usize) -> String {
    format!("hgl_query_{index}")
}

/// The reflected identities a struct's fields and parents need from its
/// instantiator, expressed in the struct's own generic parameters. A field
/// of another generic struct forwards the identities that layout requires.
fn layout_queries(program: &Program, root: (usize, usize)) -> Vec<ConstantValue> {
    type Decl = (usize, usize);
    fn collect(
        program: &Program,
        decl: Decl,
        memo: &mut HashMap<Decl, Vec<ConstantValue>>,
    ) -> Vec<ConstantValue> {
        if let Some(known) = memo.get(&decl) {
            return known.clone();
        }
        let Some(Detail::Struct(read)) = program.modules[decl.0].details.get(decl.1) else {
            return Vec::new();
        };
        if read.generics.is_empty() {
            return Vec::new();
        }
        // Recursive stored layouts are diagnosed separately.
        memo.insert(decl, Vec::new());
        let mut queries = Vec::new();
        let mut record = |query: ConstantValue| {
            if query.key().is_none()
                && !queries
                    .iter()
                    .any(|existing: &ConstantValue| existing.same(&query) == Some(true))
            {
                queries.push(query);
            }
        };
        for ty in read
            .members
            .iter()
            .map(|member| &member.ty)
            .chain(&read.parents)
        {
            walk_types(ty, &mut |part| {
                let Type::Named {
                    module,
                    declaration,
                    arguments,
                    kind: NamedKind::Struct,
                    ..
                } = part
                else {
                    return;
                };
                for argument in arguments {
                    if let GenericArgument::Constant(constant) = argument
                        && matches!(
                            constant.value,
                            ConstantValue::Type(_) | ConstantValue::InstanceTypeQuery { .. }
                        )
                    {
                        record(constant.value.clone());
                    }
                }
                let child = (*module, *declaration);
                let nested = collect(program, child, memo);
                if !nested.is_empty()
                    && let Detail::Struct(target) = &program.modules[*module].details[*declaration]
                {
                    let map = target.single_arguments(arguments);
                    for query in nested {
                        record(program.checked_layout_query(&query, &map));
                    }
                }
            });
        }
        memo.insert(decl, queries.clone());
        queries
    }
    collect(program, root, &mut HashMap::new())
}

/// The type of the property of a struct's delta for a field of type
/// `field` (TYPE-16): "of type `delta<F>?`: null where the field did not
/// change", one `?` where the delta is a nullable already, as the
/// analyser types the property.
pub(super) fn property_type(field: &Type) -> Type {
    match Type::delta(field.clone()) {
        nullable @ Type::Nullable(_) => nullable,
        delta => Type::Nullable(Box::new(delta)),
    }
}

/// True where any cycle in the struct member graph is reachable from `of`,
/// recording nodes proven to reach no cycle (`state[node] == 2`) in `state`.
fn reaches_cycle(program: &Program, of: (usize, usize), state: &mut HashMap<Decl, u8>) -> bool {
    // 1 = on the active DFS stack, 2 = fully explored with no reachable cycle.
    fn dfs(program: &Program, at: (usize, usize), state: &mut HashMap<Decl, u8>) -> bool {
        state.insert(at, 1);
        if let Some(Detail::Struct(read)) = program.modules[at.0].details.get(at.1) {
            for member in &read.members {
                for named in structs_in(&member.ty) {
                    match state.get(&named).copied() {
                        Some(1) => return true,
                        Some(2) => {}
                        _ if dfs(program, named, state) => return true,
                        _ => {}
                    }
                }
            }
        }
        state.insert(at, 2);
        false
    }
    dfs(program, of, state)
}

/// True where `of` has no delta layout because it holds itself (TYPE-6) or
/// its delta depends on a self-holding struct whose own delta is not written
/// (TYPE-16). Whole-value positions (`atomic<...>`, `result`, `set`,
/// dictionary keys, and plain list/dictionary/struct-argument values whose
/// deltas do not call `struct_delta_type`) do not suppress the enclosing
/// struct's delta. Acyclic chains exit in one O(V + E) pass.
fn lacks_delta_for_recursion(program: &Program, of: (usize, usize)) -> bool {
    let mut cycle_state = HashMap::new();
    if !reaches_cycle(program, of, &mut cycle_state) {
        return false;
    }
    if holds_itself(program, of) {
        return true;
    }
    let mut seen = BTreeSet::from([of]);
    let mut next = vec![of];
    while let Some(at) = next.pop() {
        let Some(Detail::Struct(read)) = program.modules[at.0].details.get(at.1) else {
            continue;
        };
        for member in &read.members {
            for named in delta_structs_in(&member.ty) {
                if cycle_state.get(&named) == Some(&2) {
                    continue;
                }
                if holds_itself(program, named) {
                    return true;
                }
                if seen.insert(named) {
                    next.push(named);
                }
            }
        }
    }
    false
}

/// The structs whose own `delta<S>` layout is required when writing `delta<ty>`
/// (TYPE-16, `composites::delta_type`):
/// - `atomic<...>`, `rolling_window<...>`, `result<...>`, `set<...>`, and
///   dictionary keys publish whole or name only value types and need no nested
///   struct delta.
/// - `list<V>` and `dict<K, V>` values need `delta<V>` only where
///   `changes_whole(V)` asks `member_delta` to write it explicitly; likewise a
///   generic struct's type argument only needs `delta<A>` where
///   `changes_whole(A)` asks `delta_argument` to write `applied_t<A, delta<A>>`.
fn delta_structs_in(ty: &Type) -> Vec<(usize, usize)> {
    fn collect(ty: &Type, found: &mut Vec<(usize, usize)>) {
        match ty {
            Type::Atomic(_)
            | Type::RollingWindow { .. }
            | Type::Result { .. }
            | Type::Set(_)
            | Type::Delta(_) => {}
            Type::Named {
                module,
                declaration,
                arguments,
                kind,
                ..
            } => {
                if *kind == NamedKind::Struct {
                    found.push((*module, *declaration));
                    for argument in arguments {
                        if let GenericArgument::Type(inner) = argument
                            && changes_whole(inner)
                        {
                            collect(inner, found);
                        }
                    }
                }
            }
            Type::Nullable(inner) => {
                if !matches!(
                    &**inner,
                    Type::Atomic(_) | Type::RollingWindow { .. } | Type::Signal
                ) {
                    collect(inner, found);
                }
            }
            Type::List { element, .. } => {
                if changes_whole(element) {
                    collect(element, found);
                }
            }
            Type::Dict { value, .. } => {
                if changes_whole(value) {
                    collect(value, found);
                }
            }
            Type::Tuple(positions) => {
                for position in positions {
                    collect(position, found);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    collect(ty, &mut found);
    found
}

/// True where the struct `of` holds itself (TYPE-6): a field of it, or
/// of a struct it holds, at any depth, names it.
fn holds_itself(program: &Program, of: (usize, usize)) -> bool {
    let mut seen = BTreeSet::new();
    let mut next: Vec<(usize, usize)> = vec![of];
    while let Some(at) = next.pop() {
        let Some(Detail::Struct(read)) = program.modules[at.0].details.get(at.1) else {
            continue;
        };
        for member in &read.members {
            for named in structs_in(&member.ty) {
                if named == of {
                    return true;
                }
                if seen.insert(named) {
                    next.push(named);
                }
            }
        }
    }
    false
}

/// Memoized completeness check for nullable fields of one owner struct `of`
/// (TYPE-6). Caches finalized `(decl, arguments)` results so shared acyclic
/// DAGs stay O(V + E), tracks active stack depth so cycles never poison the
/// cache, and indexes abstract structs lazily once per owner.
struct CompleteCheck {
    /// The struct whose definition is being checked for incomplete self-use.
    of: Decl,
    /// Finalized answers per struct declaration and applied generic arguments.
    completed: HashMap<Decl, Vec<KeepsEntry<bool>>>,
    /// Struct applications currently on the active DFS stack with their depth.
    active: HashMap<Decl, Vec<KeepsEntry<usize>>>,
    /// Current recursion depth in `active`.
    depth: usize,
    /// Shallowest active depth depended on by the current frame, or `usize::MAX`.
    dep_depth: usize,
    /// Lazily built set of structs that have at least one inheriting child.
    abstracts: Option<BTreeSet<Decl>>,
}

impl CompleteCheck {
    fn new(of: Decl) -> Self {
        Self {
            of,
            completed: HashMap::new(),
            active: HashMap::new(),
            depth: 0,
            dep_depth: usize::MAX,
            abstracts: None,
        }
    }

    /// True where `decl` is an abstract struct (at least one struct lists it
    /// in `parents`), indexed once lazily across `program.modules`.
    fn is_abstract(&mut self, program: &Program, decl: Decl) -> bool {
        let abstracts = self.abstracts.get_or_insert_with(|| {
            let mut parents = BTreeSet::new();
            for module in &program.modules {
                for detail in &module.details {
                    let Detail::Struct(other) = detail else {
                        continue;
                    };
                    for parent in &other.parents {
                        if let Type::Named {
                            module: parent_module,
                            declaration: parent_declaration,
                            ..
                        } = parent
                        {
                            parents.insert((*parent_module, *parent_declaration));
                        }
                    }
                }
            }
            parents
        });
        abstracts.contains(&decl)
    }

    /// True where the C++ representation of `ty` requires `self.of` to be a
    /// complete type (TYPE-6). Used for nullable fields whose payload is
    /// lowered to `std::optional<...>` rather than `hglrt::recursive<...>`:
    /// `atomic<Link>?`, `tuple<Link>?`, and `Box<Link>?` (where `Box<T>`
    /// stores `T`) require `Link` complete, whereas `Tag<Link>?` (where
    /// `Tag<T>` stores only `i64`) does not.
    fn requires_complete(&mut self, program: &Program, ty: &Type) -> bool {
        match ty {
            Type::Named {
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => {
                let target = (*module, *declaration);
                if target == self.of {
                    return true;
                }
                // An abstract struct's C++ layout holds only `shared_held<of_>`
                // and never embeds a concrete struct or type argument by value.
                if self.is_abstract(program, target) {
                    return false;
                }
                if let Some(cached) = self
                    .completed
                    .get(&target)
                    .and_then(|entries| {
                        entries
                            .iter()
                            .find(|(given, _)| given.as_slice() == arguments.as_slice())
                    })
                    .map(|(_, needs)| *needs)
                {
                    return cached;
                }
                if let Some(depth) = self
                    .active
                    .get(&target)
                    .and_then(|entries| {
                        entries
                            .iter()
                            .find(|(given, _)| given.as_slice() == arguments.as_slice())
                    })
                    .map(|(_, depth)| *depth)
                {
                    self.dep_depth = self.dep_depth.min(depth);
                    return false;
                }
                let my_depth = self.depth;
                let outer_dep = self.dep_depth;
                self.depth += 1;
                self.dep_depth = usize::MAX;
                self.active
                    .entry(target)
                    .or_default()
                    .push((arguments.clone(), my_depth));

                let needs = program.modules[*module]
                    .details
                    .get(*declaration)
                    .is_some_and(|detail| {
                        let Detail::Struct(read) = detail else {
                            return false;
                        };
                        read.members.iter().any(|member| {
                            match program.checked_struct_type(read, arguments, &member.ty) {
                                Some(substituted) => self.requires_complete(program, &substituted),
                                None => arguments.iter().any(|argument| {
                                    matches!(
                                        argument,
                                        GenericArgument::Type(arg)
                                            if self.requires_complete(program, arg)
                                    )
                                }),
                            }
                        })
                    });

                if let Some(entries) = self.active.get_mut(&target) {
                    entries.pop();
                }
                self.depth -= 1;
                let my_dep = self.dep_depth;
                if needs {
                    self.completed
                        .entry(target)
                        .or_default()
                        .push((arguments.clone(), true));
                    self.dep_depth = outer_dep;
                } else if my_dep >= my_depth {
                    self.completed
                        .entry(target)
                        .or_default()
                        .push((arguments.clone(), false));
                    self.dep_depth = outer_dep;
                } else {
                    self.dep_depth = outer_dep.min(my_dep);
                }
                needs
            }
            // `atomic<T>` has the same C++ layout as `T` (TYPE-9).
            Type::Atomic(inner) => self.requires_complete(program, inner),
            // `T?` is `hglrt::recursive<T>` (pointer) when indirect, else `std::optional<T>`.
            Type::Nullable(inner) => {
                !indirect_payload(program, inner) && self.requires_complete(program, inner)
            }
            // Fixed lists (`std::array<T, N>`) embed `T` by value; growing lists
            // (`std::vector<T>`) allocate on the heap.
            Type::List { element, size } => {
                hgl_lower::types::fixed_list_size(size.as_ref()).is_some()
                    && self.requires_complete(program, element)
            }
            Type::Set(inner) => self.requires_complete(program, inner),
            Type::Dict { key, value } => {
                self.requires_complete(program, key) || self.requires_complete(program, value)
            }
            Type::Tuple(positions) => positions
                .iter()
                .any(|position| self.requires_complete(program, position)),
            Type::Result { value, error } => {
                self.requires_complete(program, value) || self.requires_complete(program, error)
            }
            Type::Delta(inner) => self.requires_complete(program, inner),
            _ => false,
        }
    }
}

/// True where the type `ty` of a field of `of` holds `of`: the field
/// names the struct, at any depth (TYPE-6).
fn holds_this(of: (usize, usize), ty: &Type) -> bool {
    structs_in(ty).contains(&of)
}

/// True where the payload of a nullable is written indirectly
/// (`hglrt::recursive`): a struct that holds itself, whose C++ type
/// would otherwise need the struct complete where it is being defined
/// (TYPE-6). A pure test of the payload's type, so that every place
/// that names the nullable writes the same C++ type.
pub(crate) fn indirect_payload(program: &Program, payload: &Type) -> bool {
    let Type::Named {
        module,
        declaration,
        kind: NamedKind::Struct,
        ..
    } = payload
    else {
        return false;
    };
    holds_itself(program, (*module, *declaration))
}

/// The structs `ty` names at any depth, each as its module and its
/// declaration.
fn structs_in(ty: &Type) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    collect_structs(ty, &mut found);
    found
}

/// Adds to `found` each struct `ty` names at any depth.
fn collect_structs(ty: &Type, found: &mut Vec<(usize, usize)>) {
    match ty {
        Type::Named {
            module,
            declaration,
            arguments,
            kind,
            ..
        } => {
            if *kind == NamedKind::Struct {
                found.push((*module, *declaration));
            }
            for argument in arguments {
                if let GenericArgument::Type(argument) = argument {
                    collect_structs(argument, found);
                }
            }
        }
        Type::Nullable(inner)
        | Type::List { element: inner, .. }
        | Type::Set(inner)
        | Type::Delta(inner)
        | Type::Atomic(inner) => collect_structs(inner, found),
        Type::Dict { key, value } => {
            collect_structs(key, found);
            collect_structs(value, found);
        }
        Type::Tuple(positions) => {
            for position in positions {
                collect_structs(position, found);
            }
        }
        Type::Result { value, error } => {
            collect_structs(value, found);
            collect_structs(error, found);
        }
        _ => {}
    }
}

/// The abstract structs the struct `(module, declaration)` inherits
/// from, at any depth, each with the arguments the struct gives it, in
/// its own generic parameters (TYPE-3: "through any number of parents,
/// each with the arguments the struct below gives it"), each once.
fn ancestors(program: &Program, (module, declaration): (usize, usize)) -> Vec<Type> {
    let mut found: Vec<Type> = Vec::new();
    let Some(Detail::Struct(read)) = program.modules[module].details.get(declaration) else {
        return found;
    };
    let mut next: Vec<Type> = read.parents.clone();
    while let Some(parent) = next.pop() {
        let Type::Named {
            module: parent_module,
            declaration: parent_declaration,
            arguments,
            ..
        } = &parent
        else {
            found.push(parent);
            continue;
        };
        if found.contains(&parent) {
            continue;
        }
        if let Some(Detail::Struct(above)) = program.modules[*parent_module]
            .details
            .get(*parent_declaration)
        {
            // One whose arguments are not known is no type the target
            // writes, and is refused as the struct's parent.
            next.extend(above.parents.iter().map(|grand| {
                program
                    .checked_struct_type(above, arguments, grand)
                    .unwrap_or(Type::Unknown)
            }));
        }
        found.push(parent);
    }
    found
}

/// True where the struct type `ty` inherits from `ancestor`, with the
/// arguments `ty` gives it (TYPE-3).
pub(in crate::emit) fn inherits(program: &Program, ty: &Type, ancestor: &Type) -> bool {
    let Type::Named {
        module,
        declaration,
        arguments,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return false;
    };
    let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
        return false;
    };
    ancestors(program, (*module, *declaration))
        .iter()
        .any(|parent| {
            program
                .checked_struct_type(read, arguments, parent)
                .is_some_and(|parent| parent == *ancestor)
        })
}

/// How a struct's generic parameters take a type pack (GEN-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PackShape {
    /// No pack: each parameter takes one argument.
    Plain,
    /// One pack, C++'s `class... Ts_`, written after the other parameters
    /// (`template_order`), which the struct's fields name only as a position
    /// of a tuple, and its parents so or as an argument passed on whole.
    One,
    /// Any other use of a pack, which the target does not write yet.
    Unsupported,
}

/// The [`PackShape`] of the struct `read`.
fn pack_shape(read: &hgl_analyser::StructType) -> PackShape {
    let packs: Vec<_> = read
        .generics
        .iter()
        .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        .collect();
    let Some(&pack) = packs.first() else {
        return PackShape::Plain;
    };
    let passed_on = |parent: &Type| {
        matches!(parent, Type::Named { arguments, .. } if arguments.iter().all(|argument| {
            match argument {
                GenericArgument::Type(ty) => {
                    matches!(ty, Type::Parameter { .. }) || pack_only_in_tuples(ty, pack.at)
                }
                GenericArgument::Constant(_) | GenericArgument::NoResult => true,
            }
        }))
    };
    if packs.len() > 1
        || !read.parents.iter().all(passed_on)
        || !read
            .members
            .iter()
            .all(|member| pack_only_in_tuples(&member.ty, pack.at))
    {
        return PackShape::Unsupported;
    }
    PackShape::One
}

/// The places among `generics` in the order the C++ template declares
/// them: a parameter pack ends a class template's parameters, so a type
/// pack (GEN-10) stands after the parameters HGL declares after it. A name
/// or a schema that shows the arguments keeps HGL's order.
fn template_order(generics: &[GenericParameter]) -> impl Iterator<Item = usize> + '_ {
    let places = |pack: bool| {
        (0..generics.len())
            .filter(move |&slot| matches!(generics[slot].kind, GenericKind::Pack { .. }) == pack)
    };
    places(false).chain(places(true))
}

/// True where `ty` names the generic parameter declared at `at`, itself
/// or inside it.
fn names_parameter(ty: &Type, at: Location) -> bool {
    let mut found = false;
    walk_types(ty, &mut |part| {
        found |= match part {
            Type::Parameter { at: own, .. } => *own == at,
            // GEN-17: `Ts[key]` names the pack too.
            Type::PackMember { pack, .. } => *pack == at,
            _ => false,
        };
    });
    found
}

/// True where `ty` names the parameter declared at `at` only as a
/// position of a tuple, where a pack expands (`substitute` of the
/// analyser), and nowhere it would stand for a single type.
fn pack_only_in_tuples(ty: &Type, at: Location) -> bool {
    match ty {
        Type::Parameter { at: own, .. } => *own != at,
        Type::Tuple(positions) => positions.iter().all(|position| {
            matches!(position, Type::Parameter { at: own, .. } if *own == at)
                || pack_only_in_tuples(position, at)
        }),
        Type::Named { arguments, .. } => arguments.iter().all(|argument| match argument {
            GenericArgument::Type(inner) => !names_parameter(inner, at),
            _ => true,
        }),
        Type::Nullable(inner)
        | Type::List { element: inner, .. }
        | Type::Set(inner)
        | Type::Delta(inner)
        | Type::Atomic(inner) => pack_only_in_tuples(inner, at),
        Type::Dict { key, value }
        | Type::Result {
            value: key,
            error: value,
        } => pack_only_in_tuples(key, at) && pack_only_in_tuples(value, at),
        Type::RollingWindow { value, .. } => pack_only_in_tuples(value, at),
        // `Ts[key]` (GEN-17) reads one of the pack's types, which a
        // C++ parameter pack has no spelling for.
        Type::PackMember { pack, .. } => *pack != at,
        Type::Scalar(_)
        | Type::TypeValue
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => true,
        // A function, an endpoint or a trace is not one a pack is
        // written in.
        _ => false,
    }
}

/// True where `ty`, a position of a tuple, is a struct's type pack (GEN-10)
/// or its delta's position: the pack's parameter, or it under `delta<...>`
/// and `?`, which stands for each of the pack's types.
pub(in crate::emit) fn names_pack(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Nullable(inner) | Type::Delta(inner) => names_pack(program, inner),
        Type::Parameter { at, .. } => program.modules.iter().any(|module| {
            module.details.iter().any(|detail| {
                matches!(detail, Detail::Struct(read)
                    if read.generics.iter().any(|generic| generic.at == *at
                        && matches!(generic.kind, GenericKind::Pack { .. })))
            })
        }),
        _ => false,
    }
}

/// The head of the template of a struct with `generics`, `template <class
/// T_, ::hgraph::Int N_>` and a new line, its arguments inside itself, `<T_,
/// N_>`, both in `template_order`, and the parameters' names in the order
/// HGL declares them; nothing for a struct with none. `None` for a generic
/// parameter not written yet: a pack with a layout query, a value of a type
/// no template takes.
fn template_head(
    program: &Program,
    generics: &[GenericParameter],
    queries: &[ConstantValue],
) -> Option<(String, String, Vec<String>)> {
    if generics.is_empty() {
        return Some((String::new(), String::new(), Vec::new()));
    }
    let mut parameters = Vec::new();
    let mut named = Vec::new();
    for generic in generics {
        let name = names::template_parameter(&generic.name);
        let parameter = match &generic.kind {
            GenericKind::Plain | GenericKind::Type => format!("class {name}"),
            // GEN-10: a type pack is C++'s parameter pack, written
            // `Ts_...` where its types are named (`pack_shape`).
            GenericKind::Pack { .. } => {
                if !queries.is_empty() {
                    return None;
                }
                format!("class... {name}")
            }
            // A value written with no type is a size, or has its kind once
            // resolved (GEN-13): the template takes it as it comes. A `Type`
            // parameter receives a structural `hglrt::type_tag<N>` (TYPE-18),
            // as a `str` or a `duration` one does (`value_tag`).
            GenericKind::Value(
                Type::Unknown
                | Type::TypeValue
                | Type::Scalar(hgl_analyser::Scalar::Str | hgl_analyser::Scalar::Duration),
            ) => format!("auto {name}"),
            GenericKind::Value(
                ty @ Type::Scalar(
                    hgl_analyser::Scalar::I64
                    | hgl_analyser::Scalar::Bool
                    | hgl_analyser::Scalar::F64,
                ),
            ) => format!("{} {name}", cpp_type(program, ty)?),
            GenericKind::Value(
                ty @ Type::Named {
                    kind: NamedKind::Enum,
                    ..
                },
            ) => format!("{} {name}", cpp_type(program, ty)?),
            _ => return None,
        };
        parameters.push(parameter);
        named.push(if matches!(generic.kind, GenericKind::Pack { .. }) {
            format!("{name}...")
        } else {
            name
        });
    }
    for index in 0..queries.len() {
        let name = query_parameter(index);
        parameters.push(format!("auto {name}"));
        named.push(name);
    }
    let ordered = |of: &[String]| {
        let own = template_order(generics).chain(generics.len()..of.len());
        own.map(|slot| of[slot].as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    Some((
        format!("template <{}>\n", ordered(&parameters)),
        format!("<{}>", ordered(&named)),
        named,
    ))
}

impl Emitter<'_> {
    /// Notes the struct `(module, declaration)` as one the piece names:
    /// a piece that names it needs its declaration written (it is one of
    /// the piece's `uses`), and a header that names a struct of another
    /// module includes that module's types header.
    pub(in crate::emit) fn note_struct(&mut self, module: usize, declaration: usize) {
        self.piece.reach.uses.insert((module, declaration, None));
        if module != self.module {
            self.piece.types.insert((module, declaration));
        }
    }

    /// Writes the declaration of struct `index` of the module (TYPE-3 to
    /// TYPE-6): a C++ aggregate of its fields, a parent's first, with
    /// `==` of each field (OPS-2), or, for an abstract struct, a class
    /// that holds any struct that inherits from it; and its delta
    /// (TYPE-16), and what it tells the library (`Layout`).
    pub(in crate::emit) fn struct_declaration(&mut self, index: usize) {
        let program = self.program;
        let declared = &program.modules[self.module];
        let declaration = &declared.declarations[index];
        let at = declaration.at;
        let Some(Detail::Struct(read)) = declared.details.get(index) else {
            self.refuse(at, &reasons::STRUCT_DECLARATION);
            return;
        };
        // TYPE-6: a struct may hold itself only through a nullable
        // field whose C++ payload does not require this struct complete
        // (`hglrt::recursive` or a complete payload such as `Tag<Link>` that
        // stores no `Link`). A field that holds it any other way — including
        // `atomic<Self>?`, whose inner payload is lowered to `std::optional`
        // without indirection — is one the target does not write.
        let mut complete = CompleteCheck::new((self.module, index));
        if read.members.iter().any(|member| match &member.ty {
            Type::Nullable(_) => complete.requires_complete(program, &member.ty),
            ty => holds_this((self.module, index), ty),
        }) {
            self.refuse(at, &reasons::RECURSIVE_STRUCT);
            return;
        }
        let queries = layout_queries(program, (self.module, index));
        let Some((template, arguments, parameters)) =
            template_head(program, &read.generics, &queries)
                .filter(|_| pack_shape(read) != PackShape::Unsupported)
        else {
            self.refuse(at, &reasons::STRUCT_GENERIC_PARAMETER);
            return;
        };
        // A generic value parameter's type, an enum of another module's
        // among them, is named where the struct is declared.
        for generic in &read.generics {
            if let GenericKind::Value(ty) = &generic.kind {
                self.note_types(ty);
            }
        }
        let name = names::declared_type(declaration, index);
        let namespace = module_namespace(&declared.path);
        let qualified = format!("{namespace}::{name}{arguments}");
        let delta = format!("{namespace}::d_::{name}{arguments}");
        // TYPE-18, Proposed: these remain ordinary values, but have
        // no temporal form or auxiliary delta layout (TYPE-16).
        let stored = read
            .members
            .iter()
            .map(|member| program.holds_type_value(&member.ty))
            .collect::<Result<Vec<_>, _>>();
        let Ok(stored) = stored else {
            self.refuse(at, &reasons::STORED_GENERIC_TYPE_LIMIT);
            return;
        };
        // TYPE-6, TYPE-16: a struct that holds itself — or reaches a
        // self-holding struct outside `atomic<...>` — has no delta of its own
        // and no temporal bundle (`structs`), which its uses report.
        let self_holding = holds_itself(program, (self.module, index));
        let has_delta = !lacks_delta_for_recursion(program, (self.module, index))
            && !stored.into_iter().any(|holds| holds);
        // Each member: its name, its C++ type, and its delta's property's.
        let value = Declaring {
            queries: &queries,
            delta: false,
        };
        let mut members: Vec<(String, String, String)> = Vec::new();
        let mut holds = BTreeSet::new();
        for member in &read.members {
            let Some(ty) = cpp_type_in(program, &member.ty, Some(value)) else {
                self.refuse(
                    member.at,
                    reasons::with(&reasons::VALUE_TYPE, &[&member.ty]),
                );
                return;
            };
            let property = if !has_delta {
                Some(String::new())
            } else {
                let delta = Declaring {
                    delta: true,
                    ..value
                };
                cpp_type_in(program, &property_type(&member.ty), Some(delta))
            };
            let Some(property) = property else {
                self.refuse(
                    member.at,
                    reasons::with(
                        &reasons::VALUE_TYPE,
                        &[&format_args!("delta<{}>", member.ty)],
                    ),
                );
                return;
            };
            self.note_types(&member.ty);
            for (module, held) in structs_in(&member.ty) {
                if module == self.module {
                    holds.insert(held);
                }
            }
            members.push((identifier(&member.name), ty, property));
        }
        let is_abstract = inherited(program, self.module, index);
        // An abstract struct reads each field through a function of its
        // name, which C++ does not let a class's own name be.
        if is_abstract && members.iter().any(|(member, _, _)| *member == name) {
            self.refuse(at, &reasons::ABSTRACT_STRUCT_FIELD_NAME);
            return;
        }
        let place = self.place_of(index);
        let kind = if is_abstract {
            "abstract struct"
        } else {
            "struct"
        };
        let comment = format!("// {kind} {} (TYPE-3), {place}\n", declaration.name);
        let specialized = if parameters.is_empty() {
            "template <>\n".to_string()
        } else {
            template.clone()
        };
        let mut layout = Layout {
            declaration: index,
            ..Layout::default()
        };
        let class = if is_abstract { "class" } else { "struct" };
        layout.forward = format!("{template}{class} {name};\n");
        if has_delta {
            layout.delta_forward = format!("{template}struct {name};\n");
        }
        let ancestors = ancestors(program, (self.module, index));
        let mut parents = Vec::new();
        for ancestor in &ancestors {
            self.note_types(ancestor);
            let Some(written) = cpp_type_in(program, ancestor, Some(value)) else {
                self.refuse(at, reasons::with(&reasons::VALUE_TYPE, &[&ancestor]));
                return;
            };
            // An abstract struct converts to each struct it inherits
            // from, whose definition its own needs; the arguments it gives
            // that struct are named, and need none.
            if is_abstract
                && let Type::Named {
                    module,
                    declaration,
                    ..
                } = ancestor
                && *module == self.module
                && *declaration != index
            {
                holds.insert(*declaration);
            }
            parents.push(written);
        }
        layout.holds = holds;
        // A struct's delta is named before any definition: the delta of a
        // list of it is a member of a delta defined before its own.
        if has_delta {
            layout.parents.push_str(&format!(
            "{specialized}struct {}::delta_of<{qualified}>\n{{\n{INDENT}using type = {delta};\n}};\n",
            runtime::NAMESPACE
        ));
        }
        let mut definition = comment;
        if is_abstract {
            definition.push_str(&abstract_class(&template, &name, &members, &parents));
            // An abstract struct is no struct that inherits from another
            // here: a value of it is given where one of a parent is
            // expected through its conversion, and so holds the struct it
            // holds, and no value of itself.
        } else {
            definition.push_str(&aggregate(&template, &name, &members, |(_, ty, _)| ty));
            if !parents.is_empty() {
                layout.parents += &format!(
                    "{specialized}struct {}::parents<{qualified}>\n{{\n{INDENT}using type = ::std::tuple<{}>;\n}};\n",
                    runtime::NAMESPACE,
                    parents.join(", ")
                );
            }
        }
        if has_delta {
            // TYPE-16i: the names of the fields that lost their value, in a
            // member that `fields` does not list and no field's name can be.
            let mut properties = members.clone();
            properties.push((
                REMOVED_FIELDS.to_string(),
                String::new(),
                format!("::{}::set<::hgraph::Str>", runtime::NAMESPACE),
            ));
            definition.push_str(&format!(
                "\nnamespace d_\n{{\n// delta<{}> (TYPE-16)\n{}}}  // namespace d_\n",
                declaration.name,
                aggregate(&template, &name, &properties, |(_, _, property)| property)
            ));
        }
        layout.definition = definition;
        let members_of = |of: &str| -> String {
            let pointers: Vec<String> = members
                .iter()
                .map(|(member, _, _)| format!("&{of}::{member}"))
                .collect();
            format!(
                "{specialized}struct {}::fields<{of}>\n{{\n{INDENT}static constexpr auto members = ::std::tuple{{{}}};\n}};\n",
                runtime::NAMESPACE,
                pointers.join(", ")
            )
        };
        // Written in the global namespace, where `std` is the standard
        // library's, and a specialization's name takes no leading `::`.
        let hash_of = |of: &str| -> String {
            format!(
                "{specialized}struct std::hash<{of}>\n{{\n{INDENT}::std::size_t operator()(const {of}& value_) const {{ return ::{}::hash_of(value_); }}\n}};\n",
                runtime::NAMESPACE
            )
        };
        let mut traits = String::new();
        if is_abstract {
            let field_types: Vec<&str> = members.iter().map(|(_, ty, _)| ty.as_str()).collect();
            let getters: Vec<String> = members
                .iter()
                .map(|(member, _, _)| format!("&{qualified}::{member}"))
                .collect();
            traits.push_str(&format!(
                "{specialized}struct {}::abstract_fields<{qualified}>\n{{\n\
                 {INDENT}using types = ::std::tuple<{}>;\n\
                 {INDENT}static constexpr auto members = ::std::tuple{{{}}};\n}};\n",
                runtime::NAMESPACE,
                field_types.join(", "),
                getters.join(", ")
            ));
        } else {
            traits.push_str(&members_of(&qualified));
        }
        if has_delta {
            traits.push_str(&members_of(&delta));
        }
        traits.push_str(&hash_of(&qualified));
        if has_delta {
            traits.push_str(&hash_of(&delta));
        }
        // TYPE-9: what hgraph needs to hold it as a temporal value
        // (`structs`). An abstract struct has no nominal bundle of its own,
        // but `type_named` lets hgraph register it as an atomic value and
        // lets traces name it (TYPE-3, TYPE-9). TYPE-6: a struct that holds
        // itself has no bundle, but is still named (`type_named`), so that
        // the library writes a value of it, and its nullable form is
        // `recursive` (`nullable_of`, which `result_or_null` of ERR-15 goes
        // through).
        if is_abstract {
            traits.push_str(&self.type_named_traits(
                index,
                &qualified,
                has_delta.then_some(delta.as_str()),
                &specialized,
                &parameters[..read.generics.len()],
            ));
            if self_holding {
                traits.push_str(&format!(
                    "{specialized}struct {ns}::nullable_of<{qualified}>\n{{\n{INDENT}using type = ::{ns}::recursive<{qualified}>;\n}};\n",
                    ns = runtime::NAMESPACE,
                ));
            }
        } else if has_delta {
            let bundle = self.bundle_traits(
                index,
                &qualified,
                &specialized,
                &parameters[..read.generics.len()],
                &queries,
            );
            // hgraph describes an atomic tuple position by position, so a
            // struct with no bundle is registered by its name there, as a
            // list is (values.h).
            if bundle.is_empty() {
                traits.push_str(&named_scalar(&specialized, &qualified));
            }
            traits.push_str(&bundle);
            // TYPE-3, TYPE-9, TST-4: named with a bundle or without one, by
            // which an atomic collection of it is registered and a trace's
            // mismatch says what it holds.
            traits.push_str(&self.type_named_traits(
                index,
                &qualified,
                Some(&delta),
                &specialized,
                &parameters[..read.generics.len()],
            ));
        } else if self_holding {
            traits.push_str(&named_scalar(&specialized, &qualified));
            traits.push_str(&self.type_named_traits(
                index,
                &qualified,
                None,
                &specialized,
                &parameters[..read.generics.len()],
            ));
            traits.push_str(&format!(
                "{specialized}struct {ns}::nullable_of<{qualified}>\n{{\n{INDENT}using type = ::{ns}::recursive<{qualified}>;\n}};\n",
                ns = runtime::NAMESPACE,
            ));
        } else {
            // TYPE-18, TYPE-8, TYPE-9: a struct that holds a `Type` has no
            // temporal form and no delta, but an `any` or an abstract struct
            // may hold it, and the library writes its value and its name.
            traits.push_str(&self.type_named_traits(
                index,
                &qualified,
                None,
                &specialized,
                &parameters[..read.generics.len()],
            ));
        }
        layout.traits = traits;
        self.piece.is_type = true;
        self.piece.layout = Some(Box::new(layout));
    }
}

/// TYPE-9: the scalar hgraph holds the struct `qualified` as where it has no
/// nominal bundle of it: an atomic of the whole struct, under its HGL name.
fn named_scalar(specialized: &str, qualified: &str) -> String {
    format!(
        "{specialized}struct hgraph::scalar_descriptor<{qualified}>\n{{\n\
         {INDENT}static constexpr bool is_concrete() noexcept {{ return true; }}\n\
         {INDENT}static const ::hgraph::ValueTypeMetaData* value_meta() {{ return ::{}::detail::named_scalar_meta<{qualified}>(); }}\n}};\n",
        runtime::NAMESPACE
    )
}

/// The member of a struct's delta that names the fields that lost their value
/// (TYPE-16i, `hglrt::struct_change`). No field's C++ name ends in `_`.
pub(super) const REMOVED_FIELDS: &str = "removed_";

/// A struct of `members` (each a name, a type and a property's type),
/// named `name`, as a C++ aggregate with `==` of each member, the member's
/// type being what `ty` takes of it: the struct's own, or its delta's.
fn aggregate<F>(template: &str, name: &str, members: &[(String, String, String)], ty: F) -> String
where
    F: Fn(&(String, String, String)) -> &String,
{
    let mut text = format!("{template}struct {name}\n{{\n");
    for member in members {
        text.push_str(&format!("{INDENT}{} {};\n", ty(member), member.0));
    }
    if !members.is_empty() {
        text.push('\n');
    }
    // The struct named as a class, which a field of its name does not
    // hide (UNIT-12: "A member name is not a binding and may match any
    // name").
    text.push_str(&format!(
        "{INDENT}friend bool operator==(const struct {name}&, const struct {name}&) = default;\n}};\n"
    ));
    text
}

/// An abstract struct named `name` with `members`, which inherits from
/// `parents`, as a class that holds any struct that inherits from it
/// (TYPE-3): `of_`, what each struct it may hold is asked, its fields and
/// itself as each parent; `as_<S>`, the struct `S` held; a constructor
/// from each struct that inherits from it (`hglrt::inherits`); a function
/// of each field's name, and one of the name and `_place_` that is the
/// field as a place (EXPR-3); a conversion to each parent; and `==`, of
/// one struct with the same generic arguments and each field equal
/// (OPS-2). A value of it holds the struct it is given, which a copy
/// shares: a field assigned is of a copy of its own, taken where another
/// shares it (`hglrt::owned`).
fn abstract_class(
    template: &str,
    name: &str,
    members: &[(String, String, String)],
    parents: &[String],
) -> String {
    let ns = runtime::NAMESPACE;
    let mut asked = String::new();
    let mut answered = String::new();
    let mut read = String::new();
    for (member, ty, _) in members {
        asked.push_str(&format!(
            "{INDENT}{INDENT}[[nodiscard]] virtual const {ty}& {member}() const = 0;\n"
        ));
        answered.push_str(&format!(
            "{INDENT}{INDENT}[[nodiscard]] const {ty}& {member}() const override {{ return this->held_.{member}; }}\n"
        ));
        read.push_str(&format!(
            "{INDENT}[[nodiscard]] const {ty}& {member}() const {{ return held_->{member}(); }}\n"
        ));
        // The field as a place (EXPR-3, FN-15). Its name ends `_place_`,
        // which no field's name and no name `hglrt` gives does.
        asked.push_str(&format!(
            "{INDENT}{INDENT}[[nodiscard]] virtual {ty}& {member}_place_() = 0;\n"
        ));
        answered.push_str(&format!(
            "{INDENT}{INDENT}[[nodiscard]] {ty}& {member}_place_() override {{ return this->held_.{member}; }}\n"
        ));
        read.push_str(&format!(
            "{INDENT}[[nodiscard]] {ty}& {member}_place_() {{ return ::{ns}::owned(held_).{member}_place_(); }}\n"
        ));
    }
    answered.push_str(&format!(
        "{INDENT}{INDENT}[[nodiscard]] ::std::shared_ptr<::{ns}::held_value> copy_() const override {{ return ::std::make_shared<as_>(this->held_); }}\n"
    ));
    for (position, parent) in parents.iter().enumerate() {
        asked.push_str(&format!(
            "{INDENT}{INDENT}[[nodiscard]] virtual {parent} as_{position}_() const = 0;\n"
        ));
        answered.push_str(&format!(
            "{INDENT}{INDENT}[[nodiscard]] {parent} as_{position}_() const override {{ return {parent}(this->held_); }}\n"
        ));
        read.push_str(&format!(
            "{INDENT}operator {parent}() const {{ return held_->as_{position}_(); }}\n"
        ));
    }
    format!(
        "{template}class {name}\n{{\n  public:\n\
         {INDENT}struct of_ : ::{ns}::held_value\n{INDENT}{{\n{asked}{INDENT}}};\n\
         {INDENT}template <class S_>\n{INDENT}struct as_ final : ::{ns}::held_as<of_, S_>\n{INDENT}{{\n\
         {INDENT}{INDENT}using ::{ns}::held_as<of_, S_>::held_as;\n{answered}{INDENT}}};\n\n\
         {INDENT}{name}() = default;\n\
         {INDENT}template <class S_>\n{INDENT}{INDENT}requires ::{ns}::inherits<S_, {name}>\n\
         {INDENT}{name}(S_ value_) : held_{{::std::make_shared<as_<S_>>(::std::move(value_))}}\n{INDENT}{{\n{INDENT}}}\n\n\
         {read}\
         {INDENT}friend bool operator==(const {name}& lhs_, const {name}& rhs_) {{ return lhs_.held_ && rhs_.held_ ? lhs_.held_->equal_(*rhs_.held_) : !lhs_.held_ && !rhs_.held_; }}\n\n\
         {INDENT}::{ns}::shared_held<of_> held_;\n}};\n"
    )
}

#[cfg(test)]
mod tests {
    use hgl_analyser::{Argument, CORE_FILES, ParsedFile, Scalar, Type, analyse};
    use hgl_diagnostics::{Diagnostics, render};
    use hgl_lexer::lex;
    use hgl_parser::{Entry, Limits, parse};
    use hgl_source::SourceMap;

    use super::{Keeps, template_keeps};

    /// #2800: a mutual cycle member whose tentative `true` assumed an active
    /// ancestor is not cached when that ancestor later fails on another field.
    #[test]
    fn a_mutual_cycle_member_is_not_cached_before_its_ancestor_finishes() {
        let source = concat!(
            "module m\n",
            "struct A<T> {\n",
            "    b: B<T>?\n",
            "    c: C<T>?\n",
            "}\n",
            "struct B<T> {\n",
            "    a: A<T>?\n",
            "}\n",
            "struct C<T> {\n",
            "    bad: T?\n",
            "}\n",
        );
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let mut trees = Vec::new();
        for (name, text) in std::iter::once(("m.hgl", source)).chain(CORE_FILES) {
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
        let module = program
            .modules
            .iter()
            .position(|module| module.path == "m")
            .expect("module m");
        let decl = |name: &str| {
            program.modules[module]
                .declarations
                .iter()
                .position(|decl| decl.name == name)
                .expect(name)
        };
        let (a, b) = ((module, decl("A")), (module, decl("B")));
        let args = [Argument::Type(Type::Nullable(Box::new(Type::Scalar(
            Scalar::I64,
        ))))];
        let mut keeps = Keeps::default();
        assert!(!template_keeps(&program, a, &args, &mut keeps));
        assert!(!template_keeps(&program, b, &args, &mut keeps));
    }

    /// #2800: a valid TYPE-6 cycle with a 2-way diamond reuses tentative
    /// successes while the cycle root is active and promotes them once the
    /// root closes, instead of repeating the walk exponentially.
    #[test]
    fn a_valid_type_6_cycle_reuses_tentative_results() {
        let depth = 36;
        let mut source = format!(
            "module m\n\
             struct S0<T> {{\n\
             \x20   value: T\n\
             \x20   back: S{depth}<T>?\n\
             }}\n"
        );
        for level in 1..=depth {
            let prev = level - 1;
            source.push_str(&format!(
                "struct S{level}<T> {{\n\
                 \x20   a: S{prev}<T>?\n\
                 \x20   b: S{prev}<T>?\n\
                 }}\n"
            ));
        }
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
        let module = program
            .modules
            .iter()
            .position(|module| module.path == "m")
            .expect("module m");
        let top = (
            module,
            program.modules[module]
                .declarations
                .iter()
                .position(|decl| decl.name == format!("S{depth}"))
                .expect("top struct"),
        );
        let args = [Argument::Type(Type::Scalar(Scalar::I64))];
        let mut keeps = Keeps::default();
        assert!(template_keeps(&program, top, &args, &mut keeps));
        assert!(keeps.tentative_stack.is_empty());
        assert_eq!(keeps.results.len(), depth + 1);
    }
}
