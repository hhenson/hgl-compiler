//! Gives each line its indentation and places blank lines.
//!
//! The lines are those of the source. A line is indented four spaces from
//! the line where the thing it belongs to starts: the block or the bracket
//! that holds it, or the statement, declaration or clause it continues. A
//! line that starts with a closing bracket stands at the level of the
//! opening one.

use std::collections::HashMap;

use hgl_parser::SyntaxKind::{self, *};
use hgl_parser::{SyntaxNode, SyntaxToken};
use hgl_source::line_break_length;

use crate::document::Document;
use crate::tokens::{
    Written, first, is_closer, is_opener, spaced, spaces_beside_comment, start, starts_clause,
    written,
};

/// The spaces of one level.
const INDENT: usize = 4;

/// Lays out the file whose tree is `root`.
pub(crate) fn lay_out(root: &SyntaxNode) -> Document {
    let (all, trailing) = written(root);
    let form = first_break(&root.text().to_string());
    let mut next = vec![None; all.len()];
    let mut following = None;
    for index in (0..all.len()).rev() {
        if all[index].is_significant() {
            following = Some(index);
        }
        next[index] = following;
    }
    let mut layout = Layout {
        blanks: blanks(&all),
        written: &all,
        next,
        form,
        lines: Vec::new(),
        brackets: Vec::new(),
    };
    let mut document = layout.file();
    match all.last() {
        None => {}
        Some(last) if last.kind() == LineContinuation => {}
        // Whether a line follows an annotation, and whether that is the last
        // of the file, says what the annotation names (TST-12).
        Some(last) if last.is_annotation() => {
            for form in trailing.into_iter().take(2) {
                document.line_break(form);
            }
        }
        Some(_) => document.line_break(trailing.into_iter().next().unwrap_or(layout.form)),
    }
    document
}

/// The form of the first line break of `text`, also one inside a comment, a
/// text block or a continuation, or LF. SDOC-5: a break that is added takes
/// it.
fn first_break(text: &str) -> String {
    (0..text.len())
        .find_map(|at| {
            let length = line_break_length(&text.as_bytes()[at..])?;
            Some(text[at..at + length].to_string())
        })
        .unwrap_or_else(|| "\n".to_string())
}

/// A bracket that is open where the layout has come to.
struct Bracket {
    /// The node that holds the bracket.
    holder: SyntaxNode,
    /// The indentation of the closing bracket. What stands between is one
    /// level deeper.
    base: usize,
}

struct Layout<'a> {
    written: &'a [Written],
    /// For each index in `written`, that of the first token of the grammar
    /// at or after it.
    next: Vec<Option<usize>>,
    /// The indices before which the rules for definitions and imports set
    /// the blank lines.
    blanks: HashMap<usize, Blank>,
    /// The form of a line break that is added.
    form: String,
    /// Where each line laid out so far starts in the source, and its
    /// indentation.
    lines: Vec<(u32, usize)>,
    brackets: Vec<Bracket>,
}

