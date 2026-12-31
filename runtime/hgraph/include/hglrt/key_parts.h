// A key of a set or a dictionary that goes by parts of its value (TYPE-25).
//
// `set<Option with key {.id}>` is a `set<keyed<Option, key_by::parts<false,
// key_by::path<0>>>>`: each member is the whole option, and two are one member
// where their `id` is one. The compiler writes the second argument (`KeyBy` of
// `hgl_lower`). `keyed` is a type of the containers and of hgraph's `TSS` and
// `TSD` alone: what a program takes out of one is the plain value (TYPE-25.7),
// whose own `==` and hash do not change.
//
// A container keeps the value that brought the key for as long as the key is
// there (TYPE-25.4, core's COLL-11), as `insert`, `try_emplace` and `insert_or_assign` do.
#pragma once

#include <hglrt/collections.h>

#include <algorithm>
#include <concepts>
#include <cstddef>
#include <functional>
#include <memory>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <typeinfo>
#include <utility>

namespace hglrt {

namespace detail {
struct key_parts_tag {};

template <class T>
struct trait_base<key_parts_tag, T> : is_keyed<T> {};

/// Whether `T` is a key with parts or has one in it, so that two values of it
/// that are `==` can differ (TYPE-25.2).
template <class T>
inline constexpr bool holds_key_parts =
    trait_reach<true>(&trait_node_holder<key_parts_tag, std::remove_cvref_t<T>>::value);
} // namespace detail

/// The comparison of a `configured` that no two nodes share (values.h), of a
/// value whose `==` leaves out what a node would publish.
struct never_shared {
    static constexpr std::string_view prefix = "hgl.unshared.";

    template <class T>
    static bool same(const T&, const T&) {
        return false;
    }
};

/// A key that goes by parts of its value: the whole value, of the type without
/// the key's parts, and `By`, which says how two are compared (`key_by`). `==`
/// and the hash are the key's. A value converts to a key where one is expected.
template <class T, class By>
struct keyed {
    /// The type without the key's parts (TYPE-25.7).
    using plain_type = T;

    /// The value that brought the key.
    T value{};

    keyed() = default;
    keyed(const T& plain) : value(plain) {}
    keyed(T&& plain) : value(std::move(plain)) {}
    /// A struct where the key's type is its abstract parent, or a tuple of
    /// such (TYPE-3).
    template <class U>
        requires(!is_keyed<std::remove_cvref_t<U>>::value && !std::same_as<std::remove_cvref_t<U>, T> &&
                 std::is_convertible_v<U, T>)
    keyed(U&& plain) : value(static_cast<T>(std::forward<U>(plain))) {}

    /// Whether a part that is compared holds an `f64` (TYPE-25.3), for
    /// `detail::has_unstable_key`.
    [[nodiscard]] bool unstable_(std::string& field) const { return By::unstable(value, field); }

