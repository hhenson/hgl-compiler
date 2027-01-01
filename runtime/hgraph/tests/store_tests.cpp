// Unit tests of what the run's store holds (capabilities.h, CAP-6: "a
// run-wide store of ordinary values under string keys"): a bundled struct is
// stored as its own nominal bundle `hgraph::Value` (hgraph#1834), a tuple or
// a fixed list of parts hgraph packs as its native value (hgraph#2000), and
// every other ordinary value — sets, dictionaries, deltas, lists, non-bundled
// structs, and generic structs instantiated with non-bundle types — is kept
// whole in `Stored<V>`.
#include <hglrt/collections.h>
#include <hglrt/hglrt.h>
#include <hglrt/keyed.h>
#include <hglrt/structs.h>

#include <doctest/doctest.h>
#include <hgraph/runtime/global_state.h>
#include <hgraph/types/generated.h>

#include <array>
#include <cmath>
#include <optional>
#include <source_location>
#include <string>
#include <tuple>

namespace hglrt_store_test {

using hglrt::f64;
using hglrt::i64;
using hglrt::str;

enum class Side { buy, sell };

constexpr hglrt::EnumNames<Side, 2> hgl_enum(Side) noexcept {
    return {"test.store::Side", {{Side::buy, "buy"}, {Side::sell, "sell"}}};
}

/// `struct Quote { bid: i64, ask: i64 }`, written as the compiler writes a
/// struct: an aggregate, `hglrt::fields` of it, and `hgraph::native_bundle`
/// of it, which makes its schema with hgraph a bundle.
struct Quote {
    i64 bid;
    i64 ask;
    friend bool operator==(const Quote&, const Quote&) = default;
};

/// A distinct nominal struct with identical field names and types (CAP-6).
struct OtherQuote {
    i64 bid;
    i64 ask;
    friend bool operator==(const OtherQuote&, const OtherQuote&) = default;
};

/// A bundled struct with nested bundle, optional scalar, optional bundle,
/// named enum, floating-point, growing list, fixed list, empty fixed list,
/// list of bundles, and list of optionals.
struct RichBundle {
    Quote top;
    std::optional<str> note;
    std::optional<Quote> backup;
    Side side;
    f64 price;
    hglrt::list<i64> sizes;
    std::array<i64, 2> bounds;
    std::array<i64, 0> empty;
    hglrt::list<Quote> depth;
    hglrt::list<std::optional<i64>> flags;
    friend bool operator==(const RichBundle&, const RichBundle&) = default;
};

/// A generic bundled struct emitted as the compiler emits `Box<T>`.
template <class T>
struct Box {
    T value;
    i64 count;
    friend bool operator==(const Box&, const Box&) = default;
};

/// A generic bundled struct whose type parameter appears only in
/// `BundleArguments`, not in any field.
template <class T>
struct Phantom {
    i64 id;
    friend bool operator==(const Phantom&, const Phantom&) = default;
};

/// A bundled struct exercising HGL's temporal and error scalar fields.
struct EventRecord {
    hglrt::civil_datetime local;
    hglrt::tenor period;
    hglrt::error err;
    friend bool operator==(const EventRecord&, const EventRecord&) = default;
};

/// A non-bundled struct (e.g. holding a set, so the compiler emits no
/// `hgraph::native_bundle` for it).
struct Tagged {
    hglrt::set<i64> tags;
    friend bool operator==(const Tagged&, const Tagged&) = default;
};

} // namespace hglrt_store_test

namespace st = hglrt_store_test;

template <>
struct hglrt::fields<st::Quote> {
    static constexpr auto members = std::tuple{&st::Quote::bid, &st::Quote::ask};
};

template <>
struct hgraph::native_bundle<st::Quote> {
    using schema = NominalBundle<"test.store", "Quote", false, BundleParents<>, BundleArguments<>,
                                 Field<"bid", Int>, Field<"ask", Int>>;
    static constexpr auto members = ::hglrt::fields<st::Quote>::members;
};

