// What crosses in entries: a dictionary (publish_crossing.h).
#include "publish_crossing.h"

#include "../src/crossing.h"

using namespace hglrt_crossing_test;

namespace {

using Publication = Tuple<TS<i64>, Book<TS<i64>>>;
constexpr i64 width = 128;

struct WithdrawRow {
    static constexpr auto name = "test::withdraw_row";

    static void eval(hgraph::In<"phase", TS<i64>> phase, hgraph::Out<Publication> out) {
        const auto& publication = view_of(out);
        const auto row = publication.indexed_child_at(1);
        const auto now = publication.evaluation_time();
        // The first field keeps the client published when the row loses its value.
        const hgraph::Value marker{phase.value()};
        static_cast<void>(publication.indexed_child_at(0).begin_mutation(now).copy_value_from(marker.view()));
        if (phase.value() == 1) {
            for (i64 key = 0; key < width; ++key) {
                hglrt::keyed_detail::hold_key(row, hgraph::Value{key}.view());
            }
            const hgraph::Value zero{i64{0}};
            auto entry = row.as_dict().at(zero.view());
            static_cast<void>(entry.begin_mutation(now).copy_value_from(zero.view()));
        } else {
            take_back(row);
            for (i64 key = 1; key < width; key += 2) {
                hglrt::keyed_detail::drop_key(row, hgraph::Value{key}.view());
            }
            for (i64 key = 0; key <= width; key += 2) {
                hglrt::keyed_detail::hold_key(row, hgraph::Value{key}.view());
            }
        }
    }
};

using Prices = Book<TS<i64>>;

struct Quote {
    static constexpr auto name = "test::quote";

    static void eval(hgraph::In<"price", TS<i64>> price, hgraph::Out<Prices> out) {
        if (price.value() == 0) {
            // SET-1: add a key without ticking this client.
            hglrt::keyed_detail::hold_key(out.base(), hgraph::Value{i64{2}}.view());
        } else {
            hgraph::upsert(out, i64{1}, price.value());
        }
    }
};

/// Count visits before capture discards unchanged entries (SVC-53, CSVC-46).
struct Visits {
    static constexpr auto name = "test::crossing_visits";

    using Clients = services::detail::DictionarySchema<Prices>;

    static void eval(services::detail::InstanceOf<services::detail::PublishBook> instance,
                     hgraph::In<"near", Clients> near, hgraph::In<"far", Clients> far, hgraph::DateTime now) {
        if (near.modified()) {
            const auto& rekeyed = instance.value().book->rekeyed(now);
            const auto count = [&](bool sampled) {
                return services::detail::capture_visits(near.base(), far.base(), rekeyed, sampled);
            };
            said(now, "visits " + std::to_string(count(near.base().delta_is_sampled_rebind())));
            said(now, "sample " + std::to_string(count(true)));
        }
        const auto entries = far.base().as_dict();
        for (const auto& [id, row] : entries.items()) {
            if (row.as_dict().contains(hgraph::Value{i64{2}}.view())) {
                said(now, "silent key");
            }
        }
    }
};

} // namespace

TEST_CASE("publish feedback visits changed clients once and samples all on rebind (SVC-53, CSVC-46, SET-1)") {
    const auto run = ran([](Wiring& wiring) {
        const auto near = services::open_publish<Prices>(wiring, fed_back, false);
        auto& instance = services::detail::found(fed_back, services::detail::Kind::publish, typeid(Prices));
        const services::detail::Shared<services::detail::PublishBook> shared{instance.published};
        const auto far = services::cross_publish<Prices>(wiring, instance, shared, near);
        static_cast<void>(services::detail::add<Visits>(wiring, shared, near, far));
        for (i64 client = 1; client <= 8; ++client) {
            Dense<i64> prices{client};
            if (client == 1) {
                prices.push_back(10);
                prices.push_back(11);
            } else if (client == 2) {
                prices.push_back(std::nullopt);
                prices.push_back(0);
            }
            const auto row = hgraph::wire<Quote>(wiring, replayed(wiring, prices));
            services::Publish<Prices>{fed_back}(wiring, row);
        }
        services::close(wiring, fed_back);
    });
    // First a price alone changes, then a price and a different client's keys.
    const auto visits = lines_of(run.lines, "visits ", 0);
    const auto samples = lines_of(run.lines, "sample ", 0);
    REQUIRE(visits.contains(1));
    REQUIRE(visits.contains(2));
    REQUIRE(samples.contains(1));
    CHECK(visits.at(1) == "1");
    CHECK(visits.at(2) == "2");
    CHECK(samples.at(1) == "8");
    CHECK(lines_of(run.lines, "silent key", 1).contains(2));
}

TEST_CASE("a dictionary's entries cross apart (SVC-52, SVC-53, CSVC-46)") {
    check<Book<TS<i64>>>();
    check<Book<Set>>();
    check<Book<Count>>();
    check<Book<Duration>>();
}

TEST_CASE("a withdrawn published row keeps exactly the incoming keys (SET-1, SVC-53, CSVC-46)") {
    before.clear();
    const auto run = ran([](Wiring& wiring) {
        const auto far = services::open_publish<Publication>(wiring, fed_back, true);
        hgraph::wire<Journal<Publication>>(wiring, far, hgraph::Str{"far"});
        const auto row = hgraph::wire<WithdrawRow>(wiring, replayed(wiring, Dense<i64>{1, 2}));
        services::Publish<Publication>{fed_back}(wiring, row);
        services::close(wiring, fed_back);
    });
    const auto far = lines_of(run.lines, "far", 1);
    const auto withdrawn = far.find(1);
    REQUIRE(withdrawn != far.end());
    std::string expected = " | 1 [2, unset{";
    for (i64 key = 0; key <= width; key += 2) {
        expected += " " + std::to_string(key) + ": unset";
    }
    expected += "}]";
    const auto& line = withdrawn->second;
    CHECK(unmarked(line.substr(0, line.find(" || "))) == expected);
}