    friend bool operator==(const keyed& lhs, const keyed& rhs) { return By::same(lhs.value, rhs.value); }
};

/// The type that a member or a key of type `K` has outside its collection
/// (TYPE-25.7).
template <class K>
struct plain_key {
    using type = K;
};
template <class T, class By>
struct plain_key<keyed<T, By>> {
    using type = T;
};
template <class K>
using plain_key_t = typename plain_key<K>::type;

/// The value that the key `key` holds (TYPE-25.7).
template <class K>
const plain_key_t<K>& plain(const K& key) {
    if constexpr (is_keyed<K>::value) {
        return key.value;
    } else {
        return key;
    }
}

/// How the parts of a key are compared (TYPE-25.2). Each says of two values
/// whether they are one key, gives a hash alike for those that are, finds a
/// part that no key may hold, and names the type, with `mark`, the `?` of a
/// nullable, where the language puts it.
namespace key_by {

/// The value whole, as a key without parts is compared (TYPE-1).
struct whole {
    template <class T>
    static bool same(const T& lhs, const T& rhs) {
        return lhs == rhs;
    }
    template <class T>
    static std::size_t hash(const T& value) {
        return ::hglrt::hash_of(value);
    }
    template <class T>
    static bool unstable(const T& value, std::string& field) {
        return ::hglrt::detail::has_unstable_key(value, field);
    }
    template <class T>
    static std::string name(std::string_view mark = "") {
        return type_name<T>() + std::string{mark};
    }
};

/// Whether `T` holds a value or none, as `T?` does.
template <class T>
inline constexpr bool nullable =
    ::hglrt::detail::is_optional<T>::value || ::hglrt::detail::is_recursive<T>::value;

/// The field at `I` of a struct, a parent's first (TYPE-25.1).
template <std::size_t I, class T>
const auto& field_at(const T& value) {
    if constexpr (abstract_value<T>) {
        return std::invoke(std::get<I>(abstract_fields<T>::members), value);
    } else {
        return value.*std::get<I>(fields<T>::members);
    }
}

/// A part, `.what.id`, by the position of each field on the way to it.
template <std::size_t... I>
struct path;

template <std::size_t I, std::size_t... Rest>
struct path<I, Rest...> {
    /// The value of the part, or a null pointer where it is null or a field on
    /// the way to it is (TYPE-25.10).
    template <class T>
    static const auto* reach(const T& value) {
        if constexpr (nullable<T>) {
            using Part = decltype(path::reach(*value));
            return value.has_value() ? path::reach(*value) : static_cast<Part>(nullptr);
        } else if constexpr (abstract_value<T>) {
            using Part = decltype(path::within(value));
            return value.held_ ? path::within(value) : static_cast<Part>(nullptr);
        } else {
            return path::within(value);
        }
    }

    /// The part as the language writes it, of the struct `T`.
    template <class T>
    static std::string text() {
        if constexpr (nullable<T>) {
            return path::template text<typename T::value_type>();
        } else {
            std::string written = ".";
            if constexpr (requires { type_named<T>::fields[I]; }) {
                written += type_named<T>::fields[I];
            } else {
                written += std::to_string(I);
            }
            if constexpr (sizeof...(Rest) != 0) {
                using Field = std::remove_cvref_t<decltype(field_at<I>(std::declval<const T&>()))>;
                written += path<Rest...>::template text<Field>();
            }
            return written;
        }
    }

  private:
    template <class T>
    static const auto* within(const T& value) {
        const auto& field = field_at<I>(value);
        if constexpr (sizeof...(Rest) != 0) {
            return path<Rest...>::reach(field);
        } else if constexpr (nullable<std::remove_cvref_t<decltype(field)>>) {
            return field.has_value() ? std::addressof(*field) : nullptr;
        } else {
            return std::addressof(field);
        }
    }
};

/// A struct written `with key {type, .id}` (TYPE-25.1): each of `Paths`, and
/// where `Actual`, the struct that the value is. A concrete struct is always
/// the one its type names.
template <bool Actual, class... Paths>
struct parts {
    template <class T>
    static bool same(const T& lhs, const T& rhs) {
        if constexpr (Actual && abstract_value<T>) {
            const held_value* const left = lhs.held_.get();
            const held_value* const right = rhs.held_.get();
            if (left == nullptr || right == nullptr) {
                return left == right;
            }
            if (typeid(*left) != typeid(*right)) {
                return false;
            }
        }
        return (one(Paths::reach(lhs), Paths::reach(rhs)) && ...);
    }

    template <class T>
    static std::size_t hash([[maybe_unused]] const T& value) {
        std::size_t seed = sizeof...(Paths);
        if constexpr (Actual && abstract_value<T>) {
            if (const held_value* const held = value.held_.get(); held != nullptr) {
                seed = ::hglrt::detail::combined(seed, typeid(*held).hash_code());
            }
        }
        ((seed = ::hglrt::detail::combined(seed, part_hash(Paths::reach(value)))), ...);
        return seed;
    }

    template <class T>
    static bool unstable([[maybe_unused]] const T& value, [[maybe_unused]] std::string& field) {
        return (part_unstable(Paths::reach(value), field) || ...);
    }

