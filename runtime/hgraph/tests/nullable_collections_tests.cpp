// Unit tests of the temporal form of a nullable set, dictionary and list
// (nullable_collections.h), on nodes written by hand as the compiler writes them, each
// run in an hgraph graph in simulation. Each test is a trial of the selected forms: a
// writer publishes what its command says, and a reader keeps what it saw at each wake.
#include "core_nodes.h"

#include <hglrt/made.h>
#include <hglrt/nullable_collections.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <array>
#include <chrono>
#include <optional>
#include <utility>
#include <variant>
#include <vector>

namespace {

using namespace std::chrono_literals;

using hglrt::datetime;
using hglrt::i64;
using hglrt::str;
using hglrt::testing::Dense;
using hglrt_test::replayed;
using hglrt_test::start;

using Members = hglrt::set<i64>;
using Book = hglrt::dict<str, i64>;
using Row = hglrt::list<i64>;
using MembersDelta = hglrt::set_delta<i64>;
using BookDelta = hglrt::dict_delta<str, i64>;
using RowDelta = hglrt::list_delta<Row>;
using MembersSchema = hgraph::TSS<i64>;
using BookSchema = hgraph::TSD<str, hgraph::TS<i64>>;
using PairSchema = hgraph::TSL<hgraph::TS<i64>, 2>;
using RowSchema = hgraph::TSL<hgraph::TS<i64>>;

/// What a trial publishes of the collection whose form is `S`: `first` whole, whose
/// delta is `given`; `change`, a delta of it, which leaves `changed`; and `fresh`, a
/// delta given to a null, which leaves `alone`.
template <class S>
struct Trial;

template <>
struct Trial<MembersSchema> {
    static Members first() { return {1, 2}; }
    static MembersDelta given() { return {{1, 2}, {}}; }
    static MembersDelta change() { return {{3}, {1}}; }
    static Members changed() { return {2, 3}; }
    static MembersDelta fresh() { return {{5}, {}}; }
    static Members alone() { return {5}; }
};

template <>
struct Trial<BookSchema> {
    static Book first() { return {{"a", 1}, {"b", 2}}; }
    static BookDelta given() { return {{{"a", 1}, {"b", 2}}, {}}; }
    static BookDelta change() { return {{{"c", 3}}, {"a"}}; }
    static Book changed() { return {{"b", 2}, {"c", 3}}; }
    static BookDelta fresh() { return {{{"d", 5}}, {}}; }
    static Book alone() { return {{"d", 5}}; }
};

template <>
struct Trial<RowSchema> {
    static Row first() { return {1, 2}; }
    static RowDelta given() { return {.updated = {{0, 1}, {1, 2}}, .size_modified = 2}; }
    static RowDelta change() { return {.updated = {{0, 3}}}; }
    static Row changed() { return {3, 2}; }
    static RowDelta fresh() { return {.updated = {{0, 5}}, .size_modified = 1}; }
    static Row alone() { return {5}; }
};

template <>
struct Trial<PairSchema> {
    using Pair = std::array<i64, 2>;
    using Delta = hglrt::list_delta<Pair>;
    static Pair first() { return {1, 2}; }
    static Delta given() { return {.updated = {{0, 1}, {1, 2}}}; }
    static Delta change() { return {.updated = {{0, 3}}}; }
    static Pair changed() { return {3, 2}; }
    static Delta fresh() { return {.updated = {{0, 5}, {1, 6}}}; }
    static Pair alone() { return {5, 6}; }
};

/// What a reader saw at a wake: the value read whole where it is valid, and the
/// delta where it has one.
template <class S>
struct Seen {
    using Value = hglrt::schema_value_t<S>;
    using Delta = typename hglrt::endpoint_read<S>::delta_type;

    datetime at;
    bool valid;
    bool all_valid;
    bool modified;
    std::optional<Value> value;
    std::optional<Delta> delta;

    friend bool operator==(const Seen&, const Seen&) = default;
};

template <class S>
std::vector<Seen<S>> seen;

template <class S>
struct Read {
    static constexpr auto name = "test::read_collection";

