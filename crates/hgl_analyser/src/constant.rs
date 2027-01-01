//! Compile-time constants: how one is read from source, and how two are
//! compared.
//!
//! A compile-time constant stands where the compiler needs its value
//! before the program runs (GEN-8, UNIT-13): a generic value argument,
//! `Box<2.0>` or `pick<.slow>(x)`; the operand of a `requires`; the
//! default of a generic value parameter, of a parameter or of a field;
//! a `switch` label (CTRL-6); a list's size and a window's (TYPE-10,
//! TYPE-11); a delta's key (TYPE-16); a tuple's index (EXPR-7); an
//! enum's number (TYPE-7). Each of those places reads it here, with
//! [`read`], and holds what it comes to as a
//! [`ConstantValue`]: the value, not how it is written. UNIT-13: "Two
//! compile-time constants are one where those values are the same,
//! however each is written", which [`ConstantValue::same`] asks, and
//! "An equality the program writes, in a `requires` as elsewhere, is the
//! language's `==` (GEN-3)", which [`ConstantValue::equals`] asks.
//!
//! The reader is given the type the constant's place expects. EXPR-5:
//! "An integer literal is an `f64` where one is expected", so `1` given
//! to `const X: f64` is the `f64` one, and is `1.0`. A constant of
//! another type than its place's is a [`Fault::Mismatch`], which the
//! place reports (`type.mismatch`): `IBox<"a">` for `const X: i64`.
//!
//! What it reads, GEN-8's "a literal, an enum member however it is
//! written (TYPE-7), `Zero.nan` or `.nan`, a constant (UNIT-13), a
//! generic value parameter in scope, or a constant expression of
//! those":
//!
//! * every literal, its value read as the lexer reads it;
//! * `.member`, `Enum.member`, `alias::Enum.member`, `Enum(1)` and
//!   `Enum("name")`;
//! * the name of a constant of a module, followed to its value, which
//!   is read as a value of the constant's own type;
//! * the name of a generic value parameter, held as that parameter;
//! * parentheses; `-` and `!`; `+`, `-`, `*`, `/`, `//` and `%` of
//!   numbers as core's numeric contract has them (NUM-1, NUM-3); `+`
//!   and `-` of durations, and a duration times an `i64` (OPS-1); the
//!   sum, difference, negation and scaling of tenors (TEN-2); `+` of two
//!   strings; `==`, `!=` and the order of numbers and durations; `&&`
//!   and `||`;
//! * a list, a tuple and a `set<str>` written out, of constants;
//! * a field of, and an entry at a constant index of, a constant or a
//!   generic value parameter (FN-1), read by [`parts`].
//!
//! The reader reads the body tree (`crate::body`, slice 4 of #1254): it
//! is given an owner and the use of the expression in that owner's body,
//! follows the core edges and reads each node's written form from its
//! origin. #1041 replaces it with an
//! evaluator over typed HIR.
//!
//! What it cannot work out is [`ConstantValue::Unevaluated`]: an
//! operation that overflows, a division by zero, a symbol given
//! configuration, a date moved by a tenor, and a `zoned_datetime`
//! written without its offset, which LEX-12 has the run's provider find
//! ([`left_out`]). That is "not valued": equal to
//! nothing and unequal to nothing. What is no compile-time constant at
//! all, a local or a call, is [`Fault::NotConstant`]. Where a call gives a
//! generic value argument, and in a constant's own expression, [`computed`]
//! follows a call of a value function.

use crate::substitution::Specialization;
use easy_ext::ext;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use hgl_diagnostics::{Category, Diagnostic, Location};
use hgl_lexer::literal::{decode_duration, decode_float, decode_string, decode_tenor};
use hgl_source::FileId;
use hgl_value_rules as rules;

use crate::body::terms::{
    Aggregate, Arm, CoreName, Head, Input, Literal, Match, NameKey, Operand, Predicate, Primitive,
    Role, TermId, TypeConstructor,
};
use crate::body::walk::{self, Edge, own};
use crate::body::{OwnerBody, OwnerId, Term, TokenSite, Use, WrittenForm};
use crate::codes;
use crate::constant_terms::{operators_checked, temporal};
use crate::hir::{BinaryOperator, TypePackArgument, UnaryOperator, Value};
use crate::program::{Binding, DeclarationKind, LocalKind, OperatorRef, Program};
use crate::type_facts::contains_query;
pub(crate) use crate::type_facts::{instant, temporal_type, type_has_instance_query};
use crate::types::{
    Argument, ConstantValue, Detail, EntryOrigin, EnumOf, GenericKind, MemberOf, NamedKind, Scalar,
    Signature, Type,
};
use crate::written_use::OperandUses;

mod computed;
mod configuration;
mod left_out;
mod operator_calls;
mod parts;
mod refusals;
mod scalars;
pub(crate) use computed::{
    computed, computed_default, computed_dictionary, contains_braces, fails_in_part,
    skipped_in_argument,
};
pub(crate) use left_out::LEFT_OUT;
use left_out::{Followed, reads_left_out_offset};
use operator_calls::{declared_result, may_compare};
pub(crate) use parts::{ConstantParts, OutsideTuple, outside_literal_tuple, position};
pub(crate) use refusals::{NoDefault, Refused, Repeated, Unvalued, unknown_reason};
use scalars::{
    displaced_date, divided_duration, float, one_type, rounded_quotient, scaled_duration,
};
pub(crate) use scalars::{negated_or_not, ordered};

// ---- What a reading is given ----

/// What the reader asks of the place a constant is written in.
///
/// `&dyn Fn` is a reference to any function or closure with that
/// signature. Each pass supplies its own generic parameter types.
pub(crate) struct Scope<'s> {
    /// The program.
    pub(crate) program: &'s Program,
    /// The file the constant is written in.
    pub(crate) file: FileId,
    /// The type of a generic value parameter or a pending field name
    /// declared at a place. `None` where the scope has no such constant.
    pub(crate) parameter: &'s dyn Fn(Location) -> Option<Type>,
    /// The arguments already given to the generic parameters of this declaration.
    pub(crate) arguments: &'s [(Location, &'s Argument)],
    /// The resolved type packs of this instance, by declaration (GEN-17).
    pub(crate) type_packs: &'s [(Location, &'s TypePackArgument)],
    /// The parameters of a `T?` that are read as a T where one is expected:
    /// those of a call's own that it gives no null (ERR-12).
    pub(crate) present: &'s [Location],
    /// The constants of modules followed so far.
    pub(crate) constants: &'s Constants,
}

/// The static result of checking a cold `type(e)` query (TYPE-18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum QueryType {
    /// The operand checked cleanly with this type.
    Resolved(Type),
    /// Checking the operand emitted a diagnostic (ERR-9).
    Reported,
    /// The ordinary reader deferred selecting an operator until instantiation.
    InstanceDependent(Vec<(Location, Argument)>),
    /// Checking the operand emitted no error, yet produced no resolved type.
    Unresolved,
}

pub(crate) use crate::program_tables::{
    CompareConstants, Comparison, ComparisonSelection, ComparisonSelections,
};

/// What following the constants of modules keeps (UNIT-13: "The
/// constant has that one value wherever it is read").
#[derive(Default)]
pub(crate) struct Constants {
    /// TST-1, UNIT-14: a projection without a caller cannot select equality.
    defer_comparisons: bool,
    /// True during `read`, before declaration details, struct fields and
    /// body locals exist: `type(e)` queries defer to a later pass (TYPE-18).
    defer_type_queries: bool,
    /// TYPE-5, UNIT-13: keyed struct literals folded before HIR exists.
    /// A computed argument shares the record with its enclosing reader.
    pub(crate) folded_structs: Rc<RefCell<HashSet<Location>>>,
    /// Set where a call of a value function is followed ([`computed`]).
    followed: Option<computed::Calls>,
    /// Set while the operands of a read are judged for a failure
    /// ([`computed::or_failed`]), which goes down to each by itself. A read
    /// inside one then judges no more, so that nesting is not read over and
    /// over, but where it is in the body of a function that one calls.
    judging: Option<computed::Judging>,
    /// Types already checked in the enclosing lexical reading (TYPE-18).
    types: RefCell<HashMap<Location, QueryType>>,
    /// The constants being worked out, so that one whose value depends
    /// on itself, which is reported as that (`constant.cycle`), ends
    /// here.
    following: RefCell<Vec<(usize, usize)>>,
    /// The values worked out, by module and declaration. A constant many
    /// others name is read once.
    known: RefCell<HashMap<(usize, usize), Result<Typed, Fault>>>,
    /// The fields and entries of constants worked out, by the owner and
    /// the use of each read ([`parts`]).
    parts: RefCell<HashMap<(OwnerId, Use), Result<Typed, Fault>>>,
    /// The reads of parts being worked out that name what an instance or a
    /// constructor gives, which `parts` does not keep.
    open_parts: RefCell<Vec<(OwnerId, Use)>>,
    /// The constant that each one which only names another comes down to.
    first_names: RefCell<HashMap<(usize, usize), (usize, usize)>>,
    /// The octets of the `str` constants that a `bytes` is made of, shared by
    /// all that are made of one.
    texts: RefCell<HashMap<(usize, usize), crate::octets::Octets>>,
    /// How many of those reads are being worked out inside one another.
    depth: Cell<usize>,
    /// The constants that value functions compute, with their values, shared
    /// by the readings made to work one out ([`computed`]).
    settled: Rc<RefCell<HashMap<(usize, usize), Typed>>>,
    /// Which constants read a `zoned_datetime` with no offset (LEX-12).
    left_out: RefCell<Followed>,
    /// Where asked for, the brackets read for the place of a set or a
    /// dictionary, each with its owner and that type ([`bracket_warnings`]).
    brackets: Option<RefCell<Vec<(OwnerId, Use, Type)>>>,
}

impl Constants {
    /// Read projections that have no candidate view without choosing a
    /// structural comparison for an unknown caller (TST-1, UNIT-14).
    pub(crate) fn unscoped() -> Self {
        Self {
            defer_comparisons: true,
            ..Self::default()
        }
    }

    /// A cache for the early `read` pass that defers `type(e)` queries until
    /// signatures, struct fields, and body locals are available (TYPE-18).
    pub(crate) fn deferred() -> Self {
        Self {
            defer_type_queries: true,
            ..Self::default()
        }
    }

    /// What reads a declaration that sees the candidates of `view`, for a
    /// reader that sees others: nothing worked out yet, the same record of
    /// folded struct literals, and the types checked so far. `None` where the
    /// reader sees those already.
    pub(crate) fn apart_in(&self, view: Option<crate::TestCandidateScope>) -> Option<Self> {
        if self.left_out.borrow().view() == view {
            return None;
        }
        let apart = Self {
            defer_type_queries: self.defer_type_queries,
            folded_structs: self.folded_structs.clone(),
            types: self.types.clone(),
            ..Self::default()
        };
        apart.see(view);
        Some(apart)
    }

    /// GEN-2d.8, TST-1: what reads a default that the declaration at `owner`
    /// writes for a generic parameter, where that is a struct which sees other
    /// candidates than this reader does. `None` where this one reads it.
    pub(crate) fn of_default(&self, program: &Program, owner: OwnerId) -> Option<Self> {
        let module = program.module_of(owner)?;
        // Code in the ordinary view names no declaration of a test.
        if self.left_out.borrow().view().is_none() && !module.application {
            return None;
        }
        let declaration = (module.declarations.iter()).find(|one| one.owner == Some(owner))?;
        if declaration.kind != DeclarationKind::Struct {
            return None;
        }
        let view = crate::TestCandidateScope::of(program, module, declaration.test_only);
        self.apart_in(view)
    }

    /// Reads on as a call that sees the candidates of `view` does (TST-1,
    /// UNIT-14). What a constant is computed from may differ in another view,
    /// so what was worked out in the last one is dropped.
    pub(crate) fn see(&self, view: Option<crate::TestCandidateScope>) {
        if self.left_out.borrow().view() == view {
            return;
        }
        self.known.borrow_mut().clear();
        self.parts.borrow_mut().clear();
        self.settled.borrow_mut().clear();
        *self.left_out.borrow_mut() = Followed::in_view(view);
    }

    /// LEX-12: whether the expression at `used` reads a `zoned_datetime`
    /// literal with no offset, itself or through what it names.
    pub(crate) fn reads_left_out(&self, program: &Program, used: (OwnerId, Use)) -> bool {
        self.reads_left_out_short_of(program, used, &[])
    }

    /// [`Constants::reads_left_out`], short of the terms `short_of` in it.
    pub(crate) fn reads_left_out_short_of(
        &self,
        program: &Program,
        used: (OwnerId, Use),
        short_of: &[TermId],
    ) -> bool {
        reads_left_out_offset(program, used, short_of, &self.left_out.borrow())
    }

    /// Keep a type query's checked operand type without its value or effects,
    /// returning any earlier entry so speculative rollbacks restore it.
    pub(crate) fn remember_type(&self, at: Location, ty: QueryType) -> Option<QueryType> {
        self.types.borrow_mut().insert(at, ty)
    }

    /// Remove a speculative type query entry after rolling back a trial read.
    pub(crate) fn remove_type(&self, at: Location) {
        self.types.borrow_mut().remove(&at);
    }

    /// Look up a type query already checked in this reading.
    pub(crate) fn remembered_type(&self, at: Location) -> Option<QueryType> {
        self.types.borrow().get(&at).cloned()
    }
}

// ---- What a reading gives ----

/// Why a constant has no value for its place.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Fault {
    /// It is no compile-time constant (GEN-8: "Any other rejects"): it
    /// reads a local, a parameter, a field, or calls a function.
    NotConstant,
    /// It is a value of another type than its place expects (EXPR-5):
    /// this one, or `null` where the type has no `?` (TYPE-14).
    Mismatch(Option<Box<Type>>),
    /// It names a member its enum does not have (TYPE-7): what it names,
    /// for the message: `` `fast` ``, `` named `fast` `` or `numbered 7`.
    NoMember(String),
    /// It is `.member` where no enum is expected (TYPE-7: "With no enum
    /// type expected, `.member` rejects").
    NoEnum,
    /// NUM-12: an integer division has a floating-only zero policy.
    /// The location is the operator symbol (GEN-5).
    IntegerZeroPolicy(Location),
    /// A member of a written set, or a key of a written dictionary, is
    /// the same constant as one before it (EXPR-9).
    Duplicate {
        kind: Keyed,
        first: Location,
        again: Location,
    },
    /// Something in it has been reported already: a name nothing binds,
    /// a literal the lexer rejected, a constant in a cycle (ERR-9).
    Reported,
    /// It is a module's constant whose evaluation fails ([`fails`]),
    /// which is reported where it is declared (`constant.failure`) and
    /// says nothing more where it is read (ERR-9).
    Failed,
}

/// A constant as it was read, before it is held to its place's type.
#[derive(Debug, Clone)]
pub(crate) struct Typed {
    /// What it comes to.
    pub(crate) value: ConstantValue,
    /// Its type; `None` where that is not known.
    ty: Option<Type>,
    /// How its place may still give it a type.
    open: Open,
    /// Of a list or a tuple read with no type expected of its elements:
    /// each element as it was read, for its place to give a type later.
    pub(crate) parts: Vec<Typed>,
    /// Of a member or an entry of braces: where it, or its key, is
    /// written, for the report of one that repeats it (EXPR-9).
    place: Option<EntryOrigin>,
    /// True where its evaluation fails ([`fails`]): it has no value, and
    /// a constant a module declares with it is a required-constant
    /// failure (UNIT-13).
    failed: bool,
    /// LEX-12: evaluation reached a zone lookup. An uncomputed value alone
    /// cannot tell this from an operation the reader does not fold.
    needs_offset: bool,
    /// Known bad operands, as distinct from an operator whose candidate
    /// cannot yet be selected when numbering enums (TYPE-7).
    pub(crate) invalid_operands: bool,
    /// Whether an operand in it is of a type that its operator does not take,
    /// in an element of a list or a tuple too: EXPR-6 skips an evaluation, and
    /// no check of a type.
    mistyped: bool,
    /// GEN-8: the constant this is read from where its value goes by the name
    /// of another: `M` of `const M: Box<i64>? = F`, which is held as `F`.
    alias: Option<(usize, usize)>,
}

/// How a constant read with no type expected may still take its
/// place's.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Open {
    /// It has its type.
    No,
    /// An integer written with literals alone, `2` or `1 + 1`: an `f64`
    /// where one is expected (EXPR-5).
    Integer,
    /// `.member`: a member of the enum its place expects (TYPE-7).
    Member,
    /// Brackets where a dictionary is expected, which the reading of a
    /// declaration holds as they read until EXPR-9 leaves brackets to
    /// lists (#4064).
    Brackets,
}

/// TYPE-14: after substitution a lifted nullable may turn out to be
/// absent. Only a nullable held whole can have a null inside the box.
pub(crate) fn box_value(ty: Box<Type>, value: ConstantValue, lifted: bool) -> ConstantValue {
    if *ty == Type::Scalar(Scalar::Any)
        || matches!(
            value,
            ConstantValue::Unknown
                | ConstantValue::Unevaluated
                | ConstantValue::Boxed(..)
                | ConstantValue::BoxRead(..)
        )
        || matches!(value, ConstantValue::Null) && !matches!(*ty, Type::Nullable(_))
    {
        return value;
    }
    // TYPE-14: only an unresolved lift can still yield an absent box.
    // A substitution can supply a known literal or a non-nullable name.
    let lifted = lifted
        && match &value {
            ConstantValue::Named { nullable, .. } => *nullable,
            ConstantValue::Entry(_, _, source) | ConstantValue::Field(_, _, source) => {
                source.nullable
            }
            ConstantValue::Parameter { .. } | ConstantValue::Choice(..) => true,
            _ => false,
        };
    ConstantValue::Boxed(ty, Box::new(value), lifted)
}

impl Typed {
    /// Its type, where that is known.
    pub(crate) fn ty(&self) -> Option<&Type> {
        self.ty.as_ref()
    }

    /// TYPE-8, GEN-5k: only an optional destination lifts the payload
    /// out of a nullable. A value already boxed keeps its original type.
    fn boxed(mut self, optional: bool) -> Self {
        if !self.is_box()
            && let Some(ty) = &self.ty
        {
            let payload = if optional { non_null(ty) } else { ty };
            let lifted = optional && matches!(ty, Type::Nullable(_));
            self.value = box_value(Box::new(payload.clone()), self.value, lifted);
        }
        self
    }

    /// TYPE-8, EXPR-7: the declared type of a projection or parameter
    /// determines its read before the other operand supplies any context.
    fn comparison_operand(mut self, optional: bool) -> Self {
        if let Some(ty) = &self.ty
            && ty.is_any_box()
        {
            self.value = box_read(!matches!(ty, Type::Nullable(_)), self.value);
            self
        } else {
            self.boxed(optional)
        }
    }

    /// GEN-3c, TYPE-8: a requirement compares the result of the unhinted
    /// expression with its generic subject. Only a box changes the read.
    pub(crate) fn tested_against(self, subject: &Type) -> Option<ConstantValue> {
        if self.unresolved_box_choice() {
            return None;
        }
        if subject.is_any_box() || self.is_box() {
            return Some(
                self.comparison_operand(matches!(subject, Type::Nullable(_)))
                    .value,
            );
        }
        Some(self.value)
    }

    fn is_box(&self) -> bool {
        matches!(
            self.value,
            ConstantValue::Boxed(..) | ConstantValue::BoxRead(..)
        ) || self.ty().map(non_null) == Some(&Type::Scalar(Scalar::Any))
    }

    /// GEN-8, CTRL-10: only arms that can return a box contribute a
    /// payload type. Keep failed arms in the choice for GEN-7l.
    fn unresolved_box_choice(&self) -> bool {
        fn payload(value: &ConstantValue) -> Option<&Type> {
            match value {
                ConstantValue::Boxed(ty, _, false) => Some(ty),
                ConstantValue::Choice(parts) => {
                    let mut arms = parts[1..].iter().filter(|arm| !computed::is_failure(arm));
                    let ty = payload(arms.next()?)?;
                    arms.all(|arm| payload(arm) == Some(ty)).then_some(ty)
                }
                _ => None,
            }
        }
        self.is_box()
            && matches!(self.value, ConstantValue::Choice(_))
            && payload(&self.value).is_none()
    }

    /// ERR-12: the implicit read fails here. Only a reference to an
    /// already failed declaration should suppress a report (ERR-9).
    fn read_at(mut self, expected: Option<&Type>) -> Self {
        if expected == Some(&Type::Scalar(Scalar::Any))
            && self.is_box()
            && matches!(self.ty, Some(Type::Nullable(_)))
            && (matches!(self.value, ConstantValue::Null) || self.unresolved_box_choice())
        {
            self.failed = matches!(self.value, ConstantValue::Null);
            self.value = ConstantValue::Unevaluated;
        }
        self
    }

    /// True for a known evaluation failure (ERR-9).
    pub(crate) fn evaluation_failed(&self) -> bool {
        self.failed
    }

    /// True when an unevaluated or symbolic operator expression whose
    /// constant-pass type differs from `expected` should be resolved by
    /// operator selection in `expected` context.
    pub(crate) fn defers_to_expected_operator(&self, expected: Option<&Type>) -> bool {
        expected.is_some_and(|exp| {
            self.ty.as_ref() != Some(exp)
                && matches!(
                    self.value,
                    ConstantValue::Unevaluated
                        | ConstantValue::Binary(..)
                        | ConstantValue::Unary(..)
                )
        })
    }

    /// A constant that already has the type of its declaring place.
    pub(crate) fn of(value: ConstantValue, ty: Option<Type>) -> Typed {
        Typed {
            needs_offset: matches!(
                value,
                ConstantValue::Named {
                    offset_left_out: true,
                    ..
                }
            ),
            value,
            ty,
            open: Open::No,
            parts: Vec::new(),
            place: None,
            failed: false,
            invalid_operands: false,
            mistyped: false,
            alias: None,
        }
    }

    /// GEN-8, EXPR-5: record on the name that this value goes by the constant
    /// it was written as, for the check against that one's declared type once
    /// the types are read.
    pub(crate) fn keeping_alias(mut self) -> Self {
        if let ConstantValue::Named { alias, .. } = &mut self.value {
            *alias = self.alias.map(Box::new);
        }
        self
    }

    fn scalar(value: ConstantValue, scalar: Scalar) -> Typed {
        Typed::of(value, Some(Type::Scalar(scalar)))
    }

    fn unevaluated(ty: Option<Type>) -> Typed {
        Typed::of(ConstantValue::Unevaluated, ty)
    }

    fn invalid_operation() -> Typed {
        Typed {
            invalid_operands: true,
            mistyped: true,
            ..Typed::unevaluated(None)
        }
    }
}

impl Fault {
    /// How a place reports this fault, where a report is due: for a
    /// constant given `place`, described as `` `X` of `Box` ``, which
    /// expects `expected`. `None` for what is no constant, which each
    /// place says in its own words, and for what has been reported.
    pub(crate) fn report(&self, at: Location, place: &str, expected: &Type) -> Option<Diagnostic> {
        Some(match self {
            Fault::Mismatch(found) => {
                let found = match found {
                    Some(found) => described_type(found),
                    None => "`null`".to_string(),
                };
                crate::error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    at,
                    format!("this is {found}, and {place} is `{expected}`"),
                    "EXPR-5",
                )
            }
            Fault::NoMember(what) => crate::error(
                Category::Name,
                codes::MEMBER_UNKNOWN,
                at,
                format!("`{expected}` has no member {what}"),
                "TYPE-7",
            ),
            Fault::NoEnum => crate::error(
                Category::Type,
                codes::ENUM_CONTEXT,
                at,
                format!(
                    "`.member` names a member of the enum its place expects, and {place} is `{expected}`"
                ),
                "TYPE-7",
            ),
            Fault::IntegerZeroPolicy(symbol) => crate::error(
                Category::Operator,
                codes::OPERATOR_NO_CANDIDATE,
                *symbol,
                "integer division admits only `.fail` or `.error` for `zero`".to_string(),
                "OPS-1",
            ),
            Fault::Duplicate { kind, first, again } => return Some(kind.report(*first, *again)),
            Fault::NotConstant | Fault::Reported | Fault::Failed => return None,
        })
    }
}

/// What EXPR-9 lets no two entries of a written collection share.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Keyed {
    /// A member of a set.
    Member,
    /// A key of a dictionary.
    Key,
}

impl Keyed {
    /// The report of a repeated member or key at `again`, the first one
    /// written at `first` (EXPR-9).
    pub(crate) fn report(self, first: Location, again: Location) -> Diagnostic {
        let (code, message) = match self {
            Self::Member => (
                codes::SET_DUPLICATE_MEMBER,
                "this member of the set is the same constant as an earlier member",
            ),
            Self::Key => (
                codes::DICT_DUPLICATE_KEY,
                "this dictionary key is the same constant as an earlier key",
            ),
        };
        crate::error(Category::Type, code, again, message.to_string(), "EXPR-9")
            .with_related(first, "first written here")
    }

    /// What no two of the collection are the same in: the whole of a
    /// member, and the key of an entry, a tuple of its key and its value.
    fn of(self, part: &ConstantValue) -> &ConstantValue {
        match (self, part) {
            (Self::Key, ConstantValue::Tuple(sides)) => sides.first().unwrap_or(part),
            _ => part,
        }
    }

    /// The first of `parts` that repeats one before it, after that one.
    fn repeated(self, parts: &[ConstantValue], origins: &[EntryOrigin]) -> Option<(usize, usize)> {
        let mut written = Written::default();
        // EXPR-9: only written constants can conflict. A local entry
        // between two constants does not hide their duplicate.
        let mut parts = parts
            .iter()
            .enumerate()
            .filter(|(i, _)| origins.get(*i).is_none_or(|origin| !origin.local));
        parts.find_map(|(at, part)| Some((written.repeats(None, self.of(part), at)?, at)))
    }

    /// Recheck after fitting or substitution, when more keys may be known.
    fn told_apart(
        self,
        parts: Vec<ConstantValue>,
        written: Vec<EntryOrigin>,
        of: Option<&Type>,
    ) -> ConstantValue {
        if self.repeated(&parts, &written).is_some() {
            return ConstantValue::Unevaluated;
        }
        self.collection(parts, written, of)
    }

    /// The collection of `parts`, each paired with its origin in
    /// `written`. The element type identifies even an empty string set.
    fn collection(
        self,
        parts: Vec<ConstantValue>,
        written: Vec<EntryOrigin>,
        of: Option<&Type>,
    ) -> ConstantValue {
        // EXPR-2, ERR-9, GEN-7l: retain every pending evaluation,
        // even when a later key already shadows it. Substitution and
        // late field reads come back here with the resolved entries.
        let (parts, written) = if written.iter().any(|origin| origin.local)
            && parts.len() == written.len()
            && !parts.iter().any(ConstantValue::evaluation_pending)
        {
            // EXPR-9: the stored order is canonical. Visit the last
            // written entry first to keep its value for each key.
            let mut entries: Vec<_> = parts.into_iter().zip(written).collect();
            entries.sort_by_key(|(_, origin)| std::cmp::Reverse(origin.at.span.start));
            let mut seen = Written::default();
            entries
                .into_iter()
                .filter(|(part, _)| seen.repeats(None, self.of(part), ()).is_none())
                .unzip()
        } else {
            (parts, written)
        };
        match self {
            Self::Key => ConstantValue::dictionary_with_origins(parts, written),
            Self::Member if parts.is_empty() && of == Some(&Type::Scalar(Scalar::Str)) => {
                ConstantValue::StringSet(BTreeSet::new())
            }
            Self::Member => ConstantValue::set_with_origins(parts, written),
        }
    }
}

/// The members or keys of one written collection read so far, and where
/// each is first written (EXPR-9, EXPR-22): its place in the source, or
/// among them.
pub(crate) struct Written<At> {
    /// By the type before fitting, if needed, and the constant's text ([`ConstantValue::key`]).
    known: HashMap<(Option<String>, String), At>,
    /// Those that name a generic parameter, which have no text.
    symbolic: Vec<(Option<String>, ConstantValue, At)>,
}

