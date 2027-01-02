// Unit tests of the temporal forms of a struct, a tuple and an atomic struct
// (structs.h), on nodes written by hand as the compiler writes them, with
// hgraph's front end for generated code alone, each run in an hgraph graph in
// simulation. The struct is written as the compiler writes one: an aggregate,
// its delta, `hglrt::fields` of each, and `hgraph::native_bundle` of it. The
// published forms of nullables are tested in structs_nullable_tests.cpp.
#include "structs_quote.h"

#include <array>
#include <chrono>
#include <cstddef>
#include <limits>
#include <optional>
#include <source_location>
#include <stdexcept>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt_structs_test {

/// `struct Book { top: Quote, size: i64 }`.
struct Book {
    Quote top;
    i64 size;

    friend bool operator==(const Book&, const Book&) = default;
};

namespace d_ {

/// `delta<Book>`.
struct Book {
    std::optional<d_::Quote> top;
    std::optional<i64> size;
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const Book&, const Book&) = default;
};

} // namespace d_

/// `struct FixedCounts { counts: list<i64, 2> }`.
struct FixedCounts {
    std::array<i64, 2> counts;
};

namespace d_ {

struct FixedCounts {
    std::optional<hglrt::delta_t<std::array<i64, 2>>> counts;
    hglrt::set<hglrt::str> removed_{};
};

} // namespace d_

/// `struct Lists { fixed: list<i64, 2>, growing: list<i64>, quotes: list<Quote, 2>,
/// empty: list<i64, 0> }`: a struct whose fields are lists, held whole across
/// hgraph's value layer (#825).
struct Lists {
    std::array<i64, 2> fixed;
    hglrt::list<i64> growing;
    std::array<Quote, 2> quotes;
    std::array<i64, 0> empty;

    friend bool operator==(const Lists&, const Lists&) = default;
};

/// `struct Box<T> { value: T, count: i64 }`, as the target writes it.
template <class T_>
struct Box {
    T_ value;
    i64 count;

    friend bool operator==(const Box&, const Box&) = default;
};

namespace d_ {

/// `delta<Box<T>>`: `T_` is `applied_t<V, D>` of the argument.
template <class T_>
struct Box {
    std::optional<hglrt::delta_t<T_>> value{};
    std::optional<i64> count{};
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const Box&, const Box&) = default;
};

} // namespace d_

} // namespace hglrt_structs_test

template <>
struct hglrt::delta_of<t::Book> {
    using type = t::d_::Book;
};
template <>
struct hglrt::fields<t::Book> {
    static constexpr auto members = std::tuple{&t::Book::top, &t::Book::size};
};
template <>
struct hglrt::fields<t::d_::Book> {
    static constexpr auto members = std::tuple{&t::d_::Book::top, &t::d_::Book::size};
};
template <>
struct hglrt::type_named<t::d_::Book> {
    static constexpr std::string_view name = "delta<test::Book>";
    static constexpr std::array<std::string_view, 2> fields{"top", "size"};
    static constexpr bool delta = true;
};
template <>
struct hgraph::native_bundle<t::Book> {
    using schema = NominalBundle<"test.structs", "Book", false, BundleParents<>, BundleArguments<>,
                                 Field<"top", native_bundle<t::Quote>::schema>, Field<"size", Int>>;
    static constexpr auto members = ::hglrt::fields<t::Book>::members;
};

template <class T_>
struct hglrt::delta_of<t::Box<T_>> {
    using type = t::d_::Box<T_>;
};
template <class T_>
struct hglrt::fields<t::Box<T_>> {
    static constexpr auto members = std::tuple{&t::Box<T_>::value, &t::Box<T_>::count};
};
template <class T_>
struct hglrt::fields<t::d_::Box<T_>> {
    static constexpr auto members = std::tuple{&t::d_::Box<T_>::value, &t::d_::Box<T_>::count};
};
template <class T_>
struct hglrt::type_named<t::Box<T_>> {
    using type_arguments = std::tuple<T_>;
    static std::string name() { return applied_struct_name<T_>("test::Box"); }
    static constexpr std::array<std::string_view, 2> fields{"value", "count"};
    static constexpr bool delta = false;
};
template <class T_>
struct hglrt::type_named<t::d_::Box<T_>> {
    using type_arguments = std::tuple<T_>;
    static std::string name() { return "delta<" + applied_struct_name<T_>("test::Box") + ">"; }
    static constexpr std::array<std::string_view, 2> fields{"value", "count"};
    static constexpr bool delta = true;
};
template <class T_>
struct hgraph::native_bundle<t::Box<T_>> {
    using schema = NominalBundle<"test.structs", "Box", false, BundleParents<>,
                                 BundleArguments<::hglrt::bundle_value<T_>>,
                                 Field<"value", ::hglrt::bundle_value<T_>>, Field<"count", Int>>;
    static constexpr auto members = ::hglrt::fields<t::Box<T_>>::members;
};

template <>
struct hglrt::delta_of<t::FixedCounts> {
    using type = t::d_::FixedCounts;
};
template <>
struct hglrt::fields<t::FixedCounts> {
    static constexpr auto members = std::tuple{&t::FixedCounts::counts};
};
template <>
struct hglrt::fields<t::d_::FixedCounts> {
    static constexpr auto members = std::tuple{&t::d_::FixedCounts::counts};
};
template <>
struct hglrt::type_named<t::d_::FixedCounts> {
    static constexpr std::string_view name = "delta<test::FixedCounts>";
    static constexpr std::array<std::string_view, 1> fields{"counts"};
    static constexpr bool delta = true;
};
template <>
struct hgraph::native_bundle<t::FixedCounts> {
    using schema = NominalBundle<"test.structs", "FixedCounts", false, BundleParents<>, BundleArguments<>,
                                 Field<"counts", hglrt::list_value<Int, 2>>>;
    static constexpr auto members = ::hglrt::fields<t::FixedCounts>::members;
};

template <>
struct hglrt::fields<t::Lists> {
    static constexpr auto members =
        std::tuple{&t::Lists::fixed, &t::Lists::growing, &t::Lists::quotes, &t::Lists::empty};
};
template <>
struct hgraph::native_bundle<t::Lists> {
    using schema = NominalBundle<
        "test.structs", "Lists", false, BundleParents<>, BundleArguments<>,
        Field<"fixed", hglrt::list_value<Int, 2>>, Field<"growing", hglrt::list_value<Int>>,
        Field<"quotes", hglrt::list_value<native_bundle<t::Quote>::schema, 2>>,
        Field<"empty", hglrt::list_value<Int, 0>>>;
    static constexpr auto members = ::hglrt::fields<t::Lists>::members;
};

namespace {

using hglrt::datetime;
using hglrt::i64;
using hglrt::testing::Dense;
using namespace std::chrono_literals;
using QuoteTS = hgraph::NativeTSB<t::Quote>;
using BookTS = hgraph::NativeTSB<t::Book>;
using PairTS = hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::TS<i64>>, hgraph::Field<"1", hgraph::TS<i64>>>;

using hglrt_test::start;

using hglrt_test::replayed;

/// `fn update_quote(is_bid: i64, price: i64) -> Quote { when { if is_bid ==
/// 1 { return delta<Quote>(bid: price) } ... } }`: 1 sets the bid, 2 the
/// ask, 3 the whole quote, and 4 writes the bid three times, the ask once.
struct UpdateQuote {
    static constexpr auto name = "test::update_quote";

    static void eval(hgraph::In<"which", hgraph::TS<i64>> which, hgraph::In<"price", hgraph::TS<i64>> price,
                     hgraph::Out<QuoteTS> out) {
        const i64 at = hglrt::checked_whole(price);
        switch (hglrt::checked_whole(which)) {
        case 1:
            hglrt::publish(out, t::d_::Quote{.bid = at, .ask = std::nullopt});
            break;
        case 2:
            hglrt::publish(out, t::d_::Quote{.bid = std::nullopt, .ask = at});
            break;
        case 3:
            hglrt::publish(out, t::Quote{at, at + 2});
            break;
        default:
            hglrt::publish(out, t::d_::Quote{.bid = 0, .ask = std::nullopt});
            hglrt::publish(out, t::d_::Quote{.bid = std::nullopt, .ask = at + 2});
            hglrt::child<0>(out).set(at);
            break;
        }
    }
};

/// What a reader saw of a quote in one evaluation.
struct QuoteSeen {
    datetime at;
    bool valid;
    bool all_valid;
    bool modified;
    std::optional<t::d_::Quote> delta;
    std::optional<t::Quote> whole;
    bool bid_modified;

