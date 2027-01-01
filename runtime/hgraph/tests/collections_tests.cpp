// Unit tests of sets, dictionaries, structs, abstract structs and their deltas
// as values (collections.h), and the order of two values of an abstract struct
// (parent_order.h).
#include <hglrt/collection_operations.h>
#include <hglrt/collections.h>
#include <hglrt/parent_order.h>

#include <doctest/doctest.h>

#include <array>
#include <limits>
#include <memory>
#include <optional>
#include <source_location>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>

namespace {

using hglrt::f64;
using hglrt::i64;
using hglrt::str;

/// A struct as the compiler writes one: an aggregate with HGL's equality.
struct Point {
    f64 x;
    f64 y;

    friend bool operator==(const Point&, const Point&) = default;
};

/// An abstract struct with one field, as the compiler writes one.
class Shape {
  public:
    struct of_ : hglrt::held_value {
        [[nodiscard]] virtual const i64& id() const = 0;
        [[nodiscard]] virtual i64& id_place_() = 0;
    };
    template <class S>
    struct as_ final : hglrt::held_as<of_, S> {
        using hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] const i64& id() const override { return this->held_.id; }
        [[nodiscard]] i64& id_place_() override { return this->held_.id; }
        [[nodiscard]] std::shared_ptr<hglrt::held_value> copy_() const override {
            return std::make_shared<as_>(this->held_);
        }
    };

    Shape() = default;
    template <class S>
        requires hglrt::inherits<S, Shape>
    Shape(S value) : held_{std::make_shared<as_<S>>(std::move(value))} {}

    [[nodiscard]] const i64& id() const { return held_->id(); }
    [[nodiscard]] i64& id_place_() { return hglrt::owned(held_).id_place_(); }
    friend bool operator==(const Shape& lhs, const Shape& rhs) { return lhs.held_->equal_(*rhs.held_); }

    hglrt::shared_held<of_> held_;
};

/// Two structs that inherit from `Shape`.
struct Round {
    i64 id;
    f64 radius;

    friend bool operator==(const Round&, const Round&) = default;
};
struct Square {
    i64 id;
    f64 side;

    friend bool operator==(const Square&, const Square&) = default;
};
/// A subtype whose Boolean list can expose proxy references.
struct Flags {
    i64 id;
    hglrt::list<bool> bits;

    friend bool operator==(const Flags&, const Flags&) = default;
};

/// A struct that inherits from `Shape` with a field that has no order.
struct Marked {
    i64 id;
    std::optional<i64> mark;

    friend bool operator==(const Marked&, const Marked&) = default;
};

/// A struct that inherits from `Shape` with a set's and a dictionary's delta,
/// each a type of its own with no order (TYPE-16b).
struct Changed {
    i64 id;
    hglrt::set_delta<i64> moved;
    hglrt::dict_delta<str, i64> booked;

    friend bool operator==(const Changed&, const Changed&) = default;
};

/// A struct's delta as the compiler writes one, named a delta (`type_named`).
/// Only its classification is checked, so it declares no `==`.
struct PointDelta {
    f64 x;
};

/// A struct that holds itself through a list (TYPE-6).
struct Tree {
    i64 value;
    hglrt::list<Tree> children;

    friend bool operator==(const Tree&, const Tree&) = default;
};

/// A struct that inherits from `Shape` and leads back to itself, once ahead
/// of the field that has no order and once after it (hgl-compiler#1509).
enum class Leaning { left, right };
struct Branch {
    hglrt::list<Branch> before;
    Leaning kind;
    hglrt::list<Branch> after;

    friend bool operator==(const Branch&, const Branch&) = default;
};

} // namespace

