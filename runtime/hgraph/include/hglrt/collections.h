// HGL's composite values beside the list: sets and dictionaries, what a
// struct the compiler writes tells this library, a value of an abstract
// struct, the identity of a key, and the deltas of a set, a dictionary and a
// list as values (TYPE-3 to TYPE-6, TYPE-14, TYPE-16, EXPR-3, ERR-6, CTRL-12;
// core's OPS-2).
//
// An ordinary set and an ordinary dictionary promise no order of iteration
// (CTRL-12), so each is a hash container: `set<K>` is an
// `std::unordered_set`, `dict<K, V>` an `std::unordered_map`, each with this
// library's hash and identity of a key. Two sets are equal where they have the
// same members, and two dictionaries where they have the same keys and each
// value is equal as `==` of its type has it (OPS-2), whatever the order.
//
// A key is told apart from another by `==` of its type (OPS-2), as a set's
// members and a dictionary's keys are: the two zeros are one key, as `==`
// has them, and a key that holds a NaN is equal to no key, itself included
// (NUM-5), so it is found by no read. `key_hash` hashes a key alike for keys
// that are `==`. The pinned text says no more of a key that holds a NaN.
//
// A struct the compiler writes is a plain aggregate of its fields, a parent's
// first, with HGL's equality, `==` of each field (OPS-2). It tells this
// library its fields through `fields<S>::members`, a tuple of pointers to its
// members in order, from which its hash and its identity as a key are made.
// A value of an abstract struct holds any struct that inherits from it
// (TYPE-3); the compiler writes its class over `held_value` and `held_as`.
//
// A key that names its parts, `Option with key {.id}` (TYPE-25), is a type of
// its own, `keyed` (key_parts.h), whose `==` and hash are of those parts.
#pragma once

#include <hglrt/any.h>
#include <hglrt/checked.h>
#include <hglrt/failure.h>
#include <hglrt/value_text.h>
#include <hglrt/values.h>

#include <algorithm>
#include <cmath>
#include <compare>
#include <concepts>
#include <cstddef>
#include <cstdint>
#include <expected>
#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <source_location>
#include <span>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <typeinfo>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

/// Marks a function that gives a reference into what its first argument
/// holds, and never into a key it is given: GCC would otherwise take a key
/// made for the call for what the reference may name (`-Wdangling-reference`).
#if defined(__GNUC__) && !defined(__clang__)
#define HGLRT_NO_DANGLING [[gnu::no_dangling]]
#else
#define HGLRT_NO_DANGLING
#endif

namespace hglrt {

/// What a struct `S` the compiler writes tells the library: `members`, a
/// `std::tuple` of a pointer to each of its members, in the order the struct
/// has them (a parent's fields first). The compiler specializes it for each
/// struct and each struct's delta.
template <class S>
struct fields;

/// A struct the compiler writes, or another type that names its members as one
/// does (`fields`).
template <class S>
concept written_struct = requires { fields<S>::members; };

/// `T?` (TYPE-14): `std::optional<T>`, and `T` itself where it is a nullable
/// already, as the suffix makes no nullable of a nullable.
template <class T>
using nullable_t = std::conditional_t<detail::is_optional<T>::value, T, std::optional<T>>;

/// A value of an abstract struct (TYPE-3): a class the compiler writes, which
/// holds the struct it is through `held_`, a pointer to a `held_value`.
template <class A>
concept abstract_value = requires(const A& value) { value.held_->hash_(); };

namespace detail {

/// Fails with `key.unstable` where an `any` or abstract struct in the key holds an `f64`
/// (TYPE-1), at `where`, the call's own place (ERR-1). `key_hash` checks a key
/// only where the container hashes it, which one with no entry need not do.
template <class K>
void check_stable_key(const K& key, std::source_location where) {
    std::string field;
    if (has_unstable_key(key, field)) {
        fail(codes::key_unstable,
             field.empty() ? "an `any` holding an `f64` cannot be a set element or dictionary key"
                           : field + " holds an `f64` and cannot be part of a key",
             where);
    }
}

} // namespace detail

/// The hash of a key, alike for keys that are `==` (`hash_of`, values.h).
/// A dynamic part holding an `f64` (at any depth) is rejected with `key.unstable`
/// (TYPE-1).
struct key_hash {
    template <class T>
    std::size_t operator()(const T& value) const {
        detail::check_stable_key(value, std::source_location::current());
        return ::hglrt::hash_of(value);
    }
};

/// Whether two keys are one: `==` of their type (OPS-2, NUM-5).
struct key_equal {
    template <class T>
    bool operator()(const T& lhs, const T& rhs) const {
        return lhs == rhs;
    }
};

/// `set<K>` (TYPE-14, TYPE-16): its members, each once, in no order (CTRL-12).
/// Two sets are equal where they have the same members (OPS-2).
template <class K>
struct set : std::unordered_set<K, key_hash, key_equal> {
    using std::unordered_set<K, key_hash, key_equal>::unordered_set;