template <>
struct hglrt::fields<st::OtherQuote> {
    static constexpr auto members = std::tuple{&st::OtherQuote::bid, &st::OtherQuote::ask};
};

template <>
struct hgraph::native_bundle<st::OtherQuote> {
    using schema = NominalBundle<"test.store", "OtherQuote", false, BundleParents<>, BundleArguments<>,
                                 Field<"bid", Int>, Field<"ask", Int>>;
    static constexpr auto members = ::hglrt::fields<st::OtherQuote>::members;
};

template <>
struct hglrt::fields<st::RichBundle> {
    static constexpr auto members =
        std::tuple{&st::RichBundle::top,    &st::RichBundle::note,   &st::RichBundle::backup,
                   &st::RichBundle::side,   &st::RichBundle::price,  &st::RichBundle::sizes,
                   &st::RichBundle::bounds, &st::RichBundle::empty,  &st::RichBundle::depth,
                   &st::RichBundle::flags};
};

template <>
struct hgraph::native_bundle<st::RichBundle> {
    using schema = NominalBundle<
        "test.store", "RichBundle", false, BundleParents<>, BundleArguments<>,
        Field<"top", native_bundle<st::Quote>::schema>, Field<"note", Optional<Str>>,
        Field<"backup", Optional<native_bundle<st::Quote>::schema>>, Field<"side", st::Side>,
        Field<"price", Float>, Field<"sizes", ::hglrt::list_value<Int>>,
        Field<"bounds", ::hglrt::list_value<Int, 2>>, Field<"empty", ::hglrt::list_value<Int, 0>>,
        Field<"depth", ::hglrt::list_value<native_bundle<st::Quote>::schema>>,
        Field<"flags", ::hglrt::list_value<Optional<Int>>>>;
    static constexpr auto members = ::hglrt::fields<st::RichBundle>::members;
};

template <class T>
struct hglrt::fields<st::Box<T>> {
    static constexpr auto members = std::tuple{&st::Box<T>::value, &st::Box<T>::count};
};

template <class T>
struct hgraph::native_bundle<st::Box<T>> {
    using schema =
        NominalBundle<"test.store", "Box", false, BundleParents<>, BundleArguments<::hglrt::bundle_value<T>>,
                      Field<"value", ::hglrt::bundle_value<T>>, Field<"count", Int>>;
    static constexpr auto members = ::hglrt::fields<st::Box<T>>::members;
};

template <class T>
struct hglrt::fields<st::Phantom<T>> {
    static constexpr auto members = std::tuple{&st::Phantom<T>::id};
};

template <class T>
struct hgraph::native_bundle<st::Phantom<T>> {
    using schema = NominalBundle<"test.store", "Phantom", false, BundleParents<>,
                                 BundleArguments<::hglrt::bundle_value<T>>, Field<"id", Int>>;
    static constexpr auto members = ::hglrt::fields<st::Phantom<T>>::members;
};

template <>
struct hglrt::fields<st::EventRecord> {
    static constexpr auto members =
        std::tuple{&st::EventRecord::local, &st::EventRecord::period, &st::EventRecord::err};
};

template <>
struct hgraph::native_bundle<st::EventRecord> {
    using schema = NominalBundle<"test.store", "EventRecord", false, BundleParents<>, BundleArguments<>,
                                 Field<"local", CivilDateTime>, Field<"period", Tenor>,
                                 Field<"err", hglrt::error>>;
    static constexpr auto members = ::hglrt::fields<st::EventRecord>::members;
};

namespace {

using hglrt::i64;

/// Puts `value` under `key` of a store of its own and gets it back.
template <class V>
V put_and_got(const V& value) {
    hgraph::GlobalState state;
    const hglrt::GlobalState store{state.view()};
    hglrt::put_GlobalState_str_V(store, "key", value);
    return hglrt::get_GlobalState_str<V>(store, "key");
}

} // namespace

