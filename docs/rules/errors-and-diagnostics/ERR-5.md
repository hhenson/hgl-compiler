## ERR-5

analyser: partial

- A place that needs the value of a result records where a failure goes. A value function returning a result requires the same error type. In other phases only `error` can be raised (`result.propagation_type`).

lowering: partial

- Says of each value function which contextual reads in its `expect` lines and its body end it with its own error (`hgl_lower::code::Function::propagates`), and whether a false line does (`raises`, FN-20, #3782). Tested in the golden `functions` and `tests/check.rs`.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- C++ returns the original error from a fallible value function. In a `when`, `start`,
  `stop` or source body, at graph build, and in test or application statements, it
  raises the error at the HGL read.
- Writes propagation in a `while` condition, an omitted callable default and a value
  expression block, as well as in an ordinary graph-building branch.
- Evaluates the ordinary work of every temporal branch and mapped function in wiring,
  so a failure there ends the run before its first cycle, also where no child is ever
  made (FN-3, RUN-4, #2429). This includes `switch.unmatched` from an ordinary switch
  (CTRL-6, #1501).
- Left: not itemised; the target reports each form it does not write.

hgl-rust: partial

- The hand-wired dictionary retains completed writes when evaluation fails. Generated dictionary writes remain open.
- Generated value code raises a failure as that of a function's own `result`, and a node
  fails at the line that reads the value (`nodes::outcomes`, #5191).
- Left: a default that can raise a failure, where the function that declares it or the
  caller gives a `result`. It is reported, as hgraph has no catch for it in the caller.