    friend bool operator==(const QuoteSeen&, const QuoteSeen&) = default;
};

std::vector<QuoteSeen> quote_seen;

/// A reader of a quote and of its bid's endpoint.
struct WatchQuote {
    static constexpr auto name = "test::watch_quote";

    static void eval(hgraph::In<"quote", QuoteTS, hgraph::InputValidity::Unchecked> quote, hgraph::DateTime now) {
        std::optional<t::d_::Quote> delta;
        if (hglrt::fn_modified(quote)) {
            delta = hglrt::fn_delta_value(quote);
        }
        std::optional<t::Quote> whole;
        if (hglrt::fn_all_valid(quote)) {
            whole = hglrt::checked_whole(quote);
        }
        quote_seen.push_back(QuoteSeen{now, hglrt::fn_valid(quote), hglrt::fn_all_valid(quote),
                                       hglrt::fn_modified(quote), delta, whole,
                                       hglrt::fn_modified(hglrt::child<0>(quote))});
    }
};

TEST_CASE("a struct's fields publish on their own, and the struct's delta names them (TIME-9, TYPE-16)") {
    quote_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WatchQuote>(wiring, hgraph::wire<UpdateQuote>(wiring, replayed(wiring, Dense<i64>{1, 2, 1, 3, 4}),
                                                                    replayed(wiring, Dense<i64>{10, 12, 11, 20, 30})));
    });
    const t::d_::Quote bid_only{10, std::nullopt};
    // TIME-9: "`valid` of a collection is true where any element, field or
    // entry is valid"; "`all_valid` is true where every one is".
    CHECK(quote_seen == std::vector<QuoteSeen>{
                            {start, true, false, true, bid_only, std::nullopt, true},
                            {start + 1us, true, true, true, t::d_::Quote{std::nullopt, 12}, t::Quote{10, 12}, false},
                            {start + 2us, true, true, true, t::d_::Quote{11, std::nullopt}, t::Quote{11, 12}, true},
                            {start + 3us, true, true, true, t::d_::Quote{20, 22}, t::Quote{20, 22}, true},
                            // TIME-2: the last write to a field in an
                            // evaluation is the one published.
                            {start + 4us, true, true, true, t::d_::Quote{30, 32}, t::Quote{30, 32}, true},
                        });
}

/// Publishes each delta of `script` in turn, one a cycle, or a whole quote
/// where it has a first.
struct LoseQuote {
    static constexpr auto name = "test::lose_quote";
    static inline std::vector<t::d_::Quote> script;

    static void eval(hgraph::In<"at", hgraph::TS<i64>> at, hgraph::Out<QuoteTS> out) {
        hglrt::publish(out, script.at(static_cast<std::size_t>(hglrt::checked_whole(at))));
    }
};

/// ERR-15: sample on every step, including those with no publication.
struct WatchSuccess {
    static constexpr auto name = "test::watch_success";
    static inline std::vector<std::optional<t::Quote>> seen;

    static void eval(hgraph::In<"step", hgraph::TS<i64>>,
                     hgraph::In<"quote", hgraph::TS<hglrt::result<t::Quote>>, hgraph::InputValidity::Unchecked> quote) {
        if (quote.valid()) {
            seen.push_back(hglrt::checked_whole(quote).value());
        } else {
            seen.push_back(std::nullopt);
        }
    }
};

TEST_CASE("GEN-39b, ERR-15: a partial candidate result withholds or withdraws success") {
    LoseQuote::script = {{1, std::nullopt}, {std::nullopt, 2}, {3, std::nullopt, {"ask"}}, {std::nullopt, 4}};
    WatchSuccess::seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto steps = replayed(wiring, {0, 1, 2, 3});
        const auto quote = hgraph::wire<LoseQuote>(wiring, steps);
        const auto outcome = hglrt::dispatch_result<hgraph::TS<hglrt::result<t::Quote>>>(wiring, quote);
        hgraph::wire<WatchSuccess>(wiring, steps, outcome);
    });
    CHECK(WatchSuccess::seen == std::vector<std::optional<t::Quote>>{
                                    std::nullopt, t::Quote{1, 2}, std::nullopt, t::Quote{3, 4}});
}

/// What `WatchQuote` sees of `script`, published a delta a cycle.
std::vector<QuoteSeen> lost_quotes(std::vector<t::d_::Quote> script) {
    Dense<i64> steps;
    for (std::size_t step = 0; step < script.size(); ++step) {
        steps.emplace_back(static_cast<i64>(step));
    }
    LoseQuote::script = std::move(script);
    quote_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WatchQuote>(wiring, hgraph::wire<LoseQuote>(wiring, replayed(wiring, steps)));
    });
    return quote_seen;
}

TEST_CASE("TYPE-16i: a struct's delta removes a field, and names each that lost its value") {
    using Change = t::d_::Quote;
    const std::optional<i64> none;
    const std::vector<QuoteSeen> seen = lost_quotes({
        Change{9, 9},
        Change{1, none, {"ask"}},
        // TYPE-16h: a field that is not valid has nothing to lose.
        Change{2, none, {"ask"}},
        Change{none, none, {"ask"}},
        Change{none, 5},
        // The last valid field goes in the cycle another is set.
        Change{none, none, {"bid"}},
        Change{7, none, {"ask"}},
        // TYPE-16i.3: one that leaves none valid is no tick.
        Change{none, none, {"bid", "ask"}},
    });
    REQUIRE(seen.size() == 7);
    CHECK(seen[0] == QuoteSeen{start, true, true, true, Change{9, 9}, t::Quote{9, 9}, true});
    CHECK(seen[1] == QuoteSeen{start + 1us, true, false, true, Change{1, none, {"ask"}}, std::nullopt, true});
    CHECK(seen[2] == QuoteSeen{start + 2us, true, false, true, Change{2, none}, std::nullopt, true});
    CHECK(seen[3] == QuoteSeen{start + 4us, true, true, true, Change{none, 5}, t::Quote{2, 5}, false});
    CHECK(seen[4] == QuoteSeen{start + 5us, true, false, true, Change{none, none, {"bid"}}, std::nullopt, false});
    CHECK(seen[5] == QuoteSeen{start + 6us, true, false, true, Change{7, none, {"ask"}}, std::nullopt, true});
    // The reader wakes for the loss (TIME-3), and nothing ticked.
    CHECK(seen[6] == QuoteSeen{start + 7us, false, false, false, std::nullopt, std::nullopt, false});
}

TEST_CASE("TYPE-16i.4: a name that is no field of the struct fails the write") {
    std::optional<std::string> code;
    try {
        (void)lost_quotes({t::d_::Quote{std::nullopt, std::nullopt, {"mid"}}});
    } catch (const std::exception& failure) {
        const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
        code = carried.has_value() ? carried->code : std::nullopt;
    }
    CHECK(code == hglrt::codes::no_field);
}

TEST_CASE("TYPE-16i: what a struct's delta removes is part of its value and of its text") {
    const t::d_::Quote gone{1, std::nullopt, {"ask"}};
    CHECK_FALSE(gone == t::d_::Quote{1, std::nullopt});
    CHECK(hglrt::hash_of(gone) != hglrt::hash_of(t::d_::Quote{1, std::nullopt}));
    CHECK(hglrt::text_of(gone) == "delta<test.structs::Quote>(bid: 1, removed: {\"ask\",})");
    CHECK(hglrt::text_of(t::d_::Quote{{}, {}, {"ask"}}) == "delta<test.structs::Quote>(removed: {\"ask\",})");
}

/// A reader of a quote read whole.
struct ReadQuote {
    static constexpr auto name = "test::read_quote";

    static void eval(hgraph::In<"quote", QuoteTS> quote) { (void)hglrt::checked_whole(quote); }
};

TEST_CASE("a whole read of a struct that is not all valid fails with value.unset_read (TIME-1)") {
    std::optional<std::string> code;
    try {
        (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
            hgraph::wire<ReadQuote>(wiring, hgraph::wire<UpdateQuote>(wiring, replayed(wiring, Dense<i64>{1}),
                                                                    replayed(wiring, Dense<i64>{10})));
        });
    } catch (const std::exception& failure) {
        const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
        code = carried.has_value() ? carried->code : std::nullopt;
    }
    CHECK(code == "value.unset_read");
}

