// The test and the cast of the struct that a value holds, `x is S` and
// `x as S`, and the read of a binding as the struct that a test proved
// (EXPR-34).
//
// EXPR-34, condition 1: "The test holds where `x` holds a value and the type
// of that value is S or inherits from S". A value of an abstract struct holds
// a concrete one, and that one decides (`held_value`, collections.h). A value
// of any other type has the type of its place, so its answer is the same for
// every value but a null.
#pragma once

#include <hglrt/collections.h>
#include <hglrt/values.h>

#include <concepts>
#include <optional>
#include <type_traits>
#include <typeinfo>
#include <utility>

namespace hglrt {

namespace detail {

/// The struct `S` that `value`, of an abstract struct, holds, or null where it
/// holds another.
template <class S, abstract_value A>
const S* held_struct(const A& value) {
    if constexpr (inherits<S, A>) {
        // `as_` is the compiler's class of `A` that holds an `S`.
        const auto* held = dynamic_cast<const typename A::template as_<S>*>(value.held_.get());
        return held == nullptr ? nullptr : &held->held_;
    } else {
        return nullptr;
    }
}

template <class V>
concept nullable_value = is_optional<V>::value || is_recursive<V>::value;

} // namespace detail

/// `value is S`.
template <class S, class V>
bool is_struct(const V& value) {
    if constexpr (detail::nullable_value<V>) {
        return value.has_value() && ::hglrt::is_struct<S>(*value);
    } else if constexpr (std::same_as<V, S>) {
        return true;
    } else if constexpr (abstract_value<V>) {
        if constexpr (abstract_value<S>) {
            return value.held_ && value.held_->parent_(typeid(S), nullptr);
        } else {
            return detail::held_struct<S>(value) != nullptr;
        }
    } else {
        return inherits<V, S>;
    }
}

/// `value as S`: the value as an `S`, or null where it is none. `R` is the
/// `S?` it gives, an optional or a `recursive` (TYPE-6).
/// TYPE-14: S itself can be nullable, so R does not determine S.
template <class S, class R, class V>
R as_struct(const V& value) {
    if constexpr (detail::nullable_value<V>) {
        return value.has_value() ? ::hglrt::as_struct<S, R>(*value) : R{};
    } else if constexpr (std::same_as<V, S>) {
        return R{value};
    } else if constexpr (abstract_value<V>) {
        if constexpr (abstract_value<S>) {
            std::optional<S> made;
            if (value.held_ && value.held_->parent_(typeid(S), &made)) {
                return R{std::move(*made)};
            }
        } else if (const S* held = detail::held_struct<S>(value)) {
            return R{*held};
        }
        return R{};
    } else if constexpr (inherits<V, S>) {
        return R{S(value)};
    } else {
        return R{};
    }
}

/// `value`, which a test proved to hold an `S`, read as one (EXPR-34,
/// condition 4): the struct held where it stands in a named value, and
/// otherwise a value of its own.
template <class S, class V>
decltype(auto) proved_struct(V&& value) {
    using U = std::remove_cvref_t<V>;
    if constexpr (detail::nullable_value<U>) {
        return ::hglrt::proved_struct<S>(*std::forward<V>(value));
    } else if constexpr (abstract_value<S> && !std::same_as<U, S>) {
        // `S(...)`: a value, where `*` of the temporary gives a reference to it.
        return S(*::hglrt::as_struct<S, std::optional<S>>(value));
    } else {
        const S* held = nullptr;
        if constexpr (std::same_as<U, S>) {
            held = &value;
        } else {
            held = detail::held_struct<S>(value);
        }
        if constexpr (std::is_lvalue_reference_v<V>) {
            return static_cast<const S&>(*held);
        } else {
            return S(*held);
        }
    }
}

} // namespace hglrt
