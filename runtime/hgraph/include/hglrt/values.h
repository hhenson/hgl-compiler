// HGL's values as the C++ the target writes, and as hgraph holds them.
//
// A scalar of HGL is hgraph's own type (TYPE-1, TYPE-2): the aliases below
// name them as HGL does. `bytes` is this library's own (bytes.h). A list is `hglrt::list<T>`, which is a
// `std::vector<T>` that hgraph can hash, and a tuple is a `std::tuple`.
// hgraph holds a list as one opaque value (an atomic): it stores, copies
// and compares it and never looks inside. The SDK needs a scalar hash
// for registration. FN-3 call identity uses the complete typed value
// separately (calls.h).

// An enum is a C++ enumeration of its members (TYPE-7), and names itself
// through `hgl_enum`, which the compiler writes beside it (`EnumNames`): the
// library names it, prints its members and registers it with hgraph, an
// atomic, through that alone.
//
// What a temporal value publishes in one cycle, its `delta<T>` (TYPE-16), is
// an ordinary value too: `delta_t<T>`. It is T itself for a scalar,
// `tuple_delta` for a tuple with positions, `nullable_delta` for a nullable
// and `list_delta` for a list. A set's, a dictionary's and a struct's are the collections' and the
// structs' work (docs/hgraph-target.md, "Not decided here").
#pragma once

#include <hglrt/bytes.h>

#include <hgraph/types/metadata/type_registry.h>
#include <hgraph/types/primitive_types.h>
#include <hgraph/types/static_schema.h>
#include <hgraph/types/temporal.h>
#include <hgraph/util/date_time.h>

#include <algorithm>
#include <array>
#include <concepts>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <limits>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <typeinfo>
#include <utility>
#include <vector>

namespace hglrt {

class any;

/// `i64` (TYPE-1): a signed 64-bit integer.
using i64 = hgraph::Int;
/// `f64` (TYPE-1): an IEEE 754 binary64 number.
using f64 = hgraph::Float;
/// `str` (TYPE-1): UTF-8 text.
using str = hgraph::Str;
/// `date` (TYPE-2): a Gregorian date of the years 1 to 9999.
using date = hgraph::Date;
/// `time` (TYPE-2): a time of day, in microseconds from midnight.
using time = hgraph::Time;
/// `datetime` (TYPE-2): an instant, in microseconds from the epoch in UTC.
using datetime = hgraph::DateTime;
/// `duration` (TYPE-2): a signed count of microseconds.
using duration = hgraph::TimeDelta;
/// `civil_datetime` (TYPE-2): a local date and time, in no zone.
using civil_datetime = hgraph::CivilDateTime;
/// `zoned_datetime` (TYPE-2): an instant, the zone it is resolved in, and
/// that zone's offset at it.
using zoned_datetime = hgraph::ZonedDateTime;
/// `timezone` (TYPE-2): a named zone, hgraph's `ZoneId`.
using timezone = hgraph::ZoneId;
/// `zoned_time` (TYPE-2): a time of day in a named zone, hgraph's
/// `ZonedTime`.
using zoned_time = hgraph::ZonedTime;
/// `tenor` (TYPE-17): a count of months and a count of days, or a count of
/// business days, hgraph's `Tenor` (tenors.h).
using tenor = hgraph::Tenor;

/// `Type` (TYPE-18): its compiled identity and diagnostic spelling.
/// Equality and hashing use identity; names in separate modules may
/// have the same spelling without naming the same type.
struct type_value {
    str identity;
    str spelling;

    friend bool operator==(const type_value& lhs, const type_value& rhs) {
        return lhs.identity == rhs.identity;
    }
};

/// Structural non-type template argument carrying a compiled `Type` identity
/// and its canonical diagnostic spelling for generic structs parameterized by
/// `const Kind: Type` (TYPE-18, GEN-13, FMT-5).
/// A `str` or `duration` value argument is carried the same way: its
/// identity is the value's key, its spelling the text FMT-5 gives. A `str`'s key and
/// text carry the compiler's Rust `Debug` escapes, not HGL's literal writer
/// (#1667).
template <std::size_t N, std::size_t M = N>
struct type_tag {
    char identity[N]{};
    char spelling[M]{};

    constexpr type_tag(const char (&text)[N]) noexcept
        requires(N == M)
    {
        for (std::size_t index = 0; index < N; ++index) {
            identity[index] = text[index];
            spelling[index] = text[index];
        }
    }

    constexpr type_tag(const char (&id)[N], const char (&display)[M]) noexcept {
        for (std::size_t index = 0; index < N; ++index) {
            identity[index] = id[index];
        }
        for (std::size_t index = 0; index < M; ++index) {
            spelling[index] = display[index];
        }
    }

