# Audit records

Which fields of a record changed, written once for any struct, and audit
rows whose cells have any mix of types.

## Problem

An audit trail asks which fields of a record changed, and keeps a row for
each change: the names of the changed fields, then the new values. The
records differ in their fields and the rows in their cells. One generic
function compares two values of any struct field by field, and one row
type holds cells of any types.

## Features

- A generic record of a change, `Revision<T>` ([TYPE-16a][types]).
- A generic loop over a struct's fields, `for name in before`, that
  reads the same field of a second value with `getattr_(after, name)`
  ([CTRL-15][control], [GEN-19][generics]), under an `each` requirement
  over `field_types(S)` ([GEN-10][generics], [GEN-3][generics]).
- A generic value argument selects the amount field to compare
  ([GEN-8][generics], [CTRL-16][control]).
- A type pack in an audit row, `tuple<str, ...Ts>`, and a struct that holds
  it, `AuditRow<...Ts>` ([GEN-10][generics], [TYPE-3][types]), read
  through a call that hands its pack on, `audit_names<...Ts>`, sliced to its
  trailing cells, `row[1:]` ([EXPR-35][expressions]), and published
  by a value function lifted into the graph ([FN-6][functions],
  [TYPE-9][types]).
- `audit_label`, which labels an audit row with the name of its first value,
  bound by an `any` over the keys of a named pack ([GEN-10b][generics],
  [GEN-17a][generics]).
- An operator given as a function with the types of its pack written,
  `complete<str, i64>`, to check the cells of an audit row
  ([FN-17][functions], [GEN-8][generics], [GEN-10][generics]).
- Value tests ([TST-3][tests]) and `assert eval` over dense traces
  ([TST-5][tests], [TST-6][tests]).

## How it works

Everything lives in `audit_records.hgl`, the module
`examples.audit_records`. An amount is a `Money`, declared here
because each example stands alone.

`changed_fields` names the fields whose values differ. `S in struct`
lets the body loop over the fields of an `S` ([GEN-10][generics]), and
the `each` requirement asks for `!=` (`ne_`) on every field type
([GEN-3][generics]). The loop is unrolled in each instance, one pass per
field in the struct's order, `name` a constant in its pass
([CTRL-15][control]). When `name` is `"minor"`, the two calls to
`getattr_` read `before.minor` and `after.minor`. Both have the field's
own type, so the comparison uses the operation the `each` guarantees
([GEN-19][generics]).

```hgl
export const fn changed_fields<S>(before: S, after: S) -> str
    requires S in struct && each T in field_types(S) { ne_(T, T) -> bool }
{
    var names = ""
    for name in before {
        if getattr_(before, name) != getattr_(after, name) {
            names += name + ";"
        }
    }
    return names
}
```

An audit export excludes binary columns. The outer `each` guarantees
that each record meets the inner requirement of `columns`
([GEN-7][generics], [GEN-10][generics]). Two amounts give four columns.

```hgl
# GEN-7c, GEN-10h. Count columns in audit records that exclude binary data.
const fn columns<T>(record: T) -> i64
    requires each F in field_types(T) { F != bytes }
{
    var count = 0
    for name in record { count += 1 }
    return count
}

const fn audit_columns<S>(rows: S) -> i64
    requires S in struct && each T in field_types(S) { each F in field_types(T) { F != bytes } }
{
    var count = 0
    for name, record in rows { count += columns(record) }
    return count
}

struct AuditPair {
    opening: Money
    closing: Money
}
```

To audit one part of an amount, `amount_field_changed` compares the
field named by its generic argument. For `"minor"`, only the pass for
the minor-unit field compares values ([CTRL-16][control]).

```hgl
/** Whether the chosen field of an amount changed. */
const fn amount_field_changed<const Key: str>(before: Money, after: Money) -> bool {
    for name, value in before {
        if name == Key { return value != getattr_(after, name) }
    }
    return false
}
```

`audit_label` gives a row its leading label: the name of the first value
it is called with. An `any` over the keys of a named pack binds `label` to
the first key that meets the equality, and a key of a named pack is a `str`
([GEN-10b][generics], [GEN-17a][generics]). The same `any` over a positional
pack binds an `i64`, the position:

