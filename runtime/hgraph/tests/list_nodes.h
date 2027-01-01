// What the tests of lists share: the nodes that write a list, read one whole and keep
// what they saw. The tests are several files, as one compile of them all takes 2.2 GB
// under the sanitizers.
#pragma once

#include "core_nodes.h"

#include <hglrt/list_endpoints.h>
#include <hglrt/structs.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <array>
#include <chrono>
#include <optional>
#include <string>
#include <vector>

namespace hglrt_list_test {

using hglrt::datetime;
using hglrt::i64;
using hglrt::list;
using hglrt::list_delta;
using namespace std::chrono_literals;

using Growing = hgraph::TSL<hgraph::TS<i64>>;
using Pair = hgraph::TSL<hgraph::TS<i64>, 2>;

/// The code of the HGL failure `call` raises, as `assert raises` reads it
/// (`""` for one with none), or nothing where it raises none.
template <class Call>
std::optional<std::string> code_raised(Call&& call) {
    try {
        call();
    } catch (...) {
        return hglrt::testing::detail::escaping_code(std::current_exception()).value_or("");
    }
    return std::nullopt;
}

/// What a reader saw of a growing list at a wake.
struct ListSeen {
    datetime at;
    bool valid;
    bool all_valid;
    std::optional<list_delta<list<i64>>> delta;

    friend bool operator==(const ListSeen&, const ListSeen&) = default;
};

inline std::vector<ListSeen> list_seen;

/// core's `write_readings` of collection_ticks.hgl and its neighbours: 0
/// writes a delta that names no change, 1 publishes `[1, 2]` whole, 2
/// updates position 3, 3 removes position 2, 4 shrinks by one, 5 publishes
/// `[]` whole, 6 sets the size to 1, and any other step invalidates the list.
struct WriteReadings {
    static constexpr auto name = "test::write_readings";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Growing> out_) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out_, list_delta<list<i64>>{});
            break;
        case 1:
            hglrt::publish(out_, list<i64>{1, 2});
            break;
        case 2:
            hglrt::publish(out_, list_delta<list<i64>>{.updated = {{3, 5}}});
            break;
        case 3:
            hglrt::publish(out_, list_delta<list<i64>>{.removed = {2}});
            break;
        case 4:
            hglrt::publish(out_, list_delta<list<i64>>{.size_modified = -1});
            break;
        case 5:
            hglrt::publish(out_, list<i64>{});
            break;
        case 6:
            hglrt::publish(out_, list_delta<list<i64>>{.size_modified = 1});
            break;
        default:
            hglrt::fn_invalidate(out_);
        }
    }
};

/// `fn readings_valid(readings: list<i64>) -> bool { when valid([]) { ... } }`.
struct ReadingsSeen {
    static constexpr auto name = "test::readings_seen";

    static void eval(hgraph::In<"readings", Growing, hgraph::InputValidity::Unchecked> readings,
                     hgraph::DateTime now) {
        list_seen.push_back(ListSeen{
            now, hglrt::fn_valid(readings), hglrt::fn_all_valid(readings),
            hglrt::fn_modified(readings) ? std::optional{hglrt::fn_delta_value(readings)} : std::nullopt});
    }
};

inline std::vector<std::optional<list<i64>>> totals_read;

/// What a lifted `sum_readings(readings)` is given (FN-12): the list read
/// whole, or the failure of the read.
struct ReadWhole {
    static constexpr auto name = "test::read_whole";

    static void eval(hgraph::In<"readings", Growing> readings) {
        const hglrt::result<list<i64>> read = hglrt::checked_whole<hglrt::read_as::result>(readings);
        totals_read.push_back(read.has_value() ? std::optional{*read} : std::nullopt);
        CHECK(code_raised([&] { (void)hglrt::checked_whole(readings); }) ==
              (read.has_value() ? std::nullopt : std::optional<std::string>{"value.unset_read"}));
    }
};

/// A reader of a connection of the schema `S`, so that what publishes it
/// is evaluated.
template <class S>
struct Sink {
    static constexpr auto name = "test::sink";
    static void eval(hgraph::In<"input", S, hgraph::InputValidity::Unchecked>) {}
};

/// `fn set_one_position(slot: i64, reading: i64) -> list<i64, 2> { when {
/// return delta<list<i64, 2>>(updated: [slot: reading]) } }`.
struct SetOnePosition {
    static constexpr auto name = "test::set_one_position";

    static void eval(hgraph::In<"slot", hgraph::TS<i64>> slot, hgraph::In<"reading", hgraph::TS<i64>> reading,
                     hgraph::Out<Pair> out_) {
        hglrt::publish(out_, list_delta<std::array<i64, 2>>{
                                 .updated = {{hglrt::checked_whole(slot), hglrt::checked_whole(reading)}}});
    }
};

} // namespace hglrt_list_test
