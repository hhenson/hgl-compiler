// Core's native scalar operators of numbers and of the ordered types
// (`hgl/native/scalar_operators.hgl`, core's numeric contract NUM-1 to
// NUM-12, NUM-14 and its scalar contract OPS-2, OPS-3, OPS-5): checked `i64`
// arithmetic, `f64` and mixed arithmetic, `sqrt` of `f64`, every division of
// numbers under its zero policy, numeric equality with its tolerances, order
// and the four-way comparison, and the Boolean forms. The other scalar types'
// operators are in temporal.h and text.h, and the conversions in
// conversions.h.
//
// Each is a function named as the hgraph target's emitter names the candidate
// it is (crates/hgl_hgraph, `names::native_candidate`): the operator's name,
// then the type of each parameter, each after a `_`, `add__i64_i64` for
// `native impl const fn add_(lhs: i64, rhs: i64) -> i64`. A candidate with
// a generic type parameter is a function template, `lt__T_T<T>`, which the
// generated code calls with the type it instances. The candidates of a
// division that differ only in the zero policy they require, and so in
// what they give, are one template whose argument is the policy (NUM-9:
// "`zero` is a generic value parameter of the candidates that declare
// it"). One that can fail takes the place it is called from last, which
// its failure carries (failure.h); the generated code leaves it to its
// default.
#pragma once

#include <hglrt/failure.h>
#include <hglrt/values.h>

#include <algorithm>
#include <cmath>
#include <compare>
#include <concepts>
#include <limits>
#include <source_location>
#include <type_traits>

/// Marks an out-of-line failure or cold slow path as unlikely to be taken, so
/// callers keep it off the hot path of inlined scalar operators.
#if defined(__has_cpp_attribute)
#if __has_cpp_attribute(gnu::cold)
#define HGLRT_COLD [[gnu::cold]]
#else
#define HGLRT_COLD
#endif
#else
#define HGLRT_COLD
#endif