impl<At> Default for Written<At> {
    fn default() -> Self {
        Self {
            known: HashMap::new(),
            symbolic: Vec::new(),
        }
    }
}

impl<At: Copy> Written<At> {
    /// Adds `value`, written at `at`: where the same constant was first
    /// written, if it was. Until fitting, keep distinct source types
    /// apart. After fitting the value includes its box type (TYPE-8).
    pub(crate) fn repeats(
        &mut self,
        contained: Option<String>,
        value: &ConstantValue,
        at: At,
    ) -> Option<At> {
        if let Some(key) = value.key() {
            return match self.known.entry((contained, key)) {
                Entry::Occupied(entry) => Some(*entry.get()),
                Entry::Vacant(entry) => {
                    entry.insert(at);
                    None
                }
            };
        }
        let mut symbolic = self.symbolic.iter();
        let first = symbolic
            .find(|(ty, old, _)| *ty == contained && old.same(value) == Some(true))
            .map(|(_, _, first)| *first);
        // One not even known to equal itself can repeat nothing.
        if first.is_none() && value.same(value) == Some(true) {
            self.symbolic.push((contained, value.clone(), at));
        }
        first
    }
}

/// What a constant read as `read` is, for a message: `an \`i64\``,
/// `` `null` ``, `the enum member \`.fast\``.
pub(crate) fn described(read: &Typed) -> String {
    match (&read.value, read.open, &read.ty) {
        (ConstantValue::Null, _, _) => "`null`".to_string(),
        (ConstantValue::Member(member), Open::Member, _) => {
            format!("the enum member `.{}`", member.name)
        }
        (_, _, Some(ty)) => described_type(ty),
        _ => "a constant".to_string(),
    }
}

/// A value of type `ty`, for a message: `an \`i64\``, `a \`str\``.
pub(crate) fn described_type(ty: &Type) -> String {
    // A list or a tuple whose elements' types are not known is told by
    // its shape.
    match ty {
        Type::List { element, .. } if partly_unknown(element) => return "a list".to_string(),
        Type::Tuple(elements) if elements.iter().any(partly_unknown) => {
            return "a tuple".to_string();
        }
        Type::Set(element) if partly_unknown(element) => return "a set".to_string(),
        Type::Dict { key, value } if partly_unknown(key) || partly_unknown(value) => {
            return "a dictionary".to_string();
        }
        _ => {}
    }
    let text = ty.to_string();
    let vowel = matches!(ty, Type::Scalar(Scalar::I64 | Scalar::F64 | Scalar::Any));
    format!("{} `{text}`", if vowel { "an" } else { "a" })
}

/// A constant's kind in words, for a message: `a float`, `a string`.
pub(crate) fn kind_of(value: &ConstantValue, ty: &Type) -> String {
    match ty {
        Type::Scalar(scalar) => match scalar {
            Scalar::I64 => "an integer".to_string(),
            Scalar::F64 => "a float".to_string(),
            Scalar::Str => "a string".to_string(),
            Scalar::Bool => "a bool".to_string(),
            Scalar::Duration => "a duration".to_string(),
            Scalar::Tenor => "a tenor".to_string(),
            Scalar::Date
            | Scalar::Time
            | Scalar::Datetime
            | Scalar::CivilDatetime
            | Scalar::Timezone
            | Scalar::ZonedDatetime
            | Scalar::ZonedTime => "a date or time".to_string(),
            other => format!("a `{}`", other.as_str()),
        },
        Type::Named {
            kind: NamedKind::Enum,
            ..
        } => "a member of an enum".to_string(),
        _ if matches!(value, ConstantValue::Null) => "null".to_string(),
        other => described_type(other),
    }
}

/// True for a type with a part not known: `list<_>`, `(i64, _)`.
fn partly_unknown(ty: &Type) -> bool {
    match ty {
        Type::Unknown | Type::Hole => true,
        Type::List { element, .. } => partly_unknown(element),
        Type::Tuple(elements) => elements.iter().any(partly_unknown),
        _ => false,
    }
}

// ---- Reading ----

/// A constant expression as written: the use `used` of the body of
/// `owner` (body-tree design, rule 4). The reader follows its core
/// edges and reads its origins; it reads no syntax tree.
#[derive(Clone, Copy)]
struct At<'b> {
    /// The owner whose body holds the expression.
    owner: OwnerId,
    /// That body.
    body: &'b OwnerBody,
    /// The expression.
    used: Use,
}

impl<'b> At<'b> {
    /// Another use of the same body.
    fn to(self, used: Use) -> At<'b> {
        At { used, ..self }
    }

    /// The origin of the node the use was made at, through a
    /// `Recovered` gap.
    fn origin(self) -> &'b crate::body::origin::Origin {
        self.body.origin(own(self.body, self.used).at)
    }

    /// The term of the use.
    fn term(self) -> &'b Term {
        self.body.term(self.used.term)
    }

    /// The node's written form.
    fn form(self) -> WrittenForm {
        self.origin().form
    }

    /// The location of the node the use was made at, in `file`.
    fn location(self, file: FileId) -> Location {
        Location::new(file, self.origin().span)
    }

    /// The use with any `Recovered` gap around it taken off.
    fn own(self) -> At<'b> {
        self.to(own(self.body, self.used))
    }

    /// True for a child the parser found missing: an empty gap at an
    /// insertion site, where the parser's tree has no node.
    fn missing(self) -> bool {
        self.body.origin(self.used.at).form == WrittenForm::Missing
    }
}

/// The body of `owner`, from the program's store.
fn body_of(program: &Program, owner: OwnerId) -> Option<&OwnerBody> {
    program
        .body_tree
        .owners
        .get(owner.index())
        .map(AsRef::as_ref)
}

/// The written expression `used` of `owner`, or `Reported` where the
/// program has no store (it has been built for every analysis).
fn at(program: &Program, (owner, used): (OwnerId, Use)) -> Result<At<'_>, Fault> {
    let body = body_of(program, owner).ok_or(Fault::Reported)?;
    Ok(At { owner, body, used })
}

/// What the constant expression `used`, written in `owner`, comes to as
/// a value of `expected`, the type its place expects. `None` where that
/// type is not known: the constant is then held as it reads, `1` as an
/// `i64`.
pub(crate) fn read(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
) -> Result<ConstantValue, Fault> {
    let read = typed(used, expected, scope)?;
    fit(read, expected, scope.program)
}

/// [`read`] with nothing yet held to the place: what [`fit`] gives a
/// type later, once the place's type is known. A call's arguments are
/// read so before its candidate is selected (GEN-6).
pub(crate) fn typed(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
) -> Result<Typed, Fault> {
    let expected = expected.filter(|expected| !unknown(expected));
    let read = placed_value(at(scope.program, used)?, expected, scope)?;
    Ok(selected_in(read, scope))
}

/// EXPR-9: find literals by their aggregate term, including inside call arguments.
fn contains_aggregate(body: &OwnerBody, root: Use, wanted: Aggregate) -> bool {
    walk::reached(body, [root]).into_iter().any(|part| {
        matches!(
            body.term(part.term),
            Term::Apply {
                head: Head::Primitive(Primitive::Aggregate(kind)),
                ..
            } if *kind == wanted
        )
    })
}

/// EXPR-9: the warning for each set and dictionary that the constant `used`
/// writes in brackets, read as a value of `expected`, the type its place
/// expects. What a constant that it names writes is that one's own. They are
/// read apart, in a cache of their own, so that each is met.
pub(crate) fn bracket_warnings(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
) -> Vec<Diagnostic> {
    let mut found = Vec::new();
    let store = &scope.program.body_tree;
    let body = store.owner(used.0);
    if !contains_aggregate(body, used.1, Aggregate::Sequence) {
        return found;
    }
    let constants = Constants {
        defer_type_queries: scope.constants.defer_type_queries,
        brackets: Some(RefCell::default()),
        ..Constants::default()
    };
    let apart = Scope {
        constants: &constants,
        ..*scope
    };
    // What is wrong with the constant is its own reading's to say.
    let _ = typed(used, expected, &apart);
    // The reading follows a part of a constant into the owners that write it,
    // a struct's field default among them: those have their own warnings.
    let met = constants.brackets.into_iter().flat_map(RefCell::into_inner);
    for (_, literal, ty) in met.filter(|(owner, ..)| *owner == used.0) {
        let literal = scope.program.operand_use(used.0, literal);
        crate::brackets::warn_within(literal, &ty, &mut found);
    }
    found
}

/// Apply ERR-12 at the destination. Inside parentheses, `value` uses
/// the non-null type as a hint even when the destination is optional.
fn placed_value(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    value(at, expected, scope).map(|read| read.read_at(expected))
}

/// `read` as a value of `expected`, the type its place expects
/// (EXPR-5). `None` where that is not known.
pub(crate) fn fit(
    read: Typed,
    expected: Option<&Type>,
    program: &Program,
) -> Result<ConstantValue, Fault> {
    // TYPE-7: "With no enum type expected, `.member` rejects": `any` is
    // no enum's type, nor gives one to a list's or a tuple's elements.
    if expected == Some(&Type::Scalar(Scalar::Any))
        && (read.open == Open::Member || implies(&read.value))
    {
        return Err(Fault::NoEnum);
    }
    let Some(expected) = expected.filter(|expected| !unknown(expected)) else {
        return Ok(read.value);
    };
    // TYPE-8, ERR-12: a typed nullable is itself a value to box.
    // Only an optional box needs a payload read at this destination.
    if *expected == Type::Scalar(Scalar::Any) {
        if matches!(read.value, ConstantValue::Null) && read.ty.is_none() {
            return Err(Fault::Mismatch(None));
        }
        let read = read.read_at(Some(expected));
        // ERR-12, GEN-8: record the read where any? enters any. A later
        // parameter may accept any? again without seeing this boundary.
        if matches!(&read.ty, Some(Type::Nullable(inner)) if **inner == *expected) {
            return Ok(box_read(true, read.value));
        }
        return Ok(read.boxed(false).value);
    }
    // EXPR-5: even a box containing a null cannot narrow to a
    // concrete nullable. Check the declared type before the value.
    if let Some(ty) = &read.ty
        && non_null(ty) == &Type::Scalar(Scalar::Any)
        && !fits(ty, expected)
    {
        return Err(Fault::Mismatch(Some(Box::new(ty.clone()))));
    }
    // TYPE-14: "`T?` denotes an ordinary value that is either a T or
    // null."
    if let Type::Nullable(inner) = expected {
        if matches!(read.value, ConstantValue::Null) {
            return Ok(ConstantValue::Null);
        }
        if **inner == Type::Scalar(Scalar::Any) && matches!(read.ty, Some(Type::Nullable(_))) {
            return Ok(read.boxed(true).value);
        }
        // One whose own type is nullable, a constant `const A: i64? = 1`
        // or a parameter of a `T?`, is held to the whole type: it is a
        // `T?` that is no null, and no `T`.
        if let Some(ty @ Type::Nullable(_)) = &read.ty {
            // TYPE-10: a present nullable still has actual list lengths.
            sizes_hold(&read.value, expected, program)?;
            return if fits(ty, expected) || parts::inherits(non_null(ty), non_null(inner), program)
            {
                Ok(read.value)
            } else {
                Err(Fault::Mismatch(Some(Box::new(ty.clone()))))
            };
        }
        return fit(read, Some(inner), program);
    }
    match (&read.value, read.open) {
        // "It does not make null an admitted value of unqualified T."
        (ConstantValue::Null, _) => return Err(Fault::Mismatch(None)),
        (ConstantValue::Member(member), Open::Member) => {
            return match enum_place(expected) {
                Some(of) => member_named(program, of, &member.name),
                None => Err(Fault::NoEnum),
            };
        }
        // EXPR-5: "An integer literal is an `f64` where one is
        // expected." So is one made of literals alone, `1 + 1`, read
        // where no type was known (GEN-5: core's arithmetic selects the
        // `f64` candidate for the requested output).
        (ConstantValue::Int(value), Open::Integer) if is_float(expected) => {
            // `as` converts an integer to the nearest `f64`.
            return Ok(ConstantValue::Float(*value as f64));
        }
        _ => {}
    }
    // A list or a tuple read before its place's type was known: each
    // element is given its type now, as it would have been as it was
    // read (EXPR-5): `[1]` given to a `list<f64>` is `[1.0]`.
    let read = match (&read.value, expected) {
        (ConstantValue::List(values), Type::List { element, .. })
            if !read.parts.is_empty() && read.parts.len() == values.len() =>
        {
            let values = read
                .parts
                .into_iter()
                .map(|part| fit(part, Some(element), program))
                .collect::<Result<Vec<ConstantValue>, Fault>>()?;
            Typed::of(ConstantValue::List(values), Some(expected.clone()))
        }
        (ConstantValue::Tuple(values), Type::Tuple(elements))
            if !read.parts.is_empty()
                && read.parts.len() == values.len()
                && elements.len() == values.len() =>
        {
            let values = read
                .parts
                .into_iter()
                .zip(elements)
                .map(|(part, element)| fit(part, Some(element), program))
                .collect::<Result<Vec<ConstantValue>, Fault>>()?;
            return Ok(ConstantValue::Tuple(values));
        }
        (ConstantValue::List(_), Type::Dict { .. }) if read.open == Open::Brackets => {
            return Ok(read.value);
        }
        // A sequence read without a set or dictionary type cannot give
        // a value of that type afterwards (`sequence`).
        // A typed slot already fixes the container, even for an empty list.
        (ConstantValue::List(_), Type::Set(_) | Type::Dict { .. }) if read.ty.is_none() => {
            return Ok(ConstantValue::Unevaluated);
        }
        // Braces read before their place's type was known, as a list is.
        (_, Type::Set(element))
            if !read.parts.is_empty() && matches!(read.ty, Some(Type::Set(_))) =>
        {
            let value = refitted(read.parts, Keyed::Member, element, program)?;
            Typed::of(value, Some(expected.clone()))
        }
        // `{,}` says no type of its members; an empty constant has its own.
        (ConstantValue::Set(values, _), Type::Set(element))
            if values.is_empty()
                && !matches!(&read.ty, Some(Type::Set(own)) if **own != Type::Unknown) =>
        {
            let value = Keyed::Member.collection(Vec::new(), Vec::new(), Some(element));
            Typed::of(value, Some(expected.clone()))
        }
        (_, Type::Dict { key, value })
            if !read.parts.is_empty() && matches!(read.ty, Some(Type::Dict { .. })) =>
        {
            let entry = Type::Tuple(vec![(**key).clone(), (**value).clone()]);
            let value = refitted(read.parts, Keyed::Key, &entry, program)?;
            Typed::of(value, Some(expected.clone()))
        }
        _ => read,
    };
    sizes_hold(&read.value, expected, program)?;
    match &read.ty {
        // TYPE-3: a struct is a value where an abstract struct it inherits
        // from is expected. The value keeps the type it was made with.
        Some(ty) if !fits(ty, expected) && !parts::inherits(ty, expected, program) => {
            Err(Fault::Mismatch(Some(Box::new(ty.clone()))))
        }
        _ => Ok(read.value),
    }
}

/// `read` as the value of a constant declared as an `expected`. TYPE-3: a
/// struct's parents are not known yet, so one given where another struct is
/// expected keeps its value. Typing tells whether it inherits from that, and
/// whether a `T?` is read as a `T` there (ERR-12).
fn fit_or_inherit(
    read: Typed,
    expected: Option<&Type>,
    program: &Program,
) -> Result<ConstantValue, Fault> {
    match (&read.ty, expected) {
        (Some(ty), Some(expected))
            if struct_place(ty)
                && struct_place(expected)
                && !matches!(read.value, ConstantValue::Null) =>
        {
            Ok(read.value)
        }
        _ => fit(read, expected, program),
    }
}

/// The set or the dictionary of `parts`, each given the type `of` now. Two
/// that were read as different constants can be the same one in it: `1` and
/// `1.0` are one `f64` (EXPR-5, EXPR-9).
pub(crate) fn refitted(
    parts: Vec<Typed>,
    kind: Keyed,
    of: &Type,
    program: &Program,
) -> Result<ConstantValue, Fault> {
    let mut written = Written::default();
    let (mut values, mut places) = (Vec::new(), Vec::new());
    let mut repeated = None;
    for part in parts {
        let place = part.place;
        let value = fit(part, Some(of), program)?;
        if let Some(again) = place {
            if !again.local
                && let Some(first) = written.repeats(None, kind.of(&value), again.at)
            {
                repeated.get_or_insert(Fault::Duplicate {
                    kind,
                    first,
                    again: again.at,
                });
            }
            places.push(again);
        }
        values.push(value);
    }
    match repeated {
        Some(fault) => Err(fault),
        None => Ok(kind.told_apart(values, places, Some(of))),
    }
}

/// TYPE-10, UNIT-13: keep the containers inspected by `sizes_hold`, but
/// drop their payloads. Keep nested names for shape or source checks.
fn collection_shape(mut value: ConstantValue) -> Option<std::sync::Arc<ConstantValue>> {
    fn prune(value: &mut ConstantValue) {
        match value {
            ConstantValue::List(items)
            | ConstantValue::Tuple(items)
            | ConstantValue::Set(items, _)
            | ConstantValue::Dict(items, _) => items.iter_mut().for_each(prune),
            ConstantValue::Named { .. } => {}
            _ => *value = ConstantValue::Null,
        }
    }
    prune(&mut value);
    (!matches!(value, ConstantValue::Null)).then(|| std::sync::Arc::new(value))
}

/// TYPE-10: check the actual count even when the declared type omits it.
fn check_length(length: usize, expected: &Type) -> Result<(), Fault> {
    if let Type::List {
        element,
        size: Some(size),
    } = expected
        && let ConstantValue::Int(count) = size.value
        && i64::try_from(length).ok() != Some(count)
    {
        return Err(Fault::Mismatch(Some(Box::new(Type::List {
            element: element.clone(),
            size: Some(crate::types::Constant {
                text: length.to_string(),
                value: ConstantValue::Int(i64::try_from(length).unwrap_or(i64::MAX)),
            }),
        }))));
    }
    Ok(())
}

/// UNIT-13: even when a constructor prevents folding a list, its brackets
/// still give the count. Follow references without expanding shared rows.
fn named_list_sizes(
    program: &Program,
    module: usize,
    declaration: usize,
    expected: &Type,
) -> Result<bool, Fault> {
    // Stop at the deepest fixed dimension. A list below it may be opaque.
    let mut levels = Vec::new();
    let mut level = expected;
    let mut depth = 0;
    while let Type::List { element, size } = non_null(level) {
        levels.push(level);
        if matches!(size, Some(size) if matches!(size.value, ConstantValue::Int(_))) {
            depth = levels.len();
        }
        level = element;
    }
    if depth == 0 {
        return Ok(false);
    }
    let mut pending = vec![(module, declaration, 0)];
    let mut seen = HashSet::new();
    let mut known = true;
    while let Some((module, declaration, index)) = pending.pop() {
        // The same declaration can occur at different depths in the expected type.
        if !seen.insert((module, declaration, index)) {
            continue;
        }
        let owner = program.modules[module].declarations[declaration]
            .owner
            .ok_or(Fault::Reported)?;
        let body = body_of(program, owner).ok_or(Fault::Reported)?;
        let used = crate::constant_terms::constant_expression(body).ok_or(Fault::Reported)?;
        let mut entries = vec![(used, index)];
        while let Some((used, index)) = entries.pop() {
            let used = walk::ungrouped(body, used);
            let at = At { owner, body, used };
            // TYPE-14: null occupies a slot in the parent but has no length
            // of its own. Present siblings still need their size checked.
            let level = levels[index];
            if matches!(level, Type::Nullable(_)) && matches!(at.form(), WrittenForm::Null) {
                continue;
            }
            if matches!(at.form(), WrittenForm::Sequence) {
                let inputs = written_inputs(at);
                check_length(inputs.len(), non_null(level))?;
                if index + 1 < depth {
                    entries.extend(inputs.into_iter().map(|input| (input.value, index + 1)));
                }
            } else if let Some(Binding::Declarations {
                module,
                declarations,
            }) = program.binding_of(owner, used)
                && let [declaration] = declarations.as_slice()
                && program.modules[*module].declarations[*declaration].kind
                    == DeclarationKind::Constant
            {
                pending.push((*module, *declaration, index));
            } else {
                known = false;
            }
        }
    }
    Ok(known)
}

/// GEN-13, TYPE-10: a named list may stand at a more precise size in
/// the instance only when its entries prove the size. Keep element types exact.
pub(crate) fn sized_name(
    program: &Program,
    value: &ConstantValue,
    declared: &Type,
    expected: &Type,
) -> bool {
    let ConstantValue::Named {
        module,
        declaration,
        ..
    } = value
    else {
        return false;
    };
    fn refines(declared: &Type, expected: &Type) -> bool {
        match (declared, expected) {
            (Type::Nullable(a), Type::Nullable(b)) => refines(a, b),
            (
                Type::List {
                    element: a,
                    size: left,
                },
                Type::List {
                    element: b,
                    size: right,
                },
            ) => {
                (left == right
                    || (left.is_none()
                        && matches!(right, Some(size) if matches!(size.value, ConstantValue::Int(_)))))
                    && refines(a, b)
            }
            _ => declared == expected,
        }
    }
    refines(declared, expected)
        && matches!(
            named_list_sizes(program, *module, *declaration, expected),
            Ok(true)
        )
}

/// TYPE-10: "Size participates in identity": a list of another length
/// than the size expected is no value of it, at any depth. A constant
/// of `list<list<i64>>` holding `[[1, 2]]` is no `list<list<i64, 3>>`,
/// though its type says no size.
fn sizes_hold(value: &ConstantValue, expected: &Type, program: &Program) -> Result<(), Fault> {
    check_sizes(value, expected, program, &mut HashSet::new())
}

/// TYPE-10, UNIT-13: check each shared shape once per expected type
/// position. Two tuple fields may require different sizes of the same list.
fn check_sizes(
    value: &ConstantValue,
    expected: &Type,
    program: &Program,
    checked: &mut HashSet<(*const ConstantValue, *const Type)>,
) -> Result<(), Fault> {
    match (value, expected) {
        (_, Type::Nullable(inner)) => check_sizes(value, inner, program, checked),
        (
            ConstantValue::Named {
                shape: Some(shape), ..
            },
            _,
        ) => {
            // Both trees live for this entire check. Use their addresses
            // only as keys so the shared shape itself is never hashed.
            let key = (std::sync::Arc::as_ptr(shape), std::ptr::from_ref(expected));
            if !checked.contains(&key) {
                check_sizes(shape, expected, program, checked)?;
                checked.insert(key);
            }
            Ok(())
        }
        (
            ConstantValue::Named {
                module,
                declaration,
                ..
            },
            Type::List { .. },
        ) => named_list_sizes(program, *module, *declaration, expected).map(|_| ()),
        (ConstantValue::List(values), Type::List { element, .. }) => {
            check_length(values.len(), expected)?;
            values
                .iter()
                .try_for_each(|value| check_sizes(value, element, program, checked))
        }
        (ConstantValue::Tuple(values), Type::Tuple(elements)) if values.len() == elements.len() => {
            values
                .iter()
                .zip(elements)
                .try_for_each(|(value, element)| check_sizes(value, element, program, checked))
        }
        (ConstantValue::Set(values, _), Type::Set(element)) => {
            (values.iter()).try_for_each(|value| check_sizes(value, element, program, checked))
        }
        (ConstantValue::Dict(_, _), Type::Dict { key, value: of }) => {
            value.entries().try_for_each(|(name, value)| {
                check_sizes(name, key, program, checked)?;
                check_sizes(value, of, program, checked)
            })
        }
        _ => Ok(()),
    }
}

/// True when a value of type `ty` is a value of `expected`.
fn fits(ty: &Type, expected: &Type) -> bool {
    *non_null(expected) == Type::Scalar(Scalar::Any) || fits_part(ty, expected)
}

// TYPE-3: an existing aggregate cannot convert its elements in place.
fn fits_part(ty: &Type, expected: &Type) -> bool {
    match (ty, expected) {
        _ if unknown(ty) || unknown(expected) => true,
        (Type::Nullable(left), Type::Nullable(right)) => fits_part(left, right),
        // TYPE-10: "Size participates in identity": a size known to be
        // another is another list.
        (
            Type::List { element, size },
            Type::List {
                element: other,
                size: other_size,
            },
        ) => {
            // A list written out has no size in its type: its length is
            // held to the size its place expects by `fit`.
            let sizes = match (size, other_size) {
                (Some(size), Some(other_size)) => size.value.same(&other_size.value) != Some(false),
                _ => true,
            };
            sizes && fits_part(element, other)
        }
        // A set's and a dictionary's types can name a parameter the call
        // has yet to give a type: `dict<str, T>` (GEN-13a).
        (Type::Set(left), Type::Set(right)) => fits_part(left, right),
        (
            Type::Dict { key, value },
            Type::Dict {
                key: other_key,
                value: other_value,
            },
        ) => fits_part(key, other_key) && fits_part(value, other_value),
        (Type::Tuple(left), Type::Tuple(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| fits_part(left, right))
        }
        // GEN-6g, GEN-8, GEN-13, TYPE-10: a struct's arguments are invariant.
        // Only a known difference rules out an open application.
        (Type::Named { .. }, Type::Named { .. }) => {
            crate::substitution::same_type(ty, expected) != Some(false)
        }
        // A generic parameter's type is known once the parameter is
        // given a value: here it is not.
        (Type::Parameter { .. } | Type::PackMember { .. }, _)
        | (_, Type::Parameter { .. } | Type::PackMember { .. }) => true,
        (left, right) => left == right,
    }
}

/// True for a type that says nothing of what a constant of it is: one
/// not known or a generic parameter's not yet given (GEN-7).
pub(crate) fn unknown(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Unknown | Type::Parameter { .. } | Type::PackMember { .. }
    )
}

/// True where an `f64` is expected.
fn is_float(ty: &Type) -> bool {
    matches!(ty, Type::Scalar(Scalar::F64))
}

/// `ty` under any `?`.
pub(crate) fn non_null(ty: &Type) -> &Type {
    match ty {
        Type::Nullable(inner) => non_null(inner),
        other => other,
    }
}

/// TYPE-3, TYPE-14: a struct or its nullable form. Inheritance applies
/// at this boundary, never inside a collection's element type.
pub(crate) fn struct_place(ty: &Type) -> bool {
    matches!(
        non_null(ty),
        Type::Named {
            kind: NamedKind::Struct,
            ..
        }
    )
}

/// The enum `ty` is, under any `?`.
fn enum_place(ty: &Type) -> Option<(usize, usize)> {
    match ty {
        Type::Nullable(inner) => enum_place(inner),
        Type::Named {
            module,
            declaration,
            kind: NamedKind::Enum,
            ..
        } => Some((*module, *declaration)),
        _ => None,
    }
}