impl Layout<'_> {
    fn file(&mut self) -> Document {
        // The documents of the open brackets, the file's own first.
        let mut open = vec![Document::default()];
        for (index, one) in self.written.iter().enumerate() {
            let previous = index.checked_sub(1).map(|before| &self.written[before]);
            let starts_line = previous
                .is_none_or(|left| !one.breaks.is_empty() || left.kind() == LineContinuation);
            let document = open.last_mut().expect("the file's document");
            if starts_line {
                for form in self.breaks_before(index) {
                    document.line_break(form);
                }
                let indent = self.indent(index);
                self.lines.push((start(&one.token), indent));
                document.spaces(indent);
            } else if let Some(left) = previous
                && one.kind() != LineComment
            {
                document.spaces(if left.is_significant() && one.is_significant() {
                    usize::from(spaced(&left.token, &one.token, one.gap))
                } else {
                    spaces_beside_comment(left, one)
                });
            }
            if is_opener(&one.token) {
                self.open(&one.token);
                open.push(Document::default());
            }
            let document = open.last_mut().expect("the file's document");
            if one.kind() == LineComment && !starts_line {
                document.comment(one.text());
            } else {
                document.text(one.text());
            }
            // A tree with no error has each bracket's partner.
            if is_closer(&one.token) && open.len() > 1 {
                self.brackets.pop();
                let group = open.pop().expect("the bracket's document");
                open.last_mut().expect("the file's document").group(group);
            }
        }
        // Nothing is left open in such a tree; nothing is lost in another.
        while open.len() > 1 {
            let group = open.pop().expect("an open document");
            open.last_mut().expect("the file's document").group(group);
        }
        open.pop().expect("the file's document")
    }

    fn open(&mut self, token: &SyntaxToken) {
        let Some(holder) = token.parent() else {
            return;
        };
        let line = header(token).and_then(|header| first(&header));
        let base = self.line_indent(line.unwrap_or_else(|| start(token)));
        self.brackets.push(Bracket { holder, base });
    }

    /// The line breaks to print before `written[index]`, which starts a
    /// line: one, or two for a blank line.
    fn breaks_before(&self, index: usize) -> Vec<String> {
        let one = &self.written[index];
        // Blank lines at the start of the file go.
        let Some(left) = index.checked_sub(1).map(|before| &self.written[before]) else {
            return Vec::new();
        };
        let mut forms: Vec<String> = one.breaks.iter().take(2).cloned().collect();
        // SDOC-5. Only below a continuation can a blank line stand above a
        // clause: elsewhere it cuts the clause off (LEX-5).
        let next = self.next[index].map(|next| &self.written[next].token);
        if left.kind() == LineContinuation && next.is_some_and(starts_clause) {
            return Vec::new();
        }
        // A continuation ends in a line break of its own. An annotation
        // names the line below it, so a blank one there stays (TST-12).
        if left.kind() == LineContinuation || left.is_annotation() {
            return forms;
        }
        let blank = self.blanks.get(&index);
        if blank == Some(&Blank::Added) {
            if forms.len() < 2 {
                // LEX-15: a line feed after a carriage return would make
                // one break of two, so it goes before.
                let joins = self.form.starts_with('\n') && forms.iter().any(|one| one == "\r");
                let at = if joins { 0 } else { forms.len() };
                forms.insert(at, self.form.clone());
            }
        } else if blank == Some(&Blank::Removed)
            || left.kind() == LBrace
            || one.kind() == RBrace
            || left.kind() == DocComment
        {
            forms.truncate(1);
        }
        forms
    }

    /// The indentation of the line that `written[index]` starts.
    fn indent(&self, index: usize) -> usize {
        let Some(next) = self.next[index].map(|next| &self.written[next].token) else {
            return 0;
        };
        match self.brackets.last() {
            // A comment stands with what follows it, or with what the
            // brackets hold where nothing more does.
            Some(bracket) if is_closer(next) && !self.written[index].is_significant() => {
                bracket.base + INDENT
            }
            _ => self.token_indent(next),
        }
    }

    /// The indentation of a line that starts with `token`.
    fn token_indent(&self, token: &SyntaxToken) -> usize {
        let bracket = self.brackets.last();
        if let Some(bracket) = bracket
            && is_closer(token)
        {
            return bracket.base;
        }
        let at = start(token);
        // A body's brace and an `else` stand below what they belong to.
        let above = if token.kind() == KwElse {
            token.parent().filter(|node| node.kind() == IfExpr)
        } else {
            header(token)
        };
        if let Some(line) = above.and_then(|node| first(&node))
            && line != at
        {
            return self.line_indent(line);
        }
        let mut node = token.parent();
        while let Some(inner) = node {
            if let Some(bracket) = bracket
                && bracket.holder == inner
            {
                return bracket.base + INDENT;
            }
            if continues(inner.kind())
                && !begins(&inner, at)
                && let Some(line) = first(&inner)
            {
                return self.line_indent(line) + INDENT;
            }
            node = inner.parent();
        }
        0
    }

    /// The indentation of the line that holds the token at `offset`.
    fn line_indent(&self, offset: u32) -> usize {
        let after = self.lines.partition_point(|(start, _)| *start <= offset);
        after.checked_sub(1).map_or(0, |line| self.lines[line].1)
    }
}