    friend bool operator==(const set& lhs, const set& rhs) {
        if (lhs.size() != rhs.size()) {
            return false;
        }
        for (const K& member : lhs) {
            if (!rhs.contains(member)) {
                return false;
            }
        }
        return true;
    }
};

/// The delta of a struct (TYPE-16i): a property for each field, which `fields`
/// names, and `removed_`, the names of the fields that lost their value. No
/// field's C++ name ends in `_`, so a field called `removed` is another member.
template <class D>
concept struct_change = requires(const D& change) {
    { change.removed_ } -> std::same_as<const set<str>&>;
};

/// `dict<K, V>` (TYPE-14, TYPE-16): a value for each of its keys, in no order
/// (CTRL-12). Two are equal where they have the same keys and each value is
/// equal, as `==` of `V` has it (OPS-2): one that holds a NaN is not equal to
/// itself.
template <class K, class V>
struct dict : std::unordered_map<K, V, key_hash, key_equal> {
    using std::unordered_map<K, V, key_hash, key_equal>::unordered_map;

    friend bool operator==(const dict& lhs, const dict& rhs) {
        if (lhs.size() != rhs.size()) {
            return false;
        }
        for (const auto& [key, value] : lhs) {
            const auto found = rhs.find(key);
            if (found == rhs.end() || !(value == found->second)) {
                return false;
            }
        }
        return true;
    }
};

/// The dictionary `[key: value, ...]` (EXPR-9, TYPE-1, ERR-1) of `entries`,
/// each in the order written: where a key is written again, the value written
/// last is the one held.
template <class K, class V>
dict<K, V> dict_of(std::initializer_list<std::pair<K, V>> entries,
                   std::source_location where = std::source_location::current()) {
    dict<K, V> made;
    made.reserve(entries.size());
    for (const auto& [key, value] : entries) {
        detail::check_stable_key(key, where);
        made.insert_or_assign(key, value);
    }
    return made;
}

namespace detail {
/// Fails a strict read of a dictionary that has no member of the key read,
/// with the code `value.missing_key` (ERR-6).
[[noreturn]] void missing_key(std::source_location where);
} // namespace detail

/// `book[key]` read (ERR-6, EXPR-7, TYPE-1, ERR-1): "Ordinary/atomic
/// dictionary brackets and `at` are strict point-in-time reads; absence
/// fails", with `value.missing_key`. An unstable key fails with `key.unstable`
/// before lookup, even when the dictionary is empty.
template <class K, class V>
HGLRT_NO_DANGLING const V& entry_at(const dict<K, V>& book, const std::type_identity_t<K>& key,
                                    std::source_location where = std::source_location::current()) {
    detail::check_stable_key(key, where);
    const auto found = book.find(key);
    if (found == book.end()) {
        detail::missing_key(where);
    }
    return found->second;
}

/// `book[key]` as a place that a compound assignment reads first, or that is
/// part of a larger place (EXPR-3, TYPE-1, ERR-1): the key must be stable and
/// present.
template <class K, class V>
HGLRT_NO_DANGLING V& entry_at(dict<K, V>& book, const std::type_identity_t<K>& key,
                              std::source_location where = std::source_location::current()) {
    detail::check_stable_key(key, where);
    const auto found = book.find(key);
    if (found == book.end()) {
        detail::missing_key(where);
    }
    return found->second;
}

/// `book[key]` as the place an assignment writes whole (EXPR-3, TYPE-1,
/// ERR-1): "A key the dictionary has not is added". The key is added, or its
/// value replaced, where the value is assigned, and not before: naming the
/// place changes nothing, so a value that fails leaves the dictionary as it
/// was. It holds its dictionary by reference, its key as a value of its own,
/// and the caller's source location, and lives only in the statement that
/// assigns it.
template <class K, class V>
class entry_place {
  public:
    entry_place(dict<K, V>& book, K key, std::source_location where = std::source_location::current())
        : book_(book), key_(std::move(key)), where_(where) {}

    /// Gives the key `value`, adding the key where the dictionary has not.
    entry_place& operator=(V value) {
        detail::check_stable_key(key_, where_);
        book_.insert_or_assign(key_, std::move(value));
        return *this;
    }

