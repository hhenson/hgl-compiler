// Unit tests of the temporal forms of a nullable scalar, tuple and struct (structs.h,
// nullables.h): published whole, as a null and by a delta, on nodes written by hand as
// the compiler writes them, in simulation.
#include "structs_quote.h"

#include <chrono>
#include <cstddef>
#include <exception>
#include <optional>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt_structs_test {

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
    hglrt::set<hglrt::str> removed_{};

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
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const NestedTagged&, const NestedTagged&) = default;
};

} // namespace d_

} // namespace hglrt_structs_test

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
struct hglrt::type_named<t::d_::Tagged> {
    static constexpr std::string_view name = "delta<test::Tagged>";
    static constexpr std::array<std::string_view, 3> fields{"bid", "tag", "label"};
    static constexpr bool delta = true;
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
struct hglrt::type_named<t::d_::NestedTagged> {
    static constexpr std::string_view name = "delta<test::NestedTagged>";
    static constexpr std::array<std::string_view, 3> fields{"id", "inner", "note"};
    static constexpr bool delta = true;
};
template <>
struct hgraph::native_bundle<t::NestedTagged> {
    using schema = NominalBundle<"test.structs", "NestedTagged", false, BundleParents<>, BundleArguments<>,
                                 Field<"id", Int>, Field<"inner", native_bundle<t::Tagged>::schema>,
                                 Field<"note", Optional<Str>>>;
    static constexpr auto members = ::hglrt::fields<t::NestedTagged>::members;
};

namespace {

using hglrt::datetime;
using hglrt::i64;
using hglrt::testing::Dense;
using namespace std::chrono_literals;

using hglrt_test::replayed;

// Count calls at the output boundary independently of downstream wakes.
template <class S>
struct CountedOutput {
    using schema = S;
    mutable int writes{};
    mutable int clears{};
    mutable bool present{};

    bool valid() const { return present; }
    void set(const auto&) const {
        ++writes;
        present = true;
    }
    int evaluation_time() const { return 0; }
    const CountedOutput& begin_mutation(int) const { return *this; }
    void invalidate() const {
        ++clears;
        present = false;
    }
};

template <class S, class V>
void count_whole_writes(const V& first, const V& last) {
    CountedOutput<S> output;
    using Evaluation = hglrt::WholeEvaluation<CountedOutput<S>>;
    auto cancel = [&](auto& out) {
        hglrt::publish(out, first);
        CHECK(hglrt::fn_valid(out));
        hglrt::fn_invalidate(out);
        CHECK_FALSE(hglrt::fn_valid(out));
        CHECK(hglrt_test::code_raised([&] { hglrt::publish(out, last); }) ==
              hglrt::codes::write_after_invalidate);
    };
    Evaluation{output}.run(cancel);
    CHECK(output.writes == 0);
    CHECK(output.clears == 0);
    Evaluation{output}.run([&](auto& out) {
        hglrt::publish(out, first);
        hglrt::publish(out, first);
        hglrt::publish(out, last);
        CHECK(output.writes == 0);
    });
    CHECK(output.writes == 1);
    // ERR-8: even an equal final value publishes once before propagation.
    struct Failed {};
    auto fail = [&](auto& out) {
        hglrt::publish(out, first);
        hglrt::publish(out, last);
        throw Failed{};
    };
    CHECK_THROWS_AS(Evaluation{output}.run(fail), Failed);
    CHECK(output.writes == 2);
    auto withdraw = [&](auto& out) {
        cancel(out);
        throw Failed{};
    };
    CHECK_THROWS_AS(Evaluation{output}.run(withdraw), Failed);
    CHECK(output.clears == 1);
    Evaluation{output}.run(cancel);
    CHECK(output.clears == 1);
    CHECK(output.writes == 2);
}

TEST_CASE("one whole write or withdrawal per evaluation on either exit (TIME-7, END-4, END-5, ERR-8)") {
    count_whole_writes<hgraph::TS<i64>>(i64{6}, i64{7});
    count_whole_writes<hgraph::TS<hgraph::Optional<i64>>>(std::optional<i64>{7}, std::optional<i64>{});
    count_whole_writes<hgraph::TS<t::Quote>>(t::Quote{1, 2}, t::Quote{3, 4});
}

std::vector<std::optional<i64>> nullables_seen;

/// `fn maybe(command: i64) -> i64? { when { if command == 0 { return null }
/// return command } }`.
struct Maybe {
    static constexpr auto name = "test::maybe";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command,
                     hgraph::Out<hgraph::TS<hgraph::Optional<i64>>> out) {
        const i64 at = hglrt::checked_whole(command);
        hglrt::publish(out, at == 0 ? std::optional<i64>{} : std::optional<i64>{at});
    }
};

struct WatchMaybe {
    static constexpr auto name = "test::watch_maybe";

