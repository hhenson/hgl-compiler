//! Operations on the value of a compile-time constant (layer 5): arithmetic
//! and comparisons, the entry or field of a value, its type, and putting
//! arguments in the place of parameters.
//!
//! Nothing here reads source or types an expression: each takes the
//! [`ConstantValue`]s it works on. The reader of written constants
//! (`constant.rs`), the reader of typed ones (`known_constants`) and
//! `substitution` share them.

use easy_ext::ext;
use std::cell::RefCell;
use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};

use hgl_diagnostics::Location;
use hgl_value_rules as rules;

use crate::hir::{BinaryOperator, UnaryOperator, Value};
use crate::program::Program;
use crate::type_facts::{contains_query, symbolic, temporal_type};
use crate::types::{
    ConstantValue, Detail, EntryOrigin, EnumOf, MemberOf, NamedKind, ProjectionType, Scalar, Type,
};

use crate::constant_scalars::{
    displaced_date, divided_duration, float, rounded_quotient, scaled_duration,
};
pub(crate) use crate::constant_scalars::{negated_or_not, one_type, ordered};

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

/// What a `zoned_datetime` literal written without its offset is, for a
/// message that needs a constant (LEX-12).
pub(crate) const LEFT_OUT: &str = "it reads a `zoned_datetime` written without its offset, which \
     is found only when the program runs: write the offset, as in \
     `@2026-09-03T09:30+01:00[Europe/London]`";

/// What EXPR-9 lets no two entries of a written collection share.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Keyed {
    /// A member of a set.
    Member,
    /// A key of a dictionary.
    Key,
}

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
    /// And the name alone, where it is one.
    NoMember(String, Option<String>),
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
    /// It is a module's constant whose evaluation fails, which is reported
    /// where it is declared (`constant.failure`) and says nothing more
    /// where it is read (ERR-9).
    Failed,
}

impl Keyed {
    /// What no two of the collection are the same in: the whole of a
    /// member, and the key of an entry, a tuple of its key and its value.
    pub(crate) fn of(self, part: &ConstantValue) -> &ConstantValue {
        match (self, part) {
            (Self::Key, ConstantValue::Tuple(sides)) => sides.first().unwrap_or(part),
            _ => part,
        }
    }

    /// The first of `parts` that repeats one before it, after that one.
    pub(crate) fn repeated(
        self,
        parts: &[ConstantValue],
        origins: &[EntryOrigin],
    ) -> Option<(usize, usize)> {
        self.repeats(parts, origins).next()
    }

    /// Each of `parts` that repeats one before it, after the first such one.
    pub(crate) fn repeats(
        self,
        parts: &[ConstantValue],
        origins: &[EntryOrigin],
    ) -> impl Iterator<Item = (usize, usize)> {
        let mut written = Written::default();
        // EXPR-9: only written constants can conflict. A local entry
        // between two constants does not hide their duplicate.
        parts
            .iter()
            .enumerate()
            .filter(move |(i, _)| origins.get(*i).is_none_or(|origin| !origin.local))
            .filter_map(move |(at, part)| Some((written.repeats(None, self.of(part), at)?, at)))
    }

