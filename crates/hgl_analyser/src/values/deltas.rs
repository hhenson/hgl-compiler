//! The delta of a collection, of a nullable or of a struct as a type of
//! its own: its properties, and a delta constructed from them, held to the
//! bounds of its type and to naming no entry twice (TYPE-16). Part of the
//! typing pass ([`super`]).

use super::Written;
use crate::body::terms::Aggregate;
use hgl_diagnostics::{Category, Location};

use super::Typer;
use super::fit::{nullable, open, placed};
use crate::hir::{self, Expr, ExprKind};
use crate::program::Program;

use crate::types::{ConstantValue, Detail, GenericKind, NamedKind, Scalar, Type};
use crate::{codes, error};

impl Program {
    /// The properties of the delta of `of`, each with its type, in
    /// the order TYPE-16 has them. `None` for a type whose delta is no
    /// type of its own, or is not known yet.
    ///
    /// "`set<K>`: ... the properties `added` and `removed`, each a
    /// `set<K>`"; "`dict<K, V>`: ... the properties `updated`, a
    /// `dict<K, delta<V>>` of each key added or changed with its delta,
    /// and `removed`, a `set<K>`"; "`V?`: ... an optional, with the
    /// property `value`, a `delta<V>?`: null for a published null"; "A
    /// struct: ... a property for each field `name: F`, of the same
    /// name and of type `delta<F>?`: null where the field did not
    /// change".
    pub(super) fn delta_properties(&self, of: &Type) -> Option<Vec<(String, Type)>> {
        // A wholly unknown payload does not yet say what shape its
        // delta has. A written generic parameter still has a symbolic delta.
        let property_delta = |ty: &Type| {
            if *ty == Type::Unknown {
                Type::Unknown
            } else {
                Type::delta(ty.clone())
            }
        };
        match of {
            Type::Set(_) => Some(vec![
                ("added".to_string(), of.clone()),
                ("removed".to_string(), of.clone()),
            ]),
            // "`list<V>`, `list<V, N>`: ... the properties `updated`, a
            // `dict<i64, delta<V>>` of each changed position with its
            // delta, `removed`, a `set<i64>` of the positions that lost
            // their value, and `size_modified`, an `i64?`".
            Type::List { element, .. } => {
                let position = || Box::new(Type::Scalar(Scalar::I64));
                Some(vec![
                    (
                        "updated".to_string(),
                        Type::Dict {
                            key: position(),
                            value: Box::new(property_delta(element)),
                        },
                    ),
                    ("removed".to_string(), Type::Set(position())),
                    (
                        "size_modified".to_string(),
                        nullable(Type::Scalar(Scalar::I64)),
                    ),
                ])
            }
            Type::Dict { key, value } => Some(vec![
                (
                    "updated".to_string(),
                    Type::Dict {
                        key: key.clone(),
                        value: Box::new(property_delta(value)),
                    },
                ),
                ("removed".to_string(), Type::Set(key.clone())),
            ]),
            Type::Nullable(payload) => Some(vec![(
                "value".to_string(),
                nullable(property_delta(payload)),
            )]),
            // TYPE-16: "`atomic<W?>`, W an ordinary value type: a type of
            // its own, an optional, with the property `value`, a `W?`: the
            // whole value published, null for a published null".
            Type::Atomic(inner) if matches!(&**inner, Type::Nullable(_)) => {
                Some(vec![("value".to_string(), (**inner).clone())])
            }
            Type::Named {
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => {
                let Some(Detail::Struct(read)) = self.modules[*module].details.get(*declaration)
                else {
                    return None;
                };
                // Each field's type, with the struct's generic
                // arguments in place, as a field read has it.
                let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
                let types = self
                    .specialized_members(read, arguments)
                    .unwrap_or_else(|| vec![Type::Unknown; read.members.len()]);
                Some(
                    read.members
                        .iter()
                        .zip(types)
                        .map(|(member, ty)| {
                            let ty = placed(ty, &own);
                            // A field whose type is not known has a
                            // delta that is not known either.
                            let delta = if ty == Type::Unknown {
                                ty
                            } else {
                                nullable(Type::delta(ty))
                            };
                            (member.name.clone(), delta)
                        })
                        .collect(),
                )
            }
            _ => None,
        }
    }
}

impl<'a> Typer<'a> {
    /// A property of a delta that is a type of its own (TYPE-16):
    /// `change.added`, of a set's delta; `change.updated`, of a
    /// dictionary's; `change.value`, of a nullable's; `change.bid`, of
    /// a struct's.
    pub(super) fn delta_property(
        &mut self,
        base: Expr,
        name: &str,
        at: Location,
        of: &Type,
    ) -> (ExprKind, Type) {
        let Some(properties) = self.env.program.delta_properties(of) else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let member = properties.iter().position(|(property, _)| property == name);
        let Some(member) = member else {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::MEMBER_UNKNOWN,
                    at,
                    format!("`{}` has no property `{}`", base.ty, name),
                    "TYPE-16",
                )
                .with_note(format!("it has {}", listed(&properties))),
            );
            return (ExprKind::Unread, Type::Unknown);
        };
        let ty = properties[member].1.clone();
        let kind = ExprKind::Field {
            base: Box::new(base),
            member,
        };
        (kind, ty)
    }

    /// `delta<set<i64>>(added: [1, 2], removed: [3])`: a delta made
    /// from its properties.
    ///
    /// TYPE-16: "One that is a type of its own is constructed by its
    /// properties, by name ... A property left out is empty, or null
    /// for a struct's field, a nullable's `value`, and a list's
    /// `size_modified`. A tuple's delta is an ordinary tuple, and is
    /// written as one is."
    ///
    /// A delta that is another type the language has, a scalar's, a
    /// tuple's or a window's, has no constructor: the owner on
    /// hhenson/hgl_spec#163, "`delta<T>(...)` for such a T rejects with
    /// `delta.argument_name`, the empty form included". Each property
    /// it names is reported, or the constructor where it names none. The
    /// constructor of a delta not known yet, a generic parameter's, is
    /// not read. `None` where the call constructs no delta: the caller
    /// reads its arguments for what they report themselves.
    pub(super) fn delta_constructor(&mut self, node: Written<'_>) -> Option<(ExprKind, Type)> {
        // TYPE-16, ERR-9: recovery inserts a missing positional input
        // when the entire argument list is absent. Only a written `()`
        // asks the constructor to check an empty set of properties.
        if node.inputs().iter().any(|input| {
            input.role == crate::body::terms::Role::Positional
                && !node.body().origin(input.at).is_written()
        }) {
            return Some((ExprKind::Unread, Type::Unknown));
        }
        let written = self.written_type_at(node.owner, node.used);
        let properties = match written.as_deref() {
            Some(Type::Delta(of)) => self.env.program.delta_properties(of),
            _ => None,
        };
        if let Some(ty) = written.as_deref()
            && !matches!(ty, Type::Delta(_))
            && !open(ty)
        {
            let ty = ty.clone();
            self.no_delta_constructor(node, &ty);
            return None;
        }
        let (Some(ty), Some(properties)) = (written, properties) else {
            return None;
        };
        let ty = ty.into_owned();
        // TYPE-16/18: a delta of a Type-holding operand has been rejected
        // at the operand (`delta.unsupported_shape`). Its property types
        // cannot be used, so no argument is fitted against them: a type
        // mismatch there would cascade from that rejection (ERR-9).
        let forbidden = matches!(&ty, Type::Delta(of)
            if self.env.program.holds_type_value(of) == Ok(true));
        let mut given = vec![false; properties.len()];
        let mut arguments = Vec::new();
        // Each property given, with its value as written and its type,
        // for the constants among its entries.
        let mut written = Vec::new();
        for (name, value) in self.supplied(node) {
            let position = name.as_ref().and_then(|name| {
                properties
                    .iter()
                    .position(|(property, _)| property == name.text.as_ref())
            });
            let Some(position) = position else {
                // A name that is no property of the delta. An argument
                // with no name has none to report.
                if let Some(name) = &name {
                    self.results.diagnostics.emit(
                        error(
                            Category::Name,
                            codes::DELTA_ARGUMENT_NAME,
                            Location::new(self.env.file, name.span),
                            format!("`{ty}` has no property `{}`", name.text.as_ref()),
                            "TYPE-16",
                        )
                        .with_note(format!("it has {}", listed(&properties))),
                    );
                }
                arguments.push(hir::Argument {
                    parameter: None,
                    pack: None,
                    value: self.expression_use(value, Some(&Type::Unknown)),
                });
                continue;
            };
            if std::mem::replace(&mut given[position], true)
                && let Some(name) = &name
            {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::DELTA_DUPLICATE_ARGUMENT,
                    Location::new(self.env.file, name.span),
                    format!("`{}` is given twice", name.text.as_ref()),
                    "TYPE-16",
                ));
            }
            let (property, expected) = &properties[position];
            let read = self.expression_use(value, Some(expected));
            let place = format!("the property `{property}`");
            let before = self.results.diagnostics.len();
            let fitted = self.fit(read, expected, &place);
            if forbidden {
                // The operand is already rejected; what the property's
                // type reports of the argument is not kept.
                self.results.drop_diagnostics(before);
            }
            arguments.push(hir::Argument {
                parameter: Some(position),
                pack: None,
                value: fitted,
            });
            written.push((position, value, expected.clone()));
        }
        self.delta_overlap(&ty, &written);
        self.delta_bounds(node, &ty, &written);
        Some((ExprKind::Delta { arguments }, ty))
    }

    /// Reports the constructor at `node`, of
    /// a delta that is `ty`, another type the language has: at each
    /// property it names, or at the constructor where it names none
    /// (TYPE-16, `delta.argument_name`).
    fn no_delta_constructor(&mut self, node: Written<'_>, ty: &Type) {
        let names: Vec<_> = self.supplied(node).filter_map(|(name, _)| name).collect();
        let places = if names.is_empty() {
            vec![(Location::new(self.env.file, node.span()), None)]
        } else {
            names
                .iter()
                .map(|name| {
                    (
                        Location::new(self.env.file, name.span),
                        Some(name.text.as_ref().to_string()),
                    )
                })
                .collect()
        };
        for (at, property) in places {
            let message = match property {
                Some(property) => format!(
                    "this delta is `{ty}`, another type the language has, which has no \
                     constructor and no property `{property}`"
                ),
                None => format!(
                    "this delta is `{ty}`, another type the language has, which has no \
                     constructor"
                ),
            };
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::DELTA_ARGUMENT_NAME,
                    at,
                    message,
                    "TYPE-16",
                )
                .with_note(format!("a `{ty}` is written as its type writes it")),
            );
        }
    }

    /// The entries of the properties `written` gives at `position` that
    /// are written out in brackets or braces: each member, or each key,
    /// with what it is as a constant of the property's element or key
    /// type (`crate::constant`). One that is no constant is known only
    /// as the program runs, and is left out.
    fn delta_entries(
        &self,
        written: &[(usize, Written<'_>, Type)],
        position: usize,
    ) -> Vec<(Location, ConstantValue)> {
        let mut entries = Vec::new();
        for (_, value, ty) in written.iter().filter(|(at, _, _)| *at == position) {
            let element = match ty {
                Type::Set(element) | Type::List { element, .. } => element.as_ref(),
                Type::Dict { key, .. } => key.as_ref(),
                _ => continue,
            };
            let value = value.ungrouped();
            if !matches!(
                value.aggregate(),
                Some(Aggregate::Sequence | Aggregate::Braces)
            ) {
                continue;
            }
            for entry in value.entries() {
                // `key: value`: the key is the first child.
                let entry = if entry.pair() {
                    let Some(key) = entry.entries().next() else {
                        continue;
                    };
                    key
                } else {
                    entry
                };
                if let Ok(constant) = self.read_value(entry, Some(element)) {
                    entries.push((entry.at(), constant));
                }
            }
        }
        entries
    }

    /// TYPE-16: "A `list<V, N>` keeps its bounds: a constant entry past
    /// them rejects (`delta.index_bounds`)". The catalogue's row is "A
    /// position below zero, in `updated` or `removed`, or one outside a
    /// fixed list, or an `updated` index at or past the size a
    /// `size_modified` of the same delta gives": a constant position of
    /// any list's delta, `updated` or `removed`, that is negative rejects
    /// too. TYPE-16f.7: "An `updated` entry at or past the size that a
    /// `size_modified` written in the same delta gives contradicts it:
    /// where the compiler sees both ... it rejects (`delta.index_bounds`
    /// ...)". A negative `size_modified` is a count the size reduces
    /// by, whose new size the compiler does not see, so it rejects
    /// nothing. A position known only as the program runs is checked
    /// then.
    ///
    /// TYPE-16f.1, GEN-7: a bound that names a generic value parameter
    /// is held in each instance, which reads this body again with the
    /// parameter's argument in place.
    fn delta_bounds(
        &mut self,
        node: Written<'_>,
        ty: &Type,
        written: &[(usize, Written<'_>, Type)],
    ) {
        let Type::Delta(of) = ty else {
            return;
        };
        let Type::List { size, .. } = &**of else {
            return;
        };
        // The declaration's generic value parameters: a constant that
        // names one is decided in the instance.
        let own: Vec<Location> = self
            .env
            .signature
            .generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
            .map(|generic| generic.at)
            .collect();
        let mut symbolic = None;
        let mut note_symbolic = |value: &ConstantValue, at: Location| {
            if symbolic.is_none() && value.names_one_of(&own) {
                symbolic = Some(at);
            }
        };
        if let Some(size) = size.as_ref() {
            note_symbolic(&size.value, node.at());
        }
        let fixed = match size.as_ref().map(|size| &size.value) {
            Some(ConstantValue::Int(size)) => Some(*size),
            _ => None,
        };
        let mut constants = Vec::new();
        // TYPE-16f.1, TYPE-16f.7: the size a compile-time constant
        // written for `size_modified` gives, when it is no reduction.
        let given = written
            .iter()
            .find(|(position, _, _)| *position == 2)
            .and_then(|(_, value, expected)| {
                let constant = self.read_value(*value, Some(expected)).ok()?;
                note_symbolic(&constant, value.at());
                constants.push((value.at(), constant.clone()));
                constants.push((value.ungrouped().at(), constant.clone()));
                match constant {
                    ConstantValue::Int(size) if size >= 0 => Some(size),
                    _ => None,
                }
            });
        // A list's `updated` is keyed by position, and its `removed`
        // holds positions.
        let mut outside = Vec::new();
        for position in [0, 1] {
            for (at, value) in self.delta_entries(written, position) {
                note_symbolic(&value, at);
                constants.push((at, value.clone()));
                let ConstantValue::Int(value) = value else {
                    continue;
                };
                let bound = if value < 0 {
                    // TYPE-16f.4: below zero is outside any list.
                    Outside::BelowZero
                } else if let Some(size) = fixed.filter(|size| value >= *size) {
                    Outside::Fixed(size)
                } else if position == 0
                    && let Some(size) = given.filter(|size| value >= *size)
                {
                    // TYPE-16f.7: only an `updated` position contradicts
                    // `size_modified`; a `removed` one names a position
                    // that no longer holds a value.
                    Outside::Given(size)
                } else {
                    continue;
                };
                outside.push((at, value, bound));
            }
        }
        for (at, value) in constants {
            if let ConstantValue::Int(value) = value {
                let known = self.delta_constants.entry(at).or_insert(Some(value));
                *known = known.filter(|known| *known == value);
            }
        }
        let rejected = !outside.is_empty();
        for (at, value, bound) in outside {
            let bounds = match bound {
                Outside::BelowZero => fixed_bounds(fixed),
                Outside::Fixed(size) => fixed_bounds(Some(size)),
                Outside::Given(size) => format!("the delta gives size {size}"),
            };
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::DELTA_INDEX_BOUNDS,
                at,
                format!("`{of}` has no position {value}: {bounds}"),
                "TYPE-16",
            ));
        }
        // GEN-7: what a generic value parameter decides is no rejection
        // here. The declaration leaves the check to its instances, and
        // each reads this body again with the parameter's argument in
        // place. One that already rejects lexically needs no reading.
        if !rejected && let Some(at) = symbolic {
            self.env.program.defer_to_instances(
                self.env.declaration.typing_owner(),
                (node.owner, node.used),
                crate::obligations::Entry::ValueCheck,
                at,
            );
        }
    }

    /// TYPE-16: "A delta that names one member, key or position both as
    /// added or updated and as removed is malformed. A constant one is
    /// rejected (`delta.overlap`)." A set's `added`, a dictionary's and
    /// a list's `updated`, are the first property, and `removed` the
    /// second. What is compared is each entry written as a literal; one
    /// that is not is known only as the graph runs, which "makes no
    /// check". The later of the two entries is reported.
    fn delta_overlap(&mut self, ty: &Type, written: &[(usize, Written<'_>, Type)]) {
        let Type::Delta(of) = ty else {
            return;
        };
        if !matches!(**of, Type::Set(_) | Type::Dict { .. } | Type::List { .. }) {
            return;
        }
        // The constant a member, a key or a position is, compared as the
        // language's `==` compares it (`ConstantValue::equals`), as the
        // collection does when the graph runs: `-1`, an enum's member
        // however it is written, a module's constant, `60s` and `1m`
        // alike.
        let removed = self.delta_entries(written, 1);
        let changed = self.delta_entries(written, 0);
        for (changed, value) in changed {
            let clash = removed
                .iter()
                .find(|(_, other)| other.equals(&value) == Some(true))
                .map(|(gone, _)| *gone);
            if let Some(gone) = clash {
                let later = if gone.span.start > changed.span.start {
                    gone
                } else {
                    changed
                };
                self.results.diagnostics.emit(
                    error(
                        Category::Type,
                        codes::DELTA_OVERLAP,
                        later,
                        format!("`{of}`'s delta names this both as changed and as removed"),
                        "TYPE-16",
                    )
                    .with_note("a delta that names one entry both ways is malformed"),
                );
            }
        }
    }
}

/// Why a constant position of a list's delta is outside the list
/// (TYPE-16f).
enum Outside {
    /// Below zero, which counts from no end (TYPE-16f.4).
    BelowZero,
    /// At or past a fixed list's size (TYPE-16f.2).
    Fixed(i64),
    /// At or past the size a nonnegative `size_modified` of the same
    /// delta gives (TYPE-16f.7).
    Given(i64),
}

/// The bounds of a fixed list of `size`, for a rejection's message.
fn fixed_bounds(size: Option<i64>) -> String {
    match size {
        Some(0) => "it has none".to_string(),
        Some(size) => format!("its positions are 0 to {}", size - 1),
        None => "a position is 0 or more".to_string(),
    }
}

/// The names of a delta's properties, for a message: `` `added` and
/// `removed` ``.
fn listed(properties: &[(String, Type)]) -> String {
    let names: Vec<String> = properties
        .iter()
        .map(|(name, _)| format!("`{name}`"))
        .collect();
    match names.as_slice() {
        [] => "no property".to_string(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}
