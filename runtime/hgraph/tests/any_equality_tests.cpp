// Unit tests of what the types in a boxed `any` need (any.h): the names its text
// asks for, and the equality and the hash of each part of a value (TYPE-1, TYPE-3, TYPE-6,
// TYPE-8, ERR-2).
#include "any_types.h"

#include <array>
#include <expected>
#include <initializer_list>
#include <limits>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>

using namespace hglrt_any_test;

namespace {

using hglrt::str;

struct Pair {
    i64 a;
    i64 b;

    friend bool operator==(const Pair&, const Pair&) = default;
};

struct MaybePrice {
    std::optional<f64> price;

    friend bool operator==(const MaybePrice&, const MaybePrice&) = default;
};

struct Link {
    hglrt::recursive<Link> next;
    BoxedField payload;

    friend bool operator==(const Link&, const Link&) = default;
};

template <class T>
struct Label {
    i64 id;

    friend bool operator==(const Label&, const Label&) = default;
};

struct NoHash {
    i64 value;

    friend bool operator==(const NoHash&, const NoHash&) = default;
};

struct NoEqual {
    i64 value;
};

struct ReflectedNoEqual {
    i64 value;
};

struct RecursiveNoEqual {
    hglrt::recursive<RecursiveNoEqual> next;
};

template <class T>
struct Checked {
    T value;

    friend bool operator==(const Checked& a, const Checked& b) noexcept(noexcept(a.value == b.value)) {
        return a.value == b.value;
    }
};

struct CheckedField {
    Checked<ReflectedNoEqual> field;

    // TYPE-8: `any` must reject this type without calling the operator, so
    // nothing uses it; clang warns about that without the attribute.
    [[maybe_unused]] friend bool operator==(const CheckedField&, const CheckedField&) = default;
};

template <class T>
struct IndirectChecked {
    hglrt::recursive<T> value;

    friend bool operator==(const IndirectChecked& a, const IndirectChecked& b)
        noexcept(noexcept(*a.value == *b.value)) {
        return a.value == b.value;
    }
};

template <class T, int N>
struct IndexedChecked {
    hglrt::recursive<T> value;

    friend bool operator==(const IndexedChecked& a, const IndexedChecked& b)
        noexcept(noexcept(*a.value == *b.value)) {
        return a.value == b.value;
    }
};

template <int N, class T>
struct ValueFirst {
    hglrt::recursive<T> value;

    friend bool operator==(const ValueFirst& a, const ValueFirst& b)
        noexcept(noexcept(*a.value == *b.value)) {
        return a.value == b.value;
    }
};

struct P {
    hglrt::recursive<ValueFirst<1, P>> next;
};

template <class T>
struct Inner;

template <class T>
struct Outer {
    hglrt::recursive<Inner<T>> value;

    friend bool operator==(const Outer& a, const Outer& b)
        noexcept(noexcept(*a.value == *b.value)) {
        return a.value == b.value;
    }
};

// TYPE-6, TYPE-8: both ends have ambiguous braced lookup. The wrapper
// depends on the peer even when the peer also accepts a pair or list.
template <class T>
    requires (std::same_as<T, signed char> || std::same_as<T, wchar_t>)
struct Outer<T> final {
    hglrt::recursive<Inner<T>> value;
    int id{};

    friend bool operator==(const Outer& a, const Outer& b)
        noexcept(noexcept(*a.value == *b.value)) {
        return a.value == b.value && a.id == b.id;
    }
};

template <class T>
struct Inner {
    hglrt::recursive<Outer<T>> back;
};

struct InnerBaseField {
    hglrt::recursive<Outer<char>> back;
};

template <>
struct Inner<char> : InnerBaseField {};

template <>
struct Inner<signed char> final {
    int id{};
    hglrt::recursive<Outer<signed char>> back;
};

using FinalPeer = Inner<signed char>;
using FinalPair = std::pair<int, hglrt::recursive<Outer<signed char>>>;

[[maybe_unused]] bool operator==(const FinalPair& a, const FinalPeer& b) { return a.first == b.id; }
[[maybe_unused]] bool operator==(const FinalPeer& a, const FinalPair& b) { return a.id == b.first; }

template <>
struct Inner<char16_t> final {
    int id{};
    hglrt::recursive<Outer<char16_t>> back;
};

struct OtherFields {
    int first{};
    hglrt::recursive<Outer<char16_t>> back;
};

using AggregatePeer = Inner<char16_t>;
[[maybe_unused]] bool operator==(const OtherFields& a, const AggregatePeer& b) {
    return a.first == b.id;
}
[[maybe_unused]] bool operator==(const AggregatePeer& a, const OtherFields& b) {
    return a.id == b.first;
}

using ListPeer = Inner<wchar_t>;

[[maybe_unused]] bool operator==(std::initializer_list<ListPeer>, const ListPeer&) { return false; }
[[maybe_unused]] bool operator==(const ListPeer&, std::initializer_list<ListPeer>) { return false; }
using BackList = std::initializer_list<hglrt::recursive<Outer<wchar_t>>>;
[[maybe_unused]] bool operator==(BackList, const ListPeer&) { return false; }
[[maybe_unused]] bool operator==(const ListPeer&, BackList) { return false; }

template <>
struct Inner<unsigned short> {
    int id{};
    hglrt::recursive<Outer<unsigned short>> back;
};

using InnerPair = std::pair<int, hglrt::recursive<Outer<unsigned short>>>;

[[maybe_unused]] bool operator==(const InnerPair& a, const Inner<unsigned short>& b) {
    return a.first == b.id;
}

[[maybe_unused]] bool operator==(const Inner<unsigned short>& a, const InnerPair& b) {
    return a.id == b.first;
}

// TYPE-8: neither the short nor the complete initializer identifies
// same-type equality when both sets of unrelated overloads exist.
[[maybe_unused]] bool operator==(int id, const Inner<unsigned short>& b) { return id == b.id; }
[[maybe_unused]] bool operator==(const Inner<unsigned short>& a, int id) { return a.id == id; }

template <>
struct Inner<short> {
    int id{};
    hglrt::recursive<Outer<short>> back;
};

[[maybe_unused]] bool operator==(int id, const Inner<short>& b) { return id == b.id; }
[[maybe_unused]] bool operator==(const Inner<short>& a, int id) { return a.id == id; }

[[maybe_unused]] bool operator==(Inner<f64>&, const Inner<f64>&) { return false; }
[[maybe_unused]] bool operator==(const Inner<int>&, const Inner<int>&&) { return false; }
[[maybe_unused]] bool operator==(const Inner<unsigned>&&, const Inner<unsigned>&) { return false; }

template <class T>
struct ByValueInner;

template <class T>
struct ByValueOuter {
    hglrt::recursive<ByValueInner<T>> value;

