//! Types: what a written type means.
//!
//! The parser keeps a type as it is spelled: `list<f64, 3>` is a
//! `ListType` node holding tokens. The stages after the analyser ask
//! other questions of it: is this the same type as that one, what does
//! the list hold, how long is it. [`Type`] is the form that answers them:
//!
//! ```text
//! list<pc::Quote, 3>   --read-->   List { element: Named { Quote of pricing.curves }, size: 3 }
//! ```
//!
//! Two types are the same type when their [`Type`] values are equal. A
//! struct, enum or native type is known by where it is declared, not by
//! how it is spelled where it is used (UNIT-4): `Quote` through an import
//! and `pc::Quote` through an alias are one `Named` value.
//!
//! These are plain records. The pass in `read` fills them in; nothing
//! here checks a rule.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt;

use hgl_diagnostics::Location;

/// The scalar types (TYPE-1, TYPE-2): each is written with a reserved
/// word and has an identity of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scalar {
    /// `bool`
    Bool,
    /// `i64`: a signed 64-bit integer.
    I64,
    /// `f64`: a binary64 float.
    F64,
    /// `str`: Unicode text.
    Str,
    /// `bytes`: a sequence of octets.
    Bytes,
    /// `any`: a boxed value that keeps its exact type (TYPE-8).
    Any,
    /// `date`: a Gregorian date.
    Date,
    /// `time`: a time of day, to the microsecond.
    Time,
    /// `datetime`: a UTC instant.
    Datetime,
    /// `duration`: elapsed time.
    Duration,
    /// `tenor`: a rule for moving a date (TYPE-17).
    Tenor,
    /// `civil_datetime`: a local date and time.
    CivilDatetime,
    /// `timezone`: a named zone.
    Timezone,
    /// `zoned_datetime`: an instant resolved in a zone.
    ZonedDatetime,
    /// `zoned_time`: a time of day in a zone, on no date.
    ZonedTime,
}

impl Scalar {
    /// Every scalar, in the order the language lists them.
    pub(crate) const ALL: [Scalar; 15] = [
        Scalar::Bool,
        Scalar::I64,
        Scalar::F64,
        Scalar::Str,
        Scalar::Bytes,
        Scalar::Any,
        Scalar::Date,
        Scalar::Time,
        Scalar::Datetime,
        Scalar::Duration,
        Scalar::Tenor,
        Scalar::CivilDatetime,
        Scalar::Timezone,
        Scalar::ZonedDatetime,
        Scalar::ZonedTime,
    ];

    /// The scalar a reserved word names, by its spelling (TYPE-1), or
    /// `None` for any other word.
    pub fn from_word(word: &str) -> Option<Scalar> {
        Scalar::ALL
            .into_iter()
            .find(|scalar| scalar.as_str() == word)
    }

    /// The word the scalar is written with.
    pub fn as_str(self) -> &'static str {
        match self {
            Scalar::Bool => "bool",
            Scalar::I64 => "i64",
            Scalar::F64 => "f64",
            Scalar::Str => "str",
            Scalar::Bytes => "bytes",
            Scalar::Any => "any",
            Scalar::Date => "date",
            Scalar::Time => "time",
            Scalar::Datetime => "datetime",
            Scalar::Duration => "duration",
            Scalar::Tenor => "tenor",
            Scalar::CivilDatetime => "civil_datetime",
            Scalar::Timezone => "timezone",
            Scalar::ZonedDatetime => "zoned_datetime",
            Scalar::ZonedTime => "zoned_time",
        }
    }
}

/// A read-only member that a scalar type has: a date or clock property
/// (TYPE-2, core's IDX-8), or the one of a `bytes` (TYPE-24).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalarProperty {
    /// `is_contiguous`: whether the octets are in one block.
    IsContiguous,
    /// `year`: the Gregorian year, 1 to 9999.
    Year,
    /// `month`: 1 for January to 12.
    Month,
    /// `day`: the day of the month, from 1.
    Day,
    /// `hour`: the hour of the day, 0 to 23.
    Hour,
    /// `minute`: the minute of the hour, 0 to 59.
    Minute,
    /// `second`: the second of the minute, 0 to 59.
    Second,
    /// `microsecond`: the microseconds since the start of the second, 0 to
    /// 999,999.
    Microsecond,
}

impl ScalarProperty {
    /// The name a member read writes, `trade.year`.
    pub fn name(self) -> &'static str {
        match self {
            ScalarProperty::IsContiguous => "is_contiguous",
            ScalarProperty::Year => "year",
            ScalarProperty::Month => "month",
            ScalarProperty::Day => "day",
            ScalarProperty::Hour => "hour",
            ScalarProperty::Minute => "minute",
            ScalarProperty::Second => "second",
            ScalarProperty::Microsecond => "microsecond",
        }
    }

    /// The type of what it gives.
    pub fn ty(self) -> Type {
        Type::Scalar(match self {
            ScalarProperty::IsContiguous => Scalar::Bool,
            _ => Scalar::I64,
        })
    }

    /// The rule of the language that gives it.
    pub fn rule(self) -> &'static str {
        match self {
            ScalarProperty::IsContiguous => "TYPE-24",
            _ => "TYPE-2",
        }
    }
}

impl Scalar {
    /// Every member a value of this type has (GEN-19, condition 6). A member
    /// read holds the position in this list. Empty for a type with none.
    pub fn properties(self) -> &'static [ScalarProperty] {
        use ScalarProperty::{Day, Hour, IsContiguous, Microsecond, Minute, Month, Second, Year};
        match self {
            Scalar::Bytes => &[IsContiguous],
            Scalar::Date => &[Year, Month, Day],
            Scalar::Time | Scalar::ZonedTime => &[Hour, Minute, Second, Microsecond],
            Scalar::CivilDatetime | Scalar::Datetime | Scalar::ZonedDatetime => {
                &[Year, Month, Day, Hour, Minute, Second, Microsecond]
            }
            _ => &[],
        }
    }

    /// The member `name` of a value of this type, and its position in
    /// [`Scalar::properties`].
    pub fn property(self, name: &str) -> Option<(usize, ScalarProperty)> {
        (self.properties().iter().copied().enumerate())
            .find(|(_, property)| property.name() == name)
    }
}

impl Type {
    /// The members of a value of this type, where it is a scalar type that
    /// has any ([`Scalar::properties`]).
    pub fn scalar_properties(&self) -> &'static [ScalarProperty] {
        match self {
            Type::Scalar(scalar) => scalar.properties(),
            _ => &[],
        }
    }
}

/// How a trace is written (TST-7): "Within one eval all inputs and
/// expectation use the same dense/timed style."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceStyle {
    /// `[7, _, 9]`: one cell for each engine step from the run's start.
    Dense,
    /// `[0s: 7, 2s: 9]`: each cell at a `duration` from the run's start
    /// or at a `datetime`, which the scalar says.
    Timed(Scalar),
}

impl TraceStyle {
    /// TST-7 distinguishes dense and timed notation across traces. Absolute
    /// datetimes and offsets can name the same instant in different traces.
    pub fn same_notation(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Dense, Self::Dense) | (Self::Timed(_), Self::Timed(_))
        )
    }
}

/// What a named type is declared as. A type carries it so that what its
/// delta is (TYPE-16) can be said from the type alone, wherever a
/// generic parameter is replaced by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedKind {
    /// A struct: its delta is a type of its own.
    Struct,
    /// An enum: it publishes whole, and is its own delta.
    Enum,
    /// A native type: it publishes whole, and is its own delta.
    Native,
}

/// GEN-10d: the split of an inferred application. The first pack can
/// absorb any width in an ordinary flat application. Later packs cannot.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct StructWidths {
    first: usize,
    counts: Box<[usize]>,
}

impl std::ops::Deref for StructWidths {
    type Target = [usize];

    fn deref(&self) -> &[usize] {
        &self.counts
    }
}

impl fmt::Debug for StructWidths {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.counts, f)
    }
}

impl StructWidths {
    /// Keep a later pack's boundary until its forwarded types settle.
    pub fn inferred(first: usize, counts: Box<[usize]>) -> Self {
        Self { first, counts }
    }

    /// Recount each slot separately, including zero-width slots. Once
    /// every later slot holds one fixed argument the flat form is unique.
    pub fn expanded(
        &self,
        lengths: impl Iterator<Item = usize>,
        arguments: &[Argument],
    ) -> Option<Self> {
        let mut lengths = lengths;
        let counts: Box<[usize]> = self
            .counts
            .iter()
            .map(|&count| lengths.by_ref().take(count).sum::<usize>())
            .collect();
        let after = self.first + 1;
        if counts[after..].iter().all(|&count| count == 1) {
            let start: usize = counts[..after].iter().sum();
            if !arguments[start..].iter().any(|arg| {
                matches!(
                    arg,
                    Argument::Type(Type::Parameter { .. } | Type::Expansion { .. })
                )
            }) {
                return None;
            }
        }
        Some(Self::inferred(self.first, counts))
    }
}

/// GEN-10d: the parameter that takes the argument at `index` of a split.
pub(crate) fn slot_of(widths: &[usize], index: usize) -> Option<usize> {
    let mut end = 0;
    widths.iter().position(|width| {
        end += *width;
        index < end
    })
}