TEST_CASE("a constant admits a packable bundled part and no unsupported specialization (NUM-2, FN-3)") {
    using hglrt::f64;
    static_assert(hglrt::detail::native_constant<std::tuple<st::Box<i64>, f64>>);
    static_assert(hglrt::detail::native_constant<std::array<st::RichBundle, 2>>);
    static_assert(!hglrt::detail::native_constant<std::tuple<st::Box<hglrt::set<i64>>, f64>>);
    static_assert(!hglrt::detail::native_constant<std::array<st::Box<hglrt::set<i64>>, 2>>);
    static_assert(!hglrt::detail::native_constant<std::tuple<st::Phantom<hglrt::set<i64>>, f64>>);
    static_assert(!hglrt::detail::native_constant<std::tuple<st::Tagged, f64>>);
}

TEST_CASE("a bundled struct is stored as its own nominal bundle value, not Stored<V> (CAP-6)") {
    CHECK(put_and_got(st::Quote{1, 2}) == st::Quote{1, 2});

    hgraph::GlobalState state;
    const hglrt::GlobalState store{state.view()};
    hglrt::put_GlobalState_str_V(store, "quote", st::Quote{1, 2});

    // Stored directly as hgraph's nominal bundle, not wrapped in Stored<Quote>.
    const hgraph::ValueView raw = state.view().get("quote");
    REQUIRE(raw.is_bundle());
    CHECK(raw.try_as<hglrt::detail::Stored<st::Quote>>() == nullptr);
    CHECK(raw.schema() == hgraph::scalar_descriptor<st::Quote>::value_meta());
    CHECK(raw.as_bundle().at(0).checked_as<i64>() == 1);
    CHECK(raw.as_bundle().at(1).checked_as<i64>() == 2);

    // Overwriting with the same bundled struct type updates the stored value.
    hglrt::put_GlobalState_str_V(store, "quote", st::Quote{5, 6});
    CHECK(hglrt::get_GlobalState_str<st::Quote>(store, "quote") == st::Quote{5, 6});

    // A nominal bundle seeded directly via hgraph's Value is read back whole.
    state.view().set("seeded", hgraph::Value{st::Quote{7, 8}});
    CHECK(hglrt::get_GlobalState_str<st::Quote>(store, "seeded") == st::Quote{7, 8});

    // Copying GlobalState preserves bundled struct entries.
    hgraph::GlobalState copied;
    copied.view().copy_from(state.view());
    CHECK(copied.view().get("quote").is_bundle());
    CHECK(hglrt::get_GlobalState_str<st::Quote>(hglrt::GlobalState{copied.view()}, "quote") ==
          st::Quote{5, 6});
}

TEST_CASE("a bundled struct key keeps its exact nominal type in the store (CAP-6)") {
    hgraph::GlobalState state;
    const hglrt::GlobalState store{state.view()};
    hglrt::put_GlobalState_str_V(store, "quote", st::Quote{1, 2});

    // Missing key reports value.missing_key.
    const auto missing = hglrt::get_store_result<st::Quote>(store, "absent");
    REQUIRE_FALSE(missing.has_value());
    CHECK(missing.error().code == hglrt::codes::missing_key);

    // Reading or writing a scalar against a bundled struct key fails with store_key_type.
    const auto as_int = hglrt::get_store_result<i64>(store, "quote");
    REQUIRE_FALSE(as_int.has_value());
    CHECK(as_int.error().code == hglrt::codes::store_key_type);
    CHECK_THROWS_AS((void)hglrt::get_GlobalState_str<i64>(store, "quote"), hglrt::Failure);
    CHECK_THROWS_AS(hglrt::put_GlobalState_str_V(store, "quote", i64{3}), hglrt::Failure);

    // A structurally identical but nominally distinct bundled struct is rejected.
    const auto as_other = hglrt::get_store_result<st::OtherQuote>(store, "quote");
    REQUIRE_FALSE(as_other.has_value());
    CHECK(as_other.error().code == hglrt::codes::store_key_type);
    CHECK_THROWS_AS(hglrt::put_GlobalState_str_V(store, "quote", st::OtherQuote{1, 2}), hglrt::Failure);

    // An optional of the same struct is a distinct type.
    CHECK_THROWS_AS((void)hglrt::get_GlobalState_str<std::optional<st::Quote>>(store, "quote"),
                    hglrt::Failure);
    CHECK_THROWS_AS(hglrt::put_GlobalState_str_V(store, "quote", std::optional<st::Quote>{st::Quote{1, 2}}),
                    hglrt::Failure);
    CHECK(hglrt::get_GlobalState_str<st::Quote>(store, "quote") == st::Quote{1, 2});

    // Reverse direction: a scalar or optional key rejects a bundled struct.
    hglrt::put_GlobalState_str_V(store, "count", i64{9});
    const auto int_as_quote = hglrt::get_store_result<st::Quote>(store, "count");
    REQUIRE_FALSE(int_as_quote.has_value());
    CHECK(int_as_quote.error().code == hglrt::codes::store_key_type);
    CHECK_THROWS_AS(hglrt::put_GlobalState_str_V(store, "count", st::Quote{1, 2}), hglrt::Failure);
    CHECK(hglrt::get_GlobalState_str<i64>(store, "count") == 9);

    hglrt::put_GlobalState_str_V(store, "maybe", std::optional<st::Quote>{});
    CHECK_THROWS_AS((void)hglrt::get_GlobalState_str<st::Quote>(store, "maybe"), hglrt::Failure);
    CHECK_THROWS_AS(hglrt::put_GlobalState_str_V(store, "maybe", st::Quote{1, 2}), hglrt::Failure);
    CHECK_FALSE(hglrt::get_GlobalState_str<std::optional<st::Quote>>(store, "maybe").has_value());
}