    static void eval(hgraph::In<"maybe", hgraph::TS<hgraph::Optional<i64>>> maybe) {
        nullables_seen.push_back(hglrt::checked_whole(maybe));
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
        held, hglrt::delta_t<Pair>{{std::nullopt, hglrt::delta_t<Inner>{{std::nullopt, false}}}});
    CHECK(held == Pair{1, Inner{2, false}});
    hglrt::detail::apply_whole_delta(held, hglrt::delta_t<Pair>{{7, std::nullopt}});
    CHECK(held == Pair{7, Inner{2, false}});

    // A nullable position's delta that sets no part of it leaves a null null,
    // also beside a position that is set (TIME-7).
    using Optional = std::tuple<std::optional<Inner>, i64>;
    using InnerDelta = hglrt::delta_t<std::optional<Inner>>;
    Optional none{std::nullopt, 1};
    hglrt::detail::apply_whole_delta(
        none, hglrt::delta_t<Optional>{{InnerDelta{hglrt::delta_t<Inner>{{std::nullopt, std::nullopt}}}, 5}});
    CHECK(none == Optional{std::nullopt, 5});
    const hglrt::delta_t<Optional> partial{{InnerDelta{hglrt::delta_t<Inner>{{3, std::nullopt}}}, std::nullopt}};
    CHECK(hglrt_test::code_raised([&] { hglrt::detail::apply_whole_delta(none, partial); }) == "(no code)");
    CHECK(none == Optional{std::nullopt, 5});
    hglrt::detail::apply_whole_delta(
        none, hglrt::delta_t<Optional>{{InnerDelta{hglrt::delta_t<Inner>{{3, true}}}, std::nullopt}});
    CHECK(none == Optional{Inner{3, true}, 5});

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
    CHECK(extent_of<Pair>(hglrt::delta_t<Pair>{{1, hglrt::delta_t<Inner>{{2, false}}}}) == delta_extent::whole);
    CHECK(extent_of<Pair>(hglrt::delta_t<Pair>{{std::nullopt, std::nullopt}}) == delta_extent::none);
    const hglrt::delta_t<Inner> unchanged{{std::nullopt, std::nullopt}};
    CHECK(extent_of<Pair>(hglrt::delta_t<Pair>{{std::nullopt, unchanged}}) == delta_extent::none);
    CHECK(extent_of<Pair>(hglrt::delta_t<Pair>{{5, std::nullopt}}) == delta_extent::part);
    CHECK(extent_of<Pair>(hglrt::delta_t<Pair>{{1, hglrt::delta_t<Inner>{{std::nullopt, false}}}}) ==
          delta_extent::part);
    // A nullable position set to null is a whole change of it.
    using Maybe = std::tuple<std::optional<i64>, i64>;
    CHECK(extent_of<Maybe>(hglrt::delta_t<Maybe>{{hglrt::delta_t<std::optional<i64>>{}, 3}}) ==
          delta_extent::whole);
}

using NullableTaggedTS = hgraph::TS<hgraph::Optional<t::Tagged>>;
using NullableNestedTS = hgraph::TS<hgraph::Optional<t::NestedTagged>>;
using NullableEnvelopeTS = hgraph::TS<hgraph::Optional<t::Envelope>>;

using TaggedBook = hgraph::TSD<i64, NullableTaggedTS>;
using TaggedChange = hglrt::delta_t<std::optional<t::Tagged>>;
static_assert(!hglrt::keyed_detail::is_staged_keyed_collection<TaggedBook>::value);
// TIME-7, TYPE-16: the same ordered writes are needed inside another dictionary.
using NestedTaggedBook = hgraph::TSD<i64, TaggedBook>;
static_assert(hglrt::keyed_detail::needs_ordered_writes<NestedTaggedBook>::value);
static_assert(!hglrt::keyed_detail::is_staged_keyed_collection<NestedTaggedBook>::value);

TEST_CASE("a keyed nullable tuple encodes its positions in schema order (TYPE-14, TYPE-16)") {
    using Pair = std::tuple<i64, bool>;
    using Entry = hglrt::keyed_form<hgraph::TS<hgraph::Optional<Pair>>>;
    const hglrt::delta_t<Pair> positions{{7, true}};
    const auto encoded = Entry::change(hglrt::delta_t<std::optional<Pair>>{positions});
    const auto optional = encoded.view().as_optional();
    REQUIRE(optional.has_value());
    CHECK(optional.value().checked_as<Pair>() == Pair{7, true});
}

struct WriteTaggedBook {
    static constexpr auto name = "test::write_tagged_book";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<TaggedBook> out) {
        using Book = hglrt::keyed_form<TaggedBook>;
        if (step.value() == 1) {
            hglrt::publish(out, Book::type{{1, t::Tagged{10, 42, hglrt::str{"hi"}}}});
        } else {
            const TaggedChange change = step.value() == 2 ? TaggedChange{t::d_::Tagged{.bid = 20}} : TaggedChange{};
            hglrt::publish(out, Book::delta_type{{{1, change}}, {}});
        }
    }
};

