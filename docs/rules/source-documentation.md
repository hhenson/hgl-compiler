# Source documentation

`source-documentation.md`

## SDOC-1

parser: done

- A documentation comment attaches to the declaration after it; repeated or unattached ones rejected. An unclosed comment gets only the lexer error (LEX-2).
- Native properties follow the attachment rules for struct fields, and the documentation model carries their own sections
- A code in a module's `errors` block (ERR-16) takes the comment before it
- A mesh takes a comment on its declaration (MESH-1).
- An interface, an adaptor and a native adaptor (SVC-2, SVC-10, SVC-30) take the comment before them
- A dispatch takes the comment before it (`examples.documented_choice`, GEN-39a).
- A comment before an `application` line documents the file (UNIT-14, TST-19). Repeated comments are diagnosed at the earlier comment.

docs: done

- With `--private` (SDOC-10, ERR-16), `hgl doc` publishes each code of a module's or application's `errors` block with its attached comment in JSON (`errorCodes`) and HTML (#1301). `docs/documentation.md` gives the model's `schemaVersion`

## SDOC-2

docs: done

- Documentation text: delimiters, indentation, line breaks

## SDOC-3

parser: done

- Requirement keys keep clock and offset colons (LEX-11, LEX-12). Markdown reference definitions remain prose (SDOC-7).
- A fence opening outside the section's four-space margin starts unheaded prose. The parser keeps its body and closing line with that prose (#2302).
- An outdented fence that ends `Examples:` emits the local warning `doc.example_indent` at its `hgl` opener and at each later one, until a heading or prose at the margin (#2233, #2373, #3701).

analyser: done

- A mesh accepts its key and written options in `Args:`.
- A key of an `Args:` or a `Type Args:` section, a name and a `:` four spaces in once SDOC-2's common indentation is removed, names a parameter or a generic parameter of what the comment documents; a declaration with none has none to name (`doc.unknown_key`). This includes an individual error code's attached documentation and an application's (SDOC-1)
- A struct has no `Args:` keys. Fields have their own comments. `Requires:` matches the written requirement and `Properties:` matches operator property names (GEN-9).

docs: done

- Recognized headings, including `Options:`, `Rules:` and `Status:`, in JSON and HTML
- Authored headings with an indented body keep their headings in HTML and remain unrecognized in JSON, including when the body starts after a blank line. A heading starts a root Markdown paragraph, so list items, block quotes and paragraph continuations remain prose
- `Args:` and `Type Args:` descriptions remove their common continuation indent for Markdown while preserving relative indentation
- Repeated `Args:` and `Type Args:` sections keep separate JSON entries and ordered prose. HTML combines their descriptions in one row per parameter (#3483).
- An entry the HTML tables have no row for, such as the `path` of a service (SVC-3) or a key in an application's comment, is listed under its key before the section's prose, with its fences as examples. A link reference definition holds for the whole section, its table rows included, and the first of two in source order wins (SDOC-7, #4484)
- Fenced Markdown preserves literal text in headings and entries
- JSON includes requirement and property entries. HTML lists them before the section prose, including its displayed examples.

## SDOC-4

docs: done

- Projects written signatures, reference sites, interface annotations and attached comments from the analysed declarations
- JSON and HTML keep interfaces, candidates and members distinct, with their own signatures, comments and source parts
- The JSON path neither splits signatures into display parts (#1521) nor classifies the name sites of a header (#2004); HTML does both
- HTML signatures include block initializers of constants and fields
- HTML parameter tables show argument modes and pack marks
- HTML shows a candidate's implementing module and lists its contribution on that module's page; the full article stays with the owning operator
- Module contents link to declaration articles; signatures link visible names in their source scope
- Signature binding sites and their scoped uses stay plain. Initializers, loop domains and references after loops and pack comprehensions can link to outer declarations (UNIT-10, UNIT-12, #3483).
- A formal that shadows an import alias in a comment leaves the alias available in its own type and the result type. A parameter hides an outer name in `requires` and `expect`, and not in a parameter's type or the result type. No parameter is in scope in a default, which rejects if it names one (UNIT-7), except the function parameter whose declared law a predicate reads, `associative(f)` (GEN-18); that name stays plain (#4484). Both pages of an external candidate use the same resolved signature sites (#3483).
- Missing argument tables precede authored sections while introductory prose and explicit table sections keep their order
- A modifier links to nothing, as the `const` of `requires bump(const T)` (GEN-16g), also where the module declares its word as a name (LEX-10)
- A declaration's `expect` lines stay in its HTML signature, where `expect` links to nothing, and the JSON model lists them as `expects` (`schemaVersion: 3`, FN-20)

## SDOC-5

formatter: partial

- [The design](../design/formatter.md) is followed: lines are broken to the width and joined, lists, signatures, blocks and chains of operators have their forms, each clause has a line of its own, and a comma is added after the last item of a list that is broken
- No comma is added to a list of names and literals that fills its lines, to bare items that share one line below the bracket, to an only item that shares the brackets, where the grammar has none (the arguments of a constraint call), or where it would decide the reading (GEN-14)
- A blank line between two statements of an application goes only where both are statements that an application may have. Elsewhere it may be what ends the first (LEX-5). One below an `inject` that ends in a comma stays: it ends the list (LEX-6)
- Two definitions of one line each, with no documentation comment, keep the author's choice of a blank line or none, as the design says; hgl_spec#704 brings that case into SDOC-5
- A comment that ends a block or a list is indented with what the block or list holds, and not with the closing bracket after it
- A statement with an `# expect-error` above or in it keeps its lines, so that the annotation names the same tokens. A blank line below one stays, and a file that ends in one gets no line break added (TST-12)
- The item below `# format: off` stays as written
- A `\` at the end of a line goes (LEX-26). The lines of a text block move together (LEX-25)
- The corpus test covers core, the examples, the documents and the fixtures. std is in a repository of its own: the test `std_keeps_its_program_at_each_width` formats the copy in `crates/hgl_format/tests/std.source.inc`, which names its commit, at the same widths (#4690)
- An `eval` of traces compared with a trace is a table with aligned columns where it takes more than one line, each cell is a name, a literal or `_`, and it fits the width. Other columns aligned by hand are not kept (#4658)
- `width` under `[format]` in the nearest `hgl.toml` sets the width, and with no path `hgl format` takes the project's `source` and `tests`. The examples are kept in the layout by the step `check-examples-layout` and the test `the_examples_have_the_layout` (#4659)
- Left: the generic arguments of a type are not broken

## SDOC-6

analyser: done

- Runnable documentation examples enter the analysed program as tests only. They leave application emission, execution, overload resolution and provider selection unaffected.
- `build`, `run` and `emit` read them only to check rejection cases, and a parser error in one rejects neither (driver, #1940).

## SDOC-7

parser: done

- Fenced Markdown protects literal headings and keys after normalization

docs: done

- The JSON model carries Markdown text, preserving fenced blocks
- A fence inside the opening list stays in its list item, including after a blank line. Authored headings remove their section margin for both HTML and JSON examples (#3483).
- HTML renders CommonMark tables and displays authored HTML as text
- HTML shows Markdown link and image destinations as text, with navigation on HTTP and HTTPS link labels
- HTML places section titles and Markdown headings beneath their containing module, part or declaration
- Inline and fenced formulas and Mermaid fences render with local assets, with source text remaining visible on rendering failure

## SDOC-8

docs: done

- HTML links a code span found in its comment's scope to the named declaration, when present in the site
- A code span stays plain code when a parameter of the documented declaration hides its name or import qualifier (UNIT-10, UNIT-12).
- A longer visible module path without the named subject leaves a shorter path available for a field or member link. An FN-4 pair occupies its name and prevents that fallback (#3483).
- A named test's comment and its declarations' comments link to names in that test's scope, including fields reached through their owner (TST-1, #2302).
- Declaration links use the declared name, with a suffix for repeated names. Module filenames use the module name, including when the name needs a shorter filename.
- A code span naming an FN-4 pair links to each visible declaration, including through selective imports and aliases.

## SDOC-9

parser: done

- An `hgl` fence in Examples is parsed as a named test at its source location
- An outdented `hgl` fence after `Examples:` is shown only, including a fence in a Markdown quote (#2302)

analyser: done

- Example tests use the containing module's ordinary named-test scope

runner: done

- Runnable examples are listed, selected and run through the named-test path on the hgraph target
- Examples are checked and run when their module's source is given (TST-14).

hgl-rust: partial

- An example is written and run as a named test, core's own among them where its source is given (#5299).
- Left: an example that needs a form the target does not write is not run, and says which form and where.

docs: done

- Documentation views supply the written HGL fences and classify them as runnable or shown
- The JSON model and HTML mark runnable and shown HGL fences

## SDOC-10

docs: done

- Default output documents the exported interface. Private declarations and tests are opt-in, including an application's candidates for exported operators (UNIT-3, UNIT-14).
- Offline search lists a named test's standalone candidates by test-qualified name with `--private`. Nested candidates share the operator's result.
