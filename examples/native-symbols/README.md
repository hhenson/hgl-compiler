# Native symbols

A value function and a type whose bodies are C++: a venue's symbol, trimmed,
put in capitals and refused where it is none, called from HGL as any other
value function is; and a symbol that is one key however it is written.

## Problem

Each venue writes a symbol its own way: `vod.l`, ` BP.L`. A desk wants one
form, and wants text that is no symbol to give none. Folding case and
walking a text's characters are easier in C++, or already written there.
The library declares the function in HGL and supplies the body itself.

## Features

- A native value function, `native const fn` ([NATIVE-1][natives]), with a
  nullable result ([TYPE-14][types]).
- A native type with two properties ([NATIVE-6][natives]), a key of a
  dictionary.
- Its provider for the `hgraph` target, kept beside [hgl.toml](hgl.toml)
  and built with the program ([NATIVE-4][natives], [NATIVE-7][natives]).
- A call in a node ([FN-2][functions]), and one in a test
  ([TST-1][tests]).

## How it works

The declaration has no body:

```hgl
export native const fn desk_symbol(text: str) -> str?
```

`hgl prepare` writes two files under `native/hgraph/`, at the module's own
path. The [header](native/hgraph/examples/native_symbols.hpp) declares the
C++ function and is not edited. The
[source](native/hgraph/examples/native_symbols.cpp) is written once and is
the author's: it defines the function. Both are committed. Here they are
already in place, so running it again changes nothing.

```console
$ hgl prepare
unchanged  native/hgraph/examples/native_symbols.hpp
unchanged  native/hgraph/examples/native_symbols.cpp
```

The node calls the function and publishes what is a symbol. A nullable
read in a condition is known not to be null after it ([ERR-12][errors]).

```hgl
    when {
        let symbol = desk_symbol(text)
        if symbol != null { return symbol }
    }
```

A native type's values are C++ too. HGL reads its properties:

```hgl
export native type Symbol {
    name: str
    written: str
}
export native const fn symbol_of(text: str) -> Symbol
```

The source says what a value holds, when two are equal, and their hash. Here
two are equal where their names are, so `vod.l` and ` VOD.L ` are one key:

```hgl
    assert eval last_sizes(text: ["vod.l", " VOD.L "], size: [100, 200])
        == [{symbol_of("vod.l"): 100}, {symbol_of("vod.l"): 200}]
```

A build compares the header with the declaration, compiles the source with
the generated code, and links both. After a change to the declaration, run
`hgl prepare` again: until then the build stops and names it.

## Run it

Run these from the example directory, with no source directory given: a
provider is found beside `hgl.toml`. If your compiler cache skips units
that use a precompiled header, add `--no-pch` to the test command. The
provider still compiles with its own header first.

```console
$ hgl test --target hgraph
passed   executable  examples.native_symbols::a_symbol_is_trimmed_and_folded
passed   executable  examples.native_symbols::only_a_symbol_is_published
passed   executable  examples.native_symbols::two_spellings_are_one_key
rejection cases: 0 passed, 0 failed
executable cases: 3 passed, 0 failed, 0 not run
```

[natives]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/native-boundaries.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[errors]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/errors-and-diagnostics.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