/// What a written type means.
///
/// `Box<Type>` is a `Type` stored elsewhere and pointed to: a type that
/// holds another, as `list<f64>` holds `f64`, cannot hold it directly,
/// since its size would then have no end.
#[derive(Debug, PartialEq, Eq)]
pub enum Type {
    /// `Type`: a type held as an ordinary compile-time value (TYPE-18).
    TypeValue,
    /// `i64`, `str`, `datetime` and the other scalars.
    Scalar(Scalar),
    /// A struct, an enum or a native type: `Quote`, `pc::Curve`,
    /// `Box<i64>`.
    Named {
        /// GEN-10d: inferred argument count per parameter when several
        /// packs split differently from a written application. None uses
        /// the ordinary ranges from [`StructType::taken`].
        widths: Option<StructWidths>,
        /// The declared name, for messages. Identity is the two
        /// positions below (UNIT-4).
        name: String,
        /// The position of the declaring module in `Program::modules`.
        module: usize,
        /// The position of the declaration in that module's
        /// `declarations`.
        declaration: usize,
        /// The generic arguments, in order; empty for a type that takes
        /// none.
        arguments: Vec<Argument>,
        /// What the name is declared as.
        kind: NamedKind,
    },
    /// A generic parameter of the declaration the type is written in:
    /// the `T` of `fn first<T>(items: list<T>) -> T`.
    Parameter {
        /// Its name.
        name: String,
        /// Where it is declared. Two parameters are the same parameter
        /// when they are declared in the same place.
        at: Location,
    },
    /// `Ps[arg]`, resolved to a type pack and a compile-time key (GEN-17).
    /// Its member type is known when the pack and the key are supplied.
    PackMember {
        /// The generic parameter that declares the pack.
        pack: Location,
        /// The pack's name, for messages.
        name: String,
        /// The key, concrete or bound by a generic parameter or constraint.
        key: Constant,
        /// True for a tuple position in a pack that also supports named
        /// keys. On a positional pack both `t[k]` and `Us[k]` use false
        /// so the same member has one type (EXPR-7, GEN-10, GEN-17a).
        by_position: bool,
        /// A struct pack already bound to a sequence that can still expand.
        sequence: Option<Vec<Type>>,
    },
    /// `tuple<i64, str>`
    Tuple(Vec<Type>),
    /// `...list<Ts>` among type arguments (GEN-10d, GEN-30): `pattern`
    /// once for each type the pack declared at `pack` holds, that type
    /// where the pack's [`Type::Parameter`] stands in it. It stands only
    /// among a tuple's elements and a struct's arguments. An expansion of
    /// the bare name, `...Ts`, is held as the pack's parameter itself.
    Expansion {
        /// Where the expanded type pack is declared.
        pack: Location,
        /// The pattern, written once for each type the pack holds.
        pattern: Box<Type>,
    },
    /// A growing or fixed-size list (TYPE-10).
    List {
        /// What the list holds.
        element: Box<Type>,
        /// Its size. Both growing-list spellings use `None`.
        size: Option<Constant>,
    },
    /// `set<str>`
    Set(Box<Type>),
    /// `dict<str, f64>`
    Dict {
        /// The key type.
        key: Box<Type>,
        /// The value type.
        value: Box<Type>,
    },
    /// `rolling_window<f64, 5m>` or `rolling_window<f64, 5, 2>`: a window (TYPE-11).
    RollingWindow {
        /// What the window holds.
        value: Box<Type>,
        /// The most it holds: a tick count or a duration.
        maximum: Constant,
        /// The least it holds before it is ready; `None` when it is not
        /// written, which means the maximum.
        minimum: Option<Constant>,
    },
    /// `signal`: an input with no payload (TYPE-12).
    Signal,
    /// `endpoint<f64>`: the endpoint of a temporal value, where a native
    /// value function takes the endpoint and not its payload (TYPE-12,
    /// TIME-9).
    Endpoint(Box<Type>),
    /// `atomic<Quote>`: whole snapshots of an ordinary value (TYPE-9).
    Atomic(Box<Type>),
    /// `result<f64, error>` (TYPE-13).
    Result {
        /// The type of a success.
        value: Box<Type>,
        /// The type of a failure.
        error: Box<Type>,
    },
    /// `error` (TYPE-13).
    Error,
    /// What an error's `.context` holds when it is not null: "a
    /// read-only nullable record of `.node: str`, `.phase: str` ... and
    /// `.evaluation_time: datetime`" (ERR-4). Source writes no type for
    /// it: it is a type of this compiler's, read through its three
    /// parts.
    ErrorContext,
    /// `delta<list<f64>>`
    Delta(Box<Type>),
    /// What an `eval` gives, and a trace written out for one: "a trace
    /// of that result's type, and source writes no type for it"
    /// (TST-3). It is a type of this compiler's, for a value of a test.
    Trace {
        /// What each cell is: one cycle's publication, the `delta<T>`
        /// of the type the trace is of (TST-5), as [`Type::trace_cell`]
        /// writes it.
        cell: Box<Type>,
        /// Dense or timed, where a trace that has cells says which.
        style: Option<TraceStyle>,
    },
    /// Template of a compile-time callable taken as a parameter (FN-17).
    Function(Box<FunctionType>),
    /// `f64?`: an `f64` or null (TYPE-14). The `?` covers the whole type
    /// before it (TYPE-15).
    Nullable(Box<Type>),
    /// `strip_null(T)`, written where a type is written in a `requires`
    /// (GEN-3): T without its outer `?`, resolved by the pass that
    /// judges the condition. `values::requirements::strip_null` reads
    /// it; outside a `requires` the read pass reports `type.not_a_type`.
    StripNull(Box<Type>),
    /// TYPE-25: a struct in a key and the sorted parts selecting its
    /// identity. A field starts with a dot, unlike the actual `type`.
    Keyed(Box<Type>, Vec<String>),
    /// Not known. The name is left for the prelude, or the type has been
    /// reported; nothing is reported about a use of it (ERR-9).
    Unknown,
    /// To be inferred, which is not [`Type::Unknown`]: nothing has been
    /// reported of it. A reader that asks only whether a type is known uses
    /// [`Type::is_untold`], which is true of both. Equality and `Debug` tell
    /// them apart.
    Hole,
}

/// GEN-13: each requirement can wrap the previous instance's type in
/// another list. Copy the whole run with one stack frame while the
/// requirement tests themselves are still on the stack.
fn clone_lists(mut ty: &Type, plain: bool) -> Type {
    let mut sizes = Vec::new();
    while let Type::List { element, size } = ty {
        sizes.push(size);
        ty = element;
    }
    // TYPE-10: rebuild from the inside out with each list's own size.
    let mut copy = if plain {
        ty.without_key_parts()
    } else {
        ty.clone()
    };
    for size in sizes.into_iter().rev() {
        copy = Type::List {
            element: Box::new(copy),
            size: size.clone(),
        };
    }
    copy
}

impl Clone for Type {
    fn clone(&self) -> Self {
        match self {
            Self::TypeValue => Self::TypeValue,
            Self::Scalar(scalar) => Self::Scalar(*scalar),
            Self::Named {
                widths,
                name,
                module,
                declaration,
                arguments,
                kind,
            } => Self::Named {
                widths: widths.clone(),
                name: name.clone(),
                module: *module,
                declaration: *declaration,
                arguments: arguments.clone(),
                kind: *kind,
            },
            Self::Parameter { name, at } => Self::Parameter {
                name: name.clone(),
                at: *at,
            },
            Self::PackMember {
                pack,
                name,
                key,
                by_position,
                sequence,
            } => Self::PackMember {
                pack: *pack,
                name: name.clone(),
                key: key.clone(),
                by_position: *by_position,
                sequence: sequence.clone(),
            },
            Self::Tuple(elements) => Self::Tuple(elements.clone()),
            Self::Expansion { pack, pattern } => Self::Expansion {
                pack: *pack,
                pattern: pattern.clone(),
            },
            Self::List { element, .. } if matches!(**element, Self::List { .. }) => {
                clone_lists(self, false)
            }
            Self::List { element, size } => Self::List {
                element: element.clone(),
                size: size.clone(),
            },
            Self::Set(inner) => Self::Set(inner.clone()),
            Self::Dict { key, value } => Self::Dict {
                key: key.clone(),
                value: value.clone(),
            },
            Self::RollingWindow {
                value,
                maximum,
                minimum,
            } => Self::RollingWindow {
                value: value.clone(),
                maximum: maximum.clone(),
                minimum: minimum.clone(),
            },
            Self::Signal => Self::Signal,
            Self::Endpoint(inner) => Self::Endpoint(inner.clone()),
            Self::Atomic(inner) => Self::Atomic(inner.clone()),
            Self::Result { value, error } => Self::Result {
                value: value.clone(),
                error: error.clone(),
            },
            Self::Error => Self::Error,
            Self::ErrorContext => Self::ErrorContext,
            Self::Delta(inner) => Self::Delta(inner.clone()),
            Self::Trace { cell, style } => Self::Trace {
                cell: cell.clone(),
                style: *style,
            },
            Self::Function(function) => Self::Function(function.clone()),
            Self::Nullable(inner) => Self::Nullable(inner.clone()),
            Self::Keyed(inner, parts) => Self::Keyed(inner.clone(), parts.clone()),
            Self::StripNull(inner) => Self::StripNull(inner.clone()),
            Self::Unknown => Self::Unknown,
            Self::Hole => Self::Hole,
        }
    }
}

/// The signature a parameter taking a function expects (FN-17).
/// It is part of source checking and has no runtime value representation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionType {
    /// True for a `const fn` template.
    pub value: bool,
    /// The input slots in declaration order.
    pub parameters: Vec<FunctionParameter>,
    /// The generic pack that reflects the inputs left by those fixed positions (GEN-17).
    pub named_pack: Option<ReflectedPack>,
    /// The output, if the function gives one.
    pub result: Option<Type>,
    /// GEN-1: the result is a generic parameter used only in result positions.
    pub result_admits_none: bool,
    /// True when the output designates a reference (FN-16).
    pub reference: bool,
}

/// An input of a static function (FN-17). A named callback keeps its
/// declaration's modes, defaults and pack shape for reflection (GEN-17, FN-8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FunctionParameter {
    /// A fixed input written in a template, or a parameter of an anonymous callback.
    Fixed {
        /// Its name when written.
        name: Option<String>,
        /// Its type.
        ty: Type,
    },
    /// An input of a selected declaration with the callback's generic arguments in place.
    Declared(Parameter),
}

impl FunctionParameter {
    /// The name when this input has one.
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Fixed { name, .. } => name.as_deref(),
            Self::Declared(parameter) => Some(&parameter.name),
        }
    }

    /// The parameter type, or a pack's element type or generic pack name.
    pub fn ty(&self) -> &Type {
        match self {
            Self::Fixed { ty, .. } => ty,
            Self::Declared(parameter) => &parameter.ty,
        }
    }

    /// The declared slot, when the callback is a named declaration.
    pub fn declared(&self) -> Option<&Parameter> {
        match self {
            Self::Declared(parameter) => Some(parameter),
            Self::Fixed { .. } => None,
        }
    }

    /// The type for generic substitution.
    pub fn ty_mut(&mut self) -> &mut Type {
        match self {
            Self::Fixed { ty, .. } => ty,
            Self::Declared(parameter) => &mut parameter.ty,
        }
    }
}

/// The named pack written in a function type, `fn(...{Ps})` (GEN-17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReflectedPack {
    /// The generic parameter declaring this pack.
    pub at: Location,
    /// The pack's name, for messages.
    pub name: String,
    /// The fewest and most members this use of the pack can reflect (GEN-10).
    pub bounds: (u64, Option<u64>),
}

impl FunctionType {
    /// The slots a function type can give; its callback's configuration
    /// instead takes defaults (FN-18).
    pub fn ordinary_parameters(&self) -> impl Iterator<Item = &FunctionParameter> {
        self.parameters.iter().filter(|input| {
            input
                .declared()
                .is_none_or(|parameter| !parameter.configuration)
        })
    }

    /// The ordinary parameter types and then the result type, when present.
    pub fn types(&self) -> impl Iterator<Item = &Type> {
        self.ordinary_parameters()
            .map(FunctionParameter::ty)
            .chain(&self.result)
    }
}

impl Type {
    /// True for a type that nothing has told: [`Type::Unknown`] and
    /// [`Type::Hole`].
    pub fn is_untold(&self) -> bool {
        matches!(self, Self::Unknown | Self::Hole)
    }

