// Unit tests of the temporal forms of a nullable scalar, tuple and struct (structs.h,
// nullables.h): published whole, as a null and by a delta, on nodes written by hand as
// the compiler writes them, in simulation.
#include "keyed_seen.h"
#include "structs_quote.h"

#include <hglrt/made.h>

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
/// optional scalar fields, a nullable of which is one here (#1234).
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
/// field (#1234).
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

TEST_CASE("a held tuple's position is the position itself, and a made one's a copy (#1777)") {
    using Inner = std::tuple<i64, bool>;
    using Pair = std::tuple<i64, Inner>;
    Pair held{7, Inner{2, false}};
    static_assert(std::is_same_v<decltype(hglrt::tuple_position<0>(held)), i64&>);
    static_assert(std::is_same_v<decltype(hglrt::tuple_position<1>(std::as_const(held))), const Inner&>);
    static_assert(std::is_same_v<decltype(hglrt::tuple_position<1>(Pair{})), Inner>);
    CHECK(&hglrt::tuple_position<0>(held) == &std::get<0>(held));
    const Inner& kept = hglrt::tuple_position<1>(Pair{3, Inner{4, true}});
    CHECK(kept == Inner{4, true});
}

using NullableTaggedTS = hglrt::null_or<hgraph::NativeTSB<t::Tagged>>;
using NullableNestedTS = hglrt::null_or<hgraph::NativeTSB<t::NestedTagged>>;
using NullableEnvelopeTS =
    hglrt::null_or<hgraph::NominalTSB<t::Envelope, hgraph::Field<"quote", hgraph::TS<t::Quote>>,
                                      hgraph::Field<"size", hgraph::TS<i64>>>>;

using TaggedBook = hgraph::TSD<i64, NullableTaggedTS>;
using TaggedChange = hglrt::delta_t<std::optional<t::Tagged>>;
static_assert(!hglrt::keyed_detail::is_staged_keyed_collection<TaggedBook>::value);
// TIME-7, TYPE-16: an evaluation holds the parts of each entry, at any depth, a
// growing list among them.
using NestedTaggedBook = hgraph::TSD<i64, TaggedBook>;
using GrowingBook = hgraph::TSD<i64, hglrt::null_or<hgraph::TSL<hgraph::TS<i64>>>>;
static_assert(hglrt::detail::parts_within<NestedTaggedBook>);
static_assert(hglrt::detail::parts_within<GrowingBook>);
static_assert(!hglrt::keyed_detail::is_staged_keyed_collection<NestedTaggedBook>::value);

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
        seen.push_back(hglrt::checked_whole(hglrt::keyed_child(book, 1)));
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
    static inline int evaluations = 0;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<TaggedBook> out) {
        using Book = hglrt::keyed_form<TaggedBook>;
        const t::Tagged held{10, 42, hglrt::str{"hi"}};
        if (step.value() == 1) {
            hglrt::publish(out, Book::type{{1, held}});
            ++evaluations;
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
        ++evaluations;
    }
};

TEST_CASE("a dictionary of nullable structs is invalidated once its handlers have ended (END-4, END-5)") {
    const auto seen = hglrt_keyed_test::watched<TaggedBook, ClearTaggedEvaluation>(Dense<i64>{1, 2});
    CHECK(ClearTaggedEvaluation::evaluations == 2);
    REQUIRE(seen.size() == 2);
    CHECK(seen[0].valid);
    CHECK_FALSE(seen[1].valid);
}

