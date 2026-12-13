//! Origins: where each core term was written, and how.
//!
//! The builder (`crate::body`) erases surface syntax: `(e)` and `e` give
//! one term, `x += 1` gives a `store` and an `add_`. A rule that judges how
//! something was *written* reads the term's origin instead (body-tree
//! design, rule 3): its [`WrittenForm`], its byte span in the original
//! file, the tokens that matter to a rule, and the number of written
//! syntax nodes, which the reading budgets charge (EXPR-5,
//! `reading.limit`).
//!
//! The [`WrittenForm`] catalogue is closed: one tag per parser node kind,
//! named after the kind without a trailing `Expr` or `Stmt`, with three
//! exceptions the design fixes. A `Literal` has one tag per token class;
//! an application's file-level `RunStmt` and `StoreStmt` are `RunItem`
//! and `StoreItem`, so that `RunStmt` does not collide with `RunExpr`;
//! and `Missing`, `Recovered` and `UnreadComparison` stand for what has no
//! node of its own.

use hgl_parser::{HasSpan, SyntaxKind, SyntaxToken};
use hgl_source::Span;

/// Declares [`WrittenForm`], its names and the node kinds that map to it
/// one-to-one, from one list (the "write the list once" technique of
/// `hgl_parser`'s kind table). A test fails on a node kind the parser adds
/// that this list misses, and on a tag no golden prints.
macro_rules! written_forms {
    (
        kinds { $( $form:ident = $kind:ident ),* $(,)? }
        literals { $( $literal:ident ),* $(,)? }
        synthetic { $( $synthetic:ident ),* $(,)? }
    ) => {
        /// How a core term was written: the tag of its origin.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub(crate) enum WrittenForm {
            $( #[doc = concat!("A `", stringify!($kind), "` node.")] $form, )*
            $( #[doc = concat!("A literal of token class `", stringify!($literal), "`.")] $literal, )*
            $( #[doc = concat!("`", stringify!($synthetic), "`: no node kind of its own.")] $synthetic, )*
        }

        impl WrittenForm {
            /// Every tag of the catalogue, in declaration order.
            #[cfg(test)]
            pub(crate) const ALL: &'static [WrittenForm] = &[
                $( WrittenForm::$form, )*
                $( WrittenForm::$literal, )*
                $( WrittenForm::$synthetic, )*
            ];

            /// The tag's name, as goldens and dumps print it.
            pub(crate) fn name(self) -> &'static str {
                match self {
                    $( WrittenForm::$form => stringify!($form), )*
                    $( WrittenForm::$literal => stringify!($literal), )*
                    $( WrittenForm::$synthetic => stringify!($synthetic), )*
                }
            }

            /// The tag of a node kind that is not a `Literal`, or `None`
            /// for a token kind and for `Literal`, whose tag depends on
            /// its token ([`WrittenForm::of_literal`]).
            pub(super) fn of_kind(kind: SyntaxKind) -> Option<WrittenForm> {
                match kind {
                    $( SyntaxKind::$kind => Some(WrittenForm::$form), )*
                    _ => None,
                }
            }
        }
    };
}