  private:
    dict<K, V>& book_;
    K key_;
    std::source_location where_;
};

/// The place `book[key]` an assignment writes whole (`entry_place`).
template <class K, class V>
entry_place<K, V> entry(dict<K, V>& book, const std::type_identity_t<K>& key,
                        std::source_location where = std::source_location::current()) {
    return {book, key, where};
}

/// `get<K, T>(store: dict<K, T>, key: K) -> T?` (core's capabilities.hgl,
/// ERR-6, IDX-4, TYPE-1, ERR-1): the value the dictionary has for the key, or
/// null where it has none. An unstable key fails with `key.unstable` before
/// lookup, even when the dictionary is empty. A `T` that is a nullable already
/// gives itself: `T?` of an `i64?` is an `i64?` (TYPE-14), and a null held is
/// null. A nullable's delta is no nullable (TYPE-16, `nullable_delta`): one
/// held, a published null among them, is no null.
template <class K, class T>
nullable_t<T> get_dict_K__T__K(const dict<K, T>& store, const std::type_identity_t<K>& key,
                               std::source_location where = std::source_location::current()) {
    detail::check_stable_key(key, where);
    const auto found = store.find(key);
    if (found == store.end()) {
        return std::nullopt;
    }
    return found->second;
}

/// The ERR-6 and IDX-4 result of a dictionary read. An unstable key raises
/// `key.unstable` before lookup, even when the dictionary is empty (TYPE-1,
/// ERR-1); an absent stable key returns `err(value.missing_key)`, while a held
/// nullable value, including null, is an ordinary success.
template <class K, class T>
result<T> get_dict_result(const dict<K, T>& store, const std::type_identity_t<K>& key,
                          std::source_location where = std::source_location::current()) {
    detail::check_stable_key(key, where);
    const auto found = store.find(key);
    if (found == store.end()) {
        return std::unexpected(make_error("the dictionary has no value for the key",
                                          std::string{codes::missing_key}));
    }
    return result<T>{std::in_place, found->second};
}

/// `delta<set<K>>` (TYPE-16): "with the properties `added` and `removed`, each
/// a `set<K>`".
template <class K>
struct set_delta {
    /// The set's delta's set.
    using set_type = set<K>;
    set<K> added{};
    set<K> removed{};

    friend bool operator==(const set_delta&, const set_delta&) = default;
};

/// `delta<dict<K, V>>` (TYPE-16): "with the properties `updated`, a
/// `dict<K, delta<V>>` of each key added or changed with its delta, and
/// `removed`, a `set<K>`". `D`, a value's delta, is `delta_t<V>` but for a
/// value that is an atomic or holds one, as a list's delta has it
/// (`list_delta`): the compiler writes `D` for those.
template <class K, class V, class D = delta_t<V>>
struct dict_delta {
    /// The dictionary it is the delta of.
    using dict_type = dict<K, V>;
    /// A value's delta.
    using member_delta = D;
    dict<K, D> updated{};
    set<K> removed{};

    friend bool operator==(const dict_delta&, const dict_delta&) = default;
};

template <class K>
struct delta_of<set<K>> {
    using type = set_delta<K>;
};

template <class K, class V>
struct delta_of<dict<K, V>> {
    using type = dict_delta<K, V>;
};

template <class K>
struct fields<set_delta<K>> {
    static constexpr auto members = std::tuple{&set_delta<K>::added, &set_delta<K>::removed};
};

template <class K, class V, class D>
struct fields<dict_delta<K, V, D>> {
    static constexpr auto members = std::tuple{&dict_delta<K, V, D>::updated, &dict_delta<K, V, D>::removed};
};

/// `change.updated` of a list's delta (TYPE-16): "a `dict<i64, delta<V>>` of
/// each changed position with its delta".
template <class L, class D>
dict<i64, D> updated_of(const list_delta<L, D>& change) {
    return {change.updated.begin(), change.updated.end()};
}

/// `change.removed` of a list's delta (TYPE-16): "a `set<i64>` of the
/// positions that lost their value".
template <class L, class D>
set<i64> removed_of(const list_delta<L, D>& change) {
    return {change.removed.begin(), change.removed.end()};
}

/// `change.removed` of a tuple's delta (TYPE-16c), as of a list's.
template <class T, class... D>
set<i64> removed_of(const tuple_delta<T, D...>& change) {
    return {change.removed.begin(), change.removed.end()};
}

/// `delta<tuple<A, B>>(updated: ..., removed: ...)`, `C` its type (TYPE-16d).
template <class C>
C tuple_delta_of(typename C::updated_type updated, const set<i64>& removed) {
    return C{std::move(updated), {removed.begin(), removed.end()}};
}

/// `delta<list<V>>(updated: ..., removed: ..., size_modified: ...)`, the
/// list's type `L` and a position's delta `D` (TYPE-16, `list_delta`): a
/// property left out is empty, or null for `size_modified`.
template <class L, class D = delta_t<typename L::value_type>>
list_delta<L, D> list_delta_of(const dict<i64, D>& updated, const set<i64>& removed,
                               std::optional<i64> size_modified) {
    list_delta<L, D> made;
    made.updated.insert(updated.begin(), updated.end());
    made.removed.insert(removed.begin(), removed.end());
    made.size_modified = size_modified;
    return made;
}

namespace detail {
/// Fails where `removed` holds a position that a tuple of `positions` does not
/// have (TYPE-16i, `value.index_out_of_range`).
void no_strangers(const std::set<i64>& removed, std::size_t positions, std::source_location where);

/// The first invalid removal, or nullptr where all removals name known parts (TYPE-16i).
const i64* first_stranger(const std::set<i64>& removed, std::size_t positions);
} // namespace detail

/// The order of two values of the struct `S`, each held by a value of one
/// abstract struct (core's OPS-14). Defined in parent_order.h.
template <class S>
std::partial_ordering held_order(const S& lhs, const S& rhs);

/// The part of a value of an abstract struct (TYPE-3) that every one has,
/// whatever struct it holds: HGL's `==` of two, their order (core's
/// OPS-14), and a hash alike where `==` holds. Its names, and those of `held_as`, end with
/// `_`, which no name of a field the compiler writes does: the class of the
/// abstract struct gives each field a function of the field's name.
struct held_value {
    held_value() = default;
    held_value(const held_value&) = delete;
    held_value& operator=(const held_value&) = delete;
    virtual ~held_value() = default;

