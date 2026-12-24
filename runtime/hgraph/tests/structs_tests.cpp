// Unit tests of the temporal forms of a struct, a tuple, an atomic struct and
// a nullable scalar (structs.h, nullables.h), on nodes written by hand as the
// compiler writes them, with hgraph's front end for generated code alone,
// each run in an hgraph graph in simulation. The struct is written as the
// compiler writes one: an aggregate, its delta, `hglrt::fields` of each, and
// `hgraph::native_bundle` of it.
#include "core_nodes.h"

#include <hglrt/any.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/nullables.h>
#include <hglrt/structs.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <array>
#include <chrono>
#include <cstddef>
#include <functional>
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

using hglrt::i64;

/// `struct Quote { bid: i64, ask: i64 }`.
struct Quote {
    i64 bid;
    i64 ask;

    friend bool operator==(const Quote&, const Quote&) = default;
};

namespace d_ {
/// `delta<Quote>`.
struct Quote {
    std::optional<i64> bid;
    std::optional<i64> ask;

    friend bool operator==(const Quote&, const Quote&) = default;
};
} // namespace d_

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

    friend bool operator==(const Book&, const Book&) = default;
};
} // namespace d_

/// `struct Envelope { quote: atomic<Quote>, size: i64 }`: an atomic field
/// holds its payload, and its delta's property holds the payload too.
struct Envelope {
    Quote quote;
    i64 size;

    friend bool operator==(const Envelope&, const Envelope&) = default;
};

namespace d_ {
/// `delta<Envelope>`.
struct Envelope {
    std::optional<hglrt_structs_test::Quote> quote;
    std::optional<i64> size;

    friend bool operator==(const Envelope&, const Envelope&) = default;
};
} // namespace d_

/// `struct FixedCounts { counts: list<i64, 2> }`.
struct FixedCounts {
    std::array<i64, 2> counts;
};

namespace d_ {
struct FixedCounts {
    std::optional<hglrt::delta_t<std::array<i64, 2>>> counts;
};
} // namespace d_

/// `struct Tagged { bid: i64, tag: i64?, label: str? }`: a struct with
/// optional scalar fields, carried whole in `TS<Optional<Tagged>>` (#1234).
struct Tagged {
    i64 bid{};
    std::optional<i64> tag{};
    std::optional<hglrt::str> label{};

    friend bool operator==(const Tagged&, const Tagged&) = default;
};

namespace d_ {
struct Tagged {
    std::optional<i64> bid{};
    std::optional<hglrt::delta_t<std::optional<i64>>> tag{};
    std::optional<hglrt::delta_t<std::optional<hglrt::str>>> label{};

    friend bool operator==(const Tagged&, const Tagged&) = default;
};
} // namespace d_

/// `struct NestedTagged { id: i64, inner: Tagged, note: str? }`: a struct with
/// both a nested struct (which itself has optional fields) and an optional
/// field, carried whole in `TS<Optional<NestedTagged>>` (#1234).
struct NestedTagged {
    i64 id{};
    Tagged inner{};
    std::optional<hglrt::str> note{};

    friend bool operator==(const NestedTagged&, const NestedTagged&) = default;
};

namespace d_ {
struct NestedTagged {
    std::optional<i64> id{};
    std::optional<d_::Tagged> inner{};
    std::optional<hglrt::delta_t<std::optional<hglrt::str>>> note{};

    friend bool operator==(const NestedTagged&, const NestedTagged&) = default;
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

/// `struct WindowBox { price: rolling_window<i64, 3> }`.
struct WindowBox {
    hglrt::list<i64> price;

    friend bool operator==(const WindowBox&, const WindowBox&) = default;
};

namespace d_ {
/// `delta<WindowBox>`: a window field's HGL delta is its arrival `i64`.
struct WindowBox {
    std::optional<i64> price{};

    friend bool operator==(const WindowBox&, const WindowBox&) = default;
};
} // namespace d_

/// `struct WindowAndList { items: list<i64>, price: rolling_window<i64, 3> }`.
struct WindowAndList {
    hglrt::list<i64> items;
    hglrt::list<i64> price;

    friend bool operator==(const WindowAndList&, const WindowAndList&) = default;
};

namespace d_ {
/// `delta<WindowAndList>`: position changes for `items`, arrival for `price`.
struct WindowAndList {
    std::optional<hglrt::list_delta<hglrt::list<i64>>> items{};
    std::optional<i64> price{};

    friend bool operator==(const WindowAndList&, const WindowAndList&) = default;
};
} // namespace d_

/// `struct NestedWindow { inner: WindowAndList }`.
struct NestedWindow {
    WindowAndList inner;

    friend bool operator==(const NestedWindow&, const NestedWindow&) = default;
};

namespace d_ {
/// `delta<NestedWindow>`.
struct NestedWindow {
    std::optional<d_::WindowAndList> inner{};

    friend bool operator==(const NestedWindow&, const NestedWindow&) = default;
};
} // namespace d_

/// `struct WindowDictAndList { windows: dict<i64, rolling_window<i64, 3>>, items: list<i64> }`.
struct WindowDictAndList {
    hglrt::dict<i64, hglrt::list<i64>> windows;
    hglrt::list<i64> items;

    friend bool operator==(const WindowDictAndList&, const WindowDictAndList&) = default;
};

namespace d_ {
/// `delta<WindowDictAndList>`.
struct WindowDictAndList {
    std::optional<hglrt::dict_delta<i64, hglrt::list<i64>, i64>> windows{};
    std::optional<hglrt::list_delta<hglrt::list<i64>>> items{};

    friend bool operator==(const WindowDictAndList&, const WindowDictAndList&) = default;
};
} // namespace d_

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

    friend bool operator==(const Box&, const Box&) = default;
};
} // namespace d_

/// `struct WindowRows { xs: list<rolling_window<i64, 3, 1>>, tag: i64 }`
/// (#2139): a list of windows, each held as its samples.
struct WindowRows {
    hglrt::list<hglrt::list<i64>> xs;
    i64 tag;

    friend bool operator==(const WindowRows&, const WindowRows&) = default;
};

namespace d_ {
/// `delta<WindowRows>`: each position of `xs` records its arrival.
struct WindowRows {
    std::optional<hglrt::list_delta<hglrt::list<hglrt::list<i64>>, i64>> xs{};
    std::optional<i64> tag{};

    friend bool operator==(const WindowRows&, const WindowRows&) = default;
};
} // namespace d_

/// `struct WindowPair { pair: tuple<list<rolling_window<i64, 3>>, i64> }`.
struct WindowPair {
    std::tuple<hglrt::list<hglrt::list<i64>>, i64> pair;

