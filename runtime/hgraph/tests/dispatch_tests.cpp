// GEN-39e.4: exercise the hgraph writer's selector views and owned
// terminals against both physical bundle layouts.
#include "core_nodes.h"

#include <doctest/doctest.h>

#include <functional>
#include <memory>
#include <optional>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

namespace hglrt_dispatch_test {

struct Share {
    hglrt::i64 last;
    friend bool operator==(const Share&, const Share&) = default;
};

/// An abstract struct with one possible leaf. Only the ordinary read
/// needs its held value. The connection stores a nominal bundle.
struct Instrument {
    struct Payload : hglrt::held_value {
        [[nodiscard]] virtual hgraph::Value bundle_() const = 0;
    };

    template <class S>
    struct Leaf final : hglrt::held_as<Payload, S> {
        using hglrt::held_as<Payload, S>::held_as;
        [[nodiscard]] hgraph::Value bundle_() const override { return hglrt::detail::leaf_bundle(this->held_); }
        [[nodiscard]] std::shared_ptr<hglrt::held_value> copy_() const override {
            return std::make_shared<Leaf>(this->held_);
        }
    };

    Instrument() = default;
    template <class S>
        requires hglrt::inherits<S, Instrument>
    Instrument(S value) : held_{std::make_shared<Leaf<S>>(std::move(value))} {}

    friend bool operator==(const Instrument& a, const Instrument& b) {
        return a.held_ && b.held_ ? a.held_->equal_(*b.held_) : !a.held_ && !b.held_;
    }
    hglrt::shared_held<Payload> held_;
};

} // namespace hglrt_dispatch_test

namespace dispatch_test = hglrt_dispatch_test;

template <>
struct hglrt::parents<dispatch_test::Share> {
    using type = std::tuple<dispatch_test::Instrument>;
};
template <>
struct hglrt::fields<dispatch_test::Share> {
    static constexpr auto members = std::tuple{&dispatch_test::Share::last};
};
template <>
struct hglrt::type_named<dispatch_test::Share> {
    static constexpr std::string_view name = "test.dispatch::Share";
};
template <>
struct hglrt::type_named<dispatch_test::Instrument> {
    static constexpr std::string_view name = "test.dispatch::Instrument";
};
template <>
struct std::hash<dispatch_test::Share> {
    std::size_t operator()(const dispatch_test::Share& value) const { return hglrt::hash_of(value); }
};
template <>
struct std::hash<dispatch_test::Instrument> {
    std::size_t operator()(const dispatch_test::Instrument& value) const { return hglrt::hash_of(value); }
};
template <>
struct hgraph::value_schema_descriptor<dispatch_test::Instrument>
    : hgraph::value_schema_descriptor<hgraph::NominalBundle<"test.dispatch", "Instrument", true,
                                                            hgraph::BundleParents<>, hgraph::BundleArguments<>>> {};
template <>
struct hgraph::native_bundle<dispatch_test::Share> {
    using schema = NominalBundle<"test.dispatch", "Share", false, BundleParents<dispatch_test::Instrument>,
                                 BundleArguments<>, Field<"last", Int>>;
    static constexpr auto members = hglrt::fields<dispatch_test::Share>::members;
};

namespace hglrt_dispatch_test {

using hglrt::i64;
using hglrt_test::replayed;
using hgraph::TS;

struct Shares {
    static constexpr auto name = "test::shares";
    static void eval(hgraph::In<"last", TS<i64>> last, hgraph::Out<TS<Share>> out) {
        out.set(Share{last.value()});
    }
};

template <class S>
struct Watch {
    static constexpr auto name = "test::watch_dispatch";
    static inline std::vector<hglrt::schema_value_t<S>> values;

    static void eval(hgraph::In<"value", S> input) { values.push_back(hglrt::checked_whole(input)); }
};

// GEN-39e.4 checks the designated endpoint after reference binding.
template <class Given, class Taken>
struct SameSource {
    static constexpr auto name = "test::same_dispatch_source";
    static void eval(hgraph::In<"given", hgraph::REF<Given>> given, hgraph::In<"taken", hgraph::REF<Taken>> taken) {
        CHECK(given.value().target_output().same_as(taken.value().target_output()));
    }
};

TEST_CASE("GEN-39e.4-5: a plain default reads concrete publications through its parent") {
    Watch<TS<Instrument>>::values.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto source = hgraph::wire<Shares>(wiring, replayed(wiring, {3, 7}));
        const auto parent = hglrt::dispatch_input<TS<Instrument>>(wiring, source);
        CHECK(parent.node() == hglrt::atomic_parent<TS<Instrument>>(wiring, source).node());
        hgraph::wire<Watch<TS<Instrument>>>(wiring, parent);
    });
    CHECK(Watch<TS<Instrument>>::values == std::vector<Instrument>{Share{3}, Share{7}});
}

TEST_CASE("GEN-39e.4, FN-9, TYPE-14: a child reads and returns its polymorphic selector") {
    using Maybe = TS<hgraph::Optional<Share>>;
    Watch<TS<Share>>::values.clear();
    Watch<Maybe>::values.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto shares = hgraph::wire<Shares>(wiring, replayed(wiring, {5, 8}));
        const auto source = hglrt::atomic_parent<TS<Instrument>>(wiring, shares);
        const auto leaf = hglrt::dispatch_input<TS<Share>>(wiring, source);
        hgraph::wire<SameSource<TS<Instrument>, TS<Share>>>(wiring, source, leaf);
        hgraph::wire<Watch<TS<Share>>>(wiring, hglrt::selected_child_result(wiring, leaf));
        hgraph::wire<Watch<Maybe>>(wiring, hglrt::selected_child_result(wiring, leaf.as<Maybe>()));
    });
    CHECK(Watch<TS<Share>>::values == std::vector<Share>{{5}, {8}});
    CHECK(Watch<Maybe>::values == std::vector<std::optional<Share>>{Share{5}, Share{8}});
}

TEST_CASE("GEN-6, GEN-39b: a plain success widens to a nullable outcome") {
    using Outcome = hglrt::result<i64>;
    using Maybe = TS<hgraph::Optional<Outcome>>;
    Watch<Maybe>::values.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto success = hglrt::dispatch_result<TS<Outcome>>(wiring, replayed(wiring, {1, 2}));
        hgraph::wire<Watch<Maybe>>(wiring, hglrt::selected_child_result(wiring, success.as<Maybe>()));
    });
    CHECK(Watch<Maybe>::values == std::vector<std::optional<Outcome>>{Outcome{1}, Outcome{2}});
}

} // namespace hglrt_dispatch_test
