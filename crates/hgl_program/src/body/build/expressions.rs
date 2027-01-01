//! Lowering of expressions, and the dispatch every node goes through.
//!
//! The lowering tables are the body-tree design's "Values, calls and
//! places". Operators bind the Core identity the generics chapter names
//! ("Syntax binds these core identities"); an index or a member applies
//! `getitem_` or `getattr_` to a base and a key.

use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode};

use super::super::operators::{BinaryOperator, UnaryOperator};
use super::super::origin::{TokenRole, TokenSite};
use super::super::terms::{
    Aggregate, Arm, CollectionMode, CoreName, Head, Input, IterationKind, Literal, Match, NameKey,
    Operand, Policy, Predicate, Primitive, ReadMode, Role, Term, Use,
};
use super::{Kids, Lower, tokens};

/// True for a node kind that is a type.
pub(super) fn is_type(kind: SyntaxKind) -> bool {
    use SyntaxKind as K;
    matches!(
        kind,
        K::ScalarType
            | K::NamedType
            | K::PackMemberType
            | K::StripNullType
            | K::TupleType
            | K::ListType
            | K::SetType
            | K::DictType
            | K::RollingWindowType
            | K::SignalType
            | K::EndpointType
            | K::AtomicType
            | K::ResultType
            | K::ErrorType
            | K::DeltaType
            | K::NullableType
            | K::KeyedType
            | K::FunctionType
    )
}

/// The Core identity of a binary operator token (the generics chapter:
/// "Syntax binds these core identities"), or of a compound assignment's.
pub(super) fn binary_identity(kind: SyntaxKind) -> Option<CoreName> {
    use SyntaxKind as K;
    Some(CoreName::Binary(match kind {
        K::Plus | K::PlusEq => BinaryOperator::Add,
        K::Minus | K::MinusEq => BinaryOperator::Subtract,
        K::Star | K::StarEq => BinaryOperator::Multiply,
        K::Slash | K::SlashEq => BinaryOperator::Divide,
        K::SlashSlash | K::SlashSlashEq => BinaryOperator::FloorDivide,
        K::Percent | K::PercentEq => BinaryOperator::Modulo,
        K::EqEq => BinaryOperator::Equal,
        K::BangEq => BinaryOperator::NotEqual,
        K::Lt => BinaryOperator::Less,
        K::LtEq => BinaryOperator::LessEqual,
        K::Gt => BinaryOperator::Greater,
        K::GtEq => BinaryOperator::GreaterEqual,
        K::Spaceship => BinaryOperator::Compare,
        K::AmpAmp => BinaryOperator::And,
        K::PipePipe => BinaryOperator::Or,
        _ => return None,
    }))
}