template <>
struct hglrt::fields<Point> {
    static constexpr auto members = std::tuple{&Point::x, &Point::y};
};
template <>
struct hglrt::fields<Round> {
    static constexpr auto members = std::tuple{&Round::id, &Round::radius};
};
template <>
struct hglrt::type_named<Round> {
    static constexpr std::string_view name = "Round";
    static constexpr std::array<std::string_view, 2> fields{"id", "radius"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::fields<Square> {
    static constexpr auto members = std::tuple{&Square::id, &Square::side};
};
template <>
struct hglrt::fields<Flags> {
    static constexpr auto members = std::tuple{&Flags::id, &Flags::bits};
};
template <>
struct hglrt::parents<Flags> {
    using type = std::tuple<Shape>;
};
template <>
struct hglrt::fields<Marked> {
    static constexpr auto members = std::tuple{&Marked::id, &Marked::mark};
};
template <>
struct hglrt::fields<Changed> {
    static constexpr auto members = std::tuple{&Changed::id, &Changed::moved, &Changed::booked};
};
template <>
struct hglrt::fields<PointDelta> {
    static constexpr auto members = std::tuple{&PointDelta::x};
};
template <>
struct hglrt::type_named<PointDelta> {
    // `named_delta` reads `delta` alone.
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<Tree> {
    static constexpr auto members = std::tuple{&Tree::value, &Tree::children};
};
template <>
struct hglrt::fields<Branch> {
    static constexpr auto members = std::tuple{&Branch::before, &Branch::kind, &Branch::after};
};
template <>
struct hglrt::parents<Marked> {
    using type = std::tuple<Shape>;
};
template <>
struct hglrt::parents<Changed> {
    using type = std::tuple<Shape>;
};
template <>
struct hglrt::parents<Round> {
    using type = std::tuple<Shape>;
};
template <>
struct hglrt::parents<Square> {
    using type = std::tuple<Shape>;
};

TEST_CASE("GEN-13, TYPE-10, TYPE-14: a named list keeps absent rows and fixes present ones") {
    using Row = hglrt::list<Point>;
    using Fixed = std::array<Point, 1>;
    using Rows = hglrt::list<std::optional<Fixed>>;
    const Point point{4.0, 5.0};
    const hglrt::list<std::optional<Row>> source{std::nullopt, Row{point}};
    const auto rows = hglrt::sized_constant<Rows>(source);
    REQUIRE(rows.size() == 2);
    CHECK_FALSE(rows[0].has_value());
    REQUIRE(rows[1].has_value());
    CHECK((*rows[1])[0] == point);
    using Empty = std::array<Point, 0>;
    CHECK(hglrt::sized_constant<Empty>(Row{}).empty());
}

TEST_CASE("FN-3, NUM-2: configuration identity follows fields and keys through a box") {
    using hglrt::detail::identical;
    using hglrt::detail::identity_hash;
    using Book = hglrt::dict<i64, std::array<Point, 1>>;
    const auto nan = std::numeric_limits<f64>::quiet_NaN();
    Book left{{1, std::array{Point{nan, 0.0}}}, {2, std::array{Point{1.0, 2.0}}}};
    Book right{{2, std::array{Point{1.0, 2.0}}}, {1, std::array{Point{-nan, 0.0}}}};
    CHECK(identical(hglrt::any{left}, hglrt::any{right}));
    CHECK(identity_hash(hglrt::any{left}) == identity_hash(hglrt::any{right}));
    right.at(1)[0].y = -0.0;
    CHECK(identity_hash(hglrt::any{left}) != identity_hash(hglrt::any{right}));
    CHECK(identity_hash(hglrt::list<i64>{1, 2}) != identity_hash(hglrt::list<i64>{2, 1}));
    CHECK_FALSE(identical(hglrt::any{left}, hglrt::any{right}));
    CHECK(identical(hglrt::set<f64>{nan, 1.0}, hglrt::set<f64>{1.0, -nan}));
    CHECK_FALSE(identical(hglrt::set<f64>{0.0}, hglrt::set<f64>{-0.0}));
}

TEST_CASE("a set holds each member once and is equal whatever the order (TYPE-14, OPS-2)") {
    const hglrt::set<i64> made{3, 1, 2, 1};
    CHECK(made.size() == 3);
    CHECK(made == hglrt::set<i64>{1, 2, 3});
    CHECK(made != hglrt::set<i64>{1, 2});
    CHECK(made != hglrt::set<i64>{1, 2, 4});
    CHECK(hglrt::set<str>{} == hglrt::set<str>{});
    CHECK(hglrt::hash_of(made) == hglrt::hash_of(hglrt::set<i64>{1, 2, 3}));
    const hglrt::set<hglrt::set<i64>> nested{{1, 2}, {2, 1}, {3}};
    CHECK(nested.size() == 2);
    CHECK(nested.contains(hglrt::set<i64>{2, 1}));
}

TEST_CASE("a key is told apart by == (OPS-2, NUM-5): the two zeros are one, a NaN is no key's") {
    const f64 nan = std::numeric_limits<f64>::quiet_NaN();
    hglrt::set<f64> made{0.0, -0.0, nan};
    CHECK(made.size() == 2);
    CHECK(made.contains(0.0));
    CHECK(made.contains(-0.0));
    CHECK(hglrt::hash_of(0.0) == hglrt::hash_of(-0.0));
    // A NaN is equal to no value, itself included: no read finds it, a
    // second is a member of its own, and a set that holds one is not equal
    // to itself, as `==` has it inside a value.
    CHECK_FALSE(made.contains(nan));
    made.insert(nan);
    CHECK(made.size() == 3);
    CHECK_FALSE(made == made);
    // A key that holds an f64 at any depth.
    hglrt::set<std::tuple<f64, i64>> tuples{{-0.0, 2}, {0.0, 2}};
    CHECK(tuples.size() == 1);
    CHECK_FALSE(tuples.contains({nan, 2}));
    CHECK(hglrt::hash_of(std::tuple<f64, i64>{-0.0, 2}) == hglrt::hash_of(std::tuple<f64, i64>{0.0, 2}));
}

TEST_CASE("a dictionary is equal where its keys are and each value is equal (OPS-2)") {
    const hglrt::dict<str, i64> book{{"a", 1}, {"b", 2}};
    CHECK(book == hglrt::dict<str, i64>{{"b", 2}, {"a", 1}});
    CHECK(hglrt::hash_of(book) == hglrt::hash_of(hglrt::dict<str, i64>{{"b", 2}, {"a", 1}}));
    CHECK(book != hglrt::dict<str, i64>{{"a", 1}, {"b", 3}});
    CHECK(book != hglrt::dict<str, i64>{{"a", 1}, {"c", 2}});
    const hglrt::set<hglrt::dict<str, i64>> keyed{book, {{"b", 2}, {"a", 1}}};
    CHECK(keyed.size() == 1);
    // NUM-5 holds inside a value: a dictionary that holds a NaN is not equal
    // to itself.
    const hglrt::dict<i64, f64> odd{{1, std::numeric_limits<f64>::quiet_NaN()}};
    CHECK_FALSE(odd == odd);
}

TEST_CASE("a dictionary is made of its entries in the order written (EXPR-9)") {
    const auto book = hglrt::dict_of<str, i64>({{"a", 1}, {"b", 2}});
    CHECK(book.size() == 2);
    CHECK(hglrt::entry_at(book, "a") == 1);
    CHECK(hglrt::entry_at(book, "b") == 2);
    // Where the compiler does not see that two keys are one, the value
    // written last is the one held: `[key: 1, "a": 2]` for a key that is
    // "a" holds 2 under it.
    const str key = "a";
    const auto overwritten = hglrt::dict_of<str, i64>({{key, 1}, {"a", 2}});
    CHECK(overwritten.size() == 1);
    CHECK(hglrt::entry_at(overwritten, "a") == 2);
    const auto repeated = hglrt::dict_of<str, i64>({{"a", 1}, {"a", 2}, {"a", 3}});
    CHECK(repeated.size() == 1);
    CHECK(hglrt::entry_at(repeated, "a") == 3);
}

TEST_CASE("EXPR-7, ERR-6, TIME-7: a temporary dictionary yields an owned entry") {
    using Book = hglrt::dict<i64, str>;
    static_assert(std::is_same_v<decltype(hglrt::entry_at(std::declval<Book&&>(), 0)), str>);
    static_assert(std::is_same_v<decltype(hglrt::entry_at(std::declval<const Book&&>(), 0)), str>);
    static_assert(std::is_same_v<decltype(hglrt::entry_at(std::declval<const Book&>(), 0)), const str&>);
    static_assert(std::is_same_v<decltype(hglrt::entry_at(std::declval<Book&>(), 0)), str&>);
    const auto& held = hglrt::entry_at(Book{{0, "abcdefghijklmnopqrstuvwxyz"}}, 0);
    CHECK(held == "abcdefghijklmnopqrstuvwxyz");
    CHECK_THROWS_AS(hglrt::entry_at(Book{}, 0), hglrt::Failure);
}

TEST_CASE("a strict read of a key a dictionary has not fails with value.missing_key (ERR-6)") {
    hglrt::dict<str, i64> book{{"a", 1}};
    CHECK(hglrt::entry_at(book, "a") == 1);
    try {
        (void)hglrt::entry_at(std::as_const(book), "b");
        FAIL("nothing was raised");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == "value.missing_key");
    }
    // A compound assignment reads the place first (EXPR-3).
    CHECK_THROWS_AS(hglrt::entry_at(book, "b") += 1, hglrt::Failure);
    CHECK(book.size() == 1);
    // A present zero is not absent.
    hglrt::entry(book, "z") = 0;
    CHECK(hglrt::entry_at(book, "z") == 0);
}

TEST_CASE("an assignment adds a key the dictionary has not (EXPR-3)") {
    hglrt::dict<str, hglrt::list<i64>> book{{"a", {1}}};
    hglrt::entry(book, "b") = hglrt::list<i64>{2, 3};
    CHECK(book.size() == 2);
    // A value held by reference outlives the growth of its dictionary, which
    // keeps each entry where it is.
    const hglrt::list<i64>& held = hglrt::entry_at(book, "a");
    for (i64 key = 0; key < 1000; ++key) {
        hglrt::entry(book, std::to_string(key)) = hglrt::list<i64>{key};
    }
    CHECK(held == hglrt::list<i64>{1});
    // An entry assigned from another of the same dictionary.
    hglrt::entry(book, "c") = hglrt::entry_at(book, "b");
    CHECK(hglrt::entry_at(book, "c") == hglrt::list<i64>{2, 3});
    hglrt::entry(book, "c") = hglrt::entry_at(book, "c");
    CHECK(hglrt::entry_at(book, "c") == hglrt::list<i64>{2, 3});
    // Naming the place adds nothing: a value that fails leaves the
    // dictionary as it was.
    const auto size = book.size();
    static_cast<void>(hglrt::entry(book, "never"));
    CHECK_THROWS_AS(hglrt::entry(book, "never") = hglrt::entry_at(book, "missing"), hglrt::Failure);
    CHECK(book.size() == size);
    CHECK_FALSE(book.contains("never"));
}

TEST_CASE("get gives the value of a key, or null (ERR-6)") {
    const hglrt::dict<str, i64> book{{"a", 0}};
    CHECK(hglrt::get_dict_K__T__K(book, "a") == std::optional<i64>{0});
    CHECK(hglrt::get_dict_K__T__K(book, "b") == std::nullopt);
    // TYPE-14: `T?` of an `i64?` is an `i64?`, and a null held is null.
    const hglrt::dict<str, std::optional<i64>> nullable{{"a", std::nullopt}, {"b", 2}};
    static_assert(std::is_same_v<decltype(hglrt::get_dict_K__T__K(nullable, "a")), std::optional<i64>>);
    CHECK(hglrt::get_dict_K__T__K(nullable, "a") == std::nullopt);
    CHECK(hglrt::get_dict_K__T__K(nullable, "b") == std::optional<i64>{2});
    CHECK(hglrt::get_dict_K__T__K(nullable, "c") == std::nullopt);
    // TYPE-16: a nullable's delta is no nullable. A published null held is
    // a value, which a missing key is not.
    using Published = hglrt::delta_t<std::optional<i64>>;
    const hglrt::dict<str, Published> published{{"a", Published{}}, {"b", 2}};
    static_assert(
        std::is_same_v<decltype(hglrt::get_dict_K__T__K(published, "a")), std::optional<Published>>);
    CHECK(hglrt::get_dict_K__T__K(published, "a").has_value());
    CHECK(hglrt::get_dict_K__T__K(published, "a") == Published{});
    CHECK(hglrt::get_dict_K__T__K(published, "b") == Published{2});
    CHECK_FALSE(hglrt::get_dict_K__T__K(published, "c").has_value());
    // A `delta<i64?>?` compared with a `delta<i64?>`: as the value it is.
    CHECK_FALSE(std::optional<Published>{} == Published{});
    CHECK(std::optional<Published>{Published{}} == Published{});
    // A `delta<i64?>` as a key: a published null and 0 are two.
    const hglrt::set<Published> keys{Published{}, Published{0}, Published{}};
    CHECK(keys.size() == 2);
    CHECK(hglrt::type_name<Published>() == "delta<i64?>");
    CHECK(hglrt::type_name<hglrt::nullable_delta<hglrt::list<i64>, hglrt::list<i64>>>() ==
          "delta<atomic<list<i64>?>>");
}

namespace {

/// `call` fails with `expected_code`, raised at the line of the check: the
/// caller's place, and none inside `collections.h` (ERR-1).
template <class F>
void check_dict_failure(F&& call, std::string_view expected_code, std::source_location at) {
    try {
        call();
        FAIL_CHECK("expected failure " << expected_code);
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == expected_code);
        CHECK(std::string{failure.where().file_name()} == at.file_name());
        CHECK(failure.where().line() == at.line());
    }
}

template <class F>
void check_unstable(F&& call, std::source_location at = std::source_location::current()) {
    check_dict_failure(std::forward<F>(call), hglrt::codes::key_unstable, at);
}

template <class F>
void check_missing_key(F&& call, std::source_location at = std::source_location::current()) {
    check_dict_failure(std::forward<F>(call), hglrt::codes::missing_key, at);
}

} // namespace

TEST_CASE("dict reads, get, and writes reject an unstable key with caller location even when empty "
          "(TYPE-1, IDX-4, ERR-6, ERR-1)") {
    const hglrt::any unstable{f64{1.5}};
    const hglrt::any stable{i64{1}};

    // Never filled (`bucket_count() == 0`), emptied (equal to never-filled with
    // buckets allocated), and filled: all three fail identically at the caller.
    hglrt::dict<hglrt::any, i64> emptied{{stable, 1}};
    emptied.erase(stable);
    REQUIRE(emptied == hglrt::dict<hglrt::any, i64>{});

    for (hglrt::dict<hglrt::any, i64> values :
         {hglrt::dict<hglrt::any, i64>{}, emptied, hglrt::dict<hglrt::any, i64>{{stable, 1}}}) {
        CAPTURE(values.size());
        const hglrt::dict<hglrt::any, i64> before = values;
        check_unstable([&] { static_cast<void>(hglrt::entry_at(std::as_const(values), unstable)); });
        check_unstable([&] { hglrt::entry_at(values, unstable) += 1; });
        check_unstable([&] { static_cast<void>(hglrt::get_dict_K__T__K(values, unstable)); });
        check_unstable([&] { static_cast<void>(hglrt::get_dict_result(values, unstable)); });
        check_unstable([&] { hglrt::entry(values, unstable) = 2; });
        CHECK(values == before);

        if (values.empty()) {
            check_missing_key([&] { static_cast<void>(hglrt::entry_at(std::as_const(values), stable)); });
            CHECK(hglrt::get_dict_K__T__K(values, stable) == std::nullopt);
            const auto missing = hglrt::get_dict_result(values, stable);
            REQUIRE_FALSE(missing.has_value());
            CHECK(missing.error().code == hglrt::codes::missing_key);
            // EXPR-3: RHS fails before entry_place assigns or checks the key.
            check_missing_key([&] { hglrt::entry(values, unstable) = hglrt::entry_at(std::as_const(values), stable); });
            CHECK(values.empty());
        } else {
            CHECK(hglrt::entry_at(std::as_const(values), stable) == 1);
            CHECK(hglrt::get_dict_K__T__K(values, stable) == std::optional<i64>{1});
            const auto present = hglrt::get_dict_result(values, stable);
            REQUIRE(present.has_value());
            CHECK(*present == 1);
        }

        hglrt::entry(values, stable) = 9;
        CHECK(hglrt::entry_at(std::as_const(values), stable) == 9);
    }

    check_unstable([&] { static_cast<void>(hglrt::dict_of<hglrt::any, i64>({{unstable, 1}})); });
}

TEST_CASE("dict operations find an unstable any at any depth and allow plain f64 keys "
          "(TYPE-1, IDX-4, ERR-6, ERR-1)") {
    using Pair = std::tuple<hglrt::any, i64>;
    const Pair unstable{hglrt::any{f64{1.5}}, 1};
    hglrt::dict<Pair, i64> pairs;
    check_unstable([&] { static_cast<void>(hglrt::entry_at(std::as_const(pairs), unstable)); });
    check_unstable([&] { hglrt::entry_at(pairs, unstable) += 1; });
    check_unstable([&] { static_cast<void>(hglrt::get_dict_K__T__K(pairs, unstable)); });
    check_unstable([&] { static_cast<void>(hglrt::get_dict_result(pairs, unstable)); });
    check_unstable([&] { hglrt::entry(pairs, unstable) = 1; });
    check_unstable([&] { static_cast<void>(hglrt::dict_of<Pair, i64>({{unstable, 1}})); });
    CHECK(pairs.empty());

    // A key that is an `f64` and no `any` is still permitted (NUM-5).
    hglrt::dict<f64, i64> numbers;
    CHECK(hglrt::get_dict_K__T__K(numbers, 1.5) == std::nullopt);
    const auto missing = hglrt::get_dict_result(numbers, 1.5);
    REQUIRE_FALSE(missing.has_value());
    CHECK(missing.error().code == hglrt::codes::missing_key);
    check_missing_key([&] { static_cast<void>(hglrt::entry_at(std::as_const(numbers), 1.5)); });
    hglrt::entry(numbers, 1.5) = 7;
    CHECK(hglrt::entry_at(std::as_const(numbers), 1.5) == 7);
}

TEST_CASE("a list's and a dictionary's delta of atomic members holds each member's delta") {
    // TYPE-16, hgl-compiler#1137: the C++ member is the value the atomic
    // holds; the member's delta, given as the last argument, names it.
    using Items = hglrt::list<i64>;
    using Opt = std::optional<Items>;
    using AtomicOpt = hglrt::nullable_delta<Items, Items>;
    using OptList = hglrt::list_delta<hglrt::list<Opt>, AtomicOpt>;
    using Whole = hglrt::list_delta<hglrt::list<Items>, Items>;
    static_assert(std::is_same_v<OptList::member_delta, AtomicOpt>);
    static_assert(
        std::is_same_v<hglrt::list_delta<hglrt::list<Items>>::member_delta, hglrt::delta_t<Items>>);
    CHECK(hglrt::type_name<OptList>() == "delta<list<atomic<list<i64>?>>>");
    CHECK(hglrt::type_name<hglrt::list_delta<std::array<Opt, 2>, AtomicOpt>>() ==
          "delta<list<atomic<list<i64>?>, 2>>");
    CHECK(hglrt::type_name<Whole>() == "delta<list<atomic<list<i64>>>>");
    CHECK(hglrt::type_name<hglrt::list_delta<hglrt::list<Items>>>() == "delta<list<list<i64>>>");
    CHECK(hglrt::type_name<hglrt::dict_delta<str, Opt, AtomicOpt>>() ==
          "delta<dict<str, atomic<list<i64>?>>>");
    CHECK(hglrt::type_name<hglrt::dict_delta<str, Items, Items>>() ==
          "delta<dict<str, atomic<list<i64>>>>");
    // An element that holds an atomic, in a list, a nullable and a tuple.
    using Nested = hglrt::list_delta<hglrt::list<hglrt::list<Items>>, Whole>;
    CHECK(hglrt::type_name<Nested>() == "delta<list<list<atomic<list<i64>>>>>");
    using Maybe = hglrt::list_delta<hglrt::list<std::optional<hglrt::list<Items>>>,
                                    hglrt::nullable_delta<hglrt::list<Items>, Whole>>;
    CHECK(hglrt::type_name<Maybe>() == "delta<list<list<atomic<list<i64>>>?>>");
    using Pair = hglrt::list_delta<hglrt::list<std::tuple<Items, i64>>,
                                   hglrt::tuple_delta<std::tuple<Items, i64>, Items, i64>>;
    CHECK(hglrt::type_name<Pair>() == "delta<list<tuple<atomic<list<i64>>, i64>>>");
    // A published null and a published value are two updates.
    const auto made =
        hglrt::list_delta_of<hglrt::list<Opt>, AtomicOpt>({{0, AtomicOpt{}}, {1, Items{1, 2}}}, {3}, {});
    CHECK(made.updated.at(0) == AtomicOpt{});
    CHECK(made.updated.at(1) == AtomicOpt{Items{1, 2}});
    CHECK(hglrt::updated_of(made).size() == 2);
    CHECK(hglrt::removed_of(made) == hglrt::set<i64>{3});
    CHECK_FALSE(made == hglrt::list_delta_of<hglrt::list<Opt>, AtomicOpt>({{1, Items{1, 2}}}, {3}, {}));
    CHECK(hglrt::hash_of(made) == hglrt::hash_of(OptList{made}));
    // The host-facing text (failures, application results) keeps each
    // member's name and writes its delta.
    CHECK(hglrt::text_of(hglrt::list_delta_of<hglrt::list<Opt>, AtomicOpt>({{0, AtomicOpt{}}}, {3}, {})) ==
          "delta<list<atomic<list<i64>?>>>(updated: {0: delta<atomic<list<i64>?>>()}, removed: {3,})");
    CHECK(hglrt::text_of(hglrt::list_delta_of<hglrt::list<Opt>, AtomicOpt>({{1, Items{1, 2}}}, {}, 2)) ==
          "delta<list<atomic<list<i64>?>>>(updated: {1: delta<atomic<list<i64>?>>(value: [1, 2])}, "
          "size_modified: 2)");
    CHECK(hglrt::text_of(hglrt::list_delta_of<std::array<Opt, 2>, AtomicOpt>({}, {1}, {})) ==
          "delta<list<atomic<list<i64>?>, 2>>(removed: {1,})");
    CHECK(hglrt::text_of(Whole{.updated = {{0, Items{4}}}}) ==
          "delta<list<atomic<list<i64>>>>(updated: {0: [4]})");
    CHECK(hglrt::text_of(hglrt::list_delta<hglrt::list<Items>>{}) ==
          "delta<list<list<i64>>>()");
    CHECK(hglrt::text_of(hglrt::dict_delta<str, Opt, AtomicOpt>{.updated = {{"a", AtomicOpt{}}}}) ==
          "delta<dict<str, atomic<list<i64>?>>>(updated: {\"a\": delta<atomic<list<i64>?>>()})");
    CHECK(hglrt::text_of(hglrt::dict_delta<str, Items, Items>{.updated = {{"a", Items{1}}}}) ==
          "delta<dict<str, atomic<list<i64>>>>(updated: {\"a\": [1]})");
}

TEST_CASE("a window member delta names the held list instead of slicing the arrival type "
          "(TST-4, TYPE-11, TYPE-16)") {
    // hgl-compiler#2038: a rolling window holds `list<W>` while its delta is
    // the arriving `W`, which does not carry a `delta<...>` wrapper.
    using Items = hglrt::list<i64>;
    using WindowDictDelta = hglrt::dict_delta<i64, Items, i64>;
    CHECK(hglrt::type_name<WindowDictDelta>() == "delta<dict<i64, list<i64>>>");
    CHECK(hglrt::text_of(WindowDictDelta{.updated = {{1, 7}}}) ==
          "delta<dict<i64, list<i64>>>(updated: {1: 7})");
    using WindowListDelta = hglrt::list_delta<hglrt::list<Items>, i64>;
    CHECK(hglrt::type_name<WindowListDelta>() == "delta<list<list<i64>>>");
    CHECK(hglrt::text_of(WindowListDelta{.updated = {{0, 7}}}) ==
          "delta<list<list<i64>>>(updated: {0: 7})");
    // Longer arrival names must not be silently sliced by `substr(6, size - 7)`.
    using TupleWindowDelta =
        hglrt::dict_delta<i64, hglrt::list<std::tuple<i64, str>>, std::tuple<i64, str>>;
    CHECK(hglrt::type_name<TupleWindowDelta>() == "delta<dict<i64, list<tuple<i64, str>>>>");
    // An arrival whose own type spells `delta<...>` must not be unwrapped.
    using DeltaElemWindowDelta =
        hglrt::dict_delta<i64, hglrt::list<hglrt::set_delta<i64>>, hglrt::set_delta<i64>>;
    CHECK(hglrt::type_name<DeltaElemWindowDelta>() == "delta<dict<i64, list<delta<set<i64>>>>>");
    // Nested inside a tuple member and a nullable delta.
    using TupleMemberDelta =
        hglrt::dict_delta<i64, std::tuple<Items, i64>,
                          hglrt::tuple_delta<std::tuple<Items, i64>, i64, i64>>;
    CHECK(hglrt::type_name<TupleMemberDelta>() == "delta<dict<i64, tuple<list<i64>, i64>>>");
    CHECK(hglrt::type_name<hglrt::nullable_delta<Items, i64>>() == "delta<list<i64>?>");
    // Fallback guard when a non-`delta<...>` delta is not the list's element.
    CHECK(hglrt::type_name<hglrt::dict_delta<i64, std::optional<Items>, i64>>() ==
          "delta<dict<i64, list<i64>?>>");
}

TEST_CASE("a nullable-element window member delta keeps its outer list "
          "(TST-4, TYPE-11, TYPE-16)") {
    // hgl-compiler#2099: `rolling_window<W?, ...>` holds `list<W?>` while its
    // delta is `nullable_delta<W, W>`, named `delta<i64?>` for a scalar W and
    // `delta<atomic<list<i64>?>>` for an atomic arrival; the held list's name
    // must not be sliced out of that.
    using Items = hglrt::list<i64>;
    using NullI64 = hglrt::nullable_delta<i64, i64>;
    using NullItems = hglrt::nullable_delta<Items, Items>;
    using WindowI64 = hglrt::list<std::optional<i64>>;
    using WindowItems = hglrt::list<std::optional<Items>>;
    // Scalar W, in a dictionary and in a list.
    CHECK(hglrt::type_name<hglrt::dict_delta<i64, WindowI64, NullI64>>() ==
          "delta<dict<i64, list<i64?>>>");
    CHECK(hglrt::type_name<hglrt::list_delta<hglrt::list<WindowI64>, NullI64>>() ==
          "delta<list<list<i64?>>>");
    // Composite W.
    CHECK(hglrt::type_name<hglrt::dict_delta<i64, WindowItems, NullItems>>() ==
          "delta<dict<i64, list<list<i64>?>>>");
    CHECK(hglrt::type_name<hglrt::list_delta<hglrt::list<WindowItems>, NullItems>>() ==
          "delta<list<list<list<i64>?>>>");
    // The value text names it the same way.
    CHECK(hglrt::text_of(hglrt::dict_delta<i64, WindowI64, NullI64>{.updated = {{1, NullI64{7}}}}) ==
          "delta<dict<i64, list<i64?>>>(updated: {1: delta<i64?>(value: 7)})");
    // Controls: the non-nullable window and an ordinary list element.
    CHECK(hglrt::type_name<hglrt::dict_delta<i64, Items, i64>>() == "delta<dict<i64, list<i64>>>");
    CHECK(hglrt::type_name<hglrt::list_delta<hglrt::list<Items>>>() == "delta<list<list<i64>>>");
    CHECK(hglrt::type_name<hglrt::list_delta<hglrt::list<i64>>>() == "delta<list<i64>>");
}

TEST_CASE("a struct is a key through its fields") {
    const f64 nan = std::numeric_limits<f64>::quiet_NaN();
    const Point odd{nan, 0.0};
    CHECK_FALSE(odd == odd);
    hglrt::set<Point> points{Point{1.0, -0.0}, Point{1.0, 0.0}};
    CHECK(points.size() == 1);
    CHECK(points.contains(Point{1.0, 0.0}));
    // A struct that holds a NaN is equal to no struct: no read finds it.
    points.insert(odd);
    CHECK(points.size() == 2);
    CHECK_FALSE(points.contains(odd));
}

namespace {
/// A struct with a field of a `list<bool>`, whose elements libc++ gives as
/// references to their bits.
struct Bits {
    hglrt::list<bool> on;

