//! Blocks and statements: the expressions-and-bindings,
//! control-flow-and-sources, temporal-model and tests-and-eval chapters.

use crate::grammar::can_start_expression;
use crate::kind::SyntaxKind::{self, *};
use crate::parser::{Bracket, Choice, Context, Parser, Verdict};

/// True for `=` and the compound assignment operators.
fn is_assignment_operator(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        Eq | PlusEq | MinusEq | StarEq | SlashEq | SlashSlashEq | PercentEq
    )
}

/// What [`Parser::place`] read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// EXPR-3's `place`: a name, with any members and indexes.
    Local,
    /// The left side of an `output_assignment` or a `status_assignment`
    /// whose root is a qualified name (SVC-10 item 5, SVC-49 item 1).
    Qualified,
    /// A qualified name with more than those take: no place.
    Unassignable,
    /// A slice, or part of one, with the position of its first colon: no
    /// place (EXPR-35, condition 7).
    Slice(usize),
}

/// The note on an assignment to a slice (EXPR-35, condition 7).
const SLICE_IS_NO_PLACE: &str = "a slice is read, and never assigned";

impl Parser<'_> {
    // ---- Blocks ----

    /// `block = "{", [ NL ], [ statement, { NL, statement }, [ NL ] ], "}" ;`
    ///
    /// The cursor is on the `{`.
    pub(crate) fn block(&mut self) {
        self.block_with(|parser| parser.block_statements(Self::statement));
    }

    /// Reads a brace-delimited block with the given grammar for its contents.
    pub(super) fn block_with(&mut self, contents: impl FnOnce(&mut Self)) {
        if !self.enter() {
            return;
        }
        self.start(Block);
        self.bump();
        // LEX-4: braces delimit a block; indentation means nothing.
        self.nested(Context::BLOCK, |parser| {
            contents(parser);
            parser.close_brace();
        });
        self.finish();
        self.leave();
    }

    /// Reads the statements of a block one to a line (LEX-6).
    pub(super) fn block_statements(&mut self, mut statement: impl FnMut(&mut Self)) {
        // LEX-5: "`.member` (TYPE-7) begins no statement after
        // another. Where no statement precedes it in its block it is
        // an expression, and may be the block's value".
        let mut first = true;
        self.lines(
            "a statement",
            "LEX-6",
            |_| false,
            |parser| {
                if first && parser.at(Dot) {
                    parser.expr_stmt();
                } else {
                    statement(parser);
                }
                first = false;
            },
        );
    }

    /// A block that is the body of the declaration or statement before it.
    pub(crate) fn body_block(&mut self) {
        if self.at(LBrace) {
            self.check_body_brace();
            self.block();
        } else {
            self.expected("`{`");
        }
    }

    /// LEX-5: a body continues its incomplete header across one line
    /// break. Report two or more separating line breaks and read the body
    /// for recovery.
    pub(crate) fn check_body_brace(&mut self) {
        if self.cut() {
            self.error(
                "two or more line breaks separate a body's opening brace from its header",
                "LEX-5",
                None,
            );
        }
    }

    // ---- Statements ----

    /// ```text
    /// statement = local_decl | assignment | return_statement | expression
    ///           | state_decl | cache_decl | inject_decl | lifecycle_block
    ///           | when_statement | for_statement | while_statement
    ///           | yield_statement | switch_statement | assert_statement ;
    /// ```
    ///
    /// Parses nothing when no statement starts at the cursor.
    pub(crate) fn statement(&mut self) {
        self.statement_in(false);
    }

    /// Only a statement directly in a switch arm can end at the next label.
    fn statement_in(&mut self, switch_arm: bool) {
        match self.current() {
            KwLet | KwVar => self.local_decl(),
            KwReturn => {
                // `return_statement = "return", [ expression ] ;`
                self.start(ReturnStmt);
                self.bump();
                if !(self.nl()
                    || matches!(self.current(), RBrace | Eof | Semicolon | KwLet | KwVar)
                    || switch_arm && self.label_after_return())
                {
                    self.expression();
                }
                self.finish();
            }
            KwState => self.stored_decl(StateDecl),
            KwCache => self.stored_decl(CacheDecl),
            KwInject => self.inject_decl(),
            KwStart | KwStop => {
                // `lifecycle_block = ( "start" | "stop" ), block ;`
                self.start(LifecycleBlock);
                self.bump();
                self.body_block();
                self.finish();
            }
            KwWhen => self.conditional(WhenStmt),
            KwWhile => self.conditional(WhileStmt),
            KwFor => self.for_stmt(),
            KwYield => {
                // `yield_statement = "yield", expression, ":", expression ;`
                self.start(YieldStmt);
                self.bump();
                if self.goes_on("an expression") {
                    self.expression();
                }
                if self.eat(Colon) {
                    self.expression();
                } else {
                    self.expected("`:`");
                }
                self.finish();
            }
            KwSwitch => self.switch_stmt(),
            KwAssert => self.assert_stmt(),
            Ident => self.name_statement(),
            // `.member` begins an expression and no statement after
            // another: `block` reads one that is first in its block.
            kind if can_start_expression(kind) && kind != Dot => self.expr_stmt(),
            _ => {}
        }
    }

    /// ```text
    /// local_decl = ( "let" | "var" ), IDENTIFIER, [ ":", type ], "=", expression
    ///            | "var", IDENTIFIER, ":", type ;
    /// ```
    fn local_decl(&mut self) {
        let variable = self.at(KwVar);
        self.start(LocalDecl);
        self.bump();
        self.expect_name("a name");
        let typed = self.eat(Colon);
        if typed {
            self.type_();
        }
        if self.at_assign_on_line() {
            self.eat_assign();
            self.expression();
        } else if !(variable && typed) {
            self.expected("`=`");
        }
        self.finish();
    }

    /// ```text
    /// state_decl = "state", IDENTIFIER, [ ":", value_type ], "=", expression ;
    /// cache_decl = "cache", IDENTIFIER, [ ":", value_type ], "=", expression ;
    /// ```
    fn stored_decl(&mut self, kind: SyntaxKind) {
        self.start(kind);
        self.bump();
        self.expect_name("a name");
        if self.eat(Colon) {
            self.type_();
        }
        if self.at_assign_on_line() {
            self.eat_assign();
            self.expression();
        } else {
            self.expected("`=`");
        }
        self.finish();
    }

    /// ```text
    /// inject_decl = "inject", injected, { ",", injected }, [ "," ] ;
    /// injected = IDENTIFIER, [ operator_configuration ] ;
    /// ```
    ///
    /// Each name is a token of the `InjectDecl`, and the configuration
    /// written after one, an `OperatorConfig`, follows it there. RUN-6:
    /// "`run_config` takes one, and no other capability does": which
    /// name has one is the analyser's to judge (`inject.configuration`).
    /// The brace stands on the name's line; on the next it begins a
    /// statement of its own (LEX-5).
    pub(crate) fn inject_decl(&mut self) {
        self.start(InjectDecl);
        self.bump();
        // LEX-5: the required first name may cross only one line break.
        if !self.goes_on("a name") {
            self.finish();
            return;
        }
        if self.at(Ident) {
            self.injected();
        } else {
            self.expect_name("a name");
        }
        while self.eat(Comma) {
            // LEX-6: "An inject list may continue after a comma when the
            // next line begins with a name."
            if self.at(Ident) && !self.cut() {
                self.injected();
            } else {
                break;
            }
        }
        self.finish();
    }

    /// `injected = IDENTIFIER, [ operator_configuration ] ;`, the cursor
    /// on the name.
    fn injected(&mut self) {
        self.bump();
        if self.at(LBrace) && !self.nl() {
            self.configuration();
        }
    }

    /// ```text
    /// when_statement = "when", [ expression ], block ;
    /// while_statement = "while", [ expression ], block ;
    /// ```
    ///
    /// CTRL-9: after `when` or `while`, the first `{` outside parentheses,
    /// brackets and operator configuration opens the body, and what
    /// stands before it is the condition. So `when { ready } { step() }`
    /// has the body `{ ready }`, and a second statement on its line.
    fn conditional(&mut self, kind: SyntaxKind) {
        let mut start = self.header_start();
        self.start(kind);
        self.bump();
        if !self.at(LBrace) && self.goes_on("a condition or `{`") {
            self.subject();
        }
        self.header_read(&mut start);
        self.body_block();
        self.finish();
        self.block_read(&mut start);
        self.drop_misread_header(&start, true);
    }

    /// The expression between `if`, `for ... in`, `switch`, `when` or
    /// `while` and the `{` of its body.
    ///
    /// CTRL-9: "the first `{` outside parentheses, brackets, and operator
    /// configuration (EXPR-10) opens the body ... An expression there
    /// that contains any other brace is parenthesized." So a `{` that
    /// would begin a block is not read as one here: it is left for the
    /// body. `if ({ ready }) { step() }` has a block for its condition;
    /// `if { ready } { step() }` has no condition.
    pub(crate) fn subject(&mut self) {
        let context = Context {
            no_brace: true,
            comma_list: false,
            ..self.context.within_slice_part()
        };
        self.nested(context, |parser| parser.expression());
    }

    /// ```text
    /// for_statement = "for", iteration_pattern, "in", iterable, block ;
    /// iteration_pattern = IDENTIFIER, [ ",", IDENTIFIER ] ;
    /// ```
    fn for_stmt(&mut self) {
        let mut start = self.header_start();
        self.start(ForStmt);
        self.bump();
        self.expect_name("a name");
        if self.eat(Comma) {
            self.expect_name("a name");
        }
        // LEX-10: `in` is a name with a meaning only here.
        if self.expect_word("in") && self.goes_on("an expression") {
            // CTRL-9: the first `{` opens the body.
            let context = Context {
                no_brace: true,
                ..self.context
            };
            self.nested(context, Self::loop_iterable);
        }
        self.header_read(&mut start);
        self.body_block();
        self.finish();
        self.block_read(&mut start);
        self.drop_misread_header(&start, true);
    }

    /// ```text
    /// assert_statement = "assert", ( expression | raises_assertion ) ;
    /// raises_assertion = "raises", "(", expression, ")", block ;
    /// ```
    fn assert_stmt(&mut self) {
        self.start(AssertStmt);
        self.bump();
        if !self.goes_on("an expression") {
            self.finish();
            return;
        }
        // LEX-10 and TST-4: the reserved word selects the raises form.
        if self.at(KwRaises) {
            self.start(RaisesAssertion);
            self.bump();
            if self.at(LParen) && !self.cut() {
                // LEX-27: the opening parenthesis directly follows `raises`.
                self.attached(Bracket::Call);
                self.bump();
                self.nested(Context::PLAIN, |parser| {
                    parser.expression();
                    parser.close(RParen);
                });
                self.body_block();
            } else {
                self.expected("`(`");
            }
            self.finish();
        } else {
            self.expression();
        }
        self.finish();
    }

    /// A statement that starts with a name: an assignment or an expression.
    fn name_statement(&mut self) {
        // An assignment and an expression begin alike, `a.b[0] = 1` and
        // `a.b[0](1)`, so the place is read and taken back to see whether
        // an assignment operator follows it.
        let assignment = self.choose(Choice::Assignment, |parser| {
            let errors = parser.errors;
            let assigns = match parser.place() {
                // A slice is no place; the assignment is reported below.
                Place::Local | Place::Slice(_) => is_assignment_operator(parser.current()),
                // SVC-10 item 5, SVC-49 item 1: a qualified place takes
                // `=` only.
                Place::Qualified => parser.at(Eq),
                // Anything else is no place (EXPR-3): an expression.
                Place::Unassignable => false,
            } && !parser.nl();
            if parser.errors == errors && assigns {
                Verdict::Yes
            } else {
                Verdict::No
            }
        });
        if assignment == Verdict::Yes {
            // `assignment = place, ( "=" | compound_operator,
            //  [ operator_configuration ] ), expression ;`
            let mark = self.mark();
            let mut kind = AssignStmt;
            if let Place::Slice(colon) = self.place() {
                // EXPR-35, condition 7: the grammar of `place` has no
                // slice. No later stage judges the statement.
                self.expected_behind(colon, "`]`", "EXPR-35", SLICE_IS_NO_PLACE);
                kind = Error;
            }
            let compound = !self.at(Eq);
            self.bump();
            if compound {
                self.operator_config();
            }
            self.expression();
            self.wrap(mark, kind);
        } else {
            self.expr_stmt();
        }
    }

    /// `place = IDENTIFIER, { index_suffix | member_suffix } ;`, and the
    /// left sides of an adaptor's `output_assignment` and
    /// `status_assignment`:
    ///
    /// ```text
    /// output_assignment = ( IDENTIFIER | qualified_name ), "=", expression ;
    /// status_assignment = ( IDENTIFIER | qualified_name ), ".", member_name,
    ///                     "=", expression ;
    /// ```
    ///
    /// Built from the same nodes as the expression it also is. The three
    /// share one tree, an `AssignStmt`: `ticks = x` is an
    /// `output_assignment` or EXPR-3's `assignment` by what `ticks`
    /// resolves to, and `wire.status = link` a `status_assignment` or an
    /// `assignment` by what `wire` does (SVC-10 item 5, SVC-49 item 1),
    /// which the analyser knows. A qualified name, `market::ticks = x`
    /// and `market::wire.status = link`, is read here as well, and is a
    /// `NameExpr` holding a `QualifiedName`, as in an expression. EXPR-3
    /// has no qualified place, so a qualified root takes at most one
    /// member and no index: `m::x[0]` and `m::x.y.z` are no place, and
    /// the statement is an expression.
    ///
    /// A slice is read here too, and is no place (EXPR-35).
    fn place(&mut self) -> Place {
        let mark = self.mark();
        let qualified = self.nth(1) == ColonColon && !self.nl_at(1);
        self.start(NameExpr);
        self.name();
        self.finish();
        let mut members = 0;
        let mut indexed = false;
        let mut slice = None;
        loop {
            match self.current() {
                // LEX-27: as in an expression.
                LBracket if self.suffix_at(0) => {
                    self.attached(Bracket::Index);
                    let colon = self.place_index_suffix();
                    self.wrap(
                        mark,
                        if colon.is_some() {
                            SliceExpr
                        } else {
                            IndexExpr
                        },
                    );
                    slice = slice.or(colon);
                    indexed = true;
                }
                Dot if !self.nl() => {
                    self.member_suffix();
                    self.wrap(mark, MemberExpr);
                    members += 1;
                }
                _ => break,
            }
        }
        match qualified {
            false => slice.map_or(Place::Local, Place::Slice),
            true if members <= 1 && !indexed => Place::Qualified,
            true => Place::Unassignable,
        }
    }

    /// An expression as a statement.
    fn expr_stmt(&mut self) {
        self.start(ExprStmt);
        self.expression();
        self.finish();
    }

    // ---- Switch ----

    /// ```text
    /// switch_statement = "switch", expression,
    ///     "{", [ NL ], { switch_case, [ NL ] }, [ switch_default, [ NL ] ], "}" ;
    /// switch_case = "case", const_expression, ":", [ NL ], [ statement, { NL, statement } ] ;
    /// switch_default = "default", ":", [ NL ], [ statement, { NL, statement } ] ;
    /// ```
    fn switch_stmt(&mut self) {
        let mut start = self.header_start();
        self.start(SwitchStmt);
        self.bump();
        // LEX-5: a selector is required. CTRL-9: the first `{` opens the cases.
        if self.goes_on("an expression") {
            self.subject();
        }
        self.header_read(&mut start);
        // A switch body holds statements, switches among them, without
        // going through `block`; `enter` bounds that nesting here.
        if !self.at(LBrace) || !self.enter() {
            self.expected("`{`");
            self.finish();
            return;
        }
        self.check_body_brace();
        self.bump();
        self.nested(Context::BLOCK, |parser| {
            let mut default_seen = false;
            loop {
                if parser.at(RBrace) || parser.at(Eof) {
                    break;
                }
                if !parser.at_switch_label() {
                    parser.begin_entry();
                    parser.expected("`case` or `default`");
                    parser.skip_line(true);
                    continue;
                }
                if default_seen {
                    // The grammar puts `default` last.
                    parser.begin_entry();
                    parser.expected("`}`");
                }
                if parser.at_word("case") {
                    parser.start(SwitchCase);
                    parser.bump();
                    if parser.goes_on("a value") {
                        parser.expression();
                    }
                } else {
                    default_seen = true;
                    parser.start(SwitchDefault);
                    parser.bump();
                }
                if !parser.eat(Colon) {
                    parser.expected("`:`");
                }
                // A label's statements run to the next label or the `}`.
                // A label needs no line of its own.
                parser.lines(
                    "a statement",
                    "LEX-6",
                    |parser| parser.ends_switch_arm(),
                    |parser| parser.statement_in(true),
                );
                parser.finish();
            }
            parser.close_brace();
        });
        self.leave();
        self.finish();
        self.block_read(&mut start);
        self.drop_misread_header(&start, true);
    }

    /// True at `case`, or at `default` followed by `:`.
    ///
    /// LEX-10: both are names with a meaning only where a statement of a
    /// switch body starts.
    fn at_switch_label(&self) -> bool {
        self.at_word("case") || (self.at_word("default") && self.nth(1) == Colon)
    }

    /// CTRL-6, LEX-10: recover a missing colon when a value on the same
    /// line cannot continue the name `case`. Leave suffixes, subtraction,
    /// pack membership and a following label to the statement reader.
    fn ends_switch_arm(&mut self) -> bool {
        if self.complete_switch_label() {
            return true;
        }
        self.at_word("case")
            && !self.nl_at(1)
            && can_start_expression(self.nth(1))
            && !matches!(self.nth(1), Dot | LParen | LBracket | LBrace | Minus)
            && !self.nth_word(1, "in")
            && !self.nth_word(1, "case")
            && !self.nth_word(1, "default")
    }

    /// LEX-6, LEX-10: a label may follow a bare return on the same line.
    /// Leave `return case` alone when the name itself precedes a label,
    /// as in `return case\ndefault:`.
    fn label_after_return(&mut self) -> bool {
        if !self.complete_switch_label() {
            return false;
        }
        if !self.at_word("case") {
            return true;
        }
        let before = self.snapshot();
        self.bump();
        let next_is_label = self.complete_switch_label();
        let on_its_line = !self.nl();
        self.rollback(&before);
        if next_is_label && on_its_line {
            // CTRL-6: with no value, `case` would begin a label here.
            self.retain_label(|parser| {
                parser.start(SwitchCase);
                parser.bump();
                parser.expression();
                parser.eat(Colon);
                parser.finish();
            });
        }
        !next_is_label
    }

    /// `case.member` and `case - 1` can be values. Read through the
    /// expression to tell whether a label's colon follows (CTRL-6).
    fn complete_switch_label(&mut self) -> bool {
        if !self.at_word("case") {
            return self.at_switch_label();
        }
        self.choose(Choice::CaseLabel, |parser| {
            parser.bump();
            let errors = parser.errors;
            parser.expression();
            if parser.errors == errors && parser.eat(Colon) {
                Verdict::Yes
            } else {
                Verdict::No
            }
        }) == Verdict::Yes
    }
}
