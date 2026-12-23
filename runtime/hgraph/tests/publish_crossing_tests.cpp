// That a `publish` gives one smallest step later through a feedback what it
// gives at once without (SVC-53, item 7; core's CSVC-46, item 3), over the
// kinds of type an argument has. A client publishes one argument to two
// instances, one of each kind, and each step changes parts of the argument by
// a number of a fixed sequence, so each run is the same each time.
#include "../src/map_entries.h"
#include "service_nodes.h"

#include <hglrt/key_sets.h>
#include <hglrt/windows.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <algorithm>
#include <map>
#include <optional>
#include <random>
#include <set>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace {

namespace services = hglrt::services;
using hglrt::i64;
using hglrt::testing::Dense;
using hglrt_test::ran;
using hglrt_test::replayed;
using hglrt_test::said;
using hgraph::Port;
using hgraph::TS;
using hgraph::TSTypeKind;
using hgraph::Wiring;

constexpr std::string_view direct = "test::direct";
constexpr std::string_view fed_back = "test::fed_back";

using Count = hgraph::TSW<i64, 3>;
using Duration = hgraph::TSWDuration<i64, 3, 0>;
using Set = hgraph::TSS<i64>;
template <class... S>
struct tuple_of;
template <class A, class B>
struct tuple_of<A, B> {
    using type = hgraph::UnNamedTSB<hgraph::Field<"0", A>, hgraph::Field<"1", B>>;
};
template <class A, class B>
using Tuple = typename tuple_of<A, B>::type;
template <class S>
using Pair = hgraph::TSL<S, 2>;
template <class S>
using Grown = hgraph::TSL<S, hgraph::unbounded_tsl_size>;
template <class S>
using Book = hgraph::TSD<i64, S>;

/// The view that hgraph has of an endpoint of any kind.
template <class E>
const auto& view_of(const E& endpoint) {
    if constexpr (requires { endpoint.base(); }) {
        return endpoint.base();
    } else {
        return endpoint;
    }
}

// ---- What an endpoint tells its reader --------------------------------------------------

/// The delta `change`, of any form.
template <class T>
std::string text(const T& change) {
    if constexpr (std::is_same_v<T, i64>) {
        return std::to_string(change);
    } else if constexpr (requires { change.has_value(); }) {
        return change.has_value() ? text(*change) : "null";
    } else if constexpr (requires { change.added; }) {
        std::map<i64, std::string> members;
        for (const i64 member : change.added) {
            members[member] += " +" + std::to_string(member);
        }
        for (const i64 member : change.removed) {
            members[member] += " -" + std::to_string(member);
        }
        std::string out = "{";
        for (const auto& [member, sign] : members) {
            out += sign;
        }
        return out + "}";
    } else if constexpr (requires { change.updated; }) {
        std::map<i64, std::string> parts;
        for (const auto& [key, part] : change.updated) {
            parts[key] = text(part);
        }
        for (const i64 key : change.removed) {
            parts[key] += " removed";
        }
        std::string out = "[";
        for (const auto& [key, part] : parts) {
            out += " " + std::to_string(key) + ": " + part;
        }
        if constexpr (requires { change.size_modified; }) {
            out += " size " + text(change.size_modified);
        }
        return out + "]";
    } else {
        return "(" + text(std::get<0>(change)) + ", " + text(std::get<1>(change)) + ")";
    }
}

/// Whether `view` has a value: of a tuple and a fixed list whether a part has
/// (TIME-9). hgraph has one valid that held a value and has none left.
bool there(const hgraph::TSInputView& view) {
    const auto* schema = view.schema();
    if (schema->kind != TSTypeKind::TSB && (schema->kind != TSTypeKind::TSL || schema->is_unbounded_tsl())) {
        return view.valid();
    }
    for (std::size_t i = 0; i < view.data_view().indexed_child_count(); ++i) {
        if (there(view.indexed_child_at(i))) {
            return true;
        }
    }
    return false;
}

