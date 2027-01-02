//! The construction of a struct: its fields and generic arguments against the
//! declaration (TYPE-5, TYPE-3, GEN-2).

use super::settling::has_tails;
use super::*;
use crate::declared::is_optional;
use crate::types::{NamedKind, StructWidths};
use crate::values::arguments::applies;
use crate::values::fit::abstract_construction;
use crate::values::held::{holds_trace, ordinary_place};
use hgl_source::FileId;

/// GEN-2, GEN-2e: a construction of `name` leaves its parameters `unresolved`.
pub(in crate::values) fn unresolved_construction(
    at: Location,
    name: &str,
    unresolved: &str,
) -> hgl_diagnostics::Diagnostic {
    error(
        Category::Type,
        codes::GENERIC_UNRESOLVED,
        at,
        format!(
            "this construction of `{name}` leaves {unresolved} unresolved: no field and no \
             expected type says what it is"
        ),
        "GEN-2",
    )
    .with_note(format!(
        "a constructor may write its generic arguments: `{name}<...>(...)`"
    ))
}

/// The names of the `generics` of a struct that a construction leaves
/// unresolved, for a report: nothing is `found` for them. `packs` are those its
/// fields give, or `None` while a graph instance has still to say.
fn unresolved_parameters(
    generics: &[GenericParameter],
    found: &[Option<Argument>],
    packs: Option<&[hir::TypePackArgument]>,
) -> Vec<String> {
    generics
        .iter()
        .zip(found)
        .enumerate()
        .filter(|(index, (generic, found))| {
            let given =
                |packs: &[hir::TypePackArgument]| packs.iter().any(|pack| pack.parameter == *index);
            found.is_none() && !(is_pack(generic) && packs.is_none_or(given))
        })
        .map(|(_, (generic, _))| format!("`{}`", generic.name))
        .collect()
}

/// Where a construction by `name` with the fields of `list` is written.
fn construction_at(file: FileId, name: &TokenSite, list: &SourceUse) -> Location {
    if list.view().keyed() {
        list.list_at()
    } else {
        Location::new(file, Span::new(name.span.start, list.span().end))
    }
}

impl<'a> Typer<'a> {
    /// Reports what a construction by `name`, with the fields of `list`, of
    /// the struct `callee` leaves unresolved, or the reason for it. True where
    /// there is a report. `packs` are those its fields give, `pending` where a
    /// graph instance has still to say what they are.
    fn unresolved_construction_rejects(
        &mut self,
        (name, list): (&TokenSite, &SourceUse),
        callee: (usize, usize),
        generics: &[GenericParameter],
        found: &[Option<Argument>],
        (packs, pending): (&[hir::TypePackArgument], bool),
    ) -> bool {
        let at = construction_at(self.env.file, name, list);
        let unresolved = unresolved_parameters(generics, found, (!pending).then_some(packs));
        // EXPR-7, ERR-9: an index that the fields put outside a tuple comes
        // first, as at a call. With every parameter known, the check of the
        // whole application reports it.
        if !unresolved.is_empty()
            && let Some(report) = self.outside_written_tuple(at, callee, generics, (found, packs))
        {
            if let Some(report) = report {
                self.results.diagnostics.emit(report);
            }
            return true;
        }
        // GEN-10b, ERR-9: an `any` known to be false is why, as at a call, and
        // not the parameter it leaves unresolved.
        if found.iter().any(Option::is_none) && self.pack_requires_rejects(at, callee, found, packs)
        {
            return true;
        }
        self.report_unresolved_construction(name, &unresolved)
    }

    /// Reports the parameters, `unresolved`, that the constructor `name` of a
    /// struct leaves so (GEN-2, GEN-2e). False where there is none.
    fn report_unresolved_construction(&mut self, name: &TokenSite, unresolved: &[String]) -> bool {
        if unresolved.is_empty() {
            return false;
        }
        self.results.diagnostics.emit(unresolved_construction(
            Location::new(self.env.file, name.span),
            name.text.as_ref(),
            &unresolved.join(", "),
        ));
        true
    }

