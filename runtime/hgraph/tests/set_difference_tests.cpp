// SET-3: `difference` of two sets, as values and as connections, on nodes written
// by hand as the compiler writes them. Each trace is run in an hgraph graph in
// simulation, and a reader keeps what it saw at each of its wakes.
#include "keyed_seen.h"

#include <hglrt/key_sets.h>

#include <optional>
#include <vector>

using namespace hglrt_keyed_test;

namespace {

using hglrt::i64;
using hglrt::testing::Dense;
using hglrt_test::replayed;
using hglrt_test::start;

using Members = hglrt::set<i64>;
using MembersDelta = hglrt::set_delta<i64>;
using Schema = hgraph::TSS<i64>;
using Trace = std::vector<Seen<Members, MembersDelta>>;

constexpr auto none = std::nullopt;

/// `fn members(command: i64) -> set<i64>`: a set given whole, of each digit of
/// the command, or none for 0. A command of -1 is `invalidate(out)`.
struct Write {
    static constexpr auto name = "test::difference_members";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command, hgraph::Out<Schema> out) {
        if (command.value() < 0) {
            hglrt::fn_invalidate(out);
            return;
        }
        Members whole;
        for (i64 left = command.value(); left > 0; left /= 10) {
            whole.insert(left % 10);
        }
        hglrt::publish(out, whole);
    }
};

Trace seen;

struct Read {
    static constexpr auto name = "test::read_difference";

    static void eval(hgraph::In<"members", Schema, hgraph::InputValidity::Unchecked> members, hgraph::DateTime now) {
        seen.push_back(seen_of(now, members));
    }
};

hgraph::Port<Schema> members(hgraph::Wiring& wiring, const Dense<i64>& commands) {
    return hgraph::wire<Write>(wiring, replayed(wiring, commands));
}

/// What a reader of the difference that `made` wires sees.
template <class Made>
Trace watched(Made made) {
    seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) { hgraph::wire<Read>(wiring, made(wiring)); });
    return seen;
}

Trace difference(const Dense<i64>& a, const Dense<i64>& b) {
    return watched([&](hgraph::Wiring& wiring) {
        return hglrt::wire_difference_set_T__set_T_(wiring, members(wiring, a), members(wiring, b));
    });
}

TEST_CASE("the difference of two ordinary sets has the members of the first alone (SET-3)") {
    CHECK(hglrt::difference_set_T__set_T_(Members{1, 2}, Members{2, 3}) == Members{1});
    CHECK(hglrt::difference_set_T__set_T_(Members{1}, Members{1, 2}) == Members{});
    CHECK(hglrt::difference_set_T__set_T_(Members{1}, Members{}) == Members{1});
    CHECK(hglrt::difference_set_T__set_T_(Members{}, Members{1}) == Members{});
}

TEST_CASE("a difference has the first set's members until the second is valid (SET-3)") {
    CHECK(difference(Dense<i64>{12, none}, Dense<i64>{none, 2}) == Trace{
              {start, true, true, Members{1, 2}, MembersDelta{{1, 2}, {}}},
              {start + 1us, true, true, Members{1}, MembersDelta{{}, {2}}},
          });
}

TEST_CASE("a difference whose second set is first publishes a valid empty set (SET-3)") {
    CHECK(difference(Dense<i64>{none, 12}, Dense<i64>{2, none}) == Trace{
              {start, true, true, Members{}, MembersDelta{}},
              {start + 1us, true, true, Members{1}, MembersDelta{{1}, {}}},
          });
}

TEST_CASE("a difference is silent while its members are the same (SET-3, TIME-7)") {
    // The second cycle adds 3 to both, the third 4 to the second alone, and the
    // fourth takes 2 from both.
    CHECK(difference(Dense<i64>{12, 123, none, 13, 3}, Dense<i64>{2, 23, 234, 34, none}) == Trace{
              {start, true, true, Members{1}, MembersDelta{{1}, {}}},
              {start + 4us, true, true, Members{}, MembersDelta{{}, {1}}},
          });
}

