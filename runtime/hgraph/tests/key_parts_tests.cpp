// Unit tests of a key that goes by parts of its value (key_parts.h, TYPE-25): what is one
// key, which value is held, in values and in a dictionary that hgraph writes, the failure of
// an unstable part, and the key's names.
#include "core_nodes.h"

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
#include <vector>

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
    using hglrt::detail::identity_hash;
    CHECK(identity_hash(hglrt::set<Key>{low}) == identity_hash(hglrt::set<Key>{low}));
    CHECK_FALSE(identity_hash(hglrt::set<Key>{low}) == identity_hash(hglrt::set<Key>{high}));
    static_assert(hglrt::detail::holds_key_parts<std::tuple<i64, hglrt::set<Key>>>);
    static_assert(!hglrt::detail::holds_key_parts<hglrt::set<str>>);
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

/// The strike of the one member that `change` removes.
f64 removed_strike(const hglrt::set_delta<Key>& change) {
    REQUIRE(change.removed.size() == 1);
    return change.removed.begin()->value.strike;
}

TEST_CASE("a change inside a trace's change names the value held of a key (TYPE-25.4, TST-9)") {
    namespace testing = hglrt::testing;
    using Members = hglrt::set<Key>;
    using Change = hglrt::set_delta<Key>;
    const Change without{{}, {high}};
    const auto start = hglrt::datetime{};

    using Book = hglrt::dict<str, Members>;
    hglrt::dict_delta<str, Members> entry;
    entry.updated.insert_or_assign(str{"x"}, without);
    const auto book = testing::replay_items(
        testing::Dense<Book>{testing::Cell<Book>{testing::Whole<Book>{Book{{"x", Members{low}}}}},
                             testing::Cell<Book>{entry}},
        start);
    REQUIRE(book.size() == 2);
    CHECK(removed_strike(std::get<1>(book[1]).updated.find(str{"x"})->second) == 1.0);

    using Rows = hglrt::list<Members>;
    hglrt::list_delta<Rows> position;
    position.updated.emplace(0, without);
    const auto rows = testing::replay_items(
        testing::Dense<Rows>{testing::Cell<Rows>{testing::Whole<Rows>{Rows{Members{low}}}},
                             testing::Cell<Rows>{position}},
        start);
    REQUIRE(rows.size() == 2);
    CHECK(removed_strike(std::get<1>(rows[1]).updated.at(0)) == 1.0);

    // Through a dictionary, a list and a tuple.
    using Pair = std::tuple<i64, Members>;
    using Shelf = hglrt::dict<str, hglrt::list<Pair>>;
    hglrt::delta_t<Pair> pair;
    std::get<1>(pair.updated) = without;
    hglrt::list_delta<hglrt::list<Pair>> pairs;
    pairs.updated.emplace(0, pair);
    hglrt::delta_t<Shelf> shelf;
    shelf.updated.insert_or_assign(str{"x"}, pairs);
    const Shelf held{{"x", hglrt::list<Pair>{Pair{1, Members{low}}}}};
    const auto shelves = testing::replay_items(
        testing::Dense<Shelf>{testing::Cell<Shelf>{testing::Whole<Shelf>{held}}, testing::Cell<Shelf>{shelf}},
        start);
    REQUIRE(shelves.size() == 2);
    const auto& inner = std::get<1>(shelves[1]).updated.find(str{"x"})->second.updated.at(0);
    CHECK(removed_strike(*std::get<1>(inner.updated)) == 1.0);
}

// ---- A dictionary written straight to hgraph, more than once in an evaluation ----

