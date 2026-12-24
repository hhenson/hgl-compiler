//! A call's arguments, each given to a parameter of a function or to a
//! field of a struct, and the construction of a struct (EXPR-2, TYPE-3,
//! TYPE-5); the arguments of a call once checked, and one given to an
//! endpoint. Part of the typing pass ([`super`]).

use super::operands::ungrouped;
use super::slots::{Assigned, Slot, Takes};
use crate::body::{Site, TokenSite};
use crate::hir::{self, EndpointOperation, Expr, ExprKind, Value, ValueCategory};
use crate::program::{DeclarationKind, Program};
use crate::values::SourceUse;
use std::collections::HashSet;

use hgl_diagnostics::{Category, Location, Severity};
use hgl_source::Span;

use super::Typer;
use super::expressions::ExpressionFit;
use super::fit::{field_value_type, fixed_list_for_parameter, is_atomic_field, placed, whole};
use super::held::{holds_trace, ordinary_place, publications};
use super::inference::{
    Inferred, Places, has_tuple_equation, infer_complete, mentions, revisit_tuple_inputs,
};
use super::shared_packs::{contextual_inputs, is_pack, waiting_for_input, without_packs};
use super::unification::bare_parameter;
use crate::declared::is_optional;
use crate::types::{
    Argument, Detail, GenericKind, GenericParameter, NamedKind, Pack, StructType, Type,
};
use crate::{RESULT_FORMS, codes, error};

impl<'a> Typer<'a> {
    /// `Name<arguments>(fields)`: the construction of a generic struct
    /// with its arguments written.
    pub(super) fn typed_constructor(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
    ) -> (ExprKind, Type) {
        let (Some(name), Some(_)) = (node.name(), node.list_site()) else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let (owner, used) = (node.owner, node.used);
        let list = node.construction();
        // ERR-2: `ok` and `err` each take "no generic argument", and
        // no other result form has one to take. The form is read as it
        // would be without them.
        if !node.qualified() && RESULT_FORMS.contains(&name.text.as_ref()) {
            self.results.diagnostics.emit(
                error(
                    Category::Type,
                    codes::GENERIC_ARGUMENT_COUNT,
                    Location::new(self.env.file, name.span),
                    format!("`{}` takes no generic argument", name.text.as_ref()),
                    "ERR-2",
                )
                .with_note("a result's types come from the `result<T, E>` its place expects"),
            );
            if let Some(form) = self.result_form(
                &name,
                self.env.program.operand_use(list.owner, list.used),
                expected,
                ExpressionFit::Value,
            ) {
                return form;
            }
        }
        // The type the `read` pass gave `Name<arguments>`.
        let written = self.written_type_at(owner, used);
        match written.as_deref() {
            Some(Type::Named {
                module,
                declaration,
                arguments,
                ..
            }) if self.env.program.modules[*module].declarations[*declaration].kind
                == DeclarationKind::Struct =>
            {
                self.construct(
                    &name,
                    &list,
                    *module,
                    *declaration,
                    Some(arguments.clone()),
                    true,
                )
            }
            // GEN-8: "A call may supply its generic arguments as a
            // generic constructor does, `count<i64>(3)`." The `read`
            // pass kept them, the name being a function or an operator.
            _ => {
                let generics = self.call_arguments_at(owner, used);
                // TIME-9: an endpoint operation written with its generic
                // argument, `delta_value<i64>(out)`, is the form it is
                // without one, and is held to the same rules; so is one
                // named through an alias of core, `c::valid<i64>(a)`.
                if let Some(operation) = self.hook_operation(name.text.as_ref())
                    && self.language_name(node)
                {
                    let read = self.endpoint(operation, &name, &list);
                    if operation == EndpointOperation::Scheduled {
                        self.scheduled_generics(node, &name);
                    } else {
                        self.endpoint_generics(&name, generics, &read.0);
                    }
                    return read;
                }
                // So is `scheduled<T>()` where no hook stands: it is
                // judged as `scheduled()` is there (`call_read`), and
                // takes no generic argument.
                if EndpointOperation::language_form(name.text.as_ref())
                    == Some(EndpointOperation::Scheduled)
                    && self.language_name(node)
                {
                    self.scheduled_outside_hooks(node.at());
                    self.scheduled_generics(node, &name);
                    return self.unread_call(&list);
                }
                match (generics, self.named_declarations(node)) {
                    (Some(generics), Some(found)) => {
                        self.call_named(&name, &list, found, expected, Some(generics))
                    }
                    _ => self.unread_call(&list),
                }
            }
        }
    }