TEST_CASE("a bundled struct with nested, optional, enum, float and list fields is stored as a bundle (CAP-6)") {
    hgraph::GlobalState state;
    const hglrt::GlobalState store{state.view()};

    st::RichBundle original{
        .top = st::Quote{10, 12},
        .note = hglrt::str{"open"},
        .backup = st::Quote{9, 11},
        .side = st::Side::sell,
        .price = -0.0,
        .sizes = hglrt::list<i64>{1, 2, 3},
        .bounds = {4, 5},
        .empty = {},
        .depth = hglrt::list<st::Quote>{st::Quote{8, 9}, st::Quote{7, 10}},
        .flags = hglrt::list<std::optional<i64>>{std::nullopt, 42},
    };
    hglrt::put_GlobalState_str_V(store, "rich", original);
    // Mutating the caller's copy does not affect what is stored.
    original.sizes.push_back(99);
    original.depth.clear();

    REQUIRE(state.view().get("rich").is_bundle());
    const st::RichBundle loaded = hglrt::get_GlobalState_str<st::RichBundle>(store, "rich");
    CHECK(loaded.top == st::Quote{10, 12});
    CHECK(loaded.note == hglrt::str{"open"});
    CHECK(loaded.backup == st::Quote{9, 11});
    CHECK(loaded.side == st::Side::sell);
    CHECK(std::signbit(loaded.price));
    CHECK(loaded.sizes == hglrt::list<i64>{1, 2, 3});
    CHECK(loaded.bounds == std::array<i64, 2>{4, 5});
    CHECK(loaded.depth == hglrt::list<st::Quote>{st::Quote{8, 9}, st::Quote{7, 10}});
    CHECK(loaded.flags == hglrt::list<std::optional<i64>>{std::nullopt, 42});

    // Empty optionals round-trip cleanly too.
    st::RichBundle sparse{
        .top = st::Quote{1, 2},
        .note = std::nullopt,
        .backup = std::nullopt,
        .side = st::Side::buy,
        .price = 0.0,
        .sizes = {},
        .bounds = {0, 0},
        .empty = {},
        .depth = {},
        .flags = {},
    };
    hglrt::put_GlobalState_str_V(store, "rich", sparse);
    const st::RichBundle loaded_sparse = hglrt::get_GlobalState_str<st::RichBundle>(store, "rich");
    CHECK(loaded_sparse == sparse);
    CHECK_FALSE(std::signbit(loaded_sparse.price));

    // Temporal and error scalar fields retain their data in a bundle (ERR-4).
    st::EventRecord event{
        .local = hglrt::civil_datetime{hglrt::date{std::chrono::year{2026}, std::chrono::month{12},
                                                   std::chrono::day{6}},
                                       15, 30},
        .period = hglrt::tenor::months_days(0, 5),
        .err = hglrt::make_error("boom", "demo.boom"),
    };
    event.err.place.where = std::source_location::current();
    hglrt::put_GlobalState_str_V(store, "event", event);
    REQUIRE(state.view().get("event").is_bundle());
    const st::EventRecord loaded_event = hglrt::get_GlobalState_str<st::EventRecord>(store, "event");
    CHECK(loaded_event == event);
    CHECK(loaded_event.err.place.where.line() == event.err.place.where.line());
    CHECK(loaded_event.err.code == std::optional<std::string>{"demo.boom"});
}