    friend constexpr bool operator==(const type_tag&, const type_tag&) = default;
};

template <std::size_t N>
type_tag(const char (&)[N]) -> type_tag<N, N>;

template <std::size_t N, std::size_t M>
type_tag(const char (&)[N], const char (&)[M]) -> type_tag<N, M>;

/// `list<T>` (TYPE-4): a `std::vector<T>` with a hash, so that hgraph can
/// hold it as configuration (see the head of this file). It is a vector in
/// every other way, and a function that takes a `std::vector<T>` takes it.
template <class T>
struct list : std::vector<T> {
    using std::vector<T>::vector;
};

/// What names an enum of HGL (TYPE-7): its type, by its name qualified with
/// its module's path as a test's is (TST-15), `demo.trade::Side` or
/// `core::CmpResult`; and each member, its value and its name, in the order
/// declared. An enum `E` gives it through a function `hgl_enum(E)`, which
/// takes any value of `E` and is found by argument-dependent lookup: the
/// compiler writes one beside each enum of a program, in its namespace,
///
///     constexpr ::hglrt::EnumNames<Side, 2> hgl_enum(Side) noexcept {
///         return {"demo.trade::Side", {{Side::buy, "buy"}, {Side::sell, "sell"}}};
///     }
///
/// and it is all an enum needs to be a value of the library: its HGL name
/// (`type_name`), its text (TYPE-7: "`Type.member` names one", `value_text.h`'s
/// `text_of`), and its schema, with which hgraph holds it, a list of it and a
/// recording of it.
template <class E, std::size_t N>
struct EnumNames {
    /// The enum's name, qualified with its module's path.
    std::string_view type;
    /// Each member and its name, as HGL writes it.
    std::pair<E, std::string_view> members[N];
    /// Member numbers in declaration order. The runtime's enums use
    /// ordinary numbering from zero. Generated enums can write other numbers.
    std::array<i64, N> numbers = [] {
        std::array<i64, N> ordinals{};
        for (std::size_t index = 0; index < N; ++index) {
            ordinals[index] = static_cast<i64>(index);
        }
        return ordinals;
    }();
};

/// An empty enum still identifies the type of a port or conversion
/// result (TYPE-7, OPS-7). Its metadata contains zero members.
template <class E>
struct EnumNames<E, 0> {
    std::string_view type;
    std::array<std::pair<E, std::string_view>, 0> members{};
    std::array<i64, 0> numbers{};
};

/// An enumeration the library can name: one whose `hgl_enum` gives its
/// `EnumNames`.
template <class E>
concept named_enum = std::is_enum_v<E> && requires(E value) {
    { hgl_enum(value).type } -> std::convertible_to<std::string_view>;
};

template <class T, class D>
struct nullable_delta;

template <class T>
struct nullable_of;

/// `delta<T>` (TYPE-16): what a temporal value of T publishes in one cycle.
/// For a scalar it is another type the language has: `delta<f64>` is `f64`. A
/// nullable's is a type of its own, `nullable_delta`, and so are a list's,
/// `list_delta`, and that of a tuple with positions, `tuple_delta`.
template <class T>
struct delta_of {
    using type = T;
};

/// `delta_of`'s type.
template <class T>
using delta_t = typename delta_of<T>::type;

/// A generic struct's type argument that holds an atomic (TYPE-3, TYPE-9), as
/// the struct's delta is given it: `V` is the C++ type of a value of it, and
/// `D` its delta. An `atomic<Quote>` holds a `Quote` in C++, whose own delta
/// is field by field where the atomic's is the whole `Quote` (TYPE-16), so
/// `V` alone does not say it. The struct's value holds the `V`, and is the
/// same for both. A name for a type alone: no value is one.
template <class V, class D>
struct applied {};

/// The type argument whose values are `V` and whose delta is `D`: `V` itself
/// where `D` is its own delta, and otherwise `applied<V, D>`.
template <class V, class D>
using applied_t = std::conditional_t<std::is_same_v<D, delta_t<V>>, V, applied<V, D>>;

template <class V, class D>
struct delta_of<applied<V, D>> {
    using type = D;
};

/// A generic struct's type argument that holds a window (TYPE-3, TYPE-11,
/// TYPE-16), as the struct and its delta are both given it: `V` is the C++ type
/// of a value of it, the samples of a `rolling_window<f64, 3>` as a
/// `list<f64>`, `D` its delta, the `f64` that arrives, and `Identity` the
/// `type_tag` of the HGL type, which keeps the bounds: two windows of `f64` are
/// two types. A name for a type alone: no value is one.
template <class V, class D, auto Identity>
struct windowed {};

template <class V, class D, auto Identity>
struct delta_of<windowed<V, D, Identity>> {
    using type = D;
};

namespace detail {
template <class T>
struct held_of {
    using type = T;
};
template <class V, class D>
struct held_of<applied<V, D>> {
    using type = V;
};
template <class V, class D, auto Identity>
struct held_of<windowed<V, D, Identity>> {
    using type = V;
};

template <std::int64_t I, class... Ts>
struct member_of {
    static constexpr std::int64_t position = I < 0 ? I + static_cast<std::int64_t>(sizeof...(Ts)) : I;
    using type = std::tuple_element_t<static_cast<std::size_t>(position), std::tuple<Ts...>>;
};
} // namespace detail

/// `Ts[I]` (GEN-17): the type argument at position `I` of a struct's type pack,
/// counted from the end where `I` is negative.
template <std::int64_t I, class... Ts>
using member_t = typename detail::member_of<I, Ts...>::type;

/// The C++ type of a value of the type argument `T`: T itself, and the V of an
/// `applied<V, D>` or a `windowed<V, D, Identity>`.
template <class T>
using held_t = typename detail::held_of<T>::type;

/// `delta<list<V>>` and `delta<list<V, N>>` of the list `L`, `D` a
/// position's delta (TYPE-16): declared here, with `D`'s default, so that
/// a list's `delta_of` can name it, and defined below.
template <class L, class D = delta_t<typename L::value_type>>
struct list_delta;

template <class T>
struct delta_of<std::optional<T>> {
    using type = nullable_delta<T, delta_t<T>>;
};

/// `delta<tuple<A, B>>` of the tuple `T`, each `D` a position's delta (TYPE-16):
/// defined below.
template <class T, class... D>
struct tuple_delta;

template <class... T>
struct delta_of<std::tuple<T...>> {
    using type = tuple_delta<std::tuple<T...>, delta_t<T>...>;
};

/// `delta<tuple<>>` is `tuple<>`: no position can change (TYPE-16).
template <>
struct delta_of<std::tuple<>> {
    using type = std::tuple<>;
};

template <class T>
struct delta_of<list<T>> {
    using type = list_delta<list<T>>;
};

template <class T, std::size_t N>
struct delta_of<std::array<T, N>> {
    using type = list_delta<std::array<T, N>>;
};

/// `delta<list<V>>` and `delta<list<V, N>>`, `L` (TYPE-16): "`updated`, each
/// changed position with its delta; `removed`, the positions that lost their
/// value, so a fixed list can say a position became invalid; and
/// `size_modified`, set only when the size moves up or down, to the new
/// size". It keeps its list's type whole in its own: the delta of a
/// `list<i64>` is no delta of a `list<i64, 2>`. Two are equal where they name
/// the same changes. `D`, a position's delta, is `delta_t` of the element
/// but for an element that is an atomic or holds one: the C++ element is
/// the value the atomic holds, whose own delta `delta_t` gives, where the
/// atomic's is the whole value, or for `atomic<W?>` the optional of the
/// whole `W?` (TYPE-16). The compiler writes `D` for those.
template <class L, class D>
struct list_delta {
    /// The list it is the delta of.
    using list_type = L;
    /// A position's delta.
    using member_delta = D;