    static void eval(hgraph::In<"row", S, hgraph::InputValidity::Unchecked> row, hgraph::DateTime now) {
        using Delta = typename Seen<S>::Delta;
        auto value = hglrt::whole_if_held(row);
        std::optional<Delta> delta;
        if (const hglrt::result<Delta> checked = hglrt::fn_delta_value_checked(row); checked.has_value()) {
            delta.emplace(*checked);
        }
        // A set has no individually valid positions or entries (TIME-9).
        bool complete = hglrt::fn_valid(row);
        if constexpr (requires { hglrt::fn_all_valid(row); }) {
            complete = hglrt::fn_all_valid(row);
        }
        seen<S>.push_back(Seen<S>{now, hglrt::fn_valid(row), complete, hglrt::fn_modified(row),
                                  std::move(value), std::move(delta)});
    }
};

enum Command : i64 { null_, first_, change_, fresh_, none_, empty_, invalidate_ };

/// Publishes to a nullable whose collection is of the form `S`: a null, `first`,
/// `change`, `fresh`, a delta that names no change, a whole collection of nothing,
/// and `invalidate(out)`.
template <class S>
struct WriteNullable {
    static constexpr auto name = "test::write_nullable";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command, hgraph::Out<hglrt::null_or<S>> out) {
        using Value = hglrt::schema_value_t<S>;
        using Delta = typename hglrt::endpoint_read<S>::delta_type;
        using Whole = std::optional<Value>;
        using Change = typename hglrt::endpoint_read<hglrt::null_or<S>>::delta_type;
        switch (command.value()) {
        case null_:
            hglrt::publish(out, Whole{});
            break;
        case first_:
            hglrt::publish(out, Whole{Trial<S>::first()});
            break;
        case change_:
            hglrt::publish(out, Change{Trial<S>::change()});
            break;
        case fresh_:
            hglrt::publish(out, Change{Trial<S>::fresh()});
            break;
        case none_:
            hglrt::publish(out, Change{Delta{}});
            break;
        case empty_:
            hglrt::publish(out, Whole{Value{}});
            break;
        default:
            hglrt::fn_invalidate(out);
            break;
        }
    }
};

/// `first` and then `change`, of the collection alone.
template <class S>
struct WriteCollection {
    static constexpr auto name = "test::write_collection";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command, hgraph::Out<S> out) {
        if (command.value() == first_) {
            hglrt::publish(out, Trial<S>::first());
        } else {
            hglrt::publish(out, Trial<S>::change());
        }
    }
};

template <class S>
std::vector<Seen<hglrt::null_or<S>>> watched(const Dense<i64>& commands) {
    using Form = hglrt::null_or<S>;
    seen<Form>.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<Read<Form>>(wiring, hgraph::wire<WriteNullable<S>>(wiring, replayed(wiring, commands)));
    });
    return seen<Form>;
}

/// A wake at which the nullable of an `S` ticked with `value`, by `delta`.
template <class S>
Seen<hglrt::null_or<S>> tick(datetime at, std::optional<hglrt::schema_value_t<S>> value,
                            typename hglrt::endpoint_read<hglrt::null_or<S>>::delta_type delta) {
    Seen<hglrt::null_or<S>> made{at, true, true, true, std::nullopt, std::nullopt};
    made.value.emplace(std::move(value));
    made.delta.emplace(std::move(delta));
    return made;
}

TEST_CASE_TEMPLATE("a nullable collection publishes a value, a delta, a null and a delta after it (TIME-9, TYPE-15)", S,
                   MembersSchema, BookSchema, RowSchema, PairSchema) {
    using T = Trial<S>;
    // ERR-15: each null is a tick. The delta after one starts from nothing.
    CHECK(watched<S>(Dense<i64>{first_, change_, null_, null_, fresh_}) ==
          std::vector<Seen<hglrt::null_or<S>>>{
              tick<S>(start, T::first(), T::given()),
              tick<S>(start + 1us, T::changed(), T::change()),
              tick<S>(start + 2us, std::nullopt, {}),
              tick<S>(start + 3us, std::nullopt, {}),
              tick<S>(start + 4us, T::alone(), T::fresh()),
          });
}

TEST_CASE_TEMPLATE("a nullable collection given nothing after a null is valid and empty (TIME-7)", S, MembersSchema,
                   BookSchema, RowSchema) {
    using Value = hglrt::schema_value_t<S>;
    for (const i64 command : {none_, empty_}) {
        const auto wakes = watched<S>(Dense<i64>{first_, null_, command});
        REQUIRE(wakes.size() == 3);
        CHECK(wakes[2].valid);
        CHECK(wakes[2].modified);
        REQUIRE(wakes[2].value.has_value());
        CHECK(*wakes[2].value == std::optional<Value>{Value{}});
        REQUIRE(wakes[2].delta.has_value());
        CHECK(wakes[2].delta->value.has_value());
    }
}

TEST_CASE("a fixed list regains only the updated position after null (TYPE-9, TIME-1, TIME-9)") {
    const auto wakes = watched<PairSchema>(Dense<i64>{first_, null_, change_});
    REQUIRE(wakes.size() == 3);
    CHECK(wakes[2].valid);
    CHECK_FALSE(wakes[2].all_valid);
    CHECK_FALSE(wakes[2].value.has_value());
    REQUIRE(wakes[2].delta.has_value());
    CHECK(wakes[2].delta->value == std::optional{Trial<PairSchema>::change()});
}

