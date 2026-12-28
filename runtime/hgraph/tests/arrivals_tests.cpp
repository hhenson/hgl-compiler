// Unit tests of the arrivals of a channel that a native adaptor serves
// (arrivals.h): which deltas join (CSVC-20, items 5 and 6), and what several
// merge into under `conflate` (CSVC-11). connector_tests.cpp has the connector
// over them, and the arrivals_merge tests hold what `conflate` publishes against
// what the offers publish one by one.
#include "arrivals_merging.h"

using namespace hglrt_arrivals_test;

namespace hglrt_arrivals_test {
using FixedRows = TSL<Rows, 1>;

struct RowRecord {
    hglrt::schema_value_t<FixedRows> rows{};
};

struct RowRecordD {
    std::optional<Change<FixedRows>> rows{};
    set<str> removed_{};
    friend bool operator==(const RowRecordD&, const RowRecordD&) = default;
};
} // namespace hglrt_arrivals_test

template <>
struct hglrt::delta_of<t::RowRecord> {
    using type = t::RowRecordD;
};
template <>
struct hglrt::fields<t::RowRecord> {
    static constexpr auto members = std::tuple{&t::RowRecord::rows};
};
template <>
struct hglrt::fields<t::RowRecordD> {
    static constexpr auto members = std::tuple{&t::RowRecordD::rows};
};
template <>
struct hglrt::type_named<t::RowRecordD> {
    static constexpr std::string_view name = "delta<test::RowRecord>";
    static constexpr std::array<std::string_view, 1> fields{"rows"};
    static constexpr bool delta = true;
};
template <>
struct hgraph::native_bundle<t::RowRecord> {
    using schema = NominalBundle<"test.arrivals", "RowRecord", false, BundleParents<>, BundleArguments<>,
                                 Field<"rows", ::hglrt::list_value<::hglrt::list_value<Int>, 1>>>;
    static constexpr auto members = ::hglrt::fields<t::RowRecord>::members;
};

namespace {

/// What `conflate` publishes of `offers`, made before a cycle begins.
template <class Schema>
std::vector<Change<Schema>> conflated(std::vector<Change<Schema>> offers) {
    Conflated<Change<Schema>, Schema> pending;
    for (auto& offer : offers) {
        pending.push(std::move(offer));
    }
    pending.begin_cycle();
    return pending.take();
}

/// The arrivals that `offers`, all accepted before a cycle begins, leave.
template <class Schema>
std::vector<Change<Schema>> collapsed(std::vector<Change<Schema>> offers) {
    Arrivals<Change<Schema>, Schema> pending;
    for (auto& offer : offers) {
        pending.push(std::move(offer));
    }
    pending.begin_cycle();
    std::vector<Change<Schema>> all;
    while (pending.fixed() > 0) {
        all.push_back(pending.pop());
    }
    CHECK(pending.empty());
    return all;
}

using Book = TSD<str, Int>;
using BookD = dict_delta<str, i64>;
using RowsD = list_delta<list<i64>>;
using PairsD = Change<Pairs>;

} // namespace