    /// `==` (OPS-2): "Two structs are equal when they are of one struct with
    /// the same generic arguments ... and each field is equal".
    [[nodiscard]] virtual bool equal_(const held_value& other) const = 0;
    /// `<=>` (OPS-14): `unordered` where the two hold different structs, or
    /// one generic struct with different arguments; otherwise `held_order`.
    [[nodiscard]] virtual std::partial_ordering order_(const held_value& other) const = 0;
    /// The hash of the struct held, alike where `equal_` holds.
    [[nodiscard]] virtual std::size_t hash_() const = 0;
    /// A copy of the struct held, which no other value shares. The compiler's
    /// `as_<S>` gives it.
    [[nodiscard]] virtual std::shared_ptr<held_value> copy_() const = 0;
    /// True when the concrete struct held contains an `f64` at any depth (TYPE-1).
    [[nodiscard]] virtual bool holds_f64_() const = 0;
    /// True when the concrete struct or its dynamic parts hold an `f64` (TYPE-1).
    [[nodiscard]] virtual bool has_unstable_key_(std::string& field) const = 0;
    /// The held concrete struct as the language writes it (TYPE-3, TST-4).
    [[nodiscard]] virtual std::string text_() const = 0;
    /// True where the struct held inherits from the abstract struct `wanted`
    /// (EXPR-34, condition 1). `made`, where given, is a `std::optional` of
    /// that struct, and then holds the struct held as one.
    [[nodiscard]] virtual bool parent_(const std::type_info& wanted, void* made) const = 0;
};

/// The struct `S` held where a value of the abstract struct whose
/// `Interface` this is, a `held_value`, is expected. The compiler's class
/// of the abstract struct derives from it to read each field it has.
template <class Interface, class S>
struct held_as : Interface {
    explicit held_as(S held) : held_(std::move(held)) {}

    /// The struct held.
    S held_;

