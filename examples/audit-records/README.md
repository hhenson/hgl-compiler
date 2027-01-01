# Audit records

Labels, headings and tags for audit records whose values have any mix of
types.

## Problem

An audit report covers records with different fields. It labels each row
and heads each change by the names the caller gave, whatever the values'
types. It compares tags whose types are known only when it runs, and it
records a change of any type in one kind of record.

## Features

- A generic record of a change, `Revision<T>` ([TYPE-16a][types]).
- `audit_label`, which labels an audit row with the name of its first value,
  bound by an `any` over the keys of a named pack ([GEN-10b][generics],
  [GEN-17a][generics]).
- Headings chosen by the key of a named pack, `audit_heading`
  ([GEN-32][generics], [FN-19][functions]).
- Values of any type, `any`, equal only when type and value match, and
  `any?` for a tag that may be absent ([TYPE-8][types], [TYPE-14][types]).
- Loops over the fields of a trade and over the names of a row
  ([CTRL-15][control], [CTRL-16][control]).
- Value tests ([TST-3][tests]).

## How it works

Most of it lives in `audit_records.hgl`, the module
`examples.audit_records`.

`audit_label` gives a row its leading label: the name of the first value
it is called with. An `any` over the keys of a named pack binds `label` to
the first key that meets the equality, and a key of a named pack is a `str`
([GEN-10b][generics], [GEN-17a][generics]). The same `any` over a positional
pack binds an `i64`, the position. `wide_column` uses that position to look up
a width, and admits only a row with a cell in the column of width 24
([EXPR-7][expressions]). `fits_layout` reads the widths from a tuple, which has
one position for each column. Each cell must have a column, so a row of three
cells is rejected with `tuple.index` ([EXPR-7][expressions],
[GEN-10a][generics]). When `labelled_position` forwards a pair,
the label fills the fixed input and the remaining cell has position 0
([FN-19][functions], [GEN-17][generics]).

```hgl
/** The leading label of an audit row: the name of its first value. */
export const fn audit_label<const label: str, ...Ts>(cells: ...{Ts}) -> str
    requires any key in arg_keys(Ts) { label == key }
    => label

/** The position of the first value given without a name. */
const fn first_position<const position: i64, ...Ts>(cells: ...Ts) -> i64
    requires any key in arg_keys(Ts) { position == key }
    => position

# EXPR-7, GEN-10b, GEN-17: a cell's position selects its column's width.
const fn wide_column<...Ts>(cells: ...Ts) -> i64
    requires any key in arg_keys(Ts) { [8, 24][key] == 24 }
    => 24

# EXPR-7, GEN-10a: the layout has two columns, so a third cell is rejected.
const fn fits_layout<...Ts>(cells: ...Ts) -> bool
    requires each key in arg_keys(Ts) { (8, 24)[key] != 0 }
    => true

# expect-error(type, "tuple.index")
const fn overfull_row() -> bool => fits_layout("GBP", 500, "London")

# FN-19b, GEN-17, GEN-10b: number the data cells after the row label.
const fn data_position<const position: i64, ...Ts>(label: str, cells: ...Ts) -> i64
    requires any key in arg_keys(Ts) { position == key }
    => position

const fn labelled_position<...Us{2}>(row: ...Us) -> i64 => data_position(...row)

# FN-19, TYPE-18: count the text fields in a two-column row.
const fn total_flags(a: i64, b: i64) -> i64 => a + b

const fn text_fields<...Ts{2}>(cells: ...Ts) -> i64 =>
    total_flags(...{for k in arg_keys(Ts): if type(cells[k]) == type("") { 1 } else { 0 }})

test an_audit_row_is_led_by_its_first_name {
    assert text_fields("GBP", 500) == 1
    assert text_fields("GBP", "London") == 2
    assert audit_label(currency: "GBP", minor: 500) == "currency"
    assert first_position(7) == 0
    assert wide_column("GBP", 500) == 24
    assert fits_layout("GBP", 500)
    assert labelled_position("quantity", 7) == 0
}
```

`audit_columns` forwards the row to `row_heading`, which joins its column
names. Each pass over `types(Ts)` guarantees a key in `arg_keys(Ts)` even
before the caller supplies the names. An empty row needs no key and gives
an empty heading ([GEN-10a][generics], [GEN-17a][generics]).

For boxed values whose types differ at runtime, `any` keeps each value's
exact type and compares equal only when both the type and value match
([TYPE-8][types]). `any?` adds `null` without conflating it with a boxed
value ([TYPE-14][types]).