    friend bool operator==(ByValueOuter a, const ByValueOuter& b)
        noexcept(noexcept(*a.value == *b.value)) {
        return a.value == b.value;
    }
};

template <class T>
struct ByValueOuter<std::pair<T, T>> {
    hglrt::recursive<ByValueInner<std::pair<T, T>>> value;

    static auto default_id() { return T::default_id; }
    int id = default_id();

    friend bool operator==(ByValueOuter a, const ByValueOuter& b)
        noexcept(noexcept(*a.value == *b.value)) {
        return a.value == b.value;
    }
};

template <class T>
struct ByValueOuter<std::array<T, 1>> {
    hglrt::recursive<ByValueInner<std::array<T, 1>>> value;

    ByValueOuter() = default;

    friend bool operator==(ByValueOuter a, const ByValueOuter& b)
        noexcept(noexcept(*a.value == *b.value)) {
        return a.value == b.value;
    }
};

template <class T>
struct ByValueOuter<std::optional<T>> {
    hglrt::recursive<ByValueInner<std::optional<T>>> value;

    friend bool operator==(const ByValueOuter& a, ByValueOuter b)
        noexcept(noexcept(*a.value == *b.value)) {
        return a.value == b.value;
    }
};

template <class T>
struct ByValueOuter<std::optional<std::optional<T>>> final {
    hglrt::recursive<ByValueInner<std::optional<std::optional<T>>>> value;
    int id{};

    friend bool operator==(const ByValueOuter& a, ByValueOuter b)
        noexcept(noexcept(*a.value == *b.value)) {
        return a.value == b.value && a.id == b.id;
    }
};

// TYPE-6, TYPE-8: use the same cycle with a free function template
// whose two parameters both participate in deduction.
template <class T>
struct ByValueOuter<std::tuple<T>> {
    hglrt::recursive<ByValueInner<std::tuple<T>>> value;
};

template <class T>
bool operator==(ByValueOuter<std::tuple<T>> a, const ByValueOuter<std::tuple<T>>& b)
    noexcept(noexcept(*a.value == *b.value)) {
    return a.value == b.value;
}

template <class T>
struct ByValueOuter<std::tuple<T, T>> final {
    hglrt::recursive<ByValueInner<std::tuple<T, T>>> value;
    int id{};
};

template <class T>
bool operator==(ByValueOuter<std::tuple<T, T>> a, const ByValueOuter<std::tuple<T, T>>& b)
    noexcept(noexcept(*a.value == *b.value)) {
    return a.value == b.value && a.id == b.id;
}

template <class T>
struct ByValueInner {
    hglrt::recursive<ByValueOuter<T>> back;
};

// TYPE-6, TYPE-8: unrelated comparisons coexist with dependent equality.
using ListWrapper = ByValueOuter<i64>;
using WrapperList = std::initializer_list<ListWrapper>;
[[maybe_unused]] bool operator==(WrapperList, const ListWrapper&) { return false; }
[[maybe_unused]] bool operator==(const ListWrapper&, WrapperList) { return false; }

using PairWrapper = ByValueOuter<std::tuple<i64, i64>>;
using WrapperPair = std::pair<decltype(PairWrapper::value), int>;
[[maybe_unused]] bool operator==(const WrapperPair&, const PairWrapper&) { return false; }
[[maybe_unused]] bool operator==(const PairWrapper&, const WrapperPair&) { return false; }

template <>
struct Inner<bool> {
    hglrt::recursive<Outer<bool>> back;

    bool operator==(int) const { return false; }
};

struct InnerBase {
    virtual ~InnerBase() = default;
};

// TYPE-6: deliberately non-final, but deriving a lookup helper is ill-formed.
#ifdef __clang__
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wfinal-dtor-non-final-class"
#endif
template <>
struct Inner<str> : InnerBase {
    hglrt::recursive<Outer<str>> back;

    ~Inner() final = default;
};
#ifdef __clang__
#pragma clang diagnostic pop
#endif

template <class T>
struct MemberInner;

template <class T>
struct MemberOuter {
    hglrt::recursive<MemberInner<T>> value;

    bool operator==(const MemberOuter& b) const noexcept(noexcept(*value == *b.value)) {
        return value == b.value;
    }
};

template <class T>
struct MemberInner final {
    hglrt::recursive<MemberOuter<T>> back;
};

// TYPE-6: deduction needs two Inner operands. T itself is never stored.
template <class T>
    requires std::same_as<T, NoEqual>
bool operator==(const Inner<T>& a, const Inner<T>& b) {
    return a.back == b.back;
}

template <class T>
struct DerefChecked {
    T value;