    friend bool operator==(const Bits&, const Bits&) = default;
};
} // namespace

template <>
struct hglrt::fields<Bits> {
    static constexpr auto members = std::tuple{&Bits::on};
};

TEST_CASE("a list<bool> is a key, a member and a field (TYPE-14)") {
    const hglrt::list<bool> flags{true, false};
    hglrt::set<hglrt::list<bool>> members{flags, hglrt::list<bool>{true, false}, hglrt::list<bool>{false}};
    CHECK(members.size() == 2);
    CHECK(members.contains(flags));
    const hglrt::dict<hglrt::list<bool>, i64> keyed{{flags, 1}};
    CHECK(hglrt::entry_at(keyed, hglrt::list<bool>{true, false}) == 1);
    hglrt::set<Bits> fields{Bits{flags}, Bits{flags}, Bits{{false}}};
    CHECK(fields.size() == 2);
    CHECK(hglrt::hash_of(Bits{flags}) == hglrt::hash_of(Bits{{true, false}}));
    CHECK(hglrt::hash_of(flags) == hglrt::hash_of(hglrt::list<bool>{true, false}));
    const hglrt::set<bool> truths{true, false, true};
    CHECK(truths.size() == 2);
}

TEST_CASE("a result is a key whatever its failure's type (ERR-2, ERR-4)") {
    using failing = std::expected<i64, str>;
    hglrt::set<failing> results{failing{1}, failing{std::unexpect, "no"}, failing{std::unexpect, "no"}};
    CHECK(results.size() == 2);
    CHECK(results.contains(failing{std::unexpect, "no"}));
    const hglrt::error uncoded = hglrt::make_error("a");
    const hglrt::error coded_x = hglrt::make_error("a", "x");
    const hglrt::error coded_y = hglrt::make_error("a", "y");
    hglrt::error placed_x = coded_x;
    placed_x.context = hgraph::ErrorContext{"test::node@1", "evaluate", hglrt::datetime{}};
    CHECK(hglrt::hash_of(uncoded) == hglrt::hash_of(hglrt::make_error("a")));
    CHECK(hglrt::hash_of(coded_x) == hglrt::hash_of(placed_x));
    CHECK(hglrt::hash_of(uncoded) != hglrt::hash_of(coded_x));
    CHECK(hglrt::hash_of(coded_x) != hglrt::hash_of(coded_y));
    const hglrt::set<hglrt::error> error_keys{uncoded, coded_x, placed_x, coded_y};
    CHECK(error_keys.size() == 3);
    CHECK(error_keys.contains(coded_x));
    const hglrt::dict<hglrt::error, i64> error_book{{uncoded, 1}, {coded_x, 2}};
    CHECK(hglrt::entry_at(error_book, uncoded) == 1);
    CHECK(hglrt::entry_at(error_book, placed_x) == 2);
    hglrt::set<hglrt::result<i64>> errors{hglrt::result<i64>{std::unexpect, uncoded},
                                          hglrt::result<i64>{std::unexpect, coded_x},
                                          hglrt::result<i64>{std::unexpect, placed_x},
                                          hglrt::result<i64>{2}};
    CHECK(errors.size() == 3);
    CHECK(errors.contains(hglrt::result<i64>{std::unexpect, coded_x}));
    CHECK(hglrt::hash_of(hglrt::result<i64>{std::unexpect, uncoded}) !=
          hglrt::hash_of(hglrt::result<i64>{std::unexpect, coded_x}));
    using void_result = std::expected<void, hglrt::error>;
    CHECK(hglrt::hash_of(void_result{}) == hglrt::hash_of(void_result{}));
    CHECK(hglrt::hash_of(void_result{std::unexpect, coded_x}) ==
          hglrt::hash_of(void_result{std::unexpect, placed_x}));
}

TEST_CASE("the deltas of a set, a dictionary and a list are values (TYPE-16)") {
    const hglrt::set_delta<i64> change{{1, 2}, {3}};
    CHECK(change == hglrt::set_delta<i64>{{2, 1}, {3}});
    CHECK(hglrt::hash_of(change) == hglrt::hash_of(hglrt::set_delta<i64>{{2, 1}, {3}}));
    CHECK(change != hglrt::set_delta<i64>{{1, 2}, {}});
    hglrt::set<hglrt::set_delta<i64>> changes{change, change};
    CHECK(changes.size() == 1);
    static_assert(std::is_same_v<hglrt::delta_t<hglrt::set<i64>>, hglrt::set_delta<i64>>);
    static_assert(std::is_same_v<hglrt::delta_t<hglrt::dict<str, hglrt::list<i64>>>,
                                 hglrt::dict_delta<str, hglrt::list<i64>>>);
    const hglrt::dict_delta<str, i64> booked{{{"a", 1}}, {"b"}};
    CHECK(booked.updated.size() == 1);
    CHECK(booked == hglrt::dict_delta<str, i64>{{{"a", 1}}, {"b"}});
    CHECK(hglrt::hash_of(booked) == hglrt::hash_of(hglrt::dict_delta<str, i64>{{{"a", 1}}, {"b"}}));
    const hglrt::set<hglrt::dict_delta<str, i64>> booked_set{booked, booked};
    CHECK(booked_set.size() == 1);
    const auto listed = hglrt::list_delta_of<hglrt::list<i64>>(hglrt::dict<i64, i64>{{0, 4}},
                                                               hglrt::set<i64>{1}, std::nullopt);
    CHECK(listed.updated == std::map<i64, i64>{{0, 4}});
    CHECK(hglrt::updated_of(listed) == hglrt::dict<i64, i64>{{0, 4}});
    CHECK(hglrt::removed_of(listed) == hglrt::set<i64>{1});
    CHECK(listed.size_modified == std::nullopt);
}

TEST_CASE("a value of an abstract struct holds a struct that inherits from it (TYPE-3, OPS-2)") {
    const Shape round = Round{1, 2.0};
    const Shape square = Square{1, 2.0};
    CHECK(round.id() == 1);
    CHECK(round == Shape{Round{1, 2.0}});
    // One of one struct is no value of another, whatever their fields.
    CHECK_FALSE(round == square);
    CHECK(hglrt::hash_of(round) == hglrt::hash_of(Shape{Round{1, 2.0}}));
    CHECK(hglrt::hash_of(Shape{Round{1, -0.0}}) == hglrt::hash_of(Shape{Round{1, 0.0}}));
    const Shape marked = Marked{1, 2};
    hglrt::set<Shape> shapes{marked, Shape{Marked{2, 2}}, Shape{Marked{1, 2}}};
    CHECK(shapes.size() == 2);
    // A copy holds the same struct.
    const Shape copied = round;
    CHECK(copied == round);
    const auto converted = hglrt::parent_list<Shape>(hglrt::list<Round>{Round{3, 1.0}});
    CHECK(converted.size() == 1);
    CHECK(converted[0].id() == 3);
    static_assert(!std::is_constructible_v<Shape, Point>);
}

TEST_CASE("abstract keys reject a concrete float field even in an empty collection (TYPE-1)") {
    const Shape round = Round{1, 0.0};
    const Shape marked = Marked{1, 2};
    const hglrt::set<Shape> empty;
    CHECK_FALSE(hglrt::has_set_T__T(empty, marked));
    check_unstable([&] { static_cast<void>(hglrt::has_set_T__T(empty, round)); });
    const auto construct = [&] { static_cast<void>(hglrt::set<Shape>{round}); };
    CHECK_THROWS_AS(construct(), hglrt::Failure);

    using Key = std::tuple<str, Shape>;
    const Key key{"field", round};
    const hglrt::dict<Key, i64> book;
    try {
        static_cast<void>(hglrt::entry_at(book, key));
        FAIL_CHECK("expected key.unstable");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == hglrt::codes::key_unstable);
        CHECK(failure.error().message.find("Round.radius") != std::string::npos);
    }
}