/// The forms of a dictionary keyed by parts: `value` holds one entry under `key`, and
/// `removal` takes it out.
struct Scalars {
    using Schema = hgraph::TSD<Key, hgraph::TS<i64>>;
    using Value = hglrt::dict<Key, i64>;
    using Delta = hglrt::dict_delta<Key, i64>;
    static Value value(const Option& key) { return {{key, 1}}; }
    static Delta removal(const Option& key) { return {{}, {key}}; }
    static Delta update(const Option& key) { return {{{key, 1}}, {}}; }
};
struct Lists {
    using Schema = hgraph::TSD<Key, hgraph::TSL<hgraph::TS<i64>>>;
    using Value = hglrt::dict<Key, hglrt::list<i64>>;
    using Delta = hglrt::dict_delta<Key, hglrt::list<i64>>;
    static Value value(const Option& key) { return {{key, hglrt::list<i64>{1}}}; }
    static Delta removal(const Option& key) { return {{}, {key}}; }
    static Delta update(const Option& key) {
        hglrt::list_delta<hglrt::list<i64>> change;
        change.updated.emplace(0, 1);
        Delta made;
        made.updated.emplace(key, change);
        return made;
    }
};
struct Nested {
    using Schema = hgraph::TSD<str, Scalars::Schema>;
    using Value = hglrt::dict<str, Scalars::Value>;
    using Delta = hglrt::dict_delta<str, Scalars::Value>;
    static Value value(const Option& key) { return {{"x", Scalars::value(key)}}; }
    static Delta removal(const Option&) { return {{}, {"x"}}; }
    static Delta update(const Option& key) { return {{{"x", Scalars::update(key)}}, {}}; }
};

/// The same with a set of such keys as the key (TYPE-1), which has none of its own.
using Group = hglrt::set<Key>;
struct Groups {
    using Schema = hgraph::TSD<Group, hgraph::TS<i64>>;
    using Value = hglrt::dict<Group, i64>;
    using Delta = hglrt::dict_delta<Group, i64>;
    static Value value(const Option& key) { return {{Group{key}, 1}}; }
    static Delta removal(const Option& key) { return {{}, {Group{key}}}; }
    static Delta update(const Option& key) { return {{{Group{key}, 1}}, {}}; }
};
struct GroupLists {
    using Schema = hgraph::TSD<Group, hgraph::TSL<hgraph::TS<i64>>>;
    using Value = hglrt::dict<Group, hglrt::list<i64>>;
    using Delta = hglrt::dict_delta<Group, hglrt::list<i64>>;
    static Value value(const Option& key) { return {{Group{key}, hglrt::list<i64>{1}}}; }
    static Delta removal(const Option& key) { return {{}, {Group{key}}}; }
    static Delta update(const Option& key) {
        hglrt::list_delta<hglrt::list<i64>> change;
        change.updated.emplace(0, 1);
        Delta made;
        made.updated.emplace(Group{key}, change);
        return made;
    }
};
/// A set of such keys, and a dictionary of one.
struct Members {
    using Schema = hgraph::TSS<Key>;
    using Value = Group;
    using Delta = hglrt::set_delta<Key>;
    static Value value(const Option& key) { return {key}; }
    static Delta removal(const Option& key) { return {{}, {key}}; }
    static Delta update(const Option& key) { return {{key}, {}}; }
};
struct Rows {
    using Schema = hgraph::TSD<str, Members::Schema>;
    using Value = hglrt::dict<str, Group>;
    using Delta = hglrt::dict_delta<str, Group>;
    static Value value(const Option& key) { return {{"x", Members::value(key)}}; }
    static Delta removal(const Option& key) { return row(Members::removal(key)); }
    static Delta update(const Option& key) { return row(Members::update(key)); }

  private:
    static Delta row(const Members::Delta& change) {
        Delta made;
        made.updated.emplace(str{"x"}, change);
        return made;
    }
};

f64 strike_of(const Group& group) {
    f64 total = 0;
    for (const Key& key : group) {
        total += key.value.strike;
    }
    return total;
}

template <class K, class V>
f64 strike_of(const hglrt::dict<K, V>& book) {
    f64 total = 0;
    for (const auto& [key, entry] : book) {
        if constexpr (hglrt::is_keyed<K>::value) {
            total += key.value.strike;
        } else if constexpr (std::is_same_v<K, Group>) {
            total += strike_of(key);
        } else {
            total += strike_of(entry);
        }
    }
    return total;
}