    /// The construction of the struct `declaration` of `module`. `given`
    /// is its generic arguments, when they are written or expected.
    ///
    /// TYPE-5: "An ordinary constructor supplies complete required
    /// data." TYPE-3: "abstract values are not constructible."
    pub(super) fn construct(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        module: usize,
        declaration: usize,
        given: Option<Vec<Argument>>,
        settled: bool,
    ) -> (ExprKind, Type) {
        let program = self.env.program;
        let declared = &program.modules[module].declarations[declaration];
        let Some(Detail::Struct(read)) = program.modules[module].details.get(declaration) else {
            return self.unread_call(list);
        };
        let before = self.results.diagnostics.len();
        if program
            .body_tree
            .owner(declared.typing_owner())
            .declaration
            .abstract_struct
        {
            self.results.diagnostics.emit(
                error(
                    Category::Type,
                    codes::STRUCT_ABSTRACT,
                    if list.view().keyed() {
                        list.list_at()
                    } else {
                        Location::new(self.env.file, name.span)
                    },
                    format!(
                        "`{}` is an abstract struct and is not constructed",
                        declared.name
                    ),
                    "TYPE-3",
                )
                .with_related(declared.at, "declared here"),
            );
        }
        // Arguments of the wrong number or kind have been reported
        // where they are written (GEN-2, GEN-14): the struct made is
        // then not known, and nothing more is reported of it (ERR-9).
        let reported = given.as_ref().is_some_and(|given| !applies(read, given));
        let given = given.filter(|_| !reported);
        // With none given, a generic struct's arguments are found from
        // the fields it is given.
        let inferring = given.is_none() && !read.generics.is_empty();
        let structure = |arguments| Type::Named {
            name: declared.name.clone(),
            module,
            declaration,
            arguments,
            kind: NamedKind::Struct,
        };
        // FN-19: a constructor receives the named entries through its
        // ordinary field binding once the enclosing pack is known.
        if super::pack_entries::spread_operands(list).next().is_some() {
            let result =
                (!inferring && !reported).then(|| structure(given.clone().unwrap_or_default()));
            if let Some(call) = self.defer_pack_call(list, result.as_ref(), None) {
                return call;
            }
        }
        // The struct's own parameters. A field's type that still names
        // one once the arguments are in place has been given none: with
        // no arguments given, or where a pack's place is not filled in.
        // It is then not known. A parameter of the function being read
        // is a type like any other.
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        // Each field's type, with the generic arguments in place when
        // they are given: a pack takes the ones its neighbours leave
        // (GEN-10), as a read of the field has it.
        let types: Vec<Type> = match &given {
            Some(given) => self
                .env
                .program
                .specialized_members(read, given)
                .unwrap_or_else(|| vec![Type::Unknown; read.members.len()]),
            None => read
                .members
                .iter()
                .map(|member| self.env.program.specialize_type(&member.ty, &[]))
                .collect(),
        };
        let slots: Vec<Slot> = read
            .members
            .iter()
            .zip(types)
            .map(|(member, ty)| {
                Slot {
                    name: &member.name,
                    configuration: false,
                    constant: false,
                    // TYPE-4: "A field is optional when its type is
                    // nullable ... or an `atomic<...>` of a nullable
                    // type", the generic arguments in place: the
                    // `value: T` of a `Box<i64?>` is.
                    required: !member.has_default && is_optional(&ty) != Some(true),
                    ty: placed(ty, &own),
                    pack: None,
                    pack_bounds: (0, None),
                    written_out: None,
                    type_pack: None,
                    listed: false,
                }
            })
            .collect();
        // With the arguments given, each field's type is known and the
        // values are read against it.
        let mut pending = hir::PendingFields::default();
        let (arguments, arguments_of_type) = match given {
            Some(given) => (self.bind(name, list, &slots, Takes::Fields), given),
            None if !inferring => (self.bind(name, list, &slots, Takes::Fields), Vec::new()),
            // GEN-2: "infers them from constructor fields".
            None => {
                let places = Places {
                    slots: &slots,
                    patterns: read.members.iter().map(|member| &member.ty).collect(),
                    generics: &read.generics,
                    settled,
                    aside: &[],
                    values: &[],
                    written_pack: None,
                    result_fallback: None,
                    callable: None,
                    defer_endpoint_child: false,
                    // GEN-2: "a generic value parameter that nothing
                    // says anything of takes its default".
                    defaults: read
                        .generics
                        .iter()
                        .map(|generic| self.default_constant(declared, generic))
                        .collect(),
                };
                let found = vec![None; read.generics.len()];
                let Inferred {
                    mut arguments,
                    mut found,
                    defaulted,
                    type_packs,
                    contextual,
                    reopened,
                    ..
                } = self.infer_arguments(name, list, &places, found, Takes::Fields);
                // GEN-1c, GEN-7: the graph instance decides these.
                for (generic, found) in read.generics.iter().zip(&mut found) {
                    if reopened.contains(&generic.at) {
                        *found = None;
                    }
                }
                if !reopened.is_empty() || read.generics.iter().any(is_pack) {
                    pending.contextual = contextual;
                    self.set_reported_aside(before, &mut arguments, &mut pending.contextual);
                    pending.width = self.modes.graph()
                        && !type_packs
                            .iter()
                            .any(|pack| pack.bounds_judged || pack.types.iter().all(whole));
                }
                // GEN-13: a default the construction takes is of its
                // parameter's type as the construction resolves it: the
                // `2` of `struct Hold<T, const fallback: T = 2>` is no
                // `str`.
                self.generic_values(
                    name,
                    declared,
                    &read.generics,
                    (&[], &defaulted),
                    &mut found,
                );
                if self.results.diagnostics.len() == before {
                    let inputs: Vec<_> = arguments
                        .iter()
                        .filter_map(|argument| {
                            let slot = argument.parameter?;
                            let pattern = &read.members[slot].ty;
                            Some((slot, pattern, argument.value.ty.clone(), argument.value.at))
                        })
                        .collect();
                    let at = Location::new(self.env.file, name.span);
                    self.check_inferred_values(at, &read.generics, None, &inputs, &found);
                }
                // GEN-31 (proposed), GEN-2: a pack a field binds gives
                // the struct its types, in the pack's place among its
                // arguments: `Columns(cells: ([1], ["a"]))` is
                // `Columns<i64, str>`, and `Columns(cells: ())` takes none.
                let found: Vec<Argument> = found
                    .into_iter()
                    .enumerate()
                    .flat_map(|(index, found)| {
                        match type_packs.iter().find(|pack| pack.parameter == index) {
                            Some(pack)
                                if matches!(
                                    read.generics[index].kind,
                                    GenericKind::Pack { .. }
                                ) =>
                            {
                                pack.types.iter().cloned().map(Argument::Type).collect()
                            }
                            _ => vec![found.unwrap_or(Argument::Type(Type::Unknown))],
                        }
                    })
                    .collect();
                (arguments, found)
            }
        };
        let ty = if reported {
            Type::Unknown
        } else {
            structure(arguments_of_type)
        };
        // GEN-3: the struct's `requires` holds with its arguments. Not
        // where something else was reported of the construction
        // (ERR-9).
        if let Type::Named {
            arguments: applied, ..
        } = &ty
            && self.results.diagnostics.len() == before
        {
            let at = if list.view().keyed() {
                list.list_at()
            } else {
                Location::new(self.env.file, Span::new(name.span.start, list.span().end))
            };
            if inferring
                && crate::key_types::check_struct_application(
                    self.env.program,
                    &ty,
                    at,
                    self.results.diagnostics,
                )
            {
                self.results
                    .record_inferred_key(self.env.tree().annotation_key(list.owner, list.used));
            }
            let checked_from = self.results.diagnostics.len();
            self.requires_met(at, (module, declaration), applied);
            self.defer_provisional_use(
                (list, at),
                ((module, declaration), applied),
                &arguments,
                checked_from,
            );
        }
        // TST-3: a trace "is stored in no field", bare or inside a
        // value given to one.
        let stored: Vec<Location> = arguments
            .iter()
            .filter(|argument| holds_trace(&argument.value.ty))
            .map(|argument| argument.value.at)
            .collect();
        for at in stored {
            self.trace_escape(at, Takes::Fields);
        }
        let kind = ExprKind::Construct {
            module,
            declaration,
            arguments,
            infer_types: inferring,
            pending,
        };
        // TYPE-9: outside a graph what is made is an ordinary value, so a
        // `Box<atomic<Order>>(...)` is a `Box<Order>`.
        let ty = if self.modes.graph() {
            ty
        } else {
            ordinary_place(self.env.program, &ty).into_owned()
        };
        (kind, ty)
    }

