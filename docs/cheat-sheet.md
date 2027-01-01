# HGL cheat sheet

For somebody who has forgotten the spelling. Each topic has a page, and the code is in [tested sources](cheat-sheet/).
**Not yet** is what the present release refuses, with its issue. **In hgraph** is the name there, in Python unless it says C++; "none" where it has no such form.

## Native commands

Use `hgl run . --optimise full` to build and run at the highest optimisation
level. See the [checked payments desk example](../examples/payments-desk/README.md).

In `examples/order-validation`, use `hgl test desk_cap.hgl --target hgl-rust --optimise full`
to run that file's test on the experimental Rust target as a release build, with overflow
checks on. The default is `none`. See the
[order validation example](../examples/order-validation/README.md#how-it-works).

## Which spelling

[Which spelling](cheat-sheet/spelling-and-options.md#which-spelling).

## Options in braces

[Options in braces](cheat-sheet/spelling-and-options.md#options-in-braces).

## Limits of lowering

[Limits of lowering](cheat-sheet/spelling-and-options.md#limits-of-lowering).

## Services

[Services](cheat-sheet/services.md).

## Values

[Values](cheat-sheet/values.md).

## Time

[Time](cheat-sheet/time.md).

## Branches

[Branches](cheat-sheet/branches.md).

## Loops

[Loops](cheat-sheet/loops.md).

## When something fails

[When something fails](cheat-sheet/failures.md).

## Tests

[Tests](cheat-sheet/tests.md#tests).

## Source documentation

[Source documentation](cheat-sheet/tests.md#source-documentation).

## In a node

[In a node](cheat-sheet/nodes.md).

## Functions and modules

[Functions and modules](cheat-sheet/functions.md): files, imports, operators, dispatch, generics, packs and native functions.

## Other forms

[Other forms](cheat-sheet/other-forms.md): meshes, operators by name, buffer pools, warnings and what `hgl format` leaves alone.

## Also not yet

By topic: [loops](cheat-sheet/loops.md#also-not-yet).
