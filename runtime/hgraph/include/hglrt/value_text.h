// The text of a value as HGL writes it, for application output and failures.
#pragma once

#include <hglrt/values.h>

#include <string>
#include <tuple>
#include <type_traits>
#include <variant>

namespace hglrt {

namespace detail {
template <class T>
struct is_variant : std::false_type {};
template <class... T>
struct is_variant<std::variant<T...>> : std::true_type {};

/// `words`, written where a value has no text of its own. Each place that
/// writes such words gives them here, so that a record of what a test
/// published (record.h) can tell them from a text, however deep in an `any`
/// or an abstract struct the value is: what those hold is known only as the
/// program runs.
std::string without_text(std::string words);

/// Whether `without_text` was called on this thread since this was last
/// called.
bool text_was_missing() noexcept;

/// The text of a scalar, as the language writes a literal of it.
std::string scalar_text(i64 value);
std::string scalar_text(f64 value);
std::string scalar_text(bool value);
std::string scalar_text(const str& value);
std::string scalar_text(const bytes& value);
std::string scalar_text(date value);
std::string scalar_text(time value);
std::string scalar_text(datetime value);
std::string scalar_text(duration value);
std::string scalar_text(const civil_datetime& value);
std::string scalar_text(const zoned_datetime& value);
std::string scalar_text(const timezone& value);
std::string scalar_text(const zoned_time& value);
std::string scalar_text(const tenor& value);

/// The text of the tuple's delta `value`, of the type `name`, whose `updated` is
/// written `updated`: its constructor, with an `updated` that is null at every
/// position and a `removed` that is empty left out (core's FMT-5).
template <class T, class... D>
std::string tuple_delta_text(std::string name, const tuple_delta<T, D...>& value, const std::string& updated) {
    std::string parts;
    if (std::apply([](const auto&... part) { return (part.has_value() || ...); }, value.updated)) {
        parts = "updated: " + updated;
    }
    std::string removed;
    for (const i64 position : value.removed) {
        removed += (removed.empty() ? "" : ", ") + scalar_text(position);
    }
    if (!removed.empty()) {
        parts += (parts.empty() ? "" : ", ") + std::string{"removed: ["} + removed + "]";
    }
    return std::move(name) + "(" + parts + ")";
}
} // namespace detail

/// `value` as the language writes it, for a failure or an application result: a
/// scalar as its literal, `null`, a tuple `(1, 2.0)`, a list `[1, 2]`, a
/// list's delta by its properties, an enum's member as `Type.member`
/// (TYPE-7), from what its `hgl_enum` names (values.h).
template <class T>
std::string text_of(const T& value) {
    if constexpr (hglrt::detail::is_optional<T>::value) {
        return value.has_value() ? text_of(*value) : std::string{"null"};
    } else if constexpr (hglrt::detail::is_recursive<T>::value) {
        // TYPE-6: a recursive nullable writes as the optional it stands
        // for: the payload's text, or `null`.
        return value.has_value() ? text_of(*value) : std::string{"null"};
    } else if constexpr (hglrt::detail::is_tuple<T>::value) {
        std::string parts;
        std::apply(
            [&](const auto&... part) { ((parts += (parts.empty() ? "" : ", ") + text_of(part)), ...); },
            value);
        // EXPR-8: the comma distinguishes a singleton tuple from grouping.
        if constexpr (std::tuple_size_v<T> == 1) {
            parts += ',';
        }
        return "(" + parts + ")";
    } else if constexpr (hglrt::detail::is_list<T>::value || hglrt::detail::is_fixed_list<T>::value) {
        std::string parts;
        for (const auto& element : value) {
            parts += (parts.empty() ? "" : ", ") + text_of(element);
        }
        return "[" + parts + "]";
    } else if constexpr (hglrt::detail::is_list_delta<T>::value) {
        std::string updated;
        for (const auto& [position, change] : value.updated) {
            updated += (updated.empty() ? "" : ", ") + text_of(position) + ": " + text_of(change);
        }
        std::string removed;
        for (const i64 position : value.removed) {
            removed += (removed.empty() ? "" : ", ") + text_of(position);
        }
        // The delta's own name, which names each position by its delta: an
        // atomic element keeps `atomic<...>` (TYPE-16).
        std::string text = type_name<T>() + "(updated: [" + updated + "], removed: [" + removed + "]";
        if (value.size_modified.has_value()) {
            text += ", size_modified: " + text_of(*value.size_modified);
        }
        return text + ")";
    } else if constexpr (hglrt::detail::is_tuple_delta<T>::value) {
        return hglrt::detail::tuple_delta_text(type_name<T>(), value, text_of(value.updated));
    } else if constexpr (hglrt::detail::is_nullable_delta<T>::value) {
        // TYPE-16: `delta<i64?>(value: 7)`, and `delta<i64?>()` a published
        // null.
        return type_name<T>() + "(" + (value.value.has_value() ? "value: " + text_of(*value.value) : "") +
               ")";
    } else if constexpr (detail::is_variant<T>::value) {
        return std::visit([](const auto& held) { return text_of(held); }, value);
    } else if constexpr (requires { value_form<T>::text(value); }) {
        return value_form<T>::text(value);
    } else if constexpr (named_enum<T>) {
        return hglrt::detail::member_text(value);
    } else if constexpr (requires { detail::scalar_text(value); }) {
        return detail::scalar_text(value);
    } else {
        return hglrt::detail::without_text("a value of " + type_name<T>());
    }
}

} // namespace hglrt
