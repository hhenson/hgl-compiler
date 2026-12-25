// Unit tests of a boxed `any` whose type is a graph with 2^24 paths and holds no f64
// (any.h; TYPE-1, TYPE-8). It is a file of its own for what its compile takes;
// any_tests.cpp has the graph that holds one.
#include "any_types.h"

#include <memory>
#include <tuple>

using namespace hglrt_any_test;

namespace {

struct AbstractQuote {
    struct of_ : hglrt::held_value {
        [[nodiscard]] virtual const f64& price() const = 0;
    };
    std::shared_ptr<const of_> held_;
};

} // namespace

template <>
struct hglrt::abstract_fields<AbstractQuote> {
    using types = std::tuple<f64>;
};

TEST_CASE("TYPE-1, TYPE-8: abstract_fields catches empty lists and diamond graphs avoid blow-up") {
    static_assert(hglrt::detail::type_holds_f64<hglrt::list<AbstractQuote>>::value);
    hglrt::set<any> abstract_set;
    try {
        abstract_set.insert(hglrt::list<AbstractQuote>{});
        FAIL("expected key.unstable");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == hglrt::codes::key_unstable);
    }

    // 25 levels x 2 branches = 2^24 paths; one operator check per distinct type.
    using ColdDiamond = Diamond<24, 0, false>;
    static_assert(!hglrt::detail::type_holds_f64<ColdDiamond>::value);
    static_assert(hglrt::detail::can_equal<ColdDiamond>::value);
    static_assert(hglrt::detail::can_hash<ColdDiamond>::value);

    const any cold_box = ColdDiamond{};
    CHECK_FALSE(cold_box.holds_f64());
}
