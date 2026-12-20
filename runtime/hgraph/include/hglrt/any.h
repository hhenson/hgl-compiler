// The boxed `any` value type (TYPE-8, TYPE-14, TYPE-1).
//
// `hglrt::any` owns a boxed copy of one value with its exact HGL type. An
// empty box (`any{}`) holds nothing and compares unequal to every populated
// box. Copying an `any` clones its held value so containers and retained
// copies keep independent owned children.
//
// Boxing adds no numeric conversion: C++'s signed integer literal types
// (`int`, `long`, `long long`) normalize to `hglrt::i64` because HGL has one
// signed integer type, and `std::vector<bool>` bit proxies normalize to a
// materialized `bool`, while `i64`, `f64`, `bool` and every other HGL type
// stay distinct. Equality across contained types is false. `any` never holds
// `std::nullopt_t`, `std::optional<T>` or another `any` through its converting
// constructor, so `any?` (`std::optional<any>`) keeps `null`, an empty box
// and a populated box distinct and never sneaks `null` into unqualified `any`.
//
// Operations needing an absent capability (hashing or equality of a boxed
// type without one) fail rather than inventing an order or hash.
#pragma once

#include <hglrt/failure.h>
#include <hglrt/value_text.h>
#include <hglrt/values.h>

#include <concepts>
#include <cstddef>
#include <expected>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <tuple>
#include <type_traits>
#include <typeinfo>
#include <utility>
#include <vector>

namespace hglrt {

template <class S>
struct fields;

template <class K>
struct set;

template <class K, class V>
struct dict;

template <class K>
struct set_delta;

template <class K, class V, class D>
struct dict_delta;

class any;

namespace detail {

template <class T>
struct is_expected : std::false_type {};
template <class V, class E>
struct is_expected<std::expected<V, E>> : std::true_type {};

template <class T>
struct is_hgl_set : std::false_type {};
template <class K>
struct is_hgl_set<set<K>> : std::true_type {};

template <class T>
struct is_hgl_dict : std::false_type {};
template <class K, class V>
struct is_hgl_dict<dict<K, V>> : std::true_type {};

template <class T, class... Seen>
inline constexpr bool type_seen = (std::same_as<T, Seen> || ...);

/// True when `T` and its parts support `==` without instantiating an
/// ill-formed container or struct body (for example `list<NoEqual>`).
/// Tracks visited types so recursive structs terminate cleanly.
template <class T, class... Seen>
struct can_equal_in;

template <class T, class... Seen>
struct can_equal_fields {
    template <class Tuple>
    struct all;
    template <class... Member>
    struct all<std::tuple<Member T::*...>>
        : std::bool_constant<(can_equal_in<std::remove_cv_t<Member>, Seen..., T>::value && ...)> {};

    static constexpr bool value = all<std::remove_cvref_t<decltype(fields<T>::members)>>::value;
};

template <class T, class... Seen>
struct can_equal_in {
    static constexpr bool value = [] {
        if constexpr (type_seen<T, Seen...>) {
            return true;
        } else if constexpr (requires { fields<T>::members; }) {
            return std::equality_comparable<T> && can_equal_fields<T, Seen...>::value;
        } else {
            return std::equality_comparable<T>;
        }
    }();
};

template <class... T, class... Seen>
struct can_equal_in<std::tuple<T...>, Seen...>
    : std::bool_constant<(can_equal_in<T, Seen..., std::tuple<T...>>::value && ...)> {};

template <class T, class... Seen>
struct can_equal_in<std::optional<T>, Seen...> : can_equal_in<T, Seen..., std::optional<T>> {};

template <class T, class... Seen>
struct can_equal_in<recursive<T>, Seen...> : can_equal_in<T, Seen..., recursive<T>> {};

template <class T, class D, class... Seen>
struct can_equal_in<nullable_delta<T, D>, Seen...> : can_equal_in<D, Seen..., nullable_delta<T, D>> {};

template <class T, class... Seen>
struct can_equal_in<list<T>, Seen...> : can_equal_in<T, Seen..., list<T>> {};

template <class T, std::size_t N, class... Seen>
struct can_equal_in<std::array<T, N>, Seen...> : can_equal_in<T, Seen..., std::array<T, N>> {};

template <class L, class D, class... Seen>
struct can_equal_in<list_delta<L, D>, Seen...> : can_equal_in<D, Seen..., list_delta<L, D>> {};

template <class K, class... Seen>
struct can_equal_in<set<K>, Seen...> : can_equal_in<K, Seen..., set<K>> {};

template <class K, class V, class... Seen>
struct can_equal_in<dict<K, V>, Seen...>
    : std::bool_constant<can_equal_in<K, Seen..., dict<K, V>>::value &&
                         can_equal_in<V, Seen..., dict<K, V>>::value> {};

template <class V, class E, class... Seen>
struct can_equal_in<std::expected<V, E>, Seen...>
    : std::bool_constant<(std::is_void_v<V> || can_equal_in<V, Seen..., std::expected<V, E>>::value) &&
                         can_equal_in<E, Seen..., std::expected<V, E>>::value> {};

template <class T>
using can_equal = can_equal_in<std::remove_cvref_t<T>>;

/// True when `T` and its parts can be hashed by `hglrt::hash_of` without
/// triggering a hard compile error on containers or generated structs whose
/// `std::hash` specializations are unconstrained.
template <class T, class... Seen>
struct can_hash_in;

template <class T, class... Seen>
struct can_hash_fields {
    template <class Tuple>
    struct all;
    template <class... Member>
    struct all<std::tuple<Member T::*...>>
        : std::bool_constant<(can_hash_in<std::remove_cv_t<Member>, Seen..., T>::value && ...)> {};