TEST_CASE("two values of an abstract struct compare by the struct each holds (OPS-14)") {
    using hglrt::CmpResult;
    const auto compare = [](const Shape& lhs, const Shape& rhs) { return hglrt::compare__S_S(lhs, rhs); };
    CHECK(compare(Flags{1, {false}}, Flags{1, {true}}) == CmpResult::less);
    CHECK(compare(Shape{}, Shape{}) == CmpResult::equivalent);
    CHECK(compare(Shape{}, Flags{1, {true}}) == CmpResult::unordered);
    CHECK(compare(Flags{1, {true}}, Shape{}) == CmpResult::unordered);
    CHECK(hglrt::detail::order_of(std::tuple{Shape{}}, std::tuple{Shape{Flags{1, {true}}}}) ==
          std::partial_ordering::unordered);
    // One struct: field by field, in order.
    CHECK(compare(Round{1, 2.0}, Round{1, 3.0}) == CmpResult::less);
    CHECK(compare(Round{2, 0.0}, Round{1, 3.0}) == CmpResult::greater);
    CHECK(compare(Round{1, -0.0}, Round{1, 0.0}) == CmpResult::equivalent);
    CHECK(compare(Round{1, std::numeric_limits<f64>::quiet_NaN()}, Round{1, 0.0}) == CmpResult::unordered);
    // Two structs, whatever their fields: unordered.
    CHECK(compare(Round{1, 2.0}, Square{1, 2.0}) == CmpResult::unordered);
    CHECK(compare(Square{1, 2.0}, Round{2, 2.0}) == CmpResult::unordered);
    // A field with no order counts by its `==`, after the fields before it.
    CHECK(compare(Marked{1, 7}, Marked{2, 3}) == CmpResult::less);
    CHECK(compare(Marked{1, 7}, Marked{1, 7}) == CmpResult::equivalent);
    CHECK(compare(Marked{1, std::nullopt}, Marked{1, std::nullopt}) == CmpResult::equivalent);
    CHECK(compare(Marked{1, 7}, Marked{1, 8}) == CmpResult::unordered);
    CHECK(compare(Marked{1, 7}, Marked{1, std::nullopt}) == CmpResult::unordered);
    // A set's and a dictionary's delta have no order (TYPE-16b): each counts
    // by its `==`, not by its properties' sizes (hgl-compiler#1508).
    const hglrt::set_delta<i64> added{{2}, {}};
    const hglrt::dict_delta<str, i64> booked{{{"a", 1}}, {"a"}};
    const hglrt::dict_delta<str, i64> dropped{{}, {"a"}};
    CHECK(compare(Changed{1, added, booked}, Changed{1, added, booked}) == CmpResult::equivalent);
    CHECK(compare(Changed{1, {}, {}}, Changed{1, {}, {}}) == CmpResult::equivalent);
    CHECK(compare(Changed{1, {}, booked}, Changed{1, added, booked}) == CmpResult::unordered);
    CHECK(compare(Changed{1, added, booked}, Changed{1, {}, booked}) == CmpResult::unordered);
    CHECK(compare(Changed{1, added, dropped}, Changed{1, added, booked}) == CmpResult::unordered);
    CHECK(compare(Changed{1, added, booked}, Changed{1, added, dropped}) == CmpResult::unordered);
    // A field before them still decides.
    CHECK(compare(Changed{1, added, booked}, Changed{2, {}, dropped}) == CmpResult::less);
}

