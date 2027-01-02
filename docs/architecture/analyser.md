# Analyser

The first stage that reads a program whole: every file of every module at
once, because its answers cross files. One module, the builder, reads the
parser's tree and makes the [body tree](#body-tree); every pass reads that.
The stage gives the *analysed program*: the modules, what each declares, what each
import names, what each name used in it is bound to, and what each type
written in it means.

It is built in passes:

| Pass | What it settles | Rules | State |
| --- | --- | --- | --- |
| Modules | Files grouped into modules and parts by their `module` lines, and an application's file, headed `application name`, into a unit of its own | UNIT-1, UNIT-14 | done |
| Declarations | Module declarations, shared test contexts and named tests; private declarations and candidates within each named test; duplicate bindings | UNIT-5, UNIT-12, FN-4, TST-1, TST-2, NATIVE-2 | done |
| Imports | The module and the declarations each `use` names; cycles; the operator of each candidate, `impl fn` or `impl const fn`, native or not | UNIT-2, UNIT-3, GEN-4 | done |
| Error codes | Each module's `errors` block: its registry, the codes it accepts (its own, the catalogue's execution codes and those of the modules it imports), and what the block may not hold | ERR-16, FN-20 | done |
| Resolution | Every name in a signature, body, type and constraint, to the one binding in scope; a binding that takes a name already there; undecided generic applications | UNIT-5, UNIT-6, UNIT-7, UNIT-10, UNIT-12, FN-14, GEN-1, GEN-14, TST-2 | done |
| Forms | What the grammar admits of a declaration and a rule does not: a pack with a default, const, or before a fixed parameter; a named pack of no type pack; the hooks of a native implementation | FN-8, NATIVE-3 | done |
| Written types | What each written type means; each declaration's signature or fields; what a type may be made of | UNIT-4, UNIT-8, TYPE-10, TYPE-11, TYPE-12, TYPE-14, GEN-2, GEN-13 | done |
| Declared types | Struct parents and fields; structs that hold themselves; enum numbering | TYPE-3, TYPE-4, TYPE-6, TYPE-7 | done |
| Generic kinds | Whether a plain generic parameter is a type or a value; each generic argument against its parameter's kind | GEN-13, GEN-14 | done |
| Signatures | What a callable's signature must hold once its types are read: a generic value parameter's default, and each constant its `requires` compares one with, is of its type; an option's name is one kind across an operator's candidates. Each `requires` clause is read into a typed tree, `Module::requires`, which no pass reads yet | GEN-13, GEN-6, GEN-3 | done |
| Documentation | Checks structured keys against parameters, generic parameters, the written requirement and operator property names. Fields use their own comments. | SDOC-3, SDOC-6 | done |
| Value expressions | Types of expressions in value and temporal function bodies and in constant initializers; typed bodies record expression categories and which calls lift in composition | EXPR-2, EXPR-3, EXPR-5, EXPR-7, EXPR-9, NUM-1, FN-3, FN-4, FN-6, FN-7, TYPE-5, TYPE-7, TYPE-14, ERR-6 | in part: see "Value expressions" below |
| Phases | Composition and runtime classification, temporal shape checks | FN-2 | FN-2 done: each temporal body is classified a graph or a node, and a node's body is held to its shape. What each admits: see "Temporal bodies" below |
| Generics and operators | Generic resolution, `requires`, candidate selection | GEN-5, GEN-7, GEN-16 | in part: see "Symbols" and "Requirements" below |
| Constant cycles | A constant whose value depends on itself, directly or through what working it out reads. The check reads the program after typing | UNIT-13 | done: see "Constants" below |
| Recursive graphs | A graph that always calls itself, directly or through other graphs: `cycles::graphs`. It reads the calls each typed body wires whatever its ordinary values are, each in the view of its declaration (TST-1), and reports each set of graphs once. A round some ordinary value decides is accepted | FN-3 | done |
| Expected calls | A call whose compile-time constants make an `expect` line of its callee false, in the bodies as declared and in each instance: `expected_calls`. It reads the program after typing | FN-20, GEN-7 | in part: a condition the constant reader does not run is left to the program as it runs |
| Tests and eval | Test blocks, `assert`, eval targets and traces | TST-3, TST-4, TST-5, TST-7, TST-8 | done: see "Eval" below. Running a test is the runner's |

The modules up to Resolution are the crate `hgl_program`; the rest is `hgl_analyser`, which runs them all.
Its modules sit in layers, and a checked table holds the dependencies that run against them: [Analyser layers](analyser-layers.md).
The entry points and the order of the passes are in `crates/hgl_analyser/src/pipeline.rs`.

`hgl check` says what it checked: modules, declarations, imports, names,
written types and the bodies of value functions, nodes, sources, graphs
and tests; it runs no test.