    /// GEN-2: finish inference for a constructor whose supplied fields
    /// included an unsettled value. As with source inference, the first
    /// eligible field in declared order decides each argument (GEN-2e).
    pub(super) fn infer_settled_fields(
        &self,
        ty: Type,
        fields: (&[hir::Argument], &[hir::ContextualArgument]),
    ) -> Option<Type> {
        let named = ty.clone();
        // A later field must wait if this one can still decide the slot.
        self.infer_fields_with(ty, fields, |field| {
            if whole(&field.ty) {
                return Some(field.ty.clone());
            }
            // GEN-2b, item 4: a field of a pack whose graph values have all
            // settled says no more, and a later whole one decides it.
            (self.holds_a_pack(&named) && !waiting_for_input(self, field))
                .then(|| self.contextual_input_type(field))
        })
    }

    /// GEN-10: true for a struct that declares a type pack.
    fn holds_a_pack(&self, ty: &Type) -> bool {
        matches!(ty, Type::Named { module, declaration, kind: NamedKind::Struct, .. }
            if matches!(&self.env.program.modules[*module].details[*declaration],
                Detail::Struct(structure) if structure.generics.iter().any(is_pack)))
    }

    /// ERR-9: a field of a pack still to settle that one of the reports since
    /// `from` is about is not judged again by the graph instance.
    fn set_reported_aside(
        &self,
        from: usize,
        fields: &mut [hir::Argument],
        contextual: &mut Vec<hir::ContextualArgument>,
    ) {
        if !self.modes.graph() {
            return;
        }
        for report in &self.results.diagnostics.as_slice()[from..] {
            let at = report.primary;
            let holds = |field: &hir::Argument| {
                let own = field.value.at;
                own.file == at.file
                    && own.span.start <= at.span.start
                    && at.span.end <= own.span.end
            };
            if report.severity == Severity::Error
                && let Some(position) = fields.iter().position(holds)
            {
                fields[position].value.kind = ExprKind::Unread;
                fields[position].value.ty = Type::Unknown;
                contextual.retain(|source| source.position != position);
            }
        }
    }

    /// GEN-2b, GEN-10c: the bounds of the pack of `structure` judge the width a
    /// graph settled in `arguments`.
    pub(super) fn check_settled_pack(
        &mut self,
        at: Location,
        structure: &StructType,
        arguments: &[Argument],
    ) {
        if let Some(slot) = only_pack(&structure.generics)
            && let pack = &structure.generics[slot]
            && let GenericKind::Pack { minimum, maximum } = pack.kind
        {
            let width = structure.taken(slot, arguments.len()).len() as u64;
            self.check_pack_count_at(at, &pack.name, (minimum, maximum), width);
        }
    }

    /// GEN-1c: what an earlier field decided once the field `value`, of type
    /// `later`, is read. `None` while its type can still widen it (GEN-7).
    fn widened_by(&self, decided: &Type, later: Option<Type>, value: &Expr) -> Option<Type> {
        match later {
            Some(later) if self.widens(decided, &later) => Some(later),
            None if self.may_widen(decided) && waiting_for_input(self, value) => None,
            _ => Some(decided.clone()),
        }
    }

