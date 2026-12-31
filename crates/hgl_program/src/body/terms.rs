//! The core vocabulary: the untyped terms every surface form lowers to.
//!
//! Nine term variants cover every body, signature, type and constraint
//! (body-tree design, "The core vocabulary"). Calls, projections,
//! construction, type application and static queries are all one form,
//! [`Term::Apply`]; what tells them apart is its [`Head`]. A term holds no
//! type, no binding and no selected overload: the semantic reader decides
//! those, and can read one term under different bindings and expected
//! types.
//!
//! A term is addressed by a [`TermId`], local to its owner. A written
//! occurrence of a term is a [`Use`]: the term and the [`OriginId`] it was
//! written at. `(e)` and `e` are two uses of one term.

use super::origin::{OriginId, TokenSite};
use super::walk::Edge;

/// A term's position in its owner's term list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TermId(pub u32);

impl TermId {
    /// The position as an index.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// A written occurrence of a core term.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Use {
    /// The term.
    pub term: TermId,
    /// Where this occurrence was written.
    pub at: OriginId,
}

/// One untyped core term.
#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    /// An untyped literal payload.
    Atom(Literal),
    /// A reference for resolution to bind.
    Ref(NameKey),
    /// A head applied to ordered input edges.
    Apply {
        /// What is applied.
        head: Head,
        /// The inputs, in written order.
        inputs: Vec<Input>,
    },
    /// Ordered steps and an optional tail. It introduces no return
    /// target: a [`Term::Leave`] inside it names the enclosing lambda or
    /// owner.
    Region {
        /// The steps, in order.
        steps: Vec<Use>,
        /// The last expression, read for the region's value where its
        /// place gives it one (CTRL-10).
        tail: Option<Use>,
    },
    /// The introduction of a lexical binding.
    Bind {
        /// The name, its storage policy, and its written type and
        /// initializer (the binder's `annotation` and `default`), each in
        /// this one place. Boxed: a binder is several times the size of
        /// the other terms.
        binder: Box<Binder>,
    },
    /// A callable scope: a function expression (FN-17).
    Lambda {
        /// Its parameters.
        params: Vec<Binder>,
        /// Its written result type, when one is.
        result: Option<Use>,
        /// Its body: a region.
        body: Use,
    },
    /// Selection among guarded regions: `if`, `switch`, or the static
    /// choice of an undecided `<…>` run (GEN-14).
    Select {
        /// The value tested, for a `switch`; `None` for a choice by
        /// guards or a static one.
        subject: Option<Use>,
        /// The arms, in written order.
        arms: Vec<Arm>,
    },
    /// Iteration of a body over a domain.
    Iterate {
        /// What the iteration reads.
        kind: IterationKind,
        /// The iterable, the guard, or the quantified set.
        domain: Use,
        /// The names each iteration binds.
        binders: Vec<Binder>,
        /// The body read for each iteration.
        body: Use,
        /// What the iteration collects.
        collect: CollectionMode,
    },
    /// An explicit transfer to a return target.
    Leave {
        /// The scope it leaves.
        target: ReturnScope,
        /// The value it returns, when one is written.
        value: Option<Use>,
    },
    /// An unavailable input, with the children that could still be read.
    Gap {
        /// The readable children, in written order.
        surviving: Vec<Use>,
    },
}

impl Term {
    /// The input of an application in the operand slot `slot`.
    pub fn operand(&self, slot: Operand) -> Option<&Input> {
        match self {
            Term::Apply { inputs, .. } => inputs
                .iter()
                .find(|input| input.role == Role::Operand(slot)),
            _ => None,
        }
    }

    /// The uses the term holds, its edges to other terms: inputs and a
    /// callable head, steps and tail, a binding's written type and
    /// initializer, a lambda's parameter types, result and body, a
    /// selection's subject, arm bodies and tests, an iteration's domain
    /// and body, a returned value and a gap's surviving children.
    pub fn uses(&self) -> Vec<Use> {
        self.edges().into_iter().map(|(_, used)| used).collect()
    }