/// `delta<Tagged>()` and its like to a key that the dictionary does not hold, written
/// to the output itself or, where `Staged`, to an evaluation that holds the writes.
template <bool Staged>
struct WriteNoPart {
    static constexpr auto name = "test::write_no_part";
    static inline int evaluations = 0;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<TaggedBook> out) {
        using Book = hglrt::keyed_form<TaggedBook>;
        using Delta = Book::delta_type;
        const TaggedChange none{t::d_::Tagged{}};
        const auto write = [&](auto& to) {
            switch (step.value()) {
            case 0:
            case 1:
                hglrt::publish(to, Delta{{{1, none}}, {}});
                CHECK(hglrt::fn_valid(to));
                CHECK(hglrt::checked_whole(to) == Book::type{});
                break;
            case 2: {
                // The removal of a field that holds no value sets nothing either.
                const TaggedChange removes{t::d_::Tagged{.removed_ = {hglrt::str{"tag"}}}};
                hglrt::publish(to, Delta{{{1, removes}, {2, given()}}, {}});
                break;
            }
            case 3:
                // Removed, and given nothing: the key does not come back.
                hglrt::publish(to, Delta{{}, {2}});
                hglrt::publish(to, Delta{{{2, none}}, {}});
                break;
            default: {
                // TYPE-16i: a field that the struct has not is a failure still.
                const TaggedChange missing{t::d_::Tagged{.removed_ = {hglrt::str{"missing"}}}};
                CHECK(hglrt_test::code_raised([&] { hglrt::publish(to, Delta{{{1, missing}}, {}}); }) ==
                      hglrt::codes::no_field);
            }
            }
        };
        if constexpr (Staged) {
            hglrt::KeyedEvaluation<decltype(out)>{out}.run(write);
        } else {
            write(out);
        }
        CHECK(out.valid());
        CHECK_FALSE(out.contains(i64{1}));
        CHECK(out.contains(i64{2}) == (step.value() == 2));
        ++evaluations;
    }

    static TaggedChange given() {
        return TaggedChange{t::d_::Tagged{.bid = 20,
                                          .tag = hglrt::nullable_delta<i64, i64>{7},
                                          .label = hglrt::nullable_delta<hglrt::str, hglrt::str>{hglrt::str{"hi"}}}};
    }
};

TEST_CASE_TEMPLATE("a delta that sets no part adds no key, and makes an unset dictionary empty (TIME-7, TIME-9)",
                   Writer, WriteNoPart<false>, WriteNoPart<true>) {
    using Book = hglrt::keyed_form<TaggedBook>;
    using Delta = Book::delta_type;
    using Seen = hglrt_keyed_test::KeyedWatcher<TaggedBook>::Record;
    const auto seen = hglrt_keyed_test::watched<TaggedBook, Writer>(Dense<i64>{0, 1, 2, 3, 4});
    CHECK(Writer::evaluations == 5);
    // Steps 1 and 4 change nothing: no tick.
    REQUIRE(seen.size() == 3);
    CHECK(seen[0] == Seen{hglrt_test::start, true, true, Book::type{}, Delta{}});
    CHECK(seen[1] == Seen{hglrt_test::start + 2us, true, true, Book::type{{2, t::Tagged{20, 7, hglrt::str{"hi"}}}},
                          Delta{{{2, Writer::given()}}, {}}});
    CHECK(seen[2] == Seen{hglrt_test::start + 3us, true, true, Book::type{}, Delta{{}, {2}}});
}

/// The same to `out[key]` itself, as generated code assigns it.
template <bool Staged>
struct AssignNoPart {
    static constexpr auto name = "test::assign_no_part";
    static inline int evaluations = 0;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<TaggedBook> out) {
        const auto assign = [](auto& to, i64 key, const TaggedChange& change) {
            if (hglrt::entry_takes<decltype(hglrt::out_entry(to, key))>(hglrt::keyed_child(to, key), change)) {
                hglrt::publish(hglrt::out_entry(to, key), change);
            }
        };
        const auto write = [&](auto& to) {
            switch (step.value()) {
            case 0:
            case 2:
                assign(to, 1, TaggedChange{t::d_::Tagged{}});
                CHECK(hglrt::fn_valid(to) == (step.value() == 2));
                break;
            case 1:
                assign(to, 2, WriteNoPart<Staged>::given());
                break;
            case 3:
                // The removal of a field sets nothing either.
                assign(to, 1, TaggedChange{t::d_::Tagged{.removed_ = {hglrt::str{"tag"}}}});
                break;
            default: {
                const TaggedChange missing{t::d_::Tagged{.removed_ = {hglrt::str{"missing"}}}};
                CHECK(hglrt_test::code_raised([&] { assign(to, 1, missing); }) == hglrt::codes::no_field);
            }
            }
        };
        if constexpr (Staged) {
            hglrt::KeyedEvaluation<decltype(out)>{out}.run(write);
        } else {
            write(out);
        }
        CHECK(out.valid() == (step.value() != 0));
        CHECK_FALSE(out.contains(i64{1}));
        ++evaluations;
    }
};

