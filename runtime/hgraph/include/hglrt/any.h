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
#include <hglrt/tolerance.h>
#include <hglrt/value_text.h>
#include <hglrt/values.h>

#include <algorithm>
#include <array>
#include <cmath>
#include <concepts>
#include <cstddef>
#include <expected>
#include <functional>
#include <memory>
#include <optional>
#include <source_location>
#include <span>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <typeinfo>
#include <utility>
#include <vector>

namespace hglrt {

template <class S>
struct fields;

template <class S>
struct abstract_fields;

template <class K>
struct set;

template <class K, class V>
struct dict;

template <class K>
struct set_delta;

template <class K, class V, class D>
struct dict_delta;

/// A key that goes by selected parts of its value (TYPE-25, key_parts.h).
template <class T, class By>
struct keyed;

/// Whether `K` is a key with parts.
template <class K>
struct is_keyed : std::false_type {};
template <class T, class By>
struct is_keyed<keyed<T, By>> : std::true_type {};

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

/// Whether two values of a `T` are compared by the values they are made of.
template <class T>
inline constexpr bool compares_parts =
    is_optional<T>::value || is_recursive<T>::value || is_nullable_delta<T>::value || is_tuple_delta<T>::value ||
    is_list_delta<T>::value || is_tuple<T>::value || is_list<T>::value || is_fixed_list<T>::value;

/// Whether two such values have the same shape, and `part` holds of each two
/// values in one place. What a delta removes and a size it gives are exact.
template <class T, class Part>
    requires compares_parts<T>
bool same_parts(const T& a, const T& b, const Part& part) {
    if constexpr (is_optional<T>::value || is_recursive<T>::value) {
        return a.has_value() == b.has_value() && (!a.has_value() || part(*a, *b));
    } else if constexpr (is_nullable_delta<T>::value) {
        return part(a.value, b.value);
    } else if constexpr (is_tuple_delta<T>::value || is_list_delta<T>::value) {
        if constexpr (is_list_delta<T>::value) {
            if (a.size_modified != b.size_modified) return false;
        }
        return a.removed == b.removed && part(a.updated, b.updated);
    } else if constexpr (is_tuple<T>::value) {
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return (part(std::get<I>(a), std::get<I>(b)) && ...);
        }(std::make_index_sequence<std::tuple_size_v<T>>{});
    } else {
        if (a.size() != b.size()) return false;
        for (std::size_t i = 0; i < a.size(); ++i) {
            // The element's own type: one of a `list<bool>` is a bit.
            const typename T::value_type& x = a[i];
            const typename T::value_type& y = b[i];
            if (!part(x, y)) return false;
        }
        return true;
    }
}

// FN-3 compares the complete value independently of ordinary equality (ERR-4).
template <class T>
bool identical(const T& a, const T& b) {
    if constexpr (std::is_floating_point_v<T>) {
        return (std::isnan(a) && std::isnan(b)) || (a == b && std::signbit(a) == std::signbit(b));
    } else if constexpr (std::same_as<T, error>) {
        if (a.code != b.code || a.message != b.message || bool(a.context) != bool(b.context)) return false;
        const auto same_site = [](const std::source_location& x, const std::source_location& y) {
            return x.line() == y.line() && x.column() == y.column() &&
                   std::string_view{x.file_name()} == y.file_name();
        };
        if (!same_site(a.place.where, b.place.where) || !same_site(a.place.expectation, b.place.expectation)) {
            return false;
        }
        return !a.context || (a.context->node == b.context->node && a.context->phase == b.context->phase &&
                              a.context->evaluation_time == b.context->evaluation_time);
    } else if constexpr (is_keyed<T>::value) {
        // TYPE-25.4: a key holds its value whole, and its `==` reads parts of it.
        return identical(a.value, b.value);
    } else if constexpr (compares_parts<T>) {
        return same_parts(a, b, [](const auto& x, const auto& y) { return identical(x, y); });
    } else if constexpr (is_expected<T>::value) {
        if (a.has_value() != b.has_value()) return false;
        if (!a) return identical(a.error(), b.error());
        if constexpr (std::is_void_v<typename T::value_type>) return true;
        else return identical(*a, *b);
    } else if constexpr (is_hgl_dict<T>::value || is_hgl_set<T>::value) {
        // Ordinary key lookup cannot even find a NaN in its own set.
        // Count each matching entry once, including repeated NaN keys.
        if (a.size() != b.size()) return false;
        const auto same = [](const auto& x, const auto& y) {
            if constexpr (is_hgl_dict<T>::value) {
                return identical(x.first, y.first) && identical(x.second, y.second);
            } else {
                return identical(x, y);
            }
        };
        for (const auto& entry : a) {
            const auto other = [&] {
                if constexpr (is_hgl_dict<T>::value) return b.find(entry.first);
                else return b.find(entry);
            }();
            if (other == b.end()) return std::is_permutation(a.begin(), a.end(), b.begin(), b.end(), same);
            if (!same(entry, *other)) return false;
        }
        return true;
    } else if constexpr (requires { typename T::mapped_type; }) {
        // A list delta stores updates by integer position in an ordered map.
        return std::equal(a.begin(), a.end(), b.begin(), b.end(), [](const auto& x, const auto& y) {
            return x.first == y.first && identical(x.second, y.second);
        });
    } else if constexpr (requires { fields<T>::members; }) {
        if constexpr (requires { a.removed_; }) {
            if (a.removed_ != b.removed_) return false;
        }
        return std::apply([&](auto... member) { return (identical(a.*member, b.*member) && ...); },
                          fields<T>::members);
    } else if constexpr (requires { a.held_->identical_(*b.held_); }) {
        return a.held_ && b.held_ ? a.held_->identical_(*b.held_) : !a.held_ && !b.held_;
    } else if constexpr (std::same_as<T, any>) {
        return a.identical_to(b);
    } else if constexpr (requires { a.held; }) {
        return identical(a.held, b.held);
    } else if constexpr (requires { a == b; }) {
        return a == b;
    } else {
        return false;
    }
}