    friend bool operator==(const WindowPair&, const WindowPair&) = default;
};

namespace d_ {
/// `delta<WindowPair>`.
struct WindowPair {
    std::optional<std::tuple<std::optional<hglrt::list_delta<hglrt::list<hglrt::list<i64>>, i64>>, std::optional<i64>>>
        pair{};

    friend bool operator==(const WindowPair&, const WindowPair&) = default;
};
} // namespace d_

/// `struct AnyWindow { samples: rolling_window<any, 3> }`: a window of
/// `any`, whose arrival, an `any`, could box the held samples.
struct AnyWindow {
    hglrt::list<hglrt::any> samples;
};

namespace d_ {
/// `delta<AnyWindow>`.
struct AnyWindow {
    std::optional<hglrt::any> samples{};
};
} // namespace d_

/// `struct Chain { value: i64, tail: Chain? }` (TYPE-6): a struct that holds
/// itself through a nullable field, its payload a `recursive`.
struct Chain {
    i64 value;
    hglrt::recursive<Chain> tail;

    friend bool operator==(const Chain&, const Chain&) = default;
};

} // namespace hglrt_structs_test

namespace t = hglrt_structs_test;

template <>
struct hglrt::delta_of<t::WindowRows> {
    using type = t::d_::WindowRows;
};
template <>
struct hglrt::fields<t::WindowRows> {
    static constexpr auto members = std::tuple{&t::WindowRows::xs, &t::WindowRows::tag};
};
template <>
struct hglrt::fields<t::d_::WindowRows> {
    static constexpr auto members = std::tuple{&t::d_::WindowRows::xs, &t::d_::WindowRows::tag};
};
template <>
struct hgraph::native_bundle<t::WindowRows> {
    using schema = NominalBundle<"test.structs", "WindowRows", false, BundleParents<>, BundleArguments<>,
                                 Field<"xs", hglrt::list_value<hglrt::list_value<Int, 3>>>, Field<"tag", Int>>;
    static constexpr auto members = ::hglrt::fields<t::WindowRows>::members;
};
template <>
struct hglrt::delta_of<t::WindowPair> {
    using type = t::d_::WindowPair;
};
template <>
struct hglrt::fields<t::WindowPair> {
    static constexpr auto members = std::tuple{&t::WindowPair::pair};
};
template <>
struct hglrt::fields<t::d_::WindowPair> {
    static constexpr auto members = std::tuple{&t::d_::WindowPair::pair};
};
template <>
struct hgraph::native_bundle<t::WindowPair> {
    using schema = NominalBundle<"test.structs", "WindowPair", false, BundleParents<>, BundleArguments<>,
                                 Field<"pair", hglrt::tuple_value<hglrt::list_value<hglrt::list_value<Int, 3>>, Int>>>;
    static constexpr auto members = ::hglrt::fields<t::WindowPair>::members;
};
template <>
struct hglrt::delta_of<t::AnyWindow> {
    using type = t::d_::AnyWindow;
};
template <>
struct hglrt::fields<t::AnyWindow> {
    static constexpr auto members = std::tuple{&t::AnyWindow::samples};
};
template <>
struct hglrt::fields<t::d_::AnyWindow> {
    static constexpr auto members = std::tuple{&t::d_::AnyWindow::samples};
};
// Only what the trace's writer reads: the emitter declines a window of
// `any` (TYPE-11), so no bundle schema is written for one.
template <>
struct hgraph::native_bundle<t::AnyWindow> {
    static constexpr auto members = ::hglrt::fields<t::AnyWindow>::members;
};
template <>
struct hglrt::fields<t::Chain> {
    static constexpr auto members = std::tuple{&t::Chain::value, &t::Chain::tail};
};

template <>
struct hglrt::delta_of<t::Envelope> {
    using type = t::d_::Envelope;
};
template <>
struct hglrt::fields<t::Envelope> {
    static constexpr auto members = std::tuple{&t::Envelope::quote, &t::Envelope::size};
};
template <>
struct hglrt::fields<t::d_::Envelope> {
    static constexpr auto members = std::tuple{&t::d_::Envelope::quote, &t::d_::Envelope::size};
};