std::vector<std::pair<datetime, i64>> bid_ticks;

/// A reader of an `i64` connection, which keeps each value it is given.
struct KeepTicks {
    static constexpr auto name = "test::keep_ticks";

    static void eval(hgraph::In<"value", hgraph::TS<i64>> value, hgraph::DateTime now) {
        bid_ticks.emplace_back(now, hglrt::checked_whole(value));
    }
};

TEST_CASE("a field's connection ticks where the field publishes, and not where a sibling does (EXPR-7)") {
    bid_ticks.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto quote = hgraph::wire<UpdateQuote>(wiring, replayed(wiring, Dense<i64>{1, 2, 1}),
                                                     replayed(wiring, Dense<i64>{10, 13, 11}));
        hgraph::wire<KeepTicks>(wiring, hglrt::field_port<0>(quote));
    });
    CHECK(bid_ticks == std::vector<std::pair<datetime, i64>>{{start, 10}, {start + 2us, 11}});
}

/// `fn whole_quote(bid: i64, ask: i64) -> atomic<Quote>`.
struct WholeQuote {
    static constexpr auto name = "test::whole_quote";

    static void eval(hgraph::In<"bid", hgraph::TS<i64>> bid, hgraph::In<"ask", hgraph::TS<i64>> ask,
                     hgraph::Out<hgraph::TS<t::Quote>> out) {
        out.set(t::Quote{hglrt::checked_whole(bid), hglrt::checked_whole(ask)});
    }
};

TEST_CASE("a field of an atomic struct follows each whole publication (TYPE-9, EXPR-7)") {
    bid_ticks.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto quote = hgraph::wire<WholeQuote>(wiring, replayed(wiring, Dense<i64>{10, std::nullopt, 11}),
                                                    replayed(wiring, Dense<i64>{12, 13, std::nullopt}));
        hgraph::wire<KeepTicks>(wiring, hglrt::atomic_field<0, hgraph::TS<i64>>(wiring, quote));
    });
    CHECK(bid_ticks == std::vector<std::pair<datetime, i64>>{{start, 10}, {start + 1us, 10}, {start + 2us, 11}});
}

/// `fn rows(n: i64) -> atomic<dict<str, Quote>>`: `"a"`, and `"b"` once n is 2.
struct WholeRows {
    static constexpr auto name = "test::whole_rows";
    using Rows = hglrt::dict<hglrt::str, t::Quote>;

    static void eval(hgraph::In<"n", hgraph::TS<i64>> n, hgraph::Out<hgraph::TS<Rows>> out) {
        const i64 at = hglrt::checked_whole(n);
        Rows rows = hglrt::dict_of<hglrt::str, t::Quote>({{hglrt::str{"a"}, t::Quote{at, 7}}});
        if (at >= 2) {
            rows.insert_or_assign(hglrt::str{"b"}, t::Quote{at * 10, 8});
        }
        hglrt::publish(out, rows);
    }
};

/// `fn named(n: i64) -> str`: `"a"` for 1 and `"b"` for any other.
struct RowName {
    static constexpr auto name = "test::row_name";

    static void eval(hgraph::In<"n", hgraph::TS<i64>> n, hgraph::Out<hgraph::TS<hglrt::str>> out) {
        out.set(hglrt::str{hglrt::checked_whole(n) == 1 ? "a" : "b"});
    }
};

TEST_CASE("a part of an entry of an atomic dictionary follows the whole and the key (TYPE-9, GEN-21)") {
    const auto run = [](Dense<i64> rows, Dense<i64> keys) {
        bid_ticks.clear();
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            const auto whole = hgraph::wire<WholeRows>(wiring, replayed(wiring, rows));
            const auto key = hgraph::wire<RowName>(wiring, replayed(wiring, keys));
            hgraph::wire<KeepTicks>(
                wiring, hglrt::atomic_entry<hgraph::TS<i64>, std::index_sequence<0>>(wiring, whole, key));
        });
    };
    run(Dense<i64>{2, 3, std::nullopt, 3}, Dense<i64>{1, std::nullopt, 2, std::nullopt});
    CHECK(bid_ticks == std::vector<std::pair<datetime, i64>>{
                           {start, 2}, {start + 1us, 3}, {start + 2us, 30}, {start + 3us, 30}});
    // ERR-6, GEN-21b: the strict read of a key that is not there.
    std::optional<std::string> code;
    try {
        run(Dense<i64>{1}, Dense<i64>{2});
    } catch (const std::exception& failure) {
        const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
        code = carried.has_value() ? carried->code : std::nullopt;
    }
    CHECK(code == "value.missing_key");
}

/// `fn make_book(size: i64) -> Book`: the whole book, then its size alone.
struct MakeBook {
    static constexpr auto name = "test::make_book";

    static void eval(hgraph::In<"size", hgraph::TS<i64>> size, hgraph::Out<BookTS> out) {
        const i64 at = hglrt::checked_whole(size);
        if (at == 1) {
            hglrt::publish(out, t::Book{t::Quote{1, 2}, at});
        } else {
            hglrt::publish(out, t::d_::Book{.top = t::d_::Quote{std::nullopt, at}, .size = at});
        }
    }
};

std::vector<std::pair<t::d_::Book, t::Book>> books_seen;

struct WatchBook {
    static constexpr auto name = "test::watch_book";

    static void eval(hgraph::In<"book", BookTS> book) {
        books_seen.emplace_back(hglrt::fn_delta_value(book), hglrt::checked_whole(book));
    }
};

TEST_CASE("a struct that holds a struct publishes and reads it field by field (TYPE-9, TYPE-16)") {
    books_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WatchBook>(wiring, hgraph::wire<MakeBook>(wiring, replayed(wiring, Dense<i64>{1, 5})));
    });
    CHECK(books_seen ==
          std::vector<std::pair<t::d_::Book, t::Book>>{
              {t::d_::Book{t::d_::Quote{1, 2}, 1}, t::Book{t::Quote{1, 2}, 1}},
              {t::d_::Book{t::d_::Quote{std::nullopt, 5}, 5}, t::Book{t::Quote{1, 5}, 5}},
          });
    // TST-9: a whole cell is published as the delta of every field: a
    // struct's field as its own delta, an atomic field as its payload, and
    // a tuple's struct and tuple positions as their deltas.
    CHECK(hglrt::testing::detail::whole_delta(t::Book{t::Quote{1, 2}, 3}, 0) ==
          t::d_::Book{t::d_::Quote{1, 2}, 3});
    CHECK(hglrt::testing::detail::whole_delta(t::Envelope{t::Quote{1, 2}, 3}, 0) ==
          t::d_::Envelope{t::Quote{1, 2}, 3});
    using Nested = std::tuple<t::Quote, std::tuple<i64, i64>>;
    CHECK(hglrt::testing::detail::whole_delta(Nested{t::Quote{1, 2}, {3, 4}}, 0) ==
          hglrt::delta_t<Nested>{{t::d_::Quote{1, 2}, hglrt::delta_t<std::tuple<i64, i64>>{{3, 4}}}});
}

/// The type argument `atomic<Quote>`: a `Quote`, whose delta is the whole.
using AtomicQuote = hglrt::applied_t<t::Quote, t::Quote>;
using HeldBox = t::Box<t::Quote>;
using HeldBoxDelta = t::d_::Box<AtomicQuote>;
using HeldBoxOrigin = hglrt::applied_t<HeldBox, HeldBoxDelta>;
using HeldBoxTS = hgraph::NominalTSB<
    hgraph::HeldNominalBundle<HeldBoxOrigin, hgraph::BundleParents<>,
                              hgraph::Field<"value", hgraph::TS<t::Quote>>, hgraph::Field<"count", hgraph::TS<i64>>>,
    hgraph::Field<"value", hgraph::TS<t::Quote>>, hgraph::Field<"count", hgraph::TS<i64>>>;

static_assert(std::is_same_v<hglrt::applied_t<t::Quote, t::d_::Quote>, t::Quote>);
static_assert(std::is_same_v<hglrt::applied_t<i64, i64>, i64>);
static_assert(std::is_same_v<hglrt::held_t<AtomicQuote>, t::Quote>);
static_assert(std::is_same_v<hglrt::delta_t<AtomicQuote>, t::Quote>);
static_assert(std::is_same_v<hglrt::schema_value_t<HeldBoxTS>, HeldBox>);
static_assert(std::is_same_v<hglrt::endpoint_read<HeldBoxTS>::delta_type, HeldBoxDelta>);