TEST_SUITE("arrivals") {

// ---- Collapsing (CSVC-20) ------------------------------------------------------------

TEST_CASE("CSVC-20, item 5: a dictionary's deltas join where they name no key in common") {
    CHECK(collapsed<Book>({{{{"a", 1}}, {}}, {{{"b", 2}}, {}}, {{{"a", 3}}, {}}}) ==
          std::vector<BookD>{{{{"a", 1}, {"b", 2}}, {}}, {{{"a", 3}}, {}}});
    // A key that either removes is named.
    CHECK(collapsed<Book>({{{{"a", 1}}, {}}, {{}, {"b"}}, {{{"b", 3}}, {}}, {{}, {"a"}}, {{}, {"a"}}}) ==
          std::vector<BookD>{{{{"a", 1}}, {"b"}}, {{{"b", 3}}, {"a"}}, {{}, {"a"}}});
    // The fields within an entry are not compared.
    const PairsD a{{{1, PairD{.a = 1}}}, {}};
    const PairsD b{{{1, PairD{.b = 2}}}, {}};
    CHECK(collapsed<Pairs>({a, b}) == std::vector<PairsD>{a, b});
}

TEST_CASE("CSVC-20, item 5: a set's deltas join where they name no member in common") {
    using D = set_delta<str>;
    using Names = TSS<str>;
    CHECK(collapsed<Names>({{{"a"}, {}}, {{"b"}, {}}, {{}, {"c"}}}) == std::vector<D>{{{"a", "b"}, {"c"}}});
    const std::vector<D> apart{{{"a"}, {}}, {{}, {"a"}}, {{"a"}, {}}, {{"a"}, {}}};
    CHECK(collapsed<Names>(apart) == apart);
    const std::vector<D> removed{{{}, {"a"}}, {{}, {"a"}}};
    CHECK(collapsed<Names>(removed) == removed);
}

TEST_CASE("CSVC-20, item 5: a struct's deltas join where they name no field in common") {
    CHECK(collapsed<PairTS>({{.a = 1}, {.a = 1, .b = 2}, {.a = 3}, {.b = 4}}) ==
          std::vector<PairD>{{.a = 1}, {.a = 1, .b = 2}, {.a = 3, .b = 4}});
}

TEST_CASE("CSVC-20, item 5: a list's deltas join where they name no position in common") {
    CHECK(collapsed<Rows>({{.updated = {{0, 1}}}, {.updated = {{1, 2}}}, {.removed = {2}}}) ==
          std::vector<RowsD>{{.updated = {{0, 1}, {1, 2}}, .removed = {2}}});
    CHECK(collapsed<TSL<Int, 2>>({{.updated = {{0, 1}}}, {.updated = {{1, 2}}}}).size() == 1);
    // A `size_modified` names every position, so none that names one joins it.
    for (const std::vector<RowsD>& apart : std::vector<std::vector<RowsD>>{
             {{.updated = {{0, 1}}}, {.removed = {0}}},
             {{.updated = {{0, 1}}}, {.size_modified = 3}},
             {{.size_modified = 3}, {.removed = {0}}},
             {{.size_modified = 3}, {.size_modified = 3}},
         }) {
        CHECK(collapsed<Rows>(apart) == apart);
    }
}

TEST_CASE("CSVC-20, item 5: a delta that names nothing joins, and the arrival stands") {
    CHECK(collapsed<Book>({{{{"a", 1}}, {}}, {}}) == std::vector<BookD>{{{{"a", 1}}, {}}});
    CHECK(collapsed<Book>({{}, {}}) == std::vector<BookD>{{}});
    CHECK(collapsed<Rows>({{.size_modified = 3}, {}}) == std::vector<RowsD>{{.size_modified = 3}});
    CHECK(collapsed<Rows>({{}, {.size_modified = 3}}) == std::vector<RowsD>{{.size_modified = 3}});
    CHECK(collapsed<PairTS>({{}, {.a = 1}}) == std::vector<PairD>{{.a = 1}});
}

TEST_CASE("CSVC-20, item 5: a delta of any other type never joins") {
    using Whole = TS<hglrt::dict<i64, i64>>;
    CHECK(collapsed<Whole>({{{1, 1}}, {{2, 2}}}).size() == 2);
    // A `delta<set<str>>` is atomic, though it is a set's delta (TYPE-16b).
    CHECK(collapsed<TS<set_delta<str>>>({{{"a"}, {}}, {{"b"}, {}}}).size() == 2);
    // An atomic struct's delta is the struct.
    CHECK(collapsed<TS<t::Pair>>({{1, 2}, {3, 4}}).size() == 2);
    CHECK(collapsed<TS<Optional<i64>>>({i64{1}, {}}).size() == 2);
    CHECK(collapsed<TS<Optional<t::Pair>>>({PairD{.a = 1}, PairD{.b = 1}}).size() == 2);
    using Tuple = hgraph::UnNamedTSB<Field<"_0", Int>, Field<"_1", Int>>;
    CHECK(collapsed<Tuple>({{{1, std::nullopt}}, {{std::nullopt, 2}}}).size() == 2);
    Arrivals<i64> numbers;
    numbers.push(1);
    numbers.push(1);
    CHECK(numbers.size() == 2);
}

TEST_CASE("CSVC-20, item 6: nothing joins an arrival that was pending as the cycle under way began") {
    Arrivals<BookD, Book> pending;
    pending.push({{{"a", 1}}, {}});
    pending.begin_cycle();
    pending.push({{{"b", 2}}, {}});
    pending.push({{{"c", 3}}, {}});
    CHECK(pending.size() == 2);
    CHECK(pending.fixed() == 1);
    SUBCASE("the cycle takes it") {
        CHECK(pending.pop() == BookD{{{"a", 1}}, {}});
        pending.push({{{"a", 4}}, {}});
        pending.end_cycle();
        pending.begin_cycle();
        CHECK(pending.pop() == BookD{{{"a", 4}, {"b", 2}, {"c", 3}}, {}});
        CHECK(pending.empty());
    }
    SUBCASE("the cycle leaves it, the last pending") {
        Arrivals<BookD, Book> left;
        left.push({{{"a", 1}}, {}});
        left.begin_cycle();
        left.end_cycle();
        left.push({{{"b", 2}}, {}});
        CHECK(left.size() == 1);
    }
}

// ---- Merging (CSVC-11) ----------------------------------------------------------------

TEST_CASE("CSVC-11: offers merge conflict or none, the later winning") {
    CHECK(conflated<Book>({{{{"a", 1}}, {}}, {{{"b", 2}}, {}}, {{{"a", 3}}, {}}}) ==
          std::vector<BookD>{{{{"a", 3}, {"b", 2}}, {}}});
    CHECK(conflated<Book>({{{{"a", 1}}, {}}, {{}, {"a"}}}) == std::vector<BookD>{{{}, {"a"}}});
    CHECK(conflated<PairTS>({{.a = 1}, {.a = 1, .b = 2}, {.a = 3}, {.b = 4}}) ==
          std::vector<PairD>{{.a = 3, .b = 4}});
    CHECK(conflated<Pairs>({{{{1, PairD{.a = 1}}}, {}}, {{{1, PairD{.b = 2}}}, {}}}) ==
          std::vector<PairsD>{{{{1, PairD{.a = 1, .b = 2}}}, {}}});
    // One that names nothing is an arrival, and one offer is given as it was.
    CHECK(conflated<Book>({{}}) == std::vector<BookD>{{}});
    CHECK(conflated<Book>({{}, {}}) == std::vector<BookD>{{}});
    CHECK(conflated<Int>({1, 2, 3}) == std::vector<i64>{3});
    Conflated<bool> flags;
    flags.push(true);
    flags.begin_cycle();
    flags.push(false);
    flags.end_cycle();
    flags.begin_cycle();
    CHECK(flags.take() == std::vector<bool>{false});
}

TEST_CASE("CSVC-11: a key removed and set again with fewer fields is removed first") {
    CHECK(conflated<Pairs>({{{}, {1}}, {{{1, PairD{.a = 1}}}, {}}}) ==
          std::vector<PairsD>{{{}, {1}}, {{{1, PairD{.a = 1}}}, {}}});
}

TEST_CASE("CSVC-11, TIME-7: a nullable's delta that sets no part of it leaves what an earlier offer said") {
    using MaybePair = TS<Optional<t::Pair>>;
    using MaybePairD = Change<MaybePair>;
    const MaybePairD null{};
    const MaybePairD nothing{PairD{}};
    CHECK(conflated<MaybePair>({null, nothing}) == std::vector<MaybePairD>{null});
    CHECK(conflated<MaybePair>({nothing, nothing}) == std::vector<MaybePairD>{nothing});
    CHECK(conflated<MaybePair>({PairD{.a = 1}, nothing}) == std::vector<MaybePairD>{PairD{.a = 1}});
    CHECK(conflated<MaybePair>({nothing, null, PairD{.b = 2}}) == std::vector<MaybePairD>{null, PairD{.b = 2}});
    // So does that of a field within one.
    using MaybeDeep = TS<Optional<t::Deep>>;
    using MaybeDeepD = Change<MaybeDeep>;
    const t::d_::Deep cleared{.pair = PairD{.a = 1}, .maybe = null, .note = std::nullopt};
    const t::d_::Deep empty{.pair = std::nullopt, .maybe = nothing, .note = std::nullopt};
    CHECK(conflated<MaybeDeep>({cleared, empty}) == std::vector<MaybeDeepD>{cleared});
}

TEST_CASE("CSVC-11, TYPE-16: complementary partial deltas cannot initialize a null payload") {
    using Schema = TS<Optional<t::Pair>>;
    using D = Change<Schema>;
    const std::vector<D> offers{D{}, PairD{.a = 1}, PairD{.b = 2}};
    const auto changes = conflated<Schema>(offers);
    REQUIRE(changes == std::vector<D>{D{}, offers[1], PairD{.a = 1, .b = 2}});

    auto& [in_order, merged] = sides<Schema>;
    in_order = merged = {};
    in_order.given = {{offers[0]}, {offers[1]}, {offers[2]}};
    merged.given = {{}};
    CHECK_THROWS_WITH(run_sides<Schema>(), doctest::Contains("some parts of an absent nullable value"));

    in_order = merged = {};
    in_order.given = {{}};
    merged.given = {changes};
    CHECK_THROWS_WITH(run_sides<Schema>(), doctest::Contains("some parts of an absent nullable value"));
}

TEST_CASE("CSVC-11, TYPE-16: partial offers keep omitted fields of an initialized nullable") {
    using Schema = TS<Optional<t::Pair>>;
    using D = Change<Schema>;
    const D initial{PairD{.a = 1, .b = 2}};
    const D first{PairD{.a = 3}};
    const D second{PairD{.a = 4}};
    auto& [in_order, merged] = sides<Schema>;
    in_order = merged = {};
    in_order.given = {{initial}, {first}, {second}};
    const auto changes = conflated<Schema>({initial, first, second});
    REQUIRE(changes == std::vector<D>{PairD{.a = 4, .b = 2}});
    merged.given = {{}, {}, changes};
    run_sides<Schema>();
    REQUIRE(in_order.held.size() == 3);
    REQUIRE(merged.held.size() == 3);
    CHECK(in_order.held.back() == "(4 2)");
    CHECK(merged.held.back() == in_order.held.back());
}

TEST_CASE("CSVC-11, TYPE-16: a batch of partial offers to a published nullable stays bounded") {
    using Schema = TS<Optional<t::Pair>>;
    using D = Change<Schema>;
    const D initial{PairD{.a = 1, .b = 2}};
    std::vector<D> offers;
    for (i64 value = 3; value <= 100; ++value) {
        offers.emplace_back(PairD{.a = value});
    }
    const auto changes = conflated<Schema>(offers);
    REQUIRE(changes == std::vector<D>{PairD{.a = 3}, PairD{.a = 100}});

    auto& [in_order, merged] = sides<Schema>;
    in_order = merged = {};
    in_order.given = {{initial}};
    merged.given = {{initial}};
    for (const D& offer : offers) {
        in_order.given.push_back({offer});
        merged.given.emplace_back();
    }
    merged.given.back() = changes;
    run_sides<Schema>();
    REQUIRE(merged.held.size() == in_order.given.size());
    CHECK(merged.held.back() == "(100 2)");
    CHECK(merged.held.back() == in_order.held.back());
}

TEST_CASE("CSVC-11, TYPE-16: partial offers to a nested nullable stay bounded and still check for a payload") {
    using Schema = TS<Optional<t::Deep>>;
    using D = Change<Schema>;
    using PairChange = Change<TS<Optional<t::Pair>>>;
    const auto initial = [](const PairChange& maybe) {
        return D{t::d_::Deep{
            .pair = PairD{.a = 10, .b = 20}, .maybe = maybe, .note = Change<TS<Optional<i64>>>{}}};
    };
    const auto partial = [](i64 value) {
        return D{t::d_::Deep{.maybe = PairD{.a = value}}};
    };
    std::vector<D> offers;
    for (i64 value = 3; value <= 100; ++value) {
        offers.push_back(partial(value));
    }
    const auto changes = conflated<Schema>(offers);
    REQUIRE(changes == std::vector<D>{partial(3), partial(100)});

    auto& [in_order, merged] = sides<Schema>;
    in_order = merged = {};
    const D present = initial(PairD{.a = 1, .b = 2});
    in_order.given = {{present}};
    merged.given = {{present}};
    for (const D& offer : offers) {
        in_order.given.push_back({offer});
        merged.given.emplace_back();
    }
    merged.given.back() = changes;
    run_sides<Schema>();
    REQUIRE(merged.held.size() == in_order.given.size());
    CHECK(merged.held.back() == "10 20 100 2 _");
    CHECK(merged.held.back() == in_order.held.back());

    in_order = merged = {};
    in_order.given = {{}};
    merged.given = {{initial(PairChange{})},
                    conflated<Schema>({partial(3), D{t::d_::Deep{.maybe = PairD{.b = 4}}}})};
    CHECK_THROWS_WITH(run_sides<Schema>(), doctest::Contains("some parts of an absent nullable value"));
}

TEST_CASE("CSVC-11, TYPE-16: alternating partial offers retain the checks for both nested fields") {
    using Schema = TS<Optional<t::Sides>>;
    using D = Change<Schema>;
    using PairChange = Change<TS<Optional<t::Pair>>>;
    const PairChange pair{PairD{.a = 1, .b = 2}};
    const D initial{t::d_::Sides{.left = pair, .right = pair}};
    std::vector<D> offers;
    for (i64 value = 3; value <= 100; ++value) {
        offers.emplace_back(t::d_::Sides{.left = PairD{.a = value}});
        offers.emplace_back(t::d_::Sides{.right = PairD{.a = value + 1}});
    }
    const auto changes = conflated<Schema>(offers);
    REQUIRE(changes == std::vector<D>{
                           t::d_::Sides{.left = PairD{.a = 3}, .right = PairD{.a = 4}},
                           t::d_::Sides{.left = PairD{.a = 100}, .right = PairD{.a = 101}}});

    auto& [in_order, merged] = sides<Schema>;
    in_order = merged = {};
    in_order.given = {{initial}};
    merged.given = {{initial}};
    for (const D& offer : offers) {
        in_order.given.push_back({offer});
        merged.given.emplace_back();
    }
    merged.given.back() = changes;
    run_sides<Schema>();
    REQUIRE(merged.held.size() == in_order.given.size());
    CHECK(merged.held.back() == "100 2 / 101 2");
    CHECK(merged.held.back() == in_order.held.back());

    in_order = merged = {};
    in_order.given = {{}};
    merged.given = {{D{t::d_::Sides{.left = pair, .right = PairChange{}}}},
                    conflated<Schema>({offers[0], offers[1], D{t::d_::Sides{.right = PairD{.b = 5}}}})};
    CHECK_THROWS_WITH(run_sides<Schema>(), doctest::Contains("some parts of an absent nullable value"));
}

TEST_CASE("CSVC-11, TYPE-16: nulls between partial offers keep the checks and add no step") {
    using MaybePair = TS<Optional<t::Pair>>;
    using PairChange = Change<MaybePair>;
    const PairChange null{};
    const PairChange first{PairD{.a = 1}};
    const PairChange pair{PairD{.a = 5, .b = 6}};
    CHECK(conflated<MaybePair>({first, null}) == std::vector<PairChange>{first, null});
    CHECK(conflated<MaybePair>({first, null, pair}) == std::vector<PairChange>{first, pair});

    using Schema = TS<Optional<t::Sides>>;
    using D = Change<Schema>;
    std::vector<D> offers;
    for (int turn = 0; turn < 50; ++turn) {
        for (const PairChange& change : {first, null, pair}) {
            offers.emplace_back(t::d_::Sides{.left = change});
        }
        for (const PairChange& change : {first, null, pair}) {
            offers.emplace_back(t::d_::Sides{.right = change});
        }
    }
    const auto changes = conflated<Schema>(offers);
    REQUIRE(changes == std::vector<D>{t::d_::Sides{.left = first, .right = first},
                                      t::d_::Sides{.left = pair, .right = pair}});

    const D initial{t::d_::Sides{.left = pair, .right = pair}};
    auto& [in_order, merged] = sides<Schema>;
    in_order = merged = {};
    in_order.given = {{initial}};
    merged.given = {{initial}};
    for (const D& offer : offers) {
        in_order.given.push_back({offer});
        merged.given.emplace_back();
    }
    merged.given.back() = changes;
    run_sides<Schema>();
    REQUIRE(merged.held.size() == in_order.given.size());
    CHECK(merged.held.back() == "5 6 / 5 6");
    CHECK(merged.held.back() == in_order.held.back());

    // A null of the enclosing value keeps the check of a nested field too.
    CHECK(conflated<Schema>({offers[0], offers[3], D{}}) ==
          std::vector<D>{t::d_::Sides{.left = first, .right = first}, D{}});
}

TEST_CASE("CSVC-11, TYPE-16: partial offers after a key's removal do not make a whole value") {
    using Keyed = TSD<i64, TS<Optional<t::Pair>>>;
    using KeyedD = Change<Keyed>;
    const KeyedD removal{{}, {1}};
    const auto given = [](const PairD& pair) { return KeyedD{{{1, Change<TS<Optional<t::Pair>>>{pair}}}, {}}; };
    const KeyedD first = given({.a = 1});
    const KeyedD second = given({.b = 2});
    const KeyedD whole = given({.a = 1, .b = 2});
    CHECK(conflated<Keyed>({removal, first, second}) == std::vector<KeyedD>{removal, first, whole});
    CHECK(conflated<Keyed>({removal, whole, first}) == std::vector<KeyedD>{removal, whole});
}

TEST_CASE("CSVC-11, TYPE-16: a complete nested initialization replaces a nested null in one offer") {
    using MaybeDeep = TS<Optional<t::Deep>>;
    using DeepD = Change<MaybeDeep>;
    using PairChange = Change<TS<Optional<t::Pair>>>;
    const auto offer = [](const PairChange& maybe) {
        return DeepD{t::d_::Deep{
            .pair = PairD{.a = 1, .b = 2},
            .maybe = maybe,
            .note = Change<TS<Optional<i64>>>{}}};
    };
    const DeepD with_null = offer(PairChange{});
    const DeepD with_value = offer(PairChange{PairD{.a = 3, .b = 4}});
    CHECK(conflated<MaybeDeep>({with_null, with_value}) == std::vector<DeepD>{with_value});
    CHECK(conflated<MaybeDeep>({DeepD{}, with_null, with_value}) == std::vector<DeepD>{DeepD{}, with_value});
}

TEST_CASE("CSVC-11, TYPE-16i: a removal from a nullable that has a value is a step of its own, which fails") {
    using MaybePair = TS<Optional<t::Pair>>;
    using MaybePairD = Change<MaybePair>;
    const MaybePairD null{};
    const MaybePairD given{PairD{.a = 1, .b = 2}};
    const MaybePairD removal{PairD{.removed_ = {str{"a"}}}};
    CHECK(conflated<MaybePair>({given, removal}) == std::vector<MaybePairD>{given, removal});
    CHECK(conflated<MaybePair>({null, given, removal}) == std::vector<MaybePairD>{null, given, removal});
    // Whether it had one is not known, so the removal comes first.
    CHECK(conflated<MaybePair>({removal, given}) == std::vector<MaybePairD>{removal, given});
    // A null has nothing to lose (TYPE-16h).
    CHECK(conflated<MaybePair>({null, removal}) == std::vector<MaybePairD>{null});
    using MaybeDeep = TS<Optional<t::Deep>>;
    using MaybeDeepD = Change<MaybeDeep>;
    const MaybeDeepD cleared{t::d_::Deep{.pair = PairD{.a = 1}, .maybe = null}};
    const MaybeDeepD of_null{t::d_::Deep{.maybe = removal}};
    const MaybeDeepD of_pair{t::d_::Deep{.pair = *removal.value}};
    CHECK(conflated<MaybeDeep>({cleared, of_null}) == std::vector<MaybeDeepD>{cleared});
    CHECK(conflated<MaybeDeep>({cleared, of_pair}) == std::vector<MaybeDeepD>{cleared, of_pair});
}

TEST_CASE("CSVC-11, TYPE-16i: nothing later hides a removal from a nullable that may have a value") {
    using MaybePair = TS<Optional<t::Pair>>;
    using MaybePairD = Change<MaybePair>;
    const MaybePairD null{};
    const MaybePairD given{PairD{.a = 1, .b = 2}};
    const MaybePairD removal{PairD{.removed_ = {str{"a"}}}};
    CHECK(conflated<MaybePair>({given, removal, null}) == std::vector<MaybePairD>{given, removal, null});
    CHECK(conflated<MaybePair>({removal, null}) == std::vector<MaybePairD>{removal, null});
    CHECK(conflated<MaybePair>({removal, null, given}) == std::vector<MaybePairD>{removal, null, given});
    CHECK(conflated<MaybePair>({null, removal, null}) == std::vector<MaybePairD>{null});
    // A field within one.
    using MaybeDeep = TS<Optional<t::Deep>>;
    using MaybeDeepD = Change<MaybeDeep>;
    const MaybeDeepD none{};
    const MaybeDeepD deep{t::d_::Deep{.pair = PairD{.a = 1, .b = 2}, .maybe = given}};
    const MaybeDeepD of_maybe{t::d_::Deep{.maybe = removal}};
    const MaybeDeepD cleared{t::d_::Deep{.maybe = null}};
    for (const MaybeDeepD& later : {cleared, none}) {
        CHECK(conflated<MaybeDeep>({deep, of_maybe, later}) == std::vector<MaybeDeepD>{deep, of_maybe, later});
        CHECK(conflated<MaybeDeep>({of_maybe, later}) == std::vector<MaybeDeepD>{of_maybe, later});
    }
    CHECK(conflated<MaybeDeep>({none, of_maybe, cleared}).front() == none);
}

TEST_CASE("CSVC-11, TYPE-16i: a whole tuple does not hide a removal from a nullable one") {
    using Tuple = std::tuple<i64, std::optional<t::Pair>>;
    using MaybeTuple = TS<Optional<Tuple>>;
    using MaybeTupleD = Change<MaybeTuple>;
    using TupleD = typename MaybeTupleD::delta_type;
    const auto made = [](std::optional<i64> first, std::optional<nullable_delta<t::Pair, PairD>> second,
                         const std::vector<i64>& removed) {
        TupleD change;
        change.updated = {first, std::move(second)};
        change.removed.insert(removed.begin(), removed.end());
        return MaybeTupleD{std::move(change)};
    };
    const PairD pair{.a = 1, .b = 2};
    const MaybeTupleD null{};
    const MaybeTupleD given = made(1, pair, {});
    const MaybeTupleD whole = made(2, pair, {});
    const MaybeTupleD removal = made(std::nullopt, std::nullopt, {0});
    const MaybeTupleD within = made(3, PairD{.removed_ = {str{"a"}}}, {});
    CHECK(conflated<MaybeTuple>({given, whole}) == std::vector<MaybeTupleD>{whole});
    for (const MaybeTupleD& later : {whole, null}) {
        for (const MaybeTupleD& loses : {removal, within}) {
            CHECK(conflated<MaybeTuple>({loses, later}) == std::vector<MaybeTupleD>{loses, later});
            CHECK(conflated<MaybeTuple>({given, loses, later}) == std::vector<MaybeTupleD>{given, loses, later});
        }
        CHECK(conflated<MaybeTuple>({null, within, later}) == std::vector<MaybeTupleD>{null, within, later});
    }
    CHECK(conflated<MaybeTuple>({null, removal}) == std::vector<MaybeTupleD>{null});
}

TEST_CASE("CSVC-11, TYPE-16i.4–5: invalid removals survive conflation for publication to report") {
    const PairD bad_field{.removed_ = {str{"missing"}}};
    const PairD given{.a = 1};
    CHECK(conflated<PairTS>({bad_field, given}) == std::vector<PairD>{bad_field, given});

    using Tuple = hgraph::UnNamedTSB<Field<"_0", Int>, Field<"_1", Int>>;
    using TupleD = Change<Tuple>;
    const TupleD bad_position{{}, {2}};
    const TupleD update{{i64{1}, std::nullopt}};
    CHECK(conflated<Tuple>({update, update}) == std::vector<TupleD>{update});
    const auto taken = conflated<Tuple>({bad_position, update});
    REQUIRE(taken == std::vector<TupleD>{bad_position, update});
    try {
        hglrt::detail::check_removed(taken.front(), std::source_location::current());
        FAIL("expected publication's removal check to reject the position");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == "value.index_out_of_range");
    }

    // The parent must check its child even though the tuple's own children are scalars.
    using Nested = hgraph::UnNamedTSB<Field<"_0", Tuple>>;
    using NestedD = Change<Nested>;
    const NestedD bad_child{{bad_position}};
    const NestedD update_child{{update}};
    CHECK(conflated<Nested>({update_child, bad_child, update_child}) ==
          std::vector<NestedD>{update_child, bad_child, update_child});
    CHECK(conflated<hgraph::UnNamedTSB<>>({{}, {}}) == std::vector<std::tuple<>>{{}});

    using MaybePair = TS<Optional<t::Pair>>;
    using MaybePairD = Change<MaybePair>;
    const MaybePairD null_pair{};
    const MaybePairD remove_field{bad_field};
    CHECK(conflated<MaybePair>({null_pair, remove_field}) == std::vector<MaybePairD>{null_pair, remove_field});

    using MaybeDeep = TS<Optional<t::Deep>>;
    using MaybeDeepD = Change<MaybeDeep>;
    const MaybeDeepD null_deep{};
    const MaybeDeepD remove_nested_field{t::d_::Deep{.pair = bad_field}};
    CHECK(conflated<MaybeDeep>({null_deep, remove_nested_field}) ==
          std::vector<MaybeDeepD>{null_deep, remove_nested_field});

    using MaybeTuple = TS<Optional<std::tuple<i64, i64>>>;
    using MaybeTupleD = Change<MaybeTuple>;
    const MaybeTupleD null_tuple{};
    const MaybeTupleD remove_position{MaybeTupleD::delta_type{{}, {2}}};
    CHECK(conflated<MaybeTuple>({null_tuple, remove_position}) ==
          std::vector<MaybeTupleD>{null_tuple, remove_position});
}