TEST_CASE("a part has core's order where each of its parts has one (OPS-14, TYPE-6)") {
    using hglrt::detail::has_order;
    using hglrt::detail::order_of;
    static_assert(has_order<i64>() && has_order<str>() && has_order<hglrt::bytes>());
    static_assert(has_order<hglrt::list<i64>>() && has_order<std::array<f64, 2>>());
    static_assert(has_order<std::tuple<i64, str>>() && has_order<Point>() && has_order<Shape>());
    static_assert(has_order<hglrt::set<std::optional<i64>>>());
    static_assert(has_order<hglrt::dict<i64, std::optional<i64>>>());
    static_assert(!has_order<std::optional<i64>>() && !has_order<hglrt::list<std::optional<i64>>>());
    static_assert(!has_order<std::tuple<i64, std::optional<i64>>>() && !has_order<Marked>());
    static_assert(has_order<Tree>());
    // A delta that is a type of its own is no concrete struct (TYPE-16b).
    static_assert(!has_order<hglrt::set_delta<i64>>() && !has_order<hglrt::dict_delta<str, i64>>());
    static_assert(!has_order<PointDelta>() && !has_order<Changed>());
    static_assert(hglrt::detail::concrete_struct<Point> && !hglrt::detail::concrete_struct<PointDelta>);
    using std::partial_ordering;
    // A list: length first, then the first position that is not equivalent.
    CHECK(order_of(hglrt::list<i64>{9}, hglrt::list<i64>{0, 0}) == partial_ordering::less);
    CHECK(order_of(hglrt::list<i64>{1, 3}, hglrt::list<i64>{1, 2}) == partial_ordering::greater);
    CHECK(order_of(hglrt::list<i64>{}, hglrt::list<i64>{}) == partial_ordering::equivalent);
    CHECK(order_of(std::tuple<i64, str>{1, "b"}, std::tuple<i64, str>{1, "c"}) == partial_ordering::less);
    // A set and a dictionary: size first, then equal or unordered.
    CHECK(order_of(hglrt::set<i64>{5}, hglrt::set<i64>{1, 2}) == partial_ordering::less);
    CHECK(order_of(hglrt::set<i64>{1}, hglrt::set<i64>{2}) == partial_ordering::unordered);
    const hglrt::dict<i64, i64> entries{{1, 2}};
    CHECK(order_of(entries, hglrt::dict<i64, i64>{{1, 2}}) == partial_ordering::equivalent);
    CHECK(order_of(entries, hglrt::dict<i64, i64>{{1, 3}}) == partial_ordering::unordered);
    // A struct within its own cycle.
    const Tree low{1, {Tree{2, {}}}};
    const Tree high{1, {Tree{3, {}}}};
    CHECK(order_of(low, high) == partial_ordering::less);
    CHECK(order_of(low, low) == partial_ordering::equivalent);
    CHECK(low != high);
}

