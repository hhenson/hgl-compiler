// Unit tests of boxed `any` and `any?` (any.h; TYPE-1, TYPE-8, TYPE-14).
#include "any_types.h"

#include <array>
#include <concepts>
#include <expected>
#include <limits>
#include <optional>
#include <tuple>
#include <type_traits>
#include <vector>

using namespace hglrt_any_test;

namespace {

using hglrt::str;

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

} // namespace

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

TEST_CASE("TYPE-8, TYPE-11, TYPE-16b: boxed deltas keep bounds erased by sample lists") {
    using Change = hglrt::list_delta<hglrt::list<hglrt::list<i64>>, i64>;
    const any two = any::box_typed<"delta<list<rolling_window<i64,2,2>>>">(Change{});
    const any three = any::box_typed<"delta<list<rolling_window<i64,3,3>>>">(Change{});
    const any copy = two;
    CHECK(two != three);
    CHECK_FALSE(two.identical_to(three));
    CHECK(copy == two);
    CHECK(copy.identical_to(two));
    CHECK(copy.hash() == two.hash());
    CHECK(copy.identity_hash() == two.identity_hash());
    CHECK(copy.get_if<Change>() != nullptr);

    // TYPE-14: only a present payload becomes a box.
    const auto present = any::box_present<"delta<list<rolling_window<i64,2,2>>>">(std::optional{Change{}});
    const auto absent = any::box_present<"delta<list<rolling_window<i64,2,2>>>">(std::optional<Change>{});
    REQUIRE(present.has_value());
    CHECK(*present == two);
    CHECK(*present != three);
    CHECK_FALSE(absent.has_value());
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

TEST_CASE("TYPE-8, TYPE-14, GEN-5k: whole nullable boxes and optional boxes") {
    const auto absent = any::box_nullable(std::optional<i64>{});
    const auto present = any::box_nullable(std::optional<i64>{7});
    REQUIRE(absent.get_if<std::optional<i64>>() != nullptr);
    CHECK_FALSE(absent.get_if<std::optional<i64>>()->has_value());
    CHECK(absent != any{});
    CHECK(present != any{7});
    CHECK(present == any::box_nullable(std::optional<i64>{7}));

    const hglrt::recursive<StableCyclicA> missing;
    const hglrt::recursive<StableCyclicA> link = StableCyclicA{};
    const std::optional<any> empty = missing;
    const std::optional<any> boxed = link;
    CHECK_FALSE(empty.has_value());
    REQUIRE(boxed.has_value());
    CHECK(boxed->get_if<StableCyclicA>() != nullptr);
}

TEST_CASE("TYPE-8, TYPE-16g.3: implicit boxed deltas preserve optional absence") {
    using change = hglrt::nullable_delta<any, any>;
    const change published = i64{7};
    const std::optional<change> update = i64{7};
    const std::optional<change> omitted = std::optional<any>{};
    const std::optional<change> present = std::optional<any>{false};
    REQUIRE(published.value.has_value());
    CHECK(*published.value == any{7});
    REQUIRE(update.has_value());
    CHECK(*update == published);
    CHECK_FALSE(omitted.has_value());
    REQUIRE(present.has_value());
    REQUIRE(present->value.has_value());
    CHECK(*present->value == any{false});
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
        hglrt::nullable_delta<any, any>::of(std::optional<any>{1});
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

TEST_CASE("TYPE-1, TYPE-8: a diamond graph that holds an f64 avoids blow-up") {
    // As many levels and branches as the one that holds none.
    using HotDiamond = Diamond<24, 0, true>;
    static_assert(hglrt::detail::type_holds_f64<HotDiamond>::value);

    const any hot_box = HotDiamond{};
    CHECK(hot_box.holds_f64());
}