/// The type argument `rolling_window<f64, 3>`, and one with other bounds: the
/// samples, and the arrival as its delta (TYPE-11, TYPE-16).
using WindowOfThree = hglrt::windowed<hglrt::list<double>, double, hglrt::type_tag{"rolling_window<f64, 3>"}>;
using WindowOfFour = hglrt::windowed<hglrt::list<double>, double, hglrt::type_tag{"rolling_window<f64, 4>"}>;
static_assert(std::is_same_v<hglrt::held_t<WindowOfThree>, hglrt::list<double>>);
static_assert(std::is_same_v<hglrt::delta_t<WindowOfThree>, double>);
static_assert(!std::is_same_v<WindowOfThree, WindowOfFour>);

/// A set that arrives is a value with a delta of its own. A delta's is itself.
using WindowOfSets =
    hglrt::windowed<hglrt::list<hglrt::set<i64>>, hglrt::set<i64>, hglrt::type_tag{"rolling_window<set<i64>, 3>"}>;
static_assert(std::is_same_v<hglrt::delta_t<WindowOfSets>, hglrt::set<i64>>);
static_assert(std::is_same_v<hglrt::delta_t<hglrt::delta_t<WindowOfSets>>, hglrt::set_delta<i64>>);
static_assert(std::is_same_v<hglrt::delta_t<hglrt::delta_t<hglrt::set<i64>>>, hglrt::set_delta<i64>>);

/// `Ts[0]` and `Ts[-1]` (GEN-17).
static_assert(std::is_same_v<hglrt::member_t<0, i64, WindowOfThree>, i64>);
static_assert(std::is_same_v<hglrt::member_t<-1, i64, WindowOfThree>, WindowOfThree>);

/// `fn make_box(count: i64) -> Box<atomic<Quote>>`: the whole box, then its
/// quote alone, then its count alone.
struct MakeBox {
    static constexpr auto name = "test::make_box";

    static void eval(hgraph::In<"count", hgraph::TS<i64>> count, hgraph::Out<HeldBoxTS> out) {
        const i64 at = hglrt::checked_whole(count);
        if (at == 1) {
            hglrt::publish(out, HeldBox{t::Quote{1, 2}, at});
        } else if (at == 2) {
            hglrt::publish(out, HeldBoxDelta{.value = t::Quote{1, 5}, .count = std::nullopt});
        } else {
            hglrt::publish(out, HeldBoxDelta{.value = std::nullopt, .count = at});
        }
    }
};

/// The same struct applied to the plain `Quote`, in the same graph.
struct MakePlainBox {
    static constexpr auto name = "test::make_plain_box";

    static void eval(hgraph::In<"count", hgraph::TS<i64>> count, hgraph::Out<hgraph::NativeTSB<HeldBox>> out) {
        hglrt::publish(out, t::d_::Box<t::Quote>{.value = t::d_::Quote{.bid = 1, .ask = std::nullopt},
                                                .count = hglrt::checked_whole(count)});
    }
};

std::vector<std::pair<HeldBoxDelta, HeldBox>> boxes_seen;
std::vector<t::d_::Box<t::Quote>> plain_boxes_seen;

struct WatchBox {
    static constexpr auto name = "test::watch_box";

    static void eval(hgraph::In<"box", HeldBoxTS> box) {
        boxes_seen.emplace_back(hglrt::fn_delta_value(box), hglrt::checked_whole(box));
    }
};

struct WatchPlainBox {
    static constexpr auto name = "test::watch_plain_box";

    static void eval(hgraph::In<"box", hgraph::NativeTSB<HeldBox>, hgraph::InputValidity::Unchecked> box) {
        plain_boxes_seen.push_back(hglrt::fn_delta_value(box));
    }
};

TEST_CASE("a generic struct applied to an atomic keeps it, beside the same struct applied to the plain type "
          "(TYPE-3, TYPE-9, TYPE-16, #2593)") {
    boxes_seen.clear();
    plain_boxes_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto counts = replayed(wiring, Dense<i64>{1, 2, 3});
        hgraph::wire<WatchBox>(wiring, hgraph::wire<MakeBox>(wiring, counts));
        hgraph::wire<WatchPlainBox>(wiring, hgraph::wire<MakePlainBox>(wiring, counts));
    });
    CHECK(boxes_seen == std::vector<std::pair<HeldBoxDelta, HeldBox>>{
                            {HeldBoxDelta{t::Quote{1, 2}, 1}, HeldBox{t::Quote{1, 2}, 1}},
                            {HeldBoxDelta{t::Quote{1, 5}, std::nullopt}, HeldBox{t::Quote{1, 5}, 1}},
                            {HeldBoxDelta{std::nullopt, 3}, HeldBox{t::Quote{1, 5}, 3}},
                        });
    REQUIRE(plain_boxes_seen.size() == 3);
    CHECK(plain_boxes_seen.front() == t::d_::Box<t::Quote>{t::d_::Quote{1, std::nullopt}, 1});
    CHECK(hglrt::type_name<AtomicQuote>() == "atomic<test.structs::Quote>");
}

/// `fn set_one_part(first: i64, value: i64) -> tuple<i64, i64>`, which
/// publishes a delta of one position.
struct SetOnePart {
    static constexpr auto name = "test::set_one_part";

    static void eval(hgraph::In<"first", hgraph::TS<i64>> first, hgraph::In<"value", hgraph::TS<i64>> value,
                     hgraph::Out<PairTS> out) {
        const i64 at = hglrt::checked_whole(value);
        if (hglrt::checked_whole(first) == 1) {
            hglrt::publish(out, hglrt::delta_t<std::tuple<i64, i64>>{{at, std::nullopt}});
        } else {
            hglrt::publish(out, hglrt::delta_t<std::tuple<i64, i64>>{{std::nullopt, at}});
        }
    }
};

std::vector<std::tuple<bool, bool, std::optional<std::tuple<i64, i64>>>> pairs_seen;

struct WatchPair {
    static constexpr auto name = "test::watch_pair";

    static void eval(hgraph::In<"pair", PairTS> pair) {
        pairs_seen.emplace_back(hglrt::fn_valid(pair), hglrt::fn_all_valid(pair),
                                hglrt::endpoint_read<PairTS>::held(pair));
    }
};

TEST_CASE("a tuple is valid once a position is, and all valid once both are (TIME-9)") {
    pairs_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WatchPair>(wiring, hgraph::wire<SetOnePart>(wiring, replayed(wiring, Dense<i64>{1, 2, 1}),
                                                                  replayed(wiring, Dense<i64>{3, 8, 4})));
    });
    CHECK(pairs_seen == std::vector<std::tuple<bool, bool, std::optional<std::tuple<i64, i64>>>>{
                            {true, false, std::nullopt},
                            {true, true, std::tuple<i64, i64>{3, 8}},
                            {true, true, std::tuple<i64, i64>{4, 8}},
                        });
}

TEST_CASE("a native bundle with list fields packs and reads back (TYPE-9)") {
    const t::Lists lists{{1, 2}, {3, 4, 5}, {t::Quote{6, 7}, t::Quote{8, 9}}, {}};
    const hgraph::Value value{lists};
    CHECK(value.view().template checked_as<t::Lists>() == lists);

    // The temporal form of the same bundle: each list field as the lists
    // family's TSL of its element's form, the fixed size a `std::size_t`.
    using Temporal = hgraph::NativeTSB<t::Lists>;
    static_assert(std::is_same_v<
                  Temporal,
                  hgraph::NominalTSB<
                      t::Lists,
                      hgraph::Field<"fixed", hgraph::TSL<hgraph::TS<hgraph::Int>, std::size_t{2}>>,
                      hgraph::Field<"growing", hgraph::TSL<hgraph::TS<hgraph::Int>>>,
                      hgraph::Field<"quotes",
                                    hgraph::TSL<hgraph::NativeTSB<t::Quote>, std::size_t{2}>>,
                      hgraph::Field<"empty", hgraph::TSL<hgraph::TS<hgraph::Int>, std::size_t{0}>>>>);
}