    /// Recheck after fitting or substitution, when more keys may be known.
    pub(crate) fn told_apart(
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
    pub(crate) fn collection(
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

/// `ty` under any `?`.
pub(crate) fn non_null(ty: &Type) -> &Type {
    match ty {
        Type::Nullable(inner) => non_null(inner),
        other => other,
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

/// The member `name` of the enum `of`, as a constant.
pub(crate) fn member_of(of: EnumOf, name: &str) -> ConstantValue {
    ConstantValue::Member(MemberOf {
        of: Some(of),
        name: name.to_string(),
    })
}

/// EXPR-6: whether `left`, the left operand of an `&&` or `||`, may come to a
/// value that skips the right one.
pub(crate) fn awaits_left(left: &ConstantValue) -> bool {
    !matches!(
        left,
        ConstantValue::Bool(_) | ConstantValue::Unevaluated | ConstantValue::Unknown
    )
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

// A value is symbolic where any part of it is: `[N] == [1]` is
// worked out once `N` is given its value.
pub(crate) fn needs_evaluation(value: &ConstantValue) -> bool {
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
        && [left, right]
            .into_iter()
            .any(|operand| copied_parts(operand).any(|part| matches!(part, V::Struct(..))))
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
    // which a fold without a scope cannot know (`constant::scalar_outcome`).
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

/// An operand of a held comparison with its declared type: `[type, (value,)]`.
/// No list of a program is one: its elements are of one type, and none has both
/// a `Type` and a tuple as its values. A `null` beside a `Type` is a
/// `list<Type?>` (TYPE-14, TYPE-18), so the value is never an element itself.
/// Parameters in both are given their arguments as in any other list.
/// TST-1: where a test of the module at `tests` wrote it, that is beside the
/// value, `[type, (value, module)]`: an instance settles a type far from the
/// declaration that wrote it (`constant::settled_in_type`).
/// EXPR-5, TYPE-14: for an open collection, an optional third tuple entry holds
/// its `constant::literal_shape` (`[type, (value, module_or_null, shape)]`).
pub(crate) fn with_type(
    ty: Type,
    value: ConstantValue,
    tests: Option<usize>,
    shape: Option<ConstantValue>,
) -> ConstantValue {
    let mut held = vec![value];
    if tests.is_some() || shape.is_some() {
        held.push(match tests.and_then(|module| i64::try_from(module).ok()) {
            Some(module) => ConstantValue::Int(module),
            None => ConstantValue::Null,
        });
        if let Some(shape) = shape {
            held.push(shape);
        }
    }
    ConstantValue::List(vec![
        ConstantValue::Type(Box::new(ty)),
        ConstantValue::Tuple(held),
    ])
}

/// The declared type and the value of an operand that [`with_type`] made.
pub(crate) fn typed_operand(operand: &ConstantValue) -> Option<(&Type, &ConstantValue)> {
    held_operand(operand).map(|(ty, value, _, _)| (ty, value))
}

/// The declared type, value, declaring test module, and optional literal shape
/// of an operand that [`with_type`] made.
pub(crate) fn held_operand(
    operand: &ConstantValue,
) -> Option<(&Type, &ConstantValue, Option<usize>, Option<&ConstantValue>)> {
    let ConstantValue::List(parts) = operand else {
        return None;
    };
    let [ConstantValue::Type(ty), ConstantValue::Tuple(held)] = parts.as_slice() else {
        return None;
    };
    match held.as_slice() {
        [value] => Some((ty, value, None, None)),
        [value, ConstantValue::Int(module)] => {
            Some((ty, value, usize::try_from(*module).ok(), None))
        }
        [value, ConstantValue::Int(module), shape] => {
            Some((ty, value, usize::try_from(*module).ok(), Some(shape)))
        }
        [value, ConstantValue::Null, shape] => Some((ty, value, None, Some(shape))),
        _ => None,
    }
}

/// GEN-7, OPS-12: `operand` as it is held once an instance has given its type.
/// One of a type parameter that is then a scalar, an enum or a `Type` is held
/// as an operand written of that type is (`constant::waits_for_selection`). Any
/// other value is unchanged.
pub(crate) fn whole_operand(operand: ConstantValue) -> ConstantValue {
    let whole = |ty: &Type| match ty {
        Type::Scalar(_) | Type::TypeValue => true,
        Type::Named { kind, .. } => *kind != NamedKind::Struct,
        _ => false,
    };
    if let Some((ty, value, tests, _)) = held_operand(&operand)
        && whole(non_null(ty))
    {
        return value.clone().compared_operand(tests);
    }
    operand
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
            ConstantValue::DeferredTypeQuery(_) | ConstantValue::DeferredDefaultQuery { .. }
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
/// offset (LEX-12): a constant's name, or the right operand that `constant::joined`
/// keeps without a value. It has a type all the same, so `&&` and `||` may
/// skip it (EXPR-6).
pub(crate) fn worked_out_or_left_out(value: &ConstantValue) -> bool {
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
        | ConstantValue::DeferredDefaultQuery { .. } => false,
        ConstantValue::Boxed(ty, value, _) => !type_has_deferred_query(ty) && part(value),
        ConstantValue::Struct(ty, fields) => {
            !type_has_deferred_query(ty) && fields.iter().all(|(_, value)| part(value))
        }
        ConstantValue::Type(ty) => !type_has_deferred_query(ty),
        ConstantValue::BoxRead(_, operand)
        | ConstantValue::Compared(operand, _)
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

/// The payloads copied with a constant, including the outer value.
/// The iterator keeps the pending children between calls to `next`.
pub(crate) fn copied_parts(value: &ConstantValue) -> impl Iterator<Item = &ConstantValue> {
    parts_of(value, false)
}

/// The [`copied_parts`] that every instance evaluates: not the right side of
/// an `&&` or `||`, nor a value of an `if`, that a generic parameter which has
/// no value yet may still skip (EXPR-6, CTRL-10, GEN-7l).
pub(crate) fn sure_parts(value: &ConstantValue) -> impl Iterator<Item = &ConstantValue> {
    parts_of(value, true)
}

fn parts_of(value: &ConstantValue, sure: bool) -> impl Iterator<Item = &ConstantValue> {
    let mut waiting = vec![value];
    std::iter::from_fn(move || {
        let value = waiting.pop()?;
        match value {
            ConstantValue::Unary(_, of)
            | ConstantValue::Boxed(_, of, _)
            | ConstantValue::BoxRead(_, of)
            | ConstantValue::Compared(of, _)
            | ConstantValue::Field(of, _, _)
            | ConstantValue::Octets { read: of, .. }
            | ConstantValue::Constructed { from: of, .. } => waiting.push(of),
            ConstantValue::Binary(operator, left, _)
                if sure && skipping(*operator).is_some() && symbolic(left) =>
            {
                waiting.push(left)
            }
            ConstantValue::Choice(parts) if sure && symbolic(&parts[0]) => waiting.push(&parts[0]),
            ConstantValue::Binary(_, left, right)
            | ConstantValue::Entry(left, right, _)
            | ConstantValue::RangeLength(left, right) => waiting.extend([&**left, &**right]),
            ConstantValue::Choice(parts) => waiting.extend(parts.iter()),
            ConstantValue::Struct(_, fields) => {
                waiting.extend(fields.iter().map(|(_, value)| value))
            }
            ConstantValue::List(values)
            | ConstantValue::Tuple(values)
            | ConstantValue::Set(values, _)
            | ConstantValue::Dict(values, _) => waiting.extend(values),
            _ => {}
        }
        Some(value)
    })
}

/// What fails where it is evaluated, as an entry of an empty list does, and
/// only there (`parts::read_out`).
pub(crate) fn failing() -> ConstantValue {
    ConstantValue::Entry(
        Box::new(ConstantValue::List(Vec::new())),
        Box::new(ConstantValue::Int(0)),
        Default::default(),
    )
}

/// The failure kept by [`failing`] has no value for any instance.
pub(crate) fn is_failure(value: &ConstantValue) -> bool {
    matches!(value, ConstantValue::Entry(of, _, _)
        if matches!(&**of, ConstantValue::List(items) if items.is_empty()))
}

/// What a step selects.
pub(crate) enum Selected<T> {
    /// This.
    Value(T),
    /// Nothing: the read, or what it reads, fails where it is evaluated
    /// (EXPR-7).
    Outside,
    /// It is not told here.
    Untold,
}

/// The date or clock property `name` of `value`, an `i64` (TYPE-2). `None`
/// for any other member, and of a value that is not known.
pub(crate) fn property_of(value: &ConstantValue, name: &str) -> Option<ConstantValue> {
    let ConstantValue::Temporal(parts) = value else {
        return None;
    };
    let (_, property) = temporal_type(parts).property(name)?;
    parts.property(property).map(ConstantValue::Int)
}

/// The position the index `index` reads in a list of `length`: one below
/// zero counts from the end (EXPR-7).
pub(crate) fn position(index: i64, length: usize) -> Option<usize> {
    let length = i64::try_from(length).ok()?;
    let index = if index < 0 { index + length } else { index };
    usize::try_from(index).ok().filter(|_| index < length)
}

/// The entries and fields of a constant.
#[ext(ConstantParts)]
impl ConstantValue {
    /// What `self[key]` selects of a `str`, of a `bytes` whose octets are
    /// known, or of a list or a tuple whose
    /// elements are worked out, or of a dictionary. The type of a tuple's read has held its
    /// index within its length.
    pub(crate) fn entry(&self, key: &ConstantValue) -> Selected<ConstantValue> {
        match (self, key) {
            (
                ConstantValue::List(values) | ConstantValue::Tuple(values),
                ConstantValue::Int(index),
            ) => match position(*index, values.len()) {
                Some(position) => Selected::Value(values[position].clone()),
                None => Selected::Outside,
            },
            (ConstantValue::Octets { octets, .. }, ConstantValue::Int(index)) => {
                match octets.at(*index) {
                    Some(octet) => Selected::Value(ConstantValue::Int(octet.into())),
                    None => Selected::Outside,
                }
            }
            (ConstantValue::Str(text), ConstantValue::Int(index)) => {
                match crate::hir::character_at(text, *index) {
                    Some(character) => Selected::Value(ConstantValue::Str(character)),
                    None => Selected::Outside,
                }
            }
            (ConstantValue::Dict(..), key) => {
                // EXPR-9, GEN-7l: a later local key can still replace a
                // known entry. Keep the whole read until its inputs settle.
                if self.pending_local_entries() {
                    return Selected::Untold;
                }
                let mut told = true;
                for (name, value) in self.entries() {
                    match name.equals(key) {
                        Some(true) => return Selected::Value(value.clone()),
                        Some(false) => {}
                        None => told = false,
                    }
                }
                if told {
                    Selected::Outside
                } else {
                    Selected::Untold
                }
            }
            _ => Selected::Untold,
        }
    }

    /// `of[key]`: the element, or the read held as it is where `of` or
    /// `key` is not known yet.
    pub(crate) fn entry_of(
        of: &ConstantValue,
        key: &ConstantValue,
        projection: ProjectionType,
    ) -> ConstantValue {
        match of.entry(key) {
            Selected::Value(value) => return value,
            Selected::Outside => return ConstantValue::Unevaluated,
            Selected::Untold => {}
        }
        let read = || ConstantValue::Entry(Box::new(of.clone()), Box::new(key.clone()), projection);
        match (of, key) {
            (ConstantValue::Unknown, _) | (_, ConstantValue::Unknown) => ConstantValue::Unknown,
            (_, ConstantValue::Unevaluated) => ConstantValue::Unevaluated,
            // TYPE-8, EXPR-7: an unresolved comparison can depend on a
            // boxed payload in the dictionary or in the supplied key.
            (ConstantValue::Dict(..), _) => read(),
            (ConstantValue::Str(_) | ConstantValue::List(_) | ConstantValue::Tuple(_), _)
                if key.unsettled() || of.unsettled() =>
            {
                read()
            }
            (of, _) if of.unsettled() => read(),
            _ => ConstantValue::Unevaluated,
        }
    }

    /// Evaluate a known date or clock property (TYPE-2). A deferred field
    /// read keeps its declared box and nullability facts (EXPR-7, TYPE-14).
    pub(crate) fn field_of(
        of: &ConstantValue,
        name: &str,
        projection: ProjectionType,
    ) -> ConstantValue {
        if let ConstantValue::Struct(_, fields) = of
            && let Some((_, field)) = fields.iter().find(|(key, _)| key == name)
        {
            return field.clone();
        }
        if let Some(value) = property_of(of, name) {
            return value;
        }
        match of {
            ConstantValue::Unknown => ConstantValue::Unknown,
            of if of.unsettled() => {
                ConstantValue::Field(Box::new(of.clone()), name.to_string(), projection)
            }
            _ => ConstantValue::Unevaluated,
        }
    }

    /// True for a generic value parameter, a constant held by its name,
    /// and an expression of one.
    pub(crate) fn unsettled(&self) -> bool {
        matches!(
            self,
            ConstantValue::Parameter { .. }
                | ConstantValue::Named { .. }
                | ConstantValue::Constructed { .. }
                | ConstantValue::PackKeyMembership { .. }
                | ConstantValue::Unary(..)
                | ConstantValue::Binary(..)
                | ConstantValue::Choice(..)
                | ConstantValue::Field(..)
                | ConstantValue::Entry(..)
                | ConstantValue::Octets { .. }
        )
    }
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
        | ConstantValue::Compared(from, _) => fails_when_given(from, given),
        // EXPR-7: an index outside a list "fails where it is evaluated".
        ConstantValue::Entry(of, key, _) => {
            fails_when_given(of, given)
                || fails_when_given(key, given)
                || matches!(
                    of.substituted(given).entry(&key.substituted(given)),
                    Selected::Outside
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

/// Gives the value after substituting known generic arguments (GEN-8),
/// including Boolean short-circuiting (EXPR-6). An expression or
/// aggregate that still needs a value at graph construction yields none.
pub(crate) fn known_after_substitution(
    value: &ConstantValue,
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

    let value = value.substituted(given);
    known(&value).then_some(value)
}

/// The set or dictionary of `parts`, once parameters among them are given
/// values. EXPR-9: one in which two members or keys then are the same
/// constant has no value ([`fails_when_given`]).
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
        return failing();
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
            ConstantValue::Compared(operand, tests) => part(operand).compared_operand(*tests),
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
                placed_binary(self, (*operator, left, right), given, descriptor, held)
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
                if held && matches!(of.entry(&key), Selected::Outside) {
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
            ConstantValue::List(values) => {
                whole_operand(ConstantValue::List(values.iter().map(part).collect()))
            }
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

/// The operation `whole`, which is `left operator right`, with the values of
/// `given` and `descriptor` in place, as [`ConstantSubstitution::placed`] has them.
fn placed_binary(
    whole: &ConstantValue,
    (operator, left, right): (BinaryOperator, &ConstantValue, &ConstantValue),
    given: &dyn Fn(Location) -> Option<ConstantValue>,
    descriptor: &dyn Fn(&ConstantValue) -> ConstantValue,
    held: bool,
) -> ConstantValue {
    // TYPE-8, OPS-2: reading an operand drops its mark, so a
    // comparison still deferred is marked again.
    let required = whole.required_boxes().is_some();
    let marked = |value: ConstantValue| match required {
        true => value.with_required_boxes(),
        false => value,
    };
    let left = left.placed(given, descriptor, held);
    let mut waits = held;
    let mut left_out = false;
    // One not worked out may be of no type, and is not skipped.
    if let Some(skips) = skipping(operator)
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
    let value = combined(operator, &left, &right);
    if matches!(value, ConstantValue::Unevaluated)
        && (held && fails(operator, &left, &right) || left_out && awaits_left(&left))
    {
        let kept = ConstantValue::Binary(operator, Box::new(left), Box::new(right));
        return marked(kept);
    }
    marked(value)
}

/// Parameters in a deferred integer key, using the ordinary constant walker
/// so short-circuited operands and unselected `Choice` arms are skipped
/// (EXPR-6, GEN-13).
pub(crate) fn key_parameters(key: &ConstantValue) -> HashSet<Location> {
    let found = RefCell::new(HashSet::new());
    key.substituted(&|at| {
        found.borrow_mut().insert(at);
        None
    });
    found.into_inner()
}

/// The entry list of a literal dictionary's shape, or `None` when `shape` is
/// not a literal dictionary.
pub(crate) fn dict_shape_entries(shape: Option<&ConstantValue>) -> Option<&[ConstantValue]> {
    match shape {
        Some(ConstantValue::Tuple(parts)) => match parts.as_slice() {
            [ConstantValue::Int(0), ConstantValue::List(entries)] => Some(entries.as_slice()),
            _ => None,
        },
        _ => None,
    }
}

/// The key and value shapes stored in a literal dictionary's shape for the
/// entry at `at` with key `key`.
pub(crate) fn dict_entry_shapes<'a>(
    entries: &'a [ConstantValue],
    at: usize,
    key: &ConstantValue,
) -> (Option<&'a ConstantValue>, Option<&'a ConstantValue>) {
    let entry = entries
        .iter()
        .find(|entry| {
            matches!(
                entry,
                ConstantValue::Tuple(triple)
                    if triple.first().is_some_and(|k| k.same(key) == Some(true))
            )
        })
        .or_else(|| entries.get(at));
    match entry {
        Some(ConstantValue::Tuple(triple)) => (triple.get(1), triple.get(2)),
        _ => (None, None),
    }
}

/// Whether `value` is a collection or a tuple, which is compared by its parts
/// (OPS-2).
pub(crate) fn is_collection(value: &ConstantValue) -> bool {
    matches!(
        value,
        ConstantValue::List(_)
            | ConstantValue::Tuple(_)
            | ConstantValue::StringSet(_)
            | ConstantValue::Set(..)
            | ConstantValue::Dict(..)
    )
}

/// What `==` or `!=`, the `operator`, gives where the `==` of its operands gives
/// `equal`. One that fails does so for both (ERR-9).
pub(crate) fn comparison_answer(operator: BinaryOperator, equal: ConstantValue) -> ConstantValue {
    match equal {
        ConstantValue::Bool(equal) => {
            ConstantValue::Bool(equal == (operator == BinaryOperator::Equal))
        }
        failure => failure,
    }
}

/// OPS-2: what the parts of two values come to, in their order. As when the
/// program runs, the first that differs decides, and none after it is
/// compared. `None` where all are equal.
pub(crate) fn decided_equality(part: ConstantValue) -> Option<ConstantValue> {
    (!matches!(part, ConstantValue::Bool(true))).then_some(part)
}

/// OPS-2, TYPE-10: preserves each position's known declared type when present
/// so a `null` or `[]` elsewhere cannot replace it with a value-inferred one.
/// A bare `[]` beside a typed list takes only its element type, not its fixed size.
pub(crate) fn position_types(
    pair: [&ConstantValue; 2],
    pair_types: [Option<&Type>; 2],
) -> Option<[Type; 2]> {
    let bare_list =
        |ty: &Type| matches!(ty, Type::List { element, size: None } if element.is_untold());
    let inferred_list = |other: &Type| match non_null(other) {
        Type::List { element, .. } => Type::List {
            element: element.clone(),
            size: None,
        },
        _ => other.clone(),
    };
    match pair_types {
        [Some(left_ty), Some(right_ty)]
            if bare_list(right_ty)
                && matches!(non_null(left_ty), Type::List { .. })
                && !left_ty.any_part(&Type::is_untold, &|_| false) =>
        {
            Some([left_ty.clone(), inferred_list(left_ty)])
        }
        [Some(left_ty), Some(right_ty)]
            if bare_list(left_ty)
                && matches!(non_null(right_ty), Type::List { .. })
                && !right_ty.any_part(&Type::is_untold, &|_| false) =>
        {
            Some([inferred_list(right_ty), right_ty.clone()])
        }
        [Some(left_ty), Some(right_ty)] => Some([left_ty.clone(), right_ty.clone()]),
        [Some(ty), None] | [None, Some(ty)]
            if !ty.any_part(&Type::is_untold, &|_| false)
                && !matches!(pair[0], ConstantValue::Null)
                && !matches!(pair[1], ConstantValue::Null) =>
        {
            Some([ty.clone(), ty.clone()])
        }
        _ => None,
    }
}

/// Extracts the nested collection shape for one position of `operand`, when
/// `shape` records it.
pub(crate) fn position_child_shape(
    operand: &ConstantValue,
    shape: Option<&ConstantValue>,
    child: &ConstantValue,
    index: Option<usize>,
) -> Option<ConstantValue> {
    use ConstantValue as V;
    let shape = shape?;
    match (operand, shape, index) {
        (V::List(_), V::List(parts), Some(index)) => parts.get(index).cloned(),
        (V::Tuple(_), V::Tuple(parts), Some(index))
            if !matches!(parts.first(), Some(V::Int(_))) =>
        {
            parts.get(index).cloned()
        }
        (V::Dict(..), _, None) => {
            if let Some(entries) = dict_shape_entries(Some(shape)) {
                let (at, (key, _)) = operand
                    .entries()
                    .enumerate()
                    .find(|(_, (_, value))| std::ptr::eq(*value, child))?;
                dict_entry_shapes(entries, at, key).1.cloned()
            } else {
                matches!(shape, V::Bool(false)).then_some(V::Bool(false))
            }
        }
        (_, V::Bool(false), _) => Some(V::Bool(false)),
        _ => None,
    }
}