TEST_CASE("generic and non-bundled structs choose bundle or Stored<V> appropriately (CAP-6)") {
    hgraph::GlobalState state;
    const hglrt::GlobalState store{state.view()};

    // Generic structs instantiated with bundle-supported types store as bundles.
    hglrt::put_GlobalState_str_V(store, "box_int", st::Box<i64>{42, 1});
    CHECK(state.view().get("box_int").is_bundle());
    CHECK(hglrt::get_GlobalState_str<st::Box<i64>>(store, "box_int") == st::Box<i64>{42, 1});

    hglrt::put_GlobalState_str_V(store, "box_quote", st::Box<st::Quote>{st::Quote{3, 4}, 2});
    CHECK(state.view().get("box_quote").is_bundle());
    CHECK(hglrt::get_GlobalState_str<st::Box<st::Quote>>(store, "box_quote") ==
          st::Box<st::Quote>{st::Quote{3, 4}, 2});

    hglrt::put_GlobalState_str_V(store, "box_list", st::Box<hglrt::list<i64>>{hglrt::list<i64>{7, 8}, 3});
    CHECK(state.view().get("box_list").is_bundle());
    CHECK(hglrt::get_GlobalState_str<st::Box<hglrt::list<i64>>>(store, "box_list") ==
          st::Box<hglrt::list<i64>>{hglrt::list<i64>{7, 8}, 3});

    hglrt::put_GlobalState_str_V(store, "phantom_int", st::Phantom<i64>{5});
    CHECK(state.view().get("phantom_int").is_bundle());
    CHECK(hglrt::get_GlobalState_str<st::Phantom<i64>>(store, "phantom_int") == st::Phantom<i64>{5});

    // Generic structs instantiated with types hgraph cannot pack into a native
    // bundle (sets, tuples, optional lists, phantom set arg) fall back to Stored<V>.
    const st::Box<hglrt::set<i64>> box_set{hglrt::set<i64>{1, 2}, 4};
    hglrt::put_GlobalState_str_V(store, "box_set", box_set);
    CHECK(state.view().get("box_set").is_atomic());
    CHECK(hglrt::get_GlobalState_str<st::Box<hglrt::set<i64>>>(store, "box_set") == box_set);

    using pair = std::tuple<i64, hglrt::str>;
    const st::Box<pair> box_tuple{pair{1, "a"}, 5};
    hglrt::put_GlobalState_str_V(store, "box_tuple", box_tuple);
    CHECK(state.view().get("box_tuple").is_atomic());
    CHECK(hglrt::get_GlobalState_str<st::Box<pair>>(store, "box_tuple") == box_tuple);

    const st::Box<std::optional<hglrt::list<i64>>> box_opt_list{hglrt::list<i64>{9}, 6};
    hglrt::put_GlobalState_str_V(store, "box_opt_list", box_opt_list);
    CHECK(state.view().get("box_opt_list").is_atomic());
    CHECK(hglrt::get_GlobalState_str<st::Box<std::optional<hglrt::list<i64>>>>(store, "box_opt_list") ==
          box_opt_list);

    const st::Phantom<hglrt::set<i64>> phantom_set{8};
    hglrt::put_GlobalState_str_V(store, "phantom_set", phantom_set);
    CHECK(state.view().get("phantom_set").is_atomic());
    CHECK(hglrt::get_GlobalState_str<st::Phantom<hglrt::set<i64>>>(store, "phantom_set") == phantom_set);

    // Non-bundled structs fall back to Stored<V>.
    const st::Tagged tagged{hglrt::set<i64>{10, 20}};
    hglrt::put_GlobalState_str_V(store, "tagged", tagged);
    CHECK(state.view().get("tagged").is_atomic());
    CHECK(hglrt::get_GlobalState_str<st::Tagged>(store, "tagged") == tagged);
}