namespace hglrt {

namespace detail {

// GCC's and clang's overflow builtins are used here and nowhere else, so that
// a compiler without them changes this section alone (`src/numbers.h` reuses
// these for duration and tenor counts).

/// Computes `lhs + rhs` into `out`; returns true on signed 64-bit overflow.
inline bool add_overflow(i64 lhs, i64 rhs, i64& out) noexcept {
    return __builtin_add_overflow(lhs, rhs, &out);
}

/// Computes `lhs - rhs` into `out`; returns true on signed 64-bit overflow.
inline bool sub_overflow(i64 lhs, i64 rhs, i64& out) noexcept {
    return __builtin_sub_overflow(lhs, rhs, &out);
}

/// Computes `lhs * rhs` into `out`; returns true on signed 64-bit overflow.
inline bool mul_overflow(i64 lhs, i64 rhs, i64& out) noexcept {
    return __builtin_mul_overflow(lhs, rhs, &out);
}

/// Fails with `numeric.out_of_range` (NUM-2: "An unrepresentable i64 result
/// produces an HGL error with code `numeric.out_of_range`").
[[noreturn]] HGLRT_COLD void fail_i64_out_of_range(std::source_location where);

/// The least `f64` above every `i64`, 2^63. Its negation is the least `i64`.
inline constexpr f64 i64_upper_bound = 0x1p63;

} // namespace detail

// ---- i64 arithmetic (NUM-1, NUM-2) ---------------------------------------
//
// NUM-2: "An unrepresentable i64 result produces an HGL error with code
// `numeric.out_of_range`; it neither wraps nor silently promotes."

/// `add_(lhs: i64, rhs: i64) -> i64`: the sum, checked (NUM-2).
inline i64 add__i64_i64(i64 lhs, i64 rhs, std::source_location where = std::source_location::current()) {
    i64 out = 0;
    if (detail::add_overflow(lhs, rhs, out)) [[unlikely]] {
        detail::fail_i64_out_of_range(where);
    }
    return out;
}

/// `sub_(lhs: i64, rhs: i64) -> i64`: the difference, checked (NUM-2).
inline i64 sub__i64_i64(i64 lhs, i64 rhs, std::source_location where = std::source_location::current()) {
    i64 out = 0;
    if (detail::sub_overflow(lhs, rhs, out)) [[unlikely]] {
        detail::fail_i64_out_of_range(where);
    }
    return out;
}

/// `mul_(lhs: i64, rhs: i64) -> i64`: the product, checked (NUM-2).
inline i64 mul__i64_i64(i64 lhs, i64 rhs, std::source_location where = std::source_location::current()) {
    i64 out = 0;
    if (detail::mul_overflow(lhs, rhs, out)) [[unlikely]] {
        detail::fail_i64_out_of_range(where);
    }
    return out;
}

/// `neg_(value: i64) -> i64`: the negation, checked: that of the least `i64`
/// is out of range (NUM-1, NUM-2).
inline i64 neg__i64(i64 value, std::source_location where = std::source_location::current()) {
    if (value == std::numeric_limits<i64>::min()) [[unlikely]] {
        detail::fail_i64_out_of_range(where);
    }
    return -value;
}

// ---- f64 arithmetic (NUM-1, NUM-2, NUM-14) -------------------------------
//
// NUM-2: "Floating arithmetic rounds to binary64 and preserves IEEE special
// values, including signed zero and overflow infinity." None fails.

/// `add_(lhs: f64, rhs: f64) -> f64`: the IEEE sum.
inline f64 add__f64_f64(f64 lhs, f64 rhs) noexcept { return lhs + rhs; }

/// `sub_(lhs: f64, rhs: f64) -> f64`: the IEEE difference.
inline f64 sub__f64_f64(f64 lhs, f64 rhs) noexcept { return lhs - rhs; }

/// `mul_(lhs: f64, rhs: f64) -> f64`: the IEEE product.
inline f64 mul__f64_f64(f64 lhs, f64 rhs) noexcept { return lhs * rhs; }

/// `neg_(value: f64) -> f64`: the IEEE negation, which keeps NaN and turns
/// the sign of a zero (NUM-1).
inline f64 neg__f64(f64 value) noexcept { return -value; }

/// `sqrt(value: f64) -> f64`: the IEEE correctly rounded square root, which
/// gives NaN for values below zero or NaN, preserves `-0.0` and `+inf`, and
/// never fails (NUM-14).
inline f64 sqrt_f64(f64 value) noexcept { return std::sqrt(value); }

// ---- Mixed arithmetic (NUM-1, NUM-2) -------------------------------------
//
// Core forwards reversed addition and multiplication. Every integer up
// to 2^53 in magnitude is exact, so only larger ones need the slow path.
namespace detail {
inline bool large_integer(i64 n) noexcept {
    constexpr i64 limit = i64{1} << 53;
    return n < -limit || n > limit;
}

/// Add x to n (or to its exact negation for x - n).
HGLRT_COLD f64 mixed_sum(i64 n, f64 x, bool negate) noexcept;
/// Multiply before rounding either operand.
HGLRT_COLD f64 mixed_product(i64 n, f64 x) noexcept;
/// Divide n by x, or x by n in reverse order, for a nonzero divisor.
HGLRT_COLD f64 mixed_quotient(i64 n, f64 x, bool reverse) noexcept;
} // namespace detail

/// `add_(lhs: i64, rhs: f64) -> f64`.
inline f64 add__i64_f64(i64 lhs, f64 rhs) noexcept {
    if (detail::large_integer(lhs)) [[unlikely]] {
        return detail::mixed_sum(lhs, rhs, false);
    }
    return static_cast<f64>(lhs) + rhs;
}

/// `sub_(lhs: i64, rhs: f64) -> f64`.
inline f64 sub__i64_f64(i64 lhs, f64 rhs) noexcept {
    if (detail::large_integer(lhs)) [[unlikely]] {
        return detail::mixed_sum(lhs, -rhs, false);
    }
    return static_cast<f64>(lhs) - rhs;
}

/// `sub_(lhs: f64, rhs: i64) -> f64`.
inline f64 sub__f64_i64(f64 lhs, i64 rhs) noexcept {
    if (detail::large_integer(rhs)) [[unlikely]] {
        return detail::mixed_sum(rhs, lhs, true);
    }
    return lhs - static_cast<f64>(rhs);
}

/// `mul_(lhs: i64, rhs: f64) -> f64`.
inline f64 mul__i64_f64(i64 lhs, f64 rhs) noexcept {
    if (detail::large_integer(lhs)) [[unlikely]] {
        return detail::mixed_product(lhs, rhs);
    }
    return static_cast<f64>(lhs) * rhs;
}

// ---- Division and its zero policy (NUM-1, NUM-3, NUM-9, NUM-12) ----------

/// The members of core's enum `ZeroPolicy` (NUM-3), in its order, which a
/// division's `zero` names. A call gives `zero` as a compile-time constant
/// (NUM-9), and the generated code passes the member it names as the
/// template argument.
enum class ZeroPolicy { ieee, nan, error, fail };

/// The names of core's `ZeroPolicy` (values.h, `EnumNames`).
constexpr EnumNames<ZeroPolicy, 4> hgl_enum(ZeroPolicy) noexcept {
    return {"core::ZeroPolicy",
            {{ZeroPolicy::ieee, "ieee"},
             {ZeroPolicy::nan, "nan"},
             {ZeroPolicy::error, "error"},
             {ZeroPolicy::fail, "fail"}}};
}

namespace detail {
/// What a division whose plain result is `T` gives under `zero`: under
/// `.error`, `result<T, error>` (NUM-9), and otherwise `T`.
template <class T, ZeroPolicy zero>
using divided = std::conditional_t<zero == ZeroPolicy::error, result<T>, T>;

/// The error of a zero divisor under `.error` (NUM-9: "either signed zero
/// divisor produces `err(...)` carrying error code
/// `numeric.division_by_zero`").
HGLRT_COLD error division_by_zero();

/// `lhs / rhs` for a zero `f64` divisor under `.ieee` (NUM-3: signed infinity
/// for finite nonzero numerator, NaN for zero or NaN numerator). Kept out of
/// line so UBSan never sees a raw floating division by zero on the hot path.
HGLRT_COLD f64 divide_by_zero_ieee(f64 lhs, f64 rhs);

/// `lhs / rhs` of two `i64`, `rhs` not zero: the `f64` nearest the exact
/// quotient.
f64 quotient(i64 lhs, i64 rhs);

/// `lhs // rhs` of two `f64`, `rhs` not zero (NUM-1): the floor of the
/// exact quotient of finite operands, and otherwise "the floor of the IEEE
/// quotient".
f64 floor_quotient(f64 lhs, f64 rhs);

/// `lhs % rhs` of two `f64`, `rhs` not zero (NUM-1): the remainder with the
/// divisor's sign of finite operands, and otherwise "what IEEE `fmod`
/// gives: a remainder by an infinity is the numerator as it is, whatever
/// its sign".
f64 floor_remainder(f64 lhs, f64 rhs);

/// Fails with `numeric.division_by_zero` (NUM-3: "The `fail` policy makes a
/// zero divisor an HGL error with code `numeric.division_by_zero`").
[[noreturn]] HGLRT_COLD void fail_division_by_zero(std::source_location where);
} // namespace detail

/// `div_<zero>(lhs: f64, rhs: f64)`: true division (NUM-1). A zero divisor
/// gives what `zero` says (NUM-3): under `.ieee`, the default, "a finite
/// nonzero numerator divided by signed zero produces signed infinity; zero
/// divided by zero produces NaN"; under `.nan` a NaN; under `.fail` a failure
/// coded `numeric.division_by_zero`; and under `.error` an `err` coded so,
/// every other divisor giving `ok` of the quotient (NUM-9).
template <ZeroPolicy zero = ZeroPolicy::ieee>
detail::divided<f64, zero>
div__f64_f64(f64 lhs, f64 rhs,
             [[maybe_unused]] std::source_location where = std::source_location::current()) {
    if (rhs != 0.0) [[likely]] {
        return lhs / rhs;
    }
    if constexpr (zero == ZeroPolicy::error) {
        return std::unexpected(detail::division_by_zero());
    } else if constexpr (zero == ZeroPolicy::fail) {
        detail::fail_division_by_zero(where);
    } else if constexpr (zero == ZeroPolicy::nan) {
        return std::numeric_limits<f64>::quiet_NaN();
    } else {
        return detail::divide_by_zero_ieee(lhs, rhs);
    }
}

/// `div_<zero>(lhs: i64, rhs: i64)`: true division of two `i64`, an `f64`
/// (NUM-1: "`/` defaults to f64"), the binary64 nearest the exact quotient
/// (NUM-2). A zero divisor is as for `div__f64_f64`.
template <ZeroPolicy zero = ZeroPolicy::ieee>
detail::divided<f64, zero>
div__i64_i64(i64 lhs, i64 rhs,
             [[maybe_unused]] std::source_location where = std::source_location::current()) {
    if (rhs == 0) [[unlikely]] {
        if constexpr (zero == ZeroPolicy::error) {
            return std::unexpected(detail::division_by_zero());
        } else if constexpr (zero == ZeroPolicy::fail) {
            detail::fail_division_by_zero(where);
        } else if constexpr (zero == ZeroPolicy::nan) {
            return std::numeric_limits<f64>::quiet_NaN();
        } else {
            return detail::divide_by_zero_ieee(static_cast<f64>(lhs), 0.0);
        }
    }
    return detail::quotient(lhs, rhs);
}

/// Mixed true division rounds once (NUM-2), with zero as for `div__f64_f64`.
template <ZeroPolicy zero = ZeroPolicy::ieee>
detail::divided<f64, zero> div__i64_f64(i64 lhs, f64 rhs,
                                        std::source_location where = std::source_location::current()) {
    if (detail::large_integer(lhs) && rhs != 0.0) [[unlikely]] {
        return detail::mixed_quotient(lhs, rhs, false);
    }
    return div__f64_f64<zero>(static_cast<f64>(lhs), rhs, where);
}

/// `div_<zero>(lhs: f64, rhs: i64)`: true division, under `zero` as for
/// `div__f64_f64`; a zero `i64` divisor is a positive zero.
template <ZeroPolicy zero = ZeroPolicy::ieee>
detail::divided<f64, zero> div__f64_i64(f64 lhs, i64 rhs,
                                        std::source_location where = std::source_location::current()) {
    if (detail::large_integer(rhs)) [[unlikely]] {
        return detail::mixed_quotient(rhs, lhs, true);
    }
    return div__f64_f64<zero>(lhs, static_cast<f64>(rhs), where);
}

/// `floordiv_<zero>(lhs: i64, rhs: i64)`: the quotient rounded toward
/// negative infinity (NUM-1), checked (NUM-2: the least `i64` by `-1` is out
/// of range). It admits `.fail`, the default, and `.error` (NUM-12: its
/// result holds no infinity or NaN). `constexpr`: a struct's template works
/// out a field's size with it (TYPE-10).
template <ZeroPolicy zero = ZeroPolicy::fail>
constexpr detail::divided<i64, zero> floordiv__i64_i64(i64 lhs, i64 rhs,
                                             std::source_location where = std::source_location::current()) {
    static_assert(zero == ZeroPolicy::fail || zero == ZeroPolicy::error,
                  "NUM-12: an i64 floor division admits only .fail and .error");
    if (rhs == 0) [[unlikely]] {
        if constexpr (zero == ZeroPolicy::error) {
            return std::unexpected(detail::division_by_zero());
        } else {
            detail::fail_division_by_zero(where);
        }
    }
    if (lhs == std::numeric_limits<i64>::min() && rhs == -1) [[unlikely]] {
        detail::fail_i64_out_of_range(where);
    }
    i64 whole = lhs / rhs;
    if (lhs % rhs != 0 && ((lhs < 0) != (rhs < 0))) {
        --whole;
    }
    return whole;
}

/// `mod_<zero>(lhs: i64, rhs: i64)`: the remainder that has the divisor's
/// sign when it is not zero (NUM-1). It admits `.fail`, the default, and
/// `.error` (NUM-12). `constexpr`, as `floordiv__i64_i64` is.
template <ZeroPolicy zero = ZeroPolicy::fail>
constexpr detail::divided<i64, zero>
mod__i64_i64(i64 lhs, i64 rhs,
             [[maybe_unused]] std::source_location where = std::source_location::current()) {
    static_assert(zero == ZeroPolicy::fail || zero == ZeroPolicy::error,
                  "NUM-12: an i64 modulo admits only .fail and .error");
    if (rhs == 0) [[unlikely]] {
        if constexpr (zero == ZeroPolicy::error) {
            return std::unexpected(detail::division_by_zero());
        } else {
            detail::fail_division_by_zero(where);
        }
    }
    // C++'s `%` of the least i64 by -1 is undefined; the remainder is 0.
    if (rhs == -1) [[unlikely]] {
        return i64{0};
    }
    i64 remainder = lhs % rhs;
    if (remainder != 0 && ((remainder < 0) != (rhs < 0))) {
        remainder += rhs;
    }
    return remainder;
}

/// `floordiv_<zero>(lhs: f64, rhs: f64)`: the remainder method for finite
/// operands and the floor of the IEEE quotient for non-finite ones (NUM-1).
/// It admits every policy, and defaults to `.ieee` (NUM-12: "Under
/// `.ieee` a floor division or a modulo with an `f64` operand is what IEEE
/// arithmetic makes of the zero divisor"): a zero divisor gives what it
/// gives `div__f64_f64`, `7.0 // 0.0` positive infinity.
template <ZeroPolicy zero = ZeroPolicy::ieee>
detail::divided<f64, zero>
floordiv__f64_f64(f64 lhs, f64 rhs,
                  [[maybe_unused]] std::source_location where = std::source_location::current()) {
    if (rhs == 0.0) [[unlikely]] {
        if constexpr (zero == ZeroPolicy::error) {
            return std::unexpected(detail::division_by_zero());
        } else if constexpr (zero == ZeroPolicy::fail) {
            detail::fail_division_by_zero(where);
        } else if constexpr (zero == ZeroPolicy::nan) {
            return std::numeric_limits<f64>::quiet_NaN();
        } else {
            return detail::divide_by_zero_ieee(lhs, rhs);
        }
    }
    return detail::floor_quotient(lhs, rhs);
}

/// `floordiv_<zero>(lhs: i64, rhs: f64)`: as `floordiv__f64_f64`, the `i64`
/// taken as the `f64` nearest it.
template <ZeroPolicy zero = ZeroPolicy::ieee>
detail::divided<f64, zero> floordiv__i64_f64(i64 lhs, f64 rhs,
                                             std::source_location where = std::source_location::current()) {
    return floordiv__f64_f64<zero>(static_cast<f64>(lhs), rhs, where);
}

/// `floordiv_<zero>(lhs: f64, rhs: i64)`: as `floordiv__f64_f64`.
template <ZeroPolicy zero = ZeroPolicy::ieee>
detail::divided<f64, zero> floordiv__f64_i64(f64 lhs, i64 rhs,
                                             std::source_location where = std::source_location::current()) {
    return floordiv__f64_f64<zero>(lhs, static_cast<f64>(rhs), where);
}

/// `mod_<zero>(lhs: f64, rhs: f64)`: the remainder with the divisor's sign
/// (NUM-1). It admits every policy, and defaults to `.ieee`: a zero divisor
/// gives a NaN under `.ieee` and `.nan`, as IEEE's remainder does
/// (`7.0 % 0.0` is NaN), fails under `.fail`, and is an `err` under
/// `.error`.
template <ZeroPolicy zero = ZeroPolicy::ieee>
detail::divided<f64, zero>
mod__f64_f64(f64 lhs, f64 rhs,
             [[maybe_unused]] std::source_location where = std::source_location::current()) {
    if (rhs == 0.0) [[unlikely]] {
        if constexpr (zero == ZeroPolicy::error) {
            return std::unexpected(detail::division_by_zero());
        } else if constexpr (zero == ZeroPolicy::fail) {
            detail::fail_division_by_zero(where);
        } else {
            return std::numeric_limits<f64>::quiet_NaN();
        }
    }
    return detail::floor_remainder(lhs, rhs);
}

/// `mod_<zero>(lhs: i64, rhs: f64)`: as `mod__f64_f64`, the `i64` taken as
/// the `f64` nearest it.
template <ZeroPolicy zero = ZeroPolicy::ieee>
detail::divided<f64, zero> mod__i64_f64(i64 lhs, f64 rhs,
                                        std::source_location where = std::source_location::current()) {
    return mod__f64_f64<zero>(static_cast<f64>(lhs), rhs, where);
}

/// `mod_<zero>(lhs: f64, rhs: i64)`: as `mod__f64_f64`.
template <ZeroPolicy zero = ZeroPolicy::ieee>
detail::divided<f64, zero> mod__f64_i64(f64 lhs, i64 rhs,
                                        std::source_location where = std::source_location::current()) {
    return mod__f64_f64<zero>(lhs, static_cast<f64>(rhs), where);
}

// ---- Numeric equality (NUM-2, NUM-4, NUM-5, OPS-2) -----------------------
//
// NUM-4: "Plain numeric `==` is exact and `!=` is its complement. Configured
// `==` accepts absolute (`abs`) and relative (`rel`) tolerance, each
// defaulting to zero", and for finite operands closeness is
// `abs(a - b) <= max(abs, rel * max(abs(a), abs(b)))`, decided here exactly.
// A negative or non-finite tolerance fails with `numeric.invalid_tolerance` (NUM-4).
// NUM-5: NaN is close to nothing, an infinity only to the same infinity, and
// the two zeros are equal. NUM-2: an `i64` is never rounded to an `f64` to be
// compared with one. The order `f64` then `i64` is core's own HGL candidate.

namespace detail {
/// Numeric equality with a non-zero or invalid tolerance (NUM-4, NUM-5):
/// validates both tolerances and fails with `numeric.invalid_tolerance` if
/// either is negative or non-finite, then evaluates exact closeness.
bool eq_tolerant(i64 lhs, i64 rhs, f64 abs, f64 rel, std::source_location where);
bool eq_tolerant(f64 lhs, f64 rhs, f64 abs, f64 rel, std::source_location where);
bool eq_tolerant(i64 lhs, f64 rhs, f64 abs, f64 rel, std::source_location where);

/// How the `i64` `lhs` compares with the `f64` `rhs` by their exact values
/// (NUM-2: "Mixed numeric comparison must not first round an i64 operand to
/// f64"); unordered for a NaN.
inline std::partial_ordering compare_exactly(i64 lhs, f64 rhs) noexcept {
    if (std::isnan(rhs)) {
        return std::partial_ordering::unordered;
    }
    if (rhs >= i64_upper_bound) {
        return std::partial_ordering::less;
    }
    if (rhs < -i64_upper_bound) {
        return std::partial_ordering::greater;
    }
    // `rhs` is now in [-2^63, 2^63), so its whole part is an i64.
    const f64 whole = std::trunc(rhs);
    const auto whole_i64 = static_cast<i64>(whole);
    if (lhs != whole_i64) {
        return lhs < whole_i64 ? std::partial_ordering::less : std::partial_ordering::greater;
    }
    const f64 fraction = rhs - whole;
    if (fraction > 0.0) {
        return std::partial_ordering::less;
    }
    if (fraction < 0.0) {
        return std::partial_ordering::greater;
    }
    return std::partial_ordering::equivalent;
}

/// How the `f64` `lhs` compares with the `i64` `rhs`, exactly.
inline std::partial_ordering compare_exactly(f64 lhs, i64 rhs) noexcept {
    return 0 <=> compare_exactly(rhs, lhs);
}

/// TYPE-1, OPS-2: compare each byte as an unsigned octet.
inline std::strong_ordering compare_octets(const bytes& lhs, const bytes& rhs) {
    return lhs <=> rhs;
}
} // namespace detail

/// `eq_(lhs: i64, rhs: i64, abs: f64 = 0.0, rel: f64 = 0.0) -> bool`.
inline bool eq__i64_i64_f64_f64(i64 lhs, i64 rhs, f64 abs = 0.0, f64 rel = 0.0,
                                std::source_location where = std::source_location::current()) {
    if (abs == 0.0 && rel == 0.0) [[likely]] {
        return lhs == rhs;
    }
    return detail::eq_tolerant(lhs, rhs, abs, rel, where);
}

/// `ne_(lhs: i64, rhs: i64, abs: f64 = 0.0, rel: f64 = 0.0) -> bool`: the
/// complement of `eq_` under the same options.
inline bool ne__i64_i64_f64_f64(i64 lhs, i64 rhs, f64 abs = 0.0, f64 rel = 0.0,
                                std::source_location where = std::source_location::current()) {
    return !eq__i64_i64_f64_f64(lhs, rhs, abs, rel, where);
}

/// `eq_(lhs: f64, rhs: f64, abs: f64 = 0.0, rel: f64 = 0.0) -> bool`.
inline bool eq__f64_f64_f64_f64(f64 lhs, f64 rhs, f64 abs = 0.0, f64 rel = 0.0,
                                std::source_location where = std::source_location::current()) {
    if (abs == 0.0 && rel == 0.0) [[likely]] {
        return lhs == rhs;
    }
    return detail::eq_tolerant(lhs, rhs, abs, rel, where);
}

/// `ne_(lhs: f64, rhs: f64, abs: f64 = 0.0, rel: f64 = 0.0) -> bool`.
inline bool ne__f64_f64_f64_f64(f64 lhs, f64 rhs, f64 abs = 0.0, f64 rel = 0.0,
                                std::source_location where = std::source_location::current()) {
    return !eq__f64_f64_f64_f64(lhs, rhs, abs, rel, where);
}

/// `eq_(lhs: i64, rhs: f64, abs: f64 = 0.0, rel: f64 = 0.0) -> bool`.
inline bool eq__i64_f64_f64_f64(i64 lhs, f64 rhs, f64 abs = 0.0, f64 rel = 0.0,
                                std::source_location where = std::source_location::current()) {
    if (abs == 0.0 && rel == 0.0) [[likely]] {
        return detail::compare_exactly(lhs, rhs) == std::partial_ordering::equivalent;
    }
    return detail::eq_tolerant(lhs, rhs, abs, rel, where);
}

/// `ne_(lhs: i64, rhs: f64, abs: f64 = 0.0, rel: f64 = 0.0) -> bool`.
inline bool ne__i64_f64_f64_f64(i64 lhs, f64 rhs, f64 abs = 0.0, f64 rel = 0.0,
                                std::source_location where = std::source_location::current()) {
    return !eq__i64_f64_f64_f64(lhs, rhs, abs, rel, where);
}

// ---- Equality, order and comparison of one type (OPS-2, OPS-3, NUM-6) ----

/// `eq_<T>(lhs: T, rhs: T) -> bool`: the language's equality of two values
/// of one type (OPS-2), which is C++'s `==` of what the target writes: a
/// NaN is equal to nothing, a list or a tuple is equal position by
/// position, and a struct the compiler writes is equal field by field.
template <std::equality_comparable T>
bool eq__T_T(const T& lhs, const T& rhs) {
    return lhs == rhs;
}

/// `ne_<T>(lhs: T, rhs: T) -> bool`: the complement of `eq_<T>`.
template <std::equality_comparable T>
bool ne__T_T(const T& lhs, const T& rhs) {
    return !(lhs == rhs);
}

/// The types core's order candidates admit (`requires T in {i64, f64, str,
/// bool, date, time, datetime, civil_datetime, duration}`). `str` is ordered
/// by its bytes, which is the order of its code points; `false` is before
/// `true`; a temporal value by its time.
template <class T>
concept ordered = std::same_as<T, i64> || std::same_as<T, f64> || std::same_as<T, str> ||
                  std::same_as<T, bool> || std::same_as<T, date> || std::same_as<T, time> ||
                  std::same_as<T, datetime> || std::same_as<T, civil_datetime> || std::same_as<T, duration>;

/// `lt_<T>(lhs: T, rhs: T) -> bool` (OPS-2): false where either is a NaN
/// (NUM-6: an unordered pair is no `less`).
template <ordered T>
bool lt__T_T(const T& lhs, const T& rhs) {
    return lhs < rhs;
}

/// `le_<T>(lhs: T, rhs: T) -> bool` (OPS-2, NUM-6).
template <ordered T>
bool le__T_T(const T& lhs, const T& rhs) {
    return lhs <= rhs;
}

/// `gt_<T>(lhs: T, rhs: T) -> bool` (OPS-2, NUM-6).
template <ordered T>
bool gt__T_T(const T& lhs, const T& rhs) {
    return lhs > rhs;
}

/// `ge_<T>(lhs: T, rhs: T) -> bool` (OPS-2, NUM-6).
template <ordered T>
bool ge__T_T(const T& lhs, const T& rhs) {
    return lhs >= rhs;
}

/// The members of core's enum `CmpResult` (OPS-3), in its order: what
/// `<=>` gives.
enum class CmpResult { less, equivalent, greater, unordered };

/// `cmp_outcome_number(value: CmpResult) -> i64` (OPS-12): the member's
/// declared number, 0 through 3 in the order above. Core's comparison
/// defaults read an outcome through this, so no program candidate on
/// `CmpResult` can intercept a default.
constexpr i64 fn_cmp_outcome_number(CmpResult value) noexcept {
    return static_cast<i64>(value);
}

/// The names of core's `CmpResult` (values.h, `EnumNames`).
constexpr EnumNames<CmpResult, 4> hgl_enum(CmpResult) noexcept {
    return {"core::CmpResult",
            {{CmpResult::less, "less"},
             {CmpResult::equivalent, "equivalent"},
             {CmpResult::greater, "greater"},
             {CmpResult::unordered, "unordered"}}};
}

namespace detail {
/// What `<=>` gives for the order `order` (OPS-3, NUM-6).
constexpr CmpResult outcome_of(std::partial_ordering order) noexcept {
    if (order == std::partial_ordering::less) {
        return CmpResult::less;
    }
    if (order == std::partial_ordering::greater) {
        return CmpResult::greater;
    }
    if (order == std::partial_ordering::equivalent) {
        return CmpResult::equivalent;
    }
    return CmpResult::unordered;
}
} // namespace detail

/// `compare_<T>(lhs: T, rhs: T) -> CmpResult` (OPS-3, NUM-6): "A NaN operand
/// yields `unordered`; equivalent numeric values, including opposite signed
/// zeros, yield `equivalent`." Only a number is a NaN, so only a numeric
/// comparison is unordered.
template <ordered T>
CmpResult compare__T_T(const T& lhs, const T& rhs) {
    if (lhs < rhs) {
        return CmpResult::less;
    }
    if (rhs < lhs) {
        return CmpResult::greater;
    }
    return lhs == rhs ? CmpResult::equivalent : CmpResult::unordered;
}

/// `lt_(lhs: bytes, rhs: bytes)` in unsigned octet order (TYPE-1, OPS-2).
inline bool lt__bytes_bytes(const bytes& lhs, const bytes& rhs) { return detail::compare_octets(lhs, rhs) < 0; }
/// `le_(lhs: bytes, rhs: bytes)` in unsigned octet order (TYPE-1, OPS-2).
inline bool le__bytes_bytes(const bytes& lhs, const bytes& rhs) { return detail::compare_octets(lhs, rhs) <= 0; }
/// `gt_(lhs: bytes, rhs: bytes)` in unsigned octet order (TYPE-1, OPS-2).
inline bool gt__bytes_bytes(const bytes& lhs, const bytes& rhs) { return detail::compare_octets(lhs, rhs) > 0; }
/// `ge_(lhs: bytes, rhs: bytes)` in unsigned octet order (TYPE-1, OPS-2).
inline bool ge__bytes_bytes(const bytes& lhs, const bytes& rhs) { return detail::compare_octets(lhs, rhs) >= 0; }
/// The three-way order of two byte sequences (TYPE-1, OPS-2, OPS-3).
inline CmpResult compare__bytes_bytes(const bytes& lhs, const bytes& rhs) {
    return detail::outcome_of(detail::compare_octets(lhs, rhs));
}

// The order of an `i64` and an `f64` (NUM-2: "Mixed numeric comparison must
// not first round an i64 operand to f64"; NUM-6's table): by their exact
// values, and false, or `unordered`, where the `f64` is a NaN.

/// `lt_(lhs: i64, rhs: f64) -> bool`.
inline bool lt__i64_f64(i64 lhs, f64 rhs) noexcept { return detail::compare_exactly(lhs, rhs) < 0; }
/// `lt_(lhs: f64, rhs: i64) -> bool`.
inline bool lt__f64_i64(f64 lhs, i64 rhs) noexcept { return detail::compare_exactly(lhs, rhs) < 0; }
/// `le_(lhs: i64, rhs: f64) -> bool`.
inline bool le__i64_f64(i64 lhs, f64 rhs) noexcept { return detail::compare_exactly(lhs, rhs) <= 0; }
/// `le_(lhs: f64, rhs: i64) -> bool`.
inline bool le__f64_i64(f64 lhs, i64 rhs) noexcept { return detail::compare_exactly(lhs, rhs) <= 0; }
/// `gt_(lhs: i64, rhs: f64) -> bool`.
inline bool gt__i64_f64(i64 lhs, f64 rhs) noexcept { return detail::compare_exactly(lhs, rhs) > 0; }
/// `gt_(lhs: f64, rhs: i64) -> bool`.
inline bool gt__f64_i64(f64 lhs, i64 rhs) noexcept { return detail::compare_exactly(lhs, rhs) > 0; }
/// `ge_(lhs: i64, rhs: f64) -> bool`.
inline bool ge__i64_f64(i64 lhs, f64 rhs) noexcept { return detail::compare_exactly(lhs, rhs) >= 0; }
/// `ge_(lhs: f64, rhs: i64) -> bool`.
inline bool ge__f64_i64(f64 lhs, i64 rhs) noexcept { return detail::compare_exactly(lhs, rhs) >= 0; }
/// `compare_(lhs: i64, rhs: f64) -> CmpResult`.
inline CmpResult compare__i64_f64(i64 lhs, f64 rhs) noexcept {
    return detail::outcome_of(detail::compare_exactly(lhs, rhs));
}
/// `compare_(lhs: f64, rhs: i64) -> CmpResult`.
inline CmpResult compare__f64_i64(f64 lhs, i64 rhs) noexcept {
    return detail::outcome_of(detail::compare_exactly(lhs, rhs));
}

// ---- Boolean forms (OPS-5) -----------------------------------------------
//
// OPS-5: "A chain of three or more operands joined by `&&` alone is `all_`
// over them, and one joined by `||` alone is `any_`. Core's candidate of
// each for bools is the chain itself, `and_` or `or_` applied left to right,
// short-circuiting as the links do." The compiler writes `&&` and `||` so
// that an operand is evaluated only where it decides the result; these take
// operands already evaluated.

/// `and_(lhs: bool, rhs: bool) -> bool`.
inline bool and__bool_bool(bool lhs, bool rhs) noexcept { return lhs && rhs; }

/// `or_(lhs: bool, rhs: bool) -> bool`.
inline bool or__bool_bool(bool lhs, bool rhs) noexcept { return lhs || rhs; }

/// `not_(value: bool) -> bool`.
inline bool not__bool(bool value) noexcept { return !value; }

/// `all_(values: ...bool) -> bool`: whether every one of `values` is true;
/// true of none.
template <std::same_as<bool>... Values>
bool all__bool(Values... values) {
    return (values && ...);
}

/// `any_(values: ...bool) -> bool`: whether one of `values` is true; false
/// of none.
template <std::same_as<bool>... Values>
bool any__bool(Values... values) {
    return (values || ...);
}

} // namespace hglrt