    friend bool operator==(const DerefChecked& a, const DerefChecked& b)
        noexcept(noexcept(*a.value == *b.value)) {
        return a.value == b.value;
    }
};

template <class T>
struct Edge {
    hglrt::recursive<T> value;

    friend bool operator==(const Edge&, const Edge&) = default;
};

struct Node {
    std::optional<Edge<Node>> next;

    friend bool operator==(const Node&, const Node&) = default;
};

struct ParameterAncestor {
    hglrt::recursive<IndexedChecked<ParameterAncestor, 1>> indexed;
    hglrt::recursive<DerefChecked<hglrt::recursive<ParameterAncestor>>> indirect;
};

struct MissingAncestor {
    hglrt::recursive<IndirectChecked<MissingAncestor>> next;
};

template <class T>
struct DeducedChecked {
    hglrt::recursive<T> value;
};

template <class T>
bool operator==(const DeducedChecked<T>& a, const DeducedChecked<T>& b)
    noexcept(noexcept(*a.value == *b.value)) {
    return a.value == b.value;
}

struct DeducedAncestor {
    hglrt::recursive<DeducedChecked<DeducedAncestor>> next;
};

struct MemberAncestor {
    hglrt::recursive<IndirectChecked<MemberAncestor>> next;

    template <class U>
    bool operator==(const U& b) const noexcept(noexcept(next == b.next)) {
        return next == b.next;
    }
};

struct FreeAncestor {
    hglrt::recursive<IndirectChecked<FreeAncestor>> next;
};

template <class U>
bool operator==(const FreeAncestor& a, const U& b) noexcept(noexcept(a.next == b.next)) {
    return a.next == b.next;
}

struct LeftAncestor {
    hglrt::recursive<IndirectChecked<LeftAncestor>> next;
};

template <class U>
bool operator==(const U& a, const LeftAncestor& b) noexcept(noexcept(a.next == b.next)) {
    return a.next == b.next;
}

struct OverloadedAncestor final {
    hglrt::recursive<IndirectChecked<OverloadedAncestor>> next;

    bool operator==(const OverloadedAncestor& b) const { return next == b.next; }

    template <class U>
    bool operator==(const U& b) const noexcept(noexcept(b.other)) {
        return next == b.other;
    }
};

struct FreeOverloads {
    hglrt::recursive<IndirectChecked<FreeOverloads>> next;

    friend bool operator==(const FreeOverloads&, const FreeOverloads&) = default;

    template <class U>
    friend bool operator==(const FreeOverloads& a, const U& b) noexcept(noexcept(b.other)) {
        return a.next == b.other;
    }
};

struct FinalFreeOverloads final {
    hglrt::recursive<IndirectChecked<FinalFreeOverloads>> next;
    int id{};

    friend bool operator==(const FinalFreeOverloads&, const FinalFreeOverloads&) = default;

    template <class U>
    friend bool operator==(const FinalFreeOverloads& a, const U& b) noexcept(noexcept(b.other)) {
        return a.next == b.other;
    }

    // TYPE-8: neither list overload should deduce a lookup helper as U.
    template <class U>
    friend bool operator==(std::initializer_list<U> xs, const FinalFreeOverloads& b)
        noexcept(noexcept(xs.begin()->id == b.id)) {
        return xs.size() && xs.begin()->id == b.id;
    }

    template <class U>
    friend bool operator==(const FinalFreeOverloads& a, std::initializer_list<U> xs)
        noexcept(noexcept(a.id == xs.begin()->id)) {
        return xs.size() && a.id == xs.begin()->id;
    }
};

struct DeletedAncestor {
    hglrt::recursive<IndirectChecked<DeletedAncestor>> next;

    friend bool operator==(const DeletedAncestor&, const DeletedAncestor&) = delete;
};

struct ComparableAncestor {
    hglrt::recursive<IndirectChecked<ComparableAncestor>> next;

    friend bool operator==(const ComparableAncestor&, const ComparableAncestor&) = default;
};

class Shape {
  public:
    struct of_ : hglrt::held_value {
        [[nodiscard]] virtual const i64& id() const = 0;
    };
    template <class S>
    struct as_ final : hglrt::held_as<of_, S> {
        using hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] const i64& id() const override { return this->held_.id; }
        [[nodiscard]] std::shared_ptr<hglrt::held_value> copy_() const override {
            return std::make_shared<as_>(this->held_);
        }
    };

    Shape() = default;
    template <class S>
        requires hglrt::inherits<S, Shape>
    Shape(S value) : held_{std::make_shared<as_<S>>(std::move(value))} {}

    friend bool operator==(const Shape& lhs, const Shape& rhs) { return lhs.held_->equal_(*rhs.held_); }

    hglrt::shared_held<of_> held_;
};

struct Round {
    i64 id;
    f64 radius;

    friend bool operator==(const Round&, const Round&) = default;
};

struct Flat {
    i64 id;

    friend bool operator==(const Flat&, const Flat&) = default;
};

struct BoxedShape {
    i64 id;
    any value;

    friend bool operator==(const BoxedShape&, const BoxedShape&) = default;
};

template <class T>
struct Wrap {
    T inner;

    friend bool operator==(const Wrap&, const Wrap&) = default;
};

} // namespace

template <class T>
struct hglrt::fields<Wrap<T>> {
    static constexpr auto members = std::tuple{&Wrap<T>::inner};
};

