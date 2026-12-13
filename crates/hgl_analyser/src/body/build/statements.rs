//! Lowering of blocks and statements: the body-tree design's "Control,
//! declarations and written types" for bodies.
//!
//! A block is a region; an expression statement is a step edge; `return`
//! is a [`Term::Leave`] to the enclosing lambda or owner. A write applies
//! `store` to a place; a compound update takes the place and the
//! right-hand side once and pairs `store` with the binary identity the
//! analyser dispatches (pinned Core declares no `setattr_`, `setitem_` or
//! `iadd_`).

use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode, SyntaxToken};

use super::super::origin::{TokenRole, TokenSite};
use super::super::terms::{
    Arm, Binder, CollectionMode, Head, Hook, Input, IterationKind, Literal, Match, Operand, Policy,
    Primitive, ReadMode, Role, Term, Use,
};
use super::expressions::{binary_identity, operand};
use super::{Kids, Lower, tokens};

impl Lower<'_> {
    /// Every statement kind's lowering, and a block's.
    pub(super) fn statement(&mut self, node: &SyntaxNode) -> Use {
        use SyntaxKind as K;
        match node.kind() {
            K::Block | K::NativeContractBody => self.block(node),
            K::ArrowBody => self.arrow_body(node),
            K::LocalDecl => {
                let policy = if tokens(node).any(|token| token.kind() == K::KwVar) {
                    Policy::Var
                } else {
                    Policy::Let
                };
                self.binding(node, policy)
            }
            K::StateDecl => self.binding(node, Policy::State),
            K::CacheDecl => self.binding(node, Policy::Cache),
            K::AssignStmt => self.assignment(node),
            K::ReturnStmt => self.leave(node),
            K::ExprStmt => self.expression_statement(node),
            K::InjectDecl => self.inject(node),
            K::LifecycleBlock | K::WhenStmt | K::NativeHook => self.hook(node),
            K::ForStmt => self.for_loop(node),
            K::WhileStmt => self.while_loop(node),
            K::YieldStmt => self.yield_statement(node),
            K::SwitchStmt => self.switch(node),
            K::AssertStmt => self.assert(node),
            K::RaisesAssertion => self.raises(node),
            _ => self.gap(node),
        }
    }

    /// `{ statements }`: a region of the statements, the last a tail when
    /// it is an expression statement (CTRL-10). Declarations in a test's
    /// block are owners of their own and are no steps.
    fn block(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let statements: Vec<SyntaxNode> =
            node.children().filter(|kid| !self.is_owner(kid)).collect();
        let mut steps: Vec<Use> = statements
            .iter()
            .map(|statement| self.lower(statement))
            .collect();
        let tail = match statements.last() {
            Some(last) if last.kind() == SyntaxKind::ExprStmt => steps.pop(),
            _ => None,
        };
        self.set(id, Term::Region { steps, tail });
        Use { term: id, at: site }
    }

    /// `=> value`: a region with no steps and the value as its tail.
    fn arrow_body(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let tail = match kids.take(|_| true) {
            Some(value) => self.lower(&value),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::FatArrow])),
        };
        self.set(
            id,
            Term::Region {
                steps: Vec::new(),
                tail: Some(tail),
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `let`, `var`, `state` or `cache`: a binding with its optional type
    /// and initializer (EXPR-3, EXPR-4, TIME-3, TIME-4).
    ///
    /// Under LEX-17 recovery the parser may consume a glued `>=` as the
    /// type's closing `>` and leave no direct `=` in the declaration
    /// (`let xs: list<i64>=xs`). Recovering the boundary from that
    /// consumed token keeps the initializer on the binder, so it resolves
    /// before the local is bound (UNIT-6).
    fn binding(&mut self, node: &SyntaxNode, policy: Policy) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let name = tokens(node).find(|token| token.kind() == SyntaxKind::Ident);
        let equals = tokens(node).find(|token| token.kind() == SyntaxKind::Eq);
        let split = equals.as_ref().map_or(u32::MAX, |token| token.span().start);
        let mut kids = Kids::of(node);
        let annotation_node = kids.take(|kid| kid.span().end <= split);
        let glued = if equals.is_none() {
            annotation_node.as_ref().and_then(glued_assign)
        } else {
            None
        };
        let annotation = annotation_node
            .as_ref()
            .map(|annotation| self.lower(annotation));
        let assign_end = equals
            .as_ref()
            .or(glued.as_ref())
            .map(|token| token.span().end);
        let init = assign_end.map(|end| match kids.after(end, |_| true) {
            Some(init) => self.lower(&init),
            None => self.missing(node, end),
        });
        let binder = Binder {
            name: name.as_ref().map(TokenSite::of),
            at: site,
            policy,
            passing: Default::default(),
            modifiers: Vec::new(),
            annotation,
            default: init,
            cardinality: None,
        };
        self.set(
            id,
            Term::Bind {
                binder: Box::new(binder),
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `place = value` or `place op= value`: `store`, paired for a
    /// compound update with the binary identity (EXPR-3, EXPR-15,
    /// EXPR-18).
    fn assignment(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let operator = tokens(node).find(|token| {
            token.kind() == SyntaxKind::Eq || binary_identity(token.kind()).is_some()
        });
        let id = self.reserve(site);
        let split = operator
            .as_ref()
            .map_or(u32::MAX, |token| token.span().start);
        let mut kids = Kids::of(node);
        let place = match kids.take(|kid| kid.span().end <= split) {
            Some(place) => self.lower(&place),
            None => self.missing(node, node.span().start),
        };
        let mut configuration = Vec::new();
        if let Some(config) = kids.kind(SyntaxKind::OperatorConfig) {
            configuration = self.configuration(&config);
        }
        let after = operator
            .as_ref()
            .map_or(node.span().end, |token| token.span().end);
        let right = match kids.after(after, |_| true) {
            Some(right) => self.lower(&right),
            None => self.missing(node, after),
        };
        let value = match operator
            .as_ref()
            .and_then(|token| binary_identity(token.kind()))
        {
            // The compound update reads the place it writes: one term,
            // two uses, evaluated once (EXPR-15).
            Some(identity) => {
                let update = self.reserve(site);
                let mut inputs = vec![operand(Operand::Left, ReadMode::Value, place)];
                inputs.extend(configuration);
                inputs.push(operand(Operand::Right, ReadMode::Value, right));
                self.set(
                    update,
                    Term::Apply {
                        head: Head::Identity(identity),
                        inputs,
                    },
                );
                Use {
                    term: update,
                    at: site,
                }
            }
            None => right,
        };
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Store),
                inputs: vec![
                    operand(Operand::Place, ReadMode::Place, place),
                    operand(Operand::Value, ReadMode::Value, value),
                ],
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `return` or `return value` (FN-7, CTRL-5).
    fn leave(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let value = kids.take(|_| true).map(|value| self.lower(&value));
        let target = self.return_scope();
        self.set(id, Term::Leave { target, value });
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// An expression used as a statement: the expression's term, used at
    /// the statement, which is an erased wrapper (CTRL-10).
    fn expression_statement(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let mut kids = Kids::of(node);
        let inner = match kids.take(|_| true) {
            Some(inner) => self.lower(&inner),
            None => self.missing(node, node.span().start),
        };
        let main = self.wrap(site, inner);
        self.finish(node, main, kids)
    }

    /// `inject out, clock` or `inject run_config{length: 3s}`: capability
    /// lookup binding each name (TIME-8). The configuration written after
    /// a name follows that name's binder in the inputs, which is how a
    /// reader tells whose it is (RUN-6).
    fn inject(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut inputs = Vec::new();
        let names: Vec<_> = tokens(node)
            .filter(|token| token.kind() == SyntaxKind::Ident)
            .collect();
        let mut kids = Kids::of(node);
        let configurations = kids.all(|kid| kid.kind() == SyntaxKind::OperatorConfig);
        let mut configurations = configurations.iter().peekable();
        let mut names = names.iter().peekable();
        while let Some(name) = names.next() {
            let binder = Binder {
                name: Some(TokenSite::of(name)),
                at: site,
                policy: Policy::Inject,
                passing: Default::default(),
                modifiers: Vec::new(),
                annotation: None,
                default: None,
                cardinality: None,
            };
            let value = self.leaf(
                Term::Bind {
                    binder: Box::new(binder),
                },
                site,
            );
            inputs.push(Input {
                role: Role::Binder,
                mode: ReadMode::Value,
                value,
                at: site,
            });
            // The braces that stand before the next name are this one's.
            let next = names
                .peek()
                .map_or(node.span().end, |next| next.span().start);
            while let Some(config) = configurations.next_if(|config| config.span().start < next) {
                let braces = self.origin(config);
                self.body.run_configurations.insert(value.term, braces);
                inputs.extend(self.configuration(config));
            }
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Capability),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `start { … }`, `stop { … }`, `when guard { … }`, or a native
    /// contract's `when;`: hook registration with its optional guard and
    /// conditional body (TIME-5 to TIME-7, NATIVE-3).
    fn hook(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let hook = match tokens(node).next().map(|token| token.kind()) {
            Some(SyntaxKind::KwStart) => Hook::Start,
            Some(SyntaxKind::KwStop) => Hook::Stop,
            _ => Hook::When,
        };
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let mut inputs = Vec::new();
        let body = last_block(node).and_then(|last| kids.take(|kid| *kid == last));
        if let Some(guard) = kids.take(|kid| kid.kind() != SyntaxKind::Block) {
            let guard = self.lower(&guard);
            inputs.push(operand(Operand::Guard, ReadMode::Value, guard));
        }
        match body {
            Some(body) => {
                let body = self.lower(&body);
                inputs.push(operand(Operand::Body, ReadMode::Conditional, body));
            }
            None if node.kind() != SyntaxKind::NativeHook => {
                let body = self.missing(node, node.span().end);
                inputs.push(operand(Operand::Body, ReadMode::Conditional, body));
            }
            None => {}
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Hook(hook)),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `for value in values { … }` (CTRL-7, CTRL-8).
    fn for_loop(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let binders = self.iteration_binders(node);
        let mut kids = Kids::of(node);
        let body = last_block(node).and_then(|last| kids.take(|kid| *kid == last));
        let domain = match kids.take(|kid| Some(kid) != body.as_ref()) {
            Some(domain) => self.lower(&domain),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::Ident])),
        };
        let body = match body {
            Some(body) => self.lower(&body),
            None => self.missing(node, node.span().end),
        };
        self.set(
            id,
            Term::Iterate {
                kind: IterationKind::Each,
                domain,
                binders,
                body,
                collect: CollectionMode::Nothing,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `while { … }` or `while guard { … }`: a guard reread before each
    /// iteration; a missing guard gives an always-open domain (CTRL-12).
    fn while_loop(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let body = last_block(node).and_then(|last| kids.take(|kid| *kid == last));
        let domain = match kids.take(|kid| Some(kid) != body.as_ref()) {
            Some(guard) => self.lower(&guard),
            None => self.atom(Literal::Bool(true), site),
        };
        let body = match body {
            Some(body) => self.lower(&body),
            None => self.missing(node, node.span().end),
        };
        self.set(
            id,
            Term::Iterate {
                kind: IterationKind::While,
                domain,
                binders: Vec::new(),
                body,
                collect: CollectionMode::Nothing,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `yield time: value`: a resumable effect (SOURCE-1 to SOURCE-4).
    fn yield_statement(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let colon = self.insertion(node, &[SyntaxKind::Colon]);
        let mut kids = Kids::of(node);
        let time = match kids.take(|kid| kid.span().end <= colon) {
            Some(time) => self.lower(&time),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::KwYield])),
        };
        let value = match kids.take(|_| true) {
            Some(value) => self.lower(&value),
            None => self.missing(node, colon),
        };
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Yield),
                inputs: vec![
                    operand(Operand::Time, ReadMode::Value, time),
                    operand(Operand::Value, ReadMode::Value, value),
                ],
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `switch subject { case a: … default: … }`: a selection over the
    /// subject; each case a region in the switch's scope (CTRL-6,
    /// UNIT-12).
    fn switch(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let subject = match kids.take(|kid| {
            !matches!(
                kid.kind(),
                SyntaxKind::SwitchCase | SyntaxKind::SwitchDefault
            )
        }) {
            Some(subject) => self.lower(&subject),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::KwSwitch])),
        };
        let cases = kids.all(|kid| {
            matches!(
                kid.kind(),
                SyntaxKind::SwitchCase | SyntaxKind::SwitchDefault
            )
        });
        let arms = cases.iter().map(|case| self.switch_arm(case)).collect();
        self.set(
            id,
            Term::Select {
                subject: Some(subject),
                arms,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// Lower a `case` or `default` as a label test and a region (CTRL-6,
    /// UNIT-12). The parser leaves any recovered statements as children.
    fn switch_arm(&mut self, case: &SyntaxNode) -> Arm {
        use SyntaxKind as K;
        let at = self.origin(case);
        let mut words = tokens(case);
        if let Some(word) = words.next() {
            self.retag(at, word.span(), TokenRole::Keyword);
        }
        let mut children = case.children().peekable();
        let test = if case.kind() == K::SwitchCase {
            let colon = words.find(|token| token.kind() == K::Colon);
            let label = children.next_if(|child| {
                if let Some(colon) = &colon {
                    return child.span().end <= colon.span().start;
                }
                // A recovered case without a colon can also lack its label.
                // The parser wraps each statement, including expression statements.
                !matches!(
                    child.kind(),
                    K::LocalDecl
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
                )
            });
            Match::Label(match label {
                Some(label) => self.lower(&label),
                None => self.missing(case, self.insertion(case, &[K::Colon])),
            })
        } else {
            Match::Default
        };
        let id = self.reserve(at);
        let steps = children.map(|statement| self.lower(&statement)).collect();
        self.set(id, Term::Region { steps, tail: None });
        let body = Use { term: id, at };
        self.record(case, body);
        Arm { test, body, at }
    }

    /// `assert e` or `assert raises("code") { … }` (TST-4, TST-10).
    fn assert(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let value = match kids.take(|_| true) {
            Some(value) => self.lower(&value),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::KwAssert])),
        };
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Assert),
                inputs: vec![operand(Operand::Sole, ReadMode::Value, value)],
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `raises("code") { … }`: a protected assertion over its body
    /// (TST-10).
    fn raises(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let close = self.insertion(node, &[SyntaxKind::RParen]);
        let mut kids = Kids::of(node);
        let code = match kids.take(|kid| kid.span().end <= close) {
            Some(code) => self.lower(&code),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::LParen])),
        };
        let body = match kids.take(|_| true) {
            Some(body) => self.lower(&body),
            None => self.missing(node, node.span().end),
        };
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Raises),
                inputs: vec![
                    operand(Operand::Code, ReadMode::Value, code),
                    operand(Operand::Body, ReadMode::Conditional, body),
                ],
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }
}

/// The last block directly inside `node`: a loop's or a hook's body.
fn last_block(node: &SyntaxNode) -> Option<SyntaxNode> {
    node.children()
        .filter(|kid| kid.kind() == SyntaxKind::Block)
        .last()
}

/// The `>=` token that closed an angle-bracketed type and stood in for
/// `> =` under LEX-17 recovery, when `annotation` ends with one.
fn glued_assign(annotation: &SyntaxNode) -> Option<SyntaxToken> {
    use SyntaxKind as K;
    let first = annotation.first_token()?;
    let mut token = annotation.last_token()?;
    let last = loop {
        if !token.kind().is_trivia() {
            break token;
        }
        if token == first {
            return None;
        }
        token = token.prev_token()?;
    };
    if last.kind() != K::GtEq {
        return None;
    }
    let owner = last.parent()?;
    matches!(
        owner.kind(),
        K::GenericArgs
            | K::TupleType
            | K::ListType
            | K::SetType
            | K::DictType
            | K::RollingWindowType
            | K::EndpointType
            | K::AtomicType
            | K::ResultType
            | K::DeltaType
    )
    .then_some(last)
}