/// The declaration, statement or expression whose body the brace `token`
/// opens: the body is indented from the line where that starts, whatever
/// line the brace is on. `None` for any other token.
fn header(token: &SyntaxToken) -> Option<SyntaxNode> {
    if token.kind() != LBrace {
        return None;
    }
    let holder = token.parent()?;
    match holder.kind() {
        StructDecl | EnumDecl | ErrorCodesDecl | NativeTypeDecl | TestContext | SwitchStmt => {
            Some(holder)
        }
        Block | NativeContractBody => holder.parent().filter(|node| {
            matches!(
                node.kind(),
                AdaptorDecl
                    | FnDecl
                    | FnExpr
                    | ForStmt
                    | IfExpr
                    | LifecycleBlock
                    | NativeAdaptorDecl
                    | NativeFnDecl
                    | RaisesAssertion
                    | TestDecl
                    | WhenStmt
                    | WhileStmt
            )
        }),
        _ => None,
    }
}

/// True for a node whose further lines are indented from its first.
fn continues(kind: SyntaxKind) -> bool {
    is_definition(kind)
        || matches!(
            kind,
            // Declarations, and what they hold.
            ModuleDecl
                | ApplicationDecl
                | UseDecl
                | BindStmt
                | RunStmt
                | StoreStmt
                | StructMember
                | EnumMember
                | NativeProperty
                | NativeHook
                // Clauses, which have lines of their own.
                | RequiresClause
                | ExpectClause
                | OperatorProperties
                | ServesClause
                // Statements.
                | LocalDecl
                | AssignStmt
                | ReturnStmt
                | ExprStmt
                | StateDecl
                | CacheDecl
                | InjectDecl
                | LifecycleBlock
                | WhenStmt
                | ForStmt
                | WhileStmt
                | YieldStmt
                | SwitchStmt
                | SwitchCase
                | SwitchDefault
                | AssertStmt
                // Expressions with a head and a body.
                | IfExpr
                | FnExpr
        )
}

/// True where the token at `offset` is the first of `node`, or the first
/// after its annotations, which have a line of their own.
fn begins(node: &SyntaxNode, offset: u32) -> bool {
    for child in node.children_with_tokens() {
        let kind = child.kind();
        if kind.is_trivia() {
            continue;
        }
        let at = match child.as_node() {
            Some(inner) => first(inner),
            None => child.as_token().map(start),
        };
        if at == Some(offset) {
            return true;
        }
        if !matches!(kind, WarningAnnotation | TimeoutAnnotation) {
            return false;
        }
    }
    false
}

/// The definitions that SDOC-5 separates by a blank line.
fn is_definition(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        AdaptorDecl
            | ConstantDecl
            | EnumDecl
            | ErrorCodesDecl
            | FnDecl
            | InstantiateDecl
            | InterfaceDecl
            | NativeAdaptorDecl
            | NativeFnDecl
            | NativeTypeDecl
            | OperatorDecl
            | StructDecl
            | TestContext
            | TestDecl
    )
}

/// What the formatter does with the blank lines between two items.
#[derive(Clone, Copy, PartialEq)]
enum Blank {
    /// One stands there.
    Added,
    /// None does.
    Removed,
}