    /// TYPE-10: `list<T>` and `list<T, unbounded>` are one type.
    pub fn list(element: Type, size: Option<Constant>) -> Self {
        Self::List {
            element: Box::new(element),
            size: size.filter(|size| !matches!(size.value, ConstantValue::Unbounded)),
        }
    }

    /// True for the type `of`, and for `of?`.
    pub fn is_or_admits(&self, of: &Type) -> bool {
        match self {
            Type::Nullable(inner) => **inner == *of,
            ty => ty == of,
        }
    }

    /// TIME-7: True where an input of this type is passed on as the delta it
    /// received: one that has children, membership or arrivals, or the
    /// nullable of such a type (TYPE-9, TYPE-11). Any other publishes whole.
    pub fn passes_delta(&self) -> bool {
        let held = match self {
            Type::Nullable(held) => held,
            ty => ty,
        };
        matches!(
            held,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } | Type::Tuple(_)
                | Type::List { .. }
                | Type::Dict { .. }
                | Type::Set(_)
                | Type::RollingWindow { .. }
        )
    }

    /// True when `test` holds of this type or of a type inside it, at
    /// any depth: an element, a key, a value, a cell, a generic
    /// argument. `constant` is asked of each constant inside it: a
    /// list's size, a window's sizes and a constant generic argument;
    /// `|_| false` looks at the types alone.
    pub fn any_part(
        &self,
        test: &dyn Fn(&Type) -> bool,
        constant: &dyn Fn(&Constant) -> bool,
    ) -> bool {
        self.any_part_within(test, constant, &|_| true)
    }

    /// TYPE-8, TYPE-11, TYPE-16b: a delta keeps the window bounds in
    /// its identity even when nested inside another value.
    pub fn contains_window_delta(&self) -> bool {
        let window = |ty: &Type| matches!(ty, Type::RollingWindow { .. });
        // The inner search already visits every type inside a delta.
        self.any_part_within(
            &|ty| matches!(ty, Type::Delta(of) if of.any_part(&window, &|_| false)),
            &|_| false,
            &|ty| !matches!(ty, Type::Delta(_)),
        )
    }

    /// True when `test` holds of a declaration, by its module and position, that
    /// this type names at any depth: a struct's or an enum's, in a type argument
    /// or a constant that is a type too, and the enum of a constant member.
    pub fn names_declaration(&self, test: &dyn Fn((usize, usize)) -> bool) -> bool {
        self.any_part(
            &|part| {
                matches!(part, Type::Named { module, declaration, .. }
                    if test((*module, *declaration)))
            },
            &|constant| match &constant.value {
                ConstantValue::Type(ty) => ty.names_declaration(test),
                ConstantValue::Member(member) => {
                    member.of.as_ref().is_some_and(|of| test(of.declared))
                }
                _ => false,
            },
        )
    }

    /// [`Type::any_part`] that looks inside a part only where `enter`
    /// says so. A part it does not enter is tested itself.
    pub fn any_part_within(
        &self,
        test: &dyn Fn(&Type) -> bool,
        constant: &dyn Fn(&Constant) -> bool,
        enter: &dyn Fn(&Type) -> bool,
    ) -> bool {
        if test(self) {
            return true;
        }
        if !enter(self) {
            return false;
        }
        let part = |inner: &Type| inner.any_part_within(test, constant, enter);
        match self {
            Type::Named { arguments, .. } => arguments.iter().any(|argument| match argument {
                Argument::Type(argument) => part(argument),
                Argument::Constant(argument) => constant(argument),
                Argument::NoResult => false,
            }),
            Type::Tuple(elements) => elements.iter().any(part),
            Type::List { element, size } => size.as_ref().is_some_and(constant) || part(element),
            Type::Set(inner)
            | Type::Endpoint(inner)
            | Type::Atomic(inner)
            | Type::Delta(inner)
            | Type::Trace { cell: inner, .. }
            | Type::Nullable(inner) => part(inner),
            Type::Keyed(inner, _)
            | Type::StripNull(inner)
            | Type::Expansion { pattern: inner, .. } => part(inner),
            Type::Dict { key, value } => part(key) || part(value),
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            } => constant(maximum) || minimum.as_ref().is_some_and(constant) || part(value),
            Type::Result { value, error } => part(value) || part(error),
            Type::Function(function) => function.types().any(part),
            Type::PackMember { key, sequence, .. } => {
                constant(key) || sequence.iter().flatten().any(part)
            }
            Type::TypeValue
            | Type::Scalar(_)
            | Type::Parameter { .. }
            | Type::Signal
            | Type::Error
            | Type::ErrorContext
            | Type::Unknown
            | Type::Hole => false,
        }
    }

    /// TYPE-14: adding null to an already nullable type keeps that type.
    pub fn nullable(payload: Type) -> Type {
        match payload {
            nullable @ Type::Nullable(_) => nullable,
            other => Type::Nullable(Box::new(other)),
        }
    }

    /// TYPE-25.7: a value taken out of a key loses the parts at each
    /// position except those of collections which remain keys themselves.
    pub fn without_key_parts(&self) -> Type {
        match self {
            Self::Keyed(inner, _) => inner.without_key_parts(),
            Self::Tuple(items) => Self::Tuple(items.iter().map(Self::without_key_parts).collect()),
            Self::List { .. } => clone_lists(self, true),
            Self::Nullable(inner) => Self::nullable(inner.without_key_parts()),
            Self::Dict { key, value } => Self::Dict {
                key: key.clone(),
                value: Box::new(value.without_key_parts()),
            },
            Self::Result { value, error } => Self::Result {
                value: Box::new(value.without_key_parts()),
                error: Box::new(error.without_key_parts()),
            },
            _ => self.clone(),
        }
    }

    /// The type that a parameter has in its body and for its callers. The
    /// parts of a `subscribe`'s or a mesh's key belong to the declaration
    /// alone (TYPE-25.7, SVC-42, GEN-40). A `result` is its own atomic, so
    /// its arms can have parts with no `atomic` around it (TYPE-9). The keys
    /// of a collection keep theirs.
    pub fn without_declared_key(&self) -> Type {
        match self {
            Self::Atomic(payload) => Self::atomic(payload.without_key_parts()),
            _ => self.without_key_parts(),
        }
    }

    /// What `atomic<payload>` is. TYPE-9: "`atomic<V>` stops expansion
    /// at a complete ordinary V. For non-composite S, `atomic<S>`
    /// normalizes to S before matching, recursively. A nullable is
    /// composite where its V is: `atomic<i64?>` normalizes to `i64?`,
    /// and `atomic<list<i64>?>` is kept."
    ///
    /// A composite is what temporalization expands: a tuple, a struct,
    /// a list, a dictionary and a set. Any other type publishes whole as
    /// it is, and so is its own atomic: a scalar, an enum, a native
    /// type, a `result`, an `error`, a delta that is a type of its own,
    /// and a nullable of one of those. An atomic of an atomic is that
    /// atomic. The atomic of a type not yet known, a generic parameter's,
    /// stays as written, and is formed again, here, when the parameter is
    /// replaced.
    pub fn atomic(payload: Type) -> Type {
        if payload.is_own_atomic() {
            payload
        } else {
            Type::Atomic(Box::new(payload))
        }
    }

    /// TYPE-9: whether `atomic` of this type is this type ([`Type::atomic`]).
    pub(crate) fn is_own_atomic(&self) -> bool {
        match self {
            Type::Scalar(_) | Type::Error | Type::Result { .. } | Type::Atomic(_) => true,
            Type::Named {
                kind: NamedKind::Enum | NamedKind::Native,
                ..
            } => true,
            // TYPE-9, TYPE-16: a raw delta can still reduce to another type
            // (such as a window's scalar or composite payload), which decides
            // whether an outer `atomic` drops or stays.
            Type::Delta(of) => match of.formed_delta() {
                Some(formed) => formed.is_own_atomic(),
                None => is_settled_own_delta(of),
            },
            Type::Nullable(inner) => !matches!(**inner, Type::Atomic(_)) && inner.is_own_atomic(),
            _ => false,
        }
    }

    /// What a cell of a trace of `of` is (TST-5): "one cycle's
    /// publication, written as a `return` is (TIME-7) ... a T, published
    /// whole, or a `delta<T>`". It is `delta<of>` ([`Type::delta`]), which
    /// names T where the two differ, so that a cell written as a T is read
    /// whole, as a `return` of it is.
    pub fn trace_cell(of: Type) -> Type {
        Type::delta(of)
    }

    /// The endpoint payload replayed by a trace of publications (TST-5,
    /// TYPE-16). A delta that is a type of its own names its payload.
    pub fn trace_payload(&self) -> Option<Type> {
        match self {
            Type::Trace { cell, .. } => Some(match &**cell {
                Type::Delta(payload) => (**payload).clone(),
                whole => whole.clone(),
            }),
            _ => None,
        }
    }

    /// `delta<of>`: "the ordinary value type of what a temporal value of
    /// T publishes in one cycle" (TYPE-16).
    ///
    /// For most T it is another type the language has, and that type is
    /// what this returns: `f64` for `f64`. A nullable's, an `atomic<W?>`'s,
    /// a list's, a set's, a dictionary's, a struct's and that of a tuple
    /// with positions is a type of its own, `Type::Delta`. So is the delta of a type not yet known, a generic
    /// parameter's: "In a generic declaration it stays as written until T
    /// is known", and it is formed again, here, when the parameter is
    /// replaced.
    pub fn delta(of: Type) -> Type {
        of.formed_delta()
            .unwrap_or_else(|| Type::Delta(Box::new(of)))
    }

    /// The type that `delta` of this type is ([`Type::delta`]), and `None`
    /// where that is a type of its own or waits for a parameter. What it gives
    /// for a `Type::Delta(of)` has fewer parts than that, so a walk that forms
    /// it again ends, also where a part is not known and so is not equal to
    /// itself (ERR-9).
    pub(crate) fn formed_delta(&self) -> Option<Type> {
        match self {
            // "A scalar, an enum, a `result`, an `error`, a native type,
            // a delta that is a type of its own: T itself".
            Type::Scalar(_) | Type::Error | Type::ErrorContext | Type::Result { .. } => {
                Some(self.clone())
            }
            Type::Named {
                kind: NamedKind::Enum | NamedKind::Native,
                ..
            } => Some(self.clone()),
            // One held as it was written is formed first.
            Type::Delta(inner) => match inner.formed_delta() {
                Some(formed) => Some(Type::delta(formed)),
                None => is_settled_own_delta(inner).then(|| self.clone()),
            },
            // "`atomic<V>`, V not nullable: V: an atomic publishes whole";
            // "`atomic<W?>`, W an ordinary value type: a type of its own,
            // an optional, with the property `value`, a `W?`".
            Type::Atomic(value) => match **value {
                Type::Nullable(_)
                | Type::Parameter { .. }
                | Type::PackMember { .. }
                | Type::Unknown
                | Type::Hole => None,
                _ => Some((**value).clone()),
            },
            // "`rolling_window<V, Max, Min>`: V: the value that arrived;
            // for a nullable V, `delta<atomic<V>>`, the optional of the
            // row for `atomic<W?>` (`delta<V>` for a scalar V, by TYPE-9),
            // so that a null that arrives is told from no change (TYPE-11)".
            // For every V (concrete or generic), that is `delta<atomic<V>>`.
            Type::RollingWindow { value, .. } => Some(Type::delta(Type::atomic((**value).clone()))),
            // `delta<tuple<>>` is `tuple<>` itself: no position can change.
            Type::Tuple(elements) if elements.is_empty() => Some(self.clone()),
            // "`V?`, V an ordinary value type: a type of its own, an
            // optional, with the property `value`, a `delta<V>?`: null
            // for a published null"; where V is none, "the `?` marks an
            // argument or a field that may be left out, and is no part
            // of what is published".
            // An `atomic<T>` waits for its T, which can make it an ordinary
            // value (TYPE-9). A wrapper deeper in V is not looked for here: an
            // input's own delta asks the analyser (`values::omission_removed`).
            Type::Nullable(_) => match self.omission_removed() {
                published @ (Type::RollingWindow { .. } | Type::Atomic(_) | Type::Signal) => {
                    Some(Type::delta(published.clone()))
                }
                _ => None,
            },
            // A type of its own; one not yet known; and one that has no
            // delta, a `signal`, which is reported where it is written
            // (`delta.unsupported_shape`).
            Type::TypeValue
            | Type::Tuple(_)
            | Type::Set(_)
            | Type::List { .. }
            | Type::Dict { .. }
            | Type::Named {
                kind: NamedKind::Struct,
                ..
            }
            | Type::Parameter { .. }
            | Type::PackMember { .. }
            | Type::Signal
            | Type::Endpoint(_)
            | Type::Trace { .. }
            | Type::Function(_)
            | Type::Keyed(_, _)
            | Type::StripNull(_)
            | Type::Expansion { .. }
            | Type::Unknown
            | Type::Hole => None,
        }
    }

    /// The type of the `updated` of the delta of a tuple of `positions`:
    /// `tuple<delta<A>?, delta<B>?>`, each position's delta, null where it
    /// has no update (TYPE-16c).
    pub fn updated_positions(positions: &[Type]) -> Type {
        Type::Tuple(
            positions
                .iter()
                .map(|position| match Type::delta(position.clone()) {
                    optional @ Type::Nullable(_) => optional,
                    delta => Type::Nullable(Box::new(delta)),
                })
                .collect(),
        )
    }
}