written_forms! {
    kinds {
        SourceFile = SourceFile, Fragment = Fragment,
        ModuleDecl = ModuleDecl, ApplicationDecl = ApplicationDecl,
        RunItem = RunStmt, StoreItem = StoreStmt,
        ModulePath = ModulePath, UseDecl = UseDecl, ImportSet = ImportSet,
        QualifiedName = QualifiedName,
        FnDecl = FnDecl, WarningAnnotation = WarningAnnotation,
        TimeoutAnnotation = TimeoutAnnotation, ConfigParamList = ConfigParamList,
        ParamList = ParamList, Param = Param, FunctionType = FunctionType,
        FunctionTypeParam = FunctionTypeParam, PackType = PackType, PackFor = PackFor,
        Cardinality = Cardinality, ReturnType = ReturnType, ArrowBody = ArrowBody,
        GenericParams = GenericParams, GenericParam = GenericParam,
        RequiresClause = RequiresClause, ConstraintBinary = ConstraintBinary,
        ConstraintNot = ConstraintNot, ConstraintParen = ConstraintParen,
        ConstraintRelation = ConstraintRelation, ConstraintCall = ConstraintCall,
        ConstraintEach = ConstraintEach, ConstraintAny = ConstraintAny,
        ConstraintValue = ConstraintValue, ConstraintSet = ConstraintSet,
        ConstraintCategory = ConstraintCategory,
        ConstantDecl = ConstantDecl, ErrorCodesDecl = ErrorCodesDecl, ErrorCode = ErrorCode,
        StructDecl = StructDecl, StructBases = StructBases,
        StructMember = StructMember, EnumDecl = EnumDecl, EnumMember = EnumMember,
        OperatorDecl = OperatorDecl, OperatorProperties = OperatorProperties,
        OperatorProperty = OperatorProperty, InstantiateDecl = InstantiateDecl,
        Instantiation = Instantiation, NativeTypeDecl = NativeTypeDecl,
        NativeProperty = NativeProperty, NativeFnDecl = NativeFnDecl,
        NativeContractBody = NativeContractBody, NativeHook = NativeHook,
        TestDecl = TestDecl, TestContext = TestContext,
        ScalarType = ScalarType, NamedType = NamedType, PackMemberType = PackMemberType,
        StripNullType = StripNullType, GenericArgs = GenericArgs,
        TypeExpansion = TypeExpansion, TupleType = TupleType,
        ListType = ListType, UnboundedSize = UnboundedSize, SetType = SetType,
        DictType = DictType, RollingWindowType = RollingWindowType,
        SignalType = SignalType, EndpointType = EndpointType, AtomicType = AtomicType,
        ResultType = ResultType, ErrorType = ErrorType, DeltaType = DeltaType,
        NullableType = NullableType,
        Name = NameExpr, ImpliedMember = ImpliedMember, Paren = ParenExpr,
        Tuple = TupleExpr, Sequence = SequenceExpr, Set = SetExpr, Keyed = KeyedExpr,
        ListComprehension = ListComprehension, PackComprehension = PackComprehension,
        PackKeyMembership = PackKeyMembership, Range = RangeExpr,
        SequencePair = SequencePair, Hole = Hole, TypedConstructor = TypedConstructor,
        UndecidedConstructor = UndecidedConstructor, FunctionReference = FunctionReference,
        DeltaConstructor = DeltaConstructor, TypeCall = TypeCall, TypeOf = TypeOfExpr,
        Fn = FnExpr, LambdaParam = LambdaParam, If = IfExpr, Eval = EvalExpr,
        Run = RunExpr, Block = Block, Call = CallExpr, Index = IndexExpr,
        Member = MemberExpr, Unary = UnaryExpr, Binary = BinaryExpr,
        OperatorConfig = OperatorConfig, ConfigArg = ConfigArg, ArgList = ArgList,
        Arg = Arg, PackSpreadArg = PackSpreadArg,
        LocalDecl = LocalDecl, Assign = AssignStmt, Return = ReturnStmt,
        Expr = ExprStmt, StateDecl = StateDecl, CacheDecl = CacheDecl,
        InjectDecl = InjectDecl, LifecycleBlock = LifecycleBlock, When = WhenStmt,
        For = ForStmt, While = WhileStmt, Yield = YieldStmt, Switch = SwitchStmt,
        SwitchCase = SwitchCase, SwitchDefault = SwitchDefault, Assert = AssertStmt,
        RaisesAssertion = RaisesAssertion, Error = Error,
    }
    literals { Integer, Float, String, TextBlock, Bool, Null, Duration, Tenor, Temporal }
    synthetic { Missing, Recovered, UnreadComparison }
}