/// Where the blank lines are not the author's choice. An added one goes
/// above the comments that stand between two items, and nowhere where there
/// is one already.
fn blanks(all: &[Written]) -> HashMap<usize, Blank> {
    let mut found = HashMap::new();
    let mut after_last = 0;
    for (index, one) in all.iter().enumerate() {
        if !one.is_significant() {
            continue;
        }
        let between = after_last..=index;
        after_last = index + 1;
        if all[between.clone()].iter().all(|one| one.breaks.is_empty()) {
            continue;
        }
        match blank_before(&one.token) {
            None => {}
            Some(Blank::Removed) => found.extend(between.map(|place| (place, Blank::Removed))),
            Some(Blank::Added) => {
                // A blank line below a documentation comment goes, and is
                // none. One below an annotation would be what it names.
                let mut places = between
                    .filter(|&place| place > 0 && all[place - 1].kind() != DocComment)
                    .filter(|&place| !all[place - 1].is_annotation() || all[place].breaks.len() > 1)
                    .filter(|&place| !all[place].breaks.is_empty());
                if places.clone().all(|place| all[place].breaks.len() < 2)
                    && let Some(place) = places.next()
                {
                    found.insert(place, Blank::Added);
                }
            }
        }
    }
    found
}

/// The rule for the blank lines before the item that `token` starts. `None`
/// where it starts none, or where the author's choice stays.
fn blank_before(token: &SyntaxToken) -> Option<Blank> {
    let mut node = token.parent();
    while let Some(item) = node {
        if first(&item) != Some(start(token)) {
            return None;
        }
        if let Some(before) = item.prev_sibling() {
            let kinds = [before.kind(), item.kind()];
            if kinds.into_iter().all(is_definition) {
                let short = is_short(&before) && is_short(&item);
                return (!short).then_some(Blank::Added);
            }
            // A test's `bind` lines are no application's.
            let in_file = item.parent().is_some_and(|node| node.kind() == SourceFile);
            let statements = kinds
                .iter()
                .all(|kind| matches!(kind, BindStmt | RunStmt | StoreStmt));
            if kinds == [UseDecl; 2] || in_file && statements {
                return Some(Blank::Removed);
            }
        }
        node = item.parent();
    }
    None
}

/// True for a definition of one line with no documentation comment. A group
/// of these may stand together, so the author's blank lines stay.
fn is_short(item: &SyntaxNode) -> bool {
    let documented = item
        .first_token()
        .is_some_and(|token| token.kind() == DocComment);
    !documented && !item.text().to_string().contains(['\n', '\r'])
}

#[cfg(test)]
mod tests {
    use hgl_diagnostics::{Diagnostics, render};
    use hgl_source::SourceMap;

    use hgl_parser::Limits;

    use crate::{Options, Outcome, format};

    /// `text` formatted, which must stay as it is when formatted again.
    fn formatted(text: &str) -> String {
        let once = |text: &str| {
            let mut sources = SourceMap::new();
            let file = sources.add("test.hgl", text).unwrap();
            let mut diagnostics = Diagnostics::new();
            let limits = Limits::default();
            match format(&sources, file, Options::default(), limits, &mut diagnostics) {
                Ok(Outcome::Unchanged) => text.to_string(),
                Ok(Outcome::Changed(result)) => result,
                other => panic!("{other:?}\n{}", render::to_string(&sources, &diagnostics)),
            }
        };
        let result = once(text);
        assert_eq!(once(&result), result, "a second run");
        result
    }

    #[test]
    fn spaces_stand_between_tokens_by_what_they_mean() {
        let source = "module m\n\
            struct  A<T>:B{x:list< i64 >=[1,2]}\n\
            const fn f<T>( a :T,b : i64=- 1 )->i64=>a[ 1 : b+1 ]*-b\n\
            const fn g(a: i64) -> bool {return(a<1)&&! (a>=2)}\n";
        // `>=` closes nothing (LEX-17), so the default is written apart.
        let source = source.replace(">=[", "> =[");
        assert_eq!(
            formatted(&source),
            "module m\n\
             struct A<T> : B { x: list<i64> = [1, 2] }\n\
             const fn f<T>(a: T, b: i64 = -1) -> i64 => a[1:b + 1] * -b\n\
             const fn g(a: i64) -> bool { return (a < 1) && !(a >= 2) }\n"
        );
    }

