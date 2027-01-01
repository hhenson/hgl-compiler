//! Reads type forms according to what each position admits.

use hgl_diagnostics::Category;
use hgl_source::Span;

use crate::Program;
use crate::body::terms::{Head, Literal, NameKey, Passing, Primitive, Term, TypeConstructor};
use crate::body::walk;
use crate::body::{OwnerRole, Policy, Slot, Use, WrittenForm};
use crate::constant::{Fault, LEFT_OUT, Typed};
use crate::program::{Binding, LocalKind};
use crate::types::{
    Constant, ConstantValue, DeltaInput, KeyTypeInput, Member, NativeType, Scalar, Type,
    WrittenType,
};
use crate::{codes, error};

use super::{Around, Holds, Position, Reader, type_position};

impl Reader<'_> {
    /// Reads a type that stands in no other type, once.
    pub(super) fn outermost(&mut self, used: Use) -> Type {
        // A type the parser recovered is one type, read once, whether it is
        // reached by its recovery gap or by its own node. The place it is
        // written in is told by the use that occupies the slot.
        if let Some(ty) = self.read_before(used) {
            return ty;
        }
        let position = self.position(used);
        self.read_once(used, position)
    }

    /// The type `used` read before, under the key [`Reader::read_once`]
    /// records it by.
    fn read_before(&self, used: Use) -> Option<Type> {
        let inner = walk::own(self.body(), used);
        self.read.get(&inner.term).cloned()
    }

    /// Reads the type `used` in `position` once: a type the parser
    /// recovered is recorded by its own node, not by the recovery gap
    /// around it, so it is the same type whichever use reaches it.
    pub(super) fn read_once(&mut self, used: Use, position: Position) -> Type {
        if let Some(ty) = self.read_before(used) {
            return ty;
        }
        let inner = walk::own(self.body(), used);
        let span = self.span(inner);
        let ty = self.type_(used, position);
        self.record(inner, span, ty)
    }

    pub(super) fn record(&mut self, used: Use, span: Span, ty: Type) -> Type {
        self.read.insert(used.term, ty.clone());
        self.written.push((
            crate::body::TermKey::new(self.owner, used.term),
            WrittenType {
                at: self.at(span),
                ty: ty.clone(),
            },
        ));
        ty
    }

    /// What the place `used` is written in admits, from the node around
    /// it.
    fn position(&self, used: Use) -> Position {
        let body = self.body();
        match self.holds(used) {
            Holds::Parameter => {
                let Some(parameter) = self.parameter_of(used) else {
                    return Position::INPUT;
                };
                let pack = parameter.policy == Policy::Pack;
                if self.value_function {
                    // FN-1: a `const fn` "computes ordinary values": its
                    // parameter types are ordinary value types.
                    Position {
                        pack,
                        ..Position::value("a parameter of a value function", "FN-1")
                    }
                } else if pack {
                    // FN-8: "`...T` captures the positional ones: all of
                    // type T, or each of its own type when T is a
                    // declared type pack." Each one captured is an
                    // input, so `...signal` is a pack of signals.
                    Position {
                        signal: true,
                        ..Position::PACK
                    }
                } else if parameter.policy == Policy::Configuration
                    && matches!(
                        body.declaration.role,
                        OwnerRole::Interface | OwnerRole::Adaptor | OwnerRole::NativeAdaptor
                    )
                {
                    // Fixed when the graph is built, marked or not.
                    if body.declaration.role == OwnerRole::Interface {
                        Position::value("an option of an interface", "SVC-7")
                    } else {
                        Position::value("an option of an adaptor", "SVC-10")
                    }
                } else if parameter.passing == Passing::Const {
                    // FN-1: "Parameter-level `const` instead fixes
                    // configuration."
                    Position::value("a `const` parameter", "FN-1")
                } else {
                    // A temporal input, with a default or without one
                    // (UNIT-8).
                    Position::INPUT
                }
            }
            Holds::Pack => Position::PACK,
            Holds::Result => {
                // The result of the declaration itself, not of an
                // anonymous function inside it.
                let of_declaration = matches!(self.around(used), Around::Root(Slot::Result))
                    && matches!(
                        body.declaration.role,
                        OwnerRole::Function | OwnerRole::NativeFunction
                    );
                if self.value_function && of_declaration {
                    Position::value("the result of a value function", "FN-1")
                } else {
                    Position::PLAIN
                }
            }
            Holds::Field => Position::FIELD,
            // UNIT-13: a constant "names one ordinary value of the type
            // T".
            Holds::Constant => Position::value("the type of a constant", "UNIT-13"),
            // NATIVE-6: a property is "a name and an ordinary value
            // type".
            Holds::Property => Position::value("a property of a native type", "NATIVE-6"),
            Holds::Bases => Position::PLAIN,
            // GEN-13: "An explicit `const N: V` declares a value
            // parameter of ordinary type V."
            Holds::GenericParameter => Position::value("a generic value parameter", "GEN-13"),
            // GEN-9: "Property clauses apply to explicit concrete
            // domains", written `properties<value_type, ...>`.
            Holds::OperatorProperties => {
                Position::value("the domain of an operator's properties", "GEN-9")
            }
            // GEN-3 and GEN-13: a category determines the left operand's
            // kind even where the generic occurs nowhere in a signature.
            Holds::Relation
                if self
                    .parent_use(used)
                    .is_some_and(|relation| super::has_category(body, relation.term)) =>
            {
                Position::PLAIN
            }
            // TYPE-12: `signal` is the whole type of a function's
            // temporal parameter, and neither a local's annotation nor
            // an anonymous function's parameter. Which other types
            // those may have is for the pass that knows the phase.
            Holds::Local | Holds::LambdaParameter => Position::PLAIN,
            // GEN-10d, condition 5: one type is written on each side of a
            // relation, as a member of its set and as an argument of an
            // operator requirement, and a type pack is no type.
            // EXPR-34: outside a `requires` each side of `is` is a type as a
            // local's is: every argument written, and no value or pack.
            Holds::Relation
                if !matches!(
                    body.parents.root(used.term),
                    Some(Slot::Requires | Slot::OrderCondition)
                ) =>
            {
                Position::PLAIN
            }
            Holds::Relation | Holds::Set | Holds::PredicateCall => Position::OPERAND,
            _ => Position::OPEN,
        }
    }

    // ---- Reading a type ----

    /// The parts of the type `used` that are types, in written order.
    fn type_parts(&self, used: Use) -> Vec<Use> {
        let body = self.body();
        super::type_parts(body, used)
            .into_iter()
            .filter(|part| type_position(body, *part))
            .collect()
    }

    /// The slots of the constructor `used` of types ([`super::type_slots`]).
    fn type_slots(&self, used: Use) -> Vec<Option<Use>> {
        super::type_slots(self.body(), used)
    }

    /// The sizes of the type `used`, by slot, after its element: a size
    /// the parser found missing, or that is no size, is `None` in its
    /// slot, and the one after it keeps its own (ERR-9, TYPE-10,
    /// TYPE-11). The builder gives the constructor one edge for each slot.
    fn size_slots(&self, used: Use) -> Vec<Option<Use>> {
        let body = self.body();
        let used = walk::own(body, used);
        let Term::Apply { inputs, .. } = body.term(used.term) else {
            return Vec::new();
        };
        inputs
            .iter()
            .skip(1)
            .map(|input| input.value)
            .map(|part| {
                Some(part)
                    .filter(|part| !super::missing(body, *part) && !type_position(body, *part))
            })
            .collect()
    }

    /// Reads the type `used` is, checking what it is made of against
    /// what `position` admits. It calls itself for the types inside:
    /// as deep as the type is nested, which the parser bounds.
    pub(super) fn type_(&mut self, used: Use, position: Position) -> Type {
        let body = self.body();
        let used = walk::own(body, used);
        // GEN-10: check the complete list before reading its parts,
        // including in a signature read before the body scan.
        if !self.check_expansions(used) {
            return Type::Unknown;
        }
        // A type constructor is read by its head. A wrapper of the
        // term, `(T)`, is no constructor's own node.
        if body.term_site(used.term) == used.at
            && let Term::Apply {
                head: Head::Primitive(Primitive::Type(constructor)),
                ..
            } = body.term(used.term)
        {
            return match constructor {
                TypeConstructor::Nullable => self.nullable(used, position),
                TypeConstructor::Keyed => self.keyed(used, position),
                TypeConstructor::PackMember => self.pack_member(used),
                TypeConstructor::StripNull => self.strip_null(used),
                TypeConstructor::Tuple => Type::Tuple(
                    self.type_parts(used)
                        .into_iter()
                        // GEN-10: a tuple's element list expands type
                        // packs. Its nested element types still require
                        // one type.
                        .map(|element| {
                            // GEN-10 judges a bare name written as a
                            // type: the element a pack may stand in for.
                            let pack = self.named_type(element);
                            self.type_argument(
                                element,
                                Position {
                                    pack,
                                    ..position.part()
                                },
                            )
                        })
                        .collect(),
                ),
                TypeConstructor::List => self.list(used, position),
                // The grammar: `set_type = "set", "<", value_type, ">"`.
                TypeConstructor::Set => {
                    let element_node = super::type_input(body, used);
                    if let Some(element) = element_node {
                        self.key(element, "a set's element");
                    }
                    let element = self.inner(used, Position::value("a set's element", "TYPE-9"));
                    if let Some(element_node) = element_node {
                        self.key_type_inputs.push(KeyTypeInput {
                            generic: false,
                            key: crate::body::TermKey::new(self.owner, element_node.term),
                            at: self.location(element_node),
                            ty: element.clone(),
                            dict: false,
                        });
                    }
                    Type::Set(Box::new(element))
                }
                TypeConstructor::Dict => self.dict(used, position),
                TypeConstructor::RollingWindow => self.rolling_window(used, position),
                TypeConstructor::Endpoint => {
                    self.endpoint(used);
                    // FN-8: only a direct pack parameter can bind a
                    // sequence of payload types through this borrow.
                    let payload = if position.pack {
                        Position::PACK
                    } else {
                        Position::PLAIN
                    };
                    Type::Endpoint(Box::new(self.inner(used, payload)))
                }
                TypeConstructor::Atomic => {
                    self.ordinary(used, position, false);
                    // TYPE-9: "`atomic<V>` stops expansion at a complete
                    // ordinary V. For non-composite S, `atomic<S>`
                    // normalizes to S".
                    Type::atomic(self.inner(used, Position::value("an atomic payload", "TYPE-9")))
                }
                TypeConstructor::Result => self.result(used),
                TypeConstructor::Delta => self.delta(used),
                // A pack's element and a function type are read where
                // their rules are (FN-8, FN-17).
                TypeConstructor::Pack | TypeConstructor::Function(_) => Type::Unknown,
            };
        }
        // An index in a type position is a pack's member (GEN-17).
        if body.term_site(used.term) == used.at
            && matches!(
                body.term(used.term),
                Term::Apply {
                    head: Head::Identity(crate::body::terms::CoreName::GetItem),
                    ..
                }
            )
        {
            return self.pack_member(used);
        }
        // TYPE-1 to TYPE-3: keyword types are builtin references. Only
        // a lexical type position can name a declared type.
        match body.term(used.term) {
            Term::Ref(NameKey::Builtin(word)) if type_position(body, used) => match &**word {
                "error" => Type::Error,
                "signal" => {
                    self.signal(used, position);
                    Type::Signal
                }
                _ => Scalar::from_word(word).map_or(Type::Unknown, Type::Scalar),
            },
            _ if self.named_type(used) => {
                let ty = self.named(used, position);
                self.capability_position(used, &ty);
                if !position.struct_argument
                    && let Some((what, rule)) = position.value
                    && matches!(
                        &ty,
                        Type::Named {
                            kind: crate::types::NamedKind::Struct,
                            ..
                        }
                    )
                {
                    self.ordinary_inputs.push(super::OrdinaryInput {
                        owner: self.owner,
                        used,
                        at: self.location(used),
                        ty: ty.clone(),
                        what,
                        rule,
                    });
                }
                ty
            }
            _ => Type::Unknown,
        }
    }

    /// True where `used` is the application of the type constructor
    /// `constructor`, written as its own node.
    fn is_constructor(&self, used: Use, constructor: TypeConstructor) -> bool {
        super::constructor_of(self.body(), used) == Some(constructor)
    }

    /// True where `used` is the size `unbounded` (TYPE-10).
    fn is_unbounded(&self, used: Use) -> bool {
        let body = self.body();
        let used = walk::own(body, used);
        body.term_site(used.term) == used.at
            && matches!(body.term(used.term), Term::Atom(Literal::Unbounded))
    }

    /// True where `used` is the type `signal` (TYPE-12).
    fn is_signal(&self, used: Use) -> bool {
        let body = self.body();
        let used = walk::own(body, used);
        body.term_site(used.term) == used.at
            && matches!(
                body.term(used.term),
                Term::Ref(NameKey::Builtin(word)) if &**word == "signal"
            )
    }

    /// The one type inside `used`, read for `position`.
    pub(super) fn inner(&mut self, used: Use, position: Position) -> Type {
        super::type_input(self.body(), used)
            .map_or(Type::Unknown, |inner| self.type_(inner, position))
    }

    /// GEN-3: `strip_null(T)` reads a type only where a type is written
    /// in a `requires`; elsewhere it is no type (`type.not_a_type`).
    /// The wrapper is recorded whole, and the pass that judges the
    /// condition applies the strip once T is resolved.
    fn strip_null(&mut self, used: Use) -> Type {
        let in_requires = matches!(
            self.body().parents.root(used.term),
            Some(Slot::Requires | Slot::OrderCondition)
        );
        // GEN-13: a generic value parameter is no type to strip.
        let position = Position {
            constant: false,
            ..Position::OPERAND
        };
        let inner = self.inner(used, position);
        if !in_requires {
            if let Some(name) = walk::tokens(self.body(), used).next() {
                self.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_NOT_A_TYPE,
                    self.at(name.span),
                    format!("`strip_null({})` is a type only in a `requires`", inner),
                    "GEN-3",
                ));
            }
            return Type::Unknown;
        }
        Type::StripNull(Box::new(inner))
    }

    /// Reports `used`, which is no ordinary value type, where only one
    /// may stand. `signal` is true for `signal`.
    fn ordinary(&mut self, used: Use, position: Position, signal: bool) {
        if position.struct_argument && !signal {
            return;
        }
        let Some((what, place_rule)) = position.value else {
            return;
        };
        // TYPE-12 says where `signal` may not stand. For the others, and
        // under a `?`, the place's own rule asks for an ordinary value.
        let rule = if signal && place_rule != "TYPE-14" {
            "TYPE-12"
        } else {
            place_rule
        };
        self.diagnostics.emit(
            error(
                Category::Type,
                codes::TYPE_NOT_ORDINARY,
                self.location(used),
                format!(
                    "`{}` is not an ordinary value type, and {what} is one",
                    self.text(used)
                ),
                rule,
            )
            .with_note("`rolling_window`, `atomic` and `signal` are not ordinary value types"),
        );
    }

    /// TYPE-12: "`signal` is a complete temporal input constraint with
    /// no readable payload; it is not a result, nested shape, field, or
    /// const value."
    fn signal(&mut self, used: Use, position: Position) {
        if position.value.is_some() {
            self.ordinary(used, position, true);
        } else if !position.signal {
            self.diagnostics.emit(
                error(
                    Category::Type,
                    codes::SIGNAL_POSITION,
                    self.location(used),
                    "`signal` is the whole type of an input, and nothing else".to_string(),
                    "TYPE-12",
                )
                .with_note("it is not a result, a field, or a part of another type"),
            );
        }
    }

    /// TIME-8: A capability type may be a value function's parameter type
    /// or a direct member of an operator declaration's type set (GEN-3).
    fn capability_position(&mut self, used: Use, ty: &Type) {
        if !self.program.is_capability_type(ty) {
            return;
        }
        let parameter = self.holds(used) == Holds::Parameter;
        if (parameter && self.value_function) || self.operator_type_member(used) {
            return;
        }
        if self.program.buffer_pool_type().as_ref() == Some(ty) {
            self.pool_position(used, ty);
            return;
        }
        self.diagnostics.emit(
            error(
                Category::Injectable,
                codes::CAPABILITY_AS_VALUE,
                self.location(used),
                format!(
                    "`{ty}` is a capability's type, and is written only as the type of a \
                     parameter of a `const fn` or native value function, or as a type in an \
                     operator declaration's membership"
                ),
                "TIME-8",
            )
            .with_note("a node has a capability by `inject`, and does not keep one"),
        );
    }

    /// TIME-13, condition 2: "`BufferPool` may be the type of a constant
    /// (UNIT-13) and of an adaptor's option (SVC-10), and `BufferPool?`
    /// that of an option." Condition 1: core's `make_buffer_pool` "is the
    /// one function that gives a `BufferPool`".
    fn pool_position(&mut self, used: Use, ty: &Type) {
        // `BufferPool?`: what holds the whole of it.
        let nullable = self
            .parent_use(used)
            .filter(|parent| self.is_constructor(*parent, TypeConstructor::Nullable));
        let whole = nullable.unwrap_or(used);
        let role = self.body().declaration.role;
        let option = self.holds(whole) == Holds::Parameter
            && matches!(role, OwnerRole::Adaptor | OwnerRole::NativeAdaptor)
            && self
                .parameter_of(whole)
                .is_some_and(|parameter| parameter.policy == Policy::Configuration);
        let constant = nullable.is_none() && self.holds(whole) == Holds::Constant;
        let maker = nullable.is_none()
            && self.module.path == Program::CORE
            && role == OwnerRole::NativeFunction
            && self
                .body()
                .declaration
                .name
                .as_ref()
                .is_some_and(|name| &*name.text == crate::MAKE_BUFFER_POOL)
            && matches!(self.around(whole), Around::Root(Slot::Result));
        if option || constant || maker {
            return;
        }
        self.diagnostics.emit(
            error(
                Category::Injectable,
                codes::CAPABILITY_AS_VALUE,
                self.location(used),
                format!(
                    "`{ty}` is a buffer pool's type, and is written only as the type of a \
                     constant, of an adaptor's option, or of a parameter of a `const fn` or \
                     native value function, or as a type in an operator declaration's \
                     membership"
                ),
                "TIME-13",
            )
            .with_note("`BufferPool?` is the type of an adaptor's option, and of nothing else"),
        );
    }

    /// The read-only properties a native type declares (NATIVE-6): "each
    /// a name and an ordinary value type, written as a struct's typed
    /// fields are."
    pub(super) fn native_type(&mut self, declared: &str) -> NativeType {
        let body = self.body();
        let mut properties: Vec<Member> = Vec::new();
        for property in body
            .declaration
            .members
            .iter()
            .filter(|property| property.policy == Policy::Property)
        {
            // A property's name is its first token. It may be a reserved
            // word (LEX-9).
            let Some(name) = property.name.as_ref() else {
                continue;
            };
            let ty = super::written_type(body, property.annotation)
                .map_or(Type::Unknown, |written| self.outermost(written));
            // "Written as a struct's typed fields are": two of one name
            // reject, as two fields do (TYPE-4), and the first stands.
            if let Some(first) = properties.iter().find(|earlier| earlier.name == *name.text) {
                self.diagnostics.emit(
                    error(
                        Category::Type,
                        codes::FIELD_DUPLICATE,
                        self.at(name.span),
                        format!("`{declared}` has two properties named `{}`", name.text),
                        "NATIVE-6",
                    )
                    .with_related(first.at, "first declared here"),
                );
                continue;
            }
            properties.push(Member {
                name: name.text.to_string(),
                at: self.at(name.span),
                ty,
                has_default: false,
                default: None,
            });
        }
        NativeType { properties }
    }

    /// TYPE-12: "`endpoint<T>` is the endpoint of a temporal value of T,
    /// for a function that takes the endpoint and not its payload
    /// (TIME-9). It is the whole type of a parameter of a native value
    /// function, and of nothing else." FN-1 has that parameter the
    /// exception to a value function's ordinary value types.
    fn endpoint(&mut self, used: Use) {
        // The parameter whose whole type it is, or whose pack's type.
        let parameter = match self.holds(used) {
            Holds::Parameter => true,
            Holds::Pack => self
                .parent_use(used)
                .is_some_and(|pack| self.holds(pack) == Holds::Parameter),
            _ => false,
        };
        let native = parameter && self.body().declaration.role == OwnerRole::NativeFunction;
        let constant = match self.around(used) {
            Around::Root(Slot::ParamType(index)) => {
                self.body().declaration.parameters.get(index as usize)
            }
            Around::Root(Slot::ConfigType(index)) => {
                self.body().declaration.configuration.get(index as usize)
            }
            _ => None,
        }
        .is_some_and(|parameter| parameter.passing == Passing::Const);
        if native && self.value_function && !constant {
            return;
        }
        let const_endpoint = constant && native && self.value_function;
        self.diagnostics.emit(
            error(
                Category::Type,
                codes::ENDPOINT_POSITION,
                self.location(used),
                if const_endpoint {
                    "a `const` parameter cannot borrow a temporal endpoint".to_string()
                } else {
                    "`endpoint<T>` is the whole type of a parameter of a native value function, \
                     and nothing else"
                        .to_string()
                },
                "TYPE-12",
            )
            .with_note(if const_endpoint {
                "remove `const` to borrow the endpoint, or take `T` as a const value"
            } else {
                "any other function takes the value: write the type `T`"
            }),
        );
    }

    /// TYPE-14: a set's element and a dictionary's key are never null
    /// and take no `?`.
    fn key(&mut self, used: Use, what: &str) {
        if self.is_constructor(used, TypeConstructor::Keyed)
            && let Some(inner) = super::type_input(self.body(), used)
        {
            return self.key(inner, what);
        }
        if self.is_constructor(used, TypeConstructor::Nullable) {
            self.diagnostics.emit(
                error(
                    Category::Type,
                    codes::NULLABLE_KEY,
                    self.location(used),
                    format!("{what} is never null and takes no `?`"),
                    "TYPE-14",
                )
                .with_note("a list's element and a dictionary's value may be nullable"),
            );
        }
    }

    /// TYPE-25: retain the dots, so the field `.type` differs from
    /// `type`. The parser has already checked the shape of each part.
    fn keyed(&mut self, used: Use, position: Position) -> Type {
        let base = self.inner(used, position);
        let body = self.body();
        let Term::Apply { inputs, .. } = body.term(walk::own(body, used).term) else {
            return Type::Unknown;
        };
        let mut parts: Vec<String> = inputs
            .iter()
            .filter_map(|input| match body.term(input.value.term) {
                Term::Atom(Literal::KeyPart(path, _)) => Some(path.to_string()),
                _ => None,
            })
            .collect();
        // Identity is independent of the order in which parts are given.
        parts.sort_by(|a, b| (a != "type", a).cmp(&(b != "type", b)));
        match base {
            Type::Atomic(inner) if matches!(self.holds(used), Holds::Parameter) => {
                // TYPE-25.3: the `?` stays outside the parts, where the
                // check of a nullable key reads it (SVC-42).
                Type::Atomic(Box::new(match *inner {
                    Type::Nullable(base) => Type::Nullable(Box::new(Type::Keyed(base, parts))),
                    base => Type::Keyed(Box::new(base), parts),
                }))
            }
            // TYPE-12 takes precedence over key.form.
            Type::Atomic(_)
            | Type::Signal
            | Type::RollingWindow { .. }
            | Type::Unknown
            | Type::Hole => base,
            Type::Nullable(inner) => Type::Nullable(Box::new(Type::Keyed(inner, parts))),
            _ => Type::Keyed(Box::new(base), parts),
        }
    }

    /// `T?` (TYPE-14, TYPE-15).
    ///
    /// TYPE-14: "`T?` denotes an ordinary value that is either a T or
    /// null, where T is an admitted ordinary value type ... Where T is
    /// no ordinary value type ... `T?` is admitted only as the whole
    /// type of a function's temporal parameter, whose argument may be
    /// omitted (UNIT-8), or of a struct field, which is then optional
    /// (TYPE-4). It is no result type, local's annotation, or part of
    /// another type."
    fn nullable(&mut self, used: Use, position: Position) -> Type {
        let Some(base) = super::type_input(self.body(), used) else {
            return Type::Unknown;
        };
        let base_position = match position.value {
            // Where the place around it asks for an ordinary value
            // type already, that place is the one named.
            Some(_) if !position.struct_argument => position,
            // The whole type of an input or a field: any type it may
            // have.
            None if position.omissible => Position {
                omissible: false,
                ..position
            },
            // Anywhere else the whole of what `?` is applied to is an
            // ordinary value type: `list<signal>?` is no more one than
            // `signal?`.
            _ => Position::value("what `?` is applied to", "TYPE-14"),
        };
        Type::nullable(self.type_(base, base_position))
    }

    /// `list<T>`, `list<T, size>` (TYPE-10).
    fn list(&mut self, used: Use, position: Position) -> Type {
        let element = self.inner(used, position.part());
        // The size is the part after the element: `unbounded`, or an
        // expression.
        let size = self
            .size_slots(used)
            .first()
            .copied()
            .flatten()
            .map(|size| self.list_size(size));
        Type::list(element, size)
    }

    /// GEN-17, CTRL-16: a key's type is unknown until its pass. Keep
    /// arithmetic such as `0 - k` symbolic so TYPE-10 can check each size.
    fn size_uses_pack_key(&self, used: Use, read: &Typed) -> bool {
        read.ty().is_none()
            && walk::references(self.body(), used).any(|reference| {
                matches!(
                    self.binding(reference),
                    Some(Binding::Local {
                        at,
                        kind: LocalKind::PackKey | LocalKind::PackIterationKey,
                    }) if read.value.names_one_of(&[*at])
                )
            })
    }

    /// TYPE-10: "fixed sizes are nonnegative constants. `unbounded` is
    /// the size sentinel."
    fn list_size(&mut self, used: Use) -> Constant {
        if self.is_unbounded(used) {
            return Constant {
                text: "unbounded".to_string(),
                value: ConstantValue::Unbounded,
            };
        }
        let count = Type::Scalar(Scalar::I64);
        let read = self.typed_list_size(used);
        if let Some(form) = self.refused_in_size(used, &read) {
            self.report_refused_size(
                form,
                codes::LIST_SIZE,
                "a list's size is a compile-time count",
                "TYPE-10",
            );
            self.note_values_in(used);
            return Constant {
                text: self.text(used),
                value: ConstantValue::Unknown,
            };
        }
        // Operator expressions (`date + tenor`, `duration // i64`) whose
        // fallback type is not `i64` may resolve to a user candidate in the
        // expected count context during `values`.
        let deferred_operator = matches!(
            &read,
            Ok(read) if read.defers_to_expected_operator(Some(&count))
                && !self.size_uses_pack_key(used, read)
        );
        let problem = match &read {
            Ok(Typed {
                value: ConstantValue::Int(count),
                ..
            }) if *count < 0 => Some("a list's size is not negative".to_string()),
            Ok(read) if self.left_out_offset(used, read) => Some(format!(
                "a list's size is a compile-time count, and this is none: {LEFT_OUT}"
            )),
            Ok(_) if deferred_operator => None,
            Ok(read) => self
                .other_kind(used, read, &[Scalar::I64])
                .map(|wrong| format!("a list's size is a count, and {wrong}")),
            Err(_) => None,
        };
        if let Some(problem) = problem {
            self.diagnostics.emit(error(
                Category::Type,
                codes::LIST_SIZE,
                self.location(used),
                problem,
                "TYPE-10",
            ));
        } else if let Ok(read) = &read
            && !deferred_operator
        {
            self.size_fails(used, read, ("a list's size", "TYPE-10"));
        }
        let of_pass = self.range_name_size(used, &read);
        // A size reported, or one whose reading was, says nothing more
        // (ERR-9).
        let value = match read {
            Ok(_) if deferred_operator => ConstantValue::Unevaluated,
            Ok(read) if read.evaluation_failed() => ConstantValue::Unknown,
            Ok(read) => crate::constant::fit(read, Some(&count), self.program)
                .unwrap_or(ConstantValue::Unknown),
            Err(Fault::NotConstant) => of_pass.unwrap_or(ConstantValue::Unevaluated),
            Err(_) => ConstantValue::Unknown,
        };
        // TYPE-18, OPS-12: a part that waits for the declarations, as the key
        // `N > A` of `WIDTHS[N > A]`, keeps the whole size waiting, as it does
        // a window's ([`Self::held`]).
        let value = if crate::constant::has_deferred_type_query(&value) {
            self.program.keep_query_source(self.owner, used);
            ConstantValue::DeferredTypeQuery(self.location(used))
        } else {
            value
        };
        self.note_values_in(used);
        if let ConstantValue::Parameter { at, .. } = &value {
            self.note_list_size(*at);
        }
        Constant {
            text: self.text(used),
            value,
        }
    }

    /// LEX-12: true where the size `used` is a constant computed from a
    /// `zoned_datetime` written without its offset, and so has no value
    /// where the program is compiled.
    fn left_out_offset(&self, used: Use, read: &Typed) -> bool {
        !crate::constant::worked_out(&read.value)
            && (self.constants).reads_left_out(self.program, (self.owner, used))
    }

    /// UNIT-13: what the size `used`, read as `read`, has written in it that
    /// a size does not admit. One whose reading was reported, as for a
    /// callee that nothing binds, says nothing more (ERR-9).
    fn refused_in_size(&self, used: Use, read: &Result<Typed, Fault>) -> Option<RefusedForm> {
        if matches!(read, Err(Fault::Reported)) {
            return None;
        }
        if super::writes_call(self.body(), used) {
            return Some(RefusedForm::Call(used));
        }
        super::written_if(self.body(), used).map(RefusedForm::If)
    }

    /// Reports a size that has `form` written in it (UNIT-13): a call at the
    /// size, and an `if` where it stands. `problem` says what a size is.
    fn report_refused_size(
        &mut self,
        form: RefusedForm,
        code: &'static str,
        problem: &str,
        rule: &'static str,
    ) {
        let (used, what, note) = match form {
            RefusedForm::Call(used) => (
                used,
                "this has a call in it",
                "a constant may hold what a call gives, and the size may name it: \
                 `const SIZE: i64 = ...` (UNIT-13)",
            ),
            RefusedForm::If(used) => (
                used,
                "this is an `if`",
                "a constant may hold what an `if` gives, and the size may name it: \
                 `const SIZE: i64 = ...` (UNIT-13)",
            ),
        };
        self.diagnostics.emit(
            error(
                Category::Type,
                code,
                self.location(used),
                format!("{problem}, and {what}"),
                rule,
            )
            .with_note(note),
        );
    }

    /// ERR-9: a size is a required constant, so one whose evaluation
    /// fails is reported, as `what` under `rule`, and has no value to be
    /// a count or within bounds. One this compiler does not work out for
    /// another reason, as a constant that a call gives (#240), is not.
    /// True when it reports.
    fn size_fails(&mut self, used: Use, read: &Typed, (what, rule): (&str, &'static str)) -> bool {
        if !read.evaluation_failed() {
            return false;
        }
        self.diagnostics.emit(error(
            Category::Type,
            codes::CONSTANT_FAILURE,
            self.location(used),
            format!("evaluating {what} fails"),
            rule,
        ));
        true
    }

    /// What a constant read as `read` is, where its type is none of
    /// `kinds`: `` `F` is a constant of type `f64` `` for a name, and
    /// `this is a float` for any other. `None` where it is of one of
    /// them, or its type is not known.
    fn other_kind(&self, used: Use, read: &Typed, kinds: &[Scalar]) -> Option<String> {
        if matches!(read.value, ConstantValue::Null) {
            return Some("this is null".to_string());
        }
        let ty = read.ty()?;
        match ty {
            Type::Scalar(scalar) if kinds.contains(scalar) => return None,
            Type::Unknown | Type::Hole | Type::Parameter { .. } | Type::PackMember { .. } => {
                return None;
            }
            _ => {}
        }
        // A lone name: a generic value parameter, or a constant of a
        // module (UNIT-13).
        // UNIT-13: a name written as a name or as a type; a constant is
        // read by its name wherever an ordinary value is.
        if matches!(self.form(used), WrittenForm::Name | WrittenForm::NamedType)
            && let Some(name) = self.name_of(used)
        {
            return Some(format!("`{}` is a constant of type `{ty}`", name.text));
        }
        Some(format!(
            "this is {}",
            crate::constant::kind_of(&read.value, ty)
        ))
    }

    /// `dict<K, V>`: `dict_type = "dict", "<", value_type, ",", type, ">"`.
    fn dict(&mut self, used: Use, position: Position) -> Type {
        // A missing key leaves the value in its own slot.
        let mut parts = self.type_slots(used).into_iter();
        let key = parts.next().flatten().map_or(Type::Unknown, |key_node| {
            self.key(key_node, "a dictionary's key");
            let ty = self.type_(key_node, Position::value("a dictionary's key", "TYPE-9"));
            self.key_type_inputs.push(KeyTypeInput {
                generic: false,
                key: crate::body::TermKey::new(self.owner, key_node.term),
                at: self.location(key_node),
                ty: ty.clone(),
                dict: true,
            });
            ty
        });
        let value = parts
            .next()
            .flatten()
            .map_or(Type::Unknown, |value| self.type_(value, position.part()));
        Type::Dict {
            key: Box::new(key),
            value: Box::new(value),
        }
    }

    /// `result<T, E>`: both payloads are value types, and "result and
    /// error envelopes are ordinary atomic values" (TYPE-13).
    fn result(&mut self, used: Use) -> Type {
        let position = Position::value("a result's payload", "TYPE-13");
        let mut parts = self.type_slots(used).into_iter();
        let mut next = |reader: &mut Self| {
            parts
                .next()
                .flatten()
                .map_or(Type::Unknown, |part| reader.type_(part, position))
        };
        let value = next(self);
        let error = next(self);
        Type::Result {
            value: Box::new(value),
            error: Box::new(error),
        }
    }

    // ---- Windows (TYPE-11) ----

    /// `rolling_window<V, maximum>` or `rolling_window<V, maximum, minimum>`.
    fn rolling_window(&mut self, used: Use, position: Position) -> Type {
        self.ordinary(used, position, false);
        let value = self.inner(used, Position::value("a window's value", "TYPE-11"));
        // A missing maximum leaves the minimum in its own slot.
        let mut sizes = self.size_slots(used).into_iter();
        let maximum_node = sizes.next().flatten();
        let minimum_node = sizes.next().flatten();
        let Some(maximum_node) = maximum_node else {
            // The parser has reported the missing maximum. A written
            // minimum is still a size of its own: its kind is judged, and
            // only the bounds that need a maximum are left.
            if let Some(minimum_node) = minimum_node {
                let read = self.typed_constant(minimum_node, None);
                if self.size_kind(minimum_node, &read).is_some() {
                    let minimum = self.held(minimum_node, read, None, None);
                    self.minimum_bounds(minimum_node, &minimum.value);
                }
                self.note_values_in(minimum_node);
            }
            return Type::Unknown;
        };
        // A size is a tick count or a duration: either is read as it is.
        let maximum_read = self.typed_constant(maximum_node, None);
        let minimum_read = minimum_node.map(|node| self.typed_constant(node, None));
        // One whose evaluation fails, or with a call or an `if` in it, is
        // reported below, and says nothing more (ERR-9).
        let mut size = |node: Use, read: &Result<Typed, Fault>| {
            let mut size = self.held(node, read.clone(), None, None);
            if read.as_ref().is_ok_and(Typed::evaluation_failed)
                || self.refused_in_size(node, read).is_some()
            {
                size.value = ConstantValue::Unknown;
            } else if let Some(open) = self.range_name_size(node, read) {
                size.value = open;
            }
            size
        };
        let maximum = size(maximum_node, &maximum_read);
        let minimum = minimum_node
            .zip(minimum_read.as_ref())
            .map(|(node, read)| size(node, read));
        // GEN-13: a generic parameter named in a size is used as a value.
        for node in std::iter::once(maximum_node).chain(minimum_node) {
            self.note_values_in(node);
        }
        // `zip` pairs the two when both are there.
        self.window_sizes(
            (maximum_node, &maximum, &maximum_read),
            minimum_node
                .zip(minimum.as_ref())
                .zip(minimum_read.as_ref())
                .map(|((node, size), read)| (node, size, read)),
        );
        // "Omitted minimum equals maximum": a minimum written as the
        // maximum is the same window as one with none.
        let minimum = minimum.filter(|minimum| *minimum != maximum);
        Type::RollingWindow {
            value: Box::new(value),
            maximum,
            minimum,
        }
    }

    /// TYPE-11: "Its maximum and minimum have one constant kind: tick
    /// count or duration ... Omitted minimum equals maximum ... Tick sizes
    /// are positive; duration maximum is positive and minimum may be
    /// zero ... Minimum cannot exceed maximum."
    /// TYPE-11: a window's minimum is at least one tick, or a duration that
    /// is not negative, whatever its maximum is. True when it reports.
    fn minimum_bounds(&mut self, node: Use, minimum: &ConstantValue) -> bool {
        match minimum {
            ConstantValue::Int(ticks) if *ticks <= 0 => {
                self.bounds(node, "a window's minimum is at least one tick");
            }
            ConstantValue::Duration(length) if *length < 0 => {
                self.bounds(node, "a window's minimum duration is not negative");
            }
            _ => return false,
        }
        true
    }

    fn window_sizes(
        &mut self,
        (maximum_node, maximum, maximum_read): (Use, &Constant, &Result<Typed, Fault>),
        minimum: Option<(Use, &Constant, &Result<Typed, Fault>)>,
    ) {
        let maximum_kind = self.size_kind(maximum_node, maximum_read);
        let minimum_kind = match minimum {
            Some((node, _, read)) => self.size_kind(node, read),
            None => Some(SizeKind::Unknown),
        };
        let minimum = minimum.map(|(node, size, _)| (node, size));
        // A size of the wrong kind has been reported; its bounds mean
        // nothing.
        let (Some(maximum_kind), Some(minimum_kind)) = (maximum_kind, minimum_kind) else {
            return;
        };
        if let Some((node, _)) = minimum {
            let mixed = matches!(
                (maximum_kind, minimum_kind),
                (SizeKind::Ticks, SizeKind::Time) | (SizeKind::Time, SizeKind::Ticks)
            );
            if mixed {
                self.diagnostics.emit(
                    error(
                        Category::Type,
                        codes::ROLLING_WINDOW_SIZE_KIND,
                        self.location(node),
                        format!(
                            "a window's sizes are of one kind: the maximum is {} and the \
                             minimum is {}",
                            maximum_kind.describe(),
                            minimum_kind.describe()
                        ),
                        "TYPE-11",
                    )
                    .with_related(self.location(maximum_node), "the maximum"),
                );
                return;
            }
        }

        // The bounds of what is known.
        match maximum.value {
            ConstantValue::Int(ticks) if ticks <= 0 => {
                self.bounds(maximum_node, "a window holds at least one tick");
            }
            ConstantValue::Duration(length) if length <= 0 => {
                self.bounds(maximum_node, "a window's duration is more than zero");
            }
            _ => {}
        }
        let Some((minimum_node, minimum)) = minimum else {
            return;
        };
        if self.minimum_bounds(minimum_node, &minimum.value) {
            return;
        }
        match (&maximum.value, &minimum.value) {
            (ConstantValue::Int(maximum), ConstantValue::Int(minimum))
            | (ConstantValue::Duration(maximum), ConstantValue::Duration(minimum))
                if minimum > maximum =>
            {
                self.bounds(minimum_node, "a window's minimum cannot exceed its maximum");
            }
            _ => {}
        }
    }

    fn bounds(&mut self, node: Use, message: &str) {
        self.diagnostics.emit(error(
            Category::Type,
            codes::ROLLING_WINDOW_SIZE_BOUNDS,
            self.location(node),
            message.to_string(),
            "TYPE-11",
        ));
    }

    /// The kind of one size of a window; `None`, with a report, when it
    /// is neither a tick count nor a duration, or its evaluation fails.
    /// One with a call or an `if` written in it (UNIT-13) is reported too, and its
    /// kind is unknown: the other size is still held to its own bounds.
    fn size_kind(&mut self, node: Use, read: &Result<Typed, Fault>) -> Option<SizeKind> {
        if let Some(form) = self.refused_in_size(node, read) {
            self.report_refused_size(
                form,
                codes::ROLLING_WINDOW_SIZE_KIND,
                "a window's size is a compile-time tick count or duration",
                "TYPE-11",
            );
            return Some(SizeKind::Unknown);
        }
        let Ok(read) = read else {
            return Some(SizeKind::Unknown);
        };
        let wrong = match read.ty() {
            _ if self.left_out_offset(node, read) => {
                format!("this is no compile-time constant: {LEFT_OUT}")
            }
            Some(Type::Scalar(Scalar::I64 | Scalar::Duration))
                if self.size_fails(node, read, ("a window's size", "TYPE-11")) =>
            {
                return None;
            }
            Some(Type::Scalar(Scalar::I64)) => return Some(SizeKind::Ticks),
            Some(Type::Scalar(Scalar::Duration)) => return Some(SizeKind::Time),
            _ => match &read.value {
                ConstantValue::Unbounded => "this is `unbounded`".to_string(),
                _ => match self.other_kind(node, read, &[Scalar::I64, Scalar::Duration]) {
                    Some(wrong) => wrong,
                    None => return Some(SizeKind::Unknown),
                },
            },
        };
        self.diagnostics.emit(error(
            Category::Type,
            codes::ROLLING_WINDOW_SIZE_KIND,
            self.location(node),
            format!("a window's size is a tick count or a duration, and {wrong}"),
            "TYPE-11",
        ));
        None
    }

    /// `delta<T>` as it is written (TYPE-16): what the table gives for
    /// T, or the delta itself where it is a type of its own or T is not
    /// yet known. "`signal`: None: `delta.unsupported_shape`".
    fn delta(&mut self, used: Use) -> Type {
        let body = self.body();
        // What the delta is of, under a `?`.
        let mut of = super::type_input(body, used);
        while let Some(inner) = of.filter(|of| self.is_constructor(*of, TypeConstructor::Nullable))
        {
            of = super::type_input(body, inner);
        }
        let none = of.filter(|of| self.is_signal(*of));
        if let Some(of) = none {
            self.diagnostics.emit(
                error(
                    Category::Shape,
                    codes::DELTA_UNSUPPORTED_SHAPE,
                    self.location(used),
                    format!("`{}` has no delta", self.text(of)),
                    "TYPE-16",
                )
                .with_note("a `signal` has no payload, and publishes no value of its own"),
            );
            return Type::Unknown;
        }
        let payload = self.inner(used, Position::PLAIN);
        // TYPE-16/18: normalization may erase this application, while
        // the payload's stored fields are not all resolved yet.
        self.delta_inputs.push(DeltaInput {
            key: crate::body::TermKey::new(self.owner, used.term),
            at: self.location(used),
            payload: payload.clone(),
        });
        Type::delta(payload)
    }
}

/// What a size has written in it that UNIT-13 does not admit there.
#[derive(Debug, Clone, Copy)]
enum RefusedForm {
    /// The size, with a call or a construction in it.
    Call(Use),
    /// The `if`.
    If(Use),
}

/// The two kinds a window's size may be (TYPE-11), and not known yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SizeKind {
    /// A count of ticks.
    Ticks,
    /// A duration.
    Time,
    /// A generic parameter or an expression this pass does not
    /// evaluate.
    Unknown,
}

impl SizeKind {
    fn describe(self) -> &'static str {
        match self {
            SizeKind::Ticks => "a tick count",
            SizeKind::Time => "a duration",
            SizeKind::Unknown => "not known",
        }
    }
}
