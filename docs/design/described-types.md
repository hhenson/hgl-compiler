# The description of a type, for a native function

Design for #5749, its first step. Slice 1 (#5765) is in: [Providers](../hgraph-target.md#providers) says what a provider is given today. The design lets one provider serve every struct: `from_csv`, `from_json` and `to_json` of `std` are written once, and know no program's types.

```hgl
export native const fn from_csv<R>{separator: str = ",", quote: str = "\""}(line: str) -> result<R, error>
    requires R in struct
export native const fn to_json<R>(value: R) -> str
```

**In short.** The compiler writes a constant **description** of each `R` that a call names. The runtime library reads and makes values by it. A provider gets three things and no C++ or Rust type of the program: the description, a **view** of a value it is given, and a **slot** for a value it makes.

## The starting point

What the code said before the first slice. Format 7 has since come, for a generic native.

| Fact, then | Where | What follows |
| --- | --- | --- |
| `hgl prepare` refuses a generic native, a setting in braces and a `result` | `check_form` and `headers`, `hgl_hgraph/src/emit/provider` | A new header format. Formats 1 to 6 stay as they are |
| The Rust target has no providers. `hgl prepare` is declined, and a call of a native that is not core's is not written | `hgl_rust_driver/src/lib.rs`, `hgl_rust/src/nodes/values.rs` | Slice 0 below |
| In C++ each struct has a class, with its members and field names in `fields<S>` and `type_named<S>`, and an enum has `hgl_enum` | `hglrt/collections.h`, `hglrt/values.h` | A view can read a member with no code for that struct |
| `type_name<S>` is the qualified name, `demo.fills::Fill`, and the C++ type of an `atomic<V>` field is that of `V` | `hglrt/values.h`, `emit/composites.rs` | The text HGL writes, `Fill`, comes from the compiler and not from the C++ type |
| In Rust a struct and a tuple are both `Both<A, Both<B, ()>>`, a fixed list is a `Vec`, and each enum's member is a `Member` | `hgl_rust/src/nodes/repr.rs`, `hgl_engine::types` | The Rust type does not tell a struct from a tuple. Kind, names and sizes must come beside the value |
| `hgl_engine::types::TypeDef` describes layouts, by Rust type | `runtime/rust/src/types.rs` | It is another thing: it has no kind, default or maker, and generated structs are no `Value` |
| A field's default is an expression that is evaluated only when the field is left out (TYPE-5 item 7), in the scope that wrote it (UNIT-7) | `hgl_lower::calls::field_default` | The description holds a function that gives the default, and not its value |
| Core writes a `date`, a `time`, a `datetime` and a `duration` (FMT-5) and has no conversion that reads one | `hgl_core/hgl/native/scalar_operators.hgl` | The library needs a reader ("Text", below) |

## The description

The same contents on both targets, `hglrt::description` in C++ and `hgl_engine::described::Description` in Rust.

| Part | Of | Holds |
| --- | --- | --- |
| `kind` | All | One of the kinds below |
| `text` | All | The type as HGL writes it: `Fill`, `list<Leg, 2>`, `f64?` |
| `fields` | A struct | In the order of a constructed value, inherited ones first. Each has its name, its description, and its default's function or none |
| `parts` | A tuple | The description of each position |
| `inner` | A nullable, a list, a dictionary | The payload, the element, the value |
| `key` | A dictionary | The key |
| `size` | A fixed list | Its length |
| `members` | An enum | In declared order, each with its name and its number |

**Kinds:** `i64`, `f64`, `bool`, `str`, `bytes`, `date`, `time`, `datetime`, `duration`, enum, struct, list, fixed list, tuple, dictionary with a scalar or an enum as its key, and nullable. An `atomic<V>` field is described as `V`, as an ordinary value holds the `V` (TYPE-9).

- **Constant.** It is static data in the generated code, one for each type that a call names and each type inside it. Nothing is made at a call, or registered as a program starts.
- **By reference.** A part names another description, so a struct that holds itself (TYPE-6) has a finite one.
- **Stable.** A description has one address for the run, so a provider may keep what it worked out for one, such as the place of each name. Two addresses do not say that two types differ: two modules may each have a description of `Fill`.
- **Generic code.** A call inside a generic HGL function is written for each instance, where `R` is known.

## What is refused, and where

Two questions, each answered where the call is compiled, and each refusal with the path of the field. The analyser asks the second one, before the target asks the first. So a field that fails both, such as a `timezone` given to `from_csv`, is reported by its `requires`.