```hgl
/** The leading label of an audit row: the name of its first value. */
export const fn audit_label<const label: str, ...Ts>(cells: ...{Ts}) -> str
    requires any key in arg_keys(Ts) { label == key } => label

/** The position of the first value given without a name. */
const fn first_position<const position: i64, ...Ts>(cells: ...Ts) -> i64
    requires any key in arg_keys(Ts) { position == key } => position

test an_audit_row_is_led_by_its_first_name {
    assert audit_label(currency: "GBP", minor: 500) == "currency"
    assert first_position(7) == 0
}
```

The constant-name read of `amount_field_changed` can also select an
endpoint in a temporal hook. `observed_minor` fits the name to `"minor"` on
`Money`. The hook publishes that amount once the selected field is valid ([GEN-19][generics]).

```hgl
fn observed_field<S, const name: str>(sample: S) -> i64 requires S in struct {
    when valid(getattr_(sample, name)) && valid([]) { return getattr_(sample, name) }
}

fn observed_minor(sample: Money) -> i64 => observed_field<Money, "minor">(sample)
```

`changed_fields` is instantiated for `Money`, whose fields are compared
in declaration order. Each audit row starts with the names of the
changed fields. The pack `...Ts` supplies the types of the remaining
cells ([GEN-10][generics]). The same `audit_names` function reads a
row that stores the currency and amount separately and one that
stores the whole `Money` value.

```hgl
export const fn audit_names<...Ts>(row: tuple<str, ...Ts>) -> str => row[0]
```

The example leaves out column headings read from a forwarded writer's
parameter names ([GEN-17][generics]).

`AuditRow` holds the same cells in a struct. Its pack takes the types a
use writes, `AuditRow<str, i64>`, so `row.cells` is a
`tuple<str, str, i64>`.

```hgl
export struct AuditRow<...Ts> { cells: tuple<str, ...Ts> }
```

`audit_row_names` takes a row of any cells. Its parameter
`AuditRow<...Ts>` binds the pack from the row it is given, and the call
`audit_names<...Ts>` hands that pack on whole ([GEN-10][generics],
[GEN-8][generics]). A pack among type arguments is written only as an
expansion: `AuditRow<Ts>` is rejected with `pack.unexpanded`.

```hgl
export const fn audit_row_names<...Ts>(row: AuditRow<...Ts>) -> str =>
    audit_names<...Ts>(row.cells)
```

The last cell holds the amount in minor units. Writing the tuple,
index and result types on `getitem_` checks that the cell at position
two is an `i64` ([GEN-8][generics], [GEN-19][generics]).

```hgl
test an_audit_row_is_held_in_a_struct {
    let before = Money(currency: "GBP", minor: 150)
    let after = Money(currency: "GBP", minor: 250)
    let row = AuditRow<str, i64>(
        cells: (changed_fields(before, after), after.currency, after.minor),
    )
    assert audit_names(row.cells) == "minor;"
    assert getitem_<tuple<str, str, i64>, i64, i64>(row.cells, 2) == 250
    assert audit_row_names(row) == "minor;"
    assert audit_cells(row.cells) == ("GBP", 250)
    assert eval amount_cells(row: [null, row.cells]) == [_, ("GBP", 250)]
}
```

`audit_cells` leaves the changed names out: a slice of a tuple is the
tuple of the positions it takes, here one of the pack's types
([EXPR-35][expressions]).

```hgl
export const fn audit_cells<...Ts>(row: tuple<str, ...Ts>) -> tuple<...Ts> => row[1:]
```

`amount_cells` forwards the currency and amount as connections. A null
row leaves both cells invalid ([TIME-9][temporal], [GEN-21h][generics]).

```hgl
export fn amount_cells(row: tuple<str, str, i64>?) -> tuple<str, i64> => row[1:]
```

`row_passes` applies a check to those cells. The check is the operator
`complete`, given with the types of its pack: in `complete<str, i64>` they
stand in the input `tuple<...Ts>`, so it fits a function of a
`tuple<str, i64>` ([FN-17][functions], [GEN-8][generics]):