impl WrittenForm {
    /// The tag of a `Literal` node whose token is `token`: one tag per
    /// token class (EXPR-5, LEX-25). `None` for a token no literal holds.
    pub(super) fn of_literal(token: SyntaxKind, text: &str) -> Option<WrittenForm> {
        Some(match token {
            SyntaxKind::Int => WrittenForm::Integer,
            SyntaxKind::Float => WrittenForm::Float,
            SyntaxKind::Str if text.starts_with("\"\"\"") => WrittenForm::TextBlock,
            SyntaxKind::Str => WrittenForm::String,
            SyntaxKind::KwTrue | SyntaxKind::KwFalse => WrittenForm::Bool,
            SyntaxKind::KwNull => WrittenForm::Null,
            SyntaxKind::Duration => WrittenForm::Duration,
            SyntaxKind::Tenor => WrittenForm::Tenor,
            SyntaxKind::Temporal => WrittenForm::Temporal,
            _ => return None,
        })
    }

    /// True for the forms the callback capture search and diagnostic
    /// attribution treat as a written scope: an arrow body, a local
    /// declaration, a return, an assignment, an expression statement, a
    /// `for`, a `while` or a `switch` (body-tree design, "Reading fuel").
    pub(crate) fn is_scope(self) -> bool {
        matches!(
            self,
            WrittenForm::ArrowBody
                | WrittenForm::LocalDecl
                | WrittenForm::Return
                | WrittenForm::Assign
                | WrittenForm::Expr
                | WrittenForm::For
                | WrittenForm::While
                | WrittenForm::Switch
        )
    }
}

/// What a token does in its written node. The dump prints a token with
/// its role; a rule asks for the token of a role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenRole {
    /// A declared or used name: the name of a declaration, a binder, a
    /// callee or a member.
    Name,
    /// A modifier word: `export`, `const`, `impl`, `native`, `abstract`,
    /// `var`, `ref`.
    Modifier,
    /// The label of an argument, a configuration entry or a field.
    Label,
    /// A reserved or contextual word that selects the form: `fn`, `if`,
    /// `in`, `each`.
    Keyword,
    /// An opening delimiter: `(`, `[`, `{` or a generic `<`.
    Open,
    /// A closing delimiter: `)`, `]`, `}` or a generic `>`.
    Close,
    /// `,`.
    Comma,
    /// `:` or `;`.
    Colon,
    /// `::` of a qualified name.
    Qualifier,
    /// `=>` or `->`.
    Arrow,
    /// An operator symbol, a compound assignment or `..<`.
    Operator,
    /// `=` of an initializer, a default or an assignment.
    Equals,
    /// `.` of a member or a path.
    Dot,
    /// `...` of a pack or a spread.
    Ellipsis,
    /// `?` of a nullable type.
    Question,
    /// `@` of an annotation.
    At,
    /// `_`.
    Placeholder,
    /// The token of a literal.
    Literal,
    /// A token the lexer could not read.
    Unknown,
}