    /// The construction of the struct `declaration` of `module`. `given`
    /// is its generic arguments, when they are written or expected.
    ///
    /// TYPE-5: "An ordinary constructor supplies complete required
    /// data." TYPE-3: "abstract values are not constructible."
    pub(in crate::values) fn construct(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        module: usize,
        declaration: usize,
        given: Option<(Vec<Argument>, Option<StructWidths>)>,
        settled: bool,
    ) -> (ExprKind, Type) {
        let program = self.env.program;
        let declared = &program.modules[module].declarations[declaration];
        let Some(Detail::Struct(read)) = program.modules[module].details.get(declaration) else {
            return self.unread_call(list);
        };
        // GEN-10d: an expected type can hold a split that its arguments do not.
        let (given, given_widths) = given.unzip();
        let given_widths = given_widths.flatten();
        let before = self.results.diagnostics.len();
        if program
            .body_tree
            .owner(declared.typing_owner())
            .declaration
            .abstract_struct
        {
            let at = if list.view().keyed() {
                list.list_at()
            } else {
                Location::new(self.env.file, name.span)
            };
            self.results
                .diagnostics
                .emit(abstract_construction(declared, at));
        }
        // Arguments of the wrong number or kind have been reported
        // where they are written (GEN-2, GEN-14): the struct made is
        // then not known, and nothing more is reported of it (ERR-9).
        let mut reported =
            given_widths.is_none() && given.as_ref().is_some_and(|given| !applies(read, given));
        let given = given.filter(|_| !reported);
        // With none given, a generic struct's arguments are found from
        // the fields it is given.
        let inferring = given.is_none() && !read.generics.is_empty();
        let structure = |mut arguments: Vec<Argument>,
                         widths: Option<crate::types::StructWidths>| {
            program.normalize_key_arguments(module, declaration, &mut arguments, widths.as_deref());
            Type::Named {
                widths,
                name: declared.name.clone(),
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
            }
        };
        // FN-19: a constructor receives the named entries through its
        // ordinary field binding once the enclosing pack is known.
        if crate::values::pack_entries::spread_operands(list)
            .next()
            .is_some()
        {
            let result = (!inferring && !reported)
                .then(|| structure(given.clone().unwrap_or_default(), given_widths.clone()));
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
                .specialized_members(read, given, given_widths.as_deref())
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
                    omits_null: false,
                    any_size: false,
                }
            })
            .collect();
        // With the arguments given, each field's type is known and the
        // values are read against it.
        let mut pending = hir::PendingFields::default();
        let mut defaulted = Vec::new();
        let mut widths = given_widths;
        let (arguments, arguments_of_type) = match given {
            Some(given) => (self.bind_fields(name, list, &slots), given),
            None if !inferring => (self.bind_fields(name, list, &slots), Vec::new()),
            // GEN-2: "infers them from constructor fields".
            None => {
                let places = Places {
                    slots: &slots,
                    patterns: read.members.iter().map(|member| &member.ty).collect(),
                    generics: &read.generics,
                    declaration: declared,
                    fixed_keys: Vec::new(),
                    settled,
                    awaited: None,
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
                let count = read.generics.len();
                let found = (vec![None; count], Sources::new(count));
                let Inferred {
                    mut arguments,
                    mut found,
                    mut omitted,
                    type_packs,
                    contextual,
                    reopened,
                    unknown,
                    ..
                } = self.infer_arguments(name, list, &places, found, Takes::Fields);
                // GEN-2d, GEN-10b: with every pack known, as for a call. A
                // field that settles later still has the first word.
                if !unknown {
                    omitted.withdraw(&mut found);
                    omitted = self.settle_omitted(
                        declared,
                        &read.generics,
                        &type_packs,
                        (&places.defaults, &HashSet::new()),
                        &mut found,
                    );
                }
                // GEN-1c, GEN-7: the graph instance decides these.
                for (generic, found) in read.generics.iter().zip(&mut found) {
                    if reopened.contains(&generic.at) {
                        *found = None;
                    }
                }
                // EXPR-9: an empty nested collection can need the
                // settled field type even when no pack is involved.
                if !contextual.is_empty()
                    || !reopened.is_empty()
                    || read.generics.iter().any(is_pack)
                {
                    pending.contextual = contextual;
                    self.set_reported_aside(before, &mut arguments, &mut pending.contextual);
                    // GEN-2e, CTRL-10: a field that widens late gives the tails
                    // of the others their place, also where no field is kept.
                    pending.tails = !reopened.is_empty()
                        && arguments.iter().any(|field| has_tails(&field.value));
                    pending.width = read.generics.iter().any(is_pack)
                        && self.modes.graph()
                        && !type_packs
                            .iter()
                            .any(|pack| pack.bounds_judged || pack.types.iter().all(whole));
                }
                // GEN-13: a default the construction takes is of its
                // parameter's type as the construction resolves it: the
                // `2` of `struct Hold<T, const fallback: T = 2>` is no
                // `str`.
                let taken = omitted.defaults();
                if !taken.is_empty() {
                    self.generic_defaults(
                        Location::new(self.env.file, name.span),
                        declared,
                        &read.generics,
                        &taken,
                        &mut found,
                    );
                }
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
                // GEN-2: every parameter is resolved, or the construction
                // rejects. Not where something else was reported, a field
                // is not known, or the place may yet say (ERR-9).
                if settled
                    && !reported
                    && !unknown
                    && reopened.is_empty()
                    && self.results.diagnostics.len() == before
                {
                    reported = self.unresolved_construction_rejects(
                        (name, list),
                        (module, declaration),
                        &read.generics,
                        &found,
                        (&type_packs, !pending.contextual.is_empty()),
                    );
                }
                // GEN-31 (proposed), GEN-2: a pack a field binds gives
                // the struct its types, in the pack's place among its
                // arguments: `Columns(cells: ([1], ["a"]))` is
                // `Columns<i64, str>`, and `Columns(cells: ())` takes none.
                let packs: Vec<_> = (type_packs.iter())
                    .map(|pack| (pack.parameter, pack.types.as_slice()))
                    .collect();
                widths = program.inferred_widths(read, &packs);
                let mut position = 0;
                let found: Vec<Argument> = found
                    .into_iter()
                    .enumerate()
                    .flat_map(|(index, found)| {
                        let given = match type_packs.iter().find(|pack| pack.parameter == index) {
                            Some(pack)
                                if matches!(
                                    read.generics[index].kind,
                                    GenericKind::Pack { .. }
                                ) =>
                            {
                                pack.types.iter().cloned().map(Argument::Type).collect()
                            }
                            _ => vec![found.unwrap_or_else(|| uninferred(&read.generics[index]))],
                        };
                        if taken.contains(&index) {
                            defaulted.push(position);
                        }
                        position += given.len();
                        given
                    })
                    .collect();
                (arguments, found)
            }
        };
        // A literal in braces does not write the struct's name (EXPR-9).
        let call = crate::near_names::call_site(list.owner, list.used);
        let reports = &mut self.results.diagnostics;
        reports.name_callee(before, call, (module, declaration));
        let ty = if reported {
            Type::Unknown
        } else {
            structure(arguments_of_type, widths)
        };
        // GEN-3: the struct's `requires` holds with its arguments. Not
        // where something else was reported of the construction
        // (ERR-9).
        if let Type::Named {
            arguments: applied,
            widths,
            ..
        } = &ty
            && self.results.diagnostics.len() == before
        {
            let at = construction_at(self.env.file, name, list);
            if inferring
                && crate::key_types::check_struct_application(
                    self.env.program,
                    &ty,
                    at,
                    None,
                    self.results.diagnostics,
                )
            {
                self.results
                    .record_inferred_key(self.env.tree().annotation_key(list.owner, list.used));
            }
            let checked_from = self.results.diagnostics.len();
            self.with_defaulted((module, declaration), &defaulted, |typer| {
                typer.struct_requires_met(
                    at,
                    (module, declaration),
                    applied,
                    widths.as_deref(),
                    inferring,
                );
            });
            let deferred =
                self.defer_provisional_use((list, at), (&ty, inferring), &arguments, checked_from);
            // GEN-3, ERR-9: a rejected application supplies no type to
            // another call. A provisional read still waits for its instance.
            if !deferred
                && self.results.diagnostics.as_slice()[checked_from..]
                    .iter()
                    .any(|report| report.severity == hgl_diagnostics::Severity::Error)
            {
                return (unread_call_kind(arguments), Type::Unknown);
            }
        }
        // TST-3: a trace "is stored in no field", bare or inside a
        // value given to one.
        let stored: Vec<Location> = arguments
            .iter()
            .filter(|argument| holds_trace(&argument.value))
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
            defaulted,
            pending,
        };
        // TYPE-9, TST-5: outside composition, including an eval cell, a
        // `Box<atomic<Order>>(...)` is a `Box<Order>`.
        let ty = if self.in_composition() {
            ty
        } else {
            ordinary_place(self.env.program, &ty).into_owned()
        };
        // ERR-9: a parameter that the fields left open is not reported beside
        // another error, and is then no more to be inferred than a call's.
        let reported = self.results.diagnostics.as_slice()[before..]
            .iter()
            .any(|report| report.severity == hgl_diagnostics::Severity::Error);
        (kind, if reported { rejected(ty) } else { ty })
    }

    /// TYPE-5, ERR-9: the fields of a construction whose field types are all
    /// known. A graph instance does not judge one again that is reported here.
    fn bind_fields(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        slots: &[Slot],
    ) -> Vec<hir::Argument> {
        let from = self.results.diagnostics.len();
        let mut fields = self.bind(name, list, slots, Takes::Fields);
        self.set_reported_aside(from, &mut fields, &mut Vec::new());
        fields
    }
}