TEST_CASE("a tuple, a set, a dictionary and a delta put in the store are got back as themselves (CAP-6)") {
    using pair = std::tuple<i64, hglrt::str>;
    CHECK(put_and_got(pair{1, "x"}) == pair{1, "x"});
    CHECK(put_and_got(hglrt::set<i64>{1, 2}) == hglrt::set<i64>{1, 2});
    hglrt::dict<hglrt::str, i64> book;
    book.emplace("a", 1);
    CHECK(put_and_got(book) == book);
    hglrt::set_delta<i64> change;
    change.added.insert(3);
    CHECK(put_and_got(change).added == change.added);
    // A nullable's null is a value the key holds.
    CHECK_FALSE(put_and_got(std::optional<i64>{}).has_value());
}

TEST_CASE("a pair and a fixed list are stored as their native values, not Stored<V> (CAP-6)") {
    using pair = std::tuple<i64, hglrt::str>;
    using fixed = std::array<i64, 2>;
    using nested = std::tuple<std::array<st::Quote, 2>, std::tuple<st::Side, hglrt::f64>>;
    static_assert(hglrt::detail::store_as_container<pair>);
    static_assert(hglrt::detail::store_as_container<fixed>);
    static_assert(hglrt::detail::store_as_container<nested>);

    hgraph::GlobalState state;
    const hglrt::GlobalState store{state.view()};

    hglrt::put_GlobalState_str_V(store, "pair", pair{1, "x"});
    const hgraph::ValueView raw_pair = state.view().get("pair");
    REQUIRE(raw_pair.schema() == hgraph::scalar_descriptor<pair>::value_meta());
    CHECK(raw_pair.try_as<hglrt::detail::Stored<pair>>() == nullptr);
    CHECK(raw_pair.as_tuple().at(1).checked_as<hglrt::str>() == "x");
    CHECK(hglrt::get_GlobalState_str<pair>(store, "pair") == pair{1, "x"});

    hglrt::put_GlobalState_str_V(store, "fixed", fixed{3, 4});
    const hgraph::ValueView raw_fixed = state.view().get("fixed");
    REQUIRE(raw_fixed.schema() == hgraph::scalar_descriptor<fixed>::value_meta());
    CHECK(raw_fixed.as_list().size() == 2);
    CHECK(hglrt::get_GlobalState_str<fixed>(store, "fixed") == fixed{3, 4});

    const nested original{{st::Quote{1, 2}, st::Quote{3, 4}}, {st::Side::sell, -0.0}};
    hglrt::put_GlobalState_str_V(store, "nested", original);
    REQUIRE(state.view().get("nested").schema() == hgraph::scalar_descriptor<nested>::value_meta());
    const nested loaded = hglrt::get_GlobalState_str<nested>(store, "nested");
    CHECK(loaded == original);
    CHECK(std::signbit(std::get<1>(std::get<1>(loaded))));

    // The key takes a later value of its type, and a copy of the store keeps it.
    hglrt::put_GlobalState_str_V(store, "pair", pair{2, "y"});
    hgraph::GlobalState copied;
    copied.view().copy_from(state.view());
    CHECK(hglrt::get_GlobalState_str<pair>(hglrt::GlobalState{copied.view()}, "pair") == pair{2, "y"});

    // A value seeded through hgraph's own `Value` is the same value.
    state.view().set("seeded", hgraph::Value{fixed{5, 6}});
    CHECK(hglrt::get_GlobalState_str<fixed>(store, "seeded") == fixed{5, 6});
}

