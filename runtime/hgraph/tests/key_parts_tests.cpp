// Unit tests of a key that goes by parts of its value (key_parts.h, TYPE-25): what is one
// key, which value is held, the failure of an unstable part, and the key's names.
#include <hglrt/collection_operations.h>
#include <hglrt/key_parts.h>
#include <hglrt/keyed.h>
#include <hglrt/sources.h>

#include <doctest/doctest.h>

#include <array>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>

namespace hglrt_key_parts_test {

using hglrt::f64;
using hglrt::i64;
using hglrt::str;

/// `struct Option { id: str, strike: f64 }`.
struct Option {
    str id;
    f64 strike;

    friend bool operator==(const Option&, const Option&) = default;
};

/// `struct Leg { size: i64, what: Option? }`.
struct Leg {
    i64 size;
    std::optional<Option> what;

    friend bool operator==(const Leg&, const Leg&) = default;
};

} // namespace hglrt_key_parts_test

namespace t = hglrt_key_parts_test;

template <>
struct hglrt::fields<t::Option> {
    static constexpr auto members = std::tuple{&t::Option::id, &t::Option::strike};
};
template <>
struct hglrt::type_named<t::Option> {
    static constexpr std::string_view name = "test::Option";
    static constexpr std::array<std::string_view, 2> fields{"id", "strike"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::fields<t::Leg> {
    static constexpr auto members = std::tuple{&t::Leg::size, &t::Leg::what};
};
template <>
struct hglrt::type_named<t::Leg> {
    static constexpr std::string_view name = "test::Leg";
    static constexpr std::array<std::string_view, 2> fields{"size", "what"};
    static constexpr bool delta = false;
};

namespace {

using namespace hglrt_key_parts_test;
namespace by = hglrt::key_by;

using ById = by::parts<false, by::path<0>>;
using Key = hglrt::keyed<Option, ById>;

const Option low{"a", 1.0};
const Option high{"a", 2.0};
const Option other{"b", 3.0};

TEST_CASE("a set with a key's parts holds the first value of each key (TYPE-25.2, .4)") {
    hglrt::set<Key> held{low, high, other};
    CHECK(held.size() == 2);
    CHECK(held.find(Key{high})->value == low);
    CHECK(low != high);
    held.insert(high);
    CHECK(held.find(Key{high})->value == low);
    CHECK(held == hglrt::set<Key>{high, other});
    CHECK(hglrt::hash_of(held) == hglrt::hash_of(hglrt::set<Key>{other, high}));
    CHECK(hglrt::has_set_T__T<Key>(held, high));
    // Once the key has gone, the next value that brings it is held.
    hglrt::remove_set_T__T<Key>(held, high);
    held.insert(high);
    CHECK(held.find(Key{low})->value == high);
}

TEST_CASE("an entry changes under another value of its key, and keeps the key (TYPE-25.4)") {
    auto book = hglrt::dict_of<Key, i64>({{low, 1}, {high, 2}});
    CHECK(book.size() == 1);
    hglrt::entry(book, high) = 3;
    CHECK(hglrt::entry_at(book, high) == 3);
    f64 strikes = 0;
    for (const auto& [what, count] : hglrt::plain_keys(book)) {
        static_assert(std::is_same_v<decltype(what), const Option&>);
        strikes += what.strike * static_cast<f64>(count);
    }
    CHECK(strikes == 3.0);
}

TEST_CASE("a null on the way to a part makes the part null (TYPE-25.10)") {
    using LegKey = hglrt::keyed<Leg, by::parts<false, by::path<1, 0>>>;
    CHECK(LegKey{Leg{1, low}} == LegKey{Leg{2, high}});
    CHECK_FALSE(LegKey{Leg{1, low}} == LegKey{Leg{1, std::nullopt}});
    CHECK(LegKey{Leg{1, std::nullopt}} == LegKey{Leg{2, std::nullopt}});
    CHECK(hglrt::hash_of(LegKey{Leg{1, low}}) == hglrt::hash_of(LegKey{Leg{2, high}}));
    CHECK(hglrt::type_name<LegKey>() == "test::Leg with key {.what.id}");
}

TEST_CASE("the parts follow a struct through what holds it in a key (TYPE-25.9)") {
    using Nullable = by::inside<ById>;
    using Placed = hglrt::keyed<std::tuple<str, std::optional<Option>>, by::each<by::whole, Nullable>>;
    const hglrt::set<Placed> placed{std::tuple{"x", low}, std::tuple{"x", high}, std::tuple{"x", std::nullopt}};
    CHECK(placed.size() == 2);
    CHECK(hglrt::type_name<hglrt::set<Placed>>() == "set<tuple<str, test::Option? with key {.id}>>");

    using Listed = hglrt::keyed<hglrt::list<Option>, by::inside<ById>>;
    CHECK(Listed{{low, other}} == Listed{{high, other}});
    CHECK_FALSE(Listed{{low, other}} == Listed{{other, low}});

    using Rows = hglrt::keyed<hglrt::dict<str, Option>, by::entries<ById>>;
    const Rows left{hglrt::dict<str, Option>{{"x", low}, {"y", other}}};
    const Rows right{hglrt::dict<str, Option>{{"y", other}, {"x", high}}};
    CHECK(left == right);
    CHECK(hglrt::hash_of(left) == hglrt::hash_of(right));
}

TEST_CASE("a configuration is told apart by the value a key holds (TYPE-25.4, FN-3)") {
    CHECK(hglrt::same_identity(hglrt::set<Key>{low}, hglrt::set<Key>{low}));
    CHECK_FALSE(hglrt::same_identity(hglrt::set<Key>{low}, hglrt::set<Key>{high}));
    static_assert(hglrt::detail::holds_key_parts<std::tuple<i64, hglrt::set<Key>>>);
    static_assert(!hglrt::detail::holds_key_parts<hglrt::set<str>>);
    using Unshared = hglrt::configured<hglrt::list<Key>, hglrt::never_shared>;
    CHECK_FALSE(Unshared{{low}} == Unshared{{high}});
}

TEST_CASE("a trace's change names the value held of a key (TYPE-25.4, TST-9)") {
    namespace testing = hglrt::testing;
    using Members = hglrt::set<Key>;
    testing::detail::Publisher<Members> members;
    static_cast<void>(members(testing::Cell<Members>{testing::Whole<Members>{Members{low}}}));
    CHECK(members(testing::Cell<Members>{testing::Whole<Members>{Members{high}}}) == hglrt::set_delta<Key>{});
    const auto left = members(testing::Cell<Members>{hglrt::set_delta<Key>{{}, {high}}});
    REQUIRE(left.removed.size() == 1);
    CHECK(left.removed.begin()->value == low);

    using Book = hglrt::dict<Key, i64>;
    testing::detail::Publisher<Book> book;
    static_cast<void>(book(testing::Cell<Book>{testing::Whole<Book>{Book{{low, 1}}}}));
    const auto changed = book(testing::Cell<Book>{testing::Whole<Book>{Book{{high, 2}}}});
    REQUIRE(changed.updated.size() == 1);
    CHECK(changed.updated.begin()->first.value == low);
    CHECK(changed.updated.begin()->second == 2);
}

TEST_CASE("a part that is not compared can hold an f64 (TYPE-25.3)") {
    std::string field;
    CHECK_FALSE(hglrt::detail::has_unstable_key(Key{low}, field));
    CHECK_FALSE(hglrt::detail::type_holds_f64<Key>::value);
}

} // namespace