/// True when `Type::Delta(of)` is a settled delta of its own (TYPE-16),
/// rather than a symbolic delta waiting on a generic parameter to decide
/// whether it normalizes to another type.
fn is_settled_own_delta(of: &Type) -> bool {
    match of {
        Type::Parameter { .. } | Type::PackMember { .. } | Type::Unknown | Type::Hole => false,
        Type::Atomic(inner) => matches!(**inner, Type::Nullable(_)),
        // GEN-3d, TYPE-16a: stripping can expose an atomic or a window
        // whose delta is its payload. Keep outer delta and atomic until then.
        Type::StripNull(_) => false,
        Type::Delta(inner) => is_settled_own_delta(inner),
        _ => true,
    }
}

/// One generic argument: a type, a constant, or an inferred absence of a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Argument {
    /// `i64` in `Box<i64>`.
    Type(Type),
    /// `3` in `Matrix<3, 4>`.
    Constant(Constant),
    /// GEN-1: a result-only type parameter bound by a callback with no result.
    NoResult,
}

/// A constant written inside a type: a list's size, a window's size, a
/// generic argument.
#[derive(Debug, Clone)]
pub struct Constant {
    /// The expression as written, for messages: each token as it
    /// stands, and one space wherever the source has whitespace or a
    /// comment between two. `N + 1`. Nothing compares it: two constants
    /// are compared by `value`.
    pub text: String,
    /// What it comes to.
    pub value: ConstantValue,
}

// Two constants are the same when their values are known to be equal
// (`ConstantValue::same`). One whose value is not known is the same as
// nothing, itself included: a type that holds one is no type another
// is known to be. A pass that asks whether two types may differ, and
// not whether they are known to be one, asks `same` itself.
impl From<crate::hir::Value> for ConstantValue {
    fn from(value: crate::hir::Value) -> ConstantValue {
        use crate::hir::Value;
        match value {
            Value::Type(ty) => ConstantValue::Type(ty),
            Value::Int(value) => ConstantValue::Int(value),
            Value::Float(value) => ConstantValue::Float(value),
            Value::Bool(value) => ConstantValue::Bool(value),
            Value::Str(value) => ConstantValue::Str(value),
            Value::Null => ConstantValue::Null,
            Value::Duration(value) => ConstantValue::Duration(value),
            Value::Tenor(value) => ConstantValue::Tenor(value),
            // LEX-12: it "is not known where the program is compiled".
            Value::Temporal(value) if value.leaves_out_offset() => ConstantValue::Unevaluated,
            Value::Temporal(value) => ConstantValue::Temporal(value),
        }
    }
}

impl PartialEq for Constant {
    fn eq(&self, other: &Constant) -> bool {
        self.value.same(&other.value) == Some(true)
    }
}

impl Eq for Constant {}

/// EXPR-7, TYPE-8, TYPE-14: facts about a deferred field or entry
/// before its enclosing expression supplies a wider type.
#[derive(Clone, Debug, Default)]
pub struct ProjectionType {
    /// The source can be absent.
    pub nullable: bool,
    /// The source already holds a box (`any` or `any?`).
    pub boxed: bool,
    /// EXPR-7: the typed path to a dictionary for a lookup still unresolved
    /// at execution. The entry itself keeps the contents for substitution.
    pub dictionary: Option<Box<ConstantValue>>,
}

/// EXPR-9: the origin of a set member or dictionary key stays with it
/// when the collection is sorted and generic arguments are substituted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntryOrigin {
    /// The source position determines which dictionary value is last.
    pub at: Location,
    /// A local or ordinary parameter read is never a written constant.
    pub local: bool,
}

impl From<Location> for EntryOrigin {
    fn from(at: Location) -> Self {
        Self { at, local: false }
    }
}