/// What the use `at` comes to as a value of `expected`, read as it is
/// written (see [`read`]).
///
/// Reading calls itself once for each level of the term under `at`,
/// and no more: the parser builds no tree deeper than its limit
/// (`hgl_parser::Limits::tree_depth`, a chain such as `1 + 1 + 1`
/// counted link by link), the builder makes no term deeper than the
/// tree, and the analyser is given a stack for that depth
/// (`crate::stack_size`). A constant a module declares is read from
/// the top of its own expression ([`module_constant`]).
fn value(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    // TYPE-14: a value of a `T?` other than `null` is a T, and is read
    // as one: `[1]` where a `list<f64>?` is expected is a list of
    // `f64`. `null` is held to the whole type by `fit`.
    let place = expected;
    let expected = expected.map(non_null);
    let at = at.own();
    // A child the parser found missing has been reported there.
    if at.missing() {
        return Err(Fault::Reported);
    }
    // TYPE-5, GEN-8: a constructor can itself be a generic argument.
    if let Some(read) = parts::inline_struct(parts::constructor(at), expected, scope) {
        return read;
    }
    // GEN-14: `count<K>(3)` is written as two comparisons are. Resolution has
    // left one of the readings.
    let at = parts::constructor(at).own();
    if let Term::Select {
        subject: None,
        arms,
    } = at.term()
    {
        return match boolean_conditional(at, arms, scope) {
            Err(Fault::NotConstant) => computed::conditional(at, arms, place, scope),
            read => read,
        };
    }
    match at.form() {
        WrittenForm::Integer
        | WrittenForm::Float
        | WrittenForm::String
        | WrittenForm::TextBlock
        | WrittenForm::Bool
        | WrittenForm::Null
        | WrittenForm::Duration
        | WrittenForm::Tenor
        | WrittenForm::Temporal => literal_constant(at, expected),
        WrittenForm::TypeOf => {
            let location = at.location(scope.file);
            let read = |known: QueryType| match known {
                // TYPE-18, GEN-3: even a known constructor type can
                // carry a value parameter supplied by this trial.
                QueryType::Resolved(ty) => Ok(Typed::of(
                    ConstantValue::Type(Box::new(
                        scope.program.specialize_type(&ty, scope.arguments),
                    )),
                    Some(Type::TypeValue),
                )),
                QueryType::InstanceDependent(bindings) => {
                    scope.program.keep_query_source(at.owner, at.used);
                    Ok(Typed::of(
                        scope.program.specialize_query(
                            &ConstantValue::InstanceTypeQuery {
                                at: location,
                                bindings,
                            },
                            scope.arguments,
                        ),
                        Some(Type::TypeValue),
                    ))
                }
                QueryType::Reported => Err(Fault::Reported),
                QueryType::Unresolved => Ok(Typed::unevaluated(Some(Type::TypeValue))),
            };
            if let Some(known) = scope.constants.remembered_type(location) {
                return read(known);
            }
            if scope.constants.defer_type_queries {
                return Ok(Typed::of(
                    ConstantValue::DeferredTypeQuery(location),
                    Some(Type::TypeValue),
                ));
            }
            read(crate::values::query_type_of(
                scope.program,
                scope.file,
                (at.owner, at.used),
            ))
        }
        // EXPR-1: "Parentheses select grouping": `(2.0)` is `2.0`.
        WrittenForm::Paren => match at.origin().wrapped {
            Some(inner) => value(
                at.to(Use {
                    term: at.used.term,
                    at: inner,
                }),
                expected,
                scope,
            ),
            None => Err(Fault::Reported),
        },
        WrittenForm::Name | WrittenForm::NamedType => {
            name(at, scope).map(|read| present_payload(read, expected, scope))
        }
        WrittenForm::ImpliedMember => implied_member(at, expected, scope),
        WrittenForm::Member => computed::or_failed(at, scope, qualified_member(at, scope)),
        // FN-1: "an entry at a constant index of, a constant".
        WrittenForm::Index => computed::or_failed(at, scope, parts::part(at, scope)),
        WrittenForm::Call => match constructed_member(at, scope) {
            Err(Fault::NotConstant) => computed::or_failed(at, scope, computed::call(at, scope)),
            read => read,
        },
        WrittenForm::PackKeyMembership => pack_key_membership(at, scope),
        WrittenForm::Unary => unary(at, expected, scope),
        WrittenForm::Binary => binary(at, expected, scope),
        WrittenForm::Sequence => sequence(at, expected, scope),
        // EXPR-9: "Ordinary set and dictionary literals may specify their
        // kind with braces."
        WrittenForm::Set => match expected {
            Some(Type::Dict { .. }) => Err(Fault::Mismatch(Some(Box::new(Type::Set(Box::new(
                Type::Unknown,
            )))))),
            _ => braced(at, Keyed::Member, expected, scope),
        },
        WrittenForm::Keyed => match expected {
            Some(Type::Set(_)) => Err(Fault::Mismatch(Some(Box::new(Type::Dict {
                key: Box::new(Type::Unknown),
                value: Box::new(Type::Unknown),
            })))),
            Some(Type::Dict { .. }) => braced(at, Keyed::Key, expected, scope),
            // Braces that name fields construct a struct, which is no
            // constant here.
            None if !names_fields(at) => braced(at, Keyed::Key, expected, scope),
            _ => Err(Fault::NotConstant),
        },
        // TYPE-10: "`unbounded` is the size sentinel."
        WrittenForm::UnboundedSize => Ok(Typed::of(ConstantValue::Unbounded, None)),
        WrittenForm::Tuple | WrittenForm::SequencePair => tuple(at, expected, scope),
        _ => match at.term() {
            // GEN-8: `count<i64>(3)`, a call with written generic arguments.
            Term::Apply {
                head: Head::Callable(_),
                ..
            } => computed::or_failed(at, scope, computed::call(at, scope)),
            // ERR-9: a slice is not worked out here, and what it reads can fail.
            Term::Apply {
                head: Head::Identity(CoreName::Slice),
                ..
            } => computed::or_failed(at, scope, Err(Fault::NotConstant)),
            _ => Err(Fault::NotConstant),
        },
    }
}

/// TYPE-7: read `.member` using the expected enum, if known.
fn implied_member(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    // The member's name is the node's last token, as written.
    let Some(member) = walk::tokens(at.body, at.used).last() else {
        return Err(Fault::Reported);
    };
    match expected.and_then(enum_place) {
        Some(of) => Ok(Typed::of(
            member_named(scope.program, of, &member.text)?,
            Some(enum_type(scope.program, of)),
        )),
        None if expected.is_some_and(|expected| !unknown(expected)) => Err(Fault::NoEnum),
        None => Ok(Typed {
            open: Open::Member,
            ..Typed::of(
                ConstantValue::Member(MemberOf {
                    of: None,
                    name: member.text.to_string(),
                }),
                None,
            )
        }),
    }
}

/// ERR-12: `read`, a name, where `expected` is its own place: a `T?` that
/// holds a value is read as its T. A box takes the whole `T?` (TYPE-8).
fn present_payload(mut read: Typed, expected: Option<&Type>, scope: &Scope) -> Typed {
    if expected.is_some_and(|ty| !unknown(ty) && !ty.is_any_box())
        && let ConstantValue::Parameter { at, .. } = &read.value
        && scope.present.contains(at)
        && let Some(Type::Nullable(payload)) = &read.ty
    {
        read.ty = Some((**payload).clone());
    }
    read
}

/// Opposite Boolean literal branches preserve the guard or its negation.
/// Keep that value symbolic so an equality can bind from a default
/// before the caller's Boolean is given (GEN-2d.4, GEN-3c, GEN-7c).
/// In a concrete pack pass, CTRL-16 also selects a nonliteral branch.
fn boolean_conditional(at: At<'_>, arms: &[Arm], scope: &Scope) -> Result<Typed, Fault> {
    let (yes, otherwise) = match arms {
        [yes] => (yes, None),
        [yes, no] if matches!(no.test, Match::Default) => (yes, Some(no.body)),
        _ => return Err(Fault::NotConstant),
    };
    let Match::Boolean(guard) = &yes.test else {
        return Err(Fault::NotConstant);
    };
    let literal = |branch: Use| {
        let Term::Region {
            steps,
            tail: Some(tail),
        } = at.to(branch).own().term()
        else {
            return None;
        };
        match at.to(*tail).term() {
            Term::Atom(Literal::Bool(value)) if steps.is_empty() => Some(*value),
            _ => None,
        }
    };
    let invert = match (literal(yes.body), otherwise.and_then(literal)) {
        (Some(true), Some(false)) => Some(false),
        (Some(false), Some(true)) => Some(true),
        _ if !scope.type_packs.is_empty() => None,
        _ => return Err(Fault::NotConstant),
    };
    let boolean = Type::Scalar(Scalar::Bool);
    // A default is read in its declaration's body even when the
    // current scope's type lookup only knows the caller's parameters.
    let parameter = |location: Location| {
        (scope.parameter)(location).or_else(|| {
            if location.file != scope.file {
                return None;
            }
            let binder = at.body.declaration.generics.iter().find(|binder| {
                binder
                    .name
                    .as_ref()
                    .is_some_and(|name| name.span == location.span)
            })?;
            let annotation = at.to(binder.annotation?).own();
            let Term::Ref(NameKey::Builtin(name)) = annotation.term() else {
                return None;
            };
            Scalar::from_word(name).map(Type::Scalar)
        })
    };
    let scope = Scope {
        parameter: &parameter,
        ..*scope
    };
    let guard = value(at.to(*guard), Some(&boolean), &scope)?;
    if guard.ty.as_ref() != Some(&boolean) {
        return Err(Fault::NotConstant);
    }
    let Some(invert) = invert else {
        let ConstantValue::Bool(selected) = guard.value else {
            return Err(Fault::NotConstant);
        };
        let branch = if selected {
            yes.body
        } else {
            otherwise.ok_or(Fault::NotConstant)?
        };
        let branch = at.to(branch).own();
        let tail = match branch.term() {
            Term::Select { subject: None, .. } => branch,
            Term::Region {
                steps,
                tail: Some(tail),
            } if steps.is_empty() => at.to(computed::tail_expression(at, *tail)),
            _ => return Err(Fault::NotConstant),
        };
        let mut selected = value(tail, Some(&boolean), &scope)?;
        selected.failed |= guard.failed;
        return Ok(selected);
    };
    // OPS-12: a guard that waits for the declarations keeps the whole waiting.
    if has_deferred_type_query(&guard.value) {
        return Ok(Typed::scalar(
            ConstantValue::DeferredTypeQuery(at.location(scope.file)),
            Scalar::Bool,
        ));
    }
    let value = if invert {
        negated_or_not(UnaryOperator::Not, &guard.value)
    } else {
        guard.value
    };
    Ok(Typed {
        needs_offset: guard.needs_offset,
        failed: guard.failed,
        ..Typed::scalar(value, Scalar::Bool)
    })
}

/// The inputs of the application `at` that the parser's tree holds as
/// child nodes: every one but a child it found missing, which it has
/// reported.
fn written_inputs<'b>(at: At<'b>) -> Vec<&'b Input> {
    match at.term() {
        Term::Apply { inputs, .. } => inputs
            .iter()
            .filter(|input| !at.to(input.value).missing())
            .collect(),
        _ => Vec::new(),
    }
}

/// The input of the application `at` in operand slot `slot`.
fn operand<'b>(at: At<'b>, slot: Operand) -> Option<&'b Input> {
    at.term().operand(slot)
}

/// A literal's value and type (TYPE-1, TYPE-2, LEX-11), read as the
/// lexer reads it. `None` for `null`, whose type is its place's, and for
/// a literal the lexer has reported.
pub(crate) fn literal(atom: &Literal) -> Option<(Value, Scalar)> {
    match atom {
        Literal::Integer(_) => walk::integer(atom).map(|value| (Value::Int(value), Scalar::I64)),
        Literal::Float(text) => decode_float(text)
            .ok()
            .map(|value| (Value::Float(value), Scalar::F64)),
        Literal::String(text) => decode_string(text)
            .ok()
            .map(|value| (Value::Str(value), Scalar::Str)),
        // GEN-19: dot syntax passes the member name as a string constant.
        Literal::Member(name) => Some((Value::Str(name.to_string()), Scalar::Str)),
        Literal::Bool(true) => Some((Value::Bool(true), Scalar::Bool)),
        Literal::Bool(false) => Some((Value::Bool(false), Scalar::Bool)),
        Literal::Duration(text) => decode_duration(text)
            .ok()
            .map(|value| (Value::Duration(value), Scalar::Duration)),
        // LEX-28, TYPE-17: a tenor literal is a `tenor`.
        Literal::Tenor(text) => decode_tenor(text)
            .ok()
            .map(|value| (Value::Tenor(value), Scalar::Tenor)),
        Literal::Temporal(text) => {
            temporal(text).map(|(parts, scalar)| (Value::Temporal(parts), scalar))
        }
        _ => None,
    }
}

/// A constant as the literal it is.
#[ext(ConstantLiterals)]
impl ConstantValue {
    /// The literal this constant is, where it is one: what the stages
    /// after the analyser write for a generic value parameter's value.
    pub(crate) fn literal(&self) -> Option<Value> {
        Some(match self {
            ConstantValue::Type(ty) => Value::Type(ty.clone()),
            ConstantValue::Int(value) => Value::Int(*value),
            ConstantValue::Float(value) => Value::Float(*value),
            ConstantValue::Bool(value) => Value::Bool(*value),
            ConstantValue::Str(value) => Value::Str(value.clone()),
            ConstantValue::Null => Value::Null,
            ConstantValue::Duration(value) => Value::Duration(*value),
            ConstantValue::Tenor(value) => Value::Tenor(*value),
            ConstantValue::Temporal(value) => Value::Temporal(value.clone()),
            _ => return None,
        })
    }
}

/// A literal as a constant. An integer literal takes the type its place
/// expects where that is an `f64` (EXPR-5), and is otherwise an `i64`
/// that may yet become one.
fn literal_constant(at: At, expected: Option<&Type>) -> Result<Typed, Fault> {
    let Term::Atom(atom) = at.term() else {
        return Err(Fault::Reported);
    };
    if *atom == Literal::Null {
        return Ok(Typed::of(ConstantValue::Null, None));
    }
    let (value, scalar) = literal(atom).ok_or(Fault::Reported)?;
    match value {
        Value::Int(value) if expected.is_some_and(is_float) => Ok(Typed::scalar(
            ConstantValue::Float(value as f64),
            Scalar::F64,
        )),
        Value::Int(value) => Ok(Typed {
            open: Open::Integer,
            ..Typed::scalar(ConstantValue::Int(value), Scalar::I64)
        }),
        Value::Temporal(parts) if parts.leaves_out_offset() => Ok(Typed {
            needs_offset: true,
            ..Typed::unevaluated(Some(Type::Scalar(scalar)))
        }),
        value => Ok(Typed::scalar(value.into(), scalar)),
    }
}

/// What a lone name is bound to, in the file it is written in.
fn bound<'s, 'b>(at: At<'b>, scope: &Scope<'s>) -> Option<(&'b TokenSite, &'s Binding)> {
    let name = walk::name(at.body, at.used)?;
    let binding = scope.program.binding_of(at.owner, at.used)?;
    Some((name, binding))
}

/// The compile-time name of a reflected pack key (GEN-17).
fn is_pack_key(at: At, scope: &Scope) -> bool {
    let at = at.to(walk::ungrouped(at.body, at.used));
    matches!(
        bound(at, scope),
        Some((
            _,
            Binding::Local {
                kind: LocalKind::PackKey | LocalKind::PackIterationKey,
                ..
            }
        ))
    )
}

/// GEN-17: a positional key and a named key are unequal across kinds.
pub(crate) fn different_pack_key_kinds(left: &ConstantValue, right: &ConstantValue) -> bool {
    matches!(
        (left, right),
        (ConstantValue::Int(_), ConstantValue::Str(_))
            | (ConstantValue::Str(_), ConstantValue::Int(_))
    )
}

/// GEN-17: a guard in a concrete pass can test whether its key is in a
/// resolved type pack. Its result is an ordinary constant `bool`. The
/// key is the membership's element; the pack, the argument of the
/// `arg_keys(Ps)` call that is its domain.
fn pack_key_membership(at: At, scope: &Scope) -> Result<Typed, Fault> {
    let key = operand(at, Operand::Element)
        .map(|input| at.to(input.value))
        .filter(|key| !key.missing())
        .ok_or(Fault::Reported)?;
    let pack = operand(at, Operand::Domain)
        .map(|input| at.to(input.value))
        .and_then(|domain| match domain.term() {
            Term::Apply { inputs, .. } => inputs.first().map(|input| domain.to(input.value)),
            _ => None,
        })
        .filter(|pack| !pack.missing())
        .ok_or(Fault::Reported)?;
    let (_, binding) = bound(pack, scope).ok_or(Fault::Reported)?;
    let Binding::Local { at: declared, .. } = binding else {
        return Err(Fault::NotConstant);
    };
    let given = scope.type_packs.iter().find(|(each, _)| each == declared);
    if given.is_none()
        && !crate::constant_terms::generic_forms(at.body)
            .iter()
            .any(|(_, name, form)| {
                matches!(form, crate::constant_terms::Form::Pack(..))
                    && Location::new(scope.file, name.span) == *declared
            })
    {
        return Err(Fault::NotConstant);
    }
    let read = name(key, scope)?;
    let pass_key = is_pack_key(key, scope);
    if !read.ty().map_or(pass_key, |ty| {
        matches!(ty, Type::Unknown | Type::Scalar(Scalar::I64 | Scalar::Str))
    }) {
        // Leave the key diagnostic to the expression checker.
        return Err(Fault::NotConstant);
    }
    let key = read.value;
    let value = given
        .and_then(|(_, pack)| known_pack_membership(pack, &key))
        .unwrap_or_else(|| ConstantValue::PackKeyMembership {
            pack: *declared,
            key: Box::new(key),
            sequence: None,
        });
    Ok(Typed::scalar(value, Scalar::Bool))
}

/// The GEN-17 predicate's value once both the keys and the tested key are known.
pub(crate) fn known_pack_membership(
    pack: &TypePackArgument,
    key: &ConstantValue,
) -> Option<ConstantValue> {
    (pack.forwarded_from.is_none()
        && !pack.keys_pending()
        && !pack.infer_from_arguments
        && matches!(key, ConstantValue::Int(_) | ConstantValue::Str(_)))
    .then(|| ConstantValue::Bool(pack.member(key).is_some()))
}

/// A name: a generic value parameter, or a constant of a module. A
/// name given generic arguments, `Box<2>`, is a specialization.
fn name(at: At, scope: &Scope) -> Result<Typed, Fault> {
    if matches!(
        at.term(),
        Term::Apply {
            head: Head::Primitive(Primitive::Specialize),
            ..
        }
    ) {
        return Err(Fault::NotConstant);
    }
    // A name nothing binds has been reported, or is left for the
    // prelude (UNIT-11).
    named((at.owner, at.used), scope)
}

/// The constant a name denotes, including a pack key (GEN-17).
pub(crate) fn named((owner, used): (OwnerId, Use), scope: &Scope) -> Result<Typed, Fault> {
    let body = body_of(scope.program, owner).ok_or(Fault::Reported)?;
    let name = walk::name(body, used).ok_or(Fault::Reported)?;
    let binding = scope
        .program
        .binding_of(owner, used)
        .ok_or(Fault::Reported)?;
    match binding {
        // "a generic value parameter in scope".
        Binding::Local {
            at,
            kind: LocalKind::GenericParameter | LocalKind::PackKey | LocalKind::PackIterationKey,
        } => {
            let given = scope.arguments.iter().find_map(|(parameter, argument)| {
                if parameter == at
                    && let Argument::Constant(given) = argument
                {
                    Some(&given.value)
                } else {
                    None
                }
            });
            let value = match given {
                Some(given) => {
                    computed::copies(given, scope)?;
                    given.clone()
                }
                None => ConstantValue::Parameter {
                    name: name.text.to_string(),
                    at: *at,
                },
            };
            Ok(Typed::of(value, (scope.parameter)(*at)))
        }
        // CTRL-16: the scope supplies a concrete field name or a range's
        // value, or its symbolic type while the passes are an instance's.
        Binding::Local {
            at,
            kind: LocalKind::Iteration,
        } => scope
            .arguments
            .iter()
            .find_map(|(binding, argument)| match argument {
                Argument::Constant(given) if at == binding => match &given.value {
                    ConstantValue::Str(name) => {
                        Some(Typed::scalar(ConstantValue::Str(name.clone()), Scalar::Str))
                    }
                    ConstantValue::Int(value) => {
                        Some(Typed::scalar(ConstantValue::Int(*value), Scalar::I64))
                    }
                    _ => None,
                },
                _ => None,
            })
            .or_else(|| {
                let ty = (scope.parameter)(*at)?;
                let pending = ConstantValue::Parameter {
                    name: name.text.to_string(),
                    at: *at,
                };
                Some(Typed::of(pending, Some(ty)))
            })
            .ok_or(Fault::NotConstant),
        // A parameter or a `let` of a function that is followed has the
        // value its call gives it ([`computed`]).
        Binding::Local { at, .. } => scope
            .arguments
            .iter()
            .find_map(|(local, argument)| match argument {
                Argument::Constant(given) if local == at => Some(
                    computed::copies(&given.value, scope)
                        .map(|()| Typed::of(given.value.clone(), (scope.parameter)(*at))),
                ),
                _ => None,
            })
            .unwrap_or(Err(Fault::NotConstant)),
        // "a constant (UNIT-13)".
        Binding::Declarations {
            module,
            declarations,
        } => match declarations.as_slice() {
            [declaration]
                if scope.program.modules[*module].declarations[*declaration].kind
                    == DeclarationKind::Constant =>
            {
                let read = module_constant(scope, (*module, *declaration))?;
                computed::copies(&read.value, scope)?;
                Ok(read)
            }
            _ => Err(Fault::NotConstant),
        },
    }
}

/// The constant of a module that `at` names.
fn names_constant_of(at: At, scope: &Scope) -> Option<(usize, usize)> {
    if !matches!(at.term(), Term::Ref(_)) {
        return None;
    }
    let Binding::Declarations {
        module,
        declarations,
    } = bound(at, scope)?.1
    else {
        return None;
    };
    match declarations.as_slice() {
        [declaration]
            if scope.program.modules[*module].declarations[*declaration].kind
                == DeclarationKind::Constant =>
        {
            Some((*module, *declaration))
        }
        _ => None,
    }
}

/// The value of the constant `declaration` of `module`, read as a
/// value of its own type (UNIT-13: "names one ordinary value of the
/// type T"), in the file it is declared in. EXPR-5: "A value that has a
/// type is not converted by its place", so an `i64` constant is no
/// `f64` where one is expected.
///
/// The constants it names are worked out first, and the ones they name
/// before them, so that reading each finds what it names known: a chain
/// of constants however long is followed on no call stack, and each is
/// read once.
fn module_constant(scope: &Scope, key: (usize, usize)) -> Result<Typed, Fault> {
    let constants = scope.constants;
    if let Some(known) = constants.known.borrow().get(&key) {
        return known.clone();
    }
    if let Some(settled) = constants.settled.borrow().get(&key) {
        return Ok(settled.clone());
    }
    // A constant whose value depends on itself is reported as that
    // (`constant.cycle`).
    if constants.following.borrow().contains(&key) {
        return Err(Fault::Reported);
    }
    let depth = constants.following.borrow().len();
    let mut pending = vec![key];
    while let Some(&top) = pending.last() {
        if constants.known.borrow().contains_key(&top) {
            pending.pop();
            continue;
        }
        if !constants.following.borrow().contains(&top) {
            constants.following.borrow_mut().push(top);
        }
        let named: Vec<(usize, usize)> = names_constants(scope, top)
            .into_iter()
            .filter(|named| {
                !constants.known.borrow().contains_key(named)
                    && !constants.following.borrow().contains(named)
            })
            .collect();
        if !named.is_empty() {
            pending.extend(named);
            continue;
        }
        // What it names is known, or is in a cycle with it.
        let read = computed::by_name(scope, || constant_expression(scope, top));
        constants.known.borrow_mut().insert(top, read);
        constants
            .following
            .borrow_mut()
            .retain(|following| *following != top);
        pending.pop();
    }
    constants.following.borrow_mut().truncate(depth);
    constants
        .known
        .borrow()
        .get(&key)
        .cloned()
        .unwrap_or(Err(Fault::Reported))
}

/// True where evaluating the constant `key` fails ([`fails`]): UNIT-13,
/// "a failure in evaluating it is a required-constant failure (ERR-9)".
pub(crate) fn fails_to_evaluate(scope: &Scope, key: (usize, usize)) -> bool {
    matches!(module_constant(scope, key), Err(Fault::Failed))
}

/// TYPE-18: true when `used`, written in `body`, sits inside a cold
/// `type(e)` operand where only the constant's declared type is queried
/// without evaluating its value. It does not where, between it and the
/// query, it stands in a compile-time constant position whose value must
/// be evaluated to determine that type: a generic argument, a list's or
/// a window's size, the key of an index, an end or the step of a slice,
/// the key of a pack membership,
/// or a labelled argument that supplies a generic value parameter.
pub(crate) fn is_unevaluated_type_query_use(
    program: &Program,
    owner: OwnerId,
    body: &OwnerBody,
    used: Use,
) -> bool {
    let mut child = used;
    // Each step goes to the term that holds the last: the walk ends at a
    // root.
    while let Some((parent, edge)) = body.parents.parent(child.term) {
        let Term::Apply { head, inputs } = body.term(parent.term) else {
            child = parent;
            continue;
        };
        let input = match edge {
            Edge::Input(index) => inputs.get(index),
            _ => None,
        };
        match (head, input) {
            (Head::Primitive(Primitive::TypeQuery), _) => return true,
            // A generic argument of a named type, a construction, a
            // function reference or an instantiation.
            (
                Head::Primitive(Primitive::Specialize | Primitive::Instantiate) | Head::Callable(_),
                Some(Input {
                    role: Role::Generic,
                    ..
                }),
            ) => return false,
            // A list's or a window's size.
            (
                Head::Primitive(Primitive::Type(
                    TypeConstructor::List | TypeConstructor::RollingWindow,
                )),
                Some(_),
            ) if !crate::read::type_position(body, child) => return false,
            // The key of an index, the ends and the step of a slice, which
            // decide a tuple's type (EXPR-35), and the key a pack membership
            // tests.
            (
                Head::Identity(CoreName::GetItem),
                Some(Input {
                    role: Role::Operand(Operand::Key),
                    ..
                }),
            )
            | (
                Head::Identity(CoreName::Slice),
                Some(Input {
                    role: Role::Operand(Operand::Begin | Operand::End | Operand::Step),
                    ..
                }),
            ) => return false,
            (
                Head::Primitive(Primitive::Predicate(Predicate::Membership)),
                Some(Input {
                    role: Role::Operand(Operand::Element),
                    ..
                }),
            ) if body.origin(parent.at).form == WrittenForm::PackKeyMembership => return false,
            // `label: value` of a call, which may supply a generic value
            // parameter of the callee (GEN-8).
            (_, Some(input))
                if matches!(
                    body.origin(input.at).form,
                    WrittenForm::Arg | WrittenForm::ConfigArg
                ) && body
                    .origin(input.at)
                    .tokens
                    .iter()
                    .any(|(_, token)| token.is_colon())
                    && is_named_generic_value_arg(program, owner, body, parent, input) =>
            {
                return false;
            }
            _ => child = parent,
        }
    }
    false
}

/// True when `input` (`label: value`) of the application `call`
/// supplies a `GenericKind::Value` parameter of its callee (GEN-8).
fn is_named_generic_value_arg(
    program: &Program,
    owner: OwnerId,
    body: &OwnerBody,
    call: Use,
    input: &Input,
) -> bool {
    let Some(label) = body
        .origin(input.at)
        .tokens
        .first()
        .map(|(_, token)| token.text.to_string())
    else {
        return false;
    };
    let callee = match (body.origin(call.at).form, body.term(call.term)) {
        (
            WrittenForm::Call,
            Term::Apply {
                head: Head::Callable(callee),
                ..
            },
        ) => Some(*callee),
        (WrittenForm::TypedConstructor | WrittenForm::UndecidedConstructor, _) => Some(call),
        _ => None,
    };
    let Some(callee) = callee else {
        return false;
    };
    let Some(Binding::Declarations {
        module,
        declarations,
    }) = program.binding_of(owner, callee)
    else {
        return false;
    };
    let has_value_generic = |signature: &Signature| {
        !signature
            .parameters
            .iter()
            .any(|parameter| parameter.configuration && parameter.name == label)
            && signature.generics.iter().any(|generic| {
                matches!(generic.kind, GenericKind::Value(_)) && generic.name == label
            })
    };
    declarations.iter().any(|&declaration| {
        let unit = &program.modules[*module];
        if let Some(Detail::Callable(signature)) = unit.details.get(declaration)
            && has_value_generic(signature)
        {
            return true;
        }
        if unit.declarations[declaration].kind == DeclarationKind::Operator {
            let target = OperatorRef {
                module: *module,
                declaration,
            };
            return program.modules.iter().any(|candidate_module| {
                candidate_module
                    .declarations
                    .iter()
                    .enumerate()
                    .any(|(position, candidate)| {
                        candidate.kind.candidate().and_then(|(_, op)| op) == Some(target)
                            && matches!(
                                candidate_module.details.get(position),
                                Some(Detail::Callable(signature)) if has_value_generic(signature)
                            )
                    })
            });
        }
        false
    })
}

