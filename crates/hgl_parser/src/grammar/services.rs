//! Interfaces, adaptors, native adaptors and `bind`: the
//! services-and-adaptors chapter.
//!
//! Syntax only. The parser reads each form of the chapter's grammar and
//! builds its tree; which kind of interface takes which parameters
//! (SVC-2), what an adaptor's body assigns (SVC-10) and where a `bind`
//! may stand (SVC-11) are the analyser's.
//!
//! None of the chapter's words is reserved (LEX-10): `feed`,
//! `subscribe`, `request`, `publish`, `channel`, `adaptor`, `serves`,
//! `bind` and `at` are names everywhere but in the places this module
//! reads them.
//! Where a declaration or a `bind` begins is decided in `items`, from the
//! tokens that follow the word.

use crate::kind::SyntaxKind::{self, *};
use crate::parser::{Choice, Parser, Verdict};

/// The words that begin an interface's declaration (SVC-2).
const INTERFACE_WORDS: [&str; 5] = ["feed", "subscribe", "request", "publish", "channel"];

impl Parser<'_> {
    /// True when the token `n` places after the cursor is one of the
    /// five words that name an interface's kind, and a name follows it
    /// on its line (SVC-2 item 7, LEX-10). After a line break the name
    /// begins a statement of its own (LEX-5).
    pub(crate) fn at_interface_word(&self, n: usize) -> bool {
        INTERFACE_WORDS.iter().any(|word| self.nth_word(n, word)) && self.named_at(n + 1)
    }

    /// True when the token `n` places after the cursor is `adaptor` and
    /// a name follows it on its line (SVC-2 item 7, LEX-10, LEX-5).
    pub(crate) fn at_adaptor_word(&self, n: usize) -> bool {
        self.nth_word(n, "adaptor") && self.named_at(n + 1)
    }

    /// True when `native adaptor name` begins `n` places after the
    /// cursor, on one line (SVC-30, LEX-10, LEX-5).
    pub(crate) fn at_native_adaptor_words(&self, n: usize) -> bool {
        self.nth_word(n, "native") && !self.nl_at(n + 1) && self.at_adaptor_word(n + 1)
    }

    /// True when the token `n` places after the cursor is a name on the
    /// line of the token before it.
    fn named_at(&self, n: usize) -> bool {
        self.nth(n) == Ident && !self.nl_at(n)
    }

    /// True at a `bind` that begins a `bind_statement`.
    ///
    /// LEX-10: `bind` is a keyword "only where a name follows the word,
    /// at once or after the braces of its own options". So `bind x` and
    /// `bind{max_pending: 8} x` are each a `bind`, and `bind(x)` and
    /// `bind{limit: 1}(x)` are calls of a name. With no options the name
    /// stands on the line of the word: after a line break it begins a
    /// statement of its own (LEX-5). After the options, which finish no
    /// statement, one line break is crossed and a blank line is not. The caller says where a statement or an item begins.
    pub(crate) fn at_bind(&self) -> bool {
        if !self.at_word("bind") || self.nl_at(1) {
            return false;
        }
        match self.nth(1) {
            Ident => true,
            LBrace => {
                // The braces may hold braces of their own.
                let mut depth = 0usize;
                for offset in 1.. {
                    match self.nth(offset) {
                        LBrace => depth += 1,
                        // The target is required after the options, so
                        // one line break before it is crossed (LEX-5).
                        RBrace if depth == 1 => {
                            return self.nth(offset + 1) == Ident && !self.cut_at(offset + 1);
                        }
                        RBrace => depth -= 1,
                        Eof => break,
                        _ => {}
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// ```text
    /// interface_decl = [ "export" ], ( feed_decl | subscribe_decl
    ///                                | request_decl | publish_decl
    ///                                | channel_decl ) ;
    /// feed_decl = "feed", callable_name, [ generic_parameters ],
    ///             "(", ")", "->", type, [ requires_clause ] ;
    /// subscribe_decl = "subscribe", callable_name, [ generic_parameters ],
    ///                  "(", IDENTIFIER, ":", type, ")", "->", type,
    ///                  [ requires_clause ] ;
    /// request_decl = "request", callable_name, [ generic_parameters ],
    ///                configuration_parameters,
    ///                "(", IDENTIFIER, ":", type, ")", "->", type,
    ///                [ requires_clause ] ;
    /// publish_decl = "publish", callable_name, [ generic_parameters ],
    ///                "(", IDENTIFIER, ":", type, ")", [ requires_clause ] ;
    /// channel_decl = "channel", callable_name, [ generic_parameters ],
    ///                "(", [ IDENTIFIER, ":", type ], ")", [ "->", type ],
    ///                [ requires_clause ] ;
    /// ```
    ///
    /// The five share one permissive form, a function's head with no
    /// body, as a function's parameters are read in one form (FN-8):
    /// how many parameters each kind takes, which marks and defaults
    /// reject, and whether a result is written, are SVC-2's items 1 to 5
    /// and 8, which the analyser checks. The kind is the node's first word.
    pub(crate) fn interface_decl(&mut self) {
        self.start(InterfaceDecl);
        self.eat(KwExport);
        // `item_kind` has seen the word and the name after it.
        self.bump();
        self.expect_name("an interface's name");
        self.callable_header();
        self.finish();
    }

    /// ```text
    /// adaptor_decl = [ "export" ], "adaptor", callable_name,
    ///                [ generic_parameters ], [ configuration_parameters ],
    ///                serves_clause, [ requires_clause ], block ;
    /// ```
    ///
    /// SVC-10: the body is a graph's block. Its `name = expression`
    /// statements are read as any block's are: which of them assigns a
    /// served interface's output (an `output_assignment`) and which a
    /// local (EXPR-3's `assignment`) is said by what the name resolves to.
    pub(crate) fn adaptor_decl(&mut self) {
        self.start(AdaptorDecl);
        self.eat(KwExport);
        // `item_kind` has seen `adaptor` and the name after it.
        self.bump();
        self.expect_name("an adaptor's name");
        self.adaptor_head();
        self.body_block();
        self.finish();
    }

    /// ```text
    /// native_adaptor_decl = [ "export" ], "native", "adaptor", callable_name,
    ///                       [ generic_parameters ], [ configuration_parameters ],
    ///                       serves_clause, [ requires_clause ]
    ///                     | "native", "adaptor", callable_name,
    ///                       [ generic_parameters ], [ configuration_parameters ],
    ///                       serves_clause, [ requires_clause ],
    ///                       native_contract_body ;
    /// ```
    ///
    /// SVC-30, NATIVE-1: the declaration has no body and may be
    /// exported; the part's implementation repeats the head with a body
    /// that lists the hooks, and is not exported. Which hooks it lists,
    /// and that `{}` is no implementation, are the analyser's (SVC-30
    /// item 3).
    pub(crate) fn native_adaptor_decl(&mut self) {
        self.start(NativeAdaptorDecl);
        let exported = self.eat(KwExport);
        // `item_kind` has seen `native`, `adaptor` and the name after it.
        self.bump();
        self.bump();
        self.expect_name("an adaptor's name");
        self.adaptor_head();
        // As a native function's: a brace on the next line still opens
        // the body (LEX-5).
        if self.at(LBrace) {
            if exported {
                // The exported form is the declaration, which has no
                // body (NATIVE-1).
                self.expected("a line break");
            }
            self.check_body_brace();
            self.native_contract_body();
        }
        self.finish();
    }

    /// What follows an adaptor's name, in both kinds of adaptor:
    /// `[ generic_parameters ], [ configuration_parameters ],
    /// serves_clause, [ requires_clause ]`.
    fn adaptor_head(&mut self) {
        if self.at(Lt) && !self.nl() {
            self.generic_params();
        }
        // SVC-10 item 1: the options are configuration parameters,
        // written as a function's are (FN-18).
        if self.at(LBrace) && !self.cut() {
            self.configuration_params();
        }
        self.serves_clause();
        // SVC-3b item 7: an adaptor writes its `requires` after its
        // `serves`. Like a function's, it may stand on its own line.
        if self.at(KwRequires) && !self.nl() {
            self.requires_clause();
        }
    }

    /// ```text
    /// serves_clause = "serves", served, { ",", served } ;
    /// served = ( IDENTIFIER | qualified_name ), [ generic_arguments ] ;
    /// ```
    ///
    /// LEX-10: `serves` is a keyword "after an adaptor's name, generic
    /// parameters and options", and a name everywhere else.
    fn serves_clause(&mut self) {
        if !self.at_word("serves") || self.cut() {
            self.expected_rule("`serves`", "SVC-10");
            return;
        }
        self.start(ServesClause);
        self.bump();
        loop {
            if self.at(Ident) && !self.cut() {
                self.start(Served);
                self.name();
                // SVC-3b item 3: `serves latest<T>`.
                if self.at(Lt) && !self.nl() {
                    self.generic_args();
                }
                self.finish();
            } else {
                self.expected("an interface's name");
                break;
            }
            if !self.eat(Comma) {
                break;
            }
        }
        self.finish();
    }

    /// ```text
    /// bind_statement = "bind", [ operator_configuration ], bind_target,
    ///                  [ "at", const_expression ] ;
    /// bind_target = ( IDENTIFIER | qualified_name ), [ generic_arguments ],
    ///               [ operator_configuration ] ;
    /// ```
    ///
    /// The cursor is on a `bind` that [`Parser::at_bind`] has found.
    /// SVC-11: "The first braces of a `bind_statement` are the options of
    /// `bind` itself (SVC-20), and those after the name the adaptor's".
    /// The first are a configuration of the `BindStmt`, the second of its
    /// `BindTarget`. LEX-10: `at` is a keyword after what a `bind` names,
    /// on its line, and the path after it is an expression whose being a
    /// constant is the analyser's to judge (SVC-3 item 2).
    pub(crate) fn bind_statement(&mut self) {
        self.start(BindStmt);
        self.bump();
        if self.at(LBrace) {
            self.configuration();
        }
        self.start(BindTarget);
        if self.at(Ident) && !self.cut() {
            self.name();
            // SVC-3b item 4: `bind store<f64>`.
            if self.at(Lt) && !self.nl() {
                self.generic_args();
            }
            // The adaptor's options stand on the line of its name.
            if self.at(LBrace) && !self.nl() {
                self.configuration();
            }
        } else {
            self.expected("an adaptor's name");
        }
        self.finish();
        if self.at_word("at") && !self.nl() {
            self.bump();
            if self.goes_on("a path") {
                self.expression();
            }
        }
        self.finish();
    }

    /// ```text
    /// interface_reference = ( IDENTIFIER | qualified_name ), [ generic_arguments ],
    ///                       operator_configuration ;
    /// ```
    ///
    /// SVC-3a item 3: a service given with its options fixed, in braces
    /// after its name, "written only as such an argument":
    /// `map(quotes{path: "venue.b"}, symbols)`. The braces are followed
    /// by the argument's end, the `close` of the list or a comma; where a
    /// `(` follows them they are a call's configuration (EXPR-10) and
    /// this reads nothing. Whether the name is an interface is the
    /// analyser's to say. True when one was read.
    pub(crate) fn interface_reference(&mut self, close: SyntaxKind) -> bool {
        if !self.at(Ident) {
            return false;
        }
        let qualified = self.nth(1) == ColonColon && self.nth(2) == Ident && !self.nl_at(1);
        let after = if qualified { 3 } else { 1 };
        if !matches!(self.nth(after), LBrace | Lt) {
            return false;
        }
        let verdict = self.choose(Choice::InterfaceReference, |parser| {
            let errors = parser.errors;
            parser.name();
            // LEX-27: the `<` touches the name.
            if parser.at(Lt) && (!parser.adjacent_at(0) || !parser.generic_args_unchecked().closed)
            {
                return Verdict::No;
            }
            if !(parser.at(LBrace) && parser.nth_member_name(1) && parser.nth(2) == Colon) {
                return Verdict::No;
            }
            parser.configuration();
            if parser.errors == errors && (parser.current() == close || parser.at(Comma)) {
                Verdict::Yes
            } else {
                Verdict::No
            }
        });
        if verdict != Verdict::Yes {
            return false;
        }
        self.start(InterfaceReference);
        self.name();
        if self.at(Lt) {
            self.generic_args();
        }
        self.configuration();
        self.finish();
        true
    }
}