    /// Each position updated, with its delta, by position.
    std::map<i64, D> updated{};
    /// Each position that lost its value.
    std::set<i64> removed{};
    /// The list's new size, where it moved; a negative one written shrinks
    /// the list by that count.
    std::optional<i64> size_modified{};

    friend bool operator==(const list_delta&, const list_delta&) = default;
};

/// `delta<tuple<A, B>>` of a tuple `T` with positions (TYPE-16c): `updated`,
/// each position's delta, null where it has no update, and `removed`, the
/// positions that lost their value. It keeps its tuple's type whole, as
/// `list_delta` keeps its list's, and each `D` is a position's delta: `delta_t`
/// of the position but where it is an atomic, or holds one or a window. "A
/// held tuple ... widens to the delta with that `updated` and nothing removed"
/// (TYPE-16d): a tuple of the type of `updated` converts to one.
template <class T, class... D>
struct tuple_delta {
    /// The tuple it is the delta of.
    using tuple_type = T;
    /// What `updated` holds.
    using updated_type = std::tuple<std::optional<D>...>;

    updated_type updated{};
    std::set<i64> removed{};

    tuple_delta() = default;
    tuple_delta(updated_type changed, std::set<i64> gone = {})
        : updated(std::move(changed)), removed(std::move(gone)) {}

    friend bool operator==(const tuple_delta&, const tuple_delta&) = default;
};

/// `tuple_delta<T, D...>`, and `tuple<>` for the delta of `tuple<>`, which a
/// tuple of a pack's types may be (GEN-10).
template <class T, class... D>
using tuple_delta_t = std::conditional_t<sizeof...(D) == 0, std::tuple<>, tuple_delta<T, D...>>;

namespace detail {

/// The size of a growing list after publishing `delta` (TYPE-16). An
/// explicit size takes precedence over updates, and a negative size drops
/// up to the number held. The caller checks whether the update is allowed.
template <class L, class D>
std::size_t list_size_after(std::size_t size, const list_delta<L, D>& delta) {
    if (delta.size_modified.has_value()) {
        const i64 written = *delta.size_modified;
        if (written < 0) {
            const auto dropped = static_cast<std::uint64_t>(-(written + 1)) + 1;
            return dropped >= size ? 0 : size - static_cast<std::size_t>(dropped);
        }
        return static_cast<std::size_t>(written);
    }
    // A position below zero belongs to no list (EXPR-3) and moves no size.
    if (delta.updated.empty() || delta.updated.rbegin()->first < 0) {
        return size;
    }
    return std::max(size, static_cast<std::size_t>(delta.updated.rbegin()->first) + 1);
}

} // namespace detail

/// `delta<T?>` (TYPE-16): "A nullable's ... delta is a type of its own ...
/// Such a delta is no T", and "A nullable's delta is an optional: it holds
/// what was published, a null among them": `value`, the delta `D` of the
/// payload `T` that was published, empty where a null was. `D` is
/// `delta_t<T>` but for an `atomic<T?>`, whose delta holds the whole T. It is
/// no `std::optional`, so that a `delta<T?>?` is an optional of one, as a
/// nullable of a nullable never is (TYPE-14), and a `delta<T?>` compared
/// with one is compared as a value. "A `delta<V>` is a value where a
/// `delta<V?>` is expected": a D converts to one that holds it.
template <class T, class D = delta_t<T>>
struct nullable_delta {
    /// The nullable's payload, and its delta.
    using payload_type = T;
    using delta_type = D;

    /// TYPE-6, TYPE-8, TYPE-16: use the same D? as an ordinary value,
    /// including recursive<D> when an atomic publishes a recursive struct.
    using published_type = typename nullable_of<D>::type;
    published_type value{};

    constexpr nullable_delta() = default;
    constexpr nullable_delta(D published) : value(std::move(published)) {}
    constexpr explicit nullable_delta(std::nullopt_t) {}

    /// TYPE-8, TYPE-16g.3: box and publish in one conversion. Leave
    /// optionals to the outer optional's null-preserving conversion.
    template <class U>
        requires(std::same_as<D, any> && !std::same_as<std::remove_cvref_t<U>, nullable_delta> &&
                 !std::same_as<std::remove_cvref_t<U>, D> && std::is_convertible_v<U, D>)
    nullable_delta(U&& published) : value(std::in_place, std::forward<U>(published)) {}

    /// `delta<T?>(value: published)`, which publishes a null where
    /// `published` holds nothing. No constructor takes the optional: a
    /// `delta<T?>?` given a `D?` that holds nothing is itself null, and
    /// nothing is published there (TYPE-14, TYPE-16g).
    static constexpr nullable_delta of(published_type published) {
        nullable_delta made;
        made.value = std::move(published);
        return made;
    }