TEST_CASE_TEMPLATE("an invalidated nullable collection is no null (END-4, TYPE-15)", S, MembersSchema, BookSchema,
                   RowSchema, PairSchema) {
    for (const i64 command : {first_, null_}) {
        const auto wakes = watched<S>(Dense<i64>{command, invalidate_});
        REQUIRE(wakes.size() == 2);
        CHECK(wakes[0].valid);
        CHECK_FALSE(wakes[1].valid);
        CHECK_FALSE(wakes[1].delta.has_value());
    }
}

std::vector<bool> answers;

struct ReadAnswer {
    static constexpr auto name = "test::read_answer";

    static void eval(hgraph::In<"answer", hgraph::TS<hgraph::Bool>> answer) { answers.push_back(answer.value()); }
};

/// `row == null` in a hook.
template <class S>
struct HoldsNull {
    static constexpr auto name = "test::holds_null";

    static void eval(hgraph::In<"row", hglrt::null_or<S>> row, hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        out.set(hglrt::fn_is_null(row));
    }
};

TEST_CASE_TEMPLATE("a null test asks the mark in a hook and in a graph (ERR-12, FN-11)", S, MembersSchema, BookSchema,
                   RowSchema, PairSchema) {
    const auto asked = [](auto test) {
        answers.clear();
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            auto row = hgraph::wire<WriteNullable<S>>(wiring, replayed(wiring, Dense<i64>{first_, null_, fresh_}));
            hgraph::wire<ReadAnswer>(wiring, test(wiring, row));
        });
        return answers;
    };
    const std::vector<bool> nulls{false, true, false};
    CHECK(asked([](hgraph::Wiring& wiring, const auto& row) { return hgraph::wire<HoldsNull<S>>(wiring, row); }) ==
          nulls);
    CHECK(asked([](hgraph::Wiring& wiring, const auto& row) {
              return hgraph::wire<hglrt::CompareNull<hglrt::null_or<S>, true>>(wiring, row);
          }) == nulls);
    CHECK(asked([](hgraph::Wiring& wiring, const auto& row) {
              return hgraph::wire<hglrt::CompareNull<hglrt::null_or<S>, false>>(wiring, row);
          }) == std::vector<bool>{true, false, true});
}

TEST_CASE_TEMPLATE("a collection taken as its nullable passes each publication on (TYPE-14)", S, MembersSchema,
                   BookSchema, RowSchema, PairSchema) {
    using T = Trial<S>;
    using Form = hglrt::null_or<S>;
    seen<Form>.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        auto row = hgraph::wire<WriteCollection<S>>(wiring, replayed(wiring, Dense<i64>{first_, change_}));
        hgraph::wire<Read<Form>>(wiring, hglrt::as_nullable<S>(wiring, row));
    });
    CHECK(seen<Form> == std::vector<Seen<Form>>{
                            tick<S>(start, T::first(), T::given()),
                            tick<S>(start + 1us, T::changed(), T::change()),
                        });
}

TEST_CASE_TEMPLATE("the collection of a nullable is a connection that a null withdraws (TIME-9, ERR-12)", S,
                   MembersSchema, BookSchema, RowSchema, PairSchema) {
    using T = Trial<S>;
    seen<S>.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        auto row = hgraph::wire<WriteNullable<S>>(wiring, replayed(wiring, Dense<i64>{first_, null_, fresh_}));
        hgraph::wire<Read<S>>(wiring, hglrt::held_port(row));
    });
    REQUIRE(seen<S>.size() == 3);
    CHECK(seen<S>[0].value == std::optional{T::first()});
    CHECK_FALSE(seen<S>[1].valid);
    CHECK(seen<S>[2].value == std::optional{T::alone()});
    CHECK(seen<S>[2].delta == std::optional{T::fresh()});
}

TEST_CASE_TEMPLATE("a cell of a trace is what it changes of the cells before it (TST-5, TST-9)", S, MembersSchema,
                   BookSchema, RowSchema, PairSchema) {
    using T = Trial<S>;
    using Value = std::optional<hglrt::schema_value_t<S>>;
    using Cell = hglrt::testing::Cell<Value>;
    using Whole = hglrt::testing::Whole<Value>;
    using Delta = hglrt::delta_t<Value>;
    const auto whole = [](Value value) { return Cell{std::in_place_index<1>, Whole{std::move(value)}}; };

    hglrt::testing::detail::Publisher<Value> publish;
    CHECK_FALSE(publish.valid());
    CHECK(publish(whole(T::first())) == Delta{T::given()});
    CHECK(publish(Cell{std::in_place_index<0>, Delta{T::change()}}) == Delta{T::change()});
    CHECK(publish(whole(std::nullopt)) == Delta{});
    CHECK(publish.valid());
    // Nothing is held after the null, so the whole value is published again.
    CHECK(publish(whole(T::first())) == Delta{T::given()});
    CHECK(publish(Cell{std::in_place_index<0>, Delta{}}) == Delta{});
    CHECK(publish.valid());
}

} // namespace