    template <class T>
    static std::string name(std::string_view mark = "") {
        std::string written = Actual ? "type" : "";
        ((written += (written.empty() ? "" : ", ") + Paths::template text<T>()), ...);
        return type_name<T>() + std::string{mark} + " with key {" + written + "}";
    }

  private:
    template <class P>
    static bool one(const P* lhs, const P* rhs) {
        return lhs != nullptr && rhs != nullptr ? *lhs == *rhs : lhs == rhs;
    }
    template <class P>
    static std::size_t part_hash(const P* part) {
        return part == nullptr ? 0 : ::hglrt::detail::combined(1, ::hglrt::hash_of(*part));
    }
    template <class P>
    static bool part_unstable(const P* part, std::string& field) {
        return part != nullptr && ::hglrt::detail::has_unstable_key(*part, field);
    }
};

/// A tuple, each position by its own (TYPE-25.9).
template <class... By>
struct each {
    template <class T>
    static bool same(const T& lhs, const T& rhs) {
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return (By::same(std::get<I>(lhs), std::get<I>(rhs)) && ...);
        }(std::index_sequence_for<By...>{});
    }
    template <class T>
    static std::size_t hash(const T& value) {
        std::size_t seed = sizeof...(By);
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            ((seed = ::hglrt::detail::combined(seed, By::hash(std::get<I>(value)))), ...);
        }(std::index_sequence_for<By...>{});
        return seed;
    }
    template <class T>
    static bool unstable(const T& value, std::string& field) {
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return (By::unstable(std::get<I>(value), field) || ...);
        }(std::index_sequence_for<By...>{});
    }
    template <class T>
    static std::string name(std::string_view mark = "") {
        std::string written;
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            ((written += (I == 0 ? "" : ", ") + By::template name<std::tuple_element_t<I, T>>()), ...);
        }(std::index_sequence_for<By...>{});
        return "tuple<" + written + ">" + std::string{mark};
    }
};

/// The elements of a list, or what a nullable holds (TYPE-25.9): two nulls are
/// one.
template <class By>
struct inside {
    template <class T>
    static bool same(const T& lhs, const T& rhs) {
        if constexpr (nullable<T>) {
            return lhs.has_value() && rhs.has_value() ? By::same(*lhs, *rhs) : lhs.has_value() == rhs.has_value();
        } else {
            return std::equal(lhs.begin(), lhs.end(), rhs.begin(), rhs.end(),
                              [](const auto& left, const auto& right) { return By::same(left, right); });
        }
    }
    template <class T>
    static std::size_t hash(const T& value) {
        if constexpr (nullable<T>) {
            return value.has_value() ? ::hglrt::detail::combined(1, By::hash(*value)) : 0;
        } else {
            std::size_t seed = value.size();
            for (const auto& element : value) {
                seed = ::hglrt::detail::combined(seed, By::hash(element));
            }
            return seed;
        }
    }
    template <class T>
    static bool unstable(const T& value, std::string& field) {
        if constexpr (nullable<T>) {
            return value.has_value() && By::unstable(*value, field);
        } else {
            return std::any_of(value.begin(), value.end(),
                               [&](const auto& element) { return By::unstable(element, field); });
        }
    }
    template <class T>
    static std::string name(std::string_view mark = "") {
        using Element = typename T::value_type;
        if constexpr (nullable<T>) {
            return By::template name<Element>("?");
        } else if constexpr (::hglrt::detail::is_fixed_list<T>::value) {
            return "list<" + By::template name<Element>() + ", " + std::to_string(std::tuple_size_v<T>) + ">" +
                   std::string{mark};
        } else {
            return "list<" + By::template name<Element>() + ">" + std::string{mark};
        }
    }
};

