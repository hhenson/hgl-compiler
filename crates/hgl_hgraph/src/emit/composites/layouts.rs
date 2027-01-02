//! Writes struct declarations, templates, layouts and their C++ traits.

use hgl_analyser::ConstantTypes;
use hgl_analyser::LayoutChecks;
use hgl_analyser::TypeValues;
use hgl_analyser::hir::resolve_index;
use std::collections::{BTreeSet, HashMap};

use hgl_analyser::{
    Argument as GenericArgument, ConstantValue, Detail, GenericKind, GenericParameter, NamedKind,
    Program, Type,
};
use hgl_diagnostics::Location;
use hgl_lower::types::{
    ancestors, argument_marks_omission, has_key_parts, holds_atomic, holds_itself, holds_window,
    is_nullable, is_nullable_any, property_type, structs_in, visit_structs, walk_types,
};

use crate::emit::Emitter;
use crate::emit::composites::changes_whole;
use crate::emit::expressions::integer_literal;
use crate::emit::names::{self, identifier, module_namespace};
use crate::emit::reasons;
use crate::emit::types::{
    Declaring, cpp_type, cpp_type_in, cpp_type_in_with, enum_member, template_argument,
};
use crate::emit::values::INDENT;
use crate::runtime;

mod dependencies;

use dependencies::{incomplete, recursive_delta};

// TYPE-6: write a self-holding nullable payload as `hglrt::recursive`
// wherever it occurs, so its definition need not be complete here.
pub(crate) use hgl_lower::types::recursive_struct as indirect_payload;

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
    /// Nominal descendants to register once every schema is defined.
    pub(crate) registration: String,
    /// TYPE-3: a silent parent endpoint still needs its leaf schemas.
    pub(crate) registration_parents: Vec<(usize, usize)>,
    /// A concrete generic bundle with one or more nominal parents.
    pub(crate) generic_leaf: bool,
    /// The module's structs its definition needs defined before it: each
    /// it holds, and for an abstract one each it inherits from.
    pub(crate) holds: BTreeSet<usize>,
}

type Decl = (usize, usize);
type ApplicationEntry<T> = (Vec<GenericArgument>, T);

/// TYPE-3, GEN-10: only register a leaf when the analyser can infer
/// a valid application from its parent, even for a silent endpoint.
pub(crate) fn specialized_leaf(program: &Program, owner: Decl, parent: &Type) -> Option<String> {
    ancestors(program, owner).iter().find_map(|pattern| {
        let leaf = hgl_analyser::infer_struct_from_parent(program, owner, pattern, parent)?;
        let leaf = cpp_type(program, &leaf);
        #[cfg(test)]
        tests::INFERRED.with_borrow_mut(|inferred| inferred.extend(leaf.clone()));
        leaf
    })
}

