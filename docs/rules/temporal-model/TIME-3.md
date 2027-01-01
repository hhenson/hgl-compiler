## TIME-3

analyser: partial

- A `when` inside another block is rejected
- A `when` whose header has no `valid` selector alone or as a top-level conjunct runs with every temporal input valid; one that has admits those its selectors name
- `valid(out)` names no input: it stays in condition order (EXPR-6) and leaves default input admission intact. `valid(out, a)` requires both before checking conditions (#2392, #2496, #4814).
- A header that is `scheduled()` alone, in parentheses or not, admits none, and one that is `modified([])` alone every input
- The analyser records admission in `hir::Header` for lowering and for checking reads in the header and body. Core's `valid` through an alias, `c::valid(a)`, is a selector. A selector in a configured `&&` leaves the default admission in place (EXPR-20). Tests: `nodes`, `examples.configured_values`.
- The record is learnt by reading the header once with nothing admitted, and that reading is taken back with its activation findings and what it spent of the hook's rereads: one more reading of each header, with no bound of its own, so a header's reads are judged by its record however many handlers come before it
- `modified(a, b)` names the inputs it subscribes to, and `modified([])` none: where that leaves the handler dormant, the selector is warned of (`node.no_activation`) and the source accepted; `@suppress_warning("node.no_activation")` before the function acknowledges it
- `modified([])` is that selector alone or as a top-level conjunct of its header; read as a bool, in a body or under a negation or a disjunction, it sets no subscription, and is not warned of
- A sequence that names inputs is no selector's form (`endpoint.argument`)

driver: done

- Build, run and test commands report the surviving program's warnings on standard error. Reused native builds replay the warnings stored with the build.

lowering: partial

- Stores wake, validity, publication and remaining condition guards in test order. Validity includes every required input in header order (#3296).
- Preserves the inputs of a question in written order. In a handler selected by `modified([])`, the same question in its body gives literal true (#3556).
- A boolean `modified([])` outside that body observes passive fixed lists too (#4864).
- Stores each executable handler's selector and required inputs in `Lowered::nodes`. Omits a timer-only handler when no timer is injected. A mixed empty and named selector remains a refusal (#3002).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Runs eligible handlers in source order and stops on return. Filters scheduled and
  modified-input wakes and applies each handler's validity requirements. Ordinary
  block expressions can run in handler conditions.
- With no temporal inputs, `modified()` is false and `modified([])` true in
  a scheduled handler. A held input sampled on branch entry or on a whole
  list switch counts against `modified([])` outside its selected body (#4864).
  Tests include `demo.wake_sources`, `demo.branch_samples` and `probe.list_whole_selection`.
- A `when valid([])` reader sees the loss when an outer `if` selects an empty
  inner `if`, also after an unrelated failure (CTRL-13, ERR-8, #5358).
  A forwarding input that stayed empty through the failure leaves a due
  alarm its cycle (TIME-11).
  Tests: `demo.branch_samples`, `demo.wake_guard`.
- hgraph also evaluates a node for what is no wake: a list with no valid
  position given another size, a branch's input that holds nothing at entry, a
  switch between entries with no value. A node with an `expect` line that reads
  an input, or a handler with no `modified` selector, leaves such an evaluation
  before either runs, unless an input it subscribes to lost its value
  (CTRL-2, FN-20, TIME-10, #2053, #2089). So does one whose `modified` selector
  names an input a hook can passivate, or stands after another condition: a
  passive publication is no wake, and the condition could fail (END-5, #2852).
  The check still applies when one part keeps a struct, tuple or fixed list
  valid while another vacant part changes size (END-7, #2917).
  END-5 and END-7 have the wakes of nested parts (#4407, #4469, #4518).
- hgraph unbinds each part of a struct, tuple or fixed list whose reference
  comes to designate nothing, and does not tell the reader of the whole. Where
  the node keeps a loss record of the input, it observes the parts too once it
  holds a value, so moving a key to a missing entry wakes it (TIME-10, #5356,
  `demo.missing_quote`). A node keeps one of each input not required valid, if
  it has a timer, an `expect` line that reads an input, or a handler that does
  not first ask for its wake. The loss is one wake: a later alarm is none.
- Left: that wake in a node with no loss record, such as one whose only
  handler is `when modified(q) && valid([])`.
- A struct, a tuple or a list of them with no valid part has no value (END-7),
  though hgraph reports one as modified, or as held before, once a write reached
  it. Resizing a list in it, clearing it, or a switch from it to another with no
  value wakes nothing and leaves a due alarm its cycle (TIME-11, #2899).
- Growth from a published empty list to vacant positions delivers the loss
  after a skipped evaluation. Growth of an unpublished list in a struct
  remains quiet (END-7, ERR-8, #2982).
- An unrelated captured failure leaves an empty designation or a switch
  away from a target publishing for the first time quiet (TIME-10, ERR-8,
  #4360). Tests: `demo.wake_guard`.
- A failed key read that attachment handles interrupts no evaluation. A later
  switch from a target publishing for the first time to one with no value is
  no loss (CAP-6, ERR-8, #4420). Tested in
  `runtime/hgraph/tests/timing_run_tests.cpp`.
- Left: Reports a handler guard that needs preceding statements, validity checks of
  unsupported endpoint forms, and `modified([])` combined with another modified
  selector.

hgl-rust: partial

- The plan groups readers by output leaf. A write or loss wakes only readers
  of that part and of the enclosing value (#4547).
- `when modified(p)` observes the loss of a part when the composite stays valid (END-3, END-4).
- Runs generated scalar handlers in lowered order. The engine skips passive
  input publications and cycles with no wake. A return skips later handlers.
  The generated records for gated, both and quiet match hgraph's.
- A node with only `modified([])` and no timer has no active input or runnable
  handler. A resultless node with this selector still retains its inputs.
- Left: timer wakes, switched inputs, reference views and other composite endpoint views.