/// TST-4: whether two values are equal where each pair of their numbers may
/// differ `within` a tolerance, at any depth. All else is exact: the shape, a
/// key, a member of a set, an index, a size and what a delta removes. `within`
/// keeps the numbers that made the values differ.
template <class T>
bool close_to(const T& a, const T& b, Tolerance& within) {
    if constexpr (std::same_as<T, i64> || std::same_as<T, f64>) {
        return within.admits(a, b);
    } else if constexpr (compares_parts<T>) {
        return same_parts(a, b, [&](const auto& x, const auto& y) { return close_to(x, y, within); });
    } else if constexpr (is_expected<T>::value) {
        if (a.has_value() != b.has_value()) return false;
        if (!a) return a.error() == b.error();
        if constexpr (std::is_void_v<typename T::value_type>) return true;
        else return close_to(*a, *b, within);
    } else if constexpr (is_hgl_dict<T>::value) {
        if (a.size() != b.size()) return false;
        for (const auto& [key, value] : a) {
            if (!b.contains(key)) return false;
        }
        // A dictionary has no order (CTRL-12): of the entries that differ, the
        // one whose key has the first text is named.
        std::optional<std::pair<std::string, std::optional<std::string>>> first;
        for (const auto& [key, value] : a) {
            if (close_to(value, b.find(key)->second, within)) continue;
            auto apart = within.take_apart();
            auto text = text_of(key);
            if (!first.has_value() || text < first->first) first.emplace(std::move(text), std::move(apart));
        }
        if (!first.has_value()) return true;
        within.put_apart(std::move(first->second));
        return false;
    } else if constexpr (is_hgl_set<T>::value) {
        return a == b;
    } else if constexpr (requires { typename T::mapped_type; }) {
        // A list delta's updates, by position.
        return std::equal(a.begin(), a.end(), b.begin(), b.end(), [&](const auto& x, const auto& y) {
            return x.first == y.first && close_to(x.second, y.second, within);
        });
    } else if constexpr (requires { fields<T>::members; }) {
        if constexpr (requires { a.removed_; }) {
            if (a.removed_ != b.removed_) return false;
        }
        return std::apply([&](auto... member) { return (close_to(a.*member, b.*member, within) && ...); },
                          fields<T>::members);
    } else if constexpr (requires { a.held_->close_(*b.held_, within); }) {
        return a.held_ && b.held_ ? a.held_->close_(*b.held_, within) : !a.held_ && !b.held_;
    } else if constexpr (requires { a.close_(b, within); }) {
        return a.close_(b, within);
    } else {
        return a == b;
    }
}

template <class T>
consteval std::string_view trait_type_id() {
    return std::source_location::current().function_name();
}

/// Graph-shared, cycle-safe trait reachability (TYPE-1, TYPE-8). For each tag,
/// type `T` instantiates one `trait_node_holder` regardless of how many paths
/// reach it, avoiding exponential specialization on diamond struct graphs.
/// Visited nodes are keyed by `source_location::function_name()` rather than
/// pointer equality to avoid a GCC 15 `-fsanitize=address` `consteval` bug;
/// the visited lookup scans prior IDs across all pushed child edges
/// (O(V*(E+1)) comparisons).
struct trait_node {
    bool base;
    std::string_view id;
    std::span<const trait_node* const> (*children)();
};