TEST_CASE("CSVC-11, TYPE-16i: the removal of what holds a nullable does not hide a removal from it") {
    using MaybePair = TS<Optional<t::Pair>>;
    const Change<MaybePair> removal{PairD{.removed_ = {str{"a"}}}};
    using Keyed = TSD<i64, MaybePair>;
    using KeyedD = Change<Keyed>;
    const KeyedD of_key{{{1, removal}}, {}};
    const KeyedD key{{}, {1}};
    CHECK(conflated<Keyed>({of_key, key}) == std::vector<KeyedD>{of_key, key});
    using DeepTS = hgraph::NativeTSB<t::Deep>;
    using DeepD = Change<DeepTS>;
    const DeepD of_field{.maybe = removal};
    const DeepD field{.removed_ = {str{"maybe"}}};
    CHECK(conflated<DeepTS>({of_field, field}) == std::vector<DeepD>{of_field, field});
    using Listed = Growing<MaybePair>;
    using ListedD = Change<Listed>;
    const ListedD of_position{.updated = {{0, removal}}};
    for (const ListedD& later : {ListedD{.removed = {0}}, ListedD{.size_modified = 0}}) {
        CHECK(conflated<Listed>({of_position, later}) == std::vector<ListedD>{of_position, later});
    }
}

TEST_CASE("CSVC-11: what is held grows with the parts named, and not with the offers") {
    Conflated<PairsD, Pairs> pending;
    for (i64 offer = 0; offer < 10'000; ++offer) {
        pending.push({{{offer % 3, PairD{.a = offer}}}, {(offer + 1) % 3}});
    }
    pending.begin_cycle();
    const std::vector<PairsD> taken = pending.take();
    REQUIRE(taken.size() == 2);
    for (const PairsD& change : taken) {
        CHECK(change.updated.size() + change.removed.size() <= 3);
    }
    Conflated<RowsD, Rows> rows;
    for (i64 offer = 0; offer < 10'000; ++offer) {
        rows.push({.updated = {{offer % 5, offer}}, .size_modified = 5});
        rows.push({.size_modified = -1});
    }
    rows.begin_cycle();
    CHECK(rows.take().size() <= 2);
}

