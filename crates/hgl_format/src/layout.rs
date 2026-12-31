//! Gives each line its indentation and places blank lines.
//!
//! The lines are those of the source. A line is indented four spaces from
//! the line where the thing it belongs to starts: the block or the bracket
//! that holds it, or the statement, declaration or clause it continues. A
//! line that starts with a closing bracket stands at the level of the
//! opening one.

use std::collections::HashSet;

use hgl_parser::SyntaxKind::{self, *};
use hgl_parser::{SyntaxNode, SyntaxToken};

use crate::document::Document;
use crate::tokens::{
    Written, first, is_closer, is_opener, spaced, spaces_beside_comment, start, written,
};

/// The spaces of one level.
const INDENT: usize = 4;

/// Lays out the file whose tree is `root`.
pub(crate) fn lay_out(root: &SyntaxNode) -> Document {
    let (all, trailing) = written(root);
    // SDOC-5: a line break that is added takes the form of the first.
    let form = all
        .iter()
        .flat_map(|one| &one.breaks)
        .chain(&trailing)
        .next()
        .cloned()
        .unwrap_or_else(|| "\n".to_string());
    let mut next = vec![None; all.len()];
    let mut following = None;
    for index in (0..all.len()).rev() {
        if all[index].is_significant() {
            following = Some(index);
        }
        next[index] = following;
    }
    let mut layout = Layout {
        separated: separated(&all),
        written: &all,
        next,
        form,
        lines: Vec::new(),
        brackets: Vec::new(),
    };
    let mut document = layout.file();
    let continued = all
        .last()
        .is_some_and(|last| last.kind() == LineContinuation);
    if !all.is_empty() && !continued {
        let last = trailing.into_iter().next().unwrap_or(layout.form);
        document.line_break(last);
    }
    document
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
    /// The indices before which a blank line is added.
    separated: HashSet<usize>,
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
            } else if let Some(left) = previous {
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
            document.text(one.text());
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
        if left.kind() == LineContinuation {
            // It ends in a line break of its own.
            return forms;
        }
        if self.separated.contains(&index) {
            if forms.len() < 2 {
                // LEX-15: a line feed after a carriage return would make
                // one break of two, so it goes before.
                let joins = self.form.starts_with('\n') && forms.iter().any(|one| one == "\r");
                let at = if joins { 0 } else { forms.len() };
                forms.insert(at, self.form.clone());
            }
        } else if is_opener(&left.token) || is_closer(&one.token) || left.kind() == DocComment {
            forms.truncate(1);
        }
        forms
    }

    /// The indentation of the line that `written[index]` starts.
    fn indent(&self, index: usize) -> usize {
        // A comment stands with what follows it.
        let Some(next) = self.next[index].map(|next| &self.written[next].token) else {
            return 0;
        };
        let one = &self.written[index];
        if one.is_significant() {
            return self.token_indent(next);
        }
        if let Some(indent) = self.case_indent(index, next) {
            return indent;
        }
        match self.brackets.last() {
            Some(bracket) if is_closer(next) => bracket.base + INDENT,
            _ => self.token_indent(next),
        }
    }

    /// The indentation of a comment at the end of a `case`, before the next
    /// label or the switch's `}`. It can belong to either. It is the case's
    /// where the author set it deeper than the case's label.
    fn case_indent(&self, index: usize, next: &SyntaxToken) -> Option<usize> {
        let comment = &self.written[index];
        let last = self.written[..index]
            .iter()
            .rev()
            .find(|one| one.is_significant())?;
        let mut node = last.token.parent();
        let case = loop {
            let inner = node?;
            if matches!(inner.kind(), SwitchCase | SwitchDefault) {
                break inner;
            }
            node = inner.parent();
        };
        // Within the case, or past the switch, there is one place for it.
        let switch = case.parent()?;
        let next_label = next.parent()?;
        let ends = is_closer(next) && next_label == switch
            || matches!(next_label.kind(), SwitchCase | SwitchDefault)
                && next_label.parent().as_ref() == Some(&switch)
                && first(&next_label) == Some(start(next));
        let label = first(&case)?;
        let label = self.written.iter().find(|one| start(&one.token) == label)?;
        if !ends || label.breaks.is_empty() {
            return None;
        }
        (column(&comment.token) > column(&label.token))
            .then(|| self.line_indent(start(&label.token)) + INDENT)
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

/// How many characters stand before `token` on its line, where nothing but
/// whitespace does.
fn column(token: &SyntaxToken) -> usize {
    token
        .prev_token()
        .filter(|before| before.kind() == Whitespace)
        .map_or(0, |before| before.text().chars().count())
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
                | ConstantDecl
                | InstantiateDecl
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

/// The definitions that SDOC-5 separates by a blank line. Constants,
/// imports and `instantiate` lines may stand together, and are left so.
fn is_definition(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        AdaptorDecl
            | EnumDecl
            | ErrorCodesDecl
            | FnDecl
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

/// Where a blank line is added: between two items of the file, or of a test
/// context, of which one is a definition. It goes above the comments that
/// stand between them, and nowhere where there is one already.
fn separated(all: &[Written]) -> HashSet<usize> {
    let mut found = HashSet::new();
    let mut after_last = 0;
    for (index, one) in all.iter().enumerate() {
        if !one.is_significant() {
            continue;
        }
        let between = after_last..=index;
        after_last = index + 1;
        if all[between.clone()].iter().all(|one| one.breaks.is_empty())
            || !starts_after_definition(&one.token)
        {
            continue;
        }
        // A blank line below a documentation comment goes, and is none.
        let mut places = between
            .filter(|&place| place > 0 && all[place - 1].kind() != DocComment)
            .filter(|&place| !all[place].breaks.is_empty());
        if places.clone().all(|place| all[place].breaks.len() < 2)
            && let Some(place) = places.next()
        {
            found.insert(place);
        }
    }
    found
}

/// True where `token` starts an item that is separated from the one before.
fn starts_after_definition(token: &SyntaxToken) -> bool {
    let mut node = token.parent();
    while let Some(item) = node {
        let parent = item.parent();
        if parent
            .as_ref()
            .is_some_and(|parent| matches!(parent.kind(), SourceFile | TestContext))
        {
            return first(&item) == Some(start(token))
                && item.prev_sibling().is_some_and(|before| {
                    is_definition(before.kind()) || is_definition(item.kind())
                });
        }
        node = parent;
    }
    false
}

#[cfg(test)]
mod tests {
    use hgl_diagnostics::{Diagnostics, render};
    use hgl_source::SourceMap;

    use crate::{Settings, format};

    /// `text` formatted, which must stay as it is when formatted again.
    fn formatted(text: &str) -> String {
        let once = |text: &str| {
            let mut sources = SourceMap::new();
            let file = sources.add("test.hgl", text).unwrap();
            let mut diagnostics = Diagnostics::new();
            format(&sources, file, Settings::default(), &mut diagnostics).unwrap_or_else(|why| {
                panic!("{why}\n{}", render::to_string(&sources, &diagnostics))
            })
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
            "module m\n\n\
             struct A<T> : B { x: list<i64> = [1, 2] }\n\n\
             const fn f<T>(a: T, b: i64 = -1) -> i64 => a[1:b + 1] * -b\n\n\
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
             \x20   switch c {\n        case 1:\n            return 1\n            # one\n\
             \x20       default:\n            return 2\n    }\n}\n"
        );
    }

    #[test]
    fn blank_lines_separate_definitions_and_go_from_the_ends_of_a_block() {
        // SDOC-5: imports stay together, and a comment stays with what it
        // stands above.
        let source = "\n\nmodule m\nuse a.b as b\nuse a.c as c\n# f\nconst fn f() -> i64 {\n\n\
            let a = 1\n\n\n\nreturn a\n\n}\nconst A: i64 = 1\nconst B: i64 = 2\n\n\n";
        assert_eq!(
            formatted(source),
            "module m\nuse a.b as b\nuse a.c as c\n\n# f\nconst fn f() -> i64 {\n\
             \x20   let a = 1\n\n    return a\n}\n\n\
             const A: i64 = 1\nconst B: i64 = 2\n"
        );
    }

    #[test]
    fn comments_keep_their_text_and_line() {
        let source = "module m\n\nconst fn f() -> i64 {\n  let a=1# one  \n\
            let/* x */b=2\n      # last\t\n}\n";
        assert_eq!(
            formatted(source),
            "module m\n\nconst fn f() -> i64 {\n    let a = 1  # one\n\
             \x20   let /* x */ b = 2\n    # last\n}\n"
        );
    }

    #[test]
    fn a_line_break_keeps_its_form() {
        // SDOC-5, LEX-15. The break that is added takes the first's form.
        let source = "module m\r\nconst fn f() -> i64 => 1\nconst A: i64 = 1 + \\ \r\n2";
        assert_eq!(
            formatted(source),
            "module m\r\n\r\nconst fn f() -> i64 => 1\n\r\nconst A: i64 = 1 + \\\r\n    2\r\n"
        );
    }

    #[test]
    fn an_added_line_feed_joins_no_carriage_return() {
        let source = "module m\n\nconst A: i64 = 1\rconst fn f() -> i64 => 1\r";
        assert_eq!(
            formatted(source),
            "module m\n\nconst A: i64 = 1\n\rconst fn f() -> i64 => 1\r"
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