/// What `view` holds, at every depth. An arrival's time is given as its age, and
/// `*` says that a part is modified.
std::string held(const hgraph::TSInputView& view) {
    const auto now = view.evaluation_time();
    const auto* schema = view.schema();
    std::string out = there(view) ? "" : "unset";
    if (there(view) && view.modified()) {
        out += "*";
    }
    switch (schema->kind) {
    case TSTypeKind::TSW: {
        const auto window = view.as_window();
        out += window.valid() && window.all_valid() ? "full(" : "(";
        for (std::size_t i = 0; i < window.size(); ++i) {
            out += " " + window.at(i).to_string() + "@" + std::to_string((now - window.time_at(i)).count());
        }
        return out + ")";
    }
    case TSTypeKind::TSS: {
        std::map<i64, std::string> members;
        const auto set = view.as_set();
        for (const auto& member : set.values()) {
            members[member.checked_as<i64>()];
        }
        out += "{";
        for (const auto& [member, none] : members) {
            out += " " + std::to_string(member) + none;
        }
        return out + "}";
    }
    case TSTypeKind::TSD: {
        std::map<i64, std::string> entries;
        const auto dictionary = view.as_dict();
        for (const auto& [key, child] : dictionary.items()) {
            entries[key.checked_as<i64>()] = held(child);
        }
        out += "{";
        for (const auto& [key, child] : entries) {
            out += " " + std::to_string(key) + ": " + child;
        }
        return out + "}";
    }
    case TSTypeKind::TSB:
    case TSTypeKind::TSL:
        out += "[";
        for (std::size_t i = 0; i < view.data_view().indexed_child_count(); ++i) {
            out += (i == 0 ? "" : ", ") + held(view.indexed_child_at(i));
        }
        return out + "]";
    default: return view.valid() ? out + view.value().to_string() : out;
    }
}

/// The members of each set and the keys with a value of each dictionary in
/// `view`, each as its place in it, and in `positions` each position with a
/// value.
using Places = std::set<std::string>;
void places(const hgraph::TSInputView& view, const std::string& at, Places& found, Places& positions) {
    if (!view.valid()) {
        return;
    }
    switch (view.schema()->kind) {
    case TSTypeKind::TSS: {
        const auto members = view.as_set();
        for (const auto& member : members.values()) {
            found.insert(at + "/" + member.to_string());
        }
        return;
    }
    case TSTypeKind::TSD: {
        const auto entries = view.as_dict();
        for (const auto& [key, child] : entries.items()) {
            if (child.valid()) {
                const std::string place = at + "/" + key.to_string();
                found.insert(place);
                places(child, place, found, positions);
            }
        }
        return;
    }
    case TSTypeKind::TSB:
    case TSTypeKind::TSL:
        for (std::size_t i = 0; i < view.data_view().indexed_child_count(); ++i) {
            const std::string place = at + "/" + std::to_string(i);
            if (view.indexed_child_at(i).valid()) {
                positions.insert(place);
            }
            places(view.indexed_child_at(i), place, found, positions);
        }
        return;
    default: return;
    }
}

/// The places that the delta `change` says were lost: a set's member and a
/// dictionary's key.
template <class T>
void lost(const T& change, const std::string& at, Places& found) {
    if constexpr (requires { change.has_value(); }) {
        if (change.has_value()) {
            lost(*change, at, found);
        }
    } else if constexpr (requires { change.added; }) {
        for (const i64 member : change.removed) {
            found.insert(at + "/" + std::to_string(member));
        }
    } else if constexpr (requires { change.updated; }) {
        for (const auto& [key, part] : change.updated) {
            lost(part, at + "/" + std::to_string(key), found);
        }
        // A list that another takes the place of names none (TIME-10).
        if constexpr (!requires { change.size_modified; }) {
            for (const i64 key : change.removed) {
                found.insert(at + "/" + std::to_string(key));
            }
        }
    } else if constexpr (requires { std::get<1>(change); }) {
        lost(std::get<0>(change), at + "/0", found);
        lost(std::get<1>(change), at + "/1", found);
    }
}

/// What each entry held when the journal last wrote, by its side and its client.
std::map<std::string, Places> before;

/// Checks that `change`, the delta of the entry `view`, names what the entry held
/// and does not hold now, but for what a place that is lost had in it
/// (TYPE-16, END-5). A tuple's delta does not name a position that lost its
/// value (#2024), and nor does a list's here, so what was in one is left out.
template <class T>
void check_lost(const std::string& entry, const hgraph::TSInputView& view, const T& change) {
    Places now;
    Places around_now;
    places(view, "", now, around_now);
    around_now.insert(now.begin(), now.end());
    Places wanted;
    for (const std::string& place : std::exchange(before[entry], now)) {
        const std::string around = place.substr(0, place.rfind('/'));
        if (!now.contains(place) && (around.empty() || around_now.contains(around))) {
            wanted.insert(place);
        }
    }
    Places told;
    lost(change, "", told);
    CHECK_MESSAGE(told == wanted, entry << ": told " << told.size() << " lost, and lost " << wanted.size());
}