TEST_CASE_TEMPLATE("an assignment of no part to an absent key writes nothing (TIME-7g)", Writer, AssignNoPart<false>,
                   AssignNoPart<true>) {
    using Book = hglrt::keyed_form<TaggedBook>;
    using Delta = Book::delta_type;
    using Seen = hglrt_keyed_test::KeyedWatcher<TaggedBook>::Record;
    const auto seen = hglrt_keyed_test::watched<TaggedBook, Writer>(Dense<i64>{0, 1, 2, 3, 4});
    CHECK(Writer::evaluations == 5);
    // Step 1 alone writes: the unset dictionary stays unset before it.
    REQUIRE(seen.size() == 1);
    CHECK(seen[0] == Seen{hglrt_test::start + 1us, true, true, Book::type{{2, t::Tagged{20, 7, hglrt::str{"hi"}}}},
                          Delta{{{2, WriteNoPart<false>::given()}}, {}}});
}

/// Step 1 removes the empty dictionary at key 1 and gives it again. Step 2 gives the
/// dictionary at a new key a delta that sets no part of an entry.
struct RestoreEmptyEntry {
    static constexpr auto name = "test::restore_empty_entry";
    static inline int evaluations = 0;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<NestedTaggedBook> out) {
        using Nested = hglrt::keyed_form<NestedTaggedBook>;
        using Inner = hglrt::keyed_form<TaggedBook>;
        if (step.value() == 0) {
            hglrt::publish(out, Nested::type{{1, Inner::type{}}});
        } else if (step.value() == 1) {
            hglrt::KeyedEvaluation<decltype(out)>{out}.run([](auto& evaluation) {
                hglrt::publish(evaluation, Nested::delta_type{{}, {1}});
                CHECK(hglrt::checked_whole(evaluation) == Nested::type{});
                hglrt::publish(evaluation, Nested::delta_type{{{1, Inner::delta_type{}}}, {}});
                CHECK(hglrt::checked_whole(evaluation) == Nested::type{{1, Inner::type{}}});
            });
            CHECK_FALSE(hglrt::fn_modified(out));
        } else {
            const TaggedChange none{t::d_::Tagged{}};
            hglrt::publish(out, Nested::delta_type{{{5, Inner::delta_type{{{1, none}}, {}}}}, {}});
        }
        ++evaluations;
    }
};

TEST_CASE("an empty inner dictionary removed and restored in one evaluation is no change (TIME-7, END-5)") {
    using Nested = hglrt::keyed_form<NestedTaggedBook>;
    using Inner = hglrt::keyed_form<TaggedBook>;
    using Seen = hglrt_keyed_test::KeyedWatcher<NestedTaggedBook>::Record;
    const auto seen = hglrt_keyed_test::watched<NestedTaggedBook, RestoreEmptyEntry>(Dense<i64>{0, 1, 2});
    CHECK(RestoreEmptyEntry::evaluations == 3);
    REQUIRE(seen.size() == 2);
    CHECK(seen[0] == Seen{hglrt_test::start, true, true, Nested::type{{1, Inner::type{}}},
                          Nested::delta_type{{{1, Inner::delta_type{}}}, {}}});
    CHECK(seen[1] == Seen{hglrt_test::start + 2us, true, true, Nested::type{{1, Inner::type{}}, {5, Inner::type{}}},
                          Nested::delta_type{{{5, Inner::delta_type{}}}, {}}});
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

/// Publishes whole values, partial optional-field deltas (including null resets)
/// and published nulls to a `Tagged?` (TYPE-14, TYPE-15, TYPE-16).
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
        // TYPE-16: only the fields that the delta names.
        hglrt::delta_t<std::optional<t::Tagged>>{t::d_::Tagged{.tag = hglrt::nullable_delta<i64, i64>{}}},
        hglrt::delta_t<std::optional<t::Tagged>>{
            t::d_::Tagged{.label = hglrt::nullable_delta<hglrt::str, hglrt::str>{hglrt::str{"bye"}}}},
        hglrt::delta_t<std::optional<t::Tagged>>{},
        hglrt::delta_t<std::optional<t::Tagged>>{t::d_::Tagged{
            .bid = 20,
            .tag = hglrt::nullable_delta<i64, i64>{},
            .label = hglrt::nullable_delta<hglrt::str, hglrt::str>{},
        }},
        hglrt::delta_t<std::optional<t::Tagged>>{t::d_::Tagged{.tag = hglrt::nullable_delta<i64, i64>{7}}},
    };
    REQUIRE(nullable_tagged_seen.size() == expected.size());
    for (std::size_t i = 0; i < expected.size(); ++i) {
        CHECK(nullable_tagged_seen[i].first == expected[i]);
        CHECK(nullable_tagged_seen[i].second == expected_deltas[i]);
    }
    // Directly assert the null-reset tick's delta shape: outer `tag` property
    // is engaged and carries an empty `nullable_delta` (explicit published null).
    REQUIRE(nullable_tagged_seen[1].second.value.has_value());
    CHECK_FALSE(nullable_tagged_seen[1].second.value->bid.has_value());
    REQUIRE(nullable_tagged_seen[1].second.value->tag.has_value());
    CHECK_FALSE(nullable_tagged_seen[1].second.value->tag->value.has_value());
    CHECK_FALSE(nullable_tagged_seen[3].second.value.has_value());
}