TEST_CASE("CSVC-11, TYPE-16e: a list that drops a count from a size not known starts a step of its own") {
    CHECK(conflated<Rows>({{.updated = {{0, 1}}}, {.size_modified = -1}, {.updated = {{0, 2}}}, {.updated = {{0, 3}}}}) ==
          std::vector<RowsD>{{.updated = {{0, 1}}}, {.size_modified = -1}, {.updated = {{0, 3}}}});
    // The size is known once a delta has given one.
    CHECK(conflated<Rows>({{.size_modified = 3}, {.size_modified = -1}, {.updated = {{2, 5}}}}) ==
          std::vector<RowsD>{{.size_modified = 2}, {.updated = {{2, 5}}, .size_modified = 3}});
}

TEST_CASE("CSVC-11, TYPE-16h: a removed list keeps its size where it had no value, which a step of its own finds") {
    using Listed = hgraph::UnNamedTSB<Field<"_0", Rows>, Field<"_1", Int>>;
    using ListedD = Change<Listed>;
    ListedD removal;
    removal.removed = {0};
    const auto rows = [](RowsD change) {
        ListedD made;
        std::get<0>(made.updated) = std::move(change);
        return made;
    };
    const ListedD sized = rows({.size_modified = 1});
    const ListedD valued = rows({.updated = {{0, 7}}});
    const ListedD empty = rows({.size_modified = 0});
    // Not known to have a value, so not known to lose its size.
    CHECK(conflated<Listed>({sized, removal}) == std::vector<ListedD>{sized, removal});
    CHECK(conflated<Listed>({removal, valued}) == std::vector<ListedD>{removal, valued});
    CHECK(conflated<Listed>({removal, removal}) == std::vector<ListedD>{removal});
    // Known: the list is left with no position, whatever it held.
    CHECK(conflated<Listed>({valued, removal}) == std::vector<ListedD>{empty, removal});
    CHECK(conflated<Listed>({valued, removal, sized}) == std::vector<ListedD>{empty, sized});
    // So what is held does not grow with the offers that give it and remove it.
    Conflated<ListedD, Listed> pending;
    for (i64 offer = 0; offer < 10'000; ++offer) {
        pending.push(ListedD{valued});
        pending.push(ListedD{removal});
    }
    pending.begin_cycle();
    CHECK(pending.take() == std::vector<ListedD>{empty, removal});
}