template <class T>
struct hglrt::type_named<Wrap<T>> {
    using type_arguments = std::tuple<T>;
    static std::string name() { return "Wrap<" + hglrt::type_name<T>() + ">"; }
    static constexpr std::array<std::string_view, 1> fields{"inner"};
    static constexpr bool delta = false;
};

template <class T>
struct std::hash<Wrap<T>> {
    std::size_t operator()(const Wrap<T>& value) const { return ::hglrt::hash_of(value.inner); }
};

template <>
struct hglrt::fields<ReflectedNoEqual> {
    static constexpr auto members = std::tuple{&ReflectedNoEqual::value};
};

template <>
struct hglrt::fields<RecursiveNoEqual> {
    static constexpr auto members = std::tuple{&RecursiveNoEqual::next};
};

template <class T>
struct hglrt::fields<Checked<T>> {
    static constexpr auto members = std::tuple{&Checked<T>::value};
};

template <>
struct hglrt::fields<CheckedField> {
    static constexpr auto members = std::tuple{&CheckedField::field};
};

template <class T>
struct hglrt::fields<IndirectChecked<T>> {
    static constexpr auto members = std::tuple{&IndirectChecked<T>::value};
};

template <class T, int N>
struct hglrt::fields<IndexedChecked<T, N>> {
    static constexpr auto members = std::tuple{&IndexedChecked<T, N>::value};
};

template <int N, class T>
struct hglrt::fields<ValueFirst<N, T>> {
    static constexpr auto members = std::tuple{&ValueFirst<N, T>::value};
};

template <>
struct hglrt::fields<P> {
    static constexpr auto members = std::tuple{&P::next};
};

template <class T>
struct hglrt::fields<Outer<T>> {
    static constexpr auto members = std::tuple{&Outer<T>::value};
};

template <class T>
    requires (std::same_as<T, signed char> || std::same_as<T, wchar_t>)
struct hglrt::fields<Outer<T>> {
    static constexpr auto members = std::tuple{&Outer<T>::value, &Outer<T>::id};
};

template <class T>
struct hglrt::fields<Inner<T>> {
    static constexpr auto members = std::tuple{&Inner<T>::back};
};

template <>
struct hglrt::fields<Inner<short>> {
    static constexpr auto members = std::tuple{&Inner<short>::id, &Inner<short>::back};
};

template <>
struct hglrt::fields<FinalPeer> {
    static constexpr auto members = std::tuple{&FinalPeer::id, &FinalPeer::back};
};

template <>
struct hglrt::fields<AggregatePeer> {
    static constexpr auto members = std::tuple{&AggregatePeer::id, &AggregatePeer::back};
};

template <>
struct hglrt::fields<Inner<unsigned short>> {
    using Peer = Inner<unsigned short>;
    static constexpr auto members = std::tuple{&Peer::id, &Peer::back};
};

template <class T>
struct hglrt::fields<ByValueOuter<T>> {
    static constexpr auto members = std::tuple{&ByValueOuter<T>::value};
};

template <class T>
struct hglrt::fields<ByValueOuter<std::pair<T, T>>> {
    using Wrapper = ByValueOuter<std::pair<T, T>>;
    static constexpr auto members = std::tuple{&Wrapper::value, &Wrapper::id};
};

template <class T>
struct hglrt::fields<ByValueOuter<std::optional<std::optional<T>>>> {
    using Wrapper = ByValueOuter<std::optional<std::optional<T>>>;
    static constexpr auto members = std::tuple{&Wrapper::value, &Wrapper::id};
};

template <class T>
struct hglrt::fields<ByValueOuter<std::tuple<T, T>>> {
    using Wrapper = ByValueOuter<std::tuple<T, T>>;
    static constexpr auto members = std::tuple{&Wrapper::value, &Wrapper::id};
};

template <class T>
struct hglrt::fields<ByValueInner<T>> {
    static constexpr auto members = std::tuple{&ByValueInner<T>::back};
};

template <class T>
struct hglrt::fields<MemberOuter<T>> {
    static constexpr auto members = std::tuple{&MemberOuter<T>::value};
};

template <class T>
struct hglrt::fields<MemberInner<T>> {
    static constexpr auto members = std::tuple{&MemberInner<T>::back};
};

template <class T>
struct hglrt::fields<DerefChecked<T>> {
    static constexpr auto members = std::tuple{&DerefChecked<T>::value};
};

template <class T>
struct hglrt::fields<Edge<T>> {
    static constexpr auto members = std::tuple{&Edge<T>::value};
};

template <>
struct hglrt::fields<Node> {
    static constexpr auto members = std::tuple{&Node::next};
};

template <>
struct hglrt::fields<ParameterAncestor> {
    static constexpr auto members = std::tuple{&ParameterAncestor::indexed, &ParameterAncestor::indirect};
};

template <>
struct hglrt::fields<MissingAncestor> {
    static constexpr auto members = std::tuple{&MissingAncestor::next};
};

template <class T>
struct hglrt::fields<DeducedChecked<T>> {
    static constexpr auto members = std::tuple{&DeducedChecked<T>::value};
};

template <>
struct hglrt::fields<DeducedAncestor> {
    static constexpr auto members = std::tuple{&DeducedAncestor::next};
};

template <>
struct hglrt::fields<MemberAncestor> {
    static constexpr auto members = std::tuple{&MemberAncestor::next};
};

template <>
struct hglrt::fields<FreeAncestor> {
    static constexpr auto members = std::tuple{&FreeAncestor::next};
};

template <>
struct hglrt::fields<FreeOverloads> {
    static constexpr auto members = std::tuple{&FreeOverloads::next};
};