TEST_CASE("a part is ordered by what the program declares for its type (OPS-14, hgl-compiler#1436)") {
    using hglrt::CmpResult;
    using std::partial_ordering;
    // Points by `y` alone, the greater first; leanings by their position; and
    // `==` of a mark by whether it has a value, and of a dictionary always.
    const hglrt::declared_order declared[] = {
        hglrt::ordered_by<Point>([](const auto& lhs, const auto& rhs) { return hglrt::compare__T_T(rhs.y, lhs.y); }),
        hglrt::ordered_by<Leaning>([](const auto& lhs, const auto& rhs) {
            return hglrt::compare__T_T(static_cast<i64>(lhs), static_cast<i64>(rhs));
        }),
        hglrt::equal_by<std::optional<i64>>(
            [](const auto& lhs, const auto& rhs) { return lhs.has_value() == rhs.has_value(); }),
        hglrt::equal_by<hglrt::dict<i64, i64>>([](const auto&, const auto&) { return true; }),
    };
    using hglrt::detail::has_order;
    using hglrt::detail::order_of;
    CHECK(order_of(Point{1, 2}, Point{2, 2}, declared) == partial_ordering::equivalent);
    CHECK(order_of(Point{1, 1}, Point{1, 2}, declared) == partial_ordering::greater);
    CHECK(order_of(hglrt::list<Point>{{1, 1}}, hglrt::list<Point>{{0, 2}}, declared) == partial_ordering::greater);
    // A part the program orders gives an order to what holds it.
    CHECK(!has_order<std::tuple<i64, Leaning>>());
    CHECK(has_order<std::tuple<i64, Leaning>>(declared));
    CHECK(has_order<Branch>(declared));
    CHECK(!has_order<std::optional<i64>>(declared));
    const Branch left{{}, Leaning::left, {}};
    const Branch right{{}, Leaning::right, {}};
    CHECK(hglrt::held_order(left, right, declared) == partial_ordering::less);
    CHECK(hglrt::held_order(Branch{{right}, Leaning::left, {}}, Branch{{left}, Leaning::left, {}}, declared) ==
          partial_ordering::greater);
    // A field with no order counts by the `==` given, and a dictionary of one
    // size too.
    CHECK(hglrt::compare__S_S(Shape{Marked{1, 7}}, Shape{Marked{1, 8}}, declared) == CmpResult::equivalent);
    CHECK(hglrt::compare__S_S(Shape{Marked{1, 7}}, Shape{Marked{1, std::nullopt}}, declared) == CmpResult::unordered);
    CHECK(order_of(hglrt::dict<i64, i64>{{1, 2}}, hglrt::dict<i64, i64>{{1, 3}}, declared) ==
          partial_ordering::equivalent);
    CHECK(order_of(hglrt::dict<i64, i64>{}, hglrt::dict<i64, i64>{{1, 3}}, declared) == partial_ordering::less);
}

TEST_CASE("a recursive field with no order counts by its == (OPS-14, TYPE-6, hgl-compiler#1509)") {
    using std::partial_ordering;
    static_assert(!hglrt::detail::has_order<Branch>());
    static_assert(!hglrt::detail::has_order<hglrt::list<Branch>>());
    const Branch left{{}, Leaning::left, {}};
    const Branch right{{}, Leaning::right, {}};
    const Branch one{{left}, Leaning::left, {right}};
    CHECK(hglrt::held_order(one, Branch{{left}, Leaning::left, {right}}) == partial_ordering::equivalent);
    // Unequal children are `unordered`, whatever their number.
    CHECK(hglrt::held_order(one, Branch{{right}, Leaning::left, {right}}) == partial_ordering::unordered);
    CHECK(hglrt::held_order(one, Branch{{left}, Leaning::left, {left}}) == partial_ordering::unordered);
    CHECK(hglrt::held_order(one, Branch{{left, left}, Leaning::left, {right}}) == partial_ordering::unordered);
    CHECK(hglrt::held_order(left, right) == partial_ordering::unordered);
    // One whose every field has an order keeps it.
    CHECK(hglrt::held_order(Tree{1, {Tree{2, {}}}}, Tree{1, {Tree{3, {}}}}) == partial_ordering::less);
}

TEST_CASE("a field of an abstract struct assigned changes that value alone (EXPR-3, TYPE-5)") {
    Shape shape = Round{1, 2.0};
    const Shape before = shape;
    shape.id_place_() = 5;
    CHECK(shape.id() == 5);
    CHECK(before.id() == 1);
    CHECK(shape == Shape{Round{5, 2.0}});
    // Held alone, the value changes what it holds where it is.
    const auto* held = shape.held_.get();
    shape.id_place_() += 1;
    CHECK(shape.held_.get() == held);
    CHECK(shape.id() == 6);
}

TEST_CASE("an enum's member is made from its number or its name (TYPE-7)") {
    enum class Side { buy, sell };
    CHECK(hglrt::enum_member<Side>(i64{1}, {{0, Side::buy}, {1, Side::sell}}) == Side::sell);
    CHECK(hglrt::enum_member<Side>(str{"buy"}, {{"buy", Side::buy}, {"sell", Side::sell}}) == Side::buy);
    // A value that is no member's fails with the catalogue's `enum.no_member`.
    try {
        static_cast<void>(hglrt::enum_member<Side>(i64{2}, {{0, Side::buy}, {1, Side::sell}}));
        FAIL("a number that is no member's was taken");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == hglrt::codes::enum_no_member);
        CHECK(failure.error().message == "no member of the enum is numbered 2");
    }
    try {
        static_cast<void>(hglrt::enum_member<Side>(str{"BUY"}, {{"buy", Side::buy}}));
        FAIL("a name that is no member's was taken");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == hglrt::codes::enum_no_member);
        CHECK(failure.error().message == "no member of the enum is named \"BUY\"");
    }
}

namespace {
namespace colliding_hash {
/// A struct in a module-like namespace with a user function named `hash_of`,
/// which ADL must not select when `hglrt` hashes keys or composite parts.
struct Point {
    i64 x;
    i64 y;

    friend bool operator==(const Point&, const Point&) = default;
};

inline str hash_of(const Point&) { return "user"; }
} // namespace colliding_hash
} // namespace

template <>
struct hglrt::fields<colliding_hash::Point> {
    static constexpr auto members =
        std::tuple{&colliding_hash::Point::x, &colliding_hash::Point::y};
};

/// A struct that holds itself through a nullable field, as the compiler
/// writes one (TYPE-6): the field's payload is `hglrt::recursive`, which
/// names the struct without needing it complete.
struct Link {
    i64 value;
    hglrt::recursive<Link> tail;

    friend bool operator==(const Link&, const Link&) = default;
};