1. **Can the type be described?** The target walks `R` as it writes the description. Any other type at any depth is reported at the call, with the path of the field: `` `Fill.legs[].zone` is a `timezone`, which has no description for a native function ``. This covers `any`, an abstract struct, a window, a delta, a set, a native type and the zoned types.
2. **Does this native take it?** The declaration says so in `requires`, which needs no new syntax. A line of CSV takes flat fields:

   ```hgl
   requires R in struct && each T in field_types(R) {
       strip_null(T) in {i64, f64, bool, str, date, time, datetime, duration} || strip_null(T) in enum
   }
   ```

   GEN-10f and GEN-3d have these forms. It was not run here, and slice 1 tests it.

   **The path.** A call that it refuses is `requires.unmet`, whose message named the function alone at the start. Slice 1 added the field (`unmet_with_field`, `hgl_analyser/src/values/requirements/refused_field.rs`): `` the `requires` of `from_csv` does not hold for this call: `Fill.legs` is a `list<Leg>` ``. Where a false conjunct is an `each` over `field_types`, the report names the first field, in the view's order, whose body is false, with its type. It is found again only as the report is written, so a call that is accepted pays nothing. The code and its place stay as they are.

A limit at any depth, such as "a key is a `str`", can be a requirement on a private operator that recurses over `field_types`, as the example of GEN-10g does. The path then goes on through the one candidate whose parameter takes the field's type, `Fill.legs[].zone`, and ends at a field that none or several take. A native that leaves a limit out of `requires` gives an `err` or fails when it meets the type.

## A provider

Format 7 of the header, for the two declarations above:

```cpp
::hglrt::result<void> from_csv_hgl(
    const ::hglrt::description& R_hgl, ::hglrt::slot& made,
    const ::hgraph::Str& separator_hgl, const ::hgraph::Str& quote_hgl, const ::hgraph::Str& line_hgl);
::hgraph::Str to_json_hgl(const ::hglrt::description& R_hgl, const ::hglrt::view& value_hgl);
```

- **Order:** the description of each generic type parameter, the slot where there is one, then the parameters as declared. Settings in braces are ordinary parameters here. The caller fills in the ones left out (UNIT-8).
- **A parameter** whose type names a generic is a `view`: `value: list<R>` is a view of a list. Any other has the C++ type it has today.
- **A result** whose type names a generic is made in `made`, and the function returns `void`. A `result<R, error>` returns `::hglrt::result<void>`. A `result<T, error>` that names no generic is `::hglrt::result<T>`.
- **Still refused:** a `const` generic parameter, a pack, a `result` with another error type, and what format 6 refuses, but for what this format adds: generic type parameters, settings in braces, a `result<T, error>`, and a type that names a generic. A `var` or a `ref` parameter and a `ref` result stay refused.

The Rust form is the same, as functions of the trait that slice 0 generates: `&'static Description`, `&View<'_>` and `&mut Slot<'_>`.

### Reading: a view

A view is a description and a borrowed value, valid during the call.

| Asked of | Gives |
| --- | --- |
| A scalar | The value, by its type: `as_i64()`, `as_str()` |
| An enum | The position of its member in `members` |
| A struct, a tuple | `part(i)`, a view |
| A list | `size()`, `part(i)` |
| A dictionary | `each(f)`, with a view of the key and one of the value, in no order (CTRL-12) |
| A nullable | `held()`, a view or none |

```cpp
void write(std::string& out, const hglrt::view& value) {
    switch (value.type().kind) {
    case hglrt::kind::structure:
        out += "{";
        for (std::size_t i = 0; const auto& field : value.type().fields) {
            out += i == 0 ? "" : ",";
            quoted(out, field.name);
            out += ":";
            write(out, value.part(i++));
        }
        out += "}";
        ...
```

### Making: a slot

A slot is a description and a place that is empty or holds one whole value.

| Call | Does |
| --- | --- |
| `give(x)` | Fills a scalar's slot |
| `give_member(i)` | Fills an enum's |
| `give_null()` | Fills a nullable's. Any other call on a nullable's slot fills its payload |
| `structure(f)`, `tuple(f)` | Runs `f` with a slot for each part |
| `list(f)` | Runs `f`, which asks for a slot for each element in turn |
| `dict(f)` | The same with two slots, the key's and the value's. An equal key replaces |

- **All or nothing.** `f` returns a `result<void>`. The parts stay apart until `f` has succeeded and each is filled, and only then is the value made and put in the slot. A failure leaves the slot as it was, so no one sees half a struct. This also holds for a type that cannot be made empty.
- **A part left empty.** A struct's field takes its default, or null where it is nullable with none (TYPE-5). A default is evaluated then, and a failure in it is the call's. Otherwise `structure` returns an `err` that names the field and the type. A provider that wants its own words asks `filled(i)` first. So does `from_csv`, where no field may be left out.
- **A fixed list** with another number of elements is an `err` with both numbers.
- **At the end.** A provider that returns success with an empty slot fails the run, and the failure names the native function. A `null` is a filled slot. This is the rule for a native type today.
- **A wrong call**, such as `as_i64()` of a `str`, is a fault of the provider. It ends the run with the function and both kinds, and no `capture` holds it.