using FixedCountsSchema =
    hgraph::NominalTSB<t::FixedCounts, hgraph::Field<"counts", hgraph::TSL<hgraph::TS<i64>, 2>>>;
using FixedCountsOutput = hgraph::Out<FixedCountsSchema>;
using ListedTuple = std::tuple<hglrt::list<i64>>;
using ListedTupleSchema = hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::TSL<hgraph::TS<i64>>>>;
using ListedTupleOutput = hgraph::Out<ListedTupleSchema>;

void publish_bad_counts_at_hgl_source(const FixedCountsOutput& out);
void publish_bad_tuple_at_hgl_source(const ListedTupleOutput& out);

unsigned refused_publications = 0;

struct WriteBadCounts {
    static constexpr auto name = "test::write_bad_counts";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>>, FixedCountsOutput out) {
        try {
            publish_bad_counts_at_hgl_source(out);
            FAIL("expected the fixed list to refuse the index");
        } catch (const hglrt::Failure& failure) {
            ++refused_publications;
            CHECK(failure.error().code == "value.index_out_of_range");
            CHECK(std::string_view{failure.where().file_name()} == "demo/list_publications.hgl");
            CHECK(failure.where().line() == 16);
        }
    }
};

struct WriteBadTuple {
    static constexpr auto name = "test::write_bad_tuple";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>>, ListedTupleOutput out) {
        try {
            publish_bad_tuple_at_hgl_source(out);
            FAIL("expected the growing list to refuse the contradictory delta");
        } catch (const hglrt::Failure& failure) {
            ++refused_publications;
            CHECK(failure.error().code == "value.index_out_of_range");
            CHECK(failure.error().message == "the delta updates the position 2 and gives the list a size of 1");
            CHECK(std::string_view{failure.where().file_name()} == "demo/list_publications.hgl");
            CHECK(failure.where().line() == 24);
        }
    }
};

struct ObserveBadPublications {
    static constexpr auto name = "test::observe_bad_publications";

    static void eval(hgraph::In<"counts", FixedCountsSchema, hgraph::InputValidity::Unchecked>,
                     hgraph::In<"tuple", ListedTupleSchema, hgraph::InputValidity::Unchecked>) {}
};

TEST_CASE("an out-of-bounds list delta in a struct or tuple reports the code and HGL write (TYPE-16, EXPR-3)") {
    refused_publications = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto tick = replayed(wiring, Dense<i64>{1});
        hgraph::wire<ObserveBadPublications>(wiring, hgraph::wire<WriteBadCounts>(wiring, tick),
                                             hgraph::wire<WriteBadTuple>(wiring, tick));
    });
    CHECK(refused_publications == 2);
}

template <auto Kind>
struct TaggedValue {
    i64 value{};
    friend bool operator==(const TaggedValue&, const TaggedValue&) = default;
};

TEST_CASE("type_tag distinguishes generic struct template identities (TYPE-18, GEN-13)") {
    using First = TaggedValue<hglrt::type_tag{"i64"}>;
    using Same = TaggedValue<hglrt::type_tag{"i64"}>;
    using Other = TaggedValue<hglrt::type_tag{"f64"}>;
    using ModuleA = TaggedValue<hglrt::type_tag{"declaration(1,0)<>"}>;
    using ModuleB = TaggedValue<hglrt::type_tag{"declaration(2,0)<>"}>;
    static_assert(std::same_as<First, Same>);
    static_assert(!std::same_as<First, Other>);
    static_assert(!std::same_as<ModuleA, ModuleB>);
    const First a{7};
    const Same b{7};
    CHECK(a == b);
}

enum class SampleMode : i64 { fast = 0, slow = 2 };
constexpr hglrt::EnumNames<SampleMode, 2> hgl_enum(SampleMode) noexcept {
    return {"test::SampleMode", {{SampleMode::fast, "fast"}, {SampleMode::slow, "slow"}}, {0, 2}};
}

enum class OtherMode : i64 { fast = 0 };
constexpr hglrt::EnumNames<OtherMode, 1> hgl_enum(OtherMode) noexcept {
    return {"test::OtherMode", {{OtherMode::fast, "fast"}}, {0}};
}