template <>
struct hglrt::delta_of<t::Quote> {
    using type = t::d_::Quote;
};
template <>
struct hglrt::delta_of<t::Book> {
    using type = t::d_::Book;
};
template <>
struct hglrt::fields<t::Quote> {
    static constexpr auto members = std::tuple{&t::Quote::bid, &t::Quote::ask};
};
template <>
struct hglrt::fields<t::d_::Quote> {
    static constexpr auto members = std::tuple{&t::d_::Quote::bid, &t::d_::Quote::ask};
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
struct std::hash<t::Quote> {
    std::size_t operator()(const t::Quote& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<t::d_::Quote> {
    std::size_t operator()(const t::d_::Quote& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct hgraph::native_bundle<t::Quote> {
    using schema = NominalBundle<"test.structs", "Quote", false, BundleParents<>, BundleArguments<>,
                                 Field<"bid", Int>, Field<"ask", Int>>;
    static constexpr auto members = ::hglrt::fields<t::Quote>::members;
};
template <>
struct hgraph::native_bundle<t::Book> {
    using schema = NominalBundle<"test.structs", "Book", false, BundleParents<>, BundleArguments<>,
                                 Field<"top", native_bundle<t::Quote>::schema>, Field<"size", Int>>;
    static constexpr auto members = ::hglrt::fields<t::Book>::members;
};
template <>
struct hgraph::native_bundle<t::Envelope> {
    using schema = NominalBundle<"test.structs", "Envelope", false, BundleParents<>, BundleArguments<>,
                                 Field<"quote", native_bundle<t::Quote>::schema>, Field<"size", Int>>;
    static constexpr auto members = ::hglrt::fields<t::Envelope>::members;
};
template <>
struct hglrt::type_named<t::Quote> {
    static constexpr std::string_view name = "test.structs::Quote";
};
template <>
struct hglrt::type_named<t::d_::Quote> {
    static constexpr std::string_view name = "delta<test.structs::Quote>";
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
struct hgraph::native_bundle<t::Box<T_>> {
    using schema = NominalBundle<"test.structs", "Box", false, BundleParents<>,
                                 BundleArguments<typename native_bundle<T_>::schema>,
                                 Field<"value", typename native_bundle<T_>::schema>, Field<"count", Int>>;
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
struct hgraph::native_bundle<t::FixedCounts> {
    using schema = NominalBundle<"test.structs", "FixedCounts", false, BundleParents<>, BundleArguments<>,
                                 Field<"counts", hglrt::list_value<Int, 2>>>;
    static constexpr auto members = ::hglrt::fields<t::FixedCounts>::members;
};

template <>
struct hglrt::delta_of<t::Tagged> {
    using type = t::d_::Tagged;
};
template <>
struct hglrt::fields<t::Tagged> {
    static constexpr auto members = std::tuple{&t::Tagged::bid, &t::Tagged::tag, &t::Tagged::label};
};
template <>
struct hglrt::fields<t::d_::Tagged> {
    static constexpr auto members = std::tuple{&t::d_::Tagged::bid, &t::d_::Tagged::tag, &t::d_::Tagged::label};
};
template <>
struct hgraph::native_bundle<t::Tagged> {
    using schema = NominalBundle<"test.structs", "Tagged", false, BundleParents<>, BundleArguments<>,
                                 Field<"bid", Int>, Field<"tag", Optional<Int>>, Field<"label", Optional<Str>>>;
    static constexpr auto members = ::hglrt::fields<t::Tagged>::members;
};

template <>
struct hglrt::delta_of<t::NestedTagged> {
    using type = t::d_::NestedTagged;
};
template <>
struct hglrt::fields<t::NestedTagged> {
    static constexpr auto members =
        std::tuple{&t::NestedTagged::id, &t::NestedTagged::inner, &t::NestedTagged::note};
};
template <>
struct hglrt::fields<t::d_::NestedTagged> {
    static constexpr auto members =
        std::tuple{&t::d_::NestedTagged::id, &t::d_::NestedTagged::inner, &t::d_::NestedTagged::note};
};
template <>
struct hgraph::native_bundle<t::NestedTagged> {
    using schema = NominalBundle<"test.structs", "NestedTagged", false, BundleParents<>, BundleArguments<>,
                                 Field<"id", Int>, Field<"inner", native_bundle<t::Tagged>::schema>,
                                 Field<"note", Optional<Str>>>;
    static constexpr auto members = ::hglrt::fields<t::NestedTagged>::members;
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
template <>
struct hglrt::delta_of<t::WindowBox> {
    using type = t::d_::WindowBox;
};
template <>
struct hglrt::fields<t::WindowBox> {
    static constexpr auto members = std::tuple{&t::WindowBox::price};
};
template <>
struct hglrt::fields<t::d_::WindowBox> {
    static constexpr auto members = std::tuple{&t::d_::WindowBox::price};
};
template <>
struct hgraph::native_bundle<t::WindowBox> {
    using schema = NominalBundle<"test.structs", "WindowBox", false, BundleParents<>, BundleArguments<>,
                                 Field<"price", hglrt::list_value<Int>>>;
    static constexpr auto members = ::hglrt::fields<t::WindowBox>::members;
};
template <>
struct hglrt::delta_of<t::WindowAndList> {
    using type = t::d_::WindowAndList;
};
template <>
struct hglrt::fields<t::WindowAndList> {
    static constexpr auto members = std::tuple{&t::WindowAndList::items, &t::WindowAndList::price};
};
template <>
struct hglrt::fields<t::d_::WindowAndList> {
    static constexpr auto members = std::tuple{&t::d_::WindowAndList::items, &t::d_::WindowAndList::price};
};
template <>
struct hgraph::native_bundle<t::WindowAndList> {
    using schema =
        NominalBundle<"test.structs", "WindowAndList", false, BundleParents<>, BundleArguments<>,
                      Field<"items", hglrt::list_value<Int>>, Field<"price", hglrt::list_value<Int>>>;
    static constexpr auto members = ::hglrt::fields<t::WindowAndList>::members;
};
template <>
struct hglrt::delta_of<t::NestedWindow> {
    using type = t::d_::NestedWindow;
};
template <>
struct hglrt::fields<t::NestedWindow> {
    static constexpr auto members = std::tuple{&t::NestedWindow::inner};
};
template <>
struct hglrt::fields<t::d_::NestedWindow> {
    static constexpr auto members = std::tuple{&t::d_::NestedWindow::inner};
};
template <>
struct hgraph::native_bundle<t::NestedWindow> {
    using schema = NominalBundle<"test.structs", "NestedWindow", false, BundleParents<>, BundleArguments<>,
                                 Field<"inner", native_bundle<t::WindowAndList>::schema>>;
    static constexpr auto members = ::hglrt::fields<t::NestedWindow>::members;
};
template <>
struct hglrt::delta_of<t::WindowDictAndList> {
    using type = t::d_::WindowDictAndList;
};
template <>
struct hglrt::fields<t::WindowDictAndList> {
    static constexpr auto members = std::tuple{&t::WindowDictAndList::windows, &t::WindowDictAndList::items};
};
template <>
struct hglrt::fields<t::d_::WindowDictAndList> {
    static constexpr auto members =
        std::tuple{&t::d_::WindowDictAndList::windows, &t::d_::WindowDictAndList::items};
};
template <>
struct hgraph::native_bundle<t::WindowDictAndList> {
    using schema = NominalBundle<"test.structs", "WindowDictAndList", false, BundleParents<>,
                                 BundleArguments<>, Field<"windows", Map<Int, hglrt::list_value<Int>>>,
                                 Field<"items", hglrt::list_value<Int>>>;
    static constexpr auto members = ::hglrt::fields<t::WindowDictAndList>::members;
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
        const i64 at = hglrt::checked_value(price);
        switch (hglrt::checked_value(which)) {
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
            whole = hglrt::whole_value(quote);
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

/// A reader of a quote read whole.
struct ReadQuote {
    static constexpr auto name = "test::read_quote";

    static void eval(hgraph::In<"quote", QuoteTS> quote) { (void)hglrt::whole_value(quote); }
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
        bid_ticks.emplace_back(now, hglrt::checked_value(value));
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
        out.set(t::Quote{hglrt::checked_value(bid), hglrt::checked_value(ask)});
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

/// `fn make_book(size: i64) -> Book`: the whole book, then its size alone.
struct MakeBook {
    static constexpr auto name = "test::make_book";

    static void eval(hgraph::In<"size", hgraph::TS<i64>> size, hgraph::Out<BookTS> out) {
        const i64 at = hglrt::checked_value(size);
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
        books_seen.emplace_back(hglrt::fn_delta_value(book), hglrt::whole_value(book));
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
          hglrt::delta_t<Nested>{t::d_::Quote{1, 2}, std::tuple<std::optional<i64>, std::optional<i64>>{3, 4}});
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

/// `fn make_box(count: i64) -> Box<atomic<Quote>>`: the whole box, then its
/// quote alone, then its count alone.
struct MakeBox {
    static constexpr auto name = "test::make_box";

    static void eval(hgraph::In<"count", hgraph::TS<i64>> count, hgraph::Out<HeldBoxTS> out) {
        const i64 at = hglrt::checked_value(count);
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
                                                .count = hglrt::checked_value(count)});
    }
};

std::vector<std::pair<HeldBoxDelta, HeldBox>> boxes_seen;
std::vector<t::d_::Box<t::Quote>> plain_boxes_seen;

struct WatchBox {
    static constexpr auto name = "test::watch_box";

    static void eval(hgraph::In<"box", HeldBoxTS> box) {
        boxes_seen.emplace_back(hglrt::fn_delta_value(box), hglrt::whole_value(box));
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
        const i64 at = hglrt::checked_value(value);
        if (hglrt::checked_value(first) == 1) {
            hglrt::publish(out, std::tuple<std::optional<i64>, std::optional<i64>>{at, std::nullopt});
        } else {
            hglrt::publish(out, std::tuple<std::optional<i64>, std::optional<i64>>{std::nullopt, at});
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

std::vector<std::optional<i64>> nullables_seen;

/// `fn maybe(command: i64) -> i64? { when { if command == 0 { return null }
/// return command } }`.
struct Maybe {
    static constexpr auto name = "test::maybe";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command,
                     hgraph::Out<hgraph::TS<hgraph::Optional<i64>>> out) {
        const i64 at = hglrt::checked_value(command);
        hglrt::publish_nullable(out, at == 0 ? std::optional<i64>{} : std::optional<i64>{at});
    }
};

struct WatchMaybe {
    static constexpr auto name = "test::watch_maybe";

    static void eval(hgraph::In<"maybe", hgraph::TS<hgraph::Optional<i64>>> maybe) {
        nullables_seen.push_back(hglrt::nullable_value(maybe));
        if (nullables_seen.back().has_value()) {
            CHECK(hglrt::nullable_payload(maybe) == *nullables_seen.back());
        }
    }
};

TEST_CASE("a nullable's published null is a value, read as an optional that holds nothing (TYPE-15)") {
    nullables_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WatchMaybe>(wiring, hgraph::wire<Maybe>(wiring, replayed(wiring, Dense<i64>{0, 7, 0})));
    });
    CHECK(nullables_seen == std::vector<std::optional<i64>>{std::nullopt, 7, std::nullopt});
    CHECK(hglrt::type_name<std::optional<i64>>() == "i64?");
    CHECK(hglrt::type_name<t::d_::Quote>() == "delta<test.structs::Quote>");
}

TEST_CASE("a nullable tuple's delta updates the positions it holds, and a made tuple's position is a copy "
          "(TYPE-14, TYPE-16, #1777)") {
    using Inner = std::tuple<i64, bool>;
    using Pair = std::tuple<i64, Inner>;
    Pair held{1, Inner{2, true}};
    // A position the delta leaves null stays as it was, a nested tuple's
    // among them.
    hglrt::detail::apply_whole_delta(
        held, hglrt::delta_t<Pair>{std::nullopt, hglrt::delta_t<Inner>{std::nullopt, false}});
    CHECK(held == Pair{1, Inner{2, false}});
    hglrt::detail::apply_whole_delta(held, hglrt::delta_t<Pair>{7, std::nullopt});
    CHECK(held == Pair{7, Inner{2, false}});

    // A held tuple's position is the position itself; a made one's, a copy
    // that a reference can hold past the tuple.
    static_assert(std::is_same_v<decltype(hglrt::tuple_position<0>(held)), i64&>);
    static_assert(std::is_same_v<decltype(hglrt::tuple_position<1>(std::as_const(held))), const Inner&>);
    static_assert(std::is_same_v<decltype(hglrt::tuple_position<1>(Pair{})), Inner>);
    CHECK(&hglrt::tuple_position<0>(held) == &std::get<0>(held));
    const Inner& kept = hglrt::tuple_position<1>(Pair{3, Inner{4, true}});
    CHECK(kept == Inner{4, true});

    // TYPE-16: a nullable tuple's delta is published only where it gives
    // every position, the whole value, or none, no tick (#1777 review).
    using hglrt::detail::delta_extent;
    using hglrt::detail::extent_of;
    CHECK(extent_of<Pair>(hglrt::delta_t<Pair>{1, hglrt::delta_t<Inner>{2, false}}) == delta_extent::whole);
    CHECK(extent_of<Pair>(hglrt::delta_t<Pair>{std::nullopt, std::nullopt}) == delta_extent::none);
    const hglrt::delta_t<Inner> unchanged{std::nullopt, std::nullopt};
    CHECK(extent_of<Pair>(hglrt::delta_t<Pair>{std::nullopt, unchanged}) == delta_extent::none);
    CHECK(extent_of<Pair>(hglrt::delta_t<Pair>{5, std::nullopt}) == delta_extent::part);
    CHECK(extent_of<Pair>(hglrt::delta_t<Pair>{1, hglrt::delta_t<Inner>{std::nullopt, false}}) ==
          delta_extent::part);
    // A nullable position set to null is a whole change of it.
    using Maybe = std::tuple<std::optional<i64>, i64>;
    CHECK(extent_of<Maybe>(hglrt::delta_t<Maybe>{hglrt::delta_t<std::optional<i64>>{}, 3}) ==
          delta_extent::whole);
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

using NullableTaggedTS = hgraph::TS<hgraph::Optional<t::Tagged>>;
using NullableNestedTS = hgraph::TS<hgraph::Optional<t::NestedTagged>>;
using NullableEnvelopeTS = hgraph::TS<hgraph::Optional<t::Envelope>>;

/// Publishes whole values, partial optional-field deltas (including null resets)
/// and published nulls to `TS<Optional<Tagged>>` (TYPE-14, TYPE-15, TYPE-16).
struct DriveNullableTagged {
    static constexpr auto name = "test::drive_nullable_tagged";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NullableTaggedTS> out) {
        switch (hglrt::checked_value(step)) {
        case 1:
            hglrt::publish_nullable(out, t::Tagged{10, 42, hglrt::str{"hi"}});
            break;
        case 2:
            // Reset `tag` to null while keeping `bid` and `label`.
            hglrt::publish_nullable(
                out, t::d_::Tagged{.bid = std::nullopt, .tag = hglrt::nullable_delta<i64, i64>{}, .label = std::nullopt});
            break;
        case 3:
            // Set `label` to a new value while keeping `bid` and null `tag`.
            hglrt::publish_nullable(
                out, t::d_::Tagged{.bid = std::nullopt,
                                   .tag = std::nullopt,
                                   .label = hglrt::nullable_delta<hglrt::str, hglrt::str>{hglrt::str{"bye"}}});
            break;
        case 4:
            // Publish null for the nullable struct itself.
            hglrt::publish_nullable(out, hglrt::delta_t<std::optional<t::Tagged>>{});
            break;
        case 5:
            // Whole struct with null optional fields.
            hglrt::publish_nullable(out, t::Tagged{20, std::nullopt, std::nullopt});
            break;
        default:
            // Set `tag` from null to a present value.
            hglrt::publish_nullable(
                out, t::d_::Tagged{.bid = std::nullopt, .tag = hglrt::nullable_delta<i64, i64>{7}, .label = std::nullopt});
            break;
        }
    }
};

std::vector<std::pair<std::optional<t::Tagged>, hglrt::delta_t<std::optional<t::Tagged>>>> nullable_tagged_seen;

struct WatchNullableTagged {
    static constexpr auto name = "test::watch_nullable_tagged";

    static void eval(hgraph::In<"value", NullableTaggedTS> value) {
        const auto held = hglrt::nullable_value(value);
        if (held.has_value()) {
            CHECK(hglrt::nullable_payload(value) == *held);
        }
        nullable_tagged_seen.emplace_back(held, hglrt::fn_delta_value(value));
    }
};

TEST_CASE("a nullable struct with optional fields publishes whole, null and partial deltas (TYPE-14, TYPE-15, TYPE-16)") {
    nullable_tagged_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WatchNullableTagged>(
            wiring, hgraph::wire<DriveNullableTagged>(wiring, replayed(wiring, Dense<i64>{1, 2, 3, 4, 5, 6})));
    });
    const std::vector<std::optional<t::Tagged>> expected = {
        t::Tagged{10, 42, hglrt::str{"hi"}},
        t::Tagged{10, std::nullopt, hglrt::str{"hi"}},
        t::Tagged{10, std::nullopt, hglrt::str{"bye"}},
        std::nullopt,
        t::Tagged{20, std::nullopt, std::nullopt},
        t::Tagged{20, 7, std::nullopt},
    };
    const std::vector<hglrt::delta_t<std::optional<t::Tagged>>> expected_deltas = {
        hglrt::delta_t<std::optional<t::Tagged>>{t::d_::Tagged{
            .bid = 10,
            .tag = hglrt::nullable_delta<i64, i64>{42},
            .label = hglrt::nullable_delta<hglrt::str, hglrt::str>{hglrt::str{"hi"}},
        }},
        hglrt::delta_t<std::optional<t::Tagged>>{t::d_::Tagged{
            .bid = 10,
            .tag = hglrt::nullable_delta<i64, i64>{},
            .label = hglrt::nullable_delta<hglrt::str, hglrt::str>{hglrt::str{"hi"}},
        }},
        hglrt::delta_t<std::optional<t::Tagged>>{t::d_::Tagged{
            .bid = 10,
            .tag = hglrt::nullable_delta<i64, i64>{},
            .label = hglrt::nullable_delta<hglrt::str, hglrt::str>{hglrt::str{"bye"}},
        }},
        hglrt::delta_t<std::optional<t::Tagged>>{},
        hglrt::delta_t<std::optional<t::Tagged>>{t::d_::Tagged{
            .bid = 20,
            .tag = hglrt::nullable_delta<i64, i64>{},
            .label = hglrt::nullable_delta<hglrt::str, hglrt::str>{},
        }},
        hglrt::delta_t<std::optional<t::Tagged>>{t::d_::Tagged{
            .bid = 20,
            .tag = hglrt::nullable_delta<i64, i64>{7},
            .label = hglrt::nullable_delta<hglrt::str, hglrt::str>{},
        }},
    };
    REQUIRE(nullable_tagged_seen.size() == expected.size());
    for (std::size_t i = 0; i < expected.size(); ++i) {
        CHECK(nullable_tagged_seen[i].first == expected[i]);
        CHECK(nullable_tagged_seen[i].second == expected_deltas[i]);
    }
    // Directly assert the null-reset tick's delta shape: outer `tag` property
    // is engaged and carries an empty `nullable_delta` (explicit published null).
    REQUIRE(nullable_tagged_seen[1].second.value.has_value());
    CHECK(nullable_tagged_seen[1].second.value->bid == 10);
    REQUIRE(nullable_tagged_seen[1].second.value->tag.has_value());
    CHECK_FALSE(nullable_tagged_seen[1].second.value->tag->value.has_value());
    REQUIRE(nullable_tagged_seen[1].second.value->label.has_value());
    CHECK(nullable_tagged_seen[1].second.value->label->value == hglrt::str{"hi"});
    CHECK_FALSE(nullable_tagged_seen[3].second.value.has_value());
}

/// Publishes whole values, nested partial deltas and nulls to `TS<Optional<NestedTagged>>`.
struct DriveNullableNested {
    static constexpr auto name = "test::drive_nullable_nested";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NullableNestedTS> out) {
        switch (hglrt::checked_value(step)) {
        case 1:
            hglrt::publish_nullable(
                out, t::NestedTagged{1, t::Tagged{10, 42, hglrt::str{"a"}}, hglrt::str{"outer"}});
            break;
        case 2:
            // Nested partial delta: update `inner.bid` and reset `inner.tag` to null,
            // preserving `id`, `inner.label` and `note`.
            hglrt::publish_nullable(
                out, t::d_::NestedTagged{
                         .id = std::nullopt,
                         .inner = t::d_::Tagged{.bid = 11, .tag = hglrt::nullable_delta<i64, i64>{}, .label = std::nullopt},
                         .note = std::nullopt});
            break;
        case 3:
            // Reset outer optional `note` to null and update `inner.label`.
            hglrt::publish_nullable(
                out, t::d_::NestedTagged{
                         .id = std::nullopt,
                         .inner = t::d_::Tagged{.bid = std::nullopt,
                                                .tag = std::nullopt,
                                                .label = hglrt::nullable_delta<hglrt::str, hglrt::str>{hglrt::str{"b"}}},
                         .note = hglrt::nullable_delta<hglrt::str, hglrt::str>{}});
            break;
        case 4:
            hglrt::publish_nullable(out, std::optional<t::NestedTagged>{std::nullopt});
            break;
        default:
            hglrt::publish_nullable(
                out, t::NestedTagged{2, t::Tagged{20, std::nullopt, std::nullopt}, std::nullopt});
            break;
        }
    }
};

std::vector<std::pair<std::optional<t::NestedTagged>, hglrt::delta_t<std::optional<t::NestedTagged>>>>
    nullable_nested_seen;

struct WatchNullableNested {
    static constexpr auto name = "test::watch_nullable_nested";

    static void eval(hgraph::In<"value", NullableNestedTS> value) {
        nullable_nested_seen.emplace_back(hglrt::nullable_value(value), hglrt::fn_delta_value(value));
    }
};

/// Publishes whole values, atomic-field deltas and nulls to `TS<Optional<Envelope>>`.
struct DriveNullableEnvelope {
    static constexpr auto name = "test::drive_nullable_envelope";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NullableEnvelopeTS> out) {
        switch (hglrt::checked_value(step)) {
        case 1:
            hglrt::publish_nullable(out, t::Envelope{t::Quote{1, 2}, 5});
            break;
        case 2:
            hglrt::publish_nullable(out, t::d_::Envelope{.quote = t::Quote{9, 10}, .size = std::nullopt});
            break;
        case 3:
            hglrt::publish_nullable(out, std::optional<t::Envelope>{std::nullopt});
            break;
        default:
            hglrt::publish_nullable(out, t::Envelope{t::Quote{3, 4}, 6});
            break;
        }
    }
};

std::vector<std::pair<std::optional<t::Envelope>, hglrt::delta_t<std::optional<t::Envelope>>>>
    nullable_envelope_seen;

struct WatchNullableEnvelope {
    static constexpr auto name = "test::watch_nullable_envelope";

    static void eval(hgraph::In<"value", NullableEnvelopeTS> value) {
        nullable_envelope_seen.emplace_back(hglrt::nullable_value(value), hglrt::fn_delta_value(value));
    }
};

TEST_CASE("a nullable struct with nested or atomic struct fields publishes whole, null and partial deltas (TYPE-14, TYPE-15, TYPE-16)") {
    nullable_nested_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WatchNullableNested>(
            wiring, hgraph::wire<DriveNullableNested>(wiring, replayed(wiring, Dense<i64>{1, 2, 3, 4, 5})));
    });
    const std::vector<std::optional<t::NestedTagged>> expected_nested = {
        t::NestedTagged{1, t::Tagged{10, 42, hglrt::str{"a"}}, hglrt::str{"outer"}},
        t::NestedTagged{1, t::Tagged{11, std::nullopt, hglrt::str{"a"}}, hglrt::str{"outer"}},
        t::NestedTagged{1, t::Tagged{11, std::nullopt, hglrt::str{"b"}}, std::nullopt},
        std::nullopt,
        t::NestedTagged{2, t::Tagged{20, std::nullopt, std::nullopt}, std::nullopt},
    };
    REQUIRE(nullable_nested_seen.size() == expected_nested.size());
    for (std::size_t i = 0; i < expected_nested.size(); ++i) {
        CHECK(nullable_nested_seen[i].first == expected_nested[i]);
    }
    // Directly assert one fully populated nested delta (tick 1: partial inner
    // update with inner `tag` reset to null while outer fields stay intact).
    const auto& nested_delta = nullable_nested_seen[1].second;
    REQUIRE(nested_delta.value.has_value());
    CHECK(nested_delta.value->id == 1);
    REQUIRE(nested_delta.value->inner.has_value());
    CHECK(nested_delta.value->inner->bid == 11);
    REQUIRE(nested_delta.value->inner->tag.has_value());
    CHECK_FALSE(nested_delta.value->inner->tag->value.has_value());
    REQUIRE(nested_delta.value->inner->label.has_value());
    CHECK(nested_delta.value->inner->label->value == hglrt::str{"a"});
    REQUIRE(nested_delta.value->note.has_value());
    CHECK(nested_delta.value->note->value == hglrt::str{"outer"});
    CHECK_FALSE(nullable_nested_seen[3].second.value.has_value());

    nullable_envelope_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WatchNullableEnvelope>(
            wiring, hgraph::wire<DriveNullableEnvelope>(wiring, replayed(wiring, Dense<i64>{1, 2, 3, 4})));
    });
    const std::vector<std::optional<t::Envelope>> expected_envelope = {
        t::Envelope{t::Quote{1, 2}, 5},
        t::Envelope{t::Quote{9, 10}, 5},
        std::nullopt,
        t::Envelope{t::Quote{3, 4}, 6},
    };
    REQUIRE(nullable_envelope_seen.size() == expected_envelope.size());
    for (std::size_t i = 0; i < expected_envelope.size(); ++i) {
        CHECK(nullable_envelope_seen[i].first == expected_envelope[i]);
    }
    // Directly assert the whole atomic field payload in the recorded delta.
    const auto& envelope_delta = nullable_envelope_seen[1].second;
    REQUIRE(envelope_delta.value.has_value());
    CHECK(envelope_delta.value->quote == t::Quote{9, 10});
    CHECK(envelope_delta.value->size == 5);
    CHECK_FALSE(nullable_envelope_seen[2].second.value.has_value());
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
    hglrt::publish_as_form(out, delta, std::source_location::current());
}

TEST_CASE("a struct with a window field replays arrivals and preserves sibling list deltas (TST-5, TST-9, "
          "TYPE-11, TYPE-16)") {
    using hglrt::testing::Cell;
    using hglrt::testing::Recorded;
    using hglrt::testing::Timed;
    using hglrt::testing::Whole;
    using ListDelta = hglrt::list_delta<hglrt::list<i64>>;
    using DictWinDelta = hglrt::dict_delta<i64, hglrt::list<i64>, i64>;

    const Dense<t::WindowBox> dense_box{Cell<t::WindowBox>{t::d_::WindowBox{1}},
                                        Cell<t::WindowBox>{t::d_::WindowBox{2}}};
    const Recorded<t::d_::WindowBox> expected_box{{start, t::d_::WindowBox{1}},
                                                  {start + 1us, t::d_::WindowBox{2}}};
    CHECK(hglrt::testing::replay_items(dense_box, start) == expected_box);
    CHECK(hglrt::testing::publications(dense_box) == expected_box);

    const Timed<t::WindowBox> timed_box{
        {{0s, Cell<t::WindowBox>{t::d_::WindowBox{1}}}, {2us, Cell<t::WindowBox>{t::d_::WindowBox{2}}}}};
    CHECK(hglrt::testing::replay_items(timed_box, start) ==
          Recorded<t::d_::WindowBox>{{start, t::d_::WindowBox{1}}, {start + 2us, t::d_::WindowBox{2}}});

    const t::d_::WindowAndList step0{ListDelta{.updated = {{0, 10}}, .size_modified = 1}, 1};
    const t::d_::WindowAndList step1{ListDelta{.updated = {{1, 20}}, .size_modified = 2}, 2};
    const t::d_::WindowAndList step2{ListDelta{.removed = {1}, .size_modified = 1}, std::nullopt};
    const t::d_::WindowAndList step3{std::nullopt, 3};
    const Dense<t::WindowAndList> dense_both{Cell<t::WindowAndList>{step0}, Cell<t::WindowAndList>{step1},
                                             Cell<t::WindowAndList>{step2}, Cell<t::WindowAndList>{step3}};
    const Recorded<t::d_::WindowAndList> expected_both{
        {start, step0}, {start + 1us, step1}, {start + 2us, step2}, {start + 3us, step3}};
    CHECK(hglrt::testing::replay_items(dense_both, start) == expected_both);
    CHECK(hglrt::testing::publications(dense_both) == expected_both);

    const Timed<t::WindowAndList> timed_both{
        {{0s, Cell<t::WindowAndList>{step0}}, {2us, Cell<t::WindowAndList>{step3}}}};
    CHECK(hglrt::testing::replay_items(timed_both, start) ==
          Recorded<t::d_::WindowAndList>{{start, step0}, {start + 2us, step3}});

    const Dense<t::NestedWindow> nested{Cell<t::NestedWindow>{t::d_::NestedWindow{step0}},
                                        Cell<t::NestedWindow>{t::d_::NestedWindow{step2}}};
    CHECK(hglrt::testing::replay_items(nested, start) ==
          Recorded<t::d_::NestedWindow>{{start, t::d_::NestedWindow{step0}},
                                        {start + 1us, t::d_::NestedWindow{step2}}});

    const t::d_::WindowDictAndList dict_step{DictWinDelta{{{1, 7}}, {}},
                                             ListDelta{.updated = {{0, 10}}, .size_modified = 1}};
    const Dense<t::WindowDictAndList> dict_and_list{Cell<t::WindowDictAndList>{dict_step}};
    CHECK(hglrt::testing::replay_items(dict_and_list, start) ==
          Recorded<t::d_::WindowDictAndList>{{start, dict_step}});

    // A whole cell cannot derive a single arrival from a window's held
    // samples: the analyser refuses them written whole (EXPR-5), so the
    // generated code that gives one is at fault.
    CHECK_THROWS_AS((void)hglrt::testing::replay_items(
                        Dense<t::WindowBox>{Cell<t::WindowBox>{Whole<t::WindowBox>{t::WindowBox{{1, 2}}}}}, start),
                    std::logic_error);
    CHECK_THROWS_AS((void)hglrt::testing::replay_items(
                        Dense<t::WindowAndList>{
                            Cell<t::WindowAndList>{Whole<t::WindowAndList>{t::WindowAndList{{10}, {1, 2}}}}},
                        start),
                    std::logic_error);
}

TEST_CASE("a whole struct cell keeps each window field's state from earlier cells (#2139, TST-5, TST-9, TST-16, "
          "TIME-7, TYPE-11, TYPE-16)") {
    using hglrt::testing::Cell;
    using hglrt::testing::Recorded;
    using hglrt::testing::Timed;
    using hglrt::testing::Whole;
    using Rows = hglrt::list_delta<hglrt::list<hglrt::list<i64>>, i64>;
    using Keyed = hglrt::dict_delta<i64, hglrt::list<i64>, i64>;
    using D = t::d_::WindowRows;

    // An arrival at a new position, then the struct whole with `xs: []`:
    // the position is removed, the size is 0 and the tag is 3.
    const D arrived{Rows{.updated = {{0, 7}}, .size_modified = 1}, 1};
    const D emptied{Rows{.removed = {0}, .size_modified = 0}, 3};
    const Dense<t::WindowRows> dense{Cell<t::WindowRows>{arrived},
                                     Cell<t::WindowRows>{Whole<t::WindowRows>{t::WindowRows{{}, 3}}}};
    const Recorded<D> expected{{start, arrived}, {start + 1us, emptied}};
    CHECK(hglrt::testing::replay_items(dense, start) == expected);
    CHECK(hglrt::testing::publications(dense) == expected);
    const Timed<t::WindowRows> timed{
        {{0s, Cell<t::WindowRows>{arrived}}, {2us, Cell<t::WindowRows>{Whole<t::WindowRows>{t::WindowRows{{}, 3}}}}}};
    CHECK(hglrt::testing::replay_items(timed, start) == Recorded<D>{{start, arrived}, {start + 2us, emptied}});
    CHECK(hglrt::testing::publications(timed) == Recorded<D>{{start, arrived}, {start + 2us, emptied}});
    // A first whole `[]` changes no position; a delta's shrink is followed.
    CHECK(hglrt::testing::replay_items(
              Dense<t::WindowRows>{Cell<t::WindowRows>{Whole<t::WindowRows>{t::WindowRows{{}, 1}}}}, start) ==
          Recorded<D>{{start, D{Rows{}, 1}}});
    const D shrunk{Rows{.removed = {0}, .size_modified = 0}, std::nullopt};
    CHECK(std::get<1>(hglrt::testing::replay_items(
              Dense<t::WindowRows>{Cell<t::WindowRows>{arrived}, Cell<t::WindowRows>{shrunk},
                                   Cell<t::WindowRows>{Whole<t::WindowRows>{t::WindowRows{{}, 4}}}},
              start)[2]) == D{Rows{}, 4});

    // A tuple field: its list of windows `[]` beside a value.
    using P = t::d_::WindowPair;
    using PairDelta = std::tuple<std::optional<Rows>, std::optional<i64>>;
    const P pair_arrived{PairDelta{Rows{.updated = {{0, 7}}, .size_modified = 1}, std::nullopt}};
    CHECK(hglrt::testing::replay_items(
              Dense<t::WindowPair>{Cell<t::WindowPair>{pair_arrived},
                                   Cell<t::WindowPair>{Whole<t::WindowPair>{t::WindowPair{std::tuple{hglrt::list<hglrt::list<i64>>{}, i64{3}}}}}},
              start) == Recorded<P>{{start, pair_arrived},
                                    {start + 1us, P{PairDelta{Rows{.removed = {0}, .size_modified = 0}, 3}}}});

    // A dictionary field of windows written `{:}` removes each key held.
    using W = t::d_::WindowDictAndList;
    const W keyed{Keyed{{{1, 7}}, {}}, std::nullopt};
    CHECK(hglrt::testing::replay_items(
              Dense<t::WindowDictAndList>{
                  Cell<t::WindowDictAndList>{keyed},
                  Cell<t::WindowDictAndList>{Whole<t::WindowDictAndList>{t::WindowDictAndList{{}, {10}}}}},
              start) ==
          Recorded<W>{{start, keyed},
                      {start + 1us, W{Keyed{{}, {1}}, hglrt::list_delta<hglrt::list<i64>>{
                                                          .updated = {{0, 10}}, .size_modified = 1}}}});

    // Each nested struct keeps its own state: a list's position, a tuple's
    // position and a dictionary's entry (keyed.h).
    using Listed = hglrt::list<t::WindowRows>;
    using ListedDelta = hglrt::delta_t<Listed>;
    CHECK(hglrt::testing::replay_items(
              Dense<Listed>{Cell<Listed>{ListedDelta{.updated = {{0, arrived}}, .size_modified = 1}},
                            Cell<Listed>{Whole<Listed>{Listed{t::WindowRows{{}, 3}}}}},
              start) == Recorded<ListedDelta>{{start, ListedDelta{.updated = {{0, arrived}}, .size_modified = 1}},
                                              {start + 1us, ListedDelta{.updated = {{0, emptied}}}}});
    using Paired = std::tuple<t::WindowRows, i64>;
    using PairedDelta = hglrt::delta_t<Paired>;
    CHECK(hglrt::testing::replay_items(Dense<Paired>{Cell<Paired>{PairedDelta{arrived, std::nullopt}},
                                                     Cell<Paired>{Whole<Paired>{Paired{t::WindowRows{{}, 3}, 5}}}},
                                       start) ==
          Recorded<PairedDelta>{{start, PairedDelta{arrived, std::nullopt}}, {start + 1us, PairedDelta{emptied, 5}}});
    using ByKey = hglrt::dict<i64, t::WindowRows>;
    using ByKeyDelta = hglrt::delta_t<ByKey>;
    ByKey by_key;
    by_key.insert_or_assign(1, t::WindowRows{{}, 3});
    ByKeyDelta first_key;
    first_key.updated.insert_or_assign(1, arrived);
    ByKeyDelta emptied_key;
    emptied_key.updated.insert_or_assign(1, emptied);
    CHECK(hglrt::testing::replay_items(Dense<ByKey>{Cell<ByKey>{first_key}, Cell<ByKey>{Whole<ByKey>{by_key}}},
                                       start) == Recorded<ByKeyDelta>{{start, first_key}, {start + 1us, emptied_key}});

    // A window of `any` given whole, empty or not, names no arrival
    // either, though an `any` could box its samples (TYPE-11).
    using AnyCell = Cell<t::AnyWindow>;
    for (const auto& samples : {hglrt::list<hglrt::any>{}, hglrt::list<hglrt::any>{hglrt::any{i64{7}}}}) {
        const Dense<t::AnyWindow> whole_any{AnyCell{Whole<t::AnyWindow>{t::AnyWindow{samples}}}};
        CHECK_THROWS_AS((void)hglrt::testing::replay_items(whole_any, start), std::logic_error);
        CHECK_THROWS_AS((void)hglrt::testing::publications(whole_any), std::logic_error);
    }
    // An atomic list is its own delta and publishes whole, at a position
    // of a list too (TYPE-9, TYPE-16): `list<atomic<list<i64>>>`.
    using Atoms = hglrt::list<hglrt::list<i64>>;
    using AtomsDelta = hglrt::list_delta<Atoms, hglrt::list<i64>>;
    const Dense<Atoms, AtomsDelta> atoms{Whole<Atoms>{Atoms{{4, 5}}}, Whole<Atoms>{Atoms{{}}}};
    const Recorded<AtomsDelta> atoms_published{
        {start, AtomsDelta{.updated = {{0, {4, 5}}}, .size_modified = 1}},
        {start + 1us, AtomsDelta{.updated = {{0, {}}}}}};
    CHECK(hglrt::testing::replay_items(atoms, start) == atoms_published);
    CHECK(hglrt::testing::publications(atoms) == atoms_published);
    // A whole struct whose window list holds samples has no arrival.
    CHECK_THROWS_AS((void)hglrt::testing::replay_items(
                        Dense<t::WindowRows>{Cell<t::WindowRows>{Whole<t::WindowRows>{t::WindowRows{{{1}}, 3}}}},
                        start),
                    std::logic_error);
}

TEST_CASE("a recursive nullable written whole beside a window collection is no window (TYPE-6, TYPE-16, "
          "TST-16)") {
    using hglrt::testing::Cell;
    using hglrt::testing::Recorded;
    using hglrt::testing::Whole;
    // `tuple<Chain?, list<rolling_window<i64, 3>>>`: the nullable's delta is
    // `nullable_delta<Chain, Chain>`, which `recursive<Chain>` is not
    // constructible into, and which is no window's arrival.
    using Rows = hglrt::list_delta<hglrt::list<hglrt::list<i64>>, i64>;
    using Held = std::tuple<hglrt::recursive<t::Chain>, hglrt::list<hglrt::list<i64>>>;
    using Change = std::tuple<std::optional<hglrt::nullable_delta<t::Chain, t::Chain>>, std::optional<Rows>>;
    static_assert(!std::is_same_v<Change, hglrt::delta_t<Held>>);
    const t::Chain two{1, t::Chain{2, std::nullopt}};
    CHECK(hglrt::testing::replay_items(
              Dense<Held, Change>{Whole<Held>{Held{two, {}}}, Whole<Held>{Held{std::nullopt, {}}}}, start) ==
          Recorded<Change>{{start, Change{hglrt::nullable_delta<t::Chain, t::Chain>{two}, Rows{}}},
                           {start + 1us, Change{hglrt::nullable_delta<t::Chain, t::Chain>{}, Rows{}}}});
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
    CHECK(GivenPair::of(none, PairDelta{std::nullopt, 2}));
    // A nullable tuple is null, or a tuple with a position given.
    using GivenNullable = hglrt::gives_value<hgraph::TS<hgraph::Optional<std::tuple<i64, i64>>>>;
    CHECK(GivenNullable::of(none, std::optional<std::tuple<i64, i64>>{}));
    CHECK_FALSE(GivenNullable::of(none, PairDelta{}));
    CHECK(GivenNullable::of(none, PairDelta{1, std::nullopt}));
    // So is a nullable struct, whose delta may be wrapped (TYPE-16g).
    using GivenOptional = hglrt::gives_value<hgraph::TS<hgraph::Optional<t::Quote>>>;
    using OptionalDelta = hglrt::delta_t<std::optional<t::Quote>>;
    CHECK(GivenOptional::of(none, OptionalDelta{}));
    CHECK_FALSE(GivenOptional::of(none, t::d_::Quote{}));
    CHECK_FALSE(GivenOptional::of(none, OptionalDelta{t::d_::Quote{}}));
    CHECK(GivenOptional::of(none, OptionalDelta{t::d_::Quote{{}, 2}}));
}

} // namespace
