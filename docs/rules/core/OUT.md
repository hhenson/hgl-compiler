## OUT-1

hgraph: done

- `write` selects standard output by default or standard error with `.err`. A value function or a node handler writes the given bytes to that stream. The run's publications remain in its independent record. `hgl run` passes each stream to its own, and prints the record after the program's output, on a line of its own (`hgl_cli`'s `hgraph/application_output.rs`).

hgl-rust: partial

- A value function and a node write where they call it, and a graph's call over a connection is a node. The stream of that is one the call names.
- Left: a call with no connection as a graph is built.

## OUT-2

hgraph: done

- `flush: true` flushes the selected stream before `write` returns.

hgl-rust: done

- The same of each call that the target writes.