/// Writes what the dictionary holds and each entry's delta, with its clients by
/// the order of their ids.
template <class S>
struct Journal {
    static constexpr auto name = "test::crossing_journal";

    static void eval(hgraph::In<"events", services::detail::DictionarySchema<S>> events,
                     hgraph::Scalar<"side", hgraph::Str> side, hgraph::DateTime now) {
        // Each instance counts its clients on from the other's.
        const auto client = [](std::uint64_t number) { return (number + 1) / 2; };
        const auto& view = hglrt::detail::viewed(events);
        std::map<std::uint64_t, std::string> entries;
        std::map<std::uint64_t, std::string> changes;
        for (const auto& [id, entry] : view.items()) {
            const auto number = client(id.template checked_as<hglrt::requestor_id>().number);
            entries[number] = held(view_of(entry));
            const std::string kept = side.value() + std::to_string(number);
            if (hglrt::has_delta(entry)) {
                const auto change = hglrt::endpoint_read<S>::delta(entry);
                changes[number] = text(change);
                check_lost(kept, view_of(entry), change);
            } else {
                check_lost(kept, view_of(entry), std::optional<i64>{});
            }
        }
        for (const auto& id : view.removed_keys()) {
            const auto number = client(id.template checked_as<hglrt::requestor_id>().number);
            changes[number] += " left";
            before.erase(side.value() + std::to_string(number));
        }
        std::string out{side.value()};
        for (const auto& [number, entry] : entries) {
            out += " | " + std::to_string(number) + " " + entry;
        }
        out += " || ";
        for (const auto& [number, change] : changes) {
            out += " | " + std::to_string(number) + " " + change;
        }
        said(now, out);
    }
};

/// Writes what an argument holds in each cycle that `Journal` can write in.
template <class S>
struct Argument {
    static constexpr auto name = "test::crossing_argument";
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::In<"argument", S, hgraph::InputValidity::Unchecked> argument,
                     hgraph::Scalar<"side", hgraph::Str> side, hgraph::DateTime now) {
        said(now, side.value() + (there(view_of(argument)) ? held(view_of(argument)) : ""));
    }
};

// ---- The arguments ------------------------------------------------------------------------

using Numbers = std::mt19937;

bool once_in(Numbers& numbers, unsigned times) {
    return numbers() % times == 0;
}

/// Takes the value of a part, as `invalidate(out[i])` does (END-4, END-9).
void take_back(const hgraph::TSOutputView& out) {
    if (!out.valid()) {
        return;
    }
    if (out.schema()->kind == TSTypeKind::TSW) {
        hglrt::window_invalidate(out.as_window());
        return;
    }
    hglrt::detail::clear_windows(out, hglrt::detail::WindowReset::All);
    static_cast<void>(out.begin_mutation(out.evaluation_time()).invalidate());
}