    /// [`Term::uses`], each with the edge that holds it.
    pub fn edges(&self) -> Vec<(Edge, Use)> {
        match self {
            Term::Atom(_) | Term::Ref(_) => Vec::new(),
            Term::Apply { head, inputs } => {
                let mut out: Vec<(Edge, Use)> = inputs
                    .iter()
                    .enumerate()
                    .map(|(index, input)| (Edge::Input(index), input.value))
                    .collect();
                if let Head::Callable(callee) = head {
                    out.push((Edge::Callee, *callee));
                }
                out
            }
            Term::Region { steps, tail } => steps
                .iter()
                .enumerate()
                .map(|(index, step)| (Edge::Step(index), *step))
                .chain(tail.map(|tail| (Edge::Tail, tail)))
                .collect(),
            Term::Bind { binder } => binder
                .annotation
                .map(|annotation| (Edge::Annotation, annotation))
                .into_iter()
                .chain(binder.default.map(|default| (Edge::Initializer, default)))
                .collect(),
            Term::Lambda {
                params,
                result,
                body,
            } => params
                .iter()
                .enumerate()
                .flat_map(|(index, param)| {
                    param
                        .annotation
                        .map(|annotation| (Edge::ParamAnnotation(index), annotation))
                        .into_iter()
                        .chain(
                            param
                                .default
                                .map(|default| (Edge::ParamDefault(index), default)),
                        )
                })
                .chain(result.map(|result| (Edge::Result, result)))
                .chain([(Edge::Body, *body)])
                .collect(),
            Term::Select { subject, arms } => {
                let mut out: Vec<(Edge, Use)> = subject
                    .iter()
                    .map(|subject| (Edge::Subject, *subject))
                    .collect();
                for (index, arm) in arms.iter().enumerate() {
                    out.push((Edge::ArmBody(index), arm.body));
                    if let Match::Boolean(test) | Match::Label(test) = arm.test {
                        out.push((Edge::ArmTest(index), test));
                    }
                }
                out
            }
            Term::Iterate { domain, body, .. } => {
                vec![(Edge::Domain, *domain), (Edge::Body, *body)]
            }
            Term::Leave { value, .. } => value.iter().map(|value| (Edge::Value, *value)).collect(),
            Term::Gap { surviving } => surviving
                .iter()
                .enumerate()
                .map(|(index, child)| (Edge::Surviving(index), *child))
                .collect(),
        }
    }
}

/// An untyped literal payload. Each keeps its written text: an integer's
/// type is not fixed until its place or a unary minus is known (EXPR-5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Literal {
    /// An integer, as written.
    Integer(Box<str>),
    /// A float, as written.
    Float(Box<str>),
    /// A string or text block, as written, quotes included.
    String(Box<str>),
    /// `true` or `false`.
    Bool(bool),
    /// `null`.
    Null,
    /// A duration, as written.
    Duration(Box<str>),
    /// A tenor, as written.
    Tenor(Box<str>),
    /// A temporal literal, as written.
    Temporal(Box<str>),
    /// The name of a member or field, as the key of a projection or an
    /// implied member (`.buy`).
    Member(Box<str>),
    /// One TYPE-25 selector, either `type` or a dotted field path.
    KeyPart(Box<str>, Vec<hgl_source::Span>),
    /// `_`: an entry or argument left out (TST-6, GEN-8). Distinct from
    /// zero, from `null` and from an omitted argument.
    Absent,
    /// `unbounded` as a list size (TYPE-10). Distinct from an omitted size.
    Unbounded,
    /// A constraint category: `struct`, `abstract struct` or `enum` (GEN-3).
    Category(Box<str>),
}

/// The key of a reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameKey {
    /// A reserved word that names a builtin type or type operation:
    /// `i64`, `signal`, `delta`, `error`, `str`.
    Builtin(Box<str>),
    /// A name as written, with its qualification: the sites of `pc`, `::`
    /// and `curve` for `pc::curve`. Each token keeps its spelling and its
    /// bytes, so resolution reports a fault at the segment written.
    Lexical(Vec<TokenSite>),
}

/// The Core operation bound by syntax (GEN-4). Keep the operator itself
/// so the HIR identity tables are the only mapping to Core spellings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreName {
    /// An operator with two operands, including a compound update.
    Binary(super::operators::BinaryOperator),
    /// An operator with one operand.
    Unary(super::operators::UnaryOperator),
    /// The index projection, `getitem_`.
    GetItem,
    /// The member projection, `getattr_`.
    GetAttr,
    /// A slice, `slice` (EXPR-35, GEN-19f).
    Slice,
}

impl CoreName {
    /// The spelling for Core lookup and for the builder's dump.
    pub fn identity(self) -> &'static str {
        match self {
            Self::Binary(operator) => operator.identity(),
            Self::Unary(operator) => operator.identity(),
            Self::GetItem => "getitem_",
            Self::GetAttr => "getattr_",
            Self::Slice => "slice",
        }
    }
}

impl std::fmt::Display for CoreName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.identity())
    }
}