    friend bool operator==(const nullable_delta&, const nullable_delta&) = default;
};

/// The structs `S` inherits from, at any depth (TYPE-3): `type` is a
/// `std::tuple` of them, each with the arguments `S` gives it. The compiler
/// specializes it for each struct with a parent.
template <class S>
struct parents {
    using type = std::tuple<>;
};

namespace detail {
template <class A, class Tuple>
struct listed : std::false_type {};
template <class A, class... P>
struct listed<A, std::tuple<P...>> : std::bool_constant<(std::is_same_v<A, P> || ...)> {};
} // namespace detail

/// True where the struct `S` is a value where the abstract struct `A` is
/// expected: it inherits from it (TYPE-3, "through any number of parents").
template <class S, class A>
concept inherits = detail::listed<A, typename parents<std::remove_cvref_t<S>>::type>::value;

namespace detail {
/// True where `S` widens to the abstract struct `T`: either a concrete struct
/// that inherits from `T` (`inherits`), or a sub-abstract struct whose
/// conversion operator produces `T` (TYPE-3).
template <class S, class T, class U = std::remove_cvref_t<S>>
concept widens_to = !std::same_as<U, T> &&
                    (inherits<U, T> || (requires { typename U::of_; } && std::is_convertible_v<const U&, T>));
} // namespace detail

/// A value of `T` held where C++ cannot hold it directly: the field of a
/// struct that holds itself through a nullable (TYPE-6: "A recursive
/// optional field whose terminating default is null"), whose payload the
/// compiler writes as one of these. It is the value itself: a copy holds
/// its own `T`, and `==`, `hash_of` and `text_of` read it through, so
/// that one works wherever an `std::optional` of the payload would. Only
/// `T` needs to be complete where one is made, copied or compared: a
/// field of one names an incomplete `T`.
/// One is given where a nullable of an abstract struct that `T` inherits
/// from is expected (TYPE-3, TYPE-14), or of the delta of an atomic that
/// holds either (TYPE-16), which is null where this one is; and a self-holding
/// abstract parent's `recursive<T>` accepts a subtype `S`, `recursive<S>`, or
/// `std::optional<S>` directly.
template <class T>
class recursive {
  public:
    /// The payload type, as for std::optional (TYPE-6).
    using value_type = T;

    recursive() = default;
    recursive(std::nullopt_t) {}
    recursive(T value) : value_(std::make_unique<T>(std::move(value))) {}

    /// Widens a concrete or sub-abstract struct `S` directly to `recursive<T>`
    /// without chained user-defined conversions (TYPE-3, TYPE-6, TYPE-14).
    template <class S>
        requires detail::widens_to<S, T>
    recursive(S&& value) : value_(std::make_unique<T>(static_cast<T>(std::forward<S>(value)))) {}

    /// Widens a recursive nullable `S?` of a subtype `S` to `T?`, preserving
    /// null (TYPE-3, TYPE-6, TYPE-14).
    template <class S>
        requires detail::widens_to<const S&, T>
    recursive(const recursive<S>& other)
        : value_(other.has_value() ? std::make_unique<T>(static_cast<T>(*other)) : nullptr) {}

    template <class S>
        requires detail::widens_to<S, T>
    recursive(recursive<S>&& other)
        : value_(other.has_value() ? std::make_unique<T>(static_cast<T>(std::move(*other))) : nullptr) {}

    /// Widens a non-recursive nullable `S?` (`std::optional<S>`) of a subtype
    /// `S` to a self-holding abstract parent `T?`, preserving null (TYPE-3,
    /// TYPE-6, TYPE-14).
    template <class S>
        requires detail::widens_to<const S&, T>
    recursive(const std::optional<S>& other)
        : value_(other.has_value() ? std::make_unique<T>(static_cast<T>(*other)) : nullptr) {}

    template <class S>
        requires detail::widens_to<S, T>
    recursive(std::optional<S>&& other)
        : value_(other.has_value() ? std::make_unique<T>(static_cast<T>(std::move(*other))) : nullptr) {}

    recursive(const recursive& other)
        : value_(other.value_ ? std::make_unique<T>(*other.value_) : nullptr) {}
    recursive(recursive&&) noexcept = default;

    recursive& operator=(const recursive& other) {
        if (this != &other) {
            value_ = other.value_ ? std::make_unique<T>(*other.value_) : nullptr;
        }
        return *this;
    }
    recursive& operator=(recursive&&) noexcept = default;

    template <class A>
        requires(detail::widens_to<const T&, A> || std::same_as<A, any>)
    operator std::optional<A>() const {
        return value_ ? std::optional<A>(A(*value_)) : std::nullopt;
    }

    template <class P, class D>
        requires std::is_convertible_v<const T&, D>
    operator std::optional<nullable_delta<P, D>>() const {
        return value_ ? std::optional<nullable_delta<P, D>>(D(*value_)) : std::nullopt;
    }

    [[nodiscard]] bool has_value() const { return static_cast<bool>(value_); }

    [[nodiscard]] T& operator*() { return *value_; }
    [[nodiscard]] const T& operator*() const { return *value_; }
    [[nodiscard]] T* operator->() { return value_.get(); }
    [[nodiscard]] const T* operator->() const { return value_.get(); }

    /// Two nullables equal where both hold nothing or both hold equal
    /// values; one compared with its payload or a widening subtype equal where
    /// it holds it (TYPE-3, TYPE-14, OPS-2).
    friend bool operator==(const recursive& lhs, const recursive& rhs) {
        return (lhs.value_ && rhs.value_) ? *lhs.value_ == *rhs.value_
                                          : !lhs.value_ && !rhs.value_;
    }
    friend bool operator==(const recursive& lhs, const T& rhs) {
        return lhs.value_ && *lhs.value_ == rhs;
    }
    friend bool operator==(const T& lhs, const recursive& rhs) { return rhs == lhs; }

    template <class S>
        requires detail::widens_to<const S&, T>
    friend bool operator==(const recursive& lhs, const S& rhs) {
        return lhs.value_ && *lhs.value_ == static_cast<T>(rhs);
    }
    template <class S>
        requires detail::widens_to<const S&, T>
    friend bool operator==(const S& lhs, const recursive& rhs) {
        return rhs == lhs;
    }
    template <class S>
        requires detail::widens_to<const S&, T>
    friend bool operator==(const recursive& lhs, const std::optional<S>& rhs) {
        return (lhs.value_ && rhs.has_value()) ? *lhs.value_ == static_cast<T>(*rhs)
                                               : !lhs.value_ && !rhs.has_value();
    }
    template <class S>
        requires detail::widens_to<const S&, T>
    friend bool operator==(const std::optional<S>& lhs, const recursive& rhs) {
        return rhs == lhs;
    }
    template <class S>
        requires detail::widens_to<const S&, T>
    friend bool operator!=(const recursive& lhs, const std::optional<S>& rhs) {
        return !(lhs == rhs);
    }
    template <class S>
        requires detail::widens_to<const S&, T>
    friend bool operator!=(const std::optional<S>& lhs, const recursive& rhs) {
        return !(lhs == rhs);
    }
    template <class S>
        requires detail::widens_to<const S&, T>
    friend bool operator==(const recursive& lhs, const recursive<S>& rhs) {
        return (lhs.value_ && rhs.has_value()) ? *lhs.value_ == static_cast<T>(*rhs)
                                               : !lhs.value_ && !rhs.has_value();
    }
    template <class S>
        requires detail::widens_to<const S&, T>
    friend bool operator==(const recursive<S>& lhs, const recursive& rhs) {
        return rhs == lhs;
    }