    static constexpr bool value = all<std::remove_cvref_t<decltype(fields<T>::members)>>::value;
};

template <class T, class... Seen>
struct can_hash_in {
    static constexpr bool value = [] {
        if constexpr (type_seen<T, Seen...>) {
            return true;
        } else if constexpr (std::same_as<T, any>) {
            return true;
        } else if constexpr (std::same_as<T, hgraph::ErrorContext>) {
            return false;
        } else if constexpr (requires { fields<T>::members; }) {
            return can_hash_fields<T, Seen...>::value;
        } else if constexpr (requires(const T& value) {
                                 { value_form<T>::hash(value) } -> std::convertible_to<std::size_t>;
                             }) {
            return true;
        } else {
            return std::default_initializable<std::hash<T>> &&
                   requires(const std::hash<T>& hasher, const T& value) {
                       { hasher(value) } -> std::convertible_to<std::size_t>;
                   };
        }
    }();
};

template <class... T, class... Seen>
struct can_hash_in<std::tuple<T...>, Seen...>
    : std::bool_constant<(can_hash_in<T, Seen..., std::tuple<T...>>::value && ...)> {};

template <class T, class... Seen>
struct can_hash_in<std::optional<T>, Seen...> : can_hash_in<T, Seen..., std::optional<T>> {};

template <class T, class... Seen>
struct can_hash_in<recursive<T>, Seen...> : can_hash_in<T, Seen..., recursive<T>> {};

template <class T, class D, class... Seen>
struct can_hash_in<nullable_delta<T, D>, Seen...> : can_hash_in<D, Seen..., nullable_delta<T, D>> {};

template <class T, class... Seen>
struct can_hash_in<list<T>, Seen...> : can_hash_in<T, Seen..., list<T>> {};

template <class T, std::size_t N, class... Seen>
struct can_hash_in<std::array<T, N>, Seen...> : can_hash_in<T, Seen..., std::array<T, N>> {};

template <class L, class D, class... Seen>
struct can_hash_in<list_delta<L, D>, Seen...> : can_hash_in<D, Seen..., list_delta<L, D>> {};

template <class K, class... Seen>
struct can_hash_in<set<K>, Seen...> : can_hash_in<K, Seen..., set<K>> {};

template <class K, class V, class... Seen>
struct can_hash_in<dict<K, V>, Seen...>
    : std::bool_constant<can_hash_in<K, Seen..., dict<K, V>>::value &&
                         can_hash_in<V, Seen..., dict<K, V>>::value> {};

template <class V, class E, class... Seen>
struct can_hash_in<std::expected<V, E>, Seen...>
    : std::bool_constant<(std::is_void_v<V> || can_hash_in<V, Seen..., std::expected<V, E>>::value) &&
                         can_hash_in<E, Seen..., std::expected<V, E>>::value> {};

template <class T>
using can_hash = can_hash_in<std::remove_cvref_t<T>>;

/// True when `hglrt::type_name<T>()` is defined so `hglrt::text_of` can run
/// without tripping `type_name`'s `static_assert`. Non-bundled HGL structs
/// (such as structs containing `any`) do not specialize `type_named`.
template <class T>
struct has_hgl_name
    : std::bool_constant<
          std::same_as<T, i64> || std::same_as<T, f64> || std::same_as<T, bool> ||
          std::same_as<T, str> || std::same_as<T, bytes> || std::same_as<T, date> ||
          std::same_as<T, time> || std::same_as<T, datetime> || std::same_as<T, duration> ||
          std::same_as<T, civil_datetime> || std::same_as<T, zoned_datetime> ||
          std::same_as<T, timezone> || std::same_as<T, zoned_time> || std::same_as<T, tenor> ||
          std::same_as<T, type_value> || std::same_as<T, error> || std::same_as<T, any> ||
          named_enum<T> || requires { type_named<T>::name; } || requires { T::hgl_name; }> {};

template <class... T>
struct has_hgl_name<std::tuple<T...>> : std::bool_constant<(has_hgl_name<T>::value && ...)> {};

template <class T>
struct has_hgl_name<std::optional<T>> : has_hgl_name<T> {};

template <class T>
struct has_hgl_name<recursive<T>> : has_hgl_name<T> {};

template <class T, class D>
struct has_hgl_name<nullable_delta<T, D>>
    : std::bool_constant<has_hgl_name<T>::value && has_hgl_name<D>::value> {};

template <class T>
struct has_hgl_name<list<T>> : has_hgl_name<T> {};

template <class T, std::size_t N>
struct has_hgl_name<std::array<T, N>> : has_hgl_name<T> {};

template <class L, class D>
struct has_hgl_name<list_delta<L, D>>
    : std::bool_constant<has_hgl_name<L>::value && has_hgl_name<D>::value> {};

template <class K>
struct has_hgl_name<set<K>> : has_hgl_name<K> {};

template <class K, class V>
struct has_hgl_name<dict<K, V>>
    : std::bool_constant<has_hgl_name<K>::value && has_hgl_name<V>::value> {};

template <class K>
struct has_hgl_name<set_delta<K>> : has_hgl_name<K> {};

template <class K, class V, class D>
struct has_hgl_name<dict_delta<K, V, D>>
    : std::bool_constant<has_hgl_name<K>::value && has_hgl_name<V>::value && has_hgl_name<D>::value> {};

template <class V, class E>
struct has_hgl_name<std::expected<V, E>>
    : std::bool_constant<(std::is_void_v<V> || has_hgl_name<V>::value) && has_hgl_name<E>::value> {};

/// Normalizes C++ signed integer literal/width types (`int`, `long`,
/// `long long`) to `hglrt::i64` and `std::vector<bool>` bit proxies to `bool`
/// so boxed values always carry their exact HGL value type (TYPE-8).
template <class T>
struct normalize_box {
    using type = T;
};

template <class T>
    requires(std::is_integral_v<T> && std::is_signed_v<T> && !std::same_as<T, signed char> &&
             !std::same_as<T, char> && sizeof(T) <= sizeof(i64))
struct normalize_box<T> {
    using type = i64;
};

template <class T>
    requires(std::same_as<T, std::vector<bool>::reference> ||
             std::same_as<T, std::vector<bool>::const_reference>)
struct normalize_box<T> {
    using type = bool;
};

template <class T>
using box_value_t = typename normalize_box<std::remove_cvref_t<T>>::type;

/// Admitted values for `hglrt::any`'s converting constructor. Kept purely
/// syntactic (no `copy_constructible`/`constructible_from` queries) so types
/// parameterized on `any` (such as `optional<nullable_delta<any, any>>` or
/// `dict<any, i64>`) do not trigger constraint self-dependency cycles under
/// GCC 15 (TYPE-8, TYPE-14).
template <class T, class U = std::remove_cvref_t<T>>
concept boxable = !std::same_as<U, any> && !is_optional<U>::value && !is_recursive<U>::value &&
                  !std::same_as<U, std::nullopt_t> && !std::same_as<U, std::in_place_t> &&
                  !std::is_pointer_v<U> && !std::is_array_v<U> && !std::is_null_pointer_v<U>;

/// True when `value` is an `f64` or holds one at any depth, including inside
/// a nested `any`, container, tuple, struct or abstract struct (TYPE-1).
template <class T>
bool value_holds_f64(const T& value);

/// True when `value` contains an `any` whose held value contains an `f64` at
/// any depth (TYPE-1: `key.unstable` on set elements and dictionary keys).
/// Direct `f64` values outside an `any` are not flagged here.
template <class T>
bool has_unstable_any(const T& value);

} // namespace detail

/// `any` (TYPE-8): owns a boxed value with its exact contained type, or is
/// empty when default-constructed.
class any final {
  public:
    /// An empty box, distinct from every populated box (TYPE-8).
    any() = default;