/// What a [`Term::Apply`] applies.
#[derive(Debug, Clone, PartialEq)]
pub enum Head {
    /// A callable term: a call, a construction or a constraint call.
    Callable(Use),
    /// A Core identity that pinned Core declares for the operation:
    /// `add_`, `neg_`, `getitem_`, `getattr_` (the generics chapter:
    /// "Syntax binds these core identities").
    Identity(CoreName),
    /// An analyser primitive, where pinned Core declares no identity.
    Primitive(Primitive),
}

/// The analyser primitives: the fixed list of operations pinned Core
/// declares no identity for (body-tree design).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Primitive {
    /// GEN-14: comparison entries replacing a single list entry.
    /// Resolution splices them into their enclosing application.
    Entries,
    /// Aggregate construction.
    Aggregate(Aggregate),
    /// Type construction, one per type constructor.
    Type(TypeConstructor),
    /// Explicit generic arguments without an invocation: a function
    /// reference (FN-17) or a generic named type.
    Specialize,
    /// `type(e)`: the static type of a cold operand (TYPE-18).
    TypeQuery,
    /// A requirement predicate (GEN-3, GEN-15 to GEN-18).
    Predicate(Predicate),
    /// `lower..<upper` (EXPR-16).
    Range,
    /// A write to a place (EXPR-3, EXPR-15). A compound update pairs it
    /// with the binary identity the analyser dispatches.
    Store,
    /// `inject`: capability lookup (TIME-8).
    Capability,
    /// Hook registration (TIME-3 to TIME-7, NATIVE-3).
    Hook(Hook),
    /// `yield time: value`, a resumable effect (SOURCE-1 to SOURCE-4).
    Yield,
    /// `assert` (TST-4).
    Assert,
    /// `raises("code") { … }` (TST-10).
    Raises,
    /// `eval` (TST-5, RUN-6).
    Eval,
    /// `run` (RUN-1, TST-17).
    Run,
    /// `instantiate name<…>` (GEN-8).
    Instantiate,
    /// `bind name{…} at "path"` (SVC-11): the adaptor is its `target`,
    /// the path its `value`.
    Bind,
}

/// The aggregate constructions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aggregate {
    /// `(a, b)`, `(a,)`, `()` and the pair of an entry `k: v`.
    Product,
    /// `[…]`: a list, set, dictionary or trace, as its place selects.
    Sequence,
    /// `{…}`: a set, a dictionary or a contextually named struct.
    Braces,
}

/// The type constructors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeConstructor {
    /// `tuple<…>`.
    Tuple,
    /// `list<T>` or `list<T, n>`.
    List,
    /// `set<T>`.
    Set,
    /// `dict<K, V>`.
    Dict,
    /// `rolling_window<T, …>`.
    RollingWindow,
    /// `endpoint<T>`.
    Endpoint,
    /// `atomic<T>`.
    Atomic,
    /// `result<T, E>`.
    Result,
    /// `delta<T>`.
    Delta,
    /// `T?`.
    Nullable,
    /// TYPE-25: the operand with its selected key parts.
    Keyed,
    /// `strip_null(T)` (GEN-3).
    StripNull,
    /// `Ps[arg]` in a type position (GEN-17).
    PackMember,
    /// `...{T for f without key}`: the element of a pack (FN-19).
    Pack,
    /// A function type, with its callable phase (FN-17).
    Function(Phase),
}

/// A function type's callable phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// `fn(…)`.
    Temporal,
    /// `const fn(…)`.
    Value,
}

/// The requirement predicates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Predicate {
    /// `a && b`.
    And,
    /// `a || b`.
    Or,
    /// `!a`.
    Not,
    /// `T in {…}`, `T in struct` and `key in arg_keys(Ps)`.
    Membership,
    /// `T is Shape`.
    Is,
    /// `x as Shape`, the value cast at comparison precedence (EXPR-34).
    Cast,
    /// `a == b`.
    Equal,
    /// `a != b`.
    NotEqual,
    /// `comparable(T)` or `converts(A, B) -> C`.
    Call,
}

/// The hooks a node registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hook {
    /// `start`.
    Start,
    /// `stop`.
    Stop,
    /// `when`.
    When,
}

/// One input edge of an [`Term::Apply`].
#[derive(Debug, Clone, PartialEq)]
pub struct Input {
    /// What the input supplies.
    pub role: Role,
    /// How the input is read.
    pub mode: ReadMode,
    /// The value.
    pub value: Use,
    /// The input's own occurrence: an argument's, or the value's where
    /// the input has no written node of its own.
    pub at: OriginId,
}