    [[nodiscard]] bool equal_(const held_value& other) const final {
        const auto* of = dynamic_cast<const held_as*>(&other);
        return of != nullptr && held_ == of->held_;
    }
    [[nodiscard]] std::partial_ordering order_(const held_value& other) const final {
        const auto* of = dynamic_cast<const held_as*>(&other);
        return of == nullptr ? std::partial_ordering::unordered : ::hglrt::held_order(held_, of->held_);
    }
    [[nodiscard]] std::size_t hash_() const final {
        return detail::combined(typeid(S).hash_code(), ::hglrt::hash_of(held_));
    }
    [[nodiscard]] bool holds_f64_() const final { return detail::value_holds_f64(held_); }
    [[nodiscard]] bool has_unstable_key_(std::string& field) const final {
        if constexpr (detail::type_holds_f64<S>::value) {
            if constexpr (requires { type_named<S>::name; }) {
                const auto name = type_name<S>();
                field = "`" + name + "`";
                if constexpr (requires { fields<S>::members; type_named<S>::fields; }) {
                    std::size_t index = 0;
                    const auto find_field = [&](const auto member) {
                        if constexpr (detail::type_holds_f64<std::remove_cvref_t<decltype(held_.*member)>>::value) {
                            field += ", `" + name + "." + std::string{type_named<S>::fields[index]} + "`";
                            return true;
                        }
                        ++index;
                        return false;
                    };
                    std::apply([&](const auto... member) { return (find_field(member) || ...); },
                               fields<S>::members);
                }
            } else {
                field = "the concrete struct";
            }
            return true;
        }
        return detail::has_unstable_key(held_, field);
    }
    [[nodiscard]] std::string text_() const final {
        if constexpr (detail::can_text<S>::value) {
            return ::hglrt::text_of(held_);
        } else {
            return detail::without_text("a value");
        }
    }
    [[nodiscard]] bool parent_(const std::type_info& wanted, void* made) const final {
        const auto as = [&]<class P>(std::type_identity<P>) {
            if (typeid(P) != wanted) {
                return false;
            }
            if (made != nullptr) {
                static_cast<std::optional<P>*>(made)->emplace(held_);
            }
            return true;
        };
        return [&]<class... P>(std::type_identity<std::tuple<P...>>) {
            return (as(std::type_identity<P>{}) || ...);
        }(std::type_identity<typename parents<S>::type>{});
    }
};

/// The pointer of a value of an abstract struct (TYPE-3) to the struct it
/// holds, which a copy shares. The copy that `constant_value` keeps is of its
/// own instead, so that each `bytes` in it is put into one block (TYPE-24).
template <class Interface>
struct shared_held : std::shared_ptr<const Interface> {
    using pointer = std::shared_ptr<const Interface>;
    using pointer::pointer;
    shared_held() = default;
    shared_held(const shared_held& other)
        : pointer(other != nullptr && detail::constant_kept()
                      ? std::static_pointer_cast<const Interface>(other->copy_())
                      : static_cast<const pointer&>(other)) {}
    shared_held(shared_held&&) noexcept = default;
    shared_held& operator=(const shared_held& other) {
        if (other != nullptr && detail::constant_kept()) {
            *this = shared_held{other};
        } else {
            pointer::operator=(other);
        }
        return *this;
    }
    shared_held& operator=(shared_held&&) noexcept = default;
    ~shared_held() = default;
};

/// What `held`, the pointer of a value of an abstract struct, points to, as
/// one place that a field assigned writes (EXPR-3, FN-15): a value shares what
/// it holds with its copies, so where another shares it the value takes a copy
/// of its own first, and the change is to that value alone. What `held` points
/// to is never made `const`, so it may be changed through this.
template <class Interface>
Interface& owned(std::shared_ptr<const Interface>& held) {
    if (held.use_count() != 1) {
        held = std::static_pointer_cast<const Interface>(held->copy_());
    }
    // `const_cast`: the pointer is to `const` for the values that share it.
    return const_cast<Interface&>(*held);
}

/// `convert<list<B>>(values)` (core's OPS-6): the list of the abstract struct
/// `B` that holds the same elements.
template <class B, class A>
list<B> parent_list(const std::vector<A>& values) {
    list<B> made;
    made.reserve(values.size());
    for (const A& value : values) {
        made.push_back(B(value));
    }
    return made;
}

/// `Kind(value)` (TYPE-7): the member of the enum `E` whose number, or whose
/// name, is `value`, from `members`, each a member with its number or name. A
/// value that is none fails with `enum.no_member` where it is evaluated.
template <class E, class Value>
E enum_member(const Value& value, std::initializer_list<std::pair<Value, E>> members,
              std::source_location where = std::source_location::current()) {
    for (const auto& [named, member] : members) {
        if (named == value) {
            return member;
        }
    }
    if constexpr (std::is_same_v<Value, i64>) {
        fail(codes::enum_no_member, "no member of the enum is numbered " + std::to_string(value), where);
    } else {
        fail(codes::enum_no_member, "no member of the enum is named \"" + std::string{value} + "\"",
             where);
    }
}

namespace detail {
template <class T>
struct is_set : std::false_type {};
template <class K>
struct is_set<set<K>> : std::true_type {};

template <class T>
struct is_dict : std::false_type {};
template <class K, class V>
struct is_dict<dict<K, V>> : std::true_type {};

/// `hash` mixed so that a sum of several, which does not hang on their
/// order, keeps their bits apart (splitmix64's finalizer).
inline std::size_t mixed(std::uint64_t hash) {
    hash = (hash ^ (hash >> 30U)) * 0xbf58476d1ce4e5b9ULL;
    hash = (hash ^ (hash >> 27U)) * 0x94d049bb133111ebULL;
    return static_cast<std::size_t>(hash ^ (hash >> 31U));
}

/// The hash of a `written_struct` through `fields<T>::members`, in order, and
/// of what a struct's delta removes, which `members` leaves out.
template <written_struct T>
std::size_t fields_hash(const T& value) {
    std::size_t seed = std::tuple_size_v<std::remove_cvref_t<decltype(fields<T>::members)>>;
    std::apply(
        [&](const auto... member) { ((seed = detail::combined(seed, ::hglrt::hash_of(value.*member))), ...); },
        fields<T>::members);
    if constexpr (struct_change<T>) {
        seed = detail::combined(seed, ::hglrt::hash_of(value.removed_));
    }
    return seed;
}

/// The members of `members` as the language writes each, in the order of
/// their text: a set promises no order, and a failure says the same thing
/// each time.
template <class Members, class Text>
std::string sorted_text(const Members& members, Text text) {
    std::vector<std::string> parts;
    for (const auto& member : members) {
        parts.push_back(text(member));
    }
    std::ranges::sort(parts);
    std::string joined;
    for (const std::string& part : parts) {
        joined += (joined.empty() ? "" : ", ") + part;
    }
    return "[" + joined + "]";
}

/// A set's members as the language writes them.
template <class K>
std::string set_text(const set<K>& members) {
    return sorted_text(members, [](const K& member) { return hglrt::text_of(member); });
}

/// Fails with `value.no_field` where `removed`, of a struct's delta that is
/// published, names what is none of the struct's `fields` (TYPE-16i).
void no_strangers(const set<str>& removed, std::span<const std::string_view> fields, std::source_location where);

/// The first invalid removal, or nullptr where all removals name known parts (TYPE-16i).
const str* first_stranger(const set<str>& removed, std::span<const std::string_view> fields);

/// A dictionary's entries as the language writes them.
template <class K, class V>
std::string dict_text(const dict<K, V>& entries) {
    return sorted_text(entries, [](const auto& entry) {
        return hglrt::text_of(entry.first) + ": " + hglrt::text_of(entry.second);
    });
}
} // namespace detail

/// A set's name, hash and text (values.h, value_text.h): `set<i64>`, `[1, 2]`.
template <class K>
struct value_form<set<K>> {
    static std::string name() { return "set<" + type_name<K>() + ">"; }
    static std::size_t hash(const set<K>& value) {
        std::size_t sum = 0;
        for (const K& member : value) {
            sum += detail::mixed(::hglrt::hash_of(member));
        }
        return detail::combined(value.size(), sum);
    }
    static std::string text(const set<K>& value) { return detail::set_text(value); }
};

/// A dictionary's: `dict<str, i64>`, `["a": 1]`.
template <class K, class V>
struct value_form<dict<K, V>> {
    static std::string name() { return "dict<" + type_name<K>() + ", " + type_name<V>() + ">"; }
    static std::size_t hash(const dict<K, V>& value) {
        std::size_t sum = 0;
        for (const auto& [key, held] : value) {
            sum += detail::mixed(detail::combined(::hglrt::hash_of(key), ::hglrt::hash_of(held)));
        }
        return detail::combined(value.size(), sum);
    }
    static std::string text(const dict<K, V>& value) { return detail::dict_text(value); }
};

/// A set's delta's: `delta<set<i64>>`, by its properties.
template <class K>
struct value_form<set_delta<K>> {
    static std::string name() { return "delta<" + type_name<set<K>>() + ">"; }
    static std::size_t hash(const set_delta<K>& value) { return detail::fields_hash(value); }
    static std::string text(const set_delta<K>& value) {
        return name() + "(added: " + detail::set_text(value.added) +
               ", removed: " + detail::set_text(value.removed) + ")";
    }
};

/// A dictionary's delta's: `delta<dict<str, i64>>`, by its properties. Its
/// value is named by its delta, so that an atomic value keeps its name
/// (`delta<dict<str, atomic<list<i64>?>>>`, TYPE-16).
template <class K, class V, class D>
struct value_form<dict_delta<K, V, D>> {
    static std::string name() {
        return "delta<dict<" + type_name<K>() + ", " + detail::member_name<V, D>() + ">>";
    }
    static std::size_t hash(const dict_delta<K, V, D>& value) { return detail::fields_hash(value); }
    static std::string text(const dict_delta<K, V, D>& value) {
        return name() + "(updated: " + detail::dict_text(value.updated) +
               ", removed: " + detail::set_text(value.removed) + ")";
    }
};

/// A struct's or abstract struct's hash (`fields`, `held_value`), and the name
/// and text of a struct and its delta (`type_named`, TYPE-5, TYPE-16):
/// `Quote(bid: 1, ask: 2)`, and `delta<Quote>(bid: 1)`, a property that is
/// null left out ("A property left out is ... null for a struct's field").
template <class T>
    requires(written_struct<T> || abstract_value<T> || requires { type_named<T>::name; })
struct value_form<T> {
    static std::string name()
        requires requires { type_named<T>::name; }
    {
        if constexpr (requires { type_named<T>::name(); }) {
            return type_named<T>::name();
        } else {
            return std::string{type_named<T>::name};
        }
    }