/// The constants of modules the constant `key` names, in its type or
/// its expression, at any depth inside them. An unevaluated `type(e)`
/// query depends only on the constants in the queried constant's written
/// type (including omitted generic defaults on bare struct types), not on
/// its value (TYPE-18, GEN-2).
fn names_constants(scope: &Scope, key: (usize, usize)) -> Vec<(usize, usize)> {
    let mut deps = Vec::new();
    let mut visited_types = HashSet::new();
    let mut visited_structs = HashSet::new();
    collect_constant_dependencies(
        scope,
        key,
        false,
        &mut visited_types,
        &mut visited_structs,
        &mut deps,
    );
    deps
}

fn collect_constant_dependencies(
    scope: &Scope,
    (module, declaration): (usize, usize),
    type_only: bool,
    visited_types: &mut HashSet<(usize, usize)>,
    visited_structs: &mut HashSet<(usize, usize)>,
    deps: &mut Vec<(usize, usize)>,
) {
    if type_only && !visited_types.insert((module, declaration)) {
        return;
    }
    let unit = &scope.program.modules[module];
    let declared = &unit.declarations[declaration];
    let Some(owner) = declared.owner else {
        return;
    };
    let Some(body) = body_of(scope.program, owner) else {
        return;
    };
    // The written type, or the whole declaration: every root of it.
    let roots: Vec<Use> = if type_only {
        let Some(written) = crate::constant_terms::constant_type(body) else {
            return;
        };
        vec![written]
    } else {
        walk::roots(body).collect()
    };
    collect_dependencies_in_subtree(
        scope,
        owner,
        body,
        roots,
        visited_types,
        visited_structs,
        deps,
    );
}

fn collect_dependencies_in_subtree(
    scope: &Scope,
    owner: OwnerId,
    body: &OwnerBody,
    roots: Vec<Use>,
    visited_types: &mut HashSet<(usize, usize)>,
    visited_structs: &mut HashSet<(usize, usize)>,
    deps: &mut Vec<(usize, usize)>,
) {
    let program = scope.program;
    // Every name written under the roots, in written order.
    for written in walk::written(body, roots) {
        let form = body.origin(written.site).form;
        if !matches!(form, WrittenForm::Name | WrittenForm::NamedType) {
            continue;
        }
        let used = Use {
            term: written.term,
            at: written.site,
        };
        let Some(Binding::Declarations {
            module: target_module,
            declarations,
        }) = program.binding_of(owner, used)
        else {
            continue;
        };
        let [target_declaration] = declarations.as_slice() else {
            continue;
        };
        let target = (*target_module, *target_declaration);
        match program.modules[*target_module].declarations[*target_declaration].kind {
            DeclarationKind::Constant => {
                if is_unevaluated_type_query_use(program, owner, body, used) {
                    collect_constant_dependencies(
                        scope,
                        target,
                        true,
                        visited_types,
                        visited_structs,
                        deps,
                    );
                } else {
                    deps.push(target);
                }
            }
            // A named type written bare: no generic arguments.
            DeclarationKind::Struct
                if form == WrittenForm::NamedType
                    && matches!(body.term(used.term), Term::Ref(_))
                    && visited_structs.insert(target) =>
            {
                if let Some((_, owner, defaults)) =
                    crate::constant_terms::bare_struct_generic_defaults(
                        program,
                        *target_module,
                        *target_declaration,
                    )
                    && let Some(struct_body) = body_of(program, owner)
                {
                    collect_dependencies_in_subtree(
                        scope,
                        owner,
                        struct_body,
                        defaults,
                        visited_types,
                        visited_structs,
                        deps,
                    );
                }
            }
            _ => {}
        }
    }
}
/// The type that the constant `key` is declared with, before its signature is
/// read too.
fn declared_constant_type(
    (module, declaration): (usize, usize),
    (owner, body): (OwnerId, &OwnerBody),
    scope: &Scope,
) -> Option<Type> {
    let unit = &scope.program.modules[module];
    if let Some(Detail::Constant(ty)) = unit.details.get(declaration) {
        return Some(ty.clone());
    }
    let written = crate::constant_terms::constant_type(body)?;
    let file = unit.files[unit.declarations[declaration].file].file;
    written_type((owner, body, written), scope.program, file, scope.constants)
}

/// What the expression of the constant `key` comes to, read where it
/// is declared, the constants it names known ([`module_constant`]).
fn constant_expression(
    scope: &Scope,
    (module, declaration): (usize, usize),
) -> Result<Typed, Fault> {
    let program = scope.program;
    let unit = &program.modules[module];
    let declared = &unit.declarations[declaration];
    let file = unit.files[declared.file].file;
    let owner = declared.owner.ok_or(Fault::Reported)?;
    let body = body_of(program, owner).ok_or(Fault::Reported)?;
    let ty = declared_constant_type((module, declaration), (owner, body), scope);
    // The expression is the declaration's first written child that is
    // not its written type.
    let expression = crate::constant_terms::constant_expression(body);
    // A call of a value function is held as the constant it is: the
    // same as itself, and not known beside any other.
    let named = |ty: Option<Type>, evaluated: Option<bool>| {
        // CTRL-10, LEX-12: do not rescan skipped arms after evaluation.
        let offset_left_out = evaluated.unwrap_or_else(|| {
            expression.is_some_and(|expression| {
                scope.constants.reads_left_out(program, (owner, expression))
            })
        });
        let key = (module, declaration);
        scope.constants.left_out.borrow().keep(key, offset_left_out);
        Typed::of(
            ConstantValue::Named {
                module,
                declaration,
                offset_left_out,
                shape: None,
                nullable: matches!(ty, Some(Type::Nullable(_))),
                alias: None,
            },
            ty,
        )
    };
    let inner = Scope {
        program,
        file,
        parameter: &|_| None,
        arguments: &[],
        type_packs: &[],
        present: &[],
        constants: scope.constants,
    };
    let Some(expression) = expression else {
        return Err(Fault::Reported);
    };
    let expression = At {
        owner,
        body,
        used: expression,
    };
    if ty == Some(Type::Scalar(Scalar::Str)) {
        parts::keep_name((module, declaration), expression, &inner);
    }
    // A `bytes` made here is held by its name, with its octets.
    if ty == Some(Type::Scalar(Scalar::Bytes))
        && let Some(octets) = parts::made_octets(expression, &inner)
    {
        let mut read = named(ty, None);
        read.value = parts::with_octets(read.value, octets);
        return Ok(read);
    }
    // Its own expression is read from its top.
    let read = placed_value(expression, ty.as_ref(), &inner);
    let needs_offset = read.as_ref().is_ok_and(|read| read.needs_offset);
    match read {
        // UNIT-13: "a failure in evaluating it is a required-constant
        // failure (ERR-9)", reported where it is declared.
        Ok(read) if read.failed => Err(Fault::Failed),
        // TYPE-3, TYPE-5, UNIT-13: an inherited constructor can be waiting
        // for its field layout. Keep the declaration as the root of field
        // reads and let the full signatures check its declared type.
        Ok(read)
            if matches!(read.value, ConstantValue::DeferredTypeQuery(_))
                && read.ty.as_ref().is_some_and(struct_place) =>
        {
            Ok(named(ty, None))
        }
        Ok(read) => match fit_or_inherit(read, ty.as_ref(), program) {
            // UNIT-13: keep a reference at each declaration boundary.
            // Two fields sharing a prior constant must not double its tree.
            // This also preserves its declared parent or nullable type.
            // A box or collection can hide the same shared struct.
            Ok(value) if contains_record(&value) || awaits_fields(&value, ty.as_ref()) => {
                // LEX-12, EXPR-6: a folded field knows which operands ran.
                // Scan the source only if evaluation was incomplete.
                let mut read = named(ty, worked_out(&value).then_some(needs_offset));
                if let ConstantValue::Named { shape, .. } = &mut read.value {
                    *shape = collection_shape(value);
                }
                Ok(read)
            }
            // A dictionary that is not worked out is held by its name
            // (UNIT-13): its entries are of its type.
            Ok(value)
                if matches!(ty.as_ref().map(non_null), Some(Type::Dict { .. }))
                    && !worked_out(&value) =>
            {
                parts::work_out(expression, &inner);
                Ok(named(ty, None))
            }
            // One this reader does not work out is not taken as known:
            // it is no value a generic value argument may be given
            // (GEN-8), as the same expression written in place is not.
            Ok(ConstantValue::Unevaluated) => Ok(Typed {
                needs_offset,
                ..Typed::unevaluated(ty)
            }),
            // TYPE-8, GEN-5k: naming a projected box must preserve
            // its source key and presence through optional conversions.
            Ok(value) if value.is_box_projection() => Ok(Typed::of(value, ty)),
            // A part of a constant that a call computes: this one is
            // held by its name too.
            Ok(ConstantValue::Field(..) | ConstantValue::Entry(..)) => Ok(named(ty, None)),
            Ok(ConstantValue::Octets { read, octets })
                if matches!(*read, ConstantValue::Field(..) | ConstantValue::Entry(..)) =>
            {
                let mut read = named(ty, None);
                read.value = parts::with_octets(read.value, octets);
                Ok(read)
            }
            // GEN-8: this one may be declared with a wider type than the
            // constant it names, `const M: Base<i64>? = CHILD`.
            Ok(value) => Ok(Typed {
                needs_offset,
                alias: matches!(value, ConstantValue::Named { .. })
                    .then_some((module, declaration)),
                ..Typed::of(value, ty)
            }),
            Err(Fault::NotConstant) => Ok(named(ty, None)),
            // What is wrong with a constant's own value is reported
            // where it is declared.
            Err(_) => Err(Fault::Reported),
        },
        Err(Fault::NotConstant) => {
            // UNIT-13: one that a value function computes has its value.
            let key = (module, declaration);
            // Keep the known parts even when the whole is held by name.
            computed::of_constant(key, expression, ty.as_ref(), &inner, |evaluated| {
                parts::work_out(expression, &inner);
                named(ty.clone(), evaluated)
            })
        }
        Err(_) => Err(Fault::Reported),
    }
}

/// TYPE-3, TYPE-5: whether a constant of the type `ty` holds a struct whose
/// inherited fields are not laid out yet. Its parts are then read from what its
/// declaration writes, as those of any other struct it holds are.
fn awaits_fields(value: &ConstantValue, ty: Option<&Type>) -> bool {
    has_deferred_type_query(value) && ty.is_some_and(|ty| ty.any_part(&struct_place, &|_| false))
}

/// TYPE-25: a record in a folded default still needs field projection.
pub(crate) fn contains_record(value: &ConstantValue) -> bool {
    computed::copied_parts(value).any(|part| matches!(part, ConstantValue::Struct(..)))
}

/// The type a constant's declaration, or a generic value parameter's,
/// writes, as far as it can be read before the program's types are:
/// a scalar, an enum, a struct with explicit arguments or none, a parameter,
/// and a nullable, list, set,
/// dictionary or tuple of those. `None` for any other. A constant's place is given
/// such a type; another is read when the types are. `written` is the
/// written type: its owner, that owner's body and its use there.
pub(crate) fn written_type(
    written: (OwnerId, &OwnerBody, Use),
    program: &Program,
    file: FileId,
    constants: &Constants,
) -> Option<Type> {
    let (owner, body, used) = written;
    let at = At { owner, body, used }.own();
    let part = |at: At| -> Option<Type> {
        written_type(
            (
                owner,
                body,
                crate::constant_terms::type_input(body, at.used)?,
            ),
            program,
            file,
            constants,
        )
    };
    match at.form() {
        WrittenForm::ScalarType => match at.term() {
            Term::Ref(NameKey::Builtin(word)) => Scalar::from_word(word).map(Type::Scalar),
            _ => None,
        },
        WrittenForm::NullableType => Some(Type::Nullable(Box::new(part(at)?))),
        WrittenForm::SetType => Some(Type::Set(Box::new(part(at)?))),
        WrittenForm::DictType => {
            let sides: Vec<Type> = written_inputs(at)
                .into_iter()
                .map(|side| {
                    let side = (owner, body, side.value);
                    written_type(side, program, file, constants)
                })
                .collect::<Option<_>>()?;
            let [key, value] = <[Type; 2]>::try_from(sides).ok()?;
            Some(Type::Dict {
                key: Box::new(key),
                value: Box::new(value),
            })
        }
        WrittenForm::ListType => {
            // TYPE-10: a size is an `i64` constant, or `unbounded`.
            let size = written_inputs(at)
                .into_iter()
                .map(|input| at.to(input.value))
                .find(|part| !crate::read::type_position(body, part.used))
                .map(|size| {
                    // Share the constants being followed so a constant
                    // whose type names itself, `const A: list<i64, A>`, ends.
                    let scope = Scope {
                        program,
                        file,
                        parameter: &|_| None,
                        arguments: &[],
                        type_packs: &[],
                        present: &[],
                        constants,
                    };
                    let value = read((owner, size.used), Some(&Type::Scalar(Scalar::I64)), &scope)
                        .unwrap_or(ConstantValue::Unknown);
                    crate::types::Constant {
                        text: source_text(program, size),
                        value,
                    }
                });
            Some(Type::list(part(at)?, size))
        }
        WrittenForm::TupleType => written_inputs(at)
            .into_iter()
            .map(|input| at.to(input.value))
            .filter(|element| crate::read::type_position(body, element.used))
            .map(|element| written_type((owner, body, element.used), program, file, constants))
            .collect::<Option<Vec<Type>>>()
            .map(Type::Tuple),
        WrittenForm::NamedType => parts::named_type(at, program, file, constants),
        _ => None,
    }
}

/// The text of the node `at` was made at, as its file writes it: what
/// the parser's tree holds of it, without the whitespace around it.
fn source_text(program: &Program, at: At) -> String {
    let span = at.origin().span;
    let file = at.body.key.file as usize;
    program
        .body_tree
        .files
        .get(file)
        .and_then(|header| {
            header
                .source
                .text()
                .get(span.start as usize..span.end as usize)
        })
        .map_or_else(
            || walk::text(at.body, at.used),
            |text| text.trim().to_string(),
        )
}
/// The ordinary type a constant is a value of, where its form says it
/// (GEN-13: `type(N)` of a value parameter). `None` for a constant whose
/// type its value does not settle: a list or a tuple holds elements of
/// no one declared type here, and one not worked out has none yet.
pub(crate) fn ordinary_type(program: &Program, value: &ConstantValue) -> Option<Type> {
    Some(match value {
        ConstantValue::Boxed(..) | ConstantValue::BoxRead(true, _) => Type::Scalar(Scalar::Any),
        ConstantValue::BoxRead(false, _) => Type::Nullable(Box::new(Type::Scalar(Scalar::Any))),
        ConstantValue::Int(_) => Type::Scalar(Scalar::I64),
        ConstantValue::Float(_) => Type::Scalar(Scalar::F64),
        ConstantValue::Bool(_) => Type::Scalar(Scalar::Bool),
        ConstantValue::Str(_) => Type::Scalar(Scalar::Str),
        ConstantValue::Duration(_) => Type::Scalar(Scalar::Duration),
        ConstantValue::Tenor(_) => Type::Scalar(Scalar::Tenor),
        ConstantValue::Temporal(parts) => Type::Scalar(temporal_type(parts)),
        ConstantValue::Member(MemberOf {
            of: Some(EnumOf { declared, .. }),
            ..
        }) => return Some(enum_type(program, *declared)),
        _ => return None,
    })
}

/// GEN-13b, EXPR-5: the type a generic value parameter written without one
/// is of where a call gives it `value`: [`ordinary_type`], and that of a
/// list of one type of element, of a tuple, of a `Type`, and of a module's
/// constant. `None` where the constant does not say.
pub(crate) fn given_type(program: &Program, value: &ConstantValue) -> Option<Type> {
    let of = |value| given_type(program, value);
    Some(match value {
        ConstantValue::PackKeyMembership { .. } => Type::Scalar(Scalar::Bool),
        ConstantValue::Type(_) | ConstantValue::InstanceTypeQuery { .. } => Type::TypeValue,
        ConstantValue::Struct(ty, _) => (**ty).clone(),
        ConstantValue::Tuple(values) => Type::Tuple(values.iter().map(of).collect::<Option<_>>()?),
        ConstantValue::List(values) => Type::list(shared_type(values.iter().map(of))?, None),
        ConstantValue::StringSet(_) => Type::Set(Box::new(Type::Scalar(Scalar::Str))),
        ConstantValue::Set(values, _) => Type::Set(Box::new(shared_type(values.iter().map(of))?)),
        ConstantValue::Dict(_, _) => Type::Dict {
            key: Box::new(shared_type(value.entries().map(|entry| of(entry.0)))?),
            value: Box::new(shared_type(value.entries().map(|entry| of(entry.1)))?),
        },
        ConstantValue::Octets { .. } => Type::Scalar(Scalar::Bytes),
        ConstantValue::Named {
            module,
            declaration,
            ..
        } => match program.modules[*module].details.get(*declaration)? {
            Detail::Constant(ty) => ty.clone(),
            _ => return None,
        },
        _ => return ordinary_type(program, value),
    })
}

/// The one type that all of `types` are. `None` for no types.
fn shared_type(mut types: impl Iterator<Item = Option<Type>>) -> Option<Type> {
    let first = types.next()??;
    (types.all(|ty| ty.as_ref() == Some(&first))).then_some(first)
}

/// The enum declared as `declaration` of `module`, as a type.
pub(crate) fn enum_type(program: &Program, (module, declaration): (usize, usize)) -> Type {
    Type::Named {
        widths: None,
        name: program.modules[module].declarations[declaration]
            .name
            .clone(),
        module,
        declaration,
        arguments: Vec::new(),
        kind: NamedKind::Enum,
    }
}

/// The members of an enum: each name and number. `None` before the
/// enum's members are read.
fn members(
    program: &Program,
    (module, declaration): (usize, usize),
) -> Option<&[crate::types::EnumMember]> {
    match program.modules.get(module)?.details.get(declaration)? {
        Detail::Enum(read) => Some(&read.members),
        _ => None,
    }
}

/// The enum declared as `declaration` of `module`, as a constant names it.
fn enum_of(program: &Program, (module, declaration): (usize, usize)) -> EnumOf {
    let unit = &program.modules[module];
    let declared = &unit.declarations[declaration];
    EnumOf {
        declared: (module, declaration),
        written: unit.qualified_declaration_name(&declared.name, declared.test_owner),
    }
}

/// The member `name` of the enum `of`, as a constant.
fn member_of(of: EnumOf, name: &str) -> ConstantValue {
    ConstantValue::Member(MemberOf {
        of: Some(of),
        name: name.to_string(),
    })
}

/// Every member of the enum `of`, as constants. `None` before they are read.
pub(crate) fn enum_values(program: &Program, of: (usize, usize)) -> Option<Vec<ConstantValue>> {
    let values = members(program, of)?
        .iter()
        .map(|member| member_of(enum_of(program, of), &member.name));
    Some(values.collect())
}

/// The member of the enum `of` named `name` (TYPE-7).
fn member_named(program: &Program, of: (usize, usize), name: &str) -> Result<ConstantValue, Fault> {
    match members(program, of) {
        Some(members) if !members.iter().any(|member| member.name == name) => {
            Err(Fault::NoMember(format!("`{name}`")))
        }
        Some(_) => Ok(member_of(enum_of(program, of), name)),
        None => Ok(ConstantValue::Unevaluated),
    }
}

/// The enum a lone name, or `alias::Name`, names.
fn names_enum(at: At, scope: &Scope) -> Option<(usize, usize)> {
    if at.form() != WrittenForm::Name {
        return None;
    }
    let (_, binding) = bound(at, scope)?;
    let Binding::Declarations {
        module,
        declarations,
    } = binding
    else {
        return None;
    };
    declarations.iter().copied().find_map(|declaration| {
        (scope.program.modules[*module].declarations[declaration].kind == DeclarationKind::Enum)
            .then_some((*module, declaration))
    })
}

/// `Mode.slow`, `alias::Mode.slow` (TYPE-7: "`Type.member` names one,
/// through an alias as `alias::Type.member`").
fn qualified_member(at: At, scope: &Scope) -> Result<Typed, Fault> {
    let base = operand(at, Operand::Base)
        .map(|input| at.to(input.value))
        .filter(|base| !base.missing())
        .ok_or(Fault::Reported)?;
    let Some(of) = names_enum(base, scope) else {
        // TYPE-2, LEX-12: a valid property of a zoned literal still
        // has a type when its offset is known only at runtime. EXPR-6
        // can then skip this read in a Boolean field initializer.
        if let Some(scalar) = computed::temporal_argument(at) {
            return Ok(Typed {
                needs_offset: true,
                ..Typed::unevaluated(Some(Type::Scalar(scalar)))
            });
        }
        // FN-1: "a field of ... a constant".
        return parts::part(at, scope);
    };
    // The member's name is the last token: any word (LEX-9).
    let member = walk::tokens(at.body, at.used)
        .last()
        .ok_or(Fault::Reported)?;
    Ok(Typed::of(
        member_named(scope.program, of, &member.text)?,
        Some(enum_type(scope.program, of)),
    ))
}

/// `Mode(1)`, `Mode("slow")`. TYPE-7: "A call of the enum's name
/// constructs a member. It takes one argument, by position, that is an
/// `i64` or a `str` ... `Side(1)` is the member whose number is 1, and
/// `Side("buy")` the member of that exact name. Construction is
/// checked: a constant that is no member's number or name rejects." A
/// call of anything else is no constant.
fn constructed_member(at: At, scope: &Scope) -> Result<Typed, Fault> {
    let Term::Apply {
        head: Head::Callable(callee),
        inputs,
    } = at.term()
    else {
        return Err(Fault::Reported);
    };
    let callee = at.to(*callee);
    if callee.missing() {
        return Err(Fault::Reported);
    }
    // A name nothing binds has been reported, or is left for the
    // prelude (UNIT-11).
    if callee.form() == WrittenForm::Name && bound(callee, scope).is_none() {
        return Err(Fault::Reported);
    }
    let Some(of) = names_enum(callee, scope) else {
        return Err(Fault::NotConstant);
    };
    let ty = enum_type(scope.program, of);
    // The written arguments: each an `Arg` of the call's list.
    let arguments: Vec<&Input> = inputs
        .iter()
        .filter(|input| at.body.origin(input.at).form == WrittenForm::Arg)
        .collect();
    // One argument with no name: anything else is reported where the
    // construction is typed.
    let ([argument], false) = (
        arguments.as_slice(),
        arguments.iter().any(|argument| {
            at.body
                .origin(argument.at)
                .tokens
                .iter()
                .any(|(_, token)| token.is_colon())
        }),
    ) else {
        return Err(Fault::Reported);
    };
    let given = at.to(argument.value);
    if given.missing() {
        return Err(Fault::Reported);
    }
    let given = value(given, None, scope)?;
    // TYPE-7, ERR-12: a nullable number or name constructs the same
    // member as its payload. A known null fails the read.
    let input = |ty: &Type| matches!(ty, Type::Scalar(Scalar::I64 | Scalar::Str));
    if let Some(known) = &given.ty
        && !unknown(known)
        && !input(known)
    {
        if !matches!(known, Type::Nullable(payload) if input(payload)) {
            return Ok(Typed::unevaluated(Some(ty)));
        }
        if matches!(given.value, ConstantValue::Null) {
            return Ok(Typed {
                failed: true,
                ..Typed::unevaluated(Some(ty))
            });
        }
    }
    let given = given.value;
    let Some(members) = members(scope.program, of) else {
        return Ok(Typed::unevaluated(Some(ty)));
    };
    let member = match given {
        // A member whose number is not known says nothing sure of which
        // numbers the enum has.
        ConstantValue::Int(number) if members.iter().all(|member| member.value.is_some()) => {
            members
                .iter()
                .find(|member| member.value == Some(number))
                .ok_or_else(|| Fault::NoMember(format!("numbered {number}")))?
        }
        ConstantValue::Str(name) => members
            .iter()
            .find(|member| member.name == name)
            .ok_or_else(|| Fault::NoMember(format!("named `{name}`")))?,
        // Of a generic value parameter: which member is known once it
        // is given a value.
        given @ (ConstantValue::Parameter { .. }
        | ConstantValue::Unary(..)
        | ConstantValue::Binary(..)
        | ConstantValue::Choice(..)
        | ConstantValue::Field(..)
        | ConstantValue::Entry(..)
        | ConstantValue::Constructed { .. }) => {
            return Ok(Typed::of(
                ConstantValue::Constructed {
                    of: enum_of(scope.program, of),
                    members: members
                        .iter()
                        .map(|member| (member.name.clone(), member.value))
                        .collect(),
                    from: Box::new(given),
                },
                Some(ty),
            ));
        }
        ConstantValue::Int(_)
        | ConstantValue::Named { .. }
        | ConstantValue::Unevaluated
        | ConstantValue::Unknown => return Ok(Typed::unevaluated(Some(ty))),
        // Of another type: reported where the construction is typed.
        _ => return Err(Fault::Reported),
    };
    Ok(Typed::of(
        member_of(enum_of(scope.program, of), &member.name),
        Some(ty),
    ))
}

/// EXPR-9: the first entry that supplies a type fixes the element type,
/// with numeric widening and the nullable form for a literal null.
pub(crate) fn sequence_element(known: &[&Type], has_null: bool) -> Option<Type> {
    let first = *known.first()?;
    let numbers = |ty: &Type| matches!(ty, Type::Scalar(Scalar::I64 | Scalar::F64));
    let ty = if known.iter().all(|ty| numbers(ty))
        && known.iter().any(|ty| **ty == Type::Scalar(Scalar::F64))
    {
        Type::Scalar(Scalar::F64)
    } else {
        first.clone()
    };
    Some(if has_null && !matches!(ty, Type::Nullable(_)) {
        Type::Nullable(Box::new(ty))
    } else {
        ty
    })
}

/// `[a, b]`: a list of constants, or a string set in a place for one.
fn sequence(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    if let Some(met) = &scope.constants.brackets
        && let Some(ty @ (Type::Set(_) | Type::Dict { .. })) = expected
        && scope.constants.following.borrow().is_empty()
    {
        met.borrow_mut().push((at.owner, at.used, ty.clone()));
    }
    // #4064: a declaration's own brackets, and not those of a constant it
    // names, are held for a dictionary as they read.
    let held = matches!(expected, Some(Type::Dict { .. }))
        && scope.constants.defer_type_queries
        && scope.constants.following.borrow().is_empty();
    let element = match expected {
        Some(Type::List { element, .. }) => Some(&**element),
        Some(ty @ Type::Set(element)) if **element == Type::Scalar(Scalar::Str) => {
            return string_set(at, ty, scope);
        }
        // Other sets and dictionaries are not worked out in brackets.
        Some(Type::Set(_) | Type::Dict { .. }) if !held => return Ok(Typed::unevaluated(None)),
        _ => None,
    };
    let mut values = Vec::new();
    let mut parts = Vec::new();
    let mut failed = false;
    let mut needs_offset = false;
    let mut mistyped = false;
    for entry in written_inputs(at) {
        let read = placed_value(at.to(entry.value), element, scope)?;
        failed |= read.failed;
        needs_offset |= read.needs_offset;
        mistyped |= read.mistyped
            || parts
                .first()
                .is_some_and(|first: &Typed| differ(&first.ty, &read.ty));
        values.push(match element {
            Some(element) => fit(read, Some(element), scope.program)?,
            None => {
                let value = read.value.clone();
                parts.push(read);
                value
            }
        });
    }
    // EXPR-9, TYPE-8: infer before recording a whole list as an any.
    // Keep the original parts for a later contextual fit (EXPR-5).
    let element = element.cloned().or_else(|| {
        let mut known = Vec::new();
        let mut has_null = false;
        for part in &parts {
            match part.ty() {
                // EXPR-9: [] needs a sibling's type. Do not let its
                // provisional list<Unknown> determine the outer box.
                Some(ty) if partly_unknown(ty) => continue,
                Some(ty) => known.push(ty),
                None if matches!(part.value, ConstantValue::Null) => has_null = true,
                None => return None,
            }
        }
        let inferred = sequence_element(&known, has_null)?;
        if known.len() == parts.len() && known.iter().all(|ty| **ty == inferred) {
            return Some(inferred);
        }
        values = parts
            .iter()
            .cloned()
            .map(|part| fit(part, Some(&inferred), scope.program))
            .collect::<Result<_, _>>()
            .ok()?;
        Some(inferred)
    });
    Ok(Typed {
        parts,
        needs_offset,
        failed,
        open: if held { Open::Brackets } else { Open::No },
        mistyped,
        ..Typed::of(
            ConstantValue::List(values),
            Some(Type::List {
                element: Box::new(element.unwrap_or(Type::Unknown)),
                size: None,
            }),
        )
    })
}