/// Shared memo and cycle-tracking state for [`template_keeps`] across
/// recursive type checks and delta probes (#2800).
pub(in crate::emit) struct Keeps {
    /// Final `template_keeps` answers that did not depend on an active
    /// ancestor, grouped by struct declaration `(module, declaration)`.
    results: HashMap<Decl, Vec<ApplicationEntry<bool>>>,
    /// Applications currently on the recursion stack, mapped to their stack
    /// depth, grouped by struct declaration.
    active: HashMap<Decl, Vec<ApplicationEntry<usize>>>,
    /// Tentative `true` results that assumed an active ancestor at the stored
    /// depth (`dep < depth_when_checked`), reused within the cycle and either
    /// promoted to `results` if the ancestor closes cleanly or discarded if it
    /// fails.
    tentative: HashMap<Decl, Vec<ApplicationEntry<usize>>>,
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
    // Keep references in sync with the layouts written by struct_declaration.
    if recursive_delta(program, (module, declaration), arguments) {
        return None;
    }
    if program
        .holds_type_value(&Type::Named {
            widths: None,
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

/// TYPE-6, TYPE-18: determine the declaration's layout before applying
/// generic arguments. Both emission and parent selection must agree.
fn declares_delta(program: &Program, owner: Decl) -> Option<bool> {
    let Detail::Struct(read) = program.modules[owner.0].details.get(owner.1)? else {
        return None;
    };
    let mut holds_type = false;
    for member in &read.members {
        holds_type |= program.holds_type_value(&member.ty).ok()?;
    }
    Some(!holds_type && !recursive_delta(program, owner, &[]))
}

/// TYPE-3, TYPE-9: a parent needs its own nominal schema when it can be
/// temporal itself or connects a leaf to a temporal ancestor.
pub(in crate::emit) fn nominal_layout(program: &Program, owner: Decl) -> bool {
    declares_delta(program, owner) == Some(true)
        || has_temporal_ancestor(
            program,
            &ancestors(program, owner),
            &layout_queries(program, owner),
        )
}

fn has_temporal_ancestor(program: &Program, ancestors: &[Type], queries: &[ConstantValue]) -> bool {
    // TYPE-3: the parent arguments can name the leaf template's parameters.
    let within = Declaring {
        queries,
        held: true,
    };
    ancestors
        .iter()
        .any(|parent| has_delta_in(program, parent, Some(within)))
}

/// True where the struct application `ty` has an emitted C++ delta layout
/// (`hglrt::delta_of<S>`, TYPE-6, TYPE-16, TYPE-18): its required deltas are
/// acyclic, neither its declared fields nor this application holds a `Type`
/// value, each declared field's delta property has a C++ type, and the
/// application's C++ delta type is written.
pub(in crate::emit) fn has_delta(program: &Program, ty: &Type) -> bool {
    has_delta_in(program, ty, None)
}

fn has_delta_in(program: &Program, ty: &Type, within: Option<Declaring>) -> bool {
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
        within,
        &mut keeps,
    )
    .is_none()
    {
        return false;
    }
    let queries = layout_queries(program, (*module, *declaration));
    let delta = Declaring {
        queries: &queries,
        held: true,
    };
    read.members.iter().all(|member| {
        cpp_type_in_with(
            program,
            &property_type(program, &member.ty),
            Some(delta),
            &mut keeps,
        )
        .is_some()
    })
}

/// `<A, B>` of a struct's generic `arguments`, or nothing for a struct
/// with no generic parameters. `None` where one is not written yet, and
/// where the struct takes a pack the target does not write (`pack_shape`).
/// Each is written in the template's order (`template_order`), the pack's
/// types after the others (GEN-10). `delta` where they are the arguments of
/// the struct's delta ([`type_argument`]).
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
    let shape = pack_shape(program, read);
    // GEN-10c: Pair<...Ts> can name a fixed-arity field inside a
    // variadic template. The analyser checks the width at application,
    // where template_keeps also sees each argument of the nested field.
    if within.is_some()
        && let [GenericArgument::Type(ty @ Type::Parameter { .. })] = arguments
        && names_pack(program, ty)
        && read
            .generics
            .iter()
            .all(|parameter| matches!(parameter.kind, GenericKind::Type | GenericKind::Plain))
        && layout_queries(program, struct_of).is_empty()
    {
        let pack = type_argument(program, ty, within, delta, keeps)?;
        return Some(format!("<{pack}...>"));
    }
    let fixed = read.generics.len() - usize::from(shape == PackShape::One);
    if shape == PackShape::Unsupported
        || (shape == PackShape::One && arguments.len() < fixed)
        || (shape == PackShape::Plain && arguments.len() != fixed)
        || (shape == PackShape::One && !layout_queries(program, struct_of).is_empty())
    {
        return None;
    }
    // TYPE-25.8, #4433: a parameter that a key's parts come with is the key
    // where it stands in one and the plain struct elsewhere, and a C++
    // template's is one type.
    if arguments
        .iter()
        .any(|argument| matches!(argument, GenericArgument::Type(ty) if has_key_parts(ty)))
    {
        return None;
    }
    if program.splits_pack(read, arguments) || !template_keeps(program, struct_of, arguments, keeps)
    {
        return None;
    }
    let bindings = read.single_arguments(arguments);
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
                let written = type_argument(program, ty, within, delta, keeps)?;
                Some(if within.is_some() && names_pack(program, ty) {
                    format!("{written}...")
                } else {
                    written
                })
            }
            GenericArgument::NoResult => None,
            GenericArgument::Constant(constant) => match &generic.kind {
                GenericKind::Value(ty @ Type::Parameter { .. }) => {
                    let ty = program.checked_layout_type(ty, &bindings);
                    dependent_argument(program, &constant.value, ty, queries)
                }
                GenericKind::Value(ty) => {
                    let ty = program
                        .checked_struct_type(read, arguments, ty)
                        .unwrap_or_else(|| program.checked_layout_type(ty, &bindings));
                    constant_argument(program, &constant.value, &GenericKind::Value(ty), queries)
                }
                kind => constant_argument(program, &constant.value, kind, queries),
            },
        })
        .collect();
    let mut written = written?;
    for reflected in layout_queries(program, struct_of) {
        let applied = program.checked_layout_query(&reflected, &bindings);
        written.push(type_tag(program, &applied, queries)?);
    }
    Some(format!("<{}>", written.join(", ")))
}