TEST_CASE("CSVC-11, TYPE-16h.6: a list removal sees the value left by earlier offers") {
    using Nested = Growing<Rows>;
    using NestedD = Change<Nested>;
    const NestedD size_only{.updated = {{0, RowsD{.size_modified = 2}}}};
    const NestedD remove_row{.removed = {0}};
    const NestedD update_row{.updated = {{0, RowsD{.updated = {{0, 7}}}}}};
    const std::vector<NestedD> offers{size_only, remove_row, update_row, remove_row};
    CHECK(conflated<Nested>(offers) == offers);

    using Listed = hgraph::UnNamedTSB<Field<"_0", Rows>, Field<"_1", Int>>;
    using Fixed = TSL<Listed, 2>;
    using FixedD = Change<Fixed>;
    Change<Listed> clear_scalar;
    clear_scalar.removed = {1};
    const FixedD clear_field{.updated = {{0, clear_scalar}}};
    const FixedD remove_tuple{.removed = {0}};
    const std::vector<FixedD> nested_offers{clear_field, remove_tuple};
    CHECK(conflated<Fixed>(nested_offers) == nested_offers);
}

TEST_CASE("CSVC-11, TYPE-16h.6: repeated removals of a row share one publication step") {
    using Fixed = TSL<Rows, 1>;
    using D = Change<Fixed>;
    const D remove{.removed = {0}};
    const D update{.updated = {{0, RowsD{.updated = {{0, 7}}}}}};

    Conflated<D, Fixed> pending;
    for (int i = 0; i < 10'000; ++i) {
        pending.push(D{remove});
    }
    pending.push(D{update});
    for (int i = 0; i < 10'000; ++i) {
        pending.push(D{remove});
    }
    pending.begin_cycle();
    CHECK(pending.take() == std::vector<D>{remove, update, remove});
}