/// What the compiler writes beside the struct: its members, its name,
/// and its nullable form (TYPE-6: `recursive`).
template <>
struct hglrt::fields<Link> {
    static constexpr auto members = std::tuple{&Link::value, &Link::tail};
};
template <>
struct hglrt::type_named<Link> {
    static constexpr std::string_view name = "Link";
    static constexpr std::array<std::string_view, 2> fields{"value", "tail"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::nullable_of<Link> {
    using type = hglrt::recursive<Link>;
};

TEST_CASE("a recursive nullable is the optional it stands for (TYPE-6)") {
    // A null default, and a payload held indirectly.
    Link end{1, std::nullopt};
    CHECK_FALSE(end.tail.has_value());
    CHECK(end == Link{1, std::nullopt});
    CHECK(end != Link{1, Link{2, std::nullopt}});
    Link two{1, Link{2, std::nullopt}};
    CHECK(two.tail.has_value());
    CHECK(*two.tail == Link{2, std::nullopt});
    CHECK(two.tail->value == 2);
    CHECK(two.tail == Link{2, std::nullopt});
    CHECK_FALSE(two.tail == Link{3, std::nullopt});
    // A copy holds its own payload: it is the value itself.
    Link copy = two;
    copy.tail = Link{3, std::nullopt};
    CHECK(two.tail == Link{2, std::nullopt});
    // Equal values hash alike, and write as the language writes them.
    CHECK(hglrt::hash_of(copy) == hglrt::hash_of(Link{1, Link{3, std::nullopt}}));
    CHECK(hglrt::hash_of(end) != hglrt::hash_of(two));
    CHECK(hglrt::text_of(end) == "Link(value: 1, tail: null)");
    CHECK(hglrt::text_of(two) == "Link(value: 1, tail: Link(value: 2, tail: null))");
    CHECK(hglrt::require_non_null(two.tail) == Link{2, std::nullopt});
    // A result's success read as its nullable form (ERR-15), which the
    // struct's `nullable_of` names as its `recursive` form.
    CHECK(hglrt::result_or_null(hglrt::result<Link>{Link{2, std::nullopt}}) ==
          Link{2, std::nullopt});
    CHECK_FALSE(hglrt::result_or_null(
                    hglrt::result<Link>{std::unexpected<hglrt::error>{hglrt::make_error("a")}})
                    .has_value());
}

TEST_CASE("a recursive nullable is given as its ancestor's (TYPE-3, TYPE-14)") {
    const hglrt::recursive<Round> round{Round{1, 2.0}};
    const hglrt::recursive<Round> none;
    const std::optional<Shape> held = round;
    REQUIRE(held.has_value());
    CHECK(*held == Shape{Round{1, 2.0}});
    CHECK(std::optional<Shape>(round) == held);
    const std::optional<Shape> empty = none;
    CHECK_FALSE(empty.has_value());
    static_assert(!std::is_convertible_v<hglrt::recursive<Link>, std::optional<Shape>>);
}

namespace {

/// Self-holding abstract hierarchy mirroring `abstract_class` + `aggregate`
/// output for `recursive<Parent>` conversion tests (TYPE-3, TYPE-6, TYPE-14,
/// #3172).
class Chain;
class Mid;
struct Ended;
struct Sub;
struct PlainLeaf;

class Chain {
  public:
    struct of_ : hglrt::held_value {
        [[nodiscard]] virtual const hglrt::recursive<Chain>& next() const = 0;
        [[nodiscard]] virtual hglrt::recursive<Chain>& next_place_() = 0;
    };
    template <class S>
    struct as_ final : hglrt::held_as<of_, S> {
        using hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] const hglrt::recursive<Chain>& next() const override { return this->held_.next; }
        [[nodiscard]] hglrt::recursive<Chain>& next_place_() override { return this->held_.next; }
        [[nodiscard]] std::shared_ptr<hglrt::held_value> copy_() const override {
            return std::make_shared<as_>(this->held_);
        }
    };

    Chain() = default;
    template <class S>
        requires hglrt::inherits<S, Chain>
    Chain(S value) : held_{std::make_shared<as_<S>>(std::move(value))} {}

    [[nodiscard]] const hglrt::recursive<Chain>& next() const { return held_->next(); }
    [[nodiscard]] hglrt::recursive<Chain>& next_place_() { return hglrt::owned(held_).next_place_(); }
    friend bool operator==(const Chain& lhs, const Chain& rhs) {
        return lhs.held_ && rhs.held_ ? lhs.held_->equal_(*rhs.held_) : !lhs.held_ && !rhs.held_;
    }

    hglrt::shared_held<of_> held_;
};

class Mid {
  public:
    struct of_ : hglrt::held_value {
        [[nodiscard]] virtual const hglrt::recursive<Chain>& next() const = 0;
        [[nodiscard]] virtual hglrt::recursive<Chain>& next_place_() = 0;
        [[nodiscard]] virtual Chain as_0_() const = 0;
    };
    template <class S>
    struct as_ final : hglrt::held_as<of_, S> {
        using hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] const hglrt::recursive<Chain>& next() const override { return this->held_.next; }
        [[nodiscard]] hglrt::recursive<Chain>& next_place_() override { return this->held_.next; }
        [[nodiscard]] Chain as_0_() const override { return Chain(this->held_); }
        [[nodiscard]] std::shared_ptr<hglrt::held_value> copy_() const override {
            return std::make_shared<as_>(this->held_);
        }
    };

    Mid() = default;
    template <class S>
        requires hglrt::inherits<S, Mid>
    Mid(S value) : held_{std::make_shared<as_<S>>(std::move(value))} {}

    [[nodiscard]] const hglrt::recursive<Chain>& next() const { return held_->next(); }
    [[nodiscard]] hglrt::recursive<Chain>& next_place_() { return hglrt::owned(held_).next_place_(); }
    operator Chain() const { return held_->as_0_(); }
    friend bool operator==(const Mid& lhs, const Mid& rhs) {
        return lhs.held_ && rhs.held_ ? lhs.held_->equal_(*rhs.held_) : !lhs.held_ && !rhs.held_;
    }

    hglrt::shared_held<of_> held_;
};

struct Ended {
    hglrt::recursive<Chain> next;
    hglrt::recursive<Ended> rest;

    friend bool operator==(const Ended&, const Ended&) = default;
};

struct Sub {
    hglrt::recursive<Chain> next;
    i64 tag;

    friend bool operator==(const Sub&, const Sub&) = default;
};

struct PlainLeaf {
    hglrt::recursive<Chain> next;

    friend bool operator==(const PlainLeaf&, const PlainLeaf&) = default;
};

} // namespace

template <>
struct hglrt::parents<Ended> {
    using type = std::tuple<Chain>;
};
template <>
struct hglrt::parents<Sub> {
    using type = std::tuple<Mid, Chain>;
};
template <>
struct hglrt::parents<PlainLeaf> {
    using type = std::tuple<Chain>;
};
template <>
struct hglrt::fields<Ended> {
    static constexpr auto members = std::tuple{&Ended::next, &Ended::rest};
};
template <>
struct hglrt::fields<Sub> {
    static constexpr auto members = std::tuple{&Sub::next, &Sub::tag};
};
template <>
struct hglrt::fields<PlainLeaf> {
    static constexpr auto members = std::tuple{&PlainLeaf::next};
};