/// EXPR-9, UNIT-13: following a call gives an ordinary parameter or
/// local a value, but does not make a read of it a written constant.
fn reads_local(at: At, scope: &Scope) -> bool {
    scope.constants.followed.is_some()
        && walk::references(at.body, at.used).any(|used| {
            matches!(
                scope.program.binding_of(at.owner, used),
                Some(Binding::Local {
                    kind: LocalKind::Parameter | LocalKind::Let | LocalKind::Var,
                    ..
                })
            )
        })
}

/// EXPR-9: the set `{1, 2}` or the dictionary `{"a": 1}`, as `kind` says,
/// with each entry read as a value of what `expected` says of it. Every
/// entry is read: what is wrong with the first that is not right is the
/// fault.
fn braced(at: At, kind: Keyed, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    // A place of another type says nothing of the entries: `fit` rejects.
    let expected = expected.filter(|ty| matches!(ty, Type::Set(_) | Type::Dict { .. }));
    let sides = match expected {
        Some(Type::Set(element)) => [Some(&**element), None],
        Some(Type::Dict { key, value }) => [Some(&**key), Some(&**value)],
        _ => [None, None],
    };
    let mut written = Written::default();
    let mut fault = None;
    let mut entries = Vec::new();
    let mut mistyped = false;
    let mut needs_offset = false;
    let mut firsts = [None, None];
    for entry in written_inputs(at) {
        let entry = at.to(entry.value);
        let used = match kind {
            Keyed::Member => vec![entry.used],
            Keyed::Key => [Operand::Key, Operand::Value]
                .into_iter()
                .filter_map(|side| Some(operand(entry, side)?.value))
                .collect(),
        };
        let mut read = Vec::new();
        for (index, (used, expected)) in used.into_iter().zip(sides).enumerate() {
            let side = value(at.to(used), expected, scope).and_then(|side| {
                needs_offset |= side.needs_offset;
                mistyped |= side.mistyped || differ(&firsts[index], &side.ty);
                firsts[index].get_or_insert_with(|| side.ty.clone().unwrap_or(Type::Unknown));
                // With no type expected, the entry is given one later. That
                // may be a box, which tells two of different types apart.
                let Some(expected) = expected else {
                    return Ok((side.ty().and_then(Type::identity), side));
                };
                // TYPE-8: the fitted constant carries its own box tag.
                let failed = side.failed;
                let mut value = fit(side, Some(expected), scope.program)?;
                if holds_brackets(&value, expected) {
                    value = ConstantValue::Unevaluated;
                }
                let side = Typed {
                    failed,
                    ..Typed::of(value, Some(expected.clone()))
                };
                Ok((None, side))
            });
            match side {
                Ok((contained, side)) => {
                    let span = at.body.origin(at.to(used).own().used.at).span;
                    let again = Location::new(scope.file, span);
                    let local = index == 0 && reads_local(at.to(used), scope);
                    if index == 0
                        && !local
                        && let Some(first) = written.repeats(contained, &side.value, again)
                    {
                        fault.get_or_insert(Fault::Duplicate { kind, first, again });
                    }
                    read.push(Typed {
                        place: Some(EntryOrigin { at: again, local }),
                        ..side
                    });
                }
                Err(why) => {
                    fault.get_or_insert(why);
                }
            }
        }
        entries.push(read);
    }
    if let Some(fault) = fault {
        return Err(fault);
    }
    let failed = entries.iter().flatten().any(|side| side.failed);
    // The one type of the entries on one side, where they have one.
    let common = |side: usize| {
        let mut types = entries.iter().map(|entry| entry.get(side)?.ty.clone());
        let first = types.next()??;
        types.all(|ty| ty.as_ref() == Some(&first)).then_some(first)
    };
    let of = |side: usize| Box::new(common(side).unwrap_or(Type::Unknown));
    let ty = expected.cloned().unwrap_or_else(|| match kind {
        Keyed::Member => Type::Set(of(0)),
        Keyed::Key => Type::Dict {
            key: of(0),
            value: of(1),
        },
    });
    let parts: Vec<Typed> = match kind {
        Keyed::Member => entries.into_iter().flatten().collect(),
        Keyed::Key => entries.into_iter().map(pair).collect(),
    };
    let values = parts.iter().map(|part| part.value.clone()).collect();
    let places = parts.iter().filter_map(|part| part.place).collect();
    // EXPR-9, TYPE-8: Written checked the source types as well as the
    // values. Until fitting, two distinct typed nulls both read as Null.
    // Recheck in refitted once the destination type is known.
    let value = kind.collection(values, places, sides[0]);
    Ok(Typed {
        needs_offset,
        parts: if expected.is_none() {
            parts
        } else {
            Vec::new()
        },
        failed,
        mistyped,
        ..Typed::of(value, Some(ty))
    })
}

/// True where `value`, read for a place of type `of`, holds brackets for a
/// dictionary as they read ([`Open::Brackets`]). They are no dictionary, so
/// braces that hold them are not worked out (#4064).
fn holds_brackets(value: &ConstantValue, of: &Type) -> bool {
    match (value, of) {
        (_, Type::Nullable(inner)) => holds_brackets(value, inner),
        (ConstantValue::List(_), Type::Dict { .. }) => true,
        (ConstantValue::List(values), Type::List { element, .. }) => {
            values.iter().any(|value| holds_brackets(value, element))
        }
        (ConstantValue::Tuple(values), Type::Tuple(elements)) => {
            (values.iter().zip(elements)).any(|(value, element)| holds_brackets(value, element))
        }
        _ => false,
    }
}

/// The key and the value of a dictionary's entry, as the tuple a
/// [`ConstantValue::Dict`] holds it as.
fn pair(sides: Vec<Typed>) -> Typed {
    let types = sides.iter();
    let types = types.map(|side| side.ty.clone().unwrap_or(Type::Unknown));
    let ty = Type::Tuple(types.collect());
    let value = ConstantValue::Tuple(sides.iter().map(|side| side.value.clone()).collect());
    Typed {
        place: sides.first().and_then(|key| key.place),
        parts: sides,
        ..Typed::of(value, Some(ty))
    }
}

/// True where the braces `at` may name the fields of a struct,
/// `{width: 3}` (TYPE-5): a key is a plain name.
fn names_fields(at: At) -> bool {
    written_inputs(at).into_iter().any(|entry| {
        operand(at.to(entry.value), Operand::Key)
            .is_none_or(|key| walk::name(at.body, key.value).is_some())
    })
}

/// FN-8: a written `set<str>` gives the names its members hold. EXPR-9
/// rejects repeated constants even where another member is not worked
/// out. Keep the source location for a repeated member and store only
/// the string values for a complete set (UNIT-13).
fn string_set(at: At, ty: &Type, scope: &Scope) -> Result<Typed, Fault> {
    let element = Type::Scalar(Scalar::Str);
    let mut names = BTreeMap::new();
    let mut fault = None;
    let mut known = true;
    let mut failed = false;
    for entry in written_inputs(at) {
        let entry = at.to(entry.value);
        if entry.form() == WrittenForm::SequencePair {
            return Ok(Typed::unevaluated(None));
        }
        let read = value(entry, Some(&element), scope).and_then(|read| {
            failed |= read.failed;
            fit(read, Some(&element), scope.program)
        });
        match read {
            Ok(ConstantValue::Str(name)) => {
                let again = Location::new(scope.file, at.body.origin(entry.used.at).span);
                if let Some(first) = names.insert(name, again) {
                    return Err(Fault::Duplicate {
                        kind: Keyed::Member,
                        first,
                        again,
                    });
                }
            }
            Ok(_) => known = false,
            Err(why) => {
                fault.get_or_insert(why);
            }
        }
    }
    if let Some(fault) = fault {
        return Err(fault);
    }
    let value = if known {
        ConstantValue::StringSet(names.into_keys().collect())
    } else {
        ConstantValue::Unevaluated
    };
    Ok(Typed {
        failed,
        ..Typed::of(value, Some(ty.clone()))
    })
}

/// `(a, b)`: a tuple of constants.
fn tuple(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    let entries: Vec<At> = written_inputs(at)
        .into_iter()
        .map(|input| at.to(input.value))
        .collect();
    let elements = match expected {
        Some(Type::Tuple(elements)) if elements.len() == entries.len() => Some(elements),
        _ => None,
    };
    let mut values = Vec::new();
    let mut types = Vec::new();
    let mut parts = Vec::new();
    let mut failed = false;
    let mut needs_offset = false;
    let mut mistyped = false;
    for (index, entry) in entries.iter().enumerate() {
        let element = elements.map(|elements| &elements[index]);
        let read = placed_value(*entry, element, scope)?;
        failed |= read.failed;
        needs_offset |= read.needs_offset;
        mistyped |= read.mistyped;
        types.push(read.ty.clone());
        if element.is_none() {
            parts.push(read.clone());
        }
        values.push(fit(read, element, scope.program)?);
    }
    // A tuple is one of its length whatever its elements' types.
    let ty = match elements {
        Some(elements) => Type::Tuple(elements.clone()),
        None => Type::Tuple(
            types
                .into_iter()
                .map(|ty| ty.unwrap_or(Type::Unknown))
                .collect(),
        ),
    };
    Ok(Typed {
        parts,
        needs_offset,
        failed,
        mistyped,
        ..Typed::of(ConstantValue::Tuple(values), Some(ty))
    })
}

// ---- Symbols ----

/// What a symbol given configuration is, as a constant: no constant
/// where an entry of its configuration reads a local or a parameter,
/// `0 +{offset: n} 0`, and otherwise one not worked out.
fn configured_value(at: At, scope: &Scope, ty: Option<Type>) -> Result<Typed, Fault> {
    let Term::Apply { inputs, .. } = at.term() else {
        return Ok(Typed::unevaluated(ty));
    };
    let entries = inputs
        .iter()
        .filter(|input| matches!(input.role, Role::Configuration(_)))
        .map(|input| input.value);
    let runtime = walk::written(at.body, entries)
        .into_iter()
        .filter(|written| at.body.origin(written.site).form == WrittenForm::Name)
        .any(|written| {
            let used = at.to(Use {
                term: written.term,
                at: written.site,
            });
            matches!(
                bound(used, scope),
                Some((_, Binding::Local { kind, .. })) if *kind != LocalKind::GenericParameter
            )
        });
    if runtime {
        return Err(Fault::NotConstant);
    }
    Ok(Typed::unevaluated(ty))
}

/// `-x` or `!x`.
fn unary(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    let operator = match walk::tokens(at.body, at.used).next() {
        Some(token) if token.is_minus() => UnaryOperator::Negate,
        Some(token) if token.is_bang() => UnaryOperator::Not,
        _ => return Err(Fault::NotConstant),
    };
    // The operand: configuration, when the operator has some, stands
    // before it.
    let operand = operand(at, Operand::Sole)
        .map(|input| at.to(input.value))
        .filter(|operand| !operand.missing())
        .ok_or(Fault::Reported)?;
    let configured = walk::configured(at.body, at.used);
    // LEX-7: "Minus is an operator, not part of a numeric literal", and
    // the least `i64` is written as a minus before 2^63, which is itself
    // no `i64`.
    if operator == UnaryOperator::Negate
        && !configured
        && walk::is_least_magnitude(operand.body, operand.used)
    {
        return Ok(match expected.filter(|expected| is_float(expected)) {
            Some(_) => Typed::scalar(ConstantValue::Float(i64::MIN as f64), Scalar::F64),
            None => Typed {
                open: Open::Integer,
                ..Typed::scalar(ConstantValue::Int(i64::MIN), Scalar::I64)
            },
        });
    }
    let read = value(operand, numeric_hint(expected), scope)?;
    if configured {
        return configured_value(at, scope, read.ty);
    }
    // TYPE-14: "It does not make null an admitted value of unqualified
    // T": `-` and `!` take no `T?`, a `const A: i64? = 1` among them.
    if nullable(&read) || read.is_box() {
        return Ok(Typed::invalid_operation());
    }
    if operator == UnaryOperator::Not && has_deferred_type_query(&read.value) {
        return Ok(Typed::of(
            ConstantValue::DeferredTypeQuery(at.location(scope.file)),
            read.ty,
        ));
    }
    let value = negated_or_not(operator, &read.value);
    // EXPR-6: `!` requires a bool. Its operand's integer type cannot
    // make `!1` an integer expression.
    let not_bool = |ty: &Type| !unknown(ty) && *ty != Type::Scalar(Scalar::Bool);
    let of_no_bool = operator == UnaryOperator::Not && read.ty.as_ref().is_some_and(not_bool);
    let invalid_operands = read.invalid_operands || of_no_bool;
    // NUM-2: the negation of the least `i64` is no `i64`; OPS-10 and
    // TEN-2 say the same of a duration and a tenor counts.
    let fails = operator == UnaryOperator::Negate
        && matches!(value, ConstantValue::Unevaluated)
        && matches!(
            read.value,
            ConstantValue::Int(_) | ConstantValue::Duration(_) | ConstantValue::Tenor(_)
        );
    Ok(Typed {
        value,
        ty: read.ty,
        open: match read.open {
            Open::Integer => Open::Integer,
            _ => Open::No,
        },
        parts: Vec::new(),
        place: None,
        needs_offset: read.needs_offset,
        failed: read.failed || fails,
        invalid_operands,
        mistyped: read.mistyped || of_no_bool,
        alias: None,
    })
}

/// The operand's expected type, for a symbol whose result is of its
/// operands' type: an `f64` makes the integer literals under it `f64`
/// (EXPR-5). Nothing else is passed down, since `5m * 2` is a
/// `duration` of a duration and an `i64`.
fn numeric_hint(expected: Option<&Type>) -> Option<&Type> {
    expected.filter(|expected| is_float(expected))
}

/// One operation of a chain, `a + b + c`, with the hints for its operands.
struct Link<'b> {
    at: At<'b>,
    left: At<'b>,
    right: At<'b>,
    operator: BinaryOperator,
    hints: [NumericHint; 2],
}

/// The links of the chain `at`, a value of `expected`, outermost first. The
/// left operand of the last is the innermost. `next` gives the link that a
/// left operand is, if any. It is a loop, and not calls nested as deep as the
/// tree, which a chain may fill (`hgl_parser::Limits`).
fn links<'b>(
    at: At<'b>,
    expected: Option<&Type>,
    scope: &Scope,
    next: impl Fn(At<'b>) -> Option<At<'b>>,
) -> Result<Vec<Link<'b>>, Fault> {
    let mut links: Vec<Link> = Vec::new();
    let mut following = Some(at);
    while let Some(at) = following {
        let (left, right, operator) = operands(at)?;
        let outer = links.last().map(|link| link.hints[0].expected());
        let expected = outer.as_ref().map_or(expected, Option::as_ref);
        links.push(Link {
            hints: operand_hints(operator, expected, left, right, scope),
            at,
            left,
            right,
            operator,
        });
        following = next(left);
    }
    Ok(links)
}

/// `left op right`, and a chain of them, which is `(a + b) + c`, read from its
/// innermost left operand out. An operand that is itself nested, `(a + b)`, is
/// read by a call, as deep as the source nests.
fn binary(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    let links = links(at, expected, scope, |left| {
        (left.form() == WrittenForm::Binary).then(|| left.own())
    })?;
    let mut read = None;
    for link in links.into_iter().rev() {
        let left = match read {
            Some(left) => left,
            None => value(link.left, link.hints[0].expected().as_ref(), scope)?,
        };
        read = Some(joined(link.at, left, link.hints, scope)?);
    }
    read.ok_or(Fault::Reported)
}

/// The left and the right operand of the binary operation `at`, and
/// its operator.
fn operands<'b>(at: At<'b>) -> Result<(At<'b>, At<'b>, BinaryOperator), Fault> {
    let Term::Apply { head, .. } = at.term() else {
        // A binary expression the builder found no operator in: what
        // the parser's tree holds of it is its operands.
        return match at.term() {
            Term::Gap { surviving } if surviving.len() >= 2 => Err(Fault::NotConstant),
            _ => Err(Fault::Reported),
        };
    };
    let left = operand(at, Operand::Left).map(|input| at.to(input.value));
    let right = operand(at, Operand::Right).map(|input| at.to(input.value));
    let (Some(left), Some(right)) = (
        left.filter(|left| !left.missing()),
        right.filter(|right| !right.missing()),
    ) else {
        return Err(Fault::Reported);
    };
    let operator = match head {
        Head::Identity(CoreName::Binary(operator)) => Some(*operator),
        _ => None,
    }
    .ok_or(Fault::NotConstant)?;
    Ok((left, right, operator))
}

/// CTRL-10, GEN-5h: keep the type without a surrounding hint and
/// whether the place can still make an integer literal an f64.
struct OperandType {
    ty: Option<Type>,
    flexible: bool,
}

impl OperandType {
    fn integer_literal() -> Self {
        Self {
            ty: Some(Type::Scalar(Scalar::I64)),
            flexible: true,
        }
    }

    fn settled(ty: Option<Type>) -> Self {
        Self {
            ty,
            flexible: false,
        }
    }

    /// GEN-5h: classify only the final operands of a floating result.
    fn hint(&self, peer: &Self) -> NumericHint {
        if self.flexible {
            match peer.ty {
                Some(Type::Scalar(Scalar::F64)) => NumericHint::Plain,
                Some(Type::Scalar(Scalar::I64)) => NumericHint::Float,
                _ => NumericHint::Deferred,
            }
        } else if self.ty == Some(Type::Scalar(Scalar::I64)) {
            NumericHint::Plain
        } else {
            NumericHint::Float
        }
    }
}

/// EXPR-1, NUM-1: grouping and plain numeric negation keep the type.
fn numeric_base(mut at: At) -> At {
    at = at.to(walk::ungrouped(at.body, at.used));
    while at.form() == WrittenForm::Unary && !walk::configured(at.body, at.used) {
        let Some(input) = operand(at, Operand::Sole) else {
            break;
        };
        at = at.to(walk::ungrouped(at.body, input.value));
    }
    at
}

/// EXPR-5, CTRL-10: inspect arm types without evaluating guards,
/// statements or calls. Only the chosen arm runs.
fn operand_type(at: At, scope: &Scope) -> OperandType {
    let at = numeric_base(at);
    match at.term() {
        Term::Atom(Literal::Integer(_)) => OperandType::integer_literal(),
        Term::Atom(atom) => OperandType::settled(literal(atom).map(|(_, ty)| Type::Scalar(ty))),
        Term::Select {
            subject: None,
            arms,
        } => {
            let mut result = OperandType::integer_literal();
            for arm in arms {
                let next = computed::arm_type(at.to(arm.body).own(), scope);
                if result.flexible {
                    result = next;
                } else if !next.flexible && result.ty != next.ty {
                    return OperandType::settled(None);
                }
            }
            result
        }
        _ => OperandType::settled(computed::declared_operand_type(at, scope)),
    }
}

/// CTRL-10, OPS-1, NUM-1: keep the full type of each intermediate
/// operand. For example, duration // duration yields i64 while duration
/// / duration yields f64. Walk left-associated chains as in `binary`.
/// The ordinary folding path already computes these types as it goes.
fn arm_expression(at: At, scope: &Scope) -> OperandType {
    let mut at = numeric_base(at);
    let mut links = Vec::new();
    while at.form() == WrittenForm::Binary {
        let Ok((left, right, op)) = operands(at) else {
            return OperandType::settled(None);
        };
        links.push((op, right));
        at = numeric_base(left);
    }
    let mut kind = operand_type(at, scope);
    for (op, right) in links.into_iter().rev() {
        let rhs = arm_expression(right, scope);
        kind = OperandType::settled(binary_type(op, kind.ty.as_ref(), rhs.ty.as_ref()));
    }
    kind
}

/// EXPR-5: only the floating context widens an integer literal.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NumericHint {
    Plain,
    Float,
    /// Keep a literal exact until the peer's type is known.
    Deferred,
}

impl NumericHint {
    fn expected(self) -> Option<Type> {
        (self == Self::Float).then_some(Type::Scalar(Scalar::F64))
    }

    /// GEN-5h, GEN-7: only a syntactically flexible operand can be
    /// deferred. Its literal leaves still take the floating context
    /// when a symbolic guard has put them in a choice. Keep the guard
    /// and any pending failures intact for specialization.
    fn widen_deferred(self, read: &mut Typed) {
        fn widen(value: &mut ConstantValue) {
            match value {
                ConstantValue::Int(n) => *value = ConstantValue::Float(*n as f64),
                ConstantValue::Choice(parts) => {
                    let [_, yes, no] = &mut **parts;
                    widen(yes);
                    widen(no);
                }
                ConstantValue::Unary(UnaryOperator::Negate, inner) => widen(inner),
                _ => {}
            }
        }
        if self == Self::Deferred {
            widen(&mut read.value);
            read.ty = Some(Type::Scalar(Scalar::F64));
            read.open = Open::No;
        }
    }
}

/// GEN-5h, NUM-2: choose the hints before reading either operand.
/// R3 keeps a literal integer beside a float, including a symbolic one.
/// R7 widens both literals when two integers would give the wrong result
/// type. True division already gives f64 for two integers. Core has the mixed
/// candidates of `//` and `%` too, so they are read as `+` is.
fn operand_hints(
    operator: BinaryOperator,
    expected: Option<&Type>,
    left: At,
    right: At,
    scope: &Scope,
) -> [NumericHint; 2] {
    use BinaryOperator as Op;
    use NumericHint::Plain;
    if !expected.is_some_and(is_float) {
        return [Plain; 2];
    }
    match operator {
        Op::Add | Op::Subtract | Op::Multiply | Op::FloorDivide | Op::Modulo => {
            let (a, b) = (arm_expression(left, scope), arm_expression(right, scope));
            // GEN-5: an operation inside another is an operand, and is asked
            // for no type: `(1 - 2) * 0.5` is an `i64` beside an `f64`.
            let hint = |at: At, own: &OperandType, peer: &OperandType| {
                if operands(numeric_base(at)).is_ok() {
                    Plain
                } else {
                    own.hint(peer)
                }
            };
            [hint(left, &a, &b), hint(right, &b, &a)]
        }
        _ => [Plain; 2],
    }
}

/// `left op right` of the binary operation `at`, its left operand read
/// as `left`.
fn joined(at: At, left: Typed, hints: [NumericHint; 2], scope: &Scope) -> Result<Typed, Fault> {
    let (left_node, right_node, operator) = operands(at)?;
    let mut left = left;
    let right_hint = hints[1].expected();
    // EXPR-20: configured connectives are calls and evaluate both operands.
    if walk::configured(at.body, at.used) {
        let right = value(right_node, right_hint.as_ref(), scope)?;
        return configuration::configured_binary(at, scope, operator, left, right);
    }
    // EXPR-6: only the left operand decides whether to skip the right.
    let skip = skipping(operator);
    // OPS-12: two known scalars compare by the candidate selected before that.
    if skip.is_some() {
        left = selected_in(left, scope);
    }
    let skipped = matches!(left.value, ConstantValue::Bool(value) if skip == Some(value));
    // GEN-13, GEN-8c: the typer checks skipped operands separately.
    if skipped
        && let Some(calls) = &scope.constants.followed
        && calls.checked_owner == Some(at.owner)
    {
        calls.skip(right_node, scope.file);
        return Ok(left);
    }
    let may_skip = skipped || skip.is_some() && awaits_left(&left.value);
    let mut right = match value(right_node, right_hint.as_ref(), scope) {
        // EXPR-6, EXPR-9: a skipped literal contributes no evaluation fault.
        Err(Fault::Duplicate { .. }) if skipped && scope.constants.followed.is_some() => {
            return Ok(left);
        }
        // EXPR-6, GEN-2d: the call's type can be known without running it.
        // Keep the guard for substitution in a dependent default.
        Err(Fault::NotConstant) if may_skip && computed::boolean_call(right_node, scope) => {
            Typed::unevaluated(Some(Type::Scalar(Scalar::Bool)))
        }
        read => read?,
    };
    // GEN-5h: a compound operand whose type was unknown until folding
    // can itself be i64. Fit the other literal to the requested result
    // without running its guard or any of its statements again.
    if left.ty == Some(Type::Scalar(Scalar::I64)) && right.ty == left.ty {
        hints[0].widen_deferred(&mut left);
        hints[1].widen_deferred(&mut right);
    }
    if skipped && right.failed {
        right.value = left.value.clone();
        right.failed = false;
    }
    // TYPE-14: "It does not make null an admitted value of unqualified
    // T": core's operators take no `T?` operand, a `const A: i64? = 1`
    // among them, but `==` and `!=`, which compare two of a `T?`; "A T
    // is a value where a `T?` is expected", and so is `null`.
    let equality = matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual);
    let compares = equality
        || matches!(
            operator,
            BinaryOperator::Compare
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual
        );
    // OPS-12: a program may declare a candidate for two such types. Where this
    // reader cannot tell that it is selected, the typing pass may.
    let types = (left.ty.clone(), right.ty.clone());
    let declared = || declared_for(at, operator, &types, scope);
    let unchecked = || !operators_checked(scope.program, (at.owner, at.used));
    left.mistyped |= compares && differ(&left.ty, &right.ty) && declared().is_none() && unchecked();
    let mistyped = left.mistyped || right.mistyped;
    if !equality && (nullable(&left) || nullable(&right) || left.is_box() || right.is_box()) {
        let read = Typed::invalid_operation();
        return Ok(apart(read, mistyped, declared(), unchecked));
    }
    if operator == BinaryOperator::Compare
        && let Some(read) = scalar_outcome(&left.value, &right.value, scope)
    {
        return Ok(Typed { mistyped, ..read });
    }
    // EXPR-6: "The operands of `&&`, `||`, and `!` are bools."
    let boolean = Type::Scalar(Scalar::Bool);
    let other = |read: &Typed| {
        read.ty
            .as_ref()
            .is_some_and(|ty| !unknown(ty) && *ty != boolean)
    };
    if matches!(operator, BinaryOperator::And | BinaryOperator::Or)
        && (other(&left) || other(&right))
    {
        return Ok(Typed::invalid_operation());
    }
    // TYPE-8, OPS-2: the operands' declared types, read before each is made
    // the box it is compared as.
    let required = equality && compares_required_boxes(&left, &right);
    if equality {
        (left, right) = match equated(operator, (left_node, left), (right_node, right), scope) {
            Ok(operands) => operands,
            Err(settled) => {
                return Ok(Typed {
                    mistyped,
                    ..*settled
                });
            }
        };
        let boolean = Some(Type::Scalar(Scalar::Bool));
        if has_deferred_type_query(&left.value) || has_deferred_type_query(&right.value) {
            return Ok(Typed::of(
                ConstantValue::DeferredTypeQuery(at.location(scope.file)),
                boolean,
            ));
        }
    } else if matches!(operator, BinaryOperator::And | BinaryOperator::Or)
        && (has_deferred_type_query(&left.value) || has_deferred_type_query(&right.value))
    {
        return Ok(Typed::of(
            ConstantValue::DeferredTypeQuery(at.location(scope.file)),
            Some(boolean),
        ));
    }
    // LEX-12, EXPR-6: a checked `bool` that reads a literal with no offset has
    // no value, and none is needed where the left operand skips it, now or
    // once that is known.
    let left_out = may_skip
        && !worked_out(&right.value)
        && right.ty.as_ref() == Some(&boolean)
        && !right.failed
        && !mistyped
        && scope
            .constants
            .reads_left_out(scope.program, (at.owner, right_node.used));
    if left_out {
        let value = if skipped {
            left.value
        } else {
            let right = if worked_out_or_left_out(&right.value) {
                right.value
            } else {
                ConstantValue::Unevaluated
            };
            ConstantValue::Binary(operator, Box::new(left.value), Box::new(right))
        };
        return Ok(Typed {
            needs_offset: left.needs_offset || (!skipped && right.needs_offset),
            ..Typed::of(value, Some(boolean))
        });
    }
    if compares && let Some([of_left, of_right]) = operand_types(equality, &left, &right, scope) {
        left.value = with_type(of_left, left.value);
        right.value = with_type(of_right, right.value);
    }
    // EXPR-6, GEN-7l: an instance decides whether this operand is evaluated, so
    // its failure is held until then.
    if skip.is_some()
        && right.failed
        && !mistyped
        && right.ty.as_ref() == Some(&boolean)
        && crate::type_facts::symbolic(&left.value)
    {
        right.value = computed::failing();
        right.failed = false;
    }
    if waits_for_selection(operator, (&left, &right), scope) {
        // No candidate is read yet: the declarations are read first, and the
        // whole expression once more after them, as one with a `type(e)` is.
        if scope.constants.defer_type_queries {
            return Ok(Typed {
                mistyped,
                ..Typed::of(
                    ConstantValue::DeferredTypeQuery(at.location(scope.file)),
                    Some(boolean),
                )
            });
        }
        left.value = left.value.compared_operand();
        right.value = right.value.compared_operand();
    }
    let mut read = fold_binary(operator, left, right);
    if required {
        read.value = read.value.with_required_boxes();
    }
    if read.invalid_operands {
        return Ok(apart(read, mistyped, declared(), unchecked));
    }
    Ok(Typed { mistyped, ..read })
}