impl Input {
    /// Whether this is a type argument written as an expansion, `...Ts`
    /// (GEN-10): only that has a site of its own around the type it gives.
    pub fn is_expansion(&self) -> bool {
        self.role == Role::Generic && self.at != self.value.at
    }
}

/// What an input supplies.
#[derive(Debug, Clone, PartialEq)]
pub enum Role {
    /// A positional argument or entry.
    Positional,
    /// A labelled argument, `label: value`.
    Labelled(TokenSite),
    /// A configuration entry, `{label: value}` (EXPR-10, RUN-6).
    Configuration(TokenSite),
    /// `...pack` (FN-19).
    Spread,
    /// A generic argument (GEN-8).
    Generic,
    /// A parameter of a function type, with its name where one is written
    /// (FN-17) and the cardinality written after its pack, `{1:*}`, by
    /// origin (GEN-10, GEN-17).
    Param(Option<TokenSite>, Option<OriginId>),
    /// A name an operation binds: each name of an `inject`.
    Binder,
    /// A named operand slot a primitive or identity defines.
    Operand(Operand),
}

/// The named operand slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operand {
    /// The receiver of a projection.
    Base,
    /// The index or member name of a projection.
    Key,
    /// The left operand of a binary identity.
    Left,
    /// The right operand of a binary identity.
    Right,
    /// The operand of a unary identity or a wrapping type.
    Sole,
    /// The result of a function type or a constraint call.
    Result,
    /// The written callee of a specialization or a constraint call.
    Callee,
    /// The place a store writes.
    Place,
    /// The value a store or a yield writes.
    Value,
    /// The time of a yield.
    Time,
    /// The guard of a `when`.
    Guard,
    /// The body of a hook or a `raises`.
    Body,
    /// The diagnostic code a `raises` expects.
    Code,
    /// The call an `eval` or a `run` runs, or the materialized callable.
    Target,
    /// The lower bound of a range.
    Lower,
    /// The upper bound of a range.
    Upper,
    /// The element of a membership test.
    Element,
    /// The set of a membership test.
    Domain,
    /// The element type of a pack.
    ElementType,
    /// The callable of a pack's `for f without key` clause.
    For,
    /// A key a pack's `for f without key` clause excludes.
    Excluded,
    /// The position a slice begins at (EXPR-35). Each of its three is left
    /// out where the brackets leave it out.
    Begin,
    /// The position a slice stops before.
    End,
    /// The step of a slice.
    Step,
}

impl Operand {
    /// The slot's name, as dumps print it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Operand::Base => "base",
            Operand::Key => "key",
            Operand::Left => "left",
            Operand::Right => "right",
            Operand::Sole => "operand",
            Operand::Result => "result",
            Operand::Callee => "callee",
            Operand::Place => "place",
            Operand::Value => "value",
            Operand::Time => "time",
            Operand::Guard => "guard",
            Operand::Body => "body",
            Operand::Code => "code",
            Operand::Target => "target",
            Operand::Lower => "lower",
            Operand::Upper => "upper",
            Operand::Element => "element",
            Operand::Domain => "domain",
            Operand::ElementType => "element_type",
            Operand::For => "for",
            Operand::Excluded => "without",
            Operand::Begin => "begin",
            Operand::End => "end",
            Operand::Step => "step",
        }
    }
}

/// How an input is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadMode {
    /// An ordinary value.
    Value,
    /// A place a store writes (EXPR-3).
    Place,
    /// A type operand.
    Type,
    /// A cold operand, checked and never run (TYPE-18).
    Cold,
    /// A region read only when a condition holds: a short-circuit
    /// operand or a hook body (EXPR-6).
    Conditional,
}

/// One arm of a [`Term::Select`].
#[derive(Debug, Clone, PartialEq)]
pub struct Arm {
    /// What selects the arm.
    pub test: Match,
    /// The arm's region or term.
    pub body: Use,
    /// Where the arm is written.
    pub at: OriginId,
}

/// What selects an arm.
#[derive(Debug, Clone, PartialEq)]
pub enum Match {
    /// A Boolean guard (CTRL-1).
    Boolean(Use),
    /// A `case` label (CTRL-6).
    Label(Use),
    /// `else` or `default`.
    Default,
    /// A static choice that resolution decides once (GEN-14).
    Static(StaticChoice),
}

/// The readings of an undecided `<…>` run (GEN-14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticChoice {
    /// The generic construction or call, guarded by the original name
    /// even if the selection encloses a larger expression (GEN-14).
    Constructor {
        /// The use of the original name.
        guard: Use,
        /// FN-10: functions between the guard and this particular
        /// enclosing slot, innermost first. A shared Ref has many paths.
        lambdas: Box<[TermId]>,
    },
    /// The two comparisons.
    Comparison,
}