template <>
struct hglrt::fields<FinalFreeOverloads> {
    static constexpr auto members = std::tuple{&FinalFreeOverloads::next, &FinalFreeOverloads::id};
};

template <>
struct hglrt::fields<LeftAncestor> {
    static constexpr auto members = std::tuple{&LeftAncestor::next};
};

template <>
struct hglrt::fields<OverloadedAncestor> {
    static constexpr auto members = std::tuple{&OverloadedAncestor::next};
};

template <>
struct hglrt::fields<DeletedAncestor> {
    static constexpr auto members = std::tuple{&DeletedAncestor::next};
};

template <>
struct hglrt::fields<ComparableAncestor> {
    static constexpr auto members = std::tuple{&ComparableAncestor::next};
};

template <>
struct hglrt::fields<Pair> {
    static constexpr auto members = std::tuple{&Pair::a, &Pair::b};
};

template <>
struct hglrt::fields<MaybePrice> {
    static constexpr auto members = std::tuple{&MaybePrice::price};
};

template <>
struct hglrt::fields<Link> {
    static constexpr auto members = std::tuple{&Link::next, &Link::payload};
};

template <>
struct hglrt::type_named<Link> {
    static constexpr std::string_view name = "Link";
    static constexpr std::array<std::string_view, 2> fields{"next", "payload"};
    static constexpr bool delta = false;
};

template <class T>
struct hglrt::fields<Label<T>> {
    static constexpr auto members = std::tuple{&Label<T>::id};
};

template <class T>
struct hglrt::type_named<Label<T>> {
    using type_arguments = std::tuple<T>;
    static std::string name() { return "Label<" + hglrt::type_name<T>() + ">"; }
    static constexpr std::array<std::string_view, 1> fields{"id"};
    static constexpr bool delta = false;
};

template <>
struct hglrt::parents<Round> {
    using type = std::tuple<Shape>;
};

template <>
struct hglrt::parents<Flat> {
    using type = std::tuple<Shape>;
};

template <>
struct hglrt::parents<BoxedShape> {
    using type = std::tuple<Shape>;
};

template <>
struct hglrt::fields<Round> {
    static constexpr auto members = std::tuple{&Round::id, &Round::radius};
};

template <>
struct hglrt::fields<Flat> {
    static constexpr auto members = std::tuple{&Flat::id};
};

template <>
struct hglrt::fields<BoxedShape> {
    static constexpr auto members = std::tuple{&BoxedShape::id, &BoxedShape::value};
};

TEST_CASE("TYPE-1, TYPE-8: key_hash rejects unstable any keys and accepts stable ones") {
    hglrt::set<any> members;
    members.insert(1);
    members.insert(str{"1"});
    members.insert(true);
    members.insert(any{});
    members.insert(hglrt::list<i64>{1, 2});
    members.insert(Pair{1, 2});
    members.insert(Shape{Flat{3}});
    CHECK(members.size() == 7);
    CHECK(members.contains(i64{1}));
    CHECK(members.contains(any{}));
    CHECK_FALSE(members.contains(i64{2}));

    const auto check_unstable = [](const auto& key) {
        try {
            hglrt::set<std::remove_cvref_t<decltype(key)>> bad;
            bad.insert(key);
            FAIL("expected key.unstable");
        } catch (const hglrt::Failure& failure) {
            CHECK(failure.error().code == hglrt::codes::key_unstable);
        }
    };

    // TYPE-1, TYPE-8, TYPE-16: check both the declared types of empty
    // deltas and changes stored inside them, including a nested box.
    const f64 nan = std::numeric_limits<f64>::quiet_NaN();
    check_unstable(any{hglrt::dict_delta<str, f64>{{{"x", nan}}, {}}});
    check_unstable(any{hglrt::set_delta<f64>{{1.0}, {}}});
    check_unstable(any{hglrt::set_delta<f64>{{}, {2.0}}});
    check_unstable(any{hglrt::dict_delta<str, f64>{}});
    check_unstable(any{hglrt::set_delta<f64>{}});
    const hglrt::dict_delta<str, any> nested{{{"x", any{nan}}}, {}};
    check_unstable(any{nested});
    check_unstable(nested);
    static_assert(hglrt::detail::type_holds_f64<hglrt::dict_delta<str, MaybePrice, i64>>::value);
    static_assert(!hglrt::detail::can_hash<hglrt::set_delta<NoHash>>::value);
    static_assert(!hglrt::detail::can_equal<hglrt::dict_delta<str, NoEqual>>::value);

    members.insert(hglrt::dict_delta<str, any>{{{"x", any{1}}}, {}});
    members.insert(hglrt::set_delta<i64>{{1}, {2}});
    CHECK(members.size() == 9);

    check_unstable(any{1.0});
    check_unstable(any{hglrt::list<f64>{}});
    check_unstable(any{MaybePrice{std::nullopt}});
    check_unstable(any{std::tuple<i64, f64>{1, 1.0}});
    check_unstable(any{BoxedField{1.0}});
    check_unstable(any{Shape{Round{1, 2.0}}});
    check_unstable(std::tuple<i64, any>{1, 1.0});
    check_unstable(BoxedField{1.0});
    check_unstable(Shape{BoxedShape{1, 1.0}});
}

TEST_CASE("TYPE-3, TYPE-6, TYPE-8: a generic name does not render its arguments' fields") {
    static_assert(hglrt::detail::has_hgl_name<Link>::value);
    static_assert(!hglrt::detail::can_text<Link>::value);
    const any link = Link{std::nullopt, BoxedField{1}};
    CHECK(link.text().starts_with("a value of "));
    const any label = Label<Link>{7};
    CHECK(label.text() == "Label<Link>(id: 7)");
    const any nested = Label<hglrt::recursive<Link>>{7};
    CHECK(nested.text() == "Label<Link?>(id: 7)");
}

