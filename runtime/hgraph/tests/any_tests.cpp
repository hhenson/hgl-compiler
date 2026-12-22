// Unit tests of boxed `any` and `any?` (any.h; TYPE-1, TYPE-8, TYPE-14).
#include <hglrt/any.h>
#include <hglrt/collections.h>
#include <hglrt/failure.h>
#include <hglrt/parent_order.h>

#include <doctest/doctest.h>

#include <array>
#include <concepts>
#include <cstdint>
#include <expected>
#include <limits>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace {

using hglrt::any;
using hglrt::f64;
using hglrt::i64;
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

struct BoxedField {
    any value;

    friend bool operator==(const BoxedField&, const BoxedField&) = default;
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

    friend bool operator==(const CheckedField&, const CheckedField&) = default;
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

template <int N, class T>
struct ValueFirst {
    hglrt::recursive<T> value;

    friend bool operator==(const ValueFirst& a, const ValueFirst& b)
        noexcept(noexcept(*a.value == *b.value)) {
        return a.value == b.value;
    }
};

struct ValueFirstAncestor {
    hglrt::recursive<ValueFirst<1, ValueFirstAncestor>> next;
};

struct DeletedValueFirstAncestor {
    hglrt::recursive<ValueFirst<1, DeletedValueFirstAncestor>> next;

    friend bool operator==(const DeletedValueFirstAncestor&, const DeletedValueFirstAncestor&) = delete;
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

template <class T>
struct Inner {
    hglrt::recursive<Outer<T>> back;
};

struct MissingAncestor {
    hglrt::recursive<IndirectChecked<MissingAncestor>> next;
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

    std::shared_ptr<const of_> held_;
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

struct CyclicB;

struct CyclicA {
    hglrt::recursive<CyclicB> b;

    friend bool operator==(const CyclicA&, const CyclicA&) = default;
};

struct CyclicB {
    hglrt::recursive<CyclicA> a;
    f64 f = 0.0;

    friend bool operator==(const CyclicB&, const CyclicB&) = default;
};

struct StableCyclicB;

struct StableCyclicA {
    hglrt::recursive<StableCyclicB> b;

    friend bool operator==(const StableCyclicA&, const StableCyclicA&) = default;
};

struct StableCyclicB {
    hglrt::recursive<StableCyclicA> a;
    i64 n = 0;

    friend bool operator==(const StableCyclicB&, const StableCyclicB&) = default;
};

struct CyclicAnyB;

struct CyclicAnyA {
    hglrt::recursive<CyclicAnyB> b;

    friend bool operator==(const CyclicAnyA&, const CyclicAnyA&) = default;
};

struct CyclicAnyB {
    hglrt::recursive<CyclicAnyA> a;
    any payload;

    friend bool operator==(const CyclicAnyB&, const CyclicAnyB&) = default;
};

struct AbstractQuote {
    struct of_ : hglrt::held_value {
        [[nodiscard]] virtual const f64& price() const = 0;
    };
    std::shared_ptr<const of_> held_;
};

template <int Level, int Branch, bool WithFloat>
struct Diamond;

template <bool WithFloat>
struct Diamond<0, 0, WithFloat> {
    std::conditional_t<WithFloat, f64, i64> leaf = {};

    friend bool operator==(const Diamond&, const Diamond&) = default;
};

template <bool WithFloat>
struct Diamond<0, 1, WithFloat> {
    i64 leaf = 0;

    friend bool operator==(const Diamond&, const Diamond&) = default;
};

template <int Level, int Branch, bool WithFloat>
struct Diamond {
    hglrt::list<Diamond<Level - 1, 0, WithFloat>> left;
    hglrt::list<Diamond<Level - 1, 1, WithFloat>> right;