  private:
    std::unique_ptr<T> value_;
};

/// The C++ type of `T?` for a payload `T`: an `std::optional`, or the
/// `recursive<T>` of a struct that holds itself (TYPE-6), which the
/// compiler writes beside the struct as a `nullable_of<S>`. A payload
/// that is a nullable already keeps its form (TYPE-14: the suffix makes
/// no nullable of a nullable).
template <class T>
struct nullable_of {
    using type = std::optional<T>;
};
template <class T>
struct nullable_of<recursive<T>> {
    using type = recursive<T>;
};
template <class T>
struct nullable_of<std::optional<T>> {
    using type = std::optional<T>;
};

/// The hash of `value`, part by part: what `std::hash` gives a list and a
/// configuration (TYPE-8: equal values hash alike), and what a set or a
/// dictionary gives a key (OPS-2, NUM-5). Floating-point zeros hash alike, and
/// so do NaNs, which match in a configuration (FN-3),
/// a tuple and an optional are hashed through their parts, as the standard
/// library hashes neither a tuple nor an optional of every type, and a type
/// whose `value_form` gives a `hash` is hashed as it says.
template <class T>
std::size_t hash_of(const T& value);

template <class T>
struct value_form;

/// A position of a tuple read in value code (EXPR-7): the position of a
/// tuple the code holds, as `std::get` gives it, and a copy of the position
/// of one it has just made, a nullable endpoint's payload read among them
/// (TYPE-14), so that a reference bound to it does not outlive the tuple.
template <std::size_t I, class T>
constexpr decltype(auto) tuple_position(T&& value) {
    if constexpr (std::is_lvalue_reference_v<T>) {
        return std::get<I>(value);
    } else {
        // `decltype(auto)` gives a named local's declared type: a value.
        std::tuple_element_t<I, std::remove_cvref_t<T>> position = std::get<I>(std::move(value));
        return position;
    }
}

namespace detail {

/// Mixes the hash `next` into `seed`, as `boost::hash_combine` does.
inline std::size_t combined(std::size_t seed, std::size_t next) {
    return seed ^ (next + 0x9e3779b97f4a7c15ULL + (seed << 6) + (seed >> 2));
}

template <class T>
struct is_tuple : std::false_type {};
template <class... T>
struct is_tuple<std::tuple<T...>> : std::true_type {};

template <class T>
struct is_optional : std::false_type {};
template <class T>
struct is_optional<std::optional<T>> : std::true_type {};

template <class T>
struct is_recursive : std::false_type {};
template <class T>
struct is_recursive<recursive<T>> : std::true_type {};

template <class T>
struct is_list : std::false_type {};
template <class T>
struct is_list<list<T>> : std::true_type {};

/// A fixed list, `list<T, N>` (TYPE-4), is a `std::array<T, N>`.
template <class T>
struct is_fixed_list : std::false_type {};
template <class T, std::size_t N>
struct is_fixed_list<std::array<T, N>> : std::true_type {};

template <class T>
struct is_list_delta : std::false_type {};
template <class L, class D>
struct is_list_delta<list_delta<L, D>> : std::true_type {};

template <class T>
struct is_tuple_delta : std::false_type {};
template <class T, class... D>
struct is_tuple_delta<tuple_delta<T, D...>> : std::true_type {};

template <class T>
struct is_nullable_delta : std::false_type {};
template <class T, class D>
struct is_nullable_delta<nullable_delta<T, D>> : std::true_type {};

/// True where the delta `D` that publishes a `T` whole is made of it: a
/// nullable's of the nullable, its null included, and any other of a value.
template <class D, class T>
concept publishes_value = std::is_constructible_v<D, const T&> ||
                          (is_nullable_delta<D>::value && requires(const T& value) { D::of(value); });

/// The delta `D` that publishes `value` whole, a null among them (TYPE-16g).
template <class D, class T>
    requires publishes_value<D, T>
D published_value(const T& value) {
    if constexpr (std::is_constructible_v<D, const T&>) {
        return D(value);
    } else {
        return D::of(value);
    }
}

} // namespace detail

/// GEN-13, TYPE-10: materialize the dimensions proved for a named list.
/// An outer dimension may stay open, and a nullable row may be absent.
/// Construct array elements in place, including structs with no default.
template <class To, class From>
To sized_constant(const From& source) {
    // A const vector<bool> entry can be a proxy on libc++.
    if constexpr (std::is_same_v<To, From> || std::is_same_v<To, bool>) {
        return source;
    } else if constexpr (detail::is_optional<To>::value) {
        if (!source) return std::nullopt;
        return To{sized_constant<typename To::value_type>(*source)};
    } else if constexpr (detail::is_fixed_list<To>::value) {
        constexpr auto count = std::tuple_size_v<To>;
        if (source.size() != count) {
            throw std::logic_error("constant list extent disagrees with its type");
        }
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return To{sized_constant<typename To::value_type>(source[I])...};
        }(std::make_index_sequence<count>{});
    } else {
        static_assert(detail::is_list<To>::value);
        To result;
        result.reserve(source.size());
        for (const auto& entry : source) {
            result.push_back(sized_constant<typename To::value_type>(entry));
        }
        return result;
    }
}