TEST_CASE("TYPE-3, TYPE-8: boxed struct text requires names through rendered fields") {
    static_assert(!hglrt::detail::has_hgl_name<Wrap<BoxedField>>::value);
    const any unnamed = Wrap<BoxedField>{BoxedField{1}};
    CHECK(unnamed.text().starts_with("a value of "));
    const any named = Wrap<i64>{1};
    CHECK(named.text() == "Wrap<i64>(inner: 1)");

    // TYPE-6: the name walk terminates even when all types in a cycle are named.
    const any cycle = StableCyclicA{StableCyclicB{}};
    CHECK(cycle.text() == "A(b: B(a: null, n: 0))");
    const any nullable = Wrap<hglrt::recursive<StableCyclicA>>{std::nullopt};
    CHECK(nullable.text() == "Wrap<A?>(inner: null)");
}

TEST_CASE("TYPE-3, TYPE-6, TYPE-8, ERR-2: boxed result names require both argument names") {
    using void_result = std::expected<void, hglrt::error>;
    static_assert(!hglrt::detail::has_hgl_name<void_result>::value);
    static_assert(hglrt::detail::can_hash<void_result>::value);
    const any wrapped = Wrap<void_result>{void_result{}};
    CHECK(wrapped.text().starts_with("a value of "));
    CHECK(wrapped == any{Wrap<void_result>{void_result{}}});

    // TYPE-16: the nullable delta's name includes its payload type.
    const any change = hglrt::nullable_delta<void_result>{void_result{}};
    CHECK(change.text().starts_with("a value of "));
    CHECK_FALSE(change.holds_f64()); // TYPE-1

    // Label uses the result only in its name, so no field needs error text.
    using unnamed_error = std::expected<i64, BoxedField>;
    static_assert(!hglrt::detail::has_hgl_name<unnamed_error>::value);
    const any label = Label<unnamed_error>{7};
    CHECK(label.text().starts_with("a value of "));

    using int_result = std::expected<i64, hglrt::error>;
    static_assert(hglrt::detail::has_hgl_name<int_result>::value);
    CHECK(hglrt::type_name<int_result>() == "result<i64, error>");
    const any named = Wrap<int_result>{int_result{7}};
    CHECK(named.text() == "Wrap<result<i64, error>>(inner: ok(7))");
}