TEST_CASE("a member moves in and out of a difference with either set (SET-3)") {
    CHECK(difference(Dense<i64>{12, none, none, 23}, Dense<i64>{none, 1, 2, 3}) == Trace{
              {start, true, true, Members{1, 2}, MembersDelta{{1, 2}, {}}},
              {start + 1us, true, true, Members{2}, MembersDelta{{}, {1}}},
              {start + 2us, true, true, Members{1}, MembersDelta{{1}, {2}}},
              {start + 3us, true, true, Members{2}, MembersDelta{{2}, {1}}},
          });
}

TEST_CASE("a set that is withdrawn has no members in a difference (SET-3)") {
    // The result stays valid, and empty, as the first set loses its value.
    CHECK(difference(Dense<i64>{12, -1, none, 12}, Dense<i64>{2, none, none, none}) == Trace{
              {start, true, true, Members{1}, MembersDelta{{1}, {}}},
              {start + 1us, true, true, Members{}, MembersDelta{{}, {1}}},
              {start + 3us, true, true, Members{1}, MembersDelta{{1}, {}}},
          });
    CHECK(difference(Dense<i64>{12, none, none}, Dense<i64>{2, -1, 1}) == Trace{
              {start, true, true, Members{1}, MembersDelta{{1}, {}}},
              {start + 1us, true, true, Members{1, 2}, MembersDelta{{2}, {}}},
              {start + 2us, true, true, Members{2}, MembersDelta{{}, {1}}},
          });
    // One goes as the other changes, and then the first goes alone.
    CHECK(difference(Dense<i64>{12, 13, -1}, Dense<i64>{2, -1, none}) == Trace{
              {start, true, true, Members{1}, MembersDelta{{1}, {}}},
              {start + 1us, true, true, Members{1, 3}, MembersDelta{{3}, {}}},
              {start + 2us, true, true, Members{}, MembersDelta{{}, {1, 3}}},
          });
    // Both go in one cycle.
    CHECK(difference(Dense<i64>{12, -1}, Dense<i64>{2, -1}) == Trace{
              {start, true, true, Members{1}, MembersDelta{{1}, {}}},
              {start + 1us, true, true, Members{}, MembersDelta{{}, {1}}},
          });
}

TEST_CASE("an ordinary set beside a connection is a constant of a difference (SET-3, FN-3)") {
    CHECK(watched([](hgraph::Wiring& wiring) {
              return hglrt::wire_difference_set_T__set_T_(wiring, members(wiring, Dense<i64>{none, 12, 23}),
                                                          hglrt::constant<Members, Schema>(wiring, Members{2}));
          }) == Trace{
              {start, true, true, Members{}, MembersDelta{}},
              {start + 1us, true, true, Members{1}, MembersDelta{{1}, {}}},
              {start + 2us, true, true, Members{3}, MembersDelta{{3}, {1}}},
          });
    CHECK(watched([](hgraph::Wiring& wiring) {
              return hglrt::wire_difference_set_T__set_T_(wiring,
                                                          hglrt::constant<Members, Schema>(wiring, Members{1, 2}),
                                                          members(wiring, Dense<i64>{none, 2}));
          }) == Trace{
              {start, true, true, Members{1, 2}, MembersDelta{{1, 2}, {}}},
              {start + 1us, true, true, Members{1}, MembersDelta{{}, {2}}},
          });
}

TEST_CASE("a difference follows a set that is given for another (SET-3, CTRL-2)") {
    CHECK(watched([](hgraph::Wiring& wiring) {
              const auto chosen = hgraph::wire<hglrt_test::SelectCollection<Schema>>(
                  wiring, replayed(wiring, Dense<i64>{1, 2, 1}), members(wiring, Dense<i64>{12}),
                  members(wiring, Dense<i64>{13}));
              return hglrt::wire_difference_set_T__set_T_(wiring, chosen.as<Schema>(),
                                                          members(wiring, Dense<i64>{1}));
          }) == Trace{
              {start, true, true, Members{2}, MembersDelta{{2}, {}}},
              {start + 1us, true, true, Members{3}, MembersDelta{{3}, {2}}},
              {start + 2us, true, true, Members{2}, MembersDelta{{2}, {3}}},
          });
}

} // namespace
