## FMT-1

analyser: partial

- Direct native calls take a constant `str` pattern followed by positional and named packs. A generic value pattern and dependent argument types are checked together at their concrete call.
- An enclosing function can pass or capture an ordinary `const` parameter as the pattern. A generic value body carries the demand through deferred operator selection to the concrete call (FN-1, #695, #704).
- A `const` parameter given beside forwarded packs, `format(fmt_str, ...args, ...kwargs)`, through forwarding calls, generic relays given a pack entry, and candidates an instance selects, is an input of each instance whose body reads it at compile time, and is read there with the entries (FN-19, #706). So is one an enclosing value function, node, graph, option or operator candidate gives with its own `const`.
- Left: the graph and diagnostic candidates (#368, #434).

## FMT-2

analyser: done

- The pattern is split into literal text and positional or named places. Doubled braces become literal braces.

lowering: done

- Both writers receive literal text and places bound to evaluated arguments in `Value::format`. The plan records payloads, marks, options and clock sources (FMT-7 to FMT-9).

## FMT-3

analyser: partial

- A direct value call is checked for braces, missing and unused arguments, and specifiers. A dependent string is checked in its concrete instance. Diagnostics use `format.syntax`, `format.argument`, `format.unused` and `format.specifier`.
- The current compile-time pattern reader builds up to 64 KiB of text per result. The hgraph target declines calls whose patterns exceed that support limit (#695). A chain of 70 module constants, each the one before it, gives a pattern (UNIT-13). The helper reader spends a step of its bounded read on each constant that only names another, so a longer chain can be declined there.
- The analyser checks demanded const inputs and concrete argument conversions after selecting the value candidate. GEN-7 reports failures that depend on the instance at its outside call. Lowering uses the same concrete values to select the checked body.
- A pattern reached through forwarded calls is checked in the instance the entries make, and a failure is reported at the call outside every generic body that makes it, with the code of the same direct call (GEN-7, #706).
- The same conditional demand reaches calls through a named operator requirement and an indexed pack entry (#710, #755). A selected candidate that only returns the pattern at run time does not require its compile-time value.
- A pattern that `map` hands to a named callback's `const` parameter is checked in the callback's instance: written at the `map`, given through the enclosing function's `const`, or captured by a callback that a forwarding call is given (MAP-2, GEN-7). A callback with a pack of its own is not followed. Tested in `forwarded_callbacks.rs`.
- Module constants produced by nongeneric string helpers with explicit arguments or immutable local declarations followed by a returned expression are checked after typed helper bodies are available. Every written module-constant root, including dependencies in dead branches, is proved independently (UNIT-13). Existing typed/source folds and their limit outcomes retain priority over the helper fallback. The same values reach forwarded concrete instances.
- A constant dictionary literal is normalized and its last entry for a constant key supplies the pattern, including through a const dictionary parameter (EXPR-7, EXPR-9, FN-1, #761).
- Left: patterns made by general constant function evaluation (#695); effects, mutation, loops, recursive or generic helpers and helper defaults remain outside the bounded reader.

## FMT-4

analyser: partial

- A specifier is checked against the argument's type at compile time.
- The zero flag on `bool` or `str` and the integer `c` specifier reject with `format.specifier`. Boolean width and alignment, including an explicit fill, still apply.
- A pattern that is a module constant the first read could not work out is checked once it can be: in a body, a default, a constant, an `expect` condition (FN-20), a test, an application's store and run statements, and each reading of a directly invoked anonymous function in any of them (`values/format_calls.rs`, tested in `expectations.rs`).

hgraph: partial

- The hgraph target gives primitive fields to pinned fmt with compiled specifiers. It emits checked chrono directives with fractional truncation on `%S`, `%T` and `%[S]`, duration totals and padding on the whole field.
- Boolean width and alignment without the zero flag use the pinned fmt formatter.
- A `str` at `{:?}` uses the same HGL literal writer as a string inside a collection (FMT-5).
- Plain string fields and temporal fields measure width (and string precision) in Unicode code points. A default `f64` field applies its sign and layout to its FMT-5 text, including with zero or absent width. Both NaN signs start from `nan` (OPS-6).
- A width or a precision has at most ten digits, zeros before it among them, as fmt reads it; one with more rejects with `format.specifier`.
- Left: the alternate `#` form of an `f64` with neither a letter nor a precision, and width or precision combined with `?`. Where an `f` precision asks for more than 767 digits, counted from the first that is not zero, the text has too few of them, and so with `#` and `g` for a number below 1: fmt 12.1 makes 767 at most.

hgl-rust: partial

- The compiler reads each specifier with `hgl_value_rules` and gives the program a constant. A program parses no pattern. This holds for `i64`, `f64`, `bool`, `str`, `date`, `time`, `datetime` and `duration`.
- Left: a width or a precision beside `?`, which is reported by name.

## FMT-5

analyser: partial

- Core declares a native value candidate for `convert<str>(Type)`. Reflected generic arguments use ISO dates, times with seconds and nonzero fractions in six digits, UTC datetimes and largest-unit tenors (TYPE-18, TEN-9). Test `reflected_temporal_arguments_use_value_text`.

- A user type uses its selected `convert<str>` and rejects if there is no candidate.
- The implicit conversion tests value candidates in every formatting context. When a rejected conversion has a recorded repeat with a known candidate, the diagnostic names the candidate left out and the requirement chain, including when the module pattern is checked late (GEN-16).
- Core HGL candidates admit growing/fixed list, set, dictionary and tuple text, and list, set, dictionary and tuple delta text, when each written member has its FMT-5 text. A member without an infallible text conversion rejects at the call, including inside a nested tuple. Formatting and named requirements retain a selected tuple conversion's type pack.
- The formatter rechecks a selected unsized list converter using the ordinary fixed-list argument fit (TYPE-10), including for a fixed list nested in another list or held in a nullable.
- A nullable field checks the text conversion of its payload type. The target writes that text when present and `null` when absent.
- Left: struct text candidates (#751).

hgraph: partial

- A Type value converts to its canonical diagnostic spelling, including fixed collection sizes, generic arguments and nullable suffixes (TYPE-18). Generic-type diagnostics share that one spelling: a constant argument is written by its canonical value, `W<5m>` for `W<300s>` (a duration as FMT-5 writes it, in its largest units: `1h30m`, `1s500ms`, `-250ms`, `0s`) and `Scaled<1.0>` for `Scaled<1>` of a `const k: f64`, with the source text where no value is known (#909).
- Enum arguments display their declared enum name, independently of their qualified identity key.
- Value defaults are written in Core's scalar forms. Ordinary Core HGL candidates assemble growing lists, fixed lists, sets, dictionaries and tuples in traversal order, select each member's conversion, quote and escape strings and render absent members as `null`. Tuple text preserves the singleton comma (EXPR-8).
- The empty tuple's text is `()`, from Core's zero-member candidate (hgl_core#235).
- The runtime's value text for a duration (`hglrt::text_of`) uses the shared default formatter, so a compound value writes every unit it needs, largest first (`1m30s`, `1s500ms`), zero is `0s`, and a negative value has one leading minus (`-1h30m5s`) (#1725).
- The runtime's value text (`hglrt::text_of`), which a failing trace, an application's output and a recorded trace show, writes sets and dictionaries in braces, `{1, 2}`, `{3,}`, `{,}`, `{"a": 1}` and `{:}`, and leaves out a delta's empty properties, `delta<set<i64>>(added: {1, 2})` (EXPR-9, #4063). It orders the members of a set and the entries of a dictionary by their text, and the positions in a list's or a tuple's delta by number. The Rust engine's record of a set or a dictionary has the same form.
- Collection and tuple delta text is assembled by Core HGL bodies using the concrete Type-query constructor prefix (TYPE-16/18), omitting empty/null properties and preserving non-null sizes, iteration order, quoted strings and selected nested/member conversions. Ordinary HGL calls and loops lower these bodies.
- Left: struct text candidates (#751).

hgl-rust: partial

- The Rust engine writes scalar, nullable, list and tuple text, quoting nested strings and preserving the singleton comma. Its civil datetime literal and concrete struct text are engine output only.
- `format` and `convert<str>` in value code write the FMT-4 types, a `tenor` by core's native conversion (TEN-9), a member of an enum, a nullable, and a list, set, dictionary or tuple part by part, each by the conversion that its type selects (`hgl_lower::text`). A value of any other type uses the program's own `convert`. Any other type is reported by name.
- Left: a delta, an `error`, a result, a `Type`, and a tenor on a connection or as a setting of a lifted call (TEN-9).

## FMT-6

hgraph: partial

- A graph call with a temporal `i64`, `f64`, `bool` or `str` positional or named argument selects Core's HGL candidate by default, with `require_valid` true: it ticks in each cycle an argument ticks, once every argument is valid. The candidate observes input validity and tick state each cycle (GEN-5 ranks it above the value candidate where the call has a temporal argument).
- Any other argument type lifts the native value formatter (FN-11), publishing text at every admitted evaluation, including an equal result.
- A call that gives `{trigger: beat}` selects Core's trigger candidate, which declares the option with no default (GEN-6): it ticks in each cycle the trigger ticks and in no other, with or without arguments, and not at graph start.
- A call with no arguments, no trigger and neither `sample` nor `require_valid` is all-scalar (FN-6): its constant text publishes once at graph start (FN-3).
- A call with no arguments that gives `sample` or `require_valid` selects Core's start candidate. With a `sample` of 1, the default, the node writes once, as the graph starts, with that cycle's `{engine_time}`. With a larger one it writes nothing (FMT-8).
- An all-scalar call that requests `{engine_time}` runs once at graph start, even with no options or trigger.
- Left: the other argument types (#434). The lifted value candidate binds `null` for a nullable argument that is not valid and writes that value, rather than withholding text until the argument is valid as FMT-6 requires.

hgl-rust: partial

- A lifted call of the native value formatter is a node that writes its text at every admitted evaluation, an equal one too. Calls share a node only where their patterns, and the types and values of their constants, are equal (FN-3, #4578).
- Core's graph candidate, which a call with a temporal `i64`, `f64`, `bool` or `str` selects, is a written node with its clock and its check at the start.
- A lifted call takes a set, a dictionary of scalars or of structs, an enum, and a struct, tuple or fixed list once every part is valid.
- A call with a `trigger` counts the ticks of it that `require_valid` admits, and gives a text at each `sample`-th of them, with or without arguments (#5311).
- A call with no arguments that gives `sample` or `require_valid` selects Core's start candidate: with a `sample` of 1 it gives its text once, as the graph starts (FMT-8).
- Left: a call with no trigger, no arguments and neither of these options, a `?` connection, a list that grows, and a dictionary whose entries are or hold a fixed list.

## FMT-7

hgraph: done

- A `Marked<T>` renders its payload with the payload's specifier or uses `not_valid` for an absent payload.

hgl-rust: partial

- The same in value code. Left: a `Marked<T?>`.

## FMT-8

hgraph: partial

- The lifted native value candidate formats a collection whole when it ticks. Explicit `Marked<T>` values retain the value formatter's existing tick-prefix support (FMT-7, FMT-9).
- The HGL graph candidate, selected by default for scalar inputs, forwards positional and named input endpoints to the private renderer with the two text options. A wire-time scalar bound to a temporal input supplies a one-publication endpoint (FN-3).
- `sample` gives the nth text, the 2nth and so on, counting the texts `require_valid` admits, or the trigger's ticks with a trigger. A value below 1 is not rejected where the call is compiled: 0 fails the node as it starts (`numeric.out_of_range`).
- With a trigger, the arguments are passive inputs: a marked place marks one that published in the trigger's cycle, and `require_valid` holds the text until every argument is valid.
- Left: `print_delta` and collection deltas, and the other argument types (#434).

hgl-rust: partial

- `require_valid`, `not_valid`, `ticked`, `sample` and `trigger` of a call over scalars. A `sample` below 1 fails as the graph starts.
- Left: a call with no trigger, no arguments and neither `sample` nor `require_valid`, and `print_delta`.

## FMT-9

analyser: partial

- Value calls admit `{wall_time}` and reject `{engine_time}` with `format.argument`. A marked place accepts `Marked<T>`.
- An argument a call of core's public `format` names `engine_time` or `wall_time` is `format.unused`, at the key, in a value and in a graph call.
- A native call from a graph admits `{engine_time}` as a reserved datetime place; it consumes no supplied argument and uses datetime's checked specifiers. The checked place lifts the value candidate even without temporal arguments. Escaped braces leave the call scalar.
- The analyser types a module constant's pattern helpers before graph calls so `{engine_time}` affects candidate selection (GEN-5) and constant arguments (FN-3, UNIT-13).
- Trace cells and const arguments supplied to an eval remain value code and reject `{engine_time}` (TST-3).
- Core's private `_format` takes the graph node's injected `Clock`. The private `_format_value` checks forwarded packs like the public value candidate, including in `debug_print` (DBG-3).

lowering: partial

- A lifted native format call keeps its checked plan in value code (`hgl_lower::wire::lifting`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- `{wall_time}` reads the process clock. A marked place writes the configured tick prefix when its argument ticked.
- A lifted native format call reads `{engine_time}` from its node's output endpoint, once per call, with the checked pattern retained through lifting.
- `_format_value` uses the public value renderer. The graph formatter `_format` reads the supplied clock's evaluation time once when the pattern requests it, and checks each requested endpoint before reading its payload. Only a marked place queries modification. An invalid input renders the configured replacement. A trigger candidate renders only in its trigger's cycles.
- Left: not itemised; the target reports each form it does not write.

hgl-rust: partial

- `{wall_time}` reads the process clock, once for all its places. A clock outside the years of a datetime fails the text with `numeric.out_of_range` (TYPE-2). `{engine_time}` is the time of the cycle, in a lifted call and in Core's graph candidate. A marked place writes the tick prefix.
- Left: `{engine_time}` in a call with no connection, but for a `format` that gives `sample` or `require_valid`.