TEST_CASE("nominal_struct_name distinguishes generic value arguments and builds distinct schemas (TYPE-3, TYPE-9)") {
    using IntOne = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Bucket", hglrt::value_arg<i64{1}>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using IntTwo = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Bucket", hglrt::value_arg<i64{2}>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using IntMin = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Bucket", hglrt::value_arg<std::numeric_limits<i64>::min()>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using PlainBucket1 = hgraph::NominalBundle<
        "test", "Bucket_1", false, hgraph::BundleParents<>, hgraph::BundleArguments<>,
        hgraph::Field<"value", i64>>;
    using PosZero = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Scaled", hglrt::value_arg<0.0>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using NegZero = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Scaled", hglrt::value_arg<-0.0>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using FlagTrue = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Flagged", hglrt::value_arg<true>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using FlagFalse = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Flagged", hglrt::value_arg<false>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using ModeFast = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Modeled", hglrt::value_arg<SampleMode::fast>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using ModeSlow = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Modeled", hglrt::value_arg<SampleMode::slow>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using OtherModeFast = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Modeled", hglrt::value_arg<OtherMode::fast>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using KindInt = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Tagged", hglrt::value_arg<hglrt::type_tag{"i64"}>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using KindStr = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Tagged", hglrt::value_arg<hglrt::type_tag{"str"}>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using KindNamedA = hgraph::NominalBundle<
        "test",
        hglrt::nominal_struct_name<"Tagged", hglrt::value_arg<hglrt::type_tag{"declaration(1,0)<>", "Descriptor"}>>,
        false, hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using KindNamedB = hgraph::NominalBundle<
        "test",
        hglrt::nominal_struct_name<"Tagged", hglrt::value_arg<hglrt::type_tag{"declaration(2,0)<>", "Descriptor"}>>,
        false, hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using MixedInt1 = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Mixed", hglrt::type_arg_slot, hglrt::value_arg<i64{1}>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<i64>, hgraph::Field<"value", i64>>;
    using MixedStr1 = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Mixed", hglrt::type_arg_slot, hglrt::value_arg<i64{1}>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<hglrt::str>, hgraph::Field<"value", hglrt::str>>;
    using MixedInt2 = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Mixed", hglrt::type_arg_slot, hglrt::value_arg<i64{2}>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<i64>, hgraph::Field<"value", i64>>;
    using InferredInt2 = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Sized", hglrt::value_arg<2>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using InferredInt3 = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Sized", hglrt::value_arg<3>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<>, hgraph::Field<"value", i64>>;
    using InferredMixedInt2 = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Row", hglrt::type_arg_slot, hglrt::value_arg<2>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<i64>, hgraph::Field<"value", i64>>;
    using InferredMixedInt3 = hgraph::NominalBundle<
        "test", hglrt::nominal_struct_name<"Row", hglrt::type_arg_slot, hglrt::value_arg<3>>, false,
        hgraph::BundleParents<>, hgraph::BundleArguments<i64>, hgraph::Field<"value", i64>>;

    CHECK(hgraph::value_schema_descriptor<IntOne>::value_meta() !=
          hgraph::value_schema_descriptor<IntTwo>::value_meta());
    CHECK(hgraph::value_schema_descriptor<IntOne>::value_meta() !=
          hgraph::value_schema_descriptor<IntMin>::value_meta());
    CHECK(hgraph::value_schema_descriptor<IntOne>::value_meta() !=
          hgraph::value_schema_descriptor<PlainBucket1>::value_meta());
    CHECK(hgraph::value_schema_descriptor<PosZero>::value_meta() !=
          hgraph::value_schema_descriptor<NegZero>::value_meta());
    CHECK(hgraph::value_schema_descriptor<FlagTrue>::value_meta() !=
          hgraph::value_schema_descriptor<FlagFalse>::value_meta());
    CHECK(hgraph::value_schema_descriptor<ModeFast>::value_meta() !=
          hgraph::value_schema_descriptor<ModeSlow>::value_meta());
    CHECK(hgraph::value_schema_descriptor<ModeFast>::value_meta() !=
          hgraph::value_schema_descriptor<OtherModeFast>::value_meta());
    CHECK(hgraph::value_schema_descriptor<KindInt>::value_meta() !=
          hgraph::value_schema_descriptor<KindStr>::value_meta());
    CHECK(hgraph::value_schema_descriptor<KindNamedA>::value_meta() !=
          hgraph::value_schema_descriptor<KindNamedB>::value_meta());
    CHECK(hgraph::value_schema_descriptor<MixedInt1>::value_meta() !=
          hgraph::value_schema_descriptor<MixedStr1>::value_meta());
    CHECK(hgraph::value_schema_descriptor<MixedInt1>::value_meta() !=
          hgraph::value_schema_descriptor<MixedInt2>::value_meta());
    CHECK(hgraph::value_schema_descriptor<InferredInt2>::value_meta() !=
          hgraph::value_schema_descriptor<InferredInt3>::value_meta());
    CHECK(hgraph::value_schema_descriptor<InferredMixedInt2>::value_meta() !=
          hgraph::value_schema_descriptor<InferredMixedInt3>::value_meta());
    CHECK(hglrt::nominal_struct_name<"Sized", hglrt::value_arg<2>>.sv() ==
          hglrt::nominal_struct_name<"Sized", hglrt::value_arg<i64{2}>>.sv());
    CHECK(hglrt::nominal_struct_name<"Flagged", hglrt::value_arg<true>>.sv() !=
          hglrt::nominal_struct_name<"Flagged", hglrt::value_arg<1>>.sv());
    CHECK(hglrt::applied_struct_name<hglrt::type_arg<i64>, hglrt::value_arg<i64{2}>>("test::Mixed") ==
          "test::Mixed<i64, 2>");
    CHECK(hglrt::applied_struct_name<hglrt::value_arg<2>>("test::Sized") == "test::Sized<2>");
    CHECK(hglrt::applied_struct_name<hglrt::value_arg<std::size_t{3}>>("test::Sized") == "test::Sized<3>");
    CHECK(hglrt::applied_struct_name<hglrt::type_arg<i64>, hglrt::value_arg<2>>("test::Row") == "test::Row<i64, 2>");
    CHECK(hglrt::applied_struct_name<hglrt::value_arg<true>>("test::Flagged") == "test::Flagged<true>");
    CHECK(hglrt::applied_struct_name<hglrt::value_arg<false>>("test::Flagged") == "test::Flagged<false>");
    CHECK(hglrt::applied_struct_name<hglrt::value_arg<hglrt::type_tag{"i64"}>>("test::Tagged") ==
          "test::Tagged<i64>");
    CHECK(hglrt::applied_struct_name<hglrt::value_arg<hglrt::type_tag{"declaration(1,0)<>", "Descriptor"}>>(
              "test::Tagged") == "test::Tagged<Descriptor>");
    CHECK(hglrt::applied_struct_name<
              hglrt::value_arg<hglrt::type_tag{"list<declaration(1,0)<>,2>", "list<Descriptor, 2>"}>>(
              "test::Tagged") == "test::Tagged<list<Descriptor, 2>>");
    // TYPE-18, FMT-5: a `duration` or `str` argument's tag shows its text, not its key.
    CHECK(hglrt::applied_struct_name<hglrt::value_arg<hglrt::type_tag{"-250000us", "-250ms"}>>("test::Timed") ==
          "test::Timed<-250ms>");
    CHECK(hglrt::applied_struct_name<hglrt::value_arg<hglrt::type_tag{"\"x, y\"", "\"x, y\""}>,
                                     hglrt::value_arg<hglrt::type_tag{"\"z\"", "\"z\""}>>("test::Two") ==
          "test::Two<\"x, y\", \"z\">");
    // One text for two values would make one type of two: the key tells them apart.
    static_assert(hglrt::nominal_struct_name<"Timed", hglrt::value_arg<hglrt::type_tag{"300000000us", "5m"}>>.sv() !=
                  hglrt::nominal_struct_name<"Timed", hglrt::value_arg<hglrt::type_tag{"360000000us", "5m"}>>.sv());

    // GEN-10, TYPE-3, TYPE-9: a type pack beside a generic value expands to one
    // slot per pack member, keeping pack arity, value arguments and pack order distinct.
    static_assert(hglrt::nominal_struct_name<"Nth", hglrt::value_arg<i64{0}>>.sv() == "Nth<0>");
    static_assert(
        hglrt::nominal_struct_name<"Nth", hglrt::value_arg<i64{0}>, hglrt::pack_arg_slot<i64>,
                                   hglrt::pack_arg_slot<hglrt::str>>.sv() == "Nth<0, _, _>");
    static_assert(
        hglrt::nominal_struct_name<"Nth", hglrt::value_arg<i64{1}>, hglrt::pack_arg_slot<i64>,
                                   hglrt::pack_arg_slot<hglrt::str>>.sv() == "Nth<1, _, _>");
    static_assert(
        hglrt::nominal_struct_name<"Front", hglrt::pack_arg_slot<i64>, hglrt::value_arg<i64{2}>>.sv() ==
        "Front<_, 2>");
    using PackZero = hgraph::NominalBundle<
        "test",
        hglrt::nominal_struct_name<"Nth", hglrt::value_arg<i64{0}>, hglrt::pack_arg_slot<i64>,
                                   hglrt::pack_arg_slot<hglrt::str>>,
        false, hgraph::BundleParents<>, hgraph::BundleArguments<i64, hglrt::str>, hgraph::Field<"value", i64>>;
    using PackOne = hgraph::NominalBundle<
        "test",
        hglrt::nominal_struct_name<"Nth", hglrt::value_arg<i64{1}>, hglrt::pack_arg_slot<i64>,
                                   hglrt::pack_arg_slot<hglrt::str>>,
        false, hgraph::BundleParents<>, hgraph::BundleArguments<i64, hglrt::str>,
        hgraph::Field<"value", hglrt::str>>;
    CHECK(hgraph::value_schema_descriptor<PackZero>::value_meta() !=
          hgraph::value_schema_descriptor<PackOne>::value_meta());

    // TYPE-9, TYPE-14, TYPE-16: a nullable applied struct with an atomic list
    // field uses `parted` and `Writer<std::optional<V>, nullable_delta<V, DV>>`.
    using AtomicList = hglrt::applied_t<hglrt::list<i64>, hglrt::list<i64>>;
    using AtomicListBox = t::Box<hglrt::list<i64>>;
    using AtomicListBoxDelta = t::d_::Box<AtomicList>;
    using AtomicListOrigin = hglrt::applied_t<AtomicListBox, AtomicListBoxDelta>;
    using PartedAtomicBoxTS = hgraph::NominalTSB<
        hglrt::parted<AtomicListOrigin, hgraph::BundleParents<>,
                      hgraph::Field<"value", hgraph::TS<hglrt::list<i64>>>,
                      hgraph::Field<"count", hgraph::TS<i64>>>,
        hgraph::Field<"value", hgraph::TS<hglrt::list<i64>>>, hgraph::Field<"count", hgraph::TS<i64>>>;
    using NullableAtomicBoxTS = hglrt::null_or<PartedAtomicBoxTS>;
    static_assert(std::is_same_v<hglrt::schema_value_t<NullableAtomicBoxTS>, std::optional<AtomicListBox>>);
    static_assert(std::is_same_v<hglrt::endpoint_read<NullableAtomicBoxTS>::delta_type,
                                 hglrt::nullable_delta<AtomicListBox, AtomicListBoxDelta>>);
    CHECK(hgraph::schema_descriptor<NullableAtomicBoxTS>::ts_meta() != nullptr);
    using AtomicBoxTrace = hglrt::testing::Dense<std::optional<AtomicListBox>,
                                                 hglrt::nullable_delta<AtomicListBox, AtomicListBoxDelta>>;
    using AtomicBoxCell = hglrt::testing::Cell<std::optional<AtomicListBox>,
                                               hglrt::nullable_delta<AtomicListBox, AtomicListBoxDelta>>;
    const AtomicBoxTrace trace{
        AtomicBoxCell{hglrt::testing::Whole<std::optional<AtomicListBox>>{std::nullopt}},
        AtomicBoxCell{hglrt::testing::Whole<std::optional<AtomicListBox>>{
            AtomicListBox{hglrt::list<i64>{1, 2}, 3}}},
    };
    const auto items = hglrt::testing::replay_items(trace, start);
    REQUIRE(items.size() == 2);
    CHECK_FALSE(std::get<1>(items[0]).value.has_value());
    REQUIRE(std::get<1>(items[1]).value.has_value());
    CHECK(std::get<1>(items[1]).value->value == std::optional<hglrt::list<i64>>{hglrt::list<i64>{1, 2}});
    CHECK(std::get<1>(items[1]).value->count == std::optional<i64>{3});

    // TYPE-14, TST-9: nullable collections share `NullableWriter` via `NullablePublisher`.
    using MaybeList = std::optional<hglrt::list<i64>>;
    const auto list_items = hglrt::testing::replay_items(
        Dense<MaybeList>{
            hglrt::testing::Cell<MaybeList>{hglrt::testing::Whole<MaybeList>{std::nullopt}},
            hglrt::testing::Cell<MaybeList>{hglrt::testing::Whole<MaybeList>{hglrt::list<i64>{4, 5}}},
        },
        start);
    REQUIRE(list_items.size() == 2);
    CHECK_FALSE(std::get<1>(list_items[0]).value.has_value());
    REQUIRE(std::get<1>(list_items[1]).value.has_value());
}

