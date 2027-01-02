# Formatter

`hgl format` writes a source file in the one layout of HGL. There are no style options. The line width is the only setting.

## What it does to a program

Two functions of `examples/trading-desk/desk.hgl`, as they are:

```hgl
/** The book after an order: worked in place of any order before it, or refused. */
export const fn ordered(book: Book, order: Order, mid: i64, limits: Limits) -> Book {
    let outcome = checked(order, mid, book.position, limits)
    if is_err(outcome) {
        return Book(position: book.position, cash: book.cash, working: book.working, last: book.last,
                    status: book.status, refusal: format("#{} {}", order.id, outcome.error.code))
    }
    return Book(position: book.position, cash: book.cash, working: order, last: order.id,
                status: .working, refusal: book.refusal)
}

/** The line of a book at a quote, with what happened since the book before, after the news `told` earlier in the cycle. */
const fn row_of(quote: Quote, average: f64, told: str, before: Book, book: Book) -> Row =>
    Row(quote: quote, average: average, position: book.position, pnl: book.cash + book.position * mid_of(quote),
        last: book.last, status: book.status, refusal: book.refusal, event: joined(told, news(before, book)))
```

The same, formatted:

```hgl
/** The book after an order: worked in place of any order before it, or refused. */
export const fn ordered(book: Book, order: Order, mid: i64, limits: Limits) -> Book {
    let outcome = checked(order, mid, book.position, limits)
    if is_err(outcome) {
        return Book(
            position: book.position,
            cash: book.cash,
            working: book.working,
            last: book.last,
            status: book.status,
            refusal: format("#{} {}", order.id, outcome.error.code),
        )
    }
    return Book(
        position: book.position,
        cash: book.cash,
        working: order,
        last: order.id,
        status: .working,
        refusal: book.refusal,
    )
}

/** The line of a book at a quote, with what happened since the book before, after the news `told` earlier in the cycle. */
const fn row_of(quote: Quote, average: f64, told: str, before: Book, book: Book) -> Row => Row(
    quote: quote,
    average: average,
    position: book.position,
    pnl: book.cash + book.position * mid_of(quote),
    last: book.last,
    status: book.status,
    refusal: book.refusal,
    event: joined(told, news(before, book)),
)
```

## Promises

1. **Same program.** The tokens stay the same and in the same order. The one exception is a comma after the last item of a list, which the layout adds. It changes no name, literal or operator, and it sorts nothing.
2. **Comments stay.** Each comment keeps its text and its place among the tokens. A documentation comment stays directly before its declaration (SDOC-1).
3. **Twice is once.** Formatting a formatted file changes nothing (SDOC-5).
4. **Any file that parses.** It needs no imports, no names and no types. A file with a syntax error is left as it is and reported.
5. **It checks itself.** Before it returns a text, the formatter parses it and compares it with the source: tokens, comments, tree. If they differ, the file is left as it is and the command reports a fault of the formatter.

## Style