    /// GEN-2b, TYPE-5: contextual replay can recover parts of a field
    /// from its children. None means the field still needs a graph pass.
    pub(super) fn infer_fields_with(
        &self,
        mut ty: Type,
        (fields, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
        input: impl Fn(&Expr) -> Option<Type>,
    ) -> Option<Type> {
        let Type::Named {
            module,
            declaration,
            arguments,
            kind: NamedKind::Struct,
            ..
        } = &mut ty
        else {
            return None;
        };
        let Detail::Struct(structure) = &self.env.program.modules[*module].details[*declaration]
        else {
            return None;
        };
        let generics = &structure.generics;
        // GEN-10d: the types of a pack stand in its place among the
        // struct's arguments, as many as its neighbours leave. The
        // arguments alone do not split between two packs.
        let pack = only_pack(generics);
        let fits = match pack {
            Some(_) => arguments.len() + 1 >= generics.len(),
            None => !generics.iter().any(is_pack) && arguments.len() == generics.len(),
        };
        if !fits {
            return None;
        }
        let count = arguments.len();
        let mut found: Vec<_> = generics
            .iter()
            .enumerate()
            .map(|(index, generic)| {
                let given = &arguments[structure.taken(index, count)];
                if is_pack(generic) {
                    let types: Vec<_> = given
                        .iter()
                        .filter_map(|argument| match argument {
                            Argument::Type(ty) if whole(ty) => Some(ty.clone()),
                            _ => None,
                        })
                        .collect();
                    return (types.len() == given.len())
                        .then_some(Argument::Type(Type::Tuple(types)));
                }
                match &given[0] {
                    Argument::Type(ty) if generic.kind == GenericKind::Type && !whole(ty) => None,
                    argument => Some(argument.clone()),
                }
            })
            .collect();
        // GEN-2e, GEN-1c: the first field declared decides, and a later one
        // of an abstract parent widens what a field decided, not what the
        // construction already had.
        let inferred_here: Vec<_> = found.iter().map(Option::is_none).collect();
        let mut order: Vec<_> = fields.iter().enumerate().collect();
        order.sort_by_key(|(_, field)| field.parameter.unwrap_or(usize::MAX));
        let mut tuples = Vec::new();
        for (position, field) in order {
            let Some(pattern) = field
                .parameter
                .and_then(|slot| structure.members.get(slot))
                .map(|field| &field.ty)
            else {
                continue;
            };
            // A written `null` never decides a parameter (EXPR-9).
            if matches!(field.value.kind, ExprKind::Literal(Value::Null)) {
                continue;
            }
            let unfound: Vec<_> = generics
                .iter()
                .zip(&found)
                .filter(|(_, found)| found.is_none())
                .map(|(generic, _)| generic.at)
                .collect();
            if let Some(index) = bare_parameter(pattern, generics)
                && inferred_here[index]
                && let Some(Argument::Type(decided @ Type::Named { .. })) = &found[index]
            {
                let later = input(&field.value);
                let widened = self.widened_by(decided, later, &field.value)?;
                found[index] = Some(Argument::Type(widened));
                continue;
            }
            if !mentions(pattern, &unfound) {
                continue;
            }
            let source = contextual.iter().find(|source| source.position == position);
            let field_pattern = (!self.composes(&field.value) && is_atomic_field(pattern))
                .then(|| field_value_type(pattern));
            let pattern = field_pattern.as_ref().unwrap_or(pattern);
            let mut inputs = Vec::new();
            match source.and_then(|source| source.offers.as_ref()) {
                Some(ty) if whole(ty) => inputs.push((pattern.clone(), ty.clone())),
                // Its parts can still say what the whole does not.
                Some(_) => {
                    let mut parts = Vec::new();
                    let program = self.env.program;
                    contextual_inputs(program, generics, pattern, &field.value, &mut parts);
                    inputs.extend(
                        parts
                            .into_iter()
                            .map(|(pattern, part)| (pattern, self.contextual_input_type(part))),
                    );
                }
                None => inputs.push((pattern.clone(), input(&field.value)?)),
            }
            // GEN-2b, item 4: a partial field decides no pack, even where
            // another field gave its open part a type.
            let partial = source.map_or(&[][..], |source| &source.partial);
            for (pattern, ty) in inputs {
                if ty == Type::Unknown {
                    continue;
                }
                let ty = without_packs(&pattern, ty, generics, partial);
                let actual = self
                    .inference_input(&pattern, &ty, generics, &found, None)
                    .clone();
                infer_complete(&pattern, &actual, generics, &mut found);
                if pack.is_some() && has_tuple_equation(&pattern, generics) {
                    tuples.push((pattern, actual));
                }
            }
        }
        let tuples: Vec<_> = tuples.iter().map(|(ty, actual)| (ty, actual)).collect();
        revisit_tuple_inputs(&tuples, generics, &mut found, infer_complete);
        *arguments = found
            .into_iter()
            .enumerate()
            .flat_map(|(index, inferred)| match inferred {
                Some(Argument::Type(Type::Tuple(types))) if Some(index) == pack => {
                    types.into_iter().map(Argument::Type).collect()
                }
                Some(inferred) => vec![inferred],
                None => arguments[structure.taken(index, count)].to_vec(),
            })
            .collect();
        Some(ty)
    }

    /// Gives each argument of `list` to one of `slots`: the parameters
    /// of a function, or the fields of a struct, as `takes` says.
    ///
    /// EXPR-2: "Positional arguments precede named ones; reject
    /// duplicates, unknown names, missing required arguments, and wrong
    /// types. Named arguments use the selected public callable's
    /// parameter names." TYPE-5: a constructor's "arguments are named,
    /// each for a field the struct has, a parent's included, in any
    /// order; it takes no positional argument."
    ///
    /// The arguments come back in written order. Captured arguments
    /// keep both their pack's slot and their key within it (FN-8).
    /// Their values are not read here.
    pub(super) fn assign(
        &mut self,
        callee: &TokenSite,
        list: &SourceUse,
        slots: &[Slot],
        takes: Takes,
        aside: &[&str],
    ) -> Vec<Assigned> {
        self.assign_dependent(callee, list, slots, takes, aside, None)
            .0
    }

    /// A dependent named pack takes the remaining positional arguments
    /// as well as names. Their callback slots are settled separately (FN-8).
    /// `dependent` is that pack's slot and its function's.
    /// Also return whether a computed spread still has entries to supply
    /// so inference checks the same partial assignment (FN-19).
    pub(super) fn assign_dependent(
        &mut self,
        callee: &TokenSite,
        list: &SourceUse,
        slots: &[Slot],
        takes: Takes,
        aside: &[&str],
        dependent: Option<(usize, Option<usize>)>,
    ) -> (Vec<Assigned>, bool) {
        let (dependent, function) = dependent.unzip();
        let function = function.flatten();
        let what = takes.noun();
        let callee_at = if list.view().keyed() {
            list.list_at()
        } else {
            Location::new(self.env.file, callee.span)
        };
        let pack = |kind| {
            let mut matches = slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.pack == Some(kind));
            let first = matches.next().map(|(index, _)| index);
            // #336: once the pinned catalogue has pack.duplicate, a
            // second pack of the same kind will be rejected at its declaration.
            (first.is_some(), first.filter(|_| matches.next().is_none()))
        };
        let (has_positional_pack, positional_pack) = pack(Pack::Positional);
        let (has_named_pack, named_pack) = pack(Pack::Named);
        let mut pack_locations = vec![Vec::new(); slots.len()];
        let mut pack_names = HashSet::new();
        // Which slots have been given a value.
        let mut filled = vec![false; slots.len()];
        let mut named_seen = false;
        // Whether the parentheses have given the function (FN-18).
        let mut function_given = false;
        // Whether a constructor was given an argument with no name. Which
        // field it was meant for is not known, so no field is then
        // reported as missing (ERR-9).
        let mut unnamed_field = false;
        let mut arguments = Vec::new();
        let entries = self.call_entries(list);
        // EXPR-2 and EXPR-10: braces can name an ordinary slot, but the
        // parentheses' positional arguments still start at the first
        // ordinary parameter. Keep the value reads in written order.
        let reserved_through = if entries.first().is_some_and(|(brace, ..)| *brace) {
            let positional = entries.iter().filter(|(_, name, _)| name.is_none()).count();
            slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.takes_position())
                .take(positional)
                .last()
                .map(|(index, _)| index)
        } else {
            None
        };
        // FN-19: written arguments bind first. Forwarded names then
        // bind ahead of forwarded positions, which take the slots left.
        let computed = self.deferred_computed_spread(list);
        let spreads = if computed {
            Vec::new()
        } else {
            self.forwarded_arguments(list)
        };
        let written = entries
            .into_iter()
            .map(|(brace, name, value)| (brace, name, value, None));
        let expanded = spreads.into_iter().map(|entry| {
            (
                false,
                None,
                entry.source,
                Some((entry.key, entry.value, entry.input)),
            )
        });
        for (brace, name, value, forwarded) in written.chain(expanded) {
            let at = value.at();
            let name_text = name
                .as_ref()
                .map(|token| token.text.as_ref())
                .or(match &forwarded {
                    Some((hir::PackKey::Name(name), ..)) => Some(name.as_str()),
                    _ => None,
                });
            let slot = match name_text {
                // TYPE-5: "it takes no positional argument."
                None if takes == Takes::Fields => {
                    unnamed_field = true;
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::ARGUMENT_UNEXPECTED,
                        at,
                        format!(
                            "a struct's fields are given by name: `{}(field: value)`",
                            callee.text.as_ref()
                        ),
                        "TYPE-5",
                    ));
                    None
                }
                None => {
                    if named_seen && forwarded.is_none() {
                        self.results.diagnostics.emit(error(
                            Category::Type,
                            codes::ARGUMENT_ORDER,
                            at,
                            "an argument with no name follows a named one: positional \
                             arguments come first"
                                .to_string(),
                            "EXPR-2",
                        ));
                    }
                    // The first positional slot not yet filled, then
                    // the pack captures what follows (FN-8), and all that
                    // follows the function it is for (FN-18).
                    let next = slots.iter().enumerate().find_map(|(index, slot)| {
                        (!function_given && !filled[index] && slot.takes_position())
                            .then_some(index)
                    });
                    if next.is_none() && !has_positional_pack && dependent.is_none() {
                        let fixed = slots.iter().filter(|slot| slot.takes_position()).count();
                        self.results.diagnostics.emit(error(
                            Category::Type,
                            codes::ARGUMENT_UNEXPECTED,
                            at,
                            format!(
                                "`{}` has {fixed} {what}{}, and this is one more",
                                callee.text.as_ref(),
                                if fixed == 1 { "" } else { "s" }
                            ),
                            "EXPR-2",
                        ));
                    }
                    next.or(positional_pack).or(dependent)
                }
                Some(text) => {
                    named_seen |= !brace && forwarded.is_none();
                    let name_at = name
                        .as_ref()
                        .map_or(at, |name| Location::new(self.env.file, name.span));
                    // EXPR-10, SVC-3: a service has the option `path`
                    // whatever its key is named, so one name can be an
                    // option, which braces give, and a parameter, which
                    // the parentheses do.
                    let named = |configuration: bool| {
                        slots.iter().position(|slot| {
                            slot.pack.is_none()
                                && slot.name == text
                                && slot.configuration == configuration
                        })
                    };
                    let found = named(brace)
                        .or_else(|| named(!brace))
                        .filter(|_| brace || !function_given);
                    let configuration = found.is_some_and(|index| slots[index].configuration);
                    // EXPR-10: configuration names bind first, then
                    // generic value parameters, then ordinary ones.
                    // FN-18: the parentheses of a declaration with
                    // a dependent pack supply that callback's arguments.
                    if !(configuration && brace)
                        && (brace || dependent.is_none())
                        && aside.contains(&text)
                    {
                        if forwarded.is_some() {
                            self.report_forwarded_generic_value(callee, text, name_at);
                        }
                        continue;
                    }
                    let found = found.filter(|_| {
                        (!configuration || brace) && !(brace && takes == Takes::Fields)
                    });
                    match found {
                        Some(index)
                            if filled[index]
                                || brace
                                    && slots[index].takes_position()
                                    && reserved_through.is_some_and(|last| index <= last) =>
                        {
                            self.results.diagnostics.emit(error(
                                Category::Name,
                                codes::ARGUMENT_DUPLICATE,
                                name_at,
                                format!("`{text}` is given twice"),
                                "EXPR-2",
                            ));
                            None
                        }
                        Some(index) => Some(index),
                        // A named pack takes the names the others
                        // leave (FN-8).
                        None if has_named_pack
                            && (!configuration || !brace && dependent.is_some())
                            && (!brace || dependent.is_none()) =>
                        {
                            if named_pack.is_some() && !pack_names.insert(text.to_string()) {
                                self.results.diagnostics.emit(error(
                                    Category::Name,
                                    codes::ARGUMENT_DUPLICATE,
                                    name_at,
                                    format!("`{text}` is given twice"),
                                    "EXPR-2",
                                ));
                                None
                            } else {
                                named_pack
                            }
                        }
                        None => {
                            self.results.diagnostics.emit(error(
                                Category::Name,
                                codes::ARGUMENT_UNKNOWN,
                                name_at,
                                format!("`{}` has no {what} `{text}`", callee.text.as_ref()),
                                if configuration { "FN-18" } else { "EXPR-2" },
                            ));
                            None
                        }
                    }
                }
            };
            function_given |= !brace && slot.is_some() && slot == function;
            let pack = slot.and_then(|index| {
                filled[index] = true;
                slots[index].pack.map(|kind| {
                    let site = name.as_ref().map_or(at, |name| {
                        Location::new(self.env.file, Span::new(name.span.start, value.span().end))
                    });
                    capture_key(&mut pack_locations[index], kind, name_text, site)
                })
            });
            let forwarded = forwarded.map(|(key, entry, input)| {
                let borrowed =
                    slot.is_some_and(|index| matches!(slots[index].ty, Type::Endpoint(_)));
                let entry = if borrowed {
                    self.borrow_forwarded_entry(entry, input.as_ref())
                } else {
                    if let Some(input) = &input {
                        self.read_forwarded_entry(input, &key, &entry, &value);
                    }
                    entry
                };
                (key, entry)
            });
            arguments.push(Assigned {
                slot,
                pack,
                name,
                value,
                forwarded,
            });
        }
        for (index, slot) in slots.iter().enumerate() {
            if slot.required
                && (!computed || slot.configuration)
                && slot.pack.is_none()
                && !filled[index]
                && !unnamed_field
            {
                let missing = if slot.name.is_empty() {
                    format!(
                        "`{}` needs an argument at position {}",
                        callee.text.as_ref(),
                        index + 1
                    )
                } else {
                    format!(
                        "`{}` is given no `{}`, a {what} with no default",
                        callee.text.as_ref(),
                        slot.name
                    )
                };
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::ARGUMENT_MISSING,
                    callee_at,
                    missing,
                    if slot.configuration {
                        "FN-18"
                    } else {
                        "EXPR-2"
                    },
                ));
            }
        }
        for index in [positional_pack, named_pack].into_iter().flatten() {
            if let Some(caller) = slots[index].written_out
                && !computed
            {
                self.check_written_out_count(
                    list,
                    slots[index].name,
                    caller,
                    &pack_locations[index],
                );
            }
            self.check_value_pack_count(
                list,
                slots[index].name,
                slots[index].pack_bounds,
                &pack_locations[index],
                computed,
            );
        }
        (arguments, computed)
    }

    /// GEN-8 and FN-19: an ordinary pack entry is a runtime value,
    /// including when its original argument was a literal.
    pub(super) fn report_forwarded_generic_value(
        &mut self,
        callee: &TokenSite,
        name: &str,
        at: Location,
    ) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::GENERIC_ARGUMENT_CONSTANT,
            at,
            format!(
                "a forwarded pack entry is a runtime value, but the generic value parameter `{name}` of `{}` needs a compile-time constant",
                callee.text.as_ref()
            ),
            "GEN-8",
        ));
    }

    /// FN-19, GEN-7: a deferred computed spread can still supply missing
    /// entries. Written values already count against the maximum.
    pub(super) fn check_value_pack_count(
        &mut self,
        list: &SourceUse,
        name: &str,
        (minimum, maximum): (u64, Option<u64>),
        given: &[Location],
        computed: bool,
    ) {
        self.check_pack_count(
            list,
            name,
            (if computed { 0 } else { minimum }, maximum),
            given,
        );
    }

    /// GEN-10 and the owner's decision on #336: blame the first excess
    /// argument, or the closing parenthesis if the pack has too few.
    pub(super) fn check_pack_count(
        &mut self,
        list: &SourceUse,
        name: &str,
        (minimum, maximum): (u64, Option<u64>),
        given: &[Location],
    ) {
        self.check_pack_width(
            list,
            name,
            (minimum, maximum),
            given.len() as u64,
            |index| given[index],
        );
    }

    /// [`Typer::check_pack_count`] for a pack of `count` entries that are
    /// not listed one by one; `excess` gives where the entry at an index is.
    pub(super) fn check_pack_width(
        &mut self,
        list: &SourceUse,
        name: &str,
        (minimum, maximum): (u64, Option<u64>),
        count: u64,
        excess: impl FnOnce(usize) -> Location,
    ) {
        let at = if let Some(maximum) = maximum
            && count > maximum
        {
            excess(maximum as usize)
        } else if count < minimum {
            self.closing_at(list)
        } else {
            return;
        };
        self.check_pack_count_at(at, name, (minimum, maximum), count);
    }

    /// The closing parenthesis of a call's argument list `list`.
    fn closing_at(&self, list: &SourceUse) -> Location {
        list.list_site()
            .and_then(|site| {
                list.store
                    .origin(site)
                    .tokens
                    .iter()
                    .find_map(|(role, token)| {
                        (*role == crate::body::TokenRole::Close).then_some(token)
                    })
            })
            .map_or_else(
                || list.list_at(),
                |token| Location::new(self.env.file, token.span),
            )
    }

    /// GEN-29a (proposed), condition 3: arguments written out for a
    /// callee's pack whose written types expand a pack of the caller's
    /// are as many as it holds for every pack the caller may be given,
    /// from `least` to `greatest`. One beyond the least rejects at that
    /// argument, and fewer than the greatest at the closing parenthesis.
    pub(super) fn check_written_out_count(
        &mut self,
        list: &SourceUse,
        name: &str,
        (least, greatest): (u64, Option<u64>),
        given: &[Location],
    ) {
        let count = given.len() as u64;
        let at = if count > least {
            given[least as usize]
        } else if greatest.is_none_or(|greatest| count < greatest) {
            self.closing_at(list)
        } else {
            return;
        };
        let greatest = greatest.map_or_else(|| "any number".to_string(), |most| most.to_string());
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::PACK_CARDINALITY,
            at,
            format!(
                "the pack `{name}` may hold from {least} to {greatest} types, and {count} written out are not as many for every one of those"
            ),
            "GEN-29",
        ));
    }

    /// Check a pack whose argument count became known in an instance (GEN-10).
    pub(super) fn check_pack_count_at(
        &mut self,
        at: Location,
        name: &str,
        (minimum, maximum): (u64, Option<u64>),
        count: u64,
    ) {
        let (bound, direction) = if let Some(maximum) = maximum
            && count > maximum
        {
            (maximum, "at most")
        } else if count < minimum {
            (minimum, "at least")
        } else {
            return;
        };
        let direction = if maximum == Some(minimum) {
            "exactly"
        } else {
            direction
        };
        let arguments = if bound == 1 { "argument" } else { "arguments" };
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::PACK_CARDINALITY,
            at,
            format!("the pack `{name}` takes {direction} {bound} {arguments} and is given {count}"),
            "GEN-10",
        ));
    }

    /// Gives each argument of `list` to one of `slots` and reads its
    /// value, which is of the slot's type.
    pub(super) fn bind(
        &mut self,
        callee: &TokenSite,
        list: &SourceUse,
        slots: &[Slot],
        takes: Takes,
    ) -> Vec<hir::Argument> {
        self.bind_checked(callee, list, slots, takes, &mut Default::default())
    }

    /// Keep the written argument beside its fitted value for Core checks.
    pub(super) fn bind_checked(
        &mut self,
        callee: &TokenSite,
        list: &SourceUse,
        slots: &[Slot],
        takes: Takes,
        checked: &mut CheckedArguments,
    ) -> Vec<hir::Argument> {
        self.assign(callee, list, slots, takes, &[])
            .into_iter()
            .map(
                |Assigned {
                     slot,
                     pack,
                     value,
                     forwarded,
                     ..
                 }| {
                    // No generic parameter here: a slot that is a trace is
                    // one an eval gives (TST-5).
                    let expected = slot.map(|index| {
                        let slot = &slots[index];
                        (slot, matches!(slot.ty, Type::Trace { .. }))
                    });
                    checked.push(Some(&value));
                    if let Some((_, read)) = forwarded {
                        let value = match expected {
                            Some((slot, traced)) => self.fit_forwarded(read, slot, traced, takes),
                            None => read,
                        };
                        hir::Argument {
                            parameter: slot,
                            pack: pack.map(|(_, key)| key),
                            value,
                        }
                    } else {
                        let mut argument = self.argument(slot, &value, expected, takes);
                        argument.pack = pack.map(|(_, key)| key);
                        argument
                    }
                },
            )
            .collect()
    }

    /// The argument written at `node`, given to `slot`. One given to
    /// nothing is read for what it reports itself. With
    /// the slot is whether it is a trace an eval gives (TST-5).
    ///
    /// A value that holds a trace, given to a place that takes none,
    /// is not held to the place's type: where it may go is for the
    /// call or the construction to report once it is built (TST-3).
    pub(super) fn argument(
        &mut self,
        parameter: Option<usize>,
        node: &SourceUse,
        slot: Option<(&Slot, bool)>,
        takes: Takes,
    ) -> hir::Argument {
        let value = match slot {
            Some((
                Slot {
                    ty: Type::Function(template),
                    ..
                },
                _,
            )) => self.function_argument(node, template),
            // FN-17: a parameter whose type was rejected may take a function.
            Some((
                Slot {
                    ty: Type::Unknown, ..
                },
                _,
            )) if self.deferred_function(node) => self.unknown_operand(node),
            None => self.unknown_operand(node),
            Some((slot, traced)) => {
                let value = if takes == Takes::Fields && is_atomic_field(&slot.ty) {
                    let ordinary = field_value_type(&slot.ty);
                    // TYPE-4, TYPE-5, TYPE-9, FN-3: an `atomic<V>` field
                    // takes an ordinary value of `V` (and `null` for
                    // `atomic<W?>`), as its default does. In a graph, a
                    // block or `if` may instead yield an atomic connection
                    // matching `slot.ty`; try that reading first when
                    // rereading is permitted.
                    if self.modes.graph()
                        && !self.env.testing()
                        && self.modes.hook().is_none()
                        // EXPR-1: ignore grouping only when choosing the trial.
                        && (node.ungrouped().block() || node.conditional())
                        && self.may_reread()
                    {
                        let mark = self.mark();
                        let reported = self.results.diagnostics.len();
                        let candidate = self.read_source(node, Some(&slot.ty));
                        if self.results.diagnostics.len() == reported && self.composes(&candidate) {
                            candidate
                        } else {
                            self.take_back(mark, false);
                            self.read_source(node, Some(&ordinary))
                        }
                    } else {
                        self.read_source(node, Some(&ordinary))
                    }
                } else {
                    self.read_source(node, Some(&slot.ty))
                };
                self.fit_argument(value, slot, traced, takes)
            }
        };
        hir::Argument {
            parameter,
            pack: None,
            value,
        }
    }

    /// Fits a forwarded pack entry (FN-19). A function, given on to a
    /// parameter that takes one, fits as the function it names does: by
    /// that parameter's function type (FN-8, FN-17).
    pub(super) fn fit_forwarded(
        &mut self,
        value: Expr,
        slot: &Slot<'_>,
        traced: bool,
        takes: Takes,
    ) -> Expr {
        let (Type::Function(template), Type::Function(actual)) = (&slot.ty, &value.ty) else {
            return self.fit_argument(value, slot, traced, takes);
        };
        if super::fit::matches_template(template, actual) {
            return value;
        }
        self.template_mismatch(value.at, template, actual);
        Expr {
            kind: ExprKind::Unread,
            ty: Type::Unknown,
            ..value
        }
    }

    /// Fits an already-read argument, including a forwarded pack entry.
    pub(super) fn fit_argument(
        &mut self,
        value: Expr,
        slot: &Slot<'_>,
        traced: bool,
        takes: Takes,
    ) -> Expr {
        let value = if slot.listed {
            publications(value)
        } else {
            value
        };
        self.fit_prepared_argument(value, slot, traced, takes)
    }

    /// Fits an argument whose publication read has already been chosen.
    pub(super) fn fit_prepared_argument(
        &mut self,
        value: Expr,
        slot: &Slot<'_>,
        traced: bool,
        takes: Takes,
    ) -> Expr {
        // FN-12: a window's connection given to a value function's
        // `list<V>` in composition (`lifted_window`), and an atomic
        // given to a lifted value helper that takes its payload whole
        // (`lifted_atomic`), stay as they are: the helper reads them.
        let lifted = self.lifted_window(&slot.ty, slot.listed, &value, takes)
            || self.lifted_atomic(&slot.ty, slot.listed, &value, takes);
        // TYPE-10: an ordinary list argument keeps its actual size;
        // an unsized parameter of a value function, or one declared
        // `const`, takes its entries in order.
        let fixed_list_value = takes == Takes::Parameters
            && (slot.listed || slot.constant)
            && !self.composes(&value)
            && fixed_list_for_parameter(&slot.ty, &value.ty);
        if lifted || fixed_list_value || (!traced && holds_trace(&value.ty)) {
            value
        } else {
            let place = format!("the {} `{}`", takes.noun(), slot.name);
            if takes == Takes::Parameters {
                self.fit_input(value, &slot.ty, &place)
            } else if !self.composes(&value) && is_atomic_field(&slot.ty) {
                // TYPE-4, TYPE-5, TYPE-9, FN-3: an ordinary value given to
                // an `atomic<V>` field fits its payload `V` (and `V?` for
                // `atomic<V>?`), as its default does. A connection stays
                // held to the declared `atomic<...>` boundary (EXPR-5).
                let expected = field_value_type(&slot.ty);
                self.fit(value, &expected, &place)
            } else {
                self.fit(value, &slot.ty, &place)
            }
        }
    }

    /// Reports a trace given to a field, or to a parameter of a
    /// function that is no `const fn` (TST-3).
    pub(super) fn trace_escape(&mut self, at: Location, takes: Takes) {
        let how = match takes {
            Takes::Fields => "it is stored in no field",
            Takes::Parameters => "it is a temporal argument only of an eval",
        };
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::TRACE_ESCAPE,
                at,
                format!("this is a trace, a value of the test: {how}"),
                "TST-3",
            )
            .with_note("a trace is bound with `let`, compared, and given to a `const fn`"),
        );
    }
}