struct ReadTaggedBook {
    static constexpr auto name = "test::read_tagged_book";
    static inline std::vector<std::optional<t::Tagged>> seen;

    static void eval(hgraph::In<"book", TaggedBook> book) {
        using Entry = hglrt::keyed_form<NullableTaggedTS>;
        const auto held = hglrt::checked_whole(hglrt::keyed_child(book, 1));
        seen.push_back(held);
        // TYPE-14, TYPE-15, TYPE-16: the payload has optional fields with
        // hgraph's layout. Both conversions must round-trip the whole value.
        const auto whole = Entry::whole(held);
        const auto change = Entry::change(hglrt::keyed_entry_delta(book, 1));
        for (const auto* encoded : {&whole, &change}) {
            const auto optional = encoded->view().as_optional();
            REQUIRE(optional.has_value() == held.has_value());
            if (held) {
                CHECK(optional.value().checked_as<t::Tagged>() == *held);
            }
        }
    }
};

struct WriteTaggedEvaluation {
    static constexpr auto name = "test::write_tagged_evaluation";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<TaggedBook> out) {
        using Book = hglrt::keyed_form<TaggedBook>;
        hglrt::KeyedEvaluation<decltype(out)>{out}.run([&](auto& evaluation) {
            if (step.value() == 1) {
                hglrt::publish(evaluation, Book::type{{1, t::Tagged{10, 42, hglrt::str{"hi"}}}});
            } else {
                const TaggedChange tag{t::d_::Tagged{.tag = hglrt::nullable_delta<i64, i64>{7}}};
                hglrt::publish(evaluation, Book::delta_type{{{1, tag}}, {}});
            }
            const TaggedChange bid{t::d_::Tagged{.bid = step.value() * 20}};
            hglrt::publish(evaluation, Book::delta_type{{{1, bid}}, {}});
        });
    }
};

TEST_CASE("keyed evaluation keeps earlier nullable struct writes in the same cycle (TIME-7, TYPE-16)") {
    ReadTaggedBook::seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto steps = replayed(wiring, Dense<i64>{1, 2});
        hgraph::wire<ReadTaggedBook>(wiring, hgraph::wire<WriteTaggedEvaluation>(wiring, steps));
    });
    CHECK(ReadTaggedBook::seen == std::vector<std::optional<t::Tagged>>{
        t::Tagged{20, 42, hglrt::str{"hi"}}, t::Tagged{40, 7, hglrt::str{"hi"}}});
}

struct ClearTaggedEvaluation {
    static constexpr auto name = "test::clear_tagged_evaluation";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<TaggedBook> out) {
        using Book = hglrt::keyed_form<TaggedBook>;
        const t::Tagged held{10, 42, hglrt::str{"hi"}};
        if (step.value() == 1) {
            hglrt::publish(out, Book::type{{1, held}});
            return;
        }
        hglrt::KeyedEvaluation<decltype(out)>{out}.run([&](auto& evaluation) {
            CHECK(hglrt::checked_whole(hglrt::keyed_child(evaluation, 1)) == held);
            hglrt::fn_invalidate(evaluation);
            hglrt::fn_invalidate(evaluation);
            CHECK_FALSE(hglrt::fn_valid(evaluation));
            CHECK_FALSE(hglrt::fn_all_valid(evaluation));
            CHECK_FALSE(hglrt::fn_valid(hglrt::keyed_child(evaluation, 1)));
            CHECK(hglrt::fn_valid(out));
        });
        CHECK_FALSE(hglrt::fn_valid(out));
    }
};

TEST_CASE("a dictionary of nullable structs is invalidated once its handlers have ended (END-4, END-5)") {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ClearTaggedEvaluation>(wiring, replayed(wiring, Dense<i64>{1, 2}));
    });
}