It keeps the style most of the code already has. Where the code is mixed, the rule comes from [Black](https://black.readthedocs.io/en/stable/the_black_code_style/current_style.html), unless another form reads better in HGL. The counts are from 1,093 files of core, std, the examples and the tests (146,332 lines).

| Black | Here |
| --- | --- |
| Break at the outermost bracket first; the closing bracket on its own line, at the indentation of the line that opened it | followed |
| One item per line once broken, with a comma after the last | followed; a list of only names and literals is filled instead |
| First try the contents together on one indented line | followed for items without a label |
| A comma after the last item keeps the list broken | followed |
| An operator starts its line | followed |
| Two spaces before a comment at the end of a line | followed; comments on consecutive lines are also aligned where they fit |
| A long chain breaks at the loosest operator | followed |
| No aligned columns | not followed: tables of `eval` are aligned |
| A body always starts a new line | not followed: a one-statement body may stay on its line |
| Two blank lines between definitions | not followed: SDOC-5 says one; short ones may stand together |

## Layout rules

### Spaces

Indentation is four spaces. One space on both sides of a binary operator, `=`, `->` and `=>`; one after `,` and `:`. None inside `()`, `[]`, `<>`, or the braces of a literal, a setting, a pack or an import. One inside the braces of a one-line block, `struct`, `enum` or `errors`. None around `..<` or the `:` of a slice. A base has ` : `. An empty block is `{}`. The code has 1,139 pairs of neighbouring tokens and all but 62 are always spaced one way.

### Lists

A list stays on one line while it fits. This holds for arguments, parameters, settings, literals, enum members, error codes and properties. When it does not fit, there are three forms.

**Labelled items** (parameters, `name: value`, `key: value`), or any item that is itself a call or a list and does not fit with the others on one line: one per line, comma after the last.

**Two or more bare items** that fit on one indented line stay there, without a comma.

**Names and literals only**: filled, without a comma.

| One per line for all (Black) | Filled (chosen) |
| --- | --- |
| `"",`<br>`"bid",`<br>`"ask",`<br>`"average",`<br>`"position",` … | `"", "bid", "ask", "average", "position", …` |

The filled form is chosen because the names read as one row, as the heading they print.

```hgl
const fn heading() -> str => format(
    "{:<6} {:>9} {:>9} {:>9} {:>6} {:>11} {:>10}\n", "", "bid", "ask", "average", "position", "exposure", "order"
)
```

A comma after the last item keeps one item per line even where the list would fit. Remove the comma to join it. The commas of `{x,}` and `(x,)` are part of the value and do not count. The formatter adds no comma where the grammar has none, or where it would change the reading (GEN-14).

An only argument that is itself a long list, a call with several arguments, or a block shares the brackets. So does the one function with a block among other arguments. Black does this only in its preview style.

| Outermost first (Black) | Shared (chosen) |
| --- | --- |
| `eval intake(`<br>`    orders: [`<br>`        Order(…),`<br>`    ],`<br>`)` | `eval intake(orders: [`<br>`    Order(…),`<br>`])` |

The shared form is chosen because the items are what the reader looks for, and one bracket line and one level of indentation lead to them. Without it, 1,655 more lines change.

```hgl
eval intake(orders: [
    Order(id: "a1", instrument: "AAPL", quantity: 300, limit: 2.5),
    Order(id: "a2", instrument: "AAPL", quantity: 250, limit: 2.5),
    Order(id: "a3", instrument: "MSFT", quantity: 100, limit: 1.0),
    Order(id: "a4", instrument: "TSLA", quantity: 100, limit: 2.5),
])
```

### Signatures

A signature stays on one line while it fits, else its parameters break. If settings come before the parameters, the settings break first. Each `requires`, `expect` and `properties` stands on a line of its own, indented by four (SDOC-5). The body then starts a new line: `{` under the signature, `=>` under the clauses.

```hgl
const fn spread<T>(bid: T, ask: T) -> T
    requires T in {i64, f64}
    => ask - bid

const fn at<T>(values: list<T>, i: i64) -> T
    requires T in {i64, f64}
{
    if i < 0 { return values[0] }
    return values[i]
}
```

| `=>` after the clause (280 of 311 in the code) | `=>` on its own line (chosen) |
| --- | --- |
| `requires T in {i64, f64} => ask - bid` | `requires T in {i64, f64}`<br>`=> ask - bid` |

The chosen form shows where the condition ends and the value begins. It costs 156 changed lines. After `expect`, all 24 have it already.

With no clause, `{` and `=>` end the signature's line. The body follows on the same line, or on the next, indented by four. **A line break the author wrote after `=>` is kept** where the body fits on the line below it. One that does not fit there and ends in brackets may open them behind `=>`, as `row_of` above does. It does so only if all its lines then fit, and nothing in it takes several lines at any width, such as a list with a comma after the last item. Else it stays below `=>`, broken there. The body of an anonymous function follows the same rule. Joining every body that fits would change 1,606 more lines and give many lines near the full width.

### Blocks

A block with one statement may stay on one line: `if order == null { return book }`. **It stays on one line, or over three, as the author wrote it**, unless it does not fit. The code has both forms in every size (1,989 one-line `if` bodies up to 80 wide; 60 that would fit and are written over lines). Joining all would change 4,620 more lines.

`if` and `else` as a value stay on one line while they fit. If one arm takes several lines, all do. A longer chain of one-line arms is a ladder:

```hgl
if lots < 10 { return "small" }
else if lots < 100 { return "medium" }
else { return "large" }
```

| `} else {` on every arm | Ladder (chosen) |
| --- | --- |
| nine lines for three arms | three lines, with the conditions under one another |

The ladder is chosen because the arms can be compared at a glance, as in a table.

The labels of a `switch` are indented by four, each on a line of its own (CTRL-6). One simple statement stands beside its label, as 178 of 210 do now.

```hgl
switch side {
    case .buy: return 1
    case .sell: return -1
}
```

### Operators

A chain that does not fit breaks at its loosest operator, one operand a line. The operator starts the line.

```hgl
return open
    && order.quantity != 0
    && (order.quantity > 0 && ask <= order.limit || order.quantity < 0 && bid >= order.limit)
```

| Operator at the end | Operator first (chosen) |
| --- | --- |
| `return open &&`<br>`    order.quantity != 0 &&`<br>`    …` | `return open`<br>`    && order.quantity != 0`<br>`    && …` |

The operator is what ties the line to the one before, so it is read first. In constraints all 103 broken chains do this already. In tests, `==` ends its line 647 times and starts it 100 times; the rule changes 235 more lines than its opposite.

Where only the last operand takes several lines, and it is a block in brackets, the chain stays on the line, as arguments do:

```hgl
export fn fills_batch(count: i64?) -> bool => count != null && ({
    let lot_count = count
    lot_count >= 3
})
```

An expectation breaks after the call: `assert eval f(…)`, then `== […]` on its own line. If `==` follows a list that is broken already, it stands behind the closing bracket.

### Tables

An `eval` of traces compared with a trace is a table when it does not fit on one line, or when its argument list ends in a comma. It has a column for each position, aligned to the right, and the expected row stands under the inputs.

| Plain (Black) | Aligned (chosen) |
| --- | --- |
| `bid: [10, _, 12, 9],`<br>`size: [100, 200, _, 1000],`<br>`) == [1000, _, 3400, 12400]` | see below |

```hgl
assert eval total(
    bid:  [  10,   _,   12,     9],
    size: [ 100, 200,    _,  1000],
) ==      [1000,   _, 3400, 12400]
```

The aligned form is chosen because such a test is read by column: what goes in at a tick, and what comes out.

A test of `examples/rolling-average/rolling_average.hgl`, as it is and formatted:

```hgl
test each_sensor_warms_up_independently {
    assert eval sensor_average(
        name: ["hall", "lab", "hall", "lab"], reading: [2.0, 10.0, 4.0, 14.0],
    ) == [_, _, 3.0, 12.0]
}
```

```hgl
test each_sensor_warms_up_independently {
    assert eval sensor_average(
        name:    ["hall", "lab", "hall", "lab"],
        reading: [   2.0,  10.0,    4.0,  14.0],
    ) ==         [     _,     _,    3.0,  12.0]
}
```

**Every trace among the arguments must take part**, else nothing is aligned. A trace can take part when each of its cells is a name, a literal or `_`, and it has no comma after the last. There must be two rows of cells, one at least of three. An argument that is no trace, as `flag: true`, keeps its usual layout, and so does an expected value with larger cells. If the table is wider than the width, the usual layout is used.

```hgl
assert eval watched_market(
    order: [
        Order(id: "a1", instrument: "AAPL", quantity: 300, limit: 2.5),
        Order(id: "a2", instrument: "AAPL", quantity: 250, limit: 2.5),
        _,
    ],
    market: [2.0, _, 2.2],
) == [2.0, _, 2.2]
```

In the code 26 files align by hand, in two styles; after formatting 64 files have tables. The rule changes 58 lines fewer than no tables at all. Of 85 results aligned by hand, 18 no longer are.

Nothing else is aligned, except comments.

### Blank lines

One blank line between definitions; none between imports, and none between the statements of an application (SDOC-5). A blank line after an `inject` that ends in a comma stays: it ends the list (LEX-6). **Between two definitions that each take one line and have no documentation comment, the author's choice stays: none or one.** A group of short definitions is then read as a list:

```hgl
fn mean_half(value: f64) -> f64 => ewm_mean{alpha: 0.5}(value)
fn mean_span3(value: f64) -> f64 => ewm_mean{span: 3.0}(value)
fn mean_quarter(value: f64) -> f64 => ewm_mean{alpha: 0.25}(value)
fn mean_time(value: f64) -> f64 => ewm_mean{half_life: 2s}(value)
```

In core, std and the examples 828 such neighbours stand together and 332 are spaced. Elsewhere a blank line of the author is kept, at most one. None after an opening bracket or before a closing one. About 4,600 of the 17,000 added lines are blank.

### Comments

A comment on its own line stays before the token it precedes, at that token's indentation. A comment at the end of a line follows after two spaces. Comments on consecutive lines of the same indentation are aligned where the whole group fits. If alignment would take any line past the width, each comment in the group follows after two spaces. A comment never makes its line break, and it is never wrapped.

```hgl
state sum: i64 = 0   # over the day
state seen: i64 = 0  # quotes
```

A block or documentation comment moves with its first line. Its text does not change.

### What is left as written

- **Text blocks.** The lines move together with the closing `"""`, so the value is the same (LEX-25).
- **A statement after `# expect-error`.** The annotation names the next line (TST-12). The lines of that statement are only indented. A declaration keeps its header, and its block is formatted.
- **The item after `# format: off`.** For the rare layout that carries meaning. It holds for one statement, member or declaration.
- **Literals.** `1_000_000` keeps its spelling (UNIT-13).
- **Line endings and the byte order mark** (LEX-15, LEX-16). An added line break takes the form of the first in the file.

A `\` at the end of a line is removed.

## How lines break

The formatter turns the tree into a document in the way of Wadler and Prettier: texts, line breaks that may become spaces, indentation, and groups. A group is printed flat if it fits in the rest of the line, else its line breaks are taken. The outer group is decided first. This gives "outermost bracket first" with no special case, and each token is placed once.

Some constructs have several good forms (an expectation, an `if`, a body after `=>`). They are an ordered list of alternatives: the first whose lines all fit is used, else the last. Two things keep the time from doubling with each level of nesting: the document of a node is built once, and the choice for a node at a given column, indentation and remainder is remembered. In the prototype, 45 nested `if` values took 64 seconds without the first and 0.01 with it; a function of nested guards did not end in two minutes without the second.

A comma that one pass adds can lead the next to another alternative. So the formatter runs again on its own result until nothing changes. At width 120 the first pass is final for all 1,093 files. At width 40, 17 need a second.

A name, a string or a comment that is too long stays too long. It is not a fault and not reported. A line indented past `width - 40` may use 40 columns. Without this, deep nesting breaks every operand and still does not fit.

## The command

```text
hgl format [PATH...] [--check] [--width COLUMNS]
hgl format --stdin [--name PATH]
```

With no `PATH`, it formats the `source` and `tests` directories of `hgl.toml`, found as `hgl check` finds it. The width is that of the nearest `hgl.toml` at or above each file. A directory is searched for `.hgl` files. A changed file is replaced as a whole, and its name is printed.

| | Exit 0 | Exit 1 | Exit 2 |
| --- | --- | --- | --- |
| `hgl format` | every file has the layout now | a file has a syntax error; the others were formatted | a file could not be read or written, or the self-check failed |
| `hgl format --check` | every file has the layout | a file would change, or has a syntax error; nothing is written | as above |

`--check` prints one line per file and a count, for CI:

```text
would change: src/desk.hgl
1 file would change, 24 have the layout
```

`--stdin` reads one file and writes the result to standard output. On a syntax error it writes no text, reports the error and exits with 1, so an editor keeps its buffer. `--name` gives the path for messages and finds `hgl.toml`.

The width is set in `hgl.toml`:

```toml
[format]
width = 120
```

A width is a whole number from 40 to 400. Any other value is an error at that key. `hgl_manifest` reads the table, as it reads `[library]`; the command passes the number on. A compiler from before this table warns of an unknown key and goes on (LIB-6). `--width` replaces the setting for one run.

A later style option is a field of `Options` and a key of `[format]`. The layout reads both from one place, so nothing here rules one out.

## The editor

The plugin's own formatter indents, trims lines and keeps blank lines. It needs no program, so it stays for Enter and for incomplete code. "Reformat file" runs `hgl format --stdin` when the project has a compiler with it, and replaces the text only on exit 0. A selection is formatted as whole items. Until then the two agree on indentation, except for aligned rows, which the plugin leaves alone.

## The crate

`hgl_format` turns a source file into its layout. It is a stage beside the analyser, not after it.

```rust
pub struct Options { pub width: usize }
pub enum Outcome {
    Unchanged,
    Changed(String),
    /// The text does not parse; the diagnostics say where.
    Rejected,
}
/// Formats `file`. `Err` is a fault of the formatter: the result did not pass its own check.
pub fn format(sources: &SourceMap, file: FileId, options: Options, limits: Limits, diagnostics: &mut Diagnostics)
    -> Result<Outcome, Fault>;
```

It reads no file and knows no path, manifest or command. It depends on `hgl_source`, `hgl_diagnostics`, `hgl_lexer` and `hgl_parser`, and on nothing else of the workspace. `format_dependencies` of `hgl_source_checks` reads the `[dependencies]` of its `Cargo.toml` and of each workspace crate it reaches. It fails if the first is not exactly these four, or if the analyser or a crate that uses it is reached. `hgl_cli` is its only user.

Modules: `source` (tokens with their comments, blank lines and line breaks), `tokens` (the spaces between them), `document` and its `printer`, `layout` (a rule for each kind of node, with `lists`, `declarations`, `blocks` and `operators`), `check` (the comparison). `layout/tables` comes with the tables.

## What the parser must give

The four crates are enough: the prototype uses no other. These are the gaps it had to work round.

| Gap | Where | Consequence | Wanted |
| --- | --- | --- | --- |
| The byte order mark is not in the tree | `SourceFile` strips it; the head of `hgl_parser::tree` says the text is the source exactly | the formatter puts it back | correct the sentence |
| A comment belongs to no item | only a documentation comment is attached (`event.rs`, `trivia_before_node`); others are children of whatever node is open | the formatter attaches comments to tokens itself | nothing; it is the formatter's job |
| Whether a list allows a last comma is not in the tree | `parser.list(…, false, …)` for `ConstraintCall`, `angle_list(…, false, …)` for the type lists of `items.rs` | the formatter cannot see it | `allows_last_comma(SyntaxKind) -> bool` beside the grammar, tested against it: done |
| `UndecidedConstructor` | the comparison reading of GEN-14 has no place for a comma | no comma is added there | nothing |
| Words such as `case`, `default`, `const`, `native`, `feed` are `Ident` | `SyntaxKind` | rules select on the node, never on the word | nothing |
| `Parse` does not say whether there was an error | errors are only in `Diagnostics` | the caller counts errors | `Parse::has_errors()`: done |

## Tests

1. **Corpus.** Every `.hgl` file of core, std, the examples and the fixtures is formatted. The test compares the tokens without whitespace, the comments with their place, and `outline`, up to the added commas. It formats again and expects no change. It runs at widths 40, 80 and 120.
2. **Examples of each rule.** A pair of files, before and after, for each section above.
3. **Meaning.** The formatted core and std pass `hgl check` with the same diagnostics.
4. **Damage.** Drop, swap or move one token or comment: the comparison must see it.
5. **Hard shapes.** Nesting to the parser's limit (100 levels) of each kind with alternatives ends within a second.
6. **Command.** Exit codes, `--check` writes nothing, `--stdin` with a syntax error, the width from `hgl.toml`.

Some fixtures test the layout itself (line breaks, the byte order mark), and many Rust tests name a line of a fixture. The fixtures are therefore not formatted in the repository. Core, std and the examples are, and CI runs `hgl format --check` on them.

A change that formats a whole folder is a pull request of its own. Its commit goes into `.git-blame-ignore-revs`, which `git config blame.ignoreRevsFile .git-blame-ignore-revs` makes `git blame` look past. A commit that also changes code never goes in.
