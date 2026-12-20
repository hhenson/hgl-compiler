// Unit tests of boxed `any` and `any?` (any.h; TYPE-1, TYPE-8, TYPE-14).
#include <hglrt/any.h>
#include <hglrt/collections.h>
#include <hglrt/failure.h>
#include <hglrt/parent_order.h>

#include <doctest/doctest.h>

#include <array>
#include <concepts>
#include <cstdint>
#include <limits>
#include <memory>
#include <optional>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>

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

struct NoHash {
    i64 value;

    friend bool operator==(const NoHash&, const NoHash&) = default;
};

struct NoEqual {
    i64 value;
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

} // namespace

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

TEST_CASE("TYPE-8: missing hash or equality capabilities inside any fail without inventing one") {
    const any no_hash = NoHash{1};
    CHECK_THROWS_AS(static_cast<void>(no_hash.hash()), hglrt::Failure);
    CHECK(no_hash == any{NoHash{1}});

    const any no_equal = NoEqual{1};
    CHECK(no_equal != any{1});
    CHECK_THROWS_AS(static_cast<void>(no_equal == any{NoEqual{1}}), hglrt::Failure);
}