```hgl
/** Whether the cells of an audit row are filled in, whatever their types. */
operator complete<...Ts>(cells: tuple<...Ts>) -> bool
impl const fn complete(cells: tuple<str, i64>) -> bool => cells[0] != ""

/** Apply a check to the cells of an amount's audit row. */
const fn row_passes(check: const fn(tuple<str, i64>) -> bool, row: AuditRow<str, i64>) -> bool =>
    check(audit_cells(row.cells))

test an_audit_row_passes_a_check_of_its_cells {
    let before = Money(currency: "GBP", minor: 150)
    let after = Money(currency: "GBP", minor: 250)
    let unnamed = Money(currency: "", minor: 250)
    assert row_passes(complete<str, i64>, audit_row(before, after))
    assert !row_passes(complete<str, i64>, audit_row(before, unnamed))
}
```

`audit_row` makes the row of a change to an amount. Called with
connections of `Money`, it runs for each change and publishes the row
as a temporal value, its tuple field a child for each cell
([FN-6][functions], [TYPE-9][types]).

```hgl
export const fn audit_row(before: Money, after: Money) -> AuditRow<str, i64> =>
    AuditRow<str, i64>(cells: (changed_fields(before, after), after.currency, after.minor))
```

```hgl
test audit_rows_are_published_for_each_change {
    let opening = Money(currency: "GBP", minor: 150)
    let raised = Money(currency: "GBP", minor: 250)
    let moved = Money(currency: "EUR", minor: 250)
    assert eval audit_row(before: [opening, raised], after: [raised, moved]) == [
        AuditRow<str, i64>(cells: ("minor;", "GBP", 250)),
        AuditRow<str, i64>(cells: ("currency;", "EUR", 250)),
    ]
}
```

```hgl
test changed_fields_compares_each_field_by_name {
    let before = Money(currency: "GBP", minor: 150)
    let after = Money(currency: "GBP", minor: 250)
    let row = (changed_fields(before, after), after.currency, after.minor)
    assert audit_names(row) == "minor;"
    let other = Money(currency: "EUR", minor: 250)
    assert audit_names((changed_fields(before, other), other)) == "currency;minor;"
    assert changed_fields(before, before) == ""
    assert audit_columns(AuditPair(opening: before, closing: after)) == 4
}
```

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
    requires "quantity" in arg_keys(Ts) => "Quantity"

impl const fn audit_heading<...Ts{1}>(previous: tuple<...Ts>, update: ...{Ts}) -> str
    requires 0 in arg_keys(Ts) => "Value"

const fn quantity_heading<...Us{1}>(previous: tuple<...Us>, change: ...{Us}) -> str
    requires "quantity" in arg_keys(Us) => audit_heading(previous, ...change)

test audit_headings_follow_the_update_key {
    assert quantity_heading((10,), quantity: 12) == "Quantity"
    assert audit_heading((10,), 12) == "Value"
}
```

A count publishes its new value. A set of symbols publishes additions
and removals. The same field holds either change ([TYPE-16a][types]).

```hgl
struct Revision<T> { change: delta<T> }

test records_a_count_and_a_change_of_symbols {
    let count = Revision<i64>(change: 3)
    let symbols = Revision<set<str>>(change: delta<set<str>>(added: ["VOD.L"], removed: ["BP.L"]))
    assert count.change == 3
    assert symbols.change.added == {"VOD.L",}
    assert symbols.change.removed == {"BP.L",}
}
```

## Run it

From this directory, run the tests on the hgraph target:

```console
$ hgl test . --target hgraph
...
passed   executable  examples.audit_records::changed_fields_compares_each_field_by_name
...
```

Its [hgl.toml](hgl.toml) sets `source = ["."]`, so `hgl check` finds the
source without a directory argument. This project uses only core and needs
no lock file.

[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[functions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
[generics]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[expressions]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/expressions-and-bindings.md
[temporal]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/temporal-model.md
[control]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/control-flow-and-sources.md
[tests]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md