TEST_CASE("a keyed nullable struct preserves omitted fields and publishes null (TYPE-14, TYPE-15, TYPE-16)") {
    ReadTaggedBook::seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto steps = replayed(wiring, Dense<i64>{1, 2, 3});
        hgraph::wire<ReadTaggedBook>(wiring, hgraph::wire<WriteTaggedBook>(wiring, steps));
    });
    CHECK(ReadTaggedBook::seen == std::vector<std::optional<t::Tagged>>{
        t::Tagged{10, 42, hglrt::str{"hi"}}, t::Tagged{20, 42, hglrt::str{"hi"}}, std::nullopt});
}

struct InitializeNullableTagged {
    static constexpr auto name = "test::initialize_nullable_tagged";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NullableTaggedTS> out) {
        if (step.value() == 1) {
            hglrt::publish(out, std::optional<t::Tagged>{});
            return;
        }
        if (step.value() != 3) {
            CHECK(hglrt_test::code_raised([&] {
                hglrt::publish(out, t::d_::Tagged{.bid = 7});
            }) == "(no code)");
            const bool published_null = step.value() == 2;
            REQUIRE(out.valid() == published_null);
            if (published_null) {
                CHECK_FALSE(hglrt::checked_whole(out).has_value());
            }
            return;
        }
        hglrt::publish(out, t::d_::Tagged{
                                        .bid = 7,
                                        .tag = hglrt::nullable_delta<i64, i64>{},
                                        .label = hglrt::nullable_delta<hglrt::str, hglrt::str>{}});
        CHECK(hglrt::checked_whole(out) == t::Tagged{7, std::nullopt, std::nullopt});
    }
};

TEST_CASE("an absent nullable struct requires a complete initialization delta (TYPE-16, TIME-7)") {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<InitializeNullableTagged>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3}));
    });
}

/// Publishes whole values, partial optional-field deltas (including null resets)
/// and published nulls to `TS<Optional<Tagged>>` (TYPE-14, TYPE-15, TYPE-16).
struct DriveNullableTagged {
    static constexpr auto name = "test::drive_nullable_tagged";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NullableTaggedTS> out) {
        switch (hglrt::checked_whole(step)) {
        case 1:
            hglrt::publish(out, t::Tagged{10, 42, hglrt::str{"hi"}});
            break;
        case 2:
            // Reset `tag` to null while keeping `bid` and `label`.
            hglrt::publish(
                out, t::d_::Tagged{.bid = std::nullopt, .tag = hglrt::nullable_delta<i64, i64>{}, .label = std::nullopt});
            break;
        case 3:
            // Set `label` to a new value while keeping `bid` and null `tag`.
            hglrt::publish(
                out, t::d_::Tagged{.bid = std::nullopt,
                                   .tag = std::nullopt,
                                   .label = hglrt::nullable_delta<hglrt::str, hglrt::str>{hglrt::str{"bye"}}});
            break;
        case 4:
            // Publish null for the nullable struct itself.
            hglrt::publish(out, hglrt::delta_t<std::optional<t::Tagged>>{});
            break;
        case 5:
            // Whole struct with null optional fields.
            hglrt::publish(out, t::Tagged{20, std::nullopt, std::nullopt});
            break;
        default:
            // Set `tag` from null to a present value.
            hglrt::publish(
                out, t::d_::Tagged{.bid = std::nullopt, .tag = hglrt::nullable_delta<i64, i64>{7}, .label = std::nullopt});
            break;
        }
    }
};

std::vector<std::pair<std::optional<t::Tagged>, hglrt::delta_t<std::optional<t::Tagged>>>> nullable_tagged_seen;

struct WatchNullableTagged {
    static constexpr auto name = "test::watch_nullable_tagged";