/// What a compile-time constant comes to (GEN-8, UNIT-13): a value of
/// the type its place gives it, held as that value and not as it is
/// written. `1.0` and `1.00`, `"\u{61}"` and `"a"`, `60s` and `1m`,
/// `-1` and `-(1)`, `.slow` and `Mode.slow` are each one value.
///
/// `crate::constant` reads one from source, given the type its place
/// expects (EXPR-5: an integer literal where an `f64` is expected is
/// that `f64`), and compares two ([`ConstantValue::same`]).
#[derive(Debug, Clone)]
pub enum ConstantValue {
    /// TYPE-8, GEN-5k: a present box holds the exact source type, even
    /// when its value is null. An absent optional box is simply Null.
    /// The last field records a pending lift from T? to any? (TYPE-14).
    /// Its payload type is T, just as for a whole box of a T.
    Boxed(Box<Type>, Box<ConstantValue>, bool),
    /// TYPE-8, ERR-12: a deferred read of an existing box. True for a
    /// required read (`any`), false for `any?`. A required read survives
    /// forwarding to an optional parameter before use or comparison.
    BoxRead(bool, Box<ConstantValue>),
    /// A type's identity, fixed at compilation (TYPE-18, GEN-13).
    Type(Box<Type>),
    /// A cold query whose operand selects its result only after
    /// generic arguments are known (TYPE-18, GEN-7).
    InstanceTypeQuery {
        /// Location of the lexical type query.
        at: Location,
        /// Generic arguments and types of referenced locals, keyed by declaration.
        /// A local bound to [`Argument::NoResult`] takes its initializer's type
        /// where the query is read (GEN-7 I3). The query's own location bound
        /// to it says only the instance's reread settles the query.
        bindings: Vec<(Location, Argument)>,
    },
    /// An `i64`.
    Int(i64),
    /// An `f64`. Never a NaN: a constant that comes to one is
    /// [`ConstantValue::Unevaluated`], since a NaN is equal to nothing,
    /// itself included (NUM-5), and so names no one type.
    Float(f64),
    /// A `bool`.
    Bool(bool),
    /// A `str`: its characters, the escapes read (LEX-2).
    Str(String),
    /// `null`, of a nullable type (TYPE-14).
    Null,
    /// A `duration`, in microseconds.
    Duration(i64),
    /// A `tenor` (TYPE-17): its counts, `1Y` and `12M` alike.
    Tenor(crate::hir::Tenor),
    /// A date, a time, an instant or a zone (TYPE-2): the parts its
    /// literal writes. Which type it is, the parts say (`hir::Temporal`).
    /// Never a `zoned_datetime` with no offset, which is
    /// [`ConstantValue::Unevaluated`] (LEX-12).
    Temporal(crate::hir::Temporal),
    /// A member of an enum, by its enum and its name. A member is one
    /// however it is written (TYPE-7): `.nan`, `Zero.nan`, `(Zero.nan)`,
    /// `Zero("nan")` and `Zero(2)` may all come to `nan` of `Zero`.
    Member(MemberOf),
    /// TYPE-5, GEN-8: an inline struct, with its applied type and
    /// each field in declaration order, independent of argument order.
    Struct(Box<Type>, Vec<(String, ConstantValue)>),
    /// A `list<T>`, its elements in order.
    List(Vec<ConstantValue>),
    /// A resolved `set<str>`, including a set of names for FN-8. The
    /// tree set gives it one representation regardless of source order.
    StringSet(BTreeSet<String>),
    /// A `tuple<...>`, its elements in order.
    Tuple(Vec<ConstantValue>),
    /// A `set<T>` that is no resolved `set<str>`, its members in the order
    /// [`ConstantValue::set`] gives them, and where each is written.
    Set(Vec<ConstantValue>, Vec<EntryOrigin>),
    /// A `dict<K, V>`: each entry a tuple of its key and its value, in the
    /// order [`ConstantValue::dictionary`] gives them, and where each is
    /// written.
    Dict(Vec<ConstantValue>, Vec<EntryOrigin>),
    /// `unbounded`, the size sentinel of a list (TYPE-10).
    Unbounded,
    /// A generic value parameter of the declaration it is written in:
    /// the `N` of `list<f64, N>`.
    Parameter {
        /// Its name.
        name: String,
        /// Where it is declared.
        at: Location,
    },
    /// A GEN-17 key test whose pack or key is still open.
    PackKeyMembership {
        /// The lexical declaration of the type pack.
        pack: Location,
        /// The key being tested.
        key: Box<ConstantValue>,
        /// GEN-10d, GEN-17a: what a struct application gives `pack`, where
        /// the packs passed on in it, or the key, leave the answer open.
        /// `None` where `pack` itself is to be asked. Boxed, since its wide
        /// count would raise the size and alignment of every constant and type.
        sequence: Option<Box<PackPositions>>,
    },
    /// A constant of a module (UNIT-13) whose value this compiler does
    /// not work out: a struct or a dictionary, or what its expression
    /// computes by a call that is not followed. It is the same as itself, and not known beside any
    /// other.
    Named {
        /// The position of its module in `Program::modules`.
        module: usize,
        /// Its position in that module's declarations.
        declaration: usize,
        /// True where it is, holds or is computed from a `zoned_datetime`
        /// written without its offset. LEX-12: it is then no compile-time
        /// constant, though a part of it may be one.
        offset_left_out: bool,
        /// TYPE-10: collection nesting and lengths retained when struct
        /// payloads are held by name. Used only for checking list sizes.
        shape: Option<std::sync::Arc<ConstantValue>>,
        /// TYPE-14: whether a lift can observe absence. Substitution
        /// may need this fact without access to the declaration.
        nullable: bool,
        /// GEN-8, EXPR-5: the constant written as a generic argument, by its
        /// module and declaration, where its value is this one: `M` of
        /// `const M: Base? = CHILD`. The argument is held to the type `M` is
        /// declared with. It is no part of which constant this is.
        alias: Option<Box<(usize, usize)>>,
    },
    /// A member of an enum constructed from what names a generic value
    /// parameter: `Side(N)` (TYPE-7). Which member it is is known once
    /// the parameter is given a value, and is looked for then among
    /// `members`.
    Constructed {
        /// The enum.
        of: EnumOf,
        /// The enum's members, each name with its number where that is
        /// known.
        members: Vec<(String, Option<i64>)>,
        /// What it is constructed from.
        from: Box<ConstantValue>,
    },
    /// A symbol over one operand that names a generic value parameter:
    /// `-N`. What it comes to is known once the parameter is given a
    /// value, and is worked out then.
    Unary(crate::hir::UnaryOperator, Box<ConstantValue>),
    /// A symbol over two operands, one of which names a generic value
    /// parameter: `N + 1`.
    Binary(
        crate::hir::BinaryOperator,
        Box<ConstantValue>,
        Box<ConstantValue>,
    ),
    /// GEN-5, OPS-12: an operand of a comparison of two scalars, or of two
    /// members of an enum, for which a `compare_` that the program declares
    /// may be selected. It stands around both operands of a
    /// [`ConstantValue::Binary`] and nowhere else. The comparison then waits
    /// for the selection in the scope that reads it, where core's order
    /// would be a guess. `ConstantValue::compared_operand` makes one.
    /// TST-1: with the position of the module whose test wrote it, if one did.
    /// In a type an instance settles it far from that test.
    Compared(Box<ConstantValue>, Option<usize>),
    /// An `if` whose guard names a generic value parameter: the guard, the
    /// value where it holds and the value where it does not. An instance
    /// gives the guard its value and takes the one that selects (GEN-7,
    /// GEN-8c); what the other comes to is not evaluated (CTRL-10).
    Choice(Box<[ConstantValue; 3]>),
    /// A field of a struct that has no value here: of a generic value
    /// parameter, `N.width`, or of a constant that a call computes
    /// (FN-1). It is one constant with the same field of the same.
    Field(Box<ConstantValue>, String, ProjectionType),
    /// An entry at a constant index or key, `N[0]`, of what has no value
    /// here or at one that has none (FN-1). It is worked out once a
    /// parameter in it is given a value.
    Entry(Box<ConstantValue>, Box<ConstantValue>, ProjectionType),
    /// A `bytes` whose octets are worked out: no literal writes one, so it
    /// is held as what names it, a constant or a part of one, with its
    /// octets beside it. An entry of it is known (EXPR-7), and everything
    /// else is said of what names it.
    Octets {
        /// What names it.
        read: Box<ConstantValue>,
        /// Its octets.
        octets: crate::octets::Octets,
    },
    /// The number of passes of a range with generic value bounds (EXPR-17).
    RangeLength(Box<ConstantValue>, Box<ConstantValue>),
    /// A constant expression whose value depends on a `type(...)` query
    /// (TYPE-18) that cannot be evaluated until declaration signatures,
    /// struct fields, or body locals are known. Resolved in place before
    /// analysis completes, or replaced with [`ConstantValue::Unknown`] once
    /// its operand diagnostic is reported.
    DeferredTypeQuery(Location),
    /// A deferred query supplied by a bare struct application. Its lexical
    /// environment uses the defaults already applied to preceding parameters.
    /// Or a default there that compares two struct constants, by where its
    /// parameter is declared (`Program::bare_default`).
    DeferredDefaultQuery {
        /// Where the default is written, or its parameter is declared.
        at: Location,
        /// The struct's name where it is applied, for a default that names a
        /// generic parameter: a failure is that application's (GEN-2d, item 7).
        /// `None` for what is reported where it is written.
        applied_at: Option<Location>,
    },
    /// Not valued: a constant whose value this compiler does not work
    /// out (an operation that overflows, a date moved by a tenor), or
    /// what is no constant at all. It is equal to nothing and unequal to
    /// nothing (`same` gives `None`), so no type that holds one is known
    /// to be another type.
    Unevaluated,
    /// Not known, and nothing more to be said of it: a constant whose
    /// reading has been reported (ERR-9), or one nothing has said
    /// anything of yet, in an output a call requests in part. As
    /// `Type::Unknown` is, it is taken to agree with every constant where
    /// a type is matched (`declared::agree`), so that nothing is reported
    /// twice; `same` gives `None` for it.
    Unknown,
}

/// An enum, as a constant's value names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumOf {
    /// The position of its module in `Program::modules`, and its own in
    /// that module's declarations: what it is (UNIT-4).
    pub declared: (usize, usize),
    /// The enum's qualified name, including its test name where local
    /// (TST-1): what a constant key writes.
    pub written: String,
}

/// A member of an enum, as a constant: its enum and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberOf {
    /// The enum. `None` for `.member` read where its place's type was
    /// not yet known, which that place gives one.
    pub of: Option<EnumOf>,
    /// The member's name.
    pub name: String,
}

// `Deref` lets a `&MemberOf` stand where a `&str` is asked for: a member
// is written by its name.
impl std::ops::Deref for MemberOf {
    type Target = str;

    fn deref(&self) -> &str {
        &self.name
    }
}

impl fmt::Display for MemberOf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

impl fmt::Display for Constant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// Writes `items` with `, ` between them.
fn comma_separated(
    f: &mut fmt::Formatter<'_>,
    items: impl IntoIterator<Item = impl fmt::Display>,
) -> fmt::Result {
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            f.write_str(", ")?;
        }
        write!(f, "{item}")?;
    }
    Ok(())
}

impl fmt::Display for Argument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_with_aliases(f, None)
    }
}

impl Argument {
    /// Formats a source argument with UNIT-2 module aliases for named types.
    /// The callback receives the declaring module index and type name.
    pub fn display_with_aliases<'a>(
        &'a self,
        alias: &'a dyn Fn(usize, &str) -> Option<&'a str>,
    ) -> impl fmt::Display + 'a {
        fmt::from_fn(move |f| self.fmt_with_aliases(f, Some(alias)))
    }

    fn fmt_with_aliases<'a>(
        &'a self,
        f: &mut fmt::Formatter<'_>,
        alias: TypeAlias<'a>,
    ) -> fmt::Result {
        match self {
            Argument::Type(argument) => argument.fmt_with_aliases(f, alias),
            // With `alias` this is source for a file with those module
            // aliases (UNIT-2): an enum is qualified by them, and a `Type`
            // value is a `type(...)` expression. Without it, this is the
            // display text.
            // TYPE-18, FMT-5: a constant argument of a type is written
            // by its canonical value, the spelling a Type's conversion
            // gives (`Type::canonical_spelling`), not by the expression
            // that supplied it: `W<300s>` in a diagnostic is
            // `W<5m>`. The source text remains the fallback
            // where no value is known (UNIT-13).
            Argument::Constant(argument) => {
                f.write_str(&crate::type_facts::constant_spelling_with(argument, alias))
            }
            Argument::NoResult => write!(f, "none"),
        }
    }
}

// The absence of a source scope selects the ordinary diagnostic spelling.
pub(crate) type TypeAlias<'a> = Option<&'a dyn Fn(usize, &str) -> Option<&'a str>>;

/// A type as HGL writes it: `list<Quote, 3>`. A named type is written by
/// its declared name alone, whatever alias the source used.
impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_with_aliases(f, None)
    }
}

impl Type {
    /// The type as a sentence names one: "a `str`", "an `i64`".
    pub fn with_article(&self) -> String {
        let text = self.to_string();
        // `f64` (including `f64?`) is said with its letter's name, and `_` is no word.
        let vowel = text.trim_end_matches('?') == "f64"
            || text.starts_with(['a', 'e', 'i', 'o', 'A', 'E', 'I', 'O']);
        format!("{} `{text}`", if vowel { "an" } else { "a" })
    }
}

impl FunctionType {
    /// The type as source writes it, such as `fn(x: i64) -> str`.
    fn fmt_with_aliases<'a>(
        &'a self,
        f: &mut fmt::Formatter<'_>,
        alias: TypeAlias<'a>,
    ) -> fmt::Result {
        if self.value {
            f.write_str("const ")?;
        }
        f.write_str("fn(")?;
        let written = self
            .parameters
            .iter()
            .filter(|parameter| !parameter.declared().is_some_and(Parameter::unwritten));
        for (index, parameter) in written.enumerate() {
            if index != 0 {
                f.write_str(", ")?;
            }
            match parameter {
                FunctionParameter::Fixed { name, ty } => {
                    if let Some(name) = name {
                        write!(f, "{name}: ")?;
                    }
                    write!(f, "{}", ty.with_aliases(alias))?;
                }
                FunctionParameter::Declared(parameter) => parameter.fmt_with_aliases(f, alias)?,
            }
        }
        if let Some(pack) = &self.named_pack {
            if !self.parameters.is_empty() {
                f.write_str(", ")?;
            }
            write!(f, "...{{{}}}", pack.name)?;
        }
        f.write_str(")")?;
        if let Some(result) = &self.result {
            let mode = if self.reference { "ref " } else { "" };
            write!(f, " -> {mode}{}", result.with_aliases(alias))?;
        }
        Ok(())
    }
}