/// What an [`Term::Iterate`] reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IterationKind {
    /// Each member of an iterable or a range (`for`, a comprehension, a
    /// quantifier).
    Each,
    /// A guard reread before each iteration (`while`). A missing guard
    /// gives an always-open domain.
    While,
}

/// What an iteration collects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectionMode {
    /// Nothing: a statement loop.
    Nothing,
    /// A list, element by element (EXPR-17).
    List,
    /// A keyed pack (FN-19).
    Pack,
    /// Every member must satisfy the body (`each`, GEN-18).
    All,
    /// Some member must satisfy the body (`any`, GEN-18).
    Any,
}

/// The target of a [`Term::Leave`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnScope {
    /// The owner's own body.
    Owner,
    /// The enclosing function expression.
    Lambda(TermId),
}

/// A name a term or a descriptor introduces, with its site and policy.
#[derive(Debug, Clone, PartialEq)]
pub struct Binder {
    /// The name as written; `None` where recovery lost it.
    pub name: Option<TokenSite>,
    /// Where the binder is written.
    pub at: OriginId,
    /// How the name stores or passes its value.
    pub policy: Policy,
    /// The passing mode fixed by the builder (FN-5, FN-15, FN-16).
    pub passing: Passing,
    /// The modifier words written before the name (`const`, `var`,
    /// `ref`), in order.
    pub modifiers: Vec<TokenSite>,
    /// The written type, when one is.
    pub annotation: Option<Use>,
    /// The written default, when one is; a `let`'s or a `state`'s
    /// initializer.
    pub default: Option<Use>,
    /// The `=` that starts the default, or the glued `>=` standing for it
    /// under LEX-17 recovery; `None` where there is no default.
    pub assign: Option<TokenSite>,
    /// A pack's written cardinality, `{1:*}` (FN-19, GEN-17), by origin.
    pub cardinality: Option<OriginId>,
}

impl Binder {
    /// ERR-9: a recovered modifier without an identifier is no parameter name.
    pub fn parameter_name(&self) -> Option<&TokenSite> {
        self.name.as_ref().filter(|name| name.is_identifier())
    }
}

/// How a parameter is passed, independent of its pack or storage policy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Passing {
    /// No passing modifier.
    #[default]
    Ordinary,
    /// Compile-time value (FN-5).
    Const,
    /// Mutable copy (FN-15).
    Var,
    /// Reference (FN-16).
    Ref,
}

/// How a binder stores or passes its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// `let`.
    Let,
    /// `var`.
    Var,
    /// `state` (TIME-3).
    State,
    /// `cache` (TIME-4).
    Cache,
    /// A name `inject` binds (TIME-8).
    Inject,
    /// A parameter; its modifiers say how it is passed (FN-5, FN-15).
    Parameter,
    /// A pack parameter (FN-19): `...T` or `...{T for f}`.
    Pack,
    /// A configuration parameter (FN-18).
    Configuration,
    /// A generic type parameter (GEN-1).
    GenericType,
    /// A generic pack parameter (GEN-17).
    GenericPack,
    /// A generic value parameter, `const N: i64` (GEN-13).
    GenericValue,
    /// A function expression's parameter.
    Lambda,
    /// A loop's, a comprehension's or a quantifier's name.
    Iteration,
    /// A struct field (TYPE-3).
    Field,
    /// A struct field given a new default, `name = value` (TYPE-4).
    Override,
    /// An enum member (TYPE-7).
    Member,
    /// A native type's property (NATIVE-6).
    Property,
    /// An operator property, `associative` or `identity = 0` (GEN-9).
    OperatorProperty,
}

impl Policy {
    /// The policy's name, as dumps print it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Policy::Let => "let",
            Policy::Var => "var",
            Policy::State => "state",
            Policy::Cache => "cache",
            Policy::Inject => "inject",
            Policy::Parameter => "param",
            Policy::Pack => "pack",
            Policy::Configuration => "config",
            Policy::GenericType => "generic",
            Policy::GenericPack => "generic_pack",
            Policy::GenericValue => "generic_value",
            Policy::Lambda => "lambda",
            Policy::Iteration => "iteration",
            Policy::Field => "field",
            Policy::Override => "override",
            Policy::Member => "member",
            Policy::Property => "property",
            Policy::OperatorProperty => "operator_property",
        }
    }
}
