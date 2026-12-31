## OUT-1

hgraph: done

- `write` selects standard output by default or standard error with `.err`. A value function or a node handler writes the given bytes to that stream. The run's publications remain in its independent record. `hgl run` passes each stream to its own, and prints the record after the program's output, on a line of its own (`hgl_cli`'s `hgraph/application_output.rs`).

## OUT-2

hgraph: done

- `flush: true` flushes the selected stream before `write` returns.
