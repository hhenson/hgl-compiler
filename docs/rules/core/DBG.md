## DBG-1

hgraph: partial

- Core's candidates write and flush one line to the program's standard output where the
  call is executed. The line stays separate from publications and test outcomes. The
  bytes are checked against Core's record of each case (`hgl_cli`'s `hgraph/formatting.rs`).
- Left: a graph call that lifts the value candidate (#1570, DBG-2).

hgl-rust: partial

- A line is written and flushed where value code or a node calls it, and by a node where a graph calls it.

## DBG-2

hgraph: partial

- Writes Core's graph and start candidates as it does any node: a line in each cycle an
  argument ticks, and with no arguments, no trigger and an option given, one line at each start of
  the graph or child. With none of these, the value candidate writes while the graph is wired.
- Left: an argument that is no `i64`, `f64`, `bool` or `str` selects the value candidate,
  lifted, which is not written (#1570).

hgl-rust: partial

- Writes a line in each cycle an argument ticks, over scalars, and over an enum, a set, a
  dictionary of scalars or of tuples, a tuple or a fixed list. So it does over a type whose text
  needs a `convert` of the program's, such as a struct or a dictionary of structs: Core's
  specialization then stands in the program's crate (GEN-16, #5308). Test:
  `a_line_of_a_type_of_the_programs_is_written_in_its_crate`.
- With no arguments, no trigger and no option it writes one line as the graph is built. With an
  option and no trigger each start is one occasion to print, which `sample` counts: 1 writes the
  line, a greater rate skips it, and one below 1 fails at the start with `numeric.out_of_range`
  (DBG-4, FN-3, #5310). Tests: `hgl_rust`'s `graph_code`.
- A line of what follows an early `return` is written once as the graph is built, though two
  branches have a copy of it (CTRL-5). Test: `what_follows_a_return_prints_once`.
- Left: a dictionary whose entries are or hold a fixed list.

## DBG-3

analyser: done

- The value candidate forwards the pattern and both packs through the FMT-9 checks.
  An explicit `Marked<T>` retains the mark exception.

hgraph: done

- Value functions and handlers execute Core's line write at the call.

hgl-rust: done

- Value functions and handlers write at the call, with the mark of a `Marked`, also where the
  text needs a `convert` of the program's (DBG-2).

## DBG-4

hgraph: partial

- `sample` writes the nth line, the 2nth and so on; one below 1 fails as the graph starts, with `numeric.out_of_range`, and no line is written. At a start it counts that start alone.
- Left: `print_delta`, which Core does not declare yet (hgl_core#423).

## DBG-5

hgraph: done

- An argument with no value is written `<not valid>`; with `require_valid: true` no line is written until every argument is valid.

## DBG-6

hgraph: done

- A marked place writes `*` before its value where its argument ticked in the cycle.

## DBG-7

hgraph: done

- The lines of one cycle stand in the order their nodes are evaluated, a node after those it reads, and the trace is that of the program without them. Independent map members print whole lines in either order (MAP-12, `child_sinks`).

## DBG-8

hgraph: partial

- Writes Core's trigger candidate: a line in each cycle the trigger ticks and in no other, with or without arguments.
- Left: arguments of other types than `i64`, `f64`, `bool` and `str` (hgl_core#423).

hgl-rust: partial

- Core's trigger candidate writes a line at each `sample`-th tick of the trigger that `require_valid` admits, with or without arguments (#5311).
- Left: what the `hgraph` entry lists.

## DBG-9

hgraph: partial

- Writes Core's HGL candidates on `format` and `write`; `require_valid` is false unless given. The sentence that begins "Proposed:" is implemented as written, in Core: the graph and trigger candidates call what `format`'s call, so a program's candidate of `format` changes no line.
- Left: `print_delta` (DBG-4).