/// Retain a capture's destination key and its place in that pack.
fn capture_key(
    locations: &mut Vec<Location>,
    kind: Pack,
    name: Option<&str>,
    at: Location,
) -> (usize, hir::PackKey) {
    let position = locations.len();
    locations.push(at);
    let key = match (kind, name) {
        (Pack::Named, Some(name)) => hir::PackKey::Name(name.to_string()),
        _ => hir::PackKey::Position(position),
    };
    (position, key)
}

/// The position of the type pack of `generics`, where there is just one.
fn only_pack(generics: &[GenericParameter]) -> Option<usize> {
    let mut packs = (0..generics.len()).filter(|slot| is_pack(&generics[*slot]));
    packs.next().filter(|_| packs.next().is_none())
}

/// True when `given` are arguments the generic parameters of `read` can
/// be given: as many, where there is no type pack, and each a type or a
/// value as its parameter is (GEN-2, GEN-14).
fn applies(read: &StructType, given: &[Argument]) -> bool {
    let generics = &read.generics;
    let packed = generics
        .iter()
        .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
    (packed || generics.len() == given.len())
        && generics
            .iter()
            .enumerate()
            .flat_map(|(slot, generic)| {
                let taken = &given[read.taken(slot, given.len())];
                taken.iter().map(move |given| (&generic.kind, given))
            })
            .all(|pair| match pair {
                (GenericKind::Value(_), Argument::Type(ty)) => matches!(ty, Type::Unknown),
                (GenericKind::Value(_), _) | (_, Argument::Type(_) | Argument::NoResult) => true,
                (_, Argument::Constant(_)) => false,
            })
}