template <bool Target, class Test = decltype(&trait_node::base)>
consteval bool trait_reach(const trait_node* start, Test test = &trait_node::base) {
    std::vector<const trait_node*> stack;
    std::vector<const trait_node*> visited;
    stack.push_back(start);
    while (!stack.empty()) {
        const trait_node* current = stack.back();
        stack.pop_back();
        bool seen = false;
        for (const trait_node* prior : visited) {
            if (prior->id == current->id) {
                seen = true;
                break;
            }
        }
        if (seen) {
            continue;
        }
        visited.push_back(current);
        if (std::invoke(test, *current) == Target) {
            return Target;
        }
        for (const trait_node* child : current->children()) {
            stack.push_back(child);
        }
    }
    return !Target;
}

struct eq_tag {};
struct hash_tag {};
struct f64_tag {};
struct name_tag {};
struct text_tag {};

template <class Tag, class T>
struct trait_base;

template <class Tag, class T>
constexpr std::span<const trait_node* const> trait_children();

template <class Tag, class T>
struct trait_node_holder {
    static constexpr trait_node value{trait_base<Tag, T>::value, trait_type_id<T>(),
                                      &trait_children<Tag, T>};
};

template <class Tag, class... Ts>
struct trait_edge_holder {
    static constexpr std::array<const trait_node*, sizeof...(Ts)> value = {
        &trait_node_holder<Tag, std::remove_cvref_t<Ts>>::value...};
};

template <class Tag, class Tuple>
struct tuple_edges {
    static constexpr std::span<const trait_node* const> value{};
};

// TYPE-6: abstract field tuples can reach their own edge array through a
// recursive child. Form the span when reading the children.
template <class Tag, class... Ts>
struct tuple_edges<Tag, std::tuple<Ts...>> : trait_edge_holder<Tag, Ts...> {};

template <class Tag, class Tuple>
struct member_edges {
    static constexpr std::span<const trait_node* const> value{};
};

// TYPE-6: form the span only when reading the children. Two structs in
// the same traversal may share a still-initializing array of field types.
template <class Tag, class S, class... Member>
struct member_edges<Tag, std::tuple<Member S::*...>> : trait_edge_holder<Tag, Member...> {};

template <class T>
struct is_trait_compound : std::false_type {};
template <class... Ts>
struct is_trait_compound<std::tuple<Ts...>> : std::true_type {};
template <class T>
struct is_trait_compound<std::optional<T>> : std::true_type {};
template <class T>
struct is_trait_compound<recursive<T>> : std::true_type {};
template <class T, class D>
struct is_trait_compound<nullable_delta<T, D>> : std::true_type {};
template <class T>
struct is_trait_compound<list<T>> : std::true_type {};
template <class T, std::size_t N>
struct is_trait_compound<std::array<T, N>> : std::true_type {};
template <class L, class D>
struct is_trait_compound<list_delta<L, D>> : std::true_type {};
template <class T, class... D>
struct is_trait_compound<tuple_delta<T, D...>> : std::true_type {};
template <class K>
struct is_trait_compound<set<K>> : std::true_type {};
template <class K, class V>
struct is_trait_compound<dict<K, V>> : std::true_type {};
template <class K>
struct is_trait_compound<set_delta<K>> : std::true_type {};
template <class K, class V, class D>
struct is_trait_compound<dict_delta<K, V, D>> : std::true_type {};
template <class V, class E>
struct is_trait_compound<std::expected<V, E>> : std::true_type {};

template <class T>
struct trait_base<eq_tag, T> {
    static constexpr bool value = [] {
        // TYPE-3, TYPE-8: a struct's defaulted equality can instantiate
        // an invalid compound comparison before we reach its children.
        if constexpr (is_trait_compound<T>::value || requires { fields<T>::members; }) {
            return true;
        } else {
            return std::equality_comparable<T>;
        }
    }();
};