TEST_CASE("TYPE-1, TYPE-3, TYPE-6, TYPE-8: boxed structs check fields before defaulted equality") {
    const auto check_missing_equality = []<class T>(const T& value) {
        static_assert(!hglrt::detail::can_equal<T>::value);
        const any box = value;
        const any copy = box;
        CHECK(box != any{1});
        try {
            static_cast<void>(box == copy);
            FAIL("expected missing equality");
        } catch (const hglrt::Failure& failure) {
            CHECK_FALSE(failure.error().code.has_value());
            CHECK(failure.error().message == "the value held by `any` has no equality");
        }
    };

    check_missing_equality(Wrap{hglrt::list<NoEqual>{NoEqual{1}}});
    check_missing_equality(Wrap{hglrt::set<NoHash>{}});
    check_missing_equality(Wrap{hglrt::dict<NoHash, i64>{}});

    // Comparable fields alone cannot supply a missing struct operator.
    static_assert(hglrt::detail::trait_base<hglrt::detail::eq_tag, ReflectedNoEqual>::value);
    check_missing_equality(ReflectedNoEqual{1});
    check_missing_equality(hglrt::list<ReflectedNoEqual>{ReflectedNoEqual{1}});

    // TYPE-8: probing Checked's exception specification needs its child's operator.
    check_missing_equality(Wrap<Checked<ReflectedNoEqual>>{{{1}}});
    check_missing_equality(Wrap<CheckedField>{{{{1}}}});
    CHECK(any{Wrap<Checked<i64>>{{1}}} == any{Wrap<Checked<i64>>{{1}}});

    // TYPE-3, TYPE-8: Label stores only its id, so its argument needs no equality.
    CHECK(any{Label<ReflectedNoEqual>{1}} == any{Label<ReflectedNoEqual>{1}});

    // TYPE-6, TYPE-8: indirection alone does not imply a cycle.
    check_missing_equality(IndirectChecked<ReflectedNoEqual>{ReflectedNoEqual{1}});
    // Both structs have the same field type, but only the inner edge closes a cycle.
    check_missing_equality(IndirectChecked<RecursiveNoEqual>{RecursiveNoEqual{}});
    CHECK(any{IndirectChecked<i64>{1}} == any{IndirectChecked<i64>{1}});
    const any cycle = IndirectChecked<StableCyclicA>{StableCyclicA{}};
    CHECK(cycle == any{cycle});

    // TYPE-3, TYPE-8: the stored payload matters regardless of the template signature.
    check_missing_equality(IndexedChecked<ReflectedNoEqual, 1>{ReflectedNoEqual{1}});
    check_missing_equality(DerefChecked<hglrt::recursive<ReflectedNoEqual>>{ReflectedNoEqual{1}});
    check_missing_equality(ParameterAncestor{});
    // TYPE-6, TYPE-8: enter the cycle through each wrapper before the missing operator.
    check_missing_equality(IndexedChecked<ParameterAncestor, 1>{ParameterAncestor{}});
    check_missing_equality(DerefChecked<hglrt::recursive<ParameterAncestor>>{ParameterAncestor{}});
    // TYPE-6, TYPE-8: the peer follows a value argument or is absent
    // from the arguments altogether. Enter through the dependent operator.
    check_missing_equality(ValueFirst<1, P>{P{}});
    check_missing_equality(Outer<i64>{});
    // TYPE-6, TYPE-8: mutable-only and rvalue-only overloads cannot compare
    // the two const lvalues stored in boxes.
    check_missing_equality(Outer<f64>{Inner<f64>{}});
    check_missing_equality(Outer<int>{Inner<int>{}});
    check_missing_equality(Outer<unsigned>{Inner<unsigned>{}});
    // TYPE-6, TYPE-8: list comparisons must not expose the dependent friend.
    check_missing_equality(ByValueInner<i64>{});
    check_missing_equality(ByValueOuter<i64>{ByValueInner<i64>{}});
    // TYPE-6, TYPE-8: the empty link never requests the wrapper's default
    // id. Even a populated link can supply the id explicitly.
    using IdPeer = ByValueInner<std::pair<i64, i64>>;
    check_missing_equality(IdPeer{});
    check_missing_equality(ByValueOuter<std::pair<i64, i64>>{IdPeer{}, 7});
    // TYPE-6, TYPE-8: copying a non-aggregate wrapper needs no field constructor.
    using NonAggregate = ByValueOuter<std::array<i64, 1>>;
    static_assert(!std::is_aggregate_v<NonAggregate>);
    check_missing_equality(ByValueInner<std::array<i64, 1>>{});
    check_missing_equality(NonAggregate{});
    // TYPE-6, TYPE-8: defer a by-value right operand until its peer
    // has been checked, even when the wrapper has a single field.
    using RightWrapper = ByValueOuter<std::optional<i64>>;
    using RightPeer = ByValueInner<std::optional<i64>>;
    static_assert(!hglrt::detail::equality_lookup::check_free<RightWrapper>());
    check_missing_equality(RightPeer{});
    check_missing_equality(RightWrapper{RightPeer{}});
    // TYPE-6, TYPE-8: a final wrapper uses the full field list.
    using FinalRightTag = std::optional<std::optional<i64>>;
    using FinalRightWrapper = ByValueOuter<FinalRightTag>;
    using FinalRightPeer = ByValueInner<FinalRightTag>;
    static_assert(!hglrt::detail::equality_lookup::check_free<FinalRightWrapper>());
    check_missing_equality(FinalRightPeer{});
    check_missing_equality(FinalRightWrapper{FinalRightPeer{}, 7});
    using DeducedPeer = ByValueInner<std::tuple<i64>>;
    check_missing_equality(DeducedPeer{});
    check_missing_equality(ByValueOuter<std::tuple<i64>>{DeducedPeer{}});
    // TYPE-6, TYPE-8: the final wrapper has both pair comparisons and
    // a dependent operator that deduces T from both operands.
    using FinalDeducedPeer = ByValueInner<std::tuple<i64, i64>>;
    check_missing_equality(FinalDeducedPeer{});
    check_missing_equality(ByValueOuter<std::tuple<i64, i64>>{FinalDeducedPeer{}, 7});
    // TYPE-6, TYPE-8: an unrelated overload cannot compare two peers,
    // and checking a peer with a final destructor must not derive from it.
    check_missing_equality(Outer<bool>{Inner<bool>{}});
    // TYPE-6, TYPE-8: the reflected back edge belongs to a base class.
    static_assert(std::same_as<decltype(&Inner<char>::back), decltype(&InnerBaseField::back)>);
    check_missing_equality(Outer<char>{Inner<char>{}});
    // TYPE-8: neither an id nor a pair of all fields can compare two peers.
    check_missing_equality(Outer<short>{Inner<short>{}});
    check_missing_equality(Outer<unsigned short>{Inner<unsigned short>{}});
    // TYPE-6, TYPE-8: pairs, unrelated aggregates and initializer lists
    // all accept braced operands without comparing two peers.
    check_missing_equality(FinalPeer{});
    check_missing_equality(Outer<signed char>{FinalPeer{}, 7});
    check_missing_equality(Outer<char16_t>{AggregatePeer{}});
    check_missing_equality(AggregatePeer{});
    check_missing_equality(ListPeer{});
    check_missing_equality(Outer<wchar_t>{ListPeer{}, 7});
    check_missing_equality(Outer<str>{Inner<str>{}});
    // TYPE-6, TYPE-8: an ordinary member also needs the peer's operator.
    // Entering through the peer must not select the member first.
    check_missing_equality(MemberInner<i64>{});
    check_missing_equality(MemberOuter<i64>{MemberInner<i64>{}});
    const any comparable = Outer<NoEqual>{Inner<NoEqual>{}};
    CHECK(comparable == any{comparable});
    CHECK(comparable != any{Outer<NoEqual>{}});

    using Indexed = IndexedChecked<i64, 1>;
    using Deref = DerefChecked<hglrt::recursive<i64>>;
    CHECK(any{Indexed{1}} == any{Indexed{1}});
    CHECK(any{Deref{1}} == any{Deref{1}});

    // TYPE-6, TYPE-8: the cycle crosses an inline optional and a recursive payload.
    static_assert(hglrt::detail::can_equal<Node>::value);
    CHECK(any{Node{}} == any{Node{}});
    CHECK(any{Edge<Node>{Node{}}} == any{Edge<Node>{Node{}}});

    // TYPE-6, TYPE-8: the missing operator can be on the active ancestor.
    // Entering through a nullable places the back edge on the wrapper.
    check_missing_equality(MissingAncestor{});
    check_missing_equality(Wrap<hglrt::recursive<MissingAncestor>>{MissingAncestor{}});
    check_missing_equality(IndirectChecked<MissingAncestor>{MissingAncestor{}});

    // TYPE-6, TYPE-8: a free operator deduces T from both operands and
    // needs the missing ancestor's equality in its exception specification.
    check_missing_equality(DeducedAncestor{});
    check_missing_equality(DeducedChecked<DeducedAncestor>{DeducedAncestor{}});

    // TYPE-6, TYPE-8: the member template reads the other operand's next.
    const MemberAncestor linked{IndirectChecked<MemberAncestor>{MemberAncestor{}}};
    const auto member = any::box_nullable(hglrt::recursive<MemberAncestor>{linked});
    CHECK(member == any{member});
    CHECK(member != any::box_nullable(hglrt::recursive<MemberAncestor>{MemberAncestor{}}));
    CHECK(any{linked} == any{linked});

    // TYPE-6, TYPE-8: a free template can deduce either operand and read its next.
    const FreeAncestor free_link{IndirectChecked<FreeAncestor>{FreeAncestor{}}};
    const auto free_box = any::box_nullable(hglrt::recursive<FreeAncestor>{free_link});
    CHECK(free_box == any{free_box});
    CHECK(free_box != any::box_nullable(hglrt::recursive<FreeAncestor>{FreeAncestor{}}));
    const LeftAncestor left_link{IndirectChecked<LeftAncestor>{LeftAncestor{}}};
    const auto left_box = any::box_nullable(hglrt::recursive<LeftAncestor>{left_link});
    CHECK(left_box == any{left_box});
    CHECK(left_box != any::box_nullable(hglrt::recursive<LeftAncestor>{LeftAncestor{}}));

    // TYPE-6, TYPE-8: normal lookup prefers the same-type member. The
    // losing template's exception specification needs a different operand.
    const OverloadedAncestor overloaded{IndirectChecked<OverloadedAncestor>{OverloadedAncestor{}}};
    const auto boxed = any::box_nullable(hglrt::recursive<OverloadedAncestor>{overloaded});
    CHECK(boxed == any{boxed});
    CHECK(boxed != any::box_nullable(hglrt::recursive<OverloadedAncestor>{OverloadedAncestor{}}));

    // TYPE-6, TYPE-8: the ordinary free overload wins for real operands.
    // Neither aggregate lookup path may select an unrelated template.
    const auto check_free_overloads = []<class T>() {
        const T link{IndirectChecked<T>{T{}}};
        const auto box = any::box_nullable(hglrt::recursive<T>{link});
        CHECK(box == any{box});
        CHECK(box != any::box_nullable(hglrt::recursive<T>{T{}}));
    };
    check_free_overloads.operator()<FreeOverloads>();
    check_free_overloads.operator()<FinalFreeOverloads>();

    // TYPE-8: a deleted declaration wins overload resolution but cannot be called.
    check_missing_equality(DeletedAncestor{});
    check_missing_equality(Wrap<hglrt::recursive<DeletedAncestor>>{DeletedAncestor{}});
    check_missing_equality(IndirectChecked<DeletedAncestor>{DeletedAncestor{}});

    const any ancestor = ComparableAncestor{IndirectChecked<ComparableAncestor>{ComparableAncestor{}}};
    CHECK(ancestor == any{ancestor});
    CHECK(ancestor != any{ComparableAncestor{}});

    using Comparable = Wrap<hglrt::list<i64>>;
    static_assert(hglrt::detail::can_equal<Comparable>::value);
    const any box = Comparable{{1}};
    CHECK(box == any{Comparable{{1}}});
    CHECK(box != any{Comparable{{2}}});
}