TEST_CASE("a pair and a fixed list keep their exact type in the store (CAP-6)") {
    using pair = std::tuple<i64, i64>;
    using fixed = std::array<i64, 2>;
    hgraph::GlobalState state;
    const hglrt::GlobalState store{state.view()};
    hglrt::put_GlobalState_str_V(store, "pair", pair{1, 2});
    hglrt::put_GlobalState_str_V(store, "fixed", fixed{1, 2});

    const auto refused = [&]<class V>(const char* key, const V& value) {
        const auto read = hglrt::get_store_result<V>(store, key);
        REQUIRE_FALSE(read.has_value());
        CHECK(read.error().code == hglrt::codes::store_key_type);
        CHECK_THROWS_AS(hglrt::put_GlobalState_str_V(store, key, value), hglrt::Failure);
    };
    // Same parts in the other container, other parts, another arity or extent.
    refused("pair", fixed{1, 2});
    refused("fixed", pair{1, 2});
    refused("pair", std::tuple<i64, hglrt::f64>{1, 2.0});
    refused("pair", std::tuple<i64, i64, i64>{1, 2, 3});
    refused("fixed", std::array<i64, 3>{1, 2, 3});
    // A native key refuses a value held whole, and the reverse.
    refused("pair", i64{1});
    refused("fixed", hglrt::list<i64>{1, 2});
    refused("pair", std::tuple<std::optional<i64>, std::optional<i64>>{1, 2});
    hglrt::put_GlobalState_str_V(store, "list", hglrt::list<i64>{1, 2});
    refused("list", fixed{1, 2});

    CHECK(hglrt::get_GlobalState_str<pair>(store, "pair") == pair{1, 2});
    CHECK(hglrt::get_GlobalState_str<fixed>(store, "fixed") == fixed{1, 2});
}

TEST_CASE("deltas, derived containers and unsupported parts stay in Stored<V> (CAP-6)") {
    using tuple_delta = hglrt::delta_t<std::tuple<i64, hglrt::f64>>;
    using list_delta = hglrt::delta_t<std::array<i64, 2>>;
    const auto kept_whole = []<class V>(const V& value) {
        static_assert(!hglrt::detail::store_as_native<V>);
        hgraph::GlobalState state;
        const hglrt::GlobalState store{state.view()};
        hglrt::put_GlobalState_str_V(store, "key", value);
        CHECK(state.view().get("key").try_as<hglrt::detail::Stored<V>>() != nullptr);
        CHECK(hglrt::get_GlobalState_str<V>(store, "key") == value);
    };
    kept_whole(tuple_delta{{i64{1}, std::nullopt}});
    list_delta change;
    change.updated.emplace(1, i64{7});
    kept_whole(change);
    kept_whole(hglrt::list<i64>{1, 2});
    kept_whole(hglrt::set<i64>{1, 2});
    kept_whole(std::tuple<>{});
    kept_whole(std::array<i64, 0>{});
    kept_whole(std::tuple<i64, hglrt::set<i64>>{1, hglrt::set<i64>{2}});
    kept_whole(std::array<hglrt::list<i64>, 1>{hglrt::list<i64>{3}});
    kept_whole(std::tuple<std::tuple<i64, std::optional<i64>>, i64>{{1, 2}, 3});
    kept_whole(std::array<st::Tagged, 1>{st::Tagged{hglrt::set<i64>{4}}});
}

TEST_CASE("a value in the store is a copy, and keeps what it was put with (CAP-6)") {
    hgraph::GlobalState state;
    const hglrt::GlobalState store{state.view()};
    hglrt::set<i64> members{1};
    hglrt::put_GlobalState_str_V(store, "members", members);
    members.insert(2);
    CHECK(hglrt::get_GlobalState_str<hglrt::set<i64>>(store, "members") == hglrt::set<i64>{1});
    // Both zeros are kept as they are.
    hglrt::put_GlobalState_str_V(store, "zero", -0.0);
    CHECK(std::signbit(hglrt::get_GlobalState_str<hglrt::f64>(store, "zero")));
}