/// TIME-8, TIME-12 and FMT-3 need the arguments in binding order, after fitting.
/// Only these Core calls and a service's (SVC-3, SVC-7) keep their sites
/// through the call checks.
#[derive(Default)]
pub(super) enum CheckedArguments {
    /// No source check on this call.
    #[default]
    Skip,
    /// Each bound argument and its original written occurrence.
    Bound(Vec<Option<Site>>),
    /// GEN-12: only typed arguments remain after graph inference.
    Settled,
}

/// An argument of an endpoint operation or an `endpoint<T>` parameter as
/// every check reads it: EXPR-1, "Parentheses select grouping", so
/// `valid((quote.bid))` names what `valid(quote.bid)` does, and grouping
/// never changes what an argument is, its admission or its guard.
pub(super) fn endpoint_argument(node: &SourceUse) -> SourceUse {
    ungrouped(node.clone())
}

impl CheckedArguments {
    /// Only native renderers, schedule and a service have a source-based
    /// call check.
    pub(super) fn new(program: &Program, module: usize, declaration: usize) -> Self {
        let declared = &program.modules[module].declarations[declaration];
        let checked = declared.kind.interface().is_some()
            || Some(module) == program.core()
                && matches!(
                    declared.name.as_str(),
                    "schedule" | "format" | "_format" | "_format_value"
                );
        if checked {
            Self::Bound(Vec::new())
        } else {
            Self::Skip
        }
    }

