// Core's native candidate of `compare_` for two values typed as one abstract
// struct (core's OPS-14), and the order of the struct each holds:
//
//     native impl const fn compare_<S>(lhs: S, rhs: S) -> CmpResult
//         requires S in abstract struct
//
// OPS-14: "Two values of different concrete structs, or of one generic
// struct with different arguments, are `unordered`. Two of one concrete
// struct compare field by field as the table has that struct, whatever
// candidate of `compare_` or `eq_` the struct itself has; a field whose type
// has no value candidate of `compare_` counts by its `==`, as `equivalent`
// where the two are equal and `unordered` where they are not."
//
// A value of an abstract struct holds its struct through `held_value`
// (collections.h). Its `order_` is `held_order` of the two structs where both
// are one struct `S`, with the same generic arguments, and `unordered`
// otherwise. `held_order` reads the fields in the order the struct has them,
// a parent's first (`fields<S>`), which is the order `convert<str>` writes
// them (FMT-5), and gives the first outcome that is not `equivalent`.
//
// A field's order is that of core's candidate of `compare_` for its type
// (OPS-14's table of collection outcomes): an ordered scalar's, `bytes`' and
// a tenor's natives (scalar.h, tenors.h); a list's by its length and then
// position by position, a fixed size included; a tuple's and a concrete
// struct's position by position; a set's and a dictionary's by size, and
// then `equivalent` where they are equal and `unordered` where not; and
// another value of an abstract struct's, this order again. A list, a tuple
// or a concrete struct has an order where each of its parts has one. A type
// with none here, a `zoned_datetime`, an enum or a nullable among them, has
// no core candidate of `compare_`, and a field of it counts by `==`. So
// does a delta that is a type of its own (TYPE-16b), a set's, a
// dictionary's or a struct's: it names its properties as a struct does
// (`fields`), but is no concrete struct (`concrete_struct`). A
// struct within its own cycle (TYPE-6, `children: atomic<list<Tree>>`) is
// taken to have an order while its other parts decide.
//
// OPS-14 asks for "`compare_` of each field's type", which can be one that the
// program declares, and the library sees only the field's C++ type. So the
// compiler gives a comparison the candidates that the program declares for the
// types it can reach (`declared_orders`, hgl-compiler#1436). A type found there
// is compared by its candidate at whatever depth it is met, before core's order
// is looked at, and a list, a tuple or a struct of it then has an order. A type
// with no order, or a dictionary, whose `==` reaches one the program declares is
// there with that `==`.
#pragma once

#include <hglrt/collections.h>
#include <hglrt/scalar.h>
#include <hglrt/tenors.h>
#include <hglrt/values.h>

#include <array>
#include <compare>
#include <cstddef>
#include <optional>
#include <tuple>
#include <type_traits>
#include <typeinfo>
#include <utility>