    static void eval(hgraph::In<"value", NullableTaggedTS> value) {
        const auto held = hglrt::checked_whole(value);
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
        switch (hglrt::checked_whole(step)) {
        case 1:
            hglrt::publish(
                out, t::NestedTagged{1, t::Tagged{10, 42, hglrt::str{"a"}}, hglrt::str{"outer"}});
            break;
        case 2:
            // Nested partial delta: update `inner.bid` and reset `inner.tag` to null,
            // preserving `id`, `inner.label` and `note`.
            hglrt::publish(
                out, t::d_::NestedTagged{
                         .id = std::nullopt,
                         .inner = t::d_::Tagged{.bid = 11, .tag = hglrt::nullable_delta<i64, i64>{}, .label = std::nullopt},
                         .note = std::nullopt});
            break;
        case 3:
            // Reset outer optional `note` to null and update `inner.label`.
            hglrt::publish(
                out, t::d_::NestedTagged{
                         .id = std::nullopt,
                         .inner = t::d_::Tagged{.bid = std::nullopt,
                                                .tag = std::nullopt,
                                                .label = hglrt::nullable_delta<hglrt::str, hglrt::str>{hglrt::str{"b"}}},
                         .note = hglrt::nullable_delta<hglrt::str, hglrt::str>{}});
            break;
        case 4:
            hglrt::publish(out, std::optional<t::NestedTagged>{std::nullopt});
            break;
        default:
            hglrt::publish(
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
        nullable_nested_seen.emplace_back(hglrt::checked_whole(value), hglrt::fn_delta_value(value));
    }
};

/// Publishes whole values, atomic-field deltas and nulls to `TS<Optional<Envelope>>`.
struct DriveNullableEnvelope {
    static constexpr auto name = "test::drive_nullable_envelope";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NullableEnvelopeTS> out) {
        switch (hglrt::checked_whole(step)) {
        case 1:
            hglrt::publish(out, t::Envelope{t::Quote{1, 2}, 5});
            break;
        case 2:
            hglrt::publish(out, t::d_::Envelope{.quote = t::Quote{9, 10}, .size = std::nullopt});
            break;
        case 3:
            hglrt::publish(out, std::optional<t::Envelope>{std::nullopt});
            break;
        default:
            hglrt::publish(out, t::Envelope{t::Quote{3, 4}, 6});
            break;
        }
    }
};

std::vector<std::pair<std::optional<t::Envelope>, hglrt::delta_t<std::optional<t::Envelope>>>>
    nullable_envelope_seen;

struct WatchNullableEnvelope {
    static constexpr auto name = "test::watch_nullable_envelope";

    static void eval(hgraph::In<"value", NullableEnvelopeTS> value) {
        nullable_envelope_seen.emplace_back(hglrt::checked_whole(value), hglrt::fn_delta_value(value));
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

TEST_CASE("a removal from a nullable that has a value fails, and one from what is not there does nothing (TYPE-16i)") {
    using Inner = std::tuple<i64, std::optional<i64>>;
    using Held = std::tuple<hglrt::f64, std::optional<i64>, std::optional<Inner>>;
    using Change = hglrt::delta_t<Held>;
    using InnerChange = hglrt::delta_t<std::optional<Inner>>;
    const Held start{1.0, 2, Inner{3, 4}};
    Held held = start;
    const auto code = [&](const Change& change, bool present = true) {
        return hglrt_test::code_raised([&] { hglrt::detail::apply_whole_delta(held, change, present); });
    };
    const auto removing = [](i64 position) {
        Change change;
        change.removed = {position};
        return change;
    };
    // TYPE-9: which part has no value is not kept, so the loss of an optional one
    // cannot be told from a null, whether or not it holds one.
    CHECK(code(removing(0)) == "(no code)");
    CHECK(code(removing(1)) == "(no code)");
    std::get<1>(held).reset();
    CHECK(code(removing(1)) == "(no code)");
    CHECK(code(removing(3)) == "value.index_out_of_range");
    // One of a nullable part's own, which has a value, and then none (TYPE-16h.6).
    Change nested;
    hglrt::delta_t<Inner> inner;
    inner.removed = {1};
    std::get<2>(nested.updated) = InnerChange{inner};
    CHECK(code(nested) == "(no code)");
    std::get<2>(held).reset();
    CHECK(code(nested) == std::nullopt);
    CHECK_FALSE(std::get<2>(held).has_value());
    CHECK(code(removing(0), false) == std::nullopt);
}

/// To a `NestedTagged?` that holds none: 0 removes a part that its inner struct
/// has, 1 one that it does not.
struct RemoveFromNull {
    static constexpr auto name = "test::remove_from_null";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NullableNestedTS> out) {
        t::d_::NestedTagged change;
        change.inner = t::d_::Tagged{.removed_ = {hglrt::str{hglrt::checked_whole(step) == 0 ? "bid" : "missing"}}};
        hglrt::publish(out, change);
    }
};

TEST_CASE("TYPE-16i: a delta of a null names only what its types have, at any depth") {
    const auto removed = [](i64 step) -> std::optional<std::string> {
        nullable_nested_seen.clear();
        try {
            (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
                hgraph::wire<WatchNullableNested>(
                    wiring, hgraph::wire<RemoveFromNull>(wiring, replayed(wiring, Dense<i64>{step})));
            });
        } catch (const std::exception& failure) {
            const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
            return carried.has_value() ? carried->code : std::nullopt;
        }
        return std::nullopt;
    };
    CHECK(removed(0) == std::nullopt);
    CHECK(nullable_nested_seen.empty());
    CHECK(removed(1) == hglrt::codes::no_field);
}

} // namespace