    /// Keep the position of an unwritten witness too (GEN-6).
    pub(super) fn push(&mut self, node: Option<&SourceUse>) {
        if let Self::Bound(sites) = self {
            sites.push(node.map(SourceUse::site));
        }
    }
}

impl<'a> Typer<'a> {
    /// For core's activity query, defer a child's shape until its pack
    /// entry is fitted, then apply the direct-input rule (TIME-9, GEN-7).
    pub(super) fn read_endpoint_given(&mut self, node: &SourceUse, defer_child: bool) -> Expr {
        let at = node.at();
        let named = endpoint_argument(node);
        // TIME-9: "a child of one, `parts[1]`, `quote.bid` or
        // `parts[i]`", in a hook.
        let reported = self.results.diagnostics.len();
        if self.modes.hook().is_some()
            && let Some(found) = self.read_child_endpoint(named.view(), defer_child, true)
        {
            if let Some(child) = found {
                self.child_in_start(at, &child);
                let ty = Type::Endpoint(Box::new(child.ty.clone()));
                return Expr {
                    kind: ExprKind::ChildEndpointOf(Box::new(child)),
                    ty,
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
            }
            if self.results.diagnostics.len() != reported {
                return Expr {
                    kind: ExprKind::Unread,
                    ty: Type::Unknown,
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
            }
        }
        let local = named
            .is_name()
            .then(|| self.source_local(&named))
            .flatten()
            .filter(|&local| {
                self.modes.hook().is_some()
                    && (self.is_temporal_input(local) || Some(local) == self.flow.out())
            });
        let Some(local) = local else {
            self.results.diagnostics.emit(
                error(
                    Category::Phase,
                    codes::ENDPOINT_ARGUMENT,
                    at,
                    "an `endpoint<T>` parameter takes a temporal input of the node by its \
                     name, or `out`"
                        .to_string(),
                    "TIME-9",
                )
                .with_note(if self.modes.hook().is_some() {
                    "a state, a `const` parameter and an expression have no endpoint"
                } else {
                    "an endpoint is given in a node's hook: a graph and a value function have \
                     no input of their own to give"
                }),
            );
            return Expr {
                kind: ExprKind::Unread,
                ty: Type::Unknown,
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            };
        };
        Expr {
            kind: ExprKind::EndpointOf(local),
            ty: Type::Endpoint(Box::new(self.flow.locals()[local].ty.clone())),
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        }
    }
}
