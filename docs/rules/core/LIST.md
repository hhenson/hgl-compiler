## LIST-1

analyser: done

- `append` is core's native function, typed as any call; its list is a `var` parameter (FN-15)

hgraph: done

- Passes the list place to native `append` and preserves earlier retained values.

hgl-rust: partial

- `append` to a local (#5199). A place inside one remains unsupported.

## LIST-2

analyser: done

- `extend` is core's native function, typed as any call; its list is a `var` parameter (FN-15)

hgraph: done

- Passes the place and ordered update values to native `extend`.

hgl-rust: partial

- `extend` of a local (#5199). A place inside one remains unsupported.

## LIST-3

hgraph: done

- Uses a mutable place for list natives and uses retained copies where needed to
  preserve their earlier values (FN-13).

hgl-rust: partial

- `append` and `extend` change the local itself. A value taken from it before is a
  copy of its own (#5199). A place inside a local remains unsupported.