impl Lower<'_> {
    /// Every node kind's lowering.
    pub(super) fn dispatch(&mut self, node: &SyntaxNode) -> Use {
        use SyntaxKind as K;
        match node.kind() {
            K::Literal => self.literal(node),
            K::NameExpr => self.name(node),
            K::ImpliedMember => self.implied_member(node),
            K::ParenExpr | K::ConstraintParen => self.group(node),
            K::TupleExpr => self.aggregate(node, Aggregate::Product),
            K::SequenceExpr => self.aggregate(node, Aggregate::Sequence),
            K::SetExpr | K::KeyedExpr | K::ConstraintSet => self.aggregate(node, Aggregate::Braces),
            K::SequencePair => self.pair(node),
            K::Hole => {
                let site = self.origin(node);
                self.atom(Literal::Absent, site)
            }
            K::ListComprehension => self.comprehension(node, CollectionMode::List),
            K::PackComprehension => self.comprehension(node, CollectionMode::Pack),
            K::PackKeyMembership => self.pack_key_membership(node),
            K::RangeExpr => self.range(node),
            K::TypedConstructor | K::DeltaConstructor | K::TypeCall => self.construction(node),
            K::UndecidedConstructor => self.construction(node),
            K::FunctionReference | K::InterfaceReference => self.function_reference(node),
            K::BindTarget => self.bind_target(node),
            K::TypeOfExpr => self.type_query(node),
            K::FnExpr => self.lambda(node),
            K::IfExpr => self.conditional(node),
            K::EvalExpr => self.run_form(node, Primitive::Eval),
            K::RunExpr => self.run_form(node, Primitive::Run),
            K::CallExpr => self.call(node),
            K::IndexExpr => self.index(node),
            K::SliceExpr => self.slice(node),
            K::MemberExpr => self.projection_member(node),
            K::UnaryExpr => self.unary(node),
            K::BinaryExpr => self.binary(node),
            K::Arg | K::ConfigArg | K::PackSpreadArg => self.argument_value(node),
            K::Block
            | K::ArrowBody
            | K::LocalDecl
            | K::AssignStmt
            | K::ReturnStmt
            | K::ExprStmt
            | K::StateDecl
            | K::CacheDecl
            | K::InjectDecl
            | K::LifecycleBlock
            | K::WhenStmt
            | K::ForStmt
            | K::WhileStmt
            | K::YieldStmt
            | K::SwitchStmt
            | K::AssertStmt
            | K::RaisesAssertion
            | K::NativeContractBody
            | K::NativeHook => self.statement(node),
            kind if is_type(kind) => self.type_term(node),
            K::ReturnType | K::RequiresClause | K::TypeExpansion | K::ConstraintArg => {
                self.annotation(node)
            }
            K::ConstraintBinary
            | K::ConstraintNot
            | K::ConstraintRelation
            | K::IsExpr
            | K::ConstraintCall
            | K::ConstraintEach
            | K::ConstraintAny
            | K::ConstraintValue
            | K::ConstraintCategory
            | K::PackType
            | K::PackFor
            | K::UnboundedSize
            | K::Instantiation
            | K::Served => self.type_term(node),
            _ => self.gap(node),
        }
    }

    /// `42`, `"text"`, `true`, `null`, `1h30m`: an atom that keeps its
    /// written text (EXPR-5).
    fn literal(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let Some(token) = tokens(node).next() else {
            return self.gap(node);
        };
        let text: Box<str> = token.text().into();
        let literal = match token.kind() {
            SyntaxKind::Int => Literal::Integer(text),
            SyntaxKind::Float => Literal::Float(text),
            SyntaxKind::Str => Literal::String(text),
            SyntaxKind::KwTrue => Literal::Bool(true),
            SyntaxKind::KwFalse => Literal::Bool(false),
            SyntaxKind::KwNull => Literal::Null,
            SyntaxKind::Duration => Literal::Duration(text),
            SyntaxKind::Tenor => Literal::Tenor(text),
            SyntaxKind::Temporal => Literal::Temporal(text),
            _ => return self.gap(node),
        };
        self.atom(literal, site)
    }

    /// The path a name or a qualified name writes: `pc`, `::`, `curve`.
    /// A qualified path keeps its `::`, so that one the parser could not
    /// read whole (`pc::`) is still a qualified one.
    pub(super) fn path(&self, node: &SyntaxNode) -> Vec<TokenSite> {
        match node
            .children()
            .find(|child| child.kind() == SyntaxKind::QualifiedName)
        {
            Some(qualified) => tokens(&qualified)
                .map(|token| TokenSite::of(&token))
                .collect(),
            None => tokens(node)
                .filter(|token| token.kind() != SyntaxKind::ColonColon)
                .take(1)
                .map(|token| TokenSite::of(&token))
                .collect(),
        }
    }

    /// `price` or `pc::curve`: a reference that keeps its qualification.
    fn name(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let path = self.path(node);
        if path.is_empty() {
            return self.gap(node);
        }
        self.leaf(Term::Ref(NameKey::Lexical(path)), site)
    }

    /// `.buy`: member lookup whose receiver is the expected type (TYPE-7).
    fn implied_member(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let name = tokens(node)
            .filter(|token| token.kind() != SyntaxKind::Dot)
            .last();
        let key = match name {
            Some(name) => self.atom(Literal::Member(name.text().into()), site),
            None => self.missing(node, node.span().end),
        };
        self.set(
            id,
            Term::Apply {
                head: Head::Identity(CoreName::GetAttr),
                inputs: vec![operand(Operand::Key, ReadMode::Value, key)],
            },
        );
        Use { term: id, at: site }
    }

    /// `(e)` or a parenthesized constraint: the operand's term, used at
    /// the group (EXPR-1).
    fn group(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let mut kids = Kids::of(node);
        let inner = match kids.take(|_| true) {
            Some(inner) => self.lower(&inner),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::LParen])),
        };
        let main = self.wrap(site, inner);
        self.finish(node, main, kids)
    }

    /// A tuple, a bracket sequence, a braced set or keyed collection, or
    /// a constraint's set: aggregate construction with ordered entries.
    fn aggregate(&mut self, node: &SyntaxNode, aggregate: Aggregate) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let entries: Vec<_> = node.children().filter(|kid| !self.is_owner(kid)).collect();
        let inputs = self.entries(id, &entries, |lower, entry| {
            let value = lower.lower(entry);
            Input {
                role: Role::Positional,
                mode: mode_of(entry),
                value,
                at: value.at,
            }
        });
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Aggregate(aggregate)),
                inputs,
            },
        );
        Use { term: id, at: site }
    }

    /// `key: value` in a collection: a product of the two (EXPR-9).
    fn pair(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let colon = self.insertion(node, &[SyntaxKind::Colon]);
        let key = match kids.take(|kid| kid.span().end <= colon) {
            Some(key) => self.lower(&key),
            None => self.missing(node, node.span().start),
        };
        let value = match kids.take(|_| true) {
            Some(value) => self.lower(&value),
            None => self.missing(node, colon),
        };
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Aggregate(Aggregate::Product)),
                inputs: vec![
                    operand(Operand::Key, ReadMode::Value, key),
                    operand(Operand::Value, ReadMode::Value, value),
                ],
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `[for x in xs: e]` or `{for k in arg_keys(Ps): e}`: iteration that
    /// collects (EXPR-17, FN-19).
    fn comprehension(&mut self, node: &SyntaxNode, collect: CollectionMode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let binders = self.iteration_binders(node);
        let mut kids = Kids::of(node);
        // The parser can keep the entry after `:` when the iterable is missing.
        let colon = self.insertion(node, &[SyntaxKind::Colon]);
        let domain = match kids.take(|kid| kid.span().end <= colon) {
            Some(domain) => self.lower(&domain),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::Ident])),
        };
        let body = match kids.after(colon, |_| true) {
            Some(body) => self.lower(&body),
            None => self.missing(node, colon),
        };
        self.set(
            id,
            Term::Iterate {
                kind: IterationKind::Each,
                domain,
                binders,
                body,
                collect,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// The names a loop, comprehension or quantifier binds: those between
    /// its `for`, `each` or `any` and its `in`. The separator is told by
    /// where it stands, not by its spelling: `in` is a name with a meaning
    /// only there (LEX-10), so it can be a bound name too.
    pub(super) fn iteration_binders(
        &mut self,
        node: &SyntaxNode,
    ) -> Vec<super::super::terms::Binder> {
        let site = self.origin(node);
        // A comprehension's bracket or brace stands before its `for`.
        let mut written = tokens(node)
            .skip_while(|token| matches!(token.kind(), SyntaxKind::LBracket | SyntaxKind::LBrace));
        let introducer = written.next();
        // `each` is an identifier; `for` and `any` are keywords already.
        if node.kind() == SyntaxKind::ConstraintEach
            && let Some(word) = introducer
        {
            self.retag(site, word.span(), TokenRole::Keyword);
        }
        // `iteration_pattern = IDENTIFIER, [ ",", IDENTIFIER ]`, then `in`.
        let mut names = Vec::new();
        let mut next = written.next();
        while let Some(name) = next.take_if(|token| token.kind() == SyntaxKind::Ident) {
            names.push(name);
            next = written.next();
            if next
                .take_if(|token| token.kind() == SyntaxKind::Comma)
                .is_none()
            {
                break;
            }
            next = written.next();
        }
        if let Some(separator) =
            next.filter(|token| token.kind() == SyntaxKind::Ident && token.text() == "in")
        {
            self.retag(site, separator.span(), TokenRole::Keyword);
        }
        names
            .iter()
            .map(|token| super::super::terms::Binder {
                name: Some(TokenSite::of(token)),
                at: site,
                policy: Policy::Iteration,
                passing: Default::default(),
                modifiers: Vec::new(),
                annotation: None,
                default: None,
                assign: None,
                cardinality: None,
            })
            .collect()
    }

    /// `key in arg_keys(Ps)`: a membership predicate (GEN-17).
    fn pack_key_membership(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        for token in tokens(node) {
            if token.kind() == SyntaxKind::Ident && token.text() == "in" {
                self.retag(site, token.span(), TokenRole::Keyword);
            }
        }
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let element = match kids.take(|_| true) {
            Some(element) => self.lower(&element),
            None => self.missing(node, node.span().start),
        };
        // The domain is the written `arg_keys(Ps)`: a call with no node
        // of its own, made at the membership.
        let callee = tokens(node)
            .filter(|token| token.kind() == SyntaxKind::Ident && token.text() != "in")
            .last();
        let domain = self.reserve(site);
        let head = match callee {
            Some(callee) => {
                let reference = self.leaf(
                    Term::Ref(NameKey::Lexical(vec![TokenSite::of(&callee)])),
                    site,
                );
                Head::Callable(reference)
            }
            None => Head::Callable(self.missing(node, node.span().end)),
        };
        let argument = match kids.take(|_| true) {
            Some(argument) => self.lower(&argument),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::LParen])),
        };
        self.set(
            domain,
            Term::Apply {
                head,
                inputs: vec![positional(argument)],
            },
        );
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(Predicate::Membership)),
                inputs: vec![
                    operand(Operand::Element, ReadMode::Value, element),
                    operand(
                        Operand::Domain,
                        ReadMode::Value,
                        Use {
                            term: domain,
                            at: site,
                        },
                    ),
                ],
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `lower..<upper` (EXPR-16).
    fn range(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let operator = self.insertion(node, &[SyntaxKind::RangeUntil]);
        let lower = match kids.take(|kid| kid.span().end <= operator) {
            Some(lower) => self.lower(&lower),
            None => self.missing(node, node.span().start),
        };
        let upper = match kids.take(|_| true) {
            Some(upper) => self.lower(&upper),
            None => self.missing(node, operator),
        };
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Range),
                inputs: vec![
                    operand(Operand::Lower, ReadMode::Value, lower),
                    operand(Operand::Upper, ReadMode::Value, upper),
                ],
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// The callee of a construction written as a name token or a
    /// qualified name, with no expression node of its own: a reference
    /// made at the construction. A type keyword (`delta`, `error`) is a
    /// builtin reference (LEX-10).
    fn written_callee(&mut self, node: &SyntaxNode, kids: &mut Kids) -> Use {
        let site = self.origin(node);
        if let Some(qualified) = kids.kind(SyntaxKind::QualifiedName) {
            let path = tokens(&qualified)
                .map(|token| TokenSite::of(&token))
                .collect();
            let at = self.origin(&qualified);
            let callee = self.leaf(Term::Ref(NameKey::Lexical(path)), at);
            self.record(&qualified, callee);
            return callee;
        }
        match tokens(node).next() {
            Some(token) if token.kind() == SyntaxKind::Ident => self.leaf(
                Term::Ref(NameKey::Lexical(vec![TokenSite::of(&token)])),
                site,
            ),
            Some(token) => self.leaf(Term::Ref(NameKey::Builtin(token.text().into())), site),
            None => self.missing(node, node.span().start),
        }
    }

    /// `Box<i64>(value: 7)`, `delta<T>(added: x)`, `error(message: m)`:
    /// a callable application with generic and argument inputs (GEN-8,
    /// TYPE-16, ERR-4).
    fn construction(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let callee = self.written_callee(node, &mut kids);
        if self.angles.guards_call(node) {
            self.angles.guards.insert(node.span(), callee);
        }
        let mut inputs = Vec::new();
        if let Some(generics) = kids.kind(SyntaxKind::GenericArgs) {
            inputs.extend(self.generic_arguments(&generics));
        }
        if let Some(config) = kids.kind(SyntaxKind::OperatorConfig) {
            inputs.extend(self.configuration(&config));
        }
        match kids.kind(SyntaxKind::ArgList) {
            Some(arguments) => inputs.extend(self.arguments(id, &arguments)),
            None => inputs.push(positional(self.missing(node, node.span().end))),
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Callable(callee),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `bind{max_pending: 1} fix{host: "h"} at "p"` (SVC-11): `bind`'s
    /// own options, the adaptor applied to its own, and the path.
    pub(super) fn bind(&mut self, node: &SyntaxNode, kids: &mut Kids) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut inputs = Vec::new();
        if let Some(config) = kids.kind(SyntaxKind::OperatorConfig) {
            self.body.origins[site.index()].has_configuration = true;
            inputs.extend(self.configuration(&config));
        }
        let target = match kids.kind(SyntaxKind::BindTarget) {
            Some(target) => self.lower(&target),
            None => self.missing(node, node.span().end),
        };
        inputs.push(operand(Operand::Target, ReadMode::Value, target));
        if let Some(path) = kids.take(|_| true) {
            let path = self.lower(&path);
            inputs.push(operand(Operand::Value, ReadMode::Value, path));
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Bind),
                inputs,
            },
        );
        Use { term: id, at: site }
    }

    /// The adaptor a `bind` names, applied to the generic arguments and
    /// the options written after it, as a call with no argument list is.
    fn bind_target(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let callee = self.written_callee(node, &mut kids);
        let mut inputs = Vec::new();
        if let Some(generics) = kids.kind(SyntaxKind::GenericArgs) {
            inputs.extend(self.generic_arguments(&generics));
        }
        if let Some(config) = kids.kind(SyntaxKind::OperatorConfig) {
            self.body.origins[site.index()].has_configuration = true;
            inputs.extend(self.configuration(&config));
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Callable(callee),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `f<i64>` given to a parameter: specialization without invocation
    /// (FN-17).
    fn function_reference(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let callee = self.written_callee(node, &mut kids);
        let mut inputs = vec![operand(Operand::Callee, ReadMode::Value, callee)];
        if let Some(generics) = kids.kind(SyntaxKind::GenericArgs) {
            inputs.extend(self.generic_arguments(&generics));
        }
        // SVC-3a item 3: the options a service is given with, `path` in
        // `quotes{path: "b"}`.
        if let Some(config) = kids.kind(SyntaxKind::OperatorConfig) {
            self.body.origins[site.index()].has_configuration = true;
            inputs.extend(self.configuration(&config));
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Specialize),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `type(e)`: the static type query of a cold operand (TYPE-18).
    fn type_query(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        if let Some(word) = tokens(node).next() {
            self.retag(site, word.span(), TokenRole::Keyword);
        }
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let value = match kids.take(|_| true) {
            Some(value) => self.lower(&value),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::LParen])),
        };
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::TypeQuery),
                inputs: vec![operand(Operand::Sole, ReadMode::Cold, value)],
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `fn(x) => x + 1`: a lambda over binders and a region (FN-17).
    fn lambda(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let params = match kids.kind(SyntaxKind::ParamList) {
            Some(list) => self.lambda_params(&list),
            None => Vec::new(),
        };
        let result = kids
            .kind(SyntaxKind::ReturnType)
            .map(|result| self.lower(&result));
        self.lambdas.push(id);
        let body = match kids
            .take(|kid| matches!(kid.kind(), SyntaxKind::ArrowBody | SyntaxKind::Block))
        {
            Some(body) => self.lower(&body),
            None => self.missing(node, node.span().end),
        };
        self.lambdas.pop();
        self.set(
            id,
            Term::Lambda {
                params,
                result,
                body,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `if c { a } else { b }`: a selection over guarded regions, its
    /// `else if` a nested selection (CTRL-1).
    fn conditional(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        // CTRL-1: `else` bounds the arms. The condition and the true block
        // end before it, so a node that only follows `else` is the default
        // arm's: a block, or the nested selection of `else if` (#1489).
        let else_word = tokens(node).find(|token| token.kind() == SyntaxKind::KwElse);
        let then_limit = else_word.as_ref().map(|word| word.span().start);
        let before_else = |kid: &SyntaxNode| then_limit.is_none_or(|limit| kid.span().end <= limit);
        let condition = match kids.take(|kid| kid.kind() != SyntaxKind::Block && before_else(kid)) {
            Some(condition) => self.lower(&condition),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::KwIf])),
        };
        let then = match kids.take(|kid| kid.kind() == SyntaxKind::Block && before_else(kid)) {
            Some(then) => self.lower(&then),
            None => self.missing(node, then_limit.unwrap_or(node.span().end)),
        };
        let mut arms = vec![Arm {
            test: Match::Boolean(condition),
            body: then,
            at: then.at,
        }];
        if let Some(word) = else_word {
            let otherwise = match kids.after(word.span().end, |_| true) {
                Some(otherwise) => self.lower(&otherwise),
                None => self.missing(node, word.span().end),
            };
            arms.push(Arm {
                test: Match::Default,
                body: otherwise,
                at: otherwise.at,
            });
        }
        self.set(
            id,
            Term::Select {
                subject: None,
                arms,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `eval{cfg} call` or `run call`: configuration entries, then the
    /// target call (RUN-6, TST-5, TST-17).
    fn run_form(&mut self, node: &SyntaxNode, primitive: Primitive) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let mut inputs = Vec::new();
        if let Some(config) = kids.kind(SyntaxKind::OperatorConfig) {
            let braces = self.origin(&config);
            self.body.run_configurations.insert(id, braces);
            inputs.extend(self.configuration(&config));
        }
        let target = match kids.take(|_| true) {
            Some(target) => self.lower(&target),
            None => self.missing(node, node.span().end),
        };
        inputs.push(operand(Operand::Target, ReadMode::Value, target));
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(primitive),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `f(a, b: c)` or `f{cfg}(a)`: a callable application, its inputs
    /// in written order (EXPR-2, EXPR-10).
    fn call(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let callee = match kids
            .take(|kid| !matches!(kid.kind(), SyntaxKind::ArgList | SyntaxKind::OperatorConfig))
        {
            Some(callee) => self.lower(&callee),
            None => self.missing(node, node.span().start),
        };
        let mut inputs = Vec::new();
        if let Some(config) = kids.kind(SyntaxKind::OperatorConfig) {
            self.body.origins[site.index()].has_configuration = true;
            inputs.extend(self.configuration(&config));
        }
        if let Some(arguments) = kids.kind(SyntaxKind::ArgList) {
            inputs.extend(self.arguments(id, &arguments));
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Callable(callee),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// The inputs of an argument list, in written order: positional,
    /// labelled and spread. An omitted argument has no edge.
    fn arguments(&mut self, call: crate::body::terms::TermId, list: &SyntaxNode) -> Vec<Input> {
        let entries: Vec<SyntaxNode> = list.children().collect();
        self.entries(call, &entries, Self::argument)
    }

    /// One argument: `a`, `label: a` or `...pack` (EXPR-2, FN-19).
    fn argument(&mut self, entry: &SyntaxNode) -> Input {
        let at = self.origin(entry);
        let value = self.lower(entry);
        let role = match entry.kind() {
            SyntaxKind::PackSpreadArg => Role::Spread,
            SyntaxKind::Arg | SyntaxKind::ConfigArg => match label(entry) {
                Some(label) => {
                    self.retag(at, label.span, TokenRole::Label);
                    if entry.kind() == SyntaxKind::ConfigArg {
                        Role::Configuration(label)
                    } else {
                        Role::Labelled(label)
                    }
                }
                None => Role::Positional,
            },
            _ => Role::Positional,
        };
        let mode = entry
            .children()
            .next()
            .map_or(ReadMode::Value, |value| mode_of(&value));
        Input {
            role,
            mode,
            value,
            at,
        }
    }

    /// The value an argument node gives. Tokens a list could not place
    /// stand as an `Error` entry: a gap.
    fn argument_value(&mut self, entry: &SyntaxNode) -> Use {
        if !matches!(
            entry.kind(),
            SyntaxKind::Arg | SyntaxKind::ConfigArg | SyntaxKind::PackSpreadArg
        ) {
            return self.lower(entry);
        }
        let at = self.origin(entry);
        let mut kids = Kids::of(entry);
        let value = match kids.take(|_| true) {
            Some(value) => self.lower(&value),
            None => self.missing(entry, entry.span().end),
        };
        self.note_wrapped(at, value);
        self.finish(entry, value, kids)
    }

    /// The entries of `{label: value}` after an operator, a call's
    /// callee, `eval` or `run`, or `inject run_config` (EXPR-10, RUN-6).
    pub(super) fn configuration(&mut self, config: &SyntaxNode) -> Vec<Input> {
        let entries: Vec<SyntaxNode> = config.children().collect();
        entries
            .iter()
            .map(|entry| {
                let mut input = self.argument(entry);
                if let Role::Labelled(label) = input.role {
                    input.role = Role::Configuration(label);
                }
                input
            })
            .collect()
    }

    /// The generic arguments `<i64, 3>`, each a generic input: a type is
    /// read as a type operand, anything else as a value (GEN-8, GEN-13).
    /// GEN-10: keep the expansion on the input and the type it wraps on
    /// the value, so `...Ts` and `Ts` share the same pack reference.
    pub(super) fn generic_arguments(&mut self, list: &SyntaxNode) -> Vec<Input> {
        let entries: Vec<SyntaxNode> = list.children().collect();
        entries
            .iter()
            .map(|entry| {
                let value = self.lower(entry);
                Input {
                    role: Role::Generic,
                    mode: mode_of(entry),
                    value,
                    at: if entry.kind() == SyntaxKind::TypeExpansion {
                        self.origin(entry)
                    } else {
                        value.at
                    },
                }
            })
            .collect()
    }

    /// `items[0]`: `getitem_` of a base and a key (EXPR-7).
    fn index(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let open = tokens(node)
            .find(|token| token.kind() == SyntaxKind::LBracket)
            .map_or(node.span().end, |token| token.span().start);
        let base = match kids.take(|kid| kid.span().end <= open) {
            Some(base) => self.lower(&base),
            None => self.missing(node, node.span().start),
        };
        let key = match kids.take(|_| true) {
            Some(key) => self.lower(&key),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::LBracket])),
        };
        self.set(
            id,
            Term::Apply {
                head: Head::Identity(CoreName::GetItem),
                inputs: vec![
                    operand(Operand::Base, ReadMode::Value, base),
                    operand(Operand::Key, ReadMode::Value, key),
                ],
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `xs[a:b:c]`: `slice` of a base and of each end and step that is
    /// written, in that order (EXPR-35, GEN-19f). What is left out has no
    /// input. The `[` and each colon end a part, and a `::` ends two.
    fn slice(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let mut ends = Vec::new();
        for token in tokens(node) {
            let start = token.span().start;
            match token.kind() {
                SyntaxKind::LBracket | SyntaxKind::Colon => ends.push(start),
                SyntaxKind::ColonColon => ends.extend([start, start]),
                _ => {}
            }
        }
        let first = ends.first().copied().unwrap_or(node.span().end);
        let base = match kids.take(|kid| kid.span().end <= first) {
            Some(base) => self.lower(&base),
            None => self.missing(node, node.span().start),
        };
        let mut inputs = vec![operand(Operand::Base, ReadMode::Value, base)];
        for (place, slot) in [Operand::Begin, Operand::End, Operand::Step]
            .into_iter()
            .enumerate()
        {
            let stop = ends.get(place + 1).copied().unwrap_or(node.span().end);
            if let Some(part) = kids.take(|kid| kid.span().end <= stop) {
                let part = self.lower(&part);
                inputs.push(operand(slot, ReadMode::Value, part));
            }
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Identity(CoreName::Slice),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `quote.bid`: `getattr_` of a base and a member-name atom (EXPR-7,
    /// LEX-9).
    fn projection_member(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let base = match kids.take(|_| true) {
            Some(base) => self.lower(&base),
            None => self.missing(node, node.span().start),
        };
        // LEX-9: a reserved word can name a member.
        let dot = self.insertion(node, &[SyntaxKind::Dot]);
        let name =
            tokens(node).find(|token| token.span().start >= dot && token.kind() != SyntaxKind::Dot);
        let key = match name {
            Some(name) => {
                self.retag(site, name.span(), TokenRole::Name);
                self.atom(Literal::Member(name.text().into()), site)
            }
            None => self.missing(node, dot),
        };
        self.set(
            id,
            Term::Apply {
                head: Head::Identity(CoreName::GetAttr),
                inputs: vec![
                    operand(Operand::Base, ReadMode::Value, base),
                    operand(Operand::Key, ReadMode::Value, key),
                ],
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `-a` or `!a`: configuration, then the operand (EXPR-10).
    fn unary(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let identity = match tokens(node).next().map(|token| token.kind()) {
            Some(SyntaxKind::Bang) => CoreName::Unary(UnaryOperator::Not),
            _ => CoreName::Unary(UnaryOperator::Negate),
        };
        let mut kids = Kids::of(node);
        let mut inputs = Vec::new();
        if let Some(config) = kids.kind(SyntaxKind::OperatorConfig) {
            self.body.origins[site.index()].has_configuration = true;
            inputs.extend(self.configuration(&config));
        }
        let value = match kids.take(|_| true) {
            Some(value) => self.lower(&value),
            None => self.missing(node, node.span().end),
        };
        inputs.push(operand(Operand::Sole, ReadMode::Value, value));
        self.set(
            id,
            Term::Apply {
                head: Head::Identity(identity),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `a + b` or `a +{cfg} b`: left, configuration, right (EXPR-10). The
    /// right operand of `&&` and `||` is conditional (EXPR-6).
    fn binary(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let Some((operator, identity)) = tokens(node).find_map(|token| {
            // EXPR-21: the parser leaves the contextual word as an identifier.
            let identity = if token.kind() == SyntaxKind::Ident && token.text() == "in" {
                CoreName::Binary(BinaryOperator::Membership)
            } else {
                binary_identity(token.kind())?
            };
            Some((token, identity))
        }) else {
            return self.gap(node);
        };
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let left = match kids.take(|kid| kid.span().end <= operator.span().start) {
            Some(left) => self.lower(&left),
            None => self.missing(node, node.span().start),
        };
        let mut inputs = vec![operand(Operand::Left, ReadMode::Value, left)];
        if let Some(config) = kids.kind(SyntaxKind::OperatorConfig) {
            self.body.origins[site.index()].has_configuration = true;
            inputs.extend(self.configuration(&config));
        }
        let right = match kids.after(operator.span().end, |_| true) {
            Some(right) => self.lower(&right),
            None => self.missing(node, operator.span().end),
        };
        let mode = if matches!(
            identity,
            CoreName::Binary(BinaryOperator::And | BinaryOperator::Or)
        ) {
            ReadMode::Conditional
        } else {
            ReadMode::Value
        };
        inputs.push(operand(Operand::Right, mode, right));
        self.set(
            id,
            Term::Apply {
                head: Head::Identity(identity),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }
}

/// An input in a named operand slot, at its value's own origin.
pub(super) fn operand(slot: Operand, mode: ReadMode, value: Use) -> Input {
    Input {
        role: Role::Operand(slot),
        mode,
        value,
        at: value.at,
    }
}

/// A positional input at its value's own origin.
pub(super) fn positional(value: Use) -> Input {
    Input {
        role: Role::Positional,
        mode: ReadMode::Value,
        value,
        at: value.at,
    }
}

/// The read mode of a written operand: a type node is a type operand.
pub(super) fn mode_of(node: &SyntaxNode) -> ReadMode {
    if is_type(node.kind()) || node.kind() == SyntaxKind::TypeExpansion {
        ReadMode::Type
    } else {
        ReadMode::Value
    }
}

/// The label of `label: value`: the name before the first colon.
fn label(entry: &SyntaxNode) -> Option<TokenSite> {
    let mut seen = tokens(entry);
    let first = seen.next()?;
    let second = seen.next()?;
    (second.kind() == SyntaxKind::Colon && first.kind() != SyntaxKind::Colon)
        .then(|| TokenSite::of(&first))
}