    static std::size_t hash(const T& value)
        requires(written_struct<T> || abstract_value<T>)
    {
        if constexpr (written_struct<T>) {
            return detail::fields_hash(value);
        } else {
            return value.held_ ? value.held_->hash_() : 0;
        }
    }

    static std::string text(const T& value)
        requires abstract_value<T>
    {
        if (value.held_) {
            return value.held_->text_();
        }
        if constexpr (detail::has_hgl_name<T>::value) {
            return detail::without_text("a value of " + name());
        } else {
            return detail::without_text("a value");
        }
    }

    static std::string text(const T& value)
        requires requires {
            type_named<T>::name;
            type_named<T>::fields;
            type_named<T>::delta;
            fields<T>::members;
        }
    {
        const auto field_text = [](const auto& item) -> std::string {
            using V = std::remove_cvref_t<decltype(item)>;
            if constexpr (detail::can_text<V>::value) {
                return hglrt::text_of(item);
            } else {
                return detail::without_text("a value");
            }
        };
        std::string parts;
        const auto& members = fields<T>::members;
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (
                [&] {
                    const auto& field = value.*std::get<I>(members);
                    if constexpr (type_named<T>::delta) {
                        if (!field.has_value()) {
                            return;
                        }
                        parts += (parts.empty() ? "" : ", ") + std::string{type_named<T>::fields[I]} + ": " +
                                 field_text(*field);
                    } else {
                        parts += (parts.empty() ? "" : ", ") + std::string{type_named<T>::fields[I]} + ": " +
                                 field_text(field);
                    }
                }(),
                ...);
        }(std::make_index_sequence<std::tuple_size_v<std::remove_cvref_t<decltype(members)>>>{});
        if constexpr (struct_change<T>) {
            if (!value.removed_.empty()) {
                parts += (parts.empty() ? "" : ", ") + std::string{"removed: "} + detail::set_text(value.removed_);
            }
        }
        if constexpr (detail::has_hgl_name<T>::value) {
            return name() + "(" + parts + ")";
        } else {
            return detail::without_text("a value");
        }
    }
};