```hgl
/** Whether two boxed values match on both exact type and value. */
const fn same_tagged(a: any, b: any) -> bool => a == b

/** Whether an optional boxed tag is absent. */
const fn tag_missing(tag: any? = null) -> bool => tag == null

/** Require a tag on a trade selected for audit (CTRL-10, ERR-12). */
const fn audit_tag(selected: bool, tag: any) -> any => if selected { tag }

# EXPR-6, GEN-8, TYPE-14: two absent audit tags compare equal.
const fn no_tag<T>() -> T? => null
const OLD_ID: i64? = no_tag<i64>()
const NEW_LABEL: str? = no_tag<str>()
const OLD_TAG: any? = OLD_ID
const NEW_TAG: any? = NEW_LABEL

/** Include a tag change in the audit row only when the tags differ. */
const fn record_tag_change<const changed: bool>() -> bool => changed

test tagged_values_keep_their_exact_type_and_absence {
    assert same_tagged(1, 1)
    assert !same_tagged(1, 1.0)
    assert !same_tagged(1, true)
    assert !record_tag_change<(!(OLD_TAG == NEW_TAG))>()
    # GEN-8c, OPS-2. Record a tag whose expiry moved later.
    assert record_tag_change<(@2024-02-29 < @2024-03-01)>()
    assert tag_missing()
    assert !tag_missing("desk")
    assert same_tagged(audit_tag(true, "desk"), "desk")
    assert raises("value.null") { audit_tag(false, "desk") }
}
```

An audit report labels a change by the key the caller supplied.
The previous row fixes the type of its one cell. When `quantity_heading`
forwards the change, the key `quantity` selects the first candidate.
Passing the same number by position gives it key `0` and selects the
second candidate ([GEN-32][generics], [FN-19][functions]).

```hgl
operator audit_heading<...Ts{1}>(previous: tuple<...Ts>, update: ...{Ts}) -> str

impl const fn audit_heading<...Ts{1}>(previous: tuple<...Ts>, update: ...{Ts}) -> str
    requires "quantity" in arg_keys(Ts)
    => "Quantity"

impl const fn audit_heading<...Ts{1}>(previous: tuple<...Ts>, update: ...{Ts}) -> str
    requires 0 in arg_keys(Ts)
    => "Value"

const fn quantity_heading<...Us{1}>(previous: tuple<...Us>, change: ...{Us}) -> str
    requires "quantity" in arg_keys(Us)
    => audit_heading(previous, ...change)

test audit_headings_follow_the_update_key {
    assert quantity_heading((10,), quantity: 12) == "Quantity"
    assert audit_heading((10,), 12) == "Value"
}
```

A report labels integer quantities in lots and other quantities in units.
The default for `unit_label` looks up the type of `quantity` by name, so
the check can take it in either position ([GEN-17][generics], [GEN-6g][generics]).

```hgl
const quantity_key: str = "quantity"
const fn quantity_unit<T>(sample: T?) -> str => if T is i64 { "lots" } else { "units" }

operator unit_label<...Ps>{unit: str = quantity_unit<Ps[quantity_key]>(null)}(
    check: const fn(...{Ps}) -> bool,
) -> str

impl const fn unit_label<...Qs>{unit: str}(check: const fn(...{Qs}) -> bool) -> str => unit

const fn report_unit<...Us>(check: const fn(...{Us}) -> bool) -> str
    requires quantity_key in arg_keys(Us)
    => unit_label(check)

const fn whole_lots(symbol: str, quantity: i64) -> bool => quantity > 0
const fn measured_quantity(quantity: f64, symbol: str) -> bool => quantity > 0.0

test units_follow_the_quantity_input {
    assert report_unit(whole_lots) == "lots"
    assert report_unit(measured_quantity) == "units"
}
```

A count publishes its new value. A set of symbols publishes additions
and removals. The same field holds either change ([TYPE-16a][types]).

```hgl
struct Revision<T> { change: delta<T> }

test records_a_count_and_a_change_of_symbols {
    let count = Revision<i64>(change: 3)
    let symbols = Revision<set<str>>(change: delta<set<str>>(added: {"VOD.L",}, removed: {"BP.L",}))
    assert count.change == 3
    assert symbols.change.added == {"VOD.L",}
    assert symbols.change.removed == {"BP.L",}
}
```

`audit_fields.hgl` writes a row from a trade. A loop over a struct has one pass
for each field, with its name and its value at its own type
([CTRL-15][control]). A loop over `arg_keys(Ts)` has one pass for each name,
and a `return` in it leaves the function ([CTRL-16][control]). This file runs on
both hgraph and hgl-rust:

```hgl
/** Each field of the trade as `name=value;`, in the order declared. */
export const fn audit_fields(trade: Trade) -> str {
    var row = ""
    for name, value in trade { row += name + "=" + format("{}", value) + ";" }
    return row
}

/** Whether a row has a cell named `column`. */
export const fn has_column<...Ts>(column: str, cells: ...{Ts}) -> bool {
    for key in arg_keys(Ts) {
        if key == column { return true }
    }
    return false
}
```

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
...
passed   executable  examples.audit_records::an_audit_row_is_led_by_its_first_name
...
passed   executable  examples.audit_records::records_a_count_and_a_change_of_symbols
...
```

Its [hgl.toml](hgl.toml) sets `source = ["."]`, so `hgl check` finds the
source without a directory argument. This project uses only core and needs
no lock file.

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[control]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