/// OPS-2, OPS-3: what `<=>` of two known scalars gives, a member of core's
/// `CmpResult`. NUM-5: a NaN is `unordered` beside any number. `None` where
/// the reader has no order for the two. GEN-5, OPS-12: where a program declares
/// a `compare_` that may take them, the comparison is held for the typing pass,
/// which selects the candidate ([`compared_read`]).
fn scalar_outcome(left: &ConstantValue, right: &ConstantValue, scope: &Scope) -> Option<Typed> {
    use ConstantValue as V;
    use std::cmp::Ordering;
    let program = scope.program;
    let number = |value: &V| matches!(value, V::Int(_) | V::Float(_));
    let nan = |value: &V| matches!(value, V::Float(value) if value.is_nan());
    let name = if number(left) && number(right) && (nan(left) || nan(right)) {
        "unordered"
    } else {
        match ordered(left, right)? {
            Ordering::Less => "less",
            Ordering::Equal => "equivalent",
            Ordering::Greater => "greater",
        }
    };
    let core = program.core()?;
    let declaration = (program.modules[core].declarations.iter()).position(|declared| {
        declared.kind == DeclarationKind::Enum && declared.name == "CmpResult"
    })?;
    let of = (core, declaration);
    let types = (given_type(program, left)?, given_type(program, right)?);
    let declared = may_compare(
        program,
        false,
        [&types.0, &types.1],
        scope.constants.left_out.borrow().candidates(),
    );
    let value = if declared {
        V::Binary(
            BinaryOperator::Compare,
            Box::new(left.clone()),
            Box::new(right.clone()),
        )
    } else {
        member_named(program, of, name).ok()?
    };
    Some(Typed::of(value, Some(enum_type(program, of))))
}

/// OPS-2, OPS-14: the declared types of the operands of a comparison, where
/// their values may not tell what compares them: `[C]` in a `list<Shape>` is no
/// list of the `Round` that `C` is, and a `compare_` that a program declares,
/// or an `eq_` or `ne_` for an `equality`, may take a collection or a part of
/// one. The comparison is then held for the typing pass with these types
/// ([`with_type`]). `None` where a fold, or the types of the values, have the
/// answer, and for a test against `null`, which selects no candidate (TYPE-14).
fn operand_types(equality: bool, left: &Typed, right: &Typed, scope: &Scope) -> Option<[Type; 2]> {
    use ConstantValue as V;
    let unfit =
        |read: &Typed| read.is_box() || matches!(read.value, V::Unevaluated | V::Unknown | V::Null);
    if unfit(left) || unfit(right) {
        return None;
    }
    let known =
        |read: &Typed| (read.ty.clone()).filter(|ty| !unknown(ty) && !partly_unknown(non_null(ty)));
    // EXPR-9: `[]` has the type of what is beside it.
    let types = match (known(left), known(right)) {
        (Some(left), Some(right)) => [left, right],
        (Some(ty), None) | (None, Some(ty)) => [ty.clone(), ty],
        (None, None) => return None,
    };
    let view = scope.constants.left_out.borrow();
    let declared = |ty: &Type| may_compare(scope.program, equality, [ty, ty], view.candidates());
    let held = (types.iter()).any(|ty| compared_by_type(scope.program, ty, true, &declared));
    held.then_some(types)
}

/// Whether only the type `ty` tells what compares two values of it: it is or
/// holds an abstract struct (TYPE-3), or a candidate that a program `declared`
/// may take a collection or a part of one. `whole` is the operand itself: one
/// scalar, enum or concrete struct tells its own type.
fn compared_by_type(
    program: &Program,
    ty: &Type,
    whole: bool,
    declared: &dyn Fn(&Type) -> bool,
) -> bool {
    let part = |ty: &Type| compared_by_type(program, ty, false, declared);
    match ty {
        Type::Nullable(of) => compared_by_type(program, of, whole, declared),
        Type::List { element, .. } => declared(ty) || part(element),
        Type::Tuple(parts) => declared(ty) || parts.iter().any(part),
        Type::Dict { value, .. } => declared(ty) || part(value),
        Type::Set(_) => declared(ty),
        Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } if parts::abstract_struct(program, (*module, *declaration)) == Some(true) => true,
        Type::Scalar(_) | Type::Named { .. } => !whole && declared(ty),
        _ => false,
    }
}

/// An operand of a held comparison with its declared type: `[type, (value,)]`.
/// No list of a program is one: its elements are of one type, and none has both
/// a `Type` and a tuple as its values. A `null` beside a `Type` is a
/// `list<Type?>` (TYPE-14, TYPE-18), so the value is never an element itself.
/// Parameters in both are given their arguments as in any other list.
fn with_type(ty: Type, value: ConstantValue) -> ConstantValue {
    ConstantValue::List(vec![
        ConstantValue::Type(Box::new(ty)),
        ConstantValue::Tuple(vec![value]),
    ])
}

/// The declared type and the value of an operand that [`with_type`] made.
fn typed_operand(operand: &ConstantValue) -> Option<(&Type, &ConstantValue)> {
    let ConstantValue::List(parts) = operand else {
        return None;
    };
    let [ConstantValue::Type(ty), ConstantValue::Tuple(held)] = parts.as_slice() else {
        return None;
    };
    let [value] = held.as_slice() else {
        return None;
    };
    Some((ty, value))
}

/// `read`, an operation that core's operators do not take. A candidate that a
/// program declares gives it the type `declared` (OPS-12). It is `mistyped`
/// where an operand is, and where no candidate is known and no later check of
/// it is made: `unchecked`.
fn apart(
    read: Typed,
    mistyped: bool,
    declared: Option<Type>,
    unchecked: impl FnOnce() -> bool,
) -> Typed {
    match declared {
        Some(ty) => Typed {
            failed: read.failed,
            mistyped,
            ..Typed::unevaluated(Some(ty))
        },
        None => Typed {
            mistyped: mistyped || unchecked(),
            ..read
        },
    }
}

/// GEN-5, OPS-12: whether `left operator right`, two scalars or two members of
/// an enum, waits until a candidate is selected: the program declares a
/// `compare_`, or for `==` and `!=` an `eq_` or a `ne_`, that may take the two.
/// Each has a value, or is given one by an instance.
fn waits_for_selection(
    operator: BinaryOperator,
    (left, right): (&Typed, &Typed),
    scope: &Scope,
) -> bool {
    use BinaryOperator as Op;
    let equality = matches!(operator, Op::Equal | Op::NotEqual);
    let order = matches!(
        operator,
        Op::Less | Op::LessEqual | Op::Greater | Op::GreaterEqual
    );
    let valued = |read: &Typed| {
        !matches!(
            read.value,
            ConstantValue::Unevaluated | ConstantValue::Unknown
        )
    };
    if !(equality || order) || !valued(left) || !valued(right) {
        return false;
    }
    let known = |read: &Typed| {
        let ty = read.ty.as_ref().map(non_null)?;
        (!unknown(ty)).then(|| ty.clone())
    };
    let ty = match (known(left), known(right)) {
        (Some(left), Some(right)) if left != right => return false,
        (left, right) => left.or(right),
    };
    operator_calls::may_select(scope.program, equality, ty.as_ref())
}

/// [`declared_result`] of the operation at `at`, with operands of the types
/// `types`, by the candidates that `scope` sees.
fn declared_for(
    at: At,
    operator: BinaryOperator,
    types: &(Option<Type>, Option<Type>),
    scope: &Scope,
) -> Option<Type> {
    let (Some(left), Some(right)) = types else {
        return None;
    };
    declared_result(
        scope.program,
        (at.owner, at.used),
        operator,
        (left, right),
        scope.constants.left_out.borrow().candidates(),
        &|written, file| written_type(written, scope.program, file, scope.constants),
    )
}

/// EXPR-6: whether `left`, the left operand of an `&&` or `||`, may come to a
/// value that skips the right one.
fn awaits_left(left: &ConstantValue) -> bool {
    !matches!(
        left,
        ConstantValue::Bool(_) | ConstantValue::Unevaluated | ConstantValue::Unknown
    )
}

/// Fold two checked operands, retaining the literal widening options
/// (EXPR-5) and any required-constant failure (ERR-9).
fn fold_binary(operator: BinaryOperator, left: Typed, right: Typed) -> Typed {
    // NUM-2, GEN-5: keep integers that operand_hints did not widen.
    let arithmetic = matches!(
        operator,
        BinaryOperator::Add
            | BinaryOperator::Subtract
            | BinaryOperator::Multiply
            | BinaryOperator::Divide
            | BinaryOperator::FloorDivide
            | BinaryOperator::Modulo
    );
    let ty = binary_type(operator, left.ty.as_ref(), right.ty.as_ref());
    // NUM-1, OPS-1: distinguish incompatible scalar operands such as
    // 1 + "x" from a deferred operation on a type we do not yet know.
    let scalar = |read: &Typed| matches!(read.ty, Some(Type::Scalar(_)));
    let invalid_operands = left.invalid_operands
        || right.invalid_operands
        || (arithmetic && ty.is_none() && scalar(&left) && scalar(&right));
    let value = combined(operator, &left.value, &right.value);
    // Integer literals joined by core's arithmetic are an `f64` where
    // one is expected (EXPR-5), and that `f64` arithmetic is the integer
    // arithmetic where each operand and the result is exact as an `f64`,
    // within 2^53. Past that the two may differ, and the place must be
    // known as the literals are read (`numeric_hint`).
    let exact = |value: &ConstantValue| matches!(value, ConstantValue::Int(value) if value.unsigned_abs() <= 1 << 53);
    let open = match (operator, left.open, right.open) {
        (
            BinaryOperator::Add
            | BinaryOperator::Subtract
            | BinaryOperator::Multiply
            | BinaryOperator::FloorDivide
            | BinaryOperator::Modulo,
            Open::Integer,
            Open::Integer,
        ) if exact(&left.value) && exact(&right.value) && exact(&value) => Open::Integer,
        _ => Open::No,
    };
    // For a short-circuiting operator with an unresolved left value,
    // failure on the right is conditional until the left value is known.
    let evaluates_right = match operator {
        BinaryOperator::And => matches!(left.value, ConstantValue::Bool(true)),
        BinaryOperator::Or => matches!(left.value, ConstantValue::Bool(false)),
        _ => true,
    };
    // OPS-1: the count alone can invalidate repetition, even if the
    // reader has not materialized the string (for example, another product).
    let negative = |read: &Typed| matches!(read.value, ConstantValue::Int(n) if n < 0);
    let needs_offset = left.needs_offset || (evaluates_right && right.needs_offset);
    let negative_repetition = operator == BinaryOperator::Multiply
        && ty == Some(Type::Scalar(Scalar::Str))
        && (negative(&left) || negative(&right));
    // LEX-12: a failure of the operation itself waits for both operands.
    let failed = left.failed
        || (evaluates_right && right.failed)
        || (!needs_offset
            && (negative_repetition
                || (matches!(value, ConstantValue::Unevaluated)
                    && fails(operator, &left.value, &right.value))));
    Typed {
        value,
        ty,
        open,
        parts: Vec::new(),
        place: None,
        failed,
        needs_offset,
        invalid_operands,
        mistyped: left.mistyped || right.mistyped,
        alias: None,
    }
}

/// TYPE-8, OPS-2: whether `==` of the two compares them as two `any`: one is
/// a box, and no box among them is, or may be, an `any?`.
fn compares_required_boxes(left: &Typed, right: &Typed) -> bool {
    let any = Type::Scalar(Scalar::Any);
    let boxes = || [left, right].into_iter().filter(|read| read.is_box());
    boxes().next().is_some() && boxes().all(|read| read.ty.as_ref() == Some(&any))
}

/// TYPE-8: prepare the two operands of a single equality test.
fn comparison_operands(mut left: Typed, mut right: Typed) -> Option<(Typed, Typed)> {
    // TYPE-8: fit both operands before folding, including symbolic
    // operands that will only be compared after substitution.
    if left.is_box() || right.is_box() {
        if left.unresolved_box_choice() || right.unresolved_box_choice() {
            return None;
        }
        let optional = [&left, &right]
            .iter()
            .any(|read| read.is_box() && nullable(read));
        left = left.comparison_operand(optional);
        right = right.comparison_operand(optional);
    }
    Some((left, right))
}

/// The operands of `==` or `!=`, each written at its node, as the values
/// the operation compares. What it comes to instead where their kinds
/// settle it, or where no `==` takes the two.
fn equated(
    operator: BinaryOperator,
    (left_node, mut left): (At, Typed),
    (right_node, mut right): (At, Typed),
    scope: &Scope,
) -> Result<(Typed, Typed), Box<Typed>> {
    // GEN-17: a positional key differs from a name. Ordinary `i64`
    // and `str` values still need the same scalar type for equality.
    if different_pack_key_kinds(&left.value, &right.value)
        && (is_pack_key(left_node, scope) || is_pack_key(right_node, scope))
    {
        return Err(Box::new(Typed::scalar(
            ConstantValue::Bool(operator == BinaryOperator::NotEqual),
            Scalar::Bool,
        )));
    }
    // TYPE-7: an implied member is of the enum its place expects:
    // `Mode.fast == .slow` compares two of `Mode`, as core's `==`
    // is selected for them, and `[Mode.fast] == [.slow]` two lists
    // of them. Implied members on both sides, or one beside no
    // enum's value or naming no member of it, are of no type `==`
    // takes (OPS-2), and not worked out.
    let untyped = || Box::new(Typed::unevaluated(Some(Type::Scalar(Scalar::Bool))));
    match (implies(&left.value), implies(&right.value)) {
        (true, true) => return Err(untyped()),
        (true, false) => left = implied(left, &right, scope.program).ok_or_else(untyped)?,
        (false, true) => right = implied(right, &left, scope.program).ok_or_else(untyped)?,
        (false, false) => {}
    }
    let (left, right) = comparison_operands(left, right).ok_or_else(untyped)?;
    // OPS-2: "`==` and `!=` compare two values of one type", and so
    // of two whose types are known, a generic value parameter's
    // among them: `N == "a"` with `const N: i64` is of none.
    if let (Some(left), Some(right)) = (&left.ty, &right.ty)
        && !one_scalar_type(left, right)
    {
        return Err(untyped());
    }
    Ok((left, right))
}

/// GEN-3: the generic bindings a written expression reads.
pub(crate) fn generic_reads(
    program: &Program,
    (owner, used): (OwnerId, Use),
) -> impl Iterator<Item = Location> + '_ {
    let body = program.body_tree.owner(owner);
    walk::references(body, used).filter_map(move |used| match program.binding_of(owner, used) {
        Some(Binding::Local {
            at,
            kind: LocalKind::GenericParameter,
        }) => Some(*at),
        _ => None,
    })
}

/// GEN-6e, GEN-6f: a standalone candidate comparison selects a
/// candidate without supplying an omitted option.
pub(crate) fn value_offer_eligible(
    program: &Program,
    kind: DeclarationKind,
    operand: (OwnerId, Use),
    has_keys: bool,
    is_own: impl FnMut(Location) -> bool,
) -> bool {
    has_keys
        || (kind.candidate().is_none()
            && !matches!(kind, DeclarationKind::NativeCandidateImplementation(_)))
        || generic_reads(program, operand).any(is_own)
}

/// GEN-3: whether two operands a `requires` compares are equal, by "the
/// `==` a program evaluates", with the arguments `scope` gives the
/// declaration's generic parameters. `None` where an operand is no
/// compile-time constant, or one not worked out.
pub(crate) fn equal(left: (OwnerId, Use), right: (OwnerId, Use), scope: &Scope) -> Option<bool> {
    let operator = BinaryOperator::Equal;
    let read = |used| {
        let node = at(scope.program, used).ok()?;
        Some((node, value(node, None, scope).ok()?))
    };
    let value = match equated(operator, read(left)?, read(right)?, scope) {
        // OPS-12: by the candidate that the operation selects where it is
        // written as one.
        Ok((left, right)) if waits_for_selection(operator, (&left, &right), scope) => {
            let [left, right] = [left, right].map(|read| read.value.compared_operand());
            let held = combined(operator, &left, &right);
            selected_in(Typed::scalar(held, Scalar::Bool), scope).value
        }
        Ok((left, right)) => combined(operator, &left.value, &right.value),
        Err(settled) => settled.value,
    };
    match value {
        ConstantValue::Bool(equal) => Some(equal),
        _ => None,
    }
}

/// GEN-3: evaluate a Boolean connective. A missing operand is distinct
/// from a written operand whose truth is still unknown.
pub(crate) fn requirement_connective(
    predicate: Predicate,
    mut operand: impl FnMut(Operand) -> Option<Option<bool>>,
) -> Option<bool> {
    let both = match predicate {
        Predicate::Not => return operand(Operand::Sole)?.map(|held| !held),
        Predicate::And => true,
        Predicate::Or => false,
        _ => return None,
    };
    let left = operand(Operand::Left)?;
    if left == Some(!both) {
        return left;
    }
    let right = operand(Operand::Right)?;
    if right == Some(!both) {
        return right;
    }
    left.zip(right).map(|_| both)
}

/// GEN-3: evaluate a closed Boolean requirement without treating its
/// predicate nodes as ordinary value expressions.
pub(crate) fn closed_requirement(used: (OwnerId, Use), scope: &Scope) -> Option<bool> {
    let node = at(scope.program, used).ok()?;
    let node = node.to(Use {
        term: node.used.term,
        at: node.body.term_site(node.used.term),
    });
    let child = |slot| Some((node.owner, operand(node, slot)?.value));
    match node.term() {
        Term::Apply {
            head: Head::Primitive(Primitive::Predicate(predicate)),
            ..
        } => match predicate {
            Predicate::Not | Predicate::And | Predicate::Or => {
                requirement_connective(*predicate, |slot| {
                    child(slot).map(|used| closed_requirement(used, scope))
                })
            }
            Predicate::Equal | Predicate::NotEqual => {
                let left = child(Operand::Left)?;
                let right = child(Operand::Right)?;
                let left = (left.0, walk::ungrouped(node.body, left.1));
                let right = (right.0, walk::ungrouped(node.body, right.1));
                Some(equal(left, right, scope)? == (*predicate == Predicate::Equal))
            }
            _ => None,
        },
        _ => match read(
            (node.owner, node.used),
            Some(&Type::Scalar(Scalar::Bool)),
            scope,
        )
        .ok()?
        {
            ConstantValue::Bool(value) => Some(value),
            _ => None,
        },
    }
}

/// True where `left op right` of these values has no value because it
/// fails when it is evaluated, and not because this reader does not
/// work it out: an `i64` result outside the `i64`s (NUM-2: "An
/// unrepresentable i64 result produces an HGL error"), a zero divisor
/// of two `i64`, two durations or a duration by a number under the
/// default `.fail` (NUM-12), a duration outside its range or scaled by
/// a NaN or an infinity, a date displacement outside the civil range
/// (OPS-10), and a tenor sum of two forms (TEN-2).
pub(crate) fn fails(operator: BinaryOperator, left: &ConstantValue, right: &ConstantValue) -> bool {
    use BinaryOperator as Op;
    use ConstantValue as V;
    // OPS-1: reject negative repetition without allocating the product.
    if let (Op::Multiply, V::Str(_), V::Int(count)) | (Op::Multiply, V::Int(count), V::Str(_)) =
        (operator, left, right)
    {
        return *count < 0;
    }
    if let (Op::Add | Op::Subtract, V::Temporal(date), V::Duration(_))
    | (Op::Add, V::Duration(_), V::Temporal(date)) = (operator, left, right)
    {
        return temporal_type(date) == Scalar::Date;
    }
    matches!(
        (operator, left, right),
        (
            Op::Add | Op::Subtract | Op::Multiply | Op::FloorDivide | Op::Modulo,
            V::Int(_),
            V::Int(_)
        ) | (
            Op::Add | Op::Subtract | Op::FloorDivide | Op::Modulo,
            V::Duration(_),
            V::Duration(_)
        ) | (
            Op::Multiply | Op::Divide,
            V::Duration(_),
            V::Int(_) | V::Float(_)
        ) | (Op::Multiply, V::Int(_) | V::Float(_), V::Duration(_))
            | (Op::Add | Op::Subtract, V::Tenor(_), V::Tenor(_))
            | (Op::Multiply, V::Tenor(_), V::Int(_))
            | (Op::Multiply, V::Int(_), V::Tenor(_))
    )
}

/// `read`, which holds an implied member, as a value of the type
/// `other` is of: `.slow` as `Mode.slow`, `[.slow]` as `[Mode.slow]`.
/// `Some` of it unchanged where `other`'s type is not known; `None`
/// where it is no value of that type, or still holds an implied member
/// (`[.slow]` beside a `list<_>`).
fn implied(read: Typed, other: &Typed, program: &Program) -> Option<Typed> {
    let Some(ty) = other.ty.as_ref().filter(|ty| !unknown(ty)) else {
        return Some(read);
    };
    let value = fit(read, Some(ty), program).ok()?;
    (!implies(&value)).then(|| Typed::of(value, Some(ty.clone())))
}

/// False where `left` and `right` are two scalar or named types that no
/// one `==` takes: `i64` and `str`, two enums. An `i64` and an `f64`
/// compare (OPS-2, "an `i64` with an `f64` included"), and a `T` with a
/// `T?` (TYPE-14). A collection's elements are held to one type by
/// `one_type`, as their values are known.
fn one_scalar_type(left: &Type, right: &Type) -> bool {
    let plain = |ty: &Type| match ty {
        Type::Nullable(inner) => (**inner).clone(),
        other => other.clone(),
    };
    let (left, right) = (plain(left), plain(right));
    let numeric = |ty: &Type| matches!(ty, Type::Scalar(Scalar::I64 | Scalar::F64));
    match (&left, &right) {
        (Type::Scalar(_) | Type::Named { .. }, Type::Scalar(_) | Type::Named { .. }) => {
            left == Type::Scalar(Scalar::Any)
                || (numeric(&left) && numeric(&right))
                || fits(&left, &right)
        }
        _ => true,
    }
}

/// Whether the types of two operands that a comparison takes are known not to
/// be one (OPS-2), in their elements too. A list is compared without its size.
fn differ(left: &Option<Type>, right: &Option<Type>) -> bool {
    fn apart(left: &Type, right: &Type) -> bool {
        match (left, right) {
            _ if unknown(left) || unknown(right) => false,
            (Type::Nullable(left), right) | (right, Type::Nullable(left)) => apart(left, right),
            (Type::List { element: left, .. }, Type::List { element: right, .. }) => {
                apart(left, right)
            }
            (Type::Tuple(left), Type::Tuple(right)) => {
                left.len() != right.len()
                    || (left.iter().zip(right)).any(|(left, right)| apart(left, right))
            }
            (Type::Scalar(_) | Type::Named { .. }, Type::Scalar(_) | Type::Named { .. }) => {
                !one_scalar_type(left, right)
            }
            _ => left != right,
        }
    }
    matches!((left, right), (Some(left), Some(right)) if apart(left, right))
}

/// True for `null` and for a value of a nullable type, `T?`.
fn nullable(read: &Typed) -> bool {
    matches!(read.value, ConstantValue::Null) || matches!(read.ty, Some(Type::Nullable(_)))
}

/// True where `value` is or holds an implied member, `.slow`, that is
/// not yet given its enum.
fn implies(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Member(member) => member.of.is_none(),
        ConstantValue::List(values)
        | ConstantValue::Tuple(values)
        | ConstantValue::Set(values, _)
        | ConstantValue::Dict(values, _) => values.iter().any(implies),
        _ => false,
    }
}