template <class T>
std::size_t hash_of(const T& value) {
    if constexpr (std::is_floating_point_v<T>) {
        // `-0.0 == 0.0` (OPS-2, NUM-5): the two hash alike. A NaN is equal to
        // nothing, but any two match in a configuration (FN-3).
        if (value != value) {
            return std::hash<T>{}(std::numeric_limits<T>::quiet_NaN());
        }
        return std::hash<T>{}(value == 0 ? T{0} : value);
    } else if constexpr (detail::is_tuple<T>::value) {
        std::size_t seed = std::tuple_size_v<T>;
        std::apply(
            [&](const auto&... part) { ((seed = detail::combined(seed, ::hglrt::hash_of(part))), ...); },
            value);
        return seed;
    } else if constexpr (detail::is_optional<T>::value) {
        return value.has_value() ? detail::combined(1, ::hglrt::hash_of(*value)) : 0;
    } else if constexpr (detail::is_recursive<T>::value) {
        // TYPE-6: a recursive nullable hashes as the optional it stands
        // for: the payload's hash, or none.
        return value.has_value() ? detail::combined(1, ::hglrt::hash_of(*value)) : 0;
    } else if constexpr (detail::is_nullable_delta<T>::value) {
        return detail::combined(2, ::hglrt::hash_of(value.value));
    } else if constexpr (detail::is_list<T>::value || detail::is_fixed_list<T>::value) {
        std::size_t seed = value.size();
        // Each element as the list's value type: libc++ gives an element
        // of a `const std::vector<bool>` as a reference to its bit, which this
        // binds as a `bool`.
        for (const typename T::value_type& element : value) {
            seed = detail::combined(seed, ::hglrt::hash_of(element));
        }
        return seed;
    } else if constexpr (detail::is_list_delta<T>::value) {
        std::size_t seed = detail::combined(value.updated.size(), value.removed.size());
        for (const auto& [position, change] : value.updated) {
            seed = detail::combined(detail::combined(seed, ::hglrt::hash_of(position)),
                                    ::hglrt::hash_of(change));
        }
        for (const i64 position : value.removed) {
            seed = detail::combined(seed, ::hglrt::hash_of(position));
        }
        return detail::combined(seed, ::hglrt::hash_of(value.size_modified));
    } else if constexpr (detail::is_tuple_delta<T>::value) {
        std::size_t seed = ::hglrt::hash_of(value.updated);
        for (const i64 position : value.removed) {
            seed = detail::combined(seed, ::hglrt::hash_of(position));
        }
        return seed;
    } else if constexpr (requires { value_form<T>::hash(value); }) {
        return value_form<T>::hash(value);
    } else {
        return std::hash<T>{}(value);
    }
}

/// What a header of this library says of a value type it declares that the
/// chains of `type_name`, of `hash_of` and of `text_of` (value_text.h) do
/// not know, a set's or a dictionary's and a struct's (collections.h) or an
/// error's and a result's (failure.h) among them: a specialization gives
/// `name()`, the HGL name of the type, `text(value)`, a value of it as the
/// language writes it, and `hash(value)`, its hash (`hash_of`), or any of
/// them. The primary says nothing.
template <class T>
struct value_form {};

/// `Type`'s name, hash and text (TYPE-18): its canonical diagnostic spelling.
template <>
struct value_form<type_value> {
    static std::string name() { return "Type"; }
    static std::size_t hash(const type_value& value) { return std::hash<str>{}(value.identity); }
    static std::string text(const type_value& value) { return value.spelling; }
};

/// What the compiler writes beside a struct it writes and its delta, which
/// the library names and writes through `value_form` (structs.h): `name`, the
/// type as HGL writes it (`demo.trade::Quote`, `delta<demo.trade::Quote>`),
/// `fields`, the name of each field in order, and `delta`, whether it is a
/// delta.
template <class T>
struct type_named;

namespace detail {
/// The HGL name of a list's element or a dictionary's value of C++ type `V`
/// whose delta is `D`: defined after `type_name`.
template <class V, class D>
std::string member_name();
} // namespace detail

/// The name of a type argument that holds an atomic (TYPE-3, TYPE-9), as
/// `delta<Box<atomic<Quote>>>` writes it.
template <class V, class D>
struct type_named<applied<V, D>> {
    using type_arguments = std::tuple<V>;
    static std::string name() { return detail::member_name<V, D>(); }
};

/// The name of a type argument that holds a window, `rolling_window<f64, 3>`.
template <class V, class D, auto Identity>
struct type_named<windowed<V, D, Identity>> {
    static std::string name() { return std::string{Identity.spelling, sizeof(Identity.spelling) - 1}; }
};