// The generated code sets the HGL file and line at each publication.
// A composite child such as this tuple receives that place through its publisher.
void publish_bad_counts_at_hgl_source(const FixedCountsOutput& out) {
    using Delta = hglrt::delta_t<std::array<i64, 2>>;
#line 16 "demo/list_publications.hgl"
    hglrt::publish(out, t::d_::FixedCounts{Delta{.updated = {{2, 8}}}});
}

void publish_bad_tuple_at_hgl_source(const ListedTupleOutput& out) {
    using Delta = hglrt::delta_t<hglrt::list<i64>>;
    const hglrt::delta_t<ListedTuple> delta{Delta{.updated = {{2, 8}}, .size_modified = 1}};
#line 24 "demo/list_publications.hgl"
    hglrt::publish(out, delta, std::source_location::current());
}

TEST_CASE("a struct's or a tuple's delta gives an invalid one a value where it sets a part (TIME-7)") {
    const hglrt::not_held none;
    using Given = hglrt::gives_value<QuoteTS>;
    CHECK(Given::of(none, t::Quote{1, 2}));
    CHECK_FALSE(Given::of(none, t::d_::Quote{}));
    CHECK(Given::of(none, t::d_::Quote{{}, 2}));
    // A field whose own delta sets nothing gives nothing.
    using GivenBook = hglrt::gives_value<BookTS>;
    CHECK_FALSE(GivenBook::of(none, t::d_::Book{t::d_::Quote{}, {}}));
    CHECK(GivenBook::of(none, t::d_::Book{t::d_::Quote{1, {}}, {}}));
    using GivenPair = hglrt::gives_value<PairTS>;
    using PairDelta = hglrt::delta_t<std::tuple<i64, i64>>;
    CHECK(GivenPair::of(none, std::tuple<i64, i64>{1, 2}));
    CHECK_FALSE(GivenPair::of(none, PairDelta{}));
    CHECK(GivenPair::of(none, PairDelta{{std::nullopt, 2}}));
    // A nullable tuple is null, or a tuple with a position given.
    using GivenNullable = hglrt::gives_value<hglrt::null_or<PairTS>>;
    CHECK(GivenNullable::of(none, std::optional<std::tuple<i64, i64>>{}));
    CHECK_FALSE(GivenNullable::of(none, PairDelta{}));
    CHECK(GivenNullable::of(none, PairDelta{{1, std::nullopt}}));
    // So is a nullable struct, whose delta may be wrapped (TYPE-16g).
    using GivenOptional = hglrt::gives_value<hglrt::null_or<QuoteTS>>;
    using OptionalDelta = hglrt::delta_t<std::optional<t::Quote>>;
    CHECK(GivenOptional::of(none, OptionalDelta{}));
    CHECK_FALSE(GivenOptional::of(none, t::d_::Quote{}));
    CHECK_FALSE(GivenOptional::of(none, OptionalDelta{t::d_::Quote{}}));
    CHECK(GivenOptional::of(none, OptionalDelta{t::d_::Quote{{}, 2}}));
}

/// `invalidate(out.bid)` and its neighbours: 0 publishes the quote whole, 1
/// invalidates its ask, 2 its bid, 3 sets its bid alone, and 4 invalidates the
/// ask and then tries each write that would give it a value.
struct ClearField {
    static constexpr auto name = "test::clear_field";

    static void eval(hgraph::In<"at", hgraph::TS<i64>> at, hgraph::Out<QuoteTS> out) {
        using Change = t::d_::Quote;
        const std::optional<i64> none;
        switch (hglrt::checked_whole(at)) {
        case 0:
            hglrt::publish(out, t::Quote{1, 2});
            break;
        case 1:
            hglrt::invalidate_part(out, {1});
            break;
        case 2:
            hglrt::invalidate_part(out, {0});
            break;
        case 3:
            hglrt::publish(out, Change{3, none});
            break;
        default: {
            hglrt::Invalidation invalidated;
            invalidated.part(out, {1});
            const auto code = [](auto&& write) { return hglrt_test::code_raised(write); };
            const auto refused = hglrt::codes::write_after_invalidate;
            // END-4: the place itself, and a whole or a delta that gives it one.
            CHECK(code([&] { (void)invalidated.admit<1>(hglrt::child<1>(out), i64{5}); }) == refused);
            CHECK(code([&] { (void)invalidated.admit(out, t::Quote{1, 2}); }) == refused);
            CHECK(code([&] { (void)invalidated.admit(out, Change{none, 2}); }) == refused);
            // What does not: the other field, a delta without the field, and one that removes it.
            CHECK_FALSE(code([&] { (void)invalidated.admit<0>(hglrt::child<0>(out), i64{5}); }).has_value());
            CHECK_FALSE(code([&] { (void)invalidated.admit(out, Change{4, none}); }).has_value());
            CHECK_FALSE(code([&] { (void)invalidated.admit(out, Change{none, none, {"ask"}}); }).has_value());
            // FN-15: a call that is lent the result and gives the field a value.
            CHECK_FALSE(code([&] { invalidated.lend(out, [&] { hglrt::child<0>(out).set(6); }); }).has_value());
            CHECK(code([&] { invalidated.lend(out, [&] { hglrt::child<1>(out).set(7); }); }) == refused);
            CHECK_FALSE(hglrt::fn_valid(hglrt::child<1>(out)));
        }
        }
    }
};

TEST_CASE("END-11: a field invalidated alone is a removal, and the last one takes the struct with it (END-7)") {
    using Change = t::d_::Quote;
    const std::optional<i64> none;
    quote_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        // The repeated 1 invalidates a field that is not valid, which is silent.
        hgraph::wire<WatchQuote>(
            wiring, hgraph::wire<ClearField>(wiring, replayed(wiring, Dense<i64>{0, 1, 1, 2, 3, 0, 4})));
    });
    REQUIRE(quote_seen.size() == 6);
    CHECK(quote_seen[0] == QuoteSeen{start, true, true, true, Change{1, 2}, t::Quote{1, 2}, true});
    CHECK(quote_seen[1] == QuoteSeen{start + 1us, true, false, true, Change{none, none, {"ask"}}, std::nullopt, false});
    CHECK(quote_seen[2] == QuoteSeen{start + 3us, false, false, false, std::nullopt, std::nullopt, false});
    CHECK(quote_seen[3] == QuoteSeen{start + 4us, true, false, true, Change{3, none}, std::nullopt, true});
    CHECK(quote_seen[4] == QuoteSeen{start + 5us, true, true, true, Change{1, 2}, t::Quote{1, 2}, true});
    CHECK(quote_seen[5] == QuoteSeen{start + 6us, true, false, true, Change{6, none, {"ask"}}, std::nullopt, true});
}

/// How many evaluations of `RestoreFields` ended.
int fields_restored = 0;

/// `invalidate(out.bid)` and `invalidate(out.ask)`, and then a call that is lent
/// `out` and sets both. At 0 the call returns, and at 1 it fails.
struct RestoreFields {
    static constexpr auto name = "test::restore_fields";