/// The type of `left op right`, from its operands' (OPS-1, NUM-1,
/// TEN-1). `None` where that is not known.
pub(crate) fn binary_type(
    operator: BinaryOperator,
    left: Option<&Type>,
    right: Option<&Type>,
) -> Option<Type> {
    let scalar = |ty: Option<&Type>| match ty {
        Some(Type::Scalar(scalar)) => Some(*scalar),
        _ => None,
    };
    let result = match (operator, scalar(left), scalar(right)) {
        (
            BinaryOperator::Equal
            | BinaryOperator::NotEqual
            | BinaryOperator::Less
            | BinaryOperator::LessEqual
            | BinaryOperator::Greater
            | BinaryOperator::GreaterEqual
            | BinaryOperator::And
            | BinaryOperator::Or,
            _,
            _,
        ) => Scalar::Bool,
        // NUM-1: "For i64 operands, `+`, `-`, `*`, `//`, and `%` return
        // i64"; for f64, f64; "Unconfigured mixed i64/f64 and f64
        // arithmetic returns f64".
        (
            BinaryOperator::Add
            | BinaryOperator::Subtract
            | BinaryOperator::Multiply
            | BinaryOperator::FloorDivide
            | BinaryOperator::Modulo,
            Some(Scalar::I64),
            Some(Scalar::I64),
        ) => Scalar::I64,
        (
            BinaryOperator::Add
            | BinaryOperator::Subtract
            | BinaryOperator::Multiply
            | BinaryOperator::FloorDivide
            | BinaryOperator::Modulo,
            Some(Scalar::I64 | Scalar::F64),
            Some(Scalar::F64),
        )
        | (
            BinaryOperator::Add
            | BinaryOperator::Subtract
            | BinaryOperator::Multiply
            | BinaryOperator::FloorDivide
            | BinaryOperator::Modulo,
            Some(Scalar::F64),
            Some(Scalar::I64),
        ) => Scalar::F64,
        // NUM-3: "Division whose numeric result is f64"; a duration by
        // a duration is an `f64` too (OPS-1).
        (
            BinaryOperator::Divide,
            Some(Scalar::I64 | Scalar::F64),
            Some(Scalar::I64 | Scalar::F64),
        )
        | (BinaryOperator::Divide, Some(Scalar::Duration), Some(Scalar::Duration)) => Scalar::F64,
        // OPS-1: duration, instant, and string arithmetic.
        (
            BinaryOperator::Add | BinaryOperator::Subtract,
            Some(Scalar::Duration),
            Some(Scalar::Duration),
        )
        | (
            BinaryOperator::Multiply | BinaryOperator::Divide,
            Some(Scalar::Duration),
            Some(Scalar::I64 | Scalar::F64),
        )
        | (BinaryOperator::Multiply, Some(Scalar::I64 | Scalar::F64), Some(Scalar::Duration))
        | (BinaryOperator::Modulo, Some(Scalar::Duration), Some(Scalar::Duration)) => {
            Scalar::Duration
        }
        // OPS-1: "`//` | `duration` by `duration` | `i64`".
        (BinaryOperator::FloorDivide, Some(Scalar::Duration), Some(Scalar::Duration)) => {
            Scalar::I64
        }
        (
            BinaryOperator::Add,
            Some(instant @ (Scalar::Datetime | Scalar::CivilDatetime | Scalar::ZonedDatetime)),
            Some(Scalar::Duration),
        )
        | (
            BinaryOperator::Add,
            Some(Scalar::Duration),
            Some(instant @ (Scalar::Datetime | Scalar::CivilDatetime | Scalar::ZonedDatetime)),
        )
        | (
            BinaryOperator::Subtract,
            Some(instant @ (Scalar::Datetime | Scalar::CivilDatetime | Scalar::ZonedDatetime)),
            Some(Scalar::Duration),
        ) => instant,
        (BinaryOperator::Add, Some(Scalar::Date), Some(Scalar::Duration | Scalar::Time))
        | (BinaryOperator::Add, Some(Scalar::Duration | Scalar::Time), Some(Scalar::Date))
        | (BinaryOperator::Subtract, Some(Scalar::Date), Some(Scalar::Duration)) => {
            Scalar::CivilDatetime
        }
        // TEN-1: `date + tenor` and `date - tenor` yield `date`.
        (
            BinaryOperator::Add | BinaryOperator::Subtract,
            Some(Scalar::Date),
            Some(Scalar::Tenor),
        ) => Scalar::Date,
        (BinaryOperator::Subtract, Some(Scalar::Datetime), Some(Scalar::Datetime))
        | (BinaryOperator::Subtract, Some(Scalar::Date), Some(Scalar::Date))
        | (BinaryOperator::Subtract, Some(Scalar::CivilDatetime), Some(Scalar::CivilDatetime)) => {
            Scalar::Duration
        }
        (BinaryOperator::Add, Some(Scalar::Str), Some(Scalar::Str))
        | (BinaryOperator::Multiply, Some(Scalar::Str), Some(Scalar::I64))
        | (BinaryOperator::Multiply, Some(Scalar::I64), Some(Scalar::Str)) => Scalar::Str,
        // TEN-2: tenor addition, subtraction, and integer scaling.
        (
            BinaryOperator::Add | BinaryOperator::Subtract,
            Some(Scalar::Tenor),
            Some(Scalar::Tenor),
        )
        | (BinaryOperator::Multiply, Some(Scalar::Tenor), Some(Scalar::I64))
        | (BinaryOperator::Multiply, Some(Scalar::I64), Some(Scalar::Tenor)) => Scalar::Tenor,
        // `<=>` gives a `CmpResult` (OPS-3), which `scalar_outcome` types.
        // Any other pairing has no constant result type here.
        _ => return None,
    };
    Some(Type::Scalar(result))
}

// A value is symbolic where any part of it is: `[N] == [1]` is
// worked out once `N` is given its value.
fn needs_evaluation(value: &ConstantValue) -> bool {
    use ConstantValue as V;
    match value {
        V::BoxRead(..)
        | V::Compared(..)
        | V::PackKeyMembership { .. }
        | V::Choice(..)
        | V::Parameter { .. }
        | V::Named { .. }
        | V::Constructed { .. }
        | V::Unary(..)
        | V::Binary(..)
        | V::Field(..)
        | V::Entry(..) => true,
        V::Struct(_, fields) => fields.iter().any(|(_, value)| needs_evaluation(value)),
        V::Boxed(_, value, _) => needs_evaluation(value),
        V::List(values) | V::Tuple(values) | V::Set(values, _) | V::Dict(values, _) => {
            values.iter().any(needs_evaluation)
        }
        _ => false,
    }
}

/// GEN-8, ERR-12: forwarding a checked box to an optional parameter
/// keeps the check. Repeated forwards need just one read in the key.
pub(crate) fn box_read(required: bool, value: ConstantValue) -> ConstantValue {
    if let ConstantValue::BoxRead(previous, source) = value {
        return ConstantValue::BoxRead(required || previous, source);
    }
    if required && matches!(value, ConstantValue::Null) {
        return ConstantValue::Unevaluated;
    }
    // TYPE-8, GEN-5k: lifting a present box and reading it back is
    // identity, even when the payload itself still needs evaluation.
    // EXPR-7: an entry or field can have either kind of source.
    // Use the conversion recorded while its declared type was available.
    if !value.is_present_box()
        && needs_evaluation(&value)
        && (required || !matches!(value, ConstantValue::Boxed(..)))
    {
        ConstantValue::BoxRead(required, Box::new(value))
    } else {
        value
    }
}

/// `left op right`, worked out where it can be: core's own arithmetic
/// on two constants (NUM-1, NUM-3, OPS-1, TEN-2). One that names a
/// generic value parameter is held as the expression it is, and worked
/// out when the parameter is given a value.
pub(crate) fn combined(
    operator: BinaryOperator,
    left: &ConstantValue,
    right: &ConstantValue,
) -> ConstantValue {
    use BinaryOperator as Op;
    use ConstantValue as V;
    // EXPR-6: "Boolean connectives short-circuit left to right": the
    // right operand of `false &&` and of `true ||` is not needed where
    // it is a parameter or a constant not yet given its value, which
    // `binary` holds to a `bool`. One not worked out stays so: it may
    // be an operation of no type (`1 + "a"`) as well as one that fails.
    match (operator, left, right) {
        (
            Op::And,
            V::Bool(false),
            V::Parameter { .. } | V::Named { .. } | V::Field(..) | V::Entry(..),
        ) => {
            return V::Bool(false);
        }
        (
            Op::Or,
            V::Bool(true),
            V::Parameter { .. } | V::Named { .. } | V::Field(..) | V::Entry(..),
        ) => return V::Bool(true),
        _ => {}
    }
    if matches!(left, V::Unknown) || matches!(right, V::Unknown) {
        return V::Unknown;
    }
    if matches!(left, V::Unevaluated) || matches!(right, V::Unevaluated) {
        return V::Unevaluated;
    }
    // EXPR-6, ERR-9: even a comparison between different payload types
    // must evaluate both operands. A lifted nullable may also be absent.
    if needs_evaluation(left) || needs_evaluation(right) {
        return V::Binary(operator, Box::new(left.clone()), Box::new(right.clone()));
    }
    // OPS-14: one held with the types of its operands waits for them.
    if operator.is_comparison() && typed_operand(left).is_some() && typed_operand(right).is_some() {
        return V::Binary(operator, Box::new(left.clone()), Box::new(right.clone()));
    }
    // OPS-2: a constructor retains its type, so its comparison must wait
    // for scoped selection even when all its fields are already known.
    if operator.is_comparison()
        && [left, right].into_iter().any(|operand| {
            computed::copied_parts(operand).any(|part| matches!(part, V::Struct(..)))
        })
    {
        return V::Binary(operator, Box::new(left.clone()), Box::new(right.clone()));
    }
    // NUM-5: "NaN is neither equal nor close to any value, including
    // itself", and core's comparisons are false for a NaN operand but
    // `!=`. A NaN is a constant, UNIT-13: "any two NaNs, `0.0 / 0.0`
    // among them, are one constant, though `==` holds for no NaN". It is
    // told here before a number is ordered.
    let number = |value: &ConstantValue| matches!(value, V::Int(_) | V::Float(_));
    let nan = |value: &ConstantValue| matches!(value, V::Float(value) if value.is_nan());
    if matches!(
        operator,
        Op::Equal | Op::NotEqual | Op::Less | Op::LessEqual | Op::Greater | Op::GreaterEqual
    ) && number(left)
        && number(right)
        && (nan(left) || nan(right))
    {
        return V::Bool(operator == Op::NotEqual);
    }
    // GEN-5, OPS-12: `<=>` has the value that its selected candidate gives,
    // which a fold without a scope cannot know ([`scalar_outcome`]).
    if operator == Op::Compare && (number(left) && number(right) || ordered(left, right).is_some())
    {
        return V::Binary(operator, Box::new(left.clone()), Box::new(right.clone()));
    }
    let worked_out = match (operator, left, right) {
        // OPS-2: "Numbers compare as the numeric contract says, an
        // `i64` with an `f64` included", and exactly (NUM-2).
        (Op::Equal, V::Int(_), V::Float(_)) | (Op::Equal, V::Float(_), V::Int(_)) => {
            ordered(left, right).map(|order| V::Bool(order.is_eq()))
        }
        (Op::NotEqual, V::Int(_), V::Float(_)) | (Op::NotEqual, V::Float(_), V::Int(_)) => {
            ordered(left, right).map(|order| V::Bool(order.is_ne()))
        }
        // OPS-2: "`==` and `!=` compare two values of one type"; two of
        // two types have no candidate, and are not worked out here.
        (Op::Equal | Op::NotEqual, _, _) if !one_type(left, right) => None,
        (Op::Equal, _, _) => left.equals(right).map(V::Bool),
        (Op::NotEqual, _, _) => left.equals(right).map(|equal| V::Bool(!equal)),
        (Op::And, V::Bool(left), V::Bool(right)) => Some(V::Bool(*left && *right)),
        (Op::Or, V::Bool(left), V::Bool(right)) => Some(V::Bool(*left || *right)),
        (Op::Less | Op::LessEqual | Op::Greater | Op::GreaterEqual, _, _) => ordered(left, right)
            .map(|order| {
                V::Bool(match operator {
                    Op::Less => order.is_lt(),
                    Op::LessEqual => order.is_le(),
                    Op::Greater => order.is_gt(),
                    _ => order.is_ge(),
                })
            }),
        _ => return constant_arithmetic(operator, left, right),
    };
    worked_out.unwrap_or(V::Unevaluated)
}

/// Fold arithmetic and string concatenation after both operands are known.
fn constant_arithmetic(
    operator: BinaryOperator,
    left: &ConstantValue,
    right: &ConstantValue,
) -> ConstantValue {
    use BinaryOperator as Op;
    use ConstantValue as V;
    let worked_out = match (operator, left, right) {
        // NUM-1: "For i64 operands, `+`, `-`, `*`, `//`, and `%` return
        // i64"; NUM-2: one that does not fit is an error, and no value.
        // "Integer floor division rounds toward negative infinity;
        // modulo has the divisor's sign when nonzero." A zero divisor of
        // two `i64` fails under the default `.fail` (NUM-12). `ok` makes
        // each fault a `None`: which one it was is not told here.
        (Op::Add, V::Int(left), V::Int(right)) => rules::add(*left, *right).ok().map(V::Int),
        (Op::Subtract, V::Int(left), V::Int(right)) => {
            rules::subtract(*left, *right).ok().map(V::Int)
        }
        (Op::Multiply, V::Int(left), V::Int(right)) => {
            rules::multiply(*left, *right).ok().map(V::Int)
        }
        (Op::FloorDivide, V::Int(left), V::Int(right)) => {
            rules::floor_divide(*left, *right).ok().map(V::Int)
        }
        (Op::Modulo, V::Int(left), V::Int(right)) => rules::modulo(*left, *right).ok().map(V::Int),
        // NUM-3: `/` of numbers is true division, an `f64`, under the
        // `ieee` zero policy by default: a finite nonzero numerator by a
        // zero is a signed infinity, and zero by zero a NaN, which is a
        // constant, the same as any NaN constant (UNIT-13).
        (Op::Divide, V::Int(left), V::Int(right)) => float(rules::divide(*left, *right)),
        // NUM-1, NUM-2: round only the result of mixed +, -, * and /.
        (Op::Add, V::Int(n), V::Float(x)) | (Op::Add, V::Float(x), V::Int(n)) => {
            float(rules::mixed::add(*n, *x))
        }
        (Op::Subtract, V::Int(n), V::Float(x)) => float(rules::mixed::subtract(*n, *x)),
        (Op::Subtract, V::Float(x), V::Int(n)) => float(rules::mixed::subtract_from(*x, *n)),
        (Op::Multiply, V::Int(n), V::Float(x)) | (Op::Multiply, V::Float(x), V::Int(n)) => {
            float(rules::mixed::multiply(*n, *x))
        }
        (Op::Divide, V::Int(n), V::Float(x)) => float(rules::mixed::divide(*n, *x)),
        (Op::Divide, V::Float(x), V::Int(n)) => float(rules::mixed::divide_by(*x, *n)),
        (Op::FloorDivide | Op::Modulo, V::Int(whole), V::Float(_)) => {
            return combined(operator, &V::Float(*whole as f64), right);
        }
        (Op::FloorDivide | Op::Modulo, V::Float(_), V::Int(whole)) => {
            return combined(operator, left, &V::Float(*whole as f64));
        }
        // NUM-1, NUM-12: the default IEEE policy includes zero and infinities.
        (Op::FloorDivide | Op::Modulo, V::Float(left), V::Float(right)) => float(match operator {
            Op::FloorDivide => rules::floor_divide_f64(*left, *right),
            _ => rules::modulo_f64(*left, *right),
        }),
        (Op::Add, V::Float(left), V::Float(right)) => float(left + right),
        (Op::Subtract, V::Float(left), V::Float(right)) => float(left - right),
        (Op::Multiply, V::Float(left), V::Float(right)) => float(left * right),
        (Op::Divide, V::Float(left), V::Float(right)) => float(left / right),
        // OPS-1: durations add and subtract, and a duration times an
        // `i64`, in either order, is a duration. OPS-10: one outside the
        // type's range is an error.
        (Op::Add, V::Duration(left), V::Duration(right)) => {
            left.checked_add(*right).map(V::Duration)
        }
        (Op::Subtract, V::Duration(left), V::Duration(right)) => {
            left.checked_sub(*right).map(V::Duration)
        }
        (Op::Multiply, V::Duration(left), V::Int(right))
        | (Op::Multiply, V::Int(right), V::Duration(left)) => {
            left.checked_mul(*right).map(V::Duration)
        }
        (Op::Divide, V::Duration(left), V::Int(right)) => {
            rounded_quotient(*left, *right).map(V::Duration)
        }
        // OPS-1, OPS-10: by an `f64` the same, from the exact value the
        // `f64` holds. The ratio of two durations is an `f64` (NUM-3),
        // under the `ieee` zero policy by default (NUM-12).
        (Op::Multiply, V::Duration(left), V::Float(right))
        | (Op::Multiply, V::Float(right), V::Duration(left)) => {
            scaled_duration(*left, *right).map(V::Duration)
        }
        (Op::Divide, V::Duration(left), V::Float(right)) => {
            divided_duration(*left, *right).map(V::Duration)
        }
        (Op::Divide, V::Duration(left), V::Duration(right)) => float(rules::divide(*left, *right)),
        // OPS-1: `//` of two durations is an `i64`, and `%` a duration,
        // "the duration left by the floor of their quotient" (OPS-13):
        // the count of microseconds two `i64` counts give.
        (Op::FloorDivide, V::Duration(left), V::Duration(right)) => {
            return combined(operator, &V::Int(*left), &V::Int(*right));
        }
        (Op::Modulo, V::Duration(left), V::Duration(right)) => {
            match combined(operator, &V::Int(*left), &V::Int(*right)) {
                V::Int(count) => Some(V::Duration(count)),
                _ => None,
            }
        }
        // OPS-10: a duration displaces a date from civil midnight.
        (Op::Add | Op::Subtract, V::Temporal(date), V::Duration(micros))
        | (Op::Add, V::Duration(micros), V::Temporal(date))
            if temporal_type(date) == Scalar::Date =>
        {
            displaced_date(date, *micros, operator).map(V::Temporal)
        }
        // TEN-2: "A sum, a difference, a negation, and a scaling apply
        // to each count. The operands of a sum or a difference are of
        // one form".
        (Op::Add, V::Tenor(left), V::Tenor(right)) => left.plus(*right).ok().map(V::Tenor),
        (Op::Subtract, V::Tenor(left), V::Tenor(right)) => left.minus(*right).ok().map(V::Tenor),
        (Op::Multiply, V::Tenor(tenor), V::Int(factor))
        | (Op::Multiply, V::Int(factor), V::Tenor(tenor)) => {
            tenor.times(*factor).ok().map(V::Tenor)
        }
        // OPS-1: "`+` | `str` and `str` | `str`".
        (Op::Add, V::Str(left), V::Str(right)) => Some(V::Str(format!("{left}{right}"))),
        _ => None,
    };
    worked_out.unwrap_or(V::Unevaluated)
}

/// True when `value` contains a `type(...)` query deferred from `read`
/// until declaration details, struct fields, and body locals exist (TYPE-18).
pub(crate) fn has_deferred_type_query(value: &ConstantValue) -> bool {
    contains_query(value, &|value| {
        matches!(
            value,
            ConstantValue::DeferredTypeQuery(_) | ConstantValue::DeferredDefaultQuery(_)
        )
    })
}

/// True when `ty` contains any deferred `type(...)` constant argument (TYPE-18).
pub(crate) fn type_has_deferred_query(ty: &Type) -> bool {
    ty.any_part(&|_| false, &|constant| {
        has_deferred_type_query(&constant.value)
    })
}

/// False for a constant expression whose value this compiler does not
/// work out, or one that holds such: `@2024-01-31 + 1M`. A generic
/// value parameter is valued where the declaration is called, and an
/// expression of one with it. A constant of a module is a compile-time
/// constant (UNIT-13) whatever its expression calls: one whose value is
/// not worked out here is held by its name (`ConstantValue::Named`), and
/// what is wrong with its expression is reported where it is declared.
/// LEX-12: one that reads a `zoned_datetime` with no offset is none.
pub(crate) fn worked_out(value: &ConstantValue) -> bool {
    every_part(value, &|part| {
        !matches!(
            part,
            ConstantValue::Named {
                offset_left_out: true,
                ..
            }
        )
    })
}

/// [`worked_out`], or not so only for what reads a `zoned_datetime` with no
/// offset (LEX-12): a constant's name, or the right operand that [`joined`]
/// keeps without a value. It has a type all the same, so `&&` and `||` may
/// skip it (EXPR-6).
fn worked_out_or_left_out(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Unevaluated => true,
        ConstantValue::Unary(_, operand) => worked_out_or_left_out(operand),
        ConstantValue::Binary(_, left, right) => {
            worked_out_or_left_out(left) && worked_out_or_left_out(right)
        }
        _ => every_part(value, &|_| true),
    }
}

/// Whether no part of `value` is without a value here, nor one that `holds`
/// refuses.
fn every_part(value: &ConstantValue, holds: &dyn Fn(&ConstantValue) -> bool) -> bool {
    let part = |value: &ConstantValue| every_part(value, holds);
    match value {
        ConstantValue::Unevaluated
        | ConstantValue::DeferredTypeQuery(_)
        | ConstantValue::DeferredDefaultQuery(_) => false,
        ConstantValue::Boxed(ty, value, _) => !type_has_deferred_query(ty) && part(value),
        ConstantValue::Struct(ty, fields) => {
            !type_has_deferred_query(ty) && fields.iter().all(|(_, value)| part(value))
        }
        ConstantValue::Type(ty) => !type_has_deferred_query(ty),
        ConstantValue::BoxRead(_, operand)
        | ConstantValue::Compared(operand)
        | ConstantValue::Unary(_, operand)
        | ConstantValue::Field(operand, _, _)
        | ConstantValue::Octets { read: operand, .. }
        | ConstantValue::PackKeyMembership { key: operand, .. }
        | ConstantValue::Constructed { from: operand, .. } => part(operand),
        ConstantValue::Binary(_, left, right)
        | ConstantValue::Entry(left, right, _)
        | ConstantValue::RangeLength(left, right) => part(left) && part(right),
        ConstantValue::Choice(parts) => parts.iter().all(part),
        ConstantValue::List(values)
        | ConstantValue::Tuple(values)
        | ConstantValue::Set(values, _)
        | ConstantValue::Dict(values, _) => values.iter().all(part),
        _ => holds(value),
    }
}

/// Whether braces in `untyped`, alone or in a list or a tuple, are not worked
/// out in `typed`, the same constant read in the type of its place. Brackets
/// for a set or a dictionary are no braces (#4064): with no type they read as
/// a list, and braces of strings as a [`ConstantValue::StringSet`].
pub(crate) fn braces_lost(untyped: &ConstantValue, typed: &ConstantValue) -> bool {
    match (untyped, typed) {
        (ConstantValue::Set(..) | ConstantValue::StringSet(_) | ConstantValue::Dict(..), typed) => {
            !worked_out(typed) && !has_deferred_type_query(typed)
        }
        (ConstantValue::List(untyped), ConstantValue::List(typed))
        | (ConstantValue::Tuple(untyped), ConstantValue::Tuple(typed)) => {
            (untyped.iter().zip(typed)).any(|(untyped, typed)| braces_lost(untyped, typed))
        }
        _ => false,
    }
}

/// GEN-8, GEN-18b: a pending law can occur inside a type constant
/// or any other composite offered for an omitted argument.
pub(crate) fn contains_unknown(value: &ConstantValue) -> bool {
    contains_query(value, &|part| matches!(part, ConstantValue::Unknown))
}

/// EXPR-6: the left operand with which `operator`, `&&` or `||`, does not
/// evaluate its right one. `None` for any other operator.
pub(crate) fn skipping(operator: BinaryOperator) -> Option<bool> {
    match operator {
        BinaryOperator::And => Some(false),
        BinaryOperator::Or => Some(true),
        _ => None,
    }
}

/// TYPE-7: the name of the one of `members` that an enum constructed from
/// `from` is: "`Side(1)` is the member whose number is 1, and
/// `Side("buy")` the member of that exact name". `Some(None)` where it
/// names no member or the ERR-12 read fails on null, and `None` where
/// the member is not known.
fn constructed<'m>(
    members: &'m [(String, Option<i64>)],
    from: &ConstantValue,
) -> Option<Option<&'m str>> {
    let named = match from {
        ConstantValue::Int(number) if members.iter().all(|(_, value)| value.is_some()) => {
            members.iter().find(|(_, value)| *value == Some(*number))
        }
        ConstantValue::Str(text) => members.iter().find(|(name, _)| name == text),
        ConstantValue::Null => return Some(None),
        _ => return None,
    };
    Some(named.map(|(name, _)| name.as_str()))
}

/// Evaluate one already selected concrete compare_ before body publication.
pub(crate) use computed::selected_comparison;
pub(crate) use parts::struct_argument;

/// Compare constructed or named values only after candidate selection, and
/// two scalars whose `<=>` is still held ([`scalar_outcome`]) or operands held
/// with their types ([`with_type`]).
fn has_comparison_operand(value: &ConstantValue) -> bool {
    computed::copied_parts(value).any(|part| {
        matches!(
            part,
            ConstantValue::Named { .. }
                | ConstantValue::Struct(..)
                | ConstantValue::Binary(BinaryOperator::Compare, _, _)
        ) || typed_operand(part).is_some()
    })
}

/// GEN-5, OPS-12: whether a comparison of two scalars in `value` waits for its
/// candidate ([`ConstantValue::Compared`]).
pub(crate) fn awaits_selection(value: &ConstantValue) -> bool {
    computed::copied_parts(value).any(|part| matches!(part, ConstantValue::Compared(_)))
}

/// GEN-3, OPS-12: whether `==` of the known scalar or enum member `value` is for
/// the scope to answer ([`equal`]): the program declares a candidate that may
/// take its type.
pub(crate) fn compares_in_scope(program: &Program, value: &ConstantValue) -> bool {
    ordinary_type(program, value)
        .is_some_and(|ty| operator_calls::may_select(program, true, Some(&ty)))
}

/// GEN-8c: whether a comparison of two scalars in `value` has both its
/// operands and no outcome: this compiler does not evaluate the candidate
/// selected for them. [`worked_out`] asks of the operands alone, so a place
/// that requires a constant asks this too.
pub(crate) fn unselected(value: &ConstantValue) -> bool {
    computed::copied_parts(value).any(|part| {
        part.scoped_comparison()
            .is_some_and(|(_, left, right)| !needs_evaluation(left) && !needs_evaluation(right))
    })
}

/// GEN-5, OPS-12: `read` with its comparisons of two scalars worked out by the
/// candidates that `scope` sees, once the declarations are read.
fn selected_in(read: Typed, scope: &Scope) -> Typed {
    if scope.constants.defer_type_queries || !awaits_selection(&read.value) {
        return read;
    }
    compared_in(read, scope)
}

/// GEN-5, OPS-12: `value`, whose parameters an instance has given, with its
/// comparisons of two scalars worked out. Any other value is unchanged.
pub(crate) fn scalars_compared(
    value: ConstantValue,
    program: &Program,
    constants: &Constants,
    select: CompareConstants,
) -> ConstantValue {
    if !awaits_selection(&value) {
        return value;
    }
    fold_instance_operation(value, program, constants, Some(select))
}

/// GEN-5, GEN-7: `value`, a constant in a type that an instance has placed,
/// with its comparisons of two scalars worked out. A type is one in every view
/// of the candidates (TST-1, UNIT-14), so the ordinary one selects, and what a
/// test declares changes no type of the code it tests. `None` for a constant
/// with no such comparison.
pub(crate) fn settled_in_type(value: &ConstantValue, program: &Program) -> Option<ConstantValue> {
    let select = program.comparisons.compare?;
    if !awaits_selection(value) {
        return None;
    }
    let constants = Constants::default();
    Some(scalars_compared(value.clone(), program, &constants, select))
}

/// Whether `value` holds a comparison of a constructed or named constant.
pub(crate) fn holds_comparison(value: &ConstantValue) -> bool {
    comparisons_in(value).next().is_some()
}

/// The operands of each comparison in `value` that has a constructed or named
/// constant on a side.
fn comparisons_in(value: &ConstantValue) -> impl Iterator<Item = [&ConstantValue; 2]> {
    computed::copied_parts(value).filter_map(|part| match part {
        ConstantValue::Binary(operator, left, right)
            if operator.is_comparison()
                && *operator != BinaryOperator::Membership
                && (has_comparison_operand(left) || has_comparison_operand(right)) =>
        {
            // The mark of a comparison of scalars is no part of its operand.
            Some([left, right].map(|operand| match &**operand {
                ConstantValue::Compared(operand) => &**operand,
                operand => operand,
            }))
        }
        _ => None,
    })
}

/// Whether `value` is an operation on a named constant, or a read of an entry
/// that a comparison of one decides: `XS[(if t == C { 0 } else { 1 })]`, itself
/// or in a part: `[(A == B)]`. Any other read of a part is kept as it is
/// (UNIT-13), and so is one whose comparison the fields do not tell (OPS-14).
fn awaits_folding(value: &ConstantValue, program: &Program) -> bool {
    match value {
        ConstantValue::Unary(..) | ConstantValue::Binary(..) | ConstantValue::Choice(..) => {
            has_comparison_operand(value)
        }
        ConstantValue::Entry(..) | ConstantValue::Field(..) => {
            holds_comparison(value) && comparisons_told(value, program)
        }
        ConstantValue::List(parts)
        | ConstantValue::Tuple(parts)
        | ConstantValue::Set(parts, _)
        | ConstantValue::Dict(parts, _) => parts.iter().any(|part| awaits_folding(part, program)),
        ConstantValue::Struct(_, fields) => {
            (fields.iter()).any(|(_, value)| awaits_folding(value, program))
        }
        ConstantValue::Boxed(_, of, _)
        | ConstantValue::BoxRead(_, of)
        | ConstantValue::Octets { read: of, .. }
        | ConstantValue::Constructed { from: of, .. } => awaits_folding(of, program),
        ConstantValue::RangeLength(lower, upper) => {
            awaits_folding(lower, program) || awaits_folding(upper, program)
        }
        _ => false,
    }
}

/// Whether `value` is an operation or the read of a part, and no composite that
/// holds one.
fn is_operation(value: &ConstantValue) -> bool {
    matches!(
        value,
        ConstantValue::Unary(..)
            | ConstantValue::Binary(..)
            | ConstantValue::Choice(..)
            | ConstantValue::Entry(..)
            | ConstantValue::Field(..)
    )
}