/// A dictionary, its keys by their own type and each value by `By`
/// (TYPE-25.9).
template <class By>
struct entries {
    template <class T>
    static bool same(const T& lhs, const T& rhs) {
        return lhs.size() == rhs.size() && std::all_of(lhs.begin(), lhs.end(), [&](const auto& entry) {
                   const auto found = rhs.find(entry.first);
                   return found != rhs.end() && By::same(entry.second, found->second);
               });
    }
    template <class T>
    static std::size_t hash(const T& value) {
        // As a dictionary's own hash: it does not hang on an order (CTRL-12).
        std::size_t sum = 0;
        for (const auto& entry : value) {
            sum += ::hglrt::detail::mixed(
                ::hglrt::detail::combined(::hglrt::hash_of(entry.first), By::hash(entry.second)));
        }
        return ::hglrt::detail::combined(value.size(), sum);
    }
    template <class T>
    static bool unstable(const T& value, std::string& field) {
        return std::any_of(value.begin(), value.end(), [&](const auto& entry) {
            return ::hglrt::detail::has_unstable_key(entry.first, field) || By::unstable(entry.second, field);
        });
    }
    template <class T>
    static std::string name(std::string_view mark = "") {
        return "dict<" + type_name<typename T::key_type>() + ", " +
               By::template name<typename T::mapped_type>() + ">" + std::string{mark};
    }
};

/// A `result`, each side by its own (TYPE-1, TYPE-25.9).
template <class Value, class Error>
struct outcome {
    template <class T>
    static bool same(const T& lhs, const T& rhs) {
        if (lhs.has_value() != rhs.has_value()) {
            return false;
        }
        return lhs.has_value() ? Value::same(*lhs, *rhs) : Error::same(lhs.error(), rhs.error());
    }
    template <class T>
    static std::size_t hash(const T& value) {
        return value.has_value() ? ::hglrt::detail::combined(1, Value::hash(*value))
                                 : ::hglrt::detail::combined(2, Error::hash(value.error()));
    }
    template <class T>
    static bool unstable(const T& value, std::string& field) {
        return value.has_value() ? Value::unstable(*value, field) : Error::unstable(value.error(), field);
    }
    template <class T>
    static std::string name(std::string_view mark = "") {
        return "result<" + Value::template name<typename T::value_type>() + ", " +
               Error::template name<typename T::error_type>() + ">" + std::string{mark};
    }
};

} // namespace key_by

/// A key's name, hash and text (values.h, value_text.h): its type with the
/// key's parts (TYPE-25.6), the hash of those parts, and the whole value held.
template <class T, class By>
struct value_form<keyed<T, By>> {
    static std::string name() { return By::template name<T>(); }
    static std::size_t hash(const keyed<T, By>& key) { return By::hash(key.value); }
    static std::string text(const keyed<T, By>& key) { return ::hglrt::text_of(key.value); }
};

/// The members of a set, or the entries of a dictionary, as a loop binds them:
/// each with the plain value of its key (TYPE-25.7), by reference. The
/// collection outlives the loop.
template <class C>
class plain_keys {
  public:
    explicit plain_keys(const C& held) : held_(&held) {}

    class iterator {
      public:
        explicit iterator(typename C::const_iterator at) : at_(at) {}

        decltype(auto) operator*() const {
            if constexpr (requires { typename C::mapped_type; }) {
                using Key = plain_key_t<typename C::key_type>;
                return std::pair<const Key&, const typename C::mapped_type&>{plain(at_->first), at_->second};
            } else {
                return plain(*at_);
            }
        }
        iterator& operator++() {
            ++at_;
            return *this;
        }
        friend bool operator==(const iterator& lhs, const iterator& rhs) { return lhs.at_ == rhs.at_; }

      private:
        typename C::const_iterator at_;
    };

    [[nodiscard]] iterator begin() const { return iterator{held_->begin()}; }
    [[nodiscard]] iterator end() const { return iterator{held_->end()}; }

  private:
    const C* held_;
};

} // namespace hglrt

/// TYPE-25: hgraph holds a key with parts as one opaque value, whose equality
/// and hash are the key's, so its sets and dictionaries go by those.
template <class T, class By>
struct std::hash<hglrt::keyed<T, By>> {
    std::size_t operator()(const hglrt::keyed<T, By>& key) const { return ::hglrt::hash_of(key); }
};

template <class T, class By>
struct hgraph::scalar_descriptor<hglrt::keyed<T, By>>
    : hglrt::detail::named_scalar_descriptor<hglrt::keyed<T, By>> {};