impl TokenRole {
    /// The role's name, as dumps print it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            TokenRole::Name => "name",
            TokenRole::Modifier => "modifier",
            TokenRole::Label => "label",
            TokenRole::Keyword => "keyword",
            TokenRole::Open => "open",
            TokenRole::Close => "close",
            TokenRole::Comma => "comma",
            TokenRole::Colon => "colon",
            TokenRole::Qualifier => "qualifier",
            TokenRole::Arrow => "arrow",
            TokenRole::Operator => "operator",
            TokenRole::Equals => "equals",
            TokenRole::Dot => "dot",
            TokenRole::Ellipsis => "ellipsis",
            TokenRole::Question => "question",
            TokenRole::At => "at",
            TokenRole::Placeholder => "placeholder",
            TokenRole::Literal => "literal",
            TokenRole::Unknown => "unknown",
        }
    }

    /// The role a token of `kind` has directly inside a node of
    /// `parent`, before the builder refines it (a name to a label or a
    /// modifier). A `<` or `>` is an operator in a comparison and a
    /// delimiter everywhere else.
    pub(super) fn of(kind: SyntaxKind, parent: SyntaxKind) -> TokenRole {
        use SyntaxKind as K;
        match kind {
            K::Ident => TokenRole::Name,
            K::Int | K::Float | K::Str | K::Duration | K::Tenor | K::Temporal => TokenRole::Literal,
            K::KwTrue | K::KwFalse | K::KwNull if parent == K::Literal => TokenRole::Literal,
            K::KwExport | K::KwAbstract | K::KwImpl | K::KwRef => TokenRole::Modifier,
            K::LParen | K::LBracket | K::LBrace => TokenRole::Open,
            K::RParen | K::RBracket | K::RBrace => TokenRole::Close,
            K::Lt | K::Gt if matches!(parent, K::BinaryExpr | K::ConstraintRelation) => {
                TokenRole::Operator
            }
            K::Lt => TokenRole::Open,
            K::Gt => TokenRole::Close,
            K::Comma => TokenRole::Comma,
            K::Colon | K::Semicolon => TokenRole::Colon,
            K::ColonColon => TokenRole::Qualifier,
            K::Arrow | K::FatArrow => TokenRole::Arrow,
            K::Eq => TokenRole::Equals,
            K::Dot => TokenRole::Dot,
            K::Ellipsis => TokenRole::Ellipsis,
            K::Question => TokenRole::Question,
            K::At => TokenRole::At,
            K::Placeholder => TokenRole::Placeholder,
            K::Unknown => TokenRole::Unknown,
            K::RangeUntil
            | K::Bang
            | K::Plus
            | K::Minus
            | K::Star
            | K::Slash
            | K::SlashSlash
            | K::SlashSlashEq
            | K::Percent
            | K::PercentEq
            | K::AmpAmp
            | K::PipePipe
            | K::PlusEq
            | K::MinusEq
            | K::StarEq
            | K::SlashEq
            | K::EqEq
            | K::BangEq
            | K::LtEq
            | K::GtEq
            | K::Spaceship => TokenRole::Operator,
            _ => TokenRole::Keyword,
        }
    }
}

/// One written token: its spelling and its bytes in the original file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TokenSite {
    /// The token's kind.
    kind: SyntaxKind,
    /// Its text as written.
    pub(crate) text: Box<str>,
    /// Its bytes in the original file, a documentation comment included.
    pub(crate) span: Span,
}

impl TokenSite {
    /// The site of `token`.
    pub(super) fn of(token: &SyntaxToken) -> TokenSite {
        TokenSite {
            kind: token.kind(),
            text: token.text().into(),
            span: token.span(),
        }
    }

    /// FN-14: the function expression keyword.
    pub(crate) fn is_fn(&self) -> bool {
        self.kind == SyntaxKind::KwFn
    }

    /// True for an identifier: a name, or a word the language reads in
    /// context only (LEX-10), which the lexer gives as a name.
    pub(crate) fn is_identifier(&self) -> bool {
        self.kind == SyntaxKind::Ident
    }

    /// True for the `::` of a qualified name.
    pub(crate) fn is_qualifier(&self) -> bool {
        self.kind == SyntaxKind::ColonColon
    }

    /// True for a string literal.
    pub(crate) fn is_string(&self) -> bool {
        self.kind == SyntaxKind::Str
    }

    /// True for the `var` keyword.
    pub(crate) fn is_var(&self) -> bool {
        self.kind == SyntaxKind::KwVar
    }

    /// True for the `<` of a comparison or a generic application.
    pub(crate) fn is_less_than(&self) -> bool {
        self.kind == SyntaxKind::Lt
    }

    /// True for the `ref` keyword (FN-16).
    pub(crate) fn is_ref(&self) -> bool {
        self.kind == SyntaxKind::KwRef
    }

    /// True for the `...` of a pack or a spread (FN-8, FN-19).
    pub(crate) fn is_ellipsis(&self) -> bool {
        self.kind == SyntaxKind::Ellipsis
    }