    static void eval(hgraph::In<"at", hgraph::TS<i64>> at, hgraph::Out<QuoteTS> out) {
        const bool fails = hglrt::checked_whole(at) == 1;
        hglrt::publish(out, t::Quote{1, 2});
        hglrt::Invalidation invalidated;
        invalidated.part(out, {0});
        invalidated.part(out, {1});
        const auto restore = [&] {
            invalidated.lend(out, [&] {
                hglrt::child<0>(out).set(6);
                hglrt::child<1>(out).set(7);
                if (fails) {
                    throw std::runtime_error("the native failed");
                }
            });
        };
        if (fails) {
            CHECK_THROWS_AS(restore(), std::runtime_error);
        } else {
            CHECK(hglrt_test::code_raised(restore) == hglrt::codes::write_after_invalidate);
        }
        CHECK_FALSE(hglrt::fn_valid(hglrt::child<0>(out)));
        CHECK_FALSE(hglrt::fn_valid(hglrt::child<1>(out)));
        CHECK_FALSE(hglrt::fn_valid(out));
        ++fields_restored;
    }
};

TEST_CASE("every field that a lent call restores is cleared, also where it fails (TIME-7, END-11, FN-15)") {
    fields_restored = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        // Without a reader the graph has no use for the writer, and leaves it out.
        hgraph::wire<WatchQuote>(wiring, hgraph::wire<RestoreFields>(wiring, replayed(wiring, Dense<i64>{0, 1})));
    });
    CHECK(fields_restored == 2);
}

using QuoteRows = hgraph::TSL<QuoteTS>;

/// How many evaluations of `WriteRowAfterClear` ended.
int rows_written = 0;

/// `invalidate(out[0].ask)` of a growing list of two quotes and then
/// `out[at] = Quote(bid: 9, ask: 9)`, as the compiler writes it where only the
/// run gives `at`.
struct WriteRowAfterClear {
    static constexpr auto name = "test::write_row_after_clear";

    static void eval(hgraph::In<"at", hgraph::TS<i64>> at, hgraph::Out<QuoteRows> out) {
        hglrt::publish(out, hglrt::list<t::Quote>{t::Quote{1, 2}, t::Quote{3, 4}});
        hglrt::Invalidation invalidated;
        invalidated.part(out, {0, 1});
        const i64 index = hglrt::checked_whole(at);
        const t::Quote given{9, 9};
        const auto raised = hglrt_test::code_raised([&] {
            invalidated.admit(hglrt::child(out, index), {hglrt::list_place(out, index)}, given);
            hglrt::publish(hglrt::out_position(out, index), given);
        });
        const auto bid = [&](i64 row) { return hglrt::checked_whole(hglrt::child<0>(hglrt::child(out, row))); };
        if (index == 0 || index == -2) {
            // The bid beside the ask that was taken is not published either.
            CHECK(raised == hglrt::codes::write_after_invalidate);
            CHECK(bid(0) == 1);
            CHECK(bid(1) == 3);
        } else if (index < -2) {
            CHECK(raised == hglrt::codes::index_out_of_range);
        } else {
            CHECK_FALSE(raised.has_value());
            CHECK(bid(0) == 1);
            CHECK(bid(index) == 9);
        }
        CHECK(out.size() == (index == 3 ? 4U : 2U));
        // The other field of the row that lost its ask may be written, and
        // after `invalidate(out)` no row may, one that is not there among them.
        const auto code = [](auto&& write) { return hglrt_test::code_raised(write); };
        const auto row = hglrt::child(out, i64{0});
        CHECK_FALSE(code([&] { invalidated.admit(hglrt::child<0>(row), {i64{0}, 0}, i64{5}); }).has_value());
        CHECK(code([&] { invalidated.admit(hglrt::child<1>(row), {i64{0}, 1}, i64{5}); }) ==
              hglrt::codes::write_after_invalidate);
        const auto held = out.size();
        invalidated.mark();
        CHECK(code([&] { invalidated.admit(hglrt::child(out, i64{7}), {i64{7}}, given); }) ==
              hglrt::codes::write_after_invalidate);
        CHECK(out.size() == held);
        ++rows_written;
    }
};

/// A reader of the quotes, without which the graph has no use for the writer.
struct ReadRows {
    static constexpr auto name = "test::read_rows";

    static void eval(hgraph::In<"rows", QuoteRows, hgraph::InputValidity::Unchecked>) {}
};

TEST_CASE("TIME-7, END-11: a refused write at a position of the run publishes no part and extends no list") {
    rows_written = 0;
    for (const i64 at : {0, 1, 3, -1, -2, -3}) {
        CAPTURE(at);
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            hgraph::wire<ReadRows>(wiring, hgraph::wire<WriteRowAfterClear>(wiring, replayed(wiring, Dense<i64>{at})));
        });
    }
    CHECK(rows_written == 6);
}

/// What was seen of a book: whether it and its `top` are valid, whether it was
/// modified, and its delta where it was.
struct BookSeen {
    datetime at;
    bool valid;
    bool top_valid;
    std::optional<t::d_::Book> delta;

    friend bool operator==(const BookSeen&, const BookSeen&) = default;
};

std::vector<BookSeen> book_states;

struct WatchBookStates {
    static constexpr auto name = "test::watch_book_states";

    static void eval(hgraph::In<"book", BookTS, hgraph::InputValidity::Unchecked> book, hgraph::DateTime now) {
        book_states.push_back(
            BookSeen{now, hglrt::fn_valid(book), hglrt::fn_valid(hglrt::child<0>(book)),
                     hglrt::fn_modified(book) ? std::optional{hglrt::fn_delta_value(book)} : std::nullopt});
    }
};

/// 0 publishes the book's `top` alone, 1 invalidates `top.bid`, 2 `top.ask`,
/// 3 does the same by a delta, and 4 invalidates `top.ask` and then writes.
struct ClearNested {
    static constexpr auto name = "test::clear_nested";

    static void eval(hgraph::In<"at", hgraph::TS<i64>> at, hgraph::Out<BookTS> out) {
        using Change = t::d_::Book;
        const std::optional<i64> none;
        switch (hglrt::checked_whole(at)) {
        case 0:
            hglrt::publish(out, Change{t::d_::Quote{1, 2}, none});
            break;
        case 1:
            hglrt::invalidate_part(out, {0, 0});
            break;
        case 2:
            hglrt::invalidate_part(out, {0, 1});
            break;
        case 3:
            hglrt::publish(out, Change{t::d_::Quote{none, none, {"bid", "ask"}}, none});
            break;
        default: {
            hglrt::Invalidation invalidated;
            invalidated.part(out, {0, 1});
            const auto code = [](auto&& write) { return hglrt_test::code_raised(write); };
            const auto refused = hglrt::codes::write_after_invalidate;
            const auto top = hglrt::child<0>(out);
            CHECK(code([&] { (void)invalidated.admit<0>(top, t::Quote{1, 2}); }) == refused);
            CHECK(code([&] { (void)invalidated.admit<0>(top, t::d_::Quote{none, 2}); }) == refused);
            CHECK(code([&] { (void)invalidated.admit(out, Change{t::d_::Quote{none, 2}, none}); }) == refused);
            CHECK(code([&] { (void)invalidated.admit(out, t::Book{t::Quote{1, 2}, 3}); }) == refused);
            CHECK_FALSE(code([&] { (void)invalidated.admit(out, Change{t::d_::Quote{4, none}, 3}); }).has_value());
            CHECK_FALSE(code([&] { (void)invalidated.admit<1>(hglrt::child<1>(out), i64{3}); }).has_value());
        }
        }
    }
};

TEST_CASE("END-11: a part of a part, whose loss of its last value goes up to the result (END-7, TYPE-16i)") {
    using Change = t::d_::Book;
    const std::optional<i64> none;
    book_states.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WatchBookStates>(
            wiring, hgraph::wire<ClearNested>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 0, 3, 0, 4})));
    });
    REQUIRE(book_states.size() == 7);
    const Change whole{t::d_::Quote{1, 2}, none};
    CHECK(book_states[0] == BookSeen{start, true, true, whole});
    CHECK(book_states[1] == BookSeen{start + 1us, true, true, Change{t::d_::Quote{none, none, {"bid"}}, none}});
    CHECK(book_states[2] == BookSeen{start + 2us, false, false, std::nullopt});
    CHECK(book_states[3] == BookSeen{start + 3us, true, true, whole});
    // A delta that takes the last valid part, at any depth, does the same.
    CHECK(book_states[4] == BookSeen{start + 4us, false, false, std::nullopt});
    CHECK(book_states[5] == BookSeen{start + 5us, true, true, whole});
    CHECK(book_states[6] == BookSeen{start + 6us, true, true, Change{t::d_::Quote{none, none, {"ask"}}, none}});
}

} // namespace