impl Type {
    fn fmt_with_aliases<'a>(
        &'a self,
        f: &mut fmt::Formatter<'_>,
        alias: TypeAlias<'a>,
    ) -> fmt::Result {
        match self {
            Type::TypeValue => f.write_str("Type"),
            Type::Scalar(scalar) => f.write_str(scalar.as_str()),
            Type::Named {
                name,
                module,
                arguments,
                ..
            } => {
                if let Some(prefix) = alias.and_then(|alias| alias(*module, name)) {
                    write!(f, "{prefix}::")?;
                }
                f.write_str(name)?;
                if !arguments.is_empty() {
                    f.write_str("<")?;
                    comma_separated(
                        f,
                        arguments.iter().map(|argument| {
                            fmt::from_fn(move |f| argument.fmt_with_aliases(f, alias))
                        }),
                    )?;
                    f.write_str(">")?;
                }
                Ok(())
            }
            Type::Parameter { name, .. } => f.write_str(name),
            Type::PackMember { name, key, .. } => write!(f, "{name}[{key}]"),
            Type::Tuple(elements) => {
                f.write_str("tuple<")?;
                comma_separated(f, elements.iter().map(|ty| ty.with_aliases(alias)))?;
                f.write_str(">")
            }
            Type::List { element, size } => match size {
                // The size is a constant argument of the type's text,
                // written by its canonical value (TYPE-18, FMT-5).
                Some(size) => write!(
                    f,
                    "list<{}, {}>",
                    element.with_aliases(alias),
                    crate::type_facts::constant_spelling(size)
                ),
                None => write!(f, "list<{}>", element.with_aliases(alias)),
            },
            Type::Set(element) => write!(f, "set<{}>", element.with_aliases(alias)),
            Type::Dict { key, value } => write!(
                f,
                "dict<{}, {}>",
                key.with_aliases(alias),
                value.with_aliases(alias)
            ),
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            } => match minimum {
                Some(minimum) => write!(
                    f,
                    "rolling_window<{}, {}, {}>",
                    value.with_aliases(alias),
                    crate::type_facts::constant_spelling(maximum),
                    crate::type_facts::constant_spelling(minimum)
                ),
                None => write!(
                    f,
                    "rolling_window<{}, {}>",
                    value.with_aliases(alias),
                    crate::type_facts::constant_spelling(maximum)
                ),
            },
            Type::Endpoint(target) => write!(f, "endpoint<{}>", target.with_aliases(alias)),
            Type::Signal => f.write_str("signal"),
            Type::Atomic(payload) => match payload.as_ref() {
                Type::Keyed(base, parts) => write!(
                    f,
                    "atomic<{}> with key {{{}}}",
                    base.with_aliases(alias),
                    parts.join(", ")
                ),
                Type::Nullable(inner) if let Type::Keyed(base, parts) = inner.as_ref() => write!(
                    f,
                    "atomic<{}?> with key {{{}}}",
                    base.with_aliases(alias),
                    parts.join(", ")
                ),
                _ => write!(f, "atomic<{}>", payload.with_aliases(alias)),
            },
            Type::Result { value, error } => write!(
                f,
                "result<{}, {}>",
                value.with_aliases(alias),
                error.with_aliases(alias)
            ),
            Type::Error => f.write_str("error"),
            // No type that source writes: named in words.
            Type::ErrorContext => f.write_str("error context"),
            Type::Delta(shape) => write!(f, "delta<{}>", shape.with_aliases(alias)),
            // No type that source writes: named in words.
            Type::Trace { cell, .. } => write!(f, "trace of {}", cell.with_aliases(alias)),
            Type::Function(function) => function.fmt_with_aliases(f, alias),
            Type::Nullable(inner) => match inner.as_ref() {
                Type::Keyed(base, parts) => write!(
                    f,
                    "{}? with key {{{}}}",
                    base.with_aliases(alias),
                    parts.join(", ")
                ),
                _ => write!(f, "{}?", inner.with_aliases(alias)),
            },
            Type::Keyed(inner, parts) => write!(
                f,
                "{} with key {{{}}}",
                inner.with_aliases(alias),
                parts.join(", ")
            ),
            Type::StripNull(inner) => write!(f, "strip_null({})", inner.with_aliases(alias)),
            Type::Expansion { pattern, .. } => write!(f, "...{}", pattern.with_aliases(alias)),
            Type::Unknown | Type::Hole => f.write_str("_"),
        }
    }
    pub(crate) fn with_aliases<'a>(&'a self, alias: TypeAlias<'a>) -> impl fmt::Display + 'a {
        fmt::from_fn(move |f| self.fmt_with_aliases(f, alias))
    }
}

// ---- What a declaration's types are ----

/// A type written in a module, and what it means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenType {
    /// Where it is written: the whole of it, `list<f64, 3>` and not its
    /// parts.
    pub at: Location,
    /// What it means.
    pub ty: Type,
}

/// An explicit delta application and its operand before that application
/// normalizes (TYPE-16/18). Its fields may be resolved only after reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeltaInput {
    /// TYPE-16: the application before normalization.
    pub key: crate::body::TermKey,
    /// The `delta<T>` application, excluding constructor arguments.
    pub at: Location,
    /// The operand T, before applying `Type::delta`.
    pub payload: Type,
}

/// A `set<E>` or `dict<K, V>` key position written in source (TYPE-1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyTypeInput {
    /// A generic argument may be nullable until used as a collection key.
    pub generic: bool,
    /// TYPE-1: the operand in its enclosing declaration.
    pub key: crate::body::TermKey,
    /// Where the element or key type is written.
    pub at: Location,
    /// The read element or key type.
    pub ty: Type,
    /// True for a dictionary key, false for a set element.
    pub dict: bool,
}

/// An `instantiate callee<...>` request whose target callable and generic
/// arguments are checked for unstable key/element types (TYPE-1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstantiationCheck {
    /// GEN-8: the item and request to re-enter after signature checking.
    pub owner: crate::body::OwnerId,
    /// The exact target in a possibly multi-target item.
    pub request: crate::body::Use,
    /// Where the `instantiate` request is written.
    pub at: Location,
    /// Target callable `(module, declaration)`.
    pub callee: (usize, usize),
    /// Generic arguments given in the request.
    pub arguments: Vec<Argument>,
}

/// A concrete callable or operator-candidate instance requested by an
/// `instantiate` declaration (GEN-8), ready for lowering to materialize when
/// the target is written by instance.
#[derive(Debug, Clone, PartialEq)]
pub struct InstantiationRequest {
    /// Where the `instantiate` request is written.
    pub at: Location,
    /// The concrete declaration `(module, declaration)` to materialize:
    /// a generic function or a generic operator candidate.
    pub target: (usize, usize),
    /// Concrete generic arguments for `target`'s own generic parameters.
    pub generics: Vec<Argument>,
    /// Concrete positional type packs for `target`, when it declares one.
    pub type_packs: Vec<crate::hir::TypePackArgument>,
    /// Answers to `target`'s `requires` clauses (GEN-16).
    pub requirements: Vec<crate::hir::Answer>,
    /// The view of the program's candidates its body is read in, that of
    /// the application the request is written in (UNIT-14).
    pub test_candidates: Option<crate::TestCandidateScope>,
}

/// The generic arguments a call writes after its callee's name,
/// `count<i64>(3)` (GEN-8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallArguments {
    /// Where the callee is written, from the start of its name to the
    /// `>` that closes the arguments.
    pub at: Location,
    /// Each argument with where it is written, in order.
    pub arguments: Vec<(Location, Argument)>,
    /// The members of a pair (FN-4) that an expansion among `arguments`
    /// gives a parameter that is no type pack (GEN-29). The reader keeps
    /// the call where another member takes it; the member selected
    /// rejects it there.
    pub declined: Vec<DeclinedExpansion>,
}

/// An expansion among a call's generic arguments that one member of a
/// pair does not take (GEN-29, FN-4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclinedExpansion {
    /// The member: its module and its declaration there.
    pub callee: (usize, usize),
    /// The `...` of the expansion.
    pub at: Location,
    /// What is wrong, or `None` where it is already reported.
    pub problem: Option<String>,
}

/// What the types of one declaration are. `Module::details` has one for
/// each of `Module::declarations`, in the same order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Detail {
    /// A function, an operator, an operator implementation or a native
    /// function.
    Callable(Signature),
    /// A struct.
    Struct(StructType),
    /// An enum.
    Enum(EnumType),
    /// A native type: its read-only properties (NATIVE-6).
    Native(NativeType),
    /// A constant: the type it is written with (UNIT-13).
    Constant(Type),
    /// An enum, before its members are read, and any other declaration
    /// of which nothing is a written type.
    Plain,
}

/// A native type as it is declared: "A native type may declare read-only
/// properties, each a name and an ordinary value type" (NATIVE-6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeType {
    /// Its properties, in the order written. `has_default` is false for
    /// each: a native type is not constructed in HGL.
    pub properties: Vec<Member>,
}

/// The parameters and result of a callable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    /// Its generic parameters, in order.
    pub generics: Vec<GenericParameter>,
    /// Its parameters, in order.
    pub parameters: Vec<Parameter>,
    /// Its result type; `None` when it has no `->`. A temporal function
    /// without one has no output (FN-1).
    pub result: Option<Type>,
    /// True when the result is marked `ref`, `-> ref f64`: a node's
    /// result that designates an endpoint its `return` names (FN-16).
    /// The mark is no part of the type: `result` is the T after it.
    pub reference: bool,
}

impl Signature {
    /// The declared result, unless the call binds its result-only
    /// generic to the absence of a result (GEN-1).
    pub fn result_at_call(&self, arguments: &[Argument]) -> Option<&Type> {
        let result = self.result.as_ref()?;
        if let Type::Parameter { at, .. } = result
            && self
                .generics
                .iter()
                .zip(arguments)
                .any(|(generic, argument)| {
                    generic.at == *at && matches!(argument, Argument::NoResult)
                })
        {
            return None;
        }
        Some(result)
    }

    /// The places among the generic parameters that a written argument
    /// can be given to, in order: each but a named pack's, whose types
    /// "are never written, and come with its named arguments" (GEN-8b).
    pub fn written_generics(&self) -> Vec<usize> {
        let named: Vec<usize> = self
            .parameters
            .iter()
            .filter(|parameter| parameter.pack == Some(Pack::Named))
            .filter_map(|parameter| parameter.type_pack(&self.generics))
            .collect();
        (0..self.generics.len())
            .filter(|index| !named.contains(index))
            .collect()
    }