TEST_CASE("CSVC-11, TYPE-16h.6: alternating row removals share a step until an offer changes the list") {
    using Fixed = TSL<Rows, 2>;
    using D = Change<Fixed>;
    const D first{.removed = {0}};
    const D second{.removed = {1}};
    const D both{.removed = {0, 1}};
    const D update{.updated = {{0, RowsD{.updated = {{0, 7}}}}}};
    std::vector<D> offers;
    for (int i = 0; i < 10'000; ++i) {
        offers.push_back(i % 2 == 0 ? first : second);
    }
    offers.push_back(update);
    offers.push_back(second);
    offers.push_back(first);
    CHECK(conflated<Fixed>(std::move(offers)) == std::vector<D>{both, update, both});

    for (const D& malformed : {D{.removed = {-1}}, D{.removed = {2}}}) {
        CHECK(conflated<Fixed>({first, malformed, second}) == std::vector<D>{first, malformed, second});
    }

    using Nested = Growing<Rows>;
    using NestedD = Change<Nested>;
    const NestedD remove_first{.removed = {0}};
    const NestedD remove_second{.removed = {1}};
    const NestedD shrink{.size_modified = 1};
    CHECK(conflated<Nested>({remove_first, shrink, remove_second}) ==
          std::vector<NestedD>{remove_first, shrink, remove_second});
}