namespace hglrt {

namespace detail {

/// The type of the member a pointer to a member of a struct names.
template <class M>
struct member_type;
template <class C, class F>
struct member_type<F C::*> {
    using type = F;
};

/// True where `T` is a set's or a dictionary's delta, a type of its own
/// (TYPE-16b), whose properties the library names as a struct's (`fields`).
template <class T>
struct collection_delta : std::false_type {};
template <class K>
struct collection_delta<set_delta<K>> : std::true_type {};
template <class K, class V, class D>
struct collection_delta<dict_delta<K, V, D>> : std::true_type {};

/// True where the compiler names `T` a struct's delta (`type_named`).
template <class T>
concept named_delta = requires { requires type_named<T>::delta; };

/// A concrete struct (OPS-14's table): a struct the compiler writes, and
/// no delta that is a type of its own (TYPE-16b), though such a delta
/// names its properties as one does (`written_struct`). Core has no
/// candidate of `compare_` for such a delta, so a field of it counts by
/// its `==` (hgl-compiler#1508).
template <class T>
concept concrete_struct = written_struct<T> && !collection_delta<T>::value && !named_delta<T>;

/// What `declared` has for the type `T`, or null for nothing.
template <class T>
constexpr const declared_order* declared_for(declared_orders declared) {
    for (const declared_order& one : declared) {
        if (*one.type == typeid(T)) {
            return &one;
        }
    }
    return nullptr;
}

/// The type that the compiler names for a field held as `T`: a `T?` field of a
/// struct that holds itself is a `recursive<T>` (TYPE-6), and `std::optional<T>`
/// where the program compares it.
template <class T>
struct nullable_field {
    using type = T;
};
template <class T>
struct nullable_field<recursive<T>> {
    using type = std::optional<T>;
};
template <class T>
using nullable_field_t = typename nullable_field<T>::type;

/// `compare`, given `lhs` and `rhs` as the type the compiler names for `T`.
template <class T, class Compare>
auto as_named(Compare compare, const T& lhs, const T& rhs) {
    if constexpr (std::is_same_v<T, nullable_field_t<T>>) {
        return compare(&lhs, &rhs);
    } else {
        const auto named = [](const T& held) {
            return held.has_value() ? nullable_field_t<T>{*held} : nullable_field_t<T>{};
        };
        const nullable_field_t<T> left = named(lhs);
        const nullable_field_t<T> right = named(rhs);
        return compare(&left, &right);
    }
}

template <class T, class... Seen>
constexpr bool has_order(declared_orders declared = {});

/// True where each member of the struct `S`, whose `fields<S>::members` are
/// of the type `Members`, has an order; `S` and `Seen` are the structs whose
/// fields are being read.
template <class Members, class S, class... Seen>
constexpr bool members_ordered(declared_orders declared) {
    return [&]<std::size_t... I>(std::index_sequence<I...>) {
        return (has_order<typename member_type<std::tuple_element_t<I, Members>>::type, S, Seen...>(declared) &&
                ...);
    }(std::make_index_sequence<std::tuple_size_v<Members>>{});
}

/// True where there is a value candidate of `compare_` for two values of the
/// type `T`: one that `declared` has, or core's (OPS-14, OPS-3, NUM-6, TEN-3).
/// `Seen` are the structs whose fields `T` is read for, each taken to have one
/// (TYPE-6).
template <class T, class... Seen>
constexpr bool has_order(declared_orders declared) {
    if constexpr ((std::is_same_v<T, Seen> || ...)) {
        return true;
    } else if constexpr (ordered<T> || std::is_same_v<T, bytes> || std::is_same_v<T, tenor>) {
        return true;
    } else if constexpr (abstract_value<T> || is_set<T>::value || is_dict<T>::value) {
        // A dictionary asks `eq_` of its values, which every value has.
        return true;
    } else {
        if (!declared.empty()) {
            const declared_order* found = declared_for<nullable_field_t<T>>(declared);
            if (found != nullptr && found->order != nullptr) {
                return true;
            }
        }
        if constexpr (is_list<T>::value || is_fixed_list<T>::value) {
            return has_order<typename T::value_type, Seen...>(declared);
        } else if constexpr (is_tuple<T>::value) {
            return [&]<std::size_t... I>(std::index_sequence<I...>) {
                return (has_order<std::tuple_element_t<I, T>, Seen...>(declared) && ...);
            }(std::make_index_sequence<std::tuple_size_v<T>>{});
        } else if constexpr (concrete_struct<T>) {
            return members_ordered<std::remove_cvref_t<decltype(fields<T>::members)>, T, Seen...>(declared);
        } else {
            return false;
        }
    }
}

/// What `<=>` gives, as C++'s order of the same outcome (OPS-3).
constexpr std::partial_ordering ordering_of(CmpResult outcome) noexcept {
    switch (outcome) {
    case CmpResult::less:
        return std::partial_ordering::less;
    case CmpResult::equivalent:
        return std::partial_ordering::equivalent;
    case CmpResult::greater:
        return std::partial_ordering::greater;
    case CmpResult::unordered:
        break;
    }
    return std::partial_ordering::unordered;
}

/// The first outcome of `order(I)` for `I` below `N` that is not
/// `equivalent`, or `equivalent` where each is (OPS-14: "the outcome of the
/// first position that is not `equivalent`, `unordered` included").
template <std::size_t N, class Order>
std::partial_ordering first_unequal([[maybe_unused]] Order order) {
    std::partial_ordering outcome = std::partial_ordering::equivalent;
    [&]<std::size_t... I>(std::index_sequence<I...>) {
        // `||` stops at the first position whose outcome is not equivalent.
        static_cast<void>(
            ((outcome = order(std::integral_constant<std::size_t, I>{}), outcome != 0) || ...));
    }(std::make_index_sequence<N>{});
    return outcome;
}

/// `==` of two values of `T` (OPS-2): the program's where `declared` has it.
template <class T>
bool equal_of(const T& lhs, const T& rhs, declared_orders declared) {
    if (!declared.empty()) {
        const declared_order* found = declared_for<nullable_field_t<T>>(declared);
        if (found != nullptr && found->equal != nullptr) {
            return as_named(found->equal, lhs, rhs);
        }
    }
    return lhs == rhs;
}

/// The order of two values of `T`, one that `has_order` with `declared`: by
/// the candidate the program declares, or by core's (OPS-14's table).
template <class T>
std::partial_ordering order_of(const T& lhs, const T& rhs, declared_orders declared = {}) {
    if (!declared.empty()) {
        const declared_order* found = declared_for<nullable_field_t<T>>(declared);
        if (found != nullptr && found->order != nullptr) {
            return as_named(found->order, lhs, rhs);
        }
    }
    if constexpr (ordered<T>) {
        return ordering_of(compare__T_T(lhs, rhs));
    } else if constexpr (std::is_same_v<T, bytes>) {
        return ordering_of(compare__bytes_bytes(lhs, rhs));
    } else if constexpr (std::is_same_v<T, tenor>) {
        return ordering_of(compare__tenor_tenor(lhs, rhs));
    } else if constexpr (abstract_value<T>) {
        if (!lhs.held_ || !rhs.held_) {
            return !lhs.held_ && !rhs.held_ ? std::partial_ordering::equivalent
                                            : std::partial_ordering::unordered;
        }
        return lhs.held_->order_(*rhs.held_, declared);
    } else if constexpr (is_set<T>::value || is_dict<T>::value) {
        // Of one size, `equivalent` where they are equal, and `unordered`
        // otherwise: a subset is not looked for.
        if (lhs.size() != rhs.size()) {
            return lhs.size() <=> rhs.size();
        }
        return equal_of(lhs, rhs, declared) ? std::partial_ordering::equivalent
                                            : std::partial_ordering::unordered;
    } else if constexpr (is_list<T>::value || is_fixed_list<T>::value) {
        // Length decides first; then the first position that is not
        // equivalent.
        if (lhs.size() != rhs.size()) {
            return lhs.size() <=> rhs.size();
        }
        for (std::size_t at = 0; at < lhs.size(); ++at) {
            const std::partial_ordering outcome =
                order_of<typename T::value_type>(lhs[at], rhs[at], declared);
            if (outcome != 0) {
                return outcome;
            }
        }
        return std::partial_ordering::equivalent;
    } else if constexpr (is_tuple<T>::value) {
        return first_unequal<std::tuple_size_v<T>>(
            [&](auto at) {
                constexpr std::size_t position = decltype(at)::value;
                return order_of(std::get<position>(lhs), std::get<position>(rhs), declared);
            });
    } else if constexpr (concrete_struct<T>) {
        return first_unequal<std::tuple_size_v<std::remove_cvref_t<decltype(fields<T>::members)>>>(
            [&](auto at) {
                const auto member = std::get<decltype(at)::value>(fields<T>::members);
                return order_of(lhs.*member, rhs.*member, declared);
            });
    } else {
        // Only a type that `declared` orders gets past `has_order`, and it was
        // compared above.
        return std::partial_ordering::unordered;
    }
}

} // namespace detail

/// How the program orders two values of `T`: by `Compare`, a lambda that
/// captures nothing and calls the `compare_` it declares for them.
template <class T, class Compare>
declared_order ordered_by(Compare) {
    return {&typeid(T),
            [](const void* lhs, const void* rhs) {
                return detail::ordering_of(Compare{}(*static_cast<const T*>(lhs), *static_cast<const T*>(rhs)));
            },
            nullptr};
}

/// `==` of two values of `T`, with no `compare_` or a dictionary: by `Equal`, a
/// lambda that captures nothing.
template <class T, class Equal>
declared_order equal_by(Equal) {
    return {&typeid(T), nullptr, [](const void* lhs, const void* rhs) {
                return static_cast<bool>(Equal{}(*static_cast<const T*>(lhs), *static_cast<const T*>(rhs)));
            }};
}

/// The order of two values of the struct `S`, each held by a value of one
/// abstract struct (OPS-14): field by field, each by the candidate of
/// `compare_` that `declared` has for its type, or by core's, and a field whose
/// type has neither by its `==`.
template <class S>
std::partial_ordering held_order(const S& lhs, const S& rhs, declared_orders declared) {
    return detail::first_unequal<std::tuple_size_v<std::remove_cvref_t<decltype(fields<S>::members)>>>(
        [&](auto at) {
            const auto member = std::get<decltype(at)::value>(fields<S>::members);
            using Field = std::remove_cvref_t<decltype(lhs.*member)>;
            // Asked with no struct taken to have an order, `S` included: a field
            // that leads back to `S` (`children: list<S>`) has one only where
            // every field of `S` has (hgl-compiler#1509). Where the program
            // declares nothing it is worked out as this is compiled.
            constexpr bool by_core = detail::has_order<Field>();
            if (declared.empty() ? by_core : detail::has_order<Field>(declared)) {
                return detail::order_of(lhs.*member, rhs.*member, declared);
            }
            return detail::equal_of(lhs.*member, rhs.*member, declared)
                       ? std::partial_ordering::equivalent
                       : std::partial_ordering::unordered;
        });
}

/// `compare_<S>(lhs: S, rhs: S) -> CmpResult requires S in abstract struct`
/// (OPS-14): `unordered` where the two hold different structs, or one
/// generic struct with different arguments; otherwise `held_order` of them,
/// with what the program declares for the types it reaches.
template <abstract_value S>
CmpResult compare__S_S(const S& lhs, const S& rhs, declared_orders declared = {}) {
    return detail::outcome_of(detail::order_of(lhs, rhs, declared));
}

} // namespace hglrt
