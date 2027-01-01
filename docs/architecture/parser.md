# Parser

`hgl_parser::parse_file` is the one way from source text to a tree: it lexes the
file, with the checks of its literals, and hands the tokens to the parser.
The parser is a private function that takes tokens and never runs the lexer.

The recursive descent parser has one hand-written function per production,
named after it. Parsing is total (any token list gives a `rowan` tree) and
lossless (its text is the source text, whitespace and comments included).
`hgl tree` prints it.

An error for something a line break cut short points just after the last
token of the line. One for something the end of the file cut short points
at the end of the file, where TST-13 matches it.

The grammar functions do not build the tree. They record events ("a node
starts", "the next token", "the node ends") and one function replays them
into the tree. That keeps whitespace and comments out of the grammar, and
lets the parser try a reading and take it back by cutting the list short.

When the parser recovers from a syntax error, it keeps the tokens it skips
in an `Error` node. Lexer errors can appear outside those nodes. In
`let a = b \ + c`, the lexer reports the stray backslash (LEX-26) and
returns an `Unknown` token. The grammar skips it. Event replay adds it
as trivia to the open node, here the `BinaryExpr`.

A documentation comment directly before a declaration it can document is
the first token of that declaration's node (SDOC-1). All other whitespace
and comments belong to the node around them.

## Line breaks

The cursor steps over line breaks; the grammar asks about the ones before
a token. LEX-5 (owner decision, 2026-11-14: a line break is ignored where
the statement plainly goes on) is met in four places:

| Case | How |
| --- | --- |
| Inside parentheses, brackets, angle brackets and braces that hold a list | The delimiter sets a context in which no line break counts |
| The declaration or statement is incomplete: `let a = b +` | Where the grammar needs a token next it takes it across one line break |
| The next token cannot begin a declaration or statement: `+ c`, `.name`, `=> body`, `else` | Where a statement could end, the grammar asks whether the token after the line break could begin one, and goes on when it could not |
| Two or more line breaks between two tokens, as around a blank line | Nothing is taken across them |

So a line that begins with a name, a literal, `(`, `[` or `!` begins a
statement. One that begins with `-` continues the line before: a statement
that began with it would have no effect. `\` before a line break joins the
two lines whatever the next one begins with (LEX-26): the lexer makes the
`\` and its line break one token, and the parser sees no line break there. A comment that holds a
line break counts as one (LEX-21), and a line that holds only a comment is
a line. A body's opening brace may follow its header across one line break.

An opening bracket touches what it applies to (LEX-27; owner decisions,
2026-11-14): the `(` of a call or a parameter list, the `[` of an index,
the `<` of generic parameters or arguments, the `{` of a cardinality. So
`f<T>(x)`, never `f <T>(x)` or `f<T> (x)`. The parser asks whether the two
tokens are neighbours in the lexer's list. A gap is reported and the
construct read all the same. On a later line `(x)` and `[i]` begin a
statement of their own, and in an expression a `<` apart from its name is a
comparison.

A `.` where an operand is due begins `.member`, the member of the enum
type its position expects (TYPE-7): `side == .buy`, `/{zero: .error}`.
After an operand a `.` reaches into it, on the same line or the next, so
no statement begins with `.member`. Which enum it names is the analyser's
to say.

A reserved word cannot name a parameter, local, function or type. It can
name a member or label an argument (LEX-9), as in `quote.date`, a field
called `list`, `outcome.error` or `order.if`.

`Type` is contextual (LEX-10). Both `fn value(Type: i64) -> i64 => Type`
and `struct Type { count: i64 }` parse. The analyser allows the value
parameter but rejects the struct name. TYPE-18 reserves `Type` for the
descriptor type in type declarations and type parameters.

## Generic arguments or comparison

In an expression, `<` after a name can open generic arguments or compare
values. In `route(13, action: same<i64>)`, the parser reads `same<i64>`
as a `FunctionReference` (FN-17d). No call follows the generic arguments
and the closing `>` has no right operand for a comparison.

When a constructor and comparisons both parse, the parser keeps both
readings for the analyser to resolve by name (GEN-14, #1446).

- The constructor reading requires attached angle and call delimiters
  (LEX-27). The comparison reading requires expressions over the same
  tokens. A single possible reading stands on its own, as in
  `Box<i64>(value: 7)` or `a < b > (c)`.
- For `f(a<b,c>(d))`, the lossless tree marks the generic reading
  with `UndecidedConstructor`. The parser retains the comparison
  trial across rollback and supplies both roots at the enclosing call.
  The comparison gives `f` two arguments. Pending operators join the
  fork according to EXPR-1.
- The analyser resolves the name once. A generic type, function or
  operator selects the application (GEN-8). Other ordinary bindings
  select comparisons. An invalid generic application keeps its
  diagnostic without fallback (GEN-14).
- The first `>` closes an argument list (GEN-14c). For each `>` that
  could close it, the tokens tell which names in it compare: those whose
  attached `<` has no `>` of its own before that one. The list is read
  once with these names comparing, and the first `>` that leaves it whole
  is taken: `flagged<limit<3>()` has the argument `limit<3`
  (`grammar/closers.rs`). The number of names has no limit. The
  tokens that probes read for one `>` in lists of more than 32 `<` have
  one, so that a long list of attached comparisons takes no quadratic
  time and stays within the analyser's allowance for overlapping choices.
- A list that no call directly follows is read by trial first, with each
  attached `<` in it taken for an opening one. This keeps the report of a
  call's `(` that stands apart (LEX-27).
- The formatter runs without the analyser, so it keeps the
  author's spacing inside an undecided node.

The language is exactly GEN-14; only the stage that applies it differs.

## A `return` before a label

`return case default:` returns `case` and begins the default (CTRL-6). The
parser takes that reading. It also keeps the label `case default:`, which
`case` would begin had the `return` no value, beside the readings of GEN-14
(`Parse::comparisons`). `with_return_ended` puts that label in the tree
without parsing again. The analyser asks for it to warn. The label can nest
deeper than the one it replaces, as `case(2)` is a call in `case case(2):`.
It is kept only where the tree with it is within `Limits::tree_depth`.

## A type or a constant

For a bare name like `T` in `Box<T>`, the parser tries a type first.
The analyser decides whether `T` names a type or a constant. In
`list<T, N>` the parser reads `T` as the element type and `N` as a size
expression.

## A slice or a qualified name

`xs[a:b:c]` is a `SliceExpr`, beside `IndexExpr` (EXPR-35). In brackets
`a::b` is also how a name of a module is written (UNIT-2):

- Where `a` is an import alias and a name stands on each side, `a::b` is
  the name. Aliases stand at the head of the file, so the parser knows
  them. A documentation example is given those of its file (SDOC-9).
- Anywhere else directly in the brackets the `::` is the slice's, also
  between angle brackets that then compare: `xs[a<b::c>(d)]` is the slice
  from `a<b` on.
- No `::` is the slice's where the brackets cannot go on yet, before the
  `{` of a condition, the `(` of a run's target or the body of a function,
  nor after the name of a type that another name follows.
- Nor is one in the step, after a `::` or a second `:`, since a slice has
  no fourth part. `xs[::a::b]` steps by the name `a::b`, and the analyser
  rejects an `a` that is no alias (`alias.unknown`, #3212).
- An alias that a parameter or a local hides is still read as the alias,
  and the analyser rejects it (`alias.unknown`). `xs[a: :b]` is the slice
  whatever `a` is (#2936).

A slice is no place: `xs[1:3] = ys` is reported at the first colon, and
the statement becomes an `Error` node.

## Value types

The grammar's `value_type` is parsed as `type`. Which types are value types
is the analyser's to check: the types chapter places that rejection under
TYPE-12 and TYPE-14.

## Limits

| Limit | Default | Option | Bounds |
| --- | --- | --- | --- |
| Nesting of expressions, types, blocks and constraints | 100 | `--nesting-limit` | The parser's own call depth |
| Depth of the tree | 500 | `--tree-depth-limit` | The call depth of anything that walks the tree, and of freeing it |

Past either limit the parser reports `syntax.nesting_limit` and goes on.
The tree depth limit has an effective minimum of one. Even at zero the
parser builds the root. An `else if` ladder and a chain such as
`a + b + ...` count only towards tree depth. The language sets no limit.
These are the compiler's and the caller sets them (`hgl_parser::Limits`):
configurable, starting from these defaults (owner decision, 2026-11-14).

Each level costs stack. In an unoptimised build the parser uses about
1.5 KiB for a level of nesting and 0.4 KiB for a level of tree depth, and
`Limits::stack_size` allows ten times that. The analyser reads the tree
the same way and uses more: about 12 KiB for a level of nesting and 6 KiB
for a level of tree depth, a chain of binary operators costing none since
it is read in a loop; `hgl_analyser::stack_size` allows near three times
that. `hgl` runs a command on a thread with the larger of the stacks its
stages ask for, so raising a limit needs nothing else, and each stage is
tested to fit what it asks for at the default limits.