    /// This signature as its candidates write it: without the `path` that
    /// every mesh has (MESH-9), and without the parts of its key (GEN-40).
    pub fn for_candidates(&self) -> Cow<'_, Signature> {
        if !self.parameters.iter().any(Parameter::unwritten) {
            return Cow::Borrowed(self);
        }
        let mut written = self.clone();
        written
            .parameters
            .retain(|parameter| !parameter.unwritten());
        for parameter in &mut written.parameters {
            parameter.ty = parameter.ty.without_declared_key();
        }
        Cow::Owned(written)
    }

    /// Maps each parameter of this operator to the candidate's index, in
    /// the operator's order. Configuration parameters match by name in
    /// the braces (FN-18); the ordinary parameters match in order
    /// (GEN-6), even where the candidate adds its own configuration.
    pub fn candidate_parameters<'a>(
        &'a self,
        candidate: &'a Signature,
    ) -> impl Iterator<Item = Option<usize>> + 'a {
        let mut ordinary = candidate
            .parameters
            .iter()
            .enumerate()
            .filter(|(_, parameter)| !parameter.configuration);
        self.parameters.iter().map(move |parameter| {
            if parameter.configuration {
                candidate
                    .parameters
                    .iter()
                    .position(|given| given.configuration && given.name == parameter.name)
            } else {
                ordinary.next().map(|(index, _)| index)
            }
        })
    }

    /// Fixed parameters that take positional arguments, with their slots.
    /// They precede the packs (FN-8). Configuration is named in braces (FN-18).
    /// This keeps the separator of Core's `join` out of its pieces (OPS-11).
    pub fn positional_parameters(&self) -> impl Iterator<Item = (usize, &Parameter)> {
        self.parameters
            .iter()
            .enumerate()
            .filter(|(_, parameter)| !parameter.configuration && parameter.pack.is_none())
    }

    /// The signature a struct's declaration is read with: its generic
    /// parameters, and neither a parameter nor a result. What a field's
    /// type or default may name of it is its generic parameters
    /// (UNIT-7: "with its generic environment").
    pub fn of_struct(read: &StructType) -> Signature {
        Signature {
            generics: read.generics.clone(),
            parameters: Vec::new(),
            result: None,
            reference: false,
        }
    }
}

/// One parameter of a callable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parameter {
    /// Its name.
    pub name: String,
    /// Where the name is written.
    pub at: Location,
    /// True for a brace parameter, given only by name in configuration (FN-18).
    pub configuration: bool,
    /// True when it is marked `const`: fixed configuration (FN-1).
    pub constant: bool,
    /// True when it is marked `var`: a call gives it a place, which the
    /// call assigns (FN-15).
    pub var: bool,
    /// True when it is marked `ref`: a node's temporal parameter that
    /// is an endpoint and not a value, given a connection of its type,
    /// which it designates (FN-16). The mark is a mode, "and no part of
    /// the type (TYPE-12)": `ty` is the T after it.
    pub reference: bool,
    /// Its type. For a pack, the type after `...` or inside `...{ }`.
    pub ty: Type,
    /// What kind of pack it is, when it is one (FN-8).
    pub pack: Option<Pack>,
    /// The fewest and most arguments this parameter captures (GEN-10).
    /// Unbounded when it writes no cardinality.
    pub pack_bounds: (u64, Option<u64>),
    /// True when it has a default.
    pub has_default: bool,
}

impl Parameter {
    /// The place among `generics` of the type pack a value pack takes its
    /// types from: the `Ts` of `items: ...Ts` (FN-8).
    pub fn type_pack(&self, generics: &[GenericParameter]) -> Option<usize> {
        self.pack?;
        let payload = match &self.ty {
            Type::Endpoint(payload) => payload.as_ref(),
            ordinary => ordinary,
        };
        let Type::Parameter { at, .. } = payload else {
            return None;
        };
        generics.iter().position(|generic| {
            generic.at == *at && matches!(generic.kind, GenericKind::Pack { .. })
        })
    }

    /// True for the option `path` that every interface has and none
    /// writes (SVC-3 item 1), and for the `reset` of every channel
    /// (SVC-47): each stands at an empty place, an end of the interface's
    /// name, and no listing of a signature writes it.
    pub fn unwritten(&self) -> bool {
        self.configuration && self.at.span.start == self.at.span.end
    }
}

/// The two packs (FN-8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pack {
    /// `...T`: the positional arguments the fixed parameters leave.
    Positional,
    /// `...{Fields}`: the named ones.
    Named,
}

/// One generic parameter of a declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenericParameter {
    /// Its name.
    pub name: String,
    /// Where the name is written.
    pub at: Location,
    /// What it is declared as.
    pub kind: GenericKind,
    /// Its signature uses this otherwise untyped parameter as a list's
    /// whole size. A read in the body is an `i64` constant (GEN-7, TYPE-10).
    pub inferred_list_size: bool,
    /// GEN-13b: the plain types the `requires` states for the type of this
    /// value parameter, by `type(N) == f64` or `type(N) in {i64, f64}`:
    /// those every such term lists. `None` where none states any.
    pub stated_types: Option<Vec<Type>>,
    /// GEN-1: every occurrence in the signature is a result position.
    pub result_only: bool,
    /// GEN-17a: true for a type pack whose entries can be keyed by name
    /// (`...{As}` or a reflected `fn(...{Ps})`), where negative indices stay
    /// keys instead of counting from the end.
    pub keyed_by_name: bool,
}

/// What a generic parameter is declared as (GEN-13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenericKind {
    /// `T`, where its kind is not settled: nothing in the signature
    /// uses it, its uses disagree, or only a constraint names it.
    Plain,
    /// `T`, used as a type in the signature.
    Type,
    /// `...Ts`: a type pack, with the cardinality written after it
    /// (GEN-10).
    Pack {
        /// The fewest types it holds.
        minimum: u64,
        /// The most; `None` for no limit.
        maximum: Option<u64>,
    },
    /// `const N: i64`: a value, of the type given. A parameter written
    /// plain and used as a value has no declared type.
    Value(Type),
}

/// TYPE-4: two declarations of an inherited field whose types must
/// agree after the struct's forwarded packs are expanded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldAgreement {
    /// The field's name.
    pub name: String,
    /// Each declaration's location and its field type in the child's scope.
    pub fields: [(Location, Type); 2],
}

/// TYPE-4: a type that a parent gives a field, in the parameters of the struct
/// that inherits it, where the struct has the field with another type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldVersion {
    /// The field's name.
    pub name: String,
    /// The type, not known where a pack passed on leaves it open (GEN-10d).
    pub ty: Type,
}

/// How many types a struct application gives a pack, each under its position
/// (GEN-10d, GEN-17a). Their order says nothing of which positions there are,
/// so a pack passed on many times is held once, with how often.
#[derive(Debug, Clone)]
pub struct PackPositions {
    /// The types written out, less those that the struct's other parameters
    /// take from the packs passed on. So it can be below zero. It is wider
    /// than a key and a cardinality (GEN-10), so that no sum of them wraps or
    /// stops at a count that a key can still reach.
    fixed: i128,
    /// Each pack passed on, and how many times.
    passed_on: Vec<(Location, usize)>,
}

/// Two are equal that give as many types whatever the packs hold, in whichever
/// order the packs are passed on.
impl PartialEq for PackPositions {
    fn eq(&self, other: &Self) -> bool {
        // Each pack is listed once, so one list as long that holds every
        // entry of the other has the same entries.
        self.fixed == other.fixed
            && self.passed_on.len() == other.passed_on.len()
            && (self.passed_on.iter()).all(|each| other.passed_on.contains(each))
    }
}

impl Eq for PackPositions {}

impl PackPositions {
    /// `count` types and no pack passed on.
    pub fn known(count: usize) -> Self {
        Self {
            fixed: Self::wide(count),
            passed_on: Vec::new(),
        }
    }

    fn wide(count: usize) -> i128 {
        i128::try_from(count).unwrap_or(i128::MAX)
    }

    /// The positions of `types`, where a pack passed on stands as its
    /// expansion.
    pub fn of(types: &[Type]) -> Self {
        let mut positions = Self::known(0);
        for ty in types {
            match ty {
                Type::Expansion { pack, .. } => positions.pass_on(*pack, 1),
                _ => positions.fixed = positions.fixed.saturating_add(1),
            }
        }
        positions
    }

    /// These without the `count` types that other parameters take (GEN-10d).
    #[must_use]
    pub fn less(mut self, count: usize) -> Self {
        self.fixed = self.fixed.saturating_sub(Self::wide(count));
        self
    }

    fn pass_on(&mut self, pack: Location, times: usize) {
        match self.passed_on.iter_mut().find(|(at, _)| *at == pack) {
            Some((_, held)) => *held = held.saturating_add(times),
            None => self.passed_on.push((pack, times)),
        }
    }

    /// The one pack passed on, once, and how many types there are beside it.
    pub fn single(&self) -> Option<(Location, i128)> {
        match self.passed_on[..] {
            [(pack, 1)] => Some((pack, self.fixed)),
            _ => None,
        }
    }

    /// Whether one of the packs passed on is one that `named` holds of.
    pub fn names_where(&self, named: &dyn Fn(Location) -> bool) -> bool {
        self.passed_on.iter().any(|(pack, _)| named(*pack))
    }

    /// These with what `taken` says of each pack passed on in its place.
    pub fn placed(&self, taken: &dyn Fn(Location) -> Option<Self>) -> Self {
        let mut placed = Self {
            fixed: self.fixed,
            passed_on: Vec::new(),
        };
        for &(pack, times) in &self.passed_on {
            let Some(given) = taken(pack) else {
                placed.pass_on(pack, times);
                continue;
            };
            let fixed = given.fixed.saturating_mul(Self::wide(times));
            placed.fixed = placed.fixed.saturating_add(fixed);
            for (source, each) in given.passed_on {
                placed.pass_on(source, each.saturating_mul(times));
            }
        }
        placed
    }

    /// GEN-17c: whether `key` is one of the positions, where that is told.
    pub fn has(&self, key: &ConstantValue) -> Option<bool> {
        match key {
            ConstantValue::Str(_) => Some(false),
            ConstantValue::Int(position) if *position < 0 => Some(false),
            ConstantValue::Int(position) if i128::from(*position) < self.fixed => Some(true),
            ConstantValue::Int(_) => self.passed_on.is_empty().then_some(false),
            _ => None,
        }
    }
}

impl ConstantValue {
    /// GEN-17c: whether `key` is one of the `positions` that a struct
    /// application gives `pack`: a `bool` where that is told, and otherwise
    /// the test with what is known of it.
    pub fn in_positions(pack: Location, key: ConstantValue, positions: PackPositions) -> Self {
        match positions.has(&key) {
            Some(has) => ConstantValue::Bool(has),
            None => ConstantValue::PackKeyMembership {
                pack,
                key: Box::new(key),
                sequence: Some(Box::new(positions)),
            },
        }
    }
}

/// The generic parameters, parents and fields of a struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructType {
    /// Its generic parameters, in order.
    pub generics: Vec<GenericParameter>,
    /// The parents written after `:`, in order.
    pub parents: Vec<Type>,
    /// Its own members, in order: the parents' fields are not repeated
    /// here.
    pub fields: Vec<Field>,
    /// Every field the struct has, its parents' first and each once:
    /// what a constructor is given and a member access reads. It is
    /// filled in once the structs have been read against one another.
    pub members: Vec<Member>,
    /// The other types that the paths of inheritance give those members, each
    /// once: a member has the type of the last. Without those that no
    /// argument can change.
    pub versions: Vec<FieldVersion>,
    /// Agreements that the deduplicated member slots cannot represent.
    pub field_agreements: Vec<FieldAgreement>,
}