/// Publishes whole values, nested partial deltas and nulls to a `NestedTagged?`.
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

/// Publishes whole values, atomic-field deltas and nulls to an `Envelope?`.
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
    CHECK_FALSE(nested_delta.value->id.has_value());
    REQUIRE(nested_delta.value->inner.has_value());
    CHECK(nested_delta.value->inner->bid == 11);
    REQUIRE(nested_delta.value->inner->tag.has_value());
    CHECK_FALSE(nested_delta.value->inner->tag->value.has_value());
    CHECK_FALSE(nested_delta.value->inner->label.has_value());
    CHECK_FALSE(nested_delta.value->note.has_value());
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
    CHECK_FALSE(envelope_delta.value->size.has_value());
    CHECK_FALSE(nullable_envelope_seen[2].second.value.has_value());
}

using MaybeQuoteTS = hglrt::null_or<hgraph::NativeTSB<t::Quote>>;
using MaybeQuoteD = hglrt::endpoint_read<MaybeQuoteTS>::delta_type;

/// Publishes to a `Quote?` what each of `writes` is, one a cycle.
struct WriteMaybeQuote {
    static constexpr auto name = "test::write_maybe_quote";
    static inline std::vector<std::vector<MaybeQuoteD>> writes;

    static void eval(hgraph::In<"at", hgraph::TS<i64>> at, hgraph::Out<MaybeQuoteTS> out) {
        for (const MaybeQuoteD& change : writes.at(static_cast<std::size_t>(hglrt::checked_whole(at)))) {
            hglrt::publish(out, change);
        }
    }
};

/// The cycle of a run that `now` is, the first 0.
i64 cycle_of(hgraph::DateTime now) { return hglrt::duration{now.time_since_epoch()}.count() - 1; }

/// What the reader of a `Quote?` sees each time it wakes: `valid`, `all_valid`,
/// whether it can be read whole, and its delta, or none.
struct WatchMaybeQuote {
    static constexpr auto name = "test::watch_maybe_quote";
    struct Seen {
        i64 at;
        bool valid;
        bool all_valid;
        bool whole;
        bool admitted;
        std::optional<MaybeQuoteD> change;
        friend bool operator==(const Seen&, const Seen&) = default;
    };
    static inline std::vector<Seen> seen;

    static void eval(hgraph::In<"quote", MaybeQuoteTS, hgraph::InputValidity::Unchecked> quote, hgraph::DateTime now) {
        seen.push_back({cycle_of(now), hglrt::fn_valid(quote),
                        hglrt::fn_all_valid(quote), hglrt::whole_if_held(quote).has_value(), hglrt::fn_admitted(quote),
                        hglrt::has_delta(quote) ? std::optional{hglrt::fn_delta_value(quote)} : std::nullopt});
    }
};

/// A reader of the `bid` of a `Quote?`, given that child's own connection.
struct WatchBid {
    static constexpr auto name = "test::watch_bid";
    static inline std::vector<std::tuple<i64, std::optional<i64>, bool>> seen;