/// The type argument `ty` of a struct as its template is given it, or as
/// its delta's is where `delta`. A parameter of the struct being declared is
/// passed on as it was given.
///
/// TYPE-3, TYPE-11, TYPE-16: a window's value is a list of its samples, which
/// has neither its bounds nor its delta, the arrival. An argument that holds
/// one is `hglrt::windowed<V, D, Identity>` for the value and the delta
/// alike, so that `delta<T>` in either is the arrival.
///
/// TYPE-3, TYPE-9, TYPE-16: a value of `Box<atomic<Quote>>` is one of
/// `Box<Quote>`, and the two deltas differ, as an atomic's is the whole value.
/// An argument that holds an atomic is so given to the delta with its own
/// delta, `hglrt::applied_t<V, D>`, which is V where D is V's own: a
/// parameter of the struct being declared may be given either.
fn type_argument(
    program: &Program,
    ty: &Type,
    within: Option<Declaring>,
    delta: bool,
    keeps: &mut Keeps,
) -> Option<String> {
    if within.is_some()
        && let Some(given) = template_argument(program, ty)
    {
        return Some(given);
    }
    let value = cpp_type_in_with(program, ty, within, keeps)?;
    if holds_window(ty) {
        let arrival = cpp_type_in_with(program, &Type::delta(ty.clone()), within, keeps)?;
        // None for a window of the declared struct's own parameter, whose
        // identity its template does not know.
        let identity = type_tag(program, &ConstantValue::Type(Box::new(ty.clone())), None)?;
        return Some(format!(
            "::{}::windowed<{value}, {arrival}, {identity}>",
            runtime::NAMESPACE
        ));
    }
    if !delta || !changes_whole(ty) {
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
/// * An optional field whose `?` the arguments make such a mark by a part of
///   its type, `list<T>?` given an `atomic<Quote>` (TYPE-12, TYPE-14).
/// * An argument that holds an atomic, of a struct with a list or a
///   dictionary whose member's delta has no C++ type, `list<Tree<T>>` of a
///   `Tree` that holds itself (TYPE-6): the template takes the library's
///   default there (`member_delta`), which is of the value the atomic holds.
/// * A window in a type argument, unless the struct has a parameter under
///   `delta<...>` ([`takes_windows`]) and each field that names the one given
///   the window has a form that [`keeps_windows`] takes.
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
    // The arguments that `part` of a field stands for: those the parameter
    // it is takes, a pack's each, or the one that a pack's member `Ts[0]`
    // names. None for any other type.
    let bindings = read.single_arguments(arguments);
    let none: &[GenericArgument] = &[];
    let given_to = |part: &Type| {
        let (at, member) = match part {
            Type::Parameter { at, .. } => (*at, None),
            Type::PackMember { pack, key, .. } => (*pack, Some(&key.value)),
            _ => return none,
        };
        let given = read
            .generics
            .iter()
            .position(|generic| generic.at == at)
            .map_or(none, |slot| &arguments[read.taken(slot, arguments.len())]);
        match member {
            None => given,
            Some(key) => match program.checked_layout_query(key, &bindings) {
                ConstantValue::Int(key) => resolve_index(key, given.len())
                    .map_or(none, |position| &given[position..=position]),
                _ => none,
            },
        }
    };
    /// The generic parameters `ty` writes `T?` of, at any depth, and each
    /// under an `atomic<...>`: a nullable given `T?` keeps one nullable
    /// (TYPE-14), and one given `atomic<T>` has the atomic's optional
    /// delta (TYPE-16), where the template would hold an optional of an
    /// optional.
    fn made_nullable(program: &Program, ty: &Type, found: &mut Vec<Type>) {
        walk_types(ty, &mut |part| match part {
            Type::Nullable(inner) => {
                if template_argument(program, inner).is_some() {
                    found.push((**inner).clone());
                }
            }
            Type::Atomic(inner) => walk_types(inner, &mut |part| {
                if template_argument(program, part).is_some() {
                    found.push(part.clone());
                }
            }),
            _ => {}
        });
    }
    if arguments
        .iter()
        .any(|argument| matches!(argument, GenericArgument::Type(ty) if holds_window(ty)))
        && !(takes_windows(program, struct_of)
            && members
                .iter()
                .map(|member| &member.ty)
                .chain(&read.parents)
                .all(|ty| keeps_windows(program, ty, true, &given_to)))
    {
        return false;
    }
    for ty in members.iter().map(|member| &member.ty).chain(&read.parents) {
        let mut kept = true;
        walk_types(ty, &mut |part| match part {
            Type::Nullable(payload) => {
                if given_to(payload)
                    .iter()
                    .any(|given| matches!(given, GenericArgument::Type(Type::Atomic(_))))
                {
                    kept = false;
                }
            }
            Type::Delta(of) => walk_types(of, &mut |inner| {
                if given_to(inner).iter().any(
                    |given| matches!(given, GenericArgument::Type(given) if holds_atomic(given)),
                ) {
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
            held: true,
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
    // A template with no delta layout has no property to differ (TYPE-6,
    // TYPE-18). Where the search for one reached its limit, which the
    // declaration reports, the application is declined.
    if members
        .iter()
        .any(|member| argument_marks_omission(program, read, arguments, &member.ty))
        && declares_delta(program, struct_of) != Some(false)
    {
        return false;
    }
    // A struct's parents are written in its template too: `Mid<T> :
    // Base<T?>` converts to `Base<T?>`.
    let mut nullable_of = Vec::new();
    for ty in members.iter().map(|member| &member.ty).chain(&read.parents) {
        made_nullable(program, ty, &mut nullable_of);
    }
    let flattened = nullable_of.iter().any(|part| {
        given_to(part).iter().any(|argument| match argument {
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
    // (`indirect_payload`), which the template is not (TYPE-6).
    // Such an application is not written yet.
    for ty in members.iter().map(|member| &member.ty).chain(&read.parents) {
        let mut indirect = false;
        walk_types(ty, &mut |part| {
            if let Type::Nullable(payload) = part
                && given_to(payload).iter().any(|argument| {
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
        visit_structs(ty, &mut |decl, given| {
            if !given.is_empty() {
                nested.push((decl, given.to_vec()));
            }
        });
    }
    nested.into_iter().all(|(of, given)| {
        let given: Option<Vec<GenericArgument>> = given
            .iter()
            .flat_map(|argument| match argument {
                // The struct's own pack passed on whole, `Base<...Ts>`.
                GenericArgument::Type(part @ Type::Parameter { .. }) => {
                    given_to(part).iter().cloned().map(Some).collect()
                }
                GenericArgument::Type(ty) => vec![
                    program
                        .checked_struct_type(read, arguments, ty)
                        .map(GenericArgument::Type),
                ],
                GenericArgument::Constant(constant) => {
                    let value = program.checked_layout_query(&constant.value, &bindings);
                    vec![Some(GenericArgument::Constant(hgl_analyser::Constant {
                        text: constant.text.clone(),
                        value,
                    }))]
                }
                GenericArgument::NoResult => vec![Some(argument.clone())],
            })
            .collect();
        given.is_some_and(|given| template_keeps(program, of, &given, keeps))
    })
}

/// True where the C++ template of the struct `owner` can be given a window
/// (TYPE-16, GEN-1a): one of its fields or parents has a parameter under
/// `delta<...>`, or passes one on to a struct that has. Both its layouts name
/// the value of a parameter as `hglrt::held_t` of it then (`Declaring::held`).
pub(in crate::emit) fn takes_windows(program: &Program, owner: Decl) -> bool {
    let mut seen = vec![owner];
    let mut next = 0;
    while let Some(&(module, declaration)) = seen.get(next) {
        next += 1;
        let Some(Detail::Struct(read)) = program.modules[module].details.get(declaration) else {
            continue;
        };
        let mut found = false;
        for ty in read
            .members
            .iter()
            .map(|member| &member.ty)
            .chain(&read.parents)
        {
            walk_types(ty, &mut |part| {
                if let Type::Delta(of) = part {
                    walk_types(of, &mut |inner| {
                        found |= template_argument(program, inner).is_some()
                    });
                }
            });
            visit_structs(ty, &mut |of, given| {
                let passes_on = given.iter().any(|argument| {
                    matches!(argument, GenericArgument::Type(ty) if template_argument(program, ty).is_some())
                });
                if passes_on && !seen.contains(&of) {
                    seen.push(of);
                }
            });
        }
        if found {
            return true;
        }
    }
    false
}

/// True where the template says what a field or a parent of type `ty` is, and
/// its delta, for a parameter given a window (TYPE-11, TYPE-16): `whole` where
/// `ty` is the field's own type. `given_to` gives the arguments a parameter
/// stands for.
///
/// * `value: T` holds the samples, and its delta is the arrival.
/// * `delta<T>` is the arrival, at any depth, and its own delta is the
///   arrival's: a set that arrives changes by its members. `hglrt::delta_t`
///   of the arrival's C++ type says it unless the arrival holds an atomic.
/// * `Slot<T>` is that struct's to say (`template_keeps`).
///
/// A parameter in any other place, `list<T>` or `delta<list<T>>`, is declined.
fn keeps_windows<'a>(
    program: &Program,
    ty: &Type,
    whole: bool,
    given_to: &dyn Fn(&Type) -> &'a [GenericArgument],
) -> bool {
    let windows = |part: &Type| {
        given_to(part)
            .iter()
            .filter_map(|given| match given {
                GenericArgument::Type(given) if holds_window(given) => Some(given),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let free = |ty: &Type| {
        let mut free = true;
        walk_types(ty, &mut |part| free &= windows(part).is_empty());
        free
    };
    let inside = |ty: &Type| keeps_windows(program, ty, false, given_to);
    match ty {
        Type::Parameter { .. } | Type::PackMember { .. } => whole || windows(ty).is_empty(),
        Type::Delta(of) if template_argument(program, of).is_some() => windows(of)
            .into_iter()
            .all(|given| !changes_whole(&Type::delta(given.clone()))),
        Type::Named { arguments, .. } => arguments.iter().all(|argument| match argument {
            GenericArgument::Type(ty) => template_argument(program, ty).is_some() || free(ty),
            GenericArgument::Constant(_) | GenericArgument::NoResult => true,
        }),
        Type::Nullable(inner) | Type::List { element: inner, .. } | Type::Set(inner) => {
            inside(inner)
        }
        Type::Dict { key, value } => inside(key) && inside(value),
        Type::Tuple(positions) => positions.iter().all(inside),
        _ => free(ty),
    }
}

/// A constant generic argument of a struct (GEN-8) as a C++ template
/// argument: an integer, a `bool`, an enum's member, an `f64` (C++ tells
/// `-0.0` from `0.0` as a template argument, as TYPE-3 does an argument
/// by its value, UNIT-13), a compiled `Type` identity (TYPE-18), the tag of
/// a `str`, a `duration`, a struct or a collection (`value_tag`), or a generic
/// value parameter of the struct being declared or an `i64` worked out from
/// one. `kind` is of the parameter that takes it. `None` for any other.
fn constant_argument(
    program: &Program,
    value: &ConstantValue,
    kind: &GenericKind,
    queries: Option<&[ConstantValue]>,
) -> Option<String> {
    let deduced = matches!(kind, GenericKind::Value(Type::Unknown | Type::Hole));
    // UNIT-13, GEN-13: the name would give another tag than the fields.
    if let GenericKind::Value(slot) = kind {
        assert!(
            !value.names_a_read_struct(program, slot),
            "internal error: the analyser left a struct constant by its name in a `{slot}`"
        );
    }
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
        ConstantValue::Type(_)
        | ConstantValue::InstanceTypeQuery { .. }
        | ConstantValue::Boxed(..)
        | ConstantValue::BoxRead(..) => type_tag(program, value, queries),
        // UNIT-13, GEN-13: a struct constant named in a type is its fields
        // here, so the name and the fields written out give one tag, in a
        // collection too.
        ConstantValue::Str(_)
        | ConstantValue::Duration(_)
        | ConstantValue::Struct(..)
        | ConstantValue::List(_)
        | ConstantValue::Tuple(_)
        | ConstantValue::Set(..)
        | ConstantValue::StringSet(_)
        | ConstantValue::Dict(..) => value_tag(program, value),
        // EXPR-7, GEN-5k: a field or entry declared as any already
        // supplies a box. Its index may depend on the enclosing layout.
        value if value.is_box_projection() => type_tag(program, value, queries),
        // UNIT-13: a call returning any already supplies a box.
        // One of a struct or a collection that is not all known is its name,
        // by which the analyser tells it from another.
        ConstantValue::Named { .. } if matches!(kind, GenericKind::Value(ty) if ty.is_any_box() || is_tagged(ty)) => {
            value_tag(program, value)
        }
        ConstantValue::Null
            if matches!(kind, GenericKind::Value(ty)
                if is_nullable(ty) && (is_nullable_any(ty) || is_tagged(ty))) =>
        {
            value_tag(program, value)
        }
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

/// [`constant_argument`] for a parameter whose type is another parameter of
/// its struct, the `rate` of `Rated<T, const rate: T>` (GEN-2, GEN-13a). `ty`
/// is what the application gives that parameter.
///
/// The template takes such a value as `auto`, so C++ converts nothing and the
/// argument has to have the C++ type of `ty` itself: `Rated<f64, 1>` is
/// `Rated<f64, 1.0>` (EXPR-5). `None` where a template being declared leaves
/// `ty` open and the value does not already have that type: its `1` may be an
/// `i64` or an `f64`.
fn dependent_argument(
    program: &Program,
    value: &ConstantValue,
    ty: Type,
    queries: Option<&[ConstantValue]>,
) -> Option<String> {
    let payload: &Type = match &ty {
        Type::Nullable(payload) => payload,
        ty => ty,
    };
    let real = *payload == Type::Scalar(hgl_analyser::Scalar::F64);
    let open = template_argument(program, payload).is_some();
    match value {
        ConstantValue::Parameter { name, at } if queries.is_some() => {
            let parameter = names::template_parameter(name);
            match parameter_kind(program, *at)? {
                GenericKind::Value(declared) if *declared == ty => Some(parameter),
                // One with no written type may hold the integer it was given.
                GenericKind::Value(declared) if declared.is_untold() && real && *payload == ty => {
                    Some(format!("static_cast<::hgraph::Float>({parameter})"))
                }
                GenericKind::Value(declared) if declared.is_untold() && (real || open) => None,
                _ => Some(parameter),
            }
        }
        ConstantValue::Null if is_nullable(&ty) => value_tag(program, value),
        _ if open => None,
        ConstantValue::Int(number) if real => Some(format!("({:?})", *number as f64)),
        ConstantValue::Int(number) => Some(format!(
            "static_cast<::hgraph::Int>({})",
            integer_literal(*number)
        )),
        value => constant_argument(program, value, &GenericKind::Value(ty), queries),
    }
}

/// True where a value of `ty` is written as a tag (`value_tag`): `ty` is a
/// struct, a list, a tuple, a set or a dictionary, or the nullable of one.
fn is_tagged(ty: &Type) -> bool {
    let ty: &Type = match ty {
        Type::Nullable(payload) => payload,
        ty => ty,
    };
    matches!(
        ty,
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } | Type::List { .. }
            | Type::Tuple(_)
            | Type::Set(_)
            | Type::Dict { .. }
    )
}

/// What the struct that declares a generic parameter at `at` says it takes.
/// `None` for a parameter of anything but a struct.
fn parameter_kind(program: &Program, at: Location) -> Option<&GenericKind> {
    let details = program.modules.iter().flat_map(|module| &module.details);
    details
        .filter_map(|detail| match detail {
            Detail::Struct(read) => Some(&read.generics),
            _ => None,
        })
        .flatten()
        .find(|generic| generic.at == at)
        .map(|generic| &generic.kind)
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
        ConstantValue::Parameter { at, .. } => {
            parameter_kind(program, *at)
                == Some(&GenericKind::Value(Type::Scalar(hgl_analyser::Scalar::I64)))
        }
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

/// TYPE-8, TYPE-18, FMT-5: concrete applications carry the analyser's canonical
/// identity for nominal matching and its canonical spelling for display. A
/// generic layout forwards that same tag as an extra C++ template argument.
fn type_tag(
    program: &Program,
    value: &ConstantValue,
    queries: Option<&[ConstantValue]>,
) -> Option<String> {
    // GEN-5k, TYPE-14: a projected optional box can resolve to null.
    // Use the same tag as a directly supplied constant in either case.
    if (value.is_box_projection()
        || matches!(
            value,
            ConstantValue::Boxed(..)
                | ConstantValue::BoxRead(..)
                | ConstantValue::Named { .. }
                | ConstantValue::Null
        ))
        && let Some(tag) = value_tag(program, value)
    {
        return Some(tag);
    }
    if let ConstantValue::Type(ty) = value
        && let Some(identity) = ty.identity()
    {
        // TYPE-25.6: reflected key parts follow declaration order.
        let spelling = ty.reflected_spelling(program);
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

/// TYPE-3, TYPE-8, TYPE-18, FMT-5: an `any`, `str`, `duration`, struct or
/// collection argument has no C++ template parameter type of its own, so it is
/// carried as the same structural tag a `Type` is: its identity, `canonical_value`, which
/// tells one value from another, and the text FMT-5 writes in a type's
/// text, `Two<"x, y", "z">`, `Timed<5m>` and `Kept<Pair(a: 1, b: 2.0)>`.
///
/// For an ordinary value only: a temporal value of such a struct is still
/// declined. The text of a `str` has FMT-5's escapes. Its identity need not:
/// it only tells values apart.
fn value_tag(program: &Program, value: &ConstantValue) -> Option<String> {
    let identity = hgl_analyser::canonical::canonical_value(program, value)?;
    let spelling = value
        .reflected_spelling(program)
        .unwrap_or_else(|| identity.clone());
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
            if hgl_analyser::canonical::canonical_value(program, &query).is_none()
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
            visit_structs(ty, &mut |child, arguments| {
                for argument in arguments {
                    if let GenericArgument::Constant(constant) = argument
                        && (constant.value.is_box_projection()
                            || matches!(
                                constant.value,
                                ConstantValue::Type(_)
                                    | ConstantValue::InstanceTypeQuery { .. }
                                    | ConstantValue::Boxed(..)
                                    | ConstantValue::BoxRead(..)
                            ))
                    {
                        record(constant.value.clone());
                    }
                }
                let nested = collect(program, child, memo);
                if !nested.is_empty()
                    && let Detail::Struct(target) = &program.modules[child.0].details[child.1]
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

/// How a struct's generic parameters take a type pack (GEN-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PackShape {
    /// No pack: each parameter takes one argument.
    Plain,
    /// One pack, C++'s `class... Ts_`, written after the other parameters
    /// (`template_order`). A tuple can expand it in place, a field or a
    /// parent can take it as a whole argument list, and either can name
    /// one member of it by a constant index (GEN-17).
    One,
    /// Any other use of a pack, which the target does not write yet.
    Unsupported,
}

/// The [`PackShape`] of the struct `read`.
fn pack_shape(program: &Program, read: &hgl_analyser::StructType) -> PackShape {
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
                    matches!(ty, Type::Parameter { .. }) || pack_only_in_tuples(program, ty, pack.at)
                }
                GenericArgument::Constant(_) | GenericArgument::NoResult => true,
            }
        }))
    };
    // GEN-10c: a field can forward the pack directly as arguments of a struct.
    let field = |ty: &Type| {
        if let Type::Named { arguments, .. } = ty
            && arguments.iter().all(|argument| match argument {
                GenericArgument::Type(inner) => {
                    matches!(inner, Type::Parameter { at, .. } if *at == pack.at)
                        || !names_open_pack(program, inner, pack.at)
                }
                GenericArgument::Constant(_) | GenericArgument::NoResult => true,
            })
        {
            return true;
        }
        pack_only_in_tuples(program, ty, pack.at)
    };
    if packs.len() > 1
        || !read.parents.iter().all(passed_on)
        || !read.members.iter().all(|member| field(&member.ty))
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

/// True where `ty` names the pack declared at `at`, itself or inside it,
/// other than as one member at a known position or integer expression,
/// `Ts[0]` or `Ts[k]` (GEN-17).
fn names_open_pack(program: &Program, ty: &Type, at: Location) -> bool {
    let mut found = false;
    walk_types(ty, &mut |part| {
        found |= match part {
            Type::Parameter { at: own, .. } => *own == at,
            // GEN-17: a key that the template cannot spell as an integer
            // constant expression has no C++ spelling here.
            Type::PackMember { pack, .. } => {
                *pack == at && template_argument(program, part).is_none()
            }
            _ => false,
        };
    });
    found
}

/// True where `ty` names the pack declared at `at` only as a position of a
/// tuple, where a pack expands (`substitute` of the analyser), or as one
/// member at a supported position, and nowhere the pack would stand for a single
/// type.
fn pack_only_in_tuples(program: &Program, ty: &Type, at: Location) -> bool {
    match ty {
        Type::Parameter { at: own, .. } => *own != at,
        Type::Tuple(positions) => positions.iter().all(|position| {
            matches!(position, Type::Parameter { at: own, .. } if *own == at)
                || pack_only_in_tuples(program, position, at)
        }),
        Type::Named { arguments, .. } => arguments.iter().all(|argument| match argument {
            GenericArgument::Type(inner) => !names_open_pack(program, inner, at),
            _ => true,
        }),
        Type::Nullable(inner)
        | Type::List { element: inner, .. }
        | Type::Set(inner)
        | Type::Delta(inner)
        | Type::Keyed(inner, _)
        | Type::Atomic(inner) => pack_only_in_tuples(program, inner, at),
        Type::Dict { key, value }
        | Type::Result {
            value: key,
            error: value,
        } => pack_only_in_tuples(program, key, at) && pack_only_in_tuples(program, value, at),
        Type::RollingWindow { value, .. } => pack_only_in_tuples(program, value, at),
        // `Ts[key]` (GEN-17) reads one of the pack's types, which
        // `hglrt::member_t` does for a literal or integer parameter expression.
        Type::PackMember { .. } => !names_open_pack(program, ty, at),
        Type::Scalar(_)
        | Type::TypeValue
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown
        | Type::Hole => true,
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
            // as a `str`, a `duration`, a struct or a collection one does
            // (`value_tag`).
            // One of another parameter's type has the type of its argument
            // (GEN-13a, `dependent_argument`).
            GenericKind::Value(
                Type::Unknown
                | Type::Parameter { .. }
                | Type::TypeValue
                | Type::Scalar(
                    hgl_analyser::Scalar::Any
                    | hgl_analyser::Scalar::Str
                    | hgl_analyser::Scalar::Duration,
                ),
            ) => format!("auto {name}"),
            GenericKind::Value(ty) if is_nullable_any(ty) || is_tagged(ty) => {
                format!("auto {name}")
            }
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
        let owner = (self.module, index);
        if incomplete(program, self.abstract_structs, owner, &read.members) {
            self.refuse(at, &reasons::RECURSIVE_STRUCT);
            return;
        }
        let queries = layout_queries(program, (self.module, index));
        let Some((template, arguments, parameters)) =
            template_head(program, &read.generics, &queries)
                .filter(|_| pack_shape(program, read) != PackShape::Unsupported)
        else {
            self.refuse(at, &reasons::STRUCT_GENERIC_PARAMETER);
            return;
        };
        // A generic value parameter's type, an enum of another module's
        // among them, is named where the struct is declared. A struct's or a
        // collection's is not: its value is a tag (`value_tag`).
        for generic in &read.generics {
            if let GenericKind::Value(ty) = &generic.kind
                && !is_tagged(ty)
            {
                self.note_types(ty);
            }
        }
        let name = names::declared_type(declaration, index);
        let namespace = module_namespace(&declared.path);
        let qualified = format!("{namespace}::{name}{arguments}");
        let delta = format!("{namespace}::d_::{name}{arguments}");
        // TYPE-18, Proposed: these remain ordinary values, but have
        // no temporal form or auxiliary delta layout (TYPE-16).
        let Some(has_delta) = declares_delta(program, owner) else {
            self.refuse(at, &reasons::STORED_GENERIC_TYPE_LIMIT);
            return;
        };
        // The ordinary nullable representation and the availability of
        // the delta layout are independent (TYPE-6, TYPE-16).
        let self_holding = holds_itself(program, owner);
        // Each member: its name, its C++ type, and its delta's property's.
        let value = Declaring {
            queries: &queries,
            held: takes_windows(program, owner),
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
                    held: true,
                    ..value
                };
                cpp_type_in(program, &property_type(program, &member.ty), Some(delta))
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
        let is_abstract = self.abstract_structs.contains(&owner);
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
        let mut parent_ids = Vec::new();
        for ancestor in &ancestors {
            self.note_types(ancestor);
            let Some(written) = cpp_type_in(program, ancestor, Some(value)) else {
                self.refuse(at, reasons::with(&reasons::VALUE_TYPE, &[&ancestor]));
                return;
            };
            // TYPE-3: an abstract struct needs its local parents defined
            // before its conversions. A concrete leaf registers against
            // each parent, including those declared in other modules.
            if let Type::Named {
                module,
                declaration,
                ..
            } = ancestor
            {
                if !is_abstract {
                    parent_ids.push((*module, *declaration));
                } else if *module == self.module && *declaration != index {
                    holds.insert(*declaration);
                }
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
        // (`structs`). An abstract struct declares a nominal parent, with
        // the actual fields supplied by its leaf. TYPE-6: name even a struct
        // without a delta. Independently, result_or_null (ERR-15) needs
        // nullable_of to agree with the ordinary nullable representation.
        // TYPE-6, TYPE-18: a whole leaf and the intermediate schemas
        // connecting it to a temporal parent need no delta of their own.
        if has_delta || has_temporal_ancestor(program, &ancestors, &queries) {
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
            if bundle.is_empty() && !is_abstract {
                traits.push_str(&named_scalar(&specialized, &qualified));
            }
            // TYPE-3, TYPE-9: a silent input or an all-null field can
            // need the hierarchy before any leaf constructor is used.
            // The module header registers generic leaves once the
            // applications and their type headers are known (assemble).
            if !is_abstract && !bundle.is_empty() && !parents.is_empty() {
                layout.registration_parents = parent_ids;
                if parameters.is_empty() {
                    layout.registration = format!(
                        "inline const auto* const leaf_{index}_ = ::hgraph::value_schema_descriptor<{qualified}>::value_meta();\n"
                    );
                } else {
                    layout.generic_leaf = true;
                }
            }
            traits.push_str(&bundle);
        } else if !is_abstract && recursive_delta(program, owner, &[]) {
            traits.push_str(&named_scalar(&specialized, &qualified));
        }
        // TYPE-3, TYPE-9, TST-4: the name is also needed for a value
        // without a bundle, for example when a trace mismatch prints it.
        traits.push_str(&self.type_named_traits(
            index,
            &qualified,
            has_delta.then_some(delta.as_str()),
            &specialized,
            &parameters[..read.generics.len()],
        ));
        // Before the definitions: the delta of a struct with an `atomic<Node?>`
        // field names the nullable of a `Node` (TYPE-16).
        if self_holding {
            layout.parents.push_str(&format!(
                "{specialized}struct {ns}::nullable_of<{qualified}>\n{{\n{INDENT}using type = ::{ns}::recursive<{qualified}>;\n}};\n",
                ns = runtime::NAMESPACE,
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
    // TYPE-3, TYPE-9: only the concrete S_ knows its aggregate type at
    // the boundary between an ordinary value and HGraph's bundle.
    let mut asked =
        format!("{INDENT}{INDENT}[[nodiscard]] virtual ::hgraph::Value bundle_() const = 0;\n");
    let mut answered = format!(
        "{INDENT}{INDENT}[[nodiscard]] ::hgraph::Value bundle_() const override {{ return ::{ns}::detail::leaf_bundle(this->held_); }}\n"
    );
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
         {INDENT}{name}(S_ value_) : held_{{::std::make_shared<as_<S_>>(::std::move(value_))}}\n{INDENT}{{\n\
         {INDENT}{INDENT}::{ns}::detail::register_leaf<S_>();\n{INDENT}}}\n\n\
         {read}\
         {INDENT}friend bool operator==(const {name}& lhs_, const {name}& rhs_) {{ return lhs_.held_ && rhs_.held_ ? lhs_.held_->equal_(*rhs_.held_) : !lhs_.held_ && !rhs_.held_; }}\n\n\
         {INDENT}::{ns}::shared_held<of_> held_;\n}};\n"
    )
}

#[cfg(test)]
mod tests {
    use hgl_analyser::{Argument, Constant, ConstantValue, Detail, NamedKind, Scalar, Type};
    use hgl_diagnostics::Diagnostics;

    use super::{Keeps, cpp_type, template_keeps};
    use crate::emit::analysed;

    thread_local! {
        /// The C++ type of each leaf inferred from a parent, in order.
        pub(super) static INFERRED: std::cell::RefCell<Vec<String>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    /// TYPE-3, TYPE-14: a layout that its module defines and another of its
    /// layouts reaches is read once for the leaves to register.
    #[test]
    fn a_layout_reached_twice_infers_its_leaf_once() {
        let program = analysed(
            "module m\n\
             export abstract struct GenericParent<T> { id: T }\n\
             export struct Absent<T> : GenericParent<T> {}\n\
             export struct GenericBox { shape: GenericParent<i64>? = null }\n\
             export struct Mid { box: GenericBox }\n",
        );
        let mut diagnostics = Diagnostics::new();
        let lowered =
            hgl_lower::Lowered::of(&program, &hgl_lower::Limits::default(), &mut diagnostics);
        INFERRED.set(Vec::new());
        let output = crate::transpile_for(&lowered, &|_| true, None, &mut diagnostics);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let leaf = "Absent_hgl<::hgraph::Int>";
        let registered = format!("{leaf}>::value_meta()");
        assert!(
            output
                .files
                .iter()
                .any(|file| file.text.contains(&registered))
        );
        let inferred = INFERRED.take();
        let read = inferred.iter().filter(|name| name.contains(leaf)).count();
        assert_eq!(read, 1, "{inferred:?}");
    }

    /// TYPE-14, TYPE-16a: an atomic makes the `?` of `list<T>?` a mark of
    /// omission, which the template's delta property cannot leave out. A
    /// struct that stores a `Type` has no delta layout to differ (TYPE-18).
    #[test]
    fn an_argument_that_changes_an_optional_field_is_declined() {
        let program = analysed(concat!(
            "module m\n",
            "struct Quote { bid: i64 }\n",
            "struct Held<T> { xs: list<T>? }\n",
            "struct Tagged<T> {\n",
            "    xs: list<T>?\n",
            "    tag: Type\n",
            "}\n",
            "struct Uses {\n",
            "    whole: Held<atomic<Quote>>\n",
            "    plain: Held<i64>\n",
            "    nested: Held<Quote>\n",
            "    tagged: Tagged<atomic<Quote>>\n",
            "}\n",
        ));
        let module = program
            .modules
            .iter()
            .find(|module| module.path == "m")
            .expect("module m");
        let uses = module
            .declarations
            .iter()
            .position(|decl| decl.name == "Uses")
            .expect("Uses");
        let Detail::Struct(uses) = &module.details[uses] else {
            panic!("a struct");
        };
        let kept: Vec<bool> = uses
            .members
            .iter()
            .map(|member| cpp_type(&program, &member.ty).is_some())
            .collect();
        assert_eq!(kept, [false, true, true, true]);
    }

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
        let program = analysed(source);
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
        let program = analysed(&source);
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

    /// UNIT-13, GEN-13 (#5962): a retained struct-constant name in a nested
    /// dependent value slot (`list<T>` with `T = Pair`) must trip the writer's
    /// internal-error guard once the slot is substituted.
    #[test]
    #[should_panic(expected = "internal error: the analyser left a struct constant by its name")]
    fn a_retained_read_struct_name_in_a_nested_dependent_slot_is_an_internal_error() {
        let program = analysed(concat!(
            "module m\n",
            "struct Pair {\n",
            "    a: i64\n",
            "    b: f64\n",
            "}\n",
            "struct Listed<T, const s: list<T>> { q: i64 }\n",
            "const C: Pair = Pair(a: 1, b: 2.0)\n",
            "const PAIRS: list<Pair> = [C]\n",
            "const fn keep(x: Listed<Pair, PAIRS>) -> i64 => x.q\n",
        ));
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
        let listed = decl("Listed");
        let pair = decl("Pair");
        let pairs = decl("PAIRS");
        assert!(program.read_struct_constants.contains_key(&(module, pairs)));
        let unfolded = Type::Named {
            widths: None,
            name: "Listed".to_string(),
            module,
            declaration: listed,
            arguments: vec![
                Argument::Type(Type::Named {
                    widths: None,
                    name: "Pair".to_string(),
                    module,
                    declaration: pair,
                    arguments: Vec::new(),
                    kind: NamedKind::Struct,
                }),
                Argument::Constant(Constant {
                    text: "PAIRS".to_string(),
                    value: ConstantValue::Named {
                        module,
                        declaration: pairs,
                        offset_left_out: false,
                        shape: None,
                        nullable: false,
                        alias: None,
                    },
                }),
            ],
            kind: NamedKind::Struct,
        };
        let _ = cpp_type(&program, &unfolded);
    }

    /// UNIT-13 (#5962): an argument whose repeated references exceed the
    /// per-argument materialization bound retains its names without tripping
    /// the writer's internal-error guard.
    #[test]
    fn an_over_budget_collection_of_read_struct_names_is_not_an_internal_error() {
        let text = "a".repeat(2500);
        let source = format!(
            "module m\n\
             struct Tag {{ text: str }}\n\
             struct Listed<const xs: list<Tag>> {{ q: i64 }}\n\
             const BIG: Tag = Tag(text: \"{text}\")\n\
             struct Uses {{ xs: Listed<[BIG, BIG]> }}\n"
        );
        let program = analysed(&source);
        let module = program
            .modules
            .iter()
            .find(|module| module.path == "m")
            .expect("module m");
        let uses = module
            .declarations
            .iter()
            .position(|decl| decl.name == "Uses")
            .expect("Uses");
        let Detail::Struct(uses) = &module.details[uses] else {
            panic!("a struct");
        };
        assert!(cpp_type(&program, &uses.members[0].ty).is_some());
    }
}