void change(const hgraph::TSOutputView& out, Numbers& numbers) {
    const auto now = out.evaluation_time();
    const hgraph::Value number{static_cast<i64>(numbers() % 100)};
    const hgraph::Value key{static_cast<i64>(numbers() % 3)};
    switch (out.schema()->kind) {
    case TSTypeKind::TSW: {
        auto mutation = out.as_window().begin_mutation(now);
        if (once_in(numbers, 5)) {
            mutation.clear();
        }
        mutation.push(number.view());
        return;
    }
    case TSTypeKind::TSS: {
        auto mutation = out.as_set().begin_mutation(now);
        if (once_in(numbers, 2)) {
            static_cast<void>(mutation.remove(key.view()));
        } else {
            static_cast<void>(mutation.add(key.view()));
        }
        mutation.touch();
        return;
    }
    case TSTypeKind::TSD: {
        const auto entries = out.as_dict();
        if (once_in(numbers, 4)) {
            // A key with no value comes or goes, which is no tick (SET-1).
            if (!entries.contains(key.view())) {
                hglrt::keyed_detail::hold_key(out, key.view());
            } else if (!entries.at(key.view()).valid()) {
                hglrt::keyed_detail::drop_key(out, key.view());
            }
            return;
        }
        auto mutation = entries.begin_mutation(now);
        if (once_in(numbers, 3) && entries.contains(key.view())) {
            static_cast<void>(mutation.erase(key.view()));
            if (once_in(numbers, 2)) {
                return;
            }
            // The key comes back in the cycle it leaves.
        } else if (once_in(numbers, 5) && entries.contains(key.view())) {
            // The key stays, with no value.
            take_back({out.output(), mutation.at(key.view()), now});
            return;
        }
        change({out.output(), mutation.at(key.view()), now}, numbers);
        return;
    }
    case TSTypeKind::TSB:
    case TSTypeKind::TSL: {
        if (out.schema()->is_unbounded_tsl() && (!out.valid() || once_in(numbers, 3))) {
            out.as_list().resize(1 + numbers() % 3);
        }
        const auto size = out.data_view().indexed_child_count();
        const auto chosen = numbers() % size;
        if (out.valid() && once_in(numbers, 4)) {
            // A part loses its value, and no part beside it ticks.
            take_back(out.indexed_child_at(chosen));
            return;
        }
        for (std::size_t i = 0; i < size; ++i) {
            const auto part = out.indexed_child_at(i);
            if (i == chosen || once_in(numbers, 3)) {
                change(part, numbers);
            } else if (once_in(numbers, 4)) {
                take_back(part);
            }
        }
        return;
    }
    default: static_cast<void>(out.begin_mutation(now).copy_value_from(number.view())); return;
    }
}

/// Changes parts of its result by `number`, or takes back the whole of it.
template <class S>
struct Changes {
    static constexpr auto name = "test::changes";

    static void eval(hgraph::In<"number", TS<i64>> number, hgraph::Out<S> out) {
        Numbers numbers{static_cast<Numbers::result_type>(number.value())};
        if (out.valid() && once_in(numbers, 6)) {
            take_back(view_of(out));
        } else {
            change(view_of(out), numbers);
        }
    }
};

/// Designates `one` where `pick` is even, and `other` where it is odd.
template <class S>
struct Either {
    static constexpr auto name = "test::either_of";

    static void eval(hgraph::In<"pick", TS<i64>> pick, hgraph::In<"one", hgraph::REF<S>> one,
                     hgraph::In<"other", hgraph::REF<S>> other, hgraph::Out<hgraph::REF<S>> out) {
        const auto next = pick.value() % 2 == 0 ? one.value() : other.value();
        if (!out.valid() || !(out.value().template checked_as<hgraph::TimeSeriesReference>() == next)) {
            out.set(next);
        }
    }
};

/// The lines of `side`, by their cycles counted from `after`.
std::map<i64, std::string> lines_of(const std::vector<std::string>& lines, std::string_view side, i64 after) {
    std::map<i64, std::string> found;
    for (const std::string& line : lines) {
        const auto at = line.find(": ");
        if (line.substr(at + 2, side.size()) == side) {
            found[std::stoll(line.substr(0, at)) - after] = line.substr(at + 2 + side.size());
        }
    }
    return found;
}

/// `line` with no mark of what is modified: an entry that joins is, whether or
/// not its argument is.
std::string unmarked(std::string line) {
    std::erase(line, '*');
    return line;
}