template <class T>
struct trait_base<hash_tag, T> {
    static constexpr bool value = [] {
        if constexpr (is_trait_compound<T>::value || std::same_as<T, any>) {
            return true;
        } else if constexpr (std::same_as<T, hgraph::ErrorContext>) {
            return false;
        } else if constexpr (requires { fields<T>::members; }) {
            return true;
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

template <class T>
struct trait_base<f64_tag, T> {
    static constexpr bool value = !is_trait_compound<T>::value && std::is_floating_point_v<T>;
};

template <class T>
struct trait_base<name_tag, T>
    : std::bool_constant<
          is_trait_compound<T>::value || std::same_as<T, i64> || std::same_as<T, f64> ||
          std::same_as<T, bool> || std::same_as<T, str> || std::same_as<T, bytes> ||
          std::same_as<T, date> || std::same_as<T, time> || std::same_as<T, datetime> ||
          std::same_as<T, duration> || std::same_as<T, civil_datetime> ||
          std::same_as<T, zoned_datetime> || std::same_as<T, timezone> ||
          std::same_as<T, zoned_time> || std::same_as<T, tenor> ||
          std::same_as<T, type_value> || std::same_as<T, error> || std::same_as<T, any> ||
          named_enum<T> || requires { type_named<T>::name; } || requires { value_form<T>::name(); } ||
          requires { T::hgl_name; }> {};

template <class Tag, class T>
constexpr std::span<const trait_node* const> trait_children_for() {
    if constexpr (is_tuple<T>::value) {
        return tuple_edges<Tag, T>::value;
    } else if constexpr (std::same_as<Tag, name_tag>) {
        // TYPE-3: applied_struct_name names the arguments of a nominal
        // type. Its fields play no part in that name.
        if constexpr (requires { typename type_named<T>::type_arguments; }) {
            return tuple_edges<Tag, typename type_named<T>::type_arguments>::value;
        } else {
            return {};
        }
    } else if constexpr (requires { typename abstract_fields<T>::types; }) {
        if constexpr (std::same_as<Tag, f64_tag>) {
            return tuple_edges<Tag, typename abstract_fields<T>::types>::value;
        } else {
            return {};
        }
    } else if constexpr (requires { fields<T>::members; }) {
        if constexpr (std::same_as<Tag, text_tag> &&
                      !requires(const T& value) { value_form<T>::text(value); }) {
            return {};
        } else {
            return member_edges<Tag, std::remove_cvref_t<decltype(fields<T>::members)>>::value;
        }
    } else {
        return {};
    }
}

template <class Tag, class T>
struct trait_children_spec {
    static constexpr std::span<const trait_node* const> value() {
        return trait_children_for<Tag, T>();
    }
};

template <class Tag, class T>
struct trait_children_spec<Tag, std::optional<T>> {
    static constexpr std::span<const trait_node* const> value() {
        return trait_edge_holder<Tag, T>::value;
    }
};

template <class Tag, class T>
struct trait_children_spec<Tag, recursive<T>> {
    static constexpr std::span<const trait_node* const> value() {
        return trait_edge_holder<Tag, T>::value;
    }
};

template <class Tag, class T, class D>
struct trait_children_spec<Tag, nullable_delta<T, D>> {
    static constexpr std::span<const trait_node* const> value() {
        if constexpr (std::same_as<Tag, f64_tag> || std::same_as<Tag, name_tag>) {
            return trait_edge_holder<Tag, T, D>::value;
        } else {
            return trait_edge_holder<Tag, D>::value;
        }
    }
};

template <class Tag, class T>
struct trait_children_spec<Tag, list<T>> {
    static constexpr std::span<const trait_node* const> value() {
        return trait_edge_holder<Tag, T>::value;
    }
};

template <class Tag, class T, std::size_t N>
struct trait_children_spec<Tag, std::array<T, N>> {
    static constexpr std::span<const trait_node* const> value() {
        return trait_edge_holder<Tag, T>::value;
    }
};

template <class Tag, class L, class D>
struct trait_children_spec<Tag, list_delta<L, D>> {
    static constexpr std::span<const trait_node* const> value() {
        if constexpr (std::same_as<Tag, f64_tag> || std::same_as<Tag, name_tag>) {
            return trait_edge_holder<Tag, L, D>::value;
        } else {
            return trait_edge_holder<Tag, D>::value;
        }
    }
};

template <class Tag, class T, class... D>
struct trait_children_spec<Tag, tuple_delta<T, D...>> {
    static constexpr std::span<const trait_node* const> value() {
        if constexpr (std::same_as<Tag, f64_tag> || std::same_as<Tag, name_tag>) {
            return trait_edge_holder<Tag, T, D...>::value;
        } else {
            return trait_edge_holder<Tag, D...>::value;
        }
    }
};

template <class Tag, class K>
struct trait_children_spec<Tag, set<K>> {
    static constexpr std::span<const trait_node* const> value() {
        return trait_edge_holder<Tag, K>::value;
    }
};

template <class Tag, class K, class V>
struct trait_children_spec<Tag, dict<K, V>> {
    static constexpr std::span<const trait_node* const> value() {
        return trait_edge_holder<Tag, K, V>::value;
    }
};

// TYPE-1, TYPE-8, TYPE-16: equality and hashing use the stored keys and
// changes. Stability and naming also need the declared dictionary value.
// Both runtime walks visit added/updated and removed through fields in collections.h.
template <class Tag, class K>
struct trait_children_spec<Tag, set_delta<K>> : trait_children_spec<Tag, set<K>> {};

template <class Tag, class K, class V, class D>
struct trait_children_spec<Tag, dict_delta<K, V, D>> {
    static constexpr std::span<const trait_node* const> value() {
        if constexpr (std::same_as<Tag, f64_tag> || std::same_as<Tag, name_tag>) {
            return trait_edge_holder<Tag, K, V, D>::value;
        } else {
            return trait_edge_holder<Tag, K, D>::value;
        }
    }
};

template <class Tag, class V, class E>
struct trait_children_spec<Tag, std::expected<V, E>> {
    static constexpr std::span<const trait_node* const> value() {
        // ERR-2, TYPE-3, TYPE-8: a void success stores no value, but
        // spelling result<V, E> still requires names for both arguments.
        if constexpr (std::is_void_v<V> && !std::same_as<Tag, name_tag>) {
            return trait_edge_holder<Tag, E>::value;
        } else {
            return trait_edge_holder<Tag, V, E>::value;
        }
    }
};

template <class Tag, class T>
constexpr std::span<const trait_node* const> trait_children() {
    return trait_children_spec<Tag, T>::value();
}

// TYPE-3, TYPE-6, TYPE-8: check operators in the field graph, including
// the payloads of indirect containers, before an enclosing operator can
// instantiate a dependent exception specification.
struct eq_operator_tag {};

template <class Owner>
struct eq_dependency_tag {};

template <class From, class To>
inline constexpr bool equality_reaches = trait_reach<true>(
    &trait_node_holder<eq_tag, From>::value,
    [](const trait_node& node) { return node.id == trait_type_id<To>(); });

// Within a cycle there is no child-first order. A wrapper may still
// need its argument's operator (including a missing or deleted one).
// These dependencies only go from a specialization to its arguments.
template <class Owner, class T>
struct equality_argument : std::false_type {};

template <class T>
struct equality_payload {
    using type = T;
};

template <class T>
struct equality_payload<recursive<T>> : equality_payload<T> {};

template <template <class...> class F, class... Args, class T>
struct equality_argument<F<Args...>, T>
    : std::bool_constant<(std::same_as<typename equality_payload<Args>::type, T> || ...)> {};

template <template <class, auto...> class F, class Arg, auto... Values, class T>
    requires(sizeof...(Values) != 0)
struct equality_argument<F<Arg, Values...>, T>
    : std::bool_constant<std::same_as<typename equality_payload<Arg>::type, T>> {};

// Walk the whole cycle with trait_reach's visited set. Only recurse into
// a separate operator check for an outgoing edge or a stored argument.
template <class Owner, class T>
struct trait_node_holder<eq_dependency_tag<Owner>, T> {
    static constexpr bool in_cycle = equality_reaches<T, Owner>;
    static constexpr bool ready = [] {
        if constexpr (!in_cycle || equality_argument<Owner, T>::value) {
            return trait_base<eq_operator_tag, T>::value;
        } else {
            return true;
        }
    }();

    static constexpr std::span<const trait_node* const> children() {
        if constexpr (in_cycle) {
            return trait_children<eq_dependency_tag<Owner>, T>();
        } else {
            return {};
        }
    }

    static constexpr trait_node value{ready, trait_type_id<T>(), &children};
};

template <class T>
struct trait_base<eq_operator_tag, T> {
    static constexpr bool value = [] {
        if constexpr (trait_reach<false>(&trait_node_holder<eq_dependency_tag<T>, T>::value)) {
            return std::equality_comparable<T>;
        } else {
            return false;
        }
    }();
};

/// TYPE-1, TYPE-8: skip the operator walk entirely if any reachable leaf
/// lacks equality or any stored key lacks a hash.
template <class Tag, class T>
struct equality_walk
    : std::bool_constant<trait_reach<false>(&trait_node_holder<Tag, std::remove_cvref_t<T>>::value)> {};

template <class T>
struct can_equal : std::conjunction<equality_walk<eq_tag, T>, equality_walk<eq_operator_tag, T>> {};

/// True when `T` and its parts can be hashed by `hglrt::hash_of` without
/// triggering a hard compile error on containers or generated structs whose
/// `std::hash` specializations are unconstrained.
template <class T>
struct can_hash
    : std::bool_constant<trait_reach<false>(&trait_node_holder<hash_tag, std::remove_cvref_t<T>>::value)> {};

// TYPE-8: set and dictionary equality use contains/find, including in
// their deltas. Only keys need a hash. The graph still checks equality
// of the keys and the stored values.
template <class K>
struct trait_base<eq_tag, set<K>> : can_hash<K> {};
template <class K, class V>
struct trait_base<eq_tag, dict<K, V>> : can_hash<K> {};
template <class K>
struct trait_base<eq_tag, set_delta<K>> : can_hash<K> {};
template <class K, class V, class D>
struct trait_base<eq_tag, dict_delta<K, V, D>> : can_hash<K> {};

// FN-3, NUM-2: hash with the same recursion as identical. In particular
// NaN payloads do not distinguish calls, and dictionary order is immaterial.
template <class T>
std::size_t identity_hash(const T& value) {
    if constexpr (std::is_floating_point_v<T>) {
        if (std::isnan(value)) return 0;
        return combined(std::hash<T>{}(value), std::signbit(value));
    } else if constexpr (std::same_as<T, error>) {
        auto seed = combined(identity_hash(value.code), identity_hash(value.message));
        for (const auto& site : {value.place.where, value.place.expectation}) {
            seed = combined(seed, std::hash<std::string_view>{}(site.file_name()));
            seed = combined(combined(seed, site.line()), site.column());
        }
        if (value.context) {
            seed = combined(seed, identity_hash(value.context->node));
            seed = combined(seed, identity_hash(value.context->phase));
            seed = combined(seed, identity_hash(value.context->evaluation_time));
        }
        return seed;
    } else if constexpr (is_keyed<T>::value) {
        return identity_hash(value.value);
    } else if constexpr (is_optional<T>::value || is_recursive<T>::value) {
        return value.has_value() ? combined(1, identity_hash(*value)) : 0;
    } else if constexpr (is_expected<T>::value) {
        if (!value) return combined(0, identity_hash(value.error()));
        if constexpr (std::is_void_v<typename T::value_type>) return 1;
        else return combined(1, identity_hash(*value));
    } else if constexpr (is_nullable_delta<T>::value) {
        return identity_hash(value.value);
    } else if constexpr (is_tuple_delta<T>::value || is_list_delta<T>::value) {
        auto seed = identity_hash(value.updated);
        for (const auto position : value.removed) seed = combined(seed, identity_hash(position));
        if constexpr (is_list_delta<T>::value) seed = combined(seed, identity_hash(value.size_modified));
        return seed;
    } else if constexpr (is_tuple<T>::value) {
        std::size_t seed = std::tuple_size_v<T>;
        std::apply([&](const auto&... part) { ((seed = combined(seed, identity_hash(part))), ...); }, value);
        return seed;
    } else if constexpr (is_list<T>::value || is_fixed_list<T>::value) {
        auto seed = value.size();
        for (const typename T::value_type& part : value) seed = combined(seed, identity_hash(part));
        return seed;
    } else if constexpr (is_hgl_dict<T>::value || is_hgl_set<T>::value) {
        auto seed = value.size();
        for (const auto& entry : value) {
            if constexpr (is_hgl_dict<T>::value) {
                seed += combined(identity_hash(entry.first), identity_hash(entry.second));
            } else {
                seed += identity_hash(entry);
            }
        }
        return seed;
    } else if constexpr (requires { typename T::mapped_type; }) {
        auto seed = value.size();
        for (const auto& [index, part] : value) {
            seed = combined(combined(seed, identity_hash(index)), identity_hash(part));
        }
        return seed;
    } else if constexpr (requires { fields<T>::members; }) {
        std::size_t seed = 0;
        if constexpr (requires { value.removed_; }) seed = combined(seed, identity_hash(value.removed_));
        std::apply([&](auto... field) { ((seed = combined(seed, identity_hash(value.*field))), ...); },
                   fields<T>::members);
        return seed;
    } else if constexpr (requires { value.held_->identity_hash_(); }) {
        return value.held_ ? value.held_->identity_hash_() : 0;
    } else if constexpr (std::same_as<T, any>) {
        return value.identity_hash();
    } else if constexpr (requires { value.held; }) {
        return identity_hash(value.held);
    } else if constexpr (can_hash<T>::value) {
        return ::hglrt::hash_of(value);
    } else {
        // Opaque SDK leaves can still be compared within their type.
        return 0;
    }
}

/// TYPE-3, TYPE-6: whether type_name can spell T and its type arguments.
template <class T>
struct has_hgl_name
    : std::bool_constant<trait_reach<false>(&trait_node_holder<name_tag, std::remove_cvref_t<T>>::value)> {};

// TYPE-8: text_of renders values, including fields of recursive structs.
// Check names separately so a type used only in a name needs no field text.
template <class T>
struct trait_base<text_tag, T> : has_hgl_name<T> {};

// TYPE-8, ERR-2: these renderers print their children without spelling
// the enclosing type. The child edges still check each value's text.
// Structs and deltas print their names and keep the check above.
template <class T>
    requires(is_optional<T>::value || is_recursive<T>::value || is_tuple<T>::value ||
             is_list<T>::value || is_fixed_list<T>::value || is_hgl_set<T>::value ||
             is_hgl_dict<T>::value || is_expected<T>::value)
struct trait_base<text_tag, T> : std::true_type {};

// TYPE-25, TST-4: a key with parts is written as the whole value it holds.
// Its name and its text need those of that value.
template <class T, class By>
struct trait_base<text_tag, keyed<T, By>> : std::true_type {};
template <class T, class By>
struct trait_base<name_tag, keyed<T, By>> : std::true_type {};
template <class T, class By>
struct trait_children_spec<text_tag, keyed<T, By>> {
    static constexpr std::span<const trait_node* const> value() { return trait_edge_holder<text_tag, T>::value; }
};
template <class T, class By>
struct trait_children_spec<name_tag, keyed<T, By>> {
    static constexpr std::span<const trait_node* const> value() { return trait_edge_holder<name_tag, T>::value; }
};

template <class T>
struct can_text
    : std::bool_constant<trait_reach<false>(&trait_node_holder<text_tag, std::remove_cvref_t<T>>::value)> {};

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

/// Finds an `f64` held by an `any` or abstract struct in a key (TYPE-1).
/// When the abstract struct's concrete type determines the failure, `field`
/// names that struct and its first field that holds an `f64`.
template <class T>
bool has_unstable_key(const T& value, std::string& field);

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

    /// TYPE-8, TYPE-11, TYPE-16b: a window's sample list loses its bounds
    /// in C++. The generated identity literal has static storage duration.
    template <hgraph::fixed_string Identity, class T>
    static any box_typed(T value) {
        any boxed;
        boxed.held_ = std::make_unique<model<T>>(std::move(value), Identity.sv());
        return boxed;
    }

    /// TYPE-8, TYPE-14: T? to any? keeps absence and the identity of T.
    template <hgraph::fixed_string Identity, class T>
    static std::optional<any> box_present(const T& value) {
        if (!value.has_value()) return std::nullopt;
        return box_typed<Identity>(*value);
    }

    /// GEN-5k, TYPE-8: a nullable taken whole has its own exact type.
    /// Keep this explicit so widening to any? still preserves absence.
    template <class T>
        requires(detail::is_optional<T>::value || detail::is_recursive<T>::value)
    static any box_nullable(T value) {
        any boxed;
        boxed.held_ = std::make_unique<model<T>>(std::move(value));
        return boxed;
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

    /// FN-3 keeps the exact type and configuration of a boxed value.
    std::size_t identity_hash() const { return held_ ? held_->identity_hash() : 0; }

    bool identical_to(const any& other) const {
        if (!held_ || !other.held_) return !held_ && !other.held_;
        return held_->identical_to(*other.held_);
    }

    /// TST-4: as `==`, with each number of the value held `within` a tolerance.
    bool close_(const any& other, detail::Tolerance& within) const {
        if (!held_ || !other.held_) return !held_ && !other.held_;
        return held_->close(*other.held_, within);
    }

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
        explicit holder(std::string_view identity) : identity_(identity) {}

        std::string_view identity_;

        std::size_t type_hash() const {
            const auto seed = type().hash_code();
            return identity_.empty() ? seed : detail::combined(seed, std::hash<std::string_view>{}(identity_));
        }

        bool same_type(const holder& other) const {
            return type() == other.type() && identity_ == other.identity_;
        }

        holder(const holder&) = delete;
        holder& operator=(const holder&) = delete;
        virtual ~holder() = default;

        [[nodiscard]] virtual const std::type_info& type() const noexcept = 0;
        virtual std::size_t identity_hash() const = 0;
        virtual bool identical_to(const holder& other) const = 0;
        [[nodiscard]] virtual bool equals(const holder& other) const = 0;
        [[nodiscard]] virtual bool close(const holder& other, detail::Tolerance& within) const = 0;
        [[nodiscard]] virtual std::size_t hash() const = 0;
        [[nodiscard]] virtual std::string text() const = 0;
        [[nodiscard]] virtual std::unique_ptr<holder> clone() const = 0;
        [[nodiscard]] virtual bool holds_f64() const = 0;
    };

    template <class T>
    struct model final : holder {
        explicit model(T value, std::string_view identity = {})
            : holder(identity), value_(std::move(value)) {}

        T value_;

        [[nodiscard]] const std::type_info& type() const noexcept override { return typeid(T); }

        std::size_t identity_hash() const override {
            return detail::combined(type_hash(), detail::identity_hash(value_));
        }

        bool identical_to(const holder& other) const override {
            if constexpr (detail::can_equal<T>::value) {
                return same_type(other) && detail::identical(value_, static_cast<const model<T>&>(other).value_);
            }
            return false;
        }

        /// Whether `other` holds a value of this type and `same` holds of the two.
        template <class Same>
        [[nodiscard]] bool equal_by(const holder& other, [[maybe_unused]] const Same& same) const {
            if (!same_type(other)) {
                return false;
            }
            if constexpr (detail::can_equal<T>::value) {
                return same(value_, static_cast<const model<T>&>(other).value_);
            } else {
                fail_uncoded("the value held by `any` has no equality");
            }
        }

        [[nodiscard]] bool equals(const holder& other) const override {
            return equal_by(other, [](const auto& a, const auto& b) -> bool { return a == b; });
        }

        [[nodiscard]] bool close(const holder& other, detail::Tolerance& within) const override {
            return equal_by(other, [&](const auto& a, const auto& b) { return detail::close_to(a, b, within); });
        }

        [[nodiscard]] std::size_t hash() const override {
            if constexpr (detail::can_hash<T>::value) {
                return detail::combined(type_hash(), ::hglrt::hash_of(value_));
            } else {
                fail_uncoded("the value held by `any` has no hash");
            }
        }

        [[nodiscard]] std::string text() const override {
            if constexpr (detail::can_text<T>::value) {
                return ::hglrt::text_of(value_);
            } else {
                return detail::without_text(std::string{"a value of "} + typeid(T).name());
            }
        }

        [[nodiscard]] std::unique_ptr<holder> clone() const override {
            return std::make_unique<model<T>>(value_, identity_);
        }

        [[nodiscard]] bool holds_f64() const override { return detail::value_holds_f64(value_); }
    };

    std::unique_ptr<holder> held_;
};

namespace detail {

/// True when `T` itself is `f64` or statically holds `f64` at any depth,
/// including through `abstract_fields<T>::types` and `recursive<U>` payloads
/// even when absent at runtime (TYPE-1). Shares one `trait_node_holder` per
/// distinct type to avoid exponential template instantiations on cyclic and
/// diamond struct graphs (visited lookup is O(V*(E+1)) ID comparisons); stops
/// at `any` and concrete children of abstract structs, which `value_holds_f64`
/// checks at runtime.
template <class T>
struct type_holds_f64
    : std::bool_constant<trait_reach<true>(&trait_node_holder<f64_tag, std::remove_cvref_t<T>>::value)> {};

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
    } else if constexpr (is_tuple_delta<T>::value) {
        return value_holds_f64(value.updated);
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
bool has_unstable_key(const T& value, std::string& field) {
    if constexpr (std::same_as<T, any>) {
        return value.holds_f64();
    } else if constexpr (requires { value.unstable_(field); }) {
        // TYPE-25.3: a key with parts is asked those alone.
        return value.unstable_(field);
    } else if constexpr (is_tuple<T>::value) {
        return std::apply([&](const auto&... part) { return (has_unstable_key(part, field) || ...); }, value);
    } else if constexpr (is_optional<T>::value || is_recursive<T>::value) {
        return value.has_value() && has_unstable_key(*value, field);
    } else if constexpr (is_nullable_delta<T>::value) {
        return value.value.has_value() && has_unstable_key(*value.value, field);
    } else if constexpr (is_tuple_delta<T>::value) {
        return has_unstable_key(value.updated, field);
    } else if constexpr (is_list<T>::value || is_fixed_list<T>::value) {
        for (const typename T::value_type& element : value) {
            if (has_unstable_key(element, field)) {
                return true;
            }
        }
        return false;
    } else if constexpr (is_list_delta<T>::value) {
        for (const auto& [position, change] : value.updated) {
            static_cast<void>(position);
            if (has_unstable_key(change, field)) {
                return true;
            }
        }
        return false;
    } else if constexpr (is_hgl_set<T>::value) {
        for (const auto& member : value) {
            if (has_unstable_key(member, field)) {
                return true;
            }
        }
        return false;
    } else if constexpr (is_hgl_dict<T>::value) {
        for (const auto& [key, entry] : value) {
            if (has_unstable_key(key, field) || has_unstable_key(entry, field)) {
                return true;
            }
        }
        return false;
    } else if constexpr (is_expected<T>::value) {
        if (value.has_value()) {
            if constexpr (std::is_void_v<typename T::value_type>) {
                return false;
            } else {
                return has_unstable_key(*value, field);
            }
        }
        return has_unstable_key(value.error(), field);
    } else if constexpr (requires { value.held_->has_unstable_key_(field); }) {
        return value.held_ != nullptr && value.held_->has_unstable_key_(field);
    } else if constexpr (requires { fields<T>::members; }) {
        return std::apply(
            [&](const auto... member) { return (has_unstable_key(value.*member, field) || ...); },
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
