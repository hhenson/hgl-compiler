// Unit tests of a key that goes by parts of its value (key_parts.h, TYPE-25): what is one
// key, which value is held, in values and in a dictionary that hgraph writes, the failure of
// an unstable part, and the key's names.
#include "core_nodes.h"

#include <hglrt/collection_operations.h>
#include <hglrt/key_parts.h>
#include <hglrt/keyed.h>
#include <hglrt/nullable_collections.h>
#include <hglrt/part_writes.h>
#include <hglrt/sources.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <array>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>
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

using ById = hglrt::key_by::parts<false, hglrt::key_by::path<0>>;
using Key = hglrt::keyed<Option, ById>;
/// A set of such keys, which names no parts of its own (TYPE-1).
using Group = hglrt::set<Key>;

/// `abstract struct Holder { items: set<Option with key {.id}> }`, as the compiler
/// writes one.
class Holder {
  public:
    struct of_ : hglrt::held_value {
        [[nodiscard]] virtual hgraph::Value bundle_() const = 0;
        [[nodiscard]] virtual const Group& items() const = 0;
    };
    template <class S>
    struct as_ final : hglrt::held_as<of_, S> {
        using hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] hgraph::Value bundle_() const override {
            return hglrt::detail::leaf_bundle(this->held_);
        }
        [[nodiscard]] const Group& items() const override { return this->held_.items; }
        [[nodiscard]] std::shared_ptr<hglrt::held_value> copy_() const override {
            return std::make_shared<as_>(this->held_);
        }
    };

    Holder() = default;
    template <class S>
        requires hglrt::inherits<S, Holder>
    Holder(S value) : held_{std::make_shared<as_<S>>(std::move(value))} {
        hglrt::detail::register_leaf<S>();
    }

    [[nodiscard]] const Group& items() const { return held_->items(); }
    friend bool operator==(const Holder& lhs, const Holder& rhs) {
        return lhs.held_ && rhs.held_ ? lhs.held_->equal_(*rhs.held_) : !lhs.held_ && !rhs.held_;
    }

    hglrt::shared_held<of_> held_;
};

/// `struct Tray : Holder {}`.
struct Tray {
    Group items;