    static void eval(hgraph::In<"bid", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> bid, hgraph::DateTime now) {
        seen.emplace_back(cycle_of(now), hglrt::whole_if_held(bid),
                          hglrt::fn_modified(bid));
    }
};

void run_maybe_quote(std::vector<std::vector<MaybeQuoteD>> writes) {
    WriteMaybeQuote::writes = std::move(writes);
    WatchMaybeQuote::seen.clear();
    WatchBid::seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        Dense<i64> steps;
        for (std::size_t step = 0; step < WriteMaybeQuote::writes.size(); ++step) {
            steps.emplace_back(static_cast<i64>(step));
        }
        const auto quote = hgraph::wire<WriteMaybeQuote>(wiring, replayed(wiring, steps));
        hgraph::wire<WatchMaybeQuote>(wiring, quote);
        const auto bid = hglrt::field_port<0>(hglrt::held_port(quote));
        // TIME-9: the child is the producer's own output, with no node between.
        CHECK(bid.node() == quote.node());
        hgraph::wire<WatchBid>(wiring, bid);
    });
}

TEST_CASE("a nullable struct keeps its children: a delta sets only what it names, and a null clears them (TYPE-9, TIME-9)") {
    using Q = t::d_::Quote;
    const MaybeQuoteD null{};
    run_maybe_quote({{Q{.bid = 1}}, {Q{.ask = 3}}, {null}, {null}, {Q{.ask = 4}}, {Q{.bid = 2}}, {Q{.bid = 2}}});
    using Seen = WatchMaybeQuote::Seen;
    CHECK(WatchMaybeQuote::seen == std::vector<Seen>{
                                       {0, true, false, false, false, Q{.bid = 1}},
                                       {1, true, true, true, true, Q{.ask = 3}},
                                       {2, true, true, true, true, null},
                                       {3, true, true, true, true, null},
                                       {4, true, false, false, false, Q{.ask = 4}},
                                       {5, true, true, true, true, Q{.bid = 2}},
                                       {6, true, true, true, true, Q{.bid = 2}},
                                   });
    // The first null wakes the reader of `bid` once, with no tick of it, and the
    // second not at all. An `ask` alone never does, and an equal write does.
    CHECK(WatchBid::seen == std::vector<std::tuple<i64, std::optional<i64>, bool>>{
                                {0, 1, true}, {2, std::nullopt, false}, {5, 2, true}, {6, 2, true}});
}

/// Gives a plain `Quote` its bid in the first cycle and its ask in the second.
struct WriteQuoteInParts {
    static constexpr auto name = "test::write_quote_in_parts";

    static void eval(hgraph::In<"at", hgraph::TS<i64>> at, hgraph::Out<hgraph::NativeTSB<t::Quote>> out) {
        using Q = t::d_::Quote;
        hglrt::publish(out, hglrt::checked_whole(at) == 0 ? Q{.bid = 5} : Q{.ask = 7});
    }
};

TEST_CASE("a struct taken as its nullable keeps each field's validity and delta (TYPE-14, TYPE-9, TIME-9)") {
    using Q = t::d_::Quote;
    WatchMaybeQuote::seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto quote = hgraph::wire<WriteQuoteInParts>(wiring, replayed(wiring, Dense<i64>{0, 1}));
        const auto wide = hglrt::as_nullable<hgraph::NativeTSB<t::Quote>>(wiring, quote);
        // The fields are the producer's own outputs.
        CHECK(hglrt::held_port(wide).node() == quote.node());
        hgraph::wire<WatchMaybeQuote>(wiring, wide);
    });
    using Seen = WatchMaybeQuote::Seen;
    CHECK(WatchMaybeQuote::seen == std::vector<Seen>{
                                       {0, true, false, false, false, Q{.bid = 5}},
                                       {1, true, true, true, true, Q{.ask = 7}},
                                   });
}

TEST_CASE("a nullable struct's delta that sets nothing publishes nothing, and keeps a null (TIME-7)") {
    using Q = t::d_::Quote;
    const MaybeQuoteD null{};
    run_maybe_quote({{Q{}}, {null}, {Q{}}, {Q{.removed_ = {hglrt::str{"bid"}}}}, {Q{.bid = 1}}});
    REQUIRE(WatchMaybeQuote::seen.size() == 2);
    CHECK(WatchMaybeQuote::seen[0].at == 1);
    CHECK(WatchMaybeQuote::seen[1].at == 4);
}