impl StructType {
    /// Which of the `count` arguments of the struct's application its
    /// parameter `slot` takes. An application writes them all (GEN-10c), so
    /// a type pack takes what the parameters on both sides of it leave:
    /// `Tagged<i64, str, 3>` of `<...Ts, const n: i64>` gives `Ts` two.
    /// Empty where the application gives too few, which has been reported.
    pub fn taken(&self, slot: usize, count: usize) -> std::ops::Range<usize> {
        let one = |at: usize| at..at + 1;
        let Some(pack) = self
            .generics
            .iter()
            .position(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            .filter(|pack| *pack <= slot)
        else {
            return if slot < count { one(slot) } else { 0..0 };
        };
        let after = self.generics.len() - pack - 1;
        match count.checked_sub(pack + after) {
            Some(held) if slot == pack => pack..pack + held,
            Some(held) => one(slot + held - 1),
            None => 0..0,
        }
    }

    /// GEN-10d: arguments of one parameter, using the constructor's
    /// split when it retained one. A missing range gives no arguments.
    pub fn taken_in<'a>(
        &self,
        slot: usize,
        arguments: &'a [Argument],
        widths: Option<&[usize]>,
    ) -> &'a [Argument] {
        let Some(widths) = widths else {
            return &arguments[self.taken(slot, arguments.len())];
        };
        if slot >= widths.len() {
            return &[];
        }
        let start: usize = widths[..slot].iter().sum();
        arguments
            .get(start..start + widths[slot])
            .unwrap_or_default()
    }

    /// Ordinary parameters alongside the packs of an inferred application.
    pub fn single_arguments_in<'a>(
        &self,
        arguments: &'a [Argument],
        widths: Option<&[usize]>,
    ) -> Vec<(Location, &'a Argument)> {
        self.generics
            .iter()
            .enumerate()
            .filter(|(_, generic)| !matches!(generic.kind, GenericKind::Pack { .. }))
            .filter_map(|(slot, generic)| {
                Some((generic.at, self.taken_in(slot, arguments, widths).first()?))
            })
            .collect()
    }

    /// Recover an inferred split carried by an instance's positional packs.
    /// A written application has no separately recorded packs.
    pub fn pack_widths(&self, packs: &[crate::hir::TypePackArgument]) -> Option<StructWidths> {
        if packs.is_empty() {
            return None;
        }
        let first = self
            .generics
            .iter()
            .position(|p| matches!(p.kind, GenericKind::Pack { .. }))?;
        let mut counts = vec![1; self.generics.len()];
        for pack in packs {
            *counts.get_mut(pack.parameter)? = pack.types.len();
        }
        Some(StructWidths::inferred(first, counts.into_boxed_slice()))
    }

    /// GEN-10d: locate an argument even when adjacent packs are empty.
    pub fn slot_in(&self, index: usize, count: usize, widths: Option<&[usize]>) -> Option<usize> {
        if let Some(widths) = widths {
            return slot_of(widths, index);
        }
        (0..self.generics.len()).find(|&slot| self.taken(slot, count).contains(&index))
    }

    /// TYPE-18: the parameter and preceding ordinary bindings for a query.
    pub fn query_slot<'a>(
        &self,
        first: &'a [Argument],
        count: usize,
        widths: Option<&[usize]>,
    ) -> (Option<&GenericParameter>, Vec<(Location, &'a Argument)>) {
        let generic = self
            .slot_in(first.len(), count, widths)
            .and_then(|slot| self.generics.get(slot));
        let map = match widths {
            Some(_) => self.single_arguments_in(first, widths),
            None => self.first_arguments(first, count),
        };
        (generic, map)
    }

    /// The parameter that takes the argument at `index` of the `count` of
    /// an application ([`Self::taken`]).
    pub fn taker(&self, index: usize, count: usize) -> Option<&GenericParameter> {
        self.slot_in(index, count, None)
            .map(|slot| &self.generics[slot])
    }

    /// Each parameter that is no pack, with the argument it takes.
    pub fn single_arguments<'a>(&self, arguments: &'a [Argument]) -> Vec<(Location, &'a Argument)> {
        self.first_arguments(arguments, arguments.len())
    }

    /// [`Self::single_arguments`], of the first of the `count` arguments of
    /// an application, those read so far.
    pub fn first_arguments<'a>(
        &self,
        first: &'a [Argument],
        count: usize,
    ) -> Vec<(Location, &'a Argument)> {
        self.generics
            .iter()
            .enumerate()
            .filter(|(_, generic)| !matches!(generic.kind, GenericKind::Pack { .. }))
            .filter_map(|(slot, generic)| {
                let argument = first.get(self.taken(slot, count).next()?)?;
                Some((generic.at, argument))
            })
            .collect()
    }

    /// The arguments of an application with one for each parameter, as a
    /// call holds them. What a pack takes is no one argument, and unknown.
    pub fn slotted<'a>(&self, arguments: &'a [Argument]) -> Cow<'a, [Argument]> {
        self.slotted_in(arguments, None)
    }

    /// Like [`Self::slotted`], retaining an inferred split.
    pub fn slotted_in<'a>(
        &self,
        arguments: &'a [Argument],
        widths: Option<&[usize]>,
    ) -> Cow<'a, [Argument]> {
        if !self
            .generics
            .iter()
            .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        {
            return Cow::Borrowed(arguments);
        }
        self.generics
            .iter()
            .enumerate()
            .map(|(slot, generic)| match generic.kind {
                GenericKind::Pack { .. } => Argument::Type(Type::Unknown),
                _ => self
                    .taken_in(slot, arguments, widths)
                    .first()
                    .cloned()
                    .unwrap_or(Argument::Type(Type::Unknown)),
            })
            .collect()
    }
}

/// A field a struct has: its own, or one from a parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// Its name.
    pub name: String,
    /// Where it is declared.
    pub at: Location,
    /// Its type, in the struct's own generic parameters: a parent's
    /// field has the arguments the struct gives that parent in place.
    pub ty: Type,
    /// True when a construction that omits the field has a default to
    /// take: the field's own, or one a struct on the way down gives it.
    pub has_default: bool,
    /// The field that writes that default (TYPE-5), whose value is in
    /// `Module::defaults`. `None` for a field with no default.
    pub default: Option<FieldRef>,
}

/// A field a struct writes, by where it is: one of the struct's own
/// `fields`, a `name = value` among them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FieldRef {
    /// The position of the struct's module in `Program::modules`.
    pub module: usize,
    /// The position of the struct in that module's `declarations`.
    pub declaration: usize,
    /// The field's position among the struct's own `fields`.
    pub field: usize,
}

/// One member of a struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// Its name.
    pub name: String,
    /// Where the name is written.
    pub at: Location,
    /// Its type; `None` for `name = value`, which overrides the default
    /// of a field a parent declares (TYPE-4).
    pub ty: Option<Type>,
    /// True when it has a default.
    pub has_default: bool,
    /// True when that default is the literal `null`. Only an optional
    /// field may have it: one whose type is nullable, or an
    /// `atomic<...>` of a nullable type (TYPE-4).
    pub null_default: bool,
    /// True when the default is an empty collection literal (TYPE-6, EXPR-9).
    pub empty_default: bool,
    /// Where the default is written.
    pub default_at: Option<Location>,
}

/// The members of an enum (TYPE-7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumType {
    /// Its members, in order.
    pub members: Vec<EnumMember>,
}

/// One member of an enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumMember {
    /// Its name.
    pub name: String,
    /// Where the name is written.
    pub at: Location,
    /// Its number: the one written, or one more than the member before
    /// it, from zero. `None` when it is not known: the number written is
    /// not an integer, or is an expression the analyser does not
    /// evaluate yet.
    pub value: Option<i64>,
}

impl fmt::Display for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.generics.is_empty() {
            f.write_str("<")?;
            comma_separated(f, &self.generics)?;
            f.write_str(">")?;
        }
        let written: Vec<&Parameter> = self
            .parameters
            .iter()
            .filter(|parameter| !parameter.unwritten())
            .collect();
        let configuration_count = written.iter().take_while(|p| p.configuration).count();
        let (configuration, parameters) = written.split_at(configuration_count);
        if !configuration.is_empty() {
            f.write_str("{")?;
            comma_separated(f, configuration)?;
            f.write_str("}")?;
        }
        f.write_str("(")?;
        comma_separated(f, parameters)?;
        f.write_str(")")?;
        match &self.result {
            Some(result) if self.reference => write!(f, " -> ref {result}"),
            Some(result) => write!(f, " -> {result}"),
            None => Ok(()),
        }
    }
}

impl fmt::Display for Parameter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_with_aliases(f, None)
    }
}

impl Parameter {
    fn fmt_with_aliases<'a>(
        &'a self,
        f: &mut fmt::Formatter<'_>,
        alias: TypeAlias<'a>,
    ) -> fmt::Result {
        if self.constant {
            f.write_str("const ")?;
        }
        if self.reference {
            f.write_str("ref ")?;
        }
        write!(f, "{}: ", self.name)?;
        let ty = self.ty.with_aliases(alias);
        match self.pack {
            Some(Pack::Positional) => write!(f, "...{}", ty)?,
            Some(Pack::Named) => write!(f, "...{{{}}}", ty)?,
            None => write!(f, "{}", ty)?,
        }
        if self.has_default {
            // The default's value is for the pass that evaluates
            // constants.
            f.write_str(" = ...")?;
        }
        Ok(())
    }
}

impl fmt::Display for GenericParameter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            GenericKind::Plain | GenericKind::Type => f.write_str(&self.name),
            GenericKind::Pack { minimum, maximum } => {
                write!(f, "...{}", self.name)?;
                match (minimum, maximum) {
                    (0, None) => Ok(()),
                    (minimum, None) => write!(f, "{{{minimum}:*}}"),
                    (minimum, Some(maximum)) if minimum == maximum => write!(f, "{{{minimum}}}"),
                    (minimum, Some(maximum)) => write!(f, "{{{minimum}:{maximum}}}"),
                }
            }
            GenericKind::Value(Type::Unknown | Type::Hole) => write!(f, "const {}", self.name),
            GenericKind::Value(ty) => write!(f, "const {}: {ty}", self.name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_article_uses_an_for_f64_and_nullable_f64() {
        let f64_ty = Type::Scalar(Scalar::F64);
        let i64_ty = Type::Scalar(Scalar::I64);
        let str_ty = Type::Scalar(Scalar::Str);
        assert_eq!(f64_ty.with_article(), "an `f64`");
        assert_eq!(Type::Nullable(Box::new(f64_ty)).with_article(), "an `f64?`");
        assert_eq!(i64_ty.with_article(), "an `i64`");
        assert_eq!(Type::Nullable(Box::new(i64_ty)).with_article(), "an `i64?`");
        assert_eq!(str_ty.with_article(), "a `str`");
        assert_eq!(Type::Nullable(Box::new(str_ty)).with_article(), "a `str?`");
        assert_eq!(Type::Unknown.with_article(), "a `_`");
    }
}