    friend bool operator==(const Tray&, const Tray&) = default;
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
template <>
struct hglrt::parents<t::Tray> {
    using type = std::tuple<t::Holder>;
};
template <>
struct hglrt::abstract_fields<t::Holder> {
    using types = std::tuple<t::Group>;
    static constexpr auto members = std::tuple{&t::Holder::items};
};
template <>
struct hglrt::fields<t::Tray> {
    static constexpr auto members = std::tuple{&t::Tray::items};
};
template <>
struct std::hash<t::Holder> {
    std::size_t operator()(const t::Holder& value) const { return hglrt::hash_of(value); }
};
template <>
struct std::hash<t::Tray> {
    std::size_t operator()(const t::Tray& value) const { return hglrt::hash_of(value); }
};
template <>
struct hgraph::value_schema_descriptor<t::Holder>
    : hgraph::value_schema_descriptor<
          hgraph::NominalBundle<"test.key_parts", "Holder", true, hgraph::BundleParents<>, hgraph::BundleArguments<>,
                                hgraph::Field<"items", hgraph::Set<t::Key>>>> {};
template <>
struct hgraph::native_bundle<t::Tray> {
    using schema = NominalBundle<"test.key_parts", "Tray", false, BundleParents<t::Holder>, BundleArguments<>,
                                 Field<"items", Set<t::Key>>>;
    static constexpr auto members = hglrt::fields<t::Tray>::members;
};
template <>
struct hglrt::type_named<t::Holder> {
    static constexpr std::string_view name = "test::Holder";
    static constexpr std::array<std::string_view, 1> fields{"items"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<t::Tray> {
    static constexpr std::string_view name = "test::Tray";
    static constexpr std::array<std::string_view, 1> fields{"items"};
    static constexpr bool delta = false;
};

namespace {

using namespace hglrt_key_parts_test;
namespace by = hglrt::key_by;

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
    // What an abstract struct holds is not in its type (TYPE-3).
    static_assert(hglrt::detail::holds_key_parts<hglrt::set<Holder>>);
    CHECK(Holder{Tray{{low}}} == Holder{Tray{{high}}});
    CHECK_FALSE(hglrt::same_identity(Holder{Tray{{low}}}, Holder{Tray{{high}}}));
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

/// The strike of the one key that `change` updates.
template <class D>
f64 updated_strike(const D& change) {
    REQUIRE(change.updated.size() == 1);
    return change.updated.begin()->first.value.strike;
}

TEST_CASE("a trace's change that sets no part brings no key (TYPE-25.4, TIME-7, TST-9)") {
    namespace testing = hglrt::testing;
    const auto start = hglrt::datetime{};
    // `change`, then `value` whole, then `next`: the strike that each publishes.
    const auto strikes = [&]<class Book>(const hglrt::delta_t<Book>& change, const Book& value,
                                         const hglrt::delta_t<Book>& next) {
        std::vector<f64> seen;
        for (const auto& item : testing::replay_items(
                 testing::Dense<Book>{testing::Cell<Book>{change}, testing::Cell<Book>{testing::Whole<Book>{value}},
                                      testing::Cell<Book>{next}},
                 start)) {
            seen.push_back(updated_strike(std::get<1>(item)));
        }
        return seen;
    };

    using Row = std::tuple<i64>;
    using Book = hglrt::dict<Key, Row>;
    hglrt::delta_t<Row> seven;
    std::get<0>(seven.updated) = i64{7};
    hglrt::delta_t<Book> none;
    none.updated.emplace(Key{low}, hglrt::delta_t<Row>{});
    hglrt::delta_t<Book> again;
    again.updated.emplace(Key{low}, seven);
    CHECK(strikes(none, Book{{Key{high}, Row{i64{7}}}}, again) == std::vector<f64>{1.0, 2.0, 2.0});

    // TYPE-16: a list is given a length though no position has a value, so the key is there.
    using Rows = hglrt::list<Row>;
    using Lists = hglrt::dict<Key, Rows>;
    hglrt::list_delta<Rows> position;
    position.updated.emplace(0, hglrt::delta_t<Row>{});
    hglrt::delta_t<Lists> length;
    length.updated.emplace(Key{low}, position);
    hglrt::delta_t<Lists> later;
    later.updated.emplace(Key{high}, position);
    CHECK(strikes(length, Lists{{Key{high}, Rows{Row{i64{7}}}}}, later) == std::vector<f64>{1.0, 1.0, 1.0});

    // An entry that holds a window has a delta of its own (TYPE-11).
    using Samples = std::tuple<hglrt::list<i64>>;
    using Arrival = hglrt::tuple_delta<Samples, i64>;
    using Arrivals = hglrt::dict_delta<Key, Samples, Arrival>;
    const auto arrivals = [](const Option& what, const Arrival& arrival) {
        Arrivals made;
        made.updated.emplace(Key{what}, arrival);
        return made;
    };
    Arrival sample;
    std::get<0>(sample.updated) = i64{7};
    testing::detail::Writer<hglrt::dict<Key, Samples>, Arrivals> writer;
    CHECK(updated_strike(writer.changed(arrivals(low, Arrival{}))) == 1.0);
    CHECK(updated_strike(writer.changed(arrivals(high, sample))) == 2.0);
    CHECK(updated_strike(writer.changed(arrivals(low, sample))) == 2.0);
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

TEST_CASE("a change of a nullable collection names the value held of a key (TYPE-14, TYPE-25.4, TST-9)") {
    namespace testing = hglrt::testing;
    using Members = hglrt::set<Key>;
    using Maybe = std::optional<Members>;
    const auto start = hglrt::datetime{};
    const hglrt::delta_t<Maybe> without{hglrt::set_delta<Key>{{}, {high}}};
    const auto items = testing::replay_items(
        testing::Dense<Maybe>{testing::Cell<Maybe>{testing::Whole<Maybe>{Members{low}}},
                              testing::Cell<Maybe>{without}},
        start);
    REQUIRE(items.size() == 2);
    const auto& change = std::get<1>(items[1]);
    REQUIRE(change.value.has_value());
    CHECK(removed_strike(*change.value) == 1.0);

    // So does one in an entry of a dictionary.
    using Book = hglrt::dict<str, Maybe>;
    hglrt::delta_t<Book> entry;
    entry.updated.emplace(str{"x"}, without);
    const auto book = testing::replay_items(
        testing::Dense<Book>{testing::Cell<Book>{testing::Whole<Book>{Book{{"x", Maybe{Members{low}}}}}},
                             testing::Cell<Book>{entry}},
        start);
    REQUIRE(book.size() == 2);
    const auto& inner = std::get<1>(book[1]).updated.find(str{"x"})->second;
    REQUIRE(inner.value.has_value());
    CHECK(removed_strike(*inner.value) == 1.0);
}

// ---- A dictionary written straight to hgraph, more than once in an evaluation ----

/// The key of the type `K` that `what` is, or that has it in it.
template <class K>
K key_with(const Option& what) {
    if constexpr (std::is_same_v<K, Holder>) {
        return Tray{{what}};
    } else {
        return K{what};
    }
}

/// The forms of a dictionary with keys of the type `K`: `value` holds one entry under
/// that of `what`, and `removal` takes it out.
template <class K>
struct Scalars {
    using Schema = hgraph::TSD<K, hgraph::TS<i64>>;
    using Value = hglrt::dict<K, i64>;
    using Delta = hglrt::dict_delta<K, i64>;
    static Value value(const Option& what) { return {{key_with<K>(what), 1}}; }
    static Delta removal(const Option& what) { return {{}, {key_with<K>(what)}}; }
    static Delta update(const Option& what) { return {{{key_with<K>(what), 1}}, {}}; }
};
template <class K>
struct Lists {
    using Schema = hgraph::TSD<K, hgraph::TSL<hgraph::TS<i64>>>;
    using Value = hglrt::dict<K, hglrt::list<i64>>;
    using Delta = hglrt::dict_delta<K, hglrt::list<i64>>;
    static Value value(const Option& what) { return {{key_with<K>(what), hglrt::list<i64>{1}}}; }
    static Delta removal(const Option& what) { return {{}, {key_with<K>(what)}}; }
    static Delta update(const Option& what) {
        hglrt::list_delta<hglrt::list<i64>> change;
        change.updated.emplace(0, 1);
        Delta made;
        made.updated.emplace(key_with<K>(what), change);
        return made;
    }
};
struct Nested {
    using Schema = hgraph::TSD<str, Scalars<Key>::Schema>;
    using Value = hglrt::dict<str, Scalars<Key>::Value>;
    using Delta = hglrt::dict_delta<str, Scalars<Key>::Value>;
    static Value value(const Option& what) { return {{"x", Scalars<Key>::value(what)}}; }
    static Delta removal(const Option&) { return {{}, {"x"}}; }
    static Delta update(const Option& what) { return {{{"x", Scalars<Key>::update(what)}}, {}}; }
};
/// A set of such keys.
template <class K>
struct Members {
    using Schema = hgraph::TSS<K>;
    using Value = hglrt::set<K>;
    using Delta = hglrt::set_delta<K>;
    static Value value(const Option& what) { return {key_with<K>(what)}; }
    static Delta removal(const Option& what) { return {{}, {key_with<K>(what)}}; }
    static Delta update(const Option& what) { return {{key_with<K>(what)}, {}}; }
};
/// A dictionary whose entry is of the form `Child`. A removal changes the entry and keeps it.
template <class Child>
struct Rows {
    using Schema = hgraph::TSD<str, typename Child::Schema>;
    using Value = hglrt::dict<str, typename Child::Value>;
    using Delta = typename hglrt::endpoint_read<Schema>::delta_type;
    static Value value(const Option& what) { return {{"x", Child::value(what)}}; }
    static Delta removal(const Option& what) { return row(Child::removal(what)); }
    static Delta update(const Option& what) { return row(Child::update(what)); }

  private:
    static Delta row(const typename Child::Delta& change) {
        Delta made;
        made.updated.emplace(str{"x"}, change);
        return made;
    }
};

/// A list that grows, whose one position is of the form `Child`. A removal changes the
/// position and keeps it.
template <class Child>
struct Growing {
    using Schema = hgraph::TSL<typename Child::Schema>;
    using Value = hglrt::list<typename Child::Value>;
    using Delta = typename hglrt::endpoint_read<Schema>::delta_type;
    static Value value(const Option& what) {
        Value made;
        made.push_back(Child::value(what));
        return made;
    }
    static Delta removal(const Option& what) { return position(Child::removal(what)); }
    static Delta update(const Option& what) { return position(Child::update(what)); }

  private:
    static Delta position(const typename Child::Delta& change) {
        Delta made;
        made.updated.emplace(i64{0}, change);
        return made;
    }
};

/// A tuple with such keys in its part of the form `Child`, whose parts an evaluation holds.
template <class Child>
struct Parted {
    using Schema =
        hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::TS<i64>>, hgraph::Field<"1", typename Child::Schema>>;
    using Value = std::tuple<i64, typename Child::Value>;
    using Delta = typename hglrt::endpoint_read<Schema>::delta_type;
    static Value value(const Option& what) { return Value{i64{1}, Child::value(what)}; }
    static Delta removal(const Option& what) { return change(Child::removal(what)); }
    static Delta update(const Option& what) { return change(Child::update(what)); }

  private:
    static Delta change(const typename Child::Delta& part) {
        Delta made;
        std::get<0>(made.updated) = i64{1};
        std::get<1>(made.updated) = part;
        return made;
    }
};
/// A dictionary with such keys whose entries have parts.
struct PartedEntries {
    using Pair = hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::TS<i64>>, hgraph::Field<"1", hgraph::TS<i64>>>;
    using Schema = hgraph::TSD<Key, Pair>;
    using Value = hglrt::dict<Key, std::tuple<i64, i64>>;
    using Delta = typename hglrt::endpoint_read<Schema>::delta_type;
    static Value value(const Option& what) { return {{Key{what}, std::tuple<i64, i64>{1, 2}}}; }
    static Delta removal(const Option& what) {
        Delta made;
        made.removed.insert(Key{what});
        return made;
    }
    static Delta update(const Option& what) {
        typename hglrt::endpoint_read<Pair>::delta_type change;
        std::get<0>(change.updated) = i64{1};
        std::get<1>(change.updated) = i64{2};
        Delta made;
        made.updated.emplace(Key{what}, change);
        return made;
    }
};

/// The strikes of the options in `value`, wherever in it they are.
template <class T>
f64 strike_of(const T& value) {
    if constexpr (std::is_same_v<T, Key>) {
        return value.value.strike;
    } else if constexpr (std::is_same_v<T, Holder>) {
        return strike_of(value.items());
    } else if constexpr (hglrt::detail::is_set<T>::value || hglrt::detail::is_list<T>::value) {
        f64 total = 0;
        for (const auto& member : value) {
            total += strike_of(member);
        }
        return total;
    } else if constexpr (hglrt::detail::is_dict<T>::value) {
        f64 total = 0;
        for (const auto& [key, entry] : value) {
            total += strike_of(key) + strike_of(entry);
        }
        return total;
    } else if constexpr (hglrt::detail::is_tuple<T>::value) {
        return std::apply([](const auto&... part) { return (strike_of(part) + ... + 0.0); }, value);
    } else {
        return 0;
    }
}

const Option last{"a", 4.0};

/// What an evaluation writes to `out` in each step.
template <class Form, class O>
void rewrite(O& out, i64 step) {
    switch (step) {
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
    case 5:
        hglrt::publish(out, Form::update(high));
        hglrt::publish(out, Form::removal(low));
        hglrt::publish(out, Form::update(last));
        // There now, so another value changes the entry alone.
        hglrt::publish(out, Form::update(low));
        break;
    case 6:
        // TIME-7: a value given whole is a change from what is held, so a key that
        // is there and in it has not gone.
        hglrt::publish(out, Form::update(low));
        hglrt::publish(out, Form::value(high));
        break;
    default:
        hglrt::publish(out, Form::value(low));
        hglrt::publish(out, Form::value(high));
        hglrt::publish(out, Form::value(last));
    }
}

/// `Staged`: the evaluation holds its writes, and otherwise each goes to hgraph.
template <class Form, bool Staged>
struct Rewrites {
    static constexpr auto name = Staged ? "test::key_parts_staged" : "test::key_parts_rewrites";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<typename Form::Schema> out) {
        if constexpr (Staged && hglrt::detail::staged_parts<typename Form::Schema>) {
            hglrt::PartsEvaluation<decltype(out)> evaluation{out};
            evaluation.run([&](const auto& out_) { rewrite<Form>(out_, step.value()); });
        } else if constexpr (Staged) {
            hglrt::KeyedEvaluation<decltype(out)> evaluation{out};
            evaluation.run([&](auto& out_) { rewrite<Form>(out_, step.value()); });
        } else {
            rewrite<Form>(out, step.value());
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

template <class Form, bool Staged>
std::vector<f64> rewritten(const hglrt::testing::Dense<i64>& steps) {
    strikes_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto step = hglrt_test::replayed(wiring, steps);
        hgraph::wire<Strikes<Form>>(wiring, step, hgraph::wire<Rewrites<Form, Staged>>(wiring, step));
    });
    return strikes_seen;
}

/// The strikes after the steps of `rewrite`, one after another and each from empty.
template <class Form, bool Staged = false>
void check_rewrites() {
    using Steps = hglrt::testing::Dense<i64>;
    CHECK(rewritten<Form, Staged>(Steps{0, 1, 2, 3, 4, 5}) == std::vector<f64>{1.0, 1.0, 0.0, 4.0, 0.0, 4.0});
    CHECK(rewritten<Form, Staged>(Steps{5}) == std::vector<f64>{4.0});
    CHECK(rewritten<Form, Staged>(Steps{6}) == std::vector<f64>{1.0});
    CHECK(rewritten<Form, Staged>(Steps{7}) == std::vector<f64>{1.0});
}

TEST_CASE("an evaluation that takes a key out and back holds the right value (TYPE-25.5, END-5, TIME-7)") {
    check_rewrites<Scalars<Key>>();
    check_rewrites<Scalars<Group>>();
    check_rewrites<Lists<Key>>();
    check_rewrites<Lists<Group>>();
    check_rewrites<Members<Key>>();
    check_rewrites<Rows<Members<Key>>>();
}

TEST_CASE("an evaluation that holds its writes keeps the same keys (TYPE-25.5, END-5, TIME-7)") {
    check_rewrites<Scalars<Key>, true>();
    check_rewrites<Scalars<Group>, true>();
    check_rewrites<Members<Key>, true>();
    check_rewrites<Rows<Members<Key>>, true>();
}

TEST_CASE("the parts that an evaluation holds keep the same keys (TYPE-25.5, END-5, TIME-7)") {
    check_rewrites<Parted<Members<Key>>, true>();
    check_rewrites<Rows<Parted<Members<Key>>>, true>();
    check_rewrites<PartedEntries, true>();
}

TEST_CASE("a list that grows keeps the same keys in its positions (TYPE-25.4, TYPE-16e, TIME-7)") {
    check_rewrites<Growing<Members<Key>>, true>();
    check_rewrites<Growing<Parted<Members<Key>>>, true>();
    // What holds the list is given whole, and the list with it.
    check_rewrites<Parted<Growing<Members<Key>>>, true>();
    check_rewrites<Rows<Growing<Members<Key>>>, true>();
    check_rewrites<Lists<Key>, true>();
    // A window has no keys, and the dictionary that it is an entry of has.
    using Samples = hgraph::TSW<i64, 3, 1>;
    static_assert(!hglrt::keyed_detail::KeyedWrites<Samples>::keeps_keys);
    static_assert(hglrt::keyed_detail::KeyedWrites<hgraph::TSD<Key, Samples>>::keeps_keys);
}

std::vector<f64> held_within;

/// What an evaluation reads of a key that it writes under another value (TYPE-25.4).
struct ReadsWithin {
    static constexpr auto name = "test::key_parts_reads_within";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<PartedEntries::Schema> out) {
        hglrt::KeyedEvaluation<decltype(out)> evaluation{out};
        evaluation.run([&](auto& out_) {
            hglrt::publish(out_, PartedEntries::update(step.value() == 0 ? low : high));
            held_within.push_back(strike_of(hglrt::checked_whole(out_)));
        });
    }
};

TEST_CASE("an evaluation reads the key held, not the one that its write names (TYPE-25.4, TIME-1)") {
    held_within.clear();
    strikes_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto step = hglrt_test::replayed(wiring, hglrt::testing::Dense<i64>{0, 1});
        // hgraph leaves out a node whose output has no reader.
        hgraph::wire<Strikes<PartedEntries>>(wiring, step, hgraph::wire<ReadsWithin>(wiring, step));
    });
    CHECK(held_within == std::vector<f64>{1.0, 1.0});
    CHECK(strikes_seen == std::vector<f64>{1.0, 1.0});
}

TEST_CASE("a key inside an abstract struct is the one that last came (TYPE-1, TYPE-3, END-5)") {
    check_rewrites<Scalars<Holder>>();
    check_rewrites<Lists<Holder>>();
    check_rewrites<Members<Holder>>();
    check_rewrites<Rows<Members<Holder>>>();
    check_rewrites<Scalars<Holder>, true>();
    check_rewrites<Rows<Members<Holder>>, true>();
}

TEST_CASE("the keys of a row that leaves and comes back are those that last came (TYPE-25.5, TIME-7)") {
    using Steps = hglrt::testing::Dense<i64>;
    CHECK(rewritten<Nested, false>(Steps{0, 2, 3, 4, 5}) == std::vector<f64>{1.0, 0.0, 4.0, 0.0, 4.0});
    CHECK(rewritten<Nested, true>(Steps{0, 2, 3, 4, 5}) == std::vector<f64>{1.0, 0.0, 4.0, 0.0, 4.0});
    CHECK(rewritten<Nested, false>(Steps{6}) == std::vector<f64>{1.0});
    CHECK(rewritten<Nested, true>(Steps{6}) == std::vector<f64>{1.0});
    CHECK(rewritten<Nested, false>(Steps{7}) == std::vector<f64>{1.0});
    CHECK(rewritten<Nested, true>(Steps{7}) == std::vector<f64>{1.0});
}

TEST_CASE("a part that is not compared can hold an f64 (TYPE-25.3)") {
    std::string field;
    CHECK_FALSE(hglrt::detail::has_unstable_key(Key{low}, field));
    CHECK_FALSE(hglrt::detail::type_holds_f64<Key>::value);
}

} // namespace