/// Checks that an entry of the near dictionary holds what its argument does, and
/// that the far one tells one step later what the near one does, in `count` runs.
template <class S>
void check(unsigned count = 60) {
    for (unsigned seed = 1; seed <= count; ++seed) {
        CAPTURE(seed);
        Numbers numbers{seed};
        // Each trace ticks in most steps, and none does in the last ones, when
        // values leave by their age.
        const auto trace = [&](unsigned silent) {
            Dense<i64> values;
            for (std::size_t step = 0; step < 14; ++step) {
                values.push_back(once_in(numbers, silent) ? std::nullopt : std::optional<i64>{numbers() % 1'000'000});
            }
            return values;
        };
        before.clear();
        const auto run = ran([&](Wiring& wiring) {
            const auto near = services::open_publish<S>(wiring, direct, false);
            const auto far = services::open_publish<S>(wiring, fed_back, true);
            hgraph::wire<Journal<S>>(wiring, near, hgraph::Str{"near"});
            hgraph::wire<Journal<S>>(wiring, far, hgraph::Str{"far"});
            const auto one = hgraph::wire<Changes<S>>(wiring, replayed(wiring, trace(3)));
            const auto other = hgraph::wire<Changes<S>>(wiring, replayed(wiring, trace(2)));
            auto picks = trace(2);
            const auto either = hgraph::wire<Either<S>>(wiring, replayed(wiring, picks), one, other)
                                    .template as<S>();
            for (const auto& argument : {one, either}) {
                services::Publish<S>{direct}(wiring, argument);
                services::Publish<S>{fed_back}(wiring, argument);
            }
            hgraph::wire<Argument<S>>(wiring, one, hgraph::Str{"first "});
            hgraph::wire<Argument<S>>(wiring, either, hgraph::Str{"second "});
            services::close(wiring, direct);
            services::close(wiring, fed_back);
        });
        const auto near = lines_of(run.lines, "near", 0);
        const auto first = lines_of(run.lines, "first ", 0);
        const auto second = lines_of(run.lines, "second ", 0);
        // In a cycle where only one of them ticks, the other holds what it did,
        // but for the ages of what is in a window.
        for (const auto& [step, line] : near) {
            CAPTURE(step);
            std::string told;
            for (const auto& [number, held] : {std::pair{"1 ", &first}, std::pair{"2 ", &second}}) {
                const auto at = held->find(step);
                if (at != held->end() && !at->second.empty()) {
                    told = std::string{" | "} + number + unmarked(at->second) + " |";
                    REQUIRE_MESSAGE((unmarked(line.substr(0, line.find(" || "))) + " |").contains(told),
                                    "near: " << line << ", argument:" << told);
                }
            }
        }
        auto far = lines_of(run.lines, "far", 1);
        // The far one is there and empty from the start as well.
        far.erase(-1);
        auto expected = near;
        if (!expected.empty() && expected.begin()->second == " || ") {
            expected.erase(expected.begin());
        }
        for (const auto& [step, line] : expected) {
            CAPTURE(step);
            const auto at = far.find(step);
            // Where values only left by their age, each tells it of itself.
            REQUIRE_MESSAGE(at != far.end(), "near: " << line);
            REQUIRE(at->second == line);
        }
        REQUIRE(far.size() == expected.size());
    }
}

TEST_CASE("a value, a set and a window cross as they are (SVC-53, CSVC-46)") {
    check<TS<i64>>();
    check<Set>();
    check<Count>();
    check<Duration>();
}

TEST_CASE("a tuple's positions cross apart, and one that loses its value does (SVC-52, SVC-53, CSVC-46)") {
    check<Tuple<TS<i64>, TS<i64>>>();
    check<Tuple<TS<i64>, Count>>();
    check<Tuple<Duration, Set>>();
    check<Tuple<TS<i64>, Tuple<Count, TS<i64>>>>();
}

TEST_CASE("a list's positions cross apart, and so does its size (SVC-52, SVC-53, CSVC-46)") {
    check<Pair<TS<i64>>>();
    check<Pair<Duration>>();
    check<Tuple<Set, Pair<TS<i64>>>>();
    check<Grown<TS<i64>>>();
    check<Grown<Count>>();
    check<Grown<Set>>();
}

TEST_CASE("a dictionary's entries cross apart (SVC-52, SVC-53, CSVC-46)") {
    check<Book<TS<i64>>>();
    check<Book<Set>>();
    check<Book<Count>>();
    check<Book<Duration>>();
    check<Book<Tuple<TS<i64>, Count>>>();
    check<Book<Tuple<Duration, Duration>>>();
    check<Book<Book<TS<i64>>>>();
    check<Book<Book<Count>>>();
    check<Tuple<TS<i64>, Book<Count>>>();
    check<Tuple<TS<i64>, Book<TS<i64>>>>();
    check<Tuple<TS<i64>, Book<Set>>>();
    check<Pair<Book<TS<i64>>>>();
    check<Grown<Book<TS<i64>>>>();
    check<Book<Tuple<TS<i64>, Set>>>();
    check<Book<Book<Book<TS<i64>>>>>();
    check<Book<Book<Book<Book<TS<i64>>>>>>();
    check<Book<Book<Book<Count>>>>();
    check<Book<Tuple<TS<i64>, Book<TS<i64>>>>>();
}

} // namespace