    /// Deep copy: clones the owned value so copies do not share mutable state
    /// (TYPE-8).
    any(const any& other) : held_(other.held_ ? other.held_->clone() : nullptr) {}

    any(any&&) noexcept = default;

    /// Boxes `value` with its exact HGL type (TYPE-8).
    template <class T>
        requires detail::boxable<T>
    any(T&& value) {
        using stored_t = detail::box_value_t<T>;
        static_assert(std::copy_constructible<stored_t> && std::move_constructible<stored_t> &&
                          std::constructible_from<stored_t, T>,
                      "hglrt::any requires a copy- and move-constructible value");
        held_ = std::make_unique<model<stored_t>>(static_cast<stored_t>(std::forward<T>(value)));
    }

    any& operator=(const any& other) {
        if (this != &other) {
            held_ = other.held_ ? other.held_->clone() : nullptr;
        }
        return *this;
    }

    any& operator=(any&&) noexcept = default;

    /// True when this box holds a value.
    [[nodiscard]] bool has_value() const noexcept { return static_cast<bool>(held_); }

    /// The exact runtime type of the held value, or `typeid(void)` when empty.
    [[nodiscard]] const std::type_info& type() const noexcept {
        return held_ ? held_->type() : typeid(void);
    }

    /// True when this box holds an `f64` or a value containing one (TYPE-1).
    [[nodiscard]] bool holds_f64() const noexcept { return held_ && held_->holds_f64(); }

