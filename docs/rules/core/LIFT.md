## LIFT-1

hgraph: done

- An unsized list's node asks for ordinary validity alone, of the list and not of its elements.

## LIFT-2

hgraph: done

- A valid input is read at its held value each time another input wakes the node, and a repeated publication wakes it again.

## LIFT-3

hgraph: done

- The whole list is read as one value, for one call of the helper.

## LIFT-4

hgraph: done

- An input with no default that admits no null is one hgraph asks to be valid before it evaluates the node.

## LIFT-5

hgraph: done

- The node binds null where such an input is not valid.

## LIFT-6

hgraph: done

- The node binds the declared default where the input is not valid.

## LIFT-7

hgraph: done

- A valid null is read as any published value: only an input that is not valid takes the default.

## LIFT-8

hgraph: done

- A default changes admission alone. The node has no start hook, so only a notification of an input evaluates it.

## LIFT-9

hgraph: done

- The list is read at its present length.

## LIFT-10

hgraph: done

- An empty list that is valid is given as it is.

## LIFT-11

lowering: done

- Says which inputs an `expect` line reads with their children (`hgl_lower::types::read_with_children`), and which can hold a lifted call back (`may_hold_back`).

hgraph: done

- `hglrt::fn_admitted` (`hglrt/admitted.h`) holds back where an input that is a struct, a tuple, a fixed list or a window is not all valid, or a child of it however deep is one that is valid and not all valid; a position of an unsized list that holds no value does not hold it back. A lifted call asks it of every input before it binds a value (`hgl_cli`'s `hgraph/fixtures/full/validity/demo.lifted_admission.hgl`), and so does a node's `expect` line (FN-20, `hgraph/fixtures/calls_and_types/audit.expect_guards.hgl`).

## LIFT-12

hgraph: done

- The node returns before it binds the default where the input is valid and not admitted (LIFT-11).

## LIFT-13

hgraph: done

- An optional field that never published does not hold the helper back, and is read as null.

## LIFT-14

hgraph: done

- The helper is given a value of its own, read whole, and its result is published as one. A later change of the input reaches neither.

## LIFT-15

analyser: done

- An endpoint operation or a native `endpoint<T>` parameter takes an input of the function, a child of one, or `out`: a local holds a payload and a literal none, so neither is one (`endpoint.argument`). What a provider does with a view inside the call is the provider's.

## LIFT-16

hgraph: done

- Each publication of the trigger calls the helper with what `value` then holds: the default, a present null or the value.

## LIFT-17

hgraph: done

- With no default the node binds null for an input that is not valid.

## LIFT-18

hgraph: done

- A published null ticks and is held, as any value is.

## LIFT-19

hgraph: done

- The helper's own test of null decides what it gives; the node adds none.

## LIFT-20

hgraph: done

- A null member is a value of the list, and nothing is asked of a list's members.

## LIFT-21

hgraph: done

- A missing element does not hold the helper back, and one read of the whole list gives its length. Reading the missing payload fails with `value.unset_read`.

## LIFT-22

hgraph: done

- A retained result is a value of its own (LIFT-14).

## LIFT-23

analyser: done

- `endpoint<T>` is the type of a native value function's parameter and of nothing else (`endpoint.position`): no field, result or HGL body keeps a borrow past its call.