/// The name of the HGL type that the C++ type `T` holds, as HGL writes it
/// (`i64`, `list<tuple<datetime, f64>>`, `str?`): the name a list is
/// registered with hgraph under.
template <class T>
std::string type_name() {
    if constexpr (std::is_same_v<T, i64>) {
        return "i64";
    } else if constexpr (std::is_same_v<T, f64>) {
        return "f64";
    } else if constexpr (std::is_same_v<T, bool>) {
        return "bool";
    } else if constexpr (std::is_same_v<T, str>) {
        return "str";
    } else if constexpr (std::is_same_v<T, bytes>) {
        return "bytes";
    } else if constexpr (std::is_same_v<T, date>) {
        return "date";
    } else if constexpr (std::is_same_v<T, time>) {
        return "time";
    } else if constexpr (std::is_same_v<T, datetime>) {
        return "datetime";
    } else if constexpr (std::is_same_v<T, duration>) {
        return "duration";
    } else if constexpr (std::is_same_v<T, civil_datetime>) {
        return "civil_datetime";
    } else if constexpr (std::is_same_v<T, zoned_datetime>) {
        return "zoned_datetime";
    } else if constexpr (std::is_same_v<T, timezone>) {
        return "timezone";
    } else if constexpr (std::is_same_v<T, zoned_time>) {
        return "zoned_time";
    } else if constexpr (std::is_same_v<T, tenor>) {
        return "tenor";
    } else if constexpr (detail::is_list<T>::value) {
        return "list<" + type_name<typename T::value_type>() + ">";
    } else if constexpr (detail::is_fixed_list<T>::value) {
        return "list<" + type_name<typename T::value_type>() + ", " + std::to_string(std::tuple_size_v<T>) +
               ">";
    } else if constexpr (detail::is_list_delta<T>::value) {
        // Each position named by its delta, so that an atomic element keeps
        // its name (`delta<list<atomic<list<i64>?>>>`, TYPE-16).
        using L = typename T::list_type;
        const std::string element = detail::member_name<typename L::value_type, typename T::member_delta>();
        if constexpr (detail::is_fixed_list<L>::value) {
            return "delta<list<" + element + ", " + std::to_string(std::tuple_size_v<L>) + ">>";
        } else {
            return "delta<list<" + element + ">>";
        }
    } else if constexpr (detail::is_tuple_delta<T>::value) {
        // As a list's, each position named by its delta (TYPE-16).
        return []<class... V, class... D>(std::type_identity<tuple_delta<std::tuple<V...>, D...>>) {
            std::string parts;
            ((parts += (parts.empty() ? "" : ", ") + detail::member_name<V, D>()), ...);
            return "delta<tuple<" + parts + ">>";
        }(std::type_identity<T>{});
    } else if constexpr (detail::is_optional<T>::value || detail::is_recursive<T>::value) {
        // TYPE-3, TYPE-6: a recursive nullable in a generic name is still T?.
        return type_name<typename T::value_type>() + "?";
    } else if constexpr (detail::is_nullable_delta<T>::value) {
        // A payload whose delta is the whole of it, where its own is not,
        // is an atomic's (`delta<atomic<W?>>`, TYPE-16); a payload whose
        // delta is neither holds an atomic, and is named by that delta.
        using P = typename T::payload_type;
        using D = typename T::delta_type;
        if constexpr (std::is_same_v<D, P> && !std::is_same_v<D, delta_t<P>>) {
            return "delta<atomic<" + type_name<P>() + "?>>";
        } else {
            return "delta<" + detail::member_name<P, D>() + "?>";
        }
    } else if constexpr (detail::is_tuple<T>::value) {
        return []<std::size_t... I>(std::index_sequence<I...>) {
            std::string parts;
            ((parts += (I == 0 ? "" : ", ") + type_name<std::tuple_element_t<I, T>>()), ...);
            return "tuple<" + parts + ">";
        }(std::make_index_sequence<std::tuple_size_v<T>>{});
    } else if constexpr (named_enum<T>) {
        return std::string{hgl_enum(T{}).type};
    } else if constexpr (requires { value_form<T>::name(); }) {
        return value_form<T>::name();
    } else if constexpr (requires { T::hgl_name; }) {
        // A type the compiler writes (a struct, a node's state) names itself.
        return std::string{T::hgl_name};
    } else {
        static_assert(false, "hglrt::type_name: no HGL name for this type");
    }
}

namespace detail {

/// Whether `V` is `list<std::optional<W>>`, or `list<recursive<W>>` where `W`
/// holds itself (TYPE-6), and `D` is `nullable_delta<W, W>`: a rolling window
/// of nullable elements and its arriving delta (TYPE-11).
template <class V, class D>
struct is_nullable_window : std::false_type {};

template <class W>
struct is_nullable_window<list<std::optional<W>>, nullable_delta<W, W>> : std::true_type {};

template <class W>
struct is_nullable_window<list<recursive<W>>, nullable_delta<W, W>> : std::true_type {};

/// The HGL name of a list's element or a dictionary's value of C++ type `V`
/// whose delta is `D` (TYPE-16). The C++ type of an `atomic<V>` is the `V`
/// it holds, and its delta tells the two apart: `V`'s own delta names `V`;
/// `V` itself, where that is not `V`'s own, names `atomic<V>`; and a delta
/// that is a type of its own names the type it is the delta of, which an
/// atomic it holds keeps in its name (`delta<atomic<list<i64>?>>` names
/// `atomic<list<i64>?>`). A rolling
/// window holds `list<W>` while its delta is the arriving `W` (TYPE-11,
/// TST-4), so `list<D>` names the held `list<D>` rather than slicing `D`; a
/// nullable-element window, `list<W?>` with `nullable_delta<W, W>`, likewise.
/// Any other delta whose name is not `delta<...>` also falls back to `V`.
template <class V, class D>
std::string member_name() {
    if constexpr (std::is_same_v<D, delta_t<V>>) {
        return type_name<V>();
    } else if constexpr (std::is_same_v<D, V>) {
        return "atomic<" + type_name<V>() + ">";
    } else if constexpr (std::is_same_v<V, list<D>>) {
        // A rolling window holds `list<W>` with arriving delta `W`, even when
        // `type_name<W>()` itself spells `delta<...>`.
        return type_name<V>();
    } else if constexpr (is_nullable_window<V, D>::value) {
        // A nullable-element rolling window holds `list<W?>` with arriving
        // delta `nullable_delta<W, W>`, whose own name (`delta<i64?>`, or
        // `delta<atomic<list<i64>?>>` for an atomic arrival) is not the
        // window's (TYPE-11, TST-4).
        return type_name<V>();
    } else {
        // `delta<X>`, of which this is the X.
        const std::string delta = type_name<D>();
        if (delta.size() > 7 && delta.starts_with("delta<") && delta.ends_with('>')) {
            return delta.substr(6, delta.size() - 7);
        }
        return type_name<V>();
    }
}

} // namespace detail

/// How `configured` compares by default: by the value's own `==`.
struct by_value {
    /// What the name of its scalars begins with.
    static constexpr std::string_view prefix = "hgl.config.";
};