    /// Pointer to the held value when its exact stored type matches `T`
    /// ignoring top-level cv-qualifiers, else null.
    template <class T>
        requires(!std::is_reference_v<T> && !std::is_function_v<T>)
    [[nodiscard]] const std::remove_cv_t<T>* get_if() const noexcept {
        using stored_t = std::remove_cv_t<T>;
        if (!held_ || held_->type() != typeid(stored_t)) {
            return nullptr;
        }
        return &static_cast<const model<stored_t>&>(*held_).value_;
    }

    /// The hash of the box's type and held value; fails if the held type has
    /// no hash (TYPE-8).
    [[nodiscard]] std::size_t hash() const { return held_ ? held_->hash() : 0; }

    /// The text of the held value, or `"any()"` when empty.
    [[nodiscard]] std::string text() const { return held_ ? held_->text() : std::string{"any()"}; }

    /// Equality: two empty boxes are equal; empty and populated boxes are
    /// distinct; different contained types are false (TYPE-8).
    friend bool operator==(const any& lhs, const any& rhs) {
        if (!lhs.held_ || !rhs.held_) {
            return !lhs.held_ && !rhs.held_;
        }
        return lhs.held_->equals(*rhs.held_);
    }

  private:
    struct holder {
        holder() = default;
        holder(const holder&) = delete;
        holder& operator=(const holder&) = delete;
        virtual ~holder() = default;

        [[nodiscard]] virtual const std::type_info& type() const noexcept = 0;
        [[nodiscard]] virtual bool equals(const holder& other) const = 0;
        [[nodiscard]] virtual std::size_t hash() const = 0;
        [[nodiscard]] virtual std::string text() const = 0;
        [[nodiscard]] virtual std::unique_ptr<holder> clone() const = 0;
        [[nodiscard]] virtual bool holds_f64() const = 0;
    };

    template <class T>
    struct model final : holder {
        explicit model(T value) : value_(std::move(value)) {}

        T value_;

        [[nodiscard]] const std::type_info& type() const noexcept override { return typeid(T); }

        [[nodiscard]] bool equals(const holder& other) const override {
            if (type() != other.type()) {
                return false;
            }
            if constexpr (detail::can_equal<T>::value) {
                return value_ == static_cast<const model<T>&>(other).value_;
            } else {
                fail_uncoded("the value held by `any` has no equality");
            }
        }

        [[nodiscard]] std::size_t hash() const override {
            if constexpr (detail::can_hash<T>::value) {
                return detail::combined(typeid(T).hash_code(), ::hglrt::hash_of(value_));
            } else {
                fail_uncoded("the value held by `any` has no hash");
            }
        }