A slot allocates once for each struct, list and dictionary that is open, and never for a scalar. Slice 3 measures a line of ten fields against a hand-written maker.

### Text

The library gives a provider the text that core writes (FMT-5) and a reader of it, so that no provider has a second form.

- `text(view)` gives the text that FMT-5 writes with no specifier, of an `i64`, an `f64`, a `bool`, a `str`, a `date`, a `time`, a `datetime` or a `duration`. For the last four core has no `convert<str>`, so FMT-5 is the rule. An enum's own name comes from `members`.
- `bytes` has no text here, and `text` of it is a wrong call. `utf8(view)` gives a `result<str>`, whose `err` for octets that are not UTF-8 is that of `convert<str>` (OPS-7). A provider with a form of its own, such as base64, reads `as_bytes()` and fills a slot with `give`.
- `read(slot, text)` reads an `i64`, an `f64` or a `bool` as `convert` does (OPS-7), and a `date`, a `time`, a `datetime` or a `duration` in exactly the form that FMT-5 writes. Anything else is an `err` with the text and the type.
- One table of cases, in `runtime/hgraph/tests` beside `temporal_cases.inc`, holds both targets to one reading.

Reading back a date is not a rule of core yet. The reader takes only the written form, so it adds no spelling. Core should state it, and until it does the ledger marks the reader as local.

## How each target reaches the value

- **C++.** The library derives the readers and makers of a type by templates over the forms it already knows. The compiler writes the static description with `&::hglrt::access<Fill>`, in the unit that has the call. The functions that give defaults are written as a constructor's defaults are, in their defining scope.
- **Rust.** `described` has a trait that the library implements for its own forms: the scalars, `Member`, `Option`, `Vec`, `Both`, `()` and `Entries`. A struct's open form is `Both` of `Option`s. Nothing needs `unsafe`, which the engine denies outside its frames. The compiler writes `static` descriptions and gives the value as `&dyn`. A recursive struct has no value form on this target yet, so a call with one is refused as it is today.

## Slices

Slice 1 is #5765, slices 2 to 4 are #5915, #5916 and #5917, and the Rust half is #5918. Each lands alone, with its rows in `docs/rules`, the cheat sheet and `docs/hgraph-target.md`. The issue says that Rust comes first where the two cannot go together. They cannot until slice 0, so slice 0 is first.

| Slice | Delivers | Shown by |
| --- | --- | --- |
| 0 (#5756) | Rust: `hgl prepare` and the providers of native value functions. This is the part of plan slice 7c that needs no adaptor and not 7a | The fixtures of a provider that hgraph has, for scalars, nullables and lists. A missing function fails by its name |
| 1 | The description and its making at the call, format 7 with generic type parameters, both refusals with a path | A native `outline<R>() -> str` in a fixture, whose one provider writes all of a description. Both targets give one text for an inherited field, a default, an enum, a nested list and a nullable. In C++ a struct that holds itself too. Refused, each with its path: a `timezone` at depth under `R in struct` alone, by the target; a `list<Leg>` and a `timezone` under the CSV `requires`, and one at depth under a recursing `requires`, by the analyser |
| 2 | Views, and the text of a scalar | `to_json` in a fixture, with a struct that has no field, and `bytes` that are not UTF-8 |
| 3 | Slots, defaults, and the reader of a scalar. A `result` that names a generic | `from_json` in a fixture, both ways with slice 2: the struct of the issue's "Done when". A failure at each depth gives no value |
| 4 | Settings in braces, and a `result` that names no generic | `from_csv` as the issue declares it, with `7,X,hold,` an `err` that names `side` and `hold` |

## Not chosen

| Way | Why not |
| --- | --- |
| A provider that is a C++ template or a generic Rust function | Its body has to be in a header that every program compiles, and the two targets would share no shape |
| A description made from the C++ or Rust type alone | It has no HGL text or default, and in Rust no names |
| hgraph's own schema of a value (`ValueTypeMetaData`) | It has no defaults, a struct that has no bundle has none, and Rust would need another |
| A general value tree that is converted to `R` at the end | Every field is made twice, and the conversion is the same work again |
| HGL source that loops over the fields (GEN-17) in place of a native | It reads a struct that it is given. To make one it needs a first value of `R`, which `from_json` does not have |

## Open

1. **A set** is not in the issue's list of kinds, so it is refused. Adding a kind later needs no new format, but a provider must then expect kinds it does not know. The guide says to end a `switch` on `kind` with an `err`.
2. **Reading a date, a time, a datetime and a duration** needs a rule of core ("Text").