const Option last{"a", 4.0};

template <class Form>
struct Rewrites {
    static constexpr auto name = "test::key_parts_rewrites";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<typename Form::Schema> out) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out, Form::value(low));
            break;
        case 1:
            // Held before the evaluation, so it has not gone.
            hglrt::publish(out, Form::removal(high));
            hglrt::publish(out, Form::value(high));
            break;
        case 2:
        case 4:
            hglrt::publish(out, Form::removal(high));
            break;
        case 3:
            hglrt::publish(out, Form::value(high));
            hglrt::publish(out, Form::removal(low));
            hglrt::publish(out, Form::value(last));
            break;
        default:
            hglrt::publish(out, Form::update(high));
            hglrt::publish(out, Form::removal(low));
            hglrt::publish(out, Form::update(last));
            // There now, so another value changes the entry alone.
            hglrt::publish(out, Form::update(low));
        }
    }
};

std::vector<f64> strikes_seen;

template <class Form>
struct Strikes {
    static constexpr auto name = "test::key_parts_strikes";

    static void eval(hgraph::In<"step", hgraph::TS<i64>>,
                     hgraph::In<"book", typename Form::Schema, hgraph::InputValidity::Unchecked> book) {
        strikes_seen.push_back(hglrt::fn_valid(book) ? strike_of(hglrt::checked_whole(book)) : 0.0);
    }
};

template <class Form>
std::vector<f64> rewritten(const hglrt::testing::Dense<i64>& steps) {
    strikes_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto step = hglrt_test::replayed(wiring, steps);
        hgraph::wire<Strikes<Form>>(wiring, step, hgraph::wire<Rewrites<Form>>(wiring, step));
    });
    return strikes_seen;
}

TEST_CASE("an evaluation that takes a key out and back holds the right value (TYPE-25.5, END-5)") {
    using Steps = hglrt::testing::Dense<i64>;
    CHECK(rewritten<Scalars>(Steps{0, 1, 2, 3, 4, 5}) == std::vector<f64>{1.0, 1.0, 0.0, 4.0, 0.0, 4.0});
    CHECK(rewritten<Lists>(Steps{0, 1, 2, 3, 4, 5}) == std::vector<f64>{1.0, 1.0, 0.0, 4.0, 0.0, 4.0});
    CHECK(rewritten<Groups>(Steps{0, 1, 2, 3, 4, 5}) == std::vector<f64>{1.0, 1.0, 0.0, 4.0, 0.0, 4.0});
    CHECK(rewritten<GroupLists>(Steps{0, 1, 2, 3, 4, 5}) == std::vector<f64>{1.0, 1.0, 0.0, 4.0, 0.0, 4.0});
    CHECK(rewritten<Members>(Steps{0, 1, 2, 3, 4, 5}) == std::vector<f64>{1.0, 1.0, 0.0, 4.0, 0.0, 4.0});
    CHECK(rewritten<Rows>(Steps{0, 1, 2, 3, 4, 5}) == std::vector<f64>{1.0, 1.0, 0.0, 4.0, 0.0, 4.0});
    // Also with nothing held before the evaluation.
    CHECK(rewritten<Groups>(Steps{5}) == std::vector<f64>{4.0});
    CHECK(rewritten<Members>(Steps{5}) == std::vector<f64>{4.0});
    // The row around the key leaves and comes back too.
    CHECK(rewritten<Nested>(Steps{0, 2, 3, 4, 5}) == std::vector<f64>{1.0, 0.0, 4.0, 0.0, 4.0});
}

TEST_CASE("a part that is not compared can hold an f64 (TYPE-25.3)") {
    std::string field;
    CHECK_FALSE(hglrt::detail::has_unstable_key(Key{low}, field));
    CHECK_FALSE(hglrt::detail::type_holds_f64<Key>::value);
}

} // namespace