        [[nodiscard]] std::string text() const override {
            if constexpr (detail::has_hgl_name<T>::value) {
                return ::hglrt::text_of(value_);
            } else {
                return std::string{"a value of "} + typeid(T).name();
            }
        }

        [[nodiscard]] std::unique_ptr<holder> clone() const override {
            return std::make_unique<model<T>>(value_);
        }

        [[nodiscard]] bool holds_f64() const override { return detail::value_holds_f64(value_); }
    };

    std::unique_ptr<holder> held_;
};

namespace detail {

/// True when `T` itself is `f64` or statically holds `f64` at any depth,
/// including through `recursive<U>` payloads even when absent at runtime
/// (TYPE-1). Tracks visited types so cyclic structs terminate cleanly; stops
/// at `any` and `abstract_value`, which `value_holds_f64` checks at runtime.
template <class T, class... Seen>
struct type_holds_f64_in;

template <class T, class... Seen>
struct type_holds_f64_fields {
    template <class Tuple>
    struct any_field;
    template <class... Member>
    struct any_field<std::tuple<Member T::*...>>
        : std::bool_constant<(type_holds_f64_in<std::remove_cv_t<Member>, Seen..., T>::value || ...)> {};

    static constexpr bool value = any_field<std::remove_cvref_t<decltype(fields<T>::members)>>::value;
};

template <class T, class... Seen>
struct type_holds_f64_in {
    static constexpr bool value = [] {
        if constexpr (type_seen<T, Seen...>) {
            return false;
        } else if constexpr (std::is_floating_point_v<T>) {
            return true;
        } else if constexpr (requires { fields<T>::members; }) {
            return type_holds_f64_fields<T, Seen...>::value;
        } else {
            return false;
        }
    }();
};

template <class... T, class... Seen>
struct type_holds_f64_in<std::tuple<T...>, Seen...>
    : std::bool_constant<(type_holds_f64_in<T, Seen..., std::tuple<T...>>::value || ...)> {};

template <class T, class... Seen>
struct type_holds_f64_in<std::optional<T>, Seen...>
    : type_holds_f64_in<T, Seen..., std::optional<T>> {};

template <class T, class... Seen>
struct type_holds_f64_in<recursive<T>, Seen...>
    : type_holds_f64_in<T, Seen..., recursive<T>> {};

template <class T, class D, class... Seen>
struct type_holds_f64_in<nullable_delta<T, D>, Seen...>
    : std::bool_constant<type_holds_f64_in<T, Seen..., nullable_delta<T, D>>::value ||
                         type_holds_f64_in<D, Seen..., nullable_delta<T, D>>::value> {};

template <class T, class... Seen>
struct type_holds_f64_in<list<T>, Seen...> : type_holds_f64_in<T, Seen..., list<T>> {};

template <class T, std::size_t N, class... Seen>
struct type_holds_f64_in<std::array<T, N>, Seen...>
    : type_holds_f64_in<T, Seen..., std::array<T, N>> {};

template <class L, class D, class... Seen>
struct type_holds_f64_in<list_delta<L, D>, Seen...>
    : std::bool_constant<type_holds_f64_in<L, Seen..., list_delta<L, D>>::value ||
                         type_holds_f64_in<D, Seen..., list_delta<L, D>>::value> {};

template <class K, class... Seen>
struct type_holds_f64_in<set<K>, Seen...> : type_holds_f64_in<K, Seen..., set<K>> {};

template <class K, class V, class... Seen>
struct type_holds_f64_in<dict<K, V>, Seen...>
    : std::bool_constant<type_holds_f64_in<K, Seen..., dict<K, V>>::value ||
                         type_holds_f64_in<V, Seen..., dict<K, V>>::value> {};

template <class V, class E, class... Seen>
struct type_holds_f64_in<std::expected<V, E>, Seen...>
    : std::bool_constant<(!std::is_void_v<V> &&
                          type_holds_f64_in<V, Seen..., std::expected<V, E>>::value) ||
                         type_holds_f64_in<E, Seen..., std::expected<V, E>>::value> {};

template <class T>
using type_holds_f64 = type_holds_f64_in<std::remove_cvref_t<T>>;

template <class T>
bool value_holds_f64(const T& value) {
    if constexpr (type_holds_f64<T>::value) {
        return true;
    } else if constexpr (std::same_as<T, any>) {
        return value.holds_f64();
    } else if constexpr (is_tuple<T>::value) {
        return std::apply([](const auto&... part) { return (value_holds_f64(part) || ...); }, value);
    } else if constexpr (is_optional<T>::value || is_recursive<T>::value) {
        return value.has_value() && value_holds_f64(*value);
    } else if constexpr (is_nullable_delta<T>::value) {
        return value.value.has_value() && value_holds_f64(*value.value);
    } else if constexpr (is_list<T>::value || is_fixed_list<T>::value) {
        // Bind by value type so `list<bool>` proxies bind cleanly.
        for (const typename T::value_type& element : value) {
            if (value_holds_f64(element)) {
                return true;
            }
        }
        return false;
    } else if constexpr (is_list_delta<T>::value) {
        for (const auto& [position, change] : value.updated) {
            static_cast<void>(position);
            if (value_holds_f64(change)) {
                return true;
            }
        }
        return false;
    } else if constexpr (is_hgl_set<T>::value) {
        for (const auto& member : value) {
            if (value_holds_f64(member)) {
                return true;
            }
        }
        return false;
    } else if constexpr (is_hgl_dict<T>::value) {
        for (const auto& [key, entry] : value) {
            if (value_holds_f64(key) || value_holds_f64(entry)) {
                return true;
            }
        }
        return false;
    } else if constexpr (is_expected<T>::value) {
        if (value.has_value()) {
            if constexpr (std::is_void_v<typename T::value_type>) {
                return false;
            } else {
                return value_holds_f64(*value);
            }
        }
        return value_holds_f64(value.error());
    } else if constexpr (requires { value.held_->holds_f64_(); }) {
        return value.held_ != nullptr && value.held_->holds_f64_();
    } else if constexpr (requires { fields<T>::members; }) {
        return std::apply(
            [&](const auto... member) { return (value_holds_f64(value.*member) || ...); },
            fields<T>::members);
    } else {
        return false;
    }
}

template <class T>
bool has_unstable_any(const T& value) {
    if constexpr (std::same_as<T, any>) {
        return value.holds_f64();
    } else if constexpr (is_tuple<T>::value) {
        return std::apply([](const auto&... part) { return (has_unstable_any(part) || ...); }, value);
    } else if constexpr (is_optional<T>::value || is_recursive<T>::value) {
        return value.has_value() && has_unstable_any(*value);
    } else if constexpr (is_nullable_delta<T>::value) {
        return value.value.has_value() && has_unstable_any(*value.value);
    } else if constexpr (is_list<T>::value || is_fixed_list<T>::value) {
        for (const typename T::value_type& element : value) {
            if (has_unstable_any(element)) {
                return true;
            }
        }
        return false;
    } else if constexpr (is_list_delta<T>::value) {
        for (const auto& [position, change] : value.updated) {
            static_cast<void>(position);
            if (has_unstable_any(change)) {
                return true;
            }
        }
        return false;
    } else if constexpr (is_hgl_set<T>::value) {
        for (const auto& member : value) {
            if (has_unstable_any(member)) {
                return true;
            }
        }
        return false;
    } else if constexpr (is_hgl_dict<T>::value) {
        for (const auto& [key, entry] : value) {
            if (has_unstable_any(key) || has_unstable_any(entry)) {
                return true;
            }
        }
        return false;
    } else if constexpr (is_expected<T>::value) {
        if (value.has_value()) {
            if constexpr (std::is_void_v<typename T::value_type>) {
                return false;
            } else {
                return has_unstable_any(*value);
            }
        }
        return has_unstable_any(value.error());
    } else if constexpr (requires { value.held_->holds_unstable_any_(); }) {
        return value.held_ != nullptr && value.held_->holds_unstable_any_();
    } else if constexpr (requires { fields<T>::members; }) {
        return std::apply(
            [&](const auto... member) { return (has_unstable_any(value.*member) || ...); },
            fields<T>::members);
    } else {
        return false;
    }
}

} // namespace detail

/// `any`'s name, hash and text through `value_form` (values.h, value_text.h).
template <>
struct value_form<any> {
    static std::string name() { return "any"; }
    static std::size_t hash(const any& value) { return value.hash(); }
    static std::string text(const any& value) { return value.text(); }
};

} // namespace hglrt

template <>
struct std::hash<hglrt::any> {
    std::size_t operator()(const hglrt::any& value) const { return ::hglrt::hash_of(value); }
};