namespace detail {
/// Whether two sets, or two dictionaries, have the same members by `same`,
/// an equivalence. `find` misses a key that holds a NaN, which equals no
/// other, itself among them, so one set may hold several that match: those
/// are counted on each side.
template <class Members, class Same>
bool same_members(const Members& lhs, const Members& rhs, Same same) {
    return lhs.size() == rhs.size() && std::ranges::all_of(lhs, [&](const auto& member) {
               const auto found = [&] {
                   if constexpr (is_dict<Members>::value) {
                       return rhs.find(member.first);
                   } else {
                       return rhs.find(member);
                   }
               }();
               if (found != rhs.end()) {
                   return same(member, *found);
               }
               const auto matches = [&](const auto& other) { return same(member, other); };
               return std::ranges::count_if(lhs, matches) == std::ranges::count_if(rhs, matches);
           });
}
} // namespace detail

/// FN-3, ERR-4: true where two configurations cannot be told apart, at any
/// depth. HGL's `==` leaves out an error's context and place and the sign of
/// a zero, which a node given one configuration for the other would show. Any
/// two NaNs match, though `==` has them differ. The compiler asks it of no type that can hold an `any` or an abstract struct.
template <class T>
bool same_identity(const T& lhs, const T& rhs) {
    static_assert(!std::is_same_v<T, any> && !abstract_value<T>, "the held type is not known");
    if constexpr (std::is_same_v<T, error>) {
        const auto same_site = [](const std::source_location& a, const std::source_location& b) {
            return a.line() == b.line() && a.column() == b.column() &&
                   std::string_view{a.file_name()} == b.file_name();
        };
        const auto& a = lhs.context;
        const auto& b = rhs.context;
        return lhs == rhs && a.has_value() == b.has_value() &&
               (!a || (a->node == b->node && a->phase == b->phase && a->evaluation_time == b->evaluation_time)) &&
               same_site(lhs.place.where, rhs.place.where) &&
               same_site(lhs.place.expectation, rhs.place.expectation);
    } else if constexpr (is_keyed<T>::value) {
        // TYPE-25.2: `==` of a key leaves out what it does not go by.
        return ::hglrt::same_identity(lhs.value, rhs.value);
    } else if constexpr (std::is_same_v<T, f64>) {
        return lhs == rhs ? std::signbit(lhs) == std::signbit(rhs) : lhs != lhs && rhs != rhs;
    } else if constexpr (detail::is_tuple<T>::value) {
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return (::hglrt::same_identity(std::get<I>(lhs), std::get<I>(rhs)) && ...);
        }(std::make_index_sequence<std::tuple_size_v<T>>{});
    } else if constexpr (detail::is_optional<T>::value || detail::is_recursive<T>::value) {
        return lhs.has_value() == rhs.has_value() &&
               (!lhs.has_value() || ::hglrt::same_identity(*lhs, *rhs));
    } else if constexpr (detail::is_list<T>::value || detail::is_fixed_list<T>::value) {
        // The element type is named for `std::vector<bool>`, as in `hash_of`.
        return std::equal(lhs.begin(), lhs.end(), rhs.begin(), rhs.end(),
                          [](const typename T::value_type& a, const typename T::value_type& b) {
                              return ::hglrt::same_identity(a, b);
                          });
    } else if constexpr (detail::is_set<T>::value) {
        return detail::same_members(lhs, rhs, [](const auto& a, const auto& b) {
            return ::hglrt::same_identity(a, b);
        });
    } else if constexpr (detail::is_dict<T>::value) {
        return detail::same_members(lhs, rhs, [](const auto& a, const auto& b) {
            return ::hglrt::same_identity(a.first, b.first) && ::hglrt::same_identity(a.second, b.second);
        });
    } else if constexpr (detail::is_nullable_delta<T>::value) {
        return ::hglrt::same_identity(lhs.value, rhs.value);
    } else if constexpr (detail::is_list_delta<T>::value) {
        return lhs.removed == rhs.removed && lhs.size_modified == rhs.size_modified &&
               std::equal(lhs.updated.begin(), lhs.updated.end(), rhs.updated.begin(), rhs.updated.end(),
                          [](const auto& a, const auto& b) {
                              return a.first == b.first && ::hglrt::same_identity(a.second, b.second);
                          });
    } else if constexpr (detail::is_tuple_delta<T>::value) {
        return lhs.removed == rhs.removed && ::hglrt::same_identity(lhs.updated, rhs.updated);
    } else if constexpr (detail::is_expected<T>::value) {
        // A result (ERR-2), whose success may hold nothing.
        if (lhs.has_value() != rhs.has_value()) {
            return false;
        }
        if (!lhs.has_value()) {
            return ::hglrt::same_identity(lhs.error(), rhs.error());
        }
        if constexpr (std::is_void_v<typename T::value_type>) {
            return true;
        } else {
            return ::hglrt::same_identity(*lhs, *rhs);
        }
    } else if constexpr (written_struct<T>) {
        if constexpr (struct_change<T>) {
            if (!(lhs.removed_ == rhs.removed_)) {
                return false;
            }
        }
        return std::apply(
            [&](const auto... member) { return (::hglrt::same_identity(lhs.*member, rhs.*member) && ...); },
            fields<T>::members);
    } else {
        return lhs == rhs;
    }
}