    #[test]
    fn a_line_is_indented_from_what_it_belongs_to() {
        let source = "module m\n\n\
            const fn f(\n  a: i64,\n  b: i64\n    ) -> i64\n\
            requires true_for(a)\n&& true_for(b)\n{\n\
            let c = a\n+ b\n\
            if c > 1\n{\nreturn g(\n1,\n[\n2\n])\n}\n\
            switch c {\ncase 1:\nreturn 1\n  # one\ndefault:\nreturn 2\n}\n}\n";
        let source = source
            .replace("true_for(a)", "ok(T)")
            .replace("true_for(b)", "ok(T)");
        assert_eq!(
            formatted(&source),
            "module m\n\n\
             const fn f(\n    a: i64,\n    b: i64\n) -> i64\n\
             \x20   requires ok(T)\n        && ok(T)\n{\n\
             \x20   let c = a\n        + b\n\
             \x20   if c > 1\n    {\n        return g(\n            1,\n            [\n\
             \x20               2\n            ])\n    }\n\
             \x20   switch c {\n        case 1:\n            return 1\n        # one\n\
             \x20       default:\n            return 2\n    }\n}\n"
        );
    }

    #[test]
    fn blank_lines_go_from_the_ends_of_a_block_and_are_one_at_most() {
        let source = "\n\nmodule m\n\n\n\nconst fn f() -> i64 {\n\n\
            let a = 1\n\n\n\nreturn a\n\n}\n\n\n";
        assert_eq!(
            formatted(source),
            "module m\n\nconst fn f() -> i64 {\n    let a = 1\n\n    return a\n}\n"
        );
    }

    #[test]
    fn a_blank_line_inside_other_brackets_stays() {
        let source = "module m\n\nconst A: list<i64> = [\n\n\n1,\n\n2\n\n]\n";
        assert_eq!(
            formatted(source),
            "module m\n\nconst A: list<i64> = [\n\n    1,\n\n    2\n\n]\n"
        );
    }

    #[test]
    fn a_blank_line_separates_definitions_but_not_imports() {
        // SDOC-5. The comment stays with what it stands above.
        let source = "module m\nuse a.b as b\n\nuse a.c as c\n\
            const fn f() -> i64 {\nreturn 1\n}\n# g\nconst fn g() -> i64 => 1\n\
            /** Two. */\nconst fn h() -> i64 => 2\nconst A: i64 = 1\n";
        assert_eq!(
            formatted(source),
            "module m\nuse a.b as b\nuse a.c as c\n\
             const fn f() -> i64 {\n    return 1\n}\n\n# g\nconst fn g() -> i64 => 1\n\n\
             /** Two. */\nconst fn h() -> i64 => 2\n\nconst A: i64 = 1\n"
        );
    }

    #[test]
    fn short_definitions_stand_as_the_author_wrote_them() {
        let source = "module m\n\nconst A: i64 = 1\nconst fn f() -> i64 => 1\n\n\
            const fn g() -> i64 => 2\n# h\nconst fn h() -> i64 => 3\n";
        assert_eq!(formatted(source), source);
    }

    #[test]
    fn the_statements_of_an_application_stand_together() {
        let source = "application a.b\n\nuse a.c as c\n\nbind c::d\n\nrun c::e()\n";
        assert_eq!(
            formatted(source),
            "application a.b\n\nuse a.c as c\n\nbind c::d\nrun c::e()\n"
        );
    }

    #[test]
    fn comments_keep_their_text_and_line() {
        let source = "module m\n\nconst fn f() -> i64 {\n  let a=1# one  \n\
            let/* x */b=2\n      # last\t\n}\n";
        assert_eq!(
            formatted(source),
            "module m\n\nconst fn f() -> i64 {\n    let a = 1  # one  \n\
             \x20   let /* x */ b = 2\n    # last\t\n}\n"
        );
    }