    /// True for an integer literal.
    pub(crate) fn is_integer(&self) -> bool {
        self.kind == SyntaxKind::Int
    }

    /// True for the `=` of an initializer, a default or an assignment.
    pub(crate) fn is_equals(&self) -> bool {
        self.kind == SyntaxKind::Eq
    }

    /// True for `:`.
    pub(crate) fn is_colon(&self) -> bool {
        self.kind == SyntaxKind::Colon
    }

    /// True for `-`.
    pub(crate) fn is_minus(&self) -> bool {
        self.kind == SyntaxKind::Minus
    }

    /// True for `!`.
    pub(crate) fn is_bang(&self) -> bool {
        self.kind == SyntaxKind::Bang
    }

    /// True for `&&`.
    pub(crate) fn is_and(&self) -> bool {
        self.kind == SyntaxKind::AmpAmp
    }

    /// True for `==`.
    pub(crate) fn is_equal_equal(&self) -> bool {
        self.kind == SyntaxKind::EqEq
    }

    /// True for `!=`.
    pub(crate) fn is_bang_equal(&self) -> bool {
        self.kind == SyntaxKind::BangEq
    }

    /// True for the `when` keyword (TIME-3, NATIVE-3).
    pub(crate) fn is_when(&self) -> bool {
        self.kind == SyntaxKind::KwWhen
    }

    /// True for the `start` keyword (TIME-5).
    pub(crate) fn is_start(&self) -> bool {
        self.kind == SyntaxKind::KwStart
    }

    /// True for the `stop` keyword (TIME-5).
    pub(crate) fn is_stop(&self) -> bool {
        self.kind == SyntaxKind::KwStop
    }
}

/// An origin's position in its owner's origin table. Local to the owner
/// (or to the file header, for a file's own records).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct OriginId(pub(crate) u32);

impl OriginId {
    /// The position as an index.
    pub(crate) fn index(self) -> usize {
        self.0 as usize
    }
}

/// Where and how one core term, input or wrapper was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Origin {
    /// The written form.
    pub(crate) form: WrittenForm,
    /// The half-open byte span in the original file. A missing child has
    /// an empty span at its insertion site.
    pub(crate) span: Span,
    /// The tokens directly inside the written node, without trivia, each
    /// with its role. A synthetic origin lists the sites it stands for.
    pub(crate) tokens: Vec<(TokenRole, TokenSite)>,
    /// The rowan `descendants().count()` of the written node, the node
    /// included, taken before desugaring. Zero for a missing child and a
    /// generated term: they add no reading allowance (EXPR-5).
    pub(crate) written_node_count: u32,
    /// The written node's position in its tree's preorder. It breaks
    /// ties between equal spans: the outermost node comes first.
    pub(crate) source_order: u32,
    /// The occurrence an erased wrapper stands around: the operand of
    /// `(e)`, the expression of an expression statement, the type of a
    /// `-> T`.
    pub(crate) wrapped: Option<OriginId>,
    /// EXPR-2: the argument list of an application, including an empty list.
    pub(crate) arguments: Option<OriginId>,
    /// EXPR-2: the application enclosing this list, for deferred calls.
    pub(crate) application: Option<OriginId>,
    /// A call or operator wrote a braced configuration, including an empty one the
    /// parser rejected (EXPR-10).
    pub(crate) has_configuration: bool,
    /// The outermost written scope containing this origin whose form
    /// [`WrittenForm::is_scope`], or else the owner's own origin.
    pub(crate) enclosing_scope: Option<OriginId>,
    /// True for an origin with a rowan node of its own; false for
    /// `Missing`, `Recovered` and `UnreadComparison`.
    pub(crate) written: bool,
}

impl Origin {
    /// Whether this origin has its own written node. Converted readers
    /// keep this flag distinct from the module's written-type table.
    pub(crate) fn is_written(&self) -> bool {
        self.written
    }
}