`hgl check --json ROOT...`, or `--format json`, writes one JSON object to stdout. Version 1 has
`version: 1` and a source-ordered `diagnostics` array. Each entry carries
`severity` (error or warning), `category`, `code`, `catalogued` (`false`
for a code of the compiler's own), `message`,
`primary`, nullable `rule`, `notes` and `related`. A location has `file`
and half-open `start` and `end` positions. Both `line` and UTF-16
`character` are zero-based, measured after any leading BOM. A related entry
has `location` and `message`. Each entry also has `expected` and `case`:
an error a rejection case's `# expect-error` annotation met is `expected:
true`, with `case` the identity of that case (`module.path::name` for a
test, `file:line words` otherwise; TST-13, TST-15), and rejects nothing;
any other entry is `expected: false` and `case: null`. Expected entries
are in the one source order with the others; at one place the others come
first. Both fields are for the IDE plugin (hgl_jetbrains_plugin#256), which
does not read them yet: their names are stable. File names follow the input paths, relative to
the working directory when supplied that way. Bundled core uses its compiler
display names. A clean report has an empty array. Warnings and expected errors exit 0,
source errors exit 1, and invocation or I/O failures exit 2 with a message on stderr.
`--modules` is a text listing and conflicts with `--json` and `--format`.

## Body tree

Before the passes, `body` builds the body tree of the
[design](../design/body-tree.md) (#1254). The layers are:

| Layer | Reads | Gives |
| --- | --- | --- |
| Builder (`body::build`) | The parser's trees and mapped documentation fences: the analyser's one reader of `rowan` | The frozen `BodyStore`: a file header per file, and per source owner a descriptor, roots by slot and untyped core terms, with an origin for every syntax node |
| Passes, from assembly to typing and instance requests | The store | Lexical facts by owner and term, then typed HIR |
| Written views (`written`) | The store and typed construction sites | Spans and classified names for `hgl_doc` and the driver |

What a reader may ask:

- **A term**: its variant, its head and the roles and modes of its edges.
  This is how a reader selects what to do.
- **An origin**: its span, its written node count (the reading allowance,
  EXPR-5), what it wraps and its enclosing scope; and its `WrittenForm`,
  only for a rule that judges how something is written (EXPR-1, GEN-14,
  TYPE-18 and the like), cited there.
- **A token**: its text and span, for a name or a report, and what kind of
  word it is through `TokenSite`'s own predicates.

A lexical fact (a binding, a GEN-14 decision, a written type's meaning, a
call's selection) is keyed by `TermKey`, an owner and a term, so every use
of the term finds it. What concerns one written occurrence is keyed by
`Site`, an owner and an origin. Typed HIR carries a location and neither
key; the few readers that go back from it to the store are listed in the
design under [What still joins by location](../design/body-tree.md#source-identity-lifetime-and-diagnostics),
with what removes each.

`boundary` checks this for every Rust file outside the builder,
tests included, and `hgl_doc/src`: none names a parser or `rowan` type, or
looks an exact span up. It has three tables of exact counts for each file:
`WRITTEN_FORMS` (reads of a written form), `TOKEN_READS` (uses of a token
predicate) and `SOURCE_READS` (joins from typed HIR by location). A file
with no row has zero, so a new file is checked with no list edited. A count
that moves changes its row in the same change. No file of either `src`
outside the builder reads a lexical table directly, with two kinds of
exception: `TABLE_READERS` exempts whole files, and the test
`only_the_builder_reads_the_syntax_tree` allows named tables to the files
that provide them, such as `lookup.rs`.

For UNIT-11 the driver, the analyser's tests and those of the stages after
it share a process-local `Arc<CoreBase>` (#3221), which `core_base` of
`hgl_analyser` makes (#4675). It holds bundled source and green parses
under the default limits. Any front-end report disables it. Explicit core
bypasses it. Each attachment creates fresh syntax roots.

User file IDs start at zero. Supplied IDs start at `1 << 31` in
`CORE_FILES` order, so diagnostics still sort user files first. Typed and
lowered dumps write the first supplied file as `s0`. At analysis entry,
the builder and verifier see supplied files first, keeping their header
indices and owner IDs fixed across programs. The caller's order stays
intact.

Each unchanged bundled input keeps its unbound header and owner bodies
after the first build. With the same file ID, header index and starting
owner ID, the builder copies the header and shares the immutable owners.
A different position or changed input takes the ordinary build path.
GEN-14 selection and TST-13 restoration copy affected owners into the
current program.

The first complete, unchanged bundle resolves in isolation through FN-2
classification. A report, an import or a second module disables reuse.
A `Kept` holds the selected GEN-14 owners and the frozen declaration
scope, name bindings, decisions and phases. Its caller owns it. The
driver owns one for each program it reads (`Parsed::kept`), which that
program's rejection cases and replacement reads share. The test helpers that
analyse many programs each hold theirs in a static, for all the programs of
the test target. `analyse` uses a new one for each call. Assembly still runs
on every input. A changed attachment, restored core item or colliding core module
takes the ordinary path. A user-only TST-13 restoration can reuse the same
scope. Each program copies the tables, adjusting core's module index in
both forms of name bindings and GEN-4 operator references.

The import graph, ERR-16 registries, type reading, phase checks, members,
candidate contracts, typed bodies, warnings and instances remain local to
each program. This keeps user candidates and inherited structures visible
to every type-dependent check.
The [design](../design/checked-once.md) for sharing typed bodies and
instances too waits for sign-off (#4678). So does the
[design](../design/compiled-modules.md) for writing an analysed module to a
file and reading it back (#132).

Debug builds check each user file and all cross-file invariants on each
build. The first check of each supplied file records its local verification
counts. Reuse requires the same source, tree, GEN-14 alternatives, flags
and omissions, with no examples or supplied configuration.
The verifier checks that each node has
one origin of its span, form and descendant count, and each owner's site
index gives the outermost node of an exact span. The hidden
`hgl dump-body-tree ROOT...` prints the tree, and
`hgl dump-typed-bodies ROOT...` prints the typed program for comparing two
revisions.

`Program` holds the frozen `Arc<BodyStore>` throughout analysis and
later instance requests, and no parser root, so it can move between
threads (#1653). Assembly and declaration read headers and owner
descriptors. Resolution publishes bindings and GEN-14 decisions. The
public `Module::uses` and `Module::decisions` preserve output order.

`body::walk` follows core edges, visiting each term once. It tracks what
a lambda holds and returns written nodes in source order.
Classification records which declarations are sources
(`Module::is_source`). The type reader scans each owner's roots for
written types, constructions and instantiations. `walk::Parents` records
the root slot or parent edge that reaches each term. Origins supply the
form, tokens, name (`walk::name`) and text (`walk::text`) of a written
use. `constant_terms` identifies written constant operands, type inputs
and generic defaults for the constant and declaration readers. The
constant reader takes an owner and a use and asks typing for a cold
`type(e)` (`values::query_type_of`). `Program` keeps the source site of
each deferred query.

The documentation stage and RUN-6 replacement read `written(&Program)`
on a declaration, test, module file or store statement. It returns spans
and classified names. `written_unclassified` gives a declaration's or test's view
without the names, for the JSON model, which shows no signature (#2004).
For declarations and tests, `written_slice` reads the source
with SDOC-9's mapped spelling, including synthetic example headers and
helpers. SDOC-4 keeps the written scope of an anonymous function even
when GEN-14 selects a shorter arrow for resolution. Qualified names
retain both the display span and the spans to concatenate for lookup.
For EXPR-9 braced pairs the same spelling can name a TYPE-5 field or
read a dictionary key. The view checks typed construction spans in the
declaration's constants and defaults to identify field labels.

## Resolution

Scopes nest as the source does: a declaration (its generic parameters and
parameters), each block, the pattern of a `for`, an anonymous function. A
name is looked up innermost first, then among the imports of its file,
then among its module's declarations (UNIT-10). A binding that would take
a name any of those has is rejected (UNIT-12), and the first keeps it.

A `switch` case has no scope of its own (UNIT-12): what a case declares
is declared in the block the `switch` stands in, so two cases may not
declare one name.

What the pass decides beyond finding a name:

| Subject | Rule | What is done |
| --- | --- | --- |
| A local used before its statement | UNIT-6 | Rejected. A module declaration may be used before it is written |
| A default | UNIT-7 | Reads no parameter of its declaration and no field of its struct, written by it or inherited from a parent |
| An anonymous function | FN-14 | Uses parameters, generic parameters, `let` locals and iteration bindings of what is around it; a `var`, `state`, `cache` or injected capability is rejected |
| A test helper used outside the tests | TST-2 | Rejected. A test and a helper see the helpers |
| `alias::name` | UNIT-2 | The alias is one of its file; the name a public declaration of that module |
| `name<...>(...)` that reads two ways | GEN-14 | A generic type, function or operator selects the application. Other ordinary bindings select comparisons. Later passes see only the chosen subtree. |
| A generic type before a comparison's `<` | GEN-14 | Rejected: an application its arguments do not complete |
| `inject` | TIME-8 | Names one of the capabilities. Any other name is rejected |

What a name *is* does not matter to this pass: a type, a function and a
local are found alike. Whether what was found fits where it is used is
for the passes that know types.

## Written types

Every type the source writes is read into one form, `Type`. Two types
are the same type when their `Type` values are equal. A struct, enum or
native type is known by the module and declaration that declare it
(UNIT-4), whichever import or alias names it, and by its generic
arguments: a constant among them by its value (`constant`), read as a
value of the type of the parameter it is given to. What is read of each
declaration is kept for the passes after: a callable's generic
parameters, parameters and result; a struct's parents and members.
`hgl check --modules` prints each signature as it was read.

What the pass checks as it reads:

| Subject | Rule | What is done |
| --- | --- | --- |
| A name in a type position | UNIT-10, GEN-2, GEN-13 | Names a struct, an enum, a native type or a generic parameter that is a type. A function, operator, local, generic value parameter, or a type pack where one type is needed, is rejected |
| A generic type's arguments | GEN-2, GEN-10 | As many as it declares, within its pack's cardinality. An argument that names a type pack counts for what the pack may hold, and is rejected only when no such length fits. A parent and a constructor are no different |
| An ordinary value type | TYPE-12, FN-1, grammar `value_type` | A set's element, a dictionary's key, a window's value, an atomic or result payload, a `const` parameter, a value function's parameters and result, a generic value parameter and a property domain hold no `rolling`, `atomic` or `signal`, at any depth. `ref` is no type: the parser rejects `ref<T>` |
| `ref` | FN-16, TYPE-12 | A mode of a node's temporal parameter, `ref low: f64`, and of its result, `-> ref f64`, recorded as `Parameter::reference` and `Signature::reference`; the type is the T after it. A value function, a value candidate, a graph, an operator and a native implementation part that is a graph take none, and no `signal` parameter takes it (`ref.position`); a part of `out` of a `ref` result is not assigned (`binding.immutable`) |
| `signal` | TYPE-12 | The whole type of a temporal function's input, or of each input of a positional pack. Not a local's annotation or an anonymous function's parameter |
| `T?` | TYPE-14, TYPE-15 | What `?` is applied to is an ordinary value type throughout, but on the whole type of a temporal function's input, where `rolling_window<f64, 5>?`, `atomic<Quote>?` and `signal?` are inputs that may be omitted, and of a struct field, which is then optional. In a result, a local's annotation or a part of another type they are rejected. A set's element and a dictionary's key take no `?` |
| `atomic<S>` | TYPE-9 | `Type::atomic` forms it: S itself where S is no composite, a scalar, an enum, a native type, a `result`, an `error`, a delta that is a type of its own, or a nullable of one; `Type::Atomic` for a tuple, a struct, a list, a dictionary, a set, a nullable of one, and a type not yet known. It is formed where the type is written and again where a generic parameter is replaced, and an `atomic<T>` given a value of a type that is its own atomic says what `T` is |
| A list's size | TYPE-10 | A count that is not negative, or `unbounded` |
| A window's sizes | TYPE-11 | Each a tick count or a duration, both of one kind, in bounds; a constant of a module and a duration and an `i64` multiplied, in either order, are followed to their value, and a constant of another type is of the wrong kind. A minimum equal to the maximum is the window with none written |
| A default | UNIT-8 | Any parameter but a pack may have one. A temporal input with one keeps its temporal type; whether the default can be wired as a constant of that type is for the pass that evaluates constants |
| A cardinality | GEN-10 | `{n:m}` has m at least n |

A size and a generic value argument are constant expressions, and no
expression has a type yet. Each is read with `constant::read`, given the
type its place expects: the type of a generic value parameter is read
from how it is written (`constant::written_type`), a scalar, an enum, a
generic parameter, or a nullable, list or tuple of those. An argument of
another type than its parameter's is `type.mismatch`, one whose evaluation
fails `constant.failure`, and one that is no compile-time constant, or one not
worked out, `generic.argument_constant`.

A type the pass cannot know, because nothing binds its name or
it has been reported, is `Unknown`. Nothing more is reported of it
(ERR-9), and what holds it is still checked. A type still to be
inferred is `Hole`, of which nothing has been reported (GEN-2): a generic
argument or a part of a place that nothing has decided yet, which
`values/inference` writes, and the result of a call that waits for its
instance. Once the call or the construction is reported, each hole in its
type and in what it gives its callee becomes `Unknown`. A reader that can
meet either takes the two the same way (`Type::is_untold`).

Each of these rejections has a row of the catalogue, and is reported
under its code.

## Declared types

The declarations are then read against one another. The pipeline
prepares struct members, resolves deferred declaration-level type
queries, and refreshes members when resolution changes them. It then
checks the structs. During signature checking, requirement operand checks
follow the requirement-law checks, and candidate contract checks follow
the option, pack and configuration checks.

`pack_types` projects written types through the packs of a specialization.
`bindings` holds what the parameters of a declaration stand for at one use, and
puts it in a type, a constant or a signature; `relation` says whether two types
are one, with the answers yes, no and open. Callers move to both one by one (#5617).
`type_parts` shares the constant-key and type-size walks used by
declaration and typing checks.

| Subject | Rule | What is done |
| --- | --- | --- |
| A parent | TYPE-3 | An abstract struct, listed once. A concrete struct, an enum, a native type or a generic parameter is rejected |
| Inheritance | TYPE-6 | No struct is its own ancestor. A group that inherit from one another is reported once, at its first struct |
| A field of a struct and of a parent | TYPE-4 | The same type, and so the same optionality, the parent's generic arguments standing for its parameters |
| A field two parents give | TYPE-4 | The same type. One field reached by two paths is one field |
| A default of null | TYPE-4 | Only on an optional field: one whose type is written `T?`, `atomic<Node>?` included, or an `atomic<...>` of a nullable type, `atomic<T?>`. For `name = null` the type is the one the parent gives the field |
| `name = value` | TYPE-4 | Overrides the default of a field a parent declares |
| A member's name | TYPE-4, TYPE-7 | One member of a struct or enum has it |
| A struct that holds itself | TYPE-6 | Through a field with a value that ends the recursion: an optional one, `Node?`, `atomic<Node?>` or `atomic<Node>?`, or one that holds the struct only as elements of a collection that may be empty, `atomic<list<Tree>>`: an unsized list, a list of size zero, a set, a dictionary. Its default, in its struct or one below, is `null` or `[]`, and a null default it is declared with is kept by the structs below. Inside an `atomic<...>` a collection is part of one snapshot; a path through a collection outside one is rejected, but for an unsized list or a dictionary whose elements are each an `atomic<...>`, `dict<str, atomic<Folder>>`. The field gives a struct of its cycle each generic parameter whole, not a type built from one |
| An enum's numbers | TYPE-7, LEX-7 | From zero, or the number written, then one more for each member. Each is an `i64` no other member has |

A struct holds the structs its fields hold: its own fields and those it
has from its parents, with the arguments it gives each parent in place
of the parent's parameters. A field whose type is an abstract struct
holds every struct that inherits from it, since its value is one of
them: each that may be the application written, so `struct Child :
Base<i64>` is held by a `Base<i64>` and not by a `Base<str>`. A
parameter of the child stands for one thing wherever the child writes
it, and is matched inside a type: `struct Child<U> : Base<U, U>` is not
held by a `Base<i64, str>`, nor `struct Child<U> : Base<list<U>>` by a
`Base<str>`. Constant arguments are compared by what they come to: a
window with no minimum written has its maximum for one (TYPE-11), and
`1.0` is `1.00` (LEX-20). One type pack a child passes on stands for
the arguments between those before it and those after, as many as its
cardinality admits (GEN-10); where two are passed on, or the field's
type passes one on, the child may be held. A
recursive field names a struct of another module, by which it holds its
own, inside an `atomic<...>` at every place: with `lib::Instrument` an
abstract struct, `on: atomic<lib::Instrument?>` and not
`on: lib::Instrument?`. A field holds every struct its type names,
and what a generic struct among them holds once its arguments stand for
its parameters: with `struct Boxed<T> { values: list<T> }`, a
`Boxed<Node>` holds `Node`s as the elements of a list. Structs that hold
one another are found as the strongly connected groups of that graph,
as modules that import one another are.

A field that names another module's struct inside an `atomic<...>` counts
for its own module alone. So the groups are found once for each module
that has such fields, without those of any other module, and once
without any for the rest: a library is judged as it is without the
application.

A fault in a struct's own field is reported at the field, and so is one
in a parent's field whose type holds the child whatever the arguments.
One that is in what a struct gives a parent, as in `struct Child :
Base<Child>` where `Base<T>` has a field of type `T`, is reported where
the struct names the parent.

The fields of each struct are worked out once, from those of its
parents, and a field that reaches a struct by two paths is listed once.
A ladder of structs that each inherit from the two before it would
otherwise double the list at every step.

An enum's members are numbered before the types are read, since a
constant a type writes may name one (`Tagged<Mode(1)>`). Its number is
read as an `i64` constant, a module's constant among them. One that is
not worked out is not known, and neither are those numbered from it.

2^63 is an integer only as the operand of a minus, the least `i64`
(LEX-7). The lexer admits the literal; the analyser rejects it anywhere
else, under the catalogue's `number.integer_range`.

Each has a row of the catalogue: `struct.parent`,
`struct.duplicate_parent`, `struct.inheritance_cycle`, `field.conflict`,
`field.not_inherited`, `field.duplicate`, `field.recursive`,
`field.null_default`, `enum.value`, `enum.duplicate_value`,
`enum.overflow` and `enum.duplicate_member`.

## Services and adaptors

To every pass that reads calls an interface is a temporal function with
no body, with an option `path` its declaration does not write
(`Parameter::unwritten`), and an adaptor a graph with no parameter. What
a function has no rule for is in two modules. `services` judges the
declarations: `settle` gives an adaptor's generic parameters the types of
the interface's (SVC-35), and `check` judges shapes, keys, `serves` and
where each output is assigned. `values::services` types what a body reads
(`ExprKind::ServiceMember`) and assigns (`Stmt::Output`), and holds a
call's options, and those of a service given as a function, to their
rules. `values::member_captures` binds each member that an anonymous
function reads to a `let` of the body, which the function captures: an
instance given the function takes it as an input (FN-17). Until the body is
typed, `lifting::captured_category` counts such a read as the connection it
will capture (FN-6).

A channel is an interface that an adaptor calls. `channels` judges its
shape, the types it carries, a native adaptor and its implementation, and
where a status is assigned. `values::channels` types a call's place and
the members, and `values::receiving` the receiving forms
(`ExprKind::Receive`) and a status (`Stmt::ChannelStatus`).
`channel_sites` counts the sites of each channel over the typed body. A
`bind` is an owner of its own, whose typed body is one `Stmt::Bind`
(`values::binds`).

These rejections have no row of the catalogue, so each has a local code
(hhenson/hgl_spec#479):

| Rejected | Code | Rule |
| --- | --- | --- |
| A form the interface's kind does not have: its parameters and their marks, its result, an option other than a `request`'s `timeout` | `interface.form` | SVC-2, SVC-3, SVC-7, SVC-51 |
| A key or a request that is not one atomic argument with no `?`, where a `set` of the type has no code | `interface.parameter` | SVC-42 |
| What a `publish` takes, written with a `signal` or a `?` | `interface.parameter` | SVC-54 |
| A `path` that is no compile-time constant | `service.path` | SVC-3 |
| A `timeout` that is not more than zero | `service.timeout` | SVC-7 |
| A channel given as a function, or options written for one that is no service | `service.reference` | SVC-3a |
| An adaptor called, given or read as a value | `adaptor.use` | SVC-10 |
| A `serves` that names no interface, or one twice | `adaptor.serves` | SVC-10 |
| Generic arguments of a `serves` that do not pair off | `adaptor.generics` | SVC-35 |
| A binding that hides a served interface or its alias | `adaptor.hides_served` | SVC-43 |
| A `return` or a `yield` in an adaptor's body. A node's construct there is `node.in_composition` | `adaptor.body` | SVC-10 |
| An output never assigned, assigned twice, in a block, in part, outside its adaptor, or by a name `serves` does not write | `adaptor.output` | SVC-10, SVC-38 |
| A member the interface does not give, or read outside the adaptor's body | `adaptor.member` | SVC-10 |
| An assigned status that is compound, repeated, in a block, of another member, or of a channel not served | `adaptor.status` | SVC-49 |
| A native adaptor's implementation that is empty, lists other hooks than its channel needs, or injects | `adaptor.implementation` | SVC-30 |
| A window or a `signal` in what a channel carries, or a parameter `T?` of no ordinary T | `channel.type` | SVC-41 |
| A channel called outside an adaptor's body, or at a second site | `channel.call` | SVC-13, SVC-40 |
| A receiving form of no channel call, or of one with no result; a `max_burst` that is no constant more than zero | `channel.receiving` | SVC-16 |
| A `bind` of what is no adaptor | `bind.adaptor` | SVC-11 |
| A bound that is not more than zero, or of an adaptor that is not native | `bind.bound` | SVC-20, SVC-44 |

Lowering plans and admits what serves each run
([lowering](lowering.md#admission-of-a-runs-services)), and the hgraph
target writes the services an HGL adaptor serves
([hgraph](hgraph.md#services)).

## Generic kinds

A generic parameter is a type, a type pack or a value (GEN-13). `...Ts`
and `const N: V` say which. A parameter written plain, `T`, is what its
signature uses it as:

| Use in the signature | Makes it |
| --- | --- |
| A type: of a parameter, a result, a field, a part of one, after `...` | A type |
| In a size or a default | A value |
| An argument of a generic type | What that type's parameter is, once that is settled |
| In a `requires` clause | Nothing yet: the pass that reads constraints says |

Uses that disagree are rejected. A struct's parameter that nothing in
its fields or a constraint names is rejected too: a struct is always
given its arguments, so nothing later says what it is. A function's is
left unsettled where it is declared, for a call to supply; a call that
supplies no type for it is rejected, which is for the pass that reads
calls. A use in a body does not settle a kind: the rule infers it "from
signature positions and constraints".
Neither does being handed on to a parameter that nothing settles: in
`struct Node<T> { next: atomic<Node<T>?> = null }` nothing says what `T`
is. That is reported at the struct, and not again at each function
that is given one.

A use as an argument depends on another declaration, and structs name
one another freely. So before any type is reported on, the structs are
read again and again, each reading using the kinds the one before
settled, until one settles nothing more. A kind once settled stays, so
this ends after at most as many readings as there are plain parameters.
What those readings report is thrown away; the pass proper reports it
once, with every kind known.

With the kinds known, each generic argument is read for the parameter
it is given to (GEN-14): a value where a type goes, or a type where a
value goes, is rejected. A lone name is read as a type by the parser;
here it is a constant when it names a value parameter, or a plain one
given where a value goes. A name `each T in ...` binds is a type.

Each has a row of the catalogue:

| Code | Rejection |
| --- | --- |
| `generic.kind_conflict` | A generic parameter used as a type and as a value |
| `generic.kind_unresolved` | A struct's generic parameter that no field or constraint names |
| `generic.argument_kind` | A generic argument of the other kind than its parameter |


## A const option in a constraint

A candidate says in `requires` which values of a const option it is for
(GEN-6): `requires zero == .error`, `requires zero in {.ieee, .nan}`.
The parser cannot tell that `zero` from a type, as in `T == i64`, and
reads a lone name among a constraint's operands as a type. This pass
knows what the name is bound to, and confirms or corrects the guess:

| The name is | Read as |
| --- | --- |
| A parameter marked `const`, an operand of `==` or `in` whose other operand holds no type | The option: a value, and no type is recorded |
| A parameter of a value candidate that its operator marks `const` or does not declare, likewise | The option: a value candidate writes it with no marker, and one its operator does not declare is the candidate's own |
| Any other parameter, an option anywhere else in a constraint, or one compared with a type | `type.not_a_type`, with a note of what a constraint may name (GEN-3: it "cannot inspect temporal values") |

Nothing is selected by the option yet: comparing its value at a call is
for the pass that selects candidates.

## Temporal bodies

The body of a temporal function describes one of two things (FN-2), and
`Module::phases` records which for each `fn` and each `impl fn`:

| The function's own body holds | It describes | The function is |
| --- | --- | --- |
| `state`, `cache`, `start`, `when`, `stop`, `yield` or an `inject` that names a capability other than `global_state` | Runtime | A node |
| None of those | Composition | A graph |

"Classification precedes phase checking, even if the trigger occurs in
an invalid nested position", so the pass looks only at which constructs
the function's own body holds, skipping nested function bodies, and
reports nothing. A conditional or a loop does not make a body runtime
(FN-3). A graph may inject `global_state` (FN-9).

A node's body is then held to its shape (FN-2, owner's decisions of
2026-11-16 on hhenson/hgl_spec#53): "its `state`, `cache`, and `inject`
declarations and then its `start`, `when`, and `stop` hooks, and nothing
else".

| Written | Rejected as | Rule |
| --- | --- | --- |
| A declaration or a hook inside another block | `node.nested` | TIME-3, TIME-5 |
| `state`, `cache` or `inject` after a hook | `node.declaration_order` | TIME-5 |
| A second `start`, or a second `stop` | `node.duplicate_hook` | TIME-5 |
| Any other statement of the body | `node.statement` | FN-2 |
| `inject out` in a function that declares no result | `inject.out_without_result` | TIME-7 |
| `state`, `cache`, `start`, `when` or `stop` in a `const fn` | `node.in_value_function` | FN-1 |
| `inject` in a `const fn` | `node.in_value_function` | FN-9 |
| `inject` in the contract of a native const implementation | `native.const_inject` | NATIVE-3 |
| `inject`, `state`, `cache` or a hook in an anonymous function written in a node | `node.in_value_function` | FN-9, FN-3 |
| The same in one written in a graph, a test or an application, of kind `const fn` by its place | `node.in_value_function` | FN-9, FN-17 |
| The same, `inject global_state` aside, in one of kind `fn` by its place | `node.in_composition` | FN-7, FN-17 |
| `assert` outside a test's own statements | `assert.position` | TST-3 |
| A temporal input read in a `cache`'s initialiser | `cache.input_read` | TIME-5, TIME-6 |
| A connection in a graph given to a value candidate's option by a symbol's configuration, `a =={abs: tolerance} b` | `connection.as_constant` | EXPR-14 |

A value function injects no capability (owner's decision of 2026-11-16
on hhenson/hgl_spec#57): what it needs of one is its argument, a value
the node reads or the capability itself, given to a parameter of the
capability's type (TIME-8).

A named test is a composition block with assertions (TST-3), and the
same pass reports `test.statement_phase` for a `state`, a `cache`, a
hook, a `yield`, a `return` or an injection of any capability other
than `run_config`, at any depth outside nested function bodies.
An injection naming only `run_config` is allowed among the leading
injections of an [integration test](#integration-tests) (TST-17).
In other positions it is `inject.position` ([RUN-6](#applications)).
`assert raises("code")` names one accepted code of the test's module,
as a string literal written out
(TST-10, ERR-16, `Module::accepts_code`); anything else is
`test.raises_code`.

The declarations before a named test's statements are checked with the
test as their binding scope (TST-1). A call there sees the module's
candidates and any candidate of the same operator declared in the test.
When a generic call needs such a candidate as evidence (GEN-16), the
call records it as an answer. Instances with different answers are
different instances (`InstanceKey::answers`).

Each application is a program of its own: the modules and that
application (UNIT-14). Its file declares no candidate (UNIT-16), so what the
modules are does not depend on it, and all are read in one analysis. A body is
read in one view of the program (`TestCandidateScope`). The ordinary view has
the modules' candidates. A module's testing run has a view of its own where its
tests declare a candidate, and so has an application whose own types a
comparison can meet (OPS-14). A call carries its view to what it calls, whose
instance in that view is a separate one (`InstanceKey::scope`).
A parameter default is read again where a call in a testing run's view
leaves it out (`DefaultInputs::test_candidates`). A module constant has one
value in a program: a reader in another view has it, its entries and its fields
worked out in the ordinary one (`Constants::released`, UNIT-13).

A test's block is then read as value code (`Typer::test`, into
`Module::test_bodies`), as an application's statements are (TST-3,
UNIT-14): a test has a name and neither a parameter nor a result. It
calls `const fn`s only, a temporal call there being `call.role`; an
operator selects among its visible candidates, a value one outranking a
temporal one of the same parameter types, and a temporal one selected is
`call.role` too (GEN-5, the typer's `value_code`); nothing is lifted. The call
an `eval` or a `run` takes is read as composition is. `assert` is a
statement there (TST-4): its condition is a `bool` (`type.mismatch`).
The block of an `assert raises` is read with the test's scope.

## Eval

`eval target(...)` is read in a named test (`Typer::eval`, TST-5). Its
call is of a function of a module, the temporal definition where the
name has both (FN-4); a call of anything else, an operator among them,
is `eval.target`, and no call after the word is the parser's
`syntax.expected_token`. The call is read as any call of
that function is, so positional and named arguments, defaults, generic
arguments written after the name, and a generic target's parameters are
handled as any call's are. The one difference is what a parameter
takes: a `const` parameter takes configuration, an ordinary value, and
every other parameter a trace. The run's configuration is written in
braces after the word, `eval{length: 4s} target(...)`, as an operator's
is, and read first (RUN-6, EXPR-13): each entry names a property of
core's native `RunConfig` (`argument.unknown`, `argument.duplicate`) and
is value code of its type (`Typer::run_configuration`). The typed eval
is `ExprKind::Eval`, with its call, its entries, and, in an integration
test that injects `run_config`, the local the fields it leaves out are
read from (`inherited`).

| Form | Rule | Read as |
| --- | --- | --- |
| A trace's type | TST-3, TST-5 | `Type::Trace`, with the type of a cell and the style. It is a type of this compiler's: source writes none. A cell is one cycle's publication, the `delta<T>` of the parameter's type for an input and of the target's result for what the eval gives |
| `[7, _, 9]`, `[0s: 7, 2s: 9]` where a trace is expected | TST-5, TST-7 | `ExprKind::Trace`: dense, or timed. Each cell is read as the cell's type. A timed trace's keys are all durations or all datetimes, constant keys strictly increase (`trace.key_order`), and it has no `_` (`trace.placeholder`) |
| A `_` anywhere else | EXPR-8 | `trace.placeholder` |
| An eval's traces | TST-7 | Of one style, the expectation included (`trace.style`, at the later trace) |
| An eval of a target with no result | TST-8 | A statement. Bound or compared, it is `eval.no_result` |
| `eval target(...) == [...]`, `seen != other` | TST-4 | `ExprKind::TraceCompare`, a `bool`: the harness's own comparison, selected through no operator. The side that gives a trace says what the other, a sequence written out, is read as |
| A trace, or a value that holds one, given to a field or to a temporal function | TST-3 | `trace.escape`, reported where the construction or the call is finished (`Typer::traces_given`), so that a generic place and a trace wrapped in a sequence are held to it too |
| A trace given to a `const fn` | TST-3, TST-16 | The list of its publications, a `list<tuple<datetime, delta<T>>>`: `Publications` in the tree, held to the parameter's type |

Not read: an `eval` outside a named test; a trace that is the value of
a block or an `if`, where it is compared.

A generic target's parameters are found from the cells its traces give.
A typed struct or a growing-list cell says what its own type is; a
dictionary cell is read with the declared dictionary's shape even while
its member type is unknown, so that `["row": 7]` is no list of
abbreviated tuples where a `dict<str, V>` is expected, and its values
find `V` (#838).

## Applications

An application's file is headed `application name` (UNIT-14). The
modules pass makes it a unit of its own, `Module::application`, so what
it declares is listed, named and typed as a module's is. The passes add
what an application has that a module has not:

| Check | Rule | Code |
| --- | --- | --- |
| It declares no candidate of an operator, a dispatch or a mesh, in a test there too. Such a candidate is left out of the program | UNIT-14, UNIT-16 | `application.implementation` |
| It declares no operator, dispatch or mesh | UNIT-17 | `application.operator` |
| Its path is no other file's. The first file of a path is the unit; each later one is reported and left out | UNIT-14 | `application.duplicate_path` |
| It exports nothing | UNIT-14 | `application.export` |
| No `use` names one. The names of such a line are bound to nothing | UNIT-14 | `application.import` |
| It has one run statement | UNIT-14 | `application.run_count`, at the application's path for none and at each statement after the first |
| Its run statement follows its declarations, and a run statement stands in no module | UNIT-14 | `run.position` |

The run statement is kept on its unit, `Module::run`, and read by the
passes that read a test: its names are resolved in the unit's scope, the
types it writes are read, and `Typer::run_statement` types it as
`hir::Run` in `Module::run_body` (RUN-1). Its call is of an entry, a
temporal function with no temporal parameters, which may take a
function (FN-1); anything else is `run.entry`. The call is read as a graph's call of the entry is. It
gives no configuration (`run.configuration`): what starts the
application supplies it, over the defaults of an `inject
run_config{...}` among the statements before it (RUN-6), whose entries
are an eval's and are the `Stmt::Inject` of `Module::store_body`.
Store values and the entry's arguments may read this `run_config`. The
entry's arguments carry its binding in `Run::locals` and read no other
capability.

| Check | Rule | Code |
| --- | --- | --- |
| `inject run_config` in a function, in a test that is no integration test, or after an integration test's other statements (the phase pass) | RUN-6 | `inject.position` |
| Braces after any capability but `run_config` | RUN-6 | `inject.configuration` |
| A key of the global store the text fixes, written out or given by a `const` argument or generic value, used with two types in one program (`store_keys`, once every body is typed) | TIME-12 | `store.key_type` |

## Integration tests

`integration_test name { ... }` is a test (TST-17): `Test::integration`
marks it, and everything a test is held to holds of it. `run` is a
reserved word (LEX-10), and the parser reads `run target(...)` wherever
an operand is due, as `eval target(...)` is. It is read as an eval is,
`ExprKind::Eval` with `real_time` set, and in a test that is no
integration test it is `run.position` (RUN-3). An integration test may
inject `run_config` before its other statements (TST-17): `hgl test`
supplies nothing to it, so its braces' defaults are its configuration.

A source, a temporal function whose body has a `yield`, is a node of
another shape (SOURCE-1), and is held to it:

| Written in a source | Rejected as |
| --- | --- |
| A parameter that is not `const` | `source.input` |
| `when`, anywhere | `source.when` |
| `var`, anywhere; `inject` of `out`, `scheduler` or `alarm` | `source.statement` |
| With a declaration or a hook: a statement that is no declaration, `start`, block or `stop`; a second block; `start` after the block or `stop` before it; a `yield` in a hook | `source.statement` |
| A declaration after a hook or the block; a declaration or hook inside a block; a second `start` or `stop` | As in any node: `node.declaration_order`, `node.nested`, `node.duplicate_hook` (TIME-5) |

A source with no declaration and no hook has a body of statements, and
only the first three rows apply. The block is `{ ... }`, a `while` or a
`for`.

A source's body is read into the same typed form (`Typer::source`). Its
declarations and its hooks are read as a node's are. Every other
statement is read as value code, with three things of a source's own:

| In a source | Read as | Rule |
| --- | --- | --- |
| `yield time: value` | `Stmt::Yield`: the value is of the result's type, and is not a capability. What the time may be is proposed, and is not judged | SOURCE-1, SOURCE-2 |
| `return` with no value | Ends the source. One with a value is `source.return_value` | SOURCE-4 |
| A `yield` inside a block or an `if` whose value is used | `yield.in_value` | SOURCE-4 |
| `while { }` with no condition | A loop with none | CTRL-15 |

A temporal function called there is `call.role`, and a `capture` is
`capture.phase`. A result taken as its value raises a failure in the
source's phase (ERR-5, ERR-15).

A node's body is then read into the same typed form as a value
function's (`hir::Body`): a `state` or a `cache` is a local that is
assigned as a `var` is, each injected capability is a local, and each
hook is a `Stmt::Hook` with its condition and its statements.

| In a hook | Read as | Rule |
| --- | --- | --- |
| A temporal parameter | A value of its declared type, as in a value function | FN-3 |
| `valid(value)`, `modified(value)`, `scheduled()` | A bool: an operation on the endpoint, which is the language's own and no call of a function | TIME-9 |
| `delta_value(value)`, `last_modified(value)` | The endpoint's `delta<T>` and its retained publication time as a `datetime?`, respectively. Where its place takes `result<delta<T>, error>`, `delta_value` is of that result, the read held as `ExprKind::CheckedDelta` (ERR-14); a plain read of the delta of a window of a duration is `payload.unguarded`, found once a node's body is typed (`Typer::plain_cycle_reads`) | TIME-9, END-3, END-6, ERR-14, TYPE-11 |
| `removed_value(window)` | Core's native function, typed by its declaration, `endpoint<rolling_window<V, Max, Min>>` to V; where its place takes `result<V, error>` the place says what V is, and the read is a `CheckedDelta`; a plain read of it is `payload.unguarded` | TIME-9, TYPE-11, ERR-14 |
| `is_active(input)` | A bool for a direct temporal input. In a guard it adds no subscription or validity requirement | TIME-9, END-5 |
| `valid()`, `valid(a, b)`, `valid([])` | A selector of a `when` header: every temporal input, those named, none | TIME-3 |
| No `modified` selector | Subscribes to every temporal input. An active invalidation can wake the node and reach a handler whose other conditions hold | TIME-3 |
| `modified()`, `modified(a, b)` | Subscribes to every temporal input or to the named inputs, respectively. At least one selected input must have published this cycle | TIME-3 |
| `modified([])` | Subscribes to no temporal input and selects a scheduler or alarm wake | TIME-3 |
| `modified([])` in a body, under a negation or in a disjunction | A bool: true in the body of the handler that selects it, and elsewhere where no temporal input is modified | TIME-3 |
| `out` | The node's result: read, or assigned | TIME-7 |
| `return`, `return value` | Ends the evaluation; the value is of the result's type and is published | FN-7 |
| A call | Of a value function or an operator's value candidate | FN-3 |

What is rejected there:

| Written | Rejected as | Rule |
| --- | --- | --- |
| An endpoint operation given a state, a `const` parameter or an expression | `endpoint.argument` | TIME-9 |
| A sequence that names inputs, `valid([a, b])`, or any sequence given to another operation | `endpoint.argument` | TIME-3, TIME-9 |
| A second input given to any operation but the selectors `valid` and `modified` | `argument.unexpected` | TIME-9 |
| `modified` or `delta_value` of `out` or a place in it, or `removed_value` of a window that is one, in a handler or `stop` (`Typer::own_tick`) | `out.tick_read` | TIME-9 |
| A write that every path of its handler reaches through `invalidate(out)`, or of a place in it, and that shows it gives that a value (`values/invalidated.rs`) | `out.write_after_invalidate` | TIME-7 |
| `out` read or written in `start`; written, or `invalidate(out)`, in `stop`; `return value` in either | `out.lifecycle` | TIME-7 |
| A temporal function called in a hook | `call.role` | FN-3 |
| `scheduled()` in a node that injects neither `scheduler` nor `alarm`: in a hook, a `state`'s or a `cache`'s initialiser, or a source's body | `inject.no_scheduler` | TIME-9, SOURCE-1 |
| `scheduled()` in a value function, a graph, a test or any anonymous function, which is no node | `scheduled.outside_node` | FN-9, TIME-9 |
| A capability retained: the value of a `state` or a `cache`, an entry of a tuple, list, set, dictionary or struct, returned, or published: `(clock, value)`, `return clock` | `capability.as_value` | TIME-8 |
| `alarm` and `scheduler` injected in one node | `inject.alarm_and_scheduler` | TIME-8 |
| `scheduled()` in `start` or `stop` | `scheduled.lifecycle` | TIME-9 |
| A wake asked of the scheduler or the alarm with a duration the compiler sees, a literal or a constant, that is not more than zero, but a zero in `start`: `schedule(scheduler, 0s)` in a `when`. `Typer::wake_durations` judges it where the call is finished | `schedule.duration_bounds` | TIME-8 |
| The run's own key, `"run.output"`, as the key of a `get`, `has` or `put` on the global store, where the text fixes it: written out, or given by a `const` argument or generic value through the calls that reach it, a `map` that hands it to a named callback among them. `Typer::store_keys` judges it where the call is finished, in the instance the call makes, and the call that fixes it is the place (GEN-7). `const_inputs` finds the `const` slots of each cycle whose key can differ between its calls, a cycle closed through an operator's candidates included; such a key, and one computed in composition, is left to the target, whose every store operation checks its key | `store.reserved_key` | TIME-15 |

`modified([])` subscribes to no input, so only the node's scheduler or
alarm wakes the handler (TIME-3). It is that selector alone or as a
top-level conjunct of its header; read as a bool, in a body or under a
negation or a disjunction, it sets no subscription, and is not warned
of. Where the node injects neither, or uses the one it injects neither
in `start` nor in a handler an input's tick runs, the selector is warned
of, `node.no_activation`, and the source is accepted. Such a handler
subscribes to an input, and its header has no `scheduled()` alone or as
a top-level conjunct. Any use in either place
counts, by the capability's name or by a local it is bound to: what a
function given it does is not followed. The hooks may be written in any
order, so the warning is given once the whole node is read. A node that
is dormant by design acknowledges it with
`@suppress_warning("node.no_activation")` before the function (ERR-10).

A `when` reads an input's payload only where the input is valid
(TIME-1). Its header says which are (TIME-3):

| Header | Admits | A read of an input in the body |
| --- | --- | --- |
| No `valid` selector alone or as a top-level conjunct: `when { }`, `when modified() { }`, `when !valid(a) { }` | Every temporal input: the default | Free |
| `valid(a)`, `valid(a, b)` | Those named | `a` free; any other needs a guard |
| `valid([])` | None: manual admission | Every one needs a guard |

A guard is `valid(input)` or `modified(input)`, on the input by its
name, proved where the read stands (TIME-4) by the paths a null test is
followed along: the branch it holds for, the right operand of the `&&`
it guards, a header's top-level conjunct, `when modified(a) &&
valid([])`, and from a branch that returns to the end of its block.
`modified(a, b)` guards neither. A read with none is
`payload.unguarded`. A saved bool proves nothing. A header that is
itself rejected says nothing sure of what it admits, and its body's
reads are not judged.

A struct, a tuple or a fixed list read whole, an input or a child
named when the program is compiled, `return quote`, `rows[0]`, is
admitted by its own `all_valid` alone (TIME-1, TIME-4), in a header,
`when all_valid(quote)`, or as a guard; neither the default admission,
`valid(quote)`, nor `all_valid(rows)` admits it. A dictionary and an
unsized list read whole need `valid`, and one at an index known when it
runs, `rows[i]`, is checked then (ERR-14).

The analyser records what the header asks in the `hir::Header` of its
`Stmt::Hook`, read from the typed condition: the inputs whose tick wakes
the handler, what it requires valid (the inputs it admits, and `out`
where `valid(out)` names it), whether a wake of the scheduler or alarm
runs it, and which conjuncts of its condition are checked when it runs.
A transpiler reads it and works none of it out again. The analyser
judges the handler's reads, the header's own among them, by the same
record: the condition is read once to learn it, that reading is taken
back, and the condition is read again under what the record admits.
Core's `valid` is the selector however it is named, `c::valid(a)` with
`use core as c` (TIME-9). A configured `valid(a) &&{cfg} b` is the call
of the candidate of `and_` its configuration selects, which is not read
yet: nothing under it is a top-level conjunct, and the default stands
(TIME-3 does not say in words whether such a `&&` is a conjunct).

A `state`'s initializer reads no temporal input (TIME-5): one that does
is `state.input_read`.

A capability is a value of a type core declares (TIME-8): `inject clock`
binds a local of type `Clock`, which `Program::capability_type` finds in
core by the capability's name with a capital. It is used and not
retained:

| Written | Read as |
| --- | --- |
| `clock.evaluation_time` | A property, of the type the native type declares for it (NATIVE-6) |
| `let bound = clock`, `stamped(clock, value)` | Uses: a `let`, and an argument of a parameter of its type |
| `(clock, value)`, `[clock]`, `["at": clock]`, `Kept(value: clock)`, `held = clock` of a `state` or `cache`, `out = clock`, `return clock` | Retained: `capability.as_value` |
| `boxed(clock)` where the parameter is written as a generic parameter or `any` | `capability.as_value`: such a parameter takes any type, and no capability |
| `Clock` written anywhere but as the whole type of a parameter of a `const fn` or a native value function | `capability.as_value` |

A buffer pool is a capability too, with uses of its own (TIME-13). The
`read` stage admits `BufferPool` as the type of a constant and of an
adaptor's option, and `BufferPool?` as that of an option. `pools` asks the
rest of the typed program: what gives such a place its pool, and that a node's
hooks alone read a pool by a constant's name. It reports nothing where the
typing pass has said that a pool is retained.

Some of what a program writes is in no typed body, and `pools` asks the same of
it. The typing pass keeps each operand of a `type(...)` that names a pool, as
each instance reads it (`Program::cold_pool_reads`). A size in a type and a `requires` are read from the
body tree, where a pool is never admitted. A branch left to the instances of a
generic declaration is read in each instance.

A parameter of a capability's type in a value function is held to the
same rule as the injected local it was given. Where a program's own
`module core` declares no capability type, a capability has no type and
its properties none, and what is retained is still reported.

A native type's properties are kept as `Detail::Native`, each a name
and an ordinary value type, and a member access on a value of the type
reads one. None is assigned: `name.property = value` on a local of a
native type, or on a capability, is `binding.immutable`. A native type is
not constructed: a call of its name is `call.not_callable`. A native
function is private unless its declaration is exported (NATIVE-1), as a
function is; the part that implements it does not repeat `export`.

`endpoint<T>` is `Type::Endpoint`, admitted only as the whole type of a
native value function's parameter (TYPE-12, `endpoint.position`). An
argument given to such a parameter is an endpoint and no value (TIME-9):
`Typer::expression` reads a place that expects an endpoint as
`ExprKind::EndpointOf`, the input named, with no read of its payload. It
is a temporal input of the node by its name, or `out`, in a hook, or a
child of either (`ExprKind::ChildEndpointOf`);
anything else is `endpoint.argument`, and so is any argument in a graph
or a value function, which have no input of their own to give. A
generic `T` under the endpoint is inferred from what the input holds.

The endpoint operations are core's, declared as such functions,
`delta_value` and `removed_value` among them. In a node's hooks
their names are read as the forms they are, a selector or a guard among
them, where core's module binds the name or nothing does: a node reads
the same either way.

Not read yet in a node: what `modified` subscribes to.

A graph's body describes composition, and is read into the same typed
form. Every value in it is one of two things (FN-3, EXPR-3, EXPR-4):

| Value | Is |
| --- | --- |
| A temporal parameter | A connection |
| A `const` parameter, a literal | An ordinary value, known while the graph is built |
| A call of a temporal function, or of an operator's temporal candidate | A connection |
| A call of a value function or a value candidate with a connection among its arguments | A connection: the call is lifted (FN-6) |
| The same with ordinary values alone | An ordinary value: the call is made while the graph is built |
| A call of an operation the graph requires (GEN-7), given no connection | Not settled: a temporal candidate would make it a connection and a value candidate a value, and which it is is selected where the generic parameters are known. It is not judged where a constant is required |
| A local | What its first value is; `hir::Local::category` says which of the three |
| A symbol, `&&`, `\|\|` and `!` among them; a construction, a sequence, a result form, an element or a field; with a connection among its parts | A connection, as a call of its identity given one is |

Each expression's is recorded on it (`hir::Expr::category`), and whether a
call is lifted on the call.

Whether a published value is the whole result or its delta is recorded on
each cell of a trace (`hir::Cell::publication`) and on each `yield`
(`Stmt::Yield::publication`): TST-5, TIME-7 and TYPE-16. A transpiler
writes what it says and does not compare types. A generic source's
instance decides each `yield` again with its types, where its body is not
read again (`values::republished`).

A read of a nullable binding that a test proved not null is
`ExprKind::Narrowed` (ERR-12): it has the payload's type, and a transpiler
takes the payload from the optional the local holds where it reads one,
and does not compare the read's type with the local's. It is a read of the
local in every other way (`Expr::local_read`).

A `T` taken where a `T?` is (TYPE-14) is marked `Expr::widened`, in `fit`
and where a reduction's seed meets its accumulator
(`OrderedReduction::seed_widened`). Lowering builds the view from the mark
and does not compare the two types. The `?` of a temporal input that may be
left out is no nullable, so a value given to it is not marked.

What an `inject` binds is recorded on the local's kind
(`LocalKind::Inject(Injectable)`: `out`, the timer, or another
capability, TIME-8), so lowering and a transpiler read it there and not
from the name. A parameter is the local at its position in the body's
locals, which start with the parameters in order (FN-3); lowering reads
the parameter's flags from the signature by that position.

The types are the ones a value function has, so a symbol and a call
select as they do there, with two differences (FN-4, GEN-5): a call
takes the temporal definition of a name where there is one, and an
operator's call selects among its temporal candidates too, one of which
outranks a value candidate of the same parameter types. An ordinary
value given where a connection is expected is wired as a constant, and
nothing is reported of it. A connection given to a `const` parameter is
`connection.as_constant`; one given to a generic value parameter is
`generic.argument_constant`, and one that is a tuple's index
`tuple.index`.

A connection is given to a function's parameter, and returned by the
graph, as the type it is: a `ref` parameter of T takes a connection of
T, which it designates, and a `ref` result is a connection of T to
whoever reads it (FN-16); any connection is given to a `signal`
(`signals`). A generic parameter is inferred from the connection's
type, at a `ref` parameter as at any other (GEN-11). A `?` that marks
an input that may be omitted is no part of either (TYPE-14,
`Type::omission_removed`); the hgraph target writes a lifted input by
the same method, so the stages cannot disagree on it.

In a node's hooks a `ref` parameter, a child of one, and `out` of a
`ref` result are endpoints: the endpoint operations take them, and a
read of the value or the `delta_value` of one is `ref.read` (FN-16). A
`return` to a `ref` result, and `out =` of one, names a temporal input
of the node, `ref` or not, or a child of one, and is read as the
designation it is, `ExprKind::EndpointOf` or `ExprKind::ChildEndpointOf`
of the result's type: no payload is read and nothing needs admitting.
A value there is `type.mismatch`.

An `if` in a graph is read as a value function's is, and then told
apart by what its condition is (CTRL-1, CTRL-13; owner's decisions of
2026-11-16 on hhenson/hgl_spec#61):

| Condition | The `if` | With no `else`, its value used |
| --- | --- | --- |
| An ordinary `bool`: a `const` parameter, a literal | One branch is composed while the graph is built | A `T?` where the branch is an ordinary value; a connection of `T` where it is one |
| A connection of `bool` | Each branch is a child graph, selected at runtime | A connection of `T` that never ticks while the condition is false (CTRL-3) |
| Any other type, `bool?` included | `type.mismatch` | |

With both branches it has their one type, and is a connection when its
condition or either branch is one.

A `var` of a graph keeps the category of its first value (CTRL-14,
EXPR-3, EXPR-4):

| Written | What is done |
| --- | --- |
| `var level = 1.0` then `level = price` | `binding.category`: a connection to a `var` that holds an ordinary value. The reverse likewise |
| `var level = 1.0` then, `rising` a connection, `if rising { level = 4.0 }` | `binding.category`: its value would be chosen at runtime |
| `var chosen = price` then `if rising { chosen = scale(price) }` | One connection after the `if` |
| `var chosen: f64`, assigned in every branch | Takes the category of its first assignment. Assigned in one branch only and then read: `binding.unassigned` |
| A `var` declared in the branch | The branch's own |

A `return` with a value in a branch selected at runtime makes the
graph's result the continuation's where the branch is not selected. A
graph that declares a result and can reach its end with no value is
`return.missing`, wherever its path is chosen (FN-7). A `return` with no
value ends a path: the result is never valid while it is selected.

A `switch` and the loops of a graph are told apart the same way
(CTRL-15):

| Written | What is done |
| --- | --- |
| `switch` over an ordinary value | One case is composed: read as in a value function |
| `switch` over a connection | Each case is a child graph selected at runtime: an assignment or a `return` in a case follows the rules of a branch selected at runtime |
| A label that is a connection | `connection.as_constant` |
| A label that is no compile-time constant: a `let`, a `const` parameter, a call (UNIT-13, GEN-8), here and in a value function or a hook | `switch.label_constant` |
| `for item in items`, `items` an ordinary list, set or dictionary | Unrolled while the graph is built: ordinary values bound, and a `var` may be carried from pass to pass |
| `items` a connection of `list<T, N>` | Composed `N` times: `item` is a connection of `T` |
| `items` a connection of `list<T>`, `set<T>` or `dict<K, V>`, whose members change, or of a tuple | `for.sequence`, in a statement and in a loop form. A program that wants a child for each member calls `map` |
| `items` a connection of any other type | `type.mismatch` |
| `while condition`, the condition a connection | `connection.as_constant`: the condition is tested while the graph is built |
| `while { }` | `while.condition`, as in a value function |

Not read yet in a graph: the traversal forms `elements`, `keys`,
`values` and `items` (CTRL-8).

## Constants

See the [plan for one evaluator over typed bodies](constant-evaluation.md)
for the proposed change to signature checking and constant identity.

A constant, `const name: T = expression` (UNIT-13), is a declaration of
its module. What is read of it:

| What | Where | How |
| --- | --- | --- |
| Its type | `Detail::Constant` | The type it is written with, an ordinary value type (`type.not_ordinary`) |
| Its expression | `Module::constants` | Read as a value of that type by a typer with no parameter, so it names no parameter and no local. A call of a temporal function is `call.role` |
| A read of it | `ExprKind::Constant` | By its name, of its own module or one imported. It is a constant expression (FN-1), so a `const` parameter takes it, and a compile-time constant (GEN-8) |
| Its value, where one is needed | `constant::read` | Every place that needs a constant's value reads it with the one reader of `constant`, given the type the place expects: a generic value argument, a `requires` operand, a generic value parameter's default, a parameter's default a candidate's condition reads, a `switch` label, a list's and a window's size, a delta's key, a tuple's index and an enum's number. A constant of a module is followed to its value, read as a value of its own type; the ones it names are worked out first, so a chain of any length is read once each and on no call stack. One that this reader does not follow, a loop or a generic function among them, has the value of its typed expression (`typed_constants`, `Program::constant_values`): once the signatures are read, it is typed and run in a copy of the program, and the signatures are read again with the value. One past the bounds of that read, and one that holds a struct, a box or a `bytes`, is held by its name (`ConstantValue::Named`). One whose evaluation fails is `constant.failure` where it is declared (UNIT-13, ERR-9), and one the reader does not work out otherwise is not valued (`ConstantValue::Unevaluated`). An expression is read in a loop along a chain of operators, and by a call for what nests in the source, so the reader's depth is the source's nesting, which the parser bounds |
| A cycle | `cycles::check` | Asked of the typed program, after the values pass. Each constant, function body, parameter default and struct's field defaults is a node of a graph, with an edge to each it reads: a constant named, the definition a call selected (the value one of a pair, FN-4; the candidate of an operator, by name or as a symbol, OPS-2), and the defaults of the parameters a call leaves out (UNIT-8). A constant in a cycle of that graph depends on itself (`constant.cycle`). `Expr::walk` visits every expression of a typed body. A constant named where the typed program keeps only its value, a size or a generic value argument, is an edge too, from the part the name is written in. The graph is of the whole program: an operator's candidates are found wherever they are declared (GEN-5), so a value may be worked out through a module that does not import the constant's |

A constant's value is a `ConstantValue`: the value the type of its
place gives it, an integer, a float, a string's characters, a bool,
`null`, a duration's count, a tenor's counts, a date, time or instant's
parts, an enum member by its name, a list or a tuple; a generic value
parameter, or a symbol over one, as written (`N + 1`), which is worked
out where the parameter is given a value; `Unevaluated` for what is not
worked out, a `zoned_datetime` with no offset among it (LEX-12, `constant/left_out.rs`); `Unknown` for what was reported. The written text stays
beside it (`Constant::text`), for messages, and nothing compares or keys
by it. Two questions are asked of two constants, each by one function,
both in `type_facts`, beside the types they compare.
`ConstantValue::same` says whether they are the same constant: the same
value of the type (`1.0` is `1.00`, `60s` is `1m`, two datetimes as
instants, a zoned datetime as an instant and a zone), which for an `f64`
is not `==`: `-0.0` is not `0.0`, and a NaN is a NaN (`same_float`,
UNIT-13). Type identity and a target's instances ask it (TYPE-3,
GEN-13). `ConstantValue::equals` says whether they are equal as the
language's `==` compares them, `-0.0` equal to `0.0` and a NaN to
nothing: what the program compares asks it, a `requires` (GEN-3), and,
as CTRL-6 and TYPE-16 have it, a `switch` label's duplicates and a
delta's overlap. Each gives `None` where either
is not known, which is neither equal nor unequal. `ConstantValue::key`
is the text a target keys an instance by, one for each constant.

| A caller | Asks | Where a value is not known |
| --- | --- | --- |
| A type's identity | `declared::agree`: known to be the same | Not the same; `Unknown` agrees with any (ERR-9) |
| A field's conflict, a parent's argument | `declared::may_be_one`: not known to differ | No conflict |
| `requires` | `holds`: `equals` of the option's value and each operand | Not told for a generic parameter the call passes on: told for each instance a call that gives every argument makes (`instance_walk::instances_hold`). Not told for a constant not worked out: `requires.unmet` |
| A call's generic value argument | GEN-8 | `constant.failure`: its evaluation fails. `generic.argument_constant`: what is no constant, and one not worked out |
| A `switch` label | CTRL-6: `equals` of two labels | No constant: `switch.label_constant`. One not worked out is a label whose repeat is not judged |
| A delta's key, a tuple's index | TYPE-16: `equals` of two keys; EXPR-7 | No overlap, and the element's type not known |

Not done: an operation the reader does not work out (one given
configuration, a date moved by a tenor, a set's constant). The cycle check counts every field
default of a struct a constant constructs, given or not, and does not
follow the body of an anonymous function, which is not typed.

## Value expressions

The body of each value function, `const fn`, is read into a typed form,
`hgl_analyser::hir`: every local with its type, every expression with
its type, and a node wherever the source leaves a step unwritten, such
as an `i64` taken as an `f64`. It names no target. It is what the stages
after the analyser read; the syntax tree stays for the formatter.

It is the module `values` (`crates/hgl_analyser/src/values.rs`, the
driver): its `Typer` reads one body. `values/typer` holds the reader's
state and its undo (`Typer::mark`, `Typer::take_back`), `values/trial`
runs one tentative reading and takes it back (`Typer::trial`), and each part of
what it reads is a module of `values/`: `statements`, `expressions`, `symbols`, `calls`,
`arguments`, `inference`, `operators`, `candidates`, `selected_calls`, `requirements`,
`call_checks`, `constants`, `lifting`, `control`, `members`, `deltas`,
`fit`, `results`, `evals`, `node`, `endpoints`, `children`,
`capabilities` and `sizes`.

`Env` supplies the lexical tables, body kind and instance inputs by shared
reference. An anonymous body or membership trial uses its own environment.
The reader keeps the mutable state of the read, including the values and
calls learned inside a direct anonymous call.

Some syntax is read more than once: an argument that takes its type from
its place is tried as each candidate's parameter and read again as the
selected one's (GEN-5, EXPR-5), and an anonymous function given to an
operator is read under the call's template and again where the call is
committed (FN-17). `values/readings` keeps each such reading for the
construct being read, by its node, the type or template expected of it,
and the state it was read in: the environment with the instance's or a
membership trial's arguments (GEN-3, GEN-7), the modes, the flow, the
selection and result-sink state and the requirement tests underway
(GEN-10, GEN-16). A reading that changed nothing a taken-back reading
restores is pure, and stands for a later reading in the same state,
committed or not; one that changed something serves only a trial that
takes its reading back, which asks for the value and whether it was
reported. A reused reading spends none of the construct's allowance of
rereads (`reading.limit`). So a callback holding another such call is
read once for each level, not twice (#821, #1039).

An anonymous function given to a reflected pack takes the input types it
does not write from the call's arguments, by the same evidence that types a
bare function there (`Typer::reflected_template`, FN-17, GEN-34, #1466).
They complete the template before the body is read, so a kept reading goes
by them. Each complete choice of types is held to the `requires` before the
choices are compared, an operator's own and its candidate's alike. After the
first one refused, each conjunct is tested with one reading at a time and
prunes the search (`PartTest::of`). An `each` or an `any` over `arg_keys` of
the arguments is given that argument's entries alone. Any other conjunct, and
one that reads more of a pack, as `tuple<...Ps>` does, has both packs whole,
with the types still to be chosen unknown. One prunes nothing where it asks a
law or an operator, nests a view or a quantifier in another, or visits the
fields of a struct. What bounds every search is the construct's allowance:
each step after the first branch that failed, or after the first complete
choice, spends some of it (`SearchStep::again`, EXPR-5). An
operator reads the function under each candidate. One whose `requires` is
false of those types, or whose alternatives are ambiguous (GEN-34.7), is
left out first, without reading the body.

Two readings stand for one another more widely than their state's
equality. An operator call whose result is a closed scalar type that
every candidate gives, a comparison or `wrap<T>(values: T) -> i64`, is
kept by that type whatever its place: the place infers nothing and tells
no candidate from another, so a committed read where nothing or that
type is expected uses it, and a trial where another plain type is
expected has it fitted there. And of the requirement tests standing
where a reading began, the reading reads only what it looks up by key
(`repeat`, `known_answer`, GEN-13's counts, the answer cache); the
solver notes those lookups, and the reading stands under other tests
where they find the same. So a comparison of lists nested to any depth
and `wrap([...])` nested forty deep are judged, where each level tried
the level inside under each candidate's type. A call whose result its
place decides, `pick<T>(values: list<T>) -> T`, is read again for each,
and its nesting still meets `reading.limit`.

The pass is built form by form. So far it reads:

| Form | Rule | What is done |
| --- | --- | --- |
| A literal | TYPE-1, TYPE-2, LEX-11 | The type its form gives: `1` is `i64`, `@2026-09-03T09:30` a `civil_datetime`, with an offset a `datetime`, with a zone, and an offset or none, a `zoned_datetime`. A temporal literal's value is `hir::Temporal`, the parts it writes: a date, a time, an offset in minutes, a zone. Whatever reads the typed program has no literal to read again |
| `null` | TYPE-14 | The nullable type its place expects. Where the type expected has no `?`, or nothing gives it a type, it is rejected |
| A name | UNIT-10, GEN-13, UNIT-13 | A parameter, a local, a constant of a module (`ExprKind::Constant`), or a generic value parameter, with its type |
| A symbol | NUM-1, OPS-1, OPS-2, OPS-3, EXPR-10, GEN-5 | The call of the core operator it stands for, `add_` for `+`: its operands select one of that operator's value candidates, core's or a module's own, and the result is that candidate's. No candidate for the operands is a rejection. Configuration, `a /{zero: .error} b`, gives the call its named arguments. See "Symbols" below |
| `&&`, `\|\|`, `!` | EXPR-6, OPS-5 | Bool operands. Value code and hooks short-circuit a connective. Composition selects the core operator, lifting when given connections |
| A tuple, a sequence of values | EXPR-5, EXPR-9 | Their elements take the types an expected tuple, list or set gives. With none, a sequence is a list of the one type its values have: `f64` when its integer literals stand among `f64` values, and `T?` when a `null` stands among values of `T`. `[]` and `[null]` give no type, and are rejected |
| A sequence of pairs, `[key: value]` | EXPR-9 | A dictionary where one is expected (`ExprKind::Pairs`): each key is read as the key type and each value as the value type, and no entries make an empty one. With nothing expected the pairs are `sequence.context_type`: syntax alone selects no dictionary |
| A test against null | ERR-12, ERR-3 | `value == null` and `value != null` prove an immutable nullable parameter, `let` or loop binding is not null: in the branch the test holds for, in the right operand of `&&` or `\|\|` it guards, and from a branch that returns to the end of the block the `if` stands in. There the binding is read as its payload's type. A `var`, a saved bool and a test of anything else prove nothing |
| `let`, `var`, assignment | EXPR-3 | A local has the type written or its first value's. Only a `var` is assigned, with a value of its type, and it is read only once assigned |
| An assignment into a place, `point.x = 1`, `row[0] += 1` | EXPR-3 | `Stmt::AssignPlace`. The place is read as the expression it is, so a field or an element takes what it is said to be where it is read. Its root is a `var`, a `state`, a `cache` or `out`; a `let`, a parameter and an iteration binding are read-only all the way down. A compound assignment is the symbol with the place as its left operand. In a graph it is copy on write (EXPR-15): the same statement, held as an assignment to the `var` and to its category (CTRL-14) |
| `delta<T>` | TYPE-16 | `Type::delta` forms it: for most T another type of the language, and `Type::Delta` for a nullable, an `atomic<W?>`, a list, a set, a dictionary, a struct, and a T not yet known. It is formed where the type is written and again where a generic parameter is replaced, so `TimedValue<f64>` has a `value: f64`. A named type carries what it is declared as, `NamedKind`, so that this needs no look at the program. A trace's cell is `Type::trace_cell` of what the trace is of: its `delta<T>`, and for a tuple `Type::Delta` of the tuple, which names T where the tuple's delta would not, so that a cell written as a T is read whole (TST-5) |
| A delta's property, `change.added`, `change.value`, `change.bid`; its constructor, `delta<set<i64>>(added: {1, 2})`, `delta<i64?>()`, `delta<atomic<list<i64>?>>()` | TYPE-16 | `ExprKind::Field`, the property by its position, and `ExprKind::Delta`, each property given at its position and one left out empty or null. `Program::delta_properties` says what a delta has: a set's `added` and `removed`; a dictionary's `updated`, a `dict<K, delta<V>>`, and `removed`; a nullable's `value`, a `delta<V>?`; an `atomic<W?>`'s `value`, a `W?`; a struct's one for each field, a `delta<F>?`. A nullable's delta and an `atomic<W?>`'s delta are optionals of their own type, `Type::Delta`: a `delta<V>` is admitted where `delta<V?>` is expected and a W where `delta<atomic<W?>>` is expected (`Typer::admits`), and null is not, since null in a delta's place is nothing published. A trace's cell of a nullable or `atomic<W?>` type is read as the publication it holds (TST-5) |
| What a node publishes | TIME-7, TYPE-9, TYPE-11, END-3 | A window's result takes a V, which arrives, and nothing else. A `return` in a hook, an assignment to `out` and a source's `yield` take a complete value of the result, a V for an `atomic<V>`, or the result's `delta<T>`. `delta_value(input)` is the `delta<T>` of the input's type |
| `return`, `=> value` | FN-7 | Of the function's result type. A `return` with no value is rejected where a result is declared, and one with a value where none is |
| A call | EXPR-2, FN-4, UNIT-8, FN-7 | Of the value function its name is bound to. Each argument is given to a parameter, by place and then by name; one given twice, to no parameter, or too many is rejected, and so is a parameter left with nothing that has no default and no `?`. A temporal function is not called from a value function. A callee that names no declaration is read as any expression, for what it reads (FN-14), and one that is a value of a type, `plus_one(x)()` or `(1 + 2)()`, is `type.mismatch`: no value is callable |
| A construction | TYPE-5, TYPE-3, GEN-2 | Its arguments are named, each for a field the struct has, a parent's included, in any order; one with no name is rejected. A generic struct takes its arguments from `Name<...>`, from the type expected, or from the fields given. An abstract struct is not constructed |
| `Side.buy`, `.buy` | TYPE-7 | A member of the enum named, or of the enum the place expects: an annotation, a parameter, a field, a result, the other operand of a comparison |
| `Side(1)`, `Side("buy")` | TYPE-7 | The member of the enum that has the number, an `i64`, or the exact name, a `str`: one argument, by position. A constant that is no member's is `member.unknown`; a value of the run is checked where it is evaluated |
| `value.field` | EXPR-7 | A field the struct has, a parent's included, with the value's generic arguments in place |
| `base[index]` | EXPR-7, ERR-6 | An element of a list by an `i64`, of a tuple by a constant within its length, or the value a dictionary has for a key |
| An argument of a `const` parameter | FN-1 | What is fixed when the graph is built. In a graph any ordinary value is, and a connection is `connection.as_constant`. In a hook, a source and a value function it is a constant expression, of literals, enum members, generic value parameters and the enclosing function's own `const` parameters; anything else is `argument.constant` |
| `ok(value)`, `err(value)` | ERR-2, ERR-13 | A result of the complete `result<T, E>` the place expects, with the value read as its side's type. With no such place it is `result.context_type` |
| `is_ok(value)`, `is_err(value)` | ERR-3 | A `bool`, of one result. A direct guard on an immutable result binding proves its tag as a test against null proves presence, over the same paths |
| `binding.value`, `binding.error` | ERR-3 | The T, or the E, of a binding proved a success, or a failure. With no such proof, or on what is no binding, it is `result.required_variant` |
| `error(message: text, code: optional_code)`, `.message`, `.code`, `.context` | ERR-4, ERR-16 | An `error`, each part given by its name; the message a `str` and the code a `str?`. The context is an `error context?`, a type of this compiler's that source writes no name for: proved present by a null test on its binding, its `.node` and `.phase` are a `str` and its `.evaluation_time` a `datetime`. It and its parts take no assignment. A `code` written as a string literal is an accepted code of the module, or `error_code.unknown` (ERR-16); a code given any other way is not checked |
| A result given to a typed place | ERR-5, ERR-15 | A result place takes the whole result. A place for its success type takes the value or raises the failure. A nullable place for a non-nullable success of `result<T, error>` takes the value or null. A raise of a mismatched error type is `result.propagation_type`. |
| `capture(callable, args...)`, `seen.value`, `seen.error` | ERR-7 | In a graph, the call the first argument names, read from the same list less that name as the call itself is. It is bound with `let`, and read through `.value`, the call's output, and `.error`, an `error`, each a connection. Outside a graph, of no callable, or of a call that composes nothing it is `capture.phase`; `.value` of an outputless call is `capture.output_field` |

A value fits its place when its type is the one expected, when it is a
`T` where a `T?` is expected, or when it is a struct where an abstract
struct it inherits from is expected. An integer literal, under a minus
or not, is an `f64` where one is expected, and is written down as
widened (EXPR-5). A value that has a type is not converted: an `i64`
binding where an `f64` is expected is rejected. A `T?` where a `T` is
expected is read for its value and fails with `value.null` when null
(ERR-12). A fallible nullable success can require both a result read
and a nullable read (ERR-15).

What the pass does not read yet has no type, and nothing is reported of
it or of what uses it (ERR-9): `&&`, `||` or `!` given configuration,
an anonymous function's body, and a call of a name nothing binds or of
an operator that has a pack. The arguments of a call that is not
read are read themselves. After a form that is not read every `var` is
taken to be assigned. An operand that is a generic parameter has the
operations its declaration requires: see "Requirements" below.

A generic application that has been reported, `Box<7>(value: 1)`, makes
a value whose type is not known: nothing more is reported of it.

Each rejection has a row of the catalogue: `type.mismatch`,
`null.context_type`, `sequence.context_type`, `enum.context_type`,
`binding.unassigned`, `binding.immutable`, the five `argument.` codes,
`call.role`, `struct.abstract`, `member.unknown` and `operator.no_candidate`.

### Operator selections

`analyse_with_selections` returns the program and source-ordered
`selections::Call` records for operator uses outside generic bodies
(#1118, #1302). It omits compiler-supplied files. The usual `analyse`
leaves collection off. Neither entry point changes the diagnostic contract.

The values pass records the site before admission and the GEN-5 decision
before later call checks. The selected parameter and pack entry give the
literal reading. An `any` slot keeps the operand's own reading. Admission
counts distinct visible declarations, including those excluded by phase.
A GEN-6 operator default owns its independent calls once. Calls relying
on an enclosing generic parameter or requirement await GEN-7 reporting.
This includes bare callbacks whose FN-17 template depends on that parameter.
Where selection stops early, a separate reader checks remaining candidates
for payload and literal fits without spending the caller's reread allowance.
A generic default is read privately with its declared type. An operator that
takes no candidate there reads its operands again in the places that type gives
them, so a closed part keeps its request while an open one awaits its instance.
The results mark truncates observations on rollback. A pure cached reading
and a retained dependent callback replay their observations with their
typed expressions. FMT-5 conversions and OPS-12 comparison defaults carry
the rule that introduced the call. A concrete inequality default reuses
the equality decision in its checked core body. For TST-1, the instance
table temporarily retains that decision from the reread with the calling
module's test candidates. The report consumes it at the end of analysis.

`analyse_open_calls` asks the same records which calls another program could
redirect (CORE-11, #3721), for
[`hgl check --open-calls`](cli.md#calls-a-program-could-redirect). It also
observes generic bodies, once and as written, and the calls the report above
has no site for: `x += y`, a function given by name, an `expect`, an enum's
numbers, generic defaults and law identities. `Call::basis` says what settles a
call that is not decided once (GEN-7): the body's `requires`, a constant of a
pass (CTRL-16), or its cases, each with its request and decision in
`Call::members`: the passes over a struct's fields, the domains of a law, the
types of a membership, and the pack keys and spread lengths that
`values/open_cases.rs` tries. A trial has a reader of its own
(`Typer::observed_apart`): it spends nothing of the body's allowances, and
`Program::read_apart` puts back the tables it writes in the program. A case
that no instance is shown to have, `Basis::Supposed`, can show a call closed
and not open.
`open_calls.rs` then asks of each decision which step of GEN-5 could prefer
another candidate. A candidate's parameter has its operator's
type or is an `any` (GEN-6b), but an operator's own concrete type closes no
call yet; it does settle whether brackets are a list, a set or a dictionary.

### Symbols

The compiler has no table of what an operator admits. A symbol stands
for an operator of core's module (the generics chapter: "Syntax binds
these core identities independently of local same-named functions"),
and is read as the call of it (owner's direction of 2026-11-15 and
2026-11-16):

| Written | Read as | Recorded as |
| --- | --- | --- |
| `a + b` | `add_(a, b)` | The call of the candidate selected, marked as written with `+` |
| `-a` | `neg_(a)` | The same, marked as written with `-` |
| `a /{zero: .error} b` | `div_(a, b, zero: .error)` | The same: the entry is a generic value parameter's constant, and no argument |
| `a =={abs: 0.01} b` | `eq_(a, b, abs: 0.01)` | The same, with its arguments in the order they are evaluated (EXPR-13): `a`, `0.01`, `b` |
| `total += b` | `total = total + b` | An assignment of that call, marked as written `+=` |

So what `+` admits is what the candidates of `add_` declare: core's,
for numbers, strings, durations and instants, and a module's own, `impl
const fn add_(lhs: Money, rhs: Money) -> Money`. No candidate for the
operands is `operator.no_candidate`, citing OPS-1, or OPS-2 for a
comparison, and written with the symbol: "`+` takes no `str` and
`i64`".

A configuration's entry is checked as a call's named argument is
(EXPR-10): its name is an option a candidate declares, or it is
`argument.unknown`; given once, or `argument.duplicate`; a candidate
that does not declare it is not for the symbol; and what selects is a
compile-time constant (GEN-8).

Not read as calls:

| Form | Why | What stands |
| --- | --- | --- |
| `&&`, `\|\|`, `!` in value code and hooks | A connective evaluates its right operand only where the left does not decide (EXPR-6) | The symbol as written, with bool operands |
| An operand that is nullable | "null presence checks ... have their own language rules" | The symbol as written; a comparison is a bool |
| An operand of no known type | Nothing can be selected | The symbol as written |

A symbol is its call in every respect (owner's decisions of 2026-11-16
on hhenson/hgl_spec#51):

| Respect | So |
| --- | --- |
| Its operands are read as the call's arguments are | One with no type of its own, a `.member` or a sequence written out, is read again as the selected candidate's parameter: `xs == [1, 2]` beside a `list<f64>` |
| The type its place expects is requested of the candidates (GEN-5) | `let x: f64 = n + 1` selects the candidate for an `i64` and an `f64`. A link inside a chain is an operand, and is asked for nothing. `count += 1.5` asks for the `var`'s type |
| No candidate gives what the place asks | `operator.no_candidate`, as for the call: "`<=>` takes no `i64` and `f64` to give `bool`" |

What an integer literal is at a call, by name or by symbol, is settled
by the candidates' result and parameter types before their conditions
(GEN-5). Where one that gives the output requested takes every literal
as an `i64`, none is widened, so `n //{zero: .nan} 2` is rejected as
`n //{zero: .nan} n` is. Where literals are widened and candidates tie,
differing only in which, the one that widens every one is selected:
`let x: f64 = 1 + 2` is the candidate for two `f64`.

An abstract struct widens what an earlier argument decided (GEN-2):
`round == shape` compares two `Shape`, as `shape == round` does. What
the call writes, or its place expects, is not widened.

A parameter that may be omitted comes last (UNIT-8): one with a default
or a type written `T?` follows every parameter that has neither. The
`forms` pass checks it. Fields are declared in any order (TYPE-5): a
constructor names each field it gives, so a struct that inherits fields
places none of its own before or after them.

Its rejection is `default.order`, and a tuple's index that is no
constant or is outside the tuple is `tuple.index`.

The hgraph target writes a literal null default using the selected nullable
value parameter's concrete type, rather than its unresolved generic source
type (EXPR-5, TYPE-14, UNIT-8).

Control flow in a value function is read as it is written (CTRL-10 to
CTRL-12, FN-7). A block has the value of its last statement when that is
an expression, and so has the function's body, which returns it. An `if`
has a `bool` condition and the one type its branches have: a null branch
makes it `T?`, as does a missing `else`, and a branch that returns takes
no part. `for` binds each element of a list or a set, or a dictionary's
key and value; `while` has a `bool` condition; a `switch` selects on a
`bool`, `i64`, `str` or enum value and its labels are of that type. What
is assigned is followed along each path: after an `if` or a `switch`,
what every branch that does not return assigns, the coverage of an enum
or of a `bool` standing for a `default`; nothing a loop's body assigns; and a `var`
written `T?` from its declaration, where it is null. A function that
declares a result returns on every path, or is `return.missing`. The
typed body keeps blocks, `if`, the loops and `switch` as they are
written. Not read yet: whether a `switch` label is a constant. The warning
for a statement with no effect (ERR-10) is given once the program is typed
(`warnings.rs`).

`return case default:` in a `switch` returns `case` (CTRL-6). The builder lists
each `return` that takes a name with a label behind it on the same line in its
owner (`label_returns`), and `warnings.rs` warns of it (`switch.return_value`).
The form of the line alone decides, so nothing is analysed for it.

A call of a generic value function resolves each of its generic
parameters (GEN-1, GEN-2, GEN-8), from these in order:

| Source | Example, for `const fn same<T>(left: T, right: T) -> T` |
| --- | --- |
| What the call writes after the name, which may be the first of the parameters only | `same<f64>(1, 2)` |
| The type the call's place expects of the result | `let real: f64 = same(1, 2)` |
| The arguments, in declared parameter order (GEN-12) | `same(1, 2)`; in `same(right: 1, left: 2.0)` it is `left` that decides |

The first that says what a parameter is decides it, and every argument
is then checked against its parameter's type with that in place: in
`same("a", 1)` the `1` is a `type.mismatch`, and in
`let real: f64 = same(count, 2)` so is `count`, which is no literal to
widen. The call has the result's type with what was found in place, and
the typed body records what each parameter was resolved to. More generic
arguments than the callee has parameters is `generic.argument_count`; a
type for a value parameter, or a value for a type, is
`generic.argument_kind`. A struct's fields have no order of their own,
so a construction's say what a parameter is in the order written.

A parameter nothing resolves rejects the call as `generic.unresolved`
(GEN-8). A call read before its place is known, as an argument is, puts
the report off for a parameter its result names, which that place may
yet resolve. Once the enclosing call is settled and the place stays
unknown, the argument is read as one of which nothing is expected and
the report is made: in `same(repeat(1), repeat(2))` with nothing
expected, each `repeat`. It is not reported where something else was
reported for the call.

A named argument may give a generic value parameter of the function
(GEN-8): the name is looked for among the function's generic value
parameters and then among its parameters. What it gives is a
compile-time constant, or `generic.argument_constant`, and one whose
evaluation fails is `constant.failure`; it is held to
the parameter's type; it decides before anything is inferred; and it is
kept among the call's generic arguments, not its arguments. One given
among the generic arguments too, `scale<4>(n, factor: 5)`, is
`argument.duplicate`. A generic value parameter the call does not give,
and no argument's type says anything of, takes its default. So for
`const fn scale<const factor: i64 = 3>(value: i64)`, `scale(n)` has
`factor` 3 and `scale(n, factor: 5)` has it 5.

Any generic value parameter may have a default (GEN-2, owner's decision
of 2026-11-16 on hhenson/hgl_spec#52):

| Declared | Written | Read as |
| --- | --- | --- |
| `struct Window<const size: i64 = 3>` | `value: Window`, `Window(values: xs)` where nothing says the size | `Window<3>`. A struct with a parameter that has no default is still not named bare |
| `operator window<T, const size: i64 = 3>(value: T) -> list<T, size>` | `window<f64>(x)` | The output requested is a `list<f64, 3>` |

An operator's generics are resolved in GEN-2's order: what the call
writes, then what its place expects, then its arguments, and a default
where none of them says (GEN-8). The output requested is matched as far
as it is known, so `window(x)` asks for a list of three of any type.

A function's type pack is captured from a value pack or a tuple's element
sequence (GEN-10); explicit positional types constrain either capture.
Not read yet: the type of a generic argument written
after the callee's name, `scale<"wide">(n)`, against its parameter's; an
operator's own generic value parameter given by name.

A call of an operator may write the operator's generic arguments
(GEN-8). Where they settle the operator's result, that is the output
requested of the candidates: with `operator convert<T, V>(value: V) ->
T`, `convert<f64>(count)` selects the candidate that gives an `f64`.
What they say of the operands is not read yet.

A call of an operator by its name selects one of the operator's value
candidates (GEN-5, FN-3). The call is matched against each candidate's
own signature (GEN-6):

| Part of a candidate | How a call gives it |
| --- | --- |
| Its first parameters, which are the operator's, place for place | In position, or by the name the operator gives the parameter |
| An option that selects among candidates: a generic value parameter, `<const zero: Zero = .ieee>` | By its name |
| An option that does not select: a parameter after the operator's | By its name, or in position |

A name is looked for among the candidate's generic value parameters and
then among its parameters (GEN-8); a candidate has only one of the two
under a name, and across an operator's candidates an option's name is
one kind (GEN-6), or the candidate that declares the parameter is
`impl.option_kind`.

A candidate is admitted when its result fits the type the place expects,
each argument fits what it is given to, what the call leaves out has a
default or a type written `T?`, and its `requires` holds. A call that
names an option admits only the candidates that declare it; a name
neither the operator nor any candidate declares is `argument.unknown`.
Candidates may order their options differently, so which option an
argument in position is given to is judged candidate by candidate; only
what is wrong for every candidate is reported of the call itself.

A candidate's `requires` compares an option with constants,
`zero == .error` or `zero in {.ieee, .nan}`, joined by `&&`, `||` and
`!`. It is checked against what the call gives the option, or the
option's default: the candidate's, and for a parameter the operator
declares then the operator's. Constants are compared as the values they
denote: `1_000` is `1000`, a string is its contents, and an enum member
is the same written `.error` or `Zero.error` (TYPE-7). So
`ratio(a, b, zero: .error)` selects the candidate that is for `.error`,
and has its result type (EXPR-12).

What a call gives a generic value parameter is a compile-time constant
(GEN-8): a literal, an enum member, a generic value parameter in scope,
or an expression of those. Any other is `generic.argument_constant`, and
one whose evaluation fails is `constant.failure`. It
is kept among the call's generic arguments in the typed body, and is not
one of its arguments. What the call writes for it decides before any
argument's type does (GEN-2), and its condition reads the value so
resolved, the default only where nothing else said. Its own type may
name a type parameter, `<T, const fallback: T>`: the parameters decide
`T` first, and what `fallback` is given decides it where they do not.

A default is of its parameter's type (GEN-13). One that is not, as far
as how it is written says, is `type.mismatch` where it is declared, and
a call that would take it is not judged. Where the type names a type
parameter, `<T, const fallback: T = 2>`, the default is checked against
what the call resolves `T` to, and the candidate is not for a call
where it does not fit. Where it is a generic value parameter of the
enclosing function, which candidate it selects is known only where that
function is called, and the call is not judged here.

An operator's own requirement may say what its result is: `operator
convert<T, V, O>(value: V) -> O requires O in {T, result<T, error>}`.
With the generic arguments a call writes in place (GEN-8), a candidate
is admitted only when its result is one of those types, which tells
`convert<f64>(count)` from `convert<str>(count)` where the arguments do
not. `convert<list<B>>(values)` of a `list<A>`, `A` a struct that
inherits from the abstract struct `B`, has no candidate in core (OPS-6):
it is read as `ExprKind::ParentList`, of type `list<B>`, with no option.

A candidate with generic parameters is admitted with each resolved from
the call (GEN-2): from the type the place expects of the result, then
from the arguments in declared parameter order (GEN-12). Its `requires`
may say what a parameter is, `T in {i64, f64, str}` or `T == str`, which
is checked against what the parameter stands for. Among the candidates
a call admits the most specific is selected (GEN-5, GEN-12). Each of the
operator's parameters is compared with the other candidate's, part for
part:

| One candidate has | The other has | More specific |
| --- | --- | --- |
| A concrete type or a structure, `i64`, `list<T>` | A bare variable, `T` | The first |
| A structure, `tuple<i64, T>` | The same structure, `tuple<U, V>` | Whichever is in its parts: here the first |
| `tuple<i64, T>` | `tuple<T, str>` | Neither: each is more specific in one part |
| A concrete type, `i64` | A nullable variable, `T?`, which also takes an `i64` (TYPE-14) | The first: they are compared as the types under the `?` |

### Requirements

A `requires` may name an operator with the types it is supplied with,
and the result it gives: `requires add_(T, T) -> T` (GEN-16). It is
read from both sides.

| Where | Rule | What is done |
| --- | --- | --- |
| Where the requirement is written | GEN-16 | An operand supplies a type: a value, `answer(7)`, and a set, `answer({i64, str})`, reject at the operand (`constraint/requirement.operand`). A name that is no type is `type.not_a_type` where it is read (UNIT-10). An index built on a name nothing binds is `name.unknown` where it is read, with no `requirement.operand` beside it; one that indexes a bound name is a value |
| In the body of the declaration that states it | GEN-7, EXPR-2 | A call of that operator, by name or by symbol, whose arguments are of the types supplied is admitted, and is of the arrow's type. An argument is given to the operator's parameter by its position or by that parameter's name, `add_(rhs: b, lhs: a)`. One with no type of its own, a sequence or a tuple written out, is read as the type the requirement supplies in its place: `[a] + [b]` under `requires add_(list<T>, list<T>) -> list<T>`. The typed body records `Callee::Required` with the operator and the requirement's position: which candidate it is is selected where `T` is known |
| The same body, an operation nothing states | GEN-7 | Selected as any call is. `a + b` of two `T` finds no candidate and is `operator.no_candidate`. Under OPS-12, `a == b` also needs `eq_(T, T) -> bool` stated: neither the guarded native fallback nor the `compare_` default alone takes every `T` |
| At a call that selects the candidate that states it | GEN-16, GEN-5 | Tested with the candidate's generic parameters in place: `add_(f64, f64) -> f64` holds when one most-specific value candidate of `add_` takes two `f64` and gives an `f64`. A requirement names a value operation whatever declares it, a graph's included: core's OPS-9 has "Addition requires a value `add_(T, T) -> T`". It is tested as the call it names would select: the arrow is what the place expects, and a generic value parameter of the operator that nothing says anything of takes its default (GEN-8). Requirement probes keep every supplied result or nullable operand whole, consistently across concrete and generic candidates, containers, quantified requirements and generic functions, because `Callee::Required` lowering cannot materialize implicit reads (ERR-15) |
| At such a call inside a generic body | GEN-7 | The types still name the body's own parameter, `add_(T, T) -> T`: it holds when the body's declaration states the same requirement, and otherwise when a value candidate takes every type the declaration admits |

What answers a requirement is kept, so that a later stage can write a
generic body for the types of one call of it. A call of a declaration
that states requirements records an `Answer` for each, in the order
written, counting the constraint calls that hold wherever its
`requires` does: the condition itself and each side of an `&&`.

| `Answer` | When | For `fn sum<T>(a: T, b: T) -> T requires add_(T, T) -> T` |
| --- | --- | --- |
| `Candidate` | One most-specific value candidate takes the types (GEN-5). It has its own requirements answered with it | `sum(1.5, 2.5)` records core's `add_(f64, f64)` |
| `Stated(n)` | The types name a generic parameter of the declaration the call is written in, which states the same requirement as its `n`th (GEN-7) | Inside `fn twice<U>(v: U) -> U requires add_(U, U) -> U`, `sum(v, v)` records `Stated(0)`: a call of `twice` says which candidate |
| `Unread` | A predicate, or one for which no one candidate is told to be selected | `sum(true, false)`, which is rejected: the requirement does not hold (`requires.unmet`, GEN-3) |

A `Callee::Required` in the body carries the same position, so the
candidate it calls for one call of the declaration is that call's
answer at that position.

A `requires` that does not hold with the generic arguments it is given
is `requires.unmet` (GEN-3), reported where the function is called or
the struct applied:

| Where | What is told there |
| --- | --- |
| A call of a function | A membership or an equality of a type, a generic value parameter compared with constants, and a named operator requirement |
| A construction of a struct, its arguments written or found from its fields | The same |
| A type written that applies a struct, at any depth, in any declaration: a signature, a body, a struct's field, a constant's type | The same |

A function and a struct with no generic parameter are held to a
`requires` they state too. What cannot be told where a generic body
passes on a parameter of its own is told once the typed program is
whole, for each instance a call that gives every argument makes, at any
depth (`instance_walk::instances_hold`), and reported at that call: of a
struct a type in a generic declaration applies, and a generic argument
worked out from the body's own generic parameters, rejected
(`constant.failure`) where its evaluation fails there. A call
of another generic function in a generic body is judged where the body
is declared, by what its `requires` states (GEN-7,
hhenson/hgl_spec#144), and is not judged again for each instance. A call of an operator in a generic body whose
candidate the body's own parameters would select is judged once, where
the body is declared, under what its `requires` states (GEN-7): a named
operator requirement makes it the required operation; a membership
(`T in {i64, f64}`) authorises it where "each listed type has one"
(GEN-3), and each instance then selects its own
(`Selecting`, kept beside `Program` in `program_tables` and filled in
`values::selected_calls`, which `Program::make_instance` reads for the target);
otherwise it is rejected there. Only
the calls that reach one of those are followed, each instance once
however many calls make it, and at most the program's limit `instances`
(4096) of instances of one declaration from one call, whose arguments are
no longer than 65536 characters written out; a call whose instances go
past that is `generic.instance_limit` (GEN-13), for what is
past it is not told. The target makes no more than that many either
(`hgl_lower::instances`). What
is not told for a constant this compiler does not work out is reported
as not known to hold; nothing else that cannot be told is reported.
A generic parameter of the declaration a call is written in is no one
type, so a membership of it is not told there; a named operator
requirement of it is, by what that declaration states (GEN-7), a
struct's as a function's. A generic value is read however it is written (GEN-8): a
literal of any kind, an enum's member in any spelling, a constant's
name, after the callee's name or by name. One reader does that for a
call, a construction and a written type, so a spelling means the same
in each. A type that writes a struct's arguments is held to them, and
one that writes none to the defaults (GEN-2), which are read where the
struct is declared.

`Program::make_instance` puts the two together for a target with no
generics of its own. Given a declaration, the generic arguments of one
call of it, that call's answers and its other inputs, it makes the
instance once for its key and returns its `InstanceId`
(`values::instance_requests`, into the table of `instance_set`). The
entry holds the declaration's signature and
body with each generic parameter replaced by what it stands for, each
`Callee::Required` replaced by the call of the candidate that answers
it, each `Stated` answer of a call in the body replaced by what answers
the declaration's own requirement, and a generic value read as a value
replaced by the constant given (GEN-13). So a call in the returned body
names no generic parameter of the declaration, and asks for a whole
instance in turn. Nothing is analysed again.

The instance table (`instance_set::InstanceSet`, on `Program`) has one
entry for each `InstanceKey`: the declaration, what each generic
parameter stands for, the function given at each parameter of function
type (FN-17), the entries its packs hold (FN-8), the const inputs a
check reads (FN-1), what answers each requirement (GEN-16) and the test
scope (TST-1). A type in the key is its canonical text (`canonical`)
until types compare structurally (hgl-compiler#1041). Each entry keeps
what reading its body reported (`Faults`), so the instance walk
(`instance_walk::instances_hold`), the operator-default and
forwarded-pack walks and lowering read one reading of each instance
and its reports; none reads an instance's body a second time. Entries
are kept in the order first asked for. Analysis marks the table's end
(`InstanceSet::analysed`). The monomorphisation pass (`monomorphise`)
then makes, under the command's copy, depth and growth limits, every
instance the program asks for, its function specialisations (FN-17)
among them, before lowering starts. It reads an instance the checks
made and makes the others, and reports an error reading one of those
found once at each call outside every instance that makes it (GEN-7).
What the analyser reports does not depend on the command's limits; a
request past them is declined with its reason
(`Monomorphised::callable_limit`). The admission of services can depend
on them: a run that reaches a graph so declined fails where the graph
may call a service (SVC-11, `admission.graph_unmade`). No stage after
the pass makes an instance.

For FN-17, the pass forecasts copied targets, statements, expressions
and locals before making an instance. Queued requests share the callable
arguments in the checked code. The pass reads their keys before checking
the remaining budget and copies the arguments only for a new instance
that fits. By default a command allows 200,000 nodes
per request and 2,000,000 across the pass. Each new instance spends its
forecast once. Reusing a key or declining a request spends nothing.
The search continues with the remaining budget, including when it
resumes for service adaptors. The target of an eval is asked for as any
other call is: what its run is wired with (`run_wiring`, CEVAL-1) reads
the types of its signature and makes no instance.

What an instance reads again is what its declaration recorded
(`obligations`, GEN-7's instance entries I1 to I6 and I8 to I11). Each
obligation has its place and the instance input that makes it need a
reading: a test's candidates, a function given at a parameter of
function type, a type parameter bound to none or to `signal`, forwarded
pack entries, const inputs, generic arguments, a node's endpoint shape, or every
instance. `checked_instance` reads the body again where one needs a
reading. A typer that reads a body where it is declared records a use
of a selected result whose check the provisional type fails
(`Program::defer_to_instances`, I3) in place of rejecting it; every
instance then reads it, and reports at the call that makes it. A rule
that rejects a constant for its value records the use the same way
where the constant names a generic value parameter
(`Typer::defer_value_check`, I8): a repeated key or member, an enum's
member, a wake's duration, a tuple's index. A
membership trial types an argument that is a selected operator call's
result as the member's instance selects it (`Typer::trial_values`).

A call that writes the operator's generic arguments, `make<T>()`, is
the requirement those agree with (GEN-8): what the operator's signature
says of a parameter or of its result with them in place is what the
requirement says, part for part, and what the call does not write
agrees with any.

A requirement is of one call: an operator, the types supplied, and the
output asked, which is its arrow or, where the arrow leaves a generic
value parameter of the operator unsaid, the operator's default (GEN-8).
So `requires window(T) -> list<T, 5>` neither is the body's bare
`window(value)`, which asks for the default, nor meets a candidate's
`requires window(T)`.

Named requirements keep complete inference through
`Typer::output_requested`: what the place expects, the types supplied
in the operator's parameter order with an abstract struct widening what
an earlier one decided (GEN-2), the operator's defaults, each of its
parameter's type as resolved (GEN-13), and the operator's own
requirement of its result.

Outside a generic body, a value call uses
`Typer::argument_output_requested`: its result request keeps written and
contextual types, generic value options and types fixed by typed inputs,
while literal-derived types remain open for candidate-local fitting (GEN-5, GEN-6, GEN-8).
The complete public inference still checks dependent defaults (GEN-13),
result membership and reflected packs. Separate call metadata lets
`Typer::called` resolve inherited configuration defaults from the fitted
arguments (UNIT-8): fitting to `f64?` yields the `f64` payload type.
Generic-dependent literal calls use that same request separation (GEN-7),
and a concrete instance reread fits the literal as the written-out call
would. Membership admission records a provisional result type for the
existing consumer checks. For a literal call, rechecking reaches consumers
that the declaration already admits with its provisional `i64`; the supplied
sum of calls using a typed seed and a literal seed gives `4.5` in its `f64`
instance. Literal-free membership-admitted operator chains keep their
result consumers too. A membership trial types a literal-call result given
to another call or operator through nine calls below the outermost; a
deeper one can still reject in the declaration. A genuine contextual
output is retained before the preliminary input-derived type
(GEN-2). Fully concrete calls lexically inside generic declarations keep
their existing request; generic configuration-default metadata is unchanged.

Where two requirements name one operator with the same types and
different results, the call is the one that gives what its place
expects (GEN-5), and the first stated where nothing is asked.

A requirement joined to others by `&&` holds wherever the condition
does, and is one the body may use; one under `!` or `||` is tested at a
call and admits nothing in the body. A candidate's requirement may be
met by a candidate that states one of its own, so a test is bounded
eight deep: past that the requirement is not told, and the call is not
judged.

A candidate outranks another when it is as specific in every parameter
and more specific in one. One that nothing outranks is selected; two
are `operator.ambiguous`. A candidate's generic values and captured type
sequences specialize its signature before the operands are fitted.

An argument that is read as the type of its place, `null`,
`.member`, or a sequence or tuple written out, is tried against each
candidate's parameter, and what the trial reports is taken back. A
candidate that fits with no integer literal widened is taken before one
that needs it. An argument tried may hold a call that tries its own, so
the readings are counted for the whole function: past a thousand a call
that needs a trial is not judged, and the pass ends whatever it is given.
The typed body records the operator and the candidate selected. No
candidate is `operator.no_candidate`, and a tie `operator.ambiguous`.
A symbol selects as a call by name does: see "Symbols" above.

The five names `ok`, `err`, `is_ok`, `is_err` and `capture` are
contextual (ERR-13). As the callee of a call each is its form: the
resolver looks the name up nowhere, so it is no name the prelude is
waited on for, and the value pass reads the form before it asks what a
name is bound to. A declaration, import alias, parameter or local that
takes one of them is `name.duplicate`; a member may have the name.

What a guard proves is one list of facts (`Fact`): a binding is not
null, an input is valid, a result is a success or a failure. A
condition gives the facts that hold where it does and where it does
not, and a branch, the right operand of a connective and what follows a
branch that returns each read under theirs.

## Categories and tuple type packs

GEN-3 category keywords are separate constraint operands, admitted only
after `in`. Their predicate tests a nominal struct or enum declaration;
a nullable type, another composite or a native type has neither category.
A symbolic parameter uses category facts stated by its own declaration.
Conjunction collects facts, while disjunction retains only facts common
to its alternatives; negation does not identify every non-enum as a struct.
An `each` category bound also authorizes a forwarded tuple's generic call.
Unstated wrappers reject where declared (GEN-7).

GEN-10 tuple inference captures a sequence of element types into the
existing `TypePackArgument` table. Ordinary generic slots do not treat that
sequence as one tuple-valued type. `PackTypes::project` expands tuple
elements during ordinary and callback specialization, under the existing
type-size limit. Forwarded tuple captures retain their symbolic splice
position among fixed elements until the caller supplies the pack; the
ordinary type-substitution pass preserves that marker. A reflected callback
with an unknown suffix leaves the tuple's arity unresolved. Tuple forwarding
proves its requirements, separately from the deferred reflected-pack path.

## Compile-time laws and existential constraints

GEN-10 `any` checks pack entries in order. A positive conjunctive equality
can bind one unresolved generic from the first successful trial; failed
trials do not change inference, and bindings are solved to a fixed point.
A negated or disjunctive quantifier only tests resolved data. Empty `any`
is false, while empty `each` is true. Their bound types and keys remain
available inside nested written types.

`resolve` reads the form of a law predicate (`Law`, `predicate_term`), as it does
whether a name is in a type position (`type_position`), so that it calls
neither `laws` nor `read` (#2017, stage 4 of #1951); `laws` checks the laws.

GEN-18 law predicates read the public operator's property domains, not
its implementation's arithmetic. A plain or anonymous function has no
law. Only the bool generic default form may inspect a formal function
parameter (UNIT-7 and UNIT-8); an explicit option takes precedence.
`values/law_calls.rs` resolves the query's formal slot and reads its law
for function defaults, candidate defaults and requirements. A requirement
whose callee resolves to an ordinary operator remains a GEN-16 callability
test; the built-in spelling does not hide that binding.
A generic wrapper's body knows only its stated law requirements (GEN-7).
An unconstrained wrapper rejects even if separate candidates cover both
law values: neither is known to take every case. A wrapper may state a
positive or negative law, or give its own bool generic onward under a
membership in `{true, false}` (GEN-3); that membership's instances select
their candidates. This adds no runtime law evaluation or arithmetic
reassociation.

## Order

Nothing depends on the order the files are given in (UNIT-1). Where a
catalogue row reports the later of two, the order is the catalogue's: a
module's unnamed file, then its parts by part name; within a file, source
order.

| Problem | Where it is reported |
| --- | --- |
| Two declarations with one name | The later. The first keeps the name |
| A test helper with the name of a declaration | The helper, wherever it stands (TST-2) |
| A declaration with a name its module imports | The declaration, in whichever file the import is (UNIT-12) |
| Modules that import one another | Once: at the first import into the group, in its first module by path |

The other place is shown with the diagnostic, as "first declared here".

## Limits

`hgl_program::limits` holds the limits in one table: a name, a default and a
report each. A program carries their values, `Program::limits`, and the figures
that change only the cost, `Program::tuning`. The limits of `hgl_analyser` stand
beside their checks still, and move here later. A test holds this table equal to the code's.

| Limit | Default | When met | Code | Rule | What is reported |
| --- | --- | --- | --- | --- | --- |
| `instances` | 4096 | error | `generic.instance_limit` | GEN-13 | one call makes too many instances of one declaration |
| `type-weight` | 10000 | error | `generic.instance_limit` | GEN-13 | a type has too many types inside it |
| `argument-text` | 65536 | error | `generic.instance_limit` | GEN-13 | the generic arguments of an instance are too long written out |
| `type-nesting` | 256 | error | `generic.instance_limit` | GEN-13 | a type in the generic arguments of an instance nests too deep |
| `witness-paths` | 65536 | error | `generic.unresolved` | GEN-10b | one call tries too many types for what its `requires` asks to exist |
| `choice-origins` | 10000 | error | `generic.choice_limit` | GEN-14 | the generic and comparison readings of one expression keep too many nodes |
| `choice-origins-per-node` | 16 | error | `generic.choice_limit` | GEN-14 | the generic and comparison readings of one expression keep too many nodes for its length |
| `choice-visits` | 10000 | error | `generic.choice_limit` | GEN-14 | the generic and comparison readings of one expression visit too many nodes |

`choice-origins-per-node` is what each written node of the expression adds to
`choice-origins`. Each node also adds the parser's nesting limit to `choice-visits`.

The reports of these checks keep their own words for now, and no command sets a limit yet.

Each check of an instance's argument length or type nesting, and each count of
the instances of one declaration, reads the program's value. These still read
the default: the type weight; the bounds of `hgl_analyser` on other work that
take the number of `instances` or `type-nesting`, such as trials, passes, pack
entries, walks over several declarations, the search of a whole test or
application for what a dispatch chooses from, and walks of a struct's fields
that report no limit; and the `choice-` rows, as the body tree is built before
there is a program.

## Prelude

Every module sees the public declarations of core's mandatory module,
`core`, without importing them (UNIT-11). The module is source like any
other: core's `hgl` directory is given among the source roots, and a
program given without it has no prelude. When the program has it, a name
nothing nearer binds is its public declaration of that name, an operator
candidate finds its operator there (GEN-4), and outside it no
declaration, import alias or local takes such a name (UNIT-12).

A name that nothing binds is rejected, `name.unknown` (UNIT-10): a
local, a parameter, a generic parameter, a declaration, an import and
the prelude are all there is to bind one. The report of an unknown name
notes the one that was probably meant, where just one is near. A pass says
only what could stand there; `near_names` looks for it once the reports are
final, with a fixed allowance for the whole analysis. An `impl` of an operator that
nothing declares is `impl.unknown_operator` (GEN-4). Over core's own
source and its conformance cases there is none. Core declares the public
endpoint functions. The analyser recognises endpoint forms such as the
`valid` and `modified` selectors and `scheduled()` in a node (TIME-9).
A call to core's `is_active` follows ordinary name and argument binding.
The resolver leaves the language forms `types(Ts)` and `schemas(pack)` to
their own checks (GEN-9, GEN-10). Value checking rejects a borrowed schema
view in an ordinary value context. A program without `core` has no prelude.
Its unbound names are listed in the analysed program.

## Leaving declarations out

A file may be given with a list of declarations to leave out, and the
program is analysed as if they were not written. A test runner checks a
rejection case that way (TST-13).