/// The configuration of a node, a `const` parameter's value (FN-1: "a
/// `const` parameter takes what is fixed when the graph is built. In
/// composition that is any ordinary value"), where hgraph has no scalar or
/// native value of the value's own type to hold it as, and the library
/// registers no scalar of it: a set, a dictionary, a struct hgraph does not
/// hold as a bundle, and a tuple or a fixed list that is empty or has a part
/// the compiler does not support natively, a `timezone` among them. A bundled
/// struct (`hgraph::native_bundle`, hgraph#1834) and a tuple or a fixed list
/// of supported parts (hgraph#2000) are held directly, as their native values.
/// The compiler decides which (emit/configuration.rs); the store's boundary
/// is another (capabilities.h, `store_as_container`).
/// hgraph holds a node's configuration as `hgraph::Scalar<"name", T>`, and
/// asks of T a scalar of its type registry, with `std::hash` and `==`, for
/// its interning of identical nodes; this holds the value whole, and is
/// registered as an atomic under `hgl.config.` and the name of the value's
/// C++ type (below), with the value's hash (`hash_of`) and equality. Two
/// nodes whose configurations differ are two. The compiler wires opaque
/// configurations that can hold an `f64` separately because hgraph cannot
/// inspect their zero signs (NUM-2). A hook reads the value as `held`.
/// `Comparison` is `by_value`, or a type with a `prefix` of its own and a
/// `same(lhs, rhs)` that holds only of values that `hash_of` hashes alike
/// (`by_identity`, collections.h).
template <class T, class Comparison = by_value>
struct configured {
    T held;

    friend bool operator==(const configured&, const configured&)
        requires std::same_as<Comparison, by_value>
    = default;
    friend bool operator==(const configured& lhs, const configured& rhs)
        requires(!std::same_as<Comparison, by_value>)
    {
        return Comparison::same(lhs.held, rhs.held);
    }
};

namespace detail {

/// A scalar hgraph names itself, or an enum: a part of a native container
/// that needs nothing more to be packed and read back.
template <class T>
concept native_leaf = requires { hgraph::static_schema_detail::scalar_name<T>::value; } || named_enum<T>;

} // namespace detail

} // namespace hglrt

namespace hglrt::detail {
/// The member `value` of an enum as the language names one (TYPE-7:
/// "`Type.member` names one"): `Side.buy`, its type's name without its
/// module's path. A value that is no member, which no program makes, is
/// written as a call of the enum's name with its number would make it.
template <named_enum E>
std::string member_text(E value) {
    const auto names = hgl_enum(value);
    const std::string_view type = names.type.substr(names.type.rfind(':') + 1);
    for (const auto& [member, name] : names.members) {
        if (member == value) {
            return std::string{type} + "." + std::string{name};
        }
    }
    return std::string{type} + "(" + std::to_string(static_cast<std::underlying_type_t<E>>(value)) + ")";
}

/// Registers the scalar described by `T`. Its descriptor supplies a name
/// once, normally the HGL type name under `hgl.`.
template <class T>
const hgraph::ValueTypeMetaData* named_scalar_meta(
    std::string (*name_of)() = [] { return "hgl." + type_name<T>(); }) {
    static const std::string name = name_of();
    return hgraph::TypeRegistry::instance().register_scalar<T>(name);
}

/// The hgraph descriptor for an atomic value registered under its HGL name.
template <class T>
struct named_scalar_descriptor {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const hgraph::ValueTypeMetaData* value_meta() {
        return named_scalar_meta<T>();
    }
};

} // namespace hglrt::detail

template <>
struct std::hash<hglrt::type_value> {
    std::size_t operator()(const hglrt::type_value& value) const {
        return std::hash<hglrt::str>{}(value.identity);
    }
};

template <class T>
struct std::hash<hglrt::list<T>> {
    std::size_t operator()(const hglrt::list<T>& value) const { return ::hglrt::hash_of(value); }
};

/// Distinct delta values are held whole by hgraph (TYPE-16b). Its scalar
/// registry hashes them through the same value hash as HGL.
template <class D>
    requires (hglrt::detail::is_list_delta<D>::value ||
              hglrt::detail::is_tuple_delta<D>::value ||
              hglrt::detail::is_nullable_delta<D>::value)
struct std::hash<D> {
    std::size_t operator()(const D& value) const { return ::hglrt::hash_of(value); }
};

template <class D>
    requires (hglrt::detail::is_list_delta<D>::value ||
              hglrt::detail::is_tuple_delta<D>::value ||
              hglrt::detail::is_nullable_delta<D>::value)
struct hgraph::scalar_descriptor<D> : hglrt::detail::named_scalar_descriptor<D> {};

/// TYPE-6: a recursive nullable is registered with hgraph as an atomic, as any
/// other nullable is (nullables.h): the endpoint of an `atomic<Node?>`, and a
/// position of an atomic tuple.
template <class T>
struct std::hash<hglrt::recursive<T>> {
    std::size_t operator()(const hglrt::recursive<T>& value) const { return ::hglrt::hash_of(value); }
};
template <class T>
struct hgraph::scalar_descriptor<hglrt::recursive<T>> : hglrt::detail::named_scalar_descriptor<hglrt::recursive<T>> {};

/// A list is registered with hgraph as an atomic, under `hgl.` and its HGL
/// type's name, the first time hgraph asks for its schema.
template <class T>
struct hgraph::scalar_descriptor<hglrt::list<T>> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return hglrt::detail::named_scalar_meta<hglrt::list<T>>();
    }
};

/// An enum is registered with hgraph as an atomic, under `hgl.` and its HGL
/// name, the first time hgraph asks for its schema: its members' order is
/// the enumeration's, and its hash and equality the enumeration's own.
template <hglrt::named_enum E>
struct hgraph::scalar_descriptor<E> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return hglrt::detail::named_scalar_meta<E>();
    }
};

template <class T, class Comparison>
struct std::hash<hglrt::configured<T, Comparison>> {
    std::size_t operator()(const hglrt::configured<T, Comparison>& value) const {
        return ::hglrt::hash_of(value.held);
    }
};

/// A configuration that hgraph has no scalar of its value's own type for is
/// registered with hgraph as an atomic, the first time hgraph asks for its
/// schema, under its comparison's prefix and the C++ type's own name, which tells
/// every type apart: not every value type the compiler writes has an HGL
/// name the library can give (a struct hgraph does not hold as a bundle).
template <class T, class Comparison>
struct hgraph::scalar_descriptor<hglrt::configured<T, Comparison>> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return hglrt::detail::named_scalar_meta<hglrt::configured<T, Comparison>>(
            [] { return std::string{Comparison::prefix} + typeid(T).name(); });
    }
};
