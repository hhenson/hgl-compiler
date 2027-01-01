The `.hgl` files of std, which tests/corpus.rs formats (#4690).
From https://github.com/hhenson/hgl_std at 9dd49be6a9cd70f1148ffad2683b7c8581093260.
A line `=== PATH` comes before each, and one line break after each; the rest is the file's own text.
std has the MIT License of this repository, Copyright (c) 2026 Howard Henson.

=== hgl/std/collection.hgl
/** A collection's members: building a collection and summarising one. */
module std.collection

errors {
    /** The two lists of `covariance`, or of `correlation`, differ in length (STDCOLLECTION-24, STDCOLLECTION-29). */
    "std.collection.length",
    /** The `q` of `quantile` is not within 0 and 1 (STDCOLLECTION-35). */
    "std.collection.quantile_range",
}

/**
A dictionary that holds, under each key, the last value written under it.

Each tick of `value` while `key` is valid writes the entry under the key `key`
then holds. A tick of `key` alone writes nothing, and a value that ticks while
`key` is not valid is dropped. No entry is ever removed. Each tick of `value`
is taken whole, a published null of an `atomic<V?>` among them, and `key` is
taken whole too.

It keeps the latest value for each key, unlike pandas, whose `groupby` gives
all the rows of a group.

Type Args:
    K: The type of the keys.
    V: The type of the values.

Args:
    value: The value to write. Each tick is read whole.
    key: The key to write under. A struct, a tuple or a collection is given
        as an `atomic`.

Returns:
    The dictionary of the last value under each key.

Ticks:
    At each tick of `value` while `key` is valid, with the one entry written.

Validity:
    Valid from the first such tick.

Examples:
    ~~~hgl
    assert eval group_by(value: [1, 2, 3], key: ["a", "b", "a"]) == [
        delta<dict<str, i64>>(updated: {"a": 1}),
        delta<dict<str, i64>>(updated: {"b": 2}),
        delta<dict<str, i64>>(updated: {"a": 3}),
    ]
    ~~~

Rules:
    STD-17, STD-34
*/
export fn group_by<K, V>(value: atomic<V>, key: atomic<K>) -> dict<K, atomic<V>> {
    when modified(value) && valid(key) {
        return delta<dict<K, atomic<V>>>(updated: {key: delta_value(value)})
    }
}

/**
The sum of a collection's members, from zero.

A list's members are added in its order, and a dictionary's values in the order
the dictionary gives, which the language does not fix: the last digits of an
`f64` sum of a dictionary may differ between implementations. The sum of none
is zero.

On a connection `sum` is the lift of its candidates: it is evaluated at each
tick of its collection, and writes the sum, an equal one included.

| Collection | The lift is given it | What is added |
| --- | --- | --- |
| `list<V>` | Where it is `valid` | Every position. A position with no value is NaN for an `f64`, and so is the sum; for an `i64` the read fails the node |
| `list<V, N>`, `[a, b]` among them | Where it is `all_valid` | Every position |
| `dict<K, V>` | Where it is `valid` | The value of each entry that has one |

Type Args:
    C: The type of the collection.
    V: The type of the sum: an `i64` or an `f64`.

Args:
    items: The collection to add up.

Returns:
    The sum of the members of `items`.

Examples:
    ~~~hgl
    assert sum([1, 2, 3]) == 6
    assert sum([1.5, 2.5]) == 4.0
    let held: dict<str, i64> = {"a": 1, "b": 2}
    assert sum(held) == 3
    ~~~

Rules:
    STD-17, STD-19, STD-34, STD-37
*/
export operator sum<C, V>(items: C) -> V

/** The candidate for a list of `i64`: the members in order. */
impl const fn sum(items: list<i64>) -> i64 {
    var total = 0
    for item in items { total += item }
    return total
}

/** The candidate for a list of `f64`: the members in order. */
impl const fn sum(items: list<f64>) -> f64 {
    var total = 0.0
    for item in items { total += item }
    return total
}

/** The candidate for a fixed list of `i64`: the members in order. Lifted, it waits for every position. */
impl const fn sum<const N: i64>(items: list<i64, N>) -> i64 {
    var total = 0
    for item in items { total += item }
    return total
}

/** The candidate for a fixed list of `f64`: the members in order. Lifted, it waits for every position. */
impl const fn sum<const N: i64>(items: list<f64, N>) -> f64 {
    var total = 0.0
    for item in items { total += item }
    return total
}

/** The candidate for a dictionary of `i64`: the values in the order it gives. */
impl const fn sum<K>(items: dict<K, i64>) -> i64 {
    var total = 0
    for key, item in items { total += item }
    return total
}

/** The candidate for a dictionary of `f64`: the values in the order it gives. */
impl const fn sum<K>(items: dict<K, f64>) -> f64 {
    var total = 0.0
    for key, item in items { total += item }
    return total
}

=== hgl/std/collection/order.hgl
module std.collection part order

use std.math::{is_nan}

# The positions of `values` in ascending order of their values, equal values in the
# order of their positions: a merge sort from runs of one, n log n comparisons
# whatever the input. No member is a NaN.
const fn ascending_positions(values: list<f64>) -> list<i64> {
    let n = len(values)
    var order: list<i64> = []
    for i in 0..<n { append(order, i) }
    var width = 1
    while width < n {
        var merged: list<i64> = []
        var low = 0
        while low < n {
            let mid = if low + width < n { low + width } else { n }
            let high = if mid + width < n { mid + width } else { n }
            var a = low
            var b = mid
            while a < mid || b < high {
                # The right run gives its member only where it is strictly less.
                if b >= high || (a < mid && !(values[order[b]] < values[order[a]])) {
                    append(merged, order[a])
                    a += 1
                } else {
                    append(merged, order[b])
                    b += 1
                }
            }
            low = high
        }
        order = merged
        width = 2 * width
    }
    return order
}

# The rank of each member, 1 for the least, equal members sharing the mean of the
# ranks they cover. A NaN has no place in an order, so with one no member has a rank.
const fn ranks_of(values: list<f64>) -> list<f64> {
    let n = len(values)
    var ranks: list<f64> = []
    var ordered = true
    for value in values {
        if is_nan(value) { ordered = false }
        append(ranks, 0.0 / 0.0)
    }
    if !ordered { return ranks }
    let order = ascending_positions(values)
    var low = 0
    while low < n {
        # The run of equal members that begins at `low` covers the ranks low + 1 to high.
        var high = low + 1
        while high < n && values[order[high]] == values[order[low]] { high += 1 }
        let shared = convert<f64>(low + 1 + high) / 2.0
        for i in low..<high { ranks[order[i]] = shared }
        low = high
    }
    return ranks
}

/**
The ascending rank of each member of a collection.

A member's rank is the number of members less than it, plus half the number
equal to it, including itself, plus one half. Equal members share the mean
of the places they cover. Infinities take their place in the order. A NaN
member makes every rank NaN, and an empty collection gives an empty result.

For a collection `x` of `n` members with defined ranks, `(rank(x) - 0.5) / n`
lies between 0 and 1 for each member. The rank from the top is `n + 1 - rank`.

On a connection `rank` is the lift of its candidates. It evaluates at each tick
of its collection that meets the conditions below and writes the ranks even
when they are unchanged.

| Collection | The lift is given it | What is read |
| --- | --- | --- |
| `list<f64>` | Where it is `valid` | Every position, with NaN for a position with no value |
| `list<f64, N>`, `[a, b]` among them | Where it is `all_valid` | Every position |
| `dict<K, f64>` | Where it is `valid` | The value of each entry that has one |
| `rolling_window` | Once it holds its least number of values | The list of held values, oldest first |

Type Args:
    C: The type of the input collection.
    R: The type of the rank collection.

Args:
    values: The collection whose members are ranked.

Returns:
    The ranks as `f64` values at their original positions or under their original keys.

Examples:
    ~~~hgl
    assert rank([3.0, 1.0, 2.0]) == [3.0, 1.0, 2.0]
    assert rank([1.0, 2.0, 2.0, 3.0]) == [1.0, 2.5, 2.5, 4.0]
    ~~~

Rules:
    STD-17, STD-19, STD-37, STD-40, STDCOLLECTION-31, STDCOLLECTION-32
*/
export operator rank<C, R>(values: C) -> R

/** Ranks the members of a variable-length list at their original positions. */
impl const fn rank(values: list<f64>) -> list<f64> => ranks_of(values)

/** Ranks the members of a fixed-length list, keeping its length and positions. */
impl const fn rank<const N: i64>(values: list<f64, N>) -> list<f64, N> {
    let ranks = ranks_of(values)
    var placed = values
    for i in 0..<N { placed[i] = ranks[i] }
    return placed
}

/** Ranks the values of a dictionary under their original keys. */
impl const fn rank<K>(values: dict<K, f64>) -> dict<K, f64> {
    var names: list<K> = []
    var members: list<f64> = []
    for key, value in values {
        append(names, key)
        append(members, value)
    }
    let ranks = ranks_of(members)
    var placed: dict<K, f64> = {:}
    for i in 0..<len(names) { placed[names[i]] = ranks[i] }
    return placed
}

=== hgl/std/collection/quantile.hgl
module std.collection part quantile

use std.math::{is_finite, product_error}

struct QuantileOffset {
    share: f64
    residual: f64
}

# The residual is signed in the direction of increasing rank. Restore it
# together with the product error after cancellation at the nearer member.
const fn between(low: f64, high: f64, offset: QuantileOffset) -> f64 {
    let share = offset.share
    let along = if share < 0.0 { 1.0 + share } else { share }
    let rest = if share < 0.0 { -share } else { 1.0 - share }
    if along <= 0.0 || low == high { return low }
    if rest <= 0.0 { return high }
    # Sum across zero before halving so subnormal products round only once.
    if along == 0.5 && offset.residual == 0.0 && low < 0.0 && high > 0.0 { return (low + high) * 0.5 }
    if !is_finite(low) || !is_finite(high) { return low * rest + high * along }
    # Halve finite endpoints when their distance exceeds the finite range.
    # Both endpoints then participate in the same compensated interpolation.
    let units = if is_finite(high - low) { 1.0 } else { 2.0 }
    let left = low / units
    let right = high / units
    let step = right - left
    let base = if share < 0.0 { right } else { left }
    let found = base + share * step
    # Leave room for the 27-bit split in product_error.
    let scale = if step >= 1e300 { 4294967296.0 } else { 1.0 }
    let lost = product_error(share, step / scale) * scale + offset.residual * step
    return (found + (lost + share * addition_error(right, -left, step))) * units
}

# How far the place of q lies past a member, both counted from zero.
# Definition 8 has the zero-based place ((3n + 1) q - 2) / 3. Rounding
# cannot hide on which side of the member it lies.
const fn unbiased_offset(count: f64, q: f64, member: f64) -> QuantileOffset {
    let factor = 3.0 * count + 1.0
    let place = 3.0 * member + 2.0
    let difference = factor * q - place
    let low = product_error(factor, q)
    let numerator = difference + low
    let share = numerator / 3.0
    let remainder = addition_error(difference, low, numerator) - product_less(share, 3.0, numerator)
    return QuantileOffset(share: share, residual: remainder / 3.0)
}

# Definition 7 rounds its place as NumPy does. For q below 1 the rounded
# product stays below count - 1.
const fn numpy_offset(count: f64, q: f64, member: f64) -> QuantileOffset {
    return QuantileOffset(share: (count - 1.0) * q - member, residual: 0.0)
}

const fn quantile_of(values: list<f64>, q: f64, offset_of: const fn(f64, f64, f64) -> QuantileOffset) -> f64
    expect q >= 0.0 && q <= 1.0 raises "std.collection.quantile_range"
{
    let n = len(values)
    if n == 0 { return no_number() }
    for value in values { if value != value { return value } }
    let order = ascending_positions(values)
    let count = convert<f64>(n)
    # Measure from the nearest member, where the side of the place matters.
    var nearest: i64 = convert<i64>(offset_of(count, q, 0.0).share + 0.5, rounding: .floor)
    if nearest < 0 { nearest = 0 }
    if nearest > n - 1 { nearest = n - 1 }
    let offset = offset_of(count, q, convert<f64>(nearest))
    let member = values[order[nearest]]
    if offset.share < 0.0 && nearest > 0 {
        return between(values[order[nearest - 1]], member, offset)
    }
    if offset.share > 0.0 && nearest < n - 1 {
        return between(member, values[order[nearest + 1]], offset)
    }
    return member
}

const fn quantile_dict<K>(values: dict<K, f64>, q: f64, offset_of: const fn(f64, f64, f64) -> QuantileOffset) -> f64
    expect q >= 0.0 && q <= 1.0 raises "std.collection.quantile_range"
{
    return quantile_of(values_of(values), q, offset_of)
}

/**
Estimates the value below which the share `q` of a distribution lies.

The default follows Hyndman and Fan's definition 8, interpolating at the
one-based place `(n + 1/3) * q + 1/3` in ascending order. It is approximately
median-unbiased for any distribution. Definition 7 uses `1 + (n - 1) * q`,
which draws the tails toward the middle in small samples. Places at or beyond
either end give the corresponding extreme. Interpolation stays within the
two members and gives equal neighbours exactly. An empty collection or a NaN
member gives NaN. Between a finite member and an infinity the result is that
infinity, and between opposite infinities it is NaN.
The median is `quantile{q: 0.5}(values)`.

Use `median_unbiased: false` when compatibility with the default of NumPy or
pandas is required. For the numbers 1 to 20 the 5 % point is 1.35 by default
and 1.95 with this option.

On a connection the operator lifts as `mean` does.

| Collection | The lift is given it | What is read |
| --- | --- | --- |
| `list<f64>` | Where it is `valid` | Every position, with NaN for a position with no value |
| `list<f64, N>`, including `[a, b, c]` | Where it is `all_valid` | Every position |
| `dict<K, f64>` | Where it is `valid` | The value of each entry that has one |
| `rolling_window` | Once it holds its least number of values | The list of held values, oldest first |

Type Args:
    C: The type of the input collection.
    V: The result type, `f64` for every candidate.

Args:
    values: The collection of sample values.

Options:
    q: The required share from 0 to 1, inclusive, fixed when the graph is built.
    median_unbiased: Use definition 8 by default or definition 7 when false.

Returns:
    The estimated quantile as an `f64`.

Raises:
    std.collection.quantile_range: The call receives a q outside 0 to 1 or NaN.
        On a connection this is raised when the lift first receives its collection.

Examples:
    ~~~hgl
    assert quantile{q: 0.5}([10.0, 11.0, 1000.0, 12.0, 13.0]) == 12.0
    assert quantile{q: 0.25, median_unbiased: false}([1.0, 2.0, 3.0, 4.0]) == 1.75
    ~~~

Rules:
    STD-17, STD-19, STD-37, STD-40, STDCOLLECTION-33, STDCOLLECTION-34,
    STDCOLLECTION-35, STDCOLLECTION-36
*/
export operator quantile<C, V, const median_unbiased: bool = true>{q: f64}(values: C) -> V

/** Estimates a median-unbiased quantile of a variable-length list. */
impl const fn quantile<const median_unbiased: bool>{q: f64}(values: list<f64>) -> f64
    requires median_unbiased == true => quantile_of(values, q, unbiased_offset)

/** Gives the NumPy-style quantile of a variable-length list. */
impl const fn quantile<const median_unbiased: bool>{q: f64}(values: list<f64>) -> f64
    requires median_unbiased == false => quantile_of(values, q, numpy_offset)

/** Estimates a median-unbiased quantile of a fixed-length list. */
impl const fn quantile<const N: i64, const median_unbiased: bool>{q: f64}(values: list<f64, N>) -> f64
    requires median_unbiased == true => quantile_of(values, q, unbiased_offset)

/** Gives the NumPy-style quantile of a fixed-length list. */
impl const fn quantile<const N: i64, const median_unbiased: bool>{q: f64}(values: list<f64, N>) -> f64
    requires median_unbiased == false => quantile_of(values, q, numpy_offset)

/** Estimates a median-unbiased quantile of the values of a dictionary. */
impl const fn quantile<K, const median_unbiased: bool>{q: f64}(values: dict<K, f64>) -> f64
    requires median_unbiased == true => quantile_dict(values, q, unbiased_offset)

/** Gives the NumPy-style quantile of the values of a dictionary. */
impl const fn quantile<K, const median_unbiased: bool>{q: f64}(values: dict<K, f64>) -> f64
    requires median_unbiased == false => quantile_dict(values, q, numpy_offset)

=== hgl/std/collection/statistics.hgl
module std.collection part statistics

use std.math::{is_finite, is_nan, product_error}

# NaN has no literal (NUM-3).
const fn no_number() -> f64 => 0.0 / 0.0

const fn magnitude(value: f64) -> f64 {
    if value < 0.0 { return -value }
    return value
}

const fn addition_error(total: f64, term: f64, next: f64) -> f64 {
    if magnitude(total) >= magnitude(term) { return (total - next) + term }
    return (term - next) + total
}

# A product less a number near it, with the product's rounding error restored
# after the subtraction. The sign is that of the exact difference.
const fn product_less(left: f64, right: f64, less: f64) -> f64 {
    return (left * right - less) + product_error(left, right)
}

# Recover the low bits lost at each addition before dividing by the count.
const fn average_offsets(values: list<f64>, origin: f64, scale: f64) -> f64 {
    var total = 0.0
    var errors: list<f64> = []
    var unscaled_remainder = 0.0
    for value in values {
        let scaled = value / scale
        # Recover scaling roundoff in the original units, including values
        # that rounded up from the subnormal range to the smallest normal.
        if scale != 1.0 && magnitude(scaled) <= 2.2250738585072014e-308 {
            unscaled_remainder += value - scaled * scale
        }
        let offset = scaled - origin
        let next = total + offset
        if !is_finite(next) { return next }
        # Only inexact additions need a pass over the nonoverlapping parts.
        let lost = addition_error(total, offset, next)
        if lost != 0.0 { errors = with_term(errors, lost) }
        total = next
    }
    # Cancel across all parts before dividing, so even a subnormal sum
    # gets a single rounding at division.
    let combined = if len(errors) == 0 { total } else { total_of(with_term(errors, total)) }
    let count = convert<f64>(len(values))
    if scale != 1.0 {
        if unscaled_remainder != 0.0 {
            let restored = combined * scale
            if is_finite(restored) { return (restored + unscaled_remainder) / count }
        }
        return combined * (scale / count)
    }
    return combined / count
}

const fn mean_of(values: list<f64>) -> f64 {
    if len(values) == 0 { return no_number() }
    let first = values[0]
    var nonfinite = 0.0
    var origin = first
    for value in values {
        if is_finite(value) {
            # For mixed signs, shifting to zero preserves small members.
            if (first >= 0.0 && value < 0.0) || (first <= 0.0 && value > 0.0) {
                origin = 0.0
            }
        } else {
            nonfinite += value
        }
    }
    if !is_finite(nonfinite) { return nonfinite }
    let offset = average_offsets(values, origin, 1.0)
    if offset == 0.0 { return origin }
    let average = origin + offset
    if is_finite(average) { return average }

    # Halve the terms only as much as needed. Normalizing by the largest
    # member can erase small terms that survive cancellation of large ones.
    var scale = 2.0
    for attempt in 0..<64 {
        let scaled_average = average_offsets(values, 0.0, scale)
        if is_finite(scaled_average) { return scaled_average }
        scale *= 2.0
    }
    return no_number()
}

const fn divisor(count: i64, ddof: i64) -> f64 {
    if ddof < 0 { return convert<f64>(count) - convert<f64>(ddof) }
    return convert<f64>(count - ddof)
}

# Add a term to a sum held exactly, as parts that do not overlap and grow in
# size (Shewchuk, 1997).
const fn with_term(parts: list<f64>, term: f64) -> list<f64> {
    var kept: list<f64> = []
    var carried = term
    for piece in parts {
        let next = carried + piece
        let lost = addition_error(carried, piece, next)
        if lost != 0.0 { append(kept, lost) }
        carried = next
    }
    if carried != 0.0 { append(kept, carried) }
    return kept
}

# Add factor * left * right to a sum held exactly.
const fn with_product(parts: list<f64>, factor: f64, left: f64, right: f64) -> list<f64> {
    let product = left * right
    let low = product_error(left, right)
    let high_part = factor * product
    let low_part = factor * low
    var found = with_term(parts, product_error(factor, low))
    found = with_term(found, low_part)
    found = with_term(found, product_error(factor, product))
    return with_term(found, high_part)
}

const fn total_of(parts: list<f64>) -> f64 {
    var total = 0.0
    for piece in parts { total += piece }
    return total
}

# Members come in three tiers: below 1e-105, up to 1e105, and above. In units of
# 2^-700, 1 and 2^700 every product and its rounding error is a normal number.
const fn tier_of(value: f64) -> i64 {
    let size = magnitude(value)
    if size < 1e-105 { return 0 }
    if size <= 1e105 { return 1 }
    return 2
}

const fn in_tier(value: f64, tier: i64) -> f64 {
    if tier == 0 { return value * 5.260135901548374e210 }
    if tier == 2 { return value * 1.90109156629516e-211 }
    return value
}

const fn tier_sum(values: list<f64>, tier: i64) -> list<f64> {
    var parts: list<f64> = []
    for value in values {
        if tier_of(value) == tier { parts = with_term(parts, in_tier(value, tier)) }
    }
    return parts
}

const fn floor_of(value: f64) -> f64 => convert<f64>(convert<i64>(value, rounding: .floor))

# The exact sum over the divisor, rounded once to a whole number of the smallest
# subnormals. A step is that subnormal in the units of the sum, and found is the
# quotient to within a quarter step. So only the midpoint above whole can be
# near, and the exact sum tells the side. A tie goes to the even neighbour. A
# negative quotient that rounds to zero gives negative zero, as a product does.
const fn subnormal_of(parts: list<f64>, divided_by: f64, found: f64, step: f64) -> f64 {
    let whole = floor_of(found / step - 0.25)
    let side = total_of(with_product(parts, -divided_by, whole + 0.5, step))
    let odd = whole != 2.0 * floor_of(whole * 0.5)
    let rounded = if side > 0.0 || (side == 0.0 && odd) { whole + 1.0 } else { whole }
    if rounded == 0.0 && found < 0.0 { return -0.0 }
    return rounded * 5e-324
}

# The moment as (n * sum(x * y) - sum(x) * sum(y)) / (n * count), with the
# numerator exact until the division. The products of two tiers have a level
# from 0 to 4, each 2^700 times the one below.
const fn exact_moment(left: list<f64>, right: list<f64>, count: f64) -> f64 {
    let n = len(left)
    let members = convert<f64>(n)
    var parts: list<f64> = []
    var level = 4
    var settled = false
    while !settled {
        for left_tier in 0..<3 {
            let right_tier = level - left_tier
            if right_tier >= 0 && right_tier <= 2 {
                for i in 0..<n {
                    if tier_of(left[i]) == left_tier && tier_of(right[i]) == right_tier {
                        parts = with_product(parts, members, in_tier(left[i], left_tier), in_tier(right[i], right_tier))
                    }
                }
                let left_parts = tier_sum(left, left_tier)
                let right_parts = tier_sum(right, right_tier)
                for left_part in left_parts {
                    for right_part in right_parts { parts = with_product(parts, -1.0, left_part, right_part) }
                }
            }
        }
        # A sum this large leaves the lower levels beyond its last digit.
        # Otherwise it fits in the units of the next level.
        settled = level == 0 || magnitude(total_of(parts)) > 1e60
        if !settled {
            var lowered: list<f64> = []
            for piece in parts { append(lowered, piece * 5.260135901548374e210) }
            parts = lowered
            level = level - 1
        }
    }
    let divided_by = members * count
    var found = total_of(parts) / divided_by
    # Rounding above and again on leaving the units could lose a subnormal
    # result. The steps are 2^326 and 2^-374, and the limits 2^50 steps.
    if level == 0 && magnitude(found) < 1.5391408670466593e113 {
        return subnormal_of(parts, divided_by, found, 1.3670317029893825e98)
    }
    if level == 1 && magnitude(found) < 2.926047721682624e-98 {
        return subnormal_of(parts, divided_by, found, 2.598852441411225e-113)
    }
    while level > 2 {
        found *= 5.260135901548374e210
        level = level - 1
    }
    while level < 2 {
        found *= 1.90109156629516e-211
        level += 1
    }
    return found
}

# The sum of the products of the distances from the centres, divided by the
# count. The products and the rounding of each distance, product and addition
# are summed apart. The residue product corrects the rounding left in the means.
const fn moment_of(
    left: list<f64>, right: list<f64>, left_centre: f64, right_centre: f64, count: f64
) -> f64 {
    let n = len(left)
    var products = 0.0
    var lost = 0.0
    var product_size = 0.0
    var left_residue = 0.0
    var left_lost = 0.0
    var left_size = 0.0
    var right_residue = 0.0
    var right_lost = 0.0
    var right_size = 0.0
    for i in 0..<n {
        let left_off = left[i] - left_centre
        let right_off = right[i] - right_centre
        let left_error = addition_error(left[i], -left_centre, left_off)
        let right_error = addition_error(right[i], -right_centre, right_off)
        let product = left_off * right_off
        let next_products = products + product
        let next_left = left_residue + left_off
        let next_right = right_residue + right_off
        lost += addition_error(products, product, next_products)
        lost += product_error(left_off, right_off)
        lost += left_off * right_error + right_off * left_error
        left_lost += addition_error(left_residue, left_off, next_left) + left_error
        right_lost += addition_error(right_residue, right_off, next_right) + right_error
        products = next_products
        left_residue = next_left
        right_residue = next_right
        product_size += magnitude(product)
        left_size += magnitude(left_off)
        right_size += magnitude(right_off)
    }
    # Every member of a list is its mean.
    if left_size == 0.0 || right_size == 0.0 { return 0.0 }
    let correction = (left_residue + left_lost) * (right_residue + right_lost) / convert<f64>(n)
    let total = (products - correction) + lost
    let size = magnitude(total)
    # Rounding reaches the result only where the total is small beside what was
    # added, or where a product left the range of normal numbers. A NaN or an
    # infinity fails the comparisons.
    let extent = product_size + left_size * right_size / convert<f64>(n)
    if is_finite(total) && size >= 1e-290 && size >= magnitude(correction) && size >= 1e-8 * extent {
        return total / count
    }
    return exact_moment(left, right, count)
}

const fn variance_of(values: list<f64>, ddof: i64) -> f64 {
    let n = len(values)
    let count = divisor(n, ddof)
    if n == 0 || count <= 0.0 { return no_number() }
    let centre = mean_of(values)
    if !is_finite(centre) { return no_number() }

    let found = moment_of(values, values, centre, centre, count)
    if found <= 0.0 { return 0.0 }
    return found
}

const fn covariance_of(left: list<f64>, right: list<f64>, ddof: i64) -> f64
    expect len(left) == len(right) raises "std.collection.length"
{
    let n = len(left)
    let count = divisor(n, ddof)
    if n == 0 || count <= 0.0 { return no_number() }
    let left_centre = mean_of(left)
    let right_centre = mean_of(right)
    if !is_finite(left_centre) || !is_finite(right_centre) { return no_number() }
    return moment_of(left, right, left_centre, right_centre, count)
}

const fn values_of<K>(items: dict<K, f64>) -> list<f64> {
    var values: list<f64> = []
    for key, value in items { append(values, value) }
    return values
}

const fn greatest_of(values: list<f64>) -> f64 {
    if len(values) == 0 { return no_number() }
    var best = values[0]
    for value in values { if value > best || is_nan(value) { best = value } }
    return best
}

const fn least_of(values: list<f64>) -> f64 {
    if len(values) == 0 { return no_number() }
    var best = values[0]
    for value in values { if value < best || is_nan(value) { best = value } }
    return best
}

/**
The arithmetic mean of a collection's members.

An empty collection or a NaN member gives NaN. Equal members give their common
value exactly. Infinite members give the result of IEEE addition.

On a connection `mean` is the lift of its candidates.

| Collection | The lift is given it | What is read |
| --- | --- | --- |
| `list<f64>` | Where it is `valid` | Every position, with NaN for a position with no value |
| `list<f64, N>` | Where it is `all_valid` | Every position |
| `dict<K, f64>` | Where it is `valid` | The value of each entry that has one |
| `rolling_window` | Once it holds its least number of values | The list of held values, oldest first |

Type Args:
    C: The type of the collection.
    V: The result type, `f64`.

Args:
    values: The collection of members.

Returns:
    The sum of the members divided by their count.

Examples:
    ~~~hgl
    assert mean([0.1, 0.1, 0.1]) == 0.1
    ~~~

Rules:
    STD-17, STD-19, STD-37, STDCOLLECTION-21, STDCOLLECTION-22, STDCOLLECTION-26
*/
export operator mean<C, V>(values: C) -> V

/** The candidate for a list of `f64`: the members in order. */
impl const fn mean(values: list<f64>) -> f64 => mean_of(values)
/** The candidate for a fixed list of `f64`: the members in order. */
impl const fn mean<const N: i64>(values: list<f64, N>) -> f64 => mean_of(values)
/** The candidate for a dictionary of `f64`: the values in the order it gives. */
impl const fn mean<K>(values: dict<K, f64>) -> f64 => mean_of(values_of(values))

/**
The variance of a collection's members.

The divisor is the count less `ddof`, which defaults to 1 for sample variance.
Set it to 0 for population variance. An empty collection, a nonpositive divisor,
or a NaN or infinite member gives NaN. Otherwise the result is nonnegative and
is exactly 0.0 for equal members.

On a connection `variance` is the lift of its candidates.

| Collection | The lift is given it | What is read |
| --- | --- | --- |
| `list<f64>` | Where it is `valid` | Every position, with NaN for a position with no value |
| `list<f64, N>` | Where it is `all_valid` | Every position |
| `dict<K, f64>` | Where it is `valid` | The value of each entry that has one |
| `rolling_window` | Once it holds its least number of values | The list of held values, oldest first |

Type Args:
    C: The type of the collection.
    V: The result type, `f64`.

Args:
    values: The collection of members.
    ddof: The count adjustment for the divisor.

Returns:
    The corrected sum of squared distances from the mean, divided by the divisor.

Examples:
    ~~~hgl
    assert variance([1.0, 2.0, 6.0]) == 7.0
    ~~~

Rules:
    STD-17, STD-19, STD-37, STDCOLLECTION-21, STDCOLLECTION-23, STDCOLLECTION-26
*/
export operator variance<C, V>{ddof: i64 = 1}(values: C) -> V

/** The candidate for a list of `f64`: the members in order. */
impl const fn variance{ddof: i64 = 1}(values: list<f64>) -> f64 => variance_of(values, ddof)
/** The candidate for a fixed list of `f64`: the members in order. */
impl const fn variance<const N: i64>{ddof: i64 = 1}(values: list<f64, N>) -> f64 => variance_of(values, ddof)
/** The candidate for a dictionary of `f64`: the values in the order it gives. */
impl const fn variance<K>{ddof: i64 = 1}(values: dict<K, f64>) -> f64 => variance_of(values_of(values), ddof)

/**
The covariance of two lists paired by position.

Lists of different lengths fail with `std.collection.length`. For equal lengths,
empty lists, a nonpositive divisor, or any NaN or infinite member give NaN.
The divisor is the count less `ddof`, which defaults to 1 for sample covariance.
Set it to 0 for population covariance. For two windows, read both streams at
the ticks of one clock with `sample(bar, a)` and `sample(bar, b)` before forming
the windows so that their positions correspond.

On a connection `covariance` is the lift of its candidates.

| Collection | The lift is given it | What is read |
| --- | --- | --- |
| `list<f64>` | Where it is `valid` | Every position, with NaN for a position with no value |
| `rolling_window` | Once it holds its least number of values | The list of held values, oldest first |

Type Args:
    C: The type of the lists.
    V: The result type, `f64`.

Args:
    left: The first list.
    right: The second list.
    ddof: The count adjustment for the divisor.

Returns:
    The corrected sum of products of distances from each list's mean, divided by the divisor.

Examples:
    ~~~hgl
    assert covariance([1.0, 2.0, 6.0], [1.0, 2.0, 6.0]) == 7.0
    ~~~

Rules:
    STD-17, STD-19, STD-37, STDCOLLECTION-21, STDCOLLECTION-24, STDCOLLECTION-26
*/
export operator covariance<C, V>{ddof: i64 = 1}(left: C, right: C) -> V

/** The candidate for two lists of `f64`: members paired by position. */
impl const fn covariance{ddof: i64 = 1}(left: list<f64>, right: list<f64>) -> f64 => covariance_of(left, right, ddof)

/**
The greatest member of a collection.

An empty collection or a NaN member gives NaN. Infinities participate in the
comparison like other members.

On a connection `max` is the lift of its candidates.

| Collection | The lift is given it | What is read |
| --- | --- | --- |
| `list<f64>` | Where it is `valid` | Every position, with NaN for a position with no value |
| `list<f64, N>` | Where it is `all_valid` | Every position |
| `dict<K, f64>` | Where it is `valid` | The value of each entry that has one |
| `rolling_window` | Once it holds its least number of values | The list of held values, oldest first |

Type Args:
    C: The type of the collection.
    V: The result type, `f64`.

Args:
    values: The collection of members.

Returns:
    The greatest member.

Examples:
    ~~~hgl
    assert max([1.0, 3.0, 2.0]) == 3.0
    ~~~

Rules:
    STD-17, STD-19, STD-37, STDCOLLECTION-21, STDCOLLECTION-25
*/
export operator max<C, V>(values: C) -> V

/** The candidate for a list of `f64`: the members in order. */
impl const fn max(values: list<f64>) -> f64 => greatest_of(values)
/** The candidate for a fixed list of `f64`: the members in order. */
impl const fn max<const N: i64>(values: list<f64, N>) -> f64 => greatest_of(values)
/** The candidate for a dictionary of `f64`: the values in the order it gives. */
impl const fn max<K>(values: dict<K, f64>) -> f64 => greatest_of(values_of(values))

/**
The least member of a collection.

An empty collection or a NaN member gives NaN. Infinities participate in the
comparison like other members.

On a connection `min` is the lift of its candidates.

| Collection | The lift is given it | What is read |
| --- | --- | --- |
| `list<f64>` | Where it is `valid` | Every position, with NaN for a position with no value |
| `list<f64, N>` | Where it is `all_valid` | Every position |
| `dict<K, f64>` | Where it is `valid` | The value of each entry that has one |
| `rolling_window` | Once it holds its least number of values | The list of held values, oldest first |

Type Args:
    C: The type of the collection.
    V: The result type, `f64`.

Args:
    values: The collection of members.

Returns:
    The least member.

Examples:
    ~~~hgl
    assert min([1.0, 3.0, 2.0]) == 1.0
    ~~~

Rules:
    STD-17, STD-19, STD-37, STDCOLLECTION-21, STDCOLLECTION-25
*/
export operator min<C, V>(values: C) -> V

/** The candidate for a list of `f64`: the members in order. */
impl const fn min(values: list<f64>) -> f64 => least_of(values)
/** The candidate for a fixed list of `f64`: the members in order. */
impl const fn min<const N: i64>(values: list<f64, N>) -> f64 => least_of(values)
/** The candidate for a dictionary of `f64`: the values in the order it gives. */
impl const fn min<K>(values: dict<K, f64>) -> f64 => least_of(values_of(values))

=== hgl/std/file.hgl
/** The lines of a file, read once or followed. */
module std.file

errors {
    /**
    The file cannot be opened, is missing without `follow`, or is not a regular file.

    Examples:
        ~~~hgl
        let line: result<str?, error> = err(error(code: "std.file.open", message: "cannot open events.txt"))
        assert is_err(line) && line.error.code == "std.file.open"
        ~~~

    Rules:
        STD-21, STDFILE-7, STDFILE-8
    */
    "std.file.open",
    /**
    A read from the open file failed.

    Examples:
        ~~~hgl
        let line: result<str?, error> = err(error(code: "std.file.read", message: "cannot read events.txt"))
        assert is_err(line) && line.error.code == "std.file.read"
        ~~~

    Rules:
        STD-21, STDFILE-8
    */
    "std.file.read",
    /**
    A line is not valid UTF-8.

    Examples:
        ~~~hgl
        let line: result<str?, error> = err(error(code: "std.file.encoding", message: "invalid UTF-8"))
        assert is_err(line) && line.error.code == "std.file.encoding"
        ~~~

    Rules:
        STD-21, STDFILE-8
    */
    "std.file.encoding",
    /**
    A line exceeds `max_line_length` bytes, excluding its line ending.

    Examples:
        ~~~hgl
        let line: result<str?, error> = err(error(code: "std.file.line_length", message: "line too long"))
        assert is_err(line) && line.error.code == "std.file.line_length"
        ~~~

    Rules:
        STD-21, STDFILE-8
    */
    "std.file.line_length"
}

/**
The lines of one file in order.

Options:
    - `path`: Selects the binding. Omit it for the default binding.

Returns:
    `ok(text)` for a line, `ok(null)` at the end of a read-once file, or
    one final `err(e)`. A followed file is silent at its current end.
    LF and a CR immediately before it are removed. A blank line is `ok("")`.

Ticks:
    Once per line, including repeats, followed by one tick for an end or failure.

Validity:
    The feed takes no inputs. It becomes valid at its first publication.
    Neither an end nor a failure ends the run.

Examples:
    ~~~hgl
    fn lines_then_end() -> result<str?, error> {
        yield 1ms: ok("ready")
        yield 1ms: ok(null)
    }
    adaptor scripted_file serves file_input {
        file_input = lines_then_end()
    }
    fn read_lines() -> result<str?, error> => file_lines()

    bind scripted_file
    bind file_service
    assert eval read_lines() == [1.001ms: ok("ready"), 2.001ms: ok(null)]
    ~~~

Rules:
    STDFILE-1, STDFILE-2, STDFILE-3, STDFILE-4, STDFILE-8, STDFILE-9,
    STDFILE-11, SVC-4
*/
export feed file_lines() -> result<str?, error>

/**
The reader's channel to `file_service`. In simulation bind an HGL reader.

Options:
    - `path`: Selects the channel binding. If omitted, it inherits the
      calling adaptor's binding path.

Returns:
    `ok(text)` for a line, `ok(null)` for EOF in read-once mode, or `err(e)`
    for a terminal failure. Channel status can arrive ahead of queued lines.

Ticks:
    Once per delivered line, including repeats, and once at EOF or failure.

Validity:
    The channel takes no input. Its result becomes valid when the reader's
    first value is delivered.

Examples:
    Bind the scripted reader to `file_input` and read it through `file_service`.

    ~~~hgl
    fn one_line() -> result<str?, error> { yield 1ms: ok("ready") }
    adaptor scripted_input serves file_input {
        file_input = one_line()
    }
    fn read_input() -> result<str?, error> => file_lines()

    bind scripted_input
    bind file_service
    assert eval read_input() == [1.001ms: ok("ready")]
    ~~~

Rules:
    STDFILE-1, STDFILE-3, STDFILE-4, STDFILE-8, STDFILE-12, STDFILE-13,
    SVC-3, SVC-12, CSVC-12
*/
export channel file_input() -> result<str?, error>

/**
Serves `file_lines` from `file_input` at the same binding path.

Returns:
    The reader's line, end or failure as delivered by the channel.

Ticks:
    Once for every channel publication. Changes to channel status do not tick the feed.

Validity:
    With a reader bound, the feed becomes valid at the first channel publication.

Examples:
    ~~~hgl
    fn empty_file() -> result<str?, error> { yield 1ms: ok(null) }
    adaptor scripted_empty serves file_input {
        file_input = empty_file()
    }
    fn read_empty() -> result<str?, error> => file_lines{path: "events"}()

    bind scripted_empty at "events"
    bind file_service at "events"
    assert eval read_empty() == [1.001ms: ok(null)]
    ~~~

Rules:
    STDFILE-1, STDFILE-3, STDFILE-8, STDFILE-11, STDFILE-12, STDFILE-13
*/
export adaptor file_service serves file_lines {
    file_lines = file_input()
}

=== hgl/std/file/native.hgl
module std.file part native

/**
Reads a UTF-8 file from byte zero and delivers its lines to `file_input`.

Options:
    - `file_name`: The file to open. Required.
    - `follow`: Defaults to `false`, which reads once. With `true`, wait for
      the name to exist and then for complete lines. Follow replacements by
      name and restart at byte zero after an observed truncation. Discard an
      unfinished line on replacement or truncation.
    - `max_line_length`: Maximum bytes per line, excluding LF and any CR
      immediately before it. Defaults to 1,048,576. A negative limit counts as zero.

Returns:
    Lines as `ok(text)`, then `ok(null)` in read-once mode or one `err(e)`
    on failure. A followed file publishes a line once its LF arrives.

Ticks:
    Once per line, including repeats, and once for an EOF or a failure.
    The reader waits for queue space when the consumer falls behind.

Validity:
    Admitted in real time. The channel result is valid from the first
    delivered value. A failure ends the reader and sets terminal status.

Examples:
    This application needs a real-time run and a local UTF-8 file named
    `events.txt`.

    ~~~hgl no-run
    application examples.read_events

    use std.file::{file_lines, file_reader, file_service}

    fn read_events() -> result<str?, error> => file_lines()

    inject run_config{length: 5s}
    bind file_service
    bind file_reader{file_name: "events.txt"}
    run read_events()
    ~~~

Rules:
    STDFILE-1, STDFILE-2, STDFILE-3, STDFILE-4, STDFILE-5, STDFILE-6,
    STDFILE-7, STDFILE-8, STDFILE-9, STDFILE-10, STDFILE-11, STDFILE-12, STDFILE-13
*/
export native adaptor file_reader{
    file_name: str, follow: bool = false, max_line_length: i64 = 1_048_576,
} serves file_input

=== hgl/std/math.hgl
/** Mathematics beyond core's basic operations. */
module std.math

errors {
    /** The low limit is above the high one, or a limit is NaN (STDMATH-4). */
    "std.math.clip_range",
    /** The base of a logarithm is zero, negative, 1 or NaN (STDMATH-12). */
    "std.math.log_base",
    /** The standard deviation is zero, negative or NaN (STDMATH-17). */
    "std.math.standard_deviation",
}

/**
`value`, kept between two limits.

A value below `low` gives `low`, one above `high` gives `high`, and any other
gives itself. The limits are included, and may be equal. A NaN `value` gives
NaN.

On a connection `clip` is its lift: it is evaluated at each tick of an input
once all are valid, and writes the result, an equal one included. A limit may
be a connection too.

Type Args:
    T: The type of the value and of both limits: an `i64` or an `f64`.

Args:
    value: The value to keep between the limits.
    low: The least result. Not above `high`, and not NaN.
    high: The greatest result. Not NaN.

Returns:
    `low`, `high` or `value`.

Raises:
    std.math.clip_range: `low` is above `high`, or a limit is NaN.

Examples:
    ~~~hgl
    assert clip(12.0, 0.0, 10.0) == 10.0
    assert clip(-3, 0, 10) == 0
    assert clip(7, 0, 10) == 7
    ~~~

Rules:
    STD-17, STD-37, STDMATH-2, STDMATH-3, STDMATH-4, STDMATH-5, STDMATH-6
*/
export const fn clip<T>(value: T, low: T, high: T) -> T
    requires T in {i64, f64}
    expect low <= high raises "std.math.clip_range"
{
    if value < low { return low }
    if value > high { return high }
    return value
}

/**
e to the power `value`.

It fails for no argument and follows IEEE: a result too great for an `f64` is
infinity, and NaN gives NaN. The last digits can differ between platforms.

On a connection `exp` is the lift of its candidates: it is evaluated at each
tick of `value`, and writes the result, an equal one included.

Type Args:
    T: The type of the exponent. `std.math` has candidates for `f64` and
        `i64`.

Args:
    value: The exponent.

Returns:
    The power, an `f64`.

Examples:
    ~~~hgl
    assert exp(0.0) == 1.0
    assert exp(1) =={rel: 1e-12} 2.718281828459045
    ~~~

Rules:
    STD-17, STD-37, STDMATH-8, STDMATH-9, STDMATH-20, STDMATH-21
*/
export operator exp<T>(value: T) -> f64

/**
The natural logarithm of `value`: the power of e that gives it.

It fails for no argument and follows IEEE: zero gives negative infinity, and a
value below zero, or NaN, gives NaN. The last digits can differ between
platforms.

On a connection `ln` is the lift of its candidates: it is evaluated at each
tick of `value`, and writes the result, an equal one included.

Type Args:
    T: The type of the value. `std.math` has candidates for `f64` and `i64`.

Args:
    value: The value to take the logarithm of.

Returns:
    The logarithm, an `f64`.

Examples:
    ~~~hgl
    assert ln(1.0) == 0.0
    assert ln(10) =={rel: 1e-12} 2.302585092994046
    ~~~

Rules:
    STD-17, STD-37, STDMATH-8, STDMATH-9, STDMATH-20, STDMATH-21
*/
export operator ln<T>(value: T) -> f64

/**
The logarithm of `value` to the base `base`: the power of `base` that gives it.
The natural logarithm is `ln`.

Every call gives the base. The value follows IEEE: to a finite base above 1,
zero gives negative infinity, and to any base a value below zero, or NaN, gives
NaN. A base of positive infinity is taken: a finite value above zero gives
zero, and zero or infinity gives NaN. Base 10 and
base 2 are exact where the result is a whole number. For another base the last
digits can be off, and can differ between platforms.

On a connection `log` is the lift of its candidates: it is evaluated at each
tick of `value`, and writes the result, an equal one included. For a base that
is a connection, write `ln(value) / ln(base)`.

Type Args:
    T: The type of the value. `std.math` has candidates for `f64` and `i64`.

Args:
    base: The base. Above zero, not 1, and not NaN. Fixed where a graph is
        built.
    value: The value to take the logarithm of.

Returns:
    The logarithm, an `f64`.

Raises:
    std.math.log_base: `base` is zero, negative, 1 or NaN.

Examples:
    ~~~hgl
    assert log{base: 10}(1000.0) == 3.0
    assert log{base: 2}(8) == 3.0
    assert log{base: 5}(125.0) =={rel: 1e-12} 3.0
    ~~~

Rules:
    STD-17, STD-37, STDMATH-10, STDMATH-11, STDMATH-12, STDMATH-13, STDMATH-14,
    STDMATH-15, STDMATH-20, STDMATH-21, STDMATH-22
*/
export operator log<T>{base: f64}(value: T) -> f64

/** The candidate for an `f64`. */
impl const fn exp(value: f64) -> f64 => exp_f64(value)

/** The candidate for an `i64`, taken as an `f64`. */
impl const fn exp(value: i64) -> f64 => exp_f64(convert<f64>(value))

/** The candidate for an `f64`. */
impl const fn ln(value: f64) -> f64 => ln_f64(value)

/** The candidate for an `i64`, taken as an `f64`. */
impl const fn ln(value: i64) -> f64 => ln_f64(convert<f64>(value))

/** The candidate for an `f64`. */
impl const fn log{base: f64}(value: f64) -> f64
    expect base > 0.0 && base != 1.0 raises "std.math.log_base"
    => log_f64(value, base)

/** The candidate for an `i64`, taken as an `f64`. */
impl const fn log{base: f64}(value: i64) -> f64
    expect base > 0.0 && base != 1.0 raises "std.math.log_base"
    => log_f64(convert<f64>(value), base)

/**
The fraction of a normal distribution that is at or below `value`.

For the fraction above a large value, call it with the value on the other side
of the mean, `-value` for a mean of 0: `1.0 - normal_cdf(9.0)` is `0.0`. The
last digits can differ between platforms.

On a connection `normal_cdf` is its lift: it is evaluated at each tick of
`value`, and writes the result, an equal one included. For a mean or a
deviation that is a connection, write `normal_cdf((value - mean) / deviation)`.

Args:
    mean: The mean of the distribution. Fixed where a graph is built.
    standard_deviation: Its standard deviation. Above zero, and not NaN. Fixed
        where a graph is built.
    value: The value up to which the distribution is counted.

Returns:
    The fraction, from 0 to 1. A NaN `value` gives NaN.

Raises:
    std.math.standard_deviation: `standard_deviation` is zero, negative or NaN.

Examples:
    ~~~hgl
    assert normal_cdf(0.0) == 0.5
    assert normal_cdf(1.96) =={rel: 1e-12} 0.9750021048517795
    assert normal_cdf{mean: 100.0, standard_deviation: 15.0}(130.0) =={rel: 1e-12} 0.9772498680518208
    ~~~

Rules:
    STD-37, STDMATH-16, STDMATH-17, STDMATH-18, STDMATH-19, STDMATH-20, STDMATH-21
*/
export const fn normal_cdf{mean: f64 = 0.0, standard_deviation: f64 = 1.0}(value: f64) -> f64
    expect standard_deviation > 0.0 raises "std.math.standard_deviation"
{
    let difference = value - mean
    let infinity: f64 = 1.0 / 0.0
    # Scale separately only if subtracting two finite inputs overflowed.
    if difference == infinity || difference == -infinity {
        if -infinity < value && value < infinity && -infinity < mean && mean < infinity {
            return standard_normal_cdf(value / standard_deviation - mean / standard_deviation)
        }
    }
    return standard_normal_cdf(difference / standard_deviation)
}

=== hgl/std/math/native.hgl
module std.math part native

/** The work of `exp` (STDMATH-8, STDMATH-9). */
native const fn exp_f64(value: f64) -> f64

/** The work of `ln` (STDMATH-8, STDMATH-9). */
native const fn ln_f64(value: f64) -> f64

/** The work of `log`, for a base it has checked (STDMATH-13, STDMATH-14). */
native const fn log_f64(value: f64, base: f64) -> f64

/** The work of `normal_cdf`, for a mean of 0 and a deviation of 1 (STDMATH-18). */
native const fn standard_normal_cdf(value: f64) -> f64

=== hgl/std/math/number.hgl
module std.math part number

/**
Reports whether a value is NaN.

Returns true for a NaN and false for every other `f64`, including both infinities.
On a connection, the function is lifted and evaluated at each tick of `value`.

Args:
    value: The value to check.

Returns:
    Whether `value` is NaN.

Examples:
    ~~~hgl
    assert is_nan(0.0 / 0.0)
    ~~~

Rules:
    STD-17, STD-37, STDMATH-23
*/
export const fn is_nan(value: f64) -> bool => value != value

/**
Reports whether a value is finite.

Returns true when `value` is neither a NaN nor an infinity.
On a connection, the function is lifted and evaluated at each tick of `value`.

Args:
    value: The value to check.

Returns:
    Whether `value` is finite.

Examples:
    ~~~hgl
    assert !is_finite(1.0 / 0.0)
    ~~~

Rules:
    STD-17, STD-37, STDMATH-24
*/
export const fn is_finite(value: f64) -> bool => value - value == 0.0

/**
Gives what rounding took from a product.

The product of two `f64` is rounded to the nearest `f64`. Within the limits below
the difference between the exact product and `left * right` is itself an `f64`,
and this gives it. Add it after large terms have cancelled to keep the digits
that the product lost.
On a connection, the function is lifted and evaluated at each tick of an input.

The result is exact where each factor is below 1e300 in size and either a factor
is zero or the exact product is between 1e-290 and 1e300 in size. For a smaller
product no `f64` may hold the difference, and the result is approximate. A NaN
or an infinite factor gives NaN, and so may a factor or a product too large for
those limits.

Args:
    left: The first factor.
    right: The second factor.

Returns:
    The exact product less `left * right`.

Examples:
    ~~~hgl
    # 0.1 is not exact in binary, and ten times it rounds to one.
    assert 0.1 * 10.0 == 1.0
    assert product_error(0.1, 10.0) == 5.551115123125783e-17
    ~~~

Rules:
    STD-17, STD-37, STDMATH-25
*/
export const fn product_error(left: f64, right: f64) -> f64 {
    # Split each factor at 27 bits into halves whose products are exact (Dekker, 1971).
    let product = left * right
    let a = 134217729.0 * left
    let high_left = a - (a - left)
    let low_left = left - high_left
    let b = 134217729.0 * right
    let high_right = b - (b - right)
    let low_right = right - high_right
    let remainder = ((product - high_left * high_right) - low_left * high_right) - high_left * low_right
    return low_left * low_right - remainder
}

=== hgl/std/socket.hgl
/** TCP connections that a program opens, and those that others open to it. */
module std.socket

errors {
    /**
    No connection was made before the connect timeout, or the connection limit was reached.

    Examples:
        ~~~hgl
        let failed = error(code: "std.socket.connect", message: "connection refused")
        assert failed.code == "std.socket.connect"
        ~~~

    Rules:
        STD-21, STDSOCKET-7, STDSOCKET-28
    */
    "std.socket.connect",
    /**
    The address cannot be listened at.

    Examples:
        ~~~hgl
        let failed = error(code: "std.socket.listen", message: "address already in use")
        assert failed.code == "std.socket.listen"
        ~~~

    Rules:
        STD-21, STDSOCKET-18
    */
    "std.socket.listen",
    /**
    The connection broke or the other host stopped answering before the peer's end.

    Examples:
        ~~~hgl
        let failed = error(code: "std.socket.read", message: "connection reset")
        assert failed.code == "std.socket.read"
        ~~~

    Rules:
        STD-21, STDSOCKET-12, STDSOCKET-16
    */
    "std.socket.read",
    /**
    A write failed, bytes were sent after the local end, or the connection
    broke or stopped answering after the peer's end.

    Examples:
        ~~~hgl
        let failed = error(code: "std.socket.write", message: "send after end")
        assert failed.code == "std.socket.write"
        ~~~

    Rules:
        STD-21, STDSOCKET-10, STDSOCKET-12, STDSOCKET-16
    */
    "std.socket.write",
    /**
    The program continued to send after being told about pressure, with
    at least `max_unsent` bytes already queued at the start of the cycle.

    Examples:
        ~~~hgl
        let failed = error(code: "std.socket.unsent_limit", message: "send queue full")
        assert failed.code == "std.socket.unsent_limit"
        ~~~

    Rules:
        STD-21, STDSOCKET-5
    */
    "std.socket.unsent_limit",
    /**
    The stream was over before anything received it.

    Examples:
        ~~~hgl
        let failed = error(code: "std.socket.closed", message: "stream already closed")
        assert failed.code == "std.socket.closed"
        ~~~

    Rules:
        STD-21, STDSOCKET-20
    */
    "std.socket.closed",
}

/**
A host and port to connect to or listen on.

Examples:
    ~~~hgl
    let local = TcpAddress(host: "127.0.0.1", port: 9000)
    assert local.port == 9000
    ~~~

Rules:
    STDSOCKET-7, STDSOCKET-17, STDSOCKET-18
*/
export struct TcpAddress {
    /** Host name or address. */
    host: str
    /** TCP port. */
    port: i64
}

/**
The incoming connections that are still open at one listening address.

Examples:
    ~~~hgl
    let listener = TcpListener(streams: {:},
        failure: error(code: "std.socket.listen", message: "address in use"))
    assert len(listener.streams) == 0 && listener.failure.code == "std.socket.listen"
    ~~~

Rules:
    STDSOCKET-17, STDSOCKET-18, STDSOCKET-19
*/
export struct TcpListener {
    /** Active streams keyed by opaque numbers. Empty on listen failure. */
    streams: dict<i64, TcpStream>
    /** Why the address cannot be listened at. */
    failure: error
}

/**
One piece of a stream's incoming bytes, possibly carrying its peer's end.

Examples:
    ~~~hgl
    let end = TcpPiece(last: true)
    assert end.last && len(end.data) == 0
    ~~~

Rules:
    STDSOCKET-1, STDSOCKET-9
*/
export struct TcpPiece {
    /** Bytes in arrival order. A piece boundary can fall inside a message or character. */
    data: bytes = convert<bytes>("")
    /** `true` is the other side's end: no bytes follow (STDSOCKET-9). */
    last: bool = false
}

/**
Bytes to send on a stream and an optional end of the local side.

Examples:
    ~~~hgl
    let peer = TcpAddress(host: "127.0.0.1", port: 9000)
    let output = TcpOutput(stream: tcp_stream(1, peer), data: convert<bytes>("bye"), last: true)
    assert len(output.data) == 3 && output.last
    ~~~

Rules:
    STDSOCKET-3, STDSOCKET-4, STDSOCKET-10
*/
export struct TcpOutput {
    /** The connection to write to. */
    stream: TcpStream
    /** Bytes to write, empty by default. Equal data ticks send again. */
    data: bytes = convert<bytes>("")
    /** `true` ends the program's side, after these bytes (STDSOCKET-10). */
    last: bool = false
}

/**
One caller's request to pause or resume receiving on a stream.

Examples:
    ~~~hgl
    let stream = tcp_stream(1, TcpAddress(host: "127.0.0.1", port: 9000))
    let hold = TcpPause(stream: stream, paused: true)
    assert hold.stream == stream && hold.paused
    ~~~

Rules:
    STDSOCKET-22
*/
export struct TcpPause {
    /** The connection whose receive side is affected. */
    stream: TcpStream
    /** True pauses receiving. False withdraws this caller's pause. */
    paused: bool
}

/**
Opens a fresh connection at each tick of `to` and answers with its stream
before the connection is up. The stream never reconnects by itself.

Args:
    to: The whole peer address.

Options:
    - `path`: Selects the binding. Omit it for the default binding.
    - `timeout`: Positive request timeout, fixed at graph construction.
      Defaults to 30s. The native adaptor's `connect_timeout` limits dialing.

Returns:
    A response with the original address in `.request` and a stream in a
    successful `.outcome`. Dialing failures arrive on `tcp_received`.

Ticks:
    Once per reply to a tick of `to`, including repeated addresses, while
    the caller and run remain active.

Validity:
    The request needs a valid `to`. The response is valid on its first reply.

Examples:
    ~~~hgl
    fn open_requested(commands: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
        when modified(commands) && len(commands.connect) > 0 {
            return delta<dict<i64, TcpEvent>>(updated:
                {1: delta<TcpEvent>(opened: commands.connect[0], pressure: false)})
        }
    }
    adaptor scripted_open serves tcp_channel {
        tcp_channel = open_requested(tcp_channel.send)
    }
    fn host_of(stream: TcpStream) -> str {
        when modified(stream) { return stream.peer.host }
    }
    fn peer_host(to: atomic<TcpAddress>) -> str => host_of(ok_value(tcp_connect(to).outcome))
    const fn hosts(seen: list<tuple<datetime, str>>) -> list<str> => [for item in seen: item[1]]

    bind tcp_service
    bind scripted_open
    assert hosts(eval peer_host(to: [0us: TcpAddress(host: "example.test", port: 9000)])) ==
        ["example.test"]
    ~~~

Rules:
    STDSOCKET-7, STDSOCKET-8, STDSOCKET-17, STDSOCKET-28, SVC-6, SVC-7
*/
export request tcp_connect{timeout: duration = 30s}(to: atomic<TcpAddress>) -> response<atomic<TcpAddress>, TcpStream>

/**
Listens at `on` while it has a caller and tracks the connections that arrive.

Args:
    on: The whole local address to listen at.

Returns:
    A `TcpListener` whose `streams` gains incoming connections and loses
    closed ones. A failed listen ticks `failure` with `std.socket.listen`.

Ticks:
    As connections arrive and end, or when the listen fails.

Validity:
    The subscription needs a valid address. Read `streams` and `failure`
    independently as their updates arrive.

Examples:
    ~~~hgl
    fn accept_one(commands: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
        when modified(commands) && len(commands.listen) > 0 {
            let peer = TcpAddress(host: "127.0.0.1", port: 49152)
            return delta<dict<i64, TcpEvent>>(updated:
                {1: delta<TcpEvent>(attempt: commands.attempt, accepted: TcpAccepted(peer: peer, on: commands.listen[0]), pressure: false)})
        }
    }
    adaptor scripted_listen serves tcp_channel {
        tcp_channel = accept_one(tcp_channel.send)
    }
    fn connections(on: atomic<TcpAddress>) -> i64 => len(tcp_listen(on).streams)
    const fn counts(seen: list<tuple<datetime, i64>>) -> list<i64> => [for item in seen: item[1]]

    bind tcp_service
    bind scripted_listen
    assert counts(eval connections(on: [0us: TcpAddress(host: "127.0.0.1", port: 9000)])) == [1]
    ~~~

Rules:
    STDSOCKET-18, STDSOCKET-19, STDSOCKET-25, SVC-5
*/
export subscribe tcp_listen(on: atomic<TcpAddress>) -> TcpListener

/**
Receives a stream's bytes in order. Piece sizes and boundaries can vary.

Args:
    stream: The connection to receive from.

Returns:
    `ok(TcpPiece)` with incoming bytes and the peer's end, or one final
    `err(e)` after earlier bytes. A peer's end still permits local sends.

Ticks:
    For each piece, including both fields, and for a failure. The peer's
    end ticks once, with the final bytes or on an empty piece. Only a
    failure can follow. A second reader first gets the latest piece.

Validity:
    A valid stream starts the subscription. Its result is valid from the
    first piece or error. A stream that ended before any reader gives
    `std.socket.closed`.

Examples:
    ~~~hgl
    fn peer_end(commands: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
        when modified(commands) {
            if len(commands.connect) > 0 {
                return delta<dict<i64, TcpEvent>>(updated:
                    {1: delta<TcpEvent>(opened: commands.connect[0], pressure: false)})
            }
            if has(commands.receive, 1) {
                return delta<dict<i64, TcpEvent>>(updated:
                    {1: delta<TcpEvent>(received: ok(TcpPiece(data: convert<bytes>("bye"), last: true)))})
            }
        }
    }
    adaptor scripted_peer serves tcp_channel {
        tcp_channel = peer_end(tcp_channel.send)
    }
    fn received_last(to: atomic<TcpAddress>) -> bool {
        let stream = ok_value(tcp_connect(to).outcome)
        return ok_value(tcp_received(stream)).last
    }
    const fn ends(seen: list<tuple<datetime, bool>>) -> list<bool> => [for item in seen: item[1]]

    bind tcp_service
    bind scripted_peer
    assert ends(eval received_last(to: [0us: TcpAddress(host: "example.test", port: 9000)])) == [true]
    ~~~

Rules:
    STDSOCKET-1, STDSOCKET-2, STDSOCKET-9, STDSOCKET-12, STDSOCKET-19,
    STDSOCKET-20, SVC-5, SVC-37
*/
export subscribe tcp_received(stream: TcpStream) -> result<TcpPiece, error>

/**
Whether the stream's outgoing queue is under pressure.

Args:
    stream: The connection to watch.

Returns:
    True at the high mark and false at the low mark, initially and when
    the stream ends. Watching alone does not keep the stream open.

Ticks:
    On the initial state and when pressure changes. A pressure rise is
    delivered before any more pieces on any stream.

Validity:
    Needs a valid stream. The result becomes valid when its pressure state
    is delivered.

Examples:
    ~~~hgl
    fn open_with_pressure(commands: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
        when modified(commands) && len(commands.connect) > 0 {
            return delta<dict<i64, TcpEvent>>(updated:
                {1: delta<TcpEvent>(opened: commands.connect[0], pressure: false)})
        }
    }
    adaptor scripted_pressure serves tcp_channel {
        tcp_channel = open_with_pressure(tcp_channel.send)
    }
    fn behind(to: atomic<TcpAddress>) -> bool => tcp_pressure(ok_value(tcp_connect(to).outcome))
    const fn pressures_seen(seen: list<tuple<datetime, bool>>) -> list<bool> => [for item in seen: item[1]]

    bind tcp_service
    bind scripted_pressure
    assert pressures_seen(eval behind(to: [0us: TcpAddress(host: "example.test", port: 9000)])) ==
        [false]
    ~~~

Rules:
    STDSOCKET-21, STDSOCKET-25, SVC-5
*/
export subscribe tcp_pressure(stream: TcpStream) -> bool

/**
Queues bytes to send and optionally ends the local side after queued writes.

Args:
    output: The stream, bytes and end flag to publish.

Ticks:
    Each tick of `data` sends once, including equal bytes. A tick of
    `last` to true can send the end by itself. A new stream alone sends
    nothing. Sending has no reply.

Validity:
    `stream`, `data` and `last` must all be valid before the first send.
    Only the most recent data is used if it ticks before the other fields
    arrive. Later bytes sent after the end fail the stream.

Examples:
    The scripted channel echoes a send so it can be checked without TCP.

    ~~~hgl
    fn echo_send(commands: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
        when modified(commands) {
            if len(commands.connect) > 0 {
                return delta<dict<i64, TcpEvent>>(updated:
                    {1: delta<TcpEvent>(opened: commands.connect[0], pressure: false)})
            }
            if len(commands.send) > 0 {
                let sent = commands.send[0]
                if len(sent.data) > 0 || sent.last {
                    return delta<dict<i64, TcpEvent>>(updated:
                        {sent.stream: delta<TcpEvent>(received: ok(TcpPiece(data: sent.data, last: sent.last)))})
                }
            }
        }
    }
    adaptor scripted_echo serves tcp_channel {
        tcp_channel = echo_send(tcp_channel.send)
    }
    fn send_bye(to: atomic<TcpAddress>) -> str {
        let stream = ok_value(tcp_connect(to).outcome)
        tcp_send(TcpOutput(stream: stream, data: convert<bytes>("bye"), last: true))
        return convert<str>(ok_value(tcp_received(stream)).data, invalid: .fail)
    }
    const fn replies(seen: list<tuple<datetime, str>>) -> list<str> => [for item in seen: item[1]]

    bind tcp_service
    bind scripted_echo
    assert replies(eval send_bye(to: [0us: TcpAddress(host: "peer", port: 9000)])) == ["bye"]
    ~~~

Rules:
    STDSOCKET-3, STDSOCKET-4, STDSOCKET-5, STDSOCKET-6, STDSOCKET-10, SVC-50, SVC-51
*/
export publish tcp_send(output: TcpOutput)

/**
Holds back received bytes while any caller keeps the stream paused.

Args:
    pause: The stream and this caller's pause flag.

Ticks:
    A valid true takes effect in the publishing cycle. A false or a caller
    leaving withdraws that caller's pause. An end or error with no preceding
    bytes still arrives while paused.

Validity:
    Both `stream` and `paused` must be valid to hold back the stream.

Examples:
    The scripted channel publishes a piece only once it sees a resume.

    ~~~hgl
    fn after_resume(commands: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
        when modified(commands) {
            if len(commands.connect) > 0 {
                return delta<dict<i64, TcpEvent>>(updated:
                    {1: delta<TcpEvent>(opened: commands.connect[0], pressure: false)})
            }
            if has(commands.resume, 1) {
                return delta<dict<i64, TcpEvent>>(updated:
                    {1: delta<TcpEvent>(received: ok(TcpPiece(data: convert<bytes>("ready"))))})
            }
        }
    }
    adaptor scripted_resume serves tcp_channel {
        tcp_channel = after_resume(tcp_channel.send)
    }
    fn read_when_ready(to: atomic<TcpAddress>, hold: bool) -> str {
        let stream = ok_value(tcp_connect(to).outcome)
        tcp_pause(TcpPause(stream: stream, paused: hold))
        return convert<str>(ok_value(tcp_received(stream)).data, invalid: .fail)
    }
    const fn messages(seen: list<tuple<datetime, str>>) -> list<str> => [for item in seen: item[1]]

    bind tcp_service
    bind scripted_resume
    assert messages(eval read_when_ready(to: [0us: TcpAddress(host: "peer", port: 9000)],
        hold: [0us: true, 10us: false])) == ["ready"]
    ~~~

Rules:
    STDSOCKET-22, STDSOCKET-25, SVC-50, SVC-51
*/
export publish tcp_pause(pause: TcpPause)

/**
Closes both directions immediately and discards queued writes.

Args:
    stream: The connection to close.

Ticks:
    Each valid tick asks to close the named stream. There is no reply.

Validity:
    Needs a valid stream. Closing a stream that is already over has no effect.

Examples:
    The scripted listener removes the accepted connection when it receives
    the close command.

    ~~~hgl
    fn accept_and_close(commands: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
        when modified(commands) {
            if len(commands.listen) > 0 {
                let peer = TcpAddress(host: "peer", port: 49152)
                return delta<dict<i64, TcpEvent>>(updated:
                    {1: delta<TcpEvent>(attempt: commands.attempt, accepted: TcpAccepted(peer: peer, on: commands.listen[0]), pressure: false)})
            }
            if has(commands.close, 1) {
                return delta<dict<i64, TcpEvent>>(removed: {1,})
            }
        }
    }
    adaptor scripted_close serves tcp_channel {
        tcp_channel = accept_and_close(tcp_channel.send)
    }
    fn refuse(stream: TcpStream) { tcp_close(stream) }
    fn listen_and_refuse(on: atomic<TcpAddress>) -> i64 {
        let streams = tcp_listen(on).streams
        map(refuse, streams)
        return len(streams)
    }
    const fn counts(seen: list<tuple<datetime, i64>>) -> list<i64> => [for item in seen: item[1]]

    bind tcp_service
    bind scripted_close
    assert counts(eval listen_and_refuse(on: [0us: TcpAddress(host: "127.0.0.1", port: 9000)])) == [1, 0]
    ~~~

Rules:
    STDSOCKET-19, STDSOCKET-26, STDSOCKET-29, SVC-50, SVC-51
*/
export publish tcp_close(stream: TcpStream)

/**
A request to open a connection. Return it in `TcpEvent.opened` to
correlate the stream with the caller's request.

Examples:
    ~~~hgl
    fn opened_command(commands: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
        when modified(commands) && len(commands.connect) > 0 {
            let request = commands.connect[0]
            return delta<dict<i64, TcpEvent>>(updated:
                {1: delta<TcpEvent>(opened: TcpConnect(key: request.key, to: request.to), pressure: false)})
        }
    }
    adaptor scripted_connection serves tcp_channel {
        tcp_channel = opened_command(tcp_channel.send)
    }
    fn port_of(stream: TcpStream) -> i64 {
        when modified(stream) { return stream.peer.port }
    }
    fn opened_port(to: atomic<TcpAddress>) -> i64 => port_of(ok_value(tcp_connect(to).outcome))
    const fn ports(seen: list<tuple<datetime, i64>>) -> list<i64> => [for item in seen: item[1]]

    bind tcp_service
    bind scripted_connection
    assert ports(eval opened_port(to: [0us: TcpAddress(host: "peer", port: 9000)])) == [9000]
    ~~~

Rules:
    STDSOCKET-7, STDSOCKET-29, CSVC-6
*/
export struct TcpConnect {
    /** The requestor ID and request ID assigned to this request. */
    key: tuple<requestor_id, request_id>
    /** The peer address to connect to. */
    to: TcpAddress
}

/**
An accepted connection's peer and the address it came in on.

Examples:
    ~~~hgl
    let accepted = TcpAccepted(peer: TcpAddress(host: "127.0.0.1", port: 49152),
        on: TcpAddress(host: "127.0.0.1", port: 9000))
    assert accepted.peer.port == 49152 && accepted.on.port == 9000
    ~~~

Rules:
    STDSOCKET-17, STDSOCKET-18, STDSOCKET-29
*/
export struct TcpAccepted {
    /** Address of the remote endpoint. */
    peer: TcpAddress
    /** Local listening address that accepted it. */
    on: TcpAddress
}

/**
One send command, addressed by the channel's stream number.

Examples:
    ~~~hgl
    let end = TcpSend(stream: 1, data: convert<bytes>(""), last: true)
    assert end.stream == 1 && len(end.data) == 0 && end.last
    ~~~

Rules:
    STDSOCKET-3, STDSOCKET-4, STDSOCKET-10, STDSOCKET-29
*/
export struct TcpSend {
    /** The channel's number for the stream. */
    stream: i64
    /** Bytes to write. Empty bytes with `last: false` register a sender. */
    data: bytes
    /** True ends the local side once its queued bytes are written. */
    last: bool
}

/**
What the program sends in one cycle. The socket does it in the order of the
fields. An `i64` is a stream's number. The socket ignores the number of a stream
that is over.

Examples:
    ~~~hgl
    let batch = TcpCommands(attempt: 1, listen: [TcpAddress(host: "127.0.0.1", port: 9000)],
        unlisten: [], connect: [], receive: {,}, leave: {,}, pause: {,}, resume: {,},
        send: [], finish: {,}, close: {,})
    assert batch.listen[0].port == 9000 && len(batch.connect) == 0
    ~~~

Rules:
    STDSOCKET-3, STDSOCKET-7, STDSOCKET-18, STDSOCKET-19, STDSOCKET-22,
    STDSOCKET-25, STDSOCKET-26, STDSOCKET-29
*/
export struct TcpCommands {
    /** Identifies this batch of new listens. Echo with accepts and listen failures. */
    attempt: i64
    /** Addresses to start listening on. */
    listen: list<TcpAddress>
    /** Addresses to stop listening on. */
    unlisten: list<TcpAddress>
    /** Requests to open outgoing connections. */
    connect: list<TcpConnect>
    /** Something receives them from now on. */
    receive: set<i64>
    /** Nothing does any longer. */
    leave: set<i64>
    /** Not read, until `resume` names them. */
    pause: set<i64>
    /** Streams that can be read again. */
    resume: set<i64>
    /** One with no bytes and no end says that something sends on its stream from now on. */
    send: list<TcpSend>
    /** Closes, once what was sent is written. */
    finish: set<i64>
    /** Closes at once. */
    close: set<i64>
}

/**
The fields published for one stream in a channel update.

Ticks:
    Opening or accepting a stream ticks the corresponding field and
    `pressure: false`. Later updates carry incoming pieces, failure or
    pressure changes. The channel removes the key after the final event.

Validity:
    Each field becomes valid when supplied. A listen failure has its own
    channel key with `not_listening` and an error in `received`.

Examples:
    ~~~hgl
    fn failed_listen(send: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
        when modified(send) && len(send.listen) > 0 {
            let failed = error(code: "std.socket.listen", message: "address in use")
            return delta<dict<i64, TcpEvent>>(updated:
                {1: delta<TcpEvent>(attempt: send.attempt, not_listening: send.listen[0], received: err(failed))})
        }
    }
    adaptor scripted_failure serves tcp_channel {
        tcp_channel = failed_listen(tcp_channel.send)
    }
    fn code_of(failure: error) -> str {
        when modified(failure) {
            let code = failure.code
            return if code == null { "" } else { code }
        }
    }
    fn listen_failure(on: atomic<TcpAddress>) -> str => code_of(tcp_listen(on).failure)
    const fn codes(seen: list<tuple<datetime, str>>) -> list<str> => [for item in seen: item[1]]

    bind tcp_service
    bind scripted_failure
    assert codes(eval listen_failure(on: [0us: TcpAddress(host: "127.0.0.1", port: 9000)])) ==
        ["std.socket.listen"]
    ~~~

Rules:
    STDSOCKET-1, STDSOCKET-12, STDSOCKET-18, STDSOCKET-21, STDSOCKET-29
*/
export struct TcpEvent {
    /** Original listen batch for an accept or listen failure. */
    attempt: i64
    /** Answers a `connect`, with its address and key. */
    opened: atomic<TcpConnect>
    /** A stream accepted at a listening address. */
    accepted: atomic<TcpAccepted>
    /** No stream: this address failed, and the error is in `received`. */
    not_listening: atomic<TcpAddress>
    /** An incoming piece or a terminal error. */
    received: result<TcpPiece, error>
    /** `true` at the high mark, `false` at the low one. */
    pressure: bool
}

/**
Carries commands and events for every connection at a binding.
`tcp_service` calls it. A simulation binds an HGL adaptor in place of `tcp_sockets`.

Args:
    send: One atomic batch of commands, applied in field order.

Returns:
    The event dictionary, keyed by numbers used once per run. Removal
    of a key follows the stream's final event.

Ticks:
    When an arrival updates the dictionary or removes a key. Updates for
    distinct streams can arrive in the same cycle.

Validity:
    Sends need a valid command batch. A stream's fields become valid as its
    events arrive. Channel status describes the whole binding.

Examples:
    The scripted channel supplies an incoming connection. `tcp_service`
    delivers it to the listener.

    ~~~hgl
    const LISTEN_AT: TcpAddress = TcpAddress(host: "127.0.0.1", port: 9000)

    fn accepted_once(send: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
        when modified(send) && len(send.listen) > 0 {
            let peer = TcpAddress(host: "peer", port: 49152)
            return delta<dict<i64, TcpEvent>>(updated: {1: delta<TcpEvent>(
                attempt: send.attempt, accepted: TcpAccepted(peer: peer, on: send.listen[0]), pressure: false)})
        }
    }
    adaptor scripted_channel serves tcp_channel {
        tcp_channel = accepted_once(tcp_channel.send)
    }
    fn incoming_count() -> i64 => len(tcp_listen(LISTEN_AT).streams)
    const fn counts(seen: list<tuple<datetime, i64>>) -> list<i64> => [for item in seen: item[1]]

    bind scripted_channel
    bind tcp_service
    assert counts(eval incoming_count()) == [1]
    ~~~

Rules:
    STDSOCKET-1, STDSOCKET-13, STDSOCKET-15, STDSOCKET-29, SVC-16, CSVC-12
*/
export channel tcp_channel(send: atomic<TcpCommands>) -> dict<i64, TcpEvent>

=== hgl/std/socket/native.hgl
module std.socket part native

/**
One TCP connection, identified by its stream number for the life of the run.
Connections to the same peer can have distinct identities.

Examples:
    ~~~hgl
    let peer = TcpAddress(host: "peer", port: 9000)
    assert tcp_stream(1, peer) != tcp_stream(2, peer)
    ~~~

Rules:
    STDSOCKET-17, STDSOCKET-29, NATIVE-6
*/
export native type TcpStream {
    /** The remote address given to `tcp_connect` or accepted by `tcp_listen`. */
    peer: TcpAddress
}

/**
Makes a stream handle for `tcp_service` or a test. It identifies a connection
without opening one.

Args:
    number: The connection's number in the channel.
    peer: The remote address to expose on the handle.

Returns:
    A stream considered equal to every handle with the same number.

Ticks:
    When lifted to connections, at each input tick once both inputs are
    valid. An equal result ticks again.

Validity:
    Both `number` and `peer` must be valid when the function is lifted.

Examples:
    ~~~hgl
    let peer = TcpAddress(host: "peer", port: 9000)
    let other = TcpAddress(host: "other", port: 9001)
    let stream = tcp_stream(1, peer)
    assert stream.peer == peer && stream == tcp_stream(1, other)
    ~~~

Rules:
    STDSOCKET-17, STDSOCKET-29, NATIVE-6, FN-6
*/
export native const fn tcp_stream(number: i64, peer: TcpAddress) -> TcpStream

native const fn number_of(stream: TcpStream) -> i64

/**
Serves `tcp_channel` with real TCP connections.

Options:
    - `connect_timeout`: Time from the request tick to establish a connection,
      including address lookup. Defaults to 30s. Zero or less fails each dial.
    - `keep_alive`: Interval between probes of an idle peer, default 15s.
      Null disables probing. Zero or less fails each connection.
    - `max_connections`: Maximum open streams, default 1,000 and at least 1.
    - `max_queued_bytes`: Bytes read per stream before reading pauses,
      default 4,194,304 and at least 1.
    - `pressure_high_mark`: Queued outgoing bytes per stream that turn
      pressure on, default 4,194,304.
    - `pressure_low_mark`: Queued outgoing bytes per stream that turn
      pressure off, default 2,097,152.
    - `max_unsent`: Queued outgoing byte limit checked at cycle start
      when the program has already been told about pressure. Defaults to 8,388,608.
    - `pool`: Buffer pool for received bytes. Null uses the run's pool.

Returns:
    Channel events for new connections, received bytes, ends, failures and
    pressure. Closed connections are removed from the dictionary.

Ticks:
    Commands arrive in atomic batches. Channel events tick as they are
    delivered, and a key removal follows its last event.

Validity:
    Admitted in real time. Invalid queue settings fail at run start with
    `numeric.out_of_range`. The marks must satisfy
    `0 <= pressure_low_mark < pressure_high_mark <= max_unsent`.

Examples:
    This application requires a real-time run and uses a local TCP port.
    A simulation can bind a stand-in for `tcp_channel`.

    ~~~hgl no-run
    application examples.socket_listener

    use std.socket::{TcpAddress, TcpListener, tcp_listen, tcp_service, tcp_sockets}

    fn listen_local() -> TcpListener => tcp_listen(TcpAddress(host: "127.0.0.1", port: 9000))

    inject run_config{length: 5s}
    bind tcp_service
    bind tcp_sockets
    run listen_local()
    ~~~

Rules:
    STDSOCKET-2, STDSOCKET-5, STDSOCKET-7, STDSOCKET-13, STDSOCKET-14,
    STDSOCKET-15, STDSOCKET-16, STDSOCKET-21, STDSOCKET-24, STDSOCKET-28,
    STDSOCKET-29, CAP-9
*/
export native adaptor tcp_sockets{
    connect_timeout: duration = 30s,
    keep_alive: duration? = 15s,
    max_connections: i64 = 1_000,
    max_queued_bytes: i64 = 4_194_304,
    pressure_high_mark: i64 = 4_194_304,
    pressure_low_mark: i64 = 2_097_152,
    max_unsent: i64 = 8_388_608,
    pool: BufferPool? = null,
} serves tcp_channel

=== hgl/std/socket/service.hgl
module std.socket part service

# No output of `tcp_service` may depend on what a program asks, sends, pauses or
# closes, except through the channel: each would then take a cycle more (SVC-24,
# SVC-53), so that a relay loses the first bytes and a pause comes too late. So what is
# learnt from the channel and the program together, in `let_go`, comes back through a
# request that the adaptor serves itself (SVC-39, item 5), one cycle later.

/**
Serves the TCP requests, subscriptions and publications over `tcp_channel`.
Bind it with the channel adaptor at the default path.

Returns:
    Streams for connection requests, active connection dictionaries for
    listeners, and pieces, failures and pressure for stream subscribers.

Ticks:
    Sends a batch when there are commands and delivers replies and stream
    updates as channel events arrive.

Validity:
    Needs a channel adaptor at the default path. A simulation can bind an
    HGL adaptor in place of the native socket adaptor.

Examples:
    ~~~hgl
    fn ready_channel(commands: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
        when modified(commands) && len(commands.connect) > 0 {
            return delta<dict<i64, TcpEvent>>(updated:
                {1: delta<TcpEvent>(opened: commands.connect[0], pressure: false)})
        }
    }
    adaptor scripted_socket serves tcp_channel {
        tcp_channel = ready_channel(tcp_channel.send)
    }
    fn dial(to: atomic<TcpAddress>) -> bool => is_ok(tcp_connect(to).outcome)
    const fn outcomes(seen: list<tuple<datetime, bool>>) -> list<bool> => [for item in seen: item[1]]

    bind scripted_socket
    bind tcp_service
    assert outcomes(eval dial(to: [0us: TcpAddress(host: "peer", port: 9000)])) == [true]
    ~~~

Rules:
    STDSOCKET-7, STDSOCKET-15, STDSOCKET-18, STDSOCKET-21, STDSOCKET-22,
    STDSOCKET-25, STDSOCKET-26, STDSOCKET-29, SVC-11, SVC-24
*/
export adaptor tcp_service serves tcp_connect, tcp_listen, tcp_received, tcp_pressure, tcp_send, tcp_pause, tcp_close, tcp_learnt {
    let attempt = listen_attempt(tcp_listen.keys)
    let events = tcp_channel(commands(
        tcp_connect.requests, tcp_listen.keys, attempt, tcp_received.keys,
        tcp_send.output, tcp_pause.pause, tcp_close.stream, tcp_learnt.requests,
    ))
    tcp_connect = connected(events)
    tcp_listen = listening(events, tcp_learnt.requests)
    tcp_received = received(events, tcp_learnt.requests)
    tcp_pressure = pressures(events, tcp_learnt.requests)
    tcp_learnt(let_go(
        events, tcp_connect.requests, tcp_listen.keys, attempt, tcp_received.keys, tcp_pressure.keys, tcp_send.output,
    ))
    tcp_learnt = noted(tcp_learnt.requests)
}

/** What `let_go` learns in one cycle. An `i64` is a stream's number. */
struct TcpLearnt {
    /** Streams that no program can use: to finish. */
    finish: set<i64>
    /** New subscriptions and their channel batch, visible with the earliest replies. */
    started: list<TcpAddress>
    attempt: i64
    /** Addresses that nothing listens at any longer: a later caller starts afresh. */
    silent: list<TcpAddress>
    /** Over before something received them (STDSOCKET-20). */
    late: set<i64>
    /** Over before something asked for their pressure (STDSOCKET-21). */
    calm: set<i64>
    /** Over, and nothing receives them any longer. */
    forget_received: set<i64>
    /** Over, and nothing asks for their pressure any longer. */
    forget_pressure: set<i64>
}

request tcp_learnt{timeout: duration = 30s}(news: atomic<TcpLearnt>) -> response<atomic<TcpLearnt>, bool>

/** Stands for the other side where a stream is only a key: its number alone counts. */
const NOBODY: TcpAddress = TcpAddress(host: "", port: 0)

# Building a set from runtime items uses dict insertion followed by keys.
# Replacing the membership dictionaries also needs a set program that
# can insert and remove a runtime stream number and test whether it is present.
const fn numbers(given: list<i64>) -> set<i64> {
    var seen: dict<i64, bool> = {:}
    for number in given { seen[number] = true }
    return keys(seen)
}

# One token per batch of new subscriptions, shared by commands and let_go.
fn listen_attempt(listens: set<TcpAddress>) -> i64 {
    state latest: i64 = 0
    when modified(listens) {
        if len(delta_value(listens).added) > 0 { latest += 1 }
        return latest
    }
}

fn commands(
    requests: dict<tuple<requestor_id, request_id>, atomic<TcpAddress>>,
    listens: set<TcpAddress>,
    attempt: i64,
    receives: set<TcpStream>,
    outputs: dict<requestor_id, TcpOutput>,
    pauses: dict<requestor_id, TcpPause>,
    closes: dict<requestor_id, TcpStream>,
    learnt: dict<tuple<requestor_id, request_id>, atomic<TcpLearnt>>,
) -> atomic<TcpCommands> {
    state unsent: dict<requestor_id, bool> = {:}    # `data` ticked, and is not sent yet
    state ending: dict<requestor_id, bool> = {:}    # `last` ticked to `true`, and is not sent yet
    state sends_on: dict<requestor_id, i64> = {:}   # the stream of each caller of `tcp_send`
    state senders: dict<i64, i64> = {:}             # callers per stream
    state holds: dict<requestor_id, i64> = {:}      # the stream that each caller of `tcp_pause` pauses
    state held: dict<i64, bool> = {:}               # the paused streams
    state receiving: dict<i64, bool> = {:}
    state ended: dict<i64, bool> = {:}              # whether `finish` was said, of each stream whose end was sent
    when modified(requests, listens, receives, outputs, pauses, closes, learnt) && valid([]) {
        var listen: list<TcpAddress> = []
        var unlisten: list<TcpAddress> = []
        var connect: list<TcpConnect> = []
        var receive: list<i64> = []
        var leave: list<i64> = []
        var pause: list<i64> = []
        var resume: list<i64> = []
        var send: list<TcpSend> = []
        var finish: list<i64> = []
        var close: list<i64> = []
        var touched: list<i64> = []                 # whose users or end changed (STDSOCKET-25)
        var reported: dict<i64, bool> = {:}
        var begun: list<i64> = []                   # a caller begins to send on these

        if modified(listens) {
            for on in delta_value(listens).added { append(listen, on) }
            for on in delta_value(listens).removed { append(unlisten, on) }
        }
        if modified(requests) {
            for key, to in delta_value(requests).updated { append(connect, TcpConnect(key: key, to: to)) }
        }
        if modified(receives) {
            for stream in delta_value(receives).added {
                let number = number_of(stream)
                append(receive, number)
                receiving[number] = true
            }
            for stream in delta_value(receives).removed {
                let number = number_of(stream)
                append(leave, number)
                append(touched, number)
                remove(receiving, number)
            }
        }
        if modified(outputs) {
            for id in delta_value(outputs).removed {
                if has(sends_on, id) {
                    let old = sends_on[id]
                    append(touched, old)
                    senders[old] = senders[old] - 1
                }
                remove(unsent, id)
                remove(ending, id)
                remove(sends_on, id)
            }
            for id, given in delta_value(outputs).updated {
                # A stream that is no longer valid is no tick of its field (TIME-3).
                if modified(outputs[id].stream) || !valid(outputs[id].stream) {
                    if has(sends_on, id) {
                        let old = sends_on[id]
                        append(touched, old)
                        senders[old] = senders[old] - 1
                    }
                    remove(sends_on, id)
                    if valid(outputs[id].stream) {
                        sends_on[id] = number_of(outputs[id].stream)
                        let number = sends_on[id]
                        senders[number] = get(senders, number, 0) + 1
                        append(begun, number)
                    }
                }
                if modified(outputs[id].data) { unsent[id] = true }
                if modified(outputs[id].last) && valid(outputs[id].last) { ending[id] = outputs[id].last }
                if valid(outputs[id].stream) && valid(outputs[id].data) && valid(outputs[id].last) {
                    # A tick of `last` alone sends no bytes a second time (STDSOCKET-10).
                    let data = if get(unsent, id, false) { outputs[id].data } else { convert<bytes>("") }
                    let last = outputs[id].last && (get(unsent, id, false) || get(ending, id, false))
                    let number = number_of(outputs[id].stream)
                    # A second end does nothing, but bytes behind the end are the socket's to refuse.
                    if len(data) > 0 || (last && !has(ended, number)) {
                        reported[number] = true
                        append(send, TcpSend(stream: number, data: data, last: last))
                        if last {
                            if !has(ended, number) { ended[number] = false }
                            append(touched, number)
                        }
                    }
                    unsent[id] = false
                    ending[id] = false
                }
            }
        }
        if modified(pauses) {
            for id in delta_value(pauses).removed { remove(holds, id) }
            for id, given in delta_value(pauses).updated {
                remove(holds, id)
                if valid(pauses[id].stream) && valid(pauses[id].paused) {
                    if pauses[id].paused { holds[id] = number_of(pauses[id].stream) }
                }
            }
            var now: dict<i64, bool> = {:}
            for id, number in holds { now[number] = true }
            for number, one in now { if !has(held, number) { append(pause, number) } }
            for number, one in held { if !has(now, number) { append(resume, number) } }
            held = now
        }
        if modified(closes) {
            for id, stream in delta_value(closes).updated { append(close, number_of(stream)) }
        }
        if modified(learnt) {
            for key, news in delta_value(learnt).updated {
                for number in news.finish { append(finish, number) }
            }
        }
        # A caller that has no bytes yet uses its stream all the same. Where nothing receives
        # it, the socket is told so, or a failure would wait for a reader behind the bytes
        # that came before it (STDSOCKET-11).
        for number in numbers(begun) {
            if !has(receiving, number) && !has(reported, number) {
                append(send, TcpSend(stream: number, data: convert<bytes>(""), last: false))
            }
        }
        # A stream closes by itself when nothing uses it any longer, or when its end was sent
        # and nothing receives it.
        for number in numbers(touched) {
            if get(senders, number, 0) == 0 { remove(senders, number) }
            if !has(receiving, number) {
                if !has(senders, number) {
                    if !get(ended, number, false) { append(finish, number) }
                    remove(ended, number)
                } else {
                    if has(ended, number) && !ended[number] {
                        append(finish, number)
                        ended[number] = true
                    }
                }
            }
        }
        let nothing = len(listen) + len(unlisten) + len(connect) + len(receive) + len(leave) +
            len(pause) + len(resume) + len(send) + len(finish) + len(close) == 0
        if !nothing {
            return TcpCommands(
                attempt: if valid(attempt) { attempt } else { 0 },
                listen: listen, unlisten: unlisten, connect: connect, receive: numbers(receive), leave: numbers(leave),
                pause: numbers(pause), resume: numbers(resume), send: send, finish: numbers(finish),
                close: numbers(close),
            )
        }
    }
}

/** The answers of `tcp_connect`, each kept until its stream is over. */
fn connected(events: dict<i64, TcpEvent>) -> dict<tuple<requestor_id, request_id>, result<TcpStream, error>> {
    state asked: dict<i64, tuple<requestor_id, request_id>> = {:}
    inject out
    when modified(events) {
        for number, event in delta_value(events).updated {
            let opened = event.opened
            if opened != null {
                asked[number] = opened.key
                out = delta<dict<tuple<requestor_id, request_id>, result<TcpStream, error>>>(
                    updated: {opened.key: ok(tcp_stream(number, opened.to))})
            }
        }
        for number in delta_value(events).removed {
            if has(asked, number) {
                out = delta<dict<tuple<requestor_id, request_id>, result<TcpStream, error>>>(removed: {asked[number],})
                remove(asked, number)
            }
        }
    }
}

fn listening(
    events: dict<i64, TcpEvent>, learnt: dict<tuple<requestor_id, request_id>, atomic<TcpLearnt>>,
) -> dict<TcpAddress, TcpListener> {
    state active: dict<TcpAddress, i64> = {:}
    state came_in: dict<i64, TcpAddress> = {:}
    inject out
    when modified(events, learnt) && valid([]) {
        if modified(learnt) {
            for key, news in delta_value(learnt).updated {
                if len(news.silent) > 0 {
                    var gone: list<i64> = []
                    for on in news.silent {
                        remove(active, on)
                        out = delta<dict<TcpAddress, TcpListener>>(removed: {on,})
                    }
                    for number, at in came_in { if !has(active, at) { append(gone, number) } }
                    for number in gone { remove(came_in, number) }
                }
                for on in news.started { active[on] = news.attempt }
            }
        }
        if modified(events) {
            for number, event in delta_value(events).updated {
                let accepted = event.accepted
                let batch = event.attempt
                if accepted != null && batch != null {
                    if get(active, accepted.on, -1) == batch {
                        came_in[number] = accepted.on
                        out = delta<dict<TcpAddress, TcpListener>>(updated: {accepted.on: delta<TcpListener>(
                            streams: delta<dict<i64, TcpStream>>(updated: {number: tcp_stream(number, accepted.peer)}))})
                    }
                }
                let on = event.not_listening
                let failed = event.received
                if on != null && failed != null && batch != null {
                    if is_err(failed) && get(active, on, -1) == batch {
                        out = delta<dict<TcpAddress, TcpListener>>(updated: {on: delta<TcpListener>(
                            streams: delta<dict<i64, TcpStream>>(updated: {:}), failure: failed.error)})
                    }
                }
            }
            for number in delta_value(events).removed {
                if has(came_in, number) {
                    out = delta<dict<TcpAddress, TcpListener>>(updated: {came_in[number]: delta<TcpListener>(
                        streams: delta<dict<i64, TcpStream>>(removed: {number,}))})
                    remove(came_in, number)
                }
            }
        }
    }
}

/** What each stream gives, kept until it is over and nothing receives it. */
fn received(
    events: dict<i64, TcpEvent>, learnt: dict<tuple<requestor_id, request_id>, atomic<TcpLearnt>>,
) -> dict<TcpStream, result<TcpPiece, error>> {
    state given: dict<i64, bool> = {:}
    inject out
    when modified(events, learnt) && valid([]) {
        if modified(learnt) {
            for key, news in delta_value(learnt).updated {
                for number in news.forget_received {
                    if has(given, number) {
                        remove(given, number)
                        out = delta<dict<TcpStream, result<TcpPiece, error>>>(removed: {tcp_stream(number, NOBODY),})
                    }
                }
                for number in news.late {
                    # One that came in the very cycle of the end has the last piece already.
                    if !has(given, number) {
                        given[number] = true
                        out = delta<dict<TcpStream, result<TcpPiece, error>>>(updated: {tcp_stream(number, NOBODY):
                            err(error(message: "the stream was over before anything received it", code: "std.socket.closed"))})
                    }
                }
            }
        }
        if modified(events) {
            for number, event in delta_value(events).updated {
                let piece = event.received
                if piece != null && event.not_listening == null {
                    given[number] = true
                    out = delta<dict<TcpStream, result<TcpPiece, error>>>(updated: {tcp_stream(number, NOBODY): piece})
                }
            }
        }
    }
}

/** Whether each stream is behind, kept until it is over and nothing asks for it. */
fn pressures(
    events: dict<i64, TcpEvent>, learnt: dict<tuple<requestor_id, request_id>, atomic<TcpLearnt>>,
) -> dict<TcpStream, bool> {
    state given: dict<i64, bool> = {:}
    inject out
    when modified(events, learnt) && valid([]) {
        if modified(learnt) {
            for key, news in delta_value(learnt).updated {
                for number in news.forget_pressure {
                    if has(given, number) {
                        remove(given, number)
                        out = delta<dict<TcpStream, bool>>(removed: {tcp_stream(number, NOBODY),})
                    }
                }
                for number in news.calm {
                    if !has(given, number) {
                        given[number] = true
                        out = delta<dict<TcpStream, bool>>(updated: {tcp_stream(number, NOBODY): false})
                    }
                }
            }
        }
        if modified(events) {
            for number, event in delta_value(events).updated {
                let behind = event.pressure
                if behind != null {
                    given[number] = true
                    out = delta<dict<TcpStream, bool>>(updated: {tcp_stream(number, NOBODY): behind})
                }
            }
        }
    }
}

/** What only the channel and the program together tell. */
fn let_go(
    events: dict<i64, TcpEvent>,
    requests: dict<tuple<requestor_id, request_id>, atomic<TcpAddress>>,
    listens: set<TcpAddress>,
    attempt: i64,
    receives: set<TcpStream>,
    presses: set<TcpStream>,
    outputs: dict<requestor_id, TcpOutput>,
) -> atomic<TcpLearnt> {
    state open: dict<i64, bool> = {:}
    state active: dict<TcpAddress, i64> = {:}
    state unused: dict<i64, TcpAddress> = {:}       # came in, and nothing has used it
    when modified(events, listens, receives, presses, outputs) && valid(requests, listens, receives, presses) {
        var finish: list<i64> = []
        var silent: list<TcpAddress> = []
        var started: list<TcpAddress> = []
        let current_attempt = if valid(attempt) { attempt } else { 0 }
        if modified(listens) {
            for on in delta_value(listens).removed {
                remove(active, on)
                append(silent, on)
            }
            for on in delta_value(listens).added {
                active[on] = current_attempt
                append(started, on)
            }
        }
        var late: list<i64> = []
        var calm: list<i64> = []
        var forget_received: list<i64> = []
        var forget_pressure: list<i64> = []
        if modified(events) {
            for number, event in delta_value(events).updated {
                let opened = event.opened
                if opened != null {
                    open[number] = true
                    if !has(requests, opened.key) { append(finish, number) }
                }
                let accepted = event.accepted
                if accepted != null {
                    open[number] = true
                    let batch = event.attempt
                    if batch != null && get(active, accepted.on, -1) == batch {
                        unused[number] = accepted.on
                    } else {
                        append(finish, number)
                    }
                }
            }
            for number in delta_value(events).removed {
                if has(open, number) {
                    remove(open, number)
                    let stream = tcp_stream(number, NOBODY)
                    if !has(receives, stream) { append(forget_received, number) }
                    if !has(presses, stream) { append(forget_pressure, number) }
                }
                remove(unused, number)
            }
        }
        if modified(receives) {
            for stream in delta_value(receives).added {
                remove(unused, number_of(stream))
                if !has(open, number_of(stream)) { append(late, number_of(stream)) }
            }
            for stream in delta_value(receives).removed {
                if !has(open, number_of(stream)) { append(forget_received, number_of(stream)) }
            }
        }
        if modified(presses) {
            for stream in delta_value(presses).added {
                if !has(open, number_of(stream)) { append(calm, number_of(stream)) }
            }
            for stream in delta_value(presses).removed {
                if !has(open, number_of(stream)) { append(forget_pressure, number_of(stream)) }
            }
        }
        if modified(outputs) {
            for id, given in delta_value(outputs).updated {
                if valid(outputs[id].stream) { remove(unused, number_of(outputs[id].stream)) }
            }
        }
        if len(silent) > 0 {
            var refused: list<i64> = []
            for number, at in unused { if !has(active, at) { append(refused, number) } }
            for number in refused {
                remove(unused, number)
                append(finish, number)
            }
        }
        if len(started) + len(finish) + len(silent) + len(late) + len(calm) + len(forget_received) + len(forget_pressure) > 0 {
            return TcpLearnt(
                started: started, attempt: current_attempt,
                finish: numbers(finish), silent: silent, late: numbers(late), calm: numbers(calm),
                forget_received: numbers(forget_received), forget_pressure: numbers(forget_pressure),
            )
        }
    }
}

fn noted(
    requests: dict<tuple<requestor_id, request_id>, atomic<TcpLearnt>>,
) -> dict<tuple<requestor_id, request_id>, result<bool, error>> {
    inject out
    when modified(requests) {
        for key, news in delta_value(requests).updated {
            out = delta<dict<tuple<requestor_id, request_id>, result<bool, error>>>(updated: {key: ok(true)})
        }
        for key in delta_value(requests).removed {
            out = delta<dict<tuple<requestor_id, request_id>, result<bool, error>>>(removed: {key,})
        }
    }
}

=== hgl/std/source.hgl
/** Streams made from constants and from the run's time. */
module std.source

errors {
    /** A source's period is zero or negative (STDSOURCE-7). */
    "std.source.period",
}

/**
Each of `values` in turn, `period` apart, and then nothing.

The first entry is written `period` after the start, and each later one
`period` after the one before. An entry is a `delta<T>`, written as that
change; where T publishes whole, as a scalar does, the entry is the value.
After the last entry the source finishes, which itself changes nothing in its
result.

Type Args:
    T: The type of the result. It has a `delta<T>`.

Args:
    values: The entries to write, in order.
    period: The time between the start and the first entry, and between
        entries. Above zero.

Returns:
    Each entry of `values`, at its time.

Ticks:
    At each entry's time before the run's end, where the entry publishes
    (TIME-7). A scalar equal to the one before publishes. These do not: a set
    given the members it holds, an empty delta given to a valid list or
    dictionary, and a growing list's delta that leaves it with positions but
    none valid. A `rolling_window` of a duration also ticks when a value
    leaves it, after the source finishes too (TYPE-11).

Validity:
    As the entries leave it (TIME-7): an entry may make the result valid, and
    one may leave it not valid, as a growing list's delta that removes its last
    valid position does. Finishing writes nothing and invalidates nothing. An
    empty `values` never ticks and leaves the result not valid.

Raises:
    std.source.period: `period` is zero or negative.

Examples:
    ~~~hgl
    assert eval{length: 5s} paced<i64>(values: [10, 20, 30], period: 1s) ==
        [1s: 10, 2s: 20, 3s: 30]
    ~~~

Rules:
    STD-17, STD-34, STDSOURCE-1, STDSOURCE-2, STDSOURCE-3, STDSOURCE-4,
    STDSOURCE-5, STDSOURCE-7, STDSOURCE-8
*/
export fn paced<T>(const values: list<delta<T>>, const period: duration) -> T
    expect period > 0s raises "std.source.period"
{
    for value in values {
        yield period: value
    }
}

/**
The time of each tick, `period` apart, for the whole run.

The first tick is `period` after the start, and each later one `period`
after the one before. The value is the time of the tick it is written at.

Args:
    period: The time between the start and the first tick, and between
        ticks. Above zero.

Returns:
    The time of the tick.

Ticks:
    Each `period`, until the run's end, which is exclusive.

Validity:
    Valid from the first tick.

Raises:
    std.source.period: `period` is zero or negative.

Examples:
    ~~~hgl
    let opening = @2026-01-05T09:30:00Z
    assert eval{start: opening, length: 3s} every(period: 1s) ==
        [1s: opening + 1s, 2s: opening + 2s]
    ~~~

Rules:
    STD-17, STD-34, STDSOURCE-1, STDSOURCE-6, STDSOURCE-7, STDSOURCE-8
*/
export fn every(const period: duration) -> datetime
    expect period > 0s raises "std.source.period"
{
    inject clock
    while {
        let next = clock.evaluation_time + period
        yield next: next
    }
}

=== hgl/std/stream.hgl
/** Streams over time: what a stream has published so far, and when a value is passed on. */
module std.stream

errors {
    /** The count of `lag` is below one (STDSTREAM-17). */
    "std.stream.lag_count",
    /** Not exactly one of `alpha`, `span` and `half_life` is given, or the one given is out of range (STDSTREAM-27). */
    "std.stream.ewm_decay",
    /** The `by` of `delay` is not above zero (STDSTREAM-32). */
    "std.stream.delay_duration",
}

/**
The sum of the values `value` has published.

Ticks at each tick of `value`, with the sum so far. The first tick gives that
value itself, and each later one adds the value to the sum before it with `+`.
A tick whose value equals the one before is still a tick. A published
null counts as a value, including when the sum so far is null.

Type Args:
    T: The type of `value` and of the sum. It has `+`.

Args:
    value: The stream to sum. Each tick is read whole.

Returns:
    The sum of every value `value` has published.

Ticks:
    At each tick of `value`.

Validity:
    Valid from the first tick of `value`.

Examples:
    ~~~hgl
    assert eval cumulative_sum(value: [1, _, 2, 4]) == [1, _, 3, 7]
    ~~~

Rules:
    STD-17, STD-34, STDSTREAM-5, TYPE-15
*/
export fn cumulative_sum<T>(value: atomic<T>) -> atomic<T> requires add_(T, T) -> T {
    # Only the absence of the tuple means no tick yet. T itself may be nullable.
    state total: tuple<T>? = null
    when {
        let before = total
        let next = if before == null { value } else { before[0] + value }
        total = (next,)
        return next
    }
}

/**
The value `value` holds, read whole, at each tick of `trigger`.

A tick of `value` alone writes nothing. A tick of `trigger` while `value` is
not readable writes nothing either: the candidate for a struct and the one for
a fixed list read `value` where it is `all_valid`, and the candidates for a
scalar, an enum, an unsized list, a set and a dictionary where it is `valid`
(TIME-1). A tuple has no candidate yet, and a window is not sampled (TYPE-11):
a call that gives either rejects. A program adds a candidate for a type of its
own (GEN-4).

Type Args:
    T: The type of `value`, and of the result.

Args:
    trigger: The stream whose ticks say when to write.
    value: The stream to read.

Returns:
    The value `value` holds at the tick of `trigger`.

Ticks:
    At each tick of `trigger` at which `value` is read whole, except where the
    value written is no tick (TIME-7). Examples: a set that holds the members
    it wrote before, an empty list or dictionary given to a valid empty one, a
    struct with no fields or a `list<V, 0>` after its first write.

Validity:
    Valid from the first such tick.

Examples:
    ~~~hgl
    fn sampled(beat: bool, value: i64) -> i64 => sample(beat, value)

    assert eval sampled(beat: [_, true, _, true], value: [5, 6, 7, _]) == [_, 6, _, 7]
    ~~~

Rules:
    STD-17, STD-34
*/
export operator sample<T>(trigger: signal, value: T) -> T

# A returned input passes on only the delta it received in the cycle. Each body
# therefore reads `value` into a typed `let`, which holds the whole, and returns that.
fn sample_valid<T>(trigger: signal, value: T) -> T {
    when modified(trigger) && valid(value) {
        let whole: T = value
        return whole
    }
}

/** The candidate for a scalar or an enum, read where it is `valid`. */
impl fn sample<T>(trigger: signal, value: T) -> T
    requires T in {bool, i64, f64, str, bytes, date, time, datetime, duration, civil_datetime, timezone, zoned_datetime, zoned_time, tenor}
        || T in enum
{
    return sample_valid(trigger, value)
}

/** The candidate for an unsized list, read where it is `valid`. */
impl fn sample<V>(trigger: signal, value: list<V>) -> list<V> {
    return sample_valid(trigger, value)
}

/** The candidate for a set, read where it is `valid`. */
impl fn sample<E>(trigger: signal, value: set<E>) -> set<E> {
    return sample_valid(trigger, value)
}

/** The candidate for a dictionary, read where it is `valid`. */
impl fn sample<K, V>(trigger: signal, value: dict<K, V>) -> dict<K, V> {
    return sample_valid(trigger, value)
}

/** The candidate for a struct, read where it is `all_valid`. */
impl fn sample<S>(trigger: signal, value: S) -> S requires S in struct {
    when modified(trigger) && all_valid(value) {
        let whole: S = value
        return whole
    }
}

/** The candidate for a fixed list, read where it is `all_valid`. */
impl fn sample<V, const N: i64>(trigger: signal, value: list<V, N>) -> list<V, N> {
    when modified(trigger) && all_valid(value) {
        let whole: list<V, N> = value
        return whole
    }
}

=== hgl/std/stream/batch.hgl
module std.stream part batch

/**
Collect the values published between ticks of a trigger.

Each trigger tick gives the values published since the previous trigger tick
or since the start, oldest first. Equal values and published nulls count.
A value published in the trigger's cycle begins the next batch. An interval
with no publications gives an empty list, even before the first value.

`sample(bar, price)` gives the price held at the tick of `bar`, including
that cycle's trade. That trade belongs to the next batch. Batch holds every
value until the trigger ticks. If the trigger never ticks, it holds them all.

Type Args:
    T: The type of each value in the batch.

Args:
    trigger: The signal whose ticks close a batch and begin the next.
    value: The stream whose publications are collected whole.

Returns:
    The closed batch as one list value, `atomic<list<T>>`.

Ticks:
    At every tick of `trigger`, including consecutive empty batches.

Validity:
    Valid from the first tick of `trigger`, even before `value` publishes.

Examples:
    With `max` and `sum` from `std.collection`, use
    `max(batch(bar, price))` for the high and `sum(batch(bar, size))`
    for the volume of each bar.

    ~~~hgl
    fn gathered(beat: bool, value: i64) -> atomic<list<i64>> => batch(beat, value)

    assert eval gathered(beat: [_, _, true, _, true], value: [1, 2, _, 3, _]) == [_, _, [1, 2], _, [3]]
    ~~~

Rules:
    STD-17, STD-38, STDSTREAM-29, STDSTREAM-30
*/
export fn batch<T>(trigger: signal, value: atomic<T>) -> atomic<list<T>> {
    # The values since the last tick of `trigger`, oldest first.
    state held: list<T> = []
    # Neither input need be valid: values gather before the first tick of `trigger`,
    # and `trigger` may tick before `value` has published.
    when valid([]) {
        if modified(trigger) {
            let closed = held
            held = []
            # A value of this very cycle begins the next batch.
            if modified(value) { append(held, value) }
            return closed
        }
        if modified(value) { append(held, value) }
    }
}

=== hgl/std/stream/delay.hgl
module std.stream part delay

/**
Publishes each tick of `value` again after a fixed delay in evaluation time.

`lag` counts ticks, and `delay` counts time. Equal values and published nulls
are kept in order. A new tick in the cycle of a scheduler wake does not
affect the value due at that wake. Under `map`, a key that leaves loses
its pending values and starts fresh if it returns. A value due at or after
the end of the run is not published.

Type Args:
    T: The type of `value` and the result.

Args:
    value: The stream whose ticks are delayed.

Options:
    by: A positive duration fixed at graph build time. Required.

Returns:
    Each value of `value` after the delay.

Ticks:
    At a scheduler wake `by` after the evaluation time of each input tick.

Validity:
    Valid from the first delayed publication.

Raises:
    std.stream.delay_duration: `by` is zero or negative at graph build time.
    If the wake time cannot be represented, forming it fails under STD-21.

Examples:
    ~~~hgl
    fn five_minutes_ago(price: f64) -> f64 => delay{by: 5m}(price)
    fn change_over_five_minutes(price: f64) -> f64 => price - delay{by: 5m}(price)

    assert eval five_minutes_ago(price: [1s: 10.0, 2m: 11.0, 6m: 12.5]) == [301s: 10.0, 7m: 11.0, 11m: 12.5]
    assert eval change_over_five_minutes(price: [1s: 10.0, 2m: 11.0, 6m: 12.5]) == [301s: 1.0, 6m: 2.5, 7m: 1.5, 11m: 0.0]
    ~~~

Rules:
    STD-17, STDSTREAM-31, STDSTREAM-32, STDSTREAM-33
*/
export fn delay<T>{const by: duration}(value: atomic<T>) -> atomic<T>
    expect by > 0s raises "std.stream.delay_duration"
{
    inject scheduler
    # The values not yet published again, the oldest at `next`.
    state waiting: list<T> = []
    state next: i64 = 0
    # Each tick is kept, and a wake asked for `by` later. Two ticks never share a time,
    # so no two wakes do.
    when modified(value) {
        append(waiting, value)
        schedule(scheduler, by)
    }
    # Each wake publishes the oldest value kept: the one it was asked for.
    when scheduled() {
        let due = waiting[next]
        next += 1
        # Once the published values are half of what is held, they are let go.
        if 2 * next >= len(waiting) {
            var kept: list<T> = []
            for i in next..<len(waiting) { append(kept, waiting[i]) }
            waiting = kept
            next = 0
        }
        return due
    }
}

=== hgl/std/stream/ewm.hgl
module std.stream part ewm

use std.math::{exp, is_finite, is_nan, ln, product_error}

# Exactly one is given, and it is in range. A NaN fails every comparison, so it is refused.
const fn ewm_settings(alpha: f64?, span: f64?, half_life: duration?) -> bool {
    var given = 0
    var good = true
    if alpha != null {
        given += 1
        good = good && alpha > 0.0 && alpha <= 1.0
    }
    if span != null {
        given += 1
        good = good && span >= 1.0 && is_finite(span)
    }
    if half_life != null {
        given += 1
        good = good && half_life > 0s
    }
    return given == 1 && good
}

# TwoSum recovers the rounding error of left + right in either order.
const fn ewm_sum_error(left: f64, right: f64, total: f64) -> f64 {
    let added = total - left
    return (left - (total - added)) + (right - added)
}

# Scale a nonoverlapping expansion, smallest first (Shewchuk, 1997).
# Fold each product's low bits into the running sum before its high bits.
const fn ewm_scaled(parts: list<f64>, count: i64, factor: f64) -> list<f64> {
    var result_parts: list<f64> = []
    var carry = 0.0
    for i in 0..<count {
        let piece = parts[i]
        let low = product_error(piece, factor)
        let partial = carry + low
        let first = ewm_sum_error(carry, low, partial)
        if first != 0.0 { append(result_parts, first) }
        let high = piece * factor
        carry = partial + high
        let second = ewm_sum_error(partial, high, carry)
        if second != 0.0 { append(result_parts, second) }
    }
    if carry != 0.0 { append(result_parts, carry) }
    return result_parts
}

# Add one term, retaining all the residues in increasing order.
const fn ewm_grow(scaled: list<f64>, value: f64) -> list<f64> {
    var errors: list<f64> = []
    var carry = value
    for piece in scaled {
        let total = carry + piece
        let lost = ewm_sum_error(carry, piece, total)
        if lost != 0.0 { append(errors, lost) }
        carry = total
    }
    if carry != 0.0 { append(errors, carry) }
    return errors
}

# Pack from the largest end. Each nonzero residue begins at most half
# an ulp from the preceding sum.
const fn ewm_packed(errors: list<f64>) -> list<f64> {
    var packed: list<f64> = []
    var carry = 0.0
    for i in 0..<len(errors) {
        let piece = errors[len(errors) - 1 - i]
        let total = carry + piece
        let lost = ewm_sum_error(carry, piece, total)
        if lost == 0.0 {
            carry = total
        } else {
            append(packed, total)
            carry = lost
        }
    }
    if carry != 0.0 { append(packed, carry) }
    return packed
}

const fn ewm_product(parts: list<f64>, left: f64, right: f64) -> list<f64> {
    let more = ewm_grow(parts, product_error(left, right))
    return ewm_grow(more, left * right)
}

# Form (span - 1) * old + (span + 1) * value before division. Keep
# span and the unit separate so neither sum rounds before cancellation.
const fn ewm_span(parts: list<f64>, count: i64, span: f64, value: f64) -> list<f64> {
    # Reduce both factors by powers of 2^128 to leave room for products.
    var factor = span
    var unit = 1.0
    while factor >= 3.402823669209385e38 {
        factor = factor / 3.402823669209385e38
        unit = unit / 3.402823669209385e38
    }
    var remaining = ewm_scaled(parts, count, factor)
    for i in 0..<count { remaining = ewm_grow(remaining, -parts[i] * unit) }
    remaining = ewm_product(remaining, value, factor)
    remaining = ewm_grow(remaining, value * unit)

    # Long division. Subtract each quotient term times the exact divisor.
    # Forty terms cover the scaled sample range even for recurring quotients.
    var quotient: list<f64> = []
    var steps = 0
    while len(remaining) > 0 && steps < 40 {
        let term = remaining[len(remaining) - 1] / (factor + unit)
        if term == 0.0 { return quotient }
        quotient = ewm_grow(quotient, term)
        remaining = ewm_product(remaining, -term, factor)
        remaining = ewm_grow(remaining, -term * unit)
        steps += 1
    }
    return quotient
}

# Residual of (span - 1) / (span + 1), including rounding of the denominator.
const fn span_error(span: f64, decay: f64) -> f64 {
    let denominator = span + 1.0
    let lost = (span - denominator) + 1.0
    if span <= 3.0 {
        let remainder = (span - 1.0 - decay * denominator) - product_error(decay, denominator)
        return (remainder - decay * lost) / denominator
    }
    # Here 1 - decay is exact. Shrink large factors for the Dekker split.
    let discount = 1.0 - decay
    let scale = if denominator >= 1e300 { 4294967296.0 } else { 1.0 }
    let remainder = (discount * denominator - 2.0) + product_error(discount, denominator / scale) * scale
    return (remainder + discount * lost) / denominator
}

# In units of 2^-256 even subnormal samples start normal. The finite-square
# bound leaves room for an i64 count of scaled samples and the Dekker split.
const EWM_SCALE: f64 = 1.157920892373162e77

/**
The exponentially weighted mean of all values published so far.

Each new value gets weight one. Earlier weights shrink by a factor of
`1 - alpha` per tick, with `alpha = 2 / (span + 1)` for a given span.
With `half_life`, they halve over each such interval of evaluation time.
The first tick gives the value itself if its square is finite. The first few means differ from
the recursion `y = (1 - alpha) * y + alpha * x`, which gives the first
value extra weight.

For decay d and new value x, the total weight becomes `W = d * W + 1`.
The weighted sum becomes `S = d * S + x`. Up to 40 parts retain the
rounding errors of the sum. Work per tick is bounded independently of
the number of samples.
Equal values keep their exact mean. A value whose square is nonfinite makes this and every later mean NaN.

Wilder's smoothing over N uses `alpha: 1.0 / N`. The RiskMetrics variance
of returns r is `ewm_mean{alpha: 0.06}(r * r)`. Apply core's `sqrt` to the
result of `ewm_variance` to get the corresponding standard deviation.

Args:
    alpha: The fraction of each earlier weight lost per tick, in (0, 1].
    span: A finite span of at least one tick.
    half_life: Positive evaluation time over which a weight halves.
    value: The stream to average.

Returns:
    The weighted sum of the values divided by the sum of their weights.

Ticks:
    At each tick of `value`.

Validity:
    Valid from the first tick of `value`.

Failures:
    `std.stream.ewm_decay` at graph build time unless exactly one of
    `alpha`, `span` and `half_life` is given and in range.

Examples:
    ~~~hgl
    fn smooth(value: f64) -> f64 => ewm_mean{alpha: 0.5}(value)

    assert eval smooth(value: [0.5, 0.5, 0.5]) == [0.5, 0.5, 0.5]
    ~~~

Rules:
    STD-17, STDSTREAM-23, STDSTREAM-24, STDSTREAM-25, STDSTREAM-26, STDSTREAM-27, STDSTREAM-28
*/
export fn ewm_mean{const alpha: f64? = null, const span: f64? = null, const half_life: duration? = null}(value: f64) -> f64
    expect ewm_settings(alpha, span, half_life) raises "std.stream.ewm_decay"
    => ewm_update{alpha: alpha, span: span, half_life: half_life, variance: false, bias: false}(value)

/**
The exponentially weighted variance of all values published so far.

Each new value gets weight one. Earlier weights shrink by a factor of
`1 - alpha` per tick, with `alpha = 2 / (span + 1)` for a given span.
With `half_life`, they halve over each such interval of evaluation time.

For decay d and new value x, let m be the old mean and p the fraction
of the new total weight held by earlier values. The weighted sum of
squared distances becomes `S = d * S + p * (x - m) * (x - m)`.
Equal values give exactly zero variance.
A value whose square is nonfinite makes every published variance from then on NaN.

With `bias: true`, a first sample whose square is finite gives zero.
With `bias: false`, the first tick publishes nothing because a single
value has no spread.

Args:
    alpha: The fraction of each earlier weight lost per tick, in (0, 1].
    span: A finite span of at least one tick.
    half_life: Positive evaluation time over which a weight halves.
    bias: If true, omit the correction for the weights.
    value: The stream whose variance to measure.

Returns:
    With total weight W and sum of squared weights V, the variance is
    `S / W` with `bias: true`. Otherwise multiply it by `W * W / (W * W - V)`.

Ticks:
    From the second tick of `value` whenever `W * W - V` is positive.
    With `bias: true`, at every tick from the first.

Validity:
    Valid from the first published variance.

Failures:
    `std.stream.ewm_decay` at graph build time unless exactly one of
    `alpha`, `span` and `half_life` is given and in range.

Examples:
    ~~~hgl
    fn spread(value: f64) -> f64 => ewm_variance{span: 3.0}(value)

    assert eval spread(value: [0.5, 0.5, 0.5]) == [_, 0.0, 0.0]
    ~~~

Rules:
    STD-17, STDSTREAM-23, STDSTREAM-24, STDSTREAM-25, STDSTREAM-26, STDSTREAM-27, STDSTREAM-28
*/
export fn ewm_variance{const alpha: f64? = null, const span: f64? = null, const half_life: duration? = null, const bias: bool = false}(value: f64) -> f64
    expect ewm_settings(alpha, span, half_life) raises "std.stream.ewm_decay"
    => ewm_update{alpha: alpha, span: span, half_life: half_life, variance: true, bias: bias}(value)

fn ewm_update{const alpha: f64?, const span: f64?, const half_life: duration?,
              const variance: bool, const bias: bool}(value: f64) -> f64 {
    inject clock
    state at: datetime? = null
    state weight: f64 = 0.0
    state weight_low: f64 = 0.0
    state average: f64 = 0.0
    # The undivided mean numerator spans exponents -1074 through at most
    # 831 (scaled samples below 2^768 and fewer than 2^64 ticks). Packed terms
    # are separated by at least 52 bits, so 40 slots cover the range.
    state parts: list<f64, 40> = [
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    ]
    state used: i64 = 0
    state equal: bool = true
    state residual: f64 = 0.0
    state correction: f64 = 0.0
    state population: f64 = 0.0
    state population_scale: f64 = 1.0
    when {
        let now = clock.evaluation_time
        let before = at
        at = now

        # Factor time decay so a weighted sample can remain representable
        # even when the decay alone rounds to zero.
        let exponent = if before != null && half_life != null { ln(0.5) * ((now - before) / half_life) } else { 0.0 }
        let factor = if before == null { 0.0 }
                     else if half_life != null { exp(0.5 * exponent) }
                     else if alpha != null { 1.0 - alpha }
                     else if span != null && span <= 3.0 { (span - 1.0) / (span + 1.0) }
                     else if span != null { 1.0 - 2.0 / (span + 1.0) }
                     else { 0.0 }
        let second = if half_life != null { factor } else { 1.0 }
        let partial = second * weight
        let decay = if before != null && half_life != null { exp(exponent) } else { factor }
        let prior = decay * weight
        let discount_error = if before == null { 0.0 }
                             else if alpha != null { (1.0 - decay) - alpha }
                             else if span != null { span_error(span, decay) }
                             else { 0.0 }
        # Weights only add positive terms. Two parts suffice for their sum.
        let next_weight = prior + 1.0
        let tail = product_error(weight, decay) + ewm_sum_error(prior, 1.0, next_weight) +
                   weight * discount_error + weight_low * decay
        weight = next_weight + tail
        weight_low = ewm_sum_error(next_weight, tail, weight)

        # Two mathematical weights can be positive even when the prior rounds to zero.
        let has_history = before != null && (half_life != null || factor > 0.0)
        let previous = average
        let off = (value - previous) - residual
        if is_nan(previous) || !is_finite(value * value) {
            average = 0.0 / 0.0
            residual = 0.0
        } else if !has_history {
            average = value
            residual = 0.0
            parts[0] = value * EWM_SCALE
            used = 1
            equal = true
        } else if !variance {
            equal = equal && previous == value
            let sample_value = value * EWM_SCALE
            var updated: list<f64> = []
            if span != null && discount_error != 0.0 {
                updated = ewm_span(parts, used, span, sample_value)
            } else {
                # Apply very small time decays in halves before they underflow.
                let split = half_life != null && decay < 2.2250738585072014e-308
                updated = ewm_scaled(parts, used, if split { factor } else { decay })
                if split { updated = ewm_scaled(updated, len(updated), second) }
                # Multiply every part by both pieces of 1 - alpha. Add all
                # product errors before packing, including low times low.
                if discount_error != 0.0 {
                    for i in 0..<used { updated = ewm_product(updated, parts[i], discount_error) }
                }
                updated = ewm_grow(updated, sample_value)
            }
            let packed = ewm_packed(updated)
            used = len(packed)
            var numerator = 0.0
            for i in 0..<used {
                let piece = packed[used - 1 - i]
                parts[i] = piece
                numerator += piece
            }
            if !equal { average = (numerator / weight) / EWM_SCALE }
        } else {
            # Retain the roundoff of the mean update for the next deviation.
            let base = if prior < 1.0 { value } else { previous }
            let step = if prior < 1.0 { -(off * factor) * (partial / weight) } else { residual + off / weight }
            average = base + step
            residual = (base - average) + step
        }
        if !variance { return average }

        # Track (W² - V) / W directly, even when W rounds to one.
        let divisor = (correction * second) * factor + 2.0
        correction = prior / weight * divisor
        if is_nan(average) {
            if bias || has_history { return average }
        } else {
            # Keep small populations in units of 2^-512. Scale distances
            # before squaring and round back only for publication.
            let scale = if off > -1.0 && off < 1.0 && population / population_scale < 1.0 {
                EWM_SCALE
            } else { 1.0 }
            let square = scale * scale
            let old_population = population * (square / population_scale)
            let distance = off * scale
            population_scale = square
            population = (old_population * factor) * (partial / weight) +
                         (distance * factor) * ((distance / weight) * (partial / weight))
            if bias { return population / square }
            # Cancel the earlier fraction before applying the correction.
            if has_history {
                return (old_population * (weight / divisor) + (distance / divisor) * distance) / square
            }
        }
    }
}

=== hgl/std/stream/history.hgl
module std.stream part history

use std.math::{is_nan}

operator history_is_nan<T>(value: T) -> bool
impl const fn history_is_nan(value: i64) -> bool => false
impl const fn history_is_nan(value: f64) -> bool => is_nan(value)

/**
The value published `n` ticks ago.

Every published value counts, including repeated values and nulls. The
first `n` ticks fill the history. Use `x - lag(x)` for a change and
`x / lag(x) - 1.0` for a fractional return.

Type Args:
    T: The type of the published value.

Args:
    value: The stream to read whole.
    n: The number of ticks to look back, fixed when the graph is built.
        Defaults to 1.

Returns:
    The value published `n` ticks before the current tick.

Ticks:
    At each tick of `value` after the first `n` ticks.

Validity:
    Valid from the first output tick.

Failures:
    Raises `std.stream.lag_count` when the graph is built if `n < 1`.

Examples:
    ~~~hgl
    assert eval lag(value: [1, 2, _, 3, 3]) == [_, 1, _, 2, 3]
    ~~~

Rules:
    STD-17, STDSTREAM-16, STDSTREAM-17, STDSTREAM-28
*/
export fn lag<T>{const n: i64 = 1}(value: atomic<T>) -> atomic<T>
    expect n >= 1 raises "std.stream.lag_count"
{
    # The last n values, the oldest at `at`.
    state ring: list<T> = []
    state at: i64 = 0
    when {
        if len(ring) < n {
            append(ring, value)
        } else {
            let held = ring[at]
            ring[at] = value
            at = (at + 1) % n
            return held
        }
    }
}

/**
The first value and every subsequent change.

Compares each value with the last published output using `==`. Two nulls
compare equal. Every NaN passes because it compares equal to nothing.

Type Args:
    T: The type of the published value. It has `==`.

Args:
    value: The stream to read whole.

Returns:
    The current value on the first tick or when it differs from the last output.

Ticks:
    At the first tick of `value` and at each tick that differs from the last output.

Validity:
    Valid from the first tick of `value`.

Examples:
    ~~~hgl
    assert eval dedup(value: [1, 1, 2, 2, 1]) == [1, _, 2, _, 1]
    ~~~

Rules:
    STD-17, STDSTREAM-18, STDSTREAM-28
*/
export fn dedup<T>(value: atomic<T>) -> atomic<T> requires eq_(T, T) -> bool {
    # Only the absence of the tuple means no tick yet. T itself may be nullable.
    state last: tuple<T>? = null
    when {
        let before = last
        if before == null || !(before[0] == value) {
            last = (value,)
            return value
        }
    }
}

/**
The greatest value published so far.

The first tick gives the value itself. Every later tick gives the greatest
value so far, including equal results. Once the input publishes a NaN,
every result from that tick on is NaN.

Type Args:
    T: `i64` or `f64`.

Args:
    value: The stream to track.

Returns:
    The greatest value so far, or NaN once a NaN has been seen.

Ticks:
    At each tick of `value`.

Validity:
    Valid from the first tick of `value`.

Examples:
    ~~~hgl
    assert eval cumulative_max(value: [1, 3, 2, 3, 5]) == [1, 3, 3, 3, 5]
    ~~~

Rules:
    STD-17, STDSTREAM-19, STDSTREAM-20, STDSTREAM-28
*/
export fn cumulative_max<T>(value: T) -> T requires T in {i64, f64} {
    state best: tuple<T>? = null
    when {
        let before = best
        let next = if before == null || value > before[0] || history_is_nan(value) { value } else { before[0] }
        best = (next,)
        return next
    }
}

/**
The least value published so far.

The first tick gives the value itself. Every later tick gives the least
value so far, including equal results. Once the input publishes a NaN,
every result from that tick on is NaN.

Type Args:
    T: `i64` or `f64`.

Args:
    value: The stream to track.

Returns:
    The least value so far, or NaN once a NaN has been seen.

Ticks:
    At each tick of `value`.

Validity:
    Valid from the first tick of `value`.

Examples:
    ~~~hgl
    assert eval cumulative_min(value: [2.0, 3.0, 1.0, 1.5]) == [2.0, 2.0, 1.0, 1.0]
    ~~~

Rules:
    STD-17, STDSTREAM-19, STDSTREAM-20, STDSTREAM-28
*/
export fn cumulative_min<T>(value: T) -> T requires T in {i64, f64} {
    state best: tuple<T>? = null
    when {
        let before = best
        let next = if before == null || value < before[0] || history_is_nan(value) { value } else { before[0] }
        best = (next,)
        return next
    }
}

/**
A decision that switches on and off at two limits.

The decision starts false. With all inputs valid and no NaN, it becomes
true at or above `high`, then false at or below `low`. If both comparisons
hold, false wins. If neither holds or any input is NaN, the decision keeps
its previous value. Both limits can change. To report changes, use
`dedup(hysteresis(score, 0.5, 2.0))`.

Type Args:
    T: `i64` or `f64`.

Args:
    value: The stream to compare with the limits.
    low: The inclusive limit for switching off.
    high: The inclusive limit for switching on.

Returns:
    The current decision.

Ticks:
    At each tick of any input once all three are valid, including repeated results.

Validity:
    Valid from the first evaluation with all three inputs valid.

Examples:
    ~~~hgl
    assert eval hysteresis(value: [2], low: [2], high: [2]) == [false]
    ~~~

Rules:
    STD-17, STDSTREAM-21, STDSTREAM-22, STDSTREAM-28
*/
export fn hysteresis<T>(value: T, low: T, high: T) -> bool requires T in {i64, f64} {
    state on: bool = false
    when valid(value) && valid(low) && valid(high) {
        if value == value && low == low && high == high {
            if value >= high { on = true }
            if value <= low { on = false }
        }
        return on
    }
}

=== hgl/std/testing.hgl
/** A program's tests: value functions over a trace, the output of an `eval` or a `run`. */
module std.testing

/**
What each tick of a trace published, without the times.

There is one member for each tick. A cycle that published nothing, `_` in a
dense trace, adds none. A member is the tick's delta, as the trace holds it:
the value itself for a scalar, and the change alone for a struct, a list, a
set or a dictionary.

Where exact values are enough, compare the trace itself, `eval f(...) == [7, _, 9]`:
a mismatch there names the time and both values.

Type Args:
    T: What a tick of the trace holds.

Args:
    trace: The trace to read.

Returns:
    What was published, in the order of `trace`. Empty for an empty trace.

Examples:
    ~~~hgl
    fn doubled(value: i64) -> i64 => value * 2

    assert tick_values(eval doubled(value: [7, _, 7, 9])) == [14, 14, 18]
    ~~~

Rules:
    STDTESTING-2, STDTESTING-3, STDTESTING-4, TST-16
*/
export const fn tick_values<T>(trace: list<tuple<datetime, T>>) -> list<T> {
    var found: list<T> = []
    for tick in trace { append(found, tick[1]) }
    return found
}

/**
The instant of each tick of a trace.

There is one member for each tick, its evaluation time. `tick_offsets` gives
the same times counted from the run's start.

Type Args:
    T: What a tick of the trace holds.

Args:
    trace: The trace to read.

Returns:
    The evaluation times, in the order of `trace`. Empty for an empty trace.

Examples:
    ~~~hgl
    fn doubled(value: i64) -> i64 => value * 2

    assert tick_times(eval{start: @2026-01-05T09:00:00Z} doubled(value: [0s: 7, 2s: 9]))
        == [@2026-01-05T09:00:00Z, @2026-01-05T09:00:02Z]
    ~~~

Rules:
    STDTESTING-2, STDTESTING-3, STDTESTING-5, TST-16
*/
export const fn tick_times<T>(trace: list<tuple<datetime, T>>) -> list<datetime> {
    var found: list<datetime> = []
    for tick in trace { append(found, tick[0]) }
    return found
}

/**
How long after its run's start each tick of a trace came.

A trace does not hold its run's start. Leave `origin` out for an `eval`
given no `start`. For a run given one, pass the same instant. A real-time
`run` given none starts at the host clock's time: give it a `start` to read
its offsets.

Type Args:
    T: What a tick of the trace holds.

Args:
    trace: The trace to read.

Options:
    - `origin`: The instant to count from: the start of the run that made the
      trace. The default is `earliest_start`, the start of an `eval` given
      none. Write `tick_offsets{origin: opened}(trace)` to supply it.

Returns:
    Each tick's time less `origin`, in the order of `trace`. Empty for an
    empty trace. A tick before `origin` gives a negative duration.

Examples:
    ~~~hgl
    fn doubled(value: i64) -> i64 => value * 2

    assert tick_offsets(eval doubled(value: [0s: 7, 2s: 9])) == [0s, 2s]
    ~~~

Rules:
    STDTESTING-2, STDTESTING-3, STDTESTING-6, STDTESTING-7, TST-16, CRUN-2
*/
export const fn tick_offsets<T>{origin: datetime = earliest_start}(
    trace: list<tuple<datetime, T>>,
) -> list<duration> {
    var found: list<duration> = []
    for tick in trace { append(found, tick[0] - origin) }
    return found
}

=== hgl/std/text.hgl
/** Text: what is done with a text's characters. `find` searches `bytes` too. */
module std.text

errors {
    /**
    The separator passed to `split` is empty.

    Examples:
        ~~~hgl
        const fn split_at(text: str, separator: str) -> list<str> => split(text, separator)
        assert raises("std.text.separator") { split_at("abc", "") }
        ~~~

    Rules:
        STD-21, STDTEXT-4
    */
    "std.text.separator",
}

/**
The texts of `text` between its separators, in order.

Empty fields are kept, so core's `join` with the same separator gives `text`
back. The search starts at the left, and matches do not overlap. Text is
matched exactly as written: no pattern, no change of case, no Unicode
normalisation, and no quoting.

Args:
    text: The text to divide.
    separator: The text that divides it. Not empty.

Returns:
    The fields: one more than the separators found, so `[""]` for an empty
    `text`.

Ticks:
    At each tick of either input once both are valid. An equal result ticks again.

Validity:
    Both `text` and `separator` must be valid.

Raises:
    - `std.text.separator`: `separator` is empty.

Examples:
    ~~~hgl
    assert split("ABC,10.5", ",") == ["ABC", "10.5"]
    assert split("A,,7", ",") == ["A", "", "7"]
    assert split("", ",") == [""]
    ~~~

Rules:
    STD-37, STDTEXT-2, STDTEXT-3, STDTEXT-4, STDTEXT-5, STDTEXT-6, STDTEXT-7
*/
export const fn split(text: str, separator: str) -> list<str>
    expect separator != "" raises "std.text.separator"
    => split_text(text, separator)

/**
The position of the first `sought` in `sequence`, or null where there is none.

It is matched exactly as written: no pattern. In a text a position counts
characters, and in `bytes` it counts octets.

Type Args:
    S: The type of the sequence. `std.text` has candidates for `str` and
        `bytes`.

Args:
    sequence: What is searched, from its start.
    sought: What to find. An empty one is found at 0.

Returns:
    The position at which the first match begins, counted from 0, or null.

Ticks:
    For the `str` and `bytes` candidates, at each tick of either input once
    both are valid. An equal result ticks again.

Validity:
    Both `sequence` and `sought` must be valid for either candidate.

Examples:
    ~~~hgl
    assert find("path=a=b", "=") == 4
    assert find("path", "=") == null
    assert find(convert<bytes>("é=7"), convert<bytes>("=")) == 2
    ~~~

Rules:
    STD-17, STD-37, STDTEXT-12, STDTEXT-13, STDTEXT-16, STDTEXT-17, STDTEXT-23
*/
export operator find<S>(sequence: S, sought: S) -> i64?

/**
The first match in a text. The position counts characters, Unicode code
points, and not bytes. There is no change of case and no Unicode
normalisation.

On a connection `find` is its lift: it is evaluated at each tick of an input
once all are valid, and writes the result, an equal one included.

Examples:
    ~~~hgl
    assert find("path=a=b", "=") == 4
    assert find("path", "=") == null
    ~~~

Rules:
    STD-37, STDTEXT-12, STDTEXT-13, STDTEXT-16, STDTEXT-17
*/
impl const fn find(sequence: str, sought: str) -> i64? => find_text(sequence, sought)

/**
The first match in `bytes`. The position counts octets. A match may lie in
several blocks of `sequence`: where a block begins and ends changes no result.

On a connection `find` is its lift: it is evaluated at each tick of an input
once all are valid, and writes the result, an equal one included.

Examples:
    ~~~hgl
    assert find(convert<bytes>("é=7"), convert<bytes>("=")) == 2
    assert find(convert<bytes>("path"), convert<bytes>("=")) == null
    assert find(convert<bytes>("GET / HTTP/1.1\r\nHost: a"), convert<bytes>("\r\n")) == 14
    ~~~

Rules:
    STD-37, STDTEXT-12, STDTEXT-13, STDTEXT-16, STDTEXT-17
*/
impl const fn find(sequence: bytes, sought: bytes) -> i64? => find_bytes(sequence, sought)

/**
True where `sought` is somewhere in `text`, matched exactly as written.

Args:
    text: The text to search.
    sought: The text to find. An empty one is in every text.

Returns:
    True when `sought` is found, false otherwise.

Ticks:
    At each tick of either input once both are valid. An equal result ticks again.

Validity:
    Both `text` and `sought` must be valid.

Examples:
    ~~~hgl
    assert contains("abc", "bc")
    assert !contains("abc", "cb")
    ~~~

Rules:
    STD-37, STDTEXT-14, STDTEXT-16, STDTEXT-17
*/
export const fn contains(text: str, sought: str) -> bool => find(text, sought) != null

/**
True where `text` starts with `prefix`, matched exactly as written.

Args:
    text: The text whose start is looked at.
    prefix: The start to look for. Every text starts with an empty one.

Returns:
    True when the start of `text` matches `prefix`, false otherwise.

Ticks:
    At each tick of either input once both are valid. An equal result ticks again.

Validity:
    Both `text` and `prefix` must be valid.

Examples:
    ~~~hgl
    assert starts_with("abc", "ab")
    assert !starts_with("abc", "bc")
    ~~~

Rules:
    STD-37, STDTEXT-14, STDTEXT-16, STDTEXT-17
*/
export const fn starts_with(text: str, prefix: str) -> bool => starts_with_text(text, prefix)

/**
`text` without the white space at its two ends. White space inside it stays.

White space is every character with Unicode's property `White_Space`: the
space, the tab, the line ends and the no-break space among them.

Args:
    text: The text to trim.

Returns:
    The text between the ends, empty where all of `text` is white space.

Ticks:
    At each tick of `text`. An equal result ticks again.

Validity:
    `text` must be valid.

Examples:
    ~~~hgl
    assert trim("  ABC ") == "ABC"
    assert trim(" A B\n") == "A B"
    ~~~

Rules:
    STD-37, STDTEXT-15, STDTEXT-17
*/
export const fn trim(text: str) -> str => trim_text(text)

/**
`text` in lower case, for all of Unicode.

The mapping is Unicode's full one, so the length may change. A Greek capital
sigma becomes `ς` at the end of a word and `σ` elsewhere. The language of the
computer is not used. This is lower case and no case folding: `ß` stays, and
`SS` gives `ss`.

Args:
    text: The text to change.

Returns:
    The text in lower case. A character with no lower case stays.

Ticks:
    At each tick of `text`. An equal result ticks again.

Validity:
    `text` must be valid.

Examples:
    ~~~hgl
    assert lower("Buy") == "buy"
    assert lower("ÉCOLE") == "école"
    ~~~

Rules:
    STD-37, STDTEXT-17, STDTEXT-19, STDTEXT-20, STDTEXT-21, STDTEXT-22
*/
export const fn lower(text: str) -> str => lower_text(text)

=== hgl/std/text/native.hgl
module std.text part native

/** The work of `split`, whose `separator` is not empty (STDTEXT-8). */
native const fn split_text(text: str, separator: str) -> list<str>

/** The work of `find` for a text (STDTEXT-18). */
native const fn find_text(text: str, sought: str) -> i64?

/** The work of `find` for `bytes` (STDTEXT-18). */
native const fn find_bytes(data: bytes, sought: bytes) -> i64?

/** The work of `starts_with` (STDTEXT-18). */
native const fn starts_with_text(text: str, prefix: str) -> bool

/** The work of `trim` (STDTEXT-18). */
native const fn trim_text(text: str) -> str

/** The work of `lower` (STDTEXT-18). */
native const fn lower_text(text: str) -> str

=== tests/collection.hgl
module std_tests.collection

use std.collection::{group_by, sum}

fn latest_by(value: i64, key: str) -> dict<str, i64> => group_by(value, key)

fn totalled(items: list<i64>) -> i64 => sum(items)

fn totalled_pair(items: list<f64, 2>) -> f64 => sum(items)

fn totalled_values(items: dict<str, i64>) -> i64 => sum(items)

/**
`group_by` writes, at each tick of the value, the one entry under the key then
held, and an entry written earlier stays.

Rules:
    STD-34, STDCOLLECTION-5, STDCOLLECTION-6, STDCOLLECTION-9

Status:
    proposed
*/
test group_by_writes_one_entry_per_value {
    assert eval group_by(value: [1, 2, 3], key: ["a", "b", "a"]) == [
        delta<dict<str, i64>>(updated: {"a": 1}),
        delta<dict<str, i64>>(updated: {"b": 2}),
        delta<dict<str, i64>>(updated: {"a": 3}),
    ]
    assert eval group_by(value: [1, 2, 3], key: ["a", "b", "a"]) == [
        {"a": 1},
        {"a": 1, "b": 2},
        {"a": 3, "b": 2},
    ]
}

/**
A tick of the key alone writes nothing, and the value that follows is written
under the key it then finds.

Rules:
    STD-34, STDCOLLECTION-6, STDCOLLECTION-7

Status:
    proposed
*/
test group_by_is_silent_on_a_key_alone {
    assert eval group_by(value: [1, _, 2], key: ["a", "b", _]) == [
        delta<dict<str, i64>>(updated: {"a": 1}),
        _,
        delta<dict<str, i64>>(updated: {"b": 2}),
    ]
}

/**
A value that ticks while the key is not valid is dropped: it is not held for
the key that comes later. The next value, with the key now valid, is written.

Rules:
    STD-34, STDCOLLECTION-6, STDCOLLECTION-8

Status:
    proposed
*/
test group_by_drops_a_value_while_the_key_is_not_valid {
    assert eval group_by(value: [1, _, 2], key: [_, "a", _]) == [
        _,
        _,
        delta<dict<str, i64>>(updated: {"a": 2}),
    ]
}

/**
A value equal to the one held under its key is written again, and ticks.

Rules:
    STD-34, STDCOLLECTION-6, STDCOLLECTION-10

Status:
    proposed
*/
test group_by_writes_an_equal_value {
    assert eval group_by(value: [1, 1], key: ["a", "a"]) == [
        delta<dict<str, i64>>(updated: {"a": 1}),
        delta<dict<str, i64>>(updated: {"a": 1}),
    ]
}

/**
A tick of the key alone leaves the entry unchanged. A published null
replaces the value under the held key and keeps the key in the dictionary.

Status:
    proposed

Rules:
    STD-34, STDCOLLECTION-4, STDCOLLECTION-5, STDCOLLECTION-6,
    STDCOLLECTION-7, STDCOLLECTION-9
*/
test group_by_writes_a_published_null {
    assert eval group_by<str, i64?>(value: [8, null], key: ["k", _]) == [
        delta<dict<str, i64?>>(updated: {"k": 8}),
        delta<dict<str, i64?>>(updated: {"k": delta<i64?>()}),
    ]
    assert eval group_by<str, i64?>(value: [8, _, null], key: ["k", "k", _]) == [
        {"k": 8},
        _,
        {"k": null},
    ]
}

/**
The value is the first argument and the key the second.

Rules:
    STD-34, STDCOLLECTION-4, STDCOLLECTION-5

Status:
    agreed
*/
test group_by_takes_the_value_then_the_key {
    assert eval latest_by(value: [1, 2, 3], key: ["a", "b", "a"]) == [
        {"a": 1},
        {"a": 1, "b": 2},
        {"a": 3, "b": 2},
    ]
}

/**
`sum` of a list adds every member in order, and the sum of none is zero, for
an `i64` and an `f64`.

Rules:
    STD-34, STD-37, STDCOLLECTION-11, STDCOLLECTION-12, STDCOLLECTION-14,
    STDCOLLECTION-16

Status:
    proposed
*/
test sum_adds_a_lists_members {
    assert sum([1, 2, 3]) == 6
    assert sum([1.5, 2.5]) == 4.0
    let none: list<i64> = []
    assert sum(none) == 0
}

/**
`sum` of a fixed list and of a dictionary's values adds each member.

Rules:
    STD-34, STD-37, STDCOLLECTION-11, STDCOLLECTION-12, STDCOLLECTION-14

Status:
    proposed
*/
test sum_adds_a_fixed_list_and_a_dictionarys_values {
    let pair: list<f64, 2> = [1.5, 2.0]
    assert sum(pair) == 3.5
    let held: dict<str, i64> = {"a": 1, "b": 2}
    assert sum(held) == 3
    let prices: dict<str, f64> = {"a": 1.5, "b": 2.0}
    assert sum(prices) == 3.5
}

/**
On a connection `sum` is the lift of its candidates: it writes at each tick of
the collection, an equal sum included, and nothing between them.

Rules:
    STD-19, STD-34, STD-37, STDCOLLECTION-13, STDCOLLECTION-18, STDCOLLECTION-19

Status:
    proposed
*/
test sum_lifts_onto_connections {
    assert eval totalled(items: [[1, 2], _, [3], [3]]) == [3, _, 3, 3]
    assert eval totalled_values(items: [{"a": 1}, {"a": 1, "b": 2}, delta<dict<str, i64>>(updated: {"b": 5})]) ==
        [1, 3, 6]
}

/**
A growing integer list sums to 5 after the first write. Writing the next
position gives zero, but skipping it makes the read of position 1 fail.

Status:
    proposed

Rules:
    STD-34, STDCOLLECTION-12, STDCOLLECTION-13, STDCOLLECTION-18,
    STDCOLLECTION-19, STDCOLLECTION-20
*/
test sum_of_a_growing_integer_list_fails_at_a_gap {
    assert eval totalled(items: [
        delta<list<i64>>(updated: {0: 5}),
        delta<list<i64>>(updated: {1: -5}),
    ]) == [5, 0]
    assert raises("value.unset_read") {
        eval totalled(items: [
            delta<list<i64>>(updated: {0: 5}),
            delta<list<i64>>(updated: {2: -5}),
        ])
    }
}

/**
A fixed list is summed where it is `all_valid`: until every position has a
value, the lift writes nothing.

Rules:
    STD-34, STD-37, STDCOLLECTION-13, STDCOLLECTION-18, STDCOLLECTION-19

Status:
    proposed
*/
test sum_of_a_fixed_list_waits_for_every_position {
    assert eval totalled_pair(items: [
        delta<list<f64, 2>>(updated: {0: 1.5}),
        delta<list<f64, 2>>(updated: {1: 2.0}),
    ]) == [_, 3.5]
}

fn total_of_two(a: f64, b: f64) -> f64 => sum([a, b])

fn count_of_three(a: i64, b: i64, c: i64) -> i64 => sum([a, b, c])

fn total_with_a_constant(a: f64) -> f64 => sum([a, 1.0])

/**
`sum` of `[a, b]` of connections is the sum of a fixed list: it writes nothing
until every position has a value, for an `f64` and for an `i64`, and then at
each tick of any of them.

Rules:
    STD-19, STD-37, STDCOLLECTION-14, STDCOLLECTION-18, STDCOLLECTION-19

Status:
    proposed
*/
test sum_of_connections_waits_for_each {
    assert eval total_of_two(a: [1.0, _, 5.0], b: [_, 2.0, _]) == [_, 3.0, 7.0]
    assert eval count_of_three(a: [1, _, _, 5], b: [_, 2, _, _], c: [_, _, 4, _]) == [_, _, 7, 11]
    assert eval total_with_a_constant(a: [_, 2.5]) == [_, 3.5]
}

/**
The candidates for a fixed list add its members in order, and give zero for a
fixed list of none.

Rules:
    STDCOLLECTION-12, STDCOLLECTION-14, STDCOLLECTION-16, STDCOLLECTION-18

Status:
    proposed
*/
test sum_adds_a_fixed_list_of_any_size {
    let pair: list<i64, 2> = [4, 5]
    assert sum(pair) == 9
    let parts: list<f64, 3> = [0.5, 0.25, 0.25]
    assert sum(parts) == 1.0
    let none: list<f64, 0> = []
    assert sum(none) == 0.0
}

=== tests/collection_quantile.hgl
module std_tests.collection_quantile

use std.collection::{quantile}

fn last5(value: f64) -> rolling_window<f64, 5> { when { return value } }

const fn not_a_number(value: f64) -> bool => value != value

/** The use case: a middle that one bad tick cannot move. */
fn rolling_median(value: f64) -> f64 => quantile{q: 0.5}(last5(value))

fn cross_median(prices: dict<str, f64>) -> f64 => quantile{q: 0.5}(prices)
fn middle_leg(a: f64, b: f64, c: f64) -> f64 => quantile{q: 0.5}([a, b, c])
fn out_of_range(value: f64) -> f64 => quantile{q: 1.5}(last5(value))

/**
Quantiles interpolate between ordered members, handle nonfinite values, and reject invalid shares.

Rules:
    STD-40, STDCOLLECTION-33, STDCOLLECTION-34, STDCOLLECTION-35

Status:
    proposed
*/
test quantiles_of_members {
    let nan = 0.0 / 0.0
    let infinity = 1.0 / 0.0
    let none: list<f64> = []

    assert quantile{q: 0.5}([3.0, 1.0, 2.0]) == 2.0
    assert quantile{q: 0.5}([4.0, 1.0, 3.0, 2.0]) == 2.5
    assert quantile{q: 0.5}([1.0, 3.0]) == 2.0
    assert quantile{q: 0.5}([10.0, 11.0, 1000.0, 12.0, 13.0]) == 12.0
    assert quantile{q: 0.0}([4.0, 1.0, 3.0, 2.0]) == 1.0
    assert quantile{q: 1.0}([4.0, 1.0, 3.0, 2.0]) == 4.0
    # Interpolate at (n + 1/3) q + 1/3.
    assert quantile{q: 0.25}([1.0, 2.0, 3.0, 4.0]) =={rel: 1e-15} 1.4166666666666667
    assert quantile{q: 0.75}([1.0, 2.0, 3.0, 4.0]) =={rel: 1e-15} 3.5833333333333335
    assert quantile{q: 0.25}([1.0, 2.0, 3.0, 4.0, 5.0]) =={rel: 1e-15} 1.6666666666666667
    assert quantile{q: 0.75}([2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]) =={rel: 1e-15} 6.166666666666667
    assert quantile{q: 0.8}([-3.0, 8.0, 0.5, 2.0, -1.0, 7.0, 4.0]) =={rel: 1e-15} 7.2
    # Equal neighbours give that member exactly.
    assert quantile{q: 0.25}([2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]) == 4.0
    assert quantile{q: 0.3}([0.1, 0.1, 0.1]) == 0.1
    # Places beyond the first or last member give the corresponding extreme.
    assert quantile{q: 0.1}([1.0, 2.0, 3.0, 4.0, 5.0]) == 1.0
    assert quantile{q: 0.9}([1.0, 2.0, 3.0, 4.0, 5.0]) == 5.0
    assert quantile{q: 0.25}([1.0, 3.0]) == 1.0
    assert quantile{q: 0.3}([5.0]) == 5.0

    let twenty = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 18.0, 19.0, 20.0]
    assert quantile{q: 0.05}(twenty) =={rel: 1e-14} 1.35
    assert quantile{q: 0.95}(twenty) =={rel: 1e-14} 19.65

    assert not_a_number(quantile{q: 0.5}(none))
    assert not_a_number(quantile{q: 0.5}([1.0, nan, 3.0]))
    assert not_a_number(quantile{q: 0.0}([nan, 1.0]))
    assert quantile{q: 1.0}([1.0, infinity]) == infinity
    assert quantile{q: 0.0}([1.0, infinity]) == 1.0
    assert quantile{q: 0.5}([1.0, infinity]) == infinity
    assert quantile{q: 0.5}([-infinity, 1.0, infinity]) == 1.0
    assert not_a_number(quantile{q: 0.5}([-infinity, infinity]))
    assert quantile{q: 0.5}([-1.5e308, 1.5e308]) == 0.0
    # (7q - 2)/3 = 9/32 advances 9t + 9 from -(9t + 8). Reflection negates it.
    let t = 2251799813685248.0
    assert quantile{q: 0.40625}([-(9.0 * t + 8.0), 23.0 * t + 24.0]) == 1.0
    assert quantile{q: 0.59375}([-(23.0 * t + 24.0), 9.0 * t + 8.0]) == -1.0
    # Scaling both members by 2^960 scales the residual by the same amount.
    let large = 9.7453140114e288
    assert quantile{q: 0.40625}([-(9.0 * t + 8.0) * large, (23.0 * t + 24.0) * large]) == large
    # At q = 3/8 the share is 5/24, cancelling -5u exactly at either scale.
    let u = 4503599627370496.0
    assert quantile{q: 0.375}([-5.0 * u, 19.0 * u]) == 0.0
    assert quantile{q: 0.375}([-5.0 * u * large, 19.0 * u * large]) == 0.0
    assert quantile{q: 0.625}([-19.0 * u, 5.0 * u]) == 0.0
    # For v = 2^1019 the step 48v overflows, but (17/48) * 48v cancels -17v.
    let v = 5.617791046444737e306
    assert quantile{q: 0.4375}([-17.0 * v, 31.0 * v]) == 0.0
    assert quantile{q: 0.5625}([-31.0 * v, 17.0 * v]) == 0.0
    # The midpoint preserves the residual lost when rounding the distance.
    assert quantile{q: 0.5}([-1.0, 1.0000000000000002]) == 1.1102230246251565e-16
    # The exact midpoint is half a minimum subnormal and rounds to zero.
    assert quantile{q: 0.5}([-2.2250738585072024e-308, 2.225073858507202e-308]) == 0.0

    # Adjacent shares straddle the definition 8 clamp at 2 / 43.
    let first_finite = [
        0.0, infinity, infinity, infinity, infinity, infinity, infinity,
        infinity, infinity, infinity, infinity, infinity, infinity, infinity,
    ]
    assert quantile{q: 0.046511627906976744}(first_finite) == 0.0
    assert quantile{q: 0.04651162790697675}(first_finite) == infinity

    # Adjacent shares straddle the definition 8 clamp at 11 / 13.
    let last_finite = [-infinity, -infinity, -infinity, 0.0]
    assert quantile{q: 0.8461538461538461}(last_finite) == -infinity
    assert quantile{q: 0.8461538461538463}(last_finite) == 0.0
    # The place is 2^-53 / 3 before the last member.
    assert quantile{q: 0.8461538461538461}([-1e300, -1e300, -1e300, 0.0]) =={rel: 1e-15} -3.700743415417189e283
    # One step lower the place is 14 * 2^-53 / 3 before it.
    assert quantile{q: 0.846153846153846}([-1.0, -1.0, -1.0, 0.0]) =={rel: 1e-15} -5.181040781584064e-16
    # The place is just below the third of six members, at 8 / 19.
    assert quantile{q: 0.42105263157894735}([-infinity, -infinity, 0.0, 0.0, 0.0, 0.0]) == -infinity

    assert raises("std.collection.quantile_range") { quantile{q: 1.5}([1.0, 2.0]) }
    assert raises("std.collection.quantile_range") { quantile{q: -0.1}([1.0, 2.0]) }
    assert raises("std.collection.quantile_range") { quantile{q: nan}([1.0, 2.0]) }
    assert raises("std.collection.quantile_range") { quantile{q: 2.0}(none) }

    let triple: list<f64, 3> = [9.0, 1.0, 5.0]
    assert quantile{q: 0.5}(triple) == 5.0
    let held: dict<str, f64> = {"a": 4.0, "b": 1.0, "c": 3.0, "d": 2.0}
    assert quantile{q: 0.5}(held) == 2.5
}

/**
Quantiles are monotone and bounded, scale with the members, and mirror on negation.

Rules:
    STDCOLLECTION-33, STDCOLLECTION-34

Status:
    proposed
*/
test properties {
    let plain = [1.0, 2.5, -3.0, 8.0, 0.5, 2.5, 7.0]
    let doubled = [2.0, 5.0, -6.0, 16.0, 1.0, 5.0, 14.0]
    var before = quantile{q: 0.0}(plain)
    assert before == -3.0
    for step in 1..<21 {
        let found = quantile{q: convert<f64>(step) / 20.0}(plain)
        assert found >= before && found <= 8.0
        before = found
    }
    assert before == 8.0
    assert quantile{q: 0.3}(doubled) == 2.0 * quantile{q: 0.3}(plain)
    assert quantile{q: 0.25}([-1.0, -2.0, -3.0, -4.0]) =={rel: 1e-15} -quantile{q: 0.75}([1.0, 2.0, 3.0, 4.0])
}

/**
Lifted calls read a full window, a dictionary's values, or a valid fixed list.
An invalid share fails when the collection is first available.

Rules:
    STDCOLLECTION-33, STDCOLLECTION-35

Status:
    proposed
*/
test lifted {
    # The first full window has a median of 12 and a mean of 209.2.
    assert eval rolling_median(value: [10.0, 11.0, 1000.0, 12.0, 13.0, 14.0]) == [_, _, _, _, 12.0, 13.0]
    assert eval cross_median(prices: [{"a": 1.0, "b": 3.0}, delta<dict<str, f64>>(updated: {"c": 8.0})]) == [2.0, 3.0]
    assert eval middle_leg(a: [1.0, _, 9.0], b: [_, 5.0, _], c: [_, 3.0, _]) == [_, 3.0, 5.0]
    assert eval out_of_range(value: [1.0, 2.0, 3.0, 4.0]) == [_, _, _, _]
    assert raises("std.collection.quantile_range") { eval out_of_range(value: [1.0, 2.0, 3.0, 4.0, 5.0]) }
}

fn numpy_low(value: f64) -> f64 => quantile{q: 0.25, median_unbiased: false}(last5(value))

/**
The compatibility option uses definition 7 for every candidate and on a window.

Rules:
    STDCOLLECTION-34, STDCOLLECTION-36

Status:
    proposed
*/
test as_numpy_and_pandas {
    let four = [1.0, 2.0, 3.0, 4.0]
    let five = [1.0, 2.0, 3.0, 4.0, 5.0]
    let twenty = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 18.0, 19.0, 20.0]
    let infinity = 1.0 / 0.0
    assert quantile{q: 0.25, median_unbiased: false}(four) == 1.75
    assert quantile{q: 0.0, median_unbiased: false}([0.0, infinity]) == 0.0
    assert quantile{q: 1e-17, median_unbiased: false}([0.0, infinity]) == infinity
    assert quantile{q: 0.75, median_unbiased: false}(four) == 3.25
    assert quantile{q: 0.25, median_unbiased: false}(five) == 2.0
    assert quantile{q: 0.1, median_unbiased: false}(five) =={rel: 1e-15} 1.4
    assert quantile{q: 0.9, median_unbiased: false}(five) =={rel: 1e-15} 4.6
    assert quantile{q: 0.25, median_unbiased: false}([1.0, 3.0]) == 1.5
    assert quantile{q: 0.75, median_unbiased: false}([2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]) == 5.5
    assert quantile{q: 0.8, median_unbiased: false}([-3.0, 8.0, 0.5, 2.0, -1.0, 7.0, 4.0]) =={rel: 1e-15} 6.4
    assert quantile{q: 0.05, median_unbiased: false}(twenty) =={rel: 1e-14} 1.95
    assert quantile{q: 0.95, median_unbiased: false}(twenty) =={rel: 1e-14} 19.05
    assert quantile{q: 0.05, median_unbiased: true}(twenty) == quantile{q: 0.05}(twenty)
    assert quantile{q: 0.5, median_unbiased: false}(four) == quantile{q: 0.5}(four)
    assert quantile{q: 0.0, median_unbiased: false}(four) == 1.0
    assert quantile{q: 1.0, median_unbiased: false}(four) == 4.0
    let triple: list<f64, 3> = [9.0, 1.0, 5.0]
    assert quantile{q: 0.25, median_unbiased: false}(triple) == 3.0
    let held: dict<str, f64> = {"a": 4.0, "b": 1.0, "c": 3.0, "d": 2.0}
    assert quantile{q: 0.25, median_unbiased: false}(held) == 1.75
    assert eval numpy_low(value: [1.0, 2.0, 3.0, 4.0, 5.0]) == [_, _, _, _, 2.0]
}

=== tests/collection_rank.hgl
module std_tests.collection_rank

use std.collection::{rank}
use std.math::{is_nan}

fn last4(value: f64) -> rolling_window<f64, 4> { when { return value } }

fn cross(scores: dict<str, f64>) -> dict<str, f64> => rank(scores)
fn legs(a: f64, b: f64, c: f64) -> list<f64, 3> => rank([a, b, c])

/** The use case: where the newest value stands among the last four, 1 the least and 4 the greatest. */
fn newest_place(value: f64) -> f64 => rank(last4(value))[3]

/**
Ranks stay at each member's position or key, average ties, order infinities, and
are all NaN when any member is NaN. An empty collection stays empty.

Rules:
    STDCOLLECTION-31, STDCOLLECTION-32

Status:
    proposed
*/
test ranks_of_members {
    let nan = 0.0 / 0.0
    let infinity = 1.0 / 0.0
    let none: list<f64> = []

    # STDCOLLECTION-31: 1 for the least, in the members' own order
    assert rank([3.0, 1.0, 2.0]) == [3.0, 1.0, 2.0]
    assert rank([5.0]) == [1.0]
    assert rank(none) == none
    # equal members share the mean of the ranks they cover
    assert rank([1.0, 2.0, 2.0, 3.0]) == [1.0, 2.5, 2.5, 4.0]
    assert rank([10.0, 20.0, 10.0, 30.0, 10.0]) == [2.0, 4.0, 2.0, 5.0, 2.0]
    assert rank([2.0, 2.0, 2.0]) == [2.0, 2.0, 2.0]
    assert rank([0.02, -0.01, 0.02, 0.05, -0.03]) == [3.5, 2.0, 3.5, 5.0, 1.0]
    # an infinity is a member as any other
    assert rank([infinity, 1.0, -infinity, 1.0]) == [4.0, 2.5, 1.0, 2.5]

    # STDCOLLECTION-32: with a NaN no member has a rank
    let unplaced = rank([2.0, nan, 1.0])
    assert len(unplaced) == 3
    assert is_nan(unplaced[0]) && is_nan(unplaced[1]) && is_nan(unplaced[2])

    # a fixed list keeps its size, and a dictionary its keys
    let triple: list<f64, 3> = [3.0, 1.0, 2.0]
    let placed: list<f64, 3> = [3.0, 1.0, 2.0]
    assert rank(triple) == placed
    let held: dict<str, f64> = {"a": 0.5, "b": -1.0, "c": 0.5, "d": 2.0}
    let wanted: dict<str, f64> = {"a": 2.5, "b": 1.0, "c": 2.5, "d": 4.0}
    assert rank(held) == wanted
    let empty: dict<str, f64> = {:}
    assert rank(empty) == empty
}

/**
Ranks have the prescribed sum and stay the same under positive scaling and re-ranking.

Rules:
    STDCOLLECTION-31

Status:
    proposed
*/
test properties {
    # What holds for any numbers without a NaN, shown on a fixed list (STDCOLLECTION-31)
    let plain = [1.0, 2.5, -3.0, 8.0, 2.5, 0.5]
    let doubled = [2.0, 5.0, -6.0, 16.0, 5.0, 1.0]
    let found = rank(plain)
    # the ranks of n members add up to n (n + 1) / 2, ties or not
    var total = 0.0
    for place in found { total += place }
    assert total == 21.0
    # a change that keeps the order keeps the ranks; the ranks of ranks are the ranks
    assert rank(doubled) == found
    assert rank(found) == found
}

/**
Ranks follow the held dictionary entries, wait for all positions of a fixed list,
and show where the newest value stands in a four-member rolling window.

Rules:
    STD-19, STD-37, STDCOLLECTION-21, STDCOLLECTION-31

Status:
    proposed
*/
test lifted {
    # STDCOLLECTION-31: a dictionary of instruments, an entry that leaves included
    assert eval cross(scores: [
        {"a": 1.0, "b": 3.0},
        delta<dict<str, f64>>(updated: {"c": 2.0}),
        delta<dict<str, f64>>(removed: {"a",}),
    ]) == [{"a": 1.0, "b": 2.0}, {"a": 1.0, "b": 3.0, "c": 2.0}, {"b": 2.0, "c": 1.0}]
    # [a, b, c] waits for all three
    assert eval legs(a: [1.0, _, 5.0], b: [_, 2.0, _], c: [_, 3.0, _]) == [_, [1.0, 2.0, 3.0], [3.0, 1.0, 2.0]]
    # the use case: windows 1 2 3 4, then 2 3 4 0, then 3 4 0 3
    assert eval newest_place(value: [1.0, 2.0, 3.0, 4.0, 0.0, 3.0]) == [_, _, _, 4.0, 1.0, 2.5]
}

=== tests/collection_statistics.hgl
module std_tests.collection_statistics

use std.collection::{covariance, max, mean, min, variance}

use std.math::{is_nan}

fn last3(value: f64) -> rolling_window<f64, 3> { when { return value } }

fn rolling_mean3(value: f64) -> f64 => mean(last3(value))
fn rolling_max3(value: f64) -> f64 => max(last3(value))
fn greater(a: f64, b: f64) -> f64 => max([a, b])
fn cross_mean(prices: dict<str, f64>) -> f64 => mean(prices)
fn list_mean_is_nan(values: list<f64>) -> bool {
    return is_nan(mean(values))
}

/** The beta of an asset to the market over the last three bars. */
fn beta3(asset: f64, market: f64) -> f64 => covariance(last3(asset), last3(market)) / variance(last3(market))

/**
Checks the five statistics on lists and dictionaries, including their edge cases.

Rules:
    STDCOLLECTION-21, STDCOLLECTION-22, STDCOLLECTION-23, STDCOLLECTION-24,
    STDCOLLECTION-25, STDCOLLECTION-26
*/
test members {
    let nan = 0.0 / 0.0
    let infinity = 1.0 / 0.0
    let none: list<f64> = []

    assert mean([1.0, 2.0, 6.0]) == 3.0
    assert mean([0.1, 0.1, 0.1]) == 0.1
    assert mean([1e9 + 4.0, 1e9 + 7.0, 1e9 + 13.0, 1e9 + 16.0]) == 1e9 + 10.0
    assert mean([1.0, nan]) != mean([1.0, nan])
    assert mean(none) != mean(none)
    assert mean([infinity, 1.0]) == infinity
    assert mean([infinity, infinity]) == infinity
    assert mean([1.0, infinity]) == infinity
    assert mean([infinity, -infinity]) != mean([infinity, -infinity])

    assert variance([2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]) =={rel: 1e-15} 4.571428571428571
    assert variance{ddof: 0}([2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]) == 4.0
    assert variance([1.0, 2.0, 6.0]) == 7.0
    assert variance([0.1, 0.1, 0.1]) == 0.0
    assert variance([1e9 + 4.0, 1e9 + 7.0, 1e9 + 13.0, 1e9 + 16.0]) == 30.0
    assert variance([5.0]) != variance([5.0])
    assert variance{ddof: 0}([5.0]) == 0.0
    assert variance(none) != variance(none)
    assert variance([1.0, nan, 3.0]) != variance([1.0, nan, 3.0])

    assert covariance([1.0, 2.0, 3.0, 4.0], [2.0, 4.0, 6.0, 9.0]) =={rel: 1e-15} 3.8333333333333335
    assert covariance{ddof: 0}([1.0, 2.0, 3.0, 4.0], [2.0, 4.0, 6.0, 9.0]) == 2.875
    assert covariance([1.0, 2.0, 6.0], [1.0, 2.0, 6.0]) == 7.0
    assert covariance([1.0, 2.0, 3.0], [5.0, 5.0, 5.0]) == 0.0
    assert covariance([1.0], [2.0]) != covariance([1.0], [2.0])
    assert raises("std.collection.length") { covariance([1.0, 2.0], [1.0]) }

    assert max([1.0, 3.0, 2.0]) == 3.0
    assert min([1.0, 3.0, 2.0]) == 1.0
    assert max([1.0, nan, 2.0]) != max([1.0, nan, 2.0])
    assert min([nan, 1.0]) != min([nan, 1.0])
    assert max(none) != max(none)
    assert max([1.0, infinity]) == infinity

    let held: dict<str, f64> = {"a": 1.0, "b": 3.0}
    assert mean(held) == 2.0
    assert max(held) == 3.0
    assert min(held) == 1.0
    assert variance(held) == 2.0
}

/**
Checks readiness and values for window, fixed-list and dictionary connections,
including the rolling beta calculation.

Rules:
    STDCOLLECTION-21
*/
test lifted {
    assert eval rolling_mean3(value: [1.0, 2.0, 6.0, 4.0]) == [_, _, 3.0, 4.0]
    assert eval rolling_max3(value: [1.0, 5.0, 2.0, 3.0, 1.0]) == [_, _, 5.0, 5.0, 3.0]
    assert eval greater(a: [1.0, _, 5.0], b: [_, 2.0, _]) == [_, 2.0, 5.0]
    assert eval cross_mean(prices: [{"a": 1.0, "b": 3.0}, delta<dict<str, f64>>(updated: {"a": 5.0})]) == [2.0, 4.0]
    assert eval beta3(asset: [1.0, 2.0, 3.0, 5.0], market: [2.0, 4.0, 6.0, 10.0]) == [_, _, 0.5, 0.5]
}

/**
A valid dynamic list is read before every position has a value. Its mean is
NaN until the gap is filled.

Rules:
    STDCOLLECTION-21, STDCOLLECTION-22
*/
test dynamic_list_with_a_gap {
    assert eval list_mean_is_nan(values: [
        delta<list<f64>>(updated: {0: 1.0}),
        delta<list<f64>>(updated: {2: 3.0}),
        delta<list<f64>>(updated: {1: 2.0}),
    ]) == [false, true, false]
}

/**
Checks bounds, translation, scaling and covariance with the same list.

Rules:
    STDCOLLECTION-22, STDCOLLECTION-23, STDCOLLECTION-24, STDCOLLECTION-25,
    STDCOLLECTION-26
*/
test properties {
    let plain = [1.0, 2.5, -3.0, 8.0, 0.5]
    let moved = [1025.0, 1026.5, 1021.0, 1032.0, 1024.5]
    let doubled = [2.0, 5.0, -6.0, 16.0, 1.0]
    assert min(plain) <= mean(plain) && mean(plain) <= max(plain)
    assert variance(plain) >= 0.0
    assert covariance(plain, plain) == variance(plain)
    assert mean(moved) =={rel: 1e-12} mean(plain) + 1024.0
    assert variance(moved) =={rel: 1e-12} variance(plain)
    assert mean(doubled) == 2.0 * mean(plain)
    assert variance(doubled) == 4.0 * variance(plain)
    assert covariance(plain, doubled) == 2.0 * variance(plain)
}

/**
Checks cancellation and overflow in intermediate values before the final division.

Rules:
    STD-40, STDCOLLECTION-26
*/
test numerical_range {
    # Both opposite pairs cancel, leaving one unit among five members.
    assert mean([1e40, 1e20, 1.0, -1e20, -1e40]) == 0.2
    assert mean([-1e308, 1e308]) == 0.0
    assert mean([1e16, 1.0, -1e16]) =={rel: 1e-15} 0.3333333333333333
    assert variance{ddof: 0}([-1e154, 1e154]) =={rel: 1e-15} 1e308
    assert covariance{ddof: 0}([-1e154, 1e154], [1e154, -1e154]) =={rel: 1e-15} -1e308
    assert mean([1e308, 1e308, -1e308, -1e308, 1e-20]) =={rel: 1e-15} 2e-21
    assert covariance([1e16, 1.0, -1e16, -1.0], [1.0, 1.0, 1.0, -3.0]) =={rel: 1e-15} 1.3333333333333333

    let smallest_normal = 2.2250738585072014e-308
    let smallest = smallest_normal / 4503599627370496.0
    # The three remaining units divided by five round to one unit.
    assert mean([1.0, smallest, -1.0, smallest, smallest]) == smallest
    assert mean([1e308, 1e308, -1e308, -1e308, smallest, smallest, smallest, smallest, smallest]) == smallest
    # Halving the positive boundary term rounds it up to smallest_normal.
    let boundary = 2.0 * smallest_normal
    assert mean([
        1e308, 1e308, -1e308, -1e308, boundary - smallest, -boundary,
        smallest, smallest, smallest, smallest, smallest, smallest, smallest,
    ]) == 0.0
    assert variance([-1.5e-162, 1.5e-162]) == smallest
    assert covariance([-1.5e-162, 1.5e-162], [-1.5e-162, 1.5e-162]) == smallest
    assert covariance([-1.5e-162, 1.5e-162], [1.5e-162, -1.5e-162]) == -smallest
    assert covariance{ddof: 0}([-1e308, -1e308, 1.7e308], [0.0, 0.0, smallest]) =={rel: 1e-15} 2.964393875047479e-16
}

/**
Checks covariance where the products cancel except for the bits that rounding drops.

Rules:
    STD-40, STDCOLLECTION-24, STDCOLLECTION-26
*/
test covariance_of_cancelling_products {
    # Each a * b is 1 - 2^-54, so the products add up to -2^-53.
    let bit = 7.450580596923828e-9
    let residue = 1.1102230246251565e-16
    let a = 1.0 + bit
    let b = 1.0 - bit
    assert covariance([a, 1.0, -a, -1.0], [b, -1.0, -b, 1.0]) == -residue / 3.0

    # Scale one list by 2^1000 and the other by 2^100, so that the products overflow.
    let large = 1.0715086071862673e301
    let small = 1.2676506002282294e30
    let left = [a * large, large, -a * large, -large]
    let right = [b * small, -small, -b * small, small]
    assert covariance([large, -large], [small, -small]) == 1.0 / 0.0
    assert covariance(left, right) == -residue / 3.0 * large * small

    # Tiny products remain after products of ordinary size cancel.
    let mixed = [1.0, 1.0, -1.0, -1.0, 1e-160, -1e-160]
    let other = [1.0, -1.0, 1.0, -1.0, 3e-160, -3e-160]
    assert covariance{ddof: 0}(mixed, other) == 1e-320

    # A tiny contribution, 2^-120, sits between product residuals that cancel.
    let t = 8.673617379884035e-19
    assert covariance{ddof: 0}([a, -a, t, -t, a, -a], [b, -b, t, -t, -b, b]) =={rel: 1e-15} t * t / 3.0

    # The exact results lie just above, on and just below half the smallest
    # subnormal, and on one and a half of it.
    let smallest = 5e-324
    let above = [2.222758749485078e-162, -2.222758749485078e-162]
    assert covariance{ddof: 0}(above, [1.1113793747425386e-162, -1.1113793747425386e-162]) == smallest
    assert covariance{ddof: 0}(above, [-1.1113793747425386e-162, 1.1113793747425386e-162]) == -smallest
    let power = [2.2227587494850775e-162, -2.2227587494850775e-162]
    assert covariance{ddof: 0}(power, [1.1113793747425387e-162, -1.1113793747425387e-162]) == 0.0
    assert covariance{ddof: 0}(power, [1.1113793747425386e-162, -1.1113793747425386e-162]) == 0.0
    assert covariance{ddof: 0}(power, [3.334138124227616e-162, -3.334138124227616e-162]) == 2.0 * smallest
    # A quarter of the smallest subnormal rounds to a zero that keeps its sign.
    let half = [1.1113793747425387e-162, -1.1113793747425387e-162]
    let opposite = [-1.1113793747425387e-162, 1.1113793747425387e-162]
    assert covariance{ddof: 0}(half, opposite) == 0.0
    assert 1.0 / covariance{ddof: 0}(half, opposite) == -1.0 / 0.0
    assert 1.0 / covariance{ddof: 0}(half, half) == 1.0 / 0.0
    # The same just above the midpoint, from a large and a tiny list.
    let larger = [8.673617379884037e-19, -8.673617379884037e-19]
    let tiny = [2.8480945388892175e-306, -2.8480945388892175e-306]
    assert covariance{ddof: 0}(larger, tiny) == smallest

    # Large members paired with zeros take no part in the result.
    let wide = [1e308, -1e308, 0.0, 0.0, 1e-200, -1e-200]
    let apart = [0.0, 0.0, 1e150, -1e150, 1e-100, -1e-100]
    assert covariance{ddof: 0}(wide, apart) =={rel: 1e-15} 3.3333333333333333e-301
}

/**
Checks empty inputs with a negative adjustment and non-finite members.

Rules:
    STDCOLLECTION-23, STDCOLLECTION-24
*/
test invalid_moments {
    let none: list<f64> = []
    let infinity = 1.0 / 0.0
    assert variance{ddof: -1}(none) != variance{ddof: -1}(none)
    assert covariance{ddof: -1}(none, none) != covariance{ddof: -1}(none, none)
    assert variance([1.0, infinity]) != variance([1.0, infinity])
    assert covariance([1.0, 2.0], [1.0, infinity]) != covariance([1.0, 2.0], [1.0, infinity])
}

=== tests/file.hgl
module std_tests.file

use std.file::{file_input, file_lines, file_service}

# STDFILE-13: an adaptor of HGL stands in for the native reader. What it gives
# reaches the channel's call one smallest step later (CSVC-12).
fn written(const lines: list<result<str?, error>>) -> result<str?, error> {
    for line in lines { yield 1ms: line }
}

adaptor scripted{lines: list<result<str?, error>>} serves file_input {
    file_input = written(lines)
}

fn read() -> result<str?, error> => file_lines()

/** The text of each line. Silent at the end of the file and on a failure. */
fn text_of(line: result<str?, error>) -> str {
    when is_ok(line) && line.value != null { return line.value }
}

fn texts() -> str => text_of(file_lines())

fn code_of(line: result<str?, error>) -> str? {
    when is_err(line) { return line.error.code }
}

fn codes() -> str? => code_of(file_lines())

/**
Each line ticks, one equal to the line before and a blank one too.

Status:
    proposed

Rules:
    STDFILE-1, STDFILE-2, STDFILE-13
*/
test each_line_ticks_an_equal_one_too {
    bind file_service
    bind scripted{lines: [ok("a"), ok("a"), ok(""), ok("b"), ok(null)]}
    assert eval texts() == [1.001ms: "a", 2.001ms: "a", 3.001ms: "", 4.001ms: "b"]
}

/**
The end of the file is an `ok(null)` after the last line.

Status:
    proposed

Rules:
    STDFILE-3, STDFILE-13
*/
test the_end_is_a_null {
    bind file_service
    bind scripted{lines: [ok("a"), ok(null)]}
    assert eval read() == [1.001ms: ok("a"), 2.001ms: ok(null)]
}

/**
A failure is an `err` whose code a program can read.

Status:
    proposed

Rules:
    STDFILE-8, STDFILE-13
*/
test a_failure_has_a_code {
    bind file_service
    bind scripted{lines: [ok("a"), err(error(code: "std.file.encoding", message: "line 2 is not UTF-8"))]}
    assert eval codes() == [2.001ms: "std.file.encoding"]
}

=== tests/file_live.hgl
module std_tests.file_live

use std.file::{file_input, file_lines, file_reader, file_service}

# The real reader, in real time: `hgl test --target hgraph --integration-only`.
# `length` ends each run and decides nothing: a run cannot end itself yet
# (hgl_core#400). A file that changes while it is followed is in
# tests/native/hgraph/std/file_reader_test.cpp: HGL cannot append to a file.

/** One word for each publication, so that a trace is easy to compare. */
fn word(line: result<str?, error>) -> str {
    when {
        if is_err(line) {
            let code = line.error.code
            return if code == null { "no code" } else { code }
        }
        let text = line.value
        return if text == null { "END" } else { "[" + text + "]" }
    }
}

const fn words(seen: list<tuple<datetime, str>>) -> list<str> => [for cell in seen: cell[1]]

fn first() -> str => word(file_lines())
fn second() -> str => word(file_lines{path: "second"}())

# Only the adaptor calling file_input can see its status and error.
struct Reading {
    status: channel_status
    failure: error
    line: result<str?, error>
}

feed reading() -> Reading

fn retry_once(failure: error) -> bool {
    state retried: bool = false
    when modified(failure) {
        if !retried {
            retried = true
            return true
        }
    }
}

adaptor watching serves reading {
    let line = file_input{reset: retry_once(file_input.error)}()
    reading = Reading(status: file_input.status, failure: file_input.error, line: line)
}

fn observe() -> Reading => reading()

struct Report {
    statuses: list<channel_status>
    failures: list<error>
    lines: list<result<str?, error>>
    paired: bool
}

# Settings and arrivals have no ordering between them (CSVC-13). Only the
# channel error must tick in the same cycle as its failed status (SVC-33).
const fn report(seen: list<tuple<datetime, delta<Reading>>>) -> Report {
    var statuses: list<channel_status> = []
    var failures: list<error> = []
    var lines: list<result<str?, error>> = []
    var paired = true
    for cell in seen {
        let status = cell[1].status
        let failure = cell[1].failure
        let line = cell[1].line
        let failed = status != null && status == channel_status.failed
        if failed != (failure != null) { paired = false }
        if status != null { append(statuses, status) }
        if failure != null { append(failures, failure) }
        if line != null { append(lines, line) }
    }
    return Report(statuses: statuses, failures: failures, lines: lines, paired: paired)
}

/**
The reader waits for a missing followed file without giving a line.

Status:
    proposed

Rules:
    STDFILE-7, STDFILE-12
*/
integration_test following_a_missing_file_is_connecting {
    bind watching
    bind file_reader{file_name: "tests/data/absent.txt", follow: true}
    let seen = report(run{length: 5s} observe())
    let expected: list<channel_status> = [.not_connected, .connecting]
    assert seen.statuses == expected
    assert len(seen.lines) == 0
    assert len(seen.failures) == 0
}

/**
The reader opens the file, gives its end and disconnects.

Status:
    proposed

Rules:
    STDFILE-12
*/
integration_test an_open_file_connects_and_its_end_disconnects {
    bind watching
    bind file_reader{file_name: "tests/data/empty.txt"}
    let seen = report(run{length: 5s} observe())
    let expected: list<channel_status> = [.not_connected, .connected, .not_connected]
    let lines: list<result<str?, error>> = [ok(null)]
    assert seen.statuses == expected
    assert seen.lines == lines
    assert len(seen.failures) == 0
}

/**
The channel and the result carry the same open error. Only a terminal
failure lets the one reset start the reader again (CSVC-40).

Status:
    proposed

Rules:
    STDFILE-8, STDFILE-12
*/
integration_test an_open_failure_ends_the_reader_until_reset {
    bind watching
    bind file_reader{file_name: "tests/data/absent.txt"}
    let seen = report(run{length: 5s} observe())
    let expected: list<channel_status> = [.not_connected, .failed, .failed]
    assert seen.statuses == expected
    assert seen.paired
    assert len(seen.failures) == 2
    assert seen.failures[0].code == "std.file.open"
    assert seen.failures[1].code == "std.file.open"
    let lines: list<result<str?, error>> = [err(seen.failures[0]), err(seen.failures[1])]
    assert seen.lines == lines
}

/**
Each line in order, a CR before its LF removed, the text after the last LF as
a last line, and then the end.

Status:
    proposed

Rules:
    STDFILE-1, STDFILE-2, STDFILE-3
*/
integration_test a_file_is_read_to_its_end {
    bind file_service
    bind file_reader{file_name: "tests/data/lines.txt"}
    assert words(run{length: 5s} first()) == ["[a]", "[a]", "[]", "[b]", "END"]
}

/**
An empty file has no line, and its end is given.

Status:
    proposed

Rules:
    STDFILE-3
*/
integration_test an_empty_file_is_its_end_alone {
    bind file_service
    bind file_reader{file_name: "tests/data/empty.txt"}
    assert words(run{length: 5s} first()) == ["END"]
}

/**
Without `follow`, a name that no file has is a failure.

Status:
    proposed

Rules:
    STDFILE-7, STDFILE-8
*/
integration_test a_missing_file_is_one_failure {
    bind file_service
    bind file_reader{file_name: "tests/data/absent.txt"}
    assert words(run{length: 5s} first()) == ["std.file.open"]
}

/**
A line that is not UTF-8 is a failure after the lines before it, and no line
after it is given.

Status:
    proposed

Rules:
    STDFILE-8
*/
integration_test a_bad_line_ends_the_feed {
    bind file_service
    bind file_reader{file_name: "tests/data/not_utf8.txt"}
    assert words(run{length: 5s} first()) == ["[ok]", "std.file.encoding"]
}

/**
A line longer than `max_line_length` is a failure.

Status:
    proposed

Rules:
    STDFILE-8
*/
integration_test a_long_line_ends_the_feed {
    bind file_service
    bind file_reader{file_name: "tests/data/lines.txt", max_line_length: 0}
    assert words(run{length: 5s} first()) == ["std.file.line_length"]
}

/**
A negative line limit allows a blank line, then fails on a nonempty line.

Status:
    proposed

Rules:
    STDFILE-8
*/
integration_test a_negative_line_limit_counts_as_zero {
    bind file_service
    bind file_reader{file_name: "tests/data/blank_then_text.txt", max_line_length: -1}
    assert words(run{length: 5s} first()) == ["[]", "std.file.line_length"]
}

/**
Following, the text after the last LF waits for its LF, and no end is given.

Status:
    proposed

Rules:
    STDFILE-4
*/
integration_test following_gives_no_end_and_keeps_the_unfinished_line {
    bind file_service
    bind file_reader{file_name: "tests/data/lines.txt", follow: true}
    assert words(run{length: 5s} first()) == ["[a]", "[a]", "[]"]
}

/**
A second file is read by its path, and with room for one waiting line the
reader waits and drops none.

Status:
    proposed

Rules:
    STDFILE-10, STDFILE-11
*/
integration_test a_second_file_has_a_path_and_a_full_queue_loses_nothing {
    bind file_service
    bind file_reader{file_name: "tests/data/empty.txt"}
    bind file_service at "second"
    bind{max_pending: 1} file_reader{file_name: "tests/data/lines.txt"} at "second"
    assert words(run{length: 5s} second()) == ["[a]", "[a]", "[]", "[b]", "END"]
}

=== tests/math.hgl
module std_tests.math

use std.math::{clip, exp, is_nan, ln, log, normal_cdf}
use std.math as module_math

fn clipped(value: i64, const low: i64, const high: i64) -> i64 => clip(value, low, high)

fn clipped_real(value: f64) -> f64 => clip(value, 0.0, 10.0)

fn clipped_below(value: i64, high: i64) -> i64 => clip(value, 0, high)

# The limits come through parameters, so the guard is checked as the program
# runs and not where the call is compiled (FN-20).
const fn clip_whole(value: i64, low: i64, high: i64) -> i64 => clip(value, low, high)

const fn clip_real(value: f64, low: f64, high: f64) -> f64 => clip(value, low, high)

# Rejection case, STDMATH-3: the three arguments have one type.
const fn clip_mixed(value: f64, low: i64) -> f64 {
    # expect-error(type, "type.mismatch")
    return clip(value, low, 10.0)
}

# Rejection case, STDMATH-3: the type is `i64` or `f64`.
const fn clip_text(value: str) -> str {
    # expect-error(constraint, "requires.unmet")
    return clip(value, "a", "b")
}

fn raised(value: f64) -> f64 => exp(value)

fn raised_whole(value: i64) -> f64 => exp(value)

fn logged(value: f64) -> f64 => ln(value)

fn logged_whole(value: i64) -> f64 => ln(value)

fn log_ten(value: f64) -> f64 => log{base: 10}(value)

fn log_two_whole(value: i64) -> f64 => log{base: 2}(value)

fn log_to_moving_base(value: f64, base: f64) -> f64 => ln(value) / ln(base)

# The base comes through a setting, so the guard is checked as the program runs
# and not where the call is compiled (FN-20).
const fn log_real{base: f64}(value: f64) -> f64 => log{base: base}(value)

const fn log_whole{base: f64}(value: i64) -> f64 => log{base: base}(value)

# Rejection case, STDMATH-10: every call gives the base.
const fn log_without_base(value: f64) -> f64 {
    # expect-error(type, "argument.missing")
    return log(value)
}

# Rejection case, STDMATH-15: the base is fixed where the graph is built.
fn log_by_base(value: f64, base: f64) -> f64 {
    # expect-error(phase, "connection.as_constant")
    return log{base: base}(value)
}

# A type of this module, with a candidate of its own (STDMATH-22).
struct Ratio {
    over: f64
    under: f64
}

impl const fn log{base: f64}(value: Ratio) -> f64
    => log{base: base}(value.over) - log{base: base}(value.under)

fn scored(value: f64) -> f64 => normal_cdf{mean: 100.0, standard_deviation: 15.0}(value)

fn scored_against(value: f64, mean: f64, deviation: f64) -> f64 => normal_cdf((value - mean) / deviation)

# The deviation comes through a setting, so the guard is checked as the program
# runs and not where the call is compiled (FN-20).
const fn share_below{standard_deviation: f64}(value: f64) -> f64
    => normal_cdf{standard_deviation: standard_deviation}(value)

# Rejection cases, STDMATH-19: the settings are fixed where the graph is built.
fn scored_by_mean(value: f64, mean: f64) -> f64 {
    # expect-error(phase, "connection.as_constant")
    return normal_cdf{mean: mean}(value)
}

fn scored_by_deviation(value: f64, deviation: f64) -> f64 {
    # expect-error(phase, "connection.as_constant")
    return normal_cdf{standard_deviation: deviation}(value)
}

# Rejection cases: the natives are private to `std.math`.
const fn exp_unchecked(value: f64) -> f64 {
    # expect-error(module, "import.private")
    return module_math::exp_f64(value)
}

const fn ln_unchecked(value: f64) -> f64 {
    # expect-error(module, "import.private")
    return module_math::ln_f64(value)
}

const fn log_unchecked(value: f64) -> f64 {
    # expect-error(module, "import.private")
    return module_math::log_f64(value, 1.0)
}

const fn normal_cdf_unchecked(value: f64) -> f64 {
    # expect-error(module, "import.private")
    return module_math::standard_normal_cdf(value)
}

/**
A value below the low limit gives that limit, one above the high limit gives
that one, and a value between them or on one gives itself, for an `i64` and an
`f64`.

Rules:
    STDMATH-2, STDMATH-7

Status:
    proposed
*/
test clip_keeps_a_value_between_its_limits {
    assert clip(-1, 0, 10) == 0
    assert clip(0, 0, 10) == 0
    assert clip(7, 0, 10) == 7
    assert clip(10, 0, 10) == 10
    assert clip(11, 0, 10) == 10
    assert clip(-0.5, 0.0, 10.0) == 0.0
    assert clip(0.0, 0.0, 10.0) == 0.0
    assert clip(7.5, 0.0, 10.0) == 7.5
    assert clip(10.0, 0.0, 10.0) == 10.0
    assert clip(12.0, 0.0, 10.0) == 10.0
}

/**
Equal limits are admitted, and give their one value.

Rules:
    STDMATH-2

Status:
    proposed
*/
test clip_takes_equal_limits {
    assert clip(1, 5, 5) == 5
    assert clip(5, 5, 5) == 5
    assert clip(9, 5, 5) == 5
    assert clip(1.0, 2.5, 2.5) == 2.5
    assert clip(9.0, 2.5, 2.5) == 2.5
}

/**
A low limit above the high one fails, whatever the value.

Rules:
    STDMATH-4

Status:
    proposed
*/
test clip_fails_on_crossed_limits {
    assert raises("std.math.clip_range") { clip_whole(5, 10, 0) }
    assert raises("std.math.clip_range") { clip_real(5.0, 10.0, 0.0) }
}

/**
A limit that is NaN fails, the low one and the high one.

Rules:
    STDMATH-4

Status:
    proposed
*/
test clip_fails_on_a_nan_limit {
    let not_a_number: f64 = 0.0 / 0.0
    assert raises("std.math.clip_range") { clip_real(5.0, not_a_number, 10.0) }
    assert raises("std.math.clip_range") { clip_real(5.0, 0.0, not_a_number) }
}

/**
A NaN value gives NaN, which is the one value not equal to itself.

Rules:
    STDMATH-5

Status:
    proposed
*/
test clip_of_nan_is_nan {
    let kept = clip_real(0.0 / 0.0, 0.0, 10.0)
    assert is_nan(kept)
}

/**
On a connection `clip` writes at each tick of its value, an equal result
included, and is silent where the value is.

Rules:
    STDMATH-6

Status:
    proposed
*/
test clip_lifts_onto_a_connection {
    assert eval clipped(value: [12, 15, _, 3, 3, -1], low: 0, high: 10) == [10, 10, _, 3, 3, 0]
    assert eval clipped_real(value: [12.0, _, 2.5]) == [10.0, _, 2.5]
}

/**
A limit may be a connection. Nothing is written until it is valid, and a tick
of the limit alone writes the held value, kept to the new limit.

Rules:
    STDMATH-6

Status:
    proposed
*/
test clip_follows_a_limit_that_moves {
    assert eval clipped_below(value: [12, _, _, 4], high: [_, 10, 11, _]) == [_, 10, 11, 4]
}

/**
A limit that moves past the other fails at its tick.

Rules:
    STDMATH-4, STDMATH-6

Status:
    proposed
*/
test clip_fails_when_a_limit_crosses {
    assert raises("std.math.clip_range") {
        eval clipped_below(value: [5, _], high: [10, -1])
    }
}

/**
`exp` is e to a power and `ln` the natural logarithm, of an `f64` and of an
`i64`. The last digits are the platform's, so all but exact results are
compared with a tolerance.

Rules:
    STDMATH-8, STDMATH-20

Status:
    proposed
*/
test exp_and_ln_take_a_real_and_a_whole_number {
    assert exp(0.0) == 1.0
    assert exp(1.0) =={rel: 1e-12} 2.718281828459045
    assert exp(-1.0) =={rel: 1e-12} 0.36787944117144233
    assert exp(0) == 1.0
    assert exp(2) =={rel: 1e-12} 7.38905609893065
    assert ln(1.0) == 0.0
    assert ln(0.5) =={rel: 1e-12} -0.6931471805599453
    assert ln(1) == 0.0
    assert ln(10) =={rel: 1e-12} 2.302585092994046
    assert ln(exp(2.5)) =={rel: 1e-12} 2.5
}

/**
No argument fails: a result out of range is an infinity or zero, and one that
is no number is NaN, the one value not equal to itself.

Rules:
    STDMATH-9

Status:
    proposed
*/
test exp_and_ln_follow_ieee {
    let infinity: f64 = 1.0 / 0.0
    assert exp(1000.0) == infinity
    assert exp(1000) == infinity
    assert exp(-1000.0) == 0.0
    assert ln(0.0) == -infinity
    assert ln(0) == -infinity
    assert ln(infinity) == infinity
    let below_zero = ln(-1.0)
    assert is_nan(below_zero)
    let whole_below_zero = ln(-1)
    assert is_nan(whole_below_zero)
    let not_a_number = exp(0.0 / 0.0)
    assert is_nan(not_a_number)
}

/**
`log` is the logarithm to its base, of an `f64` and of an `i64`. A whole number
is the same base as its `f64`, and a base below 1 is one too.

Rules:
    STDMATH-10, STDMATH-11, STDMATH-20

Status:
    proposed
*/
test log_is_to_its_base {
    assert log{base: 10}(50.0) =={rel: 1e-12} 1.6989700043360187
    assert log{base: 10}(50) =={rel: 1e-12} 1.6989700043360187
    assert log{base: 10}(50.0) == log{base: 10.0}(50.0)
    assert log{base: 5}(125.0) =={rel: 1e-12} 3.0
    assert log{base: 5}(125) =={rel: 1e-12} 3.0
    assert log{base: 0.5}(8.0) =={rel: 1e-12} -3.0
    assert log{base: 5}(1.0) == 0.0
}

/**
Base 10 and base 2 are exact where the result is a whole number. A quotient of
natural logarithms gives less than 3 for the first.

Rules:
    STDMATH-14

Status:
    proposed
*/
test log_is_exact_to_base_ten_and_two {
    assert log{base: 10}(1000.0) == 3.0
    assert log{base: 10}(1000) == 3.0
    assert log{base: 10}(1000000.0) == 6.0
    assert log{base: 10}(1e15) == 15.0
    assert log{base: 10}(1.0) == 0.0
    assert log{base: 10}(1e22) == 22.0
    assert log{base: 2}(8.0) == 3.0
    assert log{base: 2}(8) == 3.0
    assert log{base: 2}(0.125) == -3.0
    assert log{base: 2}(536870912.0) == 29.0
    assert log{base: 2}(5e-324) == -1074.0
}

/**
A base that is zero, negative, 1 or NaN fails, for each candidate.

Rules:
    STDMATH-12

Status:
    proposed
*/
test log_fails_without_a_base {
    let not_a_number: f64 = 0.0 / 0.0
    assert log_real{base: 10.0}(1000.0) == 3.0
    assert raises("std.math.log_base") { log_real{base: 0.0}(8.0) }
    assert raises("std.math.log_base") { log_real{base: -2.0}(8.0) }
    assert raises("std.math.log_base") { log_real{base: 1.0}(8.0) }
    assert raises("std.math.log_base") { log_real{base: not_a_number}(8.0) }
    assert log_whole{base: 2.0}(8) == 3.0
    assert raises("std.math.log_base") { log_whole{base: 0.0}(8) }
    assert raises("std.math.log_base") { log_whole{base: -2.0}(8) }
    assert raises("std.math.log_base") { log_whole{base: 1.0}(8) }
    assert raises("std.math.log_base") { log_whole{base: not_a_number}(8) }
}

/**
No value fails, whichever way the native takes: zero gives an infinity, and one
below zero gives NaN, the one value not equal to itself.

Rules:
    STDMATH-13

Status:
    proposed
*/
test log_follows_ieee {
    let infinity: f64 = 1.0 / 0.0
    assert log{base: 10}(0.0) == -infinity
    assert log{base: 2}(0.0) == -infinity
    assert log{base: 5}(0.0) == -infinity
    assert log{base: 10}(0) == -infinity
    assert log{base: 10}(infinity) == infinity
    let to_ten = log{base: 10}(-1.0)
    assert is_nan(to_ten)
    let to_two = log{base: 2}(-1.0)
    assert is_nan(to_two)
    let to_five = log{base: 5}(-1.0)
    assert is_nan(to_five)
    let not_a_number = log{base: 10}(0.0 / 0.0)
    assert is_nan(not_a_number)
}

/**
A base of positive infinity is taken. A finite value above zero gives zero, and zero or
infinity gives NaN. Negative infinity is below zero, and fails.

Rules:
    STDMATH-12, STDMATH-13

Status:
    proposed
*/
test log_takes_an_infinite_base {
    let infinity: f64 = 1.0 / 0.0
    assert log_real{base: infinity}(8.0) == 0.0
    let of_zero = log_real{base: infinity}(0.0)
    assert is_nan(of_zero)
    let of_infinity = log_real{base: infinity}(infinity)
    assert is_nan(of_infinity)
    assert raises("std.math.log_base") { log_real{base: -infinity}(8.0) }
}

/**
A module gives its own type a candidate, which takes the base as the operator
does.

Rules:
    STDMATH-22

Status:
    proposed
*/
test log_takes_a_type_of_the_program {
    assert log{base: 10}(Ratio(over: 1000.0, under: 10.0)) == 2.0
    assert log{base: 2}(Ratio(over: 1.0, under: 8.0)) == -3.0
}

/**
`normal_cdf` gives the fraction at or below a value, of the distribution with
mean 0 and deviation 1 unless a setting says otherwise. Each setting can be
given alone. A difference too large for an `f64` can still be two deviations.

Rules:
    STDMATH-16, STDMATH-20

Status:
    proposed
*/
test normal_cdf_gives_the_fraction_at_or_below {
    assert normal_cdf(0.0) == 0.5
    assert normal_cdf(1.96) =={rel: 1e-12} 0.9750021048517795
    assert normal_cdf(-1.96) =={rel: 1e-12} 0.024997895148220435
    assert normal_cdf{mean: 100.0, standard_deviation: 15.0}(130.0) =={rel: 1e-12} 0.9772498680518208
    assert normal_cdf{mean: 3.0}(5.0) =={rel: 1e-12} 0.9772498680518208
    assert normal_cdf{standard_deviation: 2.0}(4.0) =={rel: 1e-12} 0.9772498680518208
    assert normal_cdf{mean: -1e308, standard_deviation: 1e308}(1e308) =={rel: 1e-12} 0.9772498680518208
    assert normal_cdf{mean: 1e308, standard_deviation: 1e308}(-1e308) =={rel: 1e-12} 0.0227501319481792
    assert normal_cdf{mean: 1e308, standard_deviation: 0.5}(1e308) == 0.5

    # Scaling the finite operand first would give two infinities of the same sign.
    assert normal_cdf{mean: 1e308, standard_deviation: 0.5}(1.0 / 0.0) == 1.0
    assert normal_cdf{mean: -1e308, standard_deviation: 0.5}(-1.0 / 0.0) == 0.0
    assert normal_cdf{mean: 1.0 / 0.0, standard_deviation: 0.5}(1e308) == 0.0
    assert normal_cdf{mean: -1.0 / 0.0, standard_deviation: 0.5}(-1e308) == 1.0
}

/**
A deviation that is zero, negative or NaN fails.

Rules:
    STDMATH-17

Status:
    proposed
*/
test normal_cdf_fails_without_a_positive_deviation {
    assert share_below{standard_deviation: 2.0}(0.0) == 0.5
    assert raises("std.math.standard_deviation") { share_below{standard_deviation: 0.0}(1.0) }
    assert raises("std.math.standard_deviation") { share_below{standard_deviation: -1.0}(1.0) }
    assert raises("std.math.standard_deviation") { share_below{standard_deviation: 0.0 / 0.0}(1.0) }
}

/**
The fraction far below the mean keeps its digits. The one far above is too near
one to tell what is left, so that is asked for on the other side.

Rules:
    STDMATH-18, STDMATH-20

Status:
    proposed
*/
test normal_cdf_keeps_a_small_fraction {
    assert normal_cdf(-9.0) =={rel: 1e-12} 1.1285884059538425e-19
    assert 1.0 - normal_cdf(9.0) == 0.0
}

/**
On a connection `exp` and `ln` write at each tick of their value, an equal
result included, and are silent where it is. The results here are exact.

Rules:
    STDMATH-21

Status:
    proposed
*/
test exp_and_ln_lift_onto_a_connection {
    assert eval raised(value: [0.0, _, 0.0, -1000.0]) == [1.0, _, 1.0, 0.0]
    assert eval raised_whole(value: [0, _, 0, -1000]) == [1.0, _, 1.0, 0.0]
    assert eval logged(value: [1.0, _, 1.0]) == [0.0, _, 0.0]
    assert eval logged_whole(value: [1, _, 1]) == [0.0, _, 0.0]
}

/**
On a connection `log` writes at each tick of its value, an equal result
included, and is silent where it is. A base on a connection goes into a
quotient of `ln`, and a tick of either writes.

Rules:
    STDMATH-15, STDMATH-21

Status:
    proposed
*/
test log_lifts_onto_a_connection {
    assert eval log_ten(value: [1000.0, _, 1000.0, 10.0]) == [3.0, _, 3.0, 1.0]
    assert eval log_two_whole(value: [8, _, 8, 1]) == [3.0, _, 3.0, 0.0]
    assert eval log_to_moving_base(value: [2.0, _, 1.0], base: [2.0, 2.0, _]) == [1.0, 1.0, 0.0]
}

/**
On a connection `normal_cdf` writes at each tick of its value, by the settings
fixed where the graph is built. A mean and a deviation on connections go into
its argument, and a tick of either writes. The results here are exact.

Rules:
    STDMATH-19, STDMATH-21

Status:
    proposed
*/
test normal_cdf_lifts_onto_a_connection {
    assert eval scored(value: [100.0, _, 100.0, 1000.0]) == [0.5, _, 0.5, 1.0]
    assert eval scored_against(value: [100.0, _, _], mean: [100.0, 60.0, _], deviation: [1.0, _, -1.0]) ==
        [0.5, 1.0, 0.0]
}

=== tests/math_number.hgl
module std_tests.math_number

use std.math::{is_finite, is_nan, product_error}
use std.stream::{cumulative_sum}

/** The use case: only values that are numbers reach what follows. */
fn finite_only(value: f64) -> f64 {
    when is_finite(value) { return value }
}

fn total_of_numbers(value: f64) -> f64 => cumulative_sum(finite_only(value))

fn flagged(value: f64) -> bool => is_nan(value)

fn lost(left: f64, right: f64) -> f64 => product_error(left, right)

/**
`is_nan` is true of a NaN alone, and `is_finite` of every number that is neither a
NaN nor an infinity.

Rules:
    STDMATH-23, STDMATH-24
*/
test number_tests {
    let nan = 0.0 / 0.0
    let infinity = 1.0 / 0.0
    assert is_nan(nan)
    assert !is_nan(0.0)
    assert !is_nan(infinity)
    assert !is_nan(-infinity)
    assert is_finite(0.0)
    assert is_finite(-0.0)
    assert is_finite(1.7976931348623157e308)
    assert is_finite(5e-324)
    assert !is_finite(nan)
    assert !is_finite(infinity)
    assert !is_finite(-infinity)
}

/**
Lifted, each is evaluated at every tick of its input; and a program keeps what is
no number away from a sum.

Rules:
    STDMATH-23, STDMATH-24
*/
test number_tests_on_a_stream {
    let nan = 0.0 / 0.0
    assert eval flagged(value: [1.0, nan, _, 2.0]) == [false, true, _, false]
    assert eval total_of_numbers(value: [1.0, nan, 1.0 / 0.0, 2.0]) == [1.0, _, _, 3.0]
}

/**
`product_error` is the exact product less the rounded one, also lifted.

Rules:
    STDMATH-25
*/
test product_errors {
    let nan = 0.0 / 0.0
    let infinity = 1.0 / 0.0
    # (1 + 2^-27) (1 - 2^-27) is 1 - 2^-54, which rounds to one.
    let bit = 7.450580596923828e-9
    let quarter = 5.551115123125783e-17
    assert (1.0 + bit) * (1.0 - bit) == 1.0
    assert product_error(1.0 + bit, 1.0 - bit) == -quarter
    assert product_error(-1.0 - bit, 1.0 - bit) == quarter
    # The square of 1 + 2^-27 is 1 + 2^-26 + 2^-54.
    assert product_error(1.0 + bit, 1.0 + bit) == quarter
    assert product_error(3.0, 5.0) == 0.0
    assert product_error(0.0, 1e299) == 0.0
    assert is_nan(product_error(nan, 1.0))
    assert is_nan(product_error(infinity, 1.0))
    assert eval lost(left: [3.0, 0.1], right: [10.0, _]) == [0.0, quarter]
}

=== tests/socket.hgl
module std_tests.socket

use std.socket::{TcpAccepted, TcpAddress, TcpCommands, TcpEvent, TcpOutput, TcpPause, TcpPiece, TcpStream, tcp_channel, tcp_connect, tcp_listen, tcp_pause, tcp_pressure, tcp_received, tcp_send, tcp_service, tcp_stream}
use std_tests.socket_network::{FAR, HERE, TAKEN, TAKEN_LATE, THERE, client, echo, memory_network, octets, told, whole, word}

# `tcp_service` over a network in memory. HGL writes no literal of `bytes`, so the tests
# write text, and its UTF-8 is what is sent and received. The streams of a test are 1, 2
# and so on, as they come: with one client, 1 is its own and 2 the server's.

const fn onward(received: result<TcpPiece, error>) -> TcpPiece =>
    if is_ok(received) { received.value } else { TcpPiece(last: true) }

fn pass_on(near: TcpStream, far: TcpStream) {
    let piece = onward(tcp_received(near))
    tcp_send(TcpOutput(stream: far, data: piece.data, last: piece.last))
    tcp_pause(TcpPause(stream: near, paused: tcp_pressure(far)))
}

fn relay(inbound: TcpStream) -> bool {
    let outbound = ok_value(tcp_connect(THERE).outcome)
    pass_on(inbound, outbound)
    pass_on(outbound, inbound)
    return true
}

fn with_echo(to: atomic<TcpAddress>, said: str, done: bool) -> str {
    map(echo, tcp_listen(HERE).streams)
    return whole(client(to, said, done, false))
}

/**
What comes goes back in order, and so does the end, with the last bytes.

Status:
    proposed

Rules:
    STDSOCKET-1, STDSOCKET-3, STDSOCKET-9, STDSOCKET-10
*/
test what_comes_goes_back_and_the_end_with_it {
    bind tcp_service
    bind memory_network
    assert eval with_echo(to: [5us: HERE], said: [5us: "a", 20us: "b", 40us: "c"], done: [0us: false, 40us: true]) ==
        [500us: "a b c|"]
}

/**
An end without bytes sends no bytes a second time.

Status:
    proposed

Rules:
    STDSOCKET-9, STDSOCKET-10
*/
test an_end_alone_goes_back {
    bind tcp_service
    bind memory_network
    assert eval with_echo(to: [5us: HERE], said: [5us: "a"], done: [0us: false, 40us: true]) == [500us: "a |"]
}

/**
A constant `last: true` waits for the bytes, on each connection.

Status:
    proposed

Rules:
    STDSOCKET-3
*/
test a_constant_last_waits_for_the_bytes {
    bind tcp_service
    bind memory_network
    assert eval with_echo(to: [5us: HERE, 100us: HERE], said: [40us: "a", 140us: "b"], done: [0us: true]) == [500us: "a| b|"]
}

/**
Of two values before `last` has one, the last alone is sent, when it comes.

Status:
    proposed

Rules:
    STDSOCKET-3
*/
test two_data_before_last_has_a_value {
    bind tcp_service
    bind memory_network
    assert eval with_echo(to: [5us: HERE], said: [20us: "a", 30us: "b", 60us: "c"], done: [40us: false, 80us: true]) ==
        [500us: "b c |"]
}

/**
The same where `last` comes as `true`.

Status:
    proposed

Rules:
    STDSOCKET-3
*/
test two_data_before_last_is_true {
    bind tcp_service
    bind memory_network
    assert eval with_echo(to: [5us: HERE], said: [20us: "a", 30us: "b"], done: [40us: true]) == [500us: "b|"]
}

/**
The same where the stream comes last.

Status:
    proposed

Rules:
    STDSOCKET-3
*/
test two_data_before_the_stream {
    bind tcp_service
    bind memory_network
    assert eval with_echo(to: [30us: HERE], said: [5us: "a", 10us: "b", 60us: "c"], done: [0us: false, 80us: true]) ==
        [500us: "b c |"]
}

fn commanded(to: atomic<TcpAddress>, said: str, done: bool) -> str {
    client(to, said, done, false)
    return whole(told())
}

/**
A `false` and empty bytes send nothing. Equal bytes go out again.

Status:
    proposed

Rules:
    STDSOCKET-3, STDSOCKET-10
*/
test only_bytes_and_ends_are_sent {
    bind tcp_service
    bind memory_network
    assert eval commanded(to: [0us: HERE], said: [10us: "a", 20us: "a", 30us: ""], done: [0us: false, 40us: false]) ==
        [500us: " connect:here  receive1  send1=a  send1=a"]
}

/**
A second end sends nothing: `last` ticks `true` again, or empty bytes come behind the end.

Status:
    proposed

Rules:
    STDSOCKET-9, STDSOCKET-10
*/
test a_second_end_sends_nothing {
    bind tcp_service
    bind memory_network
    assert eval commanded(to: [0us: HERE], said: [10us: "a"], done: [0us: false, 20us: true, 30us: true]) ==
        [500us: " connect:here  receive1  send1=a  send1=|"]
    assert eval commanded(to: [0us: HERE], said: [10us: "a", 30us: ""], done: [0us: false, 20us: true]) ==
        [500us: " connect:here  receive1  send1=a  send1=|"]
}

fn ended_by_two(to: atomic<TcpAddress>, one: bool, other: bool) -> str {
    let stream = ok_value(tcp_connect(to).outcome)
    tcp_send(TcpOutput(stream: stream, last: one))
    tcp_send(TcpOutput(stream: stream, last: other))
    tcp_received(stream)
    return whole(told())
}

/**
Two callers that end one stream end it once, in one cycle or in two.

Status:
    proposed

Rules:
    STDSOCKET-9, STDSOCKET-10
*/
test two_callers_end_a_stream_once {
    bind tcp_service
    bind memory_network
    assert eval ended_by_two(to: [0us: HERE], one: [0us: false, 20us: true], other: [0us: false, 20us: true]) ==
        [500us: " connect:here  receive1  send1=|"]
    assert eval ended_by_two(to: [0us: HERE], one: [0us: false, 20us: true], other: [0us: false, 30us: true]) ==
        [500us: " connect:here  receive1  send1=|"]
}

fn with_a_listener_that_never_ends(to: atomic<TcpAddress>, said: str, done: bool) -> str {
    map(holding, tcp_listen(HERE).streams, false)
    return whole(client(to, said, done, false))
}

/**
Bytes behind the end are not dropped in silence: they fail the stream.

Status:
    proposed

Rules:
    STDSOCKET-10, STDSOCKET-12
*/
test bytes_behind_the_end_fail_the_stream {
    bind tcp_service
    bind memory_network
    assert eval with_a_listener_that_never_ends(
        to: [0us: HERE], said: [10us: "a", 40us: "b"], done: [0us: false, 20us: true],
    ) == [500us: "!std.socket.write"]
}

fn ending_alone(to: atomic<TcpAddress>) -> str {
    let stream = ok_value(tcp_connect(to).outcome)
    tcp_send(TcpOutput(stream: stream, last: true))
    tcp_received(stream)
    return whole(told())
}

/**
An output that leaves `data` out sends an end with no bytes.

Status:
    proposed

Rules:
    STDSOCKET-3, STDSOCKET-10
*/
test an_output_without_data_ends {
    bind tcp_service
    bind memory_network
    assert eval ending_alone(to: [0us: HERE]) == [500us: " connect:here  receive1 send1=|"]
}

fn with_relay(to: atomic<TcpAddress>, said: str, done: bool, hold: bool) -> str {
    map(relay, tcp_listen(HERE).streams)
    map(echo, tcp_listen(THERE).streams)
    return whole(client(to, said, done, hold))
}

/**
A relay passes both ways, and loses nothing that comes before its own connection is there.

Status:
    proposed

Rules:
    STDSOCKET-7, STDSOCKET-19
*/
test a_relay_passes_both_ways {
    bind tcp_service
    bind memory_network
    assert eval with_relay(to: [0us: HERE], said: [0us: "a", 20us: "b"], done: [0us: false, 40us: true], hold: [0us: false]) ==
        [500us: "a b |"]
}

/**
What waits while a client pauses comes whole and in order once it goes on.

Status:
    proposed

Rules:
    STDSOCKET-21, STDSOCKET-22, STDSOCKET-23
*/
test what_waits_behind_a_pause_comes_whole {
    bind tcp_service
    bind memory_network
    assert eval with_relay(
        to: [0us: HERE],
        said: [0us: "aa", 20us: "bb", 30us: "cc", 40us: "dd", 50us: "ee", 60us: "ff"],
        done: [0us: false, 60us: true],
        hold: [0us: false, 15us: true, 100us: false],
    ) == [500us: "aa bb cc dd ee ff|"]
}

fn holding(stream: TcpStream, hold: bool) -> str {
    tcp_pause(TcpPause(stream: stream, paused: hold))
    return word(tcp_received(stream))
}

fn pressed(to: atomic<TcpAddress>, said: str, hold: bool) -> str {
    map(holding, tcp_listen(HERE).streams, hold)
    let stream = ok_value(tcp_connect(to).outcome)
    tcp_send(TcpOutput(stream: stream, data: octets(said), last: false))
    return whole(if tcp_pressure(stream) { "behind" } else { "free" })
}

/**
`tcp_pressure` is `false` at the start, `true` at the high mark and `false` at the low one.

Status:
    proposed

Rules:
    STDSOCKET-21
*/
test pressure_is_told_at_the_start_and_at_both_marks {
    bind tcp_service
    bind memory_network
    assert eval pressed(to: [0us: HERE], said: [10us: "a", 20us: "b", 30us: "c", 40us: "d"], hold: [0us: true, 60us: false]) ==
        [500us: "free behind free"]
}

fn holder(caller: bool, stream: TcpStream) -> bool {
    tcp_pause(TcpPause(stream: stream, paused: caller))
    return true
}

fn held_by(to: atomic<TcpAddress>, callers: dict<str, bool>) -> str {
    let stream = ok_value(tcp_connect(to).outcome)
    map(holder, callers, stream)
    tcp_received(stream)
    return whole(told())
}

/**
A stream is paused with its first caller, and goes on when the last has gone.

Status:
    proposed

Rules:
    STDSOCKET-22
*/
test a_pause_is_lifted_when_its_callers_have_gone {
    bind tcp_service
    bind memory_network
    assert eval held_by(to: [0us: HERE], callers: [
        0us: {"x": true, "y": true},
        40us: delta<dict<str, bool>>(removed: {"x",}),
        60us: delta<dict<str, bool>>(removed: {"y",}),
    ]) == [500us: " connect:here  receive1 pause1  resume1"]
}

/**
A stream that two callers pause goes on when neither says so any longer.

Status:
    proposed

Rules:
    STDSOCKET-22
*/
test a_pause_is_lifted_when_no_caller_says_so {
    bind tcp_service
    bind memory_network
    assert eval held_by(to: [0us: HERE], callers: [
        0us: {"x": true, "y": false},
        20us: delta<dict<str, bool>>(updated: {"y": true}),
        40us: delta<dict<str, bool>>(updated: {"x": false}),
        60us: delta<dict<str, bool>>(updated: {"y": false}),
    ]) == [500us: " connect:here  receive1 pause1  resume1"]
}

fn two_senders(to: atomic<TcpAddress>, one: str, other: str) -> str {
    map(echo, tcp_listen(HERE).streams)
    let stream = ok_value(tcp_connect(to).outcome)
    tcp_send(TcpOutput(stream: stream, data: octets(one), last: false))
    tcp_send(TcpOutput(stream: stream, data: octets(other), last: false))
    return whole(word(tcp_received(stream)))
}

/**
Two callers that send in one cycle both send, each value whole. The values are equal,
because no order is promised between them.

Status:
    proposed

Rules:
    STDSOCKET-4
*/
test two_callers_in_one_cycle_both_send {
    bind tcp_service
    bind memory_network
    assert eval two_senders(to: [0us: HERE], one: [10us: "ab", 20us: "c"], other: [10us: "ab"]) == [500us: "ab ab c"]
}

fn code_of(failure: error) -> str {
    when modified(failure) {
        let code = failure.code
        return if code == null { "" } else { code }
    }
}

fn listener_count(on: atomic<TcpAddress>) -> i64 => len(tcp_listen(on).streams)

fn refused(on: atomic<TcpAddress>) -> str => code_of(tcp_listen(on).failure)

/**
An address that cannot be listened at gives a failure.

Status:
    proposed

Rules:
    STDSOCKET-18
*/
test an_address_that_is_taken_is_a_failure {
    bind tcp_service
    bind memory_network
    assert eval listener_count(on: [0us: TAKEN]) == [1us: 0]
    assert eval refused(on: [0us: TAKEN]) == [1us: "std.socket.listen"]
}

fn asked_again(on: atomic<TcpAddress>) -> str {
    let failure = refused(on)
    return whole(told())
}

/**
A failed address is tried again when a call for it comes after all have gone.

Status:
    proposed

Rules:
    STDSOCKET-18
*/
test a_failed_address_is_tried_again {
    bind tcp_service
    bind memory_network
    assert eval asked_again(on: [0us: TAKEN, 20us: HERE, 40us: TAKEN]) ==
        [500us: " listen:taken  listen:here unlisten:taken  listen:taken unlisten:here"]
}

fn failures(on: atomic<TcpAddress>) -> str => whole(refused(on))

/**
What a failed address gave is gone with its callers: the next one is told once.

Status:
    proposed

Rules:
    STDSOCKET-18
*/
test a_failure_is_forgotten_with_its_callers {
    bind tcp_service
    bind memory_network
    assert eval failures(on: [0us: TAKEN, 20us: HERE, 40us: TAKEN]) == [500us: "std.socket.listen std.socket.listen"]
}

/**
So is one that comes when its callers have gone: the next one is told of its own alone.

Status:
    proposed

Rules:
    STDSOCKET-18
*/
test a_failure_that_comes_late_is_forgotten {
    bind tcp_service
    bind memory_network
    assert eval failures(on: [0us: TAKEN_LATE, 5us: HERE, 8us: TAKEN_LATE]) == [500us: "std.socket.listen"]
    assert eval failures(on: [0us: TAKEN_LATE, 5us: HERE, 40us: TAKEN_LATE]) == [500us: "std.socket.listen"]
}

fn coming_in(on: atomic<TcpAddress>, to: atomic<TcpAddress>) -> i64 {
    tcp_received(ok_value(tcp_connect(to).outcome))
    return len(tcp_listen(on).streams)
}

/**
A connection that comes in when nothing listens any longer is not given to the next caller.

Status:
    proposed

Rules:
    STDSOCKET-18, STDSOCKET-25
*/
test a_connection_that_comes_late_is_not_kept {
    bind tcp_service
    bind memory_network
    assert eval coming_in(on: [0us: FAR, 5us: HERE, 8us: FAR], to: [2us: FAR]) == []
    assert eval coming_in(on: [0us: FAR, 5us: HERE, 14us: FAR], to: [2us: FAR]) == []
}

fn counted(to: atomic<TcpAddress>, said: str, done: bool) -> i64 {
    let streams = tcp_listen(HERE).streams
    map(echo, streams)
    client(to, said, done, false)
    return len(streams)
}

/**
`streams` gains an entry for a connection and loses it when the stream is over.

Status:
    proposed

Rules:
    STDSOCKET-11, STDSOCKET-18
*/
test a_stream_that_is_over_leaves_the_listener {
    bind tcp_service
    bind memory_network
    assert eval counted(to: [5us: HERE], said: [10us: "a"], done: [0us: false, 20us: true]) == [6us: 1, 23us: 0]
}

const fn text_of(from: TcpAddress) -> str => from.host + ":" + convert<str>(from.port)

fn peer_of(stream: TcpStream) -> str {
    when modified(stream) { return text_of(stream.peer) }
}

fn first_of(words: dict<i64, str>) -> str {
    when modified(words) { for key, one in delta_value(words).updated { return one } }
}

fn peers(to: atomic<TcpAddress>) -> str {
    let came_in = first_of(map(peer_of, tcp_listen(HERE).streams))
    return whole(peer_of(ok_value(tcp_connect(to).outcome)) + " " + came_in)
}

/**
`peer` is the address that was given to `tcp_connect`, or the one a connection came from.

Status:
    proposed

Rules:
    STDSOCKET-17
*/
test a_stream_knows_its_other_side {
    bind tcp_service
    bind memory_network
    assert eval peers(to: [5us: HERE]) == [500us: "here:1 client:5"]
}

# One idle connection per address. Count commands without formatting every stream.
fn arrivals(commands: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
    inject out
    state newest: i64 = 0
    when modified(commands) {
        for on in commands.listen {
            newest += 1
            out = delta<dict<i64, TcpEvent>>(updated: {newest: delta<TcpEvent>(
                attempt: commands.attempt, accepted: TcpAccepted(peer: HERE, on: on), pressure: false)})
        }
    }
}

fn batch_sizes(commands: atomic<TcpCommands>) -> str {
    when modified(commands) {
        return convert<str>(len(commands.listen)) + "/" + convert<str>(len(commands.unlisten)) +
            "/" + convert<str>(len(commands.send)) + "/" + convert<str>(len(commands.finish))
    }
}

adaptor batches serves tcp_channel, told {
    tcp_channel = arrivals(tcp_channel.send)
    told = batch_sizes(tcp_channel.send)
}

const fn batch(size: i64, offset: i64) -> dict<i64, i64> {
    var entries: dict<i64, i64> = {:}
    for i in 0..<size { entries[i] = offset + i }
    return entries
}

fn send_byte(number: i64) -> bool {
    tcp_send(TcpOutput(stream: tcp_stream(number, HERE), data: octets("x")))
    return true
}

fn many_senders(numbers: dict<i64, i64>) -> str {
    map(send_byte, numbers)
    return whole(told())
}

fn local_address(port: i64) -> atomic<TcpAddress> {
    when { return TcpAddress(host: "local", port: port) }
}

fn listen_at(port: i64) -> i64 => len(tcp_listen(local_address(port)).streams)

fn many_listeners(ports: dict<i64, i64>) -> str {
    map(listen_at, ports)
    return whole(told())
}

/**
Moving senders registers each new stream once and finishes each old one.
Dropping listeners finishes the idle connections in one batch.

Status:
    proposed

Rules:
    STDSOCKET-11, STDSOCKET-18, STDSOCKET-25
*/
test socket_batches {
    bind tcp_service
    bind batches
    assert eval many_senders(numbers: [0us: batch(500, 1), 20us: batch(500, 501)]) ==
        [500us: "0/0/500/0 0/0/500/500"]
    let ports = batch(100, 9000)
    assert eval many_listeners(ports: [0us: ports, 20us: delta<dict<i64, i64>>(removed: keys(ports))]) ==
        [500us: "100/0/0/0 0/100/0/0 0/0/0/100"]
}

=== tests/socket_ending.hgl
module std_tests.socket_ending

use std.socket::{TcpAddress, TcpOutput, TcpPause, TcpStream, tcp_close, tcp_connect, tcp_listen, tcp_pause, tcp_pressure, tcp_received, tcp_send, tcp_service}
use std_tests.socket_network::{FAR, HERE, THERE, client, echo, memory_network, octets, told, whole, word}

# How a stream ends, what a reader gets that comes late, and what happens in one cycle.

# ---- Closing -------------------------------------------------------------------------

/** `stream`, at each tick of `when_`. */
fn at(stream: TcpStream, tick: signal) -> TcpStream {
    when modified(tick) && valid(stream) { return stream }
}

fn closing(to: atomic<TcpAddress>, said: str, tick: signal) -> str {
    map(echo, tcp_listen(HERE).streams)
    let stream = ok_value(tcp_connect(to).outcome)
    tcp_send(TcpOutput(stream: stream, data: octets(said)))
    tcp_received(stream)
    tcp_close(at(stream, tick))
    return whole(told())
}

/**
`tcp_close` closes a stream in use. Both ends are over, and what is sent later goes nowhere.

Status:
    proposed

Rules:
    STDSOCKET-11, STDSOCKET-26
*/
test a_stream_in_use_is_closed {
    bind tcp_service
    bind memory_network
    assert eval closing(to: [5us: HERE], said: [10us: "a"], tick: [30us: true]) ==
        [500us: " listen:here  connect:here  receive1 receive2  send1=a  send2=a  close1  leave2 finish2"]
}

fn refuse(stream: TcpStream) -> bool {
    tcp_close(stream)
    return true
}

fn with_refusal(to: atomic<TcpAddress>, said: str) -> str {
    map(refuse, tcp_listen(HERE).streams)
    return whole(client(to, said, false, false))
}

/**
`tcp_close` refuses a connection. The other side gets an error, and no byte.

Status:
    proposed

Rules:
    STDSOCKET-19, STDSOCKET-26
*/
test a_connection_is_refused {
    bind tcp_service
    bind memory_network
    assert eval with_refusal(to: [5us: HERE], said: [20us: "a"]) == [500us: "!std.socket.read"]
}

# ---- A stream that closes by itself (STDSOCKET-25) -------------------------------------

fn user(said: str, stream: TcpStream) -> bool {
    tcp_send(TcpOutput(stream: stream, data: octets(said)))
    tcp_received(stream)
    return true
}

fn used_by(to: atomic<TcpAddress>, users: dict<str, str>) -> str {
    let stream = ok_value(tcp_connect(to).outcome)
    map(user, users, stream)
    return whole(told())
}

/**
A stream closes when the last that used it has gone, not before.

Status:
    proposed

Rules:
    STDSOCKET-25
*/
test a_stream_closes_when_its_users_have_gone {
    bind tcp_service
    bind memory_network
    assert eval used_by(to: [0us: HERE], users: [
        10us: {"x": "a", "y": "a"},
        40us: delta<dict<str, str>>(removed: {"x",}),
        60us: delta<dict<str, str>>(removed: {"y",}),
    ]) == [500us: " connect:here  receive1 send1=a send1=a  leave1 finish1"]
}

fn writer(said: str, stream: TcpStream) -> bool {
    tcp_send(TcpOutput(stream: stream, data: octets(said)))
    return true
}

fn written_by(to: atomic<TcpAddress>, users: dict<str, str>) -> str {
    tcp_listen(HERE)
    map(writer, users, ok_value(tcp_connect(to).outcome))
    return whole(told())
}

/**
Two silent senders register once, move together and finish only on the last removal.

Status:
    proposed

Rules:
    STDSOCKET-11, STDSOCKET-25
*/
test senders_move_together {
    bind tcp_service
    bind memory_network
    assert eval written_by(to: [5us: HERE, 20us: HERE], users: [
        10us: {"x": "", "y": ""},
        40us: delta<dict<str, str>>(removed: {"x",}),
        60us: delta<dict<str, str>>(removed: {"y",}),
    ]) == [500us: " listen:here  connect:here  send1=  connect:here  send3= finish1  finish3"]
}

fn watched(to: atomic<TcpAddress>, users: dict<str, str>) -> str {
    let stream = ok_value(tcp_connect(to).outcome)
    map(user, users, stream)
    tcp_pause(TcpPause(stream: stream, paused: tcp_pressure(stream)))
    return whole(told())
}

/**
`tcp_pressure` and `tcp_pause` do not keep a stream open.

Status:
    proposed

Rules:
    STDSOCKET-25
*/
test a_stream_that_is_only_watched_closes {
    bind tcp_service
    bind memory_network
    assert eval watched(to: [0us: HERE], users: [10us: {"x": "a"}, 40us: delta<dict<str, str>>(removed: {"x",})]) ==
        [500us: " connect:here  receive1 send1=a  leave1 finish1"]
}

/** Never valid. */
fn no_stream(stream: TcpStream) -> TcpStream {
    when modified(stream) { if false { return stream } }
}

fn aimed(to: atomic<TcpAddress>, on: bool, said: str) -> str {
    let stream = ok_value(tcp_connect(to).outcome)
    tcp_send(TcpOutput(stream: if on { stream } else { no_stream(stream) }, data: octets(said)))
    return whole(told())
}

/**
A caller whose `stream` is no longer valid sends on it no longer, whether or not its bytes
tick in that cycle.

Status:
    proposed

Rules:
    STDSOCKET-25
*/
test a_caller_that_loses_its_stream_uses_it_no_longer {
    bind tcp_service
    bind memory_network
    assert eval aimed(to: [0us: HERE], on: [0us: true, 40us: false], said: [10us: "a"]) ==
        [500us: " connect:here  send1=  send1=a  finish1"]
    assert eval aimed(to: [0us: HERE], on: [0us: true, 40us: false], said: [10us: "a", 40us: "b"]) ==
        [500us: " connect:here  send1=  send1=a  finish1"]
}

/**
A caller that has no bytes yet uses its stream all the same, and the socket is told so: with
no bytes and no end, once.

Status:
    proposed

Rules:
    STDSOCKET-11, STDSOCKET-25
*/
test a_caller_with_no_bytes_uses_its_stream {
    bind tcp_service
    bind memory_network
    assert eval aimed(to: [0us: HERE], on: [0us: true, 40us: false], said: []) ==
        [500us: " connect:here  send1=  finish1"]
    assert eval aimed(to: [0us: HERE], on: [0us: true, 40us: false], said: [0us: "a"]) ==
        [500us: " connect:here  send1=a  finish1"]
}

fn send_only(to: atomic<TcpAddress>, said: str, done: bool) -> str {
    let stream = ok_value(tcp_connect(to).outcome)
    tcp_send(TcpOutput(stream: stream, data: octets(said), last: done))
    return whole(told())
}

/**
A stream that nothing receives closes when its end is sent.

Status:
    proposed

Rules:
    STDSOCKET-25
*/
test a_stream_that_nothing_receives_closes_with_its_end {
    bind tcp_service
    bind memory_network
    assert eval send_only(to: [0us: HERE], said: [10us: "a", 30us: "b"], done: [0us: false, 30us: true]) ==
        [500us: " connect:here  send1=  send1=a  send1=b| finish1"]
}

fn dial(to: str) -> bool {
    tcp_connect(HERE)
    return true
}

fn dialled(callers: dict<str, str>) -> str {
    map(dial, callers)
    return whole(told())
}

/**
A stream whose `tcp_connect` has gone before the answer closes at once.

Status:
    proposed

Rules:
    STDSOCKET-25
*/
test an_answer_that_finds_its_caller_gone_closes {
    bind tcp_service
    bind memory_network
    assert eval dialled([0us: {"x": ""}, 1us: delta<dict<str, str>>(removed: {"x",})]) == [500us: " connect:here  finish1"]
}

fn unheard(on: atomic<TcpAddress>, to: atomic<TcpAddress>) -> str {
    tcp_listen(on)
    tcp_received(ok_value(tcp_connect(to).outcome))
    return whole(told())
}

/**
A connection that nothing has used closes when its `tcp_listen` goes.

Status:
    proposed

Rules:
    STDSOCKET-25
*/
test an_unused_connection_closes_with_its_listener {
    bind tcp_service
    bind memory_network
    assert eval unheard(on: [0us: FAR, 5us: HERE, 8us: FAR], to: [2us: FAR]) ==
        [500us: " listen:far  connect:far  receive1  listen:here unlisten:far  listen:far unlisten:here  finish2"]
    assert eval unheard(on: [0us: HERE, 30us: THERE], to: [5us: HERE]) ==
        [500us: " listen:here  connect:here  receive1  listen:there unlisten:here  finish2"]
}

# ---- Readers ---------------------------------------------------------------------------

fn reader(name: str, stream: TcpStream) -> str => word(tcp_received(stream))

/** What each reader hears, in the order of their names. */
fn heard_by(words: dict<str, str>) -> str {
    when modified(words) {
        var text = ""
        for name, heard in delta_value(words).updated {
            if valid(words[name]) { text = (if text == "" { "" } else { text + " " }) + name + ":" + words[name] }
        }
        if text != "" { return text }
    }
}

fn read_by(to: atomic<TcpAddress>, said: str, readers: dict<str, str>, tick: signal) -> str {
    map(echo, tcp_listen(HERE).streams)
    let stream = ok_value(tcp_connect(to).outcome)
    tcp_send(TcpOutput(stream: stream, data: octets(said)))
    tcp_close(at(stream, tick))
    return whole(heard_by(map(reader, readers, stream)))
}

/**
A second reader gets the last piece first, then what the first one gets.

Status:
    proposed

Rules:
    STDSOCKET-20
*/
test a_second_reader_gets_the_last_piece_first {
    bind tcp_service
    bind memory_network
    assert eval read_by(to: [0us: HERE], said: [10us: "a", 20us: "b", 60us: "c"], readers: [
        5us: {"x": ""}, 40us: delta<dict<str, str>>(updated: {"y": ""}), 50us: delta<dict<str, str>>(removed: {"x",}),
    ], tick: []) == [500us: "x:a x:b y:b y:c"]
}

/**
What starts to receive a stream that is over gets one error. So does the next, when
all readers have gone.

Status:
    proposed

Rules:
    STDSOCKET-20
*/
test a_stream_that_is_over_gives_an_error_to_a_late_reader {
    bind tcp_service
    bind memory_network
    assert eval read_by(to: [0us: HERE], said: [10us: "a"], readers: [
        40us: {"x": ""}, 50us: delta<dict<str, str>>(removed: {"x",}), 60us: delta<dict<str, str>>(updated: {"y": ""}),
    ], tick: [30us: true]) == [500us: "x:!std.socket.closed y:!std.socket.closed"]
}

fn read_and_watched(to: atomic<TcpAddress>, said: str, readers: dict<str, str>, tick: signal) -> str {
    map(echo, tcp_listen(HERE).streams)
    let stream = ok_value(tcp_connect(to).outcome)
    tcp_send(TcpOutput(stream: stream, data: octets(said)))
    tcp_close(at(stream, tick))
    tcp_pressure(stream)
    return whole(heard_by(map(reader, readers, stream)))
}

/**
A late reader gets that error alone where something still asks for the pressure of the
stream: no old piece comes before it.

Status:
    proposed

Rules:
    STDSOCKET-12, STDSOCKET-20
*/
test a_late_reader_of_a_watched_stream_gets_the_error_alone {
    bind tcp_service
    bind memory_network
    assert eval read_and_watched(to: [0us: HERE], said: [10us: "a"], readers: [
        5us: {"x": ""}, 20us: delta<dict<str, str>>(removed: {"x",}), 50us: delta<dict<str, str>>(updated: {"y": ""}),
    ], tick: [30us: true]) == [500us: "x:a y:!std.socket.closed"]
}

/**
The end of a stream closed at 30us arrives at 32us. A reader that comes in that cycle or
before it gets the last piece, as a second reader does, and one that comes later gets the
error. None gets both.

Status:
    proposed

Rules:
    STDSOCKET-12, STDSOCKET-20
*/
test a_reader_that_comes_with_the_end_hears_one_thing {
    bind tcp_service
    bind memory_network
    assert eval read_by(to: [0us: HERE], said: [10us: "a"], readers: [
        5us: {"x": ""}, 20us: delta<dict<str, str>>(removed: {"x",}), 31us: delta<dict<str, str>>(updated: {"y": ""}),
    ], tick: [30us: true]) == [500us: "x:a y:a"]
    assert eval read_by(to: [0us: HERE], said: [10us: "a"], readers: [
        5us: {"x": ""}, 20us: delta<dict<str, str>>(removed: {"x",}), 32us: delta<dict<str, str>>(updated: {"y": ""}),
    ], tick: [30us: true]) == [500us: "x:a y:a"]
    assert eval read_by(to: [0us: HERE], said: [10us: "a"], readers: [
        5us: {"x": ""}, 20us: delta<dict<str, str>>(removed: {"x",}), 33us: delta<dict<str, str>>(updated: {"y": ""}),
    ], tick: [30us: true]) == [500us: "x:a y:!std.socket.closed"]
    assert eval read_by(to: [0us: HERE], said: [10us: "a"], readers: [
        5us: {"x": ""}, 20us: delta<dict<str, str>>(removed: {"x",}), 34us: delta<dict<str, str>>(updated: {"y": ""}),
    ], tick: [30us: true]) == [500us: "x:a y:!std.socket.closed"]
}

/**
One that comes with the end of a stream that gave nothing gets the error.

Status:
    proposed

Rules:
    STDSOCKET-20
*/
test a_reader_that_comes_with_the_end_of_a_silent_stream_gets_the_error {
    bind tcp_service
    bind memory_network
    assert eval read_by(to: [0us: HERE], said: [], readers: [32us: {"y": ""}], tick: [30us: true]) ==
        [500us: "y:!std.socket.closed"]
}

/** A word for each tick, an equal one too. */
fn each_word(behind: bool) -> str {
    when modified(behind) { return if behind { "behind" } else { "free" } }
}

fn presser(name: str, stream: TcpStream) -> str => each_word(tcp_pressure(stream))

fn pressed_by(to: atomic<TcpAddress>, pressers: dict<str, str>, tick: signal) -> str {
    map(echo, tcp_listen(HERE).streams)
    let stream = ok_value(tcp_connect(to).outcome)
    tcp_received(stream)
    tcp_close(at(stream, tick))
    return whole(heard_by(map(presser, pressers, stream)))
}

/**
The pressure of a stream that is over is `false`, once for each that asks, also where
something still receives the stream.

Status:
    proposed

Rules:
    STDSOCKET-21
*/
test the_pressure_of_a_stream_that_is_over_is_told_once {
    bind tcp_service
    bind memory_network
    assert eval pressed_by(to: [0us: HERE], pressers: [
        5us: {"p": ""}, 20us: delta<dict<str, str>>(removed: {"p",}), 32us: delta<dict<str, str>>(updated: {"q": ""}),
    ], tick: [30us: true]) == [500us: "p:free q:free"]
    assert eval pressed_by(to: [0us: HERE], pressers: [
        5us: {"p": ""}, 20us: delta<dict<str, str>>(removed: {"p",}), 33us: delta<dict<str, str>>(updated: {"q": ""}),
    ], tick: [30us: true]) == [500us: "p:free q:free"]
    assert eval pressed_by(to: [0us: HERE], pressers: [
        5us: {"p": ""}, 20us: delta<dict<str, str>>(removed: {"p",}), 50us: delta<dict<str, str>>(updated: {"q": ""}),
    ], tick: [30us: true]) == [500us: "p:free q:free"]
}

# ---- In one cycle ----------------------------------------------------------------------

/**
An answer comes one smallest step after its request, and what is sent on it, received
from it and paused with it is told in the cycle of the answer.

Status:
    proposed

Rules:
    STDSOCKET-7, STDSOCKET-22
*/
test an_answer_and_what_follows_take_one_step {
    bind tcp_service
    bind memory_network
    assert eval held_now(to: [5us: HERE], said: [0us: "a"]) ==
        [5us: " connect:here", 6us: " receive1 pause1 send1=a"]
}

fn held_now(to: atomic<TcpAddress>, said: str) -> str {
    client(to, said, false, true)
    return told()
}

fn deaf(stream: TcpStream) -> bool {
    tcp_pause(TcpPause(stream: stream, paused: true))
    tcp_received(stream)
    return true
}

/** What comes in one cycle, as one text. */
fn together(behind: bool, said: str) -> str {
    when modified(behind, said) && valid([]) {
        let first = if modified(behind) && valid(behind) { if behind { "behind" } else { "free" } } else { "" }
        return first + (if modified(said) && valid(said) { said } else { "" })
    }
}

fn paused_when_behind(to: atomic<TcpAddress>, said: str) -> str {
    map(deaf, tcp_listen(HERE).streams)
    let stream = ok_value(tcp_connect(to).outcome)
    let behind = tcp_pressure(stream)
    tcp_send(TcpOutput(stream: stream, data: octets(said)))
    tcp_pause(TcpPause(stream: stream, paused: behind))
    return whole(together(behind, told()))
}

/**
A program that pauses with `tcp_pressure` does so in the cycle that tells it.

Status:
    proposed

Rules:
    STDSOCKET-21, STDSOCKET-22, STDSOCKET-23
*/
test a_pause_is_said_in_the_cycle_of_the_pressure {
    bind tcp_service
    bind memory_network
    assert eval paused_when_behind(to: [0us: HERE], said: [10us: "a", 20us: "b", 30us: "c"]) ==
        [500us: " listen:here connect:here free receive2 pause2 send1=  send1=a  send1=b  send1=c behind pause1"]
}

=== tests/socket_network.hgl
module std_tests.socket_network

use std.socket::{TcpAccepted, TcpAddress, TcpCommands, TcpConnect, TcpEvent, TcpOutput, TcpPause, TcpPiece, TcpStream, tcp_channel, tcp_connect, tcp_pause, tcp_pressure, tcp_received, tcp_send}

# A network in memory in the place of `tcp_sockets`, which runs in real time only
# (STDSOCKET-15): `connect` reaches the `listen` of the same address. One piece of a stream
# goes to the program in a cycle, one smallest step after it was sent at the earliest.

/** Its marks count pieces with bytes: small, so that a test can reach them. */
const HIGH: i64 = 3
const LOW: i64 = 1
/** Nothing can listen here. */
export const TAKEN: TcpAddress = TcpAddress(host: "taken", port: 1)
/** Nor here, but the network says so `LAG` steps later. */
export const TAKEN_LATE: TcpAddress = TcpAddress(host: "taken late", port: 1)
/** A connection to here comes in `LAG` steps after it was opened. */
export const FAR: TcpAddress = TcpAddress(host: "far", port: 3)
const LAG: i64 = 10
const CLIENT: TcpAddress = TcpAddress(host: "client", port: 5)

const fn weight(piece: result<TcpPiece, error>) -> i64 =>
    if is_ok(piece) { if len(piece.value.data) > 0 { 1 } else { 0 } } else { 0 }

const fn failure(code: str) -> result<TcpPiece, error> => err(error(message: code, code: code))

/** What the program told the network, for the tests that look at that: feeds `told`. */
export feed told() -> str

const fn list_of(name: str, given: set<i64>) -> str {
    var text = ""
    for number in given { text = text + " " + name + convert<str>(number) }
    return text
}

fn telling(commands: atomic<TcpCommands>) -> str {
    when modified(commands) {
        var text = ""
        for on in commands.listen { text = text + " listen:" + on.host }
        for on in commands.unlisten { text = text + " unlisten:" + on.host }
        for asked in commands.connect { text = text + " connect:" + asked.to.host }
        text = text + list_of("receive", commands.receive) + list_of("leave", commands.leave)
        text = text + list_of("pause", commands.pause) + list_of("resume", commands.resume)
        for sent in commands.send {
            text = text + " send" + convert<str>(sent.stream) + "=" + convert<str>(sent.data, invalid: .fail)
            if sent.last { text = text + "|" }
        }
        return text + list_of("finish", commands.finish) + list_of("close", commands.close)
    }
}

fn network(commands: atomic<TcpCommands>) -> dict<i64, TcpEvent> {
    inject out, scheduler
    state newest: i64 = 0
    state attempts: dict<i64, i64> = {:}
    state listening: dict<TcpAddress, i64> = {:}
    state other: dict<i64, i64> = {:}          # the other end of each stream that is not over
    state reading: dict<i64, bool> = {:}
    state paused: dict<i64, bool> = {:}
    state unsent: dict<i64, i64> = {:}
    state behind: dict<i64, bool> = {:}
    state ended: dict<i64, i64> = {:}          # of two: this side's end was sent, the other's was given
    state finishing: dict<i64, bool> = {:}
    state to: list<i64> = []
    state what: list<result<TcpPiece, error>> = []
    state leaving: list<i64> = []              # their keys go in the next cycle
    state lag: dict<i64, i64> = {:}            # the steps until the first event of a number comes
    state late: dict<i64, TcpAddress> = {:}    # the address of each of these
    when modified(commands) {
        for on in commands.unlisten { remove(listening, on) }
        for on in commands.listen {
            if on == TAKEN {
                newest += 1
                out = delta<dict<i64, TcpEvent>>(updated: {newest: delta<TcpEvent>(
                    attempt: commands.attempt, not_listening: on, received: failure("std.socket.listen"))})
                append(leaving, newest)
            } else if on == TAKEN_LATE {
                newest += 1
                lag[newest] = LAG
                late[newest] = on
                attempts[newest] = commands.attempt
            } else { listening[on] = commands.attempt }
        }
        for asked in commands.connect {
            newest += 1
            let near = newest
            other[near] = 0
            out = delta<dict<i64, TcpEvent>>(updated: {near: delta<TcpEvent>(opened: asked, pressure: false)})
            if has(listening, asked.to) {
                newest += 1
                other[near] = newest
                other[newest] = near
                if asked.to == FAR {
                    lag[newest] = LAG
                    late[newest] = asked.to
                    attempts[newest] = listening[asked.to]
                } else {
                    out = delta<dict<i64, TcpEvent>>(updated: {newest: delta<TcpEvent>(
                        attempt: listening[asked.to], accepted: TcpAccepted(peer: CLIENT, on: asked.to), pressure: false)})
                }
            } else {
                append(to, near)
                append(what, failure("std.socket.connect"))
            }
        }
        for stream in commands.receive { reading[stream] = true }
        for stream in commands.leave { remove(reading, stream) }
        for stream in commands.pause { paused[stream] = true }
        for stream in commands.resume { remove(paused, stream) }
        for sent in commands.send {
            let far = get(other, sent.stream, 0)
            if far > 0 {
                if len(sent.data) == 0 && !sent.last {
                    # it says only that something sends on the stream
                } else if get(ended, sent.stream, 0) % 2 == 1 && len(sent.data) > 0 {
                    append(to, sent.stream)
                    append(what, failure("std.socket.write"))
                } else if get(ended, sent.stream, 0) % 2 == 1 {
                    # a second end does nothing (STDSOCKET-10)
                } else {
                    let piece: result<TcpPiece, error> = ok(TcpPiece(data: sent.data, last: sent.last))
                    append(to, far)
                    append(what, piece)
                    unsent[sent.stream] = get(unsent, sent.stream, 0) + weight(piece)
                    if sent.last {
                        ended[sent.stream] = get(ended, sent.stream, 0) + 1
                        if ended[sent.stream] == 3 { append(leaving, sent.stream) }
                    }
                }
            }
        }
        # Its side ends behind what was sent, and what still comes is dropped (STDSOCKET-27).
        for stream in commands.finish {
            if has(other, stream) && !has(finishing, stream) {
                finishing[stream] = true
                if get(ended, stream, 0) % 2 == 0 && other[stream] > 0 {
                    append(to, other[stream])
                    append(what, ok(TcpPiece(last: true)))
                    ended[stream] = get(ended, stream, 0) + 1
                }
                append(leaving, stream)
            }
        }
        for stream in commands.close {
            if has(other, stream) {
                if other[stream] > 0 {
                    append(to, other[stream])
                    append(what, failure("std.socket.read"))
                }
                append(leaving, stream)
            }
        }
        schedule(scheduler, 1us)
    }
    when scheduled() {
        # First what is over: an arrival of its own behind the last event (STDSOCKET-29).
        var gone: dict<i64, bool> = {:}
        for stream in leaving {
            gone[stream] = true
            if get(behind, stream, false) { out = delta<dict<i64, TcpEvent>>(updated: {stream: delta<TcpEvent>(pressure: false)}) }
        }
        for stream, one in gone {
            if get(behind, stream, false) { remove(behind, stream) } else {
                out = delta<dict<i64, TcpEvent>>(removed: {stream,})
                let far = get(other, stream, 0)
                if far > 0 { other[far] = 0 - far }
                remove(other, stream)
                remove(unsent, stream)
            }
        }
        var next: list<i64> = []
        for stream in leaving { if has(other, stream) { append(next, stream) } }
        var later_to: list<i64> = []
        var later: list<result<TcpPiece, error>> = []
        var given: dict<i64, bool> = {:}       # one piece in a cycle, or one that has to wait
        var moved = next != []
        var n = 0
        for piece in what {
            let stream = to[n]
            n += 1
            let bare = weight(piece) == 0      # an end or an error with no bytes comes at once (STDSOCKET-22)
            if has(gone, stream) || !has(other, stream) {
                # nobody is there any longer
            } else {
                if !get(given, stream, false) && (is_err(piece) || get(reading, stream, false)) &&
                    (bare || !get(paused, stream, false)) {
                    given[stream] = true
                    moved = true
                    let near = get(other, stream, 0)
                    if near > 0 { unsent[near] = get(unsent, near, 0) - weight(piece) }
                    var over = is_err(piece)
                    if is_ok(piece) {
                        if piece.value.last {
                            ended[stream] = get(ended, stream, 0) + 2
                            over = ended[stream] == 3
                        }
                    }
                    if over && get(behind, stream, false) {
                        remove(behind, stream)
                        out = delta<dict<i64, TcpEvent>>(updated: {stream: delta<TcpEvent>(received: piece, pressure: false)})
                    } else {
                        out = delta<dict<i64, TcpEvent>>(updated: {stream: delta<TcpEvent>(received: piece)})
                    }
                    if over { append(next, stream) }
                } else {
                    given[stream] = true       # keeps the order of a stream
                    append(later_to, stream)
                    append(later, piece)
                }
            }
        }
        to = later_to
        what = later
        leaving = next
        for stream, waits in unsent {
            let before = get(behind, stream, false)
            let now = if before { waits > LOW } else { waits >= HIGH }
            if now != before && has(other, stream) {
                moved = true
                if !has(given, stream) {
                    behind[stream] = now
                    out = delta<dict<i64, TcpEvent>>(updated: {stream: delta<TcpEvent>(pressure: now)})
                }
            }
        }
        for number, on in late {
            lag[number] = lag[number] - 1
            if lag[number] == 0 {
                if on == TAKEN_LATE {
                    out = delta<dict<i64, TcpEvent>>(updated: {number: delta<TcpEvent>(
                        attempt: attempts[number], not_listening: on, received: failure("std.socket.listen"))})
                    append(leaving, number)
                } else {
                    out = delta<dict<i64, TcpEvent>>(updated: {number: delta<TcpEvent>(
                        attempt: attempts[number], accepted: TcpAccepted(peer: CLIENT, on: on), pressure: false)})
                }
            }
        }
        if len(late) > 0 { moved = true }
        var due: list<i64> = []
        for number, left in lag { if left == 0 { append(due, number) } }
        for number in due {
            remove(lag, number)
            remove(late, number)
            remove(attempts, number)
        }
        if moved { schedule(scheduler, 1us) }
    }
}

/** Every stream of a test, in memory. */
export adaptor memory_network serves tcp_channel, told {
    tcp_channel = network(tcp_channel.send)
    told = telling(tcp_channel.send)
}

# ---- What the tests share ---------------------------------------------------------------

export const HERE: TcpAddress = TcpAddress(host: "here", port: 1)
export const THERE: TcpAddress = TcpAddress(host: "there", port: 2)

export const fn octets(text: str) -> bytes => convert<bytes>(text)

/** A piece as its text, `|` behind it for the end, and `!` and the code for a failure. */
export const fn word(piece: result<TcpPiece, error>) -> str {
    if is_err(piece) {
        let code = piece.error.code
        return if code == null { "!" } else { "!" + code }
    }
    return convert<str>(piece.value.data, invalid: .fail) + (if piece.value.last { "|" } else { "" })
}

/** All that `said` was, in order, once at 500us: so a test needs no exact times. */
export fn whole(said: str) -> str {
    inject scheduler
    state all: str = ""
    start { schedule(scheduler, 500us) }
    when modified(said) { all = if all == "" { said } else { all + " " + said } }
    when scheduled() { return all }
}

# The handlers of spec/socket.md. They give a `bool`, because core's `map` by key takes no
# function without a result yet (hgl_core#147).
export fn echo(stream: TcpStream) -> bool {
    let piece = ok_value(tcp_received(stream))
    tcp_send(TcpOutput(stream: stream, data: piece.data, last: piece.last))
    tcp_pause(TcpPause(stream: stream, paused: tcp_pressure(stream)))
    return true
}

/** Connects at each tick of `to`, says `said`, ends with `done`, and gives what it hears. */
export fn client(to: atomic<TcpAddress>, said: str, done: bool, hold: bool) -> str {
    let stream = ok_value(tcp_connect(to).outcome)
    tcp_send(TcpOutput(stream: stream, data: octets(said), last: done))
    tcp_pause(TcpPause(stream: stream, paused: hold))
    return word(tcp_received(stream))
}

=== tests/source.hgl
module std_tests.source

use std.source::{paced, every}
use std.stream::{sample}

# Rejection case, STDSOURCE-5: a signal is never a result (TYPE-12) and has no
# delta (TYPE-16), so there is no `paced<signal>`.
fn paced_signal(value: i64) -> i64 {
    # expect-error(type, "signal.position")
    # expect-error(shape, "delta.unsupported_shape")
    return sample(paced<signal>(values: [], period: 1s), value)
}

fn paced_with(const period: duration) -> i64 => paced<i64>(values: [1], period: period)

fn every_with(const period: duration) -> datetime => every(period: period)

fn paced_read(beat: bool) -> i64 => sample(beat, paced<i64>(values: [10, 20], period: 1s))

/**
`paced` writes its entries in order, the first one period after the start and
each later one a period after the one before; after the last it writes
nothing.

Status:
    proposed

Rules:
    STD-34, STDSOURCE-2, STDSOURCE-4
*/
test paced_writes_each_entry_in_turn {
    assert eval{length: 5s} paced<i64>(values: [10, 20, 30], period: 1s) ==
        [1s: 10, 2s: 20, 3s: 30]
    assert eval{length: 7s} paced<str>(values: ["a", "b"], period: 2s) ==
        [2s: "a", 4s: "b"]
}

/**
An entry equal to the one before is still written, and ticks.

Status:
    proposed

Rules:
    STD-34, STDSOURCE-2, STDSOURCE-3
*/
test paced_writes_an_equal_entry {
    assert eval{length: 4s} paced<i64>(values: [5, 5, 5], period: 1s) ==
        [1s: 5, 2s: 5, 3s: 5]
}

/**
A run's end is exclusive: an entry at or after it is not written.

Status:
    proposed

Rules:
    STD-34, STDSOURCE-8
*/
test paced_ends_with_the_run {
    assert eval{length: 3s} paced<i64>(values: [10, 20, 30], period: 1s) ==
        [1s: 10, 2s: 20]
}

/**
An empty `values` never ticks.

Status:
    proposed

Rules:
    STD-34, STDSOURCE-4
*/
test paced_of_no_entries_never_ticks {
    assert eval{length: 3s} paced<i64>(values: [], period: 1s) == []
}

/**
Each entry is a change. A set given the members it holds is no tick, so the
second entry is silent.

Status:
    proposed

Rules:
    STD-34, STDSOURCE-2, STDSOURCE-3
*/
test paced_writes_changes {
    assert eval{length: 5s} paced<set<i64>>(
        values: [
            delta<set<i64>>(added: {1, 2}),
            delta<set<i64>>(added: {1, 2}),
            delta<set<i64>>(added: {3,}),
        ],
        period: 1s,
    ) == [1s: {1, 2}, 3s: {1, 2, 3}]
}

/**
A dictionary's entries change it: each write is the dictionary the change
leaves.

Status:
    proposed

Rules:
    STD-34, STDSOURCE-2
*/
test paced_writes_dictionary_changes {
    assert eval{length: 3s} paced<dict<str, f64>>(
        values: [
            delta<dict<str, f64>>(updated: {"a": 1.0}),
            delta<dict<str, f64>>(updated: {"b": 2.0}),
        ],
        period: 1s,
    ) == [1s: {"a": 1.0}, 2s: {"a": 1.0, "b": 2.0}]
}

/**
An empty delta makes a never-published growing list a valid empty one, and
ticks; a second empty delta given to the valid empty list is no tick.

Status:
    proposed

Rules:
    STD-34, STDSOURCE-3
*/
test paced_empty_delta_makes_an_empty_list {
    assert eval{length: 4s} paced<list<i64>>(
        values: [delta<list<i64>>(), delta<list<i64>>(), delta<list<i64>>(updated: {0: 7})],
        period: 1s,
    ) == [1s: [], 3s: [7]]
}

/**
After its last entry `paced` finishes and its result keeps the last value: a
read after the end still gives it.

Status:
    proposed

Rules:
    STD-34, STDSOURCE-4
*/
test paced_keeps_its_last_value {
    assert eval{length: 6s} paced_read(beat: [1500ms: true, 5s: true]) ==
        [1500ms: 10, 5s: 20]
}

/**
A zero or a negative period fails with `std.source.period` as the program
runs. The period is given through a graph's `const` parameter, so the guard is
checked where the source starts, not where it is compiled.

Status:
    proposed

Rules:
    STD-34, STDSOURCE-7
*/
test paced_period_is_above_zero {
    assert raises("std.source.period") { eval{length: 3s} paced_with(period: 0s) }
    assert raises("std.source.period") { eval{length: 3s} paced_with(period: -1s) }
}

/**
`every` writes the time of each tick, the first one period after the start
and each later one a period after the one before. The run's end is exclusive.

Status:
    proposed

Rules:
    STD-34, STDSOURCE-6, STDSOURCE-8
*/
test every_writes_its_time {
    let opening = @2026-01-05T09:30:00Z
    assert eval{start: opening, length: 4s} every(period: 1s) ==
        [1s: opening + 1s, 2s: opening + 2s, 3s: opening + 3s]
    assert eval{start: opening, length: 5s} every(period: 2s) ==
        [2s: opening + 2s, 4s: opening + 4s]
}

/**
A run no longer than a period gives no tick: the first tick is one period
after the start, and the run's end is exclusive.

Status:
    proposed

Rules:
    STD-34, STDSOURCE-6, STDSOURCE-8
*/
test every_writes_nothing_before_its_first_period {
    assert eval{length: 500ms} every(period: 1s) == []
    assert eval{length: 1s} every(period: 1s) == []
}

/**
A zero or a negative period fails with `std.source.period` as the program
runs. The period is given through a graph's `const` parameter, so the guard is
checked where the source starts, not where it is compiled.

Status:
    proposed

Rules:
    STD-34, STDSOURCE-7
*/
test every_period_is_above_zero {
    assert raises("std.source.period") { eval{length: 3s} every_with(period: 0s) }
    assert raises("std.source.period") { eval{length: 3s} every_with(period: -1s) }
}

=== tests/stream.hgl
module std_tests.stream

use std.stream::{cumulative_sum, sample}

errors { "test.negative_addend" }

enum Side { buy, sell }

struct Money {
    minor: i64
}

impl const fn add_(lhs: Money, rhs: Money) -> Money => Money(minor: lhs.minor + rhs.minor)

struct Quote {
    bid: f64
    ask: f64
}

fn sampled_int(beat: bool, value: i64) -> i64 => sample(beat, value)

fn sampled_quote(beat: bool, value: Quote) -> Quote => sample(beat, value)

fn sampled_pair(beat: bool, value: list<f64, 2>) -> list<f64, 2> => sample(beat, value)

fn sampled_text(beat: bool, value: str) -> str => sample(beat, value)

fn sampled_side(beat: bool, value: Side) -> Side => sample(beat, value)

fn sampled_items(beat: bool, value: list<i64>) -> list<i64> => sample(beat, value)

fn sampled_members(beat: bool, value: set<i64>) -> set<i64> => sample(beat, value)

fn sampled_prices(beat: bool, value: dict<str, f64>) -> dict<str, f64> => sample(beat, value)

# Agreed STD-34 and STDSTREAM-9, proposed STDSTREAM-11 and STDSTREAM-12.
# Fix T to i64? so the call requires a candidate for the whole nullable value.
fn sampled_nullable(beat: bool, value: i64?) -> i64? {
    # expect-error(operator, "operator.no_candidate")
    return sample<i64?>(beat, value)
}

# Rejection case, STD-34: a tuple has no candidate of `sample` yet.
fn sampled_tuple(beat: bool, value: atomic<tuple<i64, f64>>) -> atomic<tuple<i64, f64>> {
    # expect-error(operator, "operator.no_candidate")
    return sample(beat, value)
}

# Rejection case, STD-34: a window is not sampled (TYPE-11).
fn sampled_window(beat: bool, value: rolling_window<f64, 3>) -> rolling_window<f64, 3> {
    # expect-error(operator, "operator.no_candidate")
    return sample(beat, value)
}

/**
The running sum writes only when its input ticks (agreed STDSTREAM-1 and
STDSTREAM-5). It seeds its state with the first value and keeps it across
silent cycles (proposed STDSTREAM-2 and STDSTREAM-6).

Rules:
    STD-34, STDSTREAM-1, STDSTREAM-2, STDSTREAM-5, STDSTREAM-6

Status:
    proposed
*/
test cumulative_sum_adds_each_published_value {
    assert eval cumulative_sum(value: [1, _, 2, 4]) == [1, _, 3, 7]
    assert eval cumulative_sum(value: [1.5, 2.5]) == [1.5, 4.0]
}

/**
A value equal to the one before is still a tick, and the sum moves on with it.
A zero adds nothing and still ticks.

Rules:
    STD-34, STDSTREAM-7

Status:
    proposed
*/
test cumulative_sum_ticks_for_an_equal_value {
    assert eval cumulative_sum(value: [2, 2, 0, 0]) == [2, 4, 4, 4]
}

/**
`cumulative_sum` serves a type of a program's own that has `+`, with no zero of
it: the first tick is the value, not zero added to it.

Rules:
    STD-17, STD-34, STDSTREAM-4, STDSTREAM-6

Status:
    proposed
*/
test cumulative_sum_serves_a_type_with_addition {
    assert eval cumulative_sum<Money>(value: [Money(minor: 3), Money(minor: 4)]) ==
        [Money(minor: 3), Money(minor: 7)]
}

/**
A negative amount seeds the sum. The same amount as a later addend fails
the node with the code from `add_`.

Status:
    proposed

Rules:
    STD-34, STDSTREAM-3, STDSTREAM-6, STDSTREAM-8
*/
test cumulative_sum_propagates_add_failure {
    struct Amount { units: i64 }

    impl const fn add_(lhs: Amount, rhs: Amount) -> Amount
        expect rhs.units >= 0 raises "test.negative_addend"
    {
        return Amount(units: lhs.units + rhs.units)
    }

    assert eval cumulative_sum<Amount>(value: [Amount(units: -2), Amount(units: 3)]) ==
        [Amount(units: -2), Amount(units: 1)]
    assert raises("test.negative_addend") {
        eval cumulative_sum<Amount>(value: [Amount(units: -2), Amount(units: -2)])
    }
}

/**
The scalar candidate writes at a trigger tick and stays silent on a value
tick alone (agreed STDSTREAM-9 and STDSTREAM-10). A false tick still triggers
a read, and a simultaneous value tick supplies the new value (proposed
STDSTREAM-12 and STDSTREAM-15).

Rules:
    STD-34, STDSTREAM-9, STDSTREAM-10, STDSTREAM-12, STDSTREAM-15

Status:
    proposed
*/
test sample_writes_at_the_trigger {
    fn sampled_scalar(beat: bool, value: i64) -> i64 => sample<i64>(beat, value)

    assert eval sampled_int(beat: [_, true, _, true], value: [5, 6, 7, _]) == [_, 6, _, 7]
    assert eval sampled_scalar(beat: [_, false], value: [9, _]) == [_, 9]
}

/**
A trigger tick before `value` has ever ticked writes nothing: there is no
value to read.

Rules:
    STD-34, STDSTREAM-11

Status:
    proposed
*/
test sample_is_silent_while_the_value_is_not_valid {
    assert eval sampled_int(beat: [true, _, true], value: [_, 9, _]) == [_, _, 9]
}

/**
An equal value sampled at two triggers writes at both.

Rules:
    STD-34, STDSTREAM-10

Status:
    agreed
*/
test sample_writes_an_equal_value_at_each_trigger {
    assert eval sampled_text(beat: [true, true], value: ["a", _]) == ["a", "a"]
}

/**
A struct is sampled where it is `all_valid`: a trigger while one field has no
value writes nothing, and nor does the tick that fills it with no trigger. The
next trigger writes the struct whole.

Rules:
    STD-34, STDSTREAM-11

Status:
    proposed
*/
test sample_reads_a_struct_only_when_all_valid {
    assert eval sampled_quote(
        beat: [true, _, true, true],
        value: [delta<Quote>(bid: 1.0), delta<Quote>(ask: 2.0), _, delta<Quote>(bid: 3.0)],
    ) == [_, _, Quote(bid: 1.0, ask: 2.0), Quote(bid: 3.0, ask: 2.0)]
}

/**
The fixed list candidate (agreed STDSTREAM-9) waits for `all_valid`. A trigger
while a position has no value writes nothing, and one after it is filled
writes the list.

Rules:
    STD-34, STDSTREAM-9, STDSTREAM-11

Status:
    proposed
*/
test sample_reads_a_fixed_list_only_when_all_valid {
    assert eval sampled_pair(
        beat: [true, _, true],
        value: [delta<list<f64, 2>>(updated: {0: 1.0}), delta<list<f64, 2>>(updated: {1: 2.0}), _],
    ) == [_, _, [1.0, 2.0]]
}

/**
A dictionary is sampled where it is `valid`: the entries held at the trigger
are written whole, and a later change alone writes nothing.

Rules:
    STD-34, STDSTREAM-11

Status:
    proposed
*/
test sample_reads_a_dictionary_whole {
    assert eval sampled_prices(
        beat: [true, _, true],
        value: [{"a": 1.0}, delta<dict<str, f64>>(updated: {"b": 2.0}), _],
    ) == [{"a": 1.0}, _, {"a": 1.0, "b": 2.0}]
}

/**
An enum is sampled where it is `valid`: the member held at the trigger is
written, and an equal member at a second trigger is written again.

Rules:
    STD-34, STDSTREAM-11

Status:
    proposed
*/
test sample_reads_an_enum_where_valid {
    assert eval sampled_side(
        beat: [true, _, true, true],
        value: [Side.buy, Side.sell, _, _],
    ) == [Side.buy, _, Side.sell, Side.sell]
}

/**
The unsized list candidate (agreed STDSTREAM-9) reads where the list is
`valid`. A change alone writes nothing, and the next trigger writes the list.

Rules:
    STD-34, STDSTREAM-9, STDSTREAM-11

Status:
    proposed
*/
test sample_reads_an_unsized_list_whole {
    assert eval sampled_items(
        beat: [true, _, true],
        value: [[1, 2], delta<list<i64>>(updated: {0: 5}), _],
    ) == [[1, 2], _, [5, 2]]
}

/**
An unsized `list<i64>` that holds 1 and 3 with a gap between them has no value
to read at the gap: the read fails the node at the trigger, and `sample` adds
no guard.

Rules:
    STD-34, STDSTREAM-11, STDSTREAM-13

Status:
    proposed
*/
test sample_of_an_unsized_list_with_a_gap_fails_at_the_trigger {
    assert raises("value.unset_read") {
        eval sampled_items(
            beat: [_, _, true],
            value: [delta<list<i64>>(updated: {0: 1}), delta<list<i64>>(updated: {2: 3}), _],
        )
    }
}

/**
A set is sampled where it is `valid`: the members held at the trigger are
written whole. A second trigger on the same members writes the same set, which
is no tick, so it stays silent; a later change alone writes nothing, and the
next trigger writes the set it made.

Rules:
    STD-34, STDSTREAM-11, STDSTREAM-14

Status:
    proposed
*/
test sample_of_an_unchanged_set_stays_silent {
    assert eval sampled_members(
        beat: [true, true, _, true],
        value: [{1, 2}, _, delta<set<i64>>(added: {3,}), _],
    ) == [{1, 2}, _, _, {1, 2, 3}]
}

/**
A struct is written whole at a trigger where it did not tick, and at one where
only a part of it did: the change made before that trigger is not lost.
The last trigger writes the same whole again.

Rules:
    STD-34, STDSTREAM-10, STDSTREAM-15

Status:
    proposed
*/
test sample_writes_the_whole_struct_at_each_trigger {
    assert eval sampled_quote(
        beat: [_, true, _, true, true],
        value: [Quote(bid: 1.0, ask: 2.0), _, delta<Quote>(bid: 3.0), delta<Quote>(ask: 4.0), _],
    ) == [_, Quote(bid: 1.0, ask: 2.0), _, Quote(bid: 3.0, ask: 4.0), Quote(bid: 3.0, ask: 4.0)]
}

/**
A fixed list is written whole at a trigger where it did not tick, and at one where
only a part of it did: the change made before that trigger is not lost.
The last trigger writes the same whole again.

Rules:
    STD-34, STDSTREAM-10, STDSTREAM-15

Status:
    proposed
*/
test sample_writes_the_whole_fixed_list_at_each_trigger {
    assert eval sampled_pair(
        beat: [_, true, _, true, true],
        value: [
            [1.0, 2.0],
            _,
            delta<list<f64, 2>>(updated: {0: 3.0}),
            delta<list<f64, 2>>(updated: {1: 4.0}),
            _,
        ],
    ) == [_, [1.0, 2.0], _, [3.0, 4.0], [3.0, 4.0]]
}

/**
An unsized list is written whole at a trigger where it did not tick, and at one where
only a part of it did: the change made before that trigger is not lost.
The last trigger writes the same whole again.

Rules:
    STD-34, STDSTREAM-10, STDSTREAM-15

Status:
    proposed
*/
test sample_writes_the_whole_unsized_list_at_each_trigger {
    assert eval sampled_items(
        beat: [_, true, _, true, true],
        value: [
            [1, 2],
            _,
            delta<list<i64>>(updated: {0: 3}),
            delta<list<i64>>(updated: {1: 4}),
            _,
        ],
    ) == [_, [1, 2], _, [3, 4], [3, 4]]
}

/**
A dictionary is written whole at a trigger where it did not tick, and at one where
only a part of it did: the change made before that trigger is not lost.
The last trigger writes the same whole again.

Rules:
    STD-34, STDSTREAM-10, STDSTREAM-15

Status:
    proposed
*/
test sample_writes_the_whole_dictionary_at_each_trigger {
    assert eval sampled_prices(
        beat: [_, true, _, true, true],
        value: [
            {"a": 1.0},
            _,
            delta<dict<str, f64>>(updated: {"b": 2.0}),
            delta<dict<str, f64>>(updated: {"c": 3.0}),
            _,
        ],
    ) == [
        _,
        {"a": 1.0},
        _,
        {"a": 1.0, "b": 2.0, "c": 3.0},
        {"a": 1.0, "b": 2.0, "c": 3.0},
    ]
}

/**
A set is written whole at a trigger where it did not tick, and at one where
only a part of it did: the change made before that trigger is not lost.
The last trigger writes the same members, which is no tick.

Rules:
    STD-34, STDSTREAM-10, STDSTREAM-14, STDSTREAM-15

Status:
    proposed
*/
test sample_writes_the_whole_set_at_each_trigger {
    assert eval sampled_members(
        beat: [_, true, _, true, true],
        value: [
            {1, 2},
            _,
            delta<set<i64>>(added: {3,}),
            delta<set<i64>>(added: {4,}),
            _,
        ],
    ) == [_, {1, 2}, _, {1, 2, 3, 4}, _]
}

/**
A null first value or sum is still the left operand of the next addition.
The test's addition gives 77 for a null left operand and null otherwise.

Rules:
    STD-34, STDSTREAM-5, STDSTREAM-6, STDSTREAM-7, TYPE-15

Status:
    proposed
*/
test cumulative_sum_keeps_a_null_total {
    impl const fn add_(lhs: i64?, rhs: i64?) -> i64? {
        if lhs == null { return 77 }
        return null
    }

    fn totals(input: i64?) -> i64? => cumulative_sum<i64?>(input)

    assert eval totals(input: [null, 2, 3, 4]) == [null, 77, null, 77]
}

=== tests/stream_batch.hgl
module std_tests.stream_batch

use std.collection::{max, min, sum}
use std.math::{is_nan}
use std.stream::{batch}
use std.testing::{tick_offsets}

fn gathered(beat: bool, value: i64) -> atomic<list<i64>> => batch(beat, value)
fn words(beat: bool, word: str) -> atomic<list<str>> => batch(beat, word)
fn maybe(beat: bool, value: i64?) -> atomic<list<i64?>> => batch(beat, value)
const fn count_members(values: list<i64>) -> i64 => len(values)
fn counted(beat: bool, value: i64) -> i64 => count_members(batch(beat, value))

/** The use case: the high, the low and the volume of each bar of trades. */
fn bar_high(bar: bool, price: f64) -> f64 => max(batch(bar, price))
fn bar_low(bar: bool, price: f64) -> f64 => min(batch(bar, price))
fn bar_volume(bar: bool, size: f64) -> f64 => sum(batch(bar, size))
fn bar_has_no_high(bar: bool, price: f64) -> bool => is_nan(bar_high(bar, price))

const fn first_of(values: list<f64>) -> f64 => if len(values) == 0 { 0.0 / 0.0 } else { values[0] }
const fn last_of(values: list<f64>) -> f64 => if len(values) == 0 { 0.0 / 0.0 } else { values[len(values) - 1] }
fn bar_open(bar: bool, price: f64) -> f64 => first_of(batch(bar, price))
fn bar_close(bar: bool, price: f64) -> f64 => last_of(batch(bar, price))

/**
Batches preserve publication order, equal values and nulls. A value in the
trigger's cycle begins the next batch. Every trigger tick emits a batch,
including before the first value and across consecutive empty batches.

Rules:
    STDSTREAM-29, STDSTREAM-30

Status:
    proposed
*/
test batches {
    let none: list<i64> = []

    # STDSTREAM-29: what came since the tick of the trigger before, oldest first
    assert eval gathered(beat: [_, _, true, _, true], value: [1, 2, _, 3, _]) == [_, _, [1, 2], _, [3]]
    # every tick of the value counts, an equal one too; a cycle with no tick adds nothing
    assert eval gathered(beat: [_, _, _, true], value: [5, 5, _, _]) == [_, _, _, [5, 5]]
    assert eval words(beat: [_, true, _, true], word: ["a", "b", "b", _]) == [_, ["a"], _, ["b", "b"]]
    assert eval maybe(beat: [_, true], value: [null, 1]) == [_, [null]]
    # a value of the trigger's own cycle begins the next batch
    assert eval gathered(beat: [_, true, true, true], value: [1, 2, 3, _]) == [_, [1], [2], [3]]

    # STDSTREAM-30: a tick at every tick of the trigger, an empty list included, and one after another
    assert eval gathered(beat: [true, _, true, true, true], value: [_, 1, _, _, _]) == [none, _, [1], none, none]
    assert tick_offsets(eval gathered(beat: [true, true, true], value: [_, _, _])) == [0us, 1us, 2us]
    assert eval counted(beat: [true, _, true, true], value: [_, 1, 2, _]) == [0, _, 1, 1]
}

/**
Batch summaries give the open, high, low, close and volume of trade bars.
A trade in the closing cycle starts the next bar. An empty bar has zero
volume and a NaN high.

Rules:
    STDSTREAM-29, STDSTREAM-30, STDCOLLECTION-12, STDCOLLECTION-25

Status:
    proposed
*/
test bars {
    # STDSTREAM-29, 30: bars close at the third and the sixth cycle; the trade of the third cycle belongs to the second bar
    assert eval bar_high(bar: [_, _, true, _, _, true], price: [10.0, 12.0, 11.0, 9.0, _, _]) == [_, _, 12.0, _, _, 11.0]
    assert eval bar_low(bar: [_, _, true, _, _, true], price: [10.0, 12.0, 11.0, 9.0, _, _]) == [_, _, 10.0, _, _, 9.0]
    assert eval bar_open(bar: [_, _, true, _, _, true], price: [10.0, 12.0, 11.0, 9.0, _, _]) == [_, _, 10.0, _, _, 11.0]
    assert eval bar_close(bar: [_, _, true, _, _, true], price: [10.0, 12.0, 11.0, 9.0, _, _]) == [_, _, 12.0, _, _, 9.0]
    assert eval bar_volume(bar: [_, _, true, _, _, true, true, true], size: [1.0, 2.0, 4.0, 8.0, _, _, _, _]) == [_, _, 3.0, _, _, 12.0, 0.0, 0.0]
    # a bar with no trade has a volume of zero and no high
    assert eval bar_has_no_high(bar: [_, true, true], price: [10.0, _, _]) == [_, false, true]
}

=== tests/stream_delay.hgl
module std_tests.stream_delay

use std.stream::{delay}
use std.testing::{tick_offsets, tick_values}

fn later2(value: i64) -> i64 => delay{by: 2us}(value)
fn later5(value: i64) -> i64 => delay{by: 5us}(value)
fn words(value: str) -> str => delay{by: 3us}(value)
fn maybe(value: i64?) -> i64? => delay<i64?>{by: 1us}(value)
fn later2_f64(value: f64) -> f64 => delay{by: 2us}(value)
fn all_later(prices: dict<str, f64>) -> dict<str, f64> => map(later2_f64, prices)
fn no_delay(value: i64) -> i64 => delay{by: 0s}(value)
fn backwards(value: i64) -> i64 => delay{by: -1s}(value)

/** The use case: the price five minutes ago, and the change over five minutes. */
fn five_minutes_ago(price: f64) -> f64 => delay{by: 5m}(price)
fn change_over_five_minutes(price: f64) -> f64 => price - delay{by: 5m}(price)

/**
Every tick is delayed, including equal values and nulls. An input tick
can arrive in the same cycle as an earlier value is due.

Rules:
    STDSTREAM-31

Status:
    proposed
*/
test delayed {
    # STDSTREAM-31: each tick again, two steps later; an equal value is a tick; a cycle with none adds none
    assert eval later2(value: [1, 2, _, 3, 3]) == [_, _, 1, 2, _, 3, 3]
    # a tick that meets the delayed tick of an earlier one: both are served, in order
    assert eval later2(value: [1, 2, 3, 4]) == [_, _, 1, 2, 3, 4]
    assert eval later5(value: [1, 2, 3, 4, 5, 6, 7, 8, 9]) == [_, _, _, _, _, 1, 2, 3, 4, 5, 6, 7, 8, 9]
    assert eval words(value: ["a", _, _, "b"]) == [_, _, _, "a", _, _, "b"]
    # a published null is a value
    assert eval maybe(value: [null, 1]) == [_, null, 1]
}

/**
Irregular price ticks give the price five minutes ago and the change over
five minutes at the expected evaluation times.

Rules:
    STDSTREAM-31

Status:
    proposed
*/
test five_minutes {
    # STDSTREAM-31: on irregular ticks, by the evaluation time alone
    let found = eval five_minutes_ago(price: [1s: 10.0, 2m: 11.0, 6m: 12.5])
    assert tick_values(found) == [10.0, 11.0, 12.5]
    assert tick_offsets(found) == [5m + 1s, 7m, 11m]
    # at 6m the price five minutes ago is still the first one; at 7m it is the second
    let change = eval change_over_five_minutes(price: [1s: 10.0, 2m: 11.0, 6m: 12.5])
    assert tick_values(change) == [1.0, 2.5, 1.5, 0.0]
    assert tick_offsets(change) == [5m + 1s, 6m, 7m, 11m]
}

/**
Zero and negative durations raise the delay duration error at graph build time.

Rules:
    STDSTREAM-32

Status:
    proposed
*/
test delay_duration {
    # STDSTREAM-32
    assert raises("std.stream.delay_duration") { eval no_delay(value: [1]) }
    assert raises("std.stream.delay_duration") { eval backwards(value: [1]) }
}

/**
A key removed when a value is due loses its pending values. If it returns,
its first new value waits the full delay.

Rules:
    STDSTREAM-31, STDSTREAM-33

Status:
    proposed
*/
test a_key_that_leaves_drops_what_waits {
    # STDSTREAM-31, 33: "a" publishes 1.0 and 2.0 and leaves in the cycle in which 1.0 is due, so neither
    # is published; it returns with 5.0, which comes two steps later as a first value
    assert eval all_later(prices: [
        {"a": 1.0, "b": 10.0},
        delta<dict<str, f64>>(updated: {"a": 2.0}),
        delta<dict<str, f64>>(removed: {"a",}),
        delta<dict<str, f64>>(updated: {"a": 5.0}),
        delta<dict<str, f64>>(updated: {"b": 20.0}),
    ]) == [_, _, {"b": 10.0}, _, _, {"a": 5.0, "b": 10.0}, {"a": 5.0, "b": 20.0}]
}

=== tests/stream_ewm.hgl
module std_tests.stream_ewm

use std.math::{is_nan}
use std.stream::{ewm_mean, ewm_variance}
use std.testing::{tick_offsets, tick_values}

# A whole trace cannot be compared with a tolerance yet, so the values are compared one by one.
const fn all_close(found: list<f64>, wanted: list<f64>) -> bool {
    if len(found) != len(wanted) { return false }
    for i in 0..<len(found) {
        if !(found[i] =={rel: 1e-12} wanted[i]) { return false }
    }
    return true
}

fn mean_half(value: f64) -> f64 => ewm_mean{alpha: 0.5}(value)
fn mean_slow(value: f64) -> f64 => ewm_mean{alpha: 1e-20}(value)
fn mean_short(value: f64) -> f64 => ewm_mean{span: 1.0000000000000002}(value)
fn mean_three_units(value: f64) -> f64 => ewm_mean{alpha: 8.326672684688674e-17}(value)
fn mean_slight(value: f64) -> f64 => ewm_mean{alpha: 5.551115123125783e-17}(value)
fn var_short(value: f64) -> f64 => ewm_variance{span: 1.0000000000000002}(value)
fn mean_span3(value: f64) -> f64 => ewm_mean{span: 3.0}(value)
fn mean_quarter(value: f64) -> f64 => ewm_mean{alpha: 0.25}(value)
fn mean_time(value: f64) -> f64 => ewm_mean{half_life: 2s}(value)
fn mean_second(value: f64) -> f64 => ewm_mean{half_life: 1s}(value)
fn mean_near_one(value: f64) -> f64 => ewm_mean{alpha: 0.9999999999999999}(value)
fn mean_is_nan(value: f64) -> bool => is_nan(ewm_mean{alpha: 0.5}(value))
fn var_half(value: f64) -> f64 => ewm_variance{alpha: 0.5}(value)
fn var_half_biased(value: f64) -> f64 => ewm_variance{alpha: 0.5, bias: true}(value)
fn var_time(value: f64) -> f64 => ewm_variance{half_life: 2s}(value)
fn var_second(value: f64) -> f64 => ewm_variance{half_life: 1s}(value)
fn biased_second(value: f64) -> f64 => ewm_variance{half_life: 1s, bias: true}(value)
fn biased_second_nan(value: f64) -> bool => is_nan(biased_second(value))
fn mean_one(value: f64) -> f64 => ewm_mean{alpha: 1.0}(value)
fn var_one(value: f64) -> f64 => ewm_variance{alpha: 1.0}(value)
fn var_span_one(value: f64) -> f64 => ewm_variance{span: 1.0}(value)
fn biased_one(value: f64) -> f64 => ewm_variance{alpha: 1.0, bias: true}(value)
fn mean_one_nan(value: f64) -> bool => is_nan(mean_one(value))
fn biased_one_nan(value: f64) -> bool => is_nan(biased_one(value))
fn none_given(value: f64) -> f64 => ewm_mean(value)
fn two_given(value: f64) -> f64 => ewm_mean{alpha: 0.5, span: 3.0}(value)
fn alpha_zero(value: f64) -> f64 => ewm_mean{alpha: 0.0}(value)
fn alpha_above_one(value: f64) -> f64 => ewm_variance{alpha: 1.5}(value)
fn span_below_one(value: f64) -> f64 => ewm_mean{span: 0.5}(value)
fn infinite_span(value: f64) -> f64 => ewm_mean{span: 1.0 / 0.0}(value)
fn no_half_life(value: f64) -> f64 => ewm_mean{half_life: 0s}(value)

/** The use case: the spread between a fast and a slow average of a price. */
fn macd(price: f64) -> f64 => ewm_mean{span: 3.0}(price) - ewm_mean{alpha: 0.25}(price)

/**
Per-tick weights give the expected means, both variances and the MACD line.
Quiet cycles leave weights alone, equal inputs stay exact and a NaN persists.

Rules:
    STDSTREAM-23, STDSTREAM-24, STDSTREAM-25, STDSTREAM-26
*/
test ewm {
    # STDSTREAM-23, 24: weights 1, 1/2, 1/4, 1/8 for alpha 0.5; a span of 3 is the same
    assert all_close(tick_values(eval mean_half(value: [1.0, 2.0, 4.0, 8.0])), [1.0, 1.6666666666666667, 3.0, 5.666666666666667])
    assert all_close(tick_values(eval mean_span3(value: [1.0, 2.0, 4.0, 8.0])), [1.0, 1.6666666666666667, 3.0, 5.666666666666667])
    assert all_close(tick_values(eval mean_quarter(value: [1.0, 2.0, 4.0, 8.0])), [1.0, 1.5714285714285714, 2.6216216216216215, 4.588571428571429])
    # a cycle without a tick is not a tick: nothing is published and nothing decays
    assert all_close(tick_values(eval mean_half(value: [1.0, _, 3.0])), [1.0, 2.3333333333333335])
    assert tick_offsets(eval mean_half(value: [1.0, _, 3.0])) == [0us, 2us]

    # STDSTREAM-25: nothing at the first tick; with bias, 0.0 there
    assert all_close(tick_values(eval var_half(value: [1.0, 2.0, 4.0, 8.0])), [0.5, 2.5, 11.071428571428571])
    assert tick_offsets(eval var_half(value: [1.0, 2.0, 4.0, 8.0])) == [1us, 2us, 3us]
    assert all_close(tick_values(eval var_half_biased(value: [1.0, 2.0, 4.0, 8.0])), [0.0, 0.2222222222222222, 1.4285714285714286, 6.888888888888889])

    # STDSTREAM-26: equal values, exactly; a NaN stays
    assert eval mean_half(value: [0.1, 0.1, 0.1, 0.1]) == [0.1, 0.1, 0.1, 0.1]
    assert eval var_half(value: [0.1, 0.1, 0.1]) == [_, 0.0, 0.0]
    assert eval mean_is_nan(value: [1.0, 0.0 / 0.0, 2.0, 3.0]) == [false, true, true, true]

    # the use case
    assert all_close(tick_values(eval macd(price: [1.0, 2.0, 4.0, 8.0])), [0.0, 0.09523809523809534, 0.3783783783783785, 1.078095238095238])
}

/**
Small residuals survive discounting, cancellation and publication.

Rules:
    STDSTREAM-23, STDSTREAM-24, STDSTREAM-25, STDSTREAM-26
*/
test ewm_rounding {
    # For every d > 0 the two-point correction divides d by 2d here.
    assert eval var_short(value: [0.0, 1.0]) == [_, 0.5]
    # The third numerator is 1/4 - (1/4 - 2^-55), with weight 7/4.
    let means = tick_values(eval mean_half(value: [1.0, 0.0, -0.24999999999999997]))
    assert means[2] == 2.7755575615628914e-17 / 1.75
    # -1e20 * alpha / (2 - alpha) rounds to -1/2.
    assert eval mean_slow(value: [1e20, -1e20]) == [1e20, -0.5]
    # For a = 2^-537 and weights 1:2:4, (18/7 - (10/7)^2) a² rounds to a².
    let a = 2.2227587494850775e-162
    assert eval var_half_biased(value: [0.0, a, 2.0 * a]) == [0.0, 0.0, 5e-324]
}

/**
The weighted sum and total weight retain the same small discount.

Rules:
    STDSTREAM-23, STDSTREAM-24, STDSTREAM-26
*/
test ewm_discount {
    # Decay 1/(2^53 + 1) leaves a mean of -1/(2^53 + 2).
    let short = tick_values(eval mean_short(value: [9007199254740992.0, -1.0]))
    assert short[1] =={rel: 1e-12} -1.0 / 9007199254740994.0
    # With b = 2^-53, (1/(1+b) - 1 + b) / (1 + b/(1+b)) = b²/(1+2b).
    let near = tick_values(eval mean_short(value: [9007199254740992.0, -0.9999999999999999]))
    assert near[1] =={rel: 1e-12} 1.232595164407831e-32 / 1.0000000000000002
    # For a = 2^-54, W = 8 - 28a + O(a²), so 1/W rounds one step above 1/8.
    let slight = tick_values(eval mean_slight(value: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]))
    assert slight[7] == 0.12500000000000003
    # (1-a)^2 - 2(1-a) + 1 leaves a², with weight 3 - 3a + a².
    let slow = tick_values(eval mean_slow(value: [1.0, -2.0, 1.0]))
    assert slow[2] =={rel: 1e-12} 1e-40 / 3.0
    # With u = 2^-55 and a = 3u the same numerator is 9u², giving about 3u².
    let three = tick_values(eval mean_three_units(value: [1.0, -2.0, 1.0]))
    assert three[2] =={rel: 1e-12} 2.311115933264683e-33
    # For the smallest subnormal s, (s/2 + 2s)/(3/2) = 5s/3 rounds to 2s.
    assert eval mean_half(value: [5e-324, 1e-323]) == [5e-324, 1e-323]
}

/**
Irregular gaps decay both the mean and the corrected variance according
to elapsed evaluation time, including a gap of half a half-life.

Rules:
    STDSTREAM-23, STDSTREAM-24, STDSTREAM-25, STDSTREAM-26
*/
test ewm_by_time {
    # STDSTREAM-24: half life 2 s; gaps of 2 s, 1 s and 4 s shrink earlier weights by 1/2, 0.7071..., 1/4
    let found = eval mean_time(value: [1s: 1.0, 3s: 2.0, 4s: 4.0, 8s: 8.0])
    assert all_close(tick_values(found), [1.0, 1.6666666666666667, 2.7989898732233307, 6.231625909141708])
    let spread = eval var_time(value: [1s: 1.0, 3s: 2.0, 4s: 4.0, 8s: 8.0])
    assert all_close(tick_values(spread), [0.5, 2.3882650037287254, 12.633342770859107])
    assert eval mean_time(value: [1s: 2.0, 3s: -1.0]) == [1s: 2.0, 3s: 0.0]
    # After 60 half-lives the old weight is positive even though 1 + 2^-60 rounds to 1.
    assert all_close(tick_values(eval var_time(value: [1s: 0.0, 121s: 1.0])), [0.5])
    # The correction still cancels the earlier weight when 2^-1200 rounds to zero.
    assert eval var_second(value: [1s: 0.0, 1201s: 1.0]) == [1201s: 0.5]
    # With weights 1/2 and 1 before the gap, the old population variance
    # is 2 and the old mean is 2. The corrected limit is (2 + (4 - 2)^2) / 2.
    assert all_close(tick_values(eval var_second(value: [1s: 0.0, 2s: 3.0, 1202s: 4.0])), [4.5, 3.0])
    # A sample of 2^500 still contributes 2^-700 after 1200 half-lives.
    let tiny = eval mean_time(value: [1s: 3.273390607896142e150, 2401s: 0.0])
    assert all_close(tick_values(tiny), [3.273390607896142e150, 1.90109156629516e-211])
    # Across 1074.5 half-lives, the first sample contributes 2^-574.5.
    # Subtract the new sample magnitude 2^-576 before rounding the mean.
    let opposite = eval mean_time(value: [1s: 3.273390607896142e150, 2150s: -4.043174611952195e-174])
    assert all_close(tick_values(opposite), [3.273390607896142e150, 7.3926501305785445e-174])
    # Opposite samples of magnitude 2^500 give a weighted squared distance of 2^-38.
    let distant = eval biased_second(value: [1s: 3.273390607896142e150, 1041s: -3.273390607896142e150])
    assert all_close(tick_values(distant), [0.0, 3.637978807091713e-12])
    let poisoned = eval biased_second_nan(value: [1s: 0.0 / 0.0, 5001s: 0.0, 5002s: 1.0])
    assert tick_values(poisoned) == [true, true, true]
}

/**
Zero decay keeps just the new finite sample and leaves the correction
undefined at both endpoints. A NaN still propagates.

Rules:
    STDSTREAM-23, STDSTREAM-24, STDSTREAM-25, STDSTREAM-26, STDSTREAM-27
*/
test ewm_zero_decay {
    assert eval mean_one(value: [1e16, 1.0]) == [1e16, 1.0]
    assert eval biased_one(value: [1e16, 1.0]) == [0.0, 0.0]
    assert tick_offsets(eval var_one(value: [1e16, 1.0])) == []
    assert tick_offsets(eval var_span_one(value: [1e16, 1.0])) == []
    assert eval mean_one_nan(value: [0.0 / 0.0, 1.0]) == [true, true]
    assert eval biased_one_nan(value: [0.0 / 0.0, 1.0]) == [true, true]
}

/**
Samples whose squares are nonfinite poison subsequent published results.

Rules:
    STDSTREAM-23, STDSTREAM-24, STDSTREAM-26
*/
test ewm_out_of_range {
    let infinity: f64 = 1.0 / 0.0
    let long_gap = tick_values(eval mean_second(value: [0s: 1e308, 5000s: 1e-300]))
    assert is_nan(long_gap[0]) && is_nan(long_gap[1])
    let extremes = tick_values(eval mean_near_one(value: [1e308, 1.7976931348623157e308, 0.0]))
    assert is_nan(extremes[0]) && is_nan(extremes[1]) && is_nan(extremes[2])
    assert eval mean_is_nan(value: [infinity, -1.0]) == [true, true]
    assert eval mean_is_nan(value: [-infinity, 1.0]) == [true, true]
    assert eval mean_one_nan(value: [1.0, 1e155, 2.0]) == [false, true, true]
    assert eval biased_one_nan(value: [1e155, 1.0]) == [true, true]
    assert tick_offsets(eval var_one(value: [1e155, 1.0])) == []
}

/**
Opposite signs can nearly cancel. Large common offsets preserve unit
differences, and the variance remains finite for large in-range samples.

Rules:
    STDSTREAM-23, STDSTREAM-25, STDSTREAM-26
*/
test ewm_large_values {
    # The middle sample survives cancellation of the other two.
    assert eval mean_half(value: [3e16, 1.0, -7.5e15]) == [3e16, 1e16, 2.0 / 7.0]
    assert all_close(tick_values(eval mean_half(value: [1e154, 1.0, -2.5e153])), [1e154, 1e154 / 3.0, 2.0 / 7.0])
    # Cancelling the two larger terms leaves the third component of the numerator.
    let b = 1152921504606846976.0
    let nested = tick_values(eval mean_half(value: [b * b, b, 1.0, -b / 4.0, -b * b / 16.0]))
    assert nested[4] == 4.0 / 31.0
    let cube = b * b * b
    let deeper = tick_values(eval mean_half(value: [cube, b * b, b, 1.0, -b / 4.0, -b * b / 16.0, -cube / 64.0]))
    assert deeper[6] == 8.0 / 127.0
    # Each mirrored pair cancels after two more halvings per level.
    # Only the central sample remains, with weight 1/64 out of 8191/4096.
    let wide = tick_values(eval mean_half(value: [
        1e150, 1e80, 1e10, 1e-60, 1e-130, 1e-200, 1e-270,
        -1e-200 / 4.0, -1e-130 / 16.0, -1e-60 / 64.0,
        -1e10 / 256.0, -1e80 / 1024.0, -1e150 / 4096.0,
    ]))
    assert wide[12] == 1e-270 * 64.0 / 8191.0
    assert eval mean_second(value: [0s: 1e154, 5000s: 1e-300]) == [0s: 1e154, 5000s: 1e-300]
    assert all_close(tick_values(eval mean_near_one(value: [1e154, 1.3e154, 0.0])),
        [1e154, 1.3e154, 1.3e154 * 1.1102230246251565e-16])
    assert eval mean_half(value: [1e16, -4999999999999997.0]) == [1e16, 2.0]
    assert eval mean_quarter(value: [9007199254740991.0, -6755399441055745.0]) == [9007199254740991.0, -1.0]
    assert all_close(tick_values(eval mean_half(value: [1e154, -1e154])), [1e154, -3.333333333333333e153])
    # Subtracting 2^52 from every sample gives [0, 1, 1] with the same variances.
    let corrected = eval var_half(value: [4503599627370496.0, 4503599627370497.0, 4503599627370497.0])
    let biased = eval var_half_biased(value: [4503599627370496.0, 4503599627370497.0, 4503599627370497.0])
    assert all_close(tick_values(corrected), [0.5, 3.0 / 14.0])
    assert all_close(tick_values(biased), [0.0, 2.0 / 9.0, 6.0 / 49.0])
    assert all_close(tick_values(eval var_half(value: [0.0, 0.0, 1.3e154])), [0.0, 7.242857142857143e307])
    # The corrected result can overflow while the population stays finite.
    let recovered = tick_values(eval var_second(value: [1s: 1e154, 2s: -1e154, 102s: 0.0]))
    assert recovered[0] == 1.0 / 0.0
    assert recovered[1] =={rel: 1e-12} 5e307
}

/**
Missing, conflicting and out-of-range decay settings fail at graph build time.

Rules:
    STDSTREAM-27
*/
test ewm_settings {
    # STDSTREAM-27
    assert raises("std.stream.ewm_decay") { eval none_given(value: [1.0]) }
    assert raises("std.stream.ewm_decay") { eval two_given(value: [1.0]) }
    assert raises("std.stream.ewm_decay") { eval alpha_zero(value: [1.0]) }
    assert raises("std.stream.ewm_decay") { eval alpha_above_one(value: [1.0]) }
    assert raises("std.stream.ewm_decay") { eval span_below_one(value: [1.0]) }
    assert raises("std.stream.ewm_decay") { eval infinite_span(value: [1.0]) }
    assert raises("std.stream.ewm_decay") { eval no_half_life(value: [1.0]) }
}

=== tests/stream_history.hgl
module std_tests.stream_history

use std.math::{is_nan}
use std.stream::{cumulative_max, cumulative_min, dedup, hysteresis, lag}
use std.testing::{tick_offsets}

fn high_is_nan(value: f64) -> bool => is_nan(cumulative_max(value))
fn low_is_nan(value: f64) -> bool => is_nan(cumulative_min(value))
fn back2(value: i64) -> i64 => lag{n: 2}(value)
# Pin T so the whole nullable value is used at each tick.
fn lag_nullable(value: i64?) -> i64? => lag<i64?>(value)
fn dedup_nullable(value: i64?) -> i64? => dedup<i64?>(value)
fn change(price: f64) -> f64 => price - lag(price)
fn band(value: f64) -> bool => hysteresis(value, 1.0, 2.0)
fn decided(value: f64) -> bool => dedup(hysteresis(value, 1.0, 2.0))

/** The use case: the fall of a value from its highest so far, as a fraction. */
fn drawdown(value: f64) -> f64 => 1.0 - value / cumulative_max(value)

/** On once the fall reaches a quarter, off once it is back within an eighth; changes only. */
fn breached(value: f64) -> bool => dedup(hysteresis(drawdown(value), 0.125, 0.25))

/**
Checks tick history, equality, running extremes and switching at changing limits.

Rules:
    STDSTREAM-16, STDSTREAM-18, STDSTREAM-19, STDSTREAM-20, STDSTREAM-21, STDSTREAM-22
*/
test history {
    let nan = 0.0 / 0.0

    # STDSTREAM-16: every tick counts, an equal value too; a silent cycle does not
    assert eval lag(value: [1, 2, _, 3, 3]) == [_, 1, _, 2, 3]
    assert eval back2(value: [1, 2, 3, 4]) == [_, _, 1, 2]
    assert eval lag(value: ["a", "b"]) == [_, "a"]
    assert eval lag_nullable(value: [1, null, _, 2, 3]) == [_, 1, _, null, 2]
    assert eval change(price: [10.0, 10.5, 10.5, 9.0]) == [_, 0.5, 0.0, -1.5]

    # STDSTREAM-18
    assert eval dedup(value: [1, 1, 2, 2, 1]) == [1, _, 2, _, 1]
    assert eval dedup(value: [true, true, false]) == [true, _, false]
    assert eval dedup_nullable(value: [null, null, 2]) == [null, _, 2]
    # a NaN equals nothing, so each one passes: four ticks in, four out
    assert tick_offsets(eval dedup(value: [1.0, nan, nan, 1.0])) == [0us, 1us, 2us, 3us]

    # STDSTREAM-19, 20
    assert eval cumulative_max(value: [1, 3, 2, 3, 5]) == [1, 3, 3, 3, 5]
    assert eval cumulative_min(value: [2.0, 3.0, 1.0, 1.5]) == [2.0, 2.0, 1.0, 1.0]
    assert eval high_is_nan(value: [1.0, nan, 5.0]) == [false, true, true]
    assert eval low_is_nan(value: [1.0, nan, 0.5]) == [false, true, true]

    # STDSTREAM-21, 22
    assert eval band(value: [0.0, 1.5, 2.0, 1.5, 1.0, 1.5, 3.0]) == [false, false, true, true, false, false, true]
    assert eval decided(value: [0.0, 1.5, 2.0, 1.5, 1.0, 1.5, 3.0]) == [false, _, true, _, false, _, true]
    assert eval band(value: [3.0, nan, 0.0]) == [true, true, false]
    # A NaN limit holds the decision even when the other comparison would switch it.
    assert eval hysteresis(value: [0.0, 3.0, 3.0, 0.0], low: [1.0, nan, 1.0, 1.0], high: [2.0, 2.0, 2.0, nan]) == [false, false, true, true]
    # Nothing publishes before all three inputs are valid.
    assert eval hysteresis(value: [_, 5, 5], low: [1, _, 6], high: [_, 3, 9]) == [_, true, false]
    # Each limit can switch the decision while value is silent.
    assert eval hysteresis(value: [5, _, _], low: [1, _, 6], high: [7, 4, _]) == [false, true, false]
    # where both comparisons hold, off
    assert eval hysteresis(value: [2], low: [2], high: [2]) == [false]
}

/**
Checks the graph-build failure for a lag of zero ticks.

Rules:
    STDSTREAM-17
*/
test lag_count {
    # STDSTREAM-17
    assert raises("std.stream.lag_count") { eval lag{n: 0}(value: [1]) }
}

/**
Checks drawdown from the running high and reports only changes in the breach decision.

Rules:
    STDSTREAM-18, STDSTREAM-19, STDSTREAM-21
*/
test drawdown_limit {
    # STDSTREAM-19, 21: highs 8, 16, 16, 16, 16, 16, 16; falls 0, 0, 3/16, 1/4, 3/16, 1/8, 0
    assert eval drawdown(value: [8.0, 16.0, 12.0, 32.0]) == [0.0, 0.0, 0.25, 0.0]
    assert eval breached(value: [8.0, 16.0, 13.0, 12.0, 13.0, 14.0, 16.0]) == [false, _, _, true, _, false, _]
}

=== tests/stream_state.hgl
module std_tests.stream_state

use std.stream::{cumulative_max, cumulative_sum, dedup, ewm_mean, hysteresis, lag}

fn smooth(value: f64) -> f64 => ewm_mean{alpha: 0.5}(value)
fn above(value: f64) -> bool => hysteresis(value, 1.0, 2.0)

fn totals(prices: dict<str, f64>) -> dict<str, f64> => map(cumulative_sum, prices)
fn smoothed(prices: dict<str, f64>) -> dict<str, f64> => map(smooth, prices)
fn highs(prices: dict<str, f64>) -> dict<str, f64> => map(cumulative_max, prices)
fn before(prices: dict<str, f64>) -> dict<str, f64> => map(lag, prices)
fn changes(prices: dict<str, f64>) -> dict<str, f64> => map(dedup, prices)
fn flags(prices: dict<str, f64>) -> dict<str, bool> => map(above, prices)

/**
When an instrument returns, its weighted mean, sum and high start with its new
price. The instrument that stayed keeps its running values.

Status:
    proposed

Rules:
    STDSTREAM-33, STDSTREAM-5, STDSTREAM-19, STDSTREAM-23
*/
test a_key_that_returns_starts_anew {
    assert eval smoothed(prices: [
        {"a": 1.0, "b": 8.0},
        delta<dict<str, f64>>(updated: {"a": 4.0}),
        delta<dict<str, f64>>(removed: {"a",}),
        delta<dict<str, f64>>(updated: {"b": 2.0}),
        delta<dict<str, f64>>(updated: {"a": 8.0}),
        delta<dict<str, f64>>(updated: {"a": 2.0}),
    ]) == [
        {"a": 1.0, "b": 8.0},
        {"a": 3.0, "b": 8.0},
        {"b": 8.0},
        {"b": 4.0},
        {"a": 8.0, "b": 4.0},
        {"a": 4.0, "b": 4.0},
    ]
    assert eval totals(prices: [
        {"a": 1.0, "b": 10.0},
        delta<dict<str, f64>>(updated: {"a": 2.0}),
        delta<dict<str, f64>>(removed: {"a",}),
        delta<dict<str, f64>>(updated: {"b": 20.0}),
        delta<dict<str, f64>>(updated: {"a": 4.0}),
    ]) == [{"a": 1.0, "b": 10.0}, {"a": 3.0, "b": 10.0}, {"b": 10.0}, {"b": 30.0}, {"a": 4.0, "b": 30.0}]
    assert eval highs(prices: [
        {"a": 5.0, "b": 1.0},
        delta<dict<str, f64>>(removed: {"a",}),
        delta<dict<str, f64>>(updated: {"a": 2.0}),
        delta<dict<str, f64>>(updated: {"a": 3.0, "b": 0.5}),
    ]) == [{"a": 5.0, "b": 1.0}, {"b": 1.0}, {"a": 2.0, "b": 1.0}, {"a": 3.0, "b": 1.0}]
}

/**
On a returning instrument's first tick, lag waits for another value, dedup
publishes even if the value matches the old last value, and hysteresis starts
off between the limits.

Status:
    proposed

Rules:
    STDSTREAM-33, STDSTREAM-16, STDSTREAM-18, STDSTREAM-21
*/
test first_ticks_after_a_return {
    assert eval before(prices: [
        {"a": 1.0},
        delta<dict<str, f64>>(updated: {"a": 2.0}),
        delta<dict<str, f64>>(removed: {"a",}),
        delta<dict<str, f64>>(updated: {"a": 3.0}),
        delta<dict<str, f64>>(updated: {"a": 4.0}),
    ]) == [_, {"a": 1.0}, delta<dict<str, f64>>(removed: {"a",}), _, {"a": 3.0}]
    assert eval changes(prices: [
        {"a": 1.0},
        delta<dict<str, f64>>(updated: {"a": 1.0}),
        delta<dict<str, f64>>(removed: {"a",}),
        delta<dict<str, f64>>(updated: {"a": 1.0}),
    ]) == [{"a": 1.0}, _, delta<dict<str, f64>>(removed: {"a",}), {"a": 1.0}]
    assert eval flags(prices: [
        {"a": 3.0},
        delta<dict<str, f64>>(updated: {"a": 1.5}),
        delta<dict<str, f64>>(removed: {"a",}),
        delta<dict<str, f64>>(updated: {"a": 1.5}),
    ]) == [{"a": true}, {"a": true}, delta<dict<str, bool>>(removed: {"a",}), {"a": false}]
}

=== tests/testing.hgl
module std_tests.testing

use std.testing::{tick_offsets, tick_times, tick_values}

# Rejection case, STDTESTING-1 (agreed): std.testing does not export close.
# expect-error(name, "import.unknown_name")
use std.testing::{close}

struct Quote {
    bid: f64
    ask: f64
}

fn doubled(value: i64) -> i64 => value * 2

fn above_ten(value: i64) -> i64 {
    when {
        if value > 10 { return value }
    }
}

fn copied_quote(value: Quote) -> Quote {
    when { return delta_value(value) }
}

fn copied_counts(value: dict<str, i64>) -> dict<str, i64> {
    when { return delta_value(value) }
}

fn copied_optional(value: i64?) -> i64? {
    when { return delta_value(value) }
}

# Rejection case, STDTESTING-2: a list of values is no trace.
const fn values_of_a_list() -> list<i64> {
    # expect-error(type, "type.mismatch")
    return tick_values([7])
}

/**
All three exports read the same trace.
Each tick gives one member. A silent cycle, leading or between ticks, gives
none, and a value equal to the one before gives its own.

Status:
    STDTESTING-1 agreed
    STDTESTING-3 proposed

Rules:
    STDTESTING-1, STDTESTING-3
*/
test one_member_for_each_tick {
    let trace = eval doubled(value: [_, 7, _, 7, 9])
    assert tick_values(trace) == [14, 14, 18]
    assert tick_times(trace) == [earliest_start + 1us, earliest_start + 3us, earliest_start + 4us]
    assert tick_offsets(trace) == [1us, 3us, 4us]
}

/**
A cycle in which the function ran and published nothing gives no member.

Rules:
    STDTESTING-3

Status:
    proposed
*/
test a_silent_evaluation_gives_no_member {
    let trace = eval above_ten(value: [5, 12, 6, 14])
    assert tick_values(trace) == [12, 14]
    assert tick_offsets(trace) == [1us, 3us]
}

/**
An empty trace gives an empty list, whatever the run's start.

Rules:
    STDTESTING-3

Status:
    proposed
*/
test an_empty_trace_gives_empty_lists {
    let trace = eval doubled(value: [])
    assert tick_values(trace) == []
    assert tick_times(trace) == []
    assert tick_offsets(trace) == []
    assert tick_offsets{origin: @2026-01-05T09:00:00Z}(trace) == []
}

/**
A tick of a struct or a dictionary is given as its change alone.

Rules:
    STDTESTING-4

Status:
    proposed
*/
test a_tick_is_given_as_its_delta {
    assert tick_values(eval copied_quote(value: [Quote(bid: 1.0, ask: 2.0), delta<Quote>(ask: 3.0)]))
        == [delta<Quote>(bid: 1.0, ask: 2.0), delta<Quote>(ask: 3.0)]
    assert tick_values(eval copied_counts(value: [{"a": 1}, delta<dict<str, i64>>(updated: {"b": 2})]))
        == [delta<dict<str, i64>>(updated: {"a": 1}), delta<dict<str, i64>>(updated: {"b": 2})]
}

/**
A published null is a tick, and has its member.

Rules:
    STDTESTING-3, STDTESTING-4

Status:
    proposed
*/
test a_published_null_has_a_member {
    let trace = eval copied_optional(value: [7, null, _, 9])
    assert tick_offsets(trace) == [0us, 1us, 3us]
    assert tick_values(trace) == [delta<i64?>(value: 7), delta<i64?>(), delta<i64?>(value: 9)]
}

/**
The times are instants, whatever start the run has.

Rules:
    STDTESTING-5

Status:
    proposed
*/
test times_are_instants {
    assert tick_times(eval{start: @2026-01-05T09:00:00Z} doubled(value: [0s: 7, 2s: 9]))
        == [@2026-01-05T09:00:00Z, @2026-01-05T09:00:02Z]
    assert tick_times(eval doubled(value: [0s: 7, 2s: 9])) == [earliest_start, earliest_start + 2s]
}

/**
Offsets are counted from the run's start and not from the first tick. The
start is `earliest_start` unless it is given.

Rules:
    STDTESTING-6

Status:
    proposed
*/
test offsets_are_from_the_start_of_the_run {
    assert tick_offsets(eval doubled(value: [1s: 7, 3s: 9])) == [1s, 3s]
    let opened = @2026-01-05T09:00:00Z
    assert tick_offsets{origin: opened}(eval{start: opened} doubled(value: [1s: 7, 3s: 9])) == [1s, 3s]
}

/**
`origin` is taken as it is given: an instant after a tick gives a negative
offset, and a start left out is not found from the trace.

Rules:
    STDTESTING-7

Status:
    proposed
*/
test an_origin_is_used_as_given {
    let trace = eval{start: @2026-01-05T09:00:00Z} doubled(value: [0s: 7, 2s: 9])
    assert tick_offsets{origin: @2026-01-05T09:00:01Z}(trace) == [-1s, 1s]
    assert tick_offsets(trace) == [
        @2026-01-05T09:00:00Z - earliest_start,
        @2026-01-05T09:00:02Z - earliest_start,
    ]
}

/**
A trace is an ordinary value, so a written list of tuples serves as one.

Rules:
    STDTESTING-2

Status:
    proposed
*/
test a_written_list_of_tuples_is_a_trace {
    let opened = @2026-01-05T09:00:00Z
    let written = [(opened, 7), (opened + 2s, 9)]
    assert tick_values(written) == [7, 9]
    assert tick_times(written) == [opened, opened + 2s]
    assert tick_offsets{origin: opened}(written) == [0s, 2s]
}

/**
A written list whose times are out of order keeps its order: it is neither
sorted nor rejected.

Rules:
    STDTESTING-3

Status:
    proposed
*/
test a_written_list_keeps_its_order {
    let opened = @2026-01-05T09:00:00Z
    let written = [(opened + 2s, 9), (opened, 7)]
    assert tick_values(written) == [9, 7]
    assert tick_times(written) == [opened + 2s, opened]
    assert tick_offsets{origin: opened}(written) == [2s, 0s]
}

=== tests/text.hgl
module std_tests.text

use std.text::{contains, find, lower, split, starts_with, trim}
use std.text as module_text

fn divided(text: str) -> list<str> => split(text, ",")

fn divided_at(text: str, separator: str) -> list<str> => split(text, separator)

# The separator comes through a parameter, so the guard is checked as the
# program runs and not where the call is compiled (FN-20).
const fn split_at(text: str, separator: str) -> list<str> => split(text, separator)

# Rejection case, STDTEXT-8: `split_text` is private, so no other module can
# call it past the check.
const fn split_unchecked(text: str) -> list<str> {
    # expect-error(module, "import.private")
    return module_text::split_text(text, "")
}

fn sought_at(text: str, sought: str) -> i64? => find(text, sought)

fn octets_sought_at(data: bytes, sought: bytes) -> i64? => find(data, sought)

fn holds(text: str, sought: str) -> bool => contains(text, sought)

fn starts(text: str, prefix: str) -> bool => starts_with(text, prefix)

fn trimmed(text: str) -> str => trim(text)

fn lowered(text: str) -> str => lower(text)

# The text before the first separator only, which `split` cannot give alone.
const fn key_of(setting: str) -> str? {
    let at = find(setting, "=")
    if at == null { return null }
    return trim(setting[0:at])
}

# A type of this module's own, which `find` takes once it has a candidate.
struct Word { text: str }

impl const fn find(sequence: Word, sought: Word) -> i64? => find(sequence.text, sought.text)

const fn octets(text: str) -> bytes => convert<bytes>(text)

fn first_end(before: bytes, after: bytes, left: bytes, right: bytes) -> i64? =>
    find(sequence: before + after, sought: left + right)

fn reply(chunk: bytes) -> bytes {
    state data: bytes = convert<bytes>("")
    when modified(chunk) {
        let pending = data + chunk
        if len(pending) >= 4 {
            let size = convert<i64>(pending[:4])
            if size >= 0 && size <= len(pending) - 4 {
                let end = 4 + size
                data = pending[end:]
                return pending[4:end]
            }
        }
        data = pending
    }
}

# Rejection cases, STDTEXT-18: the natives are private.
const fn find_unchecked(text: str) -> i64? {
    # expect-error(module, "import.private")
    return module_text::find_text(text, "a")
}

const fn find_bytes_unchecked(data: bytes) -> i64? {
    # expect-error(module, "import.private")
    return module_text::find_bytes(data, data)
}

const fn trim_unchecked(text: str) -> str {
    # expect-error(module, "import.private")
    return module_text::trim_text(text)
}

const fn lower_unchecked(text: str) -> str {
    # expect-error(module, "import.private")
    return module_text::lower_text(text)
}

/**
The fields are the texts between the separators, in order. An empty field is
kept: between two separators, before the first and after the last. An empty
text is one empty field.

Status:
    proposed

Rules:
    STDTEXT-1, STDTEXT-2
*/
test split_keeps_every_field {
    assert split("ABC,10.5", ",") == ["ABC", "10.5"]
    assert split("A,,7", ",") == ["A", "", "7"]
    assert split("a,", ",") == ["a", ""]
    assert split(",", ",") == ["", ""]
    assert split("", ",") == [""]
    assert split("abc", ",") == ["abc"]
}

/**
Core's `join` with the same separator gives the text back. It joins two units,
so it is an integration test: `hgl test --target hgraph --integration-only`.

Status:
    proposed

Rules:
    STDTEXT-2
*/
integration_test split_is_undone_by_join {
    assert join{separator: ","}(split("ABC,10.5", ",")) == "ABC,10.5"
    assert join{separator: ","}(split(",a,,", ",")) == ",a,,"
    assert join{separator: ","}(split("", ",")) == ""
    assert join{separator: "aa"}(split("aaaaa", "aa")) == "aaaaa"
}

/**
The search starts at the left and matches do not overlap. A separator longer
than one character divides where all of it stands.

Status:
    proposed

Rules:
    STDTEXT-3
*/
test split_matches_from_the_left_without_overlap {
    assert split("aaa", "aa") == ["", "a"]
    assert split("aaaa", "aa") == ["", "", ""]
    assert split("a::b:c", "::") == ["a", "b:c"]
    assert split("ab", "abc") == ["ab"]
}

/**
Text is matched as written, characters outside ASCII among it: no pattern, no
change of case, no Unicode normalisation and no quoting.

Status:
    proposed

Rules:
    STDTEXT-5, STDTEXT-6
*/
test split_matches_text_as_written {
    assert split("é=ü", "=") == ["é", "ü"]
    assert split("a→b", "→") == ["a", "b"]
    assert split("a.b", ".") == ["a", "b"]
    assert split("aXbxc", "x") == ["aXb", "c"]
    # U+00E9 does not match the same letter written as two code points.
    assert split("e\u{301}", "é") == ["e\u{301}"]
    assert split("\"a,b\"", ",") == ["\"a", "b\""]
}

/**
An empty separator fails, whatever the text.

Status:
    proposed

Rules:
    STDTEXT-4
*/
test split_fails_on_an_empty_separator {
    assert raises("std.text.separator") { split_at("abc", "") }
    assert raises("std.text.separator") { split_at("", "") }
}

/**
On a connection `split` writes at each tick of its text, an equal result
included, a shorter list after a longer one, and is silent where the text is.

Status:
    proposed

Rules:
    STDTEXT-7
*/
test split_lifts_onto_a_connection {
    assert eval divided(text: ["a,b", "a,b", _, "c", ""]) ==
        [["a", "b"], ["a", "b"], _, ["c"], [""]]
}

/**
The separator may be a connection. Nothing is written until both are valid, and
a tick of the separator alone divides the held text again.

Status:
    proposed

Rules:
    STDTEXT-7
*/
test split_follows_its_separator {
    assert eval divided_at(text: ["a,b;c", _, _], separator: [_, ",", ";"]) ==
        [_, ["a", "b;c"], ["a,b", "c"]]
}

/**
An empty separator on a connection fails at its tick.

Status:
    proposed

Rules:
    STDTEXT-4, STDTEXT-7
*/
test split_fails_when_its_separator_becomes_empty {
    assert raises("std.text.separator") {
        eval divided_at(text: ["a,b", _], separator: [",", ""])
    }
}

/**
`find` counts Unicode code points.

Status:
    proposed

Rules:
    STDTEXT-12
*/
test positions_count_characters {
    assert find("é=7", "=") == 1
    assert find("→😀é", "é") == 2
}

/**
`find` gives the first match, or null, and finds an empty text at 0.

Status:
    proposed

Rules:
    STDTEXT-13
*/
test find_gives_the_first_match {
    assert find("path=a=b", "=") == 4
    assert find("aXbxc", "x") == 3
    assert find("abc", "x") == null
    assert find("abc", "abcd") == null
    assert find("abc", "") == 0
    assert find("", "") == 0
    assert find("", "a") == null
}

/**
In `bytes` a position counts octets, also behind characters of several octets.

Status:
    proposed

Rules:
    STDTEXT-12, STDTEXT-13, STDTEXT-16
*/
test find_in_bytes_counts_octets {
    assert find(octets("é=7"), octets("=")) == 2
    assert find(octets("→😀é"), octets("é")) == 7
    assert find(octets("path=a=b"), octets("=")) == 4
    assert find(octets("a\r\nb\r\n"), octets("\r\n")) == 1
    assert find(octets("aab"), octets("ab")) == 1
    assert find(octets("abc"), octets("B")) == null
    assert find(octets("abc"), octets("abcd")) == null
    assert find(octets("abc"), octets("abc")) == 0
    assert find(octets("abc"), octets("")) == 0
    assert find(octets(""), octets("")) == 0
    assert find(octets(""), octets("a")) == null
}

/**
The first header terminator can start in one received block and end in the
next. The sought bytes can also span blocks.

Status:
    proposed

Rules:
    STD-32, STDTEXT-12, STDTEXT-13
*/
test find_in_bytes_across_blocks {
    assert eval first_end(
        before: [octets("é\r\n\r"), octets("é\r\n\r")],
        after: [octets("\n\r\n\r\n"), octets("X")],
        left: [octets("\r\n"), _], right: [octets("\r\n"), _]) == [2, null]
}

/**
A receiver holds incoming bytes until a four-octet length and its payload are
complete. It keeps the beginning of the next message for the following tick.

Status:
    proposed

Rules:
    STD-32
*/
test reply_reads_a_length_and_message_from_buffered_bytes {
    let header = convert<bytes>{size: 4}(3)
    assert eval reply(chunk: [header[:2], header[2:] + octets("a"),
        octets("bc") + header + octets("d"), octets("ef")]) == [_, _, octets("abc"), octets("def")]
}

/**
A type of a program's own takes `find` once it has a candidate.

Status:
    proposed

Rules:
    STDTEXT-23
*/
test find_takes_a_type_of_a_programs_own {
    assert find(Word(text: "path=a"), Word(text: "=")) == 4
    assert find(Word(text: "path"), Word(text: "=")) == null
}

/**
`contains` is true where `find` gives a position, and `starts_with` where it
gives 0: both for an empty second argument.

Status:
    proposed

Rules:
    STDTEXT-14
*/
test contains_and_starts_with_follow_find {
    assert contains("abc", "bc")
    assert contains("abc", "")
    assert contains("", "")
    assert !contains("", "a")
    assert !contains("abc", "cb")
    assert starts_with("abc", "ab")
    assert starts_with("abc", "")
    assert !starts_with("abc", "b")
    assert !starts_with("ab", "abc")
    assert starts_with("éclair", "éc")
    assert !starts_with("éêclair", "ê")
}

/**
Text is searched as written: no pattern, no change of case and no Unicode
normalisation.

Status:
    proposed

Rules:
    STDTEXT-16
*/
test find_matches_text_as_written {
    assert find("ab.c", ".") == 2
    assert !contains("abc", "B")
    assert !starts_with("Abc", "a")
    # U+00E9 does not match the same letter written as two code points.
    assert find("e\u{301}", "é") == null
}

/**
`trim` takes the white space off both ends and leaves what is inside. All of
Unicode's `White_Space` is white space, and nothing else is.

Status:
    proposed

Rules:
    STDTEXT-15
*/
test trim_takes_white_space_off_both_ends {
    assert trim("  ABC ") == "ABC"
    assert trim("\t A B\u{a0}\r\n") == "A B"
    assert trim("é ") == "é"
    assert trim("ABC") == "ABC"
    assert trim(" ") == ""
    assert trim("") == ""
    let spaces = "\t\n\u{b}\u{c}\r \u{85}\u{a0}\u{1680}\u{2000}\u{2001}\u{2002}\u{2003}\u{2004}\u{2005}\u{2006}\u{2007}\u{2008}\u{2009}\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}"
    assert trim(spaces) == ""
    assert trim(join{separator: ""}([spaces, "a", spaces])) == "a"
    # U+200B, U+180E and U+FEFF are not white space, nor are U+001F and U+2060.
    for other in ["\u{200b}a", "\u{180e}a", "\u{feff}a", "\u{1f}a", "\u{2060}a", "a\u{200b}"] {
        assert trim(other) == other
    }
}

/**
A setting is divided at its first separator only.

Status:
    proposed

Rules:
    STDTEXT-13, STDTEXT-15
*/
test find_slice_and_trim_read_a_setting {
    assert key_of("path = a=b") == "path"
    assert key_of("path") == null
}

/**
On connections `find`, `contains` and `starts_with` write at each tick of an
input, null and an equal result included.

Status:
    proposed

Rules:
    STDTEXT-17
*/
test find_lifts_onto_connections {
    assert eval sought_at(text: ["a=1", "b", _], sought: ["=", _, ""]) == [1, null, 0]
    assert eval sought_at(text: ["a=1", _, "b=2"], sought: ["=", _, _]) == [1, _, 1]
    assert eval octets_sought_at(data: [octets("é=1"), octets("b"), _], sought: [octets("="), _, octets("")]) ==
        [2, null, 0]
    assert eval octets_sought_at(data: [octets("a=1"), _, octets("b=2")], sought: [octets("="), _, _]) == [1, _, 1]
    assert eval holds(text: ["ab", "b", _, "a"], sought: ["b", _, _, _]) == [true, true, _, false]
    assert eval starts(text: ["ab", _, "ac"], prefix: [_, "a", _]) == [_, true, true]
}

/**
On a connection `trim` and `lower` write at each tick, an equal result
included, and are silent where the text is.

Status:
    proposed

Rules:
    STDTEXT-17
*/
test trim_and_lower_lift_onto_a_connection {
    assert eval trimmed(text: [" a", "a ", _, " "]) == ["a", "a", _, ""]
    assert eval lowered(text: ["BUY", "Buy", _, "SELL"]) == ["buy", "buy", _, "sell"]
}

/**
`lower` follows Unicode's full mapping, in and outside ASCII, and beyond the
first 65,536 characters. A character with no lower case stays.

Status:
    proposed

Rules:
    STDTEXT-19
*/
test lower_maps_all_of_unicode {
    assert lower("Buy") == "buy"
    assert lower("ÉCOLE") == "école"
    assert lower("") == ""
    assert lower("a1→") == "a1→"
    assert lower("ĀāŸǅ") == "āāÿǆ"
    assert lower("ⱯꞍ") == "ɐɥ"
    assert lower("𐐀") == "𐐨"
    # U+A7DD is new in Unicode 18.0.0.
    assert lower("\u{a7dd}") == "\u{277}"
    # One character becomes two.
    assert lower("İ") == "i\u{307}"
}

/**
A Greek capital sigma is `ς` after a letter with none following, and `σ`
elsewhere. What Unicode calls case-ignorable, an apostrophe or an accent, is
passed over on both sides.

Status:
    proposed

Rules:
    STDTEXT-20
*/
test lower_knows_a_final_sigma {
    assert lower("ΟΔΟΣ") == "οδος"
    assert lower("ΣΑΣ Σ") == "σας σ"
    assert lower("Σ") == "σ"
    assert lower("ΑΣΣ") == "ασς"
    assert lower("ΑΣ.") == "ας."
    assert lower("Α'Σ'") == "α'ς'"
    assert lower("ΑΣ'Α") == "ασ'α"
    assert lower("Α\u{301}Σ\u{301}") == "α\u{301}ς\u{301}"
    assert lower("1Σ") == "1σ"
    # Skip U+02B0 and U+0345 on either side even though both are cased.
    assert lower("\u{2b0}Σ") == "\u{2b0}σ"
    assert lower("\u{345}Σ") == "\u{345}σ"
    assert lower("ΑΣ\u{2b0}") == "ας\u{2b0}"
    assert lower("ΑΣ\u{345}") == "ας\u{345}"
    assert lower("Α\u{345}Σ\u{2b0}") == "α\u{345}ς\u{2b0}"
    assert lower("ΑΣ\u{345}Α") == "ασ\u{345}α"
}

/**
The mappings that Unicode has for one language are not used: Turkish and Azeri
would give `ı` for `I`, and Lithuanian a dot kept above an accent.

Status:
    proposed

Rules:
    STDTEXT-21
*/
test lower_follows_no_language {
    assert lower("I") == "i"
    assert lower("I\u{307}") == "i\u{307}"
    assert lower("Ì") == "ì"
}

/**
It is no case folding: `ß` stays, and is not `ss`.

Status:
    proposed

Rules:
    STDTEXT-22
*/
test lower_is_no_case_folding {
    assert lower("ß") == "ß"
    assert lower("ẞ") == "ß"
    assert lower("SS") == "ss"
    assert lower("ς") == "ς"
}