    friend bool operator==(const Diamond&, const Diamond&) = default;
};

} // namespace

template <>
struct hglrt::abstract_fields<AbstractQuote> {
    using types = std::tuple<f64>;
};

template <bool WithFloat>
struct hglrt::fields<Diamond<0, 0, WithFloat>> {
    static constexpr auto members = std::tuple{&Diamond<0, 0, WithFloat>::leaf};
};

template <bool WithFloat>
struct hglrt::fields<Diamond<0, 1, WithFloat>> {
    static constexpr auto members = std::tuple{&Diamond<0, 1, WithFloat>::leaf};
};

template <int Level, int Branch, bool WithFloat>
struct hglrt::fields<Diamond<Level, Branch, WithFloat>> {
    static constexpr auto members = std::tuple{&Diamond<Level, Branch, WithFloat>::left,
                                               &Diamond<Level, Branch, WithFloat>::right};
};

template <int Level, int Branch, bool WithFloat>
struct std::hash<Diamond<Level, Branch, WithFloat>> {
    std::size_t operator()(const Diamond<Level, Branch, WithFloat>& value) const {
        return ::hglrt::hash_of(value);
    }
};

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
struct hglrt::fields<CyclicA> {
    static constexpr auto members = std::tuple{&CyclicA::b};
};

template <>
struct hglrt::fields<CyclicB> {
    static constexpr auto members = std::tuple{&CyclicB::a, &CyclicB::f};
};

template <>
struct std::hash<CyclicA> {
    std::size_t operator()(const CyclicA& value) const { return ::hglrt::hash_of(value.b); }
};

template <>
struct std::hash<CyclicB> {
    std::size_t operator()(const CyclicB& value) const {
        return ::hglrt::detail::combined(::hglrt::hash_of(value.a), ::hglrt::hash_of(value.f));
    }
};

template <>
struct hglrt::fields<StableCyclicA> {
    static constexpr auto members = std::tuple{&StableCyclicA::b};
};

template <>
struct hglrt::fields<StableCyclicB> {
    static constexpr auto members = std::tuple{&StableCyclicB::a, &StableCyclicB::n};
};

template <>
struct hglrt::type_named<StableCyclicA> {
    static constexpr std::string_view name = "A";
    static constexpr std::array<std::string_view, 1> fields{"b"};
    static constexpr bool delta = false;
};

template <>
struct hglrt::type_named<StableCyclicB> {
    static constexpr std::string_view name = "B";
    static constexpr std::array<std::string_view, 2> fields{"a", "n"};
    static constexpr bool delta = false;
};

template <>
struct std::hash<StableCyclicA> {
    std::size_t operator()(const StableCyclicA& value) const { return ::hglrt::hash_of(value.b); }
};

template <>
struct std::hash<StableCyclicB> {
    std::size_t operator()(const StableCyclicB& value) const {
        return ::hglrt::detail::combined(::hglrt::hash_of(value.a), ::hglrt::hash_of(value.n));
    }
};

template <>
struct hglrt::fields<CyclicAnyA> {
    static constexpr auto members = std::tuple{&CyclicAnyA::b};
};

template <>
struct hglrt::fields<CyclicAnyB> {
    static constexpr auto members = std::tuple{&CyclicAnyB::a, &CyclicAnyB::payload};
};

template <>
struct std::hash<CyclicAnyA> {
    std::size_t operator()(const CyclicAnyA& value) const { return ::hglrt::hash_of(value.b); }
};

template <>
struct std::hash<CyclicAnyB> {
    std::size_t operator()(const CyclicAnyB& value) const {
        return ::hglrt::detail::combined(::hglrt::hash_of(value.a), ::hglrt::hash_of(value.payload));
    }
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

template <int N, class T>
struct hglrt::fields<ValueFirst<N, T>> {
    static constexpr auto members = std::tuple{&ValueFirst<N, T>::value};
};

template <>
struct hglrt::fields<ValueFirstAncestor> {
    static constexpr auto members = std::tuple{&ValueFirstAncestor::next};
};

template <>
struct hglrt::fields<DeletedValueFirstAncestor> {
    static constexpr auto members = std::tuple{&DeletedValueFirstAncestor::next};
};

template <class T>
struct hglrt::fields<Outer<T>> {
    static constexpr auto members = std::tuple{&Outer<T>::value};
};

template <class T>
struct hglrt::fields<Inner<T>> {
    static constexpr auto members = std::tuple{&Inner<T>::back};
};

template <>
struct hglrt::fields<MissingAncestor> {
    static constexpr auto members = std::tuple{&MissingAncestor::next};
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
struct hglrt::fields<BoxedField> {
    static constexpr auto members = std::tuple{&BoxedField::value};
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

TEST_CASE("TYPE-8: any keeps exact contained type and normalizes signed integer literals to i64") {
    static_assert(!std::is_constructible_v<any, std::nullopt_t>);
    static_assert(!std::is_constructible_v<any, std::optional<any>>);
    static_assert(!std::is_constructible_v<any, std::optional<i64>>);
    static_assert(!std::is_constructible_v<any, const char*>);
    static_assert(!std::is_constructible_v<any, std::nullptr_t>);
    static_assert(std::is_constructible_v<std::optional<any>, int>);
    static_assert(std::copy_constructible<any>);
    static_assert(std::equality_comparable<any>);
    static_assert(std::same_as<hglrt::delta_t<any>, any>);
    static_assert(std::same_as<hglrt::delta_t<std::optional<any>>, hglrt::nullable_delta<any, any>>);

    const any from_int = 1;
    const any from_i64 = i64{1};
    const any from_long = 1L;
    const any from_min = std::numeric_limits<i64>::min();
    const any from_float = 1.0;
    const any from_bool = true;
    const any from_text = str{"1"};

    CHECK(from_int.has_value());
    CHECK(from_int.type() == typeid(i64));
    CHECK(from_long.type() == typeid(i64));
    CHECK(from_min.type() == typeid(i64));
    CHECK(from_int.get_if<i64>() != nullptr);
    CHECK(*from_int.get_if<i64>() == 1);
    CHECK(from_int.get_if<f64>() == nullptr);
    CHECK(from_int == from_i64);
    CHECK(from_int == from_long);

    CHECK(from_float.type() == typeid(f64));
    CHECK(from_bool.type() == typeid(bool));
    CHECK(from_text.type() == typeid(str));

    // TYPE-8: boxing adds no numeric conversion; equality across contained types is false.
    CHECK(from_int != from_float);
    CHECK(from_int != from_bool);
    CHECK(from_int != from_text);
    CHECK(any{0} != any{false});
    CHECK(any{0} != any{0.0});

    // Container types keep their exact element type and fixed/growing distinction.
    const any list_i64 = hglrt::list<i64>{1};
    const any list_f64 = hglrt::list<f64>{1.0};
    const any fixed_i64 = std::array<i64, 1>{1};
    CHECK(list_i64 != list_f64);
    CHECK(list_i64 != fixed_i64);
    CHECK(list_i64 == any{hglrt::list<i64>{1}});
}

TEST_CASE("TYPE-8, NUM-5: equality respects IEEE 754 rules inside any") {
    const f64 nan = std::numeric_limits<f64>::quiet_NaN();
    CHECK(any{0.0} == any{-0.0});
    CHECK(hglrt::hash_of(any{0.0}) == hglrt::hash_of(any{-0.0}));
    CHECK(any{nan} != any{nan});
    CHECK_FALSE(any{nan} == any{nan});
    CHECK_FALSE(any{hglrt::list<f64>{nan}} == any{hglrt::list<f64>{nan}});
    CHECK_FALSE(any{hglrt::dict_of<str, f64>({{str{"x"}, nan}})} ==
                any{hglrt::dict_of<str, f64>({{str{"x"}, nan}})});
}

TEST_CASE("TYPE-8, TYPE-14: empty box, populated box and null any? remain distinct") {
    const any empty;
    const any empty_copy = empty;
    const any zero = 0;
    const any flag = false;
    const any blank = str{""};

    CHECK_FALSE(empty.has_value());
    CHECK(empty.type() == typeid(void));
    CHECK(empty == empty_copy);
    CHECK(empty != zero);
    CHECK(zero != empty);
    CHECK(empty != flag);
    CHECK(empty != blank);
    CHECK(empty.text() == "any()");
    CHECK(hglrt::type_name<any>() == "any");
    CHECK(hglrt::type_name<std::optional<any>>() == "any?");
    CHECK(hglrt::text_of(zero) == "0");
    CHECK(hglrt::text_of(any{1.0}) == "1.0");

    const std::optional<any> absent = std::nullopt;
    const std::optional<any> present_empty = empty;
    const std::optional<any> present_one = 1;
    CHECK(absent != present_empty);
    CHECK(absent != present_one);
    CHECK(present_empty != present_one);
    CHECK(present_empty.has_value());
    CHECK_FALSE(present_empty->has_value());
    CHECK(present_one.has_value());
    CHECK(*present_one == any{i64{1}});

    // Copying a boxed value copies into a new box rather than double-boxing.
    const any copy_of_one = *present_one;
    CHECK(copy_of_one.type() == typeid(i64));
    CHECK(copy_of_one == any{1});
}

TEST_CASE("TYPE-8: copying any and containers of any preserves independent owned children") {
    const any original = hglrt::list<any>{hglrt::list<i64>{1, 2}, str{"a"}};
    any copied = original;
    auto& outer = *const_cast<hglrt::list<any>*>(copied.get_if<hglrt::list<any>>());
    auto& inner = *const_cast<hglrt::list<i64>*>(outer[0].get_if<hglrt::list<i64>>());
    inner.push_back(3);

    const auto* orig_outer = original.get_if<hglrt::list<any>>();
    REQUIRE(orig_outer != nullptr);
    const auto* orig_inner = (*orig_outer)[0].get_if<hglrt::list<i64>>();
    REQUIRE(orig_inner != nullptr);
    CHECK(orig_inner->size() == 2);
    CHECK(inner.size() == 3);
    CHECK(original != copied);

    // Self-assignment leaves the owned value intact.
    any self = hglrt::list<i64>{7, 8};
    any& alias = self;
    self = alias;
    CHECK(self == any{hglrt::list<i64>{7, 8}});
}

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

TEST_CASE("TYPE-8, ERR-2: boxed result text needs no name for a void success") {
    using void_result = std::expected<void, hglrt::error>;
    static_assert(hglrt::detail::can_text<void_result>::value);
    static_assert(!hglrt::detail::can_text<std::expected<void, BoxedField>>::value);
    const any success = void_result{};
    const any failure = void_result{std::unexpect, hglrt::make_error("broken")};
    CHECK(success.text() == "ok()");
    CHECK(failure.text() == R"(err(error(message: "broken")))");
}

TEST_CASE("TYPE-8, ERR-2: boxed tuples and collections render results without naming them") {
    using result = std::expected<void, hglrt::error>;
    using pair = std::tuple<i64, result>;
    static_assert(!hglrt::detail::has_hgl_name<pair>::value);
    static_assert(!hglrt::detail::can_text<std::tuple<i64, BoxedField>>::value);
    const any tuple = pair{1, result{}};
    CHECK(tuple.text() == "(1, ok())");

    // TYPE-10, TYPE-14: the same child check applies through a nullable.
    const any list = hglrt::list<std::optional<result>>{result{}, std::nullopt};
    CHECK(list.text() == "[ok(), null]");
    static_assert(hglrt::detail::can_text<std::array<result, 1>>::value);
    static_assert(hglrt::detail::can_text<hglrt::recursive<result>>::value);
    static_assert(hglrt::detail::can_text<hglrt::set<result>>::value);
    static_assert(hglrt::detail::can_text<hglrt::dict<i64, result>>::value);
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
    // TYPE-6, TYPE-8: enter through the dependent operator, before the missing peer.
    check_missing_equality(IndexedChecked<ParameterAncestor, 1>{ParameterAncestor{}});
    check_missing_equality(DerefChecked<hglrt::recursive<ParameterAncestor>>{ParameterAncestor{}});
    check_missing_equality(ValueFirst<1, ValueFirstAncestor>{ValueFirstAncestor{}});
    check_missing_equality(ValueFirst<1, DeletedValueFirstAncestor>{DeletedValueFirstAncestor{}});
    check_missing_equality(Outer<i64>{});
    using Indexed = IndexedChecked<i64, 1>;
    using Deref = DerefChecked<hglrt::recursive<i64>>;
    using First = ValueFirst<1, i64>;
    CHECK(any{Indexed{1}} == any{Indexed{1}});
    CHECK(any{Deref{1}} == any{Deref{1}});
    CHECK(any{First{1}} == any{First{1}});

    // TYPE-6, TYPE-8: the cycle crosses an inline optional and a recursive payload.
    static_assert(hglrt::detail::can_equal<Node>::value);
    CHECK(any{Node{}} == any{Node{}});
    CHECK(any{Edge<Node>{Node{}}} == any{Edge<Node>{Node{}}});

    // TYPE-6, TYPE-8: the missing operator can be on the active ancestor.
    // Entering through a nullable places the back edge on the wrapper.
    check_missing_equality(MissingAncestor{});
    check_missing_equality(Wrap<hglrt::recursive<MissingAncestor>>{MissingAncestor{}});
    check_missing_equality(IndirectChecked<MissingAncestor>{MissingAncestor{}});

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

TEST_CASE("TYPE-8: list<bool> proxies materialize bool and cv-qualified get_if strips cv") {
    hglrt::list<bool> flags = {true};
    const any boxed = flags[0];
    const std::optional<any> opt_boxed = flags[0];
    const std::vector<bool>::const_reference cref = flags[0];
    const any from_cref = cref;

    flags[0] = false;
    flags.resize(128, false);
    CHECK(boxed.type() == typeid(bool));
    CHECK(boxed == boxed);
    CHECK(boxed == any{true});
    CHECK(boxed != any{false});
    CHECK(opt_boxed.has_value());
    CHECK(*opt_boxed == any{true});
    CHECK(from_cref.type() == typeid(bool));
    CHECK(from_cref == any{true});

    const any one = 1;
    CHECK(one.get_if<const i64>() != nullptr);
    CHECK(*one.get_if<const i64>() == 1);
    CHECK(one.get_if<volatile i64>() != nullptr);
    CHECK(*one.get_if<volatile i64>() == 1);
    CHECK(one.get_if<const f64>() == nullptr);
}

TEST_CASE("TYPE-8, TYPE-18: type_value, nullable_delta<any, any>, and dicts of any work") {
    const hglrt::type_value int_type{"i64", "i64"};
    const any boxed_type = int_type;
    CHECK(boxed_type.text() == "i64");
    CHECK(hglrt::type_name<hglrt::type_value>() == "Type");
    CHECK(hglrt::hash_of(boxed_type) ==
          hglrt::detail::combined(typeid(hglrt::type_value).hash_code(),
                                  std::hash<str>{}(int_type.identity)));

    const std::optional<hglrt::nullable_delta<any, any>> opt_delta =
        hglrt::nullable_delta<any, any>{std::optional<any>{1}};
    CHECK(opt_delta.has_value());
    CHECK(*opt_delta->value == any{1});

    const auto by_any = hglrt::dict_of<any, i64>({{1, 10}, {str{"1"}, 20}});
    CHECK(hglrt::entry_at(by_any, any{1}) == 10);
    CHECK(hglrt::entry_at(by_any, any{str{"1"}}) == 20);

    const auto to_any = hglrt::dict_of<str, any>({{str{"a"}, 1}, {str{"b"}, 1.0}});
    CHECK(hglrt::entry_at(to_any, str{"a"}) != hglrt::entry_at(to_any, str{"b"}));
}

TEST_CASE("TYPE-1: recursive structs detect absent f64 cycles and terminate on stable cycles") {
    hglrt::set<any> unstable;
    try {
        unstable.insert(CyclicA{});
        FAIL("expected key.unstable");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == hglrt::codes::key_unstable);
    }

    hglrt::set<any> stable;
    stable.insert(StableCyclicA{});
    stable.insert(CyclicAnyA{});
    CHECK(stable.size() == 2);

    CyclicAnyA filled;
    filled.b = CyclicAnyB{hglrt::recursive<CyclicAnyA>{}, any{1.0}};
    try {
        stable.insert(filled);
        FAIL("expected key.unstable");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == hglrt::codes::key_unstable);
    }
}

TEST_CASE("TYPE-1, TYPE-8: abstract_fields catches empty lists and diamond graphs avoid blow-up") {
    static_assert(hglrt::detail::type_holds_f64<hglrt::list<AbstractQuote>>::value);
    hglrt::set<any> abstract_set;
    try {
        abstract_set.insert(hglrt::list<AbstractQuote>{});
        FAIL("expected key.unstable");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == hglrt::codes::key_unstable);
    }

    // 25 levels x 2 branches = 2^24 paths; one operator check per distinct type.
    using HotDiamond = Diamond<24, 0, true>;
    using ColdDiamond = Diamond<24, 0, false>;
    static_assert(hglrt::detail::type_holds_f64<HotDiamond>::value);
    static_assert(!hglrt::detail::type_holds_f64<ColdDiamond>::value);
    static_assert(hglrt::detail::can_equal<ColdDiamond>::value);
    static_assert(hglrt::detail::can_hash<ColdDiamond>::value);

    const any hot_box = HotDiamond{};
    const any cold_box = ColdDiamond{};
    CHECK(hot_box.holds_f64());
    CHECK_FALSE(cold_box.holds_f64());
}