TEST_CASE("TYPE-8: missing hash or equality capabilities inside any fail without inventing one") {
    const any no_hash = NoHash{1};
    CHECK_THROWS_AS(static_cast<void>(no_hash.hash()), hglrt::Failure);
    CHECK(no_hash == any{NoHash{1}});

    // TYPE-8: boxing and cloning do not need a key lookup. Equality does.
    const any set_change = hglrt::set_delta<NoHash>{};
    const any dict_change = hglrt::dict_delta<NoHash, i64>{};
    const any set_copy = set_change;
    const any dict_copy = dict_change;
    CHECK(set_change != dict_change);
    CHECK_THROWS_AS(static_cast<void>(set_change == set_copy), hglrt::Failure);
    CHECK_THROWS_AS(static_cast<void>(dict_change == dict_copy), hglrt::Failure);
    CHECK_THROWS_AS(static_cast<void>(set_change.hash()), hglrt::Failure);
    CHECK_THROWS_AS(static_cast<void>(dict_change.hash()), hglrt::Failure);
    const any mapped = hglrt::dict_delta<str, NoHash>{{{"x", NoHash{1}}}, {}};
    CHECK(mapped == any{mapped});

    const any no_equal = NoEqual{1};
    CHECK(no_equal != any{1});
    CHECK_THROWS_AS(static_cast<void>(no_equal == any{NoEqual{1}}), hglrt::Failure);

    const any list_no_equal = hglrt::list<NoEqual>{NoEqual{1}};
    CHECK(list_no_equal != any{1});
    CHECK_THROWS_AS(static_cast<void>(list_no_equal == any{hglrt::list<NoEqual>{NoEqual{1}}}),
                    hglrt::Failure);

    const any wrap_no_hash = Wrap<NoHash>{NoHash{1}};
    CHECK(wrap_no_hash == any{Wrap<NoHash>{NoHash{1}}});
    CHECK_THROWS_AS(static_cast<void>(wrap_no_hash.hash()), hglrt::Failure);
}