/// Whether the reader tells each comparison in `value` of a constructed or
/// named constant ([`parts::compares_every_part`]). OPS-2: its operands are of
/// one type, so the one whose type is known tells it. One that is an operation,
/// `(A == C) == true` or `(A <=> B) == .less`, is worked out first, and the
/// comparisons in it are asked of by themselves.
fn comparisons_told(value: &ConstantValue, program: &Program) -> bool {
    let told = |ty: &Type| parts::compares_every_part(program, ty);
    let told = |operand: &ConstantValue| match (typed_operand(operand), operand) {
        (Some((ty, _)), _) => Some(told(ty)),
        (None, ConstantValue::Unary(..) | ConstantValue::Binary(..)) => Some(true),
        (None, operand) => given_type(program, operand).map(|ty| told(&ty)),
    };
    comparisons_in(value).all(|operands| match operands.map(told) {
        [Some(left), Some(right)] => left && right,
        [Some(told), None] | [None, Some(told)] => told,
        [None, None] => false,
    })
}

/// OPS-2, UNIT-13: `value`, an argument of a declared type, with each `==` of
/// two struct constants worked out, now that the fields of structs are read.
/// `None` where one is left in it. One that names a generic parameter waits for
/// an instance (GEN-7).
pub(crate) fn settled_comparison(
    value: &ConstantValue,
    program: &Program,
    constants: &Constants,
) -> Option<ConstantValue> {
    if !holds_comparison(value)
        || crate::type_facts::symbolic(value)
        || !comparisons_told(value, program)
    {
        return None;
    }
    let select = program.comparisons.compare;
    let read = fold_instance_operation(value.clone(), program, constants, select);
    (!holds_comparison(&read)).then_some(read)
}

/// OPS-12: settle a scoped read and retain errors for its required place. A
/// composite that repeats a key or a member once its comparisons of struct
/// constants are worked out is kept as it was read: the check of its place tells
/// which, and a failure alone does not (EXPR-9, ERR-9). One with a comparison of
/// two scalars fails as an operation does.
pub(crate) fn compared_read(
    mut read: Typed,
    program: &Program,
    constants: &Constants,
    select: CompareConstants,
) -> Typed {
    if !awaits_folding(&read.value, program) && !awaits_selection(&read.value) {
        return read;
    }
    // EXPR-5: the place of a list may still give each of these its type.
    read.parts = (read.parts.into_iter())
        .map(|part| compared_read(part, program, constants, select))
        .collect();
    let value = parts::read_out(&read.value, program, constants, Some(select));
    if fails_when_given(&value, &|_| None) {
        if !is_operation(&read.value)
            && !awaits_selection(&read.value)
            && repeated_when_given(&read.value, &|_| None, (program, constants), Some(select))
                .is_some()
        {
            return read;
        }
        read.failed = true;
        read.value = ConstantValue::Unevaluated;
    } else {
        let value = value.substituted(&|_| None);
        if let ConstantValue::Member(MemberOf { of: Some(of), .. }) = &value {
            read.ty = Some(enum_type(program, of.declared));
        }
        read.value = value;
    }
    read
}

/// GEN-8c: whether `value`, a generic argument read with the comparisons its
/// scope selects ([`compared_read`]), still holds one that names no generic
/// parameter, itself or in a part. It then has no value to give a call. Each
/// part of a collection is evaluated, so one that waits for a parameter does
/// not excuse another: `[b, (A == B)]`. Any other operation on a constant that
/// has no value here, `N + 1`, is held as it is written (UNIT-13), and so is a
/// comparison that only waits for one ([`waits_for_a_constant`]). One of two
/// scalars that has both operands has no value either ([`unselected`]).
pub(crate) fn unsettled_comparison(
    value: &ConstantValue,
    program: &Program,
    constants: &Constants,
) -> bool {
    if unselected(value) {
        return true;
    }
    let unsettled = |value: &ConstantValue| unsettled_comparison(value, program, constants);
    match value {
        ConstantValue::List(parts)
        | ConstantValue::Tuple(parts)
        | ConstantValue::Set(parts, _)
        | ConstantValue::Dict(parts, _) => parts.iter().any(unsettled),
        ConstantValue::Struct(_, fields) => fields.iter().any(|(_, value)| unsettled(value)),
        ConstantValue::Boxed(_, value, _) => unsettled(value),
        _ => {
            let held = computed::copied_parts(value).any(|part| match part {
                ConstantValue::Binary(operator, left, right) => {
                    operator.is_comparison()
                        && *operator != BinaryOperator::Membership
                        && (*operator == BinaryOperator::Compare
                            || has_comparison_operand(left)
                            || has_comparison_operand(right))
                        && !waits_for_a_constant([left, right], program, constants)
                }
                _ => false,
            });
            held && !crate::type_facts::symbolic(value) && !has_deferred_type_query(value)
        }
    }
}

/// UNIT-13: whether a comparison of `operands` has no value only because one is
/// a constant that has none here, as where a generic call computes it. It is
/// then made when the program runs. Not so where an operand may be or hold a
/// struct, or where a program declares a candidate that may take it: what is
/// held does not say which one the scope selects (GEN-5, TST-1).
fn waits_for_a_constant(
    operands: [&ConstantValue; 2],
    program: &Program,
    constants: &Constants,
) -> bool {
    let waits = operands.map(|operand| unvalued_operand(operand, program, constants));
    matches!(waits, [Some(left), Some(right)] if left || right)
}

/// Whether the operand names a constant with no value here. `None` where more
/// than its value may decide a comparison of it ([`waits_for_a_constant`]).
fn unvalued_operand(
    operand: &ConstantValue,
    program: &Program,
    constants: &Constants,
) -> Option<bool> {
    let of = |operand: &ConstantValue| unvalued_operand(operand, program, constants);
    if typed_operand(operand).is_some() {
        return None;
    }
    match operand {
        ConstantValue::BoxRead(_, value)
        | ConstantValue::Boxed(_, value, _)
        | ConstantValue::Compared(value)
        | ConstantValue::Unary(_, value) => of(value),
        ConstantValue::Binary(operator, left, right) if !operator.is_comparison() => {
            Some(of(left)? | of(right)?)
        }
        ConstantValue::Named { .. } | ConstantValue::Field(..) | ConstantValue::Entry(..) => {
            let ty = parts::type_from_its_name(operand, program, constants)?;
            let structs = |part: &Type| {
                matches!(
                    part,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                )
            };
            let view = constants.left_out.borrow();
            // The other operand can be of another type.
            let declared = [[&ty, &Type::Unknown], [&Type::Unknown, &ty]]
                .into_iter()
                .any(|pair| may_compare(program, true, pair, view.candidates()));
            (!declared && !ty.any_part(&structs, &|_| false)).then_some(true)
        }
        _ => (!has_comparison_operand(operand)).then_some(false),
    }
}

/// [`compared_read`] with the comparison that the typing pass gave the
/// program. Before it has given one, no comparison is selected.
pub(crate) fn compared_in(read: Typed, scope: &Scope) -> Typed {
    match scope.program.comparisons.compare {
        Some(select) => compared_read(read, scope.program, scope.constants, select),
        None => read,
    }
}

/// GEN-8c: an operation on a named constant's field or entry can
/// become concrete after substitution. Keep a direct read by name
/// (UNIT-13), and retain failures for the argument diagnostic (ERR-9).
pub(crate) fn fold_instance_operation(
    value: ConstantValue,
    program: &Program,
    constants: &Constants,
    select: Option<CompareConstants>,
) -> ConstantValue {
    if !awaits_folding(&value, program) && !awaits_selection(&value) {
        return value;
    }
    let read = parts::read_out(&value, program, constants, select);
    if fails_when_given(&read, &|_| None) {
        return value;
    }
    read.substituted(&|_| None)
}

/// Read a projected boolean dictionary lookup and any operation over it.
/// GEN-17 can supply the boolean key, or a boolean in a tuple key, only
/// after pack projection.
pub(crate) fn fold_projected_entries(
    value: &ConstantValue,
    program: &Program,
) -> Option<ConstantValue> {
    (parts::has_boolean_index(value)
        && contains_query(value, &|part| matches!(part, ConstantValue::Named { .. })))
    .then(|| {
        let value = parts::read_out(value, program, &Constants::unscoped(), None);
        if fails_when_given(&value, &|_| None) {
            value
        } else {
            value.substituted(&|_| None)
        }
    })
}

/// Why `value`, with what `given` gives each generic value parameter in it,
/// has no value, where it has none. A part it reads of a constant is looked
/// for in what declares that ([`parts::read_out`]). GEN-7l, ERR-9: use
/// the same equality selection as specialization when revisiting a guard
/// whose selected arm failed. Early reads have no solver yet.
pub(crate) fn unvalued_when_given(
    value: &ConstantValue,
    given: &dyn Fn(Location) -> Option<ConstantValue>,
    known: (&Program, &Constants),
    select: Option<CompareConstants>,
) -> Option<Unvalued> {
    let placed = value.substituted(given);
    let repeated = || repeated_when_given(value, given, known, select).map(Unvalued::Repeats);
    if !worked_out(&placed) {
        return Some(repeated().unwrap_or_else(|| {
            if fails_when_given(value, given) {
                Unvalued::Fails
            } else {
                Unvalued::Unworked
            }
        }));
    }
    let read = parts::read_out(&placed, known.0, known.1, select);
    if fails_when_given(&read, &|_| None) {
        return Some(repeated().unwrap_or(Unvalued::Fails));
    }
    // GEN-8c: what waited for a parameter, `b && A == B`, can still hold a
    // comparison that has no value once the parameter is given.
    repeated().or_else(|| {
        (select.is_some() && unsettled_comparison(&read.substituted(&|_| None), known.0, known.1))
            .then_some(Unvalued::Unworked)
    })
}

/// What a call has `found` for the generic value parameter declared at a
/// place, of those at `own`.
pub(crate) fn given_to(
    own: &[Location],
    found: &[Option<Argument>],
) -> impl Fn(Location) -> Option<ConstantValue> {
    move |at| {
        let index = own.iter().position(|own| *own == at)?;
        match found.get(index)?.as_ref()? {
            Argument::Constant(constant) => Some(constant.value.clone()),
            Argument::Type(_) | Argument::NoResult => None,
        }
    }
}

/// GEN-2d, GEN-8c: why `default`, a generic value parameter's, has no value
/// with what `given` gives the parameters it names: `100 // parts` with
/// `parts` 0 fails (NUM-2, NUM-12), and `{N, 2}` with `N` 2 repeats a member
/// (EXPR-9). `None` where it has one, or is not worked out. One that fails
/// whatever the call gives, `10 // 0`, is reported where it is declared
/// (`signatures`).
pub(crate) fn default_failure(
    default: &ConstantValue,
    given: &dyn Fn(Location) -> Option<ConstantValue>,
    known: (&Program, &Constants),
    select: Option<CompareConstants>,
) -> Option<NoDefault> {
    // GEN-2d, CTRL-10: a default can contain the same guarded failure
    // as an explicit argument. An undecided choice alone is no failure.
    if select.is_some() {
        return match unvalued_when_given(default, given, known, select)? {
            Unvalued::Repeats(repeated) => Some(NoDefault::Repeats(repeated)),
            Unvalued::Fails => Some(NoDefault::Fails),
            Unvalued::Unworked => None,
        };
    }
    repeated_when_given(default, given, known, select)
        .map(NoDefault::Repeats)
        .or_else(|| fails_when_given(default, given).then_some(NoDefault::Fails))
}

/// The member or key that a set or a dictionary in `value` repeats, with
/// what `given` gives each generic value parameter in it (EXPR-9, GEN-7l).
pub(crate) fn repeated_when_given(
    value: &ConstantValue,
    given: &dyn Fn(Location) -> Option<ConstantValue>,
    known: (&Program, &Constants),
    select: Option<CompareConstants>,
) -> Option<Repeated> {
    let within = |value: &ConstantValue| repeated_when_given(value, given, known, select);
    let read = |value: &ConstantValue| {
        parts::read_out(&value.substituted(given), known.0, known.1, select)
    };
    let (kind, parts, places) = match value {
        ConstantValue::Set(parts, places) => (Keyed::Member, parts, places),
        ConstantValue::Dict(parts, places) => (Keyed::Key, parts, places),
        ConstantValue::Struct(_, fields) => {
            return fields.iter().find_map(|(_, value)| within(value));
        }
        ConstantValue::List(parts) | ConstantValue::Tuple(parts) => {
            return parts.iter().find_map(within);
        }
        ConstantValue::Unary(_, operand)
        | ConstantValue::Field(operand, _, _)
        | ConstantValue::Boxed(_, operand, _)
        | ConstantValue::BoxRead(_, operand)
        | ConstantValue::Compared(operand)
        | ConstantValue::Constructed { from: operand, .. } => return within(operand),
        // EXPR-6: what `&&` or `||` skips is not evaluated.
        ConstantValue::Binary(operator, left, right) => {
            let skips = skipping(*operator).is_some_and(|skips| {
                !matches!(read(left).substituted(&|_| None), ConstantValue::Bool(value) if value != skips)
            });
            return within(left).or_else(|| within(right).filter(|_| !skips));
        }
        ConstantValue::Entry(left, right, _) => return within(left).or_else(|| within(right)),
        // CTRL-10: nor is the value that the guard does not take.
        ConstantValue::Choice(parts) => {
            let [guard, then, otherwise] = &**parts;
            return within(guard).or_else(|| match read(guard).substituted(&|_| None) {
                ConstantValue::Bool(true) => within(then),
                ConstantValue::Bool(false) => within(otherwise),
                _ => None,
            });
        }
        _ => return None,
    };
    if let Some(repeated) = parts.iter().find_map(within) {
        return Some(repeated);
    }
    // One that fails has no member or key to repeat.
    let read: Vec<ConstantValue> = parts.iter().map(read).collect();
    if read.iter().any(|part| fails_when_given(part, &|_| None)) {
        return None;
    }
    let placed = read.iter().map(|part| part.substituted(&|_| None));
    // The parts stand in one order however they are written: the first that
    // repeats another is told in the order of the source.
    let mut placed: Vec<_> = places.iter().copied().zip(placed).collect();
    placed.sort_by_key(|(origin, _)| origin.at.span.start);
    let (origins, placed): (Vec<EntryOrigin>, Vec<ConstantValue>) = placed.into_iter().unzip();
    let (first, again) = kind.repeated(&placed, &origins)?;
    let places = (origins.get(first)?.at, origins.get(again)?.at);
    Some(Repeated { kind, places })
}

/// True where working `value` out with what `given` gives each generic
/// value parameter in it fails when it is evaluated ([`fails`]), and not
/// because this reader does not work it out: `M * 4611686018427387904`
/// with `M` 4 is an `i64` out of range (NUM-2: "An unrepresentable i64
/// result produces an HGL error"), and `10 // M` with `M` 0 a division
/// of two `i64` by zero under the default `.fail` (NUM-12).
pub(crate) fn fails_when_given(
    value: &ConstantValue,
    given: &dyn Fn(Location) -> Option<ConstantValue>,
) -> bool {
    match value {
        ConstantValue::Binary(operator, left, right) => {
            if fails_when_given(left, given) {
                return true;
            }
            // EXPR-6: an operand `&&` or `||` skips is not evaluated, and
            // whether it is, is not known before the left one is.
            if let Some(skips) = skipping(*operator)
                && !matches!(left.substituted(given), ConstantValue::Bool(value) if value != skips)
            {
                return false;
            }
            if fails_when_given(right, given) {
                return true;
            }
            let (left, right) = (left.substituted(given), right.substituted(given));
            matches!(
                combined(*operator, &left, &right),
                ConstantValue::Unevaluated
            ) && fails(*operator, &left, &right)
        }
        ConstantValue::Unary(operator, operand) => {
            if fails_when_given(operand, given) {
                return true;
            }
            // OPS-10, TEN-2: the negation of the least `i64`, and of
            // the least duration or tenor count, is none.
            let operand = operand.substituted(given);
            *operator == UnaryOperator::Negate
                && matches!(
                    negated_or_not(*operator, &operand),
                    ConstantValue::Unevaluated
                )
                && matches!(
                    operand,
                    ConstantValue::Int(_) | ConstantValue::Duration(_) | ConstantValue::Tenor(_)
                )
        }
        // CTRL-10: the value the guard does not take is not evaluated, and
        // which that is, is not known before the guard is.
        ConstantValue::Choice(parts) => {
            let [guard, then, otherwise] = &**parts;
            fails_when_given(guard, given)
                || match guard.substituted(given) {
                    ConstantValue::Bool(true) => fails_when_given(then, given),
                    ConstantValue::Bool(false) => fails_when_given(otherwise, given),
                    _ => false,
                }
        }
        ConstantValue::BoxRead(required, from) => {
            fails_when_given(from, given)
                || *required && matches!(from.substituted(given), ConstantValue::Null)
        }
        ConstantValue::Boxed(_, from, _)
        | ConstantValue::Field(from, _, _)
        | ConstantValue::Compared(from) => fails_when_given(from, given),
        // EXPR-7: an index outside a list "fails where it is evaluated".
        ConstantValue::Entry(of, key, _) => {
            fails_when_given(of, given)
                || fails_when_given(key, given)
                || matches!(
                    of.substituted(given).entry(&key.substituted(given)),
                    parts::Selected::Outside
                )
        }
        // TYPE-7, ERR-12: the constructor fails on a missing member or null.
        ConstantValue::Constructed { from, members, .. } => {
            fails_when_given(from, given)
                || matches!(constructed(members, &from.substituted(given)), Some(None))
        }
        ConstantValue::Struct(_, fields) => fields
            .iter()
            .any(|(_, value)| fails_when_given(value, given)),
        ConstantValue::List(values) | ConstantValue::Tuple(values) => {
            values.iter().any(|value| fails_when_given(value, given))
        }
        // EXPR-9: so do braces in which two members or keys are then the same.
        ConstantValue::Set(values, origins) | ConstantValue::Dict(values, origins) => {
            let kind = match value {
                ConstantValue::Set(..) => Keyed::Member,
                _ => Keyed::Key,
            };
            let placed = || values.iter().map(|value| value.substituted(given));
            values.iter().any(|value| fails_when_given(value, given))
                || kind
                    .repeated(&placed().collect::<Vec<_>>(), origins)
                    .is_some()
        }
        _ => false,
    }
}

// ---- Giving parameters values ----

/// The type of a constant, and whether it is known.
#[ext(ConstantTypes)]
impl ConstantValue {
    /// The type inferred for a generic value argument written without an
    /// expected type (GEN-13b), where the value determines one.
    pub fn inferred_type(&self, program: &Program) -> Option<Type> {
        given_type(program, self)
    }

    /// Gives the value after substituting known generic arguments (GEN-8),
    /// including Boolean short-circuiting (EXPR-6). An expression or
    /// aggregate that still needs a value at graph construction yields none.
    pub fn known_after_substitution(
        &self,
        given: &dyn Fn(Location) -> Option<ConstantValue>,
    ) -> Option<ConstantValue> {
        fn known(value: &ConstantValue) -> bool {
            match value {
                ConstantValue::Int(_)
                | ConstantValue::Float(_)
                | ConstantValue::Bool(_)
                | ConstantValue::Str(_)
                | ConstantValue::Null
                | ConstantValue::Duration(_)
                | ConstantValue::Tenor(_)
                | ConstantValue::Temporal(_)
                | ConstantValue::Member(_) => true,
                ConstantValue::Struct(_, fields) => fields.iter().all(|(_, value)| known(value)),
                ConstantValue::Boxed(_, value, _) => known(value),
                ConstantValue::List(items)
                | ConstantValue::Tuple(items)
                | ConstantValue::Set(items, _)
                | ConstantValue::Dict(items, _) => items.iter().all(known),
                _ => false,
            }
        }

        let value = self.substituted(given);
        known(&value).then_some(value)
    }
}

/// The set or dictionary of `parts`, once parameters among them are given
/// values. EXPR-9: one in which two members or keys then are the same
/// constant has no value ([`repeated_when_given`]).
pub(crate) fn distinct(
    kind: Keyed,
    parts: Vec<ConstantValue>,
    written: &[EntryOrigin],
) -> ConstantValue {
    kind.told_apart(parts, written.to_vec(), None)
}

/// EXPR-9: preserve a repeated key or member as a failure until evaluated.
fn placed_braces(
    kind: Keyed,
    parts: Vec<ConstantValue>,
    written: &[EntryOrigin],
    held: bool,
) -> ConstantValue {
    if held && kind.repeated(&parts, written).is_some() {
        return computed::failing();
    }
    distinct(kind, parts, written)
}
/// A constant with arguments in the place of parameters.
#[ext(ConstantSubstitution)]
impl ConstantValue {
    /// The length of `lower..<upper`, as an i64 list size (EXPR-16,
    /// EXPR-17, TYPE-10), deferring arithmetic on generic bounds.
    pub(crate) fn range_length(lower: Self, upper: Self) -> ConstantValue {
        if let (Self::Int(lower), Self::Int(upper)) = (&lower, &upper) {
            return if upper <= lower {
                Self::Int(0)
            } else {
                rules::subtract(*upper, *lower).map_or(Self::Unevaluated, Self::Int)
            };
        }
        Self::RangeLength(Box::new(lower), Box::new(upper))
    }

    /// TYPE-10: a fixed extent is nonnegative. When its written value
    /// is the range's difference, that difference needs no clamping.
    pub(crate) fn same_extent(&self, other: &Self) -> bool {
        let Self::RangeLength(lower, upper) = self else {
            return false;
        };
        if matches!(**lower, Self::Int(0)) && upper.same(other) == Some(true) {
            return true;
        }
        Self::Binary(BinaryOperator::Subtract, upper.clone(), lower.clone()).same(other)
            == Some(true)
    }

    /// This constant with each generic value parameter `given` gives a
    /// value put in its place, and what an expression of them then
    /// comes to worked out: `N + 1` with `N` given `2` is `3`, and
    /// `[N, 1]` is `[2, 1]`.
    pub(crate) fn substituted(
        &self,
        given: &dyn Fn(Location) -> Option<ConstantValue>,
    ) -> ConstantValue {
        self.substituted_with_types(given, &Clone::clone)
    }

    /// Evaluate the constant after placing ordinary generic values,
    /// type descriptors, and pack-key predicates, including those inside
    /// aggregates.
    pub(crate) fn substituted_with_types(
        &self,
        given: &dyn Fn(Location) -> Option<ConstantValue>,
        descriptor: &dyn Fn(&ConstantValue) -> ConstantValue,
    ) -> ConstantValue {
        self.placed(given, descriptor, false)
    }

    /// [`Self::substituted_with_types`]. Where `held`, an operation that
    /// fails stays as it is written, with its operands in place: it is the
    /// right one of an `&&` or `||` whose left is not known yet, and fails
    /// only where that evaluates it (EXPR-6).
    pub(crate) fn placed(
        &self,
        given: &dyn Fn(Location) -> Option<ConstantValue>,
        descriptor: &dyn Fn(&ConstantValue) -> ConstantValue,
        held: bool,
    ) -> ConstantValue {
        let part = |value: &ConstantValue| value.placed(given, descriptor, held);
        let unevaluated = |value: &ConstantValue| matches!(value, ConstantValue::Unevaluated);

        match self {
            ConstantValue::BoxRead(required, value) => box_read(*required, part(value)),
            ConstantValue::Compared(operand) => part(operand).compared_operand(),
            ConstantValue::Boxed(ty, value, lifted) => {
                let ConstantValue::Type(ty) = descriptor(&ConstantValue::Type(ty.clone())) else {
                    return ConstantValue::Unevaluated;
                };
                box_value(ty, part(value), *lifted)
            }
            ConstantValue::Struct(ty, fields) => {
                let ConstantValue::Type(ty) = descriptor(&ConstantValue::Type(ty.clone())) else {
                    return ConstantValue::Unevaluated;
                };
                ConstantValue::Struct(
                    ty,
                    fields
                        .iter()
                        .map(|(name, value)| (name.clone(), part(value)))
                        .collect(),
                )
            }
            ConstantValue::Type(_) | ConstantValue::InstanceTypeQuery { .. } => descriptor(self),
            ConstantValue::Parameter { at, .. } => given(*at).unwrap_or_else(|| self.clone()),
            ConstantValue::PackKeyMembership {
                pack,
                key,
                sequence,
            } => {
                let key = part(key);
                let test = match sequence {
                    Some(positions) => {
                        ConstantValue::in_positions(*pack, key, (**positions).clone())
                    }
                    None => ConstantValue::PackKeyMembership {
                        pack: *pack,
                        key: Box::new(key),
                        sequence: None,
                    },
                };
                match test {
                    ConstantValue::Bool(_) => test,
                    test => descriptor(&test),
                }
            }
            ConstantValue::Unary(operator, operand) => {
                let operand = part(operand);
                let value = negated_or_not(*operator, &operand);
                if held && unevaluated(&value) && !unevaluated(&operand) {
                    return ConstantValue::Unary(*operator, Box::new(operand));
                }
                value
            }
            ConstantValue::Binary(operator, left, right) => {
                // TYPE-8, OPS-2: reading an operand drops its mark, so a
                // comparison still deferred is marked again.
                let required = self.required_boxes().is_some();
                let marked = |value: ConstantValue| match required {
                    true => value.with_required_boxes(),
                    false => value,
                };
                let left = part(left);
                let mut waits = held;
                let mut left_out = false;
                // One not worked out may be of no type, and is not skipped.
                if let Some(skips) = skipping(*operator)
                    && worked_out_or_left_out(right)
                {
                    match left {
                        ConstantValue::Bool(value) if value == skips => return left,
                        ConstantValue::Bool(_) => {}
                        _ => {
                            waits = true;
                            left_out = !worked_out(right);
                        }
                    }
                }
                let right = right.placed(given, descriptor, waits);
                let value = combined(*operator, &left, &right);
                if unevaluated(&value)
                    && (held && fails(*operator, &left, &right) || left_out && awaits_left(&left))
                {
                    let kept = ConstantValue::Binary(*operator, Box::new(left), Box::new(right));
                    return marked(kept);
                }
                marked(value)
            }
            ConstantValue::RangeLength(lower, upper) => {
                Self::range_length(part(lower), part(upper))
            }
            ConstantValue::Choice(parts) => {
                let [guard, then, otherwise] = &**parts;
                match part(guard) {
                    ConstantValue::Bool(true) => part(then),
                    ConstantValue::Bool(false) => part(otherwise),
                    ConstantValue::Unevaluated => ConstantValue::Unevaluated,
                    // Each fails only where the guard takes it.
                    guard => {
                        let kept = |value: &ConstantValue| value.placed(given, descriptor, true);
                        ConstantValue::Choice(Box::new([guard, kept(then), kept(otherwise)]))
                    }
                }
            }
            ConstantValue::Field(of, name, projection) => {
                Self::field_of(&part(of), name, projection.clone())
            }
            ConstantValue::Entry(of, key, projection) => {
                let (of, key) = (part(of), part(key));
                if held && matches!(of.entry(&key), parts::Selected::Outside) {
                    return ConstantValue::Entry(Box::new(of), Box::new(key), projection.clone());
                }
                Self::entry_of(&of, &key, projection.clone())
            }
            // TYPE-7: one that names no member is rejected where it is
            // called, and has no value here.
            ConstantValue::Constructed { of, members, from } => {
                let from = part(from);
                match constructed(members, &from) {
                    Some(Some(name)) => member_of(of.clone(), name),
                    Some(None) if !held => ConstantValue::Unevaluated,
                    _ => ConstantValue::Constructed {
                        of: of.clone(),
                        members: members.clone(),
                        from: Box::new(from),
                    },
                }
            }
            // `[N, 1]`: each element given its value.
            ConstantValue::List(values) => ConstantValue::List(values.iter().map(part).collect()),
            ConstantValue::Tuple(values) => ConstantValue::Tuple(values.iter().map(part).collect()),
            ConstantValue::Set(values, written) => placed_braces(
                Keyed::Member,
                values.iter().map(part).collect(),
                written,
                held,
            ),
            ConstantValue::Dict(values, written) => {
                placed_braces(Keyed::Key, values.iter().map(part).collect(), written, held)
            }
            _ => self.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