TEST_CASE("CSVC-11, TYPE-16h.6: repeated row removals share a step inside structs, tuples and dictionaries") {
    using D = Change<FixedRows>;
    const auto check = []<class Schema>(const auto& wrap) {
        using OuterD = Change<Schema>;
        const OuterD remove = wrap(D{.removed = {0}});
        const OuterD update = wrap(D{.updated = {{0, RowsD{.updated = {{0, 7}}}}}});
        const OuterD resize = wrap(D{.updated = {{0, RowsD{.size_modified = 2}}}});
        const OuterD malformed = wrap(D{.removed = {1}});

        std::vector<OuterD> offers(10'000, remove);
        for (const OuterD& intervening : {update, resize, malformed}) {
            offers.push_back(intervening);
            offers.insert(offers.end(), 10'000, remove);
        }
        CHECK(conflated<Schema>(std::move(offers)) ==
              std::vector<OuterD>{remove, update, remove, resize, remove, malformed, remove});
        CHECK(conflated<Schema>({malformed, malformed}) == std::vector<OuterD>{malformed, malformed});
    };

    using Record = hgraph::NativeTSB<RowRecord>;
    check.template operator()<Record>([](D rows) { return RowRecordD{.rows = std::move(rows)}; });
    using Tuple = hgraph::UnNamedTSB<Field<"_0", FixedRows>>;
    check.template operator()<Tuple>([](D rows) {
        Change<Tuple> change;
        std::get<0>(change.updated) = std::move(rows);
        return change;
    });
    using Keyed = TSD<i64, Record>;
    check.template operator()<Keyed>([](D rows) {
        return Change<Keyed>{{{1, RowRecordD{.rows = std::move(rows)}}}, {}};
    });
}

TEST_CASE("CSVC-11, TYPE-16f: a delta that no list can take merges with none, and fails where it is published") {
    using Two = TSL<Int, 2>;
    using TwoD = Change<Two>;
    for (const RowsD& wrong : std::vector<RowsD>{
             {.updated = {{-1, 1}}},
             {.removed = {-1}},
             {.updated = {{2, 1}}, .size_modified = 2},
         }) {
        const RowsD empty{.size_modified = 0};
        CHECK(conflated<Rows>({{.updated = {{0, 1}}}, wrong, empty, empty}) ==
              std::vector<RowsD>{{.updated = {{0, 1}}}, wrong, empty});
    }
    for (const TwoD& wrong : std::vector<TwoD>{
             {.updated = {{2, 1}}},
             {.removed = {2}},
             {.size_modified = 1},
         }) {
        CHECK(conflated<Two>({wrong, {.removed = {0}}}) == std::vector<TwoD>{wrong, {.removed = {0}}});
    }
    // Within an entry too.
    using Lists = TSD<i64, Two>;
    using ListsD = Change<Lists>;
    const ListsD wrong{{{1, TwoD{.updated = {{2, 1}}}}}, {}};
    const ListsD removed{{}, {1}};
    CHECK(conflated<Lists>({wrong, removed}) == std::vector<ListsD>{wrong, removed});
}

} // TEST_SUITE