TEST_CASE("a nullable struct loses the fields a delta removes, and its value with the last (TYPE-16i, END-7)") {
    using Q = t::d_::Quote;
    const MaybeQuoteD whole{Q{.bid = 1, .ask = 2}};
    const MaybeQuoteD loses_ask{Q{.removed_ = {hglrt::str{"ask"}}}};
    const MaybeQuoteD loses_bid{Q{.removed_ = {hglrt::str{"bid"}}}};
    run_maybe_quote({{whole}, {loses_ask}, {loses_bid}});
    REQUIRE(WatchMaybeQuote::seen.size() == 3);
    CHECK(WatchMaybeQuote::seen[1] == WatchMaybeQuote::Seen{1, true, false, false, false, loses_ask});
    CHECK_FALSE(WatchMaybeQuote::seen[2].valid);
    CHECK_FALSE(WatchMaybeQuote::seen[2].change.has_value());
}

TEST_CASE("the last write of a cycle says whether a nullable struct is null (TIME-7)") {
    using Q = t::d_::Quote;
    const MaybeQuoteD null{};
    const MaybeQuoteD whole{Q{.bid = 1, .ask = 2}};
    run_maybe_quote({{whole}, {null, Q{.bid = 5}}, {Q{.ask = 6}, null}});
    using Seen = WatchMaybeQuote::Seen;
    CHECK(WatchMaybeQuote::seen ==
          std::vector<Seen>{{0, true, true, true, true, whole},
                            {1, true, false, false, false, Q{.bid = 5, .removed_ = {hglrt::str{"ask"}}}},
                            {2, true, true, true, true, null}});
}

/// `invalidate(out.ask)` and its neighbours on a `Quote?`: 0 publishes it whole, 1
/// withdraws its ask, 2 publishes a null, 3 withdraws the ask of the null, and 4
/// withdraws it and then tries each write that would give it a value.
struct ClearMaybeField {
    static constexpr auto name = "test::clear_maybe_field";

    static void eval(hgraph::In<"at", hgraph::TS<i64>> at, hgraph::Out<MaybeQuoteTS> out) {
        using Q = t::d_::Quote;
        switch (hglrt::checked_whole(at)) {
        case 0:
            hglrt::publish(out, t::Quote{9, 9});
            break;
        case 1:
        case 3:
            hglrt::invalidate_part(out, {1});
            break;
        case 2:
            hglrt::publish(out, MaybeQuoteD{});
            break;
        default: {
            hglrt::publish(out, t::Quote{7, 7});
            hglrt::Invalidation gone;
            gone.part(out, {1});
            const auto code = [&](const auto& value) {
                return hglrt_test::code_raised([&] { hglrt::publish(out, gone.admit(out, value)); });
            };
            CHECK(code(std::optional<t::Quote>{t::Quote{1, 2}}) == "value.write_after_invalidate");
            CHECK(code(MaybeQuoteD{Q{.ask = 2}}) == "value.write_after_invalidate");
            CHECK(code(Q{.ask = 2}) == "value.write_after_invalidate");
            CHECK(code(Q{.bid = 8}) == std::nullopt);
            // A null gives the field no value.
            CHECK(code(std::optional<t::Quote>{}) == std::nullopt);
        }
        }
    }
};

TEST_CASE("a field of a nullable struct is withdrawn alone (END-11, #3908)") {
    using Q = t::d_::Quote;
    WatchMaybeQuote::seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WatchMaybeQuote>(
            wiring, hgraph::wire<ClearMaybeField>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3, 4})));
    });
    using Seen = WatchMaybeQuote::Seen;
    CHECK(WatchMaybeQuote::seen == std::vector<Seen>{
                                       {0, true, true, true, true, Q{.bid = 9, .ask = 9}},
                                       {1, true, false, false, false, Q{.removed_ = {hglrt::str{"ask"}}}},
                                       {2, true, true, true, true, MaybeQuoteD{}},
                                       {4, true, true, true, true, MaybeQuoteD{}},
                                   });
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