    #[test]
    fn a_line_break_keeps_its_form() {
        // SDOC-5, LEX-15. The break that is added takes the first's form.
        let source = "module m\r\nconst A: i64 = 1 + \\ \r\n2\nconst B: i64 = 1";
        assert_eq!(
            formatted(source),
            "module m\r\nconst A: i64 = 1 + \\\r\n    2\n\r\nconst B: i64 = 1\r\n"
        );
    }

    #[test]
    fn an_added_break_takes_the_form_of_one_inside_a_comment() {
        let source =
            "/* a\r\nb */\nmodule m\n\nconst fn f() -> i64 {\nreturn 1\n}\nconst A: i64 = 1\n";
        assert_eq!(
            formatted(source),
            "/* a\r\nb */\nmodule m\n\nconst fn f() -> i64 {\n    return 1\n}\n\r\nconst A: i64 = 1\n"
        );
    }

    #[test]
    fn a_blank_line_between_two_forms_of_break_stays() {
        let source = "module m\r \nconst A: i64 = 1\n";
        assert_eq!(formatted(source), source);
    }

    #[test]
    fn no_blank_line_stands_between_a_continuation_and_a_clause() {
        let source = "module m\n\nconst fn f<T>(a: T) -> T \\\n\n    requires T in {i64, f64}\n{\n    return a\n}\n";
        assert_eq!(formatted(source), source.replace("\\\n\n", "\\\n"));
    }

    #[test]
    fn the_end_of_the_file_below_an_annotation_stays() {
        // TST-12: no line follows, the last one does, or another.
        let source = "module m\n\nconst A: i64 = 1\n# expect-error(name, \"a.b\")";
        for end in ["", "\n", "\n\n"] {
            let source = format!("{source}{end}");
            assert_eq!(formatted(&source), source);
        }
        assert_eq!(
            formatted(&format!("{source}\n\n\n")),
            format!("{source}\n\n")
        );
    }

    #[test]
    fn a_comment_with_two_hashes_is_no_annotation() {
        let source =
            "module m\n\ntest t {\n    assert true\n    ## expect-error(name, \"a.b\")\n\n}\n";
        assert_eq!(formatted(source), source.replace("\n\n}", "\n}"));
    }

    #[test]
    fn an_annotation_names_the_same_line() {
        // TST-12: the first names a blank line, the second a definition.
        let blank =
            "module m\n\ntest t {\n    assert true\n    # expect-error(name, \"a.b\")\n\n}\n";
        assert_eq!(formatted(blank), blank);
        let source = "module m\nconst fn f() -> i64 {\nreturn 1\n}\n\
            # expect-error(name, \"a.b\")\nconst A: i64 = 1\n";
        assert_eq!(
            formatted(source),
            "module m\nconst fn f() -> i64 {\n    return 1\n}\n\n\
             # expect-error(name, \"a.b\")\nconst A: i64 = 1\n"
        );
    }

    #[test]
    fn an_added_line_feed_joins_no_carriage_return() {
        let source = "module m\n\nconst A: i64 =\r1\rconst B: i64 = 1\r";
        assert_eq!(
            formatted(source),
            "module m\n\nconst A: i64 =\r    1\n\rconst B: i64 = 1\r"
        );
    }

    #[test]
    fn a_constructor_that_may_compare_keeps_its_spacing() {
        // GEN-14: `h(a<b, c>(d))` has one argument or two.
        let source = "module m\n\nconst fn f(d: i64) -> i64 => h(a<b,c>(d),  1)\n";
        assert_eq!(
            formatted(source),
            "module m\n\nconst fn f(d: i64) -> i64 => h(a<b,c>(d), 1)\n"
        );
    }
}