/// The comparison of `identified`: by `same_identity`.
struct by_identity {
    static constexpr std::string_view prefix = "hgl.identified.";

    template <class T>
    static bool same(const T& lhs, const T& rhs) {
        return ::hglrt::same_identity(lhs, rhs);
    }
};

/// `configured` of a value that holds an `error` at any depth (FN-1): hgraph
/// shares a node between two calls only where their configurations are the
/// same by `same_identity`. The value's own `==` stays HGL's (ERR-4).
template <class T>
using identified = configured<T, by_identity>;

} // namespace hglrt

template <class K>
struct std::hash<hglrt::set<K>> {
    std::size_t operator()(const hglrt::set<K>& value) const { return ::hglrt::hash_of(value); }
};

template <class K, class V>
struct std::hash<hglrt::dict<K, V>> {
    std::size_t operator()(const hglrt::dict<K, V>& value) const { return ::hglrt::hash_of(value); }
};

/// A set and a dictionary that an atomic holds, `atomic<set<str>>`, are each
/// registered with hgraph as an atomic (TYPE-9), as a list is (values.h).
template <class K>
struct hgraph::scalar_descriptor<hglrt::set<K>>
    : hglrt::detail::named_scalar_descriptor<hglrt::set<K>> {};

template <class K, class V>
struct hgraph::scalar_descriptor<hglrt::dict<K, V>>
    : hglrt::detail::named_scalar_descriptor<hglrt::dict<K, V>> {};

/// TYPE-3, TYPE-9: the abstract class is the C++ interface to the nominal
/// bundle. HGraph owns the active leaf, including in a bundle field.
template <hglrt::abstract_value A>
struct hgraph::scalar_descriptor<A> : hgraph::value_schema_descriptor<A> {};

template <class K>
struct std::hash<hglrt::set_delta<K>> {
    std::size_t operator()(const hglrt::set_delta<K>& value) const { return ::hglrt::hash_of(value); }
};

template <class K, class V, class D>
struct std::hash<hglrt::dict_delta<K, V, D>> {
    std::size_t operator()(const hglrt::dict_delta<K, V, D>& value) const { return ::hglrt::hash_of(value); }
};

/// TYPE-16b: each of these delta values occupies one whole-value endpoint.
template <class K>
struct hgraph::scalar_descriptor<hglrt::set_delta<K>>
    : hglrt::detail::named_scalar_descriptor<hglrt::set_delta<K>> {};

template <class K, class V, class D>
struct hgraph::scalar_descriptor<hglrt::dict_delta<K, V, D>>
    : hglrt::detail::named_scalar_descriptor<hglrt::dict_delta<K, V, D>> {};

template <hglrt::struct_change D>
struct hgraph::scalar_descriptor<D>
    : hglrt::detail::named_scalar_descriptor<D> {};