TEST_CASE("recursive<Parent> widens subtypes, recursive<S>, optional<S>, and sub-abstracts (TYPE-3, TYPE-6, TYPE-14)") {
    using ChainOpt = hglrt::recursive<Chain>;
    using EndedOpt = hglrt::recursive<Ended>;
    using MidOpt = hglrt::recursive<Mid>;
    using LeafOpt = std::optional<PlainLeaf>;

    const Ended ended_val{std::nullopt, std::nullopt};
    Ended mutable_ended{std::nullopt, std::nullopt};
    const EndedOpt rec_ended{ended_val};
    const EndedOpt rec_ended_null = std::nullopt;
    const LeafOpt opt_leaf{PlainLeaf{std::nullopt}};
    const LeafOpt opt_leaf_null = std::nullopt;
    const Mid mid_val = Sub{std::nullopt, 7};
    const MidOpt rec_mid{mid_val};
    const MidOpt rec_mid_null = std::nullopt;

    // Copy-initialization from concrete S, sub-abstract Mid, recursive<S>,
    // recursive<Mid>, optional<S>, exact Chain, and nullopt without ambiguity.
    const ChainOpt from_rvalue = Ended{std::nullopt, std::nullopt};
    const ChainOpt from_const_lvalue = ended_val;
    const ChainOpt from_lvalue = mutable_ended;
    const ChainOpt from_mid = mid_val;
    const ChainOpt from_rec = rec_ended;
    const ChainOpt from_rec_null = rec_ended_null;
    const ChainOpt from_rec_rvalue = EndedOpt{ended_val};
    const ChainOpt from_rec_mid = rec_mid;
    const ChainOpt from_rec_mid_null = rec_mid_null;
    const ChainOpt from_opt = opt_leaf;
    const ChainOpt from_opt_null = opt_leaf_null;
    const ChainOpt from_opt_rvalue = LeafOpt{PlainLeaf{std::nullopt}};
    const ChainOpt from_null = std::nullopt;
    const ChainOpt from_exact = Chain{ended_val};
    const ChainOpt copied = from_rvalue;

    CHECK(from_rvalue.has_value());
    CHECK(from_rvalue == from_const_lvalue);
    CHECK(from_rvalue == from_lvalue);
    CHECK(from_rvalue == from_rec);
    CHECK(from_rvalue == from_rec_rvalue);
    CHECK(from_rvalue == from_exact);
    CHECK(from_rvalue == copied);
    // Mixed == and != in both orders for concrete S, sub-abstract Mid,
    // recursive<S>, and std::optional<S> (including null == null).
    CHECK(from_rvalue == ended_val);
    CHECK(ended_val == from_rvalue);
    CHECK_FALSE(from_rvalue != ended_val);
    CHECK_FALSE(ended_val != from_rvalue);
    CHECK(from_null != ended_val);
    CHECK(ended_val != from_null);
    CHECK_FALSE(from_null == ended_val);
    CHECK_FALSE(ended_val == from_null);
    CHECK(from_rvalue != PlainLeaf{std::nullopt});
    CHECK(PlainLeaf{std::nullopt} != from_rvalue);
    CHECK(from_mid == mid_val);
    CHECK(mid_val == from_mid);
    CHECK_FALSE(from_mid != mid_val);
    CHECK_FALSE(mid_val != from_mid);
    CHECK(from_null != mid_val);
    CHECK(mid_val != from_null);
    CHECK(rec_mid == mid_val);
    CHECK(mid_val == rec_mid);
    CHECK_FALSE(rec_mid != mid_val);
    CHECK_FALSE(mid_val != rec_mid);
    CHECK(rec_mid_null != mid_val);
    CHECK(mid_val != rec_mid_null);
    CHECK(from_rvalue == rec_ended);
    CHECK(rec_ended == from_rvalue);
    CHECK_FALSE(from_rvalue != rec_ended);
    CHECK_FALSE(rec_ended != from_rvalue);
    CHECK(from_rec_null == rec_ended_null);
    CHECK(rec_ended_null == from_rec_null);
    CHECK(from_rvalue != rec_ended_null);
    CHECK(rec_ended_null != from_rvalue);
    CHECK(from_opt == opt_leaf);
    CHECK(opt_leaf == from_opt);
    CHECK_FALSE(from_opt != opt_leaf);
    CHECK_FALSE(opt_leaf != from_opt);
    CHECK(from_opt_null == opt_leaf_null);
    CHECK(opt_leaf_null == from_opt_null);
    CHECK_FALSE(from_opt_null != opt_leaf_null);
    CHECK_FALSE(opt_leaf_null != from_opt_null);
    CHECK(from_opt_null != opt_leaf);
    CHECK(opt_leaf != from_opt_null);
    CHECK(from_opt != opt_leaf_null);
    CHECK(opt_leaf_null != from_opt);
    CHECK(from_mid.has_value());
    CHECK(from_mid == from_rec_mid);
    CHECK(from_opt.has_value());
    CHECK(from_opt == from_opt_rvalue);
    CHECK_FALSE(from_rec_null.has_value());
    CHECK_FALSE(from_rec_mid_null.has_value());
    CHECK_FALSE(from_opt_null.has_value());
    CHECK_FALSE(from_null.has_value());
    CHECK(from_rec_null == from_null);
    CHECK(from_opt_null == from_null);
    CHECK(from_opt_null == opt_leaf_null);

    // Broadened outbound conversion from recursive<Mid> to std::optional<Chain>
    // (sub-abstract widening via detail::widens_to, not only hglrt::inherits).
    const std::optional<Chain> opt_from_mid = rec_mid;
    REQUIRE(opt_from_mid.has_value());
    CHECK(*opt_from_mid == Chain{Sub{std::nullopt, 7}});
    CHECK(std::optional<Chain>(rec_mid) == opt_from_mid);
    const std::optional<Chain> opt_from_mid_null = rec_mid_null;
    CHECK_FALSE(opt_from_mid_null.has_value());

    // Assignments, field assignments, containers, and ternary branches.
    ChainOpt slot = std::nullopt;
    slot = Ended{std::nullopt, std::nullopt};
    CHECK(slot == from_rvalue);
    slot = rec_ended_null;
    CHECK_FALSE(slot.has_value());
    slot = opt_leaf;
    CHECK(slot == from_opt);
    slot = mid_val;
    CHECK(slot == from_mid);
    slot = std::nullopt;
    CHECK_FALSE(slot.has_value());

    Ended holder{std::nullopt, std::nullopt};
    holder.next = Ended{std::nullopt, std::nullopt};
    CHECK(holder.next == from_rvalue);
    holder.next = rec_ended;
    CHECK(holder.next == from_rec);

    const hglrt::list<ChainOpt> items{Ended{std::nullopt, std::nullopt}, rec_ended, opt_leaf, rec_mid};
    REQUIRE(items.size() == 4);
    CHECK(items[0] == from_rvalue);
    CHECK(items[1] == from_rec);
    CHECK(items[2] == from_opt);
    CHECK(items[3] == from_mid);

    const auto book = hglrt::dict_of<str, ChainOpt>({{"a", Ended{std::nullopt, std::nullopt}}, {"b", rec_ended}});
    CHECK(hglrt::entry_at(book, "a") == from_rvalue);
    CHECK(hglrt::entry_at(book, "b") == from_rec);

    const std::tuple<ChainOpt, ChainOpt> pair{rec_ended, opt_leaf};
    CHECK(std::get<0>(pair) == from_rec);
    CHECK(std::get<1>(pair) == from_opt);

    const bool flag = false;
    const ChainOpt picked = flag ? from_rvalue : rec_ended;
    CHECK(picked == from_rec);
    const ChainOpt picked_opt = flag ? from_rvalue : opt_leaf;
    CHECK(picked_opt == from_opt);

    // Unrelated types remain rejected.
    static_assert(!std::is_convertible_v<Point, ChainOpt>);
    static_assert(!std::is_convertible_v<hglrt::recursive<Link>, ChainOpt>);
    static_assert(!std::is_convertible_v<std::optional<Point>, ChainOpt>);
    static_assert(!std::is_convertible_v<std::optional<Link>, ChainOpt>);
}

TEST_CASE("a nullable given to a nullable's delta publishes its value alone (TYPE-14, TYPE-16g)") {
    using Delta = hglrt::nullable_delta<i64, i64>;
    const std::optional<i64> given = 7;
    const std::optional<i64> none;
    const std::optional<Delta> published = given;
    CHECK(published == std::optional<Delta>{Delta{7}});
    const std::optional<Delta> untouched = none;
    CHECK_FALSE(untouched.has_value());
    // Its property takes the nullable whole: a null there is published.
    CHECK(Delta::of(given) == Delta{7});
    CHECK(Delta::of(none) == Delta{});
    CHECK(std::optional<Delta>{Delta::of(none)}.has_value());
}

TEST_CASE("a window of a recursive nullable keeps its outer list (TST-4, TYPE-6, TYPE-11)") {
    // hgl-compiler#2099: the emitter holds a self-holding struct's nullable
    // as `recursive<Link>`, so its window is `list<recursive<Link>>`.
    using Window = hglrt::list<hglrt::recursive<Link>>;
    using Arrival = hglrt::nullable_delta<Link, Link>;
    CHECK(hglrt::type_name<hglrt::dict_delta<i64, Window, Arrival>>() ==
          "delta<dict<i64, list<Link?>>>");
    CHECK(hglrt::type_name<hglrt::list_delta<hglrt::list<Window>, Arrival>>() ==
          "delta<list<list<Link?>>>");
}

TEST_CASE("a user function named hash_of does not shadow hglrt::hash_of via ADL") {
    using colliding_hash::Point;
    CHECK(hash_of(Point{1, 2}) == "user");
    const hglrt::set<Point> points{Point{1, 2}, Point{3, 4}};
    CHECK(points.size() == 2);
    CHECK(points.contains(Point{1, 2}));
    CHECK_FALSE(points.contains(Point{5, 6}));
    const hglrt::dict<Point, i64> book{{Point{1, 2}, 10}, {Point{3, 4}, 20}};
    CHECK(hglrt::get_dict_K__T__K(book, Point{1, 2}) == std::optional<i64>{10});
    CHECK(hglrt::get_dict_K__T__K(book, Point{5, 6}) == std::nullopt);
    const hglrt::set<std::tuple<Point, i64>> tuples{{Point{1, 2}, 7}};
    CHECK(tuples.contains({Point{1, 2}, 7}));
    CHECK_FALSE(tuples.contains({Point{5, 6}, 7}));
}
