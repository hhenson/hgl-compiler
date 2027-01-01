// The tolerance of a comparison of traces (TST-4, NUM-4). Each pair of numbers
// of the two is compared with it, at any depth, by `close_to` (any.h). It keeps the
// first pair that is too far apart, for the message of the mismatch.
#pragma once

#include <hglrt/scalar.h>
#include <hglrt/value_text.h>

#include <concepts>
#include <optional>
#include <source_location>
#include <string>
#include <utility>

namespace hglrt::detail {

/// The options `abs` and `rel` of one comparison, and what it found.
class Tolerance {
  public:
    Tolerance(f64 abs, f64 rel, std::source_location where) : abs_(abs), rel_(rel), where_(where) {}

    /// NUM-4: fails with `numeric.invalid_tolerance` where an option is negative
    /// or not finite, even where there is no number to compare.
    void check() const { static_cast<void>(eq_tolerant(f64{0.0}, f64{0.0}, abs_, rel_, where_)); }

    /// Whether two numbers of one type are close (NUM-4, NUM-5).
    template <class N>
        requires(std::same_as<N, i64> || std::same_as<N, f64>)
    bool admits(N lhs, N rhs) {
        const bool near = [&] {
            if constexpr (std::same_as<N, i64>) {
                return eq__i64_i64_f64_f64(lhs, rhs, abs_, rel_, where_);
            } else {
                return eq__f64_f64_f64_f64(lhs, rhs, abs_, rel_, where_);
            }
        }();
        if (!near) {
            apart_ = text_of(lhs) + " and " + text_of(rhs);
        }
        return near;
    }

    /// Takes the pair that was too far apart, if the last comparison that
    /// failed did so on numbers, and leaves none.
    std::optional<std::string> take_apart() { return std::exchange(apart_, std::nullopt); }
    void put_apart(std::optional<std::string> apart) { apart_ = std::move(apart); }

    /// What the message of a mismatch adds: the two numbers and the tolerance.
    /// Empty where something other than a number differs.
    [[nodiscard]] std::string said() const {
        return apart_.has_value()
                   ? ": " + *apart_ + " are not within abs: " + text_of(abs_) + ", rel: " + text_of(rel_)
                   : std::string{};
    }

  private:
    f64 abs_;
    f64 rel_;
    std::source_location where_;
    std::optional<std::string> apart_{};
};

} // namespace hglrt::detail
