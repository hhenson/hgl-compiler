// What crosses in entries: a dictionary (publish_crossing.h).
#include "publish_crossing.h"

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

} // namespace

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
